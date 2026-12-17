//! The guard of twins (`pn_model::twin`, : what a file says twice for older versions is said once in memory, and what an older version
//! changed of it wins for what it changed. The input is `rich` (a project that uses every part of the model).
mod common;
#[path = "common/every_field.rs"]
mod every_field;
use pn_model::serialize::{project_bytes, project_from_str, project_value};
use pn_model::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

fn pointer(p: &[String]) -> String {
    p.iter().map(|k| format!("/{}", k.replace('~', "~0").replace('/', "~1"))).collect()
}
/// Every value that is no object and no list, by the way there.
fn leaves(v: &Value, at: &mut Vec<String>, out: &mut Vec<Vec<String>>) {
    match v {
        Value::Object(o) => o.iter().for_each(|(k, x)| {
            at.push(k.clone());
            leaves(x, at, out);
            at.pop();
        }),
        Value::Array(a) => a.iter().enumerate().for_each(|(i, x)| {
            at.push(i.to_string());
            leaves(x, at, out);
            at.pop();
        }),
        _ => out.push(at.clone()),
    }
}
/// What kind of object a key of the file is of, as far as twins go: by the object that it stands in.
fn kind(way: &[String]) -> &'static str {
    let up = |n: usize| way.len().checked_sub(n + 1).and_then(|i| way.get(i)).map_or("", String::as_str);
    match (up(1), up(2)) {
        ("grade" | "pre" | "post", _) | (_, "versions" | "grades") => "grade",
        ("original" | "photo", _) | (_, "clips" | "made") => "clip",
        (_, "windows") => "window",
        (_, "media") => "media",
        (_, "sequences") => "timeline",
        _ => "?",
    }
}
/// Keys that `file` has and `memory` has not at the same place.
fn only(file: &Value, memory: Option<&Value>, at: &mut Vec<String>, out: &mut Vec<Vec<String>>) {
    match file {
        Value::Object(o) => {
            for (k, x) in o {
                at.push(k.clone());
                match memory.and_then(|m| m.get(k)) {
                    None => out.push(at.clone()),
                    m => only(x, m, at, out),
                }
                at.pop();
            }
        }
        Value::Array(a) => {
            for (i, x) in a.iter().enumerate() {
                at.push(i.to_string());
                only(x, memory.and_then(|m| m.get(i)), at, out);
                at.pop();
            }
        }
        _ => {}
    }
}
/// `rich` with everything that has a twin: lights of versions, of shared versions and of a recording, strokes with their pressure, a fisheye with a right eye.
fn twinned() -> Project {
    let (mut p, _) = every_field::rich();
    let m = *p.media.iter().find(|m| !m.1.grades.is_empty()).expect("a recording with shared versions").0;
    let m = p.media_mut(m).unwrap();
    m.pipeline.hdr = Some(1.25);
    (m.decode.around, m.decode.fisheye_fov, m.decode.raw.curve_out) = (around::Around::Fisheye, 190, true);
    let g = m.grades[0].as_ref().clone();
    m.grades.push(Arc::new(Grade { name: "Night".into(), pipeline: ColorPipeline { hdr: Some(0.75), ..g.pipeline.clone() }, ..g }));
    // (somebody is covered in a clip that shares a version of its recording)
    let (media, name) = p.media.iter().find_map(|(id, m)| Some((*id, m.grades.first()?.name.clone()))).unwrap();
    let (seq, clip) = p.sequences.values().find_map(|s| Some((s.id, s.video.iter().flat_map(|t| &t.clips).find(|c| c.kind == ClipKind::Media && c.grade.is_some())?.id))).expect("a clip with a grade");
    let c = p.clip_mut(seq, clip).unwrap();
    (c.media, c.shared) = (media, name);
    let g = Arc::make_mut(c.grade.as_mut().unwrap());
    g.nodes.push(Node { id: 987_654, kind: NodeType::Fx, fx: "mosaic".into(), label: format!("{}person:1", edit::COVER), hides: "person:1".into(), inputs: vec![g.output], ..Default::default() });
    g.output = 987_654;
    p
}

/// What is a twin is in the file and not in memory; and nothing else is in the file alone. (A twin that is written always, or one that the list does not name,
/// is red here. What the list names is in `twinned`: a twin of which no film here has one would not be seen.)
#[test]
fn a_file_has_twins_and_memory_has_none() {
    let p = twinned();
    let (memory, file) = (serde_json::to_value(&p).unwrap(), project_value(&p).unwrap());
    let mut ways = vec![];
    only(&file, Some(&memory), &mut vec![], &mut ways);
    let seen: BTreeSet<(&str, &str)> = ways.iter().map(|w| (kind(w), w.last().unwrap().as_str())).collect();
    let named: BTreeSet<(&str, &str)> = twin::TWINS.into_iter().collect();
    let show = |of: &BTreeSet<(&str, &str)>| of.iter().map(|x| format!("{x:?}: {:?}", ways.iter().filter(|w| (kind(w), w.last().unwrap().as_str()) == *x).take(3).map(|w| pointer(w)).collect::<Vec<_>>())).collect::<Vec<_>>();
    assert_eq!(seen, named, "in the file alone {:?}", show(&seen));
    // and read again, the film is the same, and memory has none
    let q = project_from_str(&project_bytes(&p, None).unwrap(), None).unwrap();
    assert_eq!(serde_json::to_value(&q).unwrap(), memory);
}

/// In memory everything is said once: whatever is changed in the values of a film (as a join, a step that is taken back or a patch changes them) is read as it
/// says, and nothing else is another than it was. A second place that says the same wins over the change, or changes with it: red.
#[test]
fn in_memory_everything_is_said_once() {
    let p = twinned();
    let memory = serde_json::to_value(&p).unwrap();
    let read = |v: &Value| serde_json::from_value::<Project>(v.clone()).ok().and_then(|p| serde_json::to_value(p).ok());
    assert_eq!(read(&memory).as_ref(), Some(&memory), "read as it is written");
    let mut all = vec![];
    leaves(&memory, &mut vec![], &mut all);
    let (mut tried, mut bad) = (0, BTreeMap::<String, String>::new());
    for w in &all {
        let at = pointer(w);
        let name: String = w.iter().filter(|k| k.parse::<u64>().is_err()).cloned().collect::<Vec<_>>().join(".");
        let mut v = memory.clone();
        let x = v.pointer_mut(&at).unwrap();
        *x = match &*x {
            Value::Bool(b) => json!(!*b),
            // (a number that is written the same as a short and as a long one)
            Value::Number(n) if n.is_f64() => json!(((n.as_f64().unwrap() * 0.5 + 0.25) * 64.0).round() / 64.0),
            Value::Number(n) => json!(n.as_i64().unwrap_or(0) + 1),
            Value::String(s) => json!(format!("{s}x")),
            _ => continue,
        };
        // (what this version does not read as a value of that kind is none of its values)
        let Some(back) = read(&v) else { continue };
        tried += 1;
        let mut apart = vec![];
        differ(&v, &back, &mut vec![], &mut apart);
        // (what is as by default is not written)
        apart.retain(|x| !(x.starts_with(&format!("{at} ")) && x.ends_with("→ null")));
        if !apart.is_empty() {
            bad.entry(name).or_insert_with(|| format!("{at} set to {}: {}", v.pointer(&at).unwrap(), apart.join("; ")));
        }
    }
    println!("{} values, {tried} changed and read", all.len());
    assert!(tried > 1000, "{tried}");
    let other: Vec<_> = bad.iter().filter(|(k, _)| !ONE_WORD.iter().any(|w| k.as_str() == w.0)).map(|x| x.1).collect();
    assert!(other.is_empty(), "{} places are read as something else than they say:\n{}", other.len(), other.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("\n"));
}
/// What is read as another value than it says, because that is no value that it can have, and not because another place says the same.
const ONE_WORD: [(&str, &str); 4] = [
    ("media.measured.levels", "numbers packed into letters, of which one more is none"),
    ("media.transcripts.words", "whether a word is struck out, which is left out where it is not"),
    ("sequences.video.clips.grade.nodes.params.exposure.k", "how a keyframe goes on: a word that is none is linear"),
    ("origins", "who gave the ids: a list that cannot be read is none"),
];
fn differ(a: &Value, b: &Value, at: &mut Vec<String>, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                at.push(k.clone());
                match (x.get(k), y.get(k)) {
                    (Some(p), Some(q)) => differ(p, q, at, out),
                    (p, q) => out.push(format!("{} {} → {}", pointer(at), p.unwrap_or(&Value::Null), q.unwrap_or(&Value::Null))),
                }
                at.pop();
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                at.push(i.to_string());
                differ(p, q, at, out);
                at.pop();
            }
        }
        _ if a == b => {}
        _ => out.push(format!("{} {a} → {b}", pointer(at))),
    }
}
