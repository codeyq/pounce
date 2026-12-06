//! A recording that ends by itself says so in the window, in words, with what is kept. The input is a stand-in, nothing of this Mac is opened.
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::schemas;
use pn_ui::prelude::*;
use pn_views::shell::Shell;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// The input gives nothing any more (the same way goes a disk that is full): said once, and what was said is on the timeline.
#[test]
fn the_window_says_why_a_recording_has_ended() {
    let _home = pn_base::Home::new();
    for (lang, want) in [(Lang::En, "What was recorded is kept, but the input device has stopped"), (Lang::De, "Das Aufgenommene ist gesichert, aber das Eingabegerät liefert nichts mehr")] {
        pn_ui::i18n::set_thread_lang(Some(lang));
        let app = App::new(Engine::new());
        let call = |tool: &str, a: Value| app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
        call("timeline", json!({"op": "create", "name": "Main", "rate": "25"}));
        call("place", json!({"source": {"kind": "generator", "generator": schemas::GENERATORS[0].id, "duration": "30"}, "mode": "append"}));
        call("track", json!({"op": "add", "kind": "audio"}));
        app.engine.sound.set_silent();
        let mic = pn_audio::record::Fake::new(1, 48000.0);
        app.engine.voice.set_fake(Some(mic.clone()));
        let mut h = Headless::new(1728.0, 1000.0, 1.0);
        let mut sh = Shell::new(app.clone());
        let mut step = |sh: &mut Shell| h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        step(&mut sh);
        call("audio_record", json!({"op": "start", "track": "A1", "at": "1s", "preroll": 0, "count": 0}));
        let (t, mut sent) = (Instant::now(), 0u64);
        let t0 = pn_audio::device::host_time_ns();
        // a second and a half of sound, and then nothing
        while app.engine.voice.busy() || sh.s.notices.is_empty() {
            assert!(t.elapsed() < Duration::from_secs(30), "nothing was said: {:?}", app.engine.voice.status().error);
            while sent < 150 && t.elapsed() > Duration::from_millis(10 * (sent + 1)) {
                mic.push(&[0.1; 480], t0 + sent * 10_000_000);
                sent += 1
            }
            step(&mut sh);
            std::thread::sleep(Duration::from_millis(5))
        }
        let said: Vec<String> = sh.s.notices.iter().map(|n| n.text.clone()).collect();
        assert_eq!(said, [want], "{lang:?}");
        let p = app.project();
        assert!(p.active().unwrap().audio.iter().any(|t| !t.clips.is_empty()), "what was said is kept");
        pn_ui::i18n::set_thread_lang(None)
    }
}
