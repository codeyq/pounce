//! aud-adr in the window: while a cue is counted in, a streamer crosses the picture from the left and reaches the right edge at the line, where a punch
//! flashes; the prompter shows the line of the cue.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::session::Page;
use pn_views::viewer::Viewer;
use pn_views::{Obj, Session};
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn frame(s: &mut Session, v: &mut Viewer, ui: &mut Ui) {
    if ui.cmds.get("play.toggle").is_none() {
        ui.cmds.register(pn_views::registry::CMDS);
    }
    s.begin_frame();
    pn_views::verbs::update(s, ui);
    let r = ui.screen();
    v.ui(ui, s, r);
    for c in ui.drain::<pn_ui::prelude::Subject>() {
        s.set_sub(Obj::Param(c.0.as_str().into()));
    }
    pn_views::verbs::dispatch(s, ui);
    s.end_frame();
}

#[test]
fn a_streamer_crosses_the_picture_to_the_line() {
    pn_views::strings::register();
    pn_ui::i18n::set_thread_lang(Some(pn_ui::i18n::Lang::En));
    let _home = pn_base::Home::new();
    let mut p = Project { next_id: 1000, ..Default::default() };
    let dir = std::env::temp_dir().join(format!("pn-views-adr-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    p.path = dir.join("adr.pounce").to_string_lossy().into_owned();
    let v = Arc::new(Track { id: 10, kind: TrackKind::Video, ..Default::default() });
    let a = Arc::new(Track { id: 20, kind: TrackKind::Audio, ..Default::default() });
    p.active_sequence = p.add_sequence(Sequence {
        name: "T".into(),
        rate: FrameRate::new(25, 1),
        width: 1920,
        height: 1080,
        video: vec![v],
        audio: vec![a],
        ..Default::default()
    });
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    let mut s = Session::new(App::new(e));
    s.page = Page::Edit;
    let (mut view, mut h) = (Viewer::default(), Headless::new(1280.0, 800.0, 1.0));
    let call = |s: &Session, tool: &str, a: serde_json::Value| {
        s.app.call(&Ctx::none(), tool, a).map(|o| o.json).unwrap_or_else(|e| panic!("{tool}: {e:#}"))
    };
    let cue = call(
        &s,
        "marker",
        json!({"op": "add", "at": "2s", "dur": "1s", "name": "4", "note": "Not now.", "role": "cue", "character": "BEN"}),
    )["id"]
        .clone();
    let fake = pn_audio::record::Fake::new(1, 48000.0);
    s.app.engine.voice.set_fake(Some(fake.clone()));
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let feeder = {
        let (f, st) = (fake.clone(), stop.clone());
        std::thread::spawn(move || {
            // as many frames as the clock says, however late the thread wakes
            let (t0, mut sent) = (Instant::now(), 0usize);
            while !st.load(std::sync::atomic::Ordering::Acquire) {
                let due = (t0.elapsed().as_secs_f64() * 48000.0) as usize;
                while sent + 480 <= due {
                    f.push(&[0.0; 480], pn_audio::record::Recorder::now());
                    sent += 480;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        })
    };
    call(&s, "audio_record", json!({"op": "start", "track": "A1", "marker": cue, "preroll": 1.0, "count": 2, "beat": 0.5}));
    // where the streamer is, and how far the count-in has come, frame by frame
    let (mut seen, mut punched, mut line) = (vec![], false, false);
    let t0 = Instant::now();
    while s.app.engine.voice.busy() && t0.elapsed() < Duration::from_secs(30) {
        h.step(1.0 / 60.0, &mut |ui| frame(&mut s, &mut view, ui));
        let st = s.app.engine.voice.status();
        let tree = h.tree();
        if let Some(n) = tree.nodes.iter().find(|n| n.path.ends_with("streamer")) {
            seen.push((n.rect.x, st.to_go, n.rect));
        }
        punched |= tree.nodes.iter().any(|n| n.path.ends_with("punch"));
        line |= h.dump().contains("Not now.");
        std::thread::sleep(Duration::from_millis(8));
    }
    stop.store(true, std::sync::atomic::Ordering::Release);
    feeder.join().unwrap();
    assert!(seen.len() >= 10, "the streamer was seen {} times", seen.len());
    // from the left to the right, never back
    assert!(seen.windows(2).all(|w| w[1].0 >= w[0].0 - 0.5), "{seen:?}");
    let (first, last) = (seen[0].2, seen[seen.len() - 1].2);
    assert!(first.x < 1280.0 * 0.25 && last.r() > 1280.0 * 0.85, "from {first:?} to {last:?}");
    assert!(punched, "no punch at the line");
    assert!(line, "the line of the cue is not on the prompter");
    let _ = std::fs::remove_dir_all(&dir);
}
