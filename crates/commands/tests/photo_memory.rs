//! Memory and time of photos of 60 megapixels that are written. A process of its own, one test at a time: what is measured is the process.
mod cutting;
mod photos;
use photos::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::time::{Duration, Instant};

static MOST: AtomicU64 = AtomicU64::new(0);
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn now() -> u64 {
    pn_base::sys::process_use(std::process::id() as i32).map_or(0, |u| u.memory)
}
/// The most memory that there was while something ran, above what there was before, in GB, and how long it took.
fn most(f: impl FnOnce()) -> (f64, f64) {
    let end = std::sync::Arc::new(AtomicBool::new(false));
    let e = end.clone();
    let was = now();
    MOST.store(0, SeqCst);
    let w = std::thread::spawn(move || while !e.load(SeqCst) { MOST.fetch_max(now(), SeqCst); std::thread::sleep(Duration::from_millis(5)) });
    let t = Instant::now();
    pn_gpu::autorelease(f);
    let s = t.elapsed().as_secs_f64();
    end.store(true, SeqCst);
    w.join().unwrap();
    (MOST.load(SeqCst).saturating_sub(was) as f64 / 1e9, s)
}
/// So many photos of 60 megapixels, clones of two files of a Sony A7R V (CC0), in an album.
fn large(d: &Desk, n: usize) -> Vec<String> {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/photos");
    let files: Vec<PathBuf> = (0..n).map(|i| {
        let p = d.dir.join(format!("P{i}.arw"));
        std::fs::copy(from.join(["6232.arw", "6235.arw"][i % 2]), &p).unwrap();
        p
    }).collect();
    let o = d.f.call("media_import", json!({"paths": files}));
    let ids: Vec<&str> = o["imported"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
    let o = d.f.call("photo", json!({"op": "album", "name": "A", "ids": ids}));
    o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().into()).collect()
}
fn export(d: &Desk, ids: &[String], more: Value) {
    let mut a = json!({"op": "export", "ids": ids, "folder": d.dir.join("out"), "format": "jpeg", "space": "srgb", "overwrite": true});
    a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    assert_eq!(d.f.call("photo", a)["photos"].as_array().unwrap().len(), ids.len())
}
/// A photo of 60 megapixels is written with less than 4 GB, as it came in, as its camera showed it, smaller, or with a watermark. Steps that look around themselves take
/// more: no more than the export counts with, when it decides how many it makes at once.
#[test]
#[ignore = "needs media/photos"]
fn a_photo_needs_no_more_than_is_counted_with() {
    let _turn = TURN.lock().unwrap();
    let d = desk("memory-one");
    let c = large(&d, 1);
    // (what is there once for all of them)
    export(&d, &c, json!({"within": {"long": 600}}));
    let mut bad = vec![];
    let mut one = |what: &str, more: Value, limit: f64| {
        pn_media::cache::clear();
        std::thread::sleep(Duration::from_millis(4500));
        let p = d.f.app.project();
        let q = p.sequences.values().find(|q| q.album).unwrap().clone();
        let k = q.clip(c[0][5..].parse().unwrap()).unwrap();
        let counted = pn_commands::tools::photo_bytes(&p, &q, k, p.media.get(&k.media).unwrap()) as f64 / 1e9;
        let (gb, s) = most(|| export(&d, &c, more));
        println!("{what}: {gb:.2} GB, counted with are {counted:.2}, {s:.2} s");
        if gb > limit.min(counted) { bad.push(format!("{what}: {gb:.2} GB of {:.2}", limit.min(counted))) }
    };
    one("as it came in", json!({}), 3.8);
    one("smaller, with a watermark", json!({"within": {"long": 2048}, "sharpen": "screen", "watermark": "Pounce"}), 3.8);
    one("TIFF, for paper", json!({"format": "tiff", "sharpen": "paper"}), 9.0);
    one("PNG with a watermark", json!({"format": "png", "watermark": "Pounce"}), 9.0);
    d.f.call("photo", json!({"op": "auto", "ids": c}));
    one("as its camera showed it", json!({}), 3.8);
    d.f.call("photo", json!({"op": "edit", "ids": c, "values": {"exposure": 0.3, "highlights": -40, "shadows": 30, "whites": 20, "purple_hue": 20, "look": "clean_cinema", "vignette": -20, "grain": 20, "purple_fringe": 50, "straighten": 2}}));
    // (highlights, shadows and the mixer go by what is around a place)
    one("with light, colour, a vignette and grain", json!({}), 6.0);
    d.f.call("photo", json!({"op": "edit", "ids": c, "values": {"sharpening": 60, "texture": 20, "clarity": 20, "dehaze": 15}}));
    one("with details", json!({}), 9.0);
    d.f.call("photo", json!({"op": "edit", "ids": c, "values": {"mid_detail": 20, "nr_luma": 20}}));
    d.f.call("photo", json!({"op": "mask", "ids": c, "part": "linear", "values": {"exposure": -1}}));
    d.f.call("photo", json!({"op": "mask", "ids": c, "part": "radial", "values": {"exposure": 1, "mid_detail": 30}}));
    d.f.call("photo", json!({"op": "repair", "ids": c, "how": "heal", "points": [[0.3, 0.3]], "radius": 0.02}));
    one("with everything", json!({}), 9.0);
    assert!(bad.is_empty(), "{bad:#?}");
}
/// Photos are written several at a time where their memory allows it: those that are made at a time are counted with no more than a quarter of the memory of the Mac
/// together (`photo_bytes`; one that is counted with more is made alone), and take no more than they are counted with. Two of 60 megapixels and six of other
/// cameras, as their cameras showed them.
#[test]
#[ignore = "needs media/photos"]
fn several_at_a_time_within_a_quarter_of_the_memory() {
    let _turn = TURN.lock().unwrap();
    let d = desk("memory-several");
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/photos");
    let files: Vec<PathBuf> = ["6232.arw", "6885.nef", "6886.nef", "6235.arw", "6887.nef", "6404.cr3", "7823.dng", "5283.orf"].iter().map(|f| {
        let p = d.dir.join(f);
        std::fs::copy(from.join(f), &p).unwrap();
        p
    }).collect();
    let o = d.f.call("media_import", json!({"paths": files}));
    let ids: Vec<&str> = o["imported"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
    let o = d.f.call("photo", json!({"op": "album", "name": "A", "ids": ids}));
    let c: Vec<String> = o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().into()).collect();
    d.f.call("photo", json!({"op": "auto", "ids": c}));
    pn_media::cache::clear();
    std::thread::sleep(Duration::from_millis(4500));
    let _ = pn_engine::photos::most_at_once();
    let (gb, s) = most(|| export(&d, &c, json!({})));
    let (n, counted, alone) = pn_engine::photos::most_at_once();
    // (as a Mac of 16 GB: POUNCE_MEMORY_GB=16; there a photo of 60 MP is counted with more than the quarter, and is made alone)
    let quarter = pn_base::sys::physical_memory() / 4;
    println!("{} photos in {s:.2} s: {n} at a time at the most, counted with {:.2} GB of {:.2}, one alone with {:.2}; {gb:.2} GB", c.len(), counted as f64 / 1e9, quarter as f64 / 1e9, alone as f64 / 1e9);
    // (four at the most: `photo.rs` AT_ONCE)
    assert!((2..=4).contains(&n), "{n} at a time");
    assert!(counted <= quarter, "{counted} of {quarter}");
    assert!(gb <= counted.max(alone) as f64 / 1e9, "{gb:.2} GB, counted with {:.2}, one alone with {:.2}", counted as f64 / 1e9, alone as f64 / 1e9);
}
/// Twenty photos of ten cameras, as their cameras showed them, are written with no more than this, the program and all: on a Mac of 16 GB (POUNCE_MEMORY_GB=16) with a quarter of it.
#[test]
#[ignore = "needs media/photos"]
fn twenty_photos_of_ten_cameras() {
    let _turn = TURN.lock().unwrap();
    let d = desk("memory-twenty");
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/photos");
    let mut all: Vec<PathBuf> = std::fs::read_dir(&from).unwrap().map(|e| e.unwrap().path()).filter(|p| p.is_file()).collect();
    all.sort();
    assert_eq!(all.len(), 10);
    let files: Vec<PathBuf> = ["A", "B"].iter().flat_map(|k| all.iter().map(move |f| (k, f))).map(|(k, f)| {
        let p = d.dir.join(format!("{k}_{}", f.file_name().unwrap().to_string_lossy()));
        std::fs::copy(f, &p).unwrap();
        p
    }).collect();
    let o = d.f.call("media_import", json!({"paths": files}));
    let ids: Vec<&str> = o["imported"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
    let o = d.f.call("photo", json!({"op": "album", "name": "A", "ids": ids}));
    let c: Vec<String> = o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().into()).collect();
    d.f.call("photo", json!({"op": "auto", "ids": c}));
    let small = pn_base::sys::physical_memory() < 30 << 30;
    let mut bad = vec![];
    for (format, limit) in [("jpeg", 5.5), ("tiff", 6.5)] {
        let limit = if small { pn_base::sys::physical_memory() as f64 / 4e9 } else { limit };
        pn_media::cache::clear();
        std::thread::sleep(Duration::from_millis(4500));
        let was = now() as f64 / 1e9;
        let (gb, s) = most(|| export(&d, &c, json!({"format": format})));
        println!("twenty photos as {format}: {:.2} GB in all ({was:.2} before), {s:.2} s", gb + was);
        if gb + was > limit { bad.push(format!("{format}: {:.2} GB, more than {limit}", gb + was)) }
        std::fs::remove_dir_all(d.dir.join("out")).unwrap()
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// What each setting needs by itself. ONE: {"clarity": 20}.
#[test]
#[ignore = "a measurement; needs media/photos"]
fn each_by_itself() {
    let _turn = TURN.lock().unwrap();
    let d = desk("memory-each");
    let c = large(&d, 1);
    export(&d, &c, json!({}));
    for v in std::env::var("ONE").unwrap_or_else(|_| r#"{}|{"exposure": 1}|{"highlights": -40}|{"mid_detail": 30}|{"nr_luma": 20}|{"sharpening": 60}|{"texture": 20}|{"clarity": 20}|{"dehaze": 15}|{"vignette": -20}|{"grain": 20}|{"purple_fringe": 50}|{"look": "clean_cinema"}|{"straighten": 2}|{"black_and_white": 100}"#.into()).split('|') {
        d.f.call("photo", json!({"op": "edit", "ids": c, "values": serde_json::from_str::<Value>(if v == "{}" { r#"{"exposure": 0}"# } else { v }).unwrap()}));
        pn_media::cache::clear();
        std::thread::sleep(Duration::from_millis(4500));
        let was = now();
        let (gb, s) = most(|| export(&d, &c, json!({})));
        println!("{v}: {:.2} GB in all, {s:.2} s", gb + was as f64 / 1e9);
        d.f.undo();
    }
}
/// Ten of them, as many at once as there is memory for: how long one takes, and what all of them need.
#[test]
#[ignore = "a measurement; needs media/photos"]
fn ten_photos() {
    let _turn = TURN.lock().unwrap();
    let d = desk("memory-ten");
    let c = large(&d, 10);
    for _ in 0..std::env::var("ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(3) {
        pn_media::cache::clear();
        let (gb, s) = most(|| export(&d, &c, json!({})));
        println!("ten of 60 megapixels: {:.0} ms each, {gb:.1} GB", s * 100.0)
    }
}
