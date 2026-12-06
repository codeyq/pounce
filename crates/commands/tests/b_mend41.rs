//! What is called proven is a second, whole copy that stays when the card is erased: one place under two names is one, what lies on the card itself or shares its data is none. A day of shooting
//! that is longer than twelve hours is one day. Photos that were copied with the folders of their card are here.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn noise(n: usize, seed: u64) -> Vec<u8> {
    let mut s = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    (0..n.div_ceil(8))
        .flat_map(|_| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s.to_le_bytes()
        })
        .take(n)
        .collect()
}
/// Three recordings with what the camera wrote beside them, one of which is empty.
fn card(at: &Path) -> Vec<PathBuf> {
    let d = at.join("CLIP");
    std::fs::create_dir_all(&d).unwrap();
    for i in 1..=3u64 {
        std::fs::write(d.join(format!("C{i:04}.MP4")), noise(300_000 + i as usize * 1001, i)).unwrap();
        std::fs::write(d.join(format!("C{i:04}M01.XML")), if i == 3 { "" } else { "<a/>" }).unwrap();
    }
    (1..=3).map(|i| d.join(format!("C{i:04}.MP4"))).collect()
}
fn every(d: &Path) -> Vec<PathBuf> {
    let mut v = vec![];
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        if e.path().is_dir() { v.extend(every(&e.path())) } else { v.push(e.path()) }
    }
    v.sort();
    v
}
fn copy(k: &Kit, from: Value, to: &Path, also: &[&Path], name: &str) -> pn_base::Result<Value> {
    let mut a = json!({"paths": from, "to": to, "name": name, "import": false});
    if !also.is_empty() {
        a["also"] = json!(also)
    }
    k.run("media_ingest", a)
}
fn proven(r: &Value) -> Vec<bool> {
    r["places"].as_array().unwrap().iter().map(|p| p["proven"] == true).collect()
}

/// A second copy is in a folder of its own: not in the same one under another name, be that folder there already or not.
#[test]
fn two_names_of_one_folder_are_one_place() {
    let k = empty("m41-places");
    let from = k.dir.join("CARD");
    card(&from);
    let disk = k.dir.join("Disk");
    std::fs::create_dir_all(disk.join("in/side")).unwrap();
    symlink(&disk, k.dir.join("Backup")).unwrap();
    symlink("Disk", k.dir.join("Relative")).unwrap();
    // (these lead to what is not there yet)
    symlink(k.dir.join("Later"), k.dir.join("Soon")).unwrap();
    symlink("Later/deep", k.dir.join("Sooner")).unwrap();
    let second = Path::new("/System/Volumes/Data").join(disk.strip_prefix("/").unwrap());
    let letters = k.dir.join("DISK").is_dir();
    let d = |n: &str| k.dir.join(n);
    let mut all = vec![
        ("a link", disk.clone(), d("Backup"), "A"),
        ("a link that says where from itself", disk.clone(), d("Relative"), "A"),
        ("a folder below a link that is not there yet", disk.join("new"), d("Backup/new"), "A"),
        ("a link to what is not there yet", d("Later"), d("Soon"), "A"),
        ("a link to what is not there yet, deeper", d("Later/deep"), d("Sooner"), "A"),
        ("inside of it, by a link", disk.join("in"), d("Backup/in/A/side"), "A"),
        ("inside of it, the other way round", d("Backup/in/A/side"), disk.join("in"), "A"),
    ];
    if second.is_dir() {
        all.push(("the second way to the disk of the system", disk.clone(), second, "A"))
    }
    if letters {
        all.push(("other letters", disk.clone(), d("DISK"), "A"));
        all.push(("other letters of what is not there yet", d("Rushes"), d("rushes"), "A"));
        all.push(("the same accent, written otherwise", d("caf\u{e9}"), d("CAFE\u{301}"), "A"));
    }
    let mut bad = vec![];
    for (what, to, also, name) in all {
        match copy(&k, json!([from.join("CLIP")]), &to, &[&also], name) {
            Ok(r) => bad.push(format!("{what}: proven {} in {:?}", r["proven"], proven(&r))),
            Err(e) => assert!(format!("{e:#}").contains("one place"), "{what}: {e:#}"),
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
    assert_eq!(every(&disk), Vec::<PathBuf>::new(), "nothing was copied");
    // two folders are two places, and it is said that one disk holds both
    let r = copy(&k, json!([from.join("CLIP")]), &disk.join("one"), &[&d("Other")], "A").unwrap();
    assert!(r["proven"] == true && proven(&r) == [true, true], "{r}");
    assert!(r["one_disk"].to_string().contains("on one disk"), "{r}");
    sys::pretend_volume(&d("Away"), Some("another disk"));
    let r = copy(&k, json!([from.join("CLIP")]), &disk.join("one"), &[&d("Away")], "A").unwrap();
    assert!(r["proven"] == true && r["one_disk"].is_null(), "{r}");
}
/// Of two folders one has a link to the other further down: its files are those of the other one.
#[test]
fn a_link_inside_of_a_second_place() {
    let k = empty("m41-inside");
    let from = k.dir.join("CARD");
    card(&from);
    let (one, two) = (k.dir.join("One"), k.dir.join("Two"));
    std::fs::create_dir_all(one.join("A/CLIP")).unwrap();
    std::fs::create_dir_all(two.join("A")).unwrap();
    symlink(one.join("A/CLIP"), two.join("A/CLIP")).unwrap();
    let r = copy(&k, json!([from.join("CLIP")]), &one, &[&two], "A").unwrap();
    assert_eq!((r["proven"].as_bool(), proven(&r)), (Some(false), vec![true, false]), "{r}");
    assert!(r["note"].as_str().is_some_and(|n| n.contains("no second copy")), "{r}");
    // and a clone of the first copy is the same data once more
    let (three, f) = (k.dir.join("Three"), "A/CLIP/C0001.MP4");
    std::fs::create_dir_all(three.join("A/CLIP")).unwrap();
    sys::copy_file(&one.join(f), &three.join(f), &|| true).unwrap();
    let r = copy(&k, json!([from.join("CLIP")]), &one, &[&three], "A").unwrap();
    assert_eq!((r["proven"].as_bool(), proven(&r), r["places"][1]["verified"].as_u64()), (Some(false), vec![true, false], Some(5)), "{r}");
}
/// The card is erased, and everything on it with it.
#[test]
fn copies_on_the_card_itself_are_none() {
    let k = empty("m41-itself");
    let from = k.dir.join("CARD");
    sys::pretend_volume(&from, Some("the card"));
    let files = card(&from);
    let back = from.join("Backup");
    std::fs::create_dir_all(&back).unwrap();
    symlink(&back, k.dir.join("Films")).unwrap();
    let films = k.dir.join("Films");
    for (what, paths, to) in [
        ("files", json!(files), &back),
        ("files, through a link", json!(files), &films),
        ("a folder", json!([from.join("CLIP")]), &back),
        ("a folder, through a link", json!([from.join("CLIP")]), &films),
    ] {
        for _ in ["copied", "there already"] {
            let r = copy(&k, paths.clone(), to, &[], what).unwrap();
            assert!(r["proven"] == false && r["verified"] == 0 && r["complete"] == true, "{what}: {r}");
            assert!(r["note"].as_str().is_some_and(|n| n.contains("the disk that they were made from")), "{what}: {r}");
        }
    }
    // all of it into itself, through a link: as it is refused without one
    let e = format!("{:#}", copy(&k, json!([from]), &films, &[], "all").unwrap_err());
    assert!(e.contains("lies inside"), "{e}");
    // the first copy is one, the second lies on the card: not all of it is proven, and the list for people says so
    let (disk, list) = (k.dir.join("Disk"), k.dir.join("list.csv"));
    let r = k.ok("media_ingest", json!({"paths": files, "to": disk, "also": [films], "name": "two", "import": false, "report": list}));
    assert_eq!((r["proven"].as_bool(), proven(&r)), (Some(false), vec![true, false]), "{r}");
    let t = std::fs::read_to_string(&list).unwrap();
    assert!(t.matches(",yes").count() == 6 && t.matches(",no").count() == 6, "{t}");
    assert!(r["note"].as_str().is_some_and(|n| n.contains("the disk that they were made from")), "{r}");
    let r = copy(&k, json!(files), &films, &[&disk], "two").unwrap();
    assert_eq!((r["proven"].as_bool(), proven(&r)), (Some(false), vec![false, true]), "{r}");
    let r = copy(&k, json!(files), &disk, &[], "two").unwrap();
    assert!(r["proven"] == true && r["note"].is_null(), "{r}");
}
/// What lies there already and is the same is a copy only when it has the data a second time.
#[test]
fn what_is_the_original_is_no_copy_of_it() {
    let k = empty("m41-same");
    let from = k.dir.join("CARD");
    let files = card(&from);
    type Put = fn(&Path, &Path);
    let puts: [(&str, Put, bool); 4] = [
        ("another name of the file", |a, b| std::fs::hard_link(a, b).unwrap(), false),
        ("a link to the file", |a, b| symlink(a, b).unwrap(), false),
        ("a clone of the file", |a, b| sys::copy_file(a, b, &|| true).unwrap(), false),
        ("its bytes once more", |a, b| std::fs::write(b, std::fs::read(a).unwrap()).unwrap(), true),
    ];
    for (what, put, copy_of_it) in puts {
        let to = k.dir.join("Disk");
        std::fs::create_dir_all(to.join(what)).unwrap();
        put(&files[1], &to.join(what).join("C0002.MP4"));
        let r = copy(&k, json!(files), &to, &[], what).unwrap();
        assert_eq!((r["copied"].as_u64(), r["already_there"].as_u64(), r["complete"].as_bool()), (Some(5), Some(1), Some(true)), "{what}: {r}");
        assert_eq!((r["proven"].as_bool(), r["verified"].as_u64(), r["note"].is_null()), (Some(copy_of_it), Some(5 + copy_of_it as u64), copy_of_it), "{what}: {r}");
    }
    // copied to where it is
    let r = copy(&k, json!(files), &from, &[], "CLIP").unwrap();
    assert!(r["proven"] == false && r["copied"] == 0 && r["verified"] == 1, "the empty one has nothing to lose: {r}");
    // the same name and size, and another recording: both stay
    let to = k.dir.join("Disk/other");
    std::fs::create_dir_all(&to).unwrap();
    std::fs::write(to.join("C0002.MP4"), noise(302_002, 77)).unwrap();
    let r = copy(&k, json!([files[1]]), &k.dir.join("Disk"), &[], "other").unwrap();
    assert!(r["proven"] == true && r["already_there"] == 0 && std::fs::read(to.join("C0002 2.MP4")).unwrap() == noise(302_002, 2), "{r}");
}

fn tell(cmd: &str, args: &[&str]) -> (bool, String) {
    let o = std::process::Command::new(cmd).args(args).output().unwrap();
    (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)).trim().replace('\n', " | "))
}
/// An image of a disk, mounted at a place of the scratch folder, where nothing shows it.
struct Disk {
    image: PathBuf,
    at: PathBuf,
}
impl Disk {
    fn new(dir: &Path, name: &str, fs: &str) -> Disk {
        let d = Disk { image: dir.join(format!("{name}.dmg")), at: dir.join(name) };
        std::fs::create_dir_all(&d.at).unwrap();
        let (ok, says) = tell("/usr/bin/hdiutil", &["create", "-size", "200m", "-fs", fs, "-volname", name, "-o", &d.image.to_string_lossy()]);
        assert!(ok, "{says}");
        let (ok, says) = tell("/usr/bin/hdiutil", &["attach", "-nobrowse", "-noautoopen", "-noverify", "-mountpoint", &d.at.to_string_lossy(), &d.image.to_string_lossy()]);
        assert!(ok, "{says}");
        d
    }
}
impl Drop for Disk {
    fn drop(&mut self) {
        tell("/usr/bin/hdiutil", &["detach", "-force", &self.at.to_string_lossy()]);
        let _ = std::fs::remove_file(&self.image);
        let _ = std::fs::remove_dir(&self.at);
    }
}
/// The same with real disks of the kinds that cameras and people use.
#[test]
#[ignore = "mounts disk images"]
fn on_real_disks() {
    for fs in ["ExFAT", "MS-DOS FAT32", "APFS", "Case-sensitive APFS"] {
        let k = empty(&format!("m41-disk-{}", fs.replace(' ', "-")));
        let (from, other) = (Disk::new(&k.dir, "CARD", fs), Disk::new(&k.dir, "DISK", fs));
        let files = card(&from.at);
        std::fs::create_dir_all(from.at.join("Backup")).unwrap();
        symlink(from.at.join("Backup"), k.dir.join("Films")).unwrap();
        for (what, paths, to) in [("files", json!(files), from.at.join("Backup")), ("folder", json!([from.at.join("CLIP")]), k.dir.join("Films"))] {
            let r = copy(&k, paths, &to, &[], what).unwrap();
            println!("{fs}, {what}: proven {}, {}", r["proven"], r["note"]);
            assert!(r["proven"] == false && r["note"].as_str().is_some_and(|n| n.contains("the disk that they were made from")), "{fs}, {what}: {r}");
        }
        assert!(copy(&k, json!([from.at]), &k.dir.join("Films"), &[], "all").is_err_and(|e| format!("{e:#}").contains("lies inside")), "{fs}");
        // to two folders of another disk: two copies, on one disk
        let (a, b) = (other.at.join("a"), other.at.join("b"));
        let r = copy(&k, json!(files), &a, &[&b], "x").unwrap();
        assert!(r["proven"] == true && r["one_disk"].to_string().contains("on one disk"), "{fs}: {r}");
        // to another disk and to this Mac
        let r = copy(&k, json!(files), &a, &[&k.dir.join("Mac")], "x").unwrap();
        assert!(r["proven"] == true && r["one_disk"].is_null(), "{fs}: {r}");
        // a disk that tells letters apart has two folders there
        let r = copy(&k, json!(files), &other.at.join("Rushes"), &[&other.at.join("rushes")], "x");
        assert_eq!(r.is_ok_and(|r| r["proven"] == true), fs.starts_with("Case"), "{fs}");
    }
}

// ------------------------------------------------------------------ a long day
const R: FrameRate = FrameRate::new(25, 1);
/// Recordings with a timecode (hours, minutes) and so many minutes; the first one lies on the timeline.
fn day(name: &str, all: &[(&str, i64, i64, i64)]) -> (Kit, Vec<Id>) {
    let k = empty(name);
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    let ids: Vec<Id> = all
        .iter()
        .map(|(n, h, m, long)| {
            let d = R.from_frame(long * 1500);
            let v = VideoStream { codec: "h264".into(), rate: R, duration: d, width: 640, height: 360, frames: long * 1500, par: 1.0, ..Default::default() };
            let info = MediaInfo { duration: d, start_tc: Some((h * 60 + m) * 1500), tc_rate: Some(R), video: vec![v], ..Default::default() };
            p.add_media(MediaItem { name: (*n).into(), path: format!("/nowhere/{n}"), info, offline: true, ..Default::default() })
        })
        .collect();
    let c = Clip { id: p.new_id(), media: ids[0], name: "x".into(), start: Time::ZERO, dur: R.from_frame(all[0].3 * 1500), ..Default::default() };
    let t = Arc::new(Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() });
    p.active_sequence = p.add_sequence(Sequence { name: "Cut".into(), rate: R, width: 640, height: 360, video: vec![t], ..Default::default() });
    k.app.engine.doc.edit("x", "", |q| { *q = p.clone(); Ok(()) }).unwrap();
    (k, ids)
}
/// Minutes after the first one at which each begins.
fn minutes(k: &Kit, ids: &[Id], method: &str) -> Vec<i64> {
    let names: Vec<String> = ids.iter().map(|i| format!("media:{i}")).collect();
    let o = k.ok("media_sync", json!({"op": "find", "ids": names, "method": method, "reference": names[0]}));
    names.iter().map(|n| (o["items"].as_array().unwrap().iter().find(|x| x["media"] == **n).unwrap_or_else(|| panic!("{n}: {o}"))["at_s"].as_f64().unwrap() / 60.0).round() as i64).collect()
}
/// From before seven in the morning to after ten at night: what was recorded ten minutes later is ten minutes later. Over midnight too.
#[test]
fn a_long_day_is_one_day() {
    let all: &[(&str, &[(&str, i64, i64, i64)], &[i64])] = &[
        ("ten at night among them", &[("a", 9, 55, 20), ("b", 10, 5, 20), ("night", 22, 0, 1)], &[0, 10, 725]),
        ("from morning to night", &[("a", 6, 50, 5), ("b", 9, 0, 5), ("c", 13, 0, 5), ("d", 18, 0, 5), ("e", 22, 30, 5)], &[0, 130, 370, 670, 940]),
        ("one camera runs all day", &[("a", 8, 0, 800), ("b", 20, 45, 10), ("c", 8, 10, 5)], &[0, 765, 10]),
        ("over midnight", &[("a", 23, 50, 5), ("b", 0, 10, 5)], &[0, 20]),
        ("a night", &[("a", 18, 0, 5), ("b", 23, 0, 90), ("c", 0, 10, 5), ("d", 5, 0, 5)], &[0, 300, 370, 660]),
        ("from noon to the next morning", &[("a", 0, 10, 5), ("b", 12, 0, 5), ("c", 17, 0, 5), ("d", 22, 0, 5), ("e", 4, 0, 5), ("f", 7, 0, 5)], &[0, -730, -430, -130, 230, 410]),
    ];
    let mut bad = vec![];
    for (what, v, want) in all {
        let (k, ids) = day("m41-day", v);
        let got = minutes(&k, &ids, "timecode");
        if got != *want {
            bad.push(format!("{what}: {got:?}, not {want:?}"))
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// What its sound does not place goes by the same clock, one by one: that of the whole day.
#[test]
fn a_long_day_by_sound_and_timecode() {
    let (k, mut ids) = day("m41-auto", &[("b", 12, 0, 5), ("c", 17, 0, 5), ("night", 21, 0, 5)]);
    let f = k.dir.join("morning.wav");
    let v: Vec<f32> = noise(48_000 * 3 * 4, 5).chunks(4).map(|c| (u32::from_ne_bytes(c.try_into().unwrap()) as f32 / u32::MAX as f32 - 0.5) * 0.2).collect();
    pn_audio::offline::write_wav(&f, 48_000, 1, 16, &v).unwrap();
    let id: Id = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap()[6..].parse().unwrap();
    k.app.engine.doc.edit("x", "", |p| { let m = p.media_mut(id)?; (m.info.start_tc, m.info.tc_rate) = (Some(8 * 90_000), Some(R)); Ok(()) }).unwrap();
    ids.insert(0, id);
    assert_eq!(minutes(&k, &ids, "auto"), [0, 240, 540, 780]);
}
/// Angles of a moment, and where a recording belongs, whatever else was recorded that day.
#[test]
fn a_long_day_has_its_angles() {
    let (k, ids) = day("m41-angles", &[("a", 9, 55, 20), ("b", 10, 5, 20), ("night", 22, 0, 1)]);
    let o = k.ok("media_sync", json!({"op": "angles", "at": format!("{}f", 12 * 1500)}));
    let mut v: Vec<&str> = o["angles"].as_array().unwrap().iter().map(|x| x["media"].as_str().unwrap()).collect();
    v.sort_unstable();
    assert_eq!(v, [format!("media:{}", ids[0]), format!("media:{}", ids[1])], "{o}");
}

// ------------------------------------------------------------------ photos
/// A card of photos is copied with its folders and put in again: what was copied is here. What is on this card alone, or on the one beside it, is not.
#[test]
fn photos_that_were_copied_from_a_card_are_here() {
    let k = empty("m41-dcim");
    let from = k.dir.join("CARD");
    sys::pretend_volume(&from, Some("the card of photos"));
    let photo = |d: &Path, i: u32| {
        std::fs::create_dir_all(d).unwrap();
        let px = (0..64 * 48).map(|n| [(n % 64) as f32 / 64.0, (n / 64) as f32 / 48.0, i as f32 / 8.0, 1.0]).collect();
        let j = pn_media::encode_image(&pn_media::Image { w: 64, h: 48, px, color_space: "srgb".into() }, pn_media::ImageFormat::Jpeg, 0.9).unwrap();
        std::fs::write(d.join(format!("DSC_000{i}.JPG")), j).unwrap();
        d.join(format!("DSC_000{i}.JPG"))
    };
    let d = from.join("DCIM/100NIKON");
    (0..3).for_each(|i| drop(photo(&d, i)));
    let count = |f: &Path| {
        let o = k.ok("photo", json!({"op": "incoming", "folder": f}));
        (o["new_count"].as_u64().unwrap(), o["here_count"].as_u64().unwrap())
    };
    assert_eq!(count(&from), (3, 0));
    // looked at on the card, and nothing more
    k.ok("media_import", json!({"paths": [d.join("DSC_0000.JPG")]}));
    assert_eq!((count(&from), count(&d)), ((3, 0), (3, 0)));
    let disk = k.dir.join("Disk");
    let r = k.ok("media_ingest", json!({"paths": [from], "to": disk, "name": "Day 1"}));
    assert!(r["proven"] == true && r["imported"].as_array().unwrap().len() == 3, "{r}");
    assert_eq!((count(&from), count(&d)), ((0, 3), (0, 3)), "copies of them are in the project, proven");
    assert_eq!(count(&disk), (0, 3), "where they were copied to");
    // a folder with the same photos has nothing new either
    let more = k.dir.join("more");
    (0..3).for_each(|i| drop(photo(&more, i)));
    assert_eq!(count(&more), (0, 3));
    // one more on the card, and one whose copy is gone
    photo(&d, 3);
    assert_eq!(count(&from), (1, 3));
    std::fs::remove_file(every(&disk).into_iter().find(|f| f.ends_with("DSC_0001.JPG")).unwrap()).unwrap();
    assert_eq!(count(&from), (2, 2));
    // copied to this Mac with the Finder, and imported from there: a folder called DCIM is a folder
    let finder = k.dir.join("Pictures/Day 2");
    let one = photo(&finder.join("DCIM/100NIKON"), 4);
    photo(&finder.join("DCIM/100NIKON"), 5);
    k.ok("media_import", json!({"paths": [one]}));
    assert_eq!((count(&finder), count(&finder.join("DCIM"))), ((1, 1), (1, 1)));
}
/// Cards are disks: two cameras' slots with the same photos are two cards, and neither is a copy that stays.
#[test]
#[ignore = "mounts disk images"]
fn the_card_in_the_other_slot_is_no_copy() {
    let k = empty("m41-slots");
    let (one, two) = (Disk::new(&k.dir, "ONE", "ExFAT"), Disk::new(&k.dir, "TWO", "ExFAT"));
    let px = (0..64 * 48).map(|n| [(n % 64) as f32 / 64.0, (n / 64) as f32 / 48.0, 0.5, 1.0]).collect();
    let j = pn_media::encode_image(&pn_media::Image { w: 64, h: 48, px, color_space: "srgb".into() }, pn_media::ImageFormat::Jpeg, 0.9).unwrap();
    for d in [&one, &two] {
        std::fs::create_dir_all(d.at.join("DCIM/100NIKON")).unwrap();
        std::fs::write(d.at.join("DCIM/100NIKON/DSC_0001.JPG"), &j).unwrap();
    }
    let here = |f: &Path| k.ok("photo", json!({"op": "incoming", "folder": f}))["here_count"].as_u64().unwrap();
    k.ok("media_import", json!({"paths": [one.at.join("DCIM/100NIKON/DSC_0001.JPG")]}));
    assert_eq!((here(&one.at), here(&two.at)), (0, 0));
    // copied onto the card itself, beside its photos: it goes with the card
    k.ok("media_ingest", json!({"paths": [one.at.join("DCIM/100NIKON/DSC_0001.JPG")], "to": one.at.join("Backup"), "name": "A"}));
    assert_eq!((here(&one.at), here(&one.at.join("DCIM")), here(&two.at)), (0, 0, 0));
    k.ok("media_ingest", json!({"paths": [one.at], "to": k.dir.join("Mac"), "name": "A"}));
    assert_eq!((here(&one.at), here(&two.at)), (2, 1), "with the one in the folder Backup");
    // a disk that somebody works on is no card, also with the folders of one further down: what was imported from where it lies is here
    let work = Disk::new(&k.dir, "WORK", "APFS");
    let d = work.at.join("2026/Day 1/DCIM/100NIKON");
    std::fs::create_dir_all(&d).unwrap();
    for (i, x) in [0.1, 0.9].into_iter().enumerate() {
        let px = (0..64 * 48).map(|n| [x, (n % 64) as f32 / 64.0, 0.5, 1.0]).collect();
        std::fs::write(d.join(format!("DSC_100{i}.JPG")), pn_media::encode_image(&pn_media::Image { w: 64, h: 48, px, color_space: "srgb".into() }, pn_media::ImageFormat::Jpeg, 0.9).unwrap()).unwrap();
    }
    k.ok("media_import", json!({"paths": [d.join("DSC_1000.JPG")]}));
    let o = k.ok("photo", json!({"op": "incoming", "folder": work.at}));
    assert_eq!((o["here_count"].as_u64(), o["new_count"].as_u64()), (Some(1), Some(1)), "{o}");
}
