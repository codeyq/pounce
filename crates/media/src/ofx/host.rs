//! The helper: one process loads one bundle and hosts one effect of it, served over its standard input (`wire`). Here alone code of other makers
//! runs; it is given the suites of OpenFX 1.5 (properties, image effects, parameters, memory, threads, messages, interacts, drawing).
#![allow(non_upper_case_globals)]
use super::abi::*;
use super::props::{Props, SUITE as PROPS};
use super::{Kind, Overlay, Param, Plugin, wire};
use parking_lot::Mutex;
use pn_base::{Context, Result, Time, bail, ensure};
use pn_gpu::Shared;
use pn_model::{ParamSchema, ParamSet};
use serde_json::{Value, json};
use std::cell::Cell;
use std::ffi::{CStr, CString, VaList, c_char, c_double, c_int, c_uint, c_void};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// A mutex of OpenFX: the thread that holds it may lock it again.
#[derive(Default)]
struct Mx {
    m: std::sync::Mutex<(Option<std::thread::ThreadId>, u32)>,
    cv: std::sync::Condvar,
}
impl Mx {
    fn lock(&self) {
        let me = std::thread::current().id();
        let mut g = self.m.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            match g.0 {
                None => {
                    *g = (Some(me), 1);
                    return;
                }
                Some(t) if t == me => {
                    g.1 += 1;
                    return;
                }
                _ => g = self.cv.wait(g).unwrap_or_else(|e| e.into_inner()),
            }
        }
    }
    fn try_lock(&self) -> bool {
        let me = std::thread::current().id();
        let mut g = self.m.lock().unwrap_or_else(|e| e.into_inner());
        match g.0 {
            None => *g = (Some(me), 1),
            Some(t) if t == me => g.1 += 1,
            _ => return false,
        }
        true
    }
    /// False: this thread does not hold it.
    fn unlock(&self) -> bool {
        let me = std::thread::current().id();
        let mut g = self.m.lock().unwrap_or_else(|e| e.into_inner());
        if g.0 != Some(me) {
            return false;
        }
        g.1 -= 1;
        if g.1 == 0 {
            g.0 = None;
            self.cv.notify_one()
        }
        true
    }
}

// ------------------------------------------------------------------ objects of the plug-in's world
/// A descriptor or an instance of an effect; its address is its handle.
pub(crate) struct Effect {
    props: Box<Props>,
    params: Box<ParamSetObj>,
    clips: Mutex<Vec<Box<Clip>>>,
    state: Mutex<State>,
}
#[derive(Default)]
struct State {
    values: Option<Values>,
    frame: Option<Frame>,
    messages: Vec<String>,
    persistent: String,
}
/// The parameters of an instance, as Pounce has them.
struct Values {
    plugin: Arc<Plugin>,
    schema: &'static ParamSchema,
    set: ParamSet,
    /// As the project had them last.
    base: ParamSet,
    rate: f64,
    /// Of the project, in pixels.
    size: [f64; 2],
    /// Frames before its first one in the time of the keyframes.
    from: f64,
    /// Frame of the action that runs.
    now: f64,
    /// How far a transition is, 0 to 1.
    progress: f64,
    /// What the plug-in set (paramSetValue): sent back to be set in the project.
    changes: Vec<Value>,
    /// What it set in answer to changes, and nobody has asked for yet; what the project set itself since is not among them.
    answers: Vec<Value>,
    /// Names of those that it was not told of yet.
    fresh: Vec<String>,
    /// Strings handed out, per parameter.
    strings: std::collections::HashMap<String, CString>,
}
struct Frame {
    /// By their clips, `Output` among them.
    pics: Vec<Pic>,
    w: u32,
    h: u32,
    metal: bool,
    scale: f64,
    /// The frame whose pictures these are, while that is rendered: what lies in the memory afterwards is of another moment.
    at: Option<f64>,
}
struct Pic {
    clip: String,
    mem: Arc<Shared>,
    row: usize,
    depth: String,
}
struct ParamSetObj {
    props: Box<Props>,
    list: Mutex<Vec<Box<ParamObj>>>,
    effect: *const Effect,
}
struct ParamObj {
    name: String,
    ty: String,
    props: Box<Props>,
    owner: *const ParamSetObj,
}
struct Clip {
    name: String,
    props: Box<Props>,
    effect: *const Effect,
}
struct Interact {
    props: Box<Props>,
}
// SAFETY: these live (leaked) for the life of the helper; what changes in them is behind locks.
unsafe impl Send for Effect {}
unsafe impl Sync for Effect {}

fn new_effect(props: Box<Props>) -> &'static Effect {
    let e: &'static mut Effect = Box::leak(Box::new(Effect {
        props,
        params: Box::new(ParamSetObj { props: Props::boxed(), list: Mutex::new(vec![]), effect: std::ptr::null() }),
        clips: Mutex::new(vec![]),
        state: Mutex::new(State::default()),
    }));
    e.params.effect = e as *const Effect;
    e
}
fn copy_props(p: &Props) -> Box<Props> {
    let n = Props::boxed();
    *n.m.lock() = p.m.lock().clone();
    n
}
fn cstr(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}
/// # Safety
/// `p` is null or a C string.
unsafe fn text(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: as the caller promises.
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

// ------------------------------------------------------------------ the host
struct Host {
    /// (its handle is the plug-ins')
    _props: Box<Props>,
    host: OfxHost,
}
// SAFETY: made once, never changed after; plug-ins read it from any thread.
unsafe impl Sync for Host {}
unsafe impl Send for Host {}
static DRAWS: AtomicBool = AtomicBool::new(false);
fn host() -> &'static Host {
    static H: std::sync::OnceLock<Host> = std::sync::OnceLock::new();
    H.get_or_init(|| {
        let p = Props::boxed();
        p.s("OfxPropType", "OfxTypeImageEffectHost")
            .s("OfxPropName", "app.pounce")
            .s("OfxPropLabel", "Pounce")
            .iv("OfxPropAPIVersion", &[1, 5])
            .iv("OfxPropVersion", &[0, 1, 0])
            .s("OfxPropVersionLabel", env!("CARGO_PKG_VERSION"))
            .i("OfxImageEffectHostPropIsBackground", 0)
            .i("OfxImageEffectPropSupportsOverlays", 1)
            .i("OfxImageEffectPropSupportsMultiResolution", 0)
            .i("OfxImageEffectPropSupportsTiles", 0)
            .i("OfxImageEffectPropTemporalClipAccess", 0)
            .sn("OfxImageEffectPropSupportedComponents", &[ComponentRGBA])
            .sn("OfxImageEffectPropSupportedContexts", &[ContextFilter, ContextGeneral, ContextTransition, ContextGenerator])
            .sn("OfxImageEffectPropSupportedPixelDepths", &super::DEPTHS.map(|d| d.0))
            .i("OfxImageEffectPropMultipleClipDepths", 1)
            .i("OfxImageEffectPropSupportsMultipleClipPARs", 0)
            .i("OfxImageEffectPropSetableFrameRate", 0)
            .i("OfxImageEffectPropSetableFielding", 0)
            .i("OfxImageEffectInstancePropSequentialRender", 0)
            .s("OfxImageEffectHostPropNativeOrigin", "kOfxImageEffectHostPropNativeOriginBottomLeft")
            .i("OfxParamHostPropSupportsCustomInteract", 0)
            .i("OfxParamHostPropSupportsStringAnimation", 0)
            .i("OfxParamHostPropSupportsChoiceAnimation", 1)
            .i("OfxParamHostPropSupportsBooleanAnimation", 1)
            .i("OfxParamHostPropSupportsCustomAnimation", 0)
            .i("OfxParamHostPropSupportsStrChoice", 1)
            .i("OfxParamHostPropSupportsStrChoiceAnimation", 0)
            .i("OfxParamHostPropMaxParameters", -1)
            .i("OfxParamHostPropMaxPages", 0)
            .iv("OfxParamHostPropPageRowColumnCount", &[0, 0])
            .s("OfxImageEffectPropMetalRenderSupported", "true")
            .s("OfxImageEffectPropCPURenderSupported", "true")
            .s("OfxImageEffectPropOpenGLRenderSupported", "false")
            .s("OfxImageEffectPropCudaRenderSupported", "false")
            .s("OfxImageEffectPropOpenCLRenderSupported", "false")
            .s("OfxImageEffectPropColourManagementStyle", ColourManagementCore)
            .sn("OfxImageEffectPropColourManagementAvailableConfigs", &[ConfigIdentifier]);
        let h = p.handle();
        Host { _props: p, host: OfxHost { host: h, fetch_suite } }
    })
}
unsafe extern "C" fn fetch_suite(_host: PropHandle, name: *const c_char, version: c_int) -> *const c_void {
    // SAFETY: the plug-in's C string.
    let n = unsafe { text(name) };
    let p = |x: *const c_void| x;
    match (n.as_str(), version) {
        (PropertySuite, 1) => p(&PROPS as *const _ as *const c_void),
        (ImageEffectSuite, 1) => p(&EFFECTS as *const _ as *const c_void),
        (ParameterSuite, 1) => p(&PARAMS as *const _ as *const c_void),
        (MemorySuite, 1) => p(&MEMORY as *const _ as *const c_void),
        (MultiThreadSuite, 1) => p(&THREADS as *const _ as *const c_void),
        // (the second is the first and more)
        (MessageSuite, 1 | 2) => p(&MESSAGES as *const _ as *const c_void),
        (InteractSuite, 1) => p(&INTERACTS as *const _ as *const c_void),
        (DrawSuite, 1) => {
            DRAWS.store(true, Ordering::Relaxed);
            p(&DRAWING as *const _ as *const c_void)
        }
        _ => std::ptr::null(),
    }
}

// ------------------------------------------------------------------ image effect suite
unsafe extern "C" fn get_property_set(e: Handle, out: *mut PropHandle) -> OfxStatus {
    // SAFETY: handles of effects are leaked Effects; `out` the plug-in's pointer.
    let Some(e) = (unsafe { (e as *const Effect).as_ref() }) else { return StatErrBadHandle };
    unsafe { out.write(e.props.handle()) };
    StatOK
}
unsafe extern "C" fn get_param_set(e: Handle, out: *mut Handle) -> OfxStatus {
    // SAFETY: as above.
    let Some(e) = (unsafe { (e as *const Effect).as_ref() }) else { return StatErrBadHandle };
    unsafe { out.write(&*e.params as *const ParamSetObj as Handle) };
    StatOK
}
unsafe extern "C" fn clip_define(e: Handle, name: *const c_char, out: *mut PropHandle) -> OfxStatus {
    // SAFETY: as above; the name is the plug-in's C string.
    let Some(e) = (unsafe { (e as *const Effect).as_ref() }) else { return StatErrBadHandle };
    let name = unsafe { text(name) };
    let props = Props::boxed();
    props
        .s("OfxPropType", "OfxTypeClip")
        .s("OfxPropName", &name)
        .s("OfxPropLabel", &name)
        .sn("OfxImageEffectPropSupportedComponents", &[ComponentRGBA])
        .i("OfxImageEffectPropTemporalClipAccess", 0)
        .i("OfxImageClipPropOptional", 0)
        .i("OfxImageClipPropIsMask", 0)
        .s("OfxImageClipPropFieldExtraction", "OfxImageFieldDoubled")
        .i("OfxImageEffectPropSupportsTiles", 1);
    let h = props.handle();
    e.clips.lock().push(Box::new(Clip { name, props, effect: e }));
    if !out.is_null() {
        // SAFETY: the plug-in's pointer.
        unsafe { out.write(h) }
    }
    StatOK
}
unsafe extern "C" fn clip_get_handle(e: Handle, name: *const c_char, clip: *mut Handle, props: *mut PropHandle) -> OfxStatus {
    // SAFETY: as above.
    let Some(e) = (unsafe { (e as *const Effect).as_ref() }) else { return StatErrBadHandle };
    let name = unsafe { text(name) };
    let l = e.clips.lock();
    let Some(c) = l.iter().find(|c| c.name == name) else { return StatErrUnknown };
    // SAFETY: the plug-in's pointers (props may be null).
    unsafe {
        if !clip.is_null() {
            clip.write(&**c as *const Clip as Handle)
        }
        if !props.is_null() {
            props.write(c.props.handle())
        }
    }
    StatOK
}
unsafe extern "C" fn clip_get_property_set(c: Handle, out: *mut PropHandle) -> OfxStatus {
    // SAFETY: clips live as long as their effect (leaked).
    let Some(c) = (unsafe { (c as *const Clip).as_ref() }) else { return StatErrBadHandle };
    unsafe { out.write(c.props.handle()) };
    StatOK
}
unsafe extern "C" fn clip_get_image(c: Handle, t: OfxTime, _region: *const OfxRectD, out: *mut PropHandle) -> OfxStatus {
    // SAFETY: as above.
    let Some(c) = (unsafe { (c as *const Clip).as_ref() }) else { return StatErrBadHandle };
    let e = unsafe { &*c.effect };
    let st = e.state.lock();
    // (other frames than the one that is made are not had, and it is said so: the picture of now is none of theirs)
    let Some(f) = st.frame.as_ref().filter(|f| f.at.is_some_and(|a| (a - t).abs() <= 0.5)) else { return StatFailed };
    let Some(pic) = f.pics.iter().find(|p| p.clip == c.name) else { return StatFailed };
    let data = if f.metal { pic.mem.metal() } else { pic.mem.contents() as *mut c_void };
    let i = Props::boxed();
    let (w, h) = (f.w as i32, f.h as i32);
    i.s("OfxPropType", "OfxTypeImage")
        .s("OfxImageEffectPropPixelDepth", &pic.depth)
        .s("OfxImageEffectPropComponents", ComponentRGBA)
        .s("OfxImageEffectPropPreMultiplication", &c.props.get_s("OfxImageEffectPropPreMultiplication").unwrap_or_else(|| PreMultiplied.into()))
        .dn("OfxImageEffectPropRenderScale", &[f.scale, f.scale])
        .d("OfxImagePropPixelAspectRatio", 1.0)
        .p("OfxImagePropData", data)
        .iv("OfxImagePropBounds", &[0, 0, w, h])
        .iv("OfxImagePropRegionOfDefinition", &[0, 0, w, h])
        .i("OfxImagePropRowBytes", pic.row as i32)
        .s("OfxImagePropField", FieldNone)
        .s("OfxImagePropUniqueIdentifier", &format!("{}{}", c.name, data as usize));
    // SAFETY: the plug-in's pointer; the set is freed by clip_release_image.
    unsafe { out.write(Box::into_raw(i) as PropHandle) };
    StatOK
}
unsafe extern "C" fn clip_release_image(i: PropHandle) -> OfxStatus {
    if i.is_null() {
        return StatErrBadHandle;
    }
    // SAFETY: made by clip_get_image with Box::into_raw.
    drop(unsafe { Box::from_raw(i as *mut Props) });
    StatOK
}
unsafe extern "C" fn clip_get_region_of_definition(c: Handle, _t: OfxTime, out: *mut OfxRectD) -> OfxStatus {
    // SAFETY: as above.
    let Some(c) = (unsafe { (c as *const Clip).as_ref() }) else { return StatErrBadHandle };
    let e = unsafe { &*c.effect };
    let (w, h) = e.props.get_dn("OfxImageEffectPropProjectSize").get(..2).map_or((0.0, 0.0), |v| (v[0], v[1]));
    unsafe { out.write(OfxRectD { x1: 0.0, y1: 0.0, x2: w, y2: h }) };
    StatOK
}
unsafe extern "C" fn abort(_e: Handle) -> c_int {
    0
}
/// Memory for a plug-in, or none: nobody has more than the Mac has.
fn memory(n: usize) -> *mut c_void {
    if n as u64 > pn_base::sys::physical_memory() {
        return std::ptr::null_mut();
    }
    // SAFETY: plain allocation; what cannot be had is null.
    unsafe { libc::calloc(n.max(1), 1) }
}
/// Memory for pictures that a plug-in asked for.
struct Room(*mut c_void);
unsafe extern "C" fn image_memory_alloc(_e: Handle, n: usize, out: *mut Handle) -> OfxStatus {
    let p = memory(n);
    if p.is_null() {
        return StatErrMemory;
    }
    // SAFETY: the plug-in's pointer; freed by image_memory_free.
    unsafe { out.write(Box::into_raw(Box::new(Room(p))) as Handle) };
    StatOK
}
unsafe extern "C" fn image_memory_free(m: Handle) -> OfxStatus {
    if m.is_null() {
        return StatErrBadHandle;
    }
    // SAFETY: made by image_memory_alloc, with its memory.
    unsafe { libc::free(Box::from_raw(m as *mut Room).0) };
    StatOK
}
unsafe extern "C" fn image_memory_lock(m: Handle, out: *mut *mut c_void) -> OfxStatus {
    // SAFETY: made by image_memory_alloc; it does not move while it lives.
    let Some(v) = (unsafe { (m as *const Room).as_ref() }) else { return StatErrBadHandle };
    unsafe { out.write(v.0) };
    StatOK
}
unsafe extern "C" fn image_memory_unlock(_m: Handle) -> OfxStatus {
    StatOK
}
static EFFECTS: ImageEffectSuiteV1 = ImageEffectSuiteV1 {
    get_property_set,
    get_param_set,
    clip_define,
    clip_get_handle,
    clip_get_property_set,
    clip_get_image,
    clip_release_image,
    clip_get_region_of_definition,
    abort,
    image_memory_alloc,
    image_memory_free,
    image_memory_lock,
    image_memory_unlock,
};

// ------------------------------------------------------------------ parameter suite
unsafe extern "C" fn param_define(set: Handle, ty: *const c_char, name: *const c_char, out: *mut PropHandle) -> OfxStatus {
    // SAFETY: handles of parameter sets are those of leaked effects; strings are the plug-in's.
    let Some(s) = (unsafe { (set as *const ParamSetObj).as_ref() }) else { return StatErrBadHandle };
    let (ty, name) = unsafe { (text(ty), text(name)) };
    let mut l = s.list.lock();
    if l.iter().any(|p| p.name == name) {
        return StatErrExists;
    }
    let props = Props::boxed();
    let dims = match ty.as_str() {
        ParamTypeRGBA => 4,
        ParamTypeRGB | ParamTypeDouble3D | ParamTypeInteger3D => 3,
        ParamTypeDouble2D | ParamTypeInteger2D => 2,
        _ => 1,
    };
    props.s("OfxPropType", "OfxTypeParameter").s("OfxParamPropType", &ty).s("OfxPropName", &name).s("OfxPropLabel", &name).s("OfxParamPropScriptName", &name).s("OfxParamPropHint", "");
    props.i("OfxParamPropAnimates", 1).i("OfxParamPropSecret", 0).i("OfxParamPropEnabled", 1).i("OfxParamPropEvaluateOnChange", 1).i("OfxParamPropPersistant", 1).s("OfxParamPropParent", "");
    props.i("OfxParamPropCanUndo", 1).i("OfxParamPropPluginMayWrite", 0).p("OfxParamPropDataPtr", std::ptr::null_mut()).s("OfxParamPropCacheInvalidation", "OfxParamInvalidateValueChange");
    match ty.as_str() {
        ParamTypeDouble | ParamTypeDouble2D | ParamTypeDouble3D | ParamTypeRGB | ParamTypeRGBA => {
            props.dn("OfxParamPropDefault", &vec![0.0; dims]).dn("OfxParamPropMin", &vec![-f64::MAX; dims]).dn("OfxParamPropMax", &vec![f64::MAX; dims]);
            props.dn("OfxParamPropDisplayMin", &vec![-f64::MAX; dims]).dn("OfxParamPropDisplayMax", &vec![f64::MAX; dims]).d("OfxParamPropIncrement", 1.0).i("OfxParamPropDigits", 2);
            props.s("OfxParamPropDoubleType", "OfxParamDoubleTypePlain").s("OfxParamPropDefaultCoordinateSystem", "OfxParamCoordinatesCanonical");
        }
        ParamTypeInteger | ParamTypeInteger2D | ParamTypeInteger3D => {
            props.iv("OfxParamPropDefault", &vec![0; dims]).iv("OfxParamPropMin", &vec![i32::MIN; dims]).iv("OfxParamPropMax", &vec![i32::MAX; dims]);
            props.iv("OfxParamPropDisplayMin", &vec![i32::MIN; dims]).iv("OfxParamPropDisplayMax", &vec![i32::MAX; dims]);
        }
        ParamTypeBoolean | ParamTypeChoice => {
            props.i("OfxParamPropDefault", 0).sn("OfxParamPropChoiceOption", &[]);
        }
        ParamTypeStrChoice => {
            props.s("OfxParamPropDefault", "").sn("OfxParamPropChoiceOption", &[]).sn("OfxParamPropChoiceEnum", &[]);
        }
        ParamTypeString | ParamTypeCustom => {
            props.s("OfxParamPropDefault", "").s("OfxParamPropStringMode", "OfxParamStringIsSingleLine").i("OfxParamPropStringFilePathExists", 1);
        }
        ParamTypeGroup => {
            props.i("OfxParamPropGroupOpen", 1);
        }
        ParamTypePage => {
            props.sn("OfxParamPropPageChild", &[]);
        }
        _ => {}
    }
    let h = props.handle();
    l.push(Box::new(ParamObj { name, ty, props, owner: s }));
    if !out.is_null() {
        // SAFETY: the plug-in's pointer.
        unsafe { out.write(h) }
    }
    StatOK
}
unsafe extern "C" fn param_get_handle(set: Handle, name: *const c_char, param: *mut Handle, props: *mut PropHandle) -> OfxStatus {
    // SAFETY: as above.
    let Some(s) = (unsafe { (set as *const ParamSetObj).as_ref() }) else { return StatErrBadHandle };
    let name = unsafe { text(name) };
    let l = s.list.lock();
    let Some(p) = l.iter().find(|p| p.name == name) else { return StatErrUnknown };
    // SAFETY: the plug-in's pointers (either may be null).
    unsafe {
        if !param.is_null() {
            param.write(&**p as *const ParamObj as Handle)
        }
        if !props.is_null() {
            props.write(p.props.handle())
        }
    }
    StatOK
}
unsafe extern "C" fn param_set_get_property_set(set: Handle, out: *mut PropHandle) -> OfxStatus {
    // SAFETY: as above.
    let Some(s) = (unsafe { (set as *const ParamSetObj).as_ref() }) else { return StatErrBadHandle };
    unsafe { out.write(s.props.handle()) };
    StatOK
}
unsafe extern "C" fn param_get_property_set(p: Handle, out: *mut PropHandle) -> OfxStatus {
    // SAFETY: parameters live as long as their effect (leaked).
    let Some(p) = (unsafe { (p as *const ParamObj).as_ref() }) else { return StatErrBadHandle };
    unsafe { out.write(p.props.handle()) };
    StatOK
}
/// The values of the instance that a parameter belongs to, with its description.
fn with_values<R>(h: Handle, f: impl FnOnce(&mut Values, &Param, &ParamObj) -> std::result::Result<R, OfxStatus>) -> std::result::Result<R, OfxStatus> {
    // SAFETY: parameters, sets and effects are leaked for the life of the helper.
    let p = unsafe { (h as *const ParamObj).as_ref() }.ok_or(StatErrBadHandle)?;
    let e = unsafe { &*(*p.owner).effect };
    let mut st = e.state.lock();
    let v = st.values.as_mut().ok_or(StatErrUnsupported)?;
    let plugin = v.plugin.clone();
    let d = plugin.params.iter().find(|d| d.name == p.name).ok_or(StatErrUnknown)?;
    f(v, d, p)
}
fn time(v: &Values, frame: f64) -> Time {
    Time::from_secs((frame + v.from) / v.rate.max(1e-9))
}
/// The value at a frame: numbers, or the text of a string.
fn value_at(v: &mut Values, d: &Param, frame: f64) -> ([f64; 4], Option<*const c_char>) {
    if v.plugin.kind == Kind::Transition && d.name == TransitionParam {
        return ([v.progress, 0.0, 0.0, 0.0], None);
    }
    if d.text_like() || d.ty == ParamTypeStrChoice {
        let said = v.set.text(&d.pid);
        // (a choice that this version does not have is its default; `unknown` says so)
        let s = match d.ty == ParamTypeStrChoice {
            true => d.choice(said).unwrap_or(&d.text).to_string(),
            false if v.set.is_default(&d.pid) => d.text.clone(),
            false => said.to_string(),
        };
        let c = v.strings.entry(d.pid.clone()).or_default();
        *c = cstr(&s);
        return ([0.0; 4], Some(c.as_ptr()));
    }
    let x = v.schema.find(&d.pid).map_or([0.0; 4], |i| v.set.get(v.schema, i, time(v, frame)));
    let k = d.unit(v.size);
    ([0, 1, 2, 3].map(|i| x[i] as f64 * k[i]), None)
}
/// Writes a value through the pointers that the plug-in gave.
///
/// # Safety
/// `a` holds as many pointers of the right kinds as the type of `d` has values.
unsafe fn put(d: &Param, x: [f64; 4], s: Option<*const c_char>, a: &mut VaList) -> OfxStatus {
    // SAFETY: as the caller promises (the types of OpenFX say what each pointer is).
    unsafe {
        match d.ty.as_str() {
            ParamTypeDouble => a.next_arg::<*mut c_double>().write(x[0]),
            ParamTypeInteger | ParamTypeBoolean | ParamTypeChoice => a.next_arg::<*mut c_int>().write(x[0].round() as c_int),
            ParamTypeStrChoice | ParamTypeString | ParamTypeCustom => a.next_arg::<*mut *const c_char>().write(s.unwrap_or(std::ptr::null())),
            ParamTypeRGBA | ParamTypeRGB | ParamTypeDouble2D | ParamTypeDouble3D => {
                for v in x.iter().take(d.comps()) {
                    a.next_arg::<*mut c_double>().write(*v)
                }
            }
            ParamTypeInteger2D | ParamTypeInteger3D => {
                for v in x.iter().take(d.comps()) {
                    a.next_arg::<*mut c_int>().write(v.round() as c_int)
                }
            }
            _ => return StatErrUnsupported,
        }
    }
    StatOK
}
fn status<T>(r: std::result::Result<T, OfxStatus>) -> OfxStatus {
    r.err().unwrap_or(StatOK)
}
unsafe extern "C" fn param_get_value(h: Handle, mut a: ...) -> OfxStatus {
    status(with_values(h, |v, d, _| {
        let now = v.now;
        let (x, s) = value_at(v, d, now);
        // SAFETY: the plug-in gave pointers for its type.
        match unsafe { put(d, x, s, &mut a) } {
            StatOK => Ok(()),
            e => Err(e),
        }
    }))
}
unsafe extern "C" fn param_get_value_at_time(h: Handle, t: OfxTime, mut a: ...) -> OfxStatus {
    status(with_values(h, |v, d, _| {
        let (x, s) = value_at(v, d, t);
        // SAFETY: as above.
        match unsafe { put(d, x, s, &mut a) } {
            StatOK => Ok(()),
            e => Err(e),
        }
    }))
}
unsafe extern "C" fn param_get_derivative(h: Handle, t: OfxTime, mut a: ...) -> OfxStatus {
    status(with_values(h, |v, d, _| {
        let (p, _) = value_at(v, d, t + 0.5);
        let (m, _) = value_at(v, d, t - 0.5);
        let x = [0, 1, 2, 3].map(|i| p[i] - m[i]);
        // SAFETY: as above (doubles only have derivatives).
        match unsafe { put(d, x, None, &mut a) } {
            StatOK => Ok(()),
            e => Err(e),
        }
    }))
}
unsafe extern "C" fn param_get_integral(h: Handle, t1: OfxTime, t2: OfxTime, mut a: ...) -> OfxStatus {
    status(with_values(h, |v, d, _| {
        // the sum of a hundred slices
        let n = 100;
        let mut x = [0.0; 4];
        for k in 0..n {
            let (y, _) = value_at(v, d, t1 + (t2 - t1) * (k as f64 + 0.5) / n as f64);
            for i in 0..4 {
                x[i] += y[i] * (t2 - t1) / n as f64
            }
        }
        // SAFETY: as above.
        match unsafe { put(d, x, None, &mut a) } {
            StatOK => Ok(()),
            e => Err(e),
        }
    }))
}
/// Reads a value that the plug-in passes.
///
/// # Safety
/// `a` holds as many values of the right kinds as the type of `d` has.
unsafe fn take(d: &Param, a: &mut VaList) -> std::result::Result<([f32; 4], Option<String>), OfxStatus> {
    let mut x = [0.0f32; 4];
    // SAFETY: as the caller promises.
    unsafe {
        match d.ty.as_str() {
            ParamTypeDouble => x[0] = a.next_arg::<c_double>() as f32,
            ParamTypeInteger | ParamTypeBoolean | ParamTypeChoice => x[0] = a.next_arg::<c_int>() as f32,
            ParamTypeStrChoice => {
                let s = text(a.next_arg::<*const c_char>());
                return d.choice(&s).map(|c| (x, Some(c.to_string()))).ok_or(StatErrValue);
            }
            ParamTypeString | ParamTypeCustom => return Ok((x, Some(text(a.next_arg::<*const c_char>())))),
            ParamTypeRGBA | ParamTypeRGB | ParamTypeDouble2D | ParamTypeDouble3D => {
                for v in x.iter_mut().take(d.comps()) {
                    *v = a.next_arg::<c_double>() as f32
                }
                if d.ty == ParamTypeRGB {
                    x[3] = 1.0
                }
            }
            ParamTypeInteger2D | ParamTypeInteger3D => {
                for v in x.iter_mut().take(d.comps()) {
                    *v = a.next_arg::<c_int>() as f32
                }
            }
            _ => return Err(StatErrUnsupported),
        }
    }
    Ok((x, None))
}
fn set_value(v: &mut Values, d: &Param, x: [f32; 4], s: Option<String>, at: Option<f64>) -> std::result::Result<(), OfxStatus> {
    let (schema, k) = (v.schema, d.unit(v.size));
    let x = [0, 1, 2, 3].map(|i| (x[i] as f64 / k[i]) as f32);
    if !x.iter().all(|x| x.is_finite()) || at.is_some_and(|f| !f.is_finite()) {
        return Err(StatErrValue);
    }
    let key = at.map(|f| time(v, f));
    match &s {
        Some(s) => v.set.set_text(&d.pid, s),
        None => match key.or_else(|| v.set.animated(&d.pid).then(|| time(v, v.now))) {
            Some(t) => v.set.add_key(schema, &d.pid, pn_model::Keyframe::vec(t, x)).map_err(|_| StatErrValue)?,
            None => v.set.set(schema, &d.pid, x, None).map_err(|_| StatErrValue)?,
        },
    }
    if !v.fresh.contains(&d.name) {
        v.fresh.push(d.name.clone())
    }
    let mut c = json!({"pid": d.pid});
    match s {
        Some(s) => c["text"] = json!(s),
        None => c["v"] = json!(x),
    }
    if let Some(f) = at {
        c["frame"] = json!(f + v.from)
    }
    v.changes.retain(|o| o["pid"] != c["pid"] || o.get("frame") != c.get("frame"));
    v.changes.push(c);
    Ok(())
}
unsafe extern "C" fn param_set_value(h: Handle, mut a: ...) -> OfxStatus {
    status(with_values(h, |v, d, _| {
        // SAFETY: the plug-in passes values of its type.
        let (x, s) = unsafe { take(d, &mut a) }?;
        set_value(v, d, x, s, None)
    }))
}
unsafe extern "C" fn param_set_value_at_time(h: Handle, t: OfxTime, mut a: ...) -> OfxStatus {
    status(with_values(h, |v, d, _| {
        // SAFETY: as above.
        let (x, s) = unsafe { take(d, &mut a) }?;
        set_value(v, d, x, s, Some(t))
    }))
}
fn key_frames(v: &Values, d: &Param) -> Vec<f64> {
    v.set.keys(&d.pid).map_or(vec![], |k| k.iter().map(|k| k.t.secs() * v.rate - v.from).collect())
}
unsafe extern "C" fn param_get_num_keys(h: Handle, out: *mut c_uint) -> OfxStatus {
    status(with_values(h, |v, d, _| {
        // SAFETY: the plug-in's pointer.
        unsafe { out.write(key_frames(v, d).len() as c_uint) };
        Ok(())
    }))
}
unsafe extern "C" fn param_get_key_time(h: Handle, n: c_uint, out: *mut OfxTime) -> OfxStatus {
    status(with_values(h, |v, d, _| {
        let k = key_frames(v, d);
        let t = k.get(n as usize).ok_or(StatErrBadIndex)?;
        // SAFETY: the plug-in's pointer.
        unsafe { out.write(*t) };
        Ok(())
    }))
}
unsafe extern "C" fn param_get_key_index(h: Handle, t: OfxTime, dir: c_int, out: *mut c_int) -> OfxStatus {
    status(with_values(h, |v, d, _| {
        let k = key_frames(v, d);
        let i = match dir {
            0 => k.iter().position(|x| (x - t).abs() < 1e-6),
            d if d < 0 => k.iter().rposition(|x| *x < t - 1e-6),
            _ => k.iter().position(|x| *x > t + 1e-6),
        };
        // SAFETY: the plug-in's pointer.
        unsafe { out.write(i.map_or(-1, |i| i as c_int)) };
        if i.is_some() { Ok(()) } else { Err(StatFailed) }
    }))
}
unsafe extern "C" fn param_delete_key(_h: Handle, _t: OfxTime) -> OfxStatus {
    StatErrUnsupported
}
unsafe extern "C" fn param_delete_all_keys(_h: Handle) -> OfxStatus {
    StatErrUnsupported
}
unsafe extern "C" fn param_copy(_to: Handle, _from: Handle, _dt: OfxTime, _r: *const OfxRangeD) -> OfxStatus {
    StatErrUnsupported
}
unsafe extern "C" fn param_edit_begin(_s: Handle, _name: *const c_char) -> OfxStatus {
    StatOK
}
unsafe extern "C" fn param_edit_end(_s: Handle) -> OfxStatus {
    StatOK
}
static PARAMS: ParameterSuiteV1 = ParameterSuiteV1 {
    param_define,
    param_get_handle,
    param_set_get_property_set,
    param_get_property_set,
    param_get_value,
    param_get_value_at_time,
    param_get_derivative,
    param_get_integral,
    param_set_value,
    param_set_value_at_time,
    param_get_num_keys,
    param_get_key_time,
    param_get_key_index,
    param_delete_key,
    param_delete_all_keys,
    param_copy,
    param_edit_begin,
    param_edit_end,
};

// ------------------------------------------------------------------ memory, threads, messages
unsafe extern "C" fn memory_alloc(_h: Handle, n: usize, out: *mut *mut c_void) -> OfxStatus {
    // (the plug-in frees it with memory_free)
    let p = memory(n);
    if p.is_null() {
        return StatErrMemory;
    }
    unsafe { out.write(p) };
    StatOK
}
unsafe extern "C" fn memory_free(p: *mut c_void) -> OfxStatus {
    // SAFETY: what memory_alloc gave (or null).
    unsafe { libc::free(p) };
    StatOK
}
static MEMORY: MemorySuiteV1 = MemorySuiteV1 { alloc: memory_alloc, free: memory_free };
thread_local! {
    static INDEX: Cell<Option<u32>> = const { Cell::new(None) };
}
unsafe extern "C" fn multi_thread(f: ThreadFunction, n: c_uint, arg: *mut c_void) -> OfxStatus {
    let n = n.max(1);
    let arg = arg as usize;
    std::thread::scope(|s| {
        for i in 1..n {
            s.spawn(move || {
                INDEX.with(|x| x.set(Some(i)));
                // SAFETY: the plug-in's function with its own argument, as it asked.
                unsafe { f(i, n, arg as *mut c_void) }
            });
        }
        let was = INDEX.with(|x| x.replace(Some(0)));
        // SAFETY: as above, on this thread for index 0.
        unsafe { f(0, n, arg as *mut c_void) };
        INDEX.with(|x| x.set(was));
    });
    StatOK
}
unsafe extern "C" fn num_cpus(out: *mut c_uint) -> OfxStatus {
    // SAFETY: the plug-in's pointer.
    unsafe { out.write(std::thread::available_parallelism().map_or(1, |n| n.get() as c_uint)) };
    StatOK
}
unsafe extern "C" fn thread_index(out: *mut c_uint) -> OfxStatus {
    // SAFETY: the plug-in's pointer.
    unsafe { out.write(INDEX.with(|x| x.get()).unwrap_or(0)) };
    StatOK
}
unsafe extern "C" fn is_spawned() -> c_int {
    INDEX.with(|x| x.get()).is_some() as c_int
}
unsafe extern "C" fn mutex_create(out: *mut Handle, count: c_int) -> OfxStatus {
    let m: Box<Mx> = Box::default();
    for _ in 0..count.max(0) {
        m.lock()
    }
    // SAFETY: the plug-in's pointer; freed by mutex_destroy.
    unsafe { out.write(Box::into_raw(m) as Handle) };
    StatOK
}
unsafe extern "C" fn mutex_destroy(m: Handle) -> OfxStatus {
    if m.is_null() {
        return StatErrBadHandle;
    }
    // SAFETY: made by mutex_create.
    drop(unsafe { Box::from_raw(m as *mut Mx) });
    StatOK
}
unsafe extern "C" fn mutex_lock(m: Handle) -> OfxStatus {
    // SAFETY: made by mutex_create.
    let Some(m) = (unsafe { (m as *const Mx).as_ref() }) else { return StatErrBadHandle };
    m.lock();
    StatOK
}
unsafe extern "C" fn mutex_unlock(m: Handle) -> OfxStatus {
    // SAFETY: made by mutex_create; the plug-in unlocks what it locked on this thread.
    let Some(m) = (unsafe { (m as *const Mx).as_ref() }) else { return StatErrBadHandle };
    if m.unlock() { StatOK } else { StatErrValue }
}
unsafe extern "C" fn mutex_try_lock(m: Handle) -> OfxStatus {
    // SAFETY: made by mutex_create.
    let Some(m) = (unsafe { (m as *const Mx).as_ref() }) else { return StatErrBadHandle };
    if m.try_lock() { StatOK } else { StatFailed }
}
static THREADS: MultiThreadSuiteV1 = MultiThreadSuiteV1 {
    multi_thread,
    num_cpus,
    index: thread_index,
    is_spawned,
    mutex_create,
    mutex_destroy,
    mutex_lock,
    mutex_unlock,
    mutex_try_lock,
};
/// What printf would make of a format and its values: %d %i %u %x %c %s %p %f %e %g with their lengths, widths and precisions.
///
/// # Safety
/// `a` holds a value of the right kind for every conversion of `f`.
unsafe fn format(f: &str, a: &mut VaList) -> String {
    let mut out = String::new();
    let mut it = f.chars().peekable();
    while let Some(c) = it.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let mut spec = String::new();
        while let Some(&x) = it.peek() {
            if x.is_ascii_digit() || matches!(x, '.' | '-' | '+' | ' ' | '#' | 'l' | 'h' | 'z' | 'j' | 't') {
                spec.push(x);
                it.next();
            } else {
                break;
            }
        }
        let long = spec.contains('l') || spec.contains('z') || spec.contains('j') || spec.contains('t');
        let prec = spec.split('.').nth(1).and_then(|p| p.trim_start_matches(|c: char| !c.is_ascii_digit()).chars().take_while(char::is_ascii_digit).collect::<String>().parse::<usize>().ok());
        // SAFETY: as the caller promises.
        unsafe {
            match it.next() {
                Some('%') => out.push('%'),
                Some('d' | 'i') => out += &if long { a.next_arg::<i64>() } else { a.next_arg::<c_int>() as i64 }.to_string(),
                Some('u') => out += &if long { a.next_arg::<u64>() } else { a.next_arg::<c_uint>() as u64 }.to_string(),
                Some('x') => out += &format!("{:x}", if long { a.next_arg::<u64>() } else { a.next_arg::<c_uint>() as u64 }),
                Some('X') => out += &format!("{:X}", if long { a.next_arg::<u64>() } else { a.next_arg::<c_uint>() as u64 }),
                Some('c') => out.push(char::from_u32(a.next_arg::<c_int>() as u32).unwrap_or('?')),
                Some('s') => out += &text(a.next_arg::<*const c_char>()),
                Some('p') => out += &format!("{:p}", a.next_arg::<*const c_void>()),
                Some('f' | 'F') => out += &format!("{:.*}", prec.unwrap_or(6), a.next_arg::<c_double>()),
                Some('e' | 'E') => out += &format!("{:.*e}", prec.unwrap_or(6), a.next_arg::<c_double>()),
                Some('g' | 'G') => out += &format!("{}", a.next_arg::<c_double>()),
                Some(x) => {
                    out.push('%');
                    out.push(x)
                }
                None => out.push('%'),
            }
        }
    }
    out
}
fn said(h: Handle, kind: *const c_char, words: String, persistent: bool) {
    // SAFETY: the kind is the plug-in's C string.
    let kind = unsafe { text(kind) };
    let kind = kind.trim_start_matches("OfxMessage").to_lowercase();
    let line = format!("{kind}: {words}");
    // (a message of a descriptor, or of nothing, goes with the next answer all the same)
    if let Some(e) = current(h).or_else(last) {
        let mut st = e.state.lock();
        if persistent { st.persistent = line } else { st.messages.push(line) }
    }
}
/// The effect behind a handle that a plug-in gave as one (an instance or a descriptor that this helper made).
fn current(h: Handle) -> Option<&'static Effect> {
    let all = EFFECTS_MADE.lock();
    all.iter().find(|e| **e == h as usize).map(|e| {
        // SAFETY: listed effects are leaked for the life of the helper.
        unsafe { &*(*e as *const Effect) }
    })
}
fn last() -> Option<&'static Effect> {
    // SAFETY: as above.
    EFFECTS_MADE.lock().last().map(|e| unsafe { &*(*e as *const Effect) })
}
static EFFECTS_MADE: Mutex<Vec<usize>> = Mutex::new(Vec::new());
unsafe extern "C" fn message(h: Handle, kind: *const c_char, _id: *const c_char, f: *const c_char, mut a: ...) -> OfxStatus {
    // SAFETY: the plug-in's format and the values for it.
    let w = unsafe { format(&text(f), &mut a) };
    said(h, kind, w, false);
    StatOK
}
unsafe extern "C" fn set_persistent(h: Handle, kind: *const c_char, _id: *const c_char, f: *const c_char, mut a: ...) -> OfxStatus {
    // SAFETY: as above.
    let w = unsafe { format(&text(f), &mut a) };
    said(h, kind, w, true);
    StatOK
}
unsafe extern "C" fn clear_persistent(h: Handle) -> OfxStatus {
    if let Some(e) = current(h).or_else(last) {
        e.state.lock().persistent.clear()
    }
    StatOK
}
static MESSAGES: MessageSuiteV2 = MessageSuiteV2 { message, set_persistent, clear_persistent };

// ------------------------------------------------------------------ interacts and drawing
unsafe extern "C" fn swap_buffers(_i: Handle) -> OfxStatus {
    StatOK
}
unsafe extern "C" fn redraw(_i: Handle) -> OfxStatus {
    StatOK
}
unsafe extern "C" fn interact_props(i: Handle, out: *mut PropHandle) -> OfxStatus {
    // SAFETY: interacts are leaked for the life of the helper.
    let Some(i) = (unsafe { (i as *const Interact).as_ref() }) else { return StatErrBadHandle };
    unsafe { out.write(i.props.handle()) };
    StatOK
}
static INTERACTS: InteractSuiteV1 = InteractSuiteV1 { swap_buffers, redraw, get_property_set: interact_props };
/// What a plug-in draws over the viewer, in the coordinates of the project (pixels, y up).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Prim {
    /// lines, strip, loop, rectangle, polygon, ellipse, text
    pub kind: String,
    pub points: Vec<[f64; 2]>,
    pub colour: [f32; 4],
    pub width: f32,
    /// 0 solid, 1 dots, 2 dashes, 3 long dashes, 4 dots and dashes
    pub stipple: i32,
    pub text: String,
}
#[derive(Default)]
struct Pen {
    colour: [f32; 4],
    width: f32,
    stipple: i32,
    prims: Vec<Prim>,
}
static PEN: Mutex<Option<Pen>> = Mutex::new(None);
unsafe extern "C" fn get_colour(_c: Handle, which: c_int, out: *mut OfxRGBAColourF) -> OfxStatus {
    let c = match which {
        0 => [0.0, 0.0, 0.0, 0.5],
        1 => [1.0, 0.8, 0.2, 1.0],
        2 => [1.0, 1.0, 1.0, 1.0],
        3 => [0.7, 0.7, 0.7, 1.0],
        4 => [1.0, 1.0, 1.0, 1.0],
        5 => [0.0, 0.0, 0.0, 1.0],
        _ => [1.0, 1.0, 1.0, 1.0],
    };
    // SAFETY: the plug-in's pointer.
    unsafe { out.write(OfxRGBAColourF { r: c[0], g: c[1], b: c[2], a: c[3] }) };
    StatOK
}
unsafe extern "C" fn set_colour(_c: Handle, c: *const OfxRGBAColourF) -> OfxStatus {
    // SAFETY: the plug-in's pointer.
    let Some(c) = (unsafe { c.as_ref() }) else { return StatErrBadHandle };
    if let Some(p) = PEN.lock().as_mut() {
        p.colour = [c.r, c.g, c.b, c.a].map(|x| if x.is_finite() { x } else { 1.0 })
    }
    StatOK
}
unsafe extern "C" fn set_line_width(_c: Handle, w: f32) -> OfxStatus {
    if let Some(p) = PEN.lock().as_mut().filter(|_| w.is_finite()) {
        p.width = w
    }
    StatOK
}
unsafe extern "C" fn set_line_stipple(_c: Handle, s: c_int) -> OfxStatus {
    if let Some(p) = PEN.lock().as_mut() {
        p.stipple = s
    }
    StatOK
}
unsafe extern "C" fn draw(_c: Handle, kind: c_int, pts: *const OfxPointD, n: c_int) -> OfxStatus {
    let kind = match kind {
        DrawLines => "lines",
        DrawLineStrip => "strip",
        DrawLineLoop => "loop",
        DrawRectangle => "rectangle",
        DrawPolygon => "polygon",
        DrawEllipse => "ellipse",
        _ => return StatErrValue,
    };
    if pts.is_null() || n < 0 {
        return StatErrValue;
    }
    // SAFETY: the plug-in gives `n` points.
    let points: Vec<[f64; 2]> = (0..n as usize).map(|i| unsafe { *pts.add(i) }).map(|p| [p.x, p.y]).collect();
    if !points.iter().flatten().all(|x| x.is_finite()) {
        return StatErrValue;
    }
    if let Some(p) = PEN.lock().as_mut() {
        let prim = Prim { kind: kind.into(), points, colour: p.colour, width: p.width, stipple: p.stipple, text: String::new() };
        p.prims.push(prim)
    }
    StatOK
}
unsafe extern "C" fn draw_text(_c: Handle, t: *const c_char, at: *const OfxPointD, _align: c_int) -> OfxStatus {
    // SAFETY: the plug-in's string and point.
    let (t, Some(at)) = (unsafe { text(t) }, unsafe { at.as_ref() }) else { return StatErrValue };
    if !at.x.is_finite() || !at.y.is_finite() {
        return StatErrValue;
    }
    if let Some(p) = PEN.lock().as_mut() {
        let prim = Prim { kind: "text".into(), points: vec![[at.x, at.y]], colour: p.colour, width: p.width, stipple: 0, text: t };
        p.prims.push(prim)
    }
    StatOK
}
static DRAWING: DrawSuiteV1 = DrawSuiteV1 { get_colour, set_colour, set_line_width, set_line_stipple, draw, draw_text };

// ------------------------------------------------------------------ the bundle
struct Bundle {
    path: PathBuf,
    plugins: Vec<&'static OfxPlugin>,
    loaded: Vec<String>,
}
/// The binary of a bundle (`Name.ofx.bundle/Contents/MacOS/Name.ofx`).
pub fn binary(bundle: &Path) -> PathBuf {
    let name = bundle.file_name().and_then(|n| n.to_str()).unwrap_or("").trim_end_matches(".bundle").to_string();
    bundle.join("Contents/MacOS").join(name)
}
fn open_bundle(path: &Path) -> Result<Bundle> {
    let bin = binary(path);
    ensure!(bin.is_file(), "the bundle {} has no binary {}", path.display(), bin.strip_prefix(path).unwrap_or(&bin).display());
    let c = cstr(&bin.to_string_lossy());
    // SAFETY: loads code of another maker: that is what this process is for (nothing else of Pounce runs here).
    let lib = unsafe { libc::dlopen(c.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
    if lib.is_null() {
        // SAFETY: dlerror returns null or a C string.
        bail!("it cannot be loaded: {}", unsafe { text(libc::dlerror()) });
    }
    let sym = |n: &str| {
        let n = cstr(n);
        // SAFETY: a symbol of the library just loaded.
        unsafe { libc::dlsym(lib, n.as_ptr()) }
    };
    let (count, get, set) = (sym("OfxGetNumberOfPlugins"), sym("OfxGetPlugin"), sym("OfxSetHost"));
    ensure!(!count.is_null() && !get.is_null(), "it is no OpenFX bundle: OfxGetNumberOfPlugins or OfxGetPlugin is missing");
    // SAFETY: the symbols of OpenFX have these types (ofxCore.h).
    let count: unsafe extern "C" fn() -> c_int = unsafe { std::mem::transmute(count) };
    let get: unsafe extern "C" fn(c_int) -> *mut OfxPlugin = unsafe { std::mem::transmute(get) };
    if !set.is_null() {
        // (1.5: the host is given before the plug-ins are counted)
        let set: unsafe extern "C" fn(*const OfxHost) -> OfxStatus = unsafe { std::mem::transmute(set) };
        // SAFETY: the host lives as long as the process.
        unsafe { set(&host().host) };
    }
    // SAFETY: as above.
    let n = unsafe { count() };
    let plugins = (0..n.max(0)).filter_map(|i| unsafe { get(i).as_ref() }).collect();
    Ok(Bundle { path: path.into(), plugins, loaded: vec![] })
}
fn act(p: &OfxPlugin, action: &str, h: *const c_void, inp: Option<&Props>, out: Option<&Props>) -> OfxStatus {
    let Some(main) = p.main_entry else { return StatErrFatal };
    let a = cstr(action);
    // SAFETY: the plug-in's entry point with handles that live as long as the call.
    unsafe { main(a.as_ptr(), h, inp.map_or(std::ptr::null_mut(), |x| x.handle()), out.map_or(std::ptr::null_mut(), |x| x.handle())) }
}
fn ok(s: OfxStatus, what: &str) -> Result<()> {
    ensure!(matches!(s, StatOK | StatReplyDefault), "{what} failed ({})", word(s));
    Ok(())
}
fn word(s: OfxStatus) -> &'static str {
    match s {
        StatFailed => "failed",
        StatErrFatal => "fatal error",
        StatErrUnknown => "unknown",
        StatErrMissingHostFeature => "it needs what Pounce does not have",
        StatErrUnsupported => "not supported",
        StatErrMemory => "out of memory",
        StatErrBadHandle => "bad handle",
        StatErrValue => "bad value",
        StatErrImageFormat => "it cannot work on such pictures",
        _ => "error",
    }
}
/// Loads a plug-in and describes it as everything that it can be in Pounce (or as `only`); each with its descriptor.
fn describe(b: &mut Bundle, p: &'static OfxPlugin, only: Option<Kind>) -> Result<Vec<(Plugin, &'static Effect)>> {
    // SAFETY: strings of the plug-in's own struct.
    let (api, id) = unsafe { (text(p.plugin_api), text(p.plugin_identifier)) };
    ensure!(api == ImageEffectPluginApi, "it is a plug-in of {api}, not an image effect");
    ensure!(p.api_version == 1, "it is of version {} of the API of image effects", p.api_version);
    if !b.loaded.contains(&id) {
        if let Some(set) = p.set_host {
            // SAFETY: the host lives as long as the process; the plug-in keeps a pointer to it.
            unsafe { set(&host().host as *const OfxHost as *mut OfxHost) }
        }
        ok(act(p, ActionLoad, std::ptr::null(), None, None), "loading")?;
        b.loaded.push(id.clone());
    }
    let desc = Props::boxed();
    desc.s("OfxPropType", "OfxTypeImageEffect").s("OfxPropLabel", &id).s("OfxPropShortLabel", "").s("OfxPropLongLabel", "").sn("OfxImageEffectPropSupportedContexts", &[]);
    desc.s("OfxImageEffectPluginPropGrouping", "").i("OfxImageEffectPluginPropSingleInstance", 0).s("OfxImageEffectPluginRenderThreadSafety", "OfxImageEffectRenderInstanceSafe");
    desc.i("OfxImageEffectPluginPropHostFrameThreading", 0).p("OfxImageEffectPluginPropOverlayInteractV1", std::ptr::null_mut()).p("OfxImageEffectPluginPropOverlayInteractV2", std::ptr::null_mut()).i("OfxImageEffectPropSupportsMultiResolution", 1);
    desc.i("OfxImageEffectPropSupportsTiles", 1).i("OfxImageEffectPropTemporalClipAccess", 0).sn("OfxImageEffectPropSupportedPixelDepths", &[]).i("OfxImageEffectPluginPropFieldRenderTwiceAlways", 1);
    desc.i("OfxImageEffectPropMultipleClipDepths", 0).i("OfxImageEffectPropSupportsMultipleClipPARs", 0).s("OfxImageEffectPropMetalRenderSupported", "false");
    desc.s("OfxImageEffectPropColourManagementStyle", ColourManagementNone).s("OfxPluginPropFilePath", &b.path.to_string_lossy()).s("OfxPropPluginDescription", "");
    desc.sn("OfxImageEffectPropClipPreferencesSlaveParam", &[]).s("OfxPropVersionLabel", "").iv("OfxPropVersion", &[p.version_major as i32, p.version_minor as i32]);
    let main = new_effect(desc);
    EFFECTS_MADE.lock().push(main as *const Effect as usize);
    ok(act(p, ActionDescribe, main as *const Effect as *const c_void, None, None), "describing")?;
    let said = main.props.get_sn("OfxImageEffectPropSupportedContexts");
    let first = |l: &[&str]| l.iter().find(|c| said.iter().any(|x| x == *c)).map(|c| c.to_string());
    let mut out: Vec<(Plugin, &'static Effect)> = vec![];
    for (kind, context) in [(Kind::Effect, first(&[ContextFilter, ContextGeneral])), (Kind::Transition, first(&[ContextTransition])), (Kind::Generator, first(&[ContextGenerator]))] {
        let Some(context) = context.filter(|_| only.is_none_or(|o| o == kind || o == Kind::Generator && kind == Kind::Effect)) else { continue };
        let d = Plugin { id: id.clone(), bundle: b.path.clone(), version: [p.version_major, p.version_minor], label: id.clone(), contexts: said.clone(), kind, context, ..Default::default() };
        let (d, ctx) = describe_as(p, main, d)?;
        // (one that is general and takes no picture may have said that it is a generator as well)
        if only.is_none_or(|o| o == d.kind) && !out.iter().any(|o| o.0.kind == d.kind) {
            out.push((d, ctx))
        }
    }
    ensure!(!out.is_empty(), "it works in none of the contexts that Pounce offers (a filter, general, a transition, a generator): it says {}", said.join(", "));
    Ok(out)
}
/// Describes a plug-in in its context.
fn describe_as(p: &'static OfxPlugin, main: &'static Effect, mut d: Plugin) -> Result<(Plugin, &'static Effect)> {
    let ctx = new_effect(copy_props(&main.props));
    EFFECTS_MADE.lock().push(ctx as *const Effect as usize);
    ctx.props.s("OfxImageEffectPropContext", &d.context);
    let inp = Props::boxed();
    inp.s("OfxImageEffectPropContext", &d.context);
    ok(act(p, ImageEffectActionDescribeInContext, ctx as *const Effect as *const c_void, Some(&inp), None), "describing in its context")?;
    let pr = &ctx.props;
    if let Some(l) = pr.get_s("OfxPropLabel").filter(|s| !s.is_empty()) {
        d.label = l
    }
    d.group = pr.get_s("OfxImageEffectPluginPropGrouping").unwrap_or_default();
    d.about = pr.get_s("OfxPropPluginDescription").unwrap_or_default();
    d.depths = pr.get_sn("OfxImageEffectPropSupportedPixelDepths");
    d.metal = pr.get_s("OfxImageEffectPropMetalRenderSupported").is_some_and(|s| s == "true");
    d.threads = pr.get_s("OfxImageEffectPluginRenderThreadSafety").unwrap_or_default();
    d.colour = pr.get_s("OfxImageEffectPropColourManagementStyle").filter(|s| s != ColourManagementNone).unwrap_or_default();
    d.slaves = pr.get_sn("OfxImageEffectPropClipPreferencesSlaveParam");
    d.overlay = match (pr.get_p("OfxImageEffectPluginPropOverlayInteractV2"), pr.get_p("OfxImageEffectPluginPropOverlayInteractV1")) {
        (0, 0) => Overlay::None,
        // (the second draws with the draw suite alone)
        (_, 0) => Overlay::Draws,
        _ if DRAWS.load(Ordering::Relaxed) => Overlay::Draws,
        _ => Overlay::OpenGl,
    };
    for (with, name) in [("OpenGL", "OfxImageEffectPropOpenGLRenderSupported"), ("OpenCL", "OfxImageEffectPropOpenCLRenderSupported"), ("CUDA", "OfxImageEffectPropCudaRenderSupported")] {
        if pr.get_s(name).is_some_and(|s| s == "needed") {
            d.problem = format!("it renders with {with} only, which Pounce does not offer")
        }
    }
    if pr.get_s("OfxImageEffectPropCPURenderSupported").is_some_and(|s| s == "false") && !d.metal && d.problem.is_empty() {
        d.problem = "it renders neither with Metal nor without a GPU".into()
    }
    if !d.depths.is_empty() && !d.depths.iter().any(|x| super::depth(x).is_some()) {
        d.problem = format!("it works on pictures of {} only; Pounce gives floats, halves and whole numbers of 16 and 8 bits", d.depths.join(", "))
    }
    let order = |n: &str| [SourceClip, SourceFromClip, SourceToClip].iter().position(|x| *x == n).unwrap_or(3);
    for c in ctx.clips.lock().iter() {
        let comps = c.props.get_sn("OfxImageEffectPropSupportedComponents");
        let optional = c.name != OutputClip && c.props.get_i("OfxImageClipPropOptional").unwrap_or(0) != 0;
        if !comps.iter().any(|x| x == ComponentRGBA) {
            // (one that it can do without is not given)
            if !optional {
                d.problem = format!("its picture {} is of {} only; Pounce gives RGBA", c.name, comps.join(", "))
            }
        } else if c.name != OutputClip {
            d.inputs.push((c.name.clone(), optional))
        }
    }
    d.inputs.sort_by_key(|i| (order(&i.0), i.1));
    // a picture of its own is a generator's
    if d.kind == Kind::Effect && d.inputs.is_empty() && d.problem.is_empty() {
        d.kind = Kind::Generator
    }
    let given = match d.kind {
        Kind::Effect => 2,
        Kind::Transition => 2,
        Kind::Generator => 0,
    };
    if let Some(n) = d.inputs.iter().skip(given).find(|c| !c.1) {
        d.problem = match d.kind {
            Kind::Effect => format!("it needs a third picture ({}); an effect is given two", n.0),
            Kind::Transition => format!("it needs a third picture ({}); a transition is given two", n.0),
            Kind::Generator => format!("it needs a picture ({}); a generator is given none", n.0),
        }
    }
    d.inputs.truncate(given);
    d.data = d.inputs.get(1).is_some_and(|i| ctx.clips.lock().iter().any(|c| c.name == i.0 && c.props.get_i("OfxImageClipPropIsMask") == Some(1)));
    d.params = ctx.params.list.lock().iter().map(|x| param(x)).collect();
    super::name_params(&mut d.params);
    fix_defaults(&mut d);
    Ok((d, ctx))
}
fn param(x: &ParamObj) -> Param {
    let p = &x.props;
    let double_type = p.get_s("OfxParamPropDoubleType").unwrap_or_default();
    // (a place or a size that begins as a share of the picture)
    let normalised = p.get_s("OfxParamPropDefaultCoordinateSystem").is_some_and(|s| s == "OfxParamCoordinatesNormalised") && super::SPATIAL.iter().any(|s| s.0 == double_type);
    let k = if normalised { 100.0 } else { 1.0 };
    // limits may be infinite ("there are none"), and what is said may be no number: none of that can be written down
    let nums = |id: &str, none: f64| -> Vec<f64> { p.get_dn(id).into_iter().map(|v| if v.is_nan() { none } else { (v * k).clamp(-f64::MAX, f64::MAX) }).collect() };
    let (min, max) = (nums("OfxParamPropMin", -f64::MAX), nums("OfxParamPropMax", f64::MAX));
    Param {
        name: x.name.clone(),
        ty: x.ty.clone(),
        label: p.get_s("OfxPropLabel").unwrap_or_default(),
        hint: p.get_s("OfxParamPropHint").unwrap_or_default(),
        def: nums("OfxParamPropDefault", 0.0),
        text: if matches!(x.ty.as_str(), ParamTypeString | ParamTypeCustom | ParamTypeStrChoice) { p.get_s("OfxParamPropDefault").unwrap_or_default() } else { String::new() },
        dmin: nums("OfxParamPropDisplayMin", -f64::MAX),
        dmax: nums("OfxParamPropDisplayMax", f64::MAX),
        min,
        max,
        choices: p.get_sn("OfxParamPropChoiceOption"),
        enums: p.get_sn("OfxParamPropChoiceEnum"),
        parent: p.get_s("OfxParamPropParent").unwrap_or_default(),
        secret: p.get_i("OfxParamPropSecret").unwrap_or(0) != 0,
        animates: p.get_i("OfxParamPropAnimates").unwrap_or(1) != 0,
        double_type,
        normalised,
        pid: String::new(),
    }
}
/// A string choice has names and what they are called, one for one; its default is one of them.
fn fix_defaults(d: &mut Plugin) {
    for p in d.params.iter_mut().filter(|p| p.ty == ParamTypeStrChoice) {
        if p.choices.len() != p.enums.len() {
            let l = if p.enums.is_empty() { &p.choices } else { &p.enums }.clone();
            (p.enums, p.choices) = (l.clone(), l)
        }
        let i = p.enums.iter().position(|e| *e == p.text).unwrap_or(0);
        p.text = p.enums.get(i).cloned().unwrap_or_default();
        p.def = vec![i as f64]
    }
}

// ------------------------------------------------------------------ an instance
struct Live {
    plugin: &'static OfxPlugin,
    about: Plugin,
    inst: &'static Effect,
    desc: &'static Effect,
    interact: Option<&'static Interact>,
}
fn make_instance(p: &'static OfxPlugin, ctx: &'static Effect, d: &Plugin, a: &Value) -> Result<&'static Effect> {
    let (w, h) = (a["w"].as_f64().unwrap_or(1920.0), a["h"].as_f64().unwrap_or(1080.0));
    let rate = a["rate"].as_f64().unwrap_or(25.0);
    let frames = a["frames"].as_f64().unwrap_or(1.0).max(1.0);
    let inst = new_effect(copy_props(&ctx.props));
    EFFECTS_MADE.lock().push(inst as *const Effect as usize);
    inst.props
        .s("OfxPropType", "OfxTypeImageEffectInstance")
        .s("OfxImageEffectPropContext", &d.context)
        .i("OfxPropIsInteractive", 1)
        .dn("OfxImageEffectPropProjectSize", &[w, h])
        .dn("OfxImageEffectPropProjectExtent", &[w, h])
        .dn("OfxImageEffectPropProjectOffset", &[0.0, 0.0])
        .d("OfxImageEffectPropPixelAspectRatio", 1.0)
        .d("OfxImageEffectInstancePropEffectDuration", frames)
        .d("OfxImageEffectPropFrameRate", rate)
        .i("OfxImageEffectInstancePropSequentialRender", 0)
        .p("OfxPropInstanceData", std::ptr::null_mut())
        .s("OfxImageEffectPropColourManagementConfig", ConfigIdentifier)
        .s("OfxImageEffectPropDisplayColourspace", "srgb_display")
        .s("OfxImageEffectPropColourManagementStyle", if d.colour.is_empty() { ColourManagementNone } else { ColourManagementCore });
    for x in ctx.params.list.lock().iter() {
        let props = copy_props(&x.props);
        props.s("OfxPropType", "OfxTypeParameterInstance").i("OfxParamPropIsAnimating", 0).i("OfxParamPropIsAutoKeying", 0);
        inst.params.list.lock().push(Box::new(ParamObj { name: x.name.clone(), ty: x.ty.clone(), props, owner: &*inst.params }));
    }
    let depth = super::DEPTHS.iter().map(|x| x.0).find(|x| d.depths.is_empty() || d.depths.iter().any(|y| y == x)).unwrap_or(BitDepthFloat);
    // (the second picture of an effect is there when a person chose one)
    let given = if d.kind == Kind::Effect && !a["second"].as_bool().unwrap_or(false) { 1 } else { d.inputs.len() };
    for c in ctx.clips.lock().iter() {
        let props = copy_props(&c.props);
        let connected = c.name == OutputClip || d.inputs.iter().take(given).any(|i| i.0 == c.name);
        props
            .s("OfxImageEffectPropPixelDepth", depth)
            .s("OfxImageEffectPropComponents", ComponentRGBA)
            .s("OfxImageClipPropUnmappedPixelDepth", depth)
            .s("OfxImageClipPropUnmappedComponents", ComponentRGBA)
            .s("OfxImageEffectPropPreMultiplication", PreMultiplied)
            .d("OfxImagePropPixelAspectRatio", 1.0)
            .d("OfxImageEffectPropFrameRate", rate)
            .dn("OfxImageEffectPropFrameRange", &[0.0, frames])
            .s("OfxImageClipPropFieldOrder", FieldNone)
            .i("OfxImageClipPropConnected", connected as i32)
            .dn("OfxImageEffectPropUnmappedFrameRange", &[0.0, frames])
            .d("OfxImageEffectPropUnmappedFrameRate", rate)
            .i("OfxImageClipPropContinuousSamples", 0);
        inst.clips.lock().push(Box::new(Clip { name: c.name.clone(), props, effect: inst }));
    }
    let plugin = Arc::new(d.clone());
    let schema = super::table(d).context("no table")?;
    let set: ParamSet = a.get("set").filter(|s| !s.is_null()).map(|s| serde_json::from_value(s.clone())).transpose().context("the parameters of the plug-in")?.unwrap_or_default();
    inst.state.lock().values = Some(Values { plugin, schema, base: set.clone(), set, rate, size: [w, h], from: 0.0, now: a["frame"].as_f64().unwrap_or(0.0), progress: 0.0, changes: vec![], answers: vec![], fresh: vec![], strings: Default::default() });
    ok(act(p, ActionCreateInstance, inst as *const Effect as *const c_void, None, None), "making an instance")?;
    Ok(inst)
}
/// The clips of an instance that have pictures, `Output` last.
fn connected(l: &Live) -> Vec<String> {
    let mut v: Vec<String> = l.about.inputs.iter().map(|i| i.0.clone()).collect();
    v.push(OutputClip.into());
    let on = |n: &String| l.inst.clips.lock().iter().any(|c| c.name == *n && c.props.get_i("OfxImageClipPropConnected") == Some(1));
    v.retain(on);
    v
}
/// The colourspaces that the plug-in prefers for its picture, and the depth of each (GetClipPreferences).
fn preferences(l: &Live) -> Result<Value> {
    let out = Props::boxed();
    for c in l.inst.clips.lock().iter() {
        let d = c.props.get_s("OfxImageEffectPropPixelDepth").unwrap_or_default();
        out.s(&format!("OfxImageClipPropComponents_{}", c.name), ComponentRGBA).s(&format!("OfxImageClipPropDepth_{}", c.name), &d).d(&format!("OfxImagePropPixelAspectRatio_{}", c.name), 1.0);
        out.sn(&format!("OfxImageClipPropPreferredColourspaces_{}", c.name), &[]);
    }
    let rate = l.inst.props.get_d("OfxImageEffectPropFrameRate").unwrap_or(25.0);
    out.d("OfxImageEffectPropFrameRate", rate).s("OfxImageClipPropFieldOrder", FieldNone).s("OfxImageEffectPropPreMultiplication", PreMultiplied).i("OfxImageClipPropContinuousSamples", 0).i("OfxImageEffectFrameVarying", 0);
    ok(act(l.plugin, ImageEffectActionGetClipPreferences, l.inst as *const Effect as *const c_void, None, Some(&out)), "clip preferences")?;
    let names = connected(l);
    let mut depths = vec![];
    for n in &names {
        let comps = out.get_s(&format!("OfxImageClipPropComponents_{n}")).unwrap_or_default();
        ensure!(comps == ComponentRGBA, "its picture {n} is of {comps}; Pounce gives RGBA");
        let d = out.get_s(&format!("OfxImageClipPropDepth_{n}")).unwrap_or_default();
        ensure!(super::depth(&d).is_some(), "its picture {n} is of {d}; Pounce has none like it");
        l.inst.clips.lock().iter().filter(|c| c.name == *n).for_each(|c| drop(c.props.s("OfxImageEffectPropPixelDepth", &d)));
        depths.push(json!([n, d]))
    }
    let preferred = names.first().map(|n| out.get_sn(&format!("OfxImageClipPropPreferredColourspaces_{n}"))).unwrap_or_default();
    let alpha = out.get_s("OfxImageEffectPropPreMultiplication").unwrap_or_default();
    l.inst.clips.lock().iter().filter(|c| c.name == OutputClip).for_each(|c| _ = c.props.s("OfxImageEffectPropPreMultiplication", &alpha));
    Ok(json!({"preferred": preferred, "depths": depths, "alpha": alpha}))
}
/// Tells the plug-in the space of its pictures, asks for that of what it makes.
fn colourspaces(l: &Live, source: &str) -> Result<String> {
    for c in l.inst.clips.lock().iter().filter(|c| c.name != OutputClip) {
        c.props.s("OfxImageClipPropColourspace", source);
    }
    let inp = Props::boxed();
    inp.sn("OfxImageClipPropPreferredColourspaces", &[source]);
    let out = Props::boxed();
    out.s("OfxImageClipPropColourspace", "");
    let s = act(l.plugin, ImageEffectActionGetOutputColourspace, l.inst as *const Effect as *const c_void, Some(&inp), Some(&out));
    ok(s, "the space of its output")?;
    let o = out.get_s("OfxImageClipPropColourspace").filter(|o| s == StatOK && !o.is_empty()).unwrap_or_else(|| source.to_string());
    let o = match o.strip_prefix("OfxColourspace_") {
        Some(f) if l.about.inputs.iter().any(|i| i.0 == f) => source.to_string(),
        _ => o,
    };
    for c in l.inst.clips.lock().iter().filter(|c| c.name == OutputClip) {
        c.props.s("OfxImageClipPropColourspace", &o);
    }
    Ok(o)
}
/// Renders. The name of a clip: the plug-in leaves that picture as it is here (it is not asked to render).
fn render(l: &Live, a: &Value) -> Result<Option<String>> {
    let t = a["frame"].as_f64().unwrap_or(0.0);
    let k = a["scale"].as_f64().filter(|k| *k > 0.0).unwrap_or(1.0);
    let (w, h, metal) = {
        let st = l.inst.state.lock();
        let f = st.frame.as_ref().context("no pictures were given")?;
        (f.w as i32, f.h as i32, f.metal)
    };
    let inp = Props::boxed();
    inp.d("OfxPropTime", t)
        .s("OfxImageEffectPropFieldToRender", FieldNone)
        .iv("OfxImageEffectPropRenderWindow", &[0, 0, w, h])
        .dn("OfxImageEffectPropRenderScale", &[k, k])
        .i("OfxImageEffectPropSequentialRenderStatus", 0)
        .i("OfxImageEffectPropInteractiveRenderStatus", 1)
        .i("OfxImageEffectPropRenderQualityDraft", 0)
        .i("OfxImageEffectPropMetalEnabled", metal as i32)
        .i("OfxImageEffectPropOpenGLEnabled", 0)
        .i("OfxImageEffectPropCudaEnabled", 0)
        .p("OfxImageEffectPropMetalCommandQueue", if metal { pn_gpu::gpu().main.metal() } else { std::ptr::null_mut() });
    let seq = Props::boxed();
    seq.dn("OfxImageEffectPropFrameRange", &[t, t])
        .d("OfxImageEffectPropFrameStep", 1.0)
        .i("OfxPropIsInteractive", 1)
        .dn("OfxImageEffectPropRenderScale", &[k, k])
        .i("OfxImageEffectPropSequentialRenderStatus", 0)
        .i("OfxImageEffectPropInteractiveRenderStatus", 1)
        .i("OfxImageEffectPropMetalEnabled", metal as i32)
        .p("OfxImageEffectPropMetalCommandQueue", if metal { pn_gpu::gpu().main.metal() } else { std::ptr::null_mut() });
    let me = l.inst as *const Effect as *const c_void;
    // what does nothing here says so, and is not asked to render
    let same = Props::boxed();
    same.d("OfxPropTime", t).s("OfxImageEffectPropFieldToRender", FieldNone).iv("OfxImageEffectPropRenderWindow", &[0, 0, w, h]).dn("OfxImageEffectPropRenderScale", &[k, k]);
    let said = Props::boxed();
    said.s("OfxPropName", "").d("OfxPropTime", t);
    if act(l.plugin, ImageEffectActionIsIdentity, me, Some(&same), Some(&said)) == StatOK
        && let Some(n) = said.get_s("OfxPropName").filter(|n| l.about.inputs.iter().any(|i| i.0 == *n))
    {
        return Ok(Some(n));
    }
    ok(act(l.plugin, ImageEffectActionBeginSequenceRender, me, Some(&seq), None), "beginning to render")?;
    let r = act(l.plugin, ImageEffectActionRender, me, Some(&inp), None);
    let _ = act(l.plugin, ImageEffectActionEndSequenceRender, me, Some(&seq), None);
    if metal {
        // what the plug-in queued is done when what comes after it on the same queue is
        pn_gpu::gpu().main.cmd("ofx.after").commit().wait()?;
    }
    ok(r, "rendering").map(|()| None)
}
/// The entry point of its overlay: of version 2 (the draw suite alone), or 1.
fn overlay_entry(l: &Live) -> usize {
    match l.desc.props.get_p("OfxImageEffectPluginPropOverlayInteractV2") {
        0 => l.desc.props.get_p("OfxImageEffectPluginPropOverlayInteractV1"),
        e => e,
    }
}
fn interact(l: &mut Live) -> Result<&'static Interact> {
    if let Some(i) = l.interact {
        return Ok(i);
    }
    let entry = overlay_entry(l);
    ensure!(entry != 0, "it draws nothing over the viewer");
    ensure!(l.desc.props.get_p("OfxImageEffectPluginPropOverlayInteractV2") != 0 || DRAWS.load(Ordering::Relaxed), "it draws over the viewer with OpenGL, which Pounce does not offer");
    // SAFETY: the property holds the plug-in's entry point of its overlay (ofxImageEffect.h: OfxPluginEntryPoint).
    let main: Entry = unsafe { std::mem::transmute::<usize, Entry>(entry) };
    let desc: &'static Interact = Box::leak(Box::new(Interact { props: Props::boxed() }));
    desc.props.i("OfxInteractPropHasAlpha", 1).i("OfxInteractPropBitDepth", 8).sn("OfxInteractPropSlaveToParam", &[]);
    let call = |action: &str, h: *const c_void, inp: Option<&Props>| {
        let a = cstr(action);
        // SAFETY: the plug-in's entry point of its overlay, with handles that live.
        unsafe { main(a.as_ptr(), h, inp.map_or(std::ptr::null_mut(), |x| x.handle()), std::ptr::null_mut()) }
    };
    ok(call(ActionDescribe, desc as *const Interact as *const c_void, None), "describing its overlay")?;
    let inst: &'static Interact = Box::leak(Box::new(Interact { props: copy_props(&desc.props) }));
    inst.props.p("OfxPropEffectInstance", l.inst as *const Effect as *mut c_void).p("OfxPropInstanceData", std::ptr::null_mut()).dn("OfxInteractPropPixelScale", &[1.0, 1.0]);
    inst.props.dn("OfxInteractPropBackgroundColour", &[0.0, 0.0, 0.0]).dn("OfxInteractPropSuggestedColour", &[1.0, 1.0, 1.0]).iv("OfxInteractPropViewportSize", &[1920, 1080]);
    ok(call(ActionCreateInstance, inst as *const Interact as *const c_void, None), "opening its overlay")?;
    l.interact = Some(inst);
    Ok(inst)
}
/// Draws the overlay, or gives it the pen; returns what was drawn and whether the pen was taken.
fn overlay(l: &mut Live, a: &Value) -> Result<(Vec<Prim>, bool)> {
    let i = interact(l)?;
    let entry = overlay_entry(l);
    // SAFETY: as in `interact`.
    let main: Entry = unsafe { std::mem::transmute::<usize, Entry>(entry) };
    let t = a["frame"].as_f64().unwrap_or(0.0);
    let px = a["pixel"].as_f64().unwrap_or(1.0);
    let inp = Props::boxed();
    *PEN.lock() = Some(Pen { colour: [1.0; 4], width: 1.0, ..Default::default() });
    let pen = &PEN as *const Mutex<Option<Pen>> as *mut c_void;
    inp.p("OfxPropEffectInstance", l.inst as *const Effect as *mut c_void)
        .d("OfxPropTime", t)
        .dn("OfxImageEffectPropRenderScale", &[1.0, 1.0])
        .dn("OfxInteractPropBackgroundColour", &[0.0, 0.0, 0.0])
        .dn("OfxInteractPropPixelScale", &[px, px])
        .p("OfxInteractPropDrawContext", pen);
    i.props.p("OfxInteractPropDrawContext", pen).dn("OfxInteractPropPixelScale", &[px, px]);
    let (action, pen_at) = match a["phase"].as_str() {
        None => (InteractActionDraw, None),
        Some("down") => (InteractActionPenDown, Some(())),
        Some("move") => (InteractActionPenMotion, Some(())),
        Some("up") => (InteractActionPenUp, Some(())),
        Some(x) => bail!("no phase {x} of a pen: down, move, up"),
    };
    if pen_at.is_some() {
        let p = a["at"].as_array().map(|v| v.iter().filter_map(Value::as_f64).collect::<Vec<_>>()).unwrap_or_default();
        ensure!(p.len() == 2, "at: [x, y] in pixels of the picture, y up");
        inp.dn("OfxInteractPropPenPosition", &p).iv("OfxInteractPropPenViewportPosition", &[p[0] as i32, p[1] as i32]).d("OfxInteractPropPenPressure", 1.0);
    }
    let a2 = cstr(action);
    // SAFETY: the entry of the overlay, an interact and arguments that live through the call.
    let s = unsafe { main(a2.as_ptr(), i as *const Interact as *const c_void, inp.handle(), std::ptr::null_mut()) };
    let taken = s == StatOK;
    if pen_at.is_none() {
        ok(s, "drawing its overlay")?;
    } else {
        ensure!(matches!(s, StatOK | StatReplyDefault | StatFailed), "the pen: {}", word(s));
    }
    let prims = PEN.lock().take().map_or(vec![], |p| p.prims);
    Ok((prims, taken))
}

// ------------------------------------------------------------------ serving
struct Served {
    bundle: Option<Bundle>,
    live: Option<Live>,
}
/// Takes over the parameters as the project has them, and tells the plug-in of each that is another one for it. What it sets in answer to what the project
/// changed stands until it is asked for (`answers`); where it is not asked for now, the parameters are in the end as the project has them. `pressed`: a button.
/// Returns whether the plug-in may want other pictures now.
fn values_from(l: &Live, a: &Value, answers: bool, pressed: Option<String>) -> Result<bool> {
    let new: Option<ParamSet> = a.get("set").filter(|s| !s.is_null()).map(|s| serde_json::from_value(s.clone())).transpose().context("the parameters of the plug-in")?;
    let with = |f: &mut dyn FnMut(&mut Values)| -> Result<()> {
        f(l.inst.state.lock().values.as_mut().context("the plug-in has no instance yet")?);
        Ok(())
    };
    with(&mut |v| {
        v.now = a["frame"].as_f64().unwrap_or(v.now);
        v.progress = a["progress"].as_f64().unwrap_or(v.progress);
        v.changes.clear();
        v.fresh.clear()
    })?;
    let mut all = vec![];
    if let Some(new) = &new {
        // what it set itself and the project did not take is put back; what it sets to something else again and again stays as the project has it
        let mut back = |but: &[(String, String)], times: usize| -> Result<()> {
            for _ in 0..times {
                let mut names = vec![];
                with(&mut |v| names = others(v, &v.set, new))?;
                names.retain(|n| !but.contains(n));
                if names.is_empty() {
                    break;
                }
                for (name, pid) in names {
                    with(&mut |v| v.set.take(&pid, new))?;
                    tell(l, &name, "OfxChangeUserEdited")?;
                    all.push(name);
                    with(&mut |v| {
                        v.changes.clear();
                        v.fresh.clear()
                    })?
                }
            }
            Ok(())
        };
        let mut changed = vec![];
        with(&mut |v| changed = others(v, &v.base, new))?;
        back(&changed, 1)?;
        let mut told = vec![];
        for (name, pid) in changed {
            let mut has = false;
            with(&mut |v| {
                has = !others(v, &v.set, new).iter().any(|o| o.1 == pid);
                v.set.take(&pid, new);
                v.answers.retain(|c| c["pid"] != json!(pid))
            })?;
            // (an answer that the project took is no news)
            if !has {
                tell(l, &name, "OfxChangeUserEdited")?;
                told.push(name);
                told.extend(settle(l)?);
                with(&mut kept)?
            }
        }
        if !answers {
            back(&[], 4)?;
            with(&mut |v| v.set = new.clone())?
        }
        with(&mut |v| v.base = new.clone())?;
        all.extend(told)
    }
    if let Some(p) = pressed {
        tell(l, &p, "OfxChangeUserEdited")?;
        all.extend(settle(l)?);
        with(&mut kept)?
    }
    if answers {
        with(&mut |v| v.changes = std::mem::take(&mut v.answers))?
    }
    Ok(all.iter().any(|n| l.about.slaves.contains(n)))
}
/// What it set now is an answer that stands until it is asked for.
fn kept(v: &mut Values) {
    for c in std::mem::take(&mut v.changes) {
        v.answers.retain(|o| o["pid"] != c["pid"] || o.get("frame") != c.get("frame"));
        v.answers.push(c)
    }
}
/// The parameters whose value is another one in `new` than in `old`: name and id.
fn others(v: &Values, old: &ParamSet, new: &ParamSet) -> Vec<(String, String)> {
    let s = v.schema;
    let still = |p: &ParamSet, id: &str| !p.animated(id);
    let same = |id: &str| {
        let plain = || still(old, id) && still(new, id) && old.text(id) == new.text(id) && old.value(s, id, Time::ZERO) == new.value(s, id, Time::ZERO);
        old.is_off(id) == new.is_off(id) && old.find(id) == new.find(id) || plain()
    };
    v.plugin.params.iter().filter(|p| p.valued() && !same(&p.pid)).map(|p| (p.name.clone(), p.pid.clone())).collect()
}
/// Tells the plug-in that a parameter was changed.
fn tell(l: &Live, name: &str, reason: &str) -> Result<()> {
    let now = l.inst.state.lock().values.as_ref().map_or(0.0, |v| v.now);
    let me = l.inst as *const Effect as *const c_void;
    let why = Props::boxed();
    why.s("OfxPropChangeReason", reason);
    let inp = Props::boxed();
    inp.s("OfxPropType", "OfxTypeParameter").s("OfxPropName", name).s("OfxPropChangeReason", reason).d("OfxPropTime", now).dn("OfxImageEffectPropRenderScale", &[1.0, 1.0]);
    let _ = act(l.plugin, ActionBeginInstanceChanged, me, Some(&why), None);
    let r = act(l.plugin, ActionInstanceChanged, me, Some(&inp), None);
    let _ = act(l.plugin, ActionEndInstanceChanged, me, Some(&why), None);
    ok(r, "telling it of a change")
}
/// It hears as well of what it set itself, and may set more in answer (so often at the most).
fn settle(l: &Live) -> Result<Vec<String>> {
    let mut all = vec![];
    for _ in 0..8 {
        let fresh = l.inst.state.lock().values.as_mut().map(|v| std::mem::take(&mut v.fresh)).unwrap_or_default();
        if fresh.is_empty() {
            break;
        }
        for n in &fresh {
            tell(l, n, "OfxChangePluginEdited")?
        }
        all.extend(fresh)
    }
    Ok(all)
}
/// What happened besides the answer: messages, a persistent message, values that the plug-in set.
fn news(l: &Live, o: &mut Value) {
    let mut st = l.inst.state.lock();
    if !st.messages.is_empty() {
        o["messages"] = json!(std::mem::take(&mut st.messages))
    }
    if !st.persistent.is_empty() {
        o["persistent"] = json!(st.persistent)
    }
    if let Some(v) = st.values.as_mut().filter(|v| !v.changes.is_empty()) {
        o["changes"] = json!(std::mem::take(&mut v.changes))
    }
}
/// What it stands on is as long as this now.
fn lasts(l: &Live, frames: f64) {
    if l.inst.props.get_d("OfxImageEffectInstancePropEffectDuration") == Some(frames) {
        return;
    }
    l.inst.props.d("OfxImageEffectInstancePropEffectDuration", frames);
    for c in l.inst.clips.lock().iter() {
        c.props.dn("OfxImageEffectPropFrameRange", &[0.0, frames]).dn("OfxImageEffectPropUnmappedFrameRange", &[0.0, frames]);
    }
}
fn serve_one(s: &mut Served, a: &Value, fds: Vec<OwnedFd>) -> Result<Value> {
    let op = a["op"].as_str().unwrap_or("");
    if let (Some(l), Some(f)) = (&s.live, a["frames"].as_f64()) {
        lasts(l, f.max(1.0))
    }
    if let (Some(l), Some(f)) = (&s.live, a["from"].as_f64())
        && let Some(v) = l.inst.state.lock().values.as_mut()
    {
        v.from = f
    }
    match op {
        "describe" => {
            let path = PathBuf::from(a["bundle"].as_str().context("bundle")?);
            let mut b = open_bundle(&path)?;
            let mut out = vec![];
            for p in b.plugins.clone() {
                // SAFETY: the plug-in's own string.
                let id = unsafe { text(p.plugin_identifier) };
                match describe(&mut b, p, None) {
                    Ok(l) => out.extend(l.into_iter().map(|d| d.0)),
                    Err(e) => out.push(Plugin { id, bundle: path.clone(), problem: format!("{e:#}"), ..Default::default() }),
                }
            }
            s.bundle = Some(b);
            Ok(json!({"plugins": out}))
        }
        "open" => {
            ensure!(s.live.is_none(), "this helper has its instance already");
            let path = PathBuf::from(a["bundle"].as_str().context("bundle")?);
            let id = a["id"].as_str().context("id")?;
            let mut b = open_bundle(&path)?;
            let p = *b.plugins.iter().find(|p| unsafe { text(p.plugin_identifier) } == id).with_context(|| format!("{} has no plug-in {id}", path.display()))?;
            let kind: Kind = serde_json::from_value(a["kind"].clone()).unwrap_or_default();
            let (d, ctx) = describe(&mut b, p, Some(kind))?.into_iter().next().with_context(|| format!("the plug-in cannot be used as a {}", kind.word()))?;
            ensure!(d.problem.is_empty(), "{}", d.problem);
            let inst = make_instance(p, ctx, &d, a)?;
            let live = Live { plugin: p, about: d, inst, desc: ctx, interact: None };
            let mut o = json!({"plugin": live.about, "wants": preferences(&live)?});
            news(&live, &mut o);
            s.bundle = Some(b);
            s.live = Some(live);
            Ok(o)
        }
        "colour" => {
            let l = s.live.as_ref().context("the plug-in has no instance yet")?;
            let out = colourspaces(l, a["source"].as_str().unwrap_or(""))?;
            Ok(json!({"output": out}))
        }
        "buffers" => {
            let l = s.live.as_ref().context("the plug-in has no instance yet")?;
            let list = a["pictures"].as_array().context("pictures")?;
            ensure!(fds.len() == list.len(), "{} pieces of shared memory for {} pictures", fds.len(), list.len());
            let h = a["h"].as_u64().context("h")? as u32;
            let mut pics = vec![];
            for (p, fd) in list.iter().zip(fds) {
                let (len, row) = (p["len"].as_u64().context("len")? as usize, p["row"].as_u64().context("row")? as usize);
                ensure!(row * h as usize <= len, "a picture of {h} rows does not fit");
                pics.push(Pic { clip: p["clip"].as_str().context("clip")?.into(), mem: Shared::open(fd, len)?, row, depth: p["depth"].as_str().context("depth")?.into() })
            }
            let f = Frame { pics, w: a["w"].as_u64().context("w")? as u32, h, metal: a["metal"].as_bool().unwrap_or(false), scale: 1.0, at: None };
            l.inst.state.lock().frame = Some(f);
            Ok(json!({"ok": true}))
        }
        "render" => {
            let l = s.live.as_ref().context("the plug-in has no instance yet")?;
            values_from(l, a, false, None)?;
            if let Some(f) = l.inst.state.lock().frame.as_mut() {
                f.metal = a["metal"].as_bool().unwrap_or(f.metal);
                f.scale = a["scale"].as_f64().filter(|k| *k > 0.0).unwrap_or(1.0);
                f.at = Some(a["frame"].as_f64().unwrap_or(0.0))
            }
            let r = render(l, a);
            if let Some(f) = l.inst.state.lock().frame.as_mut() {
                f.at = None
            }
            let mut o = json!({"ok": true});
            news(l, &mut o);
            match r {
                Ok(same) => {
                    o["identity"] = json!(same);
                    Ok(o)
                }
                Err(e) => {
                    let said = o["persistent"].as_str().or(o["messages"].as_array().and_then(|m| m.last()).and_then(Value::as_str)).map(|s| format!(": {s}")).unwrap_or_default();
                    bail!("{e:#}{said}")
                }
            }
        }
        // the parameters are others now, or a button was pressed: what it sets in answer is told where it is asked for
        "hear" => {
            let l = s.live.as_ref().context("the plug-in has no instance yet")?;
            let pressed = match a["press"].as_str() {
                Some(pid) => Some(l.about.param(pid).with_context(|| format!("the plug-in has no parameter {pid}"))?.name.clone()),
                None => None,
            };
            let again = values_from(l, a, a["answer"].as_bool().unwrap_or(false), pressed)?;
            if a["forget"].as_bool() == Some(true)
                && let Some(v) = l.inst.state.lock().values.as_mut()
            {
                v.answers.clear()
            }
            let mut o = json!({"ok": true});
            if again {
                o["wants"] = preferences(l)?
            }
            news(l, &mut o);
            Ok(o)
        }
        "draw" | "pen" => {
            let l = s.live.as_mut().context("the plug-in has no instance yet")?;
            values_from(l, a, false, None)?;
            let (prims, taken) = overlay(l, a)?;
            settle(l)?;
            let mut o = json!({"prims": prims, "taken": taken});
            news(l, &mut o);
            Ok(o)
        }
        _ => bail!("the helper has no op {op}"),
    }
}
/// A helper whose application is gone, or does not want it any more, ends: also when a plug-in hangs in it and does not listen to signals.
fn end_with_parent(s: &UnixStream) -> Result<()> {
    use std::os::fd::AsRawFd;
    let (parent, s) = (std::os::unix::process::parent_id(), s.try_clone()?);
    let gone = move || {
        let mut p = libc::pollfd { fd: s.as_raw_fd(), events: 0, revents: 0 };
        // SAFETY: one descriptor that this thread owns.
        unsafe { libc::poll(&mut p, 1, 1000) };
        p.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0 || parent > 1 && std::os::unix::process::parent_id() != parent
    };
    std::thread::Builder::new().name("parent".into()).spawn(move || {
        while !gone() {}
        // SAFETY: ends this process at once; no plug-in is asked to clean up.
        unsafe { libc::_exit(0) }
    })?;
    Ok(())
}
/// Standard input as a file of its own, which no program that a plug-in starts inherits.
fn take_stdin() -> Result<OwnedFd> {
    use std::os::fd::AsRawFd;
    let own = std::io::stdin().as_fd().try_clone_to_owned().context("standard input")?;
    let none = std::fs::File::open("/dev/null")?;
    // SAFETY: two open descriptors; the first is duplicated onto the second, which stays open.
    ensure!(unsafe { libc::dup2(none.as_raw_fd(), 0) } == 0, "standard input cannot be taken");
    Ok(own)
}
/// The socket to the Pounce that started this helper, which ends with it.
pub(crate) fn socket() -> Result<UnixStream> {
    let s = UnixStream::from(take_stdin()?);
    s.set_read_timeout(None).context("this program is started by Pounce, not by hand")?;
    end_with_parent(&s)?;
    Ok(s)
}
/// Serves until the other side is gone.
pub fn run() -> Result<()> {
    // (the same program hosts plug-ins of video cards)
    if let Some(r) = crate::allowed::hosted() {
        return r;
    }
    let mut s = socket()?;
    host();
    let mut served = Served { bundle: None, live: None };
    loop {
        let (a, fds) = match wire::receive(&mut s) {
            Ok(x) => x,
            Err(_) => return Ok(()),
        };
        let r = pn_gpu::autorelease(|| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| serve_one(&mut served, &a, fds))));
        let o = match r {
            Ok(Ok(o)) => o,
            Ok(Err(e)) => json!({"error": format!("{e:#}")}),
            Err(_) => json!({"error": "the helper failed"}),
        };
        if wire::send(&mut s, &o, &[]).is_err() {
            return Ok(());
        }
    }
}
