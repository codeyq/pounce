//! Beside what judge 24 found: files that are still being written and whose writers come back to their beginning, the sound that lies beside pictures of OP-Atom,
//! JPEG 2000 in every depth with its colours, and how large a file will be of pictures of cameras. Nothing reaches the hardware encoder.
mod common;
use common::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn render(k: &Kit, path: &Path, more: Value) -> Value {
    let mut a = json!({"op": "add", "path": path});
    more.as_object().unwrap().iter().for_each(|(n, v)| a[n] = v.clone());
    let j = k.ok("render", a);
    let mut r = Value::Null;
    for _ in 0..60 {
        r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 15}));
        if ["done", "failed", "cancelled"].iter().any(|s| r["state"] == *s) {
            break;
        }
    }
    r
}
fn done(k: &Kit, path: &Path, more: Value) -> Value {
    let r = render(k, path, more);
    assert_eq!(r["state"], "done", "{r}");
    r
}
/// A grey ramp of so many frames, with a sound that is one number all the time.
fn film(name: &str, size: [u32; 2], frames: i64) -> Kit {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": size}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": size, "audio_tracks": 1}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "ramp", "duration": format!("{frames}f")}, "mode": "append"}));
    sound(&k, 8000);
    k
}
/// The sound of the timeline is this number from now on.
fn sound(k: &Kit, v: i16) {
    let pcm: Vec<u8> = (0..96_000 * 4).flat_map(|_| v.to_le_bytes()).collect();
    let mut b = b"RIFF".to_vec();
    b.extend((36 + pcm.len() as u32).to_le_bytes());
    b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    b.extend(48000u32.to_le_bytes());
    b.extend((48000u32 * 4).to_le_bytes());
    b.extend(b"\x04\0\x10\0data");
    b.extend((pcm.len() as u32).to_le_bytes());
    b.extend(pcm);
    let p = k.dir.join(format!("{v}.wav"));
    std::fs::write(&p, b).unwrap();
    let m = k.ok("media_import", json!({"paths": [p]}));
    let d = k.ok("timeline_get", json!({}))["frames"].as_i64().unwrap();
    k.ok("place", json!({"source": {"media": m["imported"][0]["id"], "duration": format!("{d}f")}, "mode": "overwrite", "at": 0, "audio_track": "A1"}));
}
/// The number that the sound of an MXF is, of 16 bits.
fn heard(p: &Path) -> i32 {
    let c = pn_demux::open(p).unwrap_or_else(|e| panic!("{}: {e:#}", p.display()));
    let t = c.nth(pn_demux::Kind::Audio, 0).unwrap();
    let b = c.read_sample(t, &t.samples[0]).unwrap();
    (i32::from_le_bytes([0, b[3000], b[3001], b[3002]]) >> 8) / 256
}
fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".mxf")).collect();
    v.sort();
    v
}
/// The sound that would lie beside pictures of OP-Atom is there already: it is in the question whether to replace, and a name is chosen that both can have.
/// What another program put there meanwhile stays, and the job says where the sound is. Sound of an earlier render with more streams is named.
#[test]
fn the_sound_beside_belongs_to_the_pictures() {
    let k = film("mend29-atom", [160, 90], 25);
    let s = json!({"codec": "dnxhr_lb", "audio": "pcm24", "mxf_pattern": "op_atom"});
    std::fs::write(k.dir.join("film_A1.mxf"), "somebody's").unwrap();
    let p = k.dir.join("film.mxf");
    let r = k.run("render", json!({"op": "add", "path": p, "settings": s}));
    match r {
        Err(e) => assert!(e.to_string().contains("film_A1.mxf"), "{e:#}"),
        Ok(j) => {
            // (it went somewhere else, both of it)
            let r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 60}));
            let at = PathBuf::from(r["path"].as_str().unwrap());
            let belongs = pn_media::atom_sound(&at, 1);
            assert!(belongs.exists() && heard(&belongs) == 8000 || r["warnings"].to_string().contains("film_A1 2.mxf"), "{r}: {:?}", names(&k.dir));
        }
    }
    assert_eq!(std::fs::read(k.dir.join("film_A1.mxf")).unwrap(), b"somebody's", "what is somebody's stays");
    // two streams, then one: the second is of pictures that are not there any more
    let k = film("mend29-atom2", [160, 90], 25);
    let p = k.dir.join("film.mxf");
    k.ok("track", json!({"op": "add", "kind": "audio"}));
    let mut two = s.clone();
    two["audio_tracks"] = json!("main_and_tracks");
    let first = done(&k, &p, json!({"settings": two}));
    assert_eq!(names(&k.dir), ["film.mxf", "film_A1.mxf", "film_A2.mxf"]);
    let all: u64 = names(&k.dir).iter().map(|n| std::fs::metadata(k.dir.join(n)).unwrap().len()).sum();
    assert_eq!(first["size"].as_u64().or(first["bytes"].as_u64()).unwrap(), all, "its size is that of all of it: {first}");
    sound(&k, 4000);
    let r = done(&k, &p, json!({"settings": s, "overwrite": true}));
    assert_eq!((names(&k.dir).len(), heard(&k.dir.join("film_A1.mxf"))), (3, 4000));
    assert!(r["warnings"].to_string().contains("film_A2.mxf"), "{r}");
}
/// JPEG 2000 and HTJ2K of every depth: the job says it, the file has it, and the colours and the shape of pixels come back; stills too.
#[test]
fn jpeg_2000_of_every_depth() {
    let k = film("mend29-depth", [160, 90], 3);
    for (codec, bits, space) in [("jpeg2000", 8, "rec709"), ("htj2k", 12, "pq"), ("jpeg2000", 16, "hlg"), ("jpeg2000", 0, "display-p3")] {
        let p = k.dir.join(format!("{codec}{bits}.mxf"));
        let r = done(&k, &p, json!({"settings": {"codec": codec, "audio": "none", "color_space": space, "j2k_bits": bits}}));
        let want = &*if bits == 0 { 10 } else { bits }.to_string();
        assert!(r["summary"].to_string().contains(&format!("4:2:2 {want} bit")), "{r}");
        let m = k.ok("media_import", json!({"paths": [p]}));
        assert_eq!(m["imported"][0]["space"], space, "{m}");
        let v = pn_media::probe(&p).unwrap().video.remove(0);
        assert_eq!((v.bit_depth.to_string().as_str(), v.chroma), (want, 422));
        // (grey from dark to light, as the renderer drew it: the first column is darker than the last, and no code is lost at either end)
        let f = pn_media::open_video(&p, 0, Default::default()).unwrap().get(1).unwrap();
        let at = |x: usize| f.pb.map_read(0, |d, row| if want == "8" { d[45 * row + x] as u32 } else { u16::from_le_bytes([d[45 * row + x * 2], d[45 * row + x * 2 + 1]]) as u32 >> 8 }).unwrap();
        assert!(at(0) < 60 && at(159) > 120 && at(0) < at(80) && at(80) < at(159), "{codec} {want}: {} {} {}", at(0), at(80), at(159));
    }
    for (bits, space) in [(8u8, "srgb"), (16, "display-p3"), (0, "pq")] {
        // (numbers in names would make one clip of them)
        let p = k.dir.join(format!("{}.j2c", space.replace(char::is_numeric, "x")));
        let r = done(&k, &p, json!({"settings": {"kind": "still", "image_format": "j2c", "color_space": space, "j2k_bits": bits}, "from": 0, "to": 1}));
        assert_eq!(r["warnings"].to_string().contains("colour space"), space != "srgb", "{r}");
        let d = std::fs::read(&p).unwrap();
        assert_eq!(pn_j2k_bits(&d), if bits == 0 { 12 } else { bits });
        assert_eq!(k.ok("media_import", json!({"paths": [p]}))["imported"][0]["space"], space);
    }
}
/// Ssiz of the first component (T.800 A.5.1).
fn pn_j2k_bits(d: &[u8]) -> u8 {
    d[42] + 1
}
fn item(k: &Kit, id: &str) -> std::sync::Arc<pn_model::MediaItem> {
    k.p().media.values().find(|m| format!("media:{}", m.id) == id).unwrap().clone()
}
fn told(k: &Kit, id: &str) -> bool {
    k.ok("media_relink", json!({"op": "list"}))["replaced"].as_array().is_some_and(|v| v.iter().any(|x| x["id"] == id))
}
fn until(secs: u64, f: impl Fn() -> bool) -> bool {
    let t = Instant::now();
    while !f() {
        if t.elapsed() > Duration::from_secs(secs) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}
/// Recorders come back to the beginning of a file and write other times and sizes there, while it grows and when it is done; also while the project is closed.
/// It is the same recording all the time.
#[test]
fn a_beginning_that_is_written_again_is_the_same_recording() {
    let k = film("mend29-header", [160, 90], 100);
    let whole = k.dir.join("whole.mxf");
    done(&k, &whole, json!({"settings": {"codec": "dnxhr_lb", "audio": "pcm24"}}));
    let mut bytes = std::fs::read(&whole).unwrap();
    let path = k.dir.join("recording.mxf");
    let part = |b: &[u8], n: usize| std::fs::write(&path, &b[..b.len() * n / 10]).unwrap();
    part(&bytes, 3);
    let id = k.ok("media_import", json!({"paths": [path]}))["imported"][0]["id"].as_str().unwrap().to_string();
    k.ok("media_set", json!({"op": "set", "ids": [id], "values": {"growing": true}}));
    k.app.engine.doc.watch_media();
    // (the date of the Identification set, 3C06h: what a writer writes again)
    let at = bytes.windows(4).position(|w| w == [0x3c, 0x06, 0, 8]).unwrap() + 9;
    for (n, secs) in [(5usize, 1.6), (7, 2.5)] {
        bytes[at] ^= n as u8;
        part(&bytes, n);
        assert!(until(8, || item(&k, &id).info.duration.secs() > secs), "{n}: {}", item(&k, &id).info.duration.secs());
        assert!(!told(&k, &id), "{n}: it is told as another recording");
    }
    let saved = k.dir.join("p.pounce");
    k.ok("project", json!({"op": "save_as", "path": saved}));
    k.ok("project", json!({"op": "new", "name": "Other"}));
    bytes[at] ^= 0x33;
    part(&bytes, 10);
    k.ok("project", json!({"op": "open", "path": saved}));
    assert!(until(8, || item(&k, &id).info.duration.secs() > 3.9), "{}", item(&k, &id).info.duration.secs());
    assert!(!told(&k, &id), "it is told as another recording when the project is opened again");
}
/// "Still being written" is no consent: a file that became another recording before it was switched on is told all the same. And what is told stays told, however
/// often the file is looked at, until somebody takes it.
#[test]
fn growing_is_no_consent() {
    let k = film("mend29-consent", [160, 90], 60);
    let (a, b) = (k.dir.join("a.mxf"), k.dir.join("b.mxf"));
    done(&k, &a, json!({"settings": {"codec": "dnxhr_lb", "audio": "pcm24"}}));
    sound(&k, 3000);
    done(&k, &b, json!({"settings": {"codec": "dnxhr_lb", "audio": "pcm24"}}));
    let (a, b) = (std::fs::read(a).unwrap(), std::fs::read(b).unwrap());
    let path = k.dir.join("recording.mxf");
    std::fs::write(&path, &a).unwrap();
    let id = k.ok("media_import", json!({"paths": [path]}))["imported"][0]["id"].as_str().unwrap().to_string();
    std::fs::write(&path, &b).unwrap();
    k.ok("media_set", json!({"op": "set", "ids": [id], "values": {"growing": true}}));
    k.app.engine.doc.watch_media();
    assert!(until(10, || told(&k, &id)), "another recording is told");
    // a recording that grew, and lost half of it
    let path = k.dir.join("short.mxf");
    std::fs::write(&path, &a[..a.len() * 3 / 10]).unwrap();
    let id = k.ok("media_import", json!({"paths": [path]}))["imported"][0]["id"].as_str().unwrap().to_string();
    k.ok("media_set", json!({"op": "set", "ids": [id], "values": {"growing": true}}));
    std::fs::write(&path, &a[..a.len() * 8 / 10]).unwrap();
    assert!(until(10, || item(&k, &id).info.duration.secs() > 1.5), "{}", item(&k, &id).info.duration.secs());
    std::fs::write(&path, &a[..a.len() * 5 / 10]).unwrap();
    assert!(until(10, || told(&k, &id)), "half of it is gone");
    std::thread::sleep(Duration::from_secs(3));
    assert!(told(&k, &id), "it was told once, and is not any more");
    std::fs::write(&path, &a).unwrap();
    assert!(until(10, || !told(&k, &id)), "it is there again, and longer");
}
/// The rows of a file that grew and became another recording, which is taken for the item's own (`media_relink op=set`): it grows from there.
#[test]
fn what_is_accepted_is_the_recording() {
    let k = film("mend29-accept", [160, 90], 60);
    let (a, b) = (k.dir.join("a.mxf"), k.dir.join("b.mxf"));
    done(&k, &a, json!({"settings": {"codec": "dnxhr_lb", "audio": "pcm24"}}));
    sound(&k, 3000);
    done(&k, &b, json!({"settings": {"codec": "dnxhr_lb", "audio": "pcm24"}}));
    let path = k.dir.join("recording.mxf");
    let (a, b) = (std::fs::read(a).unwrap(), std::fs::read(b).unwrap());
    std::fs::write(&path, &a[..a.len() / 3]).unwrap();
    let id = k.ok("media_import", json!({"paths": [path]}))["imported"][0]["id"].as_str().unwrap().to_string();
    k.ok("media_set", json!({"op": "set", "ids": [id], "values": {"growing": true}}));
    k.app.engine.doc.watch_media();
    std::fs::write(&path, &b[..b.len() / 2]).unwrap();
    assert!(until(10, || told(&k, &id)), "another recording is told");
    k.ok("media_relink", json!({"op": "set", "id": id, "path": path}));
    assert!(!told(&k, &id));
    std::fs::write(&path, &b[..b.len() * 9 / 10]).unwrap();
    assert!(until(10, || item(&k, &id).info.duration.secs() > 2.0), "{}", item(&k, &id).info.duration.secs());
    assert!(!told(&k, &id), "what was accepted grew");
}
/// Of pictures of cameras: what is compared with the room on the disk is near what comes out, whatever the pictures are (without loss they decide it).
#[test]
fn how_large_it_will_be_of_pictures_of_cameras() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/kit");
    let mut seen = 0;
    let mut wrong = vec![];
    for clip in ["SONY ILCE-7RM5/C0011.MP4", "DJI Osmo Pocket 4/DJI_20260903093000_0007_D.MP4"] {
        let f = root.join(clip);
        if !f.exists() {
            continue;
        }
        seen += 1;
        let k = empty("mend29-large");
        k.ok("project", json!({"op": "new", "name": "P", "rate": "24", "size": [1920, 1080]}));
        let m = k.ok("media_import", json!({"paths": [f]}));
        k.ok("timeline", json!({"op": "create", "name": "T", "rate": "24", "size": [1920, 1080]}));
        k.ok("place", json!({"source": {"media": m["imported"][0]["id"], "duration": "12f"}, "mode": "append"}));
        for (name, s) in [
            ("hq.mxf", json!({"codec": "dnxhr_hq", "audio": "none"})),
            ("444.mxf", json!({"codec": "dnxhr_444", "audio": "none"})),
            ("j8.mxf", json!({"codec": "jpeg2000", "audio": "none", "j2k_bits": 8})),
            ("j10.mxf", json!({"codec": "jpeg2000", "audio": "none"})),
            ("j16.mxf", json!({"codec": "htj2k", "audio": "none", "j2k_bits": 16})),
            ("a.imf", json!({"package": "imf", "codec": "jpeg2000", "audio": "none", "sample_rate": 48000, "content_kind": "test"})),
            ("a.dcp", json!({"package": "dcp", "audio": "none", "sample_rate": 48000, "content_kind": "test"})),
            ("s.j2c", json!({"kind": "still", "image_format": "j2c"})),
        ] {
            let p = k.dir.join(name);
            let said = k.ok("render", json!({"op": "validate", "path": p, "settings": s}))["estimated_bytes"].as_f64().unwrap();
            done(&k, &p, json!({"settings": s}));
            let files = |d: &Path| std::fs::read_dir(d).unwrap().flatten().map(|e| e.metadata().unwrap().len()).sum::<u64>();
            let is = if p.is_dir() { files(&p) } else { std::fs::metadata(&p).unwrap().len() } as f64;
            println!("{clip} {name}: {:.1} MB said, {:.1} MB it has, {:.2}", said / 1e6, is / 1e6, said / is);
            if !(0.6..1.7).contains(&(said / is)) {
                wrong.push(format!("{clip} {name}: {:.2}", said / is));
            }
        }
    }
    if seen == 0 {
        return pn_base::skips::missing("media/kit");
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}
