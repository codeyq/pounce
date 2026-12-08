//! OpenFX plug-ins (image effects of versions 1.4 and 1.5), hosted in helper processes of their own: a plug-in that crashes or hangs takes only its
//! helper with it, its effect leaves the picture as it was and says why, and the plug-in is blocked until it changes or a person allows it again.
//!
//! * `installed` lists the bundles of the system's folder of OpenFX and of those that the person added (opens nothing); `probe` describes the plug-ins of a bundle
//!   in a helper and keeps what it found in a file, also when the helper crashed.
//! * `table` makes the parameter table (`pn_model::plugins`): the parameters of a plug-in are those of Pounce (keyframes, undo, inspector, MCP).
//! * `Instance` renders one effect of one timeline (`Whose`): pictures cross in shared memory, as Metal buffers where the plug-in renders with Metal; colours are
//!   converted by the caller into the space that the plug-in asked for (`colour`). There are as many as what is drawn now needs (`with`).
//! * A plug-in is an effect, a transition or a generator (`Kind`), or several of them, each with parameters of its own. An effect may have a second picture.
//! * Pictures are floats, halves or whole numbers of 16 and 8 bits, as the plug-in asks (`depth`).
//! * A plug-in hears of every change of its parameters before it is asked for anything else (`Instance::hear`), and what it sets in answer to an edit is set in the project.
//! * Overlays: the plug-in draws with the draw suite of 1.5 (`Prim`), Pounce draws that in the viewer; the pen in the viewer is given to it, and
//!   what it sets is set in the project.
#![allow(non_upper_case_globals)]
pub mod abi;
mod book;
pub mod colour;
pub mod host;
mod instance;
pub(crate) mod link;
pub mod props;
pub mod wire;

pub use host::Prim;
pub use book::{Blocked, Not, Seen, added, allow, block, block_by, blocked, changes, find, folders, forget, installed, known, known_as, lies_here, load_known, looked_at, now, probe, seen, set_folders, stamp_of, state, unseen};
pub use link::leave;
pub use instance::{Alpha, Busy, Instance, Opened, Rendered, Whose, drop_instances, instances, living, set_wait, wait, with};
use pn_base::Result;
pub use pn_model::plug::Kind;
use pn_model::{ParamDef, ParamSchema, ParamType};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::OnceLock;

/// One parameter of a plug-in, as it described it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Param {
    /// Its name in the plug-in.
    pub name: String,
    /// Its id in Pounce.
    pub pid: String,
    /// The type of OpenFX (`OfxParamTypeDouble`).
    pub ty: String,
    pub label: String,
    pub hint: String,
    pub def: Vec<f64>,
    pub text: String,
    pub min: Vec<f64>,
    pub max: Vec<f64>,
    pub dmin: Vec<f64>,
    pub dmax: Vec<f64>,
    pub choices: Vec<String>,
    /// Of a choice of strings: what each choice is called inside.
    pub enums: Vec<String>,
    pub parent: String,
    pub secret: bool,
    pub animates: bool,
    pub double_type: String,
    /// A place or a size in the picture whose default is a share of it: here it is percent of the frame, for the plug-in pixels.
    pub normalised: bool,
}
/// The types of numbers that are places or sizes in the picture, and the side of it that each value is of (0: its width, 1: its height).
pub(crate) const SPATIAL: [(&str, [usize; 2]); 6] = [
    ("OfxParamDoubleTypeX", [0, 0]),
    ("OfxParamDoubleTypeXAbsolute", [0, 0]),
    ("OfxParamDoubleTypeY", [1, 1]),
    ("OfxParamDoubleTypeYAbsolute", [1, 1]),
    ("OfxParamDoubleTypeXY", [0, 1]),
    ("OfxParamDoubleTypeXYAbsolute", [0, 1]),
];
impl Param {
    /// What one unit of Pounce is for the plug-in, in a picture of w×h.
    pub(crate) fn unit(&self, size: [f64; 2]) -> [f64; 4] {
        match SPATIAL.iter().find(|s| self.normalised && s.0 == self.double_type) {
            Some((_, of)) => [size[of[0]].max(1.0) / 100.0, size[of[1]].max(1.0) / 100.0, 1.0, 1.0],
            None => [1.0; 4],
        }
    }
    /// What is chosen of a choice of strings, by its name or by what it is called.
    pub fn choice(&self, said: &str) -> Option<&str> {
        let at = |l: &[String]| l.iter().position(|e| e == said);
        self.enums.get(at(&self.enums).or_else(|| at(&self.choices))?).map(String::as_str)
    }
    /// It has a value (groups, pages and buttons have none).
    pub fn valued(&self) -> bool {
        !matches!(self.ty.as_str(), abi::ParamTypeGroup | abi::ParamTypePage | abi::ParamTypePushButton)
    }
    pub fn comps(&self) -> usize {
        match self.ty.as_str() {
            abi::ParamTypeRGBA => 4,
            abi::ParamTypeRGB | abi::ParamTypeDouble3D | abi::ParamTypeInteger3D => 3,
            abi::ParamTypeDouble2D | abi::ParamTypeInteger2D => 2,
            abi::ParamTypeString | abi::ParamTypeCustom | abi::ParamTypeBytes => 0,
            _ => 1,
        }
    }
    pub fn text_like(&self) -> bool {
        matches!(self.ty.as_str(), abi::ParamTypeString | abi::ParamTypeCustom | abi::ParamTypeBytes)
    }
}
/// How a plug-in draws over the viewer.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Overlay {
    #[default]
    None,
    /// With the draw suite of OpenFX 1.5: Pounce draws it.
    Draws,
    /// With OpenGL, which Pounce does not offer.
    OpenGl,
}
/// One plug-in, as it described itself.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Plugin {
    pub id: String,
    pub bundle: PathBuf,
    pub version: [u32; 2],
    pub label: String,
    pub group: String,
    pub about: String,
    pub contexts: Vec<String>,
    /// What it is in Pounce, and the context of OpenFX that this is. A plug-in that is several things is listed once for each.
    pub kind: Kind,
    pub context: String,
    pub params: Vec<Param>,
    /// Clips of its input, the first is the picture of the effect; `optional` for each.
    pub inputs: Vec<(String, bool)>,
    /// Its second picture is a mask: numbers, no colours.
    pub data: bool,
    pub depths: Vec<String>,
    /// Parameters that change what pictures it asks for.
    pub slaves: Vec<String>,
    pub metal: bool,
    pub overlay: Overlay,
    /// Its style of colour management (`OfxImageEffectColourManagementCore`), "" for none.
    pub colour: String,
    pub threads: String,
    /// Why it cannot be used; "" = it can.
    pub problem: String,
}
impl Plugin {
    /// Effect id in projects.
    pub fn effect(&self) -> String {
        format!("{}{}", pn_model::plugins::OFX, self.id)
    }
    pub fn param(&self, pid: &str) -> Option<&Param> {
        self.params.iter().find(|p| p.pid == pid)
    }
    /// Choices that a project has and this version of the plug-in does not: parameter and choice. The default stands in for it.
    pub fn unknown<'a>(&'a self, set: &'a pn_model::ParamSet) -> impl Iterator<Item = (&'a str, &'a str)> {
        let of = self.params.iter().filter(|p| p.ty == abi::ParamTypeStrChoice).map(|p| (p, set.text(&p.pid)));
        of.filter(|(p, t)| !t.is_empty() && p.choice(t).is_none()).map(|(p, t)| (p.pid.as_str(), t))
    }
    /// The clip of its second picture, when it is an effect that takes one, and whether it can do without.
    pub fn second(&self) -> Option<(&str, bool)> {
        self.inputs.get(1).filter(|_| self.kind == Kind::Effect).map(|i| (i.0.as_str(), i.1))
    }
    /// Its buttons, in their order: parameter and words.
    pub fn buttons(&self) -> impl Iterator<Item = &Param> {
        self.params.iter().filter(|p| p.ty == abi::ParamTypePushButton && !p.secret)
    }
}
/// A depth of pictures as Metal has it; the order in which one is chosen. None: Pounce has none like it.
pub fn depth(name: &str) -> Option<pn_gpu::Fmt> {
    DEPTHS.iter().find(|d| d.0 == name).map(|d| d.1)
}
pub(crate) const DEPTHS: [(&str, pn_gpu::Fmt); 4] = [
    (abi::BitDepthFloat, pn_gpu::Fmt::RGBA32Float),
    (abi::BitDepthHalf, pn_gpu::Fmt::RGBA16Float),
    (abi::BitDepthShort, pn_gpu::Fmt::RGBA16Unorm),
    (abi::BitDepthByte, pn_gpu::Fmt::RGBA8Unorm),
];
/// Ids of Pounce for the parameters of a plug-in: their names where those are ids, unique, never one of Pounce's own (`mix`, the second picture, the course of transitions).
pub fn name_params(params: &mut [Param]) {
    let mut taken: Vec<String> = ["mix", pn_model::plugins::SECOND, "ease", "ease_from", "ease_to", "missing"].map(String::from).into();
    for p in params.iter_mut() {
        let mut id: String = p.name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
        if id.is_empty() || id.starts_with(|c: char| c.is_ascii_digit()) {
            id = format!("p_{id}")
        }
        let mut n = 1;
        let first = id.clone();
        while taken.contains(&id) {
            n += 1;
            id = format!("{first}_{n}")
        }
        taken.push(id.clone());
        p.pid = id;
    }
}
fn f32of(v: f64) -> f32 {
    v.clamp(-1e9, 1e9) as f32
}
/// The parameter table of a plug-in. Its colours, points and numbers are kept as the plug-in has them (a place whose default is a share of the picture in percent of
/// the frame); a choice of strings is kept by the name of its choice, so that it stays what it was when another version has more of them.
pub fn defs(p: &Plugin) -> Vec<ParamDef> {
    let course = |x: &Param| p.kind == Kind::Transition && x.name == abi::TransitionParam;
    let second = p.second().map(|_| pn_model::schemas::txt(pn_model::plugins::SECOND, "Second Picture", "第二画面", "plugin"));
    p.params
        .iter()
        .filter(|x| x.valued() && !course(x))
        .map(|x| {
            let at = |v: &Vec<f64>, i: usize, or: f64| v.get(i).or(v.first()).copied().unwrap_or(or);
            let ty = match x.ty.as_str() {
                abi::ParamTypeInteger => ParamType::Int,
                abi::ParamTypeBoolean => ParamType::Bool,
                abi::ParamTypeChoice => ParamType::Choice,
                abi::ParamTypeRGBA | abi::ParamTypeRGB => ParamType::Color,
                abi::ParamTypeDouble2D | abi::ParamTypeInteger2D => ParamType::Vec2,
                abi::ParamTypeDouble3D | abi::ParamTypeInteger3D => ParamType::Vec3,
                abi::ParamTypeString | abi::ParamTypeStrChoice | abi::ParamTypeCustom | abi::ParamTypeBytes => ParamType::Str,
                _ => ParamType::Float,
            };
            let choices: &'static [&'static str] = match ty {
                ParamType::Choice => Vec::leak(x.choices.iter().map(|c| pn_model::plugins::kept(c)).collect()),
                ParamType::Str if x.ty == abi::ParamTypeStrChoice => pn_model::plugins::named(x.enums.iter().zip(&x.choices)),
                _ => &[],
            };
            let (min, max) = match ty {
                ParamType::Choice => (0.0, x.choices.len().saturating_sub(1) as f32),
                ParamType::Bool => (0.0, 1.0),
                ParamType::Color => (f32of(at(&x.min, 0, -1e9)).min(0.0), f32of(at(&x.max, 0, 1e9)).max(1.0)),
                _ => (f32of(x.min.iter().copied().fold(f64::INFINITY, f64::min).min(at(&x.min, 0, -1e9))), f32of(x.max.iter().copied().fold(f64::NEG_INFINITY, f64::max).max(at(&x.max, 0, 1e9)))),
            };
            let (smin, smax) = match ty {
                ParamType::Float | ParamType::Int | ParamType::Vec2 | ParamType::Vec3 => (f32of(at(&x.dmin, 0, min as f64)).max(min), f32of(at(&x.dmax, 0, max as f64)).min(max)),
                _ => (min, max),
            };
            // (many say no limits: a slider has some, about its default)
            let d = f32of(at(&x.def, 0, 0.0));
            let far = if x.comps() > 1 { 2000.0 } else { 10.0f32 }.max(d.abs() * 10.0);
            let (smin, smax) = match smax - smin > 1e6 {
                true if x.normalised => (0.0, 100.0),
                true => ((d - far).max(min), (d + far).min(max)),
                false => (smin, smax),
            };
            let mut def = [0.0f32; 4];
            for (i, d) in def.iter_mut().enumerate().take(ty.comps().max(1)) {
                *d = f32of(at(&x.def, i, if ty == ParamType::Color && i == 3 { 1.0 } else { 0.0 }))
            }
            if x.ty == abi::ParamTypeRGB {
                def[3] = 1.0
            }
            ParamDef {
                id: pn_model::plugins::kept(&x.pid),
                en: pn_model::plugins::kept(if x.label.is_empty() { &x.name } else { &x.label }),
                zh: pn_model::plugins::kept(if x.label.is_empty() { &x.name } else { &x.label }),
                ty,
                def,
                min,
                max,
                smin,
                smax,
                unit: if x.normalised { "%" } else { "" },
                choices,
                group: if x.secret { pn_model::plugins::SECRET } else { "plugin" },
                auto: false,
            }
        })
        .chain(second)
        .collect()
}
/// Makes the parameter table of a plug-in that can be used.
pub fn table(p: &Plugin) -> Option<&'static ParamSchema> {
    if !p.problem.is_empty() {
        return None;
    }
    Some(pn_model::plugins::register_defs(p.kind, &p.effect(), &p.label, defs(p)))
}

// ------------------------------------------------------------------ helper
static HELPER: OnceLock<(PathBuf, Vec<String>, Vec<(String, String)>)> = OnceLock::new();
/// The program that hosts plug-ins, its arguments and what it needs in its environment (the application starts itself with `ofx-host`). `POUNCE_OFX_HOST`
/// names another one, for tests.
pub fn set_helper(program: PathBuf, args: &[&str], env: &[(&str, &str)]) {
    let _ = HELPER.set((program, args.iter().map(|s| s.to_string()).collect(), env.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()));
}
pub(crate) fn helper() -> Result<std::process::Command> {
    use pn_base::Context;
    if let Some(p) = pn_base::person::stand_in("POUNCE_OFX_HOST") {
        return Ok(std::process::Command::new(p));
    }
    let (p, a, e) = HELPER.get().context("no helper for OpenFX plug-ins here")?;
    let mut c = std::process::Command::new(p);
    c.args(a).envs(e.iter().map(|(a, b)| (a, b)));
    Ok(c)
}
/// Plug-ins can be hosted here.
pub fn available() -> bool {
    helper().is_ok()
}
/// A helper of this process still runs.
pub fn running(pid: u32) -> bool {
    // SAFETY: signal 0 only asks whether the process is there.
    pid > 0 && unsafe { libc::kill(pid as i32, 0) } == 0
}
