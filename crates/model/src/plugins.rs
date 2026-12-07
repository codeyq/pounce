//! Parameter tables of effects that are not part of Pounce (Audio Units). They are made when a plug-in is first looked at and stay for the
//! life of the process, so that inspector, commands, automation and mixer read them as they read the built-in ones.
use crate::params::{ParamDef, ParamSchema, ParamType};
use crate::plug::Kind;
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

/// Effect ids of Audio Units begin with this.
pub const AU: &str = "au:";
/// Ids of OpenFX plug-ins (effects, transitions and generators of pictures) begin with this.
pub const OFX: &str = "ofx:";
/// The parameter of an OpenFX effect that names its second picture (`media:7`).
pub const SECOND: &str = "media";
/// The group of parameters that a plug-in keeps for itself: they are kept with the others and shown to nobody.
pub const SECRET: &str = "secret";
/// Effect ids of VST3 plug-ins begin with this (and go on with the class id).
pub const VST3: &str = "vst3:";
/// An effect of a plug-in of another maker, hosted by Pounce.
pub fn hosted(kind: &str) -> bool {
    kind.starts_with(AU) || kind.starts_with(VST3)
}
/// One parameter of a plug-in.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginParam {
    pub id: String,
    pub name: String,
    pub unit: String,
    pub min: f32,
    pub max: f32,
    pub def: f32,
    pub choices: Vec<String>,
    pub toggle: bool,
}
fn table() -> &'static RwLock<HashMap<String, &'static ParamSchema>> {
    static T: OnceLock<RwLock<HashMap<String, &'static ParamSchema>>> = OnceLock::new();
    T.get_or_init(Default::default)
}
fn keep(s: &str) -> &'static str {
    Box::leak(s.to_string().into_boxed_str())
}
/// The table of a plug-in, when it was looked at.
pub fn find(id: &str) -> Option<&'static ParamSchema> {
    table().read().unwrap_or_else(|e| e.into_inner()).get(id).copied()
}
/// What its table is kept by: one plug-in may be an effect and a transition, each with parameters of its own.
fn key(id: &str, kind: Kind) -> String {
    if kind == Kind::Effect { id.into() } else { format!("{}#{id}", kind.word()) }
}
/// Ids of HTML graphics (OGraf templates) begin with this: generators whose tables come from their manifest.
pub const OGRAF: &str = "ograf:";
static FINDER: OnceLock<fn(&str) -> bool> = OnceLock::new();
/// Who makes the table of an HTML graphic that is not known yet (from the library of graphics: pn-media).
pub fn set_finder(f: fn(&str) -> bool) {
    let _ = FINDER.set(f);
}
/// The table of an OpenFX plug-in as a transition or a generator; that of an HTML graphic.
pub fn find_as(id: &str, kind: Kind) -> Option<&'static ParamSchema> {
    let k = key(id, kind);
    let found = table().read().unwrap_or_else(|e| e.into_inner()).get(&k).copied();
    if found.is_some() || kind != Kind::Generator || !id.starts_with(OGRAF) || !FINDER.get().is_some_and(|f| f(id)) {
        return found;
    }
    table().read().unwrap_or_else(|e| e.into_inner()).get(&k).copied()
}
/// Every OpenFX plug-in that is an effect, a transition or a generator.
pub fn openfx(kind: Kind) -> Vec<&'static ParamSchema> {
    let start = key(OFX, kind);
    let mut v: Vec<_> = table().read().unwrap_or_else(|e| e.into_inner()).iter().filter(|(k, _)| k.starts_with(&start)).map(|x| *x.1).collect();
    v.sort_by_key(|s| s.id);
    v
}
/// There are tables of OpenFX plug-ins.
pub fn any_openfx() -> bool {
    OPENFX.load(std::sync::atomic::Ordering::Acquire)
}
static OPENFX: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The tables of effects, of sound and of pictures.
pub fn all() -> Vec<&'static ParamSchema> {
    let mut v: Vec<_> = table().read().unwrap_or_else(|e| e.into_inner()).iter().filter(|(k, s)| *k == s.id).map(|x| *x.1).collect();
    v.sort_by_key(|s| s.id);
    v
}
/// Makes (or finds) the table of a plug-in. It ends with `mix`. `keyed`: it has a second input, which hears another track.
pub fn register(id: &str, name: &str, params: &[PluginParam], keyed: bool) -> &'static ParamSchema {
    let mut t = table().write().unwrap_or_else(|e| e.into_inner());
    if let Some(old) = t.get(id).filter(|s| same(s, params, keyed)) {
        return old;
    }
    let mut defs: Vec<ParamDef> = params.iter().map(def).collect();
    if keyed {
        defs.push(crate::schemas::txt(crate::duck::FX_KEY, "Sidechain", "侧链", "plugin"));
    }
    defs.push(crate::schemas::f("mix", "Mix", "混合", 100., [0., 100.], [0., 100.], "%", "output"));
    let name = keep(name);
    let s: &'static ParamSchema =
        Box::leak(Box::new(ParamSchema { id: keep(id), en: name, zh: name, category: "plugin", defs: Vec::leak(defs), flags: 0 }));
    t.insert(id.into(), s);
    s
}
/// Makes (or replaces) the table of a plug-in whose parameters are made elsewhere (OpenFX). Behind them are those that every effect or transition has.
pub fn register_defs(kind: Kind, id: &str, name: &str, mut defs: Vec<ParamDef>) -> &'static ParamSchema {
    match kind {
        Kind::Effect => defs.push(crate::schemas::f("mix", "Mix", "混合", 100., [0., 100.], [0., 100.], "%", "output")),
        Kind::Transition => defs.extend(crate::plug::of_transitions()),
        Kind::Generator => {}
    }
    let k = key(id, kind);
    let mut t = table().write().unwrap_or_else(|e| e.into_inner());
    if let Some(old) = t.get(&k).filter(|s| s.defs.len() == defs.len() && s.defs.iter().zip(&defs).all(|(a, b)| a.id == b.id && a.ty == b.ty && a.min == b.min && a.max == b.max && a.def == b.def && a.choices == b.choices && called(a) == called(b) && a.group == b.group && a.en == b.en)) {
        return old;
    }
    let name = keep(name);
    let s: &'static ParamSchema = Box::leak(Box::new(ParamSchema { id: keep(id), en: name, zh: name, category: "plugin", defs: Vec::leak(defs), flags: 0 }));
    t.insert(k, s);
    if id.starts_with(OFX) {
        OPENFX.store(true, std::sync::atomic::Ordering::Release);
    }
    s
}
fn called_by() -> &'static RwLock<HashMap<usize, &'static [&'static str]>> {
    static T: OnceLock<RwLock<HashMap<usize, &'static [&'static str]>>> = OnceLock::new();
    T.get_or_init(Default::default)
}
/// The choices of a text that is one of several: a plug-in may have more of them in its next version, in another order, so that each is kept by its name. `of`: the
/// names, and what people read.
pub fn named<'a>(of: impl Iterator<Item = (&'a String, &'a String)>) -> &'static [&'static str] {
    let (names, words): (Vec<_>, Vec<_>) = of.map(|(n, w)| (keep(n), keep(w))).unzip();
    let names: &'static [&'static str] = Vec::leak(names);
    called_by().write().unwrap_or_else(|e| e.into_inner()).insert(names.as_ptr() as usize, Vec::leak(words));
    names
}
/// What people read of the choices of a parameter.
pub fn called(d: &ParamDef) -> &'static [&'static str] {
    called_by().read().unwrap_or_else(|e| e.into_inner()).get(&(d.choices.as_ptr() as usize)).copied().unwrap_or(d.choices)
}
/// The choice that is meant by its name, or by what people read.
pub fn choice(d: &ParamDef, said: &str) -> Option<&'static str> {
    let at = |l: &[&str]| l.iter().position(|c| *c == said).or_else(|| l.iter().position(|c| c.eq_ignore_ascii_case(said)));
    d.choices.get(at(d.choices).or_else(|| at(called(d)))?).copied()
}
/// A string that lives as long as the tables (names of parameters of plug-ins).
pub fn kept(s: &str) -> &'static str {
    keep(s)
}
fn texts() -> &'static RwLock<HashMap<usize, &'static str>> {
    static T: OnceLock<RwLock<HashMap<usize, &'static str>>> = OnceLock::new();
    T.get_or_init(Default::default)
}
/// A text of a plug-in that is `text` while nothing was set (a field of an HTML graphic: its manifest says it). Its id is one of `kept`.
pub fn with_text(d: ParamDef, text: &str) -> ParamDef {
    if d.ty == ParamType::Str && !text.is_empty() {
        texts().write().unwrap_or_else(|e| e.into_inner()).insert(d.id.as_ptr() as usize, keep(text));
    }
    d
}
/// What a text is while nothing was set: "" but where a plug-in says another (`with_text`).
pub fn text_default(d: &ParamDef) -> &'static str {
    if d.ty != ParamType::Str {
        return "";
    }
    texts().read().unwrap_or_else(|e| e.into_inner()).get(&(d.id.as_ptr() as usize)).copied().unwrap_or("")
}
fn def(p: &PluginParam) -> ParamDef {
    let name = keep(&p.name);
    let choice = p.choices.len() > 1;
    let ty = if p.toggle { ParamType::Bool } else if choice { ParamType::Choice } else { ParamType::Float };
    let (min, max) = if choice && !p.toggle { (0.0, (p.choices.len() - 1) as f32) } else { (p.min, p.max) };
    let choices: &'static [&'static str] = if choice { Vec::leak(p.choices.iter().map(|c| keep(c)).collect::<Vec<_>>()) } else { &[] };
    let shift = if choice { p.min } else { 0.0 };
    ParamDef {
        id: keep(&p.id),
        en: name,
        zh: name,
        ty,
        def: [(p.def - shift).clamp(min, max), 0.0, 0.0, 0.0],
        min,
        max,
        smin: min,
        smax: max,
        unit: keep(&p.unit),
        choices,
        group: "plugin",
        auto: false,
    }
}
fn same(s: &ParamSchema, params: &[PluginParam], keyed: bool) -> bool {
    s.defs.len() == params.len() + 1 + keyed as usize
        && s.def(crate::duck::FX_KEY).is_some() == keyed
        && s.defs.iter().zip(params).all(|(d, p)| {
            let n = def_shape(p);
            d.id == p.id && d.en == p.name && d.unit == p.unit && (d.min, d.max) == n && d.choices.len() == if p.choices.len() > 1 { p.choices.len() } else { 0 }
        })
}
fn def_shape(p: &PluginParam) -> (f32, f32) {
    if p.choices.len() > 1 && !p.toggle { (0.0, (p.choices.len() - 1) as f32) } else { (p.min, p.max) }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tables_are_made_once_and_replaced_when_the_plug_in_changes() {
        let p = PluginParam { id: "p0".into(), name: "Cutoff".into(), unit: "Hz".into(), min: 10.0, max: 20000.0, def: 6900.0, choices: vec![], toggle: false };
        let a = register("au:test:a:b", "Low pass", std::slice::from_ref(&p), false);
        let b = register("au:test:a:b", "Low pass", std::slice::from_ref(&p), false);
        assert!(std::ptr::eq(a, b) && find("au:test:a:b").is_some_and(|s| std::ptr::eq(s, a)));
        assert_eq!((a.defs[0].def[0], a.defs[1].id), (6900.0, "mix"));
        let c = register("au:test:a:b", "Low pass", &[PluginParam { max: 10000.0, ..p.clone() }], false);
        assert_eq!(c.defs[0].max, 10000.0);
        let d = register("au:test:a:b", "Low pass", &[PluginParam { max: 10000.0, ..p }], true);
        assert_eq!((d.defs[1].id, d.defs[2].id), ("sidechain", "mix"));
        assert!(crate::schemas::audio_fx("au:test:a:b").is_some_and(|s| std::ptr::eq(s, d)) && crate::schemas::audio_fx("au:none").is_none());
    }
}
