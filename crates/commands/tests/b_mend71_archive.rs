//! What judge 53 found of archives  1, 2, 3, 7), and what lies beside it: an archive that people went on working in, pictures of a run that are gone, effects that look at moments
//! before and behind their clip, fonts.
mod common;
use common::*;
use pn_base::*;
use pn_commands::Ctx;
use pn_model::*;
use pn_render::RenderOpts;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn person(k: &Kit, tool: &str, a: Value) -> Value {
    k.run_as(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
fn names(d: &Path) -> Vec<String> {
    fn go(root: &Path, d: &Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if e.file_type().unwrap().is_dir() { go(root, &p, out) } else { out.push(p.strip_prefix(root).unwrap().to_string_lossy().into_owned()) }
        }
    }
    let mut v = vec![];
    go(d, d, &mut v);
    v.sort();
    v
}
fn still(i: usize) -> Option<PathBuf> {
    let v = format!("testsrc2=size=160x90:rate=25,trim=start_frame={}:end_frame={},setpts=PTS-STARTPTS", i * 10, i * 10 + 1);
    fixture(&format!("j52-still{i}.png"), &["-f", "lavfi", "-i", &v, "-frames:v", "1"])
}
fn piece(i: u32) -> Option<PathBuf> {
    let v = format!("testsrc2=size=320x180:rate=25,trim=start_frame={}:end_frame={},setpts=PTS-STARTPTS", (i - 1) * 50, i * 50);
    fixture(&format!("piece{i}.mp4"), &["-f", "lavfi", "-i", &v, "-f", "lavfi", "-i", "sine=440:d=2:r=48000", "-c:v", "libx264", "-preset", "ultrafast", "-g", "25", "-c:a", "aac"])
}
fn put(from: &Path, to: PathBuf) -> PathBuf {
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::copy(from, &to).unwrap();
    to
}
fn begun(name: &str) -> (Kit, PathBuf) {
    let k = empty(name);
    let d = k.dir.join("Film");
    std::fs::create_dir_all(&d).unwrap();
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [160, 90], "path": d.join("Film.pounce")}));
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [160, 90], "video_tracks": 2}));
    (k, d)
}
fn import(k: &Kit, f: &Path, run: bool) -> String {
    let o = k.ok("media_import", json!({"paths": [f], "as_sequence": run}));
    o["imported"][0]["id"].as_str().unwrap_or_else(|| panic!("{o}")).to_string()
}
fn append(k: &Kit, id: &str) -> String {
    k.ok("place", json!({"source": {"media": id}, "mode": "append", "track": "V1"}))["video"][0].as_str().unwrap().to_string()
}
const CUBE: &str = "LUT_3D_SIZE 2\n0.1 0 0\n1 0.1 0\n0.1 0.9 0\n1 0.9 0\n0 0 0.8\n1 0 0.8\n0 0.9 0.8\n1 1 0.8\n";

// ------------------------------------------------------------------ an archive that people went on working in
/// Recordings (one of them in two files, one that only a snapshot has), a LUT, notes, another film: whatever was put into the folder of an archive and saved there is named by verify, goes along with restore,
/// and has its checksum in the new folder, where the film uses it.
#[test]
fn an_archive_that_was_worked_in() {
    let _home = Home::new();
    let (Some(a), Some(one), Some(two), Some(m)) = (movie2(), piece(1), piece(2), movie()) else { return };
    let (k, d) = begun("m71-worked");
    let id = import(&k, &put(&a, d.join("A.mp4")), false);
    append(&k, &id);
    k.ok("project", json!({"op": "save"}));
    let at = k.dir.join("Archive");
    person(&k, "project", json!({"op": "archive", "path": at}));
    // (what nobody has worked in has nothing more)
    let v = k.ok("project_package", json!({"op": "verify", "path": at}));
    assert!(v["intact"] == true && v["added"].is_null() && v["elsewhere"].is_null(), "{v}");
    k.ok("project", json!({"op": "open", "path": at.join("Film.pounce")}));
    let then = import(&k, &put(&m, at.join("Media/only then.mov")), false);
    append(&k, &then);
    let frames = [0, 100, 210, 240, 280];
    let first = k.pictures(&frames);
    k.ok("snapshot", json!({"op": "add", "name": "First"}));
    let last = k.p().active().unwrap().video[0].clips.last().unwrap().id;
    k.ok("edit", json!({"op": "delete", "clips": [format!("clip:{last}")]}));
    k.ok("media_set", json!({"op": "remove", "ids": [then]}));
    std::fs::create_dir_all(at.join("LUTs")).unwrap();
    std::fs::write(at.join("LUTs/new.cube"), CUBE).unwrap();
    put(&two, at.join("Media/card/GX020123.MP4"));
    let new = import(&k, &put(&one, at.join("Media/card/GX010123.MP4")), false);
    let c = append(&k, &new);
    k.ok("lut", json!({"op": "apply", "clips": [c], "lut": at.join("LUTs/new.cube")}));
    std::fs::write(at.join("notes.txt"), "what the client said").unwrap();
    std::fs::write(at.join(".hidden"), "x").unwrap();
    std::fs::write(k.dir.join("secret.txt"), "x").unwrap();
    std::os::unix::fs::symlink(k.dir.join("secret.txt"), at.join("outside.txt")).unwrap();
    std::os::unix::fs::symlink("card/GX010123.MP4", at.join("Media/link.MP4")).unwrap();
    k.ok("project", json!({"op": "save"}));
    k.ok("marker", json!({"op": "add", "at": "1f", "name": "x"}));
    k.ok("project", json!({"op": "save"}));
    let was = k.pictures(&frames);
    k.ok("project", json!({"op": "save_as", "path": at.join("Film 2.pounce")}));
    k.ok("project", json!({"op": "close"}));

    let added = ["Film 2.pounce", "LUTs/new.cube", "Media/card/GX010123.MP4", "Media/card/GX020123.MP4", "Media/only then.mov", "notes.txt"];
    let v = k.ok("project_package", json!({"op": "verify", "path": at}));
    assert!(v["intact"] == true && v["added"] == json!(added) && v["elsewhere"] == json!(["outside.txt"]), "{v}");
    let back = k.dir.join("Back");
    let r = k.ok("project_package", json!({"op": "restore", "path": at, "to": back, "open": false}));
    assert!(r["added"] == json!(added) && r["offline"] == json!([]) && r["left_out"].to_string().contains("outside.txt"), "{r}");
    let there = names(&back);
    assert!(added.iter().all(|n| there.iter().any(|f| f == n)) && there.iter().any(|f| f.starts_with(".Film.pounce.saves/") && f.ends_with(".pounce")) && back.join("Media/link.MP4").is_file(), "{there:?}");
    assert!(!there.iter().any(|f| f == ".hidden" || f == "outside.txt" || f.ends_with(".lock")), "{there:?}");
    // the new one has checksums of what the film uses (and of none that people write in)
    let v = k.ok("project_package", json!({"op": "verify", "path": back}));
    assert!(v["intact"] == true && v["added"] == json!(["Film 2.pounce", "notes.txt"]), "{v}");
    for f in ["LUTs/new.cube", "Media/only then.mov", "Media/card/GX020123.MP4"] {
        let mut b = std::fs::read(back.join(f)).unwrap();
        let i = b.len() / 2;
        b[i] ^= 1;
        std::fs::write(back.join(f), &b).unwrap();
        let v = k.ok("project_package", json!({"op": "verify", "path": back}));
        assert!(v["intact"] == false && v["damaged"][0]["file"] == f, "{f}: {v}");
        b[i] ^= 1;
        std::fs::write(back.join(f), &b).unwrap();
    }
    // both of them, with nothing else on this Mac
    std::fs::rename(&at, k.dir.join("gone")).unwrap();
    std::fs::rename(&d, k.dir.join("gone too")).unwrap();
    let t = empty("m71-worked-there");
    t.ok("project", json!({"op": "open", "path": back.join("Film.pounce")}));
    let other = |now: Vec<Vec<u8>>, was: &[Vec<u8>]| now.iter().zip(was).enumerate().filter(|(_, (a, b))| a != b).map(|x| x.0).collect::<Vec<_>>();
    assert_eq!(other(t.pictures(&frames), &was), Vec::<usize>::new());
    t.ok("snapshot", json!({"op": "restore", "id": "First"}));
    assert_eq!(other(t.pictures(&frames), &first), Vec::<usize>::new(), "the snapshot");
    t.ok("project", json!({"op": "open", "path": back.join("Film 2.pounce"), "discard": true}));
    assert_eq!(other(t.pictures(&frames), &was), Vec::<usize>::new(), "the other film");
}
/// A film that was saved in its archive names its files by where that lay: restored, it uses its own, also while the archive is still there; and when the new folder is moved, its LUTs and models come too.
#[test]
fn a_restored_film_uses_what_lies_with_it() {
    let _home = Home::new();
    let Some(a) = movie2() else { return };
    let (k, d) = begun("m71-own");
    let id = import(&k, &put(&a, d.join("A.mp4")), false);
    let clip = append(&k, &id);
    std::fs::write(d.join("warm.cube"), CUBE).unwrap();
    k.ok("lut", json!({"op": "apply", "clips": [clip], "lut": d.join("warm.cube")}));
    let model = d.join("model/m.obj");
    std::fs::create_dir_all(d.join("model")).unwrap();
    std::fs::write(&model, "mtllib m.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nusemtl a\nf 1 2 3\n").unwrap();
    std::fs::write(d.join("model/m.mtl"), "newmtl a\nKd 1 0 0\n").unwrap();
    let c = k.ok("comp", json!({"op": "create", "clips": [clip], "name": "Things"}));
    let comp = c["comp"].as_str().or(c["comps"][0].as_str()).unwrap_or_else(|| panic!("{c}")).to_string();
    k.ok("comp", json!({"op": "add", "comp": comp, "kind": "3d.model", "values": {"path": model}}));
    k.ok("project", json!({"op": "save"}));
    let at = k.dir.join("Archive");
    let o = person(&k, "project", json!({"op": "archive", "path": at}));
    k.ok("project", json!({"op": "open", "path": at.join("Film.pounce")}));
    k.ok("marker", json!({"op": "add", "at": "1f", "name": "x"}));
    k.ok("project", json!({"op": "save"}));
    k.ok("project", json!({"op": "close"}));
    let places = |k: &Kit| -> Vec<String> { pn_model::places::list(&k.p()).into_keys().filter(|x| x.0.read()).map(|x| x.1).collect() };
    let lie = |k: &Kit, d: &Path| {
        let v = places(k);
        assert!(v.len() >= 3 && v.iter().all(|s| Path::new(s).starts_with(d) && Path::new(s).exists()), "{v:?} in {}: {o}", d.display());
    };
    k.ok("project_package", json!({"op": "restore", "path": at, "to": k.dir.join("Back")}));
    lie(&k, &k.dir.join("Back"));
    k.ok("marker", json!({"op": "add", "at": "2f", "name": "y"}));
    k.ok("project", json!({"op": "save"}));
    k.ok("project", json!({"op": "close"}));
    std::fs::rename(&at, k.dir.join("gone")).unwrap();
    std::fs::rename(&d, k.dir.join("gone too")).unwrap();
    std::fs::rename(k.dir.join("Back"), k.dir.join("Moved")).unwrap();
    k.ok("project", json!({"op": "open", "path": k.dir.join("Moved/Film.pounce")}));
    lie(&k, &k.dir.join("Moved"));
}
/// What people use in an archive from elsewhere is not in it, and what they put there may be gone again: both are said.
#[test]
fn what_an_archive_has_not_is_said() {
    let _home = Home::new();
    let (Some(a), Some(b), Some(m)) = (movie2(), piece(1), movie()) else { return };
    let (k, d) = begun("m71-elsewhere");
    let id = import(&k, &put(&a, d.join("A.mp4")), false);
    append(&k, &id);
    k.ok("project", json!({"op": "save"}));
    let at = k.dir.join("Archive");
    person(&k, "project", json!({"op": "archive", "path": at}));
    k.ok("project", json!({"op": "open", "path": at.join("Film.pounce")}));
    let far = put(&b, k.dir.join("Other disk/far.mp4"));
    for f in [&far, &put(&m, at.join("Media/later.mov"))] {
        let id = import(&k, f, false);
        append(&k, &id);
    }
    std::fs::write(k.dir.join("Other disk/far.cube"), CUBE).unwrap();
    let c = k.p().active().unwrap().video[0].clips[0].id;
    k.ok("lut", json!({"op": "apply", "clips": [format!("clip:{c}")], "lut": k.dir.join("Other disk/far.cube")}));
    k.ok("project", json!({"op": "save"}));
    k.ok("project", json!({"op": "close"}));
    let v = k.ok("project_package", json!({"op": "verify", "path": at}));
    assert!(v["intact"] == true && v["added"] == json!(["Media/later.mov"]) && v["elsewhere_files"] == 2 && v["elsewhere"].to_string().contains("far.mp4") && v["elsewhere"].to_string().contains("far.cube"), "{v}");
    let r = k.ok("project_package", json!({"op": "restore", "path": at, "to": k.dir.join("Back"), "open": false}));
    assert!(r["left_out"].as_array().unwrap().iter().any(|l| l["what"] == "far.mp4" && l["why"].as_str().unwrap().contains(far.to_str().unwrap())) && far.is_file(), "{r}");
    std::fs::rename(at.join("Media/later.mov"), k.dir.join("later.mov")).unwrap();
    let v = k.ok("project_package", json!({"op": "verify", "path": at}));
    assert!(v["intact"] == false && v["damaged"] == json!([{"file": "Media/later.mov", "why": "the project uses it, and it is not there"}]), "{v}");
}

// ------------------------------------------------------------------ pictures of a run
#[test]
fn pictures_that_are_not_there() {
    let _home = Home::new();
    let (k, d) = begun("m71-gaps");
    let lapse = d.join("lapse");
    for i in (1..=12).filter(|i| *i != 4) {
        let Some(f) = still(i % 6 + 1) else { return };
        put(&f, lapse.join(format!("r_{i:04}.png")));
    }
    let run = import(&k, &lapse.join("r_0001.png"), true);
    append(&k, &run);
    k.ok("project", json!({"op": "save"}));
    let said = |o: &Value| -> Vec<String> { o["left_out"].as_array().unwrap().iter().filter_map(|l| l["why"].as_str()).map(str::to_string).collect() };
    let never = "1 of its 12 pictures were not there when it was imported: r_0004.png";
    let o = person(&k, "project", json!({"op": "archive", "path": k.dir.join("Archive 1")}));
    assert_eq!(said(&o), [never], "{o}");
    // (the first one too: a run is called by it)
    for i in [1, 6, 7, 8, 11] {
        std::fs::rename(lapse.join(format!("r_{i:04}.png")), k.dir.join(format!("{i}.png"))).unwrap()
    }
    let lost = "5 of its 12 pictures are not there any more: r_0001.png, r_0006.png – r_0008.png, r_0011.png";
    let o = person(&k, "project", json!({"op": "archive", "path": k.dir.join("Archive 2")}));
    assert_eq!(said(&o), [never, lost], "{o}");
    let o = k.ok("media_manage", json!({"op": "copy", "to": k.dir.join("Copies"), "ids": [run]}));
    assert!(o["failed"].to_string().contains(lost), "{o}");
    // one that is away altogether is said once
    let (k, d) = begun("m71-away");
    for i in 1..=6 {
        let Some(f) = still(i) else { return };
        put(&f, d.join(format!("lapse/r_{i:04}.png")));
    }
    let run = import(&k, &d.join("lapse/r_0001.png"), true);
    append(&k, &run);
    std::fs::rename(d.join("lapse"), k.dir.join("away")).unwrap();
    let o = person(&k, "project", json!({"op": "archive", "path": k.dir.join("Archive")}));
    assert!(said(&o).len() == 1 && !o["left_out"].to_string().contains("of its"), "{o}");
}

// ------------------------------------------------------------------ cut to what is used
fn rendered(k: &Kit, frames: &[i64], eye: u8) -> Vec<Vec<u8>> {
    let p = k.p();
    let s = p.active().unwrap().clone();
    let one = |f: &i64| {
        pn_gpu::autorelease(|| {
            let i = k.app.engine.render_frame(&s, s.rate.from_frame(*f), &RenderOpts { eye, ..RenderOpts::new(s.width, s.height) }).unwrap();
            i.px.iter().flatten().flat_map(|x| x.to_bits().to_ne_bytes()).collect()
        })
    };
    frames.iter().map(one).collect()
}
fn change(k: &Kit, f: impl Fn(&mut Clip)) {
    k.app
        .engine
        .doc
        .edit("x", "", |p| {
            let id = p.active_sequence;
            for t in p.seq_mut(id)?.tracks_mut() {
                for c in &mut Arc::make_mut(t).clips {
                    f(Arc::make_mut(c))
                }
            }
            Ok(())
        })
        .unwrap();
}
/// Effects of several moments, however fast their clip runs, in either direction, in its group: where media are cut to what is used, every picture stays the same; and they are cut.
#[test]
fn effects_of_several_moments_with_handles() {
    let Some(a) = movie() else { return };
    let all: Vec<(&str, Value, &dyn Fn(&mut Clip))> = vec![
        ("echo", json!({"frames": 3, "spacing": 20, "ahead": true, "decay": 90}), &|_| {}),
        ("echo", json!({"frames": 4, "spacing": 10, "decay": 90}), &|c| c.speed = 2.0),
        ("echo", json!({"frames": 4, "spacing": 10, "decay": 90}), &|c| c.reverse = true),
        ("smear", json!({"frames": 24, "centered": true}), &|c| c.speed = 4.0),
        ("stop_motion", json!({"hold": 60, "offset": 45}), &|_| {}),
        ("time_displace", json!({"frames": 24}), &|c| c.enabled = true),
        ("remove", json!({"what": "outlines", "fill": "other_frames", "frames": 60, "looks": 8}), &|_| {}),
        ("noise_reduction", json!({"frames": 3, "t_luma": 100, "t_chroma": 100, "motion": 100}), &|c| c.speed = 4.0),
        ("flicker_removal", json!({"strength": 100, "lock": true, "reference": 3.0}), &|_| {}),
    ];
    let mut bad = vec![];
    for (i, (kind, values, f)) in all.iter().enumerate() {
        for grouped in [false, true] {
            let _home = Home::new();
            let (k, d) = begun(&format!("m71-far-{i}-{grouped}"));
            let id = import(&k, &put(&a, d.join("A.mov")), false);
            let c = k.ok("place", json!({"source": {"media": id, "in": "100f", "duration": "20f"}, "mode": "append", "track": "V1"}))["video"][0].as_str().unwrap().to_string();
            k.ok("fx", json!({"op": "add", "target": c, "type": kind, "values": values}));
            change(&k, f);
            // (what is taken away lies in an outline)
            if *kind == "remove" {
                k.app
                    .engine
                    .doc
                    .edit("x", "", |p| {
                        let (id, s) = (p.new_id(), p.active_sequence);
                        for t in p.seq_mut(s)?.tracks_mut() {
                            for e in Arc::make_mut(t).clips.iter_mut().flat_map(|c| &mut Arc::make_mut(c).fx) {
                                e.masks = vec![Arc::new(vector::VShape::new(id, [(0.3, 0.3), (0.7, 0.3), (0.7, 0.7), (0.3, 0.7)].map(|p| vector::VPoint::corner(p.0, p.1)).to_vec()))]
                            }
                        }
                        Ok(())
                    })
                    .unwrap();
            }
            if grouped {
                k.app
                    .engine
                    .doc
                    .edit("x", "", |p| {
                        let (g, s) = (p.new_id(), p.active_sequence);
                        let mut fx = vec![];
                        for t in p.seq_mut(s)?.tracks_mut() {
                            for c in &mut Arc::make_mut(t).clips {
                                let c = Arc::make_mut(c);
                                (c.group, fx) = (g, if c.fx.is_empty() { fx } else { std::mem::take(&mut c.fx) })
                            }
                        }
                        p.groups.push(GradeGroup { id: g, name: "G".into(), fx, ..Default::default() });
                        Ok(())
                    })
                    .unwrap();
            }
            let frames = [0, 1, 2, 5, 9, 10, 18, 19];
            let was = k.pictures(&frames);
            let o = k.ok("media_manage", json!({"op": "copy", "to": k.dir.join("Cut"), "handles": "0f"}));
            let other: Vec<i64> = k.pictures(&frames).iter().zip(&was).zip(frames).filter(|x| x.0.0 != x.0.1).map(|x| x.1).collect();
            let part = o["linked"][0]["part_s"].clone();
            println!("{kind} {grouped}: {part}");
            if !other.is_empty() || !part.is_array() {
                bad.push(format!("{kind} {values}, in a group: {grouped}: other pictures at {other:?}, cut to {part}: {o}"))
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// A recording whose right eye is another recording is cut: the right eye sees what it saw.
#[test]
fn the_right_eye_of_what_is_cut() {
    let (Some(a), Some(b)) = (movie(), fixture("m71-right.mov", &["-f", "lavfi", "-i", "testsrc=size=320x180:rate=25,trim=end_frame=250,format=yuv422p10le", "-c:v", "prores_ks", "-profile:v", "1"])) else { return };
    for how in ["copy", "archive"] {
        let _home = Home::new();
        let (k, d) = begun(&format!("m71-eyes-{how}"));
        let (l, r) = (import(&k, &put(&a, d.join("L.mov")), false), import(&k, &put(&b, d.join("R.mov")), false));
        k.ok("immersive", json!({"op": "pair", "left": l, "right": r}));
        k.app.engine.doc.edit("x", "", |p| Ok(p.seq_mut(p.active_sequence)?.stereo = true)).unwrap();
        k.ok("place", json!({"source": {"media": l, "in": "100f", "duration": "20f"}, "mode": "append", "track": "V1"}));
        k.ok("project", json!({"op": "save"}));
        let frames = [0, 7, 19];
        let was = [1, 2].map(|e| rendered(&k, &frames, e));
        assert!(was[0] != was[1], "both eyes see the same");
        let o = if how == "copy" {
            let o = k.ok("media_manage", json!({"op": "copy", "to": k.dir.join("Cut"), "handles": "5f"}));
            assert!(k.dir.join("Cut/R.mov").is_file() && o["linked"].as_array().unwrap().iter().any(|l| l["part_s"].is_array()), "{o}");
            o
        } else {
            let o = k.ok("project_package", json!({"op": "archive", "path": k.dir.join("Archive"), "handles": "5f"}));
            k.ok("project", json!({"op": "open", "path": k.dir.join("Archive/Film.pounce")}));
            o
        };
        assert!([1, 2].map(|e| rendered(&k, &frames, e)) == was, "{how}: {o}");
    }
}

// ------------------------------------------------------------------ fonts
/// A font in a group of a composition, and one that a clip gives what a composition publishes: both are named, and the check before a render says which is not installed.
#[test]
fn fonts_of_compositions() {
    let _home = Home::new();
    let Some(a) = movie2() else { return };
    let (k, d) = begun("m71-fonts");
    let id = import(&k, &put(&a, d.join("A.mp4")), false);
    let clip = append(&k, &id);
    let c = k.ok("comp", json!({"op": "create", "clips": [clip], "name": "Words"}));
    let comp = c["comp"].as_str().or(c["comps"][0].as_str()).unwrap_or_else(|| panic!("{c}")).to_string();
    k.ok("comp", json!({"op": "add", "comp": comp, "kind": "shape.text", "values": {"text": "Hallo", "font": "No Such Font 71"}}));
    let g: Id = comp.trim_start_matches("comp:").parse().unwrap();
    // (what it publishes, and the clip gives another value)
    k.app
        .engine
        .doc
        .edit("x", "", |p| {
            let (s, comps) = (p.active_sequence, &mut p.comps);
            let x = Arc::make_mut(comps.get_mut(&g).unwrap());
            let node = x.nodes.iter().find(|n| n.kind == "shape.text").unwrap().id;
            x.published.push(Published { id: "words".into(), name: "Words".into(), node, param: "font".into(), ..Default::default() });
            for t in p.seq_mut(s)?.tracks_mut() {
                for c in &mut Arc::make_mut(t).clips {
                    let c = Arc::make_mut(c);
                    if c.comp == g {
                        c.gen_params.set_text("words", "No Such Font 72")
                    }
                    c.fx.iter_mut().filter(|f| f.comp == g).for_each(|f| f.params.set_text("words", "No Such Font 72"))
                }
            }
            Ok(())
        })
        .unwrap();
    k.ok("project", json!({"op": "save"}));
    let o = person(&k, "project", json!({"op": "archive", "path": k.dir.join("Archive")}));
    for f in ["No Such Font 71", "No Such Font 72"] {
        assert!(o["fonts"].to_string().contains(f), "{f}: {o}");
    }
    let p = k.p();
    let s = p.active().unwrap();
    let said: Vec<String> = pn_engine::needs::findings(&p, s, Time::ZERO, s.duration(), true, true).into_iter().map(|f| f.message).collect();
    assert!(said.iter().any(|m| m.contains("No Such Font 72")) && !said.iter().any(|m| m.contains("No Such Font 71")), "{said:?}");
}
