//! OpenColorIO in pictures: configurations as they are on disk, the transforms that are asked for as programs of the shader (`ocio_run`), the effect `ocio`,
//! and a view of a configuration as the rendering of a project (`drt` ocio).
use crate::uniforms::DrtU;
use crate::*;
use pn_color::ocio::{Chain, Config};
use std::path::Path;

/// What the shader reads: rows of ACES 2.0 (one row of nothing where there are none), then the program.
pub struct Program {
    pub chain: Chain,
    rows: Vec<[f32; 4]>,
    /// Where in the floats of `rows` the program begins.
    at: u32,
    back: bool,
}
impl Program {
    fn new(chain: Chain) -> Result<Program> {
        let (code, models) = chain.code()?;
        let mut rows: Vec<[f32; 4]> = models.first().map_or(vec![[0.0; 4]], |m| m.0.rows().to_vec());
        let at = rows.len() as u32 * 4;
        rows.extend(code.chunks(4).map(|c| std::array::from_fn(|i| c.get(i).copied().unwrap_or(0.0))));
        Ok(Program { chain, rows, at, back: models.first().is_some_and(|m| m.1) })
    }
    pub fn rows(&self) -> &[[f32; 4]] {
        &self.rows
    }
    /// What is read beside it.
    pub fn uniform(&self) -> DrtU {
        let mut u: DrtU = bytemuck::Zeroable::zeroed();
        (u.to_display, u.hue_of, u.shown) = (Mat3::ID.msl(), Mat3::ID.msl(), Mat3::ID.msl());
        u.power = [1.0, 0.0, 0.0, 0.0];
        u.mode = if self.back { 5 } else { 4 };
        u.light = self.at;
        u
    }
}
type Key = (String, pn_media::Stamp, u64, String);
#[derive(Default)]
struct Store {
    configs: HashMap<String, (pn_media::Stamp, Result<Arc<Config>, String>)>,
    /// Files that a configuration names.
    files: HashMap<String, (pn_media::Stamp, Arc<Vec<std::path::PathBuf>>)>,
    programs: HashMap<Key, Result<Arc<Program>, String>>,
}
static STORE: Mutex<Option<Store>> = Mutex::new(None);
/// A configuration as it is now; read again when the file changes.
pub fn config(path: &str) -> Result<Arc<Config>> {
    let Some(h) = crate::held::now() else { return config_now(path) };
    if let Some(c) = h.configs.lock().get(path) {
        return c.clone().map_err(|e| anyhow!("{e}"));
    }
    // (with what its pictures are called by from here on)
    std::iter::once(Path::new(path).to_path_buf()).chain(files(path).iter().cloned()).for_each(|f| h.name(&f));
    let c = config_now(path);
    h.configs.lock().insert(path.into(), c.as_ref().map(Clone::clone).map_err(|e| format!("{e:#}")));
    c
}
/// The files that it names and that are there: what its transforms do is in them too.
pub(crate) fn files(path: &str) -> Arc<Vec<std::path::PathBuf>> {
    let Ok(stamp) = stamp(path) else { return Arc::default() };
    if let Some(f) = STORE.lock().get_or_insert_default().files.get(path).filter(|f| f.0 == stamp) {
        return f.1.clone();
    }
    let f = Arc::new(config_now(path).map_or(vec![], |c| c.files()));
    let mut g = STORE.lock();
    let g = g.get_or_insert_default();
    if g.files.len() >= 64 {
        g.files.clear()
    }
    g.files.insert(path.into(), (stamp, f.clone()));
    f
}
/// What the file of a configuration is now; one that is built in (`ocio://`) is always the same.
fn stamp(path: &str) -> Result<pn_media::Stamp> {
    if path.starts_with(pn_color::ocio::configs::SCHEME) {
        return Ok(pn_media::Stamp::default());
    }
    pn_media::stamp(Path::new(path)).with_context(|| format!("the project's OpenColorIO configuration was not found: {path}"))
}
/// A file that an effect names, where the configuration has it.
pub(crate) fn beside(path: &str, name: &str) -> Option<std::path::PathBuf> {
    config_now(path).ok()?.file_named(name).ok()
}
/// What these files are now, as pictures are named by them.
fn held_in<'a>(files: impl Iterator<Item = &'a std::path::PathBuf>) -> u64 {
    files.fold(0, |h, f| hash64(&crate::identity::held_by(f, false).to_le_bytes(), h))
}
fn config_now(path: &str) -> Result<Arc<Config>> {
    ensure!(!path.is_empty(), "the project has no OpenColorIO configuration: color_manage(op=ocio, config=...)");
    let stamp = stamp(path)?;
    if let Some((_, c)) = STORE.lock().get_or_insert_default().configs.get(path).filter(|c| c.0 == stamp) {
        return c.clone().map_err(|e| anyhow!("{e}"));
    }
    let c = Config::open(path).map(Arc::new).map_err(|e| format!("{e:#}"));
    let mut g = STORE.lock();
    let g = g.get_or_insert_default();
    if g.configs.len() >= 64 {
        g.configs.clear()
    }
    g.configs.insert(path.into(), (stamp, c.clone()));
    c.map_err(|e| anyhow!("{e}"))
}
/// The program of a transform of a configuration; made once. `key`: which one it is.
pub fn program(path: &str, key: &str, make: impl FnOnce(&Config) -> Result<Chain>) -> Result<Arc<Program>> {
    let Some(h) = crate::held::now() else { return program_now(path, key, make) };
    let k = (path.to_string(), key.to_string());
    if let Some(p) = h.programs.lock().get(&k) {
        return p.clone().map_err(|e| anyhow!("{e}"));
    }
    // (of the configuration that the render began with)
    let p = match config(path) {
        Ok(c) if config_now(path).is_ok_and(|n| Arc::ptr_eq(&c, &n)) => program_now(path, key, make),
        Ok(c) => make(&c).and_then(Program::new).map(Arc::new),
        Err(e) => Err(e),
    };
    h.programs.lock().insert(k, p.as_ref().map(Clone::clone).map_err(|e| format!("{e:#}")));
    p
}
fn program_now(path: &str, key: &str, make: impl FnOnce(&Config) -> Result<Chain>) -> Result<Arc<Program>> {
    if path.is_empty() {
        config_now(path)?;
    }
    let stamp = stamp(path)?;
    let k = (path.to_string(), stamp, held_in(files(path).iter()), key.to_string());
    if let Some(p) = STORE.lock().get_or_insert_default().programs.get(&k) {
        return p.clone().map_err(|e| anyhow!("{e}"));
    }
    let made = config_now(path).and_then(|c| make(&c)).and_then(Program::new).map(Arc::new).map_err(|e| format!("{e:#}"));
    let mut g = STORE.lock();
    let g = g.get_or_insert_default();
    // (a parameter that is dragged leaves one for every step)
    if g.programs.len() >= 128 {
        g.programs.clear()
    }
    g.programs.insert(k, made.clone());
    made.map_err(|e| anyhow!("{e}"))
}
/// Forget everything: files that a configuration names may have changed.
pub fn look_again() {
    *STORE.lock() = None
}
/// What is made of a project's configuration: the light of a gamut as ACES AP0 in the configuration's own names.
fn interchange(c: &Config) -> Result<&str> {
    c.interchange().context("the configuration does not say which of its spaces is ACES2065-1 (role aces_interchange): name the spaces that a transform goes between")
}
/// Which space of Pounce the pictures of a view are encoded in. None: nothing says so.
pub fn shown_in(c: &Config, display: &str, view: &str) -> Option<&'static str> {
    let (d, v) = c.view(display, view).ok()?;
    let s = c.space_of_view(d, v)?;
    if let (Some(x), true) = (c.xyz(), s.display) {
        // by what its codes mean
        let to = c.convert(&s.name, x).ok()?;
        let codes: [[f64; 3]; 6] = [[0.2; 3], [0.5; 3], [0.8; 3], [0.7, 0.1, 0.2], [0.1, 0.6, 0.3], [0.2, 0.1, 0.7]];
        let near = |d: &SpaceDef| {
            codes.iter().all(|code| {
                let (want, m) = (to.apply(*code), d.space.gamut.to_xyz());
                let light = match d.space.tf {
                    Transfer::Pq => code.map(|c| pn_color::pq_to_nits(c) / 100.0),
                    Transfer::Hlg => {
                        // as a display of 1000 nits shows it (BT.2100)
                        let e = code.map(pn_color::hlg_inv_oetf);
                        let y: f64 = (0..3).map(|i| [0.2627, 0.6780, 0.0593][i] * e[i]).sum();
                        e.map(|e| 10.0 * y.powf(0.2) * e)
                    }
                    t => code.map(|c| t.decode(c)),
                };
                let got = m.apply(light);
                (0..3).all(|i| (got[i] - want[i]).abs() <= 0.01 * want[i].abs().max(0.05))
            })
        };
        return pn_color::SPACES.iter().find(|d| matches!(d.cat, pn_color::Category::Display) && near(d) || d.id == "hlg" && near(d)).map(|d| d.id);
    }
    // by what it is called
    let n = format!("{} {}", s.name, d.name).to_ascii_lowercase();
    let has = |w: &[&str]| w.iter().all(|w| n.contains(w));
    Some(match () {
        _ if has(&["pq"]) && has(&["p3"]) => "p3d65-pq",
        _ if has(&["pq"]) || has(&["2084"]) => "pq",
        _ if has(&["hlg"]) => "hlg",
        _ if has(&["display p3"]) || has(&["displayp3"]) => "display-p3",
        _ if has(&["p3"]) && has(&["d65"]) => "p3d65-g26",
        _ if has(&["2020"]) => "rec2020",
        _ if has(&["srgb"]) => "srgb",
        _ if has(&["709"]) || has(&["1886"]) => "rec709",
        _ => return None,
    })
}
/// A view of a configuration as the rendering of a project: the light of a gamut as the pictures of `out`. An error says why it does not.
pub fn view(c: &ColorSettings, node: Gamut, out: ColorSpace) -> Result<Arc<Program>> {
    let cfg = config(&c.ocio)?;
    let shown = shown_in(&cfg, &c.ocio_display, &c.ocio_view).with_context(|| format!("which colour space the display '{}' is cannot be told", c.ocio_display))?;
    ensure!(space(shown) == out, "the view '{}' is for {}: what is made for another output is rendered by Pounce", c.ocio_view, pn_color::find_space(shown).map_or(shown, |d| d.name));
    let key = format!("view\n{}\n{}\n{}\n{}", c.ocio_display, c.ocio_view, c.ocio_looks, node.number());
    let looks = (!c.ocio_looks.is_empty()).then_some(&*c.ocio_looks);
    program(&c.ocio, &key, |cfg| Ok(Chain::matrix(node.to(Gamut::Ap0)).then(cfg.display(interchange(cfg)?, &c.ocio_display, &c.ocio_view, looks)?)))
}
/// Why the view (and the looks) that are the rendering of a project are not to be had of its configuration. (A view that is for another output than the one that is
/// made is there.)
pub fn view_fault(c: &ColorSettings) -> Option<String> {
    let looks = (!c.ocio_looks.is_empty()).then_some(&*c.ocio_looks);
    let key = format!("there\n{}\n{}\n{}", c.ocio_display, c.ocio_view, c.ocio_looks);
    let there = || {
        program(&c.ocio, &key, |cfg| cfg.display(interchange(cfg)?, &c.ocio_display, &c.ocio_view, looks))?;
        shown_in(&*config(&c.ocio)?, &c.ocio_display, &c.ocio_view).with_context(|| format!("which colour space the display '{}' is cannot be told", c.ocio_display))
    };
    there().err().map(|e| format!("{e:#}"))
}
/// Why an effect `ocio` that is set so does nothing.
pub fn effect_fault(path: &str, set: &ParamSet) -> Option<String> {
    let s = schemas::video_fx("ocio")?;
    asked(path, &fx::P::new(s, set, Time::ZERO), Gamut::Ap0).err().map(|e| format!("{e:#}"))
}
/// What the effect does at a moment, whether its picture comes in as light, and whether it leaves as that (else as codes).
pub(crate) struct Asked {
    pub program: Arc<Program>,
    pub decode: bool,
    pub encode: bool,
}
/// The effect on pictures of a gamut. `None`: it does nothing.
pub(crate) fn asked(path: &str, p: &fx::P, gamut: Gamut) -> Result<Option<Asked>> {
    // light of the picture is joined with the configuration by ACES AP0
    let ends = |c: Chain, decode: bool, encode: bool| {
        let c = if decode { Chain::matrix(gamut.to(Gamut::Ap0)).then(c) } else { c };
        if encode { c.then(Chain::matrix(Gamut::Ap0.to(gamut))) } else { c }
    };
    let g = gamut.number();
    let (from, to) = (p.text("from"), p.text("to"));
    let forward = !p.on("inverse");
    let turned = move |c: Chain| if forward { Ok(c) } else { c.inverse() };
    let v3 = |id: &str| -> [f64; 3] {
        let v = p.v(id);
        std::array::from_fn(|i| (v[i] as f64 * 1e6).round() / 1e6)
    };
    Ok(Some(match p.i("mode") {
        // a colour space
        0 => {
            if from.is_empty() && to.is_empty() {
                return Ok(None);
            }
            let (i, o) = (from.is_empty(), to.is_empty());
            let (decode, encode) = if forward { (i, o) } else { (o, i) };
            let key = format!("space\n{from}\n{to}\n{forward}\n{g}");
            let program = program(path, &key, |c| {
                let (a, b) = (if i { interchange(c)? } else { from }, if o { interchange(c)? } else { to });
                Ok(ends(turned(c.convert(a, b)?)?, decode, encode))
            })?;
            Asked { program, decode, encode }
        }
        // a view of a display
        1 => {
            let (d, v, l) = (p.text("display"), p.text("view"), p.text("looks"));
            if d.is_empty() || v.is_empty() {
                return Ok(None);
            }
            let (decode, encode) = (from.is_empty() && forward, from.is_empty() && !forward);
            let key = format!("display\n{from}\n{d}\n{v}\n{l}\n{forward}\n{g}");
            let program = program(path, &key, |c| Ok(ends(turned(c.display(if from.is_empty() { interchange(c)? } else { from }, d, v, (!l.is_empty()).then_some(l))?)?, decode, encode)))?;
            Asked { program, decode, encode }
        }
        // looks
        2 => {
            let l = p.text("looks");
            if l.is_empty() {
                return Ok(None);
            }
            let (i, o) = (from.is_empty(), to.is_empty() && from.is_empty());
            let (decode, encode) = if forward { (i, o) } else { (o, i) };
            let key = format!("look\n{from}\n{to}\n{l}\n{forward}\n{g}");
            let program = program(path, &key, |c| {
                let a = if from.is_empty() { interchange(c)? } else { from };
                let b = if to.is_empty() { a } else { to };
                Ok(ends(turned(c.look(a, b, l)?)?, decode, encode))
            })?;
            Asked { program, decode, encode }
        }
        // a file, in codes as they are, or in a space of the configuration
        3 => {
            let (f, id) = (p.text("file"), p.text("correction"));
            if f.is_empty() {
                return Ok(None);
            }
            let how = ["", "tetrahedral", "linear"][p.i("interpolation").clamp(0, 2) as usize];
            let light = !from.is_empty();
            let is = held_in(beside(path, f).iter());
            let key = format!("file\n{from}\n{f}\n{is}\n{id}\n{how}\n{forward}\n{g}");
            let program = program(path, &key, |c| {
                let own = c.file(f, id, how, forward)?;
                let own = if light { c.convert(interchange(c)?, from)?.then(own).then(c.convert(from, interchange(c)?)?) } else { own };
                Ok(ends(own, light, light))
            })?;
            Asked { program, decode: light, encode: light }
        }
        // a CDL
        _ => {
            let (s, o, w, sat, asc) = (v3("slope"), v3("offset"), v3("power"), (p.f("saturation") as f64 * 1e6).round() / 1e6, p.on("clamp"));
            let light = !from.is_empty();
            let key = format!("cdl\n{from}\n{s:?}\n{o:?}\n{w:?}\n{sat}\n{asc}\n{forward}\n{g}");
            let own = || turned(pn_color::ocio::cdl(s, o, w, sat, asc)?);
            // (one that names no space needs no configuration)
            let program = match light {
                false => Arc::new(Program::new(own()?)?),
                true => program(path, &key, |c| Ok(ends(c.convert(interchange(c)?, from)?.then(own()?).then(c.convert(from, interchange(c)?)?), true, true)))?,
            };
            Asked { program, decode: light, encode: light }
        }
    }))
}
