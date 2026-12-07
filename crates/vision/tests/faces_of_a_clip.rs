//! ai-faces: the points of a face are those of the face, not of how the picture came: found in the pictures themselves or in a clip that holds them (decoded,
//! shown as a display shows them), in a little more or less light, they are the same. Rendered people (tests/common/people.rs).
#[path = "common/people.rs"]
#[allow(dead_code)]
mod people;
use people::*;
use pn_vision::frames::{Ctl, Picture, View};
use pn_vision::landmarks::{self, CONTOUR, LEFT_EYE, Part, RIGHT_EYE};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

const W: u32 = 960;
const H: u32 = 540;

/// The pictures of commands/tests/b_face_age.rs: a larger face that walks a little, a smaller one that stands (eyes 71 px apart).
fn two(i: usize) -> Vec<Place> {
    vec![Place { who: Person::cast(1), head: [0.3 + 0.002 * i as f32, 0.45], size: 0.32 }, Place { who: Person::cast(2), head: [0.74, 0.47], size: 0.22 }]
}
/// Of a face, px: the middles of its eyes, and the left and right ends of its contour.
fn sizes(p: &[[f32; 2]]) -> ([[f32; 2]; 2], [f32; 2]) {
    let px = |q: [f32; 2]| [q[0] * W as f32, q[1] * H as f32];
    let mean = |q: &Part| px([0, 1].map(|k| p[q.0..q.0 + q.1].iter().map(|x| x[k]).sum::<f32>() / q.1 as f32));
    let c = &p[CONTOUR.0..CONTOUR.0 + CONTOUR.1];
    ([mean(&LEFT_EYE), mean(&RIGHT_EYE)], [c.iter().map(|q| q[0] * W as f32).fold(f32::MAX, f32::min), c.iter().map(|q| q[0] * W as f32).fold(f32::MIN, f32::max)])
}
/// The faces of each frame by their place in the list, as `sizes`.
fn faces(m: &[pn_vision::mask::Mask]) -> Vec<Vec<([[f32; 2]; 2], [f32; 2])>> {
    m.iter().map(|m| landmarks::of(m).iter().flatten().map(|f| sizes(&f.p)).collect()).collect()
}
fn apart(e: &[[f32; 2]; 2]) -> f32 {
    (e[1][0] - e[0][0]).hypot(e[1][1] - e[0][1])
}

/// The faces of pictures are found where they are in a clip of these pictures (H.264 4:2:0, Rec. 709, decoded and shown as a display shows it, as `mask op=make`
/// does): every eye and both ends of every contour within 0.12 of the distance of that face's eyes. (Measured on 2026-12-06: 0.016 for the larger face, 0.079
/// for the smaller one, 6 px. Where the points were looked for in the box that the system finds, as before that day, the smaller face's eyes came out 30 px
/// apart instead of 70 and its contour 70 px wide instead of 161, 0.80: that box of it is a fifth smaller in the colours of a display.)
#[test]
fn the_faces_of_a_clip_are_those_of_its_pictures() {
    let n = 6;
    let pics: Vec<Picture> = (0..n).map(|i| portrait(W, H, &two(i), 1.0)).collect();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/scratch/faces_of_a_clip-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("p.mp4");
    let Ok(mut child) = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "bgra", "-s", &format!("{W}x{H}"), "-r", "25", "-i", "-", "-c:v", "libx264", "-threads", "4", "-preset", "fast", "-qp", "6", "-pix_fmt", "yuv420p", "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709"])
        .arg(&file)
        .stdin(Stdio::piped())
        .spawn()
    else {
        pn_base::skips::missing("ffmpeg");
        let _ = std::fs::remove_dir(&dir);
        return;
    };
    let mut pipe = child.stdin.take().unwrap();
    for p in &pics {
        pipe.write_all(&p.bgra).unwrap()
    }
    drop(pipe);
    let made = child.wait().unwrap().success();
    let info = pn_media::probe(&file);
    let src = pn_media::open_video(&file, 0, pn_media::OpenOptions::default());
    let space = info.as_ref().map(|i| if i.color_space.is_empty() { "rec709".to_string() } else { i.color_space.clone() }).unwrap_or_default();
    let clip = src.as_ref().ok().map(|s| landmarks::analyze(s, 1, 0, 0, n as i64 - 1, View::Display(pn_color::space(&space)), &Ctl::NONE));
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_dir(&dir);
    assert!(made, "ffmpeg");
    let clip = clip.expect("the clip opens").unwrap();
    let clip = faces(&(0..n as i64).map(|i| clip.get(i).unwrap()).collect::<Vec<_>>());
    let pictures = faces(&landmarks::maps(&pics).unwrap());
    let mut worst = [0f32; 2];
    for i in 0..n {
        assert_eq!((pictures[i].len(), clip[i].len()), (2, 2), "frame {i}: two faces");
        for k in 0..2 {
            let ((e, c), (f, d)) = (pictures[i][k], clip[i][k]);
            let off = [e[0][0] - f[0][0], e[0][1] - f[0][1], e[1][0] - f[1][0], e[1][1] - f[1][1], c[0] - d[0], c[1] - d[1]].map(f32::abs).into_iter().fold(0.0, f32::max);
            println!("frame {i} face {}: eyes {:.1} and {:.1} px apart, contour {:.0}..{:.0} and {:.0}..{:.0}; {off:.1} px at most between them", k + 1, apart(&e), apart(&f), c[0], c[1], d[0], d[1]);
            worst[k] = worst[k].max(off / apart(&e));
        }
    }
    println!("at most {:.3} and {:.3} of the distance of the eyes", worst[0], worst[1]);
    assert!(worst.iter().all(|w| *w < 0.12), "{worst:?}");
}
/// Of the same face in four lights (as rendered, as a display of Rec. 709 shows it, a tenth darker, a tenth lighter), the eyes are as far apart within 0.13
/// of the distance, and the contour as wide within 0.13 of its width; for four people of four sizes, facing and turned. (Measured on 2026-12-06: 0.088 and
/// 0.075; with the points looked for in the box that the system finds, 0.57 and 0.47.) A face half beyond the edge of the picture is found too.
#[test]
fn the_points_of_a_face_do_not_follow_the_light() {
    let shown = |v: f32| {
        let l = v.powf(2.4);
        if l <= 0.0031308 { 12.92 * l } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 }
    };
    let table: Vec<u8> = (0..256).map(|v| (shown(v as f32 / 255.0) * 255.0).round() as u8).collect();
    let lit = |p: &Picture, f: &dyn Fn(u8) -> u8| Picture { bgra: p.bgra.chunks(4).flat_map(|c| [f(c[0]), f(c[1]), f(c[2]), 255]).collect(), ..p.clone() };
    let (mut worst, mut n) = ([0f32; 2], 0);
    for id in 0..4usize {
        for size in [0.12f32, 0.16, 0.22, 0.32] {
            for yaw in [0.0f32, 0.3] {
                let pic = portrait(W, H, &[Place { who: Person { yaw, ..Person::cast(id) }, head: [0.5, 0.47], size }], 1.0);
                let all = [pic.clone(), lit(&pic, &|v| table[v as usize]), lit(&pic, &|v| (v as f32 * 0.9).round() as u8), lit(&pic, &|v| (v as f32 * 1.1).min(255.0).round() as u8)];
                let seen: Vec<([[f32; 2]; 2], [f32; 2])> = all.iter().map(|p| faces(&landmarks::maps(std::slice::from_ref(p)).unwrap())[0][0]).collect();
                let spread = |v: Vec<f32>| (v.iter().cloned().fold(f32::MIN, f32::max) - v.iter().cloned().fold(f32::MAX, f32::min)) / v[0];
                let (e, c) = (spread(seen.iter().map(|s| apart(&s.0)).collect()), spread(seen.iter().map(|s| s.1[1] - s.1[0]).collect()));
                println!("person {id}, size {size}, turned {yaw}: eyes {:.0?} px apart, contours {:.0?} px wide", seen.iter().map(|s| apart(&s.0)).collect::<Vec<_>>(), seen.iter().map(|s| s.1[1] - s.1[0]).collect::<Vec<_>>());
                worst = [worst[0].max(e), worst[1].max(c)];
                n += 1;
            }
        }
    }
    println!("{n} faces: the eyes as far apart within {:.3}, the contour as wide within {:.3}", worst[0], worst[1]);
    assert!(worst[0] < 0.13 && worst[1] < 0.13, "{worst:?}");
    // half of the head beyond the left edge
    let edge = portrait(W, H, &[Place { who: Person::cast(0), head: [0.06, 0.47], size: 0.22 }], 1.0);
    let m = landmarks::maps(&[edge]).unwrap();
    let f = faces(&m);
    println!("at the edge: {:?}", f[0]);
    assert!(f[0].len() == 1 && f[0][0].1[0] < 0.0, "{f:?}");
}
