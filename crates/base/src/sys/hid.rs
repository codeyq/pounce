//! Controllers that speak HID (IOKit): jog wheels, macro pads, game controllers, 3D mice. Keyboards, mice, headsets and telephones, and whatever Apple builds into
//! a Mac are never opened, and nothing else before whoever listens has said so (`May`). What an element is called comes from its usage (USB HID Usage Tables 1.5: 4 Generic Desktop Page 0x01, 12 Button Page 0x09).
use super::cf::{self, Own, Ref};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOHIDManagerCreate(a: Ref, options: u32) -> Ref;
    fn IOHIDManagerSetDeviceMatching(m: Ref, matching: Ref);
    fn IOHIDManagerRegisterDeviceMatchingCallback(m: Ref, f: extern "C" fn(*mut c_void, i32, *mut c_void, Ref), ctx: *mut c_void);
    fn IOHIDManagerRegisterDeviceRemovalCallback(m: Ref, f: extern "C" fn(*mut c_void, i32, *mut c_void, Ref), ctx: *mut c_void);
    fn IOHIDManagerScheduleWithRunLoop(m: Ref, l: Ref, mode: Ref);
    fn IOHIDManagerUnscheduleFromRunLoop(m: Ref, l: Ref, mode: Ref);
    fn IOHIDDeviceGetProperty(d: Ref, key: Ref) -> Ref;
    fn IOHIDDeviceCopyMatchingElements(d: Ref, matching: Ref, options: u32) -> Ref;
    fn IOHIDDeviceOpen(d: Ref, options: u32) -> i32;
    fn IOHIDDeviceClose(d: Ref, options: u32) -> i32;
    fn IOHIDDeviceRegisterInputValueCallback(d: Ref, f: Option<extern "C" fn(*mut c_void, i32, *mut c_void, Ref)>, ctx: *mut c_void);
    fn IOHIDDeviceScheduleWithRunLoop(d: Ref, l: Ref, mode: Ref);
    fn IOHIDDeviceUnscheduleFromRunLoop(d: Ref, l: Ref, mode: Ref);
    fn IOHIDDeviceSetReport(d: Ref, kind: u32, id: isize, data: *const u8, n: isize) -> i32;
    fn IOHIDValueGetElement(v: Ref) -> Ref;
    fn IOHIDValueGetIntegerValue(v: Ref) -> isize;
    fn IOHIDElementGetUsagePage(e: Ref) -> u32;
    fn IOHIDElementGetUsage(e: Ref) -> u32;
    fn IOHIDElementGetLogicalMin(e: Ref) -> isize;
    fn IOHIDElementGetLogicalMax(e: Ref) -> isize;
    fn IOHIDElementIsRelative(e: Ref) -> bool;
    fn IOHIDElementGetDevice(e: Ref) -> Ref;
}
/// One movement of a control.
#[derive(Clone, Debug, PartialEq)]
pub struct Moved {
    pub device: String,
    pub control: String,
    pub value: i64,
    pub range: (i64, i64),
    pub relative: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Came(String),
    Gone(String),
    Moved(Moved),
    /// A device cannot be opened: macOS wants the person's word for it first, or another program has it.
    Refused(String),
    /// A device that nobody has said yes to: it stays closed until then (`Hid::again`).
    Asks(Seen),
}
/// What becomes of a device that could be opened.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum May {
    Open,
    /// It stays closed and is told.
    Ask,
    /// It stays closed; the answer may be another one later.
    Wait,
    Never,
}
/// What an element is called.
pub fn control(page: u32, usage: u32) -> String {
    let axis = |n: u32| ["x", "y", "z", "rx", "ry", "rz", "slider", "dial", "wheel", "hat"].get(n as usize).copied();
    match (page, usage) {
        (1, 0x30..=0x39) => axis(usage - 0x30).unwrap_or("axis").to_string(),
        (9, n) => format!("button/{n}"),
        (p, u) => format!("usage/{p:x}:{u:x}"),
    }
}
/// What a device says of itself before it is opened.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    pub vendor: i64,
    /// The maker's number of the product.
    pub model: i64,
    pub product: String,
    /// What it says it is (page, usage): every pair that it names, not the first alone.
    pub usages: Vec<(i64, i64)>,
    /// The usage pages of its elements.
    pub pages: Vec<u32>,
}
impl Seen {
    pub fn name(&self) -> String {
        let n = self.product.trim().replace('/', "-");
        if n.is_empty() { "Controller".into() } else { n }
    }
    /// What an answer about it is kept under: another product of the same name is another one.
    pub fn key(&self) -> String {
        format!("{:04x}:{:04x} {}", self.vendor, self.model, self.name())
    }
}
/// What can be opened: game pads, joysticks, multi-axis controllers, and consumer controls (jog wheels, macro pads). Nothing of Apple's, nothing that a person
/// types or points with (one that names a keyboard, a keypad, a mouse or a pointer among what it is, or that has keys of a keyboard, page 7, in it), and nothing
/// that a person speaks and hears with: a headset is a consumer control too, with buttons of a telephone (page 0x0B) beside.
pub fn wanted(s: &Seen) -> bool {
    const HANDS: [(i64, i64); 4] = [(1, 1), (1, 2), (1, 6), (1, 7)];
    const CONTROLS: [(i64, i64); 5] = [(1, 4), (1, 5), (1, 8), (1, 0x0e), (0x0c, 1)];
    const THEIRS: [i64; 2] = [7, 0x0b];
    let apple = matches!(s.vendor, 0x05ac | 0x004c);
    let theirs = s.pages.iter().any(|p| THEIRS.contains(&(*p as i64))) || s.usages.iter().any(|u| THEIRS.contains(&u.0) || HANDS.contains(u));
    !apple && !theirs && s.usages.iter().any(|u| CONTROLS.contains(u))
}
/// Devices that this program has opened.
static OPENED: AtomicUsize = AtomicUsize::new(0);
pub fn opened() -> usize {
    OPENED.load(Ordering::Acquire)
}
struct Open {
    device: Own,
    name: String,
    seen: Seen,
}
struct Shared {
    on: Box<dyn Fn(News) + Send + Sync>,
    may: Box<dyn Fn(&Seen) -> May + Send + Sync>,
    open: Mutex<HashMap<usize, Open>>,
    /// Those that stay closed for now.
    waits: Mutex<HashMap<usize, (Own, Seen)>>,
    again: AtomicBool,
    stop: AtomicBool,
}
impl Shared {
    fn open(&self) -> std::sync::MutexGuard<'_, HashMap<usize, Open>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn waits(&self) -> std::sync::MutexGuard<'_, HashMap<usize, (Own, Seen)>> {
        self.waits.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// When the answers may be others now: what is open and may not be is closed (`close`), and those that stayed closed come back, to be offered again.
    fn over(&self, close: impl Fn(&Own)) -> Vec<(usize, Seen)> {
        if !self.again.swap(false, Ordering::AcqRel) {
            return vec![];
        }
        let wait: Vec<(usize, Seen)> = self.waits().iter().map(|(at, (_, s))| (*at, s.clone())).collect();
        let shut: Vec<usize> = self.open().iter().filter(|(_, o)| (self.may)(&o.seen) != May::Open).map(|o| *o.0).collect();
        for at in shut {
            let Some(o) = self.open().remove(&at) else { continue };
            close(&o.device);
            self.waits().insert(at, (o.device, o.seen));
            (self.on)(News::Gone(o.name))
        }
        wait
    }
}
fn property(d: Ref, key: &str) -> Ref {
    let k = cf::string(key);
    // SAFETY: a device, and a text as its key; what comes back stays the device's.
    unsafe { IOHIDDeviceGetProperty(d, k.0) }
}
fn seen(d: Ref) -> Seen {
    let n = |k| cf::whole(property(d, k)).unwrap_or(0);
    let pair = |p: &Ref| Some((cf::whole(cf::entry(*p, "DeviceUsagePage"))?, cf::whole(cf::entry(*p, "DeviceUsage"))?));
    let mut usages = vec![(n("PrimaryUsagePage"), n("PrimaryUsage"))];
    usages.extend(cf::list(property(d, "DeviceUsagePairs")).iter().filter_map(pair));
    // SAFETY: a device that need not be open for it; the list is ours, its elements are the list's.
    let pages = unsafe {
        let all = Own(IOHIDDeviceCopyMatchingElements(d, std::ptr::null(), 0));
        cf::list(all.0).into_iter().map(|e| IOHIDElementGetUsagePage(e)).collect()
    };
    Seen { vendor: n("VendorID"), model: n("ProductID"), product: cf::text(property(d, "Product")).unwrap_or_else(|| "Controller".into()), usages, pages }
}
/// A device is there: it is opened where it is wanted and somebody has said yes. `keep` holds it without opening it, `open` is the system's call (None: refused).
fn met(sh: &Shared, at: usize, s: &Seen, keep: impl FnOnce() -> Own, open: impl FnOnce() -> Option<Own>) {
    if !wanted(s) {
        return;
    }
    match (sh.may)(s) {
        May::Never => return,
        m @ (May::Ask | May::Wait) => {
            let new = sh.waits().insert(at, (keep(), s.clone())).is_none();
            if new && m == May::Ask {
                (sh.on)(News::Asks(s.clone()))
            }
            return;
        }
        May::Open => drop(sh.waits().remove(&at)),
    }
    let mut there = sh.open();
    let base = s.name();
    let mut name = base.clone();
    for n in 2.. {
        if !there.values().any(|x| x.name == name) {
            break;
        }
        name = format!("{base} {n}")
    }
    let Some(d) = open() else {
        drop(there);
        (sh.on)(News::Refused(name));
        return;
    };
    OPENED.fetch_add(1, Ordering::AcqRel);
    there.insert(at, Open { device: d, name: name.clone(), seen: s.clone() });
    drop(there);
    (sh.on)(News::Came(name))
}
extern "C" fn came(ctx: *mut c_void, _: i32, _: *mut c_void, d: Ref) {
    // SAFETY: the context is the `Shared` that the thread of `run` holds while its run loop turns.
    let sh = unsafe { &*(ctx as *const Shared) };
    offer(sh, d, &seen(d))
}
/// On the thread of `run`.
#[cfg_attr(test, allow(dead_code))]
fn offer(sh: &Shared, d: Ref, s: &Seen) {
    let ctx = sh as *const Shared as *mut c_void;
    // SAFETY: the device lives while it is kept.
    let keep = || unsafe { Own::keep(d) };
    // SAFETY: the same; 0 = shared with others, never seized.
    met(sh, d as usize, s, keep, || unsafe {
        if IOHIDDeviceOpen(d, 0) != 0 {
            return None;
        }
        IOHIDDeviceRegisterInputValueCallback(d, Some(value), ctx);
        IOHIDDeviceScheduleWithRunLoop(d, cf::run_loop(), cf::kCFRunLoopDefaultMode);
        Some(Own::keep(d))
    })
}
extern "C" fn gone(ctx: *mut c_void, _: i32, _: *mut c_void, d: Ref) {
    // SAFETY: as in `came`.
    let sh = unsafe { &*(ctx as *const Shared) };
    sh.waits().remove(&(d as usize));
    let was = sh.open().remove(&(d as usize));
    if let Some(o) = was {
        (sh.on)(News::Gone(o.name))
    }
}
extern "C" fn value(ctx: *mut c_void, _: i32, _: *mut c_void, v: Ref) {
    // SAFETY: as in `came`; the value and its element are the system's for the length of this call.
    unsafe {
        let sh = &*(ctx as *const Shared);
        let e = IOHIDValueGetElement(v);
        let (page, usage) = (IOHIDElementGetUsagePage(e), IOHIDElementGetUsage(e));
        // (arrays of a report say nothing by themselves)
        if usage == u32::MAX || page == 0 {
            return;
        }
        let d = IOHIDElementGetDevice(e);
        let Some(device) = sh.open().get(&(d as usize)).map(|x| x.name.clone()) else { return };
        let m = Moved {
            device,
            control: control(page, usage),
            value: IOHIDValueGetIntegerValue(v) as i64,
            range: (IOHIDElementGetLogicalMin(e) as i64, IOHIDElementGetLogicalMax(e) as i64),
            relative: IOHIDElementIsRelative(e),
        };
        (sh.on)(News::Moved(m))
    }
}
/// Listens until it is dropped.
pub struct Hid {
    sh: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
}
/// Who tells of devices until the listener stops: the system, and in the tests of this crate a stand-in that knows no real one.
#[cfg(not(test))]
const SYSTEM: fn(&Arc<Shared>) = run;
#[cfg(test)]
const SYSTEM: fn(&Arc<Shared>) = tests::stand_in;
impl Hid {
    /// `may`: which devices are opened; no other one is. None: no device is opened here (`person::devices`), the system is not even asked which there are.
    pub fn listen(may: impl Fn(&Seen) -> May + Send + Sync + 'static, on: impl Fn(News) + Send + Sync + 'static) -> Option<Hid> {
        crate::person::devices().then(|| Hid::begin(may, on))
    }
    fn begin(may: impl Fn(&Seen) -> May + Send + Sync + 'static, on: impl Fn(News) + Send + Sync + 'static) -> Hid {
        let sh = Arc::new(Shared { on: Box::new(on), may: Box::new(may), open: Mutex::default(), waits: Mutex::default(), again: AtomicBool::new(false), stop: AtomicBool::new(false) });
        let own = sh.clone();
        let thread = super::spawn("pounce.hid", super::Qos::UserInteractive, move || SYSTEM(&own));
        Hid { sh, thread: Some(thread) }
    }
    /// Somebody has answered: those that stayed closed are looked at again.
    pub fn again(&self) {
        self.sh.again.store(true, Ordering::Release)
    }
    /// A report to a device.
    pub fn send(&self, device: &str, id: u8, data: &[u8]) -> bool {
        let open = self.sh.open();
        let Some(Open { device: d, .. }) = open.values().find(|x| x.name == device) else { return false };
        // SAFETY: the device is open and kept; 1 = an output report.
        unsafe { IOHIDDeviceSetReport(d.0, 1, id as isize, data.as_ptr(), data.len() as isize) == 0 }
    }
}
impl Drop for Hid {
    fn drop(&mut self) {
        self.sh.stop.store(true, Ordering::Release);
        self.thread.take().map(|t| t.join());
    }
}
/// On the thread of `run`.
#[cfg_attr(test, allow(dead_code))]
fn shut(d: &Own) {
    // SAFETY: a device that was opened on this thread and is still kept.
    unsafe {
        IOHIDDeviceRegisterInputValueCallback(d.0, None, std::ptr::null_mut());
        IOHIDDeviceUnscheduleFromRunLoop(d.0, cf::run_loop(), cf::kCFRunLoopDefaultMode);
        IOHIDDeviceClose(d.0, 0);
    }
}
#[cfg_attr(test, allow(dead_code))]
fn run(sh: &Arc<Shared>) {
    let ctx = Arc::as_ptr(sh) as *mut c_void;
    // SAFETY: the manager and its devices are used on this thread alone, and `sh` outlives them.
    unsafe {
        let m = Own(IOHIDManagerCreate(std::ptr::null(), 0));
        if m.0.is_null() {
            return;
        }
        // all of them are told; `wanted` chooses. The manager itself is never opened: that would open them all
        IOHIDManagerSetDeviceMatching(m.0, std::ptr::null());
        IOHIDManagerRegisterDeviceMatchingCallback(m.0, came, ctx);
        IOHIDManagerRegisterDeviceRemovalCallback(m.0, gone, ctx);
        IOHIDManagerScheduleWithRunLoop(m.0, cf::run_loop(), cf::kCFRunLoopDefaultMode);
        while !sh.stop.load(Ordering::Acquire) {
            if !cf::run_for(0.25) {
                std::thread::sleep(std::time::Duration::from_millis(250))
            }
            for (d, s) in sh.over(shut) {
                // (one that has gone meanwhile is not among them any more)
                offer(sh, d as Ref, &s)
            }
        }
        sh.waits().clear();
        sh.open().drain().for_each(|o| shut(&o.1.device));
        IOHIDManagerUnscheduleFromRunLoop(m.0, cf::run_loop(), cf::kCFRunLoopDefaultMode);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// (vendor, product, what it says it is, usage pages of its elements)
    type Made = (i64, &'static str, &'static [(i64, i64)], &'static [u32]);
    const JOG: Made = (0x0b33, "Jog wheel", &[(0x0c, 1)], &[1, 9, 0x0c]);
    const PAD: Made = (0x046d, "Game pad", &[(1, 5)], &[1, 9]);
    const THERE: [Made; 11] = [
        JOG,
        // what says first that it is a consumer control, and then that it is a keyboard, a keypad, a mouse, a pointer
        (0x3434, "Keyboard", &[(0x0c, 1), (1, 0x80), (1, 6)], &[1, 7, 0x0c]),
        (0x3434, "Keypad", &[(0x0c, 1), (1, 7)], &[0x0c]),
        (0x046d, "Mouse", &[(0x0c, 1), (1, 2)], &[1, 9, 0x0c]),
        (0x046d, "Pointer", &[(1, 5), (1, 1)], &[1]),
        // keys of a keyboard in something that does not say it is one
        (0x1234, "Macro keys", &[(0x0c, 1)], &[7, 0x0c]),
        (0x1234, "Keys by page", &[(0x0c, 1), (7, 0)], &[]),
        (0x05ac, "Keys of a Mac", &[(0x0c, 1)], &[0x0c]),
        // a headset: volume and play, and the buttons of a telephone, whether it says so first or only has them
        (0x0b0e, "Headset", &[(0x0c, 1), (0x0b, 5)], &[0x0b, 0x0c]),
        (0x047f, "Headset by its buttons", &[(0x0c, 1)], &[0x0b, 0x0c]),
        PAD,
    ];
    fn made(d: &Made) -> Seen {
        Seen { vendor: d.0, model: 1, product: d.1.into(), usages: d.2.to_vec(), pages: d.3.to_vec() }
    }
    static ASKED: AtomicUsize = AtomicUsize::new(0);
    static CALLED: Mutex<Vec<&str>> = Mutex::new(vec![]);
    /// In place of the system: devices that are none, and what is opened of them.
    pub fn stand_in(sh: &Arc<Shared>) {
        ASKED.fetch_add(1, Ordering::AcqRel);
        let call = |n: usize| {
            let d = &THERE[n - 1];
            met(sh, n, &made(d), || Own(std::ptr::null()), || {
                CALLED.lock().unwrap().push(d.1);
                Some(Own(std::ptr::null()))
            })
        };
        (1..=THERE.len()).for_each(call);
        while !sh.stop.load(Ordering::Acquire) {
            sh.over(|_| CALLED.lock().unwrap().push("closed")).into_iter().for_each(|x| call(x.0));
            std::thread::sleep(std::time::Duration::from_millis(1))
        }
        sh.waits().clear();
        sh.open().clear()
    }
    /// What Cargo starts opens no device: a listener does not begin, whatever it is asked for, and the system is not asked which there are. Where it may begin,
    /// the stand-in for the system's call says that a jog wheel and a game pad are opened, by their names, and nothing that a person types or points with.
    #[test]
    fn nothing_of_this_mac_is_opened_here() {
        assert!(!crate::person::devices(), "a test may open the devices of the person");
        assert!(Hid::listen(|_| May::Open, |_| {}).is_none());
        assert_eq!((ASKED.load(Ordering::Acquire), opened()), (0, 0));
        assert!(CALLED.lock().unwrap().is_empty());
        let (tx, rx) = std::sync::mpsc::channel();
        let tx = Mutex::new(tx);
        let h = Hid::begin(|_| May::Open, move |n| tx.lock().unwrap().send(n).unwrap());
        let news: Vec<News> = (0..2).map(|_| rx.recv_timeout(std::time::Duration::from_secs(20)).unwrap()).collect();
        assert_eq!(news, [News::Came("Jog wheel".into()), News::Came("Game pad".into())]);
        drop(h);
        assert_eq!((*CALLED.lock().unwrap()).as_slice(), ["Jog wheel", "Game pad"]);
        assert_eq!((ASKED.load(Ordering::Acquire), opened()), (1, 2));
        drop(Hid::begin(|_| May::Never, |_| {}));
        assert_eq!(opened(), 2, "what nobody wants is not opened");
        // one that nobody has said yes to is told, once, and stays closed; after the yes it is opened, and no other
        let yes = Arc::new(Mutex::new(String::new()));
        let (tx, rx) = std::sync::mpsc::channel();
        let (tx, y2) = (Mutex::new(tx), yes.clone());
        let h = Hid::begin(move |s| if *y2.lock().unwrap() == s.key() { May::Open } else { May::Ask }, move |n| tx.lock().unwrap().send(n).unwrap());
        let asks: Vec<News> = (0..2).map(|_| rx.recv_timeout(std::time::Duration::from_secs(20)).unwrap()).collect();
        assert_eq!(asks, [News::Asks(made(&JOG)), News::Asks(made(&PAD))]);
        assert_eq!(opened(), 2);
        h.again();
        std::thread::sleep(std::time::Duration::from_millis(60));
        assert!(rx.try_recv().is_err() && opened() == 2, "no yes: nothing is opened, and nobody is asked again");
        *yes.lock().unwrap() = made(&PAD).key();
        h.again();
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(20)).unwrap(), News::Came("Game pad".into()));
        assert_eq!((*CALLED.lock().unwrap()).last(), Some(&"Game pad"));
        // and closed when the answer is another one
        yes.lock().unwrap().clear();
        h.again();
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(20)).unwrap(), News::Gone("Game pad".into()));
        drop(h);
        assert_eq!((opened(), (*CALLED.lock().unwrap()).last()), (3, Some(&"closed")));
    }
    /// Keyboards, mice and Apple's own are not opened, whatever else they say they are.
    #[test]
    fn what_is_opened() {
        let w = |vendor, usages: &[(i64, i64)]| wanted(&Seen { vendor, usages: usages.to_vec(), ..Default::default() });
        assert!(w(0x0b33, &[(0x0c, 1)]), "a jog wheel");
        assert!(w(0x046d, &[(1, 5)]) && w(0x256f, &[(1, 8)]) && w(0x0fd9, &[(0x0c, 1)]));
        assert!(!w(0x05ac, &[(0x0c, 1)]), "the keys of a Mac");
        assert!(!w(0x0b0e, &[(0x0c, 1), (0x0b, 5)]), "a headset");
        assert!(!w(0x046d, &[(1, 6), (0x0c, 1)]) && !w(0x046d, &[(1, 2)]) && !w(0x1234, &[(0xff00, 1)]));
        let all: Vec<&str> = THERE.iter().filter(|d| wanted(&made(d))).map(|d| d.1).collect();
        assert_eq!(all, [JOG.1, PAD.1]);
        assert_eq!([control(1, 0x30), control(1, 0x37), control(9, 12), control(0xc, 0xe9)], ["x", "dial", "button/12", "usage/c:e9"]);
    }
}
