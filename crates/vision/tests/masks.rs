//! Person and object masks on procedurally rendered people, from detection to texture.
mod common;
#[path = "common/people.rs"]
#[allow(dead_code)]
mod people;
use common::Reel;
use people::*;
use pn_color::space;
use pn_vision::apple::{self, Instances};
use pn_vision::frames::*;
use pn_vision::mask::*;
use std::sync::Arc;

/// Frames of a little scene, rendered once.
fn reel(frames: Vec<Picture>) -> Arc<dyn pn_media::VideoSource> {
    let (w, h, n) = (frames[0].w, frames[0].h, frames.len() as i64);
    Reel::bgra(w, h, n, move |i, x, y| {
        let o = (y * w as usize + x) * 4;
        let b = &frames[i as usize].bgra;
        [b[o + 2], b[o + 1], b[o]]
    })
    .shared()
}
/// Where the two people of `two` are in frame i (head center).
fn heads(i: usize) -> [[f32; 2]; 2] {
    [[0.28 + 0.006 * i as f32, 0.40], [0.72 - 0.005 * i as f32, 0.43]]
}
fn two(i: usize) -> Picture {
    let h = heads(i);
    portrait(
        640,
        360,
        &[Place { who: Person::cast(0), head: h[0], size: 0.14 }, Place { who: Person::cast(1), head: h[1], size: 0.14 }],
        1.0,
    )
}
#[test]
fn each_person_is_followed_and_the_mask_fits() {
    let src = reel((0..10).map(two).collect());
    let o = SegmentOptions { subject: Subject::EachPerson, size: 640, ..Default::default() };
    let t = segment(&src, 77, 0, 0, 9, View::Display(space("srgb")), &o, &Ctl::NONE).unwrap();
    assert_eq!(t.len(), 2, "{:?}", t.iter().map(|t| (t.instance, t.len())).collect::<Vec<_>>());
    for (k, track) in t.iter().enumerate() {
        assert!(track.len() == 10 && track.first == 0 && track.media == 77);
        // whichever person this is, it is the same one in every frame
        let who = if track.get(0).unwrap().at([heads(0)[0][0], heads(0)[0][1]]) > 0.5 { 0 } else { 1 };
        for i in 0..10 {
            let m = track.get(i as i64).unwrap();
            let h = heads(i);
            assert!(m.at(h[who]) > 0.9, "track {k} frame {i}: own head {}", m.at(h[who]));
            assert!(m.at(h[1 - who]) < 0.1 && m.at([0.5, 0.05]) < 0.05, "track {k} frame {i}");
            assert!(m.at([h[who][0], h[who][1] + 0.45]) > 0.9, "torso");
        }
        println!("track {k}: {} bytes for {} frames", track.bytes(), track.len());
        assert!(track.bytes() < 10 * 14_000);
        let tex = track.texture(3, &pn_gpu::gpu().main).unwrap();
        assert_eq!((tex.width(), tex.height(), tex.format()), (640, 360, pn_gpu::fmt::R8));
        assert!(track.texture(10, &pn_gpu::gpu().main).is_none());
    }
    if let Ok(d) = std::env::var("PN_VISION_OUT") {
        let (p, m) = (two(4), t[0].get(4).unwrap());
        let rgb: Vec<u8> = p
            .rgb()
            .chunks(3)
            .zip(&m.v)
            .flat_map(|(c, v)| {
                let k = *v as f32 / 255.0;
                [c[0] as f32 * (0.35 + 0.65 * k), c[1] as f32 * (0.35 + 0.65 * k) + 60.0 * (1.0 - k) * 0.0, c[2] as f32 * (0.35 + 0.65 * k)]
                    .map(|v| v as u8)
            })
            .collect();
        std::fs::write(format!("{d}/mask_person.png"), pn_vision::synth::png(640, 360, &rgb)).unwrap();
    }
}
#[test]
fn objects_and_salient_parts_are_found() {
    let p = two(0);
    let fg = apple::instance_masks(&p, Instances::Foreground).unwrap();
    assert!(!fg.is_empty() && fg.iter().all(|m| m.v.iter().all(|v| (0.0..=1.0).contains(v))));
    let (heat, boxes) = apple::saliency(&p).unwrap();
    assert!(heat.w >= 32 && !boxes.is_empty());
    // the salient box contains at least one of the heads
    assert!(boxes.iter().any(|b| heads(0).iter().any(|h| b.0.scaled(1.1).contains(*h))));
}
#[test]
fn nothing_there_is_an_empty_answer() {
    let src = reel((0..4).map(|_| Picture::from_rgb(320, 180, &[90; 320 * 180 * 3])).collect());
    let o = SegmentOptions { subject: Subject::EachPerson, size: 320, ..Default::default() };
    assert!(segment(&src, 1, 0, 0, 3, View::Code, &o, &Ctl::NONE).unwrap().is_empty());
    let o = SegmentOptions { subject: Subject::People, ..o };
    assert!(segment(&src, 1, 0, 0, 3, View::Code, &o, &Ctl::NONE).unwrap().is_empty());
    assert!(segment(&src, 1, 0, 3, 0, View::Code, &o, &Ctl::NONE).is_err());
}
