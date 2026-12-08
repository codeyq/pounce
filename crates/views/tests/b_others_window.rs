//! What b-others built, in the window: a provider is read whole and allowed by hand, what it makes costs what stands on the button, and an agent that asks for it is answered by the
//! person each time; a film that is shared goes along with the others; files in the cloud; replays.
use pn_base::*;
use pn_commands::{App, Ctx, providers};
use pn_engine::Engine;
use pn_ui::core::{Event, Phase};
use pn_ui::prelude::*;
use pn_views::session::Page;
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

pn_gpu::shader_host!();

struct Rig {
    sh: Shell,
    h: Headless,
    dir: PathBuf,
    paint: pn_ui::render::Renderer,
    _home: pn_base::Home,
}
fn call(app: &Arc<App>, tool: &str, a: Value) -> Value {
    app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
impl Rig {
    fn new(name: &str) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        pn_commands::doors::with_all(); // what this version holds back is tested as if it were there
        providers::keys_stay_here();
        let _home = pn_base::Home::new();
        let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("b-others-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let app = App::new(Engine::new());
        call(&app, "project", json!({"op": "new", "name": "Film", "rate": "25", "size": [320, 180], "path": dir.join("Film.pounce")}));
        call(&app, "timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [320, 180]}));
        call(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "4"}, "mode": "append"}));
        call(&app, "project", json!({"op": "save"}));
        let mut h = Headless::new(3600.0, 3000.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app), h, dir, paint: pn_ui::render::Renderer::new().unwrap(), _home };
        *r.sh.s.app.ui.write() = Some(r.sh.host.clone());
        pn_views::prefs::install(&r.sh.s.app);
        pn_views::agent::install(&r.sh.s.app, &r.sh.s.agent);
        r.sh.host.set_limit(Duration::from_secs(180));
        r.sh.s.page = Page::Edit;
        r.settle();
        r
    }
    fn app(&self) -> Arc<App> {
        self.sh.s.app.clone()
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..6 {
            self.step();
            std::thread::sleep(Duration::from_millis(4));
        }
        let Rig { sh, h, .. } = self;
        h.settle(2.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn reveal(&mut self, path: &str) {
        for _ in 0..300 {
            let nodes = self.h.tree().nodes.clone();
            let Some(n) = nodes.iter().find(|n| n.path == path) else { return };
            if n.visible.h > n.rect.h - 1.0 {
                return;
            }
            let root: String = path.split('/').take(4).collect::<Vec<_>>().join("/");
            let Some(c) = nodes.iter().filter(|m| m.path.starts_with(&root) && m.visible.h > 12.0).map(|m| m.visible.center()).nth(2) else { return };
            self.h.event(Event::MouseMove { pos: c, delta: vec2(0.0, 0.0) });
            self.h.event(Event::Scroll { pos: c, delta: vec2(0.0, if n.rect.y < c.y { 160.0 } else { -160.0 }), precise: true, phase: Phase::Changed });
            self.step();
        }
    }
    #[track_caller]
    fn click(&mut self, path: &str) {
        self.reveal(path);
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(&format!("click {path}"), &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{path}: {e:#}");
        }
        self.settle();
    }
    fn command(&mut self, id: &str) {
        self.h.ui.run(id);
        self.settle();
    }
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let t = Instant::now();
        while !f(self) {
            assert!(t.elapsed() < Duration::from_secs(60), "{what}:\n{}", self.h.dump());
            self.settle();
        }
        self.settle();
    }
    /// An agent that operates the window clicks on it. (What follows within a moment counts as its own.)
    #[track_caller]
    fn agents_hand(&mut self, path: &str) {
        let (app, a) = (self.app(), json!({"op": "act", "path": path, "gesture": "click"}));
        let (tx, rx) = std::sync::mpsc::channel();
        sys::spawn("test.hand", sys::Qos::UserInitiated, move || drop(tx.send(app.call(&Ctx { actor: "agent:robot", ..Ctx::none() }, "ui_control", a).map(|o| o.json.to_string()).map_err(|e| format!("{e:#}")))));
        let t = Instant::now();
        let host = self.sh.host.clone();
        let done = loop {
            for e in host.replay(&mut self.h.ui) {
                self.h.event(e);
            }
            self.step();
            host.after(&mut self.h.ui, &mut self.paint);
            match rx.try_recv() {
                Ok(x) => break x,
                Err(_) => assert!(t.elapsed() < Duration::from_secs(60), "the hand waits: {:?}", self.sh.s.agent.waiting()),
            }
            std::thread::sleep(Duration::from_millis(2));
        };
        // (it is told why nothing came of it)
        assert!(done.as_ref().is_err_and(|e| e.contains("by the person's own hand")), "{done:?}");
        for _ in 0..20 {
            self.step();
            std::thread::sleep(Duration::from_millis(30));
        }
        self.settle()
    }
    fn node(&self, part: &str, label: &str) -> Option<String> {
        self.h.tree().nodes.iter().find(|n| n.label == label && n.path.contains(part)).map(|n| n.path.clone())
    }
    fn reads(&self, what: &str) -> bool {
        self.h.tree().nodes.iter().any(|n| n.label.contains(what) || n.value.contains(what))
    }
    #[track_caller]
    fn press(&mut self, label: &str) {
        let p = self.node("app/providers/", label).unwrap_or_else(|| panic!("{label}:\n{}", self.h.dump()));
        self.click(&p)
    }
    /// A provider that makes one picture of what lies in its folder.
    fn provider(&self) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let d = self.dir.join("Mock");
        std::fs::create_dir_all(&d).unwrap();
        let px: Vec<[f32; 4]> = vec![[0.0, 0.0, 1.0, 1.0]; 64 * 36];
        std::fs::write(d.join("a.png"), pn_media::encode_image(&pn_media::Image { w: 64, h: 36, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
        std::fs::write(d.join("provider.json"), json!({"pounce": "provider", "version": 1, "id": "mock.window", "name": {"en": "Mock", "zh": "模拟"}, "program": "run.sh", "to": "nowhere.invalid", "key": {"en": "any"}, "kinds": {"image": {"price": {"currency": "USD", "each": 0.04}}}}).to_string()).unwrap();
        std::fs::write(d.join("run.sh"), "#!/bin/sh\n# the script of the mock\nout=$(/usr/bin/plutil -extract out raw -o - \"$1\")\ncp \"$(dirname \"$0\")/a.png\" \"$out/a.png\"\necho '{\"cost\": 0.04}'\n").unwrap();
        std::fs::set_permissions(d.join("run.sh"), std::fs::Permissions::from_mode(0o755)).unwrap();
        d
    }
    fn made(&self) -> usize {
        self.app().project().media.values().filter(|m| m.fields.contains_key("generated_by")).count()
    }
}
#[test]
fn a_provider_is_read_and_allowed_and_paid_by_hand() {
    let mut r = Rig::new("provider");
    // (agents may all that is undone)
    let mut p = r.sh.s.prefs.clone();
    p.agent_rights = 1;
    r.sh.s.set_prefs(p);
    r.command("media.generate");
    r.until("the section", |r| r.node("app/providers/", "Add a provider…").is_some());
    // nothing to make yet: Pounce has no model of its own, and says so
    assert!(r.reads("Pounce has no model") && r.node("app/providers/", "Make").is_none(), "{}", r.h.dump());
    let d = r.provider();
    call(&r.app(), "model", json!({"op": "provider_add", "path": d}));
    r.until("listed", |r| r.reads("Not allowed yet"));
    // all of it is shown, its script too
    let row = r.node("app/providers/", "Mock").unwrap();
    r.click(&row);
    r.until("shown whole", |r| r.reads("# the script of the mock") && r.reads("nowhere.invalid") && r.node("app/providers/", "I have read it: allow").is_some());
    let allowed = |r: &Rig| call(&r.app(), "model", json!({"op": "providers"}))["providers"][0]["allowed"] == true;
    // an agent that operates the window does not allow it
    let p = r.node("app/providers/", "I have read it: allow").unwrap();
    r.reveal(&p);
    r.agents_hand(&p);
    assert!(!allowed(&r), "the hand of an agent has allowed a provider");
    r.press("I have read it: allow");
    r.until("allowed", allowed);
    // what it costs stands on the button, and what it gets above it
    r.until("the form", |r| r.reads("Write what is made first") || r.h.tree().nodes.iter().any(|n| n.reason == "Write what is made first"));
    r.sh.s.win.providers.prompt = "a red bird".into();
    r.settle();
    r.until("the cost", |r| r.node("app/providers/", "Make for 0.04 USD").is_some());
    let steps = r.app().engine.doc.history().len() - 1;
    assert!(r.reads("Mock: a picture, 320 × 180. Cost: 0.04 USD") && r.reads("It gets these words: a red bird") && r.reads("nowhere.invalid"), "{}", r.h.dump());
    assert_eq!(r.made(), 0);
    let p = r.node("app/providers/", "Make for 0.04 USD").unwrap();
    r.reveal(&p);
    r.agents_hand(&p);
    assert_eq!((r.made(), r.app().engine.doc.history().len()), (0, 1 + steps), "the hand of an agent has paid");
    r.press("Make for 0.04 USD");
    r.until("made", |r| r.made() == 1);
    // on the timeline, at the playhead; one step
    let app = r.app();
    let clips = |app: &App| app.project().active().unwrap().video.iter().map(|t| t.clips.len()).sum::<usize>();
    assert_eq!(clips(&app), 2);
    r.command("edit.undo");
    r.until("undone", |r| r.made() == 0 && clips(&r.app()) == 1);
    // the same in Chinese
    pn_ui::i18n::set_thread_lang(Some(Lang::Zh));
    r.until("in Chinese", |r| r.reads("模拟：一张图片，320 × 180。费用：0.04 USD") || r.reads("Mock：一张图片，320 × 180。费用：0.04 USD"));
}
/// An agent asks for something to be made: the person is asked each time, with what it costs and what leaves this Mac, whatever else agents may do.
#[test]
fn an_agent_is_answered_by_the_person() {
    let mut r = Rig::new("asked");
    let d = r.provider();
    let o = call(&r.app(), "model", json!({"op": "provider_add", "path": d}));
    call(&r.app(), "model", json!({"op": "provider_allow", "id": "mock.window", "hash": o["hash"]}));
    let ask = |r: &Rig, words: &str| {
        let (app, a) = (r.app(), json!({"op": "generate", "kind": "image", "prompt": words, "cost": "0.04 USD"}));
        let (tx, rx) = std::sync::mpsc::channel();
        sys::spawn("test.agent", sys::Qos::UserInitiated, move || drop(tx.send(app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, "model", a).map(|o| o.json).map_err(|e| format!("{e:#}")))));
        rx
    };
    let waits = |r: &mut Rig| {
        r.until("asked", |r| !r.sh.s.agent.waiting().is_empty());
        r.sh.s.agent.waiting()[0].clone()
    };
    // "allow agents everything" is not this
    let mut p = r.sh.s.prefs.clone();
    p.agent_rights = 1;
    r.sh.s.set_prefs(p);
    r.settle();
    let rx = ask(&r, "a green bird");
    let q = waits(&mut r);
    assert!(q.class == pn_views::agent::Class::Provider && q.once && q.what.contains("Cost: 0.04 USD") && q.what.contains("a green bird") && q.what.contains("nowhere.invalid"), "{q:?}");
    r.sh.s.agent.answer(q.id, false, false);
    assert!(rx.recv_timeout(Duration::from_secs(30)).unwrap().unwrap_err().contains("refused by the person"));
    assert_eq!(r.made(), 0);
    let rx = ask(&r, "a blue bird");
    let q = waits(&mut r);
    r.sh.s.agent.answer(q.id, true, true);
    rx.recv_timeout(Duration::from_secs(60)).unwrap().unwrap();
    assert_eq!(r.made(), 1);
    // a yes is for the one that was asked about: the next is asked about again
    let rx = ask(&r, "a blue bird");
    let q = waits(&mut r);
    r.sh.s.agent.answer(q.id, false, false);
    assert!(rx.recv_timeout(Duration::from_secs(30)).unwrap().is_err() && r.made() == 1);
}
/// What others save comes in by itself; ⌘Z goes back over one's own steps from under it, and ⇧⌘Z forth.
#[test]
fn a_shared_film_goes_along_with_the_others() {
    let mut r = Rig::new("along");
    r.command("project.share");
    assert!(r.app().engine.doc.shared().is_some());
    let other = App::new(Engine::new());
    call(&other, "project", json!({"op": "open", "path": r.dir.join("Film.pounce")}));
    let mark = |app: &Arc<App>, n: &str| drop(call(app, "marker", json!({"op": "add", "at": "10f", "name": n})));
    let has = |r: &Rig, n: &str| r.app().project().active().unwrap().markers.iter().any(|m| m.name == n);
    mark(&r.app(), "mine 1");
    mark(&r.app(), "mine 2");
    call(&r.app(), "project", json!({"op": "save"}));
    call(&other, "collab", json!({"op": "refresh"}));
    mark(&other, "theirs");
    call(&other, "project", json!({"op": "save"}));
    r.until("it comes by itself", |r| has(r, "theirs"));
    r.settle();
    let label = |r: &Rig, id: &str| r.h.ui.cmds.label(id).to_string();
    r.command("edit.undo");
    assert!(!has(&r, "mine 2") && has(&r, "mine 1") && has(&r, "theirs"));
    r.command("edit.undo");
    assert!(!has(&r, "mine 1") && has(&r, "theirs"), "the second goes further back, not forth");
    assert!(r.h.ui.cmds.reason("edit.redo").is_none() && !label(&r, "edit.redo").contains("Take back"), "{}", label(&r, "edit.redo"));
    r.command("edit.redo");
    r.command("edit.redo");
    assert!(has(&r, "mine 1") && has(&r, "mine 2") && has(&r, "theirs"));
    assert!(r.h.ui.cmds.reason("edit.redo").is_some(), "nothing is left to redo");
}
/// What lies in the cloud, and what it costs to have it here.
#[test]
fn files_in_the_cloud_are_told_and_fetched() {
    let mut r = Rig::new("cloud");
    std::fs::create_dir_all(r.dir.join(".stfolder")).unwrap();
    let f = r.dir.join("a.png");
    let px: Vec<[f32; 4]> = vec![[0.0, 0.5, 1.0, 1.0]; 64 * 36];
    std::fs::write(&f, pn_media::encode_image(&pn_media::Image { w: 64, h: 36, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
    call(&r.app(), "media_import", json!({"paths": [f]}));
    r.settle();
    r.command("project.cloud");
    r.until("told", |r| r.reads("kept in step by Syncthing") && r.reads("All recordings are here"));
    pn_model::synced::lie_in_the_cloud(&[f.clone()]);
    r.command("project.cloud");
    r.until("asked", |r| r.h.tree().nodes.iter().any(|n| n.label.starts_with("Download ")));
    assert!(r.reads("Recordings in the cloud: 1,") && r.reads("Without a network they stay there"), "{}", r.h.dump());
    let b = r.h.tree().nodes.iter().find(|n| n.label.starts_with("Download ")).unwrap().path.clone();
    let l = std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(500));
        pn_model::synced::lie_in_the_cloud(&[])
    });
    r.click(&b);
    l.join().unwrap();
    r.until("done", |r| r.sh.s.tasks.running() == 0);
    r.command("project.cloud");
    r.until("here", |r| r.reads("All recordings are here"));
}
/// Marks on the clock of the cameras, and the replays of them.
#[test]
fn replays_by_hand() {
    let mut r = Rig::new("replay");
    assert_eq!(r.h.ui.cmds.reason("multicam.markReplay").as_deref(), Some("There is no multicam clip in this project"));
    // (two cameras: pictures of movies would do the same)
    let Some(m) = movie() else { return };
    let ids: Vec<String> = ["CAM1.mov", "CAM2.mov"]
        .iter()
        .map(|n| {
            std::fs::copy(&m, r.dir.join(n)).unwrap();
            call(&r.app(), "media_import", json!({"paths": [r.dir.join(n)]}))["imported"][0]["id"].as_str().unwrap().to_string()
        })
        .collect();
    call(&r.app(), "multicam", json!({"op": "create", "media": ids, "method": "offset", "offsets": [0, 0], "name": "Cameras", "place": false}));
    r.settle();
    let cams = |r: &Rig| r.app().project().sequences.values().find(|s| s.multicam).unwrap().clone();
    assert!(r.h.ui.cmds.reason("multicam.replays").is_some(), "nothing is marked yet");
    // without a multicam under the playhead: where the files have come to
    r.command("multicam.markReplay");
    r.until("marked", |r| cams(r).markers.len() == 1);
    let end = cams(&r).duration();
    assert!((cams(&r).markers[0].t.secs() - end.secs()).abs() < 0.1);
    // in the multicam timeline: at the playhead
    let id = cams(&r).id;
    call(&r.app(), "timeline", json!({"op": "activate", "timeline": format!("timeline:{id}")}));
    r.settle();
    r.app().engine.playback.seek(Time::SECOND * 5, false);
    r.settle();
    r.command("multicam.markReplay");
    r.until("marked", |r| cams(r).markers.len() == 2);
    assert_eq!(cams(&r).markers[0].t, Time::SECOND * 5);
    r.command("multicam.replays");
    r.until("built", |r| r.app().project().sequences.values().any(|s| s.name == "Replays"));
    let s = r.app().project().sequences.values().find(|s| s.name == "Replays").unwrap().clone();
    assert_eq!(s.video[0].clips.len(), 4, "two moments, two angles each");
}
fn movie() -> Option<PathBuf> {
    let d = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/exchange/fixtures");
    std::fs::create_dir_all(&d).ok()?;
    let f = d.join("b-others-window.mov");
    if !f.exists() {
        let tmp = d.join(format!("tmp-{}-b-others-window.mov", std::process::id()));
        let ok = std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=160x90:rate=25,trim=end_frame=250", "-c:v", "prores_ks", "-profile:v", "0"]).arg(&tmp).status().is_ok_and(|s| s.success());
        if !ok {
            skips::missing("ffmpeg");
            return None;
        }
        std::fs::rename(&tmp, &f).ok()?
    }
    f.canonicalize().ok()
}
