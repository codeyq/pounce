//! media-mattes: mattes that are attached to a recording, for keying and for compositing, frame by frame by their timecodes.
mod cutting;
use cutting::*;
use pn_media::{Image, ImageFormat};
use serde_json::json;
use std::path::PathBuf;

const W: u32 = 320;
const H: u32 = 180;
/// A run of pictures with a first timecode (25 frames a second).
fn run(f: &Film, name: &str, n: usize, tc: &str, px: impl Fn(usize, u32, u32) -> [f32; 4]) -> String {
    let d: PathBuf = f.dir.join(name);
    std::fs::create_dir_all(&d).unwrap();
    for i in 0..n {
        let p = (0..W * H).map(|k| px(i, k % W, k / W)).collect();
        pn_media::save_image(&d.join(format!("{name}_{i:04}.png")), &Image { w: W, h: H, px: p, color_space: "srgb".into() }, ImageFormat::Png16, 1.0).unwrap();
    }
    let m = f.call("media_import", json!({"paths": [d.join(format!("{name}_0000.png"))], "as_sequence": true, "rate": "25"}))["imported"][0]["id"].as_str().unwrap().to_string();
    f.call("media_set", json!({"op": "set", "ids": [m], "values": {"start_timecode": tc}}));
    m
}
/// A bar that stands at another place in every frame of the matte.
fn bar(i: usize, x: u32) -> f32 {
    if (x / 8) as usize % 40 == (i * 3) % 40 { 1.0 } else { 0.0 }
}
fn desk(name: &str) -> Film {
    let f = picture_film(&format!("mattes-{name}"), 1, (16, 16), (16, 16), |_, _, _| [0.0; 3]);
    f.call("timeline", json!({"op": "create", "name": "m", "rate": "25", "size": [W, H]}));
    f
}
fn far(px: &[[f32; 4]], want: impl Fn(u32, u32) -> Option<[f32; 3]>) -> f32 {
    let mut m = 0f32;
    for (k, c) in px.iter().enumerate() {
        if let Some(w) = want(k as u32 % W, k as u32 / W) {
            m = m.max((0..3).map(|j| (c[j] - w[j]).abs()).fold(0.0, f32::max))
        }
    }
    m
}
/// A frame as it is seen. (A raw picture has no grades, and so no mattes.)
fn pic(f: &Film, frame: i64) -> Vec<[f32; 4]> {
    let p = f.app.project();
    let s = p.active().unwrap().clone();
    let o = pn_render::RenderOpts { output: Some("srgb".into()), ..pn_render::RenderOpts::new(W, H) };
    pn_gpu::autorelease(|| f.app.engine.render_frame(&s, s.rate.from_frame(frame), &o)).unwrap().px
}
/// The first corrector of a clip, limited by an attached matte: a node of it connected to the key of the corrector. The corrector.
fn keyed(f: &Film, c: &str, media: Option<&str>) -> String {
    let mut a = json!({"op": "add", "clip": c, "kind": "matte"});
    if let Some(m) = media {
        a["media"] = json!(m)
    }
    let n = f.call("grade_node", a)["node"].as_u64().unwrap();
    let p = f.app.project();
    let k = p.active().unwrap().clip(pn_commands::id_of(&json!(c)).unwrap()).unwrap().clone();
    let first = k.grade.as_ref().unwrap().nodes.iter().find(|x| x.kind == pn_model::NodeType::Corrector && x.id != n).unwrap().id;
    f.call("grade_node", json!({"op": "connect", "clip": c, "from": n, "to": first, "key": true}));
    format!("{}/{first}", c.replace("clip:", "node:"))
}
/// Places where the bar has no soft border (two pixels of it).
fn clear(x: u32) -> bool {
    (2..6).contains(&(x % 8))
}
/// "matte-limited correction equals reference": inside of the matte the picture is what the grade makes of it, outside of it as it was, in the frame that has
/// the same timecode; the clip that begins later in its recording too, and the one that plays backwards.
#[test]
fn a_correction_is_limited_frame_by_frame() {
    let f = desk("key");
    let m = run(&f, "shot", 40, "01:00:00:00", |_, _, y| [0.25 + 0.2 * (y % 60) as f32 / 60.0, 0.4, 0.5, 1.0]);
    // the matte was rendered from five frames later on
    let key = run(&f, "key", 40, "01:00:00:05", |i, x, _| { let v = bar(i, x); [v, v, v, 1.0] });
    let o = f.call("media_set", json!({"op": "set", "ids": [m], "values": {"mattes": [key]}}));
    let _ = o;
    let o = f.call("media_get", json!({"ids": [m]}));
    assert_eq!(o["items"][0]["mattes"][0]["media"], json!(key));
    for (how, src_in, frames) in [("from its beginning", 0i64, 20i64), ("later in it", 12, 18)] {
        let c = f.call("place", json!({"source": {"media": m, "in": format!("{src_in}f"), "duration": format!("{frames}f")}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
        let at = { let p = f.app.project(); let s = p.active().unwrap(); s.rate.to_frame(s.clip(pn_commands::id_of(&json!(c)).unwrap()).unwrap().start) };
        let plain: Vec<_> = [6, 11, 17].map(|k| pic(&f, at + k)).into();
        let node = keyed(&f, &c, None);
        let key_of = { let p = f.app.project(); let s = p.active().unwrap(); let k = s.clip(pn_commands::id_of(&json!(c)).unwrap()).unwrap(); pn_model::mattes::of_clip(k).collect::<Vec<_>>() };
        assert_eq!(key_of, [pn_commands::id_of(&json!(key)).unwrap()], "the attached one, without naming it");
        // the key itself
        for (n, k) in [6i64, 11, 17].into_iter().enumerate() {
            let shown = (src_in + k - 5) as usize;
            let seq = f.app.project().active().unwrap().clone();
            let (owner, id) = { let v: Vec<u64> = node.trim_start_matches("node:").split('/').map(|x| x.parse().unwrap()).collect(); (v[0], v[1]) };
            let o = pn_render::RenderOpts { key: Some((owner, id)), output: Some("srgb".into()), ..pn_render::RenderOpts::new(W, H) };
            let i = pn_gpu::autorelease(|| f.app.engine.render_frame(&seq, seq.rate.from_frame(at + k), &o)).unwrap();
            let e = far(&i.px, |x, _| clear(x).then(|| [bar(shown, x); 3]));
            println!("{how}, frame {k}: the key {e:.4} {:?}", (0..40).map(|x| (i.px[(30 * W + x * 8 + 4) as usize][0] * 100.0) as i32).collect::<Vec<_>>());
            assert!(e < 0.02, "{how}, frame {k}: {e}");
            let _ = n;
        }
        // a correction by it
        f.call("param_set", json!({"target": node, "values": {"gain": [1.0, 0.0, 0.0, 1.0]}}));
        for (n, k) in [6i64, 11, 17].into_iter().enumerate() {
            let shown = (src_in + k - 5) as usize;
            let was = &plain[n];
            let now = pic(&f, at + k);
            let outside = now.iter().enumerate().filter(|(i, _)| { let x = *i as u32 % W; clear(x) && bar(shown, x) == 0.0 }).map(|(i, c)| (0..3).map(|j| (c[j] - was[i][j]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max);
            let inside = now.iter().enumerate().filter(|(i, _)| { let x = *i as u32 % W; clear(x) && bar(shown, x) == 1.0 }).map(|(i, c)| (c[1] - was[i][1]).abs()).fold(1.0, f32::min);
            println!("{how}, frame {k}: outside {outside:.4}, inside {inside:.4}");
            assert!(outside < 0.004 && inside > 0.2, "{how}, frame {k}: {outside} {inside}");
        }
        if src_in == 0 {
            f.call("speed", json!({"op": "set", "clips": [c], "percent": -100}));
            let seq = f.app.project().active().unwrap().clone();
            let (owner, id) = { let v: Vec<u64> = node.trim_start_matches("node:").split('/').map(|x| x.parse().unwrap()).collect(); (v[0], v[1]) };
            let o = pn_render::RenderOpts { key: Some((owner, id)), output: Some("srgb".into()), ..pn_render::RenderOpts::new(W, H) };
            let i = pn_gpu::autorelease(|| f.app.engine.render_frame(&seq, seq.rate.from_frame(at + 3), &o)).unwrap();
            let e = far(&i.px, |x, _| clear(x).then(|| [bar((19 - 3 - 5) as usize, x); 3]));
            assert!(e < 0.02, "backwards: {e}");
            f.undo();
        }
    }
}
/// Without timecodes it begins where the recording begins; a number of frames takes the place of both; the channel that was chosen goes along.
#[test]
fn offset_and_channel() {
    let f = desk("offset");
    let m = run(&f, "shot", 30, "", |_, _, _| [0.4, 0.4, 0.4, 1.0]);
    let key = run(&f, "key", 30, "", |i, x, _| [0.0, bar(i, x), 0.0, 1.0]);
    let c = f.call("place", json!({"source": {"media": m}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    for (what, matte, by) in [("as they are", json!({"media": key, "channel": "green"}), 0i64), ("later", json!({"media": key, "channel": "green", "offset": 4}), 4), ("earlier", json!({"media": key, "channel": "green", "offset": -3}), -3)] {
        f.call("media_set", json!({"op": "set", "ids": [m], "values": {"mattes": [matte]}}));
        let node = keyed(&f, &c, Some("matte:1"));
        let v: Vec<u64> = node.trim_start_matches("node:").split('/').map(|x| x.parse().unwrap()).collect();
        let seq = f.app.project().active().unwrap().clone();
        let o = pn_render::RenderOpts { key: Some((v[0], v[1])), output: Some("srgb".into()), ..pn_render::RenderOpts::new(W, H) };
        let i = pn_gpu::autorelease(|| f.app.engine.render_frame(&seq, seq.rate.from_frame(10), &o)).unwrap();
        let e = far(&i.px, |x, _| clear(x).then(|| [bar((10 + by) as usize, x); 3]));
        println!("{what}: {e:.4}");
        assert!(e < 0.02, "{what}: {e}");
        f.undo();
        f.undo();
    }
}
/// Compositing: the matte as the transparency of its clip over what lies below.
#[test]
fn a_composite_by_a_matte() {
    let f = desk("over");
    let m = run(&f, "shot", 20, "01:00:00:00", |_, _, _| [0.8, 0.2, 0.2, 1.0]);
    let key = run(&f, "key", 20, "01:00:00:02", |i, x, _| { let v = bar(i, x); [v, v, v, 1.0] });
    let below = run(&f, "below", 20, "", |_, _, _| [0.2, 0.3, 0.8, 1.0]);
    f.call("media_set", json!({"op": "set", "ids": [m], "values": {"mattes": [key]}}));
    f.call("place", json!({"source": {"media": below}, "mode": "append"}));
    let c = f.call("place", json!({"source": {"media": m}, "mode": "on_top", "at": "0f"}))["video"][0].as_str().unwrap().to_string();
    let node = keyed(&f, &c, None);
    f.call("grade_node", json!({"op": "alpha_out", "clip": c, "node": node}));
    for k in [5i64, 12] {
        let e = far(&pic(&f, k), |x, _| clear(x).then(|| if bar((k - 2) as usize, x) == 1.0 { [0.8, 0.2, 0.2] } else { [0.2, 0.3, 0.8] }));
        println!("frame {k}: {e:.4}");
        assert!(e < 0.02, "frame {k}: {e}");
    }
}
/// What cannot be is said; a matte is used by what it is attached to, and one step takes it back.
#[test]
fn what_cannot_be_is_said() {
    let f = desk("no");
    let m = run(&f, "shot", 3, "", |_, _, _| [0.4; 4]);
    let key = run(&f, "key", 3, "", |_, _, _| [1.0; 4]);
    for (v, why) in [(json!([m]), "cannot be a matte of itself"), (json!(["media:9999"]), "is not in this project"), (json!([{"media": key, "chanel": "alpha"}]), "has no 'chanel'"), (json!([{"media": key, "channel": "cyan"}]), "is none of"), (json!([key, key]), "named twice"), (json!([{"media": key, "offset": "x"}]), "no number of frames")] {
        let e = f.no("media_set", json!({"op": "set", "ids": [m], "values": {"mattes": v}}));
        assert!(e.contains(why), "{e}");
    }
    let c = f.call("place", json!({"source": {"media": m}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    assert!(f.no("grade_node", json!({"op": "add", "clip": c, "kind": "matte"})).contains("values.mattes"));
    assert!(f.no("grade_node", json!({"op": "add", "clip": c, "kind": "matte", "media": "matte:2"})).contains("has no matte 2"));
    let before = pn_model::serialize::project_bytes(&f.app.project(), None).unwrap();
    f.call("media_set", json!({"op": "set", "ids": [m], "values": {"mattes": [key]}}));
    f.undo();
    assert!(pn_model::serialize::project_bytes(&f.app.project(), None).unwrap() == before, "one step");
    f.call("media_set", json!({"op": "set", "ids": [m], "values": {"mattes": [key]}}));
    let used = pn_model::use_counts(&f.app.project());
    assert!(used.get(&pn_commands::id_of(&json!(key)).unwrap()).copied().unwrap_or(0) > 0, "it is used by what it is attached to");
    // saved and read again
    let p = f.dir.join("a.pounce");
    f.call("project", json!({"op": "save_as", "path": p}));
    let id = pn_commands::id_of(&json!(m)).unwrap();
    let was = f.app.project().media[&id].mattes.clone();
    f.call("project", json!({"op": "open", "path": p}));
    assert_eq!(f.app.project().media[&id].mattes, was);
    f.call("media_set", json!({"op": "set", "ids": [m], "values": {"mattes": null}}));
    assert!(f.app.project().media[&id].mattes.is_empty());
}
