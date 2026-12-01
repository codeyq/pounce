//! Clips that change places: what is asked of `edit-swap` (the multiset of clips and the length of the timeline stay), with links, split
//! edits, riders and transitions.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;
use std::collections::BTreeMap;

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: i64) -> i64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) % n as u64) as i64
    }
    fn chance(&mut self, percent: i64) -> bool {
        self.below(100) < percent
    }
}
fn f(n: i64) -> Time {
    R24.from_frame(n)
}
/// 3 to 6 clips one after the other, some with sound, split edits, transitions, markers and titles over them.
fn random(r: &mut Rng, splits: bool) -> (Rig, Vec<Id>) {
    let mut g = Rig::new(R24);
    let (mut at, mut v) = (0, vec![]);
    let n = 3 + r.below(4);
    for i in 0..n {
        let (src, len) = (100 + r.below(400), 40 + r.below(40));
        let (c, a) = if r.chance(75) { g.put(at, src, src + len) } else { (g.put_v(at, src, src + len, "V1"), 0) };
        v.push((c, a));
        let mark = g.p.new_id();
        let x = g.p.clip_mut(g.s, c).unwrap();
        x.name = format!("c{i}");
        if r.chance(40) && i > 0 {
            x.head = Some(Transition { dur: f(2 + 2 * r.below(3)), ..Default::default() });
        }
        if i == n - 1 && r.chance(40) {
            x.tail = Some(Transition { dur: f(6), kind: "dip_to_color".into(), ..Default::default() });
        }
        if r.chance(30) {
            x.fade_out = f(5);
        }
        if r.chance(30) {
            x.markers.push(Marker { id: mark, t: x.key_origin + f(3), ..Default::default() });
        }
        at += len;
    }
    if splits {
        for w in v.windows(2) {
            if w[0].1 != 0 && w[1].1 != 0 && r.chance(50) {
                let by = f(r.below(20) - 10);
                let (a, b) = if by.0 < 0 { (w[0].1, w[1].1) } else { (w[1].1, w[0].1) };
                // the sound's cut alone: an L or a J
                trim(&mut g.p, g.s, a, by.0 >= 0, by, false, false).unwrap();
                trim(&mut g.p, g.s, b, by.0 < 0, by, false, false).unwrap();
            }
        }
    }
    (g, v.into_iter().map(|x| x.0).collect())
}
/// Every clip of the timeline without its place.
fn content(g: &Rig) -> BTreeMap<Id, (String, Clip)> {
    g.seq().tracks().flat_map(|t| t.clips.iter().map(move |c| (c.id, (g.seq().track_label(t.id), Clip { start: Time::ZERO, ..Clip::clone(c) })))).collect()
}
fn places(g: &Rig) -> BTreeMap<Id, i64> {
    g.seq().tracks().flat_map(|t| t.clips.iter().map(|c| (c.id, R24.to_frame_round(c.start)))).collect()
}
fn pictures(g: &Rig) -> Time {
    g.track("V1").end()
}
#[test]
fn a_swap_changes_nothing_but_places() {
    let (mut done, mut no) = (0, 0);
    for seed in 0..600u64 {
        let mut r = Rng(seed * 7919 + 1);
        let splits = seed % 3 == 1;
        let (mut g, v) = random(&mut r, splits);
        g.ok();
        let i = r.below(v.len() as i64 - 1) as usize;
        let (a, b) = (v[i], v[i + 1]);
        let (before, was, long, pics, s) = (content(&g), places(&g), g.seq().duration(), pictures(&g), g.s);
        let (da, db, at) = (g.c(a).dur, g.c(b).dur, g.c(a).start);
        let w = g.p.clone();
        // with the right one or with the left one
        let x = if r.chance(50) { swap_clips(&mut g.p, s, a, b, true) } else { swap_clips(&mut g.p, s, b, a, true) };
        let why = format!("seed {seed}: {}\n{}", show(&w, s), g.show());
        if let Err(e) = x {
            // only where the sound of one would run into its neighbour's
            assert!(splits && e.to_string().contains("no room") && g.p == w, "{e:#} {why}");
            no += 1;
            continue;
        }
        g.ok();
        assert_eq!(content(&g), before, "the same clips as they were: {why}");
        assert_eq!(pictures(&g), pics, "as long as before: {why}");
        assert!(splits || g.seq().duration() == long, "as long as before: {why}");
        assert_eq!((g.c(b).start, g.c(a).start), (at, at + db), "in the other order: {why}");
        for (id, t) in places(&g) {
            let l = g.c(id).link;
            let by = match () {
                _ if id == b || l != 0 && l == g.c(b).link => -R24.to_frame(da),
                _ if id == a || l != 0 && l == g.c(a).link => R24.to_frame(db),
                _ => 0,
            };
            assert_eq!(t - was[&id], by, "{why}");
        }
        // and back
        swap_clips(&mut g.p, s, a, b, true).unwrap();
        assert!(content(&g) == before && places(&g) == was, "there and back: {why}");
        done += 1;
    }
    assert!(done > 400 && no > 10 && no < done, "{done} {no}");
}
#[test]
fn what_a_swap_takes_along() {
    let mut g = Rig::new(R24);
    let (s, a, b, c) = (g.s, g.put(0, 0, 100), g.put(100, 300, 350), g.put(150, 600, 700));
    // a title over B, one over the cut between B and C, one over the cut between the two, a sound under A on a track of its own
    add_track(&mut g.p, s, TrackKind::Video, None, "").unwrap();
    let (over, across, both, under) = (g.put_v(110, 900, 930, "V2"), g.put_v(140, 800, 830, "V2"), g.put_v(90, 700, 720, "V3"), g.put_a(20, 500, 560, "A2"));
    g.p.clip_mut(s, b.0).unwrap().head = Some(Transition { dur: f(8), ..Default::default() });
    g.p.clip_mut(s, c.0).unwrap().tail = Some(Transition { dur: f(6), kind: "dip_to_color".into(), ..Default::default() });
    let mark = add_marker(&mut g.p, s, Marker { t: f(120), ..Default::default() }).unwrap();
    let was = g.p.clone();
    swap_clips(&mut g.p, s, b.0, a.0, true).unwrap();
    g.is("V1 0-50@300 50-150@0 150-250@600 | V2 10-40@900 140-170@800 | V3 90-110@700 | A1 0-50@300 50-150@0 150-250@600 | A2 70-130@500");
    assert_eq!((g.c(over).start, g.c(across).start, g.c(both).start, g.c(under).start), (f(10), f(140), f(90), f(70)));
    assert_eq!(marker(g.seq(), mark).unwrap().t, f(20));
    assert_eq!((g.c(b.0).head.clone(), g.c(c.0).tail.clone()), (was.seq(s).unwrap().clip(b.0).unwrap().head.clone(), was.seq(s).unwrap().clip(c.0).unwrap().tail.clone()));
    assert!(g.c(b.0).head.is_some() && g.c(c.0).tail.is_some(), "transitions go along");
    // without its partners only the pictures change places
    g.p = was.clone();
    g.tm("A1").sync_lock = false;
    swap_clips(&mut g.p, s, a.0, b.0, false).unwrap();
    assert_eq!((g.c(a.0).start, g.c(a.1).start, g.c(b.1).start), (f(50), f(0), f(100)));
    // a track without sync lock stays where it is
    g.p = was.clone();
    g.tm("A2").sync_lock = false;
    swap_clips(&mut g.p, s, a.0, b.0, true).unwrap();
    assert_eq!((g.c(under).start, g.c(over).start), (f(20), f(10)));
    // what is no neighbour, on a locked track, or linked to the other one
    g.p = was.clone();
    for (x, y, why) in [(a.0, c.0, "adjacent"), (a.0, b.1, "one track"), (a.0, a.0, "adjacent")] {
        let e = swap_clips(&mut g.p, s, x, y, true).unwrap_err().to_string();
        assert!(e.contains(why) && g.p == was, "{e}");
    }
    g.tm("A1").locked = true;
    let e = swap_clips(&mut g.p, s, a.0, b.0, true).unwrap_err().to_string();
    assert!(e.contains("locked"), "{e}");
    g.p = was;
    link(&mut g.p, s, &[a.0, b.0]).unwrap();
    assert!(swap_clips(&mut g.p, s, a.0, b.0, true).unwrap_err().to_string().contains("linked to each other"));
}
/// Dragged to another cut and inserted there: the order changes, nothing else.
#[test]
fn reordering_changes_nothing_but_places() {
    let mut done = 0;
    for seed in 0..400u64 {
        let mut r = Rng(seed * 104_729 + 3);
        let (mut g, v) = random(&mut r, false);
        let i = r.below(v.len() as i64) as usize;
        let cuts: Vec<Time> = v.iter().map(|c| g.c(*c).start).chain([pictures(&g)]).collect();
        let j = r.below(cuts.len() as i64) as usize;
        if j == i || j == i + 1 {
            continue;
        }
        let (before, long, s, dur) = (content(&g), g.seq().duration(), g.s, g.c(v[i]).dur);
        let links: BTreeMap<Id, i64> = places(&g).into_iter().filter(|(c, _)| g.c(*c).link != 0).collect();
        // dropped at a cut that lies behind it, the time it leaves is closed first
        let by = cuts[j] - g.c(v[i]).start - if j > i { dur } else { Time::ZERO };
        move_clips(&mut g.p, s, &[v[i]], by, 0, PlaceMode::Insert, false, true).unwrap();
        let why = format!("seed {seed} {i} to {j}: {}", g.show());
        g.ok();
        assert_eq!(content(&g), before, "{why}");
        assert_eq!(g.seq().duration(), long, "{why}");
        let mut order: Vec<Id> = v.clone();
        let x = order.remove(i);
        order.insert(if j > i { j - 1 } else { j }, x);
        assert_eq!(g.track("V1").clips.iter().map(|c| c.id).collect::<Vec<_>>(), order, "{why}");
        // linked ones stay as far from each other as they were
        for (c, t) in &links {
            for (d, u) in &links {
                if g.c(*c).link == g.c(*d).link {
                    assert_eq!(R24.to_frame(g.c(*c).start - g.c(*d).start), t - u, "{why}");
                }
            }
        }
        done += 1;
    }
    assert!(done > 200, "{done}");
}

// ------------------------------------------------------------------ lift, extract
/// What every track shows or plays at every frame: the media and its frame.
fn shown(g: &Rig) -> BTreeMap<String, Vec<Option<(Id, i64)>>> {
    let end = R24.to_frame_round(g.seq().duration());
    let of = |t: &TrackRef| {
        (0..end).map(|n| t.at(f(n)).map(|(_, c)| (c.media, R24.to_frame_round(c.source_time(f(n)))))).collect()
    };
    g.seq().tracks().map(|t| (g.seq().track_label(t.id), of(t))).collect()
}
#[test]
fn lifted_and_extracted_ranges_come_back() {
    let mut cut = 0;
    for seed in 0..300u64 {
        let mut r = Rng(seed * 15_485_863 + 11);
        let (mut g, _) = random(&mut r, seed % 2 == 1);
        // something on the other tracks as well, with empty time before it
        g.put_v(10 + r.below(30), 700, 730 + r.below(60), "V2");
        g.put_a(90 + r.below(30), 800, 830 + r.below(60), "A2");
        let (s, end) = (g.s, R24.to_frame_round(pictures(&g)));
        let a = r.below(end - 20);
        let b = a + 1 + r.below(end - a - 1);
        let (was, before, long) = (g.p.clone(), shown(&g), R24.to_frame_round(g.seq().duration()));
        let load = copy_range(&g.p, s, f(a), f(b), &[]).unwrap().expect("there is something in it");
        assert!(g.p == was, "copying changes nothing");
        // lift: a gap, nothing else
        lift(&mut g.p, s, f(a), f(b), &[]).unwrap();
        g.ok();
        let why = format!("seed {seed} [{a}, {b}): {}\n{}", show(&was, s), g.show());
        for (t, l) in shown(&g) {
            for (n, x) in l.iter().enumerate() {
                let inside = (a..b).contains(&(n as i64));
                assert_eq!(*x, if inside { None } else { before[&t][n] }, "{t} {n}, {why}");
            }
        }
        if b < end {
            assert_eq!(R24.to_frame_round(g.seq().duration()), long, "a lift keeps the length: {why}");
        }
        paste_clips(&mut g.p, s, &load, f(a), PlaceMode::Overwrite, 0).unwrap();
        g.ok();
        assert_eq!(shown(&g), before, "pasted it is as before: {why}\n{}", g.show());
        // extract: closed
        g.p = was.clone();
        extract(&mut g.p, s, f(a), f(b), &[]).unwrap();
        g.ok();
        let why = format!("seed {seed} [{a}, {b}): {}\n{}", show(&was, s), g.show());
        assert_eq!(R24.to_frame_round(g.seq().duration()), long - (b - a), "an extract is shorter by the range: {why}");
        for (t, l) in shown(&g) {
            let want: Vec<_> = before[&t].iter().enumerate().filter(|(n, _)| !(a..b).contains(&(*n as i64))).map(|x| *x.1).collect();
            assert_eq!(l, want, "{t}, {why}");
        }
        paste_clips(&mut g.p, s, &load, f(a), PlaceMode::Insert, 0).unwrap();
        g.ok();
        assert_eq!(shown(&g), before, "inserted it is as before: {why}\n{}", g.show());
        cut += 1;
    }
    assert!(cut == 300);
    // nothing in it, and only on the named tracks
    let mut g = Rig::new(R24);
    g.put(0, 0, 100);
    g.put_v(50, 800, 820, "V2");
    let v2 = g.tid("V2");
    assert!(copy_range(&g.p, g.s, f(0), f(40), &[v2]).unwrap().is_none());
    let load = copy_range(&g.p, g.s, f(40), f(60), &[v2]).unwrap().unwrap();
    assert_eq!(load["clips"].as_array().unwrap().len(), 1);
    assert!(copy_range(&g.p, g.s, f(9), f(9), &[]).is_err());
    paste_clips(&mut g.p, g.s, &load, f(200), PlaceMode::Overwrite, 0).unwrap();
    // it began ten frames into the range and ended with it
    g.is("V1 0-100@0 | V2 50-70@800 210-220@800 | A1 0-100@0");
}
// ------------------------------------------------------------------ on top
#[test]
fn on_top_uses_the_first_free_track_there_is() {
    let mut seen = [0; 3];
    for seed in 0..300u64 {
        let mut r = Rng(seed * 32_452_843 + 5);
        let mut g = Rig::new(R24);
        let s = g.s;
        for i in 0..r.below(3) {
            add_track(&mut g.p, s, TrackKind::Video, None, &format!("x{i}")).unwrap();
        }
        let n = g.seq().video.len();
        for k in 0..n {
            for j in 0..3 {
                if r.chance(45) {
                    let label = format!("V{}", k + 1);
                    g.put_v(j * 60 + r.below(30), 0, 1 + r.below(50), &label);
                }
            }
            if k > 0 && r.chance(15) {
                g.tm(&format!("V{}", k + 1)).locked = true;
            }
        }
        let (at, len) = (r.below(180), 5 + r.below(40));
        let was = g.p.clone();
        // the first one above the target that has nothing in the whole range and is not locked
        let q = g.seq().clone();
        let free = |t: &Track| !t.locked && t.clips.iter().all(|c| c.end() <= f(at) || c.start >= f(at + len));
        let want = (1..n).find(|k| free(&q.video[*k]));
        let spec = SourceSpec { want_audio: false, ..range(g.m, R24, 500, 500 + len) };
        let x = place(&mut g.p, s, &spec, PlaceMode::PlaceOnTop, f(at), None, None, None).unwrap();
        g.ok();
        let on = g.seq().video.iter().position(|t| t.clips.iter().any(|c| c.id == x.video[0])).unwrap();
        assert_eq!(on, want.unwrap_or(n), "seed {seed}: {}\n{}", show(&was, s), g.show());
        assert_eq!(g.seq().video.len(), if want.is_some() { n } else { n + 1 }, "seed {seed}: made only when none is free");
        assert_eq!((g.c(x.video[0]).start, g.c(x.video[0]).dur), (f(at), f(len)));
        seen[if want.is_none() { 0 } else if want == Some(1) { 1 } else { 2 }] += 1;
        // nothing that was there has changed
        for (o, t) in q.video.iter().zip(&g.seq().video) {
            assert!(o.clips.iter().all(|c| t.clips.iter().any(|k| **k == **c)), "seed {seed}");
        }
    }
    assert!(seen.iter().all(|n| *n > 20), "{seen:?}");
}
// ------------------------------------------------------------------ duplicates
/// The same, with every id replaced by the order in which it first stands there. Ids of these tests begin at seven million.
fn anonymous(c: &Clip, keep: &[Id]) -> String {
    let mut v = serde_json::to_value(c).unwrap();
    let o = v.as_object_mut().unwrap();
    o.remove("start");
    let mut seen: Vec<u64> = vec![];
    fn walk(v: &mut serde_json::Value, keep: &[Id], seen: &mut Vec<u64>) {
        match v {
            serde_json::Value::Number(n) => {
                if let Some(x) = n.as_u64().filter(|x| (7_000_000..8_000_000).contains(x) && !keep.contains(x)) {
                    if !seen.contains(&x) {
                        seen.push(x)
                    }
                    *v = format!("#{}", seen.iter().position(|y| *y == x).unwrap()).into()
                }
            }
            serde_json::Value::Array(l) => l.iter_mut().for_each(|x| walk(x, keep, seen)),
            serde_json::Value::Object(o) => o.values_mut().for_each(|x| walk(x, keep, seen)),
            _ => {}
        }
    }
    walk(&mut v, keep, &mut seen);
    v.to_string()
}
fn ids_in(c: &Clip) -> Vec<u64> {
    let t = serde_json::to_string(c).unwrap();
    t.split(|x: char| !x.is_ascii_digit()).filter(|s| s.len() == 7 && s.starts_with('7')).map(|s| s.parse().unwrap()).collect()
}
#[test]
fn copies_are_equal_but_for_their_ids() {
    let mut g = Rig::counting_from(R24, 7_000_001);
    let s = g.s;
    let (a, b) = (g.put(0, 100, 160), g.put(60, 300, 360));
    let spare = g.put_a(0, 700, 760, "A2");
    link(&mut g.p, s, &[b.0, b.1, spare]).unwrap();
    let mut ids = (0..12).map(|_| g.p.new_id()).collect::<Vec<_>>().into_iter();
    let mut id = || ids.next().unwrap();
    let keyed = |schema, k: &str, v: [f32; 2]| {
        let mut p = ParamSet::default();
        p.set_keys(schema, k, vec![Keyframe::new(f(103), v[0]), Keyframe::new(f(120), v[1]).with(Interp::Bezier)]).unwrap();
        p
    };
    let (n1, n2) = (id(), id());
    let window = Window { id: id(), params: keyed(schemas::window(), "rotation", [0.0, 40.0]), ..Default::default() };
    let nodes = vec![
        Node { id: n1, params: keyed(schemas::node(), "exposure", [-1.0, 1.5]), windows: vec![window], ..Default::default() },
        Node { id: n2, inputs: vec![n1], label: "look".into(), ..Default::default() },
    ];
    let mut blur = Effect::new(id(), "gaussian_blur");
    blur.enabled = false;
    let (afx, mark) = (Effect::new(id(), "eq"), id());
    let c = g.p.clip_mut(s, a.0).unwrap();
    c.video = keyed(schemas::clip_video(), "opacity", [10.0, 90.0]);
    c.grade = Some(std::sync::Arc::new(Grade { name: "day".into(), nodes, output: n2, ..Default::default() }));
    c.fx = vec![blur];
    c.markers = vec![Marker { id: mark, t: f(110), keywords: vec!["x".into()], ..Default::default() }];
    c.head = Some(Transition { dur: f(8), ..Default::default() });
    (c.fade_out, c.label, c.enabled) = (f(6), LabelColor::Teal, false);
    let c = g.p.clip_mut(s, a.1).unwrap();
    c.audio = keyed(schemas::clip_audio(), "volume", [-30.0, 3.0]);
    c.afx = vec![afx];
    g.ok();
    let was = g.p.clone();
    let all = [a.0, a.1, b.0, b.1, spare];
    let m = g.m;
    for (dt, up) in [(400, 0), (200, 1), (30, 2)] {
        g.p = was.clone();
        let x = move_clips(&mut g.p, s, &all, f(dt), up, PlaceMode::Overwrite, true, true).unwrap();
        g.ok();
        assert_eq!(x.len(), all.len());
        let track = |p: &Project, c: Id| p.seq(s).unwrap().tracks().find_map(|t| t.clips.iter().any(|k| k.id == c).then(|| p.seq(s).unwrap().track_label(t.id))).unwrap();
        let mut groups = vec![];
        // in track order
        for (n, o) in x.iter().zip([a.0, b.0, a.1, b.1, spare]) {
            let (copy, o) = (g.c(*n).clone(), was.seq(s).unwrap().clip(o).unwrap());
            assert_eq!(copy.start, o.start + f(dt));
            assert_eq!(anonymous(&copy, &[m]), anonymous(o, &[m]), "grade, effects, keys and all the rest");
            let (kind, i) = { let l = track(&was, o.id); (l.chars().next().unwrap(), l[1..].parse::<i32>().unwrap()) };
            assert_eq!(track(&g.p, *n), format!("{kind}{}", i + up), "the track");
            // no id of the original is in it but that of the media
            let (p, q) = (ids_in(&copy), ids_in(o));
            assert!(p.len() == q.len() && p.iter().all(|i| *i == m || !q.contains(i)), "{p:?} {q:?}");
            groups.push((o.link, copy.link));
        }
        // linked among each other as the originals are, and with none of those
        for (i, j) in (0..x.len()).flat_map(|i| (0..i).map(move |j| (i, j))) {
            assert_eq!(groups[i].0 == groups[j].0, groups[i].1 == groups[j].1);
        }
        assert!(groups.iter().all(|(o, n)| *n != 0 && groups.iter().all(|g| g.0 != *n) && o != n));
        for c in all {
            assert_eq!(**g.c(c), **was.seq(s).unwrap().clip(c).unwrap(), "an original is untouched");
        }
    }
}
