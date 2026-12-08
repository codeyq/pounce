//! b-mend59: the person's word about voices against every move in the history (aud-voice-tools), names of agents and panels read one way
//! (script-panels), the templates of graphics in archives and packages (title-html).
//!
//! The helper `pounce-web` is that of pn-media (`cargo build -p pn-media --bin pounce-web`), signed here as tools/bundle.sh signs it. The voices are
//! packages made by the test; the voices of the system are not asked.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_vision::forms::{Form, halves};
use pn_vision::nets::{self, For, Manifest, Package, Words};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
fn scratch() -> &'static Path {
    static D: OnceLock<PathBuf> = OnceLock::new();
    D.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("pn-b-mend59-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    })
}
fn helper() {
    static P: OnceLock<PathBuf> = OnceLock::new();
    let p = P.get_or_init(|| {
        let exe = std::env::current_exe().unwrap();
        let built = exe.ancestors().map(|d| d.join("pounce-web")).find(|f| f.is_file()).expect("cargo build -p pn-media --bin pounce-web");
        let p = scratch().join("pounce-web");
        std::fs::copy(built, &p).unwrap();
        let o = std::process::Command::new("/usr/bin/codesign").args(["--force", "--sign", "-", "--options", "runtime", "--entitlements"]).arg(Path::new(ROOT).join("tools/PounceWeb.entitlements")).arg(&p).output().unwrap();
        assert!(o.status.success(), "codesign: {}", String::from_utf8_lossy(&o.stderr));
        p
    });
    pn_media::web::set_helper(p.clone());
}
struct K {
    app: Arc<App>,
    _home: Home,
}
fn kit() -> K {
    let home = Home::new();
    let mut p = Project { next_id: 1000, uuid: new_uuid(), ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence {
        name: "T".into(),
        width: 320,
        height: 180,
        rate: FrameRate::new(25, 1),
        video: vec![Arc::new(Track { id: 5, ..Default::default() })],
        audio: vec![Arc::new(Track { id: 6, kind: TrackKind::Audio, ..Default::default() })],
        ..Default::default()
    });
    K { app: App::new(Engine::with(Document::new(p))), _home: home }
}
impl K {
    fn call_as(&self, actor: &str, tool: &str, a: Value) -> std::result::Result<Value, String> {
        pn_gpu::autorelease(|| self.app.call(&Ctx { actor, ..Ctx::none() }, tool, a)).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.call_as("person", tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e}"))
    }
    /// Refused for `actor`, with words that say why and name no other way round; nothing changed.
    #[track_caller]
    fn held(&self, actor: &str, tool: &str, a: Value) -> String {
        let (before, rev) = (self.app.project().consents.clone(), self.app.engine.doc.revision());
        let e = self.call_as(actor, tool, a.clone()).err().unwrap_or_else(|| panic!("{actor}: {tool} {a} went through; the records are now {:?}", self.app.project().consents));
        assert_eq!(self.app.project().consents, before, "{tool} {a}: {e}");
        assert_eq!(self.app.engine.doc.revision(), rev, "{tool} {a} changed something: {e}");
        assert!(e.contains("is the decision of the person at this Mac"), "{tool} {a}: {e}");
        for way in ["history(", "op=jump", "op=revert", "discard=true", "index="] {
            assert!(!e.contains(way), "{tool} {a}: the refusal points to {way}: {e}");
        }
        e
    }
    /// The person installs a panel that may call these, with every scope.
    fn panel(&self, name: &str, tools: &[&str]) {
        pn_commands::doors::with_all();
        self.app.doors.set(&[pn_commands::doors::Door::Panels]);
        let d = self._home.path().join("a panel");
        std::fs::create_dir_all(&d).unwrap();
        let scopes: Vec<&str> = pn_commands::scopes::ALL.iter().map(|s| s.id()).collect();
        std::fs::write(d.join("pounce-panel.json"), json!({"name": name, "entry": "index.html", "permissions": {"tools": tools, "scopes": scopes}}).to_string()).unwrap();
        std::fs::write(d.join("index.html"), "<!doctype html><html><body></body></html>").unwrap();
        self.ok("script", json!({"op": "panel_install", "path": d}));
    }
    fn last_of_ann(&self) -> Option<bool> {
        self.app.project().consents.iter().rev().find(|c| c.who == "Ann Example").map(|c| c.agreed)
    }
    fn at(&self) -> i64 {
        let h = self.ok("history", json!({"op": "list"}));
        h["entries"].as_array().unwrap().iter().find(|e| e["current"] == true).map(|e| e["index"].as_i64().unwrap()).unwrap()
    }
}
fn tone(f: f64, rate: u32, secs: f64) -> Vec<f32> {
    (0..(secs * rate as f64) as usize).map(|i| 0.4 * (std::f64::consts::TAU * f * i as f64 / rate as f64).sin() as f32).collect()
}
/// A voice of sounds ("a", "b", "c"), whose voice it is: `who`.
fn speech(id: &str, who: &str) -> Package {
    let mut s = vec![];
    for f in [200.0, 300.0, 400.0] {
        s.extend(tone(f, 16000, 0.1))
    }
    let numbers = halves(&s);
    let form = Form { rate: 16000, units: vec!["a".into(), "b".into(), "c".into()], lengths: vec![1600; 3], person: Some(who.into()), language: "en".into(), ..Default::default() };
    let licence = "Anybody may use it for anything.".to_string();
    let manifest = Manifest {
        pounce_network: 1,
        id: id.into(),
        name: Words { en: format!("Voice {id}"), zh: String::new() },
        version: "1".into(),
        is_for: For::Speech.id().into(),
        by: "Somebody".into(),
        made_of: String::new(),
        licence: "Free".into(),
        licence_sha256: nets::sha256(licence.as_bytes()),
        bytes: numbers.len() as u64,
        sha256: nets::sha256(&numbers),
        needs: Default::default(),
        form,
    };
    Package { manifest, is_for: For::Speech, numbers, licence }
}
fn ann(k: &K) {
    let f = scratch().join(format!("ann-{}.pouncenet", k.app.project().uuid));
    std::fs::write(&f, speech("ann.voice", "Ann Example").write().unwrap()).unwrap();
    k.ok("model", json!({"op": "install", "path": f, "overwrite": true}));
}
fn yes_then_no(k: &K) {
    k.ok("audio_process", json!({"op": "consent", "who": "Ann Example", "agreed": true, "when": "2026-12-01", "for": "the film", "voice": "ann.voice"}));
    k.ok("audio_process", json!({"op": "consent", "who": "Ann Example", "agreed": false, "when": "2026-12-02", "for": "the film"}));
}
fn speaks(k: &K, actor: &str) -> bool {
    k.call_as(actor, "audio_process", json!({"op": "tts", "text": "ab", "voice": "ann.voice", "at": "3"})).is_ok()
}

// ------------------------------------------------------------------ the person's word and the history
/// (aud-voice-tools, S1) The person wrote that Ann agreed, then that she did not. No move of an agent in the history brings the yes back: undo (of the person's
/// step, by the actor's name too), redo, a jump, taking back a single step; the refusal says why and names no other way. The person's own moves go.
#[test]
fn no_move_of_an_agent_in_the_history_changes_the_persons_word() {
    let k = kit();
    ann(&k);
    yes_then_no(&k);
    let here = k.at();
    let undo = k.held("agent:helper", "history", json!({"op": "undo"}));
    assert!(undo.contains("take back the record that Ann Example did not agree (2026-12-02)"), "{undo}");
    k.held("agent:helper", "history", json!({"op": "undo", "count": 2}));
    k.held("agent:helper", "history", json!({"op": "jump", "index": here - 1}));
    k.held("agent:helper", "history", json!({"op": "jump", "index": 0}));
    k.held("agent:helper", "history", json!({"op": "revert", "index": here}));
    k.held("agent:helper", "history", json!({"op": "undo", "actor": "person"}));
    // a program of the command line, and a panel that the person gave all that there is, as an agent
    k.held("cli", "history", json!({"op": "undo"}));
    k.panel("Markers", &["history"]);
    k.held("agent:panel Markers", "history", json!({"op": "jump", "index": here - 1}));
    assert!(!speaks(&k, "agent:helper") && k.last_of_ann() == Some(false));
    // what an agent does after the person's no it takes back as before; a jump of it past a step of the person that is no decision goes, noted (b-mend55)
    k.call_as("agent:helper", "marker", json!({"op": "add", "at": "1s", "name": "mine"})).unwrap();
    k.call_as("agent:helper", "history", json!({"op": "undo"})).unwrap();
    k.ok("marker", json!({"op": "add", "at": "2s", "name": "the person's"}));
    k.call_as("agent:helper", "history", json!({"op": "jump", "index": k.at() - 1})).unwrap();
    assert_eq!(k.last_of_ann(), Some(false));
    // the person goes back and forth as they like: the yes is theirs to bring back
    k.ok("history", json!({"op": "jump", "index": here - 1}));
    assert_eq!(k.last_of_ann(), Some(true));
    k.ok("history", json!({"op": "redo"}));
    assert_eq!(k.last_of_ann(), Some(false));
    // and an agent's redo of the person's undo of the no is held as well
    k.ok("history", json!({"op": "jump", "index": here}));
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(k.last_of_ann(), Some(true));
    k.held("agent:helper", "history", json!({"op": "redo"}));
}

/// (S1) Nor any other way back to an older state: a version that was saved, a snapshot, the saved file in the place of what is not saved (revert, close),
/// a difference or a merge of an older state.
#[test]
fn no_older_state_brings_back_what_the_person_took_back() {
    let k = kit();
    ann(&k);
    let f = scratch().join(format!("film-{}.pounce", std::process::id()));
    k.ok("audio_process", json!({"op": "consent", "who": "Ann Example", "agreed": true, "when": "2026-12-01", "for": "the film", "voice": "ann.voice"}));
    k.ok("snapshot", json!({"op": "add", "name": "with her yes"}));
    k.ok("project", json!({"op": "save_as", "path": f, "overwrite": true}));
    let yes = k.at();
    k.ok("audio_process", json!({"op": "consent", "who": "Ann Example", "agreed": false, "when": "2026-12-02", "for": "the film"}));
    // (a state that an agent brings back leaves the person's records as they are: b-mend61)
    k.call_as("agent:helper", "snapshot", json!({"op": "restore", "id": "with her yes"})).unwrap();
    assert!(!speaks(&k, "agent:helper") && k.last_of_ann() == Some(false));
    let older = k.ok("diff", json!({"op": "compare", "a": "now", "b": format!("step:{yes}"), "as": "json"}));
    k.held("agent:helper", "diff", json!({"op": "apply", "patch": older["patch"]}));
    // (a merge of an older state into what came after it: the older one does not come from it, and the person's word stays as it is)
    for a in [json!({"op": "merge", "base": "now", "b": format!("step:{yes}")}), json!({"op": "merge", "base": format!("step:{yes}"), "b": "step:0", "prefer": "b"})] {
        let before = k.app.project().consents.clone();
        assert!(k.call_as("agent:helper", "project", a.clone()).is_err(), "{a}");
        assert_eq!(k.app.project().consents, before, "{a}");
    }
    // what the person did not save is given up, an older version brought back or opened: the film is what it is then, and the voice does not speak in it.
    // The person's last word is kept on this Mac (b-mend61), and is in the film when it is saved
    let says = |f: &Path| pn_model::serialize::load_project(f).unwrap().consents.iter().map(|c| c.agreed).collect::<Vec<_>>();
    k.call_as("agent:helper", "project", json!({"op": "revert", "discard": true})).unwrap();
    assert!(!speaks(&k, "agent:helper") && !speaks(&k, "person"));
    k.call_as("agent:helper", "project", json!({"op": "save"})).unwrap();
    assert_eq!(says(&f), [true, false]);
    let v = k.ok("project", json!({"op": "versions"}));
    let old = v["versions"].as_array().into_iter().flatten().chain(v["own"].as_array().into_iter().flatten()).filter_map(|x| x["path"].as_str()).find(|p| says(Path::new(p)) == [true]).map(str::to_string);
    let old = old.unwrap_or_else(|| panic!("no version with the yes alone: {v}"));
    k.call_as("agent:helper", "project", json!({"op": "restore", "path": old})).unwrap();
    assert!(!speaks(&k, "agent:helper"));
    k.call_as("agent:helper", "project", json!({"op": "open", "path": old})).unwrap();
    assert!(!speaks(&k, "agent:helper"));
    k.ok("project", json!({"op": "open", "path": f}));
    assert_eq!(k.last_of_ann(), Some(false));
    // a film branched from the snapshot has the person's word as it is now
    let b = scratch().join(format!("branch-{}.pounce", std::process::id()));
    k.ok("snapshot", json!({"op": "branch", "id": "with her yes", "path": b}));
    let q = pn_model::serialize::load_project(&b).unwrap();
    assert_eq!(q.consents.iter().map(|c| c.agreed).collect::<Vec<_>>(), [true, false]);
    // the person restores what they like
    k.ok("snapshot", json!({"op": "restore", "id": "with her yes"}));
    assert_eq!(k.last_of_ann(), Some(true));
}

/// (S1) A merge does not bring back what the person took away: the film of before the person's yes, the one with it, and what is now (the yes taken back).
#[test]
fn a_merge_does_not_bring_back_what_the_person_took_away() {
    let k = kit();
    ann(&k);
    let before = k.at();
    let w = k.ok("audio_process", json!({"op": "consent", "who": "Ann Example", "agreed": true, "when": "2026-12-01", "for": "the film", "voice": "ann.voice"}));
    let yes = k.at();
    k.ok("audio_process", json!({"op": "consent_remove", "id": w["consent"]["id"]}));
    let e = k.held("agent:helper", "project", json!({"op": "merge", "base": format!("step:{before}"), "b": format!("step:{yes}")}));
    assert!(e.contains("bring back the record that Ann Example agreed"), "{e}");
    assert!(!speaks(&k, "agent:helper"));
    // the person merges what they like
    k.ok("project", json!({"op": "merge", "base": format!("step:{before}"), "b": format!("step:{yes}")}));
    assert_eq!(k.last_of_ann(), Some(true));
}

/// (S2) Of the records of a person, the one written last decides, wherever it stands in the list; one that is no person's word is no yes.
#[test]
fn the_record_written_last_decides() {
    let k = kit();
    ann(&k);
    yes_then_no(&k);
    // the list as work that came home lists it: what was written on the copy (the yes, at 100) after what was written here (the no, at 200)
    let mut p = (*k.app.project()).clone();
    (p.consents[0].written, p.consents[1].written) = (100, 200);
    p.consents.reverse();
    let yes_last_in_list = p.consents.last().unwrap().agreed;
    assert!(yes_last_in_list);
    k.app.engine.doc.reset(p.clone());
    assert!(!speaks(&k, "person"), "the yes that stands last, written before the no, counts");
    // a yes that the person did not write down is nobody's word
    p.consents.push(Consent { id: 9999, who: "Ann Example".into(), agreed: true, when: "2026-12-03".into(), purpose: "x".into(), written_by: "agent:helper".into(), written: i64::MAX / 2, ..Default::default() });
    k.app.engine.doc.reset(p);
    assert!(!speaks(&k, "person"));
}

// ------------------------------------------------------------------ names
/// (S3, 6) Names of agents are read one way: as Pounce shows them, exactly. A panel's name keeps its +, a program's has none; several names in one are
/// read back as they were; a program does not take a name that Pounce gives, and is told why.
#[test]
fn names_of_agents_and_panels_are_read_one_way() {
    use pn_commands::{activity, doors};
    // (several are a list, never one text that is taken apart: b-mend61)
    let l = ["panel Looks + Marks", "claude", "panel B"];
    assert_eq!(activity::each(&activity::join(&l)).collect::<Vec<_>>(), l);
    assert_eq!(activity::shown(&activity::join(&l)), "panel Looks + Marks + claude + panel B");
    let k = kit();
    // a + in a program's name is what Pounce says it as (a space), in a panel's it is its own
    let text = "panel Looks + Marks: read; my+tool: read; claude: read, edit";
    k.app.set_limits(text, "").unwrap();
    let l = pn_commands::scopes::Limits::parse(text, "").unwrap();
    for (client, has) in [("panel Looks + Marks", true), ("panel looks + marks", true), ("my tool", true), ("my+tool", true), ("panel Looks   Marks", false), ("Claude", true)] {
        assert_eq!(l.of(client).is_some_and(|s| s.contains(&pn_commands::scopes::Scope::Read)), has, "{client}");
    }
    for says in ["panel Markers", "Panel Markers", "  panel   Markers ", "PANEL", "panel"] {
        let n = doors::agent_name(says);
        assert!(n.starts_with("program "), "{says}: {n}");
    }
    assert_eq!(doors::agent_name("Panelist"), "Panelist");
    let s = k.call_as("agent:program panel Markers", "app_info", json!({"topic": "server"})).unwrap();
    assert_eq!(s["agent"], "program panel Markers");
    assert!(s["renamed"].as_str().is_some_and(|w| w.contains("a name that Pounce gives to panels")), "{s}");
    assert!(k.call_as("agent:claude", "app_info", json!({"topic": "server"})).unwrap().get("renamed").is_none());
}

// ------------------------------------------------------------------ graphics that travel
fn files_under(d: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() { files_under(&p, out) } else { out.push(p) }
    }
}
/// A project with a graphic of the fixture template, saved.
fn with_graphic(k: &K, name: &str) -> (PathBuf, String) {
    helper();
    let t = Path::new(ROOT).join("crates/media/tests/web/lower-third");
    let o = k.ok("title", json!({"op": "add", "template": t, "fields": {"name": "Grace Hopper"}, "at": "0s", "dur": "4s"}));
    let f = scratch().join(format!("{name}.pounce"));
    k.ok("project", json!({"op": "save_as", "path": f, "overwrite": true}));
    let key = k.app.project().active().unwrap().video.iter().flat_map(|t| t.clips.iter()).map(|c| c.generator.clone()).find(|g| g.starts_with("ograf:")).unwrap_or_default();
    assert!(key.starts_with("ograf:"), "{o}");
    (f, key)
}
/// Pixels of frame `t` (seconds) that the graphic drew: those that are not as where there is nothing (a frame after the end).
fn drawn(k: &K, t: f64) -> usize {
    let seq = k.app.project().active().unwrap().clone();
    let o = pn_render::RenderOpts { exact: true, ..pn_render::RenderOpts::new(320, 180) };
    let at = |t: f64| pn_gpu::autorelease(|| k.app.engine.render_frame_info(&seq, Time::from_secs(t), &o)).unwrap().0.px;
    let (f, none) = (at(t), at(20.0));
    f.iter().zip(&none).filter(|(a, b)| (0..4).any(|c| (a[c] - b[c]).abs() > 0.05)).count()
}
/// (title-html, S4) An archive and a package hold the template of a graphic, as the library keeps it; restored where the library has none (another person's
/// support folder, as on another Mac), the graphic draws as it drew.
#[test]
fn an_archive_and_a_package_keep_the_template_and_bring_it_back() {
    let k = kit();
    let (_, key) = with_graphic(&k, "graphic");
    let before = drawn(&k, 1.0);
    assert!(before > 500, "{before}");
    let short = key.trim_start_matches("ograf:").to_string();
    for (tool, op, path) in [("project_package", "archive", scratch().join("archived")), ("project", "archive", scratch().join("archived-plain"))] {
        k.ok(tool, json!({"op": op, "path": path}));
        let mut all = vec![];
        files_under(&path, &mut all);
        let at = |f: &str| all.iter().find(|p| p.ends_with(format!("Graphics/{short}/{f}"))).cloned();
        for f in ["graphic.mjs", ".mark"] {
            assert!(at(f).is_some(), "{tool} {op}: no {f} of the template: {all:#?}");
        }
    }
    let pkg = scratch().join("graphic.pouncepkg");
    k.ok("project_package", json!({"op": "write", "path": pkg}));
    // where the library of graphics has nothing (another support folder)
    for (from, to) in [(scratch().join("archived"), scratch().join("restored")), (pkg, scratch().join("unpacked"))] {
        let elsewhere = kit();
        helper();
        assert!(pn_media::web::installed(&key).is_err(), "the template is in the library of the other one");
        elsewhere.ok("project_package", json!({"op": "restore", "path": from, "to": to}));
        assert!(pn_media::web::installed(&key).is_ok(), "the template did not come into the library from {}", from.display());
        let now = drawn(&elsewhere, 1.0);
        assert!(now.abs_diff(before) <= before / 100, "restored from {}: {now} pixels drawn, {before} before", from.display());
    }
    // the archive of the project itself opens where it lies
    let elsewhere = kit();
    let mut all = vec![];
    files_under(&scratch().join("archived-plain"), &mut all);
    let film = all.iter().find(|f| f.extension().is_some_and(|e| e == "pounce")).expect("the film of the archive");
    elsewhere.ok("project", json!({"op": "open", "path": film}));
    assert!(pn_media::web::installed(&key).is_ok(), "the template did not come into the library from the archive");
    assert!(drawn(&elsewhere, 1.0).abs_diff(before) <= before / 100);
}

/// (title-html, S4) The guard: every file that the identity of a frame names (`pn_render::Plan::files`: what the picture is made from beside the recordings
/// of its media) is in the archive of the project, as it is.
#[test]
fn every_file_that_a_picture_names_is_in_its_archive() {
    let k = kit();
    with_graphic(&k, "guard");
    let p = k.app.project();
    let seq = p.active().unwrap().clone();
    let mut named = std::collections::BTreeSet::new();
    for t in [0.0, 1.0, 3.0] {
        named.extend(pn_render::Plan::build(&p, &seq, Time::from_secs(t), &pn_render::RenderOpts::new(320, 180)).files());
    }
    assert!(!named.is_empty(), "the frames name no file");
    let arch = scratch().join("guarded");
    k.ok("project_package", json!({"op": "archive", "path": arch}));
    let mut all = vec![];
    files_under(&arch, &mut all);
    for f in &named {
        let bytes = std::fs::read(f).unwrap_or_else(|e| panic!("{} is named and not there: {e}", f.display()));
        let name = f.file_name().unwrap();
        assert!(all.iter().any(|a| a.file_name() == Some(name) && std::fs::read(a).ok().as_ref() == Some(&bytes)), "{} is named by a picture and is not in the archive: {all:#?}", f.display());
    }
}
/// (title-html, beside S4) The identity of a frame of a graphic knows when its clip begins and ends: its actions come and go with the clip, and it is
/// drawn at the time since its clip began. A frame kept under an identity that does not know that would be shown where another picture is.
#[test]
fn a_graphic_whose_clip_begins_or_ends_elsewhere_is_another_picture() {
    let k = kit();
    with_graphic(&k, "times");
    let key = |k: &K, t: f64| {
        let p = k.app.project();
        let seq = p.active().unwrap().clone();
        pn_render::Plan::build(&p, &seq, Time::from_secs(t), &pn_render::RenderOpts::new(320, 180)).identity().unwrap().key
    };
    let pixels = |k: &K, t: f64| {
        let seq = k.app.project().active().unwrap().clone();
        let o = pn_render::RenderOpts { exact: true, ..pn_render::RenderOpts::new(320, 180) };
        pn_gpu::autorelease(|| k.app.engine.render_frame_info(&seq, Time::from_secs(t), &o)).unwrap().0.px
    };
    let edit = |k: &K, f: &dyn Fn(&mut Clip)| {
        k.app.engine.doc.edit("Edit the graphic", "", |p: &mut Project| {
            let id = p.active_sequence;
            let s = Arc::make_mut(p.sequences.get_mut(&id).unwrap());
            for t in s.video.iter_mut() {
                for c in Arc::make_mut(t).clips.iter_mut().filter(|c| c.generator.starts_with("ograf:")) {
                    f(Arc::make_mut(c))
                }
            }
            Ok(())
        })
        .unwrap()
    };
    let differ = |a: &[[f32; 4]], b: &[[f32; 4]]| a.iter().zip(b).filter(|(x, y)| (0..4).any(|c| (x[c] - y[c]).abs() > 0.05)).count();
    // a clip that ends elsewhere: the graphic goes out so that it is gone at its end
    let (k1, p1) = (key(&k, 2.9), pixels(&k, 2.9));
    edit(&k, &|c| c.dur = Time::from_secs(3.0));
    let n = differ(&p1, &pixels(&k, 2.9));
    assert!(n > 200 && key(&k, 2.9) != k1, "ends at 3 s instead of 4: {n} pixels differ, the identity {}", if key(&k, 2.9) == k1 { "does not" } else { "does" });
    // a clip that begins elsewhere
    edit(&k, &|c| c.dur = Time::from_secs(4.0));
    let (k2, p2) = (key(&k, 1.25), pixels(&k, 1.25));
    let later = |life: f64| {
        edit(&k, &|c| {
            (c.start, c.dur) = (Time::from_secs(1.0), Time::from_secs(3.0));
            c.key_origin = Time::from_secs(1.0);
            c.life.before = Time::from_secs(life)
        })
    };
    later(0.0);
    let n = differ(&p2, &pixels(&k, 1.25));
    assert!(n > 200 && key(&k, 1.25) != k2, "begins at 1 s instead of 0: {n} pixels differ, the identity {}", if key(&k, 1.25) == k2 { "does not" } else { "does" });
    // what a cut leaves of it (the span of its life stays) shows what the whole showed there, as titles do: a cut changes no picture
    later(1.0);
    let n = differ(&p2, &pixels(&k, 1.25));
    assert!(n == 0, "cut at 1 s: {n} pixels differ")
}
