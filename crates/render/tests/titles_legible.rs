//! Every preset can be read over any picture: measured letter by letter, in wide, tall and square frames. POUNCE_SHEETS=<dir> draws it.
use pn_base::*;
use pn_color::*;
use pn_gpu::*;
use pn_media::Image;
use pn_model::schemas::{self, TITLE_PRESETS, TitlePreset};
use pn_model::*;
use pn_render::text_ffi::{Canvas, Face};
use pn_render::titles::{self, Encoding, Request, TitleBounds};
use pn_render::*;

const SHAPES: [(&str, u32, u32); 3] = [("16x9", 1920, 1080), ("9x16", 1080, 1920), ("1x1", 1080, 1080)];

fn frame(p: &ParamSet, w: u32, h: u32) -> Image {
    let enc = Encoding::new(space("rec709"), 203.0, 100.0);
    let t = titles::render_framed(
        &gpu().main,
        &Request { params: p, t: Time::from_secs(2.0), tau: 2.0, dur: 4.0, w, h, enc },
        &[],
        Time::from_secs(2.0),
        0.04,
    )
    .unwrap();
    read_image(&gpu().main, &t, "rec709").unwrap()
}
fn set(p: &mut ParamSet, id: &str, v: [f32; 4]) {
    p.set(schemas::title(), id, v, None).unwrap()
}
/// What people may write: dense and empty characters, thin letters, figures, punctuation.
const OTHER: &str = "国鬱一，Rilg·8";
/// A preset as it stands in a timeline of this shape, whatever it does before and after. `other`: with other words, as many lines of them.
fn standing(x: &TitlePreset, w: u32, h: u32, other: bool) -> ParamSet {
    let mut gen_params = titles::preset_for(x.id, w, h).unwrap();
    if other {
        let lines = gen_params.text("text").split('\n').count();
        gen_params.set_text("text", &vec![OTHER; lines].join("\n"));
    }
    for id in ["anim_in", "anim_out", "anim_hold", "roll"] {
        set(&mut gen_params, id, [0.0; 4])
    }
    let c = std::sync::Arc::new(Clip { id: 2, kind: ClipKind::Title, dur: Time::SECOND * 4, gen_params, ..Default::default() });
    let video = vec![std::sync::Arc::new(Track { id: 1, clips: vec![c.clone()], ..Default::default() })];
    let seq = Sequence { width: w, height: h, rate: FrameRate::new(25, 1), video, ..Default::default() };
    titles::params(&seq, &c).into_owned()
}
/// Only its letters, in their places: what is filled, or the line around letters that are hollow.
fn letters(p: &ParamSet) -> ParamSet {
    let mut p = p.clone();
    let hollow = p.value(schemas::title(), "color", Time::ZERO)[3] < 0.5;
    for id in ["shadow", "glow", "inner", "bevel", "fill", "stroke2_width", "stroke3_width", "stroke_fill", "box_color", "box_stroke", "line_color"] {
        set(&mut p, id, [0.0; 4])
    }
    set(&mut p, "color", [1.0, 1.0, 1.0, if hollow { 0.0 } else { 1.0 }]);
    set(&mut p, "stroke_color", [1.0; 4]);
    if !hollow {
        set(&mut p, "stroke_width", [0.0; 4]);
    }
    p
}

// ------------------------------------------------------------------ pictures
const PICTURES: [&str; 6] = ["dark", "light", "mid", "detail and skin", "against the light", "snow"];
fn hash(x: i32, y: i32, s: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77) ^ s.wrapping_mul(0xc2b2_ae3d);
    h = (h ^ (h >> 15)).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ (h >> 12)).wrapping_mul(0x297a_2d39);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}
/// Smooth noise, 0..1.
fn noise(x: f32, y: f32, s: u32) -> f32 {
    let (i, j) = (x.floor(), y.floor());
    let f = |v: f32| v * v * (3.0 - 2.0 * v);
    let (u, v) = (f(x - i), f(y - j));
    let h = |a: i32, b: i32| hash(i as i32 + a, j as i32 + b, s);
    let (a, b) = (h(0, 0) + (h(1, 0) - h(0, 0)) * u, h(0, 1) + (h(1, 1) - h(0, 1)) * u);
    a + (b - a) * v
}
/// Pictures a title may lie over (display encoded); x, y in pixels of a frame whose shorter side is 1080.
fn picture(kind: usize, x: f32, y: f32, w: f32, h: f32) -> [f32; 3] {
    let (u, v) = (x / w, y / h);
    let grain = (hash(x as i32, y as i32, 9) - 0.5) * 0.015;
    let hills = |s: f32, o: f32| 0.5 + 0.12 * (u * s + o).sin() + 0.06 * (u * s * 2.7 + o * 1.7).sin();
    let land = |dark: bool| {
        let t = 1.0 - v;
        let mut c =
            if dark { [0.05 + 0.10 * t, 0.07 + 0.11 * t, 0.13 + 0.16 * t] } else { [0.62 + 0.30 * t, 0.74 + 0.20 * t, 0.86 + 0.12 * t] };
        for (k, (s, o, d)) in [(5.0, 0.3, 0.0), (7.0, 2.1, 0.14), (11.0, 4.0, 0.27)].into_iter().enumerate() {
            if v > hills(s, o) + d {
                let f = 1.0 - 0.25 * k as f32;
                c = if dark { [0.10 * f, 0.12 * f, 0.15 * f] } else { [0.50 * f + 0.15, 0.62 * f + 0.1, 0.55 * f + 0.1] };
            }
        }
        let sun = ((u - 0.72) * 1.78).hypot(v - 0.26);
        let g = (-sun * sun * 30.0).exp() * if dark { 0.55 } else { 0.5 };
        [c[0] + g, c[1] + g * 0.82, c[2] + g * 0.55]
    };
    let c = match kind {
        0 | 1 => land(kind == 0),
        2 => {
            let g = 0.46 + 0.10 * (v - 0.5) + 0.05 * (noise(x / 160.0, y / 160.0, 1) - 0.5);
            [g * 1.03, g, g * 0.95]
        }
        3 => {
            // leaves in the sun: every size from 4 to 60 px, black to white
            let n = 0.4 * noise(x / 60.0, y / 60.0, 2) + 0.35 * noise(x / 17.0, y / 17.0, 3) + 0.25 * noise(x / 5.0, y / 5.0, 4);
            let k = ((n - 0.5) * 3.2 + 0.5).clamp(0.0, 1.0);
            let mut c = [0.06 + 0.86 * k, 0.10 + 0.86 * k, 0.04 + 0.72 * k * k];
            // faces: one in the middle, one at each lower side
            for (fx, fy, r) in [(0.5, 0.45, 260.0), (0.18, 0.84, 190.0), (0.82, 0.84, 190.0)] {
                let d = ((x - fx * w) / r).hypot((y - fy * h) / (r * 1.3));
                if d < 1.0 {
                    let s = 1.0 - 0.35 * d * d + 0.12 * (-(x - fx * w) / r);
                    let eye = [-0.36, 0.36].iter().any(|e| ((x - fx * w) / r - e).hypot(((y - fy * h) / r + 0.15) * 1.6) < 0.13);
                    c = if eye { [0.16, 0.11, 0.09] } else { [0.90 * s, 0.72 * s, 0.61 * s] };
                }
            }
            c
        }
        4 => {
            // the sun low in the middle of the picture, a bright way below it; the rest is a dark outline
            let d = ((u - 0.5) * w / h.min(w) * 0.9).hypot((v - 0.5) * h / h.min(w) * 0.9);
            let way = (-((u - 0.5) * 3.0).powi(2)).exp() * if v > 0.5 { 0.75 } else { 0.0 };
            let g = (1.25 * (-d * d * 5.0).exp()).max(way);
            [0.07 + g, 0.06 + g * 0.94, 0.06 + g * 0.82]
        }
        _ => {
            let g = 0.95 + 0.05 * noise(x / 90.0, y / 40.0, 5);
            [g, g, g]
        }
    };
    c.map(|c| (c + grain).clamp(0.0, 1.0))
}
fn linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}
fn luminance(c: [f32; 3]) -> f32 {
    0.2126 * linear(c[0].clamp(0.0, 1.0)) + 0.7152 * linear(c[1].clamp(0.0, 1.0)) + 0.0722 * linear(c[2].clamp(0.0, 1.0))
}

// ------------------------------------------------------------------ letters
struct Letter {
    /// Pixels of the letter and how much of each it covers (thin strokes are seen with their edges), pixels of the ring around it.
    core: Vec<(u32, f32)>,
    ring: Vec<(u32, f32)>,
    /// Its line, and the height of that line's characters in pixels.
    line: usize,
    em: f32,
    ch: char,
    /// Height of its ink.
    ink: f32,
}
fn letters_of(text: &str, b: &TitleBounds, mask: &Image) -> Vec<Letter> {
    let (w, h) = (mask.w as i32, mask.h as i32);
    let at = |x: i32, y: i32| mask.px[(y * w + x) as usize][3];
    let mut o = vec![];
    for (li, l) in b.lines.iter().enumerate() {
        let em = if b.vertical { l.rect.w } else { l.rect.h } / 1.2;
        for (k, (byte, x)) in l.carets.iter().enumerate() {
            let Some(ch) = text.get(*byte..).and_then(|t| t.chars().next()) else { continue };
            let Some((_, x1)) = l.carets.get(k + 1) else { continue };
            if ch.is_whitespace() || (x1 - x).abs() < 1.0 {
                continue;
            }
            let (a, z) = (x.min(*x1), x.max(*x1));
            let r = if b.vertical { [l.rect.x, a, l.rect.r(), z] } else { [a, l.rect.y, z, l.rect.b()] };
            let reach = (0.06 * em).max(2.0);
            let (x0, y0) = ((r[0].floor() as i32).max(0), (r[1].floor() as i32).max(0));
            let (x1, y1) = ((r[2].ceil() as i32).min(w), (r[3].ceil() as i32).min(h));
            let top = (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).map(|(x, y)| at(x, y)).fold(0.0, f32::max);
            if top < 0.2 {
                continue;
            }
            let (mut core, mut lo, mut hi) = (vec![], i32::MAX, i32::MIN);
            let m = reach.ceil() as i32 + 1;
            let (bx, by) = (x0 - m, y0 - m);
            let (bw, bh) = (x1 + m - bx, y1 + m - by);
            let mut near = vec![false; (bw * bh) as usize];
            for y in y0..y1 {
                for x in x0..x1 {
                    let c = at(x, y);
                    if c >= 0.5 * top {
                        core.push(((y * w + x) as u32, c));
                        (lo, hi) = (lo.min(y), hi.max(y));
                        for j in -m..=m {
                            for i in -m..=m {
                                if (i as f32).hypot(j as f32) <= reach + 0.5 {
                                    near[((y + j - by) * bw + x + i - bx) as usize] = true
                                }
                            }
                        }
                    }
                }
            }
            let ring = (0..bw * bh)
                .filter(|i| near[*i as usize])
                .map(|i| (bx + i % bw, by + i / bw))
                .filter(|(x, y)| *x >= 0 && *y >= 0 && *x < w && *y < h && at(*x, *y) < 0.04)
                .map(|(x, y)| ((y * w + x) as u32, 1.0))
                .collect();
            o.push(Letter { core, ring, line: li, em, ch, ink: (hi - lo + 1) as f32 });
        }
    }
    o
}
/// 4.5 for what is read: names, captions, second lines and everything small; 3 for large titles.
fn wanted(x: &TitlePreset, p: &ParamSet, line: usize, em: f32, short: f32) -> f32 {
    let second = line > 0 && p.value(schemas::title(), "line", Time::ZERO)[0] > 0.5;
    if matches!(x.cat, "lower" | "caption") || second || em < 0.055 * short { 4.5 } else { 3.0 }
}
fn over(p: [f32; 4], b: [f32; 3]) -> [f32; 3] {
    [0, 1, 2].map(|i| p[i] + b[i] * (1.0 - p[3]))
}
/// (median, least) contrast of the letters of every line over a picture, and what is wanted.
fn contrasts(x: &TitlePreset, p: &ParamSet, img: &Image, ls: &[Letter], kind: usize) -> Vec<(f32, f32, f32)> {
    let (w, h) = (img.w as f32, img.h as f32);
    let mean = |v: &[(u32, f32)]| {
        v.iter()
            .map(|(i, k)| {
                let (px, py) = (i % img.w, i / img.w);
                k * luminance(over(img.px[*i as usize], picture(kind, px as f32, py as f32, w, h)))
            })
            .sum::<f32>()
            / v.iter().map(|x| x.1).sum::<f32>().max(1e-6)
    };
    // line by line: a name does not stand in for what is below it
    let mut by: Vec<((usize, f32), Vec<f32>)> = vec![];
    for l in ls {
        let (a, b) = (mean(&l.core), mean(&l.ring));
        let c = (a.max(b) + 0.05) / (a.min(b) + 0.05);
        let want = wanted(x, p, l.line, l.em, w.min(h));
        match by.iter_mut().find(|e| e.0 == (l.line, want)) {
            Some(e) => e.1.push(c),
            None => by.push(((l.line, want), vec![c])),
        }
    }
    by.into_iter()
        .map(|((_, want), mut v)| {
            v.sort_by(f32::total_cmp);
            (if v.len() % 2 == 1 { v[v.len() / 2] } else { (v[v.len() / 2 - 1] + v[v.len() / 2]) * 0.5 }, v[0], want)
        })
        .collect()
}

#[test]
fn every_preset_can_be_read() {
    let mut bad: Vec<String> = vec![];
    let mut worst = vec![];
    for x in TITLE_PRESETS {
        let mut least = (f32::INFINITY, String::new());
        let mut fails = vec![];
        for (name, w, h, other) in SHAPES.iter().flat_map(|s| [(s.0, s.1, s.2, false), (s.0, s.1, s.2, true)]) {
            let p = standing(x, w, h, other);
            let b = titles::measure_params(&p, Time::ZERO, w, h);
            let img = frame(&p, w, h);
            let ls = letters_of(p.text("text"), &b, &frame(&letters(&p), w, h));
            assert!(!ls.is_empty(), "{} {name}: no letters", x.id);
            let name = if other { format!("{name} other words") } else { name.to_string() };
            for (k, pic) in PICTURES.iter().enumerate() {
                for (median, low, want) in contrasts(x, &p, &img, &ls, k) {
                    if median < want || low < 2.2 {
                        fails.push(format!("{name} {pic}: {median:.2}, least {low:.2}, wanted {want}"))
                    }
                    if median / want < least.0 {
                        least = (median / want, format!("{name} {pic}: {median:.2} of {want}, least {low:.2}"))
                    }
                }
            }
        }
        worst.push(format!("{:18} {}", x.id, least.1));
        if !fails.is_empty() {
            bad.push(format!("{} ({}):\n    {}", x.id, fails.len(), fails.join("\n    ")))
        }
    }
    println!("least of every preset:\n{}", worst.join("\n"));
    assert!(bad.is_empty(), "{} of {} presets cannot be read everywhere:\n{}", bad.len(), TITLE_PRESETS.len(), bad.join("\n"));
}

/// Characters are large enough for the screen they are seen on, and stand in the safe area.
#[test]
fn presets_have_sizes_that_are_read() {
    let mut bad = vec![];
    for x in TITLE_PRESETS {
        for (name, w, h) in SHAPES {
            let p = standing(x, w, h, false);
            let b = titles::measure_params(&p, Time::ZERO, w, h);
            let ls = letters_of(p.text("text"), &b, &frame(&letters(&p), w, h));
            let short = w.min(h) as f32;
            let second = p.value(schemas::title(), "line", Time::ZERO)[0] > 0.5 || x.cat == "lower";
            for li in 0..b.lines.len() {
                let of: Vec<&Letter> = ls.iter().filter(|l| l.line == li).collect();
                let han = of.iter().any(|l| ('\u{2e80}'..'\u{ffef}').contains(&l.ch));
                // the box of a character of Chinese; the height of capitals and digits otherwise
                let size = if han {
                    of[0].em
                } else {
                    of.iter().filter(|l| l.ch.is_uppercase() || l.ch.is_ascii_digit()).map(|l| l.ink).fold(0.0, f32::max).max(if of.iter().any(|l| l.ch.is_uppercase() || l.ch.is_ascii_digit()) { 0.0 } else { 0.7 * of[0].em })
                } / short
                    * 100.0;
                let want = match x.cat {
                    "lower" if li == 0 && b.lines.len() > 1 => 4.0,
                    "caption" if x.id == "subtitle" => 4.2,
                    _ if li > 0 && second => 2.8,
                    _ => 2.6,
                };
                if size < want - 0.005 {
                    bad.push(format!("{} {name} line {}: {size:.2} % of {want}", x.id, li + 1));
                }
            }
            let s = titles::title_safe(w as f32 / h as f32);
            let r = |v: f32, n: u32| v * n as f32;
            let rolls = titles::preset(x.id).unwrap().value(schemas::title(), "roll", Time::ZERO)[0] > 0.5;
            let i = b.background.unwrap_or(b.ink);
            if !rolls && (i.x < r(s[0], w) - 1.0 || i.r() > r(s[2], w) + 1.0 || i.y < r(s[1], h) - 1.0 || i.b() > r(s[3], h) + 1.0) {
                bad.push(format!("{} {name}: {i:?} is not in the safe area {s:?}", x.id));
            }
        }
    }
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.join("\n"));
}

/// For the eye: every preset over every picture.
#[test]
fn sheets_of_presets_over_pictures() {
    let Some(dir) = std::env::var_os("POUNCE_SHEETS").map(std::path::PathBuf::from) else { return };
    let lut: Vec<u8> = (0..4096)
        .map(|i| (Transfer::Srgb.encode(Transfer::Gamma24.decode(i as f64 / 4095.0)).clamp(0.0, 1.0) * 255.0).round() as u8)
        .collect();
    for (name, w, h) in SHAPES {
        let k = if name == "16x9" { 4 } else { 4 };
        let (cw, ch) = (w / k, h / k);
        let cols = if name == "16x9" { 4 } else { 7 };
        for (kind, pic) in PICTURES.iter().enumerate() {
            let cells: Vec<(String, Vec<u8>)> = TITLE_PRESETS
                .iter()
                .map(|x| {
                    let img = frame(&standing(x, w, h, false), w, h);
                    let mut px = Vec::with_capacity((cw * ch * 4) as usize);
                    for y in 0..ch {
                        for xx in 0..cw {
                            let mut s = [0.0f32; 3];
                            for j in 0..k {
                                for i in 0..k {
                                    let (a, b) = (xx * k + i, y * k + j);
                                    let c = over(img.px[(b * w + a) as usize], picture(kind, a as f32, b as f32, w as f32, h as f32));
                                    (0..3).for_each(|n| s[n] += c[n]);
                                }
                            }
                            px.extend(s.map(|c| lut[((c / (k * k) as f32).clamp(0.0, 1.0) * 4095.0 + 0.5) as usize]));
                            px.push(255);
                        }
                    }
                    (format!("{} {}", x.id, x.zh), px)
                })
                .collect();
            for (n, part) in cells.chunks(if name == "16x9" { 20 } else { 21 }).enumerate() {
                let rows = (part.len() as u32).div_ceil(cols);
                let (gap, cap) = (8, 20);
                let mut c = Canvas::new(cols * (cw + gap) + gap, rows * (ch + cap + gap) + gap, [0.11, 0.11, 0.12, 1.0]);
                let face = Face::ui(500, 12.0);
                let at = |i: usize| (gap + (i as u32 % cols) * (cw + gap), gap + (i as u32 / cols) * (ch + cap + gap));
                for (i, (_, px)) in part.iter().enumerate() {
                    let (x, y) = at(i);
                    c.blit(x as i32, (y + cap) as i32, cw, ch, px);
                }
                c.draw(|p| {
                    for (i, (l, _)) in part.iter().enumerate() {
                        let (x, y) = at(i);
                        p.text(l, x as f32 + 2.0, y as f32 + 14.0, &face, [0.8, 0.8, 0.82, 1.0], 0.0);
                    }
                });
                std::fs::create_dir_all(&dir).unwrap();
                let f = dir.join(format!("read-{name}-{}-{n}.png", pic.replace(' ', "_")));
                std::fs::write(f, pn_media::encode_image(&c.image(), pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
            }
        }
    }
}

/// How strong a shadow has to be: POUNCE_TUNE=<ids>.
#[test]
fn tune() {
    let Some(ids) = std::env::var("POUNCE_TUNE").ok() else { return };
    for x in TITLE_PRESETS.iter().filter(|x| ids == "all" || ids.split(',').any(|i| i == x.id)) {
        let mut rows = vec![];
        for alpha in [0.55, 0.65, 0.75, 0.85] {
            for blur in [0.12, 0.2, 0.3] {
                for strength in [200.0, 400.0, 800.0] {
                    let mut least = f32::INFINITY;
                    for (_, w, h) in &SHAPES[..1] {
                        let mut p = standing(x, *w, *h, false);
                        let size = p.value(schemas::title(), "size", Time::ZERO)[0];
                        for (id, v) in [("shadow", [1.0, 0.0, 0.0, 0.0]), ("shadow_offset", [0.0, 2.0, 0.0, 0.0]), ("shadow_blur", [blur * size, 0.0, 0.0, 0.0]), ("shadow_color", [0.0, 0.0, 0.0, alpha]), ("shadow_strength", [strength, 0.0, 0.0, 0.0])] {
                            set(&mut p, id, v)
                        }
                        let b = titles::measure_params(&p, Time::ZERO, *w, *h);
                        let img = frame(&p, *w, *h);
                        let ls = letters_of(p.text("text"), &b, &frame(&letters(&p), *w, *h));
                        for k in [1, 3, 4, 5] {
                            for (median, low, want) in contrasts(x, &p, &img, &ls, k) {
                                least = least.min(median / want).min(low / 2.2);
                            }
                        }
                    }
                    rows.push(format!("{alpha}/{blur}/{strength}: {least:.2}"));
                }
            }
        }
        println!("{:16} {}", x.id, rows.join("  "));
    }
}
