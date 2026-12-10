//! What ends a recording of the person besides their own Stop (judge 35): what moves or stops what plays, another project in the place of the open one, a switch. Nobody else
//! does any of it while they record. And recordings whose folder is moved meanwhile. Stand-ins of a microphone and of a screen; no device of this Mac is opened.
mod common;
use common::*;
use pn_audio::record::{Fake, Recorder};
use pn_base::*;
use pn_commands::doors::Door;
use pn_commands::{Ctx, rolling};
use pn_engine::takes::Phase;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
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
/// Something goes on in a thread until this goes.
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
/// A film of a minute that is saved, and somebody at the microphone.
fn studio(name: &str) -> (Kit, Arc<Fake>) {
    let k = empty(name);
    k.app.engine.sound.set_silent();
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 36], "path": k.dir.join("film.pounce")}));
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 36], "video_tracks": 1, "audio_tracks": 1}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "60s"}, "mode": "append", "track": "V1"}));
    k.ok("marker", json!({"op": "add", "at": "30s", "name": "there"}));
    k.ok("project", json!({"op": "save"}));
    let f = Fake::new(1, 48000.0);
    k.app.engine.voice.set_fake(Some(f.clone()));
    (k, f)
}
/// Settings of this Mac, where somebody could switch recording off.
struct Settings;
impl pn_commands::tools::prefs::PrefsHost for Settings {
    fn list(&self) -> Result<Vec<Value>> {
        Ok(vec![json!({"id": "capture", "name": "Capture", "name_zh": "录制", "group": "x", "value": true, "default": false, "consent": false})])
    }
    fn set(&self, _: &serde_json::Map<String, Value>) -> Result<()> {
        Ok(())
    }
    fn needs_consent(&self, _: &str) -> bool {
        false
    }
}
fn person() -> Ctx<'static> {
    Ctx { actor: "person", ..Ctx::none() }
}
fn records(k: &Kit) -> bool {
    k.app.engine.voice.status().phase == Phase::Recording && k.app.engine.playback.is_playing()
}
fn begin(k: &Kit) {
    k.run_as(&person(), "audio_record", json!({"op": "start", "track": "A1", "at": "1s", "preroll": 0, "count": 0})).unwrap();
    until("it records", || records(k));
    std::thread::sleep(Duration::from_millis(700));
}
fn taken(k: &Kit) -> Vec<f64> {
    k.p().sequences.values().flat_map(|s| &s.audio).flat_map(|t| &t.clips).map(|c| c.dur.secs()).collect()
}
/// What anybody could call to stop, move or replace what plays. (None of it needs to make sense: it is refused before it is looked at.)
fn calls(k: &Kit) -> Vec<(&'static str, Value)> {
    let seq = format!("timeline:{}", k.p().active_sequence);
    vec![
        ("ui_control", json!({"op": "pause"})),
        ("ui_control", json!({"op": "play", "speed": 2})),
        ("ui_control", json!({"op": "seek", "at": "20s"})),
        ("ui_control", json!({"op": "step", "frames": 10})),
        ("ui_control", json!({"op": "command", "id": "play.stop"})),
        ("command_run", json!({"id": "play.stop"})),
        ("command_run", json!({"id": "ui_control", "args": {"op": "pause"}})),
        ("playback", json!({"op": "stop"})),
        ("playback", json!({"op": "range", "from": "10s", "to": "12s"})),
        ("playback", json!({"op": "loop", "on": true})),
        ("marker", json!({"op": "next"})),
        ("timeline", json!({"op": "create", "name": "Another", "rate": "25", "size": [64, 36]})),
        ("timeline", json!({"op": "activate", "timeline": seq})),
        ("snapshot", json!({"op": "restore", "id": "x"})),
        ("sound_library", json!({"op": "audition", "path": "/nothing.wav"})),
        ("project", json!({"op": "new", "name": "Another"})),
        ("project", json!({"op": "close"})),
    ]
}
/// "A page of the web ends the recording of the person", and so did agents and other programs: each is told whose it is, and it goes on. What does not touch what plays they
/// do as ever.
#[test]
fn nobody_else_ends_what_the_person_speaks() {
    let (k, f) = studio("m39-voice");
    let _s = speaks(&f);
    begin(&k);
    let mut bad = vec![];
    for actor in ["agent:robot", "agent:AppleScript of Mail"] {
        for (tool, a) in calls(&k) {
            let at = k.app.engine.playback.position();
            let r = k.run_as(&Ctx { actor, ..Ctx::none() }, tool, a.clone()).map_err(|e| format!("{e:#}"));
            std::thread::sleep(Duration::from_millis(25));
            let on = (k.app.engine.playback.position() - at).secs();
            if !r.as_ref().is_err_and(|e| e.contains("theirs to end")) || !records(&k) || !(0.0..2.0).contains(&on) {
                bad.push(format!("{actor} {tool} {a}: {r:?}, records {}, {on:.2} s on", records(&k)))
            }
            if !records(&k) {
                let _ = k.app.engine.voice.cancel();
                begin(&k)
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
    // a link: the person has begun it, and a page is not the person
    for (name, args) in [("stop", json!({})), ("play", json!({})), ("go_to", json!({"time": "20"}))] {
        let e = k.run_as(&person(), "script", json!({"op": "intent", "name": name, "args": args})).unwrap_err();
        assert!(format!("{e:#}").contains("theirs to end") && records(&k), "{name}: {e:#}");
    }
    k.ok("ui_control", json!({"op": "state"}));
    k.ok("marker", json!({"op": "add", "at": "40s", "name": "of the agent"}));
    k.ok("ui_control", json!({"op": "pause", "dry_run": true}));
    assert!(records(&k), "what touches nothing that plays ends nothing");
    // and the person, with their own hand
    k.run_as(&person(), "ui_control", json!({"op": "pause"})).unwrap();
    until("it has ended", || !k.app.engine.voice.busy());
    assert!(taken(&k).iter().any(|l| *l > 0.5), "{:?}", taken(&k));
    k.ok("ui_control", json!({"op": "seek", "at": "5s"}));
}
/// An agent that records ends it, as before; another one does not; what the person has put on a control is the person's.
#[test]
fn whose_recording_it_is() {
    let (k, f) = studio("m39-whose");
    let _s = speaks(&f);
    let plan = |by: &str| pn_engine::takes::Plan { seq: k.p().active_sequence, tracks: vec![pn_engine::takes::Armed { track: k.p().active().unwrap().audio[0].id, input: 0 }], passes: None, at: Time::SECOND, until: None, preroll: 0.0, count: 0, beat: 1.0, device: String::new(), monitor: false, dir: k.dir.join("Voice"), name: "V".into(), by: by.into(), cue: None };
    k.app.engine.voice.start(plan("robot")).unwrap();
    until("it records", || records(&k));
    std::thread::sleep(Duration::from_millis(700));
    let pause = |actor: &str| k.run_as(&Ctx { actor, ..Ctx::none() }, "ui_control", json!({"op": "pause"}));
    let e = format!("{:#}", pause("agent:other").unwrap_err());
    assert!(e.contains("begun by robot") && records(&k), "{e}");
    pause("agent:robot").unwrap();
    until("it has ended", || !k.app.engine.voice.busy());
    // OSC that the person has set up
    use pn_commands::control::{Bare, Event, Raw, osc};
    k.app.doors.set(&[Door::Osc]);
    k.run_as(&person(), "device", json!({"op": "osc_map", "control": "/mine", "command": "stop"})).unwrap();
    k.run("device", json!({"op": "osc_map", "control": "/robots", "command": "stop"})).unwrap();
    begin(&k);
    let press = |a: &str| {
        k.app.control.feed(Event::now("osc", Raw::Osc(osc::Message { address: a.into(), args: vec![] }, None)));
        for _ in 0..20 {
            k.app.control.frame(&k.app, &mut Bare);
            std::thread::sleep(Duration::from_millis(10))
        }
    };
    press("/robots");
    assert!(records(&k), "what an agent has put on a control ends nothing of the person's");
    press("/mine");
    until("their control has ended it", || !k.app.engine.voice.busy());
}
/// A screen that is recorded ends in other ways: nobody else opens another project meanwhile (it would not come into this one), or switches recording off. What plays they may move.
#[test]
fn nobody_else_ends_a_recording_of_the_screen() {
    use pn_engine::capture::{FakeEye, Fakes};
    let _home = Home::new();
    let (k, _) = studio("m39-screen");
    let eye = FakeEye::new("display:1", 64, 36);
    k.app.engine.capture.set_fakes(Some(Fakes { eyes: vec![eye.clone()], microphone: None, system: None }));
    k.app.doors.set(&[Door::Capture]);
    *k.app.prefs.write() = Some(Arc::new(Settings));
    let _feed = Goes::on(move || {
        let mut b = pn_media::PixelBuffer::new(64, 36, pn_gpu::fourcc(b"420v")).unwrap();
        b.map_write(0, |p, _| p.fill(90)).unwrap();
        b.map_write(1, |p, _| p.fill(128)).unwrap();
        eye.push(&b.freeze(), Recorder::now());
        std::thread::sleep(Duration::from_millis(30))
    });
    k.run_as(&person(), "capture", json!({"op": "record", "sources": ["display:1"], "codec": "av1", "rate": 25, "name": "x"})).unwrap();
    until("it records", || k.ok("capture", json!({"op": "state"}))["phase"] == "recording");
    std::thread::sleep(Duration::from_millis(1200));
    for (tool, a) in [("project", json!({"op": "new", "name": "Another"})), ("project", json!({"op": "close"})), ("prefs", json!({"op": "set", "values": {"capture": false}}))] {
        let e = k.no(tool, a.clone());
        assert!(e.contains("theirs to end"), "{tool} {a}: {e}");
    }
    k.ok("ui_control", json!({"op": "seek", "at": "5s"}));
    assert!(k.app.engine.capture.busy());
    let o = k.run_as(&person(), "capture", json!({"op": "stop"})).unwrap();
    assert!(o["made"].as_array().unwrap().len() == 1 && o["error"] == "" && k.p().media.len() == 1, "{o}");
}
/// This test in a process of its own that may write no file beyond `bytes`. True: this is the one that started it, and it went well; a hang is red.
fn limited(name: &str, bytes: usize) -> bool {
    if std::env::var_os("M39_LIMITED").is_some() {
        return false;
    }
    let me = std::env::current_exe().unwrap();
    let mut c = std::process::Command::new("/bin/sh").args(["-c", &format!("trap '' XFSZ; ulimit -f {}; exec \"$0\" \"$@\"", bytes / 512)]).arg(me).args([name, "--exact", "--nocapture"]).env("M39_LIMITED", "1").spawn().unwrap();
    let t = Instant::now();
    loop {
        if let Some(s) = c.try_wait().unwrap() {
            assert!(s.success(), "red in the process of its own, see above");
            return true;
        }
        if t.elapsed() > Duration::from_secs(60) {
            let _ = std::process::Command::new("/bin/kill").arg("-TERM").arg(c.id().to_string()).status();
            let _ = c.wait();
            panic!("it does not end")
        }
        std::thread::sleep(Duration::from_millis(20))
    }
}
/// Who speaks is told that it has ended, and why, and that what they said is kept; also whoever asks for it then, or presses Stop.
#[test]
fn who_speaks_is_told_why_it_has_ended() {
    if limited("who_speaks_is_told_why_it_has_ended", 256 * 1024) {
        return;
    }
    let (k, f) = studio("m39-told");
    let _s = speaks(&f);
    begin(&k);
    until("it ends by itself", || !k.app.engine.voice.busy());
    let e = k.ok("audio_record", json!({"op": "state"}))["error"].as_str().unwrap().to_string();
    assert!(e.starts_with("the recording ended by itself, and what was recorded until then is kept: cannot write"), "{e}");
    let e = format!("{:#}", k.run_as(&person(), "audio_record", json!({"op": "stop"})).unwrap_err());
    assert!(e.contains("is kept") && taken(&k).iter().any(|l| *l > 0.5), "{e} {:?}", taken(&k));
}
/// A screen and a microphone together: the disk takes no more of the sound. Both end at once, and both are kept.
#[test]
fn the_disk_is_full_with_the_sound_of_a_screen() {
    use pn_engine::capture::{FakeEye, Fakes};
    if limited("the_disk_is_full_with_the_sound_of_a_screen", 512 * 1024) {
        return;
    }
    let _home = Home::new();
    let (k, f) = studio("m39-both");
    let eye = FakeEye::new("display:1", 64, 36);
    k.app.engine.capture.set_fakes(Some(Fakes { eyes: vec![eye.clone()], microphone: Some(f.clone()), system: None }));
    k.app.doors.set(&[Door::Capture]);
    let _feed = Goes::on(move || {
        let mut b = pn_media::PixelBuffer::new(64, 36, pn_gpu::fourcc(b"420v")).unwrap();
        b.map_write(0, |p, _| p.fill(90)).unwrap();
        b.map_write(1, |p, _| p.fill(128)).unwrap();
        eye.push(&b.freeze(), Recorder::now());
        std::thread::sleep(Duration::from_millis(30))
    });
    let _s = speaks(&f);
    k.run_as(&person(), "capture", json!({"op": "record", "sources": ["display:1", "microphone"], "codec": "av1", "rate": 25, "name": "x"})).unwrap();
    until("it records", || k.app.engine.capture.status().phase == pn_engine::capture::Phase::Recording);
    until("it ends by itself", || !k.app.engine.capture.busy());
    let s = k.ok("capture", json!({"op": "state"}));
    let long: Vec<f64> = s["made"].as_array().unwrap().iter().map(|m| m["seconds"].as_f64().unwrap()).collect();
    assert!(s["error"].as_str().unwrap().contains("microphone: cannot write") && long.len() == 2 && long.iter().all(|l| *l > 1.0) && k.p().media.len() == 2, "{s}");
}
/// The folder that it is written into gets another name, or is moved, while somebody speaks: what was said is on the timeline, from where it is now.
#[test]
fn the_folder_is_moved_while_somebody_speaks() {
    let (k, f) = studio("m39-folder");
    let _s = speaks(&f);
    begin(&k);
    let dir = |n: &str| k.dir.join(n);
    assert!(dir("Voice").is_dir(), "{:?}", std::fs::read_dir(&k.dir).unwrap().flatten().map(|e| e.file_name()).collect::<Vec<_>>());
    std::fs::rename(dir("Voice"), dir("Spoken")).unwrap();
    std::thread::sleep(Duration::from_millis(800));
    k.run_as(&person(), "audio_record", json!({"op": "stop"})).unwrap();
    let p = k.p();
    let m = p.media.values().next().expect("it is in the pool");
    assert!(m.path.contains("/Spoken/") && Path::new(&m.path).exists() && taken(&k).iter().any(|l| *l > 1.0), "{} {:?}", m.path, taken(&k));
}

// ------------------------------------------------------------------ the sources
/// Every file of the commands that moves what plays, how many such calls it has, and which calls of `rolling` come there ("" = whoever set it up is the person's own hand,
/// or it is asked about where it is called).
const PLACES: &[(&str, usize, &str)] = &[
    ("control/mod.rs", 13, ""),
    ("tools/edit.rs", 1, r#"timeline {"op":"create"}; timeline {"op":"from_media"}; timeline {"op":"activate"}"#),
    ("tools/everyday/build.rs", 1, r#"timeline_build {"op":"media"}; timeline_build {"op":"handles"}"#),
    ("tools/everyday/matching.rs", 1, r#"match_frame {"op":"timeline","show":true}; match_frame {"op":"source","show":true}"#),
    ("tools/everyday/playback.rs", 8, r#"playback {"op":"range"}; playback {"op":"around"}; playback {"op":"again"}; playback {"op":"loop"}; playback {"op":"stop"}; playback {"op":"check"}"#),
    ("tools/markers.rs", 1, r#"marker {"op":"next"}; marker {"op":"prev"}"#),
    ("tools/meta.rs", 6, r#"ui_control {"op":"play"}; ui_control {"op":"pause"}; ui_control {"op":"seek"}; ui_control {"op":"step"}; ui_control {"op":"command"}; ui_control {"op":"act"}; ui_control {"op":"gesture"}; command_run {"id":"play.stop"}"#),
    ("tools/project.rs", 2, r#"project {"op":"new"}; project {"op":"open"}; project {"op":"close"}; project {"op":"recover"}; project {"op":"revert"}; project {"op":"restore"}"#),
    ("tools/snapshots.rs", 1, r#"snapshot {"op":"restore"}"#),
    ("tools/sounds.rs", 1, r#"sound_library {"op":"audition"}"#),
    ("tools/story/assemble.rs", 1, r#"assemble {"op":"montage"}; assemble {"op":"rough_cut"}; assemble {"op":"highlights"}; assemble {"op":"apply"}"#),
    ("tools/story/eval.rs", 1, r#"recipe {"op":"setup"}"#),
    ("tools/story/recipe.rs", 1, r#"recipe {"op":"run"}"#),
    ("tools/together_files.rs", 1, r#"project {"op":"activate"}; project {"op":"open"}; project {"op":"close"}; project {"op":"revert"}"#),
];
/// A place that is not in the list was not asked about.
#[test]
fn every_place_that_moves_what_plays_is_known() {
    const CALLS: &[&str] = &["play(", "play_review(", "play_range(", "pause(", "toggle(", "seek(", "seek_fine(", "step_frames(", "again(", "back(", "set_sequence(", "set_speed(", "set_loop(", "set_program("];
    fn walk(d: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()) {
            if e.is_dir() {
                walk(&e, out)
            } else if e.extension().is_some_and(|x| x == "rs") {
                out.push(e)
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = vec![];
    walk(&root, &mut files);
    files.sort();
    let mut bad = vec![];
    let mut met = std::collections::BTreeSet::new();
    for f in &files {
        let name = f.strip_prefix(&root).unwrap().display().to_string();
        let text = std::fs::read_to_string(f).unwrap();
        let code: String = text.split("#[cfg(test)]\nmod ").next().unwrap().lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
        // (what is played beside the film ends it only when it begins)
        let n: usize = CALLS.iter().map(|c| code.matches(&format!("playback.{c}")).count() + code.matches(&format!("pb.{c}")).count()).sum::<usize>() + code.matches("engine.source.play").count();
        match PLACES.iter().find(|p| p.0 == name) {
            Some(p) if p.1 == n => _ = met.insert(p.0),
            p if n > 0 || p.is_some() => bad.push(format!("{name}: {n} calls, the list has {:?}", p.map(|p| p.1))),
            _ => {}
        }
    }
    assert!(bad.is_empty() && met.len() == PLACES.len(), "each is a call that rolling.rs knows, and stands in PLACES: {bad:#?}");
    for (file, _, calls) in PLACES {
        for c in calls.split("; ").filter(|c| !c.is_empty()) {
            let (tool, a) = c.split_once(' ').unwrap();
            assert!(rolling::moves(tool, &serde_json::from_str(a).unwrap()), "{file}: {c} is not known to move anything");
            assert!(pn_commands::tools::all().iter().any(|t| t.name == tool), "{tool}");
        }
    }
}

// ------------------------------------------------------------------ a disk that is really full
/// A disk of its own, in a file of this test's folder, with so much room left.
struct Disk {
    at: PathBuf,
}
fn hdiutil(a: &[&str]) {
    let o = std::process::Command::new("/usr/bin/hdiutil").args(a).output().unwrap();
    assert!(o.status.success(), "hdiutil {a:?}: {}", String::from_utf8_lossy(&o.stderr));
}
impl Disk {
    fn new(dir: &Path) -> Disk {
        let (file, at) = (dir.join("small.dmg"), dir.join("small"));
        std::fs::create_dir(&at).unwrap();
        hdiutil(&["create", "-quiet", "-size", "24m", "-fs", "APFS", "-volname", "m39", file.to_str().unwrap()]);
        hdiutil(&["attach", "-quiet", "-nobrowse", "-noautoopen", "-mountpoint", at.to_str().unwrap(), file.to_str().unwrap()]);
        Disk { at }
    }
    /// From now on it takes so many bytes.
    fn left(&self, bytes: usize) {
        use std::io::Write;
        let spare = self.at.join("spare");
        std::fs::write(&spare, vec![7u8; bytes]).unwrap();
        let mut f = std::fs::File::create(self.at.join("full")).unwrap();
        for n in [1 << 20, 64 << 10, 4096] {
            while f.write_all(&vec![9u8; n]).and_then(|_| f.sync_data()).is_ok() {}
        }
        std::fs::remove_file(&spare).unwrap();
        std::fs::File::open(&self.at).unwrap().sync_all().unwrap();
    }
}
impl Drop for Disk {
    fn drop(&mut self) {
        let _ = std::process::Command::new("/usr/bin/hdiutil").args(["detach", "-quiet", "-force"]).arg(&self.at).status();
    }
}
/// What the stand-ins say, on a disk that is full (judge34_full has a limit of the process and a stand-in for the write): it ends by itself, says that the disk is full, and
/// what was recorded is there and can be read.
#[test]
#[ignore = "makes a disk image of 24 MB in its folder and fills that: run it by name"]
fn on_a_disk_that_is_full() {
    use pn_engine::capture::{FakeEye, Fakes};
    let _home = Home::new();
    for what in ["voice", "screen"] {
        let (k, f) = studio(&format!("m39-disk-{what}"));
        let disk = Disk::new(&k.dir);
        k.ok("project", json!({"op": "save_as", "path": disk.at.join("film.pounce")}));
        disk.left(1_200_000);
        let t = Instant::now();
        if what == "voice" {
            let _s = speaks(&f);
            begin(&k);
            until("it ends by itself", || !k.app.engine.voice.busy());
            let e = k.ok("audio_record", json!({"op": "state"}))["error"].as_str().unwrap().to_string();
            println!("voice, after {:.1} s: {e}; {:?} s", t.elapsed().as_secs_f64(), taken(&k));
            assert!(e.contains("is kept") && e.contains("os error 28") && taken(&k).iter().any(|l| *l > 2.0), "{e} {:?}", taken(&k));
        } else {
            let eye = FakeEye::new("display:1", 320, 180);
            k.app.engine.capture.set_fakes(Some(Fakes { eyes: vec![eye.clone()], microphone: None, system: None }));
            k.app.doors.set(&[Door::Capture]);
            let mut r = 7u32;
            let _feed = Goes::on(move || {
                let mut b = pn_media::PixelBuffer::new(320, 180, pn_gpu::fourcc(b"420v")).unwrap();
                b.map_write(0, |p, _| p.iter_mut().for_each(|v| { r = r.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); *v = 16 + (r >> 24) as u8 % 200 })).unwrap();
                b.map_write(1, |p, _| p.fill(128)).unwrap();
                eye.push(&b.freeze(), Recorder::now());
                std::thread::sleep(Duration::from_millis(30))
            });
            k.run_as(&person(), "capture", json!({"op": "record", "sources": ["display:1"], "codec": "av1", "rate": 25, "name": "x"})).unwrap();
            until("it records", || k.app.engine.capture.status().phase == pn_engine::capture::Phase::Recording);
            until("it ends by itself", || !k.app.engine.capture.busy());
            let s = k.ok("capture", json!({"op": "state"}));
            println!("screen, after {:.1} s: {s}", t.elapsed().as_secs_f64());
            assert!(s["error"].as_str().unwrap().contains("os error 28") && s["made"][0]["seconds"].as_f64().unwrap() > 0.5 && k.p().media.len() == 1, "{s}");
        }
        // it can be read
        let p = k.p();
        let m = p.media.values().next().unwrap();
        let o = std::process::Command::new("ffmpeg").args(["-v", "error", "-xerror", "-i", &m.path, "-f", "null", "-"]).output();
        assert!(o.as_ref().is_ok_and(|o| o.status.success()), "{}: {o:?}", m.path);
        assert!(Path::new(&m.path).starts_with(&disk.at), "{}", m.path);
    }
}
