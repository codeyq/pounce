//! MIDI devices (CoreMIDI, loaded when it is first asked for): what they send, and sending to them. Bytes are those of MIDI 1.0; what they mean is said elsewhere.
use parking_lot::Mutex;
use pn_base::sys::{self, cf};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

type Ref = u32;
type Notify = extern "C" fn(*const c_void, *mut c_void);
type Reader = extern "C" fn(*const u8, *mut c_void, *mut c_void);
mod lib {
    use super::*;
    pn_base::system! { "/System/Library/Frameworks/CoreMIDI.framework/CoreMIDI";
        fn MIDIClientCreate(name: cf::Ref, f: Option<Notify>, ctx: *mut c_void, out: *mut Ref) -> i32;
        fn MIDIClientDispose(c: Ref) -> i32;
        fn MIDIInputPortCreate(c: Ref, name: cf::Ref, f: Reader, ctx: *mut c_void, out: *mut Ref) -> i32;
        fn MIDIOutputPortCreate(c: Ref, name: cf::Ref, out: *mut Ref) -> i32;
        fn MIDIPortConnectSource(p: Ref, source: Ref, ctx: *mut c_void) -> i32;
        fn MIDIPortDisconnectSource(p: Ref, source: Ref) -> i32;
        fn MIDIGetNumberOfSources() -> usize;
        fn MIDIGetSource(i: usize) -> Ref;
        fn MIDIGetNumberOfDestinations() -> usize;
        fn MIDIGetDestination(i: usize) -> Ref;
        fn MIDIObjectGetStringProperty(o: Ref, key: cf::Ref, out: *mut cf::Ref) -> i32;
        fn MIDIObjectGetIntegerProperty(o: Ref, key: cf::Ref, out: *mut i32) -> i32;
        fn MIDISend(p: Ref, to: Ref, list: *const u8) -> i32;
        fn MIDISourceCreate(c: Ref, name: cf::Ref, out: *mut Ref) -> i32;
        fn MIDIDestinationCreate(c: Ref, name: cf::Ref, f: Reader, ctx: *mut c_void, out: *mut Ref) -> i32;
        fn MIDIReceived(source: Ref, list: *const u8) -> i32;
        fn MIDIEndpointDispose(e: Ref) -> i32;
    }
    pub(super) fn get() -> Option<&'static Api> {
        api()
    }
}
/// What happens.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Came(String),
    Gone(String),
    Bytes(String, Vec<u8>),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub name: String,
    pub sends: bool,
    pub receives: bool,
}
type On = Box<dyn Fn(News) + Send + Sync>;
type Wanted = Box<dyn Fn(&str) -> bool + Send + Sync>;
struct Shared {
    on: On,
    wanted: Wanted,
    /// Devices that are connected: their endpoint to send to, and the context of what they send.
    there: Mutex<BTreeMap<String, There>>,
    changed: AtomicBool,
    stop: AtomicBool,
    out: Mutex<(Ref, Ref)>,
}
struct There {
    source: Ref,
    destination: Ref,
    /// Who sends, for the reader; freed when nothing can come from it any more.
    who: Option<Box<Who>>,
}
struct Who {
    name: String,
    sh: std::sync::Weak<Shared>,
}
/// A list of packets with one in it (MIDIPacketList of MIDIServices.h: packed to 4 bytes).
fn packets(bytes: &[u8]) -> Vec<Vec<u8>> {
    bytes
        .chunks(60_000)
        .map(|b| {
            let mut v = Vec::with_capacity(16 + b.len());
            v.extend(1u32.to_ne_bytes());
            v.extend(0u64.to_ne_bytes());
            v.extend((b.len() as u16).to_ne_bytes());
            v.extend(b);
            v
        })
        .collect()
}
/// The bytes of a list of packets.
///
/// # Safety
/// `l` is a MIDIPacketList of the system.
unsafe fn unpack(l: *const u8) -> Vec<u8> {
    // SAFETY: as the caller says; the fields are read where the header puts them, whatever they are aligned to.
    unsafe {
        let n = l.cast::<u32>().read_unaligned();
        let mut p = l.add(4);
        let mut v = vec![];
        for _ in 0..n {
            let len = p.add(8).cast::<u16>().read_unaligned() as usize;
            v.extend_from_slice(std::slice::from_raw_parts(p.add(10), len));
            let next = p.add(10 + len) as usize;
            p = ((next + 3) & !3) as *const u8
        }
        v
    }
}
extern "C" fn notified(_: *const c_void, ctx: *mut c_void) {
    // SAFETY: the context is the `Shared` that the thread of the client holds.
    unsafe { (*(ctx as *const Shared)).changed.store(true, Ordering::Release) }
}
extern "C" fn read(list: *const u8, _: *mut c_void, who: *mut c_void) {
    // SAFETY: the list is the system's for this call; the context is a `Who` that is kept until its source is disconnected.
    unsafe {
        let w = &*(who as *const Who);
        if let Some(sh) = w.sh.upgrade() {
            (sh.on)(News::Bytes(w.name.clone(), unpack(list)))
        }
    }
}
fn property(o: Ref, key: &str) -> Option<String> {
    let mut s: cf::Ref = std::ptr::null();
    let k = cf::string(key);
    // SAFETY: what comes back is ours.
    let e = unsafe { (lib::get()?.MIDIObjectGetStringProperty)(o, k.0, &mut s) };
    let own = cf::Own(s);
    (e == 0).then(|| cf::text(own.0)).flatten()
}
fn offline(o: Ref) -> bool {
    let mut n = 0;
    let k = cf::string("offline");
    // SAFETY: a number is written.
    lib::get().is_some_and(|a| unsafe { (a.MIDIObjectGetIntegerProperty)(o, k.0, &mut n) } == 0 && n != 0)
}
/// Sources and destinations by the name that the system shows.
fn endpoints() -> BTreeMap<String, (Ref, Ref)> {
    let mut m: BTreeMap<String, (Ref, Ref)> = BTreeMap::new();
    let Some(a) = lib::get() else { return m };
    let name = |e| property(e, "displayName").filter(|n| !n.trim().is_empty()).map(|n| n.trim().replace('/', "-"));
    // SAFETY: indices below the number.
    unsafe {
        for i in 0..(a.MIDIGetNumberOfSources)() {
            let e = (a.MIDIGetSource)(i);
            if let Some(n) = name(e).filter(|_| !offline(e)) {
                m.entry(n).or_default().0 = e
            }
        }
        for i in 0..(a.MIDIGetNumberOfDestinations)() {
            let e = (a.MIDIGetDestination)(i);
            if let Some(n) = name(e).filter(|_| !offline(e)) {
                m.entry(n).or_default().1 = e
            }
        }
    }
    m
}
/// CoreMIDI calls what a client is told of on the run loop that was current when the first client of the process was made (MIDIServices.h,
/// MIDIClientCreate), for every client after it too. That first client is made here, on a thread of its own whose run loop runs as long as the process:
/// so a listener that comes after another one has gone is still told when devices come and go.
fn first() -> bool {
    static FIRST: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FIRST.get_or_init(|| {
        let Some(a) = lib::get() else { return false };
        let (tx, rx) = std::sync::mpsc::channel();
        sys::spawn("pounce.midi.told", sys::Qos::Utility, move || {
            let mut client = 0;
            let n = cf::string("Pounce");
            // SAFETY: a client without a context, never disposed of.
            let ok = unsafe { (a.MIDIClientCreate)(n.0, None, std::ptr::null_mut(), &mut client) } == 0;
            let _ = tx.send(ok);
            while ok {
                if !cf::run_for(1.0) {
                    std::thread::sleep(Duration::from_millis(200))
                }
            }
        });
        rx.recv_timeout(Duration::from_secs(10)).unwrap_or(false)
    })
}
/// Virtual devices (`Virtual`) of this program: names that it gave them, and the numbers of their endpoints.
struct Own {
    names: Vec<String>,
    ends: BTreeSet<i32>,
}
static OWN: Mutex<Own> = Mutex::new(Own { names: vec![], ends: BTreeSet::new() });
/// Tests name the virtual devices that they make, by how their names begin: where no device of the person is opened (`person::devices`), a listener begins for
/// those alone, and opens what this program made itself, not what somebody else gave such a name.
pub fn name_virtual(prefix: &str) {
    OWN.lock().names.push(prefix.into())
}
/// Does a listener begin here at all?
pub fn may_listen() -> bool {
    pn_base::person::devices() || !OWN.lock().names.is_empty()
}
fn unique(e: Ref) -> Option<i32> {
    let mut n = 0;
    let k = cf::string("uniqueID");
    // SAFETY: a number is written.
    (unsafe { (lib::get()?.MIDIObjectGetIntegerProperty)(e, k.0, &mut n) } == 0).then_some(n)
}
fn may_open(name: &str, ends: (Ref, Ref)) -> bool {
    if pn_base::person::devices() {
        return true;
    }
    let own = OWN.lock();
    own.names.iter().any(|p| name.starts_with(&**p)) && [ends.0, ends.1].iter().all(|e| *e == 0 || unique(*e).is_some_and(|u| own.ends.contains(&u)))
}
/// Listens to the devices until it is dropped.
pub struct Midi {
    sh: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Midi {
    /// `wanted`: which devices, by name. None: there is no MIDI here, or no device may be opened (`may_listen`).
    pub fn listen(wanted: impl Fn(&str) -> bool + Send + Sync + 'static, on: impl Fn(News) + Send + Sync + 'static) -> Option<Midi> {
        may_listen().then_some(())?;
        lib::get()?;
        first().then_some(())?;
        let sh = Arc::new(Shared { on: Box::new(on), wanted: Box::new(wanted), there: Mutex::default(), changed: AtomicBool::new(true), stop: AtomicBool::new(false), out: Mutex::default() });
        let own = sh.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let thread = sys::spawn("pounce.midi", sys::Qos::UserInteractive, move || run(&own, &tx));
        rx.recv_timeout(Duration::from_secs(10)).unwrap_or(false).then_some(Midi { sh, thread: Some(thread) })
    }
    pub fn devices(&self) -> Vec<Device> {
        self.sh.there.lock().iter().map(|(n, t)| Device { name: n.clone(), sends: t.source != 0, receives: t.destination != 0 }).collect()
    }
    pub fn send(&self, device: &str, bytes: &[u8]) -> bool {
        let to = self.sh.there.lock().get(device).map_or(0, |t| t.destination);
        let port = self.sh.out.lock().1;
        let Some(a) = lib::get().filter(|_| to != 0 && port != 0) else { return false };
        // SAFETY: a list of packets that lives through the call.
        packets(bytes).iter().all(|l| unsafe { (a.MIDISend)(port, to, l.as_ptr()) } == 0)
    }
}
impl Drop for Midi {
    fn drop(&mut self) {
        self.sh.stop.store(true, Ordering::Release);
        self.thread.take().map(|t| t.join());
    }
}
fn run(sh: &Arc<Shared>, tx: &std::sync::mpsc::Sender<bool>) {
    let Some(a) = lib::get() else { return };
    let (mut client, mut input, mut output) = (0, 0, 0);
    let n = cf::string("Pounce");
    // SAFETY: the context outlives the client, which is disposed of at the end of this function; all of it on this thread, whose run loop tells of changes.
    unsafe {
        let ctx = Arc::as_ptr(sh) as *mut c_void;
        let ok = (a.MIDIClientCreate)(n.0, Some(notified), ctx, &mut client) == 0 && (a.MIDIInputPortCreate)(client, n.0, read, ctx, &mut input) == 0 && (a.MIDIOutputPortCreate)(client, n.0, &mut output) == 0;
        *sh.out.lock() = (client, output);
        if ok {
            look(sh, a, input)
        }
        let _ = tx.send(ok);
        while ok && !sh.stop.load(Ordering::Acquire) {
            if !cf::run_for(0.2) {
                std::thread::sleep(Duration::from_millis(200))
            }
            look(sh, a, input)
        }
        sh.out.lock().1 = 0;
        (a.MIDIClientDispose)(client);
        sh.there.lock().clear()
    }
}
fn look(sh: &Arc<Shared>, a: &lib::Api, input: Ref) {
    if !sh.changed.swap(false, Ordering::AcqRel) {
        return;
    }
    let now: BTreeMap<String, (Ref, Ref)> = endpoints().into_iter().filter(|(n, e)| (sh.wanted)(n) && may_open(n, *e)).collect();
    let mut news = vec![];
    let mut there = sh.there.lock();
    let gone: Vec<String> = there.iter().filter(|(n, t)| now.get(*n) != Some(&(t.source, t.destination))).map(|x| x.0.clone()).collect();
    for n in gone {
        if let Some(t) = there.remove(&n) {
            // SAFETY: its source; nothing comes from it once this returns.
            unsafe { (a.MIDIPortDisconnectSource)(input, t.source) };
            drop(t.who);
            news.push(News::Gone(n))
        }
    }
    for (n, (source, destination)) in now {
        if there.contains_key(&n) {
            continue;
        }
        let who = Box::new(Who { name: n.clone(), sh: Arc::downgrade(sh) });
        if source != 0 {
            // SAFETY: the context is kept until the source is disconnected or the client disposed of.
            unsafe { (a.MIDIPortConnectSource)(input, source, (&raw const *who) as *mut c_void) };
        }
        there.insert(n.clone(), There { source, destination, who: Some(who) });
        news.push(News::Came(n))
    }
    drop(there);
    news.into_iter().for_each(|x| (sh.on)(x))
}
/// A device that is none: what Pounce sends to it is had here, what is sent from here comes to Pounce. (Other programs see it too while it is there.)
pub struct Virtual {
    client: Ref,
    source: Ref,
    destination: Ref,
    who: Box<Who>,
    _sh: Arc<Shared>,
}
impl Virtual {
    pub fn new(name: &str, on: impl Fn(Vec<u8>) + Send + Sync + 'static) -> Option<Virtual> {
        let a = lib::get()?;
        first().then_some(())?;
        let sh = Arc::new(Shared {
            on: Box::new(move |n| {
                if let News::Bytes(_, b) = n {
                    on(b)
                }
            }),
            wanted: Box::new(|_| false),
            there: Mutex::default(),
            changed: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            out: Mutex::default(),
        });
        let who = Box::new(Who { name: name.into(), sh: Arc::downgrade(&sh) });
        let n = cf::string(name);
        let mut v = Virtual { client: 0, source: 0, destination: 0, who, _sh: sh };
        // (the reader's second context is the one of the source, which a destination has none of: its first one is it)
        extern "C" fn got(list: *const u8, who: *mut c_void, _: *mut c_void) {
            read(list, std::ptr::null_mut(), who)
        }
        // (a listener that sees them asks whose they are when it is noted here)
        let mut own = OWN.lock();
        // SAFETY: the context lives as long as the client.
        let ok = unsafe {
            (a.MIDIClientCreate)(n.0, None, std::ptr::null_mut(), &mut v.client) == 0
                && (a.MIDISourceCreate)(v.client, n.0, &mut v.source) == 0
                && (a.MIDIDestinationCreate)(v.client, n.0, got, (&raw const *v.who) as *mut c_void, &mut v.destination) == 0
        };
        own.ends.extend([v.source, v.destination].into_iter().filter_map(unique));
        drop(own);
        ok.then_some(v)
    }
    /// The device sends.
    pub fn send(&self, bytes: &[u8]) {
        if let Some(a) = lib::get() {
            // SAFETY: a list of packets that lives through the call.
            packets(bytes).iter().for_each(|l| _ = unsafe { (a.MIDIReceived)(self.source, l.as_ptr()) })
        }
    }
}
impl Drop for Virtual {
    fn drop(&mut self) {
        if let Some(a) = lib::get() {
            // SAFETY: ours, once; nothing comes any more when it is disposed of.
            unsafe {
                (a.MIDIEndpointDispose)(self.source);
                (a.MIDIEndpointDispose)(self.destination);
                (a.MIDIClientDispose)(self.client);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    #[test]
    fn a_list_of_packets_there_and_back() {
        let b: Vec<u8> = (0..=255).collect();
        // SAFETY: lists that were made here.
        let back = |b: &[u8]| packets(b).iter().flat_map(|l| unsafe { unpack(l.as_ptr()) }).collect::<Vec<u8>>();
        assert_eq!(back(&b), b);
        assert_eq!(back(&vec![7; 130_000]).len(), 130_000);
    }
    /// What Cargo starts opens no device of the person: a listener does not begin, whatever it is asked for; once virtual devices are named it begins for those
    /// alone. A device that something else made with such a name (here by the system's calls, not by `Virtual`) is not opened.
    /// A virtual device: it is seen, what it sends comes, what is sent to it comes there, and it is seen to go.
    #[test]
    fn a_virtual_device_there_and_back() {
        let name = format!("Pounce loop {}", std::process::id());
        assert!(!pn_base::person::devices(), "a test may open the devices of the person");
        assert!(!may_listen() && Midi::listen(|_| true, |_| {}).is_none());
        name_virtual(&name);
        let (seen, own) = (Arc::new(Mutex::new(vec![])), name.clone());
        let s2 = seen.clone();
        let Some(m) = Midi::listen(move |n| n == own, move |n| s2.lock().push(n)) else {
            return eprintln!("this Mac has no MIDI server: not run");
        };
        assert!(m.devices().is_empty(), "no other device is opened");
        let got = Arc::new(Mutex::new(vec![]));
        let g2 = got.clone();
        let v = Virtual::new(&name, move |b| g2.lock().extend(b)).unwrap();
        let until = |f: &dyn Fn() -> bool| {
            let end = Instant::now() + Duration::from_secs(8);
            while !f() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(10))
            }
            f()
        };
        assert!(until(&|| m.devices().iter().any(|d| d.name == name && d.sends && d.receives)), "{:?}", m.devices());
        v.send(&[0xb0, 16, 65]);
        v.send(&[0xe0, 0x12, 0x34]);
        assert!(until(&|| seen.lock().iter().filter_map(|n| if let News::Bytes(_, b) = n { Some(b.clone()) } else { None }).flatten().collect::<Vec<u8>>() == [0xb0, 16, 65, 0xe0, 0x12, 0x34]), "{:?}", seen.lock());
        assert!(m.send(&name, &[0x90, 0x10, 0x7f]) && !m.send("none of that name", &[0x90, 0, 0]));
        assert!(until(&|| *got.lock() == [0x90, 0x10, 0x7f]), "{:?}", got.lock());
        drop(v);
        assert!(until(&|| m.devices().is_empty() && seen.lock().contains(&News::Gone(name.clone()))));
        // a listener after it, and a device that was made before either, are told too
        drop(m);
        let early = Virtual::new(&format!("{name} early"), |_| {}).unwrap();
        let own = name.clone();
        let again = Midi::listen(move |n| n.starts_with(&own), |_| {}).unwrap();
        let v = Virtual::new(&name, |_| {}).unwrap();
        assert!(until(&|| again.devices().len() == 2), "{:?}", again.devices());
        drop((v, early));
        assert!(until(&|| again.devices().is_empty()), "{:?}", again.devices());
        drop(again);
        let Some(a) = lib::get() else { return };
        let (n, strange) = (cf::string("Pounce"), cf::string(&format!("{name} of somebody else")));
        let (mut client, mut source) = (0, 0);
        // SAFETY: a client without a context and a source of it, disposed of below.
        let ok = unsafe { (a.MIDIClientCreate)(n.0, None, std::ptr::null_mut(), &mut client) == 0 && (a.MIDISourceCreate)(client, strange.0, &mut source) == 0 };
        let all = Midi::listen(|_| true, |_| {}).unwrap();
        let v = Virtual::new(&name, |_| {}).unwrap();
        let there = until(&|| !all.devices().is_empty());
        let seen = endpoints();
        // SAFETY: ours, once.
        unsafe { (a.MIDIClientDispose)(client) };
        assert!(ok && there && seen.len() > 1, "{:?}", seen.keys());
        assert_eq!(all.devices().iter().map(|d| &*d.name).collect::<Vec<_>>(), [&*name], "of {:?}", seen.keys());
        drop(v)
    }
}
