//! CoreAudio output, device enumeration, hot-plug notification, host clock and realtime thread policy. The only module of the crate with
//! `unsafe` code; everything it exposes is safe.
#![allow(unsafe_code)]
use objc2_audio_toolbox::*;
use objc2_core_audio::*;
use objc2_core_audio_types::*;
use objc2_core_foundation::{CFRetained, CFString};
use pn_base::{Result, bail, ensure, logw};
use std::ffi::c_void;
use std::mem::size_of;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::{NonNull, null, null_mut};

pub mod head;
pub mod input;
pub mod midi;
pub mod ports;
pub mod unit;
pub mod view;
pub mod vst3;

/// Nanoseconds of the host clock (mach_absolute_time; the same time base as `CACurrentMediaTime` and display-link timestamps).
pub fn host_time_ns() -> u64 {
    // SAFETY: no preconditions.
    unsafe { AudioConvertHostTimeToNanos(AudioGetCurrentHostTime()) }
}
/// Gives the calling thread a realtime (time constraint) schedule: it needs `computation_ms` of CPU every `period_ms`.
pub fn promote_thread(period_ms: f64, computation_ms: f64) -> bool {
    // SAFETY: plain value conversions and a policy call on the current thread with a correctly sized struct.
    unsafe {
        let ticks = |ms: f64| AudioConvertNanosToHostTime((ms * 1e6) as u64) as u32;
        let mut p = libc::thread_time_constraint_policy {
            period: ticks(period_ms),
            computation: ticks(computation_ms),
            constraint: ticks(period_ms),
            preemptible: 1,
        };
        let n = (size_of::<libc::thread_time_constraint_policy>() / size_of::<i32>()) as u32;
        libc::thread_policy_set(
            libc::pthread_mach_thread_np(libc::pthread_self()),
            libc::THREAD_TIME_CONSTRAINT_POLICY as u32,
            (&raw mut p).cast(),
            n,
        ) == 0
    }
}

// ------------------------------------------------------------------ properties
fn addr(sel: u32, scope: u32) -> AudioObjectPropertyAddress {
    AudioObjectPropertyAddress { mSelector: sel, mScope: scope, mElement: 0 }
}
const GLOBAL: u32 = kAudioObjectPropertyScopeGlobal;
const OUTPUT: u32 = kAudioObjectPropertyScopeOutput;
const SYSTEM: AudioObjectID = kAudioObjectSystemObject as u32;

/// Values the HAL can fill in directly.
trait Plain: Copy + Default {}
impl Plain for u32 {}
impl Plain for f64 {}
impl Plain for [u32; 2] {}
impl Plain for [f64; 2] {}
fn get<T: Plain>(obj: AudioObjectID, sel: u32, scope: u32) -> Option<T> {
    let mut a = addr(sel, scope);
    let mut v = T::default();
    let mut n = size_of::<T>() as u32;
    // SAFETY: `v` is a plain value with room for `n` bytes; all pointers outlive the call.
    let r =
        unsafe { AudioObjectGetPropertyData(obj, NonNull::from(&mut a), 0, null(), NonNull::from(&mut n), NonNull::from(&mut v).cast()) };
    (r == 0 && n as usize == size_of::<T>()).then_some(v)
}
/// Raw property bytes in 8-byte aligned storage, with the byte length.
fn get_raw(obj: AudioObjectID, sel: u32, scope: u32) -> Option<(Vec<u64>, usize)> {
    let mut a = addr(sel, scope);
    let mut n = 0u32;
    // SAFETY: pointers outlive the calls; the buffer has at least `n` bytes.
    unsafe {
        if AudioObjectGetPropertyDataSize(obj, NonNull::from(&mut a), 0, null(), NonNull::from(&mut n)) != 0 || n == 0 {
            return None;
        }
        let mut b = vec![0u64; (n as usize).div_ceil(8)];
        let p = NonNull::new(b.as_mut_ptr())?;
        (AudioObjectGetPropertyData(obj, NonNull::from(&mut a), 0, null(), NonNull::from(&mut n), p.cast()) == 0).then_some((b, n as usize))
    }
}
fn get_ids(obj: AudioObjectID, sel: u32, scope: u32) -> Vec<u32> {
    let Some((b, n)) = get_raw(obj, sel, scope) else { return vec![] };
    b.iter().flat_map(|w| [*w as u32, (*w >> 32) as u32]).take(n / 4).collect()
}
fn get_string(obj: AudioObjectID, sel: u32) -> Option<String> {
    let mut a = addr(sel, GLOBAL);
    let mut s: *mut CFString = null_mut();
    let mut n = size_of::<*mut CFString>() as u32;
    // SAFETY: the HAL writes one retained CFStringRef; ownership passes to the CFRetained.
    unsafe {
        let r = AudioObjectGetPropertyData(obj, NonNull::from(&mut a), 0, null(), NonNull::from(&mut n), NonNull::from(&mut s).cast());
        if r != 0 {
            return None;
        }
        Some(CFRetained::from_raw(NonNull::new(s)?).to_string())
    }
}
fn output_channels(dev: AudioObjectID) -> u32 {
    let Some((b, n)) = get_raw(dev, kAudioDevicePropertyStreamConfiguration, OUTPUT) else { return 0 };
    // AudioBufferList: u32 count, padding, then {u32 channels, u32 bytes, ptr} per buffer
    let count = b.first().map_or(0, |w| *w as u32 as usize);
    (0..count).filter_map(|i| b.get(1 + 2 * i).filter(|_| 8 + 16 * i < n)).map(|w| *w as u32).sum()
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct DeviceInfo {
    /// Stable identifier for settings files.
    pub uid: String,
    pub name: String,
    pub channels: u32,
    pub rate: f64,
    pub is_default: bool,
    /// Output latency the hardware adds after the callback's timestamp, in seconds.
    pub latency: f64,
    /// Channels (from 1 on) that stereo goes to by itself.
    pub stereo: [u32; 2],
    /// Least and most frames per callback.
    pub buffers: [u32; 2],
}
fn latency_frames(dev: AudioObjectID) -> u32 {
    let stream = get_ids(dev, kAudioDevicePropertyStreams, OUTPUT)
        .first()
        .and_then(|s| get::<u32>(*s, kAudioStreamPropertyLatency, GLOBAL))
        .unwrap_or(0);
    get::<u32>(dev, kAudioDevicePropertyLatency, OUTPUT).unwrap_or(0) + stream
}
fn default_device() -> Option<AudioObjectID> {
    get::<u32>(SYSTEM, kAudioHardwarePropertyDefaultOutputDevice, GLOBAL).filter(|d| *d != 0)
}
fn info(dev: AudioObjectID, default: Option<AudioObjectID>) -> Option<DeviceInfo> {
    let channels = output_channels(dev);
    if channels == 0 || get::<u32>(dev, kAudioDevicePropertyIsHidden, GLOBAL) == Some(1) {
        return None;
    }
    let rate = get::<f64>(dev, kAudioDevicePropertyNominalSampleRate, GLOBAL).unwrap_or(48000.0);
    Some(DeviceInfo {
        uid: get_string(dev, kAudioDevicePropertyDeviceUID)?,
        name: get_string(dev, kAudioObjectPropertyName).unwrap_or_default(),
        channels,
        rate,
        is_default: default == Some(dev),
        latency: latency_frames(dev) as f64 / rate.max(1.0),
        stereo: get(dev, kAudioDevicePropertyPreferredChannelsForStereo, OUTPUT).unwrap_or([1, 2]),
        buffers: get::<[f64; 2]>(dev, kAudioDevicePropertyBufferFrameSizeRange, GLOBAL).map_or([64, 4096], |r| [r[0] as u32, (r[1] as u32).min(SLICE)]),
    })
}
/// Output devices, default first.
pub fn devices() -> Vec<DeviceInfo> {
    let def = default_device();
    let mut v: Vec<DeviceInfo> = get_ids(SYSTEM, kAudioHardwarePropertyDevices, GLOBAL).into_iter().filter_map(|d| info(d, def)).collect();
    v.sort_by_key(|d| !d.is_default);
    v
}

// ------------------------------------------------------------------ notifications
type Notify = Box<dyn Fn() + Send + Sync>;
/// Calls back (on a HAL thread) whenever devices appear, disappear or the default output changes. Stops when dropped.
pub struct Watch {
    f: *mut Notify,
}
// SAFETY: the boxed closure is Send + Sync and only freed on drop after its listeners are removed.
unsafe impl Send for Watch {}
unsafe impl Sync for Watch {}
const WATCHED: [u32; 2] = [kAudioHardwarePropertyDevices, kAudioHardwarePropertyDefaultOutputDevice];
unsafe extern "C-unwind" fn on_change(_: AudioObjectID, _: u32, _: NonNull<AudioObjectPropertyAddress>, data: *mut c_void) -> i32 {
    // SAFETY: `data` is the box registered in `Watch::new`, alive until the listener is removed.
    let f = unsafe { &*data.cast::<Notify>() };
    let _ = catch_unwind(AssertUnwindSafe(f));
    0
}
impl Watch {
    pub fn new(f: impl Fn() + Send + Sync + 'static) -> Watch {
        let f = Box::into_raw(Box::new(Box::new(f) as Notify));
        for s in WATCHED {
            let mut a = addr(s, GLOBAL);
            // SAFETY: the listener has the required signature and its data outlives the registration.
            unsafe { AudioObjectAddPropertyListener(SYSTEM, NonNull::from(&mut a), Some(on_change), f.cast()) };
        }
        Watch { f }
    }
}
impl Drop for Watch {
    fn drop(&mut self) {
        for s in WATCHED {
            let mut a = addr(s, GLOBAL);
            // SAFETY: removes exactly what `new` registered, then frees the closure.
            unsafe { AudioObjectRemovePropertyListener(SYSTEM, NonNull::from(&mut a), Some(on_change), self.f.cast()) };
        }
        // SAFETY: no listener refers to the box any more.
        drop(unsafe { Box::from_raw(self.f) });
    }
}

// ------------------------------------------------------------------ output
/// Frames per callback at most.
const SLICE: u32 = 4096;
/// Fills interleaved stereo; the second argument is the host time (ns) at which the first frame becomes audible.
pub type Callback = Box<dyn FnMut(&mut [f32], u64) + Send>;
struct Context {
    f: Callback,
    latency_ns: u64,
    /// A device of one channel: room for left and right, which it gets together. Else empty.
    two: Vec<f32>,
}
/// An open output unit. Stops and frees itself when dropped.
pub struct Output {
    unit: AudioUnit,
    ctx: *mut Context,
    pub info: DeviceInfo,
    dev: AudioObjectID,
}
// SAFETY: the unit may be controlled from any one thread; the context is only touched by the realtime callback while running.
unsafe impl Send for Output {}

unsafe extern "C-unwind" fn render(
    ctx: NonNull<c_void>,
    _: NonNull<AudioUnitRenderActionFlags>,
    ts: NonNull<AudioTimeStamp>,
    _: u32,
    frames: u32,
    abl: *mut AudioBufferList,
) -> i32 {
    // SAFETY: CoreAudio passes the registered context, a valid timestamp and one interleaved f32 buffer of `frames` frames, of as many channels as `feed` said.
    unsafe {
        let Some(list) = abl.as_mut() else { return 0 };
        let b = &mut list.mBuffers[0];
        let one = !ctx.cast::<Context>().as_ref().two.is_empty();
        let n = (frames as usize * if one { 1 } else { 2 }).min(b.mDataByteSize as usize / 4);
        if b.mData.is_null() || n == 0 {
            return 0;
        }
        let out = std::slice::from_raw_parts_mut(b.mData.cast::<f32>(), n);
        let c = ctx.cast::<Context>().as_mut();
        let ts = ts.as_ref();
        let host =
            if ts.mFlags.contains(AudioTimeStampFlags::HostTimeValid) { AudioConvertHostTimeToNanos(ts.mHostTime) } else { host_time_ns() };
        let at = host + c.latency_ns;
        let Context { f, two, .. } = c;
        let fill = || match one {
            false => f(out, at),
            true => {
                out.fill(0.0);
                let two = &mut two[..(n * 2).min(SLICE as usize * 2)];
                f(two, at);
                out.iter_mut().zip(two.as_chunks::<2>().0).for_each(|(x, [l, r])| *x = 0.5 * (l + r))
            }
        };
        if catch_unwind(AssertUnwindSafe(fill)).is_err() {
            std::slice::from_raw_parts_mut(b.mData.cast::<f32>(), n).fill(0.0);
        }
    }
    0
}
/// The bytes of a value that a unit is told.
fn bytes<T: Copy>(v: &T) -> &[u8] {
    // SAFETY: a live value of plain numbers without gaps (the types of this module: u32, AudioStreamBasicDescription).
    unsafe { std::slice::from_raw_parts((v as *const T).cast(), size_of::<T>()) }
}
/// Everything that an output unit is told before it runs: which device, the sound that it gets, which of its channels plays what. `set`: a property, its scope, its value.
fn feed(dev: AudioObjectID, info: &DeviceInfo, s: &ports::Setup, set: &mut dyn FnMut(u32, u32, &[u8], &str) -> Result<()>) -> Result<()> {
    set(kAudioOutputUnitProperty_CurrentDevice, kAudioUnitScope_Global, bytes(&dev), "selecting the device")?;
    // left and right, or both together where there is one channel (`render`): what the system leaves out of two is not asked
    let n = info.channels.clamp(1, 2);
    let fmt = AudioStreamBasicDescription {
        mSampleRate: s.rate as f64,
        mFormatID: kAudioFormatLinearPCM,
        mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
        mBytesPerPacket: 4 * n,
        mFramesPerPacket: 1,
        mBytesPerFrame: 4 * n,
        mChannelsPerFrame: n,
        mBitsPerChannel: 32,
        mReserved: 0,
    };
    set(kAudioUnitProperty_StreamFormat, kAudioUnitScope_Input, bytes(&fmt), "setting the format")?;
    set(kAudioUnitProperty_MaximumFramesPerSlice, kAudioUnitScope_Global, bytes(&SLICE), "setting the slice size")?;
    let _ = set(kAudioUnitProperty_RenderQuality, kAudioUnitScope_Global, bytes(&127u32), "setting the converter quality");
    // the pair that was chosen, else the one the device has for stereo
    let map = ports::channel_map(info.channels, info.stereo, s.pair);
    if n == 2 && map != [0, 1] {
        let told: Vec<u8> = map.iter().flat_map(|c| c.to_ne_bytes()).collect();
        if let Err(e) = set(kAudioOutputUnitProperty_ChannelMap, kAudioUnitScope_Output, &told, "setting the channel map") {
            logw!("audio", "{}: {e:#}; left and right are on its first two channels", info.name)
        }
    }
    Ok(())
}
fn check(r: i32, what: &str) -> Result<()> {
    ensure!(r == 0, "audio device: {what} failed ({r})");
    Ok(())
}
impl Output {
    /// Opens a device for interleaved stereo f32 at `rate`; the unit converts when the hardware runs at another rate.
    pub fn open(s: &ports::Setup, f: Callback) -> Result<Output> {
        let uid = s.uid.as_deref();
        let def = default_device();
        let dev = match uid {
            Some(u) => get_ids(SYSTEM, kAudioHardwarePropertyDevices, GLOBAL)
                .into_iter()
                .find(|d| get_string(*d, kAudioDevicePropertyDeviceUID).as_deref() == Some(u)),
            None => def,
        };
        let Some(dev) = dev else { bail!("audio output device {} is not available", uid.unwrap_or("(default)")) };
        let Some(info) = info(dev, def) else { bail!("audio device has no output channels") };
        let mut desc = AudioComponentDescription {
            componentType: kAudioUnitType_Output,
            componentSubType: kAudioUnitSubType_HALOutput,
            componentManufacturer: kAudioUnitManufacturer_Apple,
            componentFlags: 0,
            componentFlagsMask: 0,
        };
        // SAFETY: standard AUHAL setup; every pointer refers to a live local or the boxed context, sizes match the property types.
        unsafe {
            let comp = AudioComponentFindNext(null_mut(), NonNull::from(&mut desc));
            ensure!(!comp.is_null(), "no HAL output unit");
            let mut unit: AudioUnit = null_mut();
            check(AudioComponentInstanceNew(comp, NonNull::from(&mut unit)), "opening the output unit")?;
            let latency_ns = (info.latency * 1e9) as u64;
            let two = vec![0.0; if info.channels < 2 { SLICE as usize * 2 } else { 0 }];
            let ctx = Box::into_raw(Box::new(Context { f, latency_ns, two }));
            let out = Output { unit, ctx, info, dev };
            out.buffer(s.buffer);
            let mut set = |id: u32, scope: u32, v: &[u8], what: &str| check(AudioUnitSetProperty(unit, id, scope, 0, v.as_ptr().cast(), v.len() as u32), what);
            feed(dev, &out.info, s, &mut set)?;
            let cb = AURenderCallbackStruct { inputProc: Some(render), inputProcRefCon: ctx.cast() };
            let n = size_of::<AURenderCallbackStruct>() as u32;
            check(AudioUnitSetProperty(unit, kAudioUnitProperty_SetRenderCallback, kAudioUnitScope_Input, 0, (&raw const cb).cast(), n), "installing the callback")?;
            check(AudioUnitInitialize(unit), "initializing")?;
            Ok(out)
        }
    }
    /// Frames per callback of this process, 0: as many as the device has by itself (which is only said again after it was something else).
    fn buffer(&self, frames: u32) {
        use std::sync::atomic::{AtomicBool, Ordering::*};
        static OTHER: AtomicBool = AtomicBool::new(false);
        if frames == 0 && !OTHER.swap(false, AcqRel) {
            return;
        }
        OTHER.store(frames != 0, Release);
        let n = if frames == 0 { 512 } else { frames.clamp(self.info.buffers[0], self.info.buffers[1].max(self.info.buffers[0])) };
        let mut a = addr(kAudioDevicePropertyBufferFrameSize, GLOBAL);
        // SAFETY: the value is a plain u32 that outlives the call; a device that refuses keeps the size it has.
        unsafe { AudioObjectSetPropertyData(self.dev, NonNull::from(&mut a), 0, null(), 4, NonNull::from(&n).cast()) };
    }
    pub fn start(&self) -> Result<()> {
        // SAFETY: the unit is initialized.
        check(unsafe { AudioOutputUnitStart(self.unit) }, "starting")
    }
    pub fn stop(&self) {
        // SAFETY: the unit is initialized; returns after the callback has finished.
        unsafe { AudioOutputUnitStop(self.unit) };
    }
    /// The device still exists and (when opened as the default) still is the default output.
    pub fn alive(&self) -> bool {
        get::<u32>(self.dev, kAudioDevicePropertyDeviceIsAlive, GLOBAL) == Some(1)
    }
    pub fn is_default(&self) -> bool {
        default_device() == Some(self.dev)
    }
}
impl Drop for Output {
    fn drop(&mut self) {
        // SAFETY: stop waits for the callback; afterwards nothing uses the context.
        unsafe {
            AudioOutputUnitStop(self.unit);
            AudioUnitUninitialize(self.unit);
            AudioComponentInstanceDispose(self.unit);
            drop(Box::from_raw(self.ctx));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn host_clock_runs_and_enumeration_is_sane() {
        let a = host_time_ns();
        std::thread::sleep(std::time::Duration::from_millis(5));
        let d = host_time_ns() - a;
        assert!((4_000_000..500_000_000).contains(&d), "{d}");
        for d in devices() {
            assert!(!d.uid.is_empty() && d.channels > 0 && d.rate > 0.0 && d.latency >= 0.0, "{d:?}");
        }
        drop(Watch::new(|| {}));
    }
    /// What CoreAudio is told of a device, by a stand-in that writes it down: no device of this Mac is opened.
    #[test]
    fn the_system_is_told_which_channel_plays_what() {
        let told = |channels: u32, stereo: [u32; 2], pair: [u32; 2]| {
            let info = DeviceInfo { stereo, ..ports::Virtual::device("stand-in", channels) };
            let mut v: Vec<(u32, u32, Vec<u8>)> = vec![];
            let s = ports::Setup { uid: None, rate: 48000, buffer: 0, pair };
            feed(77, &info, &s, &mut |id, scope, b, _| { v.push((id, scope, b.to_vec())); Ok(()) }).unwrap();
            assert_eq!(v[0], (kAudioOutputUnitProperty_CurrentDevice, kAudioUnitScope_Global, 77u32.to_ne_bytes().to_vec()));
            let f = &v.iter().find(|x| x.0 == kAudioUnitProperty_StreamFormat).unwrap().2;
            let word = |i: usize| u32::from_ne_bytes(f[i..i + 4].try_into().unwrap());
            let map = v.iter().find(|x| x.0 == kAudioOutputUnitProperty_ChannelMap).map(|x| {
                assert_eq!(x.1, kAudioUnitScope_Output);
                x.2.as_chunks::<4>().0.iter().map(|b| i32::from_ne_bytes(*b)).collect::<Vec<_>>()
            });
            assert_eq!((f.len(), word(16), word(24)), (40, 4 * word(28), word(16)), "bytes of a packet and of a frame");
            (word(28), map)
        };
        // a pair of two: as it is there is nothing to say, the other way round there is
        assert_eq!(told(2, [1, 2], [0, 0]), (2, None));
        assert_eq!(told(2, [1, 2], [1, 2]), (2, None));
        assert_eq!(told(2, [1, 2], [2, 1]), (2, Some(vec![1, 0])));
        assert_eq!(told(2, [2, 1], [0, 0]), (2, Some(vec![1, 0])), "the pair that the device has for stereo");
        assert_eq!(told(2, [2, 1], [1, 2]), (2, None));
        // more of them
        assert_eq!(told(4, [1, 2], [4, 3]), (2, Some(vec![-1, -1, 1, 0])));
        assert_eq!(told(4, [1, 2], [0, 0]), (2, Some(vec![0, 1, -1, -1])));
        // one: both sides together, and nothing to choose
        assert_eq!(told(1, [1, 2], [2, 1]), (1, None));
    }
    /// A device of one channel gets left and right, as the virtual one does.
    #[test]
    fn one_channel_plays_both_sides() {
        let mut c = Context {
            f: Box::new(|out, _| out.as_chunks_mut::<2>().0.iter_mut().enumerate().for_each(|(i, f)| *f = [i as f32, 1.0])),
            latency_ns: 0,
            two: vec![0.0; SLICE as usize * 2],
        };
        let mut samples = [9f32; 256];
        // SAFETY: plain C structures of numbers.
        let (mut ts, mut flags) = unsafe { (std::mem::zeroed::<AudioTimeStamp>(), std::mem::zeroed::<AudioUnitRenderActionFlags>()) };
        let mut list = AudioBufferList { mNumberBuffers: 1, mBuffers: [AudioBuffer { mNumberChannels: 1, mDataByteSize: 1024, mData: samples.as_mut_ptr().cast() }] };
        // SAFETY: the context, the timestamp and the buffer live for the call, as the system's do.
        let r = unsafe { render(NonNull::from(&mut c).cast(), NonNull::from(&mut flags), NonNull::from(&mut ts), 0, 256, &mut list) };
        assert_eq!(r, 0);
        assert!(samples.iter().enumerate().all(|(i, s)| *s == 0.5 * (i as f32 + 1.0)), "{:?}", &samples[..4]);
    }
    /// What the system asks for is told with the moment at which it is heard: the one of the buffer, and as much later as the device sounds.
    #[test]
    fn a_buffer_is_told_when_it_is_heard() {
        use std::sync::{Arc, Mutex};
        let told: Arc<Mutex<Vec<(usize, u64)>>> = Arc::default();
        let t = told.clone();
        let mut c = Context {
            f: Box::new(move |out, at| {
                out.fill(0.25);
                t.lock().unwrap().push((out.len(), at))
            }),
            latency_ns: 180_000_000,
            two: vec![],
        };
        let mut samples = [0f32; 512];
        // SAFETY: a plain C structure of numbers; every field that is read is set here.
        let (mut ts, mut flags) = unsafe { (std::mem::zeroed::<AudioTimeStamp>(), std::mem::zeroed::<AudioUnitRenderActionFlags>()) };
        ts.mFlags = AudioTimeStampFlags::HostTimeValid;
        ts.mHostTime = 123_456_789_000;
        let mut list = AudioBufferList { mNumberBuffers: 1, mBuffers: [AudioBuffer { mNumberChannels: 2, mDataByteSize: 2048, mData: samples.as_mut_ptr().cast() }] };
        // SAFETY: the context, the timestamp and the buffer live for the call, as the system's do.
        let r = unsafe { render(NonNull::from(&mut c).cast(), NonNull::from(&mut flags), NonNull::from(&mut ts), 0, 256, &mut list) };
        // SAFETY: a conversion of a number.
        let at = unsafe { AudioConvertHostTimeToNanos(123_456_789_000) };
        assert_eq!((r, told.lock().unwrap().clone()), (0, vec![(512, at + 180_000_000)]));
        assert!(samples.iter().all(|s| *s == 0.25));
    }
}
