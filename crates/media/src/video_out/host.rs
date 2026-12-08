//! The helper process of one plug-in for a video output: it loads the library, asks it, and gives it the frames that lie in shared memory. Started by
//! `video_out::start`; nothing else of Pounce runs here.
use super::abi;
use super::{CHANNELS, Device, Fields, Memory, Mode, SLOTS, Told};
use crate::*;
use pn_gpu::Shared;
use serde_json::{Value, json};
use std::ffi::{CStr, CString, c_char, c_void};
use std::os::fd::OwnedFd;

const WHY: usize = 512;
/// More devices, or formats of one, than anything has.
const MOST: u32 = 256;
struct Functions {
    devices: unsafe extern "C" fn(*mut *const abi::Device) -> u32,
    open: unsafe extern "C" fn(*const c_char, *const abi::Mode, u32, *mut c_char, usize) -> *mut c_void,
    write: unsafe extern "C" fn(*mut c_void, *const abi::Frame, *mut c_char, usize) -> i32,
    close: unsafe extern "C" fn(*mut c_void),
}
struct Opened {
    it: *mut c_void,
    shared: Arc<Shared>,
    mode: Mode,
    channels: u32,
}
#[derive(Default)]
struct Served {
    f: Option<Functions>,
    open: Option<Opened>,
}
/// Text of a plug-in: at most `most` bytes of it are read.
fn text(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: the interface says that it is a C string; it is code of another maker, in a process of its own.
    unsafe { CStr::from_ptr(p) }.to_string_lossy().chars().take(300).collect()
}
fn load(path: &str) -> Result<Functions> {
    let c = CString::new(path)?;
    // SAFETY: loads code of another maker: that is what this process is for (nothing else of Pounce runs here).
    let lib = unsafe { libc::dlopen(c.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
    if lib.is_null() {
        // SAFETY: dlerror returns null or a C string.
        bail!("it cannot be loaded: {}", text(unsafe { libc::dlerror() }));
    }
    // SAFETY: a symbol of the library just loaded.
    let s = unsafe { libc::dlsym(lib, c"pounce_video_out".as_ptr()) };
    ensure!(!s.is_null(), "it is no plug-in for a video output: pounce_video_out is missing");
    // SAFETY: the symbol has this type (pounce_video_out.h).
    let entry: abi::Entry = unsafe { std::mem::transmute(s) };
    // SAFETY: the entry of the plug-in; what it answers lives as long as the library, which is never unloaded.
    let p = unsafe { entry(abi::VERSION).as_ref() }.with_context(|| format!("it does not know version {} of the interface", abi::VERSION))?;
    ensure!(p.version == abi::VERSION, "it is for version {} of the interface, not {}", p.version, abi::VERSION);
    match (p.devices, p.open, p.write, p.close) {
        (Some(devices), Some(open), Some(write), Some(close)) => Ok(Functions { devices, open, write, close }),
        _ => bail!("one of its functions is missing"),
    }
}
fn devices(f: &Functions) -> Vec<Device> {
    let mut p: *const abi::Device = std::ptr::null();
    // SAFETY: the function of the plug-in, with room for one pointer.
    let n = unsafe { (f.devices)(&mut p) };
    if p.is_null() {
        return vec![];
    }
    // SAFETY: the interface says that so many devices lie there until the next call.
    let all = unsafe { std::slice::from_raw_parts(p, n.min(MOST) as usize) };
    all.iter().map(|d| {
        let modes = if d.modes.is_null() { &[] } else {
            // SAFETY: as above.
            unsafe { std::slice::from_raw_parts(d.modes, d.mode_count.min(MOST) as usize) }
        };
        let mode = |m: &abi::Mode| Some(Mode { width: m.width, height: m.height, rate: rate(m)?, fields: *Fields::ALL.get(m.fields as usize)? });
        Device { plugin: String::new(), id: text(d.id), name: text(d.name), modes: modes.iter().filter_map(mode).collect(), channels: d.channels.min(64), pq: d.hdr & 1 != 0, hlg: d.hdr & 2 != 0 }
    }).collect()
}
fn rate(m: &abi::Mode) -> Option<FrameRate> {
    let fine = (1..=10_000_000).contains(&m.rate_num) && (1..=10_000_000).contains(&m.rate_den);
    fine.then(|| FrameRate::new(m.rate_num as _, m.rate_den as _))
}
/// What the plug-in wrote as a reason.
fn why(b: &[u8; WHY]) -> String {
    let s = CStr::from_bytes_until_nul(b).map(|s| s.to_string_lossy().trim().to_string()).unwrap_or_default();
    if s.is_empty() { "the plug-in does not say why".into() } else { s }
}
fn serve(s: &mut Served, a: &Value, fds: Vec<OwnedFd>) -> Result<Value> {
    let op = a["op"].as_str().unwrap_or("");
    if op == "load" {
        ensure!(s.f.is_none(), "one plug-in is loaded already");
        s.f = Some(load(a["path"].as_str().context("path")?)?);
        return Ok(json!({}));
    }
    let f = s.f.as_ref().context("no plug-in is loaded")?;
    match op {
        "devices" => Ok(json!({"devices": devices(f)})),
        "open" => {
            ensure!(s.open.is_none(), "an output is open already");
            let mode: Mode = serde_json::from_value(a["mode"].clone())?;
            let channels = a["channels"].as_u64().unwrap_or(0).min(CHANNELS as u64) as u32;
            let bytes = a["bytes"].as_u64().context("bytes")? as usize;
            ensure!(mode.fine() && bytes >= Memory::sizes(&mode).1 * SLOTS, "memory of {bytes} bytes");
            let shared = Shared::open(fds.into_iter().next().context("no memory came")?, bytes)?;
            let id = CString::new(a["id"].as_str().context("id")?)?;
            let m = abi::Mode { width: mode.width, height: mode.height, rate_num: mode.rate.num as u32, rate_den: mode.rate.den as u32, fields: mode.fields as u32 };
            let mut say = [0u8; WHY];
            // SAFETY: pointers to values that live through the call; the length of the room is its own.
            let it = unsafe { (f.open)(id.as_ptr(), &m, channels, say.as_mut_ptr() as *mut c_char, WHY - 1) };
            ensure!(!it.is_null(), "{}", why(&say));
            s.open = Some(Opened { it, shared, mode, channels });
            Ok(json!({}))
        }
        "write" => {
            let o = s.open.as_ref().context("no output is open")?;
            let t: Told = serde_json::from_value(a.clone())?;
            let slot = a["slot"].as_u64().filter(|n| *n < SLOTS as u64).context("slot")? as usize;
            let (picture, all) = Memory::sizes(&o.mode);
            let at = slot * all;
            let mut say = [0u8; WHY];
            // SAFETY: both lie inside of the shared memory, which was checked to hold every slot when it was opened and lives as long as `o`.
            let (pixels, sound) = unsafe { (o.shared.contents().add(at) as *const u8, o.shared.contents().add(at + picture) as *const i32) };
            let has_sound = o.channels > 0 && t.samples > 0;
            let frame = abi::Frame {
                size: size_of::<abi::Frame>() as u32,
                row_bytes: o.mode.row_bytes() as u32,
                number: t.number,
                pixels,
                sound: if has_sound { sound } else { std::ptr::null() },
                sound_frames: if has_sound { t.samples.min(super::SAMPLES as u32) } else { 0 },
                sound_channels: if has_sound { o.channels } else { 0 },
                primaries: t.primaries,
                transfer: t.transfer,
                matrix: t.matrix,
                full_range: t.full_range as u32,
                mastering: t.mastering,
                max_luminance: t.luminance[0],
                min_luminance: t.luminance[1],
                max_cll: t.light[0],
                max_fall: t.light[1],
                timecode: t.timecode.unwrap_or([-1; 4]),
                drop_frame: t.drop_frame as u32,
            };
            // SAFETY: what `open` answered, and a frame whose memory stays as it is until the plug-in has answered.
            let r = unsafe { (f.write)(o.it, &frame, say.as_mut_ptr() as *mut c_char, WHY - 1) };
            ensure!(r >= 0, "{}", why(&say));
            Ok(json!({"late": r == 1}))
        }
        "close" => {
            if let Some(o) = s.open.take() {
                // SAFETY: what `open` answered, once.
                unsafe { (f.close)(o.it) }
            }
            Ok(json!({}))
        }
        _ => bail!("the helper has no op {op}"),
    }
}
/// Serves until the other side is gone.
pub(crate) fn run() -> Result<()> {
    let mut served = Served::default();
    crate::allowed::serve(|a, fds| serve(&mut served, a, fds))
}
