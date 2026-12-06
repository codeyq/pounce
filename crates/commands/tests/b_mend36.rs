//! What Pounce removes or replaces is the very file that it made or that was agreed about. In the bad moment another program, or another Pounce, puts a file of its own
//! there: that stays, whole and under its name, whatever becomes of ours.
mod common;
use common::*;
use pn_base::*;
use pn_commands::{Ctx, doors::Door};
use pn_engine::capture::{FakeEye, Fakes};
use pn_engine::export::ExportSettings;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// What happens meanwhile happens to all files of a process: one test at a time.
fn alone() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}
/// Another program saves as programs do: beside it, and over it.
fn saves(f: &Path, text: &str) {
    let t = f.with_extension("other");
    std::fs::write(&t, text).unwrap();
    std::fs::rename(&t, f).unwrap()
}
/// When `f` is being made and this step comes (with something in it, or as soon as it is begun), `then` happens once.
fn while_it_is_made(step: &'static str, f: &Path, full: bool, then: impl Fn() + Send + 'static) -> Arc<AtomicBool> {
    let (dir, name) = (f.parent().unwrap().to_path_buf(), format!(".{}.part-", f.file_name().unwrap().to_string_lossy()));
    let came = Arc::new(AtomicBool::new(false));
    let c = came.clone();
    fault::meanwhile(step, move || {
        let parts = std::fs::read_dir(&dir).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(&name) && e.file_type().is_ok_and(|t| t.is_file()));
        let mine = parts.filter_map(|e| e.metadata().ok()).any(|m| !full || m.len() > 0);
        if mine {
            then();
            c.store(true, SeqCst)
        }
        mine
    });
    came
}
fn names(d: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n != ".DS_Store").collect();
    v.sort();
    v
}
fn text(f: &Path) -> String {
    String::from_utf8_lossy(&std::fs::read(f).unwrap_or_default()).into_owned()
}
fn solid(name: &str) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [320, 180]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "ramp", "duration": 1}, "mode": "append"}));
    k
}
fn person() -> Ctx<'static> {
    Ctx { actor: "person", ..Ctx::none() }
}

/// 1: the movie that is made for a page is put into it and goes; a film of that name that somebody saved meanwhile is neither.
#[test]
#[ignore = "uses the hardware encoder"]
fn the_movie_of_a_page() {
    let _one = alone();
    let k = solid("m36-page");
    let movie = k.dir.join("Film.mp4");
    let m = movie.clone();
    let came = while_it_is_made("part", &movie, false, move || saves(&m, "a film of somebody"));
    let o = k.ok("review", json!({"op": "publish", "path": k.dir.join("Film.html")}));
    assert!(came.load(SeqCst) && o["bytes"].as_u64().unwrap() > 10_000, "{o}");
    assert_eq!(text(&movie), "a film of somebody");
    assert_eq!(names(&k.dir), ["Film.html", "Film.mp4"]);
    // (what is in the page is a movie)
    assert!(!text(&k.dir.join("Film.html")).contains("YSBmaWxtIG9mIHNvbWVib2R5"), "theirs, in base 64");
}

/// 2: two Pounces record into one folder under one name.
#[test]
fn two_record_at_once() {
    let _one = alone();
    let _home = Home::new();
    let k = empty("m36-rec");
    k.ok("project", json!({"op": "new", "path": k.dir.join("film.pounce")}));
    let eye = FakeEye::new("display:1", 320, 180);
    k.app.engine.capture.set_fakes(Some(Fakes { eyes: vec![eye.clone()], microphone: None, system: None }));
    k.app.doors.set(&[Door::Capture]);
    let picture = {
        let mut b = pn_media::PixelBuffer::new(320, 180, pn_gpu::fourcc(b"420v")).unwrap();
        b.map_write(0, |p, _| p.fill(90)).unwrap();
        b.map_write(1, |p, _| p.fill(128)).unwrap();
        b.freeze()
    };
    let dir = k.dir.join("Recordings");
    let call = |a: Value| k.run_as(&person(), "capture", a).unwrap();
    for (keep, n) in [(false, 1), (true, 2)] {
        let f = dir.join(format!("Talk 0{n} Screen.mp4"));
        let g = f.clone();
        let came = while_it_is_made("part", &f, false, move || saves(&g, "of the other one"));
        call(json!({"op": "record", "sources": ["display:1"], "codec": "av1", "name": "Talk"}));
        for _ in 0..40 {
            eye.push(&picture, pn_audio::device::host_time_ns());
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(came.load(SeqCst));
        if keep {
            let o = call(json!({"op": "stop"}));
            assert_eq!(o["made"][0]["path"], json!(dir.join("Talk 02 Screen 2.mp4")), "{o}");
            assert!(k.p().media.values().all(|m| m.path.ends_with("Talk 02 Screen 2.mp4")));
        } else {
            call(json!({"op": "cancel"}));
        }
        assert_eq!(text(&f), "of the other one");
    }
    assert_eq!(names(&dir), ["Talk 01 Screen.mp4", "Talk 02 Screen 2.mp4", "Talk 02 Screen.mp4"]);
}

/// 4: a bounce, and the mix of a turnover.
#[test]
fn a_bounce_over_nothing() {
    let _one = alone();
    let k = solid("m36-bounce");
    k.ok("project", json!({"op": "save", "path": k.dir.join("film.pounce")}));
    let tone = k.dir.join("tone.wav");
    pn_audio::offline::write_wav(&tone, 48_000, 2, 24, &vec![0.1; 96_000]).unwrap();
    let id = k.ok("media_import", json!({"paths": [tone]}))["imported"][0]["id"].as_str().unwrap().to_string();
    let mut ids = vec![];
    for _ in 0..2 {
        let o = k.ok("place", json!({"source": {"kind": "media", "media": id}, "mode": "append"}));
        ids.push(o["audio"][0].as_str().unwrap().to_string());
    }
    let dir = k.dir.join("Bounces");
    let first = dir.join("tone.wav bounce 01.wav");
    let stop = AtomicBool::new(false);
    for cancel in [true, false] {
        let f = if cancel { first.clone() } else { dir.join("tone.wav bounce 02.wav") };
        let g = f.clone();
        std::fs::create_dir_all(&dir).unwrap();
        let came = while_it_is_made("part", &f, false, move || saves(&g, "theirs"));
        // (cancelled behind the first of two: that one goes again)
        let cancelled = || cancel && std::fs::read_dir(&dir).is_ok_and(|v| v.flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')).count() > 1) && !stop.swap(false, SeqCst);
        let r = k.run_as(&Ctx { actor: "agent:t", cancelled: &cancelled, ..Ctx::none() }, "audio_process", json!({"op": "bounce", "clips": ids}));
        assert!(came.load(SeqCst), "{r:?} {:?}", names(&dir));
        assert_eq!(text(&f), "theirs");
        match cancel {
            true => {
                assert!(r.is_err());
                assert_eq!(names(&dir), ["tone.wav bounce 01.wav"]);
            }
            false => {
                let o = r.unwrap();
                assert_eq!(o["bounced"][0]["path"], json!(dir.join("tone.wav bounce 02 2.wav")), "{o}");
                assert!(text(&dir.join("tone.wav bounce 02 2.wav")).starts_with("RIFF"));
            }
        }
    }
    k.ok("history", json!({"op": "undo"}));
    // the mix that a turnover is worked against: somebody saves one under its name while it is made
    for over in [false, true] {
        let aaf = k.dir.join(format!("turn {over}.aaf"));
        let dry = k.ok("interchange", json!({"op": "export", "format": "daw", "path": aaf, "reference": "sound", "dry_run": true}));
        let mix: PathBuf = dry["files"].as_array().unwrap().iter().filter_map(Value::as_str).find(|f| f.ends_with(".wav")).unwrap().into();
        if over {
            std::fs::write(&mix, "an older one").unwrap();
        }
        let m = mix.clone();
        let came = while_it_is_made("part", &mix, false, move || saves(&m, "theirs"));
        // (folders of the same kind that somebody else has beside it)
        let other: Vec<PathBuf> = (0..40).flat_map(|n| [format!(".pounce-turnover-{}-{n}", std::process::id()), format!(".pounce-turnover-{}-{n}", output::maker())]).map(|n| k.dir.join(n)).collect();
        for d in &other {
            std::fs::create_dir(d).unwrap();
            std::fs::write(d.join("take.wav"), "theirs").unwrap()
        }
        let r = k.run_as(&person(), "interchange", json!({"op": "export", "format": "daw", "path": aaf, "reference": "sound", "overwrite": over}));
        assert!(came.load(SeqCst), "{r:?}");
        assert!(r.is_err() && text(&mix) == "theirs", "{over}: {r:?} {}", text(&mix).chars().take(40).collect::<String>());
        for d in &other {
            assert_eq!(text(&d.join("take.wav")), "theirs", "{}", d.display());
            std::fs::remove_file(d.join("take.wav")).unwrap();
            std::fs::remove_dir(d).unwrap()
        }
    }
}

/// 5: a damaged project is renamed and moved, and what it holds is still somewhere, byte for byte.
#[test]
fn a_damaged_project_is_kept() {
    let _one = alone();
    let _home = Home::new();
    let k = solid("m36-damaged");
    let f = k.dir.join("a.pounce");
    k.ok("project", json!({"op": "save", "path": f}));
    k.ok("project", json!({"op": "new", "name": "other", "discard": true}));
    let mut v: Value = serde_json::from_str(&text(&f)).unwrap();
    let q = v["sequences"].as_object().unwrap().keys().next().unwrap().clone();
    let c = &mut v["sequences"][q.as_str()]["video"][0]["clips"][0];
    c["opacity_of_somebody"] = json!("a note");
    c["dur"] = json!(-5);
    v["name"] = json!("Named");
    let damaged = v.to_string();
    std::fs::write(&f, &damaged).unwrap();
    assert!(!pn_model::serialize::load_project(&f).unwrap().foreign.repairs().is_empty());
    let o = k.run_as(&person(), "project_manager", json!({"op": "rename", "path": f, "name": "b"})).unwrap();
    let g = k.dir.join("b.pounce");
    assert!(!f.exists() && text(&g) == damaged && o["note"].as_str().unwrap().contains("damaged"), "{o}");
    let to = k.dir.join("to");
    std::fs::create_dir(&to).unwrap();
    let o = k.run_as(&person(), "project_manager", json!({"op": "move", "path": g, "to": to})).unwrap();
    let kept = PathBuf::from(o["damaged"].as_str().unwrap_or_else(|| panic!("{o}")));
    assert!(!g.exists() && to.join("b.pounce").is_file() && text(&kept) == damaged, "{o}");
    // a sound one leaves nothing behind
    let o = k.run_as(&person(), "project_manager", json!({"op": "move", "path": to.join("b.pounce"), "to": k.dir})).unwrap();
    assert!(o["damaged"].is_null() && names(&to).is_empty() && g.is_file(), "{o} {:?}", names(&to));
    let o = k.run_as(&person(), "project_manager", json!({"op": "rename", "path": g, "name": "c"})).unwrap();
    assert!(o["note"].is_null() && pn_model::serialize::load_project(&k.dir.join("c.pounce")).unwrap().name == "c");
}

/// 6: an HLS is rendered again over an earlier one. Somebody writes its list in the last moment: theirs stays, and what it plays is as it was.
#[test]
fn segments_go_when_their_list_does() {
    let _one = alone();
    let k = solid("m36-hls");
    let set = json!({"codec": "av1", "audio": "none"});
    let list = k.dir.join("show.m3u8");
    let render = || {
        let j = k.run_as(&person(), "render", json!({"op": "add", "path": list, "settings": set, "overwrite": true})).unwrap();
        let r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
        assert_eq!(r["state"], "done", "{r}");
        r
    };
    render();
    let dir = k.dir.join("show.hls");
    let all = || names(&dir).into_iter().map(|n| (n.clone(), std::fs::read(dir.join(n)).unwrap())).collect::<Vec<_>>();
    // (files of a person whose names are nearly those of segments)
    for n in ["segment-notes.m4s", "segment99999.m4s", "subs.vtt"] {
        std::fs::write(dir.join(n), "mine").unwrap()
    }
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": 1}, "mode": "append"}));
    let was = all();
    let l = list.clone();
    let came = while_it_is_made("worn", &list, true, move || saves(&l, "#EXTM3U\n# theirs"));
    let r = render();
    assert!(came.load(SeqCst));
    assert_eq!(text(&list), "#EXTM3U\n# theirs");
    assert!(all() == was, "{:?}", names(&dir));
    assert!(r["path"].as_str().unwrap().ends_with("show 2.m3u8") && text(&k.dir.join("show 2.m3u8")).contains("show%202.hls/playlist.m3u8"), "{r}");
    assert!(k.dir.join("show 2.hls/playlist.m3u8").is_file());
    for e in [k.dir.join("show 2.m3u8"), list.clone()] {
        std::fs::remove_file(e).unwrap()
    }
    // and again over the one that is there: the new one is in its folder, and what is of the person
    for f in names(&dir) {
        if f.starts_with("segment0") || f == "init.mp4" || f == "playlist.m3u8" {
            std::fs::remove_file(dir.join(f)).unwrap()
        }
    }
    let r = render();
    assert!(text(&list).contains("show%203.hls"), "{r}");
    let before = names(&k.dir);
    let r = render();
    assert!(r["path"].as_str().unwrap().ends_with("show.m3u8"), "{r}");
    assert_eq!(names(&k.dir), before, "nothing is left beside it");
    for n in ["segment-notes.m4s", "segment99999.m4s", "subs.vtt"] {
        assert_eq!(text(&dir.join(n)), "mine", "{n}")
    }
}

/// 7: what is moved is moved with its tags and comments.
#[test]
fn tags_go_along() {
    let _one = alone();
    let Some(k) = film("m36-tags") else { return };
    let run = |a: &[&str], f: &str| {
        let o = std::process::Command::new("/usr/bin/xattr").args(a).arg(f).output().unwrap();
        String::from_utf8_lossy(&o.stdout).into_owned()
    };
    let m = k.p().media.values().next().unwrap().clone();
    for (n, v) in [("com.apple.metadata:_kMDItemUserTags", "red"), ("com.apple.metadata:kMDItemFinderComment", "the good take"), ("com.apple.ResourceFork", "fork")] {
        run(&["-w", n, v], &m.path);
    }
    let time = std::fs::metadata(&m.path).unwrap().modified().unwrap();
    let o = k.run_as(&person(), "media_manage", json!({"op": "move", "ids": [format!("media:{}", m.id)], "to": k.dir.join("New")})).unwrap();
    let now = k.p().media[&m.id].path.clone();
    assert!(now != m.path && !Path::new(&m.path).exists(), "{o}");
    for (n, v) in [("com.apple.metadata:_kMDItemUserTags", "red"), ("com.apple.metadata:kMDItemFinderComment", "the good take"), ("com.apple.ResourceFork", "fork")] {
        assert_eq!(run(&["-p", n], &now).trim(), v, "{n}")
    }
    assert_eq!(std::fs::metadata(&now).unwrap().modified().unwrap(), time);
}

/// 11: a copy in the place of an older one, whose recording is another file before it is ready: the older one stays.
#[test]
fn a_copy_of_what_was_replaced() {
    let _one = alone();
    let Some(k) = film("m36-copy") else { return };
    let p = k.p();
    let m = p.media.values().find(|m| m.path.ends_with(".mov")).unwrap().clone();
    let (proj, seq) = pn_engine::analysis::source_timeline(&p, &m);
    let to = k.dir.join("copy.mp4");
    std::fs::write(&to, "the older copy").unwrap();
    let (other, src) = (movie2().unwrap(), PathBuf::from(&m.path));
    let came = while_it_is_made("part", &to, false, move || {
        std::fs::copy(&other, src.with_extension("new")).unwrap();
        std::fs::rename(src.with_extension("new"), &src).unwrap();
        // (the render goes on after its files were looked at again, half a second later, as on a busy Mac: it reads the other recording, which is shorter)
        std::thread::sleep(Duration::from_millis(700))
    });
    let set = ExportSettings { codec: serde_json::from_value(json!("av1")).unwrap(), audio: pn_media::AudioCodec::None, raw: true, ..Default::default() };
    let job = k.app.engine.exporter.add_snapshot(proj, seq, &to, set, true).unwrap();
    let s = (0..60).find_map(|_| k.app.engine.exporter.wait(job, Duration::from_secs(1)).filter(|s| !s.live())).expect("the render ends");
    assert!(came.load(SeqCst) && s.state == JobState::Failed && s.error.contains("was replaced"), "{:?} {}", s.state, s.error);
    assert_eq!(text(&to), "the older copy");
    assert!(!names(&k.dir).iter().any(|n| n.starts_with("copy ")), "{:?}", names(&k.dir));
}

/// A project is saved, and another program writes the file between the backup and the name: what it wrote stays, and it is said.
#[test]
fn a_save_over_nothing_that_was_not_kept() {
    let _one = alone();
    let _home = Home::new();
    let k = solid("m36-save");
    let f = k.dir.join("film.pounce");
    k.ok("project", json!({"op": "save", "path": f}));
    k.ok("timeline", json!({"op": "create", "name": "more", "rate": "25", "size": [320, 180]}));
    let theirs = text(&f).replace("\"T\"", "\"of somebody else\"");
    let (g, t) = (f.clone(), theirs.clone());
    let came = while_it_is_made("worn", &f, true, move || saves(&g, &t));
    let e = k.no("project", json!({"op": "save"}));
    assert!(came.load(SeqCst) && text(&f) == theirs, "{e}");
    assert!(e.contains("nothing was written"), "{e}");
    // a name that nothing had when it was looked at
    let new = k.dir.join("new.pounce");
    let g = new.clone();
    let came = while_it_is_made("on disk", &new, true, move || saves(&g, "of somebody"));
    let e = k.run_as(&person(), "project", json!({"op": "save_as", "path": new, "overwrite": true}));
    assert!(came.load(SeqCst));
    // (with a word it may be replaced: then what came is in the backups)
    match e {
        Ok(_) => {
            let kept = pn_model::serialize::saves_of(&new);
            let any = names(&kept).iter().any(|n| text(&kept.join(n)) == "of somebody");
            assert!(any, "{:?}", names(&kept))
        }
        Err(_) => assert_eq!(text(&new), "of somebody"),
    }
}
