//! ui-diagnostics: what may be in a diagnostics bundle is listed here, word for word. A project, settings, a log, faults and crash reports full of
//! somebody's names, files and paths: none of it comes out.
use pn_base::{diag, *};
use pn_commands::diagnostics::{ALLOWED, Bundle, SECTIONS, bundle, reports};
use pn_commands::tools::prefs::PrefsHost;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A recording, and the same in base64.
const FILM: &[u8] = b"ftypqt-film-of-a-person";
const BASE64: &str = "ZnR5cHF0LWZpbG0tb2YtYS1wZXJzb24";
/// The allow-list. A new entry is written here, too, by somebody who has thought about it.
const MAY: &[&str] = &[
    "app.version",
    "app.build",
    "app.arch",
    "app.window",
    "app.uptime_s",
    "system.macos",
    "system.build",
    "system.model",
    "system.gpu",
    "system.memory_bytes",
    "system.cores",
    "system.low_power",
    "system.on_battery",
    "system.thermal_pressure",
    "settings.*",
    "project.timelines",
    "project.tracks",
    "project.clips",
    "project.effects",
    "project.nodes",
    "project.media",
    "project.offline",
    "project.jobs",
    "project.longest_s",
    "project.repairs",
    "project.codecs.*",
    "performance.resident_bytes",
    "performance.gpu_bytes",
    "performance.dropped",
    "performance.timings_ms.*.count",
    "performance.timings_ms.*.mean",
    "performance.timings_ms.*.p95",
    "performance.timings_ms.*.max",
    "reports[].kind",
    "reports[].when",
    "reports[].version",
    "reports[].macos",
    "reports[].model",
    "reports[].thread",
    "reports[].what",
    "reports[].at",
    "reports[].exception",
    "reports[].signal",
    "reports[].codes",
    "reports[].termination",
    "reports[].frames[]",
    "log[]",
];
const SECRETS: &[&str] = &[
    "Anna",
    "Müller",
    "annamueller",
    "Hochzeit",
    "DSC_7731",
    "wedding",
    "Geheim",
    "anna@example.org",
    "Elbphilharmonie",
    "53.5413",
    "FX-Secret-Plugin",
    "AB12CD34-9999",
    "AnnasMac",
];

fn call(app: &App, a: Value) -> Result<Value> {
    app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, "diagnostics", a).map(|o| o.json)
}
struct Settings;
impl PrefsHost for Settings {
    fn list(&self) -> Result<Vec<Value>> {
        Ok(vec![
            json!({"id": "autosave", "value": true}),
            json!({"id": "cache_gb", "value": 250.0}),
            json!({"id": "language", "value": "zh", "choices": ["auto", "zh", "en"]}),
            json!({"id": "cache_dir", "value": "/Users/annamueller/Hochzeit"}),
            json!({"id": "author", "value": "Anna Müller"}),
            json!({"id": "theme", "value": "Anna", "choices": ["dark", "light"]}),
            json!({"id": "Anna", "value": 1}),
        ])
    }
    fn set(&self, _: &Map<String, Value>) -> Result<()> {
        Ok(())
    }
    fn needs_consent(&self, _: &str) -> bool {
        false
    }
}
/// An application whose everything has names of somebody.
fn app(home: &Path) -> Arc<App> {
    let app = App::new(Engine::new());
    *app.prefs.write() = Some(Arc::new(Settings));
    app.engine
        .doc
        .edit("Anna's edit", "", |p| {
            (p.name, p.notes) = ("Hochzeit Anna".into(), "Elbphilharmonie, 53.5413".into());
            let s = edit::new_sequence(p, "Hochzeit", FrameRate::new(25, 1), 1920, 1080, 1, 1)?;
            for (name, codec) in [("DSC_7731.MOV", "hevc"), ("wedding.mxf", "Geheim"), ("a.mov", "prores")] {
                let mut m =
                    MediaItem { name: name.into(), path: format!("/Volumes/Anna/{name}"), notes: "Müller".into(), ..Default::default() };
                m.info.video = vec![VideoStream { codec: codec.into(), width: 1920, height: 1080, ..Default::default() }];
                m.info.meta.insert("gps".into(), "53.5413".into());
                p.add_media(m);
            }
            let t = p.sequences[&s].video[0].id;
            let id = p.new_id();
            let c = Clip {
                id,
                kind: ClipKind::Adjustment,
                name: "Anna".into(),
                dur: Time::SECOND,
                note: "Geheim".into(),
                ..Default::default()
            };
            p.track_mut(s, t)?.clips.push(c.into());
            p.bins.push(Bin { id: p.next_id, name: "Hochzeit".into(), ..Default::default() });
            p.next_id += 1;
            Ok(())
        })
        .unwrap();
    // a log as the application writes it
    logi!("files", "opened {}", "/Users/annamueller/Hochzeit.pounce");
    logw!("files", "cannot save {}: {}", "/Users/annamueller/Hochzeit.pounce", "Permission denied (os error 13)");
    let (tool, e) = ("place", "no clip 'Anna' in Hochzeit");
    logw!("edit", "{tool}: {e}");
    loge!("media", "{} is damaged at {} ms", "DSC_7731.MOV", 1200);
    log_write(2, "mcp", format_args!("client Anna Müller"));
    log_write(2, "Anna", format_args!("x"));
    // faults, one of which says what it was working on
    diag::install("0.1.0");
    let who = String::from("Anna Müller");
    for f in [
        (|w: &str| panic!("cannot draw {w} of /Users/annamueller/Hochzeit")) as fn(&str),
        |w| assert_eq!(w, "Geheim"),
        |w| Err::<(), _>(format!("{w}!")).unwrap(),
    ] {
        let _ = std::panic::catch_unwind(|| f(&who));
    }
    // crashes as the system writes them
    let dir = home.join("DiagnosticReports");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("pounce-2026-11-26-083000.ips"), ips()).unwrap();
    std::fs::write(dir.join("Anna-2026-11-26-083000.ips"), ips()).unwrap();
    std::fs::write(dir.join("pounce-broken.ips"), "not one\n{").unwrap();
    std::fs::write(dir.join("pounce-Anna Hochzeit.ips"), ips()).unwrap();
    app
}
fn ips() -> String {
    let head = json!({"app_name": "pounce", "timestamp": "2026-11-26 08:30:00.00 +0100", "app_version": "0.1.0", "slice_uuid": "AB12CD34-9999", "bundleID": "app.pounce.editor", "os_version": "macOS 27.0.1 (26A1)", "name": "pounce", "incident_id": "AB12CD34-9999"});
    let body = json!({
        "uptime": 12, "procRole": "Foreground", "userID": 501, "modelCode": "Mac16,5", "procPath": "/Users/annamueller/Applications/Pounce.app/Contents/MacOS/pounce", "coalitionName": "Anna",
        "crashReporterKey": "AB12CD34-9999", "deviceName": "AnnasMac", "osVersion": {"train": "macOS 27.0.1", "build": "26A1", "releaseType": "User"}, "parentProc": "Anna", "responsibleProc": "Geheim",
        "exception": {"codes": "0x0000000000000001, 0x0000000000000010", "type": "EXC_BAD_ACCESS", "signal": "SIGSEGV", "subtype": "KERN_INVALID_ADDRESS at 0x10 Anna"},
        "termination": {"code": 11, "namespace": "SIGNAL", "indicator": "Anna", "byProc": "Anna"}, "asi": {"Anna": ["Geheim"]}, "faultingThread": 1,
        "threads": [
            {"id": 1, "name": "Anna", "frames": []},
            {"id": 2, "name": "pounce.render", "triggered": true, "queue": "Geheim", "frames": [
                {"imageIndex": 0, "imageOffset": 100, "symbol": "pn_render::draw", "symbolLocation": 12},
                {"imageIndex": 1, "imageOffset": 200, "symbol": "objc_msgSend", "symbolLocation": 8},
                {"imageIndex": 2, "imageOffset": 300, "symbol": "FX-Secret-Plugin", "symbolLocation": 8},
                {"imageIndex": 0, "imageOffset": 400, "symbol": "/Users/annamueller/x", "symbolLocation": 8},
                {"imageIndex": 99, "imageOffset": 500},
            ]},
        ],
        "usedImages": [
            {"name": "pounce", "path": "/Users/annamueller/Applications/Pounce.app/Contents/MacOS/pounce"},
            {"name": "libobjc.A.dylib", "path": "/usr/lib/libobjc.A.dylib"},
            {"name": "FX-Secret-Plugin", "path": "/Users/annamueller/Library/Audio/Plug-Ins/FX-Secret-Plugin"},
        ],
    });
    format!("{head}\n{body}")
}
/// Every leaf with the path that the allow-list has for it.
fn leaves(path: &str, v: &Value, out: &mut Vec<(String, Value)>) {
    match v {
        Value::Object(o) => {
            for (k, v) in o {
                let named = if path.is_empty() { k.clone() } else { format!("{path}.{k}") };
                let any = format!("{path}.*");
                let known = |p: &str| MAY.iter().any(|m| *m == p || m.starts_with(&format!("{p}.")) || m.starts_with(&format!("{p}[")));
                leaves(if !known(&named) && known(&any) { &any } else { &named }, v, out)
            }
        }
        Value::Array(l) => l.iter().for_each(|v| leaves(&format!("{path}[]"), v, out)),
        v => out.push((path.into(), v.clone())),
    }
}
#[track_caller]
fn clean(text: &str) {
    for s in SECRETS {
        assert!(!text.contains(s), "'{s}' came out:\n{}", text.lines().filter(|l| l.contains(s)).collect::<Vec<_>>().join("\n"));
    }
    for s in ["/Users", "/Volumes", "/private", "/var/", "file://", "~/"] {
        assert!(!text.contains(s), "{s}");
    }
    // who and where this is
    let home = home_dir();
    for s in [sys::host_name(), home.to_string_lossy().into_owned(), format!("/{}", file_name(&home.to_string_lossy())), sys::boot_id()] {
        assert!(s.len() < 3 || !text.contains(&s), "{s}");
    }
}

#[test]
fn the_list_is_the_list() {
    let code: Vec<&str> = ALLOWED.iter().map(|a| a.0).collect();
    assert_eq!(code, MAY, "what may be told is written down twice, on purpose");
    assert!(MAY.iter().all(|m| SECTIONS.iter().any(|s| m.starts_with(s))));
}
#[test]
fn nothing_of_the_person_is_in_the_bundle() {
    let home = Home::new();
    let app = app(home.path());
    let b = bundle(&app);
    let text = b.file(&[]).unwrap();
    clean(&text);
    let v: Value = serde_json::from_str(&text).unwrap();
    let mut all = vec![];
    leaves("", &v, &mut all);
    let mut seen = std::collections::BTreeSet::new();
    for (path, v) in &all {
        if ["pounce_diagnostics", "made"].contains(&path.as_str()) {
            continue;
        }
        assert!(MAY.contains(&path.as_str()), "{path} = {v} is not on the list");
        seen.insert(path.clone());
        // no path of a disk: what has a slash is a place in the source, or a text of the program in the log
        if let Some(s) = v.as_str().filter(|s| s.contains('/') && path != "log[]") {
            let at = s.rsplit(" @ ").next().unwrap();
            assert_eq!(diag::source(at).as_deref(), Some(at), "{path}: {s}");
        }
    }
    // and it says something
    for p in [
        "app.version",
        "system.macos",
        "system.gpu",
        "settings.*",
        "project.clips",
        "project.codecs.*",
        "performance.timings_ms.*.mean",
        "reports[].frames[]",
        "reports[].exception",
        "reports[].what",
        "log[]",
    ] {
        assert!(seen.contains(p) || p.starts_with("performance"), "{p} is missing: {text}");
    }
    assert_eq!(v["settings"], json!({"autosave": true, "cache_gb": 250.0, "language": "zh"}));
    assert_eq!(v["project"]["codecs"], json!({"hevc": 1, "prores": 1, "other": 1}));
    assert_eq!((&v["project"]["timelines"], &v["project"]["media"], &v["project"]["clips"]), (&json!(1), &json!(3), &json!(1)));
    let log: Vec<&str> = v["log"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    for l in
        ["WRN [files] cannot save …: … (error 13)", "WRN [edit] place: …", "ERR [media] … is damaged at 1200 ms", "INF [files] opened …"]
    {
        assert!(log.iter().any(|x| x.ends_with(l)), "{l}: {log:#?}");
    }
    let crash = v["reports"].as_array().unwrap().iter().find(|r| r["kind"] == "crash").unwrap();
    assert_eq!(
        (crash["exception"].as_str(), crash["signal"].as_str(), crash["thread"].as_str(), crash["macos"].as_str()),
        (Some("EXC_BAD_ACCESS"), Some("SIGSEGV"), Some("pounce.render"), Some("27.0.1"))
    );
    assert_eq!(
        crash["frames"],
        json!(["pounce pn_render::draw + 12", "libobjc.A.dylib objc_msgSend + 8", "other + 300", "pounce + 400", "other + 500"])
    );
    assert_eq!(v["reports"].as_array().unwrap().iter().filter(|r| r["kind"] == "fault").count(), 3, "{text}");
}
/// Whatever the system, another version or somebody puts into a file that is read.
#[test]
fn files_that_are_read_are_not_trusted() {
    let home = Home::new();
    let dir = home.path().join("DiagnosticReports");
    std::fs::create_dir_all(&dir).unwrap();
    let app = App::new(Engine::new());
    fn texts(v: &mut Value, n: &mut usize, at: usize) {
        match v {
            Value::Object(o) => o.values_mut().for_each(|v| texts(v, n, at)),
            Value::Array(l) => l.iter_mut().for_each(|v| texts(v, n, at)),
            Value::String(s) => {
                if *n == at {
                    *s = format!("{s} Anna /Users/annamueller")
                }
                *n += 1;
            }
            _ => {}
        }
    }
    let (head, body) = ips()
        .split_once('\n')
        .map(|(a, b)| (serde_json::from_str::<Value>(a).unwrap(), serde_json::from_str::<Value>(b).unwrap()))
        .unwrap();
    // of the crash reports: every text in turn, and all of them
    for at in 0..60 {
        let (mut h, mut b, mut n) = (head.clone(), body.clone(), 0);
        texts(&mut h, &mut n, at);
        texts(&mut b, &mut n, at);
        std::fs::write(dir.join("pounce-x.ips"), format!("{h}\n{b}")).unwrap();
        clean(&serde_json::to_string(&reports().iter().map(|r| &r.value).collect::<Vec<_>>()).unwrap());
    }
    for bad in ["", "\n", "{}\n{}", "[]\n[]", "{\"timestamp\": 5}\n{}", "{\"timestamp\": \"Anna\"}\n{\"threads\": {}}"] {
        std::fs::write(dir.join("pounce-x.ips"), bad).unwrap();
        assert!(reports().is_empty(), "{bad}: {:?}", reports());
    }
    // of Pounce's own reports
    let own = diag::report_dir();
    std::fs::create_dir_all(&own).unwrap();
    std::fs::write(own.join("1-000.fault"), "pounce Anna\nwhen 2026-11-26 08:30:00\nthread Anna\nwhat /Users/annamueller/Hochzeit\nat /Users/annamueller/x.rs:3\nframe /Users/annamueller\nframe Anna @ /Users/annamueller:1\nmore Anna\n").unwrap();
    let b = bundle(&app).file(&["reports".into()]).unwrap();
    for s in ["/Users", "Hochzeit", "annamueller"] {
        assert!(!b.contains(s), "{b}");
    }
}
#[test]
fn what_is_saved_is_what_was_read() {
    let home = Home::new();
    let app = app(home.path());
    let l = call(&app, json!({"op": "list"})).unwrap();
    assert_eq!(l["sections"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap()).collect::<Vec<_>>(), SECTIONS);
    let id = l["bundle"].as_str().unwrap();
    let mut read = Map::new();
    for s in SECTIONS {
        read.insert(s.into(), call(&app, json!({"op": "get", "section": s, "bundle": id})).unwrap()["content"].clone());
    }
    // a recording that is really there, and one that is not
    let media = home.path().join("Recordings");
    std::fs::create_dir_all(&media).unwrap();
    let film = media.join("DSC_7731.MOV");
    std::fs::write(&film, FILM).unwrap();
    app.engine
        .doc
        .edit("relink", "", |p| {
            let id = p.media.values().find(|m| m.name == "DSC_7731.MOV").unwrap().id;
            let m = p.media.get_mut(&id).unwrap();
            (std::sync::Arc::make_mut(m).path, std::sync::Arc::make_mut(m).offline) = (film.to_string_lossy().into_owned(), false);
            Ok(())
        })
        .unwrap();
    let with_film = call(&app, json!({"op": "list"})).unwrap()["bundle"].as_str().unwrap().to_string();
    // something happens in between
    logw!("files", "cannot save {}: {}", "/Users/annamueller/x", "os error 28");
    let dir = std::env::temp_dir().join(format!("pn-diagnostics-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let f: PathBuf = dir.join("diagnostics.json");
    call(&app, json!({"op": "save", "path": f, "bundle": id})).unwrap();
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
    assert_eq!(v["made"], l["made"]);
    v.as_object_mut().unwrap().retain(|k, _| SECTIONS.contains(&k.as_str()));
    assert_eq!(v, Value::Object(read), "the file holds what was read and nothing else");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    // no picture and no sound: none of the bytes of the recording in any writing, and no file of it beside the bundle
    let h = dir.join("with_film.json");
    call(&app, json!({"op": "save", "path": h, "bundle": with_film})).unwrap();
    let text = std::fs::read_to_string(&h).unwrap();
    clean(&text);
    let hex: String = FILM.iter().map(|b| format!("{b:02x}")).collect();
    let list = serde_json::to_string(FILM).unwrap();
    let tight: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    for (how, s) in [
        ("text", String::from_utf8_lossy(FILM).into_owned()),
        ("base64", BASE64.into()),
        ("hex", hex),
        ("bytes", list.trim_matches(['[', ']']).into()),
    ] {
        assert!(!tight.contains(&s), "the recording is in the bundle as {how}");
    }
    let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    files.sort();
    assert_eq!(files, ["diagnostics.json", "with_film.json"], "no media beside it");
    // only what is wanted
    let g = dir.join("some.json");
    call(&app, json!({"op": "save", "path": g, "sections": ["app", "log"]})).unwrap();
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&g).unwrap()).unwrap();
    assert_eq!(v.as_object().unwrap().keys().collect::<Vec<_>>(), ["pounce_diagnostics", "made", "app", "log"]);
    for (a, why) in [
        (json!({"op": "save", "path": f}), "exists"),
        (json!({"op": "save", "path": dir.join("x.mov")}), "ends in"),
        (json!({"op": "save", "path": dir.join("y.json"), "sections": ["media"]}), "no section"),
        (json!({"op": "save", "path": dir.join("y.json"), "bundle": "nope"}), "no bundle"),
        (json!({"op": "get"}), "report or a section"),
        (json!({"op": "get", "report": "nope"}), "no report"),
    ] {
        let e = format!("{:#}", call(&app, a.clone()).unwrap_err());
        assert!(e.contains(why), "{a}: {e}");
    }
    // a report, also by itself
    let r = l["reports"].as_array().unwrap();
    assert!(r.len() == 5 && r.iter().any(|r| r["kind"] == "crash" && r["what"] == "EXC_BAD_ACCESS · SIGSEGV"), "{l}");
    for r in r {
        let x = call(&app, json!({"op": "get", "report": r["id"]})).unwrap();
        clean(&x["content"].to_string());
    }
    let o = app.call(&Ctx::none(), "app_info", json!({"topic": "diagnostics"})).unwrap().json;
    assert!(o["sections"].as_array().unwrap().len() == 7 && o["reports"].as_array().unwrap().len() == 5);
    clean(&o.to_string());
    clean(&l.to_string());
    let _: Arc<Bundle> = bundle(&app);
    let _ = std::fs::remove_dir_all(dir);
}
