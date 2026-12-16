//! The only unsafe corner of pn-base: thread QoS/naming and local time formatting.
#![allow(unsafe_code)]

pub mod bonjour;
pub mod cf;
pub mod cipher;
pub mod hid;
pub mod js;
pub mod keys;
pub mod lazy;
pub mod net;
pub mod sqlite;
pub mod tls;
pub mod working;
pub use working::{Working, working, working_now};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Qos {
    UserInteractive,
    UserInitiated,
    Utility,
    Background,
}
/// Set the scheduling class of the calling thread (P-core vs E-core placement).
pub fn set_thread_qos(q: Qos) {
    unsafe extern "C" {
        fn pthread_set_qos_class_self_np(qos: u32, rel: i32) -> i32;
    }
    unsafe { pthread_set_qos_class_self_np(class(q), 0) };
}
/// What the calling thread has used of a core so far. What the code costs, whatever else the machine does.
pub fn thread_time() -> std::time::Duration {
    unsafe extern "C" {
        fn clock_gettime_nsec_np(clock: u32) -> u64;
    }
    const CLOCK_THREAD_CPUTIME_ID: u32 = 16;
    // SAFETY: a number in, a number out.
    std::time::Duration::from_nanos(unsafe { clock_gettime_nsec_np(CLOCK_THREAD_CPUTIME_ID) })
}
/// The scheduling class of the calling thread.
pub fn thread_qos() -> Qos {
    unsafe extern "C" {
        fn qos_class_self() -> u32;
    }
    // SAFETY: no arguments, reads the calling thread's class.
    match unsafe { qos_class_self() } {
        0x21 => Qos::UserInteractive,
        0x11 => Qos::Utility,
        0x09 => Qos::Background,
        // user initiated, default and unspecified threads are high enough
        _ => Qos::UserInitiated,
    }
}
/// Processor time of the calling thread.
pub fn thread_cpu() -> std::time::Duration {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: `t` is one writable timespec.
    match unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut t) } {
        0 => std::time::Duration::new(t.tv_sec.max(0) as u64, t.tv_nsec.max(0) as u32),
        _ => std::time::Duration::ZERO,
    }
}
/// Runs `f` with the calling thread at least in class `q`: work that others may have to wait for (shader compilation is one queue per
/// process, and its service inherits the caller's class) must not starve behind anything else on a busy machine.
pub fn at_least<R>(q: Qos, f: impl FnOnce() -> R) -> R {
    let now = thread_qos();
    if (now as u8) <= (q as u8) {
        return f();
    }
    struct Back(Qos);
    impl Drop for Back {
        fn drop(&mut self) {
            set_thread_qos(self.0);
        }
    }
    let _back = Back(now);
    set_thread_qos(q);
    f()
}
/// Spawn a named thread with a QoS class; it has the home of the calling thread.
pub fn spawn<F: FnOnce() + Send + 'static>(name: &str, q: Qos, f: F) -> std::thread::JoinHandle<()> {
    let home = crate::own_home();
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            set_thread_qos(q);
            crate::set_own_home(home);
            f()
        })
        .expect("spawn thread")
}
/// The same inside of a scope: what is there only for a while can be used.
pub fn spawn_in<'s, T: Send + 's>(scope: &'s std::thread::Scope<'s, '_>, name: &str, q: Qos, f: impl FnOnce() -> T + Send + 's) -> std::thread::ScopedJoinHandle<'s, T> {
    let home = crate::own_home();
    std::thread::Builder::new()
        .name(name.into())
        .spawn_scoped(scope, move || {
            set_thread_qos(q);
            crate::set_own_home(home);
            f()
        })
        .expect("spawn thread")
}
/// Work that others may come to wait for. The thread that does it enters; whoever waits lifts that thread, also when it is of a low class and
/// does not get to run on a busy machine (it could not raise itself then).
#[derive(Default)]
pub struct Waited(std::sync::Mutex<Option<(libc::pthread_t, Option<Override>)>>);
struct Override(*mut std::ffi::c_void);
// SAFETY: an override is a token; any thread may end it.
unsafe impl Send for Override {}
impl Drop for Override {
    fn drop(&mut self) {
        unsafe extern "C" {
            fn pthread_override_qos_class_end_np(o: *mut std::ffi::c_void) -> i32;
        }
        // SAFETY: started once, ended once, while its thread is inside of `Waited`.
        unsafe { pthread_override_qos_class_end_np(self.0) };
    }
}
/// Dropped on the thread that entered.
pub struct Inside<'a>(&'a Waited, std::marker::PhantomData<*const ()>);
impl Waited {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<(libc::pthread_t, Option<Override>)>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn enter(&self) -> Inside<'_> {
        // SAFETY: no arguments, names the calling thread.
        *self.lock() = Some((unsafe { libc::pthread_self() }, None));
        Inside(self, std::marker::PhantomData)
    }
    /// The thread that is in runs at least in this class until it leaves. False when nobody is in.
    pub fn lift(&self, q: Qos) -> bool {
        unsafe extern "C" {
            fn pthread_override_qos_class_start_np(t: libc::pthread_t, qos: u32, rel: i32) -> *mut std::ffi::c_void;
        }
        let mut g = self.lock();
        let Some((t, o)) = g.as_mut() else { return false };
        if o.is_none() {
            // SAFETY: the thread is alive: it cannot leave while the lock is held.
            let p = unsafe { pthread_override_qos_class_start_np(*t, class(q), 0) };
            *o = (!p.is_null()).then_some(Override(p));
        }
        o.is_some()
    }
}
impl Drop for Inside<'_> {
    fn drop(&mut self) {
        // ends the override as well
        *self.0.lock() = None;
    }
}
/// Priority at which the system schedules the calling thread at the moment.
pub fn thread_priority() -> i32 {
    // SAFETY: plain data that the call fills; the handle is that of the calling thread.
    unsafe {
        let mut i: libc::proc_threadinfo = std::mem::zeroed();
        let n = std::mem::size_of_val(&i) as i32;
        let mut id = 0u64;
        libc::pthread_threadid_np(0, &mut id);
        // (by number: PROC_PIDTHREADID64INFO)
        libc::proc_pidinfo(std::process::id() as i32, 15, id, (&raw mut i).cast(), n);
        i.pth_curpri
    }
}
/// The threads of this process, by their names ("" of one that has none).
pub fn thread_names() -> Vec<String> {
    let pid = std::process::id() as i32;
    let mut ids = vec![0u64; 1024];
    // (by number: PROC_PIDLISTTHREADS, PROC_PIDTHREADINFO)
    let n = loop {
        let room = std::mem::size_of_val(&ids[..]) as i32;
        // SAFETY: the call writes at most `room` bytes into the list.
        let n = unsafe { libc::proc_pidinfo(pid, 6, 0, ids.as_mut_ptr().cast(), room) }.max(0);
        if n < room {
            break n as usize / 8;
        }
        ids.resize(ids.len() * 4, 0)
    };
    ids[..n].iter()
        .filter_map(|id| {
            // SAFETY: plain data that the call fills; a thread that is gone meanwhile fills nothing, which it says.
            let i = unsafe {
                let mut i: libc::proc_threadinfo = std::mem::zeroed();
                let n = std::mem::size_of_val(&i) as i32;
                (libc::proc_pidinfo(pid, 5, *id, (&raw mut i).cast(), n) == n).then_some(i)
            }?;
            let name: Vec<u8> = i.pth_name.iter().map(|c| *c as u8).take_while(|c| *c != 0).collect();
            Some(String::from_utf8_lossy(&name).into_owned())
        })
        .collect()
}
fn class(q: Qos) -> u32 {
    match q {
        Qos::UserInteractive => 0x21,
        Qos::UserInitiated => 0x19,
        Qos::Utility => 0x11,
        Qos::Background => 0x09,
    }
}
/// Where the signal handler reports: the writing end of a pipe.
static ASKED: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);
static ENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
extern "C" fn asked(sig: libc::c_int) {
    ENDING.store(true, std::sync::atomic::Ordering::Release);
    let b = sig as u8;
    // SAFETY: write is allowed in signal handlers, `b` is one readable byte; errno belongs to the interrupted code and is put back.
    unsafe {
        let e = *libc::__error();
        libc::write(ASKED.load(std::sync::atomic::Ordering::Acquire), (&raw const b).cast(), 1);
        *libc::__error() = e;
    }
}
/// Calls `f` on a thread of its own when the process is asked to end (SIGTERM, SIGINT, SIGHUP, SIGQUIT), so that work in progress is finished
/// properly instead of being cut off; `f` ends the process. Once per process. Children are not affected.
pub fn on_terminate(f: impl FnOnce(i32) + Send + 'static) {
    let mut fd = [0; 2];
    // SAFETY: `fd` has room for two descriptors; the handler only does what handlers may do; a zeroed sigaction is a valid one to fill in.
    unsafe {
        if libc::pipe(fd.as_mut_ptr()) != 0 {
            return;
        }
        for d in fd {
            libc::fcntl(d, libc::F_SETFD, libc::FD_CLOEXEC);
        }
        // a full pipe must never stop the handler
        libc::fcntl(fd[1], libc::F_SETFL, libc::O_NONBLOCK);
        ASKED.store(fd[1], std::sync::atomic::Ordering::Release);
        for s in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP, libc::SIGQUIT] {
            let mut old: libc::sigaction = std::mem::zeroed();
            libc::sigaction(s, std::ptr::null(), &mut old);
            // what was told to be ignored (nohup) stays ignored
            if old.sa_sigaction == libc::SIG_IGN {
                continue;
            }
            let mut new: libc::sigaction = std::mem::zeroed();
            new.sa_sigaction = asked as *const () as usize;
            new.sa_flags = libc::SA_RESTART;
            libc::sigemptyset(&mut new.sa_mask);
            libc::sigaction(s, &new, std::ptr::null_mut());
        }
    }
    spawn("pounce.signals", Qos::UserInitiated, move || {
        let mut b = 0u8;
        // SAFETY: one writable byte; the descriptor stays open for the life of the process.
        while unsafe { libc::read(fd[0], (&raw mut b).cast(), 1) } < 1 {
            if std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
                return;
            }
        }
        f(i32::from(b))
    });
}
/// The process was asked to end; the thread of `on_terminate` ends it.
pub fn ending() -> bool {
    ENDING.load(std::sync::atomic::Ordering::Acquire)
}
/// For a thread that would end the process (return from `main`) or write more: waits for the thread of `on_terminate` when that is at work.
pub fn yield_to_end() {
    while ending() {
        std::thread::park_timeout(std::time::Duration::from_secs(1));
    }
}
/// Signs that stay as they are in NFC, whatever stands before them: Latin, punctuation, kana, ideographs, whole Hangul syllables, full widths, pictographs.
fn stays(c: char) -> bool {
    matches!(c as u32, 0..0x300 | 0x2010..0x2060 | 0x3000..0x302a | 0x3030..0x3099 | 0x309b..0x3100 | 0x3400..0xa000 | 0xac00..0xd7a4 | 0xff01..0xff9e | 0x1f300..0x1fb00 | 0x20000..0x2a000)
}
/// A text as it is compared: letters with their accents in one sign (NFC). What has none is what it was.
pub fn nfc(s: &str) -> std::borrow::Cow<'_, str> {
    // most names: nothing is put together there, and nothing to put together
    if s.chars().all(stays) { s.into() } else { composed(s) }
}
fn composed(s: &str) -> std::borrow::Cow<'_, str> {
    // (form C alone leaves a syllable and the final sign behind it as two)
    normal(s, &[0, 2])
}
/// In the normal forms of CoreFoundation, one after the other: 0 = D, 2 = C.
fn normal<'a>(s: &'a str, forms: &[isize]) -> std::borrow::Cow<'a, str> {
    type Ref = *const libc::c_void;
    #[repr(C)]
    struct Range {
        from: isize,
        n: isize,
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringCreateWithBytes(a: Ref, bytes: *const u8, n: isize, enc: u32, external: u8) -> Ref;
        fn CFStringCreateMutableCopy(a: Ref, max: isize, s: Ref) -> Ref;
        fn CFStringNormalize(s: Ref, form: isize);
        fn CFStringGetLength(s: Ref) -> isize;
        fn CFStringGetBytes(s: Ref, r: Range, enc: u32, loss: u8, external: u8, buf: *mut u8, max: isize, used: *mut isize) -> isize;
        fn CFRelease(s: Ref);
    }
    const UTF8: u32 = 0x0800_0100;
    // SAFETY: the bytes are valid UTF-8 for the length given, and both strings are released once; the buffer holds 3 bytes for every UTF-16 unit, which
    // is the most that UTF-8 takes.
    unsafe {
        let a = CFStringCreateWithBytes(std::ptr::null(), s.as_ptr(), s.len() as isize, UTF8, 0);
        if a.is_null() {
            return s.into();
        }
        let m = CFStringCreateMutableCopy(std::ptr::null(), 0, a);
        CFRelease(a);
        if m.is_null() {
            return s.into();
        }
        forms.iter().for_each(|f| CFStringNormalize(m, *f));
        let n = CFStringGetLength(m);
        let mut buf = vec![0u8; n as usize * 3];
        let mut used = 0isize;
        let done = CFStringGetBytes(m, Range { from: 0, n }, UTF8, 0, 0, buf.as_mut_ptr(), buf.len() as isize, &mut used);
        CFRelease(m);
        buf.truncate(used.max(0) as usize);
        match String::from_utf8(buf) {
            Ok(t) if done == n => t.into(),
            _ => s.into(),
        }
    }
}
/// A text as it is looked for: capitals do not count in any script, nor how an accent is written. What a letter is in capitals it is (ß is SS, ﬁ is FI, the
/// sigma at the end of a word a sigma, the i without a dot and the capital with one an I); letter by letter, so that a part of a word is the same part.
pub fn folded(s: &str) -> String {
    let low: String = nfc(s).chars().flat_map(char::to_lowercase).flat_map(char::to_uppercase).flat_map(char::to_lowercase).collect();
    // an i has its dot: one more behind it is none
    let low = if low.contains(DOT) { undotted(&low) } else { low };
    match nfc(&low) {
        std::borrow::Cow::Borrowed(_) => low,
        std::borrow::Cow::Owned(t) => t,
    }
}
const DOT: char = '\u{307}';
fn undotted(s: &str) -> String {
    let mark = |c: char| matches!(c as u32, 0x300..0x370 | 0x1ab0..0x1b00 | 0x1dc0..0x1e00 | 0x20d0..0x2100 | 0xfe20..0xfe30);
    let mut base = ' ';
    let keep = |c: &char| {
        if !mark(*c) {
            base = *c
        }
        (*c, base) != (DOT, 'i')
    };
    normal(s, &[0]).chars().filter(keep).collect()
}
/// Two names that read the same, however their accents are written.
pub fn same_name(a: &str, b: &str) -> bool {
    a == b || nfc(a) == nfc(b)
}
/// "2026-11-24 22:31:00" in local time.
pub fn local_time(unix: i64) -> String {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let t = unix as libc::time_t;
    unsafe { libc::localtime_r(&t, &mut tm) };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec)
}
/// Seconds that this Mac's clock is before that of UTC at a moment (seconds since 1970 in UTC).
pub fn zone_offset(unix: i64) -> i64 {
    // SAFETY: plain numbers, all of which localtime_r writes
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let t = unix as libc::time_t;
    // SAFETY: both pointers are valid for the call
    unsafe { libc::localtime_r(&t, &mut tm) };
    tm.tm_gmtoff
}
/// The same at a moment that this Mac's clock shows (seconds since 1970 of its wall clock, read as if they were of UTC): the offset that the clock had then,
/// also within hours of a change of summer time. A moment that the clock jumps over has the offset after the jump; one that it shows twice, one of the two.
pub fn zone_offset_at_local(local: i64) -> i64 {
    offset_at_local(local, zone_offset)
}
/// (the offset of a moment of the wall clock is that of the moment of UTC that is so much earlier: the one that holds for itself)
fn offset_at_local(local: i64, zone: impl Fn(i64) -> i64) -> i64 {
    let first = zone(local);
    let second = zone(local - first);
    if second != first && zone(local - second) == second { second } else { first }
}
/// Physical memory in bytes.
pub fn physical_memory() -> u64 {
    // (how it goes on a Mac with less of it is measured on one with more: POUNCE_MEMORY_GB)
    static SAID: std::sync::LazyLock<Option<u64>> = std::sync::LazyLock::new(|| std::env::var("POUNCE_MEMORY_GB").ok()?.parse().ok().filter(|g| (1..=1024).contains(g)));
    if let Some(g) = *SAID {
        return g << 30;
    }
    let (mut v, mut n) = (0u64, 8usize);
    let name = c"hw.memsize";
    unsafe { libc::sysctlbyname(name.as_ptr(), (&raw mut v).cast(), &mut n, std::ptr::null_mut(), 0) };
    if v == 0 { 8 << 30 } else { v }
}
/// What the chip is called: "Apple M4 Pro".
pub fn chip() -> String {
    let (mut v, mut n) = ([0u8; 128], 128usize);
    let name = c"machdep.cpu.brand_string";
    // SAFETY: a constant name, and a buffer of the size that is said.
    let r = unsafe { libc::sysctlbyname(name.as_ptr(), v.as_mut_ptr().cast(), &mut n, std::ptr::null_mut(), 0) };
    let len = if r == 0 { v.iter().position(|b| *b == 0).unwrap_or(n.min(128)) } else { 0 };
    String::from_utf8_lossy(&v[..len]).into_owned()
}
/// Current resident footprint of this process in bytes (phys_footprint is not exposed by libc; resident set is close enough for stats).
pub fn resident_memory() -> u64 {
    let mut u: libc::rusage = unsafe { std::mem::zeroed() };
    unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) };
    u.ru_maxrss as u64
}
/// Bytes a normal user may still write on the volume that holds `path` (or its closest existing parent).
pub fn free_space(path: &std::path::Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let p = path.ancestors().find(|p| p.exists())?;
    let c = std::ffi::CString::new(p.as_os_str().as_bytes()).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: `c` is a valid C string and `s` is writable.
    (unsafe { libc::statvfs(c.as_ptr(), &mut s) } == 0).then(|| s.f_bavail as u64 * s.f_frsize)
}
// ------------------------------------------------------------------ compression
#[link(name = "compression")]
unsafe extern "C" {
    fn compression_encode_buffer(dst: *mut u8, n: usize, src: *const u8, len: usize, scratch: *mut std::ffi::c_void, how: u32) -> usize;
    fn compression_decode_buffer(dst: *mut u8, n: usize, src: *const u8, len: usize, scratch: *mut std::ffi::c_void, how: u32) -> usize;
}
const LZFSE: u32 = 0x801;
/// The data made smaller (LZFSE); None: it would not be.
pub fn squeeze(d: &[u8]) -> Option<Vec<u8>> {
    let mut v = vec![0u8; d.len().checked_sub(1)?];
    // SAFETY: both buffers are valid for the lengths; a null scratch buffer is allowed.
    let n = unsafe { compression_encode_buffer(v.as_mut_ptr(), v.len(), d.as_ptr(), d.len(), std::ptr::null_mut(), LZFSE) };
    v.truncate(n);
    v.shrink_to_fit();
    (n > 0).then_some(v)
}
/// What was squeezed, if it is exactly `n` bytes.
pub fn unsqueeze(d: &[u8], n: usize) -> Option<Vec<u8>> {
    // one byte more than there may be
    let mut v = vec![0u8; n.checked_add(1)?];
    // SAFETY: as above.
    let got = unsafe { compression_decode_buffer(v.as_mut_ptr(), v.len(), d.as_ptr(), d.len(), std::ptr::null_mut(), LZFSE) };
    v.truncate(got);
    (got == n).then_some(v)
}
/// A mounted file system.
#[derive(Clone, Debug, PartialEq)]
pub struct Mount {
    pub path: String,
    /// Device or server it comes from.
    pub from: String,
    /// "apfs", "exfat", "msdos", "smbfs", ...
    pub fs: String,
    pub total: u64,
    /// Available to this user.
    pub free: u64,
    /// On this machine, not on the network.
    pub local: bool,
    pub read_only: bool,
    /// Meant to be seen (system helper volumes are not).
    pub visible: bool,
}
/// Everything that is mounted; does not wait for slow servers.
pub fn mounts() -> Vec<Mount> {
    const DONT_BROWSE: u32 = 0x0010_0000;
    // SAFETY: a null buffer asks for the count only.
    let n = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    // SAFETY: statfs is plain data; the call writes at most the given number of bytes and returns how many entries it filled.
    let v: Vec<libc::statfs> = unsafe {
        let mut v: Vec<libc::statfs> = vec![std::mem::zeroed(); n.max(0) as usize + 4];
        let bytes = (v.len() * size_of::<libc::statfs>()) as libc::c_int;
        let n = libc::getfsstat(v.as_mut_ptr(), bytes, libc::MNT_NOWAIT);
        v.truncate(n.max(0) as usize);
        v
    };
    let text = |b: &[libc::c_char]| -> String {
        let b: Vec<u8> = b.iter().take_while(|c| **c != 0).map(|c| *c as u8).collect();
        String::from_utf8_lossy(&b).into_owned()
    };
    v.iter()
        .map(|s| Mount {
            path: text(&s.f_mntonname),
            from: text(&s.f_mntfromname),
            fs: text(&s.f_fstypename),
            total: s.f_blocks * s.f_bsize as u64,
            free: s.f_bavail * s.f_bsize as u64,
            local: s.f_flags & libc::MNT_LOCAL as u32 != 0,
            read_only: s.f_flags & libc::MNT_RDONLY as u32 != 0,
            visible: s.f_flags & DONT_BROWSE == 0,
        })
        .collect()
}
/// The disk that something mounted (`Mount::from`) lies on, as the system numbers it: one for all volumes of it, also those of APFS, whose container is a disk of its own
/// that lies on a part of the real one. None: no disk of this Mac (servers), or it does not say.
pub fn disk_under(from: &str) -> Option<u64> {
    use std::ffi::{CString, c_char, c_void};
    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOBSDNameMatching(port: u32, options: u32, name: *const c_char) -> *mut c_void;
        fn IOServiceGetMatchingService(port: u32, matching: *mut c_void) -> u32;
        fn IORegistryEntryGetParentEntry(entry: u32, plane: *const c_char, parent: *mut u32) -> i32;
        fn IORegistryEntryGetRegistryEntryID(entry: u32, id: *mut u64) -> i32;
        fn IOObjectConformsTo(object: u32, class: *const c_char) -> i32;
        fn IOObjectRelease(object: u32) -> i32;
    }
    let name = CString::new(from.strip_prefix("/dev/")?).ok()?;
    let mut top = None;
    // SAFETY: C strings that live as long as the calls; the dictionary of the first call belongs to the second, which takes it (and answers 0 for none); every entry is given
    // back once, after it was asked for the one above it; the results are writable.
    unsafe {
        let mut e = IOServiceGetMatchingService(0, IOBSDNameMatching(0, 0, name.as_ptr()));
        while e != 0 {
            let (mut id, mut up) = (0, 0);
            if IOObjectConformsTo(e, c"IOMedia".as_ptr()) != 0 && IORegistryEntryGetRegistryEntryID(e, &mut id) == 0 {
                top = Some(id)
            }
            if IORegistryEntryGetParentEntry(e, c"IOService".as_ptr(), &mut up) != 0 {
                up = 0
            }
            IOObjectRelease(e);
            e = up
        }
    }
    top
}
/// The volume that a file (or folder) lies on, by what it is called itself: its number in the system changes with the order in which disks are connected.
/// None: files have no numbers there that stay theirs (FAT, servers), or it does not say.
pub fn volume(path: &std::path::Path) -> Option<String> {
    use std::os::unix::ffi::OsStrExt;
    type Known = std::collections::BTreeMap<[u8; 8], Option<String>>;
    static KNOWN: std::sync::Mutex<Known> = std::sync::Mutex::new(Known::new());
    if let Some(v) = pretended(path) {
        return v;
    }
    let path = path.ancestors().find(|p| p.symlink_metadata().is_ok())?;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
    // SAFETY: statfs is plain data; `c` ends in 0 and `s` is writable.
    let s = unsafe {
        let mut s: libc::statfs = std::mem::zeroed();
        if libc::statfs(c.as_ptr(), &mut s) != 0 {
            return None;
        }
        s
    };
    // SAFETY: two numbers of 32 bits, whatever the type is called.
    let id: [u8; 8] = unsafe { std::mem::transmute_copy(&s.f_fsid) };
    if let Some(v) = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).get(&id) {
        return v.clone();
    }
    let kind: Vec<u8> = s.f_fstypename.iter().take_while(|c| **c != 0).map(|c| *c as u8).collect();
    let v = [&b"apfs"[..], b"hfs"].contains(&&kind[..]).then(|| volume_uuid(&s.f_mntonname)).flatten();
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).insert(id, v.clone());
    v
}
/// `at`: where it is mounted.
fn volume_uuid(at: &[libc::c_char]) -> Option<String> {
    #[repr(C)]
    struct List(u16, u16, u32, u32, u32, u32, u32);
    #[repr(C)]
    struct Answer(u32, [u8; 16]);
    const INFO: u32 = 0x8000_0000;
    const UUID: u32 = 0x0004_0000;
    let mut list = List(5, 0, 0, INFO | UUID, 0, 0, 0);
    let mut a = Answer(0, [0; 16]);
    // SAFETY: `at` is a name that the system has ended with 0; the answer is as large as is said.
    let r = unsafe { libc::getattrlist(at.as_ptr(), (&raw mut list).cast(), (&raw mut a).cast(), size_of::<Answer>(), 0) };
    (r == 0 && a.0 as usize == size_of::<Answer>() && a.1 != [0; 16]).then(|| a.1.iter().map(|b| format!("{b:02x}")).collect())
}
/// The one name that a file or folder has which is there: links followed, letters as the disk has them, and none of the other ways that lead to it (the second
/// path of the data volume, its number under /.vol, the prefixes /.nofollow and /.resolve). None: it is not there.
pub fn full_path(p: &std::path::Path) -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    #[repr(C)]
    struct List(u16, u16, u32, u32, u32, u32, u32);
    /// Its length; where the name begins (from this number on) and how long it is, with its 0; the name.
    #[repr(C)]
    struct Answer(u32, i32, u32, [u8; 4096]);
    const FULLPATH: u32 = 0x0800_0000;
    let mut at = p.to_path_buf();
    // (what those prefixes are before is read as it is named without them)
    for _ in 0..4 {
        let name = std::ffi::CString::new(at.as_os_str().as_bytes()).ok()?;
        let mut list = List(5, 0, FULLPATH, 0, 0, 0, 0);
        let mut a = Answer(0, 0, 0, [0; 4096]);
        // SAFETY: the name ends with 0; the answer is as large as is said.
        if unsafe { libc::getattrlist(name.as_ptr(), (&raw mut list).cast(), (&raw mut a).cast(), size_of::<Answer>(), 0) } != 0 {
            return None;
        }
        let from = usize::try_from(a.1).ok()?.checked_sub(8)?;
        let b = a.3.get(from..from.checked_add((a.2 as usize).checked_sub(1)?)?)?;
        at = std::path::PathBuf::from(std::ffi::OsString::from_vec(b.to_vec()));
        let mut c = at.components().skip(1);
        let skip = match c.next()?.as_os_str().to_str() {
            Some(".nofollow") => 2,
            Some(".resolve") => 3,
            _ => return Some(at),
        };
        at = std::path::Path::new("/").join(at.components().skip(skip).collect::<std::path::PathBuf>());
    }
    None
}
/// The file of a program that runs.
pub fn program_of(pid: i32) -> Option<std::path::PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let mut b = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the system writes at most as much as is said.
    let n = unsafe { libc::proc_pidpath(pid, b.as_mut_ptr().cast(), b.len() as u32) };
    (pid > 0 && n > 0).then(|| std::ffi::OsString::from_vec(b[..n as usize].to_vec()).into())
}
/// The disk that holds a folder tells capitals from small letters. False where it does not say.
pub fn letters_count(dir: &std::path::Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = std::ffi::CString::new(dir.as_os_str().as_bytes()) else { return false };
    // SAFETY: a NUL-terminated string that outlives the call.
    (unsafe { libc::pathconf(c.as_ptr(), libc::_PC_CASE_SENSITIVE) }) == 1
}
/// The data of a file by number (links followed): its other names have the same, and so have clones of it, as long as neither was changed. None: there is none, or it is empty.
pub fn data_of(file: &std::path::Path) -> Option<(u64, u64)> {
    use std::os::unix::{ffi::OsStrExt, fs::MetadataExt};
    let m = std::fs::metadata(file).ok().filter(|m| m.is_file() && m.len() > 0)?;
    let c = std::ffi::CString::new(file.as_os_str().as_bytes()).ok()?;
    let mut l = libc::attrlist { bitmapcount: libc::ATTR_BIT_MAP_COUNT, reserved: 0, commonattr: 0, volattr: 0, dirattr: 0, fileattr: 0, forkattr: libc::ATTR_CMNEXT_CLONEID };
    // how long it is; the number, in two parts
    let mut v = [0u32; 3];
    // SAFETY: a NUL-terminated string that outlives the call; the answer is written into as many bytes as are said.
    let r = unsafe { libc::getattrlist(c.as_ptr(), (&raw mut l).cast(), v.as_mut_ptr().cast(), size_of_val(&v), libc::FSOPT_ATTR_CMN_EXTENDED) };
    let clone = u64::from(v[1]) | u64::from(v[2]) << 32;
    let n = if r == 0 && v[0] as usize == size_of_val(&v) && clone != 0 { clone } else { m.ino() };
    (n != 0).then(|| (m.dev(), n))
}
static PRETENDED: std::sync::Mutex<Vec<(std::path::PathBuf, Option<String>)>> = std::sync::Mutex::new(vec![]);
/// Tests: this folder is another volume.
#[doc(hidden)]
pub fn pretend_volume(below: &std::path::Path, is: Option<&str>) {
    PRETENDED.lock().unwrap_or_else(|e| e.into_inner()).push((below.into(), is.map(String::from)))
}
/// Tests: the folders that stand in for disks.
#[doc(hidden)]
pub fn pretended_volumes() -> Vec<std::path::PathBuf> {
    PRETENDED.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|x| x.1.is_some()).map(|x| x.0.clone()).collect()
}
#[doc(hidden)]
pub fn pretended(path: &std::path::Path) -> Option<Option<String>> {
    PRETENDED.lock().unwrap_or_else(|e| e.into_inner()).iter().rev().find(|x| path.starts_with(&x.0)).map(|x| x.1.clone())
}
/// Reads and writes of this file go past the system's cache (verifying copies). Both descriptors need it: a read is answered from memory when
/// whoever wrote the data left it there. False: this file system cannot.
pub fn uncached(f: &std::fs::File) -> bool {
    use std::os::fd::AsRawFd;
    // SAFETY: plain flag on a descriptor that is open for the duration of the call.
    unsafe { libc::fcntl(f.as_raw_fd(), libc::F_NOCACHE, 1) != -1 }
}
/// Forgets what the system keeps of this file in memory (also the parts that uncached writing leaves there, such as the last page).
/// Everything must have been synced before. False: it could not be done.
pub fn evict(f: &std::fs::File) -> bool {
    use std::os::fd::AsRawFd;
    let Ok(n) = f.metadata().map(|m| m.len() as usize) else { return false };
    if n == 0 {
        return true;
    }
    // SAFETY: a private view of `n` bytes of an open file, never read through, unmapped before returning; MS_INVALIDATE drops clean pages.
    unsafe {
        let p = libc::mmap(std::ptr::null_mut(), n, libc::PROT_READ, libc::MAP_SHARED, f.as_raw_fd(), 0);
        if p == libc::MAP_FAILED {
            return false;
        }
        let ok = libc::msync(p, n, libc::MS_SYNC | libc::MS_INVALIDATE) == 0;
        libc::munmap(p, n);
        ok
    }
}
/// Bytes in pages of their own, which the system has back as soon as they are let go: for what is large and needed for a moment. What the allocator is given
/// back it may keep for the next one (11 MB of text, after a film was read of it, stayed in the memory of the program).
pub struct Pages {
    at: std::ptr::NonNull<u8>,
    room: usize,
    len: usize,
}
// SAFETY: the pages are this value's alone; they are written through `&mut` only.
unsafe impl Send for Pages {}
// SAFETY: as above.
unsafe impl Sync for Pages {}
impl Pages {
    /// Room for at least `n` bytes; none is there yet.
    fn with_room(n: usize) -> std::io::Result<Pages> {
        let room = n.max(1).checked_next_multiple_of(1 << 14).ok_or(std::io::ErrorKind::OutOfMemory)?;
        // SAFETY: new pages of nobody else, readable and writable, in no file.
        let p = unsafe { libc::mmap(std::ptr::null_mut(), room, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANON, -1, 0) };
        if p == libc::MAP_FAILED {
            return Err(std::io::Error::last_os_error());
        }
        let at = std::ptr::NonNull::new(p.cast()).ok_or(std::io::ErrorKind::OutOfMemory)?;
        Ok(Pages { at, room, len: 0 })
    }
    /// All that `f` gives, at most `most` bytes and one; `n`: how much it probably is.
    pub fn read(f: &mut impl std::io::Read, n: usize, most: usize) -> std::io::Result<Pages> {
        let mut p = Pages::with_room(n.min(most).saturating_add(1))?;
        while p.len <= most {
            if p.len == p.room {
                // (it grew meanwhile)
                let mut q = Pages::with_room(p.room.saturating_mul(2))?;
                q.all()[..p.len].copy_from_slice(&p);
                q.len = p.len;
                p = q
            }
            let (from, to) = (p.len, p.room.min(most.saturating_add(1)));
            match f.read(&mut p.all()[from..to]) {
                Ok(0) => break,
                Ok(k) => p.len += k,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(p)
    }
    fn all(&mut self) -> &mut [u8] {
        // SAFETY: `room` bytes of pages that are this value's alone, which the system gives filled with 0.
        unsafe { std::slice::from_raw_parts_mut(self.at.as_ptr(), self.room) }
    }
}
impl std::ops::Deref for Pages {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        // SAFETY: the first `len` of `room` bytes, which live as long as this value and are not written while it is borrowed.
        unsafe { std::slice::from_raw_parts(self.at.as_ptr(), self.len) }
    }
}
impl Drop for Pages {
    fn drop(&mut self) {
        // SAFETY: what `with_room` was given, once.
        unsafe { libc::munmap(self.at.as_ptr().cast(), self.room) };
    }
}
/// A text (UTF-8) in pages of its own.
pub struct PageText(Pages);
impl PageText {
    /// None: it is no text.
    pub fn of(p: Pages) -> Option<PageText> {
        std::str::from_utf8(&p).is_ok().then_some(PageText(p))
    }
}
impl std::ops::Deref for PageText {
    type Target = str;
    fn deref(&self) -> &str {
        // SAFETY: looked at in `of`, the only way to make one; nobody writes to the pages since.
        unsafe { std::str::from_utf8_unchecked(&self.0) }
    }
}
/// Nobody is there any more to read what is written into a pipe or a socket.
pub fn nobody_reads(f: &impl std::os::fd::AsFd) -> bool {
    use std::os::fd::AsRawFd;
    let mut p = libc::pollfd { fd: f.as_fd().as_raw_fd(), events: libc::POLLOUT, revents: 0 };
    // SAFETY: one entry, which lives through the call; the descriptor is open as long as `f` is borrowed.
    (unsafe { libc::poll(&raw mut p, 1, 0) }) == 1 && p.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0
}
/// A copy of a file with what belongs to it (dates, attributes), to a name that is free: as a clone where that can be, else byte by byte as long as
/// `on` says so. Stopped, it is an error of the kind `Interrupted`, and the part that was copied is still there.
pub fn copy_file(from: &std::path::Path, to: &std::path::Path, on: &dyn Fn() -> bool) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let c = |p: &std::path::Path| std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(std::io::Error::from);
    let (a, b) = (c(from)?, c(to)?);
    // (a pipe would be waited for; a folder is cloned whole)
    crate::bounded::open(from).map(drop).or_else(|e| if e.raw_os_error() == Some(libc::EISDIR) { Ok(()) } else { Err(e) })?;
    // SAFETY: two paths that end in 0.
    if unsafe { libc::clonefile(a.as_ptr(), b.as_ptr(), 0) } == 0 {
        return Ok(());
    }
    copy_bytes(&a, &b, on)
}
/// A file opened for reading through no link at all, not in a folder on the way either (`O_NOFOLLOW_ANY` of <sys/fcntl.h>, macOS 11), without waiting for
/// a pipe.
pub fn open_no_link(p: &std::path::Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW_ANY).open(p)
}
/// A clone of what an open file is (`fclonefileat(2)`), to a name that is free: what is put in the place of its name afterwards is not in it. An error
/// where the storage cannot clone it there (another volume: `CrossesDevices`; not APFS: `Unsupported`).
pub fn clone_opened(f: &std::fs::File, to: &std::path::Path) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    use std::os::unix::ffi::OsStrExt;
    let to = std::ffi::CString::new(to.as_os_str().as_bytes()).map_err(std::io::Error::from)?;
    // SAFETY: a descriptor that is open as long as `f` is borrowed, and a path that ends in 0.
    match unsafe { libc::fclonefileat(f.as_raw_fd(), libc::AT_FDCWD, to.as_ptr(), 0) } {
        0 => Ok(()),
        _ => Err(std::io::Error::last_os_error()),
    }
}
fn copy_bytes(from: &std::ffi::CStr, to: &std::ffi::CStr, on: &dyn Fn() -> bool) -> std::io::Result<()> {
    use std::os::raw::{c_char, c_int, c_void};
    unsafe extern "C" {
        fn copyfile_state_alloc() -> *mut c_void;
        fn copyfile_state_free(s: *mut c_void) -> c_int;
        fn copyfile_state_set(s: *mut c_void, flag: u32, v: *const c_void) -> c_int;
        fn copyfile(from: *const c_char, to: *const c_char, s: *mut c_void, flags: u32) -> c_int;
    }
    const STATUS_CB: u32 = 6;
    const STATUS_CTX: u32 = 7;
    const ALL: u32 = 0b1111;
    const EXCL: u32 = 1 << 17;
    struct Asked<'a> {
        on: &'a dyn Fn() -> bool,
        stopped: std::cell::Cell<bool>,
    }
    extern "C" fn status(_what: c_int, _stage: c_int, _s: *mut c_void, _from: *const c_char, _to: *const c_char, ctx: *mut c_void) -> c_int {
        // SAFETY: the context is the `Asked` below, which lives as long as the copy.
        let x = unsafe { &*ctx.cast::<Asked>() };
        let on = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (x.on)())).unwrap_or(false);
        x.stopped.set(!on);
        // COPYFILE_QUIT, COPYFILE_CONTINUE
        if on { 0 } else { 2 }
    }
    let x = Asked { on, stopped: Default::default() };
    // SAFETY: the state is made, used and freed here; the callback has the type that is asked for, and its context outlives the call.
    let r = unsafe {
        let s = copyfile_state_alloc();
        if s.is_null() {
            return Err(std::io::ErrorKind::OutOfMemory.into());
        }
        copyfile_state_set(s, STATUS_CB, status as *const c_void);
        copyfile_state_set(s, STATUS_CTX, (&raw const x).cast());
        let r = if copyfile(from.as_ptr(), to.as_ptr(), s, ALL | EXCL) == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) };
        copyfile_state_free(s);
        r
    };
    if x.stopped.get() { Err(std::io::ErrorKind::Interrupted.into()) } else { r }
}
/// What was written to a file goes to the drive, which may keep it in its cache for a while (fsync(2) of macOS; `File::sync_all` is F_FULLFSYNC, which
/// asks the drive to flush all that it holds besides): a flush of the drive after it, by any file of the volume, makes it last.
pub fn push(f: &std::fs::File) -> std::io::Result<()> {
    use std::os::fd::AsRawFd;
    loop {
        // SAFETY: the descriptor of a file that is open while it is borrowed.
        if unsafe { libc::fsync(f.as_raw_fd()) } == 0 {
            return Ok(());
        }
        let e = std::io::Error::last_os_error();
        if e.kind() != std::io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}
/// Gives a file its name only if nothing has that name yet; otherwise `AlreadyExists`, and both stay as they are. On every file system.
pub fn rename_new(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    let r = if crate::fault::any() && crate::fault::take(&format!("no exclusive rename {}", from.display())) { Err(std::io::Error::from_raw_os_error(libc::ENOTSUP)) } else { rename_exclusive(from, to) };
    match r {
        Err(e) if matches!(e.raw_os_error(), Some(libc::ENOTSUP | libc::EINVAL | libc::ENOSYS)) => {}
        r => return r,
    }
    // some servers, FAT: the name is taken with an empty folder, or an empty file, which only one can do
    if std::fs::symlink_metadata(from)?.is_dir() {
        std::fs::create_dir(to)?;
        return std::fs::rename(from, to).inspect_err(|_| _ = std::fs::remove_dir(to));
    }
    let mine = std::fs::OpenOptions::new().write(true).create_new(true).open(to)?.metadata()?;
    std::fs::rename(from, to).inspect_err(|_| take_back(&mine, to))
}
/// Removes the empty file that a name was taken with, as long as it is that one and empty.
pub(crate) fn take_back(mine: &std::fs::Metadata, to: &std::path::Path) {
    use std::os::unix::fs::MetadataExt as _;
    if std::fs::symlink_metadata(to).is_ok_and(|m| (m.dev(), m.ino(), m.len()) == (mine.dev(), mine.ino(), 0)) {
        let _ = std::fs::remove_file(to);
    }
}
/// Where an open file is now: it may have been moved with its folder.
pub fn path_of(f: &std::fs::File) -> Option<std::path::PathBuf> {
    use std::os::{fd::AsRawFd, unix::ffi::OsStrExt};
    let mut b = [0u8; libc::PATH_MAX as usize + 1];
    // SAFETY: the buffer is as long as the call may write; the last byte stays 0.
    if unsafe { libc::fcntl(f.as_raw_fd(), libc::F_GETPATH, b.as_mut_ptr()) } != 0 {
        return None;
    }
    let n = b.iter().position(|c| *c == 0)?;
    Some(std::path::PathBuf::from(std::ffi::OsStr::from_bytes(&b[..n])))
}
/// The file with this number on this device, wherever it is now (`metadata`: `dev`, `ino`). None when it is gone (also when only a process that died in the
/// moment in which it was replaced has left it), or the file system cannot tell.
pub fn file_by_number(dev: u64, ino: u64) -> Option<std::path::PathBuf> {
    by_number(dev, ino, false).filter(|p| !crate::output::is_part(p))
}
/// The same of a folder.
pub fn folder_by_number(dev: u64, ino: u64) -> Option<std::path::PathBuf> {
    by_number(dev, ino, true)
}
fn by_number(dev: u64, ino: u64, folder: bool) -> Option<std::path::PathBuf> {
    use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _};
    let f = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(format!("/.vol/{dev}/{ino}")).ok()?;
    let m = f.metadata().ok()?;
    // one that was just deleted has no name any more
    if m.is_dir() != folder || !folder && !m.is_file() || (m.dev(), m.ino()) != (dev, ino) || m.nlink() == 0 {
        return None;
    }
    let p = path_of(&f)?;
    std::fs::metadata(&p).is_ok_and(|m| (m.dev(), m.ino()) == (dev, ino)).then_some(p)
}
/// Ends this process at once, as `kill -9` does: for processes that a test made for that.
pub fn die() -> ! {
    // SAFETY: the signal goes to this process itself.
    unsafe { libc::kill(libc::getpid(), libc::SIGKILL) };
    loop {
        std::thread::park()
    }
}
/// Bytes this process has read from disks.
pub fn disk_read() -> u64 {
    // SAFETY: plain data that the call fills; on failure it stays zero.
    unsafe {
        let mut u: libc::rusage_info_v4 = std::mem::zeroed();
        libc::proc_pid_rusage(std::process::id() as i32, libc::RUSAGE_INFO_V4, (&raw mut u).cast());
        u.ri_diskio_bytesread
    }
}
/// Renames only when nothing has the new name. `Unsupported` on volumes that cannot do that in one step.
pub fn rename_exclusive(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    rename_as(from, to, libc::RENAME_EXCL, libc::VOL_CAP_INT_RENAME_EXCL)
}
/// Two names change places in one step: what had the second one has the first one then. `Unsupported` on volumes that cannot do that.
pub fn rename_swap(a: &std::path::Path, b: &std::path::Path) -> std::io::Result<()> {
    rename_as(a, b, libc::RENAME_SWAP, libc::VOL_CAP_INT_RENAME_SWAP)
}
/// The volume is asked first whether it can: FAT says that two names have changed places when one file has taken the place of the other, which is gone then.
fn rename_as(from: &std::path::Path, to: &std::path::Path, how: u32, can: u32) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let c = |p: &std::path::Path| std::ffi::CString::new(p.as_os_str().as_bytes());
    let (a, b) = (c(from)?, c(to)?);
    let mut l = libc::attrlist { bitmapcount: libc::ATTR_BIT_MAP_COUNT, reserved: 0, commonattr: 0, volattr: libc::ATTR_VOL_INFO | libc::ATTR_VOL_CAPABILITIES, dirattr: 0, fileattr: 0, forkattr: 0 };
    // how long it is; what it can and what of that it says, four times 32 bits each
    let mut v = [0u32; 9];
    // SAFETY: NUL-terminated strings that outlive the calls; the answer is written into as many bytes as are said.
    unsafe {
        if libc::getattrlist(a.as_ptr(), (&raw mut l).cast(), v.as_mut_ptr().cast(), size_of_val(&v), libc::FSOPT_NOFOLLOW) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        if v[1 + libc::VOL_CAPABILITIES_INTERFACES] & v[5 + libc::VOL_CAPABILITIES_INTERFACES] & can == 0 {
            return Err(std::io::Error::from_raw_os_error(libc::ENOTSUP));
        }
        if libc::renamex_np(a.as_ptr(), b.as_ptr(), how) == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
    }
}
/// Files may be made in this folder; this file may be changed.
pub fn may_write(dir: &std::path::Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = std::ffi::CString::new(dir.as_os_str().as_bytes()) else { return false };
    // SAFETY: a NUL-terminated string that outlives the call.
    unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 }
}
/// What was noted on a file beside its bytes (an extended attribute). None: nothing, or nothing that is a text.
pub fn noted(file: &std::path::Path, name: &str) -> Option<String> {
    use std::os::unix::ffi::OsStrExt;
    let (f, n) = (std::ffi::CString::new(file.as_os_str().as_bytes()).ok()?, std::ffi::CString::new(name).ok()?);
    let mut v = vec![0u8; 1024];
    // SAFETY: both are NUL-terminated strings that outlive the call, and the buffer is as long as stated.
    let n = unsafe { libc::getxattr(f.as_ptr(), n.as_ptr(), v.as_mut_ptr().cast(), v.len(), 0, libc::XATTR_NOFOLLOW) };
    v.truncate(usize::try_from(n).ok()?);
    String::from_utf8(v).ok()
}
/// The volume of a folder keeps notes itself. (Elsewhere the system would put them into files of their own beside, which other devices take for pictures.)
pub fn keeps_notes(dir: &std::path::Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = std::ffi::CString::new(dir.as_os_str().as_bytes()) else { return false };
    // SAFETY: a NUL-terminated string that outlives the call.
    unsafe { libc::pathconf(c.as_ptr(), libc::_PC_XATTR_SIZE_BITS) > 0 }
}
/// Notes something on a file: it goes with the file wherever that is moved to, and takes nothing of its bytes.
pub fn note(file: &std::path::Path, name: &str, text: &str) -> std::io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let (f, n) = (std::ffi::CString::new(file.as_os_str().as_bytes())?, std::ffi::CString::new(name)?);
    // SAFETY: as above.
    if unsafe { libc::setxattr(f.as_ptr(), n.as_ptr(), text.as_ptr().cast(), text.len(), 0, libc::XATTR_NOFOLLOW) } == 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
}
/// What a file has besides its bytes and the time of its last change, given to the one that takes its place: extended attributes (tags, comments,
/// the icon of the Finder), owner and group, mode, whether it is hidden, date of creation, access list. Returns what could not be kept.
pub fn wear(old: &std::path::Path, new: &std::fs::File) -> Vec<String> {
    use std::os::{fd::AsRawFd, macos::fs::MetadataExt as _, unix::ffi::OsStrExt, unix::fs::PermissionsExt as _};
    let (Ok(path), Ok(was), Ok(is)) = (std::ffi::CString::new(old.as_os_str().as_bytes()), std::fs::symlink_metadata(old), new.metadata()) else { return vec![] };
    let fd = new.as_raw_fd();
    let mut left = vec![];
    // what the volume does not know was not there either
    let refused = || std::io::Error::last_os_error().raw_os_error() != Some(libc::ENOTSUP);
    // SAFETY (all calls below): the path and the names are NUL-terminated and outlive the calls, the buffers are as long as stated, and the descriptor
    // is open as long as `new` is borrowed.
    let mut names = vec![0u8; 0];
    let n = unsafe { libc::listxattr(path.as_ptr(), std::ptr::null_mut(), 0, libc::XATTR_NOFOLLOW) };
    if n > 0 {
        names.resize(n as usize, 0);
        let n = unsafe { libc::listxattr(path.as_ptr(), names.as_mut_ptr().cast(), names.len(), libc::XATTR_NOFOLLOW) };
        names.truncate(n.max(0) as usize);
    } else if n < 0 && refused() {
        left.push("its attributes".into())
    }
    for name in names.split(|b| *b == 0).filter(|n| !n.is_empty()) {
        // what the system writes itself, and what Pounce notes of the bytes that it wrote (which are others now)
        if [&b"com.apple.provenance"[..], b"com.apple.macl", b"com.apple.system.Security", b"com.pounce.written"].contains(&name) {
            continue;
        }
        let Ok(c) = std::ffi::CString::new(name) else { continue };
        let n = unsafe { libc::getxattr(path.as_ptr(), c.as_ptr(), std::ptr::null_mut(), 0, 0, libc::XATTR_NOFOLLOW) };
        let mut v = vec![0u8; n.max(0) as usize];
        let got = n >= 0 && unsafe { libc::getxattr(path.as_ptr(), c.as_ptr(), v.as_mut_ptr().cast(), v.len(), 0, libc::XATTR_NOFOLLOW) } == n;
        if !got || unsafe { libc::fsetxattr(fd, c.as_ptr(), v.as_ptr().cast(), v.len(), 0, 0) } != 0 {
            left.push(format!("the attribute {}", String::from_utf8_lossy(name)));
        }
    }
    if (was.st_uid(), was.st_gid()) != (is.st_uid(), is.st_gid()) && unsafe { libc::fchown(fd, was.st_uid(), was.st_gid()) } != 0 {
        if was.st_gid() != is.st_gid() && unsafe { libc::fchown(fd, u32::MAX, was.st_gid()) } != 0 {
            left.push("its group".into())
        }
        if was.st_uid() != is.st_uid() {
            left.push("its owner".into())
        }
    }
    if unsafe { libc::fchmod(fd, (was.permissions().mode() & 0o7777) as libc::mode_t) } != 0 {
        left.push("its permissions".into())
    }
    const FLAGS: u32 = libc::UF_HIDDEN | libc::UF_NODUMP | libc::UF_OPAQUE;
    if was.st_flags() & FLAGS != is.st_flags() & FLAGS && unsafe { libc::fchflags(fd, was.st_flags() & FLAGS) } != 0 && refused() {
        left.push("whether it is hidden".into())
    }
    let mut born = libc::timespec { tv_sec: was.st_birthtime(), tv_nsec: was.st_birthtime_nsec() };
    let mut what = libc::attrlist { bitmapcount: libc::ATTR_BIT_MAP_COUNT, reserved: 0, commonattr: libc::ATTR_CMN_CRTIME, volattr: 0, dirattr: 0, fileattr: 0, forkattr: 0 };
    if unsafe { libc::fsetattrlist(fd, (&raw mut what).cast(), (&raw mut born).cast(), size_of_val(&born), 0) } != 0 && refused() {
        left.push("its date of creation".into())
    }
    if !wear_access(&path, fd) {
        left.push("its access list".into())
    }
    left
}
/// The access list of a file; a file without one has none, also where its folder would give it one.
fn wear_access(old: &std::ffi::CStr, new: std::os::raw::c_int) -> bool {
    use std::os::raw::{c_char, c_int, c_uint, c_void};
    unsafe extern "C" {
        fn acl_get_link_np(path: *const c_char, kind: c_uint) -> *mut c_void;
        fn acl_get_fd_np(fd: c_int, kind: c_uint) -> *mut c_void;
        fn acl_set_fd_np(fd: c_int, acl: *mut c_void, kind: c_uint) -> c_int;
        fn acl_init(count: c_int) -> *mut c_void;
        fn acl_free(p: *mut c_void) -> c_int;
    }
    const EXTENDED: c_uint = 0x100;
    // SAFETY: the path outlives the call, the descriptor is open, and every list is freed once after its last use.
    unsafe {
        let mut acl = acl_get_link_np(old.as_ptr(), EXTENDED);
        if acl.is_null() {
            let has = acl_get_fd_np(new, EXTENDED);
            if has.is_null() {
                return true;
            }
            acl_free(has);
            acl = acl_init(1);
        }
        let done = !acl.is_null() && acl_set_fd_np(new, acl, EXTENDED) == 0;
        if !acl.is_null() {
            acl_free(acl);
        }
        done
    }
}
/// A process with this number exists (it may belong to someone else).
pub fn process_alive(pid: i32) -> bool {
    // SAFETY: signal 0 only asks.
    if pid <= 0 || unsafe { libc::kill(pid, 0) } != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) {
        return false;
    }
    // one that ended and was not waited for has a number and nothing else: the system knows no process behind it
    let mut b = [0u8; 4096];
    // SAFETY: the buffer is as long as stated.
    unsafe { libc::proc_pidpath(pid, b.as_mut_ptr().cast(), b.len() as u32) > 0 || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH) }
}
/// Some process of the group that was led by this child still goes on. (The number is that of a group as long as the child was not waited for, or any of the group is there.)
pub fn group_alive(leader: u32) -> bool {
    // SAFETY: signal 0 only asks. (0 and 1 would be this group and everybody.)
    leader > 1 && unsafe { libc::kill(-(leader as i32), 0) } == 0
}
/// When the process with this number began, seconds since 1970.
pub fn process_began(pid: i32) -> Option<u64> {
    // SAFETY: plain data that the call fills; what it answers is checked.
    unsafe {
        let mut i: libc::proc_bsdinfo = std::mem::zeroed();
        let n = std::mem::size_of_val(&i) as i32;
        (libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut i).cast(), n) == n).then_some(i.pbi_start_tvsec)
    }
}
/// The process that started the one with this number.
pub fn process_parent(pid: i32) -> Option<i32> {
    // SAFETY: plain data that the call fills; what it answers is checked.
    unsafe {
        let mut i: libc::proc_bsdinfo = std::mem::zeroed();
        let n = std::mem::size_of_val(&i) as i32;
        (pid > 0 && libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut i).cast(), n) == n).then_some(i.pbi_ppid as i32)
    }
}
/// The process is the one with the number `of`, or was started by it, however many stand between.
pub fn process_is_of(pid: i32, of: i32) -> bool {
    let mut p = pid;
    for _ in 0..32 {
        if p == of {
            return of > 1;
        }
        match process_parent(p) {
            Some(up) if up > 1 => p = up,
            _ => return false,
        }
    }
    false
}
/// Who is at the other end of a socket of this Mac: the number of its process.
pub fn peer_of(s: &std::os::unix::net::UnixStream) -> Option<i32> {
    use std::os::fd::AsRawFd;
    let (mut pid, mut n): (libc::pid_t, libc::socklen_t) = (0, std::mem::size_of::<libc::pid_t>() as u32);
    // SAFETY: the buffer is as long as stated; the descriptor is open as long as `s` is borrowed.
    let r = unsafe { libc::getsockopt(s.as_raw_fd(), libc::SOL_LOCAL, libc::LOCAL_PEERPID, (&raw mut pid).cast(), &raw mut n) };
    (r == 0 && pid > 0).then_some(pid)
}
/// Asks a process that this one has started to end (SIGTERM). One that has ended and was not waited for still has its number, so no other process gets this.
pub fn ask_to_end(child: &std::process::Child) {
    // SAFETY: a number and a signal; `Child` was not waited for while it is borrowed, so the number is its own.
    unsafe { libc::kill(child.id() as i32, libc::SIGTERM) };
}
/// What a process has taken so far.
#[derive(Copy, Clone, Debug, Default)]
pub struct Use {
    /// Of processors.
    pub time: std::time::Duration,
    /// Memory that is its own, now.
    pub memory: u64,
    /// When it began, as `mach_absolute_time` has it.
    pub began: u64,
}
/// Of one of this person's processes.
pub fn process_use(pid: i32) -> Option<Use> {
    // SAFETY: plain data that the calls fill; what they answer is checked.
    unsafe {
        let mut u: libc::rusage_info_v4 = std::mem::zeroed();
        if libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, (&raw mut u).cast()) != 0 {
            return None;
        }
        Some(Use { time: ticks(u.ri_user_time.saturating_add(u.ri_system_time)), memory: u.ri_phys_footprint, began: u.ri_proc_start_abstime })
    }
}
fn ticks(n: u64) -> std::time::Duration {
    #[repr(C)]
    struct Base {
        numer: u32,
        denom: u32,
    }
    unsafe extern "C" {
        fn mach_timebase_info(b: *mut Base) -> i32;
    }
    let mut b = Base { numer: 1, denom: 1 };
    // SAFETY: plain data that the call fills.
    unsafe { mach_timebase_info(&mut b) };
    std::time::Duration::from_nanos((n as u128 * b.numer as u128 / b.denom.max(1) as u128) as u64)
}
/// The processes whose program is called so.
pub fn processes_of(program: &str) -> Vec<i32> {
    let mut v = vec![0i32; 16384];
    // SAFETY: the buffer is as long as stated.
    let n = unsafe { libc::proc_listallpids(v.as_mut_ptr().cast(), std::mem::size_of_val(&v[..]) as i32) };
    v.truncate(n.max(0) as usize);
    let mut b = [0u8; 4096];
    v.retain(|p| {
        // SAFETY: the buffer is as long as stated.
        let n = unsafe { libc::proc_pidpath(*p, b.as_mut_ptr().cast(), b.len() as u32) };
        n > 0 && std::path::Path::new(&*String::from_utf8_lossy(&b[..n as usize])).file_name().is_some_and(|x| x == program)
    });
    v
}
/// Now, as `Use::began` has it.
pub fn absolute_time() -> u64 {
    unsafe extern "C" {
        fn mach_absolute_time() -> u64;
    }
    // SAFETY: it takes nothing and gives a number.
    unsafe { mach_absolute_time() }
}
pub fn host_name() -> String {
    let mut b = [0u8; 256];
    // SAFETY: the buffer is as long as stated; the last byte stays 0.
    unsafe { libc::gethostname(b.as_mut_ptr().cast(), b.len() - 1) };
    String::from_utf8_lossy(&b).trim_end_matches('\0').to_string()
}
/// The name that this Mac has in the local network by itself (Bonjour, System Settings › General › Sharing: "Qians-Mac.local" without its ending). `host_name` is what the network
/// says where nobody has set one (DHCP, reverse DNS): whoever runs the network chooses it.
pub fn local_name() -> String {
    type Ref = *const libc::c_void;
    #[link(name = "SystemConfiguration", kind = "framework")]
    unsafe extern "C" {
        fn SCDynamicStoreCopyLocalHostName(store: Ref) -> Ref;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringGetCString(s: Ref, buf: *mut libc::c_char, n: isize, enc: u32) -> bool;
        fn CFRelease(s: Ref);
    }
    const UTF8: u32 = 0x0800_0100;
    let mut b = [0u8; 256];
    // SAFETY: the store may be null (documented: a session of its own for this call); the string is released once, and written into a buffer as long as stated, with its 0.
    unsafe {
        let s = SCDynamicStoreCopyLocalHostName(std::ptr::null());
        if !s.is_null() {
            CFStringGetCString(s, b.as_mut_ptr().cast(), b.len() as isize, UTF8);
            CFRelease(s)
        }
    }
    let n = std::ffi::CStr::from_bytes_until_nul(&b).map(|c| c.to_string_lossy().into_owned()).unwrap_or_default();
    // (letters, digits and hyphens: RFC 6762 and what macOS makes of a name)
    n.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect()
}
/// A text that the system has about itself ("hw.model": "Mac16,5").
pub fn about(name: &std::ffi::CStr) -> String {
    let mut b = [0u8; 128];
    let mut n = b.len();
    // SAFETY: the buffer is as long as stated.
    let r = unsafe { libc::sysctlbyname(name.as_ptr(), b.as_mut_ptr().cast(), &mut n, std::ptr::null_mut(), 0) };
    if r != 0 { String::new() } else { String::from_utf8_lossy(&b[..n.min(b.len())]).trim_end_matches('\0').to_string() }
}
/// What this computer is told by from all others, as the system has it. It is told to nobody: names are made of it by a hash.
pub fn hardware() -> [u8; 16] {
    let mut b = [0u8; 16];
    let wait = libc::timespec { tv_sec: 2, tv_nsec: 0 };
    // SAFETY: the buffer has the sixteen bytes that the call fills; on failure it stays zero.
    unsafe { libc::gethostuuid(b.as_mut_ptr(), &wait) };
    b
}
/// This computer in names of unfinished files on storage that several share: not what it is called, which another one may be called as well.
pub fn this_computer() -> u32 {
    static O: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *O.get_or_init(|| {
        let id = match hardware() {
            none if none == [0; 16] => host_name().into_bytes(),
            id => id.to_vec(),
        };
        crate::hash64(&id, 11) as u32
    })
}
/// Different after every start of the computer.
pub fn boot_id() -> String {
    let mut b = [0u8; 64];
    let mut n = b.len();
    // SAFETY: the buffer is as long as stated.
    unsafe { libc::sysctlbyname(c"kern.bootsessionuuid".as_ptr(), b.as_mut_ptr().cast(), &mut n, std::ptr::null_mut(), 0) };
    String::from_utf8_lossy(&b[..n.min(b.len())]).trim_end_matches('\0').to_string()
}
/// When this start of the computer was.
pub fn boot_time() -> std::time::SystemTime {
    let mut t = libc::timeval { tv_sec: 0, tv_usec: 0 };
    let mut n = size_of_val(&t);
    // SAFETY: the answer is as large as is said; on failure it stays zero.
    unsafe { libc::sysctlbyname(c"kern.boottime".as_ptr(), (&raw mut t).cast(), &mut n, std::ptr::null_mut(), 0) };
    std::time::UNIX_EPOCH + std::time::Duration::from_secs(t.tv_sec.max(0) as u64)
}
/// How hot the machine is, as the system sees it: 0 nominal, 1 warm, 2 it slows down, 3 and more it protects itself. None: it does not say.
pub fn thermal_pressure() -> Option<u32> {
    notified(c"com.apple.system.thermalpressurelevel").map(|v| v as u32)
}
/// The person has asked the system to save energy.
pub fn low_power() -> bool {
    notified(c"com.apple.system.lowpowermode").is_some_and(|v| v != 0)
}
/// State of a system notification.
fn notified(name: &std::ffi::CStr) -> Option<u64> {
    unsafe extern "C" {
        fn notify_register_check(name: *const libc::c_char, token: *mut libc::c_int) -> u32;
        fn notify_get_state(token: libc::c_int, state: *mut u64) -> u32;
        fn notify_cancel(token: libc::c_int) -> u32;
    }
    let (mut t, mut v) = (0, 0);
    // SAFETY: the name is a C string, both results are writable; the token is given back.
    unsafe {
        if notify_register_check(name.as_ptr(), &mut t) != 0 {
            return None;
        }
        let ok = notify_get_state(t, &mut v) == 0;
        notify_cancel(t);
        ok.then_some(v)
    }
}
/// A display of this Mac shows something: it is awake as a person sees it (while it is awake in the dark, Power Nap, every display is dark). None: it has no
/// display, or it does not say.
pub fn display_lit() -> Option<bool> {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGGetOnlineDisplayList(max: u32, displays: *mut u32, count: *mut u32) -> i32;
        fn CGDisplayIsAsleep(display: u32) -> i32;
    }
    let (mut all, mut n) = ([0u32; 32], 0u32);
    // SAFETY: room for as many as are asked for, and the count is writable; a display that was named is asked about.
    unsafe {
        if CGGetOnlineDisplayList(all.len() as u32, all.as_mut_ptr(), &mut n) != 0 || n == 0 {
            return None;
        }
        Some(all[..(n as usize).min(all.len())].iter().any(|d| CGDisplayIsAsleep(*d) == 0))
    }
}
/// The machine runs on its battery.
pub fn on_battery() -> bool {
    #[link(name = "IOKit", kind = "framework")]
    unsafe extern "C" {
        fn IOPSGetTimeRemainingEstimate() -> f64;
    }
    // SAFETY: no arguments. -2 means that power comes from outside, -1 that the time left is not known yet.
    unsafe { IOPSGetTimeRemainingEstimate() != -2.0 }
}

/// A folder that is held open: what is done in it is done in this very folder, whatever its name leads to meanwhile. Links are not followed.
pub struct Folder {
    fd: std::os::fd::OwnedFd,
    device: u64,
    identity: String,
}
/// What a name in a folder stands for, the name itself and not what a link points to.
pub struct Look {
    /// A plain file.
    pub file: bool,
    pub bytes: u64,
    pub device: u64,
    /// Read or written last.
    pub used: std::time::SystemTime,
}
fn c_name(s: &str) -> std::io::Result<std::ffi::CString> {
    // one name, not a path
    if s.is_empty() || s == "." || s == ".." || s.contains('/') {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    std::ffi::CString::new(s).map_err(|_| std::io::ErrorKind::InvalidInput.into())
}
impl Folder {
    fn of(fd: libc::c_int) -> std::io::Result<Folder> {
        use std::os::fd::{AsRawFd, FromRawFd};
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: the descriptor was just opened and belongs to nobody else.
        let fd = unsafe { std::os::fd::OwnedFd::from_raw_fd(fd) };
        // SAFETY: plain data, written by fstat.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: the descriptor is open and the buffer is writable.
        if unsafe { libc::fstat(fd.as_raw_fd(), &mut st) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        let identity = format!("{}-{}.{:09}", st.st_ino, st.st_birthtime, st.st_birthtime_nsec);
        Ok(Folder { fd, device: st.st_dev as u64, identity })
    }
    /// The folder of this path; a link in its place is an error.
    pub fn open(p: &std::path::Path) -> std::io::Result<Folder> {
        use std::os::unix::ffi::OsStrExt;
        let c = std::ffi::CString::new(p.as_os_str().as_bytes()).map_err(|_| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
        // SAFETY: a valid C string.
        Folder::of(unsafe { libc::open(c.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC) })
    }
    /// A folder in it.
    pub fn inside(&self, name: &str) -> std::io::Result<Folder> {
        use std::os::fd::AsRawFd;
        let c = c_name(name)?;
        // SAFETY: an open descriptor and a valid C string.
        Folder::of(unsafe { libc::openat(self.fd.as_raw_fd(), c.as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC) })
    }
    /// The same folder once more.
    pub fn again(&self) -> std::io::Result<Folder> {
        Ok(Folder { fd: self.fd.try_clone()?, device: self.device, identity: self.identity.clone() })
    }
    /// The folder it lies in.
    pub fn above(&self) -> std::io::Result<Folder> {
        use std::os::fd::AsRawFd;
        // SAFETY: an open descriptor and a valid C string.
        Folder::of(unsafe { libc::openat(self.fd.as_raw_fd(), c"..".as_ptr(), libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC) })
    }
    pub fn device(&self) -> u64 {
        self.device
    }
    /// Its number and when it was made: the same wherever it is moved to on its volume, another one for a copy.
    pub fn identity(&self) -> &str {
        &self.identity
    }
    /// A small plain file in it.
    pub fn read(&self, name: &str, most: u64) -> Option<Vec<u8>> {
        use std::io::Read;
        use std::os::fd::{AsRawFd, FromRawFd};
        self.look(name).ok().filter(|x| x.file && x.bytes <= most)?;
        let c = c_name(name).ok()?;
        // SAFETY: an open descriptor and a valid C string.
        let fd = unsafe { libc::openat(self.fd.as_raw_fd(), c.as_ptr(), libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_NONBLOCK | libc::O_CLOEXEC) };
        if fd < 0 {
            return None;
        }
        // SAFETY: the descriptor was just opened and belongs to nobody else.
        let f = unsafe { std::fs::File::from_raw_fd(fd) };
        let mut v = vec![];
        f.take(most).read_to_end(&mut v).ok().map(|_| v)
    }
    /// A file in it that was not there.
    pub fn write_new(&self, name: &str, data: &[u8]) -> std::io::Result<()> {
        use std::io::Write;
        use std::os::fd::{AsRawFd, FromRawFd};
        let c = c_name(name)?;
        let how = libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW | libc::O_CLOEXEC;
        // SAFETY: an open descriptor, a valid C string and the mode that O_CREAT reads.
        let fd = unsafe { libc::openat(self.fd.as_raw_fd(), c.as_ptr(), how, 0o644 as libc::c_int) };
        if fd < 0 {
            return Err(std::io::Error::last_os_error());
        }
        // SAFETY: the descriptor was just opened and belongs to nobody else.
        let mut f = unsafe { std::fs::File::from_raw_fd(fd) };
        f.write_all(data)
    }
    /// Names in it that are text.
    pub fn names(&self) -> std::io::Result<Vec<String>> {
        use std::os::fd::{AsRawFd, IntoRawFd};
        let own = self.fd.try_clone()?;
        // SAFETY: the stream takes the descriptor over and closes it.
        let d = unsafe { libc::fdopendir(own.as_raw_fd()) };
        if d.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        let _ = own.into_raw_fd();
        let mut out = vec![];
        // SAFETY: the stream is open; an entry is valid until the next call.
        unsafe {
            libc::rewinddir(d);
            loop {
                let e = libc::readdir(d);
                if e.is_null() {
                    break;
                }
                if let Ok(s) = std::ffi::CStr::from_ptr((*e).d_name.as_ptr()).to_str() {
                    if s != "." && s != ".." {
                        out.push(s.to_string())
                    }
                }
            }
            libc::closedir(d);
        }
        Ok(out)
    }
    pub fn look(&self, name: &str) -> std::io::Result<Look> {
        use std::os::fd::AsRawFd;
        let c = c_name(name)?;
        // SAFETY: plain data, written by fstatat.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        // SAFETY: an open descriptor, a valid C string and a writable buffer.
        if unsafe { libc::fstatat(self.fd.as_raw_fd(), c.as_ptr(), &mut st, libc::AT_SYMLINK_NOFOLLOW) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        let at = |s: i64| std::time::UNIX_EPOCH + std::time::Duration::from_secs(s.max(0) as u64);
        Ok(Look { file: st.st_mode & libc::S_IFMT == libc::S_IFREG, bytes: st.st_size.max(0) as u64, device: st.st_dev as u64, used: at(st.st_atime.max(st.st_mtime)) })
    }
    /// Removes a file (or a link, never what it points to).
    pub fn remove(&self, name: &str) -> std::io::Result<()> {
        use std::os::fd::AsRawFd;
        let c = c_name(name)?;
        // SAFETY: an open descriptor and a valid C string.
        match unsafe { libc::unlinkat(self.fd.as_raw_fd(), c.as_ptr(), 0) } {
            0 => Ok(()),
            _ => Err(std::io::Error::last_os_error()),
        }
    }
}
// ------------------------------------------------------------------ sealing (CommonCrypto)
/// Bytes that nobody can guess.
pub fn unguessable<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    // SAFETY: the buffer has N bytes
    unsafe { libc::arc4random_buf(b.as_mut_ptr().cast(), N) };
    b
}
/// 64 bytes from a password: PBKDF2 with HMAC-SHA-256. None: the system refuses it (no rounds).
pub fn stretched(password: &str, salt: &[u8], rounds: u32) -> Option<[u8; 64]> {
    unsafe extern "C" {
        fn CCKeyDerivationPBKDF(algorithm: u32, password: *const libc::c_char, n: usize, salt: *const u8, salt_n: usize, prf: u32, rounds: u32, out: *mut u8, out_n: usize) -> i32;
    }
    let mut k = [0u8; 64];
    // SAFETY: every pointer comes with its length; 2 = PBKDF2, 3 = HMAC-SHA-256
    let e = unsafe { CCKeyDerivationPBKDF(2, password.as_ptr().cast(), password.len(), salt.as_ptr(), salt.len(), 3, rounds, k.as_mut_ptr(), k.len()) };
    (e == 0).then_some(k)
}
/// HMAC-SHA-256 of several pieces, one after the other.
pub fn hmac(key: &[u8], pieces: &[&[u8]]) -> [u8; 32] {
    unsafe extern "C" {
        fn CCHmac(algorithm: u32, key: *const libc::c_void, key_n: usize, data: *const libc::c_void, n: usize, out: *mut libc::c_void);
    }
    let data = pieces.concat();
    let mut m = [0u8; 32];
    // SAFETY: every pointer comes with its length; 2 = SHA-256, which has 32 bytes
    unsafe { CCHmac(2, key.as_ptr().cast(), key.len(), data.as_ptr().cast(), data.len(), m.as_mut_ptr().cast()) };
    m
}
/// SHA-1 of what comes piece by piece (digests of files that a standard asks for; nothing is kept secret with it), by the processor's own instructions.
pub struct Sha1([u32; 24]);
impl Default for Sha1 {
    fn default() -> Sha1 {
        unsafe extern "C" {
            fn CC_SHA1_Init(state: *mut u32) -> i32;
        }
        let mut s = [0u32; 24];
        // SAFETY: CC_SHA1_CTX is 24 words (CommonDigest.h: five of the digest, two of the length, sixteen of a block, one count)
        unsafe { CC_SHA1_Init(s.as_mut_ptr()) };
        Sha1(s)
    }
}
impl Sha1 {
    pub fn update(&mut self, data: &[u8]) {
        unsafe extern "C" {
            fn CC_SHA1_Update(state: *mut u32, data: *const libc::c_void, n: u32) -> i32;
        }
        for d in data.chunks(1 << 30) {
            // SAFETY: the state of `default`, a pointer with its length
            unsafe { CC_SHA1_Update(self.0.as_mut_ptr(), d.as_ptr().cast(), d.len() as u32) };
        }
    }
    pub fn finish(mut self) -> [u8; 20] {
        unsafe extern "C" {
            fn CC_SHA1_Final(out: *mut u8, state: *mut u32) -> i32;
        }
        let mut o = [0u8; 20];
        // SAFETY: a digest has 20 bytes
        unsafe { CC_SHA1_Final(o.as_mut_ptr(), self.0.as_mut_ptr()) };
        o
    }
}
/// What SHA-1 makes of one block alone, without the length that a digest ends with: the function G of FIPS 186-2, 3.3, which makes keys of keys.
pub fn sha1_block(b: &[u8; 64]) -> [u8; 20] {
    let mut s = Sha1::default();
    s.update(b);
    let mut o = [0u8; 20];
    o.chunks_exact_mut(4).zip(&s.0).for_each(|(o, w)| o.copy_from_slice(&w.to_be_bytes()));
    o
}
/// HMAC-SHA-1 of several pieces (what a standard asks for).
pub fn hmac_sha1(key: &[u8], pieces: &[&[u8]]) -> [u8; 20] {
    unsafe extern "C" {
        fn CCHmac(algorithm: u32, key: *const libc::c_void, key_n: usize, data: *const libc::c_void, n: usize, out: *mut libc::c_void);
    }
    let data = pieces.concat();
    let mut m = [0u8; 20];
    // SAFETY: every pointer comes with its length; 0 = SHA-1, which has 20 bytes
    unsafe { CCHmac(0, key.as_ptr().cast(), key.len(), data.as_ptr().cast(), data.len(), m.as_mut_ptr().cast()) };
    m
}
/// AES-128 of whole blocks of 16 bytes, chained, in place. False: there is a part of a block.
pub fn aes128(encrypt: bool, key: &[u8; 16], iv: &[u8; 16], data: &mut [u8]) -> bool {
    unsafe extern "C" {
        fn CCCrypt(op: u32, algorithm: u32, options: u32, key: *const u8, key_n: usize, iv: *const u8, data: *const u8, n: usize, out: *mut u8, room: usize, moved: *mut usize) -> i32;
    }
    let (p, len, mut n) = (data.as_mut_ptr(), data.len(), 0);
    // SAFETY: CommonCryptor.h allows the output to be where the input is; 0 = AES, no options: no padding
    unsafe { CCCrypt(!encrypt as u32, 0, 0, key.as_ptr(), key.len(), iv.as_ptr(), p, len, p, len, &mut n) == 0 && n == len }
}
/// SHA-256 of what comes piece by piece, by the processor's own instructions.
pub struct Sha256([u32; 26]);
impl Default for Sha256 {
    fn default() -> Sha256 {
        unsafe extern "C" {
            fn CC_SHA256_Init(state: *mut u32) -> i32;
        }
        let mut s = [0u32; 26];
        // SAFETY: CC_SHA256_CTX is 26 words (CommonDigest.h: two of the length, eight of the digest, sixteen of a block)
        unsafe { CC_SHA256_Init(s.as_mut_ptr()) };
        Sha256(s)
    }
}
impl Sha256 {
    pub fn update(&mut self, data: &[u8]) {
        unsafe extern "C" {
            fn CC_SHA256_Update(state: *mut u32, data: *const libc::c_void, n: u32) -> i32;
        }
        for d in data.chunks(1 << 30) {
            // SAFETY: the state of `default`, a pointer with its length
            unsafe { CC_SHA256_Update(self.0.as_mut_ptr(), d.as_ptr().cast(), d.len() as u32) };
        }
    }
    pub fn finish(mut self) -> [u8; 32] {
        unsafe extern "C" {
            fn CC_SHA256_Final(out: *mut u8, state: *mut u32) -> i32;
        }
        let mut o = [0u8; 32];
        // SAFETY: a digest has 32 bytes
        unsafe { CC_SHA256_Final(o.as_mut_ptr(), self.0.as_mut_ptr()) };
        o
    }
}
/// AES-256, chained blocks, PKCS#7. None: this was not written with that key.
pub fn aes(encrypt: bool, key: &[u8; 32], iv: &[u8; 16], data: &[u8]) -> Option<Vec<u8>> {
    unsafe extern "C" {
        fn CCCrypt(op: u32, algorithm: u32, options: u32, key: *const u8, key_n: usize, iv: *const u8, data: *const u8, n: usize, out: *mut u8, room: usize, moved: *mut usize) -> i32;
    }
    let mut out = vec![0u8; data.len() + 16];
    let mut n = 0;
    // SAFETY: the output has room for one block more; 0 = AES, 1 = PKCS#7
    let e = unsafe { CCCrypt(!encrypt as u32, 0, 1, key.as_ptr(), key.len(), iv.as_ptr(), data.as_ptr(), data.len(), out.as_mut_ptr(), out.len(), &mut n) };
    out.truncate(n);
    (e == 0).then_some(out)
}
// ------------------------------------------------------------------ keychain (Security)
/// Secrets of this program in the person's keychain, by a name of the service and one of the secret.
pub mod keychain {
    use std::ffi::c_void;
    type Ref = *const c_void;
    #[link(name = "Security", kind = "framework")]
    unsafe extern "C" {
        static kSecClass: Ref;
        static kSecClassGenericPassword: Ref;
        static kSecAttrService: Ref;
        static kSecAttrAccount: Ref;
        static kSecAttrLabel: Ref;
        static kSecValueData: Ref;
        static kSecReturnData: Ref;
        fn SecItemAdd(attributes: Ref, result: *mut Ref) -> i32;
        fn SecItemCopyMatching(query: Ref, result: *mut Ref) -> i32;
        fn SecItemDelete(query: Ref) -> i32;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFBooleanTrue: Ref;
        static kCFTypeDictionaryKeyCallBacks: c_void;
        static kCFTypeDictionaryValueCallBacks: c_void;
        fn CFStringCreateWithBytes(a: Ref, bytes: *const u8, n: isize, enc: u32, external: u8) -> Ref;
        fn CFDataCreate(a: Ref, bytes: *const u8, n: isize) -> Ref;
        fn CFDataGetLength(d: Ref) -> isize;
        fn CFDataGetBytePtr(d: Ref) -> *const u8;
        fn CFDictionaryCreate(a: Ref, keys: *const Ref, values: *const Ref, n: isize, kc: *const c_void, vc: *const c_void) -> Ref;
        fn CFRelease(r: Ref);
    }
    /// Why the keychain did not do it.
    #[derive(Copy, Clone, Debug, PartialEq, Eq)]
    pub struct Refused(pub i32);
    impl std::fmt::Display for Refused {
        fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            match self.0 {
                -128 => f.write_str("it was cancelled"),
                -25308 => f.write_str("the keychain is locked, and nobody can be asked"),
                -25293 => f.write_str("the keychain did not accept it"),
                e => write!(f, "the keychain refused (OSStatus {e})"),
            }
        }
    }
    struct Own(Ref);
    impl Drop for Own {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: made by a Create function, and released once
                unsafe { CFRelease(self.0) }
            }
        }
    }
    fn text(s: &str) -> Own {
        // SAFETY: the bytes are UTF-8 (0x08000100) for the length that is given
        Own(unsafe { CFStringCreateWithBytes(std::ptr::null(), s.as_ptr(), s.len() as isize, 0x0800_0100, 0) })
    }
    fn data(b: &[u8]) -> Own {
        // SAFETY: the bytes come with their length
        Own(unsafe { CFDataCreate(std::ptr::null(), b.as_ptr(), b.len() as isize) })
    }
    fn dict(pairs: &[(Ref, Ref)]) -> Own {
        let (k, v): (Vec<Ref>, Vec<Ref>) = pairs.iter().copied().unzip();
        // SAFETY: both lists have the number that is given; the callbacks are those of CoreFoundation, and keep what they are given
        Own(unsafe { CFDictionaryCreate(std::ptr::null(), k.as_ptr(), v.as_ptr(), k.len() as isize, &raw const kCFTypeDictionaryKeyCallBacks, &raw const kCFTypeDictionaryValueCallBacks) })
    }
    /// Kept; what had the name is replaced.
    pub fn set(service: &str, account: &str, label: &str, secret: &[u8]) -> Result<(), Refused> {
        delete(service, account)?;
        let (s, a, l, d) = (text(service), text(account), text(label), data(secret));
        // SAFETY: the constants are of the framework and never go; what is made here lives until the call is over
        let e = unsafe {
            let q = dict(&[(kSecClass, kSecClassGenericPassword), (kSecAttrService, s.0), (kSecAttrAccount, a.0), (kSecAttrLabel, l.0), (kSecValueData, d.0)]);
            SecItemAdd(q.0, std::ptr::null_mut())
        };
        if e == 0 { Ok(()) } else { Err(Refused(e)) }
    }
    /// None: there is none of that name.
    pub fn get(service: &str, account: &str) -> Result<Option<Vec<u8>>, Refused> {
        let (s, a) = (text(service), text(account));
        let mut out: Ref = std::ptr::null();
        // SAFETY: as above; what comes back is data that is ours to release, and is copied before that
        unsafe {
            let q = dict(&[(kSecClass, kSecClassGenericPassword), (kSecAttrService, s.0), (kSecAttrAccount, a.0), (kSecReturnData, kCFBooleanTrue)]);
            match SecItemCopyMatching(q.0, &mut out) {
                0 => {
                    let d = Own(out);
                    let n = CFDataGetLength(d.0).max(0) as usize;
                    Ok(Some(if n == 0 { vec![] } else { std::slice::from_raw_parts(CFDataGetBytePtr(d.0), n).to_vec() }))
                }
                -25300 => Ok(None),
                e => Err(Refused(e)),
            }
        }
    }
    pub fn delete(service: &str, account: &str) -> Result<(), Refused> {
        let (s, a) = (text(service), text(account));
        // SAFETY: as above
        let e = unsafe {
            let q = dict(&[(kSecClass, kSecClassGenericPassword), (kSecAttrService, s.0), (kSecAttrAccount, a.0)]);
            SecItemDelete(q.0)
        };
        if e == 0 || e == -25300 { Ok(()) } else { Err(Refused(e)) }
    }
}
#[cfg(test)]
mod sealing {
    use super::*;
    fn hex(s: &str) -> Vec<u8> {
        (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
    }
    /// Published vectors: PBKDF2-HMAC-SHA256 (RFC 7914, 11), HMAC (RFC 4231, 2), AES-256-CBC (NIST SP 800-38A, F.2.5, its first block).
    #[test]
    fn published_vectors() {
        let k = stretched("passwd", b"salt", 1).unwrap();
        assert_eq!(k[..32].to_vec(), hex("55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc"));
        assert_eq!(hmac(b"Jefe", &[b"what do ya want ", b"for nothing?"]).to_vec(), hex("5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"));
        let key: [u8; 32] = hex("603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4").try_into().unwrap();
        let iv: [u8; 16] = hex("000102030405060708090a0b0c0d0e0f").try_into().unwrap();
        let c = aes(true, &key, &iv, &hex("6bc1bee22e409f96e93d7e117393172a")).unwrap();
        assert_eq!((c.len(), c[..16].to_vec()), (32, hex("f58c4c04d6e5f1ba779eabfb5f7bfbd6")));
        assert_eq!(aes(false, &key, &iv, &c).unwrap(), hex("6bc1bee22e409f96e93d7e117393172a"));
        // AES-128-CBC (NIST SP 800-38A, F.2.1), HMAC-SHA-1 (RFC 2202, 3), and the first number of FIPS 186-2, Appendix 5 (its x of XKEY)
        let key: [u8; 16] = hex("2b7e151628aed2a6abf7158809cf4f3c").try_into().unwrap();
        let mut b = hex("6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e51");
        let plain = b.clone();
        assert!(aes128(true, &key, &iv, &mut b) && b == hex("7649abac8119b246cee98e9b12e9197d5086cb9b507219ee95db113a917678b2"));
        assert!(aes128(false, &key, &iv, &mut b) && b == plain && !aes128(true, &key, &iv, &mut [0; 17]));
        assert_eq!(hmac_sha1(b"Jefe", &[b"what do ya want ", b"for nothing?"]).to_vec(), hex("effcdf6ae5eb2fa2d27416d5f184df9c259a7c79"));
        let mut x = [0u8; 64];
        x[..20].copy_from_slice(&hex("bd029bbe7f51960bcf9edb2b61f06f0feb5a38b6"));
        assert_eq!(sha1_block(&x).to_vec(), hex("2070b3223dba372fde1c0ffc7b2e3b498b260614"));
        assert!(stretched("x", b"salt", 0).is_none());
        assert_ne!(unguessable::<16>(), unguessable::<16>());
    }
}
#[cfg(test)]
mod zones {
    /// A clock of a zone one hour ahead of UTC that goes to two at 01:00 UTC (as in Europe in March) and back at 01:00 UTC of another day: what it shows on
    /// either side of the change is read with the offset that it had then; the moment of UTC of that is so much earlier.
    #[test]
    fn a_clock_is_read_with_the_offset_that_it_had() {
        const H: i64 = 3600;
        let (spring, autumn) = (100 * 24 * H + H, 300 * 24 * H + H);
        let zone = |u: i64| if (spring..autumn).contains(&u) { 2 * H } else { H };
        let at = |local: i64| super::offset_at_local(local, zone);
        // half an hour before the change: 01:30 on the clock is 00:30 UTC; half an hour after it: 03:30 is 01:30 UTC
        assert_eq!((at(spring + H / 2), at(spring + 2 * H + H / 2)), (H, 2 * H));
        // in autumn 01:30 on the clock is before it, at two hours; 03:30 after it, at one
        assert_eq!((at(autumn + H / 2), at(autumn + 2 * H + H / 2)), (2 * H, H));
        // far from a change, the offset of then; what the clock jumps over (02:30 in spring): after the jump
        assert_eq!((at(10 * 24 * H), at(200 * 24 * H), at(spring + H + H / 2)), (H, 2 * H, 2 * H));
        for local in (spring - 3 * H..spring + 4 * H).step_by(600).chain((autumn - 3 * H..autumn + 4 * H).step_by(600)) {
            let z = at(local);
            assert!(zone(local - z) == z || (spring + H..spring + 2 * H).contains(&local), "{local}: {z}");
        }
    }
}
#[cfg(test)]
mod waited {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
    /// A thread of a low class is scheduled like the one that waits for it, from the moment it is lifted to the end of the work, and not longer.
    #[test]
    fn whoever_waits_lifts_whoever_works() {
        let (w, step) = (Arc::new(Waited::default()), Arc::new(AtomicU32::new(0)));
        assert!(!w.lift(Qos::UserInitiated), "nobody is in");
        let (w2, s2) = (w.clone(), step.clone());
        // (not by joining: whoever joins lifts as well)
        let (tell, told) = std::sync::mpsc::channel();
        let t = std::thread::spawn(move || {
            set_thread_qos(Qos::Utility);
            let until = |n: u32| while s2.load(SeqCst) < n { std::thread::yield_now() };
            // (a class takes effect at once or when the thread is scheduled next)
            let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
            let mut first = thread_priority();
            while first > 20 && std::time::Instant::now() < end {
                std::thread::yield_now();
                first = thread_priority();
            }
            let inside = w2.enter();
            s2.store(1, SeqCst);
            until(2);
            let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
            let mut lifted = thread_priority();
            while lifted <= first && std::time::Instant::now() < end {
                std::thread::yield_now();
                lifted = thread_priority();
            }
            drop(inside);
            let mut after = thread_priority();
            while after >= lifted && std::time::Instant::now() < end {
                std::thread::yield_now();
                after = thread_priority();
            }
            tell.send((first, lifted, after)).unwrap();
        });
        while step.load(SeqCst) < 1 {
            std::thread::yield_now();
        }
        assert!(w.lift(Qos::UserInitiated) && w.lift(Qos::UserInitiated), "once is enough");
        step.store(2, SeqCst);
        let (first, lifted, after) = told.recv().unwrap();
        t.join().unwrap();
        assert!(first <= 20 && lifted >= 31 && after <= 20, "{first} {lifted} {after}");
        assert!(!w.lift(Qos::UserInitiated), "it has left");
    }
}
#[cfg(test)]
mod names {
    use super::*;
    /// What is not looked at is what the system leaves as it is, alone and behind signs that could take it in.
    #[test]
    fn what_is_looked_for_is_folded() {
        for (a, b) in [
            ("\u{dc}ber", "u\u{308}BER"), ("\u{39f}\u{394}\u{39f}\u{3a3}", "\u{3bf}\u{3b4}\u{3bf}\u{3c2}"), ("STRA\u{1e9e}E", "stra\u{df}e"), ("STRASSE", "stra\u{df}e"), ("\u{130}", "I\u{307}"), ("\u{130}", "i"),
            ("\u{131}", "I"), ("\u{fb01}", "FI"), ("\u{212a}", "k"), ("\u{10400}", "\u{10428}"), ("\u{1fb3}", "\u{391}\u{399}"), ("\u{587}", "\u{535}\u{552}"), ("i\u{323}\u{307}", "\u{1ecb}"), ("\u{3b1}\u{345}\u{301}", "\u{1fb4}"),
        ] {
            assert_eq!(folded(a), folded(b), "{a} {b}");
        }
        for (a, b) in [("\u{dc}", "u"), ("\u{e9}", "\u{e8}"), ("\u{df}", "s"), ("\u{e7}", "c"), ("\u{10b}", "c"), ("\u{e5}", "a"), ("\u{f1}", "n"), ("\u{11f}", "g")] {
            assert_ne!(folded(a), folded(b), "{a} {b}");
        }
        // every sign, and every letter with every mark that is put together with one: composed first or not, in capitals and in small letters, and folded
        // again. (The small iota of Greek becomes a letter in capitals: a mark that stands behind it would be on that one, which reads otherwise.)
        let mut bad = vec![];
        let mut check = |t: &str| {
            let f = folded(t);
            for (how, o) in [("composed", nfc(t).into_owned()), ("capitals", nfc(t).to_uppercase()), ("small", t.to_lowercase()), ("folded", f.clone())] {
                if folded(&o) != f {
                    bad.push(format!("{how} {:x?} {:x?} {:x?}", t.chars().map(|c| c as u32).collect::<Vec<_>>(), f.chars().map(|c| c as u32).collect::<Vec<_>>(), folded(&o).chars().map(|c| c as u32).collect::<Vec<_>>()))
                }
            }
        };
        let all = || (0..0x110000).filter_map(char::from_u32);
        // (what stays as it is and has no case is itself)
        all().filter(|c| (*c as u32) < 0x20000 && (!stays(*c) || c.is_uppercase() || c.is_lowercase())).for_each(|c| check(c.encode_utf8(&mut [0; 4])));
        let letters: Vec<char> = all().take(0x2000).filter(|c| c.is_alphabetic()).collect();
        let iota = |c: char| c == '\u{345}' || c.to_uppercase().any(|u| u == '\u{399}') && !matches!(c, '\u{3b9}' | '\u{399}');
        let marks = (0x300..=0x30c).chain([0x30f, 0x311, 0x313, 0x314, 0x31b]).chain(0x323..=0x328).chain([0x32d, 0x32e, 0x330, 0x331, 0x338, 0x342, 0x345]).filter_map(char::from_u32);
        for m in marks {
            letters.iter().filter(|c| m == '\u{345}' || !iota(**c)).filter(|c| (**c as u32) < 0x530 || (**c as u32) >= 0x1e00).for_each(|c| check(&[*c, m].iter().collect::<String>()))
        }
        assert!(bad.is_empty(), "{}: {:#?}", bad.len(), &bad[..bad.len().min(40)]);
    }
    #[test]
    fn names_are_composed() {
        for (a, b) in [("cafe\u{301}", "caf\u{e9}"), ("\u{304b}\u{3099}", "\u{304c}"), ("\u{1112}\u{1161}\u{11ab}", "\u{d55c}"), ("\u{ac00}\u{11a8}", "\u{ac01}"), ("A\u{30a}", "\u{c5}"), ("\u{212b}", "\u{c5}"), ("\u{f900}", "\u{8c48}")] {
            assert_eq!(nfc(a), b);
            assert!(same_name(a, b) && !same_name(a, "cafe"));
        }
        assert!(matches!(nfc("\u{7535}\u{5f71} \u{2014} caf\u{e9} \u{30ac}"), std::borrow::Cow::Borrowed(_)));
        assert_eq!(nfc(""), "");
        let all: Vec<char> = (0..0x110000).filter_map(char::from_u32).filter(|c| stays(*c)).collect();
        for part in all.chunks(512) {
            let mut t = String::new();
            for c in part {
                for b in ['a', '\u{304b}', '\u{ac00}', '\u{4e00}', '\u{30ab}'] {
                    t.push(b);
                    t.push(*c);
                }
            }
            assert_eq!(composed(&t), t, "{:x}", part[0] as u32);
        }
    }
}

#[cfg(test)]
mod copies {
    use super::*;
    /// A client that is gone is told from one that has only sent its last request.
    #[test]
    fn who_does_not_read_any_more() {
        use std::os::unix::net::UnixStream;
        let (r, w) = std::io::pipe().unwrap();
        assert!(!nobody_reads(&w));
        drop(r);
        assert!(nobody_reads(&w));
        let (a, b) = UnixStream::pair().unwrap();
        assert!(!nobody_reads(&a));
        b.shutdown(std::net::Shutdown::Write).unwrap();
        assert!(!nobody_reads(&a), "it still reads");
        drop(b);
        assert!(nobody_reads(&a));
    }
    /// A copy that is not a clone is whole, with its date, and stops in the middle when it is asked to.
    #[test]
    fn a_copy_stops_when_it_is_asked_to() {
        use std::os::unix::ffi::OsStrExt;
        let d = std::env::temp_dir().join(format!("pn-copy-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (a, b) = (d.join("a"), d.join("b"));
        let data: Vec<u8> = (0..24_000_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
        std::fs::write(&a, &data).unwrap();
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        std::fs::File::options().write(true).open(&a).unwrap().set_modified(old).unwrap();
        let c = |p: &std::path::Path| std::ffi::CString::new(p.as_os_str().as_bytes()).unwrap();
        let asked = std::cell::Cell::new(0);
        copy_bytes(&c(&a), &c(&b), &|| {
            asked.set(asked.get() + 1);
            true
        })
        .unwrap();
        assert!(asked.get() > 3, "asked {} times", asked.get());
        assert!(std::fs::read(&b).unwrap() == data && std::fs::metadata(&b).unwrap().modified().unwrap() == old);
        assert!(copy_bytes(&c(&a), &c(&b), &|| true).is_err(), "never over a file");
        std::fs::remove_file(&b).unwrap();
        let n = std::cell::Cell::new(0);
        let e = copy_bytes(&c(&a), &c(&b), &|| {
            n.set(n.get() + 1);
            n.get() < 3
        });
        assert_eq!(e.unwrap_err().kind(), std::io::ErrorKind::Interrupted);
        assert!(std::fs::metadata(&b).map_or(0, |m| m.len()) < data.len() as u64);
        let _ = std::fs::remove_file(&b);
        copy_file(&a, &b, &|| true).unwrap();
        assert!(std::fs::read(&b).unwrap() == data);
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn volumes() {
        use std::path::Path;
        let (a, b) = (volume(Path::new("/")), volume(Path::new(env!("CARGO_MANIFEST_DIR"))));
        assert!(a.as_ref().is_some_and(|v| v.len() == 32) && b.as_ref().is_some_and(|v| v.len() == 32) && volume(Path::new("/")) == a, "{a:?} {b:?}");
        // what is not there lies where it would
        assert_eq!(volume(&Path::new(env!("CARGO_MANIFEST_DIR")).join("not/there")), b);
        // (no disk: no numbers)
        assert_eq!(volume(Path::new("/dev/null")), None);
        pretend_volume(Path::new("/no/such"), Some("x"));
        assert_eq!((volume(Path::new("/no/such/file")), volume(Path::new("/no/suchlike"))), (Some("x".into()), a));
    }
}
#[cfg(test)]
mod threads {
    use super::*;
    /// More of them than the first list has room for, each by its name, and none that is gone.
    #[test]
    fn every_thread_is_named_while_it_is_there() {
        let gate = std::sync::Arc::new((std::sync::Mutex::new(false), std::sync::Condvar::new()));
        let all: Vec<_> = (0..1100)
            .map(|_| {
                let g = gate.clone();
                spawn("counted", Qos::Utility, move || drop(g.1.wait_while(g.0.lock().unwrap(), |open| !*open).unwrap()))
            })
            .collect();
        let n = || thread_names().iter().filter(|n| *n == "counted").count();
        // (one takes its name when it begins to run, and is taken off the list of the system a moment after it was joined)
        let until = |want: usize| {
            let t0 = std::time::Instant::now();
            while n() != want && t0.elapsed().as_secs() < 60 {
                std::thread::sleep(std::time::Duration::from_millis(5))
            }
            assert_eq!(n(), want);
        };
        until(1100);
        *gate.0.lock().unwrap() = true;
        gate.1.notify_all();
        all.into_iter().for_each(|t| t.join().unwrap());
        until(0);
    }
}

/// Those of these files that another program of this user has open and may write into. One look at every open file of every process, however many are asked for.
pub fn written_by_others(files: &[std::path::PathBuf]) -> std::collections::HashSet<std::path::PathBuf> {
    use std::collections::{HashMap, HashSet};
    use std::os::unix::ffi::OsStrExt;
    unsafe extern "C" {
        fn proc_listallpids(out: *mut libc::c_void, room: libc::c_int) -> libc::c_int;
        fn proc_pidfdinfo(pid: libc::c_int, fd: libc::c_int, flavor: libc::c_int, out: *mut libc::c_void, room: libc::c_int) -> libc::c_int;
    }
    // libproc.h and sys/proc_info.h: descriptors of a process, 8 bytes each (number, kind: 1 is a file); what a descriptor is, with its path
    // (24 bytes of the descriptor, the first four of which say how it was opened; 152 of the file; 1,024 of the path)
    const LIST_FDS: i32 = 1;
    const FD_VNODE: u32 = 1;
    const VNODE_PATH: i32 = 2;
    const PATH_AT: usize = 24 + 152;
    const INFO: usize = PATH_AT + 1024;
    let want: HashMap<Vec<u8>, &std::path::PathBuf> = files.iter().filter_map(|p| Some((p.canonicalize().ok()?.as_os_str().as_bytes().to_vec(), p))).collect();
    let mut found = HashSet::new();
    if want.is_empty() {
        return found;
    }
    let mut pids = vec![0i32; 16384];
    let room = std::mem::size_of_val(&pids[..]) as i32;
    // SAFETY: the buffer has `room` bytes.
    let n = unsafe { proc_listallpids(pids.as_mut_ptr().cast(), room) };
    pids.truncate((n.max(0) as usize).min(pids.len()));
    let me = std::process::id() as i32;
    let mut fds = vec![[0u32; 2]; 16384];
    for pid in pids.into_iter().filter(|x| *x > 0 && *x != me) {
        let room = std::mem::size_of_val(&fds[..]) as i32;
        // SAFETY: the buffer has `room` bytes. (A process of another user gives none.)
        let n = unsafe { libc::proc_pidinfo(pid, LIST_FDS, 0, fds.as_mut_ptr().cast(), room) };
        for f in fds.iter().take((n.max(0) as usize / 8).min(fds.len())).filter(|f| f[1] == FD_VNODE) {
            let mut b = [0u8; INFO];
            // SAFETY: the buffer has INFO bytes.
            let n = unsafe { proc_pidfdinfo(pid, f[0] as i32, VNODE_PATH, b.as_mut_ptr().cast(), INFO as i32) };
            // FWRITE (sys/fcntl.h)
            if n != INFO as i32 || u32::from_ne_bytes([b[0], b[1], b[2], b[3]]) & 2 == 0 {
                continue;
            }
            let path = b[PATH_AT..].split(|x| *x == 0).next().unwrap_or(&[]);
            if let Some(p) = want.get(path) {
                found.insert((*p).clone());
            }
        }
    }
    found
}
