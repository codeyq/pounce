//! The tabs of the Photo page that develop: what a hand changes there is what the commands keep, of the set or of the photo alone, and every row says its name.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::json;
use std::sync::Arc;

type Id = pn_base::Id;
/// Two photos of a set on the Photo page, the first of them chosen.
struct Rig {
    sh: Shell,
    h: Headless,
    c: [Id; 2],
    group: Id,
}
impl Rig {
    fn new() -> Rig {
        pn_ui::i18n::set_lang(pn_ui::prelude::Lang::En);
        let mut p = Project { name: "T".into(), ..Default::default() };
        let mut c = [0; 2];
        let clips: Vec<Arc<Clip>> = (0..2)
            .map(|i| {
                let info = MediaInfo { container: "image".into(), video: vec![VideoStream { codec: "image".into(), width: 600, height: 400, frames: 1, par: 1.0, ..Default::default() }], ..Default::default() };
                let m = p.add_media(MediaItem { name: format!("{i}.jpg"), path: format!("/nowhere/{i}.jpg"), info, offline: true, ..Default::default() });
                c[i] = p.new_id();
                Arc::new(Clip { id: c[i], media: m, name: format!("c{i}"), start: Time::SECOND * i as i64, dur: Time::SECOND, ..Default::default() })
            })
            .collect();
        let t = Arc::new(Track { id: p.new_id(), kind: TrackKind::Video, clips, ..Default::default() });
        p.active_sequence = p.add_sequence(Sequence { name: "A".into(), width: 600, height: 400, album: true, video: vec![t], ..Default::default() });
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = Page::Photo;
        let mut h = Headless::new(2400.0, 2300.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, c, group: 0 };
        r.settle();
        let call = |r: &Rig, a: serde_json::Value| r.sh.s.app.call(&pn_commands::Ctx::none(), "grade_group", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}")).json;
        let o = call(&r, json!({"op": "add", "clips": [format!("clip:{}", c[0]), format!("clip:{}", c[1])]}));
        r.group = pn_commands::id_of(&o["group"]).unwrap();
        call(&r, json!({"op": "grade", "group": o["group"], "side": "after"}));
        r.settle();
        r.sh.s.sel.clear();
        r.sh.s.sub.clear();
        r.sh.s.sel.add(Obj::Clip(c[0]));
        r.sh.s.hold();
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
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", self.h.dump());
        }
        self.settle();
    }
    /// Types a value into a row.
    fn set(&mut self, row: &str, v: &str) {
        self.run(&format!("click inspector/photo/{row}/value\nkey cmd+a\ntype {v}\nkey enter"))
    }
    fn node(&self, id: &str) -> [f32; 4] {
        let p = self.sh.s.app.engine.doc.snapshot();
        let g = p.groups.iter().find(|g| g.id == self.group).unwrap().post.clone().unwrap();
        let s = schemas::node();
        g.nodes.iter().find(|n| n.kind == NodeType::Corrector).unwrap().params.get(s, s.find(id).unwrap(), Time::ZERO)
    }
    fn clip(&self, i: usize) -> Clip {
        let p = self.sh.s.app.engine.doc.snapshot();
        p.sequences.values().find(|q| q.album).unwrap().clip(self.c[i]).map(|c| Clip::clone(c)).unwrap()
    }
}
/// The photos are there: six colours side by side in each.
struct Files(std::path::PathBuf);
impl Drop for Files {
    fn drop(&mut self) {
        (0..2).for_each(|i| drop(std::fs::remove_file(self.0.join(format!("{i}.png")))));
        let _ = std::fs::remove_dir(&self.0);
    }
}
const COLOURS: [[f32; 3]; 6] = [[0.7, 0.2, 0.2], [0.7, 0.6, 0.2], [0.2, 0.6, 0.25], [0.2, 0.3, 0.75], [0.5, 0.5, 0.5], [0.85, 0.85, 0.85]];
fn files(r: &mut Rig, name: &str) -> Files {
    let dir = std::env::temp_dir().join(format!("pn-develop-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let px: Vec<[f32; 4]> = (0..600 * 400).map(|i| { let c = COLOURS[i % 600 / 100]; [c[0], c[1], c[2], 1.0] }).collect();
    let i = pn_media::Image { w: 600, h: 400, px, color_space: "srgb".into() };
    let bytes = pn_media::encode_image(&i, pn_media::ImageFormat::Png8, 1.0).unwrap();
    (0..2).for_each(|i| std::fs::write(dir.join(format!("{i}.png")), &bytes).unwrap());
    r.sh.s.app.engine.doc.edit("found", "", |p| {
        let m: Vec<Id> = p.sequences.values().find(|q| q.album).unwrap().video[0].clips.iter().map(|c| c.media).collect();
        for (i, m) in m.into_iter().enumerate() {
            let m = p.media_mut(m)?;
            (m.path, m.offline) = (dir.join(format!("{i}.png")).to_string_lossy().into_owned(), false)
        }
        Ok(())
    }).unwrap();
    r.settle();
    Files(dir)
}
impl Rig {
    /// A place of the photo in the window.
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        let a = self.sh.panels.viewer.shown().expect("a photo is shown").visible();
        (a.x + a.w * x, a.y + a.h * y)
    }
    /// The same of a place of the whole photo, however it is turned.
    fn lies_at(&self, x: f64, y: f64) -> Vec2 {
        use pn_commands::tools::photo_parts::{apply, inverse, to_photo};
        let s = &self.sh.s;
        let (p, q, c) = (self.sh.panels.viewer.shown().unwrap(), s.seq().unwrap(), self.clip(0));
        let a = apply(&inverse(&to_photo(q, &c, &s.f.p.media[&c.media])), [x, y]);
        p.map().to_screen(vec2(a[0] as f32 * p.size.x, a[1] as f32 * p.size.y))
    }
    /// The node that lies over the photo.
    fn film(&mut self) -> Option<(Id, Id)> {
        pn_views::photo_brush::film(&mut self.h.ui, &self.sh.s)
    }
    fn points(&self) -> Vec<(Id, bool, pn_commands::tools::photo_point::Colour)> {
        let p = self.sh.s.app.engine.doc.snapshot();
        pn_commands::tools::photo_point::of_photo(&p, &self.clip(0)).into_iter().map(|x| (x.1.id, x.1.enabled, x.2)).collect()
    }
}
/// A press on the photo picks a colour: its chip is lit, its rows change it in every photo of the set, what is meant is seen while one is held, and everything beside it goes
/// on changing the whole photo. D, R and Backspace do to it what they do everywhere.
#[test]
fn a_colour_is_picked_and_changed() {
    let mut r = Rig::new();
    let _f = files(&mut r, "point");
    r.run("click photo.tabs/photo.colour\nclick inspector/photo/photo.point_pick");
    let (x, y) = r.at(0.58, 0.5);
    r.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}"));
    let v = r.points();
    assert_eq!(v.len(), 1, "{}", r.h.dump().lines().filter(|l| l.contains("hint")).collect::<Vec<_>>().join("\n"));
    assert!((v[0].2.at[0] - 0.63).abs() < 0.05, "blue: {:?}", v[0].2);
    assert!(r.h.dump().lines().any(|l| l.contains("point.1") && l.contains("selected")), "its chip is lit");
    r.run("click inspector/photo/point/hue/value\nkey cmd+a\ntype 40\nkey enter");
    r.run("click inspector/photo/point/range/value\nkey cmd+a\ntype 80\nkey enter");
    let c = r.points()[0].2;
    assert_eq!((c.hue, c.range), (40.0, 80.0));
    // held: what it means is seen
    assert_eq!(r.film(), None);
    r.run("press inspector/photo/point/saturation");
    let (x, y) = (r.h.ui.input.mouse.x, r.h.ui.input.mouse.y);
    r.run(&format!("mouse {} {y}", x + 12.0));
    assert_eq!(r.film().map(|f| f.1), Some(v[0].0), "what is meant is seen while it is held");
    let film = r.film().unwrap();
    assert!(pn_views::photo_point::of(&r.sh.s, film), "by itself, not below a film of colour: {film:?}");
    r.run("release\nwait 0.4");
    assert_eq!(r.film(), None);
    // everything else is of the whole photo
    r.run("click inspector/photo/point.1\nclick photo.tabs/photo.light");
    r.set("whites", "30");
    assert_eq!(r.node("whites")[0], 30.0);
    r.run("click photo.tabs/photo.colour\nclick inspector/photo/point.1\nkey d");
    assert!(!r.points()[0].1, "D puts it out of the photo");
    r.run("key d\nkey r");
    let c = r.points()[0];
    assert!(c.1 && (c.2.hue, c.2.saturation, c.2.range) == (0.0, 0.0, 50.0), "R takes back what it does, not what it is: {c:?}");
    r.run("click inspector/photo/point.1\nkey backspace");
    assert!(r.points().is_empty());
    assert_eq!(r.node("whites")[0], 30.0, "the photo stays as it is");
    // the colours of the mixer are there again
    r.run("click inspector/photo/photo.blue");
    r.set("slice_blue.1", "-40");
    assert_eq!(r.node("slice_blue")[1], -40.0);
}
/// Lines are drawn over the whole photo: it follows when one is let go, each end can be moved, Backspace removes the one that was touched, Escape ends it.
#[test]
fn a_photo_is_set_upright_by_lines() {
    let mut r = Rig::new();
    let _f = files(&mut r, "guides");
    r.run("click photo.tabs/photo.frame\nclick inspector/photo/guides.draw");
    let s = schemas::clip_video();
    let turn = |r: &Rig| ["rotation", "pitch", "yaw"].map(|k| r.clip(0).video.f(s, s.find(k).unwrap(), Time::ZERO));
    let lines = |r: &Rig| pn_commands::tools::photo_upright::lines(&r.clip(0));
    let draw = |r: &mut Rig, a: (f32, f32), b: (f32, f32)| {
        let ((x, y), (u, v)) = (r.at(a.0, a.1), r.at(b.0, b.1));
        r.run(&format!("mouse {x} {y}\ndown {x} {y}\nmouse {} {}\nmouse {u} {v}\nup {u} {v}", (x + u) * 0.5, (y + v) * 0.5));
    };
    draw(&mut r, (0.25, 0.9), (0.28, 0.1));
    let one = turn(&r);
    assert!(lines(&r).len() == 1 && one[0] < -1.0 && one[1..] == [0.0, 0.0], "one line straightens: {one:?} {:?}", lines(&r));
    // the other side leans the other way: the photo is turned in space
    draw(&mut r, (0.75, 0.9), (0.66, 0.1));
    let two = turn(&r);
    assert!(lines(&r).len() == 2 && two[1].abs() > 2.0, "{two:?}");
    // an end is moved: back where the line stands by itself
    let l = lines(&r)[1];
    let end = r.lies_at(l[2], l[3]);
    r.run(&format!("mouse {} {}\ndown {} {}\nmouse {} {}\nup {} {}", end.x, end.y, end.x, end.y, end.x + 9.0, end.y, end.x + 18.0, end.y));
    assert!(lines(&r).len() == 2 && lines(&r)[1] != l && turn(&r) != two);
    let first = lines(&r)[0];
    r.run("key backspace");
    assert_eq!((lines(&r), turn(&r)[1]), (vec![first], 0.0), "the one that was touched goes");
    r.run("key cmd+z");
    assert_eq!(lines(&r).len(), 2);
    r.run("key escape");
    assert!(!r.h.dump().contains("viewer/guides"), "it ended");
    assert_eq!(turn_of(&r.clip(1)), [0.0; 3], "it is of one photo");
}
fn turn_of(c: &Clip) -> [f32; 3] {
    let s = schemas::clip_video();
    ["rotation", "pitch", "yaw"].map(|k| c.video.f(s, s.find(k).unwrap(), Time::ZERO))
}
#[test]
fn what_is_set_in_the_tabs_is_kept() {
    let mut r = Rig::new();
    r.run("click photo.tabs/photo.light");
    r.set("whites", "30");
    r.set("blacks", "-20");
    assert_eq!((r.node("whites")[0], r.node("blacks")[0]), (30.0, -20.0));
    r.run("click photo.tabs/photo.colour");
    r.run("click inspector/photo/photo.blue");
    r.set("slice_blue.1", "-40");
    r.set("slice_blue.0", "25");
    // (luminance: what is lighter is less dense)
    assert_eq!(r.node("slice_blue"), [-25.0, -40.0, 0.0, 0.0]);
    assert_eq!(r.node("slice_red"), [0.0; 4]);
    r.run("click photo.tabs/photo.frame");
    r.set("distortion", "20");
    r.set("vertical", "5");
    let s = schemas::clip_video();
    let of = |c: &Clip| (c.video.f(s, schemas::cv::DISTORT, Time::ZERO), c.video.f(s, schemas::cv::PITCH, Time::ZERO));
    assert_eq!(of(&r.clip(0)), (0.2, 5.0));
    assert_eq!(of(&r.clip(1)), (0.2, 0.0), "a set has one lens; how a photo lies is its own");
    assert!(r.clip(0).video.get(s, schemas::cv::CROP, Time::ZERO).iter().all(|v| *v > 1.0), "what is left has no empty corner");
    r.run("click photo.tabs/photo.detail");
    r.set("sharpening", "80");
    r.set("sharpening_masking", "40");
    let p = r.sh.s.app.engine.doc.snapshot();
    let fx = &p.groups[0].fx;
    assert!(fx.len() == 1 && fx[0].kind == "unsharp_mask" && (pn_commands::tools::photo_effects::value(fx, "sharpening_masking") - 40.0).abs() < 0.1, "{fx:?}");
}
/// The Frame tab has the second term of the lens beside Distortion: Edge distortion, of the whole set, as `photo op=edit edge_distortion` sets it; its row says its name.
#[test]
fn edge_distortion_is_set_in_the_frame_tab() {
    let mut r = Rig::new();
    r.run("click photo.tabs/photo.frame");
    r.set("edge_distortion", "30");
    let s = schemas::clip_video();
    let of = |c: &Clip| (c.video.f(s, schemas::cv::DISTORT_EDGE, Time::ZERO), c.video.f(s, schemas::cv::DISTORT, Time::ZERO));
    assert_eq!(of(&r.clip(0)), (0.3, 0.0));
    assert_eq!(of(&r.clip(1)), (0.3, 0.0), "a set has one lens");
    assert!(r.clip(0).video.get(s, schemas::cv::CROP, Time::ZERO).iter().all(|v| *v > 1.0), "what is left has no empty corner");
    r.run("click inspector/photo/edge_distortion");
    let d = r.h.dump();
    assert!(d.lines().any(|l| l.contains("hint") && l.contains("Edge distortion")), "{}", d.lines().filter(|l| l.contains("hint")).collect::<Vec<_>>().join("\n"));
}
/// The line below says what the row is called, never what the program calls it.
#[test]
fn every_row_says_its_name() {
    let mut r = Rig::new();
    for (tab, row, name) in [("detail", "clarity", "Clarity"), ("frame", "distortion", "Distortion"), ("colour", "black_and_white", "Black and white"), ("detail", "sharpening", "Sharpening")] {
        r.run(&format!("click photo.tabs/photo.{tab}\nclick inspector/photo/{row}"));
        let d = r.h.dump();
        assert!(!d.lines().any(|l| l.contains("hint") && l.contains("ui:photo")), "{row}");
        assert!(d.lines().any(|l| l.contains("hint") && l.contains(name)), "{row}: {}", d.lines().filter(|l| l.contains("hint")).collect::<Vec<_>>().join("\n"));
    }
}
/// A tab in which something was changed has a dot; what import did is no change. Contrast and saturation are said as how much more there is, by photographers' names.
#[test]
fn tabs_say_what_was_changed() {
    let mut r = Rig::new();
    let dots = |r: &Rig| -> Vec<String> { r.h.dump().lines().filter(|l| l.contains("photo.tabs/photo.") && l.contains("modified")).filter_map(|l| l.split("photo.tabs/photo.").nth(1)).map(|l| l.split_whitespace().next().unwrap_or("").to_string()).collect() };
    // what a camera was like, and a light that a set was given, are nobody's change
    r.sh.s.app.engine.doc.edit("start", "", |p| {
        let (seq, c) = (p.sequences.values().find(|q| q.album).unwrap().id, p.sequences.values().find(|q| q.album).unwrap().video[0].clips[0].id);
        pn_model::edit::mutate_grade(p, seq, c, |_| Ok(()))?;
        let n = pn_model::edit::add_node(p, seq, c, NodeType::Corrector, 0, false, false)?;
        pn_model::edit::mutate_graph(p, seq, c, n, |g| {
            let n = g.node_mut(n).context("node")?;
            n.label = "As the camera showed it".into();
            n.params.set_f(schemas::node(), "exposure", 1.2)
        })
    }).unwrap();
    r.settle();
    assert!(dots(&r).is_empty(), "{:?}", dots(&r));
    r.run("click photo.tabs/photo.light");
    r.set("contrast", "20");
    assert!((r.node("contrast")[0] - 1.2).abs() < 1e-4, "{:?}", r.node("contrast"));
    assert_eq!(dots(&r).len(), 1);
    r.run("click inspector/photo/highlights");
    assert!(r.h.dump().lines().any(|l| l.contains("hint") && l.contains("Highlights") && !l.contains("Recovery")));
    r.run("click photo.tabs/photo.colour");
    r.set("saturation", "-30");
    assert!((r.node("saturation")[0] - 0.7).abs() < 1e-4);
    r.set("grading_balance", "50");
    assert!((r.node("log_low_range")[0] - 0.233).abs() < 1e-3 && (r.node("log_high_range")[0] - 0.45).abs() < 1e-3);
    assert_eq!(dots(&r).len(), 2, "{:?}", dots(&r));
}
/// The title of the section makes the crop the subject: the photo is whole, and its handles change this photo alone. A corner keeps the shape, a side does not, a pull
/// beside it turns the photo, and no corner is empty.
#[test]
fn a_photo_is_cropped_by_hand() {
    let mut r = Rig::new();
    let s = schemas::clip_video();
    let cut = |r: &Rig, i: usize| r.clip(i).video.get(s, schemas::cv::CROP, Time::ZERO);
    // a photo that is there
    let dir = std::env::temp_dir().join(format!("pn-crop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("photo.png");
    let i = pn_media::Image { w: 600, h: 400, px: (0..600 * 400).map(|i| [(i % 600) as f32 / 600.0, 0.4, 0.3, 1.0]).collect(), color_space: "srgb".into() };
    std::fs::write(&file, pn_media::encode_image(&i, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
    r.sh.s.app.engine.doc.edit("found", "", |p| {
        let m = p.sequences.values().find(|q| q.album).unwrap().video[0].clips[0].media;
        let m = p.media_mut(m)?;
        (m.path, m.offline) = (file.to_string_lossy().into_owned(), false);
        Ok(())
    }).unwrap();
    r.settle();
    r.run("click photo.tabs/photo.frame");
    assert!(!r.h.dump().contains("viewer/crop/topLeft"), "nothing lies over a photo that nobody crops");
    r.run("click inspector/photo/photo.crop");
    r.run("drag viewer/crop/topLeft 60 40");
    let c = cut(&r, 0);
    println!("{c:?}");
    let (w, h) = (600.0 - c[0] - c[1], 400.0 - c[2] - c[3]);
    assert!(c[0] > 5.0 && c[1] < 0.5 && c[2] > 3.0 && c[3] < 0.5 && (w / h - 1.5).abs() < 0.02, "left, right, top, bottom {c:?}");
    r.run("drag viewer/crop/right -80 0");
    let e = cut(&r, 0);
    assert!(e[1] > 5.0 && (e[0] - c[0]).abs() < 0.5 && (e[2] - c[2]).abs() < 0.5, "{e:?}");
    assert_eq!(cut(&r, 1), [0.0; 4], "a crop is of one photo");
    r.run("key cmd+z");
    assert_eq!(cut(&r, 0), c, "one pull is one step");
    r.run("click photo.tabs/photo.light");
    assert!(!r.h.dump().contains("viewer/crop/topLeft"), "the handles go with the tab");
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_dir(&dir);
}
/// Every brightness is one code and the other way round, white too; what is seen at 80 stands at 80 in the histogram behind the curve.
#[test]
fn the_curve_of_a_photo_has_the_scale_that_is_seen() {
    let space = pn_color::space("davinci-intermediate");
    let drt = pn_color::DrtParams::new(pn_color::Drt::Pounce, space.gamut, pn_color::space("rec709-g24"), 100.0);
    let d = pn_commands::tools::photo_like::Display { space, drt };
    let s = pn_views::desk::curves::Seen::new(|x| d.tone(x));
    for i in 0..=100 {
        let v = i as f32 / 100.0;
        assert!((s.of(s.code(v)) - v).abs() < 2e-3, "{v}: {} {}", s.code(v), s.of(s.code(v)));
    }
    for c in [0.1, 0.25, 0.4, 0.5] {
        assert!((s.of(c) - d.tone(c)).abs() < 2e-3, "{c} is seen at {}, not at {}", d.tone(c), s.of(c));
        assert!((s.code(s.of(c)) - c).abs() < 1e-3, "{c}");
    }
    assert!((0..400).all(|i| s.of((i + 1) as f32 / 400.0) > s.of(i as f32 / 400.0)));
    // middle grey is seen at a little over a third
    let grey = s.of(space.mid_grey() as f32);
    assert!((0.3..0.5).contains(&grey), "{grey}");
    let mut h = vec![0.0; 256];
    h[(s.code(0.8) * 256.0) as usize] = 1.0;
    let seen = s.histogram(&h);
    let top = (0..256).max_by(|a, b| seen[*a].total_cmp(&seen[*b])).unwrap();
    assert!((top as f32 / 256.0 - 0.8).abs() < 0.02, "{top}");
}
