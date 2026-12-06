//! Audio Units (effects of versions 2 and 3): finding, opening, parameters, state, rendering. Used by the helper process (`crate::au::host`);
//! the application itself only looks at the list of components, which opens nothing.
use objc2_audio_toolbox::*;
use objc2_core_audio_types::*;
use objc2_core_foundation::*;
use pn_base::{Context, Result, bail, ensure};
use std::ffi::{CStr, c_void};
use std::mem::size_of;
use std::ptr::{NonNull, null, null_mut};
use std::sync::atomic::AtomicBool;

unsafe extern "C" {
    safe fn _exit(code: i32) -> !;
}
/// Ends this process at once: no plug-in is asked to clean up.
pub(crate) fn leave() -> ! {
    _exit(0)
}
/// Standard input as a file of its own, which no process that a plug-in starts inherits: the other side hears at once when the helper ends.
pub(crate) fn take_stdin() -> Result<std::os::fd::OwnedFd> {
    use std::os::fd::{AsFd, AsRawFd};
    // (the copy closes when another program is started)
    let own = std::io::stdin().as_fd().try_clone_to_owned()?;
    let none = std::fs::File::open("/dev/null")?;
    // SAFETY: two open descriptors; the first is duplicated onto the second, which stays open.
    let r = unsafe { libc::dup2(none.as_raw_fd(), 0) };
    ensure!(r == 0, "standard input cannot be taken");
    Ok(own)
}
/// Standard output as a file of its own; what is printed goes nowhere from now on.
pub(crate) fn take_stdout() -> Result<std::os::fd::OwnedFd> {
    use std::os::fd::{AsFd, AsRawFd};
    let own = std::io::stdout().as_fd().try_clone_to_owned()?;
    let none = std::fs::OpenOptions::new().write(true).open("/dev/null")?;
    // SAFETY: two open descriptors; the first is duplicated onto the second, which stays open.
    let r = unsafe { libc::dup2(none.as_raw_fd(), 1) };
    ensure!(r == 1, "standard output cannot be taken");
    Ok(own)
}
/// The unit for another thread than the one that renders: its values and its state, its view. It lives as long as the `Unit`, which lives as long as the helper.
#[derive(Copy, Clone)]
pub struct UnitSeat(AudioUnit);
// SAFETY: parameters and properties may be asked for on any thread while another one renders.
unsafe impl Send for UnitSeat {}
impl UnitSeat {
    pub(super) fn unit(&self) -> AudioUnit {
        self.0
    }
    pub fn set(&self, id: u32, v: f32) {
        // SAFETY: an initialised unit; unknown ids are refused by it.
        unsafe { AudioUnitSetParameter(self.0, id, kAudioUnitScope_Global, 0, v, 0) };
    }
    /// Values of the parameters that can be set.
    pub fn values(&self) -> Vec<(u32, f32)> {
        self.params().iter().filter(|p| p.writable).map(|p| (p.id, p.value)).collect()
    }
    pub fn name(&self) -> String {
        // SAFETY: an open unit; `describe` only asks for what the system has of its component.
        let c = unsafe { AudioComponentInstanceGetComponent(self.0) };
        if c.is_null() { String::new() } else { describe(c).map(|d| d.0.name).unwrap_or_default() }
    }
    pub fn get(&self, id: u32) -> f32 {
        let mut v = 0.0f32;
        // SAFETY: `v` is a live local.
        unsafe { AudioUnitGetParameter(self.0, id, kAudioUnitScope_Global, 0, NonNull::from(&mut v)) };
        v
    }
    pub fn params(&self) -> Vec<UnitParam> {
        let mut n = 0u32;
        // SAFETY: size query with live locals, then a read into a buffer of that size.
        let ids = unsafe {
            if AudioUnitGetPropertyInfo(self.0, kAudioUnitProperty_ParameterList, kAudioUnitScope_Global, 0, &mut n, null_mut()) != 0 {
                return vec![];
            }
            let mut v = vec![0u32; n as usize / 4];
            if v.is_empty() || AudioUnitGetProperty(self.0, kAudioUnitProperty_ParameterList, kAudioUnitScope_Global, 0, NonNull::new_unchecked(v.as_mut_ptr()).cast(), NonNull::from(&mut n)) != 0 {
                return vec![];
            }
            v.truncate(n as usize / 4);
            v
        };
        ids.into_iter().filter_map(|id| self.param(id)).collect()
    }
    fn param(&self, id: u32) -> Option<UnitParam> {
        // SAFETY: a plain structure the unit fills in; strings with the release flag belong to us, the others are borrowed.
        unsafe {
            let mut i: AudioUnitParameterInfo = std::mem::zeroed();
            let mut n = size_of::<AudioUnitParameterInfo>() as u32;
            if AudioUnitGetProperty(self.0, kAudioUnitProperty_ParameterInfo, kAudioUnitScope_Global, id, NonNull::from(&mut i).cast(), NonNull::from(&mut n)) != 0 {
                return None;
            }
            let own = i.flags.contains(AudioUnitParameterOptions::Flag_CFNameRelease);
            let text = |p: *const CFString| -> Option<String> {
                let p = NonNull::new(p.cast_mut())?;
                let s = if own { CFRetained::from_raw(p) } else { CFRetained::retain(p) };
                Some(s.to_string())
            };
            let name = if i.flags.contains(AudioUnitParameterOptions::Flag_HasCFNameString) { text(i.cfNameString) } else { None };
            let name = name.unwrap_or_else(|| CStr::from_ptr(i.name.as_ptr()).to_string_lossy().into_owned());
            let unit = match i.unit {
                AudioUnitParameterUnit::Decibels => "dB",
                AudioUnitParameterUnit::Hertz => "Hz",
                AudioUnitParameterUnit::Percent | AudioUnitParameterUnit::EqualPowerCrossfade => "%",
                AudioUnitParameterUnit::Milliseconds => "ms",
                AudioUnitParameterUnit::Seconds => "s",
                AudioUnitParameterUnit::Cents | AudioUnitParameterUnit::AbsoluteCents => "¢",
                AudioUnitParameterUnit::RelativeSemiTones => "st",
                AudioUnitParameterUnit::Degrees => "°",
                AudioUnitParameterUnit::Ratio => ":1",
                AudioUnitParameterUnit::BPM => "BPM",
                _ => "",
            };
            let indexed = i.unit == AudioUnitParameterUnit::Indexed;
            Some(UnitParam {
                id,
                name,
                unit: unit.into(),
                min: i.minValue,
                max: i.maxValue,
                def: i.defaultValue,
                value: self.get(id),
                choices: if indexed { self.choices(id) } else { vec![] },
                toggle: i.unit == AudioUnitParameterUnit::Boolean,
                writable: i.flags.contains(AudioUnitParameterOptions::Flag_IsWritable) && i.minValue.is_finite() && i.maxValue.is_finite() && i.maxValue > i.minValue,
            })
        }
    }
    fn choices(&self, id: u32) -> Vec<String> {
        // SAFETY: the unit returns a retained array of strings.
        unsafe {
            let (mut a, mut n): (*const CFArray, u32) = (null(), size_of::<*const CFArray>() as u32);
            let r = AudioUnitGetProperty(self.0, kAudioUnitProperty_ParameterValueStrings, kAudioUnitScope_Global, id, NonNull::from(&mut a).cast(), NonNull::from(&mut n));
            let Some(a) = NonNull::new(a.cast_mut()).filter(|_| r == 0) else { return vec![] };
            let a: CFRetained<CFArray> = CFRetained::from_raw(a);
            (0..a.count())
                .map(|i| {
                    let v = a.value_at_index(i).cast::<CFString>();
                    v.as_ref().map(|s| s.to_string()).unwrap_or_default()
                })
                .collect()
        }
    }
    /// Everything the unit remembers, as a binary property list.
    pub fn state(&self) -> Result<Vec<u8>> {
        // SAFETY: the unit returns a retained property list.
        unsafe {
            let (mut p, mut n): (*const CFPropertyList, u32) = (null(), size_of::<*const c_void>() as u32);
            ok(AudioUnitGetProperty(self.0, kAudioUnitProperty_ClassInfo, kAudioUnitScope_Global, 0, NonNull::from(&mut p).cast(), NonNull::from(&mut n)), "reading the state")?;
            let p = CFRetained::from_raw(NonNull::new(p.cast_mut()).context("the Audio Unit has no state")?);
            let d = CFPropertyListCreateData(None, Some(&p), CFPropertyListFormat::BinaryFormat_v1_0, 0, null_mut()).context("the state cannot be written")?;
            Ok(d.to_vec())
        }
    }
}
/// Four characters of a code, or nothing that can be printed as a file name.
fn code(v: u32) -> String {
    v.to_be_bytes().iter().map(|b| if b.is_ascii_graphic() && *b != b':' { *b as char } else { '_' }).collect()
}
fn parse_code(s: &str) -> Option<u32> {
    let b: [u8; 4] = s.as_bytes().try_into().ok()?;
    Some(u32::from_be_bytes(b.map(|c| if c == b'_' { b' ' } else { c })))
}
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Component {
    /// "type:subtype:maker", e.g. "aufx:lpas:appl".
    pub id: String,
    pub name: String,
    pub maker: String,
    pub version: u32,
    pub v3: bool,
    pub sandbox_safe: bool,
}
impl Component {
    /// Part of the system.
    pub fn apple(&self) -> bool {
        self.id.ends_with(":appl")
    }
}
fn describe(c: AudioComponent) -> Option<(Component, AudioComponentDescription)> {
    let mut d = AudioComponentDescription { componentType: 0, componentSubType: 0, componentManufacturer: 0, componentFlags: 0, componentFlagsMask: 0 };
    let (mut version, mut name): (u32, *const CFString) = (0, null());
    // SAFETY: `c` comes from AudioComponentFindNext; all pointers are live locals. The name is a retained CFString.
    let full = unsafe {
        if AudioComponentGetDescription(c, NonNull::from(&mut d)) != 0 {
            return None;
        }
        AudioComponentGetVersion(c, NonNull::from(&mut version));
        AudioComponentCopyName(c, NonNull::from(&mut name));
        NonNull::new(name.cast_mut()).map(|n| CFRetained::from_raw(n).to_string()).unwrap_or_default()
    };
    let (maker, name) = full.split_once(':').map_or((String::new(), full.clone()), |(m, n)| (m.trim().into(), n.trim().into()));
    let flags = AudioComponentFlags(d.componentFlags);
    Some((
        Component {
            id: format!("{}:{}:{}", code(d.componentType), code(d.componentSubType), code(d.componentManufacturer)),
            name,
            maker,
            version,
            v3: flags.contains(AudioComponentFlags::IsV3AudioUnit),
            sandbox_safe: flags.contains(AudioComponentFlags::SandboxSafe),
        },
        d,
    ))
}
fn each(kind: u32, mut f: impl FnMut(AudioComponent)) {
    let mut d = AudioComponentDescription { componentType: kind, componentSubType: 0, componentManufacturer: 0, componentFlags: 0, componentFlagsMask: 0 };
    let mut at: AudioComponent = null_mut();
    loop {
        // SAFETY: the system's own list; `at` is null or the component before.
        at = unsafe { AudioComponentFindNext(at, NonNull::from(&mut d)) };
        if at.is_null() {
            return;
        }
        f(at);
    }
}
thread_local! { static LISTED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
/// How often this thread asked the system for its units (some milliseconds each time).
pub fn listed() -> usize {
    LISTED.get()
}
/// Effects that are installed, by name. Nothing is opened.
pub fn components() -> Vec<Component> {
    LISTED.set(LISTED.get() + 1);
    let mut out: Vec<Component> = vec![];
    for kind in [kAudioUnitType_Effect, kAudioUnitType_MusicEffect] {
        each(kind, |c| out.extend(describe(c).map(|x| x.0)));
    }
    out.sort_by_key(|c| (c.maker.to_lowercase(), c.name.to_lowercase(), c.id.clone()));
    out.dedup_by(|a, b| a.id == b.id);
    out
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct UnitParam {
    pub id: u32,
    pub name: String,
    pub unit: String,
    pub min: f32,
    pub max: f32,
    pub def: f32,
    pub value: f32,
    /// Names of the values min, min + 1, ...
    pub choices: Vec<String>,
    pub toggle: bool,
    pub writable: bool,
}
/// An open, initialised stereo effect.
pub struct Unit {
    unit: AudioUnit,
    /// Where the input callback reads: pointers of the running `process`, owned here so that the address stays.
    feed: Box<Feed>,
    max: usize,
    time: f64,
    out: [Vec<f32>; 2],
    /// It has a second input; that input is told where its sound is.
    second: bool,
    listens: bool,
}
struct Feed {
    ch: [*const f32; 2],
    /// What the second input hears; null: nothing.
    key: [*const f32; 2],
    n: usize,
    /// It said that its latency is another one now.
    moves: AtomicBool,
}
/// The unit has another latency.
unsafe extern "C-unwind" fn later(data: NonNull<c_void>, _: AudioUnit, _: u32, _: u32, _: u32) {
    // SAFETY: `data` is the Feed of that unit, which outlives it.
    unsafe { data.cast::<Feed>().as_ref() }.moves.store(true, std::sync::atomic::Ordering::Release)
}
// SAFETY: the unit is used by one thread at a time; the pointers in `feed` are only valid (and only read) during `process`.
unsafe impl Send for Unit {}

unsafe extern "C-unwind" fn input(
    data: NonNull<c_void>,
    _: NonNull<AudioUnitRenderActionFlags>,
    _: NonNull<AudioTimeStamp>,
    bus: u32,
    frames: u32,
    list: *mut AudioBufferList,
) -> i32 {
    // SAFETY: `data` is the Feed of the unit that renders; the buffers hold `frames` floats each (non-interleaved format).
    unsafe {
        let f = data.cast::<Feed>().as_ref();
        let Some(list) = list.as_mut() else { return 0 };
        let n = frames as usize;
        let bufs = std::slice::from_raw_parts_mut(list.mBuffers.as_mut_ptr(), list.mNumberBuffers as usize);
        for (k, b) in bufs.iter_mut().enumerate() {
            let src = if bus == 0 { f.ch[k.min(1)] } else { f.key[k.min(1)] };
            if bus > 0 && src.is_null() {
                // (nothing there; a buffer that it did not bring stays empty)
                if !b.mData.is_null() {
                    std::ptr::write_bytes(b.mData.cast::<u8>(), 0, b.mDataByteSize as usize);
                }
                continue;
            }
            if src.is_null() || n > f.n {
                return -1;
            }
            if b.mData.is_null() {
                b.mData = src.cast_mut().cast();
                b.mDataByteSize = (n * 4) as u32;
            } else {
                std::ptr::copy_nonoverlapping(src, b.mData.cast::<f32>(), n.min(b.mDataByteSize as usize / 4));
            }
        }
    }
    0
}
fn ok(r: i32, what: &str) -> Result<()> {
    ensure!(r == 0, "{what} failed ({r})");
    Ok(())
}
/// Opens a component by id; waits for components that open in the background.
fn instance(id: &str) -> Result<AudioUnit> {
    let part: Vec<&str> = id.split(':').collect();
    let [kind, sub, maker] = part[..] else { bail!("'{id}' is no Audio Unit") };
    let kind = parse_code(kind).with_context(|| format!("'{id}' is no Audio Unit"))?;
    let mut found: Option<(AudioComponent, AudioComponentDescription)> = None;
    each(kind, |c| {
        if found.is_none() && let Some((x, d)) = describe(c)
            && x.id == id
        {
            found = Some((c, d));
        }
    });
    let _ = (sub, maker);
    let (c, d) = found.with_context(|| format!("the Audio Unit {id} is not installed"))?;
    if !AudioComponentFlags(d.componentFlags).contains(AudioComponentFlags::RequiresAsyncInstantiation) {
        let mut u: AudioUnit = null_mut();
        // SAFETY: `c` is a component of the system's list, `u` a live local.
        ok(unsafe { AudioComponentInstanceNew(c, NonNull::from(&mut u)) }, "opening the Audio Unit")?;
        ensure!(!u.is_null(), "the Audio Unit did not open");
        return Ok(u);
    }
    struct Ptr(AudioUnit);
    // SAFETY: the instance is handed over once and used by the thread that asked for it.
    unsafe impl Send for Ptr {}
    let (tx, rx) = std::sync::mpsc::channel();
    let done = block2::RcBlock::new(move |u: AudioComponentInstance, r: i32| {
        let _ = tx.send((Ptr(u), r));
    });
    // SAFETY: the block is copied by the callee and called once, on any thread.
    unsafe { AudioComponentInstantiate(c, AudioComponentInstantiationOptions::LoadOutOfProcess, &done) };
    let (u, r) = rx.recv_timeout(std::time::Duration::from_secs(20)).context("the Audio Unit did not open within 20 s")?;
    ok(r, "opening the Audio Unit")?;
    ensure!(!u.0.is_null(), "the Audio Unit did not open");
    Ok(u.0)
}
impl Unit {
    pub fn seat(&self) -> UnitSeat {
        UnitSeat(self.unit)
    }
    pub fn open(id: &str, rate: f64, max: usize) -> Result<Unit> {
        let unit = instance(id)?;
        let feed = Box::new(Feed { ch: [null(); 2], key: [null(); 2], n: 0, moves: AtomicBool::new(false) });
        let out = std::array::from_fn(|_| vec![0.0; max + crate::au::wire::MARGIN]);
        let mut u = Unit { unit, feed, max, time: 0.0, out, second: false, listens: false };
        let fmt = AudioStreamBasicDescription {
            mSampleRate: rate,
            mFormatID: kAudioFormatLinearPCM,
            mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked | kAudioFormatFlagIsNonInterleaved,
            mBytesPerPacket: 4,
            mFramesPerPacket: 1,
            mBytesPerFrame: 4,
            mChannelsPerFrame: 2,
            mBitsPerChannel: 32,
            mReserved: 0,
        };
        let size = size_of::<AudioStreamBasicDescription>();
        for scope in [kAudioUnitScope_Input, kAudioUnitScope_Output] {
            u.put(kAudioUnitProperty_StreamFormat, scope, (&raw const fmt).cast(), size).context("the Audio Unit has no stereo at this sample rate")?;
        }
        // a side chain in stereo too; one that will not have it goes without
        let inputs = u.in_scope::<u32>(kAudioUnitProperty_ElementCount, kAudioUnitScope_Input).unwrap_or(1);
        u.second = inputs > 1 && u.put_at(kAudioUnitProperty_StreamFormat, kAudioUnitScope_Input, 1, (&raw const fmt).cast(), size).is_ok();
        let n = max as u32;
        u.put(kAudioUnitProperty_MaximumFramesPerSlice, kAudioUnitScope_Global, (&raw const n).cast(), 4)?;
        let data: *mut Feed = &mut *u.feed;
        let cb = AURenderCallbackStruct { inputProc: Some(input), inputProcRefCon: data.cast() };
        u.put(kAudioUnitProperty_SetRenderCallback, kAudioUnitScope_Input, (&raw const cb).cast(), size_of::<AURenderCallbackStruct>())?;
        // SAFETY: an open unit; the listener's data is the Feed, which is dropped after the unit.
        unsafe {
            AudioUnitAddPropertyListener(u.unit, kAudioUnitProperty_Latency, Some(later), data.cast());
            ok(AudioUnitInitialize(u.unit), "initialising the Audio Unit")?
        };
        Ok(u)
    }
    /// It has an input for the sound of another track.
    pub fn keyed(&self) -> bool {
        self.second
    }
    /// It said since it was asked last that its latency is another one now.
    pub fn moves(&self) -> bool {
        self.feed.moves.load(std::sync::atomic::Ordering::Acquire)
    }
    fn put(&self, id: u32, scope: u32, p: *const c_void, n: usize) -> Result<()> {
        self.put_at(id, scope, 0, p, n)
    }
    fn put_at(&self, id: u32, scope: u32, element: u32, p: *const c_void, n: usize) -> Result<()> {
        // SAFETY: callers pass a value of the property's type with its size.
        ok(unsafe { AudioUnitSetProperty(self.unit, id, scope, element, p, n as u32) }, &format!("setting property {id}"))
    }
    fn number<T: Copy + Default>(&self, id: u32) -> Option<T> {
        self.in_scope(id, kAudioUnitScope_Global)
    }
    fn in_scope<T: Copy + Default>(&self, id: u32, scope: u32) -> Option<T> {
        let (mut v, mut n) = (T::default(), size_of::<T>() as u32);
        // SAFETY: room for `n` bytes of a plain value.
        let r = unsafe { AudioUnitGetProperty(self.unit, id, scope, 0, NonNull::from(&mut v).cast(), NonNull::from(&mut n)) };
        (r == 0 && n as usize == size_of::<T>()).then_some(v)
    }
    /// Seconds by which its output is late.
    pub fn latency(&self) -> f64 {
        self.feed.moves.store(false, std::sync::atomic::Ordering::Release);
        self.number::<f64>(kAudioUnitProperty_Latency).filter(|v| v.is_finite()).unwrap_or(0.0).clamp(0.0, 20.0)
    }
    /// Seconds it goes on sounding.
    pub fn tail(&self) -> f64 {
        self.number::<f64>(kAudioUnitProperty_TailTime).filter(|v| v.is_finite()).unwrap_or(0.0).clamp(0.0, 60.0)
    }
    pub fn reset(&mut self) {
        // SAFETY: an initialised unit.
        unsafe { AudioUnitReset(self.unit, kAudioUnitScope_Global, 0) };
        self.time = 0.0;
    }
    pub fn set(&mut self, id: u32, v: f32) {
        self.seat().set(id, v)
    }
    pub fn params(&self) -> Vec<UnitParam> {
        self.seat().params()
    }
    pub fn state(&self) -> Result<Vec<u8>> {
        self.seat().state()
    }
    pub fn set_state(&mut self, bytes: &[u8]) -> Result<()> {
        // SAFETY: the data lives through the call, the list is retained by the unit.
        unsafe {
            let d = CFData::from_bytes(bytes);
            let p = CFPropertyListCreateWithData(None, Some(&d), 0, null_mut(), null_mut()).context("the stored state is damaged")?;
            let raw: *const CFPropertyList = &*p;
            self.put(kAudioUnitProperty_ClassInfo, kAudioUnitScope_Global, (&raw const raw).cast(), size_of::<*const c_void>()).context("the Audio Unit refused its stored state")
        }
    }
    pub fn presets(&self) -> Vec<(i32, String)> {
        // SAFETY: the unit returns a retained array of AUPreset structures.
        unsafe {
            let (mut a, mut n): (*const CFArray, u32) = (null(), size_of::<*const CFArray>() as u32);
            let r = AudioUnitGetProperty(self.unit, kAudioUnitProperty_FactoryPresets, kAudioUnitScope_Global, 0, NonNull::from(&mut a).cast(), NonNull::from(&mut n));
            let Some(a) = NonNull::new(a.cast_mut()).filter(|_| r == 0) else { return vec![] };
            let a: CFRetained<CFArray> = CFRetained::from_raw(a);
            (0..a.count())
                .filter_map(|i| {
                    let p = a.value_at_index(i).cast::<AUPreset>().as_ref()?;
                    Some((p.presetNumber, NonNull::new(p.presetName.cast_mut()).map(|s| s.as_ref().to_string()).unwrap_or_default()))
                })
                .collect()
        }
    }
    pub fn set_preset(&mut self, number: i32) -> Result<()> {
        let name = CFString::from_static_str("");
        let p = AUPreset { presetNumber: number, presetName: &*name };
        self.put(kAudioUnitProperty_PresentPreset, kAudioUnitScope_Global, (&raw const p).cast(), size_of::<AUPreset>())
    }
    /// Replaces one stereo block (at most `max` frames).
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) -> Result<()> {
        self.process_keyed(l, r, None)
    }
    /// With what its second input hears.
    pub fn process_keyed(&mut self, l: &mut [f32], r: &mut [f32], key: crate::au::wire::Key) -> Result<()> {
        let n = l.len();
        ensure!(n == r.len() && n <= self.max && n > 0 && key.is_none_or(|k| k.iter().all(|k| k.len() == n)), "bad block size {n}");
        if key.is_some() && self.second && !self.listens {
            // (one that nobody is to be heard in is not connected: the unit hears itself then)
            let data: *mut Feed = &mut *self.feed;
            let cb = AURenderCallbackStruct { inputProc: Some(input), inputProcRefCon: data.cast() };
            self.put_at(kAudioUnitProperty_SetRenderCallback, kAudioUnitScope_Input, 1, (&raw const cb).cast(), size_of::<AURenderCallbackStruct>())?;
            self.listens = true;
        }
        self.feed.key = key.map_or([null(); 2], |k| k.map(|k| k.as_ptr()));
        self.feed.ch = [l.as_ptr(), r.as_ptr()];
        self.feed.n = n;
        #[repr(C)]
        struct Two {
            n: u32,
            b: [AudioBuffer; 2],
        }
        let [a, b] = &mut self.out;
        let buf = |v: &mut Vec<f32>| AudioBuffer { mNumberChannels: 1, mDataByteSize: (n * 4) as u32, mData: v.as_mut_ptr().cast() };
        let mut list = Two { n: 2, b: [buf(a), buf(b)] };
        // SAFETY: plain structures; the list has the layout of an AudioBufferList with two buffers of `n` floats.
        let res = unsafe {
            let mut ts: AudioTimeStamp = std::mem::zeroed();
            ts.mSampleTime = self.time;
            ts.mFlags = AudioTimeStampFlags::SampleTimeValid;
            let mut flags = AudioUnitRenderActionFlags(0);
            AudioUnitRender(self.unit, &mut flags, NonNull::from(&mut ts), 0, n as u32, NonNull::from(&mut list).cast())
        };
        self.feed.ch = [null(); 2];
        self.feed.key = [null(); 2];
        self.time += n as f64;
        ok(res, "rendering")?;
        // SAFETY: the unit may have pointed the buffers at its own memory, which is valid until the next call.
        unsafe {
            for (b, dst) in list.b.iter().zip([l, r]) {
                ensure!(!b.mData.is_null() && b.mDataByteSize as usize >= n * 4, "the Audio Unit returned no sound");
                std::ptr::copy(b.mData.cast::<f32>(), dst.as_mut_ptr(), n);
            }
        }
        Ok(())
    }
}
impl Drop for Unit {
    fn drop(&mut self) {
        // SAFETY: nobody else uses the unit.
        unsafe {
            AudioUnitUninitialize(self.unit);
            AudioComponentInstanceDispose(self.unit);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// None of the effects of the system has a second input (macOS 27.2); its mixer does: what is given to that is heard, and nothing where nothing is.
    #[test]
    fn a_second_input_is_heard() {
        let mut u = Unit::open("aumx:mcmx:appl", 48000.0, 512).unwrap();
        assert!(u.keyed());
        // (it begins with its faders down)
        for (scope, bus) in [(kAudioUnitScope_Input, 0), (kAudioUnitScope_Input, 1), (kAudioUnitScope_Output, 0)] {
            // SAFETY: an initialised unit.
            unsafe { AudioUnitSetParameter(u.unit, kMultiChannelMixerParam_Volume, scope, bus, 1.0, 0) };
        }
        assert!(!Unit::open("aufx:dcmp:appl", 48000.0, 512).unwrap().keyed());
        let x: Vec<f32> = (0..512).map(|i| (i as f32 * 0.05).sin() * 0.25).collect();
        let k: [Vec<f32>; 2] = [0.11f32, 0.07].map(|f| (0..512).map(|i| (i as f32 * f).cos() * 0.125).collect());
        let mut go = |key: crate::au::wire::Key| {
            let (mut l, mut r) = (x.clone(), x.clone());
            for _ in 0..4 {
                (l, r) = (x.clone(), x.clone());
                u.process_keyed(&mut l, &mut r, key).unwrap();
            }
            [l, r]
        };
        for y in go(None) {
            assert!(y.iter().zip(&x).all(|(y, x)| (y - x).abs() < 1e-6));
        }
        for (y, k) in go(Some([&k[0], &k[1]])).iter().zip(&k) {
            assert!(y.iter().zip(&x).zip(k).all(|((y, x), k)| (y - x - k).abs() < 1e-6));
        }
        // (it stays connected, and hears silence)
        for y in go(None) {
            assert!(y.iter().zip(&x).all(|(y, x)| (y - x).abs() < 1e-6));
        }
    }
}
