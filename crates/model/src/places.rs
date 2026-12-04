//! Every file outside of a project that the project names: media, proxies, LUTs, pictures of stills. One list of these places for everything
//! that has to find, copy, rename or leave out files; and what makes a project independent of where it lies:
//!  - media below the project's folder are also named relative to it ("rel" of the item),
//!  - the same for LUTs and pictures ("places" of the project: absolute → relative),
//!  - rules of this Mac that say where a volume is now (`Rules`).
use crate::comp::Comp;
use crate::model::*;
use crate::params::ParamSet;
use crate::story::Story;
use parking_lot::RwLock;
use pn_base::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// What a place holds.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    Media,
    Proxy,
    Lut,
    /// The picture of a still; cover and watermark of a render; between the letters of a title.
    Picture,
    /// The impulse response of a convolution.
    Response,
    /// A file of things in space.
    Model,
    /// A folder that LUTs are looked for in.
    LutFolder,
    /// Where a render goes: nothing is read there.
    Render,
}
impl Place {
    /// Read when the project is opened or rendered.
    pub fn read(self) -> bool {
        !matches!(self, Place::LutFolder | Place::Render)
    }
}
/// A file name, not something built in and not nothing.
pub fn is_file_name(s: &str) -> bool {
    !s.is_empty() && !s.starts_with("builtin:")
}
type See<'a> = dyn FnMut(Place, &str) -> Option<String> + 'a;

fn ask(k: Place, s: &str, see: &mut See) -> Option<String> {
    if is_file_name(s) { see(k, s).filter(|n| n != s) } else { None }
}
fn text(k: Place, s: &mut String, see: &mut See) -> bool {
    match ask(k, s, see) {
        Some(n) => {
            *s = n;
            true
        }
        None => false,
    }
}
fn pipeline(l: &mut ColorPipeline, see: &mut See) -> bool {
    let a = text(Place::Lut, &mut l.lut, see);
    text(Place::Lut, &mut l.look, see) || a
}
fn param(s: &mut ParamSet, id: &str, k: Place, see: &mut See) -> bool {
    let mut t = s.text(id).to_string();
    let hit = text(k, &mut t, see);
    if hit {
        s.set_text(id, &t);
    }
    hit
}
fn effects(v: &mut [Effect], see: &mut See) -> bool {
    let mut hit = false;
    for e in v.iter_mut().filter(|e| e.kind == "lut") {
        hit |= param(&mut e.params, "path", Place::Lut, see);
    }
    hit
}
/// Effects of sound.
fn heard(v: &mut [Effect], see: &mut See) -> bool {
    let mut hit = false;
    for e in v.iter_mut().filter(|e| e.kind == "convolution") {
        hit |= param(&mut e.params, "ir", Place::Response, see);
    }
    hit
}
/// A grade that names a file; nearly none does.
fn names(g: &Grade) -> bool {
    !g.pipeline.lut.is_empty() || !g.pipeline.look.is_empty() || g.nodes.iter().any(|x| !x.lut.is_empty() || x.fx == "lut")
}
fn grade(g: &mut Arc<Grade>, see: &mut See) -> bool {
    if !names(g) {
        return false;
    }
    let mut n = Grade::clone(g);
    let mut hit = pipeline(&mut n.pipeline, see);
    for x in &mut n.nodes {
        hit |= text(Place::Lut, &mut x.lut, see);
        if x.fx == "lut" {
            hit |= param(&mut x.params, "path", Place::Lut, see);
        }
    }
    if hit {
        *g = Arc::new(n);
    }
    hit
}
fn grades<'a>(v: impl Iterator<Item = &'a mut Arc<Grade>>, see: &mut See) -> bool {
    let mut hit = false;
    for g in v {
        hit |= grade(g, see);
    }
    hit
}
/// Pictures between letters.
fn runs(v: &mut [crate::rich::TextRun], see: &mut See) -> bool {
    let mut hit = false;
    for r in v {
        hit |= text(Place::Picture, &mut r.image, see);
    }
    hit
}
fn clip(c: &mut ClipRef, see: &mut See) -> bool {
    if !c.grade.iter().chain(&c.versions).any(|g| names(g)) && c.runs.iter().all(|r| r.image.is_empty()) && !c.fx.iter().any(|e| e.kind == "lut") && !c.afx.iter().any(|e| e.kind == "convolution") {
        return false;
    }
    let mut n = Clip::clone(c);
    let hit = grades(n.grade.iter_mut().chain(&mut n.versions), see) | effects(&mut n.fx, see) | heard(&mut n.afx, see) | runs(&mut n.runs, see);
    if hit {
        *c = Arc::new(n);
    }
    hit
}
/// LUTs of a composition: of its correctors, and effects that are one.
fn graph(c: &mut Comp, see: &mut See) -> bool {
    let mut hit = false;
    for n in &mut c.nodes {
        hit |= text(Place::Lut, &mut n.lut, see) | runs(&mut n.runs, see);
        if n.kind == "fx.lut" {
            hit |= param(&mut n.params, "path", Place::Lut, see);
        }
        if n.kind == "3d.model" {
            hit |= param(&mut n.params, "path", Place::Model, see);
        }
        if let Some(g) = &mut n.inner {
            let mut x = Comp::clone(g);
            if graph(&mut x, see) {
                *g = Arc::new(x);
                hit = true;
            }
        }
    }
    hit
}
/// Shows every place to `see`; what it returns is written there. Objects that keep their names stay shared. What was remembered of LUTs (`Project::luts`)
/// is called like the LUTs, and forgotten with the last of them.
pub fn visit(p: &mut Project, see: &mut See) {
    let mut named: BTreeMap<String, String> = BTreeMap::new();
    each(p, &mut |k, s| {
        let n = see(k, s);
        if k == Place::Lut {
            named.entry(s.to_string()).or_insert_with(|| n.clone().unwrap_or_else(|| s.to_string()));
        }
        n
    });
    p.luts.retain_mut(|l| match named.get(&l.path) {
        Some(n) => {
            l.path.clone_from(n);
            true
        }
        None => false,
    });
}
fn each(p: &mut Project, see: &mut See) {
    for m in p.media.values_mut() {
        let l = &m.pipeline;
        let of = [(Place::Media, &m.path), (Place::Proxy, &m.proxy_path), (Place::Lut, &l.lut), (Place::Lut, &l.look)];
        let new = of.map(|(k, s)| ask(k, s, see));
        if new.iter().any(Option::is_some) {
            let m = Arc::make_mut(m);
            let l = &mut m.pipeline;
            let of = [&mut m.path, &mut m.proxy_path, &mut l.lut, &mut l.look];
            of.into_iter().zip(new).for_each(|(s, n)| *s = n.unwrap_or(std::mem::take(s)));
        }
        if let Some(mut o) = m.original.clone() {
            if clip(&mut o, see) {
                Arc::make_mut(m).original = Some(o);
            }
        }
        if !m.grades.is_empty() {
            let mut g = m.grades.clone();
            if grades(g.iter_mut(), see) {
                Arc::make_mut(m).grades = g;
            }
        }
    }
    for c in p.comps.values_mut() {
        let mut n = Comp::clone(c);
        if graph(&mut n, see) {
            *c = Arc::new(n);
        }
    }
    for s in p.sequences.values_mut() {
        let mut n = Sequence::clone(s);
        let mut hit = grades(n.grade.iter_mut(), see) | heard(&mut n.master_fx, see) | effects(&mut n.fx, see);
        for b in &mut n.buses {
            let mut x = crate::mixing::Bus::clone(b);
            if heard(&mut x.afx, see) {
                *b = Arc::new(x);
                hit = true;
            }
        }
        for t in n.tracks_mut() {
            let mut k = Track::clone(t);
            let mut changed = heard(&mut k.afx, see) | effects(&mut k.fx, see);
            for c in &mut k.clips {
                changed |= clip(c, see);
            }
            if changed {
                *t = Arc::new(k);
                hit = true;
            }
        }
        if hit {
            *s = Arc::new(n);
        }
    }
    if p.story.variants.values().any(|v| !v.made.is_empty()) {
        let mut n = Story::clone(&p.story);
        let mut hit = false;
        for c in n.variants.values_mut().flat_map(|v| v.made.values_mut()) {
            hit |= clip(c, see);
        }
        if hit {
            p.story = Arc::new(n);
        }
    }
    for x in &mut p.stills {
        grade(&mut x.grade, see);
        text(Place::Picture, &mut x.image_path, see);
    }
    for g in &mut p.groups {
        grades(g.graphs_mut(), see);
        effects(&mut g.fx, see);
    }
    for r in &mut p.camera_rules {
        pipeline(&mut r.pipeline, see);
    }
    pipeline(&mut p.color.defaults, see);
    for m in ColorSettings::MONITORS {
        p.color.monitor_lut_mut(m).into_iter().for_each(|l| _ = text(Place::Lut, l, see))
    }
    for d in &mut p.lut_dirs {
        text(Place::LutFolder, d, see);
    }
    for j in p.queue.iter_mut().chain([&mut p.draft]) {
        param(&mut j.params, "location", Place::Render, see);
        param(&mut j.params, "cover", Place::Picture, see);
        // a watermark is a text or a picture: a file has a path in front of its name
        let mark = j.params.text("watermark").to_string();
        if mark.starts_with(['/', '~']) || mark.starts_with("./") {
            if let Some(n) = ask(Place::Picture, &mark, see) {
                j.params.set_text("watermark", &if n.starts_with(['/', '~']) || n.starts_with("./") { n } else { format!("./{n}") });
            }
        }
    }
}
/// Every place with how often it is named, in order.
pub fn list(p: &Project) -> BTreeMap<(Place, String), usize> {
    let mut out = BTreeMap::new();
    visit(&mut p.clone(), &mut |k, s| {
        *out.entry((k, s.to_string())).or_default() += 1;
        None
    });
    out
}
/// One of them counts from the file, or is in nobody's folder.
fn any_relative(p: &Project) -> bool {
    let mut any = false;
    each(&mut p.clone(), &mut |_, s| {
        any |= !s.starts_with('/');
        None
    });
    any
}
/// Gives places new names; None keeps the old one. Returns how many changed.
pub fn rename(p: &mut Project, f: impl Fn(Place, &str) -> Option<String>) -> usize {
    let mut n = 0;
    let fresh = p.up_to_date();
    visit(p, &mut |k, s| {
        let new = f(k, s).filter(|x| x != s);
        n += new.is_some() as usize;
        new
    });
    if n > 0 {
        p.renew(&fresh);
    }
    n
}

/// A folder that a project works in (`Project::folders`): relative ones count from the project file, None = the default place.
pub fn folder(p: &Project, f: &str) -> Option<PathBuf> {
    if f.is_empty() {
        return None;
    }
    if f.starts_with(['/', '~']) {
        return Some(abs_path(f));
    }
    let base = Path::new(&p.path).parent().filter(|d| !d.as_os_str().is_empty())?;
    Some(abs_path(&base.join(f).to_string_lossy()))
}

// ------------------------------------------------------------------ in the file
/// The relative name of `p` seen from `base`, when both lie below one folder that is not the root.
pub(crate) fn relative(base: &Path, p: &Path) -> Option<String> {
    let (b, q): (Vec<_>, Vec<_>) = (base.components().collect(), p.components().collect());
    let n = b.iter().zip(&q).take_while(|(a, c)| a == c).count();
    if n <= 1 {
        return None;
    }
    let mut o: Vec<String> = vec!["..".into(); b.len() - n];
    o.extend(q[n..].iter().map(|c| c.as_os_str().to_string_lossy().into_owned()));
    Some(o.join("/"))
}
/// Writes the relative names of LUTs and pictures below the project's folder into the file.
pub(crate) fn note(v: &mut Value, p: &Project, base: &Path) {
    let mut m = serde_json::Map::new();
    for (k, s) in list(p).into_keys() {
        if matches!(k, Place::Lut | Place::Picture | Place::Proxy | Place::Response) && Path::new(&s).starts_with(base) {
            if let Some(r) = relative(base, Path::new(&s)) {
                m.insert(s, r.into());
            }
        }
    }
    if let (false, Some(o)) = (m.is_empty(), v.as_object_mut()) {
        o.insert("places".into(), m.into());
    }
}
/// What `note` wrote into a file.
fn noted(file: &str) -> BTreeMap<String, Value> {
    #[derive(Deserialize)]
    struct File {
        #[serde(default)]
        places: BTreeMap<String, Value>,
    }
    if !crate::watch::noted() {
        return BTreeMap::new();
    }
    // as Pounce writes it, it is found without reading all of the file once more (a string holds no line break: this is a key of the file itself)
    if file.starts_with("{\n  \"format\"")
        && let Some(at) = file.rfind("\n  \"places\": {")
        && let Some(Ok(m)) = serde_json::Deserializer::from_str(&file[at + 13..]).into_iter().next()
    {
        return m;
    }
    serde_json::from_str::<File>(file).map(|f| f.places).unwrap_or_default()
}
/// Names of a file that was read, as they are here: relative ones count from the file's folder, those that are not there are looked for where
/// the file says they were and where the rules of this Mac say their volume is.
pub(crate) fn settle(p: &mut Project, file: &str, base: Option<&Path>) {
    let (noted, rules) = (noted(file), rules());
    if noted.is_empty() && rules.is_empty() && !any_relative(p) {
        return;
    }
    let fresh = p.up_to_date();
    visit(p, &mut |k, s| {
        let here = |r: &str| base.map(|b| abs_path(&b.join(r).to_string_lossy()));
        if !s.starts_with('/') {
            // "~" is nobody's folder in a file that travels
            return here(s).map(|x| x.to_string_lossy().into_owned());
        }
        if !k.read() || Path::new(s).exists() {
            return None;
        }
        let cand = noted.get(s).and_then(Value::as_str).and_then(here).into_iter().chain(rules.map(s));
        cand.into_iter().find(|c| c.exists()).map(|c| c.to_string_lossy().into_owned())
    });
    p.renew(&fresh);
}

// ------------------------------------------------------------------ rules of this Mac
/// "What lay there lies here now." For volumes that have another name on this Mac.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    pub map: Vec<Rule>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    pub from: String,
    pub to: String,
}
impl Rules {
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
    /// Where a path could be now: the most exact rule first.
    pub fn map(&self, path: &str) -> Vec<PathBuf> {
        let mut v: Vec<(usize, PathBuf)> = vec![];
        for r in &self.map {
            if let Ok(rest) = Path::new(path).strip_prefix(&r.from) {
                v.push((r.from.len(), Path::new(&r.to).join(rest)));
            }
        }
        v.sort_by_key(|x| std::cmp::Reverse(x.0));
        v.into_iter().map(|x| x.1).collect()
    }
    pub fn check(&self) -> Result<()> {
        for r in &self.map {
            ensure!(r.from.starts_with('/') && r.to.starts_with('/'), "a rule needs two absolute paths, not '{}' and '{}'", r.from, r.to);
            ensure!(r.from.trim_end_matches('/').len() > 1, "a rule for everything ('/') is not possible");
        }
        Ok(())
    }
}
type Kept = Option<(PathBuf, Option<std::time::SystemTime>, Arc<Rules>)>;
static KEPT: RwLock<Kept> = RwLock::new(None);
pub fn rules_file() -> PathBuf {
    support_dir().join("Paths.json")
}
/// The rules as they are on disk; a file that cannot be read is none (and said in the log).
pub fn rules() -> Arc<Rules> {
    let at = rules_file();
    let stamp = std::fs::metadata(&at).and_then(|m| m.modified()).ok();
    if let Some((f, t, r)) = &*KEPT.read() {
        if *f == at && *t == stamp {
            return r.clone();
        }
    }
    let r = match std::fs::read(&at) {
        Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|e| {
            logw!("places", "{}: {e}", at.display());
            Rules::default()
        }),
        Err(_) => Rules::default(),
    };
    let r = Arc::new(r);
    *KEPT.write() = Some((at, stamp, r.clone()));
    r
}
pub fn set_rules(r: &Rules) -> Result<()> {
    r.check()?;
    let at = rules_file();
    if let Some(d) = at.parent() {
        std::fs::create_dir_all(d)?;
    }
    write_atomic(&at, serde_json::to_string_pretty(r)?.as_bytes())?;
    *KEPT.write() = None;
    Ok(())
}
