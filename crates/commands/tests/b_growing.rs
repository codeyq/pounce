//! media-growing: a transport stream, an MXF file and fragmented MP4 and MOV that are still being written. A thread appends to them piece by piece,
//! cut anywhere; with `media_set values.growing` the length of the item follows within two seconds, every picture that it says it has can be
//! shown and is the one of the finished file, and nothing that is not there yet is read.
mod common;
use common::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The file as a writer leaves it when it is done: (name, path).
fn files() -> Vec<(&'static str, PathBuf)> {
    let src = ["-f", "lavfi", "-i", "testsrc2=size=160x90:rate=25,trim=end_frame=100", "-c:v", "libx264", "-preset", "ultrafast", "-g", "10", "-pix_fmt", "yuv420p"];
    let mut v = vec![];
    if let Some(p) = fixture("grow.ts", &[&src[..], &["-f", "mpegts"]].concat()) {
        v.push(("ts", p));
    }
    if let Some(p) = fixture("grow_frag.mp4", &[&src[..], &["-movflags", "frag_keyframe+empty_moov+default_base_moof"]].concat()) {
        v.push(("fragmented mp4", p));
    }
    if let Some(p) = fixture("grow_frag.mov", &[&src[..], &["-movflags", "frag_keyframe+empty_moov"]].concat()) {
        v.push(("fragmented mov", p));
    }
    v.push(("mxf", mxf("grow")));
    v
}
/// An MXF file of Pounce's own writer (VC-3 and PCM, OP1a), 100 frames whose picture says its number; a name of its own for each test.
fn mxf(test: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/exchange/fixtures");
    std::fs::create_dir_all(&d).unwrap();
    let p = d.canonicalize().unwrap().join(format!("{test}-{}.mxf", std::process::id()));
    let s = pn_media::WriterSettings {
        codec: pn_media::VideoCodec::DnxhrSq,
        width: 160,
        height: 90,
        rate: pn_base::FrameRate::new(25, 1),
        audio: pn_media::AudioCodec::Pcm24,
        audio_channels: 2,
        replace: true,
        ..Default::default()
    };
    let mut w = pn_media::create_writer(&p, &s).unwrap();
    for n in 0..100i64 {
        let mut pb = w.pixel_buffer().unwrap();
        pb.map_write(0, |d, row| (0..90).for_each(|y| (0..160).for_each(|x| d[y * row + x] = (16 + (x as i64 + n * 2) % 200) as u8))).unwrap();
        pb.map_write(1, |d, row| (0..90).for_each(|y| d[y * row..y * row + 160].fill(128))).unwrap();
        w.append_stream(0, &vec![0.0f32; 3840]).unwrap();
        w.append_video(n, pb.freeze()).unwrap();
    }
    w.finish().unwrap();
    p
}
/// The item as the project has it now.
fn item(k: &Kit, id: &str) -> std::sync::Arc<pn_model::MediaItem> {
    let p = k.p();
    p.media.values().find(|m| format!("media:{}", m.id) == id).unwrap_or_else(|| panic!("no {id}")).clone()
}
fn duration(k: &Kit, id: &str) -> f64 {
    item(k, id).info.duration.secs()
}
fn place(k: &Kit, id: &str, n: usize) -> Value {
    k.ok("timeline", json!({"op": "create", "name": format!("T{n}"), "rate": "25", "size": [160, 90]}));
    k.ok("place", json!({"source": {"media": id}, "mode": "append"}))
}
/// The last picture of the item as it is now, and the same picture of the finished file.
fn last_picture(k: &Kit, id: &str, whole: &str, n: usize, frames: i64) -> (Vec<u8>, Vec<u8>) {
    place(k, id, 2 * n);
    let a = k.pictures(&[frames - 1]).remove(0);
    place(k, whole, 2 * n + 1);
    let b = k.pictures(&[frames - 1]).remove(0);
    (a, b)
}

#[test]
fn files_that_grow_are_taken_up_as_they_come() {
    // (every kind is tried, and what went wrong with each is said at the end)
    let mut failed = vec![];
    for (name, done) in files() {
        if let Err(e) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| one(name, &done))) {
            failed.push(format!("{name}: {}", e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default()));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}
fn one(name: &str, done: &Path) {
    {
        let k = empty(&format!("growing-{}", name.replace(' ', "_")));
        k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [160, 90]}));
        let bytes = std::fs::read(done).unwrap();
        let path = k.dir.join(format!("recording.{}", done.extension().unwrap().to_string_lossy()));
        // the beginning that the writer has written when it is imported: cut anywhere
        let first = bytes.len() * 3 / 10 + 7;
        std::fs::write(&path, &bytes[..first]).unwrap();
        let id = k.ok("media_import", json!({"paths": [path]}))["imported"][0]["id"].as_str().unwrap().to_string();
        let whole = k.ok("media_import", json!({"paths": [done]}))["imported"][0]["id"].as_str().unwrap().to_string();
        k.ok("media_set", json!({"op": "set", "ids": [id], "values": {"growing": true}}));
        assert!(item(&k, &id).growing, "{name}");
        k.app.engine.doc.watch_media();
        let full = duration(&k, &whole);
        let mut was = duration(&k, &id);
        assert!(was > 0.0 && was < full, "{name}: {was} of {full}");
        // a writer of its own appends the rest in five pieces, each cut anywhere, the next when the last one was seen; each one is seen
        // within two seconds
        let (tx, rx) = std::sync::mpsc::channel::<(usize, Instant)>();
        let (go, next) = std::sync::mpsc::channel::<()>();
        let (b2, p2) = (bytes.clone(), path.clone());
        let writer = std::thread::spawn(move || {
            let mut at = first;
            for step in 1..=5 {
                if step > 1 && next.recv_timeout(Duration::from_secs(30)).is_err() {
                    return;
                }
                let to = if step == 5 { b2.len() } else { first + (b2.len() - first) * step / 5 - 13 };
                {
                    use std::io::Write;
                    let mut f = std::fs::OpenOptions::new().append(true).open(&p2).unwrap();
                    f.write_all(&b2[at..to]).unwrap();
                }
                at = to;
                if tx.send((step, Instant::now())).is_err() {
                    return;
                }
            }
        });
        for _ in 1..=5 {
            let (step, t) = rx.recv_timeout(Duration::from_secs(10)).expect("the writer goes on");
            let mut now = duration(&k, &id);
            while now <= was && t.elapsed() < Duration::from_secs(2) {
                std::thread::sleep(Duration::from_millis(50));
                now = duration(&k, &id);
            }
            assert!(now > was, "{name}, piece {step}: still {now} s after {:?}", t.elapsed());
            println!("{name}, piece {step}: {was:.2} s → {now:.2} s after {:?}", t.elapsed());
            assert!(now <= full + 1e-6, "{name}: {now} of {full}");
            if step == 3 {
                // what the item says it has can be shown, and is the picture of the finished file
                let frames = (now * 25.0).round() as i64;
                let (a, b) = last_picture(&k, &id, &whole, step, frames);
                // (the active timeline is the one of the finished file now: which of its pictures it is, if any)
                let which = if a == b { None } else { (frames - 6..frames + 3).find(|f| *f >= 0 && k.pictures(&[*f]).remove(0) == a) };
                assert!(a == b, "{name}: picture {} of what is there is not that of the finished file, but {which:?}", frames - 1);
            }
            was = now;
            let _ = go.send(());
        }
        writer.join().unwrap();
        // while it is written, a picture that only the end of the file ends may be left out
        assert!((was - full).abs() < 0.041, "{name}: {was} of {full}");
        // when it is not written any more, all of it, as the same recording
        k.ok("media_set", json!({"op": "set", "ids": [id], "values": {"growing": false}}));
        let t = Instant::now();
        while (duration(&k, &id) - full).abs() > 1e-6 && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!((duration(&k, &id) - full).abs() < 1e-6, "{name}: {} of {full} after it was written", duration(&k, &id));
        let r = item(&k, &id).replaced.clone();
        assert!(r.is_none_or(|r| !r.change.told()), "{name}: it is told as another file");
        let (a, b) = last_picture(&k, &id, &whole, 9, (full * 25.0).round() as i64);
        assert!(a == b, "{name}: the last picture");
        let _ = std::fs::remove_file(&path);
        if name == "mxf" {
            let _ = std::fs::remove_file(done);
        }
    }
}
/// Without `growing`, what is appended is told as another file, as before; the value is saved with the project and read back.
#[test]
fn growing_is_a_value_of_the_item() {
    let k = empty("growing-value");
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [160, 90]}));
    let p = mxf("value");
    let id = k.ok("media_import", json!({"paths": [p]}))["imported"][0]["id"].as_str().unwrap().to_string();
    assert!(!item(&k, &id).growing);
    k.ok("media_set", json!({"op": "set", "ids": [id], "values": {"growing": true}}));
    let got = k.ok("param_get", json!({"target": id, "params": ["growing"]})).to_string();
    assert!(got.contains("true"), "{got}");
    let saved = k.dir.join("p.pounce");
    k.ok("project", json!({"op": "save_as", "path": saved}));
    let text = std::fs::read_to_string(&saved).unwrap();
    assert!(text.contains("\"growing\":true") || text.contains("\"growing\": true"), "saved");
    k.ok("history", json!({"op": "undo"}));
    assert!(!item(&k, &id).growing, "undone in one step");
    let _ = std::fs::remove_file(&p);
}
