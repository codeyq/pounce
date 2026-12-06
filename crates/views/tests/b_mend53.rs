//! b-mend53: what the queue of the window says of renders, in its own language: why untouched pictures were encoded although the job copies what is untouched
//! (out-smart-copy), and that a render goes on while somebody plays or records (play-background-tasks). No encoder, no device: playing is what the engine is
//! told of the front, and the reasons of a copy are the state of a job.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::background::Why;
use pn_engine::export::JobStatus;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Rig {
    sh: Shell,
    h: Headless,
    _home: pn_base::Home,
}
fn call(app: &App, tool: &str, a: Value) -> Value {
    app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json
}
impl Rig {
    /// A timeline of ten seconds, on Deliver.
    fn new() -> Rig {
        set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let mut p = Project { next_id: 1000, ..Default::default() };
        let v = Track { id: 5, clips: vec![Arc::new(Clip { id: 51, kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND * 10, ..Default::default() })], ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { name: "Trip".into(), width: 64, height: 36, rate: FrameRate::new(25, 1), video: vec![Arc::new(v)], ..Default::default() });
        let sh = Shell::new(App::new(Engine::with(Document::new(p))));
        let mut r = Rig { sh, h: Headless::new(1728.0, 1117.0, 1.0), _home };
        r.sh.s.page = Page::Deliver;
        r.settle();
        r
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..4 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(Duration::from_millis(4));
        }
        h.settle(1.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
}
fn folder(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("pn-bm53-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}
#[track_caller]
fn until(what: &str, f: &dyn Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(30), "{what}: not within 30 s");
        std::thread::sleep(Duration::from_millis(10))
    }
}

/// A job that copies what is untouched and has encoded some of it says why on its card, in the window's language (it said it in English).
#[test]
fn why_pictures_were_not_copied_is_said_in_the_windows_language() {
    let mut r = Rig::new();
    let dir = folder("copy");
    call(&r.sh.s.app, "render", json!({"op": "set", "job": "job:0", "preset": "h264_1080", "values": {"location": dir}}));
    let id = call(&r.sh.s.app, "render", json!({"op": "add", "start": false}))["job"].as_str().unwrap()[4..].parse::<Id>().unwrap();
    let why = "not taken over: 0.mp4: frames 0 to 34 begin with an I picture that is no IDR, and a stream of H.264 begins only with an IDR";
    let other = "not taken over: the timeline has a grade";
    let done = JobStatus { id, state: JobState::Done, path: dir.join("Trip.mp4").to_string_lossy().into(), copied_frames: 30, warnings: vec![why.into(), other.into()], ..Default::default() };
    r.sh.s.jobs.inject.insert(id, done);
    let mut seen = vec![];
    for l in [Lang::Zh, Lang::En] {
        set_thread_lang(Some(l));
        r.settle();
        seen.push(r.h.dump());
    }
    set_thread_lang(None);
    let (zh, en) = (&seen[0], &seen[1]);
    assert!(zh.contains("未直通：0.mp4：第 0 至 34 帧以非 IDR 的 I 帧开始，而 H.264 只能从 IDR 开始") && zh.contains("未直通：时间线有调色"), "{zh}");
    assert!(!zh.contains("not taken over") && !zh.contains("Not copied"), "{zh}");
    assert!(en.contains("Not copied: 0.mp4: frames 0 to 34 begin with an I picture that is no IDR, and H.264 begins only with an IDR"), "{en}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A render that waits while somebody plays, and that the person lets go on meanwhile: its log says so in the window's language (it said it in English), as the
/// window shows it and as Copy log copies it.
#[test]
fn a_render_that_goes_on_while_somebody_plays_says_so_in_the_windows_language() {
    let mut r = Rig::new();
    let dir = folder("through");
    let e = r.sh.s.app.engine.clone();
    e.exporter.set_front(|| Some(Why::Playing));
    let set = json!({"kind": "image_sequence", "image_format": "png8", "width": 64, "height": 36});
    let job = call(&r.sh.s.app, "render", json!({"op": "add", "path": dir.join("f.png"), "settings": set}))["job"].as_str().unwrap().to_string();
    let id: Id = job[4..].parse().unwrap();
    until("it waits while somebody plays", &|| e.exporter.status(id).is_some_and(|s| s.held == Some(Why::Playing)));
    call(&r.sh.s.app, "render", json!({"op": "resume", "job": job}));
    until("the log says it", &|| e.exporter.log_of(id).iter().any(|l| l.text == pn_engine::export::THROUGH));
    e.exporter.cancel(id);
    until("it ends", &|| e.exporter.status(id).is_some_and(|s| !s.live()));
    let mut seen = vec![];
    for l in [Lang::Zh, Lang::En] {
        set_thread_lang(Some(l));
        r.settle();
        seen.push(pn_views::queue::log_text(&r.sh.s, id));
    }
    set_thread_lang(None);
    assert!(seen[0].contains("继续  播放或录制时也继续") && !seen[0].contains("somebody"), "{}", seen[0]);
    assert!(seen[1].contains("Resumed  goes on while somebody plays or records"), "{}", seen[1]);
    e.shutdown(false);
    std::fs::remove_dir_all(&dir).unwrap();
}
