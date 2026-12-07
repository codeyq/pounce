//! Sentences of the B items of the core that nothing asserted: what a project says about itself, what projects begin with, what is kept beside them, and
//! what goes along with them.
mod common;
use common::*;
use pn_base::*;
use pn_engine::Engine;
use pn_commands::{App, Ctx};
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// What new projects begin with is one for this process.
static NEW: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
/// What `project_settings`, `color_manage`, `media_location` and `variables` read of the project, without its name and notes and what is open.
fn settings(k: &Kit) -> Value {
    let mut s = k.ok("project_settings", json!({"op": "get"}));
    // (how a project is decoded while it plays is of this Mac, not of the project)
    for x in ["name", "notes", "timeline", "decode"] {
        s.as_object_mut().unwrap().remove(x);
    }
    let f = k.ok("media_location", json!({"op": "get"}))["folders"].clone();
    let f: BTreeMap<String, Value> = f.as_object().unwrap().iter().map(|(n, x)| (n.clone(), x["folder"].clone())).collect();
    json!({"settings": s, "color": k.ok("color_manage", json!({"op": "get"})), "folders": f, "words": k.ok("variables", json!({"op": "list"}))["own"]})
}
/// Settings of every kind, all others than a new project has.
fn set(k: &Kit, other: bool) {
    let pick = |a: Value, b: Value| if other { b } else { a };
    k.ok("project_settings", json!({"op": "set", "values": {
        "rate": pick(json!("59.94"), json!("24")), "size": pick(json!([2048, 858]), json!([1080, 1350])), "pixel_aspect": pick(json!("4:3"), json!("1:1")), "sample_rate": pick(json!(96000), json!(44100)), "scaling": pick(json!("fill"), json!("stretch")),
        "monitoring": pick(json!({"loudness_lufs": -23, "true_peak": -2}), json!({"loudness_lufs": -27, "true_peak": -3})),
        "lut_dirs": pick(json!([k.dir.join("LUTs")]), json!([]))}}));
    k.ok("color_manage", json!({"op": "set", "values": pick(json!({"working": "acescct", "output": "pq", "peak_nits": 600, "paper_white": 180, "drt": "filmic"}), json!({"working": "davinci-intermediate", "output": "hlg", "drt": "aces"}))}));
    k.ok("color_manage", json!({"op": "rule_set", "match": pick(json!("model:Z f"), json!("model:FX3")), "mode": "managed"}));
    k.ok("media_location", json!({"op": "set", "values": pick(json!({"media": "Media", "proxies": "/tmp/pn-proxies", "stills": "Stills", "renders": "Out"}), json!({"media": "", "proxies": "P", "stills": "", "renders": "R"}))}));
    k.ok("variables", json!({"op": "set", "name": pick(json!("client"), json!("director")), "value": pick(json!("ACME"), json!("Ng"))}));
}
/// (core-project-settings) Every key that is set is there after the project was saved and opened again, also what the meters aim at; what cannot be is
/// refused and changes nothing.
#[test]
fn settings_are_there_after_saving_and_opening() {
    let _one = NEW.lock();
    let k = plain("settings");
    set(&k, false);
    k.ok("project_settings", json!({"op": "set", "values": {"name": "Feature", "notes": "first day\nrain"}}));
    let all = |k: &Kit| (settings(k), k.ok("project_settings", json!({"op": "get"}))["notes"].clone());
    let was = all(&k);
    assert_eq!((was.0["settings"]["monitoring"]["loudness_lufs"].as_f64(), was.0["settings"]["monitoring"]["true_peak"].as_f64()), (Some(-23.0), Some(-2.0)), "{}", was.0);
    let f = k.dir.join("p.pounce");
    k.ok("project", json!({"op": "save_as", "path": f}));
    // another process has nothing of it but the file
    let n = plain("settings-again");
    assert_ne!(all(&n).0["settings"], was.0["settings"]);
    n.ok("project", json!({"op": "open", "path": f, "discard": true}));
    assert_eq!(all(&n), was);
    // a new timeline begins with them
    n.ok("timeline", json!({"op": "create", "name": "next"}));
    let q = n.p().active().unwrap().clone();
    assert_eq!((q.rate, q.stored(), q.pixel_aspect(), q.sample_rate), (FrameRate::new(60000, 1001), (2048, 858), (4, 3), 96000));
    for v in [json!({"monitoring": {"loudness_lufs": "loud"}}), json!({"monitoring": {"brightness": 1}}), json!({"rate": "fast"}), json!({"size": [0, 0]}), json!({"lut_dirs": "x"}), json!({"notes": 1})] {
        let before = n.p();
        n.no("project_settings", json!({"op": "set", "values": v}));
        assert!(*before == *n.p(), "{v} left something behind");
    }
}
/// (core-project-presets) A preset gives back every setting that was stored: applied over other ones, through a file, and for a new project as the default.
#[test]
fn a_preset_gives_every_setting_back() {
    let _one = NEW.lock();
    let k = plain("presets");
    let n = format!("B{}", std::process::id());
    set(&k, false);
    let stored = settings(&k);
    k.ok("project_template", json!({"op": "preset_save", "name": n}));
    let other = |k: &Kit| {
        k.ok("color_manage", json!({"op": "rule_remove", "match": "model:Z f"}));
        k.ok("variables", json!({"op": "set", "name": "client", "value": ""}));
        set(k, true);
        let now = settings(k);
        for x in ["settings", "color", "folders", "words"] {
            assert_ne!(now[x], stored[x], "{x}");
        }
        // every one of them
        for (a, v) in stored["settings"].as_object().unwrap() {
            assert!(now["settings"][a] != *v, "{a} is the same in both");
        }
    };
    other(&k);
    let notes = k.ok("project_settings", json!({"op": "get"}))["notes"].clone();
    k.ok("project_template", json!({"op": "preset_apply", "name": n}));
    assert_eq!(settings(&k), stored);
    assert_eq!(k.ok("project_settings", json!({"op": "get"}))["notes"], notes, "notes are the project's own");
    // one step
    k.ok("history", json!({"op": "undo"}));
    assert_ne!(settings(&k), stored);
    // out, gone, and in again
    let f = k.dir.join("mine.json");
    k.ok("project_template", json!({"op": "preset_export", "name": n, "path": f}));
    k.ok("project_template", json!({"op": "preset_remove", "name": n}));
    assert!(k.no("project_template", json!({"op": "preset_apply", "name": n})).contains(&n));
    k.ok("project_template", json!({"op": "preset_import", "path": f, "name": n}));
    k.ok("project_template", json!({"op": "preset_apply", "name": n}));
    assert_eq!(settings(&k), stored);
    // what a new project begins with, and no longer
    k.ok("project_template", json!({"op": "preset_default", "name": n}));
    k.ok("project", json!({"op": "new", "name": "Next", "discard": true}));
    assert_eq!(settings(&k), stored);
    // also the one that a start begins with
    assert_eq!(settings(&empty("b-first")), stored);
    k.ok("project_template", json!({"op": "preset_default", "name": ""}));
    k.ok("project", json!({"op": "new", "name": "After", "discard": true}));
    assert_ne!(settings(&k), stored);
    k.ok("project_template", json!({"op": "preset_remove", "name": n}));
}
fn plain(name: &str) -> Kit {
    let k = empty(&format!("b-{name}"));
    k.ok("project", json!({"op": "new", "name": "Plain", "rate": "25", "size": [320, 180], "discard": true}));
    k
}
/// The same project, one after the other: ids, names and times of both aside.
fn file(p: &Project) -> Value {
    serde_json::from_str(&pn_model::serialize::project_bytes(p, None).unwrap()).unwrap()
}
/// (core-templates) A project from a template is the template: bins, timelines, tracks with their mixer, rules, words, jobs and what renders are set to,
/// without the identity; made from a project it has all of it but media and what was cut from them. Also after the way through a file.
#[test]
fn a_project_from_a_template_is_the_template() {
    let _one = NEW.lock();
    let k = plain("templates");
    set(&k, false);
    let bin = |name: &str, q: Value| { let mut a = json!({"op": "bin_create", "name": name}); if !q.is_null() { a["query"] = q } k.ok("media_set", a) };
    bin("Music", Value::Null);
    bin("Best", json!("rating:>=4"));
    for (n, r) in [("Main", "25"), ("Shorts", "50")] {
        k.ok("timeline", json!({"op": "create", "name": n, "rate": r, "size": [320, 180]}));
        k.ok("track", json!({"op": "add", "kind": "audio", "name": format!("Voice {n}")}));
        k.ok("param_set", json!({"target": "track:A1", "values": {"volume": -6}}));
        k.ok("marker", json!({"op": "add", "at": "2s", "name": format!("act two of {n}")}));
        k.ok("place", json!({"source": {"kind": "title", "preset": "basic", "duration": "2"}, "at": 0, "mode": "on_top"}));
    }
    // what renders are set to, and two that are prepared
    k.ok("param_set", json!({"target": "job:0", "values": {"file_name": "{project}-{timeline}"}}));
    for (n, fmt) in [("a", "pcm16"), ("b", "pcm24")] {
        k.ok("render", json!({"op": "add", "start": false, "path": k.dir.join(format!("{n}.wav")), "name": format!("Sound {n}"), "settings": {"kind": "audio_only", "audio": fmt}}));
    }
    let was = k.p();
    for clips in [false, true] {
        let t = format!("BT{}{clips}", std::process::id());
        k.ok("project_template", json!({"op": "save", "name": t, "clips": clips}));
        let kept = support_dir().join("Templates").join(format!("{t}.pounce"));
        let model = pn_model::serialize::load_project(&kept).unwrap();
        // it is the project, without its identity, media and clips (of which titles stay when that is asked for)
        let mut want = Project::clone(&was);
        (want.name, want.uuid, want.path) = (model.name.clone(), model.uuid.clone(), model.path.clone());
        want.default_chosen = true;
        if !clips {
            let ids: Vec<Id> = want.sequences.keys().copied().collect();
            for id in ids {
                want.seq_mut(id).unwrap().tracks_mut().for_each(|t| std::sync::Arc::make_mut(t).clips.clear());
            }
        }
        want.queue.iter_mut().zip(&model.queue).for_each(|(w, m)| { w.params.set_text("location", m.params.text("location")); assert_eq!((&w.name, &w.params), (&m.name, &m.params)) });
        let same = |a: &Value, b: &Value| -> Vec<String> {
            let mut out = vec![];
            for k in a.as_object().unwrap().keys().chain(b.as_object().unwrap().keys()) {
                    // (a template has no identity, no place and no folders of this Mac; jobs are compared by themselves)
                if !["uuid", "origins", "name", "places", "queue", "saved_at", "lut_dirs", "folders"].contains(&k.as_str()) && a[k] != b[k] {
                    out.push(format!("{k}: {} | {}", a[k], b[k]))
                }
            }
            out
        };
        let d = same(&file(&model), &file(&want));
        assert!(d.is_empty(), "the template: {}", d.join("\n"));
        assert_eq!(model.queue.len(), 2);
        assert_eq!(model.draft.params.text("file_name"), "{project}-{timeline}");
        // a project from it, twice, and from one that went through a file
        let out = k.dir.join(format!("{clips}.pounce"));
        k.ok("project_template", json!({"op": "export", "template": t, "path": out}));
        let again = format!("{t}b");
        k.ok("project_template", json!({"op": "import", "path": out, "name": again}));
        let mut seen = vec![was.uuid.clone(), model.uuid.clone()];
        for from in [&t, &t, &again] {
            k.ok("project_template", json!({"op": "new", "template": from, "name": "Next", "discard": true}));
            let p = k.p();
            assert!(p.name == "Next" && !seen.contains(&p.uuid) && !p.uuid.is_empty(), "an identity of its own");
            seen.push(p.uuid.clone());
            let d = same(&file(&p), &file(&model));
            assert!(d.is_empty(), "{from}: {}", d.join("\n"));
            // (who made the project has a part in all that is in it: `by_ai`)
            let jobs = |q: &[RenderJob]| q.iter().map(|j| RenderJob { by_ai: Default::default(), ..j.clone() }).collect::<Vec<_>>();
            assert_eq!(jobs(&p.queue), jobs(&model.queue), "{from}: jobs");
            // nothing is left to undo, and nothing of it is bound to the template
            assert!(!k.app.engine.doc.undo());
        }
        for x in [&t, &again] {
            k.ok("project_template", json!({"op": "remove", "template": x}));
        }
        k.app.engine.doc.reset(Project::clone(&was));
    }
}
/// Two states are the same when every value is, with another id for an id, the same one everywhere.
fn same(a: &Value, b: &Value, ids: &mut BTreeMap<u64, u64>, at: &str, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                let here = format!("{at}.{k}");
                if ["id", "link"].contains(&k.as_str())
                    && let (Some(i), Some(j)) = (x.get(k).and_then(Value::as_u64), y.get(k).and_then(Value::as_u64))
                    && *ids.entry(i).or_insert(j) == j
                {
                    continue;
                }
                same(x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null), ids, &here, out)
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().for_each(|(i, (x, y))| same(x, y, ids, &format!("{at}[{i}]"), out)),
        _ => {
            let mapped = a.as_u64().zip(b.as_u64()).is_some_and(|(i, j)| ids.get(&i) == Some(&j));
            if a != b && !mapped {
                out.push(format!("{at}: {a} | {b}"))
            }
        }
    }
}
/// (core-timeline-backups) What comes back is the timeline that was kept, all of it (clips, links, grades with their nodes, effects, keyframes, transitions,
/// markers, tracks, the mixer); the one that is there and every other stay as they are. Copies are made by themselves when the project is saved, of what
/// changed and not more often than every ten minutes, also without a window; the newest 40 stay, whatever becomes of the copies of the file.
#[test]
fn a_kept_timeline_comes_back_whole() {
    let k = plain("timelines");
    k.ok("timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [320, 180]}));
    let put = |g: &str| k.ok("place", json!({"source": {"kind": "generator", "generator": g, "duration": "2"}, "mode": "append"}))["video"][0].clone();
    let clips = [put("solid"), put("smpte_bars"), put("solid")];
    k.ok("place", json!({"source": {"kind": "title", "preset": "basic", "duration": "3"}, "at": "0.5", "mode": "on_top"}));
    k.ok("track", json!({"op": "add", "kind": "audio", "name": "Voice"}));
    k.ok("param_set", json!({"target": "track:A1", "values": {"volume": -7.5}}));
    k.ok("transition", json!({"op": "set", "clips": [clips[1]], "edge": "head", "type": "cross_dissolve", "dur": "10f"}));
    for (at, v) in [(0, 100), (1, 20)] {
        k.ok("keyframe", json!({"op": "add", "target": clips[0], "param": "opacity", "at": at, "value": v, "interp": "bezier"}));
    }
    k.ok("fx", json!({"op": "add", "clips": [clips[1]], "type": "gaussian_blur"}));
    k.ok("grade_node", json!({"op": "add", "clip": clips[0], "kind": "corrector"}));
    k.ok("grade_node", json!({"op": "window_add", "clip": clips[0], "shape": "circle"}));
    k.ok("grade", json!({"op": "cdl_set", "clip": clips[1], "slope": [1.1, 1, 0.9]}));
    k.ok("marker", json!({"op": "add", "at": "2s", "name": "act two", "note": "rain"}));
    k.ok("edit", json!({"op": "unlink", "clips": [clips[2]]}));
    k.ok("project", json!({"op": "save_as", "path": k.dir.join("p.pounce")}));
    let s = k.p().active_sequence;
    let was = k.p().seq(s).unwrap().clone();
    // saved by a command, kept by itself
    let list = |k: &Kit| k.ok("timeline_backup", json!({"op": "list"}))["backups"].as_array().unwrap().clone();
    assert_eq!(list(&k).len(), 1, "kept when it was saved");
    // within ten minutes not again, after them it is, once
    let age = |k: &Kit, secs: u64| {
        for b in list(k).iter().rev() {
            let f = PathBuf::from(b["path"].as_str().unwrap());
            let at: u64 = f.file_stem().unwrap().to_str().unwrap().parse().unwrap();
            std::fs::rename(&f, f.with_file_name(format!("{}.pounce", at - secs))).unwrap();
        }
    };
    k.ok("edit", json!({"op": "delete", "clips": [clips[2]]}));
    for (older, want) in [(0, 1), (590, 1), (11, 2), (700, 2)] {
        if older > 0 {
            age(&k, older);
        }
        if older < 700 {
            k.ok("marker", json!({"op": "add", "at": "1s", "name": format!("m{older}")}));
        } else {
            // nothing changed in it since it was kept, but elsewhere
            k.ok("media_set", json!({"op": "bin_create", "name": "Music"}));
            k.ok("variables", json!({"op": "set", "name": "client", "value": "ACME"}));
        }
        k.ok("project", json!({"op": "save"}));
        assert_eq!(list(&k).len(), want, "{older} seconds");
    }
    // the first one, whole, beside the one that is there
    k.ok("timeline", json!({"op": "create", "name": "Other", "rate": "50"}));
    let (now, other) = (k.p().seq(s).unwrap().clone(), k.p().active().unwrap().clone());
    let first = list(&k).last().unwrap()["path"].clone();
    let r = k.ok("timeline_backup", json!({"op": "restore", "path": first}));
    let id: Id = r["timeline"].as_str().unwrap().trim_start_matches("timeline:").parse().unwrap();
    let p = k.p();
    assert!(p.seq(s).unwrap() == &now && p.seq(other.id).unwrap() == &other, "what is there is as it was");
    let (mut a, mut b) = (serde_json::to_value(&*was).unwrap(), serde_json::to_value(&**p.seq(id).unwrap()).unwrap());
    for x in [&mut a, &mut b] {
        x.as_object_mut().unwrap().remove("name");
    }
    let (mut ids, mut out) = (BTreeMap::new(), vec![]);
    same(&a, &b, &mut ids, "", &mut out);
    assert!(out.is_empty(), "{}", out.join("\n"));
    assert!(ids.len() >= 12 && ids.iter().all(|(i, j)| i != j), "it has ids of its own: {ids:?}");
    assert!(a.to_string().contains("gaussian_blur") && a.to_string().contains("act two") && a.to_string().contains("bezier"), "{a}");
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    // what is kept is the timeline's, not the file's: the copies of the file go and it stays
    let hidden: Vec<PathBuf> = std::fs::read_dir(&k.dir).unwrap().flatten().map(|e| e.path()).filter(|f| f.is_dir()).collect();
    hidden.iter().for_each(|d| std::fs::remove_dir_all(d).unwrap());
    assert_eq!(list(&k).iter().filter(|b| b["timeline"] == json!(format!("timeline:{s}"))).count(), 2);
    k.ok("timeline_backup", json!({"op": "restore", "path": first}));
    // the newest 40
    for i in 0..45 {
        k.ok("marker", json!({"op": "add", "at": "1s", "name": format!("n{i}"), "timeline": format!("timeline:{s}")}));
        k.ok("timeline_backup", json!({"op": "keep", "timeline": format!("timeline:{s}")}));
    }
    let l: Vec<Value> = k.ok("timeline_backup", json!({"op": "list", "timeline": format!("timeline:{s}")}))["backups"].as_array().unwrap().clone();
    assert!(l.len() == 40 && !l.iter().any(|b| b["path"] == first), "{}", l.len());
    let newest = pn_model::serialize::load_project(Path::new(l[0]["path"].as_str().unwrap())).unwrap();
    assert!(newest.active().unwrap().markers.iter().any(|m| m.name == "n44"));
}
/// (core-libraries) What is moved or copied from library to library is the same project, by its hash, of which a copy has an identity of its own (where the
/// media are is said anew, from the new place); what is there already is not written over. A library with damage says which project, and what is wrong with each.
#[test]
fn projects_are_the_same_in_another_library() {
    let k = plain("libraries");
    k.app.allow("move").unwrap();
    let dirs = ["One", "Two", "Three"].map(|n| k.dir.join(n));
    let names = [1, 2, 3].map(|i| format!("BL{i}{}", std::process::id()));
    for (d, n) in dirs.iter().zip(&names) {
        std::fs::create_dir_all(d.join("2026")).unwrap();
        k.ok("project_manager", json!({"op": "library_add", "path": d, "name": n}));
    }
    k.ok("timeline", json!({"op": "create", "name": "Main", "rate": "25"}));
    k.ok("place", json!({"source": {"kind": "title", "preset": "basic", "duration": "2"}, "mode": "append"}));
    k.ok("project_settings", json!({"op": "set", "values": {"name": "Film", "notes": "Ünïcode 文字\nand lines"}}));
    k.ok("snapshot", json!({"op": "add", "name": "first"}));
    let at = dirs[0].join("2026/Film.pounce");
    k.ok("project", json!({"op": "save_copy", "path": at}));
    let bytes = std::fs::read(&at).unwrap();
    // of everything that a project is, with its identity and without it
    let hash = |f: &Path, identity: bool| {
        let mut v = file(&serialize::load_project(f).unwrap_or_else(|e| panic!("{}: {e:#}", f.display())));
        v.as_object_mut().unwrap().remove("places");
        if !identity {
            v.as_object_mut().unwrap().remove("uuid");
            v.as_object_mut().unwrap().remove("origins");
        }
        hash64(v.to_string().as_bytes(), 0)
    };
    let (whole, h) = (hash(&at, true), hash(&at, false));
    k.ok("project_manager", json!({"op": "copy", "path": at, "to": names[1]}));
    let b = dirs[1].join("Film.pounce");
    assert!(hash(&b, false) == h && hash(&b, true) != whole && hash(&at, true) == whole, "copied: the same, with an identity of its own");
    let copied = hash(&b, true);
    k.ok("project_manager", json!({"op": "move", "path": b, "to": names[2]}));
    let c = dirs[2].join("Film.pounce");
    assert!(hash(&c, true) == copied && !b.exists(), "moved");
    k.ok("project_manager", json!({"op": "move", "path": c, "to": dirs[1].join("2026")}));
    let d = dirs[1].join("2026/Film.pounce");
    assert!(hash(&d, true) == copied && !c.exists(), "into a folder of a library");
    // over another one: refused, both are what they were
    std::fs::write(dirs[0].join("Other.pounce"), &bytes[..bytes.len() - 1]).unwrap();
    std::fs::copy(&d, dirs[1].join("Other.pounce")).unwrap();
    for op in ["move", "copy"] {
        k.no("project_manager", json!({"op": op, "path": dirs[0].join("Other.pounce"), "to": names[1]}));
        assert!(std::fs::read(dirs[0].join("Other.pounce")).unwrap().len() == bytes.len() - 1 && hash(&dirs[1].join("Other.pounce"), true) == copied, "{op}");
    }
    let check = |n: &str| k.ok("project_manager", json!({"op": "library_check", "library": n}));
    assert_eq!((check(&names[1])["sound"].as_u64(), check(&names[1])["damaged"].as_array().map(Vec::len)), (Some(2), Some(0)), "{}", check(&names[1]));
    // damage of every kind, named by project and by what it is
    let text = String::from_utf8(bytes.clone()).unwrap();
    let bad: [(&str, Vec<u8>, &[&str]); 5] = [
        ("cut off", bytes[..bytes.len() / 2].to_vec(), &["line", "column"]),
        ("empty", vec![], &["empty", "EOF"]),
        ("no project", b"{\"format\": \"other\", \"version\": 1}".to_vec(), &["Pounce", "project"]),
        ("from the future", text.replacen("\"version\":1", "\"version\":999", 1).replacen("\"version\": 1", "\"version\": 999", 1).into_bytes(), &["999", "newer"]),
        ("bytes", [&bytes[..200], &[0xff, 0xfe, 0x00], &bytes[203..]].concat(), &["UTF-8", "utf-8", "line", "character"]),
    ];
    for (n, b, _) in &bad {
        std::fs::write(dirs[2].join(format!("{n}.pounce")), b).unwrap();
    }
    std::fs::copy(&d, dirs[2].join("sound.pounce")).unwrap();
    let o = check(&names[2]);
    assert_eq!((o["sound"].as_u64(), o["damaged"].as_array().unwrap().len()), (Some(1), bad.len()), "{o}");
    for (n, _, says) in &bad {
        let e = o["damaged"].as_array().unwrap().iter().find(|x| x["path"].as_str().unwrap().ends_with(&format!("/{n}.pounce"))).unwrap_or_else(|| panic!("{n}: {o}"));
        let why = e["problems"][0].as_str().unwrap_or_default();
        assert!(says.iter().any(|s| why.contains(s)), "{n}: {e}");
    }
    for n in &names {
        k.ok("project_manager", json!({"op": "library_remove", "name": n}));
    }
}
/// (core-archive) What is asked for goes along and nothing else, and what stays behind is named: proxies alone, originals and proxies, without LUTs, stills
/// or the files beside recordings; only what is used. What was taken along is restored and linked, and shows the same pictures.
#[test]
fn an_archive_takes_what_is_asked_for() {
    let Some(k) = film("b-archive") else { return };
    let ids: Vec<Id> = k.p().media.keys().copied().collect();
    // proxies that are the other movie: what is seen says which one it is
    let proxies: Vec<PathBuf> = [movie2().unwrap(), movie().unwrap()].iter().enumerate().map(|(i, f)| { let to = k.dir.join(format!("proxy{i}.{}", f.extension().unwrap().to_string_lossy())); std::fs::copy(f, &to).unwrap(); to }).collect();
    k.app.engine.doc.edit("proxies", "", |p| { for (i, id) in ids.iter().enumerate() { p.media_mut(*id)?.proxy_path = proxies[i].to_string_lossy().into_owned(); } Ok(()) }).unwrap();
    // one that no timeline uses
    let extra = k.dir.join("src/C001.mov");
    std::fs::copy(movie().unwrap(), &extra).unwrap();
    k.ok("media_import", json!({"paths": [extra]}));
    k.ok("project", json!({"op": "save"}));
    let before = k.pictures(&FRAMES);
    let kinds = |d: &Path| k.ok("project_package", json!({"op": "contents", "path": d}))["kinds"].clone();
    let n = |v: &Value, kind: &str| v[kind].as_u64().unwrap_or(0);
    let cases: [(&str, Value, [u64; 5], &[&str]); 7] = [
        ("all", json!({}), [3, 0, 1, 1, 1], &[]),
        ("proxies", json!({"media": "proxies"}), [0, 2, 1, 1, 0], &["A001.mov", "B001.mp4", "C001.mov"]),
        ("both", json!({"media": "both"}), [3, 2, 1, 1, 1], &[]),
        ("none", json!({"media": "none"}), [0, 0, 1, 1, 0], &["A001.mov", "B001.mp4", "C001.mov"]),
        ("no LUTs", json!({"luts": false}), [3, 0, 0, 1, 1], &["warm.cube"]),
        ("no stills", json!({"stills": false}), [3, 0, 1, 0, 1], &[]),
        ("used, without sidecars", json!({"used_only": true, "sidecars": false}), [2, 0, 1, 1, 0], &[]),
    ];
    for (name, args, want, left) in cases {
        let d = k.dir.join(name);
        let mut a = json!({"op": "archive", "path": d});
        a.as_object_mut().unwrap().extend(args.as_object().unwrap().clone());
        let w = k.ok("project_package", a);
        let c = kinds(&d);
        assert_eq!([n(&c, "media"), n(&c, "proxy"), n(&c, "lut"), n(&c, "picture"), n(&c, "sidecar")], want, "{name}: {c} {w}");
        let said: Vec<String> = w["left_out"].as_array().unwrap().iter().map(|l| l["what"].as_str().unwrap().to_string()).collect();
        assert!(left.iter().all(|l| said.iter().any(|s| s == l)), "{name}: {said:?}");
        // the list of contents holds: every file, with its checksum; and none beside it
        let v = k.ok("project_package", json!({"op": "verify", "path": d}));
        assert!(v["intact"] == true, "{name}: {v}");
        let m: Value = serde_json::from_slice(&std::fs::read(d.join("manifest.json")).unwrap()).unwrap();
        let mut files: Vec<PathBuf> = vec![];
        let mut dirs = vec![d.clone()];
        while let Some(x) = dirs.pop() {
            for e in std::fs::read_dir(&x).unwrap().flatten() {
                if e.path().is_dir() { dirs.push(e.path()) } else { files.push(e.path().strip_prefix(&d).unwrap().to_path_buf()) }
            }
        }
        let listed: Vec<&str> = m["files"].as_array().unwrap().iter().map(|f| f["path"].as_str().unwrap()).collect();
        assert!(files.iter().all(|f| f.to_str() == Some("manifest.json") || listed.contains(&f.to_str().unwrap())) && files.len() == listed.len() + 1, "{name}: {files:?} {listed:?}");
        // somewhere else, with the originals gone
        let e = empty(&format!("b-archive-{}", name.replace(' ', "-")));
        let there = e.dir.join("Film");
        for x in ["src", "proxy0.mp4", "proxy1.mov"] {
            std::fs::rename(k.dir.join(x), k.dir.join(format!("{x} away"))).unwrap();
        }
        e.ok("project_package", json!({"op": "restore", "path": d, "to": there}));
        let p = e.p();
        assert!(p.media.values().all(|m| m.offline == (want[0] == 0)), "{name}: {:?}", p.media.values().map(|m| m.offline).collect::<Vec<_>>());
        assert!(p.media.values().filter(|m| !m.proxy_path.is_empty()).all(|m| Path::new(&m.proxy_path).starts_with(&there) == (want[1] > 0)), "{name}");
        if want[0] > 0 && want[2] > 0 {
            assert!(e.pictures(&FRAMES) == before, "{name}: the pictures");
        } else if want[1] > 0 {
            // (the proxies are the other movie)
            let o = e.ok("project_package", json!({"op": "contents"}));
            assert!(!o.to_string().is_empty() && p.media.values().filter(|m| !m.proxy_path.is_empty()).all(|m| Path::new(&m.proxy_path).is_file()), "{name}");
        } else if want[0] > 0 {
            assert!(e.pictures(&FRAMES) != before, "{name}: without its LUT it looks otherwise");
        }
        for x in ["src", "proxy0.mp4", "proxy1.mov"] {
            std::fs::rename(k.dir.join(format!("{x} away")), k.dir.join(x)).unwrap();
        }
    }
}
/// (core-variables) One table of words, everywhere where words stand for something: what `variables` says of a clip, names that are given to many at once
/// (seen before they are given), titles, names of rendered files and texts that a render burns in. Words of the project and of a take are the same in all
/// of them; counters count on; what stands for nothing is named.
#[test]
fn words_say_the_same_everywhere() {
    use pn_engine::burnin::Marks;
    use pn_engine::export::ExportSettings;
    let k = plain("words");
    let r = FrameRate::new(25, 1);
    let ids: Vec<Id> = {
        let mut p = Project::clone(&k.p());
        let mut ids = vec![];
        for (n, scene, take, mood) in [("A001", "12", "3b", "calm"), ("A002", "12", "4", "wild"), ("B001", "", "", "")] {
            let mut m = MediaItem { name: format!("{n}.mov"), path: format!("/no/{n}.mov"), offline: true, ..Default::default() };
            m.info.video.push(VideoStream { rate: r, frames: 250, duration: r.from_frame(250), width: 320, height: 180, ..Default::default() });
            (m.info.duration, m.info.start_tc, m.info.tc_rate, m.info.reel) = (r.from_frame(250), Some(90_000), Some(r), n[..1].into());
            m.info.meta.insert("camera.model".into(), "NIKON Z f".into());
            for (k, v) in [("scene", scene), ("take", take), ("mood", mood)] {
                if !v.is_empty() {
                    m.fields.insert(k.into(), v.into());
                }
            }
            ids.push(p.add_media(m));
        }
        k.app.engine.doc.reset(p);
        ids
    };
    k.ok("timeline", json!({"op": "create", "name": "EP01/cut", "rate": "25", "size": [320, 180]}));
    let mut clips = vec![];
    for (i, m) in ids.iter().enumerate() {
        clips.push(k.ok("place", json!({"source": {"media": format!("media:{m}"), "in": "10f", "duration": "50f", "audio": false}, "mode": "append"}))["video"][0].clone());
        k.ok("edit", json!({"op": "rename", "clips": [clips[i]], "name": format!("shot {i}")}));
    }
    k.ok("variables", json!({"op": "set", "name": "client", "value": "ACME/Ng"}));
    let q = k.p().active().unwrap().clone();
    let burned = |text: &str, frame: i64| -> String {
        let m = Marks::of(&ExportSettings { burn_top: text.into(), ..Default::default() }, &k.p(), &q).unwrap();
        m.clips(&k.p(), &q, r.from_frame(frame), (320, 180), 900_000, 0)[0].gen_params.text("text").to_string()
    };
    let named = |text: &str, clip: usize| -> String {
        // (what is of a take is of the first one that is seen, and of each in a render of single clips)
        k.ok("param_set", json!({"target": "job:0", "values": {"file_name": text}}));
        let p = k.p();
        let mut j = pn_engine::job::draft(&p);
        j.params.set_text("file_name", text);
        // what is of the project is the same for every file, so that it names one
        if ["{client}", "{project}", "{timeline}"].iter().any(|w| text.contains(w)) {
            return pn_engine::naming::stem(&j, &p, &q);
        }
        let set = ExportSettings { mode: pn_engine::export::Mode::Individual, ..Default::default() };
        j.params.set_f(schemas::job(), "mode", 1.0).unwrap();
        let pattern = pn_engine::naming::stem(&j, &p, &q);
        pn_engine::export::individual::parts(&p, &q, (0, 150), &set, &pattern)[clip].name.clone()
    };
    // what each place writes into, and what a file name may not have
    let clean = |s: &str| s.replace('/', "_");
    let title = k.ok("title", json!({"op": "add", "text": "x", "at": 0, "dur": "2"}));
    let t = title["clip"].as_str().map(String::from).unwrap_or_else(|| format!("clip:{}", k.p().active().unwrap().video.last().unwrap().clips[0].id));
    for (word, want) in [
        ("{clip}", ["shot 0", "shot 1", "shot 2"]),
        ("{scene}", ["12", "12", ""]),
        ("{take}", ["3b", "4", ""]),
        ("{camera}", ["NIKON Z f"; 3]),
        ("{reel}", ["A", "A", "B"]),
        ("{mood}", ["calm", "wild", ""]),
        ("{client}", ["ACME/Ng"; 3]),
        ("{project}", ["Plain"; 3]),
        ("{timeline}", ["EP01/cut"; 3]),
    ] {
        for (i, w) in want.iter().enumerate() {
            let text = format!("[{word}]");
            let o = k.ok("variables", json!({"op": "expand", "template": text, "clips": [clips[i]]}));
            assert_eq!(o["texts"][0]["text"], json!(format!("[{w}]")), "{word} {i}: expand");
            assert_eq!(burned(&text, i as i64 * 50 + 20), format!("[{w}]"), "{word} {i}: burned in");
            // (two files of one name are told apart by a number)
            let (file, w0) = (named(&text, i), clean(&format!("[{w}]")));
            assert!(file == w0 || i > 0 && file == format!("{w0} {}", i + 1), "{word} {i}: file name {file}");
            // names, seen first
            let a = json!({"op": "rename", "clips": [clips[i]], "template": format!("n{text}")});
            let mut dry = a.clone();
            dry["dry_run"] = json!(true);
            let o = k.ok("variables", dry);
            assert!(o.to_string().contains(&format!("n[{w}]")), "{word} {i}: {o}");
            k.ok("variables", a);
            let id: Id = clips[i].as_str().unwrap()[5..].parse().unwrap();
            assert_eq!(k.p().active().unwrap().clip(id).unwrap().name, format!("n[{w}]"), "{word} {i}: name");
            k.ok("history", json!({"op": "undo"}));
        }
    }
    // titles say the clip that they are, of the timeline and the project
    k.ok("variables", json!({"op": "titles", "clips": [t], "template": "{project} {timeline} {client} {tc} {index:2}"}));
    let id: Id = t[5..].parse().unwrap();
    assert_eq!(k.p().active().unwrap().clip(id).unwrap().gen_params.text("text"), "Plain EP01/cut ACME/Ng 00:00:00:00 01");
    // times: where a clip begins, where a frame is
    for (i, at) in ["00:00:00:00", "00:00:02:00", "00:00:04:00"].iter().enumerate() {
        assert_eq!(k.ok("variables", json!({"op": "expand", "template": "{tc}", "clips": [clips[i]]}))["texts"][0]["text"], json!(at));
        assert_eq!(burned("{timecode} {source_timecode} {frame}", i as i64 * 50), format!("{at} 01:00:00:10 {}", i * 50));
    }
    let today = sys::local_time(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64);
    assert_eq!(burned("{date}", 0), today.split(' ').next().unwrap());
    assert_eq!(k.ok("variables", json!({"op": "expand", "template": "{date}"}))["texts"][0]["text"], json!(today.split(' ').next().unwrap().replace('-', "")));
    // of one file it is the first take that is seen
    let p = k.p();
    let mut j = pn_engine::job::draft(&p);
    j.params.set_text("file_name", "{scene}-{take}-{mood}-{camera}");
    assert_eq!(pn_engine::naming::stem(&j, &p, &q), "12-3b-calm-NIKON Z f");
    // counters: over many at once, from where it is said, over the clips of a render, and over jobs of one pattern
    k.ok("variables", json!({"op": "rename", "clips": ["track:V1"], "template": "c_{index:3}_{count}", "start": 9}));
    let names: Vec<String> = k.p().active().unwrap().video[0].clips.iter().map(|c| c.name.clone()).collect();
    assert_eq!(names, ["c_009_3", "c_010_3", "c_011_3"]);
    assert_eq!([named("f{n}", 0), named("f{n}", 2)], ["f001", "f003"]);
    let add = || { k.ok("render", json!({"op": "add", "start": false, "settings": {"kind": "audio_only", "audio": "pcm16"}, "values": {"location": k.dir, "file_name": "{timeline}-{counter}"}})); };
    add();
    add();
    let p = k.p();
    let stems: Vec<String> = p.queue.iter().map(|j| pn_engine::naming::stem(j, &p, p.active().unwrap())).collect();
    assert_eq!(stems, ["EP01_cut-001", "EP01_cut-002"]);
    // what stands for nothing is named in every place
    let e = k.no("variables", json!({"op": "expand", "template": "{nope}", "clips": [clips[0]]}));
    assert!(e.contains("nope") && e.contains("mood") && e.contains("client"), "{e}");
    assert_eq!(pn_engine::naming::unknown("{nope} {mood} {client} {take} {clip}", &p), ["nope"]);
    let bad = pn_engine::burnin::own_words(&ExportSettings { burn_top: "{nope} {mood} {client} {take}".into(), ..Default::default() }, &p).problems(&q, "mov");
    assert!(bad.len() == 1 && bad[0].contains("{nope}"), "{bad:?}");
}
/// (core-media-location) The folders of a project are where things are put that name no place: stills, renders, proxies, media that are gathered. Relative
/// ones lie beside the project, and go along when it is somewhere else.
#[test]
fn the_folders_of_a_project_are_used() {
    let Some(k) = film("b-folders") else { return };
    k.ok("media_location", json!({"op": "set", "values": {"media": "Media", "stills": "Pictures/Stills", "renders": "Out", "proxies": "P"}}));
    let c = k.p().active().unwrap().video[0].clips[0].id;
    for (at, go) in [(k.dir.clone(), false), (k.dir.join("Moved"), true)] {
        std::fs::create_dir_all(&at).unwrap();
        if go {
            k.ok("project", json!({"op": "save_as", "path": at.join("Film.pounce")}));
        }
        let g = k.ok("media_location", json!({"op": "get"}))["folders"].clone();
        for (n, f) in [("media", "Media"), ("stills", "Pictures/Stills"), ("renders", "Out"), ("proxies", "P")] {
            assert_eq!(g[n]["is"], json!(at.join(f)), "{n}");
        }
        let had = k.p().stills.len();
        k.ok("still", json!({"op": "grab", "clip": format!("clip:{c}"), "name": "two"}));
        let p = k.p();
        let pic = Path::new(&p.stills[had].image_path).to_path_buf();
        assert!(pic.starts_with(at.join("Pictures/Stills")) && pic.is_file(), "{}", pic.display());
        let o = k.ok("render", json!({"op": "add", "start": false, "settings": {"kind": "audio_only", "audio": "pcm16"}}));
        let j = k.p().queue.last().unwrap().clone();
        let to = pn_engine::job::output_path(&j, &k.p(), k.p().active().unwrap());
        assert!(to.starts_with(at.join("Out")), "{} {o}", to.display());
        assert_eq!(pn_engine::proxies::folder(&k.p()), at.join("P"));
        let o = k.ok("media_manage", json!({"op": "copy"}));
        let t = std::time::Instant::now();
        while !k.p().media.values().all(|m| Path::new(&m.path).starts_with(at.join("Media"))) && t.elapsed().as_secs() < 30 {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(k.p().media.values().all(|m| Path::new(&m.path).starts_with(at.join("Media")) && Path::new(&m.path).is_file()), "{o}");
    }
    // nothing set: no folder of the project's
    k.ok("media_location", json!({"op": "set", "values": {"media": "", "stills": "", "renders": "", "proxies": ""}}));
    let had = k.p().stills.len();
    k.ok("still", json!({"op": "grab", "clip": format!("clip:{c}"), "name": "three"}));
    assert!(!Path::new(&k.p().stills[had].image_path).starts_with(&k.dir), "{}", k.p().stills[had].image_path);
    assert!(k.no("media_manage", json!({"op": "copy"})).contains("media_location"));
}
/// (core-media-location) The pictures that are kept of a project lie in its folder of caches when it has one: the folder moves with the project, a volume that
/// is not there is not made up, another project keeps its own where this Mac does, and a name that is taken back is the place of before.
#[test]
fn the_kept_pictures_of_a_project_are_where_it_says() {
    let Some(k) = film("b-cache") else { return };
    let c = &k.app.engine.cache;
    let files = |d: &Path| -> usize {
        fn all(d: &Path) -> usize {
            std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| if e.path().is_dir() { all(&e.path()) } else { 1 }).sum()
        }
        all(d)
    };
    let mac = c.dir();
    assert!(!mac.starts_with(&k.dir), "{}", mac.display());
    k.ok("media_location", json!({"op": "set", "values": {"cache": "Kept"}}));
    let own = k.dir.join("Kept/Pounce Pictures");
    assert_eq!(k.ok("media_location", json!({"op": "get"}))["folders"]["cache"], json!({"folder": "Kept", "is": k.dir.join("Kept"), "used": own}));
    assert_eq!((c.dir(), c.store().dir().to_path_buf()), (own.clone(), own.clone()));
    let there = files(&mac);
    let o = k.ok("cache", json!({"op": "render", "from": "0f", "to": "10f", "timeout": 60}));
    assert!(files(&own) >= 10 && files(&mac) == there, "{} {} {o}", files(&own), files(&mac));
    let s = k.ok("cache", json!({"op": "status"}));
    assert!(s["folder"] == json!(own) && s["stats"]["disk"]["pictures"].as_u64().unwrap() >= 10, "{s}");
    assert_eq!(k.ok("cache", json!({"op": "list"}))["folder"], json!(own));
    // they are what is read: nothing is made a second time
    let n = files(&own);
    k.ok("cache", json!({"op": "render", "from": "0f", "to": "10f", "timeout": 60}));
    assert_eq!(files(&own), n);
    // elsewhere with the project
    std::fs::create_dir_all(k.dir.join("Moved")).unwrap();
    k.ok("project", json!({"op": "save_as", "path": k.dir.join("Moved/Film.pounce")}));
    assert_eq!(c.dir(), k.dir.join("Moved/Kept/Pounce Pictures"));
    // a drive that is not there
    // (a folder outside of the project is one that the person gives)
    k.app.allow("place").unwrap();
    k.ok("media_location", json!({"op": "set", "values": {"cache": "/Volumes/nowhere at all/Kept"}}));
    assert_eq!(c.dir(), mac);
    assert!(!Path::new("/Volumes/nowhere at all").exists());
    // taken back, and none
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(c.store().dir(), k.dir.join("Moved/Kept/Pounce Pictures"));
    k.ok("media_location", json!({"op": "set", "values": {"cache": ""}}));
    assert_eq!(c.store().dir(), mac);
    // outside of the project's folder: where somebody on this Mac chose it, and not because a project says so
    let away = k.dir.join("away");
    std::fs::create_dir_all(&away).unwrap();
    k.ok("media_location", json!({"op": "set", "values": {"cache": away}}));
    assert_eq!(c.store().dir(), away.join("Pounce Pictures"));
    k.ok("project", json!({"op": "save_as", "path": k.dir.join("Moved/Away.pounce")}));
    assert_eq!(c.store().dir(), away.join("Pounce Pictures"));
    {
        let _mac = Home::new();
        let other = App::new(Engine::new());
        let copy = k.dir.join("Moved/Copy.pounce");
        std::fs::copy(k.dir.join("Moved/Away.pounce"), &copy).unwrap();
        other.call(&Ctx { actor: "person", ..Ctx::none() }, "project", json!({"op": "open", "path": copy})).unwrap();
        assert_eq!(other.project().folders.cache, away.to_string_lossy());
        assert!(!other.engine.cache.dir().starts_with(&away), "{}", other.engine.cache.dir().display());
        // a name that leads out of the folder of the project is one outside
        other.engine.doc.edit("x", "", |p| Ok(p.folders.cache = "../out".into())).unwrap();
        assert!(!other.engine.cache.dir().starts_with(&k.dir), "{}", other.engine.cache.dir().display());
        other.call(&Ctx { actor: "person", ..Ctx::none() }, "media_location", json!({"op": "set", "values": {"cache": away}})).unwrap();
        assert!(other.engine.cache.dir().starts_with(&away), "chosen here as well");
        // the same of proxies
        other.engine.doc.edit("x", "", |p| Ok(p.folders.proxies = away.join("P").to_string_lossy().into_owned())).unwrap();
        assert!(!pn_engine::proxies::folder(&other.project()).starts_with(&k.dir), "{}", pn_engine::proxies::folder(&other.project()).display());
        let g = other.call(&Ctx { actor: "person", ..Ctx::none() }, "media_location", json!({"op": "get"})).unwrap().json;
        assert!(g["folders"]["proxies"]["is"] == json!(away.join("P")) && g["folders"]["proxies"]["used"] != g["folders"]["proxies"]["is"], "{g}");
        other.call(&Ctx { actor: "person", ..Ctx::none() }, "media_location", json!({"op": "set", "values": {"proxies": away.join("P")}})).unwrap();
        assert_eq!(pn_engine::proxies::folder(&other.project()), away.join("P"));
        // links lead where they lead
        std::os::unix::fs::symlink(&away, k.dir.join("Moved/link")).unwrap();
        other.engine.doc.edit("x", "", |p| Ok(p.folders.proxies = "link/Q".into())).unwrap();
        assert!(!pn_engine::proxies::folder(&other.project()).starts_with(&k.dir), "{}", pn_engine::proxies::folder(&other.project()).display());
    }
    k.ok("media_location", json!({"op": "set", "values": {"cache": ""}}));
    k.ok("history", json!({"op": "undo"}));
    k.ok("history", json!({"op": "undo"}));
    // of the project, not of this Mac: another one does not know it
    k.ok("history", json!({"op": "undo"}));
    k.ok("project", json!({"op": "save"}));
    k.ok("project", json!({"op": "new", "name": "Other", "rate": "25", "size": [320, 180]}));
    assert_eq!(c.store().dir(), mac);
    assert!(k.no("media_location", json!({"op": "set", "values": {"cache": "../elsewhere"}})).contains("leaves the project's folder"));
}
