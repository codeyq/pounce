//! The microphone: an agent records, or has macOS asked for it, only after the person said that it may, whatever its call is wrapped in. (Without a window;
//! with one: pn-views tests/b_listen.rs.) The input is a stand-in: no test opens a device.
use pn_base::*;
use pn_commands::{App, Ctx, rights};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;

const WHO: &str = "agent:x";
struct T {
    app: Arc<App>,
    mic: Arc<pn_audio::record::Fake>,
    _home: Home,
}
/// The settings of this Mac: (agent_rights, agent_record).
struct Settings(&'static str, &'static str);
impl pn_commands::tools::prefs::PrefsHost for Settings {
    fn list(&self) -> Result<Vec<Value>> {
        Ok(vec![json!({"id": "agent_rights", "value": self.0}), json!({"id": "agent_record", "value": self.1})])
    }
    fn set(&self, _: &serde_json::Map<String, Value>) -> Result<()> {
        bail!("not in this test")
    }
    fn needs_consent(&self, _: &str) -> bool {
        true
    }
}
fn start() -> Value {
    json!({"op": "start", "track": "A1", "at": "1s", "preroll": 0, "count": 0})
}
impl T {
    fn new() -> T {
        let home = Home::new();
        let app = App::new(Engine::new());
        app.engine.sound.set_silent();
        let mic = pn_audio::record::Fake::new(1, 48000.0);
        app.engine.voice.set_fake(Some(mic.clone()));
        let t = T { app, mic, _home: home };
        t.by("cli", "timeline", json!({"op": "create", "name": "start", "rate": "25", "size": [64, 36]})).unwrap();
        t.by("cli", "track", json!({"op": "add", "kind": "audio"})).unwrap();
        // a recording; one whose operation is a value; one whose operation is only known when it runs (the name of the timeline)
        let with = |op: &str| { let mut a = start(); a["op"] = json!(op); json!({"tool": "audio_record", "args": a}) };
        let found = json!([{"tool": "timeline_get", "args": {}}, {"tool": "audio_record", "args": {"op": "cancel"}}, with("$0.name")]);
        for (name, steps, params) in [("voice", json!([with("start")]), json!([])), ("what", json!([with("{op}")]), json!([{"name": "op", "default": "state"}])), ("found", found, json!([]))] {
            t.by("cli", "macro", json!({"op": "set", "name": name, "steps": steps, "params": params})).unwrap();
        }
        t
    }
    fn by(&self, who: &str, tool: &str, a: Value) -> Result<Value> {
        self.app.call(&Ctx { actor: who, ..Ctx::none() }, tool, a).map(|o| o.json)
    }
    /// The input is open; it is closed again.
    fn hears(&self) -> bool {
        let on = self.mic.open();
        assert_eq!(on, self.app.engine.voice.busy());
        self.app.engine.voice.cancel().unwrap();
        assert!(!self.mic.open() && !self.app.engine.voice.busy());
        on
    }
    fn refused(&self, tool: &str, a: &Value, why: &str) {
        match self.by(WHO, tool, a.clone()) {
            Ok(o) => panic!("{tool} {a} was done unasked: {o}"),
            Err(e) => assert!(format!("{e:#}").contains(why), "{tool} {a}: {e:#}"),
        }
        assert!(!self.hears(), "{tool} {a} opened the input");
    }
}
/// Every way to the input that there is.
fn ways() -> Vec<(&'static str, Value)> {
    vec![
        ("audio_record", start()),
        ("audio_record", json!({"op": "Start", "track": "A1", "at": "1s", "preroll": 0, "count": 0})),
        ("audio_record", json!({"op": "start", "track": "A1", "at": "1s", "preroll": 0, "count": 0, "monitor": true})),
        ("command_run", json!({"id": "audio_record", "args": start()})),
        ("macro", json!({"op": "run", "name": "voice"})),
        ("macro", json!({"op": "run", "name": "what", "values": {"op": "start"}})),
        ("macro", json!({"op": "run", "name": "found"})),
        ("command_run", json!({"id": "macro", "args": {"op": "run", "name": "voice"}})),
    ]
}
#[test]
fn an_agent_records_only_with_the_right() {
    let t = T::new();
    for (tool, a) in ways() {
        t.refused(tool, &a, "--allow record");
    }
    // macOS is not asked either
    t.refused("audio_record", &json!({"op": "allow"}), "--allow record");
    t.refused("command_run", &json!({"id": "audio_record", "args": {"op": "allow"}}), "--allow record");
    // the rights that were there before this one do not hold for it
    t.app.allow("all").unwrap();
    *t.app.prefs.write() = Some(Arc::new(Settings("allow", "ask")));
    for (tool, a) in ways() {
        t.refused(tool, &a, "--allow record");
    }
    let may = |k: &str| t.by(WHO, "app_info", json!({"topic": "server"})).unwrap()["rights"][k].to_string();
    assert!(may("refused").contains("record") && !may("allowed").contains("record"));
    // started with it: each way is open, it is said, and who records is known
    t.app.allow("record").unwrap();
    assert!(may("allowed").contains("record"));
    for (tool, a) in ways() {
        let o = t.by(WHO, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"));
        assert!(o["allowed"].to_string().contains("the microphone is recorded: "), "{tool} {a}: {o}");
        assert_eq!(t.app.engine.voice.agent(), "x");
        assert!(t.hears(), "{tool} {a}");
        assert_eq!(t.app.engine.voice.agent(), "");
    }
    // the setting of the Mac is stronger, and so is that of all rights
    for s in [Settings("allow", "refuse"), Settings("refuse", "ask")] {
        *t.app.prefs.write() = Some(Arc::new(s));
        for (tool, a) in ways() {
            t.refused(tool, &a, "does not allow agents");
        }
        assert!(may("refused").contains("record"));
    }
}
/// What cannot be taken back is in no batch and in no recipe: nobody records that way, with the right or without.
#[test]
fn a_batch_and_a_recipe_record_nothing() {
    let t = T::new();
    let batch = json!({"ops": [{"tool": "audio_record", "args": start()}]});
    let recipe = json!({"recipe": 1, "id": "ear", "version": "1", "name": {"en": "Ear", "zh": ""}, "about": {"en": "", "zh": ""}, "params": [], "steps": [{"id": "r", "about": "", "tool": "audio_record", "args": start()}]});
    for right in [false, true] {
        if right {
            t.app.allow("record").unwrap();
        }
        t.refused("batch", &batch, if right { "cannot run inside a batch" } else { "--allow record" });
        for (id, a) in [("batch", &batch), ("command_run", &json!({"id": "audio_record", "args": start()}))] {
            t.refused("command_run", &json!({"id": id, "args": a}), if right { "cannot nest" } else { "--allow record" });
        }
        t.refused("recipe", &json!({"op": "save", "recipe": recipe}), "works outside of the project's history");
        // (one that came with a project)
        t.app.engine.doc.edit("from elsewhere", "", |p| { Arc::make_mut(&mut p.story).recipes.insert("ear".into(), recipe.clone()); Ok(()) }).unwrap();
        t.refused("recipe", &json!({"op": "run", "id": "ear"}), "");
    }
}
/// The person, and the command line of the person, are asked nothing; what opens no input needs nobody's word.
#[test]
fn a_person_records_as_before() {
    let t = T::new();
    *t.app.prefs.write() = Some(Arc::new(Settings("refuse", "refuse")));
    for who in ["person", "cli"] {
        for (tool, a) in ways() {
            t.by(who, tool, a.clone()).unwrap_or_else(|e| panic!("{who} {tool} {a}: {e:#}"));
            assert_eq!(t.app.engine.voice.agent(), "", "{who}");
            assert!(t.hears(), "{who} {tool} {a}");
        }
    }
    for a in [json!({"op": "state"}), json!({"op": "devices"}), json!({"op": "arm", "track": "A1"}), json!({"op": "takes", "track": "A1"}), json!({"op": "stop"}), json!({"op": "cancel"})] {
        t.by(WHO, "audio_record", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}"));
        assert!(!t.hears(), "{a}");
    }
    let mut dry = start();
    dry["dry_run"] = json!(true);
    let o = t.by(WHO, "audio_record", dry).unwrap();
    assert!(o["needs"] == json!(["record"]) && !t.hears(), "a rehearsal says what it needs: {o}");
}
/// Asked through the program that calls (`--allow ask`): for this once.
#[test]
fn a_program_that_asks_gets_one_recording() {
    let t = T::new();
    t.app.allow("ask").unwrap();
    let (needs, q) = rights::question(&t.app, WHO, "audio_record", &start()).unwrap();
    assert_eq!(q, "x asks Pounce to record the microphone. Allow it this once?");
    rights::agreed(needs, || t.by(WHO, "audio_record", start())).unwrap();
    assert!(t.hears());
    t.refused("audio_record", &start(), "--allow record");
    *t.app.prefs.write() = Some(Arc::new(Settings("ask", "refuse")));
    assert!(rights::question(&t.app, WHO, "audio_record", &start()).is_none(), "a Mac that refuses is not asked");
}
/// Where the program opens an input, or asks macOS for one. A place that is not here was not asked about: what reaches it needs the right to record
/// (`rights::listens`), or is the person's alone (`capture`: `doors::person`).
#[test]
fn every_place_that_opens_an_input_is_known() {
    const PLACES: &[(&str, &str, usize)] = &[
        ("audio/src/record.rs", "Input::open(", 1),
        // after the person's own press on Allow (views::permit), and nowhere else
        ("commands/src/permit.rs", "request_permission(", 1),
        ("commands/src/tools/record.rs", "v.start(plan)", 1),
        // capture op=record
        ("engine/src/capture.rs", "Recorder::open(", 2),
        // device op=timecode mode=chase source=ltc
        ("engine/src/chase.rs", "Input::open(", 1),
        // capture op=live_grade action=hear: the input that the person named, by the person alone (doors::person)
        ("engine/src/live_in.rs", "Recorder::open(", 1),
        ("engine/src/takes.rs", "Recorder::open(", 1),
        ("media/src/imp/eye.rs", "AVCaptureDeviceInput", 1),
        ("media/src/imp/eye.rs", "AVCaptureSession", 1),
        ("media/src/imp/eye.rs", "SCStream", 3),
    ];
    const CALLS: &[&str] = &["Input::open(", "Recorder::open(", "v.start(plan)", "voice.start(", "request_permission(", "requestAccessForMediaType(", "AVCaptureSession", "AVCaptureDeviceInput", "AVAudioRecorder", "AudioQueueNewInput", "SCStream", "AVAudioEngine"];
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").canonicalize().unwrap();
    let mut dirs: Vec<_> = std::fs::read_dir(&root).unwrap().flatten().map(|e| e.path().join("src")).filter(|p| p.is_dir()).collect();
    let mut seen = vec![];
    while let Some(d) = dirs.pop() {
        for p in std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()) {
            let name = p.strip_prefix(&root).unwrap().to_string_lossy().into_owned();
            if p.is_dir() {
                dirs.push(p);
            } else if name.ends_with(".rs") && !name.starts_with("e2e/") {
                let s = std::fs::read_to_string(&p).unwrap();
                let s = &s[..s.find("\n#[cfg(test)]\nmod tests").unwrap_or(s.len())];
                let code = s.lines().filter(|l| !l.trim_start().starts_with("//"));
                let code: Vec<&str> = code.collect();
                for c in CALLS {
                    let n: usize = code.iter().filter(|l| !l.contains(&format!("fn {c}"))).map(|l| l.matches(c).count()).sum();
                    if n > 0 {
                        seen.push((name.clone(), *c, n))
                    }
                }
            }
        }
    }
    seen.sort();
    let want: Vec<_> = PLACES.iter().map(|p| (p.0.to_string(), p.1, p.2)).collect();
    assert_eq!(seen, want);
}
