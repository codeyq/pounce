//! What no other test asks: a chart in a project that compresses the light of its cameras, in how many pictures something has to be
//! seen to be called what may be a screen.
mod common;
#[path = "../../vision/tests/common/displays.rs"]
mod displays;
use common::*;
use displays::*;
use pn_base::*;
use pn_color::chart::{Chart, homography, lab, through};
use pn_color::{D65, Gamut, Mat3, space};
use pn_commands::difference::de2000;
use pn_media::Image;
use pn_render::{Quality, RenderOpts};
use serde_json::json;

const W: usize = 960;
const H: usize = 540;
/// A chart before a camera that sees strong colours, far outside of AP1 (its blues and cyans), with a project that compresses its light and with one that does not: the matrix
/// is that of the light that comes to the node. Every patch is as near in the picture as the answer says, and as it can be.
#[test]
fn a_chart_in_a_project_that_compresses_light() {
    let of = Chart::named("colorchecker").unwrap();
    let quad = [[0.22, 0.18], [0.80, 0.27], [0.74, 0.83], [0.27, 0.74]];
    let h = homography(quad).unwrap();
    let back = Mat3(h).inverse();
    let patches = of.light(Gamut::Rec2020, D65);
    let cam = Gamut::Rec2020.to(Gamut::SGamut3Cine).mul(&Mat3([1.55, -0.5, -0.05, -0.25, 1.45, -0.2, -0.05, -0.45, 1.5]));
    let s = space("slog3-sgamut3cine");
    let dir = scratch("spots-chart-files");
    let path = dir.join("色卡.png");
    let px = (0..W * H)
        .map(|i| {
            let q = back.apply([((i % W) as f64 + 0.5) / W as f64, ((i / W) as f64 + 0.5) / H as f64, 1.0]);
            let (u, v) = (q[0] / q[2] * 6.0, q[1] / q[2] * 4.0);
            let inside = |t: f64| (0.09..0.91).contains(&(t - t.floor()));
            let l = if (0.0..6.0).contains(&u) && (0.0..4.0).contains(&v) && inside(u) && inside(v) { patches[v as usize * 6 + u as usize] } else { [0.04; 3] };
            let c = cam.apply(l).map(|v| s.tf.encode(v * 0.7) as f32);
            [c[0], c[1], c[2], 1.0]
        })
        .collect();
    pn_media::save_image(&path, &Image { w: W as u32, h: H as u32, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap();
    let k = empty("spots-chart");
    let m = k.ok("media_import", json!({"paths": [path]}))["imported"][0]["id"].clone();
    k.ok("color_manage", json!({"op": "input", "ids": [m], "space": "slog3-sgamut3cine"}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [W, H]}));
    let clip = k.ok("place", json!({"source": {"media": m, "duration": "2s"}, "mode": "append"}))["video"][0].clone();
    let far = || -> Vec<f64> {
        let q = k.app.engine.active().unwrap();
        let img = k.app.engine.render_frame(&q, Time::SECOND, &RenderOpts { quality: Quality::High, exact: true, output: Some("linear-rec2020".into()), ..RenderOpts::new(W as u32, H as u32) }).unwrap();
        (0..24)
            .map(|i| {
                let p = through(&h, [((i % 6) as f64 + 0.5) / 6.0, ((i / 6) as f64 + 0.5) / 4.0]);
                let c = img.px[(p[1] * H as f64) as usize * W + (p[0] * W as f64) as usize];
                de2000(lab(Gamut::Rec2020, D65, [c[0], c[1], c[2]].map(f64::from)), lab(Gamut::Rec2020, D65, patches[i]))
            })
            .collect()
    };
    let mut seen = vec![];
    for on in [false, true] {
        k.ok("color_manage", json!({"op": "set", "values": {"gamut_compress": on}}));
        let o = k.ok("grade", json!({"op": "chart", "clip": clip, "quad": quad}));
        let told: Vec<f64> = o["delta_e"]["patches"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        let e = far();
        println!("compressed {on}: {e:.2?}, told {told:.2?}");
        seen.push((on, e, told));
        k.ok("history", json!({"op": "undo"}));
    }
    // (it is compressed: the light of it is another one)
    let mean = |v: &[f64]| v.iter().sum::<f64>() / 24.0;
    assert!(seen[1].2.iter().zip(&seen[0].2).any(|(a, b)| (a - b).abs() > 0.3), "nothing is compressed: {:?}", seen[1].2);
    for (on, e, told) in &seen {
        assert!((0..24).all(|i| (e[i] - told[i]).abs() < 0.35) && mean(e) < 3.0, "compressed {on}: {e:.2?}, told {told:.2?}");
    }
}
/// A page without a frame on a wall is what may be a screen when it is seen in three pictures; what is there in one or two is a pattern.
#[test]
fn what_may_be_a_screen_is_there_in_three_pictures() {
    const N: usize = 24;
    let (w, h) = (1280usize, 720usize);
    let page = Screen { c: [560.0, 340.0], size: [520.0, 330.0], frame: 0.0, turn: 0.0, away: 0.0, shows: Shows::Page, light: 1.0 };
    let pictures = [framed(w as u32, h as u32, Room::Wall, &[], 0.0, WHITE), framed(w as u32, h as u32, Room::Wall, &[page], 0.0, WHITE)];
    for (count, there) in [(2usize, false), (3, true), (8, true)] {
        use std::io::Write;
        let file = scratch(&format!("spots-page-{count}-files")).join("film.mp4");
        // (every picture by itself: what is in one of them is in no other)
        let made = std::process::Command::new("ffmpeg")
            .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &format!("{w}x{h}"), "-r", "25", "-i", "-", "-c:v", "libx264", "-threads", "2", "-preset", "fast", "-crf", "12", "-g", "1", "-pix_fmt", "yuv420p"])
            .arg(&file)
            .stdin(std::process::Stdio::piped())
            .spawn();
        let Ok(mut c) = made else { return skips::missing("ffmpeg") };
        let mut pipe = c.stdin.take().unwrap();
        for f in 0..N {
            pipe.write_all(&pictures[(10..10 + count).contains(&f) as usize]).unwrap();
        }
        drop(pipe);
        assert!(c.wait().unwrap().success());
        let k = empty(&format!("spots-page-{count}"));
        set_cache_dir(Some(k.dir.join("cache")));
        let m = k.ok("media_import", json!({"paths": [file]}))["imported"][0]["id"].clone();
        k.ok("timeline", json!({"op": "from_media", "name": "T", "media": [m]}));
        let c = format!("clip:{}", k.p().active().unwrap().video[0].clips[0].id);
        let r = k.ok("privacy", json!({"op": "find", "clips": [c], "kinds": ["screens"]}));
        let maybe: Vec<&str> = r["entries"].as_array().unwrap().iter().filter_map(|e| e["entry"].as_str()).collect();
        assert_eq!(maybe, if there { vec!["maybe:1"] } else { vec![] }, "in {count} pictures: {r}");
        if there {
            assert!(r["covers"] == json!([]) && r["entries"][0]["what"].as_str().unwrap().contains("a sheet of paper"), "{r}");
        }
        k.app.engine.shutdown(false);
    }
}
/// A page that is seen in one picture is named by a check, whatever is seen of its sides: no pattern is written on. What is covered is not named, what is told as a screen not twice.
#[test]
fn a_page_in_one_picture_is_named() {
    const N: usize = 12;
    let (w, h) = (1280usize, 720usize);
    let page = |c: [f32; 2], size: [f32; 2]| Screen { c, size, frame: 0.0, turn: 0.0, away: 0.0, shows: Shows::Page, light: 1.0 };
    let wall = framed(w as u32, h as u32, Room::Wall, &[], 0.0, WHITE);
    let whole = page([560.0, 340.0], [520.0, 330.0]);
    for (what, s, all) in [("whole", whole, false), ("whole, always", whole, true), ("fills the picture", page([640.0, 360.0], [1700.0, 1000.0]), false)] {
        use std::io::Write;
        let shown = framed(w as u32, h as u32, Room::Wall, &[s], 0.0, WHITE);
        let file = scratch(&format!("spots-one-{}-files", what.len())).join("film.mp4");
        let made = std::process::Command::new("ffmpeg")
            .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &format!("{w}x{h}"), "-r", "25", "-i", "-", "-c:v", "libx264", "-threads", "2", "-preset", "fast", "-crf", "12", "-g", "1", "-pix_fmt", "yuv420p"])
            .arg(&file)
            .stdin(std::process::Stdio::piped())
            .spawn();
        let Ok(mut c) = made else { return skips::missing("ffmpeg") };
        let mut pipe = c.stdin.take().unwrap();
        for f in 0..N {
            pipe.write_all(if f == 7 || all { &shown } else { &wall }).unwrap();
        }
        drop(pipe);
        assert!(c.wait().unwrap().success());
        let k = empty(&format!("spots-one-{}", what.len()));
        set_cache_dir(Some(k.dir.join("cache")));
        let m = k.ok("media_import", json!({"paths": [file]}))["imported"][0]["id"].clone();
        k.ok("timeline", json!({"op": "from_media", "name": "T", "media": [m]}));
        let c = format!("clip:{}", k.p().active().unwrap().video[0].clips[0].id);
        let check = || k.ok("privacy", json!({"op": "check", "clips": [c], "kinds": ["screens"]}));
        let o = check();
        if all {
            assert!(o["pass"] == json!(false) && !o["not_judged"].to_string().contains("lines of writing"), "{what}: {o}");
            k.app.engine.shutdown(false);
            continue;
        }
        assert!(o["pass"] == json!(false) && o["frames_not_judged"] == json!(1) && o["not_judged"][0]["from"]["f"] == json!(7) && o["not_judged"][0]["why"].as_str().unwrap().contains("lines of writing"), "{what}: {o}");
        // blurred away it is not read
        k.ok("fx", json!({"op": "add", "target": c, "type": "gaussian_blur"}));
        let fx = format!("fx:{}", k.p().active().unwrap().video[0].clips[0].fx[0].id);
        k.ok("param_set", json!({"target": fx, "values": {"radius": 120}}));
        let o = check();
        assert!(!o["not_judged"].to_string().contains("lines of writing"), "{what}: {o}");
        k.app.engine.shutdown(false);
    }
}
