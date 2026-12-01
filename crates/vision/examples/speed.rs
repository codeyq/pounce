//! Throughput on a real clip: `cargo run --release -p pn-vision --example speed -- <clip> [frames] [only stages whose name contains this]`
use pn_media::{OpenOptions, cache, open_video};
use pn_vision::camera::{CameraOptions, Readout};
use pn_vision::cloud::*;
use pn_vision::frames::*;
use pn_vision::geom::Region;
use pn_vision::point::PointOptions;
use pn_vision::track::{Dof, Status};
use std::path::Path;
use std::time::Instant;

fn main() -> pn_base::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let Some(f) = a.first() else {
        eprintln!("usage: speed <clip> [frames] [stage]");
        std::process::exit(2)
    };
    let src = open_video(Path::new(f), 0, OpenOptions::default())?;
    let n = a.get(1).and_then(|v| v.parse().ok()).unwrap_or(240).min(src.frame_count());
    let (w, h) = display_size(src.as_ref());
    println!(
        "{} {w}x{h} {} fps, {n} frames, {} logical cores",
        Path::new(f).file_name().unwrap_or_default().to_string_lossy(),
        src.info().rate,
        std::thread::available_parallelism()?
    );
    let report = |name: &str, from: Instant, frames: i64, note: String| {
        println!(
            "{name:<34} {:>7.1} fps  {:>6.2} ms/frame  {note}",
            frames as f64 / from.elapsed().as_secs_f64(),
            from.elapsed().as_secs_f64() * 1e3 / frames as f64
        )
    };
    let only = a.get(2).cloned().unwrap_or_default();
    let on = |name: &str| name.contains(only.as_str());
    // shaders compile once
    grab(&src, 0, &Want::luma(1920, 5))?;
    for size in [1920u32, 1280] {
        if !on("frames") {
            continue;
        }
        cache::clear();
        let t = Instant::now();
        read(&src, Order::new(0, n - 1), &Want::luma(size, 5), &Ctl::NONE, |_| Ok(true))?;
        report(&format!("frames, luma pyramid {size}"), t, n, String::new());
    }
    if on("frames") {
        cache::clear();
        let t = Instant::now();
        read(&src, Order::new(n - 1, 0), &Want::luma(1920, 5), &Ctl::NONE, |_| Ok(true))?;
        report("frames, reverse, 1920", t, n, String::new());
    }
    for (name, dof, size) in [
        ("region, similarity, 1920", Dof::SIMILARITY, 1920),
        ("region, perspective, 1920", Dof::PERSPECTIVE, 1920),
        ("region, perspective, full size", Dof::PERSPECTIVE, 3840),
    ] {
        if !on(name) {
            continue;
        }
        cache::clear();
        let region = Region::Ellipse { center: [0.5, 0.5], size: [0.18, 0.22], rotation: 0.0 };
        let t = Instant::now();
        match track_region(&src, &region, 0, 0, n - 1, &TrackOptions { dof, size, ..Default::default() }, &Ctl::NONE, |_, _| true) {
            Ok(r) => {
                let lost = r.samples.iter().filter(|s| s.status == Status::Lost).count();
                let conf = r.samples.iter().map(|s| s.confidence).sum::<f32>() / r.samples.len() as f32;
                report(name, t, n, format!("lost {lost}, mean confidence {conf:.2}"));
            }
            Err(e) => println!("{name}: {e:#}"),
        }
    }
    if on("points") {
        cache::clear();
        let t = Instant::now();
        match track_points(
            &src,
            &[[0.5, 0.5], [0.4, 0.45], [0.6, 0.55], [0.45, 0.6]],
            0,
            0,
            n - 1,
            1920,
            &PointOptions::default(),
            &Ctl::NONE,
            |_, _| true,
        ) {
            Ok(r) => report(
                "4 points, 1920",
                t,
                n,
                format!("lost {}", r.iter().flat_map(|t| &t.samples).filter(|s| s.status == Status::Lost).count()),
            ),
            Err(e) => println!("points: {e:#}"),
        }
    }
    for (name, o) in [
        ("camera motion, 1280", CameraOptions::default()),
        ("camera motion + rolling shutter", CameraOptions { readout: Readout::Measure, ..Default::default() }),
        ("camera motion + depth", CameraOptions { depth: true, ..Default::default() }),
    ] {
        if !on(name) {
            continue;
        }
        cache::clear();
        let t = Instant::now();
        let p = pn_vision::camera::analyze(&src, 0, n - 1, &o, &Ctl::NONE)?;
        let mean = p.motion.iter().map(|m| m.confidence).sum::<f32>() / p.len() as f32;
        report(name, t, n, format!("{} shots, readout {:.2}, mean confidence {mean:.2}", p.shots().len(), p.readout));
    }
    Ok(())
}
