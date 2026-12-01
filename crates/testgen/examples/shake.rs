//! Hand-held footage that is hard to steady: a walk with strong shake, a rolling shutter and things at every distance.
//! `cargo run --release -p pn-testgen --example shake -- <out.mp4> [--scene forest_path] [--secs 10] [--fps 25] [--size 1920x1080] [--spp 6] [--readout 22]`
//! Encoded in software. Writes the true rotation of the camera beside the clip (`.json`).
use pn_base::*;
use pn_gpu::{autorelease, fmt, gpu};
use pn_testgen::engine::*;
use pn_testgen::math::wobble;
use pn_testgen::scenes;
use std::io::Write;
use std::process::{Command, Stdio};

/// What a hand does to a camera on top of where it is meant to look: degrees and metres.
fn shaken(p: Pose, t: f32, seed: u32) -> Pose {
    let w = |k: u32, f: f32| wobble(t * f + k as f32 * 41.3, seed.wrapping_add(k * 7919));
    // a step every half second jolts the camera down
    let step = (t * 1.95).fract();
    let jolt = (-step * 9.0).exp() * (step * 26.0).sin();
    p.shift(0.035 * w(6, 1.7), 0.03 * w(7, 2.1) + 0.012 * jolt, 0.0).rotate(
        1.3 * w(0, 1.9) + 0.45 * w(1, 5.6) + 0.14 * w(2, 13.0),
        1.0 * w(3, 2.2) + 0.40 * w(4, 6.3) + 0.15 * w(5, 14.0) + 0.45 * jolt,
        0.9 * w(8, 1.6) + 0.35 * w(9, 5.1),
    )
}
fn main() -> Result<()> {
    log_stderr_level(1);
    let mut pos = vec![];
    let mut opt = std::collections::BTreeMap::new();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.strip_prefix("--") {
            Some(k) => {
                opt.insert(k.to_string(), it.next().unwrap_or_default());
            }
            None => pos.push(a),
        }
    }
    let num = |k: &str, d: f32| opt.get(k).and_then(|v| v.parse().ok()).unwrap_or(d);
    let out = pos.first().context("usage: shake <out.mp4>")?;
    let scene = opt.get("scene").map_or("forest_path", |s| s.as_str());
    let (w, h) = opt
        .get("size")
        .and_then(|s| s.split_once('x'))
        .and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))
        .unwrap_or((1920u32, 1080u32));
    let (fps, secs, readout, seed) = (num("fps", 25.0), num("secs", 10.0), num("readout", 22.0) * 1e-3, num("seed", 1.0) as u32);
    let info = scenes::find(scene)?;
    let g = Gfx::new(num("duty", 0.9))?;
    let mut sc = scenes::make(scene, seed)?;
    sc.prepare(&g)?;
    let o = RenderOpts { w, h, spp: num("spp", 6.0) as u32, dur: secs, shutter: num("shutter", 1.0 / 250.0), seed, ..Default::default() };
    let lens = LensOpts { gain: 2f32.powf(info.gain_ev), vignette: info.vignette, bloom: info.bloom, wb: info.wb, ca: 0.3 };
    let mut ff = Command::new("ffmpeg")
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
            &format!("{w}x{h}"),
            "-r",
            &fps.to_string(),
            "-i",
            "-",
        ])
        .args(["-c:v", "libx264", "-preset", "ultrafast", "-crf", "14", "-threads", "4", "-pix_fmt", "yuv420p"])
        .args([
            "-vf",
            "scale=out_color_matrix=bt709:out_range=tv",
            "-colorspace",
            "bt709",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            out,
        ])
        .stdin(Stdio::piped())
        .spawn()
        .context("ffmpeg")?;
    let mut pipe = ff.stdin.take().context("no pipe")?;
    let frames = (secs * fps).round() as i64;
    let mut truth = vec![];
    const ROWS: u32 = 4;
    for n in 0..frames {
        let t = n as f32 / fps;
        let tex = autorelease(|| -> Result<_> {
            let f = sc.frame(&g, t, &o)?;
            let lib = g.lib(sc.shaders(), &["integrator"])?;
            let pso = gpu().compute_pipeline(&lib, "render", &[])?;
            let tex = g.tex(w, h, fmt::RGBA16F);
            let pose = |t: f32| shaken(sc.pose(t, secs), t, seed);
            // the middle row is exposed at the time of the frame
            let at = |y: u32| t + readout * ((y as f32 + ROWS as f32 * 0.5) / h as f32 - 0.5);
            let mut y = 0;
            while y < h {
                let mut cmd = g.q.cmd("shake");
                for _ in 0..16 {
                    if y >= h {
                        break;
                    }
                    let mut u = uniforms(&pose, at(y), &o, &f.params)?;
                    u.tile = [0, y, o.spp, hash64(&n.to_le_bytes(), seed as u64) as u32];
                    cmd.compute("rows", |e| {
                        e.pipeline(&pso);
                        e.tex(0, &tex);
                        e.data(0, &[u]);
                        f.tex.iter().enumerate().for_each(|(i, t)| e.tex(1 + i, t));
                        f.buf.iter().enumerate().for_each(|(i, b)| e.buf(1 + i, b));
                        e.dispatch(w as usize, ROWS.min(h - y) as usize);
                    });
                    y += ROWS;
                }
                cmd.commit().wait()?;
            }
            let p = pose(t);
            truth.push(serde_json::json!({"pos": p.pos, "fwd": p.fwd, "up": p.up, "focal": p.focal}));
            g.lens(&tex, &lens)
        })?;
        let (_, _, rgb) = tonemap(&g.read(&tex)?, w, h, w, num("ev", 0.0));
        let bytes: Vec<u8> = rgb.into_iter().flatten().collect();
        pipe.write_all(&bytes)?;
        if n % 10 == 0 {
            eprintln!("{n}/{frames}");
        }
    }
    drop(pipe);
    ensure!(ff.wait()?.success(), "ffmpeg failed");
    std::fs::write(
        format!("{out}.json"),
        serde_json::to_vec(&serde_json::json!({"fps": fps, "readout_ms": readout * 1e3, "poses": truth}))?,
    )?;
    println!("{out}");
    Ok(())
}
