//! `media_release eject`: what goes out, what stays and why. The volumes and the system are those of the test; nothing here touches a disk.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::disks::Disks;
use pn_engine::files::{Volume, VolumeKind};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, Instant};

struct Fake {
    vols: parking_lot::Mutex<Vec<Volume>>,
    asked: parking_lot::Mutex<Vec<String>>,
    /// What the system says instead of letting go.
    says: parking_lot::Mutex<Option<String>>,
}
impl Disks for Fake {
    fn volumes(&self) -> Vec<Volume> {
        self.vols.lock().clone()
    }
    fn unmount(&self, v: &Volume) -> Result<(bool, String)> {
        self.asked.lock().push(v.path.clone());
        if let Some(s) = self.says.lock().clone() {
            return Ok((false, s));
        }
        self.vols.lock().retain(|x| x.path != v.path);
        Ok((true, String::new()))
    }
}
struct T {
    app: Arc<App>,
    fake: Arc<Fake>,
    dir: PathBuf,
    _home: Home,
}
impl Drop for T {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn wav(seconds: usize) -> Vec<u8> {
    let data = vec![0u8; 96000 * seconds];
    let mut w = b"RIFF".to_vec();
    w.extend((36 + data.len() as u32).to_le_bytes());
    w.extend(b"WAVEfmt ");
    w.extend(16u32.to_le_bytes());
    w.extend([1, 0, 1, 0]);
    w.extend(48000u32.to_le_bytes());
    w.extend(96000u32.to_le_bytes());
    w.extend([2, 0, 16, 0]);
    w.extend(b"data");
    w.extend((data.len() as u32).to_le_bytes());
    w.extend(data);
    w
}
impl T {
    /// CARD with three sounds, WORK, and an internal disk.
    fn new(name: &str) -> T {
        let home = Home::new();
        let dir = std::env::temp_dir().join(format!("pounce-eject-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["CARD/DCIM", "WORK", "INNER"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        let dir = dir.canonicalize().unwrap();
        for n in ["a", "b", "c"] {
            std::fs::write(dir.join(format!("CARD/DCIM/{n}.wav")), wav(20)).unwrap();
        }
        let vol = |n: &str, kind| Volume { path: dir.join(n).to_string_lossy().into_owned(), name: n.into(), kind, total: 1 << 30, free: 1 << 29, read_only: false, fs: "exfat".into(), card: None };
        let vols = vec![vol("CARD", VolumeKind::External), vol("WORK", VolumeKind::Network), vol("INNER", VolumeKind::Internal)];
        let fake = Arc::new(Fake { vols: vols.into(), asked: Default::default(), says: Default::default() });
        let app = App::new(Engine::new());
        app.engine.files.set_disks(fake.clone());
        app.engine.sound.set_silent();
        T { app, fake, dir, _home: home }
    }
    fn at(&self, n: &str) -> String {
        self.dir.join(n).to_string_lossy().into_owned()
    }
    fn call(&self, tool: &str, a: Value) -> Value {
        self.app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json
    }
    fn eject(&self, n: &str) -> Result<Value> {
        self.app.call(&Ctx::none(), "media_release", json!({"volume": self.at(n), "eject": true})).map(|o| o.json)
    }
    /// As an agent, without a window.
    fn agent(&self, tool: &str, a: Value) -> Result<Value> {
        self.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a).map(|o| o.json)
    }
    fn asked(&self) -> usize {
        self.fake.asked.lock().len()
    }
}
#[test]
fn a_volume_that_nothing_uses_goes_out() {
    let t = T::new("goes");
    t.call("media_import", json!({"paths": [t.at("CARD")]}));
    let v = t.eject("CARD").unwrap();
    assert!(v["ok"] == true && v["ejected"] == "CARD" && v["busy"].as_array().unwrap().is_empty(), "{v}");
    assert_eq!(v["released"].as_array().unwrap().len(), 3);
    assert_eq!(*t.fake.asked.lock(), [t.at("CARD")], "asked once, for this volume alone");
    // and everybody sees it
    let l = t.call("media_browse", json!({"op": "volumes"}));
    assert!(!l.to_string().contains("CARD"), "{l}");
    let until = Instant::now() + Duration::from_secs(5);
    while t.app.engine.files.volumes().is_none_or(|v| v.iter().any(|v| v.name == "CARD")) {
        assert!(Instant::now() < until, "the list of volumes still has it");
        std::thread::sleep(Duration::from_millis(5));
    }
}
#[test]
fn what_is_played_from_it_stays() {
    let t = T::new("played");
    t.call("media_import", json!({"paths": [t.at("CARD")]}));
    let media = *t.app.engine.doc.snapshot().media.keys().next().unwrap();
    t.call("timeline", json!({"op": "from_media", "name": "T", "media": [format!("media:{media}")]}));
    t.app.engine.playback.set_loop(true);
    t.app.engine.playback.play(1.0);
    let v = t.eject("CARD").unwrap();
    assert!(v["ok"] == false && v["ejected"].is_null(), "{v}");
    assert_eq!((v["busy"][0]["what"].as_str(), v["busy"][0]["state"].as_str()), (Some("timeline"), Some("playing")), "{v}");
    assert!(v["busy"][0]["why"].as_str().unwrap().contains("pause"), "{v}");
    assert_eq!(t.asked(), 0, "the system was not asked");
    t.app.engine.playback.pause();
    let v = t.eject("CARD").unwrap();
    assert!(v["ok"] == true && v["ejected"] == "CARD", "{v}");
}
/// The card that is read and the disk that is written stay while a copy runs, with how far it is.
#[test]
fn what_is_copied_from_or_to_it_stays() {
    let t = T::new("copied");
    let (go, at) = (AtomicBool::new(false), AtomicBool::new(false));
    std::thread::scope(|s| {
        let (app, go, at) = (t.app.clone(), &go, &at);
        let (from, to) = (t.at("CARD"), t.at("WORK"));
        let h = s.spawn(move || {
            let progress = |_: f64, note: &str| {
                // held in the second file
                if note.contains("b.wav") {
                    at.store(true, SeqCst);
                    while !go.load(SeqCst) {
                        std::thread::sleep(Duration::from_millis(2));
                    }
                }
            };
            app.call(&Ctx { progress: &progress, ..Ctx::none() }, "media_ingest", json!({"paths": [from], "to": to})).map(|o| o.json)
        });
        let until = Instant::now() + Duration::from_secs(20);
        while !at.load(SeqCst) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(2));
        }
        let (a, b) = (t.eject("CARD").unwrap(), t.eject("WORK").unwrap());
        let asked = t.asked();
        go.store(true, SeqCst);
        let r = h.join().unwrap().unwrap();
        assert_eq!(r["copied"], 3, "{r}");
        for (v, dir) in [(a, "from"), (b, "to")] {
            assert!(v["ok"] == false && v["ejected"].is_null(), "{v}");
            let x = &v["busy"][0];
            assert_eq!((x["what"].as_str(), x["state"].as_str(), x["direction"].as_str()), (Some("copy"), Some("copying"), Some(dir)), "{v}");
            assert_eq!((x["done"].as_u64(), x["of"].as_u64()), (Some(1), Some(3)), "{v}");
            assert!(x["why"].as_str().unwrap().contains("1 of 3") && x["why"].as_str().unwrap().contains("cancel"), "{v}");
        }
        assert_eq!(asked, 0, "the system was not asked");
    });
    // over: both go
    for n in ["CARD", "WORK"] {
        let v = t.eject(n).unwrap();
        assert!(v["ok"] == true && v["ejected"] == n, "{v}");
    }
}
/// A copy that failed or was cancelled holds nothing.
#[test]
fn a_copy_that_ended_badly_holds_nothing() {
    let t = T::new("ended");
    let cancelled = || true;
    let r = t.app.call(&Ctx { cancelled: &cancelled, ..Ctx::none() }, "media_ingest", json!({"paths": [t.at("CARD")], "to": t.at("WORK")}));
    assert!(r.is_err(), "cancelled");
    std::fs::write(t.at("WORK/blocked"), b"").unwrap();
    assert!(t.app.call(&Ctx::none(), "media_ingest", json!({"paths": [t.at("CARD")], "to": t.at("WORK/blocked")})).is_err());
    assert_eq!(t.eject("CARD").unwrap()["ok"], true);
}
#[test]
fn what_the_system_says_is_told() {
    let t = T::new("system");
    t.call("media_import", json!({"paths": [t.at("CARD")]}));
    *t.fake.says.lock() = Some("Volume CARD failed to unmount: dissented by PID 77 (Finder)".into());
    let v = t.eject("CARD").unwrap();
    assert!(v["ok"] == false && v["ejected"].is_null(), "{v}");
    assert_eq!(v["busy"][0]["state"], "system", "{v}");
    assert!(v["busy"][0]["why"].as_str().unwrap().contains("Finder"), "{v}");
    // Pounce itself has let go, and asked once
    assert_eq!((v["released"].as_array().unwrap().len(), t.asked()), (3, 1));
    *t.fake.says.lock() = None;
    assert_eq!(t.eject("CARD").unwrap()["ok"], true);
}
#[test]
fn what_is_needed_stays() {
    use pn_commands::tools::release::{Kept, Stays, stays};
    let t = T::new("needed");
    t.call("project", json!({"op": "save_as", "path": t.at("WORK/film.pounce")}));
    let e = format!("{:#}", t.eject("WORK").unwrap_err());
    assert!(e.contains("the project is on it"), "{e}");
    assert!(matches!(stays(&t.app, Path::new(&t.at("WORK"))), Some(Stays::Kept { what: Kept::Project, .. })));
    let e = format!("{:#}", t.eject("INNER").unwrap_err());
    assert!(e.contains("internal"), "{e}");
    assert!(matches!(stays(&t.app, Path::new(&t.at("INNER"))), Some(Stays::Internal(n)) if n == "INNER"));
    let e = format!("{:#}", t.eject("CARD/DCIM").unwrap_err());
    assert!(e.contains("not a volume"), "{e}");
    assert!(stays(&t.app, Path::new(&t.at("CARD"))).is_none());
    assert_eq!(t.asked(), 0);
}
/// The settings of this Mac as they stand in `agent_rights`.
struct Rights(parking_lot::Mutex<&'static str>);
impl pn_commands::tools::prefs::PrefsHost for Rights {
    fn list(&self) -> Result<Vec<Value>> {
        Ok(vec![json!({"id": "agent_rights", "name": "Rights", "name_zh": "权限", "value": *self.0.lock(), "default": "ask", "consent": true})])
    }
    fn set(&self, _: &serde_json::Map<String, Value>) -> Result<()> {
        bail!("not in this test")
    }
    fn needs_consent(&self, _: &str) -> bool {
        true
    }
}
/// What an agent may without a window: the settings of this Mac, the start of the session; "refuse" is stronger than any start. An eject that is
/// allowed goes through, and only what happened is said.
#[test]
fn an_agent_ejects_only_with_the_right() {
    let t = T::new("rights");
    let rights = Arc::new(Rights(parking_lot::Mutex::new("ask")));
    *t.app.prefs.write() = Some(rights.clone());
    let eject = json!({"volume": t.at("CARD"), "eject": true});
    let wrapped = json!({"id": "media_release", "args": eject});
    let no = |why: &str| {
        for (tool, a) in [("media_release", &eject), ("command_run", &wrapped)] {
            let e = format!("{:#}", t.agent(tool, a.clone()).unwrap_err());
            assert!(e.contains(why) && e.contains("Nothing was done"), "{e}");
        }
        assert_eq!(t.asked(), 0, "the system was asked");
    };
    let may = |state: &str| t.agent("app_info", json!({"topic": "server"})).unwrap()["rights"][state].to_string();
    // ask: nobody is there
    no("--allow eject");
    assert!(may("refused").contains("eject") && may("allowed") == "[]");
    // another right is not this one
    t.app.allow("replace,take_over").unwrap();
    no("--allow eject");
    // refuse: also when the session was started with it
    t.app.allow("eject").unwrap();
    assert!(may("allowed").contains("eject"));
    *rights.0.lock() = "refuse";
    no("does not allow agents");
    // what a session is told is what it gets
    assert!(may("refused").contains("eject") && may("allowed") == "[]" && may("asked") == "[]");
    // letting go of files needs no right
    assert!(t.agent("media_release", json!({"volume": t.at("CARD")})).is_ok());
    // the start of the session is enough when the settings ask; a disk that does not go is not said to have gone
    *rights.0.lock() = "ask";
    *t.fake.says.lock() = Some("in use".into());
    let o = t.agent("media_release", eject.clone()).unwrap();
    assert!(o["ok"] == false && o["allowed"].is_null() && t.asked() == 1, "{o}");
    assert!(t.agent("history", json!({"op": "list"})).unwrap()["notices"].is_null());
    *t.fake.says.lock() = None;
    let o = t.agent("command_run", wrapped.clone()).unwrap();
    assert!(o["ejected"] == "CARD" && o["allowed"][0].as_str().unwrap().contains("was ejected: this session was started with --allow eject") && t.asked() == 2, "{o}");
    assert!(t.agent("history", json!({"op": "list"})).unwrap()["notices"][0]["text"].as_str().unwrap().contains("CARD"));
    // allow: without any start of the session
    let t = T::new("rights-allow");
    *t.app.prefs.write() = Some(Arc::new(Rights(parking_lot::Mutex::new("allow"))));
    assert!(t.agent("app_info", json!({"topic": "server"})).unwrap()["rights"]["allowed"].to_string().contains("eject"));
    // the terminal decides on its own
    assert!(t.call("app_info", json!({"topic": "server"}))["rights"]["refused"] == json!([]));
    let o = t.agent("media_release", json!({"volume": t.at("CARD"), "eject": true})).unwrap();
    assert!(o["ejected"] == "CARD" && o["allowed"][0].as_str().unwrap().contains("allowed by the settings of this Mac"), "{o}");
    // what is never ejected is not ejected with any right
    assert!(t.agent("media_release", json!({"volume": t.at("INNER"), "eject": true})).is_err());
    assert_eq!(t.asked(), 1);
}
/// The same for replacing files.
#[test]
fn an_agent_replaces_only_with_the_right() {
    let t = T::new("replace");
    let rights = Arc::new(Rights(parking_lot::Mutex::new("ask")));
    *t.app.prefs.write() = Some(rights.clone());
    t.call("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
    t.call("subtitle", json!({"op": "add", "text": "one", "at": 0, "dur": 1}));
    let f = t.dir.join("WORK/subs.srt");
    let srt = json!({"op": "export_srt", "track": "S1", "path": f, "overwrite": true});
    let wav = t.dir.join("WORK/mix.wav");
    let job = json!({"op": "add", "start": false, "path": wav, "overwrite": true, "settings": {"kind": "audio_only", "audio": "pcm24"}});
    for p in [&f, &wav] {
        std::fs::write(p, "somebody's").unwrap();
    }
    let refused = |why: &str| {
        for (tool, a) in [("subtitle", &srt), ("render", &job)] {
            let e = format!("{:#}", t.agent(tool, a.clone()).unwrap_err());
            assert!(e.contains(why), "{e}");
        }
        assert!(std::fs::read(&f).unwrap() == b"somebody's" && std::fs::read(&wav).unwrap() == b"somebody's");
    };
    refused("--allow replace");
    t.app.allow("all").unwrap();
    *rights.0.lock() = "refuse";
    refused("does not allow agents");
    *rights.0.lock() = "allow";
    let o = t.agent("render", job.clone()).unwrap();
    assert!(o["allowed"][0].as_str().unwrap().contains("is replaced when the job has rendered it: allowed by the settings"), "{o}");
    assert_eq!(std::fs::read(&wav).unwrap(), b"somebody's", "it was only queued");
    let o = t.agent("subtitle", srt).unwrap();
    assert!(o["allowed"][0].as_str().unwrap().contains("subs.srt was replaced"), "{o}");
    assert_ne!(std::fs::read(&f).unwrap(), b"somebody's");
}
