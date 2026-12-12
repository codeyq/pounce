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
    d.f.call("photo", json!({"op": "edit", "ids": [clips[0]], "values": {"exposure": 1.0, "saturation": -50}}));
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
/// Twice as wide and high, before the one that it was made of, as light and of the same colours; of camera RAW and of a picture that a camera made.
#[test]
fn photos_are_enlarged() {
    let d = desk("enlarge");
    let t = Texture::new(3);
    let see = |x: f64, y: f64| room(&t, x, y).map(|v| v * 0.5);
    let ids = vec![raw(&d, "N.dng", 0, 0, [0.0; 2], &see), d.photo("C.jpg", Taken { light: 8.0, ..USUAL })];
    let c = album(&d, &ids);
    let o = d.f.call("photo", json!({"op": "enlarge", "ids": [c[0]]}));
    let m = &o["merged"][0];
    println!("{m:#}");
    assert_eq!((m["kind"].as_str(), PathBuf::from(m["path"].as_str().unwrap()), &m["size"]), (Some("enlarge"), d.dir.join("N-2x.dng"), &json!([W * 2, H * 2])));
    assert_eq!(order(&d), [m["clip"].as_str().unwrap(), &c[0], &c[1]]);
    let jpeg = d.f.call("photo", json!({"op": "enlarge", "ids": [c[1]]}))["merged"][0].clone();
    assert_eq!(PathBuf::from(jpeg["path"].as_str().unwrap()), d.dir.join("C-2x.tif"), "a picture stays one");
    // both as they are seen: parts of 1 / 24 of the width
    let see = |clip: &str, n: &str| -> Vec<[f32; 3]> {
        let o = d.f.call("photo", json!({"op": "export", "ids": [clip], "folder": d.dir.join("out"), "name": n, "format": "png", "space": "srgb", "metadata": "none", "overwrite": true}));
        let i = pn_media::load_image(std::path::Path::new(o["photos"][0]["path"].as_str().unwrap())).unwrap();
        let k = i.w / 24;
        (0..24 * 14).map(|b| { let mut s = [0f32; 3]; (0..k * k).for_each(|j| { let p = i.px[((b / 24 * k + j / k) * i.w + b % 24 * k + j % k) as usize]; (0..3).for_each(|c| s[c] += p[c] / (k * k) as f32) }); s }).collect()
    };
    for (big, small, most) in [(m, &c[0], 0.02), (&jpeg, &c[1], 0.012)] {
        let (a, b) = (see(big["clip"].as_str().unwrap(), "big"), see(small, "small"));
        let mut off: Vec<f32> = a.iter().zip(&b).map(|(a, b)| (0..3).map(|c| (a[c] - b[c]).abs()).fold(0.0, f32::max)).collect();
        off.sort_by(f32::total_cmp);
        println!("{small}: off {:.4}, most {:.4}", off[off.len() / 2], off[off.len() * 9 / 10]);
        assert!(off[off.len() * 9 / 10] < most, "{small}: it looks as before");
        // what is white there is white again
        let (light, was) = [&a, &b].map(|v| v.iter().map(|p| p[1]).fold(0.0, f32::max)).into();
        println!("{was} {light}");
        assert!((light - was).abs() < 0.015, "{small}: white {was} became {light}")
    }
}
/// It is as sharp as the photo is seen (developed without any sharpness, as it was, it is softer than the same scaled up).
#[test]
#[ignore = "needs media/photos"]
fn an_enlarged_photo_is_as_sharp_as_its_own() {
    let d = desk("enlarge-sharp");
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/photos/6404.cr3");
    let id = d.f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].as_str().unwrap().to_string();
    let c = album(&d, &[id]);
    d.f.call("photo", json!({"op": "auto", "ids": c}));
    let o = d.f.call("photo", json!({"op": "enlarge", "ids": [c[0]], "folder": d.dir}));
    // how steep it is from one pixel of the photo to the next
    let steep = |clip: &str, n: &str, k: u32| -> f32 {
        let o = d.f.call("photo", json!({"op": "export", "ids": [clip], "folder": d.dir.join("out"), "name": n, "format": "png", "space": "srgb", "metadata": "none", "overwrite": true}));
        let i = pn_media::load_image(std::path::Path::new(o["photos"][0]["path"].as_str().unwrap())).unwrap();
        let at = |x: u32, y: u32| (0..k * k).map(|j| i.px[((y * k + j / k) * i.w + x * k + j % k) as usize][1]).sum::<f32>() / (k * k) as f32;
        let (w, h) = (i.w / k, i.h / k);
        (0..w * h).filter(|i| i % w + 1 < w).map(|i| (at(i % w + 1, i / w) - at(i % w, i / w)).abs()).sum::<f32>() / (w * h) as f32
    };
    let (small, big) = (steep(&c[0], "small", 1), steep(o["merged"][0]["clip"].as_str().unwrap(), "big", 2));
    println!("{small:.5} {big:.5}");
    assert!(big > 0.95 * small, "{small} {big}");
}
/// For a person who looks, and for the numbers of  photographs that were never learned from (POUNCE_PAIRS, made by tools/enlarge/pairs.swift), enlarged
/// by a cubic, by the best filter that clips have, and by the network; how far each is from the one that had the pixels, and strips of them in POUNCE_OUT.
#[test]
#[ignore = "needs pairs of photographs: POUNCE_PAIRS=file POUNCE_OUT=folder"]
fn enlarged_photos_beside_the_best_filter() {
    let var = |k: &str| PathBuf::from(std::env::var(k).expect(k));
    let raw = std::fs::read(var("POUNCE_PAIRS")).unwrap();
    let n = |i: usize| i32::from_le_bytes(raw[i * 4..i * 4 + 4].try_into().unwrap()) as usize;
    let (count, w, h) = (n(0), n(1), n(2));
    let (sw, sh, each) = (w / 2, h / 2, (w * h + w * h / 4) * 6);
    let out = var("POUNCE_OUT");
    std::fs::create_dir_all(&out).unwrap();
    let srgb = |v: f32| pn_color::Transfer::Srgb.encode(v.clamp(0.0, 1.0) as f64) as f32;
    let back = |c: f32| ((c * 33f32.ln()).exp() - 1.0) / 32.0;
    let mut sums = [[0f64; 3]; 2];
    for i in 0..count {
        let at = |k: usize| f16::from_le_bytes(raw[12 + i * each + k * 2..][..2].try_into().unwrap()).to_f32();
        let px = |from: usize, n: usize| -> Vec<[f32; 3]> { (0..n).map(|k| [0, 1, 2].map(|c| back(at(from + k * 3 + c)))).collect() };
        let (small, truth) = (px(0, sw * sh), px(sw * sh * 3, w * h));
        // (as it is shown: light of 0.8 is white)
        let codes = |v: &[[f32; 3]]| -> Vec<[f32; 3]> { v.iter().map(|p| p.map(|v| srgb(v * 1.25))).collect() };
        let (cs, ct) = (codes(&small), codes(&truth));
        let f = cutting::picture_film(&format!("big-{i}"), 1, (sw, sh), (w as u32, h as u32), |_, x, y| cs[y as usize * sw + x as usize]);
        let filter = |v: Value| { f.call("param_set", json!({"target": f.clip, "values": v})); f.picture(0).iter().map(|p| [p[0], p[1], p[2]]).collect::<Vec<[f32; 3]>>() };
        let cubic = filter(json!({"filter": "bicubic"}));
        let own = filter(json!({"upscale": "2x", "upscale_by": "own"}));
        let l = Light { w: sw, h: sh, px: small.iter().map(|p| p.map(f16::from_f32)).collect(), full: 1.0, kelvin: 5500.0, tint: 0.0 };
        let net: Vec<[f32; 3]> = codes(&pn_vision::enlarge::enlarge(&l, &|_| true).unwrap().px.iter().map(|p| p.map(f16::to_f32)).collect::<Vec<_>>());
        let grey = |p: &[f32; 3]| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
        let mut row = vec![];
        for (k, a) in [&cubic, &own, &net].into_iter().enumerate() {
            // how far it is, and how much of the steps between neighbours is there
            let (mut e, mut d, mut g, mut m) = (0f64, 0f64, 0f64, 0f64);
            for y in 8..h - 8 {
                for x in 8..w - 8 {
                    let j = y * w + x;
                    e += (0..3).map(|c| (a[j][c] - ct[j][c]).powi(2) as f64).sum::<f64>() / 3.0;
                    let (u, v) = (grey(&a[j + 1]) - grey(&a[j]), grey(&ct[j + 1]) - grey(&ct[j]));
                    d += ((u - v) * (u - v)) as f64;
                    g += (v * v) as f64;
                    m += 1.0
                }
            }
            let (db, steps) = (-10.0 * (e / m).log10(), 1.0 - (d / g).sqrt());
            sums[0][k] += db / count as f64;
            sums[1][k] += steps / count as f64;
            row.push(format!("{db:.2} dB {steps:.3}"))
        }
        println!("{i:2}: cubic {}, filter {}, network {}", row[0], row[1], row[2]);
        // a part of each, beside each other
        let (pw, ph, x0, y0) = (330, 330, w / 2 - 165, h / 2 - 165);
        let all = [&cubic, &own, &net, &ct];
        let img = (0..ph * pw * 4).map(|k| { let (x, y) = (k % (pw * 4), k / (pw * 4)); let p = all[x / pw][(y + y0) * w + x % pw + x0]; [p[0], p[1], p[2], 1.0] }).collect();
        pn_media::save_image(&out.join(format!("{i:02}.png")), &pn_media::Image { w: pw as u32 * 4, h: ph as u32, px: img, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()
    }
    println!("all: cubic {:.2} dB {:.3}, filter {:.2} dB {:.3}, network {:.2} dB {:.3}", sums[0][0], sums[1][0], sums[0][1], sums[1][1], sums[0][2], sums[1][2]);
}
/// How much memory one enlargement takes: what `photo op=enlarge` does to a photo (POUNCE_PHOTO), one by itself, also one that is too large for the command. Run by
/// `/usr/bin/time -l cargo test ...` where nothing has to be built.
#[test]
#[ignore = "needs a photo: POUNCE_PHOTO=file"]
fn one_enlargement() {
    let p = PathBuf::from(std::env::var("POUNCE_PHOTO").expect("POUNCE_PHOTO"));
    let t = std::time::Instant::now();
    let l = pn_media::light(&p, &pn_model::Develop { sharpness: Some(0), ..Default::default() }).unwrap();
    let (w, h) = (l.w, l.h);
    let big = pn_vision::enlarge::enlarge(&l, &|_| true).unwrap();
    drop(l);
    let after = t.elapsed().as_secs_f32();
    let mut n = 0;
    pn_media::dng_to(&big, &Dng::default(), &mut |b| { n += b.len(); Ok(()) }).unwrap();
    println!("{w}x{h} -> {}x{}: {after:.1} s, as a DNG of {} MB {:.1} s", big.w, big.h, n >> 20, t.elapsed().as_secs_f32());
}
/// Many of one view: stars draw their lines over a sky that is as even as their mean, water is the mean of all, and who walks through is gone, also where the camera was held by hand.
#[test]
fn many_of_one_view() {
    let d = desk("merge-many");
    let t = Texture::new(8);
    let ground = |x: f64, y: f64| { let v = 0.02 + 0.25 * t.at(x, y).powi(2); [v * 0.9, v, v * 0.8] };
    // a dark sky with a star that wanders by four pixels, over the ground
    let star = |k: usize| move |x: f64, y: f64| -> [f32; 3] {
        let d2 = (x - (100.0 + 4.0 * k as f64)).powi(2) + (y - 100.5).powi(2);
        let s = 0.6 * (-d2 / 6.0).exp() as f32;
        if y < 240.0 { [0.004 + s, 0.005 + s, 0.008 + s] } else { [0.0; 3] }
    };
    let mut ids = vec![];
    for k in 0..8 {
        let s = star(k);
        let g = &ground;
        ids.push(raw(&d, &format!("S{k}.dng"), k as u32, 0, [0.0; 2], &move |x, y| if y < 240.0 { s(x, y) } else { g(x, y) }));
    }
    // somebody in red who walks through, from the hand
    for k in 0..7 {
        let g = &ground;
        let by = [[0.0, 0.0], [2.3, -1.2], [-3.4, 0.7], [1.1, 2.8], [4.2, -2.0], [-1.7, -3.1], [0.4, 1.9]][k];
        ids.push(raw(&d, &format!("P{k}.dng"), 1000 + k as u32, 0, by, &move |x, y| {
            let px = 80.0 + 90.0 * k as f64;
            if (px..px + 60.0).contains(&x) && (150.0..380.0).contains(&y) { [0.5, 0.02, 0.02] } else { g(x, y) }
        }));
    }
    let c = album(&d, &ids);
    let read = |o: &Value| (o["merged"][0].clone(), pn_media::light(&PathBuf::from(o["merged"][0]["path"].as_str().unwrap()), &Default::default()).unwrap());
    let (m, l) = read(&d.f.call("photo", json!({"op": "merge", "ids": c[..8], "kind": "star_trails"})));
    assert_eq!((m["kind"].as_str(), PathBuf::from(m["path"].as_str().unwrap())), (Some("star_trails"), d.dir.join("S4-Trails.dng")), "{m}");
    let line: Vec<f32> = (100..=128).map(|x| l.at(x, 100)[1]).collect();
    assert!(line.iter().all(|v| *v > 0.3), "a line: {line:?}");
    assert!(l.at(160, 100)[1] < 0.02 && l.at(80, 100)[1] < 0.02);
    // (as even as the mean of eight, and no brighter than one: the brightest of eight would be both)
    let sky = |l: &Light| -> Vec<f32> { (140..200).flat_map(|y| (300..600).map(move |x| (x, y))).map(|(x, y)| l.at(x, y)[1]).collect() };
    let mean = |l: &Light| { let v = sky(l); v.iter().sum::<f32>() / v.len() as f32 };
    let one = pn_media::light(&d.dir.join("S0.dng"), &Default::default()).unwrap();
    let sd = |l: &Light| { let (v, m) = (sky(l), mean(l)); (v.iter().map(|x| (x - m).powi(2)).sum::<f32>() / v.len() as f32).sqrt() };
    println!("sky {:.5} {:.5}, noise {:.6} of {:.6}", mean(&l), mean(&one), sd(&l), sd(&one));
    assert!((mean(&l) / mean(&one) - 1.0).abs() < 0.05 && sd(&l) < sd(&one) * 0.6, "{} {}", sd(&l), sd(&one));
    // one long exposure: the star is an eighth as bright, all along
    let (m, l) = read(&d.f.call("photo", json!({"op": "merge", "ids": c[..8], "kind": "long_exposure"})));
    assert!(m["photos"].as_array().unwrap().iter().all(|p| p["moved_pixels"] == 0.0), "the camera stood still: {m}");
    let line: Vec<f32> = (104..=124).map(|x| l.at(x, 100)[1]).collect();
    assert!(line.iter().all(|v| *v > 0.05 && *v < 0.3), "{line:?}");
    // nobody is left
    assert!(d.f.no("photo", json!({"op": "merge", "ids": c[8..10], "kind": "without_people"})).contains("three photos"));
    let (m, l) = read(&d.f.call("photo", json!({"op": "merge", "ids": c[8..], "kind": "without_people"})));
    assert_eq!(m["photos"].as_array().unwrap().len(), 6, "{m}");
    let by = [1.1, 2.8];
    let (mut red, mut off, mut n) = (0, 0.0, 0.0);
    for y in (30..H - 30).step_by(3) {
        for x in (30..W - 30).step_by(3) {
            let (v, g) = (l.at(x, y), ground(x as f64 + 0.5 - by[0], y as f64 + 0.5 - by[1]));
            red += (v[0] > v[1] * 2.5) as usize;
            (off, n) = (off + (v[1] / g[1]).log2().abs(), n + 1.0)
        }
    }
    println!("red {red} of {n}, off {:.4} stops", off / n);
    assert!(red == 0 && off / n < 0.06, "{red} {}", off / n);
    // what is something else is left out, and says so
    let u = Texture::new(23);
    let other = raw(&d, "X.dng", 2000, 0, [0.0; 2], &|x, y| { let v = 0.02 + 0.25 * u.at(x, y).powi(2); [v, v, v] });
    let x: Vec<String> = d.f.call("photo", json!({"op": "album", "album": "A", "ids": [other]}))["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().into()).collect();
    let (m, _) = read(&d.f.call("photo", json!({"op": "merge", "ids": [c[8], c[9], c[10], x[x.len() - 1]], "kind": "without_people"})));
    assert_eq!(m["not_merged"].as_array().map(Vec::len), Some(1), "{m}");
}
/// A scan of a colour negative, orange, with film without picture at its edge, becomes the scene again: as bright from place to place, and grey where the scene was grey.
#[test]
fn a_negative_becomes_the_scene() {
    let d = desk("negative");
    let t = Texture::new(31);
    // the scene: a grey ramp above, colours below
    let scene = |x: f64, y: f64| -> [f32; 3] {
        let v = 0.01 + 0.9 * (x / W as f64).powf(2.2) as f32;
        if y < 200.0 { [v, v, v] } else { let k = (t.at(x, y) * 0.8 + 0.2) as f32; [v * k, v * (1.2 - k * 0.5), v * 0.6] }
    };
    // density as film makes it: each layer by its own steepness, and the orange mask of the base
    let base = [0.92f32, 0.55, 0.30];
    let gamma = [0.62f32, 0.58, 0.66];
    let film = move |x: f64, y: f64| -> [f32; 3] {
        if x < 24.0 { return base }
        let s = scene(x - 24.0, y);
        [0, 1, 2].map(|c| base[c] * 2f32.powf(-gamma[c] * (s[c] / 0.005).log2().max(0.0)))
    };
    let id = raw(&d, "NEG.dng", 0, 0, [0.0; 2], &film);
    let c = album(&d, &[id]);
    let o = d.f.call("photo", json!({"op": "negative", "ids": [c[0]]}));
    println!("{o}");
    let base_found = o["photos"][0]["base"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>();
    assert!(base_found[0] > base_found[1] && base_found[1] > base_found[2], "the base is orange: {base_found:?}");
    // as the scene: brighter where it was brighter, and grey where it was grey
    let out = d.dir.join("out");
    let e = d.f.call("photo", json!({"op": "export", "ids": [c[0]], "folder": out, "format": "png", "space": "srgb"}));
    let i = pn_media::load_image(std::path::Path::new(e["photos"][0]["path"].as_str().unwrap())).unwrap();
    let at = |x: u32, y: u32| i.px[(y * i.w + x) as usize];
    let ramp: Vec<f32> = (0..8).map(|k| at(60 + k * 80, 100)[1]).collect();
    println!("ramp {ramp:?}");
    assert!(ramp.windows(2).all(|w| w[1] > w[0] + 0.01), "it rises: {ramp:?}");
    for k in 1..7 {
        let p = at(60 + k * 80, 100);
        let off = (p[0] - p[1]).abs().max((p[2] - p[1]).abs());
        assert!(off < 0.06, "grey stays grey: {p:?} at {k}");
    }
    // the same again does nothing new; off takes it away
    let again = d.f.call("photo", json!({"op": "negative", "ids": [c[0]]}));
    assert_eq!(again["photos"][0]["node"], o["photos"][0]["node"]);
    d.f.call("photo", json!({"op": "negative", "ids": [c[0]], "off": true}));
    assert!(d.f.no("photo", json!({"op": "negative", "ids": [c[0]], "off": true})).contains("none of these photos"));
    assert!(d.f.no("photo", json!({"op": "negative", "ids": [c[0]], "film": "slide"})).contains("colour, bw"));
}
