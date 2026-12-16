//! Damaged and hostile project files, opened by the hundred thousand: never a panic, never an empty reason, what opens is sound (by a
//! checker of its own), and opening what was saved changes nothing.
//! POUNCE_LOAD_FILES = files (default 240 000 in release, 2 000 in debug), POUNCE_LOAD_SEED = other ones; a failure names POUNCE_LOAD_ONE.
mod common;
#[path = "common/sound.rs"]
mod sound;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::serialize::*;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Rng {
        let mut r = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        (0..4).for_each(|_| _ = r.next());
        r
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: usize) -> usize { (self.next() >> 33) as usize % n.max(1) }
    fn range(&mut self, a: i64, b: i64) -> i64 { a + (self.next() >> 33) as i64 % (b - a).max(1) }
    fn chance(&mut self, percent: usize) -> bool { self.below(100) < percent }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T { &v[self.below(v.len())] }
}

/// A sound project with some of everything, made by edits; those that are refused are left out.
fn project(r: &mut Rng) -> Project {
    let rate = *r.pick(&[R24, FrameRate::new(25, 1), FrameRate::new(30000, 1001), FrameRate::new(60, 1), FrameRate::new(24000, 1001)]);
    let mut g = Rig::new(rate);
    let s = g.s;
    g.p.uuid = format!("{:016x}", r.next());
    let mut v = vec![];
    let mut at = 0;
    for _ in 0..r.range(1, 6) {
        let n = r.range(5, 60);
        at += if r.chance(50) { 0 } else { r.range(1, 20) };
        let from = r.range(0, 300);
        v.push(g.put(at, from, from + n));
        at += n;
    }
    if r.chance(40) { g.put_v(r.range(0, 60), 500, 560, "V2"); }
    let p = &mut g.p;
    let clip = |r: &mut Rng| v[r.below(v.len())];
    let f = |n| rate.from_frame(n);
    for _ in 0..r.range(0, 8) {
        let (c, sound) = clip(r);
        match r.below(18) {
            0 => drop(set_transition(p, s, c, r.chance(50), Some(Transition { dur: f(r.range(1, 20)), ..Default::default() }))),
            1 => drop(set_speed(p, s, c, *r.pick(&[0.5, 2.0, 1.0 / 3.0, 1.5]), true, true, false, true)),
            2 => {
                let kind = *r.pick(&[ClipKind::Title, ClipKind::Generator, ClipKind::Adjustment]);
                let generator = if kind == ClipKind::Generator { "grid" } else { "lower_third" };
                drop(place(p, s, &SourceSpec { kind, generator: generator.into(), ..Default::default() }, PlaceMode::Append, Time::ZERO, None, None, None))
            }
            3 => drop(add_marker(p, s, Marker { t: f(r.range(0, 90)), dur: f(r.range(0, 5)), name: "m".into(), ..Default::default() })),
            4 => drop(add_subtitle(p, s, None, f(r.range(0, 40)), f(r.range(41, 90)), "字幕 text")),
            5 => drop(make_compound(p, s, &[c, sound], "nested")),
            6 => {
                let m = p.media.keys().copied().next().unwrap();
                if let Ok(q) = make_multicam(p, &[m, m], &[Time::ZERO, Time(7)], "cam", rate) {
                    let spec = SourceSpec { kind: ClipKind::Multicam, sequence: q, ..Default::default() };
                    drop(place(p, s, &spec, PlaceMode::Append, Time::ZERO, None, None, None))
                }
            }
            7 | 8 => {
                let w = p.new_id();
                let n = add_node(p, s, c, *r.pick(&[NodeType::Corrector, NodeType::Parallel, NodeType::Layer]), 0, true, false).ok();
                drop(mutate_grade(p, s, c, |x| {
                    let k = x.nodes.iter().position(|y| Some(y.id) == n).unwrap_or(0);
                    let y = &mut x.nodes[k];
                    y.params.set(schemas::node(), "gain", [1.1, 1.0, 0.9, 1.0], None)?;
                    y.params.add_key(schemas::node(), "exposure", Keyframe::new(f(3), 0.1).with(Interp::Bezier))?;
                    y.params.add_key(schemas::node(), "exposure", Keyframe::new(f(9), -0.3))?;
                    y.curves.y = vec![[0.0, 0.1], [0.3, 0.35], [1.0, 1.0]];
                    y.windows.push(Window { id: w, kind: WindowType::Polygon, points: vec![[0.1, 0.1], [0.9, 0.1], [0.5, 0.9]], outline: Some(Outline { last: 10, size: 512, ..Default::default() }), ..Default::default() });
                    Ok(())
                }))
            }
            9 => {
                let (a, b, m) = (p.new_id(), p.new_id(), p.new_id());
                if let Ok(x) = p.clip_mut(s, c) {
                    x.fx.push(Effect::new(a, "glow"));
                    x.fx.push(Effect::new(b, "blur"));
                    x.markers.push(Marker { id: m, t: f(2), ..Default::default() });
                    (x.fade_in, x.fade_out) = (x.dur * 1 / 4, x.dur * 1 / 4);
                    let _ = x.video.set(schemas::clip_video(), "position", [4.0, 5.0, 0.0, 0.0], None);
                    let _ = x.video.add_key(schemas::clip_video(), "opacity", Keyframe::new(f(1), 10.0));
                    let _ = x.video.add_key(schemas::clip_video(), "opacity", Keyframe::new(f(4), 90.0));
                }
            }
            10 => {
                let (a, b, g, still, job) = (p.new_id(), p.new_id(), p.new_id(), p.new_id(), p.new_id());
                p.bins.push(Bin { id: a, name: "bin".into(), ..Default::default() });
                p.bins.push(Bin { id: b, parent: a, name: "inside".into(), ..Default::default() });
                if let Some(m) = p.media.keys().copied().next().and_then(|m| p.media_mut(m).ok()) { (m.bin, m.mark_in, m.mark_out) = (b, Some(f(3)), Some(f(30))) }
                let grade = Arc::new(default_grade(p));
                p.groups.push(GradeGroup { id: g, name: "g".into(), pre: Some(grade.clone()), ..Default::default() });
                if let Ok(x) = p.clip_mut(s, c) { x.group = g }
                p.stills.push(Still { id: still, name: "still".into(), grade, ..Default::default() });
                p.queue.push(RenderJob { id: job, name: "job".into(), sequence: s, mark_in: Some(f(3)), ..Default::default() });
            }
            11 => if let Ok(x) = p.clip_mut(s, c) { x.remap = vec![RemapPoint { t: f(0), src: f(0), interp: Interp::Linear, ..Default::default() }, RemapPoint { t: f(50), src: f(80), interp: Interp::Linear, ..Default::default() }] },
            12 => if let Ok(x) = p.clip_mut(s, c) { x.stabilization = Some(Box::new(Stabilize::default())) },
            13 => {
                // a composition of an effect, and one that is a clip; one loads what is there, one publishes
                let inner = p.sequences.keys().copied().find(|k| *k != s).unwrap_or(0);
                let m = p.media.keys().copied().next().unwrap_or(0);
                let ids: Vec<Id> = (0..7).map(|_| p.new_id()).collect();
                let nodes = vec![
                    CompNode { sequence: inner, ..CompNode::new(ids[0], "timeline") },
                    CompNode { media: m, ..CompNode::new(ids[1], "media") },
                    CompNode { inputs: vec![ids[0], ids[1]], ..CompNode::new(ids[2], "merge") },
                    CompNode { inputs: vec![ids[2]], ..CompNode::new(ids[3], "fx.gaussian_blur") },
                    CompNode { inputs: vec![ids[3]], inner: Some(Arc::new(Comp { nodes: vec![CompNode::new(ids[4], "input")], output: ids[4], ..Default::default() })), ..CompNode::new(ids[5], "group") },
                ];
                let published = vec![Published { id: "soft".into(), name: "Soft".into(), node: ids[3], param: "radius".into(), ..Default::default() }];
                let k = p.add_comp(Comp { name: "graph".into(), nodes, output: ids[5], published, ..Default::default() });
                if let Ok(x) = p.clip_mut(s, c) { x.fx.push(Effect { comp: k, ..Effect::new(ids[6], "comp") }) }
                drop(place(p, s, &SourceSpec { kind: ClipKind::Comp, comp: k, src_out: Some(f(20)), ..Default::default() }, PlaceMode::Append, Time::ZERO, None, None, None));
            }
            14 => if let Ok(x) = p.clip_mut(s, c) {
                let _ = x.video.set_link(schemas::clip_video(), "opacity", &format!("@clip:{}.rotation + 1", clip(r).0));
                let _ = x.video.set_link(schemas::clip_video(), "rotation", "@clip.zoom");
            },
            15 => {
                let word = |a: i64, t: &str| Word { start: f(a), end: f(a + 5), text: t.into(), speaker: 1, ..Default::default() };
                if let Some(m) = p.media.keys().copied().next().and_then(|m| p.media_mut(m).ok()) {
                    m.transcripts = vec![Arc::new(Transcript { language: "en".into(), words: vec![word(0, "one"), word(6, "two")], speakers: vec![Speaker { id: 1, ..Default::default() }], ..Default::default() })];
                    m.limit = Some([f(0), f(900)]);
                }
                if let Ok(x) = p.clip_mut(s, c) { x.takes = vec![Take { media: x.media, dur: x.dur, src_in: x.src_in, ..Default::default() }; 2] }
            }
            16 => {
                let (bus, out, send, vca, fx) = (p.new_id(), p.new_id(), p.new_id(), p.new_id(), p.new_id());
                if let Ok(q) = p.seq_mut(s) {
                    q.comments.push(Comment { uid: "c1".into(), t: f(10), dur: f(2), text: "darker".into(), ..Default::default() });
                    q.buses.push(Arc::new(Bus { id: out, name: "all".into(), afx: vec![Effect::new(fx, "eq")], ..Default::default() }));
                    q.buses.push(Arc::new(Bus { id: bus, name: "voices".into(), feed: Feed { out, ..Default::default() }, ..Default::default() }));
                    q.vcas.push(Vca { id: vca, name: "g".into(), ..Default::default() });
                    Arc::make_mut(&mut q.audio[0]).feed = Feed { out: bus, sends: vec![SendTo { id: send, bus: out, ..Default::default() }], vca, ..Default::default() };
                }
            }
            _ => {
                let (a, b) = (p.new_id(), p.new_id());
                if let Ok(q) = p.seq_mut(s) {
                    q.master_fx.push(Effect::new(a, "limiter"));
                    (q.mark_in, q.mark_out) = (Some(f(10)), Some(f(60)));
                    Arc::make_mut(&mut q.audio[0]).afx.push(Effect::new(b, "reverb"));
                }
            }
        }
    }
    p.camera_rules.push(CameraRule { matches: "nlog".into(), ..Default::default() });
    g.p
}
const NUMBERS: &[f64] = &[0.0, -0.0, 1.0, -1.0, 0.5, 2.0, 1e-9, 1e-300, 1e9, -1e9, 1e18, 1e300, -1e300, 0.1, 100.0, 4294967296.0, 9007199254740993.0, 1e39, 3.5e38];
const TEXT: &[&str] = &["", " ", "a", "标题", "\u{0}", "line\nline", "../../x", "👩‍👩‍👧‍👦", "null", "NaN", "video", "compound", "media", "24", "777/1", "0/0", "30000/1001", "$0.video.0"];
fn wild(r: &mut Rng) -> Value {
    match r.below(11) {
        0 => Value::Null,
        1 => json!(r.chance(50)),
        2 => json!(*r.pick(NUMBERS)),
        3 => json!((r.next() as i64)),
        4 => json!(r.next()),
        5 => json!(*r.pick(TEXT)),
        6 => json!([]),
        7 => json!({}),
        8 => json!([1, "x", null]),
        9 => json!({"k": [[5, 1], [2, 1]]}),
        _ => json!("x".repeat(r.below(6000))),
    }
}
fn number(r: &mut Rng, x: i64) -> Value {
    match r.below(16) {
        0 => json!(0),
        1 => json!(-1),
        2 => json!(i64::MAX),
        3 => json!(i64::MIN),
        4 => json!(x.wrapping_add(1)),
        5 => json!(x.wrapping_neg()),
        6 => json!(x.wrapping_mul(1000)),
        7 => json!(u64::MAX),
        8 => json!(x.wrapping_add(r.range(-40_000_000, 40_000_000))),
        9 => json!(x.wrapping_add(29_400_000 * r.range(-90, 90))),
        10 => json!((1u64 << r.below(64)).wrapping_sub(r.below(2) as u64)),
        11 => json!(x as f64 + 0.5),
        12 => json!(*r.pick(NUMBERS)),
        13 => json!(3_600_000 * FLICKS - r.range(-3, 3) * 29_400_000),
        _ => json!(r.range(0, 60)),
    }
}
/// Changes one value somewhere.
fn mutate(r: &mut Rng, v: &mut Value, depth: usize) {
    let deeper = depth < 3 || depth < 14 && r.chance(90);
    match v {
        Value::Object(m) if deeper && !m.is_empty() => {
            // most of a file is inside of something
            let inner: Vec<&String> = m.iter().filter(|x| x.1.is_object() || x.1.is_array()).map(|x| x.0).collect();
            let k = if !inner.is_empty() && (depth == 0 || r.chance(60)) { inner[r.below(inner.len())].clone() } else { m.keys().nth(r.below(m.len())).cloned().unwrap() };
            match r.below(40) {
                0 => _ = m.remove(&k),
                1 => _ = m.insert("shimmer".into(), wild(r)),
                2 => {
                    // filed under another name
                    let x = m[&k].clone();
                    let to = match r.below(3) { 0 => r.below(60).to_string(), 1 => "name".into(), _ => format!("{k}0") };
                    m.insert(to, x);
                }
                _ => mutate(r, &mut m[&k], depth + 1),
            }
        }
        Value::Array(a) if deeper && !a.is_empty() => {
            let i = r.below(a.len());
            match r.below(16) {
                0 => { let x = a[i].clone(); a.push(x) }
                1 => _ = a.remove(i),
                2 => a.reverse(),
                3 => { let j = r.below(a.len()); a.swap(i, j) }
                4 => { let x = a[i].clone(); for _ in 0..r.below(40) { a.push(x.clone()) } }
                _ => mutate(r, &mut a[i], depth + 1),
            }
        }
        // a value of another kind is refused: most keep theirs
        Value::Number(n) if r.chance(95) => *v = number(r, n.as_i64().unwrap_or(0)),
        Value::String(_) if r.chance(90) => *v = if r.chance(10) { json!("x".repeat(r.below(6000))) } else { json!(*r.pick(TEXT)) },
        Value::Bool(b) if r.chance(90) => *v = json!(!*b),
        _ => *v = wild(r),
    }
}
/// Damage that knows the form: the same thing at every place of that name.
fn aimed(r: &mut Rng, v: &mut Value) {
    const NAMES: &[&str] = &["id", "start", "dur", "src_in", "link", "group", "media", "sequence", "angle", "rate", "width", "height", "t", "parent", "bin", "inputs", "key_in", "output", "speed", "remap", "k", "fade_in", "fade_out", "align", "kind", "next_id", "sample_rate", "mark_in", "mark_out", "key_origin", "points", "first", "last", "size", "order", "rating", "name", "comp", "take", "takes", "nodes", "published", "bus", "out", "vca", "words", "limit", "link", "lut_mix"];
    let name = *r.pick(NAMES);
    let few = r.chance(60);
    let same = number(r, 7);
    let mode = r.below(4);
    fn go(r: &mut Rng, v: &mut Value, name: &str, few: bool, mode: usize, same: &Value) {
        match v {
            Value::Object(o) => for (k, x) in o.iter_mut() {
                if k == name && !(few && r.chance(70)) {
                    *x = match (mode, &x) {
                        (0, _) => same.clone(),
                        (1, Value::Number(n)) => number(r, n.as_i64().unwrap_or(0)),
                        (2, Value::Number(_)) => json!(r.range(0, 60)),
                        (3, Value::Array(a)) => { let mut a = a.clone(); a.reverse(); json!(a) }
                        (_, Value::Number(n)) => number(r, n.as_i64().unwrap_or(0)),
                        (_, Value::String(_)) => json!(*r.pick(TEXT)),
                        (_, x) if few => (*x).clone(),
                        _ => wild(r),
                    }
                } else {
                    go(r, x, name, few, mode, same)
                }
            },
            Value::Array(a) => a.iter_mut().for_each(|x| go(r, x, name, few, mode, same)),
            _ => {}
        }
    }
    go(r, v, name, few, mode, &same)
}
fn bytes(r: &mut Rng, b: &[u8]) -> Vec<u8> {
    let mut v = b.to_vec();
    for _ in 0..r.range(1, 6) {
        let n = v.len().max(1);
        let i = r.below(n);
        match r.below(5) {
            0 if i < v.len() => v[i] = r.next() as u8,
            1 if i < v.len() => _ = v.remove(i),
            2 => v.insert(i.min(v.len()), r.next() as u8),
            // a digit more or less keeps the form
            3 => if let Some(k) = v[i.min(n - 1)..].iter().position(u8::is_ascii_digit) { let d = b'0' + r.below(10) as u8; if r.chance(50) { v[i + k] = d } else { v.insert(i + k, d) } },
            _ => {
                let j = (i + r.below(40)).min(v.len());
                let part = v[i.min(j)..j].to_vec();
                let k = r.below(v.len().max(1));
                v.splice(k..k, part);
            }
        }
    }
    v
}
fn file(r: &mut Rng) -> String {
    let text = project_bytes(&project(r), None).unwrap();
    let mut v: Value = serde_json::from_str(&text).unwrap();
    let bad = match r.below(10) {
        0 => bytes(r, text.as_bytes()),
        1 => text.as_bytes()[..r.below(text.len())].to_vec(),
        2 | 3 => {
            (0..r.range(1, 4)).for_each(|_| aimed(r, &mut v));
            serde_json::to_vec(&v).unwrap()
        }
        4 => {
            // a newer version
            v["minor"] = json!(99);
            (0..r.range(1, 5)).for_each(|_| mutate(r, &mut v, 0));
            serde_json::to_vec(&v).unwrap()
        }
        5 => {
            (0..r.range(4, 60)).for_each(|_| mutate(r, &mut v, 0));
            serde_json::to_vec(&v).unwrap()
        }
        _ => {
            (0..r.range(1, 4)).for_each(|_| mutate(r, &mut v, 0));
            serde_json::to_vec(&v).unwrap()
        }
    };
    String::from_utf8_lossy(&bad).into_owned()
}
fn clips(p: &Project) -> usize { p.sequences.values().flat_map(|s| s.tracks()).map(|t| t.clips.len()).sum() }
/// What is wrong with how a file opens, and whether it opened and was repaired.
fn check(text: &str, why: &Mutex<BTreeMap<String, usize>>) -> Result<(bool, bool), String> {
    let p = match std::panic::catch_unwind(|| project_from_str(text, None)) {
        Err(e) => return Err(format!("panic: {}", e.downcast_ref::<String>().cloned().or(e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default())),
        Ok(Err(e)) => {
            let e = format!("{e:#}");
            if e.trim().len() < 8 { return Err("refused without a reason".into()) }
            let class: String = if e.contains("damaged") { "a value of the wrong kind".into() } else { e.split(['\'', '"']).next().unwrap_or("").chars().filter(|c| !c.is_ascii_digit()).take(50).collect() };
            *why.lock().unwrap().entry(class).or_default() += 1;
            return Ok((false, false));
        }
        Ok(Ok(p)) => p,
    };
    if let Some(x) = sound::sound(&p).into_iter().next() { return Err(format!("unsound: {x}")) }
    if let Some(x) = pn_model::validate::validate(&p).into_iter().next() { return Err(format!("invalid: {x}")) }
    // no clip is dropped
    let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let n: usize = v["sequences"].as_object().into_iter().flatten().flat_map(|s| ["video", "audio", "subs"].map(|k| s.1[k].as_array().cloned().unwrap_or_default())).flatten().map(|t| t["clips"].as_array().map_or(0, Vec::len)).sum();
    if clips(&p) < n { return Err(format!("{} of {n} clips are left", clips(&p))) }
    let saved = project_bytes(&p, None).map_err(|e| format!("cannot be saved: {e:#}"))?;
    let q = project_from_str(&saved, None).map_err(|e| format!("what was saved does not open: {e:#}"))?;
    if project_bytes(&q, None).ok().as_ref() != Some(&saved) {
        let (a, b): (Value, Value) = (serde_json::from_str(&saved).unwrap(), serde_json::from_str(&project_bytes(&q, None).unwrap()).unwrap());
        if let Ok(to) = std::env::var("POUNCE_LOAD_WRITE") { std::fs::write(format!("{to}.1"), &saved).unwrap(); std::fs::write(format!("{to}.2"), project_bytes(&q, None).unwrap()).unwrap() }
        return Err(format!("saved again it is another file: {} {}", first(&a, &b, ""), first(&b, &a, "")));
    }
    // what a newer version knows and this one does not is said at every opening, what was repaired once
    if let Some(n) = q.foreign.notes.iter().find(|n| !again(n)) { return Err(format!("said again: {n}")) }
    // the same file is the same project
    let twin = project_from_str(text, None).map_err(|e| format!("does not open twice: {e:#}"))?;
    if project_bytes(&twin, None).ok().as_ref() != Some(&saved) { return Err("opened twice it is two projects".into()) }
    let bytes_before = serde_json::to_string_pretty(&v).unwrap_or_default();
    // nothing silent: without a note nothing but the form of the text may be another
    if p.foreign.notes.is_empty() && bytes_before != saved && !same(&v, &serde_json::from_str(&saved).unwrap()) { return Err(format!("changed without a word: {}", first(&v, &serde_json::from_str(&saved).unwrap(), ""))) }
    Ok((true, !p.foreign.notes.is_empty()))
}
fn again(n: &str) -> bool { ["newer", "not known", "does not know", "unknown", "deep", "stabilised by an earlier"].iter().any(|w| n.contains(w)) }
/// Equal but for what the form leaves open: fields with their defaults, the way numbers are written, parameters at their defaults.
fn same(a: &Value, b: &Value) -> bool { first(a, b, "").is_empty() }
/// The first place where the opened project is not what the file said.
fn first(a: &Value, b: &Value, at: &str) -> String {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in y {
                let Some(w) = x.get(k) else { continue };
                let d = first(w, v, &format!("{at}/{k}"));
                if !d.is_empty() { return d }
            }
            String::new()
        }
        (Value::Array(x), Value::Array(y)) => {
            // a word is written without the defaults at its end
            let worth = |v: &[Value]| v.len() - v.iter().rev().take_while(|e| **e == json!(false) || e.as_f64() == Some(0.0)).count();
            let (n, m) = if at.contains("/words/") { (worth(x), worth(y)) } else { (x.len(), y.len()) };
            if n != m { return format!("{at}: {} and {} elements", x.len(), y.len()) }
            x.iter().zip(y).enumerate().map(|(i, (v, w))| first(v, w, &format!("{at}/{i}"))).find(|d| !d.is_empty()).unwrap_or_default()
        }
        (Value::Number(x), Value::Number(y)) if at != "/minor" => {
            let (x, y) = (x.as_f64().unwrap_or(0.0), y.as_f64().unwrap_or(0.0));
            if x == y || (x as f32 == y as f32) || (x - y).abs() <= 1e-6 * x.abs().max(1.0) { String::new() } else { format!("{at}: {x} and {y}") }
        }
        // the version of the form is that of who saves; a rate has several spellings
        (Value::Number(_), Value::Number(_)) if at == "/minor" => String::new(),
        (Value::String(x), Value::String(y)) if x != y && !at.ends_with("rate") => format!("{at}: '{x}' and '{y}'"),
        (Value::Bool(x), Value::Bool(y)) if x != y => format!("{at}: {x} and {y}"),
        // other forms of the same value are read too (a number for a list of one, ...)
        _ => String::new(),
    }
}

#[test]
fn damaged_files_open_sound_or_are_refused() {
    let n: usize = std::env::var("POUNCE_LOAD_FILES").ok().and_then(|x| x.parse().ok()).unwrap_or(if cfg!(debug_assertions) { 2_000 } else { 240_000 });
    let seed: u64 = std::env::var("POUNCE_LOAD_SEED").ok().and_then(|x| x.parse().ok()).unwrap_or(1);
    if let Some(k) = std::env::var("POUNCE_LOAD_ONE").ok().and_then(|x| x.parse::<u64>().ok()) {
        let text = file(&mut Rng::new(seed << 32 | k));
        if let Ok(to) = std::env::var("POUNCE_LOAD_WRITE") { std::fs::write(to, &text).unwrap() }
        let r = project_from_str(&text, None);
        println!("{}", match &r { Ok(p) => p.foreign.notes.join("\n"), Err(e) => format!("refused: {e:#}") });
        panic!("{:?}", check(&text, &Default::default()));
    }
    let (next, opened, repaired) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
    let found: Mutex<BTreeMap<String, (usize, String)>> = Default::default();
    let why: Mutex<BTreeMap<String, usize>> = Default::default();
    let quiet = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| loop {
                let k = next.fetch_add(1, Ordering::Relaxed);
                if k >= n { break }
                match check(&file(&mut Rng::new(seed << 32 | k as u64)), &why) {
                    Ok((o, r)) => { opened.fetch_add(o as usize, Ordering::Relaxed); repaired.fetch_add(r as usize, Ordering::Relaxed); }
                    Err(e) => {
                        let class: String = e.chars().filter(|c| !c.is_ascii_digit()).take(60).collect();
                        let mut f = found.lock().unwrap();
                        let x = f.entry(class).or_insert((0, format!("POUNCE_LOAD_SEED={seed} POUNCE_LOAD_ONE={k}: {}", e.chars().take(400).collect::<String>())));
                        x.0 += 1;
                    }
                }
            });
        }
    });
    std::panic::set_hook(quiet);
    let found = found.into_inner().unwrap();
    println!("{n} files: {} opened, {} of them with notes, {} refused", opened.load(Ordering::Relaxed), repaired.load(Ordering::Relaxed), n - opened.load(Ordering::Relaxed) - found.values().map(|f| f.0).sum::<usize>());
    let mut why: Vec<(usize, String)> = why.into_inner().unwrap().into_iter().map(|w| (w.1, w.0)).collect();
    why.sort_unstable_by(|a, b| b.cmp(a));
    println!("refused: {}", why.iter().take(14).map(|w| format!("{} {}", w.0, w.1)).collect::<Vec<_>>().join("; "));
    assert!(found.is_empty(), "{}", found.values().map(|(n, e)| format!("{n} x {e}")).collect::<Vec<_>>().join("\n"));
}
/// Every project in the folders named in POUNCE_PROJECTS opens without a note about damage and is written as it was.
#[test]
fn projects_on_disk_open_without_a_note() {
    let Ok(dirs) = std::env::var("POUNCE_PROJECTS") else { return };
    let mut todo: Vec<std::path::PathBuf> = dirs.split(':').map(Into::into).collect();
    let (mut n, mut bad, mut refused) = (0, vec![], vec![]);
    while let Some(d) = todo.pop() {
        for f in std::fs::read_dir(&d).into_iter().flatten().flatten().map(|f| f.path()) {
            if f.is_dir() && !f.is_symlink() { todo.push(f); continue }
            if f.extension().is_none_or(|e| e != "pounce") { continue }
            n += 1;
            match load_project(&f) {
                Err(e) => refused.push(format!("{}: {e:#}", f.display())),
                Ok(p) => {
                    let notes: Vec<_> = p.foreign.notes.iter().filter(|n| !again(n)).collect();
                    if !notes.is_empty() { bad.push(format!("{}: {notes:?}", f.display())) }
                    let left = sound::sound(&p);
                    if !left.is_empty() { bad.push(format!("{}: {left:?}", f.display())) }
                }
            }
        }
    }
    println!("{n} projects, {} with notes, {} refused", bad.len(), refused.len());
    println!("{}\n{}", bad.join("\n"), refused.join("\n"));
    assert!(bad.is_empty());
}
