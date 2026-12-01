//! Stabilisation on strong, real-looking shake (a walk, rolling shutter, things at every distance): how much motion is left and what it costs. The
//! footage comes from `cargo run --release -p pn-testgen --example shake -- target/scratch/vision/shake.mp4`; run with
//! `cargo test --release -p pn-commands --test shake -- --ignored --nocapture`.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_vision::camera::{CameraOptions, CameraPath, CameraTracker, Readout};
use pn_vision::image::{Gray, Pyramid};
use serde_json::{Value, json};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

const W: u32 = 960;
const H: u32 = 540;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}
struct Seen {
    path: CameraPath,
    /// Smallest alpha: 1 = no border anywhere.
    cover: f32,
    /// Column in the middle of the picture, over time; luma.
    slice: Vec<Vec<f32>>,
}
fn look(app: &App, frames: i64, file: Option<&PathBuf>) -> Seen {
    let (p, seq) = (app.engine.doc.snapshot(), app.engine.doc.snapshot().active().unwrap().clone());
    let mut tracker: Option<CameraTracker> = None;
    let (mut cover, mut slice) = (1f32, vec![]);
    let mut ff = file.map(|f| {
        std::process::Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgb24",
                "-s",
                &format!("{W}x{H}"),
                "-r",
                "25",
                "-i",
                "-",
            ])
            .args(["-c:v", "libx264", "-preset", "ultrafast", "-crf", "16", "-threads", "4", "-pix_fmt", "yuv420p"])
            .arg(f)
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap()
    });
    for i in 0..frames {
        let o =
            pn_render::RenderOpts { exact: true, transparent: true, quality: pn_render::Quality::High, ..pn_render::RenderOpts::new(W, H) };
        let (img, info) = app.engine.render_frame_info(&seq, seq.rate.from_frame(i), &o).unwrap();
        assert!(info.warnings.is_empty() && info.complete, "{:?}", info.warnings);
        cover = img.px.iter().map(|c| c[3]).fold(cover, f32::min);
        let luma = |c: &[f32; 4]| c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722;
        let g = Gray::new(W as usize, H as usize, img.px.iter().map(|c| (luma(c).clamp(0.0, 1.0) * 65535.0) as u16).collect());
        let g = Arc::new(Pyramid::build(g, 5));
        match &mut tracker {
            None => tracker = Some(CameraTracker::new(0, g, CameraOptions { readout: Readout::Off, ..Default::default() })),
            Some(t) => t.step(g),
        }
        slice.push((0..H).map(|y| luma(&img.px[(y * W + W / 2) as usize])).collect());
        if let Some(f) = &mut ff {
            let b: Vec<u8> = img.px.iter().flat_map(|c| [c[0], c[1], c[2]].map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)).collect();
            f.stdin.as_mut().unwrap().write_all(&b).unwrap();
        }
    }
    if let Some(mut f) = ff {
        drop(f.stdin.take());
        assert!(f.wait().unwrap().success());
    }
    let _ = p;
    Seen { path: tracker.unwrap().finish(), cover, slice }
}
fn pct(mut v: Vec<f32>, q: f32) -> f32 {
    v.sort_by(f32::total_cmp);
    v[((v.len() - 1) as f32 * q).round() as usize]
}
#[test]
#[ignore = "needs generated footage"]
fn strong_shake_is_taken_out() {
    let file = std::env::var("SHAKE").map(PathBuf::from).unwrap_or(root().join("target/scratch/vision/shake.mp4"));
    assert!(file.is_file(), "{} is missing", file.display());
    let dir = file.parent().unwrap().to_path_buf();
    set_cache_dir(Some(dir.join("shake")));
    let app = App::new(Engine::new());
    let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
    call("media_import", json!({"paths": [file.to_string_lossy()]}));
    let media = *app.engine.doc.snapshot().media.keys().next().unwrap();
    call("timeline", json!({"op": "from_media", "name": "T", "media": [format!("media:{media}")]}));
    let seq = app.engine.doc.snapshot().active().unwrap().clone();
    let clip = seq.video[0].clips[0].clone();
    let frames = seq.rate.to_frame(clip.dur).min(std::env::var("FRAMES").ok().and_then(|v| v.parse().ok()).unwrap_or(i64::MAX));
    let fps = seq.rate.fps();
    let mut slices = vec![];
    let report = |name: &str, zoom: f64, s: &Seen| -> (f32, f32) {
        let v = pn_vision::quality::shake(&s.path, fps);
        let steps: Vec<f32> = (1..s.path.len())
            .map(|i| {
                let d = pn_vision::geom::apply(&s.path.motion[i].m, [0.0; 2]);
                (d[0].hypot(d[1]) * 1080.0) as f32
            })
            .collect();
        println!(
            "{name:<34} zoom {zoom:.3}  shake median {:>6.2} px, 95 % {:>6.2} px, worst {:>6.2} px   motion per frame median {:>6.2} px   cover {:.3}",
            pct(v.clone(), 0.5),
            pct(v.clone(), 0.95),
            pct(v.clone(), 1.0),
            pct(steps, 0.5),
            s.cover
        );
        (pct(v.clone(), 0.5), pct(v, 0.95))
    };
    let plain = look(&app, frames, None);
    let before = report("as shot", 1.0, &plain);
    slices.push(("as_shot", plain.slice));
    let id = format!("clip:{}", clip.id);
    for (name, args) in [
        ("default", json!({})),
        ("rolling shutter left as it is", json!({"rolling_shutter": "off", "again": true})),
        ("true readout given, 22 ms", json!({"rolling_shutter": "22", "again": true})),
        ("crop up to 1.4", json!({"max_zoom": 1.4, "again": true})),
        ("perspective, crop up to 1.4", json!({"mode": "perspective", "max_zoom": 1.4, "again": true})),
        ("smooth 1 s", json!({"smooth": 1.0, "max_zoom": 1.4, "again": true})),
    ] {
        let mut a = json!({"op": "analyze", "clips": [id]});
        a.as_object_mut().unwrap().extend(args.as_object().unwrap().clone());
        // every case from the beginning
        call("stabilize", json!({"op": "remove", "clips": [id]}));
        let t = std::time::Instant::now();
        let o = call("stabilize", a);
        let took = t.elapsed();
        let x = &o["clips"][0];
        println!(
            "  {name}: measured in {took:.1?}, readout {} ms, weak {}, its own estimate {}",
            x["readout_ms"], x["weak_frames"], x["shake_px"]
        );
        let key = name.split([' ', ',']).next().unwrap().to_string();
        let s = look(&app, frames, Some(&dir.join(format!("steady_{key}.mp4"))));
        let after = report(name, x["zoom"].as_f64().unwrap(), &s);
        assert!(s.cover > 0.999, "{name}: the border shows");
        if name == "default" || name.starts_with("crop") {
            assert!(after.0 < before.0 * 0.12 && after.1 < before.1 * 0.25, "{name}: {before:?} -> {after:?}");
        }
        slices.push((
            if name == "default" {
                "default"
            } else if name.starts_with("crop") {
                "crop14"
            } else {
                "other"
            },
            s.slice,
        ));
    }
    for (name, s) in &slices {
        let w = s.len();
        let px: Vec<[f32; 4]> = (0..H as usize).flat_map(|y| s.iter().map(move |c| [c[y], c[y], c[y], 1.0])).collect();
        let img = pn_media::Image { w: w as u32, h: H, px, color_space: "rec709".into() };
        std::fs::write(dir.join(format!("slice_{name}.png")), pn_media::encode_image(&img, pn_media::ImageFormat::Png8, 1.0).unwrap())
            .unwrap();
    }
}
