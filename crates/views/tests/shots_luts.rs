//! The clip strip of the Color page (filters, orders), missing LUT files and their way back: by the pointer, the menus
//! and the commands.
use pn_base::*;
use pn_commands::strip::{self, Filter, Order};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Persist, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Rig {
    sh: Shell,
    h: Headless,
    dir: PathBuf,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
/// Three cameras that recorded at the same time of day, cut into another order; a title without a recording between them.
fn project() -> Project {
    let mut p = Project { next_id: 1000, ..Default::default() };
    (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
    let rate = FrameRate::new(25, 1);
    let mut media = |cam: &str, space: &str, tc: i64, flags: Vec<LabelColor>| {
        let mut info = MediaInfo { duration: Time::SECOND * 60, color_space: space.into(), start_tc: Some(tc * 25), tc_rate: Some(rate), ..Default::default() };
        info.video = vec![VideoStream { width: 1920, height: 1080, rate, frames: 1500, duration: Time::SECOND * 60, ..Default::default() }];
        info.meta.insert("camera.model".into(), cam.into());
        p.add_media(MediaItem { name: format!("{cam} {tc}"), path: format!("/nowhere/{tc}.mov"), info, flags, offline: true, ..Default::default() })
    };
    let (zf, sony, pocket) = (media("NIKON Z f", "nlog", 3600, vec![]), media("ILCE-7RM5", "slog3-sgamut3cine", 3500, vec![LabelColor::Pink]), media("Osmo Pocket 4", "dlogm", 3700, vec![]));
    let grade = |id: Id| {
        let mut n = Node { id, ..Default::default() };
        n.params.set_f(schemas::node(), "exposure", 0.4).unwrap();
        Some(Arc::new(Grade { nodes: vec![n], output: id, ..Default::default() }))
    };
    let clip = |i: usize, id: Id, media: Id| Clip { id, name: format!("Shot {}", i + 1), kind: ClipKind::Media, media, start: Time::SECOND * 2 * i as i64, dur: Time::SECOND * 2, src_in: Time::SECOND * 4, ..Default::default() };
    let mut v: Vec<Clip> = vec![clip(0, 51, pocket), clip(1, 52, zf), clip(2, 53, sony), clip(3, 54, zf)];
    v[1].grade = grade(901);
    v[3].flags = vec![LabelColor::Teal];
    let mut t = clip(4, 55, 0);
    (t.kind, t.generator, t.media) = (ClipKind::Generator, "solid".into(), 0);
    v.push(t);
    let track = Track { id: 5, clips: v.into_iter().map(Arc::new).collect(), ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence { name: "EP01".into(), width: 1920, height: 1080, rate, video: vec![Arc::new(track)], ..Default::default() });
    p
}
impl Rig {
    fn new(name: &str, kept: Persist, p: Project) -> Rig {
        set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let dir = std::env::temp_dir().join(format!("pounce-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.app.engine.sound.set_silent();
        sh.s.page = Page::Color;
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.ui.persist = kept;
        let mut r = Rig { sh, h, dir, _home };
        r.step(8);
        r
    }
    fn step(&mut self, n: usize) {
        for _ in 0..n {
            let sh = &mut self.sh;
            self.h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let sh = &mut self.sh;
        if let Err(e) = self.h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", self.h.dump());
        }
        self.step(4);
    }
    #[track_caller]
    fn until(&mut self, what: &str, mut f: impl FnMut(&mut Rig) -> bool) {
        let t = Instant::now();
        loop {
            self.step(1);
            if f(self) {
                return;
            }
            assert!(t.elapsed() < Duration::from_secs(60), "never happened: {what}\n{}", self.h.dump());
            std::thread::sleep(Duration::from_millis(4));
        }
    }
    fn p(&self) -> ProjectRef {
        self.sh.s.app.engine.doc.snapshot()
    }
    fn clip(&self, id: Id) -> ClipRef {
        self.p().active().unwrap().clip(id).unwrap().clone()
    }
    fn call(&mut self, tool: &str, a: Value) -> Value {
        let o = self.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        self.step(3);
        o
    }
    /// The clips of the strip as they stand there.
    fn cells(&self) -> Vec<Id> {
        let mut v: Vec<(f32, Id)> = self.h.tree().nodes.iter().filter(|n| n.path.contains("shots/cells/")).filter_map(|n| Some((n.rect.y, n.addr.strip_prefix("clip:")?.parse().ok()?))).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v.into_iter().map(|x| x.1).collect()
    }
    /// Goes through a menu that is open, by the names of its lines.
    fn choose(&mut self, names: &[&str]) {
        for (i, n) in names.iter().enumerate() {
            let last = i + 1 == names.len();
            let at = self.h.tree().nodes.iter().rev().find(|x| x.label == *n && x.path.contains("popup")).map(|x| x.path.clone());
            let at = at.unwrap_or_else(|| panic!("no '{n}' in the menu\n{}", self.h.dump()));
            self.run(&if last { format!("click {at}") } else { format!("hover {at}\nwait 0.5") });
        }
    }
    fn filter(&mut self, names: &[&str]) -> Vec<Id> {
        self.run("click shots/tools/shots.filter\nwait 0.3");
        self.choose(names);
        self.cells()
    }
}
#[test]
fn the_strip_is_filtered_and_ordered_by_its_menu() {
    let mut r = Rig::new("strip", Persist::default(), project());
    let all = [51, 52, 53, 54, 55];
    assert_eq!(r.cells(), all);
    let q = r.p().active().unwrap().clone();
    let of = |f: &Filter, o: Order| -> Vec<Id> { strip::shots(&project(), &q, f, o).0.iter().map(|x| x.clip.id).collect() };
    // every line of the menu shows what the model keeps
    for (names, f, want) in [
        (vec!["Ungraded"], Filter::Ungraded, vec![51, 53, 54, 55]),
        (vec!["Graded"], Filter::Graded, vec![52]),
        (vec!["By flag", "Any flag"], Filter::Flag(None), vec![53, 54]),
        (vec!["By flag", "Teal"], Filter::Flag(Some(LabelColor::Teal)), vec![54]),
        (vec!["By flag", "Pink"], Filter::Flag(Some(LabelColor::Pink)), vec![53]),
        (vec!["By camera", "NIKON Z f"], Filter::Camera("NIKON Z f".into()), vec![52, 54]),
        (vec!["By camera", "ILCE-7RM5"], Filter::Camera("ILCE-7RM5".into()), vec![53]),
        (vec!["By colour space", "Nikon N-Log / N-Gamut"], Filter::Space("nlog".into()), vec![52, 54]),
        (vec!["All"], Filter::All, all.to_vec()),
    ] {
        let got = r.filter(&names);
        assert_eq!((got.as_slice(), of(&f, Order::Record)), (want.as_slice(), want.clone()), "{names:?}");
    }
    // a flag that comes is seen at once; one of the media counts
    r.filter(&["By flag", "Any flag"]);
    let sony = r.clip(51).media;
    r.call("media_set", json!({"op": "set", "ids": [format!("media:{sony}")], "values": {"color_space": "slog3-sgamut3cine"}}));
    r.filter(&["All"]);
    assert_eq!(r.filter(&["By colour space", "Sony S-Log3 / S-Gamut3.Cine"]), [51, 53], "what is taken for another space belongs to that");
    r.filter(&["All"]);
    // source order: by the time of day of the recordings, what is none last; the numbers stay those of the programme
    assert_eq!(r.filter(&["Source order (C)"]), [53, 52, 54, 51, 55]);
    assert_eq!(of(&Filter::All, Order::Source), [53, 52, 54, 51, 55]);
    // both together, and the arrows go as it stands there
    r.run("click shots/cells/rows/0/shot.0");
    assert_eq!(r.sh.s.target_clip().unwrap().id, 53);
    r.run("key down");
    assert_eq!(r.sh.s.target_clip().unwrap().id, 52);
    assert_eq!(r.filter(&["By camera", "NIKON Z f"]), [52, 54]);
    // the order is there after a restart, the filter is not
    let kept = Persist::load(&r.h.ui.persist.save());
    let mut r = Rig::new("strip2", kept, project());
    assert_eq!(r.cells(), [53, 52, 54, 51, 55]);
    assert_eq!(r.filter(&["Timeline order (A)"]), all);
}
/// What was done to a shot stands in its thumbnail, and follows what is done.
#[test]
fn thumbnails_say_what_was_done_to_a_shot() {
    let mut r = Rig::new("state", Persist::default(), project());
    let states = |r: &Rig| -> Vec<(u32, String)> {
        let mut v: Vec<(u32, String)> = r.h.tree().nodes.iter().filter(|n| n.path.contains("shots/cells/")).filter_map(|n| Some((n.path.rsplit_once("state.")?.1.parse().ok()?, n.value.clone()))).collect();
        v.sort();
        v
    };
    assert_eq!(states(&r), [(2, "Graded".to_string())], "{}", r.h.dump());
    // a node at its defaults is no grade
    r.call("param_set", json!({"target": "node:51/1", "values": {"gain": [1.0, 1.0, 1.0, 1.0]}}));
    assert_eq!(states(&r).len(), 1);
    r.call("param_set", json!({"target": "node:51/1", "values": {"gain": [1.2, 1.0, 1.0, 1.0]}}));
    r.call("grade_node", json!({"op": "window_add", "clip": "clip:51", "shape": "circle"}));
    assert_eq!(states(&r), [(1, "Graded, With windows".to_string()), (2, "Graded".to_string())]);
    let n = r.clip(51).grade.as_ref().unwrap().nodes[0].id;
    r.call("keyframe", json!({"op": "add", "target": format!("node:51/{n}"), "param": "gain", "at": "1s"}));
    assert_eq!(states(&r)[0].1, "Graded, With windows, Animated");
    let file = r.dir.join("mine.cube");
    lut(&file, 0.5);
    r.call("param_set", json!({"target": format!("node:51/{n}"), "values": {"lut": file}}));
    assert_eq!(states(&r)[0].1, "Graded, With windows, With a LUT, Animated");
    r.call("grade", json!({"op": "reset", "clips": ["clip:51"]}));
    assert_eq!(states(&r), [(2, "Graded".to_string())]);
}
/// The mini timeline of the Color page is the whole timeline: a press on it goes to that share of it, whichever shot is there.
#[test]
fn the_mini_timeline_is_the_whole_timeline() {
    let mut r = Rig::new("mini", Persist::default(), project());
    let at = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.role == pn_ui::prelude::Role::Ruler && n.path.ends_with("overview")).map(|n| n.rect).unwrap_or_else(|| panic!("{}", r.h.dump()));
    let b = at(&r);
    let whole = r.p().active().unwrap().duration().secs();
    // the middle of every shot, by its share of the whole
    for (i, id) in [51u64, 52, 53, 54, 55].iter().enumerate() {
        let c = r.clip(*id);
        let mid = (c.start.secs() + c.dur.secs() * 0.5) / whole;
        r.run(&format!("down {} {}\nup {} {}", b.x + b.w * mid as f32, b.y + b.h * 0.5, b.x + b.w * mid as f32, b.y + b.h * 0.5));
        let t = r.sh.s.f.t;
        assert!(c.start <= t && t < c.end(), "shot {i}: {} is not in {}..{}", t.secs(), c.start.secs(), c.end().secs());
    }
}
fn lut(path: &std::path::Path, k: f32) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let at = |i: usize| i as f32 / 4.0;
    let table = (0..125).map(|i| [at(i / 25) * k, at(i / 5 % 5) * k, at(i % 5) * k]).collect();
    std::fs::write(path, pn_color::Lut { title: "t".into(), n: 5, table, ..Default::default() }.to_cube()).unwrap();
}
#[test]
fn a_missing_lut_is_named_and_pointed_to_its_file() {
    let mut r = Rig::new("relink", Persist::default(), project());
    let (a, b) = (r.dir.join("shoot/look.cube"), r.dir.join("new/Look.cube"));
    lut(&a, 0.8);
    let path = a.to_string_lossy().into_owned();
    r.call("lut", json!({"op": "apply", "clips": ["clip:51", "clip:52"], "lut": path}));
    r.until("nothing is missing", |r| r.h.ui.cmds.reason("lut.relink").is_some());
    lut(&b, 0.8);
    std::fs::remove_file(&a).unwrap();
    r.call("param_set", json!({"target": "clip:53", "values": {"name": "changed"}}));
    r.until("it is missed", |r| {
        std::thread::sleep(Duration::from_millis(10));
        r.h.ui.cmds.reason("lut.relink").is_none()
    });
    // another one that nobody has asked about stays missing
    let other = r.dir.join("other.cube");
    lut(&other, 0.3);
    r.call("lut", json!({"op": "apply", "clips": ["clip:54"], "lut": other}));
    std::fs::remove_file(&other).unwrap();
    r.until("both are missed", |r| {
        std::thread::sleep(Duration::from_millis(10));
        pn_views::lut_files::list(&r.sh.s).len() == 2
    });
    // by the command: the file of the LUT of the target
    r.sh.s.click(Obj::Clip(51), None);
    r.step(3);
    let pos = r.sh.s.app.engine.doc.position().0;
    r.h.platform().open_answers.push_back(vec![b.clone()]);
    r.run("command lut.relink");
    assert!(r.h.platform().log.iter().any(|l| l.contains("open_panel") && l.contains("cube")), "{:?}", r.h.platform().log);
    let to = b.to_string_lossy().into_owned();
    assert!([51, 52].iter().all(|c| r.clip(*c).grade.as_ref().unwrap().nodes.iter().any(|n| n.lut == to)), "in every place");
    assert!(r.clip(54).grade.as_ref().unwrap().nodes.iter().any(|n| n.lut == other.to_string_lossy()), "and no other");
    assert_eq!(r.sh.s.app.engine.doc.position().0, pos + 1);
    r.call("param_set", json!({"target": "clip:54", "values": {"name": "done"}}));
    r.call("grade", json!({"op": "reset", "clips": ["clip:54"]}));
    assert!(r.sh.s.notices.last().unwrap().text.contains("look.cube → Look.cube"), "{:?}", r.sh.s.notices.last().map(|n| n.text.clone()));
    r.until("nothing is missing any more", |r| {
        std::thread::sleep(Duration::from_millis(10));
        r.h.ui.cmds.reason("lut.relink").is_some()
    });
    // a file that is none: said, and nothing changes
    std::fs::remove_file(&b).unwrap();
    r.call("param_set", json!({"target": "clip:53", "values": {"name": "changed again"}}));
    r.until("missing again", |r| {
        std::thread::sleep(Duration::from_millis(10));
        r.h.ui.cmds.reason("lut.relink").is_none()
    });
    let no = r.dir.join("no.cube");
    std::fs::write(&no, "no LUT").unwrap();
    let (before, n) = (r.p(), r.sh.s.notices.len());
    r.h.platform().open_answers.push_back(vec![no]);
    r.run("command lut.relink");
    assert!(Arc::ptr_eq(&before, &r.p()) && r.sh.s.notices.len() > n);
    // the browser names it first, with a button
    r.run("command panel.browser\nwait 0.2");
    r.h.ui.post(pn_views::browser::ShowTab("looks"));
    r.step(6);
    let d = r.h.dump();
    assert!(d.contains("Missing LUTs") && d.contains("Look.cube · used 2"), "{d}");
    let again = r.dir.join("third/look.cube");
    lut(&again, 0.8);
    r.h.platform().open_answers.push_back(vec![again.clone()]);
    let button = r.h.tree().nodes.iter().find(|x| x.path.contains("gone:") && x.label == "Choose file").map(|x| x.path.clone()).unwrap_or_else(|| panic!("{d}"));
    r.run(&format!("click {button}"));
    let to = again.to_string_lossy().into_owned();
    assert!([51, 52].iter().all(|c| r.clip(*c).grade.as_ref().unwrap().nodes.iter().any(|n| n.lut == to)));
    r.until("it is gone from the list", |r| !r.h.dump().contains("Missing LUTs"));
}
/// What the look list shows before is what one gets: the hover preview in the viewer and the applied look are the same program.
#[test]
fn a_look_under_the_pointer_is_the_applied_look() {
    let mut p = project();
    let dir = std::env::temp_dir().join(format!("pounce-hover-still-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let still = dir.join("still.png");
    let px = (0..192 * 108).map(|i| [(i % 192) as f32 / 192.0, (i / 192) as f32 / 108.0, 0.3, 1.0]).collect();
    std::fs::write(&still, pn_media::encode_image(&pn_media::Image { w: 192, h: 108, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
    let info = pn_media::probe(&still).unwrap();
    let m = p.add_media(MediaItem { name: "still".into(), path: still.to_string_lossy().into(), info, ..Default::default() });
    let id = p.active_sequence;
    p.seq_mut(id).unwrap().clip_mut(51).unwrap().media = m;
    let mut r = Rig::new("hover", Persist::default(), p);
    r.sh.s.click(Obj::Clip(51), None);
    r.step(3);
    let look = format!("builtin:{}", pn_color::looks::LOOKS[0].id);
    let (tool, a) = pn_views::browser::apply::lut(&r.sh.s, &look, &[51]);
    let plain = r.p();
    let key = "test";
    let sh = &mut r.sh;
    r.h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
        sh.s.hover_preview(ui, "Look", key, tool, a.clone());
        sh.ui(ui)
    });
    let shown = r.sh.s.app.engine.playback.program().expect("a preview");
    r.call(tool, a.clone());
    let applied = r.p();
    let grade = |p: &Project| p.active().unwrap().clip(51).unwrap().grade.clone();
    assert!(grade(&shown.project) == grade(&applied) && grade(&applied) != grade(&plain));
    let frames = r.sh.s.app.engine.frames.clone();
    let frame = |p: &ProjectRef| {
        let q = p.active().unwrap().clone();
        let plan = pn_render::Plan::build(p, &q, Time::SECOND, &pn_render::RenderOpts::new(192, 108));
        let set = frames.collect(&plan);
        pn_render::render_image(&pn_gpu::gpu().background, &plan, &frames.lookup(&set)).unwrap().0.px
    };
    assert!(frame(&shown.project) == frame(&applied), "pixel by pixel");
    assert!(frame(&applied) != frame(&plain), "the look does something");
    let _ = std::fs::remove_dir_all(dir);
}
/// color-lut-export: a LUT of the clip for a display, and one for a monitor that is fed log (graded log of its camera); a clip that is no log has none.
#[test]
fn a_lut_is_saved_for_a_display_or_for_log() {
    let mut p = project();
    (p.color.working, p.color.drt) = ("davinci-intermediate".into(), "pounce".into());
    let mut r = Rig::new("save-lut", Persist::default(), p);
    let choose = |r: &mut Rig, id: Id| {
        r.sh.s.sel = pn_ui::prelude::Selection::of([Obj::Clip(id)]);
        r.run("wait 0.1");
    };
    choose(&mut r, 53);
    let mut made = vec![];
    for (id, file) in [("grade.saveLut", "display.cube"), ("grade.saveLutLog", "log.cube")] {
        assert_eq!(r.h.ui.cmds.reason(id), None, "{id}");
        let to = r.dir.join(file);
        r.h.platform().save_answers.push_back(Some(to.clone()));
        r.run(&format!("command {id}"));
        r.until(file, |_| pn_color::Lut::load(&to).is_ok());
        made.push(pn_color::Lut::load(&to).unwrap());
    }
    // a clip without a grade: log is log, a display is none of it
    let mid = [0.45f32, 0.42, 0.4];
    let (d, l) = (made[0].sample(mid), made[1].sample(mid));
    assert!((0..3).all(|c| (l[c] - mid[c]).abs() < 2e-3), "{l:?}");
    assert!((0..3).any(|c| (d[c] - mid[c]).abs() > 0.02), "{d:?}");
    choose(&mut r, 55);
    assert_eq!(r.h.ui.cmds.reason("grade.saveLutLog"), Some(pn_ui::i18n::tr("grade.no_log").text));
}
/// cm-lut-formats: a LUT that is chosen is written as a CLF or a .cube, where the panel says; what could not be a table is said.
#[test]
fn a_lut_is_converted() {
    let mut r = Rig::new("convert", Persist::default(), project());
    assert_eq!(r.h.ui.cmds.reason("lut.convert"), Some("Choose a LUT"));
    let path = r.dir.join("look.cube");
    std::fs::write(&path, pn_color::Lut::from_fn(5, "look", |v| [v[1], v[2], v[0]]).to_cube()).unwrap();
    r.sh.s.sel = pn_ui::prelude::Selection::of([Obj::Lut(path.to_string_lossy().into())]);
    r.run("wait 0.1");
    assert_eq!(r.h.ui.cmds.reason("lut.convert"), None);
    // put away: nothing is written
    r.h.platform().save_answers.push_back(None);
    r.run("command lut.convert");
    assert!(r.h.platform().log.iter().any(|l| l == "save_panel look.clf"), "{:?}", r.h.platform().log);
    let to = r.dir.join("made.clf");
    r.h.platform().save_answers.push_back(Some(to.clone()));
    r.run("command lut.convert\nwait 0.2");
    let l = pn_color::Lut::load(&to).unwrap();
    assert!(l.n == 5 && l.sample([0.2, 0.4, 0.8]).iter().zip([0.4, 0.8, 0.2]).all(|(a, b)| (a - b).abs() < 1e-5));
    let said = |r: &Rig| r.sh.s.notices.iter().map(|n| n.text.clone()).collect::<Vec<_>>();
    assert!(said(&r).iter().any(|t| t == "Written: made.clf"), "{:?}", said(&r));
    // a list of processes becomes a table
    let d = "inBitDepth=\"32f\" outBitDepth=\"32f\"";
    let clf = r.dir.join("list.clf");
    std::fs::write(&clf, format!("<ProcessList id=\"x\" compCLFversion=\"3.0\"><Matrix {d}><Array dim=\"3 3\">0.8 0.2 0 0 1 0 0 0.5 0.5</Array></Matrix></ProcessList>")).unwrap();
    r.sh.s.sel = pn_ui::prelude::Selection::of([Obj::Lut(clf.to_string_lossy().into())]);
    let to = r.dir.join("list.cube");
    std::fs::write(&to, "what is replaced: the panel has asked").unwrap();
    r.h.platform().save_answers.push_back(Some(to.clone()));
    r.run("wait 0.1\ncommand lut.convert\nwait 0.2");
    assert_eq!(pn_color::Lut::load(&to).unwrap().n, 65);
    assert!(said(&r).iter().any(|t| t.contains("Its processes were made a table")), "{:?}", said(&r));
}

/// color-versions by hand: the version in use is shared, the others of the recording come to use it, cards say which are shared, one becomes the clip's own
/// again, new clips begin with the default; next and previous go around both. And pictures are saved: a frame, the contact sheet of the lightbox.
#[test]
fn versions_are_shared_and_sheets_are_saved() {
    let dir = std::env::temp_dir().join(format!("pounce-share-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let still = dir.join("still.png");
    let px: Vec<[f32; 4]> = vec![[0.6, 0.4, 0.3, 1.0]; 320 * 180];
    pn_media::save_image(&still, &pn_media::Image { w: 320, h: 180, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap();
    let mut p = project();
    let info = pn_media::probe(&still).unwrap();
    let m = p.add_media(MediaItem { name: "still".into(), path: still.to_string_lossy().into(), info, ..Default::default() });
    let id = p.active_sequence;
    for c in [51, 52] {
        let c = p.seq_mut(id).unwrap().clip_mut(c).unwrap();
        (c.media, c.kind) = (m, ClipKind::Media);
    }
    let mut r = Rig::new("share", Persist::default(), p);
    r.sh.s.click(Obj::Clip(51), None);
    r.step(3);
    let why = |r: &Rig, id: &str| r.h.ui.cmds.reason(id).map(str::to_string);
    assert_eq!((why(&r, "version.share"), why(&r, "version.unshare").as_deref(), why(&r, "version.default")), (None, Some("No shared version is in use"), None));
    r.call("param_set", json!({"target": "node:51/1", "values": {"exposure": 0.5}}));
    let clip = |r: &Rig, c: u64| r.p().active().unwrap().clip(c).unwrap().clone();
    let nodes = |r: &Rig, c: u64| clip(r, c).grade.as_ref().map(|g| serde_json::to_value(&g.nodes[0].params).unwrap());
    // both at once: one is shared, the other uses it; one step
    r.sh.s.sel = pn_ui::prelude::Selection::of([Obj::Clip(51), Obj::Clip(52)]);
    r.step(2);
    let steps = r.sh.s.app.engine.doc.position().0;
    r.run("command version.share");
    let name = clip(&r, 51).shared.clone();
    assert!(!name.is_empty() && clip(&r, 52).shared == name && r.sh.s.app.engine.doc.position().0 == steps + 1, "{:?}", r.sh.s.notices.iter().map(|n| n.text.clone()).collect::<Vec<_>>());
    assert_eq!(why(&r, "version.share").as_deref(), Some("The version in use is shared already"));
    r.call("param_set", json!({"target": "node:52/1", "values": {"exposure": 1.0}}));
    assert_eq!(nodes(&r, 51), nodes(&r, 52), "a change in one is a change in all");
    // its card stands behind those of its own and says so
    r.sh.s.sel = pn_ui::prelude::Selection::of([Obj::Clip(51)]);
    r.sh.s.page = Page::Color;
    r.step(3);
    r.run("key v");
    assert!(clip(&r, 51).shared.is_empty() && clip(&r, 52).shared == name, "a version of its own again");
    r.run("command still.show");
    r.run("click secondary/looks/gallery.view/versions\nwait 0.5");
    let cards = |r: &Rig| r.h.tree().nodes.iter().filter(|n| n.path.contains("/cards") && n.role == pn_ui::prelude::Role::GridItem).map(|n| (n.path.clone(), n.label.clone())).collect::<Vec<_>>();
    let v = cards(&r);
    let own = clip(&r, 51).versions.len();
    assert!(v.len() == own + 1 && v[own].1.contains(&name), "{v:?}\n{}", r.h.dump());
    r.run(&format!("dblclick {}", v[own].0));
    assert_eq!(clip(&r, 51).shared, name, "by its card");
    // next goes around them all, the shared one among them
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..=own {
        let c = clip(&r, 51);
        seen.insert((c.shared.clone(), c.grade.as_ref().unwrap().name.clone()));
        r.run("key shift+v");
    }
    assert!(seen.len() == own + 1 && clip(&r, 51).shared == name, "{seen:?}");
    // the clip's menu names it too
    r.sh.s.set_sub(Obj::Version(51, own as u32));
    r.step(2);
    let before = nodes(&r, 51);
    r.run("command object.remove");
    assert!(r.p().media[&m].grades.is_empty() && clip(&r, 51).shared.is_empty() && nodes(&r, 51) == before && nodes(&r, 52) == before, "what used it keeps the look");
    r.run("key cmd+z");
    assert_eq!(clip(&r, 51).shared, name);
    // new clips of the recording begin with it
    r.sh.s.sel = pn_ui::prelude::Selection::of([Obj::Clip(51)]);
    r.step(2);
    r.run("command version.default");
    assert_eq!(r.p().media[&m].default_grade, name);
    let o = r.call("place", json!({"source": {"media": format!("media:{m}"), "video": true, "audio": false}, "mode": "append"}));
    let new: u64 = o["video"][0].as_str().unwrap().trim_start_matches("clip:").parse().unwrap();
    assert!(clip(&r, new).shared == name && nodes(&r, new) == before);
    // the clip's own: the look stays, the others go their way
    r.run("command version.unshare");
    assert!(clip(&r, 51).shared.is_empty() && nodes(&r, 51) == before && clip(&r, 52).shared == name);
    r.run("command version.default");
    assert_eq!(r.p().media[&m].default_grade, "", "none in use: none");
    // pictures of it, where the panel says
    r.h.platform().save_answers.push_back(None);
    r.run("command frame.saveSheet");
    assert!(r.h.platform().log.iter().any(|l| l.starts_with("save_panel ") && l.ends_with(".png")), "{:?}", r.h.platform().log);
    for (c, file) in [("frame.saveSheet", "sheet.png"), ("frame.saveSheet", "sheet.pdf"), ("frame.save", "frame.png")] {
        let to = dir.join(file);
        r.h.platform().save_answers.push_back(Some(to.clone()));
        r.run(&format!("command {c}\nwait 1.5"));
        let t = std::time::Instant::now();
        while !to.exists() && t.elapsed().as_secs() < 20 {
            r.step(2);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(to.exists(), "{file}: {:?}", r.sh.s.notices.iter().map(|n| n.text.clone()).collect::<Vec<_>>());
    }
    let q = r.p().active().unwrap().clone();
    let (f, s) = (pn_media::load_image(&dir.join("frame.png")).unwrap(), pn_media::load_image(&dir.join("sheet.png")).unwrap());
    assert_eq!((f.w, f.h), (q.width, q.height), "a frame has the size of the timeline");
    assert!(s.w > 1000, "{}x{}", s.w, s.h);
    let _ = std::fs::remove_dir_all(dir);
}

/// cm-custom-spaces by hand: a file of a space is taken into the library and stands wherever spaces are chosen; one that is none says so.
#[test]
fn a_colour_space_is_imported() {
    let mut r = Rig::new("space", Persist::default(), project());
    let f = r.dir.join("mine.pouncespace");
    std::fs::write(&f, r#"{"id": "hand-space", "name": "Hand Made", "primaries": "rec709", "curve": {"gamma": 2.2}, "kind": "display"}"#).unwrap();
    r.h.platform().open_answers.push_back(vec![f]);
    r.run("command space.import\nwait 0.2");
    let said = |r: &Rig| r.sh.s.notices.iter().map(|n| n.text.clone()).collect::<Vec<_>>();
    assert!(said(&r).iter().any(|t| t == "Colour space in the library: Hand Made"), "{:?}", said(&r));
    assert!(pn_engine::spaces::library().spaces.iter().any(|o| o.id == "hand-space") && pn_engine::spaces::file_of("hand-space").exists());
    let bad = r.dir.join("bad.json");
    std::fs::write(&bad, r#"{"id": "srgb", "primaries": "rec709", "curve": {"gamma": 2.2}}"#).unwrap();
    r.h.platform().open_answers.push_back(vec![bad]);
    r.run("command space.import\nwait 0.2");
    assert!(said(&r).iter().any(|t| t.starts_with("bad.json is no colour space")), "{:?}", said(&r));
    // the project that uses it carries it; which of two definitions counts is chosen by hand
    let why = |r: &Rig, id: &str| r.h.ui.cmds.reason(id).map(str::to_string);
    r.step(2);
    assert_eq!((why(&r, "space.adopt").is_some(), why(&r, "space.keep").as_deref()), (true, Some("The library has every colour space of the project")));
    r.call("color_manage", json!({"op": "set", "values": {"output": "hand-space"}}));
    let mine = r.p().color.output.clone();
    r.call("color_manage", json!({"op": "unregister", "space": "hand-space"}));
    r.step(2);
    assert_eq!((why(&r, "space.adopt").is_some(), why(&r, "space.keep")), (true, None), "the library has none: it can be kept");
    r.call("color_manage", json!({"op": "register", "def": {"id": "hand-space", "primaries": "rec709", "curve": {"gamma": 2.6}, "kind": "display"}}));
    r.step(2);
    assert_eq!((why(&r, "space.adopt"), why(&r, "space.keep")), (None, None), "another one: either can be chosen");
    let steps = r.sh.s.app.engine.doc.position().0;
    r.run("command space.adopt");
    assert!(r.p().color.output != mine && r.p().spaces[0].def["curve"]["gamma"] == 2.6 && r.sh.s.app.engine.doc.position().0 == steps + 1);
    r.run("key cmd+z");
    assert_eq!(r.p().color.output, mine);
    r.run("command space.keep");
    assert!(said(&r).iter().any(|t| t == "Colour space in the library: hand-space"), "{:?}", said(&r));
    assert!(std::fs::read_to_string(pn_engine::spaces::file_of("hand-space")).unwrap().contains("2.2"));
    r.step(2);
    assert!(why(&r, "space.keep").is_some() && why(&r, "space.adopt").is_some());
    pn_ui::i18n::set_thread_lang(Some(pn_ui::prelude::Lang::En));
}
/// A look that is dropped on, or chosen for, what shows no recording (here a generator) is seen: it goes into a node. Beside a recording, both get it in one step.
#[test]
fn a_look_on_what_is_no_recording_goes_into_a_node() {
    let mut p = project();
    let dir = std::env::temp_dir().join(format!("pounce-look-node-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let still = dir.join("still.png");
    let px = (0..192 * 108).map(|i| [(i % 192) as f32 / 192.0, (i / 192) as f32 / 108.0, 0.3, 1.0]).collect();
    std::fs::write(&still, pn_media::encode_image(&pn_media::Image { w: 192, h: 108, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
    let info = pn_media::probe(&still).unwrap();
    let m = p.add_media(MediaItem { name: "still".into(), path: still.to_string_lossy().into(), info, ..Default::default() });
    let id = p.active_sequence;
    p.seq_mut(id).unwrap().clip_mut(51).unwrap().media = m;
    p.seq_mut(id).unwrap().clip_mut(55).unwrap().gen_params.set(schemas::generator("solid").unwrap(), "color", [0.2, 0.5, 0.8, 1.0], None).unwrap();
    let mut r = Rig::new("look-node", Persist::default(), p);
    let look = pn_color::looks::LOOKS.iter().find(|l| pn_color::looks::input(l.id).is_none_or(|i| i == "rec709")).map(|l| format!("builtin:{}", l.id)).unwrap();
    let frames = r.sh.s.app.engine.frames.clone();
    let frame = |p: &ProjectRef, secs: i64| {
        let q = p.active().unwrap().clone();
        let plan = pn_render::Plan::build(p, &q, Time::SECOND * secs, &pn_render::RenderOpts::new(192, 108));
        let set = frames.collect(&plan);
        pn_render::render_image(&pn_gpu::gpu().background, &plan, &frames.lookup(&set)).unwrap().0.px
    };
    let (shot, made) = (frame(&r.p(), 1), frame(&r.p(), 9));
    // the generator alone
    r.sh.s.click(Obj::Clip(55), None);
    r.step(3);
    let put = |r: &mut Rig| {
        let sh = &mut r.sh;
        let o = Obj::Lut(look.clone().into());
        r.h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
            pn_views::verbs::grade::apply_look(&mut sh.s, ui, &o);
            sh.ui(ui)
        });
        r.step(3);
    };
    put(&mut r);
    assert!(frame(&r.p(), 9) != made, "the look is seen on a generator: {:?}", r.clip(55).grade);
    let g = r.clip(55).grade.clone().unwrap();
    assert!(g.pipeline.look.is_empty() && g.nodes.iter().any(|n| n.lut == look), "in a node: {g:?}");
    assert!(frame(&r.p(), 1) == shot);
    assert!(r.sh.s.app.engine.doc.undo());
    // beside a recording: both, in one step
    r.sh.s.click(Obj::Clip(51), None);
    r.sh.s.sel.set([Obj::Clip(51), Obj::Clip(55)]);
    r.step(3);
    let before = r.sh.s.app.engine.doc.position().0;
    put(&mut r);
    assert!(frame(&r.p(), 9) != made && frame(&r.p(), 1) != shot, "seen on both");
    assert_eq!(r.clip(51).grade.as_ref().unwrap().pipeline.look, look, "the look of the recording");
    assert_eq!(r.sh.s.app.engine.doc.position().0, before + 1, "one step");
    let _ = std::fs::remove_dir_all(dir);
}
