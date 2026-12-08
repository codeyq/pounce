//! What connected programs may do at all (mcp-permissions): scopes of each client, the folders their calls may name. Denied is denied whatever it is
//! wrapped in, says which scope is missing, and leaves everything as it was; a person is not limited.
use pn_base::*;
use pn_commands::scopes::{ALL, Limits, Scope, needed};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn run(app: &App, actor: &str, tool: &str, a: Value) -> Result<Value> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor, ..Ctx::none() }, tool, a)).map(|o| o.json)
}
fn ok(app: &App, tool: &str, a: Value) -> Value {
    run(app, "person", tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
struct Film {
    app: Arc<App>,
    dir: PathBuf,
    clip: Value,
    job: Value,
}
fn film(name: &str) -> Film {
    let dir = std::env::temp_dir().join(format!("pn-scopes-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    pn_commands::doors::with_all(); // what this version holds back is tested as if it were there
    let app = App::new(Engine::new());
    // what a render would begin waits
    app.engine.exporter.close();
    ok(&app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
    let put = || ok(&app, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2"}, "mode": "append"}))["video"][0].clone();
    let clip = put();
    put();
    let job = ok(&app, "render", json!({"op": "add", "path": dir.join("queued.wav"), "start": false, "settings": {"kind": "audio_only", "audio": "pcm16"}}))["job"].clone();
    Film { app, dir, clip, job }
}
/// Calls, each with the scopes that it needs.
fn calls(f: &Film) -> Vec<(&'static str, Value, Vec<Scope>)> {
    use Scope::*;
    let (c, out) = (&f.clip, |n: &str| json!(f.dir.join(n)));
    vec![
        ("project_get", json!({}), vec![Read]),
        ("timeline_get", json!({}), vec![Read]),
        ("grade", json!({"op": "get", "clips": [c]}), vec![Read]),
        ("ui_control", json!({"op": "state"}), vec![Read]),
        ("edit", json!({"op": "ripple_delete", "clips": [c], "dry_run": true}), vec![Read]),
        ("param_set", json!({"target": c, "values": {"opacity": 40}}), vec![Edit]),
        ("marker", json!({"op": "add", "at": "1s"}), vec![Edit]),
        ("command_run", json!({"id": "param_set", "args": {"target": c, "values": {"opacity": 30}}}), vec![Edit]),
        ("edit", json!({"op": "delete", "clips": [c]}), vec![Edit, Delete]),
        ("track", json!({"op": "remove", "track": "V2"}), vec![Edit, Delete]),
        ("command_run", json!({"id": "edit", "args": {"op": "ripple_delete", "clips": [c]}}), vec![Edit, Delete]),
        ("batch", json!({"ops": [{"tool": "marker", "args": {"op": "add", "at": "1s"}}, {"tool": "edit", "args": {"op": "delete", "clips": [c]}}]}), vec![Edit, Delete]),
        ("batch", json!({"ops": [{"tool": "project_get", "args": {}}, {"tool": "marker", "args": {"op": "add", "at": "1s"}}]}), vec![Read, Edit]),
        // a difference can be any change
        ("diff", json!({"op": "apply", "patch": {}}), vec![Edit, Delete]),
        ("frame_save", json!({"op": "frame", "at": ["1s"], "path": out("f.png")}), vec![Files]),
        ("project", json!({"op": "save_copy", "path": out("copy.pounce")}), vec![Edit, Files]),
        ("interchange", json!({"op": "export", "path": out("cut.edl"), "track": "V1"}), vec![Files]),
        ("render", json!({"op": "start", "job": f.job}), vec![Edit, Render]),
        ("command_run", json!({"id": "render", "args": {"op": "start", "job": f.job}}), vec![Edit, Render]),
        ("ui_control", json!({"op": "command", "id": "cut.split"}), ALL.to_vec()),
        ("command_run", json!({"id": "cut.split"}), ALL.to_vec()),
    ]
}
fn files(d: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}
/// The matrix: every set of scopes, for a program that is named, for one that is not, and for the person, against a call of every kind.
#[test]
fn the_matrix_of_scopes() {
    let (mut denied, mut allowed) = (0, 0);
    for mask in 0..32u32 {
        let have: BTreeSet<Scope> = ALL.into_iter().enumerate().filter(|(i, _)| mask & (1 << i) != 0).map(|x| x.1).collect();
        let words = if have.is_empty() { "none".to_string() } else { have.iter().map(|s| s.id()).collect::<Vec<_>>().join(", ") };
        let f = film("matrix");
        for (tool, a, needs) in calls(&f) {
            assert_eq!(needed(&f.app, tool, &a).into_keys().collect::<Vec<_>>(), { let mut n = needs.clone(); n.sort(); n }, "{tool} {a}");
            f.app.set_limits(&format!("other: none; agent x: {words}"), "").unwrap();
            let lack: Vec<&Scope> = needs.iter().filter(|s| !have.contains(s)).collect();
            let (p, n, there) = (f.app.project(), f.app.engine.doc.history().len(), files(&f.dir));
            let r = run(&f.app, "agent:Agent X", tool, a.clone());
            let said = r.as_ref().err().map(|e| format!("{e:#}")).unwrap_or_default();
            if lack.is_empty() {
                // (there is no window here: that is another reason)
                assert!(!said.contains("scope"), "{words}: {tool} {a}: {said}");
                allowed += 1;
            } else {
                assert!(said.contains("not allowed") && lack.iter().any(|s| said.contains(&format!("needs the scope {}", s.id()))) && said.contains("The person decides"), "{words}: {tool} {a}: {r:?}");
                assert!(f.app.project() == p && f.app.engine.doc.history().len() == n && files(&f.dir) == there, "{words}: {tool} {a}: something was done");
                assert_eq!(pn_commands::errors::told(tool, &said)["code"], "not_allowed", "{said}");
                denied += 1;
            }
            // the other one may nothing, whatever this one may
            if mask == 31 {
                assert!(run(&f.app, "agent:other", tool, a.clone()).is_err_and(|e| format!("{e:#}").contains("other has nothing")), "{tool} {a}");
            }
            // back: the next call finds what this one found
            while f.app.project() != p && f.app.engine.doc.undo() {}
            for x in files(&f.dir).into_iter().filter(|x| !there.contains(x)) {
                let _ = std::fs::remove_file(f.dir.join(x));
            }
        }
        // the person and the command line are not limited
        f.app.set_limits("none", "").unwrap();
        for who in ["person", "cli"] {
            run(&f.app, who, "param_set", json!({"target": f.clip, "values": {"opacity": 20}})).unwrap_or_else(|e| panic!("{who}: {e:#}"));
        }
    }
    assert!(denied > 300 && allowed > 100, "{denied} denied, {allowed} allowed");
}
/// What is written in the settings, read; what cannot be read is refused.
#[test]
fn scopes_are_read() {
    use Scope::*;
    let l = Limits::parse("cursor: read, edit; Claude Code: all\n*: read", "").unwrap();
    let of = |c: &str| l.of(c).map(|s| s.iter().copied().collect::<Vec<_>>());
    assert_eq!((of("Cursor"), of("claude code"), of("somebody")), (Some(vec![Read, Edit]), Some(ALL.to_vec()), Some(vec![Read])));
    assert_eq!(Limits::parse("read edit", "").unwrap().of("x").map(|s| s.len()), Some(2));
    assert!(Limits::parse("cursor: none", "").unwrap().of("else").is_none(), "who is not named, and there is no star: no limit");
    assert!(Limits::parse("", "").unwrap().is_empty());
    for bad in ["cursor: write", "cursor:", "rea", "*: read, everything"] {
        assert!(Limits::parse(bad, "").is_err(), "{bad}");
    }
    assert!(Limits::parse("", "here").is_err());
    // two limits are as tight as the tighter one, and app_info says what is left
    let f = film("read");
    f.app.set_limits("*: read, edit", "").unwrap();
    f.app.limit_session("edit, render", "").unwrap();
    let v = run(&f.app, "agent:x", "project_get", json!({}));
    assert!(v.is_err_and(|e| format!("{e:#}").contains("x has edit")));
    f.app.limit_session("read, files", "").unwrap();
    assert_eq!(run(&f.app, "agent:x", "app_info", json!({"topic": "server"})).unwrap()["may"]["scopes"], json!(["read"]));
    assert_eq!(run(&f.app, "person", "app_info", json!({"topic": "server"})).unwrap()["may"]["scopes"].as_array().unwrap().len(), 5);
}
/// Folders: what a call names lies in one of them, whatever way it is written; links that lead out are out.
#[test]
fn folders_that_programs_may_use() {
    let f = film("folders");
    let (inside, outside) = (f.dir.join("work"), f.dir.join("private"));
    for d in [&inside, &outside] {
        std::fs::create_dir_all(d).unwrap();
        pn_media::save_image(&d.join("a.png"), &pn_media::Image { w: 8, h: 8, px: vec![[0.5; 4]; 64], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    }
    std::os::unix::fs::symlink(&outside, inside.join("way out")).unwrap();
    f.app.set_limits("", &inside.to_string_lossy()).unwrap();
    let go = |tool: &str, a: Value| run(&f.app, "agent:x", tool, a);
    let denied = |tool: &str, a: Value| {
        let (p, there) = (f.app.project(), files(&outside));
        let e = format!("{:#}", go(tool, a.clone()).err().unwrap_or_else(|| panic!("{tool} {a} was allowed")));
        assert!(e.contains("none of the folders") && f.app.project() == p && files(&outside) == there, "{tool} {a}: {e}");
    };
    go("media_import", json!({"paths": [inside.join("a.png")], "as_sequence": false})).unwrap();
    go("frame_save", json!({"op": "frame", "at": ["1s"], "path": inside.join("f.png")})).unwrap();
    go("project", json!({"op": "save_copy", "path": inside.join("deep/copy.pounce")})).ok();
    for p in [json!(outside.join("a.png")), json!(inside.join("../private/a.png")), json!(inside.join("way out/a.png")), json!("/etc/hosts"), json!("~/x.png")] {
        denied("media_import", json!({"paths": [inside.join("a.png"), p]}));
    }
    denied("frame_save", json!({"op": "frame", "at": ["1s"], "path": outside.join("f.png")}));
    denied("project", json!({"op": "save_copy", "path": outside.join("copy.pounce")}));
    denied("project", json!({"op": "open", "path": outside.join("film.pounce")}));
    denied("media_relink", json!({"op": "suggest", "folders": [outside]}));
    denied("media_browse", json!({"op": "list", "path": outside}));
    denied("render", json!({"op": "add", "path": outside.join("film.mov"), "start": false}));
    denied("lut", json!({"op": "import", "paths": [outside.join("a.cube")]}));
    denied("diff", json!({"op": "compare", "a": outside.join("film.pounce")}));
    denied("batch", json!({"ops": [{"tool": "marker", "args": {"op": "add", "at": "1s"}}, {"tool": "media_import", "args": {"paths": [outside.join("a.png")]}}]}));
    denied("command_run", json!({"id": "frame_save", "args": {"op": "frame", "at": ["1s"], "path": outside.join("g.png")}}));
    // what is no file is not asked about, and a person goes where they want
    go("lut", json!({"op": "apply", "clips": [f.clip], "lut": "builtin:teal_orange"})).unwrap();
    run(&f.app, "person", "media_import", json!({"paths": [outside.join("a.png")], "as_sequence": false})).unwrap();
    // two limits: the folder that both know
    f.app.limit_session("", &inside.join("deep").to_string_lossy()).unwrap();
    denied("frame_save", json!({"op": "frame", "at": ["1s"], "path": inside.join("h.png")}));
}
/// A person who is asked through the program: what they agree to is done once, and what nobody agreed to is not.
#[test]
fn what_is_agreed_to_is_done_once() {
    use pn_commands::rights::{agreed, question};
    let f = film("agreed");
    let there = f.dir.join("there.png");
    std::fs::write(&there, b"somebody's").unwrap();
    let a = json!({"op": "frame", "at": ["1s"], "path": there, "overwrite": true});
    let who = "agent:x";
    // nobody is asked unless the session was started so
    assert!(question(&f.app, who, "frame_save", &a).is_none());
    f.app.allow("ask").unwrap();
    let (needs, q) = question(&f.app, who, "frame_save", &a).unwrap();
    assert!(q.contains("x asks Pounce to replace") && q.contains("there.png"), "{q}");
    assert!(question(&f.app, "person", "frame_save", &a).is_none());
    assert!(question(&f.app, who, "frame_save", &json!({"op": "frame", "at": ["1s"], "path": f.dir.join("new.png")})).is_none(), "nothing is replaced: nothing is asked");
    // without their word
    assert!(run(&f.app, who, "frame_save", a.clone()).is_err() && std::fs::read(&there).unwrap() == b"somebody's");
    // for another file
    let other = f.dir.join("other.png");
    std::fs::write(&other, b"theirs").unwrap();
    let b = json!({"op": "frame", "at": ["1s"], "path": other, "overwrite": true});
    assert!(agreed(needs.clone(), || run(&f.app, who, "frame_save", b.clone())).is_err() && std::fs::read(&other).unwrap() == b"theirs");
    // with it
    let o = agreed(needs, || run(&f.app, who, "frame_save", a.clone())).unwrap();
    assert!(o["allowed"].to_string().contains("asked by the program"), "{o}");
    assert_ne!(std::fs::read(&there).unwrap(), b"somebody's");
    assert!(run(&f.app, who, "frame_save", b).is_err(), "once");
    // a Mac that refuses is not asked
    assert!(f.app.allow("nothing").is_err());
}
/// What a person is asked about through the program, right by right, whatever the call is wrapped in: replacing, moving, taking over, ejecting. Without
/// their word it is not done, with it once and nothing else; and what needs no right is not asked about.
#[test]
fn every_right_is_asked_about() {
    use pn_commands::rights::{ALL, Right, agreed, question};
    let f = film("asked");
    let who = "agent:x";
    f.app.allow("ask").unwrap();
    // a project of the person, and one that another program holds
    let project = |n: &str| {
        let p = f.dir.join(n);
        pn_model::serialize::save_project(&pn_model::Project { uuid: pn_model::new_uuid(), name: n.into(), ..Default::default() }, &p).unwrap();
        p
    };
    let (mine, held, there) = (project("mine.pounce"), project("held.pounce"), f.dir.join("there.png"));
    std::fs::write(&there, b"somebody's").unwrap();
    std::fs::create_dir_all(f.dir.join("archive")).unwrap();
    // (a process that is there has it)
    let mut other = std::process::Command::new("/bin/sleep").arg("300").spawn().unwrap();
    std::fs::write(f.dir.join(".held.pounce.lock"), json!({"host": sys::host_name(), "boot": sys::boot_id(), "pid": other.id(), "role": "pounce mcp", "since": 1, "at": 1}).to_string()).unwrap();
    let g = App::new(Engine::new());
    g.allow("ask").unwrap();
    ok(&g, "project", json!({"op": "open", "path": held}));
    // a film that the person has locked (69a7c89b6: an agent asks before it takes a lock off); its key stays in this process
    pn_model::sealed::keep_keys_here();
    let (s, secret) = (App::new(Engine::new()), f.dir.join("secret.pounce"));
    s.allow("ask").unwrap();
    ok(&s, "project", json!({"op": "new", "name": "secret", "rate": "25", "size": [64, 36], "path": secret}));
    ok(&s, "project", json!({"op": "seal"}));
    // (what Cargo starts gives its agents the folder that it builds in: not here)
    let h = film("asked-place");
    h.app.allow("ask").unwrap();
    h.app.with_cargo.store(false, std::sync::atomic::Ordering::Relaxed);
    let away = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch").canonicalize().unwrap().to_string_lossy().into_owned();
    let on_app = |r: Right| match r {
        Right::Place => &h.app,
        Right::TakeOver => &g,
        Right::Unlock => &s,
        _ => &f.app,
    };
    let calls: Vec<(Right, &str, Value, &str)> = vec![
        (Right::Replace, "frame_save", json!({"op": "frame", "at": ["0"], "path": there, "overwrite": true}), "there.png"),
        (Right::Move, "project_manager", json!({"op": "rename", "path": mine, "name": "other"}), "mine.pounce"),
        (Right::Move, "project_manager", json!({"op": "move", "path": mine, "to": f.dir.join("archive")}), "mine.pounce"),
        (Right::Move, "project_manager", json!({"op": "trash", "path": mine}), "mine.pounce"),
        (Right::TakeOver, "project", json!({"op": "take_over"}), "held.pounce"),
        (Right::Eject, "media_release", json!({"eject": true, "volume": "/Volumes/No Such Disk"}), "No Such Disk"),
        (Right::Unlock, "project", json!({"op": "seal", "on": false}), "secret.pounce"),
        (Right::Place, "frame_save", json!({"op": "frame", "at": ["0"], "path": format!("{away}/elsewhere.png")}), &away),
        (Right::Record, "audio_record", json!({"op": "start", "track": "A1"}), "the microphone"),
    ];
    let seen: BTreeSet<&str> = calls.iter().map(|c| c.0.id()).collect();
    // (providers are held back; with them b_others_providers.rs asks)
    assert!(ALL.iter().all(|r| seen.contains(r.id()) || *r == Right::Provider), "a right that is not asked about here: {seen:?}");
    for (right, tool, a, on) in &calls {
        let app = on_app(*right);
        for (t, args) in [(*tool, a.clone()), ("command_run", json!({"id": tool, "args": a})), ("batch", json!({"ops": [{"tool": tool, "args": a}]}))] {
            let (needs, q) = question(app, who, t, &args).unwrap_or_else(|| panic!("nobody is asked about {t} {args}"));
            assert!(needs.iter().any(|n| n.0 == *right) && q.contains(on) && q.starts_with("x asks Pounce to"), "{t}: {q}");
            // a person decides on their own, and a rehearsal does nothing
            assert!(question(app, "person", t, &args).is_none() && question(app, "cli", t, &args).is_none());
        }
        let mut dry = a.clone();
        dry["dry_run"] = json!(true);
        assert!(question(app, who, tool, &dry).is_none(), "{tool}: a rehearsal is asked about");
        // without their word
        let e = format!("{:#}", run(app, who, tool, a.clone()).err().unwrap_or_else(|| panic!("{tool} {a} was done unasked")));
        assert!(mine.exists() && std::fs::read(&there).unwrap() == b"somebody's" && g.engine.doc.holder().is_some() && s.engine.doc.sealed().is_some(), "{tool}: {e}");
        // the word for something else is none
        let x = calls.iter().find(|c| c.0 != *right).unwrap();
        let (wrong, _) = question(on_app(x.0), who, x.1, &x.2).unwrap();
        assert!(agreed(wrong, || run(app, who, tool, a.clone())).is_err(), "{tool}");
    }
    // with it: once each
    for (i, on) in [(0, "picture"), (1, "name"), (4, "holder"), (6, "lock")] {
        let (right, tool, a, _) = &calls[i];
        let app = on_app(*right);
        let (needs, _) = question(app, who, tool, a).unwrap();
        let o = agreed(needs, || run(app, who, tool, a.clone())).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"));
        assert!(o["allowed"].to_string().contains("asked by the program"), "{on}: {o}");
    }
    assert!(!mine.exists() && std::fs::read(&there).unwrap() != b"somebody's" && g.engine.doc.holder().is_none() && s.engine.doc.sealed().is_none());
    other.kill().unwrap();
    other.wait().unwrap();
    // nothing is asked about what needs no right
    for (tool, a) in [("marker", json!({"op": "add", "at": "0"})), ("frame_save", json!({"op": "frame", "at": ["0"], "path": f.dir.join("new.png")})), ("media_release", json!({"volume": "/Volumes/No Such Disk"})), ("project", json!({"op": "seal", "on": false}))] {
        assert!(question(&f.app, who, tool, &a).is_none(), "{tool} {a}");
    }
}
/// Folders, where things come into a project: whatever parameter, command, wrapper, pasted text or imported list brings a file or a folder, and however it
/// is written. Nothing is said of what is there.
#[test]
fn nothing_outside_comes_into_a_project() {
    let f = film("gate");
    let (inside, outside) = (f.dir.join("work"), f.dir.join("private"));
    for d in [&inside, &outside] {
        std::fs::create_dir_all(d).unwrap();
        pn_media::save_image(&d.join("a.png"), &pn_media::Image { w: 8, h: 8, px: vec![[0.5; 4]; 64], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
        std::fs::write(d.join("a.cube"), CUBE).unwrap();
        pn_media::write_wav(&d.join("a.wav"), 48000, 2, 16, &vec![0.1; 9600]).unwrap();
    }
    std::os::unix::fs::symlink(&outside, inside.join("way")).unwrap();
    std::os::unix::fs::symlink(outside.join("a.cube"), inside.join("link.cube")).unwrap();
    let app = &f.app;
    ok(app, "media_import", json!({"paths": [inside.join("a.png"), inside.join("a.wav")], "as_sequence": false}));
    let by = |n: &str| app.project().media.values().find(|m| m.path.ends_with(n)).unwrap().id;
    let (png, wav) = (format!("media:{}", by("a.png")), format!("media:{}", by("a.wav")));
    let sound = ok(app, "place", json!({"source": {"media": wav}, "mode": "append"}))["audio"][0].clone();
    let fx = ok(app, "fx", json!({"op": "add", "target": f.clip, "type": "lut"}))["fx"][0].clone();
    let conv = ok(app, "fx", json!({"op": "add", "target": sound, "type": "convolution"}))["fx"][0].clone();
    ok(app, "grade_node", json!({"op": "add", "clip": f.clip}));
    let node = format!("node:{}/1", f.clip.as_str().unwrap().trim_start_matches("clip:"));
    let title = ok(app, "title", json!({"op": "add", "text": "Logo", "at": 0, "dur": "1s"}))["clip"].clone();
    app.set_limits("", &inside.to_string_lossy()).unwrap();
    let before = app.project();
    // each with the file that it brings
    type Call = (&'static str, Box<dyn Fn(Value) -> Value>);
    let (clip, job) = (f.clip.clone(), f.job.clone());
    let call = |t: &'static str, g: Box<dyn Fn(Value) -> Value>| -> Call { (t, g) };
    let (a, b, c, d) = (fx.clone(), node.clone(), png.clone(), job.clone());
    let calls: Vec<Call> = vec![
        call("param_set", Box::new(move |x| json!({"target": a, "values": {"path": x}}))),
        call("param_set", Box::new(move |x| json!({"target": b, "values": {"lut": x}}))),
        call("param_set", { let c = c.clone(); Box::new(move |x| json!({"target": c, "values": {"lut": x, "mode": "lut"}})) }),
        call("param_set", { let c = c.clone(); Box::new(move |x| json!({"target": c, "values": {"look": x}})) }),
        call("param_set", { let c = c.clone(); Box::new(move |x| json!({"target": c, "values": {"proxy": x}})) }),
        call("param_set", { let d = d.clone(); Box::new(move |x| json!({"target": d, "values": {"watermark": x}})) }),
        call("param_set", { let d = d.clone(); Box::new(move |x| json!({"target": d, "values": {"cover": x}})) }),
        call("param_set", { let d = d.clone(); Box::new(move |x| json!({"target": d, "values": {"location": x}})) }),
        call("param_set", Box::new(move |x| json!({"target": conv, "values": {"ir": x}}))),
        call("param_set", Box::new(|x| json!({"target": "project", "values": {"lut_dirs": [x]}}))),
        call("project_settings", Box::new(|x| json!({"op": "set", "values": {"lut_dirs": [x]}}))),
        call("fx", { let k = clip.clone(); Box::new(move |x| json!({"op": "add", "target": k, "type": "lut", "values": {"path": x}})) }),
        call("fx", { let s = sound.clone(); Box::new(move |x| json!({"op": "add", "target": s, "type": "convolution", "values": {"ir": x}})) }),
        call("render", Box::new(|x| json!({"op": "add", "start": false, "settings": {"kind": "audio_only", "audio": "pcm16", "watermark": x}}))),
        call("render", Box::new(|x| json!({"op": "add", "start": false, "settings": {"kind": "audio_only", "audio": "pcm16", "location": x}}))),
        call("render", { let d = d.clone(); Box::new(move |x| json!({"op": "set", "job": d, "values": {"cover": x}})) }),
        call("media_set", { let c = c.clone(); Box::new(move |x| json!({"op": "set", "ids": [c], "values": {"proxy_path": x}})) }),
        call("media_set", { let c = c.clone(); Box::new(move |x| json!({"op": "set", "ids": [c], "values": {"attributes": {"lut": x}}})) }),
        call("media_table", { let c = c.clone(); Box::new(move |x| json!({"op": "set", "cells": [{"id": c, "column": "lut", "value": x}]})) }),
        call("grade", { let k = clip.clone(); Box::new(move |x| json!({"op": "pipeline", "clips": [k], "mode": "lut", "lut": x})) }),
        call("grade_node", Box::new(move |x| json!({"op": "set", "node": node, "values": {"lut": x}}))),
        call("color_manage", Box::new(|x| json!({"op": "rule_set", "match": "nlog", "mode": "lut", "lut": x}))),
        call("lut", { let k = clip.clone(); Box::new(move |x| json!({"op": "apply", "clips": [k], "lut": x})) }),
        call("place", Box::new(|x| json!({"source": {"media": x}, "mode": "append"}))),
        call("place", Box::new(|x| json!({"source": x, "mode": "append"}))),
        call("media_relink", { let c = c.clone(); Box::new(move |x| json!({"op": "set", "ids": [c], "path": x})) }),
        call("keyframe", { let k = fx.clone(); Box::new(move |x| json!({"op": "add", "target": k, "param": "path", "at": "1s", "value": x})) }),
        // pictures between letters, and effects of what is no clip
        call("title", Box::new(|x| json!({"op": "add", "text": "Logo", "at": 0, "dur": "1s", "runs": [{"from": 0, "to": 1, "image": x}]}))),
        call("title", { let k = title.clone(); Box::new(move |x| json!({"op": "set", "clips": [k], "runs": [{"from": 0, "to": 1, "image": x}]})) }),
        call("title", { let k = title.clone(); Box::new(move |x| json!({"op": "style", "clips": [k], "values": {"image": x}})) }),
        call("fx", Box::new(|x| json!({"op": "add", "target": "timeline", "type": "lut", "values": {"path": x}}))),
        call("fx", Box::new(|x| json!({"op": "add", "target": "track:V1", "type": "lut", "values": {"path": x}}))),
        call("recipe", Box::new(|x| json!({"op": "save", "recipe": {"id": "r", "title": "r", "steps": [{"id": "s", "tool": "param_set", "args": {"target": "project", "values": {"lut_dirs": [x]}}}]}}))),
    ];
    let (mut n, mut wrong) = (0, vec![]);
    for (tool, args) in &calls {
        let out = outside.to_string_lossy().into_owned();
        for bad in [
            json!(format!("{out}/a.cube")), json!(format!("{out}/none.cube")), json!(inside.join("../private/a.cube")), json!(inside.join("way/a.cube")), json!(inside.join("link.cube")), json!(inside.join("way/../work/../private/a.cube")),
            json!("~/a.cube"), json!("../a.cube"), json!(format!("file://{out}/a.cube")), json!(format!(" {out}/a.cube")),
        ] {
            let inner = args(bad.clone());
            for (t, x) in [(*tool, inner.clone()), ("batch", json!({"ops": [{"tool": tool, "args": inner}]})), ("command_run", json!({"id": tool, "args": inner}))] {
                n += 1;
                for dry in [false, true] {
                    let mut x = x.clone();
                    if dry {
                        x["dry_run"] = json!(true);
                    }
                    let e = match run(app, "agent:x", t, x.clone()) {
                        Ok(o) => panic!("{t} {x} was allowed: {o}"),
                        Err(e) => format!("{e:#}"),
                    };
                    assert!(*app.project() == *before, "{t} {x} left something behind");
                    // nothing of what is there
                    if !e.contains("none of the folders") || e.contains("LUT_3D_SIZE") || e.to_lowercase().contains("no such file") || e.contains("does not exist") {
                        wrong.push(format!("{t} {x}: {e}"));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} of {n}:\n{}", wrong.len(), wrong.iter().take(40).map(|w| w.replace(&*f.dir.to_string_lossy(), "D").chars().take(330).collect::<String>()).collect::<Vec<_>>().join("\n"));
    assert!(n > 800, "{n}");
    // what is inside goes, and what people write is no file
    let good = |tool: &str, a: Value| run(app, "agent:x", tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"));
    good("param_set", json!({"target": fx, "values": {"path": inside.join("a.cube")}}));
    good("lut", json!({"op": "apply", "clips": [clip], "lut": "builtin:teal_orange"}));
    good("marker", json!({"op": "add", "at": "1s", "name": "/private/x", "note": "see ../private"}));
    good("title", json!({"op": "add", "text": "/ACTION", "at": 0, "dur": "1"}));
    good("title", json!({"op": "style", "clips": [title], "chars": [0, 1], "values": {"image": inside.join("a.png")}}));
    // the hand in the window reaches every file
    for (t, a) in [("ui_control", json!({"op": "command", "id": "cut.split"})), ("ui_control", json!({"op": "act"})), ("ui_control", json!({"op": "gesture"})), ("ui_control", json!({"op": "script"})), ("command_run", json!({"id": "cut.split"}))] {
        let e = format!("{:#}", run(app, "agent:x", t, a).unwrap_err());
        assert!(e.contains("hand of a person"), "{e}");
    }
    // a person goes where they want
    ok(app, "param_set", json!({"target": fx, "values": {"path": outside.join("a.cube")}}));
    // and what they brought in stays, also when a program takes back and does again what was done
    good("marker", json!({"op": "add", "at": "0", "name": "m"}));
    good("history", json!({"op": "undo"}));
    // (the step of the person by its place)
    let at = app.engine.doc.position().0 as u64;
    good("history", json!({"op": "jump", "index": at - 1}));
    good("history", json!({"op": "jump", "index": at}));
    assert!(serde_json::to_string(&*app.project()).unwrap().contains("private/a.cube"));
    let _ = std::fs::remove_dir_all(&f.dir);
}
const CUBE: &str = "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
/// Every argument of every command: a file outside, however deep it is nested, is refused before anything is looked at; whether it is there is not told.
#[test]
fn no_argument_is_forgotten() {
    let f = film("arguments");
    let (inside, outside) = (f.dir.join("work"), f.dir.join("private"));
    for d in [&inside, &outside] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(outside.join("there.cube"), CUBE).unwrap();
    f.app.set_limits("", &inside.to_string_lossy()).unwrap();
    let before = f.app.project();
    let (mut n, mut denied) = (0, 0);
    let mut bad = vec![];
    for t in pn_commands::tools::all() {
        if t.name == "ui_control" {
            continue;
        }
        let s = t.input_schema();
        let props = s["properties"].as_object().cloned().unwrap_or_default();
        let ops: Vec<&str> = if t.ops.is_empty() { vec![""] } else { t.ops.to_vec() };
        // (what opens a device is not called, not even to see it refused)
        let ops: Vec<&str> = ops.into_iter().filter(|o| !pn_commands::examples::opens(t.name, &json!({"op": o}))).collect();
        for (k, v) in props.iter().filter(|(k, _)| *k != "op" && *k != "dry_run" && !pn_model::fence::WORDS.contains(&k.as_str())) {
            for op in &ops {
                // as the schema has it: a text, a list, something nested
                let make = |p: &str| -> Vec<Value> {
                    match v["type"].as_str() {
                        Some("string") if v["enum"].is_null() => vec![json!(p)],
                        Some("array") => vec![json!([p]), json!([{"path": p}])],
                        Some("object") => vec![json!({"path": p}), json!({"deep": [{"lut": p}]})],
                        Some(_) => vec![],
                        None => vec![json!(p), json!([p]), json!({"path": p})],
                    }
                };
                let there = outside.join("there.cube").to_string_lossy().into_owned();
                let none = outside.join("gone0.cube").to_string_lossy().into_owned();
                for (x, y) in make(&there).into_iter().zip(make(&none)) {
                    let say = |x: Value| {
                        let mut a = json!({(k): x});
                        if !op.is_empty() {
                            a["op"] = json!(op);
                        }
                        run(&f.app, "agent:x", t.name, a).map(|o| o.to_string()).map_err(|e| format!("{e:#}"))
                    };
                    n += 1;
                    let (p, q) = (say(x.clone()), say(y));
                    match &p {
                        Ok(o) => bad.push(format!("{} {op} {k}={x}: {}", t.name, o.chars().take(120).collect::<String>())),
                        Err(e) if e.contains("none of the folders") => denied += 1,
                        Err(_) => {}
                    }
                    // whether it is there makes no difference
                    let same = |r: &std::result::Result<String, String>| format!("{r:?}").replace("there.cube", "F").replace("gone0.cube", "F");
                    if same(&p) != same(&q) {
                        bad.push(format!("{} {op} {k}: {p:?} but {q:?}", t.name));
                    }
                    if *f.app.project() != *before {
                        panic!("{} {op} {k}={x} changed the project", t.name);
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} of {n}:\n{}", bad.len(), bad.iter().take(60).map(|b| b.chars().take(400).collect::<String>()).collect::<Vec<_>>().join("\n"));
    println!("{n} calls, {denied} denied by the folders");
    assert!(n > 2000 && denied > 800, "{n} {denied}");
    let _ = std::fs::remove_dir_all(&f.dir);
}
/// Lists and projects of other programs, packages, bins, macros: what they name outside does not come in, and the answer is the same whether it is there.
#[test]
fn imported_lists_bring_nothing_from_outside() {
    let f = film("lists");
    let (inside, outside) = (f.dir.join("work"), f.dir.join("private"));
    for d in [&inside, &outside] {
        std::fs::create_dir_all(d).unwrap();
        pn_media::write_wav(&d.join("a.wav"), 48000, 2, 16, &vec![0.1; 96000]).unwrap();
        std::fs::write(d.join("a.cube"), CUBE).unwrap();
    }
    // a film of a person with media from everywhere, and what it is written as
    let person = App::new(Engine::new());
    ok(&person, "timeline", json!({"op": "create", "name": "T", "rate": "25"}));
    ok(&person, "media_import", json!({"paths": [outside.join("a.wav")]}));
    let m = person.project().media.values().next().unwrap().id;
    ok(&person, "place", json!({"source": {"media": format!("media:{m}")}, "mode": "append"}));
    let lists: Vec<PathBuf> = ["otio", "fcpxml", "xml"].iter().filter_map(|ext| {
        let to = inside.join(format!("cut.{ext}"));
        run(&person, "person", "interchange", json!({"op": "export", "path": to})).ok().map(|_| to)
    }).collect();
    assert!(!lists.is_empty());
    let film = inside.join("theirs.pounce");
    ok(&person, "project", json!({"op": "save_as", "path": film}));
    f.app.set_limits("", &inside.to_string_lossy()).unwrap();
    let before = f.app.project();
    let no = |tool: &str, a: Value| {
        let e = match run(&f.app, "agent:x", tool, a.clone()) {
            Ok(o) => panic!("{tool} {a}: {o}"),
            Err(e) => format!("{e:#}"),
        };
        assert!(e.contains("none of the folders") && *f.app.project() == *before, "{tool} {a}: {e}");
        e
    };
    for l in &lists {
        let e = no("interchange", json!({"op": "import", "path": l}));
        // the same words when it names what is not there
        let text = std::fs::read_to_string(l).unwrap();
        std::fs::write(l, text.replace("a.wav", "b.wav")).unwrap();
        assert_eq!(no("interchange", json!({"op": "import", "path": l})).replace("b.wav", "a.wav"), e);
    }
    no("project_package", json!({"op": "merge", "path": film}));
    no("project_package", json!({"op": "merge", "path": film, "dry_run": true}));
    // a macro of a composition, with a LUT: what is in the file is not spelled out in the call, and it is rehearsed on a draft
    let clip = ok(&person, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2"}, "mode": "append"}))["video"][0].clone();
    let made = ok(&person, "comp", json!({"op": "create", "clips": [clip], "name": "Card"}));
    let comp = made["comp"].clone();
    let node = ok(&person, "comp", json!({"op": "add", "comp": comp, "kind": "fx.lut"}))["node"].clone();
    ok(&person, "param_set", json!({"target": node, "values": {"path": outside.join("a.cube")}}));
    let file = inside.join("look.pouncemacro");
    ok(&person, "comp", json!({"op": "macro_save", "comp": comp, "name": "look", "path": file}));
    assert!(std::fs::read_to_string(&file).unwrap().contains("private/a.cube"));
    let mine = ok(&f.app, "comp", json!({"op": "create", "clips": [f.clip], "name": "Card"}))["comp"].clone();
    let before = f.app.project();
    for dry in [true, false] {
        let a = json!({"op": "macro_add", "comp": mine, "path": file, "dry_run": dry});
        let e = format!("{:#}", run(&f.app, "agent:x", "comp", a.clone()).err().unwrap_or_else(|| panic!("{a} went through")));
        assert!(e.contains("none of the folders") && *f.app.project() == *before, "{a}: {e}");
    }
    // a forged project that names a file outside
    let text = std::fs::read_to_string(&film).unwrap();
    let forged = inside.join("forged.pounce");
    std::fs::write(&forged, text.replace("a.wav", "a.cube")).unwrap();
    for a in [json!({"op": "open", "path": forged, "discard": true}), json!({"op": "open", "path": inside.join("way/forged.pounce"), "discard": true})] {
        let e = run(&f.app, "agent:x", "project", a).err().map(|e| format!("{e:#}")).unwrap();
        assert!(f.app.project().uuid == before.uuid && (e.contains("none of the folders") || e.contains("cannot open")), "{e}");
    }
    for (tool, a) in [("project_manager", json!({"op": "info", "path": forged})), ("project_manager", json!({"op": "picture", "path": forged})), ("diff", json!({"op": "compare", "a": forged, "b": film})), ("bin_file", json!({"op": "contents", "path": forged})), ("project_manager", json!({"op": "duplicate", "path": forged}))] {
        if let Ok(o) = run(&f.app, "agent:x", tool, a.clone()) {
            assert!(!o.to_string().contains("private"), "{tool} {a}: {o}");
        }
    }
    let _ = std::fs::remove_dir_all(&f.dir);
}
/// A person's own project goes on working for a program that is held to folders, also when its media lie elsewhere: what Pounce has had like that. One that
/// somebody made or changed beside Pounce does not bring files from outside.
#[test]
fn a_persons_project_opens_as_it_is() {
    let f = film("own");
    let (inside, outside) = (f.dir.join("work"), f.dir.join("private"));
    for d in [&inside, &outside] {
        std::fs::create_dir_all(d).unwrap();
        pn_media::write_wav(&d.join("a.wav"), 48000, 2, 16, &vec![0.1; 96000]).unwrap();
        std::fs::write(d.join("a.cube"), CUBE).unwrap();
    }
    let app = &f.app;
    ok(app, "media_import", json!({"paths": [outside.join("a.wav")]}));
    ok(app, "fx", json!({"op": "add", "target": f.clip, "type": "lut", "values": {"path": outside.join("a.cube")}}));
    let film = inside.join("film.pounce");
    ok(app, "project", json!({"op": "save_as", "path": film}));
    let fresh = || {
        let a = App::new(Engine::new());
        a.set_limits("", &inside.to_string_lossy()).unwrap();
        a
    };
    let agent = |a: &App, tool: &str, x: Value| run(a, "agent:x", tool, x);
    // it opens, is edited, is saved, opens again; its copies too
    let a = fresh();
    agent(&a, "project", json!({"op": "open", "path": film})).unwrap();
    assert_eq!(a.project().media.len(), 1);
    agent(&a, "marker", json!({"op": "add", "at": "0"})).unwrap();
    agent(&a, "project", json!({"op": "save"})).unwrap();
    agent(&a, "project", json!({"op": "save_as", "path": inside.join("second.pounce")})).unwrap();
    for p in [&film, &inside.join("second.pounce")] {
        let b = fresh();
        agent(&b, "project", json!({"op": "open", "path": p})).unwrap_or_else(|e| panic!("{}: {e:#}", p.display()));
        assert_eq!(b.project().media.len(), 1);
    }
    // what it had and lost comes back with its versions
    let (m, n) = (a.project().media.values().next().unwrap().id, a.project().media.len());
    let away = || {
        agent(&a, "media_set", json!({"op": "remove", "ids": [format!("media:{m}")]})).unwrap();
        assert_eq!(a.project().media.len(), n - 1);
    };
    for undo in [json!({"op": "undo"}), json!({"op": "undo", "actor": "agent:x"})] {
        away();
        agent(&a, "history", undo).unwrap();
        assert_eq!(a.project().media.len(), n);
    }
    agent(&a, "snapshot", json!({"op": "add", "name": "with it"})).unwrap();
    let snap = agent(&a, "snapshot", json!({"op": "list"})).unwrap()["snapshots"][0]["id"].clone();
    agent(&a, "project", json!({"op": "save"})).unwrap();
    away();
    agent(&a, "project", json!({"op": "save"})).unwrap();
    agent(&a, "marker", json!({"op": "add", "at": "0", "name": "later"})).unwrap();
    agent(&a, "project", json!({"op": "save"})).unwrap();
    let v = agent(&a, "project", json!({"op": "versions"})).unwrap()["versions"].clone();
    let old: Vec<String> = v.as_array().unwrap().iter().filter_map(|x| x["path"].as_str().map(String::from)).filter(|p| p.starts_with(&*inside.to_string_lossy())).collect();
    let back = old.iter().any(|p| agent(&a, "project", json!({"op": "restore", "path": p})).is_ok() && a.project().media.len() == n);
    assert!(back, "a version that had it: {v}");
    away();
    agent(&a, "snapshot", json!({"op": "restore", "id": snap})).unwrap();
    assert_eq!(a.project().media.len(), n);
    // somebody changes the file: one more file outside
    std::fs::write(outside.join("secret.wav"), std::fs::read(outside.join("a.wav")).unwrap()).unwrap();
    let text = std::fs::read_to_string(&film).unwrap();
    std::fs::write(&film, text.replace("a.wav", "secret.wav")).unwrap();
    let b = fresh();
    let e = format!("{:#}", agent(&b, "project", json!({"op": "open", "path": film})).unwrap_err());
    assert!(e.contains("none of the folders") && e.contains("secret.wav") && e.contains("person has opened it"), "{e}");
    assert!(b.project().media.is_empty());
    // the same under the identity of another one that a person has
    let there = inside.join("elsewhere.pounce");
    std::fs::write(&there, &text).unwrap();
    assert!(agent(&b, "project", json!({"op": "open", "path": there})).is_err(), "what is known of one file is not known of another");
    // a person opens it: then it opens
    let p = App::new(Engine::new());
    ok(&p, "project", json!({"op": "open", "path": film}));
    agent(&b, "project", json!({"op": "open", "path": film})).unwrap();
    // and a project with everything inside needs nobody
    let q = App::new(Engine::new());
    ok(&q, "timeline", json!({"op": "create", "name": "T", "rate": "25"}));
    ok(&q, "media_import", json!({"paths": [inside.join("a.wav")]}));
    let copy = inside.join("plain.pounce");
    ok(&q, "project", json!({"op": "save_as", "path": copy}));
    let moved = inside.join("moved.pounce");
    std::fs::write(&moved, std::fs::read(&copy).unwrap()).unwrap();
    agent(&fresh(), "project", json!({"op": "open", "path": moved})).unwrap();
    let _ = std::fs::remove_dir_all(&f.dir);
}
