//! `validate_edit` agrees with `validate` on every edit of a sound project, harmless or damaging.
mod common;
use common::*;
use pn_base::*;
use pn_model::edit::*;
use pn_model::validate::{validate, validate_edit};
use pn_model::*;
use std::sync::Arc;

/// Two timelines with linked clips, a nested timeline, graded clips, markers, a group, a bin and a still.
fn world() -> Project {
    let mut p = Project::default();
    let r = FrameRate::new(25, 1);
    let m = footage(&mut p, r, 2000, 1);
    let inner = new_sequence(&mut p, "inner", r, 1920, 1080, 1, 1).unwrap();
    place(&mut p, inner, &media(m), PlaceMode::Append, Time::ZERO, None, None, None).unwrap();
    let s = new_sequence(&mut p, "main", r, 1920, 1080, 2, 2).unwrap();
    for k in 0..12 {
        place(&mut p, s, &media(m), PlaceMode::Overwrite, r.from_frame(k * 2100), None, None, None).unwrap();
    }
    p.active_sequence = s;
    let (g, b, st, mk, n, w) = (p.new_id(), p.new_id(), p.new_id(), p.new_id(), p.new_id(), p.new_id());
    p.groups.push(GradeGroup { id: g, name: "g".into(), ..Default::default() });
    p.bins.push(Bin { id: b, name: "b".into(), ..Default::default() });
    p.stills.push(Still { id: st, ..Default::default() });
    let grade = Grade { nodes: vec![Node { id: n, inputs: vec![0], windows: vec![Window { id: w, ..Default::default() }], ..Default::default() }], output: n, ..Default::default() };
    let t = p.sequences[&s].video[0].id;
    let c = &mut p.track_mut(s, t).unwrap().clips[3];
    let c = Arc::make_mut(c);
    c.grade = Some(Arc::new(grade));
    c.group = g;
    c.markers.push(Marker { id: mk, ..Default::default() });
    assert_eq!(validate(&p), Vec::<String>::new());
    p
}
fn agrees(b: &Project, what: &str, f: impl FnOnce(&mut Project)) -> bool {
    let mut a = b.clone();
    f(&mut a);
    let (full, quick) = (validate(&a), validate_edit(b, &a));
    assert_eq!(full, quick, "{what}");
    full.is_empty()
}
#[test]
fn damage_is_found_wherever_it_is() {
    let p = world();
    let main = p.active_sequence;
    let inner = *p.sequences.keys().find(|k| **k != main).unwrap();
    let (v, au) = (p.sequences[&main].video[0].id, p.sequences[&main].audio[0].id);
    let clips = |p: &Project, s: Id, t: Id| p.sequences[&s].track(t).unwrap().clips.clone();
    let cv = clips(&p, main, v);
    let ca = clips(&p, main, au);
    let ci = p.sequences[&inner].video[0].clips[0].clone();
    let clip = move |p: &mut Project, i: usize, f: &dyn Fn(&mut Clip)| f(Arc::make_mut(&mut p.track_mut(main, v).unwrap().clips[i]));
    let bad = |what: &str, f: &dyn Fn(&mut Project)| assert!(!agrees(&p, what, |p| f(p)), "{what} must be an error");
    bad("id of a clip on a track that did not change", &|p| clip(p, 2, &|c| c.id = ca[2].id));
    bad("id of a clip of another timeline", &|p| clip(p, 2, &|c| c.id = ci.id));
    bad("id of a clip further on, same track", &|p| clip(p, 2, &|c| c.id = cv[9].id));
    bad("id of a bin", &|p| { let b = p.bins[0].id; clip(p, 2, &|c| c.id = b) });
    bad("id of a still", &|p| { let b = p.stills[0].id; clip(p, 2, &|c| c.id = b) });
    bad("id of a medium", &|p| { let b = *p.media.keys().next().unwrap(); clip(p, 2, &|c| c.id = b) });
    bad("id of a track", &|p| clip(p, 2, &|c| c.id = au));
    bad("id not handed out", &|p| { let n = p.next_id; clip(p, 2, &|c| c.id = n) });
    bad("id 0", &|p| clip(p, 2, &|c| c.id = 0));
    bad("marker with the id of a clip", &|p| clip(p, 2, &|c| c.markers.push(Marker { id: ca[1].id, ..Default::default() })));
    bad("timeline marker with the id of a clip", &|p| p.seq_mut(main).unwrap().markers.push(Marker { id: ca[1].id, ..Default::default() }));
    bad("the same clip twice", &|p| { let t = p.track_mut(main, v).unwrap(); let c = t.clips[0].clone(); t.clips.push(c) });
    bad("a clip that also stays on its track", &|p| p.track_mut(main, au).unwrap().clips.insert(0, cv[0].clone()));
    bad("the same track twice", &|p| { let s = p.seq_mut(main).unwrap(); let t = s.video[0].clone(); s.video.push(t) });
    bad("a track in the wrong list", &|p| { let s = p.seq_mut(main).unwrap(); let t = s.audio[0].clone(); s.video.push(t) });
    bad("a track that also stays in the other timeline", &|p| { let t = p.sequences[&main].video[0].clone(); p.seq_mut(inner).unwrap().video.push(t) });
    bad("overlap", &|p| clip(p, 4, &|c| c.dur = c.dur * 3));
    bad("unsorted", &|p| p.track_mut(main, v).unwrap().clips.swap(1, 2));
    bad("off the grid", &|p| clip(p, 4, &|c| c.start += Time(1)));
    bad("no duration", &|p| clip(p, 4, &|c| c.dur = Time::ZERO));
    bad("missing medium", &|p| clip(p, 4, &|c| c.media = 999_999));
    bad("medium removed under clips", &|p| { let k = *p.media.keys().next().unwrap(); p.media.remove(&k); });
    bad("group removed under a clip", &|p| p.groups.clear());
    bad("group replaced", &|p| { let n = p.new_id(); p.groups[0].id = n });
    bad("timeline removed while active", &|p| { p.sequences.remove(&main); });
    bad("next_id lowered", &|p| p.next_id -= 5);
    bad("rate changed under clips", &|p| p.seq_mut(main).unwrap().rate = FrameRate::new(30000, 1001));
    bad("link of another timeline", &|p| clip(p, 4, &|c| c.link = ci.link.max(1)));
    bad("new link in two timelines", &|p| {
        let l = p.new_id();
        clip(p, 4, &|c| c.link = l);
        let t = p.sequences[&inner].video[0].id;
        Arc::make_mut(&mut p.track_mut(inner, t).unwrap().clips[0]).link = l;
    });
    bad("a timeline that contains itself", &|p| clip(p, 4, &|c| { c.kind = ClipKind::Compound; c.media = 0; c.sequence = main }));
    bad("a grade with a cycle", &|p| clip(p, 3, &|c| { let g = Arc::make_mut(c.grade.as_mut().unwrap()); g.nodes[0].inputs = vec![g.nodes[0].id] }));
    bad("a window id not handed out", &|p| { let n = p.next_id; clip(p, 3, &|c| Arc::make_mut(c.grade.as_mut().unwrap()).nodes[0].windows[0].id = n) });
    bad("a still with a broken grade", &|p| Arc::make_mut(&mut p.stills[0].grade).output = 77);
    bad("a medium in a missing bin", &|p| { let k = *p.media.keys().next().unwrap(); p.media_mut(k).unwrap().bin = 555 });
    bad("a timeline in a missing bin", &|p| p.seq_mut(main).unwrap().bin = 555);
    bad("a bin removed", &|p| { let (k, b) = (*p.media.keys().next().unwrap(), p.bins[0].id); p.media_mut(k).unwrap().bin = b; p.bins.clear() });
    bad("a timeline without size", &|p| p.seq_mut(main).unwrap().width = 0);
    bad("a missing active timeline", &|p| p.active_sequence = 424_242);
    bad("a transition longer than the clip before", &|p| {
        clip(p, 4, &|c| c.dur = FrameRate::new(25, 1).from_frame(1));
        let at = p.sequences[&main].track(v).unwrap().clips[4].end();
        clip(p, 5, &|c| { c.start = at; c.head = Some(Transition { dur: FrameRate::new(25, 1).from_frame(40), ..Default::default() }) });
    });
}
#[test]
fn harmless_edits_pass() {
    let p = world();
    let (main, r) = (p.active_sequence, FrameRate::new(25, 1));
    let v = p.sequences[&main].video[0].id;
    let good = |what: &str, f: &dyn Fn(&mut Project)| assert!(agrees(&p, what, |p| f(p)), "{what} is no error");
    good("nothing", &|_| ());
    good("a name", &|p| p.name = "x".into());
    good("a clip name", &|p| Arc::make_mut(&mut p.track_mut(main, v).unwrap().clips[4]).name = "x".into());
    good("a removed clip", &|p| { p.track_mut(main, v).unwrap().clips.remove(4); });
    good("many removed clips", &|p| p.track_mut(main, v).unwrap().clips.retain(|c| c.id % 3 == 0));
    good("a clip swapped for a new one", &|p| { let id = p.new_id(); let c = &mut p.track_mut(main, v).unwrap().clips[4]; let c = Arc::make_mut(c); (c.id, c.link) = (id, 0) });
    good("a clip moved to another track", &|p| { let c = p.track_mut(main, v).unwrap().clips.remove(4); let t = p.sequences[&main].video[1].id; p.track_mut(main, t).unwrap().clips.push(c) });
    good("a removed track", &|p| { p.seq_mut(main).unwrap().video.remove(0); });
    good("tracks in another order", &|p| p.seq_mut(main).unwrap().video.swap(0, 1));
    good("a new track", &|p| { let id = p.new_id(); p.seq_mut(main).unwrap().video.push(Arc::new(Track { id, ..Default::default() })) });
    good("a new timeline", &|p| { new_sequence(p, "third", r, 1920, 1080, 1, 1).unwrap(); });
    good("new media", &|p| { footage(p, r, 10, 1); });
    good("a split", &|p| { split(p, main, r.from_frame(1000), &[], true).unwrap(); });
    good("a ripple trim", &|p| { let c = p.sequences[&main].track(v).unwrap().clips[2].id; trim(p, main, c, false, r.from_frame(-5), true, true).unwrap(); });
}
/// The point of it: an edit of one clip does not look at the others.
#[test]
fn sound_edits_are_proven_without_the_full_check() {
    let p = world();
    let (main, v) = (p.active_sequence, p.sequences[&p.active_sequence].video[0].id);
    let mut a = p.clone();
    Arc::make_mut(&mut a.track_mut(main, v).unwrap().clips[4]).name = "x".into();
    assert!(pn_model::validate::surely_sound(&p, &a));
}
