//! Pictures that are written one by one (out-image-sequence): their numbers, their timecode, and that they are the same pictures when they come back.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

const SPACE: &str = "rec709-g24";
/// A project that changes no colour, with a timeline of this rate and a movie from its beginning.
fn film(k: &Kit, f: &Path, rate: FrameRate, start: &str, drop: bool) {
    let mut p = Project::default();
    (p.color.working, p.color.output, p.color.drt) = (SPACE.into(), SPACE.into(), "none".into());
    p.active_sequence = edit::new_sequence(&mut p, "T", rate, 320, 180, 1, 1).unwrap();
    k.app.engine.doc.reset(p);
    k.app.engine.doc.edit("tc", "", |p| { let s = p.active_sequence; let q = p.seq_mut(s)?; q.drop_frame = drop; q.start_tc = rate.from_frame(rate.parse_timecode(start).unwrap().0); Ok(()) }).unwrap();
    let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
    k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"color_space": SPACE}}));
    k.ok("place", json!({"source": {"media": m, "audio": false, "duration": "20f"}, "mode": "overwrite", "at": "0"}));
}
fn frame(k: &Kit, f: i64) -> Vec<[f32; 4]> {
    let q = k.app.engine.active().unwrap();
    let o = pn_render::RenderOpts { quality: pn_render::Quality::High, ..pn_render::RenderOpts::new(q.width, q.height) };
    pn_gpu::autorelease(|| k.app.engine.render_frame(&q, q.rate.from_frame(f), &o).unwrap()).px
}
fn write(k: &Kit, to: &Path, set: Value) -> Value {
    let j = k.ok("render", json!({"op": "add", "path": to, "from": "3f", "to": "9f", "settings": set}));
    let r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
    assert_eq!(r["state"], "done", "{r}");
    r
}
fn files(d: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}
/// (below black, and above white but in OpenEXR, there is nothing)
fn far(a: &[[f32; 4]], b: &[[f32; 4]], top: f32) -> f32 {
    a.iter().zip(b).flat_map(|(a, b)| (0..3).map(move |c| (a[c].clamp(0.0, top) - b[c].clamp(0.0, top)).abs())).fold(0.0, f32::max)
}
/// Six pictures of every format come back as they were, by their numbers.
#[test]
fn every_format_comes_back() {
    let Some(mov) = movie() else { return };
    for (ext, set, off) in [
        // (through linear light: what is nearly black is nearly that)
        ("exr", json!({"image_format": "exr", "color_space": "linear-rec709"}), 0.004),
        ("exr", json!({"image_format": "exr"}), 0.0006),
        ("dpx", json!({"image_format": "dpx10"}), 0.0011),
        ("dpx", json!({"image_format": "dpx12"}), 0.0006),
        ("dpx", json!({"image_format": "dpx16"}), 0.0006),
        // (a log of ten bits: what is nearly black is nearly that)
        ("cin", json!({"image_format": "cineon", "color_space": "cineon"}), 0.03),
        ("tif", json!({"image_format": "tiff8"}), 0.0041),
        ("tif", json!({"image_format": "tiff16"}), 0.0006),
        ("png", json!({"image_format": "png8"}), 0.0041),
        ("png", json!({"image_format": "png16"}), 0.0006),
        // (colours at half the size: on the whole)
        ("jpg", json!({"image_format": "jpeg"}), 0.03),
    ] {
        let k = empty("b-sequences");
        film(&k, &mov, FrameRate::new(25, 1), "01:00:00:00", false);
        let want: Vec<_> = (3..9).map(|f| frame(&k, f)).collect();
        let out = k.dir.join("out");
        std::fs::create_dir_all(&out).unwrap();
        let what = format!("{set}");
        let mut s = set.clone();
        s["kind"] = json!("image_sequence");
        write(&k, &out.join(format!("shot.{ext}")), s);
        // numbered by the frames of the timeline
        let names = files(&out);
        assert_eq!(names.len(), 6, "{what}: {names:?}");
        for (n, name) in names.iter().enumerate() {
            assert!(name.starts_with("shot") && name.ends_with(&format!("{:06}.{ext}", n + 3)), "{what}: {names:?}");
        }
        // and back
        let o = k.ok("media_import", json!({"paths": [out.join(&names[0])], "as_sequence": true, "rate": "25"}));
        let m = o["imported"][0]["id"].as_str().unwrap().to_string();
        let i = k.app.project().media[&m[6..].parse::<Id>().unwrap()].info.clone();
        assert_eq!((i.video[0].frames, i.container.as_str(), i.video[0].width, i.video[0].height), (6, "image_sequence", 320, 180), "{what}");
        // as deep as it was asked for, and in the space that the header says
        if let Some(bits) = match set["image_format"].as_str().unwrap() { "dpx10" | "cineon" => Some(10), "dpx12" => Some(12), "dpx16" => Some(16), _ => None } {
            assert_eq!((i.video[0].bit_depth, i.color_space.as_str()), (bits, if ext == "cin" { "cineon" } else { SPACE }), "{what}");
        }
        let has_tc = matches!(ext, "exr" | "dpx");
        assert_eq!(i.start_tc, Some(if has_tc { 3600 * 25 + 3 } else { 3 }), "{what}: {:?}", i.meta);
        let id = {
            let mut a = None;
            k.app.engine.doc.edit("new", "", |p| { let id = edit::new_sequence(p, "B", FrameRate::new(25, 1), 320, 180, 1, 1)?; p.active_sequence = id; a = Some(id); Ok(()) }).unwrap();
            a.unwrap()
        };
        assert_eq!(k.app.project().active_sequence, id);
        k.ok("place", json!({"source": {"media": m}, "mode": "overwrite", "at": "0"}));
        for (n, w) in want.iter().enumerate() {
            let got = frame(&k, n as i64);
            let top = if ext == "exr" { 8.0 } else { 1.0 };
            let d = if ext == "jpg" { got.iter().zip(w).map(|(a, b)| far(&[*a], &[*b], top) as f64).sum::<f64>() as f32 / got.len() as f32 } else { far(&got, w, top) };
            let at = (0..got.len()).max_by(|a, b| far(&got[*a..a + 1], &w[*a..a + 1], top).total_cmp(&far(&got[*b..b + 1], &w[*b..b + 1], top))).unwrap();
            assert!(d < off, "{what}: picture {n} is off by {d}: {:?} for {:?} at {at}", got[at], w[at]);
        }
        // another picture is another one
        assert!(far(&want[0], &want[5], 1.0) > 0.05);
    }
}
/// DPX and OpenEXR say the timecode of the timeline, at every rate, with the numbers that are dropped; other programs read it.
#[test]
fn pictures_say_their_timecode() {
    let Some(mov) = movie() else { return };
    for (at, (n, d, start, drop)) in [(24, 1, "10:11:12:13", false), (24_000, 1001, "00:00:10:00", false), (25, 1, "23:59:58:20", false), (30_000, 1001, "01:00:59;28", true), (30_000, 1001, "01:00:59:28", false), (60, 1, "02:03:04:50", false), (50, 1, "00:00:00:00", false)].into_iter().enumerate() {
        let rate = FrameRate::new(n, d);
        for (ext, fmt) in [("exr", "exr"), ("dpx", ["dpx10", "dpx12", "dpx16"][at % 3])] {
            let k = empty("b-sequences-tc");
            film(&k, &mov, rate, start, drop);
            let out = k.dir.join("out");
            std::fs::create_dir_all(&out).unwrap();
            write(&k, &out.join(format!("s.{ext}")), json!({"kind": "image_sequence", "image_format": fmt}));
            let names = files(&out);
            let first = rate.parse_timecode(start).unwrap().0;
            let what = format!("{rate} from {start}, {ext}");
            // the rate too: nothing is said of it at the import
            let o = k.ok("media_import", json!({"paths": [out.join(&names[0])], "as_sequence": true}));
            let m = o["imported"][0]["id"].as_str().unwrap().to_string();
            let i = k.app.project().media[&m[6..].parse::<Id>().unwrap()].info.clone();
            assert_eq!((i.tc_rate, i.start_tc), (Some(rate), Some(first + 3)), "{what}");
            // (59.94 and 60 have no such numbers here)
            assert_eq!(i.drop_frame, drop, "{what}");
            assert_eq!(rate.timecode(i.start_tc.unwrap(), i.drop_frame), rate.timecode(first + 3, drop), "{what}");
            // the first one is gone: the others have their own
            let item = k.app.project().media[&m[6..].parse::<Id>().unwrap()].clone();
            std::fs::remove_file(out.join(&names[0])).unwrap();
            // of those that were imported: they begin when they began
            let again = pn_engine::import::facts(&item, Path::new(&item.path)).unwrap_or_else(|e| panic!("{what}: {e:#}"));
            assert_eq!(again.start_tc, Some(first + 3), "{what}: without its first picture");
            film(&k, &mov, rate, start, drop);
            let o = k.ok("media_import", json!({"paths": [out.join(&names[1])], "as_sequence": true}));
            let m = o["imported"][0]["id"].as_str().unwrap().to_string();
            assert_eq!(k.app.project().media[&m[6..].parse::<Id>().unwrap()].info.start_tc, Some(first + 4), "{what}");
            // (ffprobe tells of DPX what it reads, of OpenEXR it reads none)
            if ext == "dpx"
                && rate.nominal() <= 30
                && let Ok(x) = Command::new("ffprobe").args(["-v", "error", "-show_entries", "frame_tags=timecode", "-of", "csv=p=0"]).arg(out.join(&names[2])).output()
            {
                let s = String::from_utf8_lossy(&x.stdout).trim().replace(';', ":");
                assert!(s.contains(&rate.timecode(first + 5, drop).replace(';', ":")), "{what}: ffprobe says {s}");
            }
        }
        // who does not want it has none
        let k = empty("b-sequences-none");
        film(&k, &mov, rate, start, drop);
        let out: PathBuf = k.dir.join("out");
        std::fs::create_dir_all(&out).unwrap();
        write(&k, &out.join("s.exr"), json!({"kind": "image_sequence", "image_format": "exr", "timecode_track": false}));
        let o = k.ok("media_import", json!({"paths": [out.join(&files(&out)[0])], "as_sequence": true, "rate": "24"}));
        let m = o["imported"][0]["id"].as_str().unwrap().to_string();
        assert_eq!(k.app.project().media[&m[6..].parse::<Id>().unwrap()].info.start_tc, Some(3));
    }
}
/// Cineon has no place for a space: anything but film log is refused before it is written, with what to do; stills too.
#[test]
fn cineon_holds_film_log_alone() {
    let Some(mov) = movie() else { return };
    let k = empty("b-sequences-cineon");
    film(&k, &mov, FrameRate::new(25, 1), "01:00:00:00", false);
    for kind in ["image_sequence", "still"] {
        for space in ["", "rec709", "acescct"] {
            let mut s = json!({"kind": kind, "image_format": "cineon"});
            if !space.is_empty() {
                s["color_space"] = json!(space);
            }
            let e = k.no("render", json!({"op": "add", "path": k.dir.join("no.cin"), "from": "3f", "to": "4f", "settings": s}));
            assert!(e.contains("Cineon files hold film log"), "{kind} {space}: {e}");
        }
    }
    assert!(!k.dir.join("no.cin").exists());
    let j = k.ok("render", json!({"op": "add", "path": k.dir.join("yes.cin"), "from": "3f", "to": "4f", "settings": {"kind": "still", "image_format": "cineon", "color_space": "cineon"}}));
    assert_eq!(k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 25}))["state"], "done");
    let i = pn_media::load_image(&k.dir.join("yes.cin")).unwrap();
    assert_eq!((i.w, i.h, i.color_space.as_str()), (320, 180, "cineon"));
}
