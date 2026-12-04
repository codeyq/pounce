//! Why a value is refused: the object or the argument, the value, what is possible (Q-054). One place for what several commands say.
use pn_base::*;
use pn_model::{limits, schemas};
use serde_json::Value;

/// A frame rate as it is written ("25", "29.97", "30000/1001").
pub fn frame_rate(v: &str, what: &str) -> Result<FrameRate> {
    FrameRate::parse(v).filter(|r| r.num > 0 && r.den > 0).with_context(|| {
        format!("{what}: '{v}' is not a frame rate: 1 to 1000 frames per second are possible, such as 24, 29.97 or 30000/1001")
    })
}
/// One that a timeline can have: every frame begins at a whole tick.
pub fn timeline_rate(v: &str, what: &str) -> Result<FrameRate> {
    let r = frame_rate(v, what)?;
    pn_model::edit::check_rate(r).with_context(|| format!("{what}: '{v}'"))?;
    Ok(r)
}
/// The label of a timeline's first frame: a whole one of a day, as tapes and files have it.
pub fn start_timecode(s: &str, r: FrameRate) -> Result<(i64, bool)> {
    let last = r.nominal() * 86_400;
    let f = crate::args::label(s, r).filter(|f| (0..last).contains(f));
    let f = f.with_context(|| format!("start_timecode: '{s}' is not a timecode at {r}: hh:mm:ss:ff from 00:00:00:00 to {} are possible", r.timecode(last - 1, false)))?;
    Ok((f, s.contains([';', ','])))
}
/// A colour space by its id, or those that are nearest. A curve whose maker has published no formula says so, and what to do instead.
pub fn space(id: &str) -> Result<&'static pn_color::SpaceDef> {
    pn_color::find_space(id).with_context(|| match pn_color::unpublished(id) {
        Some(u) => u.say(),
        None => format!("unknown color space '{id}'. Try: {}", crate::nearest(id, pn_color::spaces().iter().map(|s| s.id)).join(", ")),
    })
}
/// What a picture may have been recorded in: a colour space, or a curve without a published formula.
pub fn input_space(id: &str) -> Result<&'static pn_color::SpaceDef> {
    match pn_color::input_space(id).or_else(|| pn_color::unpublished(id).map(|u| &u.shown)) {
        Some(d) => Ok(d),
        None => space(id),
    }
}
/// The one object that is called so: (id, name, what tells it apart). None: nobody is. Several of one name are refused with all of them and their
/// ids; the first one of a list is never taken. (An id is looked for before this, so that a name that looks like one hides nothing.)
pub fn called(kind: &str, name: &str, all: impl IntoIterator<Item = (Id, String, String)>) -> Result<Option<Id>> {
    // what has no name is not meant by an empty one
    ensure!(!crate::args::blank(name), "an empty name names no {kind}");
    let v: Vec<_> = all.into_iter().filter(|x| sys::same_name(&x.1, name)).collect();
    match &v[..] {
        [] => Ok(None),
        [x] => Ok(Some(x.0)),
        many => {
            let one = |x: &(Id, String, String)| format!("{kind}:{}{}", x.0, if x.2.is_empty() { String::new() } else { format!(" ({})", x.2) });
            bail!("{} {kind}s are called '{name}': {}; name one by its id. Nothing was changed", many.len(), many.iter().map(one).take(12).collect::<Vec<_>>().join(", "))
        }
    }
}
/// Others that are called like one that was just named: it is said that the name alone means none of them any more. (id, name) of all of the kind.
pub(crate) fn namesakes<'a>(kind: &str, own: Id, all: impl IntoIterator<Item = (Id, &'a str)> + Clone) {
    let name = all.clone().into_iter().find(|x| x.0 == own).map_or("", |x| x.1);
    let same: Vec<String> = all.into_iter().filter(|x| x.0 != own && sys::same_name(x.1, name)).map(|x| format!("{kind}:{}", x.0)).take(6).collect();
    if !same.is_empty() && pn_model::actor() != "person" {
        crate::value::warn(format!("'{name}' is also the name of {}: name each by its id, this one is {kind}:{own}", same.join(", ")))
    }
}
/// A place in a list of `n`; `most`: the last one that can be named.
pub fn index(a: &crate::Args, key: &str, most: usize) -> Result<usize> {
    let x = a.get(key).with_context(|| format!("{key} is required: 0 to {most}"))?;
    x.as_i64().and_then(|i| usize::try_from(i).ok()).filter(|i| *i <= most).with_context(|| format!("{key} must be 0 to {most}, not {x}"))
}
/// The place where something goes in a list, `most` is its end. What a person drops past the end goes to the end; a number is meant.
pub fn place(key: &str, i: i64, most: usize) -> Result<usize> {
    if pn_model::actor() == "person" {
        return Ok(i.clamp(0, most as i64) as usize);
    }
    usize::try_from(i).ok().filter(|i| *i <= most).with_context(|| format!("{key} must be 0 to {most}, not {i}"))
}
/// A number that no parameter can hold, with where it stands and what is possible there.
pub fn too_large(v: &Value) -> Option<String> {
    fn find(v: &Value, path: &mut Vec<String>) -> Option<(String, f64)> {
        match v {
            Value::Number(n) => n.as_f64().filter(|x| x.abs() > f32::MAX as f64).map(|x| (path.join("."), x)),
            Value::Array(a) => a.iter().enumerate().find_map(|(i, x)| inside(x, i.to_string(), path)),
            Value::Object(m) => m.iter().find_map(|(k, x)| inside(x, k.clone(), path)),
            _ => None,
        }
    }
    fn inside(v: &Value, step: String, path: &mut Vec<String>) -> Option<(String, f64)> {
        path.push(step);
        let r = find(v, path);
        path.pop();
        r
    }
    let (at, x) = find(v, &mut vec![])?;
    // a parameter says its own range
    let tables =
        [schemas::clip_video(), schemas::clip_audio(), schemas::node(), schemas::track_audio(), schemas::title(), schemas::window()];
    let own = at.split('.').rev().find_map(|k| tables.iter().find_map(|t| t.def(k)).filter(|d| d.max > d.min));
    let possible = match own {
        Some(d) if d.unit.is_empty() => format!("{} to {}", d.min, d.max),
        Some(d) => format!("{} to {} {}", d.min, d.max, d.unit),
        None => "numbers of at most 3.4e38".into(),
    };
    Some(format!("out of range: {at} is {x:e}, possible are {possible}"))
}
/// Why a time or a length could not be read: it may be one that is too long.
pub fn time(key: &str, v: &Value, r: FrameRate, what: &str) -> String {
    if let Some(why) = v.as_str().and_then(|s| crate::args::short(s, r)) {
        return format!("'{key}': {why}");
    }
    let n = match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => {
            let s = s.trim().trim_start_matches(['+', '-']);
            let num = |x: &str| x.trim().parse::<f64>().ok();
            match s.strip_suffix("ms").map(|x| num(x).map(|x| x / 1000.0)).or(s.strip_suffix('s').map(num)) {
                Some(x) => x,
                None => s.strip_suffix('f').map_or_else(|| num(s), |x| num(x).map(|x| x / r.fps())),
            }
        }
        _ => None,
    };
    let most = limits::TIMELINE;
    match n {
        Some(x) if !(x.abs() <= most.secs()) => {
            format!("'{key}': {v} is out of range: {what} of at most {} ({} s) is possible", most.clock(), most.secs())
        }
        _ => format!("'{key}': cannot read {v} as {what}"),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_number_that_nothing_can_hold_is_named() {
        assert_eq!(
            too_large(&json!({"a": [1, {"b": 1e300}]})).as_deref(),
            Some("out of range: a.1.b is 1e300, possible are numbers of at most 3.4e38")
        );
        assert_eq!(
            too_large(&json!({"values": {"opacity": 1e308}})).as_deref(),
            Some("out of range: values.opacity is 1e308, possible are 0 to 100 %")
        );
        assert_eq!(too_large(&json!({"a": [1, 3.0e38, -5]})), None);
    }
    #[test]
    fn a_time_that_is_too_long_is_not_one_that_cannot_be_read() {
        let r = FrameRate::new(25, 1);
        for v in [json!(99999999), json!("99999999s"), json!("99999999"), json!("-99999999000ms"), json!("999999999f")] {
            let e = time("at", &v, r, "a time");
            assert!(e.contains("is out of range: a time of at most 1000:00:00.000 (3600000 s) is possible"), "{e}");
        }
        assert_eq!(time("at", &json!("soon"), r, "a time"), "'at': cannot read \"soon\" as a time");
    }
    #[test]
    fn rates_and_places() {
        assert!(frame_rate("0", "rate").unwrap_err().to_string().contains("rate: '0' is not a frame rate: 1 to 1000"));
        let a = |v: Value| crate::Args::new(v).unwrap();
        assert_eq!(index(&a(json!({"index": 2})), "index", 3).unwrap(), 2);
        assert_eq!(index(&a(json!({"index": -5})), "index", 3).unwrap_err().to_string(), "index must be 0 to 3, not -5");
        assert_eq!(index(&a(json!({})), "index", 3).unwrap_err().to_string(), "index is required: 0 to 3");
        assert_eq!(place("index", 3, 3).unwrap(), 3);
        assert_eq!(place("index", 4, 3).unwrap_err().to_string(), "index must be 0 to 3, not 4");
        assert_eq!(place("index", -1, 3).unwrap_err().to_string(), "index must be 0 to 3, not -1");
        assert_eq!(pn_model::acting_as("person", || place("index", 9, 3)).unwrap(), 3);
    }
}
