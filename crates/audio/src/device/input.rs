//! CoreAudio input: devices, permission for the microphone, capture.
use super::{SYSTEM, check, get, get_ids, get_raw, get_string};
use objc2_audio_toolbox::*;
use objc2_core_audio::*;
use objc2_core_audio_types::*;
use objc2_core_foundation::CFString;
use pn_base::{Result, bail, ensure};
use std::ffi::c_void;
use std::mem::size_of;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::{NonNull, null_mut};

const INPUT: u32 = kAudioObjectPropertyScopeInput;
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct InputInfo {
    pub uid: String,
    pub name: String,
    pub channels: u32,
    pub rate: f64,
    pub is_default: bool,
    /// Seconds between the sound at the microphone and the time stamps of the device.
    pub latency: f64,
}
fn channels(dev: AudioObjectID) -> u32 {
    let Some((b, n)) = get_raw(dev, kAudioDevicePropertyStreamConfiguration, INPUT) else { return 0 };
    let count = b.first().map_or(0, |w| *w as u32 as usize);
    (0..count).filter_map(|i| b.get(1 + 2 * i).filter(|_| 8 + 16 * i < n)).map(|w| *w as u32).sum()
}
fn default_input() -> Option<AudioObjectID> {
    get::<u32>(SYSTEM, kAudioHardwarePropertyDefaultInputDevice, kAudioObjectPropertyScopeGlobal).filter(|d| *d != 0)
}
fn info(dev: AudioObjectID, default: Option<AudioObjectID>) -> Option<InputInfo> {
    let n = channels(dev);
    if n == 0 || get::<u32>(dev, kAudioDevicePropertyIsHidden, kAudioObjectPropertyScopeGlobal) == Some(1) {
        return None;
    }
    let rate = get::<f64>(dev, kAudioDevicePropertyNominalSampleRate, kAudioObjectPropertyScopeGlobal).unwrap_or(48000.0);
    let stream = get_ids(dev, kAudioDevicePropertyStreams, INPUT).first().and_then(|s| get::<u32>(*s, kAudioStreamPropertyLatency, kAudioObjectPropertyScopeGlobal)).unwrap_or(0);
    let frames = get::<u32>(dev, kAudioDevicePropertyLatency, INPUT).unwrap_or(0) + stream;
    Some(InputInfo {
        uid: get_string(dev, kAudioDevicePropertyDeviceUID)?,
        name: get_string(dev, kAudioObjectPropertyName).unwrap_or_default(),
        channels: n,
        rate,
        is_default: default == Some(dev),
        latency: frames as f64 / rate.max(1.0),
    })
}
/// Input devices, default first. Nothing is opened, no permission is needed. (Tests see none: `person::devices`.)
pub fn inputs() -> Vec<InputInfo> {
    if !pn_base::person::devices() {
        return vec![];
    }
    let def = default_input();
    let mut v: Vec<InputInfo> = get_ids(SYSTEM, kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal).into_iter().filter_map(|d| info(d, def)).collect();
    v.sort_by_key(|d| !d.is_default);
    v
}
/// The default output (or the one with this identifier) plays into the room: what is heard there comes back into a microphone.
pub fn plays_into_the_room(uid: &str) -> bool {
    let devices = get_ids(SYSTEM, kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal);
    let dev = if uid.is_empty() { super::default_device() } else { devices.into_iter().find(|d| get_string(*d, kAudioDevicePropertyDeviceUID).as_deref() == Some(uid)) };
    let Some(dev) = dev else { return false };
    let kind = get::<u32>(dev, kAudioDevicePropertyTransportType, kAudioObjectPropertyScopeGlobal).unwrap_or(0);
    let source = get::<u32>(dev, kAudioDevicePropertyDataSource, kAudioObjectPropertyScopeOutput);
    const SPEAKER: u32 = u32::from_be_bytes(*b"ispk");
    if kind == kAudioDeviceTransportTypeBuiltIn {
        return source.is_none_or(|s| s == SPEAKER);
    }
    [kAudioDeviceTransportTypeHDMI, kAudioDeviceTransportTypeDisplayPort, kAudioDeviceTransportTypeAirPlay].contains(&kind)
}

// ------------------------------------------------------------------ permission
#[derive(Copy, Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    Granted,
    /// Refused by the person, or by a rule of this Mac.
    Denied,
    /// Nobody has been asked yet.
    Undetermined,
    /// This program does not say why it wants the microphone (it is not the application): macOS would end it.
    NotTheApp,
}
#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {}
fn capture_class() -> Option<&'static objc2::runtime::AnyClass> {
    objc2::runtime::AnyClass::get(c"AVCaptureDevice")
}
/// Says what the system would do; asks nobody. What Cargo starts has no microphone of the person at this Mac, whoever started it was given one (`person::devices`):
/// nothing is opened (`Input::open`) and nobody is asked.
pub fn permission() -> Permission {
    let Some(class) = capture_class().filter(|_| pn_base::person::devices()) else { return Permission::NotTheApp };
    let media = CFString::from_static_str("soun");
    let media: &objc2::runtime::AnyObject = media.as_ref();
    // SAFETY: a class method with an NSString (toll-free bridged) that returns an NSInteger.
    let s: isize = unsafe { objc2::msg_send![class, authorizationStatusForMediaType: media] };
    match s {
        3 => Permission::Granted,
        1 | 2 => Permission::Denied,
        _ if !describes_itself() => Permission::NotTheApp,
        _ => Permission::Undetermined,
    }
}
fn describes_itself() -> bool {
    use objc2_core_foundation::CFBundle;
    let key = CFString::from_static_str("NSMicrophoneUsageDescription");
    CFBundle::main_bundle().is_some_and(|b| b.value_for_info_dictionary_key(Some(&key)).is_some())
}
/// Asks the person (a dialogue of macOS); the answer comes on any thread. Does nothing but answer when there is nothing to ask.
pub fn request_permission(done: impl Fn(Permission) + Send + Sync + 'static) {
    let now = permission();
    let Some(class) = capture_class().filter(|_| now == Permission::Undetermined) else { return done(now) };
    let media = CFString::from_static_str("soun");
    let media: &objc2::runtime::AnyObject = media.as_ref();
    let block = block2::RcBlock::new(move |ok: objc2::runtime::Bool| done(if ok.as_bool() { Permission::Granted } else { Permission::Denied }));
    // SAFETY: a class method with an NSString and a block that takes a BOOL; the block is copied by the callee.
    let () = unsafe { objc2::msg_send![class, requestAccessForMediaType: media, completionHandler: &*block] };
}

// ------------------------------------------------------------------ capture
/// Gets interleaved frames and the host time (ns) at which the first of them was at the microphone.
pub type InCallback = Box<dyn FnMut(&[f32], u64) + Send>;
struct Context {
    f: InCallback,
    unit: AudioUnit,
    channels: usize,
    buf: Vec<f32>,
    latency_ns: u64,
}
/// A running input. Stops and frees itself when dropped.
pub struct Input {
    unit: AudioUnit,
    ctx: *mut Context,
    pub info: InputInfo,
    pub channels: u32,
}
// SAFETY: controlled from one thread at a time; the context is only touched by the callback while the unit runs.
unsafe impl Send for Input {}

unsafe extern "C-unwind" fn captured(
    ctx: NonNull<c_void>,
    flags: NonNull<AudioUnitRenderActionFlags>,
    ts: NonNull<AudioTimeStamp>,
    _: u32,
    frames: u32,
    _: *mut AudioBufferList,
) -> i32 {
    // SAFETY: CoreAudio passes the registered context and a valid time stamp; the buffer list describes memory of the context.
    unsafe {
        let c = ctx.cast::<Context>().as_mut();
        let n = frames as usize * c.channels;
        if n > c.buf.len() {
            return -1;
        }
        let mut list = AudioBufferList {
            mNumberBuffers: 1,
            mBuffers: [AudioBuffer { mNumberChannels: c.channels as u32, mDataByteSize: (n * 4) as u32, mData: c.buf.as_mut_ptr().cast() }],
        };
        let r = AudioUnitRender(c.unit, flags.as_ptr(), ts, 1, frames, NonNull::from(&mut list));
        if r != 0 {
            return r;
        }
        let t = ts.as_ref();
        let host = if t.mFlags.contains(AudioTimeStampFlags::HostTimeValid) { AudioConvertHostTimeToNanos(t.mHostTime) } else { super::host_time_ns() };
        let at = host.saturating_sub(c.latency_ns);
        let _ = catch_unwind(AssertUnwindSafe(|| (c.f)(&c.buf[..n], at)));
    }
    0
}
/// Frames per callback that are always enough.
const SLICE: usize = 8192;
impl Input {
    /// Opens a device (None = the default one) at its own rate. Fails without permission instead of delivering silence.
    pub fn open(uid: Option<&str>, f: InCallback) -> Result<Input> {
        match permission() {
            Permission::Granted => {}
            Permission::Denied => bail!("Pounce may not use the microphone: allow it in System Settings › Privacy & Security › Microphone"),
            Permission::Undetermined => bail!("nobody has allowed the microphone yet; ask with audio_record(op=allow)"),
            Permission::NotTheApp => bail!("only the application can record: this program has no description of why it needs the microphone"),
        }
        let def = default_input();
        let dev = match uid {
            Some(u) => get_ids(SYSTEM, kAudioHardwarePropertyDevices, kAudioObjectPropertyScopeGlobal).into_iter().find(|d| get_string(*d, kAudioDevicePropertyDeviceUID).as_deref() == Some(u)),
            None => def,
        };
        let Some(dev) = dev else { bail!("the audio input {} is not available", uid.unwrap_or("(default)")) };
        let Some(info) = info(dev, def) else { bail!("the audio device has no inputs") };
        let ch = info.channels.clamp(1, 8);
        let mut desc = AudioComponentDescription {
            componentType: kAudioUnitType_Output,
            componentSubType: kAudioUnitSubType_HALOutput,
            componentManufacturer: kAudioUnitManufacturer_Apple,
            componentFlags: 0,
            componentFlagsMask: 0,
        };
        // SAFETY: standard AUHAL input setup; every pointer refers to a live local or the boxed context, sizes match the property types.
        unsafe {
            let comp = AudioComponentFindNext(null_mut(), NonNull::from(&mut desc));
            ensure!(!comp.is_null(), "no HAL unit");
            let mut unit: AudioUnit = null_mut();
            check(AudioComponentInstanceNew(comp, NonNull::from(&mut unit)), "opening the input unit")?;
            let latency_ns = (info.latency * 1e9) as u64;
            let ctx = Box::into_raw(Box::new(Context { f, unit, channels: ch as usize, buf: vec![0.0; SLICE * ch as usize], latency_ns }));
            let me = Input { unit, ctx, info, channels: ch };
            let set = |id: u32, scope: u32, element: u32, p: *const c_void, n: usize, what: &str| check(AudioUnitSetProperty(unit, id, scope, element, p, n as u32), what);
            let (yes, no) = (1u32, 0u32);
            set(kAudioOutputUnitProperty_EnableIO, kAudioUnitScope_Input, 1, (&raw const yes).cast(), 4, "enabling the input")?;
            set(kAudioOutputUnitProperty_EnableIO, kAudioUnitScope_Output, 0, (&raw const no).cast(), 4, "disabling the output")?;
            set(kAudioOutputUnitProperty_CurrentDevice, kAudioUnitScope_Global, 0, (&raw const dev).cast(), 4, "selecting the device")?;
            let fmt = AudioStreamBasicDescription {
                mSampleRate: me.info.rate,
                mFormatID: kAudioFormatLinearPCM,
                mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
                mBytesPerPacket: 4 * ch,
                mFramesPerPacket: 1,
                mBytesPerFrame: 4 * ch,
                mChannelsPerFrame: ch,
                mBitsPerChannel: 32,
                mReserved: 0,
            };
            set(kAudioUnitProperty_StreamFormat, kAudioUnitScope_Output, 1, (&raw const fmt).cast(), size_of::<AudioStreamBasicDescription>(), "setting the format")?;
            let max = SLICE as u32;
            set(kAudioUnitProperty_MaximumFramesPerSlice, kAudioUnitScope_Global, 0, (&raw const max).cast(), 4, "setting the slice size")?;
            let cb = AURenderCallbackStruct { inputProc: Some(captured), inputProcRefCon: ctx.cast() };
            set(kAudioOutputUnitProperty_SetInputCallback, kAudioUnitScope_Global, 0, (&raw const cb).cast(), size_of::<AURenderCallbackStruct>(), "installing the callback")?;
            check(AudioUnitInitialize(unit), "initializing")?;
            check(AudioOutputUnitStart(unit), "starting")?;
            Ok(me)
        }
    }
    pub fn alive(&self) -> bool {
        inputs().iter().any(|i| i.uid == self.info.uid)
    }
}
impl Drop for Input {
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
    fn devices_and_permission_are_read_without_asking() {
        for d in inputs() {
            assert!(!d.uid.is_empty() && d.channels > 0 && d.rate > 0.0 && d.latency >= 0.0, "{d:?}");
        }
        // a test binary is not the application: it is never allowed to ask
        assert!(matches!(permission(), Permission::NotTheApp | Permission::Granted | Permission::Denied), "{:?}", permission());
        let _ = plays_into_the_room("");
    }
    /// A test is given no microphone of the person at this Mac, whatever whoever started it was allowed (`Input::open` and `request_permission` ask `permission`
    /// first: they are not called here, not even to see them refuse).
    #[test]
    fn a_test_has_no_microphone() {
        assert!(!pn_base::person::devices() && inputs().is_empty() && permission() == Permission::NotTheApp);
    }
}
