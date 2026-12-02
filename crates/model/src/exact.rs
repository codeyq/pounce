//! Numbers of which a parameter's 24 bits hold too little: what counts to 987,654.32. Beside the value of a parameter whose limits are beyond them stand the digits that were
//! given ("to#": "987654.32"), and they are what expressions read for as long as they are that value. A parameter that is nothing but its value, and one that has keyframes,
//! has none.
use crate::params::{ParamDef, ParamSchema, ParamSet, ParamType};
use serde_json::Value;

/// What the digits of a parameter are called.
pub fn digits(id: &str) -> String {
    format!("{id}#")
}
/// Whether an entry of a set is the digits of another one.
pub fn is_digits(id: &str) -> bool {
    id.ends_with('#')
}
/// Its limits are beyond what 24 bits hold.
pub fn wide(d: &ParamDef) -> bool {
    d.ty == ParamType::Float && d.max.max(-d.min) > (1 << 24) as f32
}
/// The same number to as many decimals as a text shows of it.
fn same(a: f64, b: f64) -> bool {
    format!("{a:.9}") == format!("{b:.9}")
}
/// The number that was given, of a parameter that now has it (as 24 bits hold it); None: what there is said by its value.
pub fn keep(set: &mut ParamSet, d: &ParamDef, given: Option<f64>) {
    if !wide(d) {
        return;
    }
    let x = given.filter(|x| x.is_finite()).map(|x| x.clamp(d.min as f64, d.max as f64));
    let held = set.find(d.id).filter(|v| v.keys.is_none()).map(|v| v.v[0]);
    let digits = digits(d.id);
    match (x, held) {
        (Some(x), Some(v)) if x as f32 == v && !same(x, v as f64) => set.set_text(&digits, &x.to_string()),
        _ => set.reset(&digits),
    }
}
/// The number of a parameter that has one number, where its digits say more than its value.
pub fn number(set: &ParamSet, d: &ParamDef) -> Option<f64> {
    if !wide(d) || set.is_off(d.id) {
        return None;
    }
    let v = set.find(d.id).filter(|v| v.keys.is_none())?.v[0];
    let x: f64 = set.text(&digits(d.id)).parse().ok().filter(|x: &f64| x.is_finite())?;
    (x as f32 == v && (d.min as f64..=d.max as f64).contains(&x)).then_some(x)
}
/// `to_view` with the numbers that were given.
pub fn view(set: &ParamSet, s: &ParamSchema, mut v: Value) -> Value {
    for d in s.defs.iter().filter(|d| wide(d)) {
        let Some(x) = number(set, d) else { continue };
        match v.get_mut(d.id) {
            Some(Value::Object(m)) if m.contains_key("value") => drop(m.insert("value".into(), x.into())),
            Some(o) if o.is_number() => *o = x.into(),
            _ => {}
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Digits are kept where 24 bits are too few, and are none once the value is another one.
    #[test]
    fn digits_are_those_of_the_value() {
        let s = crate::comp_kinds::kind("control").unwrap().schema;
        let d = s.def("to").unwrap();
        let mut p = ParamSet::default();
        for (x, kept) in [(101.0, false), (0.5, false), (987_654.32, true), (16_777_216.0, false), (16_777_217.0, true), (-123_456_789.0, true), (1e9, false), (999_999_999.999_999, true), (0.1, true)] {
            p.set_json(s, "to", &serde_json::json!(x), None).unwrap();
            keep(&mut p, d, Some(x));
            assert_eq!((p.find("to#").is_some(), number(&p, d)), (kept, kept.then_some(x)), "{x}");
            assert_eq!(view(&p, s, p.to_view(s, None))["to"].as_f64(), Some(if kept { x } else { x as f32 as f64 }));
            let file = serde_json::to_string(&p).unwrap();
            assert_eq!(serde_json::from_str::<ParamSet>(&file).unwrap(), p, "{file}");
        }
        // another value, nothing, keyframes
        p.set(s, "to", [5.0; 4], None).unwrap();
        assert_eq!(number(&p, d), None);
        keep(&mut p, d, Some(5.0));
        assert!(p.find("to#").is_none());
        // no other parameter has them
        keep(&mut p, s.def("decimals").unwrap(), Some(0.1));
        assert!(p.find("decimals#").is_none());
        // what is beyond the limits is none
        p.set_json(s, "to", &serde_json::json!(5e9), None).unwrap();
        keep(&mut p, d, Some(5e9));
        assert_eq!((number(&p, d), p.float(s, "to", pn_base::Time::ZERO)), (None, 1e9));
    }
}
