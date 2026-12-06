//! What judge 37 found: a key of a desk is the person's hand also where it runs a command, and that gives nobody anything else; what is recorded belongs to the project that is open, also
//! when another one takes its place, and when what it was recorded over is gone. Stand-ins of a microphone, a screen and a desk; no device of this Mac is opened. Every wait has a limit.
mod common;
use common::*;
use pn_audio::record::{Fake, Recorder};
use pn_base::*;
use pn_commands::Ctx;
use pn_commands::control::{Bare, Event, Raw, osc};
use pn_commands::doors::Door;
use pn_engine::takes::Phase;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, Instant};

#[track_caller]
fn until(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(40), "never happened: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}
struct Goes(Arc<AtomicBool>, Option<std::thread::JoinHandle<()>>);
impl Goes {
    fn on(mut f: impl FnMut() + Send + 'static) -> Goes {
        let stop = Arc::new(AtomicBool::new(false));
        let s = stop.clone();
        Goes(stop, Some(std::thread::spawn(move || while !s.load(SeqCst) { f() })))
    }
}
impl Drop for Goes {
    fn drop(&mut self) {
        self.0.store(true, SeqCst);
        let _ = self.1.take().map(|h| h.join());
    }
}
fn speaks(f: &Arc<Fake>) -> Goes {
    let (f, t0, mut sent) = (f.clone(), Instant::now(), 0usize);
    Goes::on(move || {
        while sent + 480 <= (t0.elapsed().as_secs_f64() * 48000.0) as usize {
            f.push(&[0.1; 480], Recorder::now());
            sent += 480;
        }
        std::thread::sleep(Duration::from_millis(5))
    })
}
fn person() -> Ctx<'static> {
    Ctx { actor: "person", ..Ctx::none() }
}
fn robot() -> Ctx<'static> {
    Ctx { actor: "agent:robot", ..Ctx::none() }
}
/// A film of a minute that is saved, made by the person, and somebody at the microphone.
fn studio(name: &str) -> (Kit, Arc<Fake>) {
    let k = empty(name);
    k.app.engine.sound.set_silent();
    let ok = |tool: &str, a: Value| k.run_as(&person(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"));
    ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 36], "path": k.dir.join("film.pounce")}));
    ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 36], "video_tracks": 1, "audio_tracks": 2}));
    ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "60s"}, "mode": "append", "track": "V1"}));
    ok("project", json!({"op": "save"}));
    let f = Fake::new(1, 48000.0);
    k.app.engine.voice.set_fake(Some(f.clone()));
    (k, f)
}
fn records(k: &Kit) -> bool {
    k.app.engine.voice.status().phase == Phase::Recording && k.app.engine.playback.is_playing()
}
fn begin(k: &Kit) {
    k.run_as(&person(), "audio_record", json!({"op": "start", "track": "A1", "at": "1s", "preroll": 0, "count": 0})).unwrap();
    until("it records", || records(k));
    std::thread::sleep(Duration::from_millis(700));
}
/// A screen that goes on.
fn screen(k: &Kit) -> Goes {
    use pn_engine::capture::{FakeEye, Fakes};
    let eye = FakeEye::new("display:1", 64, 36);
    k.app.engine.capture.set_fakes(Some(Fakes { eyes: vec![eye.clone()], microphone: None, system: None }));
    k.app.doors.set(&[Door::Capture]);
    Goes::on(move || {
        let mut b = pn_media::PixelBuffer::new(64, 36, pn_gpu::fourcc(b"420v")).unwrap();
        b.map_write(0, |p, _| p.fill(90)).unwrap();
        b.map_write(1, |p, _| p.fill(128)).unwrap();
        eye.push(&b.freeze(), Recorder::now());
        std::thread::sleep(Duration::from_millis(30))
    })
}
fn films(k: &Kit, more: Value) {
    let mut a = json!({"op": "record", "sources": ["display:1"], "codec": "av1", "rate": 25, "name": "x"});
    a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    k.run_as(&person(), "capture", a).unwrap();
    until("it records", || k.app.engine.capture.status().phase == pn_engine::capture::Phase::Recording);
    std::thread::sleep(Duration::from_millis(1200));
}

/// A key that an assistant has set up ends the person's recording (judge37_rec), and that is all: it does not throw it away, a macro of the assistant that it runs ends nothing, and what
/// the assistant may not do it may not do by a key. OSC comes from programs: there an assistant's command ends nothing, and what the person has taken in does.
#[test]
fn a_key_ends_a_recording_and_nothing_else() {
    let _home = Home::new();
    let (k, f) = studio("m43-keys");
    let _s = speaks(&f);
    k.app.doors.set(&[Door::Surfaces, Door::Osc]);
    k.app.control.feed(Event::now("midi:K", Raw::Came));
    k.app.control.frame(&k.app, &mut Bare);
    let stop = json!({"op": "stop"});
    k.run_as(&robot(), "macro", json!({"op": "set", "name": "robots", "steps": [{"tool": "playback", "args": stop}]})).unwrap();
    for (n, c, a) in [(1, "audio_record", json!({"op": "cancel"})), (2, "macro", json!({"op": "run", "name": "robots"})), (3, "playback", stop.clone())] {
        k.run_as(&robot(), "device", json!({"op": "midi_map", "control": format!("note/3/{n}"), "command": c, "args": a})).unwrap_or_else(|e| panic!("{c}: {e:#}"));
    }
    k.run_as(&robot(), "device", json!({"op": "osc_map", "control": "/robots", "command": "playback", "args": stop})).unwrap();
    let file = k.dir.join("desk.json");
    std::fs::write(&file, json!({"format": "pounce-control-profile", "version": 1, "profile": {"name": "Desk", "bindings": [{"control": "osc:/taken", "command": "playback", "args": stop}]}}).to_string()).unwrap();
    k.run_as(&person(), "device", json!({"op": "import", "path": file})).unwrap();
    let mut bad = vec![];
    for (what, key, ends) in [("cancel", "1", false), ("an assistant's macro", "2", false), ("an assistant's command", "3", true), ("OSC of an assistant", "/robots", false), ("OSC that was taken in", "/taken", true)] {
        begin(&k);
        let had = k.p().media.len();
        let e = match key.parse::<u8>() {
            Ok(n) => Event::now("midi:K", Raw::Midi(vec![0x92, n, 127])),
            Err(_) => Event::now("osc", Raw::Osc(osc::Message { address: key.into(), args: vec![] }, None)),
        };
        k.app.control.feed(e);
        for _ in 0..40 {
            k.app.control.frame(&k.app, &mut Bare);
            std::thread::sleep(Duration::from_millis(10))
        }
        let on = records(&k);
        if on {
            k.run_as(&person(), "audio_record", json!({"op": "stop"})).unwrap();
        }
        until("it is over", || !k.app.engine.voice.busy());
        if on == ends || k.p().media.len() != had + 1 {
            bad.push(format!("{what}: goes on {on}, {} takes, {}", k.p().media.len() - had, k.ok("device", json!({"op": "state"}))["problems"]))
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// The person opens another project while they record their voice, or closes this one (a screen goes on: judge37_last): what was recorded ends as with Stop and is in the project that it was recorded for, as anything that is not saved.
#[test]
fn another_project_is_opened_while_something_is_recorded() {
    let _home = Home::new();
    let mut bad = vec![];
    for what in ["voice"] {
        for (op, a) in [("new", json!({"op": "new", "name": "Another"})), ("beside", json!({"op": "new", "name": "Another", "beside": true})), ("close", json!({"op": "close"})), ("discard", json!({"op": "close", "discard": true}))] {
            let (k, f) = studio(&format!("m43-{what}-{op}"));
            let _s = speaks(&f);
            begin(&k);
            let first = k.app.engine.doc.opened();
            let t = Instant::now();
            let o = k.run_as(&person(), "project", a).unwrap();
            let long = t.elapsed();
            assert!(!k.app.engine.recording() && k.p().media.is_empty() && long < Duration::from_secs(20), "{what} {op}: {long:?} {o}");
            let n = match op {
                "beside" => {
                    k.run_as(&person(), "project", json!({"op": "activate", "id": format!("project:{first}")})).unwrap();
                    k.p().media.len()
                }
                // (thrown away with the rest: the file stays)
                "discard" => std::fs::read_dir(k.dir.join("Voice")).unwrap().count(),
                _ => {
                    let kept = o["previous_autosaved_to"].as_str().unwrap_or_else(|| panic!("{what} {op}: {o}")).to_string();
                    k.run_as(&person(), "project", json!({"op": "recover", "path": kept})).unwrap();
                    k.p().media.values().filter(|m| Path::new(&m.path).exists()).count()
                }
            };
            if n != 1 {
                bad.push(format!("{what} {op}: {n}"))
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// What it is recorded over is deleted meanwhile: a screen that goes onto a timeline, a loop that makes layers of a track. Both are in the media pool, and it is said.
#[test]
fn what_it_is_recorded_over_is_deleted() {
    let _home = Home::new();
    let (k, f) = studio("m43-gone");
    let _s = speaks(&f);
    k.run_as(&person(), "timeline", json!({"op": "create", "name": "Second", "rate": "25", "size": [64, 36]})).unwrap();
    let _v = screen(&k);
    films(&k, json!({"to": "timeline", "at": "0s", "timeline": "Second"}));
    k.run_as(&robot(), "timeline", json!({"op": "delete", "timeline": "Second"})).unwrap();
    let o = k.run_as(&person(), "capture", json!({"op": "stop"})).unwrap();
    assert!(k.p().media.len() == 1 && o["made"].as_array().unwrap().len() == 1 && o["error"].as_str().unwrap().contains("is in the media pool"), "{o}");
    k.run_as(&person(), "timeline", json!({"op": "activate", "timeline": "Cut"})).unwrap();
    k.run_as(&person(), "timeline", json!({"op": "set_range", "in": "1s", "out": "3s"})).unwrap();
    k.run_as(&person(), "audio_record", json!({"op": "start", "track": "A1", "loop": true, "preroll": 0, "count": 0})).unwrap();
    until("it records", || records(&k));
    std::thread::sleep(Duration::from_millis(1500));
    k.run_as(&robot(), "track", json!({"op": "remove", "track": "A1"})).unwrap();
    let e = format!("{:#}", k.run_as(&person(), "audio_record", json!({"op": "stop"})).unwrap_err());
    assert!(k.p().media.len() == 2 && e.contains("is in the media pool"), "{e}");
}
