//! Audio Units, hosted in a helper process of their own: a plug-in that crashes or hangs takes nothing with it, and its effect passes the
//! sound on as it is. Nothing is opened inside the application.
//!
//! * `installed` lists what the system has (opens nothing); `probe` opens one in a helper, asks for its parameters, latency and presets and
//!   lets it process some sound; the answer is kept in a file, also when the plug-in crashed.
//! * `register` makes the parameter table (`pn_model::plugins`), so the plug-in is an effect like any other.
//! * `fx::PluginFx` runs it in the mixer.
//! * `control` opens its own window: in the helper, of the same instance that makes the sound, over a channel of its own.
pub mod control;
pub mod fx;
pub(crate) mod hand;
pub mod host;
pub(crate) mod link;
pub mod wire;

pub use crate::device::unit::{Component, UnitParam, components as installed, listed};
use pn_base::{Context, Result, bail, ensure, logw};
use pn_model::ParamSchema;
use pn_model::plugins::{self, PluginParam};
use parking_lot::Mutex;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// What is known about one plug-in.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Known {
    pub component: Component,
    /// Why it cannot be used; "" = it can.
    #[serde(default)]
    pub problem: String,
    #[serde(default)]
    pub params: Vec<UnitParam>,
    #[serde(default)]
    pub presets: Vec<(i32, String)>,
    /// Seconds.
    #[serde(default)]
    pub latency: f64,
    #[serde(default)]
    pub tail: f64,
    /// The bundle of a VST3 plug-in (`crate::vst3`); "": an Audio Unit.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub bundle: String,
    /// It plays notes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub instrument: bool,
    /// It has an input for the sound of another track.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub keyed: bool,
    /// What it was asked when it was looked at: one that was asked less is looked at again.
    #[serde(default)]
    pub asked: u8,
}
/// `Known::asked` of this version.
pub(crate) const ASKED: u8 = 1;
impl Known {
    /// Nothing more is to be asked of it. (One that failed is not opened again by itself.)
    pub(crate) fn complete(&self) -> bool {
        self.asked >= ASKED || !self.problem.is_empty()
    }
    /// Of a component that nobody has looked at.
    pub(crate) fn of(component: Component, bundle: String, instrument: bool) -> Known {
        Known { component, problem: String::new(), params: vec![], presets: vec![], latency: 0.0, tail: 0.0, bundle, instrument, keyed: false, asked: ASKED }
    }
    /// Effect id in projects.
    pub fn effect(&self) -> String {
        format!("{}{}", if self.bundle.is_empty() { plugins::AU } else { plugins::VST3 }, self.component.id)
    }
}
/// How long opening a plug-in may take.
pub const OPEN: Duration = Duration::from_secs(30);

// ------------------------------------------------------------------ helper
static HELPER: OnceLock<(PathBuf, Vec<String>)> = OnceLock::new();
/// The program that hosts plug-ins (the application says so at its start). `POUNCE_AU_HOST` names another one, for tests.
pub fn set_helper(program: PathBuf, args: &[&str]) {
    let _ = HELPER.set((program, args.iter().map(|s| s.to_string()).collect()));
}
pub(crate) fn helper() -> Result<Command> {
    if let Some(p) = pn_base::person::stand_in("POUNCE_AU_HOST") {
        return Ok(Command::new(p));
    }
    let (p, a) = HELPER.get().context("no helper for Audio Units here")?;
    let mut c = Command::new(p);
    c.args(a);
    Ok(c)
}
/// Plug-ins can be hosted here.
pub fn available() -> bool {
    helper().is_ok()
}

// ------------------------------------------------------------------ what is known
#[derive(Default)]
struct Book {
    loaded: bool,
    known: BTreeMap<String, Arc<Known>>,
    /// Frames a plug-in is late in a certain state, learnt when it was opened: (effect, hash of state, rate).
    late: BTreeMap<(String, u64, u32), u32>,
}
fn book() -> &'static Mutex<Book> {
    static B: OnceLock<Mutex<Book>> = OnceLock::new();
    B.get_or_init(Default::default)
}
fn file() -> PathBuf {
    pn_base::support_dir().join("audio-units.json")
}
impl Book {
    fn load(&mut self) {
        if std::mem::replace(&mut self.loaded, true) {
            return;
        }
        let Ok(b) = std::fs::read(file()) else { return };
        match serde_json::from_slice::<Vec<Known>>(&b) {
            Ok(v) => v.into_iter().for_each(|k| {
                table(&k);
                self.known.insert(k.component.id.clone(), Arc::new(k));
            }),
            Err(e) => logw!("audio", "{}: {e}; the plug-ins are looked at again", file().display()),
        }
    }
}
pub(crate) fn table(k: &Known) -> Option<&'static ParamSchema> {
    if !k.problem.is_empty() {
        return None;
    }
    let params: Vec<PluginParam> = k
        .params
        .iter()
        .filter(|p| p.writable)
        .map(|p| PluginParam { id: format!("p{}", p.id), name: p.name.clone(), unit: p.unit.clone(), min: p.min, max: p.max, def: p.def, choices: p.choices.clone(), toggle: p.toggle })
        .collect();
    Some(plugins::register(&k.effect(), &k.component.name, &params, k.keyed))
}
/// Makes the parameters of a new effect those that its plug-in stands at when it is opened, where that is not what it calls its defaults (Apple's dynamics
/// processor begins with a threshold of -35 dB and says -15).
pub fn fresh(id: &str, p: &mut pn_model::ParamSet) -> Result<()> {
    let Some(k) = known(id) else { return Ok(()) };
    let Some(s) = plugins::find(&k.effect()) else { return Ok(()) };
    for v in k.params.iter().filter(|v| v.writable && v.value.is_finite() && v.value != v.def && (v.min..=v.max).contains(&v.value)) {
        let pid = format!("p{}", v.id);
        let shift = if v.choices.len() > 1 && !v.toggle { v.min } else { 0.0 };
        p.set_f(s, &pid, v.value - shift)?
    }
    Ok(())
}
/// What an earlier look found, for the version that is installed (or, when it is not installed any more, the last one).
pub fn known(id: &str) -> Option<Arc<Known>> {
    if id.starts_with(plugins::VST3) {
        return crate::vst3::known(id);
    }
    let mut b = book().lock();
    b.load();
    b.known.get(id.strip_prefix(plugins::AU).unwrap_or(id)).cloned()
}
/// Looks at a plug-in: opens it in a helper, reads its parameters, lets it process half a second. Kept until its version changes; `again`
/// looks even so. A plug-in that crashes or hangs here is remembered as unusable.
pub fn probe(id: &str, again: bool) -> Result<Arc<Known>> {
    if id.starts_with(plugins::VST3) {
        return crate::vst3::probe(id, again);
    }
    let id = id.strip_prefix(plugins::AU).unwrap_or(id);
    let all = installed();
    let c = match all.into_iter().find(|c| c.id == id) {
        Some(c) => c,
        None if id.starts_with("test:") => Component { id: id.into(), name: id.into(), maker: "test".into(), version: 1, v3: false, sandbox_safe: true },
        None => bail!("the Audio Unit {id} is not installed"),
    };
    if let Some(k) = known(id).filter(|k| !again && k.component.version == c.version && k.complete()) {
        return Ok(k);
    }
    ensure!(available(), "Audio Units cannot be hosted here: there is no helper program");
    let k = Arc::new(look(c));
    let mut b = book().lock();
    b.load();
    table(&k);
    b.known.insert(id.into(), k.clone());
    let v: Vec<&Known> = b.known.values().map(|k| &**k).collect();
    if let Err(e) = serde_json::to_vec_pretty(&v).context("json").and_then(|j| pn_base::write_atomic(&file(), &j)) {
        logw!("audio", "what is known about the plug-ins was not saved: {e:#}");
    }
    Ok(k)
}
fn look(component: Component) -> Known {
    let mut k = Known::of(component, String::new(), false);
    let mut go = || -> Result<()> {
        let mut l = link::Link::start(OPEN)?;
        let o = l.open(&k.component.id, 48000, None)?;
        (k.params, k.presets, k.latency, k.tail, k.keyed) = (o.params, o.presets, o.latency, o.tail, o.keyed);
        listen(&mut l, false)
    };
    if let Err(e) = go() {
        k.problem = format!("{e:#}");
    }
    k
}
/// Half a second of sound goes through a plug-in (an instrument is given a note). One that has no sound for a block or two is as good as any; one that
/// has none for more than a quarter of them is not.
pub(crate) fn listen(l: &mut link::Link, instrument: bool) -> Result<()> {
    const BLOCKS: usize = 48;
    let mut x = vec![0f32; wire::HOP];
    let mut none = 0;
    for n in 0..BLOCKS {
        for (i, v) in x.iter_mut().enumerate() {
            *v = if n < BLOCKS / 2 { ((n * wire::HOP + i) as f32 * 0.05).sin() * 0.25 } else { 0.0 };
        }
        let (mut a, mut b) = (vec![0f32; wire::HOP], vec![0f32; wire::HOP]);
        let notes = [wire::Event { frame: wire::NOTE, id: 60, value: 0.8 }];
        match l.process(&x, &x, if instrument && n == 0 { &notes } else { &[] }, &mut a, &mut b, OPEN) {
            Ok(()) => {}
            Err(link::Trouble::Block(e)) => {
                none += 1;
                ensure!(none <= BLOCKS / 4, "{e}")
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}
/// Tables of every plug-in that was looked at, for projects that use them. Only reads what was kept: nothing is opened because Pounce was started.
pub fn load_known() {
    book().lock().load()
}
/// Looks at a plug-in beside whoever plays (once while Pounce runs): it is used, and playback does not wait for the answer.
pub(crate) fn look_beside(id: &'static str) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let _ = std::thread::Builder::new().name("au-look".into()).spawn(move || drop(available().then(|| probe(id, false))));
    });
}
pub(crate) fn learnt(effect: &str, state: u64, rate: u32) -> Option<u32> {
    book().lock().late.get(&(effect.into(), state, rate)).copied()
}
pub(crate) fn learn(effect: &str, state: u64, rate: u32, frames: u32) {
    book().lock().late.insert((effect.into(), state, rate), frames);
}
/// Opens the plug-in of an effect once so that everything about it is known; returns its state with a factory preset applied.
pub fn preset_state(id: &str, preset: i32) -> Result<String> {
    let mut l = link::Link::start_of(OPEN, id)?;
    l.open(&address(id)?, 48000, None)?;
    Ok(pn_base::base64_encode(&l.preset(preset)?))
}
/// What the helper of an effect's family is told to open.
pub(crate) fn address(id: &str) -> Result<String> {
    if id.starts_with(plugins::VST3) {
        return crate::vst3::address(id);
    }
    Ok(id.strip_prefix(plugins::AU).unwrap_or(id).to_string())
}
/// It is an effect of a plug-in hosted here (an Audio Unit or a VST3 plug-in).
pub fn hosted(kind: &str) -> bool {
    plugins::hosted(kind)
}
/// Values of all parameters in a stored state.
pub fn state_values(id: &str, state: &str) -> Result<Vec<UnitParam>> {
    let mut l = link::Link::start_of(OPEN, id)?;
    Ok(l.open(&address(id)?, 48000, Some(&pn_base::base64_decode(state).context("the stored state is damaged")?))?.params)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_system_lists_its_own_units() {
        let v = installed();
        assert!(v.iter().any(|c| c.id == "aufx:lpas:appl" && c.apple() && c.name == "AULowpass"), "{v:?}");
    }
}
