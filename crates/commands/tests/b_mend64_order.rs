//! b-mend64, `edit-gapless`: any steps of two hands: the order of the storyline. What both left alone keeps its order; what one put in stands between the same clips, whatever the other
//! does beside it or takes back. (Judge 34's generator, film and edits; seeds from B64_FIRST (40001) on, B64_SEEDS (60) of them.)
#![allow(dead_code)]
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::merge3::Side;
use pn_model::serialize::project_bytes;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

fn count(name: &str, or: u64) -> u64 {
    std::env::var(name).ok().and_then(|s| s.parse().ok()).unwrap_or(or)
}
struct Rng(u64);
impl Rng {
    fn n(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n.max(1)
    }
    fn at(&mut self, a: i64, b: i64) -> i64 {
        a + self.n((b - a).max(1) as usize) as i64
    }
}
const PAL: FrameRate = FrameRate::new(25, 1);
fn c(id: Id) -> String {
    format!("clip:{id}")
}
struct Kit {
    app: Arc<App>,
    s: Id,
    r: FrameRate,
    m: Vec<Id>,
}
fn medium(p: &mut Project, name: &str, rate: FrameRate, secs: f64) -> Id {
    let d = rate.snap_down(Time::from_secs(secs));
    let v = VideoStream { codec: "h264".into(), rate, duration: d, width: 1920, height: 1080, frames: rate.to_frame_round(d), par: 1.0, ..Default::default() };
    let a = AudioStream { codec: "aac".into(), sample_rate: 48000, channels: 2, duration: d, ..Default::default() };
    let info = MediaInfo { duration: d, video: vec![v], audio: vec![a], ..Default::default() };
    p.add_media(MediaItem { name: name.into(), path: format!("/m/{name}"), info, offline: true, ..Default::default() })
}
impl Kit {
    /// `n` shots of the film (V1, A1), every one of another part of the first medium; over every second one a picture (V2) and a title (V3), captions, markers, sounds (A2).
    fn film(r: &mut Rng, rate: FrameRate, n: i64, gapless: bool) -> Kit {
        let mut p = Project::default();
        let m = vec![medium(&mut p, "film.mov", rate, n as f64 * 8.0 + 60.0), medium(&mut p, "over.mov", PAL, 600.0), medium(&mut p, "new.mov", rate, 600.0)];
        let f = |x: i64| rate.from_frame(x);
        let (mut v, mut a, mut v2, mut v3, mut a2, mut subs, mut marks, mut at) = (vec![], vec![], vec![], vec![], vec![], vec![], vec![], 0i64);
        for i in 0..n {
            let len = 2 * r.at(20, 50);
            let link = p.new_id();
            let x = Clip { id: p.new_id(), link, media: m[0], name: format!("c{i}"), start: f(at), dur: f(len), src_in: f(30 + i * 150), ..Default::default() };
            let y = Clip { id: p.new_id(), ..x.clone() };
            v.push(Arc::new(x));
            a.push(Arc::new(y));
            let mut t = Clip { id: p.new_id(), kind: ClipKind::Title, name: format!("said {i}"), start: f(at + 4), dur: f(12), ..Default::default() };
            t.gen_params.set_text("text", &format!("said {i}"));
            subs.push(Arc::new(t));
            if i % 2 == 0 {
                v2.push(Arc::new(Clip { id: p.new_id(), media: m[1], name: format!("over {i}"), start: f(at + r.at(0, len - 1)), dur: f(r.at(4, 20)), src_in: f(100 + i), ..Default::default() }));
                let mut t = Clip { id: p.new_id(), kind: ClipKind::Title, name: format!("title {i}"), start: f(at + r.at(0, len - 1)), dur: f(r.at(4, 20)), ..Default::default() };
                t.gen_params.set_text("text", &format!("title {i}"));
                v3.push(Arc::new(t));
                a2.push(Arc::new(Clip { id: p.new_id(), media: m[1], name: format!("sound {i}"), start: f(at + r.at(0, len - 1)), dur: f(r.at(4, 20)), src_in: f(100 + i), ..Default::default() }));
            } else {
                marks.push(Marker { id: p.new_id(), t: f(at + 7), name: format!("mark {i}"), ..Default::default() })
            }
            at += len
        }
        let mut track = |kind, clips| Arc::new(Track { id: p.new_id(), kind, clips, ..Default::default() });
        let video = vec![track(TrackKind::Video, v), track(TrackKind::Video, v2), track(TrackKind::Video, v3)];
        let audio = vec![track(TrackKind::Audio, a), track(TrackKind::Audio, a2)];
        let subs = vec![track(TrackKind::Subtitle, subs)];
        let s = p.add_sequence(Sequence { name: "EP".into(), rate, width: 1920, height: 1080, video, audio, subs, markers: marks, ..Default::default() });
        p.active_sequence = s;
        assert_eq!(validate::validate(&p), Vec::<String>::new());
        let app = App::new(Engine::new());
        app.engine.doc.reset(p);
        let k = Kit { app, s, r: rate, m };
        if gapless {
            k.mode("gapless");
            let p = (*k.app.project()).clone();
            k.app.engine.doc.reset(p)
        }
        k
    }
    fn run(&self, tool: &str, v: Value) -> Result<Value> {
        self.app.call(&Ctx::none(), tool, v).map(|o| o.json)
    }
    #[track_caller]
    fn call(&self, tool: &str, v: Value) -> Value {
        self.run(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}"))
    }
    fn seq(&self) -> SequenceRef {
        self.app.project().seq(self.s).cloned().unwrap()
    }
    fn mode(&self, m: &str) -> Value {
        self.call("timeline", json!({"op": "settings", "values": {"mode": m}}))
    }
    fn bytes(&self) -> String {
        project_bytes(&self.app.project(), None).unwrap()
    }
}
/// Which moment of the film (in frames of its medium) is under a time.
fn under(s: &Sequence, film: Id, t: Time) -> Option<i64> {
    let x = s.video[0].clips.iter().find(|c| c.contains(t))?;
    (x.kind == ClipKind::Media && x.media == film && !x.freeze).then(|| s.rate.to_frame(x.source_time(t)))
}
/// Where a moment of the film is seen.
fn seen(s: &Sequence, film: Id, moment: i64) -> Vec<i64> {
    let end = s.rate.to_frame_round(s.video[0].clips.last().map_or(Time::ZERO, |c| c.end()));
    (0..end).filter(|i| under(s, film, s.rate.from_frame(*i)).is_some_and(|m| m == moment)).collect()
}
fn no_gap(s: &Sequence) -> Option<String> {
    let mut at = Time::ZERO;
    for x in &s.video[0].clips {
        if x.start != at {
            return Some(format!("'{}' begins at {} and not at {}", x.name, s.rate.to_frame_round(x.start), s.rate.to_frame_round(at)));
        }
        at = x.end()
    }
    let ids: std::collections::HashSet<Id> = s.video[0].clips.iter().map(|c| c.id).collect();
    let links: std::collections::HashSet<Id> = s.video[0].clips.iter().map(|c| c.link).filter(|l| *l != 0).collect();
    let loose = s.video.iter().skip(1).chain(&s.audio).flat_map(|t| &t.clips).find(|x| !ids.contains(&x.connected.to) && !links.contains(&x.link) && !ids.is_empty());
    loose.filter(|_| std::env::var("J32_LOOSE").is_ok()).map(|x| format!("'{}' is connected to {}", x.name, x.connected.to))
}
/// An edit, what it names (and what is linked to it), and whether what it does to the picture can be followed by the moment of the recording.
fn edit_of(r: &mut Rng, k: &Kit, s: &Sequence) -> (&'static str, Value, Vec<Id>) {
    let v = &s.video[0].clips;
    let i = r.n(v.len());
    let x = v[i].clone();
    let fr = |t: Time| k.r.to_frame_round(t);
    let end = fr(v.last().unwrap().end());
    let others: Vec<Id> = s.video.iter().skip(1).chain(s.audio.iter().skip(1)).flat_map(|t| &t.clips).map(|c| c.id).collect();
    let o = others.get(r.n(others.len())).copied().unwrap_or(x.id);
    let new = json!({"media": format!("media:{}", k.m[2]), "in": r.at(0, 100), "duration": format!("{}f", r.at(10, 40))});
    let d = [-7, -3, -1, 1, 4, 9][r.n(6)];
    let at = format!("{}f", r.at(0, end));
    let edge = ["head", "tail"][r.n(2)];
    match r.n(44) {
        0 => ("duration", json!({"op": "set", "clips": [c(x.id)], "by": format!("{d}f")}), vec![x.id]),
        1 => ("duration", json!({"op": "set", "clips": [c(x.id)], "by": format!("{}f", 2 * d), "keep": "source"}), vec![x.id]),
        2 => ("duration", json!({"op": "set", "clips": [c(x.id), c(v[(i + 1) % v.len()].id)], "length": "30f"}), vec![x.id, v[(i + 1) % v.len()].id]),
        3 => ("nudge", json!({"op": "clips", "clips": [c(x.id)], "by": format!("{d}f")}), vec![x.id]),
        4 => ("nudge", json!({"op": "clips", "clips": [c(o)], "by": format!("{d}f")}), vec![o]),
        5 => ("trim", json!({"op": "extend", "clip": c(x.id), "edge": edge, "to": at, "mode": (["roll", "ripple", "resize"][r.n(3)])}), vec![x.id]),
        6 => ("trim", json!({"op": "set_source", "clip": c(x.id), "in": format!("{}f", fr(x.src_in) + r.at(0, 10)), "out": format!("{}f", fr(x.src_in) + r.at(20, 60))}), vec![x.id]),
        7 => ("trim", json!({"op": "dynamic", "clip": c(x.id), "edge": edge, "delta": format!("{d}f"), "mode": (["roll", "ripple"][r.n(2)])}), vec![x.id]),
        8 => ("speed", json!({"op": "ramp", "clip": c(x.id), "preset": (["slow_in", "speed_up", "montage", "hero"][r.n(4)])}), vec![x.id]),
        9 => ("speed", json!({"op": "fit", "clips": [c(x.id)], "to": format!("{}f", fr(x.end()) + d)}), vec![x.id]),
        10 => ("speed", json!({"op": "freeze", "clip": c(x.id), "at": format!("{}f", fr(x.start) + 3)}), vec![x.id]),
        11 => ("replace", json!({"op": "clip", "clip": c(x.id), "source": {"media": format!("media:{}", k.m[2]), "in": 5.0}}), vec![x.id]),
        12 => ("compound", json!({"op": "create", "clips": [c(x.id), c(v[(i + 1).min(v.len() - 1)].id)], "name": "Two"}), vec![x.id, v[(i + 1).min(v.len() - 1)].id]),
        13 => ("place", json!({"source": new, "mode": "nearest_insert", "at": at, "track": "V1"}), vec![]),
        14 => ("place", json!({"source": {"media": format!("media:{}", k.m[2]), "in": 1.0, "out": 2.0}, "mode": "fit_to_fill", "at": at, "fill": "20f", "track": "V1"}), vec![]),
        15 => ("place", json!({"source": new, "mode": "replace", "at": at, "track": "V1"}), vec![]),
        16 => ("place", json!({"source": {"kind": "title", "duration": "20f"}, "mode": "insert", "at": at, "track": "V1"}), vec![]),
        17 => ("edit", json!({"op": "cut", "from": at, "to": format!("{}f", r.at(end / 2, end)), "tracks": ["V1", "A1"]}), vec![]),
        18 => ("edit", json!({"op": "join", "clips": [c(x.id)]}), vec![x.id]),
        19 => ("edit", json!({"op": "delete", "from": at, "to": format!("{}f", r.at(end / 2, end))}), vec![]),
        20 => ("track", json!({"op": "move", "track": "V2", "index": 2}), vec![]),
        21 => ("timeline", json!({"op": "cleanup", "arrange": (["lowest", "compact", "by_type"][r.n(3)])}), others.clone()),
        22 => ("title", json!({"op": "add", "text": "new", "at": at, "dur": "15f"}), vec![]),
        23 => ("subtitle", json!({"op": "add", "text": "new", "at": at, "dur": "5f"}), vec![]),
        24 => ("edit", json!({"op": "unlink", "clips": [c(x.id)]}), vec![]),
        25 => ("trim", json!({"op": "ripple", "edits": [{"clip": c(x.id), "edge": "tail"}, {"clip": c(v[(i + 2) % v.len()].id), "edge": "tail"}], "delta": format!("{d}f")}), vec![x.id, v[(i + 2) % v.len()].id]),
        26 => ("edit", json!({"op": "nudge", "clips": [c(x.id), c(o)], "dt": format!("{d}f")}), vec![x.id, o]),
        27 => ("edit", json!({"op": "move", "clips": [c(o)], "to": at, "dtrack": -1, "mode": "insert"}), vec![o]),
        28 => ("edit", json!({"op": "move", "clips": [c(x.id)], "dt": "0f", "dtrack": 1}), vec![x.id]),
        29 => ("edit", json!({"op": "insert_gap", "at": at, "dur": "10f"}), vec![]),
        30 => ("gap", json!({"op": "set", "gaps": [format!("V2@{}f", r.at(0, end))], "length": "3f"}), others.clone()),
        31 => ("gap", json!({"op": "close", "gaps": [format!("V2@{}f", r.at(0, end))]}), others.clone()),
        32 => ("trim", json!({"op": "ripple", "clip": c(x.id), "edge": edge, "delta": format!("{d}f"), "keep_sync": true}), vec![x.id]),
        33 => ("edit", json!({"op": "ripple_delete", "clips": [c(x.id)], "linked": false}), vec![x.id]),
        34 => ("track", json!({"op": "remove", "track": "V2"}), others.clone()),
        35 => ("track", json!({"op": "duplicate", "track": "V1"}), vec![]),
        36 => ("media_set", json!({"op": "remove", "ids": [format!("media:{}", k.m[2])], "force": true}), vec![]),
        37 => ("take", json!({"op": "add", "clip": c(x.id), "media": format!("media:{}", k.m[2]), "in": 3.0, "select": true}), vec![x.id]),
        38 => ("replace", json!({"op": "clip", "clip": c(x.id), "source": {"media": format!("media:{}", k.m[2]), "in": 5.0, "out": 6.0}, "align": "fit"}), vec![x.id]),
        39 => ("speed", json!({"op": "reset", "clips": [c(x.id)]}), vec![x.id]),
        40 => ("speed", json!({"op": "curve", "clip": c(x.id), "keys": [{"t": 0, "percent": 100}, {"t": 0.4, "percent": 250}]}), vec![x.id]),
        41 => match v.iter().find(|c| c.kind == ClipKind::Compound) {
            Some(n) => ("compound", json!({"op": "decompose", "clip": c(n.id)}), vec![n.id]),
            None => ("compound", json!({"op": "create", "clips": [c(x.id), c(o)], "name": "Over"}), vec![x.id, o]),
        },
        42 => ("batch", json!({"ops": [{"tool": "edit", "args": {"op": "copy", "clips": [c(x.id), c(v[(i + 1) % v.len()].id)]}}, {"tool": "edit", "args": {"op": "paste", "at": at, "mode": (["insert", "overwrite"][r.n(2)])}}]}), vec![]),
        _ => ("edit", json!({"op": "lift", "from": at, "to": format!("{}f", end), "tracks": ["V2"]}), others.clone()),
    }
}

impl Kit {
    fn copy(&self) -> Kit {
        let app = App::new(Engine::new());
        app.engine.doc.reset((*self.app.project()).clone());
        Kit { app, s: self.s, r: self.r, m: self.m.clone() }
    }
}

type Order = Vec<Id>;
fn order(s: &Sequence) -> Order {
    s.video[0].clips.iter().map(|c| c.id).collect()
}
/// Pairs of clips that stand the other way round in `b` than in `a`.
fn turned(a: &Order, b: &Order) -> BTreeSet<(Id, Id)> {
    let at = |l: &Order| l.iter().enumerate().map(|(i, x)| (*x, i)).collect::<BTreeMap<Id, usize>>();
    let (a, b) = (at(a), at(b));
    let both: Vec<Id> = a.keys().filter(|x| b.contains_key(x)).copied().collect();
    both.iter().flat_map(|x| both.iter().map(move |y| (*x, *y))).filter(|(x, y)| a[x] < a[y] && b[x] > b[y]).collect()
}
/// A step of a person is taken back from under one of an agent's: of the clips that are there before and after it, those stand the other way round that the person's step had turned.
#[test]
fn a_step_that_is_taken_back_leaves_the_others_in_their_order() {
    let first = count("B64_FIRST", 40_001);
    let (mut bad, mut done) = (vec![], 0);
    for seed in first..first + count("B64_SEEDS", 60) {
        let mut r = Rng(seed * 86_028_121 + 17);
        let rate = [PAL, FrameRate::new(24000, 1001), FrameRate::new(30000, 1001)][r.n(3)];
        let k = Kit::film(&mut r, rate, 6, true);
        let mut states = vec![order(&k.seq())];
        let mut did = vec![];
        for actor in ["person", "agent:t"] {
            let s = k.seq();
            if s.video[0].clips.is_empty() {
                break;
            }
            let (tool, args, _) = edit_of(&mut r, &k, &s);
            let b = k.bytes();
            if k.app.call(&Ctx { actor, ..Ctx::none() }, tool, args.clone()).is_ok() && k.bytes() != b {
                did.push(format!("{tool} {args}"));
                states.push(order(&k.seq()))
            }
        }
        if did.len() < 2 || k.run("history", json!({"op": "undo", "actor": "person"})).is_err() {
            continue;
        }
        done += 1;
        states.push(order(&k.seq()));
        let undone = turned(&states[0], &states[1]);
        let wrong: Vec<(Id, Id)> = turned(&states[2], &states[3]).into_iter().filter(|(x, y)| !undone.contains(&(*y, *x))).collect();
        if !wrong.is_empty() {
            bad.push(format!("seed {seed}: {did:?}: {states:?}: {wrong:?}"))
        }
    }
    println!("{done} taken back");
    assert!(done > 10 && bad.is_empty(), "{} of {done}: {bad:#?}", bad.len());
}
/// Two files come together: of two clips that a side has, one of which it put in, the order is what it is there, where the other one did not move the second.
#[test]
fn what_one_put_in_stands_between_the_same() {
    let first = count("B64_FIRST", 40_001);
    let (mut bad, mut done) = (vec![], 0);
    for seed in first..first + count("B64_SEEDS", 60) {
        let mut r = Rng(seed * 104_729 + 11);
        let rate = [PAL, FrameRate::new(24000, 1001), FrameRate::new(30000, 1001)][r.n(3)];
        let k = Kit::film(&mut r, rate, 6, true);
        let base = (*k.app.project()).clone();
        let was = order(&k.seq());
        let mut sides = vec![];
        for _ in 0..2 {
            let w = k.copy();
            let mut what = vec![];
            for _ in 0..1 + r.n(2) {
                let s = w.seq();
                if s.video[0].clips.is_empty() {
                    break;
                }
                let (tool, args, _) = edit_of(&mut r, &w, &s);
                let b = w.bytes();
                if w.run(tool, args.clone()).is_ok() && w.bytes() != b {
                    what.push(format!("{tool} {args}"))
                }
            }
            sides.push((w, what));
        }
        if sides.iter().any(|s| s.1.is_empty() || no_gap(&s.0.seq()).is_some()) {
            continue;
        }
        done += 1;
        let side = [Side::Ours, Side::Theirs][r.n(2)];
        let j = ways::join(&base, &sides[0].0.app.project(), &sides[1].0.app.project(), &|_| Some(side)).unwrap_or_else(|e| panic!("seed {seed}: {e:#}"));
        let now = order(j.p.seq(k.s).unwrap());
        // (what the second made has other numbers here)
        let number = |n: usize, id: Id| if n == 1 { j.numbers.get(&id).copied().unwrap_or(id) } else { id };
        for n in [0, 1] {
            let (own, other) = (order(&sides[n].0.seq()).into_iter().map(|x| number(n, x)).collect::<Vec<_>>(), order(&sides[1 - n].0.seq()).into_iter().map(|x| number(1 - n, x)).collect::<Vec<_>>());
            // (one that they took out and put in again has another number there)
            let moved: BTreeSet<Id> = turned(&was, &other).into_iter().flat_map(|(x, y)| [x, y]).chain(was.iter().filter(|x| !other.contains(x)).copied()).collect();
            let wrong: Vec<(Id, Id)> = turned(&own, &now).into_iter().filter(|(x, y)| !(moved.contains(x) || moved.contains(y))).collect();
            if !wrong.is_empty() {
                bad.push(format!("seed {seed} ({side:?}), side {n}: {:?} / {:?}: was {was:?}, own {own:?}, other {other:?}, now {now:?}: {wrong:?}", sides[0].1, sides[1].1))
            }
        }
    }
    println!("{done} pairs");
    assert!(done > 10 && bad.is_empty(), "{} of {done}: {bad:#?}", bad.len());
}
