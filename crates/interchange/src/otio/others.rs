//! Metadata of other applications: read beside ours, kept with the object and written back as it was. It has no effect here.
use super::NS;
use pn_model::Others;
use serde_json::{Map, Value, json};
use std::sync::Arc;

/// Larger than this, of one object, is said and not kept: it would be in every copy of the project.
pub(super) const MAX: usize = 1 << 18;
/// What of their metadata is read here and written from what it became.
const RESOLVE: &str = "Resolve_OTIO";
const READ: [&str; 1] = ["Link Group ID"];

/// What others wrote about an object: `(place, metadata)`, where an object of ours is several of theirs. Err: too large.
pub(super) fn read(of: &[(&str, &Value)]) -> Result<Others, ()> {
    let mut all = Map::new();
    for (place, v) in of {
        let Some(m) = v.get("metadata").and_then(Value::as_object) else { continue };
        let mut m: Map<String, Value> = m.iter().filter(|(k, _)| *k != NS).map(|(k, x)| (k.clone(), x.clone())).collect();
        if let Some(r) = m.get_mut(RESOLVE).and_then(Value::as_object_mut) {
            READ.iter().for_each(|k| drop(r.shift_remove(*k)));
            if r.is_empty() {
                m.shift_remove(RESOLVE);
            }
        }
        if !m.is_empty() {
            all.insert((*place).into(), Value::Object(m));
        }
    }
    let v = Value::Object(all);
    match v.as_object().is_some_and(|o| o.is_empty()) {
        true => Ok(None),
        false if v.to_string().len() > MAX => Err(()),
        false => Ok(Some(Arc::new(v))),
    }
}
/// Beside what is ours in the metadata of `v`.
pub(super) fn write(v: &mut Value, others: &Others, place: &str) {
    let Some(theirs) = others.as_ref().and_then(|o| o.get(place)).and_then(Value::as_object) else { return };
    if !v["metadata"].is_object() {
        v["metadata"] = json!({});
    }
    let Some(ours) = v["metadata"].as_object_mut() else { return };
    for (k, x) in theirs {
        match (ours.get_mut(k), x) {
            (Some(Value::Object(a)), Value::Object(b)) => {
                for (k, x) in b {
                    a.entry(k).or_insert_with(|| x.clone());
                }
            }
            (Some(_), _) => {}
            (None, _) => drop(ours.insert(k.clone(), x.clone())),
        }
    }
}
