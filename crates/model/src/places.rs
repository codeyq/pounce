//! Every file outside of a project that the project names: media, proxies, LUTs, pictures of stills. One list of these places for everything
//! that has to find, copy, rename or leave out files; and what makes a project independent of where it lies:
//!  - media below the project's folder are also named relative to it ("rel" of the item),
//!  - the same for LUTs and pictures ("places" of the project: absolute → relative),
//!  - rules of this Mac that say where a volume is now (`Rules`).
use crate::comp::{Comp, CompNode, NodeState};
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
    /// Where a composition writes its pictures: the same.
    Written,
    /// A folder whose files are read where they lie: a digital cinema package that is added to, the master of a store package, a shot folder.
    Package,
    /// A configuration of OpenColorIO.
    Config,
    /// Deep pictures of a composition: one file, or a run of numbered ones (# in its name).
    Deep,
    /// A table, a list of metadata, the font of a package's subtitles: read when somebody asks for what it says.
    Data,
}
impl Place {
    /// Read when the project is opened or rendered.
    pub fn read(self) -> bool {
        !matches!(self, Place::LutFolder | Place::Render | Place::Written)
    }
    /// Where something is written: it need not be there before.
    fn written(self) -> bool {
        matches!(self, Place::Render | Place::Written)
    }
}
/// Something lies there.
pub fn there(k: Place, s: &str) -> bool {
    Path::new(s).exists() || k == Place::Deep && !frames(s).is_empty()
}
/// The pictures that a name with # in it stands for (`comp_io::frame_path`), in their order.
pub fn frames(s: &str) -> Vec<PathBuf> {
    let Some((dir, name)) = s.rsplit_once('/').filter(|x| x.1.contains('#')) else { return vec![] };
    let at = name.find('#').unwrap_or(0);
    let (head, tail) = (&name[..at], name[at..].trim_start_matches('#'));
    let frame = |n: &str| n.len() > head.len() + tail.len() && n.starts_with(head) && n.ends_with(tail) && n[head.len()..n.len() - tail.len()].bytes().all(|b| b.is_ascii_digit());
    let mut v: Vec<PathBuf> = std::fs::read_dir(if dir.is_empty() { "/" } else { dir }).into_iter().flatten().flatten().filter(|e| e.file_name().to_str().is_some_and(frame)).map(|e| e.path()).collect();
    v.sort();
    v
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
/// A value that is a file where it has a path in front of its name, and something else where it has none: the words of a watermark, a name that a configuration of
/// OpenColorIO looks for, one that is built in.
fn path_or_word(k: Place, s: &str, see: &mut See) -> Option<String> {
    let path = |s: &str| s.starts_with(['/', '~']) || s.starts_with("./");
    if !path(s) {
        return None;
    }
    ask(k, s, see).map(|n| if path(&n) { n } else { format!("./{n}") })
}
fn param_path(s: &mut ParamSet, id: &str, k: Place, see: &mut See) -> bool {
    let n = path_or_word(k, s.text(id), see);
    n.iter().for_each(|n| s.set_text(id, n));
    n.is_some()
}
fn burn(b: &mut crate::burns::Burn, see: &mut See) -> bool {
    let Some(n) = b.get("watermark").and_then(|w| path_or_word(Place::Picture, w, see)) else { return false };
    b.insert("watermark".into(), n);
    true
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
/// Effects of pictures that read a file.
const READS: [&str; 2] = ["lut", "ocio"];
fn file_of(kind: &str, set: &mut ParamSet, see: &mut See) -> bool {
    match kind {
        "lut" => param(set, "path", Place::Lut, see),
        "ocio" => param_path(set, "file", Place::Lut, see),
        _ => false,
    }
}
fn effects(v: &mut [Effect], see: &mut See) -> bool {
    let mut hit = false;
    for e in v {
        hit |= file_of(&e.kind, &mut e.params, see);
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
    !g.pipeline.lut.is_empty() || !g.pipeline.look.is_empty() || g.nodes.iter().any(|x| !x.lut.is_empty() || READS.contains(&&*x.fx))
}
fn grade(g: &mut Arc<Grade>, see: &mut See) -> bool {
    if !names(g) {
        return false;
    }
    let mut n = Grade::clone(g);
    let mut hit = pipeline(&mut n.pipeline, see);
    for x in &mut n.nodes {
        hit |= text(Place::Lut, &mut x.lut, see);
        hit |= file_of(&x.fx, &mut x.params, see);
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
    let graded = c.grade.iter().chain(&c.versions).any(|g| names(g));
    let others = c.runs.iter().any(|r| !r.image.is_empty()) || c.burn.contains_key("watermark") || c.data.as_ref().is_some_and(|d| !d.path.is_empty());
    if !graded && !others && !c.fx.iter().any(|e| READS.contains(&&*e.kind)) && !c.afx.iter().any(|e| e.kind == "convolution") {
        return false;
    }
    let mut n = Clip::clone(c);
    let mut hit = grades(n.grade.iter_mut().chain(&mut n.versions), see) | effects(&mut n.fx, see) | heard(&mut n.afx, see) | runs(&mut n.runs, see) | burn(&mut n.burn, see);
    if let Some(path) = n.data.as_ref().and_then(|d| ask(Place::Data, &d.path, see)) {
        n.data.iter_mut().for_each(|d| Arc::make_mut(d).path.clone_from(&path));
        hit = true
    }
    if hit {
        *c = Arc::new(n);
    }
    hit
}
/// What the settings of a node of a composition name: those that it has, and those of its versions.
fn set_of(kind: &str, params: &mut ParamSet, see: &mut See) -> bool {
    match kind {
        "saver" => param(params, "path", Place::Written, see),
        "deep.read" => param(params, "path", Place::Deep, see),
        "3d.model" => param(params, "path", Place::Model, see),
        k => k.strip_prefix("fx.").is_some_and(|fx| file_of(fx, params, see)),
    }
}
/// LUTs of a composition: of its correctors, and effects that are one. With the versions of each node, and the nodes that it was made of (it can be gone back to).
fn graph(c: &mut Comp, see: &mut See) -> bool {
    let mut hit = nodes(&mut c.nodes, see);
    if let Some(m) = &mut c.made {
        let mut n = Vec::clone(m);
        if nodes(&mut n, see) {
            *m = Arc::new(n);
            hit = true
        }
    }
    hit
}
fn nodes(l: &mut [CompNode], see: &mut See) -> bool {
    let mut hit = false;
    for n in l {
        hit |= text(Place::Lut, &mut n.lut, see) | runs(&mut n.runs, see) | set_of(&n.kind, &mut n.params, see);
        for v in &mut n.versions {
            let mut x = NodeState::clone(v);
            if text(Place::Lut, &mut x.lut, see) | runs(&mut x.runs, see) | set_of(&n.kind, &mut x.params, see) {
                *v = Arc::new(x);
                hit = true
            }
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
fn timeline(s: &mut SequenceRef, see: &mut See) -> bool {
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
    hit
}
/// Shows every place to `see`; what it returns is written there. Objects that keep their names stay shared. What was remembered of LUTs (`Project::luts`)
/// is called like the LUTs, and forgotten with the last of them.
pub fn visit(p: &mut Project, see: &mut See) {
    visit_where(p, see, &|_, _| true)
}
/// The same, where a timeline that is not read (`timelines`) is read only when it names a place that `wants`: what it names is known of its text.
pub fn visit_where(p: &mut Project, see: &mut See, wants: &dyn Fn(Place, &str) -> bool) {
    let mut named: BTreeMap<String, String> = BTreeMap::new();
    each(p, wants, &mut |k, s| {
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
        // (a timeline that is read later names it as its file does: read, it would be called so)
        None if p.sequences.unread_names(&l.path) => {
            if let Some(n) = ask(Place::Lut, &l.path, see) {
                l.path = n
            }
            true
        }
        None => false,
    });
}
fn each(p: &mut Project, wants: &dyn Fn(Place, &str) -> bool, see: &mut See) {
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
        if let Some(mut o) = m.photo.clone() {
            if clip(&mut o, see) {
                Arc::make_mut(m).photo = Some(o);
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
    let left: Vec<Id> = p.sequences.unread_with_places().filter(|(_, v)| !v.iter().any(|(k, s)| wants(*k, s))).map(|x| x.0).collect();
    for s in p.sequences.values_mut_but(&left) {
        timeline(s, see);
    }
    if p.story.variants.values().any(|v| !v.made.is_empty() || v.laid.is_some()) {
        let mut n = Story::clone(&p.story);
        let mut hit = false;
        for v in n.variants.values_mut() {
            for c in v.made.values_mut() {
                hit |= clip(c, see);
            }
            // (what its master gave it: a name that is another one there would be a change by hand)
            if let Some(s) = &mut v.laid {
                hit |= timeline(s, see);
            }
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
    for d in &mut p.folders.shots {
        text(Place::Package, d, see);
    }
    for j in p.queue.iter_mut().chain([&mut p.draft]) {
        param(&mut j.params, "location", Place::Render, see);
        param(&mut j.params, "cover", Place::Picture, see);
        param_path(&mut j.params, "watermark", Place::Picture, see);
        if let Some((x, n)) = j.photos.as_mut().and_then(|x| path_or_word(Place::Picture, &x.watermark, see).map(|n| (x, n))) {
            x.watermark = n
        }
        ["dynamic_hdr_file", "subtitle_font"].into_iter().for_each(|n| _ = param(&mut j.params, n, Place::Data, see));
        ["base_package", "master_package"].into_iter().for_each(|n| _ = param(&mut j.params, n, Place::Package, see));
    }
    burn(&mut p.burn, see);
    if let Some(n) = path_or_word(Place::Config, &p.color.ocio, see) {
        p.color.ocio = n
    }
}
/// Every place with how often it is named, in order.
pub fn list(p: &Project) -> BTreeMap<(Place, String), usize> {
    // (of timelines that are not read, what they name, kept beside them: `timelines`. Each is asked once whether it is read)
    let parts = p.sequences.parted();
    let mut out = list_of(p, parts.read_only());
    for (k, s) in parts.unread_places() {
        *out.entry((*k, s.clone())).or_default() += 1;
    }
    out
}
/// The same of what is read of it: its timelines that are not read are left out.
fn list_read(p: &Project) -> BTreeMap<(Place, String), usize> {
    list_of(p, p.sequences.read_only())
}
/// The same of these timelines of it.
fn list_of(p: &Project, sequences: crate::timelines::Timelines) -> BTreeMap<(Place, String), usize> {
    let mut out = BTreeMap::new();
    let mut q = Project { sequences, ..p.clone() };
    visit(&mut q, &mut |k, s| {
        *out.entry((k, s.to_string())).or_default() += 1;
        None
    });
    out
}
/// What `now` names that `was` (another state of it) did not name. A timeline that neither has read is the same in both, and names nothing new; what one
/// that is not read in `was` has in its text counts as named there.
pub fn named_since(was: &Project, now: &Project) -> Vec<(Place, String)> {
    let before = list_read(was);
    list_read(now).into_keys().filter(|x| !before.contains_key(x) && !was.sequences.unread_names(&x.1)).collect()
}
/// The places of a timeline.
pub(crate) fn of_timeline(s: &SequenceRef) -> Vec<(Place, String)> {
    let mut out = vec![];
    timeline(&mut s.clone(), &mut |k, x| {
        out.push((k, x.to_string()));
        None
    });
    out
}
/// The keys of what a timeline can name (`timeline`): LUTs and looks of grades and nodes, the files of effects that read one, responses of rooms,
/// pictures between letters, watermarks, tables.
const KEYS: [&str; 7] = ["lut", "look", "path", "file", "ir", "image", "watermark"];
/// The text of a timeline may name a place: it has a text that is not empty under one of `KEYS` (or under the object of one, as a value that is off).
pub(crate) fn may_name(text: &str) -> bool {
    if !KEYS.iter().any(|k| text.contains(&format!("\"{k}\""))) {
        return false;
    }
    crate::timelines::any_text(text, &mut |key, around, s| !s.is_empty() && (KEYS.contains(&key) || KEYS.contains(&around)))
}
/// The text of a timeline may name a place by a name that is not a whole path (which is settled where its file is: `Settling`).
fn may_name_relative(text: &str) -> bool {
    crate::timelines::any_text(text, &mut |key, around, s| {
        !s.is_empty() && !s.starts_with('/') && !s.starts_with("builtin:") && (KEYS.contains(&key) || KEYS.contains(&around))
    })
}
/// One of them counts from the file, or is in nobody's folder.
fn any_relative(p: &Project) -> bool {
    let mut any = false;
    each(&mut p.clone(), &|_, _| true, &mut |_, s| {
        any |= !s.starts_with('/');
        None
    });
    any
}
/// Gives places new names; None keeps the old one. Returns how many changed.
pub fn rename(p: &mut Project, f: impl Fn(Place, &str) -> Option<String>) -> usize {
    let mut n = 0;
    let fresh = p.up_to_date();
    // (a timeline that is not read is read only when something that it names gets another name)
    let changes = |k: Place, s: &str| f(k, s).is_some_and(|x| x != s);
    visit_where(p, &mut |k, s| {
        let new = f(k, s).filter(|x| x != s);
        n += new.is_some() as usize;
        new
    }, &changes);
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
        let at = abs_path(f);
        // (its volume may have another name now)
        let moved = if at.exists() { None } else { rules().find(Place::Render, &at.to_string_lossy()) };
        return Some(moved.map_or(at, PathBuf::from));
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
    // (timelines that are not read yet name what their file noted of them, when it lies where it lay and nothing of them is named otherwise there;
    // else the places that they name as they are named read: `timelines::Later::noted_at`. Each is asked once whether it is read)
    let parts = p.sequences.parted();
    let more = parts.unread_noted(base);
    let all = list_of(p, parts.read_only());
    for (k, s) in all.into_keys().chain(more) {
        if k.read() && k != Place::Media && Path::new(&s).starts_with(base) {
            if let Some(r) = relative(base, Path::new(&s)) {
                m.insert(s, r.into());
            }
        }
    }
    m.sort_keys();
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
/// Two files that hold the same, as far as that is asked: they are as long, and begin alike.
fn same_file(a: &Path, b: &Path) -> bool {
    let long = |f: &Path| std::fs::metadata(f).ok().filter(|m| m.is_file()).map(|m| m.len());
    let read = |f: &Path| pn_base::bounded::head(f, 1 << 20).ok();
    long(a).is_some_and(|n| long(b) == Some(n)) && read(a).is_some_and(|x| read(b) == Some(x))
}
/// Names of a file that was read, as they are here: relative ones count from the file's folder, those that are not there are looked for where
/// the file says they were and where the rules of this Mac say their volume is.
pub(crate) fn settle(p: &mut Project, file: &str, base: Option<&Path>) {
    let st = settling(file, base);
    if st.noted.is_empty() && st.rules.is_empty() && !any_relative(p) {
        return;
    }
    let fresh = p.up_to_date();
    visit(p, &mut |k, s| st.see(k, s));
    p.renew(&fresh);
}
/// How the places of a file are settled (`settle`), kept for its timelines that are read later (`timelines`).
pub(crate) struct Settling {
    noted: BTreeMap<String, Value>,
    rules: Arc<Rules>,
    base: Option<PathBuf>,
}
pub(crate) fn settling(file: &str, base: Option<&Path>) -> Settling {
    Settling { noted: noted(file), rules: rules(), base: base.map(Path::to_path_buf) }
}
impl Settling {
    fn see(&self, k: Place, s: &str) -> Option<String> {
        let here = |r: &str| self.base.as_ref().map(|b| abs_path(&b.join(r).to_string_lossy()));
        // (a person may have written it so: it was never a name in the project's folder)
        if s.starts_with('~') && matches!(k, Place::Written | Place::Package) {
            return None;
        }
        if !s.starts_with('/') {
            // "~" is nobody's folder in a file that travels
            return here(s).map(|x| x.to_string_lossy().into_owned());
        }
        let beside = || self.noted.get(s).and_then(Value::as_str).and_then(here).map(|c| c.to_string_lossy().into_owned()).filter(|c| c != s && there(k, c));
        if there(k, s) {
            // (as of media: a folder that was copied works with its own copy of what lies in it, when that is the same: `beside`)
            return if k == Place::Proxy { None } else { beside().filter(|c| same_file(Path::new(s), Path::new(c))) };
        }
        beside().or_else(|| self.rules.find(k, s))
    }
    /// Where the file was read from, and the places that it noted.
    pub(crate) fn noted(&self) -> (Option<&Path>, impl Iterator<Item = &String>) {
        (self.base.as_deref(), self.noted.keys())
    }
    /// What a timeline of this text names is named where its file is as the text names it, without reading it: no rule of this Mac, every place that
    /// the file noted lies where the note says (its folder was not moved or copied), and the text names nothing by a name that is not a whole path.
    pub(crate) fn keeps(&self, text: &str) -> bool {
        let here = |r: &str| self.base.as_ref().map(|b| abs_path(&b.join(r).to_string_lossy()));
        self.rules.is_empty() && self.noted.iter().all(|(s, r)| r.as_str().and_then(here).is_none_or(|c| c.to_string_lossy() == **s)) && !may_name_relative(text)
    }
    /// The same of one timeline, read later.
    pub(crate) fn timeline(&self, s: &mut SequenceRef) {
        timeline(s, &mut |k, x| self.see(k, x));
    }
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
/// What two ways of writing one name have in common.
fn alike(s: &str) -> String {
    sys::nfc(s).to_lowercase()
}
impl Rules {
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
    /// Where a path could be now: the most exact rule first. A name is the same in both forms of Unicode (as it is typed, and as HFS+ and shares give it back) and
    /// in capital letters, as it is for the system.
    pub fn map(&self, path: &str) -> Vec<PathBuf> {
        self.all(path).into_iter().map(|x| x.1).collect()
    }
    /// Where a rule finds something. What is written somewhere need not be there: it goes where its volume is, when that is not where it was.
    pub fn find(&self, k: Place, path: &str) -> Option<String> {
        let v = self.all(path).into_iter();
        let there = |t: &PathBuf| there(k, &t.to_string_lossy());
        let t = match k.written() {
            true => v.filter(|x| !x.0.exists() && Path::new(x.2).exists()).map(|x| x.1).next(),
            false => v.map(|x| x.1).find(there),
        };
        t.map(|t| t.to_string_lossy().into_owned())
    }
    /// What each rule is about, as the path has it, where the path leads then, and where it all is now.
    fn all(&self, path: &str) -> Vec<(PathBuf, PathBuf, &str)> {
        let mut v: Vec<((usize, bool), (PathBuf, PathBuf, &str))> = vec![];
        for r in &self.map {
            let (from, all): (Vec<_>, Vec<_>) = (Path::new(&r.from).components().collect(), Path::new(path).components().collect());
            let name = |c: &std::path::Component| alike(&c.as_os_str().to_string_lossy());
            if from.len() <= all.len() && from.iter().zip(&all).all(|(a, b)| a == b || name(a) == name(b)) {
                let rest: PathBuf = all[from.len()..].iter().collect();
                let now = if rest.as_os_str().is_empty() { PathBuf::from(&r.to) } else { Path::new(&r.to).join(rest) };
                v.push(((from.len(), all.starts_with(&from)), (all[..from.len()].iter().collect(), now, &r.to)));
            }
        }
        v.sort_by_key(|x| std::cmp::Reverse(x.0));
        v.into_iter().map(|x| x.1).collect()
    }
    /// The rules without that of a folder, however its name is written.
    pub fn forget(&mut self, from: &str) {
        self.map.retain(|r| alike(&r.from) != alike(from))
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
