//! Sound that is switched off: effects of strips and clips, bands of equalisers. Groups of a strip (compressor, gate, limiter, ducking, the
//! equaliser itself) have switches of their own, which `awake` knows. A muted track or output is not off: it is adjusted as it is.
use super::{MAIN, strip::fx_name};
use crate::awake::{Edit, Off, Switch, What, called, edits};
use crate::objects::{Obj, find_fx};
use crate::session::Session;
use pn_model::*;
use serde_json::{Value, json};

pub(crate) fn off(s: &Session, tool: &str, args: &Value) -> Vec<Off> {
    let list = edits(tool, args);
    list.iter().flat_map(|e| effect(s, e).into_iter().chain(band(s, e, &list))).collect()
}
/// An edit that takes a band out: it wakes nothing.
pub fn takes_out(e: &Edit) -> bool {
    band_of(e.param).is_some_and(|(_, k)| k == "type") && e.value.as_f64() == Some(0.0)
}
/// Band and part of "eq3_freq".
fn band_of(param: &str) -> Option<(usize, &str)> {
    let (n, k) = param.strip_prefix("eq")?.split_once('_')?;
    Some((n.parse().ok().filter(|n| (1..=6).contains(n))?, k)).filter(|x| ["type", "freq", "gain", "q"].contains(&x.1))
}
fn effect(s: &Session, e: &Edit) -> Vec<Off> {
    let (Some(Obj::Fx(_, f)), Some(q)) = (s.object_at(e.target), s.seq()) else { return vec![] };
    let Some(x) = find_fx(q, f).filter(|x| schemas::audio_fx(&x.kind).is_some()) else { return vec![] };
    if takes_out(e) {
        return vec![];
    }
    let clip = q.tracks().flat_map(|t| &t.clips).find(|c| c.afx.iter().any(|y| y.id == f));
    // in a clip that is off it would not be heard either
    let mut v: Vec<Off> = crate::awake::clip(clip).into_iter().collect();
    if x.enabled {
        return v;
    }
    let owner = match clip {
        Some(c) => Obj::Clip(c.id),
        None => q.audio.iter().find(|t| t.afx.iter().any(|y| y.id == f)).map_or(MAIN, |t| Obj::Track(t.id)),
    };
    v.push(Off::itself(What::Effect, Switch { tool: "fx", args: json!({"op": "enable", "fx": format!("fx:{f}")}), name: called(s, fx_name(x), &owner) }));
    v
}
/// A band without a type comes back as what it is by default.
fn band(s: &Session, e: &Edit, all: &[Edit]) -> Option<Off> {
    let (n, _) = band_of(e.param).filter(|b| b.1 != "type")?;
    let ty = format!("eq{n}_type");
    let (o, t, _) = s.param_at(&format!("{}.{ty}", e.target))?;
    let r = s.table_ref(&o, t)?;
    if r.set.float(r.schema, &ty, r.t) >= 0.5 || all.iter().any(|y| y.target == e.target && y.param == ty) {
        return None;
    }
    // of its kind, or a bell
    let d = r.schema.def(&ty)?;
    let kind = if d.def[0] >= 0.5 { d.def[0] } else { 3.0 };
    Some(Off::itself(What::Band, Switch { tool: "param_set", args: json!({"target": e.target, "values": {ty: kind}, "at": "playhead"}), name: called(s, &super::eq::band_name(n - 1), &o) }))
}
