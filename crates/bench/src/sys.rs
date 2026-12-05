//! Kernel counters and machine facts. Together with `alloc` the only unsafe code of pn-bench.
//!
//! Instructions, cycles and energy come from the CPU's own counters (`thread_selfcounts`, `proc_pid_rusage`), which need no privileges and
//! do not move when another process takes the core away; wall time does.
#![allow(unsafe_code)]
use std::ffi::{CStr, c_int, c_void};

/// Counters of the calling thread since it started.
#[derive(Copy, Clone, Debug, Default)]
pub struct Counters {
    pub instructions: u64,
    pub cycles: u64,
    pub cpu_ns: u64,
    pub energy_nj: u64,
    /// Cycles spent on efficiency cores.
    pub e_cycles: u64,
}
impl std::ops::Sub for Counters {
    type Output = Counters;
    fn sub(self, o: Counters) -> Counters {
        Counters {
            instructions: self.instructions.saturating_sub(o.instructions),
            cycles: self.cycles.saturating_sub(o.cycles),
            cpu_ns: self.cpu_ns.saturating_sub(o.cpu_ns),
            energy_nj: self.energy_nj.saturating_sub(o.energy_nj),
            e_cycles: self.e_cycles.saturating_sub(o.e_cycles),
        }
    }
}
/// One performance level as reported by the kernel (`struct thsc_time_energy_cpi`).
#[repr(C)]
#[derive(Copy, Clone, Default)]
struct Level {
    instructions: u64,
    cycles: u64,
    user: u64,
    system: u64,
    energy_nj: u64,
}
const LEVELS: usize = 4;
const THSC_TIME_ENERGY_CPI_PER_PERF_LEVEL: u32 = 6;
unsafe extern "C" {
    fn thread_selfcounts(kind: u32, buf: *mut c_void, size: usize) -> c_int;
    fn proc_pid_rusage(pid: c_int, flavor: c_int, buffer: *mut c_void) -> c_int;
    fn gethostuuid(id: *mut u8, timeout: *const libc::timespec) -> c_int;
    fn mach_timebase_info(info: *mut c_void) -> c_int;
    fn pthread_set_qos_class_self_np(qos: u32, rel: c_int) -> c_int;
    fn mach_absolute_time() -> u64;
    fn mach_wait_until(deadline: u64) -> c_int;
    fn mach_thread_self() -> u32;
    static mach_task_self_: u32;
    fn task_threads(task: u32, list: *mut *mut u32, n: *mut u32) -> c_int;
    fn pthread_from_mach_thread_np(thread: u32) -> libc::pthread_t;
    fn pthread_getname_np(t: libc::pthread_t, name: *mut libc::c_char, len: usize) -> c_int;
    fn mach_port_deallocate(task: u32, name: u32) -> c_int;
    fn vm_deallocate(task: u32, at: usize, size: usize) -> c_int;
    fn thread_policy_set(thread: u32, flavor: u32, policy: *const u32, count: u32) -> c_int;
}

/// Nanoseconds per Mach tick as a ratio.
fn timebase() -> (u64, u64) {
    static T: std::sync::OnceLock<(u64, u64)> = std::sync::OnceLock::new();
    *T.get_or_init(|| {
        let mut i = [0u32; 2];
        // SAFETY: the buffer has the layout of `mach_timebase_info` (numerator, denominator).
        unsafe { mach_timebase_info(i.as_mut_ptr().cast()) };
        (i[0].max(1) as u64, i[1].max(1) as u64)
    })
}
fn ticks_ns(t: u64) -> u64 {
    let (n, d) = timebase();
    (t as u128 * n as u128 / d as u128) as u64
}
pub fn counters() -> Counters {
    let mut l = [Level::default(); LEVELS];
    let n = perf_levels().clamp(1, LEVELS);
    // SAFETY: the buffer holds `n` records of the layout this kind fills; the kernel checks the size.
    let r = unsafe { thread_selfcounts(THSC_TIME_ENERGY_CPI_PER_PERF_LEVEL, l.as_mut_ptr().cast(), n * size_of::<Level>()) };
    if r != 0 {
        return Counters::default();
    }
    let l = &l[..n];
    Counters {
        instructions: l.iter().map(|x| x.instructions).sum(),
        cycles: l.iter().map(|x| x.cycles).sum(),
        cpu_ns: ticks_ns(l.iter().map(|x| x.user + x.system).sum()),
        energy_nj: l.iter().map(|x| x.energy_nj).sum(),
        e_cycles: l.iter().skip(1).map(|x| x.cycles).sum(),
    }
}
/// Whether the counters work on this machine.
pub fn counters_available() -> bool {
    counters().instructions > 0
}
fn perf_levels() -> usize {
    static N: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *N.get_or_init(|| sysctl_u64(c"hw.nperflevels").unwrap_or(1) as usize)
}

/// Resource use of a whole process.
#[derive(Copy, Clone, Debug, Default)]
pub struct Usage {
    pub cpu_ns: u64,
    pub instructions: u64,
    pub cycles: u64,
    /// CPU energy attributed to the process.
    pub energy_nj: u64,
    pub idle_wakeups: u64,
    pub interrupt_wakeups: u64,
    pub disk_read: u64,
    pub disk_written: u64,
    pub page_ins: u64,
    /// What Activity Monitor calls memory, including GPU and IOSurface memory charged to the process.
    pub footprint: u64,
    pub footprint_peak: u64,
}
impl std::ops::Sub for Usage {
    type Output = Usage;
    /// Counters as differences, memory as it was at the end.
    fn sub(self, o: Usage) -> Usage {
        Usage {
            cpu_ns: self.cpu_ns.saturating_sub(o.cpu_ns),
            instructions: self.instructions.saturating_sub(o.instructions),
            cycles: self.cycles.saturating_sub(o.cycles),
            energy_nj: self.energy_nj.saturating_sub(o.energy_nj),
            idle_wakeups: self.idle_wakeups.saturating_sub(o.idle_wakeups),
            interrupt_wakeups: self.interrupt_wakeups.saturating_sub(o.interrupt_wakeups),
            disk_read: self.disk_read.saturating_sub(o.disk_read),
            disk_written: self.disk_written.saturating_sub(o.disk_written),
            page_ins: self.page_ins.saturating_sub(o.page_ins),
            footprint: self.footprint,
            footprint_peak: self.footprint_peak,
        }
    }
}
/// `struct rusage_info_v6` from <sys/resource.h> (16 byte uuid, then 64-bit fields).
#[repr(C)]
struct RusageV6 {
    uuid: [u8; 16],
    f: [u64; 56],
}
const RUSAGE_INFO_V6: c_int = 6;
pub fn usage_of(pid: u32) -> Option<Usage> {
    let mut r = RusageV6 { uuid: [0; 16], f: [0; 56] };
    // SAFETY: the buffer has the size and layout of the requested flavor.
    let ok = unsafe { proc_pid_rusage(pid as c_int, RUSAGE_INFO_V6, (&raw mut r).cast()) } == 0;
    let f = &r.f;
    ok.then(|| Usage {
        cpu_ns: ticks_ns(f[0] + f[1]),
        idle_wakeups: f[2],
        interrupt_wakeups: f[3],
        page_ins: f[4],
        footprint: f[7],
        disk_read: f[16],
        disk_written: f[17],
        footprint_peak: f[28],
        instructions: f[29],
        cycles: f[30],
        energy_nj: f[40],
    })
}
/// System calls of a process so far: of the kernel itself (files, sockets), and messages to others.
pub fn syscalls_of(pid: u32) -> Option<(u64, u64)> {
    // SAFETY: plain data; every bit pattern is a value.
    let mut t: libc::proc_taskinfo = unsafe { std::mem::zeroed() };
    let n = size_of::<libc::proc_taskinfo>() as c_int;
    // SAFETY: the buffer has the size and layout of the flavor.
    let got = unsafe { libc::proc_pidinfo(pid as c_int, libc::PROC_PIDTASKINFO, 0, (&raw mut t).cast(), n) };
    (got == n).then_some((t.pti_syscalls_unix as u32 as u64, t.pti_syscalls_mach as u32 as u64))
}
pub fn usage() -> Usage {
    usage_of(std::process::id()).unwrap_or_default()
}

fn sysctl_raw(name: &CStr) -> Option<Vec<u8>> {
    let mut n = 0usize;
    // SAFETY: size query with a null buffer.
    if unsafe { libc::sysctlbyname(name.as_ptr(), std::ptr::null_mut(), &mut n, std::ptr::null_mut(), 0) } != 0 || n == 0 {
        return None;
    }
    let mut v = vec![0u8; n];
    // SAFETY: v holds n bytes.
    if unsafe { libc::sysctlbyname(name.as_ptr(), v.as_mut_ptr().cast(), &mut n, std::ptr::null_mut(), 0) } != 0 {
        return None;
    }
    v.truncate(n);
    Some(v)
}
pub fn sysctl_u64(name: &CStr) -> Option<u64> {
    let v = sysctl_raw(name)?;
    match v.len() {
        4 => Some(u32::from_ne_bytes(v[..4].try_into().ok()?) as u64),
        8 => Some(u64::from_ne_bytes(v[..8].try_into().ok()?)),
        _ => None,
    }
}
pub fn sysctl_str(name: &CStr) -> Option<String> {
    let v = sysctl_raw(name)?;
    Some(String::from_utf8_lossy(&v).trim_end_matches('\0').to_string())
}
/// Programs that run or want to, of the last minute: what stands beside a number that others disturb.
pub fn load() -> Option<f64> {
    // struct loadavg: three fixed-point numbers, and what is one in them
    let v = sysctl_raw(c"vm.loadavg")?;
    let one = u32::from_ne_bytes(v.get(..4)?.try_into().ok()?) as f64;
    let scale = i64::from_ne_bytes(v.get(16..24)?.try_into().ok()?) as f64;
    (scale > 0.0).then(|| one / scale)
}
/// Stable identity of this machine; hash it before writing it anywhere.
pub fn host_uuid() -> [u8; 16] {
    let mut id = [0u8; 16];
    let t = libc::timespec { tv_sec: 5, tv_nsec: 0 };
    // SAFETY: 16 byte buffer as documented, valid timeout.
    unsafe { gethostuuid(id.as_mut_ptr(), &t) };
    id
}
/// Prefer performance cores, as the product's interactive threads do.
pub fn use_performance_cores() {
    const USER_INTERACTIVE: u32 = 0x21;
    // SAFETY: plain call on the current thread.
    unsafe { pthread_set_qos_class_self_np(USER_INTERACTIVE, 0) };
}
fn ns_ticks(ns: f64) -> u64 {
    let (n, d) = timebase();
    (ns * d as f64 / n as f64).max(0.0) as u64
}
/// Makes the calling thread one with a time constraint, as the threads of CoreAudio and of a display link's own thread are: in every `period` it
/// works for `work` and is done `within` (milliseconds). False: the system did not want to.
pub fn real_time(period: f64, work: f64, within: f64) -> bool {
    const THREAD_TIME_CONSTRAINT_POLICY: u32 = 2;
    let t = |ms: f64| ns_ticks(ms * 1e6) as u32;
    let p = [t(period), t(work), t(within), 1];
    // SAFETY: `p` has the layout of `thread_time_constraint_policy` (four 32-bit words) and its count is said.
    unsafe { thread_policy_set(mach_thread_self(), THREAD_TIME_CONSTRAINT_POLICY, p.as_ptr(), 4) == 0 }
}
/// `sleep_until` by the kernel's own timer, without the leeway of a sleep.
pub fn wait_until(deadline: std::time::Instant) -> std::time::Duration {
    let left = deadline.saturating_duration_since(std::time::Instant::now());
    if !left.is_zero() {
        // SAFETY: plain calls.
        unsafe { mach_wait_until(mach_absolute_time() + ns_ticks(left.as_nanos() as f64)) };
    }
    deadline.elapsed()
}
/// Whether this process has a thread of that name.
pub fn has_thread(name: &str) -> bool {
    // SAFETY: the list of ports is the kernel's own copy, of `n` words; every port and the list are given back below. A thread that is gone
    // meanwhile has no pthread.
    unsafe {
        let (me, mut list, mut n) = (mach_task_self_, std::ptr::null_mut::<u32>(), 0u32);
        if task_threads(me, &mut list, &mut n) != 0 {
            return false;
        }
        let mut found = false;
        for k in 0..n as usize {
            let port = *list.add(k);
            let mut buf = [0 as libc::c_char; 64];
            let t = pthread_from_mach_thread_np(port);
            if t != 0 && pthread_getname_np(t, buf.as_mut_ptr(), buf.len()) == 0 {
                found |= CStr::from_ptr(buf.as_ptr()).to_bytes() == name.as_bytes();
            }
            mach_port_deallocate(me, port);
        }
        vm_deallocate(me, list as usize, n as usize * 4);
        found
    }
}
/// Nanoseconds a thread overslept when asked to wake at `deadline` (a property of the machine and its load).
pub fn sleep_until(deadline: std::time::Instant) -> std::time::Duration {
    let now = std::time::Instant::now();
    if deadline > now {
        std::thread::sleep(deadline - now);
    }
    deadline.elapsed()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counters_count() {
        let a = counters();
        let mut x = 1u64;
        for i in 0..1_000_000u64 {
            x = std::hint::black_box(x.wrapping_mul(i | 1));
        }
        let d = counters() - a;
        assert!(d.instructions > 1_000_000, "{d:?} {x}");
        assert!(d.cycles > 100_000 && d.cpu_ns > 100_000, "{d:?}");
    }
    #[test]
    fn process_usage() {
        let u = usage();
        assert!(u.footprint > 1 << 20 && u.instructions > 0 && u.footprint_peak >= u.footprint / 2, "{u:?}");
        assert!(sysctl_str(c"hw.model").is_some_and(|s| !s.is_empty()));
        assert_ne!(host_uuid(), [0; 16]);
    }
}
