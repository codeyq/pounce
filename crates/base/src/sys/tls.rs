//! TLS 1.3 of the system (Network.framework, Security.framework): a certificate of this Mac's own, a listener, and connections that are read and written like any
//! other stream. Both libraries are loaded when the first of it is asked for.
use super::cf::{self, Own, Ref};
use block2::RcBlock;
use std::collections::VecDeque;
use std::ffi::{CStr, CString, c_char, c_void};
use std::io::{Error, ErrorKind, Read, Result as IoResult, Write};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

type Obj = *mut c_void;
type Block = *const c_void;
mod net {
    use super::*;
    crate::system! { "/System/Library/Frameworks/Network.framework/Network";
        fn nw_parameters_create_secure_tcp(tls: Block, tcp: Block) -> Obj;
        fn nw_parameters_set_local_endpoint(p: Obj, e: Obj);
        fn nw_parameters_set_reuse_local_address(p: Obj, on: bool);
        fn nw_endpoint_create_host(host: *const c_char, port: *const c_char) -> Obj;
        fn nw_tls_copy_sec_protocol_options(o: Obj) -> Obj;
        fn nw_listener_create(p: Obj) -> Obj;
        fn nw_listener_set_queue(l: Obj, q: Obj);
        fn nw_listener_set_state_changed_handler(l: Obj, b: Block);
        fn nw_listener_set_new_connection_handler(l: Obj, b: Block);
        fn nw_listener_get_port(l: Obj) -> u16;
        fn nw_listener_start(l: Obj);
        fn nw_listener_cancel(l: Obj);
        fn nw_connection_set_queue(c: Obj, q: Obj);
        fn nw_connection_set_state_changed_handler(c: Obj, b: Block);
        fn nw_connection_start(c: Obj);
        fn nw_connection_cancel(c: Obj);
        fn nw_connection_receive(c: Obj, least: u32, most: u32, b: Block);
        fn nw_connection_send(c: Obj, data: Obj, context: Obj, complete: bool, b: Block);
        fn nw_connection_copy_endpoint(c: Obj) -> Obj;
        fn nw_endpoint_copy_address_string(e: Obj) -> *mut c_char;
        fn nw_error_get_error_code(e: Obj) -> i32;
        fn nw_retain(o: Obj) -> Obj;
        fn nw_release(o: Obj);
    }
    macro_rules! pass {
        ($($n:ident($($a:ident: $t:ty),*) $(-> $r:ty)?;)+) => {
            $(pub(super) unsafe fn $n($($a: $t),*) $(-> $r)? {
                // SAFETY: the caller's; nothing here is called before `ready` said that the library is there.
                unsafe { (api().expect("Network.framework").$n)($($a),*) }
            })+
        };
    }
    pass! {
        nw_parameters_create_secure_tcp(tls: Block, tcp: Block) -> Obj;
        nw_parameters_set_local_endpoint(p: Obj, e: Obj);
        nw_parameters_set_reuse_local_address(p: Obj, on: bool);
        nw_endpoint_create_host(host: *const c_char, port: *const c_char) -> Obj;
        nw_tls_copy_sec_protocol_options(o: Obj) -> Obj;
        nw_listener_create(p: Obj) -> Obj;
        nw_listener_set_queue(l: Obj, q: Obj);
        nw_listener_set_state_changed_handler(l: Obj, b: Block);
        nw_listener_set_new_connection_handler(l: Obj, b: Block);
        nw_listener_get_port(l: Obj) -> u16;
        nw_listener_start(l: Obj);
        nw_listener_cancel(l: Obj);
        nw_connection_set_queue(c: Obj, q: Obj);
        nw_connection_set_state_changed_handler(c: Obj, b: Block);
        nw_connection_start(c: Obj);
        nw_connection_cancel(c: Obj);
        nw_connection_receive(c: Obj, least: u32, most: u32, b: Block);
        nw_connection_send(c: Obj, data: Obj, context: Obj, complete: bool, b: Block);
        nw_connection_copy_endpoint(c: Obj) -> Obj;
        nw_endpoint_copy_address_string(e: Obj) -> *mut c_char;
        nw_error_get_error_code(e: Obj) -> i32;
        nw_retain(o: Obj) -> Obj;
        nw_release(o: Obj);
    }
    pub(super) fn ready() -> bool {
        api().is_some()
    }
    /// A constant of the library that is a pointer.
    pub(super) fn constant(name: &CStr) -> *const c_void {
        crate::sys::lazy::symbol(c"/System/Library/Frameworks/Network.framework/Network", name).map_or(std::ptr::null(), |p| {
            // SAFETY: the header declares a pointer of that name.
            unsafe { *(p as *const *const c_void) }
        })
    }
}
mod sec {
    use super::*;
    crate::system! { "/System/Library/Frameworks/Security.framework/Security";
        fn SecKeyCreateRandomKey(attributes: Ref, e: *mut Ref) -> Ref;
        fn SecKeyCreateWithData(data: Ref, attributes: Ref, e: *mut Ref) -> Ref;
        fn SecKeyCopyExternalRepresentation(k: Ref, e: *mut Ref) -> Ref;
        fn SecKeyCreateSignature(k: Ref, algorithm: Ref, data: Ref, e: *mut Ref) -> Ref;
        fn SecCertificateCreateWithData(a: Ref, der: Ref) -> Ref;
        fn SecIdentityCreate(a: Ref, certificate: Ref, key: Ref) -> Ref;
        fn sec_identity_create(i: Ref) -> Obj;
        fn sec_protocol_options_set_local_identity(o: Obj, i: Obj);
        fn sec_protocol_options_set_min_tls_protocol_version(o: Obj, v: u16);
        fn sec_release(o: Obj);
    }
    pub(super) fn get() -> Option<&'static Api> {
        api()
    }
    pub(super) fn constant(name: &CStr) -> Ref {
        crate::sys::lazy::symbol(c"/System/Library/Frameworks/Security.framework/Security", name).map_or(std::ptr::null(), |p| {
            // SAFETY: the header declares a pointer of that name.
            unsafe { *(p as *const Ref) }
        })
    }
}
unsafe extern "C" {
    fn dispatch_queue_create(label: *const c_char, attr: *const c_void) -> Obj;
    fn dispatch_release(o: Obj);
    fn dispatch_data_create(b: *const c_void, n: usize, q: Obj, destructor: Block) -> Obj;
    fn dispatch_data_create_map(d: Obj, b: *mut *const c_void, n: *mut usize) -> Obj;
    fn CC_SHA256(data: *const c_void, n: u32, out: *mut u8) -> *mut u8;
}
pub fn sha256(b: &[u8]) -> [u8; 32] {
    let mut o = [0u8; 32];
    // SAFETY: the pointer comes with its length, the output has 32 bytes.
    unsafe { CC_SHA256(b.as_ptr().cast(), b.len() as u32, o.as_mut_ptr()) };
    o
}
fn oops(what: &str) -> Error {
    Error::other(what.to_string())
}
// ------------------------------------------------------------------ the certificate (RFC 5280, DER of X.690)
fn tlv(tag: u8, body: &[u8]) -> Vec<u8> {
    let mut v = vec![tag];
    match body.len() {
        n if n < 128 => v.push(n as u8),
        n => {
            let b: Vec<u8> = n.to_be_bytes().into_iter().skip_while(|x| *x == 0).collect();
            v.push(0x80 | b.len() as u8);
            v.extend(b)
        }
    }
    v.extend(body);
    v
}
fn seq(parts: &[Vec<u8>]) -> Vec<u8> {
    tlv(0x30, &parts.concat())
}
/// A Unix time: YYMMDDHHMMSSZ up to 2049 (RFC 5280, 4.1.2.5.1), from then on with the century (4.1.2.5.2).
pub(super) fn time(unix: i64) -> Vec<u8> {
    let (days, s) = (unix.div_euclid(86400), unix.rem_euclid(86400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let d = z.rem_euclid(146_097);
    let y = (d - d / 1460 + d / 36_524 - d / 146_096) / 365;
    let n = d - (365 * y + y / 4 - y / 100);
    let m = (5 * n + 2) / 153;
    let (day, month) = (n - (153 * m + 2) / 5 + 1, if m < 10 { m + 3 } else { m - 9 });
    let year = y + era * 400 + i64::from(month <= 2);
    let t = format!("{month:02}{day:02}{:02}{:02}{:02}Z", s / 3600, s / 60 % 60, s % 60);
    if (1950..2050).contains(&year) { tlv(0x17, format!("{:02}{t}", year % 100).as_bytes()) } else { tlv(0x18, format!("{year:04}{t}").as_bytes()) }
}
/// 1.2.840.10045.4.3.2: ECDSA with SHA-256 (RFC 5758, 3.2).
pub(super) const ECDSA_SHA256: [u8; 10] = [0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x04, 0x03, 0x02];
/// 1.2.840.10045.2.1 and 1.2.840.10045.3.1.7: a key on P-256 (RFC 5480, 2.1.1).
pub(super) const EC_P256: [u8; 19] = [0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07];
/// What is signed (RFC 5280, 4.1), of a certificate that signs itself.
fn to_sign(public: &[u8], names: &[String], now: i64, days: i64) -> Vec<u8> {
    let name = seq(&[tlv(0x31, &seq(&[vec![0x06, 0x03, 0x55, 0x04, 0x03], tlv(0x0c, b"Pounce")]))]);
    let mut serial = super::unguessable::<16>();
    serial[0] = serial[0] & 0x3f | 0x40;
    let alt: Vec<u8> = names
        .iter()
        .flat_map(|n| match n.parse::<std::net::IpAddr>() {
            Ok(std::net::IpAddr::V4(a)) => tlv(0x87, &a.octets()),
            Ok(std::net::IpAddr::V6(a)) => tlv(0x87, &a.octets()),
            Err(_) => tlv(0x82, n.as_bytes()),
        })
        .collect();
    let ext = |oid: &[u8], critical: bool, body: Vec<u8>| {
        let mut v = vec![oid.to_vec()];
        if critical {
            v.push(vec![0x01, 0x01, 0xff])
        }
        v.push(tlv(0x04, &body));
        seq(&v)
    };
    let extensions = seq(&[
        // names, the basic constraints of an authority (clients that are told of it as theirs), what it is for: servers
        ext(&[0x06, 0x03, 0x55, 0x1d, 0x11], false, tlv(0x30, &alt)),
        ext(&[0x06, 0x03, 0x55, 0x1d, 0x13], true, seq(&[vec![0x01, 0x01, 0xff]])),
        ext(&[0x06, 0x03, 0x55, 0x1d, 0x25], false, seq(&[vec![0x06, 0x08, 0x2b, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x01]])),
    ]);
    let key = seq(&[tlv(0x30, &EC_P256), tlv(0x03, &[&[0u8][..], public].concat())]);
    seq(&[
        tlv(0xa0, &[0x02, 0x01, 0x02]),
        tlv(0x02, &serial),
        tlv(0x30, &ECDSA_SHA256),
        name.clone(),
        seq(&[time(now - 86400), time(now + days * 86400)]),
        name,
        key,
        tlv(0xa3, &extensions),
    ])
}
/// The key and certificate of this Mac.
pub struct Identity {
    pub key: Vec<u8>,
    pub certificate: Vec<u8>,
    of: Own,
}
fn attributes(private: bool) -> Own {
    let (t, ec) = (sec::constant(c"kSecAttrKeyType"), sec::constant(c"kSecAttrKeyTypeECSECPrimeRandom"));
    let bits = cf::number(256);
    let mut v = vec![(t, ec), (sec::constant(c"kSecAttrKeySizeInBits"), bits.0)];
    if private {
        v.push((sec::constant(c"kSecAttrKeyClass"), sec::constant(c"kSecAttrKeyClassPrivate")))
    }
    cf::dictionary(&v)
}
impl Identity {
    /// A new one; it is in no keychain.
    pub fn make(names: &[String], now: i64, days: i64) -> IoResult<Identity> {
        let s = sec::get().ok_or_else(|| oops("this macOS has no Security.framework"))?;
        let mut e: Ref = std::ptr::null();
        // SAFETY: what is handed over is valid for each call, what comes back is ours.
        let (key, raw, tbs, sig) = unsafe {
            let a = attributes(false);
            let k = Own((s.SecKeyCreateRandomKey)(a.0, &mut e));
            if k.0.is_null() {
                return Err(oops("macOS makes no key"));
            }
            let raw = cf::bytes(Own((s.SecKeyCopyExternalRepresentation)(k.0, &mut e)).0);
            if raw.len() != 97 {
                return Err(oops("the key has another form than was expected"));
            }
            let tbs = to_sign(&raw[..65], names, now, days);
            let data = cf::data(&tbs);
            let sig = cf::bytes(Own((s.SecKeyCreateSignature)(k.0, sec::constant(c"kSecKeyAlgorithmECDSASignatureMessageX962SHA256"), data.0, &mut e)).0);
            (k, raw, tbs, sig)
        };
        drop(key);
        if sig.is_empty() {
            return Err(oops("the certificate could not be signed"));
        }
        let certificate = seq(&[tbs, tlv(0x30, &ECDSA_SHA256), tlv(0x03, &[&[0u8][..], &sig].concat())]);
        Identity::load(&raw, &certificate)
    }
    pub fn load(key: &[u8], certificate: &[u8]) -> IoResult<Identity> {
        let s = sec::get().ok_or_else(|| oops("this macOS has no Security.framework"))?;
        let mut e: Ref = std::ptr::null();
        // SAFETY: as above.
        unsafe {
            let (a, k, c) = (attributes(true), cf::data(key), cf::data(certificate));
            let k = Own((s.SecKeyCreateWithData)(k.0, a.0, &mut e));
            let c = Own((s.SecCertificateCreateWithData)(std::ptr::null(), c.0));
            if k.0.is_null() || c.0.is_null() {
                return Err(oops("the key or the certificate cannot be read"));
            }
            let of = Own((s.SecIdentityCreate)(std::ptr::null(), c.0, k.0));
            if of.0.is_null() {
                return Err(oops("the key and the certificate do not belong together"));
            }
            Ok(Identity { key: key.to_vec(), certificate: certificate.to_vec(), of })
        }
    }
    /// SHA-256 of the certificate, as people compare it.
    pub fn fingerprint(&self) -> String {
        sha256(&self.certificate).iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
    }
    pub fn pem(&self) -> String {
        const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut b = String::new();
        for c in self.certificate.chunks(3) {
            let n = u32::from_be_bytes([0, c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)]);
            for i in 0..4 {
                b.push(if i <= c.len() { A[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' })
            }
        }
        let lines: Vec<&str> = (0..b.len()).step_by(64).map(|i| &b[i..(i + 64).min(b.len())]).collect();
        format!("-----BEGIN CERTIFICATE-----\n{}\n-----END CERTIFICATE-----\n", lines.join("\n"))
    }
}
// ------------------------------------------------------------------ listening
/// An object of Network.framework that is ours.
struct Nw(Obj);
// SAFETY: these objects are made for several threads.
unsafe impl Send for Nw {}
// SAFETY: as above.
unsafe impl Sync for Nw {}
impl Drop for Nw {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: ours, once.
            unsafe { net::nw_release(self.0) }
        }
    }
}
struct Queue(Obj);
// SAFETY: a queue is made for several threads.
unsafe impl Send for Queue {}
// SAFETY: as above.
unsafe impl Sync for Queue {}
impl Drop for Queue {
    fn drop(&mut self) {
        // SAFETY: ours, once.
        unsafe { dispatch_release(self.0) }
    }
}
fn queue(label: &CStr) -> Queue {
    // SAFETY: a valid C string; no attributes is a serial queue.
    Queue(unsafe { dispatch_queue_create(label.as_ptr(), std::ptr::null()) })
}
pub struct Listener {
    l: Arc<Nw>,
    _queue: Queue,
    port: u16,
    young: Young,
}
/// Connections whose handshake is not over, the oldest first: since when, and from where.
type Young = Arc<Mutex<Vec<(Instant, std::sync::Weak<Inner>, String)>>>;
/// So many at once.
const YOUNG: usize = 64;
/// Of so many that say nothing (where each comes from, the oldest first), the one that gives its place to whoever comes from `new`: the oldest of the address that has most, with the new
/// one counted. So whoever opens connections and says nothing keeps nobody out but itself.
fn gives_way(from: &[&str], new: &str) -> Option<usize> {
    let many = |a: &str| from.iter().filter(|x| **x == a).count() + usize::from(a == new);
    let most = from.iter().map(|a| many(a)).max()?;
    from.iter().position(|a| many(a) == most)
}
/// The address at the other end.
fn address(c: Obj) -> String {
    // SAFETY: a connection that the caller holds; what comes back is ours.
    unsafe {
        let e = Nw(net::nw_connection_copy_endpoint(c));
        let a = net::nw_endpoint_copy_address_string(e.0);
        let peer = if a.is_null() { String::new() } else { CStr::from_ptr(a).to_string_lossy().into_owned() };
        libc::free(a.cast());
        peer
    }
}
fn ptr<F: ?Sized>(b: &RcBlock<F>) -> Block {
    RcBlock::as_ptr(b) as Block
}
impl Listener {
    /// Listens at an address (port 0: a free one). `on` gets every connection whose handshake went well.
    pub fn start(host: &str, port: u16, id: &Identity, on: impl Fn(Stream) + Send + Sync + 'static) -> IoResult<Listener> {
        if !net::ready() {
            return Err(oops("this macOS has no Network.framework"));
        }
        let s = sec::get().ok_or_else(|| oops("this macOS has no Security.framework"))?;
        // SAFETY: every object is used as its header says; blocks are copied by those who keep them.
        unsafe {
            let identity = (s.sec_identity_create)(id.of.0);
            if identity.is_null() {
                return Err(oops("the certificate cannot be used"));
            }
            let who = identity as usize;
            let tls = RcBlock::new(move |o: Obj| {
                let o = net::nw_tls_copy_sec_protocol_options(o);
                (s.sec_protocol_options_set_local_identity)(o, who as Obj);
                (s.sec_protocol_options_set_min_tls_protocol_version)(o, 0x0304);
                (s.sec_release)(o);
            });
            let params = Nw(net::nw_parameters_create_secure_tcp(ptr(&tls), net::constant(c"_nw_parameters_configure_protocol_default_configuration")));
            (s.sec_release)(identity);
            let (h, p) = (CString::new(host).unwrap_or_default(), CString::new(port.to_string()).unwrap_or_default());
            let e = Nw(net::nw_endpoint_create_host(h.as_ptr(), p.as_ptr()));
            net::nw_parameters_set_local_endpoint(params.0, e.0);
            net::nw_parameters_set_reuse_local_address(params.0, true);
            let l = Arc::new(Nw(net::nw_listener_create(params.0)));
            if l.0.is_null() {
                return Err(oops("no listener could be made"));
            }
            let q = queue(c"pounce.tls");
            net::nw_listener_set_queue(l.0, q.0);
            let state = Arc::new((Mutex::new((0u32, 0i32)), Condvar::new()));
            let st = state.clone();
            let changed = RcBlock::new(move |s: u32, e: Obj| {
                *lock(&st.0) = (s, if e.is_null() { 0 } else { net::nw_error_get_error_code(e) });
                st.1.notify_all()
            });
            net::nw_listener_set_state_changed_handler(l.0, ptr(&changed));
            let on = Arc::new(on);
            let young: Young = Arc::default();
            let of = young.clone();
            let came = RcBlock::new(move |c: Obj| {
                let on = on.clone();
                let c = Nw(net::nw_retain(c));
                let peer = address(c.0);
                let mut y = lock(&of);
                y.retain(|x| x.1.strong_count() > 0);
                if y.len() >= YOUNG && let Some(k) = gives_way(&y.iter().map(|x| &*x.2).collect::<Vec<_>>(), &peer) {
                    if let Some(i) = y.remove(k).1.upgrade() {
                        net::nw_connection_cancel(i.c.0)
                    }
                }
                let of = of.clone();
                let it = Stream::accept(c, peer.clone(), move |s| {
                    lock(&of).retain(|x| !std::sync::Weak::ptr_eq(&x.1, &Arc::downgrade(&s.i)));
                    on(s)
                });
                y.push((Instant::now(), it, peer))
            });
            net::nw_listener_set_new_connection_handler(l.0, ptr(&came));
            net::nw_listener_start(l.0);
            let end = Instant::now() + Duration::from_secs(5);
            let mut g = lock(&state.0);
            while !matches!(g.0, 2..=4) && Instant::now() < end {
                g = state.1.wait_timeout(g, Duration::from_millis(100)).unwrap_or_else(PoisonError::into_inner).0
            }
            if g.0 != 2 {
                let code = g.1;
                drop(g);
                net::nw_listener_cancel(l.0);
                return Err(if code == 0 { oops("the port could not be opened") } else { Error::from_raw_os_error(code) });
            }
            drop(g);
            let port = net::nw_listener_get_port(l.0);
            Ok(Listener { l, _queue: q, port, young })
        }
    }
    pub fn port(&self) -> u16 {
        self.port
    }
    /// Ends handshakes that take longer than they may; called now and then.
    pub fn sweeper(&self) -> impl Fn(Duration) + Send + 'static {
        let young = self.young.clone();
        move |most: Duration| {
            let old: Vec<Arc<Inner>> = {
                let mut y = lock(&young);
                let old = y.iter().filter(|x| x.0.elapsed() > most).filter_map(|x| x.1.upgrade()).collect();
                y.retain(|x| x.0.elapsed() <= most && x.1.strong_count() > 0);
                old
            };
            // SAFETY: they are there as long as these.
            old.iter().for_each(|i| unsafe { net::nw_connection_cancel(i.c.0) })
        }
    }
}
impl Drop for Listener {
    fn drop(&mut self) {
        // SAFETY: it is there as long as this.
        unsafe { net::nw_listener_cancel(self.l.0) }
    }
}
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}
// ------------------------------------------------------------------ one connection
#[derive(Default)]
struct Buffers {
    data: VecDeque<u8>,
    /// More was asked for and has not come yet.
    asked: bool,
    /// The other side has ended, or it went wrong.
    ended: bool,
    /// Bytes on their way out.
    out: usize,
    broken: bool,
}
struct Inner {
    c: Nw,
    _queue: Queue,
    b: Mutex<Buffers>,
    cv: Condvar,
    peer: String,
}
impl Drop for Inner {
    fn drop(&mut self) {
        // SAFETY: it is there as long as this.
        unsafe { net::nw_connection_cancel(self.c.0) }
    }
}
/// A connection; clones are the same one.
#[derive(Clone)]
pub struct Stream {
    i: Arc<Inner>,
    read_timeout: Option<Duration>,
    write_timeout: Option<Duration>,
}
const MOST: u32 = 256 << 10;
impl Stream {
    fn accept(c: Nw, peer: String, on: impl FnOnce(Stream) + Send + 'static) -> std::sync::Weak<Inner> {
        // SAFETY: as in `Listener::start`.
        unsafe {
            let q = queue(c"pounce.tls.connection");
            net::nw_connection_set_queue(c.0, q.0);
            let i = Arc::new(Inner { c, _queue: q, b: Mutex::default(), cv: Condvar::new(), peer });
            let weak = Arc::downgrade(&i);
            let young = weak.clone();
            let raw = i.c.0;
            // kept until the handshake is over, so that nobody has to hold it
            let first = Mutex::new(Some((i, on)));
            let changed = RcBlock::new(move |state: u32, _: Obj| match state {
                3 => {
                    if let Some((i, on)) = lock(&first).take() {
                        on(Stream { i, read_timeout: None, write_timeout: None })
                    }
                }
                // waiting (it cannot be reached), failed, cancelled
                1 | 4 | 5 => {
                    let gone = lock(&first).take();
                    if let Some(i) = weak.upgrade() {
                        let mut b = lock(&i.b);
                        (b.ended, b.broken) = (true, true);
                        i.cv.notify_all()
                    }
                    drop(gone)
                }
                _ => {}
            });
            net::nw_connection_set_state_changed_handler(raw, ptr(&changed));
            net::nw_connection_start(raw);
            young
        }
    }
    /// The address of the other side.
    pub fn peer(&self) -> &str {
        &self.i.peer
    }
    pub fn set_read_timeout(&mut self, t: Option<Duration>) {
        self.read_timeout = t
    }
    pub fn set_write_timeout(&mut self, t: Option<Duration>) {
        self.write_timeout = t
    }
    pub fn shutdown(&self) {
        // SAFETY: it is there as long as this.
        unsafe { net::nw_connection_cancel(self.i.c.0) }
        let mut b = lock(&self.i.b);
        (b.ended, b.broken) = (true, true);
        self.i.cv.notify_all()
    }
    /// Asks for more, once.
    fn ask(&self) {
        {
            let mut b = lock(&self.i.b);
            if b.asked || b.ended {
                return;
            }
            b.asked = true
        }
        let weak = Arc::downgrade(&self.i);
        let got = RcBlock::new(move |data: Obj, _: Obj, complete: u8, e: Obj| {
            let Some(i) = weak.upgrade() else { return };
            let mut b = lock(&i.b);
            b.asked = false;
            if !data.is_null() {
                let (mut p, mut n) = (std::ptr::null(), 0usize);
                // SAFETY: the map holds the bytes for as long as it lives; they are copied.
                unsafe {
                    let m = dispatch_data_create_map(data, &mut p, &mut n);
                    b.data.extend(std::slice::from_raw_parts(p.cast::<u8>(), n));
                    dispatch_release(m)
                }
            }
            if complete != 0 || !e.is_null() {
                b.ended = true
            }
            i.cv.notify_all()
        });
        // SAFETY: the block is copied by the connection.
        unsafe { net::nw_connection_receive(self.i.c.0, 1, MOST, ptr(&got)) }
    }
    fn wait(&self, until: Option<Instant>, done: impl Fn(&Buffers) -> bool) -> IoResult<MutexGuard<'_, Buffers>> {
        let mut b = lock(&self.i.b);
        while !done(&b) {
            let left = match until {
                None => Duration::from_secs(1),
                Some(u) => u.saturating_duration_since(Instant::now()),
            };
            if left.is_zero() {
                return Err(ErrorKind::TimedOut.into());
            }
            b = self.i.cv.wait_timeout(b, left).unwrap_or_else(PoisonError::into_inner).0
        }
        Ok(b)
    }
    /// The other side closed its end; what it sent before is still to be read.
    pub fn ended(&self) -> bool {
        self.ask();
        lock(&self.i.b).ended
    }
}
impl Read for Stream {
    fn read(&mut self, to: &mut [u8]) -> IoResult<usize> {
        if lock(&self.i.b).data.is_empty() {
            self.ask()
        }
        let mut b = self.wait(self.read_timeout.map(|t| Instant::now() + t), |b| !b.data.is_empty() || b.ended)?;
        let n = to.len().min(b.data.len());
        for (x, y) in to.iter_mut().zip(b.data.drain(..n)) {
            *x = y
        }
        Ok(n)
    }
}
impl Write for Stream {
    fn write(&mut self, from: &[u8]) -> IoResult<usize> {
        let n = from.len().min(MOST as usize);
        if n == 0 {
            return Ok(0);
        }
        // not more than a little on its way: who does not read is noticed
        let until = self.write_timeout.map(|t| Instant::now() + t);
        {
            let mut b = self.wait(until, |b| b.broken || b.out < 2 * MOST as usize)?;
            if b.broken {
                return Err(ErrorKind::BrokenPipe.into());
            }
            b.out += n
        }
        let weak = Arc::downgrade(&self.i);
        let sent = RcBlock::new(move |e: Obj| {
            let Some(i) = weak.upgrade() else { return };
            let mut b = lock(&i.b);
            b.out -= n;
            b.broken |= !e.is_null();
            i.cv.notify_all()
        });
        // SAFETY: the bytes are copied, the block too.
        unsafe {
            let d = dispatch_data_create(from.as_ptr().cast(), n, std::ptr::null_mut(), std::ptr::null());
            net::nw_connection_send(self.i.c.0, d, net::constant(c"_nw_content_context_default_message") as Obj, false, ptr(&sent));
            dispatch_release(d)
        }
        Ok(n)
    }
    fn flush(&mut self) -> IoResult<()> {
        let until = self.write_timeout.map(|t| Instant::now() + t);
        let b = self.wait(until, |b| b.broken || b.out == 0)?;
        if b.broken { Err(ErrorKind::BrokenPipe.into()) } else { Ok(()) }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn times_are_those_of_the_calendar() {
        assert_eq!(time(0)[2..], b"700101000000Z"[..]);
        assert_eq!(time(951_782_400)[2..], b"000229000000Z"[..]);
        assert_eq!(time(1_796_169_599)[2..], b"261201235959Z"[..]);
        assert_eq!(time(2_524_608_000)[2..], b"20500101000000Z"[..]);
    }
    #[test]
    fn a_certificate_belongs_to_its_key_alone() {
        let a = Identity::make(&["localhost".into(), "127.0.0.1".into()], 1_800_000_000, 800).unwrap();
        let b = Identity::load(&a.key, &a.certificate).unwrap();
        assert_eq!(a.fingerprint(), b.fingerprint());
        assert_eq!(a.fingerprint().len(), 32 * 3 - 1);
        let c = Identity::make(&["localhost".into()], 1_800_000_000, 800).unwrap();
        assert!(Identity::load(&c.key, &a.certificate).is_err() && c.fingerprint() != a.fingerprint());
        assert!(a.pem().starts_with("-----BEGIN CERTIFICATE-----\nMI"));
    }
    /// The address that holds most of the places gives its oldest, whoever comes; with one address for all (a router stands between), the oldest of all.
    #[test]
    fn who_says_nothing_makes_room() {
        let greedy: Vec<&str> = std::iter::once("10.0.0.2").chain(std::iter::repeat_n("10.0.0.9", 62)).chain(["10.0.0.3"]).collect();
        assert_eq!(gives_way(&greedy, "10.0.0.4"), Some(1), "somebody new");
        assert_eq!(gives_way(&greedy, "10.0.0.2"), Some(1), "the device that came first has its place still");
        assert_eq!(gives_way(&greedy, "10.0.0.9"), Some(1), "its own");
        assert_eq!(gives_way(&["a", "b", "c"], "d"), Some(0), "all have as many: the oldest");
        assert_eq!(gives_way(&["a", "b", "c"], "c"), Some(2), "a second one takes the place of its own first one");
        assert_eq!(gives_way(&[], "a"), None);
    }
    #[test]
    fn known_digest() {
        // FIPS 180-4, the example "abc"
        assert_eq!(sha256(b"abc")[..4], [0xba, 0x78, 0x16, 0xbf]);
    }
    /// A listener on this Mac alone: who trusts its certificate is served, who does not is not, nor who speaks an older TLS or none at all.
    #[test]
    fn who_trusts_the_certificate_is_served() {
        let id = Identity::make(&["localhost".into(), "127.0.0.1".into()], std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64, 800).unwrap();
        let l = Listener::start("127.0.0.1", 0, &id, |mut s| {
            std::thread::spawn(move || {
                s.set_read_timeout(Some(Duration::from_secs(5)));
                let mut b = vec![];
                while !b.windows(4).any(|w| w == b"\r\n\r\n") {
                    let mut x = [0; 1024];
                    match s.read(&mut x) {
                        Ok(0) | Err(_) => return,
                        Ok(n) => b.extend_from_slice(&x[..n]),
                    }
                }
                let body = format!("{} {}", s.peer(), "x".repeat(700_000));
                let _ = write!(s, "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len());
                let _ = s.flush();
                std::thread::sleep(Duration::from_millis(200));
                s.shutdown()
            });
        })
        .unwrap();
        let pem = std::env::temp_dir().join(format!("pounce-tls-{}.pem", std::process::id()));
        std::fs::write(&pem, id.pem()).unwrap();
        let curl = |more: &[&str]| {
            let o = std::process::Command::new("/usr/bin/curl").args(["-sS", "--max-time", "8"]).args(more).arg(format!("https://localhost:{}/", l.port())).output().unwrap();
            (o.status.success(), String::from_utf8_lossy(&o.stdout).len(), String::from_utf8_lossy(&o.stderr).into_owned())
        };
        let ca = pem.to_string_lossy().into_owned();
        let (ok, n, e) = curl(&["--cacert", &ca]);
        assert!(ok && n > 700_000, "{n} {e}");
        assert!(!curl(&[]).0, "nobody vouches for it");
        assert!(!curl(&["--cacert", &ca, "--tls-max", "1.2"]).0, "an older TLS");
        let mut raw = std::net::TcpStream::connect(("127.0.0.1", l.port())).unwrap();
        raw.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        raw.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut got = vec![];
        let _ = raw.read_to_end(&mut got);
        assert!(!String::from_utf8_lossy(&got).contains("HTTP/1.1"), "no TLS, no answer");
        // and it goes on for others
        assert!(curl(&["--cacert", &ca]).0);
        let port = l.port();
        drop(l);
        std::thread::sleep(Duration::from_millis(300));
        assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err(), "it is closed");
        let _ = std::fs::remove_file(pem);
    }
}
