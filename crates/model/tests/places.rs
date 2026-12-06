//! Files outside of a project: every place is known, a moved folder is found, volumes of another name are mapped.
use pn_base::*;
use pn_model::places::{Place, Rule, Rules, list, rename};
use pn_model::serialize::{load_project, project_bytes, project_from_str, save_project};
use pn_model::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn tmp(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-places-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// A project that names a file everywhere one can be named; all of them below `root`.
fn full(root: &str) -> Project {
    let f = |n: &str| format!("{root}/{n}");
    let lut = |n: &str| ColorPipeline { mode: PipelineMode::Lut, lut: f(n), look: f("look.cube"), ..Default::default() };
    let mut p = Project { lut_dirs: vec![f("luts")], ..Default::default() };
    let m = p.add_media(MediaItem { path: f("a.mov"), proxy_path: f("a_proxy.mov"), pipeline: lut("media.cube"), ..Default::default() });
    let mut fx = Effect::new(p.new_id(), "lut");
    fx.params.set_text("path", &f("fx.cube"));
    let node = |p: &mut Project, n: &str| {
        let mut x = Node { id: p.new_id(), kind: NodeType::Fx, fx: "lut".into(), ..Default::default() };
        x.params.set_text("path", &f("nodefx.cube"));
        Arc::new(Grade { nodes: vec![Node { id: p.new_id(), lut: f(n), ..Default::default() }, x], pipeline: lut("grade.cube"), ..Default::default() })
    };
    let (g, v, t, s, b) = (node(&mut p, "clip.cube"), node(&mut p, "version.cube"), node(&mut p, "timeline.cube"), node(&mut p, "still.cube"), node(&mut p, "group.cube"));
    let c = Clip { id: p.new_id(), media: m, dur: Time::SECOND, grade: Some(g), versions: vec![v], fx: vec![fx], ..Default::default() };
    let lut_fx = |p: &mut Project, n: &str| {
        let mut x = Effect::new(p.new_id(), "lut");
        x.params.set_text("path", &f(n));
        vec![x]
    };
    let tr = Track { id: p.new_id(), clips: vec![Arc::new(c)], fx: lut_fx(&mut p, "track.cube"), ..Default::default() };
    let room = |p: &mut Project, n: &str| {
        let mut x = Effect::new(p.new_id(), "convolution");
        x.params.set_text("ir", &f(n));
        vec![x]
    };
    let heard = Clip { id: p.new_id(), media: m, dur: Time::SECOND, afx: room(&mut p, "clip.wav"), ..Default::default() };
    let at = Track { id: p.new_id(), kind: TrackKind::Audio, clips: vec![Arc::new(heard)], afx: room(&mut p, "track.wav"), ..Default::default() };
    let bus = Bus { id: p.new_id(), afx: room(&mut p, "bus.wav"), ..Default::default() };
    let master_fx = room(&mut p, "main.wav");
    let whole = lut_fx(&mut p, "whole.cube");
    p.add_sequence(Sequence { fx: whole, video: vec![Arc::new(tr)], audio: vec![Arc::new(at)], buses: vec![Arc::new(bus)], master_fx, grade: Some(t), ..Default::default() });
    let id = p.new_id();
    p.stills.push(Still { id, name: "s".into(), album: String::new(), grade: s, image_path: f("still.tif"), source_clip: 0, sizing: ParamSet::default(), time: Time::ZERO, frame: (0, 0) });
    let id = p.new_id();
    let two = GroupVersion { name: "2".into(), pre: Some(b.clone()), post: Some(b.clone()) };
    let fx = lut_fx(&mut p, "groupfx.cube");
    p.groups.push(GradeGroup { id, name: "g".into(), pre: Some(b.clone()), post: Some(b), versions: vec![two], version: "1".into(), fx, white: None, by_ai: Default::default() });
    p.camera_rules.push(CameraRule { matches: "nlog".into(), pipeline: lut("rule.cube") });
    p.color.defaults = lut("default.cube");
    let id = p.new_id();
    let mut j = RenderJob { id, ..Default::default() };
    j.params.set_text("location", &f("out"));
    p.queue.push(j);
    p.draft.params.set_text("location", &f("draft"));
    p.draft.params.set_text("cover", &f("cover.png"));
    p.draft.params.set_text("watermark", &f("logo.png"));
    p.luts = ["clip.cube", "nodefx.cube"].map(|n| LutFile { path: f(n), content: 7 }).to_vec();
    p
}
/// `cargo test -p pn-model --test places -- --ignored` makes the fixture of the current form anew.
#[test]
#[ignore = "writes a fixture"]
fn write_fixture() {
    let mut p = full("/Volumes/CARD");
    p.name = "Fixture".into();
    p.uuid = "0123456789abcdef".into();
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    std::fs::write(d.join(format!("{}.{}.pounce", p.version, p.minor)), project_bytes(&p, None).unwrap()).unwrap();
}
/// Nothing that names a file is left out: after renaming, no old name is anywhere in the file.
#[test]
fn every_place_is_known() {
    let mut p = full("/OLD");
    let before = p.clone();
    let all = list(&p);
    for k in [Place::Media, Place::Proxy, Place::Lut, Place::Picture, Place::Response, Place::LutFolder, Place::Render] {
        assert!(all.keys().any(|x| x.0 == k), "{k:?}");
    }
    let n = rename(&mut p, |_, s| s.strip_prefix("/OLD").map(|r| format!("/NEW{r}")));
    assert!(n >= 32, "{n}");
    let text = project_bytes(&p, None).unwrap();
    assert!(!text.contains("/OLD"), "{}", text.lines().filter(|l| l.contains("/OLD")).collect::<Vec<_>>().join("\n"));
    rename(&mut p, |_, s| s.strip_prefix("/NEW").map(|r| format!("/OLD{r}")));
    assert_eq!(p, before);
    // what a LUT held that nothing names is called as it was: it is forgotten
    let mut q = before.clone();
    q.luts.push(LutFile { path: "/OLD/gone.cube".into(), content: 8 });
    rename(&mut q, |_, s| s.strip_prefix("/OLD").map(|r| format!("/NEW{r}")));
    assert_eq!(q.luts.iter().map(|l| &l.path[..]).collect::<Vec<_>>(), ["/NEW/clip.cube", "/NEW/nodefx.cube"]);
    // what is not renamed stays shared
    let mut q = before.clone();
    assert_eq!(rename(&mut q, |_, _| None), 0);
    assert!(q.media.iter().all(|(k, m)| Arc::ptr_eq(m, &before.media[k])) && q.sequences.iter().all(|(k, s)| Arc::ptr_eq(s, &before.sequences[k])));
}
#[test]
fn a_moved_folder_is_found() {
    let d = tmp("moved");
    let root = d.join("Film");
    for f in ["a.mov", "a_proxy.mov", "clip.cube", "look.cube", "still.tif", "media.cube", "grade.cube", "fx.cube"] {
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join(f), f).unwrap();
    }
    let p = full(&root.to_string_lossy());
    save_project(&p, &root.join("Film.pounce")).unwrap();
    let to = d.join("elsewhere/Film 2");
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::rename(&root, &to).unwrap();
    let q = load_project(&to.join("Film.pounce")).unwrap();
    let t = to.to_string_lossy();
    let m = q.media.values().next().unwrap();
    assert_eq!((m.path.as_str(), m.offline), (&*format!("{t}/a.mov"), false));
    assert_eq!(m.proxy_path, format!("{t}/a_proxy.mov"));
    assert_eq!(m.pipeline.lut, format!("{t}/media.cube"));
    let c = q.active().unwrap().video[0].clips[0].clone();
    assert_eq!(c.grade.as_ref().unwrap().nodes[0].lut, format!("{t}/clip.cube"));
    assert_eq!(c.fx[0].params.text("path"), format!("{t}/fx.cube"));
    assert_eq!(q.luts[0].path, format!("{t}/clip.cube"));
    assert_eq!(q.stills[0].image_path, format!("{t}/still.tif"));
    // what did not move is where it was
    assert_eq!(c.versions[0].nodes[0].lut, root.join("version.cube").to_string_lossy());
    // the notes of the folder are not content: saving in the same place gives the same bytes
    let a = std::fs::read(to.join("Film.pounce")).unwrap();
    save_project(&q, &to.join("Film.pounce")).unwrap();
    let b = std::fs::read(to.join("Film.pounce")).unwrap();
    save_project(&load_project(&to.join("Film.pounce")).unwrap(), &to.join("Film.pounce")).unwrap();
    assert_eq!(b, std::fs::read(to.join("Film.pounce")).unwrap());
    assert_ne!(a, b);
    std::fs::remove_dir_all(d).unwrap();
}
/// Names in a file that travels are relative: they count from the folder of the file.
#[test]
fn relative_names() {
    let d = tmp("relative");
    std::fs::create_dir_all(d.join("LUTs")).unwrap();
    std::fs::write(d.join("LUTs/a.cube"), "x").unwrap();
    let mut p = full("/OLD");
    rename(&mut p, |k, s| Some(format!("{}/{}", if k == Place::Lut { "LUTs" } else { "Media" }, file_name(s))));
    let q = project_from_str(&project_bytes(&p, None).unwrap(), Some(&d)).unwrap();
    assert_eq!(q.draft.params.text("watermark"), d.join("Media/logo.png").to_string_lossy());
    assert!(list(&q).keys().all(|(_, s)| Path::new(s).starts_with(&d)), "{:?}", list(&q));
    assert!(q.media.values().all(|m| m.offline));
    std::fs::remove_dir_all(d).unwrap();
}
#[test]
fn rules_map_volumes() {
    let r = Rules { map: vec![Rule { from: "/Volumes/A".into(), to: "/Volumes/B".into() }, Rule { from: "/Volumes/A/day 2".into(), to: "/Users/x/two".into() }] };
    r.check().unwrap();
    assert_eq!(r.map("/Volumes/A/day 2/c.mov"), [PathBuf::from("/Users/x/two/c.mov"), PathBuf::from("/Volumes/B/day 2/c.mov")]);
    assert_eq!(r.map("/Volumes/A/day 1/c.mov"), [PathBuf::from("/Volumes/B/day 1/c.mov")]);
    // a name that only begins alike is another volume
    assert!(r.map("/Volumes/AB/c.mov").is_empty());
    assert!(Rules { map: vec![Rule { from: "/".into(), to: "/x".into() }] }.check().is_err());
    assert!(Rules { map: vec![Rule { from: "A".into(), to: "/x".into() }] }.check().is_err());
}
#[test]
fn records_survive_files_and_damage_is_repaired() {
    let mut p = full("/OLD");
    let id = p.active_sequence;
    let s = p.seq_mut(id).unwrap();
    s.comments.push(Comment {
        uid: "c1".into(),
        t: Time::SECOND,
        author: "A".into(),
        at: 5,
        text: "darker".into(),
        shapes: vec![Drawing { kind: DrawingKind::Arrow, points: vec![[0.1, 0.1], [0.5, 0.5]], ..Default::default() }],
        replies: vec![Reply { uid: "r1".into(), text: "done".into(), ..Default::default() }],
        ..Default::default()
    });
    p.notes = "n".into();
    p.vars.insert("client".into(), "ACME".into());
    p.folders.media = "Media".into();
    let m = *p.media.keys().next().unwrap();
    let x = p.media_mut(m).unwrap();
    (x.good, x.limit) = (true, Some([Time::SECOND, Time::SECOND * 2]));
    x.fields.insert("scene".into(), "4".into());
    p.snapshots.push(Snapshot { uid: "s".into(), name: "first".into(), at: 9, hash: "0".into(), state: Arc::new(serde_json::json!({"a": 1})), ..Default::default() });
    assert_eq!(pn_model::validate::validate(&p), Vec::<String>::new());
    let mut q = project_from_str(&project_bytes(&p, None).unwrap(), None).unwrap();
    q.foreign = p.foreign.clone();
    for m in q.media.values_mut() {
        Arc::make_mut(m).offline = false;
    }
    assert_eq!(q, p);
    // damage
    let s = p.seq_mut(id).unwrap();
    s.comments[0].t = Time(-5);
    s.comments[0].shapes.push(Drawing::default());
    p.media_mut(m).unwrap().limit = Some([Time::SECOND, Time::ZERO]);
    let e = pn_model::validate::validate(&p);
    assert!(e.iter().any(|e| e.contains("comment")) && e.iter().any(|e| e.contains("empty range")), "{e:?}");
    pn_model::validate::repair(&mut p);
    assert_eq!(pn_model::validate::validate(&p), Vec::<String>::new());
    assert_eq!((p.seq(id).unwrap().comments[0].shapes.len(), p.media[&m].limit), (1, None));
}
/// A subclip cannot be trimmed, slipped or placed beyond its range; a lifted limit gives the whole file back.
#[test]
fn subclips_keep_their_range() {
    use pn_model::edit as ed;
    let r = FrameRate::new(25, 1);
    let f = |n| r.from_frame(n);
    let mut p = Project::default();
    let v = VideoStream { width: 64, height: 64, rate: r, frames: 1000, duration: f(1000), ..Default::default() };
    let m = p.add_media(MediaItem { name: "m".into(), path: "/m".into(), info: MediaInfo { video: vec![v], duration: f(1000), ..Default::default() }, limit: Some([f(100), f(200)]), ..Default::default() });
    let t = Track { id: p.new_id(), ..Default::default() };
    let s = p.add_sequence(Sequence { rate: r, width: 64, height: 64, video: vec![Arc::new(t)], ..Default::default() });
    let spec = ed::SourceSpec { media: m, ..Default::default() };
    ed::place(&mut p, s, &spec, ed::PlaceMode::Append, Time::ZERO, None, None, None).unwrap();
    let c = p.seq(s).unwrap().video[0].clips[0].clone();
    assert_eq!((c.src_in, c.dur), (f(100), f(100)), "the whole subclip");
    assert_eq!((ed::handle_head(&p, &c), ed::handle_tail(&p, &c)), (Time::ZERO, Time::ZERO));
    p.media_mut(m).unwrap().limit = None;
    assert_eq!((ed::handle_head(&p, &c), ed::handle_tail(&p, &c)), (f(100), f(800)));
}
