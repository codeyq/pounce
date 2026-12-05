//! Colour spaces of one's own that a project carries (cm-custom-spaces): a project names such a space with the mark of what it is made of (`name@mark`) and holds
//! its definition, so that it looks the same on another Mac, and beside other projects and a library that call another one so. The spaces themselves are
//! `pn_color`'s; what is known of them comes from the engine (`connect`).
use crate::comp::Comp;
use crate::model::*;
use crate::params::ParamSet;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

/// A definition that the project carries.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OwnSpace {
    /// The name with its mark.
    pub id: String,
    /// What it is made of, as the library writes it.
    pub def: Value,
}
/// At most so many, and so many bytes each, stand in a file.
pub const MOST: usize = 256;
pub const BYTES: usize = 16 << 10;
/// What the library has beside a space that a project carries.
#[derive(Clone, Debug, PartialEq)]
pub enum Beside {
    Same,
    /// Nothing of that name.
    Nothing,
    /// Another one of that name.
    Other,
    /// It cannot be read: why.
    Bad(String),
}
/// What the engine knows of them.
pub struct Known {
    /// Any of one's own was ever seen in this process.
    pub any: fn() -> bool,
    /// A name as a project has it: with its mark.
    pub marked: fn(&str) -> Option<String>,
    pub definition: fn(&str) -> Option<Value>,
    /// What a project carries is known from now on.
    pub take: fn(&OwnSpace) -> Beside,
}
static KNOWN: OnceLock<Known> = OnceLock::new();
/// Called once by whoever has them.
pub fn connect(k: Known) {
    let _ = KNOWN.set(k);
}
pub fn plain(id: &str) -> &str {
    id.split('@').next().unwrap_or(id)
}
/// Of one's own, and known.
pub(crate) fn known(id: &str) -> bool {
    KNOWN.get().is_some_and(|k| (k.any)() && (k.marked)(id).is_some())
}
/// Not one that Pounce has, and not a word that means something else.
fn own(id: &str) -> bool {
    let id = id.trim();
    !id.is_empty() && !matches!(id, "native" | "auto" | "unknown") && !id.starts_with("model:") && !crate::colour_ids::delivered(id)
}
/// Takes what a project carries; what is to be told of it at every opening.
pub(crate) fn taken(p: &Project) -> Vec<String> {
    let Some(k) = KNOWN.get() else { return vec![] };
    let short = crate::load::short;
    let name = |s: &OwnSpace| short(s.def["name"].as_str().unwrap_or(plain(&s.id)));
    p.spaces
        .iter()
        .filter_map(|s| match (k.take)(s) {
            Beside::Same => None,
            Beside::Nothing => Some(format!("the project: its colour space '{}' is not in the library, the definition that it carries is used", name(s))),
            Beside::Other => Some(format!("the project: its colour space '{}' is another one in the library, the project keeps its own until one is chosen", short(plain(&s.id)))),
            Beside::Bad(why) => Some(format!("the project: its colour space '{}' cannot be read from it: {why}", short(&s.id))),
        })
        .collect()
}

// ------------------------------------------------------------------ names
const PARAMS: [&str; 3] = ["in_space", "out_space", "node_space"];
fn of_params(s: &ParamSet, f: &mut dyn FnMut(&str)) {
    for k in PARAMS {
        if let Some(t) = s.find(k).and_then(|v| v.text.as_deref()) {
            f(t)
        }
    }
}
fn of_pipeline(p: &ColorPipeline, f: &mut dyn FnMut(&str)) {
    f(&p.lut_input);
    f(&p.lut_output)
}
fn of_grade(g: &Grade, f: &mut dyn FnMut(&str)) {
    of_pipeline(&g.pipeline, f);
    g.nodes.iter().for_each(|n| of_params(&n.params, f))
}
fn of_clip(c: &Clip, f: &mut dyn FnMut(&str)) {
    c.grade.iter().chain(&c.versions).for_each(|g| of_grade(g, f));
    c.fx.iter().for_each(|e| of_params(&e.params, f))
}
fn of_media(m: &MediaItem, f: &mut dyn FnMut(&str)) {
    f(&m.color_space_override);
    f(&m.info.color_space);
    of_pipeline(&m.pipeline, f);
    m.grades.iter().for_each(|g| of_grade(g, f));
    m.original.iter().chain(&m.photo).for_each(|c| of_clip(c, f))
}
fn of_comp(c: &Comp, f: &mut dyn FnMut(&str)) {
    c.visit(&mut |n| of_params(&n.params, f))
}
fn of_seq(s: &Sequence, f: &mut dyn FnMut(&str)) {
    f(&s.output);
    s.grade.iter().for_each(|g| of_grade(g, f));
    s.picture_fx().for_each(|e| of_params(&e.params, f));
    s.tracks().flat_map(|t| &t.clips).for_each(|c| of_clip(c, f))
}
fn of_job(j: &RenderJob, f: &mut dyn FnMut(&str)) {
    f(j.params.text("color_space"))
}
/// Every name of a colour space in a project.
pub fn each(p: &Project, f: &mut dyn FnMut(&str)) {
    f(&p.color.working);
    f(&p.color.output);
    of_pipeline(&p.color.defaults, f);
    for r in &p.camera_rules {
        f(&r.matches);
        of_pipeline(&r.pipeline, f)
    }
    p.media.values().for_each(|m| of_media(m, f));
    p.sequences.values().for_each(|s| of_seq(s, f));
    p.comps.values().for_each(|c| of_comp(c, f));
    p.groups.iter().flat_map(|g| g.graphs()).for_each(|g| of_grade(g, f));
    p.groups.iter().flat_map(|g| &g.fx).for_each(|e| of_params(&e.params, f));
    p.stills.iter().for_each(|s| of_grade(&s.grade, f));
    p.queue.iter().chain([&p.draft]).for_each(|j| of_job(j, f));
    p.story.variants.values().flat_map(|v| v.made.values()).for_each(|c| of_clip(c, f));
}
type Map = BTreeMap<String, String>;
fn text(s: &mut String, m: &Map) {
    if let Some(n) = m.get(&**s) {
        s.clone_from(n)
    }
}
fn in_params(s: &mut ParamSet, m: &Map) {
    for k in PARAMS {
        if let Some(n) = s.find(k).and_then(|v| m.get(v.text.as_deref()?)) {
            s.set_text(k, n)
        }
    }
}
fn in_pipeline(p: &mut ColorPipeline, m: &Map) {
    text(&mut p.lut_input, m);
    text(&mut p.lut_output, m)
}
fn in_grade(g: &mut Arc<Grade>, m: &Map) {
    if has(&|f| of_grade(g, f), m) {
        let g = Arc::make_mut(g);
        in_pipeline(&mut g.pipeline, m);
        g.nodes.iter_mut().for_each(|n| in_params(&mut n.params, m))
    }
}
fn in_clip(c: &mut ClipRef, m: &Map) {
    if has(&|f| of_clip(c, f), m) {
        let c = Arc::make_mut(c);
        c.grade.iter_mut().chain(&mut c.versions).for_each(|g| in_grade(g, m));
        c.fx.iter_mut().for_each(|e| in_params(&mut e.params, m))
    }
}
fn in_comp(c: &mut Arc<Comp>, m: &Map) {
    if has(&|f| of_comp(c, f), m) {
        for n in &mut Arc::make_mut(c).nodes {
            in_params(&mut n.params, m);
            if let Some(i) = &mut n.inner {
                in_comp(i, m)
            }
        }
    }
}
/// One of these names is there.
fn has(of: &dyn Fn(&mut dyn FnMut(&str)), m: &Map) -> bool {
    let mut hit = false;
    of(&mut |s| hit |= m.contains_key(s));
    hit
}
/// Names become others. Objects without one of them stay shared.
pub fn rename(p: &mut Project, m: &Map) {
    text(&mut p.color.working, m);
    text(&mut p.color.output, m);
    in_pipeline(&mut p.color.defaults, m);
    for r in &mut p.camera_rules {
        text(&mut r.matches, m);
        in_pipeline(&mut r.pipeline, m)
    }
    for x in p.media.values_mut().filter(|x| has(&|f| of_media(x, f), m)) {
        let x = Arc::make_mut(x);
        text(&mut x.color_space_override, m);
        text(&mut x.info.color_space, m);
        in_pipeline(&mut x.pipeline, m);
        x.grades.iter_mut().for_each(|g| in_grade(g, m));
        x.original.iter_mut().chain(&mut x.photo).for_each(|c| in_clip(c, m))
    }
    for s in p.sequences.values_mut().filter(|s| has(&|f| of_seq(s, f), m)) {
        let s = Arc::make_mut(s);
        text(&mut s.output, m);
        s.grade.iter_mut().for_each(|g| in_grade(g, m));
        s.picture_fx_mut().for_each(|e| in_params(&mut e.params, m));
        for t in s.tracks_mut().filter(|t| t.clips.iter().any(|c| has(&|f| of_clip(c, f), m))) {
            Arc::make_mut(t).clips.iter_mut().for_each(|c| in_clip(c, m))
        }
    }
    p.comps.values_mut().for_each(|c| in_comp(c, m));
    for g in &mut p.groups {
        g.graphs_mut().for_each(|g| in_grade(g, m));
        g.fx.iter_mut().for_each(|e| in_params(&mut e.params, m))
    }
    p.stills.iter_mut().for_each(|s| in_grade(&mut s.grade, m));
    for j in p.queue.iter_mut().chain([&mut p.draft]) {
        if let Some(n) = m.get(j.params.text("color_space")) {
            j.params.set_text("color_space", n)
        }
    }
    if p.story.variants.values().flat_map(|v| v.made.values()).any(|c| has(&|f| of_clip(c, f), m)) {
        let s = Arc::make_mut(&mut p.story);
        s.variants.values_mut().flat_map(|v| v.made.values_mut()).for_each(|c| in_clip(c, m))
    }
}
/// After an edit: names get their marks, and the project carries the definitions of those that it names, and of no others.
pub fn settle(p: &mut Project) {
    if !p.foreign.came.is_empty() {
        let mut there = BTreeSet::new();
        each(p, &mut |id| _ = there.insert(id.to_string()));
        if p.foreign.came.iter().any(|n| !there.contains(n)) {
            Arc::make_mut(&mut p.foreign).came.retain(|n| there.contains(n))
        }
    }
    let Some(k) = KNOWN.get().filter(|k| !p.spaces.is_empty() || (k.any)()) else { return };
    let (mut map, mut used) = (Map::new(), BTreeSet::new());
    each(p, &mut |id| {
        if !own(id) {
            return;
        }
        let marked = match id.contains('@') {
            true => Some(id.to_string()),
            // without a mark it is the one that the project has, else what is meant here
            false => p.spaces.iter().map(|s| &s.id).find(|s| plain(s) == id).cloned().or_else(|| (k.marked)(id)),
        };
        if let Some(n) = marked {
            if n != id {
                map.insert(id.to_string(), n.clone());
            }
            used.insert(n);
        }
    });
    if !map.is_empty() {
        rename(p, &map)
    }
    if p.spaces.iter().any(|s| !used.contains(&s.id)) {
        p.spaces.retain(|s| used.contains(&s.id))
    }
    for id in used {
        if p.spaces.iter().all(|s| s.id != id)
            && let Some(def) = (k.definition)(&id)
        {
            p.spaces.push(OwnSpace { id, def })
        }
    }
}
/// The names of one's own in a grade, each once.
pub fn of_one_grade(g: &Grade) -> Vec<String> {
    let mut v = BTreeSet::new();
    of_grade(g, &mut |id| {
        if own(id) {
            v.insert(id.to_string());
        }
    });
    v.into_iter().collect()
}
/// The names of one's own in a project, each once.
pub fn of_project(p: &Project) -> Vec<String> {
    let mut v = BTreeSet::new();
    each(p, &mut |id| {
        if own(id) {
            v.insert(id.to_string());
        }
    });
    v.into_iter().collect()
}
/// The definitions of names, for a file that leaves with them.
pub fn definitions(names: &[String]) -> Vec<OwnSpace> {
    let Some(k) = KNOWN.get() else { return vec![] };
    names.iter().filter_map(|n| (k.marked)(n)).collect::<BTreeSet<_>>().into_iter().filter_map(|id| Some(OwnSpace { def: (k.definition)(&id)?, id })).collect()
}
/// It can stand in a file.
pub fn sound(s: &OwnSpace) -> bool {
    s.id.len() <= 256 && s.id.contains('@') && s.def.is_object() && s.def.to_string().len() <= BYTES
}
/// What is to be said of the spaces that something from a file names.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told {
    /// Carried, and the library has nothing of the name.
    pub new: Vec<String>,
    /// Carried, and the library has another one of the name.
    pub other: Vec<String>,
    /// Nothing is known of them, or what is carried cannot be read.
    pub unknown: Vec<String>,
}
/// Takes what a file carries and says what is to be said of the names in it.
pub fn taken_with(carried: &[OwnSpace], names: &[String]) -> Told {
    let mut t = Told::default();
    let Some(k) = KNOWN.get() else { return t };
    let name = |s: &OwnSpace| s.def["name"].as_str().unwrap_or(plain(&s.id)).to_string();
    for s in carried.iter().filter(|s| names.contains(&s.id)) {
        match (k.take)(s) {
            Beside::Nothing => t.new.push(name(s)),
            Beside::Other => t.other.push(plain(&s.id).to_string()),
            Beside::Same | Beside::Bad(_) => {}
        }
    }
    t.unknown = names.iter().filter(|n| !known(n)).map(|n| plain(n).to_string()).collect();
    t
}
/// Names that came with a file and that nothing knows may stand in the project (an edit by itself cannot set one).
pub fn came(p: &mut Project, names: impl IntoIterator<Item = String>) {
    let v: Vec<String> = names.into_iter().filter(|n| !p.foreign.came.contains(n)).collect();
    if !v.is_empty() {
        Arc::make_mut(&mut p.foreign).came.extend(v)
    }
}
/// Definitions from elsewhere (another project, the clipboard, a file): what the project names of them is kept with the next edit.
pub fn remember(p: &mut Project, from: &[OwnSpace]) {
    for s in from {
        if let Some(k) = KNOWN.get() {
            (k.take)(s);
        }
        if p.spaces.iter().all(|x| x.id != s.id) {
            p.spaces.push(s.clone())
        }
    }
}
/// The spaces that projects call alike and that are two: (name, that of the project).
pub fn called(p: &Project, name: &str) -> Vec<String> {
    let name = plain(name.trim());
    p.spaces.iter().filter(|s| plain(&s.id) == name).map(|s| s.id.clone()).collect()
}
