//! Kept pictures and background work in the window: the line on the ruler, the cache list, the list of jobs.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::background::Why;
use pn_engine::cache::{Format, Mode, Scale, Settings};
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Node, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

struct Rig {
    sh: Shell,
    h: Headless,
    dir: std::path::PathBuf,
}
impl Drop for Rig {
    fn drop(&mut self) {
        self.sh.s.app.engine.shutdown(false);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn call(app: &App, tool: &str, a: Value) -> Value {
    app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json
}
impl Rig {
    fn new(name: &str, lang: Lang) -> Rig {
        set_thread_lang(Some(lang));
        let dir = std::env::temp_dir().join(format!("pn-views-kept-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let app = App::new(Engine::new());
        app.engine.background.pretend(Some((0, false, false)));
        app.engine.cache.pretend(|s| {
            *s = Settings { mode: Mode::Manual, scale: Scale::Full, folder: dir.to_string_lossy().into_owned(), ..Default::default() }
        });
        app.engine.cache.run();
        call(&app, "timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [640, 360]}));
        for _ in 0..3 {
            call(&app, "place", json!({"source": {"kind": "generator", "generator": "noise", "duration": "2"}, "mode": "append"}));
        }
        let sh = Shell::new(app);
        let mut h = Headless::new(1728.0, 1117.0, 2.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, dir };
        r.sh.s.page = Page::Edit;
        r.settle();
        r
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..8 {
            self.step();
            std::thread::sleep(Duration::from_millis(4));
        }
    }
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let t = Instant::now();
        while !f(self) {
            assert!(t.elapsed() < Duration::from_secs(60), "never happened: {what}");
            self.step();
            std::thread::sleep(Duration::from_millis(8));
        }
    }
    fn node(&self, end: &str) -> Option<&Node> {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with(end))
    }
    fn click(&mut self, end: &str) {
        let p = self.node(end).unwrap_or_else(|| panic!("no {end}")).path.clone();
        let Rig { sh, h, .. } = self;
        h.run(&format!("click {p}"), &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        self.settle();
    }
    fn shot(&mut self, name: &str) {
        let d = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/scratch/kept"));
        std::fs::create_dir_all(d).unwrap();
        std::fs::write(d.join(format!("{name}.png")), self.h.png().unwrap()).unwrap();
    }
}
#[test]
fn the_ruler_shows_what_is_kept() {
    for (lang, name) in [(Lang::En, "en"), (Lang::Zh, "zh")] {
        let mut r = Rig::new(name, lang);
        assert!(r.node("ruler/kept").is_none());
        // by hand, through the command that agents use
        r.sh.s.app.engine.cache.pretend(|_| {});
        let app = r.sh.s.app.clone();
        call(&app, "timeline", json!({"op": "set_range", "in": "25f", "out": "75f"}));
        r.settle();
        r.h.ui.run("cache.mark");
        r.until("rendered", |r| r.sh.s.app.engine.cache.status().is_some_and(|s| s.kept == 50));
        r.settle();
        let n = r.node("ruler/kept").expect("the line on the ruler");
        assert!(n.value.contains("50"), "{}", n.value);
        r.shot(&format!("ruler-{name}"));
        // an edit: what it changed is wanted again, the line says so
        let c = r.sh.s.seq().unwrap().video[0].clips[1].id;
        call(&app, "param_set", json!({"target": format!("clip:{c}"), "values": {"rotation": 5}}));
        r.until("rendered again", |r| r.sh.s.app.engine.cache.status().is_some_and(|s| s.kept == 50));
        // the list: mode, sizes, commands
        r.click("/cache");
        r.settle();
        r.shot(&format!("list-{name}"));
        assert!(r.node("smart").is_some() && r.node("manual").is_some() && r.node("off").is_some());
        r.click("/off");
        assert_eq!(r.sh.s.app.engine.cache.settings().mode, Mode::Off);
        r.sh.s
            .app
            .engine
            .cache
            .set(|s| {
                s.mode = Mode::Smart;
                Ok(())
            })
            .unwrap();
        // put back what the person has chosen
        r.sh.s
            .app
            .engine
            .cache
            .set(|s| {
                *s = Settings::default();
                Ok(())
            })
            .unwrap();
    }
}
/// What is selected is cached by itself, listed with what is there of it, and let go; what is written is chosen beside it.
#[test]
fn parts_are_chosen_and_let_go() {
    for (lang, name) in [(Lang::En, "en"), (Lang::Zh, "zh")] {
        let mut r = Rig::new(&format!("parts-{name}"), lang);
        let of = |r: &Rig| r.sh.s.app.engine.cache.settings().parts_of(&r.sh.s.app.project().uuid, r.sh.s.seq().unwrap().id).map_or(0, |s| s.len());
        assert!(of(&r) == 0);
        let c = r.sh.s.seq().unwrap().video[0].clips[0].id;
        r.sh.s.sel.set([Obj::Clip(c)]);
        r.settle();
        r.h.ui.run("cache.keep");
        r.until("a clip is kept", |r| of(r) == 1);
        r.sh.s.sel.set([Obj::Track(r.sh.s.seq().unwrap().video[0].id)]);
        r.settle();
        r.h.ui.run("cache.keep");
        r.until("a track is kept", |r| of(r) == 2);
        r.until("their pictures are made", |r| r.sh.s.app.engine.cache.status().is_some_and(|s| s.parts.len() == 2 && s.parts.iter().all(|p| p.kept == p.frames && p.frames > 0)));
        // the list: each of them, and how many of its pictures are there
        r.click("/cache");
        r.settle();
        r.shot(&format!("parts-{name}"));
        let row = format!("part-clip:{c}");
        assert!(r.node(&row).is_some() && r.node("part-track:V1").is_some(), "{:?}", r.h.tree().nodes.iter().map(|n| n.path.clone()).filter(|p| p.contains("cache")).collect::<Vec<_>>());
        r.click(&row);
        r.until("let go", |r| of(r) == 1);
        // (the list is of the survey, which comes round)
        r.until("its row goes", |r| r.node(&row).is_none());
        // what is written
        for (id, f) in [("10_bit", Format::Ten), ("8_bit", Format::Eight), ("half_float", Format::HalfFloat)] {
            r.click(&format!("/{id}"));
            assert_eq!(r.sh.s.app.engine.cache.settings().format, f);
        }
        r.h.ui.run("cache.letGo");
        r.until("nothing is kept", |r| of(r) == 0);
        // a node with an effect of its clip behind it is not offered, and why is said; without one it is
        let app = r.sh.s.app.clone();
        let call = |tool: &str, a: serde_json::Value| pn_gpu::autorelease(|| app.call(&pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() }, tool, a)).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
        let n = call("grade_node", serde_json::json!({"op": "add", "clip": format!("clip:{c}")}))["node"].as_u64().unwrap();
        r.sh.s.sel.set([Obj::Node(c, n)]);
        r.settle();
        assert_eq!(r.h.ui.cmds.reason("cache.keep"), None);
        let fx = call("fx", serde_json::json!({"op": "add", "target": format!("clip:{c}"), "type": "gaussian_blur"}))["fx"][0].as_str().unwrap().to_string();
        r.sh.s.sel.set([Obj::Node(c, n)]);
        r.settle();
        let why = r.h.ui.cmds.reason("cache.keep").map(|w| w.to_string()).unwrap_or_default();
        assert!(why.contains(if lang == Lang::En { "Effects come behind this node" } else { "此节点之后还有效果" }), "{why}");
        call("fx", serde_json::json!({"op": "disable", "fx": fx}));
        r.settle();
        assert_eq!(r.h.ui.cmds.reason("cache.keep"), None);
        // nothing is selected: nothing can be kept, and that is said
        r.sh.s.sel.clear();
        r.settle();
        assert!(r.h.ui.cmds.reason("cache.keep").is_some());
        r.sh.s.app.engine.cache.set(|s| Ok(*s = Settings::default())).unwrap();
    }
}
#[test]
fn background_work_is_listed_and_waits_visibly() {
    let mut r = Rig::new("jobs", Lang::En);
    let b = r.sh.s.app.engine.background.clone();
    let t = b.start(pace::Class::Analysis, "Scene cuts", false);
    t.progress(0.4, "C0001.MP4");
    r.until("the task is shown", |r| r.node("/jobs").is_some_and(|n| n.value.contains("40 %")));
    r.click("/jobs");
    r.shot("jobs");
    let row = format!("task:{}", t.id());
    assert!(r.node(&row).is_some_and(|n| n.label == "Scene cuts"));
    // pressing it pauses it
    r.click(&row);
    assert!(t.paused() && b.list()[0].why == Some(Why::Paused));
    r.click(&row);
    assert!(!t.paused());
    r.click(&format!("{row}/close"));
    assert!(t.cancelled());
    t.finish(Ok(()));
}
/// play-background-tasks: everything was paused (from a message of the Mac's health, by an agent): the list of jobs says so, and lets all of it go on.
#[test]
fn what_is_paused_altogether_goes_on_from_the_list() {
    let mut r = Rig::new("paused", Lang::En);
    let b = r.sh.s.app.engine.background.clone();
    let t = b.start(pace::Class::Analysis, "Scene cuts", false);
    t.progress(0.4, "C0001.MP4");
    r.until("the task is shown", |r| r.node("/jobs").is_some_and(|n| n.value.contains("40 %")));
    r.click("/jobs");
    assert!(r.node("/go_on").is_none());
    b.pause_all(true);
    r.until("that it is paused is shown", |r| r.node("/go_on").is_some_and(|n| n.label == "Resume background work"));
    r.click("/go_on");
    assert!(!b.all_paused());
    r.until("the button goes", |r| r.node("/go_on").is_none());
    // and so does pressing a line of it
    b.pause_all(true);
    r.settle();
    r.click(&format!("task:{}", t.id()));
    assert!(!b.all_paused() && !t.paused());
    t.finish(Ok(()));
}
/// play-render-cache: what is the subject says where pictures are kept: an effect, a node of a grade, a track; nothing: the marks, as ever.
#[test]
fn what_is_chosen_says_where() {
    let mut r = Rig::new("parts", Lang::En);
    r.sh.s.app.engine.cache.pretend(|_| {});
    let app = r.sh.s.app.clone();
    // with a gap between them
    let middle = r.sh.s.seq().unwrap().video[0].clips[1].id;
    call(&app, "edit", json!({"op": "delete", "clips": [format!("clip:{middle}")]}));
    r.settle();
    let q = r.sh.s.seq().unwrap().clone();
    let (a, b) = (q.video[0].clips[0].clone(), q.video[0].clips[1].clone());
    call(&app, "fx", json!({"op": "add", "clips": [format!("clip:{}", b.id)], "type": "gaussian_blur"}));
    call(&app, "grade_node", json!({"op": "add", "clip": format!("clip:{}", a.id)}));
    r.settle();
    let now = r.sh.s.seq().unwrap().clone();
    let fx = now.clip(b.id).unwrap().fx[0].id;
    let node = now.clip(a.id).unwrap().grade.as_ref().unwrap().output;
    let span = |c: &pn_model::Clip| [now.rate.to_frame(c.start), now.rate.to_frame(c.end())];
    let marked = |r: &Rig| r.sh.s.app.engine.cache.settings().ranges_of(&r.sh.s.f.p.uuid, now.id).to_vec();
    let track = now.video[0].id;
    let whole: Vec<[i64; 2]> = now.video[0].clips.iter().map(|c| span(c)).fold(vec![], |mut v, s| {
        match v.last_mut() {
            Some(l) if l[1] == s[0] => l[1] = s[1],
            _ => v.push(s),
        }
        v
    });
    // (both clips are chosen: what is inside of one of them says which)
    let both = || vec![Obj::Clip(a.id), Obj::Clip(b.id)];
    for (sel, sub, want) in [
        (both(), Some(Obj::Fx(b.id, fx)), vec![span(&b)]),
        (both(), Some(Obj::Node(a.id, node)), vec![span(&a)]),
        (vec![Obj::Track(track)], None, whole),
    ] {
        r.sh.s.sel.set(sel.clone());
        r.sh.s.held = true;
        r.sh.s.sub.clear();
        if let Some(o) = &sub {
            r.sh.s.set_sub(o.clone());
        }
        r.settle();
        r.h.ui.run("cache.mark");
        r.settle();
        assert_eq!(marked(&r), want, "{sel:?} {sub:?}");
        r.h.ui.run("cache.unmark");
        r.settle();
        assert!(marked(&r).is_empty(), "{sel:?} {sub:?}");
    }
}
/// While it plays, the viewer says that less is decoded, where the picture is seen, and one press opens what chooses it; at rest, and of media that is decoded whole
/// anyway, it says nothing (play-decode-quality, I-5).
#[test]
fn the_viewer_says_that_less_is_decoded() {
    let mut r = Rig::new("decode", Lang::En);
    let f = r.dir.join("a.mov");
    let ok = std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=640x360:rate=25,trim=end_frame=200", "-c:v", "prores_ks", "-profile:v", "1", "-threads", "4"]).arg(&f).status().is_ok_and(|s| s.success());
    if !ok {
        return pn_base::skips::missing("ffmpeg");
    }
    let app = r.sh.s.app.clone();
    let badge = |r: &Rig| r.node("/decode").map(|n| n.label.clone());
    let play = |r: &mut Rig, on: bool| {
        if on { app.engine.playback.play(1.0) } else { app.engine.playback.pause() }
        r.until("it plays or rests", |r| r.sh.s.app.engine.playback.is_playing() == on);
        r.settle();
    };
    // nothing here can be decoded smaller
    call(&app, "playback", json!({"op": "set", "decode": "quarter"}));
    play(&mut r, true);
    assert_eq!(badge(&r), None);
    play(&mut r, false);
    call(&app, "media_import", json!({"paths": [f]}));
    play(&mut r, true);
    assert_eq!(badge(&r).as_deref(), Some("Decoded at 1/4"), "{}", r.h.dump());
    r.click("/decode");
    assert_eq!((app.engine.playback.view().decode, call(&app, "project_settings", json!({"op": "get"}))["decode"].as_str()), (1, Some("full")));
    play(&mut r, true);
    assert_eq!(badge(&r), None);
    call(&app, "playback", json!({"op": "set", "decode": "half"}));
    play(&mut r, false);
    assert_eq!(badge(&r), None, "at rest the picture is whole");
    call(&app, "playback", json!({"op": "set", "decode": "full"}));
}
