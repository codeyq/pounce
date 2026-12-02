//! edit-compare: what is different between two timelines, or between one and a backup of it, taken over, makes the one the other; a part of it leaves the
//! rest as it was. What is alike is judged here by the files that the two would be, not by the comparison itself.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
        (self.0 >> 33) as usize % n.max(1)
    }
    fn range(&mut self, a: i64, b: i64) -> i64 {
        a + self.below((b - a) as usize) as i64
    }
    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}
fn f(n: i64) -> Time {
    R24.from_frame(n)
}
/// A timeline as a file says it, with the numbers that things have counted in the order in which they come, without name, bin and comments.
/// (the others stay in their order)
fn without(m: &mut serde_json::Map<String, Value>, k: &str) {
    *m = std::mem::take(m).into_iter().filter(|x| x.0 != k).collect();
}
fn form(s: &Sequence) -> Value {
    // which partners were disabled together, counted among them
    let mut s = s.clone();
    let mut off: HashMap<Id, Vec<Id>> = HashMap::new();
    for t in s.video.iter_mut().chain(&mut s.audio).chain(&mut s.subs) {
        for c in &mut Arc::make_mut(t).clips {
            let c = Arc::make_mut(c);
            let v = off.entry(c.link).or_default();
            if c.off_with != 0 && !v.contains(&c.off_with) {
                v.push(c.off_with)
            }
            c.off_with = if c.link == 0 || c.off_with == 0 || c.enabled { 0 } else { v.iter().position(|x| *x == c.off_with).unwrap() as Id + 1 };
        }
    }
    let mut v = serde_json::to_value(&s).unwrap();
    for k in ["name", "bin", "comments", "sound_angle"] {
        without(v.as_object_mut().unwrap(), k);
    }
    let mut numbers: HashMap<u64, u64> = HashMap::new();
    fn count(v: &mut Value, n: &mut HashMap<u64, u64>) {
        let Some(x) = v.as_u64().filter(|x| *x != 0) else { return };
        let k = n.len() as u64 + 1;
        *v = Value::from(*n.entry(x).or_insert(k));
    }
    // (text that names something: expressions, whom a track listens to)
    fn named(t: &str, n: &mut HashMap<u64, u64>) -> String {
        let (mut out, mut rest) = (String::new(), t);
        while let Some((i, w)) = ["clip:", "track:", "fx:", "node:"].iter().filter_map(|w| rest.find(w).map(|i| (i, w.len()))).min() {
            out += &rest[..i + w];
            rest = &rest[i + w..];
            let d: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            rest = &rest[d.len()..];
            let mut v = Value::from(d.parse::<u64>().unwrap_or(0));
            count(&mut v, n);
            out += &v.to_string();
        }
        out + rest
    }
    fn walk(v: &mut Value, n: &mut HashMap<u64, u64>) {
        match v {
            Value::Array(l) => l.iter_mut().for_each(|x| walk(x, n)),
            Value::Object(m) => {
                if m.get("name").and_then(Value::as_str).is_some_and(|x| m.contains_key("clips") && x.chars().skip(1).all(|c| c.is_ascii_digit())) {
                    without(m, "name");
                }
                for (k, x) in m.iter_mut() {
                    match k.as_str() {
                        "id" | "link" | "out" | "bus" | "vca" | "key_in" | "output" if x.is_u64() => count(x, n),
                        "inputs" => x.as_array_mut().into_iter().flatten().for_each(|x| count(x, n)),
                        _ => walk(x, n),
                    }
                }
            }
            Value::String(t) if t.contains(':') => *t = named(t, n),
            _ => {}
        }
    }
    walk(&mut v, &mut numbers);
    v
}
fn start(r: &mut Rng) -> (Project, Id, Id) {
    let mut p = Project::default();
    let m = footage(&mut p, R24, 3000, 1);
    let s = new_sequence(&mut p, "A", R24, 1920, 1080, 2, 2).unwrap();
    for _ in 0..4 + r.below(8) {
        edit(&mut p, s, m, r);
    }
    (p, s, m)
}
/// One random edit of any kind.
fn edit(p: &mut Project, s: Id, m: Id, r: &mut Rng) {
    let q = p.seq(s).unwrap().clone();
    let all: Vec<Id> = q.tracks().flat_map(|t| &t.clips).map(|c| c.id).collect();
    let c = if all.is_empty() { 0 } else { all[r.below(all.len())] };
    let tracks: Vec<Id> = q.tracks().map(|t| t.id).collect();
    let t = tracks[r.below(tracks.len())];
    let some = |r: &mut Rng| f(r.range(0, 500));
    let _: Result<()> = match if all.len() < 4 { 0 } else { r.below(30) } {
        0..=4 => {
            let a = r.range(0, 2000);
            let src = SourceSpec { media: m, src_in: Some(f(a)), src_out: Some(f(a + r.range(10, 120))), ..Default::default() };
            let mode = [PlaceMode::Overwrite, PlaceMode::Insert, PlaceMode::PlaceOnTop, PlaceMode::Append][r.below(4)];
            place(p, s, &src, mode, some(r), None, None, None).map(drop)
        }
        5 => remove_clips(p, s, &[c], r.chance(50), true),
        6 | 7 => move_clips(p, s, &[c], f(r.range(-60, 60)), r.range(-1, 2) as i32, PlaceMode::Overwrite, r.chance(20), r.chance(70)).map(drop),
        8 | 9 => trim(p, s, c, r.chance(50), f(r.range(-20, 20)), r.chance(50), true).map(drop),
        10 => slip(p, s, c, f(r.range(-20, 20)), true).map(drop),
        11 => split_clip(p, s, c, some(r), true).map(drop),
        12 => set_speed(p, s, c, [0.5, 2.0, 1.25][r.below(3)], r.chance(30), true, false, true),
        13 => add_node(p, s, c, NodeType::Corrector, 0, false, false).map(drop),
        14 => p.clip_mut(s, c).and_then(|k| k.video.set(schemas::clip_video(), "opacity", [r.range(1, 99) as f32; 4], None)),
        15 => p.clip_mut(s, c).and_then(|k| k.video.add_key(schemas::clip_video(), "rotation", Keyframe::new(f(r.range(0, 50)), r.range(0, 90) as f32))),
        16 => {
            let id = p.new_id();
            p.clip_mut(s, c).map(|k| k.fx.push(Effect::new(id, "gaussian_blur")))
        }
        17 => unlink(p, s, &[c]),
        18 => {
            let d = all[r.below(all.len())];
            link(p, s, &[c, d])
        }
        19 => add_marker(p, s, Marker { t: some(r), name: format!("m{}", r.below(5)), ..Default::default() }).map(drop),
        20 => match q.markers.first() {
            Some(k) if r.chance(50) => remove_marker(p, s, k.id),
            Some(k) => update_marker(p, s, Marker { t: some(r), note: "n".into(), ..k.clone() }),
            None => Ok(()),
        },
        21 => add_track(p, s, [TrackKind::Video, TrackKind::Audio][r.below(2)], Some(r.below(3)), "").map(drop),
        22 if tracks.len() > 3 => remove_track(p, s, t),
        22 | 23 => move_track(p, s, t, r.below(2)),
        24 => {
            let name = format!("track {}", r.below(9));
            p.track_mut(s, t).map(|t| (t.name, t.muted) = (name, !t.muted))
        }
        25 => set_transition(p, s, c, r.chance(60), Some(Transition { kind: "cross_dissolve".into(), dur: f(r.range(2, 14)), align: 0.5, ..Default::default() })).map(drop),
        26 => set_enabled(p, s, &[c], r.chance(40)),
        27 => {
            let id = p.new_id();
            let send = p.new_id();
            let q = p.seq_mut(s).unwrap();
            q.buses.push(Arc::new(Bus { id, name: format!("B{}", q.buses.len() + 1), ..Default::default() }));
            let n = q.audio.len();
            if n > 0 {
                let t = Arc::make_mut(&mut q.audio[r.below(n)]);
                t.feed.out = id;
                t.feed.sends.push(SendTo { id: send, bus: id, ..Default::default() });
            }
            Ok(())
        }
        28 => {
            let q = p.seq_mut(s).unwrap();
            (q.scaling, q.notes) = (r.below(3) as u8, format!("note {}", r.below(4)));
            q.master.set(schemas::track_audio(), "volume", [-(r.below(9) as f32); 4], None)
        }
        _ => {
            // a value that follows another clip, and a track that ducks under one
            let d = all[r.below(all.len())];
            let _ = p.clip_mut(s, c).and_then(|k| k.video.set_link(schemas::clip_video(), "opacity", &format!("@clip:{d}.opacity")));
            if q.audio.len() > 1 {
                let (x, y) = (q.audio[0].id, q.audio[1].id);
                pn_model::duck::set_source(&mut p.track_mut(s, x).unwrap().audio, Some(y));
            }
            Ok(())
        }
    };
    if !pn_model::links::circles(p).is_empty() {
        p.seq_mut(s).unwrap().tracks_mut().for_each(|t| Arc::make_mut(t).clips.iter_mut().filter(|c| c.video.has_links()).for_each(|c| drop(Arc::make_mut(c).video.unlink("opacity"))));
    }
}
fn sound(p: &Project, at: &str) {
    let e = pn_model::validate::validate(p);
    assert!(e.is_empty(), "{at}: {e:?}");
}
#[test]
fn all_of_it_makes_the_one_the_other() {
    let (mut kinds, mut rows, mut as_is) = (HashMap::<&str, usize>::new(), 0, 0);
    for seed in 0..2000u64 {
        let mut r = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let (mut p, a, m) = start(&mut r);
        // a copy that went on by itself (two versions of a cut), or an older state of the same
        let copy = r.chance(50);
        let backup = p.seq(a).unwrap().clone();
        let b = if copy { duplicate_sequence(&mut p, a, "B").unwrap() } else { a };
        for _ in 0..r.below(14) {
            let on = if copy && r.chance(40) { a } else { b };
            edit(&mut p, on, m, &mut r);
        }
        sound(&p, &format!("{seed} before"));
        let other = if copy { p.seq(b).unwrap().clone() } else { backup };
        let cmp = compare(p.seq(a).unwrap(), &other);
        let alike = form(p.seq(a).unwrap()) == form(&other);
        assert!(alike || !cmp.changes.is_empty(), "{seed}: they are not alike, and nothing is said\n{}\n{}", show(&p, a), show(&p, b));
        as_is += cmp.changes.is_empty() as usize;
        rows += cmp.changes.len();
        for c in &cmp.changes {
            *kinds.entry(c.key.split_once(':').map_or(c.key.as_str(), |x| x.0).to_string().leak()).or_default() += 1;
        }
        let was = p.clone();
        let o = take_over(&mut p, a, &other, &[]).unwrap_or_else(|e| panic!("{seed} copy {copy}: {e:#}\n{cmp:?}\n{}", show(&was, a)));
        assert_eq!(o.len(), cmp.changes.len());
        sound(&p, &format!("{seed} after"));
        let left = compare(p.seq(a).unwrap(), &other);
        assert!(left.changes.is_empty(), "{seed}: {:?} is left of {:?}", left.changes, cmp.changes);
        let (x, y) = (form(p.seq(a).unwrap()), form(&other));
        if x != y {
            let (x, y) = (serde_json::to_string_pretty(&x).unwrap(), serde_json::to_string_pretty(&y).unwrap());
            let k = x.lines().zip(y.lines()).position(|(a, b)| a != b).unwrap_or(0);
            let near = |t: &str| t.lines().skip(k.saturating_sub(12)).take(24).collect::<Vec<_>>().join("\n");
            panic!("{seed} copy {copy}: not alike\n{}\n--- is to be\n{}\n{:?}", near(&x), near(&y), cmp.changes);
        }
        // an older state comes back with the ids that it had
        // (but for a clip that stands for another one: it was made anew where that one was)
        if !copy && cmp.clips.iter().all(|(b, a)| a == b) {
            let ids = |s: &Sequence| s.tracks().flat_map(|t| &t.clips).map(|c| (c.start, c.id)).collect::<std::collections::BTreeSet<_>>();
            let known = ids(&was.sequences[&a]).iter().map(|x| x.1).collect::<Vec<_>>();
            assert!(ids(p.seq(a).unwrap()).iter().filter(|x| known.contains(&x.1)).all(|x| ids(&other).contains(x)), "{seed}");
        }
        // everything else is as it was
        if copy {
            assert!(Arc::ptr_eq(p.seq(b).unwrap(), was.seq(b).unwrap()));
        }
    }
    for k in ["+clip", "-clip", "clip", "+track", "-track", "track", "order", "+marker", "-marker", "marker", "mix", "settings"] {
        assert!(kinds.get(k).copied().unwrap_or(0) > 15, "{k}: {kinds:?}");
    }
    assert!(rows > 5000 && as_is < 500, "{rows} {as_is}");
}
#[test]
fn some_of_it_leaves_the_rest() {
    let (mut taken, mut refused) = (0, 0);
    for seed in 0..1500u64 {
        let mut r = Rng(seed.wrapping_mul(0xd134_2543_de82_ef95) | 1);
        let (mut p, a, m) = start(&mut r);
        let b = duplicate_sequence(&mut p, a, "B").unwrap();
        for _ in 0..2 + r.below(8) {
            edit(&mut p, b, m, &mut r);
        }
        let other = p.seq(b).unwrap().clone();
        let cmp = compare(p.seq(a).unwrap(), &other);
        if cmp.changes.len() < 2 {
            continue;
        }
        let mut keys: Vec<String> = vec![];
        for c in &cmp.changes {
            if r.chance(40) {
                let v = c.parts();
                keys.push(if v.is_empty() || r.chance(60) { c.key.clone() } else { v[r.below(2)].clone() });
            }
        }
        if keys.is_empty() {
            keys = vec![cmp.changes[0].key.clone()];
        }
        let was = p.clone();
        match take_over(&mut p, a, &other, &keys) {
            Err(e) => {
                assert!(p == was, "{seed}: a refusal changed something");
                let t = e.to_string();
                assert!(t.contains("take over"), "{seed}: {t}");
                refused += 1;
            }
            Ok(_) => {
                taken += 1;
                sound(&p, &format!("{seed} {keys:?}"));
                // what was taken over is no difference any more
                let left = compare(p.seq(a).unwrap(), &other);
                let links = |c: &Difference| c.links && !c.place() && !c.look;
                for k in &keys {
                    let (key, part) = match k.rsplit_once('.') { Some((x, y)) => (x, y), None => (k.as_str(), "") };
                    let now = left.changes.iter().find(|c| c.key == key && !key.starts_with('+'));
                    let still = match (now, part) {
                        (None, _) => false,
                        // (a transition is as long as its neighbours let it)
                        (Some(c), _) if other.clip(c.b).is_some_and(|x| x.head.is_some() || x.tail.is_some()) => false,
                        // (what it follows may be there alone)
                        (Some(c), _) if other.clip(c.b).is_some_and(|x| x.video.has_links()) => false,
                        (Some(c), "place") => c.place(),
                        (Some(c), "look") => c.look,
                        (Some(c), _) => !links(c) && key != "order" && key != "mix" && !key.starts_with("track"),
                    };
                    assert!(!still, "{seed}: {k} is still different: {now:?}\n{keys:?}");
                }
                // and what was not is as it was: the same object
                let named: Vec<Id> = cmp.changes.iter().filter(|c| keys.iter().any(|k| *k == c.key || k.starts_with(&format!("{}.", c.key)))).map(|c| c.a).collect();
                let (x, y) = (was.seq(a).unwrap(), p.seq(a).unwrap());
                for c in x.tracks().flat_map(|t| &t.clips).filter(|c| !named.contains(&c.id)) {
                    let now = y.clip(c.id).unwrap_or_else(|| panic!("{seed}: clip:{} went", c.id));
                    let like = |c: &Clip| Clip { link: 0, head: None, tail: None, ..c.clone() };
                    assert_eq!((like(c), x.find(c.id).unwrap().0.id), (like(now), y.find(c.id).unwrap().0.id), "{seed}");
                }
            }
        }
    }
    assert!(taken > 500 && refused > 30, "{taken} {refused}");
}
#[test]
fn rows_are_what_they_are_called() {
    let mut g = Rig::new(R24);
    let (v1, _) = g.put(0, 100, 200);
    let (v2, a2) = g.put(100, 300, 400);
    let (v3, _) = g.put(200, 500, 560);
    let s = g.s;
    let b = duplicate_sequence(&mut g.p, s, "B").unwrap();
    let to = |g: &Rig, c: Id| { let (x, y) = (g.p.seq(s).unwrap(), g.p.seq(b).unwrap()); let i = x.tracks().flat_map(|t| &t.clips).position(|k| k.id == c).unwrap(); y.tracks().flat_map(|t| &t.clips).nth(i).unwrap().id };
    let (w1, w2, w3, x2) = (to(&g, v1), to(&g, v2), to(&g, v3), to(&g, a2));
    trim(&mut g.p, b, w1, true, f(10), false, false).unwrap();
    move_clips(&mut g.p, b, &[w2], f(0), 1, PlaceMode::Overwrite, false, false).unwrap();
    g.p.clip_mut(b, x2).unwrap().name = "wild".into();
    remove_clips(&mut g.p, b, &[w3], false, true).unwrap();
    let extra = place(&mut g.p, b, &range(g.m, R24, 800, 830), PlaceMode::Overwrite, f(400), None, None, None).unwrap();
    let cmp = compare(g.seq(), g.p.seq(b).unwrap());
    let of = |k: String| cmp.changes.iter().find(|c| c.key == k).unwrap_or_else(|| panic!("{k}: {:?}", cmp.changes));
    let x = of(format!("clip:{v1}"));
    assert!(x.trimmed && !x.moved && !x.track && !x.look, "a trimmed head is no move: {x:?}");
    let x = of(format!("clip:{v2}"));
    assert!(x.track && !x.moved && !x.trimmed && !x.look, "{x:?}");
    let x = of(format!("clip:{a2}"));
    assert!(x.look && !x.place(), "{x:?}");
    of(format!("-clip:{v3}"));
    of(format!("+clip:{}", extra.video[0]));
    assert_eq!(cmp.changes.len(), 3 + 2 + 2, "{:?}", cmp.changes);
    // one of them alone
    let other = g.p.seq(b).unwrap().clone();
    let keys = vec![format!("clip:{v1}")];
    take_over(&mut g.p, s, &other, &keys).unwrap();
    assert_eq!((g.c(v1).start, g.c(v1).dur, g.c(v1).src_in), (f(10), f(90), f(110)));
    assert!(g.c(v2).start == f(100) && g.p.seq(s).unwrap().clip(v3).is_some());
    // what is not there, and what would lie over what stays
    let e = take_over(&mut g.p, s, &other, &["clip:999".into()]).unwrap_err().to_string();
    assert!(e.contains("there is no change 'clip:999'") && e.contains(&format!("-clip:{v3}")), "{e}");
    g.put_v(405, 0, 20, "V1");
    let e = take_over(&mut g.p, s, &other, &[format!("+clip:{}", extra.video[0])]).unwrap_err().to_string();
    assert!(e.contains("would lie over each other") && e.contains("V1"), "{e}");
    // two rates are two kinds of time
    let c = new_sequence(&mut g.p, "C", FrameRate::new(25, 1), 64, 64, 1, 1).unwrap();
    let c = g.p.seq(c).unwrap().clone();
    let e = take_over(&mut g.p, s, &c, &[]).unwrap_err().to_string();
    assert!(e.contains("one rate"), "{e}");
    // a locked track stays as it is
    g.tm("V1").locked = true;
    let e = take_over(&mut g.p, s, &other, &[format!("-clip:{v3}")]).unwrap_err().to_string();
    assert!(e.contains("V1") && e.contains("locked"), "{e}");
}
