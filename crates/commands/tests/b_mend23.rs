//! b-mend23: steps that were undone and were another's are kept before a step drops them, in every way (judged-784b2270 fault 1, and the lead's word: any actor;
//! after undo, jump, revert, restore, recover; the answer names it, History shows it and brings it back). Folders: target/scratch/exchange (common), each test in
//! a folder of its own there; nothing is removed elsewhere.
mod common;
use common::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const MINE: &str = "the person's";
fn person() -> Ctx<'static> {
    Ctx { actor: "person", ..Ctx::none() }
}
fn bins(k: &Kit) -> Vec<String> {
    k.p().bins.iter().map(|b| b.name.clone()).collect()
}
/// A film saved once; the person adds a bin and does not save.
fn film(name: &str) -> (Kit, PathBuf) {
    let k = empty(name);
    let f = k.dir.join("Film.pounce");
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 36], "path": f}));
    k.ok("media_set", json!({"op": "bin_create", "name": "saved"}));
    k.ok("project", json!({"op": "save"}));
    k.run_as(&person(), "media_set", json!({"op": "bin_create", "name": MINE})).unwrap();
    (k, f)
}
/// The person goes back to before their step. (An agent that does makes a step of it, under which theirs stays: b-chat2.)
fn back(k: &Kit) {
    let h = k.ok("history", json!({"op": "list", "limit": 100}));
    let e = h["entries"].as_array().unwrap();
    let i = e.iter().rposition(|e| e["actor"] == "person").expect("the person's step");
    k.run_as(&person(), "history", json!({"op": "jump", "index": e[i - 1]["index"]})).unwrap();
    assert!(!bins(k).contains(&MINE.to_string()));
}
/// States of the film that hold the person's bin.
fn states(k: &Kit, f: &Path) -> Vec<PathBuf> {
    let v = k.run_as(&person(), "project", json!({"op": "versions", "path": f})).unwrap();
    let has = |p: &str| String::from_utf8_lossy(&std::fs::read(p).unwrap_or_default()).contains(MINE);
    v["versions"].as_array().into_iter().flatten().filter_map(|s| s["path"].as_str()).filter(|p| has(p)).map(PathBuf::from).collect()
}
/// What an answer names as kept, and whose.
fn named(o: &Value) -> Vec<(String, String)> {
    let one = |x: &Value| Some((x["path"].as_str().or(x["autosave"].as_str())?.to_string(), x["whose"].as_str()?.to_string()));
    match &o["kept"] {
        Value::Array(l) => l.iter().filter_map(one).collect(),
        x => one(x).into_iter().collect(),
    }
}
/// Said in the answer: in `kept`, and in a warning that names whose they were.
fn told(o: &Value, whose: &str) -> PathBuf {
    let n = named(o);
    assert!(n.iter().any(|x| x.1 == whose), "not named as kept: {o}");
    let w = o["warnings"].to_string();
    assert!(w.contains(&format!("the steps of {whose} that were undone")), "not said: {o}");
    PathBuf::from(&n.iter().find(|x| x.1 == whose).unwrap().0)
}
/// The person brings it back from History (the restore points of the panel are `versions::points`) in one step, which undo takes back.
fn brought_back(k: &Kit, kept: &Path) {
    let points = pn_commands::versions::points(&k.p());
    let p = points
        .iter()
        .find(|p| p.path == kept)
        .unwrap_or_else(|| panic!("History does not show {}: {:?}", kept.display(), points.iter().map(|p| &p.path).collect::<Vec<_>>()));
    k.run_as(&person(), "project", json!({"op": "restore", "path": p.id, "discard": true})).unwrap();
    assert!(bins(k).contains(&MINE.to_string()), "restored without the person's bin: {:?}", bins(k));
    k.run_as(&person(), "history", json!({"op": "undo"})).unwrap();
    assert!(!bins(k).contains(&MINE.to_string()), "the restore is one step");
}
/// The agent jumps back over the person's unsaved step, then: an edit, a restore of a version, taking back a step of its own, a new project, another film opened,
/// the project closed. Each keeps the person's step as a state of the film first, names it, and History brings it back.
#[test]
fn every_step_that_drops_it_keeps_it_first() {
    for way in ["edit", "restore", "take_back", "new", "open", "close"] {
        let (k, f) = film(&format!("m23-{way}"));
        back(&k);
        let other = k.dir.join("Other.pounce");
        let o = match way {
            "edit" => k.ok("media_set", json!({"op": "bin_create", "name": "the agent's"})),
            "restore" => {
                let v = k.ok("project", json!({"op": "versions"}));
                let id = v["versions"][0]["id"].as_str().expect("a version of the film").to_string();
                k.ok("project", json!({"op": "restore", "path": id}))
            }
            // (the agent takes back its own step of before, the bin that was saved: a step of its own, behind which the person's goes)
            "take_back" => k.ok("history", json!({"op": "undo", "actor": "agent:t"})),
            "new" => k.ok("project", json!({"op": "new", "name": "Next"})),
            "open" => {
                let o = empty(&format!("m23-{way}-other"));
                o.ok("project", json!({"op": "new", "name": "Other", "rate": "25", "size": [64, 36], "path": other}));
                drop(o);
                k.ok("project", json!({"op": "open", "path": other}))
            }
            _ => k.ok("project", json!({"op": "close"})),
        };
        eprintln!("{way}: {o}");
        let kept = told(&o, "the person");
        assert!(states(&k, &f).contains(&kept), "{way}: the kept state is not among those of the film");
        if matches!(way, "new" | "open" | "close") {
            k.run_as(&person(), "project", json!({"op": "open", "path": f, "discard": true})).unwrap();
        }
        brought_back(&k, &kept);
    }
}
/// Any actor: the person undoes the agent's step and makes one of their own; the agent's step is kept, the answer says so, the window is told once.
#[test]
fn the_person_who_drops_the_steps_of_an_agent_keeps_them() {
    let (k, f) = film("m23-person");
    k.run_as(&person(), "project", json!({"op": "save"})).unwrap();
    k.ok("media_set", json!({"op": "bin_create", "name": "the agent's"}));
    k.run_as(&person(), "history", json!({"op": "undo"})).unwrap();
    let o = k.run_as(&person(), "media_set", json!({"op": "bin_create", "name": "another of the person's"})).unwrap();
    let kept = told(&o, "agent:t");
    assert!(String::from_utf8_lossy(&std::fs::read(&kept).unwrap()).contains("the agent's"));
    let news = k.app.engine.doc.undone_news().expect("the window is told");
    assert_eq!((news.path.as_path(), news.film, news.who.as_slice()), (kept.as_path(), true, &["agent:t".to_string()][..]));
    assert!(k.app.engine.doc.undone_news().is_none(), "once");
    assert!(pn_commands::versions::points_at(&f).iter().any(|p| p.path == kept));
}
/// One's own steps that were undone go with the next step as ever: nothing is kept, nothing is said.
#[test]
fn ones_own_undone_steps_go_as_ever() {
    let (k, f) = film("m23-own");
    let before = states(&k, &f).len();
    k.run_as(&person(), "history", json!({"op": "undo"})).unwrap();
    let o = k.run_as(&person(), "media_set", json!({"op": "bin_create", "name": "instead"})).unwrap();
    assert!(o["kept"].is_null() && o["warnings"].is_null(), "{o}");
    k.ok("media_set", json!({"op": "bin_create", "name": "the agent's"}));
    k.ok("history", json!({"op": "undo"}));
    let o = k.ok("media_set", json!({"op": "bin_create", "name": "the agent's instead"}));
    assert!(o["kept"].is_null() && o["warnings"].is_null(), "{o}");
    assert_eq!(states(&k, &f).len(), before);
    assert!(k.app.engine.doc.undone_news().is_none());
}
/// A drag of the person (a gesture) after they undid the agent's step: kept as well.
#[test]
fn a_drag_keeps_them_too() {
    let (k, f) = film("m23-drag");
    k.ok("media_set", json!({"op": "bin_create", "name": "the agent's"}));
    k.run_as(&person(), "history", json!({"op": "undo"})).unwrap();
    let doc = &k.app.engine.doc;
    doc.gesture_begin("Drag");
    k.app.gesture_call(&person(), "media_set", json!({"op": "bin_create", "name": "dragged"})).unwrap();
    doc.gesture_commit();
    let news = doc.undone_news().expect("kept and told");
    assert_eq!(news.who, ["agent:t"]);
    assert!(String::from_utf8_lossy(&std::fs::read(&news.path).unwrap()).contains("the agent's"));
    assert!(pn_commands::versions::points_at(&f).iter().any(|p| p.path == news.path));
}
/// A project without a file: what was undone is kept as work in no file, which `project op=recover` lists and opens.
#[test]
fn without_a_file_it_is_work_in_no_file() {
    let k = empty("m23-nofile");
    k.ok("project", json!({"op": "new", "name": "Loose", "rate": "25", "size": [64, 36]}));
    k.run_as(&person(), "media_set", json!({"op": "bin_create", "name": MINE})).unwrap();
    back(&k);
    let o = k.ok("media_set", json!({"op": "bin_create", "name": "the agent's"}));
    let kept = told(&o, "the person");
    assert!(o["kept"]["note"].as_str().unwrap().contains("project(op=recover"), "{o}");
    let l = k.run_as(&person(), "project", json!({"op": "recover"})).unwrap();
    assert!(l["autosaves"].as_array().unwrap().iter().any(|w| w["path"].as_str() == kept.to_str()), "not listed: {l}");
    // (taken up in another session)
    let other = Kit { app: App::new(Engine::new()), dir: k.dir.clone() };
    other.run_as(&person(), "project", json!({"op": "recover", "path": kept})).unwrap();
    assert!(bins(&other).contains(&MINE.to_string()), "{:?}", bins(&other));
}
/// What others saved comes in (a refresh of a shared film) while the person's step is undone: kept first.
#[test]
fn what_others_saved_coming_in_keeps_them() {
    let (a, f) = film("m23-shared");
    a.run_as(&person(), "history", json!({"op": "undo"})).unwrap();
    a.ok("project", json!({"op": "save"}));
    a.run_as(&person(), "history", json!({"op": "redo"})).unwrap();
    a.ok("collab", json!({"op": "share", "name": "Ann"}));
    let b = Kit { app: App::new(Engine::new()), dir: a.dir.clone() };
    b.ok("project", json!({"op": "open", "path": f}));
    b.ok("collab", json!({"op": "share", "name": "Bo"}));
    b.ok("media_set", json!({"op": "bin_create", "name": "Bo's"}));
    b.ok("project", json!({"op": "save"}));
    back(&a);
    let o = a.ok("collab", json!({"op": "refresh"}));
    eprintln!("{o}");
    assert!(bins(&a).contains(&"Bo's".to_string()), "{o}");
    let kept = told(&o, "the person");
    brought_back(&a, &kept);
}
/// A project of before (format 1.5) that uses a document in grey with a profile is told when it is opened that it looks otherwise now (in `notes`, which the
/// window shows as a remark); saved, it is not told again; a document in grey without a profile is not named.
#[test]
fn documents_in_grey_of_before_are_named_when_opened() {
    let k = empty("m23-grey");
    let mut icc = vec![0u8; 128];
    icc[16..20].copy_from_slice(b"GRAY");
    icc.extend(1u32.to_be_bytes());
    icc.extend(b"kTRC");
    icc.extend(144u32.to_be_bytes());
    icc.extend(14u32.to_be_bytes());
    icc.extend(b"curv\0\0\0\0\0\0\0\x01\x02\x33");
    let codes: Vec<u16> = (0..64 * 64).map(|i| (i * 16) as u16).collect();
    let (with, without) = (k.dir.join("grey.psd"), k.dir.join("plain.psd"));
    std::fs::write(&with, pn_image::psd::make::grey(64, 64, 16, Some(&icc), &codes)).unwrap();
    std::fs::write(&without, pn_image::psd::make::grey(64, 64, 16, None, &codes)).unwrap();
    let f = k.dir.join("Before.pounce");
    k.ok("project", json!({"op": "new", "name": "Before", "rate": "25", "size": [64, 64], "path": f}));
    let o = k.ok("media_import", json!({"paths": [with, without]}));
    let ids: Vec<String> = o["imported"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap().to_string()).collect();
    assert_eq!(ids.len(), 2, "{o}");
    k.ok("project", json!({"op": "save"}));
    let notes = |o: &Value| {
        o["notes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|n| n.as_str())
            .filter(|n| n.contains("in grey"))
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    let reopen = || k.run_as(&person(), "project", json!({"op": "open", "path": f, "discard": true})).unwrap();
    assert!(notes(&reopen()).is_empty(), "a file of now");
    let mut v: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
    v["minor"] = json!(5);
    std::fs::write(&f, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    let o = reopen();
    let n = notes(&o);
    eprintln!("{n:?}");
    assert!(n.len() == 1 && n[0].starts_with("1 document(s) in grey") && n[0].ends_with(&ids[0]), "{o}");
    k.run_as(&person(), "project", json!({"op": "save"})).unwrap();
    assert!(notes(&reopen()).is_empty(), "saved, it is of now");
}
/// A document whose flattened picture is another one in two places, under two layers: each layer that shows there is named, also the one that shows in less
/// of it, and each with its own reason (b-mend20: "each layer that shows there"; judged-784b2270: a reason that a person can act on).
#[test]
fn each_layer_that_shows_where_a_split_is_another_picture_is_named() {
    use pn_image::psd::make::{L, psd};
    const W: u32 = 64;
    const H: u32 = 48;
    let code = |v: f64| (v.clamp(0.0, 1.0) * 65535.0).round() as u16;
    let grey = [code(0.5), code(0.5), code(0.5), 65535];
    let red = [65535, 0, 0, 65535];
    // (another picture on 8 columns of the left half, and on the whole right half)
    let flat: Vec<[u16; 4]> = (0..W * H).map(|i| if i % W < 8 || i % W >= W / 2 { red } else { grey }).collect();
    let k = empty("m23-layers");
    let file = k.dir.join("two.psd");
    let half = |name, left: i32, blend| L {
        name,
        rect: [0, left, H as i32, left + W as i32 / 2],
        opacity: 255,
        visible: true,
        blend,
        section: 0,
        px: vec![grey; (W / 2 * H) as usize],
        packed: false,
    };
    std::fs::write(&file, psd(W, H, 16, &[half("left", 0, b"norm"), half("right", W as i32 / 2, b"lite")], &flat)).unwrap();
    let m = k.ok("media_import", json!({"paths": [file]}))["imported"][0]["id"].clone();
    k.ok("timeline", json!({"op": "create", "name": "m", "rate": "25", "size": [W, H]}));
    let c = k.ok("place", json!({"source": {"media": m, "duration": "1s"}, "mode": "append"}))["video"][0].clone();
    let o = k.ok("edit", json!({"op": "split_layers", "clip": c}));
    let said = |name: &str| -> Vec<String> {
        o["layers"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|l| l["name"] == name)
            .flat_map(|l| l["not_kept"].as_array().cloned().unwrap_or_default())
            .filter_map(|x| x.as_str().map(str::to_string))
            .filter(|x| x.starts_with("how it looks over what lies below"))
            .collect()
    };
    eprintln!("{:?} / {:?}", said("left"), said("right"));
    assert_eq!(said("left").len(), 1, "the layer that shows in less of it is not named: {o}");
    assert_eq!(said("right").len(), 1, "{o}");
    assert!(said("right")[0].contains("of what it keeps (its mode 'lite'"), "{o}");
    assert!(said("left")[0].contains("by something of the document that is not read"), "{o}");
}
