//! Photographs that are developed together, in the window: what the colour desk changes of a photo in a set is the set, the node panel shows it, and one click
//! makes it the photo alone. Clips of film are as ever.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::json;
use std::sync::Arc;

type Id = pn_base::Id;
struct Rig {
    sh: Shell,
    h: Headless,
    /// Two photos of a set, one that is in none.
    c: [Id; 3],
    group: Id,
}
impl Rig {
    fn new(album: bool) -> Rig {
        pn_ui::i18n::set_lang(pn_ui::prelude::Lang::En);
        let mut p = Project { name: "T".into(), ..Default::default() };
        let mut c = [0; 3];
        let clips: Vec<Arc<Clip>> = (0..3)
            .map(|i| {
                let info = MediaInfo { container: "image".into(), video: vec![VideoStream { codec: "image".into(), width: 600, height: 400, frames: 1, par: 1.0, ..Default::default() }], ..Default::default() };
                let m = p.add_media(MediaItem { name: format!("{i}.jpg"), path: format!("/nowhere/{i}.jpg"), info, offline: true, ..Default::default() });
                c[i] = p.new_id();
                Arc::new(Clip { id: c[i], media: m, name: format!("c{i}"), start: Time::SECOND * i as i64, dur: Time::SECOND, ..Default::default() })
            })
            .collect();
        let t = Arc::new(Track { id: p.new_id(), kind: TrackKind::Video, clips, ..Default::default() });
        p.active_sequence = p.add_sequence(Sequence { name: "A".into(), width: 600, height: 400, album, video: vec![t], ..Default::default() });
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = Page::Color;
        let mut h = Headless::new(2400.0, 2300.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, c, group: 0 };
        r.settle();
        let call = |r: &mut Rig, a: serde_json::Value| r.sh.s.app.call(&pn_commands::Ctx::none(), "grade_group", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}")).json;
        let o = call(&mut r, json!({"op": "add", "clips": [format!("clip:{}", c[0]), format!("clip:{}", c[1])]}));
        r.group = pn_commands::id_of(&o["group"]).unwrap();
        call(&mut r, json!({"op": "grade", "group": o["group"], "side": "after"}));
        r.settle();
        r
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..4 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
        h.settle(0.5, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn select(&mut self, clip: Id) {
        self.sh.s.sel.clear();
        self.sh.s.sub.clear();
        self.sh.s.sel.add(Obj::Clip(clip));
        self.sh.s.hold();
        self.settle();
    }
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", self.h.dump());
        }
        self.settle();
    }
    /// A drag in the photo, in shares of the place where it is.
    fn drag(&mut self, a: [f32; 2], b: [f32; 2]) {
        let v = self.h.tree().find("viewer/program").unwrap_or_else(|| panic!("{}", self.h.dump())).rect;
        let to = |p: [f32; 2]| (v.x + p[0] * v.w, v.y + p[1] * v.h);
        let (p, q) = (to(a), to(b));
        self.h.mouse_move(p.0, p.1);
        self.settle();
        self.h.mouse_down(p.0, p.1);
        self.settle();
        for k in 1..=4 {
            self.h.mouse_move(p.0 + (q.0 - p.0) * k as f32 / 4.0, p.1 + (q.1 - p.1) * k as f32 / 4.0);
            let Rig { sh, h, .. } = self;
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
        self.h.mouse_up(q.0, q.1);
        self.settle();
    }
    /// Whose node the desk changes.
    fn owner(&self) -> Id {
        self.sh.s.target_node().expect("a node").0
    }
}
#[test]
fn the_desk_changes_the_set() {
    let mut r = Rig::new(true);
    r.select(r.c[0]);
    assert_eq!(r.owner(), r.group);
    assert_eq!(format!("{:?}", r.sh.s.level()), "GroupAfter");
    // this photo alone, by a click on what says so
    r.run("click nodes/tabs/clip");
    assert_eq!(r.owner(), r.c[0], "the photo alone");
    r.run("click nodes/tabs/group");
    assert_eq!(r.owner(), r.group, "and the set again");
    r.select(r.c[2]);
    assert_eq!(r.owner(), r.c[2], "a photo that is in no set");
    r.select(r.c[1]);
    assert_eq!(r.owner(), r.group);
}
#[test]
fn clips_of_film_are_as_ever() {
    let mut r = Rig::new(false);
    r.select(r.c[0]);
    assert_eq!(r.owner(), r.c[0]);
}
/// The Photo page: the set or the photo by one choice, a crop by one press, and no time.
#[test]
fn the_photo_page_develops() {
    let mut r = Rig::new(true);
    r.sh.s.page = Page::Photo;
    r.select(r.c[0]);
    assert_eq!(r.owner(), r.group);
    r.run("click parts/part.who/alone");
    assert_eq!(r.owner(), r.c[0]);
    r.run("click parts/part.who/set");
    assert_eq!(r.owner(), r.group);
    let cut = |r: &Rig| {
        let p = r.sh.s.app.engine.doc.snapshot();
        let q = p.sequences.values().find(|q| q.album).unwrap().clone();
        pn_commands::tools::photo_part(&q, q.clip(r.c[0]).unwrap(), p.media.get(&q.clip(r.c[0]).unwrap().media).unwrap())
    };
    let was = cut(&r);
    r.run("click photo.tabs/photo.frame");
    r.run("click inspector/photo/1:1");
    assert!(cut(&r)[2] < was[2] - 0.1, "{was:?} {:?}", cut(&r));
    r.run("click inspector/photo/original");
    assert_eq!(cut(&r), was);
    let time = |r: &Rig| r.h.dump().contains("viewer/transport/timecode");
    assert!(!time(&r), "a photo has no time");
    r.sh.s.page = Page::Color;
    r.settle();
    assert!(time(&r), "and a film has");
}
/// A photo that is in no set and began as its camera showed it: the sliders are at nothing, and what they change lies beside that.
#[test]
fn the_sliders_begin_at_nothing() {
    let mut r = Rig::new(true);
    let c = format!("clip:{}", r.c[2]);
    let call = |r: &Rig, tool: &str, a: serde_json::Value| r.sh.s.app.call(&pn_commands::Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
    call(&r, "photo", json!({"op": "edit", "ids": [c], "values": {"exposure": 0.0}}));
    // as `photo op=auto` leaves it: a node with a label, made last
    let n = call(&r, "grade_node", json!({"op": "add", "clip": c, "kind": "corrector"}))["node"].clone();
    call(&r, "grade_node", json!({"op": "set", "node": format!("node:{}/{n}", r.c[2]), "values": {"label": "As the camera showed it"}}));
    r.sh.s.page = Page::Photo;
    r.select(r.c[2]);
    let (owner, node) = r.sh.s.target_node().unwrap();
    let g = r.sh.s.grade_with(owner, node).unwrap().clone();
    assert!(owner == r.c[2] && g.nodes.len() == 2 && g.node(node).unwrap().label.is_empty(), "{:?}", g.node(node));
}
/// Straightening by a drag is one step, and the curves of the set are those of the Color page.
#[test]
fn the_photo_page_straightens_and_bends() {
    let mut r = Rig::new(true);
    r.sh.s.page = Page::Photo;
    r.select(r.c[0]);
    let turn = |r: &Rig| {
        let p = r.sh.s.app.engine.doc.snapshot();
        let c = p.sequences.values().find(|q| q.album).unwrap().clip(r.c[0]).unwrap().clone();
        c.video.f(schemas::clip_video(), schemas::cv::ROTATION, Time::ZERO)
    };
    let steps = r.sh.s.app.engine.doc.position().0;
    r.run("click photo.tabs/photo.frame");
    r.run("dblclick inspector/photo/straighten/value\nkey cmd+a\ntype 2.5\nkey enter");
    assert!((turn(&r) - 2.5).abs() < 0.01, "{}", turn(&r));
    r.run("drag inspector/photo/straighten 30 0 6");
    let n = r.sh.s.app.engine.doc.position().0;
    assert!(n <= steps + 2, "a drag is one step: {steps} {n}");
    r.run("click photo.tabs/photo.light");
    assert!(r.h.dump().contains("inspector/photo/curves"), "{}", r.h.dump());
}
/// Photos and film keep apart: only the Photo page shows an album. Whoever goes there and back finds the film exactly as it was: what is selected, the playhead, the
/// zoom and the scroll of the timeline, undo and redo; there is no step of it, and nothing to save.
#[test]
fn photos_and_film_are_where_they_were() {
    let mut r = Rig::new(true);
    let album = r.sh.s.seq().unwrap().id;
    let call = |r: &mut Rig, tool: &str, a: serde_json::Value| r.sh.s.app.call(&pn_commands::Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
    call(&mut r, "timeline", json!({"op": "create", "name": "Film"}));
    r.settle();
    let film = r.sh.s.seq().unwrap().id;
    r.run("command page.edit");
    // a film of two clips, one step taken back
    for _ in 0..3 {
        call(&mut r, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "4s"}, "mode": "append"}));
    }
    r.settle();
    r.sh.s.app.engine.doc.undo();
    r.settle();
    let dir = std::env::temp_dir().join(format!("pn-photo-page-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    call(&mut r, "project", json!({"op": "save", "path": dir.join("a.pounce")}));
    let clip = r.sh.s.seq().unwrap().video[0].clips[1].id;
    r.sh.s.click(Obj::Clip(clip), None);
    r.settle();
    r.sh.s.app.engine.playback.seek(Time::from_secs(5.5), false);
    (r.sh.s.tl.scale, r.sh.s.tl.origin, r.sh.s.tl.scroll_video, r.sh.s.tl.scroll_audio) = (77.0, Time::from_secs(1.25), 3.0, 5.0);
    r.settle();
    let state = |r: &Rig| {
        let s = &r.sh.s;
        let d = &s.app.engine.doc;
        let mut v = vec![format!("timeline {}", s.seq().unwrap().id), format!("selected {:?} {:?} held {}", s.sel.to_vec(), s.sub.to_vec(), s.held), format!("playhead {:?}", s.f.t)];
        v.push(format!("view {} {:?} {} {}", s.tl.scale, s.tl.origin, s.tl.scroll_video, s.tl.scroll_audio));
        v.push(format!("step {:?} redo {} unsaved {}", d.position(), d.can_redo(), d.dirty()));
        v
    };
    let was = state(&r);
    assert!(was[4].contains("redo true unsaved false"), "{was:?}");
    for page in ["page.media", "page.edit", "page.color", "page.audio", "page.deliver"] {
        r.run("command page.photo");
        assert_eq!(r.sh.s.seq().unwrap().id, album);
        assert!(!r.sh.s.app.engine.doc.dirty(), "looking at photos is nothing to save");
        r.select(r.c[1]);
        // (the photos have a zoom of their own)
        (r.sh.s.tl.scale, r.sh.s.tl.origin, r.sh.s.tl.scroll_video) = (11.0, Time::ZERO, 0.0);
        r.run(&format!("command {page}"));
        assert_eq!(r.sh.s.seq().unwrap().id, film, "{page} shows film");
        r.run("command page.edit");
        assert_eq!(state(&r), was, "after {page}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
/// A project is opened while the photos are open: they are shown, whatever timeline the file had open.
#[test]
fn a_project_opens_on_the_page_that_is_open() {
    let mut r = Rig::new(true);
    let album = r.sh.s.seq().unwrap().id;
    let call = |r: &Rig, tool: &str, a: serde_json::Value| r.sh.s.app.call(&pn_commands::Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
    call(&r, "timeline", json!({"op": "create", "name": "Film"}));
    r.settle();
    let film = r.sh.s.seq().unwrap().id;
    let dir = std::env::temp_dir().join(format!("pn-photo-open-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.pounce");
    call(&r, "project", json!({"op": "save", "path": file}));
    for (page, want) in [(Page::Photo, album), (Page::Edit, film)] {
        r.sh.s.page = page;
        call(&r, "project", json!({"op": "open", "path": file}));
        r.settle();
        assert_eq!((r.sh.s.page, r.sh.s.seq().unwrap().id), (page, want));
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
/// A part of the photo is a layer of its own: the sliders change it, the whole photo stays as it was, and it can be taken away. What is drawn in a photo of a set is
/// in all of them, what is painted in this one; what was repaired is listed, and goes again.
#[test]
fn a_part_is_changed_by_itself() {
    let mut r = Rig::new(true);
    r.sh.s.page = Page::Photo;
    let dir = std::env::temp_dir().join(format!("pn-photo-part-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let call = |r: &Rig, tool: &str, a: serde_json::Value| r.sh.s.app.call(&pn_commands::Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
    let files: Vec<_> = (0..2).map(|i| {
        let f = dir.join(format!("{i}.png"));
        let px = (0..240 * 160).map(|k| { let v = 0.4 + 0.1 * (k % 240) as f32 / 240.0; [v, v, v, 1.0] }).collect();
        pn_media::save_image(&f, &pn_media::Image { w: 240, h: 160, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
        f
    }).collect();
    let ids: Vec<_> = call(&r, "media_import", json!({"paths": files}))["imported"].as_array().unwrap().iter().map(|m| m["id"].clone()).collect();
    let o = call(&r, "photo", json!({"op": "album", "name": "Real", "ids": ids}));
    let clips: Vec<Id> = o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap()[5..].parse().unwrap()).collect();
    let g = call(&r, "grade_group", json!({"op": "add", "clips": [format!("clip:{}", clips[0]), format!("clip:{}", clips[1])], "name": "G", "timeline": o["album"]}));
    let group: Id = g["group"].as_str().unwrap()[6..].parse().unwrap();
    call(&r, "timeline", json!({"op": "activate", "timeline": o["album"]}));
    r.settle();
    r.select(clips[0]);
    r.run("click parts/part.who/set");
    let whole = r.sh.s.target_node().unwrap();
    assert_eq!(whole.0, group);
    r.run("click inspector/parts/part.new");
    r.run("click inspector/parts/popup/radial");
    // from its middle to a corner of the box around it
    r.drag([0.5, 0.5], [0.7, 0.7]);
    let part = r.sh.s.target_node().unwrap();
    assert!(part.0 == group && part.1 != whole.1, "{whole:?} {part:?}");
    let w = r.sh.s.node(part.0, part.1).unwrap().windows.clone();
    let size = w[0].params.get(schemas::window(), schemas::window().find("size").unwrap(), Time::ZERO);
    assert!(w.len() == 1 && (size[0] - 0.2).abs() < 0.03 && (size[1] - 0.2).abs() < 0.03, "{size:?}");
    r.run("dblclick inspector/photo/exposure/value\nkey cmd+a\ntype -1\nkey enter");
    let exposure = |r: &Rig, n: (Id, Id)| r.sh.s.node(n.0, n.1).unwrap().params.f(schemas::node(), schemas::np::EXPOSURE, Time::ZERO);
    assert_eq!((exposure(&r, part), exposure(&r, whole)), (-1.0, 0.0));
    r.run("click inspector/parts/part.whole");
    assert_eq!(r.sh.s.target_node().unwrap(), whole);
    r.run(&format!("click inspector/parts/part.{}", part.1));
    assert_eq!(r.sh.s.target_node().unwrap(), part);
    // painted: of this photo alone, and the next stroke goes on with the same mask
    r.run("click inspector/parts/part.new");
    r.run("click inspector/parts/popup/brush");
    r.drag([0.3, 0.3], [0.4, 0.3]);
    let brush = r.sh.s.target_node().unwrap();
    r.drag([0.3, 0.4], [0.4, 0.4]);
    assert_eq!((brush.0, r.sh.s.target_node().unwrap()), (clips[0], brush), "what is painted is of the photo");
    assert_eq!(r.sh.s.node(brush.0, brush.1).unwrap().windows[0].paint.len(), 2);
    r.run("key escape");
    r.select(clips[0]);
    r.sh.s.set_sub(Obj::Node(part.0, part.1));
    r.settle();
    r.run("key backspace");
    assert!(r.sh.s.node(part.0, part.1).is_none(), "taken away");
    // a spot by one press, seen in the list, gone again
    r.run("click photo.tabs/photo.repair");
    r.run("click repair.brush");
    r.drag([0.5, 0.5], [0.5, 0.5]);
    let spots = |r: &Rig| pn_commands::tools::photo_repair::of(r.sh.s.seq().unwrap().clip(clips[0]).unwrap());
    for _ in 0..600 {
        if !spots(&r).is_empty() { break }
        std::thread::sleep(std::time::Duration::from_millis(50));
        r.settle();
    }
    assert_eq!(spots(&r).len(), 1, "{}", r.h.dump());
    r.run("click spot.1.delete");
    assert_eq!(spots(&r).len(), 0);
    std::fs::remove_dir_all(&dir).unwrap();
}
/// Photos of the pool are there when the page is opened, without a step of a person. Taken back, they are not taken in again.
#[test]
fn photos_take_themselves_in() {
    let mut r = Rig::new(false);
    r.run("command page.photo");
    r.settle();
    let albums = |r: &Rig| r.sh.s.app.engine.doc.snapshot().sequences.values().filter(|q| q.album).map(|q| q.video[0].clips.len()).collect::<Vec<_>>();
    // (the footage of this test is away: what is away is not taken in)
    assert_eq!(albums(&r), Vec::<usize>::new());
    let f = std::env::temp_dir().join(format!("pn-photo-taken-{}.png", std::process::id()));
    pn_media::save_image(&f, &pn_media::Image { w: 60, h: 40, px: vec![[0.4, 0.5, 0.6, 1.0]; 2400], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    r.sh.s.app.call(&pn_commands::Ctx::none(), "media_import", json!({"paths": [f]})).unwrap();
    r.settle();
    r.settle();
    assert_eq!(albums(&r), [1]);
    assert!(r.sh.s.seq().unwrap().album, "and it is shown");
    r.sh.s.app.engine.doc.undo();
    r.settle();
    r.settle();
    assert_eq!(albums(&r), Vec::<usize>::new(), "taken back is taken back");
    std::fs::remove_file(&f).unwrap();
}
/// Several chosen photos: each changes what it belongs to, a set once; with "This photo" lit each changes alone. (Seen by a judge: only one of them was changed.)
#[test]
fn several_photos_change_what_they_belong_to() {
    let mut r = Rig::new(true);
    r.sh.s.page = Page::Photo;
    let owners = |r: &Rig| {
        let mut v: Vec<Id> = r.sh.s.target_nodes().iter().map(|o| if let Obj::Node(k, _) = o { *k } else { 0 }).collect();
        v.sort();
        v
    };
    let sorted = |mut v: Vec<Id>| { v.sort(); v };
    let choose = |r: &mut Rig, more: &[usize]| {
        r.select(r.c[0]);
        more.iter().for_each(|i| { let c = r.c[*i]; r.sh.s.sel.add(Obj::Clip(c)); });
        r.settle();
    };
    choose(&mut r, &[2]);
    assert_eq!(owners(&r), sorted(vec![r.group, r.c[2]]), "a set, and a photo that is in none");
    choose(&mut r, &[1, 2]);
    assert_eq!(owners(&r), sorted(vec![r.group, r.c[2]]), "two photos of a set are that set once");
    // what is typed is there in both
    r.run("dblclick inspector/photo/exposure/value\nkey cmd+a\ntype 0.5\nkey enter");
    let exposure = |r: &Rig, k: Id| {
        let s = schemas::node();
        let p = r.sh.s.app.engine.doc.snapshot();
        let g = p.groups.iter().find(|g| g.id == k).and_then(|g| g.post.clone()).or_else(|| p.sequences.values().find_map(|q| q.clip(k)?.grade.clone()));
        g.map_or(0.0, |g| g.nodes.iter().map(|n| n.params.f(s, schemas::np::EXPOSURE, Time::ZERO)).fold(0.0, f32::max))
    };
    let (g, c) = (r.group, r.c);
    assert_eq!((exposure(&r, g), exposure(&r, c[2]), exposure(&r, c[0])), (0.5, 0.5, 0.0));
    // and alone
    choose(&mut r, &[1, 2]);
    r.run("click parts/part.who/alone");
    assert_eq!(owners(&r), sorted(vec![c[0], c[1], c[2]]), "each by itself");
}
