//! out-dnx-mxf through the command: `render op=add` with `codec=dnxhr_*` writes MXF (OP1a, or OP-Atom with `mxf_pattern`), which Pounce imports
//! and reads frame for frame, with its sound in sync. The encoder is VC-3 of the processor: nothing reaches the hardware encoder.
mod common;
use common::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// 48 kHz stereo: a click at the beginning of every second, otherwise silence.
fn wav(p: &Path, secs: usize) -> PathBuf {
    let pcm: Vec<u8> = (0..48000 * secs).flat_map(|i| { let x: i16 = if i % 48000 < 48 { 20000 } else { 0 }; [x, x] }).flat_map(i16::to_le_bytes).collect();
    let mut b = b"RIFF".to_vec();
    b.extend((36 + pcm.len() as u32).to_le_bytes());
    b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    b.extend(48000u32.to_le_bytes());
    b.extend((48000u32 * 4).to_le_bytes());
    b.extend(b"\x04\0\x10\0data");
    b.extend((pcm.len() as u32).to_le_bytes());
    b.extend(pcm);
    std::fs::write(p, &b).unwrap();
    p.into()
}
fn kit(name: &str) -> Kit {
    let k = empty(name);
    let click = wav(&k.dir.join("click.wav"), 2);
    k.ok("project", json!({"op": "new", "name": "P", "rate": "25", "size": [320, 180]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180], "audio_tracks": 1}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "ramp", "duration": 2}, "mode": "append"}));
    let m = k.ok("media_import", json!({"paths": [click]}));
    let id = m["imported"][0]["id"].as_str().unwrap().to_string();
    k.ok("place", json!({"source": {"media": id}, "mode": "overwrite", "at": 0, "audio_track": "A1"}));
    k
}
fn render(k: &Kit, path: &Path, settings: Value) -> Value {
    let j = k.ok("render", json!({"op": "add", "path": path, "settings": settings}));
    let mut r = Value::Null;
    for _ in 0..40 {
        r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 15}));
        if ["done", "failed", "cancelled"].iter().any(|s| r["state"] == *s) {
            break;
        }
    }
    assert_eq!(r["state"], "done", "{r}");
    r
}

/// OP1a of every class: imported, it is VC-3 of its size, depth and colours, 50 frames, and its sound clicks where the pictures say a second
/// begins. DNxHR 444 comes back as Y'CbCr 4:4:4 to Pounce's reader: the grey of the ramp has neutral colours (read as RGB they would be its levels).
#[test]
fn every_class_is_rendered_and_read_back() {
    let k = kit("b_mxf_classes");
    for (codec, bits) in [("dnxhr_lb", 8), ("dnxhr_sq", 8), ("dnxhr_hq", 8), ("dnxhr_hqx", 10), ("dnxhr_444", 10)] {
        let path = k.dir.join(format!("{codec}.mxf"));
        render(&k, &path, json!({"codec": codec, "audio": "pcm24", "rate": "25"}));
        let c = pn_demux::open(&path).unwrap();
        let v = c.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).unwrap();
        let vd = v.video.as_ref().unwrap();
        assert_eq!((v.codec.as_str(), v.samples.len(), vd.coded_w, vd.coded_h, vd.bit_depth), ("dnxhd", 50, 320, 180, bits), "{codec}");
        assert_eq!(vd.chroma, if codec == "dnxhr_444" { 444 } else { 422 }, "{codec}");
        if codec == "dnxhr_444" {
            let s = pn_media::open_video(&path, 0, pn_media::OpenOptions::default()).unwrap();
            let f = s.get(25).unwrap();
            // (samples of more than 8 bits lie at the top of 16)
            assert!(matches!(f.layout, pn_media::Layout::BiPlanar { chroma_w: 1, chroma_h: 1, bits: 10.. }), "{:?}", f.layout);
            let mid = f.pb.map_read(1, |d, row| [0, 2].map(|k| u16::from_le_bytes([d[90 * row + 160 * 4 + k], d[90 * row + 160 * 4 + k + 1]]) >> 6)).unwrap();
            assert!(mid.iter().all(|c| (*c as i32 - 512).abs() <= 3), "{codec}: Cb and Cr of grey are {mid:?}");
        }
        let a = c.tracks.iter().find(|t| t.kind == pn_demux::Kind::Audio).unwrap();
        assert_eq!(a.samples.iter().map(|s| s.dur as u64).sum::<u64>(), 96_000, "{codec}");
        // the clicks: at 0 and 1 second, nowhere else
        let r = pn_demux::Reader::open(&path).unwrap();
        let mut loud = vec![];
        for s in a.samples.iter() {
            let mut b = vec![0u8; s.size as usize];
            r.read_at(s.offset, &mut b).unwrap();
            for (i, f) in b.chunks_exact(6).enumerate() {
                let x = i32::from_le_bytes([0, f[0], f[1], f[2]]) >> 8;
                if x.abs() > 1 << 20 && loud.last().is_none_or(|l: &i64| s.pts + i as i64 - l > 1000) {
                    loud.push(s.pts + i as i64);
                }
            }
        }
        assert_eq!(loud, vec![0, 48000], "{codec}");
        // as Pounce imports it
        let m = k.ok("media_import", json!({"paths": [path]}));
        let id = m["imported"][0]["id"].as_str().unwrap().to_string();
        let info = k.ok("media_get", json!({"ids": [id], "fields": ["streams"]}));
        let s = info.to_string();
        assert!(s.contains("dnx") || s.contains("DNx"), "{codec}: {s}");
    }
}
/// OP-Atom: the pictures in the file that was named, the sound beside it, both as long as the timeline.
#[test]
fn op_atom_is_rendered_as_two_files() {
    let k = kit("b_mxf_atom");
    let path = k.dir.join("atom.mxf");
    render(&k, &path, json!({"codec": "dnxhr_sq", "audio": "pcm24", "mxf_pattern": "op_atom"}));
    let v = pn_demux::open(&path).unwrap();
    let a = pn_demux::open(&k.dir.join("atom_A1.mxf")).unwrap();
    let vt = v.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).unwrap();
    let at = a.tracks.iter().find(|t| t.kind == pn_demux::Kind::Audio).unwrap();
    assert_eq!(vt.samples.len(), 50);
    assert!(v.tracks.iter().all(|t| t.kind != pn_demux::Kind::Audio));
    assert_eq!(at.samples.iter().map(|s| s.dur as u64).sum::<u64>(), 96_000);
}
/// What cannot be is said before a frame is rendered: VC-3 is of MXF, MXF holds VC-3 and PCM.
#[test]
fn what_cannot_be_is_said() {
    let k = kit("b_mxf_refused");
    for (path, settings, words) in [
        ("x.mov", json!({"codec": "dnxhr_hq"}), "mxf"),
        ("x.mxf", json!({"codec": "h264"}), "VC-3"),
        ("x.mxf", json!({"codec": "dnxhr_hq", "audio": "aac"}), "PCM"),
    ] {
        let e = k.no("render", json!({"op": "add", "path": k.dir.join(path), "settings": settings}));
        assert!(e.contains(words), "{path} {settings}: {e}");
    }
}
