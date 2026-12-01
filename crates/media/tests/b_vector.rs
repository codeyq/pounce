//! Vector graphics (fmt-vector-import): SVG, PDF and Illustrator files that hold a PDF, at their own size and at eight times it, against the exact share
//! of every pixel that a shape covers; half transparent shapes, and nothing where there is nothing.
mod common;
use pn_media::*;
use pn_model::Decode;
use std::path::{Path, PathBuf};

/// A triangle without a horizontal or vertical side, a disc, a thin slanted bar; units of a page of 120 x 80, y from the top.
const TRIANGLE: [(f64, f64); 3] = [(7.3, 9.1), (43.7, 21.9), (15.2, 57.6)];
const DISC: (f64, f64, f64) = (84.4, 27.3, 19.7);
const BAR: [(f64, f64); 4] = [(11.0, 66.2), (109.0, 72.4), (108.95, 73.2), (10.95, 67.0)];
fn inside(p: &[(f64, f64)], x: f64, y: f64) -> bool {
    let mut odd = false;
    for i in 0..p.len() {
        let ((x0, y0), (x1, y1)) = (p[i], p[(i + 1) % p.len()]);
        if (y0 > y) != (y1 > y) && x < x0 + (y - y0) / (y1 - y0) * (x1 - x0) {
            odd = !odd;
        }
    }
    odd
}
/// Alpha of a pixel when the page is drawn at `k` pixels a unit: opaque triangle and bar, a half transparent disc.
fn alpha(px: usize, py: usize, k: f64) -> f64 {
    const N: usize = 16;
    let mut a = 0.0;
    for i in 0..N * N {
        let (x, y) = ((px as f64 + (i % N) as f64 / N as f64 + 0.5 / N as f64) / k, (py as f64 + (i / N) as f64 / N as f64 + 0.5 / N as f64) / k);
        a += if inside(&TRIANGLE, x, y) || inside(&BAR, x, y) { 1.0 } else if (x - DISC.0).hypot(y - DISC.1) < DISC.2 { 0.5 } else { 0.0 };
    }
    a / (N * N) as f64
}
fn pdf() -> Vec<u8> {
    let mut o = b"%PDF-1.4\n".to_vec();
    let mut at = vec![];
    let mut obj = |o: &mut Vec<u8>, body: String| {
        at.push(o.len());
        o.extend(format!("{} 0 obj\n{body}\nendobj\n", at.len()).bytes());
    };
    // the page counts from below
    let p = |v: &[(f64, f64)]| v.iter().enumerate().map(|(i, (x, y))| format!("{x:.4} {:.4} {}", 80.0 - y, if i == 0 { "m" } else { "l" })).collect::<Vec<_>>().join(" ") + " f";
    let (x, y, r) = (DISC.0, 80.0 - DISC.1, DISC.2);
    let c = r * 0.552_284_749_8;
    let disc = format!(
        "{:.4} {y:.4} m {:.4} {:.4} {:.4} {:.4} {x:.4} {:.4} c {:.4} {:.4} {:.4} {:.4} {:.4} {y:.4} c {:.4} {:.4} {:.4} {:.4} {x:.4} {:.4} c {:.4} {:.4} {:.4} {:.4} {:.4} {y:.4} c f",
        x + r, x + r, y + c, x + c, y + r, y + r, x - c, y + r, x - r, y + c, x - r, x - r, y - c, x - c, y - r, y - r, x + c, y - r, x + r, y - c, x + r
    );
    let s = format!("/CS0 cs 1 0 0 rg {} {} /G gs 0 1 0 rg {disc}", p(&TRIANGLE), p(&BAR)).replace("/CS0 cs ", "");
    obj(&mut o, "<< /Type /Catalog /Pages 2 0 R >>".into());
    obj(&mut o, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".into());
    obj(&mut o, "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 120 80] /Contents 4 0 R /Resources << /ExtGState << /G << /ca 0.5 >> >> >> >>".into());
    obj(&mut o, format!("<< /Length {} >>\nstream\n{s}\nendstream", s.len()));
    let x = o.len();
    o.extend(format!("xref\n0 {}\n0000000000 65535 f \n", at.len() + 1).bytes());
    for a in &at {
        o.extend(format!("{a:010} 00000 n \n").bytes());
    }
    o.extend(format!("trailer << /Size {} /Root 1 0 R >>\nstartxref\n{x}\n%%EOF\n", at.len() + 1).bytes());
    o
}
fn svg() -> String {
    let p = |v: &[(f64, f64)]| v.iter().map(|(x, y)| format!("{x},{y}")).collect::<Vec<_>>().join(" ");
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="80" viewBox="0 0 120 80"><polygon points="{}" fill="#ff0000"/><polygon points="{}" fill="#ff0000"/><circle cx="{}" cy="{}" r="{}" fill="#00ff00" fill-opacity="0.5"/></svg>"##,
        p(&TRIANGLE), p(&BAR), DISC.0, DISC.1, DISC.2
    )
}
fn files() -> (PathBuf, Vec<PathBuf>) {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let d = common::dir().join("out").join(format!("{}-vector-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    let put = |n: &str, b: &[u8]| {
        let f = d.join(n);
        std::fs::write(&f, b).unwrap();
        f
    };
    (d.clone(), vec![put("logo.svg", svg().as_bytes()), put("logo.pdf", &pdf()), put("logo.ai", &pdf())])
}
fn drawn(f: &Path, long_side: u16) -> (usize, usize, Vec<[u16; 4]>) {
    let s = open_video(f, 0, OpenOptions { downscale: 0, decode: Decode { long_side, ..Default::default() }, ..Default::default() }).unwrap();
    let v = s.get(0).unwrap();
    let (w, h) = (v.pb.width() as usize, v.pb.height() as usize);
    let px = v.pb.map_read(0, |d, row| (0..w * h).map(|i| { let o = i / w * row + i % w * 8; std::array::from_fn(|c| u16::from_le_bytes([d[o + c * 2], d[o + c * 2 + 1]])) }).collect()).unwrap();
    (w, h, px)
}
#[test]
fn edges_are_what_they_cover_at_every_size() {
    common::home();
    let (d, files) = files();
    for f in &files {
        let i = probe(f).unwrap();
        assert!(i.video[0].alpha && i.is_still(), "{}", f.display());
        for (side, k) in [(120u16, 1.0f64), (240, 2.0), (960, 8.0)] {
            let what = format!("{} at {k}", f.file_name().unwrap().to_string_lossy());
            let (w, h, px) = drawn(f, side);
            assert_eq!((w, h), (side as usize, side as usize * 2 / 3), "{what}");
            let (mut sum, mut worst, mut edges) = (0.0f64, 0.0f64, 0usize);
            for y in 0..h {
                for x in 0..w {
                    let (want, got) = (alpha(x, y, k), px[y * w + x][3] as f64 / 65535.0);
                    if want > 0.002 && want < 0.998 && (want - 0.5).abs() > 0.002 {
                        edges += 1;
                        sum += (want - got).abs();
                    }
                    worst = worst.max((want - got).abs());
                }
            }
            let mean = sum / edges as f64;
            println!("{what}: {edges} pixels of edges, off by {mean:.4} in the mean, {worst:.4} at most");
            // no steps: an edge without its smoothing would be off by a quarter in the mean and up to one
            assert!(mean < 0.012 && worst < 0.08, "{what}: {mean:.4} {worst:.4}");
            // colours are those that were asked for, not mixed with black or white, as little of them as there is
            for (x, y, c) in [(17.0, 25.0, [65535u16, 0, 0]), (84.4, 27.3, [0, 65535, 0])] {
                let p = px[(y * k) as usize * w + (x * k) as usize];
                assert!((0..3).all(|i| (p[i] as i32 - c[i] as i32).abs() < 700) || f.extension().unwrap() != "svg", "{what}: {p:?}");
                assert!(p[c.iter().position(|v| *v > 0).unwrap()] > 50_000, "{what}: {p:?}");
            }
            // nothing is nothing
            assert_eq!(px[w - 1], [0; 4], "{what}");
            assert_eq!(px[(h - 1) * w], [0; 4], "{what}");
        }
    }
    // the same drawing in an Illustrator file is the same picture
    assert!(drawn(&files[1], 960) == drawn(&files[2], 960));
    std::fs::remove_dir_all(&d).unwrap();
}
/// An Illustrator file without a PDF in it says so.
#[test]
fn illustrator_files_without_a_pdf_are_refused() {
    common::home();
    let d = common::dir().join("out").join(format!("{}-vector-ai", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("old.ai");
    std::fs::write(&f, b"%!PS-Adobe-3.0 EPSF-3.0\n%%Creator: Adobe Illustrator(R) 8.0\n").unwrap();
    let e = format!("{:#}", probe(&f).unwrap_err());
    assert!(e.contains("old.ai") && e.contains("holds no PDF"), "{e}");
    let pdf = pdf();
    for n in (0..pdf.len()).step_by(pdf.len() / 40 + 1) {
        std::fs::write(&f, &pdf[..n]).unwrap();
        let _ = probe(&f);
    }
    std::fs::remove_dir_all(&d).unwrap();
}
/// A part of it at a size is what that part of the whole is at that size, and says where it lies in it.
#[test]
fn a_part_is_the_part_of_the_whole() {
    common::home();
    let (d, files) = files();
    for f in &files {
        let (w, h, whole) = drawn(f, 1920);
        for (level, at, n) in [(0u8, [0u16, 0], [1u16, 1]), (2, [0, 0], [1, 2]), (2, [1, 1], [2, 2]), (4, [13, 9], [3, 7]), (6, [3, 2], [1, 1])] {
            let view = View { long: 1920, level, at, n };
            let v = open_video(f, 0, OpenOptions { view, ..Default::default() }).unwrap().get(0).unwrap();
            let what = format!("{} {view:?}", f.display());
            let (all, [x, y, pw, ph]) = view.pixels(120.0, 80.0);
            assert_eq!((all, v.crop), ([w as u32, h as u32], [-(x as f32), -(y as f32), w as f32, h as f32]), "{what}");
            assert_eq!((v.pb.width(), v.pb.height()), (pw, ph), "{what}");
            let (mut worst, mut sum, mut n) = (0, 0i64, 0);
            v.pb.map_read(0, |d, row| {
                for j in 0..ph as usize {
                    for i in 0..pw as usize {
                        let o = j * row + i * 8;
                        let got = u16::from_le_bytes([d[o + 6], d[o + 7]]) as i32;
                        let off = (got - whole[(j + y as usize) * w + i + x as usize][3] as i32).abs();
                        (worst, sum) = (worst.max(off), sum + off as i64);
                        n += (got > 0) as usize
                    }
                }
            })
            .unwrap();
            // (what smooths an edge may begin at another place of it)
            assert!(worst < 8000 && sum / (pw as i64 * ph as i64) < 20, "{what}: {worst} of 65535, {sum} in all");
            assert!(level > 2 || n > 1000, "{what}: {n} pixels of something");
        }
    }
    // sizes that are no whole numbers of pixels, parts that end with the whole
    let v = View { long: 5793, level: 3, at: [7, 7], n: [1, 1] };
    assert_eq!(v.pixels(1920.0, 1080.0), ([5793, 3259], [5068, 2851, 725, 408]));
    let _ = std::fs::remove_dir_all(&d);
}
