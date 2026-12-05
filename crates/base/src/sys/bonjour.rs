//! Names of services on the local network (`dns_sd.h`, part of libSystem): announcing one, and finding those that others announce.
use std::ffi::{CStr, CString, c_char, c_void};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

type Service = *mut c_void;
type Browsed = extern "C" fn(Service, u32, u32, i32, *const c_char, *const c_char, *const c_char, *mut c_void);
type Resolved = extern "C" fn(Service, u32, u32, i32, *const c_char, *const c_char, u16, u16, *const u8, *mut c_void);
unsafe extern "C" {
    fn DNSServiceRegister(s: *mut Service, flags: u32, interface: u32, name: *const c_char, kind: *const c_char, domain: *const c_char, host: *const c_char, port_be: u16, txt_n: u16, txt: *const c_void, f: *const c_void, ctx: *mut c_void) -> i32;
    fn DNSServiceBrowse(s: *mut Service, flags: u32, interface: u32, kind: *const c_char, domain: *const c_char, f: Browsed, ctx: *mut c_void) -> i32;
    fn DNSServiceResolve(s: *mut Service, flags: u32, interface: u32, name: *const c_char, kind: *const c_char, domain: *const c_char, f: Resolved, ctx: *mut c_void) -> i32;
    fn DNSServiceRefSockFD(s: Service) -> i32;
    fn DNSServiceProcessResult(s: Service) -> i32;
    fn DNSServiceRefDeallocate(s: Service);
}
/// Where it is told: on this Mac alone (kDNSServiceInterfaceIndexLocalOnly), or on every network that this Mac is in.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Reach {
    ThisMac,
    Network,
}
impl Reach {
    fn index(self) -> u32 {
        if self == Reach::ThisMac { u32::MAX } else { 0 }
    }
}
struct Ref(Service);
// SAFETY: a connection to the daemon; it is used by one thread at a time.
unsafe impl Send for Ref {}
impl Drop for Ref {
    fn drop(&mut self) {
        // SAFETY: ours, once.
        unsafe { DNSServiceRefDeallocate(self.0) }
    }
}
/// Announced until it is dropped.
pub struct Announced(#[allow(dead_code)] Ref);
/// `_osc._udp` on this port under that name.
pub fn announce(name: &str, kind: &str, port: u16, reach: Reach) -> Option<Announced> {
    let (n, k) = (CString::new(name).ok()?, CString::new(kind).ok()?);
    let mut s: Service = std::ptr::null_mut();
    // SAFETY: valid C strings; without a callback nothing is called back.
    let e = unsafe { DNSServiceRegister(&mut s, 0, reach.index(), n.as_ptr(), k.as_ptr(), std::ptr::null(), std::ptr::null(), port.to_be(), 0, std::ptr::null(), std::ptr::null(), std::ptr::null_mut()) };
    (e == 0 && !s.is_null()).then(|| Announced(Ref(s)))
}
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub name: String,
    pub host: String,
    pub port: u16,
}
struct Seen {
    names: Mutex<Vec<(String, String, u32, bool)>>,
}
extern "C" fn browsed(_: Service, flags: u32, interface: u32, e: i32, name: *const c_char, _: *const c_char, domain: *const c_char, ctx: *mut c_void) {
    if e != 0 {
        return;
    }
    // SAFETY: the texts are the daemon's for this call, the context lives as long as the browsing.
    unsafe {
        let s = &*(ctx as *const Seen);
        let (n, d) = (CStr::from_ptr(name).to_string_lossy().into_owned(), CStr::from_ptr(domain).to_string_lossy().into_owned());
        let mut v = s.names.lock().unwrap_or_else(PoisonError::into_inner);
        v.retain(|x| x.0 != n || x.2 != interface);
        if flags & 2 != 0 {
            v.push((n, d, interface, false))
        }
    }
}
extern "C" fn resolved(_: Service, _: u32, _: u32, e: i32, _: *const c_char, host: *const c_char, port_be: u16, _: u16, _: *const u8, ctx: *mut c_void) {
    if e == 0 {
        // SAFETY: as above.
        unsafe { *(ctx as *mut Option<(String, u16)>) = Some((CStr::from_ptr(host).to_string_lossy().into_owned(), u16::from_be(port_be))) }
    }
}
/// Waits for news of the daemon.
fn ready(s: &Ref, ms: i32) -> bool {
    // SAFETY: one descriptor, its length said.
    unsafe {
        let mut p = libc::pollfd { fd: DNSServiceRefSockFD(s.0), events: libc::POLLIN, revents: 0 };
        libc::poll(&mut p, 1, ms) > 0 && DNSServiceProcessResult(s.0) == 0
    }
}
/// Looks for services for so long; those that were found, with their place.
pub fn browse(kind: &str, reach: Reach, time: std::time::Duration, stop: &AtomicBool) -> Vec<Found> {
    let Ok(k) = CString::new(kind) else { return vec![] };
    let seen = Arc::new(Seen { names: Mutex::default() });
    let mut s: Service = std::ptr::null_mut();
    // SAFETY: the context outlives the reference, which is let go of before this function ends.
    let e = unsafe { DNSServiceBrowse(&mut s, 0, reach.index(), k.as_ptr(), std::ptr::null(), browsed, Arc::as_ptr(&seen) as *mut c_void) };
    if e != 0 {
        return vec![];
    }
    let s = Ref(s);
    let end = std::time::Instant::now() + time;
    let mut out: Vec<Found> = vec![];
    while std::time::Instant::now() < end && !stop.load(Ordering::Acquire) {
        ready(&s, 50);
        let next = {
            let mut v = seen.names.lock().unwrap_or_else(PoisonError::into_inner);
            v.iter_mut().find(|x| !x.3).map(|x| {
                x.3 = true;
                x.clone()
            })
        };
        let Some((name, domain, interface, _)) = next else { continue };
        let (Ok(n), Ok(d)) = (CString::new(name.clone()), CString::new(domain)) else { continue };
        let mut place: Option<(String, u16)> = None;
        let mut r: Service = std::ptr::null_mut();
        // SAFETY: `place` outlives the reference.
        let e = unsafe { DNSServiceResolve(&mut r, 0, interface, n.as_ptr(), k.as_ptr(), d.as_ptr(), resolved, (&raw mut place).cast()) };
        if e != 0 {
            continue;
        }
        let r = Ref(r);
        for _ in 0..4 {
            if ready(&r, 100) && place.is_some() {
                break;
            }
        }
        drop(r);
        if let Some((host, port)) = place.filter(|p| !out.iter().any(|f| f.name == name && f.port == p.1)) {
            out.push(Found { name, host, port })
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    /// On this Mac alone: announced, found with its port, gone when it is let go of.
    #[test]
    fn announced_and_found() {
        let name = format!("Pounce test {}", std::process::id());
        let a = announce(&name, "_osc._udp", 45_678, Reach::ThisMac).expect("the daemon answers");
        let stop = AtomicBool::new(false);
        let look = || browse("_osc._udp", Reach::ThisMac, std::time::Duration::from_secs(2), &stop).into_iter().find(|f| f.name == name);
        let f = (0..4).find_map(|_| look()).expect("it is found");
        assert_eq!(f.port, 45_678, "{f:?}");
        drop(a);
        assert!((0..4).any(|_| look().is_none()), "it is gone");
    }
}
