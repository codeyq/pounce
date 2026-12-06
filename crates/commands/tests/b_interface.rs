//! A look for new versions and the way back (plat-update). No test opens the network: the server is a stand-in.
use pn_base::{Home, support_dir};
use pn_commands::updates::{self, EVERY, LIST, Miss, own};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::{Document, Project};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

const NOW: u64 = 1_796_000_000;
fn list() -> Vec<u8> {
    json!([
        {"tag_name": "v0.2.0", "name": "old", "body": "x", "draft": false, "published_at": "2026-01-01T00:00:00Z"},
        {"tag_name": "v99.1.0", "name": "Pounce 99.1.0 (preview)", "draft": false, "published_at": "2027-02-03T04:05:06Z", "html_url": "https://elsewhere.example/evil",
         "body": "## New\r\n- Themes\u{202e}\r\n- Guides", "assets": [{"browser_download_url": "https://elsewhere.example/x.zip"}]},
        {"tag_name": "v100.0.0", "name": "not out", "draft": true, "body": ""},
        {"tag_name": "nightly", "draft": false},
    ])
    .to_string()
    .into_bytes()
}
struct Rig {
    app: Arc<App>,
    asked: Arc<AtomicUsize>,
    _home: Home,
}
impl Rig {
    fn new(answer: impl Fn() -> std::result::Result<Vec<u8>, Miss> + Send + Sync + 'static) -> Rig {
        let _home = Home::new();
        let app = App::new(Engine::with(Document::new(Project::default())));
        let asked = Arc::new(AtomicUsize::new(0));
        let n = asked.clone();
        app.updates.stand_in(move || {
            n.fetch_add(1, Ordering::SeqCst);
            answer()
        });
        Rig { app, asked, _home }
    }
    /// Looks, and waits for what comes of it.
    fn look(&self, now: u64) -> bool {
        let (tx, rx) = std::sync::mpsc::channel();
        let began = self.app.updates.look(now, move || _ = tx.send(()));
        assert!(!began || rx.recv_timeout(Duration::from_secs(10)).is_ok(), "it never came back");
        began
    }
    fn n(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
    fn info(&self) -> Value {
        self.app.call(&Ctx::none(), "app_info", json!({"topic": "version"})).unwrap().json
    }
}
/// Off until it is allowed; then once a week at most, over starts of the program too; a refusal counts, a Mac without a network asks again the next day.
#[test]
fn it_is_asked_once_a_week_at_most_and_only_when_allowed() {
    let r = Rig::new(|| Ok(list()));
    assert!(!r.look(NOW) && r.n() == 0, "it is off by default");
    assert_eq!(r.info()["updates"]["allowed"], false);
    r.app.updates.allow(true);
    assert!(r.look(NOW) && r.n() == 1);
    for (after, asks) in [(1, 1), (24 * 3600, 1), (EVERY - 1, 1), (EVERY, 2), (EVERY + 1, 2)] {
        r.look(NOW + after);
        assert_eq!(r.n(), asks, "after {after} s");
    }
    // another start of the program, the same Mac
    let again = App::new(Engine::with(Document::new(Project::default())));
    again.updates.allow(true);
    again.updates.stand_in(|| panic!("it was asked this week"));
    assert!(!again.updates.look(NOW + EVERY + 5, || {}));
    // a clock that was wrong for a while
    assert!(again.updates.due(NOW + 30 * EVERY) && again.updates.due(NOW - 100 * EVERY));
    r.app.updates.allow(false);
    assert!(!r.look(NOW + 9 * EVERY) && r.n() == 2);
    for (miss, next) in [(Miss::Away as fn(String) -> Miss, 24 * 3600), (Miss::Refused, EVERY)] {
        let r = Rig::new(move || Err(miss("no".into())));
        r.app.updates.allow(true);
        assert!(r.look(NOW));
        assert!(!r.look(NOW + next - 1) && r.look(NOW + next), "{next}");
        assert_eq!(r.info()["updates"]["failed"], "no");
    }
}
/// What is new is told with its page; no address of the answer is used, nothing is downloaded; older ones, drafts and what is no version are passed over; what the
/// person has put aside is not told again, the next one is.
#[test]
fn a_newer_version_is_told_with_its_page() {
    let r = Rig::new(|| Ok(list()));
    r.app.updates.allow(true);
    assert!(r.look(NOW));
    let v = r.info();
    assert_eq!((v["version"].as_str(), v["updates"]["newer"]["version"].as_str()), (Some(own()), Some("99.1.0")));
    assert_eq!(v["updates"]["newer"]["page"], "https://github.com/codeyq/pounce/releases/tag/v99.1.0");
    assert_eq!(v["updates"]["newer"]["notes"], "## New\n- Themes\n- Guides");
    assert_eq!(v["updates"]["newer"]["date"], "2027-02-03");
    assert!(!v.to_string().contains("elsewhere"), "{v}");
    let there: Vec<String> = std::fs::read_dir(support_dir()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert!(there.contains(&"Updates.json".to_string()) && there.iter().all(|n| !n.contains(".zip")), "{there:?}");
    assert!(r.app.updates.pass() && r.info()["updates"]["newer"].is_null() && !r.app.updates.pass());
    // this version itself is none
    let r = Rig::new(|| Ok(json!([{"tag_name": format!("v{}", own()), "draft": false}]).to_string().into_bytes()));
    r.app.updates.allow(true);
    r.look(NOW);
    assert!(r.info()["updates"]["newer"].is_null());
    for bad in [&b"<html>"[..], b"{}", b""] {
        let r = Rig::new(move || Ok(bad.to_vec()));
        r.app.updates.allow(true);
        r.look(NOW);
        assert!(r.app.updates.newer().is_none() && !r.info()["updates"]["failed"].as_str().unwrap().is_empty());
    }
}
/// What the other side learns: the list is asked for by "Pounce". No version, no language, no file of settings, no redirect, https alone; and a build like this one asks nobody.
#[test]
fn nothing_of_the_person_or_the_mac_is_sent() {
    let a = updates::asked_with();
    let after = |k: &str| a.iter().position(|x| x == k).map(|i| a[i + 1].clone());
    assert_eq!((after("-A").as_deref(), after("--url").as_deref(), a.first().map(String::as_str)), (Some("Pounce"), Some(LIST), Some("-q")));
    assert_eq!((after("--max-redirs").as_deref(), after("--proto").as_deref()), (Some("0"), Some("=https")));
    assert_eq!(a.iter().filter(|x| !x.starts_with("--") && x.starts_with('-')).map(String::as_str).collect::<Vec<_>>(), ["-q", "-A"], "no other header, cookie or data");
    assert!(a.iter().all(|x| !x.contains(own())), "{a:?}");
    let user = std::env::var("USER").unwrap_or_default();
    assert!(user.is_empty() || a.iter().all(|x| !x.contains(&user)));
    // without a stand-in: Cargo has started this
    let _home = Home::new();
    let app = App::new(Engine::with(Document::new(Project::default())));
    app.updates.allow(true);
    let (tx, rx) = std::sync::mpsc::channel();
    let began = Instant::now();
    assert!(app.updates.look(NOW, move || _ = tx.send(())));
    rx.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(app.updates.known().failed.contains("asks nobody") && began.elapsed() < Duration::from_secs(5));
}
/// The first time a version runs, settings, presets and lists are kept as they were, once; projects, recordings and what is made anew are not copied.
#[test]
fn the_library_is_kept_as_it_was_before_another_version() {
    let _home = Home::new();
    let at = support_dir();
    assert_eq!(updates::keep_before().unwrap(), None, "there was none");
    for (f, text) in [("settings.json", "{\"language\": 2}"), ("Macros/m.json", "[]"), ("Projects/big.pounce", "x"), ("Stills/a.png", "x"), ("Version.json", "{\"version\": \"0.0.9\"}")] {
        std::fs::create_dir_all(at.join(f).parent().unwrap()).unwrap();
        std::fs::write(at.join(f), text).unwrap();
    }
    let to = updates::keep_before().unwrap().expect("another version was here");
    assert_eq!(to, at.join(format!("Before {}", own())));
    assert_eq!(updates::before(), Some(to.clone()));
    std::fs::write(at.join("settings.json"), "{}").unwrap();
    assert_eq!(updates::keep_before().unwrap(), None, "once");
    assert_eq!(std::fs::read_to_string(to.join("settings.json")).unwrap(), "{\"language\": 2}");
    assert!(to.join("Macros/m.json").is_file() && !to.join("Projects").exists() && !to.join("Stills").exists());
    // back and forth: what was kept first stays
    std::fs::write(at.join("Version.json"), "{\"version\": \"0.0.9\"}").unwrap();
    assert_eq!(updates::keep_before().unwrap(), None);
    assert_eq!(std::fs::read_to_string(to.join("settings.json")).unwrap(), "{\"language\": 2}");
}
