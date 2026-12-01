//! What is said of a media item in place of its file (media-attributes): every override changes the picture as reference figures say, for one item or
//! a batch, and is taken back.
mod common;
use common::*;
use pn_base::*;
use pn_engine::Engine;
use pn_model::*;
use pn_render::{Quality, RenderOpts};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A project that changes no colour: what is read is what is seen.
fn plain(name: &str, w: u32, h: u32) -> Kit {
    let k = empty(name);
    let mut p = Project::default();
    (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
    let s = edit::new_sequence(&mut p, "T", FrameRate::new(25, 1), w, h, 1, 1).unwrap();
    p.active_sequence = s;
    k.app.engine.doc.reset(p);
    k
}
/// The item of a file, and a clip of it from the beginning of the timeline.
fn place(k: &Kit, file: &Path, rate: Option<&str>) -> (String, String) {
    let mut a = json!({"paths": [file]});
    if let Some(r) = rate {
        a["rate"] = json!(r);
    }
    let m = k.ok("media_import", a)["imported"][0]["id"].as_str().unwrap().to_string();
    if !k.app.project().media[&m[6..].parse::<Id>().unwrap()].info.is_still() || rate.is_none() {
        k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"color_space": "rec709-g24"}}));
    }
    let c = k.ok("place", json!({"source": {"media": m, "audio": false}, "mode": "overwrite", "at": "0"}))["video"][0].as_str().unwrap().to_string();
    (m, c)
}
fn set(k: &Kit, m: &str, v: Value) {
    k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"attributes": v}}));
}
struct Pic {
    w: usize,
    px: Vec<[f32; 4]>,
}
impl Pic {
    fn at(&self, x: usize, y: usize) -> [f32; 3] {
        let p = self.px[y * self.w + x];
        [p[0], p[1], p[2]]
    }
}
fn picture_at(k: &Kit, t: Time) -> Pic {
    let q = k.app.engine.active().unwrap();
    let i = pn_gpu::autorelease(|| k.app.engine.render_frame(&q, t, &RenderOpts { quality: Quality::High, ..RenderOpts::new(q.width, q.height) }).unwrap());
    Pic { w: i.w as usize, px: i.px }
}
fn picture(k: &Kit) -> Pic {
    picture_at(k, Time::ZERO)
}
#[track_caller]
fn close(a: [f32; 3], b: [f32; 3], by: f32, what: &str) {
    assert!(a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= by), "{what}: {a:?} instead of {b:?}");
}
const RED: [f32; 3] = [0.8, 0.1, 0.1];
const GREEN: [f32; 3] = [0.1, 0.8, 0.1];
const BLUE: [f32; 3] = [0.1, 0.1, 0.8];
const GREY: [f32; 3] = [0.6, 0.6, 0.6];
/// Y'CbCr of Rec. 709 in the 10 bit of video levels.
fn code(c: [f32; 3]) -> [f32; 3] {
    let y = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    [64.0 + 876.0 * y, 512.0 + 896.0 * (c[2] - y) / 1.8556, 512.0 + 896.0 * (c[0] - y) / 1.5748]
}
/// What these codes are in R'G'B': at video levels, or at full ones.
fn decoded(c: [f32; 3], full: bool) -> [f32; 3] {
    let (y, cb, cr) = if full { (c[0] / 1023.0, (c[1] - 512.0) / 1023.0, (c[2] - 512.0) / 1023.0) } else { ((c[0] - 64.0) / 876.0, (c[1] - 512.0) / 896.0, (c[2] - 512.0) / 896.0) };
    [y + 1.5748 * cr, y - 0.187_324 * cb - 0.468_124 * cr, y + 1.8556 * cb]
}
/// A movie of four flat quarters: red, green / blue, grey. Software encoders; `turned` degrees by a flag of the file.
fn quarters(w: usize, h: usize, turned: u32) -> Option<PathBuf> {
    // (each call has a folder of its own: making one empties it)
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let raw = scratch(&format!("attributes-raw{}", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed))).join(format!("q{w}x{h}.yuv"));
    let mut planes: [Vec<u16>; 3] = Default::default();
    for y in 0..h {
        for x in 0..w {
            let c = code(match (x < w / 2, y < h / 2) {
                (true, true) => RED,
                (false, true) => GREEN,
                (true, false) => BLUE,
                _ => GREY,
            });
            planes[0].push(c[0].round() as u16);
            if x % 2 == 0 {
                planes[1].push(c[1].round() as u16);
                planes[2].push(c[2].round() as u16);
            }
        }
    }
    let frame: Vec<u8> = planes.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
    std::fs::write(&raw, frame.repeat(5)).unwrap();
    let (size, turn) = (format!("{w}x{h}"), format!("{turned}"));
    let mut a = vec!["-f", "rawvideo", "-pix_fmt", "yuv422p10le", "-s", &size, "-r", "25", "-color_range", "tv"];
    let input = raw.to_string_lossy().into_owned();
    a.extend(["-i", &input]);
    let upright = fixture(&format!("quarters709-{w}x{h}.mov"), &[&a[..], &["-vf", "setparams=colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv", "-c:v", "prores_ks", "-profile:v", "3", "-color_range", "tv", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-timecode", "10:00:00:00"]].concat())?;
    if turned == 0 {
        return Some(upright);
    }
    // (the flag alone: the same pictures)
    let input = upright.to_string_lossy().into_owned();
    fixture(&format!("quarters709-{w}x{h}r{turned}.mov"), &["-display_rotation", &turn, "-i", &input, "-c", "copy"])
}
/// The colours of the quarters as they are seen: top left, top right, bottom left, bottom right.
fn seen(p: &Pic, w: usize, h: usize) -> [[f32; 3]; 4] {
    [p.at(w / 4, h / 4), p.at(w * 3 / 4, h / 4), p.at(w / 4, h * 3 / 4), p.at(w * 3 / 4, h * 3 / 4)]
}
#[track_caller]
fn is(k: &Kit, w: usize, h: usize, want: [[f32; 3]; 4], what: &str) {
    for (i, (a, b)) in seen(&picture(k), w, h).into_iter().zip(want).enumerate() {
        close(a, b, 0.02, &format!("{what}, quarter {i}"));
    }
}
/// The picture of an item's card.
#[track_caller]
fn card(k: &Kit, id: Id, want: [[f32; 3]; 4], what: &str) {
    let (p, t) = (k.app.project(), std::time::Instant::now());
    let m = p.media[&id].clone();
    let tex = loop {
        // (while it is made the nearest one is shown, which may be of the turn before)
        let _ = k.app.engine.thumbs.media(&p, &m, None, Time::ZERO, 72, pn_engine::thumbs::Prio::Pointer);
        std::thread::sleep(std::time::Duration::from_millis(3));
        let s = k.app.engine.thumbs.stats();
        if s.waiting + s.running == 0 {
            if let Some(x) = k.app.engine.thumbs.media(&p, &m, None, Time::ZERO, 72, pn_engine::thumbs::Prio::Pointer) {
                break x;
            }
        }
        assert!(t.elapsed().as_secs() < 60, "no picture: {what}");
    };
    let i = pn_render::output::read_image(&pn_gpu::gpu().background, &tex, "srgb").unwrap();
    let (w, h) = (i.w as usize, i.h as usize);
    // (from gamma 2.4 to that of sRGB)
    let srgb = |v: f32| { let l = v.powf(2.4); if l <= 0.0031308 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 } };
    for (n, (a, b)) in seen(&Pic { w, px: i.px }, w, h).into_iter().zip(want).enumerate() {
        close(a, b.map(srgb), 0.04, &format!("{what}, quarter {n}"));
    }
}
#[test]
fn a_picture_is_turned() {
    let Some(f) = quarters(128, 64, 0) else { return };
    let k = plain("attr-turn", 128, 64);
    let (m, _) = place(&k, &f, None);
    let id: Id = m[6..].parse().unwrap();
    is(&k, 128, 64, [RED, GREEN, BLUE, GREY], "as it is");
    // clockwise: what was at the left is at the top
    for (turn, want, size) in [(90, [BLUE, RED, GREY, GREEN], (64, 128)), (180, [GREY, BLUE, GREEN, RED], (128, 64)), (270, [GREEN, GREY, RED, BLUE], (64, 128))] {
        set(&k, &m, json!({"rotation": turn}));
        let v = k.app.project().media[&id].info.video[0].clone();
        assert_eq!(((v.width as usize, v.height as usize), v.rotation), (size, turn), "the size it has now");
        // on a timeline of the same shape every pixel has its place
        k.ok("param_set", json!({"target": format!("timeline:{}", k.app.project().active_sequence), "values": {"size": [size.0, size.1]}}));
        is(&k, size.0, size.1, want, &format!("turned by {turn}"));
        assert_eq!(k.ok("param_get", json!({"target": m, "params": ["rotation"]}))["params"][0]["value"], turn.to_string());
        card(&k, id, want, &format!("the card, turned by {turn}"));
    }
    // a photograph, which is upright as it is read
    let k = plain("attr-turn3", 128, 64);
    let px = (0..128 * 64).map(|i| { let c = match (i % 128 < 64, i / 128 < 32) { (true, true) => RED, (false, true) => GREEN, (true, false) => BLUE, _ => GREY }; [c[0], c[1], c[2], 1.0] }).collect();
    let still = k.dir.join("still.png");
    std::fs::write(&still, pn_media::encode_image(&pn_media::Image { w: 128, h: 64, px, color_space: "rec709-g24".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap()).unwrap();
    let m = k.ok("media_import", json!({"paths": [still]}))["imported"][0]["id"].as_str().unwrap().to_string();
    k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"color_space": "rec709-g24"}}));
    k.ok("place", json!({"source": {"media": m, "duration": "1s"}, "mode": "overwrite", "at": "0"}));
    let id: Id = m[6..].parse().unwrap();
    card(&k, id, [RED, GREEN, BLUE, GREY], "the card of a photograph");
    for (turn, want, size) in [(90, [BLUE, RED, GREY, GREEN], (64, 128)), (270, [GREEN, GREY, RED, BLUE], (64, 128)), (180, [GREY, BLUE, GREEN, RED], (128, 64))] {
        set(&k, &m, json!({"rotation": turn}));
        k.ok("param_set", json!({"target": format!("timeline:{}", k.app.project().active_sequence), "values": {"size": [size.0, size.1]}}));
        is(&k, size.0, size.1, want, &format!("a photograph turned by {turn}"));
        card(&k, id, want, &format!("the card of a photograph turned by {turn}"));
    }
    // a file that says itself that it is turned, and a person who turns it back
    let Some(g) = quarters(128, 64, 270) else { return };
    let k = plain("attr-turn2", 64, 128);
    let (m, _) = place(&k, &g, None);
    let own = k.app.project().media[&m[6..].parse::<Id>().unwrap()].info.video[0].rotation;
    assert!(own == 90 || own == 270, "{own}");
    is(&k, 64, 128, if own == 90 { [BLUE, RED, GREY, GREEN] } else { [GREEN, GREY, RED, BLUE] }, "as the file says");
    set(&k, &m, json!({"rotation": 360 - own as i64}));
    k.ok("param_set", json!({"target": format!("timeline:{}", k.app.project().active_sequence), "values": {"size": [128, 64]}}));
    is(&k, 128, 64, [RED, GREEN, BLUE, GREY], "turned back");
    set(&k, &m, json!({"rotation": null}));
    assert_eq!(k.app.project().media[&m[6..].parse::<Id>().unwrap()].info.video[0].rotation, own);
    for bad in [json!(45), json!("sideways"), json!(-90)] {
        k.no("media_set", json!({"op": "set", "ids": [m], "values": {"attributes": {"rotation": bad}}}));
    }
}
/// A proxy stands in for the file: however it is stored, the picture is turned the same way, also when a person turns the item.
#[test]
fn a_proxy_is_turned_like_its_file() {
    let (Some(f), Some(flagged)) = (quarters(128, 64, 270), quarters(64, 32, 270)) else { return };
    let input = f.to_string_lossy().into_owned();
    // as another program makes it: upright, without a flag
    let upright = fixture("quarters709-upright.mov", &["-i", &input, "-vf", "scale=32:64:flags=neighbor", "-c:v", "prores_ks", "-profile:v", "3"]).unwrap();
    for (proxy, what) in [(flagged, "like the file"), (upright, "upright")] {
        let k = plain("attr-proxy", 64, 128);
        let (m, _) = place(&k, &f, None);
        let shot = |k: &Kit, proxy: bool| {
            let q = k.app.engine.active().unwrap();
            let i = pn_gpu::autorelease(|| k.app.engine.render_frame(&q, Time::ZERO, &RenderOpts { proxy, quality: Quality::High, ..RenderOpts::new(q.width, q.height) }).unwrap());
            seen(&Pic { w: i.w as usize, px: i.px }, q.width as usize, q.height as usize)
        };
        let own = shot(&k, false);
        k.ok("media_proxy", json!({"op": "attach", "ids": [m], "path": proxy}));
        for turn in [0, 90, 180, 270] {
            set(&k, &m, json!({"rotation": turn}));
            let size = if turn % 180 == 0 { [64, 128] } else { [128, 64] };
            k.ok("param_set", json!({"target": format!("timeline:{}", k.app.project().active_sequence), "values": {"size": size}}));
            let (a, b) = (shot(&k, false), shot(&k, true));
            for (i, (a, b)) in a.into_iter().zip(b).enumerate() {
                close(b, a, 0.03, &format!("{what}, turned by {turn}, quarter {i}"));
            }
        }
        set(&k, &m, json!({"rotation": 0}));
        k.ok("param_set", json!({"target": format!("timeline:{}", k.app.project().active_sequence), "values": {"size": [64, 128]}}));
        assert_eq!(shot(&k, false), own);
    }
}
/// Data levels: the same codes, read as video or as full range.
#[test]
fn levels_are_read_as_they_are_said_to_be() {
    let Some(f) = quarters(128, 64, 0) else { return };
    let k = plain("attr-range", 128, 64);
    let (m, _) = place(&k, &f, None);
    for (v, full) in [("auto", false), ("video", false), ("full", true), ("auto", false)] {
        k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"range": v}}));
        let p = picture(&k);
        for (i, c) in [RED, GREEN, BLUE, GREY].into_iter().enumerate() {
            close(seen(&p, 128, 64)[i], decoded(code(c).map(f32::round), full), 0.008, &format!("{v} {c:?}"));
        }
    }
    // the same code values in a file that says they are of the full range: the word of a person counts here too
    let input = f.to_string_lossy().into_owned();
    let full = fixture("quarters709-full.mp4", &["-i", &input, "-vf", "setparams=colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=pc,format=yuv420p", "-c:v", "libx264", "-qp", "4", "-color_range", "pc", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"]);
    let k = plain("attr-range-full", 128, 64);
    let (m, _) = place(&k, &full.unwrap(), None);
    for (v, full) in [("auto", true), ("video", false), ("full", true), ("auto", true)] {
        k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"range": v}}));
        let p = picture(&k);
        for (i, c) in [RED, GREEN, BLUE, GREY].into_iter().enumerate() {
            close(seen(&p, 128, 64)[i], decoded(code(c).map(f32::round), full), 0.014, &format!("a full file, {v} {c:?}"));
        }
    }
}
/// Pixel aspect: twice as wide pixels make a picture of twice the width.
#[test]
fn pixels_have_the_shape_that_is_said() {
    let Some(f) = quarters(64, 64, 0) else { return };
    let k = plain("attr-par", 128, 64);
    let (m, _) = place(&k, &f, None);
    let black = [0.0; 3];
    // 64 x 64 on 128 x 64: 32 columns of black on both sides
    let at = |k: &Kit, x: usize| picture(k).at(x, 16);
    close(at(&k, 16), black, 0.01, "left of it");
    close(at(&k, 48), RED, 0.02, "in it");
    close(at(&k, 80), GREEN, 0.02, "in it");
    set(&k, &m, json!({"par": 2}));
    for (x, c) in [(4, RED), (32, RED), (60, RED), (68, GREEN), (124, GREEN)] {
        close(at(&k, x), c, 0.02, &format!("column {x}"));
    }
    // half as wide: 32 columns in the middle
    set(&k, &m, json!({"par": 0.5}));
    for (x, c) in [(40, black), (52, RED), (76, GREEN), (88, black)] {
        close(at(&k, x), c, 0.02, &format!("column {x}"));
    }
    set(&k, &m, json!({"par": 0}));
    close(at(&k, 16), black, 0.01, "as the file says");
}
/// Rate conform of a run of pictures: the picture of every moment, and the length.
#[test]
fn a_run_goes_at_the_rate_that_is_said() {
    let k = plain("attr-rate", 32, 32);
    let dir = k.dir.join("run");
    std::fs::create_dir_all(&dir).unwrap();
    let grey = |n: usize| 0.1 + 0.03 * n as f32;
    for n in 0..24 {
        let img = pn_media::Image { w: 32, h: 32, px: vec![[grey(n), grey(n), grey(n), 1.0]; 32 * 32], color_space: "rec709-g24".into() };
        std::fs::write(dir.join(format!("p.{:04}.png", n + 1)), pn_media::encode_image(&img, pn_media::ImageFormat::Png16, 1.0).unwrap()).unwrap();
    }
    let m = k.ok("media_import", json!({"paths": [dir.join("p.0001.png")], "as_sequence": true, "rate": "24"}))["imported"][0]["id"].as_str().unwrap().to_string();
    k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"color_space": "rec709-g24"}}));
    let id: Id = m[6..].parse().unwrap();
    for (rate, fps) in [("24", 24.0), ("12", 12.0), ("48", 48.0), ("24", 24.0)] {
        set(&k, &m, json!({"sequence_rate": rate}));
        let i = k.app.project().media[&id].info.clone();
        assert!((i.duration.secs() - 24.0 / fps).abs() < 1e-6, "{rate}: {}", i.duration.secs());
        k.app.engine.doc.edit("clear", "", |p| { let s = p.active_sequence; Arc::make_mut(&mut p.seq_mut(s)?.video[0]).clips.clear(); Ok(()) }).unwrap();
        k.ok("place", json!({"source": {"media": m}, "mode": "overwrite", "at": "0"}));
        for f in [0i64, 3, 7, 11] {
            let t = FrameRate::new(25, 1).from_frame(f);
            let n = (t.secs() * fps + 1e-6).floor() as usize;
            close(picture_at(&k, t).at(16, 16), [grey(n.min(23)); 3], 0.006, &format!("{rate} fps at {f}: picture {n}"));
        }
    }
}
/// The first timecode in place of the file's: what is read by it, and the batch as one step.
#[test]
fn the_first_timecode_is_the_one_that_is_said() {
    let Some(f) = quarters(128, 64, 0) else { return };
    let k = plain("attr-tc", 128, 64);
    let files: Vec<PathBuf> = (0..3).map(|i| { let to = k.dir.join(format!("c{i}.mov")); std::fs::copy(&f, &to).unwrap(); to }).collect();
    let o = k.ok("media_import", json!({"paths": files}));
    let ids: Vec<String> = o["imported"].as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap().to_string()).collect();
    let tc = |id: &str| k.ok("param_get", json!({"target": id, "params": ["start_timecode"]}))["params"][0]["value"].as_str().unwrap().to_string();
    assert!(ids.iter().all(|i| tc(i) == "10:00:00:00"));
    let steps = k.app.engine.doc.position().0;
    k.ok("media_set", json!({"op": "set", "ids": ids, "values": {"attributes": {"start_tc": "01:02:03:04", "rotation": 180}, "reel": "A007"}}));
    assert_eq!(k.app.engine.doc.position().0, steps + 1, "one step");
    let p = k.app.project();
    for i in &ids {
        let m = &p.media[&i[6..].parse::<Id>().unwrap()];
        assert_eq!((m.info.start_tc, m.field("reel"), m.info.video[0].rotation), (Some(((3600 + 2 * 60 + 3) * 25) + 4), "A007", 180), "{i}");
        assert_eq!(tc(i), "01:02:03:04");
    }
    // what goes by it: the order of the recordings
    for (n, i) in ids.iter().enumerate() {
        k.ok("place", json!({"source": {"media": i, "duration": "0.2s"}, "mode": "append"}));
        k.ok("media_set", json!({"op": "set", "ids": [i], "values": {"start_timecode": format!("0{}:00:00:00", 9 - n)}}));
    }
    let o = k.ok("timeline_get", json!({"events": "source"}));
    let order: Vec<f64> = o["source_order"].as_array().unwrap().iter().map(|x| x["source_s"].as_f64().unwrap()).collect();
    assert_eq!(order, [7.0 * 3600.0, 8.0 * 3600.0, 9.0 * 3600.0]);
    // the file again
    k.ok("media_set", json!({"op": "set", "ids": ids, "values": {"start_timecode": ""}}));
    assert!(ids.iter().all(|i| tc(i) == "10:00:00:00"));
    assert!(k.app.project().media.values().all(|m| m.decode == Decode::default() || m.decode.start_tc.is_none()));
    for bad in ["25 o'clock", "01:02:03:25", "01:02:03", "-01:00:00:00", "12"] {
        let e = k.no("media_set", json!({"op": "set", "ids": [ids[0]], "values": {"start_timecode": bad}}));
        assert!(e.contains("no timecode"), "{bad}: {e}");
    }
    // it stays through a file that takes the place of this one, and through saving
    k.ok("media_set", json!({"op": "set", "ids": [ids[0]], "values": {"attributes": {"start_tc": "05:00:00:00", "rotation": 90}}}));
    let path = k.dir.join("p.pounce");
    k.ok("project", json!({"op": "save_as", "path": path}));
    k.ok("media_relink", json!({"op": "set", "id": ids[0], "path": files[1]}));
    let m = k.app.project().media[&ids[0][6..].parse::<Id>().unwrap()].clone();
    assert_eq!((m.info.start_tc, m.info.video[0].rotation, m.info.video[0].width), (Some(5 * 3600 * 25), 90, 64), "the new file is read the same way");
    let again = pn_commands::App::new(Engine::new());
    again.call(&pn_commands::Ctx::none(), "project", json!({"op": "open", "path": path})).unwrap();
    let m = again.project().media[&ids[0][6..].parse::<Id>().unwrap()].clone();
    assert_eq!((m.info.start_tc, m.info.video[0].rotation, m.decode.turn, m.decode.start_tc), (Some(5 * 3600 * 25), 90, 90, Some(5 * 3600 * 25)));
}
/// Channels of an item and of a clip: named by their numbers, left out, taken twice; what is none is refused (which channel goes where is measured in
/// audio/mixer a_tone_per_channel_through_every_mapping).
#[test]
fn channels_are_put_into_another_order() {
    let k = plain("attr-channels", 64, 64);
    let p = Project::clone(&k.app.project());
    let mut p = p;
    let s = p.active_sequence;
    let m = {
        let a = AudioStream { channels: 2, sample_rate: 48000, duration: Time::SECOND * 4, codec: "pcm16".into(), ..Default::default() };
        let info = MediaInfo { duration: Time::SECOND * 4, audio: vec![a], ..Default::default() };
        p.add_media(MediaItem { name: "two".into(), path: "/nowhere/two.wav".into(), info, offline: true, ..Default::default() })
    };
    let spec = edit::SourceSpec { media: m, want_audio: true, ..Default::default() };
    let made = edit::place(&mut p, s, &spec, edit::PlaceMode::Append, Time::ZERO, None, None, None).unwrap();
    let c = made.audio[0];
    k.app.engine.doc.reset(p);
    let (item, clip) = (format!("media:{m}"), format!("clip:{c}"));
    let of = |k: &Kit| (k.app.project().media[&m].channel_order.clone(), k.app.project().active().unwrap().clip(c).unwrap().channel_order.clone());
    for (v, want) in [
        (json!([2, 1]), vec![2u8, 1]), (json!("2 1"), vec![2, 1]), (json!("2, 1"), vec![2, 1]), (json!([1, 0]), vec![1, 0]), (json!([1, null]), vec![1, 0]), (json!("- 1"), vec![0, 1]), (json!([2, 2]), vec![2]),
        (json!([1, 2]), vec![]), (json!([2, 1]), vec![2, 1]), (json!(null), vec![]), (json!(""), vec![]),
    ] {
        k.ok("media_set", json!({"op": "set", "ids": [item], "values": {"audio_map": v}}));
        assert_eq!(of(&k), (want, vec![]), "{v}");
    }
    k.ok("param_set", json!({"target": clip, "values": {"channel_order": "2 1"}}));
    assert_eq!(of(&k), (vec![], vec![2, 1]));
    let read = |t: &str| k.ok("param_get", json!({"target": t, "params": ["channel_order"]}))["params"][0]["value"].clone();
    assert_eq!((read(&clip), read(&item)), (json!("2 1"), json!("")));
    k.ok("param_set", json!({"target": item, "values": {"channel_order": "– 2"}}));
    assert_eq!((read(&item), of(&k).0), (json!("–"), vec![0]), "the second place has its own channel anyway");
    let was = k.app.project();
    for (t, v) in [(&item, "3"), (&clip, "1 2 3"), (&clip, "left"), (&item, "1 -2"), (&clip, "99")] {
        let e = k.no("param_set", json!({"target": t, "values": {"channel_order": v}}));
        assert!(e.contains("channel_order") && e.len() > 30, "{v}: {e}");
    }
    let e = k.no("media_set", json!({"op": "set", "ids": [item], "values": {"audio_map": [1.5]}}));
    assert!(e.contains("numbers of channels"), "{e}");
    assert!(*was == *k.app.project());
    // it is saved, and taken away with the rest of the sound's attributes
    let path = k.dir.join("c.pounce");
    k.ok("project", json!({"op": "save_as", "path": path}));
    let again = pn_commands::App::new(Engine::new());
    again.call(&pn_commands::Ctx::none(), "project", json!({"op": "open", "path": path})).unwrap();
    assert_eq!((again.project().media[&m].channel_order.clone(), again.project().active().unwrap().clip(c).unwrap().channel_order.clone()), of(&k));
    k.ok("edit", json!({"op": "remove_attributes", "clips": [clip], "what": ["audio"]}));
    assert_eq!(of(&k).1, Vec::<u8>::new());
}
use pn_model::decode::Decode;
