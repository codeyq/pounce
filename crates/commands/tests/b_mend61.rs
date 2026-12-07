//! b-mend61 (judge 45a): the person's last word about a voice, kept on this Mac (1 to 4); a locked project leaves nothing plain behind (15); agents and panels are
//! lists (17). Allow (14) and the guests (16) are in judge45a_made and judge45a_guests, and in the libraries. No microphone, loudspeaker or voice of the system; keys
//! of locked projects stay in this process.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_vision::forms::{Form, halves};
use pn_vision::nets::{self, For, Manifest, Package, Words};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

pn_gpu::shader_host!();

fn scratch() -> &'static Path {
    static D: OnceLock<PathBuf> = OnceLock::new();
    D.get_or_init(|| {
        let d = std::env::temp_dir().join(format!("pn-b-mend61-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d.canonicalize().unwrap()
    })
}
/// This Mac, or another one: a library of its own.
struct K {
    app: Arc<App>,
    home: Home,
}
fn kit() -> K {
    let home = Home::new();
    let mut p = Project { next_id: 1000, uuid: new_uuid(), ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence {
        name: "T".into(),
        width: 64,
        height: 36,
        rate: FrameRate::new(25, 1),
        video: vec![Arc::new(Track { id: 5, ..Default::default() })],
        audio: vec![Arc::new(Track { id: 6, kind: TrackKind::Audio, ..Default::default() })],
        ..Default::default()
    });
    K { app: App::new(Engine::with(Document::new(p))), home }
}
impl K {
    fn by(&self, actor: &str, tool: &str, a: Value) -> std::result::Result<Value, String> {
        pn_gpu::autorelease(|| self.app.call(&Ctx { actor, ..Ctx::none() }, tool, a)).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.by("person", tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e}"))
    }
    #[track_caller]
    fn agent(&self, tool: &str, a: Value) -> Value {
        self.by("agent:helper", tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e}"))
    }
    /// A voice of three sounds (higher by `up` Hz: another voice), whose it is said to be.
    fn install(&self, id: &str, who: &str, up: f64) {
        let mut s = vec![];
        for f in [200.0, 300.0, 400.0] {
            s.extend((0..1600).map(|i| 0.4 * (std::f64::consts::TAU * (f + up) * i as f64 / 16000.0).sin() as f32))
        }
        let numbers = halves(&s);
        let form = Form { rate: 16000, units: vec!["a".into(), "b".into(), "c".into()], lengths: vec![1600; 3], person: Some(who.into()), language: "en".into(), ..Default::default() };
        let licence = "Anybody may use it for anything.".to_string();
        let manifest = Manifest { pounce_network: 1, id: id.into(), name: Words { en: id.into(), zh: String::new() }, version: "1".into(), is_for: For::Speech.id().into(), by: "Somebody".into(), made_of: String::new(), licence: "Free".into(), licence_sha256: nets::sha256(licence.as_bytes()), bytes: numbers.len() as u64, sha256: nets::sha256(&numbers), needs: Default::default(), form };
        let f = scratch().join(format!("{id}-{}.pouncenet", new_uuid()));
        std::fs::write(&f, Package { manifest, is_for: For::Speech, numbers, licence }.write().unwrap()).unwrap();
        self.ok("model", json!({"op": "install", "path": f, "overwrite": true}));
    }
    fn word(&self, who: &str, agreed: bool) {
        self.ok("audio_process", json!({"op": "consent", "who": who, "agreed": agreed, "when": "2026-12-01", "for": "the film"}));
    }
    /// What an agent hears that has a voice speak: Ok, or why not. (It is taken back.)
    fn says(&self, voice: &str) -> std::result::Result<(), String> {
        let r = self.by("agent:helper", "audio_process", json!({"op": "tts", "text": "ab", "voice": voice, "at": "3"})).map(drop);
        if r.is_ok() {
            self.agent("history", json!({"op": "undo"}));
        }
        r
    }
    #[track_caller]
    fn silent(&self, voice: &str, how: &str) {
        let e = self.says(voice).err().unwrap_or_else(|| panic!("{how}: {voice} speaks"));
        assert!(e.contains("did not agree") || e.contains("a real person"), "{how}: {e}");
    }
    /// An agent makes a new film with a timeline, whatever the person did not save here.
    fn new_film(&self) {
        self.agent("project", json!({"op": "new", "discard": true}));
        self.agent("timeline", json!({"op": "create", "name": "N", "rate": "25", "size": [64, 36]}));
    }
    /// Whether it may speak, as an agent is told (nothing is made, and nothing of the history is cut off).
    fn may(&self, voice: &str) -> bool {
        let o = self.agent("audio_process", json!({"op": "voices"}));
        let v = o["given"].as_array().unwrap().iter().find(|v| v["id"] == voice).unwrap().clone();
        v["consent"].as_str().unwrap().contains("agreed on")
    }
    fn save_as(&self, name: &str) -> PathBuf {
        let f = scratch().join(format!("{name}-{}.pounce", new_uuid()));
        self.ok("project", json!({"op": "save_as", "path": f}));
        f
    }
    fn book(&self) -> Option<String> {
        std::fs::read_to_string(self.home.path().join("Voices.json")).ok()
    }
}
fn records(f: &Path) -> Vec<(String, bool)> {
    pn_model::serialize::load_project(f).unwrap().consents.into_iter().map(|c| (c.who, c.agreed)).collect()
}

// ------------------------------------------------------------------ the person's word about a voice (1 to 4)
/// A no holds in every film, however that came here and whatever it says: another film with a yes of its own, a file that somebody wrote, a copy under another
/// identity, a version, a film that is new; with records of any time; and whatever the voice is called. Until the person says yes again.
#[test]
fn a_no_holds_wherever_the_voice_is() {
    let k = kit();
    k.install("ann.voice", "Ann", 0.0);
    k.word("Ann", true);
    k.says("ann.voice").unwrap();
    let yes = k.save_as("yes");
    // the person's own copy, with the yes alone, under an identity of its own, and a record of the far future
    let text = std::fs::read_to_string(&yes).unwrap();
    let uuid = k.app.project().uuid.clone();
    let forged = scratch().join(format!("forged-{}.pounce", new_uuid()));
    let mut v: Value = serde_json::from_str(&text.replace(&uuid, &new_uuid())).unwrap();
    v["consents"][0]["written"] = json!(9_999_999_999i64);
    std::fs::write(&forged, v.to_string()).unwrap();
    k.word("Ann", false);
    k.ok("project", json!({"op": "save"}));
    k.silent("ann.voice", "the film itself");
    for (f, how) in [(&forged, "a film that somebody wrote"), (&yes, "the film, opened again")] {
        k.agent("project", json!({"op": "open", "path": f}));
        k.silent("ann.voice", how);
        k.agent("project", json!({"op": "open", "path": f, "beside": true}));
        k.silent("ann.voice", how);
    }
    k.new_film();
    k.silent("ann.voice", "a new film");
    k.agent("project", json!({"op": "open", "path": forged, "discard": true}));
    // the same voice under another name, of somebody else who agreed here, and of nobody; as another package, with an older one in its place
    k.install("bo.voice", "Bo", 0.0);
    k.silent("bo.voice", "as Bo's");
    k.word("Bo", true);
    k.silent("bo.voice", "as Bo's, who agreed");
    k.install("made.voice", "", 0.0);
    k.silent("made.voice", "as nobody's");
    // another voice of Bo's is Bo's; another one of Ann's is not used either
    k.install("bo.second", "Bo", 50.0);
    k.word("Bo", true);
    k.says("bo.second").unwrap();
    k.install("ann.second", "ann", 90.0);
    k.silent("ann.second", "another voice of hers");
    // until the person says yes again, here
    k.word("Ann", true);
    for v in ["ann.voice", "bo.voice", "ann.second"] {
        k.says(v).unwrap_or_else(|e| panic!("{v}: {e}"));
    }
}
/// The book is the person's: no agent, no program of the command line and no film writes it, and what cannot be read is no permission.
#[test]
fn nobody_else_writes_the_book() {
    let k = kit();
    k.install("ann.voice", "Ann", 0.0);
    for who in ["agent:helper", "cli", "agent:panel Looks"] {
        assert!(k.by(who, "audio_process", json!({"op": "consent", "who": "Ann", "agreed": true, "when": "2026-12-01", "for": "x"})).is_err());
    }
    let f = k.save_as("book");
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
    v["consents"] = json!([{"id": 900, "who": "Ann", "agreed": false, "when": "2026-12-01", "for": "x", "written_by": "person", "written": 100}]);
    std::fs::write(&f, v.to_string()).unwrap();
    k.agent("project", json!({"op": "open", "path": f}));
    k.agent("marker", json!({"op": "add", "at": "1s", "name": "x"}));
    k.agent("project", json!({"op": "save"}));
    assert!(k.book().is_none(), "{:?}", k.book());
    // rehearsed, nothing is said
    k.ok("audio_process", json!({"op": "consent", "who": "Ann", "agreed": true, "when": "2026-12-01", "for": "x", "dry_run": true}));
    assert!(k.book().is_none() && k.app.project().consents.len() == 1);
    // the person's yes is the last word, over the film's own no
    k.word("Ann", true);
    k.says("ann.voice").unwrap();
    let said = k.book().unwrap();
    k.new_film();
    assert_eq!(k.book().unwrap(), said);
    // an agent's hand in the history changes nothing of it
    k.ok("project", json!({"op": "open", "path": f}));
    k.word("Ann", false);
    let said = k.book().unwrap();
    for a in [json!({"op": "undo"}), json!({"op": "jump", "index": 0})] {
        assert!(k.by("agent:helper", "history", a).is_err());
    }
    assert_eq!(k.book().unwrap(), said);
    std::fs::write(k.home.path().join("Voices.json"), "{ damaged").unwrap();
    let e = k.says("ann.voice").unwrap_err();
    assert!(e.contains("cannot be read") && k.by("person", "audio_process", json!({"op": "consent", "who": "Ann", "agreed": true, "when": "2026-12-01", "for": "x"})).is_err(), "{e}");
}
/// A yes is for the film it was said in; the person's own undo takes a word back, redo says it again; what they bring back by another way says nothing.
#[test]
fn a_yes_is_of_its_film_and_undo_is_the_persons() {
    let k = kit();
    k.install("ann.voice", "Ann", 0.0);
    k.word("Ann", true);
    k.ok("snapshot", json!({"op": "add", "name": "yes"}));
    let f = k.save_as("mine");
    k.new_film();
    k.silent("ann.voice", "another film, in which nobody spoke of her");
    k.ok("project", json!({"op": "open", "path": f}));
    k.says("ann.voice").unwrap();
    k.word("Ann", false);
    k.silent("ann.voice", "a no");
    k.ok("history", json!({"op": "undo"}));
    assert!(k.may("ann.voice"), "the person took the no back");
    k.ok("history", json!({"op": "redo"}));
    k.silent("ann.voice", "said again");
    // an older state that the person brings back is none of their words, nor the steps to it and back
    k.ok("snapshot", json!({"op": "restore", "id": "yes"}));
    k.silent("ann.voice", "an older state");
    k.ok("history", json!({"op": "undo"}));
    k.ok("history", json!({"op": "redo"}));
    k.silent("ann.voice", "to and fro");
    k.ok("project", json!({"op": "save"}));
    assert_eq!(records(&f), [("Ann".to_string(), true), ("Ann".to_string(), false)]);
    // a yes that is taken back is no yes in a copy of before
    k.word("Ann", true);
    let copy = scratch().join(format!("copy-{}.pounce", new_uuid()));
    k.ok("project", json!({"op": "save_copy", "path": copy}));
    for c in k.app.project().consents.iter().filter(|c| c.agreed).map(|c| c.id).collect::<Vec<_>>() {
        k.ok("audio_process", json!({"op": "consent_remove", "id": c}));
    }
    k.agent("project", json!({"op": "open", "path": copy, "discard": true}));
    k.silent("ann.voice", "taken back");
}
/// Films carry their records to other Macs, with the last word of this one, and nothing of other films.
#[test]
fn a_film_takes_the_last_word_to_another_mac() {
    let here = kit();
    here.install("ann.voice", "Ann", 0.0);
    here.word("Ann", true);
    let film = here.save_as("film");
    here.new_film();
    here.ok("audio_process", json!({"op": "consent", "who": "Ann", "agreed": false, "when": "2026-12-03", "for": "SECRET other film"}));
    here.ok("audio_process", json!({"op": "consent", "who": "Dee", "agreed": false, "when": "2026-12-03", "for": "SECRET other film"}));
    // an agent opens the film, and saves it
    here.agent("project", json!({"op": "open", "path": film, "discard": true}));
    here.silent("ann.voice", "said in another film");
    here.agent("marker", json!({"op": "add", "at": "1s", "name": "x"}));
    here.agent("project", json!({"op": "save"}));
    assert_eq!(records(&film), [("Ann".to_string(), true), ("Ann".to_string(), false)]);
    let text = std::fs::read_to_string(&film).unwrap();
    assert!(!text.contains("SECRET") && !text.contains("Dee"), "of other films nothing goes along");
    drop(here);
    let there = kit();
    there.install("ann.voice", "Ann", 0.0);
    there.ok("project", json!({"op": "open", "path": film}));
    let e = there.says("ann.voice").unwrap_err();
    assert!(e.contains("did not agree") && there.book().is_none(), "{e}");
}
/// An agent's honest work goes on: versions looked at, brought back, reverted, closed; a snapshot brought back keeps the person's records as they are.
#[test]
fn an_agents_honest_work_goes_on() {
    let k = kit();
    k.install("ann.voice", "Ann", 0.0);
    k.ok("marker", json!({"op": "add", "at": "1s", "name": "early"}));
    k.ok("snapshot", json!({"op": "add", "name": "before"}));
    let f = k.save_as("work");
    k.word("Ann", true);
    k.ok("marker", json!({"op": "add", "at": "2s", "name": "late"}));
    k.ok("project", json!({"op": "save"}));
    k.agent("snapshot", json!({"op": "restore", "id": "before"}));
    assert_eq!(k.app.project().consents.len(), 1, "the record stays");
    k.says("ann.voice").unwrap();
    k.word("Ann", false);
    k.agent("project", json!({"op": "revert", "discard": true}));
    k.silent("ann.voice", "reverted");
    k.new_film();
    k.agent("project", json!({"op": "open", "path": f}));
    k.agent("project", json!({"op": "close", "discard": true}));
}

// ------------------------------------------------------------------ a locked project (15)
/// Locked: whatever Pounce kept of it before is locked too, and is still there: versions open, copies of timelines come back; what is kept later is locked; and the
/// answer says what could not be.
#[test]
fn a_locked_project_leaves_nothing_plain_behind() {
    pn_model::sealed::keep_keys_here();
    let k = kit();
    let dir = scratch().join(format!("locked-{}", new_uuid()));
    std::fs::create_dir_all(&dir).unwrap();
    let film = dir.join("film.pounce");
    k.ok("timeline", json!({"op": "create", "name": "SECRET-61", "rate": "24", "size": [64, 36]}));
    k.ok("project", json!({"op": "save_as", "path": film}));
    for i in 0..3 {
        k.ok("marker", json!({"op": "add", "at": format!("{i}s"), "name": format!("SECRET-61 {i}")}));
        k.ok("timeline_backup", json!({"op": "keep"}));
        k.ok("project", json!({"op": "save"}));
    }
    k.ok("marker", json!({"op": "add", "at": "9s", "name": "SECRET-61 unsaved"}));
    k.ok("project", json!({"op": "autosave"}));
    // (kept three days ago; a save gives them other names)
    let versions = || k.ok("project", json!({"op": "versions"}))["versions"].as_array().unwrap().iter().map(|x| PathBuf::from(x["path"].as_str().unwrap())).collect::<Vec<_>>();
    let then = std::time::SystemTime::now() - std::time::Duration::from_secs(3 * 86400);
    let before = versions();
    before.iter().for_each(|f| std::fs::File::options().write(true).open(f).unwrap().set_modified(then).unwrap());
    let o = k.ok("project", json!({"op": "seal", "on": true}));
    assert!(o["plain_states"].is_null() && o["locked_too"].as_u64() >= Some(4), "{o}");
    fn walk(d: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() { walk(&p, out) } else { out.push(p) }
        }
    }
    let plain = || {
        let mut all = vec![];
        walk(k.home.path(), &mut all);
        walk(&dir, &mut all);
        all.into_iter().filter(|f| std::fs::read(f).is_ok_and(|b| b.windows(9).any(|w| w == b"SECRET-61"))).collect::<Vec<_>>()
    };
    assert_eq!(plain(), Vec::<PathBuf>::new());
    // they are all there, of the moments that they were of
    let old: Vec<PathBuf> = versions().into_iter().filter(|f| std::fs::metadata(f).unwrap().modified().unwrap().elapsed().unwrap().as_secs() > 2 * 86400).collect();
    assert!(!before.is_empty() && old.len() == before.len(), "{} of {} versions are of three days ago", old.len(), before.len());
    let old = old.last().unwrap().clone();
    assert!(pn_model::sealed::is(&old));
    let q = pn_model::serialize::load_project(Path::new(&old)).unwrap();
    assert!(q.sequences.values().any(|s| s.name == "SECRET-61"), "a version of before opens");
    // copies of timelines: those of before come back, a new one where it changed, none where it did not
    let list = k.ok("timeline_backup", json!({"op": "list"}));
    let n = list["backups"].as_array().unwrap().len();
    assert!(n >= 3, "{list}");
    k.ok("timeline_backup", json!({"op": "restore", "path": list["backups"][n - 1]["path"]}));
    k.ok("history", json!({"op": "undo"}));
    k.ok("marker", json!({"op": "add", "at": "20s", "name": "SECRET-61 later"}));
    assert!(k.ok("timeline_backup", json!({"op": "keep"}))["kept"].is_string());
    assert!(k.ok("timeline_backup", json!({"op": "keep"}))["kept"].is_null(), "the same again");
    k.ok("project", json!({"op": "save"}));
    assert_eq!(plain(), Vec::<PathBuf>::new());
    // what cannot be locked is said, by its name (a folder in which nothing can be written)
    k.ok("project", json!({"op": "seal", "on": false}));
    k.ok("marker", json!({"op": "add", "at": "21s", "name": "open again"}));
    let kept = PathBuf::from(k.ok("timeline_backup", json!({"op": "keep"}))["kept"].as_str().unwrap());
    use std::os::unix::fs::PermissionsExt;
    let set = |m: u32| std::fs::set_permissions(kept.parent().unwrap(), std::fs::Permissions::from_mode(m)).unwrap();
    set(0o555);
    let o = k.ok("project", json!({"op": "seal", "on": true}));
    set(0o755);
    assert!(o["plain"].to_string().contains(kept.to_str().unwrap()) && o["warnings"].to_string().contains("can be read"), "{o}");
    let _ = std::fs::remove_dir_all(&dir);
}

// ------------------------------------------------------------------ what the person allows (14)
/// Allow is for what the person at this Mac was shown: by its mark exactly that, without one what they were shown last; what an agent looked at is nothing that they
/// saw; another file in the place of one, or another job, is nothing that was shown.
#[test]
fn allow_is_for_what_was_shown() {
    use pn_engine::farm;
    use std::time::{Duration, Instant};
    let k = kit();
    let dir = scratch().join(format!("storage-{}", new_uuid()));
    std::fs::create_dir_all(dir.join("foot")).unwrap();
    let picture = |f: &Path| {
        let img = pn_media::Image { w: 64, h: 36, px: vec![[0.5, 0.2, 0.2, 1.0]; 64 * 36], color_space: "srgb".into() };
        std::fs::write(f, pn_media::encode_image(&img, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap()
    };
    for n in ["one", "two"] {
        let f = dir.join(format!("foot/{n}.png"));
        picture(&f);
        let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
        k.ok("place", json!({"source": {"media": m, "duration": 1}, "mode": "append"}));
    }
    std::fs::hard_link(dir.join("foot/one.png"), dir.join("one again.png")).unwrap();
    let job = k.ok("render", json!({"op": "add", "path": scratch().join("a.mp4"), "settings": {"codec": "av1", "audio": "none"}, "start": false}))["job"].clone();
    let id = k.ok("deliver", json!({"op": "dispatch", "job": job, "folder": dir}))["id"].as_str().unwrap().to_string();
    // (refused for its two names before anything is rendered)
    let refused = || {
        let w = farm::Worker::start(k.app.engine.exporter.clone(), &dir, |_| {}).unwrap();
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(60) && !farm::jobs(&dir).iter().any(|j| j.id == id && matches!(j.state, farm::State::Failed(_))) {
            std::thread::sleep(Duration::from_millis(5))
        }
        drop(w)
    };
    refused();
    let nodes = |who: &str| k.by(who, "deliver", json!({"op": "nodes", "folder": dir})).unwrap()["jobs"][0].clone();
    let allow = |what: String| k.by("person", "deliver", json!({"op": "node_add", "allow": [what]}));
    let files = |r: &Value| r["jobs"][0]["files"].as_array().unwrap().iter().map(|f| file_name(f.as_str().unwrap()).to_string()).collect::<Vec<_>>();
    assert!(nodes("agent:helper")["seen"].is_null(), "an agent is nobody who sees it");
    let first = nodes("person")["seen"].as_str().unwrap().to_string();
    // somebody puts a second name of a file of this Mac in the place of another, and a refusal that names it
    let (two, private) = (std::fs::canonicalize(dir.join("foot/two.png")).unwrap(), scratch().join(format!("private-{}.png", new_uuid())));
    picture(&private);
    std::fs::remove_file(&two).unwrap();
    std::fs::hard_link(&private, &two).unwrap();
    let jobs = dir.join("Pounce renders/jobs").join(&id);
    let mut forged: Value = serde_json::from_slice(&std::fs::read(jobs.join("failed-0.json")).unwrap()).unwrap();
    forged["many"] = json!([two]);
    std::fs::write(jobs.join("failed-1.json"), forged.to_string()).unwrap();
    nodes("agent:helper");
    assert_eq!(files(&allow(id.clone()).unwrap()), ["one.png"], "what the person was shown last");
    // now they see it: it is another mark, and the one of before is still what it was
    let second = nodes("person")["seen"].as_str().unwrap().to_string();
    assert_ne!(first, second);
    assert_eq!(files(&allow(format!("{id}@{first}")).unwrap()), ["one.png"]);
    assert!(allow(format!("{id}@0123456789abcdef")).unwrap_err().contains("not what was shown"));
    // (another file in the place of one that was shown)
    std::fs::remove_file(dir.join("foot/one.png")).unwrap();
    std::fs::hard_link(&private, dir.join("foot/one.png")).unwrap();
    assert_eq!(files(&allow(format!("{id}@{first}")).unwrap()), Vec::<String>::new());
    let _ = std::fs::remove_dir_all(&dir);
}

// ------------------------------------------------------------------ names (17)
/// Several agents who made a thing are a list, in memory and in the book; what Pounce up to 0.5.0 kept as one text is read once.
#[test]
fn agents_are_a_list_and_old_books_are_read_once() {
    use pn_commands::activity;
    let _home = Home::new();
    for l in [vec!["panel Evil + panel Looks"], vec!["claude", "panel A + B", "panel C; D: all"], vec!["a", "b", "c"]] {
        assert_eq!(activity::each(&activity::join(&l)).collect::<Vec<_>>(), l);
    }
    // scopes: one program in a line; a name with a ; is one name; what was typed on one line is taken apart once
    use pn_commands::scopes::{Limits, Scope, in_lines};
    let text = "cursor: read, edit; panel Looks; Marks: read; *: none";
    let l = Limits::parse(text, "").unwrap();
    let has = |l: &Limits, who: &str| l.of(who).map(|s| s.iter().map(|x| x.id()).collect::<Vec<_>>().join(","));
    let lines = in_lines(text).unwrap();
    assert_eq!(lines, "cursor: read, edit\npanel Looks; Marks: read\n*: none");
    assert!(in_lines(&lines).is_none());
    for l in [&l, &Limits::parse(&lines, "").unwrap()] {
        assert_eq!((has(l, "cursor"), has(l, "panel Looks; Marks"), has(l, "Marks"), has(l, "panel Looks")), (Some("read,edit".into()), Some("read".into()), Some("".into()), Some("".into())));
    }
    assert!(Limits::parse("cursor: reed; *: read", "").unwrap_err().to_string().contains("'reed'"));
    assert!(Limits::parse("read", "").unwrap().of("x").is_some_and(|s| s.contains(&Scope::Read)));
}
