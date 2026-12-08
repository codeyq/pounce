//! b-mend69: films and timelines that somebody else wrote (faults 3 to 6, 12 and 13 of judge 51c), from both sides: what they only name stays, and is said; what an honest person has goes along. What is
//! said of a file that stays is true of it.
mod common;
use common::*;
use pn_base::*;
use pn_commands::Ctx;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn person(k: &Kit, tool: &str, a: Value) -> Value {
    k.run_as(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
/// A package of everything: the names in it, and what it says is left out.
fn packed(k: &Kit, n: &str) -> (Vec<String>, String) {
    let f = k.dir.join(n).with_extension("pouncepkg");
    let o = k.ok("project_package", json!({"op": "write", "path": f, "media": "both"}));
    let c = k.ok("project_package", json!({"op": "contents", "path": f}));
    (c["list"].as_array().unwrap().iter().map(|x| x["path"].as_str().unwrap().to_string()).collect(), o["left_out"].to_string())
}
fn has(v: &(Vec<String>, String), n: &str) -> bool {
    v.0.iter().any(|f| f.ends_with(n))
}
/// A timeline of another program with these files in it.
fn otio(at: &Path, files: &[&Path]) -> PathBuf {
    let t = |v: f64| json!({"OTIO_SCHEMA": "RationalTime.1", "rate": 25.0, "value": v});
    let clips: Vec<Value> = files.iter().map(|f| json!({"OTIO_SCHEMA": "Clip.1", "name": file_name(&f.to_string_lossy()), "source_range": {"OTIO_SCHEMA": "TimeRange.1", "start_time": t(0.0), "duration": t(50.0)}, "media_reference": {"OTIO_SCHEMA": "ExternalReference.1", "target_url": format!("file://{}", f.display())}})).collect();
    let doc = json!({"OTIO_SCHEMA": "Timeline.1", "name": "t", "tracks": {"OTIO_SCHEMA": "Stack.1", "children": [{"OTIO_SCHEMA": "Track.1", "kind": "Video", "children": clips}]}});
    std::fs::create_dir_all(at.parent().unwrap()).unwrap();
    std::fs::write(at, doc.to_string()).unwrap();
    at.into()
}
/// A timeline that is imported: what lies with it goes along, and what the call names to look in; what it only names stays, which the import says; the person's one answer lets it go. What the film has already, and what
/// somebody imports by hand, is not doubted.
#[test]
fn a_timeline_of_another_program() {
    let _home = Home::new();
    let (Some(a), Some(b)) = (movie(), movie2()) else { return };
    let k = empty("mend69-otio");
    let put = |rel: &str, from: &Path| {
        let f = k.dir.join(rel);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::copy(from, &f).unwrap();
        // (each is another file)
        let mut x = std::fs::OpenOptions::new().append(true).open(&f).unwrap();
        std::io::Write::write_all(&mut x, format!("\0\0\0\x18free{rel:>16.16}").as_bytes()).unwrap();
        f
    };
    let (with, mine, far, named) = (put("Job/media/with.mov", &a), put("Mine/mine.mov", &a), put("Private/far.mp4", &b), put("Footage/named.mp4", &b));
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [320, 180], "path": k.dir.join("Film/Film.pounce")}));
    k.ok("media_import", json!({"paths": [mine]}));
    let doc = otio(&k.dir.join("Job/cut.otio"), &[&with, &mine, &far, &named]);
    let o = k.ok("interchange", json!({"op": "import", "path": doc, "search": [named.parent().unwrap()]}));
    assert!(o["stay"]["files"] == 1 && o["stay"]["first"] == json!([far]), "{o}");
    let p = packed(&k, "a");
    assert!(has(&p, "with.mov") && has(&p, "mine.mov") && has(&p, "named.mp4") && !has(&p, "far.mp4"), "{p:?}");
    assert!(p.1.contains("far.mp4") && p.1.contains("it stays on this Mac"), "{p:?}");
    assert_eq!(k.ok("media_relink", json!({"op": "along"}))["stay"][0]["path"], json!(far));
    // also when it was saved and opened again, and in another film of this Mac that only names it
    k.ok("project", json!({"op": "save"}));
    k.ok("project", json!({"op": "open", "path": k.dir.join("Film/Film.pounce")}));
    assert!(!has(&packed(&k, "b"), "far.mp4"));
    person(&k, "media_relink", json!({"op": "along", "paths": [far]}));
    assert!(has(&packed(&k, "c"), "far.mp4"));
    // one that somebody imports by hand is theirs
    let hand = put("Private/hand.mp4", &b);
    k.ok("interchange", json!({"op": "import", "path": otio(&k.dir.join("Job/two.otio"), &[&hand])}));
    assert!(!has(&packed(&k, "d"), "hand.mp4"));
    k.ok("project", json!({"op": "new", "name": "Other", "rate": "25", "size": [320, 180], "path": k.dir.join("Other/Other.pounce"), "discard": true}));
    k.ok("media_import", json!({"paths": [hand]}));
    assert!(has(&packed(&k, "e"), "hand.mp4"));
}
/// A film with one recording in a folder of its own, saved.
fn film(name: &str, of: &Path) -> (Kit, PathBuf, String) {
    let k = empty(name);
    let d = k.dir.join("Film");
    std::fs::create_dir_all(&d).unwrap();
    let here = d.join("A001.mov");
    std::fs::copy(of, &here).unwrap();
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [320, 180], "path": d.join("Film.pounce")}));
    let id = k.ok("media_import", json!({"paths": [here]}))["imported"][0]["id"].as_str().unwrap().to_string();
    k.ok("project", json!({"op": "save"}));
    (k, here, id)
}
/// Small copies: as cameras and programs call them beside a recording that the film knows; those that Pounce makes of it; those that somebody attaches. Not one whose name begins alike.
#[test]
fn small_copies() {
    let _home = Home::new();
    let Some(a) = movie() else { return };
    let mut b = std::fs::read(&a).unwrap();
    b.extend([0, 0, 0, 8, b'f', b'r', b'e', b'e']);
    for (i, (name, goes)) in [("A001_Proxy.mov", true), ("A001 proxy.mov", true), ("A001_720p.mov", true), ("Proxy/A001.mov", true), ("A001.mp4", true), ("A001b.mov", false), ("A001 with Anna.mov", false), ("A0010.mov", false)].into_iter().enumerate() {
        // (the film lies elsewhere: what lies with it is its own whatever it is called)
        let (k, here, _) = film(&format!("mend69-small-{i}"), &a);
        let card = k.dir.join("Card");
        let main = card.join("A001.mov");
        let f = card.join(name);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::rename(&here, &main).unwrap();
        std::fs::write(&f, &b).unwrap();
        k.ok("project", json!({"op": "close"}));
        let film = here.with_file_name("Film.pounce");
        let mut v: Value = serde_json::from_slice(&std::fs::read(&film).unwrap()).unwrap();
        let m = v["media"].as_object_mut().unwrap().values_mut().next().unwrap();
        (m["path"], m["proxy_path"]) = (json!(main), json!(f));
        m.as_object_mut().unwrap().remove("rel");
        std::fs::write(&film, v.to_string()).unwrap();
        k.ok("project", json!({"op": "open", "path": film}));
        let p = packed(&k, "a");
        assert_eq!(p.0.iter().any(|f| f.starts_with("Proxies/")), goes, "{name}: {p:?}");
        assert!(goes || p.1.contains("proxy: ") && p.1.contains("it stays on this Mac"), "{name}: {p:?}");
        // somebody attaches it
        if !goes {
            let id = format!("media:{}", k.p().media.keys().next().unwrap());
            let other = card.join("attached.mov");
            std::fs::copy(&f, &other).unwrap();
            k.ok("media_proxy", json!({"op": "attach", "ids": [id], "path": other}));
            let p = packed(&k, "b");
            assert!(p.0.iter().any(|f| f.starts_with("Proxies/")), "{name}: {p:?}");
        }
    }
}
/// The one that Pounce makes goes where the recording goes: of one that the film knows, and of one that the person lets go along; also where the recording is not here any more. (The encoder is stood in for by a
/// copy under the name.)
#[test]
fn a_small_copy_goes_where_the_recording_goes() {
    let _home = Home::new();
    let (Some(a), Some(b)) = (movie(), movie2()) else { return };
    let make = |k: &Kit, of: &Path| {
        let to = pn_engine::proxies::target(&k.p(), k.p().media.values().next().unwrap(), 1080).unwrap();
        std::fs::create_dir_all(to.parent().unwrap()).unwrap();
        std::fs::copy(of, &to).unwrap();
        k.ok("media_proxy", json!({"op": "status"}));
        assert!(!k.p().media.values().next().unwrap().proxy_path.is_empty());
    };
    let small = |k: &Kit, n: &str| packed(k, n).0.iter().any(|f| f.starts_with("Proxies/"));
    let (k, here, _) = film("mend69-made", &a);
    make(&k, &a);
    assert!(small(&k, "a"));
    std::fs::rename(&here, here.with_extension("away")).unwrap();
    k.ok("project_get", json!({}));
    assert!(small(&k, "b"), "the recording is not here: by what the film has of it");
    // a render that was made again in its place
    let (k, here, _) = film("mend69-made2", &a);
    std::fs::copy(&b, &here).unwrap();
    k.ok("project", json!({"op": "open", "path": here.with_file_name("Film.pounce")}));
    make(&k, &b);
    assert!(!small(&k, "a"));
    person(&k, "media_relink", json!({"op": "along", "paths": [here]}));
    assert!(small(&k, "b"));
}
/// What is said of a file that stays: of a recording that was changed, and of a watermark that only the film names.
#[test]
fn what_is_said_is_true() {
    let _home = Home::new();
    let (Some(a), Some(b)) = (movie(), movie2()) else { return };
    let Some(p) = fixture("judge51c-photo.jpg", &["-f", "lavfi", "-i", "testsrc2=size=640x480", "-frames:v", "1"]) else { return };
    let (k, here, _) = film("mend69-true", &a);
    let mark = k.dir.join("Elsewhere/logo.jpg");
    std::fs::create_dir_all(mark.parent().unwrap()).unwrap();
    std::fs::copy(&p, &mark).unwrap();
    k.ok("project", json!({"op": "close"}));
    let f = here.with_file_name("Film.pounce");
    let mut v: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
    v["burn"] = json!({"watermark": mark});
    std::fs::write(&f, v.to_string()).unwrap();
    std::fs::copy(&b, &here).unwrap();
    k.ok("project", json!({"op": "open", "path": f}));
    let o = k.ok("project_package", json!({"op": "write", "path": k.dir.join("a.pouncepkg"), "media": "originals"}));
    let why = |n: &str| o["left_out"].as_array().unwrap().iter().find(|x| x["what"] == n).unwrap_or_else(|| panic!("{n}: {o}"))["why"].as_str().unwrap().to_string();
    assert!(why("logo.jpg").contains("names it by its place") && !why("logo.jpg").contains("changed"), "{o}");
    assert!(why("A001.mov").contains("changed since the film had it"), "{o}");
}
/// An archive that Pounce has cut to what is used: whoever restores it and hands it on hands on both recordings, with what lies beside one of them. (Judge 51c's `an_archive_that_was_cut_is_handed_on` counts two files in
/// Media; the film that it is made of has a sidecar there as well, which makes three.)
#[test]
fn an_archive_that_was_cut_goes_on() {
    let _home = Home::new();
    let Some(k) = common::film("mend69-cut") else { return };
    let o = k.ok("project_package", json!({"op": "archive", "path": k.dir.join("Short"), "handles": "12f"}));
    assert_eq!(o["left_out"], json!([]), "{o}");
    assert!(k.ok("project_package", json!({"op": "verify", "path": k.dir.join("Short")}))["intact"] == true);
    let m: Value = serde_json::from_slice(&std::fs::read(k.dir.join("Short/manifest.json")).unwrap()).unwrap();
    assert!(m["files"].as_array().unwrap().iter().any(|f| f["part"].is_array()), "one of them was cut: {m}");
    let there = empty("mend69-cut-there");
    there.ok("project_package", json!({"op": "restore", "path": k.dir.join("Short"), "to": there.dir.join("R")}));
    assert_eq!(there.ok("media_relink", json!({"op": "along"}))["stay"], json!([]));
    let p = packed(&there, "a");
    let media: Vec<&String> = p.0.iter().filter(|f| f.starts_with("Media/")).collect();
    assert_eq!(media, ["Media/A001.mov", "Media/A001.xml", "Media/B001.mp4"], "{p:?}");
    // and none of them is another file than the one that was imported
    assert!(there.p().media.values().all(|m| m.replaced.is_none() && !m.offline));
}
