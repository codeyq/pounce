//! The semantic diff written plainly, over all clips of both states: what `diff` must say, byte for byte (tests only).
use crate::words;
use pn_base::Id;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;
const MAX: usize = 24;

pub fn project(a: &Project, b: &Project) -> Value {
    let mut o = serde_json::Map::new();
    let ids = |x: &Project, y: &Project| -> Vec<String> {
        y.media.iter().filter(|(k, _)| !x.media.contains_key(k)).map(|(k, m)| format!("media:{k} {}", m.name)).take(MAX).collect()
    };
    let (add, del) = (ids(a, b), ids(b, a));
    if !add.is_empty() {
        o.insert("media_added".into(), json!(add));
    }
    if !del.is_empty() {
        o.insert("media_removed".into(), json!(del));
    }
    let ch: Vec<String> = b
        .media
        .iter()
        .filter(|(k, m)| a.media.get(k).is_some_and(|x| !Arc::ptr_eq(x, m) && **x != ***m))
        .map(|(k, m)| format!("media:{k} {}", words::short(words::media(&a.media[k], m))))
        .take(MAX)
        .collect();
    if !ch.is_empty() {
        o.insert("media_changed".into(), json!(ch));
    }
    for (id, s) in &b.sequences {
        match a.sequences.get(id) {
            None => {
                o.insert(format!("timeline:{id}"), json!({"created": s.name, "frames": s.frame_count()}));
            }
            Some(x) if !Arc::ptr_eq(x, s) => {
                let d = sequence(x, s);
                if !d.as_object().is_none_or(|m| m.is_empty()) {
                    o.insert(format!("timeline:{id}"), d);
                }
            }
            _ => {}
        }
    }
    for (id, s) in &a.sequences {
        if !b.sequences.contains_key(id) {
            o.insert(format!("timeline:{id}"), json!({"deleted": s.name}));
        }
    }
    if a.color != b.color {
        o.insert("color".into(), json!(b.color));
    }
    if a.camera_rules != b.camera_rules {
        o.insert("camera_rules".into(), json!(b.camera_rules.len()));
    }
    let w = words::project(a, b);
    if !w.is_empty() {
        o.insert("project".into(), json!(w.into_iter().take(MAX).collect::<Vec<_>>()));
    }
    if a.active_sequence != b.active_sequence {
        o.insert("active_timeline".into(), json!(format!("timeline:{}", b.active_sequence)));
    }
    Value::Object(o)
}
fn clips(s: &Sequence) -> BTreeMap<Id, (Id, ClipRef)> {
    s.tracks().flat_map(|t| t.clips.iter().map(move |c| (c.id, (t.id, c.clone())))).collect()
}
pub fn sequence(a: &Sequence, b: &Sequence) -> Value {
    let (ca, cb) = (clips(a), clips(b));
    let mut o = serde_json::Map::new();
    let f = |t| b.rate.to_frame_round(t);
    let range = |c: &Clip| crate::args::span(b, c);
    // what was there counts in the frames it had then
    let was = |c: &Clip| crate::args::span(a, c);
    let list = |v: Vec<String>| -> Value {
        let n = v.len();
        let mut v: Vec<String> = v.into_iter().take(MAX).collect();
        if n > MAX {
            v.push(format!("… {} more", n - MAX))
        }
        json!(v)
    };
    let added: Vec<String> = cb
        .iter()
        .filter(|(k, _)| !ca.contains_key(k))
        .map(|(k, (t, c))| format!("clip:{k} {} {} {}", b.track_label(*t), range(c), c.name))
        .collect();
    let removed: Vec<String> =
        ca.iter().filter(|(k, _)| !cb.contains_key(k)).map(|(k, (t, c))| format!("clip:{k} {} {}", a.track_label(*t), was(c))).collect();
    let mut changed = vec![];
    let mut shifted: BTreeMap<(String, i64), usize> = BTreeMap::new();
    for (k, (t, c)) in &cb {
        let Some((t0, c0)) = ca.get(k) else { continue };
        if Arc::ptr_eq(c, c0) && t == t0 {
            continue;
        }
        let mut w = vec![];
        if t != t0 {
            w.push(format!("{}→{}", a.track_label(*t0), b.track_label(*t)))
        }
        if c.dur == c0.dur && c.start != c0.start && c.src_in == c0.src_in && t == t0 {
            let mut x = (**c).clone();
            x.start = c0.start;
            if x == **c0 && pn_model::edit::between_frames(a, c0.start) == pn_model::edit::between_frames(b, c.start) {
                *shifted.entry((b.track_label(*t), f(c.start) - f(c0.start))).or_default() += 1;
                continue;
            }
        }
        if c.start != c0.start || c.dur != c0.dur {
            w.push(format!("{}→{}", was(c0), range(c)))
        }
        // only what is listed is put into words
        if changed.len() < MAX {
            w.extend(words::clip(c0, c, b.rate))
        } else if !Clip::eq(c, c0) {
            w.push(String::new())
        }
        if !w.is_empty() {
            changed.push(format!("clip:{k} {}", words::short(w)))
        }
    }
    if !added.is_empty() {
        o.insert("added".into(), list(added));
    }
    if !removed.is_empty() {
        o.insert("removed".into(), list(removed));
    }
    if !changed.is_empty() {
        o.insert("changed".into(), list(changed));
    }
    if !shifted.is_empty() {
        o.insert("shifted".into(), json!(shifted.iter().map(|((t, d), n)| format!("{t}: {n} clip(s) by {d:+}f")).collect::<Vec<_>>()));
    }
    let m = words::marker_words(a, b);
    if !m.is_empty() {
        o.insert("markers".into(), list(m));
    }
    let tl = |s: &Sequence| (s.video.len(), s.audio.len(), s.subs.len());
    if tl(a) != tl(b) {
        let t = tl(b);
        o.insert("tracks".into(), json!(format!("V{} A{} S{}", t.0, t.1, t.2)));
    }
    if a.frame_count() != b.frame_count() {
        o.insert("frames".into(), json!(format!("{}→{}", a.frame_count(), b.frame_count())));
    }
    let mut tracks = vec![];
    for t in b.tracks() {
        let Some(x) = a.track(t.id).filter(|x| !Arc::ptr_eq(x, t)) else { continue };
        let w = words::track_in(a, b, x, t);
        if !w.is_empty() {
            tracks.push(format!("{} {}", b.track_label(t.id), words::short(w)))
        }
    }
    // the same tracks in another order
    let order = |s: &Sequence| s.tracks().map(|t| t.id).collect::<Vec<_>>();
    if tl(a) == tl(b) && order(a) != order(b) {
        tracks.push("order of the tracks".into())
    }
    if !tracks.is_empty() {
        o.insert("track_changes".into(), list(tracks));
    }
    let w = words::timeline(a, b);
    if !w.is_empty() {
        o.insert("timeline".into(), list(w));
    }
    if a.name != b.name {
        o.insert("name".into(), json!(b.name));
    }
    Value::Object(o)
}
