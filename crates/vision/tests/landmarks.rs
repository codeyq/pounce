//! fx-face-retouch: the points of faces of rendered people that move: calm within a pixel, and where the face is (nothing lags).
#[path = "common/people.rs"]
#[allow(dead_code)]
mod people;
use people::*;
use pn_vision::frames::Picture;
use pn_vision::landmarks::{self, POINTS};

const W: u32 = 1280;
const H: u32 = 720;
/// Where a head is in frame `i` (0..1), and its size (heights of the picture).
fn head(i: usize, k: f32) -> ([f32; 2], f32) {
    let t = i as f32;
    ([0.4 + k * (0.0035 * t + 0.02 * (t * 0.21).sin()), 0.45 + k * 0.012 * (t * 0.17).sin()], 0.2 * (1.0 + k * 0.08 * (t * 0.13).sin()))
}
fn shots(n: usize, k: f32, who: impl Fn(usize) -> Person) -> Vec<Picture> {
    (0..n)
        .map(|i| {
            let (at, size) = head(i, k);
            let mut p = portrait(W, H, &[Place { who: who(i), head: at, size }], 1.0);
            // grain of a camera, another one in every frame
            let mut s = 0x9E37u32 ^ (i as u32).wrapping_mul(2654435761);
            for v in &mut p.bgra {
                s = s.wrapping_mul(1664525).wrapping_add(1013904223);
                *v = (*v as i32 + ((s >> 24) as i32 % 9) - 4).clamp(0, 255) as u8
            }
            p
        })
        .collect()
}
/// How points tremble beside where the head takes them, px: from frame to frame (the jitter) and over the whole time (how far they wander); mean and worst of the points.
fn jitter(all: &[Vec<[f32; 2]>], k: f32) -> ([f32; 2], [f32; 2]) {
    // what each point is for the head, in every frame
    let own: Vec<Vec<[f32; 2]>> = all.iter().enumerate().map(|(i, p)| { let (at, size) = head(i, k); p.iter().map(|q| [(q[0] - at[0]) * W as f32 / H as f32 / size, (q[1] - at[1]) / size]).collect() }).collect();
    let n = own.len() as f32;
    let (mut step, mut far) = ([0f32; 2], [0f32; 2]);
    for q in 0..POINTS {
        let m = own.iter().fold([0.0; 2], |a, p| [a[0] + p[q][0] / n, a[1] + p[q][1] / n]);
        let s = |i: usize| head(i, k).1 * H as f32;
        let v = (own.iter().enumerate().map(|(i, p)| ((p[q][0] - m[0]) * s(i)).powi(2) + ((p[q][1] - m[1]) * s(i)).powi(2)).sum::<f32>() / n).sqrt();
        let d = (own.windows(2).enumerate().map(|(i, p)| ((p[1][q][0] - p[0][q][0]) * s(i)).powi(2) + ((p[1][q][1] - p[0][q][1]) * s(i)).powi(2)).sum::<f32>() / (n - 1.0)).sqrt();
        far = [far[0] + v / POINTS as f32, far[1].max(v)];
        step = [step[0] + d / POINTS as f32, step[1].max(d)]
    }
    (step, far)
}
#[test]
fn points_are_calm_within_a_pixel() {
    for id in [0usize, 1] {
        for k in [0.0f32, 1.0] {
            let pics = shots(40, k, |_| Person::cast(id));
            let raw: Vec<Vec<[f32; 2]>> = pics.iter().map(|p| landmarks::arranged(pn_vision::apple::faces(p, true, false).unwrap()[0].landmarks.as_ref().unwrap(), W as f32 / H as f32).unwrap()).collect();
            let m = landmarks::maps(&pics).unwrap();
            let got: Vec<Vec<[f32; 2]>> = m.iter().map(|m| landmarks::of(m)[0].as_ref().expect("a face").p.clone()).collect();
            let (a, b) = (jitter(&raw, k), jitter(&got, k));
            println!("person {id}, moves {k}: as found {a:.2?}; steadied {b:.2?} (from frame to frame, over all) px");
            assert!(b.0[1] <= 1.0 && b.1[0] <= 1.0 && b.1[1] <= 2.0 && b.0[0] < a.0[0] * 0.4, "person {id} {k}: {b:?}");
            assert!(m.iter().all(|m| landmarks::of(m)[1].is_none()), "there is one face");
        }
    }
}
