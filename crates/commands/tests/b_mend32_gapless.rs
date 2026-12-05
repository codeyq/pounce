//! edit-gapless: a clip of the storyline gets another speed, runs backwards, over a ramp, another take or another source: what lies over it (pictures, captions, markers, levels
//! that were ridden) stays with the picture that it belongs to, and its own sound in sync.
mod cutting;
use cutting::*;
use pn_base::*;
use pn_model::serialize::project_bytes;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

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
fn fr(t: Time) -> i64 {
    R.to_frame_round(t)
}
/// V1 and A1: six linked pairs, each of a part of the first medium that no other one shows, some at half or double speed; the sound of some begins 6 frames before its picture.
/// V2: pictures over them. S1: captions that are linked to nothing. Markers, two in three with a length.
fn film(r: &mut Rng) -> Kit {
    let k = kit();
    let mut p = (*k.app.project()).clone();
    let mut s = (**p.seq(k.s).unwrap()).clone();
    let (mut v, mut a, mut u, mut sub, mut at) = (vec![], vec![], vec![], vec![], 0);
    // (an hour of it: whatever speed a clip gets, it shows what no other one does)
    let long = footage(&mut p, "hour.mov", R, 90_000);
    let part = |p: &mut Project, m: Id, name: String, at: i64, n: i64, src: i64, speed: f64, link: Id| Arc::new(Clip { id: p.new_id(), link, media: m, name, start: f(at), dur: f(n), src_in: f(src), speed, ..Default::default() });
    for i in 0..6 {
        let (n, speed) = (r.at(15, 35) * 2, [1.0, 1.0, 2.0, 0.5][r.n(4)]);
        let early = if i > 0 { 6 * r.n(2) as i64 } else { 0 };
        let link = p.new_id();
        let src = 5000 + i * 10_000;
        v.push(part(&mut p, long, format!("c{i}"), at, n, src, speed, link));
        let mut x = part(&mut p, long, format!("c{i}"), at - early, n + early, src - (early as f64 * speed) as i64, speed, link);
        Arc::make_mut(&mut x).key_origin = f(-early);
        a.push(x);
        at += n
    }
    // (what begins early takes the end of the sound before it)
    for i in 1..a.len() {
        let t = a[i].start;
        Arc::make_mut(&mut a[i - 1]).dur = t - a[i - 1].start
    }
    let mut t = r.at(4, 20);
    while t < at - 12 {
        let n = r.at(4, 12);
        u.push(part(&mut p, k.m[1], format!("over {t}"), t, n, 100 + t % 300, 1.0, 0));
        let mut c = Clip { id: p.new_id(), kind: ClipKind::Title, name: format!("said {t}"), start: f(t), dur: f(n), ..Default::default() };
        c.gen_params.set_text("text", &format!("said {t}"));
        sub.push(Arc::new(c));
        t += n + r.at(8, 30)
    }
    let track = |p: &mut Project, kind, clips| Arc::new(Track { id: p.new_id(), kind, clips, ..Default::default() });
    s.video = vec![Arc::new(Track { clips: v, ..(*s.video[0]).clone() }), track(&mut p, TrackKind::Video, u)];
    s.audio = vec![Arc::new(Track { clips: a, ..(*s.audio[0]).clone() })];
    s.subs = vec![track(&mut p, TrackKind::Subtitle, sub)];
    s.markers = (0..6).map(|i| Marker { id: p.new_id(), t: f(r.at(0, at - 12)), dur: f(4 * (i % 3)), ..Default::default() }).collect();
    s.markers.sort_by_key(|m| (m.t, m.id));
    p.sequences.insert(k.s, Arc::new(s));
    let e = pn_model::validate::validate(&p);
    assert!(e.is_empty(), "{e:?}");
    k.app.engine.doc.reset(p);
    k.call("timeline", json!({"op": "settings", "values": {"mode": "gapless"}}));
    k
}
fn edit_of(r: &mut Rng, s: &Sequence) -> (&'static str, Value, Id) {
    let v = &s.video[0].clips;
    let x = v[r.n(v.len())].clone();
    let i = c(x.id);
    let speed = [0.25, 0.5, 0.8, 1.0, 1.5, 2.0, 3.0][r.n(7)];
    let keep = r.n(4) == 0;
    // (a ramp leaves sound that has an edit of its own, in tracks too)
    let alike = s.audio.iter().flat_map(|t| &t.clips).any(|a| a.link == x.link && (a.start, a.dur, a.key_origin) == (x.start, x.dur, x.key_origin));
    let e = match r.n(12) {
        0..=3 => ("speed", json!({"op": "set", "clips": [i], "speed": speed, "ripple": r.n(3) > 0, "keep_duration": keep})),
        4 | 5 => ("speed", json!({"op": "set", "clips": [i], "percent": -100.0 * speed, "keep_duration": keep})),
        6 if alike => ("speed", json!({"op": "ramp", "clip": i, "preset": (["slow_in", "slow_out", "speed_up", "montage", "hero"][r.n(5)])})),
        6 | 7 => ("speed", json!({"op": "reset", "clips": [i]})),
        8 => ("trim", json!({"op": "ripple", "clip": i, "edge": (["head", "tail"][r.n(2)]), "delta": format!("{}f", r.at(1, 8))})),
        // cut, and one half made faster, in one step
        9 => {
            let at = format!("{}f", fr(x.start) + r.at(2, (fr(x.dur) - 2).max(3)));
            ("batch", json!({"ops": [{"tool": "edit", "args": {"op": "split", "at": at, "tracks": ["V1", "A1"]}}, {"tool": "speed", "args": {"op": "set", "clips": [i], "speed": speed}}]}))
        }
        10 => ("edit", json!({"op": "ripple_delete", "clips": [i]})),
        _ => ("edit", json!({"op": "move", "clips": [i], "dt": format!("{}f", r.at(-120, 120)), "mode": "insert"})),
    };
    (e.0, e.1, x.id)
}
fn back(c: &Clip) -> bool {
    c.source_time(c.start) > c.source_time(c.end() - Time(1))
}
/// The picture of V1 at a time, where it is shown once: its medium, the time of it in the middle of the frame, and which way it runs.
fn picture(s: &Sequence, t: Time) -> Option<(Id, Time, bool)> {
    let c = s.video[0].clips.iter().find(|c| c.contains(t)).filter(|c| !c.freeze && c.remap.len() < 2)?;
    let x = (c.media, c.source_time(t + R.frame_dur() / 2), back(c));
    shown(s, x).map(|_| x)
}
/// How fast V1 runs at a time.
fn speed(s: &Sequence, t: Time) -> f64 {
    s.video[0].clips.iter().find(|c| c.contains(t)).map_or(1.0, |c| c.speed_at(t + R.frame_dur() / 2).abs().max(0.05))
}
/// Where V1 shows it, when it does so in one place, and whether it runs the same way there.
fn shown(s: &Sequence, x: (Id, Time, bool)) -> Option<(Time, bool)> {
    let at = |c: &ClipRef| {
        c.moments(x.1).into_iter().map(|t| (t - R.frame_dur() / 2, back(c) == x.2)).collect::<Vec<_>>()
    };
    let all: Vec<_> = s.video[0].clips.iter().filter(|c| c.media == x.0 && !c.freeze).flat_map(at).collect();
    (all.len() == 1).then(|| all[0])
}
#[test]
fn everything_stays_with_its_picture() {
    let seeds: u64 = std::env::var("GAPLESS_SEEDS").ok().and_then(|x| x.parse().ok()).unwrap_or(60);
    let one: Option<u64> = std::env::var("GAPLESS_SEED").ok().and_then(|x| x.parse().ok());
    let (mut wrong, mut done, mut looked): (BTreeMap<String, (usize, String)>, _, _) = (Default::default(), 0, [0; 4]);
    for seed in one.map_or(1..=seeds, |s| s..=s) {
        let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let k = film(&mut r);
        for step in 0..6 {
            let before = k.seq();
            let (tool, v, _) = edit_of(&mut r, &before);
            let state = k.app.project();
            let bytes = project_bytes(&state, None).unwrap();
            if k.app.call(&pn_commands::Ctx::none(), tool, v.clone()).is_err() {
                assert!(*k.app.project() == *state, "a refusal changed the project");
                continue;
            }
            // (what changes nothing is no step)
            if *k.app.project() == *state {
                continue;
            }
            done += 1;
            let now = k.seq();
            if one.is_some() {
                println!("{v}");
                for s in [&before, &now] {
                    s.tracks().for_each(|t| println!("   {:?}", t.clips.iter().map(|c| (c.name.clone(), fr(c.start), fr(c.dur), c.speed, c.reverse, fr(c.src_in))).collect::<Vec<_>>()));
                    println!("   {:?}", s.markers.iter().map(|m| (fr(m.t), fr(m.dur))).collect::<Vec<_>>())
                }
            }
            let kind = format!("{tool} {}", v["op"].as_str().unwrap_or("speed of a half"));
            let mut say = |what: &str, more: String| wrong.entry(format!("{what}: {kind}")).or_insert((0, format!("seed {seed} step {step} {v}: {more}"))).0 += 1;
            let e = pn_model::validate::validate(&k.app.project());
            if !e.is_empty() || !pn_model::edit::gapless::gaps(&now).is_empty() {
                say("not valid, or gaps", format!("{e:?}"))
            }
            // (what was half a frame behind the head is as much further as it runs slower)
            let near = |old: Time, a: Time, b: Time| {
                let ramp = now.video[0].clips.iter().any(|c| c.contains(b) && c.remap.len() > 1) as i64;
                (a - b).abs() <= R.frame_dur() * 3 / 2 + R.frame_dur() * 2 * ramp + (R.frame_dur() / 2).mul_f64(speed(&before, old) / speed(&now, b).min(speed(&before, old)))
            };
            for old in &before.video[1].clips {
                let Some(new) = now.clip(old.id) else {
                    say("a connected clip is gone", old.name.clone());
                    continue;
                };
                // (one that reaches over its clip hangs on that, not on what lies under its head)
                if before.video[0].clips.iter().find(|c| c.contains(old.start)).is_none_or(|u| u.id != old.connected.to) {
                    continue;
                }
                if let Some((at, same)) = picture(&before, old.start).and_then(|x| shown(&now, x)) {
                    looked[0] += 1;
                    let there = if same { near(old.start, new.start, at) } else { at >= new.start - R.frame_dur() && at <= new.end() + R.frame_dur() };
                    if !there {
                        say("beside its picture", format!("{} was at {}, is at {}; its picture is at {}", old.name, fr(old.start), fr(new.start), fr(at)))
                    }
                    let on = now.video[0].clips.iter().find(|c| c.contains(at)).map(|c| c.id);
                    if same && on != Some(new.connected.to) && !now.video[0].clips.iter().any(|c| near(old.start, c.start, at) || near(old.start, c.end(), at)) {
                        say("connected to another clip", old.name.clone())
                    }
                }
            }
            for old in before.subs[0].clips.iter() {
                let Some(new) = now.clip(old.id) else {
                    say("a caption is gone", old.name.clone());
                    continue;
                };
                let mid = old.start + f(fr(old.dur) / 2);
                if let Some((at, _)) = picture(&before, mid).and_then(|x| shown(&now, x)) {
                    looked[1] += 1;
                    // (the next one may have cut it)
                    if at < new.start - R.frame_dur() * 2 || at > new.start + new.dur.max(old.dur) + R.frame_dur() * 2 {
                        say("a caption beside its picture", format!("{} was at {}, is at {} to {}; what its middle lay over is at {}", old.name, fr(old.start), fr(new.start), fr(new.end()), fr(at)))
                    }
                }
            }
            for old in &before.markers {
                let new = now.markers.iter().find(|m| m.id == old.id).expect("a marker is gone");
                if let Some((at, same)) = picture(&before, old.t).and_then(|x| shown(&now, x)) {
                    looked[2] += 1;
                    // (of one that has no length: somewhere in the frame of the recording that it marks)
                    let there = if same { near(old.t, new.t, at) } else { at >= new.t - R.frame_dur() * 2 && at <= new.t + new.dur + R.frame_dur().mul_f64(1.0 / speed(&now, at)) + R.frame_dur() * 2 };
                    if !there {
                        say("a marker beside its picture", format!("it was at {}, is at {}; its picture is at {}", fr(old.t), fr(new.t), fr(at)))
                    }
                }
            }
            // picture and sound of the storyline show and play the same moment
            for v in now.video[0].clips.iter().filter(|c| c.link != 0) {
                for a in now.audio.iter().flat_map(|t| &t.clips).filter(|a| a.link == v.link) {
                    let apart = |v: &Clip, a: &Clip| {
                        let (x, y) = (v.start.max(a.start), v.end().min(a.end()));
                        let t = x + (y - x) / 2;
                        (y - x >= f(2)).then(|| (t, (v.source_time(t) - a.source_time(t)).abs() > R.frame_dur().mul_f64(v.speed_at(t).abs().max(1.0))))
                    };
                    let was = before.clip(v.id).zip(before.clip(a.id)).and_then(|(v, a)| apart(v, a));
                    looked[3] += 1;
                    if let Some((t, true)) = apart(v, a).filter(|_| was.is_none_or(|w| !w.1) && v.remap.len() == a.remap.len()) {
                        say("out of sync", format!("{} at {}: picture {} sound {}", v.name, fr(t), fr(v.source_time(t)), fr(a.source_time(t))))
                    }
                }
            }
            for t in now.tracks() {
                for w in t.clips.windows(2).filter(|w| w[0].end() > w[1].start) {
                    say("covered", format!("{} on {}", w[1].name, now.track_label(t.id)))
                }
            }
            let after = k.app.project();
            k.undo();
            if project_bytes(&k.app.project(), None).unwrap() != bytes {
                say("undo", String::new())
            }
            k.app.engine.doc.redo();
            assert!(*k.app.project() == *after, "redo");
        }
    }
    println!("{done} edits were made; looked at {looked:?} pictures, captions, markers, sounds");
    for (k, (n, e)) in &wrong {
        println!("{n} x {k}\n   {e}")
    }
    assert!(wrong.is_empty(), "{} kinds of wrong", wrong.len());
    assert!(done > 150 && looked.iter().all(|n| *n > 100), "{done} {looked:?}");
}
/// Three pairs of 50 frames, gapless, and something over the second one.
fn three(over: &[(i64, i64)]) -> (Kit, Vec<Id>, Vec<Id>) {
    let k = kit();
    let v = k.seq().video[0].clips.iter().map(|c| c.id).collect();
    k.call("edit", json!({"op": "close_all_gaps", "track": "V1"}));
    k.call("timeline", json!({"op": "settings", "values": {"mode": "gapless"}}));
    let put = |(at, n): &(i64, i64)| pn_commands::id_of(&k.call("place", json!({"source": {"media": format!("media:{}", k.m[1]), "in": 0, "duration": format!("{n}f"), "audio": false}, "mode": "on_top", "at": format!("{at}f")}))["video"][0]).unwrap();
    let x = over.iter().map(put).collect();
    (k, v, x)
}
fn at(k: &Kit, id: Id) -> i64 {
    fr(k.seq().clip(id).unwrap().start)
}
/// Backwards: what lay over the first ten frames lies over the same ten, which are the last ones now.
#[test]
fn turned_round() {
    let (k, v, x) = three(&[(50, 10), (70, 10)]);
    k.call("speed", json!({"op": "set", "clips": [c(v[1])], "percent": -100}));
    assert_eq!((at(&k, x[0]), at(&k, x[1])), (90, 70));
    k.call("speed", json!({"op": "set", "clips": [c(v[1])], "percent": 100}));
    assert_eq!((at(&k, x[0]), at(&k, x[1])), (50, 70));
}
/// The length stays and more of the recording is used: the picture is at another time, and what lay over it is there.
#[test]
fn another_speed_in_the_same_place() {
    let (k, v, x) = three(&[(90, 5), (110, 5)]);
    k.call("marker", json!({"op": "add", "at": "90f", "name": "there"}));
    k.call("speed", json!({"op": "set", "clips": [c(v[1])], "speed": 2.0, "keep_duration": true}));
    assert_eq!((at(&k, x[0]), at(&k, x[1]), fr(k.seq().markers[0].t)), (70, 110, 70));
    // half as fast it shows half of it: that picture is not there any more, and nothing moves
    let (k, v, x) = three(&[(90, 5)]);
    k.call("speed", json!({"op": "set", "clips": [c(v[1])], "speed": 0.5, "keep_duration": true}));
    assert_eq!(at(&k, x[0]), 90);
    assert_eq!(k.seq().clip(x[0]).unwrap().connected.to, v[1]);
}
/// On the storyline a slower clip pushes what follows, also when nobody said that it ripples.
#[test]
fn slower_without_a_ripple() {
    let (k, v, x) = three(&[(110, 5)]);
    k.call("speed", json!({"op": "set", "clips": [c(v[1])], "speed": 0.5, "ripple": false}));
    assert_eq!((at(&k, v[2]), at(&k, x[0])), (150, 160));
}
/// A caption lasts as long as what is said there, its words are where they are said; what is said beside the clip stays as long as it was.
#[test]
fn captions_last_as_long_as_what_they_say() {
    let (k, v, _) = three(&[]);
    for (t, from, n) in [("late in b", 80, 16), ("in c", 104, 12)] {
        k.call("subtitle", json!({"op": "add", "text": t, "at": format!("{from}f"), "duration": format!("{n}f")}));
    }
    let mut p = (*k.app.project()).clone();
    let s = Arc::make_mut(p.sequences.get_mut(&k.s).unwrap());
    let word = |t: &str, a: i64, n: i64| pn_model::transcript::CaptionWord { text: t.into(), t: f(a), dur: f(n) };
    Arc::make_mut(&mut Arc::make_mut(&mut s.subs[0]).clips[0]).words = vec![word("late", 0, 6), word("in", 6, 4), word("b", 10, 6)];
    k.app.engine.doc.reset(p);
    k.call("speed", json!({"op": "set", "clips": [c(v[1])], "speed": 2.0}));
    let s = k.seq();
    let of: Vec<(i64, i64)> = s.subs[0].clips.iter().map(|c| (fr(c.start), fr(c.dur))).collect();
    assert_eq!((s.subs.len(), &of[..]), (1, &[(65, 8), (79, 12)][..]));
    let w: Vec<(i64, i64)> = s.subs[0].clips[0].words.iter().map(|w| (fr(w.t), fr(w.t + w.dur))).collect();
    assert_eq!(w, [(0, 3), (3, 5), (5, 8)]);
}
/// Another take of another length, another source: what lay over the head lies over it still, and is connected to it.
#[test]
fn another_take_and_another_source() {
    let (k, v, x) = three(&[(60, 5), (120, 5)]);
    k.call("take", json!({"op": "add", "clip": c(v[1]), "media": [format!("media:{}", k.m[1])], "in": "2", "out": "5"}));
    k.call("take", json!({"op": "select", "clip": c(v[1]), "take": 1, "length": "ripple"}));
    let s = k.seq();
    assert_eq!((fr(s.clip(v[1]).unwrap().dur), at(&k, x[0]), at(&k, x[1])), (75, 60, 145));
    assert_eq!(s.clip(x[0]).unwrap().connected.to, v[1]);
    k.undo();
    k.call("place", json!({"source": {"media": format!("media:{}", k.m[1]), "in": 4, "out": 8}, "mode": "replace", "at": "60f", "track": "V1"}));
    let s = k.seq();
    let under = s.video[0].clips.iter().find(|c| c.contains(f(60))).unwrap();
    assert_eq!((at(&k, x[0]), at(&k, x[1]), s.clip(x[0]).unwrap().connected.to), (60, fr(s.clip(v[2]).unwrap().start) + 20, under.id));
}
/// A locked track stays when the mode is switched, is named, and is connected once it is unlocked.
#[test]
fn locked_when_the_mode_is_switched() {
    let (k, v, x) = three(&[(60, 5)]);
    k.call("timeline", json!({"op": "settings", "values": {"mode": "tracks"}}));
    let mut p = (*k.app.project()).clone();
    let s = Arc::make_mut(p.sequences.get_mut(&k.s).unwrap());
    Arc::make_mut(&mut Arc::make_mut(&mut s.video[1]).clips[0]).connected = Default::default();
    k.app.engine.doc.reset(p);
    k.call("track", json!({"op": "set", "track": "V2", "values": {"locked": true}}));
    let o = k.call("timeline", json!({"op": "settings", "values": {"mode": "gapless"}}));
    assert!(o["warnings"].to_string().contains("V2"), "{o}");
    k.call("track", json!({"op": "set", "track": "V2", "values": {"locked": false}}));
    k.call("edit", json!({"op": "ripple_delete", "clips": [c(v[0])]}));
    assert_eq!((at(&k, x[0]), k.seq().clip(x[0]).unwrap().connected.to), (10, v[1]));
}
