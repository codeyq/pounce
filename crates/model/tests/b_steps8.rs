//! What hands did to the places of a timeline, and how much time was opened, is written down (`went`, : joins, and steps that are taken back from under others, read it.
use pn_base::*;
use pn_model::edit as ed;
use pn_model::merge3::{self, Side};
use pn_model::serialize::{project_bytes, project_from_str};
use pn_model::*;
use std::collections::BTreeMap;

const R: FrameRate = FrameRate::new(25, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
fn fr(t: Time) -> i64 {
    R.to_frame_round(t)
}
/// Clips of twenty-five frames on V1, one every seventy-five (c0 … c5); V2 and V3 are empty; a marker at 100.
struct Film {
    p: Project,
    s: Id,
    c: Vec<Id>,
    v: Vec<Id>,
    m: Id,
}
fn solid(p: &mut Project, s: Id, track: usize, at: i64, long: i64, name: &str, mode: ed::PlaceMode) -> Id {
    let spec = ed::SourceSpec { kind: ClipKind::Generator, generator: "solid".into(), src_in: Some(Time::ZERO), src_out: Some(f(long)), ..Default::default() };
    let t = p.seq(s).unwrap().video[track].id;
    let id = ed::place(p, s, &spec, mode, f(at), Some(t), None, None).unwrap().video[0];
    p.clip_mut(s, id).unwrap().name = name.into();
    id
}
fn film() -> Film {
    let mut p = Project::default();
    let s = ed::new_sequence(&mut p, "Cut", R, 64, 36, 3, 1).unwrap();
    let c = (0..6).map(|i| solid(&mut p, s, 0, i * 75, 25, &format!("c{i}"), ed::PlaceMode::Overwrite)).collect();
    let m = ed::add_marker(&mut p, s, Marker { t: f(100), name: "m".into(), ..Default::default() }).unwrap();
    let v = p.seq(s).unwrap().video.iter().map(|t| t.id).collect();
    Film { p, s, c, v, m }
}
type Edit<'a> = &'a dyn Fn(&mut Project);
impl Film {
    fn with(&self, l: &[Edit]) -> Project {
        let mut p = self.p.clone();
        l.iter().for_each(|e| e(&mut p));
        p
    }
    fn shift(&self, i: usize, d: i64) -> impl Fn(&mut Project) + use<> {
        let (s, id) = (self.s, self.c[i]);
        move |p| drop(ed::move_clips(p, s, &[id], f(d), 0, ed::PlaceMode::Overwrite, false, true).unwrap())
    }
    fn out(&self, i: usize, ripple: bool) -> impl Fn(&mut Project) + use<> {
        let (s, id) = (self.s, self.c[i]);
        move |p| ed::remove_clips(p, s, &[id], ripple, true).unwrap()
    }
    fn put(&self, track: usize, at: i64, name: &'static str) -> impl Fn(&mut Project) + use<> {
        let s = self.s;
        move |p| drop(solid(p, s, track, at, 25, name, ed::PlaceMode::Overwrite))
    }
    fn mark(&self, at: i64, name: &'static str) -> impl Fn(&mut Project) + use<> {
        let s = self.s;
        move |p| drop(ed::add_marker(p, s, Marker { t: f(at), name: name.into(), ..Default::default() }).unwrap())
    }
    /// What hands did, by name in frames; time that was opened, by track ("M": markers).
    fn said(&self, p: &Project) -> String {
        let q = p.seq(self.s).unwrap();
        let t = went::said(q).unwrap_or("nothing".into());
        let name = |w: &str, opened: bool| {
            let (id, n) = w.split_once(':').unwrap();
            let id: Id = id.parse().unwrap();
            let name = match opened {
                true => if id == 0 { "M".into() } else { q.track_label(id) },
                false => q.clip(id).map(|c| c.name.clone()).or_else(|| q.markers.iter().find(|m| m.id == id).map(|m| m.name.clone())).unwrap_or("?".into()),
            };
            format!("{name} {n}")
        };
        let (a, b) = t.split_once('/').unwrap_or((&t, ""));
        let each = |w: &str| -> Vec<String> {
            let (ids, n) = w.split_once(':').unwrap();
            let (a, b) = ids.split_once('-').unwrap_or((ids, ids));
            (a.parse::<Id>().unwrap()..=b.parse().unwrap()).map(|id| format!("{id}:{n}")).collect()
        };
        let part = |t: &str, o: bool| { let mut l: Vec<String> = t.split_whitespace().flat_map(each).map(|w| name(&w, o)).collect(); l.sort(); l.join(", ") };
        if t == "nothing" { t } else { format!("{}; {}", part(a, false), part(b, true)) }
    }
}
fn places(p: &Project, s: Id) -> BTreeMap<String, String> {
    let q = p.seq(s).unwrap();
    let clips = q.video.iter().enumerate().flat_map(|(i, t)| t.clips.iter().map(move |c| (c.name.clone(), format!("V{} {}+{}", i + 1, fr(c.start), fr(c.dur)))));
    clips.chain(q.markers.iter().map(|m| (m.name.clone(), format!("{}", fr(m.t))))).collect()
}
fn at(p: &Project, s: Id, name: &str) -> String {
    places(p, s).get(name).cloned().unwrap_or_default()
}
fn join(b: &Project, o: &Project, t: &Project) -> Project {
    let j = ways::join(b, o, t, &|_| None).unwrap();
    assert!(j.open.is_empty(), "{:?}", j.open);
    j.p
}
/// As another one has it: written and read.
fn through_a_file(p: &Project) -> Project {
    project_from_str(&project_bytes(p, None).unwrap(), None).unwrap()
}
/// As a version before 11 has saved it, which passes over what this one says.
fn by_older(p: &Project) -> Project {
    let mut v: serde_json::Value = serde_json::from_str(&project_bytes(p, None).unwrap()).unwrap();
    v["sequences"].as_object_mut().unwrap().values_mut().for_each(|s| drop(s.as_object_mut().unwrap().remove("rel")));
    project_from_str(&v.to_string(), None).unwrap()
}
#[test]
fn an_edit_says_what_it_did() {
    let k = film();
    assert_eq!(k.said(&k.p), "; ");
    let trim = |p: &mut Project| drop(ed::trim(p, k.s, k.c[1], false, f(-5), true, true).unwrap());
    let head = |p: &mut Project| drop(ed::trim(p, k.s, k.c[1], true, f(5), true, true).unwrap());
    let head_alone = |p: &mut Project| drop(ed::trim(p, k.s, k.c[1], true, f(5), false, true).unwrap());
    let insert = |p: &mut Project| drop(solid(p, k.s, 1, 80, 10, "x", ed::PlaceMode::Insert));
    let front = |p: &mut Project| drop(ed::move_clips(p, k.s, &[k.c[4]], f(-300), 0, ed::PlaceMode::Insert, false, true).unwrap());
    let mark = |p: &mut Project| p.seq_mut(k.s).unwrap().markers[0].t = f(7);
    let split = |p: &mut Project| drop(ed::split_clip(p, k.s, k.c[1], f(85), true).unwrap());
    let all = "A1 -25, M -25, V1 -25, V2 -25, V3 -25";
    let five = all.replace("25", "5");
    let cases: Vec<(&str, Box<dyn Fn(&mut Project) + '_>, String)> = vec![
        ("a move", Box::new(k.shift(2, 10)), "c2 10; ".into()),
        ("a lift", Box::new(k.out(2, false)), "; ".into()),
        ("something put in", Box::new(k.put(1, 50, "x")), "; ".into()),
        ("a cut", Box::new(split), "; ".into()),
        ("taken out, and time closed", Box::new(k.out(2, true)), format!("; {all}")),
        ("a tail, and time closed", Box::new(trim), format!("; {five}")),
        ("a head, and time closed", Box::new(head), format!("; {five}")),
        ("a head", Box::new(head_alone), "; ".into()),
        ("put in, and time opened", Box::new(insert), "; A1 10, M 10, V1 10, V2 10, V3 10".into()),
        ("to the front: the others make room", Box::new(front), "c4 -300; ".into()),
    ];
    for (what, e, want) in &cases {
        assert_eq!(k.said(&k.with(&[&**e])), *want, "{what}");
    }
    // what rides on a clip that is taken elsewhere is moved with it; of two that change places one is put before the other
    let t = tight();
    let with = t.with(&[&|p: &mut Project| drop(ed::move_clips(p, t.s, &[t.c[4]], f(-100), 0, ed::PlaceMode::Insert, false, true).unwrap())]);
    assert_eq!(t.said(&with), "c4 -100, t4 -100; ");
    assert_eq!(t.said(&t.with(&[&|p: &mut Project| ed::swap_clips(p, t.s, t.c[2], t.c[3], true).unwrap()])), "c3 -25, t3 -25; ");
    // there and back is nothing, and a state that was is as it was
    assert_eq!(k.said(&k.with(&[&k.shift(2, 10), &k.shift(2, -10)])), "; ");
    // what no edit of a timeline did is noted when it is taken, and so is what is made there
    let d = Document::new(k.p.clone());
    d.edit("mark", "", |p| Ok(mark(p))).unwrap();
    assert_eq!(k.said(&d.snapshot()), "m -93; ");
    d.edit("move", "", |p| Ok(p.clip_mut(k.s, k.c[5])?.start += f(4))).unwrap();
    d.edit("out", "", |p| Ok(k.out(2, true)(p))).unwrap();
    assert_eq!(k.said(&d.snapshot()), format!("c5 4, m -93; {all}"));
    d.undo();
    d.undo();
    assert_eq!(k.said(&d.snapshot()), "m -93; ");
    let s = d.edit("new", "", |p| ed::new_sequence(p, "B", R, 64, 36, 1, 1)).unwrap();
    assert_eq!(went::said(d.snapshot().seq(s).unwrap()), Some(String::new()));
    // a timeline without gaps says nothing
    d.edit("gapless", "", |p| ed::gapless::set_gapless(p, s, true)).unwrap();
    assert_eq!(went::said(d.snapshot().seq(s).unwrap()), None);
    d.edit("tracks", "", |p| ed::gapless::set_gapless(p, s, false)).unwrap();
    assert_eq!(went::said(d.snapshot().seq(s).unwrap()), Some(String::new()));
}
/// **One lifts a shot and moves the one behind it, by as much as that was long: no time was closed.** What the other one has put behind it stays, in either order, and also when both have come through files. (It
/// was read as a ripple: seeds 106, 152, 180 and 299 of the sessions of five.)
#[test]
fn lifts_and_moves_are_no_ripple() {
    let k = film();
    let a = k.with(&[&k.out(4, false), &k.shift(5, -25)]);
    let b = k.with(&[&k.mark(500, "n"), &k.put(1, 450, "x")]);
    let want: BTreeMap<String, String> = [("c0", "V1 0+25"), ("c1", "V1 75+25"), ("c2", "V1 150+25"), ("c3", "V1 225+25"), ("c5", "V1 350+25"), ("x", "V2 450+25"), ("m", "100"), ("n", "500")].map(|(a, b)| (a.into(), b.into())).into();
    for through in [|p: &Project| p.clone(), through_a_file] {
        let (z, a, b) = (through(&k.p), through(&a), through(&b));
        assert_eq!(places(&join(&z, &a, &b), k.s), want);
        assert_eq!(places(&join(&z, &b, &a), k.s), want);
    }
    // a ripple is one: what lies behind goes along
    let a = k.with(&[&k.out(4, true)]);
    let j = join(&k.p, &a, &b);
    assert_eq!((at(&j, k.s, "c5"), at(&j, k.s, "n"), at(&j, k.s, "x")), ("V1 350+25".into(), "475".into(), "V2 425+25".into()));
    // of a film that a version before has saved it is guessed, as it was
    let a = k.with(&[&k.out(4, false), &k.shift(5, -25)]);
    let b = k.with(&[&k.mark(500, "n")]);
    assert_eq!(at(&join(&k.p, &by_older(&a), &b), k.s, "n"), "475");
    assert_eq!(at(&join(&k.p, &b, &by_older(&a)), k.s, "n"), "475");
}
/// **Over an empty track nothing has to be asked**: whether it goes along with what the other one closed is known.
#[test]
fn what_lies_over_an_empty_track() {
    let k = film();
    // (behind the film, where no picture is)
    let put = k.with(&[&k.put(2, 600, "x")]);
    for (a, want) in [(k.with(&[&k.out(5, true)]), "V3 575+25"), (k.with(&[&k.out(5, false)]), "V3 600+25"), (k.with(&[&k.out(1, true)]), "V3 575+25")] {
        assert_eq!(at(&join(&k.p, &a, &put), k.s, "x"), want);
        assert_eq!(at(&join(&k.p, &put, &a), k.s, "x"), want);
    }
    // a track that does not follow stays
    let mut p = k.p.clone();
    p.track_mut(k.s, k.v[2]).unwrap().sync_lock = false;
    let k = Film { p, ..k };
    let (a, put) = (k.with(&[&k.out(1, true)]), k.with(&[&k.put(2, 600, "x")]));
    assert_eq!(at(&join(&k.p, &a, &put), k.s, "x"), "V3 600+25");
}
/// **A step that is taken back from under others**: a move is taken back and nothing else; an insert closes the time that it opened, also behind everything that was there.
#[test]
fn undo_beside_others() {
    let k = film();
    // my move over another shot, which looks as if that had been taken out and time closed
    let over = |p: &mut Project| drop(ed::move_clips(p, k.s, &[k.c[5]], f(-75), 0, ed::PlaceMode::Overwrite, false, true).unwrap());
    let (after, now) = (k.with(&[&over]), k.with(&[&over, &k.put(1, 450, "x"), &k.mark(480, "n")]));
    let q = merge3::merge_beside(&after, &now, &k.p).unwrap();
    assert_eq!(places(&q, k.s), places(&k.with(&[&k.put(1, 450, "x"), &k.mark(480, "n")]), k.s));
    // I have moved a shot, and one of them has put it back, and what lies over it where they like: there is nothing to take back, and theirs stays (seed 512 of the sessions of five)
    let x = k.put(1, 50, "x");
    let theirs = |p: &mut Project| { k.shift(0, -50)(p); let id = p.seq(k.s).unwrap().video[1].clips[0].id; ed::move_clips(p, k.s, &[id], f(-50), 0, ed::PlaceMode::Overwrite, false, true).unwrap(); };
    let (before, after, now) = (k.with(&[&x]), k.with(&[&x, &k.shift(0, 50)]), k.with(&[&x, &k.shift(0, 50), &theirs]));
    for known in [true, false] {
        let [mut b, mut a, mut n] = [before.clone(), after.clone(), now.clone()];
        if !known {
            [&mut b, &mut a, &mut n].into_iter().for_each(went::forget)
        }
        assert_eq!(places(&merge3::merge_beside(&a, &n, &b).unwrap(), k.s), places(&now, k.s));
    }
    // my insert at the end, theirs behind it
    let insert = |p: &mut Project| drop(solid(p, k.s, 0, 400, 25, "i", ed::PlaceMode::Insert));
    let (after, now) = (k.with(&[&insert]), k.with(&[&insert, &k.put(0, 425, "x"), &k.mark(430, "n")]));
    let q = merge3::merge_beside(&after, &now, &k.p).unwrap();
    assert_eq!((at(&q, k.s, "i"), at(&q, k.s, "x"), at(&q, k.s, "n")), (String::new(), "V1 400+25".into(), "405".into()));
    // the same put there and not inserted: theirs stays
    let put = k.put(0, 400, "i");
    let (after, now) = (k.with(&[&put]), k.with(&[&put, &k.put(0, 425, "x"), &k.mark(430, "n")]));
    let q = merge3::merge_beside(&after, &now, &k.p).unwrap();
    assert_eq!((at(&q, k.s, "x"), at(&q, k.s, "n")), ("V1 425+25".into(), "430".into()));
}
/// The same clips, one after the other, with a title on V2 over each (t0 … t5, five frames into it).
fn tight() -> Film {
    let mut p = Project::default();
    let s = ed::new_sequence(&mut p, "Cut", R, 64, 36, 3, 1).unwrap();
    let c = (0..6).map(|i| solid(&mut p, s, 0, i * 25, 25, &format!("c{i}"), ed::PlaceMode::Overwrite)).collect();
    (0..6).for_each(|i| drop(solid(&mut p, s, 1, i * 25 + 5, 8, &format!("t{i}"), ed::PlaceMode::Overwrite)));
    let m = ed::add_marker(&mut p, s, Marker { t: f(60), name: "m".into(), ..Default::default() }).unwrap();
    let v = p.seq(s).unwrap().video.iter().map(|t| t.id).collect();
    Film { p, s, c, v, m }
}
/// **What lies over a shot that somebody takes elsewhere, with all that lies over it, goes with the shot**: what the other one has put over it too, also on a track where nothing else lies, and whichever is
/// taken back. A shot that a hand alone moves takes nothing along.
#[test]
fn what_lies_over_a_shot_goes_with_it() {
    let k = tight();
    let insert = |i: usize, to: i64| { let (s, id) = (k.s, k.c[i]); move |p: &mut Project| { let at = p.seq(s).unwrap().clip(id).unwrap().start; drop(ed::move_clips(p, s, &[id], f(to) - at, 0, ed::PlaceMode::Insert, false, true).unwrap()) } };
    let swap = |p: &mut Project| ed::swap_clips(p, k.s, k.c[2], k.c[3], true).unwrap();
    let cases: Vec<(&str, Box<dyn Fn(&mut Project) + '_>)> = vec![("to the front", Box::new(insert(4, 0))), ("behind the next", Box::new(insert(1, 50))), ("to the end", Box::new(insert(2, 150))), ("the last one farther away", Box::new(insert(5, 150))), ("two that change places", Box::new(swap)), ("out", Box::new(k.out(1, true)))];
    for (what, e) in &cases {
        for i in (0..6).filter(|i| *what != "out" || *i != 1) {
            // (with the titles on V2, without them, and where nothing else lies)
            let put = |p: &mut Project| { solid(p, k.s, 2, i * 25 + 15, 4, "x", ed::PlaceMode::Overwrite); ed::add_marker(p, k.s, Marker { t: f(i * 25 + 16), name: "n".into(), ..Default::default() }).unwrap(); };
            let put_then = |p: &mut Project| { let at = fr(p.seq(k.s).unwrap().clip(k.c[i as usize]).unwrap().start); solid(p, k.s, 2, at + 15, 4, "x", ed::PlaceMode::Overwrite); ed::add_marker(p, k.s, Marker { t: f(at + 16), name: "n".into(), ..Default::default() }).unwrap(); };
            let want = places(&k.with(&[&**e, &put_then]), k.s);
            let (a, b) = (k.with(&[&**e]), k.with(&[&put]));
            assert_eq!(places(&join(&k.p, &a, &b), k.s), want, "{what}: {i}");
            assert_eq!(places(&join(&k.p, &b, &a), k.s), want, "{what}: {i}, the other way round");
            // the first is taken back from under the second
            let q = merge3::merge_beside(&a, &k.with(&[&**e, &put_then]), &k.p).unwrap_or_else(|e| panic!("{what}: {i}: {e:?}"));
            assert_eq!(places(&q, k.s), places(&b, k.s), "{what}: {i}, taken back");
        }
    }
    // a shot that is out comes back: what lay over it on V3 did not move, and what lies behind that does, also what they have put there
    let put = |p: &mut Project, at: i64, name: &str| drop(solid(p, k.s, 2, at, 4, name, ed::PlaceMode::Overwrite));
    let w = |p: &mut Project| { put(p, 35, "w1"); put(p, 118, "w4") };
    let (before, after) = (k.with(&[&w]), k.with(&[&w, &k.out(1, true)]));
    let now = k.with(&[&w, &k.out(1, true), &|p: &mut Project| put(p, 65, "x")]);
    let q = merge3::merge_beside(&after, &now, &before).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(places(&q, k.s), places(&k.with(&[&w, &|p: &mut Project| put(p, 90, "x")]), k.s));
    // by a hand alone, to where nothing lies
    let (a, b) = (k.with(&[&k.shift(5, 100)]), k.with(&[&k.put(2, 130, "x")]));
    assert_eq!(at(&join(&k.p, &a, &b), k.s, "x"), "V3 130+25");
}
/// **What came of two says of both what they did**: whoever goes on from it, and takes back something from before, or has not seen it yet, has the right film.
#[test]
fn what_comes_of_two() {
    let k = film();
    let a = k.with(&[&k.out(1, true), &k.shift(3, 10)]);
    let b = k.with(&[&k.shift(4, -7), &k.mark(200, "n")]);
    let j = join(&k.p, &a, &b);
    assert_eq!(k.said(&j), "c3 10, c4 -7; A1 -25, M -25, V1 -25, V2 -25, V3 -25");
    assert_eq!(k.said(&join(&k.p, &b, &a)), k.said(&j));
    // the first one's move is taken back from under what came in
    let before = k.with(&[&k.out(1, true)]);
    let q = merge3::merge_beside(&a, &j, &before).unwrap();
    assert_eq!((places(&q, k.s), k.said(&q)), (places(&join(&k.p, &before, &b), k.s), k.said(&join(&k.p, &before, &b))));
    // the second one has gone on meanwhile, from what they had
    let more = { let mut p = b.clone(); k.put(2, 520, "x")(&mut p); k.shift(2, 3)(&mut p); p };
    let q = join(&b, &more, &j);
    assert_eq!((at(&q, k.s, "x"), at(&q, k.s, "c2"), at(&q, k.s, "n"), at(&q, k.s, "c4")), ("V3 495+25".into(), "V1 128+25".into(), "175".into(), "V1 268+25".into()));
    // both have done the same: once
    let j = join(&k.p, &k.with(&[&k.out(1, true)]), &k.with(&[&k.out(1, true), &k.shift(3, 10)]));
    assert_eq!(k.said(&j), "c3 10; A1 -25, M -25, V1 -25, V2 -25, V3 -25");
    // things that have the same ids in both are told apart
    let (c, d) = (k.with(&[&k.put(2, 520, "y"), &k.mark(5, "n")]), k.with(&[&k.put(1, 520, "x"), &|p: &mut Project| { let id = p.seq(k.s).unwrap().video[1].clips[0].id; ed::move_clips(p, k.s, &[id], f(3), 0, ed::PlaceMode::Overwrite, false, true).unwrap(); }]));
    assert_eq!((k.said(&join(&k.p, &c, &d)), k.said(&join(&k.p, &d, &c))), ("x 3; ".into(), "x 3; ".into()));
    // where one of them has it from a version before: it counts as the other one does
    let j = join(&k.p, &a, &by_older(&b));
    assert_eq!(k.said(&j), "c3 10, c4 -7; A1 -25, M -25, V1 -25, V2 -25, V3 -25");
}
/// **In a file**: a line of a timeline, which versions before 11 do not know; what something else has written counts from there.
#[test]
fn in_a_file() {
    let k = film();
    let p = k.with(&[&k.out(1, true), &k.shift(3, 10)]);
    let text = project_bytes(&p, None).unwrap();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let rel = v["sequences"][k.s.to_string()]["rel"].as_str().unwrap().to_string();
    assert!(rel.len() < 120, "{rel}");
    let q = project_from_str(&text, None).unwrap();
    assert!(!q.foreign.carries() && q.foreign.notes.is_empty(), "{:?}", q.foreign.notes);
    assert_eq!((k.said(&q), project_bytes(&q, None).unwrap() == text), (k.said(&p), true));
    // in memory it is no part of what a timeline is
    let value = serde_json::to_value(&p).unwrap();
    assert!(value["sequences"][k.s.to_string()].get("rel").is_none());
    // a version before has saved it: it counts from here, and two who read it can be compared
    let (o, o2) = (by_older(&p), by_older(&p));
    assert_eq!(k.said(&o), "; ");
    let moved = { let mut p = o2.clone(); k.shift(4, 5)(&mut p); p };
    assert_eq!(k.said(&moved), "c4 5; ");
    assert_eq!(k.said(&join(&o, &o, &through_a_file(&moved))), "c4 5; ");
    // (as it was read it is not written)
    assert!(!project_bytes(&o, None).unwrap().contains("\"rel\""));
    // something else has changed the file, and left the line as it was
    let mut w = v.clone();
    let clip = w["sequences"][k.s.to_string()]["video"][0]["clips"].as_array_mut().unwrap().last_mut().unwrap();
    clip["start"] = serde_json::json!(clip["start"].as_i64().unwrap() + f(50).0);
    assert_eq!(k.said(&project_from_str(&w.to_string(), None).unwrap()), "; ");
    // what nobody can read
    let begin = rel.split(' ').take(2).collect::<Vec<_>>().join(" ");
    let far = ["5:9223372036854775807f", "5:-9223372036854775808f", "5:9223372036854775807", "5:99999999999999999999", "1-18446744073709551615:1", "9-1:1", "/ / 1"].map(|w| format!("{begin} {w}"));
    for bad in ["", "x", "1 2 3", "zz zz 1:1", &rel.replace(':', "")].into_iter().chain(far.iter().map(String::as_str)) {
        let mut w = v.clone();
        w["sequences"][k.s.to_string()]["rel"] = bad.into();
        let q = project_from_str(&w.to_string(), None).unwrap();
        assert_eq!((k.said(&q), q.foreign.repairs().len()), ("; ".into(), 0), "{bad}");
    }
    let mut w = v.clone();
    w["sequences"][k.s.to_string()]["rel"] = serde_json::json!({"a": 1});
    assert_eq!(k.said(&project_from_str(&w.to_string(), None).unwrap()), "; ");
}
/// **Of steps long past**: states that are packed have it.
#[test]
fn of_steps_long_past() {
    let k = film();
    let d = Document::new(k.p.clone());
    d.set_undo_limits(UndoLimits { window: 0, packed: 0, block: 64, ..Default::default() });
    let n = 12;
    for i in 0..n {
        d.edit("move", "", |p| Ok(k.shift(3, 1)(p))).unwrap();
        if i == 5 {
            d.edit("out", "", |p| Ok(k.out(1, true)(p))).unwrap();
        }
    }
    let all = "A1 -25, M -25, V1 -25, V2 -25, V3 -25";
    for i in (0..n).rev() {
        let want = format!("c3 {}; {}", i + 1, if i >= 6 { all } else { "" });
        assert_eq!(k.said(&d.snapshot()), if i == 5 { format!("c3 6; {all}") } else { want });
        d.undo();
        if i == 5 {
            assert_eq!(k.said(&d.snapshot()), "c3 6; ");
            d.undo();
        }
    }
    assert_eq!(k.said(&d.snapshot()), "; ");
}
/// **It costs nothing to speak of.** Ten thousand clips: the line of a film in which a hand has moved every one of them is a hundredth of the file.
#[test]
fn the_file_is_not_larger() {
    let k = film();
    let mut p = k.p.clone();
    let mut q = (**p.seq(k.s).unwrap()).clone();
    q.video[0] = std::sync::Arc::new(Track { clips: (0..10_000).map(|i| std::sync::Arc::new(Clip { id: 1000 + i as Id, kind: ClipKind::Generator, generator: "solid".into(), name: format!("shot {i}"), start: f(i * 50), dur: f(25), ..Default::default() })).collect(), ..(*q.video[0]).clone() });
    p.next_id = 20_000;
    p.sequences.insert(k.s, std::sync::Arc::new(q));
    let all: Vec<Id> = (0..10_000).map(|i| 1000 + i).collect();
    let was = project_bytes(&p, None).unwrap().len();
    ed::move_clips(&mut p, k.s, &all, f(5), 0, ed::PlaceMode::Overwrite, false, true).unwrap();
    let text = project_bytes(&p, None).unwrap();
    println!("{was} bytes, then {}", text.len());
    assert!(text.len() - was < 200, "{was}, then {}", text.len());
    // (each by itself)
    let mut apart = p.clone();
    for (i, id) in all.iter().enumerate().filter(|x| x.0 % 2 == 0) {
        p.clip_mut(k.s, *id).unwrap().start += f(i as i64 % 20);
    }
    let d = Document::new(apart.clone());
    d.edit("apart", "", |q| Ok(*q = p.clone())).unwrap();
    apart = (*d.snapshot()).clone();
    let text = project_bytes(&apart, None).unwrap();
    println!("then {}", text.len());
    assert!(text.len() - was < was / 25, "{was}, then {}", text.len());
    let more = through_a_file(&apart);
    assert_eq!(went::said(more.seq(k.s).unwrap()), went::said(apart.seq(k.s).unwrap()));
    let more = through_a_file(&p);
    assert_eq!(went::said(more.seq(k.s).unwrap()), went::said(p.seq(k.s).unwrap()));
}
#[test]
fn both_have_moved_it() {
    let k = film();
    let (a, b) = (k.with(&[&k.shift(3, 10)]), k.with(&[&k.shift(3, 20)]));
    for (side, want) in [(Side::Ours, "c3 10; "), (Side::Theirs, "c3 20; ")] {
        let j = ways::join(&k.p, &a, &b, &|_| Some(side)).unwrap();
        assert_eq!(k.said(&j.p), want);
    }
    assert!(k.m != 0);
}
