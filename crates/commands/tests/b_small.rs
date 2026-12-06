//! Small mends .
mod common;
use common::*;
use pn_model::*;
use serde_json::{Value, json};

/// Where something is written need not be there before: a rule of this Mac moves it when its volume has another name, and leaves it alone while the volume is there.
#[test]
fn where_things_are_written_follows_its_volume() {
    let _home = pn_base::Home::new();
    let k = empty("bs-written");
    let (old, new, f) = (k.dir.join("Volume"), k.dir.join("Volume 1"), k.dir.join("film.pounce"));
    std::fs::create_dir_all(&old).unwrap();
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 36], "path": f}));
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 36]}));
    k.ok("comp", json!({"op": "create", "name": "Plates"}));
    let comp = k.p().comps.keys().copied().max().unwrap();
    for p in [old.join("not yet/there/plate.####.exr").to_string_lossy().into_owned(), "~/Movies/plate.####.exr".into()] {
        k.ok("comp", json!({"op": "add", "comp": format!("comp:{comp}"), "kind": "saver", "values": {"path": p}}));
    }
    k.ok("param_set", json!({"target": "job:0", "values": {"location": old.join("Renders")}}));
    k.ok("project", json!({"op": "save"}));
    let open = || {
        k.ok("project", json!({"op": "close"}));
        k.run_as(&pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() }, "project", json!({"op": "open", "path": f, "discard": true})).unwrap();
        let p = k.p();
        let savers: Vec<String> = p.comps[&comp].nodes.iter().filter(|n| n.kind == "saver").map(|n| n.params.text("path").to_string()).collect();
        (savers, p.draft.params.text("location").to_string())
    };
    k.ok("media_location", json!({"op": "map", "from": old, "to": new}));
    let s = |p: &std::path::Path, x: &str| p.join(x).to_string_lossy().into_owned();
    let tilde = "~/Movies/plate.####.exr".to_string();
    // (the volume is there)
    let was = open();
    std::fs::rename(&old, &new).unwrap();
    let check = k.ok("media_location", json!({"op": "check"}));
    let now = open();
    k.ok("media_location", json!({"op": "unmap", "from": old}));
    assert_eq!(was, (vec![s(&old, "not yet/there/plate.####.exr"), tilde.clone()], s(&old, "Renders")));
    assert_eq!(check["a_rule_finds"].as_array().unwrap().len(), 2, "{check}");
    assert_eq!(now, (vec![s(&new, "not yet/there/plate.####.exr"), tilde], s(&new, "Renders")));
}
/// A package for somebody else names no folder of this Mac, and a composition writes where it did when the work comes home.
#[test]
fn a_saver_is_where_it_was_when_work_comes_home() {
    let _home = pn_base::Home::new();
    let k = empty("bs-home");
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 36], "path": k.dir.join("film.pounce")}));
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [64, 36]}));
    k.ok("comp", json!({"op": "create", "name": "Plates"}));
    let comp = k.p().comps.keys().copied().max().unwrap();
    let at = k.dir.join("secret place/plate.####.exr");
    k.ok("comp", json!({"op": "add", "comp": format!("comp:{comp}"), "kind": "saver", "values": {"path": at}}));
    let x = k.p().comps[&comp].nodes.iter().find(|n| n.kind == "saver").unwrap().params.text("path").to_string();
    let mut theirs = Comp::clone(&k.p().comps[&comp]);
    let base = theirs.clone();
    // what a package makes of it
    theirs.nodes.iter_mut().filter(|n| n.kind == "saver").for_each(|n| n.params.set_text("path", "/Users/somebody/plate.####.exr"));
    theirs.write_as(&base);
    assert_eq!(theirs.nodes.iter().find(|n| n.kind == "saver").unwrap().params.text("path"), x);
    // what is written into a package for somebody else
    let o = pn_engine::carry::package::Options::new(pn_engine::carry::package::With::None);
    let away = pn_engine::carry::package::prepare(&k.p(), &o, &|_, _| None).unwrap().project;
    let at: Vec<String> = away.comps.values().flat_map(|c| &c.nodes).filter(|n| n.kind == "saver").map(|n| n.params.text("path").to_string()).collect();
    assert_eq!(at, ["plate.####.exr"]);
}
/// The digest of a package is that of every byte of it: the call is a job for whoever waits, and no other call of `render` is.
#[test]
fn to_validate_a_package_is_long_work() {
    let k = empty("bs-long");
    let d = k.dir.join("FILM");
    std::fs::create_dir_all(&d).unwrap();
    let render = pn_commands::find("render").unwrap();
    let long = |op: &str| render.slow_with(&json!({"op": op, "path": d}));
    assert!(!long("validate"), "a folder that is no package");
    std::fs::write(d.join("ASSETMAP.xml"), "<AssetMap/>").unwrap();
    assert!(long("validate") && !long("add") && !render.slow());
}
/// What only another program reads is refused with what that program can write instead, whichever command is asked.
#[test]
fn what_others_keep_to_themselves_is_refused_with_the_way_round() {
    let k = empty("bs-others");
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 36]}));
    for (ext, program, way) in [("prproj", "Premiere Pro", "AAF"), ("drp", "DaVinci Resolve", "FCPXML"), ("fcpbundle", "Final Cut Pro", "FCPXML"), ("avb", "Media Composer", "AAF"), ("af", "Affinity", "PSD"), ("afphoto", "Affinity", "PDF"), ("dts", "DTS", "WAV")] {
        let f = k.dir.join(format!("Cut.{ext}"));
        match ext {
            "fcpbundle" => std::fs::create_dir_all(&f).unwrap(),
            _ => std::fs::write(&f, [0x7fu8, 0xfe, 0x80, 1, 2, 3, 4, 5].repeat(400)).unwrap(),
        }
        let tools: &[(&str, Value)] = &[("interchange", json!({"op": "import", "path": f})), ("media_import", json!({"paths": [f]}))];
        // (the recordings in a library are imported as those of a folder are)
        for (tool, a) in tools.iter().filter(|t| ext != "fcpbundle" || t.0 == "interchange") {
            let e = k.no(tool, a.clone());
            assert!(e.contains(program) && e.contains(way) && e.contains("import that file"), "{tool} {ext}: {e}");
        }
    }
    // one that is not there is not there
    assert!(k.no("interchange", json!({"op": "import", "path": k.dir.join("Nowhere.prproj")})).contains("Nowhere"));
}
/// A shot folder that was moved with its project is found again, and the folders that a project works in follow their volume.
#[test]
fn folders_of_a_project_are_found_again() {
    let _home = pn_base::Home::new();
    let k = empty("bs-folders");
    let (was, now) = (k.dir.join("Film"), k.dir.join("Moved"));
    std::fs::create_dir_all(was.join("VFX/shot010")).unwrap();
    std::fs::create_dir_all(k.dir.join("Volume/Renders")).unwrap();
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [64, 36], "path": was.join("film.pounce")}));
    k.ok("media_location", json!({"op": "set", "values": {"renders": k.dir.join("Volume/Renders")}}));
    let vfx = was.join("VFX").to_string_lossy().into_owned();
    k.app.engine.doc.edit("a shot folder", "", |p| Ok(p.folders.shots.push(vfx.clone()))).unwrap();
    k.ok("project", json!({"op": "save"}));
    k.ok("project", json!({"op": "close"}));
    std::fs::rename(&was, &now).unwrap();
    std::fs::rename(k.dir.join("Volume"), k.dir.join("Volume 1")).unwrap();
    k.ok("media_location", json!({"op": "map", "from": k.dir.join("Volume"), "to": k.dir.join("Volume 1")}));
    k.run_as(&pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() }, "project", json!({"op": "open", "path": now.join("film.pounce"), "discard": true})).unwrap();
    let p = k.p();
    assert_eq!(p.folders.shots, [now.join("VFX").to_string_lossy().into_owned()]);
    assert_eq!(pn_model::places::folder(&p, &p.folders.renders), Some(k.dir.join("Volume 1/Renders")));
    k.ok("media_location", json!({"op": "unmap", "from": k.dir.join("Volume")}));
}
