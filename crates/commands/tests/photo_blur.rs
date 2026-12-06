//! Lens blur of photos: what stands out is sharp up to its outline, what is far behind it is not, in each photo of a set where it is. (The people are drawn.)
mod cutting;
#[path = "../../vision/tests/common/people.rs"]
#[allow(dead_code)]
mod people;
use cutting::*;
use people::{Person, Place, portrait};
use pn_media::{Image, ImageFormat};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const W: u32 = 1200;
const H: u32 = 800;
const HEAD: f32 = 0.085;
struct Desk {
    f: Film,
    clips: Vec<String>,
    /// Where nobody stands, for each photo.
    behind: Vec<Vec<bool>>,
}
/// Photos of one person in front of a wall with a pattern; where their head is.
fn desk(name: &str, heads: &[f32]) -> Desk {
    desk_at(name, heads, None)
}
/// `wall`: it is one tone, without a pattern.
fn desk_at(name: &str, heads: &[f32], wall: Option<f32>) -> Desk {
    let f = picture_film(&format!("blur-{name}"), 1, (16, 16), (64, 64), |_, _, _| [0.0; 3]);
    let nobody = portrait(W, H, &[], 1.0).bgra;
    let mut behind = vec![];
    let ids: Vec<Value> = heads
        .iter()
        .enumerate()
        .map(|(i, x)| {
            let who = portrait(W, H, &[Place { who: Person::cast(0), head: [*x, 0.3], size: HEAD }], 1.0).bgra;
            let free: Vec<bool> = who.as_chunks::<4>().0.iter().zip(nobody.as_chunks::<4>().0).map(|(a, b)| a == b).collect();
            let px = who.as_chunks::<4>().0.iter().enumerate().map(|(k, c)| {
                let (x, y) = (k as u32 % W, k as u32 / W);
                let v = [c[2], c[1], c[0]].map(|v| v as f32 / 255.0);
                if let Some(w) = wall.filter(|_| free[k]) {
                    return [w, w, w, 1.0];
                }
                // lines of two pixels, far away
                let l = if free[k] && (x / 3 + y / 3) % 2 == 0 { 0.55 } else { 1.0 };
                [v[0] * l, v[1] * l, v[2] * l, 1.0]
            }).collect();
            behind.push(free);
            let p = f.dir.join(format!("photo_{i}.png"));
            pn_media::save_image(&p, &Image { w: W, h: H, px, color_space: "srgb".into() }, ImageFormat::Png16, 1.0).unwrap();
            f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].clone()
        })
        .collect();
    let o = f.call("photo", json!({"op": "album", "name": "A", "ids": ids, "size": [1200, 1200]}));
    let clips: Vec<String> = o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().to_string()).collect();
    Desk { f, clips, behind }
}
fn exported(f: &Film, dir: &str, format: &str) -> Vec<Image> {
    let o = f.call("photo", json!({"op": "export", "album": "A", "folder": f.dir.join(dir), "format": format, "space": "srgb", "metadata": "none", "overwrite": true}));
    o["photos"].as_array().unwrap().iter().map(|p| pn_media::load_image(Path::new(p["path"].as_str().unwrap())).unwrap()).collect()
}
/// How much two pixels beside each other differ: in the middle of who is there, and where nobody is, away from the outline.
fn detail(i: &Image, free: &[bool]) -> [f32; 2] {
    detail_at(i, free, None)
}
/// `at`: of where nobody is only what is near this place.
fn detail_at(i: &Image, free: &[bool], at: Option<[f32; 2]>) -> [f32; 2] {
    let (w, h) = (i.w as usize, i.h as usize);
    let all = |x: usize, y: usize, want: bool, r: usize| (0..=2 * r).step_by(r).all(|dy| (0..=2 * r).step_by(r).all(|dx| free[(y + dy - r) * w + x + dx - r] == want));
    let mut s = [(0.0, 0.0f32); 2];
    for y in (40..h - 40).step_by(3) {
        for x in (40..w - 40).step_by(3) {
            for (k, (want, r)) in [(false, 6), (true, 36)].into_iter().enumerate() {
                let near = at.is_none_or(|a| !want || (x as f32 - a[0] * w as f32).hypot(y as f32 - a[1] * h as f32) < 50.0);
                if near && all(x, y, want, r) {
                    s[k].0 += (i.px[y * w + x][1] - i.px[y * w + x + 3][1]).abs();
                    s[k].1 += 1.0
                }
            }
        }
    }
    s.map(|s| s.0 / s.1.max(1.0))
}
#[test]
fn what_stands_out_is_sharp() {
    let d = desk("sharp", &[0.3, 0.7]);
    d.f.call("grade_group", json!({"op": "add", "clips": d.clips, "name": "G", "timeline": "A"}));
    let was = exported(&d.f, "was", "png");
    let o = d.f.call("photo", json!({"op": "edit", "ids": [d.clips[0]], "values": {"lens_blur": 70}}));
    let now = exported(&d.f, "now", "png");
    for i in 0..2 {
        let (a, b) = (detail(&was[i], &d.behind[i]), detail(&now[i], &d.behind[i]));
        println!("photo {i}: somebody {:.4} -> {:.4}, the wall {:.4} -> {:.4}", a[0], b[0], a[1], b[1]);
        assert!((b[0] / a[0] - 1.0).abs() < 0.1, "who is in photo {i} has another sharpness: {a:?} {b:?} {o}");
        assert!(b[1] < 0.35 * a[1], "the wall of photo {i} is as sharp as it was: {a:?} {b:?} {o}");
    }
    assert_eq!(d.f.call("photo", json!({"op": "get", "ids": [d.clips[1]]}))["photos"][0]["lens_blur"], json!({"amount": 70.0, "focus": "auto", "blades": 0}));
    // up to the outline who is there is as in the photo: hair and shoulders are not washed out
    for i in 0..2 {
        let (w, free) = (W as usize, &d.behind[i]);
        let near = |x: usize, y: usize, r: usize, want: bool| [(r, 0), (0, r)].iter().any(|(dx, dy)| free[(y + dy) * w + x + dx] == want || free[(y - dy) * w + x - dx] == want);
        let edge: Vec<f32> = (40..H as usize - 40).flat_map(|y| (40..w - 40).map(move |x| (x, y))).filter(|(x, y)| !free[y * w + x] && !near(*x, *y, 2, true) && near(*x, *y, 8, true)).map(|(x, y)| (now[i].px[y * w + x][1] - was[i].px[y * w + x][1]).abs()).collect();
        let off = edge.iter().sum::<f32>() / edge.len() as f32;
        println!("photo {i}: {} pixels along the outline are {off:.4} from what they were", edge.len());
        assert!(edge.len() > 1000 && off < 0.004, "{off}");
    }
    // nothing of who is there shines into the wall beside: a band around the outline is as light as the wall is
    let i = &now[0];
    let free = &d.behind[0];
    let (w, h) = (i.w as usize, i.h as usize);
    let (mut near, mut far) = ((0.0, 0.0f32), (0.0, 0.0f32));
    for (x, y) in (40..w - 40).flat_map(|x| (40..h / 2).map(move |y| (x, y))).filter(|(x, y)| free[y * w + x]) {
        let off = |r: usize| [(r, 0), (0, r)].iter().any(|(dx, dy)| !free[(y + dy) * w + x + dx] || !free[(y - dy) * w + x - dx]);
        let v = i.px[y * w + x][1] / was[0].px[y * w + x][1].max(0.01) * if (x / 3 + y / 3) % 2 == 0 { 0.55 } else { 1.0 };
        let to = if off(5) { &mut near } else if off(30) { continue } else { &mut far };
        (to.0, to.1) = (to.0 + v, to.1 + 1.0)
    }
    let (near, far) = (near.0 / near.1, far.0 / far.1);
    println!("beside the outline the wall has {near:.3} of its light, elsewhere {far:.3}");
    assert!((near / far - 1.0).abs() < 0.08, "{near} {far}");
    // at 0 it is gone
    d.f.call("photo", json!({"op": "edit", "ids": [d.clips[1]], "values": {"lens_blur": 0}}));
    assert!(exported(&d.f, "then", "png").iter().zip(&was).all(|(a, b)| a.px == b.px));
}
/// Nothing of what lies beside a photo in its album comes in at its border.
#[test]
fn borders_keep_their_light() {
    let d = desk("border", &[0.3]);
    let was = exported(&d.f, "was", "png").remove(0);
    d.f.call("photo", json!({"op": "edit", "ids": [d.clips[0]], "values": {"lens_blur": 80}}));
    let now = exported(&d.f, "now", "png").remove(0);
    let row = |i: &Image, y: u32| (100..W - 100).map(|x| i.px[(y * i.w + x) as usize][1]).sum::<f32>() / (W - 200) as f32;
    println!("the first row has {:.3} of its light, the 40th {:.3}", row(&now, 0) / row(&was, 0), row(&now, 40) / row(&was, 40));
    assert!(((row(&now, 0) / row(&was, 0)) / (row(&now, 40) / row(&was, 40)) - 1.0).abs() < 0.04);
}
/// A press says what is sharp; the form of the aperture is one of those that film has; one photo alone; what makes no sense is refused.
/// The white wall of a studio is as white behind a blur as it was.
#[test]
fn a_white_wall_stays() {
    let d = desk_at("white", &[0.5], Some(0.937));
    let was = exported(&d.f, "was", "png").remove(0);
    d.f.call("photo", json!({"op": "edit", "ids": d.clips, "values": {"lens_blur": 80}}));
    let now = exported(&d.f, "now", "png").remove(0);
    let most = (0..was.px.len()).filter(|k| d.behind[0][*k] && (k % W as usize) < 200).map(|k| (now.px[k][1] - was.px[k][1]).abs()).fold(0.0, f32::max);
    assert!(most < 0.01, "{most}")
}
#[test]
fn focus_by_hand() {
    let d = desk("hand", &[0.3]);
    let e = d.f.no("photo", json!({"op": "edit", "ids": [d.clips[0]], "values": {"lens_blur_focus": [0.5, 0.5]}}));
    assert!(e.contains("lens_blur comes first"), "{e}");
    let was = exported(&d.f, "was", "png").remove(0);
    d.f.call("photo", json!({"op": "edit", "ids": [d.clips[0]], "values": {"lens_blur": 70, "lens_blur_focus": [0.85, 0.2], "lens_blur_blades": 6}}));
    let now = exported(&d.f, "now", "png").remove(0);
    let (a, b) = (detail_at(&was, &d.behind[0], Some([0.85, 0.2])), detail_at(&now, &d.behind[0], Some([0.85, 0.2])));
    println!("the wall was pressed: somebody {:.4} -> {:.4}, the wall {:.4} -> {:.4}", a[0], b[0], a[1], b[1]);
    assert!(b[0] < 0.6 * a[0] && b[1] > 0.8 * a[1], "who is in front is not sharp, the wall is: {a:?} {b:?}");
    assert_eq!(d.f.call("photo", json!({"op": "get", "ids": [d.clips[0]]}))["photos"][0]["lens_blur"], json!({"amount": 70.0, "focus": [0.85, 0.2], "blades": 6}));
    d.f.call("photo", json!({"op": "edit", "ids": [d.clips[0]], "values": {"lens_blur": {"add": 15}}}));
    assert_eq!(d.f.call("photo", json!({"op": "get", "ids": [d.clips[0]]}))["photos"][0]["lens_blur"]["amount"], json!(85.0));
    for v in [json!({"lens_blur": 101}), json!({"lens_blur_blades": 4}), json!({"lens_blur_focus": [2, 0]})] {
        let e = d.f.no("photo", json!({"op": "edit", "ids": [d.clips[0]], "values": v}));
        assert!(e.starts_with("lens_blur"), "{e}")
    }
}
/// Photos of a folder with the blur, for looking at: POUNCE_PHOTOS, POUNCE_LOOK.
#[test]
#[ignore = "writes pictures of the photos that POUNCE_PHOTOS names into the folder that POUNCE_LOOK names"]
fn real_photos() {
    let (Some(from), Some(to)) = (std::env::var_os("POUNCE_PHOTOS"), std::env::var_os("POUNCE_LOOK").map(PathBuf::from)) else { return };
    let from = from.to_string_lossy().into_owned();
    let f = picture_film("blur-real", 1, (16, 16), (64, 64), |_, _, _| [0.0; 3]);
    let v: Vec<&str> = from.split(':').collect();
    let o = f.call("media_import", json!({"paths": v}));
    let ids: Vec<&str> = o["imported"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
    let o = f.call("photo", json!({"op": "album", "name": "A", "ids": ids}));
    let clips: Vec<&str> = o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap()).collect();
    let amount: f64 = std::env::var("POUNCE_BLUR").ok().and_then(|v| v.parse().ok()).unwrap_or(60.0);
    f.call("photo", json!({"op": "edit", "ids": clips, "values": {"lens_blur": amount}}));
    let o = f.call("photo", json!({"op": "export", "album": "A", "folder": to, "format": "png8", "space": "srgb", "metadata": "none", "overwrite": true}));
    println!("{o}")
}
