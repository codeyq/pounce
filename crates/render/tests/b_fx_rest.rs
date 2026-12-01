//! What the sentences of the effects still lacked: where a glow begins and its scales (fx-glow), shadows under their layer and strokes place by place
//! (fx-drop-shadow), the parts of a film look and its curves (fx-film-look), colours of the stepped tones (fx-tint), what aberration adds (fx-chromatic-ab),
//! lines, tears and split channels (fx-analog, fx-glitch), steep pins (fx-corner-pin).
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::f64::consts::{PI, TAU};

const W: u32 = 640;
const H: u32 = 360;
/// Output px per px@1080.
const K: f64 = H as f64 / 1080.0;

fn shown(f: &FrameRef, (w, h): (u32, u32), fx: &[(&str, Value)], t: f64, output: &str) -> Pic {
    let mut s = Setup::new(w, h);
    s.p.color.output = output.into();
    s.clip.fx = fx.iter().map(|(id, v)| effect(id, v.clone())).collect();
    let (p, q) = s.build();
    let f = f.clone();
    render_at(&p, &q, q.rate.snap_down(Time::from_secs(t)), &RenderOpts { transparent: true, ..opts(w, h) }, &move |_: &Need| Some(f.clone()))
}
fn run(f: &FrameRef, id: &str, v: Value) -> Pic {
    shown(f, (W, H), &[(id, v)], 0.0, "rec709")
}
fn plain(f: &FrameRef) -> Pic {
    shown(f, (W, H), &[], 0.0, "rec709")
}
fn paint_at(w: u32, h: u32, f: impl Fn(f64, f64) -> [f32; 4] + Sync) -> FrameRef {
    frame_rgba(&Pic::from_fn(w as usize, h as usize, |_, _, i, j| f(i as f64 + 0.5, j as f64 + 0.5)))
}
fn paint(f: impl Fn(f64, f64) -> [f32; 4] + Sync) -> FrameRef {
    paint_at(W, H, f)
}
fn grey(v: f32) -> [f32; 4] {
    [v, v, v, 1.0]
}
fn lin(v: f32) -> f64 {
    (v.max(0.0) as f64).powf(2.4)
}
fn code(l: f64) -> f64 {
    l.max(0.0).powf(1.0 / 2.4)
}
fn ss(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
fn luma709(c: [f64; 3]) -> f64 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}
/// Swatches are sRGB: their code in a Rec.709 picture.
fn swatch(v: f64) -> f64 {
    code(if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) })
}

// ------------------------------------------------------------------ fx-glow
/// Nothing below the threshold glows, above it what is above it, around it a soft knee as wide as it says; the brightest channel decides and the colour
/// stays. In light, in every timeline.
#[test]
fn a_glow_begins_at_its_threshold() {
    let (w, h) = (96u32, 54u32);
    let of = |c: [f64; 3]| paint_at(w, h, move |_, _| [code(c[0]) as f32, code(c[1]) as f32, code(c[2]) as f32, 1.0]);
    for output in ["rec709", "pq", "hlg"] {
        for (threshold, knee) in [(0.5f64, 40.0f64), (0.25, 0.0), (0.5, 100.0)] {
            for (n, l) in [[0.1f64; 3], [0.24; 3], [0.3; 3], [0.45; 3], [0.52; 3], [0.62; 3], [0.8; 3], [0.8, 0.4, 0.1], [0.05, 0.2, 0.6]].into_iter().enumerate() {
                let v = json!({"threshold": threshold, "knee": knee, "radius": 20, "intensity": 30, "scene_light": false});
                let most = l.into_iter().fold(0.0, f64::max);
                let soft = threshold * knee / 100.0;
                let own = if soft > 0.0 && (most - threshold).abs() < soft { (most - threshold + soft).powi(2) / (4.0 * soft) } else { (most - threshold).max(0.0) };
                // the same light painted: what is shown of both is the same
                let want = shown(&of(l.map(|x| x + 0.3 * x * own / most)), (w, h), &[], 0.0, output).at(48, 27);
                let got = shown(&of(l), (w, h), &[("glow", v)], 0.0, output).at(48, 27);
                assert!((0..3).all(|k| (got[k] - want[k]).abs() < 1.5e-3), "{output} {threshold} {knee}, colour {n}: {got:?}, not {want:?}");
            }
        }
    }
}
/// The four scales of a glow: the light around a point is the sum of four Gaussians, at every distance.
#[test]
fn a_glow_has_its_four_scales() {
    let dot = paint(|x, y| if (x - 320.0).abs() < 2.0 && (y - 180.0).abs() < 2.0 { grey(1.0) } else { [0.0, 0.0, 0.0, 1.0] });
    for radius in [90.0, 180.0] {
        let p = run(&dot, "glow", json!({"threshold": 0, "knee": 0, "radius": radius, "intensity": 100}));
        let total = 16.0;
        for d in [7.0f64, 11.0, 16.0, 24.0, 34.0, 48.0, 66.0] {
            let want: f64 = [(0.12, 0.24), (0.28, 0.28), (0.58, 0.28), (1.1, 0.20)]
                .iter()
                .map(|(s, w)| {
                    // (the dot is four pixels wide, and the picture that glows is half as large)
                    let v = (s * radius * K * 0.5f64).powi(2) + 16.0 / 12.0 + 4.0 / 3.0;
                    w * total / (TAU * v) * (-((d + 0.5).powi(2) + 0.25) / (2.0 * v)).exp()
                })
                .sum();
            // (beyond three times the widest there is nothing to speak of)
            if d > 3.0 * 1.1 * radius * K * 0.5 {
                continue;
            }
            let got = lin(p.at((320.0 + d) as usize, 180)[1]);
            assert!((got / want - 1.0).abs() < 0.10, "{radius} at {d}: {got:.3e}, not {want:.3e} ({:.2})", got / want);
        }
    }
}

// ------------------------------------------------------------------ fx-drop-shadow
/// Distance to a rounded rectangle, 160 x 90 px about the middle, corners of 24 px: below 0 inside.
fn away(x: f64, y: f64) -> f64 {
    let q = [(x - 320.0).abs() - 80.0 + 24.0, (y - 180.0).abs() - 45.0 + 24.0];
    q[0].max(0.0).hypot(q[1].max(0.0)) + q[0].max(q[1]).min(0.0) - 24.0
}
fn cover(d: f64) -> f64 {
    (0.5 - d).clamp(0.0, 1.0)
}
fn soft(x: f64, y: f64, sigma: f64) -> f64 {
    let r = (sigma * 3.6).ceil() as i32;
    let (mut s, mut n) = (0.0, 0.0);
    for j in -r..=r {
        for i in -r..=r {
            let w = (-((i * i + j * j) as f64) / (2.0 * sigma * sigma)).exp();
            (s, n) = (s + w * cover(away(x + i as f64, y + j as f64)), n + w)
        }
    }
    s / n
}
/// The shadow lies under the layer, in its colour; a stroke of a colour is a ring of its width about the outline, place by place: straight sides, corners,
/// outside, inside and on both sides.
#[test]
fn a_shadow_lies_under_its_layer_and_a_stroke_around_it() {
    let f = paint(|x, y| [0.9, 0.6, 0.3, cover(away(x, y)) as f32]);
    let places: Vec<(usize, usize)> = (0..240).map(|i| (205 + (i * 37) % 235, 100 + (i * 23) % 165)).collect();
    let (angle, distance, blur) = (135.0f64, 36.0, 30.0);
    let tone = [0.2, 0.1, 0.4];
    let p = run(&f, "drop_shadow", json!({"angle": angle, "distance": distance, "blur": blur, "spread": 0, "opacity": 60, "color": [tone[0], tone[1], tone[2], 1.0]}));
    let (dx, dy) = (angle.to_radians().sin() * distance * K, -angle.to_radians().cos() * distance * K);
    let mut under = 0;
    for (x, y) in &places {
        let (u, v) = (*x as f64 + 0.5, *y as f64 + 0.5);
        let a = cover(away(u, v));
        let s = 0.6 * soft(u - dx, v - dy, blur * K * 0.5);
        let c = p.at(*x, *y);
        assert!((c[3] as f64 - (a + s * (1.0 - a))).abs() < 0.008, "coverage at {x},{y}: {c:?}, layer {a:.3}, shadow {s:.3}");
        for (k, own) in [0.9, 0.6, 0.3].iter().enumerate() {
            let want = own * a + swatch(tone[k]) * s * (1.0 - a);
            assert!((c[k] as f64 - want).abs() < 0.01, "channel {k} at {x},{y}: {} not {want:.4}", c[k]);
        }
        under += (a == 0.0 && s > 0.1) as u32
    }
    assert!(under > 12, "{under}");
    for (position, from, to) in [("outside", 0.0, 12.0), ("inside", -12.0, 0.0), ("center", -6.0, 6.0)] {
        let p = run(&f, "border", json!({"width": 36, "position": position, "color": [0.0, 0.0, 1.0, 1.0]}));
        let (mut on, mut off) = (0, 0);
        for (x, y) in &places {
            let d = away(*x as f64 + 0.5, *y as f64 + 0.5);
            // (a pixel that its edge cuts is as the edge is, and that is an area: see b_fx.rs)
            if [from, to].iter().any(|e| (d - e).abs() < 1.0) || d.abs() < 1.0 {
                continue;
            }
            let c = p.at(*x, *y);
            let want: [f64; 4] = if d > from && d < to {
                on += 1;
                [0.0, 0.0, 1.0, 1.0]
            } else {
                off += 1;
                let a = cover(d);
                [0.9 * a, 0.6 * a, 0.3 * a, a]
            };
            assert!((0..4).all(|k| (c[k] as f64 - want[k]).abs() < 0.012), "{position} at {x},{y} ({d:.1}): {c:?} not {want:?}");
        }
        assert!(on > 12 && off > 100, "{position}: {on} {off}");
    }
}

// ------------------------------------------------------------------ fx-film-look
/// A stock as it is described: contrast of the layers, how hard the curve ends, their speeds, what they take from each other, tones of the shadows and
/// of the highlights, saturation, black and white of the print.
struct Film {
    slope: [f64; 3],
    ends: [f64; 2],
    speed: [f64; 3],
    couple: f64,
    shadow: [f64; 3],
    high: [f64; 3],
    sat: f64,
    range: [f64; 2],
    mono: bool,
}
const PRINT: Film = Film {
    slope: [1.24, 1.24, 1.22],
    ends: [0.35, 0.30],
    speed: [0.02, 0.0, -0.02],
    couple: 0.055,
    shadow: [-0.004, 0.002, 0.004],
    high: [0.008, 0.003, -0.012],
    sat: 0.98,
    range: [0.012, 0.98],
    mono: false,
};
const FILMS: [(&str, Film); 4] = [
    ("neutral_print", PRINT),
    ("negative", Film { slope: [0.74, 0.74, 0.73], ends: [0.0; 2], speed: [0.0; 3], couple: 0.02, shadow: [0.0; 3], high: [0.0; 3], sat: 0.84, range: [0.085, 0.88], mono: false }),
    ("reversal", Film { slope: [1.46, 1.48, 1.48], ends: [0.6, 0.5], speed: [0.0; 3], couple: 0.085, shadow: [-0.004, -0.002, 0.010], high: PRINT.high, sat: 1.06, range: [0.0, 1.0], mono: false }),
    ("monochrome", Film { slope: [1.32; 3], speed: [0.0; 3], couple: 0.0, shadow: [0.0; 3], high: [0.0; 3], sat: 0.0, mono: true, ..PRINT }),
];
impl Film {
    /// What is shown of a colour (codes of Rec.709, gamma 2.4).
    fn print(&self, v: [f64; 3], contrast: f64, saturation: f64, fade: f64) -> [f64; 3] {
        let pivot = 0.18f64.powf(1.0 / 2.4);
        let l = v.map(|x| x.max(0.0).powf(2.4));
        let l = if self.mono { [0.3 * l[0] + 0.6 * l[1] + 0.1 * l[2]; 3] } else { l };
        // exposure in stops about mid grey, each layer held back by the two others
        let x: [f64; 3] = std::array::from_fn(|k| (l[k] / 0.18 + 0.0016).log2() + self.speed[k]);
        let rows = [[2.0, -1.1, -0.9], [-0.9, 1.4, -0.5], [-0.9, -1.1, 2.0]];
        let d: [f64; 3] = std::array::from_fn(|k| (0..3).map(|j| x[j] * ((j == k) as u8 as f64 + self.couple * rows[k][j])).sum::<f64>());
        let half = |t: f64, s: f64, hard: f64| {
            let soft = t / ((s - 1.0) * (1.0 - t) + 1.0);
            if s > 1.0 { soft + hard * (t.powf(s) - soft) } else { soft }
        };
        let mut r: [f64; 3] = std::array::from_fn(|k| {
            let e = (0.18 * (d[k].exp2() - 0.0016).max(0.0)).powf(1.0 / 2.4).min(1.0);
            let s = (self.slope[k] * (1.0 + 0.5 * contrast)).max(0.2);
            if e < pivot { pivot * half(e / pivot, s, self.ends[0]) } else { 1.0 - (1.0 - pivot) * half((1.0 - e) / (1.0 - pivot), s, self.ends[1]) }
        });
        let y = luma709(r);
        r = r.map(|c| y + (c - y) * self.sat * (1.0 + saturation));
        let spread = (r.iter().cloned().fold(f64::MIN, f64::max) - r.iter().cloned().fold(f64::MAX, f64::min)).clamp(0.0, 1.0);
        let black = self.range[0] + 0.11 * fade;
        std::array::from_fn(|k| {
            let c = r[k] * (1.0 - 0.09 * spread * spread) + self.shadow[k] * (1.0 - ss(0.0, 0.55, y)) + self.high[k] * ss(0.35, 0.95, y);
            black + c.clamp(0.0, 1.0) * (self.range[1] - 0.05 * fade - black)
        })
    }
}
/// The response of a negative and of a print, on ramps of grey and of colours: the curves of their stock, the contrast, the colour and the faded blacks that
/// are asked for, in part by the strength.
#[test]
fn the_response_of_film_is_its_stock() {
    let chart = paint(|x, y| {
        let v = (x / W as f64) as f32;
        match (y as usize * 5) / H as usize {
            0 => grey(v),
            1 => [v, v * 0.3, 0.2, 1.0],
            2 => [0.1, v, v * v, 1.0],
            3 => [v * 0.8, 0.5 - v * 0.4, v, 1.0],
            _ => [0.9, 0.2 + 0.7 * v, 0.1 + 0.2 * v, 1.0],
        }
    });
    let bare = plain(&chart);
    for (stock, film) in &FILMS {
        for (strength, contrast, saturation, fade) in [(100.0, 0.0, 0.0, 0.0), (60.0, 30.0, -40.0, 0.0), (100.0, -20.0, 25.0, 70.0)] {
            let v = json!({"stock": stock, "strength": strength, "contrast": contrast, "saturation": saturation, "fade": fade, "halation": 0, "grain": 0});
            let p = run(&chart, "film_look", v);
            let mut worst = 0f64;
            for y in [30usize, 100, 180, 250, 330] {
                for x in (3..W as usize).step_by(9) {
                    let c = bare.at(x, y);
                    let v: [f64; 3] = std::array::from_fn(|k| c[k] as f64);
                    let r = film.print(v, contrast / 100.0, saturation / 100.0, fade / 100.0);
                    for k in 0..3 {
                        let want = v[k] + strength / 100.0 * (r[k] - v[k]);
                        worst = worst.max((p.at(x, y)[k] as f64 - want).abs());
                        assert!((p.at(x, y)[k] as f64 - want).abs() < 5e-3, "{stock} {strength} {contrast} {saturation} {fade} at {x},{y}, channel {k}: {} not {want:.4}", p.at(x, y)[k]);
                    }
                }
            }
            println!("{stock} {strength} {contrast} {saturation} {fade}: {worst:.4}");
        }
    }
}
/// Halation, bloom, split tone and grain of a film look are those effects; the gate moves the whole picture by a few pixels and changes nothing else.
#[test]
fn parts_of_a_film_look_are_the_effects_of_their_own() {
    let f = scene_frame(Scene::Night, W as usize, H as usize);
    let bare = plain(&f);
    let look = |k: &str, v: f64, t: f64| {
        let mut x = json!({"strength": 0, "halation": 0, "grain": 0});
        x[k] = json!(v);
        shown(&f, (W, H), &[("film_look", x)], t, "rec709")
    };
    for (k, v, id, own) in [
        ("halation", 60.0, "halation", json!({"threshold": 0.6, "radius": 20, "intensity": 60, "spread": 60, "color": [1.0, 0.36, 0.14, 1.0], "background": 100})),
        ("bloom", 50.0, "glow", json!({"threshold": 0.55, "knee": 60, "radius": 90, "intensity": 45, "blend": "screen"})),
        ("split", 70.0, "split_tone", json!({"shadows": [0.2, 0.42, 0.5, 1.0], "highlights": [0.95, 0.75, 0.5, 1.0], "strength": 70, "balance": 0, "preserve": true})),
        ("grain", 80.0, "film_grain", json!({"amount": 80, "size": 1.3, "softness": 35, "saturation": 30, "shadows": 75, "midtones": 100, "highlights": 40, "seed": 11})),
    ] {
        let (a, b) = (look(k, v, 1.0), shown(&f, (W, H), &[(id, own)], 1.0, "rec709"));
        assert!(max_diff(&a, &b) < 2e-3 && max_diff(&a, &bare) > 0.03, "{k}: {} from {id}, {} from the picture", max_diff(&a, &b), max_diff(&a, &bare));
    }
    // the gate: dots, their middles
    let dots: Vec<[f64; 2]> = (0..5).flat_map(|j| (0..8).map(move |i| [60.0 + 74.0 * i as f64, 50.0 + 64.0 * j as f64])).collect();
    let d2 = dots.clone();
    let chart = paint(move |x, y| grey(0.1 + 0.8 * d2.iter().map(|d| (1.0 - ((x - d[0]).hypot(y - d[1]) / 7.0).powi(2)).max(0.0)).fold(0.0, f64::max) as f32));
    let places: Vec<[f64; 2]> = (0..24)
        .map(|i| {
            let p = shown(&chart, (W, H), &[("film_look", json!({"strength": 0, "halation": 0, "grain": 0, "weave": 100}))], 1.0 + i as f64 / 24.0, "rec709");
            let moved: Vec<[f64; 2]> = dots
                .iter()
                .map(|d| {
                    let (mut x, mut y, mut n) = (0.0, 0.0, 0.0);
                    for j in (d[1] - 16.0) as usize..(d[1] + 16.0) as usize {
                        for i in (d[0] - 16.0) as usize..(d[0] + 16.0) as usize {
                            let v = (p.at(i, j)[1] as f64 - 0.1).max(0.0);
                            (x, y, n) = (x + v * (i as f64 + 0.5), y + v * (j as f64 + 0.5), n + v)
                        }
                    }
                    [x / n - d[0], y / n - d[1]]
                })
                .collect();
            let m = [0, 1].map(|k| moved.iter().map(|v| v[k]).sum::<f64>() / moved.len() as f64);
            assert!(moved.iter().all(|v| (v[0] - m[0]).hypot(v[1] - m[1]) < 0.05), "frame {i}: the whole picture as one: {m:?}");
            // at most 4 to each side and 8 up and down at 1080 lines
            assert!(m[0].abs() <= 4.0 * K + 0.05 && m[1].abs() <= 8.0 * K + 0.05, "{m:?}");
            assert!((p.mean()[1] - plain(&chart).mean()[1]).abs() < 2e-3, "what it shows stays as bright");
            m
        })
        .collect();
    let spread = |k: usize| places.iter().map(|p| p[k]).fold(f64::MIN, f64::max) - places.iter().map(|p| p[k]).fold(f64::MAX, f64::min);
    println!("the gate moves by {:.2} and {:.2} px", spread(0), spread(1));
    assert!(spread(0) > 2.0 * K && spread(1) > 5.0 * K && places.windows(2).all(|p| p[0] != p[1]), "{places:?}");
}

// ------------------------------------------------------------------ fx-tint
/// Posterise takes each channel to the nearest of its tones, threshold goes by the brightness of a colour; grey stays grey in all that steps and inverts.
#[test]
fn stepped_tones_of_colours_are_their_formulas() {
    let chart = paint(|x, y| {
        let v = (x / W as f64) as f32;
        match (y as usize * 4) / H as usize {
            0 => grey(v),
            1 => [v, 1.0 - v, 0.3 + 0.2 * v, 1.0],
            2 => [0.2 + 0.6 * v, v * v, v, 1.0],
            _ => [0.05, 0.9 * v, 1.0 - 0.5 * v, 1.0],
        }
    });
    let p = plain(&chart);
    for n in [2usize, 3, 5, 12] {
        let q = run(&chart, "posterize", json!({"levels": n}));
        let mut seen = 0;
        for y in [40usize, 130, 220, 310] {
            for x in (2..W as usize - 2).step_by(3) {
                for k in 0..3 {
                    let s = p.at(x, y)[k] as f64 * n as f64;
                    if (s - s.round()).abs() < 0.04 {
                        continue;
                    }
                    let want = s.floor().min(n as f64 - 1.0) / (n - 1) as f64;
                    assert!((q.at(x, y)[k] as f64 - want).abs() < 3e-3, "{n} levels at {x},{y}, channel {k}: {} not {want}", q.at(x, y)[k]);
                    seen += 1
                }
            }
        }
        assert!(seen > 1500, "{seen}");
    }
    for (level, softness) in [(0.35f64, 0.0f64), (0.5, 30.0)] {
        let q = run(&chart, "threshold", json!({"level": level, "softness": softness, "dark": [0.1, 0.0, 0.4, 1.0], "light": [1.0, 0.9, 0.5, 1.0]}));
        let (dark, light) = ([0.1, 0.0, 0.4].map(swatch), [1.0, 0.9, 0.5].map(swatch));
        for y in [40usize, 130, 220, 310] {
            for x in (4..W as usize - 4).step_by(5) {
                let l = luma709([0, 1, 2].map(|k| p.at(x, y)[k] as f64));
                let k = if softness == 0.0 { if (l - level).abs() < 0.01 { continue } else { (l > level) as u8 as f64 } } else { ((l - level) / (softness / 100.0) + 0.5).clamp(0.0, 1.0) };
                for c in 0..3 {
                    let want = dark[c] + k * (light[c] - dark[c]);
                    assert!((q.at(x, y)[c] as f64 - want).abs() < 6e-3, "{level} {softness} at {x},{y} ({l:.3}), channel {c}: {} not {want:.4}", q.at(x, y)[c]);
                }
            }
        }
    }
    for (id, v) in [("posterize", json!({"levels": 5})), ("invert", json!({})), ("invert", json!({"channel": "luma"})), ("threshold", json!({})), ("monochrome", json!({})), ("color_compress", json!({}))] {
        let q = run(&chart, id, v);
        let worst = (0..W as usize).map(|x| q.at(x, 40)).map(|c| (c[0] - c[1]).abs().max((c[2] - c[1]).abs())).fold(0f32, f32::max);
        assert!(worst < 2e-3, "{id}: grey is {worst} off grey");
    }
}

// ------------------------------------------------------------------ fx-chromatic-ab
/// Aberration that is added is the radius of each channel by the amount, at the corner of the frame the amount itself, small or large; the correction by the
/// same numbers takes it back. Red goes outward and blue inward; in a line by the angle; nothing in the middle. A clean chart stays what it is with
/// everything against fringes on.
#[test]
fn aberration_is_added_and_taken_back() {
    let (w, h) = (1280u32, 720u32);
    let k = h as f64 / 1080.0;
    let half = (w as f64).hypot(h as f64) * 0.5;
    let dots: Vec<[f64; 2]> = (0..6).flat_map(|j| (0..10).map(move |i| [70.0 + 126.0 * i as f64, 60.0 + 120.0 * j as f64])).collect();
    let d2 = dots.clone();
    let f = paint_at(w, h, move |x, y| grey(0.1 + 0.8 * d2.iter().map(|d| (1.0 - ((x - d[0]).hypot(y - d[1]) / 8.0).powi(2)).max(0.0)).fold(0.0, f64::max) as f32));
    let middle = |p: &Pic, d: &[f64; 2], c: usize| {
        let (mut x, mut y, mut n) = (0.0, 0.0, 0.0);
        for j in (d[1] as usize).saturating_sub(40)..(d[1] as usize + 40).min(h as usize) {
            for i in (d[0] as usize).saturating_sub(40)..(d[0] as usize + 40).min(w as usize) {
                let v = (p.at(i, j)[c] as f64 - 0.1).max(0.0);
                (x, y, n) = (x + v * (i as f64 + 0.5), y + v * (j as f64 + 0.5), n + v)
            }
        }
        [x / n, y / n]
    };
    for amount in [1.5, 2.2, 2.3, 3.0, 8.0, 14.0, -6.0] {
        let p = shown(&f, (w, h), &[("chromatic_aberration", json!({"mode": "radial", "amount": amount, "falloff": 0}))], 0.0, "rec709");
        let mut worst = 0f64;
        for d in &dots {
            let g = middle(&p, d, 1);
            let (rx, ry) = ((d[0] - 640.0) / half, (d[1] - 360.0) / half);
            for (c, s) in [(0, 1.0), (2, -1.0)] {
                let m = middle(&p, d, c);
                // (what is read so much further in lies so much further out: the corner's `amount` is a scale)
                let scale = half * (1.0 / (1.0 - s * amount * k / half) - 1.0);
                let want = [scale * rx, scale * ry];
                worst = worst.max((m[0] - g[0] - want[0]).hypot(m[1] - g[1] - want[1]))
            }
        }
        println!("{amount}: {worst:.3} px off");
        assert!(worst < 0.2, "radial {amount}: a channel is {worst:.2} px from where it should be");
        // and back
        let q = shown(&f, (w, h), &[("chromatic_aberration", json!({"mode": "radial", "amount": amount, "falloff": 0})), ("chromatic_correction", json!({"red": amount, "blue": -amount}))], 0.0, "rec709");
        let left = dots.iter().flat_map(|d| [0, 2].map(|c| (middle(&q, d, c)[0] - middle(&q, d, 1)[0]).hypot(middle(&q, d, c)[1] - middle(&q, d, 1)[1]))).fold(0.0, f64::max);
        assert!(left < 0.2, "{amount}: {left:.3} px are left");
    }
    let p = shown(&f, (w, h), &[("chromatic_aberration", json!({"mode": "linear", "amount": 9, "angle": 30, "falloff": 0}))], 0.0, "rec709");
    for d in dots.iter().step_by(7) {
        let (r, g, b) = (middle(&p, d, 0), middle(&p, d, 1), middle(&p, d, 2));
        let way = [9.0 * k * (PI / 6.0).cos(), 9.0 * k * (PI / 6.0).sin()];
        assert!((r[0] - g[0] - way[0]).hypot(r[1] - g[1] - way[1]) < 0.2 && (b[0] - g[0] + way[0]).hypot(b[1] - g[1] + way[1]) < 0.2, "{r:?} {g:?} {b:?}, {way:?}");
    }
    // a clean chart: lines and wedges without colour, and patches of colours
    let clean = scene_frame(Scene::Chart, W as usize, H as usize);
    let (a, p) = (plain(&clean), run(&clean, "chromatic_correction", json!({"purple": 100, "green": 100, "radius": 6})));
    let grey_only: Vec<usize> = (0..a.px.len()).filter(|i| { let c = a.px[*i]; (c[0] - c[1]).abs() < 4e-3 && (c[2] - c[1]).abs() < 4e-3 }).collect();
    let worst = grey_only.iter().map(|i| (0..3).map(|k| (a.px[*i][k] - p.px[*i][k]).abs()).fold(0f32, f32::max)).fold(0f32, f32::max);
    assert!(grey_only.len() > 20_000 && worst < 3e-3, "{} pixels of grey, {worst}", grey_only.len());
}

// ------------------------------------------------------------------ fx-analog
/// Scan lines are dark bands of their width at their spacing, scrolling at their speed, covered exactly where a pixel is cut, at every size of a preview.
#[test]
fn scan_lines_are_where_they_should_be() {
    for (w, h) in [(W, H), (320u32, 180u32), (1280, 720)] {
        let k = h as f64 / 1080.0;
        let f = paint_at(w, h, |_, _| grey(0.8));
        for (spacing, thickness, opacity, speed, t) in [(12.0f64, 50.0f64, 40.0f64, 0.0f64, 0.0f64), (7.0, 30.0, 100.0, 0.0, 0.0), (40.0, 25.0, 70.0, 30.0, 1.25)] {
            let p = shown(&f, (w, h), &[("scanlines", json!({"spacing": spacing, "thickness": thickness, "opacity": opacity, "speed": speed}))], t, "rec709");
            for y in 0..h as usize {
                // the share of the pixel that lies on a line, counted in a thousand places
                let on = (0..1000).filter(|i| (((y as f64 + (*i as f64 + 0.5) / 1000.0) / k - speed * t).rem_euclid(spacing)) < spacing * thickness / 100.0).count() as f64 / 1000.0;
                let want = 0.8 * (1.0 - on * opacity / 100.0);
                let got = p.at(w as usize / 3, y)[1] as f64;
                assert!((got - want).abs() < 4e-3, "{h} lines, {spacing} {thickness} {opacity} {speed} in row {y}: {got} not {want:.4}");
            }
        }
    }
}

// ------------------------------------------------------------------ fx-glitch
/// The channels are split by the shift, red one way and blue the other by as much; rows are torn sideways by as much as the amount says, in rows of about
/// the size of a block; blocks are moved as they are; and what is moved is the picture.
#[test]
fn a_glitch_tears_moves_and_splits() {
    let (w, h) = (640u32, 360u32);
    // an upright bar, so that what is moved sideways is seen in every row
    let f = paint_at(w, h, |x, _| if (300.0..340.0).contains(&x) { grey(0.9) } else { grey(0.1) });
    let made = |v: Value, t: f64| shown(&f, (w, h), &[("glitch", v)], t, "rec709");
    let row = |p: &Pic, y: usize, c: usize| {
        let (mut s, mut n) = (0.0, 0.0);
        for x in 0..w as usize {
            let v = (p.at(x, y)[c] as f64 - 0.1).max(0.0);
            (s, n) = (s + v * (x as f64 + 0.5), n + v)
        }
        if n > 4.0 { s / n } else { f64::NAN }
    };
    // ---- split channels: a small amount, so that nothing else is seen: rows hold still by a pixel
    let mut ratios = vec![];
    for i in 0..24 {
        let t = i as f64 / 8.0 + 0.01;
        let at = |shift: f64| made(json!({"amount": 50, "block": 200, "shift": shift, "noise": 0, "speed": 8, "seed": 3}), t);
        let (none, one, two) = (at(0.0), at(30.0), at(60.0));
        assert!(none.px.iter().all(|c| (c[0] - c[1]).abs() < 2e-3 && (c[2] - c[1]).abs() < 2e-3), "without a shift grey stays grey");
        for y in (4..h as usize).step_by(31) {
            let (g, r, b, r2) = (row(&one, y, 1), row(&one, y, 0), row(&one, y, 2), row(&two, y, 0));
            let base = row(&none, y, 1);
            if [g, r, b, r2, base].iter().any(|v| v.is_nan()) || (g - base).abs() > 1e-3 || r2 - g < -80.0 {
                continue;
            }
            // one to the left, one to the right, by as much
            assert!(((r - g) + (b - g)).abs() < 0.7 && r < g - 1.0, "row {y} of {i}: red {r:.1}, green {g:.1}, blue {b:.1}");
            ratios.push((r2 - g) / (r - g));
            // between a fifth and 1.6 times the shift
            assert!((g - r) / K > 30.0 * 0.35 * 0.6 * 0.7 && (g - r) / K < 30.0 * 1.6 * 0.76, "{:.1} px@1080 of 30", (g - r) / K);
        }
    }
    let mean = ratios.iter().sum::<f64>() / ratios.len() as f64;
    assert!(ratios.len() > 60 && (mean - 2.0).abs() < 0.06, "{} rows, twice the shift is {mean:.3} times as far", ratios.len());
    // ---- tears: rows move as wholes, sideways, further with more of it; a block twice as high tears into half as many
    let tears = |amount: f64, block: f64| -> (f64, f64, f64) {
        let (mut jumps, mut far, mut n) = (0.0, 0.0, 0.0);
        for i in 0..24 {
            let p = made(json!({"amount": amount, "block": block, "shift": 0, "noise": 0, "speed": 8, "seed": 5}), i as f64 / 8.0 + 0.01);
            let at: Vec<f64> = (0..h as usize).map(|y| row(&p, y, 1)).collect();
            for y in 1..at.len() {
                if at[y].is_nan() || at[y - 1].is_nan() {
                    continue;
                }
                jumps += ((at[y] - at[y - 1]).abs() > 12.0) as u32 as f64;
                far += ((at[y] - 320.0).abs() > 6.0) as u32 as f64;
                n += 1.0
            }
        }
        (jumps / 24.0, far / n, n)
    };
    let (a, b, c) = (tears(60.0, 40.0), tears(60.0, 160.0), tears(20.0, 40.0));
    println!("tears: {a:?} {b:?} {c:?}");
    assert!(a.0 > 4.0 && a.0 > 2.0 * b.0, "smaller blocks tear more often: {a:?} {b:?}");
    assert!(a.1 > 0.15 && a.1 > 2.0 * c.1, "more of it tears more: {a:?} {c:?}");
    // ---- blocks: a field of numbers, each pixel knows where it comes from
    let map = paint_at(w, h, |x, y| [(x / w as f64) as f32, (y / h as f64) as f32, 0.5, 1.0]);
    let (mut moved, mut whole) = (0, 0);
    for i in 0..12 {
        let p = shown(&map, (w, h), &[("glitch", json!({"amount": 90, "block": 60, "shift": 0, "noise": 0, "speed": 8, "seed": 9}))], i as f64 / 8.0 + 0.01, "rec709");
        for y in (10..h as usize - 10).step_by(9) {
            // (far enough from the sides that nothing comes from beyond them)
            for x in (180..460).step_by(9) {
                let (c, d) = (p.at(x, y), p.at(x + 1, y));
                let from = [c[0] as f64 * w as f64 - x as f64 - 0.5, c[1] as f64 * h as f64 - y as f64 - 0.5];
                // (some blocks exchange their channels or lose their steps as well: those are not looked at)
                if (c[2] - 0.5).abs() > 2e-3 || (d[2] - 0.5).abs() > 2e-3 {
                    continue;
                }
                if from[0].abs() > 8.0 && from[1].abs() > 2.0 {
                    moved += 1;
                    // (a half float at 0.5 to 1 is a third of a pixel wide)
                    // the neighbour comes from beside it
                    whole += (((d[0] - c[0]) as f64 * w as f64 - 1.0).abs() < 0.35 && (d[1] - c[1]).abs() < 2e-3) as u32
                }
            }
        }
    }
    println!("blocks: {moved} places are moved both ways, {whole} with their neighbour");
    assert!(moved > 150 && whole as f64 > 0.9 * moved as f64, "{moved} {whole}");
}

// ------------------------------------------------------------------ fx-corner-pin
/// A picture that is pinned steeply is read by its footprint: what is drawn together along one way is averaged along that way and stays as sharp as it was
/// across it; fine lines that lie across become their mean, without a pattern.
#[test]
fn a_steep_pin_stays_sharp_across() {
    let (w, h) = (1280u32, 720u32);
    // the whole height into a twelfth and into a twentieth of it
    for part in [1.0 / 4.0, 1.0 / 12.0, 1.0 / 20.0] {
        let pin = json!({"top_left": [0.0, 0.5], "top_right": [1.0, 0.5], "bottom_left": [0.0, 0.5 + part], "bottom_right": [1.0, 0.5 + part]});
        let shot = |f: &FrameRef| shown(f, (w, h), &[("corner_pin", pin.clone())], 0.0, "rec709");
        let mid = (0.5 + part * 0.5) * h as f64;
        // upright lines of three pixels stay
        let upright = paint_at(w, h, |x, _| if (x as i32 / 3) % 2 == 0 { grey(0.2) } else { grey(0.8) });
        let p = shot(&upright);
        let (mut lo, mut hi) = (1.0f32, 0.0f32);
        (200..1000).for_each(|x| (lo, hi) = (lo.min(p.at(x, mid as usize)[1]), hi.max(p.at(x, mid as usize)[1])));
        assert!(hi - lo > 0.9 * 0.6, "{part:.3}: lines across are {:.2} of 0.6", hi - lo);
        // lines along it, finer than what can be shown, are their mean everywhere
        for period in [2.0, 3.0, 5.0] {
            let level = paint_at(w, h, move |_, y| grey((0.5 + 0.3 * (TAU * y / period).sin()) as f32));
            let p = shot(&level);
            let rows: Vec<f64> = ((0.5 * h as f64) as usize + 3..((0.5 + part) * h as f64) as usize - 3).map(|y| (400..420).map(|x| p.at(x, y)[1] as f64).sum::<f64>() / 20.0).collect();
            let worst = rows.iter().map(|v| (v - 0.5).abs()).fold(0.0, f64::max);
            // a pixel covers so many lines: what is left of them at most, for an even footprint
            let r = 1.0 / part / period;
            let most = 0.3 * ((PI * r).sin() / (PI * r)).abs() + 0.025;
            println!("{part:.3}, lines of {period}: {worst:.3} of 0.3 are left in {} rows, at most {most:.3}", rows.len());
            assert!(rows.len() > 8 && worst < most, "{part:.3}, lines of {period}: {worst:.3} of 0.3 are left, at most {most:.3}");
        }
    }
}

// ------------------------------------------------------------------ fx-deband
/// What was smoothed away with the steps comes back as grain of the strength of the picture's own noise, in every frame anew; a picture without noise gets
/// none; the steps stay away.
#[test]
fn matched_grain_is_the_noise_that_was_there() {
    let noise = |sigma: f64| {
        frame_rgba(&Pic::from_fn(W as usize, H as usize, move |_, _, i, j| {
            let v = 0.25 + 0.4 * (i as f64 + 0.5) / W as f64 + 0.1 * (j as f64 + 0.5) / H as f64;
            let q = ((v * 64.0).round() / 64.0 + sigma * gauss(i, j, 5) as f64) as f32;
            grey(q)
        }))
    };
    // the standard deviation of noise, by differences across a diagonal (steps and gradients do not count)
    let level = |p: &Pic| {
        let (mut s, mut n) = (0.0, 0.0);
        for y in 20..H as usize - 20 {
            for x in 20..W as usize - 20 {
                let d = (p.at(x, y)[1] - p.at(x + 1, y)[1] - p.at(x, y + 1)[1] + p.at(x + 1, y + 1)[1]) as f64;
                (s, n) = (s + d * d / 4.0, n + 1.0)
            }
        }
        (s / n).sqrt()
    };
    for sigma in [0.0025, 0.0045] {
        let f = noise(sigma);
        let own = level(&plain(&f));
        let of = |v: f64| run(&f, "deband", json!({"strength": 100, "radius": 40, "grain": 0, "match_grain": v}));
        let (none, half, whole) = (level(&of(0.0)), level(&of(50.0)), level(&of(100.0)));
        println!("noise {own:.5}: {none:.5} {half:.5} {whole:.5}");
        assert!(none < 0.35 * own && (whole / own - 1.0).abs() < 0.12, "{own:.5}: {none:.5} {whole:.5}");
        assert!(((half * half - none * none).sqrt() / (whole * whole - none * none).sqrt() - 0.5).abs() < 0.05, "{none:.5} {half:.5} {whole:.5}");
    }
    let clean = noise(0.0);
    let of = |v: f64, t: f64| shown(&clean, (W, H), &[("deband", json!({"strength": 100, "radius": 40, "grain": 0, "match_grain": v}))], t, "rec709");
    assert!(level(&of(100.0, 0.0)) < level(&of(0.0, 0.0)) + 4e-4, "{} {}", level(&of(100.0, 0.0)), level(&of(0.0, 0.0)));
    let f = noise(0.0045);
    let at = |t: f64| shown(&f, (W, H), &[("deband", json!({"strength": 100, "match_grain": 100}))], t, "rec709");
    assert!(at(1.0).px == at(1.0).px && at(1.0).px != at(1.0 + 1.0 / 24.0).px);
}
/// Steps of eight bits become a gradient of many more tones than they were: nothing is rounded on the way.
#[test]
fn steps_are_smoothed_in_floating_point() {
    let f = paint(|x, _| {
        let v = 0.40 + 0.06 * x / W as f64;
        grey(((v * 255.0).round() / 255.0) as f32)
    });
    let tones = |p: &Pic| (0..W as usize).map(|x| (p.at(x, 180)[1] * 8192.0).round() as i32).collect::<std::collections::HashSet<_>>().len();
    let (a, p) = (plain(&f), run(&f, "deband", json!({"strength": 100, "radius": 100, "grain": 0})));
    println!("{} tones, {} after", tones(&a), tones(&p));
    assert!(tones(&a) < 20 && tones(&p) > 8 * tones(&a), "{} {}", tones(&a), tones(&p));
    // the gradient itself: within a third of a step of what was rounded
    let worst = (60..580).map(|x| (p.at(x, 180)[1] as f64 - (0.40 + 0.06 * (x as f64 + 0.5) / W as f64)).abs()).fold(0.0, f64::max);
    assert!(worst < 0.34 / 255.0, "{:.3} of a code", worst * 255.0);
}

// ------------------------------------------------------------------ fx-clarity
/// The veil is found by the darkest channel around each place and taken off in light by the share that is asked for: thin on the left, thick on the right.
#[test]
fn a_veil_is_found_by_the_dark_channel() {
    let air = 0.7f64;
    // what is there without haze: fine cells of black and of two colours, under a sky that is nothing but air
    let scene = |x: f64, y: f64| -> Option<[f64; 3]> {
        if y < 90.0 {
            return None;
        }
        Some(match ((x / 5.0).floor() as i64 + (y / 5.0).floor() as i64).rem_euclid(3) {
            0 => [0.0; 3],
            1 => [0.5, 0.25, 0.1],
            _ => [0.1, 0.2, 0.4],
        })
    };
    let through = |x: f64| if x < 320.0 { 0.75 } else { 0.45 };
    let f = paint(move |x, y| {
        let c = scene(x, y).map_or([air; 3], |c| c.map(|v| v * through(x) + air * (1.0 - through(x))));
        [code(c[0]) as f32, code(c[1]) as f32, code(c[2]) as f32, 1.0]
    });
    for amount in [100.0f64, 50.0] {
        let p = run(&f, "dehaze", json!({"amount": amount, "shadows": 0, "saturation": 0}));
        for (x0, t) in [(60usize, 0.75f64), (420, 0.45)] {
            for k in 0..3 {
                // the mean of each kind of cell
                let (mut got, mut n) = ([0.0; 3], 0.0);
                for y in 180..300 {
                    for x in x0..x0 + 150 {
                        let (u, v) = (x as f64 + 0.5, y as f64 + 0.5);
                        let inner = (u % 5.0 - 2.5).abs() < 1.1 && (v % 5.0 - 2.5).abs() < 1.1;
                        if inner && ((u / 5.0).floor() as i64 + (v / 5.0).floor() as i64).rem_euclid(3) == k {
                            (0..3).for_each(|c| got[c] += lin(p.at(x, y)[c]));
                            n += 1.0
                        }
                    }
                }
                let own = [[0.0; 3], [0.5, 0.25, 0.1], [0.1, 0.2, 0.4]][k as usize];
                // (a trace of the veil stays: 8 %)
                let left = 1.0 - amount / 100.0 * 0.92 * (1.0 - t);
                for c in 0..3 {
                    let light = own[c] * t + air * (1.0 - t);
                    let want = (light - air * (1.0 - left)) / left;
                    assert!((got[c] / n - want).abs() < 0.035, "{amount} at {x0}, cell {k}, channel {c}: {:.3} not {want:.3} (it was {light:.3})", got[c] / n);
                }
            }
        }
    }
}

// ------------------------------------------------------------------ fx-lens-blur
/// The gradient of a tilted lens: sharp, bit for bit, within its width; the whole aperture beyond the feather; in between a disc that opens as it says, as wide
/// as the step of an edge shows. Turned, and as an ellipse.
#[test]
fn a_tilted_lens_opens_by_its_gradient() {
    let edge = paint(|x, _| if x < 320.0 { grey(0.2) } else { grey(0.8) });
    let detail = scene_frame(Scene::Portrait, W as usize, H as usize);
    let radius = 72.0;
    let r0 = radius * K;
    let base = json!({"radius": radius, "boost": 0, "blades": 0});
    let with = |v: Value| {
        let mut b = base.clone();
        v.as_object().unwrap().iter().for_each(|(k, x)| b[k] = x.clone());
        b
    };
    let g = json!({"focus": "linear", "center": [0.5, 0.4], "angle": 0, "width": 0.2, "feather": 0.4});
    // how far the aperture is open in a row
    let open = |y: f64| ss(0.1 * H as f64, 0.5 * H as f64, (y - 0.4 * H as f64).abs());
    let (bare, full, p) = (plain(&detail), run(&detail, "lens_blur", base.clone()), run(&detail, "lens_blur", with(g.clone())));
    let (mut sharp, mut whole) = (0f32, 0f32);
    for y in 0..H as usize {
        let m = open(y as f64 + 0.5);
        for x in 0..W as usize {
            let d = |q: &Pic| (0..3).map(|k| (p.at(x, y)[k] - q.at(x, y)[k]).abs()).fold(0f32, f32::max);
            if m == 0.0 {
                sharp = sharp.max(d(&bare))
            } else if m == 1.0 {
                whole = whole.max(d(&full))
            }
        }
    }
    assert!(sharp == 0.0 && whole < 2e-3 && max_diff(&full, &bare) > 0.1, "{sharp} where it is sharp, {whole} where it is open");
    // an upright edge through a disc of the radius of its row
    let q = run(&edge, "lens_blur", with(g));
    let (lo, hi) = (lin(0.2), lin(0.8));
    for y in [20usize, 205, 230, 250, 270, 300, 340] {
        let r = r0 * open(y as f64 + 0.5);
        for d in [-18i32, -12, -7, -3, 0, 2, 6, 11, 17] {
            let x = (d as f64 + 0.5) / r.max(1e-6);
            let part = if x <= -1.0 { 0.0 } else if x >= 1.0 { 1.0 } else { 0.5 + (x * (1.0 - x * x).sqrt() + x.asin()) / PI };
            let want = code(lo + (hi - lo) * part);
            let got = q.at((320 + d) as usize, y)[1] as f64;
            // (where it is hardly open the half of the size shows: a fortieth of the step)
            assert!((got - want).abs() < 0.02, "row {y}, radius {r:.1}, at {d}: {got:.4} not {want:.4}");
        }
    }
    // turned by a right angle it goes from left to right; an ellipse is open outside of it all around
    let t = run(&detail, "lens_blur", with(json!({"focus": "linear", "center": [0.5, 0.5], "angle": 90, "width": 0.4, "feather": 0.2})));
    let e = run(&detail, "lens_blur", with(json!({"focus": "ellipse", "center": [0.5, 0.5], "width": 0.5, "feather": 0.1})));
    let far = |a: &Pic, b: &Pic, x: usize, y: usize| (0..3).map(|k| (a.at(x, y)[k] - b.at(x, y)[k]).abs()).fold(0f32, f32::max);
    for y in (0..H as usize).step_by(5) {
        for x in (0..W as usize).step_by(5) {
            let (u, v) = (x as f64 + 0.5 - 320.0, y as f64 + 0.5 - 180.0);
            if u.abs() < 72.0 {
                assert!(far(&t, &bare, x, y) == 0.0, "turned, {x},{y}")
            } else if u.abs() > 72.0 + 72.0 {
                assert!(far(&t, &full, x, y) < 2e-3, "turned, {x},{y}")
            }
            // (0.6 as wide along the zone)
            let d = v.hypot(0.6 * u);
            if d < 90.0 {
                assert!(far(&e, &bare, x, y) == 0.0, "ellipse, {x},{y}")
            } else if d > 90.0 + 36.0 {
                assert!(far(&e, &full, x, y) < 2e-3, "ellipse, {x},{y}")
            }
        }
    }
    // a preview is the picture made smaller
    let mut s = Setup::new(W, H);
    s.clip.fx = vec![effect("lens_blur", with(json!({"focus": "linear", "width": 0.1, "feather": 0.4})))];
    let (pr, sq) = s.build();
    let d2 = detail.clone();
    let half = render_at(&pr, &sq, Time::ZERO, &opts(W / 2, H / 2), &move |_: &Need| Some(d2.clone()));
    let whole = run(&detail, "lens_blur", with(json!({"focus": "linear", "width": 0.1, "feather": 0.4}))).box_down(2);
    assert!(psnr(&half, &whole) > 38.0, "{:.1} dB", psnr(&half, &whole));
}
