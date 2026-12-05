//! Sentences of definitions that had no assertion : the language of a running window, the editor of shortcuts, pictures that an agent
//! takes, and its drags.
use pn_commands::{App, Ctx, Out};
use pn_engine::Engine;
use pn_ui::core::{Event, Phase};
use pn_ui::prelude::*;
use pn_views::session::Page;
use pn_views::shell::Shell;
use pn_views::{Obj, keyboard, registry};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

struct Rig {
    sh: Shell,
    h: Headless,
    paint: pn_ui::render::Renderer,
    _home: pn_base::Home,
}
impl Rig {
    /// Three generated clips of 2 s on a timeline of 25 fps.
    fn new(lang: Option<Lang>) -> Rig {
        Rig::sized(lang, 1728.0, 1117.0)
    }
    fn sized(lang: Option<Lang>, width: f32, height: f32) -> Rig {
        pn_ui::i18n::set_thread_lang(lang);
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
        call("timeline", json!({"op": "create", "name": "Main", "rate": "25"}));
        for _ in 0..3 {
            call("place", json!({"source": {"kind": "generator", "generator": pn_model::schemas::GENERATORS[0].id, "duration": "2"}, "mode": "append"}));
        }
        let mut h = Headless::new(width, height, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app), h, paint: pn_ui::render::Renderer::new().unwrap(), _home };
        *r.sh.s.app.ui.write() = Some(r.sh.host.clone());
        pn_views::prefs::install(&r.sh.s.app);
        r.sh.host.set_limit(Duration::from_secs(180));
        r.sh.s.page = Page::Edit;
        r.settle();
        r
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..6 {
            self.step();
            std::thread::sleep(Duration::from_millis(4));
        }
        let Rig { sh, h, .. } = self;
        h.settle(2.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    /// Scrolls the panel until a widget of it is seen whole (the settings are longer than any window).
    fn reveal(&mut self, path: &str) {
        for _ in 0..300 {
            let nodes = self.h.tree().nodes.clone();
            let Some(n) = nodes.iter().find(|n| n.path == path) else { return };
            if n.visible.h > n.rect.h - 1.0 {
                return;
            }
            // (over something of the panel that is seen)
            let root: String = path.split('/').take(4).collect::<Vec<_>>().join("/");
            let Some(c) = nodes.iter().filter(|m| m.path.starts_with(&root) && m.visible.h > 12.0).map(|m| m.visible.center()).nth(2) else { return };
            self.h.event(Event::MouseMove { pos: c, delta: vec2(0.0, 0.0) });
            self.h.event(Event::Scroll { pos: c, delta: vec2(0.0, if n.rect.y < c.y { 160.0 } else { -160.0 }), precise: true, phase: Phase::Changed });
            self.step();
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        for l in script.lines() {
            if let Some(p) = l.strip_prefix("click ") {
                self.reveal(p.split_whitespace().next().unwrap_or(p))
            }
        }
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}");
        }
        self.settle();
    }
    fn call(&self, tool: &str, a: Value) -> Value {
        self.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn agent(&mut self, tool: &'static str, args: Value) -> Result<Out, String> {
        self.asks("agent:test", tool, args)
    }
    fn person(&mut self, tool: &'static str, args: Value) -> Result<Out, String> {
        self.asks("person", tool, args)
    }
    /// A call that the window answers.
    fn asks(&mut self, actor: &'static str, tool: &'static str, args: Value) -> Result<Out, String> {
        let app = self.sh.s.app.clone();
        // (in the home of this test)
        let (tx, answer) = std::sync::mpsc::channel();
        let call = pn_base::sys::spawn("test.asks", pn_base::sys::Qos::UserInitiated, move || {
            let ctx = Ctx { actor, ..Ctx::none() };
            let _ = tx.send(app.call(&ctx, tool, args).map_err(|e| format!("{e:#}")));
        });
        let t = Instant::now();
        while !call.is_finished() {
            assert!(t.elapsed().as_secs() < 240, "no answer");
            let host = self.sh.host.clone();
            for e in host.replay(&mut self.h.ui) {
                self.h.event(e);
            }
            self.step();
            host.after(&mut self.h.ui, &mut self.paint);
            std::thread::sleep(Duration::from_millis(1));
        }
        self.step();
        call.join().unwrap();
        answer.recv().unwrap()
    }
    fn rect(&self, path: &str) -> pn_base::Rect {
        self.h.tree().find(path).unwrap_or_else(|| panic!("no {path}\n{}", self.h.dump())).rect
    }
    /// What the window says everywhere, by its place.
    fn words(&self) -> BTreeMap<String, (String, String)> {
        self.h.tree().nodes.iter().map(|n| (n.path.clone(), (n.label.clone(), n.reason.clone()))).collect()
    }
    fn keys(&self, id: &str) -> Vec<String> {
        self.h.ui.cmds.shortcuts(id).iter().map(keyboard::key_text).collect()
    }
    /// Until what another thread answers is there.
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let t = Instant::now();
        while !f(self) {
            assert!(t.elapsed().as_secs() < 60, "{what}: {:?}", self.said());
            self.settle();
        }
        self.settle();
    }
    fn said(&self) -> Vec<String> {
        self.sh.s.notices.iter().map(|n| n.text.clone()).collect()
    }
}
// ------------------------------------------------------------------ ui-l10n: switch at run time
/// The language of a window that is open: every word of it is then as in a window that was opened in that language, and back.
#[test]
fn the_language_is_switched_while_it_runs() {
    let pages = [Page::Edit, Page::Color, Page::Deliver];
    let all = |r: &mut Rig| -> Vec<BTreeMap<String, (String, String)>> {
        pages
            .iter()
            .map(|p| {
                r.h.ui.run(&format!("page.{}", p.id()));
                r.settle();
                r.words()
            })
            .collect()
    };
    // opened in it
    let fresh: Vec<_> = Lang::ALL.into_iter().map(|l| all(&mut Rig::new(Some(l)))).collect();
    // (the language of the thread is nobody's: the setting decides)
    let mut r = Rig::new(None);
    let mut bad = vec![];
    let order = [("en", Lang::En), ("zh", Lang::Zh), ("ja", Lang::Ja), ("ko", Lang::Ko), ("es", Lang::Es), ("fr", Lang::Fr), ("de", Lang::De), ("en", Lang::En)];
    for (n, (id, lang)) in order.into_iter().enumerate() {
        r.person("prefs", json!({"op": "set", "values": {"language": id}})).unwrap();
        r.settle();
        assert_eq!(pn_ui::i18n::lang(), lang);
        // the next frames, on the page that was open
        let now = r.words();
        let there = &fresh[lang as usize][if n == 0 { 0 } else { 2 }];
        let differ = |a: &BTreeMap<String, (String, String)>, b: &BTreeMap<String, (String, String)>| -> Vec<String> {
            a.iter().filter(|(p, w)| b.get(*p).is_some_and(|x| x != *w)).map(|(p, w)| format!("{p}: {w:?}, not {:?}", b[p])).collect()
        };
        assert!(now.len() > 80, "{}", now.len());
        bad.extend(differ(&now, there).into_iter().map(|x| format!("{id}, at once: {x}")));
        for (k, page) in all(&mut r).iter().enumerate() {
            bad.extend(differ(page, &fresh[lang as usize][k]).into_iter().map(|x| format!("{id} {}: {x}", pages[k].id())));
        }
    }
    // it is another language: the two windows have hardly a word in common
    let words = fresh[0][0].values().filter(|w| !w.0.is_empty()).count();
    for l in Lang::ALL.into_iter().skip(1) {
        let same = fresh[0][0].iter().filter(|(p, w)| !w.0.is_empty() && fresh[l as usize][0].get(*p) == Some(w)).count();
        assert!(words > 80 && same * 3 < words, "{same} of {words} are the same in English and {}", l.code());
    }
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.join("\n"));
}
// ------------------------------------------------------------------ ui-keymap-editor
impl Rig {
    /// The settings with the editor of shortcuts open.
    fn shortcuts() -> Rig {
        // (high enough for all settings and the editor below them)
        let mut r = Rig::sized(Some(Lang::En), 3600.0, 3000.0);
        r.h.ui.persist.set_bool("section/app/shortcuts", true);
        r.h.ui.run("app.settings");
        r.settle();
        r
    }
    fn find(&self, end: &str) -> (String, pn_base::Rect) {
        let n = self.h.tree().nodes.iter().find(|n| n.path.ends_with(end));
        n.map(|n| (n.path.clone(), n.rect)).unwrap_or_else(|| panic!("no {end}\n{}", self.h.dump()))
    }
    /// Commands that the editor lists, and what it says of each.
    fn listed(&self) -> BTreeMap<String, String> {
        self.h.tree().nodes.iter().filter(|n| n.role == Role::Row && n.path.contains("/app/") && !n.command.is_empty()).map(|n| (n.command.clone(), n.value.clone())).collect()
    }
    fn search(&mut self, text: &str) -> BTreeMap<String, String> {
        let f = self.find("app/find").0;
        self.run(&format!("click {f}\nkey cmd+a\nkey backspace"));
        if !text.is_empty() {
            self.run(&format!("type {text}"));
        }
        self.run("key enter");
        self.listed()
    }
    /// The row of a command is pressed: the next key is its own.
    fn record(&mut self, id: &str) {
        let p = self.h.tree().nodes.iter().find(|n| n.role == Role::Row && n.command == id && n.path.contains("/app/")).unwrap_or_else(|| panic!("{id}: {:?}", self.listed())).path.clone();
        self.run(&format!("click {p}"));
        assert_eq!(self.sh.s.win.record.as_deref(), Some(id));
    }
}
/// What is typed is found by the name in either language, by the id and by the key.
#[test]
fn shortcuts_are_searched() {
    let mut r = Rig::shortcuts();
    let all = r.listed().len();
    assert!(all > 8, "{all}\n{}", r.h.dump());
    for (text, id) in [("Split all", "cut.splitAll"), ("全部轨道", "cut.splitAll"), ("cut.splitall", "cut.splitAll"), ("shift+b", "cut.splitAll"), ("⇧⌘S", "project.saveCopy")] {
        let v = r.search(text);
        let d = |id: &str| registry::CMDS.iter().find(|d| d.id == id).unwrap();
        assert!(v.contains_key(id) && v.len() < all, "{text}: {v:?}");
        // (every row has it: in its name, its id or its keys)
        let t = text.to_lowercase();
        for (k, keys) in &v {
            let d = d(k);
            let has = [d.en, d.zh, d.id].iter().any(|x| x.to_lowercase().contains(&t)) || keys.to_lowercase().contains(&t) || d.keys.contains(&t);
            assert!(has, "{text} finds {k} {keys}");
        }
    }
    assert!(r.search("no such command").is_empty());
    assert_eq!(r.search("").len(), all);
}
/// A key is given by pressing it, runs the command at once, and is taken away again; Esc leaves everything as it was.
#[test]
fn a_shortcut_is_assigned() {
    let mut r = Rig::shortcuts();
    r.search("Add marker");
    let was = r.keys("marker.add");
    r.record("marker.add");
    assert!(r.listed()["marker.add"].contains("Press the new shortcut"), "{:?}", r.listed());
    r.run("key escape");
    assert_eq!((r.sh.s.win.record.clone(), r.keys("marker.add")), (None, was.clone()));
    r.record("marker.add");
    r.run("key ctrl+shift+f8");
    r.until("given", |r| r.keys("marker.add") == ["ctrl+shift+f8"]);
    assert_eq!((r.sh.s.win.record.clone(), r.keys("marker.add"), r.listed()["marker.add"].clone()), (None, vec!["ctrl+shift+f8".to_string()], "⌃⇧F8".to_string()));
    // it is what the command does now, and the old one does nothing
    let markers = |r: &Rig| r.sh.s.seq().unwrap().markers.len();
    let n = markers(&r);
    r.run("key ctrl+shift+f8");
    assert_eq!(markers(&r), n + 1);
    r.run("key m");
    assert_eq!(markers(&r), n + 1);
    // kept in the settings, as a difference
    assert_eq!(r.sh.s.prefs.keys, BTreeMap::from([("marker.add".to_string(), vec!["ctrl+shift+f8".to_string()])]));
    // none (the marker that was set is what the Inspector shows)
    r.h.ui.run("app.settings");
    r.settle();
    r.search("Add marker");
    r.record("marker.add");
    r.run("key backspace");
    r.until("taken away", |r| r.keys("marker.add").is_empty());
    assert!(r.keys("marker.add").is_empty() && r.listed()["marker.add"] == "No shortcut", "{:?}", r.listed());
    // and as it was: the dot beside it
    let p = r.find("marker.add.reset").0;
    r.run(&format!("click {p}"));
    r.until("as it came", |r| r.sh.s.prefs.keys.is_empty());
    assert_eq!((r.keys("marker.add"), r.sh.s.prefs.keys.len()), (was, 0));
}
/// A key that a command has is not taken without a word: who has it is said, a second press takes it over; what the system keeps is refused.
#[test]
fn a_shortcut_that_is_taken_is_reported() {
    let mut r = Rig::shortcuts();
    r.search("Add marker");
    r.record("marker.add");
    let (split, marker) = (r.keys("cut.split"), r.keys("marker.add"));
    r.run("key b");
    assert!(r.listed()["marker.add"].contains("Used by Split · press again to take it over"), "{:?}", r.listed());
    assert_eq!((r.keys("cut.split"), r.keys("marker.add")), (split.clone(), marker.clone()), "nothing yet");
    // another one instead
    r.run("key ctrl+shift+f8");
    r.until("given", |r| r.keys("marker.add") == ["ctrl+shift+f8"]);
    assert_eq!((r.keys("cut.split"), r.keys("marker.add")), (split.clone(), vec!["ctrl+shift+f8".to_string()]));
    r.record("marker.add");
    r.run("key b");
    r.run("key b");
    r.until("taken over", |r| r.keys("marker.add") == ["b"]);
    assert_eq!((r.keys("cut.split"), r.keys("marker.add")), (vec![], vec!["b".to_string()]));
    assert!(r.h.ui.cmds.conflicts().iter().all(|c| c.1 != "marker.add" && c.2 != "marker.add"), "{:?}", r.h.ui.cmds.conflicts());
    r.record("marker.add");
    r.run("key cmd+q");
    assert!(r.h.ui.hint().contains("⌘Q belongs to the system"), "{}", r.h.ui.hint());
    assert_eq!(r.keys("marker.add"), ["b"]);
    r.run("key escape");
    // the dot of the one that lost it: it has it again, and who loses it now is said
    r.search("cut.split");
    let p = r.h.tree().nodes.iter().find(|n| n.path.ends_with("cut.split.reset")).unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
    r.run(&format!("click {p}"));
    r.until("given back", |r| r.keys("cut.split") == ["b"]);
    assert!(r.keys("marker.add").is_empty() && r.said().last().is_some_and(|t| t.contains("Add marker lost theirs")), "{:?}", r.said());
}
/// Shortcuts are saved to a file and loaded from it: the same keys; a file that is none, or gives one key to two commands, changes nothing and says so.
#[test]
fn shortcuts_go_through_a_file() {
    let d = std::env::temp_dir().join(format!("pounce-keys-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let mut r = Rig::shortcuts();
    r.search("Add marker");
    r.record("marker.add");
    r.run("key b\nkey b");
    r.until("taken over", |r| r.keys("marker.add") == ["b"]);
    let all = |r: &Rig| registry::CMDS.iter().map(|c| (c.id, r.keys(c.id))).collect::<BTreeMap<_, _>>();
    let (mine, was) = (all(&r), r.sh.s.prefs.keys.clone());
    let file = d.join("mine.json");
    r.h.platform().save_answers.push_back(Some(file.clone()));
    let save = r.find("app/keys.save").0;
    r.run(&format!("click {save}"));
    r.until("saved", |_| file.exists());
    // as they come, then from the file
    r.person("prefs", json!({"op": "set", "values": {"shortcuts": "pounce"}})).unwrap();
    r.settle();
    assert!(r.sh.s.prefs.keys.is_empty() && r.keys("marker.add") == ["m"], "{:?}", r.sh.s.prefs.keys);
    let load = |r: &mut Rig, f: &std::path::Path| {
        r.h.platform().open_answers.push_back(vec![f.to_path_buf()]);
        let p = r.find("app/keys.load").0;
        let (n, keys) = (r.said().len(), all(r));
        r.run(&format!("click {p}"));
        r.until("loaded", |r| r.said().len() > n || all(r) != keys);
        r.said().last().cloned().unwrap_or_default()
    };
    load(&mut r, &file);
    assert_eq!((&r.sh.s.prefs.keys, all(&r)), (&was, mine.clone()));
    for (name, text, why) in [
        ("none.json", "no keys".to_string(), "none.json is not a list of shortcuts"),
        ("who.json", json!({"no.such": ["b"]}).to_string(), "who.json is not a list of shortcuts"),
        ("key.json", json!({"cut.split": ["hyper+b"]}).to_string(), "key.json is not a list of shortcuts"),
        ("twice.json", json!({"cut.split": ["f5"], "marker.add": ["F5"]}).to_string(), "twice.json: F5 stands for Split and for Add marker"),
    ] {
        std::fs::write(d.join(name), text).unwrap();
        let said = load(&mut r, &d.join(name));
        assert!(said.contains(why), "{name}: {said}");
        assert_eq!(all(&r), mine, "{name}");
    }
    // a key that another command comes with is that of the file, and who lost it is said
    std::fs::write(d.join("takes.json"), json!({"marker.add": ["b"]}).to_string()).unwrap();
    r.person("prefs", json!({"op": "keymap_preset", "name": "pounce"})).unwrap();
    r.settle();
    let said = load(&mut r, &d.join("takes.json"));
    assert!(said.contains("Split lost theirs"), "{said}");
    assert_eq!((r.keys("marker.add"), r.keys("cut.split")), (vec!["b".to_string()], vec![]));
    let _ = std::fs::remove_dir_all(d);
}
/// Sets of keys after other editors: chosen by hand and by the command they are the same, one key is one command, the keys work, and a set that is
/// saved and loaded is that set.
#[test]
fn sets_of_shortcuts_after_other_editors() {
    let d = std::env::temp_dir().join(format!("pounce-sets-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let mut r = Rig::shortcuts();
    let all = |r: &Rig| registry::CMDS.iter().map(|c| (c.id, r.keys(c.id))).collect::<BTreeMap<_, _>>();
    let delivered = all(&r);
    let mut seen = vec![delivered.clone()];
    for (id, _, _) in pn_views::keysets::CHOICES.iter().filter(|c| c.0 != "pounce" && c.0 != "own") {
        r.person("prefs", json!({"op": "set", "values": {"shortcuts": id}})).unwrap();
        r.settle();
        let keys = all(&r);
        assert!(!seen.contains(&keys), "{id} is no set of its own");
        assert!(r.h.ui.cmds.conflicts().iter().all(|c| registry::CMDS.iter().all(|d| d.id != c.1)), "{id}: {:?}", r.h.ui.cmds.conflicts());
        let o = r.person("prefs", json!({"op": "get", "keys": ["shortcuts"]})).unwrap().json;
        assert_eq!(o["settings"][0]["value"], json!(id));
        // through a file
        let text = serde_json::to_string(&r.sh.s.prefs.keys).unwrap();
        r.person("prefs", json!({"op": "set", "values": {"shortcuts": "pounce"}})).unwrap();
        r.settle();
        assert_eq!(all(&r), delivered);
        let file = d.join("set.json");
        std::fs::write(&file, &text).unwrap();
        r.person("prefs", json!({"op": "keymap_import", "path": file})).unwrap();
        r.settle();
        assert_eq!(all(&r), keys, "{id}");
        assert_eq!(r.person("prefs", json!({"op": "get", "keys": ["shortcuts"]})).unwrap().json["settings"][0]["value"], json!(id));
        seen.push(keys);
    }
    // what people know of them
    for (id, key, cmd) in [("premiere", "cmd+k", "cut.split"), ("finalcut", "cmd+b", "cut.split"), ("resolve", "cmd+b", "cut.split"), ("finalcut", "e", "place.append"), ("premiere", "'", "range.removeClose"), ("resolve", "f11", "place.replace")] {
        r.person("prefs", json!({"op": "set", "values": {"shortcuts": id}})).unwrap();
        r.settle();
        assert_eq!(r.h.ui.cmds.lookup(Shortcut::parse(key).unwrap()).map(|d| d.id), Some(cmd), "{id} {key}");
    }
    // the key splits
    r.person("prefs", json!({"op": "set", "values": {"shortcuts": "premiere"}})).unwrap();
    r.h.ui.run("go.start");
    r.settle();
    r.h.ui.run("step.forward");
    r.settle();
    let n = r.sh.s.seq().unwrap().video[0].clips.len();
    r.run("key cmd+k");
    assert_eq!(r.sh.s.seq().unwrap().video[0].clips.len(), n + 1);
    // by hand: the row of the settings
    let row = r.find("settings/group.appearance/shortcuts/value").0;
    r.run(&format!("click {row}"));
    r.run("key home\nkey enter");
    assert!(r.sh.s.prefs.keys.is_empty() && all(&r) == delivered, "{:?}", r.sh.s.prefs.keys);
    let _ = std::fs::remove_dir_all(d);
}
/// The editor of shortcuts as a command: what it lists, gives, takes, refuses, writes and reads is what the window shows and does, and the window has it
/// at once; an agent is asked about as with any setting of the application.
#[test]
fn the_keys_are_a_command() {
    let d = std::env::temp_dir().join(format!("pounce-keymap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let mut r = Rig::shortcuts();
    let all = |r: &Rig| registry::CMDS.iter().map(|c| (c.id.to_string(), r.keys(c.id))).collect::<BTreeMap<_, _>>();
    let get = |r: &mut Rig, a: Value| r.person("prefs", a).unwrap().json;
    let listed = |o: &Value| -> BTreeMap<String, Vec<String>> {
        o["commands"].as_array().unwrap().iter().map(|c| (c["id"].as_str().unwrap().to_string(), c["keys"].as_array().unwrap().iter().map(|k| k.as_str().unwrap().to_string()).collect())).collect()
    };
    let delivered = all(&r);
    let o = get(&mut r, json!({"op": "keymap_get"}));
    assert_eq!((listed(&o), &o["preset"], &o["changed"], &o["conflicts"]), (delivered.clone(), &json!("pounce"), &json!(0), &json!([])));
    assert_eq!(o["presets"].as_array().unwrap().iter().map(|p| p["id"].as_str().unwrap()).collect::<Vec<_>>(), pn_views::keysets::CHOICES.iter().map(|c| c.0).collect::<Vec<_>>());
    // the same is found as in the window, and what is shown is written as it is there
    for text in ["Split all", "全部轨道", "shift+b", "⇧⌘S", "qbgdfg"] {
        let o = get(&mut r, json!({"op": "keymap_get", "text": text}));
        let there = listed(&o);
        let seen = r.search(text);
        assert!(!seen.is_empty() && seen.len() < delivered.len(), "{text}: {seen:?}");
        // (the list of the window shows what there is room for)
        for (id, keys) in seen {
            let c = o["commands"].as_array().unwrap().iter().find(|c| c["id"] == id).unwrap_or_else(|| panic!("{text}: {id}: {there:?}"));
            let shown: Vec<&str> = c["shown"].as_array().unwrap().iter().map(|k| k.as_str().unwrap()).collect();
            assert_eq!(if shown.is_empty() { "No shortcut".into() } else { shown.join(", ") }, keys, "{text}: {id}");
        }
    }
    r.search("");
    assert_eq!(listed(&get(&mut r, json!({"op": "keymap_get", "keys": ["cut.split"]}))).len(), 1);
    // what another command has is refused as the window says it, and taken over when that is said; the window has it at once
    let before = r.sh.s.prefs.clone();
    let e = r.person("prefs", json!({"op": "keymap_set", "values": {"marker.add": "b"}})).err().unwrap();
    assert!(e.contains("B is used by Split (cut.split)") && e.contains("take=true"), "{e}");
    for (v, why) in [
        (json!({"marker.add": "cmd+q"}), "⌘Q belongs to the system"),
        (json!({"marker.add": "hyper+b"}), "not a key"),
        (json!({"marker.add": 5}), "a list of keys"),
        (json!({"marker.ad": "f5"}), "marker.add"),
        (json!({"marker.add": "f5", "cut.join": ["f6", "F5"]}), "F5 stands for"),
        (json!({}), "required"),
    ] {
        let e = r.person("prefs", json!({"op": "keymap_set", "values": v, "take": true})).err().unwrap();
        assert!(e.contains(why), "{v}: {e}");
    }
    assert_eq!((&r.sh.s.prefs, all(&r)), (&before, delivered.clone()), "nothing yet");
    let o = r.person("prefs", json!({"op": "keymap_set", "values": {"marker.add": ["shift+cmd+F9", "b"]}, "take": true})).unwrap().json;
    assert_eq!(o["lost"], json!([{"command": "cut.split", "name": "Split", "name_zh": registry::CMDS.iter().find(|c| c.id == "cut.split").unwrap().zh, "key": "b", "shown": "B", "to": "marker.add"}]), "{o}");
    assert_eq!((o["changed"]["marker.add"]["to"].clone(), o["preset"].clone()), (json!(["shift+cmd+f9", "b"]), json!("own")));
    r.settle();
    assert_eq!((r.keys("marker.add"), r.keys("cut.split")), (vec!["shift+cmd+f9".to_string(), "b".to_string()], vec![]));
    r.search("Add marker");
    assert_eq!(r.listed()["marker.add"], "⇧⌘F9, B");
    r.search("");
    let mine = all(&r);
    assert_eq!(listed(&get(&mut r, json!({"op": "keymap_get"}))), mine);
    // into a file and from it; the file is not replaced without a word
    let f = d.join("mine.json");
    r.person("prefs", json!({"op": "keymap_export", "path": f})).unwrap();
    let e = r.person("prefs", json!({"op": "keymap_export", "path": f})).err().unwrap();
    assert!(e.contains("overwrite=true"), "{e}");
    // every set of keys, and back to the delivered ones
    for c in pn_views::keysets::CHOICES.iter().filter(|c| c.0 != "own") {
        let o = r.person("prefs", json!({"op": "keymap_preset", "name": c.0})).unwrap().json;
        r.settle();
        assert_eq!((o["preset"].clone(), &r.sh.s.prefs.keys), (json!(c.0), &pn_views::keysets::keys(pn_views::keysets::CHOICES.iter().position(|x| x.0 == c.0).unwrap())));
        assert_eq!(listed(&get(&mut r, json!({"op": "keymap_get"}))), all(&r), "{}", c.0);
    }
    for (name, why) in [("own", "keymap_set"), ("avid", "premiere")] {
        let e = r.person("prefs", json!({"op": "keymap_preset", "name": name})).err().unwrap();
        assert!(e.contains(why), "{e}");
    }
    r.person("prefs", json!({"op": "keymap_preset", "name": "Pounce"})).unwrap();
    r.settle();
    assert!(r.sh.s.prefs.keys.is_empty() && all(&r) == delivered);
    let o = r.person("prefs", json!({"op": "keymap_import", "path": f})).unwrap().json;
    r.settle();
    assert_eq!((all(&r), o["changed"]["marker.add"]["to"].clone()), (mine.clone(), json!(["shift+cmd+f9", "b"])));
    for (name, text, why) in [
        ("none.json", "no keys".to_string(), "not a list of shortcuts"),
        ("list.json", "[]".to_string(), "not a list of shortcuts"),
        ("who.json", json!({"no.such": ["b"]}).to_string(), "there is no command 'no.such'"),
        ("text.json", json!({"cut.split": "b"}).to_string(), "no list of keys"),
        ("q.json", json!({"cut.split": ["cmd+q"]}).to_string(), "⌘Q belongs to the system"),
        ("twice.json", json!({"cut.split": ["f5"], "marker.add": ["F5"]}).to_string(), "F5 stands for cut.split and for marker.add"),
    ] {
        std::fs::write(d.join(name), text).unwrap();
        let e = r.person("prefs", json!({"op": "keymap_import", "path": d.join(name)})).err().unwrap();
        assert!(e.contains(why) && e.contains(name), "{name}: {e}");
        assert_eq!(all(&r), mine, "{name}");
    }
    // null: as it comes, and whoever has that key now loses it
    let o = r.person("prefs", json!({"op": "keymap_set", "values": {"cut.split": null}, "take": true})).unwrap().json;
    r.settle();
    assert_eq!((r.keys("cut.split"), r.keys("marker.add")), (delivered["cut.split"].clone(), vec!["shift+cmd+f9".to_string()]), "{o}");
    // the settings that are kept are these, for whoever reads them without a window
    assert_eq!(get(&mut r, json!({"op": "keymap_get", "keys": ["marker.add"]}))["commands"][0]["delivered"], json!(["m"]));
    // an agent: as any other setting
    use pn_views::agent::{Class, class_of};
    assert!(class_of("prefs", &json!({"op": "keymap_get"})).is_none());
    for op in ["keymap_set", "keymap_preset", "keymap_import", "keymap_export"] {
        assert!(class_of("prefs", &json!({"op": op})) == Some(Class::Interface) && class_of("prefs", &json!({"op": "set", "values": {"shortcuts": "premiere"}})) == Some(Class::Interface), "{op}");
    }
    let _ = std::fs::remove_dir_all(d);
}
// ------------------------------------------------------------------ mcp-ui-drive
/// A picture that came from an agent's call, as eight bits: width, height, RGBA.
fn picture(o: &Out) -> (u32, u32, Vec<[u8; 4]>) {
    assert_eq!((o.images.len(), o.images[0].mime), (1, "image/png"));
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let f = std::env::temp_dir().join(format!("pounce-shot-{}-{}.png", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::write(&f, &o.images[0].bytes).unwrap();
    let i = pn_media::load_image(&f).unwrap();
    let _ = std::fs::remove_file(f);
    (i.w, i.h, i.px.iter().map(|p| p.map(|x| (x * 255.0).round() as u8)).collect())
}
/// A picture of the interface shows the interface as it is in that moment, whole or one panel of it, at the width that was asked for.
#[test]
fn pictures_of_the_interface_show_it() {
    let mut r = Rig::new(Some(Lang::En));
    let mut last: Vec<Vec<[u8; 4]>> = vec![];
    for page in [Page::Edit, Page::Color] {
        r.h.ui.run(&format!("page.{}", page.id()));
        r.settle();
        // the viewer has its picture, in the size that it has on this page, and nothing comes any more
        let t = Instant::now();
        let mut was = None;
        loop {
            r.settle();
            let pb = r.sh.s.app.engine.playback.clone();
            let shown = pb.current().filter(|f| f.complete && pb.settled()).map(|f| (f.tex.width(), f.tex.height()));
            let now = picture(&r.agent("ui_snapshot", json!({"kind": "image", "width": 4096})).unwrap()).2;
            if shown.is_some() && was.as_ref() == Some(&now) {
                break;
            }
            assert!(t.elapsed().as_secs() < 60, "{}: the window does not come to rest: {shown:?}", page.id());
            was = Some(now);
            std::thread::sleep(Duration::from_millis(100));
        }
        let o = r.agent("ui_snapshot", json!({"kind": "image", "width": 4096})).unwrap();
        let (w, h, px) = picture(&o);
        assert_eq!((w, h, o.json["width"].as_u64(), o.json["scale"].as_f64()), (1728, 1117, Some(1728), Some(1.0)));
        // what the window draws
        let opts = pn_ui::render::FrameOpts { clear: r.h.ui.theme.bg_app, wide: false, headroom: 1.0, time: r.h.ui.time() as f32 };
        let (own, _) = r.paint.render_rgba8(&mut r.h.ui.draw, w, h, &opts).unwrap();
        let far = px.iter().zip(own.chunks_exact(4)).filter(|(a, b)| (0..3).any(|c| a[c].abs_diff(b[c]) > 2)).count();
        assert!(far * 500 < px.len(), "{}: {far} of {} points are not those of the window", page.id(), px.len());
        // it is a picture of something, and another one on another page
        let colours: std::collections::BTreeSet<[u8; 4]> = px.iter().copied().collect();
        assert!(colours.len() > 100, "{} colours", colours.len());
        let panels = [("inspector", "inspector/panel"), ("timeline", "timeline/panel"), ("viewer", "viewer/panel")];
        for (panel, node) in panels.iter().filter(|_| page == Page::Edit) {
            let o = r.agent("ui_snapshot", json!({"kind": "image", "panel": panel, "width": 4096})).unwrap();
            let (pw, ph, part) = picture(&o);
            // where it lies on the page, by the tree
            let at = r.rect(&format!("{}/{node}", page.id()));
            assert!((at.w - pw as f32).abs() <= 2.0 && (at.h - ph as f32).abs() <= 40.0, "{panel}: {pw} x {ph}, {at:?}");
            let (x0, y0) = (at.x.round() as u32, (at.b().round() as u32).saturating_sub(ph));
            let same = |dy: u32| (0..ph).step_by(3).flat_map(|y| (0..pw).step_by(3).map(move |x| (x, y))).filter(|(x, y)| part[(y * pw + x) as usize] == px[((y + dy) * w + x + x0) as usize]).count();
            let all = (ph.div_ceil(3) * pw.div_ceil(3)) as usize;
            assert!(same(y0) * 100 > all * 99, "{panel} on {}: {} of {all}", page.id(), same(y0));
        }
        assert!(r.agent("ui_snapshot", json!({"kind": "image", "panel": "no such"})).is_err());
        // smaller: the same picture, averaged
        let (sw, sh, small) = picture(&r.agent("ui_snapshot", json!({"kind": "image", "width": 432})).unwrap());
        assert_eq!((sw, sh), (432, 279));
        let mean = |p: &[[u8; 4]]| p.iter().map(|p| (p[0] as f64 + p[1] as f64 + p[2] as f64) / 3.0).sum::<f64>() / p.len() as f64;
        assert!((mean(&small) - mean(&px)).abs() < 1.0, "{} {}", mean(&small), mean(&px));
        last.push(px);
    }
    let differ = last[0].iter().zip(&last[1]).filter(|(a, b)| a != b).count();
    assert!(differ * 4 > last[0].len(), "two pages are two pictures: {differ}");
}
/// What an agent drags comes to what the command does: a slider, and a clip on its track.
#[test]
fn a_drag_of_an_agent_is_the_command() {
    let mut r = Rig::new(Some(Lang::En));
    let c = r.sh.s.seq().unwrap().video[0].clips[2].id;
    r.sh.s.click(Obj::Clip(c), None);
    r.settle();
    let project = |r: &Rig| serde_json::to_string(&*r.sh.s.app.engine.doc.snapshot()).unwrap();
    let before = project(&r);
    // a slider
    let path = r.h.tree().nodes.iter().find(|n| n.path.ends_with("clip∕composite/opacity/slider")).map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", r.h.dump()));
    let n = r.sh.s.app.engine.doc.position().0;
    r.agent("ui_control", json!({"op": "act", "path": path, "gesture": "drag", "value": "-40 0"})).unwrap();
    r.settle();
    let dragged = project(&r);
    assert!(dragged != before && r.sh.s.app.engine.doc.position().0 == n + 1);
    let got = r.call("param_get", json!({"target": format!("clip:{c}"), "params": ["opacity"]}));
    let v = got["params"][0]["value"].clone();
    assert!(v.as_f64().is_some_and(|v| v > 1.0 && v < 99.0), "{got}");
    assert!(r.sh.s.app.engine.doc.undo());
    r.settle();
    assert_eq!(project(&r), before);
    r.call("param_set", json!({"target": format!("clip:{c}"), "values": {"opacity": v}}));
    assert_eq!(project(&r), dragged, "the slider");
    assert!(r.sh.s.app.engine.doc.undo());
    r.settle();
    // a clip
    let start = |r: &Rig| r.sh.s.seq().unwrap().clip(c).unwrap().start;
    let t0 = start(&r);
    r.agent("ui_control", json!({"op": "act", "path": format!("edit/timeline/tracks/clip.{c}"), "gesture": "drag", "value": "160 0"})).unwrap();
    r.settle();
    let dragged = project(&r);
    let frames = r.sh.s.seq().unwrap().rate.to_frame_round(start(&r) - t0);
    assert!(frames > 0 && dragged != before, "{frames}");
    assert!(r.sh.s.app.engine.doc.undo());
    r.settle();
    assert_eq!(project(&r), before);
    r.call("edit", json!({"op": "move", "clips": [format!("clip:{c}")], "dt": format!("{frames}f")}));
    assert_eq!(project(&r), dragged, "the clip");
}
// ------------------------------------------------------------------ mcp-events: selection and playhead
/// What is selected and where the playhead is are events, with whose hand it was.
#[test]
fn selection_and_playhead_are_events() {
    let mut r = Rig::new(Some(Lang::En));
    let clips: Vec<u64> = r.sh.s.seq().unwrap().video[0].clips.iter().map(|c| c.id).collect();
    let after = |r: &Rig, n: u64, kind: &str| -> (Vec<Value>, u64) {
        let o = r.sh.s.app.call(&Ctx { actor: "agent:reader", ..Ctx::none() }, "collab", json!({"op": "follow", "after": n, "kinds": [kind]})).unwrap().json;
        (o["events"].as_array().unwrap().clone(), o["last"].as_u64().unwrap())
    };
    let (_, n) = after(&r, 0, "selection");
    r.run(&format!("click edit/timeline/tracks/clip.{}", clips[1]));
    let (v, n) = after(&r, n, "selection");
    assert!(v.last().is_some_and(|e| e["by"] == "person" && e["selected"] == json!([format!("clip:{}", clips[1])])), "{v:?}");
    r.agent("ui_control", json!({"op": "select", "objects": [format!("clip:{}", clips[2])]})).unwrap();
    r.settle();
    let (v, n) = after(&r, n, "selection");
    assert!(v.len() == 1 && v[0]["selected"] == json!([format!("clip:{}", clips[2])]) && v[0]["by"] == "agent:test", "{v:?}");
    // nothing new: no event
    r.settle();
    assert!(after(&r, n, "selection").0.is_empty());
    // the playhead, by a key of the person and by an agent
    let (_, n) = after(&r, 0, "playhead");
    r.run("key right");
    let (v, n) = after(&r, n, "playhead");
    assert!(v.last().is_some_and(|e| e["by"] == "person" && e["playing"] == false && e["at"]["f"].is_number()), "{v:?}");
    std::thread::sleep(Duration::from_millis(300));
    r.agent("ui_control", json!({"op": "seek", "at": "2s"})).unwrap();
    r.settle();
    let (v, _) = after(&r, n, "playhead");
    assert!(v.iter().any(|e| e["at"]["f"] == 50 && e["by"] == "agent:test"), "{v:?}");
}
/// The manual in the window: searched as it is typed, in the language of the interface, a page is read in place, and words that are nowhere say so. (ui-help)
#[test]
fn the_manual_is_searched_in_the_window() {
    for (lang, words, id, has) in [(Lang::En, "trim", "command:trim", "ripple"), (Lang::Zh, "辉光", "effect:glow", "阈值")] {
        let mut r = Rig::sized(Some(lang), 3600.0, 3000.0);
        r.h.ui.run("app.manual");
        r.settle();
        r.run("scroll edit/inspector/body/scroll 0 -9000");
        let field = r.h.tree().nodes.iter().find(|n| n.path.ends_with("manual-search")).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no field\n{}", r.h.dump()));
        r.run(&format!("click {field}\ntype {words}"));
        r.settle();
        r.run("scroll edit/inspector/body/scroll 0 -9000");
        let row = r.h.tree().nodes.iter().find(|n| n.role == Role::Row && n.path.contains(&format!("manual.{id}"))).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no page\n{}", r.h.dump()));
        r.run(&format!("click {row}"));
        let text = r.h.tree().nodes.iter().find(|n| n.path.contains(&format!("manual-text.{id}"))).map(|n| n.label.clone()).unwrap_or_default();
        assert!(text.to_lowercase().contains(has) && text.len() > 60, "{text}");
        r.run(&format!("click {field}\nkey cmd+a\ntype zzzzqqq"));
        assert!(r.h.tree().nodes.iter().any(|n| n.path.ends_with("manual-none")));
    }
}
/// A layout of the panels is kept by name, loaded over another one, reset, loaded again and removed, and each comes back with one press; it is the same after
/// a restart (the settings of the window written and read). (ui-workspaces)
#[test]
fn layouts_are_kept_by_name() {
    let mut r = Rig::sized(Some(Lang::En), 1728.0, 1117.0);
    let place = |r: &Rig| -> Vec<(String, [i32; 4])> { let mut v: Vec<(String, [i32; 4])> = r.h.tree().nodes.iter().filter(|n| n.role == Role::Panel && !n.visible.is_empty()).map(|n| (n.path.clone(), [n.rect.x as i32, n.rect.y as i32, n.rect.w as i32, n.rect.h as i32])).collect(); v.sort(); v };
    let usual = place(&r);
    // the browser goes, the mixer comes, a splitter is pulled
    r.run("command panel.mixer");
    r.run("command panel.browser");
    let mine = place(&r);
    assert_ne!(usual, mine);
    let keep = |r: &mut Rig, name: &str| {
        r.h.ui.run("workspace.save");
        r.settle();
        r.run("scroll edit/inspector/body/scroll 0 -9000");
        let f = r.h.tree().nodes.iter().find(|n| n.path.ends_with("workspace-name")).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no field\n{}", r.h.dump()));
        r.run(&format!("click {f}\ntype {name}\nkey enter"));
        r.settle();
    };
    keep(&mut r, "Mix");
    let mine = place(&r);
    assert_eq!(pn_views::workspaces::names(&r.h.ui), ["Mix"]);
    r.run("command layout.reset");
    r.settle();
    assert_ne!(place(&r), mine);
    let before = place(&r);
    let Rig { sh, h, .. } = &mut r;
    assert!(pn_views::workspaces::load(&mut sh.s, &mut h.ui, "Mix"));
    r.settle();
    assert_eq!(place(&r), mine);
    r.h.ui.run("workspace.back");
    r.settle();
    assert_eq!(place(&r), before, "what was there before comes back");
    // written and read again, as at the next start
    let text = r.h.ui.persist.save();
    r.h.ui.persist = pn_ui::core::Persist::load(&text);
    assert_eq!(pn_views::workspaces::names(&r.h.ui), ["Mix"]);
    let Rig { sh, h, .. } = &mut r;
    assert!(pn_views::workspaces::load(&mut sh.s, &mut h.ui, "Mix") && !pn_views::workspaces::load(&mut sh.s, &mut h.ui, "None"));
    r.settle();
    assert_eq!(place(&r), mine);
}
/// A macro is recorded with a switch, named where it is kept, has a command of its own at once, runs by the key that this command was given, as one step, with
/// the same result as by hand; its command says whose it is, and is unavailable with a reason when it has none. Removed, its command is free. (script-macro)
#[test]
fn a_macro_is_recorded_and_runs_by_a_key() {
    let mut r = Rig::sized(Some(Lang::En), 3600.0, 3000.0);
    let markers = |r: &Rig| r.sh.s.app.engine.doc.snapshot().active().map_or(0, |q| q.markers.len());
    assert!(r.h.ui.cmds.reason("macro.run1").is_some_and(|w| w.contains("No macro")));
    r.h.ui.run("macro.record");
    r.until("it is recording", |r| r.sh.s.win.macros.recording);
    r.until("that is said", |r| r.said().iter().any(|t| t.contains("being recorded")));
    let before = markers(&r);
    r.person("marker", json!({"op": "add", "at": "7f", "name": "one"})).unwrap();
    r.person("marker", json!({"op": "add", "at": "9f", "name": "two"})).unwrap();
    r.h.ui.run("macro.record");
    r.settle();
    r.run("scroll edit/inspector/body/scroll 0 -9000");
    let field = r.h.tree().nodes.iter().find(|n| n.path.ends_with("macro-name")).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no field\n{}", r.h.dump()));
    r.run(&format!("click {field}\ntype Two marks\nkey enter"));
    r.until("it is kept", |r| !r.sh.s.win.macros.recording && pn_views::macros::slot(&r.h.ui, 0).as_deref() == Some("Two marks"));
    r.settle();
    assert_eq!((r.h.ui.cmds.label("macro.run1"), r.h.ui.cmds.reason("macro.run1")), ("Run Two marks".into(), None));
    // the key of a person
    r.person("prefs", json!({"op": "keymap_set", "values": {"macro.run1": "ctrl+alt+cmd+m"}})).unwrap();
    r.settle();
    let steps = r.sh.s.app.engine.doc.history().len();
    r.run("key ctrl+alt+cmd+m");
    r.until("it ran", |r| markers(r) >= before + 3 || r.sh.s.app.engine.doc.history().len() > steps);
    r.settle();
    assert_eq!(r.sh.s.app.engine.doc.history().len(), steps + 1, "one step");
    r.run("scroll edit/inspector/body/scroll 0 -9000");
    let gone = r.h.tree().nodes.iter().find(|n| n.label == "Remove Two marks").map(|n| n.path.clone()).unwrap();
    r.run(&format!("click {gone}"));
    r.until("its command is free", |r| pn_views::macros::slot(&r.h.ui, 0).is_none());
    r.settle();
    assert!(r.h.ui.cmds.reason("macro.run1").is_some());
}
/// Presets of an ingest are kept, changed and removed in the Inspector of the application; what is typed counts at once, what cannot be is refused and said,
/// and a preset that was removed comes back with one press. Rules that an agent gave it stay. (media-ingest)
#[test]
fn ingest_presets_are_kept_in_the_window() {
    let mut r = Rig::sized(Some(Lang::En), 3600.0, 3000.0);
    let kept = |n: &str| pn_engine::ingest_presets::get(n).ok().map(|p| serde_json::Value::Object(p.values));
    r.h.ui.run("media.ingestPresets");
    r.settle();
    let field = |r: &Rig, key: &str| r.h.tree().nodes.iter().find(|n| n.path.ends_with(key) && n.path.contains("app/")).map(|n| n.path.clone()).unwrap_or_else(|| panic!("no {key}\n{}", r.h.dump()));
    let into_view = |r: &mut Rig, p: &str| {
        for _ in 0..20 {
            if r.h.tree().nodes.iter().any(|n| n.path == p && n.visible.h > n.rect.h - 1.0) {
                return;
            }
            r.run("scroll edit/inspector/body/scroll 0 -120");
        }
    };
    let p = field(&r, "ingest-name");
    r.run(&format!("click {p}\ntype Night shoot\nkey enter"));
    r.until("the preset", |_| kept("Night shoot").is_some());
    assert_eq!(kept("Night shoot").unwrap()["verify"], "xxh64");
    // with a rule of an agent
    r.agent("media_manage", json!({"op": "ingest_save", "name": "Night shoot", "overwrite": true, "values": {"rules": [{"text": "kind:audio", "values": {"notes": "wild"}}], "proxy": {"height": 720}}})).unwrap();
    pn_engine::ingest_presets::look_again();
    r.until("its values", |r| r.h.tree().nodes.iter().any(|n| n.path.ends_with("rename")));
    for (key, text) in [("/rename", "N_{counter}"), ("/bin", "Rushes/{date}"), ("/name", "{card}"), ("/keywords", "night, exterior"), ("/scene", "7")] {
        let p = field(&r, &format!("Night shoot{key}"));
        into_view(&mut r, &p);
        r.run(&format!("click {p}\ntype {text}\nkey enter"));
        r.settle();
        std::thread::sleep(Duration::from_millis(50));
        pn_engine::ingest_presets::look_again();
        r.settle();
    }
    let want = json!({"rules": [{"text": "kind:audio", "values": {"notes": "wild"}}], "proxy": {"height": 720}, "rename": "N_{counter}", "bin": "Rushes/{date}", "name": "{card}", "values": {"keywords": ["night", "exterior"], "meta": {"scene": "7"}}});
    r.until("all of it", |_| kept("Night shoot").as_ref() == Some(&want));
    // what cannot be is said, and nothing is changed
    r.run("scroll edit/inspector/body/scroll 0 400");
    let p = field(&r, "Night shoot/rename");
    into_view(&mut r, &p);
    r.run(&format!("click {p}\nkey cmd+a\ntype {{what}}\nkey enter"));
    r.until("why not", |r| r.said().iter().any(|t| t.contains("There is no word")));
    assert_eq!(kept("Night shoot"), Some(want.clone()));
    let p = r.h.tree().nodes.iter().find(|n| n.label == "Remove Night shoot").map(|n| n.path.clone()).unwrap();
    into_view(&mut r, &p);
    r.run(&format!("click {p}"));
    r.until("it is gone", |_| kept("Night shoot").is_none());
    r.until("it is said", |r| r.said().iter().any(|t| t.contains("Night shoot removed")));
    r.h.ui.run("ingest.back");
    r.until("it is back", |_| kept("Night shoot") == Some(want.clone()));
}
// ------------------------------------------------------------------ mcp-recipes
/// The list of recipes in the application's Inspector: where each comes from and whether a person has reviewed it on this Mac; what one does is read there,
/// step by step, and found good with a button, which is the person's word for exactly that text. The hand of an agent does not press it, and what came in its
/// place since it was read is not reviewed by it. In both languages.
#[test]
fn recipes_are_reviewed_in_the_window() {
    let make = |id: &str, name: &str, at: u32| {
        json!({"recipe": 1, "id": id, "version": "1", "name": {"en": name, "zh": "放标记"}, "about": {"en": "Puts a mark", "zh": "放一个标记"}, "params": [],
            "steps": [{"id": "m", "about": "a mark", "tool": "marker", "args": {"op": "add", "at": at, "name": "here"}}]})
    };
    let mut r = Rig::sized(Some(Lang::En), 3600.0, 3000.0);
    r.h.ui.persist.set_bool("section/app/recipes", true);
    r.agent("recipe", json!({"op": "save", "recipe": make("of_film", "Put a mark", 1)})).unwrap();
    r.agent("recipe", json!({"op": "save", "recipe": make("of_mine", "Put another", 2), "to": "library"})).unwrap();
    r.h.ui.run("app.settings");
    r.settle();
    let state = |r: &Rig, name: &str| r.h.tree().nodes.iter().find(|n| n.role == Role::Row && n.label == name && n.path.contains("/recipe.")).map(|n| n.value.clone()).unwrap_or_default();
    r.until("the list", |r| !state(r, "Put a mark").is_empty());
    assert_eq!(state(&r, "Put a mark"), "Not reviewed here · of this project");
    assert_eq!(state(&r, "Put another"), "Not reviewed here · of the library");
    let bundled = pn_commands::tools::bundled_recipes();
    assert!(bundled.iter().all(|b| state(&r, &b.name.en) == "Comes with Pounce"), "{:?}", bundled.iter().map(|b| (b.name.en.clone(), state(&r, &b.name.en))).collect::<Vec<_>>());
    let button = |r: &Rig, label: &str| r.h.tree().nodes.iter().find(|n| n.label == label && n.path.contains("/recipe.")).map(|n| n.path.clone());
    let press = |r: &mut Rig, label: &str| {
        let p = button(r, label).unwrap_or_else(|| panic!("no {label}\n{}", r.h.dump()));
        r.run(&format!("click {p}"));
    };
    let reads = |r: &Rig, what: &str| r.h.tree().nodes.iter().any(|n| n.path.contains("/recipe.") && n.label.contains(what));
    // nothing is found good before it was read
    assert!(button(&r, "It is good").is_none());
    press(&mut r, "Show what Put a mark does");
    r.until("what it does", |r| reads(r, "marker add"));
    assert!(reads(&r, "Puts a mark") && reads(&r, "1. marker add · a mark · at=1 name=\"here\""), "{}", r.h.dump());
    // in the hand of an agent it does nothing
    r.sh.s.agent.set_rights(1);
    let p = button(&r, "It is good").unwrap();
    r.reveal(&p);
    let o = r.agent("ui_control", json!({"op": "act", "path": p}));
    r.settle();
    assert!(r.person("recipe", json!({"op": "get", "id": "of_film"})).unwrap().json["reviewed"] == false, "{:?}", o.map(|o| o.json));
    // (the window itself says no: it does not ask the command, which would refuse it as long as the hand is there)
    assert!(r.said().iter().any(|t| t.contains("A person reviews recipes")), "{:?}", r.said());
    // (the hand of the agent is off the window: what comes now is the person's)
    std::thread::sleep(Duration::from_millis(500));
    r.settle();
    // another one in its place since it was read, while the window does not know it yet (one of the library, it looks every other second): three times, so that
    // it is so at least once
    press(&mut r, "Show what Put another does");
    for at in [11, 12, 13] {
        r.until("the button", |r| button(r, "It is good").is_some());
        r.agent("recipe", json!({"op": "save", "recipe": make("of_mine", "Put another", at), "to": "library", "overwrite": true})).unwrap();
        press(&mut r, "It is good");
        r.settle();
        assert!(r.person("recipe", json!({"op": "get", "id": "of_mine"})).unwrap().json["reviewed"] == false, "{at} was not read");
        r.until("read again", |r| reads(r, &format!("at={at}")));
    }
    // in its place under the eyes: it is read first
    let here = r.sh.s.app.clone();
    press(&mut r, "Show what Put a mark does");
    r.until("the button", |r| button(r, "It is good").is_some());
    r.agent("recipe", json!({"op": "save", "recipe": make("of_film", "Put a mark", 9), "overwrite": true})).unwrap();
    let t = Instant::now();
    while !reads(&r, "at=9") {
        assert!(t.elapsed().as_secs() < 60);
        r.step();
    }
    assert!(button(&r, "It is good").is_none(), "nobody has read it yet");
    r.until("the button again", |r| button(r, "It is good").is_some());
    // the person
    press(&mut r, "It is good");
    r.until("reviewed", |r| state(r, "Put a mark") == "Reviewed here · of this project");
    assert!(button(&r, "It is good").is_none() && r.said().iter().any(|t| t.contains("Put a mark is reviewed on this Mac")), "{:?}", r.said());
    let n = here.project().active().unwrap().markers.len();
    r.agent("recipe", json!({"op": "run", "id": "of_film"})).unwrap();
    assert_eq!(here.project().active().unwrap().markers.len(), n + 1);
    // by keys as well, and in Chinese
    press(&mut r, "Hide what Put a mark does");
    assert!(!reads(&r, "marker add"));
    r.person("prefs", json!({"op": "set", "values": {"language": "zh"}})).unwrap();
    r.settle();
    pn_ui::i18n::set_thread_lang(Some(Lang::Zh));
    r.until("Chinese", |r| r.h.tree().nodes.iter().any(|n| n.value.contains("本机未审核")));
    let w: Vec<(String, String)> = r.h.tree().nodes.iter().filter(|n| n.path.contains("/recipe.")).map(|n| (n.label.clone(), n.value.clone())).collect();
    assert!(w.iter().any(|x| x.0 == "放标记" && x.1.contains("本机已审核")), "{w:?}");
    pn_ui::i18n::set_thread_lang(Some(Lang::En));
}
