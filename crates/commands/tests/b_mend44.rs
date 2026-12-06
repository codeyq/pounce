//! What judge 38 found : charts of movies that were made for a display, cameras whose clocks count differently, files beside an AMF, pictures that effects bend.
mod common;
mod cutting;
use pn_base::*;
use pn_color::chart::{Chart, lab};
use pn_color::{D65, space};
use pn_commands::difference::de2000;
use pn_media::{Image, ImageFormat};
use pn_model::*;
use pn_render::{Quality, RenderOpts};
use serde_json::json;

const NTSC: FrameRate = FrameRate::new(30000, 1001);
/// Two cameras that count alike and run at once stay together to the frame, whatever a third one counts; and that one shows the same time of the day.
#[test]
fn cameras_that_count_alike_stay_together() {
    let k = common::empty("m44-cameras");
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    // two without drop frame, the second one ten minutes and three frames later, and one with it
    let all = [("a", "10:00:00:00", 3600), ("b", "10:10:00:03", 600), ("c", "10:00:00;00", 60), ("d", "10:30:00:00", 60)];
    let ids: Vec<Id> = all
        .iter()
        .map(|(n, tc, secs)| {
            let frames = secs * 30;
            let d = NTSC.from_frame(frames);
            let v = VideoStream { codec: "h264".into(), rate: NTSC, duration: d, width: 640, height: 360, frames, par: 1.0, ..Default::default() };
            let (at, drop) = NTSC.parse_timecode(tc).unwrap();
            p.add_media(MediaItem { name: (*n).into(), path: format!("/nowhere/{n}"), info: MediaInfo { duration: d, start_tc: Some(at), drop_frame: drop, tc_rate: Some(NTSC), video: vec![v], ..Default::default() }, offline: true, ..Default::default() })
        })
        .collect();
    k.app.engine.doc.edit("x", "", |q| { *q = p.clone(); Ok(()) }).unwrap();
    let find = |of: &[usize]| -> Vec<f64> {
        let names: Vec<String> = of.iter().map(|i| format!("media:{}", ids[*i])).collect();
        let o = k.ok("media_sync", json!({"op": "find", "ids": names, "method": "timecode", "reference": names[0]}));
        names.iter().map(|n| o["items"].as_array().unwrap().iter().find(|x| x["media"] == **n).unwrap()["at_s"].as_f64().unwrap()).collect()
    };
    let later = NTSC.from_frame(18_003).secs();
    assert!((find(&[0, 1])[1] - later).abs() < 1e-5);
    let v = find(&[0, 1, 2, 3]);
    println!("{v:?}");
    assert!((v[1] - later).abs() < 1e-5 && v[2].abs() < 0.1 && (v[3] - NTSC.from_frame(54_000).secs()).abs() < 1e-5, "{v:?}");
}

// ------------------------------------------------------------------ charts
const W: usize = 480;
const H: usize = 320;
/// A chart that fills the picture, as codes of a space; what the light of the room does to it.
fn chart(k: &common::Kit, of: &Chart, id: &str, light: f64) -> String {
    let s = space(id);
    let l = of.light(s.gamut, D65);
    let px = (0..W * H).map(|i| {
        let (x, y) = ((i % W) as f64 / W as f64 * 6.0, (i / W) as f64 / H as f64 * 4.0);
        let on = |t: f64| (0.06..0.94).contains(&t.fract());
        let c = if on(x) && on(y) { l[y as usize * 6 + x as usize] } else { [0.03; 3] };
        let c = [c[0] * 1.06, c[1], c[2] * 0.85].map(|v| s.tf.encode((v * light).min(if s.scene_referred() { 1e3 } else { 1.0 })) as f32);
        [c[0], c[1], c[2], 1.0]
    });
    let f = k.dir.join(format!("{id}.png"));
    pn_media::save_image(&f, &Image { w: W as u32, h: H as u32, px: px.collect(), color_space: "srgb".into() }, ImageFormat::Png16, 1.0).unwrap();
    let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    k.ok("color_manage", json!({"op": "input", "ids": [m], "space": id}));
    k.ok("place", json!({"source": {"media": m, "duration": "2s"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string()
}
/// How far every patch is from the chart on the display, white at 203 nits where it is one of HDR.
fn far(k: &common::Kit, out: &str, of: &Chart) -> Vec<f64> {
    let q = k.app.engine.active().unwrap();
    let img = k.app.engine.render_frame(&q, Time::SECOND, &RenderOpts { quality: Quality::High, exact: true, output: Some(out.into()), ..RenderOpts::new(W as u32, H as u32) }).unwrap();
    let (d, want) = (space(out), of.light(space(out).gamut, D65));
    (0..24)
        .map(|i| {
            let (x, y) = (((i % 6) as f64 + 0.5) / 6.0 * W as f64, ((i / 6) as f64 + 0.5) / 4.0 * H as f64);
            let c = img.px[y as usize * W + x as usize];
            let v = [0, 1, 2].map(|k| d.tf.decode(c[k] as f64));
            let v = if d.tf == pn_color::Transfer::Hlg { pn_color::hlg_light(v, d.gamut.luma()).map(|n| n / 203.0) } else { v };
            de2000(lab(d.gamut, D65, v), lab(d.gamut, D65, want[i].map(|v| v.max(0.0))))
        })
        .collect()
}
/// "As shown" is as this clip is shown: an SDR movie on a display of HDR, a movie of HLG on one of its own kind and on one of PQ, a camera on one of HLG; and what is told is so.
#[test]
fn a_chart_of_a_movie_on_displays_of_hdr() {
    let of = Chart::named("colorchecker").unwrap();
    let mut bad = vec![];
    for (id, light, outs) in [("rec709", 1.0, ["pq", "hlg"]), ("hlg", 1.0, ["pq", "hlg"]), ("slog3-sgamut3cine", 1.0, ["hlg", "pq"])] {
        for out in outs {
            let k = common::empty(&format!("m44-chart-{id}-{out}"));
            k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [W, H]}));
            k.ok("color_manage", json!({"op": "set", "values": {"output": out, "peak_nits": 1000}}));
            let c = chart(&k, &of, id, light);
            let before = far(&k, out, &of).iter().sum::<f64>() / 24.0;
            let o = k.ok("grade", json!({"op": "chart", "clip": c, "display": out, "quad": [[0, 0], [1, 0], [1, 1], [0, 1]]}));
            let e = far(&k, out, &of);
            // (a look in HDR does not reach what lies outside of Rec.709)
            let worst = (0..24).max_by(|a, b| e[*a].total_cmp(&e[*b])).unwrap();
            let (mean, max) = (e.iter().sum::<f64>() / 24.0, e.iter().copied().fold(0.0, f64::max));
            println!("{id} on {out}: {before:.1} before, {mean:.2} now, {max:.2} at most (patch {worst}); said {}", o["delta_e"]["mean"]);
            if mean > 0.5 || max > 4.5 || (o["delta_e"]["mean"].as_f64().unwrap() - mean).abs() > 0.5 {
                bad.push(format!("{id} on {out}: {before:.1} before, {mean:.2} now, {max:.1} at most, said {}", o["delta_e"]["mean"]))
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// A clip that a LUT shows is refused, and nothing is changed.
#[test]
fn a_chart_behind_a_lut() {
    let of = Chart::named("colorchecker").unwrap();
    let k = common::empty("m44-chart-lut");
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [W, H]}));
    let c = chart(&k, &of, "slog3-sgamut3cine", 1.0);
    let cube: String = std::iter::once("LUT_3D_SIZE 2\n".to_string()).chain((0..8).map(|i| format!("{} {} {}\n", i & 1, i >> 1 & 1, i >> 2))).collect();
    let f = k.dir.join("a.cube");
    std::fs::write(&f, cube).unwrap();
    k.ok("grade", json!({"op": "pipeline", "clips": [c], "mode": "lut", "lut": f, "lut_input": "native"}));
    let was = serde_json::to_vec(&*k.p()).unwrap();
    let e = k.no("grade", json!({"op": "chart", "clip": c, "display": "rec709", "quad": [[0, 0], [1, 0], [1, 1], [0, 1]]}));
    assert!(e.contains("is not shown by the rendering of Pounce") && serde_json::to_vec(&*k.p()).unwrap() == was, "{e}");
}

// ------------------------------------------------------------------ AMF
/// The look of an AMF goes beside what somebody else has there, and the next time in its own place.
#[test]
fn looks_beside_an_amf() {
    let k = common::empty("m44-amf");
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [W, H]}));
    let c = chart(&k, &Chart::named("colorchecker").unwrap(), "slog3-sgamut3cine", 1.0);
    k.ok("color_manage", json!({"op": "set", "values": {"science": "aces", "aces_output": "rec709"}}));
    let to = k.dir.join("to");
    std::fs::create_dir_all(&to).unwrap();
    std::fs::write(to.join("shot.look.clf"), "somebody's").unwrap();
    for (y, name) in [(0.5, "shot.look 2.clf"), (0.5, "shot.look 2.clf"), (0.6, "shot.look 2.clf")] {
        k.ok("grade", json!({"op": "set_curve", "clip": c, "curve": "y", "points": [[0, 0], [0.4, y], [1, 1]]}));
        let o = k.ok("grade", json!({"op": "amf_export", "clip": c, "path": to.join("shot.amf"), "overwrite": true}));
        assert!(o["look_file"].as_str().unwrap().ends_with(name), "{o}");
        // what it names is what lies there
        let a = pn_interchange::amf::read(&std::fs::read(to.join("shot.amf")).unwrap()).unwrap();
        let l = a.looks.iter().find(|l| !l.is.file.is_empty()).unwrap();
        assert_eq!((l.is.file.as_str(), l.is.sha256.as_str()), (name, pn_engine::hash::sha256(&std::fs::read(to.join(name)).unwrap()).as_str()));
    }
    let n = std::fs::read_dir(&to).unwrap().count();
    assert!(n == 3 && std::fs::read_to_string(to.join("shot.look.clf")).unwrap() == "somebody's", "{n} files");
}

// ------------------------------------------------------------------ pictures that effects bend
/// Every edge of a picture that an effect bends comes to the edge of the frame, and two of them lie at even distances.
#[test]
fn bent_pictures_come_to_the_edge() {
    use cutting::*;
    let seen = |f: &Film| -> [i64; 4] {
        let p = f.app.project();
        let s = p.active().unwrap().clone();
        let px = pn_gpu::autorelease(|| f.app.engine.render_frame(&s, Time(0), &RenderOpts { raw: true, ..RenderOpts::new(s.width, s.height) }).unwrap().px);
        let mut b = [i64::MAX, i64::MAX, i64::MIN, i64::MIN];
        px.iter().enumerate().filter(|(_, c)| c[0].max(c[1]).max(c[2]) > 0.4).for_each(|(i, _)| {
            let (x, y) = ((i % 640) as i64, (i / 640) as i64);
            b = [b[0].min(x), b[1].min(y), b[2].max(x + 1), b[3].max(y + 1)]
        });
        b
    };
    let mut bad = vec![];
    for (fx, set) in [("lens_distortion", json!({"amount": 40})), ("curve_warp", json!({"top_left": [0.3, 0.2], "bottom_left": [0.3, 0.8]})), ("warp", json!({}))] {
        let f = picture_film(&format!("m44-{fx}"), 1, (320, 180), (640, 360), |_, _, _| [1.0; 3]);
        f.call("param_set", json!({"target": f.clip, "values": {"zoom": [0.4, 0.4]}}));
        f.call("fx", json!({"op": "add", "target": f.clip, "type": fx, "values": set}));
        for (i, (anchor, edge)) in [("left", 0), ("top", 0), ("right", 640), ("bottom", 360)].into_iter().enumerate() {
            let o = f.call("edit", json!({"op": "align_frame", "clips": [f.clip], "anchor": anchor, "at": 0}));
            let b = seen(&f);
            println!("{fx} {anchor}: {b:?} {}", o["warnings"]);
            if (b[i] - edge).abs() > 1 && o["warnings"].is_null() {
                bad.push(format!("{fx}: {anchor} at {b:?}"))
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// A multicam clip shows what its first camera shows, whether that one leaves out numbers or not.
#[test]
fn a_multicam_clip_shows_the_time_code_of_its_camera() {
    let mut bad = vec![];
    for tc in ["10:00:00:00", "10:00:00;00"] {
        let k = common::empty("m44-multicam");
        let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
        let (at, drop) = NTSC.parse_timecode(tc).unwrap();
        let d = NTSC.from_frame(900);
        let v = VideoStream { codec: "h264".into(), rate: NTSC, duration: d, width: 640, height: 360, frames: 900, par: 1.0, ..Default::default() };
        let info = MediaInfo { duration: d, start_tc: Some(at), drop_frame: drop, tc_rate: Some(NTSC), video: vec![v], ..Default::default() };
        let ids: Vec<String> = ["a", "b"].iter().map(|n| format!("media:{}", p.add_media(MediaItem { name: (*n).into(), path: format!("/nowhere/{n}"), info: info.clone(), offline: true, ..Default::default() }))).collect();
        k.app.engine.doc.edit("x", "", |q| { *q = p.clone(); Ok(()) }).unwrap();
        k.ok("multicam", json!({"op": "create", "media": ids, "method": "timecode", "name": "M"}));
        let s = k.p().sequences.values().find(|s| s.multicam).unwrap().clone();
        let shown = s.rate.timecode(s.rate.to_frame(s.start_tc), s.drop_frame);
        if shown != tc {
            bad.push(format!("{tc}: {shown}"))
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
