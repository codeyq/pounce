//! For studios and platforms (b-masters): what an AI did is in the film that it was done to, encrypted packages and their keys, Macs that render for others, pages of platforms,
//! comments of others. No network, no window, no device: processes of the test stand for other Macs, folders for shared storage, software encoders for the hardware.
mod common;
use common::*;
use pn_commands::{Ctx, doors::Door};
use pn_engine::farm;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant};

const PERSON: Ctx = Ctx { actor: "person", progress: &|_, _| {}, cancelled: &|| false };
fn person(k: &Kit, tool: &str, a: Value) -> Value {
    k.run_as(&PERSON, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
/// A timeline of three clips that a person made.
fn film(name: &str) -> Kit {
    film_of(name, [128, 72])
}
fn film_of(name: &str, size: [u32; 2]) -> Kit {
    let k = empty(name);
    person(&k, "project", json!({"op": "new", "name": "P", "rate": "24", "size": size}));
    person(&k, "timeline", json!({"op": "create", "name": "Film", "rate": "24", "size": size}));
    for g in ["ramp", "smpte_bars", "solid"] {
        person(&k, "place", json!({"source": {"kind": "generator", "generator": g, "duration": 1}, "mode": "append"}));
    }
    k
}
fn clips(k: &Kit) -> Vec<pn_model::Clip> {
    k.p().active().unwrap().video[0].clips.iter().map(|c| (**c).clone()).collect()
}
fn rendered(k: &Kit, to: &Path, settings: Value) -> Value {
    let j = k.ok("render", json!({"op": "add", "path": to, "settings": settings}));
    let t = Instant::now();
    loop {
        let r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 5}));
        match r["state"].as_str() {
            Some("done") => return r,
            Some("failed" | "cancelled") => panic!("{r}"),
            _ => assert!(t.elapsed() < Duration::from_secs(120), "{r}"),
        }
    }
}
#[test]
fn what_an_ai_did_stays_with_the_clip_and_is_in_the_film() {
    let k = film("masters-ai");
    let by = |k: &Kit| clips(k).iter().map(|c| c.by_ai.iter().map(|(w, d)| format!("{w}:{}", d.iter().cloned().collect::<Vec<_>>().join("+"))).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>();
    assert_eq!(by(&k), ["", "", ""], "a person made it");
    // an agent changes the look of the second one; those that only move with it have nothing done to them
    let id = clips(&k)[1].id;
    k.ok("param_set", json!({"target": format!("clip:{id}"), "values": {"opacity": 50}}));
    k.ok("trim", json!({"op": "ripple", "clip": format!("clip:{id}"), "edge": "tail", "delta": -0.5}));
    k.ok("grade", json!({"op": "reset", "clips": [format!("clip:{id}")]}));
    k.ok("fx", json!({"op": "add", "target": format!("clip:{id}"), "type": "glow"}));
    assert_eq!(by(&k)[1], "t:cut+effects+picture");
    assert_eq!((by(&k)[0].as_str(), by(&k)[2].as_str()), ("", ""));
    // a person cuts it: both parts are still what an agent made; undo takes it back with what was done
    let at = clips(&k)[1].start.secs() + 0.25;
    person(&k, "edit", json!({"op": "split", "at": at}));
    assert_eq!(by(&k), ["", "t:cut+effects+picture", "t:cut+effects+picture", ""]);
    for _ in 0..4 {
        person(&k, "history", json!({"op": "undo"}));
    }
    assert_eq!(by(&k), ["", "", ""]);
    (0..4).for_each(|_| _ = person(&k, "history", json!({"op": "redo"})));
    // saved with the project
    let f = k.dir.join("p.pounce");
    person(&k, "project", json!({"op": "save_as", "path": f}));
    let back = pn_model::serialize::load_project(&f).unwrap();
    assert_eq!(back.active().unwrap().video[0].clips[1].by_ai, clips(&k)[1].by_ai);
    let said = k.ok("deliver", json!({"op": "credentials"}));
    // (the two parts of the picture, and the two of its sound, which the trim cut too)
    assert_eq!((said["clips"].as_array().unwrap().len(), said["clips"][0]["by"]["t"].as_array().unwrap().len()), (4, 3), "{said}");
    // the film says nothing of it, unless it is asked to
    let (quiet, film) = (k.dir.join("quiet.mp4"), k.dir.join("film.mp4"));
    let set = |on: bool, name: &str| json!({"codec": "av1", "audio": "none", "credentials": on, "credentials_name": name});
    rendered(&k, &quiet, set(false, "Nobody"));
    assert_eq!(k.ok("deliver", json!({"op": "credentials", "path": quiet}))["credentials"], Value::Null);
    rendered(&k, &film, set(true, ""));
    let c = k.ok("deliver", json!({"op": "credentials", "path": film}))["credentials"].clone();
    assert_eq!((&c["unchanged"], &c["signature"], &c["signer_known"], &c["name"]), (&json!(true), &json!(true), &json!(false), &json!("")), "{c}");
    let did: Vec<(String, String)> = c["did"].as_array().unwrap().iter().map(|d| (d["by"].as_str().unwrap().into(), d["what"].as_str().unwrap().into())).collect();
    for w in ["Effects", "Place, size and movement of the picture", "Chosen, placed and cut"] {
        assert!(did.contains(&("t".into(), w.into())), "{did:?}");
    }
    // when it was done: from the second clip on, half a second
    let span = &c["did"].as_array().unwrap().iter().find(|d| d["what"] == "Effects").unwrap()["seconds"];
    assert_eq!(span, &json!([[1.0, 1.5]]), "{c}");
    // nothing of this Mac or of who sits at it
    let b = std::fs::read(&film).unwrap();
    let text = String::from_utf8_lossy(&b);
    for w in [std::env::var("USER").unwrap(), pn_base::sys::host_name(), k.dir.display().to_string(), "Film".into(), "ramp".into()] {
        assert!(!text.contains(&w), "{w}");
    }
    let named = k.dir.join("named.mp4");
    rendered(&k, &named, set(true, "A. Person"));
    assert_eq!(k.ok("deliver", json!({"op": "credentials", "path": named}))["credentials"]["name"], "A. Person");
    // where it cannot be written it is refused, and what is refused says what would do
    assert!(k.no("render", json!({"op": "add", "path": k.dir.join("x.webm"), "settings": {"codec": "vp9", "audio": "none", "credentials": true}})).contains(".mov and .mp4"));
}
/// Networks that settings ask for, and those that a command asked, are said like agents.
#[test]
fn networks_are_named_too() {
    let k = film("masters-net");
    let id = clips(&k)[0].id;
    person(&k, "fx", json!({"op": "add", "target": format!("clip:{id}"), "type": "detail_recovery"}));
    let film = |k: &Kit| k.ok("deliver", json!({"op": "credentials"}))["film"].clone();
    assert_eq!(film(&k), json!([]), "a series is no network");
    let fx = clips(&k)[0].fx[0].id;
    person(&k, "param_set", json!({"target": format!("fx:{fx}"), "values": {"method": "network"}}));
    let f = film(&k);
    assert_eq!((&f[0]["what"], &f[0]["seconds"]), (&json!("detail"), &json!([[0.0, 1.0]])), "{f}");
    assert!(f[0]["by"].as_str().unwrap().contains("network"));
    // a command that works with one, called by a person: what it made of the clip is noted
    let (q, c) = (k.p().active().unwrap().id, clips(&k)[2].id);
    pn_model::by_ai::with(Some(("macOS (Vision)", "picture")), || {
        pn_model::acting_as("person", || k.app.engine.doc.edit("Reframe", "", |p| { p.clip_mut(q, c)?.reverse = true; Ok(()) })).unwrap()
    });
    assert_eq!(clips(&k)[2].by_ai, [("macOS (Vision)".to_string(), ["picture".to_string()].into())].into());
}

// ------------------------------------------------------------------ cinemas
fn device(dir: &Path) -> (pn_base::sys::keys::Key, PathBuf) {
    use pn_base::sys::keys::*;
    let (k, top) = (Key::make(Kind::Rsa).unwrap(), Key::make(Kind::Rsa).unwrap());
    let n = |cn: &str| vec![("CN".to_string(), cn.to_string())];
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let c = certificate(&k.public(), &Wanted { of: &n("SM.Room 1"), from: &n("maker"), valid: (now - 5 * 86400, now + 86400 * 400), authority: None, purposes: &[] }, &top).unwrap();
    let f = dir.join("room1.pem");
    std::fs::write(&f, to_pem(&c, "CERTIFICATE")).unwrap();
    (k, f)
}
#[test]
fn a_cinema_opens_an_encrypted_film_in_its_days() {
    let k = empty("masters-kdm");
    person(&k, "project", json!({"op": "new", "name": "P", "rate": "24", "size": [1998, 1080]}));
    person(&k, "timeline", json!({"op": "create", "name": "Secret", "rate": "24", "size": [1998, 1080]}));
    person(&k, "place", json!({"source": {"kind": "generator", "generator": "ramp", "duration": 1}, "mode": "append"}));
    let dir = k.dir.join("Secret.dcp");
    rendered(&k, &dir, json!({"package": "dcp", "encrypt": true, "audio": "pcm24", "audio_channels": "timeline", "rate": "24"}));
    let (key, cert) = device(&k.dir);
    let day = |n: i64| pn_base::sys::local_time(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64 + n * 86400)[..16].replace(' ', "T");
    let ask = json!({"op": "kdm", "path": dir, "cert": cert, "window": [day(-1) , day(7)], "to": k.dir.join("room1.xml")});
    // an agent does not give keys away by itself
    let e = k.no("deliver", ask.clone());
    assert!(e.contains("a person decides about that") && e.contains("the encrypted film Secret.dcp"), "{e}");
    assert!(!k.dir.join("room1.xml").exists());
    // (and not wrapped in something else)
    assert!(k.no("batch", json!({"ops": [{"tool": "deliver", "args": ask}]})).contains("a person decides"));
    let m = person(&k, "deliver", ask.clone());
    assert_eq!((m["title"].as_str(), m["device"].as_str(), m["keys"].as_i64()), (Some("Secret"), Some("CN=SM.Room 1"), Some(2)), "{m}");
    let text = std::fs::read_to_string(k.dir.join("room1.xml")).unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    let o = pn_media::kdm::open(&text, &key, now).unwrap();
    assert!(o.keys.len() == 2 && pn_media::kdm::open(&text, &key, now + 8 * 86400).unwrap_err().contains("were good until") && pn_media::kdm::open(&text, &key, now - 2 * 86400).is_err());
    // what plays it: the pictures open with the keys of the message, and were made of the timeline
    let mxf = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).find(|p| p.file_name().unwrap().to_string_lossy().starts_with("j2c")).unwrap();
    assert!(pn_demux::open(&mxf).is_err() || !std::fs::read(&mxf).unwrap().windows(4).any(|w| w == [0xff, 0x4f, 0xff, 0x51]), "codestreams can be read");
    // no key is in the project, its file, the log of the job or the settings
    let f = k.dir.join("p.pounce");
    person(&k, "project", json!({"op": "save_as", "path": f}));
    let log = k.ok("job", json!({"op": "list"})).to_string() + &std::fs::read_to_string(&f).unwrap() + &format!("{o:?}");
    for x in &o.keys {
        let (h, b) = (x.secret().iter().map(|b| format!("{b:02x}")).collect::<String>(), pn_base::base64_encode(x.secret()));
        assert!(!log.contains(&h) && !log.contains(&b));
    }
    // signed by a chain of the person's own; a message that is there is replaced only when that is asked
    let mine = pn_dcp::sign::Signer::make().unwrap();
    let (chain, own) = mine.secret();
    let (c, kf) = (k.dir.join("mine.pem"), k.dir.join("mine.der"));
    std::fs::write(&c, chain).unwrap();
    std::fs::write(&kf, own).unwrap();
    let mut a = ask.clone();
    a["signer"] = json!([c, kf]);
    let e = format!("{:#}", k.run_as(&PERSON, "deliver", a.clone()).unwrap_err());
    assert!(e.contains("exists") || e.contains("overwrite"), "{e}");
    a["overwrite"] = json!(true);
    person(&k, "deliver", a.clone());
    let again = std::fs::read_to_string(k.dir.join("room1.xml")).unwrap();
    assert!(again.contains(&pn_base::base64_encode(&mine.chain[0].der)) && !text.contains(&pn_base::base64_encode(&mine.chain[0].der)));
    assert!(pn_media::kdm::open(&again, &key, now).is_ok());
    a["signer"] = json!([c, k.dir.join("room1.pem")]);
    assert!(k.run_as(&PERSON, "deliver", a).is_err(), "a key that belongs to none of them");
    // a package that everybody can play has no keys
    let open = k.dir.join("Open.dcp");
    rendered(&k, &open, json!({"package": "dcp", "audio": "pcm24", "audio_channels": "timeline", "rate": "24"}));
    let mut a = ask.clone();
    (a["path"], a["to"]) = (json!(open), json!(k.dir.join("o.xml")));
    assert!(k.run_as(&PERSON, "deliver", a).unwrap_err().to_string().contains("is not encrypted"));
    let mut a = ask;
    (a["window"], a["to"]) = (json!([day(7), day(-1)]), json!(k.dir.join("o.xml")));
    assert!(k.run_as(&PERSON, "deliver", a).unwrap_err().to_string().contains("the end comes after"));
}

// ------------------------------------------------------------------ other Macs
/// Stands for Pounce on another Mac: it renders for the folder until a file says stop, or two minutes are over. "dies": it is gone in the middle of its first job.
#[test]
fn a_mac_that_renders() {
    let Some(dir) = std::env::var_os("MASTERS_NODE").map(PathBuf::from) else { return };
    let how = std::env::var("MASTERS_HOW").unwrap_or_default();
    if !how.is_empty() {
        pn_model::claims::another_computer(&how)
    }
    let e = pn_engine::Engine::new();
    let w = farm::Worker::start(e.exporter.clone(), &dir, |_| {}).unwrap();
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(120) && !dir.join("stop").exists() {
        if std::env::var_os("MASTERS_DIES").is_some() && farm::jobs(&dir).iter().any(|j| matches!(j.state, farm::State::Rendering(..))) {
            std::process::exit(3)
        }
        std::thread::sleep(Duration::from_millis(20))
    }
    drop(w)
}
struct Mac(Child);
impl Drop for Mac {
    fn drop(&mut self) {
        // (it ends by itself: the file says so, and its own limit)
        let t = Instant::now();
        while self.0.try_wait().is_ok_and(|s| s.is_none()) && t.elapsed() < Duration::from_secs(130) {
            std::thread::sleep(Duration::from_millis(50))
        }
    }
}
fn mac(dir: &Path, dies: bool) -> Mac {
    let mut c = Command::new(std::env::current_exe().unwrap());
    c.args(["--exact", "a_mac_that_renders", "--test-threads=1", "-q"]).env("MASTERS_NODE", dir).env("POUNCE_HOME", dir.join("home"));
    if dies {
        c.env("MASTERS_DIES", "1");
    }
    Mac(c.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap())
}
/// Until it is so, two minutes at most.
fn until(what: &str, f: impl Fn() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(120), "{what}");
        std::thread::sleep(Duration::from_millis(50))
    }
}
#[test]
fn two_macs_on_one_storage_make_the_same_film() {
    // (long enough that two Macs that both took one would both be at it)
    let k = film_of("masters-farm", [1280, 720]);
    let dir = k.dir.join("storage");
    std::fs::create_dir(&dir).unwrap();
    let set = json!({"codec": "av1", "audio": "none"});
    let here = k.dir.join("here.mp4");
    rendered(&k, &here, set.clone());
    let queue = |n: &str| k.ok("render", json!({"op": "add", "path": k.dir.join(n), "settings": set, "start": false}))["job"].as_str().unwrap().to_string();
    let ids: Vec<String> = ["a.mp4", "b.mp4", "c.mp4"].iter().map(|n| k.ok("deliver", json!({"op": "dispatch", "job": queue(n), "folder": dir}))["id"].as_str().unwrap().to_string()).collect();
    assert!(farm::jobs(&dir).iter().all(|j| j.state == farm::State::Waiting), "nobody renders by itself");
    // one Mac is gone in the middle of its first job; two others do all of them
    let gone = mac(&dir, true);
    drop(gone);
    let macs = [mac(&dir, false), mac(&dir, false)];
    until("two Macs say that they are there", || farm::nodes(&dir).iter().filter(|n| n.there).count() == 2);
    until("all three are done", || farm::jobs(&dir).iter().all(|j| matches!(j.state, farm::State::Done(_))));
    let s = k.ok("deliver", json!({"op": "nodes", "folder": dir}));
    assert_eq!((s["jobs"].as_array().unwrap().len(), s["jobs"][0]["state"].as_str()), (3, Some("done")), "{s}");
    let film = std::fs::read(&here).unwrap();
    for n in ["a.mp4", "b.mp4", "c.mp4"] {
        assert!(std::fs::read(dir.join(n)).unwrap() == film, "{n} is another film than the one that was rendered here");
    }
    assert_eq!(std::fs::read_dir(&dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".mp4")).count(), 3, "each of them once");
    assert!(k.no("deliver", json!({"op": "recall", "id": ids[0], "folder": dir})).contains("rendered already"));
    std::fs::write(dir.join("stop"), "").unwrap();
    drop(macs);
    // a job that another Mac has taken is not taken from it as long as it is there
    std::fs::remove_file(dir.join("stop")).unwrap();
    let d = k.ok("deliver", json!({"op": "dispatch", "job": queue("d.mp4"), "folder": dir}))["id"].as_str().unwrap().to_string();
    let me = pn_model::claims::Who::me("another Mac", "");
    let held = pn_model::claims::take(&dir.join("Pounce renders/jobs").join(&d).join("taken.json"), &me, &json!({"progress": 0.5})).unwrap().unwrap();
    let other = mac(&dir, false);
    until("the other Mac is there", || farm::nodes(&dir).iter().any(|n| n.there && !n.mine));
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(3) {
        held.beat();
        std::thread::sleep(Duration::from_millis(100))
    }
    assert!(!dir.join("d.mp4").exists() && farm::nodes(&dir).iter().filter(|n| n.there).all(|n| n.doing.is_empty()), "{:?}", farm::nodes(&dir));
    drop(held);
    until("it is rendered once it is free", || dir.join("d.mp4").exists());
    std::fs::write(dir.join("stop"), "").unwrap();
    drop(other)
}
/// A job that cannot be done is tried, said, and tried again when somebody asks; nothing outside of the folder is read or written for it.
#[test]
fn what_another_mac_does_not_do() {
    let k = film("masters-farm-no");
    let dir = k.dir.join("storage");
    std::fs::create_dir(&dir).unwrap();
    // footage that other Macs do not see
    let far = k.dir.join("far.png");
    let img = pn_media::Image { w: 64, h: 36, px: vec![[0.5, 0.2, 0.1, 1.0]; 64 * 36], color_space: "srgb".into() };
    std::fs::write(&far, pn_media::encode_image(&img, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
    let m = k.ok("media_import", json!({"paths": [far]}))["imported"][0]["id"].clone();
    k.ok("place", json!({"source": {"media": m, "duration": 1}, "mode": "append"}));
    let job = k.ok("render", json!({"op": "add", "path": k.dir.join("a.mp4"), "settings": {"codec": "av1", "audio": "none"}, "start": false}))["job"].clone();
    let send = || k.run("deliver", json!({"op": "dispatch", "job": job, "folder": dir}));
    let e = format!("{:#}", send().unwrap_err());
    assert!(e.contains("far.png") && e.contains("read nothing else"), "{e}");
    k.ok("history", json!({"op": "undo", "count": 3}));
    let job = k.ok("render", json!({"op": "add", "path": k.dir.join("b.mp4"), "settings": {"codec": "av1", "audio": "none"}, "start": false}))["job"].clone();
    let id = k.ok("deliver", json!({"op": "dispatch", "job": job, "folder": dir}))["id"].as_str().unwrap().to_string();
    // somebody writes another place into the job, and a file of this Mac into its project
    let at = dir.join("Pounce renders/jobs").join(&id);
    let good = std::fs::read_to_string(at.join("job.json")).unwrap();
    for (what, bad) in [("the name of the film is none", good.replace("\"b.mp4\"", "\"../b.mp4\"")), ("another version", good.replace("\"version\": \"", "\"version\": \"9"))] {
        std::fs::write(at.join("job.json"), bad).unwrap();
        let w = farm::Worker::start(k.app.engine.exporter.clone(), &dir, |_| {}).unwrap();
        until("it was tried three times", || matches!(farm::jobs(&dir)[0].state, farm::State::Failed(_)));
        drop(w);
        let farm::State::Failed(v) = farm::jobs(&dir)[0].state.clone() else { panic!() };
        assert!(v.len() == farm::TRIES && v.iter().all(|o| o.error.contains(what)), "{v:?}");
        assert!(!dir.join("b.mp4").exists() && !k.dir.join("b.mp4").exists() && !at.join("b.mp4").exists());
        k.ok("deliver", json!({"op": "retry", "id": id, "folder": dir}));
        assert_eq!(farm::jobs(&dir)[0].state, farm::State::Waiting);
    }
    std::fs::write(at.join("job.json"), &good).unwrap();
    k.ok("deliver", json!({"op": "recall", "id": id, "folder": dir}));
    assert_eq!(farm::jobs(&dir)[0].state, farm::State::Cancelled);
    assert!(k.no("deliver", json!({"op": "retry", "id": "../../x", "folder": dir})).contains("no job"));
}
/// A Mac renders for others when its person has said so, and not a moment longer.
#[test]
fn only_the_person_lends_their_mac() {
    let k = film("masters-lend");
    let dir = k.dir.join("storage");
    std::fs::create_dir(&dir).unwrap();
    let job = k.ok("render", json!({"op": "add", "path": k.dir.join("a.mp4"), "settings": {"codec": "av1", "audio": "none"}, "start": false}))["job"].clone();
    k.ok("deliver", json!({"op": "dispatch", "job": job, "folder": dir}));
    let quiet = || { std::thread::sleep(Duration::from_millis(2500)); farm::jobs(&dir)[0].state == farm::State::Waiting && farm::nodes(&dir).is_empty() };
    k.app.follow_nodes(&dir.to_string_lossy());
    assert!(quiet(), "a folder in the settings is no yes");
    let e = k.no("deliver", json!({"op": "node_add", "folder": dir}));
    assert!(e.contains("only the person"), "{e}");
    assert!(quiet());
    k.app.doors.set(&[Door::Nodes]);
    k.app.follow_nodes(&dir.to_string_lossy());
    until("it renders", || matches!(farm::jobs(&dir)[0].state, farm::State::Done(_)));
    k.app.doors.set(&[]);
    k.app.follow_nodes(&dir.to_string_lossy());
    assert!(farm::nodes(&dir).iter().all(|n| !n.there), "{:?}", farm::nodes(&dir));
}

// ------------------------------------------------------------------ platforms and people
#[test]
fn a_platform_gets_nothing_and_the_person_has_everything_in_hand() {
    let k = film("masters-upload");
    for (at, t) in [(0.0, "Start"), (1.5, "冰川")] {
        person(&k, "marker", json!({"op": "add", "at": at, "role": "chapter", "title": t}));
    }
    let f = k.dir.join("film.mp4");
    let j = rendered(&k, &f, json!({"codec": "av1", "audio": "none", "chapters": true, "metadata": [["title", "My film"], ["description", "About it."]]}));
    let job = j["job"].as_str().map(str::to_string).unwrap_or_else(|| format!("job:{}", j["id"]));
    let a = |x: Value| { let mut v = json!({"op": "upload", "service": "youtube"}); v.as_object_mut().unwrap().extend(x.as_object().unwrap().clone()); k.ok("deliver", v) };
    let h = a(json!({"job": job}));
    assert_eq!((h["movie"].as_str(), h["text"].as_str(), &h["sent"]), (f.to_str(), Some("About it.\n\n0:00 Start\n0:01 冰川"), &json!(false)), "{h}");
    assert_eq!((h["page"].as_str(), h["presets"].as_array().unwrap().is_empty()), (Some("https://studio.youtube.com/"), false));
    // of a movie alone: its own chapters; words that are given stand before them
    let h = a(json!({"path": f, "title": "Other", "text": "Words"}));
    assert_eq!((h["title"].as_str(), h["text"].as_str()), (Some("Other"), Some("Words\n\n0:00 Start\n0:01 冰川")), "{h}");
    assert!(k.no("deliver", json!({"op": "upload", "service": "youtube", "job": "job:99"})).contains("not rendered yet"));
}
#[test]
fn comments_go_both_ways() {
    let (a, b) = (film("masters-review-a"), film("masters-review-b"));
    let dir = a.dir.join("seen by both");
    std::fs::create_dir(&dir).unwrap();
    let sync = |k: &Kit, x: Value| { let mut v = json!({"op": "sync", "folder": dir}); v.as_object_mut().unwrap().extend(x.as_object().unwrap().clone()); person(k, "review", v) };
    let film = a.dir.join("v1.mp4");
    std::fs::write(&film, vec![7u8; 5000]).unwrap();
    let id = person(&a, "review", json!({"op": "add", "at": 1, "text": "too long", "author": "Ann"}))["id"].clone();
    let r = sync(&a, json!({"movie": [film]}));
    assert_eq!((r["version"].as_str(), r["comments"].as_i64()), (Some("v1.mp4"), Some(1)), "{r}");
    assert_eq!(std::fs::read(dir.join("v1.mp4")).unwrap(), vec![7u8; 5000]);
    // the other side answers, writes one of its own and settles the first
    assert_eq!(sync(&b, json!({}))["added"], 1);
    let theirs = b.p().active().unwrap().comments[0].uid.clone();
    person(&b, "review", json!({"op": "reply", "id": theirs, "text": "shorter now", "author": "Ben"}));
    person(&b, "review", json!({"op": "add", "at": 2, "text": "loud", "author": "Ben"}));
    person(&b, "review", json!({"op": "resolve", "id": theirs}));
    assert_eq!(sync(&b, json!({"markers": true}))["markers"], 2);
    let r = sync(&a, json!({"movie": [film]}));
    assert_eq!((r["added"].as_i64(), r["comments"].as_i64(), r["open"].as_i64()), (Some(1), Some(2), Some(1)), "{r}");
    let c = a.p().active().unwrap().comments.clone();
    let first = c.iter().find(|c| id.as_str().unwrap().ends_with(&c.uid)).unwrap();
    assert!(first.resolved && first.replies.len() == 1 && first.replies[0].text == "shorter now");
    // opened again here: that goes there too; words that both have changed are both there
    person(&a, "review", json!({"op": "resolve", "id": id, "on": false}));
    person(&a, "review", json!({"op": "set", "id": id, "text": "far too long"}));
    person(&b, "review", json!({"op": "set", "id": theirs, "text": "a bit long"}));
    sync(&a, json!({}));
    sync(&b, json!({}));
    sync(&a, json!({}));
    for k in [&a, &b] {
        let c = k.p().active().unwrap().comments.iter().find(|c| c.uid == theirs).unwrap().clone();
        let words: Vec<&str> = std::iter::once(c.text.as_str()).chain(c.replies.iter().map(|r| r.text.as_str())).collect();
        assert!(!c.resolved && words.contains(&"far too long") && words.contains(&"a bit long"), "{c:?}");
    }
    // once more changes nothing, and the same version is there once
    assert_eq!((sync(&a, json!({}))["added"].clone(), sync(&b, json!({}))["added"].clone()), (json!(0), json!(0)));
    assert_eq!(std::fs::read_dir(&dir).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "mp4")).count(), 1);
    // a service that is away: it is said, and what is here stays
    let e = format!("{:#}", a.run_as(&Ctx { cancelled: &|| true, ..PERSON }, "review", json!({"op": "sync", "folder": a.dir.join("away")})).unwrap_err());
    assert!(e.contains("cancelled") && a.p().active().unwrap().comments.len() == 2, "{e}");
}
