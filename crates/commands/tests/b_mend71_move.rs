//! What judge 53 found of copies and moves of media  4, 5, 6, and the small ones), and what lies beside it: whatever somebody does while copies are made, what is stopped in the middle,
//! named states after moves. No original goes that has no copy that was read back.
mod common;
use common::*;
use pn_base::*;
use pn_commands::{App, Ctx};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

fn person(k: &Kit, tool: &str, a: Value) -> Value {
    k.run_as(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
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
    o["imported"][0]["id"].as_str().unwrap_or_else(|| panic!("{}: {o}", f.display())).to_string()
}
fn part(k: &Kit, id: &str, from: &str, dur: &str) -> String {
    k.ok("place", json!({"source": {"media": id, "in": from, "duration": dur}, "mode": "append", "track": "V1"}))["video"][0].as_str().unwrap().to_string()
}
fn names(d: &Path) -> Vec<String> {
    fn go(root: &Path, d: &Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if e.file_type().unwrap().is_dir() { go(root, &p, out) }
            out.push(p.strip_prefix(root).unwrap().to_string_lossy().into_owned())
        }
    }
    let mut v = vec![];
    go(d, d, &mut v);
    v.sort();
    v
}
type Meanwhile<'a> = &'a (dyn Fn(&Arc<App>) + Sync);
/// While the copies are made (when the first of them is done), somebody does this in the window.
fn meanwhile(k: &Kit, a: Value, f: Meanwhile) -> Value {
    let n = AtomicUsize::new(0);
    let app = k.app.clone();
    let progress = |_: f64, _: &str| {
        if n.fetch_add(1, Ordering::Relaxed) == 1 {
            std::thread::scope(|t| t.spawn(|| pn_gpu::autorelease(|| f(&app))).join().unwrap())
        }
    };
    let o = k.run_as(&Ctx { progress: &progress, cancelled: &|| false, actor: "person" }, "media_manage", a.clone()).unwrap_or_else(|e| panic!("{a}: {e:#}"));
    assert!(n.load(Ordering::Relaxed) > 1, "nobody was told of it on the way");
    o
}
fn by_hand(app: &Arc<App>, tool: &str, a: Value) -> Value {
    app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
/// Somebody goes on while copies are made, cut or whole, and while originals are moved: what they did stands, every other recording is where it should be, nothing half lies in the new folder, and no original
/// is gone that the film uses.
#[test]
fn what_is_done_meanwhile_stands() {
    let (Some(a), Some(b)) = (movie(), movie2()) else { return };
    let mut bad = vec![];
    for (op, handles) in [("copy", true), ("move", true), ("copy", false), ("move", false)] {
        for what in ["earlier", "later", "removed", "relinked", "subclip"] {
            let _home = Home::new();
            let tag = format!("m71-{what}-{op}-{handles}");
            let (k, d) = begun(&tag);
            let (fa, fb) = (put(&a, d.join("A.mov")), put(&b, d.join("B.mp4")));
            let (ia, ib) = (import(&k, &fa, false), import(&k, &fb, false));
            part(&k, &ia, "100f", "20f");
            part(&k, &ib, "100f", "40f");
            let to = k.dir.join("New");
            let mut args = json!({"op": op, "to": to});
            if handles {
                args["handles"] = json!("5f")
            }
            let other = put(&a, k.dir.join("elsewhere/A.mov"));
            let was = std::sync::Mutex::new(vec![]);
            let shown = |app: &Arc<App>| {
                let k = Kit { app: app.clone(), dir: PathBuf::new() };
                *was.lock().unwrap() = k.pictures(&[0, 10, 19, 20, 40, 59, 65, 80])
            };
            let o = meanwhile(&k, args, &|app| {
                match what {
                    "earlier" => drop(by_hand(app, "place", json!({"source": {"media": ia, "in": "10f", "duration": "30f"}, "mode": "append", "track": "V1"}))),
                    "later" => drop(by_hand(app, "place", json!({"source": {"media": ia, "in": "200f", "duration": "30f"}, "mode": "append", "track": "V1"}))),
                    "removed" => {
                        let c = app.project().active().unwrap().video[0].clips[0].clone();
                        by_hand(app, "edit", json!({"op": "delete", "clips": [format!("clip:{}", c.id)]}));
                        by_hand(app, "media_set", json!({"op": "remove", "ids": [ia]}));
                    }
                    "relinked" => drop(by_hand(app, "media_relink", json!({"op": "set", "id": ia, "path": other}))),
                    _ => {
                        let r = FrameRate::new(25, 1);
                        let id = ia.trim_start_matches("media:").parse().unwrap();
                        app.engine.doc.edit("x", "", |p| Ok(p.media_mut(id)?.limit = Some([r.from_frame(90), r.from_frame(140)]))).unwrap()
                    }
                }
                shown(app)
            });
            let now = k.pictures(&[0, 10, 19, 20, 40, 59, 65, 80]);
            let differ: Vec<usize> = (0..now.len()).filter(|i| now[*i] != was.lock().unwrap()[*i]).collect();
            let p = k.p();
            let lie: Vec<(String, bool)> = p.media.values().map(|m| (m.path.clone(), m.lies_there())).collect();
            let linked = |n: &str| p.media.values().any(|m| Path::new(&m.path) == to.join(n));
            // (what lies in the new folder is something of the film)
            let left: Vec<String> = names(&to).into_iter().filter(|n| !linked(n)).collect();
            // (A, B: where they lay, or whole in the new folder)
            let there = |f: &Path, n: &str| f.is_file() || std::fs::metadata(to.join(n)).is_ok_and(|x| x.len() == std::fs::metadata(if n == "A.mov" { &a } else { &b }).unwrap().len());
            let fits = match what {
                "removed" => !linked("A.mov"),
                "relinked" => !linked("A.mov") && p.media.values().any(|m| Path::new(&m.path) == other),
                "earlier" | "later" => linked("A.mov") != handles,
                _ => true,
            };
            if !differ.is_empty() || !lie.iter().all(|x| x.1) || !left.is_empty() || !fits || !linked("B.mp4") || !there(&fa, "A.mov") || !there(&fb, "B.mp4") {
                bad.push(format!("{tag}: other pictures {differ:?}, {lie:?}, left there {left:?}, fits {fits}: {o}"))
            }
        }
    }
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.join("\n"));
}
/// A recording of several files whose copy is stopped, at any moment: nothing half of it is in the new folder, and all of it where it lay.
#[test]
fn what_is_stopped_leaves_nothing_half() {
    let _home = Home::new();
    let (Some(a), Some(b)) = (piece(1), piece(2)) else { return };
    let (mut ended, mut halves) = (0, 0);
    for stop in 0..40 {
        let (k, d) = begun(&format!("m71-stop-{stop}"));
        let (a, b) = (put(&a, d.join("GX010123.MP4")), put(&b, d.join("GX020123.MP4")));
        std::fs::write(d.join("GX010123.THM"), "t").unwrap();
        let id = import(&k, &a, false);
        let n = AtomicUsize::new(0);
        let cancelled = || n.fetch_add(1, Ordering::Relaxed) >= stop;
        let o = k.run_as(&Ctx { progress: &|_, _| {}, cancelled: &cancelled, actor: "person" }, "media_manage", json!({"op": "copy", "ids": [id], "to": k.dir.join("New")}));
        let there = names(&k.dir.join("New"));
        if o.as_ref().is_ok_and(|o| o["cancelled"] == true) {
            halves += 1;
            assert!(there.is_empty(), "stopped at {stop}: {there:?}");
        } else {
            ended += 1;
            assert!(there.len() == 4 && o.is_ok(), "{stop}: {there:?} {o:?}");
        }
        assert!(a.is_file() && b.is_file());
    }
    assert!(ended > 0 && halves > 2, "{ended} {halves}");
}
/// A call that is for one state of the film (expect_rev), and somebody edits meanwhile: nothing was done, and nothing lies there.
#[test]
fn what_is_refused_in_the_end_leaves_nothing() {
    let _home = Home::new();
    let (Some(a), Some(b)) = (movie(), movie2()) else { return };
    let (k, d) = begun("m71-refused");
    let (fa, fb) = (put(&a, d.join("A.mov")), put(&b, d.join("B.mp4")));
    for f in [&fa, &fb] {
        let id = import(&k, f, false);
        part(&k, &id, "100f", "20f");
    }
    let n = AtomicUsize::new(0);
    let app = k.app.clone();
    let progress = |_: f64, _: &str| {
        if n.fetch_add(1, Ordering::Relaxed) == 1 {
            std::thread::scope(|t| t.spawn(|| by_hand(&app, "marker", json!({"op": "add", "at": "1f", "name": "x"}))).join().map(drop).unwrap())
        }
    };
    let o = k.run_as(&Ctx { progress: &progress, cancelled: &|| false, actor: "person" }, "media_manage", json!({"op": "move", "to": k.dir.join("New"), "expect_rev": k.app.engine.doc.revision()}));
    assert!(o.is_err() && fa.is_file() && fb.is_file() && names(&k.dir.join("New")).is_empty() && k.p().media.values().all(|m| m.lies_there() && Path::new(&m.path).starts_with(&d)), "{o:?} {:?}", names(&k.dir.join("New")));
}
/// Somebody tidies up in the new folder while the rest is copied, and takes a file of a recording away that is there already: all of that stays where it lay.
#[test]
fn an_original_whose_copy_is_gone_stays() {
    let _home = Home::new();
    let (Some(one), Some(two), Some(b)) = (piece(1), piece(2), movie2()) else { return };
    let (k, d) = begun("m71-tidied");
    let (f1, f2, fb) = (put(&one, d.join("GX010123.MP4")), put(&two, d.join("GX020123.MP4")), put(&b, d.join("B.mp4")));
    let ids = [import(&k, &f1, false), import(&k, &fb, false)];
    let copy = k.dir.join("New/GX010123/GX020123.MP4");
    let done = AtomicUsize::new(0);
    let progress = |_: f64, _: &str| {
        if copy.is_file() && done.load(Ordering::Relaxed) == 0 && std::fs::remove_file(&copy).is_ok() {
            done.store(1, Ordering::Relaxed)
        }
    };
    let o = k.run_as(&Ctx { progress: &progress, cancelled: &|| false, actor: "person" }, "media_manage", json!({"op": "move", "ids": ids, "to": k.dir.join("New")})).unwrap();
    assert!(done.load(Ordering::Relaxed) == 1 && f2.is_file() && !fb.is_file() && k.dir.join("New/B.mp4").is_file(), "{o}");
    assert!(f1.is_file() && k.p().media.values().any(|m| Path::new(&m.path) == f1) && names(&k.dir.join("New")) == ["B.mp4"], "{o}");
}
/// A run of pictures and its first picture as a photo, both moved: both are where they should be, and nothing failed.
#[test]
fn a_run_and_its_first_picture_are_moved() {
    let _home = Home::new();
    let (k, d) = begun("m71-both");
    for i in 1..=4 {
        let Some(f) = still(i) else { return };
        put(&f, d.join(format!("lapse/r_{i:04}.png")));
    }
    let photo = import(&k, &d.join("lapse/r_0001.png"), false);
    let run = import(&k, &d.join("lapse/r_0001.png"), true);
    let o = person(&k, "media_manage", json!({"op": "move", "ids": [run, photo], "to": k.dir.join("Other disk")}));
    assert!(o["failed"] == json!([]) && o["removed"].as_array().unwrap().len() == 4 && names(&d.join("lapse")).is_empty() && k.p().media.values().all(|m| m.lies_there()), "{o}");
}
/// A recording that was moved in the Finder, linked again, and then cut to what is used: a snapshot of before has the whole one. And when that is gone, the part is not taken for it.
#[test]
fn a_snapshot_of_what_was_linked_again_and_cut() {
    let (Some(b), Some(c)) = (movie2(), movie()) else { return };
    for op in ["copy", "move"] {
        let _home = Home::new();
        let (k, d) = begun(&format!("m71-again-{op}"));
        let (ib, ic) = (import(&k, &put(&b, d.join("clips/B.mp4")), false), import(&k, &put(&c, d.join("clips/C.mov")), false));
        part(&k, &ib, "100f", "40f");
        part(&k, &ic, "0f", "250f");
        let frames = [0, 20, 39, 41, 200];
        let was = k.pictures(&frames);
        k.ok("snapshot", json!({"op": "add", "name": "First"}));
        std::fs::rename(d.join("clips"), k.dir.join("Second disk")).unwrap();
        k.ok("media_relink", json!({"op": "auto", "folders": [k.dir.join("Second disk")]}));
        assert!(k.p().media.values().all(|m| m.path.contains("Second disk")), "{:?}", k.p().media.values().map(|m| &m.path).collect::<Vec<_>>());
        let o = person(&k, "media_manage", json!({"op": op, "to": k.dir.join("Third disk"), "handles": "5f"}));
        assert!(o["linked"].as_array().unwrap().iter().any(|l| l["part_s"].is_array()) && k.pictures(&frames) == was, "{o}");
        k.ok("project", json!({"op": "save"}));
        k.ok("project", json!({"op": "close"}));
        let go = |n: &str| {
            let t = empty(&format!("m71-again-{op}-{n}"));
            t.ok("project", json!({"op": "open", "path": d.join("Film.pounce")}));
            assert!(t.pictures(&frames) == was, "the film");
            t.ok("snapshot", json!({"op": "restore", "id": "First"}));
            t
        };
        let t = go("there");
        let lie: Vec<(String, bool)> = t.p().media.values().map(|m| (m.path.clone(), m.lies_there())).collect();
        assert!(t.pictures(&frames) == was, "{op}: the snapshot: {lie:?}");
        // somebody removes the whole one: what is left is a part of it, which is another recording
        std::fs::rename(k.dir.join("Second disk/B.mp4"), k.dir.join("B.mp4")).unwrap();
        let t = go("gone");
        let b = t.p().media.values().find(|m| m.path.ends_with("B.mp4")).unwrap().clone();
        assert!(b.offline && !b.path.contains("Third disk"), "{op}: {}", b.path);
    }
}
/// Several snapshots, one of which is damaged: those that can be read follow, the other one stays as it is.
#[test]
fn states_that_cannot_be_read_stay() {
    let _home = Home::new();
    let Some(b) = movie2() else { return };
    let (k, d) = begun("m71-damaged");
    let id = import(&k, &put(&b, d.join("B.mp4")), false);
    part(&k, &id, "100f", "40f");
    for n in ["One", "Two", "Three"] {
        k.ok("marker", json!({"op": "add", "at": "1f", "name": n}));
        k.ok("snapshot", json!({"op": "add", "name": n}));
    }
    k.app.engine.doc.edit("x", "", |p| Ok(p.snapshots[2].hash = "0".into())).unwrap();
    let third = k.p().snapshots[2].clone();
    person(&k, "media_manage", json!({"op": "move", "to": k.dir.join("Other disk")}));
    let p = k.p();
    assert!(p.snapshots.len() == 3 && p.snapshots[2] == third && p.snapshots.iter().map(|s| s.name.as_str()).eq(["One", "Two", "Three"]));
    // (as they lie in the film: nothing has to be found)
    let named = |p: &pn_model::Project| -> Vec<String> { pn_model::named::readable(&p.snapshots).iter().map(|v| v["media"][id.trim_start_matches("media:")]["path"].as_str().unwrap().to_string()).collect() };
    assert_eq!(named(&p), [k.dir.join("Other disk/B.mp4").to_string_lossy(), k.dir.join("Other disk/B.mp4").to_string_lossy()]);
    // undone, they are as they were: one step
    person(&k, "history", json!({"op": "undo"}));
    assert_eq!(named(&k.p()), [d.join("B.mp4").to_string_lossy(), d.join("B.mp4").to_string_lossy()]);
    assert_eq!(k.p().media.values().next().unwrap().path, d.join("B.mp4").to_string_lossy());
}
