//! title-presets: "each preset golden at 16:9 and 9:16". What every preset looks like while it stands, in both shapes, against pictures of it; they
//! belong to the fonts of one macOS (`stored/system.txt`). POUNCE_WRITE=1 writes them, and then somebody looks at them. The seven that the definition
//! names are there by name.
use pn_base::*;
use pn_color::space;
use pn_gpu::gpu;
use pn_media::Image;
use pn_model::ParamSet;
use pn_model::schemas::TITLE_PRESETS;
use pn_render::titles::{self, Encoding, Request};
use pn_render::*;

const DUR: f64 = 4.0;
/// Pixels of a picture: rendered four times as large.
const SHAPES: [(&str, usize, usize); 2] = [("16x9", 160, 90), ("9x16", 90, 160)];
const COLS: usize = 8;
const K: usize = 4;
fn title(id: &str, w: usize, h: usize, tau: f64) -> Image {
    let p: ParamSet = titles::preset_for(id, w as u32, h as u32).unwrap_or_else(|| panic!("no preset '{id}'"));
    let (rw, rh) = ((w * K) as u32, (h * K) as u32);
    let enc = Encoding::new(space("rec709"), 203.0, 100.0);
    let t = titles::render_framed(&gpu().main, &Request { params: &p, t: Time::from_secs(tau), tau, dur: DUR, w: rw, h: rh, enc }, &[], Time::from_secs(tau), 0.04).unwrap();
    read_image(&gpu().main, &t, "rec709").unwrap()
}
/// Over mid grey, 8 bit, at its stored size.
fn small(i: &Image, w: usize, h: usize) -> Vec<[u8; 3]> {
    (0..w * h)
        .map(|n| {
            let (x, y) = (n % w * K, n / w * K);
            let mut s = [0.0f32; 3];
            for k in 0..K * K {
                let p = i.px[(y + k / K) * i.w as usize + x + k % K];
                (0..3).for_each(|c| s[c] += (p[c] + 0.4 * (1.0 - p[3])).clamp(0.0, 1.0));
            }
            s.map(|v| (v / (K * K) as f32 * 255.0).round() as u8)
        })
        .collect()
}
fn system() -> String {
    String::from_utf8_lossy(&std::process::Command::new("/usr/bin/sw_vers").arg("-buildVersion").output().unwrap().stdout).trim().to_string()
}
#[test]
fn every_preset_is_as_stored_in_both_shapes() {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/stored"));
    let write = std::env::var_os("POUNCE_WRITE").is_some();
    // what is named in the definition, by name: it is there, and it is told apart from all others
    for id in ["lower_third", "location", "quote", "boxed", "cinematic", "credits"] {
        assert!(TITLE_PRESETS.iter().any(|p| p.id == id), "the preset '{id}' is gone");
    }
    assert!(TITLE_PRESETS.iter().any(|p| p.id == "social_caption"), "social captions");
    let compare = write || include_str!("stored/system.txt").trim() == system();
    for (name, w, h) in SHAPES {
        let file = dir.join(format!("title-presets-{name}.png"));
        let shots: Vec<Vec<[u8; 3]>> = TITLE_PRESETS.iter().map(|p| small(&title(p.id, w, h, DUR * 0.5), w, h)).collect();
        // every one is seen, and is none of the others (two may look alike that differ in how they come in)
        for (p, s) in TITLE_PRESETS.iter().zip(&shots) {
            let ink = s.iter().filter(|c| c.iter().any(|v| v.abs_diff(102) > 24)).count();
            assert!(ink > 12, "{} at {name}: {ink} pixels of it", p.id);
        }
        let (cw, ch) = (COLS * w, TITLE_PRESETS.len().div_ceil(COLS) * h);
        let place = |i: usize, n: usize| (i / COLS * h + n / w) * cw + i % COLS * w + n % w;
        if write {
            let mut px = vec![[0.0, 0.0, 0.0, 1.0f32]; cw * ch];
            for (i, s) in shots.iter().enumerate() {
                for (n, c) in s.iter().enumerate() {
                    px[place(i, n)] = [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0]
                }
            }
            pn_media::save_image(&file, &Image { w: cw as u32, h: ch as u32, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
            continue;
        }
        if !compare {
            eprintln!("pictures of another macOS, not compared");
            continue;
        }
        let was = pn_media::load_image(&file).unwrap_or_else(|e| panic!("{}: {e:#}", file.display()));
        assert_eq!((was.w as usize, was.h as usize), (cw, ch), "presets came or went: look at them, and POUNCE_WRITE=1");
        for (i, (p, s)) in TITLE_PRESETS.iter().zip(&shots).enumerate() {
            let d = s.iter().enumerate().map(|(n, c)| (0..3).map(|k| (c[k] as f32 - was.px[place(i, n)][k] * 255.0).abs().round() as i32).max().unwrap()).max().unwrap();
            assert!(d <= 2, "{} at {name}: {d} of 255 from what is stored", p.id);
        }
    }
}
/// "Boxed": a line on a box of its colour, so large as the text and its edge.
#[test]
fn the_boxed_preset_has_a_box() {
    for (_, w, h) in SHAPES {
        let i = title("boxed", w, h, DUR * 0.5);
        let at = |x: usize, y: usize| i.px[y * i.w as usize + x];
        // the box: opaque pixels of its colour; the text in it: dark opaque ones
        let (mut x0, mut x1, mut y0, mut y1, mut full, mut ink) = (usize::MAX, 0, usize::MAX, 0, 0usize, 0usize);
        let hue = |p: [f32; 4]| p[3] > 0.98 && p[0] > p[1] + 0.1 && p[1] > p[2] + 0.1;
        for y in 0..i.h as usize {
            for x in 0..i.w as usize {
                let p = at(x, y);
                if hue(p) {
                    full += 1;
                    (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
                } else if p[3] > 0.98 && p[0] < 0.3 {
                    ink += 1;
                }
            }
        }
        let area = (x1 + 1 - x0) * (y1 + 1 - y0);
        assert!(full > 200 && ink > 40, "{full} {ink}");
        assert!((full + ink) as f32 > 0.9 * area as f32, "a box: {full} and {ink} of {area}");
        let p = at(x0 + 3, (y0 + y1) / 2);
        assert!(p[0] > 0.9 && (p[1] / p[0] - 0.62).abs() < 0.15, "its colour: {p:?}");
    }
}
