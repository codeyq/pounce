//! Titles and subtitles that an earlier version stored look as they did. `stored/titles-dev.pounce` was saved by the dev build 1be05e9 (2026-11-26),
//! before the parameters of this version; `stored/*.png` are what that build rendered from it, two seconds into every title. The pictures belong to the
//! fonts of one macOS: elsewhere only that the file opens is tested. POUNCE_STORED=<dir> compares with other pictures of the same names.
mod common;
use common::*;
use pn_base::*;
use pn_gpu::*;
use pn_media::Image;
use pn_model::*;
use pn_render::titles::{self, TitleBounds};
use pn_render::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/stored");
/// The system the pictures were rendered on.
const SYSTEM: &str = include_str!("stored/system.txt");

fn system() -> String {
    let o = std::process::Command::new("/usr/bin/sw_vers").arg("-buildVersion").output().unwrap();
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}
fn project() -> Arc<Project> {
    Arc::new(
        pn_model::serialize::project_from_str(&std::fs::read_to_string(Path::new(DIR).join("titles-dev.pounce")).unwrap(), None).unwrap(),
    )
}
fn gray(p: [f32; 4]) -> f32 {
    (p[0] + p[1] + p[2]) / 3.0
}
fn render(p: &Arc<Project>, s: &Arc<Sequence>, t: Time) -> Image {
    let plan = Plan::build(p, s, t, &RenderOpts::new(s.width, s.height));
    let x = render_plan(&plan, &|_: &Need| None);
    Image { w: s.width, h: s.height, px: x.px, color_space: "srgb".into() }
}
/// Middle of what a part of a picture has beside its ground.
fn middle(i: &Image, ground: f32, r: [f32; 4]) -> Option<([f64; 2], f64)> {
    let (x0, y0) = ((r[0].floor().max(0.0)) as usize, (r[1].floor().max(0.0)) as usize);
    let (x1, y1) = ((r[2].ceil().min(i.w as f32)) as usize, (r[3].ceil().min(i.h as f32)) as usize);
    let (mut s, mut n) = ([0.0f64; 2], 0.0f64);
    for y in y0..y1 {
        for x in x0..x1 {
            let k = (gray(i.px[y * i.w as usize + x]) - ground).abs() as f64;
            if k > 0.01 {
                (s[0], s[1], n) = (s[0] + k * x as f64, s[1] + k * y as f64, n + k)
            }
        }
    }
    (n > 3.0).then(|| ([s[0] / n, s[1] / n], n))
}
/// Every letter: the part of the picture it stands in.
fn letters(b: &TitleBounds) -> Vec<[f32; 4]> {
    let one = |l: &titles::LineBounds| -> Vec<[f32; 4]> {
        l.carets
            .windows(2)
            .filter(|c| (c[0].1 - c[1].1).abs() > 2.0)
            .map(|c| {
                let (a, z) = (c[0].1.min(c[1].1), c[0].1.max(c[1].1));
                [a, l.rect.y, z, l.rect.b()]
            })
            .collect()
    };
    b.lines.iter().flat_map(one).collect()
}

#[test]
fn stored_titles_look_as_they_did() {
    let p = project();
    assert!(p.foreign.notes.is_empty(), "{:?}", p.foreign.notes);
    let dir = std::env::var_os("POUNCE_STORED").map_or(PathBuf::from(DIR), PathBuf::from);
    if system() != SYSTEM.trim() {
        eprintln!("pictures of {}, this is {}: not compared", SYSTEM.trim(), system());
        return;
    }
    let mut bad = vec![];
    let mut seen = 0;
    let (mut most, mut largest, mut far) = ((0.0f64, String::new()), (0.0f32, String::new()), (0.0f64, String::new()));
    for s in p.sequences.values() {
        for c in s.video[1].clips.iter() {
            let i = ((c.start.secs() / 4.0).round()) as usize;
            let name = format!("{}-{i:02}", s.name);
            let f = dir.join(format!("{name}.png"));
            if !f.exists() {
                continue;
            }
            seen += 1;
            let was = pn_media::load_image(&f).unwrap();
            let now = render(&p, s, c.start + Time::SECOND * 2);
            assert_eq!((was.w, was.h), (now.w, now.h), "{name}");
            // the solid ground in a corner
            let ground = gray(was.px[0]);
            let (mut sum, mut ink, mut top) = (0.0f64, 0.0f64, 0.0f32);
            for (a, b) in was.px.iter().zip(&now.px) {
                let d = (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max);
                top = top.max(d);
                // the pictures have 8 bits: a ground between two of them is no difference
                if d > 2.0 / 255.0 {
                    sum += d as f64
                }
                let k = (gray(*a) - ground).abs();
                ink += if k > 2.0 / 255.0 { k as f64 } else { 0.0 };
            }
            let share = sum / ink.max(1.0);
            // how much ink there is in every letter (and how bright): edges weigh little in it, a weight or an opacity much
            let weight = |i: &Image, r: &[f32; 4]| {
                let (x0, y0) = ((r[0].floor().max(0.0)) as usize, (r[1].floor().max(0.0)) as usize);
                let (x1, y1) = ((r[2].ceil().min(i.w as f32)) as usize, (r[3].ceil().min(i.h as f32)) as usize);
                (y0..y1)
                    .flat_map(|y| (x0..x1).map(move |x| (x, y)))
                    .map(|(x, y)| (gray(i.px[y * i.w as usize + x]) - ground) as f64)
                    .sum::<f64>()
            };
            // where the letters are: titles at rest, letter by letter; subtitles too
            let t = c.start + Time::SECOND * 2;
            let mut off = 0.0f64;
            let boxes: Vec<[f32; 4]> = [Some(c), s.subs[0].clips.iter().find(|x| x.contains(t))]
                .into_iter()
                .flatten()
                .filter(|x| x.gen_params.value(schemas::title(), "roll", Time::ZERO)[0] < 0.5)
                .flat_map(|x| letters(&titles::measure(s, x, t, s.width, s.height)))
                .collect();
            // line by line of the title; a stroke that is darker than the ground weighs against the letters in it
            let plain = ["stroke_width", "box", "roll"].iter().all(|n| c.gen_params.value(schemas::title(), n, Time::ZERO)[0] < 0.5);
            let lines = if plain { titles::measure(s, c, t, s.width, s.height).lines } else { vec![] };
            let heavy = lines
                .iter()
                .map(|l| [l.rect.x - 2.0, l.rect.y, l.rect.r() + 2.0, l.rect.b()])
                .map(|r| (weight(&was, &r), weight(&now, &r)))
                .filter(|(a, _)| a.abs() > 20.0)
                .map(|(a, b)| (b / a - 1.0).abs())
                .fold(0.0, f64::max);
            for r in &boxes {
                if let (Some(a), Some(b)) = (middle(&was, ground, *r), middle(&now, ground, *r)) {
                    off = off.max((a.0[0] - b.0[0]).hypot(a.0[1] - b.0[1]));
                }
            }
            if let Some(d) = std::env::var_os("POUNCE_SHEETS") {
                let d = PathBuf::from(d).join("stored");
                std::fs::create_dir_all(&d).unwrap();
                // as it was, as it is, four times what is between them
                let w = was.w as usize;
                let px = (0..was.px.len() * 3)
                    .map(|i| {
                        let (x, y) = (i % (3 * w), i / (3 * w));
                        let at = |p: &Image| p.px[y * w + x % w];
                        match x / w {
                            0 => at(&was),
                            1 => at(&now),
                            _ => std::array::from_fn(|k| if k == 3 { 1.0 } else { 0.5 + 4.0 * (at(&now)[k] - at(&was)[k]) }),
                        }
                    })
                    .collect();
                let sheet = Image { w: was.w * 3, h: was.h, px, color_space: "srgb".into() };
                pn_media::save_image(&d.join(format!("{name}.png")), &sheet, pn_media::ImageFormat::Png8, 1.0).unwrap();
            }
            // which of the two is nearer to the picture eight times as large, averaged
            let ask = std::env::var_os("POUNCE_STORED").is_some();
            let truth = if !ask {
                Image { w: now.w, h: now.h, px: now.px.clone(), color_space: "srgb".into() }
            } else {
                let k = 8;
                let plan = Plan::build(&p, s, t, &RenderOpts::new(s.width * k, s.height * k));
                let x = render_plan(&plan, &|_: &Need| None);
                let (w, h, k) = (s.width as usize, s.height as usize, k as usize);
                let px = (0..w * h)
                    .map(|i| {
                        let mut c = [0.0f32; 4];
                        for j in 0..k * k {
                            let q = x.px[((i / w) * k + j / k) * w * k + (i % w) * k + j % k];
                            (0..4).for_each(|n| c[n] += q[n] / (k * k) as f32);
                        }
                        c
                    })
                    .collect();
                Image { w: s.width, h: s.height, px, color_space: "srgb".into() }
            };
            let against = |a: &Image| {
                let d = |x: &[f32; 4], y: &[f32; 4]| (0..3).map(|k| (x[k] - y[k]).abs()).fold(0.0, f32::max);
                let off = boxes.iter().filter_map(|r| Some((middle(a, ground, *r)?, middle(&truth, ground, *r)?)));
                let off = off.map(|(a, b)| (a.0[0] - b.0[0]).hypot(a.0[1] - b.0[1])).fold(0.0, f64::max);
                let v = a.px.iter().zip(&truth.px).map(|(x, y)| d(x, y));
                (v.clone().sum::<f32>() as f64 / ink, v.fold(0.0, f32::max) * 255.0, off)
            };
            let (dev, own) = (against(&was), against(&now));
            if ask {
                println!(
                    "   from the truth: as it was {:.4} {:5.1} {:.3} px, as it is {:.4} {:5.1} {:.3} px",
                    dev.0, dev.1, dev.2, own.0, own.1, own.2
                );
            }
            let line = format!(
                "{name} {:28} share {share:.4}, largest {:5.1} of 255, letters off by {off:.3} px, ink by {:.2} %",
                c.name,
                top * 255.0,
                heavy * 100.0
            );
            println!("{line}");
            if share > most.0 {
                most = (share, name.clone())
            }
            if top > largest.0 {
                largest = (top, name.clone())
            }
            if off > far.0 {
                far = (off, name.clone())
            }
            // Nothing is elsewhere and no line is heavier; edges are drawn from the outlines themselves now. What that makes: of the 75 pictures at most
            // 0.0716 of the ink, 68.1 of 255 in one pixel, 0.290 px of one letter and 1.68 % of the ink of a line, and the earlier ones are as far from
            // the pictures eight times as large (0.0810, 74.6, 0.291; without the emoji). A line that breaks elsewhere or is centred otherwise is ten
            // times as much.
            if share > 0.08 || top * 255.0 > 70.0 || off > 0.3 || heavy > 0.02 {
                bad.push(line)
            }
        }
    }
    println!(
        "{seen} pictures; share at most {:.4} ({}), step {:.1} ({}), letters {:.3} px ({})",
        most.0,
        most.1,
        largest.0 * 255.0,
        largest.1,
        far.0,
        far.1
    );
    assert!(seen > 0 && bad.is_empty(), "{}", bad.join("\n"));
}
