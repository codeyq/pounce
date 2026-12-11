//! The library side of the Photo page: a thousand photos in the grid and the strip, the keys that choose them, settings under the keys of clips.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Obj, Page, Shell};
use std::sync::Arc;

type Id = pn_base::Id;
struct Rig {
    sh: Shell,
    h: Headless,
    c: Vec<Id>,
}
impl Rig {
    /// An album of so many photos; each five are a set, every sixth is in none.
    fn new(n: usize) -> Rig {
        pn_ui::i18n::set_lang(pn_ui::prelude::Lang::En);
        let mut p = Project { name: "T".into(), ..Default::default() };
        let mut c = vec![];
        let mut group = 0;
        let clips: Vec<Arc<Clip>> = (0..n)
            .map(|i| {
                if i % 6 == 0 {
                    group = p.new_id();
                    p.groups.push(GradeGroup { id: group, name: format!("G{i}"), ..Default::default() })
                }
                let info = MediaInfo { container: "image".into(), video: vec![VideoStream { codec: "image".into(), width: 600, height: if i % 7 == 3 { 900 } else { 400 }, frames: 1, par: 1.0, ..Default::default() }], ..Default::default() };
                let m = p.add_media(MediaItem { name: format!("DSC_{i:04}.jpg"), path: format!("/nowhere/{i}.jpg"), info, offline: true, ..Default::default() });
                c.push(p.new_id());
                let g = if i % 6 == 5 { 0 } else { group };
                Arc::new(Clip { id: c[i], media: m, name: format!("DSC_{i:04}"), group: g, start: Time::SECOND * i as i64, dur: Time::SECOND, ..Default::default() })
            })
            .collect();
        let t = Arc::new(Track { id: p.new_id(), kind: TrackKind::Video, clips, ..Default::default() });
        p.active_sequence = p.add_sequence(Sequence { name: "A".into(), width: 2160, height: 2160, album: true, video: vec![t], ..Default::default() });
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = Page::Photo;
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, c };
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
    fn select(&mut self, v: &[Id]) {
        self.sh.s.sel.set(v.iter().map(|c| Obj::Clip(*c)));
        // (as a press does)
        self.sh.s.sel.lead = v.last().map(|c| Obj::Clip(*c));
        self.sh.s.sub.clear();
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
    fn at(&self) -> usize {
        let c = self.sh.s.target_clip().expect("a photo").id;
        self.c.iter().position(|x| *x == c).unwrap()
    }
    fn media(&self, i: usize) -> Arc<MediaItem> {
        let p = self.sh.s.app.engine.doc.snapshot();
        let c = p.sequences.values().find(|q| q.album).unwrap().clip(self.c[i]).unwrap().clone();
        p.media.get(&c.media).unwrap().clone()
    }
}
#[test]
fn keys_choose_photos() {
    let mut r = Rig::new(30);
    r.select(&[r.c[0]]);
    // a photo, a set
    r.run("key right");
    assert_eq!(r.at(), 1);
    r.run("key cmd+right");
    assert_eq!(r.at(), 5, "the first photo behind the set");
    r.run("key cmd+right");
    assert_eq!(r.at(), 6);
    r.run("key right");
    r.run("key cmd+left");
    assert_eq!(r.at(), 5);
    r.run("key left");
    assert_eq!(r.at(), 4);
    // stars and colours, and away again by the same
    r.run("key 4");
    assert_eq!(r.media(4).rating, 4);
    r.run("key 2");
    assert_eq!(r.media(4).rating, 2);
    r.run("key 2");
    assert_eq!(r.media(4).rating, 0);
    r.run("key 8");
    assert_eq!(r.media(4).label, LabelColor::Green);
    r.run("key 8");
    assert_eq!(r.media(4).label, LabelColor::None);
    // several at once, one step
    let (a, b) = (r.c[1], r.c[2]);
    r.select(&[a, b]);
    r.run("key 5");
    assert_eq!((r.media(0).rating, r.media(1).rating, r.media(2).rating), (0, 5, 5));
    r.sh.s.app.engine.doc.undo();
    r.settle();
    assert_eq!((r.media(1).rating, r.media(2).rating), (0, 0));
    // rejected, in this album
    r.select(&[a]);
    r.run("key d");
    let p = r.sh.s.app.engine.doc.snapshot();
    assert!(!p.active().unwrap().clip(a).unwrap().enabled);
}
#[test]
fn settings_go_under_the_keys_of_clips() {
    let mut r = Rig::new(12);
    let call = |r: &Rig, tool: &str, a: serde_json::Value| r.sh.s.app.call(&pn_commands::Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
    let of = |r: &Rig, i: usize| {
        let p = r.sh.s.app.engine.doc.snapshot();
        let c = p.active().unwrap().clip(r.c[i]).unwrap().clone();
        let g = p.groups.iter().find(|g| g.id == c.group && c.group != 0).map_or(c.grade.clone(), |g| g.post.clone());
        g.map_or(0.0, |g| g.nodes[0].params.f(schemas::node(), schemas::node().find("exposure").unwrap(), Time::ZERO))
    };
    call(&r, "photo", serde_json::json!({"op": "edit", "ids": [format!("clip:{}", r.c[5])], "values": {"exposure": 1.5}}));
    r.settle();
    // the photo before
    r.select(&[r.c[7]]);
    r.run("key ;");
    assert_eq!((of(&r, 7), of(&r, 0)), (1.5, 0.0), "the set of it, and no other");
    r.sh.s.app.engine.doc.undo();
    r.settle();
    assert_eq!(of(&r, 7), 0.0);
    // copied and put on others; what goes along is chosen afterwards
    r.select(&[r.c[5]]);
    r.run("key cmd+c");
    r.select(&[r.c[0]]);
    r.run("key alt+cmd+v");
    assert_eq!((of(&r, 0), of(&r, 7)), (1.5, 0.0));
    r.run("key escape");
    // a second one, chosen
    r.select(&[r.c[5]]);
    r.run("key cmd+d");
    let p = r.sh.s.app.engine.doc.snapshot();
    let all = &p.active().unwrap().video[0].clips;
    assert_eq!(all.len(), 13);
    // (of the same file: a second copy is a photo of its own)
    let file = |i: usize| p.media[&all[i].media].path.clone();
    assert!(file(6) == file(5) && all[6].media != all[5].media && all[6].id == r.sh.s.target_clip().unwrap().id);
}
/// A thousand photos: what is drawn is what is seen, whatever there is of them; a set folds to one cell and the search leaves what it finds.
#[test]
fn a_thousand_photos_are_light() {
    let mut r = Rig::new(1000);
    r.select(&[r.c[500]]);
    let shown = |r: &Rig| r.h.dump().lines().filter(|l| l.contains(" griditem ")).count();
    let strip = shown(&r);
    assert!((4..40).contains(&strip), "{strip} cells of the strip are drawn");
    r.run("key alt+shift+c");
    let grid = shown(&r);
    assert!((15..120).contains(&grid), "{grid} cells of the grid are drawn");
    // down a row and back
    r.run("key down");
    let below = r.at();
    assert!(below > 500 && below < 520, "{below}");
    r.run("key up");
    assert!((r.at() as i32 - 500).abs() <= 2, "{}", r.at());
    // a pass of the window with a thousand photos costs no more than with thirty, but for a few milliseconds
    let cost = |r: &mut Rig| {
        let mut t: Vec<f64> = (0..30).map(|_| { let a = std::time::Instant::now(); let Rig { sh, h, .. } = r; h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui)); a.elapsed().as_secs_f64() * 1e3 }).collect();
        t.sort_by(f64::total_cmp);
        t[15]
    };
    let many = cost(&mut r);
    let mut few = Rig::new(30);
    few.select(&[few.c[5]]);
    few.run("key alt+shift+c");
    let least = cost(&mut few);
    println!("a pass: {many:.2} ms with 1000 photos, {least:.2} ms with 30");
    assert!(many < least + 8.0, "{many} {least}");
}
/// The menu of a photo is in the words of photos, without what only film has; R and "back to the camera's picture" take back what was done to the picture.
#[test]
fn a_photo_has_a_menu_of_its_own() {
    let mut r = Rig::new(12);
    r.select(&[r.c[5]]);
    let exposure = |r: &Rig| {
        let p = r.sh.s.app.engine.doc.snapshot();
        let g = p.active().unwrap().clip(r.c[5]).unwrap().grade.clone();
        g.and_then(|g| g.nodes.first().map(|n| n.params.f(schemas::node(), schemas::node().find("exposure").unwrap(), Time::ZERO))).unwrap_or(0.0)
    };
    let edit = |r: &mut Rig| {
        let a = serde_json::json!({"op": "edit", "ids": [format!("clip:{}", r.c[5])], "values": {"exposure": 1.5}});
        r.sh.s.app.call(&pn_commands::Ctx::none(), "photo", a).unwrap();
        r.settle();
        assert_eq!(exposure(r), 1.5);
    };
    let path = |r: &Rig, what: &str| r.h.dump().lines().find(|l| l.contains(what)).unwrap_or_else(|| panic!("{what}\n{}", r.h.dump())).split_whitespace().next().unwrap().to_string();
    edit(&mut r);
    let cell = path(&r, " griditem \"DSC_0005\"");
    r.run(&format!("rclick {cell}"));
    let d = r.h.dump();
    let menu: Vec<&str> = d.lines().filter(|l| l.contains("menuitem")).collect();
    for has in ["Reject", "Rating", "Label colour", "Back to the camera's picture", "Render photos…", "Show in Finder"] {
        assert!(menu.iter().any(|l| l.contains(has)), "{has}\n{}", menu.join("\n"));
    }
    for film in ["Speed", "Transitions", "\"Collage\"", "Match frame", "and close"] {
        assert!(!menu.iter().any(|l| l.contains(film)), "{film}\n{}", menu.join("\n"));
    }
    let back = path(&r, "\"Back to the camera's picture\"");
    r.run(&format!("click {back}"));
    assert_eq!(exposure(&r), 0.0);
    edit(&mut r);
    // (R is the crop tool: no single key takes the edit away)
    r.run("key r\nkey r");
    assert_eq!(exposure(&r), 1.5, "R");
    r.run("key alt+cmd+r");
    assert_eq!(exposure(&r), 0.0, "⌥⌘R");
    // what is removed leaves no hole, and the next photo is there
    r.sh.s.reach(r.c[5]);
    r.settle();
    r.run("key backspace");
    let p = r.sh.s.app.engine.doc.snapshot();
    let all = &p.active().unwrap().video[0].clips;
    assert_eq!((all.len(), all[5].id, all[5].start), (11, r.c[6], all[4].end()));
    assert_eq!(r.sh.s.clip_under_playhead().unwrap().id, r.c[6]);
}
/// Every photo that a slider changes is known, and the two choices say how many each of them means.
#[test]
fn it_says_who_is_changed() {
    let mut r = Rig::new(18);
    // (a set has a look of its own once it was changed)
    for i in [0, 6] {
        let a = serde_json::json!({"op": "edit", "ids": [format!("clip:{}", r.c[i])], "values": {"exposure": 0.5}});
        r.sh.s.app.call(&pn_commands::Ctx::none(), "photo", a).unwrap();
    }
    r.select(&[r.c[0], r.c[6], r.c[5]]);
    let owners = pn_views::photo_parts::owners(&r.sh.s);
    let changed = |r: &Rig, owners: &[Id]| {
        let p = r.sh.s.app.engine.doc.snapshot();
        p.active().unwrap().video[0].clips.iter().filter(|c| owners.contains(&c.id) || c.group != 0 && owners.contains(&c.group)).count()
    };
    let n = changed(&r, &owners);
    let d = r.h.dump();
    assert!(d.contains("\"These 3\""), "{d}");
    assert!(d.contains(&format!("\"Their groups, {n}\"")) && n == 11, "{n}\n{d}");
    let these = d.lines().find(|l| l.contains("\"These 3\"")).unwrap().split_whitespace().next().unwrap().to_string();
    r.run(&format!("click {these}"));
    assert_eq!(changed(&r, &pn_views::photo_parts::owners(&r.sh.s)), 3);
}
/// What is looked at is what is exported; the whole album is the choice beside it.
#[test]
fn the_photo_that_is_looked_at_is_exported() {
    let mut r = Rig::new(12);
    r.select(&[r.c[5]]);
    let path = |r: &Rig, what: &str| r.h.dump().lines().find(|l| l.contains(what)).unwrap_or_else(|| panic!("{what}\n{}", r.h.dump())).split_whitespace().next().unwrap().to_string();
    let button = path(&r, "button \"Render photos…\"");
    r.run(&format!("click {button}"));
    assert!(r.h.dump().contains("\"Render this photo…\""), "{}", r.h.dump());
    let all = path(&r, "\"All 12\"");
    r.run(&format!("click {all}"));
    assert!(r.h.dump().contains("\"Render 12 photos…\""));
    // the next time it is the photo again
    r.run("key escape");
    r.select(&[r.c[5], r.c[6]]);
    r.run(&format!("click {button}"));
    assert!(r.h.dump().contains("\"Render 2 photos…\""), "{}", r.h.dump());
}
/// Effects that are one number change every chosen photo, as its light does; a set once.
#[test]
fn an_effect_is_of_all_that_are_chosen() {
    let mut r = Rig::new(18);
    let a = serde_json::json!({"op": "edit", "ids": [format!("clip:{}", r.c[0])], "values": {"exposure": 0.5}});
    r.sh.s.app.call(&pn_commands::Ctx::none(), "photo", a).unwrap();
    r.select(&[r.c[0], r.c[5], r.c[11]]);
    r.run("click photo.tabs/photo.detail");
    r.run("dblclick inspector/photo/clarity/value\nkey cmd+a\ntype 30\nkey enter");
    let p = r.sh.s.app.engine.doc.snapshot();
    let q = p.active().unwrap();
    let of = |i: usize| {
        let c = q.clip(r.c[i]).unwrap();
        let set = p.groups.iter().find(|g| c.group != 0 && g.id == c.group).map(|g| pn_commands::tools::photo_effects::value(&g.fx, "clarity"));
        (pn_commands::tools::photo_effects::value(&c.fx, "clarity"), set)
    };
    assert_eq!((of(0), of(5), of(11), of(17)), ((0.0, Some(30.0)), (30.0, None), (30.0, None), (0.0, None)));
    r.run("key cmd+z");
    let p = r.sh.s.app.engine.doc.snapshot();
    assert_eq!(pn_commands::tools::photo_effects::value(&p.active().unwrap().clip(r.c[11]).unwrap().fx, "clarity"), 0.0, "one step");
}
/// The sliders of all tabs stand under each other, at the smallest window as well, and are long enough to be set by hand.
#[test]
fn sliders_have_one_length_in_every_tab() {
    for (w, h, least) in [(1728.0, 1117.0, 120.0), (1280.0, 800.0, 90.0)] {
        let mut r = Rig::new(6);
        r.h = Headless::new(w, h, 1.0);
        r.h.platform().inset = 84.0;
        r.select(&[r.c[0]]);
        let mut seen = vec![];
        for t in ["light", "colour", "detail", "frame", "repair"] {
            r.run(&format!("click photo.tabs/photo.{t}"));
            let v: Vec<Rect> = r.h.tree().nodes.iter().filter(|n| n.path.contains("inspector/photo") && n.path.ends_with("slider")).map(|n| n.rect).collect();
            assert!(v.len() > 1, "{t}: {}\n{}", v.len(), r.h.dump());
            seen.extend(v.iter().map(|b| (t, b.x, b.r())))
        }
        let (_, x, e) = seen[0];
        assert!(seen.iter().all(|s| (s.1 - x).abs() < 1.5 && (s.2 - e).abs() < 1.5), "{w}: {seen:?}");
        assert!(e - x >= least, "{w}: {} wide", e - x);
    }
}
/// What was taken out of the albums waits for the button, which puts it back as it was developed; importing stays at hand.
#[test]
fn what_was_taken_out_can_be_put_back() {
    let mut r = Rig::new(7);
    // (files that are there: those that are gone wait for nothing)
    let p = r.sh.s.app.engine.doc.snapshot();
    let mut p = Project::clone(&p);
    let ids: Vec<Id> = p.media.keys().copied().collect();
    ids.iter().for_each(|m| p.media_mut(*m).unwrap().offline = false);
    r.sh.s.app.engine.doc.edit("there", "", |x| { *x = p.clone(); Ok(()) }).unwrap();
    let a = serde_json::json!({"op": "edit", "ids": [format!("clip:{}", r.c[5])], "values": {"exposure": 0.5}});
    r.sh.s.app.call(&pn_commands::Ctx::none(), "photo", a).unwrap();
    r.settle();
    r.select(&[r.c[5]]);
    r.run("key backspace");
    let n = |r: &Rig| r.sh.s.app.engine.doc.snapshot().active().unwrap().video[0].clips.len();
    assert_eq!(n(&r), 6);
    assert!(r.h.dump().contains("Import photos"));
    let b = r.h.dump().lines().find(|l| l.contains("albums/gather")).unwrap_or_else(|| panic!("{}", r.h.dump())).split_whitespace().next().unwrap().to_string();
    r.run(&format!("click {b}"));
    let p = r.sh.s.app.engine.doc.snapshot();
    let back: Vec<_> = p.sequences.values().filter(|q| q.album).flat_map(|q| &q.video[0].clips).filter(|c| c.media == p.media.iter().nth(5).map(|m| *m.0).unwrap()).collect();
    assert!(back.len() == 1 && back[0].grade.is_some(), "{back:?}");
}
/// A photo that another program rejected came in so (rating -1 of its file, and off in its album): D takes both back, in one step.
#[test]
fn what_another_program_rejected_is_taken_back() {
    let mut r = Rig::new(12);
    let (m, c) = (r.media(5).id, r.c[5]);
    r.sh.s.app.engine.doc.edit("read", "", |p| { let q = p.active_sequence; p.media_mut(m)?.rating = -1; p.clip_mut(q, c)?.enabled = false; Ok(()) }).unwrap();
    r.select(&[c]);
    let is = |r: &Rig| (r.media(5).rating, r.sh.s.app.engine.doc.snapshot().active().unwrap().clip(c).unwrap().enabled);
    r.run("key d");
    assert_eq!(is(&r), (0, true));
    r.sh.s.app.engine.doc.undo();
    r.settle();
    assert_eq!(is(&r), (-1, false), "one step");
    r.run("key d");
    r.run("key d");
    assert_eq!(is(&r), (0, false), "pressed again it is rejected here");
}
