//! core-scale, "lazy timeline loading", in the program as it runs: the window's interface with all that the program starts beside it (its server, the keeper
//! of unsaved work, what follows the document, the diagnostics of the first pass), without a display. All other tests and measures use the application
//! alone, where nobody listens who goes through every timeline. Here a film is opened and used for minutes, and the timelines that nobody uses stay unread.
use crate::gui;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_mcp::TestClient;
use pn_mcp::testing::Setup;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_ui::shell::{App as _, AppEvent};
use pn_views::{PAGES, Page, Shell};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// A folder of a test's own, gone with it.
pub(crate) struct Dir(pub PathBuf);
impl Dir {
    pub fn new(name: &str) -> Dir {
        static N: AtomicU32 = AtomicU32::new(0);
        let d = std::env::temp_dir().join(format!("pounce-unread-{name}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
/// A film as they grow: `n` timelines of media that are on the disk, their sound and titles, with markers, grades, effects and fades, the one that is worked on
/// last. Nothing in one of them has to do with another.
pub(crate) fn film(at: &Path, name: &str, n: usize) -> PathBuf {
    let r = FrameRate::new(25, 1);
    let mut p = Project::for_new();
    let media: Vec<Id> = (0..12)
        .map(|i| {
            let f = at.join(format!("{name} {i}.wav"));
            let tone: Vec<f32> = (0..96_000).map(|k| ((k + i * 7) as f32 * 0.05).sin() * 0.2).collect();
            pn_audio::offline::write_wav(&f, 48_000, 1, 16, &tone).unwrap();
            let md = std::fs::metadata(&f).unwrap();
            use std::os::unix::fs::MetadataExt;
            let a = AudioStream { codec: "pcm_s16le".into(), sample_rate: 48000, channels: 1, duration: r.from_frame(50), ..Default::default() };
            let info = MediaInfo { container: "wav".into(), duration: r.from_frame(50), audio: vec![a], file_size: md.len(), mtime_ns: md.mtime() * 1_000_000_000 + md.mtime_nsec(), ..Default::default() };
            p.add_media(MediaItem { name: format!("{name} {i}.wav"), path: f.to_string_lossy().into_owned(), info, ..Default::default() })
        })
        .collect();
    for t in 0..n {
        let (mut v, mut a) = (vec![], vec![]);
        for i in 0..10i64 {
            let mut c = Clip { id: p.new_id(), kind: ClipKind::Title, name: format!("title {i}"), start: r.from_frame(50 * i), dur: r.from_frame(50), ..Default::default() };
            c.gen_params.set_text("text", &format!("{name} {t}.{i}"));
            c.fade_in = r.from_frame(5);
            if i % 3 == 0 {
                c.fx.push(Effect::new(p.new_id(), "sharpen"))
            }
            if i % 4 == 0 {
                c.grade = Some(Arc::new(Grade { nodes: vec![Node { id: p.new_id(), ..Default::default() }], ..Default::default() }))
            }
            v.push(Arc::new(c));
            a.push(Arc::new(Clip { id: p.new_id(), media: media[(t + i as usize) % media.len()], name: format!("sound {i}"), start: r.from_frame(50 * i), dur: r.from_frame(50), ..Default::default() }));
        }
        let mut track = |kind, clips| Arc::new(Track { id: p.new_id(), kind, clips, ..Default::default() });
        let (video, audio) = (vec![track(TrackKind::Video, v), track(TrackKind::Video, vec![])], vec![track(TrackKind::Audio, a)]);
        let markers = vec![Marker { id: p.new_id(), t: r.from_frame(30), name: "here".into(), ..Default::default() }];
        p.active_sequence = p.add_sequence(Sequence { name: format!("{name} {t}"), rate: r, width: 320, height: 180, video, audio, markers, ..Default::default() });
    }
    let f = at.join(format!("{name}.pounce"));
    Document::new(p).save(Some(&f)).unwrap();
    f
}
fn by(actor: &str) -> Ctx<'_> {
    Ctx { actor, ..Ctx::none() }
}
/// The window's program.
struct Program {
    sh: Shell,
    h: Headless,
    app: Arc<App>,
    home: Option<Home>,
}
impl Drop for Program {
    fn drop(&mut self) {
        self.app.engine.shutdown(false)
    }
}
impl Program {
    fn start(home: Home) -> Program {
        set_thread_lang(Some(Lang::En));
        let app = App::new(pn_engine::Engine::new());
        // (as `pounce` starts it: `gui::run`)
        let sh = gui::shell(&app);
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        Program { sh, h, app, home: Some(home) }
    }
    /// It is quit, and started again.
    fn again(mut self) -> Program {
        self.goes_on(2);
        self.event(AppEvent::WillQuit);
        self.app.engine.shutdown(true);
        let home = self.home.take().unwrap();
        drop(self);
        Program::start(home)
    }
    /// The hands rest: what is kept of the last edit is written (a quarter of a second after it).
    fn rests(&mut self) {
        let end = Instant::now() + Duration::from_millis(600);
        while Instant::now() < end {
            self.steps(1, 0.02);
            std::thread::sleep(Duration::from_millis(10))
        }
    }
    fn steps(&mut self, n: usize, dt: f32) {
        let Program { sh, h, .. } = self;
        for _ in 0..n {
            h.step(dt, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    /// So much time for the window, and moments for what works beside it.
    fn goes_on(&mut self, seconds: usize) {
        for _ in 0..seconds {
            self.steps(4, 0.25);
            std::thread::sleep(Duration::from_millis(2));
        }
        // (what is asked of the window from outside of its passes)
        let _ = (self.sh.menus(), self.sh.menu_key());
    }
    fn event(&mut self, e: AppEvent) {
        let Program { sh, h, .. } = self;
        sh.event(e, &mut h.ui);
        self.steps(2, 0.02)
    }
    /// File > Open, or a press on the file in the Finder.
    fn opens(&mut self, f: &Path) {
        self.event(AppEvent::OpenFiles(vec![f.into()]));
        let end = Instant::now() + Duration::from_secs(60);
        while !self.app.project().path.ends_with(f.file_name().unwrap().to_str().unwrap()) {
            assert!(Instant::now() < end, "{} is not open", f.display());
            self.steps(1, 0.02);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn person(&mut self, tool: &str, a: Value) -> Value {
        let o = self.app.call(&by("person"), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        self.steps(3, 0.05);
        o
    }
    /// A call over the server that the window has, as a program on this Mac makes it.
    fn agent(&mut self, c: &TestClient, tool: &str, a: Value) -> Value {
        let w = c.call_start(tool, a.clone());
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            self.steps(1, 0.05);
            if let Some(r) = w.wait(Duration::from_millis(5)) {
                let o = r.unwrap_or_else(|e| panic!("{tool} {a}: {}", e.message));
                assert!(o["isError"] != true, "{tool} {a}: {o}");
                return o["structuredContent"].clone();
            }
            assert!(Instant::now() < end, "{tool} {a}: no answer")
        }
    }
    /// The timelines that are read, by their names.
    fn read(&self) -> Vec<String> {
        let p = self.app.project();
        p.sequences.glances().filter(|g| p.sequences.is_read(&g.id)).map(|g| g.name).collect()
    }
}
/// What a person and an agent do all day in the timeline that is open, and the bins.
fn edits(p: &Project) -> Vec<(&'static str, Value)> {
    let s = p.active().unwrap();
    let (v, a) = (|i: usize| format!("clip:{}", s.video[0].clips[i].id), |i: usize| format!("clip:{}", s.audio[0].clips[i].id));
    let m = |i: usize| format!("media:{}", p.media.keys().nth(i).unwrap());
    let inside = |i: usize| { let c = &s.video[0].clips[i]; format!("{}f", s.rate.to_frame_round(c.start + c.dur / 2)) };
    vec![
        ("marker", json!({"op": "add", "at": "3s", "name": "m"})),
        ("param_set", json!({"target": v(1), "values": {"opacity": 50}})),
        ("param_set", json!({"target": a(1), "values": {"volume": -3}})),
        ("keyframe", json!({"op": "add", "target": v(2), "param": "opacity", "at": inside(2), "value": 50})),
        ("edit", json!({"op": "split", "clips": [v(3)], "at": inside(3)})),
        ("edit", json!({"op": "delete", "clips": [v(9)]})),
        ("trim", json!({"op": "ripple", "clip": v(4), "edge": "tail", "delta": "-2f"})),
        ("fx", json!({"op": "add", "clips": [v(5)], "type": "sharpen"})),
        ("grade", json!({"op": "cdl_set", "clips": [v(6)], "sat": 1.2})),
        ("title", json!({"op": "add", "text": "New", "at": "1s", "dur": "1s", "track": "V2"})),
        ("place", json!({"source": {"media": m(3)}, "mode": "append"})),
        ("media_set", json!({"op": "set", "ids": [m(7)], "values": {"rating": 4}})),
        ("timeline", json!({"op": "create", "name": "Trailer", "rate": "25", "size": [320, 180]})),
        ("history", json!({"op": "undo"})),
        ("history", json!({"op": "redo"})),
        ("history", json!({"op": "undo"})),
    ]
}
/// How many lines the record of the steps of the open film has (`pn_commands::steps`).
fn steps_of(w: &Program) -> Option<usize> {
    let home = w.home.as_ref()?.path().to_path_buf();
    let mut dirs = vec![home];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let f = e.path();
            if f.is_dir() {
                dirs.push(f)
            } else if f.file_name().is_some_and(|n| n == "steps") {
                return Some(std::fs::read_to_string(f).ok()?.lines().count());
            }
        }
    }
    None
}
/// Start, a film opened, five minutes without a hand on it, every page, a day's edits of a person and of a program that is connected, saved, another film
/// opened beside it and the first one again, the program quit and started with the film and its steps: what nobody looked into is not read.
#[test]
fn timelines_stay_unread_while_the_program_runs() {
    let d = Dir::new("runs");
    let mut w = Program::start(Home::new());
    w.goes_on(3);
    let (one, two) = (film(&d.0, "Film", 30), film(&d.0, "Other", 20));
    w.opens(&one);
    assert_eq!((w.app.project().sequences.len(), w.read()), (30, vec!["Film 29".to_string()]), "opened");
    w.goes_on(300);
    assert_eq!(w.read(), ["Film 29"], "after five minutes");
    for p in PAGES {
        w.sh.s.page = p;
        w.goes_on(5);
        assert_eq!(w.read(), ["Film 29"], "on the page {}", p.id());
    }
    w.sh.s.page = Page::Edit;
    for e in [AppEvent::Active(false), AppEvent::Active(true), AppEvent::WillSleep, AppEvent::Woke] {
        w.event(e);
        w.goes_on(2)
    }
    assert_eq!(w.read(), ["Film 29"], "away and back, asleep and awake");
    let p = w.app.project();
    for (tool, a) in edits(&p) {
        w.person(tool, a.clone());
        assert_eq!(p.sequences.unread(), 29, "a person: {tool} {a}");
        if tool != "history" {
            w.rests();
            assert_eq!(p.sequences.unread(), 29, "a moment after it: {tool} {a}");
        }
    }
    assert!(steps_of(&w).is_some_and(|n| n > 5), "the steps of the film are kept on the disk");
    // another program on this Mac, by the door that the window has open
    let c = TestClient::unix(&pn_mcp::socket_path(), Setup::legacy()).expect("the window listens");
    c.request("resources/subscribe", json!({"uri": format!("pounce://timeline/{}", p.active_sequence)})).unwrap();
    let list = c.request("resources/list", json!({})).unwrap();
    assert!(list["resources"].as_array().unwrap().iter().filter(|r| r["uri"].as_str().unwrap().starts_with("pounce://timeline/")).count() == 30, "{list}");
    // what it asks first, and what a client reads by itself
    for (tool, a) in [("app_info", json!({})), ("project_get", json!({})), ("timeline_get", json!({})), ("media_get", json!({}))] {
        w.agent(&c, tool, a);
    }
    w.agent(&c, "command_run", json!({"id": "collab", "args": {"op": "follow", "after": 0}}));
    for uri in ["pounce://project", "pounce://events", "pounce://guide"] {
        c.request("resources/read", json!({"uri": uri})).unwrap_or_else(|e| panic!("{uri}: {}", e.message));
    }
    assert_eq!(w.read(), ["Film 29"], "what an agent asks first");
    let p = w.app.project();
    // (it holds one clip for itself: every edit is looked at for that)
    w.agent(&c, "command_run", json!({"id": "collab", "args": {"op": "lease", "objects": [format!("clip:{}", p.active().unwrap().video[0].clips[0].id)]}}));
    for (tool, a) in edits(&p) {
        match pn_commands::find(tool).unwrap().core {
            true => w.agent(&c, tool, a.clone()),
            false => w.agent(&c, "command_run", json!({"id": tool, "args": a})),
        };
        assert_eq!(p.sequences.unread(), 29, "an agent: {tool} {a}");
    }
    w.rests();
    assert_eq!(p.sequences.unread(), 29, "a moment after the agent's edits");
    let says = w.agent(&c, "command_run", json!({"id": "perf_stats", "args": {"scope": "project"}}));
    assert_eq!((&says["timelines"], &says["read_later"], &says["read"]), (&json!(30), &json!(29), &json!(1)), "{says}");
    w.goes_on(20);
    w.person("project", json!({"op": "save"}));
    w.goes_on(5);
    assert_eq!(w.read(), ["Film 29"], "saved");
    w.opens(&two);
    w.goes_on(20);
    assert_eq!((w.app.project().sequences.len(), w.read()), (20, vec!["Other 19".to_string()]), "another film");
    w.opens(&one);
    w.goes_on(20);
    assert_eq!((w.app.project().sequences.len(), w.read()), (30, vec!["Film 29".to_string()]), "the first one again");
    // the next day: the film is opened with the steps of the day before, some are taken back and done again
    let mut w = w.again();
    w.opens(&one);
    w.goes_on(5);
    w.rests();
    let n = w.app.engine.doc.history().len();
    assert!(n > 5, "{n} steps came back");
    assert_eq!(w.read(), ["Film 29"], "opened with its steps");
    for op in ["undo", "undo", "redo"] {
        w.person("history", json!({"op": op}));
        w.rests();
    }
    assert_eq!(w.read(), ["Film 29"], "steps of the day before undone and done again");
    // (one that is used is read, and only that one)
    let other = *w.app.project().sequences.all_keys().nth(4).unwrap();
    w.person("timeline", json!({"op": "activate", "timeline": format!("timeline:{other}")}));
    w.goes_on(3);
    assert_eq!(w.read(), ["Film 4", "Film 29"], "another timeline is opened");
}
