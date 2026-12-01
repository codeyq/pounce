//! Parameter tables of effects that are not part of Pounce (Audio Units). They are made when a plug-in is first looked at and stay for the
//! life of the process, so that inspector, commands, automation and mixer read them as they read the built-in ones.
use crate::params::{ParamDef, ParamSchema, ParamType};
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

/// Effect ids of Audio Units begin with this.
pub const AU: &str = "au:";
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
pub fn all() -> Vec<&'static ParamSchema> {
    let mut v: Vec<_> = table().read().unwrap_or_else(|e| e.into_inner()).values().copied().collect();
    v.sort_by_key(|s| s.id);
    v
}
/// Makes (or finds) the table of a plug-in. It ends with `mix`.
pub fn register(id: &str, name: &str, params: &[PluginParam]) -> &'static ParamSchema {
    let mut t = table().write().unwrap_or_else(|e| e.into_inner());
    if let Some(old) = t.get(id).filter(|s| same(s, params)) {
        return old;
    }
    let mut defs: Vec<ParamDef> = params.iter().map(def).collect();
    defs.push(crate::schemas::f("mix", "Mix", "混合", 100., [0., 100.], [0., 100.], "%", "output"));
    let name = keep(name);
    let s: &'static ParamSchema =
        Box::leak(Box::new(ParamSchema { id: keep(id), en: name, zh: name, category: "plugin", defs: Vec::leak(defs), flags: 0 }));
    t.insert(id.into(), s);
    s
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
fn same(s: &ParamSchema, params: &[PluginParam]) -> bool {
    s.defs.len() == params.len() + 1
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
        let a = register("au:test:a:b", "Low pass", std::slice::from_ref(&p));
        let b = register("au:test:a:b", "Low pass", std::slice::from_ref(&p));
        assert!(std::ptr::eq(a, b) && find("au:test:a:b").is_some_and(|s| std::ptr::eq(s, a)));
        assert_eq!((a.defs[0].def[0], a.defs[1].id), (6900.0, "mix"));
        let c = register("au:test:a:b", "Low pass", &[PluginParam { max: 10000.0, ..p }]);
        assert_eq!(c.defs[0].max, 10000.0);
        assert!(crate::schemas::audio_fx("au:test:a:b").is_some_and(|s| std::ptr::eq(s, c)) && crate::schemas::audio_fx("au:none").is_none());
    }
}
