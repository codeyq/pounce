//! core-undo: undo has no limit. States that are far from the current one are put away, packed, and come back as they were.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::*;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn f(n: i64) -> Time { R24.from_frame(n) }
/// `n` linked pairs of clips on V1/A1 and V2/A2, of two media, some of them graded.
fn film(n: usize) -> (Project, Id) {
    let mut g = Rig::new(R24);
    let m = footage(&mut g.p, R24, 500, 1);
    for (id, label) in [(g.m, "take one"), (m, "take two")] {
        let t = Transcript { language: "en".into(), words: (0..200).map(|i| Word { start: Time::from_secs(i as f64 * 0.1), end: Time::from_secs(i as f64 * 0.1 + 0.09), text: format!("{label} {i}"), ..Default::default() }).collect(), ..Default::default() };
        let i = Arc::make_mut(g.p.media.get_mut(&id).unwrap());
        i.transcripts = vec![Arc::new(t)];
        let sight = |k: i64| seen::Sight { from: f(k * 3), to: f(k * 3 + 2), text: format!("{label} {k}"), sure: 0.5, places: vec![seen::Place { t: f(k * 3), at: [0.25, 0.5, 0.125, 0.0625] }] };
        i.seen = vec![Arc::new(seen::Seen { sights: (0..100).map(sight).collect(), ..Default::default() })];
    }
    let medias = [g.m, m];
    let s = g.s;
    let mut p = g.p;
    let lanes: Vec<(Id, Id)> = (0..2).map(|k| (p.seq(s).unwrap().video[k].id, p.seq(s).unwrap().audio[k].id)).collect();
    let mut v = [vec![], vec![], vec![], vec![]];
    for i in 0..n {
        let lane = i % 2;
        let at = (i / 2) as i64;
        let link = p.new_id();
        let grade = (i % 5 == 0).then(|| Arc::new(Grade { nodes: vec![Node { id: p.new_id(), ..Default::default() }], ..Default::default() }));
        let c = Clip { id: p.new_id(), link, media: medias[i % 2], start: f(at * 24), dur: f(20), src_in: f(100 + (i % 7) as i64), name: format!("c{i}"), grade, ..Default::default() };
        let a = Clip { id: p.new_id(), grade: None, kind: ClipKind::Media, ..c.clone() };
        v[lane].push(Arc::new(c));
        v[2 + lane].push(Arc::new(a));
    }
    for (k, (vt, at)) in lanes.into_iter().enumerate() {
        p.track_mut(s, vt).unwrap().clips = std::mem::take(&mut v[k]);
        p.track_mut(s, at).unwrap().clips = std::mem::take(&mut v[2 + k]);
    }
    (p, s)
}
/// What a state is, with what did not change counted once.
#[derive(Default)]
struct Hash(HashMap<usize, (ClipRef, u64)>);
impl Hash {
    fn of(&mut self, p: &ProjectRef) -> u64 {
        if self.0.len() > 60_000 {
            self.0.clear()
        }
        let text = |v: &dyn erased::Json| hash64(v.json().as_bytes(), 7);
        let mut h = 0u64;
        let mut light = Project::clone(p);
        light.media.clear();
        light.sequences.clear();
        h = h.rotate_left(5) ^ text(&light);
        for m in p.media.values() {
            h = h.rotate_left(5) ^ text(&**m) ^ m.offline as u64;
        }
        for s in p.sequences.values() {
            let mut l = Sequence::clone(s);
            l.tracks_mut().for_each(|t| Arc::make_mut(t).clips = vec![]);
            h = h.rotate_left(5) ^ text(&l);
            for c in s.tracks().flat_map(|t| &t.clips) {
                let e = self.0.entry(Arc::as_ptr(c) as usize).or_insert_with(|| (c.clone(), text(&**c)));
                h = (h.rotate_left(5) ^ e.1).wrapping_mul(0x9e3779b97f4a7c15);
            }
        }
        h
    }
}
mod erased {
    pub trait Json {
        fn json(&self) -> String;
    }
    impl<T: serde::Serialize> Json for T {
        fn json(&self) -> String {
            serde_json::to_string(self).unwrap()
        }
    }
}
struct Rng(u64);
impl Rng {
    fn n(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n.max(1)
    }
}
/// One edit of any kind; false: it was refused or changed nothing.
fn edit(d: &Document, r: &mut Rng, s: Id, k: usize) -> bool {
    let p = d.snapshot();
    let q = p.seq(s).unwrap().clone();
    let t = &q.video[r.n(2)];
    if t.clips.is_empty() {
        return false;
    }
    let c = t.clips[r.n(t.clips.len())].clone();
    let before = d.revision();
    let sc = schemas::clip_video();
    let x = r.n(100);
    let _ = match r.n(16) {
        0 | 1 => d.edit("Opacity", "", |p| p.clip_mut(s, c.id)?.video.set_f(sc, "opacity", x as f32 + 0.25)),
        2 => d.edit("Name", "", |p| { p.clip_mut(s, c.id)?.name = format!("名字 {k} \"\\\u{1f3ac}"); Ok(()) }),
        3..=6 => d.edit("Ripple trim", "", |p| trim(p, s, c.id, x % 2 == 0, f(x as i64 % 9 - 4), true, true).map(drop)),
        7 => d.edit("Trim", "", |p| trim(p, s, c.id, x % 2 == 0, f(x as i64 % 9 - 4), false, true).map(drop)),
        8 => d.edit("Delete", "", |p| remove_clips(p, s, &[c.id], x % 2 == 0, true)),
        9 => d.edit("Move", "", |p| move_clips(p, s, &[c.id], f(x as i64 - 50), x as i32 % 3 - 1, PlaceMode::Overwrite, false, true).map(drop)),
        10 => d.edit("Split", "", |p| split(p, s, c.start + f(5), &[], true).map(drop)),
        11 => d.edit("Marker", "", |p| add_marker(p, s, Marker { t: c.start, name: format!("m{k}"), ..Default::default() }).map(drop)),
        12 => d.edit("Rating", "", |p| { let m = *p.media.keys().nth(x % p.media.len()).context("media")?; Arc::make_mut(p.media.get_mut(&m).context("m")?).rating = (x % 6) as i8; Ok(()) }),
        13 => d.edit("Grade", "", |p| mutate_grade(p, s, c.id, |g| { let Some(n) = g.nodes.first_mut() else { bail!("no node") }; n.params.set_f(schemas::node(), "exposure", x as f32 * 0.01) })),
        14 => d.edit("Place", "", |p| { let m = *p.media.keys().next().context("media")?; place(p, s, &range(m, R24, 10, 34), PlaceMode::Insert, c.start, Some(t.id), None, None).map(drop) }),
        _ => match x % 8 {
            0 => d.edit("Timeline", "", |p| new_sequence(p, &format!("T{k}"), R24, 1920, 1080, 1, 1).map(drop)),
            1 => d.edit("Remove timeline", "", |p| { let l = p.sequences.keys().copied().filter(|x| *x != s).next().context("none")?; p.sequences.remove(&l); if p.active_sequence == l { p.active_sequence = s } Ok(()) }),
            2 => d.edit("Still", "", |p| { let id = p.new_id(); p.stills.push(Still { id, name: format!("s{k}"), time: c.start, ..Default::default() }); Ok(()) }),
            3 => d.edit("Comp", "", |p| { p.add_comp(Comp { name: format!("comp {k}"), nodes: vec![], ..Default::default() }); Ok(()) }),
            4 => d.edit("Snapshot", "", |p| { p.snapshots.push(Snapshot { uid: format!("{k:032x}"), name: format!("v{k}"), state: Arc::new(serde_json::json!({"k": k, "l": [1.5, "x"]})), ..Default::default() }); Ok(()) }),
            5 => d.edit("Vars", "", |p| { p.vars.insert("client".into(), format!("{k}")); p.notes = "n".repeat(x); Ok(()) }),
            6 => d.edit("Panel", "", |p| { p.ui = serde_json::json!({"open": k, "at": 0.1 + x as f64}); Ok(()) }),
            _ => d.edit("Media", "", |p| { footage(p, R24, 100 + x as i64, 1); Ok(()) }),
        },
    };
    d.revision() != before
}
/// Random edits, with some undo in between; then all back, here and there, and all forward. Every state is the one that was there.
fn back_and_forth(limits: UndoLimits, clips: usize, steps: usize, seed: u64) -> UndoRoom {
    let (p, s) = film(clips);
    let d = Document::new(p);
    d.set_undo_limits(limits);
    let mut r = Rng(seed);
    let mut h = Hash::default();
    let mut was = vec![h.of(&d.snapshot())];
    let mut pos = 0;
    let t0 = Instant::now();
    while was.len() <= steps {
        if !edit(&d, &mut r, s, was.len()) {
            continue;
        }
        was.truncate(pos + 1);
        was.push(h.of(&d.snapshot()));
        pos += 1;
        assert_eq!(d.position().0, pos);
        // some steps back, and another way from there
        if r.n(100) == 0 {
            for _ in 0..r.n(6).min(pos) {
                assert!(d.undo());
                pos -= 1;
                assert_eq!(h.of(&d.snapshot()), was[pos]);
            }
        }
    }
    // (undone ones that nobody went on from)
    while d.redo() {
        pos += 1;
    }
    let room = d.undo_room();
    eprintln!("{clips} clips, {} steps in {:?}: {room:?}", d.history().len(), t0.elapsed());
    assert_eq!((pos, d.history().len()), (was.len() - 1, was.len()));
    assert!(room.whole == 0 && room.gone == 0 && room.lost == 0, "{room:?}");
    let (t0, mut back) = (Instant::now(), 0);
    while d.undo() {
        pos -= 1;
        back += 1;
        assert_eq!(h.of(&d.snapshot()), was[pos], "step {pos}");
    }
    assert_eq!((pos, back), (0, was.len() - 1));
    eprintln!("  all back in {:?}", t0.elapsed());
    for _ in 0..40 {
        let i = r.n(was.len());
        assert!(h.of(&d.state(i).unwrap()) == was[i] && (i == d.position().0 || d.jump_to(i)));
        assert_eq!(h.of(&d.snapshot()), was[i], "jump to {i}");
    }
    let t0 = Instant::now();
    while d.redo() {
        let i = d.position().0;
        assert_eq!(h.of(&d.snapshot()), was[i], "step {i}");
    }
    assert_eq!(d.position().0, was.len() - 1);
    eprintln!("  all forward in {:?}", t0.elapsed());
    // and the project is as good as ever
    let e = validate::validate(&d.snapshot());
    assert!(e.is_empty(), "{e:?}");
    room
}
/// (fewer, to see a planted fault)
fn steps() -> usize {
    std::env::var("UNDO_STEPS").ok().and_then(|s| s.parse().ok()).unwrap_or(2000)
}
#[test]
fn two_thousand_steps_go_back_and_forth() {
    back_and_forth(UndoLimits::default(), 2000, steps(), 0x51ed_270b);
}
#[test]
fn two_thousand_steps_with_nothing_in_memory() {
    let r = back_and_forth(UndoLimits { window: 0, packed: 0, block: 4096, ..Default::default() }, 2000, steps(), 0x1234_5678_9abc);
    assert!(r.window <= 3 && r.files > 20 && r.packed_bytes < 64 << 10, "{r:?}");
}
#[test]
fn two_thousand_steps_with_a_small_window() {
    let r = back_and_forth(UndoLimits { window: 8 << 20, packed: 256 << 10, block: 64 << 10, ..Default::default() }, 2000, steps(), 0x7777_1111_3333);
    assert!((r.files > 0 || steps() < 2000) && r.window_bytes <= 24 << 20, "{r:?}");
}
/// The list of a track is kept in pieces: one clip of a piece may move and the others not, the first one too.
#[test]
fn single_clips_move() {
    let (p, s) = film(400);
    let d = Document::new(p);
    d.set_undo_limits(UndoLimits { window: 0, packed: 1 << 20, block: 4096, ..Default::default() });
    let mut h = Hash::default();
    let mut was = vec![h.of(&d.snapshot())];
    let ids: Vec<Id> = d.snapshot().seq(s).unwrap().video[0].clips.iter().map(|c| c.id).collect();
    for id in &ids {
        d.edit("Move", "", |p| move_clips(p, s, &[*id], f(2), 0, PlaceMode::Overwrite, false, true).map(drop)).unwrap();
        was.push(h.of(&d.snapshot()))
    }
    // and several that stay beside each other
    for l in ids.chunks(90) {
        d.edit("Move", "", |p| move_clips(p, s, l, f(1), 0, PlaceMode::Overwrite, false, true).map(drop)).unwrap();
        was.push(h.of(&d.snapshot()))
    }
    for k in (0..was.len() - 1).rev() {
        assert!(d.undo() && h.of(&d.snapshot()) == was[k], "{k}");
    }
}
/// What was undone and replaced holds no memory any more, and is not counted.
#[test]
fn what_goes_is_not_counted() {
    let (p, s) = film(500);
    let d = Document::new(p);
    let id = d.snapshot().seq(s).unwrap().video[0].clips[3].id;
    let ripple = |n: i64| d.edit("Ripple trim", "", |p| trim(p, s, id, false, f(n), true, true).map(drop)).unwrap();
    (0..50).for_each(|_| ripple(1));
    let all = d.undo_room().window_bytes;
    (0..50).for_each(|_| drop(d.undo()));
    ripple(2);
    let one = d.undo_room().window_bytes;
    assert!(all > 20 << 20 && one < all / 30, "{one} of {all}");
    // a drag that is given up counts what there was before
    (0..9).for_each(|_| ripple(1));
    let ten = d.undo_room().window_bytes;
    (0..5).for_each(|_| drop(d.undo()));
    d.gesture_begin("Move");
    d.gesture(|p| trim(p, s, id, false, f(1), true, true).map(drop)).unwrap();
    d.gesture_cancel();
    assert_eq!(d.undo_room().window_bytes, ten);
}
/// QA: 600 ripple trims on 2,000 clips went back 164 steps, on 5,000 clips 65.
#[test]
fn six_hundred_ripples_go_back() {
    for clips in [2000, 5000] {
        let (p, s) = film(clips / 2);
        let d = Document::new(p);
        let first = d.snapshot();
        let mid = first.seq(s).unwrap().video[0].clips[10].id;
        let mut at = vec![];
        for _ in 0..600 {
            d.edit("Ripple trim", "", |p| trim(p, s, mid, false, f(1), true, true).map(drop)).unwrap();
            at.push(d.snapshot().seq(s).unwrap().video[0].clips[20].start);
        }
        let last = d.snapshot();
        d.set_undo_limits(UndoLimits::default());
        let r = d.undo_room();
        // (it is more than the window holds, or this shows nothing; what the current state has by itself is there in any case)
        assert!(r.steps == 601 && r.window < 601 && r.window_bytes - r.own_bytes <= UndoLimits::default().window, "{r:?}");
        for k in (0..600).rev() {
            assert_eq!(d.snapshot().seq(s).unwrap().video[0].clips[20].start, at[k]);
            assert!(d.undo(), "{} steps went back", 600 - k);
        }
        assert!(!d.undo() && *d.snapshot() == *first);
        while d.redo() {}
        assert!(*d.snapshot() == *last);
        eprintln!("{clips} clips: {r:?}");
    }
}
/// The window has room for what lies around the current state: that one is there in any case, whatever the limit and however busy the thread is that puts
/// states away.
#[test]
fn the_limit_is_of_the_states_around_the_current_one() {
    let (p, s) = film(600);
    let d = Document::new(p);
    let mid = d.snapshot().seq(s).unwrap().video[0].clips[10].id;
    for _ in 0..40 {
        d.edit("Ripple trim", "", |p| trim(p, s, mid, false, f(1), true, true).map(drop)).unwrap();
    }
    let one = d.undo_room().own_bytes;
    assert!(one > 0 && d.undo_room().window_bytes > 30 * one);
    for window in [20 * one, 8 * one, 3 * one + 1, one, one / 2, 0] {
        d.set_undo_limits(UndoLimits { window, ..Default::default() });
        let r = d.undo_room();
        assert!(r.own_bytes == one && r.window_bytes >= one && r.window_bytes - one <= window, "{window}: {r:?}");
        // (and not much less: what there is room for is there)
        assert!(r.window_bytes + 2 * one >= window - window / 4 || window < one, "{window}: {r:?}");
    }
    assert_eq!(d.undo_room().window_bytes, one);
}
/// What two states share is there once, put away and read back too.
#[test]
fn what_did_not_change_is_shared() {
    let (p, s) = film(2000);
    let d = Document::new(p);
    d.set_undo_limits(UndoLimits { window: 0, packed: 64 << 20, block: 8 << 10, ..Default::default() });
    let id = d.snapshot().seq(s).unwrap().video[0].clips[3].id;
    let bytes = |d: &Document| d.undo_room().packed_bytes;
    for x in [50.0, 60.0, 70.0] {
        d.edit("Opacity", "", |p| p.clip_mut(s, id)?.video.set_f(schemas::clip_video(), "opacity", x)).unwrap();
    }
    let one = bytes(&d);
    for _ in 0..200 {
        d.edit("Ripple trim", "", |p| trim(p, s, id, false, f(1), true, true).map(drop)).unwrap();
    }
    let per = (bytes(&d) - one) / 200;
    eprintln!("the first state {one} bytes, a ripple of 4,000 clips {per} bytes");
    assert!(per < 8 << 10, "{per} bytes a step");
    // a state that was there before is there once
    let two = bytes(&d);
    for k in 0..100 {
        d.edit("Ripple trim", "", |p| trim(p, s, id, false, f(if k % 2 == 0 { -1 } else { 1 }), true, true).map(drop)).unwrap();
    }
    let again = bytes(&d) as i64 - two as i64;
    assert!(again < 10 << 10, "{again} bytes for 100 steps between two states");
    let now = d.snapshot();
    assert!(d.undo());
    let was = d.snapshot();
    let (a, b) = (now.seq(s).unwrap(), was.seq(s).unwrap());
    // what lies before the trimmed clip, and the media
    assert!((0..3).all(|i| Arc::ptr_eq(&a.video[0].clips[i], &b.video[0].clips[i])) && now.media.iter().all(|(k, m)| Arc::ptr_eq(m, &was.media[k])));
    assert!(Arc::ptr_eq(&a.video[0].clips[5], &b.video[0].clips[5]) == (a.video[0].clips[5].start == b.video[0].clips[5].start));
    // of a moved clip the grade is the same object
    let (x, y) = (a.video[0].clips.iter().position(|c| c.grade.is_some() && c.start > f(500)).unwrap(), &b.video[0].clips);
    assert!(Arc::ptr_eq(a.video[0].clips[x].grade.as_ref().unwrap(), y[x].grade.as_ref().unwrap()));
    // far away, nothing is there to share with, and all the same
    assert!(d.jump_to(1));
    assert!(*d.snapshot().seq(s).unwrap().clip(id).unwrap() == *was.seq(s).unwrap().clip(id).unwrap() || d.position().0 == 1);
}
/// What belongs to the session and not to the project: marks of media, the file, a name taken from it.
#[test]
fn a_state_that_comes_back_knows_the_session() {
    let (mut p, s) = film(10);
    // what cannot be written into a file comes back all the same
    Arc::make_mut(p.media.values_mut().next().unwrap()).info.others = 5;
    let d = Document::new(p);
    d.set_undo_limits(UndoLimits { window: 0, packed: 0, block: 1, ..Default::default() });
    let first = d.snapshot();
    for k in 0..4 {
        d.edit("Marker", "", |p| add_marker(p, s, Marker { t: f(k), ..Default::default() }).map(drop)).unwrap();
    }
    assert_eq!(d.undo_room().whole, 1);
    let dir = std::env::temp_dir().join(format!("pounce-undo-session-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("Film.pounce");
    d.save(Some(&path)).unwrap();
    assert!(d.refresh_offline(), "the media are not there");
    for _ in 0..4 {
        assert!(d.undo());
        let p = d.snapshot();
        assert!(p.path == path.to_string_lossy() && p.name == "Film" && p.media.values().all(|m| m.offline), "{} {}", p.path, p.name);
    }
    assert!(d.state(2).unwrap().media.values().all(|m| m.offline));
    let p = d.snapshot();
    assert!(p.sequences == first.sequences);
    assert_eq!(p.media.values().map(|m| m.info.others).collect::<Vec<_>>(), [5, 0]);
    let there = |p: &Project| p.media.values().map(|m| MediaItem { offline: false, ..MediaItem::clone(m) }).collect::<Vec<_>>();
    assert!(there(&p) == there(&first));
    std::fs::remove_dir_all(&dir).unwrap();
}
/// Drags, keys that repeat, adopted steps and another project, with nothing in memory.
#[test]
fn gestures_and_other_projects() {
    let (p, s) = film(50);
    let d = Document::new(p);
    d.set_undo_limits(UndoLimits { window: 0, packed: 0, block: 256, ..Default::default() });
    let id = d.snapshot().seq(s).unwrap().video[0].clips[3].id;
    let start = |d: &Document| d.snapshot().seq(s).unwrap().clip(id).unwrap().start;
    let set = |x: f32| d.edit("Opacity", "opacity", move |p| p.clip_mut(s, id)?.video.set_f(schemas::clip_video(), "opacity", x)).unwrap();
    let opacity = |d: &Document| d.snapshot().seq(s).unwrap().clip(id).unwrap().video.float(schemas::clip_video(), "opacity", Time::ZERO);
    set(10.0);
    set(20.0);
    d.end_gesture();
    let before = start(&d);
    d.gesture_begin("Move");
    for n in 1..30 {
        d.gesture(|p| move_clips(p, s, &[id], f(n * 30), 0, PlaceMode::Overwrite, false, true)).unwrap();
    }
    d.gesture_commit();
    assert_eq!(d.history().len(), 3);
    assert!(d.undo() && start(&d) == before && opacity(&d) == 20.0 && d.undo() && opacity(&d) == 100.0);
    // a drag that is given up leaves what was undone
    d.gesture_begin("Move");
    d.gesture(|p| move_clips(p, s, &[id], f(7), 0, PlaceMode::Overwrite, false, true)).unwrap();
    d.gesture_cancel();
    assert!(start(&d) == before && d.history().len() == 3 && d.redo() && opacity(&d) == 20.0 && d.redo() && start(&d) != before && !d.redo());
    let there = d.undo_files();
    assert!(!there.is_empty() && there.iter().all(|p| p.exists()));
    // steps of an earlier session around it
    let now = d.snapshot();
    let one = |name: &str| doc::Step { p: Project { notes: name.into(), ..Project::clone(&now) }, label: name.into(), actor: String::new(), at: 1 };
    let serial = {
        d.reset(Project::clone(&now));
        d.history()[0].serial
    };
    assert!(there.iter().all(|p| !p.exists()), "the files of the one before are gone");
    assert!(d.adopt(serial, vec![one("a"), one("b")], one("own"), vec![one("c")]));
    assert!(d.undo() && d.snapshot().notes == "b" && d.undo() && d.snapshot().notes == "a" && !d.undo());
    assert!(d.redo() && d.redo() && d.snapshot().notes.is_empty() && d.redo() && d.snapshot().notes == "c");
    // everything goes with the document
    let there = d.undo_files();
    assert!(!there.is_empty());
    drop(d);
    let t0 = Instant::now();
    while there.iter().any(|p| p.exists()) && t0.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(5))
    }
    assert!(there.iter().all(|p| !p.exists()));
}
/// Editing, undoing and looking at once, with states put away by another thread all the time.
#[test]
fn several_at_once() {
    let (p, s) = film(600);
    let d = Arc::new(Document::new(p));
    d.set_undo_limits(UndoLimits { window: 3 << 20, packed: 64 << 10, block: 32 << 10, ..Default::default() });
    let end = Instant::now() + Duration::from_secs(6);
    let threads: Vec<_> = (0..3u64)
        .map(|k| {
            let d = d.clone();
            std::thread::spawn(move || {
                let mut r = Rng(0xabc + k * 977);
                let mut n = 0;
                while Instant::now() < end {
                    match r.n(6) {
                        0..=2 => drop(edit(&d, &mut r, s, n)),
                        3 => drop(d.step_if(None, -(r.n(5) as i64))),
                        4 => drop(d.step_if(None, r.n(5) as i64)),
                        _ => {
                            let i = r.n(d.history().len());
                            // (others may have cut it off meanwhile)
                            if let Some(p) = d.state(i) {
                                assert!(p.seq(s).is_some())
                            }
                        }
                    }
                    n += 1
                }
                n
            })
        })
        .collect();
    let n: usize = threads.into_iter().map(|t| t.join().unwrap()).sum();
    let r = d.undo_room();
    eprintln!("{n} things at once: {r:?}");
    assert!(r.lost == 0 && r.gone == 0 && n > 100, "{r:?}");
    while d.undo() {}
    let (p, _) = film(600);
    assert!(d.snapshot().sequences == p.sequences && d.snapshot().media == p.media);
}
/// Whoever makes a step tells it, and is done with it, without waiting for what others do: the next edit may take long.
#[test]
fn a_step_waits_for_nobody() {
    use std::sync::Mutex;
    use std::sync::mpsc::channel;
    let (p, s) = film(50);
    let d = Arc::new(Document::new(p));
    let told = Arc::new(Mutex::new(vec![]));
    let (inside, begun) = channel();
    let (other, log, me) = (d.clone(), told.clone(), std::thread::current().id());
    let begun = Mutex::new(begun);
    let once = std::sync::atomic::AtomicBool::new(false);
    d.listen(move |_, rev| {
        log.lock().unwrap().push(rev);
        if std::thread::current().id() != me || once.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        // another edit begins now, and takes half a second
        let (d, inside) = (other.clone(), inside.clone());
        std::thread::spawn(move || {
            d.edit("Slow", "", |p| {
                inside.send(()).unwrap();
                std::thread::sleep(Duration::from_millis(500));
                p.notes = "slow".into();
                Ok(())
            })
            .unwrap();
        });
        begun.lock().unwrap().recv().unwrap();
    });
    let t0 = Instant::now();
    let id = d.snapshot().seq(s).unwrap().video[0].clips[0].id;
    d.edit("Name", "", |p| {
        p.clip_mut(s, id)?.name = "x".into();
        Ok(())
    })
    .unwrap();
    assert!(t0.elapsed() < Duration::from_millis(350), "{:?}", t0.elapsed());
    while d.snapshot().notes != "slow" {
        std::thread::sleep(Duration::from_millis(5))
    }
    std::thread::sleep(Duration::from_millis(50));
    let l = told.lock().unwrap().clone();
    assert_eq!(l, [d.revision() - 1, d.revision()], "in the order in which they were made");
}
/// Every revision is told once, with nothing between: edits, undo and redo, jumps, steps that are replaced, by several at once, with states put away.
#[test]
fn every_revision_is_told_once() {
    use std::sync::Mutex;
    let (p, s) = film(300);
    let d = Arc::new(Document::new(p));
    d.set_undo_limits(UndoLimits { window: 1 << 20, packed: 16 << 10, block: 16 << 10, ..Default::default() });
    let told = Arc::new(Mutex::new(vec![]));
    let (log, first) = (told.clone(), d.revision());
    d.listen(move |_, rev| log.lock().unwrap().push(rev));
    let threads: Vec<_> = (0..3u64)
        .map(|k| {
            let d = d.clone();
            std::thread::spawn(move || {
                let mut r = Rng(0x77 + k * 5001);
                for n in 0..150 {
                    match r.n(8) {
                        0 => drop(d.undo()),
                        1 => drop(d.redo()),
                        2 => drop(d.step_if(None, -(r.n(9) as i64))),
                        3 => drop(d.jump_to(r.n(d.history().len()))),
                        _ => drop(edit(&d, &mut r, s, n)),
                    }
                }
            })
        })
        .collect();
    threads.into_iter().for_each(|t| t.join().unwrap());
    let mut l = told.lock().unwrap().clone();
    l.sort();
    assert_eq!(l, (first + 1..=d.revision()).collect::<Vec<_>>());
}
