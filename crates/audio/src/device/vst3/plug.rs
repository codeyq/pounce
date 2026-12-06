//! A VST 3 module (a bundle) and one plug-in of it: loading, the classes of its factory, component and controller, buses, parameters,
//! processing, state, programs. Used by the helper process only (`crate::vst3::host`).
use super::com::{self, *};
use super::host::{self, Changes, Edit, Events, Handler, Host, Own};
use crate::device::unit::UnitParam;
use pn_base::{Context, Result, bail, ensure};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::sync::Arc;
use std::sync::atomic::Ordering::*;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFURLCreateFromFileSystemRepresentation(alloc: *const c_void, buf: *const u8, len: isize, dir: u8) -> *mut c_void;
    fn CFBundleCreate(alloc: *const c_void, url: *const c_void) -> *mut c_void;
    fn CFBundleLoadExecutable(b: *mut c_void) -> u8;
    fn CFBundleGetFunctionPointerForName(b: *mut c_void, name: *const c_void) -> *mut c_void;
    fn CFStringCreateWithBytes(alloc: *const c_void, b: *const u8, n: isize, encoding: u32, external: u8) -> *const c_void;
    fn CFRelease(p: *const c_void);
}
const UTF8: u32 = 0x0800_0100;

/// An object of the plug-in, with the table `V`; one reference of ours.
struct Com<V> {
    p: *mut c_void,
    _v: std::marker::PhantomData<V>,
}
impl<V> Com<V> {
    /// Takes a reference that was given to us.
    fn take(p: *mut c_void) -> Option<Com<V>> {
        // (made only when it is one: a Com of nothing would be released when it goes)
        (!p.is_null()).then(|| Com { p, _v: std::marker::PhantomData })
    }
    fn vt(&self) -> &V {
        // SAFETY: an object of the plug-in begins with its table, which is of type V (it was asked for by V's id).
        unsafe { &**self.p.cast::<*const V>() }
    }
    fn unknown(&self) -> &Unknown {
        // SAFETY: every table begins with the three methods of FUnknown.
        unsafe { &**self.p.cast::<*const Unknown>() }
    }
    /// Another interface of the same object.
    fn query<W>(&self, iid: &Tuid) -> Option<Com<W>> {
        let mut out = null_mut();
        // SAFETY: the object's own queryInterface with a 16-byte id and a place for the answer.
        let r = unsafe { (self.unknown().query)(self.p, iid, &mut out) };
        if r == OK { Com::take(out) } else { None }
    }
}
impl<V> Drop for Com<V> {
    fn drop(&mut self) {
        // SAFETY: we hold one reference.
        unsafe { (self.unknown().release)(self.p) };
    }
}
// SAFETY: the plug-in's objects are used by one thread at a time (the helper serialises them).
unsafe impl<V> Send for Com<V> {}

/// A loaded bundle and its factory. Ending it calls `bundleExit`.
pub struct Module {
    bundle: *mut c_void,
    factory: Option<Com<Factory>>,
    pub path: PathBuf,
}
// SAFETY: the factory may be asked from any thread (the SDK's own hosts do).
unsafe impl Send for Module {}
unsafe impl Sync for Module {}
fn function(bundle: *mut c_void, name: &str) -> *mut c_void {
    // SAFETY: a CFString made and released here; the bundle is loaded.
    unsafe {
        let s = CFStringCreateWithBytes(std::ptr::null(), name.as_ptr(), name.len() as isize, UTF8, 0);
        if s.is_null() {
            return null_mut();
        }
        let f = CFBundleGetFunctionPointerForName(bundle, s);
        CFRelease(s);
        f
    }
}
impl Module {
    pub fn load(path: &Path) -> Result<Arc<Module>> {
        let bytes = path.as_os_str().as_encoded_bytes();
        // SAFETY: CoreFoundation with a path of its length; what is created is released by `Drop` (or here, when it fails).
        unsafe {
            let url = CFURLCreateFromFileSystemRepresentation(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize, 1);
            ensure!(!url.is_null(), "{} is no path", path.display());
            let bundle = CFBundleCreate(std::ptr::null(), url);
            CFRelease(url);
            ensure!(!bundle.is_null(), "{} is no bundle", path.display());
            let mut m = Module { bundle, factory: None, path: path.into() };
            ensure!(CFBundleLoadExecutable(bundle) != 0, "the code of {} does not load", path.display());
            let entry = function(bundle, "bundleEntry");
            if !entry.is_null() {
                let entry: unsafe extern "C" fn(*mut c_void) -> bool = std::mem::transmute(entry);
                ensure!(entry(bundle), "the plug-in refused to start (bundleEntry)");
            }
            let get = function(bundle, "GetPluginFactory");
            ensure!(!get.is_null(), "{} has no GetPluginFactory: it is no VST 3 plug-in", path.display());
            let get: unsafe extern "C" fn() -> *mut c_void = std::mem::transmute(get);
            m.factory = Some(Com::take(get()).context("the plug-in has no factory")?);
            Ok(Arc::new(m))
        }
    }
    fn factory(&self) -> &Com<Factory> {
        self.factory.as_ref().expect("a module that loaded has its factory")
    }
    /// The classes of its factory (audio modules and their controllers).
    pub fn classes(&self) -> Vec<ClassEntry> {
        let f = self.factory();
        let two: Option<Com<Factory2>> = f.query(&PLUGIN_FACTORY2);
        let mut vendor = String::new();
        // SAFETY: plain structures that the factory fills in.
        unsafe {
            let mut fi: FactoryInfo = std::mem::zeroed();
            if (f.vt().factory_info)(f.p, &mut fi) == OK {
                vendor = text8(&fi.vendor);
            }
            let n = (f.vt().count)(f.p).clamp(0, 4096);
            (0..n)
                .filter_map(|i| {
                    if let Some(t) = &two {
                        let mut c: ClassInfo2 = std::mem::zeroed();
                        if (t.vt().class_info2)(t.p, i, &mut c) == OK {
                            return Some(ClassEntry {
                                cid: hex(&c.cid),
                                name: text8(&c.name),
                                category: text8(&c.category),
                                sub: text8(&c.sub),
                                vendor: Some(text8(&c.vendor)).filter(|v| !v.is_empty()).unwrap_or(vendor.clone()),
                                version: text8(&c.version),
                                sdk: text8(&c.sdk),
                            });
                        }
                    }
                    let mut c: ClassInfo = std::mem::zeroed();
                    ((f.vt().class_info)(f.p, i, &mut c) == OK).then(|| ClassEntry {
                        cid: hex(&c.cid),
                        name: text8(&c.name),
                        category: text8(&c.category),
                        sub: String::new(),
                        vendor: vendor.clone(),
                        version: String::new(),
                        sdk: String::new(),
                    })
                })
                .collect()
        }
    }
    fn create<V>(&self, cid: &Tuid, iid: &Tuid) -> Option<Com<V>> {
        let f = self.factory();
        let mut out = null_mut();
        // SAFETY: the factory's createInstance with two ids of 16 bytes.
        let r = unsafe { (f.vt().create)(f.p, cid, iid, &mut out) };
        if r == OK { Com::take(out) } else { None }
    }
}
impl Drop for Module {
    fn drop(&mut self) {
        self.factory = None;
        // SAFETY: the bundle was loaded and entered; nothing of it is used any more.
        unsafe {
            let exit = function(self.bundle, "bundleExit");
            if !exit.is_null() {
                let exit: unsafe extern "C" fn() -> bool = std::mem::transmute(exit);
                exit();
            }
            CFRelease(self.bundle);
        }
    }
}
/// A class of a factory, as it says.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ClassEntry {
    pub cid: String,
    pub name: String,
    pub category: String,
    /// "Fx|Delay", "Instrument|Synth".
    pub sub: String,
    pub vendor: String,
    pub version: String,
    pub sdk: String,
}
/// What a factory's category of audio processors is called.
pub const AUDIO_MODULE: &str = "Audio Module Class";

/// How a parameter's normalized values are plain ones.
#[derive(Clone)]
enum Map {
    /// Plain values at 1024 evenly spaced normalized ones (rising or falling).
    Table(Vec<f64>),
    /// Steps 0..=n, each its own value.
    Steps(u32),
}
struct Param {
    info: UnitParam,
    flags: i32,
    map: Map,
}
impl Param {
    fn plain(&self, n: f64) -> f32 {
        // (what is no number is the lowest)
        let n = if n.is_nan() { 0.0 } else { n.clamp(0.0, 1.0) };
        match &self.map {
            Map::Steps(k) => (n * *k as f64).round() as f32,
            Map::Table(t) => {
                let x = n * (t.len() - 1) as f64;
                let i = (x.floor() as usize).min(t.len() - 2);
                (t[i] + (t[i + 1] - t[i]) * (x - i as f64)) as f32
            }
        }
    }
    fn normalized(&self, v: f32) -> f64 {
        let v = v as f64;
        match &self.map {
            Map::Steps(k) => (v.round().clamp(0.0, *k as f64)) / (*k).max(1) as f64,
            Map::Table(t) => {
                let rising = t[t.len() - 1] >= t[0];
                let at = |i: usize| if rising { t[i] } else { -t[i] };
                let v = if rising { v } else { -v };
                if v <= at(0) {
                    return 0.0;
                }
                if v >= at(t.len() - 1) {
                    return 1.0;
                }
                // the last point at or below
                let (mut lo, mut hi) = (0, t.len() - 1);
                while hi - lo > 1 {
                    let mid = (lo + hi) / 2;
                    if at(mid) <= v { lo = mid } else { hi = mid }
                }
                let span = at(hi) - at(lo);
                let f = if span > 0.0 { (v - at(lo)) / span } else { 0.0 };
                let n = (lo as f64 + f) / (t.len() - 1) as f64;
                // steps that are no list
                n.clamp(0.0, 1.0)
            }
        }
    }
}
/// Buffers of one direction: per bus, per channel.
struct Side {
    data: Vec<Vec<Vec<f32>>>,
    /// (what `buses` points to)
    _ptrs: Vec<Vec<*mut f32>>,
    buses: Vec<AudioBusBuffers>,
}
impl Side {
    fn new(channels: &[i32], max: usize) -> Side {
        let mut data: Vec<Vec<Vec<f32>>> =
            channels.iter().map(|c| (0..*c).map(|_| vec![0.0; max + crate::au::wire::MARGIN]).collect()).collect();
        let mut ptrs: Vec<Vec<*mut f32>> = data.iter_mut().map(|b| b.iter_mut().map(|c| c.as_mut_ptr()).collect()).collect();
        let buses = ptrs
            .iter_mut()
            .map(|p| AudioBusBuffers {
                channels: p.len() as i32,
                silence: 0,
                buffers: if p.is_empty() { null_mut() } else { p.as_mut_ptr() },
            })
            .collect();
        Side { data, _ptrs: ptrs, buses }
    }
}
/// One plug-in: its component (which processes) and its controller (parameters, window).
pub struct Plugin {
    // (in the order in which they go)
    view: Option<Com<PlugView>>,
    connected: Option<(Com<ConnectionPoint>, Com<ConnectionPoint>)>,
    controller: Option<Com<EditController>>,
    /// The controller is an object of its own (it is terminated by itself).
    apart: bool,
    processor: Com<AudioProcessor>,
    component: Com<Component>,
    handler: Own<Handler>,
    _host: Own<Host>,
    _module: Arc<Module>,
    params: Vec<Param>,
    programs: Vec<String>,
    program_param: Option<u32>,
    instrument: bool,
    /// Its second input of sound, and whether it is switched on.
    aux: Option<i32>,
    listens: bool,
    ins: Side,
    outs: Side,
    changes: Own<Changes>,
    reported: Own<Changes>,
    events: Own<Events>,
    context: Box<ProcessContext>,
    /// Values given to the controller that the processor is to have at its next block (normalized).
    pending: Vec<(u32, f64)>,
    /// Values the processor has, or said, that the controller is to have.
    mirror: Vec<(u32, f64)>,
    active: bool,
    processing: bool,
    rate: f64,
    max: usize,
    time: i64,
}
// SAFETY: one thread at a time uses it (the helper keeps it behind a lock).
unsafe impl Send for Plugin {}
fn ok(r: Res, what: &str) -> Result<()> {
    ensure!(r == OK, "{what}: the plug-in said {r}");
    Ok(())
}
impl Plugin {
    /// Opens the class `cid` (hexadecimal) of a bundle for stereo blocks of at most `max` frames.
    pub fn open(bundle: &Path, cid: &str, rate: f64, max: usize) -> Result<Plugin> {
        let module = Module::load(bundle)?;
        let tuid = com::unhex(cid).with_context(|| format!("'{cid}' is no class id"))?;
        let host = host::host();
        if let Some(f3) = module.factory().query::<Factory3>(&PLUGIN_FACTORY3) {
            // SAFETY: the host object lives as long as the plug-in.
            unsafe { (f3.vt().set_host_context)(f3.p, host.ptr()) };
        }
        let component: Com<Component> =
            module.create(&tuid, &COMPONENT).with_context(|| format!("{} has no class {cid}", bundle.display()))?;
        // SAFETY: the plug-in's own methods with live objects of ours; every call is checked where the SDK gives a result.
        unsafe {
            ok((component.vt().b.initialize)(component.p, host.ptr()), "initialising the plug-in")?;
        }
        let processor: Com<AudioProcessor> = match component.query(&AUDIO_PROCESSOR) {
            Some(p) => p,
            None => {
                // SAFETY: it was initialised.
                unsafe { (component.vt().b.terminate)(component.p) };
                bail!("the class {cid} processes no sound");
            }
        };
        let mut p = Plugin {
            view: None,
            connected: None,
            controller: None,
            apart: false,
            processor,
            component,
            handler: host::handler(),
            _host: host,
            _module: module.clone(),
            params: vec![],
            programs: vec![],
            program_param: None,
            instrument: false,
            aux: None,
            listens: false,
            ins: Side::new(&[], 0),
            outs: Side::new(&[], 0),
            changes: host::changes(16),
            reported: host::changes(64),
            events: host::events(),
            context: Box::default(),
            pending: vec![],
            mirror: vec![],
            active: false,
            processing: false,
            rate,
            max,
            time: 0,
        };
        p.controller_up(&module)?;
        p.buses()?;
        // SAFETY: as above.
        unsafe {
            ensure!((p.processor.vt().can_sample_size)(p.processor.p, SAMPLE32) == OK, "the plug-in processes no samples of 32 bits");
            let mut setup = ProcessSetup { mode: REALTIME, sample_size: SAMPLE32, max_block: max as i32, rate };
            ok((p.processor.vt().setup)(p.processor.p, &mut setup), "setting up the processing")?;
            ok((p.component.vt().set_active)(p.component.p, 1), "activating the plug-in")?;
        }
        p.active = true;
        p.read_params();
        p.read_programs();
        p.changes = host::changes(p.params.len() + 4);
        Ok(p)
    }
    fn controller_up(&mut self, module: &Module) -> Result<()> {
        let c: Option<Com<EditController>> = self.component.query(&EDIT_CONTROLLER);
        let c = match c {
            Some(c) => Some(c),
            None => {
                let mut ccid: Tuid = [0; 16];
                // SAFETY: a place of 16 bytes.
                let r = unsafe { (self.component.vt().controller_class)(self.component.p, &mut ccid) };
                let made: Option<Com<EditController>> =
                    if r == OK && ccid != [0; 16] { module.create(&ccid, &EDIT_CONTROLLER) } else { None };
                if let Some(c) = &made {
                    // SAFETY: a controller that was made for this host.
                    unsafe { ok((c.vt().b.initialize)(c.p, self._host.ptr()), "initialising the controller")? };
                    self.apart = true;
                }
                made
            }
        };
        let Some(c) = c else { return Ok(()) };
        if self.apart {
            let a: Option<Com<ConnectionPoint>> = self.component.query(&CONNECTION_POINT);
            let b: Option<Com<ConnectionPoint>> = c.query(&CONNECTION_POINT);
            if let (Some(a), Some(b)) = (a, b) {
                // SAFETY: two connection points of the same plug-in.
                unsafe {
                    (a.vt().connect)(a.p, b.p);
                    (b.vt().connect)(b.p, a.p);
                }
                self.connected = Some((a, b));
            }
        }
        // the controller hears what the component holds
        if let Ok(s) = self.component_state() {
            let st = host::stream(&s);
            // SAFETY: a stream of ours for the call.
            unsafe { (c.vt().set_component_state)(c.p, st.ptr()) };
        }
        // SAFETY: the handler lives as long as the plug-in (it is taken back before the controller ends).
        unsafe { (c.vt().set_handler)(c.p, self.handler.ptr()) };
        self.controller = Some(c);
        Ok(())
    }
    fn buses(&mut self) -> Result<()> {
        let (vt, p) = (self.component.vt(), self.component.p);
        // SAFETY: bus queries with plain structures; arrangements of 64 bits.
        unsafe {
            let count = |media, dir| (vt.bus_count)(p, media, dir).clamp(0, 64);
            let info = |dir, i| {
                let mut b: BusInfo = std::mem::zeroed();
                ((vt.bus_info)(p, AUDIO, dir, i, &mut b) == OK).then_some(b)
            };
            let (ni, no) = (count(AUDIO, INPUT), count(AUDIO, OUTPUT));
            ensure!(no > 0, "the plug-in has no output of sound");
            self.instrument = count(EVENTS, INPUT) > 0;
            let arr = |dir, i| {
                let mut a = 0u64;
                ((self.processor.vt().arrangement)(self.processor.p, dir, i, &mut a) == OK).then_some(a)
            };
            let mut ins: Vec<u64> = (0..ni).map(|i| arr(INPUT, i).unwrap_or(STEREO)).collect();
            let mut outs: Vec<u64> = (0..no).map(|i| arr(OUTPUT, i).unwrap_or(STEREO)).collect();
            let mut tried = false;
            for main in [STEREO, MONO] {
                if let Some(a) = ins.first_mut() {
                    *a = main
                }
                outs[0] = main;
                let pv = self.processor.vt();
                if (pv.set_arrangements)(self.processor.p, ins.as_mut_ptr(), ni, outs.as_mut_ptr(), no) == OK {
                    tried = true;
                    break;
                }
            }
            if !tried {
                // what it has itself
                ins = (0..ni).map(|i| arr(INPUT, i).unwrap_or(STEREO)).collect();
                outs = (0..no).map(|i| arr(OUTPUT, i).unwrap_or(STEREO)).collect();
            }
            let channels = |a: &[u64], dir| -> Vec<i32> {
                a.iter()
                    .enumerate()
                    .map(|(i, x)| info(dir, i as i32).map_or(x.count_ones() as i32, |b| b.channels.max(0)).min(64))
                    .collect()
            };
            let (ci, co) = (channels(&ins, INPUT), channels(&outs, OUTPUT));
            ensure!(co[0] > 0, "the main output of the plug-in has no channels");
            if ni > 0 {
                (vt.activate_bus)(p, AUDIO, INPUT, 0, 1);
            }
            (vt.activate_bus)(p, AUDIO, OUTPUT, 0, 1);
            if self.instrument {
                (vt.activate_bus)(p, EVENTS, INPUT, 0, 1);
            }
            // (the first input beside the main one: a side chain)
            self.aux = (1..ni).find(|i| ci[*i as usize] > 0 && info(INPUT, *i).is_some_and(|b| b.kind == AUX));
            self.ins = Side::new(&ci, self.max);
            self.outs = Side::new(&co, self.max);
        }
        Ok(())
    }
    fn controller(&self) -> Option<&Com<EditController>> {
        self.controller.as_ref()
    }
    fn read_params(&mut self) {
        let Some(c) = self.controller() else { return };
        let (vt, p) = (c.vt(), c.p);
        let (mut out, mut program) = (vec![], None);
        // SAFETY: the controller's parameters, with plain structures and buffers of 128 characters.
        unsafe {
            let n = (vt.param_count)(p).clamp(0, 16384);
            for i in 0..n {
                let mut info: ParameterInfo = std::mem::zeroed();
                if (vt.param_info)(p, i, &mut info) != OK || out.iter().any(|q: &Param| q.info.id == info.id) {
                    continue;
                }
                let id = info.id;
                let name = Some(text16(&info.title)).filter(|t| !t.is_empty()).unwrap_or_else(|| text16(&info.short));
                let steps = info.steps.max(0) as u32;
                let list = info.flags & IS_LIST != 0 || steps == 1;
                let (map, min, max, choices) = if steps > 0 && list && steps <= 256 {
                    let names = if steps > 1 {
                        (0..=steps)
                            .map(|k| {
                                let mut s = [0u16; 128];
                                (vt.string_by_value)(p, id, k as f64 / steps as f64, &mut s);
                                text16(&s)
                            })
                            .collect()
                    } else {
                        vec![]
                    };
                    (Map::Steps(steps), 0.0, steps as f32, names)
                } else {
                    let t: Vec<f64> = (0..=1024).map(|k| (vt.to_plain)(p, id, k as f64 / 1024.0)).collect();
                    let good =
                        t.iter().all(|v| v.is_finite()) && t[0] != t[1024] && t.windows(2).all(|w| (w[1] - w[0]) * (t[1024] - t[0]) >= 0.0);
                    let t = if good { t } else { (0..=1024).map(|k| k as f64 / 1024.0).collect() };
                    let (a, b) = (t[0].min(t[1024]) as f32, t[0].max(t[1024]) as f32);
                    (Map::Table(t), a, b, vec![])
                };
                let writable = info.flags & CAN_AUTOMATE != 0 && info.flags & (READ_ONLY | HIDDEN | PROGRAM_CHANGE | BYPASS) == 0;
                let mut q = Param {
                    info: UnitParam {
                        id,
                        name,
                        unit: text16(&info.units),
                        min,
                        max,
                        def: 0.0,
                        value: 0.0,
                        choices,
                        toggle: steps == 1,
                        writable,
                    },
                    flags: info.flags,
                    map,
                };
                q.info.def = q.plain(info.default);
                q.info.value = q.plain((vt.get_normalized)(p, id));
                if info.flags & PROGRAM_CHANGE != 0 && (info.unit == 0 || program.is_none()) {
                    program = Some(id);
                }
                out.push(q);
            }
        }
        self.params = out;
        self.program_param = program;
    }
    fn read_programs(&mut self) {
        let Some(c) = self.controller() else { return };
        let Some(u): Option<Com<UnitInfoVt>> = c.query(&UNIT_INFO) else { return };
        if self.program_param.is_none() {
            return;
        }
        // SAFETY: the controller's program lists, with plain structures.
        unsafe {
            let (vt, p) = (u.vt(), u.p);
            let mut list = None;
            for i in 0..(vt.unit_count)(p).clamp(0, 1024) {
                let mut ui: UnitInfo = std::mem::zeroed();
                if (vt.unit_info)(p, i, &mut ui) == OK && ui.id == 0 && ui.program_list != -1 {
                    list = Some(ui.program_list);
                }
            }
            let mut count = 0;
            for i in 0..(vt.list_count)(p).clamp(0, 1024) {
                let mut li: ProgramListInfo = std::mem::zeroed();
                if (vt.list_info)(p, i, &mut li) == OK && (list.is_none() || list == Some(li.id)) {
                    list = Some(li.id);
                    count = li.count.clamp(0, 4096);
                    break;
                }
            }
            let Some(list) = list else { return };
            self.programs = (0..count)
                .map(|k| {
                    let mut s = [0u16; 128];
                    (vt.program_name)(p, list, k, &mut s);
                    text16(&s)
                })
                .collect();
        }
    }
    pub fn params(&self) -> Vec<UnitParam> {
        self.params.iter().map(|p| p.info.clone()).collect()
    }
    pub fn programs(&self) -> &[String] {
        &self.programs
    }
    /// It takes notes (an instrument).
    pub fn instrument(&self) -> bool {
        self.instrument
    }
    /// It has an input for the sound of another track.
    pub fn keyed(&self) -> bool {
        self.aux.is_some()
    }
    /// Switches that input on: buses are switched while the plug-in rests.
    fn listen(&mut self) {
        let Some(i) = self.aux.filter(|_| !self.listens) else { return };
        self.rest();
        // SAFETY: the plug-in's own methods, in the order that the SDK prescribes.
        unsafe {
            (self.component.vt().activate_bus)(self.component.p, AUDIO, INPUT, i, 1);
            (self.component.vt().set_active)(self.component.p, 1);
        }
        (self.active, self.listens) = (true, true);
    }
    fn rest(&mut self) {
        // SAFETY: as above.
        unsafe {
            if self.processing {
                (self.processor.vt().set_processing)(self.processor.p, 0);
                self.processing = false;
            }
            if self.active {
                (self.component.vt().set_active)(self.component.p, 0);
                self.active = false;
            }
        }
    }
    /// Frames by which its output is late.
    pub fn latency(&self) -> u32 {
        // SAFETY: the processor's own method.
        unsafe { (self.processor.vt().latency)(self.processor.p) }.min(20 * 192_000)
    }
    pub fn tail(&self) -> u32 {
        // SAFETY: as `latency`.
        let t = unsafe { (self.processor.vt().tail)(self.processor.p) };
        // (u32::MAX: it never ends)
        t.min(60 * self.rate as u32)
    }
    /// It said that its latency changed since the last call.
    pub fn latency_changed(&self) -> bool {
        self.handler.get().latency.swap(false, AcqRel)
    }
    /// It said that values of its parameters changed by themselves since the last call (a program chosen in its window).
    pub fn values_changed(&self) -> bool {
        self.handler.get().values.swap(false, AcqRel)
    }
    /// Plain values of normalized ones, for another thread than the controller's.
    pub fn converter(&self) -> Box<dyn Fn(u32, f64) -> f32 + Send> {
        let maps: Vec<(u32, Param)> =
            self.params.iter().map(|p| (p.info.id, Param { info: p.info.clone(), flags: p.flags, map: p.map.clone() })).collect();
        Box::new(move |id, n| maps.iter().find(|m| m.0 == id).map_or(n as f32, |m| m.1.plain(n)))
    }
    /// Who hears what is done in its controller (its window).
    pub fn on_edit(&self, f: Box<dyn FnMut(Edit) + Send>) {
        *self.handler.get().sink.lock() = Some(f);
    }
    /// The plain value of a normalized one.
    pub fn plain(&self, id: u32, n: f64) -> f32 {
        match (self.params.iter().find(|p| p.info.id == id), self.controller()) {
            // (on the controller's thread, its own word)
            (Some(p), Some(c)) if matches!(p.map, Map::Table(_)) && p.flags & IS_LIST == 0 => {
                // SAFETY: the controller's own method.
                let v = unsafe { (c.vt().to_plain)(c.p, id, n) };
                if v.is_finite() && (p.info.min..=p.info.max).contains(&(v as f32)) { v as f32 } else { p.plain(n) }
            }
            (Some(p), _) => p.plain(n),
            _ => n as f32,
        }
    }
    /// Processes one block in place, with changes of parameters (frame, id, plain value) and notes (frame, channel, pitch, velocity; 0 is off).
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32], changes: &[(u32, u32, f32)], notes: &[(u32, u8, u8, f32)]) -> Result<()> {
        self.process_keyed(l, r, None, changes, notes)
    }
    /// With what its second input hears.
    pub fn process_keyed(&mut self, l: &mut [f32], r: &mut [f32], key: crate::au::wire::Key, changes: &[(u32, u32, f32)], notes: &[(u32, u8, u8, f32)]) -> Result<()> {
        let n = l.len();
        ensure!(n == r.len() && n <= self.max && key.is_none_or(|k| k.iter().all(|k| k.len() == n)), "bad block size {n}");
        if key.is_some() {
            self.listen()
        }
        if !self.processing {
            // SAFETY: the processor's own method.
            unsafe { (self.processor.vt().set_processing)(self.processor.p, 1) };
            self.processing = true;
        }
        // what was turned in its window
        self.pending.extend(self.handler.get().edits.lock().drain(..));
        let c = self.changes.get_mut();
        c.clear();
        for (id, v) in self.pending.drain(..) {
            c.push(id, 0, v);
        }
        for (frame, id, v) in changes {
            if let Some(p) = self.params.iter().find(|p| p.info.id == *id) {
                c.push(*id, (*frame as i32).min(n as i32 - 1).max(0), p.normalized(*v));
            }
        }
        self.mirror.extend(self.changes.get().last());
        let e = &mut self.events.get_mut().list;
        e.clear();
        for (frame, ch, pitch, vel) in notes.iter().take(host::MOST_EVENTS) {
            e.push(host::note((*frame as i32).min(n.max(1) as i32 - 1), *ch, *pitch, *vel));
        }
        self.reported.get_mut().clear();
        // the main input from the two channels
        if let Some(b) = self.ins.data.first_mut() {
            match b.len() {
                0 => {}
                1 => b[0][..n].iter_mut().zip(l.iter().zip(r.iter())).for_each(|(d, (a, b))| *d = (a + b) * 0.5),
                _ => {
                    b[0][..n].copy_from_slice(l);
                    b[1][..n].copy_from_slice(r);
                    b[2..].iter_mut().for_each(|c| c[..n].fill(0.0));
                }
            }
        }
        for (i, b) in self.ins.data.iter_mut().enumerate().skip(1) {
            match (key.filter(|_| self.aux == Some(i as i32)), &mut b[..]) {
                (Some([x, y]), [one]) => one[..n].iter_mut().zip(x.iter().zip(y)).for_each(|(d, (a, b))| *d = (a + b) * 0.5),
                (Some([x, y]), [a, b, rest @ ..]) => {
                    a[..n].copy_from_slice(x);
                    b[..n].copy_from_slice(y);
                    rest.iter_mut().for_each(|c| c[..n].fill(0.0));
                }
                _ => b.iter_mut().for_each(|c| c[..n].fill(0.0)),
            }
        }
        let ctx = &mut *self.context;
        ctx.state = PLAYING | TEMPO_VALID | TIME_SIG_VALID | CONT_TIME_VALID | PROJECT_MUSIC_VALID;
        ctx.rate = self.rate;
        ctx.project_samples = self.time;
        ctx.continuous_samples = self.time;
        ctx.tempo = 120.0;
        ctx.project_music = self.time as f64 / self.rate * 2.0;
        (ctx.sig_num, ctx.sig_den) = (4, 4);
        let mut data = ProcessData {
            mode: REALTIME,
            sample_size: SAMPLE32,
            frames: n as i32,
            inputs_n: self.ins.buses.len() as i32,
            outputs_n: self.outs.buses.len() as i32,
            inputs: if self.ins.buses.is_empty() { null_mut() } else { self.ins.buses.as_mut_ptr() },
            outputs: self.outs.buses.as_mut_ptr(),
            changes_in: self.changes.ptr(),
            changes_out: self.reported.ptr(),
            events_in: if self.instrument { self.events.ptr() } else { null_mut() },
            events_out: null_mut(),
            context: &mut *self.context,
        };
        for b in self.ins.buses.iter_mut().chain(self.outs.buses.iter_mut()) {
            b.silence = 0;
        }
        // SAFETY: buffers of `max` frames per channel that do not move (made at open), objects of ours that live through the call.
        let res = unsafe { (self.processor.vt().process)(self.processor.p, &mut data) };
        self.time += n as i64;
        ok(res, "processing")?;
        let o = &self.outs.data[0];
        // (the pointers may have been changed by the plug-in: what it wrote is read where it wrote it)
        // SAFETY: the plug-in leaves valid buffers of at least `n` frames in the list, its own or ours.
        unsafe {
            let ptrs = self.outs.buses[0].buffers;
            let ch = self.outs.buses[0].channels.max(0) as usize;
            let at = |k: usize| -> &[f32] {
                let p = if ptrs.is_null() || k >= ch { std::ptr::null_mut() } else { *ptrs.add(k) };
                if p.is_null() { &o[k.min(o.len() - 1)][..n] } else { std::slice::from_raw_parts(p, n) }
            };
            l.copy_from_slice(at(0));
            r.copy_from_slice(at(if ch > 1 { 1 } else { 0 }));
        }
        self.mirror.extend(self.reported.get().last());
        Ok(())
    }
    /// There are values for the controller.
    pub fn mirrors(&self) -> bool {
        !self.mirror.is_empty()
    }
    /// What the processor has is given to the controller (on its thread).
    pub fn mirror(&mut self) {
        let Some(c) = self.controller.as_ref() else {
            self.mirror.clear();
            return;
        };
        for (id, v) in self.mirror.drain(..) {
            // SAFETY: the controller's own method.
            unsafe { (c.vt().set_normalized)(c.p, id, v) };
        }
    }
    /// Forgets what it heard.
    pub fn reset(&mut self) {
        self.rest();
        // SAFETY: the plug-in's own methods, in the order that the SDK prescribes.
        unsafe { (self.component.vt().set_active)(self.component.p, 1) };
        self.active = true;
        self.time = 0;
    }
    /// A parameter has another value (from the project, on the controller's thread): the controller and, at its next block, the processor.
    pub fn set(&mut self, id: u32, plain: f32) {
        let Some(n) = self.params.iter().find(|p| p.info.id == id).map(|p| p.normalized(plain)) else { return };
        self.set_normalized(id, n);
    }
    /// Normalized values of the parameters that can be set, as the controller has them.
    pub fn normalized(&self) -> Vec<(u32, f64)> {
        let Some(c) = self.controller() else { return vec![] };
        // SAFETY: the controller's own method.
        self.params.iter().filter(|p| p.info.writable).map(|p| (p.info.id, unsafe { (c.vt().get_normalized)(c.p, p.info.id) })).collect()
    }
    pub fn set_normalized(&mut self, id: u32, n: f64) {
        if let Some(c) = self.controller() {
            // SAFETY: the controller's own method.
            unsafe { (c.vt().set_normalized)(c.p, id, n) };
        }
        self.pending.retain(|x| x.0 != id);
        self.pending.push((id, n));
    }
    /// Values of the parameters that can be set, as the controller has them (plain).
    pub fn values(&self) -> Vec<(u32, f32)> {
        let Some(c) = self.controller() else { return vec![] };
        self.params
            .iter()
            .filter(|p| p.info.writable)
            // SAFETY: the controller's own method.
            .map(|p| (p.info.id, p.plain(unsafe { (c.vt().get_normalized)(c.p, p.info.id) })))
            .collect()
    }
    /// Chooses a program of its list; the processor has its values at the next block.
    pub fn program(&mut self, n: usize) -> Result<()> {
        let id = self.program_param.context("the plug-in has no programs")?;
        ensure!(n < self.programs.len(), "there is no program {n}: there are {}", self.programs.len());
        let v = if self.programs.len() > 1 { n as f64 / (self.programs.len() - 1) as f64 } else { 0.0 };
        self.set_normalized(id, v);
        // what it changed with it
        let now = self.values();
        for (id, v) in now {
            if let Some(n) = self.params.iter().find(|p| p.info.id == id).map(|p| p.normalized(v)) {
                self.pending.push((id, n));
            }
        }
        Ok(())
    }
    fn component_state(&self) -> Result<Vec<u8>> {
        let s = host::stream(&[]);
        // SAFETY: a stream of ours for the call.
        ok(unsafe { (self.component.vt().get_state)(self.component.p, s.ptr()) }, "reading the state")?;
        Ok(s.get().data.clone())
    }
    /// Everything it remembers: what the component and what the controller hold.
    pub fn state(&self) -> Result<Vec<u8>> {
        let comp = self.component_state()?;
        let mut cont = vec![];
        if let Some(c) = self.controller().filter(|_| self.apart) {
            let s = host::stream(&[]);
            // SAFETY: a stream of ours for the call.
            if unsafe { (c.vt().get_state)(c.p, s.ptr()) } == OK {
                cont = s.get().data.clone();
            }
        }
        Ok(pack(&comp, &cont))
    }
    pub fn set_state(&mut self, b: &[u8]) -> Result<()> {
        let (comp, cont) = unpack(b).context("the stored state is damaged")?;
        self.set_parts(comp, Some(cont).filter(|c| !c.is_empty()))
    }
    /// The two parts of a state, as a preset file has them.
    pub fn set_parts(&mut self, comp: &[u8], cont: Option<&[u8]>) -> Result<()> {
        let s = host::stream(comp);
        // SAFETY: streams of ours for the calls.
        unsafe {
            let r = (self.component.vt().set_state)(self.component.p, s.ptr());
            ensure!(r == OK, "the plug-in refused its stored state ({r})");
            if let Some(c) = self.controller.as_ref() {
                let s = host::stream(comp);
                (c.vt().set_component_state)(c.p, s.ptr());
                if let (Some(b), true) = (cont, self.apart) {
                    let s = host::stream(b);
                    (c.vt().set_state)(c.p, s.ptr());
                }
            }
        }
        // what the parameters are now
        let now = self.normalized_all();
        for (p, n) in self.params.iter_mut().zip(now) {
            p.info.value = p.plain(n);
        }
        Ok(())
    }
    fn normalized_all(&self) -> Vec<f64> {
        let Some(c) = self.controller() else { return self.params.iter().map(|_| 0.0).collect() };
        // SAFETY: the controller's own method.
        self.params.iter().map(|p| unsafe { (c.vt().get_normalized)(c.p, p.info.id) }).collect()
    }
    /// The view of its editor, for the window (`super::view`).
    pub(super) fn view(&mut self) -> Option<*mut c_void> {
        if let Some(v) = &self.view {
            return Some(v.p);
        }
        let c = self.controller()?;
        // SAFETY: a C string of the SDK's view type.
        let v: Com<PlugView> = Com::take(unsafe { (c.vt().create_view)(c.p, c"editor".as_ptr().cast()) })?;
        // SAFETY: the view's own method with a C string.
        if unsafe { (v.vt().supported)(v.p, c"NSView".as_ptr().cast()) } != OK {
            return None;
        }
        let p = v.p;
        self.view = Some(v);
        Some(p)
    }
    pub(super) fn drop_view(&mut self) {
        self.view = None;
    }
}
impl Drop for Plugin {
    fn drop(&mut self) {
        self.view = None;
        // SAFETY: the plug-in's own methods, in the order of the SDK: stop, deactivate, disconnect, end the controller, end the component.
        unsafe {
            if self.processing {
                (self.processor.vt().set_processing)(self.processor.p, 0);
            }
            if self.active {
                (self.component.vt().set_active)(self.component.p, 0);
            }
            if let Some((a, b)) = self.connected.take() {
                (a.vt().disconnect)(a.p, b.p);
                (b.vt().disconnect)(b.p, a.p);
            }
            if let Some(c) = self.controller.take() {
                (c.vt().set_handler)(c.p, null_mut());
                if self.apart {
                    (c.vt().b.terminate)(c.p);
                }
            }
            (self.component.vt().b.terminate)(self.component.p);
        }
    }
}
/// The state of Pounce's own: "PNV3", the component's part, the controller's part (each with its length, little endian).
pub fn pack(comp: &[u8], cont: &[u8]) -> Vec<u8> {
    let mut v = b"PNV3".to_vec();
    v.extend((comp.len() as u32).to_le_bytes());
    v.extend(comp);
    v.extend((cont.len() as u32).to_le_bytes());
    v.extend(cont);
    v
}
pub fn unpack(b: &[u8]) -> Option<(&[u8], &[u8])> {
    let rest = b.strip_prefix(b"PNV3")?;
    let n = u32::from_le_bytes(*rest.first_chunk::<4>()?) as usize;
    let comp = rest.get(4..4 + n)?;
    let rest = &rest[4 + n..];
    let m = u32::from_le_bytes(*rest.first_chunk::<4>()?) as usize;
    let cont = rest.get(4..4 + m)?;
    (rest.len() == 4 + m).then_some((comp, cont))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn states_are_packed_and_damage_is_refused() {
        let s = pack(b"abc", b"de");
        assert_eq!(unpack(&s), Some((&b"abc"[..], &b"de"[..])));
        assert!(unpack(&s[..s.len() - 1]).is_none() && unpack(b"PNV2").is_none() && unpack(&[s.as_slice(), b"x"].concat()).is_none());
    }
    #[test]
    fn plain_and_normalized_meet() {
        let sq: Vec<f64> = (0..=1024).map(|k| -60.0 + 72.0 * (k as f64 / 1024.0).powi(2)).collect();
        let p = Param {
            info: UnitParam {
                id: 0,
                name: String::new(),
                unit: String::new(),
                min: -60.0,
                max: 12.0,
                def: 0.0,
                value: 0.0,
                choices: vec![],
                toggle: false,
                writable: true,
            },
            flags: 0,
            map: Map::Table(sq),
        };
        for db in [-60.0f32, -12.0, -1.5, 0.0, 6.0, 12.0] {
            let n = p.normalized(db);
            assert!((n - ((db as f64 + 60.0) / 72.0).sqrt()).abs() < 2e-5, "{db}: {n}");
            assert!((p.plain(n) - db).abs() < 1e-3);
        }
        let down = Param { map: Map::Table((0..=1024).map(|k| 100.0 - k as f64 / 10.24).collect()), ..p };
        assert!((down.normalized(25.0) - 0.75).abs() < 1e-9 && down.normalized(1000.0) == 0.0 && down.normalized(-5.0) == 1.0);
        let steps = Param { map: Map::Steps(4), ..down };
        assert_eq!((steps.normalized(3.0), steps.plain(0.5), steps.normalized(9.0)), (0.75, 2.0, 1.0));
    }
}
