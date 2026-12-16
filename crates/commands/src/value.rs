//! One way to write a value (G-76): every command that sets a parameter comes through here. Vectors take a list, named components
//! ({"master": 1.2}, {"x": 40}; the others stay as they are) or, where both mean the same thing, one number; what had to be brought into
//! the range of a parameter is told to the caller.
use pn_base::*;
use pn_model::{ParamDef, ParamSchema, ParamSet, ParamType, Sequence, params::parse_value};
use serde_json::{Value, json};
use std::cell::RefCell;

thread_local! {
    static CLAMPED: RefCell<Vec<Value>> = const { RefCell::new(vec![]) };
}
thread_local! {
    static WARNINGS: RefCell<Vec<String>> = const { RefCell::new(vec![]) };
}
thread_local! {
    static READ: RefCell<Vec<String>> = const { RefCell::new(vec![]) };
}
/// Values that were written as text with a unit: in what they were understood.
pub(crate) fn take_read() -> Vec<String> {
    READ.with(|r| std::mem::take(&mut *r.borrow_mut()))
}
pub(crate) fn read_as(id: &str, what: String) {
    READ.with(|r| {
        let (mut r, s) = (r.borrow_mut(), format!("{id} = {what}"));
        if !r.contains(&s) {
            r.push(s)
        }
    })
}
/// The same for a value of a parameter.
pub(crate) fn note_read(d: &ParamDef, v: &Value) {
    if let Some(k) = v.get("keys").and_then(Value::as_array) {
        k.iter().filter_map(|k| k.get("v")).for_each(|x| note_read(d, x));
        return;
    }
    let text = v.is_string() || v.as_array().is_some_and(|a| a.iter().any(Value::is_string));
    if !text || matches!(d.ty, ParamType::Choice | ParamType::Bool | ParamType::Str | ParamType::Color) {
        return;
    }
    if let Ok(x) = parse_value(d, &full(d, v)) {
        let n: Vec<String> = x[..d.ty.comps().max(1)].iter().map(|x| pn_model::params::num(*x).to_string()).collect();
        let unit = d.unit.split('@').next().unwrap_or("");
        read_as(d.id, format!("{}{}{unit}", n.join(", "), if unit.is_empty() { "" } else { " " }))
    }
}
/// What is said of a payload of the clipboard that Pounce 0.4 wrote: it holds nothing of what 0.4 does not know (the window says it in its words).
pub const OF_04: &str = "copied in Pounce 0.4: it holds nothing of what 0.4 does not know (what an AI did, the right eye of a recording and the like); what was copied there keeps it";
/// A payload of clips, nodes, a grade, windows or nodes of a composition that is pasted, and that 0.4.x wrote (it says no `minor`): said so.
pub(crate) fn pasted(v: &Value) {
    // (what was copied is also of the agents who made it: `by`, beside what carries that by itself)
    let by: Vec<String> = v["by"].as_array().into_iter().flatten().filter_map(|w| w.as_str().map(str::to_string)).collect();
    pn_model::by_ai::made_with(&by);
    let ours = matches!(v["pounce"].as_str(), Some("clips" | "nodes" | "grade" | "windows" | "comp_nodes"));
    if ours && v["minor"].as_u64().is_none() {
        warn(OF_04.into())
    }
}
/// Something the caller should know although the command did what it said.
pub(crate) fn warn(s: String) {
    WARNINGS.with(|w| {
        let mut w = w.borrow_mut();
        if !w.contains(&s) {
            w.push(s)
        }
    })
}
pub(crate) fn take_warnings() -> Vec<String> {
    // (letters that a PDF of this call left out, as no font of this Mac has them)
    let left = pn_interchange::report::unprintable();
    if !left.is_empty() {
        warn(left_out(&left))
    }
    WARNINGS.with(|w| std::mem::take(&mut *w.borrow_mut()))
}
/// What is said of letters that are not on the paper.
pub(crate) fn left_out(letters: &[char]) -> String {
    format!("no font of this Mac has {}: left out of the PDF", letters.iter().map(|c| format!("'{c}' (U+{:04X})", *c as u32)).collect::<Vec<_>>().join(", "))
}
/// What `f` tells about the values it was given: ranges and warnings.
pub fn told<T>(f: impl FnOnce() -> T) -> (T, Vec<Value>) {
    take_clamped();
    take_warnings();
    let r = f();
    (r, take_clamped().into_iter().chain(take_warnings().into_iter().map(Value::from)).collect())
}
/// What `f` does is only looked at: what it tells is nobody's, and what was told before stays.
pub(crate) fn quietly<T>(f: impl FnOnce() -> T) -> T {
    let was = (CLAMPED.take(), WARNINGS.take());
    let r = f();
    CLAMPED.set(was.0);
    WARNINGS.set(was.1);
    r
}
/// Values of the running command that were outside of their range.
pub(crate) fn take_clamped() -> Vec<Value> {
    CLAMPED.with(|c| std::mem::take(&mut *c.borrow_mut()))
}
/// How many there are so far.
pub(crate) fn clamped() -> usize {
    CLAMPED.with_borrow(Vec::len)
}
/// Names of the components of a vector, in order.
pub fn components(schema: &str, d: &ParamDef) -> &'static [&'static str] {
    pn_model::params::axis_names(schema, d)
}
/// The value as a list (null = stays) when it names components or is one number for a pair; otherwise as it came.
pub fn vector(s: &ParamSchema, d: &ParamDef, v: &Value) -> Result<Value> {
    let n = d.ty.comps();
    if n < 2 {
        return Ok(v.clone());
    }
    let names = components(s.id, d);
    match v {
        Value::Number(_) if d.ty == ParamType::Vec2 => Ok(json!([v, v])),
        Value::String(x) if d.ty == ParamType::Vec2 && !x.starts_with('#') => Ok(json!([v, v])),
        Value::Number(_) => bail!(
            "{}: one number is not enough, it has {n} components ({}): write a list, or name one: {{\"{}\": {v}}}",
            d.id,
            names.join(", "),
            names.last().copied().unwrap_or("x")
        ),
        Value::Object(m) if let Some(ks) = m.get("keys").and_then(Value::as_array) => {
            let keys = ks.iter().map(|k| {
                let mut k = k.clone();
                if let Some(x) = k.get("v") {
                    k["v"] = full(d, &vector(s, d, x)?)
                }
                Ok(k)
            });
            let mut out = v.clone();
            out["keys"] = json!(keys.collect::<Result<Vec<Value>>>()?);
            Ok(out)
        }
        Value::Object(m) if !m.is_empty() && !m.contains_key("enabled") && !m.contains_key("link") && !m.contains_key("axes") => {
            let mut out = vec![Value::Null; n];
            for (k, x) in m {
                let at = names.iter().position(|c| c == k).or((k == "y" && names.get(3) == Some(&"master")).then_some(3));
                out[at.with_context(|| format!("{}: no component '{k}'; it has {}", d.id, names.join(", ")))?] = x.clone()
            }
            Ok(Value::Array(out))
        }
        // the other one would be its default, which nobody said
        Value::Array(a) if d.ty == ParamType::Vec2 && a.len() == 1 => bail!(
            "{}: one number is not enough, it has {n} components ({}): write both, null for one that stays, or name one: {{\"{}\": {}}}",
            d.id,
            names.join(", "),
            names[0],
            a[0]
        ),
        _ => Ok(v.clone()),
    }
}
/// A value as a person or an agent says it (`param_set`, `keyframe`, `grade_node op=set`), as the file keeps it (G-52a).
pub(crate) fn kept_of(s: &ParamSchema, id: &str, v: &Value) -> Value {
    let said = pn_model::spoken::of(s.id, id);
    if said.same() {
        return v.clone();
    }
    factor_like(s, id, v);
    pn_model::spoken::keep_json(said, v)
}
/// A number of earlier versions, which said a factor (between 0 and 2, not whole), is what it says now, and that is told (E-3): a number, the
/// value of keys and of a key that is edited, an expression that is only a number.
pub(crate) fn factor_like(s: &ParamSchema, id: &str, v: &Value) {
    let said = pn_model::spoken::of(s.id, id);
    let Some(d) = s.def(id).filter(|_| !said.same()) else { return };
    let one = |v: &Value| v.as_f64().or_else(|| v.as_str()?.trim().trim_start_matches('=').trim().parse().ok()).filter(|x: &f64| *x > 0.0 && *x < 2.0 && x.fract() != 0.0);
    let keys = v["keys"].as_array().into_iter().flatten().map(|k| &k["v"]);
    let found = [v, &v["v"], &v["value"], &v["link"]].into_iter().chain(keys).find_map(one);
    if let Some(x) = found {
        warn(format!("{id} {x} is {x} more than as it is: {id} is {}; a factor of {x} is {}", pn_model::spoken::says(s.id, d).unwrap_or_default(), said.show(x)))
    }
}
/// Components that were not given take their default (a key has all of them).
fn full(d: &ParamDef, v: &Value) -> Value {
    match v.as_array() {
        Some(a) => Value::Array(a.iter().enumerate().map(|(i, x)| if x.is_null() { json!(d.def[i.min(3)]) } else { x.clone() }).collect()),
        None => v.clone(),
    }
}
/// A value that is the default of its table is nothing, unless something else lies under it (captions: the style of their track): there it is written down.
pub fn over(ps: &mut ParamSet, s: &'static ParamSchema, id: &str, under: &ParamSet) {
    let Some(d) = s.def(id).filter(|d| d.ty != ParamType::Str && ps.is_default(id) && under.find(id).is_some()) else { return };
    let n = d.ty.comps();
    let x = if n == 1 { json!(d.def[0]) } else { json!(d.def[..n]) };
    if let Ok(one) = serde_json::from_value::<ParamSet>(json!({ id: x })) {
        ps.merge(&one)
    }
}
/// Sets a parameter. `seq`: where names of tracks are looked up.
pub fn set(ps: &mut ParamSet, s: &'static ParamSchema, id: &str, v: &Value, key_time: Option<Time>, seq: Option<&Sequence>) -> Result<()> {
    let Some(d) = s.def(id) else { return ps.set_json(s, id, v, key_time) };
    let v = match (id, v, seq) {
        // the list of the window has "none" too
        (pn_model::duck::SOURCE, Value::String(t), Some(_)) if t.is_empty() && pn_model::actor() == "person" => Value::Null,
        (pn_model::duck::SOURCE, _, Some(q)) if !v.is_null() => json!(audio_track(id, q, v)?),
        (pn_model::duck::GATE_KEY | pn_model::duck::COMP_KEY | pn_model::duck::FX_KEY, Value::String(t), Some(_)) if t == OWN || t.is_empty() && pn_model::actor() == "person" => Value::Null,
        (pn_model::duck::GATE_KEY | pn_model::duck::COMP_KEY | pn_model::duck::FX_KEY, _, Some(q)) if !v.is_null() => json!(audio_track(id, q, v)?),
        ("ir", _, _) if s.id == pn_audio::ir::KIND => json!(crate::responses::path(v)?),
        ("audio_of", _, Some(q)) if s.id == "job" && !v.is_null() => json!(crate::sound_file::source(q, v)?),
        ("burn_track", _, Some(q)) if s.id == "job" && !v.is_null() => json!(crate::tools::burn_track(q, v)?),
        ("matte_of", _, Some(q)) if s.id == "job" && !v.is_null() => json!(crate::sound_file::matte_of(q, v)?),
        _ => vector(s, d, v)?,
    };
    if let (true, Some(f)) = (s.id == "title" && id == "font", v.as_str()) {
        if !pn_engine::needs::known_font(f) {
            warn(format!("the font '{f}' is not installed: another one stands in for it"))
        }
    }
    named(d, &v)?;
    note_read(d, &v);
    note_range(s, d, &v);
    // two keys at one time are one: the later of the two
    if let Some(k) = v.get("keys").and_then(Value::as_array) {
        let mut t: Vec<i64> = k.iter().filter_map(|k| Some(Time::from_secs(k.get("t")?.as_f64()?).0)).collect();
        let n = t.len();
        t.sort_unstable();
        t.dedup();
        if t.len() < n {
            warn(format!("{id}: {n} keys were given at {} times: of several at the same time the last one is kept", t.len()))
        }
    }
    if s.id == "node" && id.starts_with("qual_") && matches!(d.ty, ParamType::Vec4) && components(s.id, d).first() == Some(&"low") {
        if let (Some(lo), Some(hi)) = (v.get(0).and_then(Value::as_f64), v.get(1).and_then(Value::as_f64)) {
            if lo > hi {
                warn(format!("{id}: low {lo} is above high {hi}: the key selects nothing"))
            }
        }
    }
    ps.set_json(s, id, &v, key_time)?;
    exactly(ps, d, &v);
    Ok(())
}
/// Of a number of which 24 bits hold too little, what was given (`pn_model::exact`); of keyframes that is said, because they have none.
fn exactly(ps: &mut ParamSet, d: &ParamDef, v: &Value) {
    if !pn_model::exact::wide(d) {
        return;
    }
    let number = |v: &Value| match v {
        Value::Number(n) => n.as_f64(),
        Value::String(t) => t.trim().parse().ok(),
        _ => None,
    };
    // (a switch or an expression alone leaves the number as it is)
    let given = match v {
        Value::Object(m) => match m.get("value") {
            None if !m.contains_key("keys") => return,
            x => x.unwrap_or(&Value::Null),
        },
        x => x,
    };
    pn_model::exact::keep(ps, d, if ps.animated(d.id) { None } else { number(given) });
    let keys: Vec<&Value> = match v.get("keys").and_then(Value::as_array) {
        Some(k) => k.iter().filter_map(|k| k.get("v")).collect(),
        None if ps.animated(d.id) => vec![v],
        None => vec![],
    };
    for x in keys.into_iter().filter_map(number) {
        let held = (x as f32) as f64;
        if (held - x).abs() > 5e-4 {
            warn(format!("{}: a keyframe holds {x} as {held}; without keyframes the number is exact (let the progress of it move instead)", d.id))
        }
    }
}
/// The sum or the product of a number that is kept exactly.
pub(crate) fn changed(ps: &mut ParamSet, d: &ParamDef, was: Option<f64>, add: f64, mul: f64) {
    if let Some(x) = was.filter(|_| pn_model::exact::wide(d) && !ps.animated(d.id)) {
        pn_model::exact::keep(ps, d, Some((x + add) * mul))
    }
}
/// Sets components that were computed. What the parameter cannot hold is told like a value that was given.
pub(crate) fn put(ps: &mut ParamSet, s: &'static ParamSchema, id: &str, v: [f32; 4], key_time: Option<Time>) -> Result<()> {
    if let Some(d) = s.def(id) {
        note_components(s, d, &v, &[true; 4])
    }
    ps.set(s, id, v, key_time)
}
/// Components that are stored as they are written elsewhere.
pub(crate) fn note(s: &ParamSchema, d: &ParamDef, v: &[f32; 4]) {
    note_components(s, d, v, &[true; 4])
}
/// The longest that a call waits for a job, seconds.
pub const WAIT: f64 = 25.0;
/// What is told of a number that was cut off at a limit.
pub fn cut(what: &str, asked: f64, most: f64) -> Value {
    json!({"param": what, "asked": asked, "set": most, "range": [0, most], "unit": "s"})
}
/// A number that is cut off at a limit of the command, said.
pub(crate) fn capped(what: &str, asked: f64, most: f64) -> f64 {
    if asked > most {
        CLAMPED.with(|c| c.borrow_mut().push(cut(what, asked, most)))
    }
    asked.min(most)
}
/// A side of a picture: pictures are coded in pairs of rows and columns. One that is not even is said.
pub(crate) fn even(what: &str, asked: u32) -> u32 {
    let used = asked & !1;
    if used != asked {
        CLAMPED.with(|c| c.borrow_mut().push(json!({"param": what, "asked": asked, "set": used, "range": pn_model::limits::SIDE, "unit": "px", "why": "sides are even"})))
    }
    used
}
/// A time that was brought into its range, said once.
pub(crate) fn brought(what: &str, asked: Time, used: Time, range: (Time, Time)) -> Time {
    let s = |t: Time| (t.secs() * 1e6).round() / 1e6;
    let v = json!({"param": what, "asked": s(asked), "set": s(used), "range": [s(range.0), s(range.1)], "unit": "s"});
    CLAMPED.with(|c| {
        let mut c = c.borrow_mut();
        if !c.contains(&v) {
            c.push(v)
        }
    });
    used
}
/// A place in a list of `n` others: past the end is the end, and said.
pub(crate) fn place(what: &str, asked: i64, n: usize) -> usize {
    let used = asked.clamp(0, n as i64);
    if used != asked {
        CLAMPED.with(|c| c.borrow_mut().push(json!({"param": what, "asked": asked, "set": used, "range": [0, n]})))
    }
    used as usize
}
/// A value as it is written: a track by its name.
pub(crate) fn shown(q: &Sequence, id: &str, v: Value) -> Value {
    if id == "audio_of" {
        return json!(crate::sound_file::shown(q, v.as_str().unwrap_or("")));
    }
    if id == "matte_of" {
        let t = v.as_str().unwrap_or("");
        return json!(if t.is_empty() { "none".into() } else if pn_engine::export::matte_of(q, t).is_ok() { t.to_string() } else { format!("{t} (gone)") });
    }
    if id == "burn_track" {
        return json!(crate::tools::burnt(q, v.as_str().unwrap_or("")));
    }
    if id != pn_model::duck::FX_KEY && !pn_model::duck::LISTENS.iter().any(|x| x.0 == id) {
        return v;
    }
    match v.as_str().and_then(pn_model::duck::id) {
        Some(t) if q.track(t).is_some() => json!(q.track_label(t)),
        Some(t) => json!(format!("track:{t} (gone)")),
        None if id != pn_model::duck::SOURCE && v.as_str().is_none_or(str::is_empty) => json!(OWN),
        None => v,
    }
}
/// What the key of a gate or compressor is without another track.
pub(crate) const OWN: &str = "own";
/// An audio track, however it is named ("A2", its name, "track:12"), as it is kept: by its id.
fn audio_track(which: &str, q: &Sequence, v: &Value) -> Result<String> {
    let names = || q.audio.iter().map(|t| q.track_label(t.id)).collect::<Vec<_>>().join(", ");
    // a bare number would be its place, its number or its id: nobody can tell
    let id = crate::track_of(v, q).ok().filter(|_| v.is_string()).filter(|id| q.audio.iter().any(|t| t.id == *id));
    id.map(|id| format!("track:{id}")).with_context(|| format!("{which}: {v} is not an audio track; use one of {}{}", names(), if which == pn_model::duck::SOURCE { "" } else { ", or \"own\" for its own sound" }))
}
/// Choices and switches are named by who writes them by hand; only the interface (and what Pounce keeps itself) counts them.
pub(crate) fn named(d: &ParamDef, v: &Value) -> Result<()> {
    let who = pn_model::actor();
    if !matches!(d.ty, ParamType::Choice | ParamType::Bool) || !(who.starts_with("agent:") || who == "cli") {
        return Ok(());
    }
    if let Some(k) = v.get("keys").and_then(Value::as_array) {
        return k.iter().filter_map(|k| k.get("v")).try_for_each(|x| named(d, x));
    }
    let v = v.get("value").unwrap_or(v);
    ensure!(!v.is_number(), "{}: expected {}, not {v}", d.id, pn_model::params::form(d));
    Ok(())
}
/// What a value outside of the range of a parameter becomes is said, never silent.
fn note_range(s: &ParamSchema, d: &ParamDef, v: &Value) {
    // of an axis, what is said of it
    for (c, x) in v.get("axes").and_then(Value::as_array).into_iter().flatten().enumerate().take(d.ty.comps()) {
        let list: Vec<&Value> = x.get("keys").and_then(Value::as_array).map_or(vec![x], |k| k.iter().filter_map(|k| k.get("v")).collect());
        for n in list.into_iter().filter_map(Value::as_f64) {
            let (mut asked, mut given) = (d.def, vec![false; d.ty.comps()]);
            (asked[c], given[c]) = (n as f32, true);
            note_components(s, d, &asked, &given)
        }
    }
    if v.get("axes").is_some() {
        return;
    }
    let values: Vec<&Value> = match v.get("keys").and_then(Value::as_array) {
        Some(k) => k.iter().filter_map(|k| k.get("v")).collect(),
        None => vec![v.get("value").unwrap_or(v)],
    };
    for x in values {
        let given: Vec<bool> = (0..d.ty.comps().max(1)).map(|i| x.as_array().is_none_or(|a| a.get(i).is_some_and(|x| !x.is_null()))).collect();
        let Ok(asked) = parse_value(d, &full(d, x)) else { continue };
        note_components(s, d, &asked, &given)
    }
}
fn note_components(s: &ParamSchema, d: &ParamDef, asked: &[f32; 4], given: &[bool]) {
    if matches!(d.ty, ParamType::Choice | ParamType::Bool | ParamType::Str) {
        return;
    }
    for (i, a) in asked.iter().enumerate().take(d.ty.comps().max(1)).filter(|(i, _)| given.get(*i) == Some(&true)) {
        let used = if d.ty == ParamType::Int { a.round() } else { *a }.clamp(d.min, d.max);
        if used != *a {
            let name = match components(s.id, d).get(i) {
                Some(c) => format!("{}.{c}", d.id),
                None => d.id.into(),
            };
            // (in the number that is spoken, G-52a)
            let said = pn_model::spoken::of(s.id, d.id);
            let n = |x: f32| if said.same() { json!(x) } else { pn_model::params::num(said.show32(x)) };
            CLAMPED.with(|c| c.borrow_mut().push(json!({"param": name, "asked": n(*a), "set": n(used), "range": [n(d.min), n(d.max)], "unit": d.unit})))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pn_model::schemas;
    /// W6 of gate V-6, run 5: every number of every table with every unit. A unit that is not its own is refused with those that are; percent are one only
    /// of a factor or a share.
    #[test]
    fn a_unit_is_the_parameters_own() {
        use crate::tools::objects as o;
        let mut all: Vec<&'static ParamSchema> = vec![schemas::clip_video(), schemas::clip_audio(), schemas::track_audio(), schemas::node(), schemas::window(), schemas::title(), schemas::layer(), schemas::transform_node(), schemas::job()];
        all.extend([o::clip(), o::media(), o::project(), o::timeline(), o::track(), o::marker(), o::bin(), o::transition(), o::node(), o::window()]);
        all.extend(schemas::VIDEO_FX.iter().chain(schemas::AUDIO_FX).chain(schemas::TRANSITIONS).chain(schemas::GENERATORS));
        let units = ["%", "dB", "px", "s", "ms", "f", "Hz", "kHz", "°", "deg", "stops", "EV", "K", "st", "pt", "nits", "x", "LUFS", "dBTP", ":1", "cents", "bananas"];
        let (mut n, mut bad, mut percent) = (0, vec![], std::collections::BTreeSet::new());
        for s in all {
            for d in s.defs.iter().filter(|d| matches!(d.ty, ParamType::Float | ParamType::Angle | ParamType::Int | ParamType::Vec2)) {
                let own = d.unit.split('@').next().unwrap();
                for u in units {
                    n += 1;
                    // (the shape of a pixel is said as a ratio: "50 :1" is one, though far too wide)
                    if d.id == "pixel_aspect" && u == ":1" {
                        continue;
                    }
                    let same = u.eq_ignore_ascii_case(own) || (u, own) == ("deg", "°") || (u, own) == ("x", "×") || u == "x" && own.is_empty() && pn_model::params::takes_percent(d) && d.def[0] == 1.0;
                    let want = if same { Some(1.0) } else if u == "%" && pn_model::params::takes_percent(d) { Some(0.01) } else { None };
                    let got = parse_value(d, &vector(s, d, &json!(format!("50 {u}"))).unwrap());
                    match (&got, want) {
                        (Ok(x), Some(k)) if (x[0] - 50.0 * k).abs() < 1e-4 => {}
                        (Err(e), None) if format!("{e:#}").contains(&pn_model::params::units(d)) && format!("{e:#}").contains(d.id) => {}
                        _ => bad.push(format!("{}.{} ({own}) = 50 {u}: {got:?}", s.id, d.id)),
                    }
                    if u == "%" && got.is_ok() && own != "%" {
                        percent.insert(format!("{}.{} {}", s.id, d.id, d.unit));
                        // never of what has a unit that is no factor, nor of a count or a range of hundreds
                        if !(own.is_empty() || own == "×") || d.ty == ParamType::Int || d.id.contains("_q") && d.id.starts_with("eq") || own.is_empty() && d.def[0] != 1.0 && (d.max > 1.0 || d.min < -1.0) {
                            bad.push(format!("{}.{} takes percent", s.id, d.id))
                        }
                    }
                }
            }
        }
        assert!(bad.is_empty() && n > 6000 && percent.len() > 20, "{n} {} {:#?}\n{percent:?}", bad.len(), &bad[..bad.len().min(30)]);
    }
    fn put(s: &'static ParamSchema, id: &str, v: Value) -> Result<[f32; 4]> {
        let mut p = ParamSet::default();
        set(&mut p, s, id, &v, None, None)?;
        Ok(p.get(s, s.find(id).unwrap(), Time::ZERO))
    }
    #[test]
    fn one_rule_for_every_vector() {
        let n = schemas::node();
        assert_eq!(put(n, "gain", json!({"master": 1.2})).unwrap(), [1.0, 1.0, 1.0, 1.2]);
        assert_eq!(put(n, "gain", json!({"r": 1.1, "b": 0.9})).unwrap(), [1.1, 1.0, 0.9, 1.0]);
        assert_eq!(put(n, "lift", json!([0.1, 0.1, 0.1, 0.0])).unwrap(), [0.1, 0.1, 0.1, 0.0]);
        let e = put(n, "gain", json!(1.2)).unwrap_err().to_string();
        assert!(e.contains("r, g, b, master") && e.contains("\"master\""), "{e}");
        assert!(put(n, "gain", json!({"q": 1})).unwrap_err().to_string().contains("r, g, b, master"));
        assert!(put(schemas::window(), "softness", json!(0.15)).is_err());
        assert_eq!(put(schemas::window(), "softness", json!({"left": 0.5})).unwrap(), [0.5, 0.1, 0.1, 0.1]);
        let c = schemas::clip_video();
        assert_eq!(put(c, "zoom", json!(1.5)).unwrap()[..2], [1.5, 1.5]);
        assert_eq!(put(c, "position", json!({"y": 40})).unwrap()[..2], [0.0, 40.0]);
        // every vector of every table has as many names as components
        for s in [schemas::node(), schemas::window(), schemas::clip_video(), schemas::clip_audio(), schemas::track_audio(), schemas::title(), schemas::job()] {
            for d in s.defs.iter().filter(|d| d.ty.comps() > 1) {
                assert!(components(s.id, d).len() >= d.ty.comps().min(3), "{}.{}", s.id, d.id);
            }
        }
    }
    #[test]
    fn clamps_are_told() {
        take_clamped();
        put(schemas::node(), "exposure", json!(50)).unwrap();
        let c = take_clamped();
        assert_eq!((c.len(), c[0]["param"].as_str(), c[0]["asked"].as_f64()), (1, Some("exposure"), Some(50.0)));
        put(schemas::node(), "exposure", json!(1)).unwrap();
        assert!(take_clamped().is_empty());
    }
}
