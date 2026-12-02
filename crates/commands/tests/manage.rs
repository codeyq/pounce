//! Consolidating media: the same pictures from the new place, handles as asked for, originals only go when the copies are proven.
mod common;
use common::*;
use pn_base::*;
use pn_commands::Ctx;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[test]
fn copies_show_the_same_pictures() {
    let Some(k) = film("manage-copy") else { return };
    let before = k.pictures(&FRAMES);
    let to = k.dir.join("One place");
    let plan = k.ok("media_manage", json!({"op": "plan", "handles": "12f"}));
    assert_eq!(plan["media"].as_array().unwrap().len(), 2, "{plan}");
    assert!(plan["media"].as_array().unwrap().iter().all(|m| m["cut"]["bytes"].as_u64().unwrap() < m["bytes"].as_u64().unwrap()), "{plan}");
    let was = k.p();
    let r = k.ok("media_manage", json!({"op": "copy", "to": to, "handles": "12f"}));
    assert_eq!((r["linked"].as_array().unwrap().len(), r["failed"].as_array().unwrap().len()), (2, 0), "{r}");
    let p = k.p();
    assert!(p.media.values().all(|m| Path::new(&m.path).starts_with(&to)));
    assert!(k.pictures(&FRAMES) == before);
    // the handles are there
    for c in p.active().unwrap().video[0].clips.iter() {
        assert!(pn_model::edit::handle_head(&p, c) >= FrameRate::new(25, 1).from_frame(12) && pn_model::edit::handle_tail(&p, c) >= FrameRate::new(25, 1).from_frame(12));
    }
    // timecode of what is shown is what it was
    let tc = |p: &pn_model::Project| {
        let c = &p.active().unwrap().video[0].clips[0];
        let m = &p.media[&c.media];
        m.info.start_tc.unwrap() + m.info.video[0].rate.to_frame(c.src_in)
    };
    assert_eq!(tc(&p), tc(&was));
    // one step back
    k.ok("history", json!({"op": "undo"}));
    assert_eq!(*k.p(), *was);
    assert!(k.pictures(&FRAMES) == before);
    // whole files, with what cameras wrote beside them; nothing is written over
    let to = k.dir.join("Whole");
    std::fs::create_dir_all(&to).unwrap();
    std::fs::write(to.join("a001.MOV"), "mine").unwrap();
    let r = k.ok("media_manage", json!({"op": "copy", "to": to}));
    assert_eq!(r["failed"], json!([]));
    assert_eq!(std::fs::read(to.join("a001.MOV")).unwrap(), b"mine");
    assert!(to.join("A001 2.mov").is_file() && to.join("A001 2.xml").is_file() && !to.join("A001.xml").exists(), "beside its own recording: {r}");
    assert!(k.pictures(&FRAMES) == before);
}
/// The handles are the ones that were asked for: a file whose pictures stand alone is cut to what is used and exactly so many frames on both sides, as far
/// as it has them; of one whose pictures do not, the cut begins at the key frame before and is never less. (media-manage)
#[test]
fn handles_are_what_was_asked_for() {
    let Some(k) = film("manage-handles") else { return };
    let before = k.pictures(&FRAMES);
    let was = k.p();
    let of = |v: &Value, id: Id| -> [f64; 2] {
        let x = v.as_array().unwrap().iter().find(|m| m["media"] == json!(format!("media:{id}"))).unwrap_or_else(|| panic!("{v}"));
        let s = x.get("used_s").or(x.get("part_s")).unwrap_or_else(|| panic!("{x}"));
        [0, 1].map(|i| s[i].as_f64().unwrap())
    };
    let none = k.ok("media_manage", json!({"op": "plan", "handles": "0f"}));
    for h in [0i64, 1, 12, 25, 100_000] {
        let to = k.dir.join(format!("H{h}"));
        let plan = k.ok("media_manage", json!({"op": "plan", "handles": format!("{h}f")}));
        let r = k.ok("media_manage", json!({"op": "copy", "to": to, "handles": format!("{h}f")}));
        assert_eq!(r["failed"], json!([]), "{r}");
        let p = k.p();
        for (id, m) in &was.media {
            let (rate, frames) = (m.info.video[0].rate, m.info.video[0].frames);
            let long = rate.from_frame(frames).secs();
            let used = of(&none["media"], *id);
            let want = [(used[0] - h as f64 / rate.fps()).max(0.0), (used[1] + h as f64 / rate.fps()).min(long)];
            let said = of(&plan["media"], *id);
            assert!((0..2).all(|i| (said[i] - want[i]).abs() < 0.5 / rate.fps()), "{h} {}: {said:?} instead of {want:?}", m.name);
            let now = &p.media[id];
            let n = now.info.video[0].frames;
            let least = ((want[1] - want[0]) * rate.fps()).round() as i64;
            let alone = m.info.video[0].codec.starts_with("prores");
            let whole = n == frames;
            if alone && !whole {
                assert_eq!(n, least, "{h} {}", m.name);
            } else {
                assert!(n >= least && n <= frames, "{h} {}: {n} of {least}", m.name);
            }
            // (a file that is nearly used up is copied whole; a small part of one whose pictures stand alone never is)
            assert!(!alone || !whole || least as f64 > frames as f64 * 0.5, "{h} {}: {least} of {frames} frames, copied whole", m.name);
            // the clips have what was asked for, as far as the recording has it
            for c in p.active().unwrap().video.iter().flat_map(|t| &t.clips).filter(|c| c.media == *id) {
                let c0 = was.active().unwrap().video.iter().flat_map(|t| &t.clips).find(|x| x.id == c.id).unwrap().clone();
                let least = |x: Time| x.min(rate.from_frame(h));
                assert!(pn_model::edit::handle_head(&p, c) >= least(pn_model::edit::handle_head(&was, &c0)) - Time(1000), "{h} {}", m.name);
                assert!(pn_model::edit::handle_tail(&p, c) >= least(pn_model::edit::handle_tail(&was, &c0)) - Time(1000), "{h} {}", m.name);
            }
        }
        assert!(k.pictures(&FRAMES) == before, "{h}");
        k.ok("history", json!({"op": "undo"}));
        assert_eq!(*k.p(), *was);
    }
}
/// What is removed is what was copied, and whole: the rest of a recording of which a part was copied is nowhere else, and a file that got the name
/// meanwhile was never copied.
#[test]
fn moves_remove_only_what_was_copied_whole() {
    let Some(k) = film("manage-part") else { return };
    k.app.allow("move").unwrap();
    let (before, src) = (k.pictures(&FRAMES), k.dir.join("src"));
    let all = |p: &pn_model::Project| p.media.values().map(|m| (m.id, m.path.clone())).collect::<std::collections::HashMap<_, _>>();
    let was = all(&k.p());
    let r = k.ok("media_manage", json!({"op": "move", "to": k.dir.join("Part"), "handles": "12f"}));
    let linked = r["linked"].as_array().unwrap();
    let parts: Vec<&Value> = linked.iter().filter(|l| l["part_s"].is_array()).collect();
    assert!(!parts.is_empty(), "nothing was cut: {r}");
    for l in linked {
        let old = &was[&pn_commands::id_of(&l["media"]).unwrap()];
        let (part, there) = (l["part_s"].is_array(), Path::new(old).is_file());
        assert_eq!(part, there, "{old}: {r}");
        assert_eq!(r["removed"].as_array().unwrap().contains(&json!(old)), !part, "{r}");
        assert_eq!(r["originals_stay"].as_array().is_some_and(|v| v.contains(&json!(old))), part, "{r}");
        // what is told is what was done
        assert_eq!(r["allowed"].to_string().contains(old.as_str()), !part, "{r}");
    }
    assert!(k.pictures(&FRAMES) == before);
    // another file under the name of one that was copied already
    let Some(k) = film("manage-changed") else { return };
    k.app.allow("move").unwrap();
    let find = |n: &str| k.p().media.values().find(|m| m.name.starts_with(n)).map(|m| (m.id, PathBuf::from(&m.path))).unwrap();
    let ((a, old_a), (b, old_b)) = (find("A001"), find("B001"));
    assert_ne!(src, k.dir.join("src"));
    let done = std::sync::atomic::AtomicBool::new(false);
    let put = |_: f64, note: &str| {
        if note.starts_with("B001") && !done.swap(true, std::sync::atomic::Ordering::SeqCst) {
            std::fs::write(&old_a, b"another one").unwrap();
        }
    };
    let c = Ctx { progress: &put, cancelled: &|| false, actor: "agent:t" };
    let r = k.run_as(&c, "media_manage", json!({"op": "move", "to": k.dir.join("Moved"), "ids": [format!("media:{a}"), format!("media:{b}")]})).unwrap();
    assert!(done.load(std::sync::atomic::Ordering::SeqCst), "{r}");
    assert_eq!(std::fs::read(&old_a).unwrap(), b"another one", "{r}");
    assert!(!old_b.exists() && r["failed"].to_string().contains("it is another file now") && !r["removed"].to_string().contains("A001"), "{r}");
    assert!(r["allowed"].to_string().contains("B001") && !r["allowed"].to_string().contains("A001"), "{r}");
    // nothing that is moved: nothing is said
    let r = k.run_as(&c, "media_manage", json!({"op": "move", "to": k.dir.join("Moved"), "ids": [format!("media:{b}")]})).unwrap();
    assert!(r["removed"] == json!([]) && r["allowed"].is_null(), "{r}");
}
#[test]
fn moves_remove_only_what_is_proven() {
    let Some(k) = film("manage-move") else { return };
    k.app.allow("move").unwrap();
    let before = k.pictures(&FRAMES);
    let src = k.dir.join("src");
    let to = k.dir.join("Moved");
    // an item that uses the same file keeps it where it is
    let id = k.p().media.values().find(|m| m.name.starts_with("A001")).unwrap().id;
    k.ok("media_set", json!({"op": "duplicate", "ids": [format!("media:{id}")]}));
    let r = k.ok("media_manage", json!({"op": "move", "to": to, "ids": [format!("media:{id}")]}));
    assert_eq!(r["removed"], json!([]), "{r}");
    assert!(src.join("A001.mov").is_file());
    let b = k.p().media.values().find(|m| m.name.starts_with("B001")).unwrap().id;
    let r = k.ok("media_manage", json!({"op": "move", "to": to, "ids": [format!("media:{b}")]}));
    assert_eq!(r["removed"].as_array().unwrap().len(), 1, "{r}");
    assert!(!src.join("B001.mp4").exists() && to.join("B001.mp4").is_file());
    assert!(k.pictures(&FRAMES) == before);
    // media that are not there are told, the rest goes on
    std::fs::remove_file(to.join("B001.mp4")).unwrap();
    let r = k.ok("media_manage", json!({"op": "copy", "to": k.dir.join("Again")}));
    assert_eq!((r["failed"].as_array().unwrap().len(), r["linked"].as_array().unwrap().len()), (1, 1), "{r}");
    // stopped at once: nothing linked, nothing lost
    let was = k.p();
    let c = Ctx { progress: &|_, _| {}, cancelled: &|| true, actor: "agent:t" };
    let r = k.run_as(&c, "media_manage", json!({"op": "copy", "to": k.dir.join("Stopped")})).unwrap();
    assert_eq!(r["cancelled"], true);
    assert_eq!(*k.p(), *was);
    assert!(k.no("media_manage", json!({"op": "copy"})).contains("'to' is required"));
}
/// Sound as Broadcast Wave: sample for sample, with the timecode of the recording.
#[test]
fn sound_keeps_its_timecode() {
    let Some(k) = film("manage-sound") else { return };
    let m = k.p().media.values().find(|m| m.name.starts_with("A001")).unwrap().clone();
    for (depth, tol) in [("24", 1.5 / 8_388_608.0), ("32f", 0.0)] {
        let r = k.ok("media_manage", json!({"op": "extract_audio", "ids": [format!("media:{}", m.id)], "to": k.dir.join("Sound"), "depth": depth}));
        assert_eq!(r["failed"], json!([]), "{r}");
        let n = k.p().media[&r["made"][0]["media"].as_str().unwrap()[6..].parse().unwrap()].clone();
        let seconds = |m: &pn_model::MediaItem| m.info.tc_rate.unwrap().from_frame(m.info.start_tc.unwrap()).secs();
        assert!((seconds(&n) - seconds(&m)).abs() < 1.0 / 25.0, "{:?} {:?}", n.info.start_tc, m.info.start_tc);
        let a = pn_media::open_audio(Path::new(&m.path), 0, 48000).unwrap();
        let b = pn_media::open_audio(Path::new(&n.path), 0, 48000).unwrap();
        assert_eq!((a.frames(), a.channels()), (b.frames(), b.channels()));
        a.wait_ready(a.frames()).unwrap();
        b.wait_ready(b.frames()).unwrap();
        let c = a.channels() as usize;
        let (mut x, mut y) = (vec![0.0f32; 4800 * c], vec![0.0f32; 4800 * c]);
        for at in [0, 100_000, a.frames() - 4800] {
            a.read(at, &mut x);
            b.read(at, &mut y);
            let worst = x.iter().zip(&y).map(|(a, b)| (a - b).abs() as f64).fold(0.0, f64::max);
            assert!(worst <= tol, "{depth}: {worst}");
        }
        assert!(x.iter().any(|v| v.abs() > 0.01));
    }
}
/// Transcodes of what is used, with handles: linked when done, the same moments, timecode going on. One short encode.
/// The encoder is not to be had in this run (its lock is sealed, or the lid is closed): nothing is said about it.
fn no_turn(e: &str) -> bool {
    let none = e.contains("POUNCE_ENCODER_LOCK") || e.contains("the lid is closed");
    if none {
        pn_base::skips::missing("a turn on the encoder")
    }
    none
}
#[test]
fn transcodes_are_linked_when_they_are_done() {
    let Some(k) = film("manage-transcode") else { return };
    let id = k.p().media.values().find(|m| m.name.starts_with("B001")).unwrap().id;
    let was = k.p();
    let to = k.dir.join("Transcoded");
    let r = k.ok("media_manage", json!({"op": "transcode", "to": to, "ids": [format!("media:{id}")], "codec": "prores422_proxy", "handles": "5f"}));
    assert_eq!((r["jobs"].as_array().unwrap().len(), r["failed"].as_array().unwrap().len()), (1, 0), "{r}");
    assert_eq!(k.p().media[&id].path, was.media[&id].path, "not before it is done");
    let j = r["jobs"][0]["job"].clone();
    for _ in 0..40 {
        if k.ok("job", json!({"op": "wait", "job": j, "timeout": 5}))["state"] != "running" {
            break;
        }
    }
    let s = k.ok("media_manage", json!({"op": "status"}));
    if no_turn(&s.to_string()) {
        return;
    }
    assert_eq!((s["linked"].as_array().unwrap().len(), s["rendering"].as_array().unwrap().len()), (1, 0), "{s}");
    let p = k.p();
    let m = &p.media[&id];
    assert!(Path::new(&m.path).starts_with(&to) && m.info.video[0].codec.starts_with("prores"));
    // from frame 60 - 5 - 8 (neighbours) - 5 (half of the dissolve), 50 frames long
    let (a, b) = (r["jobs"][0]["part_s"][0].as_f64().unwrap(), r["jobs"][0]["part_s"][1].as_f64().unwrap());
    assert_eq!(m.info.video[0].frames, ((b - a) * 25.0).round() as i64);
    let c = p.active().unwrap().video[0].clips[1].clone();
    let old = was.active().unwrap().video[0].clips[1].clone();
    assert!(((old.src_in - c.src_in).secs() - a).abs() < 1e-6);
    // the same picture, but for the codec
    let x = k.pictures(&[70]);
    k.ok("history", json!({"op": "undo"}));
    let y = k.pictures(&[70]);
    let f = |b: &[u8]| b.chunks(4).map(|c| f32::from_ne_bytes(c.try_into().unwrap()) as f64).collect::<Vec<_>>();
    let mean = f(&x[0]).iter().zip(f(&y[0])).map(|(a, b)| (a - b).abs()).sum::<f64>() / x[0].len() as f64 * 4.0;
    assert!(mean < 0.03, "{mean}");
    assert_eq!(*k.p(), *was);
}

/// A transcode of what cannot be read is listed and the rest goes on; a job that does not get to its end links nothing and leaves everything as it was.
#[test]
fn a_transcode_lists_what_fails_and_goes_on() {
    let Some(k) = film("manage-transcode-fails") else { return };
    let ids: Vec<Id> = k.p().media.keys().copied().collect();
    let gone = ids[0];
    let away = k.dir.join("away.mov");
    let path = PathBuf::from(&k.p().media[&gone].path);
    std::fs::rename(&path, &away).unwrap();
    let was = k.p();
    let all: Vec<String> = ids.iter().map(|i| format!("media:{i}")).collect();
    let r = k.ok("media_manage", json!({"op": "transcode", "to": k.dir.join("T"), "ids": all, "codec": "prores422_proxy"}));
    std::fs::rename(&away, &path).unwrap();
    let failed = r["failed"].as_array().unwrap();
    assert!(failed.len() == 1 && failed[0].to_string().contains(&*was.media[&gone].name.clone()), "{r}");
    assert_eq!(r["jobs"].as_array().unwrap().len(), ids.len() - 1, "{r}");
    for j in r["jobs"].as_array().unwrap() {
        let _ = k.run("job", json!({"op": "cancel", "job": j["job"]}));
    }
    for j in r["jobs"].as_array().unwrap() {
        for _ in 0..40 {
            let s = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 5}))["state"].clone();
            if s != "running" && s != "rendering" && s != "queued" {
                break;
            }
        }
    }
    let s = k.ok("media_manage", json!({"op": "status"}));
    let done = s["linked"].as_array().map_or(0, Vec::len);
    // (one that was done before it was cancelled is linked: then its media is elsewhere, and only then)
    for i in &ids {
        let moved = k.p().media[i].path != was.media[i].path;
        assert!(!moved || done > 0, "{s}");
    }
    assert!(Path::new(&k.p().media[&gone].path).exists(), "{s}");
}
