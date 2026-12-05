//! One photo of several: what belongs together, what is made of it, and where it stands.
mod cutting;
mod photos;
use half::f16;
use photos::*;
use pn_media::{Dng, Light};
use pn_vision::synth::Texture;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const W: usize = 720;
const H: usize = 480;
/// A room with a window: light of a place, in pixels of the first photo.
fn room(t: &Texture, x: f64, y: f64) -> [f32; 3] {
    let d = t.at(x, y);
    let v = if (300.0..460.0).contains(&x) && (60.0..250.0).contains(&y) { 1.5 + 5.0 * d * d } else { 0.01 + 0.4 * d * d * d };
    [v * 0.9, v, v * (1.2 - 0.3 * d)]
}
/// Camera RAW: `stops` more light than at 1/250 s, taken from a little beside.
fn raw(d: &Desk, name: &str, at: u32, stops: i32, shift: [f64; 2], see: &(dyn Fn(f64, f64) -> [f32; 3] + Sync)) -> String {
    let px = (0..W * H)
        .map(|i| {
            let (x, y) = ((i % W) as f64 + 0.5 - shift[0], (i / W) as f64 + 0.5 - shift[1]);
            // noise that is the same every time
            let n = ((i as f32 * 12.9898 + at as f32 * 3.1).sin() * 43758.547).fract() - 0.5;
            see(x, y).map(|v| { let v = v * 2f32.powi(stops); f16::from_f32((v + n * (v * 4e-4 + 1e-6).sqrt()).clamp(0.0, 1.0)) })
        })
        .collect();
    let shutter = if stops <= 0 { format!("1/{}", 250 << -stops) } else { format!("{}", 2f64.powi(stops) / 250.0) };
    let says = [("camera.make", "NIKON CORPORATION"), ("camera.model", "NIKON Z f"), ("iso", "800"), ("aperture", "f/2.8"), ("shutter", &shutter), ("date", &format!("2026:05:04 10:{:02}:{:02}", at / 60, at % 60))];
    let says = says.map(|(k, v)| (k.to_string(), v.to_string())).into_iter().collect();
    let p = d.dir.join(name);
    std::fs::write(&p, pn_media::dng(&Light { w: W, h: H, px, full: 1.0, kelvin: 4300.0, tint: 6.0 }, &Dng { says, ..Default::default() }).unwrap()).unwrap();
    d.f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].as_str().unwrap().to_string()
}
fn album(d: &Desk, ids: &[String]) -> Vec<String> {
    let o = d.f.call("photo", json!({"op": "album", "name": "A", "ids": ids}));
    o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().to_string()).collect()
}
/// The clips of the album in their order.
fn order(d: &Desk) -> Vec<String> {
    d.f.call("photo", json!({"op": "list", "album": "A"}))["photos"].as_array().unwrap().iter().map(|p| p["clip"].as_str().unwrap().into()).collect()
}
fn brackets(d: &Desk, t: &Arc<Texture>) -> Vec<String> {
    let see = |x: f64, y: f64| room(t, x, y);
    let mut ids: Vec<String> = [(0, [0.0, 0.0]), (-3, [2.6, -1.4]), (3, [-3.1, 1.7])].iter().enumerate().map(|(i, (s, m))| raw(d, &format!("DSC_{i:04}.dng"), i as u32, *s, *m, &see)).collect();
    // something else, much later
    ids.push(raw(d, "DSC_0009.dng", 900, 0, [0.0, 0.0], &|x, y| room(t, x + 1500.0, y + 900.0)));
    ids
}
#[test]
fn exposures_are_one_photo_at_the_head_of_their_set() {
    let d = desk("merge-hdr");
    let t = Texture::new(3);
    let clips = album(&d, &brackets(&d, &t));
    let state = serde_json::to_string(&*d.f.app.project()).unwrap();
    let o = d.f.call("photo", json!({"op": "merge", "album": "A", "dry_run": true}));
    println!("{o}");
    assert_eq!(o["merges"], json!([{"kind": "hdr", "photos": clips[..3]}]));
    assert_eq!(serde_json::to_string(&*d.f.app.project()).unwrap(), state, "a rehearsal leaves nothing");
    let o = d.f.call("photo", json!({"op": "merge", "album": "A"}));
    println!("{o:#}");
    let m = &o["merged"][0];
    let clip = m["clip"].as_str().unwrap().to_string();
    assert_eq!(order(&d), [&[clip.clone()], &clips[..]].concat(), "it stands before them");
    let g = d.f.call("photo", json!({"op": "get", "ids": [clip]}));
    assert_eq!(g["photos"][0]["group"]["photos"], 4, "{g}");
    assert_eq!((&g["photos"][0]["camera"], &g["photos"][0]["date"]), (&json!("NIKON Z f"), &json!("2026:05:04 10:00:00")));
    // the light of the window, which the first one could not hold, and the dark
    let path = PathBuf::from(m["path"].as_str().unwrap());
    assert_eq!(path, d.dir.join("DSC_0000-HDR.dng"));
    let l = pn_media::light(&path, &Default::default()).unwrap();
    let (mut off, mut n, mut bright) = (0.0, 0.0, 0f32);
    for y in (12..H - 12).step_by(5) {
        for x in (12..W - 12).step_by(5) {
            let edge = [300.0, 460.0].iter().any(|e: &f64| (x as f64 - e).abs() < 7.0) || [60.0, 250.0].iter().any(|e: &f64| (y as f64 - e).abs() < 7.0);
            if edge {
                continue;
            }
            let (a, b) = (l.at(x, y)[1], room(&t, x as f64 + 0.5, y as f64 + 0.5)[1]);
            off += ((a - b) / (b + 0.02)).powi(2);
            n += 1.0;
            bright = bright.max(a)
        }
    }
    let off = (off / n as f32).sqrt();
    println!("{off} off, as bright as {bright}");
    assert!(off < 0.06 && bright > 4.0, "{off} {bright}");
    // what was made is not merged again with what it was made of
    let o = d.f.call("photo", json!({"op": "merge", "album": "A", "dry_run": true}));
    assert_eq!(o["merges"], json!([{"kind": "hdr", "photos": clips[..3]}]));
    // one step back
    d.f.undo();
    assert_eq!(order(&d), clips);
    assert!(path.exists());
    // and again: nothing is written over
    let o = d.f.call("photo", json!({"op": "merge", "ids": clips[..3], "kind": "hdr"}));
    assert_eq!(PathBuf::from(o["merged"][0]["path"].as_str().unwrap()), d.dir.join("DSC_0000-HDR-2.dng"));
}
/// What the new photo begins with is what the one has that it is laid on.
#[test]
fn it_looks_like_the_one_it_is_laid_on() {
    let d = desk("merge-look");
    let t = Texture::new(3);
    let clips = album(&d, &brackets(&d, &t));
    d.f.call("photo", json!({"op": "edit", "ids": [clips[0]], "values": {"exposure": 1.0, "saturation": 0.5}}));
    let o = d.f.call("photo", json!({"op": "merge", "ids": clips[..3], "kind": "hdr"}));
    let clip = o["merged"][0]["clip"].as_str().unwrap();
    let see = |c: &str, name: &str| {
        let o = d.f.call("photo", json!({"op": "export", "ids": [c], "folder": d.dir.join(name), "format": "png", "space": "srgb", "metadata": "none"}));
        pn_media::load_image(&PathBuf::from(o["photos"][0]["path"].as_str().unwrap())).unwrap()
    };
    let (a, b) = (see(&clips[0], "one"), see(clip, "merged"));
    let wall = |i: &pn_media::Image| { let (mut s, mut n) = ([0f32; 3], 0.0); for y in 300..440 { for x in 40..680 { let p = i.px[y * W + x]; (0..3).for_each(|k| s[k] += p[k]); n += 1.0 } } s.map(|v| v / n) };
    let (a, b) = (wall(&a), wall(&b));
    println!("{a:?} {b:?}");
    assert!(a[1] > 0.05 && (0..3).all(|k| (a[k] - b[k]).abs() < 0.012), "{a:?} {b:?}");
}
#[test]
fn what_cannot_be_merged_says_why() {
    let d = desk("merge-no");
    let t = Texture::new(3);
    let see = |x: f64, y: f64| room(&t, x, y);
    let mut ids = vec![raw(&d, "A.dng", 0, 0, [0.0; 2], &see), raw(&d, "B.dng", 1, 2, [0.0; 2], &|x, y| room(&t, x + 1500.0, y + 900.0))];
    ids.push(d.photo("C.jpg", USUAL));
    let c = album(&d, &ids);
    let e = d.f.no("photo", json!({"op": "merge", "ids": c[..2], "kind": "hdr"}));
    assert!(e.contains("none of these photos shows what"), "{e}");
    let e = d.f.no("photo", json!({"op": "merge", "ids": [c[0], c[2]], "kind": "hdr"}));
    assert!(e.contains("is no camera RAW"), "{e}");
    let e = d.f.no("photo", json!({"op": "merge", "ids": c[..2]}));
    assert!(e.contains("nothing here is meant to be one photo"), "{e}");
    assert!(d.f.no("photo", json!({"op": "merge", "ids": c[..1], "kind": "hdr"})).contains("takes two"));
    let left: Vec<Value> = std::fs::read_dir(&d.dir).unwrap().map(|f| json!(f.unwrap().file_name().to_string_lossy())).collect();
    assert_eq!(left.len(), 3, "nothing was written: {left:?}");
}

/// What a camera that looks `yaw` degrees to the right sees at a pixel: land under a sky, all around.
fn around(t: &Texture, yaw: f64, x: f64, y: f64) -> [f32; 3] {
    let a = yaw.to_radians();
    let d = [(x - W as f64 * 0.5) / W as f64, (y - H as f64 * 0.5) / W as f64, 1.1];
    let d = [d[0] * a.cos() + d[2] * a.sin(), d[1], d[2] * a.cos() - d[0] * a.sin()];
    let (u, v) = (d[0].atan2(d[2]), d[1].atan2(d[0].hypot(d[2])));
    let k = t.at(u * 600.0 + 1500.0, v * 600.0 + 900.0);
    if v < -0.1 { [0.3 + 0.2 * k, 0.4 + 0.2 * k, 0.5 + 0.2 * k] } else { [0.02 + 0.25 * k * k, 0.03 + 0.2 * k * k, 0.02 + 0.1 * k] }
}
/// Three views, each once, then each with two exposures; a burst in little light; what is meant is found, and made.
#[test]
fn views_bursts_and_stacks_are_found_and_made() {
    let d = desk("merge-kinds");
    let t = Texture::new(11);
    let mut ids = vec![];
    for i in 0..3 {
        ids.push(raw(&d, &format!("P{i}.dng"), i * 3, 0, [0.0; 2], &|x, y| around(&t, i as f64 * 22.0, x, y)))
    }
    for i in 0..3 {
        for (k, s) in [0, 2].iter().enumerate() {
            ids.push(raw(&d, &format!("Q{i}{k}.dng"), 1000 + i * 4 + k as u32, *s, [0.0; 2], &|x, y| around(&t, 120.0 + i as f64 * 22.0, x, y).map(|v| v * 0.4)))
        }
    }
    // sharp at the left, then at the right
    for i in 0..2 {
        let soft = move |x: f64| if (x < W as f64 * 0.5) == (i == 0) { 0.0 } else { 3.0 };
        ids.push(raw(&d, &format!("F{i}.dng"), 2000 + i, 0, [0.0; 2], &|x, y| { let r = soft(x); let at = |a: f64, b: f64| t.at(x + a * r + 700.0, y + b * r); let v = if r == 0.0 { at(0.0, 0.0) } else { (0..16).map(|k| { let a = k as f64 * 0.3927; at(a.cos(), a.sin()) * 0.7 + at(a.cos() * 0.5, a.sin() * 0.5) * 0.3 }).sum::<f32>() / 16.0 }; [v * 0.5, v * 0.4, v * 0.3] }))
    }
    let c = album(&d, &ids);
    let o = d.f.call("photo", json!({"op": "merge", "album": "A", "dry_run": true}));
    println!("{o:#}");
    let say = |v: &Value| (v["kind"].as_str().unwrap().to_string(), v["photos"].as_array().unwrap().len());
    assert_eq!(o["merges"].as_array().unwrap().iter().map(say).collect::<Vec<_>>(), [("panorama".to_string(), 3), ("hdr_panorama".into(), 6), ("focus".into(), 2)]);
    let o = d.f.call("photo", json!({"op": "merge", "album": "A"}));
    println!("{o:#}");
    let m = o["merged"].as_array().unwrap();
    let names: Vec<String> = m.iter().map(|m| PathBuf::from(m["path"].as_str().unwrap()).file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert_eq!(names, ["P1-Pano.dng", "Q10-HDR-Pano.dng", "F0-Focus.dng"]);
    for k in 0..2 {
        assert!((m[k]["focal_mm_of_full_frame"].as_f64().unwrap() / (1.1 * 36.0) - 1.0).abs() < 0.02, "{}", m[k]);
        let w = m[k]["size"][0].as_u64().unwrap();
        assert!(w > 1200, "{w} wide")
    }
    // each at the head of its own
    let at = order(&d);
    for (k, first) in [(0, 0), (1, 3), (2, 9)] {
        let i = at.iter().position(|x| *x == m[k]["clip"].as_str().unwrap()).unwrap();
        assert_eq!(at[i + 1], c[first]);
    }
    // sharp on both sides: as much detail at the left as the first, at the right as the second
    let detail = |p: &str, right: bool| {
        let l = pn_media::light(&d.dir.join(p), &Default::default()).unwrap();
        let x0 = if right { l.w / 2 + 40 } else { 40 };
        let (mut s, mut n) = (0f64, 0f64);
        for y in 40..l.h - 40 { for x in x0..x0 + l.w / 2 - 80 { s += ((l.at(x + 1, y)[1] - l.at(x, y)[1]) as f64).powi(2); n += 1.0 } }
        (s / n).sqrt()
    };
    let (a, b) = (detail("F0-Focus.dng", false) / detail("F0.dng", false), detail("F0-Focus.dng", true) / detail("F1.dng", true));
    println!("detail {a:.3} {b:.3}; soft {:.3}", detail("F0.dng", true) / detail("F1.dng", true));
    assert!(a > 0.93 && b > 0.93, "{a} {b}");
    // a frame that is chosen
    let o = d.f.call("photo", json!({"op": "merge", "ids": c[..3], "kind": "panorama", "projection": "spherical", "edges": "fill"}));
    assert_eq!((&o["merged"][0]["projection"], &o["merged"][0]["edges"]), (&json!("spherical"), &json!("fill")));
    assert!(d.f.no("photo", json!({"op": "merge", "ids": c[..2], "kind": "noise", "edges": "fill"})).contains("are of panoramas"));
    assert!(d.f.no("photo", json!({"op": "merge", "ids": [c[0], c[4]], "kind": "panorama"})).contains("no panorama was made"));
}

/// One photo without its noise, before the one that it was made of; what has no noise of its own says so.
#[test]
fn noise_is_taken_out_of_camera_raw() {
    let d = desk("merge-noise");
    let t = Texture::new(3);
    let see = |x: f64, y: f64| room(&t, x, y).map(|v| v * 0.5);
    let mut ids = vec![raw(&d, "N.dng", 0, 0, [0.0; 2], &see)];
    ids.push(d.photo("C.jpg", USUAL));
    let c = album(&d, &ids);
    // (cameras that say what their lens does: it is in the picture that is made of it, and nothing of it is left to switch)
    let m: pn_base::Id = ids[0].trim_start_matches("media:").parse().unwrap();
    d.f.app.engine.doc.edit("lens", "", |p| { p.media_mut(m)?.info.meta.insert("raw.lens".into(), "yes".into()); Ok(()) }).unwrap();
    let o = d.f.call("photo", json!({"op": "denoise", "ids": [c[0]]}));
    println!("{o:#}");
    let m = &o["merged"][0];
    assert_eq!((m["kind"].as_str(), PathBuf::from(m["path"].as_str().unwrap())), (Some("denoise"), d.dir.join("N-NR.dng")));
    assert_eq!(order(&d), [m["clip"].as_str().unwrap(), &c[0], &c[1]]);
    assert!(d.f.no("photo", json!({"op": "denoise", "ids": [c[1]]})).contains("is no camera RAW"));
    assert!(d.f.no("photo", json!({"op": "denoise", "ids": [m["clip"]]})).contains("made of others already"));
}
