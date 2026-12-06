//! Faces and objects of photographs that others took and outlined (Open Images V7: photographs CC BY 2.0, boxes and outlines CC BY 4.0; . They are not in the
//! repository: `PN_REAL_IMAGES`, else target/scratch/real/oi of this tree; what is not there is said.
mod common;
use common::Reel;
use pn_color::space;
use pn_vision::apple;
use pn_vision::frames::*;
use pn_vision::geom::Box2;
use pn_vision::mask::*;
use std::path::{Path, PathBuf};

fn folder() -> PathBuf {
    std::env::var_os("PN_REAL_IMAGES").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/real/oi"))
}
fn list(name: &str) -> Vec<(String, String)> {
    let t = std::fs::read_to_string(folder().join(name)).unwrap_or_default();
    t.lines().filter_map(|l| l.split_once('\t')).map(|(a, b)| (a.to_string(), b.to_string())).collect()
}
/// A picture, at most 1024 pixels a side, as bytes of so many a pixel.
fn pixels(p: &Path, format: &str, size: Option<(u32, u32)>) -> Option<(u32, u32, Vec<u8>)> {
    let probe = std::process::Command::new("ffprobe").args(["-v", "error", "-show_entries", "stream=width,height", "-of", "csv=p=0"]).arg(p).output().ok()?;
    let t = String::from_utf8_lossy(&probe.stdout).trim().to_string();
    let (w, h) = t.split_once(',')?;
    let (w, h) = size.unwrap_or((w.parse().ok()?, h.trim_end_matches(',').parse().ok()?));
    let o = std::process::Command::new("ffmpeg").args(["-timelimit", "60", "-v", "error", "-noautorotate", "-i"]).arg(p).args(["-vf", &format!("scale={w}:{h}:flags=area"), "-frames:v", "1", "-pix_fmt", format, "-f", "rawvideo", "-"]).output().ok()?;
    let n = if format == "gray" { 1 } else { 3 };
    (o.stdout.len() == (w * h) as usize * n).then_some((w, h, o.stdout))
}
/// Faces of photographs of all kinds: average precision where a box has to lie on the one that a person drew by half of both at least.
#[test]
fn faces_in_photographs() {
    let l = list("faces.txt");
    if l.is_empty() {
        return pn_base::skips::missing("photographs with faces (Open Images)");
    }
    let mut seen = vec![];
    for (id, boxes) in &l {
        let Some((w, h, px)) = pixels(&folder().join(format!("img/{id}.jpg")), "rgb24", None) else { continue };
        let truth: Vec<Box2> = boxes.split(' ').map(|b| { let v: Vec<f32> = b.split(',').map(|v| v.parse().unwrap()).collect(); Box2::new(v[0], v[1], v[2] - v[0], v[3] - v[1]) }).collect();
        let mut f = apple::faces(&Picture::from_rgb(w, h, &px), false, false).unwrap();
        f.sort_by(|a, b| b.confidence.total_cmp(&a.confidence));
        seen.push((truth, f));
    }
    let there: usize = seen.iter().map(|s| s.0.len()).sum();
    // (the system's box goes from the brows to the chin, that of people from the hair to the chin: how much they share at the least)
    let ap = |least: f32| {
        let mut found: Vec<(f32, bool)> = vec![];
        for (truth, f) in &seen {
            let mut free = vec![true; truth.len()];
            for f in f {
                let best = (0..truth.len()).filter(|i| free[*i]).map(|i| (f.bounds.iou(&truth[i]), i)).max_by(|a, b| a.0.total_cmp(&b.0)).filter(|b| b.0 >= least);
                best.iter().for_each(|b| free[b.1] = false);
                found.push((f.confidence, best.is_some()));
            }
        }
        found.sort_by(|a, b| b.0.total_cmp(&a.0));
        // the area below precision over recall, each precision the best one from there on
        let mut hit = 0;
        let curve: Vec<(f64, f64)> = found.iter().enumerate().map(|(i, f)| { hit += f.1 as usize; (hit as f64 / there as f64, hit as f64 / (i + 1) as f64) }).collect();
        let (mut ap, mut from) = (0., 0.);
        for (i, (r, _)) in curve.iter().enumerate() {
            ap += (r - from) * curve[i..].iter().map(|c| c.1).fold(0., f64::max);
            from = *r;
        }
        println!("overlap {least}: {hit} of {there} faces found, {} found that nobody drew; average precision {ap:.3}", found.len() - hit);
        ap
    };
    let (half, less) = (ap(0.5), ap(0.3));
    println!("{} photographs", seen.len());
    assert!(seen.len() >= 100 && less >= 0.85 && half >= 0.7, "{half:.3} {less:.3}");
}
/// The innermost place of an outline: where somebody would press.
fn inside(w: usize, h: usize, m: &[bool]) -> [f32; 2] {
    let mut d = vec![0u32; w * h];
    let at = |d: &[u32], x: i64, y: i64| if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 { 0 } else { d[y as usize * w + x as usize] };
    for i in 0..w * h {
        let (x, y) = ((i % w) as i64, (i / w) as i64);
        d[i] = if m[i] { 1 + at(&d, x - 1, y).min(at(&d, x, y - 1)).min(at(&d, x - 1, y - 1)) } else { 0 };
    }
    for i in (0..w * h).rev() {
        let (x, y) = ((i % w) as i64, (i / w) as i64);
        d[i] = d[i].min(1 + at(&d, x + 1, y).min(at(&d, x, y + 1)).min(at(&d, x + 1, y + 1)));
    }
    let i = (0..w * h).max_by_key(|i| d[*i]).unwrap();
    [(i % w) as f32 / w as f32, (i / w) as f32 / h as f32]
}
/// Things that somebody presses on, and what a person outlined there.
#[test]
fn objects_in_photographs() {
    let l = list("masks.txt");
    if l.is_empty() {
        return pn_base::skips::missing("photographs with outlines (Open Images)");
    }
    let mut all: Vec<(f32, String, String)> = vec![];
    for (id, what) in &l {
        let Some((w, h, px)) = pixels(&folder().join(format!("img/{id}.jpg")), "rgb24", None) else { continue };
        let Some((_, _, m)) = pixels(&folder().join(format!("mask/{id}.png")), "gray", Some((w, h))) else { continue };
        let truth = Mask { w, h, v: m.clone() };
        let at = inside(w as usize, h as usize, &m.iter().map(|v| *v > 127).collect::<Vec<_>>());
        let src = Reel::bgra(w, h, 1, move |_, x, y| { let o = (y * w as usize + x) * 3; [px[o], px[o + 1], px[o + 2]] }).shared();
        // as the window does: what is pressed on says what it is (a person, a thing), and is outlined so
        let mut best = (0., "nothing");
        if let Some(subject) = subject_at(&src, 0, View::Display(space("srgb")), w.max(h), at).unwrap() {
            let of = if subject == Subject::EachPerson { pn_model::OutlineOf::EachPerson } else { pn_model::OutlineOf::Objects };
            let o = pn_model::Outline { of, at: Some(at), frame: 0, first: 0, last: 0, size: w.max(h), ..Default::default() };
            if let Some(m) = make(&src, all.len() as u64 + 1, 0, View::Display(space("srgb")), &o, &Ctl::NONE).ok().and_then(|t| t.get(0)) {
                let own = Mask { w, h, v: (0..w * h).map(|i| (m.at([((i % w) as f32 + 0.5) / w as f32, ((i / w) as f32 + 0.5) / h as f32]) * 255.) as u8).collect() };
                best = (own.iou(&truth), if of == pn_model::OutlineOf::Objects { "thing" } else { "person" });
            }
        }
        all.push((best.0, what.clone(), format!("{id} ({})", best.1)));
    }
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mean = all.iter().map(|a| a.0).sum::<f32>() / all.len() as f32;
    println!("{} things: overlap {mean:.3} on average, {:.3} in the middle; {} of them 0.9 and more, {} below 0.5", all.len(), all[all.len() / 2].0, all.iter().filter(|a| a.0 >= 0.9).count(), all.iter().filter(|a| a.0 < 0.5).count());
    for a in &all { println!("  {:.2} {} {}", a.0, a.1, a.2) }
    assert!(all.len() >= 80 && all[all.len() / 2].0 >= 0.9 && mean >= 0.82, "{mean:.3}");
}
