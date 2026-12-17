//! Tracking, stabilisation, outline windows and picture quality from the interface, on short pieces of the camera kit (media/kit).
use pn_base::{Id, Time};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const DUNES: &str = "NIKON Z f/DSC_2101.MOV";
const NEON: &str = "HD/CLIP0001.MP4";

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}
struct Rig {
    sh: Shell,
    h: Headless,
    clip: Id,
    media: Id,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl Rig {
    /// The Color page with one clip of a kit file, `frames` long from source frame `from`.
    fn new(file: &str, from: i64, frames: i64) -> Option<Rig> {
        let path = root().join("media/kit").join(file);
        if !path.is_file() {
            pn_base::skips::missing(&format!("{}", path.display()));
            return None;
        }
        set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        pn_base::set_cache_dir(Some(root().join("target/scratch/vision/views")));
        let app = App::new(Engine::new());
        let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
        call("media_import", json!({"paths": [path.to_string_lossy()]}));
        let media = *app.engine.doc.snapshot().media.keys().next().unwrap();
        call("timeline", json!({"op": "from_media", "name": "T", "media": [format!("media:{media}")]}));
        let seq = app.engine.doc.snapshot().active().unwrap().clone();
        let clip = seq.video[0].clips[0].id;
        app.engine
            .doc
            .edit("piece", "", |p| {
                let c = p.clip_mut(seq.id, clip)?;
                (c.src_in, c.dur) = (seq.rate.from_frame(from), seq.rate.from_frame(frames));
                Ok(())
            })
            .unwrap();
        let mut sh = Shell::new(app);
        sh.s.page = Page::Color;
        let mut r = Rig { sh, h: Headless::new(1728.0, 1500.0, 1.0), clip, media, _home };
        r.steps(6);
        r.sh.s.click(Obj::Clip(clip), None);
        r.steps(4);
        Some(r)
    }
    fn steps(&mut self, n: usize) {
        for _ in 0..n {
            let Rig { sh, h, .. } = self;
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", self.h.dump());
        }
        self.steps(3);
    }
    #[track_caller]
    fn cmd(&mut self, id: &str) {
        assert_eq!(self.h.ui.cmds.reason(id), None, "{id}");
        self.h.ui.run(id);
        self.steps(3);
    }
    fn reason(&self, id: &str) -> String {
        self.h.ui.cmds.reason(id).unwrap_or_else(|| panic!("{id} can be used")).to_string()
    }
    /// Until nothing runs in the background.
    #[track_caller]
    fn wait(&mut self) {
        let end = Instant::now() + Duration::from_secs(240);
        while self.sh.s.tasks.running() > 0 {
            assert!(Instant::now() < end, "the work does not end");
            self.steps(1);
            std::thread::sleep(Duration::from_millis(10));
        }
        self.steps(4);
    }
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let end = Instant::now() + Duration::from_secs(120);
        while !f(self) {
            assert!(Instant::now() < end, "{what}");
            self.steps(1);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn p(&self) -> ProjectRef {
        self.sh.s.app.engine.doc.snapshot()
    }
    fn clip(&self) -> ClipRef {
        self.p().active().unwrap().clip(self.clip).unwrap().clone()
    }
    fn call(&mut self, tool: &str, a: Value) -> Value {
        let r = self.sh.s.app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
        self.steps(3);
        r
    }
    fn windows(&self) -> Vec<Window> {
        self.clip().grade.as_ref().map(|g| g.nodes[0].windows.clone()).unwrap_or_default()
    }
    fn select_window(&mut self) -> Id {
        let w = self.windows()[0].id;
        let n = self.clip().grade.as_ref().unwrap().nodes[0].id;
        self.sh.s.set_sub(Obj::Window(self.clip, n, w));
        self.steps(3);
        w
    }
    fn steps_made(&self) -> usize {
        self.sh.s.app.engine.doc.position().0
    }
}

#[test]
fn esc_takes_tracking_back_and_stop_keeps_it() {
    let Some(mut r) = Rig::new(DUNES, 30, 220) else { return };
    let clip = r.clip;
    r.call("grade_node", json!({"op": "window_add", "clip": format!("clip:{clip}"), "shape": "circle", "values": {"center": [0.78, 0.7], "size": [0.13, 0.15]}}));
    r.select_window();
    r.sh.s.playback().seek(Time::ZERO, false);
    r.steps(6);
    let (before, n) = (r.p(), r.steps_made());
    r.cmd("track.forward");
    assert!(r.reason("track.forward").contains("being tracked"), "{}", r.reason("track.forward"));
    r.until("tracking starts", |r| r.sh.s.tasks.list().iter().any(|t| t.fraction().is_some_and(|f| f > 0.03)));
    r.run("key escape");
    r.wait();
    assert!(*r.p() == *before && r.steps_made() == n, "Esc restores");
    assert!(r.select_window() != 0);
    // stopped: what was tracked is there, one undo step takes it away
    r.cmd("track.forward");
    r.until("tracking starts", |r| {
        r.sh.s.tasks.list().iter().any(|t| t.name().contains("orward") && t.fraction().is_some_and(|f| f > 0.03))
    });
    r.cmd("track.stop");
    r.wait();
    let k = r.windows()[0].params.keys("track_pos").cloned().expect("keys of the frames that were done");
    let end = k.last().unwrap().t;
    assert!(end > Time::ZERO && end < r.clip().dur - Time::SECOND / 4, "{end:?}");
    assert_eq!(r.steps_made(), n + 1);
    r.run("key cmd+z");
    assert!(*r.p() == *before);
    // without stopping, with the keys of the tab
    r.call("param_set", json!({"target": format!("clip:{clip}"), "values": {"name": "Dunes"}}));
    r.sh.s.playback().seek(Time::SECOND * 3, false);
    r.steps(6);
    r.select_window();
    r.run("key shift+t");
    r.wait();
    assert!(r.windows()[0].params.animated("track_pos"));
    r.cmd("track.clear");
    assert!(!r.windows()[0].params.animated("track_pos"));
}
/// The tracker with Planar: perspective can be chosen there and only there, is written and is cleared with the rest.
#[test]
fn a_window_is_tracked_in_perspective_from_its_tab() {
    let Some(mut r) = Rig::new(DUNES, 30, 24) else { return };
    let clip = r.clip;
    r.call("grade_node", json!({"op": "window_add", "clip": format!("clip:{clip}"), "shape": "linear", "values": {"center": [0.78, 0.7], "size": [0.13, 0.15]}}));
    r.select_window();
    r.sh.s.playback().seek(Time::ZERO, false);
    r.steps(6);
    r.run("click tabs/tracker");
    let check = |r: &Rig| r.h.tree().nodes.iter().any(|n| n.label == "Perspective" && n.path.contains("tracker"));
    assert!(!check(&r), "{}", r.h.dump());
    let mode = r.h.tree().nodes.iter().find(|n| n.role == pn_ui::prelude::Role::Dropdown && n.value == "Region").map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.run(&format!("click {mode}\nwait 0.2\nclick popup/planar"));
    r.steps(4);
    assert!(check(&r), "{}", r.h.dump());
    r.select_window();
    r.cmd("track.forward");
    r.wait();
    let w = r.windows()[0].clone();
    assert!(w.params.keys("track_persp").is_some() || !w.params.is_default("track_persp"), "{:?}", w.params);
    assert!(w.params.animated("track_pos"));
    r.steps(4);
    r.cmd("track.clear");
    assert!(schemas::TRACKED.iter().all(|k| r.windows()[0].params.is_default(k) && !r.windows()[0].params.animated(k)), "{:?}", r.windows()[0].params);
    // without it
    let at = r.h.tree().nodes.iter().find(|n| n.label == "Perspective").unwrap().path.clone();
    r.run(&format!("click {at}"));
    r.select_window();
    r.cmd("track.forward");
    r.wait();
    let w = r.windows()[0].clone();
    assert!(w.params.animated("track_pos") && w.params.is_default("track_persp") && !w.params.animated("track_persp"));
}
#[test]
fn the_viewer_goes_along_with_a_running_track() {
    let Some(mut r) = Rig::new(DUNES, 30, 220) else { return };
    let clip = r.clip;
    r.call("grade_node", json!({"op": "window_add", "clip": format!("clip:{clip}"), "shape": "circle", "values": {"center": [0.78, 0.7], "size": [0.13, 0.15]}}));
    let w = r.select_window();
    let home = Time::SECOND / 2;
    r.sh.s.playback().seek(home, false);
    r.steps(6);
    let home = r.sh.s.playback().position();
    r.cmd("track.forward");
    r.until("points", |r| !r.sh.s.viewer.track.points.is_empty() && !r.sh.s.viewer.track.outline.is_empty());
    assert_eq!(r.sh.s.viewer.track.window, w);
    r.until("the picture moves on", |r| {
        r.sh.s.playback().position() > home + Time::SECOND / 8 && r.sh.s.f.t == r.sh.s.playback().position()
    });
    // another page: the run goes on, and nothing is left behind
    r.sh.s.page = Page::Edit;
    r.steps(3);
    r.sh.s.page = Page::Color;
    r.cmd("track.stop");
    r.wait();
    assert!(r.sh.s.viewer.track == Default::default() && r.sh.s.playback().position() == home, "{:?}", r.sh.s.playback().position());
    // whoever moves the playhead keeps it
    r.cmd("track.forward");
    r.until("points", |r| !r.sh.s.viewer.track.points.is_empty());
    r.sh.s.playback().seek(Time::SECOND * 4, false);
    r.steps(3);
    let there = r.sh.s.playback().position();
    let t = r.sh.s.viewer.track.clone();
    r.until("it goes on", |r| r.sh.s.viewer.track != t);
    assert_eq!(r.sh.s.playback().position(), there);
    r.cmd("track.stop");
    r.wait();
    assert!(r.sh.s.playback().position() == there && r.sh.s.viewer.track == Default::default());
}
#[test]
fn a_subject_is_picked_with_a_click() {
    let Some(mut r) = Rig::new(NEON, 10, 8) else { return };
    let clip = format!("clip:{}", r.clip);
    let o = r.call("mask", json!({"op": "object", "clip": clip, "subject": "objects"}));
    let x: Outline = serde_json::from_value(o["masks"][0]["outline"].clone()).unwrap();
    let rate = r.p().active().unwrap().rate;
    r.sh.s.playback().seek(rate.from_frame(x.frame - 10), false);
    r.steps(6);
    // Esc ends it
    r.cmd("window.pick");
    assert_eq!(r.sh.s.pick.aim, Some(pn_views::desk::pick::Aim::Subject));
    // where the picture is
    let mut probe = |x: f32, y: f32| {
        r.h.mouse_move(x, y);
        r.steps(2);
        r.sh.s.pick.hover
    };
    let spots: Vec<(f32, f32, f32, f32)> = (0..60)
        .flat_map(|i| (0..50).map(move |j| (i as f32 * 28.0 + 10.0, j as f32 * 28.0 + 40.0)))
        .filter_map(|(x, y)| probe(x, y).map(|h| (x, y, h.x, h.y)))
        .filter(|s| (0.05..0.95).contains(&s.2) && (0.05..0.95).contains(&s.3))
        .collect();
    let (a, b) = (
        spots.iter().min_by(|a, b| (a.2 + a.3).total_cmp(&(b.2 + b.3))).unwrap(),
        spots.iter().max_by(|a, b| (a.2 + a.3).total_cmp(&(b.2 + b.3))).unwrap(),
    );
    let at = x.at.unwrap();
    let px = a.0 + (at[0] - a.2) / (b.2 - a.2) * (b.0 - a.0);
    let py = a.1 + (at[1] - a.3) / (b.3 - a.3) * (b.1 - a.1);
    r.run("key escape");
    assert!(r.sh.s.pick.aim.is_none() && r.windows().is_empty());
    r.cmd("window.pick");
    r.h.mouse_move(px, py);
    r.steps(2);
    r.h.mouse_down(px, py);
    r.steps(1);
    r.h.mouse_up(px, py);
    r.steps(3);
    assert!(r.sh.s.pick.aim.is_none(), "one click");
    r.wait();
    let w = r.windows();
    assert!(w.len() == 1 && w[0].outline.as_ref().is_some_and(|o| o.at.is_some()), "{w:?}");
    // a group has no place in a picture
    let seq = r.p().active_sequence;
    let id = r.clip;
    let group = r.sh.s.app.engine.doc.edit("group", "", |p| pn_model::edit::group_clips(p, seq, &[id], None, "G")).unwrap();
    r.call("grade_node", json!({"op": "window_add", "clip": format!("group:{group}"), "shape": "circle"}));
    let n = r.p().groups[0].pre.as_ref().unwrap().nodes[0].id;
    r.sh.s.set_sub(Obj::Node(group, n));
    r.steps(4);
    assert!(r.reason("window.pick").contains("one clip"), "{}", r.reason("window.pick"));
    r.cmd("window.object");
    r.wait();
    assert!(r.p().groups[0].pre.as_ref().unwrap().nodes[0].windows.iter().any(|w| w.kind == WindowType::Matte));
}
#[test]
fn what_cannot_be_tracked_says_why() {
    let Some(mut r) = Rig::new(NEON, 10, 30) else { return };
    let clip = r.clip;
    let seq = r.p().active_sequence;
    // a window of the timeline
    r.call("grade_node", json!({"op": "window_add", "clip": format!("timeline:{seq}"), "shape": "circle"}));
    let (n, w) = {
        let p = r.p();
        let g = p.active().unwrap().grade.clone().unwrap();
        (g.nodes[0].id, g.nodes[0].windows[0].id)
    };
    r.sh.s.set_sub(Obj::Window(seq, n, w));
    r.steps(3);
    assert!(r.reason("track.forward").contains("timeline"), "{}", r.reason("track.forward"));
    // clips without footage
    r.call("grade_node", json!({"op": "window_add", "clip": format!("clip:{clip}"), "shape": "circle"}));
    for (kind, word) in [
        (ClipKind::Compound, "compound"),
        (ClipKind::Multicam, "multicam"),
        (ClipKind::Adjustment, "adjustment"),
        (ClipKind::Title, "Titles"),
    ] {
        r.sh.s
            .app
            .engine
            .doc
            .edit("kind", "", |p| {
                let inner = p.add_sequence(Sequence::default());
                let c = p.clip_mut(seq, clip)?;
                (c.kind, c.sequence) =
                    (kind, if c.is_nested() || kind == ClipKind::Compound || kind == ClipKind::Multicam { inner } else { 0 });
                Ok(())
            })
            .unwrap();
        r.steps(3);
        r.select_window();
        let why = r.reason("track.forward");
        assert!(why.contains(word), "{kind:?}: {why}");
        r.sh.s.click(Obj::Clip(clip), None);
        r.steps(3);
        assert!(r.reason("clip.stabilize").contains(word), "{kind:?}: {}", r.reason("clip.stabilize"));
    }
    // a person looking at the tab reads it there
    r.select_window();
    r.run("click tabs/tracker");
    assert!(r.h.dump().contains("Titles and generators"), "{}", r.h.dump());
}
/// V-6, Z1: what was measured for a project is not written into a copy of it with the same ids that is open when the work ends.
#[test]
fn work_stays_with_its_project() {
    let Some(mut r) = Rig::new(DUNES, 63, 13) else { return };
    let clip = r.clip;
    let dir = std::env::temp_dir().join(format!("pounce-vision-work-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    r.call("grade_node", json!({"op": "window_add", "clip": format!("clip:{clip}"), "shape": "circle", "values": {"center": [0.78, 0.7], "size": [0.13, 0.15]}}));
    let (film, copy) = (dir.join("film.pounce"), dir.join("copy.pounce"));
    let doc = r.sh.s.app.engine.doc.clone();
    doc.save(Some(&film)).unwrap();
    std::fs::copy(&film, &copy).unwrap();
    for id in ["clip.stabilize", "track.forward"] {
        for elsewhere in [true, false] {
            doc.switch(Ready::read(&film).unwrap());
            r.steps(4);
            r.sh.s.click(Obj::Clip(clip), None);
            r.steps(4);
            r.select_window();
            r.sh.s.playback().seek(Time::ZERO, false);
            r.steps(6);
            let next = Ready::read(&copy).unwrap();
            assert_eq!(r.h.ui.cmds.reason(id), None, "{id}");
            r.h.ui.run(id);
            r.steps(1);
            let done = doc.history().len() > 1;
            if !elsewhere {
                r.wait();
                assert!(doc.history().len() > 1, "{id}: nothing was done");
                // the next run measures again
                if let Some(set) = r.clip().stabilization.as_ref() {
                    let _ = std::fs::remove_file(pn_render::steady::place(set, &r.p().media[&r.media], 0));
                }
                continue;
            }
            doc.switch(next);
            let then = (*r.p()).clone();
            r.wait();
            r.steps(8);
            let said = format!("{:?}", r.sh.s.tasks.list().first().map(|t| t.state()));
            assert!(*r.p() == then && doc.history().len() == 1, "{id}: the copy was changed");
            assert!(done || said.contains("not applied"), "{id}: {said}");
        }
    }
    let _ = std::fs::remove_dir_all(dir);
}
#[test]
fn a_clip_is_stabilised_from_its_inspector() {
    let Some(mut r) = Rig::new(DUNES, 60, 40) else { return };
    r.sh.s.page = Page::Edit;
    let clip = r.clip;
    r.sh.s.click(Obj::Clip(clip), None);
    r.steps(6);
    assert!(r.reason("clip.unstabilize").contains("Not stabilised"));
    r.cmd("clip.stabilize");
    assert_eq!(r.reason("clip.stabilize"), "Being analysed");
    r.wait();
    let set = r.clip().stabilization.clone().expect("stabilised");
    assert!(r.reason("clip.stabilize").contains("already"));
    // its settings are rows of the Inspector
    if let Some(h) = r.sh.s.app.engine.doc.history().last() {
        assert!(h.label.contains("Stabilise"), "{}", h.label)
    }
    r.call("param_set", json!({"target": format!("clip:{clip}"), "values": {"stab_lock": true}}));
    assert!(r.clip().stabilization.as_ref().unwrap().lock);
    // the measurement is lost: it says so and the same button makes it again
    let m = r.p().media[&r.media].clone();
    std::fs::remove_file(pn_render::steady::place(&set, &m, 0)).unwrap();
    std::thread::sleep(Duration::from_millis(5200));
    r.until("it is noticed", |r| r.h.ui.cmds.reason("clip.stabilize").is_none());
    r.cmd("clip.stabilize");
    r.wait();
    assert!(pn_render::steady::place(&set, &m, 0).is_file() && r.clip().stabilization.as_ref().unwrap().lock);
    r.cmd("clip.unstabilize");
    assert!(r.clip().stabilization.is_none());
    // cancelled: nothing happens
    let _ = std::fs::remove_file(pn_render::steady::place(&set, &m, 0));
    let before = r.p();
    r.cmd("clip.stabilize");
    r.sh.s.tasks.list()[0].cancel();
    r.wait();
    assert!(*r.p() == *before);
}
#[test]
fn an_outline_window_is_made_in_the_windows_tab() {
    let Some(mut r) = Rig::new(NEON, 10, 12) else { return };
    r.cmd("window.object");
    assert_eq!(r.reason("window.object"), "Being analysed");
    r.wait();
    let w = r.windows();
    assert!(!w.is_empty() && w.iter().all(|w| w.kind == WindowType::Matte && w.outline.is_some()), "{w:?}");
    // the new window is the subject; it needs no tracking and has no handles
    assert!(r.sh.s.sub.iter().any(|o| matches!(o, Obj::Window(_, _, x) if w.iter().any(|w| w.id == *x))));
    assert!(r.reason("track.forward").contains("by itself"));
    r.run("click tabs/windows");
    assert!(r.h.dump().contains("Outline"), "{}", r.h.dump());
    let m = r.p().media[&r.media].clone();
    // what this version found is as it finds it: nothing is made and no step is written
    let at = r.steps_made();
    r.cmd("window.remake");
    r.wait();
    assert!(r.windows() == w && r.steps_made() == at, "{:?}", r.windows());
    assert!(r.h.dump().contains("as this version finds it already"), "{}", r.h.dump());
    // masks of an earlier version are found again in one step, keep their files, and undo has them back
    let file = |o: &Outline| pn_render::mattes::place(o, &m, 0);
    let old: Vec<Vec<u8>> = w.iter().map(|w| {
        let f = file(w.outline.as_ref().unwrap());
        let mut t = pn_vision::mask::MaskTrack::load(&f, m.info.fingerprint).unwrap();
        t.way = 0;
        t.save(&f).unwrap();
        std::fs::read(&f).unwrap()
    }).collect();
    r.cmd("window.remake");
    r.wait();
    let now = r.windows();
    assert!(r.steps_made() == at + 1 && now.len() == w.len() && now.iter().all(|w| w.outline.as_ref().unwrap().way == pn_vision::mask::WAY), "{now:?}");
    assert!(now.iter().all(|w| pn_vision::mask::MaskTrack::is_of_today(&file(w.outline.as_ref().unwrap()))));
    assert!(w.iter().zip(&old).all(|(w, d)| std::fs::read(file(w.outline.as_ref().unwrap())).unwrap() == *d), "those from before are there");
    r.run("key cmd+z");
    assert!(r.windows() == w);
    for w in &w {
        std::fs::remove_file(pn_render::mattes::place(w.outline.as_ref().unwrap(), &m, 0)).unwrap();
    }
    std::thread::sleep(Duration::from_millis(5200));
    r.until("it is noticed", |r| r.h.dump().contains("The mask is not on this Mac"));
    r.cmd("window.remake");
    r.wait();
    assert!(w.iter().all(|w| pn_render::mattes::place(w.outline.as_ref().unwrap(), &m, 0).is_file()));
    r.run("key cmd+z");
    assert!(r.windows().is_empty());
}
#[test]
fn media_is_judged_from_its_menu() {
    let Some(mut r) = Rig::new(NEON, 10, 12) else { return };
    r.sh.s.page = Page::Media;
    let media = r.media;
    r.sh.s.click(Obj::Media(media), None);
    r.steps(6);
    for id in ["media.quality", "media.bestFrames"] {
        r.cmd(id);
        assert_eq!(r.reason(id), "Being analysed");
        r.wait();
    }
    let m = r.p().media[&media].clone();
    let score: f64 = m.info.meta["quality.score"].parse().unwrap();
    assert!((1.0..=100.0).contains(&score) && m.info.meta.contains_key("quality.flaws"), "{:?}", m.info.meta);
    assert!(m.info.meta["quality.best_frames"].split(' ').count() >= 3);
    r.steps(6);
    let t = r.h.dump();
    assert!(
        t.contains("quality_score") && t.contains("best4"),
        "{}",
        t.lines().filter(|l| l.contains("quality")).collect::<Vec<_>>().join("\n")
    );
    // a best frame opens in the source viewer
    r.run("click inspector/tabs/metadata");
    r.steps(6);
    r.run("click media∕quality/best3");
    let best: Vec<f64> = m.info.meta["quality.best_frames"].split(' ').map(|t| t.parse().unwrap()).collect();
    assert!((r.sh.s.app.engine.source.position().secs() - best[3]).abs() < 0.03 && r.sh.s.source.media == media);
    // both are undo steps
    r.run("key cmd+z");
    assert!(!r.p().media[&media].info.meta.contains_key("quality.best_frames"));
}
/// Where a place of the frame is on the screen (the pointer is asked).
fn on_screen(r: &mut Rig) -> impl Fn([f32; 2]) -> (f32, f32) + use<> {
    let mut probe = |x: f32, y: f32| {
        r.h.mouse_move(x, y);
        r.steps(2);
        r.sh.s.pick.hover
    };
    let spots: Vec<(f32, f32, f32, f32)> = (0..60)
        .flat_map(|i| (0..50).map(move |j| (i as f32 * 28.0 + 10.0, j as f32 * 28.0 + 40.0)))
        .filter_map(|(x, y)| probe(x, y).map(|h| (x, y, h.x, h.y)))
        .filter(|s| (0.05..0.95).contains(&s.2) && (0.05..0.95).contains(&s.3))
        .collect();
    let a = *spots.iter().min_by(|a, b| (a.2 + a.3).total_cmp(&(b.2 + b.3))).unwrap();
    let b = *spots.iter().max_by(|a, b| (a.2 + a.3).total_cmp(&(b.2 + b.3))).unwrap();
    move |at| (a.0 + (at[0] - a.2) / (b.2 - a.2) * (b.0 - a.0), a.1 + (at[1] - a.3) / (b.3 - a.3) * (b.1 - a.1))
}
fn click_at(r: &mut Rig, p: (f32, f32)) {
    r.h.mouse_move(p.0, p.1);
    r.steps(2);
    r.h.mouse_down(p.0, p.1);
    r.steps(1);
    r.h.mouse_up(p.0, p.1);
    r.steps(3);
}
/// color-roto: the features of a window are looked at in the viewer, left out and added with a click, and the next run keeps to them; one frame of a track is
/// moved by a drag.
#[test]
fn features_are_chosen_and_a_frame_is_corrected_by_hand() {
    let Some(mut r) = Rig::new(DUNES, 30, 40) else { return };
    let clip = r.clip;
    r.call("grade_node", json!({"op": "window_add", "clip": format!("clip:{clip}"), "shape": "circle", "values": {"center": [0.78, 0.7], "size": [0.13, 0.15]}}));
    r.select_window();
    r.sh.s.playback().seek(Time::ZERO, false);
    r.steps(6);
    let to = on_screen(&mut r);
    r.select_window();
    r.run("click tabs/tracker");
    r.select_window();
    let n = r.steps_made();
    r.cmd("track.features");
    r.until("the features are found", |r| r.sh.s.viewer.track.points.len() > 20);
    r.wait();
    let all = r.sh.s.viewer.track.points.clone();
    assert!(all.iter().all(|p| p.1) && r.sh.s.viewer.track.window == 0, "the handles stay");
    // one that stands alone: a click leaves it out (it is shown as lost), another one takes it back
    let one = all[0].0;
    click_at(&mut r, to([one.x, one.y]));
    r.wait();
    let now = r.sh.s.viewer.track.points.clone();
    assert_eq!(now.iter().filter(|p| !p.1).count(), 1, "one place is left out");
    assert!(now.iter().filter(|p| p.1).all(|p| (p.0.x - one.x).hypot(p.0.y - one.y) > 0.004), "nothing is followed there");
    click_at(&mut r, to([one.x, one.y]));
    r.wait();
    assert!(r.sh.s.viewer.track.points.iter().all(|p| p.1));
    // a place where nothing can be followed is said, and is not kept (the sky)
    click_at(&mut r, to([0.2, 0.05]));
    r.wait();
    let few = r.sh.s.viewer.track.points.len();
    click_at(&mut r, to([one.x, one.y]));
    r.wait();
    r.steps(6);
    assert!(few >= all.len() - 2 && r.sh.s.viewer.track.points.iter().any(|p| !p.1));
    assert_eq!(r.steps_made(), n, "choosing changes nothing in the project");
    // the next run keeps to it, and puts the choosing away
    r.cmd("track.forward");
    assert!(r.sh.s.pick.aim.is_none());
    r.wait();
    let w = r.windows()[0].clone();
    assert!(w.params.animated("track_pos") && r.sh.s.viewer.track == Default::default(), "{:?}", r.sh.s.viewer.track);
    // points are followed one by one: there it says why not
    let mode = r.h.tree().nodes.iter().find(|n| n.role == pn_ui::prelude::Role::Dropdown && n.value == "Region").unwrap().path.clone();
    r.run(&format!("click {mode}\nwait 0.2\nclick popup/point"));
    r.select_window();
    assert!(r.reason("track.features").contains("one by one"), "{}", r.reason("track.features"));
    let mode = r.h.tree().nodes.iter().find(|n| n.role == pn_ui::prelude::Role::Dropdown && n.value == "Point").unwrap().path.clone();
    r.run(&format!("click {mode}\nwait 0.2\nclick popup/region"));
    // a drag in the viewer moves the track of this frame, and the window itself stays
    let rate = r.p().active().unwrap().rate;
    r.sh.s.playback().seek(rate.from_frame(12), false);
    r.steps(6);
    r.select_window();
    let drag = r.h.tree().nodes.iter().find(|n| n.role == pn_ui::prelude::Role::Dropdown && n.value == "Window").map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.run(&format!("click {drag}\nwait 0.2\nclick popup/frame"));
    r.select_window();
    let key = r.clip().local_time(r.sh.s.f.t);
    let was = r.windows()[0].params.value(schemas::window(), "track_pos", key);
    let (a, b) = (to([0.78 + was[0], 0.7 + was[1]]), to([0.78 + was[0] + 0.05, 0.7 + was[1] - 0.04]));
    let n = r.steps_made();
    r.h.mouse_move(a.0, a.1);
    r.steps(2);
    r.h.mouse_down(a.0, a.1);
    for k in 1..=8 {
        r.h.mouse_move(a.0 + (b.0 - a.0) * k as f32 / 8.0, a.1 + (b.1 - a.1) * k as f32 / 8.0);
        r.steps(1);
    }
    r.h.mouse_up(b.0, b.1);
    r.steps(4);
    let now = r.windows()[0].clone();
    let v = now.params.value(schemas::window(), "track_pos", key);
    assert!((v[0] - was[0] - 0.05).abs() < 0.006 && (v[1] - was[1] + 0.04).abs() < 0.006, "{was:?} {v:?}");
    assert_eq!((r.steps_made(), now.params.value(schemas::window(), "center", key)), (n + 1, w.params.value(schemas::window(), "center", key)), "one step, of the track alone");
    let far = |i: i64| {
        let t = r.clip().local_time(r.clip().start + rate.from_frame(i));
        let (a, b) = (w.params.value(schemas::window(), "track_pos", t), now.params.value(schemas::window(), "track_pos", t));
        (a[0] - b[0]).hypot(a[1] - b[1])
    };
    assert!(far(0) < 1e-4 && far(38) < 1e-4, "the ends are as they were measured: {} {}", far(0), far(38));
}
/// color-object-mask: the rows of the finesse are there for an outline alone, a stroke with the brush is one step, and the field finds by name.
#[test]
fn a_mask_is_mended_with_the_brush_and_found_by_name() {
    let Some(mut r) = Rig::new(NEON, 10, 8) else { return };
    let clip = format!("clip:{}", r.clip);
    let o = r.call("mask", json!({"op": "object", "clip": clip, "subject": "objects"}));
    let n = r.call("grade_node", json!({"op": "add", "clip": clip}))["node"].as_u64().unwrap();
    let node = format!("node:{}/{n}", r.clip);
    assert!(!o["masks"].as_array().unwrap().is_empty());
    r.call("grade_node", json!({"op": "window_add", "node": node, "shape": "circle"}));
    let w = r.call("mask", json!({"op": "object", "clip": clip, "subject": "objects", "target": node}))["window"].as_str().unwrap().to_string();
    let wid: Id = w[7..].parse().unwrap();
    let clip_id = r.clip;
    let window = |r: &Rig| r.clip().grade.as_ref().unwrap().node(n).unwrap().windows.iter().find(|x| x.id == wid).unwrap().clone();
    let circle = r.clip().grade.as_ref().unwrap().node(n).unwrap().windows[0].id;
    r.sh.s.playback().seek(Time::ZERO, false);
    r.steps(6);
    let to = on_screen(&mut r);
    r.sh.s.set_sub(Obj::Node(clip_id, n));
    r.run("click tabs/windows");
    let row = |r: &Rig, name: &str| r.h.tree().nodes.iter().any(|x| x.label == name && x.path.contains("windows"));
    r.sh.s.set_sub(Obj::Window(clip_id, n, circle));
    r.steps(4);
    assert!(!row(&r, "Shrink / grow"), "a shape has no finesse: {}", r.h.dump());
    assert!(r.reason("window.paint").contains("outline"), "{}", r.reason("window.paint"));
    r.sh.s.set_sub(Obj::Window(clip_id, n, wid));
    r.steps(4);
    assert!(row(&r, "Shrink / grow") && row(&r, "Denoise") && row(&r, "Blur"), "{}", r.h.dump());
    assert!(r.reason("window.clearPaint").contains("Nothing was painted"));
    let steps = r.steps_made();
    for (cmd, erase, at) in [("window.paint", false, [0.3f32, 0.3f32]), ("window.erase", true, [0.6, 0.6])] {
        r.cmd(cmd);
        let (a, b) = (to(at), to([at[0] + 0.1, at[1]]));
        r.h.mouse_move(a.0, a.1);
        r.steps(2);
        r.h.mouse_down(a.0, a.1);
        for k in 1..=6 {
            // (with a pen the first time: it is wider where it is pressed harder)
            if !erase {
                r.h.event(pn_ui::core::Event::Pressure { stage: 0, pressure: 0.1 + k as f32 * 0.15 });
            }
            r.h.mouse_move(a.0 + (b.0 - a.0) * k as f32 / 6.0, a.1);
            r.steps(1);
        }
        r.h.mouse_up(b.0, b.1);
        r.h.event(pn_ui::core::Event::Pressure { stage: 0, pressure: 0.0 });
        r.steps(4);
        let p = window(&r).paint.last().cloned().unwrap_or_else(|| panic!("{cmd}: no stroke"));
        assert!(p.erase == erase && p.first == p.last && p.points.len() >= 4, "{p:?}");
        assert!(if erase { p.press.is_empty() } else { p.press.len() == p.points.len() && p.press.last() > p.press.get(2) }, "{p:?}");
        assert!((p.points[0][0] - at[0]).abs() < 0.02 && (p.points[0][1] - at[1]).abs() < 0.02 && (p.points.last().unwrap()[0] - at[0] - 0.1).abs() < 0.02, "{:?}", p.points);
        assert!(r.sh.s.pick.aim.is_some(), "the brush stays until it is put away");
        r.run("key escape");
        assert!(r.sh.s.pick.aim.is_none());
    }
    assert_eq!((r.steps_made(), window(&r).paint.len()), (steps + 2, 2), "a stroke is a step");
    // for the whole clip
    let span = r.h.tree().nodes.iter().find(|x| x.role == pn_ui::prelude::Role::Dropdown && x.value == "This frame" && x.path.contains("windows")).map(|x| x.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.run(&format!("click {span}\nwait 0.2\nclick popup/clip"));
    r.sh.s.set_sub(Obj::Window(clip_id, n, wid));
    r.steps(3);
    r.cmd("window.paint");
    click_at(&mut r, to([0.5, 0.2]));
    let p = window(&r).paint.last().cloned().unwrap();
    assert!(p.first < p.last && window(&r).paint.len() == 3, "{p:?}");
    r.run("key escape");
    r.sh.s.set_sub(Obj::Window(clip_id, n, wid));
    r.steps(3);
    r.cmd("window.clearPaint");
    assert!(window(&r).paint.is_empty());
    r.run("key cmd+z");
    assert_eq!(window(&r).paint.len(), 3);
    // by name: what nobody knows is said, and the field is empty again
    let f = r.h.tree().nodes.iter().find(|x| x.label == "Outline by name").map(|x| x.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.run(&format!("click {f}\ntype qwxyz\nkey enter"));
    r.wait();
    let said: Vec<String> = r.sh.s.notices.iter().map(|n| n.text.clone()).collect();
    assert!(said.iter().any(|s| s.contains("qwxyz")), "{said:?}");
}
