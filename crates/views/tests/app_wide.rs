//! What belongs to the application and not to a panel: its settings with their presets, the projects it opened, the list of what was done, and the
//! menus of everything that can be pressed (core-preferences, core-recent-projects, core-history-panel, ui-context-menus).
use pn_base::{FrameRate, Id, Time};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::core::grammar::VERBS;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Event, Flags, Headless, MouseButton, Node as UiNode, Role, Ui};
use pn_views::{Kind, Obj, Page, Shell, kinds, registry};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// The window of the tests: as large as that of a 16-inch MacBook Pro.
const WINDOW: (f32, f32) = (1728.0, 1117.0);

struct Rig {
    sh: Shell,
    h: Headless,
    /// For files of the person.
    dir: PathBuf,
    /// Last: it goes after everything that writes into it.
    home: pn_base::Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn call(app: &App, tool: &str, a: Value) -> Value {
    call_as(app, "person", tool, a)
}
fn call_as(app: &App, who: &str, tool: &str, a: Value) -> Value {
    app.call(&Ctx { actor: who, ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
/// Two generated clips of 2 s and a title on a 25 fps timeline.
fn film(app: &App, name: &str) {
    call(app, "project", json!({"op": "new", "name": name, "rate": "25", "size": [320, 180], "discard": true}));
    call(app, "timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [320, 180]}));
    for g in ["smpte_bars", "gradient"] {
        call(app, "place", json!({"source": {"kind": "generator", "generator": g, "duration": "2"}, "mode": "append"}));
    }
}
impl Rig {
    /// The window as it is at the start: nothing is open.
    fn empty() -> Rig {
        set_thread_lang(Some(Lang::En));
        let home = pn_base::Home::new();
        let app = App::new(Engine::new());
        pn_views::prefs::install(&app);
        let sh = Shell::new(app);
        *sh.s.app.ui.write() = Some(sh.host.clone());
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("pn-app-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut r = Rig { sh, h, dir: dir.canonicalize().unwrap(), home };
        r.sh.s.page = Page::Edit;
        r.step();
        r
    }
    fn film() -> Rig {
        let mut r = Rig::empty();
        film(&r.sh.s.app, "Film");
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
            std::thread::sleep(Duration::from_millis(3));
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", h.dump())
        }
        self.settle();
    }
    fn cmd(&mut self, id: &str) {
        self.h.ui.run(id);
        self.settle();
    }
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        // (other work on this Mac may take all of it for a while)
        let t = std::time::Instant::now();
        while t.elapsed() < Duration::from_secs(90) {
            self.step();
            if f(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("{what} did not come:\n{}", self.h.dump());
    }
    fn all(&self, f: impl Fn(&UiNode) -> bool) -> Vec<UiNode> {
        self.h.tree().nodes.iter().filter(|n| f(n)).cloned().collect()
    }
    fn toasts(&self) -> Vec<String> {
        self.sh.s.notices.iter().map(|n| n.text.clone()).collect()
    }
    /// A command called from somewhere else while the window goes on.
    fn called(&mut self, tool: &'static str, a: Value) -> Result<Value, String> {
        let app = self.sh.s.app.clone();
        // (a thread that has the home of this one)
        let (tx, rx) = std::sync::mpsc::channel();
        pn_base::sys::spawn("test.call", pn_base::sys::Qos::UserInitiated, move || drop(tx.send(app.call(&Ctx { actor: "cli", ..Ctx::none() }, tool, a).map(|o| o.json).map_err(|e| format!("{e:#}")))));
        loop {
            self.step();
            if let Ok(r) = rx.recv_timeout(Duration::from_millis(2)) {
                return r;
            }
        }
    }
    fn saved(&mut self, name: &str) -> PathBuf {
        let p = self.dir.join(format!("{name}.pounce"));
        film(&self.sh.s.app, name);
        call(&self.sh.s.app, "project", json!({"op": "save_as", "path": p}));
        p
    }
}
// ---------------------------------------------------------------- settings
/// Without a window, as over MCP: every setting that goes along comes back through a file, the rest is not touched.
#[test]
fn settings_come_back_through_a_file() {
    let home = pn_base::Home::new();
    let app = App::new(Engine::new());
    pn_views::prefs::install(&app);
    let get = || call_as(&app, "cli", "prefs", json!({"op": "get"}))["settings"].as_array().unwrap().clone();
    // every one of them is something else than its default
    let mut other = serde_json::Map::new();
    for d in get() {
        let id = d["id"].as_str().unwrap().to_string();
        let v = match (&d["choices"], &d["range"], &d["value"]) {
            (Value::Array(c), ..) if c.len() < 2 => continue,
            (Value::Array(c), _, v) => c.iter().find(|x| *x != v).unwrap().clone(),
            (_, Value::Array(r), v) => if *v == r[1] { r[0].clone() } else { r[1].clone() },
            (_, _, Value::Bool(b)) => json!(!b),
            _ if id == "agent_scopes" => json!("*: read, edit"),
            _ if id == "agent_folders" => json!("/Volumes/Work"),
            _ if id == "osc_hosts" => json!("192.168.1.20"),
            _ => json!(home.path().join("cache")),
        };
        other.insert(id, v);
    }
    assert!(other.len() > 15, "{other:?}");
    // (what reaches in from outside needs the person's word besides)
    app.allow("connections").unwrap();
    call_as(&app, "cli", "prefs", json!({"op": "set", "values": other}));
    let before = get();
    assert!(before.iter().filter(|d| other.contains_key(d["id"].as_str().unwrap())).all(|d| d["value"] != d["default"]), "{before:?}");
    let f = std::env::temp_dir().join(format!("pn-mine-{}.pouncesettings", std::process::id()));
    call_as(&app, "cli", "prefs", json!({"op": "export", "path": f}));
    let o = call_as(&app, "cli", "prefs", json!({"op": "reset", "keys": ["all"]}));
    let theirs = before.iter().filter(|d| d["consent"] == true).count();
    assert_eq!(o["changed"].as_object().unwrap().len() + before.iter().filter(|d| d["consent"] == true && other.contains_key(d["id"].as_str().unwrap())).count(), other.len());
    let left: Vec<Value> = get().into_iter().filter(|d| d["consent"] != true && d["value"] != d["default"]).collect();
    assert!(left.is_empty(), "{left:?}");
    // (those that this version holds back behind its doors are not listed)
    let names: Vec<&str> = before.iter().filter(|d| d["consent"] == true).filter_map(|d| d["id"].as_str()).collect();
    let mine = ["cache_dir", "autosave", "point_minutes", "points_newest", "points_hours", "points_days", "points_weeks", "agent", "agent_rights", "agent_record", "agent_scopes", "agent_folders", "agent_http", "agent_port", "control_surfaces", "osc", "osc_port", "osc_hosts", "scripts", "links", "hooks", "capture", "streams", "updates", "maps", "mcp_remote", "mcp_remote_port", "render_nodes", "render_folder"];
    assert_eq!((theirs, names), (mine.len(), mine.to_vec()));
    call_as(&app, "cli", "prefs", json!({"op": "import", "path": f}));
    assert_eq!(get(), before, "export, reset, import is what it was");
    // what does not fit leaves everything as it is; a device that is not here is left out and named
    let e = |v: Value| {
        std::fs::write(&f, json!({"pounce_settings": 1, "values": v}).to_string()).unwrap();
        format!("{:#}", app.call(&Ctx { actor: "cli", ..Ctx::none() }, "prefs", json!({"op": "import", "path": f})).map(|o| o.json).unwrap_err())
    };
    assert!(e(json!({"language": "en", "ui_scael": "110"})).contains("ui_scale"));
    assert!(e(json!({"language": "en", "cache_gb": 4})).contains("5"));
    assert!(e(json!({"agent_rights": "allow"})).contains("agent_rights"));
    assert_eq!(get(), before);
    std::fs::write(&f, json!({"pounce_settings": 1, "values": {"surround": "18", "audio_device": "some other Mac"}}).to_string()).unwrap();
    let o = call_as(&app, "cli", "prefs", json!({"op": "import", "path": f}));
    assert!(o["changed"].as_object().unwrap().keys().all(|k| k == "surround") && o["skipped"]["audio_device"].as_str().unwrap().contains("some other Mac"), "{o}");
    // a setting is found by its names and by its group
    let found = |t: &str| call_as(&app, "cli", "prefs", json!({"op": "get", "text": t}))["settings"].as_array().unwrap().iter().map(|d| d["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(found("启动"), ["reopen_last"]);
    assert!(found("playback").contains(&"nudge".to_string()));
}
/// In the window: named, loaded, taken back, removed, written and read, with effect at once.
#[test]
fn presets_by_hand() {
    let mut r = Rig::film();
    r.cmd("settings.preset");
    assert_eq!(r.sh.s.sel.lead, Some(Obj::App));
    r.run("type Dark room\nkey enter");
    r.until("the preset", |r| r.all(|n| n.role == Role::Row && n.label == "Dark room" && n.value == "In use").len() == 1);
    // another value: effective at once, and the list says how many differ
    r.called("prefs", json!({"op": "set", "values": {"surround": "18", "clip_labels": true}})).unwrap();
    assert_eq!((r.sh.s.prefs.surround, r.sh.s.prefs.clip_labels), (3, true));
    r.until("what differs", |r| r.all(|n| n.label == "Dark room" && n.value == "2 differ").len() == 1);
    let load = r.all(|n| n.label == "Load Dark room")[0].path.clone();
    r.run(&format!("click {load}"));
    r.until("the old values", |r| r.sh.s.prefs.surround == 1 && !r.sh.s.prefs.clip_labels);
    r.until("what is said of it", |r| r.toasts().iter().any(|t| t == "Dark room: 2 settings changed"));
    // one press brings back what was
    r.cmd("settings.back");
    assert_eq!((r.sh.s.prefs.surround, r.sh.s.prefs.clip_labels), (3, true));
    // the same name: replaced, and it says so
    r.cmd("settings.preset");
    r.run("type dark room\nkey enter");
    r.until("the replacement", |r| r.all(|n| n.role == Role::Row && n.value == "In use").len() == 1);
    assert_eq!(r.all(|n| n.role == Role::Row && n.label.eq_ignore_ascii_case("dark room")).len(), 1);
    // to a file and from there; what belongs to the person is not in it
    let f = std::env::temp_dir().join(format!("pn-out-{}.pouncesettings", std::process::id()));
    // the buttons have room in both languages
    let panel = r.all(|n| n.role == Role::Panel && n.path.ends_with("/inspector/panel"))[0].rect;
    for l in [Lang::Zh, Lang::En] {
        set_thread_lang(Some(l));
        r.h.ui.relayout();
        r.settle();
        let b = r.all(|n| n.role == Role::Button && ["import", "export", "reset"].iter().any(|x| n.path.ends_with(&format!("/presets.{x}"))));
        assert!(b.len() == 3 && b.iter().all(|n| n.rect.r() <= panel.r() - 6.0), "{l:?}: {b:?}");
    }
    r.h.platform().save_answers.push_back(Some(f.clone()));
    r.cmd("settings.export");
    r.until("the file", |_| f.is_file());
    let text = std::fs::read_to_string(&f).unwrap();
    assert!(text.contains("surround") && !text.contains("agent"), "{text}");
    r.sh.s.prefs.agent = false;
    r.cmd("settings.reset");
    r.until("the defaults", |r| r.sh.s.prefs.surround == 1);
    assert!(!r.sh.s.prefs.agent, "what agents may do stays");
    r.h.platform().open_answers.push_back(vec![f.clone()]);
    r.cmd("settings.import");
    r.until("the imported ones", |r| r.sh.s.prefs.surround == 3 && r.sh.s.prefs.clip_labels);
    // live: what the window shows follows at once, without a new start
    r.called("prefs", json!({"op": "set", "values": {"ui_scale": "110", "surround": "black", "reduce_motion": "on"}})).unwrap();
    r.settle();
    assert_eq!((r.h.ui.opts.scale, r.sh.s.viewer.surround, r.h.ui.opts.reduced_motion), (1.1, pn_views::viewer::state::Surround::Black, Some(true)), "applied live");
    r.called("prefs", json!({"op": "set", "values": {"ui_scale": "100", "surround": "18", "reduce_motion": "system"}})).unwrap();
    r.settle();
    // searchable by hand: the Inspector shows the settings that fit
    let shown = |r: &Rig| r.all(|n| n.role == Role::Group && n.addr.starts_with("app.")).iter().map(|n| n.addr.clone()).collect::<BTreeSet<_>>();
    let many = shown(&r).len();
    r.run("click edit/inspector/tools/inspector.find");
    r.run("type nudge");
    assert_eq!((many > 5, shown(&r)), (true, BTreeSet::from(["app.nudge".to_string()])), "found by its name");
    r.run("key escape\nkey escape");
    r.sh.s.click(Obj::App, None);
    r.settle();
    // a file that is none: nothing changes, and why is said
    std::fs::write(&f, "{}").unwrap();
    let n = r.toasts().len();
    r.h.platform().open_answers.push_back(vec![f]);
    r.cmd("settings.import");
    r.until("the reason", |r| r.toasts().len() > n);
    assert_eq!(r.sh.s.prefs.surround, 3);
    // removed and back
    let gone = r.all(|n| n.label.eq_ignore_ascii_case("Remove dark room"))[0].path.clone();
    r.run(&format!("click {gone}"));
    r.until("it to go", |r| r.all(|n| n.role == Role::Row && n.label.eq_ignore_ascii_case("dark room")).is_empty());
    r.cmd("settings.back");
    r.until("it to be back", |r| r.all(|n| n.role == Role::Row && n.label.eq_ignore_ascii_case("dark room")).len() == 1);
}
// ---------------------------------------------------------------- recent projects
#[test]
fn the_start_panel_lists_what_was_opened() {
    let mut r = Rig::empty();
    let (a, b, c) = (r.saved("Alpha"), r.saved("Beta"), r.saved("Gamma"));
    call(&r.sh.s.app, "project", json!({"op": "open", "path": a}));
    std::fs::remove_file(&b).unwrap();
    let jpeg = pn_media::encode_image(&pn_media::Image { w: 32, h: 18, px: vec![[0.8, 0.2, 0.1, 1.0]; 32 * 18], color_space: "srgb".into() }, pn_media::ImageFormat::Jpeg, 0.9).unwrap();
    r.sh.s.app.recent.picture(&a.to_string_lossy(), &jpeg).unwrap();
    r.settle();
    r.h.ui.run("project.close");
    r.until("the start panel", |r| !r.sh.s.open && r.all(|n| n.path.starts_with("start/recent.")).len() >= 3);
    // (a slash in a name is none in a path of elements)
    let key = |p: &Path| format!("start/recent.{}", p.to_string_lossy().replace('/', "∕"));
    r.until("the one that is gone", |r| r.all(|n| n.path == key(&b) && n.flags.has(Flags::UNAVAILABLE)).len() == 1);
    // newest first, one under the other, with name and path
    let rows = r.all(|n| n.role == Role::Button && n.path.starts_with("start/recent."));
    assert_eq!(rows.iter().map(|n| n.label.as_str()).collect::<Vec<_>>(), ["Alpha", "Gamma", "Beta"]);
    assert!(rows.windows(2).all(|w| w[0].rect.b() <= w[1].rect.y + 0.5));
    assert!(rows[0].value == a.to_string_lossy() && rows[1].value == c.to_string_lossy());
    assert!(rows[2].value.contains("File not found") && rows[2].value.contains("Beta.pounce"), "{}", rows[2].value);
    // the picture of the one that has one
    r.until("the picture", |r| r.all(|n| n.role == Role::Image && n.path.contains("poster") && n.label == "Alpha").len() == 1);
    assert_eq!(r.all(|n| n.role == Role::Image && n.path.contains("poster")).len(), 1);
    // the menus say the same
    let m = pn_views::menus::recent(&r.sh.s);
    assert_eq!(m, [("Alpha".to_string(), false), ("Gamma".to_string(), false), ("Beta".to_string(), true)]);
    // off the list; the file stays
    r.run(&format!("rclick {}\nclick popup/remove", key(&c)));
    r.until("it to go", |r| r.all(|n| n.path == key(&c)).is_empty());
    assert!(c.is_file());
    r.run(&format!("click {}", key(&a)));
    r.until("Alpha", |r| r.sh.s.open && r.sh.s.f.p.path == a.to_string_lossy());
}
/// Something to recognise a project by: the frame at the playhead.
#[test]
fn a_project_gets_its_picture() {
    let mut r = Rig::empty();
    let a = r.saved("Alpha");
    r.settle();
    pn_views::posters::want(&mut r.sh.s);
    r.until("the picture", |r| r.sh.s.app.recent.list().iter().any(|x| x.poster().is_some_and(|p| p.is_file())));
    let p = r.sh.s.app.recent.list()[0].poster().unwrap();
    assert_eq!(r.sh.s.app.recent.list()[0].path, a.to_string_lossy());
    let i = pn_media::load_image(&p).unwrap();
    // 16 : 9, and the colour bars are in it
    assert!(i.h == 180 && i.w == 320, "{} x {}", i.w, i.h);
    let row = &i.px[(i.w * (i.h / 3)) as usize..][..i.w as usize];
    let bar = |f: &dyn Fn(&[f32; 4]) -> bool| row.iter().filter(|p| f(p)).count() > 20;
    assert!(bar(&|p| p[0] > 0.6 && p[1] > 0.6 && p[2] > 0.6), "white");
    assert!(bar(&|p| p[2] > p[0] + 0.3 && p[2] > p[1] + 0.3), "blue");
    assert!(bar(&|p| p[0] > p[2] + 0.3 && p[1] > p[2] + 0.3), "yellow");
    // not again and again
    let first = p.clone();
    call(&r.sh.s.app, "marker", json!({"op": "add", "at": "1"}));
    pn_views::posters::want(&mut r.sh.s);
    for _ in 0..40 {
        r.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(r.sh.s.app.recent.list()[0].poster().unwrap(), first);
}
#[test]
fn the_last_project_opens_again_when_wanted() {
    let mut r = Rig::empty();
    let (a, b) = (r.saved("Alpha"), r.saved("Beta"));
    let start = |reopen: bool| {
        let app = App::new(Engine::new());
        let mut sh = Shell::new(app);
        sh.s.open = false;
        sh.s.win.reopen = reopen;
        let mut h = Headless::new(1280.0, 800.0, 1.0);
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        (sh, h)
    };
    let wait = |sh: &mut Shell, h: &mut Headless, n: usize| {
        for _ in 0..n {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            if sh.s.open && !sh.s.f.p.path.is_empty() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        sh.s.f.p.path.clone()
    };
    // not wanted: the start panel
    let (mut sh, mut h) = start(false);
    assert_eq!(wait(&mut sh, &mut h, 60), "");
    let (mut sh, mut h) = start(true);
    assert_eq!(wait(&mut sh, &mut h, 1000), b.to_string_lossy());
    // the option itself, as the application starts: off, then on
    let launched = |on: bool| {
        std::fs::write(pn_base::support_dir().join("settings.json"), json!({"started": true, "agent": false, "autosave": false, "language": 2, "reopen_last": on}).to_string()).unwrap();
        let _ = std::fs::remove_file(pn_base::support_dir().join("session.json"));
        let mut sh = pn_views::app::launch(App::new(Engine::new()));
        let mut h = Headless::new(1280.0, 800.0, 1.0);
        let path = wait(&mut sh, &mut h, if on { 1000 } else { 60 });
        sh.s.files.flush(Duration::from_secs(10));
        path
    };
    assert_eq!(launched(false), "", "the option is off");
    assert_eq!(launched(true), b.to_string_lossy(), "the option is on");
    // something else was asked for
    let (mut sh, mut h) = start(true);
    pn_views::verbs::document::open_files(&mut sh.s, &mut h.ui, vec![a.clone()]);
    assert_eq!(wait(&mut sh, &mut h, 1000), a.to_string_lossy());
    // the newest is gone: nothing opens by itself
    std::fs::remove_file(&a).unwrap();
    let (mut sh, mut h) = start(true);
    assert_eq!(wait(&mut sh, &mut h, 60), "");
    assert!(!sh.s.open && !sh.s.win.reopen);
    // a session that did not end in order is not repeated
    let session = pn_base::support_dir().join("session.json");
    let _ = std::fs::remove_file(&session);
    assert!(pn_views::files::ended_well(), "there was none");
    std::fs::write(&session, json!({"clean": false, "path": b}).to_string()).unwrap();
    assert!(!pn_views::files::ended_well());
    std::fs::write(&session, json!({"clean": true, "path": b}).to_string()).unwrap();
    assert!(pn_views::files::ended_well());
    assert!(session.starts_with(r.home.path()));
}
// ---------------------------------------------------------------- history
#[test]
fn the_history_says_who_and_goes_there() {
    let mut r = Rig::film();
    let app = r.sh.s.app.clone();
    call_as(&app, "agent:claude", "marker", json!({"op": "add", "at": "1", "name": "one"}));
    call_as(&app, "agent:other-tool", "marker", json!({"op": "add", "at": "2", "name": "two"}));
    call_as(&app, "cli", "project_settings", json!({"op": "set", "values": {"notes": "x"}}));
    call(&app, "marker", json!({"op": "add", "at": "3", "name": "three"}));
    r.settle();
    r.cmd("panel.history");
    r.settle();
    let hist = app.engine.doc.history();
    let states: Vec<_> = (0..hist.len()).map(|i| app.engine.doc.state(i).unwrap()).collect();
    let row = |r: &Rig, i: usize| r.all(|n| n.addr == format!("step:{i}"))[0].clone();
    let n = hist.len();
    // newest on top, each with who and when
    for i in 1..n {
        let x = row(&r, i);
        assert!(x.rect.y < row(&r, i - 1).rect.y);
        let time = pn_views::files::clock(hist[i].at);
        assert!(x.value.ends_with(&time) && !x.label.is_empty(), "{}", x.value);
    }
    let by: Vec<String> = (0..n).rev().map(|i| row(&r, i).value.split(',').next().unwrap().to_string()).collect();
    assert_eq!(by[..4], ["You", "Command line", "other-tool", "claude"]);
    // agents are told apart without pointing at them
    let seen: Vec<String> = r.all(|x| x.path.contains("history") && x.role == Role::Text && x.path.contains("by")).iter().map(|x| x.label.clone()).collect();
    assert!(seen.contains(&"claude".to_string()) && seen.contains(&"other-tool".to_string()) && !seen.contains(&"You".to_string()), "{seen:?}");
    for i in [1, n - 1, 0, 3, n - 2] {
        let p = row(&r, i).path;
        r.run(&format!("click {p}"));
        assert_eq!(*app.engine.doc.snapshot(), *states[i], "step {i}");
        assert!(row(&r, i).flags.has(Flags::SELECTED));
    }
    // its menu: be there, or take back that one step and keep the others
    r.cmd("edit.redo");
    assert_eq!(app.engine.doc.position().0, n - 1);
    let two = hist.iter().position(|e| e.actor == "agent:other-tool").unwrap();
    let p = row(&r, two).path;
    r.run(&format!("rclick {p}"));
    let menu = r.all(|n| n.role == Role::MenuItem);
    assert_eq!(menu.iter().map(|n| n.label.as_str()).collect::<Vec<_>>(), ["Go to this step", "Take back this step alone", "Show how it is done", "Copy address", "Command palette", "Ask the assistant…"]);
    r.run("click popup/history.take_back");
    let names = |r: &Rig| r.sh.s.seq().unwrap().markers.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&r), ["one", "three"], "{:?}", r.toasts());
    // what is not done cannot be taken back
    let p = row(&r, two).path;
    r.run(&format!("click {}", row(&r, 1).path));
    r.run(&format!("rclick {p}"));
    let back = r.all(|n| n.path.ends_with("history.take_back"))[0].clone();
    assert!(back.flags.has(Flags::UNAVAILABLE) && back.reason == "It is not done at the moment", "{back:?}");
}
// ---------------------------------------------------------------- menus
/// One of every kind: media, bins, tracks with picture, sound and words, a cut, a transition, a gap, a marker, keyframes, nodes, windows, effects.
fn one_of_each() -> Project {
    let mut p = Project { next_id: 5000, name: "Film".into(), ..Default::default() };
    let mut m = MediaItem { id: 7, name: "A001".into(), path: "/no/A001.mov".into(), ..Default::default() };
    m.info.video.push(VideoStream { codec: "hevc".into(), width: 1920, height: 1080, bit_depth: 10, chroma: 420, rate: FrameRate::new(25, 1), frames: 1000, duration: Time::SECOND * 40, ..Default::default() });
    m.info.audio.push(AudioStream { codec: "pcm24".into(), sample_rate: 48000, channels: 2, bit_depth: 24, ..Default::default() });
    m.info.duration = Time::SECOND * 40;
    p.add_media(m);
    let mut w = MediaItem { id: 8, name: "Song".into(), path: "/no/Song.wav".into(), ..Default::default() };
    w.info.audio.push(AudioStream { codec: "pcm24".into(), sample_rate: 48000, channels: 2, bit_depth: 24, ..Default::default() });
    w.info.duration = Time::SECOND * 40;
    p.add_media(w);
    p.stills.push(Still { id: 60, name: "one".into(), image_path: "/no/one.jpg".into(), ..Default::default() });
    p.bins.push(Bin { id: 30, name: "Day 1".into(), ..Default::default() });
    let clip = |id: Id, at: i64, dur: i64| Clip { id, kind: ClipKind::Media, media: 7, name: format!("C{id:03}"), start: Time::SECOND * at, dur: Time::SECOND * dur, src_in: Time::SECOND * 10, ..Default::default() };
    let mut a = clip(11, 0, 4);
    let mut n = Node { id: 401, kind: NodeType::Corrector, inputs: vec![0], ..Default::default() };
    n.windows.push(Window { id: 402, ..Default::default() });
    a.grade = Some(Arc::new(Grade { nodes: vec![n], output: 401, ..Default::default() }));
    a.versions = vec![a.grade.clone().unwrap(), a.grade.clone().unwrap()];
    a.fx = vec![Effect::new(100, "gaussian_blur")];
    // a transition between the first two, a cut behind them, a gap, the last one
    let mut b = clip(12, 4, 4);
    b.head = Some(Transition { kind: "cross_dissolve".into(), dur: Time::SECOND, ..Default::default() });
    let c = clip(13, 8, 4);
    let d = clip(14, 16, 4);
    let mut words = Clip { id: 15, kind: ClipKind::Title, name: "words".into(), dur: Time::SECOND * 3, ..Default::default() };
    words.gen_params.set_text("text", "words");
    let track = |id: Id, kind: TrackKind, v: Vec<Clip>| Arc::new(Track { id, kind, clips: v.into_iter().map(Arc::new).collect(), ..Default::default() });
    let mut q = Sequence {
        id: 900,
        name: "EP01".into(),
        width: 1920,
        height: 1080,
        rate: FrameRate::new(25, 1),
        video: vec![track(901, TrackKind::Video, vec![a, b, c, d])],
        audio: vec![track(902, TrackKind::Audio, vec![Clip { media: 8, ..clip(21, 0, 8) }])],
        subs: vec![track(903, TrackKind::Subtitle, vec![words])],
        ..Default::default()
    };
    q.markers.push(Marker { id: 70, t: Time::SECOND * 14, name: "here".into(), ..Default::default() });
    p.active_sequence = p.add_sequence(q);
    p.add_sequence(Sequence { id: 920, name: "EP02".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), ..Default::default() });
    p
}
/// An entry of an open menu: (command, name, shortcut, reason when it is unavailable, the registry's reason at that moment).
type Entry = (String, String, String, Option<String>, Option<String>);
impl Rig {
    fn each() -> Rig {
        set_thread_lang(Some(Lang::En));
        let home = pn_base::Home::new();
        let sh = Shell::new(App::new(Engine::with(Document::new(one_of_each()))));
        let app = sh.s.app.clone();
        app.engine.looks.library_now(&app.engine.doc.snapshot());
        pn_views::prefs::install(&app);
        *app.ui.write() = Some(sh.host.clone());
        let mut r = Rig { sh, h: Headless::new(WINDOW.0, WINDOW.1, 1.0), dir: std::env::temp_dir().join("pn-app-none"), home };
        r.sh.s.page = Page::Edit;
        r.sh.s.begin_frame();
        r.sh.s.place_playhead(Time::SECOND * 2, false);
        r.settle();
        call(&app, "keyframe", json!({"op": "add", "target": "clip:13", "param": "opacity", "at": "9", "value": 50}));
        r.settle();
        r
    }
    fn path_of(&self, addr: &str, place: &str) -> String {
        let v = self.all(|n| n.addr == addr && n.path.contains(place) && n.rect.w > 0.0);
        v.first().unwrap_or_else(|| panic!("no element {addr} in {place}:\n{}", self.h.dump())).path.clone()
    }
    /// A right press somewhere.
    fn press(&mut self, at: pn_base::Vec2) {
        for e in [Event::MouseMove { pos: at, delta: pn_base::vec2(0.0, 0.0) }, Event::MouseDown { pos: at, button: MouseButton::Right, clicks: 1 }, Event::MouseUp { pos: at, button: MouseButton::Right }] {
            self.h.event(e);
            self.step();
        }
        self.settle();
    }
    /// Everything in the open menu and its submenus; the menu is closed again. `recent`: what stands under Used last.
    fn entries(&mut self) -> (Vec<Entry>, Vec<String>) {
        let items = |r: &Rig| r.all(|n| n.role == Role::MenuItem && n.rect.w > 0.0);
        let of = |r: &Rig, n: &UiNode| -> Option<Entry> {
            let id = n.path.rsplit('/').next().unwrap_or("").to_string();
            // a submenu that stands for a command is called like it
            let cmd = if !n.command.is_empty() { n.command.clone() } else { id.strip_prefix("sub.").filter(|x| registry::CMDS.iter().any(|d| d.id == *x))?.to_string() };
            let now = r.h.ui.cmds.reason(&cmd).map(str::to_string);
            Some((cmd, n.label.clone(), n.shortcut.clone(), n.flags.has(Flags::UNAVAILABLE).then(|| n.reason.clone()), now))
        };
        let top = items(self);
        assert!(!top.is_empty(), "no menu is open:\n{}", self.h.dump());
        let (mut v, mut recent): (Vec<Entry>, Vec<String>) = (top.iter().filter_map(|n| of(self, n)).collect(), vec![]);
        for s in top.iter().filter(|n| n.path.rsplit('/').next().unwrap_or("").starts_with("sub.")) {
            let before: BTreeSet<String> = items(self).iter().map(|n| n.path.clone()).collect();
            self.run(&format!("hover {}\nwait 0.2", s.path));
            let mut new: Vec<UiNode> = items(self).into_iter().filter(|n| !before.contains(&n.path)).collect();
            // a submenu as high as the window scrolls by the wheel (C-13): what it holds further down is seen so
            for _ in 0..12 {
                let Some(last) = new.iter().map(|n| n.rect).reduce(|a, b| if b.b() > a.b() { b } else { a }).filter(|r| r.b() > WINDOW.1 - 24.0 - 16.0 - 30.0) else { break };
                self.h.event(Event::Scroll { pos: pn_base::vec2(last.x + 0.5 * last.w, last.y), delta: pn_base::vec2(0.0, -120.0), precise: true, phase: pn_ui::core::Phase::Changed });
                self.step();
                self.settle();
                let more: Vec<UiNode> = items(self).into_iter().filter(|n| !before.contains(&n.path) && !new.iter().any(|x| x.path == n.path)).collect();
                if more.is_empty() {
                    break;
                }
                new.extend(more);
            }
            if s.path.ends_with("sub.recent") {
                recent = new.iter().map(|n| n.command.clone()).collect()
            } else {
                v.extend(new.iter().filter_map(|n| of(self, n)))
            }
            // the next one opens instead of it
            self.run(&format!("hover {}\nwait 0.2", top[0].path));
        }
        for _ in 0..3 {
            self.run("key escape")
        }
        (v, recent)
    }
    /// The menu of an object holds its verbs in their order and the registry's commands for it, each with the registry's shortcut, and nothing
    /// that it can never do.
    #[track_caller]
    fn check(&mut self, o: &Obj, faults: &mut Vec<String>, seen: &mut BTreeSet<Kind>) {
        seen.insert(o.kind());
        if self.all(|n| n.role == Role::MenuItem && n.rect.w > 0.0).is_empty() {
            return faults.push(format!("{o:?}: no menu; selected {:?}", self.sh.s.sel.iter().collect::<Vec<_>>()));
        }
        let (v, recent) = self.entries();
        let what = format!("{o:?}");
        let mut fault = |t: String| faults.push(format!("{what}: {t}"));
        let verbs: Vec<&str> = v.iter().map(|e| e.0.as_str()).filter(|id| VERBS.contains(id)).collect();
        let order: Vec<&str> = VERBS.iter().copied().filter(|x| verbs.contains(x)).collect();
        if verbs != order {
            fault(format!("verbs {verbs:?}"))
        }
        let frame = ["object.why", "object.address", "app.palette", "assistant.ask", "object.solo"];
        let mut got: Vec<&str> = v.iter().map(|e| e.0.as_str()).filter(|id| !VERBS.contains(id) && !frame.contains(id)).collect();
        got.sort();
        let twice: Vec<&str> = got.windows(2).filter(|w| w[0] == w[1]).map(|w| w[0]).collect();
        if !twice.is_empty() {
            fault(format!("twice: {twice:?}"))
        }
        let got: BTreeSet<&str> = got.into_iter().collect();
        let want: BTreeSet<&str> = kinds::offered(&self.sh.s, o).into_iter().collect();
        if got != want {
            fault(format!("missing {:?}, not of this kind {:?}", want.difference(&got).collect::<Vec<_>>(), got.difference(&want).collect::<Vec<_>>()))
        }
        for e in &v {
            let key = self.h.ui.cmds.shortcut(&e.0).map_or(String::new(), |k| k.label());
            if e.2 != key {
                fault(format!("{} has '{}' for '{key}'", e.0, e.2))
            }
            match &e.3 {
                Some(r) if r.is_empty() => fault(format!("{} is unavailable and does not say why", e.0)),
                // (said here, not by the product: a kind that never has a verb does not show it)
                Some(r) if ["reason.not_for", "reason.files_stay", "reason.own_bin", "reason.delivered", "mixer.one_main", "ui.not_for_param"].iter().any(|k| r.starts_with(pn_ui::i18n::tr(k).text)) && VERBS.contains(&e.0.as_str()) => fault(format!("{} can never be used: {r}", e.0)),
                // verbs are judged by the object, commands by the registry (a submenu that stands for one opens all the same)
                None if VERBS.contains(&e.0.as_str()) || e.2.is_empty() && ["media.rate", "track.display", "window.add"].contains(&e.0.as_str()) => {}
                None if e.4.is_some() => fault(format!("{} looks available: {:?}", e.0, e.4)),
                _ => {}
            }
        }
        if !recent.is_empty() && recent.iter().any(|x| !want.contains(x.as_str())) {
            fault(format!("used last: {recent:?}"))
        }
    }
}
/// UI: menu items equal the registry filter for each object type.
#[test]
fn every_menu_is_the_registrys() {
    let mut r = Rig::each();
    let mut faults = vec![];
    let mut seen: BTreeSet<Kind> = BTreeSet::new();
    let app = r.sh.s.app.clone();
    call(&app, "render", json!({"op": "add", "start": false}));
    r.settle();
    // what has an element of its own on a page: (page, address, where, object)
    let job = r.sh.s.f.p.queue.first().map(|j| j.id).unwrap();
    let on_pages: Vec<(Page, String, &str, Obj)> = vec![
        (Page::Edit, "project".into(), "top/", Obj::Project),
        (Page::Edit, "timeline:900".into(), "top/", Obj::Timeline(900)),
        (Page::Edit, "clip:11".into(), "timeline/tracks", Obj::Clip(11)),
        (Page::Edit, "clip:21".into(), "timeline/tracks", Obj::Clip(21)),
        (Page::Edit, "clip:15".into(), "timeline/tracks", Obj::Clip(15)),
        (Page::Edit, "track:V1".into(), "timeline", Obj::Track(901)),
        (Page::Edit, "track:A1".into(), "timeline", Obj::Track(902)),
        (Page::Edit, "marker:70".into(), "timeline", Obj::Marker(70)),
        (Page::Color, "clip:12".into(), "shots", Obj::Clip(12)),
        (Page::Color, "node:11/1".into(), "nodes/graph", Obj::Node(11, 401)),
        (Page::Audio, "track:A1".into(), "mixer", Obj::Track(902)),
        (Page::Audio, "master".into(), "mixer", Obj::Bus(0)),
        (Page::Deliver, format!("job:{job}"), "queue", Obj::Job(job)),
    ];
    for (page, addr, place, o) in on_pages {
        if r.sh.s.page != page {
            r.cmd(&format!("page.{}", page.id()));
            r.settle();
        }
        if matches!(o, Obj::Node(..)) {
            r.sh.s.click(Obj::Clip(11), None);
            r.settle();
        }
        match r.all(|n| n.addr == addr && n.path.contains(place) && n.rect.w > 0.0).first().map(|n| n.path.clone()) {
            Some(path) => {
                r.run(&format!("rclick {path}"));
                r.check(&o, &mut faults, &mut seen);
            }
            None => faults.push(format!("{addr}: not in {place}: {:?}", r.all(|n| n.addr.starts_with(addr.split(':').next().unwrap())).iter().map(|n| format!("{} {}", n.path, n.addr)).collect::<Vec<_>>())),
        }
    }
    r.cmd("page.edit");
    // cards of the pool go by their names
    for (name, o) in [("A001", Obj::Media(7)), ("Song", Obj::Media(8)), ("EP01", Obj::Timeline(900)), ("EP02", Obj::Timeline(920)), ("Day 1", Obj::Bin(30))] {
        let path = r.all(|n| n.path.contains("browser/pool/grid") && n.path.ends_with(&format!("/{name}")))[0].path.clone();
        r.run(&format!("rclick {path}"));
        r.check(&o, &mut faults, &mut seen);
    }
    // a bin that Pounce fills, the header of a track beside its switches
    let path = r.all(|n| n.path.contains("browser/pool/bins") && n.label == "Offline")[0].path.clone();
    r.run(&format!("rclick {path}"));
    r.check(&Obj::Bin(pn_views::browser::catalog::smart::OFFLINE), &mut faults, &mut seen);
    let head = r.all(|n| n.addr == "track:S1")[0].rect;
    r.press(pn_base::vec2(head.r() - 20.0, head.cy()));
    r.check(&Obj::Track(903), &mut faults, &mut seen);
    // what is a place on the timeline
    r.sh.s.click(Obj::Clip(14), None);
    r.settle();
    let rect = |r: &Rig, id: Id| r.all(|n| n.path.ends_with(&format!("timeline/tracks/clip.{id}")))[0].rect;
    let (b, c, d) = (rect(&r, 12), rect(&r, 13), rect(&r, 14));
    r.press(pn_base::vec2(b.r() + 1.0, b.cy()));
    let at = r.sh.s.sel.lead.clone();
    assert!(matches!(at, Some(Obj::Cut(..))), "{at:?}");
    r.check(&at.unwrap(), &mut faults, &mut seen);
    r.press(pn_base::vec2((c.r() + d.x) * 0.5, c.cy()));
    let at = r.sh.s.sel.lead.clone();
    if matches!(at, Some(Obj::Gap(..))) {
        r.check(&at.unwrap(), &mut faults, &mut seen);
    } else {
        faults.push(format!("a gap: {at:?}"))
    }
    r.press(pn_base::vec2(b.x + 4.0, b.b() - 4.0));
    let at = r.sh.s.sel.lead.clone();
    match at {
        Some(o @ Obj::Transition(..)) => r.check(&o, &mut faults, &mut seen),
        o => faults.push(format!("a transition: {o:?}")),
    }
    // keyframes in their editor
    r.sh.s.click(Obj::Clip(13), None);
    r.cmd("panel.keyframes");
    r.settle();
    let key = r.all(|n| n.role == Role::Key && n.path.contains("keyframes/body/keys/rows/clip:13.opacity@"));
    match key.first().cloned() {
        Some(k) => {
            r.run(&format!("rclick {}", k.path));
            let o = r.sh.s.sub.lead.clone().or_else(|| r.sh.s.sub.iter().last().cloned()).unwrap_or(Obj::App);
            r.check(&o, &mut faults, &mut seen);
        }
        None => faults.push("no keyframe in the editor".into()),
    }
    // parts: an effect in the Inspector, a preset of one, a window, a still, a version, a band of the equaliser, a bus, a file on disk
    let mut part = |r: &mut Rig, what: &str, find: &dyn Fn(&UiNode) -> bool, o: &dyn Fn(&Rig) -> Option<Obj>| match r.all(find).first().map(|n| n.path.clone()) {
        Some(path) => {
            r.run(&format!("rclick {path}"));
            match o(r) {
                Some(o) => r.check(&o, &mut faults, &mut seen),
                None => faults.push(format!("{what}: {:?} {:?}", r.sh.s.sel.lead, r.sh.s.sub.lead)),
            }
        }
        None => faults.push(format!("{what} is nowhere:\n{}", r.h.dump())),
    };
    let sub = |r: &Rig| r.sh.s.sub.lead.clone().or_else(|| r.sh.s.sub.iter().last().cloned());
    r.run("click edit/browser/tabs/effects");
    part(&mut r, "preset", &|n| n.addr == "fx:gaussian_blur" && n.role == Role::Row, &|_| Some(Obj::Preset("fx:gaussian_blur".into())));
    r.sh.s.click(Obj::Clip(11), None);
    r.cmd("panel.inspector");
    r.sh.s.set_sub(Obj::Fx(11, 100));
    r.run("wait 0.8");
    part(&mut r, "effect", &|n| n.addr == "fx:100" && n.role == Role::Group, &|_| Some(Obj::Fx(11, 100)));
    r.cmd("page.color");
    r.sh.s.click(Obj::Clip(11), None);
    r.settle();
    r.run("click color/secondary/tabs/windows");
    part(&mut r, "window", &|n| n.path.contains("windows/list") && n.role == Role::Row, &|r| sub(r).filter(|o| matches!(o, Obj::Window(..))));
    r.cmd("still.show");
    part(&mut r, "still", &|n| n.path.contains("looks/0/cards") && n.role == Role::GridItem, &|r| r.sh.s.sel.lead.clone().filter(|o| matches!(o, Obj::Still(_))));
    r.sh.s.click(Obj::Clip(11), None);
    r.run("click color/secondary/looks/gallery.view/versions");
    part(&mut r, "version", &|n| n.path.contains("looks/2/cards") && n.role == Role::GridItem, &|r| sub(r).filter(|o| matches!(o, Obj::Version(..))));
    r.cmd("page.audio");
    r.cmd("bus.add");
    let bus = r.sh.s.seq().unwrap().buses.first().map(|b| b.id).unwrap();
    part(&mut r, "bus", &|n| n.addr == format!("bus:{bus}") && n.path.contains("mixer"), &|_| Some(Obj::Bus(bus)));
    r.sh.s.click(Obj::Track(902), None);
    r.run("click audio/mixer/scroll/strip.A1/eq\nwait 1");
    part(&mut r, "band", &|n| n.addr == "track:A1.eq[2]" && n.role == Role::Key, &|r| sub(r).filter(|o| matches!(o, Obj::Point(..))));
    let dir = std::env::temp_dir().join(format!("pn-places-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    std::fs::write(dir.join("a.dpx"), b"x").unwrap();
    r.sh.s.media.folder = dir.clone();
    r.cmd("page.media");
    r.until("the file", |r| r.all(|n| n.role == Role::GridItem && n.label == "a.dpx").len() == 1);
    // it is none that can be read: that is known a moment later, and it can be pressed all the same
    let file: std::sync::Arc<str> = dir.join("a.dpx").to_string_lossy().into();
    let at = r.sh.s.app.engine.files.list(&dir.to_string_lossy(), false).unwrap().entries[0].mark;
    r.until("what is known of it", |r| r.sh.s.app.engine.files.known_info(&file, at).is_some_and(|i| i.0.is_err()));
    r.settle();
    part(&mut r, "file", &|n| n.role == Role::GridItem && n.label == "a.dpx", &|_| Some(Obj::File(dir.join("a.dpx").to_string_lossy().into())));
    std::fs::remove_dir_all(&dir).unwrap();
    // a LUT, the application, a parameter, a step
    r.cmd("page.color");
    r.sh.s.click(Obj::Clip(11), None);
    r.cmd("still.show");
    r.run("click color/secondary/looks/view/luts");
    r.until("a LUT", |r| r.all(|n| n.path.contains("color/secondary/looks") && n.addr.starts_with("lut:")).len() > 1);
    part(&mut r, "LUT", &|n| n.path.contains("color/secondary/looks") && n.addr.starts_with("lut:"), &|r| r.sh.s.sel.lead.clone().filter(|o| matches!(o, Obj::Lut(_))));
    r.cmd("page.edit");
    part(&mut r, "application", &|n| n.path == "top/app", &|_| Some(Obj::App));
    r.sh.s.click(Obj::Clip(12), None);
    r.settle();
    part(&mut r, "parameter", &|n| n.addr == "clip:12.opacity" && n.role == Role::Group, &|r| sub(r).filter(|o| matches!(o, Obj::Param(_))));
    r.cmd("panel.history");
    part(&mut r, "step", &|n| n.addr == "step:1", &|_| Some(Obj::Step(1)));
    // every kind of object has been pressed
    let all: BTreeSet<Kind> = Kind::ALL.into();
    if seen != all {
        faults.push(format!("not pressed: {:?}", all.difference(&seen).collect::<Vec<_>>()))
    }
    assert!(faults.is_empty(), "{} faults:\n{}", faults.len(), faults.join("\n"));
}
/// UI: the same of clips on a timeline of both eyes, whose menus have one row more (Align eyes): a submenu that is as high as the window is
/// scrolled to its last row (C-13), as a person scrolls it.
#[test]
fn every_menu_of_a_clip_is_the_registrys_with_both_eyes() {
    let mut r = Rig::each();
    let app = r.sh.s.app.clone();
    call(&app, "timeline", json!({"op": "settings", "values": {"stereo": true}}));
    r.settle();
    let (mut faults, mut seen) = (vec![], BTreeSet::new());
    for (page, id, place) in [(Page::Edit, 11, "timeline/tracks"), (Page::Edit, 12, "timeline/tracks"), (Page::Edit, 21, "timeline/tracks"), (Page::Edit, 15, "timeline/tracks"), (Page::Color, 12, "shots")] {
        if r.sh.s.page != page {
            r.cmd(&format!("page.{}", page.id()));
            r.settle();
        }
        let p = r.path_of(&format!("clip:{id}"), place);
        r.run(&format!("rclick {p}"));
        r.check(&Obj::Clip(id), &mut faults, &mut seen);
    }
    assert!(faults.is_empty(), "{} faults:\n{}", faults.len(), faults.join("\n"));
}
/// Align eyes stands in the menu of a clip where its timeline has both eyes (as agents see it too), and in no other: a timeline of one picture
/// has no eyes to align.
#[test]
fn eyes_are_aligned_where_there_are_two() {
    let mut r = Rig::each();
    let offered = |r: &mut Rig| -> bool {
        let o = r.called("ui_control", json!({"op": "menu", "objects": ["clip:11"]})).unwrap();
        o["menus"][0]["commands"].as_array().unwrap().iter().any(|c| c["id"] == "clip.alignEyes")
    };
    assert!(!offered(&mut r));
    let app = r.sh.s.app.clone();
    call(&app, "timeline", json!({"op": "settings", "values": {"stereo": true}}));
    r.settle();
    assert!(offered(&mut r));
    let p = r.path_of("clip:11", "timeline/tracks");
    r.run(&format!("rclick {p}"));
    let (v, _) = r.entries();
    assert!(v.iter().any(|e| e.0 == "clip.alignEyes"), "{:?}", v.iter().map(|e| &e.0).collect::<Vec<_>>());
}
/// A menu that is open under a held button goes away with Escape, with what was opened from it, and letting go runs nothing (macOS, G-26); letting go
/// without it runs what is under the pointer.
#[test]
fn escape_takes_back_a_menu_under_a_held_button() {
    use pn_base::{Vec2, vec2};
    use pn_ui::prelude::{Key, Mods};
    let mut r = Rig::each();
    let items = |r: &Rig| r.all(|n| n.role == Role::MenuItem && n.rect.w > 0.0);
    let send = |r: &mut Rig, e: Event| {
        r.h.event(e);
        r.step();
    };
    let go = |r: &mut Rig, to: Vec2| {
        let from = r.h.ui.input.mouse;
        for k in 1..=4 {
            let pos = from + (to - from) * (k as f32 / 4.0);
            r.h.event(Event::MouseMove { pos, delta: (to - from) * 0.25 });
            r.step();
        }
    };
    // where the menu of a clip, of a gap and of a track is opened, by hand
    let rect = |r: &Rig, id: Id| r.all(|n| n.path.ends_with(&format!("timeline/tracks/clip.{id}")))[0].rect;
    let (c, d) = (rect(&r, 13), rect(&r, 14));
    let head = r.all(|n| n.addr == "track:S1")[0].rect;
    let places = [("a clip", vec2(c.cx(), c.b() - 6.0)), ("a gap", vec2((c.r() + d.x) * 0.5, c.cy())), ("a track", vec2(head.r() - 20.0, head.cy()))];
    let (mut tried, mut ran, mut bad) = (0, 0, vec![]);
    for (button, mods) in [(MouseButton::Right, Mods::NONE), (MouseButton::Left, Mods::CTRL)] {
        for (what, at) in places {
            let down = |r: &mut Rig| {
                go(r, at);
                send(r, Event::Mods(mods));
                send(r, Event::MouseDown { pos: at, button, clicks: 1 });
                r.settle();
            };
            let up = |r: &mut Rig| {
                let pos = r.h.ui.input.mouse;
                send(r, Event::MouseUp { pos, button });
                send(r, Event::Mods(Mods::NONE));
                r.settle();
            };
            down(&mut r);
            // what can be run and opens nothing by itself
            let list: Vec<UiNode> = items(&r)
                .into_iter()
                .filter(|n| !n.flags.has(Flags::UNAVAILABLE) && !n.path.rsplit('/').next().unwrap_or("").starts_with("sub."))
                .collect();
            let subs: Vec<UiNode> = items(&r).into_iter().filter(|n| n.path.rsplit('/').next().unwrap_or("").starts_with("sub.")).collect();
            assert!(list.len() >= 3, "{what}: {:?}", list.iter().map(|n| &n.path).collect::<Vec<_>>());
            send(&mut r, Event::Key { key: Key::Escape, mods, repeat: false });
            up(&mut r);
            assert!(items(&r).is_empty(), "{what}: it stays after Escape");
            for n in &list {
                let before = r.sh.s.app.project();
                down(&mut r);
                go(&mut r, vec2(n.rect.cx(), n.rect.cy()));
                send(&mut r, Event::Key { key: Key::Escape, mods, repeat: false });
                send(&mut r, Event::KeyUp { key: Key::Escape, mods });
                r.settle();
                if !items(&r).is_empty() {
                    bad.push(format!("{what} {button:?}: the menu stays over {}", n.path))
                }
                up(&mut r);
                if *r.sh.s.app.project() != *before {
                    bad.push(format!("{what} {button:?}: {} was run", n.path));
                    r.sh.s.app.engine.doc.undo();
                }
                if !items(&r).is_empty() {
                    bad.push(format!("{what} {button:?}: a menu is open after {}", n.path));
                    r.run("key escape");
                }
                tried += 1;
            }
            // from a submenu: all of it
            if let Some(s) = subs.first() {
                down(&mut r);
                go(&mut r, vec2(s.rect.cx(), s.rect.cy()));
                r.run("wait 0.3");
                let open = items(&r).len();
                send(&mut r, Event::Key { key: Key::Escape, mods, repeat: false });
                r.settle();
                if !items(&r).is_empty() || open == 0 {
                    bad.push(format!("{what} {button:?}: {} of {open} rows are left of a submenu", items(&r).len()))
                }
                up(&mut r);
            }
            // letting go without it runs: a command that changes the project
            if let Some(n) = list.iter().find(|n| ["marker.add", "object.enable", "object.duplicate", "gap.mark"].iter().any(|c| n.command == *c)) {
                let before = r.sh.s.app.project();
                down(&mut r);
                go(&mut r, vec2(n.rect.cx(), n.rect.cy()));
                up(&mut r);
                if *r.sh.s.app.project() != *before {
                    ran += 1;
                    r.sh.s.app.engine.doc.undo();
                    r.settle();
                }
            }
        }
    }
    println!("{tried} items, {ran} run when let go");
    assert!(bad.is_empty(), "{} of {tried}:\n{}", bad.len(), bad.join("\n"));
    assert!(tried >= 20 && ran >= 2, "{tried} {ran}");
}
/// What was used on a kind stands in the menu of every object of it, newest first, and nowhere else.
#[test]
fn menus_remember_what_was_used() {
    let mut r = Rig::each();
    let open = |r: &mut Rig, addr: &str| {
        let p = r.path_of(addr, "timeline");
        r.run(&format!("rclick {p}"));
        r.entries().1
    };
    assert!(open(&mut r, "clip:11").is_empty());
    let p = r.path_of("clip:11", "timeline/tracks");
    r.run(&format!("click {p}"));
    for id in ["clip.flipH", "grade.auto", "clip.flipV", "clip.flipH", "page.color", "page.edit", "marker.add", "toggle.snap"] {
        r.cmd(id);
    }
    assert_eq!(open(&mut r, "clip:12"), ["clip.flipH", "clip.flipV", "grade.auto"], "another clip, newest first, each once; not what acts on the window or the time");
    // not for the one that cannot
    assert!(open(&mut r, "clip:21").is_empty());
    assert!(open(&mut r, "track:V1").is_empty());
    // one press does it again
    let p = r.path_of("clip:12", "timeline/tracks");
    r.run(&format!("rclick {p}"));
    let sub = r.all(|n| n.path.ends_with("sub.recent"))[0].path.clone();
    r.run(&format!("hover {sub}\nwait 0.2"));
    let again = r.all(|n| n.role == Role::MenuItem && n.command == "clip.flipV").into_iter().last().unwrap().path;
    let flips = |r: &Rig| serde_json::to_string(&**r.sh.s.clip_ref(12).unwrap()).unwrap();
    let before = flips(&r);
    r.run(&format!("click {again}"));
    assert_ne!(flips(&r), before);
    assert_eq!(open(&mut r, "clip:11")[0], "clip.flipV");
    // agents see the same list
    let o = r.called("ui_control", json!({"op": "menu", "objects": ["clip:11", "clip:21"]})).unwrap();
    let m = o["menus"].as_array().unwrap();
    assert_eq!(m[0]["recent"][0], "clip.flipV");
    for (x, id) in m.iter().zip([11, 21]) {
        let ids: Vec<&str> = x["commands"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap()).collect();
        assert_eq!(ids, kinds::offered(&r.sh.s, &Obj::Clip(id)));
    }
    let split = m[0]["commands"].as_array().unwrap().iter().find(|c| c["id"] == "cut.split").unwrap().clone();
    assert!(split["shortcut"].as_str().is_some_and(|k| !k.is_empty()) && split["name_zh"].as_str().is_some_and(|n| !n.is_ascii()), "{split}");
    r.called("ui_control", json!({"op": "select", "objects": ["track:V1"]})).unwrap();
    let o = r.called("ui_control", json!({"op": "menu"})).unwrap();
    assert_eq!((o["menus"][0]["object"].as_str(), o["menus"][0]["selected"].as_bool()), (Some("track:V1"), Some(true)), "{o}");
    assert!(r.called("ui_control", json!({"op": "menu", "objects": ["clip:99999"]})).unwrap_err().contains("clip:99999"));
}
