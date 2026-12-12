//! Plug-ins of pictures: a folder with a description, the words of it in English and Chinese, and kernels becomes an effect (of clips, tracks, grade nodes and
//! compositions), a transition or a generator, with the parameters, keyframes, schema and rows of the built-in ones. Here is what a plug-in says of itself, whether
//! it is sound, and which are known; where they lie and who reviewed them is `pn_engine::plug`, how they are drawn `pn_render::fx::plug`.
mod emit;
pub mod dctl;
pub mod kernel;
mod types;
use crate::params::{ParamDef, ParamSchema, ParamType};
use crate::schemas::fx_flags;
use kernel::{Field, Float, Program, Ty};
use pn_base::hash64;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

/// What such an effect, transition or generator is called in a project: `plug:org.example.bloom@2`, its id and the first number of its version.
pub const PLUG: &str = "plug:";
/// The format of the description.
pub const FORMAT: u32 = 1;
pub const MANIFEST: &str = "plugin.json";
pub const EXT: &str = "pounceplug";
pub const MAX_PARAMS: usize = 64;
pub const MAX_PASSES: usize = 8;
pub const MAX_PICTURES: usize = 4;
const MAX_CHOICES: usize = 64;
/// What every transition has.
const OF_TRANSITIONS: [&str; 4] = ["ease", "ease_from", "ease_to", "missing"];
/// The parameters that every transition ends with.
pub(crate) fn of_transitions() -> Vec<ParamDef> {
    OF_TRANSITIONS.iter().filter_map(|id| crate::schemas::transition("cross_dissolve")?.def(id).cloned()).collect()
}
/// How many pixels one of a 1080-line frame can be (`Pixel::px`): what loops are measured by.
pub const PIXEL_PX: [f32; 2] = [kernel::PIXEL[3].3[0] as f32, kernel::PIXEL[3].3[1] as f32];
/// Schemas stay for the life of the process: so many are made at most.
const MAX_SCHEMAS: usize = 4096;

/// English and Chinese.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Words {
    pub en: String,
    pub zh: String,
}
impl Words {
    fn problem(&self, what: &str, most: usize) -> Option<String> {
        if self.en.trim().is_empty() || self.zh.trim().is_empty() {
            return Some(format!("{what} has words in English and Chinese: {{\"en\": ..., \"zh\": ...}}"));
        }
        [&self.en, &self.zh].iter().any(|w| w.chars().count() > most || w.chars().any(char::is_control)).then(|| format!("the words of {what} have at most {most} characters, in one line"))
    }
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Effect,
    Transition,
    Generator,
}
impl Kind {
    pub fn word(self) -> &'static str {
        ["effect", "transition", "generator"][self as usize]
    }
    /// The pictures that it has.
    fn pictures(self) -> &'static [&'static str] {
        match self {
            Kind::Effect => &["source"],
            Kind::Transition => &["from", "to"],
            Kind::Generator => &[],
        }
    }
    fn categories(self) -> &'static [&'static str] {
        match self {
            Kind::Effect => &["blur", "sharpen", "stylize", "light", "film", "distort", "color", "matte", "restore", "art"],
            Kind::Transition => &["dissolve", "wipe", "motion", "light", "stylize"],
            Kind::Generator => &["color", "texture", "test", "utility"],
        }
    }
}
/// In which light an effect works: in that of the scene, before the picture is made for a display, or on the finished picture.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Light {
    #[default]
    Scene,
    Display,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Def {
    Bool(bool),
    Num(f32),
    List(Vec<f32>),
    Text(String),
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub id: String,
    pub name: Words,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Param {
    pub id: String,
    pub name: Words,
    #[serde(rename = "type")]
    pub ty: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Def>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f32>,
    /// From where to where its slider goes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slider: Option<[f32; 2]>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub unit: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<Choice>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pass {
    /// The function.
    pub kernel: String,
    /// What later passes call its picture; as its function when nothing is said.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Pictures of the plug-in (source; from and to) and of passes before it.
    #[serde(default)]
    pub inputs: Vec<String>,
    /// Its size, of the frame's.
    #[serde(default = "whole", skip_serializing_if = "is_whole")]
    pub scale: f32,
}
fn whole() -> f32 {
    1.0
}
fn is_whole(v: &f32) -> bool {
    *v == 1.0
}
/// What a plug-in says of itself (`plugin.json`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// The format.
    pub pounce_plugin: u32,
    pub id: String,
    pub version: String,
    pub kind: Kind,
    pub name: Words,
    #[serde(default, skip_serializing_if = "no_words")]
    pub about: Words,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub author: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub license: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub category: String,
    #[serde(default)]
    pub light: Light,
    /// It decides how much of the picture there is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alpha: bool,
    /// It moves by itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub animates: bool,
    #[serde(default)]
    pub params: Vec<Param>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub groups: BTreeMap<String, Words>,
    /// Files with kernels.
    #[serde(default = "kernels")]
    pub kernels: Vec<String>,
    /// Nothing is said: one, the function `shade` of the pictures of the plug-in.
    #[serde(default)]
    pub passes: Vec<Pass>,
}
fn no_words(w: &Words) -> bool {
    w.en.is_empty() && w.zh.is_empty()
}
fn kernels() -> Vec<String> {
    vec!["kernels.metal".into()]
}
impl Manifest {
    /// `[major, minor, patch]`.
    pub fn numbers(&self) -> Option<[u32; 3]> {
        version(&self.version)
    }
    pub fn key(&self) -> String {
        format!("{PLUG}{}@{}", self.id, self.numbers().unwrap_or_default()[0])
    }
}
pub fn version(s: &str) -> Option<[u32; 3]> {
    let v: Vec<u32> = s.split('.').map(|p| p.parse().ok().filter(|n: &u32| *n < 65536 && n.to_string() == p)).collect::<Option<_>>()?;
    v.try_into().ok()
}
/// Whose key it is: the id, and the first number of the version where it is said.
pub fn parts(key: &str) -> Option<(&str, Option<u32>)> {
    let k = key.strip_prefix(PLUG)?;
    match k.split_once('@') {
        None => Some((k, None)),
        Some((id, n)) => n.parse().ok().map(|n| (id, Some(n))),
    }
}
/// Lower-case words with points between them.
pub fn is_id(s: &str) -> bool {
    (3..=64).contains(&s.len()) && s.split('.').all(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') && !w.starts_with('-') && !w.ends_with('-'))
}
fn word(s: &str, most: usize) -> bool {
    (1..=most).contains(&s.len()) && s.as_bytes()[0].is_ascii_lowercase() && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}
/// What a pass reads.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Input {
    /// A picture of the plug-in.
    Own(usize),
    /// What a pass before it made.
    Pass(usize),
}
#[derive(Clone, Debug, PartialEq)]
pub struct Work {
    pub inputs: Vec<Input>,
    pub scale: f32,
    /// Of one of its own pixels.
    pub cost: kernel::Cost,
}
/// A sound plug-in: what it says of itself and what there is to draw.
#[derive(Clone, Debug)]
pub struct Package {
    pub manifest: Manifest,
    /// Its files with kernels, by name. None: they are sealed and nobody opened them.
    pub files: Option<BTreeMap<String, String>>,
    /// Of sealed kernels: the file as it lies there.
    pub sealed: String,
    pub works: Vec<Work>,
    /// What goes to the compiler; kernels are `pk_0`, `pk_1`, ...
    pub msl: Arc<str>,
    pub cost: kernel::Cost,
    /// Every pixel of it is made of the pixels that lie at its own place.
    pub pixelwise: bool,
}
impl Package {
    /// All that is in it, always the same for the same: a person reads and reviews exactly this.
    pub fn text(&self) -> String {
        let files = self.files.as_ref().filter(|_| self.sealed.is_empty());
        serde_json::to_string(&serde_json::json!({"plugin": self.manifest, "kernels": files, "sealed": self.sealed})).unwrap_or_default()
    }
    pub fn stamp(&self) -> u64 {
        hash64(self.text().as_bytes(), hash64(self.msl.as_bytes(), 0x706c_7567))
    }
    /// Reads a description and the kernels beside it: a sound one, or everything that is wrong with it.
    pub fn parse(manifest: &str, files: Option<BTreeMap<String, String>>, sealed: String) -> Result<Package, Vec<String>> {
        let mut m: Manifest = serde_json::from_str(manifest).map_err(|e| vec![format!("{MANIFEST}: {e}")])?;
        if m.passes.is_empty() {
            m.passes = vec![Pass { kernel: "shade".into(), name: String::new(), inputs: m.kind.pictures().iter().map(|s| s.to_string()).collect(), scale: 1.0 }]
        }
        let mut bad = says(&m);
        let names: Vec<&String> = m.kernels.iter().collect();
        if let Some(f) = &files {
            for n in &names {
                if !f.contains_key(*n) {
                    bad.push(format!("{MANIFEST}: kernels: there is no file '{n}'"))
                }
            }
        }
        // (where the description is wrong, the kernels cannot be judged)
        if !bad.is_empty() {
            return Err(bad);
        }
        let mut works = vec![];
        wired(&m, &mut works, &mut bad);
        let mut p = Package { manifest: m, files, sealed, works, msl: "".into(), cost: Default::default(), pixelwise: false };
        if bad.is_empty()
            && let Some(f) = p.files.clone()
        {
            match p.kernels(&f) {
                Ok(()) => {}
                Err(e) => bad.extend(e),
            }
        }
        if bad.is_empty() { Ok(p) } else { Err(bad) }
    }
    fn kernels(&mut self, files: &BTreeMap<String, String>) -> Result<(), Vec<String>> {
        let m = &self.manifest;
        // one file after the other is one text: where something is wrong is told by its own
        let mut text = String::new();
        let mut starts = vec![];
        for n in &m.kernels {
            starts.push((text.matches('\n').count() as u32, n));
            text.push_str(&files[n]);
            text.push('\n')
        }
        let said = |p: kernel::Problem| {
            let (from, n) = starts.iter().rev().find(|s| s.0 < p.line).copied().unwrap_or((0, &m.kernels[0]));
            format!("{n}: {}", kernel::Problem { line: p.line - from, ..p })
        };
        let program = kernel::parse(&text, &fields(m)).map_err(|p| vec![said(p)])?;
        let (mut bad, mut entries, mut cost, mut every, mut works) = (vec![], vec![], kernel::Cost::default(), true, self.works.clone());
        for (i, p) in m.passes.iter().enumerate() {
            let Some(k) = program.function(&p.kernel) else {
                let have: Vec<&str> = program.functions.iter().map(|f| f.name.as_str()).collect();
                bad.push(format!("{MANIFEST}: pass {}: there is no function '{}': {}", i + 1, p.kernel, have.join(", ")));
                continue;
            };
            let f = &program.functions[k];
            match f.pictures() {
                Err(e) => bad.push(said(kernel::Problem { kind: kernel::Fault::Type, line: f.at().0, column: f.at().1, message: e })),
                Ok(n) if n != p.inputs.len() => bad.push(format!("{MANIFEST}: pass {}: {} takes {n} pictures, the pass has {}", i + 1, p.kernel, p.inputs.len())),
                Ok(_) => {}
            }
            let area = (p.scale * p.scale) as f64;
            cost.work += (f.cost.work as f64 * area).ceil() as u64;
            cost.reads += (f.cost.reads as f64 * area).ceil() as u64;
            cost.out += f.cost.out;
            every &= p.scale == 1.0 && program.pixelwise(k);
            works.get_mut(i).into_iter().for_each(|w| w.cost = f.cost);
            entries.push(k)
        }
        for (what, is, most) in [("operations", cost.work, kernel::MAX_WORK), ("readings of pictures", cost.reads, kernel::MAX_READS), ("parts when every call is written out", cost.out, kernel::MAX_OUT)] {
            if is > most {
                bad.push(format!("{MANIFEST}: the passes together take {is} {what} for a pixel, at most {most} are possible"))
            }
        }
        if !bad.is_empty() {
            return Err(bad);
        }
        self.msl = program.msl(&entries).into();
        (self.cost, self.pixelwise, self.works) = (cost, every, works);
        Ok(())
    }
    /// The same of one file: kernels whose first comment holds the description, in braces; without one it says nothing but its name.
    pub fn parse_file(name: &str, text: &str) -> Result<Package, Vec<String>> {
        let stem = name.trim_end_matches(".metal");
        let said = text.trim_start().strip_prefix("/*").and_then(|t| t.split_once("*/")).map(|t| t.0.trim()).filter(|t| t.starts_with('{'));
        let mut v: serde_json::Value = match said {
            Some(t) => serde_json::from_str(t).map_err(|e| vec![format!("{name}: the description in its first comment: {e}")])?,
            None => serde_json::json!({}),
        };
        let Some(o) = v.as_object_mut() else { return Err(vec![format!("{name}: the description in its first comment is an object")]) };
        if o.contains_key("kernels") {
            return Err(vec![format!("{name}: kernels: they are in this file")]);
        }
        let id: String = stem.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let id = id.trim_matches('-');
        let plain: serde_json::Value = serde_json::json!({"pounce_plugin": FORMAT, "id": format!("shader.{}", if id.is_empty() { "untitled" } else { id }), "version": "1.0.0", "kind": "effect", "name": {"en": stem, "zh": stem}, "category": "color"});
        for (k, x) in plain.as_object().into_iter().flatten() {
            // (the category is one of effects)
            if k != "category" || !o.contains_key("kind") || o["kind"] == "effect" {
                o.entry(k.clone()).or_insert_with(|| x.clone());
            }
        }
        let file = "kernels.metal".to_string();
        Package::parse(&v.to_string(), Some([(file.clone(), text.to_string())].into()), String::new()).map_err(|e| e.into_iter().map(|e| e.replace(&file, name).replace(MANIFEST, name)).collect())
    }
    /// A DCTL file (`dctl`).
    pub fn parse_dctl(name: &str, text: &str) -> Result<Package, Vec<String>> {
        let metal = dctl::to_metal(name, text).map_err(|v| v.into_iter().map(|e| format!("{name}: {e}")).collect::<Vec<_>>())?;
        Package::parse_file(name, &metal)
    }
    /// What is different from an older one of the same major version that projects use; empty: whatever names that one can have this one.
    pub fn breaks(&self, old: &Manifest) -> Vec<String> {
        let m = &self.manifest;
        let mut v = vec![];
        if m.kind != old.kind {
            v.push(format!("it was a {}", old.kind.word()))
        }
        for p in &old.params {
            match m.params.iter().find(|x| x.id == p.id) {
                None => v.push(format!("the parameter '{}' is gone", p.id)),
                Some(x) if x.ty != p.ty => v.push(format!("the parameter '{}' was a {}", p.id, p.ty)),
                Some(x) if x.unit != p.unit => v.push(format!("the parameter '{}' was in '{}'", p.id, p.unit)),
                Some(x) if !p.choices.iter().map(|c| &c.id).eq(x.choices.iter().map(|c| &c.id).take(p.choices.len())) => v.push(format!("the choices of '{}' are others, or in another order", p.id)),
                _ => {}
            }
        }
        v
    }
}
impl Program {
    /// Every pixel is made of what lies at its own place: pictures are read at `at.uv`, and nothing else of the place is looked at.
    fn pixelwise(&self, entry: usize) -> bool {
        use kernel::{Arg, E, Ex, PIXEL, S, Step};
        // (functions that are given a place may read anywhere)
        fn ex(p: &Program, x: &Ex, seen: &mut Vec<usize>) -> bool {
            let mut all = |v: &[&Ex]| v.iter().all(|x| ex(p, x, seen));
            match &x.e {
                E::F(_) | E::I(_) | E::B(_) | E::Local(_) | E::Const(_) | E::Param(_) => true,
                E::Pixel(k) => !matches!(PIXEL[*k].0, "uv" | "position" | "size"),
                E::Element { index, .. } => all(&[index]),
                E::Neg(a) | E::Not(a) | E::Inv(a) | E::Conv(a) | E::Swizzle(a, _) | E::Transpose(a) | E::Determinant(a) => all(&[a]),
                E::At(a, b) | E::Bin(_, a, b) => all(&[a, b]),
                E::Cond(a, b, c) | E::Select(a, b, c) => all(&[a, b, c]),
                E::Make(v) | E::Fun(_, v) => all(&v.iter().collect::<Vec<_>>()),
                E::Read(kernel::Read::Sample | kernel::Read::Zero, _, v) => matches!(v.as_slice(), [Ex { e: E::Pixel(k), .. }] if PIXEL[*k].0 == "uv"),
                E::Read(..) => false,
                E::Call(k, v) => v.iter().all(|a| if let Arg::Value(x) = a { ex(p, x, seen) } else { true }) && function(p, *k, seen),
            }
        }
        fn list(p: &Program, l: &[S], seen: &mut Vec<usize>) -> bool {
            l.iter().all(|s| match s {
                S::Let(_, x) | S::Return(x) => x.as_ref().is_none_or(|x| ex(p, x, seen)),
                S::Array(_, v) => v.iter().all(|x| ex(p, x, seen)),
                S::Set(at, x) => ex(p, x, seen) && at.path.iter().all(|s| if let Step::Index(i, _) = s { ex(p, i, seen) } else { true }),
                S::If(c, a, b) => ex(p, c, seen) && list(p, a, seen) && list(p, b, seen),
                S::For { from, to, body, .. } => ex(p, from, seen) && ex(p, to, seen) && list(p, body, seen),
                S::Break | S::Continue => true,
                S::Do(x) => ex(p, x, seen),
                S::Block(v) => list(p, v, seen),
            })
        }
        fn function(p: &Program, k: usize, seen: &mut Vec<usize>) -> bool {
            if seen.contains(&k) {
                return true;
            }
            seen.push(k);
            list(p, &p.functions[k].body, seen)
        }
        function(self, entry, &mut vec![])
    }
}
/// What is wrong with what it says, without its kernels.
fn says(m: &Manifest) -> Vec<String> {
    let mut v: Vec<String> = vec![];
    if m.pounce_plugin != FORMAT {
        v.push(format!("pounce_plugin is {FORMAT} (the format), not {}", m.pounce_plugin));
        return v.into_iter().map(|x| format!("{MANIFEST}: {x}")).collect();
    }
    if !is_id(&m.id) {
        v.push(format!("id: '{}' is none: 3 to 64 lower-case letters, digits and -, with points between words (org.example.bloom)", m.id))
    }
    if m.numbers().is_none() {
        v.push(format!("version: '{}' is none: three numbers, as in 1.0.0", m.version))
    }
    v.extend(m.name.problem("name", 60));
    if !no_words(&m.about) {
        v.extend(m.about.problem("about", 400))
    }
    if m.author.chars().count() > 120 || m.license.chars().count() > 120 {
        v.push("author and license have at most 120 characters".into())
    }
    if !m.category.is_empty() && !m.kind.categories().contains(&m.category.as_str()) {
        v.push(format!("category: '{}' is none of {}: {}", m.category, if m.kind == Kind::Effect { "an effect" } else { m.kind.word() }, m.kind.categories().join(", ")))
    }
    if m.kind != Kind::Effect && m.light != Light::Scene {
        v.push("light is for effects".into())
    }
    if m.params.len() > MAX_PARAMS {
        v.push(format!("params: at most {MAX_PARAMS}"))
    }
    let mut ids = vec!["mix"];
    ids.extend(OF_TRANSITIONS);
    for p in &m.params {
        let at = format!("params: '{}'", p.id);
        if !word(&p.id, 32) {
            v.push(format!("{at}: an id has 1 to 32 lower-case letters, digits and _, a letter first"))
        }
        if ids.contains(&p.id.as_str()) {
            v.push(format!("{at}: there are two, or it is one that every effect has"))
        }
        ids.push(&p.id);
        v.extend(p.name.problem(&format!("{at}: name"), 40));
        if !p.group.is_empty() && !m.groups.contains_key(&p.group) {
            v.push(format!("{at}: there is no group '{}' in groups", p.group))
        }
        if let Err(e) = def(p, "") {
            v.push(format!("{at}: {e}"))
        }
    }
    for (g, w) in &m.groups {
        if !word(g, 32) {
            v.push(format!("groups: '{g}': an id has 1 to 32 lower-case letters, digits and _"))
        }
        v.extend(w.problem(&format!("groups: '{g}'"), 40))
    }
    if m.kernels.is_empty() || m.kernels.len() > 16 {
        v.push("kernels: 1 to 16 files".into())
    }
    for k in &m.kernels {
        let plain = k.len() <= 64 && k.ends_with(".metal") && k.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.')) && !k.starts_with('.');
        if !plain {
            v.push(format!("kernels: '{k}' is no file of the plug-in: a name that ends with .metal, in its folder"))
        }
    }
    if m.passes.is_empty() || m.passes.len() > MAX_PASSES {
        v.push(format!("passes: 1 to {MAX_PASSES}"))
    }
    v.into_iter().map(|x| format!("{MANIFEST}: {x}")).collect()
}
/// The passes and what they read.
fn wired(m: &Manifest, out: &mut Vec<Work>, bad: &mut Vec<String>) {
    let own = m.kind.pictures();
    let mut names: Vec<&str> = vec![];
    for (i, p) in m.passes.iter().enumerate() {
        let at = format!("{MANIFEST}: pass {}", i + 1);
        let mut inputs = vec![];
        if p.inputs.len() > MAX_PICTURES {
            bad.push(format!("{at}: a pass reads at most {MAX_PICTURES} pictures"))
        }
        for n in &p.inputs {
            let found = own.iter().position(|o| o == n).map(Input::Own).or_else(|| names.iter().position(|o| o == n).map(Input::Pass));
            match found {
                Some(x) => inputs.push(x),
                None => bad.push(format!("{at}: there is no picture '{n}': {}", own.iter().chain(&names).copied().collect::<Vec<_>>().join(", "))),
            }
        }
        if !(p.scale >= 1.0 / 64.0 && p.scale <= 1.0) {
            bad.push(format!("{at}: scale is 1/64 to 1, of the frame"))
        }
        if i + 1 == m.passes.len() && p.scale != 1.0 {
            bad.push(format!("{at}: the last one has the size of the frame"))
        }
        let name = if p.name.is_empty() { p.kernel.as_str() } else { p.name.as_str() };
        if own.contains(&name) || names.contains(&name) {
            bad.push(format!("{at}: there is a picture '{name}' already; give this one a name"))
        }
        names.push(name);
        out.push(Work { inputs, scale: p.scale, cost: Default::default() })
    }
}
fn fields(m: &Manifest) -> Vec<Field> {
    m.params
        .iter()
        .filter_map(|p| {
            let d = def(p, "").ok()?;
            let (ty, range) = match d.ty {
                ParamType::Bool => (kernel::BOOL, [0.0, 1.0]),
                ParamType::Int | ParamType::Choice => (kernel::INT, [d.min as f64, d.max as f64]),
                ParamType::Color => (Ty::V(Float, 4), [-1e6, 1e6]),
                t => (Ty::of(Float, t.comps()), [d.min as f64, d.max as f64]),
            };
            Some(Field { name: p.id.clone(), ty, range })
        })
        .collect()
}
fn keep(s: &str) -> &'static str {
    Box::leak(s.to_string().into_boxed_str())
}
/// A parameter as the rest of Pounce has it; what is kept for good is what is said (`key` of the plug-in, "" = it is only looked at).
fn def(p: &Param, key: &str) -> Result<ParamDef, String> {
    let ty = match p.ty.as_str() {
        "float" => ParamType::Float,
        "int" => ParamType::Int,
        "bool" => ParamType::Bool,
        "choice" => ParamType::Choice,
        "angle" => ParamType::Angle,
        "color" => ParamType::Color,
        "vec2" => ParamType::Vec2,
        "vec3" => ParamType::Vec3,
        "vec4" => ParamType::Vec4,
        t => return Err(format!("there is no type '{t}': float, int, bool, choice, angle, color, vec2, vec3, vec4")),
    };
    const UNITS: [&str; 8] = ["", "%", "px@1080", "°", "Hz", "s", "stops", "dB"];
    if !UNITS.contains(&p.unit.as_str()) {
        return Err(format!("there is no unit '{}': {}", p.unit, UNITS[1..].join(", ")));
    }
    let limits = matches!(ty, ParamType::Float | ParamType::Int | ParamType::Vec2 | ParamType::Vec3 | ParamType::Vec4);
    if !limits && (p.min.is_some() || p.max.is_some() || p.slider.is_some() || !p.unit.is_empty()) {
        return Err(format!("the type {} has no limits and no unit of its own", p.ty));
    }
    if (ty == ParamType::Choice) == p.choices.is_empty() {
        return Err(if ty == ParamType::Choice { "a choice has choices: [{\"id\": ..., \"name\": ...}]".into() } else { format!("the type {} has no choices", p.ty) });
    }
    let (min, max, unit) = match ty {
        ParamType::Bool | ParamType::Color => (0.0, 1.0, ""),
        ParamType::Angle => (-36000.0, 36000.0, "°"),
        ParamType::Choice => (0.0, (p.choices.len() - 1) as f32, ""),
        _ => match (p.min, p.max) {
            (Some(a), Some(b)) if a < b && a.abs() <= 1e6 && b.abs() <= 1e6 => (a, b, p.unit.as_str()),
            (Some(_), Some(_)) => return Err("min is below max, both between -1000000 and 1000000".into()),
            _ => return Err("it has min and max".into()),
        },
    };
    if ty == ParamType::Choice {
        if p.choices.len() > MAX_CHOICES {
            return Err(format!("at most {MAX_CHOICES} choices"));
        }
        for (i, c) in p.choices.iter().enumerate() {
            if !word(&c.id, 32) || p.choices[..i].iter().any(|x| x.id == c.id) {
                return Err(format!("the choice '{}': ids are words of lower-case letters, digits and _, each once", c.id));
            }
            if let Some(e) = c.name.problem(&format!("the choice '{}'", c.id), 40) {
                return Err(e);
            }
        }
    }
    let [smin, smax] = match (ty, p.slider) {
        (_, Some([a, b])) if a < b && a >= min && b <= max => [a, b],
        (_, Some(_)) => return Err("slider lies between min and max".into()),
        (ParamType::Angle, None) => [-180.0, 180.0],
        _ => [min, max],
    };
    let n = ty.comps();
    let mut d = [0.0f32; 4];
    match (&p.default, ty) {
        (None, ParamType::Color) => d = [1.0; 4],
        (None, _) => d[..n].fill(0.0f32.clamp(min, max)),
        (Some(Def::Bool(b)), ParamType::Bool) => d[0] = *b as u8 as f32,
        (Some(Def::Text(t)), ParamType::Choice) => d[0] = p.choices.iter().position(|c| c.id == *t).ok_or_else(|| format!("the default '{t}' is no choice of it"))? as f32,
        (Some(Def::Num(v)), ParamType::Float | ParamType::Int | ParamType::Angle) => d[0] = *v,
        (Some(Def::List(l)), ParamType::Color) if l.len() == 3 => d = [l[0], l[1], l[2], 1.0],
        (Some(Def::List(l)), _) if l.len() == n && n > 1 => d[..n].copy_from_slice(l),
        (Some(_), _) => return Err(format!("its default is none of the type {}", p.ty)),
    }
    if d[..n].iter().any(|v| !v.is_finite() || *v < min || *v > max) || ty == ParamType::Int && d[0].fract() != 0.0 {
        return Err("its default lies outside of its limits".into());
    }
    let (id, en, zh, unit, group, choices): (&'static str, &'static str, &'static str, &'static str, &'static str, &'static [&'static str]) = if key.is_empty() {
        ("", "", "", "", "", &[])
    } else {
        let group = if p.group.is_empty() { "values" } else { keep(&format!("{key}/{}", p.group)) };
        let choices: &'static [&'static str] = Vec::leak(p.choices.iter().map(|c| keep(&c.id)).collect::<Vec<_>>());
        (keep(&p.id), keep(&p.name.en), keep(&p.name.zh), keep(unit), group, choices)
    };
    Ok(ParamDef { id, en, zh, ty, def: d, min, max, smin, smax, unit, choices, group, auto: false })
}

// ------------------------------------------------------------------ those that are known
/// A plug-in that is here.
#[derive(Clone, Debug)]
pub struct Plugin {
    pub key: String,
    pub schema: &'static ParamSchema,
    pub package: Arc<Package>,
    pub stamp: u64,
    /// A person has reviewed exactly this on this Mac. One that was not is known, and not drawn.
    pub reviewed: bool,
    /// Its kernels are sealed and were not opened here.
    pub shut: bool,
    /// Why what lies there now is not what is drawn, or why nothing is.
    pub problem: String,
}
impl Plugin {
    /// It can be drawn.
    pub fn runs(&self) -> bool {
        self.reviewed && !self.shut && !self.package.msl.is_empty()
    }
    /// Why it is not drawn, in words that follow on its name.
    pub fn why(&self) -> Option<&'static str> {
        match () {
            _ if self.runs() => None,
            _ if self.shut => Some("is sealed, and its password was not given on this Mac"),
            _ if !self.reviewed => Some("was not reviewed on this Mac as it is now"),
            _ => Some("has no kernels"),
        }
    }
}
type All = Arc<HashMap<String, Arc<Plugin>>>;
#[derive(Default)]
struct Table {
    all: All,
    /// Words of choices and of groups, by what they are called in a schema.
    words: HashMap<(usize, usize), Words>,
    groups: HashMap<String, Words>,
    schemas: usize,
}
static COUNT: AtomicUsize = AtomicUsize::new(0);
fn table() -> &'static RwLock<Table> {
    static T: OnceLock<RwLock<Table>> = OnceLock::new();
    T.get_or_init(Default::default)
}
thread_local! { static BOUND: std::cell::RefCell<Option<All>> = const { std::cell::RefCell::new(None) } }
/// The plug-ins as they were at some moment.
#[derive(Clone)]
pub struct State(All);
/// As they are now; of a thread that is bound, as they are for it.
pub fn now() -> State {
    State(BOUND.with_borrow(|b| b.clone()).unwrap_or_else(|| table().read().unwrap_or_else(|e| e.into_inner()).all.clone()))
}
/// For as long as it lives, this thread knows the plug-ins of one moment, whatever is put in, followed, reviewed or taken out meanwhile: what is made of many
/// pictures is of one state. It does not leave its thread.
pub struct Bound(Option<All>, std::marker::PhantomData<*const ()>);
impl State {
    pub fn bind(&self) -> Bound {
        Bound(BOUND.replace(Some(self.0.clone())), std::marker::PhantomData)
    }
}
impl Drop for Bound {
    fn drop(&mut self) {
        BOUND.set(self.0.take())
    }
}
/// There are some at all: what runs on every frame asks this first.
pub fn any() -> bool {
    COUNT.load(Ordering::Acquire) > 0 || BOUND.with_borrow(|b| b.as_ref().is_some_and(|m| !m.is_empty()))
}
pub fn find(key: &str) -> Option<Arc<Plugin>> {
    if !key.starts_with(PLUG) || !any() {
        return None;
    }
    now().0.get(key).cloned()
}
// ------------------------------------------------------------------ what is compiled apart now
/// Reviewed, and compiled apart now when the program begins (it was reviewed before an update of macOS, or before Pounce kept what it compiled): not drawn
/// until it is ready.
static COMPILING: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(vec![]);
static READY: std::sync::Condvar = std::sync::Condvar::new();
pub fn compiling(key: &str) -> bool {
    any() && COMPILING.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|k| k == key)
}
pub fn set_compiling(key: &str, on: bool) {
    let mut v = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    v.retain(|k| k != key);
    if on {
        v.push(key.into())
    }
    READY.notify_all()
}
/// Waits while it is compiled apart, at most `most`; whether it is done.
pub fn when_compiled(key: &str, most: std::time::Duration) -> bool {
    let g = COMPILING.lock().unwrap_or_else(|e| e.into_inner());
    let (g, _) = READY.wait_timeout_while(g, most, |v| v.iter().any(|k| k == key)).unwrap_or_else(|e| e.into_inner());
    !g.iter().any(|k| k == key)
}
/// What it is made of, as a number; 0: there is none of that name, or it is not drawn.
pub fn stamp_of(key: &str) -> u64 {
    find(key).filter(|p| p.runs() && !compiling(key)).map_or(0, |p| p.stamp)
}
/// The key that a name stands for: `plug:id` is the newest version of it.
pub fn named(name: &str) -> Option<String> {
    let (id, major) = parts(name)?;
    if major.is_some() {
        return Some(name.into());
    }
    now().0.values().filter(|p| p.package.manifest.id == id).max_by_key(|p| p.package.manifest.numbers()).map(|p| p.key.clone())
}
pub fn all() -> Vec<Arc<Plugin>> {
    if !any() {
        return vec![];
    }
    let mut v: Vec<_> = now().0.values().cloned().collect();
    v.sort_by(|a, b| a.key.cmp(&b.key));
    v
}
/// The schemas of those of a kind.
pub fn schemas(kind: Kind) -> Vec<&'static ParamSchema> {
    all().into_iter().filter(|p| p.package.manifest.kind == kind).map(|p| p.schema).collect()
}
pub fn schema(key: &str, kind: Kind) -> Option<&'static ParamSchema> {
    find(key).filter(|p| p.package.manifest.kind == kind).map(|p| p.schema)
}
/// The words of a choice of a plug-in.
pub fn choice_words(d: &ParamDef, id: &str) -> Option<Words> {
    if !any() {
        return None;
    }
    let i = d.choices.iter().position(|c| *c == id)?;
    table().read().unwrap_or_else(|e| e.into_inner()).words.get(&(d.choices.as_ptr() as usize, i)).cloned()
}
pub fn group_words(id: &str) -> Option<Words> {
    if !any() || !id.starts_with(PLUG) {
        return None;
    }
    table().read().unwrap_or_else(|e| e.into_inner()).groups.get(id).cloned()
}
/// Makes a plug-in known, or what is known of it another one. What it is drawn with is that of `package`.
pub fn register(package: Package, reviewed: bool, problem: String) -> Result<Arc<Plugin>, String> {
    let key = package.manifest.key();
    let mut t = table().write().unwrap_or_else(|e| e.into_inner());
    let old = t.all.get(&key).cloned();
    let schema = match &old {
        Some(o) if same(&o.package, &package) => o.schema,
        _ => {
            if t.schemas >= MAX_SCHEMAS {
                return Err("too many plug-ins were looked at since Pounce was started: start it again".into());
            }
            t.schemas += 1;
            made(&package, &key, &mut t)
        }
    };
    let p = Arc::new(Plugin { schema, stamp: package.stamp(), reviewed, shut: package.files.is_none(), problem, key: key.clone(), package: Arc::new(package) });
    Arc::make_mut(&mut t.all).insert(key, p.clone());
    COUNT.store(t.all.len(), Ordering::Release);
    Ok(p)
}
pub fn forget(key: &str) {
    let mut t = table().write().unwrap_or_else(|e| e.into_inner());
    Arc::make_mut(&mut t.all).remove(key);
    COUNT.store(t.all.len(), Ordering::Release)
}
/// Whether the schema of one is that of the other.
fn same(a: &Package, b: &Package) -> bool {
    let (x, y) = (&a.manifest, &b.manifest);
    (&x.params, &x.groups, &x.name, x.kind, &x.category, x.alpha, x.animates, a.pixelwise) == (&y.params, &y.groups, &y.name, y.kind, &y.category, y.alpha, y.animates, b.pixelwise)
}
fn made(p: &Package, key: &str, t: &mut Table) -> &'static ParamSchema {
    let m = &p.manifest;
    let mut defs: Vec<ParamDef> = vec![];
    for x in &m.params {
        // (they were looked at before)
        let Ok(d) = def(x, key) else { continue };
        for (i, c) in x.choices.iter().enumerate() {
            t.words.insert((d.choices.as_ptr() as usize, i), c.name.clone());
        }
        defs.push(d)
    }
    for (g, w) in &m.groups {
        t.groups.insert(format!("{key}/{g}"), w.clone());
    }
    if m.kind == Kind::Effect {
        defs.push(crate::schemas::f("mix", "Mix", "混合", 100., [0., 100.], [0., 100.], "%", "output"))
    }
    if m.kind == Kind::Transition {
        // its course, and what stands in for media that is not there, as of every transition
        defs.extend(of_transitions())
    }
    let on = |b: bool, f: u32| if b { f } else { 0 };
    let flags = on(m.alpha, fx_flags::ALPHA) | on(m.animates, fx_flags::ANIMATES) | on(p.pixelwise, fx_flags::PIXELWISE) | on(m.kind == Kind::Generator, fx_flags::GENERATIVE);
    let category = if m.category.is_empty() { m.kind.categories()[if m.kind == Kind::Effect { 2 } else { 0 }] } else { m.kind.categories().iter().find(|c| **c == m.category).copied().unwrap_or("stylize") };
    Box::leak(Box::new(ParamSchema { id: keep(key), en: keep(&m.name.en), zh: keep(&m.name.zh), category, defs: Vec::leak(defs), flags }))
}
