//! What was mended beside the faults that judge 41a found in b-masters: other Macs, keys, comments as markers, what goes into a shared folder. No network, no window, no
//! device; folders stand for shared storage.
mod common;
use common::*;
use pn_commands::Ctx;
use pn_engine::farm;
use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};

const PERSON: Ctx = Ctx { actor: "person", progress: &|_, _| {}, cancelled: &|| false };
fn person(k: &Kit, tool: &str, a: Value) -> Value {
    k.run_as(&PERSON, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
fn film(name: &str) -> Kit {
    let k = empty(name);
    person(&k, "project", json!({"op": "new", "name": "P", "rate": "24", "size": [128, 72]}));
    person(&k, "timeline", json!({"op": "create", "name": "Film", "rate": "24", "size": [128, 72]}));
    for g in ["ramp", "smpte_bars", "solid"] {
        person(&k, "place", json!({"source": {"kind": "generator", "generator": g, "duration": 1}, "mode": "append"}));
    }
    k
}
fn picture(name: &Path) {
    let img = pn_media::Image { w: 64, h: 36, px: vec![[0.5, 0.2, 0.1, 1.0]; 64 * 36], color_space: "srgb".into() };
    std::fs::write(name, pn_media::encode_image(&img, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
}
fn queued(k: &Kit, name: &str) -> Value {
    person(k, "render", json!({"op": "add", "path": k.dir.join(name), "settings": {"codec": "av1", "audio": "none"}, "start": false}))["job"].clone()
}
/// Until it is so, a minute at most.
fn until(what: &str, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(60), "{what}");
        std::thread::sleep(Duration::from_millis(50))
    }
}

// ------------------------------------------------------------------ out-remote
/// What other Macs read lies in a folder of the shared folder (films come into the folder itself), and nothing beside it is a link: a reader looks there for the rest
/// of a recording, and would follow it out of the folder.
#[test]
fn what_others_read_lies_in_a_folder_without_links() {
    let k = film("mend48-links");
    let dir = k.dir.join("storage");
    std::fs::create_dir_all(dir.join("foot")).unwrap();
    let (loose, kept) = (dir.join("loose.png"), dir.join("foot/kept.png"));
    picture(&loose);
    picture(&kept);
    let m = person(&k, "media_import", json!({"paths": [loose]}))["imported"][0]["id"].clone();
    person(&k, "place", json!({"source": {"media": m, "duration": 1}, "mode": "append"}));
    let e = format!("{:#}", k.run_as(&PERSON, "deliver", json!({"op": "dispatch", "job": queued(&k, "a.mp4"), "folder": dir})).unwrap_err());
    assert!(e.contains("loose.png") && e.contains("in a folder of it"), "{e}");
    person(&k, "history", json!({"op": "undo", "count": 3}));
    let m = person(&k, "media_import", json!({"paths": [kept]}))["imported"][0]["id"].clone();
    person(&k, "place", json!({"source": {"media": m, "duration": 1}, "mode": "append"}));
    // somebody has put a link beside it, where the sound of a recording would be looked for
    let mine = k.dir.join("mine.wav");
    std::fs::write(&mine, b"RIFF").unwrap();
    std::os::unix::fs::symlink(&mine, dir.join("foot/kept.wav")).unwrap();
    let e = format!("{:#}", k.run_as(&PERSON, "deliver", json!({"op": "dispatch", "job": queued(&k, "b.mp4"), "folder": dir})).unwrap_err());
    assert!(e.contains("kept.wav") && e.contains("is a link"), "{e}");
    std::fs::remove_file(dir.join("foot/kept.wav")).unwrap();
    person(&k, "deliver", json!({"op": "dispatch", "job": queued(&k, "c.mp4"), "folder": dir}));
}
/// What goes into a folder that others see of the media of a job is what renders it: not what people noted about it, nor proxies that the render does not read.
#[test]
fn what_people_wrote_about_footage_stays_here() {
    let k = film("mend48-notes");
    let dir = k.dir.join("storage");
    std::fs::create_dir_all(dir.join("foot")).unwrap();
    let f = dir.join("foot/a.png");
    picture(&f);
    let m = person(&k, "media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    let id: pn_base::Id = m.as_str().and_then(|s| s.trim_start_matches("media:").parse().ok()).or(m.as_u64()).unwrap();
    k.app.engine.doc.edit("notes", "", |p| {
        let x = p.media_mut(id)?;
        (x.notes, x.keywords, x.proxy_path) = ("the client is difficult".into(), vec!["secret word".into()], k.dir.join("proxy.mov").to_string_lossy().into_owned());
        Ok(())
    })
    .unwrap();
    person(&k, "place", json!({"source": {"media": m, "duration": 1}, "mode": "append"}));
    let sent = person(&k, "deliver", json!({"op": "dispatch", "job": queued(&k, "a.mp4"), "folder": dir}));
    let text = std::fs::read_to_string(dir.join("Pounce renders/jobs").join(sent["id"].as_str().unwrap()).join("project.pounce")).unwrap();
    for w in ["the client is difficult", "secret word", "proxy.mov"] {
        assert!(!text.contains(w), "the folder that others see has '{w}'");
    }
    assert!(text.contains("a.png"));
}
/// A link to nowhere under the name of the film has that name: the film comes under the next one, and the link stays as it was.
#[test]
fn a_link_to_nowhere_has_its_name() {
    let k = film("mend48-nowhere");
    let dir = k.dir.join("storage");
    std::fs::create_dir(&dir).unwrap();
    person(&k, "deliver", json!({"op": "dispatch", "job": queued(&k, "a.mp4"), "folder": dir}));
    std::os::unix::fs::symlink(k.dir.join("nowhere/a.mp4"), dir.join("a.mp4")).unwrap();
    let w = farm::Worker::start(k.app.engine.exporter.clone(), &dir, |_| {}).unwrap();
    until("it is done or has failed", || matches!(farm::jobs(&dir)[0].state, farm::State::Done(_) | farm::State::Failed(_)));
    drop(w);
    let farm::State::Done(o) = farm::jobs(&dir)[0].state.clone() else { panic!("{:?}", farm::jobs(&dir)[0].state) };
    assert_eq!(o.file, "a 2.mp4");
    assert!(dir.join("a 2.mp4").is_file() && std::fs::symlink_metadata(dir.join("a.mp4")).unwrap().file_type().is_symlink() && !k.dir.join("nowhere").exists());
}
/// A folder of a job that is a link leads elsewhere: neither recall nor retry writes or takes away anything there.
#[test]
fn a_job_that_is_a_link_is_none() {
    let k = film("mend48-job-link");
    let dir = k.dir.join("storage");
    std::fs::create_dir(&dir).unwrap();
    person(&k, "deliver", json!({"op": "dispatch", "job": queued(&k, "a.mp4"), "folder": dir}));
    let real = farm::jobs(&dir)[0].id.clone();
    let elsewhere = k.dir.join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    std::fs::copy(dir.join("Pounce renders/jobs").join(&real).join("job.json"), elsewhere.join("job.json")).unwrap();
    std::fs::write(elsewhere.join("failed-0.json"), "{}").unwrap();
    std::os::unix::fs::symlink(&elsewhere, dir.join("Pounce renders/jobs/other")).unwrap();
    for op in ["recall", "retry"] {
        let e = k.no("deliver", json!({"op": op, "id": "other", "folder": dir}));
        assert!(e.contains("no job other"), "{op}: {e}");
    }
    assert!(!elsewhere.join("cancel.json").exists() && elsewhere.join("failed-0.json").exists());
}
/// A job that somebody wrote by hand asks for an encrypted package: this Mac keeps no keys of a stranger's package in its keychain.
#[test]
fn a_mac_keeps_no_keys_for_strangers() {
    let k = film("mend48-keys");
    let dir = k.dir.join("storage");
    std::fs::create_dir(&dir).unwrap();
    let id = person(&k, "deliver", json!({"op": "dispatch", "job": queued(&k, "a.mp4"), "folder": dir}))["id"].as_str().unwrap().to_string();
    let f = dir.join("Pounce renders/jobs").join(&id).join("job.json");
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
    v["params"]["encrypt"] = json!(true);
    std::fs::write(&f, serde_json::to_vec(&v).unwrap()).unwrap();
    let w = farm::Worker::start(k.app.engine.exporter.clone(), &dir, |_| {}).unwrap();
    until("it was tried three times", || matches!(farm::jobs(&dir)[0].state, farm::State::Failed(_) | farm::State::Done(_)));
    drop(w);
    let farm::State::Failed(e) = farm::jobs(&dir)[0].state.clone() else { panic!("{:?}", farm::jobs(&dir)[0].state) };
    assert!(e.iter().all(|o| o.error.contains("keys of an encrypted package")), "{e:?}");
    assert!(!dir.join("a.mp4").exists());
}
/// A worker whose thread does not come back (storage that hangs, a render that does not end) holds nobody who stops it: the window drops it on its own thread.
#[test]
fn a_worker_is_stopped_in_a_few_seconds_whatever_it_does() {
    let k = film("mend48-stop");
    let dir = k.dir.join("storage");
    std::fs::create_dir(&dir).unwrap();
    person(&k, "deliver", json!({"op": "dispatch", "job": queued(&k, "a.mp4"), "folder": dir}));
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let tx = parking_lot::Mutex::new(Some(tx));
    // (what it tells hangs for 20 s, as storage that does not answer)
    let w = farm::Worker::start(k.app.engine.exporter.clone(), &dir, move |what| {
        if !what.is_empty() {
            tx.lock().take().map(|t| t.send(()));
            std::thread::sleep(Duration::from_secs(20))
        }
    })
    .unwrap();
    rx.recv_timeout(Duration::from_secs(60)).expect("it began the job");
    let t = Instant::now();
    let (done, ended) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        drop(w);
        let _ = done.send(());
    });
    assert!(ended.recv_timeout(Duration::from_secs(15)).is_ok(), "dropping it did not return");
    assert!(t.elapsed() < Duration::from_secs(8), "{:?}", t.elapsed());
}

// ------------------------------------------------------------------ out-dcp-kdm
/// A key for a window that is over opens nothing: it is refused, with what to give instead.
#[test]
fn a_key_for_a_time_that_is_over_is_none() {
    let k = film("mend48-kdm");
    let day = |n: i64| pn_base::sys::local_time(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64 + n * 86400)[..16].replace(' ', "T");
    let e = format!("{:#}", k.run_as(&PERSON, "deliver", json!({"op": "kdm", "path": k.dir.join("x.dcp"), "cert": k.dir.join("room1.pem"), "window": [day(-7), day(-1)]})).unwrap_err());
    assert!(e.contains("before now") && e.contains("ends later"), "{e}");
}

// ------------------------------------------------------------------ out-upload
fn rendered(k: &Kit, to: &Path, settings: Value) -> Value {
    let j = person(k, "render", json!({"op": "add", "path": to, "settings": settings}));
    let t = Instant::now();
    loop {
        let r = person(k, "job", json!({"op": "wait", "job": j["job"], "timeout": 5}));
        match r["state"].as_str() {
            Some("done") => return j,
            Some("failed" | "cancelled") => panic!("{r}"),
            _ => assert!(t.elapsed() < Duration::from_secs(180), "{r}"),
        }
    }
}
/// A cover is proposed where the job names none, once, as the page of a platform takes it (JPEG within 1280 × 720, under 2 MB), and said to be one; the cover
/// that a job names is the one in hand.
#[test]
fn a_cover_is_proposed_once_as_the_page_wants_it() {
    let k = film("mend48-cover");
    let f = k.dir.join("film.mp4");
    let j = rendered(&k, &f, json!({"codec": "av1", "audio": "none"}));
    let up = || person(&k, "deliver", json!({"op": "upload", "service": "youtube", "job": j["job"]}));
    let h = up();
    let c = h["cover"].as_str().unwrap().to_string();
    let b = std::fs::read(&c).unwrap();
    let img = pn_media::load_image(Path::new(&c)).unwrap();
    assert!(h["cover_proposed"] == json!(true) && b.starts_with(&[0xff, 0xd8]) && b.len() < 2 << 20 && img.w <= 1280 && img.h <= 720 && img.w > 0, "{h}");
    assert_eq!(up()["cover"].as_str(), Some(c.as_str()), "a second one was made");
    let own = k.dir.join("own.png");
    picture(&own);
    let j = rendered(&k, &k.dir.join("second.mp4"), json!({"codec": "av1", "audio": "none", "cover": own}));
    let h = person(&k, "deliver", json!({"op": "upload", "service": "youtube", "job": j["job"]}));
    assert!(h["cover"].as_str() == own.to_str() && h["cover_proposed"] == json!(false), "{h}");
}

// ------------------------------------------------------------------ collab-review-services
/// A marker of a comment is that comment's: changed words, an answer and its status change it, and no second one is made.
#[test]
fn a_marker_follows_its_comment() {
    let k = film("mend48-marker");
    let id = person(&k, "review", json!({"op": "add", "at": 1, "text": "too long", "author": "Ann"}))["id"].clone();
    person(&k, "review", json!({"op": "to_markers"}));
    person(&k, "review", json!({"op": "set", "id": id, "text": "far too long"}));
    person(&k, "review", json!({"op": "reply", "id": id, "text": "shorter now", "author": "Ben"}));
    person(&k, "review", json!({"op": "resolve", "id": id}));
    let r = person(&k, "review", json!({"op": "to_markers"}));
    assert_eq!(r["markers"], json!(0), "{r}");
    let s = k.p().active().unwrap().clone();
    assert_eq!(s.markers.len(), 1, "{:?}", s.markers.iter().map(|m| &m.note).collect::<Vec<_>>());
    assert_eq!((s.markers[0].note.as_str(), s.markers[0].color), ("far too long\nBen: shorter now", pn_model::LabelColor::Green));
    // one made before markers were linked is found by its time and words
    let k = film("mend48-marker-old");
    person(&k, "review", json!({"op": "add", "at": 1, "text": "loud", "author": "Ann"}));
    let t = k.p().active().unwrap().comments[0].t;
    k.app.engine.doc.edit("marker", "", |p| {
        let id = p.new_id();
        let s = p.active_sequence;
        p.seq_mut(s)?.markers.push(pn_model::Marker { id, t, name: "Ann".into(), note: "loud".into(), color: pn_model::LabelColor::Orange, ..Default::default() });
        Ok(())
    })
    .unwrap();
    person(&k, "review", json!({"op": "to_markers"}));
    assert_eq!(k.p().active().unwrap().markers.len(), 1);
}
