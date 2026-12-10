//! The sky in films, on photographs (public domain: tests/land, tests/people): it is where it is in each frame, also in those between the ones that were looked at,
//! and people and rooms have none.
mod common;
use common::Reel;
use pn_color::space;
use pn_vision::frames::*;
use pn_vision::mask::*;
use std::path::PathBuf;

/// A picture of tests/, so wide.
fn photo(name: &str, w: usize) -> (usize, usize, Vec<[u8; 3]>) {
    let i = pn_media::load_image(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests").join(name)).unwrap();
    let h = (i.h as usize * w / i.w as usize).max(2);
    let k = (i.w as usize / w).max(1);
    let px = (0..w * h)
        .map(|n| {
            let (x, y) = (n % w * i.w as usize / w, n / w * i.h as usize / h);
            let mut c = [0f32; 3];
            for j in 0..k * k {
                let q = &i.px[((y + j / k).min(i.h as usize - 1)) * i.w as usize + (x + j % k).min(i.w as usize - 1)];
                (0..3).for_each(|a| c[a] += q[a] / (k * k) as f32)
            }
            c.map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8)
        })
        .collect();
    (w, h, px)
}
fn skies(reel: Reel, frames: i64) -> Vec<Mask> {
    let s = SegmentOptions { subject: Subject::Sky, size: 640, ..Default::default() };
    let t = segment(&reel.shared(), 1, 0, 0, frames - 1, View::Display(space("srgb")), &s, &Ctl::NONE).unwrap();
    (0..frames).map(|i| t.first().and_then(|t| t.get(i)).unwrap_or(Mask::empty(8, 8))).collect()
}
/// As the camera pans: what is in every frame, against what a photo of that frame has.
#[test]
fn it_goes_along_with_the_picture() {
    let (w, h, px) = photo("land/h48671.jpg", 760);
    let (vw, vh) = (600u32, (h as u32 / 2 * 2).min(420));
    let at = std::sync::Arc::new(px);
    let a = at.clone();
    let found = skies(Reel::bgra(vw, vh, 10, move |i, x, y| a[y * w + x + i as usize * 5]), 10);
    for (i, m) in found.iter().enumerate() {
        let a = at.clone();
        let own = &skies(Reel::bgra(vw, vh, 1, move |_, x, y| a[y * w + x + i * 5]), 1)[0];
        println!("frame {i}: {:.3} of the picture, {:.3} of that of a photo", m.area(), m.iou(own));
        assert!(own.area() > 0.1 && m.iou(own) > 0.93, "frame {i}: {:.3}, {:.3}", own.area(), m.iou(own));
    }
}
/// Faces and what is behind them.
#[test]
fn people_have_none() {
    for name in ["bald.jpg", "curls.jpg", "jaw.jpg"] {
        let (w, h, px) = photo(&format!("people/{name}"), 480);
        let m = &skies(Reel::bgra(w as u32, h as u32 / 2 * 2, 1, move |_, x, y| px[y * w + x]), 1)[0];
        assert!(m.area() < 0.01, "{name}: {}", m.area());
    }
}
/// Of two shots in one recording each has its own, from its first frame on.
#[test]
fn a_cut_is_one() {
    let (w, h, a) = photo("land/h48671.jpg", 600);
    let (bw, bh, b) = photo("people/curls.jpg", 600);
    let vh = (h.min(bh) / 2 * 2).min(400) as u32;
    let found = skies(Reel::bgra(600, vh, 12, move |i, x, y| if i < 6 { a[y * w + x] } else { b[y * bw + x] }), 12);
    let areas: Vec<f32> = found.iter().map(Mask::area).collect();
    assert!(areas[..6].iter().all(|v| *v > 0.1) && areas[6..].iter().all(|v| *v < 0.01), "{areas:?}");
}
/// Black bars are no reason to find none.
#[test]
fn bars_are_seen() {
    let (w, h, px) = photo("land/h48671.jpg", 600);
    let h = h.min(400);
    let found = skies(Reel::bgra(600, h as u32 / 2 * 2 + 120, 1, move |_, x, y| if y < 60 || y >= h + 60 { [0; 3] } else { px[((y - 60).min(h - 1)) * w + x] }), 1);
    assert!(found[0].area() > 0.08 && found[0].at([0.5, 0.02]) < 0.1, "{}", found[0].area());
}
