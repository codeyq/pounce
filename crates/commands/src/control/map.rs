//! Which control does what: profiles of bindings, kept in the library of this Mac (never in a project), and what the name of a parameter means at this moment.
use crate::tools::params;
use super::aim::plain;
pub use super::aim::{Aim, Chosen, Kind, Spot, looked_at, spot};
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
    /// 1: what a person taught is for what is looked at, and a control that stands somewhere takes hold of a value where it passes it (`aim`). None: taught by 0.19 or earlier.
    #[serde(skip_serializing_if = "is_none")]
    pub taught: u32,
}
fn is_none(n: &u32) -> bool {
    *n == 0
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
    /// The address of a parameter: that of an object, or of what is looked at when a movement of the control begins ("selected.opacity", "node.gain[0]",
    /// "fx:gaussian_blur.radius": `aim`), of the mixer ("track:A1.volume", "track:A1.fx:compressor.threshold"), or of the bank ("strip:3.volume").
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
        // (up to 0.19 what a person taught in the window was kept as the one object that was chosen then, and where a fader stood was the value)
        let old = x.taught == 0;
        for b in x.profiles.iter_mut().flat_map(|p| &mut p.bindings).filter(|b| b.by_hand() && !b.param.is_empty()) {
            b.param = looked_at(None, &b.param);
            // (ends and steps are said by command alone, where the place is the value)
            let window = b.min.is_none() && b.max.is_none() && b.step.is_none();
            if old && window && b.mode == Mode::Absolute && !b.control.starts_with("osc:") {
                b.mode = Mode::Pickup
            }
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
        File { format: FORMAT.into(), taught: 1, version: version_of(self.profiles.iter().flat_map(|p| &p.bindings)), ..self.clone() }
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
            // (the numbers of objects are those of the project that it was made in)
            x.param = looked_at(None, &x.param);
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
// ------------------------------------------------------------------ the way along a control
/// The law along a control.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Law {
    Linear,
    Log,
    Fader,
}
impl Spot {
    pub fn law(&self, b: &Binding) -> Law {
        match self.unit {
            "dB" if matches!(self.id.as_str(), "volume" | "level") && b.min.is_none() && b.max.is_none() => Law::Fader,
            "Hz" if self.ends(b).0 > 0.0 => Law::Log,
            _ => Law::Linear,
        }
    }
    pub fn ends(&self, b: &Binding) -> (f64, f64) {
        let end = |x: f64| if b.factors { self.said.show(x) } else { x };
        (b.min.map(end).unwrap_or(self.lo), b.max.map(end).unwrap_or(self.hi))
    }
    pub fn at(&self, b: &Binding, v: f64) -> f64 {
        let (lo, hi) = self.ends(b);
        let u = match self.law(b) {
            Law::Fader => fader::fader_pos(v as f32) as f64,
            Law::Log => (v.max(1e-6) / lo).ln() / (hi / lo).ln(),
            Law::Linear => if hi == lo { 0.0 } else { (v - lo) / (hi - lo) },
        };
        u.clamp(0.0, 1.0)
    }
    pub fn value_at(&self, b: &Binding, u: f64) -> f64 {
        let (lo, hi) = self.ends(b);
        let u = u.clamp(0.0, 1.0);
        let v = match self.law(b) {
            // the lowest place is silence
            Law::Fader if u <= 0.0 => self.min,
            Law::Fader => fader::fader_db(u as f32) as f64,
            Law::Log => lo * (hi / lo).powf(u),
            Law::Linear => lo + (hi - lo) * u,
        };
        self.fits(v)
    }
    /// So many steps from `now`: each is a part of the whole way; of a list, a switch and whole numbers at least one, of a number with so many decimals at least one of the last. It ends at
    /// their ends.
    pub fn stepped(&self, b: &Binding, now: f64, n: f64) -> f64 {
        let step = b.step.unwrap_or(1.0 / 128.0);
        let (lo, hi) = self.ends(b);
        let way = n * step * (hi - lo);
        if self.kind == Kind::Number {
            // (a number that was typed lies beyond the slider: it comes back from there, and goes no further)
            let beyond = self.law(b) == Law::Linear && (now - lo) * (now - hi) > 0.0;
            // (a click that is less than the number shows would be none, however often it comes)
            let unit = self.digits.map_or(0.0, |d| 10f64.powi(-(d as i32)));
            return match beyond {
                false if way != 0.0 && way.abs() < unit => self.fits((now + unit.copysign(way)).clamp(lo.min(hi), lo.max(hi))),
                false => self.value_at(b, self.at(b, now) + n * step),
                true if (now > lo.max(hi)) == (way > 0.0) => now,
                true => self.fits(now + way),
            };
        }
        let least = match (&self.kind, b.step) {
            (Kind::Switch | Kind::List(_), None) => n.abs().max(1.0),
            _ => 1.0,
        };
        let by = if way.abs() < least { least.copysign(n * (hi - lo)) } else { way };
        if n == 0.0 { now } else { self.fits((now + by).clamp(lo.min(hi), lo.max(hi))) }
    }
}
