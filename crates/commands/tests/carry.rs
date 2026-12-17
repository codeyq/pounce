//! Projects that travel: what comes back is what left, nothing is written over, nothing half-written stays, nothing of this Mac goes along.
mod common;
use common::*;
use pn_base::*;
use pn_commands::Ctx;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

fn names(d: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}
fn away(k: &Kit) -> PathBuf {
    let to = k.dir.join("moved away");
    std::fs::rename(k.dir.join("src"), &to).unwrap();
    to
}
/// Archive, the originals gone, restore somewhere else: the same pictures.
#[test]
fn an_archive_brings_everything_back() {
    let Some(k) = film("archive") else { return };
    let before = k.pictures(&FRAMES);
    let d = k.dir.join("Archive");
    let w = k.ok("project_package", json!({"op": "archive", "path": d}));
    assert_eq!((w["verified"].as_bool(), w["left_out"].as_array().unwrap().len()), (Some(true), 0), "{w}");
    assert_eq!(names(&d), ["Film.pounce", "LUTs", "Media", "Stills", "manifest.json"]);
    assert_eq!(names(&d.join("Media")), ["A001.mov", "A001.xml", "B001.mp4"]);
    let v = k.ok("project_package", json!({"op": "verify", "path": d}));
    assert_eq!(v["intact"], true, "{v}");
    let c = k.ok("project_package", json!({"op": "contents", "path": d}));
    assert_eq!((c["kinds"]["media"].as_u64(), c["kinds"]["lut"].as_u64(), c["kinds"]["sidecar"].as_u64()), (Some(2), Some(1), Some(1)), "{c}");
    assert_eq!(c["fonts"][0]["name"], "Menlo");
    let old = away(&k);
    // the archive opens as it is
    let r = k.ok("project", json!({"op": "open", "path": d.join("Film.pounce"), "discard": true}));
    assert_eq!(r["offline_media"], json!([]), "{r}");
    assert!(k.pictures(&FRAMES) == before, "opened in place");
    // and somewhere else, when it is gone itself
    let to = k.dir.join("Restored here");
    let r = k.ok("project_package", json!({"op": "restore", "path": d, "to": to}));
    assert_eq!((r["offline"].as_array().unwrap().len(), r["opened"].as_str()), (0, Some("Film")), "{r}");
    std::fs::remove_dir_all(&d).unwrap();
    std::fs::remove_dir_all(&old).unwrap();
    assert!(k.pictures(&FRAMES) == before, "restored");
    assert!(k.p().media.values().all(|m| Path::new(&m.path).starts_with(&to)));
}
/// Cut to what is used: every picture of the timeline is the same, the files are smaller, the handles are there.
#[test]
fn an_archive_with_handles_shows_the_same_pictures() {
    let Some(k) = film("handles") else { return };
    let before = k.pictures(&FRAMES);
    let d = k.dir.join("Short");
    let w = k.ok("project_package", json!({"op": "archive", "path": d, "handles": "12f"}));
    assert_eq!(w["left_out"].as_array().unwrap().len(), 0, "{w}");
    for f in ["A001.mov", "B001.mp4"] {
        let (a, b) = (std::fs::metadata(k.dir.join("src").join(f)).unwrap().len(), std::fs::metadata(d.join("Media").join(f)).unwrap().len());
        assert!(b < a * 8 / 10, "{f}: {b} of {a}");
    }
    k.ok("project", json!({"op": "open", "path": d.join("Film.pounce"), "discard": true}));
    assert!(k.pictures(&FRAMES) == before);
    let p = k.p();
    let c = p.active().unwrap().video[0].clips[0].clone();
    let h = pn_model::edit::handle_head(&p, &c);
    assert!(h >= FrameRate::new(25, 1).from_frame(12), "{}", h.secs());
    let m = &p.media[&c.media];
    // timecode went on
    let probe = pn_media::probe(Path::new(&m.path)).unwrap();
    assert_eq!((m.info.start_tc, m.info.video[0].frames), (probe.start_tc, probe.video[0].frames));
}
#[test]
fn a_package_without_media_finds_them_by_content() {
    let Some(k) = film("package") else { return };
    let before = k.pictures(&FRAMES);
    let f = k.dir.join("Film");
    let w = k.ok("project_package", json!({"op": "write", "path": f}));
    let f = k.dir.join("Film.pouncepkg");
    assert_eq!(w["path"], json!(f));
    assert_eq!(w["left_out"].as_array().unwrap().len(), 2, "{w}");
    // the same project gives the same bytes
    let g = k.dir.join("again.pouncepkg");
    k.ok("project_package", json!({"op": "write", "path": g}));
    assert!(std::fs::read(&f).unwrap() == std::fs::read(&g).unwrap());
    // written over only when that is said
    assert!(k.no("project_package", json!({"op": "write", "path": f})).contains("overwrite=true"));
    k.ok("project_package", json!({"op": "write", "path": f, "overwrite": true}));
    assert!(std::fs::read(&f).unwrap() == std::fs::read(&g).unwrap());
    let old = away(&k);
    // files that were renamed are still known by what they hold
    std::fs::rename(old.join("B001.mp4"), old.join("other name.mp4")).unwrap();
    let r = k.ok("project_package", json!({"op": "restore", "path": f, "to": k.dir.join("R"), "search": [old]}));
    assert_eq!(r["offline"].as_array().unwrap().len(), 2);
    assert!(k.p().media.values().all(|m| !m.offline), "{r}");
    assert!(k.pictures(&FRAMES) == before);
    // with everything
    let h = k.dir.join("whole.pouncepkg");
    let w = k.ok("project_package", json!({"op": "write", "path": h, "media": "originals"}));
    assert_eq!(w["left_out"].as_array().unwrap().len(), 0, "{w}");
    std::fs::remove_dir_all(&old).unwrap();
    let r = k.ok("project_package", json!({"op": "restore", "path": h, "to": k.dir.join("S")}));
    assert_eq!(r["offline"].as_array().unwrap().len(), 0);
    assert!(k.pictures(&FRAMES) == before);
}
/// Names of people, places and folders of this Mac stay at home unless asked for.
#[test]
fn nothing_of_this_mac_goes_along() {
    let Some(k) = film("private") else { return };
    let home = home_dir().to_string_lossy().into_owned();
    let id = *k.p().media.keys().next().unwrap();
    k.app
        .engine
        .doc
        .edit("x", "", |p| {
            let m = p.media_mut(id)?;
            for (a, b) in [("gps", "39.9,116.4"), ("camera.serial", "12345"), ("owner", "Somebody"), ("sidecar", "~/x.xml"), ("lens", "35mm")] {
                m.info.meta.insert(a.into(), b.replace('~', &home));
            }
            p.lut_dirs.push(format!("{home}/LUTs"));
            p.ui = json!({"open": home});
            p.draft.params.set_text("location", &format!("{home}/Movies"));
            Ok(())
        })
        .unwrap();
    let text = |f: &Path| {
        let mut r = pn_engine::carry::zip::Reader::open(f).unwrap();
        String::from_utf8(r.bytes("Film.pounce", 1 << 30).unwrap()).unwrap()
    };
    let f = k.dir.join("a.pouncepkg");
    k.ok("project_package", json!({"op": "write", "path": f}));
    let t = text(&f);
    for bad in [home.as_str(), "116.4", "12345", "Somebody", k.dir.to_str().unwrap()] {
        assert!(!t.contains(bad), "'{bad}' is in the package: {}", t.lines().find(|l| l.contains(bad)).unwrap_or(""));
    }
    assert!(t.contains("35mm"));
    let d = k.dir.join("arch");
    k.ok("project_package", json!({"op": "archive", "path": d, "keep_private": false}));
    for e in ["Film.pounce", "manifest.json"] {
        let t = std::fs::read_to_string(d.join(e)).unwrap();
        assert!(!t.contains(&home) && !t.contains("116.4"), "{e}");
    }
    let g = k.dir.join("b.pouncepkg");
    k.ok("project_package", json!({"op": "write", "path": g, "keep_private": true}));
    let t = text(&g);
    assert!(t.contains("116.4") && t.contains(&home));
}
#[test]
fn stopped_full_and_closed_leave_nothing() {
    let Some(k) = film("stopped") else { return };
    let room = k.dir.join("room");
    std::fs::create_dir_all(&room).unwrap();
    // stopped after a while, at several moments
    for stop in [1usize, 2, 3, 5] {
        for op in ["write", "archive"] {
            let n = AtomicUsize::new(0);
            let c = Ctx { progress: &|_, _| { n.fetch_add(1, Relaxed); }, cancelled: &|| n.load(Relaxed) >= stop, actor: "agent:t" };
            let e = k.run_as(&c, "project_package", json!({"op": op, "path": room.join(if op == "write" { "x.pouncepkg" } else { "x" }), "media": "originals"})).unwrap_err();
            assert!(format!("{e:#}").contains("cancelled"), "{e:#}");
            assert_eq!(names(&room), Vec::<String>::new(), "{op} stopped at {stop}");
        }
    }
    // a full disk
    for op in ["write", "archive"] {
        output::simulate_full(&room, Some(100_000));
        let e = k.no("project_package", json!({"op": op, "path": room.join(if op == "write" { "x.pouncepkg" } else { "x" }), "media": "originals"}));
        output::simulate_full(&room, None);
        assert!(!e.is_empty());
        assert_eq!(names(&room), Vec::<String>::new(), "{op}: {e}");
    }
    // a folder that is closed, one that is not empty
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&room, std::fs::Permissions::from_mode(0o555)).unwrap();
    let e = k.no("project_package", json!({"op": "write", "path": room.join("x.pouncepkg")}));
    let e2 = k.no("project_package", json!({"op": "archive", "path": room.join("x")}));
    std::fs::set_permissions(&room, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(e.contains("cannot write") && e2.contains("cannot write"), "{e} / {e2}");
    std::fs::write(room.join("mine.txt"), "x").unwrap();
    assert!(k.no("project_package", json!({"op": "archive", "path": room})).contains("not empty"));
    assert_eq!(names(&room), ["mine.txt"]);
    // media that cannot be read are told, the rest goes along
    let m = k.dir.join("src/B001.mp4");
    std::fs::set_permissions(&m, std::fs::Permissions::from_mode(0o000)).unwrap();
    let e = k.no("project_package", json!({"op": "archive", "path": room.join("y")}));
    std::fs::set_permissions(&m, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(e.contains("B001.mp4") && e.contains("ermission"), "{e}");
    assert_eq!(names(&room), ["mine.txt"]);
    std::fs::remove_file(&m).unwrap();
    let w = k.ok("project_package", json!({"op": "archive", "path": room.join("y")}));
    assert!(w["left_out"][0]["why"].as_str().unwrap().contains("not there"), "{w}");
}
#[test]
fn damage_is_noticed_before_anything_is_restored() {
    let Some(k) = film("damaged") else { return };
    let (f, d) = (k.dir.join("a.pouncepkg"), k.dir.join("arch"));
    k.ok("project_package", json!({"op": "write", "path": f, "media": "originals"}));
    k.ok("project_package", json!({"op": "archive", "path": d}));
    let mut b = std::fs::read(&f).unwrap();
    let at = b.len() / 2;
    b[at] ^= 1;
    let g = k.dir.join("bad.pouncepkg");
    std::fs::write(&g, &b).unwrap();
    let v = k.ok("project_package", json!({"op": "verify", "path": g}));
    assert_eq!(v["intact"], false, "{v}");
    let e = k.no("project_package", json!({"op": "restore", "path": g, "to": k.dir.join("R")}));
    assert!(e.contains("damaged"), "{e}");
    assert!(!k.dir.join("R").exists() && names(&k.dir).iter().all(|n| !n.contains("staging")));
    let m = d.join("Media/B001.mp4");
    let mut b = std::fs::read(&m).unwrap();
    b[1000] ^= 1;
    std::fs::write(&m, &b).unwrap();
    std::fs::remove_file(d.join("LUTs/warm.cube")).unwrap();
    let v = k.ok("project_package", json!({"op": "verify", "path": d}));
    let bad: Vec<&str> = v["damaged"].as_array().unwrap().iter().map(|x| x["file"].as_str().unwrap()).collect();
    assert_eq!(bad, ["Media/B001.mp4", "LUTs/warm.cube"], "{v}");
    let e = k.no("project_package", json!({"op": "restore", "path": d, "to": k.dir.join("R")}));
    assert!(e.contains("damaged") || e.contains("not there"), "{e}");
    assert!(!k.dir.join("R").exists());
    // a list of contents that points outside
    let evil = k.dir.join("evil");
    std::fs::create_dir_all(&evil).unwrap();
    std::fs::write(evil.join("manifest.json"), json!({"format": "pounce-package", "version": 1, "project": "../x.pounce", "files": [{"path": "../x.pounce", "kind": "project"}]}).to_string()).unwrap();
    assert!(k.no("project_package", json!({"op": "restore", "path": evil, "to": k.dir.join("R")})).contains("not a name inside"));
    assert!(k.no("project_package", json!({"op": "contents", "path": k.dir.join("src/B001.mp4")})).contains("not a package"));
}
/// One bit that fell over, anywhere in the project, in the list of contents or in a recording, is told by `verify`, and `restore` lets nothing of it through
/// (QA, 2026-11-30: 106 of 400 in the project and 43 of 400 in the list were not). What Pounce saves in its archive is the archive's.
#[test]
fn a_bit_that_fell_over_is_told() {
    let Some(k) = film("bits") else { return };
    let d = k.dir.join("arch");
    k.ok("project_package", json!({"op": "archive", "path": d}));
    let at = |n: &str| d.join(n);
    let verify = || k.ok("project_package", json!({"op": "verify", "path": d}));
    let told = |v: &serde_json::Value| -> Vec<(String, String)> { v["damaged"].as_array().unwrap().iter().map(|x| (x["file"].as_str().unwrap().into(), x["why"].as_str().unwrap().into())).collect() };
    let v = verify();
    assert!(v["intact"] == true && v["project"] == "as it was archived or saved" && v["not"].is_null(), "{v}");
    let mut seed = 12345u64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    let mut passed = vec![];
    let mut n = 0;
    for (name, times, restores) in [("Film.pounce", 400, 8), ("manifest.json", 400, 8), ("Media/B001.mp4", 20, 2)] {
        let good = std::fs::read(at(name)).unwrap();
        for i in 0..times {
            let bit = next(good.len() * 8);
            let mut b = good.clone();
            b[bit / 8] ^= 1 << (bit % 8);
            std::fs::write(at(name), &b).unwrap();
            n += 1;
            let v = verify();
            if v["intact"] != false || !told(&v).iter().any(|x| x.0 == name) && name != "manifest.json" {
                passed.push(format!("{name} bit {bit}: {v}"))
            }
            if name == "Film.pounce" {
                assert_eq!(v["project"], "changed", "{v}");
            }
            // (a list that is not read at all names nothing)
            if i < restores {
                let to = k.dir.join(format!("R-{}-{i}", name.replace('/', "-")));
                let e = k.no("project_package", json!({"op": "restore", "path": d, "to": to, "open": false}));
                assert!(!to.exists() && names(&k.dir).iter().all(|n| !n.contains("staging")), "{name} {bit}: {e}");
            }
        }
        std::fs::write(at(name), &good).unwrap();
    }
    assert!(passed.is_empty(), "{} of {n}:\n{}", passed.len(), passed.iter().take(10).cloned().collect::<Vec<_>>().join("\n"));
    assert_eq!(verify()["intact"], true, "as it was");
    // ---- worked on: what Pounce saves there is the archive's, what another program writes is not, and who may have done it is said
    let o = empty("bits-other");
    o.ok("project", json!({"op": "open", "path": at("Film.pounce"), "discard": true}));
    o.ok("marker", json!({"op": "add", "at": "1s", "name": "in the archive"}));
    o.ok("project", json!({"op": "save"}));
    let v = verify();
    assert!(v["intact"] == true && v["project"] == "as it was archived or saved", "{v}");
    let good = std::fs::read(at("Film.pounce")).unwrap();
    assert!(String::from_utf8_lossy(&good).contains("in the archive"));
    let mut b = good.clone();
    b.push(b'\n');
    std::fs::write(at("Film.pounce"), &b).unwrap();
    let v = verify();
    let l = told(&v);
    assert!(v["intact"] == false && v["project"] == "changed" && l.len() == 1 && l[0].0 == "Film.pounce" && l[0].1.contains("another program, an older Pounce or the disk"), "{v}");
    // ---- restored all the same, when it is named; the new folder says it too
    let restore = |to: &str, anyway: serde_json::Value| {
        let mut v = json!({"op": "restore", "path": d, "to": k.dir.join(to), "open": false});
        if anyway != json!([]) {
            v["anyway"] = anyway
        }
        v
    };
    let e = k.no("project_package", json!({"op": "restore", "path": d, "to": k.dir.join("R1"), "open": false}));
    assert!(e.contains("'Film.pounce' is damaged") && e.contains("anyway=[\"Film.pounce\"]"), "{e}");
    assert!(k.no("project_package", restore("R1", json!(["Media/B001.mp4"]))).contains("'Film.pounce' is damaged"));
    assert!(k.no("project_package", restore("R1", json!(["nothing.mov"]))).contains("there is no 'nothing.mov' in it"));
    let r = k.ok("project_package", restore("R1", json!(["Film.pounce"])));
    assert_eq!(r["anyway"], json!(["Film.pounce"]), "{r}");
    let v = k.ok("project_package", json!({"op": "verify", "path": k.dir.join("R1")}));
    assert!(v["intact"] == false && v["project"] == "changed", "{v}");
    // a recording that is not there, and the list
    std::fs::rename(at("Media/B001.mp4"), k.dir.join("B001.away")).unwrap();
    assert!(k.no("project_package", restore("R2", json!(["Film.pounce"]))).contains("'Media/B001.mp4' is damaged"));
    let r = k.ok("project_package", restore("R2", json!(["Film.pounce", "Media/B001.mp4"])));
    assert!(r["anyway"] == json!(["Film.pounce", "Media/B001.mp4"]) && !k.dir.join("R2/Media/B001.mp4").exists(), "{r}");
    std::fs::rename(k.dir.join("B001.away"), at("Media/B001.mp4")).unwrap();
    std::fs::write(at("Film.pounce"), &good).unwrap();
    let list = std::fs::read_to_string(at("manifest.json")).unwrap();
    std::fs::write(at("manifest.json"), list.replacen("\"left_out\": []", "\"left_out\":  []", 1)).unwrap();
    let v = verify();
    assert!(told(&v) == [("manifest.json".to_string(), "the list of contents is not as it was written: its checksum is another one".to_string())], "{v}");
    let e = k.no("project_package", restore("R3", json!([])));
    assert!(e.contains("'manifest.json' is damaged"), "{e}");
    assert_eq!(k.ok("project_package", restore("R3", json!(["manifest.json"])))["anyway"], json!(["manifest.json"]));
    // what is not whole is not made whole by saving
    o.ok("marker", json!({"op": "add", "at": "1.5s", "name": "later"}));
    o.ok("project", json!({"op": "save"}));
    let v = verify();
    assert!(told(&v).iter().any(|x| x.0 == "manifest.json") && told(&v).iter().any(|x| x.0 == "Film.pounce"), "{v}");
    // ---- an entry without a sum is damaged; a list from before lists had one says what is not known
    std::fs::write(at("Film.pounce"), &good).unwrap();
    let mut m: serde_json::Value = serde_json::from_str(&list).unwrap();
    m.as_object_mut().unwrap().remove("sum");
    std::fs::write(at("manifest.json"), serde_json::to_string_pretty(&m).unwrap()).unwrap();
    let v = verify();
    assert!(v["intact"] == true && v["not"].to_string().contains("the list of contents itself"), "{v}");
    let i = m["files"].as_array().unwrap().iter().position(|f| f["path"] == "Media/B001.mp4").unwrap();
    m["files"][i].as_object_mut().unwrap().remove("xxh64");
    std::fs::write(at("manifest.json"), serde_json::to_string_pretty(&m).unwrap()).unwrap();
    let v = verify();
    assert!(told(&v) == [("Media/B001.mp4".to_string(), "the list of contents has no checksum of it".to_string())], "{v}");
    assert!(k.no("project_package", restore("R4", json!([]))).contains("no checksum of it"));
    m["files"][i]["xxh65"] = json!("0");
    std::fs::write(at("manifest.json"), serde_json::to_string_pretty(&m).unwrap()).unwrap();
    assert!(told(&verify()).iter().any(|x| x.0 == "manifest.json" && x.1.contains("there is no 'xxh65'")));
    // a folder of something else has a list of its own, which is left alone
    let other = k.dir.join("elsewhere");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("manifest.json"), "{\"name\": \"not ours\"}").unwrap();
    o.ok("project", json!({"op": "save_as", "path": other.join("Film.pounce")}));
    assert_eq!(std::fs::read_to_string(other.join("manifest.json")).unwrap(), "{\"name\": \"not ours\"}");
}
/// Timelines and media of another project: no id collides, shared media are used again, undo takes all of it back.
#[test]
fn another_project_is_merged() {
    let Some(k) = film("merge") else { return };
    let f = k.dir.join("a.pouncepkg");
    k.ok("project_package", json!({"op": "write", "path": f, "keep_private": true}));
    let before = k.p();
    let r = k.ok("project_package", json!({"op": "merge", "path": k.dir.join("Film.pounce")}));
    assert_eq!((r["timelines"].as_array().unwrap().len(), r["media_shared"].as_u64()), (1, Some(2)), "{r}");
    assert_eq!(pn_model::validate::validate(&k.p()), Vec::<String>::new());
    let (a, b) = (k.pictures(&FRAMES), {
        k.ok("timeline", json!({"op": "activate", "timeline": r["timelines"][0]}));
        k.pictures(&FRAMES)
    });
    assert!(a == b);
    k.ok("history", json!({"op": "undo", "count": 2}));
    assert_eq!(*k.p(), *before);
    // a package is unpacked beside itself
    let r = k.ok("project_package", json!({"op": "merge", "path": f}));
    assert!(Path::new(r["unpacked_to"].as_str().unwrap()).join("LUTs/warm.cube").is_file(), "{r}");
    // only some timelines, only what they use
    let t = k.p().active_sequence;
    let w = k.ok("project_package", json!({"op": "archive", "path": k.dir.join("one"), "timelines": [format!("timeline:{t}")], "used_only": true}));
    let q = pn_model::serialize::load_project(Path::new(w["path"].as_str().unwrap())).unwrap();
    assert_eq!((q.sequences.len(), q.media.len()), (1, 2));
    assert!(k.no("project_package", json!({"op": "archive", "path": k.dir.join("two"), "timelines": ["nope"]})).contains("no timeline"));
}
/// Work goes away with proxies and comes home to the originals.
#[test]
fn work_goes_away_and_comes_home() {
    let Some(k) = film("handoff") else { return };
    let before = k.pictures(&FRAMES);
    // proxies that are told from the originals: the other movie
    let proxies: Vec<PathBuf> = [movie2().unwrap(), movie().unwrap()].into_iter().enumerate().map(|(i, f)| (k.dir.join(format!("proxy{i}.{}", f.extension().unwrap().to_string_lossy())), f)).map(|(to, f)| { std::fs::copy(f, &to).unwrap(); to }).collect();
    let ids: Vec<Id> = k.p().media.keys().copied().collect();
    k.app.engine.doc.edit("proxies", "", |p| { for (i, id) in ids.iter().enumerate() { p.media_mut(*id)?.proxy_path = proxies[i].to_string_lossy().into_owned(); } Ok(()) }).unwrap();
    k.ok("project", json!({"op": "save"}));
    let f = k.dir.join("out.pouncepkg");
    let w = k.ok("project_package", json!({"op": "handoff", "path": f}));
    assert!(w["left_out"].as_array().unwrap().iter().all(|l| l["why"].as_str().unwrap().contains("only proxies")), "{w}");
    k.ok("project", json!({"op": "save"}));
    // elsewhere: another program start, no originals
    let e = empty("handoff-elsewhere");
    let there = e.dir.join("Film");
    e.ok("project_package", json!({"op": "restore", "path": f, "to": there}));
    let p = e.p();
    assert!(p.media.values().all(|m| m.offline && Path::new(&m.proxy_path).starts_with(&there)), "{:?}", p.media);
    let c = p.active().unwrap().video[0].clips[0].id;
    e.ok("trim", json!({"op": "resize", "clip": format!("clip:{c}"), "edge": "head", "delta": "5f"}));
    e.ok("param_set", json!({"targets": [format!("clip:{c}")], "values": {"opacity": 50}}));
    e.ok("marker", json!({"op": "add", "at": "20f", "name": "from elsewhere"}));
    let mark = e.p().active().unwrap().clone();
    e.ok("project", json!({"op": "save"}));
    // what the same edits with the originals look like
    let same = film("handoff-same").unwrap();
    let c2 = same.p().active().unwrap().video[0].clips[0].id;
    same.ok("trim", json!({"op": "resize", "clip": format!("clip:{c2}"), "edge": "head", "delta": "5f"}));
    same.ok("param_set", json!({"targets": [format!("clip:{c2}")], "values": {"opacity": 50}}));
    // home again
    let r = k.ok("project_package", json!({"op": "return", "path": there.join("Film.pounce")}));
    assert_eq!((r["updated"].as_array().unwrap().len(), r["beside"].as_array().unwrap().len(), r["kept"].as_array().unwrap().len()), (1, 0, 0), "{r}");
    let p = k.p();
    assert_eq!(p.active().unwrap().markers.len(), mark.markers.len());
    assert!(p.media.values().all(|m| !m.offline && Path::new(&m.path).starts_with(k.dir.join("src"))), "the originals");
    let c = p.active().unwrap().video[0].clips[0].clone();
    assert!(c.grade.as_ref().unwrap().nodes.iter().any(|n| n.lut == k.dir.join("src/warm.cube").to_string_lossy()), "the LUT that is here");
    let now = k.pictures(&FRAMES);
    assert!(now == same.pictures(&FRAMES) && now != before);
    k.ok("history", json!({"op": "undo"}));
    assert!(k.pictures(&FRAMES) == before);
    // nothing to come home to
    assert!(same.no("project_package", json!({"op": "return", "path": there.join("Film.pounce")})).contains("not handed off"));
}
/// While it is away both sides go on: what one side changed is taken from that side, a timeline that both changed comes beside the one that is here,
/// and nothing that anybody made is lost; all of it plays from the originals, and one undo takes it back.
#[test]
fn both_sides_go_on_while_work_is_away() {
    let Some(k) = film("away-both") else { return };
    // timelines beside the first one, named by what becomes of them
    let main = format!("timeline:{}", k.p().active().unwrap().id);
    for n in ["here", "there", "both", "neither", "gone there", "gone there, changed here", "gone here, changed there"] {
        k.ok("timeline", json!({"op": "duplicate", "timeline": main, "name": n}));
    }
    let id = |k: &Kit, n: &str| k.p().sequences.values().find(|s| s.name == n).unwrap_or_else(|| panic!("{n}: {:?}", k.p().sequences.values().map(|s| s.name.clone()).collect::<Vec<_>>())).id;
    let has = |k: &Kit, n: &str| k.p().sequences.values().any(|s| s.name == n);
    let seqs: Vec<(String, Id)> = k.p().sequences.values().map(|s| (s.name.clone(), s.id)).collect();
    let of = |n: &str| seqs.iter().find(|s| s.0 == n).unwrap().1;
    k.ok("project", json!({"op": "save"}));
    let f = k.dir.join("both.pouncepkg");
    k.ok("project_package", json!({"op": "handoff", "path": f}));
    k.ok("project", json!({"op": "save"}));
    let e = empty("away-both-elsewhere");
    let there = e.dir.join("Film");
    e.ok("project_package", json!({"op": "restore", "path": f, "to": there}));
    let fade = |k: &Kit, seq: Id, v: f64| {
        let c = k.p().seq(seq).unwrap().video[0].clips[0].id;
        k.ok("param_set", json!({"targets": [format!("clip:{c}")], "timeline": format!("timeline:{seq}"), "values": {"opacity": v}}));
    };
    let level = |k: &Kit, seq: Id| {
        let c = k.p().seq(seq).unwrap().video[0].clips[0].clone();
        c.video.float(pn_model::schemas::clip_video(), "opacity", Time::ZERO) as f64
    };
    // elsewhere
    fade(&e, of("there"), 30.0);
    fade(&e, of("both"), 40.0);
    fade(&e, of("gone here, changed there"), 45.0);
    for n in ["gone there", "gone there, changed here"] {
        e.ok("timeline", json!({"op": "delete", "timeline": format!("timeline:{}", of(n))}));
    }
    e.ok("timeline", json!({"op": "duplicate", "timeline": main, "name": "new there"}));
    fade(&e, id(&e, "new there"), 55.0);
    let media = *e.p().media.keys().next().unwrap();
    e.ok("media_set", json!({"op": "set", "ids": [format!("media:{media}")], "values": {"notes": "seen there"}}));
    e.ok("project", json!({"op": "save"}));
    // here, meanwhile
    fade(&k, of("here"), 60.0);
    fade(&k, of("both"), 70.0);
    fade(&k, of("gone there, changed here"), 75.0);
    k.ok("timeline", json!({"op": "delete", "timeline": format!("timeline:{}", of("gone here, changed there"))}));
    k.ok("timeline", json!({"op": "duplicate", "timeline": main, "name": "new here"}));
    let before = k.p();
    let r = k.ok("project_package", json!({"op": "return", "path": there.join("Film.pounce")}));
    let t = |n: Id| format!("timeline:{n}");
    assert_eq!(r["updated"], json!([t(of("there"))]), "{r}");
    assert_eq!(r["removed"], json!([t(of("gone there"))]), "{r}");
    assert_eq!((r["added"].as_array().unwrap().len(), r["beside"].as_array().unwrap().len()), (2, 1), "{r}");
    assert_eq!((level(&k, of("here")), level(&k, of("there")), level(&k, of("both"))), (60.0, 30.0, 70.0));
    let back = id(&k, "both (returned)");
    assert_eq!((r["beside"][0]["here"].as_str(), r["beside"][0]["returned"].as_str()), (Some(&*t(of("both"))), Some(&*t(back))));
    assert_eq!(level(&k, back), 40.0);
    assert_eq!((level(&k, of("gone there, changed here")), level(&k, of("gone here, changed there")), level(&k, id(&k, "new there"))), (75.0, 45.0, 55.0), "no work is lost");
    assert!(has(&k, "new here") && !has(&k, "gone there") && has(&k, "neither"));
    assert_eq!(*k.p().seq(of("neither")).unwrap(), *before.seq(of("neither")).unwrap());
    let p = k.p();
    assert_eq!(p.media[&media].notes, "seen there");
    assert!(p.media.values().all(|m| !m.offline && Path::new(&m.path).starts_with(k.dir.join("src"))), "the originals");
    assert_eq!(pn_model::validate::validate(&p), Vec::<String>::new());
    // every returned timeline plays as the same edit does here
    for (seq, v) in [(of("there"), 30.0), (back, 40.0), (id(&k, "new there"), 55.0)] {
        k.ok("timeline", json!({"op": "activate", "timeline": t(seq)}));
        let got = k.pictures(&FRAMES);
        let o = film(&format!("away-both-same-{v}")).unwrap();
        fade(&o, o.p().active().unwrap().id, v);
        assert!(got == o.pictures(&FRAMES), "timeline:{seq} at {v}");
        k.ok("history", json!({"op": "undo"}));
    }
    let at = k.p();
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(k.p().sequences, before.sequences);
    k.ok("history", json!({"op": "redo"}));
    assert_eq!(k.p().sequences, at.sequences);
}
#[test]
fn what_a_project_needs() {
    let Some(k) = film("needs") else { return };
    let r = k.ok("project_package", json!({"op": "contents"}));
    assert_eq!((r["used"].as_u64(), r["unused"].as_array().unwrap().len(), r["stills"].as_u64()), (Some(2), 0, Some(1)), "{r}");
    assert_eq!(r["luts"].as_object().unwrap().len(), 1);
    assert!(r["fonts"].as_array().unwrap().iter().any(|f| f["name"] == "Menlo" && f["installed"] == true));
    assert!(r["media_bytes"].as_u64().unwrap() > 100_000);
}
/// Analyses are found by what a recording contains: they come along when they are asked for, and are known where the project is restored.
#[test]
fn analyses_go_along() {
    // (a recording that no other test of this process has: they share a cache)
    let (Some(mov), Some(mp4)) = (movie(), movie2()) else { return };
    let own = scratch("analyses-own").join("own.mov");
    std::fs::write(&own, [&std::fs::read(mov).unwrap()[..], b"\0\0\0\x10freeanalyses"].concat()).unwrap();
    let Some(k) = film_of("analyses", &own, &mp4) else { return };
    let m = k.p().media.values().find(|m| m.path.ends_with("A001.mov")).unwrap().clone();
    let masks = cache_dir().join("masks");
    std::fs::create_dir_all(&masks).unwrap();
    // a file of this name is made by nobody else: the recording is
    let name = format!("{:016x}-0-00000000000000aa.pnmask", m.info.fingerprint);
    let _ = std::fs::remove_file(masks.join(&name));
    std::fs::write(masks.join(&name), b"mask").unwrap();
    let (a, b) = (k.dir.join("Plain"), k.dir.join("With"));
    k.ok("project_package", json!({"op": "archive", "path": a, "caches": false}));
    assert!(!a.join("Caches").exists(), "not when they are not wanted");
    k.ok("project_package", json!({"op": "archive", "path": b}));
    assert_eq!(std::fs::read(b.join("Caches/masks").join(&name)).unwrap(), b"mask");
    std::fs::remove_file(masks.join(&name)).unwrap();
    // a list that names other places is not followed
    let f = b.join("manifest.json");
    let bad = std::fs::read_to_string(&f).unwrap().replace(&format!("Caches/masks/{name}"), &format!("Caches/other/{name}"));
    std::fs::create_dir(b.join("Caches/other")).unwrap();
    std::fs::copy(b.join("Caches/masks").join(&name), b.join("Caches/other").join(&name)).unwrap();
    let good = std::fs::read_to_string(&f).unwrap();
    std::fs::write(&f, bad).unwrap();
    k.no("project_package", json!({"op": "restore", "path": b, "to": k.dir.join("R1"), "open": false}));
    k.ok("project_package", json!({"op": "restore", "path": b, "to": k.dir.join("R1"), "open": false, "anyway": ["manifest.json"]}));
    assert!(!masks.join(&name).exists() && !cache_dir().join("other").exists());
    std::fs::write(&f, good).unwrap();
    k.ok("project_package", json!({"op": "restore", "path": b, "to": k.dir.join("R2"), "open": false}));
    assert_eq!(std::fs::read(masks.join(&name)).unwrap(), b"mask");
    std::fs::remove_file(masks.join(&name)).unwrap();
    // one that is damaged does not become known here, also when it is restored as it is
    let hurt = format!("Caches/masks/{name}");
    std::fs::write(b.join(&hurt), b"mash").unwrap();
    assert!(k.no("project_package", json!({"op": "restore", "path": b, "to": k.dir.join("R3"), "open": false})).contains(&format!("'{hurt}' is damaged")));
    k.ok("project_package", json!({"op": "restore", "path": b, "to": k.dir.join("R3"), "open": false, "anyway": [hurt]}));
    assert!(!masks.join(&name).exists() && k.dir.join("R3").join(&hurt).exists());
    // cut recordings are other recordings
    let c = k.dir.join("Cut");
    std::fs::write(masks.join(&name), b"mask").unwrap();
    k.ok("project_package", json!({"op": "archive", "path": c, "caches": true, "handles": "12f"}));
    assert!(!c.join("Caches").exists());
    std::fs::remove_file(masks.join(&name)).unwrap();
}
/// A named state is the whole project as it was, with everything a package leaves out of the project: it stays here unless it is asked for, and
/// that is told. What is restored has no state that cannot be read.
#[test]
fn named_states_stay_here() {
    let Some(k) = film("states") else { return };
    let home = home_dir().to_string_lossy().into_owned();
    let id = *k.p().media.keys().next().unwrap();
    let private = |on: bool| {
        k.app
            .engine
            .doc
            .edit("x", "", |p| {
                p.lut_dirs = if on { vec!["/Volumes/Secret/LUTs".into()] } else { vec![] };
                p.draft.params.set_text("location", if on { "/Volumes/Secret/out" } else { "" });
                let m = p.media_mut(id)?;
                m.proxy_path = if on { "/Volumes/Secret/proxy.mov".into() } else { String::new() };
                for (a, b) in [("gps", "39.9,116.4"), ("camera.serial", "98765-S"), ("owner", "Somebody Else")] {
                    if on { m.info.meta.insert(a.into(), b.into()) } else { m.info.meta.remove(a) };
                }
                Ok(())
            })
            .unwrap();
    };
    private(true);
    k.ok("snapshot", json!({"op": "add", "name": "First cut"}));
    k.ok("marker", json!({"op": "add", "at": "20f", "name": "later"}));
    k.ok("snapshot", json!({"op": "add", "name": "Second cut"}));
    // the project itself has nothing of it any more
    private(false);
    let bad = [home.as_str(), "/Volumes/Secret", "116.4", "98765-S", "Somebody Else"];
    let of_package = |f: &Path| {
        let mut r = pn_engine::carry::zip::Reader::open(f).unwrap();
        String::from_utf8(r.bytes("Film.pounce", 1 << 30).unwrap()).unwrap()
    };
    let told = |w: &serde_json::Value| -> Vec<String> { w["left_out"].as_array().unwrap().iter().filter(|l| l["why"].as_str().unwrap().contains("keep_private")).map(|l| l["what"].as_str().unwrap().to_string()).collect() };
    let sound = |r: &serde_json::Value, p: &Kit| {
        let c = p.ok("project_check", json!({"op": "report"}));
        assert!(c["problems"].as_array().unwrap().iter().all(|x| x["kind"] != "snapshot"), "{r} {c}");
    };
    for (n, op) in ["write", "archive", "handoff"].into_iter().enumerate() {
        let f = k.dir.join(if op == "archive" { "states".to_string() } else { format!("{op}.pouncepkg") });
        let mut a = json!({"op": op, "path": f});
        if op == "archive" {
            a["keep_private"] = json!(false);
        }
        let w = k.ok("project_package", a);
        assert_eq!(told(&w), ["First cut", "Second cut"], "{op}: {w}");
        assert!(w.get("private").is_none(), "{op}: {w}");
        let t = if op == "archive" { std::fs::read_to_string(f.join("Film.pounce")).unwrap() } else { of_package(&f) };
        for b in bad {
            assert!(!t.contains(b), "{op}: '{b}': {}", t.lines().find(|l| l.contains(b)).unwrap_or(""));
        }
        assert!(!t.contains("\"state\""), "{op}");
        let o = empty(&format!("states-{n}"));
        let r = o.ok("project_package", json!({"op": "restore", "path": f, "to": o.dir.join("R")}));
        assert_eq!((told(&r).len(), o.p().snapshots.len()), (2, 0), "{op}: {r}");
        sound(&r, &o);
        // and it keeps states of its own
        o.ok("snapshot", json!({"op": "add", "name": "There"}));
        sound(&r, &o);
    }
    // the hand-off itself is a state here
    assert_eq!(k.p().snapshots.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["First cut", "Second cut", "Hand-off handoff"]);
    // asked for: they come along whole
    let f = k.dir.join("all.pouncepkg");
    let w = k.ok("project_package", json!({"op": "write", "path": f, "keep_private": true}));
    assert!(told(&w).is_empty() && of_package(&f).contains("98765-S"), "{w}");
    let o = empty("states-all");
    let r = o.ok("project_package", json!({"op": "restore", "path": f, "to": o.dir.join("R")}));
    assert_eq!(o.p().snapshots.len(), 3);
    sound(&r, &o);
    o.ok("snapshot", json!({"op": "restore", "id": "First cut"}));
    assert!(o.p().active().unwrap().markers.is_empty());
    // some timelines only: the states are of the whole project
    let t = format!("timeline:{}", k.p().active_sequence);
    let w = k.ok("project_package", json!({"op": "write", "path": k.dir.join("one.pouncepkg"), "timelines": [t], "keep_private": true}));
    assert_eq!(w["left_out"].as_array().unwrap().iter().filter(|l| l["why"].as_str().unwrap().contains("timelines")).count(), 3, "{w}");
}
/// Work finds its way home also when an older state was brought back there, and when it was handed on from there.
#[test]
fn work_comes_home_by_a_detour() {
    let Some(k) = film("detour") else { return };
    let f = k.dir.join("out.pouncepkg");
    k.ok("project_package", json!({"op": "handoff", "path": f}));
    let e = empty("detour-there");
    e.ok("project_package", json!({"op": "restore", "path": f, "to": e.dir.join("F")}));
    e.ok("marker", json!({"op": "add", "at": "20f", "name": "kept"}));
    e.ok("snapshot", json!({"op": "add", "name": "good"}));
    e.ok("marker", json!({"op": "add", "at": "30f", "name": "dropped"}));
    e.ok("snapshot", json!({"op": "restore", "id": "good"}));
    // handed on, changed there, back, home
    let g = e.dir.join("on.pouncepkg");
    e.ok("project_package", json!({"op": "handoff", "path": g}));
    let t = empty("detour-further");
    t.ok("project_package", json!({"op": "restore", "path": g, "to": t.dir.join("F")}));
    t.ok("marker", json!({"op": "add", "at": "40f", "name": "further"}));
    t.ok("project", json!({"op": "save"}));
    let names = |k: &Kit| k.p().active().unwrap().markers.iter().map(|m| m.name.clone()).collect::<Vec<_>>();
    let r = e.ok("project_package", json!({"op": "return", "path": t.dir.join("F/Film.pounce")}));
    assert_eq!(names(&e), ["kept", "further"], "{r}");
    e.ok("project", json!({"op": "save"}));
    k.ok("project_package", json!({"op": "return", "path": e.dir.join("F/Film.pounce")}));
    assert_eq!(names(&k), ["kept", "further"]);
    // straight home from the last one, too
    k.ok("history", json!({"op": "undo"}));
    assert!(names(&k).is_empty());
    k.ok("project_package", json!({"op": "return", "path": t.dir.join("F/Film.pounce")}));
    assert_eq!(names(&k), ["kept", "further"]);
}
/// An archive is a backup: the original is removed, and nothing that was in it is lost.
#[test]
fn an_archive_loses_nothing() {
    let Some(k) = film("backup") else { return };
    k.ok("snapshot", json!({"op": "add", "name": "First cut", "note": "for Anna"}));
    k.ok("marker", json!({"op": "add", "at": "20f", "name": "later"}));
    k.ok("snapshot", json!({"op": "add", "name": "Second cut"}));
    k.ok("review", json!({"op": "add", "at": "30f", "text": "darker", "author": "Anna"}));
    let id = *k.p().media.keys().next().unwrap();
    let edit = |p: &mut pn_model::Project| {
        p.notes = "shot in two days".into();
        p.vars.insert("client".into(), "ACME".into());
        p.ui = json!({"open": ["a", null]});
        p.lut_dirs.push("/Volumes/Secret/LUTs".into());
        p.draft.params.set_text("location", "/Volumes/Secret/out");
        let m = p.media_mut(id)?;
        m.info.meta.insert("gps".into(), "39.9,116.4".into());
        (m.good, m.notes) = (true, "the good one".into());
        Ok(())
    };
    k.app.engine.doc.edit("x", "", edit).unwrap();
    k.ok("project", json!({"op": "save"}));
    // what is kept beside the file
    pn_commands::versions::keep(&k.p(), true).unwrap();
    let points = |p: &pn_model::Project| pn_commands::versions::points(p).into_iter().filter(|x| x.path.starts_with(pn_commands::versions::home(p))).map(|x| (x.at, x.bytes)).collect::<Vec<_>>();
    let calls = |p: &pn_model::Project| pn_commands::audit::read(p).len();
    let (before, kept, pictures) = (k.p(), points(&k.p()), k.pictures(&FRAMES));
    let d = k.dir.join("Backup");
    let w = k.ok("project_package", json!({"op": "archive", "path": d}));
    let asked = calls(&before);
    assert_eq!(w["left_out"], json!([]), "{w}");
    assert!(!kept.is_empty() && asked > 0);
    assert!(w["private"].as_str().is_some_and(|x| x.contains("keep_private=false") && x.contains("Undo steps")), "{w}");
    // the original is gone, with its media
    std::fs::remove_file(k.dir.join("Film.pounce")).unwrap();
    std::fs::remove_dir_all(away(&k)).unwrap();
    let to = k.dir.join("Back");
    let r = k.ok("project_package", json!({"op": "restore", "path": d, "to": to, "discard": true}));
    assert_eq!(r["offline"], json!([]), "{r}");
    let now = k.p();
    // (what they hold names its files in the archive: they are gone back to below)
    let named = |p: &pn_model::Project| p.snapshots.iter().map(|s| pn_model::Snapshot { state: Default::default(), hash: Default::default(), ..s.clone() }).collect::<Vec<_>>();
    assert_eq!(named(&now), named(&before));
    assert_eq!(pn_model::named::readable(&now.snapshots).len(), 2);
    assert_eq!((&now.notes, &now.vars, &now.ui, &now.lut_dirs, &now.draft, &now.uuid), (&before.notes, &before.vars, &before.ui, &before.lut_dirs, &before.draft, &before.uuid));
    let comments = |p: &pn_model::Project| p.active().unwrap().comments.clone();
    assert_eq!(comments(&now), comments(&before));
    let (x, y) = (&now.media[&id], &before.media[&id]);
    assert_eq!((&x.info, &x.notes, x.good), (&y.info, &y.notes, y.good));
    assert!(k.pictures(&FRAMES) == pictures);
    // a named state can be gone back to
    k.ok("snapshot", json!({"op": "restore", "id": "First cut"}));
    assert!(k.p().active().unwrap().markers.is_empty());
    assert!(k.p().media.values().all(|m| !m.offline && Path::new(&m.path).starts_with(&to)) && k.pictures(&FRAMES) == pictures);
    k.ok("history", json!({"op": "undo"}));
    // restore points and the log of agents came along
    assert_eq!(points(&now), kept);
    assert!(calls(&now) >= asked, "{} of {asked}", calls(&now));
}
const CLASHING: [i64; 7] = [0, 15, 30, 47, 55, 99, 110];
/// Two films whose ids and names say different things.
fn clashing(tag: &str) -> Option<(Kit, Kit)> {
    let Some(a) = film(&format!("{tag}-a")) else { return None };
    // more of everything that has an id or a name: a second LUT and a second recording that are called like the first, a group, a still of another look
    let other = a.dir.join("src/other");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("warm.cube"), "LUT_3D_SIZE 2\n0 0 0.4\n1 0 0\n0 0.2 0\n1 0.9 0\n0 0 0.5\n0.2 0 0.8\n0 0.9 0.8\n1 1 0.3\n").unwrap();
    let third = fixture("c.mov", &["-f", "lavfi", "-i", "testsrc=size=320x180:rate=25,trim=end_frame=100", "-c:v", "prores_ks", "-profile:v", "0"]).unwrap();
    std::fs::copy(&third, other.join("A001.mov")).unwrap();
    let m = a.ok("media_import", json!({"paths": [other.join("A001.mov")]}))["imported"][0]["id"].as_str().unwrap().to_string();
    let c = a.ok("place", json!({"source": {"media": m, "in": "20f", "duration": "20f"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    a.ok("lut", json!({"op": "apply", "clips": [c], "lut": other.join("warm.cube")}));
    a.ok("still", json!({"op": "grab", "clip": c, "name": "one"}));
    let dress = |k: &Kit, stops: f64| {
        let first = k.p().active().unwrap().video[0].clips[0].id;
        let g = k.ok("grade_group", json!({"op": "add", "name": "Day", "clips": [format!("clip:{first}")]}))["group"].as_str().unwrap().to_string();
        let n = k.ok("grade_group", json!({"op": "grade", "group": g, "side": "after"}))["nodes"][0].as_str().unwrap().to_string();
        k.ok("param_set", json!({"target": n, "values": {"exposure": stops}}));
    };
    dress(&a, -0.8);
    // the other film: the same steps from the other recordings, so that its ids name other things
    let Some(b) = film_of(&format!("{tag}-b"), &movie2().unwrap(), &movie().unwrap()) else { return None };
    std::fs::write(b.dir.join("src/warm.cube"), "LUT_3D_SIZE 2\n1 1 1\n0 1 1\n1 0 1\n0 0 1\n1 1 0\n0 1 0\n1 0 0\n0 0 0\n").unwrap();
    b.app.engine.looks.refresh(&b.p());
    // (a file that changed is read again by whoever asks a second later)
    std::thread::sleep(std::time::Duration::from_millis(1200));
    dress(&b, 0.9);
    Some((a, b))
}
/// What the ids of a project name.
fn own(k: &Kit) -> std::collections::BTreeMap<Id, String> {

        let p = k.p();
        let s = p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).map(|c| (c.id, format!("{} of {} at {}", c.name, p.media.get(&c.media).map_or("", |m| &m.path), c.start.0)));
        p.media.values().map(|m| (m.id, m.path.clone())).chain(s).chain(p.stills.iter().map(|s| (s.id, s.image_path.clone()))).chain(p.groups.iter().map(|g| (g.id, format!("{:?}", g.post)))).collect()
}
fn stills(p: &pn_model::Project, ids: &[Id]) -> Vec<(String, Vec<u8>, usize)> {
    p.stills.iter().filter(|s| ids.contains(&s.id)).map(|s| (s.name.clone(), std::fs::read(&s.image_path).unwrap(), s.grade.nodes.len())).collect()
}
fn ids(p: &pn_model::Project) -> Vec<Id> {
    p.stills.iter().map(|s| s.id).collect()
}
fn luts(p: &pn_model::Project) -> std::collections::BTreeSet<Vec<u8>> {
        pn_commands::tools::luts::named(p).iter().map(|n| std::fs::read(&n.lut).unwrap_or_else(|e| panic!("{}: {e}", n.lut))).collect()
}
/// Two films whose ids are the same for other things, with files that have one name: a package of one is taken into the other, and each still shows what it
/// showed. Media, LUTs, groups and stills are its own; taken in again, nothing is mixed up either.
#[test]
fn ids_and_names_that_clash_are_kept_apart() {
    use pn_model::*;
    use std::collections::{BTreeMap, BTreeSet};
    let Some((a, b)) = clashing("clash") else { return };
    let frames = CLASHING;
    let (ia, ib) = (own(&a), own(&b));
    let clash = ia.iter().filter(|(id, x)| ib.get(id).is_some_and(|y| y != *x)).count();
    assert!(clash >= 6, "{clash} ids name other things: {ia:#?} {ib:#?}");
    let (pa, pb) = (a.pictures(&frames), b.pictures(&FRAMES));
    let (sa, sb) = (stills(&a.p(), &ids(&a.p())), stills(&b.p(), &ids(&b.p())));
    assert!(sa.len() == 2 && sb.len() == 1 && sa[0].0 == sb[0].0 && sa[0].1 != sa[1].1, "stills of one name");
    let f = a.dir.join("Film.pouncepkg");
    let w = a.ok("project_package", json!({"op": "write", "path": f, "media": "originals"}));
    assert_eq!(w["left_out"].as_array().unwrap().len(), 0, "{w}");
    // whose files are away: what is shown comes from the package
    std::fs::rename(a.dir.join("src"), a.dir.join("away")).unwrap();
    // on an empty profile
    let n = empty("clash-n");
    let r = n.ok("project_package", json!({"op": "restore", "path": f, "to": n.dir.join("R")}));
    assert!(r["offline"].as_array().unwrap().is_empty() && n.p().media.values().all(|m| Path::new(&m.path).starts_with(n.dir.join("R"))), "{r}");
    assert!(n.pictures(&frames) == pa, "restored: the same pictures");
    assert_eq!(stills(&n.p(), &ids(&n.p())), sa, "and stills");
    assert_eq!(luts(&n.p()).len(), 2, "two LUTs of one name");
    let names_of = |p: &Project| p.media.values().map(|m| m.path.clone()).collect::<BTreeSet<_>>().len();
    assert_eq!(names_of(&n.p()), 3, "three recordings, two of them called A001.mov");
    // into the other film
    let (before, at) = (b.p(), b.p().active_sequence);
    let r = b.ok("project_package", json!({"op": "merge", "path": f}));
    let p = b.p();
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    // what is here already by its content is used again, whatever its id and name are
    assert_eq!((p.active_sequence, r["media_added"].as_array().unwrap().len(), r["media_shared"].as_u64()), (at, 1, Some(2)), "{r}");
    assert!(b.pictures(&FRAMES) == pb, "the film that was there shows what it showed");
    let kept = |p: &Project| before.media.iter().all(|(i, m)| p.media.get(i) == Some(m)) && before.stills.iter().all(|s| p.stills.contains(s)) && before.groups.iter().all(|g| p.groups.contains(g));
    assert!(kept(&p), "and has what it had");
    let came: Vec<Id> = ids(&p).into_iter().filter(|i| !before.stills.iter().any(|s| s.id == *i)).collect();
    assert_eq!(stills(&p, &came), sa, "its stills are those of the package");
    assert_eq!(luts(&p).len(), 3, "its own LUT and two others of that name");
    let film = r["timelines"][0].as_str().unwrap().to_string();
    b.ok("timeline", json!({"op": "activate", "timeline": film}));
    assert!(b.pictures(&frames) == pa, "the film that came shows what it showed");
    // a still of it gives the look it was taken from
    let s = p.stills.iter().find(|s| came.contains(&s.id)).unwrap();
    let lut = s.grade.nodes.iter().find(|x| !x.lut.is_empty()).map(|x| x.lut.clone());
    assert!(lut.is_none_or(|l| Path::new(&l).is_file()));
    // once more: nothing that is there twice is mixed up
    let r = b.ok("project_package", json!({"op": "merge", "path": f}));
    let q = b.p();
    assert_eq!(validate::validate(&q), Vec::<String>::new());
    assert!(kept(&q) && b.pictures(&frames) == pa, "{r}");
    b.ok("timeline", json!({"op": "activate", "timeline": r["timelines"][0]}));
    assert!(b.pictures(&frames) == pa);
    b.ok("timeline", json!({"op": "activate", "timeline": format!("timeline:{at}")}));
    assert!(b.pictures(&FRAMES) == pb);
}
/// The same without media: the stills, the LUTs and what is asked of each id come from the package alone, in an empty profile and in a film whose ids and
/// names say other things; the pictures are the same as soon as the media are found.
#[test]
fn clashes_of_a_package_without_media() {
    use pn_model::*;
    let Some((a, b)) = clashing("clash-no-media") else { return };
    let (ia, ib) = (own(&a), own(&b));
    assert!(ia.iter().filter(|(id, x)| ib.get(id).is_some_and(|y| y != *x)).count() >= 6);
    let (pa, pb) = (a.pictures(&CLASHING), b.pictures(&FRAMES));
    let (sa, sb) = (stills(&a.p(), &ids(&a.p())), stills(&b.p(), &ids(&b.p())));
    assert!(sa.len() == 2 && sb.len() == 1 && sa[0].0 == sb[0].0 && sa[0].1 != sa[1].1, "stills of one name");
    let f = a.dir.join("Film.pouncepkg");
    let w = a.ok("project_package", json!({"op": "write", "path": f, "media": "none"}));
    assert_eq!(w["left_out"].as_array().unwrap().len(), 3, "the three recordings: {w}");
    let away = a.dir.join("away");
    std::fs::rename(a.dir.join("src"), &away).unwrap();
    // on an empty profile: the stills are there at once
    let n = empty("clash-no-media-n");
    let r = n.ok("project_package", json!({"op": "restore", "path": f, "to": n.dir.join("R")}));
    assert_eq!(r["offline"].as_array().unwrap().len(), 3, "{r}");
    assert_eq!(stills(&n.p(), &ids(&n.p())), sa, "stills");
    assert_eq!(luts(&n.p()).len(), 2, "two LUTs of one name");
    n.ok("media_relink", json!({"op": "auto", "folders": [away]}));
    assert!(n.p().media.values().all(|m| !m.offline) && n.pictures(&CLASHING) == pa, "the same pictures");
    // into the other film
    let (before, at) = (b.p(), b.p().active_sequence);
    let r = b.ok("project_package", json!({"op": "merge", "path": f}));
    let p = b.p();
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    assert_eq!((p.active_sequence, r["media_added"].as_array().unwrap().len(), r["media_shared"].as_u64()), (at, 1, Some(2)), "{r}");
    assert!(b.pictures(&FRAMES) == pb, "the film that was there shows what it showed");
    assert!(before.media.iter().all(|(i, m)| p.media.get(i) == Some(m)) && before.stills.iter().all(|s| p.stills.contains(s)) && before.groups.iter().all(|g| p.groups.contains(g)));
    let came: Vec<Id> = ids(&p).into_iter().filter(|i| !before.stills.iter().any(|s| s.id == *i)).collect();
    assert_eq!(stills(&p, &came), sa, "its stills are those of the package");
    assert_eq!(stills(&p, &ids(&before)), sb, "and the others what they were");
    assert_eq!(luts(&p).len(), 3, "its own LUT and two others of that name");
    b.ok("media_relink", json!({"op": "auto", "folders": [away]}));
    b.ok("timeline", json!({"op": "activate", "timeline": r["timelines"][0]}));
    assert!(b.pictures(&CLASHING) == pa, "the film that came shows what it showed");
    b.ok("timeline", json!({"op": "activate", "timeline": format!("timeline:{at}")}));
    assert!(b.pictures(&FRAMES) == pb);
}
