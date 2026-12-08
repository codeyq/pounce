//! b-mend70: an archive loses nothing (what judge 52 found, and what lies beside it). A named state is a film too; what is read together lies together, whoever else names a part of it; an archive is opened as
//! another Mac would open it before anybody is told that it is done.
mod common;
use common::*;
use pn_base::*;
use pn_commands::Ctx;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const CUBE: &str = "LUT_3D_SIZE 2\n0.1 0 0\n1 0.1 0\n0.1 0.9 0\n1 0.9 0\n0 0 0.8\n1 0 0.8\n0 0.9 0.8\n1 1 0.8\n";

fn person(k: &Kit, tool: &str, a: Value) -> Value {
    k.run_as(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
fn said(o: &Value) -> String {
    ["warnings", "left_out", "fonts", "failed"].map(|k| o[k].to_string()).join(" ")
}
/// Every file below a folder, by its way below it.
fn names(d: &Path) -> Vec<String> {
    fn go(root: &Path, d: &Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()) {
            if e.is_dir() { go(root, &e, out) } else { out.push(e.strip_prefix(root).unwrap().to_string_lossy().into_owned()) }
        }
    }
    let mut v = vec![];
    go(d, d, &mut v);
    v.sort();
    v
}
fn still(i: usize) -> Option<PathBuf> {
    let v = format!("testsrc2=size=160x90:rate=25,trim=start_frame={}:end_frame={},setpts=PTS-STARTPTS", i * 10, i * 10 + 1);
    fixture(&format!("m70-still{i}.png"), &["-f", "lavfi", "-i", &v, "-frames:v", "1"])
}
fn piece(i: u32) -> Option<PathBuf> {
    let v = format!("testsrc2=size=320x180:rate=25,trim=start_frame={}:end_frame={},setpts=PTS-STARTPTS", (i - 1) * 50, i * 50);
    fixture(&format!("piece{i}.mp4"), &["-f", "lavfi", "-i", &v, "-f", "lavfi", "-i", "sine=440:d=2:r=48000", "-c:v", "libx264", "-preset", "ultrafast", "-g", "25", "-c:a", "aac"])
}
fn begun(name: &str) -> (Kit, PathBuf) {
    let k = empty(name);
    let d = k.dir.join("Film");
    std::fs::create_dir_all(&d).unwrap();
    k.ok("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [160, 90], "path": d.join("Film.pounce")}));
    k.ok("timeline", json!({"op": "create", "name": "Cut", "rate": "25", "size": [160, 90], "video_tracks": 1}));
    (k, d)
}
fn import(k: &Kit, f: &Path, run: bool) -> String {
    let o = k.ok("media_import", json!({"paths": [f], "as_sequence": run}));
    o["imported"][0]["id"].as_str().unwrap_or_else(|| panic!("{o}")).to_string()
}
fn append(k: &Kit, id: &str) -> String {
    k.ok("place", json!({"source": {"media": id}, "mode": "append", "track": "V1"}))["video"][0].as_str().unwrap().to_string()
}
fn put(from: &Path, to: PathBuf) -> PathBuf {
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::copy(from, &to).unwrap();
    to
}
fn text(t: &str, to: PathBuf) -> PathBuf {
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::write(&to, t).unwrap();
    to
}
/// A folder is moved, and the film in it opened with another library.
fn moved(from: &Path, to: &Path, name: &str) -> (Kit, Home) {
    std::fs::rename(from, to).unwrap();
    let home = Home::new();
    let t = empty(name);
    t.ok("project", json!({"op": "open", "path": to.join("Film.pounce")}));
    (t, home)
}
fn lies_in(p: &Project, d: &Path) -> Vec<String> {
    places::list(p).into_keys().filter(|x| x.0.read() && !Path::new(&x.1).starts_with(d)).map(|x| x.1).collect()
}

// ------------------------------------------------------------------ named states
/// A film that has had more than it has: the first of its states shows a recording, a run of pictures and a LUT that it has not any more. What it was in each, and what it is.
struct Had {
    k: Kit,
    d: PathBuf,
    first: Vec<Vec<u8>>,
    then: Vec<Vec<u8>>,
    now: Vec<Vec<u8>>,
}
const FRAMES_OF_IT: [i64; 6] = [0, 199, 200, 249, 251, 255];
fn had(name: &str) -> Option<Had> {
    let (k, d) = begun(name);
    let (a, b) = (put(&movie2()?, d.join("cam/A.mp4")), put(&piece(1)?, d.join("cam/B.mp4")));
    for i in 1..=6 {
        put(&still(i)?, d.join(format!("run/r_{i:04}.png")));
    }
    let lut = text(CUBE, d.join("luts/first.cube"));
    let ids = [import(&k, &a, false), import(&k, &b, false), import(&k, &d.join("run/r_0001.png"), true)];
    let clips: Vec<String> = ids.iter().map(|i| append(&k, i)).collect();
    k.ok("lut", json!({"op": "apply", "clips": [clips[1]], "lut": lut}));
    let first = k.pictures(&FRAMES_OF_IT);
    k.ok("snapshot", json!({"op": "add", "name": "First cut"}));
    // the run goes, then the rest
    k.ok("edit", json!({"op": "delete", "clips": [clips[2]]}));
    k.ok("media_set", json!({"op": "remove", "ids": [ids[2]]}));
    let then = k.pictures(&FRAMES_OF_IT[..4]);
    k.ok("snapshot", json!({"op": "add", "name": "Second cut"}));
    k.ok("edit", json!({"op": "delete", "clips": [clips[1]]}));
    k.ok("media_set", json!({"op": "remove", "ids": [ids[1]]}));
    let now = k.pictures(&FRAMES_OF_IT[..2]);
    k.ok("project", json!({"op": "save"}));
    assert_eq!(k.p().media.len(), 1);
    Some(Had { k, d, first, then, now })
}
/// The film is what it is, and in each of its states what it was; everything that they name lies in `at`.
#[track_caller]
fn is_as_it_was(h: &Had, t: &Kit, at: &Path, when: &str) {
    assert!(h.now == t.pictures(&FRAMES_OF_IT[..2]), "{when}: the film");
    for (state, frames, was) in [("First cut", &FRAMES_OF_IT[..], &h.first), ("Second cut", &FRAMES_OF_IT[..4], &h.then)] {
        t.ok("snapshot", json!({"op": "restore", "id": state}));
        let p = t.p();
        let away: Vec<&str> = p.media.values().filter(|m| m.offline).map(|m| m.path.as_str()).collect();
        assert!(away.is_empty(), "{when}, {state}: {away:?}");
        assert_eq!(lies_in(&p, at), [""; 0], "{when}, {state}");
        assert!(*was == t.pictures(frames), "{when}, {state}: other pictures");
        t.ok("history", json!({"op": "undo"}));
    }
    assert!(h.now == t.pictures(&FRAMES_OF_IT[..2]), "{when}: the film again");
}
#[test]
fn a_named_state_is_a_film_too() {
    let home = Home::new();
    let Some(h) = had("m70-states") else { return };
    let o = person(&h.k, "project", json!({"op": "archive", "path": h.k.dir.join("Archive")}));
    assert_eq!(o["left_out"], json!([]), "{o}");
    let files = names(&h.k.dir.join("Archive"));
    for f in ["Media/A.mp4", "Media/B.mp4", "Media/r_0001/r_0006.png", "LUTs/first.cube"] {
        assert!(files.iter().any(|x| x == f), "{f}: {files:?}")
    }
    // on this Mac, with the originals where they were, it is the archive's own
    h.k.ok("project", json!({"op": "close"}));
    let same = empty("m70-states-here");
    same.ok("project", json!({"op": "open", "path": h.k.dir.join("Archive/Film.pounce")}));
    is_as_it_was(&h, &same, &h.k.dir.join("Archive"), "here");
    same.ok("project", json!({"op": "close", "discard": true}));
    // elsewhere
    std::fs::rename(&h.d, h.k.dir.join("Wiped")).unwrap();
    drop(home);
    let one = h.k.dir.join("One");
    let (t, home) = moved(&h.k.dir.join("Archive"), &one, "m70-states-one");
    is_as_it_was(&h, &t, &one, "on another Mac");
    // worked on there, saved, and the folder moved again
    t.ok("marker", json!({"op": "add", "at": "20f", "name": "later"}));
    t.ok("project", json!({"op": "save"}));
    assert_eq!(t.ok("project_package", json!({"op": "verify", "path": one}))["intact"], true);
    // handed on as an archive of its own
    let o = person(&t, "project", json!({"op": "archive", "path": h.k.dir.join("Again")}));
    assert_eq!(o["left_out"], json!([]), "{o}");
    t.ok("project", json!({"op": "close"}));
    drop(home);
    let two = h.k.dir.join("Two");
    let (t, home) = moved(&one, &two, "m70-states-two");
    is_as_it_was(&h, &t, &two, "saved and moved");
    // saved in another folder, without its media
    let away = h.k.dir.join("Desk");
    std::fs::create_dir_all(&away).unwrap();
    t.ok("project", json!({"op": "save_as", "path": away.join("Film.pounce")}));
    is_as_it_was(&h, &t, &two, "saved elsewhere");
    t.ok("project", json!({"op": "close", "discard": true}));
    drop(home);
    let t = empty("m70-states-desk");
    let _home = Home::new();
    t.ok("project", json!({"op": "open", "path": away.join("Film.pounce")}));
    is_as_it_was(&h, &t, &two, "opened there");
    t.ok("project", json!({"op": "close", "discard": true}));
    std::fs::rename(&two, h.k.dir.join("Two, away")).unwrap();
    let three = h.k.dir.join("Three");
    let (t, _home) = moved(&h.k.dir.join("Again"), &three, "m70-states-three");
    is_as_it_was(&h, &t, &three, "an archive of an archive");
}
/// What is not there for a state is said by its name, and which state it is of; what is damaged stays as it is.
#[test]
fn what_a_state_lacks_is_said() {
    let _home = Home::new();
    let Some(h) = had("m70-lacks") else { return };
    std::fs::remove_file(h.d.join("cam/B.mp4")).unwrap();
    std::fs::remove_file(h.d.join("run/r_0004.png")).unwrap();
    std::fs::remove_file(h.d.join("luts/first.cube")).unwrap();
    let o = person(&h.k, "project", json!({"op": "archive", "path": h.k.dir.join("Archive")}));
    let said = o["left_out"].to_string();
    assert!(said.contains("B.mp4") && said.contains("first.cube") && said.contains("First cut"), "{o:#}");
    // without media nothing is said of each
    let o = person(&h.k, "project", json!({"op": "archive", "path": h.k.dir.join("Light"), "media": false}));
    assert!(!o["left_out"].to_string().contains("B.mp4"), "{o:#}");
    // one that is damaged
    h.k.app.engine.doc.edit("Damage", "", |p: &mut Project| {
        p.snapshots[1].hash = "0000000000000000".into();
        Ok(())
    }).unwrap();
    let o = person(&h.k, "project", json!({"op": "archive", "path": h.k.dir.join("Damaged")}));
    assert!(o["left_out"].to_string().contains("Second cut"), "{o:#}");
    let p = pn_model::serialize::load_project(&h.k.dir.join("Damaged/Film.pounce")).unwrap();
    assert_eq!((p.snapshots.len(), named::readable(&p.snapshots).len()), (2, 1));
}
/// A package for others has no states, and none of what only they name.
#[test]
fn a_package_has_nothing_of_the_states() {
    let _home = Home::new();
    let Some(h) = had("m70-package") else { return };
    let o = h.k.ok("project_package", json!({"op": "write", "path": h.k.dir.join("Film.pouncepkg"), "media": "originals"}));
    let l = h.k.ok("project_package", json!({"op": "contents", "path": h.k.dir.join("Film.pouncepkg")}))["list"].to_string();
    assert!(l.contains("A.mp4") && !l.contains("B.mp4") && !l.contains("first.cube") && o["left_out"].to_string().contains("First cut"), "{l} {o}");
}
/// Movies are cut to what is used: by the film, and by each of its states.
#[test]
fn a_state_has_its_part_of_a_movie_that_is_cut() {
    let home = Home::new();
    let Some(mov) = movie() else { return };
    let size = |with: bool| {
        let (k, d) = begun(&format!("m70-cut-{with}"));
        let a = import(&k, &put(&mov, d.join("A.mov")), false);
        let place = |from: &str| k.ok("place", json!({"source": {"media": a, "in": from, "duration": "20f"}, "mode": "append", "track": "V1"}))["video"][0].as_str().unwrap().to_string();
        let c = place("100f");
        let was = k.pictures(&[0, 10, 19]);
        if with {
            k.ok("snapshot", json!({"op": "add", "name": "First cut"}));
        }
        k.ok("edit", json!({"op": "delete", "clips": [c]}));
        place("140f");
        let now = k.pictures(&[0, 10, 19]);
        k.ok("project", json!({"op": "save"}));
        k.ok("project_package", json!({"op": "archive", "path": k.dir.join("Archive"), "handles": "5f"}));
        (k, d, was, now)
    };
    let (k, ..) = size(false);
    let alone = std::fs::metadata(k.dir.join("Archive/Media/A.mov")).unwrap().len();
    let (k, d, was, now) = size(true);
    let both = std::fs::metadata(k.dir.join("Archive/Media/A.mov")).unwrap().len();
    let whole = std::fs::metadata(&mov).unwrap().len();
    assert!(alone < both && both < whole, "{alone} {both} {whole}");
    k.ok("project", json!({"op": "close"}));
    std::fs::rename(&d, k.dir.join("Wiped")).unwrap();
    drop(home);
    let (t, _home) = moved(&k.dir.join("Archive"), &k.dir.join("One"), "m70-cut-there");
    assert!(now == t.pictures(&[0, 10, 19]));
    t.ok("snapshot", json!({"op": "restore", "id": "First cut"}));
    assert!(was == t.pictures(&[0, 10, 19]));
}
/// A film and its media in a folder that is moved; media that are moved out of it: no archive at all. The states go with it.
#[test]
fn a_state_finds_what_was_moved() {
    let home = Home::new();
    let Some(h) = had("m70-moved") else { return };
    h.k.ok("project", json!({"op": "close"}));
    drop(home);
    let two = h.k.dir.join("Two");
    let (t, _home) = moved(&h.d, &two, "m70-moved-two");
    is_as_it_was(&h, &t, &two, "the folder was moved");
    // (A.mp4 goes: the states know it as the same)
    person(&t, "media_manage", json!({"op": "move", "to": h.k.dir.join("Elsewhere")}));
    assert!(!two.join("cam/A.mp4").exists());
    is_as_it_was(&h, &t, &h.k.dir, "the recording was moved");
}

// ------------------------------------------------------------------ what is read together
/// A texture of a model is in the pool as well, a table of a configuration of OpenColorIO is the LUT of a grade, deep pictures are a run of the pool: each is there with the others that it is read with.
#[test]
fn what_is_read_together_lies_together() {
    let home = Home::new();
    let (Some(png), Some(exr)) = (still(1), fixture("one.exr", &["-f", "lavfi", "-i", "testsrc2=size=32x18", "-frames:v", "1"])) else { return };
    let (k, d) = begun("m70-together");
    let model = text("mtllib m.mtl\nv 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 0 1\nusemtl a\nf 1/1 2/2 3/3\n", d.join("model/m.obj"));
    text("newmtl a\nKd 1 1 1\nmap_Kd skin.png\n", d.join("model/m.mtl"));
    let skin = put(&png, d.join("model/skin.png"));
    const OCIO: &str = "ocio_profile_version: 2\nsearch_path: .\nroles:\n  default: raw\n  scene_linear: raw\ndisplays:\n  sRGB:\n    - !<View> {name: Raw, colorspace: raw}\nactive_displays: []\nactive_views: []\ncolorspaces:\n  - !<ColorSpace>\n    name: raw\n    isdata: true\n  - !<ColorSpace>\n    name: show\n    to_scene_reference: !<FileTransform> {src: show.cube, interpolation: linear}\n";
    let config = text(OCIO, d.join("ocio/config.ocio"));
    let show = text(CUBE, d.join("ocio/show.cube"));
    for i in 1..=3 {
        put(&exr, d.join(format!("deep/d.{i:04}.exr")));
    }
    let deep = d.join("deep/d.####.exr");
    let c = append(&k, &import(&k, &skin, false));
    import(&k, &d.join("deep/d.0001.exr"), true);
    k.ok("lut", json!({"op": "apply", "clips": [c], "lut": show}));
    k.ok("color_manage", json!({"op": "ocio", "config": config}));
    k.ok("color_manage", json!({"op": "set", "values": {"drt": "pounce2"}}));
    k.ok("comp", json!({"op": "create", "name": "Space"}));
    let comp = k.p().comps.keys().copied().max().unwrap();
    for (kind, f) in [("3d.model", &model), ("deep.read", &deep)] {
        person(&k, "comp", json!({"op": "add", "comp": format!("comp:{comp}"), "kind": kind, "values": {"path": f}}));
    }
    k.ok("project", json!({"op": "save"}));
    let was = k.pictures(&[0]);
    let o = person(&k, "project", json!({"op": "archive", "path": k.dir.join("Archive")}));
    assert_eq!(o["left_out"], json!([]), "{o:#}");
    k.ok("project", json!({"op": "close"}));
    std::fs::rename(&d, k.dir.join("Wiped")).unwrap();
    drop(home);
    let (t, _home) = moved(&k.dir.join("Archive"), &k.dir.join("One"), "m70-together-there");
    let (p, files) = (t.p(), names(&k.dir.join("One")));
    assert!(was == t.pictures(&[0]), "{files:?}");
    let at = |kind: places::Place| places::list(&p).into_keys().find(|x| x.0 == kind).unwrap().1;
    let parts = pn_render::three::assets::load(Path::new(&at(places::Place::Model))).unwrap().asset.files();
    assert!(parts.iter().any(|f| f.ends_with("skin.png")) && parts.iter().all(|f| f.is_file()), "{parts:?} {files:?}");
    let tables = pn_color::ocio::Config::open(&at(places::Place::Config)).unwrap().files();
    assert!(tables.iter().any(|f| f.ends_with("show.cube")) && tables.iter().all(|f| f.is_file()), "{tables:?} {files:?}");
    assert_eq!(places::frames(&at(places::Place::Deep)).len(), 3, "{files:?}");
    assert!(p.media.values().all(|m| !m.offline), "{files:?}");
}
/// Runs of one folder that have pictures in common, in one folder; a photo of one with its JPEG and what was said of both, beside it.
#[test]
fn runs_that_share_their_pictures() {
    let home = Home::new();
    let (k, d) = begun("m70-runs");
    for i in 1..=8 {
        let Some(f) = still(i) else { return };
        put(&f, d.join(format!("lapse/r_{i:04}.png")));
    }
    let Some(jpg) = fixture("m70-photo.jpg", &["-f", "lavfi", "-i", "testsrc2=size=160x90", "-frames:v", "1"]) else { return };
    let run = import(&k, &d.join("lapse/r_0001.png"), true);
    // the second half of it, as a recording of its own
    let id: Id = run[6..].parse().unwrap();
    let half = k.app.engine.doc.edit("Half of it", "", |p: &mut Project| {
        let mut m = MediaItem { id: 0, ..MediaItem::clone(&p.media[&id]) };
        m.path = d.join("lapse/r_0005.png").to_string_lossy().into_owned();
        m.info.meta.insert("sequence.first".into(), "5".into());
        m.info.video[0].frames = 4;
        m.info.members = Members(m.info.members.0[4..].into());
        Ok(p.add_media(m))
    });
    assert!(half.is_ok());
    import(&k, &d.join("lapse/r_0003.png"), false);
    put(&jpg, d.join("lapse/r_0003.jpg"));
    text("said", d.join("lapse/r_0003.png.xmp"));
    import(&k, &d.join("lapse/r_0003.jpg"), false);
    append(&k, &run);
    k.ok("project", json!({"op": "save"}));
    let was = k.pictures(&[0, 2, 4, 7]);
    let o = person(&k, "project", json!({"op": "archive", "path": k.dir.join("Archive")}));
    k.ok("project", json!({"op": "close"}));
    std::fs::rename(&d, k.dir.join("Wiped")).unwrap();
    drop(home);
    let (t, _home) = moved(&k.dir.join("Archive"), &k.dir.join("One"), "m70-runs-there");
    let files = names(&k.dir.join("One"));
    assert!(was == t.pictures(&[0, 2, 4, 7]), "{files:?} {o}");
    let mut want: Vec<String> = (1..=8).map(|i| format!("Media/r_0001/r_{i:04}.png")).collect();
    want.extend(["Media/r_0001/r_0003.jpg", "Media/r_0001/r_0003.png.xmp"].map(str::to_string));
    want.sort();
    assert_eq!(files.iter().filter(|f| f.starts_with("Media")).cloned().collect::<Vec<_>>(), want, "each once, {o}");
    assert!(t.p().media.values().all(|m| !m.offline));
}

/// Copies of media: a run, and its first picture as a photo, which was imported before it.
#[test]
fn a_run_and_its_first_picture_are_copied_as_two() {
    let _home = Home::new();
    let (k, d) = begun("m70-copies");
    for i in 1..=4 {
        let Some(f) = still(i) else { return };
        put(&f, d.join(format!("lapse/r_{i:04}.png")));
    }
    let one = import(&k, &d.join("lapse/r_0001.png"), false);
    let run = import(&k, &d.join("lapse/r_0001.png"), true);
    append(&k, &run);
    let was = k.pictures(&[0, 1, 2, 3]);
    let o = person(&k, "media_manage", json!({"op": "copy", "ids": [one, run], "to": k.dir.join("Copies")}));
    std::fs::rename(&d, k.dir.join("Wiped")).unwrap();
    assert!(was == k.pictures(&[0, 1, 2, 3]), "{o} {:?}", names(&k.dir.join("Copies")));
}

// ------------------------------------------------------------------ what lies beside, and names
/// Documents of P2 cards in their folder, XMP under the longer name, the log of turns: in archives, and in copies of media.
#[test]
fn what_lies_beside_goes_along() {
    let _home = Home::new();
    let (Some(mxf), Some(png), Some(mov)) = (fixture("m70-p2.mxf", &["-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25,trim=end_frame=25", "-c:v", "mpeg2video", "-b:v", "5M", "-g", "1", "-pix_fmt", "yuv422p"]), still(1), movie2()) else { return };
    let (k, d) = begun("m70-beside");
    let p2 = put(&mxf, d.join("p2/CONTENTS/VIDEO/0001AB.MXF"));
    text("<P2Main><ModelName>AG-X</ModelName></P2Main>", d.join("p2/CONTENTS/CLIP/0001AB.XML"));
    let photo = put(&png, d.join("photos/DSC_1.png"));
    text("short", d.join("photos/DSC_1.xmp"));
    text("long", d.join("photos/DSC_1.png.xmp"));
    let clip = put(&mov, d.join("cam/A001.mp4"));
    text("GYROFLOW IMU LOG\nt,gx,gy,gz\n0,0,0,0\n", d.join("cam/A001.gcsv"));
    let ids: Vec<String> = [&p2, &photo, &clip].map(|f| import(&k, f, false)).to_vec();
    k.ok("project", json!({"op": "save"}));
    let o = person(&k, "project", json!({"op": "archive", "path": k.dir.join("Archive")}));
    let files = names(&k.dir.join("Archive"));
    for f in ["Media/0001AB/VIDEO/0001AB.MXF", "Media/0001AB/CLIP/0001AB.XML", "Media/DSC_1.png", "Media/DSC_1.xmp", "Media/DSC_1.png.xmp", "Media/A001.mp4", "Media/A001.gcsv"] {
        assert!(files.iter().any(|x| x == f), "{f}: {files:?} {o}")
    }
    person(&k, "media_manage", json!({"op": "copy", "ids": ids, "to": k.dir.join("Copies")}));
    let files = names(&k.dir.join("Copies"));
    for f in ["0001AB/VIDEO/0001AB.MXF", "0001AB/CLIP/0001AB.XML", "DSC_1.png", "DSC_1.xmp", "DSC_1.png.xmp", "A001.mp4", "A001.gcsv"] {
        assert!(files.iter().any(|x| x == f), "{f}: {files:?}")
    }
}
/// Two files of one name that are one photo are copied under one, also when that is another one there.
#[test]
fn one_photo_in_two_files_stays_one() {
    let _home = Home::new();
    let (Some(png), Some(jpg)) = (still(1), fixture("m70-photo.jpg", &["-f", "lavfi", "-i", "testsrc2=size=160x90", "-frames:v", "1"])) else { return };
    let (k, d) = begun("m70-pair");
    let mut ids = vec![];
    for (n, f) in [("a", still(2)), ("b", Some(png))] {
        ids.push(import(&k, &put(&f.unwrap(), d.join(n).join("DSC_1.png")), false));
        ids.push(import(&k, &put(&jpg, d.join(n).join("DSC_1.jpg")), false));
        text(n, d.join(n).join("DSC_1.xmp"));
    }
    k.ok("project", json!({"op": "save"}));
    person(&k, "project", json!({"op": "archive", "path": k.dir.join("Archive")}));
    let media = |d: &Path| names(d).into_iter().filter(|f| f.contains("DSC")).map(|f| file_name(&f).to_string()).collect::<Vec<_>>();
    let want = ["DSC_1 2.jpg", "DSC_1 2.png", "DSC_1 2.xmp", "DSC_1.jpg", "DSC_1.png", "DSC_1.xmp"];
    assert_eq!(media(&k.dir.join("Archive")), want);
    person(&k, "media_manage", json!({"op": "copy", "ids": ids, "to": k.dir.join("Copies")}));
    assert_eq!(media(&k.dir.join("Copies")), want);
    assert_eq!(std::fs::read(k.dir.join("Copies/DSC_1 2.xmp")).unwrap(), b"b");
}

// ------------------------------------------------------------------ what is said
/// Two recordings that cameras called as if one went on with the other, from two cards: in one folder they are read as one. Whatever an archive makes of it, it is not told that all is well.
#[test]
fn what_comes_as_another_recording_is_said() {
    let _home = Home::new();
    let (Some(a), Some(b)) = (piece(1), piece(2)) else { return };
    let (k, d) = begun("m70-other");
    let one = import(&k, &put(&a, d.join("card1/GX010123.MP4")), false);
    let two = import(&k, &put(&b, d.join("card2/GX020123.MP4")), false);
    [one, two].iter().for_each(|i| _ = append(&k, i));
    k.ok("project", json!({"op": "save"}));
    let o = person(&k, "project", json!({"op": "archive", "path": k.dir.join("Archive")}));
    let m = pn_media::probe(&k.dir.join("Archive/Media/GX010123.MP4")).map(|i| i.video[0].frames).unwrap_or(50);
    assert!(m == 50 || o["left_out"].to_string().contains("GX010123"), "{m} {o}");
}
/// A file that stands where no file is known to stand.
#[test]
fn a_file_that_nobody_has_thought_of_is_said() {
    let _home = Home::new();
    let Some(a) = movie2() else { return };
    let (k, d) = begun("m70-recipe");
    append(&k, &import(&k, &put(&a, d.join("A.mp4")), false));
    let song = text("a song", d.join("song.txt"));
    k.app.engine.doc.edit("A workflow", "", |p: &mut Project| {
        Arc::make_mut(&mut p.story).recipes.insert("r".into(), json!({"steps": [{"tool": "media_import", "args": {"source": song, "media": d.join("A.mp4"), "gone": d.join("none.mp4")}}]}));
        Ok(())
    }).unwrap();
    k.ok("project", json!({"op": "save"}));
    let o = person(&k, "project", json!({"op": "archive", "path": k.dir.join("Archive")}));
    let l = o["left_out"].as_array().unwrap();
    assert!(l.len() == 1 && l[0]["what"].as_str().unwrap().ends_with("song.txt"), "{o:#} {}", said(&o));
}

// ------------------------------------------------------------------ media that are moved
/// What only a named state has a use for stays where it is.
#[test]
fn a_state_keeps_its_file() {
    let _home = Home::new();
    let Some(a) = movie2() else { return };
    let (k, d) = begun("m70-keeps");
    let f = put(&a, d.join("A.mp4"));
    let one = import(&k, &f, false);
    let c = append(&k, &one);
    k.ok("snapshot", json!({"op": "add", "name": "First cut"}));
    let was = k.pictures(&[0, 100]);
    k.ok("edit", json!({"op": "delete", "clips": [c]}));
    k.ok("media_set", json!({"op": "remove", "ids": [one]}));
    let two = import(&k, &f, false);
    assert_ne!(one, two);
    let o = person(&k, "media_manage", json!({"op": "move", "ids": [two], "to": k.dir.join("Elsewhere")}));
    assert!(f.is_file() && o["in_use"].to_string().contains("A.mp4") && o["removed"] == json!([]), "{o}");
    k.ok("snapshot", json!({"op": "restore", "id": "First cut"}));
    assert!(was == k.pictures(&[0, 100]));
}
/// What was measured can be measured again: a cache that is cleared while an archive is made does not end it. That it is measured anew there is said.
#[test]
fn a_cache_that_is_cleared_meanwhile() {
    use pn_engine::carry::folder;
    use pn_engine::carry::package::{Options, Watch, With};
    let _home = Home::new();
    let Some(mov) = movie2() else { return };
    let (k, d) = begun("m70-measured");
    // (a recording that no other test of this process has: they share a cache)
    let f = d.join("own.mp4");
    std::fs::write(&f, [&std::fs::read(mov).unwrap()[..], b"\0\0\0\x10freemeasured"].concat()).unwrap();
    append(&k, &import(&k, &f, false));
    let m = k.p().media.values().next().unwrap().clone();
    let mask = cache_dir().join("masks").join(format!("{:016x}-0-00000000000000ab.pnmask", m.pictured()));
    std::fs::create_dir_all(mask.parent().unwrap()).unwrap();
    std::fs::write(&mask, b"mask").unwrap();
    k.ok("project", json!({"op": "save"}));
    let o = Options { keep_private: true, caches: true, ..Options::new(With::Originals) };
    let there = |n: &str| names(&k.dir.join(n)).iter().any(|f| f.ends_with(".pnmask"));
    let w = folder::archive(&k.p(), &k.dir.join("With"), &o, &Watch::none()).unwrap();
    assert!(there("With") && w.left_out.is_empty(), "{w:?}");
    let cleared = |_: f64, _: &str| _ = std::fs::remove_file(&mask);
    let w = folder::archive(&k.p(), &k.dir.join("Without"), &o, &Watch { progress: &cleared, cancelled: &|| false }).unwrap();
    assert!(!there("Without") && k.dir.join("Without/Media/own.mp4").is_file() && w.left_out.len() == 1 && w.left_out[0].what == "own.mp4", "{w:?}");
    assert_eq!(k.ok("project_package", json!({"op": "verify", "path": k.dir.join("Without")}))["intact"], true);
}
