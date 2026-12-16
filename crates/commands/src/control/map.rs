//! Which control does what: profiles of bindings, kept in the library of this Mac (never in a project), and what the name of a parameter means at this moment.
use crate::tools::params::{self, Target};
use crate::*;
use pn_base::fader;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct File {
    pub format: String,
    pub version: u32,
    /// What a MIDI device speaks, by its name: "mcu", "hui"; plain MIDI has no entry.
    pub protocols: BTreeMap<String, String>,
    /// Who said so, when it was not the person: what the desk does by itself is done in that name.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub protocols_by: BTreeMap<String, String>,
    /// HID devices that the person was asked about (`hid::Seen::key`), and what they said. None is opened before.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub hid: BTreeMap<String, bool>,
    pub profiles: Vec<Profile>,
}
const FORMAT: &str = "pounce-controls";
/// 2: the ends of contrast and saturation of a grade node are said as everywhere (G-52a); those of before are marked `factors`. Written only where a
/// binding has such ends (`version_of`): every other file is 1, which 0.4.x reads.
const VERSION: u32 = 2;
/// The version that these bindings are written in: 2 where one of them has ends on contrast or saturation in the numbers of now (0.4.x would take
/// them for factors), else 1. (Any parameter of those names: which object an address means is known only when it is used.)
fn version_of<'a>(b: impl IntoIterator<Item = &'a Binding>) -> u32 {
    let spoken = |b: &Binding| matches!(b.param.rsplit('.').next().and_then(|p| p.split('[').next()), Some("contrast" | "saturation"));
    if b.into_iter().any(|b| !b.factors && (b.min.is_some() || b.max.is_some()) && spoken(b)) { VERSION } else { 1 }
}
pub const MOST: usize = 2000;
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    /// The page of the window that it holds on; empty: every one.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub page: String,
    pub bindings: Vec<Binding>,
}
/// How a control is meant.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Where it stands is the value.
    #[default]
    Absolute,
    /// The same, from where the control meets the value on (no jump).
    Pickup,
    /// Steps as signed numbers of 7 bits (127 is one back).
    Relative,
    /// Steps with a bit for the direction (65 is one back).
    RelativeSign,
    /// Steps from the middle (63 is one back).
    RelativeOffset,
    /// Steps of a counter that begins again at its end.
    Counter,
    /// How far it is held is how fast the value moves.
    Rate,
    /// A press changes it, the next one back.
    Toggle,
    /// On while it is held.
    Hold,
    /// A press is the greatest value, or the command.
    Press,
}
pub const MODES: [&str; 10] = ["absolute", "pickup", "relative", "relative_sign", "relative_offset", "counter", "rate", "toggle", "hold", "press"];
impl Mode {
    pub fn parse(s: &str) -> Result<Mode> {
        serde_json::from_value(json!(s)).map_err(|_| anyhow!("mode is one of {}, not '{s}'", MODES.join(", ")))
    }
    pub fn turns(self) -> bool {
        matches!(self, Mode::Relative | Mode::RelativeSign | Mode::RelativeOffset | Mode::Counter)
    }
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Binding {
    /// "midi:X-Touch/cc/1/16", "hid:ShuttleXpress/dial", "osc:/master/volume"; "midi:*/cc/1/16": of every device.
    pub control: String,
    /// The address of a parameter: that of an object, or of what is chosen ("selected.opacity", "node.gain[0]", "strip:3.volume").
    #[serde(skip_serializing_if = "String::is_empty")]
    pub param: String,
    /// A command (with its arguments), a command of the interface (cut.split), or a word of the transport (play).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub command: String,
    #[serde(skip_serializing_if = "Value::is_null")]
    pub args: Value,
    pub mode: Mode,
    /// Ends of the way, in the unit of the parameter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    /// How much a step is: of the whole way for a parameter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
    /// Bound by 0.4.x: min and max of contrast and saturation of a grade node are the factor that the project file keeps (1 = as it is).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub factors: bool,
    /// What the things were that the command names, when it was put here (`meant`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub means: BTreeMap<String, String>,
    /// Who made it: a command runs in that name, and is never the person's word (`doors::in_name`). ("person", "cli", "agent:x", "import:name (hash)")
    pub by: String,
}
/// The pages of the window, by their ids, as the window counts them (views `session::Page`): a profile holds on one of them, or on all.
pub const PAGES: [&str; 8] = ["media", "edit", "color", "audio", "deliver", "photo", "cut", "compose"];
/// Words that are no commands of their own.
pub const WORDS: [&str; 14] = ["play", "stop", "play_stop", "rewind", "forward", "to_start", "to_end", "jog", "shuttle", "bank_left", "bank_right", "channel_left", "channel_right", "record"];
impl Binding {
    pub fn check(&self) -> Result<()> {
        let (kind, rest) = self.control.split_once(':').context("control is like midi:X-Touch/cc/1/16, hid:ShuttleXpress/dial or osc:/master/volume")?;
        match kind {
            "osc" => ensure!(rest.starts_with('/') && rest.len() > 1 && !rest.contains(['*', '?', '[', ']', '{', '}', ' ', '#']), "an address of OSC begins with / and has none of * ? [ ] {{ }} (what is sent may have them)"),
            "midi" | "hid" => {
                let (device, control) = rest.split_once('/').context("control: device/control, e.g. midi:*/cc/1/16")?;
                ensure!(!device.is_empty() && !control.is_empty(), "control: device/control, e.g. midi:*/cc/1/16");
                if super::keys::is_key(&self.control) {
                    let w = super::keys::written(control)?;
                    ensure!(w == control, "a key is written as the keymap writes it: hid:keys/{w}")
                }
            }
            k => bail!("control: midi, hid or osc, not '{k}'"),
        }
        ensure!(self.param.is_empty() != self.command.is_empty(), "either param or command: what it does");
        ensure!(self.control.len() <= 200 && self.param.len() <= 200 && self.command.len() <= 200, "a name of more than 200 letters");
        if !self.param.is_empty() {
            ensure!(params::split_param(&plain(&self.param)).1.is_some(), "param is the address of a parameter (selected.opacity, node.gain[0], track:A1.volume, strip:3.volume), not '{}'", self.param)
        }
        if !self.command.is_empty() && !WORDS.contains(&self.command.as_str()) && !self.command.contains('.') {
            let t = find(&self.command).with_context(|| format!("there is no command '{}'. Words of the transport: {}; commands of the interface have a point (cut.split); tools: schema_get(kind=tools)", self.command, WORDS.join(", ")))?;
            ensure!(!matches!(t.name, "batch" | "command_run" | "device" | "script" | "capture" | "ui_control" | "ui_snapshot" | "prefs" | "hook" | "remote" | "assistants" | "chat"), "a control cannot run '{}'", t.name);
            ensure!(self.args.is_null() || self.args.is_object(), "args is an object")
        }
        for x in [self.min, self.max, self.step].into_iter().flatten() {
            ensure!(x.is_finite(), "min, max and step are numbers")
        }
        ensure!(self.min.is_none() || self.max.is_none() || self.min != self.max, "min and max are the same");
        Ok(())
    }
    /// The person has put it there themselves.
    pub fn own(&self) -> bool {
        matches!(&*self.by, "person" | "cli")
    }
    /// The person made it with their own hand in the window (not at a terminal, nor through an agent that operates the window: `doors::maker`).
    pub fn by_hand(&self) -> bool {
        self.by == "person"
    }
    /// It is about this control. What was sent by OSC may be a pattern.
    pub fn hears(&self, control: &str) -> bool {
        if let (Some(p), Some(a)) = (control.strip_prefix("osc:"), self.control.strip_prefix("osc:")) {
            return super::osc::matches(p, a);
        }
        // (a key is no control of every device: hid:*/x is an axis, not the key X)
        if self.control == control || super::keys::is_key(control) || super::keys::is_key(&self.control) {
            return self.control == control;
        }
        let any = |s: &str| s.split_once(':').and_then(|(k, r)| r.split_once('/').map(|(d, c)| (k.to_string(), d.to_string(), c.to_string())));
        matches!((any(&self.control), any(control)), (Some((k, d, c)), Some((k2, _, c2))) if d == "*" && k == k2 && c == c2)
    }
    pub fn what(&self) -> String {
        if self.param.is_empty() { self.command.clone() } else { self.param.clone() }
    }
}
/// Bindings of 0.4.x: where they have ends, those are what the file kept then (`Spot::ends` says them as they are said now).
fn of_04(b: &mut [Binding]) {
    b.iter_mut().filter(|b| b.min.is_some() || b.max.is_some()).for_each(|b| b.factors = true)
}
/// `selected.x` and the like as an address that the commands could read, for a look at its form.
fn plain(a: &str) -> String {
    for (w, b) in [("selected.", "clip:1."), ("node.", "node:1/1.")] {
        if let Some(r) = a.strip_prefix(w) {
            return format!("{b}{r}");
        }
    }
    if let Some((_, p)) = a.strip_prefix("strip:").and_then(|r| r.split_once('.')) {
        return format!("track:A1.{p}");
    }
    a.into()
}
pub fn path() -> PathBuf {
    support_dir().join("Controls.json")
}
impl File {
    pub fn load() -> Result<File> {
        let f = path();
        let b = match std::fs::read(&f) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(File::default()),
            Err(e) => bail!("{} cannot be read: {e}", f.display()),
        };
        let mut x: File = serde_json::from_slice(&b).with_context(|| format!("{} cannot be read", f.display()))?;
        x.sound()?;
        x.profiles.iter_mut().flat_map(|p| &mut p.bindings).for_each(|b| b.by = crate::activity::apart(std::mem::take(&mut b.by)));
        if x.version < VERSION {
            x.profiles.iter_mut().for_each(|p| of_04(&mut p.bindings))
        }
        Ok(x)
    }
    fn sound(&self) -> Result<()> {
        ensure!(self.format == FORMAT, "these are no controls of Pounce");
        ensure!(self.version <= VERSION, "they were made by a newer Pounce");
        ensure!(self.profiles.iter().map(|p| p.bindings.len()).sum::<usize>() <= MOST, "more than {MOST} controls");
        Ok(())
    }
    /// As it is written.
    fn written(&self) -> File {
        File { format: FORMAT.into(), version: version_of(self.profiles.iter().flat_map(|p| &p.bindings)), ..self.clone() }
    }
    pub fn store(&self) -> Result<()> {
        let x = self.written();
        x.sound()?;
        if let Some(d) = path().parent() {
            std::fs::create_dir_all(d)?
        }
        write_atomic(&path(), &serde_json::to_vec_pretty(&x)?)
    }
    /// A profile that comes from a file: whatever it says, nobody here made it. `taken`: who takes it in, and stands behind it.
    pub fn read_profile(b: &[u8], taken: &str) -> Result<Profile> {
        let v: Value = serde_json::from_slice(b).context("it is no profile of controls")?;
        ensure!(v["format"] == "pounce-control-profile", "it is no profile of controls");
        ensure!(v["version"].as_u64().unwrap_or(0) <= VERSION as u64, "it was made by a newer Pounce");
        let mut p: Profile = serde_json::from_value(v["profile"].clone()).context("it is no profile of controls")?;
        if v["version"].as_u64().unwrap_or(0) < VERSION as u64 {
            of_04(&mut p.bindings)
        }
        ensure!(!p.name.trim().is_empty() && p.bindings.len() <= MOST, "it is no profile of controls");
        for (i, x) in p.bindings.iter_mut().enumerate() {
            x.control = super::keys::plain(&x.control);
            x.check().with_context(|| format!("bindings[{i}]"))?;
        }
        // whoever stands for it is this file
        let by = crate::makers::of_file(&p.name, &crate::makers::hash(&json!(p.bindings.iter().map(|b| json!([b.control, b.param, b.command, b.args])).collect::<Vec<_>>()).to_string()), taken);
        p.bindings.iter_mut().for_each(|x| x.by = by.clone());
        Ok(p)
    }
    pub fn write_profile(p: &Profile) -> Vec<u8> {
        let mut p = p.clone();
        p.bindings.iter_mut().for_each(|b| (b.by, b.means) = Default::default());
        serde_json::to_vec_pretty(&json!({"format": "pounce-control-profile", "version": version_of(&p.bindings), "profile": p})).unwrap_or_default()
    }
    pub fn profile(&mut self, name: &str) -> &mut Profile {
        let i = match self.profiles.iter().position(|p| p.name == name) {
            Some(i) => i,
            None => {
                self.profiles.push(Profile { name: name.into(), ..Default::default() });
                self.profiles.len() - 1
            }
        };
        &mut self.profiles[i]
    }
    /// What is on a control, what goes first before the rest: what the person has put there before what anybody else has, wherever that stands and whenever it came (nobody puts
    /// something before it, by whatever way); then what holds on this page before what holds on all; then a device of its own before any device.
    fn ranked(&self, control: &str, page: &str) -> Vec<&Binding> {
        let mut v: Vec<(&Profile, &Binding)> = self.profiles.iter().filter(|p| p.page.is_empty() || p.page == page).flat_map(|p| p.bindings.iter().map(move |b| (p, b))).filter(|x| x.1.hears(control)).collect();
        v.sort_by_key(|(p, b)| (!b.own(), p.page.is_empty(), b.control.contains(":*/")));
        v.into_iter().map(|x| x.1).collect()
    }
    /// What a control does.
    pub fn of(&self, control: &str, page: &str) -> Option<&Binding> {
        self.ranked(control, page).first().copied()
    }
    /// The same of an address of OSC: what is sent may be a pattern, and each address that it means does what it does.
    pub fn all_of(&self, control: &str, page: &str) -> Vec<&Binding> {
        let mut v: Vec<&Binding> = vec![];
        for b in self.ranked(control, page) {
            if !v.iter().any(|x| x.control == b.control) {
                v.push(b)
            }
        }
        v
    }
    /// What the person has put on this control, or on one that is the same for a device (midi:*/cc/1 and midi:X/cc/1): nobody else puts something in its place, or
    /// before it.
    pub fn theirs(&self, control: &str) -> Option<&Binding> {
        let at = Binding { control: control.into(), ..Default::default() };
        self.profiles.iter().flat_map(|p| &p.bindings).find(|b| b.own() && (b.hears(control) || at.hears(&b.control)))
    }
    /// Those that hold on a page, for what is shown on the devices.
    pub fn on(&self, page: &str) -> Vec<&Binding> {
        self.profiles.iter().filter(|p| p.page.is_empty() || p.page == page).flat_map(|p| &p.bindings).collect()
    }
}
// ------------------------------------------------------------------ strips
/// The strips of the mixer in their order: audio tracks, then buses. (address, name)
pub fn strips(seq: &Sequence) -> Vec<(String, String)> {
    let tracks = seq.audio.iter().map(|t| {
        let l = seq.track_label(t.id);
        (format!("track:{l}"), if t.name.is_empty() { l } else { t.name.clone() })
    });
    let buses = seq.buses.iter().map(|b| {
        let l = seq.bus_label(b.id);
        (format!("bus:{l}"), if b.name.is_empty() { l } else { b.name.clone() })
    });
    tracks.chain(buses).collect()
}
// ------------------------------------------------------------------ parameters
/// What is chosen, for addresses that say so.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chosen {
    pub clip: Option<Id>,
    pub node: Option<(Id, Id)>,
    /// First strip of the bank.
    pub bank: usize,
}
/// The address that a name means now.
pub fn address(seq: &Sequence, c: &Chosen, name: &str) -> Result<String> {
    if let Some(p) = name.strip_prefix("selected.") {
        let id = c.clip.context("no clip is chosen, and none lies under the playhead")?;
        return Ok(format!("clip:{id}.{p}"));
    }
    if let Some(p) = name.strip_prefix("node.") {
        let (clip, node) = c.node.context("no node is chosen, and no clip with a grade lies under the playhead")?;
        return Ok(format!("node:{clip}/{node}.{p}"));
    }
    if let Some((n, p)) = name.strip_prefix("strip:").and_then(|r| r.split_once('.')) {
        let n: usize = n.parse().ok().filter(|n| *n >= 1).context("strips count from 1")?;
        let all = strips(seq);
        let (a, _) = all.get(c.bank + n - 1).with_context(|| format!("there is no strip {} here ({} strips)", c.bank + n, all.len()))?;
        return Ok(format!("{a}.{p}"));
    }
    Ok(name.into())
}
/// A parameter as it is now.
#[derive(Clone, Debug)]
pub struct Spot {
    pub target: String,
    pub id: String,
    pub comp: Option<usize>,
    /// As commands and the window say it (G-52a).
    pub def: ParamDef,
    pub value: f64,
    /// How that is said of what the file keeps.
    pub said: pn_model::spoken::Spoken,
}
pub fn spot(app: &App, seq: &SequenceRef, address: &str, at: Time) -> Result<Spot> {
    let (target, id, comp) = params::split_param(address);
    let id = id.with_context(|| format!("'{address}' is no parameter"))?;
    let t = params::resolve(app, seq, &target)?;
    let p = app.project();
    let kt = params::key_time(&p, seq, &t, Some(at)).unwrap_or(at);
    let mut found = None;
    // (strips are looked at thirty times a second while a desk shows them: without a copy)
    let strip = match &t {
        Target::Track(i) => seq.audio.iter().find(|t| t.id == *i).map(|t| &t.audio),
        Target::Bus(i) => seq.buses.iter().find(|b| b.id == *i).map(|b| &b.audio),
        Target::Master => Some(&seq.master),
        _ => None,
    };
    let table = schemas::track_audio();
    match (strip, table.find(&id)) {
        (Some(ps), Some(i)) => found = Some((table.defs[i].clone(), params::current(&p, seq, &t, ps, table, i, kt), table.id)),
        _ => {
            let mut draft = params::to_read(&p, seq.id, &t);
            params::with_sets(&mut draft, seq.id, &t, |ps, s| {
                if found.is_none() && let Some(i) = s.find(&id) {
                    found = Some((s.defs[i].clone(), params::current(&p, seq, &t, ps, s, i, kt), s.id))
                }
                Ok(())
            })?;
        }
    }
    let (def, v, schema) = found.with_context(|| format!("{target} has no parameter '{id}'"))?;
    // the number that param_set takes, along the slider of the window
    let said = pn_model::spoken::of(schema, &id);
    let (def, v) = (pn_model::spoken::def(schema, &def), v.map(|x| said.show32(x)));
    ensure!(def.ty != ParamType::Str, "{address} is a text: a control cannot set it");
    let comp = comp.filter(|c| *c < def.ty.comps());
    ensure!(comp.is_some() || def.ty.comps() == 1, "{address} has {} numbers: {address}[0] is the first", def.ty.comps());
    Ok(Spot { target, id, comp, def, value: v[comp.unwrap_or(0)] as f64, said })
}
/// The law along a control.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Law {
    Linear,
    Log,
    Fader,
}
impl Spot {
    pub fn law(&self, b: &Binding) -> Law {
        match self.def.unit {
            "dB" if matches!(self.id.as_str(), "volume" | "level") && b.min.is_none() && b.max.is_none() => Law::Fader,
            "Hz" if self.ends(b).0 > 0.0 => Law::Log,
            _ => Law::Linear,
        }
    }
    pub fn ends(&self, b: &Binding) -> (f64, f64) {
        let d = &self.def;
        let (lo, hi) = match d.ty {
            ParamType::Bool => (0.0, 1.0),
            ParamType::Choice => (0.0, d.choices.len().saturating_sub(1) as f64),
            _ => (d.smin as f64, d.smax as f64),
        };
        let end = |x: f64| if b.factors { self.said.show(x) } else { x };
        (b.min.map(end).unwrap_or(lo), b.max.map(end).unwrap_or(hi))
    }
    pub fn at(&self, b: &Binding, v: f64) -> f64 {
        let (lo, hi) = self.ends(b);
        let u = match self.law(b) {
            Law::Fader => fader::fader_pos(v as f32) as f64,
            Law::Log => (v.max(1e-6) / lo).ln() / (hi / lo).ln(),
            Law::Linear => (v - lo) / (hi - lo),
        };
        u.clamp(0.0, 1.0)
    }
    pub fn value_at(&self, b: &Binding, u: f64) -> f64 {
        let (lo, hi) = self.ends(b);
        let u = u.clamp(0.0, 1.0);
        let v = match self.law(b) {
            // the lowest place is silence
            Law::Fader if u <= 0.0 => self.def.min as f64,
            Law::Fader => fader::fader_db(u as f32) as f64,
            Law::Log => lo * (hi / lo).powf(u),
            Law::Linear => lo + (hi - lo) * u,
        };
        self.fits(v)
    }
    pub fn fits(&self, v: f64) -> f64 {
        let d = &self.def;
        let v = match d.ty {
            ParamType::Int | ParamType::Choice | ParamType::Bool => v.round(),
            _ => (v * 1e4).round() / 1e4,
        };
        let top = if d.ty == ParamType::Choice { d.choices.len().saturating_sub(1) as f64 } else { d.max as f64 };
        let (lo, hi) = if d.ty == ParamType::Bool { (0.0, 1.0) } else if d.ty == ParamType::Choice { (0.0, top) } else { (d.min as f64, d.max as f64) };
        v.clamp(lo, hi)
    }
    /// As `param_set` reads it.
    pub fn json(&self, v: f64) -> Value {
        let x = match self.def.ty {
            ParamType::Bool => json!(v > 0.5),
            ParamType::Choice => json!(self.def.choices.get(v as usize).copied().unwrap_or("")),
            ParamType::Int => json!(v as i64),
            _ => json!(v),
        };
        match self.comp {
            None => x,
            Some(c) => Value::Array((0..self.def.ty.comps()).map(|i| if i == c { x.clone() } else { Value::Null }).collect()),
        }
    }
    pub fn name(&self) -> String {
        if self.def.en.is_empty() { self.id.clone() } else { self.def.en.into() }
    }
}
