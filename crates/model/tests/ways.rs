//! Two states that went their own ways come together: what one of them changed is there, in whatever order they are named; what both changed is listed, all of it and
//! nothing else, and is as somebody decided.
use pn_base::*;
use pn_model::edit as ed;
use pn_model::merge3::{Conflict, Side};
use pn_model::ways::{self, Joined, join};
use pn_model::*;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const R: FrameRate = FrameRate::new(25, 1);
struct Rng(u64);
impl Rng {
    fn next(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) % n
    }
}
fn solid(p: &mut Project, s: Id, track: &str, at: f64, secs: f64) -> Id {
    let spec = ed::SourceSpec { kind: ClipKind::Generator, generator: "solid".into(), src_out: Some(Time::from_secs(secs)), src_in: Some(Time::ZERO), ..Default::default() };
    let q = p.seq(s).unwrap();
    let t = q.tracks().find(|t| q.track_label(t.id) == track).unwrap().id;
    ed::place(p, s, &spec, ed::PlaceMode::Overwrite, Time::from_secs(at), Some(t), None, None).unwrap().video[0]
}
/// Twelve clips on V1, two empty tracks above, six media in two bins, a marker.
fn film() -> (Project, Id) {
    let mut p = Project { uuid: "0123456789abcdef0123456789abcdef".into(), ..Default::default() };
    let s = ed::new_sequence(&mut p, "A", R, 64, 64, 3, 1).unwrap();
    for i in 0..12 {
        solid(&mut p, s, "V1", 4.0 * i as f64, 2.0);
    }
    for i in 0..6 {
        let b = p.new_id();
        p.bins.push(Bin { id: b, name: format!("bin {i}"), ..Default::default() });
        let n = format!("m{i}.mov");
        p.add_media(MediaItem { path: format!("/m/{n}"), name: n, bin: b, info: MediaInfo { duration: Time::SECOND * 100, fingerprint: 77 + i, video: vec![VideoStream { width: 64, height: 64, rate: R, frames: 2500, duration: Time::SECOND * 100, ..Default::default() }], ..Default::default() }, ..Default::default() });
    }
    ed::add_marker(&mut p, s, Marker { t: Time::SECOND, name: "m".into(), ..Default::default() }).unwrap();
    (p.begun(), s)
}
/// All that a project says, by what it is said of: (object, member).
type Flat = BTreeMap<(String, String), String>;
fn flat(p: &Project) -> Flat {
    fn walk(o: &str, path: &str, v: &Value, out: &mut Flat) {
        match v {
            Value::Object(m) if !m.is_empty() => {
                for (k, v) in m {
                    // (times of clips and keyframes are one value)
                    let k = if path.is_empty() { k.clone() } else { format!("{path}.{k}") };
                    walk(o, &k, v, out)
                }
            }
            Value::Array(l) if path.ends_with("keywords") => l.iter().for_each(|x| drop(out.insert((o.into(), format!("{path}.{x}")), "1".into()))),
            Value::Array(l) if !l.is_empty() && l.iter().all(|x| x.get("id").is_some()) => {
                for x in l {
                    walk(o, &format!("{path}.{}", x["id"]), x, out)
                }
            }
            v => drop(out.insert((o.into(), path.into()), v.to_string())),
        }
    }
    let mut out = Flat::new();
    let of = |v: &dyn Fn() -> Value, o: String, out: &mut Flat| walk(&o, "", &v(), out);
    for m in p.media.values() {
        of(&|| serde_json::to_value(&**m).unwrap(), format!("media:{}", m.id), &mut out)
    }
    for s in p.sequences.values() {
        let bare = Sequence { video: vec![], audio: vec![], subs: vec![], ..(**s).clone() };
        of(&|| serde_json::to_value(&bare).unwrap(), format!("timeline:{}", s.id), &mut out);
        for t in s.tracks() {
            let bare = Track { clips: vec![], ..(**t).clone() };
            of(&|| serde_json::to_value(&bare).unwrap(), format!("track:{}", t.id), &mut out);
            for c in &t.clips {
                of(&|| serde_json::to_value(&**c).unwrap(), format!("clip:{}", c.id), &mut out);
                out.insert((format!("clip:{}", c.id), "track".into()), t.id.to_string());
            }
        }
    }
    let mut v = serde_json::to_value(Project { media: Default::default(), sequences: Default::default(), ..p.clone() }).unwrap();
    for k in ["next_id", "origins", "ui", "active_sequence", "uuid", "media", "sequences"] {
        v.as_object_mut().unwrap().remove(k);
    }
    walk("project", "", &v, &mut out);
    out
}
fn objects(f: &Flat) -> BTreeSet<&str> {
    f.keys().map(|k| k.0.as_str()).collect()
}
/// What both changed, each otherwise: by the definition, from what the three say.
fn both(base: &Project, a: &Flat, b: &Flat) -> Vec<(String, String)> {
    // (numbers that were given since are two things)
    let since = |k: &(String, String)| k.0.rsplit(':').next().unwrap().parse::<Id>().is_ok_and(|n| n >= base.next_id) || k.1.split('.').any(|x| x.parse::<Id>().is_ok_and(|n| n >= base.next_id));
    let base = &flat(base);
    let keys: BTreeSet<&(String, String)> = base.keys().chain(a.keys()).chain(b.keys()).filter(|k| !since(k)).collect();
    let (oa, ob) = (objects(a), objects(b));
    let mut out = vec![];
    for k in keys {
        let (x, y, z) = (base.get(k), a.get(k), b.get(k));
        // (an object that is not there any more is one thing)
        let gone = |o: &BTreeSet<&str>| base.keys().any(|q| q.0 == k.0) && !o.contains(k.0.as_str());
        match (gone(&oa), gone(&ob)) {
            (true, true) => {}
            (true, false) if z != x => out.push((k.0.clone(), String::new())),
            (false, true) if y != x => out.push((k.0.clone(), String::new())),
            (false, false) if y != x && z != x && y != z => out.push(k.clone()),
            _ => {}
        }
    }
    out.dedup();
    out
}
fn listed(c: &Conflict, of: &(String, String)) -> bool {
    c.object == of.0 && (of.1.is_empty() || c.field.is_empty() || of.1.starts_with(&c.field) || c.field.starts_with(&of.1))
}
/// One edit of a side (0 or 1), and what it says it did.
fn edit(d: &Document, s: Id, side: u64, n: u64, r: &mut Rng, alone: bool) {
    let p = d.snapshot();
    let q = p.seq(s).unwrap().clone();
    // alone: each works on its own half
    let pick = |r: &mut Rng, k: usize| -> usize {
        if alone { (k / 2) * side as usize + r.next(k as u64 / 2) as usize } else { r.next(k as u64) as usize }
    };
    let media: Vec<Id> = p.media.keys().copied().collect();
    let label = format!("{side}-{n}");
    let what = r.next(13);
    let (c, m) = (Some(first_of(pick(r, 12))).filter(|c| q.clip(*c).is_some()), media[pick(r, 6)]);
    let v = r.next(90) as f32 + 1.0;
    d.edit("e", "", |p| {
        match what {
            0 => if let Some(c) = c { p.clip_mut(s, c)?.video.set_f(schemas::clip_video(), "opacity", v)? },
            1 => if let Some(c) = c { p.clip_mut(s, c)?.video.set_f(schemas::clip_video(), "rotation", v)? },
            2 => if let Some(c) = c { p.clip_mut(s, c)?.name = label.clone() },
            3 => if let Some(c) = c.filter(|_| v < 30.0) { ed::remove_clips(p, s, &[c], false, true)? },
            4 => drop(solid(p, s, if side == 0 { "V2" } else { "V3" }, 1000.0 + 10.0 * n as f64, 2.0)),
            5 => drop(ed::add_marker(p, s, Marker { t: Time::SECOND * (n as i64 + 2), name: label.clone(), ..Default::default() })?),
            6 => p.media_mut(m)?.keywords.push(label.clone()),
            7 => p.media_mut(m)?.notes = label.clone(),
            8 => {
                let id = p.new_id();
                p.bins.push(Bin { id, name: label.clone(), ..Default::default() });
                p.media_mut(m)?.bin = id
            }
            9 => if !alone || side == 0 { p.seq_mut(s)?.name = label.clone() } else { p.notes = label.clone() },
            10 => if let Some(c) = c { let at = p.seq(s).unwrap().clip(c).unwrap().start; ed::move_clips(p, s, &[c], Time::from_secs(2000.0 + 1000.0 * side as f64 + 10.0 * n as f64) - at, 0, ed::PlaceMode::Overwrite, false, true)?; },
            11 => drop(ed::new_sequence(p, &label, R, 64, 64, 1, 1)?),
            _ => if let Some(c) = c { ed::add_node(p, s, c, NodeType::Corrector, 0, false, false)?; },
        }
        Ok(())
    })
    .unwrap_or_else(|e| panic!("{what}: {e:#}"));
}
/// The numbers of the twelve clips of `film` are the first ones of V1.
fn first_of(i: usize) -> Id {
    thread_local!(static IDS: std::cell::RefCell<Vec<Id>> = const { std::cell::RefCell::new(vec![]) });
    IDS.with(|v| {
        let mut v = v.borrow_mut();
        if v.is_empty() {
            let (q, s) = film();
            *v = q.seq(s).unwrap().video[0].clips.iter().map(|c| c.id).collect();
        }
        v[i]
    })
}
fn none(_: &Conflict) -> Option<Side> {
    None
}
fn two(base: &Project, s: Id, r: &mut Rng, n: u64, alone: bool) -> (ProjectRef, ProjectRef) {
    let docs = [Document::new(base.clone()), Document::new(base.clone())];
    for k in 0..n {
        for (side, d) in docs.iter().enumerate() {
            edit(d, s, side as u64, k, r, alone);
            // numbers that are given again
            if r.next(6) == 0 {
                d.undo();
            }
        }
    }
    (docs[0].snapshot(), docs[1].snapshot())
}
fn same(x: &Project, y: &Project) -> Result<(), String> {
    let (f, g) = (flat(x), flat(&ways::in_numbers_of(x, y)));
    match f.iter().find(|(k, v)| g.get(k) != Some(v)).map(|(k, v)| (k, v, g.get(k))).or_else(|| g.iter().find(|(k, _)| !f.contains_key(k)).map(|(k, v)| (k, v, None))) {
        Some(x) => Err(format!("{x:?}")),
        None => Ok(()),
    }
}
#[test]
fn edits_that_do_not_meet_commute() {
    let (base, s) = film();
    let mut r = Rng(3);
    for round in 0..120 {
        let (a, b) = two(&base, s, &mut r, 10, true);
        let (fa, fb, f0) = (flat(&a), flat(&b), flat(&base));
        assert!(both(&base, &fa, &fb).is_empty(), "{round}: {:?}", both(&base, &fa, &fb));
        let ab = join(&base, &a, &b, &none).unwrap();
        let ba = join(&base, &b, &a, &none).unwrap();
        assert!(ab.open.is_empty() && ba.open.is_empty() && ab.mended.is_empty(), "{round}: {:?} {:?}", ab.open, ab.mended);
        for j in [&ab, &ba] {
            assert_eq!(validate::validate(&j.p), Vec::<String>::new(), "{round}");
        }
        same(&ab.p, &ba.p).unwrap_or_else(|e| panic!("{round}: in the other order: {e}"));
        // everything that one of them says otherwise than the base
        all_of(&a, &ab, &f0, round);
        all_of(&b, &ab, &f0, round);
    }
}
/// What a side changed is in what came out.
fn all_of(side: &Project, j: &Joined, f0: &Flat, round: usize) {
    let (out, fs) = (flat(&j.p), flat(&ways::in_numbers_of(&j.p, side)));
    for (k, v) in &fs {
        if f0.get(k) != Some(v) {
            assert_eq!(out.get(k), Some(v), "{round}: {k:?}");
        }
    }
    for k in f0.keys().filter(|k| !fs.contains_key(*k)) {
        assert_eq!(out.get(k), None, "{round}: {k:?} is gone there");
    }
}
#[test]
fn every_true_conflict_is_listed_and_nothing_else() {
    let (base, s) = film();
    let mut r = Rng(5);
    let (mut met, mut clean) = (0, 0);
    for round in 0..300 {
        let n = 1 + r.next(12);
        let (a, b) = two(&base, s, &mut r, n, false);
        let j = join(&base, &a, &b, &none).unwrap();
        let want = both(&base, &flat(&a), &flat(&ways::in_numbers_of(&j.p, &b)));
        for w in &want {
            assert!(j.open.iter().any(|c| listed(c, w)), "{round}: not listed: {w:?}: {:?}", j.open);
        }
        for c in &j.open {
            assert!(want.iter().any(|w| listed(c, w)), "{round}: no conflict: {c:?}; {want:?}");
        }
        if want.is_empty() { clean += 1 } else { met += 1 }
        // decided: each as somebody says, and what comes out is sound
        for side in [Side::Ours, Side::Theirs] {
            let k = join(&base, &a, &b, &|_| Some(side)).unwrap();
            assert!(k.open.is_empty(), "{round}: {:?}", k.open);
            assert_eq!(validate::validate(&k.p), Vec::<String>::new(), "{round}");
            let from = if side == Side::Ours { &a } else { &b };
            let (x, y) = (flat(&ways::in_numbers_of(from, &k.p)), flat(from));
            for w in want.iter().filter(|w| !w.1.is_empty()) {
                assert_eq!(x.get(w), y.get(w), "{round} {side:?}: {w:?}");
            }
            // (mirrored it is the same)
            let m = join(&base, &b, &a, &|_| Some(if side == Side::Ours { Side::Theirs } else { Side::Ours })).unwrap();
            same(&k.p, &m.p).unwrap_or_else(|e| panic!("{round} {side:?}: in the other order: {e}"));
        }
    }
    assert!(met > 50 && clean > 20, "{met} {clean}");
}
#[test]
fn one_by_one() {
    let (base, s) = film();
    let c = base.seq(s).unwrap().video[0].clips[3].id;
    let (a, b) = (Document::new(base.clone()), Document::new(base.clone()));
    let set = |d: &Document, k: &'static str, v: f32| d.edit("e", "", |p| p.clip_mut(s, c)?.video.set_f(schemas::clip_video(), k, v)).unwrap();
    set(&a, "opacity", 10.0);
    set(&a, "rotation", 11.0);
    set(&b, "opacity", 20.0);
    set(&b, "rotation", 21.0);
    let j = join(&base, &a.snapshot(), &b.snapshot(), &none).unwrap();
    assert_eq!(j.open.len(), 2, "{:?}", j.open);
    // one field of one, the other of the other
    let j = join(&base, &a.snapshot(), &b.snapshot(), &|c| Some(if c.field.contains("rotation") { Side::Theirs } else { Side::Ours })).unwrap();
    let x = j.p.seq(s).unwrap().clip(c).unwrap().clone();
    let get = |k: &str| x.video.float(schemas::clip_video(), k, Time::ZERO);
    assert_eq!((get("opacity"), get("rotation"), j.settled.len()), (10.0, 21.0, 2));
}
/// Clips at one place: who keeps it is decided, and the other one is not lost.
#[test]
fn over_each_other() {
    let (base, s) = film();
    let (a, b) = (Document::new(base.clone()), Document::new(base.clone()));
    let put = |d: &Document, at: f64| d.edit("p", "", |p| Ok(solid(p, s, "V2", at, 4.0))).unwrap();
    let x = put(&a, 100.0);
    put(&a, 110.0);
    put(&b, 102.0);
    put(&b, 108.0);
    let y = put(&b, 120.0);
    assert!(x != 0 && y != 0);
    let (p, q) = (a.snapshot(), b.snapshot());
    let j = join(&base, &p, &q, &none).unwrap();
    assert_eq!(j.open.len(), 2, "{:?}", j.open);
    assert!(j.open.iter().all(|c| c.field == "start" && c.text.contains("would lie over")));
    for side in [Side::Ours, Side::Theirs] {
        let j = join(&base, &p, &q, &|_| Some(side)).unwrap();
        assert_eq!(validate::validate(&j.p), Vec::<String>::new());
        let at = |p: &Project| { let mut v: Vec<i64> = p.seq(s).unwrap().video.iter().flat_map(|t| &t.clips).map(|c| c.start.0).collect(); v.sort(); v };
        let mut want = at(&p);
        want.extend(at(&q).into_iter().filter(|t| *t >= Time::from_secs(100.0).0));
        want.sort();
        assert_eq!(at(&j.p), want, "{side:?}: every clip is there, at its time");
        // whose stay on V2
        let on: Vec<f64> = j.p.seq(s).unwrap().video[1].clips.iter().map(|c| c.start.secs()).collect();
        assert_eq!(on, if side == Side::Ours { vec![100.0, 110.0, 120.0] } else { vec![102.0, 108.0, 120.0] });
    }
}
/// What both moved along with what lies before it; and what both took to another place.
#[test]
fn moved_along_and_moved() {
    let (base, s) = film();
    let ids: Vec<Id> = base.seq(s).unwrap().video[0].clips.iter().map(|c| c.id).collect();
    let at = |p: &Project, c: Id| p.seq(s).unwrap().clip(c).map(|c| c.start.secs());
    let d = || Document::new(base.clone());
    let trim = |d: &Document, c: Id, f: i64| d.edit("t", "", |p| ed::trim(p, s, c, false, R.from_frame(f), true, true)).unwrap();
    let (a, b) = (d(), d());
    trim(&a, ids[0], -25);
    trim(&b, ids[4], -10);
    let j = join(&base, &a.snapshot(), &b.snapshot(), &none).unwrap();
    assert!(j.open.is_empty(), "{:?}", j.open);
    assert_eq!((at(&j.p, ids[2]), at(&j.p, ids[6]), at(&j.p, ids[11])), (Some(7.0), Some(24.0 - 1.0 - 0.4), Some(44.0 - 1.0 - 0.4)));
    // of the last one
    let (a, b) = (d(), d());
    trim(&a, ids[10], -25);
    a.edit("x", "", |p| ed::remove_clips(p, s, &[ids[9]], true, true)).unwrap();
    trim(&b, ids[0], -25);
    let j = join(&base, &a.snapshot(), &b.snapshot(), &none).unwrap();
    assert!(j.open.is_empty(), "{:?}", j.open);
    // one clip, to two places
    for k in [3, 11] {
        let (a, b) = (d(), d());
        let go = |d: &Document, t: f64| d.edit("m", "", |p| { ed::move_clips(p, s, &[ids[k]], Time::from_secs(t), 0, ed::PlaceMode::Overwrite, false, true).map(drop) }).unwrap();
        go(&a, 200.0);
        go(&b, 300.0);
        let j = join(&base, &a.snapshot(), &b.snapshot(), &none).unwrap();
        assert!(j.open.iter().any(|c| c.object == format!("clip:{}", ids[k]) && c.field == "start"), "{k}: {:?}", j.open);
        let j = join(&base, &a.snapshot(), &b.snapshot(), &|_| Some(Side::Theirs)).unwrap();
        assert_eq!(at(&j.p, ids[k]), Some(4.0 * k as f64 + 300.0));
    }
}
/// Deleted by one, used anew by the other.
#[test]
fn what_is_deleted_there_and_used_here() {
    let (base, s) = film();
    let m = *base.media.keys().next().unwrap();
    let inner = { let d = Document::new(base.clone()); d.edit("n", "", |p| ed::new_sequence(p, "inner", R, 64, 64, 1, 1)).unwrap(); d.snapshot() };
    let q = *inner.sequences.keys().last().unwrap();
    for (what, id) in [("media", m), ("timeline", q)] {
        let (a, b) = (Document::new((*inner).clone()), Document::new((*inner).clone()));
        a.edit("away", "", |p| { if what == "media" { p.media.remove(&id); } else { p.sequences.remove(&id); } Ok(()) }).unwrap();
        let k = b.edit("use", "", |p| {
            let spec = match what {
                "media" => ed::SourceSpec { media: id, src_in: Some(Time::ZERO), src_out: Some(Time::SECOND), ..Default::default() },
                _ => {
                    solid(p, id, "V1", 0.0, 2.0);
                    ed::SourceSpec { kind: ClipKind::Compound, sequence: id, ..Default::default() }
                }
            };
            let t = p.seq(s).unwrap().video[1].id;
            Ok(ed::place(p, s, &spec, ed::PlaceMode::Overwrite, Time::SECOND * 500, Some(t), None, None)?.video[0])
        }).unwrap();
        for (x, y, order) in [(&a, &b, "ab"), (&b, &a, "ba")] {
            let (x, y) = (x.snapshot(), y.snapshot());
            let j = join(&inner, &x, &y, &none).unwrap();
            assert!(j.open.iter().any(|c| c.object == format!("{what}:{id}") && c.field.is_empty()), "{what} {order}: {:?}", j.open);
            let deletes = if order == "ab" { Side::Ours } else { Side::Theirs };
            for side in [Side::Ours, Side::Theirs] {
                let j = join(&inner, &x, &y, &|_| Some(side)).unwrap();
                assert_eq!(validate::validate(&j.p), Vec::<String>::new(), "{what} {order} {side:?}");
                let there = j.p.media.contains_key(&id) || j.p.sequences.contains_key(&id);
                let n = j.p.seq(s).unwrap().video[1].clips.len();
                assert_eq!((there, n), if side == deletes { (false, 0) } else { (true, 1) }, "{what} {order} {side:?} {k}");
            }
        }
    }
}
/// What is a matte of a medium, or sound that was recorded with it, is used by it.
#[test]
fn what_is_deleted_there_and_goes_with_a_medium_here() {
    let (base, _) = film();
    let (m, n) = { let mut k = base.media.keys().copied(); (k.next().unwrap(), k.next().unwrap()) };
    for what in ["matte", "sound"] {
        let (a, b) = (Document::new(base.clone()), Document::new(base.clone()));
        a.edit("away", "", |p| { p.media.remove(&m); Ok(()) }).unwrap();
        b.edit("use", "", |p| {
            let x = p.media_mut(n)?;
            match what {
                "matte" => x.mattes.push(mattes::Attached { media: m, ..Default::default() }),
                _ => x.synced.push(SyncedSound { media: m, ..Default::default() }),
            }
            Ok(())
        }).unwrap();
        let goes = |p: &Project| p.media[&n].mattes.len() + p.media[&n].synced.len();
        for (x, y, deletes) in [(&a, &b, Side::Ours), (&b, &a, Side::Theirs)] {
            let (x, y) = (x.snapshot(), y.snapshot());
            let j = join(&base, &x, &y, &none).unwrap();
            assert!(j.open.iter().any(|c| c.object == format!("media:{m}") && c.text.contains(&format!("media:{n}"))), "{what}: {:?}", j.open);
            for side in [Side::Ours, Side::Theirs] {
                let j = join(&base, &x, &y, &|_| Some(side)).unwrap();
                assert_eq!((j.p.media.contains_key(&m), goes(&j.p)), if side == deletes { (false, 0) } else { (true, 1) }, "{what} {side:?}");
                assert_eq!(validate::validate(&j.p), Vec::<String>::new());
            }
        }
    }
}
/// Again and again: what came once is known, whatever its number is here.
#[test]
fn again_and_again() {
    let (base, s) = film();
    let mut r = Rng(9);
    for round in 0..30 {
        let (a, b) = (Document::new(base.clone()), Document::new(base.clone()));
        let mut common = base.clone();
        for step in 0..5 {
            for k in 0..4 {
                edit(&a, s, 0, step * 10 + k, &mut r, true);
                edit(&b, s, 1, step * 10 + k, &mut r, true);
            }
            let there = b.snapshot();
            let j = join(&common, &a.snapshot(), &there, &none).unwrap_or_else(|e| panic!("{round} {step}: {e:#}"));
            assert!(j.open.is_empty(), "{round} {step}: {:?}", j.open);
            a.edit("merge", "", |p| { *p = j.p.clone(); Ok(()) }).unwrap();
            // (a knows all of b now, b nothing of a)
            common = (*there).clone();
            let names = |p: &Project| -> Vec<String> { let mut v: Vec<String> = p.bins.iter().map(|b| b.name.clone()).chain(p.sequences.values().map(|s| s.name.clone())).chain(p.seq(s).unwrap().markers.iter().map(|m| m.name.clone())).filter(|n| n.starts_with("1-")).collect(); v.sort(); v };
            assert_eq!(names(&a.snapshot()), names(&there), "{round} {step}: all of it, once");
            let n = |p: &Project| p.sequences.len() + p.bins.len() + p.seq(s).unwrap().tracks().map(|t| t.clips.len()).sum::<usize>() + p.seq(s).unwrap().markers.len();
            let twice = join(&common, &a.snapshot(), &there, &none).unwrap();
            assert_eq!((n(&twice.p), twice.open.len()), (n(&a.snapshot()), 0), "{round} {step}: nothing comes twice");
        }
    }
}
/// What has nothing to do with each other is refused.
#[test]
fn no_common_state() {
    let (base, s) = film();
    let (other, _) = film();
    let d = Document::new(base.clone());
    edit(&d, s, 0, 1, &mut Rng(1), true);
    assert!(join(&other, &d.snapshot(), &base, &none).unwrap_err().to_string().contains("does not come from"));
    assert!(join(&base, &d.snapshot(), &other, &none).unwrap_err().to_string().contains("does not come from"));
    assert!(join(&base, &base, &d.snapshot(), &none).is_ok());
}
