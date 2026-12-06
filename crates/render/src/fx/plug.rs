//! Plug-ins of pictures (`pn_model::plug`): their kernels, which are checked and bounded before they come here, run as passes over the frame. One that is not here,
//! was not reviewed or cannot be compiled leaves the picture as it is, and says so.
use super::*;
use parking_lot::Mutex;
use pn_model::plug::{Input, Light, MAX_PARAMS, MAX_PICTURES, PIXEL_PX, Plugin};
use std::collections::HashMap;

const PRELUDE: &str = include_str!("plug.metal");
/// So many operations times pixels of one pass in one go: what takes longer is drawn in bands, so that the display and everybody else has a turn in between (6 ms
/// of an M4 Pro, 30 ms of an M1).
const ONE_GO: f64 = 4e10;
const MOST_GOES: f64 = 1024.0;
/// So many in one command: what takes longer goes on in the next one. A command that takes too long is given up by the system, and the picture with it (a third of
/// a second, two seconds, when all that is counted is what it takes at worst).
const ONE_COMMAND: f64 = 2e12;
/// How long a picture that is delivered waits for a plug-in that is compiled apart: as long as the compiler may take there, and more.
const WAIT: std::time::Duration = std::time::Duration::from_secs(60);
/// So many of all plug-ins of a picture: one of the worst at 3840 x 2160. What goes beyond is left out and said.
pub const ONE_PICTURE: f64 = 6e13;
/// What a reading of a picture of so many pixels takes, in operations, when readings lie far apart: the larger it is, the less of it is in the caches. (Measured on
/// an M4 Pro: 88, 203, 486 and 601 ps; of small pictures a third more while others use the memory. Readings that lie beside each other take a fortieth of it; whether they do is not known ahead.)
pub fn reading(pixels: f64) -> f64 {
    const AT: [(f64, f64); 4] = [(230_400.0, 800.0), (2_073_600.0, 1400.0), (8_294_400.0, 3100.0), (33_177_600.0, 3800.0)];
    let i = AT.iter().position(|x| pixels <= x.0).unwrap_or(AT.len());
    if i == 0 || i == AT.len() {
        return AT[i.min(AT.len() - 1)].1;
    }
    let (a, b) = (AT[i - 1], AT[i]);
    a.1 + (b.1 - a.1) * (pixels / a.0).ln() / (b.0 / a.0).ln()
}
/// What takes so much for a pixel of a picture of so many, in operations.
pub fn heavy(c: pn_model::plug::kernel::Cost, pixels: f64) -> f64 {
    (c.work as f64 + reading(pixels) * c.reads as f64).max(1.0)
}

type Made = Result<Arc<Vec<ComputePso>>, String>;
static KERNELS: pn_gpu::Kept<Mutex<HashMap<u64, Made>>> = pn_gpu::Kept::new();
fn made() -> &'static Mutex<HashMap<u64, Made>> {
    KERNELS.get_or_init(Default::default)
}
/// The kernels of a plug-in, made once for what they are.
pub(crate) fn kernels(p: &Plugin) -> Result<Arc<Vec<ComputePso>>> {
    let key = hash64(p.package.msl.as_bytes(), p.package.works.len() as u64);
    if let Some(k) = made().lock().get(&key) {
        return k.clone().map_err(|e| anyhow!("{e}"));
    }
    let r = compile(&p.package);
    let mut m = made().lock();
    if m.len() >= 256 {
        m.clear()
    }
    m.insert(key, r.as_ref().cloned().map_err(|e| format!("{e:#}")));
    r
}
/// What goes to the compiler.
pub fn source(p: &pn_model::plug::Package) -> String {
    format!("{}\n{}\n{}\n{PRELUDE}\n{}", pn_color::MSL, compose::BOUND, include_str!("common.metal"), p.msl)
}
/// Has the kernels of a package made in a process of its own, as they would be made for a picture (`pn_gpu::apart`).
pub fn check(p: &pn_model::plug::Package, limits: pn_gpu::apart::Limits) -> std::result::Result<pn_gpu::apart::Took, pn_gpu::apart::Refused> {
    let names: Vec<String> = (0..p.works.len()).map(|i| format!("pk_{i}")).collect();
    pn_gpu::apart::compile(&source(p), &names, limits)
}
/// Makes the kernels of a package, as they are made for a picture. A person has reviewed it, and it was compiled apart before.
pub fn compile(p: &pn_model::plug::Package) -> Result<Arc<Vec<ComputePso>>> {
    let _s = perf::scope("plug.compile");
    let lib = gpu().compile("plug", &source(p))?;
    let all = (0..p.works.len()).map(|i| gpu().compute_pipeline(&lib, &format!("pk_{i}"), &[])).collect::<Result<Vec<_>>>()?;
    Ok(Arc::new(all))
}
/// The plug-in that a name stands for, when it can be drawn; else why it is not.
pub(crate) fn known(key: &str, live: bool, info: &mut RenderInfo) -> Option<Arc<Plugin>> {
    let name = key.trim_start_matches(pn_model::plug::PLUG);
    // (reviewed, and compiled apart now that the program began: what is shown goes on without it and is drawn again, what is delivered waits)
    if pn_model::plug::compiling(key) && (live || !pn_model::plug::when_compiled(key, WAIT)) {
        info.warn("plug", format!("the plug-in {name} is being compiled apart on this Mac: it is drawn when it is ready"));
        return None;
    }
    match pn_model::plug::find(key) {
        None => {
            info.warn("plug", format!("the plug-in {name} is not on this Mac"));
            None
        }
        Some(p) => match p.why() {
            None => Some(p),
            Some(w) => {
                info.warn("plug", format!("the plug-in {name} {w}"));
                None
            }
        },
    }
}
/// It draws on the finished picture.
pub(crate) fn paints(key: &str) -> bool {
    pn_model::plug::find(key).is_some_and(|p| p.package.manifest.light == Light::Display)
}
/// Where in its course something is that has one.
#[derive(Copy, Clone, Default)]
pub(crate) struct When {
    pub progress: f32,
    pub secs: f32,
    pub frame: f32,
    pub seed: f32,
}
/// Runs the passes over the pictures; None where the kernels are not to be had (it is said).
pub(crate) fn run(c: &mut Ctx, p: &P, plugin: &Plugin, pictures: &[&Tex], when: When, info: &mut RenderInfo) -> Result<Option<Tex>> {
    let kernels = match kernels(plugin) {
        Ok(k) => k,
        Err(e) => {
            loge!("plug", "{}: {e:#}", plugin.key);
            info.warn("plug", format!("the plug-in {} cannot be drawn: its kernels were refused by the compiler", plugin.key.trim_start_matches(pn_model::plug::PLUG)));
            return Ok(None);
        }
    };
    let (w, h) = c.size();
    let pixels = w as f64 * h as f64;
    let work = heavy(plugin.package.cost, pixels) * pixels;
    if c.cmd.work + work > ONE_PICTURE {
        info.warn("plug", format!("the plug-in {} was left out: the plug-ins of this picture take too long together", plugin.key.trim_start_matches(pn_model::plug::PLUG)));
        return Ok(None);
    }
    // (behind its own are those that every effect or transition has)
    let own = plugin.package.manifest.params.len().min(MAX_PARAMS);
    let mut u = vec![[0.0f32; 4]; 2 + own];
    for (i, d) in plugin.schema.defs.iter().take(own).enumerate() {
        // what its loops were measured by holds whatever a keyframe or a link makes of it
        let v = p.v(d.id).map(|v| if v.is_finite() { v.clamp(d.min, d.max) } else { d.min });
        u[2 + i] = if d.ty == pn_model::ParamType::Color { c.code_color(v) } else { v };
    }
    let mut pics: Vec<Tex> = vec![];
    for (i, k) in plugin.package.works.iter().enumerate() {
        let size = |v: u32| ((v as f32 * k.scale).round() as u32).max(1);
        let out = c.tex(size(w), size(h), fmt::RGBA16F);
        let px = (c.px * k.scale).clamp(PIXEL_PX[0], PIXEL_PX[1]);
        u[0] = [out.width() as f32, out.height() as f32, px, when.progress.clamp(0.0, 1.0)];
        u[1] = [when.secs.clamp(-1e6, 1e6), when.frame.clamp(-1e9, 1e9), when.seed.clamp(0.0, 4096.0), 0.0];
        let ins: Vec<Tex> = k.inputs.iter().take(MAX_PICTURES).filter_map(|x| match x {
            Input::Own(j) => pictures.get(*j).map(|t| (*t).clone()),
            Input::Pass(j) => pics.get(*j).cloned(),
        }).collect();
        ensure!(ins.len() == k.inputs.len(), "a picture is missing");
        let Some(pso) = kernels.get(i) else { bail!("a kernel is missing") };
        // (it may read pictures that are larger than its own)
        let all = heavy(k.cost, pixels) * out.width() as f64 * out.height() as f64;
        c.plain("plug", pso, &out, &ins, &mut u, (all / ONE_GO).ceil().clamp(1.0, MOST_GOES) as u32, all, ONE_COMMAND);
        pics.push(out)
    }
    info.passes += plugin.package.works.len() as u32;
    Ok(pics.pop())
}
