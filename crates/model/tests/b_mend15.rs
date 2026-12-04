//! Mends of what judge fifteen found in sharing and merging: lists and their order, what is there or not as a whole, what loses, who is gone, storages and clocks that are
//! not as they should be.
use pn_base::*;
use pn_model::doc::shared::{self, NoCommonState, Thing};
use pn_model::edit as ed;
use pn_model::merge3::{Conflict, Side};
use pn_model::serialize::{load_project, saves_of};
use pn_model::ways::{Joined, join};
use pn_model::*;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

const R: FrameRate = FrameRate::new(25, 1);
fn dir(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-mend15-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn none(_: &Conflict) -> Option<Side> {
    None
}
fn solid(p: &mut Project, s: Id, track: &str, at: i64, n: i64) -> Id {
    let spec = ed::SourceSpec { kind: ClipKind::Generator, generator: "solid".into(), src_out: Some(R.from_frame(n)), src_in: Some(Time::ZERO), ..Default::default() };
    let q = p.seq(s).unwrap();
    let t = q.tracks().find(|t| q.track_label(t.id) == track).unwrap().id;
    ed::place(p, s, &spec, ed::PlaceMode::Overwrite, R.from_frame(at), Some(t), None, None).unwrap().video[0]
}
fn fx(p: &mut Project, kind: &str) -> Effect {
    Effect { id: p.new_id(), kind: kind.into(), enabled: true, params: Default::default(), comp: 0, masks: vec![], mask_params: Default::default(), light: None }
}
/// Four tracks of pictures, three of sound, a clip with three effects and a grade of three nodes, three bins (one in another one), three buses, three groups.
fn film() -> (Project, Id, Id) {
    let mut p = Project { uuid: "0123456789abcdef0123456789abcdef".into(), ..Default::default() };
    let s = ed::new_sequence(&mut p, "Cut", R, 64, 64, 4, 3).unwrap();
    for t in ["V1", "V2", "V3", "V4"] {
        solid(&mut p, s, t, 0, 50);
    }
    let c = solid(&mut p, s, "V1", 100, 50);
    for k in ["invert", "tint", "gaussian_blur"] {
        let e = fx(&mut p, k);
        p.clip_mut(s, c).unwrap().fx.push(e);
        let e = fx(&mut p, k);
        p.seq_mut(s).unwrap().fx.push(e);
    }
    for _ in 0..3 {
        ed::add_node(&mut p, s, c, NodeType::Corrector, 0, false, false).unwrap();
    }
    for i in 0..3 {
        let (b, g) = (p.new_id(), p.new_id());
        let parent = if i == 2 { p.bins[0].id } else { 0 };
        p.bins.push(Bin { id: b, name: format!("bin {i}"), parent, ..Default::default() });
        p.groups.push(GradeGroup { id: g, name: format!("G{i}"), ..Default::default() });
        p.add_media(MediaItem { name: format!("m{i}"), path: format!("/nowhere/m{i}.mov"), bin: b, offline: true, ..Default::default() });
    }
    (p.begun(), s, c)
}
fn changed(p: &Project, f: impl Fn(&mut Project) -> Result<()>) -> Project {
    let d = Document::new(p.clone());
    d.edit("x", "", |p| f(p)).unwrap();
    (*d.snapshot()).clone()
}
/// (what two that were merged in either order say, numbers as here)
fn both(b: &Project, x: &Project, y: &Project) -> [Joined; 2] {
    let v = [join(b, x, y, &none).unwrap(), join(b, y, x, &none).unwrap()];
    // (sound as it comes out, without mends)
    v.iter().filter(|j| j.open.is_empty()).for_each(|j| assert!(validate::validate(&j.p).is_empty() && j.mended.is_empty(), "{:?} {:?}", validate::validate(&j.p), j.mended));
    v
}
type List = (&'static str, &'static str, fn(&Project, Id, Id) -> Vec<Id>, fn(&mut Project, Id, Id, &dyn Fn(&mut Vec<Id>)));
/// A list of things that have numbers: whose it is in a conflict, its field, what is in it, and how it is put in another order.
fn lists() -> Vec<List> {
    fn sorted<T>(l: &mut [T], id: impl Fn(&T) -> Id, f: &dyn Fn(&mut Vec<Id>)) {
        let mut order: Vec<Id> = l.iter().map(&id).collect();
        f(&mut order);
        l.sort_by_key(|x| order.iter().position(|o| *o == id(x)))
    }
    vec![
        ("timeline", "video.order", |p, s, _| p.seq(s).unwrap().video.iter().map(|t| t.id).collect(), |p, s, _, f| sorted(&mut p.seq_mut(s).unwrap().video, |t| t.id, f)),
        ("timeline", "audio.order", |p, s, _| p.seq(s).unwrap().audio.iter().map(|t| t.id).collect(), |p, s, _, f| sorted(&mut p.seq_mut(s).unwrap().audio, |t| t.id, f)),
        ("clip", "fx.order", |p, s, c| p.seq(s).unwrap().clip(c).unwrap().fx.iter().map(|e| e.id).collect(), |p, s, c, f| sorted(&mut p.clip_mut(s, c).unwrap().fx, |e| e.id, f)),
        ("timeline", "fx.order", |p, s, _| p.seq(s).unwrap().fx.iter().map(|e| e.id).collect(), |p, s, _, f| sorted(&mut p.seq_mut(s).unwrap().fx, |e| e.id, f)),
        ("clip", "grade.nodes.order", |p, s, c| p.seq(s).unwrap().clip(c).unwrap().grade.as_ref().unwrap().nodes.iter().map(|n| n.id).collect(), |p, s, c, f| {
            let k = p.clip_mut(s, c).unwrap();
            let mut g = (**k.grade.as_ref().unwrap()).clone();
            sorted(&mut g.nodes, |n| n.id, f);
            k.grade = Some(Arc::new(g))
        }),
        ("project", "bins.order", |p, _, _| p.bins.iter().map(|b| b.id).collect(), |p, _, _, f| sorted(&mut p.bins, |b| b.id, f)),
        ("project", "groups.order", |p, _, _| p.groups.iter().map(|g| g.id).collect(), |p, _, _, f| sorted(&mut p.groups, |g| g.id, f)),
    ]
}
/// What one of them put in another order is so in whichever order they are merged, also where the other one worked on what is in the list, put something in it, or took
/// something out; where both did, and not into the same order, it is a conflict of that list alone, decided as somebody says.
#[test]
fn the_order_of_every_list() {
    let (b, s, c) = film();
    for (of, field, ids, put) in lists() {
        let was = ids(&b, s, c);
        assert!(was.len() >= 3, "{field}");
        let turn = |p: &Project, f: &dyn Fn(&mut Vec<Id>)| changed(p, |p| { put(p, s, c, f); Ok(()) });
        let last = |v: &mut Vec<Id>| { let x = v.remove(0); v.push(x) };
        let swap = |v: &mut Vec<Id>| v.swap(0, 1);
        let one = turn(&b, &last);
        let want = ids(&one, s, c);
        assert_ne!(want, was, "{field}");
        // the other one works beside it
        let beside = changed(&b, |p| { p.clip_mut(s, c)?.name = "named".into(); p.clip_mut(s, c)?.fx[1].enabled = false; p.bins[1].name = "other".into(); p.seq_mut(s)?.fx[2].enabled = false; Ok(()) });
        for (what, j) in ["here", "there"].iter().zip(both(&b, &one, &beside)) {
            assert!(j.open.is_empty(), "{field} {what}: {:?}", j.open);
            assert_eq!(ids(&j.p, s, c), want, "{field}: put in order {what}");
            assert!(j.p.seq(s).unwrap().clip(c).unwrap().name == "named" && j.p.bins.iter().any(|b| b.name == "other"), "{field} {what}");
        }
        // both into one order; both into two
        let [x, y] = both(&b, &one, &turn(&b, &last));
        assert!(x.open.is_empty() && ids(&x.p, s, c) == want && ids(&y.p, s, c) == want, "{field}: {:?}", x.open);
        let two = turn(&b, &swap);
        let other = ids(&two, s, c);
        for j in both(&b, &one, &two) {
            assert_eq!(j.open.len(), 1, "{field}: {:?}", j.open);
            assert!(j.open[0].object.starts_with(of) && j.open[0].field == field && j.open[0].text.contains("another order"), "{field}: {:?}", j.open);
        }
        for side in [Side::Ours, Side::Theirs] {
            let j = join(&b, &one, &two, &|_| Some(side)).unwrap();
            assert_eq!(ids(&j.p, s, c), if side == Side::Ours { want.clone() } else { other.clone() }, "{field} {side:?}");
            assert_eq!((j.settled.len(), j.settled[0].1), (1, side));
        }
        // taking back what one did, beside what the other did (undo of one actor)
        let after = turn(&b, &last);
        let now = changed(&after, |p| Ok(p.clip_mut(s, c)?.name = "later".into()));
        let back = merge3::merge(&after, &now, &b).unwrap_or_else(|e| panic!("{field}: {e:?}"));
        assert_eq!(ids(&back, s, c), was, "{field}: taken back");
        let now = turn(&after, &swap);
        assert!(merge3::merge(&after, &now, &b).is_err(), "{field}: what somebody has put in order since is not taken back without a word");
    }
}
/// What both have put into a list stands in one order, whichever is named first: at the end what was put at the end, at the beginning what was put there, behind its
/// neighbour what was put behind it; also where the neighbours have moved.
#[test]
fn what_both_put_into_a_list() {
    let (b, s, c) = film();
    let names = |p: &Project| p.seq(s).unwrap().video.iter().map(|t| t.name.clone()).collect::<Vec<_>>();
    let b = changed(&b, |p| { for (i, n) in ["a", "b", "c", "d"].iter().enumerate() { Arc::make_mut(&mut p.seq_mut(s)?.video[i]).name = n.to_string() } Ok(()) });
    let more = |name: &'static str, at: usize| move |p: &mut Project| { ed::add_track(p, s, TrackKind::Video, Some(at), name).map(drop) };
    let one = |f: &dyn Fn(&mut Project) -> Result<()>| changed(&b, f);
    let cases: Vec<(&str, Project, Project, Vec<&str>)> = vec![
        ("at both ends", one(&more("x", 0)), one(&more("y", 4)), vec!["x", "a", "b", "c", "d", "y"]),
        ("in the middle, and one is gone", one(&more("x", 2)), one(&|p| { p.seq_mut(s)?.video.remove(3); Ok(()) }), vec!["a", "b", "x", "c"]),
        ("moved, and one more on top", one(&|p| { let t = p.seq(s).unwrap().video[3].id; ed::move_track(p, s, t, 0) }), one(&more("y", 4)), vec!["d", "a", "b", "c", "y"]),
    ];
    for (what, x, y, want) in cases {
        for j in both(&b, &x, &y) {
            assert!(j.open.is_empty(), "{what}: {:?}", j.open);
            assert_eq!(names(&j.p), want, "{what}");
        }
    }
    // at one place: in one order
    let (x, y) = (one(&more("x", 4)), one(&more("y", 4)));
    let [j, k] = both(&b, &x, &y);
    assert_eq!(names(&j.p), names(&k.p), "one order, whichever is named first");
    let mut all = names(&j.p);
    assert_eq!(all.split_off(4).into_iter().collect::<BTreeSet<_>>(), ["x".to_string(), "y".into()].into());
    // effects, buses, captions the same
    let e = |n: &'static str| move |p: &mut Project| { let e = fx(p, n); p.clip_mut(s, c)?.fx.push(e); Ok(()) };
    let kinds = |p: &Project| p.seq(s).unwrap().clip(c).unwrap().fx.iter().map(|e| e.kind.clone()).collect::<Vec<_>>();
    let [j, k] = both(&b, &one(&e("sharpen")), &one(&e("vignette")));
    assert_eq!(kinds(&j.p), kinds(&k.p));
    assert_eq!(kinds(&j.p).len(), 5);
}
/// Taken out of a list by one and worked on by the other; a grade that is taken off and worked on; a composition; made by both: said as a whole, and decided as a whole.
#[test]
fn there_or_not_as_a_whole() {
    let (b, s, c) = film();
    let b = changed(&b, |p| { ed::new_comp(p, "Comp"); Ok(()) });
    let k = *b.comps.keys().next().unwrap();
    let e = b.seq(s).unwrap().clip(c).unwrap().fx[1].id;
    let n = b.seq(s).unwrap().clip(c).unwrap().grade.as_ref().unwrap().nodes[1].id;
    let bin = b.bins[2].id;
    type Ed = Box<dyn Fn(&mut Project) -> Result<()>>;
    let cases: Vec<(&str, String, String, Ed, Ed)> = vec![
        ("an effect", format!("clip:{c}"), format!("fx.{e}"), Box::new(move |p| { p.clip_mut(s, c)?.fx.retain(|x| x.id != e); Ok(()) }), Box::new(move |p| { p.clip_mut(s, c)?.fx[1].enabled = false; Ok(()) })),
        ("a grade", format!("clip:{c}"), "grade".into(), Box::new(move |p| { p.clip_mut(s, c)?.grade = None; Ok(()) }), Box::new(move |p| {
            let x = p.clip_mut(s, c)?;
            let mut g = (**x.grade.as_ref().unwrap()).clone();
            g.nodes.iter_mut().find(|y| y.id == n).unwrap().label = "Skin".into();
            x.grade = Some(Arc::new(g));
            Ok(())
        })),
        ("a composition", "project".into(), format!("comps.{k}"), Box::new(move |p| { p.comps.remove(&k); Ok(()) }), Box::new(move |p| { let mut x = (*p.comps[&k]).clone(); x.name = "Other".into(); p.comps.insert(k, Arc::new(x)); Ok(()) })),
        ("a bin", "project".into(), format!("bins.{bin}"), Box::new(move |p| { p.bins.retain(|x| x.id != bin); p.media.values_mut().filter(|m| m.bin == bin).for_each(|m| Arc::make_mut(m).bin = 0); Ok(()) }), Box::new(move |p| { p.bins[2].name = "Other".into(); Ok(()) })),
    ];
    for (what, object, field, away, works) in &cases {
        let (x, y) = (changed(&b, |p| away(p)), changed(&b, |p| works(p)));
        for (order, l, r) in [("ab", &x, &y), ("ba", &y, &x)] {
            let j = join(&b, l, r, &none).unwrap();
            let of: Vec<(&str, &str)> = j.open.iter().map(|c| (c.object.as_str(), c.field.as_str())).collect();
            assert_eq!(of, [(object.as_str(), field.as_str())], "{what} {order}");
            for side in [Side::Ours, Side::Theirs] {
                let j = join(&b, l, r, &|_| Some(side)).unwrap_or_else(|e| panic!("{what} {order} {side:?}: {e:#}"));
                assert_eq!(validate::validate(&j.p), Vec::<String>::new(), "{what} {order} {side:?}");
                let gone = (order == "ab") == (side == Side::Ours);
                let of = if gone { &x } else { &y };
                assert_eq!(j.p.seq(s).unwrap().clip(c), of.seq(s).unwrap().clip(c), "{what} {order} {side:?}: as the one that holds has it");
                assert_eq!((j.p.comps == of.comps, j.p.bins == of.bins), (true, true), "{what} {order} {side:?}");
            }
        }
    }
    // a grade that both made
    let bare = changed(&b, |p| { p.clip_mut(s, c)?.grade = None; Ok(()) });
    let node = |n: usize| changed(&bare, |p| { for _ in 0..n { ed::add_node(p, s, c, NodeType::Corrector, 0, false, false)?; } Ok(()) });
    let (x, y) = (node(1), node(2));
    for (l, r) in [(&x, &y), (&y, &x)] {
        let j = join(&bare, l, r, &none).unwrap();
        assert!(j.open.len() == 1 && j.open[0].field == "grade", "{:?}", j.open);
        let j = join(&bare, l, r, &|_| Some(Side::Theirs)).unwrap();
        assert_eq!(j.p.seq(s).unwrap().clip(c).unwrap().grade.as_ref().unwrap().nodes.len(), r.seq(s).unwrap().clip(c).unwrap().grade.as_ref().unwrap().nodes.len());
    }
    // (taken off by one and not touched by the other: no conflict)
    for j in both(&b, &changed(&b, |p| { p.clip_mut(s, c)?.grade = None; Ok(()) }), &changed(&b, |p| Ok(p.clip_mut(s, c)?.name = "n".into()))) {
        assert!(j.open.is_empty() && j.p.seq(s).unwrap().clip(c).unwrap().grade.is_none());
    }
}
/// A bin that one deletes and into which the other one puts a medium, a timeline, a composition, a bin: said, and decided for what lies in it.
#[test]
fn bins_that_are_deleted_and_used() {
    let (b, _, _) = film();
    let b = changed(&b, |p| { ed::new_comp(p, "Comp"); ed::new_sequence(p, "Second", R, 64, 64, 1, 1)?; Ok(()) });
    let (bin, sub) = (b.bins[1].id, b.bins[2].id);
    let (m, k, q) = (*b.media.keys().next().unwrap(), *b.comps.keys().next().unwrap(), *b.sequences.keys().last().unwrap());
    let away = changed(&b, |p| { p.bins.retain(|x| x.id != bin); p.media.values_mut().filter(|m| m.bin == bin).for_each(|m| Arc::make_mut(m).bin = 0); Ok(()) });
    let puts: Vec<(&str, Project, Box<dyn Fn(&Project) -> Id>)> = vec![
        ("a medium", changed(&b, |p| { p.media_mut(m)?.bin = bin; Ok(()) }), Box::new(move |p| p.media[&m].bin)),
        ("a timeline", changed(&b, |p| { p.seq_mut(q)?.bin = bin; Ok(()) }), Box::new(move |p| p.sequences[&q].bin)),
        ("a composition", changed(&b, |p| { let mut x = (*p.comps[&k]).clone(); x.bin = bin; p.comps.insert(k, Arc::new(x)); Ok(()) }), Box::new(move |p| p.comps[&k].bin)),
        ("a bin", changed(&b, |p| { p.bins[2].parent = bin; Ok(()) }), Box::new(move |p| p.bins.iter().find(|x| x.id == sub).unwrap().parent)),
    ];
    for (what, put, at) in &puts {
        for (order, l, r) in [("ab", &away, put), ("ba", put, &away)] {
            let j = join(&b, l, r, &none).unwrap();
            assert!(j.open.len() == 1 && j.open[0].object == format!("bin:{bin}") && j.open[0].text.contains("lies in it"), "{what} {order}: {:?}", j.open);
            for side in [Side::Ours, Side::Theirs] {
                let j = join(&b, l, r, &|_| Some(side)).unwrap();
                let gone = (order == "ab") == (side == Side::Ours);
                assert_eq!((j.p.bins.iter().any(|x| x.id == bin), at(&j.p)), if gone { (false, 0) } else { (true, bin) }, "{what} {order} {side:?}");
                assert_eq!(validate::validate(&j.p), Vec::<String>::new());
            }
        }
    }
    // (deleted, and nobody used it meanwhile)
    let [j, k] = both(&b, &away, &changed(&b, |p| Ok(p.notes = "n".into())));
    assert!(j.open.is_empty() && k.open.is_empty() && !j.p.bins.iter().any(|x| x.id == bin));
}
/// What a newer version wrote is not lost; what a workflow knows of a timeline goes with it; numbers that are given next are free.
#[test]
fn the_rest_of_a_merge() {
    let d = dir("rest");
    let (b, s, _) = film();
    let f = d.join("newer.pounce");
    let one = changed(&b, |p| Ok(p.notes = "n".into()));
    serialize::save_project(&one, &f).unwrap();
    let t = std::fs::read_to_string(&f).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&t).unwrap();
    v["minor"] = serde_json::json!(FORMAT_MINOR + 1);
    v["of_a_newer_version"] = serde_json::json!({"x": 1});
    std::fs::write(&f, v.to_string()).unwrap();
    let newer = load_project(&f).unwrap();
    assert!(newer.foreign.carries());
    let e = join(&b, &b, &newer, &none).unwrap_err().to_string();
    assert!(e.contains("a newer version"), "{e}");
    // (from its side: what it holds stays)
    assert!(join(&b, &newer, &changed(&b, |p| Ok(p.lut_dirs.push("/x".into()))), &none).unwrap().p.foreign.carries());
    // a timeline that is gone, and what follows it
    let b = changed(&b, |p| { ed::new_sequence(p, "Second", R, 64, 64, 1, 1)?; Ok(()) });
    let q = *b.sequences.keys().find(|i| **i != s).unwrap();
    let with = changed(&b, |p| { Arc::make_mut(&mut p.story).variants.insert(q, story::Variant { master: s, ..Default::default() }); Ok(()) });
    let away = changed(&b, |p| { p.sequences.remove(&q); Ok(()) });
    for j in both(&b, &with, &away) {
        assert!(!j.p.sequences.contains_key(&q) && !j.p.story.variants.contains_key(&q), "{:?}", j.open);
    }
    // numbers
    let many = |n: i64| changed(&b, |p| { for i in 0..n { solid(p, s, "V4", 500 + i * 20, 10); } Ok(()) });
    for j in both(&b, &many(3), &changed(&b, |p| { for i in 0..7 { solid(p, s, "V3", 500 + i * 20, 10); } Ok(()) })) {
        let top = j.p.seq(s).unwrap().tracks().flat_map(|t| t.clips.iter().map(|c| c.id).chain([t.id])).max().unwrap();
        assert!(j.p.next_id > top, "{} {top}", j.p.next_id);
    }
    for j in both(&b, &many(3), &changed(&b, |p| Ok(p.notes = "x".into()))) {
        assert!(j.p.next_id >= many(3).next_id, "{} {}", j.p.next_id, many(3).next_id);
    }
}
// ------------------------------------------------------------------ shared
fn shared_film(n: &str) -> (PathBuf, Vec<Id>, Arc<Document>, Arc<Document>) {
    let d = dir(n);
    let f = d.join("film.pounce");
    let doc = Document::new(Project::default());
    let ids = doc
        .edit("begin", "", |p| {
            ed::new_sequence(p, "Cut", R, 64, 64, 2, 1)?;
            Ok((0..8).map(|i| p.add_media(MediaItem { name: format!("m{i}"), path: format!("/nowhere/m{i}.mov"), offline: true, ..Default::default() })).collect::<Vec<Id>>())
        })
        .unwrap();
    doc.save(Some(&f)).unwrap();
    drop(doc);
    let a = open(&f);
    a.share("Ann").unwrap();
    let b = open(&f);
    b.shared().unwrap().call("Bo");
    (f, ids, a, b)
}
fn open(f: &Path) -> Arc<Document> {
    let d = Arc::new(Document::new(Project::default()));
    d.open(f).unwrap();
    d
}
fn note(d: &Document, m: Id, text: &str) {
    d.edit("note", "", |p| Ok(p.media_mut(m)?.notes = text.into())).unwrap()
}
fn notes(p: &Project, m: Id) -> String {
    p.media[&m].notes.to_string()
}
/// Whatever is decided, what loses is a state of the film that is found among its states, and brought back.
#[test]
fn what_loses_is_kept() {
    let (f, m, a, b) = shared_film("kept");
    note(&a, m[0], "Ann's");
    note(&a, m[2], "Ann's other");
    a.save(None).unwrap();
    note(&b, m[0], "Bo's hour");
    note(&b, m[2], "Bo's other");
    note(&b, m[1], "beside");
    // one of each: both are kept
    let r = b.refresh(&|c| Some(if c.object == format!("media:{}", m[0]) { Side::Theirs } else { Side::Ours })).unwrap();
    assert_eq!((notes(&b.snapshot(), m[0]).as_str(), notes(&b.snapshot(), m[2]).as_str(), notes(&b.snapshot(), m[1]).as_str()), ("Ann's", "Bo's other", "beside"));
    let of: BTreeMap<&str, &PathBuf> = r.kept.iter().map(|(s, p)| (if *s == Side::Ours { "mine" } else { "theirs" }, p)).collect();
    assert_eq!(of.len(), 2, "{:?}", r.kept);
    let mine = load_project(of["mine"]).unwrap();
    assert_eq!((notes(&mine, m[0]).as_str(), notes(&mine, m[1]).as_str(), mine.uuid.as_str()), ("Bo's hour", "beside", b.uuid().as_str()));
    assert_eq!(notes(&load_project(of["theirs"]).unwrap(), m[2]), "Ann's other");
    for p in of.values() {
        assert!(p.starts_with(saves_of(&f)) && backups::put_apart(p).is_some());
    }
    // no save turns it out, however many there are
    for i in 0..40 {
        note(&b, m[3], &format!("{i}"));
        b.save(None).unwrap();
    }
    assert!(of.values().all(|p| p.exists()));
    // brought back as an edit it is there again, with all else as it is said then
    let old = serialize::load_as(of["mine"], &f).unwrap();
    b.edit("bring back", "", |p| Ok(p.media_mut(m[0])?.notes = old.media[&m[0]].notes.clone())).unwrap();
    assert_eq!(notes(&b.snapshot(), m[0]), "Bo's hour");
    // where it cannot be kept nothing is changed
    note(&a, m[4], "x");
    a.refresh(&|_| Some(Side::Theirs)).unwrap();
    a.save(None).unwrap();
    note(&b, m[4], "y");
    let aside = f.with_file_name("aside");
    std::fs::rename(saves_of(&f), &aside).unwrap();
    std::fs::write(saves_of(&f), "no folder").unwrap();
    use std::os::unix::fs::PermissionsExt;
    let mode = |m: u32| std::fs::set_permissions(f.parent().unwrap(), std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o555);
    let r = b.refresh(&|_| Some(Side::Theirs));
    mode(0o755);
    std::fs::remove_file(saves_of(&f)).unwrap();
    std::fs::rename(&aside, saves_of(&f)).unwrap();
    assert!(r.is_err_and(|e| format!("{e:#}").contains("could not be kept")) && notes(&b.snapshot(), m[4]) == "y");
    // the same is not kept twice
    let n = || std::fs::read_dir(saves_of(&f)).unwrap().flatten().filter(|e| backups::put_apart(&e.path()).is_some()).count();
    let was = n();
    let (p, q) = (b.keep_state(&b.snapshot()).unwrap(), b.keep_state(&b.snapshot()).unwrap());
    assert!(p == q && n() == was + 1);
}
/// What lies over another clip goes to a track of its own when what others have saved comes in: its number is one that nothing is given afterwards.
#[test]
fn numbers_that_a_refresh_gives() {
    let (f, _, a, b) = shared_film("numbers");
    let s = *a.snapshot().sequences.keys().next().unwrap();
    for (d, n) in [(&a, "a"), (&b, "b")] {
        d.edit("clip", "", |p| { let c = solid(p, s, "V1", 10, 50); p.clip_mut(s, c)?.name = n.into(); Ok(()) }).unwrap();
    }
    a.save(None).unwrap();
    b.refresh(&|_| Some(Side::Ours)).unwrap();
    let p = b.snapshot();
    assert_eq!(p.seq(s).unwrap().video.len(), 3, "the other clip is on a track of its own");
    for i in 0..30 {
        b.edit("clip", "", |p| { solid(p, s, "V2", 100 + i * 20, 10); Ok(()) }).unwrap_or_else(|e| panic!("{i}: {e:#}"));
    }
    b.save(None).unwrap();
    a.refresh(&none).unwrap();
    a.edit("clip", "", |p| { solid(p, s, "V2", 2000, 10); Ok(()) }).unwrap();
    a.save(None).unwrap();
    assert!(validate::validate(&load_project(&f).unwrap()).is_empty());
}
/// Whose unsaved work an object holds: not one's own, and not what others than they have not touched.
#[test]
fn whose_unsaved_work_it_is() {
    let (_, m, a, _b) = shared_film("whose");
    let by = |who: &str, m: Id, t: &str| pn_model::doc::acting_as(who, || note(&a, m, t));
    by("person", m[0], "p");
    by("agent:x", m[1], "x");
    let of = |m: Id, me: &str| a.unsaved_by_others(me, &format!("media:{m}"));
    assert_eq!((of(m[0], "agent:x"), of(m[1], "agent:x"), of(m[2], "agent:x")), (vec!["person".to_string()], vec![], vec![]));
    assert_eq!(of(m[1], "person"), ["agent:x"]);
    by("agent:x", m[0], "both");
    assert_eq!(of(m[0], "agent:x"), ["person"]);
    a.save(None).unwrap();
    assert!(of(m[0], "agent:x").is_empty(), "what is saved is nobody's unsaved work");
}
/// Somebody who is asleep while the sharing is ended by others: comes back, and what they have made is saved with what was saved meanwhile; where somebody has it alone, they
/// are told who.
#[test]
fn shared_no_more_meanwhile() {
    for held in [false, true] {
        let (f, m, a, b) = shared_film(if held { "ended-held" } else { "ended" });
        note(&a, m[0], "before it slept");
        // (others have heard nothing of it, end the sharing, go on alone)
        for e in std::fs::read_dir(shared::folder(&f)).unwrap().flatten() {
            if std::fs::read_to_string(e.path()).unwrap_or_default().contains("\"Ann\"") {
                std::fs::remove_file(e.path()).unwrap()
            }
        }
        b.stop_sharing().unwrap();
        note(&b, m[1], "alone");
        b.save(None).unwrap();
        let b = Some(b).filter(|_| held);
        if held {
            // (another process has it: a lock of this one's says nothing here)
            let lock = f.with_file_name(".film.pounce.lock");
            let mut other = Command::new("/bin/sleep").arg("60").spawn().unwrap();
            std::fs::write(&lock, serde_json::json!({"host": sys::host_name(), "boot": sys::boot_id(), "pid": other.id(), "role": "window", "since": 1, "at": 1}).to_string()).unwrap();
            let e = a.save(None).unwrap_err().to_string();
            assert!(e.contains("is open in window") && e.contains("nothing was written"), "{e}");
            assert_eq!(notes(&load_project(&f).unwrap(), m[0]), "");
            other.kill().unwrap();
            other.wait().unwrap();
        }
        a.save(None).unwrap_or_else(|e| panic!("{held}: {e:#}"));
        let p = load_project(&f).unwrap();
        assert_eq!((notes(&p, m[0]).as_str(), notes(&p, m[1]).as_str()), ("before it slept", "alone"), "{held}");
        assert!(shared::is_shared(&f) && a.shared().unwrap().present().iter().any(|p| p.who.name == "Ann"));
        drop(b);
    }
}
/// An older copy that somebody puts in the place of the film: said, with what can be done; put over it on purpose, it is kept apart.
#[test]
fn an_older_copy_is_said() {
    let (f, m, a, b) = shared_film("older");
    let yesterday = std::fs::read(&f).unwrap();
    a.edit("bin", "", |p| { let id = p.new_id(); p.bins.push(Bin { id, name: "of today".into(), ..Default::default() }); Ok(()) }).unwrap();
    a.save(None).unwrap();
    b.refresh(&none).unwrap();
    std::fs::write(&f, &yesterday).unwrap();
    note(&b, m[0], "Bo");
    let e = b.save(None).unwrap_err();
    assert!(e.is::<NoCommonState>() && e.to_string().contains("overwrite=true") && e.to_string().contains("Nothing was written"), "{e:#}");
    assert_eq!(std::fs::read(&f).unwrap(), yesterday);
    b.save_over(None).unwrap();
    let p = load_project(&f).unwrap();
    assert!(p.bins.iter().any(|x| x.name == "of today") && notes(&p, m[0]) == "Bo");
    let apart = b.kept_apart().expect("what was there is kept apart");
    assert_eq!(std::fs::read(apart).unwrap(), yesterday);
    // and it goes on
    a.save(None).unwrap();
    note(&b, m[1], "later");
    b.save(None).unwrap();
}
/// What is not shared: what is only looked at; a folder on another volume is said by its place; a file of a person's in the place of the mark stays.
#[test]
fn what_is_no_place_to_share() {
    let (f, _, a, b) = shared_film("places");
    drop(b);
    a.stop_sharing().unwrap();
    assert!(!shared::folder(&f).exists());
    drop(a);
    let d = Arc::new(Document::new(Project::default()));
    d.switch(Ready::read(&f).unwrap().reading());
    let e = d.share("Di").map(drop).unwrap_err().to_string();
    assert!(e.contains("read-only") && !shared::is_shared(&f), "{e}");
    let a = open(&f);
    std::fs::create_dir(shared::folder(&f)).unwrap();
    std::fs::write(shared::folder(&f).join("shared"), "a person's").unwrap();
    assert!(!shared::is_shared(&f), "that is no mark");
    let e = format!("{:#}", a.share("Ann").map(drop).unwrap_err());
    assert!(e.contains("is not Pounce's") && a.shared().is_none(), "{e}");
    assert_eq!(std::fs::read_to_string(shared::folder(&f).join("shared")).unwrap(), "a person's");
}
/// What dead ones left goes when somebody comes; what somebody who lives has stays.
#[test]
fn what_dead_ones_left() {
    let (f, m, a, _b) = shared_film("dead");
    let d = shared::folder(&f);
    let p = a.snapshot();
    a.shared().unwrap().lock(&p, &Thing::of(&p, "media", m[0]), "m0").unwrap();
    let mine = std::fs::read_to_string(std::fs::read_dir(&d).unwrap().flatten().map(|e| e.path()).find(|p| p.file_name().unwrap().to_string_lossy().starts_with("lock-")).unwrap()).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&mine).unwrap();
    (v["pid"], v["token"]) = (serde_json::json!(999_999), serde_json::json!("dead"));
    for n in ["who-dead", "lock-media-0-77"] {
        std::fs::write(d.join(n), v.to_string()).unwrap();
    }
    // (of another computer, a moment ago)
    v["boot"] = serde_json::json!("another start");
    std::fs::write(d.join("who-far"), v.to_string()).unwrap();
    let c = open(&f);
    let left: BTreeSet<String> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert!(!left.contains("who-dead") && !left.contains("lock-media-0-77") && left.contains("who-far"), "{left:?}");
    assert_eq!(c.shared().unwrap().locks(&p).len(), 1);
    // a lock whose file another one has now is not given back by whoever had it
    let file = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.path()).find(|p| p.file_name().unwrap().to_string_lossy().starts_with("lock-media")).unwrap();
    std::fs::write(&file, v.to_string()).unwrap();
    assert!(a.shared().unwrap().unlock(&p, &Thing::of(&p, "media", m[0])));
    assert!(file.exists(), "that is another one's");
}
/// Words are said again for whoever is there, as long as a film is open, also where it lies beside another one.
#[test]
fn words_every_ten_seconds() {
    let (f, m, a, b) = shared_film("beats");
    let p = b.snapshot();
    b.shared().unwrap().lock(&p, &Thing::of(&p, "media", m[0]), "m0").unwrap();
    for d in [&a, &b] {
        d.watch_shared()
    }
    // (b's lies beside another project)
    b.open_beside(Ready::new(Project { name: "Aside".into(), ..Default::default() }));
    let old = SystemTime::now() - Duration::from_secs(3600);
    // (claims; not what the last save wrote)
    let files: Vec<PathBuf> = std::fs::read_dir(shared::folder(&f)).unwrap().flatten().map(|e| e.path()).filter(|p| p.file_name().unwrap().to_string_lossy().contains('-') && !p.file_name().unwrap().to_string_lossy().starts_with("saved-")).collect();
    assert_eq!(files.len(), 3, "{files:?}");
    files.iter().for_each(|f| std::fs::File::options().write(true).open(f).unwrap().set_modified(old).unwrap());
    std::thread::sleep(Duration::from_secs(14));
    for f in &files {
        let at = std::fs::metadata(f).unwrap().modified().unwrap();
        assert!(at.elapsed().unwrap() < Duration::from_secs(14), "{}", f.display());
    }
}
/// A lock of a film that is open on another computer of the same name holds; one of this computer before it started again does not.
#[test]
fn a_film_that_is_open_on_a_computer_of_the_same_name() {
    let d = dir("same-name");
    let f = d.join("film.pounce");
    let a = Document::new(Project { name: "x".into(), ..Default::default() });
    a.save(Some(&f)).unwrap();
    drop(a);
    let lock = f.with_file_name(".film.pounce.lock");
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
    let of = |mac: &str, boot: &str, at: u64| std::fs::write(&lock, serde_json::json!({"host": sys::host_name(), "mac": mac, "boot": boot, "pid": 4242, "role": "window", "since": at, "at": at}).to_string()).unwrap();
    of("another", "another start", now);
    assert!(lock::holder(&f).is_some());
    let b = open(&f);
    b.edit("x", "", |p| Ok(p.notes = "n".into())).unwrap();
    assert!(b.save(None).unwrap_err().to_string().contains("is open in window"));
    of("another", "another start", now - 3600);
    assert!(lock::holder(&f).is_none());
    of(claims::mac(), "before", now);
    assert!(lock::holder(&f).is_none(), "this computer, before it started again");
    // a clock that was set back: the process is told by when it began
    let mut other = Command::new("/bin/sleep").arg("60").spawn().unwrap();
    let began = sys::process_began(other.id() as i32).unwrap();
    for (b, held) in [(began, true), (began - 5, false)] {
        std::fs::write(&lock, serde_json::json!({"host": sys::host_name(), "boot": sys::boot_id(), "mac": claims::mac(), "pid": other.id(), "began": b, "role": "window", "since": now - 86_400, "at": now}).to_string()).unwrap();
        assert_eq!(lock::holder(&f).is_some(), held, "{b}");
    }
    other.kill().unwrap();
    other.wait().unwrap();
}
// ------------------------------------------------------------------ stress
fn said(d: &Path) -> Vec<String> {
    std::fs::read_dir(d).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("said-")).flat_map(|e| std::fs::read_to_string(e.path()).unwrap().lines().map(String::from).collect::<Vec<_>>()).collect()
}
/// A computer of its own that saves edit after edit (a bin of its own, a word in a list that all of them write, a number that all of them change), takes locks, and dies at a
/// step of writing when it is to.
#[test]
fn the_child() {
    let (Some(d), Ok(k)) = (std::env::var_os("PN_M15_DIR"), std::env::var("PN_M15_WHO")) else { return };
    if let Ok(mac) = std::env::var("PN_M15_MAC") {
        claims::another_computer(&mac)
    }
    let d = PathBuf::from(d);
    let n: usize = std::env::var("PN_M15_N").unwrap().parse().unwrap();
    if std::env::var("PN_M15_NO_SWAP").is_ok() {
        fault::arm(&format!("no swap {}", d.join("film.pounce").display()), u32::MAX)
    }
    let doc = open(&d.join("film.pounce"));
    doc.watch_shared();
    fault::die_at(std::env::var("PN_M15_AT").unwrap().parse().unwrap());
    let m: Vec<Id> = doc.snapshot().media.keys().copied().collect();
    let me: usize = k.split('-').next().unwrap().parse().unwrap();
    for i in 0..n {
        let label = format!("{k}/{i}");
        doc.edit("bin", "", |p| { let id = p.new_id(); p.bins.push(Bin { id, name: label.clone(), ..Default::default() }); Ok(()) }).unwrap();
        doc.edit("kw", "", |p| { p.media_mut(m[0])?.keywords.push(label.clone()); Ok(()) }).unwrap();
        // what all of them change: somebody decides, and the one that loses is kept
        doc.edit("notes", "", |p| Ok(p.media_mut(m[1])?.notes = format!("{label} of {me}").into())).unwrap();
        let p = doc.snapshot();
        let t = Thing::of(&p, "media", m[2 + i % 3]);
        if doc.shared().unwrap().lock(&p, &t, "x").is_ok() && i % 2 == 0 {
            doc.shared().unwrap().unlock(&p, &t);
        }
        let mut tries = 0;
        loop {
            match doc.save(None) {
                Ok(_) => break,
                // (a save that never comes about is a failure, not a test that never ends)
                Err(e) if tries > 2000 => {
                    eprintln!("{label}: {tries} tries, last {e:#}");
                    std::process::exit(7)
                }
                Err(e) if format!("{e:#}").contains("others have saved other values") => {
                    doc.refresh(&|_| Some(if (me + tries) % 2 == 0 { Side::Ours } else { Side::Theirs })).unwrap();
                }
                Err(e) if tries > 400 => {
                    eprintln!("{label}: {e:#}");
                    std::process::exit(7)
                }
                Err(_) => std::thread::sleep(Duration::from_millis(20)),
            }
            tries += 1
        }
        use std::io::Write;
        let mut o = std::fs::OpenOptions::new().create(true).append(true).open(d.join(format!("said-{k}"))).unwrap();
        o.write_all(format!("{label}\n").as_bytes()).unwrap();
    }
    fault::die_at(0);
}
fn child(d: &Path, who: &str, n: usize, mac: Option<&str>, die: u64, no_swap: bool) -> std::process::Child {
    let mut c = Command::new(std::env::current_exe().unwrap());
    c.args(["--exact", "the_child", "--quiet", "--nocapture"]).env("PN_M15_DIR", d).env("PN_M15_WHO", who).env("PN_M15_N", n.to_string()).env("PN_M15_AT", die.to_string()).env("POUNCE_HOME", d.join(format!("home-{who}")));
    if let Some(m) = mac {
        c.env("PN_M15_MAC", m);
    }
    if no_swap {
        c.env("PN_M15_NO_SWAP", "1");
    }
    c.stdout(std::process::Stdio::null()).stderr(std::fs::File::create(d.join(format!("err-{who}"))).unwrap()).spawn().unwrap()
}
/// How a child ended, by `until`: one that is still there then is stopped, and that is a failure, not a test that never ends.
fn ended(c: &mut std::process::Child, d: &Path, who: &str, until: Instant) -> std::process::ExitStatus {
    loop {
        if let Some(s) = c.try_wait().unwrap() {
            return s;
        }
        if Instant::now() > until {
            let _ = c.kill();
            let _ = c.wait();
            panic!("{who} was not done in time: {}", std::fs::read_to_string(d.join(format!("err-{who}"))).unwrap_or_default())
        }
        std::thread::sleep(Duration::from_millis(50))
    }
}
fn minutes(n: u64) -> Instant {
    Instant::now() + Duration::from_secs(60 * n)
}
/// All that was said to be saved is in the film, once, or (the one number that all change) in it or in a state that was kept; it is sound.
fn whole(d: &Path, what: &str) -> usize {
    let f = d.join("film.pounce");
    let p = load_project(&f).unwrap_or_else(|e| panic!("{what}: {e:#}"));
    assert!(p.foreign.repairs().is_empty() && validate::validate(&p).is_empty(), "{what}");
    let bins: Vec<&str> = p.bins.iter().map(|b| b.name.as_str()).filter(|n| n.contains('/')).collect();
    let set: BTreeSet<&str> = bins.iter().copied().collect();
    assert_eq!(set.len(), bins.len(), "{what}: something came twice");
    let s = said(d);
    let kw: BTreeSet<String> = p.media.values().next().unwrap().keywords.iter().map(|k| k.to_string()).collect();
    let lost: Vec<&String> = s.iter().filter(|x| !set.contains(x.as_str()) || !kw.contains(*x)).collect();
    assert!(lost.is_empty(), "{what}: of {} lost {:?}", s.len(), &lost[..lost.len().min(6)]);
    s.len()
}
fn film_in(d: &Path) -> Arc<Document> {
    let f = d.join("film.pounce");
    let doc = Document::new(Project::default());
    doc.edit("begin", "", |p| {
        ed::new_sequence(p, "Cut", R, 64, 64, 2, 1)?;
        for i in 0..8 {
            p.add_media(MediaItem { name: format!("m{i}"), path: format!("/nowhere/m{i}.mov"), offline: true, ..Default::default() });
        }
        Ok(())
    })
    .unwrap();
    doc.save(Some(&f)).unwrap();
    drop(doc);
    let a = open(&f);
    a.share("parent").unwrap();
    a
}
/// Two and four computers that have one name, each with a start of its own: nothing that was saved is lost, what all of them change is decided and kept, locks have one holder;
/// also where the volume cannot put one file in the place of another in one step with a look at it.
#[test]
fn computers_of_one_name_lose_nothing() {
    for (n, no_swap) in [(2, false), (4, false), (4, true)] {
        let d = dir(&format!("names-{n}-{no_swap}"));
        let a = film_in(&d);
        let v: Vec<_> = (0..n).map(|k| child(&d, &format!("{k}-x"), 15, Some(&format!("mac-{k}")), 0, no_swap)).collect();
        let until = minutes(10);
        for (k, mut c) in v.into_iter().enumerate() {
            assert!(ended(&mut c, &d, &format!("{k}-x"), until).success(), "{k}: {}", std::fs::read_to_string(d.join(format!("err-{k}-x"))).unwrap());
        }
        assert_eq!(whole(&d, "one name"), 15 * n);
        a.refresh(&|_| Some(Side::Theirs)).unwrap();
        a.save(None).unwrap();
        // (their claims are of computers that are not heard of any more: nobody saves in between, and a save goes on)
        assert!(a.shared().unwrap().locks(&a.snapshot()).iter().all(|l| !l.mine));
    }
}
/// Processes that die at every step of writing beside one that goes on, on computers of one name and on one: nothing that was saved is lost. (Those that died on other computers
/// hold the turn until their time is over: the one that goes on waits.)
#[test]
fn deaths_at_every_step() {
    let d = dir("deaths");
    let _a = film_in(&d);
    let mut steady = child(&d, "0-steady", 40, None, 0, false);
    use std::os::unix::process::ExitStatusExt;
    let (mut deaths, mut at) = (0, 1u64);
    let until = minutes(15);
    // every step of the first saves: opening, locks, the turn, the film, its states, what is told of it
    while at < 130 {
        let mut v: Vec<_> = (1..3u64).map(|k| child(&d, &format!("{k}-{at}"), 2, None, at + k - 1, k == 2)).collect();
        for (k, c) in v.iter_mut().enumerate() {
            deaths += ended(c, &d, &format!("{}-{at}", k + 1), until).signal().is_some() as usize;
        }
        whole(&d, &format!("after {at}"));
        at += 2
    }
    assert!(ended(&mut steady, &d, "0-steady", until).success(), "{}", std::fs::read_to_string(d.join("err-0-steady")).unwrap());
    let n = whole(&d, "at the end");
    assert!(deaths > 60 && n >= 40, "{deaths} died, {n} saves");
    let left: Vec<String> = std::fs::read_dir(shared::folder(&d.join("film.pounce"))).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".taking") || n == "turn").collect();
    assert!(left.is_empty(), "{left:?}");
}
/// The clock of the storage goes wrong: every claim is of an hour ago, or of a time to come, again and again, while four computers of one name save. Nothing that was saved is lost,
/// and nobody who says that they are there is taken for gone.
#[test]
fn clocks_that_are_wrong() {
    let d = dir("clocks");
    let _a = film_in(&d);
    let folder = shared::folder(&d.join("film.pounce"));
    let mut v: Vec<_> = (0..4).map(|k| child(&d, &format!("{k}-x"), 12, Some(&format!("mac-{k}")), 0, false)).collect();
    let mut n = 0u32;
    let until = minutes(10);
    while Instant::now() < until && !v.iter_mut().all(|c| c.try_wait().unwrap().is_some()) {
        n += 1;
        let at = if n % 2 == 0 { SystemTime::now() - Duration::from_secs(3600) } else { SystemTime::now() + Duration::from_secs(3600) };
        let files = std::fs::read_dir(&folder).into_iter().flatten().flatten().map(|e| e.path()).map(|p| if p.is_dir() { p.join("who") } else { p });
        for f in files {
            if let Ok(f) = std::fs::File::options().write(true).open(f) {
                let _ = f.set_modified(at);
            }
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    for (k, mut c) in v.into_iter().enumerate() {
        assert!(ended(&mut c, &d, &format!("{k}-x"), until).success(), "{k}: {}", std::fs::read_to_string(d.join(format!("err-{k}-x"))).unwrap());
    }
    assert!(n > 5 && whole(&d, "clocks") == 48);
}
/// Somebody who has not seen what was saved last writes over it (a program that notes nothing of numbers): it is found at the next look; what it changed of what it
/// was made from is asked, what it did not know holds. Decided, the film holds what was decided, and what lost is kept.
#[test]
fn written_over_by_somebody_who_had_not_seen_it() {
    let (f, m, a, b) = shared_film("unseen");
    let mut theirs = load_project(&f).unwrap();
    for i in 0..3 {
        a.edit("bin", "", |p| { let id = p.new_id(); p.bins.push(Bin { id, name: format!("of Ann {i}"), ..Default::default() }); Ok(()) }).unwrap();
        note(&a, m[i], "Ann");
        a.save(None).unwrap();
    }
    b.refresh(&none).unwrap();
    // (read before that, written after it)
    theirs.media_mut(m[6]).unwrap().notes = "of somebody".into();
    serialize::save_project(&theirs, &f).unwrap();
    note(&b, m[7], "Bo");
    let e = format!("{:#}", b.save(None).unwrap_err());
    assert!(e.contains("others have saved other values"), "{e}");
    let r = b.refresh(&none).unwrap();
    let asked: Vec<String> = r.open.iter().map(|c| format!("{} {}", c.object, c.field)).collect();
    assert!(r.strange && asked == [format!("media:{} notes", m[6])], "{:?}", r.open);
    let r = b.refresh(&|_| Some(Side::Theirs)).unwrap();
    assert!(r.open.is_empty() && r.kept.iter().any(|k| k.0 == Side::Ours), "{r:?}");
    b.save(None).unwrap_or_else(|e| panic!("{e:#}"));
    let p = load_project(&f).unwrap();
    assert_eq!([0, 1, 2, 6, 7].map(|i| notes(&p, m[i])), ["Ann", "Ann", "Ann", "of somebody", "Bo"]);
    assert_eq!(p.bins.len(), 3);
    a.refresh(&none).unwrap();
    assert!(!a.dirty() && a.snapshot().bins.len() == 3 && notes(&a.snapshot(), m[6]) == "of somebody");
}
/// Somebody writes the film in the moment in which a save comes to its end: what they wrote is found at the next look, shared or not; shared, what it changed is asked.
#[test]
fn written_while_a_save_comes_to_its_end() {
    for share in [true, false] {
        let (f, m, a, b) = shared_film(&format!("at-its-end-{share}"));
        drop(b);
        if !share {
            a.stop_sharing().unwrap();
        }
        // (told of a save: the film has its name, and the save is not over)
        static AT: std::sync::Mutex<Option<(PathBuf, Id)>> = std::sync::Mutex::new(None);
        serialize::on_saved(|p, text| {
            let Some((f, m)) = AT.lock().unwrap().take_if(|x| x.0 == p) else { return };
            let v: serde_json::Value = serde_json::from_slice(text).unwrap();
            let mut p = serialize::project_from_str(&v.to_string(), None).unwrap();
            p.media_mut(m).unwrap().notes = "of somebody".into();
            std::fs::write(&f, serialize::project_bytes(&p, f.parent()).unwrap()).unwrap();
        });
        note(&a, m[0], "Ann");
        *AT.lock().unwrap() = Some((f.clone(), m[5]));
        a.save(None).unwrap();
        assert!(AT.lock().unwrap().is_none() && a.changed_on_disk().is_some(), "{share}: it is seen");
        note(&a, m[1], "Ann again");
        let r = a.save(None);
        assert!(r.is_err(), "{share}");
        if share {
            let e = format!("{:#}", r.unwrap_err());
            assert!(e.contains(&format!("media:{}", m[5])), "{e}");
            a.refresh(&|_| Some(Side::Theirs)).unwrap();
            a.save(None).unwrap();
        }
        let p = load_project(&f).unwrap();
        assert_eq!(notes(&p, m[5]), "of somebody", "{share}");
        assert_eq!(notes(&p, m[1]) == "Ann again", share);
    }
}
/// Somebody who knows nothing of turns (a version before, another program) writes the film while others save: what they wrote comes in, and nothing of theirs is written over.
#[test]
fn somebody_without_a_turn_all_the_time() {
    let d = dir("intruder");
    let _a = film_in(&d);
    let f = d.join("film.pounce");
    let mut v: Vec<_> = (0..2).map(|k| child(&d, &format!("{k}-x"), 20, None, 0, false)).collect();
    let mut wrote = vec![];
    let mut n = 0;
    // (as long as they save, but not for ever: once a save takes longer than its pause it could never come about, and the film only grows)
    let until = minutes(10);
    while n < 150 && !v.iter_mut().all(|c| c.try_wait().unwrap().is_some()) {
        // (read, changed and written in one go, as a program does that looks whether it is still the one that it has read)
        let was = Seen::of(&f);
        if let Ok(mut p) = load_project(&f) {
            let id = p.new_id() + 1_000_000 + n;
            p.next_id = id + 1;
            p.bins.push(Bin { id, name: format!("intruder/{n}"), ..Default::default() });
            let text = serialize::project_bytes(&p, None).unwrap();
            if let Ok(o) = Output::create(&f, Taken::OnlyOrFail(was)) {
                o.write_all_at(text.as_bytes(), 0).unwrap();
                if o.commit_exactly().is_ok() {
                    wrote.push(format!("intruder/{n}"));
                }
            }
        }
        n += 1;
        std::thread::sleep(Duration::from_millis(60));
    }
    for (k, mut c) in v.into_iter().enumerate() {
        assert!(ended(&mut c, &d, &format!("{k}-x"), until).success(), "{k}: {}", std::fs::read_to_string(d.join(format!("err-{k}-x"))).unwrap());
    }
    // (what it wrote over itself, between its look and its name, is its own affair: those that share lose nothing of each other, and of it only what it wrote over)
    let p = load_project(&f).unwrap();
    let there: BTreeSet<&str> = p.bins.iter().map(|b| b.name.as_str()).collect();
    let lost: Vec<&String> = wrote.iter().filter(|w| !there.contains(w.as_str())).collect();
    assert!(!wrote.is_empty() && lost.is_empty(), "of {} lost {lost:?}", wrote.len());
}
