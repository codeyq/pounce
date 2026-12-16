//! Keys as controls (hw-hid): a macro pad that is a keyboard is never opened, its keys are those that the Mac gives the window. A key does what its profile
//! says on the page of the profile, the person's before the keymap, nobody else's on a key that has a command; files keep keys. No device is opened here:
//! what the window would take is fed.
use pn_base::*;
use pn_commands::control::keys::{Has, Keymap};
use pn_commands::control::{Bare, Event, Hand, Move, Phase, Raw, map::Chosen};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

struct Rig {
    app: Arc<App>,
    _home: Home,
}
/// The hand of a window that shows a page.
struct OnPage(&'static str);
impl Hand for OnPage {
    fn chosen(&self, a: &App) -> Chosen {
        Bare.chosen(a)
    }
    fn page(&self) -> String {
        self.0.into()
    }
    fn moved(&mut self, a: &App, p: Phase, l: &str, all: &[Move], f: &[Move]) -> Result<()> {
        Bare.moved(a, p, l, all, f)
    }
    fn call(&mut self, a: &App, by: &str, t: &str, args: Value) -> Result<()> {
        Bare.call(a, by, t, args)
    }
}
fn rig() -> Rig {
    let home = Home::new();
    let mut p = Project { next_id: 1000, ..Default::default() };
    let audio = Arc::new(Track { id: 60, name: "Voice".into(), kind: TrackKind::Audio, ..Default::default() });
    let id = p.add_sequence(Sequence { name: "Cut".into(), rate: FrameRate::new(25, 1), audio: vec![audio], ..Default::default() });
    p.active_sequence = id;
    pn_commands::doors::with_all();
    let app = App::new(Engine::with(Document::new(p)));
    app.engine.playback.set_sequence(id);
    Rig { app, _home: home }
}
/// The keymap of a window: M adds a marker, F13 and ⌃⌥1 have nothing.
fn keymap() -> Keymap {
    [("m", "marker.add", "Add marker", "添加标记"), ("cmd+k", "cut.split", "Split", "分割")]
        .into_iter()
        .map(|(k, id, en, zh)| (k.to_string(), Has { id: id.into(), en: en.into(), zh: zh.into() }))
        .collect()
}
impl Rig {
    fn call(&self, actor: &str, a: Value) -> Result<Value> {
        self.app.call(&Ctx { actor, ..Ctx::none() }, "device", a).map(|o| o.json)
    }
    fn ok(&self, actor: &str, a: Value) -> Value {
        self.call(actor, a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}"))
    }
    fn no(&self, actor: &str, a: Value) -> String {
        format!("{:#}", self.call(actor, a.clone()).err().unwrap_or_else(|| panic!("{a} went through")))
    }
    /// A key as the window gives it, pressed and let go, on a page.
    fn key(&self, key: &str, page: &'static str) {
        for v in [1, 0] {
            self.app.control.feed(Event::now(
                "hid:keys",
                Raw::Hid(sys::hid::Moved { device: "keys".into(), control: key.into(), value: v, range: (0, 1), relative: false }),
            ));
            self.app.control.frame(&self.app, &mut OnPage(page))
        }
    }
    fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.app.project().sequences.values().map(|s| s.name.clone()).collect();
        v.sort();
        v
    }
}
#[test]
fn a_key_does_what_its_profile_says_on_its_page() {
    let r = rig();
    r.app.control.set_keymap(keymap());
    // a key of the keyboard or of a pad: written as the keymap writes it, whatever way it was written
    let o = r.ok("person", json!({"op": "hid_map", "device": "keys", "control": "F13", "command": "timeline", "args": {"op": "create", "name": "By a key"}, "profile": "Pad", "page": "edit"}));
    assert_eq!(o["mapped"]["control"], "hid:keys/f13", "{o}");
    assert!(o.get("instead_of").is_none(), "F13 has no command: {o}");
    r.key("f13", "edit");
    assert_eq!(r.names(), ["By a key", "Cut"]);
    // on another page it does nothing of the profile's (the keymap's command stands there, in the window)
    r.key("f13", "color");
    assert_eq!(r.names(), ["By a key", "Cut"]);
    let on = |page| r.app.control.keys_on(page).into_iter().map(|k| (k.key, k.own, k.profile)).collect::<Vec<_>>();
    assert_eq!(on("edit"), [("f13".to_string(), true, "Pad".to_string())]);
    assert!(on("color").is_empty());
    // an axis of every device is no key
    r.ok(
        "person",
        json!({"op": "hid_map", "device": "*", "control": "x", "command": "timeline", "args": {"op": "create", "name": "Axis"}}),
    );
    r.key("x", "edit");
    assert!(!r.names().contains(&"Axis".to_string()) && on("edit").len() == 1);
    // nothing that cannot be a key, nor what the system or Esc keep
    for (k, why) in [("hyper+x", "no key"), ("cmd+q", "belongs to the system"), ("esc", "one level up"), ("f25", "no key")] {
        let e = r.no("person", json!({"op": "hid_map", "control": format!("hid:keys/{k}"), "command": "play"}));
        assert!(e.contains(why), "{k}: {e}");
    }
}
/// An agent never takes a key of the person's: a key that has a command is refused, with the command named; the person's own mapping of it goes first and
/// says what it is had instead of.
#[test]
fn a_key_with_a_command_is_the_persons() {
    let r = rig();
    r.app.set_limits("robot: read, edit", "").unwrap();
    // where the keymap is not known, an agent takes no key at all
    let e = r.no("agent:robot", json!({"op": "hid_map", "control": "hid:keys/f14", "command": "play"}));
    assert!(e.contains("known only where the application runs"), "{e}");
    r.app.control.set_keymap(keymap());
    let e = r.no("agent:robot", json!({"op": "hid_map", "control": "hid:keys/M", "command": "play", "profile": "Robot"}));
    assert!(e.contains("m is the shortcut of Add marker (marker.add") && e.contains("Nothing was changed"), "{e}");
    let e = r.no("agent:robot", json!({"op": "hid_map", "control": "hid:keys/cmd+K", "command": "play", "profile": "Robot"}));
    assert!(e.contains("cmd+k is the shortcut of Split"), "{e}");
    assert!(r.app.control.kept().unwrap().profiles.iter().all(|p| p.bindings.is_empty()), "nothing was kept");
    // a key without one is the agent's to map, and runs in its name
    let o = r.ok("agent:robot", json!({"op": "hid_map", "control": "hid:keys/ctrl+alt+1", "command": "timeline", "args": {"op": "create", "name": "Robot's"}, "profile": "Robot"}));
    assert_eq!(o["runs_as"], "agent:robot", "{o}");
    r.key("ctrl+alt+1", "edit");
    assert!(r.names().contains(&"Robot's".to_string()));
    assert!(r.app.engine.doc.history().iter().any(|e| e.actor == "agent:robot"));
    // the person's own goes first, and says what it replaces
    let o = r.ok("person", json!({"op": "hid_map", "control": "hid:keys/m", "command": "timeline", "args": {"op": "create", "name": "Mine"}, "profile": "Pad", "page": "edit"}));
    assert_eq!(o["instead_of"], "marker.add", "{o}");
    assert!(o["note"].as_str().unwrap().contains("m is the shortcut of Add marker"), "{o}");
    let on: Vec<(String, bool)> = r.app.control.keys_on("edit").into_iter().map(|k| (k.key, k.own)).collect();
    assert!(on.contains(&("m".into(), true)) && on.contains(&("ctrl+alt+1".into(), false)), "{on:?}");
    // listed where the controls are, with what the keymap says
    let l = r.ok("person", json!({"op": "list"}));
    let controls: Vec<&Value> = l["profiles"].as_array().unwrap().iter().flat_map(|p| p["controls"].as_array().unwrap()).collect();
    assert!(controls.iter().any(|c| c["control"] == "hid:keys/m" && c["instead_of"] == "marker.add"), "{l}");
    // what the agent has comes after what the keymap has, once it has a command (here: a file of the person's that says so)
    let mut k = keymap();
    k.insert("ctrl+alt+1".into(), Has { id: "play.toggle".into(), en: "Play".into(), zh: "播放".into() });
    r.app.control.set_keymap(k);
    let l = r.ok("person", json!({"op": "list"}));
    let c = l["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|p| p["controls"].as_array().unwrap().clone())
        .find(|c| c["control"] == "hid:keys/ctrl+alt+1")
        .unwrap();
    assert_eq!(c["keymap_first"], "play.toggle", "{c}");
    // nor does the agent take the person's key by another way of writing it
    let e = r.no("agent:robot", json!({"op": "hid_map", "control": "hid:keys/M", "command": "play", "profile": "Pad"}));
    assert!(e.contains("shortcut") || e.contains("person"), "{e}");
    assert!(r.app.control.kept().unwrap().profiles.iter().flat_map(|p| &p.bindings).any(|b| b.control == "hid:keys/m" && b.own()));
}
/// Out and in again: a profile keeps its keys, written as the keymap writes them, whatever the file says; what came from a file is nobody's here.
#[test]
fn a_profile_keeps_its_keys() {
    let r = rig();
    r.app.control.set_keymap(keymap());
    r.ok("person", json!({"op": "hid_map", "control": "hid:keys/f13", "command": "timeline", "args": {"op": "create", "name": "Out"}, "profile": "Pad", "page": "edit"}));
    r.ok("person", json!({"op": "hid_map", "control": "hid:keys/m", "command": "play", "profile": "Pad"}));
    let out = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("hid-keys-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&out);
    r.ok("person", json!({"op": "export", "profile": "Pad", "path": out}));
    let text = std::fs::read_to_string(&out).unwrap();
    assert!(text.contains("hid:keys/f13") && text.contains("hid:keys/m"), "{text}");
    r.ok("person", json!({"op": "remove", "profile": "Pad"}));
    // as somebody may write it by hand
    std::fs::write(&out, text.replace("hid:keys/f13", "hid:keys/F13")).unwrap();
    let o = r.ok("person", json!({"op": "import", "path": out}));
    assert_eq!(o["controls"], 2, "{o}");
    let f = r.app.control.kept().unwrap();
    let p = f.profiles.iter().find(|p| p.name == "Pad").unwrap();
    assert_eq!(p.page, "edit");
    assert_eq!(p.bindings.iter().map(|b| b.control.as_str()).collect::<Vec<_>>(), ["hid:keys/f13", "hid:keys/m"]);
    assert!(p.bindings.iter().all(|b| !b.own()));
    // F13 has no command: what came from the file has it; M has one, and keeps it
    let on: Vec<String> = r.app.control.keys_on("edit").into_iter().map(|k| k.key).collect();
    assert_eq!(on, ["f13", "m"]);
    r.key("f13", "edit");
    assert!(r.names().contains(&"Out".to_string()), "{:?}", r.names());
    let l = r.ok("person", json!({"op": "list"}));
    assert!(
        l["profiles"][0]["controls"].as_array().unwrap().iter().any(|c| c["control"] == "hid:keys/m" && c["keymap_first"] == "marker.add"),
        "{l}"
    );
    std::fs::remove_file(&out).unwrap();
    // a key that cannot be is no profile
    std::fs::write(&out, r#"{"format": "pounce-control-profile", "version": 1, "profile": {"name": "Bad", "bindings": [{"control": "hid:keys/cmd+q", "command": "play"}]}}"#).unwrap();
    let e = r.no("person", json!({"op": "import", "path": out}));
    assert!(e.contains("belongs to the system"), "{e}");
    std::fs::remove_file(&out).unwrap();
}
/// A key that moves a parameter in steps: held, it steps on at the rate of the system, and all of it is one step of undo.
#[test]
fn a_held_key_is_one_gesture() {
    let r = rig();
    r.app.control.set_keymap(keymap());
    r.ok("person", json!({"op": "hid_map", "control": "hid:keys/f15", "param": "track:A1.pan", "mode": "relative", "step": 0.05}));
    assert!(r.app.control.keys_on("edit")[0].repeat, "it repeats");
    let pan = || r.app.project().active().unwrap().audio[0].audio.float(schemas::track_audio(), "pan", Time::ZERO);
    let n = r.app.engine.doc.history().len();
    let feed = |v: i64| {
        r.app.control.feed(Event::now(
            "hid:keys",
            Raw::Hid(sys::hid::Moved { device: "keys".into(), control: "f15".into(), value: v, range: (0, 1), relative: false }),
        ));
        r.app.control.frame(&r.app, &mut OnPage("edit"))
    };
    // down, two repeats, up
    for v in [1, 1, 1, 0] {
        feed(v);
        std::thread::sleep(Duration::from_millis(30));
    }
    assert!((pan() - 30.0).abs() < 0.01, "{}", pan());
    std::thread::sleep(Duration::from_millis(450));
    r.app.control.frame(&r.app, &mut OnPage("edit"));
    assert_eq!(r.app.engine.doc.history().len(), n + 1, "one step");
    r.app.call(&Ctx::none(), "history", json!({"op": "undo"})).unwrap();
    assert_eq!(pan(), 0.0);
}
