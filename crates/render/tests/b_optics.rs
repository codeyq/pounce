//! fx-optics: the diffraction of an aperture has a spike across every edge of its blades, as many as they are when they are even and twice as many
//! when they are odd, turned with them, none of a round opening, wider in red than in blue, and moves light without adding any; reflections of a lens
//! lie where the line through the middle of the frame mirrors and scales a highlight, each with its share of its light, in proportion to it.
//! Presets are stored pictures (`stored/optics_*.png`, 8 bit, 320 x 180; POUNCE_BLESS=1 makes them again, and then somebody looks at them).
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};

/// Light of a code of the output.
fn light(c: f32) -> f64 {
    let c = c as f64;
    c.signum() * c.abs().powf(2.4)
}
/// Discs of light (middle, radius, light) on black, of the size w by h; through an effect.
fn lit(w: usize, h: usize, discs: &[((f32, f32), f32, f32)], fx: Option<(&str, Value)>) -> Vec<[f64; 3]> {
    let pic = Pic::from_fn(w, h, |_, _, i, j| {
        let mut l = 0.0f32;
        for ((x, y), r, v) in discs {
            // the share of the pixel that is inside, by 4 by 4 places
            let mut n = 0;
            for s in 0..16 {
                let (px, py) = (i as f32 + (s % 4) as f32 * 0.25 + 0.125, j as f32 + (s / 4) as f32 * 0.25 + 0.125);
                n += ((px - x).hypot(py - y) < *r) as u32
            }
            l += v * n as f32 / 16.0
        }
        let c = l.powf(1.0 / 2.4);
        [c, c, c, 1.0]
    });
    let mut s = Setup::new(w as u32, h as u32);
    if let Some((kind, v)) = fx {
        s.clip.fx = vec![effect(kind, v)];
    }
    let (p, q) = s.build();
    let f = frame_rgba(&pic);
    render_at(&p, &q, Time::ZERO, &opts(w as u32, h as u32), &move |_: &Need| Some(f.clone())).px.iter().map(|c| [light(c[0]), light(c[1]), light(c[2])]).collect()
}
fn lum(c: [f64; 3]) -> f64 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}
fn sample(v: &[[f64; 3]], w: usize, x: f64, y: f64) -> [f64; 3] {
    let (x, y) = (x - 0.5, y - 0.5);
    let (i, j) = (x.floor() as usize, y.floor() as usize);
    let (a, b) = (x - i as f64, y - j as f64);
    let at = |i: usize, j: usize| v[j * w + i];
    std::array::from_fn(|c| (at(i, j)[c] * (1.0 - a) + at(i + 1, j)[c] * a) * (1.0 - b) + (at(i, j + 1)[c] * (1.0 - a) + at(i + 1, j + 1)[c] * a) * b)
}

// ------------------------------------------------------------------ diffraction
const S: usize = 400;
const MID: f32 = 200.0;
fn diffracted(v: Value) -> Vec<[f64; 3]> {
    let mut v = v;
    for (k, x) in [("size", json!(2.0)), ("reach", json!(150.0)), ("amount", json!(400.0)), ("threshold", json!(0.1)), ("dispersion", json!(0.0))] {
        if v.get(k).is_none() {
            v[k] = x
        }
    }
    lit(S, S, &[((MID, MID), 2.5, 1.0)], Some(("optics_diffraction", v)))
}
/// Light on a circle about the point, every half degree (clockwise from the right, as the picture lies).
fn ring(v: &[[f64; 3]], r: f64) -> Vec<f64> {
    (0..720).map(|k| {
        let a = (k as f64 * 0.5).to_radians();
        lum(sample(v, S, MID as f64 + r * a.cos(), MID as f64 + r * a.sin()))
    }).collect()
}
/// Angles of the spikes: places of the ring that are the most of their neighbourhood and far above what lies between them.
fn spikes(p: &[f64]) -> Vec<f64> {
    let mut sorted = p.to_vec();
    sorted.sort_by(f64::total_cmp);
    // (what lies between spikes: many of them fill much of the ring)
    let usual = sorted[sorted.len() / 10];
    let n = p.len();
    let top = p.iter().cloned().fold(0.0, f64::max);
    // (and of a fifth of the light of the brightest at least: spikes are alike, what the grid of pixels makes of a slanted one is not)
    (0..n).filter(|i| p[*i] > (usual * 6.0).max(top * 0.2) + 1e-9 && (1..=8).all(|d| p[*i] >= p[(i + d) % n] && p[*i] > p[(i + n - d) % n])).map(|i| i as f64 * 0.5).collect()
}
fn apart(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}
#[test]
fn spikes_follow_the_blades() {
    for (blades, rotation) in [(6, 0.0), (5, 0.0), (7, 0.0), (8, 0.0), (6, 10.0), (9, 25.0)] {
        let v = diffracted(json!({"blades": blades, "rotation": rotation}));
        let rr = ring(&v, 36.0);
        let got = spikes(&rr);
        // a spike across every edge: along the normals of the blades, and the other way
        let mut want: Vec<f64> = (0..blades).flat_map(|k| {
            let a = rotation + (k as f64 + 0.5) * 360.0 / blades as f64;
            [a.rem_euclid(360.0), (a + 180.0).rem_euclid(360.0)]
        }).collect();
        want.sort_by(f64::total_cmp);
        want.dedup_by(|a, b| apart(*a, *b) < 0.1);
        println!("{blades} blades, turned {rotation}°: {} spikes {got:?}", got.len());
        assert_eq!(got.len(), if blades % 2 == 0 { blades } else { 2 * blades }, "{blades}: {got:?}");
        for a in &want {
            let near = got.iter().map(|g| apart(*g, *a)).fold(f64::MAX, f64::min);
            assert!(near <= 1.5, "{blades}: no spike at {a}° ({got:?})");
        }
    }
    // a round opening has none
    let v = diffracted(json!({"blades": 6, "roundness": 100}));
    let r = ring(&v, 36.0);
    let (lo, hi) = (r.iter().cloned().fold(f64::MAX, f64::min), r.iter().cloned().fold(0.0, f64::max));
    println!("round: {lo:.3e} to {hi:.3e}");
    assert!(spikes(&r).is_empty() && hi < lo * 2.0, "{lo} {hi}");
}
/// Light is moved, not made: the picture holds as much as before, and a fair part of it lies away from the point.
#[test]
fn diffraction_moves_light_and_adds_none() {
    let before: Vec<[f64; 3]> = lit(S, S, &[((MID, MID), 2.5, 1.0)], None);
    for v in [json!({"blades": 6}), json!({"blades": 7, "roundness": 40, "dispersion": 100}), json!({"blades": 5, "amount": 100})] {
        let after = diffracted(v.clone());
        for c in 0..3 {
            let (a, b): (f64, f64) = (before.iter().map(|p| p[c]).sum(), after.iter().map(|p| p[c]).sum());
            let away: f64 = after.iter().enumerate().filter(|(k, _)| ((k % S) as f32 + 0.5 - MID).hypot((k / S) as f32 + 0.5 - MID) > 6.0).map(|(_, p)| p[c]).sum();
            println!("{v}: channel {c}: {a:.3} before, {b:.3} after, {:.1} % away from the point", away / a * 100.0);
            assert!((a - b).abs() < a * 0.005, "{v} {c}: {a} {b}");
            assert!(away > a * 0.01, "{v} {c}: {away} of {a}");
        }
    }
}
/// The pattern of a longer wavelength is larger: of a round opening, whose rings fade as the third power of how far they are, red brings as much more
/// light to a ring about the point as its wavelength is longer than that of blue, when the colours spread.
#[test]
fn red_lies_further_out_than_blue() {
    for (spread, want) in [(100.0, 610.0 / 465.0), (0.0, 1.0)] {
        let v = diffracted(json!({"blades": 6, "roundness": 100, "dispersion": spread}));
        let light = |c: usize| -> f64 { v.iter().enumerate().filter(|(k, _)| (10.0..45.0).contains(&(((k % S) as f32 + 0.5 - MID).hypot((k / S) as f32 + 0.5 - MID)))).map(|(_, p)| p[c]).sum() };
        let ratio = light(0) / light(2);
        println!("spread {spread}: red {:.4}, blue {:.4}: {ratio:.3}", light(0), light(2));
        assert!((ratio - want).abs() < if spread > 0.0 { 0.08 } else { 0.01 } * want, "{spread}: {ratio} not {want}");
    }
}

// ------------------------------------------------------------------ reflections
const W: usize = 640;
const H: usize = 360;
/// The middle and the light (per colour) of what was added inside a circle.
fn blob(add: &[[f64; 3]], at: (f64, f64), r: f64) -> ((f64, f64), [f64; 3], (f64, f64)) {
    let (mut e, mut x, mut y, mut sum) = ([0.0; 3], 0.0, 0.0, 0.0);
    let mut cells = vec![];
    for j in ((at.1 - r).floor().max(0.0) as usize)..((at.1 + r).ceil() as usize).min(H) {
        for i in ((at.0 - r).floor().max(0.0) as usize)..((at.0 + r).ceil() as usize).min(W) {
            let (px, py) = (i as f64 + 0.5, j as f64 + 0.5);
            if (px - at.0).hypot(py - at.1) > r {
                continue;
            }
            let a = add[j * W + i];
            (0..3).for_each(|c| e[c] += a[c]);
            let l = lum(a);
            (x, y, sum) = (x + l * px, y + l * py, sum + l);
            cells.push((px, py, l))
        }
    }
    let m = (x / sum, y / sum);
    let (vx, vy) = cells.iter().fold((0.0, 0.0), |s, c| (s.0 + c.2 * (c.0 - m.0).powi(2), s.1 + c.2 * (c.1 - m.1).powi(2)));
    (m, e, (vx / sum, vy / sum))
}
fn reflected(lens: usize, l: f32, v: Value) -> (Vec<[f64; 3]>, [f64; 3]) {
    let mut v = v;
    v["lens"] = json!(["spherical", "anamorphic", "vintage"][lens]);
    for (k, x) in [("threshold", json!(0.1)), ("dispersion", json!(0.0)), ("size", json!(25.0))] {
        if v.get(k).is_none() {
            v[k] = x
        }
    }
    let disc = [((0.3 * W as f32, 0.32 * H as f32), 3.0, l)];
    let before = lit(W, H, &disc, None);
    let after = lit(W, H, &disc, Some(("optics_reflections", v)));
    // the light above the level, of every colour
    let high: f64 = before.iter().map(|p| (p[1] - 0.1).max(0.0)).sum();
    (after.iter().zip(&before).map(|(a, b)| std::array::from_fn(|c| a[c] - b[c])).collect(), [high; 3])
}
#[test]
fn reflections_lie_on_the_line_through_the_middle() {
    for lens in 0..3 {
        let (add, high) = reflected(lens, 1.0, json!({}));
        let p = (0.3 * W as f64, 0.32 * H as f64);
        let mid = (0.5 * W as f64, 0.5 * H as f64);
        for (k, blur, share, wide, tint) in pn_render::fx::reflections_of(lens) {
            let (k, blur, share, wide) = (k as f64, blur as f64, share as f64, wide as f64);
            let at = (mid.0 + k * (p.0 - mid.0), mid.1 + k * (p.1 - mid.1));
            // as large as the highlight and its blur, both scaled with it
            let r = (3.0 + 3.0 * blur * H as f64 * 0.25 * wide) * k.abs() + 4.0;
            let (m, e, spread) = blob(&add, at, r);
            let want: [f64; 3] = std::array::from_fn(|c| high[c] * share * tint[c] as f64);
            println!("lens {lens}, {k}: at ({:.2}, {:.2}), not ({:.2}, {:.2}); light {:.4} of {:.4}; wide {:.2}", m.0, m.1, at.0, at.1, e[1], want[1], (spread.0 / spread.1).sqrt());
            assert!((m.0 - at.0).hypot(m.1 - at.1) < 0.6, "lens {lens} at {k}");
            for c in 0..3 {
                assert!((e[c] - want[c]).abs() < want[c] * 0.05 + 1e-4, "lens {lens} at {k}, colour {c}: {} not {}", e[c], want[c]);
            }
            // a squeezing lens blurs wider than high: as much as the blur and the highlight make it (both of them scaled with it)
            let (disc, sx, sy) = (9.0 / 4.0, blur as f64 * H as f64 * 0.25 * wide, blur as f64 * H as f64 * 0.25);
            let ratio = ((disc + sx * sx) / (disc + sy * sy)).sqrt();
            assert!(((spread.0 / spread.1).sqrt() - ratio).abs() < 0.15 * ratio, "lens {lens} at {k}: {spread:?} not {ratio}");
        }
    }
}
/// In light of the scene: twice the light above the level makes reflections of twice the light.
#[test]
fn reflections_are_in_proportion_to_their_light() {
    let total = |l: f32| {
        let (add, high) = reflected(0, l, json!({"amount": 150}));
        (add.iter().map(|p| p[1]).sum::<f64>(), high[1])
    };
    let (a, ha) = total(0.4);
    let (b, hb) = total(0.7);
    println!("{a:.4} of {ha:.3}, {b:.4} of {hb:.3}");
    assert!((b / a - hb / ha).abs() < 0.01 * hb / ha, "{} {}", b / a, hb / ha);
    // below the level nothing
    let (c, _) = total(0.09);
    assert!(c.abs() < 1e-6, "{c}");
}

// ------------------------------------------------------------------ presets
const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/stored");
const LOG: &str = "slog3-sgamut3cine";
/// Lamps of a street at night, recorded in S-Log3: their light far above white, as a camera keeps it.
fn street(w: usize, h: usize) -> pn_media::FrameRef {
    let tf = pn_color::find_space(LOG).unwrap().space.tf;
    frame_rgba(&Pic::from_fn(w, h, |x, y, i, j| {
        let mut l = [0.004 + 0.01 * y, 0.006 + 0.01 * y, 0.02 + 0.02 * y];
        let lamps = [((0.3, 0.35), 3.0, 40.0, [1.0, 0.85, 0.6]), ((0.9, 0.3), 2.0, 25.0, [0.7, 0.85, 1.0]), ((1.35, 0.6), 4.0, 12.0, [1.0, 0.6, 0.4]), ((0.6, 0.7), 1.5, 60.0, [1.0, 1.0, 1.0])];
        for ((lx, ly), r, v, c) in lamps {
            let d = ((i as f32 + 0.5) - lx * h as f32).hypot((j as f32 + 0.5) - ly * h as f32);
            let k = (r - d + 0.5).clamp(0.0, 1.0) * v;
            (0..3).for_each(|q| l[q] += k * c[q]);
        }
        let _ = x;
        let e = l.map(|v| tf.encode(v as f64) as f32);
        [e[0], e[1], e[2], 1.0]
    }))
}
#[test]
fn presets_are_the_stored_pictures() {
    let bless = std::env::var("POUNCE_BLESS").is_ok_and(|v| v == "1");
    let (w, h) = (320u32, 180u32);
    let mut sheet = Sheet::new(4, 320, 180);
    let mut seen: Vec<(String, Pic)> = vec![];
    for p in schemas::FX_PRESETS.iter().filter(|p| p.fx().starts_with("optics_")) {
        let mut v = json!({});
        for (k, x) in p.values {
            v[*k] = json!(x)
        }
        let shot = || {
            let mut s = Setup::space(w, h, LOG);
            s.clip.fx = vec![effect(p.fx(), v.clone())];
            let (pr, q) = s.build();
            let f = street(w as usize, h as usize);
            let pic = render_at(&pr, &q, Time::ZERO, &opts(w, h), &move |_: &Need| Some(f.clone()));
            Pic { px: pic.px.iter().map(|c| [c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0), 1.0]).collect(), ..pic }
        };
        let pic = shot();
        let name = p.id.replace(['/', '.'], "-");
        assert!(pic.finite() && pic.px == shot().px, "{name}");
        let file = std::path::Path::new(DIR).join(format!("{name}.png"));
        if bless {
            std::fs::write(&file, png(w as usize, h as usize, &pic.px.iter().map(|c| [0, 1, 2].map(|k| (c[k] * 255.0).round() as u8)).collect::<Vec<_>>())).unwrap();
        }
        let want = Pic::from_image(&pn_media::load_image(&file).unwrap_or_else(|e| panic!("{}: {e:#}", file.display())));
        let d = max_diff(&pic, &want);
        assert!(d <= 1.0 / 255.0, "{name}: {:.2} codes off", d * 255.0);
        for (other, o) in &seen {
            println!("{name} against {other}: {:.1} dB", psnr(&pic, o));
            assert!(bless || psnr(&pic, o) < 50.0, "{name} looks like {other}");
        }
        sheet.add(&name, &pic);
        seen.push((name, pic));
    }
    assert_eq!(seen.len(), 7);
    let stored = std::fs::read_dir(DIR).unwrap().filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| n.starts_with("optics_")).count();
    assert_eq!(stored, seen.len());
    if std::env::var_os("POUNCE_SHEETS").is_some() {
        println!("{}", sheet.save("optics").display());
    }
}
