//! comp-flow: frames that are repaired at the ends of a recording and where it shows each frame more than once; a logo beside the recording is none of it. clip-align: what is turned
//! touches the edge with its outline. multi-split-gaps: what is over the picture of a compound clip.
mod cutting;
use cutting::*;
use serde_json::json;

/// A pan of 2 px a frame over a soft pattern.
fn view(t: f32, x: f32, y: f32) -> [f32; 3] {
    let u = x - 2.0 * t;
    let g = 0.45 + 0.2 * (u / 9.0).sin() * (y / 7.0).cos() + 0.15 * (u / 23.0 + y / 31.0).sin();
    [g, g * 0.9, g * 0.8]
}
const FLASH: [f32; 3] = [0.9, 0.1, 0.9];
/// Nine frames of which some are damaged, in a composition that repairs them; `rate`: that of the timeline; `logo`: a still over the corner, and a short film that has ended over another.
fn repaired(name: &str, lost: &[usize], listed: &str, rate: &str, logo: bool) -> (Film, serde_json::Value) {
    let f = picture_film(&format!("m32-{name}"), 9, (256, 144), (256, 144), |i, x, y| if lost.contains(&i) { FLASH } else { view(i as f32, x, y) });
    if rate != "25" {
        f.call("timeline", json!({"op": "create", "name": "fast", "rate": rate, "size": [256, 144]}));
    }
    let clip = if rate == "25" { f.clip.clone() } else { f.call("place", json!({"source": {"media": f.media}, "mode": "append"}))["video"][0].as_str().unwrap().to_string() };
    let o = f.call("comp", json!({"op": "create", "clips": [clip]}));
    let comp = o["comp"].clone();
    let loader = f.app.project().comp(pn_commands::id_of(&comp).unwrap()).unwrap().nodes[0].id;
    let mut after = json!(loader);
    if logo {
        for (name, n, at) in [("logo", 1, 0.1), ("short", 2, 0.9)] {
            let dir = f.dir.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            for i in 0..n {
                let px = (0..16 * 16).map(|_| [1.0, i as f32, 1.0, 1.0]).collect();
                pn_media::save_image(&dir.join(format!("{name}_{i:04}.png")), &pn_media::Image { w: 16, h: 16, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap();
            }
            let m = f.call("media_import", json!({"paths": [dir.join(format!("{name}_0000.png"))], "as_sequence": n > 1, "rate": "25"}))["imported"][0]["id"].clone();
            let l = f.call("comp", json!({"op": "add", "comp": comp, "kind": "media", "media": m}))["node"].clone();
            let x = f.call("comp", json!({"op": "add", "comp": comp, "kind": "transform", "after": l, "values": {"scale": [0.1, 0.1], "center": [at, 0.1]}}))["node"].clone();
            let x = if x.is_null() { l } else { x };
            after = f.call("comp", json!({"op": "add", "comp": comp, "kind": "merge", "after": after}))["node"].clone();
            f.call("comp", json!({"op": "connect", "comp": comp, "from": x, "to": after, "port": "fg"}));
        }
    }
    f.call("comp", json!({"op": "add", "comp": comp, "kind": "flow.repair", "after": after, "values": {"frames": listed}}));
    (f, comp)
}
/// How near a frame is to the view at a time.
fn db(got: &[[f32; 4]], t: f32) -> f64 {
    let d = (30..114).flat_map(|y| (40..216).map(move |x| (x, y))).map(|(x, y)| ((got[y * 256 + x][1] - view(t, x as f32 + 0.5, y as f32 + 0.5)[1]) as f64).powi(2));
    -10.0 * (d.sum::<f64>() / (84.0 * 176.0)).max(1e-9).log10()
}
#[test]
fn frames_at_both_ends() {
    let mut bad = vec![];
    // (damaged, as it is written, the frame that is looked at, what it should show)
    for (lost, listed, at, want) in [(vec![0usize, 1], "0-1", 0i64, 2.0), (vec![0, 1], "0-1", 1, 2.0), (vec![7, 8], "7-8", 7, 6.0), (vec![7, 8], "7-8", 8, 6.0), (vec![0, 4], "0, 4", 4, 4.0), (vec![0, 4], "0, 4", 0, 1.0), (vec![8], "8", 8, 7.0)] {
        for logo in [false, true] {
            let (f, _) = repaired(&format!("ends{at}{logo}"), &lost, listed, "25", logo);
            let x = db(&f.picture(at), want);
            println!("{listed}, frame {at}, a logo {logo}: {x:.1} dB");
            if x < 34.0 {
                bad.push(format!("{listed}, frame {at}, a logo {logo}: {x:.1} dB of the view at {want}"))
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// A recording of 25 in a timeline of 50: each of its frames is seen twice, the damaged one too.
#[test]
fn a_frame_that_is_seen_twice() {
    let (f, _) = repaired("twice", &[4], "8", "50", false);
    let x = db(&f.picture(8), 4.0);
    println!("{x:.1} dB");
    // (made of frames 3 and 5, not of the damaged one that is seen at 9 too: its place between them is a third of a frame off)
    let p = f.picture(8);
    assert!((0..13).any(|i| db(&p, 3.4 + 0.1 * i as f32) > 34.0), "{x:.1} dB");
}
/// Nothing good within reach is said, and the frame stays as it is.
#[test]
fn nothing_good_is_near() {
    let (f, comp) = repaired("none", &[0, 1, 2, 3, 4, 5, 6, 7, 8], "0-8", "25", false);
    let px = f.picture(4);
    assert!((px[72 * 256 + 128][0] - 0.9).abs() < 0.05, "{:?}", px[72 * 256 + 128]);
    let _ = comp;
}

const W: usize = 320;
const H: usize = 180;
/// Where something is seen: left, top, right, bottom, to a part of a pixel by how much the outermost ones are covered.
fn seen(p: &[[f32; 4]]) -> [f64; 4] {
    let on = |x: usize, y: usize| p[y * W + x][0].max(p[y * W + x][1]).max(p[y * W + x][2]) > 0.35;
    let (xs, ys): (Vec<usize>, Vec<usize>) = (0..W * H).map(|i| (i % W, i / W)).filter(|(x, y)| on(*x, *y)).unzip();
    [*xs.iter().min().unwrap() as f64, *ys.iter().min().unwrap() as f64, *xs.iter().max().unwrap() as f64 + 1.0, *ys.iter().max().unwrap() as f64 + 1.0]
}
/// Shapes and letters that are turned by any angle touch the edges with what is drawn of them, whole and cropped; a pixel in 320 is the most.
#[test]
fn what_is_turned_touches_with_its_outline() {
    let f = picture_film("m32-turned", 1, (16, 16), (W as u32, H as u32), |_, _, _| [0.0; 3]);
    let c = f.clip.clone();
    f.call("edit", json!({"op": "delete", "clips": [c]}));
    let mut bad = vec![];
    for (what, angle, crop) in [("shape/ellipse", 45.0, 0), ("shape/star", 20.0, 0), ("shape/star", 45.0, 160), ("shape/rectangle", 30.0, 0), ("shape/rectangle", 90.0, 0), ("title", 45.0, 0), ("title", 0.0, 0)] {
        let source = if what == "title" { json!({"kind": "title", "duration": 1}) } else { json!({"kind": "generator", "generator": what, "duration": 1}) };
        let c = f.call("place", json!({"source": source, "mode": "on_top", "at": 0}))["video"][0].as_str().unwrap().to_string();
        if what == "title" {
            f.call("param_set", json!({"target": c.replace("clip:", "title:"), "values": {"text": "OOO", "size": 200, "shadow": true, "shadow_offset": [60, 60]}}));
            f.call("param_set", json!({"target": c.replace("clip:", "title:"), "values": {"shadow": false}}));
        }
        f.call("param_set", json!({"target": c, "values": {"rotation": angle, "zoom": 0.6, "crop": [crop, 0, 0, 0]}}));
        for (anchor, k, at) in [("left", 0, 0.0), ("top", 1, 0.0), ("right", 2, W as f64), ("bottom", 3, H as f64)] {
            f.call("edit", json!({"op": "align_frame", "clips": [c], "anchor": anchor, "at": 0}));
            let b = seen(&f.picture(0));
            println!("{what} turned by {angle}, {anchor}: {b:?}");
            if (b[k] - at).abs() > 1.0 {
                bad.push(format!("{what} turned by {angle}, crop {crop}, {anchor}: {b:?}"))
            }
        }
        f.call("edit", json!({"op": "delete", "clips": [c]}));
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
