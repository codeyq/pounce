//! The chroma keyer against plates whose matte is known: glass, soft edges, hair, uneven light, colours next to the screen's.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;

use pn_render::*;
use serde_json::{Value, json};

const W: usize = 960;
const H: usize = 540;
type L3 = [f32; 3];
fn lin(c: L3) -> L3 {
    c.map(|v| v.powf(2.4))
}
/// Disc with a ramp `s` pixels wide.
fn disc(x: f32, y: f32, cx: f32, cy: f32, r: f32, s: f32) -> f32 {
    ((r - (x - cx).hypot(y - cy)) / s + 0.5).clamp(0.0, 1.0)
}
/// Foreground alpha and colour (linear): a head with hair, a soft disc, glass.
fn subject(x: f32, y: f32) -> (f32, L3) {
    let (skin, hair, glass) = (lin([0.75, 0.52, 0.42]), lin([0.18, 0.12, 0.09]), lin([0.6, 0.62, 0.64]));
    let head = disc(x, y, 300.0, 270.0, 150.0, 1.2);
    let soft = disc(x, y, 650.0, 180.0, 75.0, 40.0);
    let pane = if (575.0..875.0).contains(&x) && (350.0..475.0).contains(&y) { 0.5 } else { 0.0 };
    let mut a = head.max(soft).max(pane);
    let mut c = if pane > 0.0 { glass } else { skin };
    let a0 = (y - 270.0).atan2(x - 300.0);
    let r = (x - 300.0).hypot(y - 270.0);
    if (149.0..215.0).contains(&r) {
        let k = (a0 / std::f32::consts::TAU * 40.0 + r * 0.01).rem_euclid(1.0) - 0.5;
        let d = k.abs() / 40.0 * std::f32::consts::TAU * r;
        let strand = (1.6 - d).clamp(0.0, 1.0) * (1.0 - (r - 149.0) / 90.0);
        if strand > a {
            (a, c) = (strand, hair)
        }
    }
    if disc(x, y, 300.0, 270.0, 60.0, 1.2) > 0.5 {
        c = lin([0.85, 0.8, 0.2]) // a yellow shirt
    }
    (a, c)
}
fn truth() -> Vec<f32> {
    (0..H * W).map(|i| subject((i % W) as f32 + 0.5, (i / W) as f32 + 0.5).0).collect()
}
/// Light falls off over the screen by `fall`; a little noise.
fn plate(screen: L3, fall: f32, enc: impl Fn(f32) -> f32 + Sync) -> FrameRef {
    frame(&Pic::from_fn(W, H, |_, _, i, j| {
        let (x, y) = (i as f32 + 0.5, j as f32 + 0.5);
        let (a, f) = subject(x, y);
        let light = 1.0 - fall * (x / W as f32 - 0.5) - 0.3 * fall * (y / H as f32 - 0.5);
        let c: L3 = std::array::from_fn(|k| {
            let l = screen[k] * light * (1.0 - a) + f[k] * a;
            enc(l) + gauss(i, j, 7 + k as u32) * 0.004
        });
        [c[0], c[1], c[2], 1.0]
    }))
}
fn key(f: &FrameRef, space: &str, v: Value) -> Pic {
    let mut s = Setup::space(W as u32, H as u32, space);
    s.clip.fx = vec![effect("chroma_key", v)];
    let (p, q) = s.build();
    let f = f.clone();
    render_at(&p, &q, Time::ZERO, &RenderOpts { transparent: true, ..opts(W as u32, H as u32) }, &move |_: &Need| Some(f.clone()))
}
fn with(mut v: Value, k: &str, x: Value) -> Value {
    v[k] = x;
    v
}
/// Mean and largest deviation of `p`'s channel 0 from `want` over the pixels `on` picks.
fn off(p: &Pic, want: &[f32], on: impl Fn(usize, usize) -> bool) -> (f32, f32) {
    let (mut sum, mut n, mut worst) = (0.0, 0, 0f32);
    for y in 0..H {
        for x in 0..W {
            if on(x, y) {
                let d = (p.at(x, y)[0] - want[y * W + x]).abs();
                (sum, n, worst) = (sum + d, n + 1, worst.max(d));
            }
        }
    }
    (sum / n.max(1) as f32, worst)
}
fn glass(x: usize, y: usize) -> bool {
    (580..870).contains(&x) && (355..470).contains(&y)
}
fn soft(x: usize, y: usize) -> bool {
    (x as f32 - 650.0).hypot(y as f32 - 180.0) < 100.0
}

#[test]
fn mattes_of_known_plates() {
    let t = truth();
    let code = |l: f32| l.max(0.0).powf(1.0 / 2.4);
    let screens = [("green", lin([0.12, 0.62, 0.22])), ("dull green", lin([0.3, 0.6, 0.32])), ("blue", lin([0.1, 0.2, 0.7]))];
    for (what, screen) in screens {
        for fall in [0.0, 0.5] {
            let f = plate(screen, fall, code);
            // the colour as picked, and one only near it
            let srgb = screen.map(|l| if l < 0.0031308 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 });
            let rough = if screen[1] > screen[2] { [0.05, 0.8, 0.15, 1.0] } else { [0.05, 0.1, 0.8, 1.0] };
            for (how, color) in [("picked", json!([srgb[0], srgb[1], srgb[2], 1.0])), ("roughly", json!(rough))] {
                let m = key(&f, "rec709", json!({"color": color, "view": "matte"}));
                let case = format!("{what}, fall {fall}, {how}");
                let (clean, _) = off(&m, &t, |x, y| t[y * W + x] == 0.0 && !soft(x, y) && !glass(x, y));
                let (solid, _) = off(&m, &t, |x, y| t[y * W + x] == 1.0);
                let (pane, hollow) = off(&m, &t, glass);
                let (edge, worst) = off(&m, &t, |x, y| soft(x, y) && (0.02..0.98).contains(&t[y * W + x]));
                let (hair, _) =
                    off(&m, &t, |x, y| (0.05..0.95).contains(&t[y * W + x]) && (x as f32 - 300.0).hypot(y as f32 - 270.0) < 220.0);
                if std::env::var_os("KEY_PROFILE").is_some() {
                    let row: Vec<String> =
                        (0..24).map(|i| 650 + 50 + i * 2).map(|x| format!("{:.2}/{:.2}", t[180 * W + x], m.at(x, 180)[0])).collect();
                    eprintln!("{}", row.join(" "))
                }
                eprintln!(
                    "{case}: screen {clean:.4} solid {solid:.4} glass {pane:.3} (worst {hollow:.3}) soft {edge:.3} (worst {worst:.3}) hair {hair:.3}"
                );
                assert!(clean < 0.004, "{case}: the screen is not clean: {clean}");
                assert!(solid < 0.01, "{case}: holes in the subject: {solid}");
                assert!(pane < 0.12 && hollow < 0.4, "{case}: glass off by {pane}, at worst {hollow}");
                assert!(edge < 0.04 && worst < 0.32, "{case}: soft edge off by {edge}, at worst {worst}");
                assert!(hair < 0.1, "{case}: hair off by {hair}");
            }
        }
    }
}
#[test]
fn colours_survive_despill() {
    let code = |l: f32| l.max(0.0).powf(1.0 / 2.4);
    let f = plate(lin([0.12, 0.62, 0.22]), 0.3, code);
    for despill in [0, 60, 100] {
        let k = key(&f, "rec709", json!({"color": [0.12, 0.62, 0.22, 1.0], "despill": despill}));
        for ((x, y), want) in [((300, 270), [0.85, 0.8, 0.2]), ((300, 360), [0.75, 0.52, 0.42])] {
            let c: Vec<f32> = (0..3).map(|i| (-2..=2).map(|d| k.at((x + d) as usize, y)[i]).sum::<f32>() / 5.0).collect();
            assert!((0..3).all(|i| (c[i] - want[i]).abs() < 0.02), "despill {despill} at {x},{y}: {c:?} want {want:?}");
        }
        // what shines through glass is the screen's share taken out: its colour is the glass's
        let c = k.at(725, 412);
        let (r, g, b) = (c[0] / c[3], c[1] / c[3], c[2] / c[3]);
        if despill > 0 {
            assert!(c[3] > 0.35 && (g - r).abs() < 0.09 && (g - b).abs() < 0.09, "despill {despill}: glass {r} {g} {b} alpha {}", c[3]);
        }
    }
    // neutral things with green light on them become neutral
    let s = lin([0.12, 0.62, 0.22]);
    let grey = frame(&Pic::from_fn(W, H, |_, _, x, _| {
        let l: L3 = if x < 480 { s } else { std::array::from_fn(|k| 0.3 + 0.12 * s[k]) };
        let c = l.map(code);
        [c[0], c[1], c[2], 1.0]
    }));
    let k = key(&grey, "rec709", json!({"color": [0.12, 0.62, 0.22, 1.0], "despill": 100}));
    let c = k.at(700, 270);
    assert!(c[3] > 0.9 && (c[1] - c[0]).abs() < 0.015 && (c[1] - c[2]).abs() < 0.015, "{c:?}");
}
/// Log clips are keyed in the light of the scene and give the same mattes.
#[test]
fn log_footage_keys_like_display_footage() {
    let t = truth();
    let cs = pn_color::find_space("slog3-sgamut3cine").unwrap().space;
    let m = pn_color::Gamut::Rec709.to(cs.gamut);
    let screen = lin([0.12, 0.62, 0.22]);
    // the same light, recorded in S-Log3
    let f = frame(&Pic::from_fn(W, H, |_, _, i, j| {
        let (a, c) = subject(i as f32 + 0.5, j as f32 + 0.5);
        let l: [f64; 3] = std::array::from_fn(|k| (screen[k] * (1.0 - a) + c[k] * a) as f64);
        let v = m.apply(l).map(|x| cs.tf.encode(x) as f32);
        [v[0] + gauss(i, j, 3) * 0.002, v[1] + gauss(i, j, 4) * 0.002, v[2] + gauss(i, j, 5) * 0.002, 1.0]
    }));
    let v = json!({"color": [0.12, 0.62, 0.22, 1.0]});
    let m = key(&f, "slog3-sgamut3cine", with(v.clone(), "view", json!("matte")));
    let (clean, _) = off(&m, &t, |x, y| t[y * W + x] == 0.0 && !soft(x, y) && !glass(x, y));
    let (pane, _) = off(&m, &t, glass);
    let (edge, worst) = off(&m, &t, |x, y| soft(x, y) && (0.02..0.98).contains(&t[y * W + x]));
    assert!(clean < 0.004 && pane < 0.12 && edge < 0.2 && worst < 0.45, "{clean} {pane} {edge} {worst}");
    // light from behind wraps in the light of the picture below: a wrap of white stays below white
    let k = key(&f, "slog3-sgamut3cine", with(v, "light_wrap", json!(0)));
    assert!(k.at(300, 360)[3] > 0.98 && k.at(20, 20)[3] < 0.01);
}

/// CIEDE2000 of two Rec.709 display pictures' colours (gamma 2.4).
fn de2000(a: L3, b: L3) -> f32 {
    let lab = |c: L3| -> [f64; 3] {
        let l = c.map(|v| (v.max(0.0) as f64).powf(2.4));
        let m = [
            [0.4123907993, 0.3575843394, 0.1804807884],
            [0.2126390059, 0.7151686788, 0.0721923154],
            [0.0193308187, 0.1191947798, 0.9505321522],
        ];
        let x: [f64; 3] = std::array::from_fn(|i| (0..3).map(|k| m[i][k] * l[k]).sum::<f64>() / [0.95047, 1.0, 1.08883][i]);
        let f = |t: f64| if t > (6.0f64 / 29.0).powi(3) { t.cbrt() } else { t / (3.0 * (6.0f64 / 29.0).powi(2)) + 4.0 / 29.0 };
        [116.0 * f(x[1]) - 16.0, 500.0 * (f(x[0]) - f(x[1])), 200.0 * (f(x[1]) - f(x[2]))]
    };
    let ([l1, a1, b1], [l2, a2, b2]) = (lab(a), lab(b));
    let rad = std::f64::consts::PI / 180.0;
    let cm = (a1.hypot(b1) + a2.hypot(b2)) / 2.0;
    let g = 0.5 * (1.0 - (cm.powi(7) / (cm.powi(7) + 25f64.powi(7))).sqrt());
    let (a1p, a2p) = ((1.0 + g) * a1, (1.0 + g) * a2);
    let (c1, c2) = (a1p.hypot(b1), a2p.hypot(b2));
    let hue = |a: f64, b: f64| (b.atan2(a) / rad).rem_euclid(360.0);
    let (h1, h2) = (hue(a1p, b1), hue(a2p, b2));
    let (dl, dc) = (l2 - l1, c2 - c1);
    let mut dh = h2 - h1;
    if c1 * c2 == 0.0 {
        dh = 0.0
    } else if dh > 180.0 {
        dh -= 360.0
    } else if dh < -180.0 {
        dh += 360.0
    }
    let dh2 = 2.0 * (c1 * c2).sqrt() * (dh * rad / 2.0).sin();
    let (lm, cp) = ((l1 + l2) / 2.0, (c1 + c2) / 2.0);
    let hm = if c1 * c2 == 0.0 {
        h1 + h2
    } else if (h1 - h2).abs() > 180.0 {
        if h1 + h2 < 360.0 { (h1 + h2 + 360.0) / 2.0 } else { (h1 + h2 - 360.0) / 2.0 }
    } else {
        (h1 + h2) / 2.0
    };
    let t = 1.0 - 0.17 * ((hm - 30.0) * rad).cos() + 0.24 * (2.0 * hm * rad).cos() + 0.32 * ((3.0 * hm + 6.0) * rad).cos()
        - 0.2 * ((4.0 * hm - 63.0) * rad).cos();
    let dt = 30.0 * (-((hm - 275.0) / 25.0).powi(2)).exp();
    let rc = 2.0 * (cp.powi(7) / (cp.powi(7) + 25f64.powi(7))).sqrt();
    let sl = 1.0 + 0.015 * (lm - 50.0).powi(2) / (20.0 + (lm - 50.0).powi(2)).sqrt();
    let (sc, sh) = (1.0 + 0.045 * cp, 1.0 + 0.015 * cp * t);
    let rt = -(2.0 * dt * rad).sin() * rc;
    ((dl / sl).powi(2) + (dc / sc).powi(2) + (dh2 / sh).powi(2) + rt * (dc / sc) * (dh2 / sh)).max(0.0).sqrt() as f32
}
/// Eight surfaces of a green screen shot, each with up to 30 per cent of the screen's light on it, against what the surfaces are (the reviewer's
/// table). Spill of skin and hair is taken out, the colours themselves are not touched where they have none.
#[test]
fn spill_of_skin_and_hair() {
    let screen = lin([0.12, 0.62, 0.22]);
    let surfaces: [(&str, L3); 10] = [
        ("skin", [0.75, 0.52, 0.42]),
        ("dark skin", [0.36, 0.24, 0.19]),
        ("blond", [0.72, 0.62, 0.42]),
        ("white", [0.85, 0.85, 0.85]),
        ("grey hair", [0.35, 0.35, 0.35]),
        ("black hair", [0.10, 0.09, 0.09]),
        ("yellow", [0.85, 0.8, 0.2]),
        ("red", [0.7, 0.15, 0.12]),
        ("khaki", [0.50, 0.49, 0.30]),
        ("blue", [0.2, 0.3, 0.65]),
    ];
    let spills = [0.0f32, 0.03, 0.08, 0.15, 0.30];
    let f = frame(&Pic::from_fn(W, H, |_, _, i, j| {
        let (k, n) = (j as usize / (H / surfaces.len()), i as usize / (W / spills.len()));
        let edge = (j as usize % (H / surfaces.len())) < 4 || (i as usize % (W / spills.len())) < 10;
        let base = lin(surfaces[k.min(surfaces.len() - 1)].1);
        let l: L3 = if edge { screen } else { std::array::from_fn(|c| base[c] + spills[n.min(spills.len() - 1)] * screen[c]) };
        [l[0].powf(1.0 / 2.4), l[1].powf(1.0 / 2.4), l[2].powf(1.0 / 2.4), 1.0]
    }));
    let at = |p: &Pic, k: usize, n: usize| -> L3 {
        let c = p.at(n * (W / spills.len()) + W / spills.len() / 2, k * (H / surfaces.len()) + H / surfaces.len() / 2);
        [c[0], c[1], c[2]]
    };
    let mut table = vec![];
    for despill in [0.0f32, 60.0, 100.0] {
        let p = key(&f, "rec709", json!({"color": [0.12, 0.62, 0.22, 1], "despill": despill}));
        for (k, (name, c)) in surfaces.iter().enumerate() {
            let row: Vec<f32> = (0..spills.len()).map(|n| de2000(at(&p, k, n), *c)).collect();
            println!("SPILL {despill:>3} {name:10} {}", row.iter().map(|v| format!("{v:5.1}")).collect::<Vec<_>>().join(" "));
            table.push((despill, *name, row))
        }
    }
    let of = |d: f32, n: &str| table.iter().find(|t| t.0 == d && t.1 == n).unwrap().2.clone();
    // what has no spill keeps its colour at every setting
    for (d, name, row) in &table {
        let most = if *d > 0.0 { 1.5 } else { 0.5 };
        assert!(row[0] < most, "{name} at {d}: {}", row[0])
    }
    // what has some is cleaned: spill of 15 and 30 per cent. (At 30 per cent grey, white and black surfaces are keyed in part: the matte, not the despill.)
    for (name, half, all) in [("skin", 3.5, 5.5), ("dark skin", 6.5, 9.5)] {
        let r = of(100.0, name);
        assert!(r[3] < half && r[4] < all, "{name} at 100: {r:?}")
    }
    for (name, at15) in [("grey hair", 1.5), ("black hair", 6.0), ("white", 1.5)] {
        let r = of(100.0, name);
        assert!(r[3] < at15, "{name} at 100: {r:?}")
    }
    // the setting does something
    let (none, full) = (of(0.0, "skin"), of(100.0, "skin"));
    assert!(full[4] < none[4] * 0.6, "skin {none:?} -> {full:?}");
}

/// A subject lit from one side, textured and grainy: nothing of it may become transparent because its light lies near the line between the screen and
/// its own colour. Skin, cloth of several colours and the two lights of a room.
#[test]
fn shading_is_not_transparency() {
    let screen = lin([0.12, 0.62, 0.22]);
    let cloths: [(&str, L3); 6] = [
        ("skin", [0.75, 0.52, 0.42]),
        ("dark skin", [0.36, 0.24, 0.19]),
        ("white", [0.85, 0.84, 0.82]),
        ("grey", [0.45, 0.45, 0.46]),
        ("red", [0.7, 0.15, 0.12]),
        ("blue", [0.2, 0.3, 0.65]),
    ];
    for warm in [1.0f32, 1.5] {
        let f = frame(&Pic::from_fn(W, H, |_, _, i, j| {
            let (n, k) = ((i as usize * 3 / W).min(2), (j as usize * 2 / H).min(1));
            let c = lin(cloths[n + 3 * k].1);
            let (u, v) = ((i as f32 % (W as f32 / 3.0)) / (W as f32 / 3.0), (j as f32 % (H as f32 / 2.0)) / (H as f32 / 2.0));
            // light falls from 1 to a third across every cloth; a fine texture and grain on it
            let shade = (1.0 - 0.67 * u) * (1.0 + 0.06 * ((i * 7 + j * 13) % 11) as f32 / 11.0 - 0.03);
            let edge = u < 0.02 || v < 0.03 || u > 0.98 || v > 0.97;
            let l: L3 = if edge { screen } else { std::array::from_fn(|k| c[k] * shade * [1.0f32, 0.92, 0.80][k].powf(warm - 1.0)) };
            let e: L3 = std::array::from_fn(|k| (l[k].max(0.0)).powf(1.0 / 2.4) + gauss(i, j, 3 + k as u32) * 0.006);
            [e[0], e[1], e[2], 1.0]
        }));
        let m = key(&f, "rec709", json!({"color": [0.12, 0.62, 0.22, 1], "view": "matte"}));
        let mut bad = vec![];
        for n in 0..6 {
            let (x0, y0) = ((n % 3) * W / 3, (n / 3) * H / 2);
            let (mut low, mut sum, mut count, mut under) = (1f32, 0f64, 0usize, 0usize);
            for y in y0 + H / 2 / 10..y0 + H / 2 * 9 / 10 {
                for x in x0 + W / 3 / 10..x0 + W / 3 * 9 / 10 {
                    let a = m.at(x, y)[0];
                    low = low.min(a);
                    sum += a as f64;
                    under += (a < 0.9) as usize;
                    count += 1
                }
            }
            let mean = sum / count as f64;
            println!("SOLID warm {warm} {:10} mean {mean:.4} lowest {low:.3} under 0.9: {:.4}", cloths[n].0, under as f64 / count as f64);
            if mean < 0.985 || under as f64 / count as f64 > 0.005 {
                bad.push(format!("{} warm {warm}: mean {mean:.4}, {:.4} under 0.9, lowest {low}", cloths[n].0, under as f64 / count as f64))
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }
}

/// A soft (defocused, moving) edge of skin has skin's colour, not a mix with the screen: the straight colour of what is left, against the truth.
#[test]
fn soft_edges_have_the_colour_of_what_they_are() {
    let code = |l: f32| l.max(0.0).powf(1.0 / 2.4);
    for (what, fall) in [("even", 0.0f32), ("uneven", 0.5)] {
        let f = plate(lin([0.12, 0.62, 0.22]), fall, code);
        for despill in [0, 60, 100] {
            let p = key(&f, "rec709", json!({"color": [0.12, 0.62, 0.22, 1], "despill": despill}));
            let (mut worst, mut sum, mut n) = (0f32, 0f64, 0);
            for y in 0..H {
                for x in 0..W {
                    let (a, _) = subject(x as f32 + 0.5, y as f32 + 0.5);
                    if !soft(x, y) || !(0.3..0.9).contains(&a) {
                        continue;
                    }
                    let c = p.at(x, y);
                    if c[3] < 0.05 {
                        continue;
                    }
                    let d = de2000([c[0] / c[3], c[1] / c[3], c[2] / c[3]], [0.75, 0.52, 0.42]);
                    worst = worst.max(d);
                    sum += d as f64;
                    n += 1
                }
            }
            println!("EDGE {what:7} despill {despill:>3}: mean {:.2} worst {worst:.1} ({n} pixels)", sum / n as f64);
            assert!(n > 500 && sum / (n as f64) < 4.0, "{what} despill {despill}: {:.2}", sum / n as f64);
        }
    }
}
