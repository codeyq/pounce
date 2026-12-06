//! One value, one number (ui-spec G-52a): the number that a control shows is the number of commands, MCP, Why, copies and documents. Where the
//! file keeps another number for it (contrast and saturation of a grade node keep a factor about 1), it is converted here, at the edge, both ways;
//! the file and everything that works inside (renderer, CDL, LUTs, looks, presets, imports) keep what they keep.
use crate::params::{ParamDef, ParamType};
use serde_json::{Value, json};

/// How a kept number is spoken: spoken = kept × k + add.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Spoken {
    pub k: f64,
    pub add: f64,
}
impl Spoken {
    /// As it is kept.
    pub const SAME: Spoken = Spoken { k: 1.0, add: 0.0 };
    /// A factor about 1 said as how much more or less of it there is: 0 = as it is, −100 = none, 100 = twice.
    pub const MORE: Spoken = Spoken { k: 100.0, add: -100.0 };
    pub fn same(self) -> bool {
        self == Spoken::SAME
    }
    /// The spoken number of a kept one (to four decimals: what 24 bits hold of the kept one).
    pub fn show(self, x: f64) -> f64 {
        if self.same() {
            return x;
        }
        (x.mul_add(self.k, self.add) * 1e4).round() / 1e4 + 0.0
    }
    /// The kept number of a spoken one.
    pub fn keep(self, y: f64) -> f64 {
        if self.same() { y } else { (y - self.add) / self.k }
    }
    pub fn show32(self, x: f32) -> f32 {
        if self.same() { x } else { self.show(x as f64) as f32 }
    }
    pub fn keep32(self, y: f32) -> f32 {
        if self.same() { y } else { self.keep(y as f64) as f32 }
    }
    /// A step of the spoken number (an amount that is added, a handle of a key) as a step of the kept one.
    pub fn step(self, d: f64) -> f64 {
        d / self.k
    }
    /// A step of the kept number as a spoken one.
    pub fn step_shown(self, d: f64) -> f64 {
        if self.same() { d } else { (d * self.k * 1e4).round() / 1e4 + 0.0 }
    }
}
/// Parameters whose spoken number is not the kept one: (schema, parameter, how). The neighbours of contrast and saturation among the primaries
/// (temperature, tint, colour boost, shadows, highlights) and every number of a photo are −100..100 with 0 = as it is: so are these two.
const SPOKEN: [(&str, &str, Spoken); 2] = [("node", "contrast", Spoken::MORE), ("node", "saturation", Spoken::MORE)];
/// How the parameter `id` of the schema `schema` is spoken by commands now: as the file keeps it while what 0.4.x made runs (`as_of_04`).
pub fn of(schema: &str, id: &str) -> Spoken {
    if OF_04.get() { Spoken::SAME } else { table(schema, id) }
}
/// How it is spoken, whoever asks (expressions, the window, the names of steps).
pub fn table(schema: &str, id: &str) -> Spoken {
    SPOKEN.iter().find(|x| x.0 == schema && x.1 == id).map_or(Spoken::SAME, |x| x.2)
}
thread_local! {
    static OF_04: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// Runs `f` with the numbers of 0.4.x when `older` (G-52a: nothing that a person or an agent made then acts otherwise because a number is read in
/// the other scale): a macro, a recipe or a script of then says contrast and saturation of a node as the factor that the file keeps, in what it
/// gives and in what it is answered. Expressions are brought up when their file is opened (`older`); they never run in this scale.
pub fn as_of_04<T>(older: bool, f: impl FnOnce() -> T) -> T {
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            OF_04.set(self.0)
        }
    }
    let _back = Back(OF_04.replace(older || OF_04.get()));
    f()
}
/// The numbers of 0.4.x are spoken now.
pub fn of_04() -> bool {
    OF_04.get()
}
/// The same of a parameter by its definition, which stands in one table only.
pub fn of_def(d: &ParamDef) -> Spoken {
    let schema = |schema: &str| match schema {
        "node" => Some(crate::schemas::node()),
        _ => None,
    };
    SPOKEN.iter().find(|x| x.1 == d.id && schema(x.0).is_some_and(|t| t.defs.iter().any(|e| std::ptr::eq(e, d)))).map_or(Spoken::SAME, |x| x.2)
}
/// An expression on the parameter `id` that may say a number in 0.4 otherwise than now (`older_numbers`): it is on such a parameter or names one,
/// whoever's parameters they are (effects have a contrast of their own, said as it is kept: only the project knows, `older_numbers::writing`).
pub fn may_differ(id: &str, text: &str) -> bool {
    SPOKEN.iter().any(|x| id == x.1 || text.contains(x.1))
}
/// All of them, for documents and tests.
pub fn all() -> impl Iterator<Item = (&'static str, &'static str)> {
    SPOKEN.iter().map(|x| (x.0, x.1))
}
/// Hard limits, slider range and default as they are spoken.
pub fn def(schema: &str, d: &ParamDef) -> ParamDef {
    let s = of(schema, d.id);
    let f = |x: f32| s.show32(x);
    ParamDef { def: d.def.map(f), min: f(d.min), max: f(d.max), smin: f(d.smin), smax: f(d.smax), ..d.clone() }
}
/// What the number is, in words, where it is not what the file keeps: "−100..700, 0 = as it is, −100 = none".
pub fn says(schema: &str, d: &ParamDef) -> Option<String> {
    let s = of(schema, d.id);
    if s.same() {
        return None;
    }
    let n = |x: f32| crate::params::num(s.show32(x));
    Some(format!("{}..{}, 0 = as it is, {} = none (the slider goes {}..{})", n(d.min), n(d.max), n(d.min), n(d.smin), n(d.smax)))
}
/// A value as the file keeps it, in the forms of `ParamSet::to_view` (a number, keys with their handles, off, a link with its value), as it is spoken.
pub fn show_json(s: Spoken, v: &Value) -> Value {
    if s.same() {
        return v.clone();
    }
    walk(v, &|x| s.show(x), &|x| s.step_shown(x))
}
/// A value as it is spoken (what `param_set` and `keyframe` take: a number, a number as text, keys, off, a link with its value) as the file keeps
/// it. A relative value ({add, mul}) is not one: whoever takes it changes the spoken number. An expression speaks these numbers by itself (`links`).
pub fn keep_json(s: Spoken, v: &Value) -> Value {
    if s.same() {
        return v.clone();
    }
    walk(v, &|x| s.keep(x), &|x| s.step(x))
}
/// Every number of a value of one component (`f`), the handles of its keys (`d`: they are steps).
fn walk(v: &Value, f: &dyn Fn(f64) -> f64, d: &dyn Fn(f64) -> f64) -> Value {
    let num = |x: f64| serde_json::Number::from_f64(x).map_or(Value::Null, Value::Number);
    match v {
        Value::Number(n) => n.as_f64().map_or(v.clone(), |x| num(f(x))),
        // a number as text (with spaces); anything else is no number and stays, to be refused where it is read
        Value::String(t) => t.trim().parse::<f64>().ok().filter(|x| x.is_finite()).map_or(v.clone(), |x| num(f(x))),
        Value::Array(a) => Value::Array(a.iter().map(|x| walk(x, f, d)).collect()),
        Value::Object(m) => {
            let mut o = m.clone();
            for k in ["value", "v", "now"] {
                if let Some(x) = m.get(k) {
                    o.insert(k.into(), walk(x, f, d));
                }
            }
            if let Some(ks) = m.get("keys").and_then(Value::as_array) {
                o.insert("keys".into(), Value::Array(ks.iter().map(|k| walk(k, f, d)).collect()));
            }
            if let Some(h) = m.get("handles") {
                o.insert("handles".into(), steps(h, d));
            }
            Value::Object(o)
        }
        _ => v.clone(),
    }
}
/// Handles of a key: [out, in] or {out, in}, each a number or a list of them.
fn steps(h: &Value, d: &dyn Fn(f64) -> f64) -> Value {
    match h {
        Value::Number(n) => n.as_f64().map_or(h.clone(), |x| json!(d(x))),
        Value::Array(a) => Value::Array(a.iter().map(|x| steps(x, d)).collect()),
        Value::Object(m) => Value::Object(m.iter().map(|(k, x)| (k.clone(), steps(x, d))).collect()),
        _ => h.clone(),
    }
}
/// A whole view of a set of `schema` (`ParamSet::to_view`) as it is spoken.
pub fn show_view(schema: &str, v: &mut Value) {
    let Some(m) = v.as_object_mut() else { return };
    for (id, x) in m.iter_mut() {
        let s = of(schema, id);
        if !s.same() {
            *x = show_json(s, x)
        }
    }
}
/// One number of the parameter, spoken; for one that is not one number, the kept value as it is.
pub fn show_value(schema: &str, d: &ParamDef, v: &Value) -> Value {
    if d.ty != ParamType::Float {
        return v.clone();
    }
    show_json(of(schema, d.id), v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schemas;

    #[test]
    fn both_ways() {
        let s = of("node", "contrast");
        assert_eq!((s.show(1.2), s.keep(20.0), s.show32(1.2), s.keep(-100.0), s.show(8.0)), (20.0, 1.2, 20.0, 0.0, 700.0));
        assert!(of("node", "exposure").same() && of("comp.gain", "contrast").same());
        assert!(of_def(schemas::node().def("contrast").unwrap()) == s && of_def(&schemas::node().def("contrast").unwrap().clone()).same());
        let d = def("node", schemas::node().def("saturation").unwrap());
        assert_eq!((d.def[0], d.min, d.max, d.smin, d.smax), (0.0, -100.0, 700.0, -100.0, 100.0));
        let k = json!({"keys": [{"t": 0, "v": 1.2, "handles": [[0.1], [-0.1]]}, {"t": 1, "v": "1.5"}], "now": 1.3});
        let shown = show_json(s, &k);
        assert_eq!(shown, json!({"keys": [{"t": 0, "v": 20.0, "handles": [[10.0], [-10.0]]}, {"t": 1, "v": 50.0}], "now": 30.0}));
        assert_eq!(keep_json(s, &json!({"enabled": false, "value": 20})), json!({"enabled": false, "value": 1.2}));
        assert_eq!(keep_json(s, &json!("=@node:1/2.saturation")), json!("=@node:1/2.saturation"));
    }
}
