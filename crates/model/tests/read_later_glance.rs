//! core-scale, "lazy timeline loading": what lists, bins, counts and checks look at of all timelines (`timelines::Glance`, the media that clips use, the
//! places that timelines name) is the same of a film whose timelines are read later as of the film read whole, and reads none of them.
use pn_base::*;
use pn_model::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn dir(name: &str) -> Dir {
    let d = std::env::temp_dir().join(format!("pounce-read-later-glance-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    Dir(d)
}
const R: FrameRate = FrameRate::new(25, 1);
fn media(p: &mut Project, name: &str) -> Id {
    let info = MediaInfo { container: "mov".into(), duration: Time::SECOND * 60, fingerprint: p.next_id as u64, video: vec![VideoStream { width: 1920, height: 1080, rate: R, frames: 1500, ..Default::default() }], ..Default::default() };
    p.add_media(MediaItem { name: name.into(), path: format!("/no/such/disk/{name}"), info, offline: true, ..Default::default() })
}
fn clip(p: &mut Project, m: Id, at: i64) -> Clip {
    Clip { id: p.new_id(), media: m, name: format!("c{at}"), start: R.from_frame(at), dur: R.from_frame(50), ..Default::default() }
}
fn timeline(p: &mut Project, name: &str, video: Vec<Clip>, audio: Vec<Clip>) -> Id {
    let track = |p: &mut Project, kind, v: Vec<Clip>| Arc::new(Track { id: p.new_id(), kind, clips: v.into_iter().map(Arc::new).collect(), ..Default::default() });
    let (v, a) = (track(p, TrackKind::Video, video), track(p, TrackKind::Audio, audio));
    p.add_sequence(Sequence { name: name.into(), rate: R, width: 1280, height: 720, video: vec![v], audio: vec![a], ..Default::default() })
}
/// A film of every kind of thing that a clip can use besides its medium, a timeline in another, markers, albums, bins and a LUT.
fn film() -> Project {
    let mut p = Project { name: "Glance".into(), ..Project::for_new() };
    let ms: Vec<Id> = (0..8).map(|i| media(&mut p, &format!("M{i}.MOV"))).collect();
    let open = { let c = clip(&mut p, ms[0], 0); timeline(&mut p, "Open", vec![c], vec![]) };
    // a picture and its sound: one use
    let link = p.new_id();
    let (mut v, mut a) = (clip(&mut p, ms[1], 0), clip(&mut p, ms[1], 0));
    (v.link, a.link) = (link, link);
    let linked = timeline(&mut p, "Linked", vec![v], vec![a]);
    // a take, a transition that goes by the light of a medium, the key of a node, a second picture of an effect
    let mut c = clip(&mut p, ms[2], 0);
    c.takes = vec![Take { kind: ClipKind::Media, media: ms[3], name: "take".into(), dur: R.from_frame(50), ..Default::default() }];
    let mut t = Transition { kind: "matte_wipe".into(), dur: R.from_frame(12), ..Default::default() };
    pn_model::transition::set_picture(&mut t, Some(ms[4]));
    c.head = Some(t);
    let mut keyed = clip(&mut p, ms[2], 50);
    let mut g = Grade { nodes: vec![Node { id: p.new_id(), ..Default::default() }], ..Default::default() };
    pn_model::mattes::set_matte(&mut g.nodes[0], Some(ms[5]));
    g.nodes[0].lut = "/no/such/disk/look.cube".into();
    keyed.grade = Some(Arc::new(g));
    let mut second = clip(&mut p, ms[2], 100);
    let mut e = Effect::new(p.new_id(), "ofx:com.example.mix");
    pn_model::mattes::set_second(&mut e, Some(ms[6]));
    second.fx.push(e);
    let graded = { let x = clip(&mut p, ms[7], 150); Clip { grade: Some(Arc::new(Grade { nodes: vec![Node { id: p.new_id(), ..Default::default() }], ..Default::default() })), ..x } };
    let many = timeline(&mut p, "Many", vec![c, keyed, second, graded], vec![]);
    // a timeline in another, markers on and off, an album, a multicam timeline, a bin
    let bin = p.new_id();
    p.bins.push(Bin { id: bin, name: "Reels".into(), ..Default::default() });
    let inside = Clip { id: p.new_id(), kind: ClipKind::Compound, sequence: linked, name: "inside".into(), start: R.from_frame(200), dur: R.from_frame(75), ..Default::default() };
    let outer = timeline(&mut p, "Outer", vec![inside], vec![]);
    let (on, off) = (p.new_id(), p.new_id());
    {
        let s = Arc::make_mut(p.sequences.get_mut(&outer).unwrap());
        s.markers = vec![Marker { id: on, t: R.from_frame(3), ..Default::default() }, Marker { id: off, t: R.from_frame(9), off: true, ..Default::default() }];
        s.bin = bin;
        s.multicam = true;
    }
    let album = { let x = clip(&mut p, ms[0], 0); timeline(&mut p, "Album", vec![x], vec![]) };
    Arc::make_mut(p.sequences.get_mut(&album).unwrap()).album = true;
    {
        // (frames with pixels of another shape; effects of sound)
        let fx = Effect::new(p.new_id(), "compressor");
        let s = Arc::make_mut(p.sequences.get_mut(&many).unwrap());
        s.pixels = Some(pixels::Pixels { columns: 640, num: 2, den: 1 });
        let c = clip_at(s, 3);
        c.afx.push(fx);
    }
    p.active_sequence = open;
    assert!(validate::validate(&p).is_empty(), "{:?}", validate::validate(&p));
    p
}
fn clip_at(s: &mut Sequence, i: usize) -> &mut Clip {
    Arc::make_mut(&mut Arc::make_mut(&mut s.video[0]).clips[i])
}
fn read_whole(f: &Path) -> Project {
    let g = f.with_extension("whole.pounce");
    std::fs::write(&g, std::fs::read(f).unwrap()).unwrap();
    let p = serialize::load_project(&g).unwrap();
    assert_eq!(p.sequences.unread(), 0);
    std::fs::remove_file(&g).unwrap();
    p
}

/// Of every timeline that is not read: its glance, the media that its clips use (with a picture and its sound as one use), the places that it names.
#[test]
fn what_is_looked_at_of_all_timelines_is_their_text_and_reads_none() {
    let d = dir("all");
    let f = d.0.join("glance.pounce");
    Document::new(film()).save(Some(&f)).unwrap();
    let whole = read_whole(&f);
    let lazy = serialize::load_project(&f).unwrap();
    let unread = lazy.sequences.unread();
    assert_eq!(unread, whole.sequences.len() - 1, "read later");
    let (a, b): (Vec<_>, Vec<_>) = (lazy.sequences.glances().collect(), whole.sequences.glances().collect());
    assert_eq!(a, b, "at a glance");
    assert!(a.iter().any(|g| g.multicam && g.marks == 1 && g.bin != 0) && a.iter().any(|g| g.album), "{a:?}");
    let mut used: Vec<_> = use_counts(&lazy).into_iter().collect();
    let mut all: Vec<_> = use_counts(&whole).into_iter().collect();
    used.sort();
    all.sort();
    assert_eq!(used, all, "the media that clips use");
    assert!(all.len() >= 8, "every medium is used: {all:?}");
    assert_eq!(places::list(&lazy), places::list(&whole), "the places that it names");
    assert!(places::list(&whole).keys().any(|k| k.1.ends_with("look.cube")));
    // how large it is, and what every clip shows
    let (a, b): (Vec<timelines::Counts>, Vec<_>) = (lazy.sequences.counts().collect(), whole.sequences.counts().collect());
    assert_eq!(a, b, "counted");
    let sum = |f: fn(&timelines::Counts) -> usize| a.iter().map(f).sum::<usize>();
    assert_eq!((sum(|n| n.tracks), sum(|n| n.clips), sum(|n| n.effects), sum(|n| n.nodes)), (10, 9, 2, 2), "{a:?}");
    for id in whole.sequences.keys() {
        // (`plain` is a hint of how it was found)
        let of = |p: &Project| p.sequences.clip_uses(id).iter().map(|u| timelines::ClipUse { plain: true, ..u.clone() }).collect::<Vec<_>>();
        assert_eq!(of(&lazy), of(&whole), "timeline {id}");
    }
    assert!(lazy.sequences.glances().any(|g| g.stored() == (640, 720)));
    assert_eq!(lazy.sequences.unread(), unread, "none was read for it");
    // by what their file has they are known again until somebody changes them, read or not
    let id = *lazy.sequences.all_keys().find(|k| !lazy.sequences.is_read(k)).unwrap();
    let (mark, mut q) = (lazy.sequences.mark(&id).unwrap(), lazy.clone());
    assert!(lazy.seq(id).is_some() && lazy.sequences.mark(&id) == Some(mark));
    q.seq_mut(id).unwrap().name = "Another".into();
    assert_eq!(q.sequences.mark(&id), None);
    assert!(lazy.sequences.others(&lazy.sequences).next().is_none() && q.sequences.others(&lazy.sequences).eq([&id]));
}

/// The history puts older states away (`past`) with the timelines that they have not read as they are, and gives them back so.
#[test]
fn the_history_puts_away_what_is_not_read_as_it_is() {
    let d = dir("past");
    let f = d.0.join("glance.pounce");
    Document::new(film()).save(Some(&f)).unwrap();
    let doc = Document::default();
    doc.open(&f).unwrap();
    let first = doc.snapshot();
    let unread = first.sequences.unread();
    assert!(unread > 0);
    let (a, clip) = (first.active_sequence, first.active().unwrap().video[0].clips[0].id);
    for i in 0..6 {
        doc.edit("Rename", "", |p| Ok(p.clip_mut(a, clip)?.name = format!("named {i}"))).unwrap();
    }
    // (no room for a state as it is: every one is packed now)
    doc.set_undo_limits(UndoLimits { window: 0, ..Default::default() });
    assert!(doc.undo_trouble().window < 6, "packed: {:?}", doc.undo_trouble());
    assert_eq!(doc.snapshot().sequences.unread(), unread, "put away without being read");
    while doc.undo() {}
    let back = doc.snapshot();
    assert_eq!(back.sequences.unread(), unread, "given back as it was");
    assert_eq!(back.sequences.len(), first.sequences.len());
    assert_eq!(back.active().unwrap().video[0].clips[0].name, first.active().unwrap().video[0].clips[0].name);
    assert!(serialize::project_bytes(&back, f.parent()).unwrap() == serialize::project_bytes(&first, f.parent()).unwrap(), "the first state");
    while doc.redo() {}
    assert_eq!(doc.snapshot().active().unwrap().video[0].clips[0].name, "named 5");
    assert_eq!(doc.snapshot().sequences.unread(), unread);
}

/// A film read later, every timeline of it read when it is used, is written again as it was read, and as the film read whole is: also with what hands
/// did to the places of its things (`went`, which equality of timelines does not look at).
#[test]
fn every_timeline_read_later_is_written_as_it_was_read() {
    let d = dir("again");
    let f = d.0.join("glance.pounce");
    Document::new(film()).save(Some(&f)).unwrap();
    let text = std::fs::read_to_string(&f).unwrap();
    assert!(text.contains("\"rel\": "), "what hands did is in the file");
    let whole = read_whole(&f);
    assert!(serialize::project_bytes(&whole, f.parent()).unwrap() == text, "read whole and written again");
    let lazy = serialize::load_project(&f).unwrap();
    assert!(lazy.sequences.unread() > 0);
    lazy.sequences.values().for_each(drop);
    assert_eq!(lazy.sequences.unread(), 0);
    assert!(serialize::project_bytes(&lazy, f.parent()).unwrap() == text, "every timeline read later, written again");
}

/// A place that gets another name (`places::rename`: what the rules of this Mac, a package or the farm do) reads only the timelines that name it; the
/// others stay unread, and what they name is known of their text.
#[test]
fn a_place_named_again_reads_only_the_timelines_that_name_it() {
    let d = dir("rename");
    let f = d.0.join("glance.pounce");
    Document::new(film()).save(Some(&f)).unwrap();
    let mut p = serialize::load_project(&f).unwrap();
    let unread = p.sequences.unread();
    let to = "/no/such/disk/elsewhere/look.cube";
    let n = places::rename(&mut p, |k, s| (k == places::Place::Lut && s.ends_with("/look.cube")).then(|| to.to_string()));
    assert_eq!(n, 1, "one node names it");
    assert_eq!(p.sequences.unread(), unread - 1, "only the timeline with the LUT is read");
    assert!(places::list(&p).keys().any(|k| k.1 == to));
    assert_eq!(places::rename(&mut p, |_, _| None), 0);
    assert_eq!(p.sequences.unread(), unread - 1, "nothing that changes: nothing is read");
}
