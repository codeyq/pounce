//! Generators that move (title-generators): the leader and its hand, noise, the clock of the timeline, against formulas written here.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::f64::consts::TAU;

fn shot(kind: &str, v: Value, w: u32, h: u32, t: f64, dur: f64, start_tc: Option<Time>) -> Pic {
    let mut s = Setup::new(w, h);
    let schema = schemas::generator(kind).unwrap();
    s.clip.kind = ClipKind::Generator;
    s.clip.media = 0;
    s.clip.generator = kind.into();
    s.clip.dur = Time::from_secs(dur);
    for (k, x) in v.as_object().unwrap() {
        s.clip.gen_params.set_json(schema, k, x, None).unwrap()
    }
    let (p, mut q) = s.build();
    if let Some(tc) = start_tc {
        Arc::make_mut(&mut q).start_tc = tc
    }
    render_at(&p, &q, q.rate.snap_down(Time::from_secs(t)), &RenderOpts { transparent: true, ..opts(w, h) }, &|_: &Need| None)
}
use std::sync::Arc;

/// The hand of the leader goes round once a second, clockwise from the top; behind it the field is darker, two rings stand, and the number is the seconds that
/// are left.
#[test]
fn the_leader_counts_down() {
    let (w, h) = (640u32, 360u32);
    let dur = 10.0;
    // of 24 frames a second
    for t in [0.0, 0.25, 0.5, 0.75, 4.125, 9.0 + 5.0 / 24.0] {
        let p = shot("countdown", json!({}), w, h, t, dur, None);
        let left = dur - t;
        let share = (left.ceil().max(1.0) - left).clamp(0.0, 1.0);
        // on a circle between the number and the rings: what is behind the hand is dark, what is before it is light
        let (mut wrong, mut n) = (0, 0);
        for i in 0..720 {
            let a = i as f64 / 720.0;
            let d = (a - share).rem_euclid(1.0);
            // not at the hand, the cross and the start
            let line = (a * 4.0 - (a * 4.0).round()).abs() < 0.12;
            if line || d < 0.02 || d > 0.98 || a < 0.02 || a > 0.98 {
                continue;
            }
            let r = 0.45 * h as f64;
            let (x, y) = (0.5 * w as f64 + r * (a * TAU).sin(), 0.5 * h as f64 - r * (a * TAU).cos());
            let v = p.at(x as usize, y as usize)[0];
            n += 1;
            wrong += ((v < 0.56) != (a < share)) as u32
        }
        assert!(n > 250 && wrong == 0, "at {t}: {wrong} of {n}");
        // the hand itself
        if share > 0.0 {
            let a = share * TAU;
            let r = 0.45 * h as f64;
            let dark = (-3..=3).map(|k| p.at((0.5 * w as f64 + r * a.sin() + k as f64 * a.cos()) as usize, (0.5 * h as f64 - r * a.cos() + k as f64 * a.sin()) as usize)[0]).fold(1.0f32, f32::min);
            assert!(dark < 0.35, "at {t}: no hand ({dark})")
        }
        // rings
        for r in [0.40, 0.335] {
            let a = TAU * 0.13;
            let v = p.at((0.5 * w as f64 + r * h as f64 * a.sin()) as usize, (0.5 * h as f64 - r * h as f64 * a.cos()) as usize)[0];
            assert!(v > 0.8, "at {t}: no ring at {r} ({v})")
        }
    }
    // the same second the same number, the next another one: by the pictures at the same place of the hand
    let mid = |t: f64| shot("countdown", json!({}), w, h, t, dur, None).crop(240, 100, 160, 160);
    let far = |a: &Pic, b: &Pic| a.px.iter().zip(&b.px).filter(|(x, y)| (x[0] - y[0]).abs() > 0.3).count();
    assert!(far(&mid(0.5), &mid(1.5)) > 300 && far(&mid(3.5), &mid(4.5)) > 200);
    // counted from the end of the clip: a clip of 6 seconds shows at 0.5 s what one of 10 shows at 4.5 s
    assert!(far(&shot("countdown", json!({}), w, h, 0.5, 6.0, None), &shot("countdown", json!({}), w, h, 4.5, 10.0, None)) == 0);
}
/// Noise: as bright as grey in the mean, by its contrast (0.35 + 2.4 x share), its features as large as its scale, moving at its speed; the same every time.
#[test]
fn noise_has_its_scale_and_contrast() {
    let (w, h) = (640u32, 360u32);
    let at = |v: Value, t: f64| shot("noise", v, w, h, t, 10.0, None);
    let stats = |p: &Pic| {
        let n = p.px.len() as f64;
        let m = p.px.iter().map(|c| c[0] as f64).sum::<f64>() / n;
        (m, (p.px.iter().map(|c| (c[0] as f64 - m).powi(2)).sum::<f64>() / n).sqrt())
    };
    let base = json!({"scale": 60, "contrast": 10, "speed": 1});
    let with = |k: &str, x: f64| {
        let mut v = base.clone();
        v[k] = json!(x);
        v
    };
    let a = at(base.clone(), 1.0);
    assert!(a.px.iter().all(|c| c[0] == c[1] && c[1] == c[2] && c[3] == 1.0), "grey");
    let ((m, s), (m2, s2)) = (stats(&a), stats(&at(with("contrast", 20.0), 1.0)));
    assert!((m - 0.5).abs() < 0.03 && (m2 - 0.5).abs() < 0.05 && (s2 / s - (0.35 + 2.4 * 0.2) / (0.35 + 2.4 * 0.1)).abs() < 0.03, "{m} {s} {m2} {s2}");
    let least = stats(&at(with("contrast", 0.0), 1.0)).1;
    assert!((least / s - 0.35 / (0.35 + 2.4 * 0.1)).abs() < 0.03, "{least}");
    // the same picture twice as large: scale 120 at the middle is scale 60 stretched
    let b = at(with("scale", 120.0), 1.0);
    let mut worst = 0f32;
    for y in 60..300 {
        for x in 60..580 {
            let (u, v) = (320.0 + (x as f32 + 0.5 - 320.0) * 2.0, 180.0 + (y as f32 + 0.5 - 180.0) * 2.0);
            let (u, v) = (u - 0.5, v - 0.5);
            if u < 1.0 || v < 1.0 || u > 637.0 || v > 357.0 {
                continue;
            }
            let (i, j, fx, fy) = (u as usize, v as usize, u.fract(), v.fract());
            let g = |i: usize, j: usize| b.at(i, j)[0];
            let s = (g(i, j) * (1.0 - fx) + g(i + 1, j) * fx) * (1.0 - fy) + (g(i, j + 1) * (1.0 - fx) + g(i + 1, j + 1) * fx) * fy;
            worst = worst.max((s - a.at(x, y)[0]).abs())
        }
    }
    assert!(worst < 0.02, "{worst}");
    // it moves with its speed, not without one; the same time is the same picture, twice the speed is the same a half as late
    assert!(at(base.clone(), 1.0).px == a.px && at(base.clone(), 1.5).px != a.px);
    assert!(at(with("speed", 0.0), 1.0).px == at(with("speed", 0.0), 3.0).px);
    let (x, y) = (at(with("speed", 2.0), 1.0), at(with("speed", 1.0), 2.0));
    assert!(max_diff(&x, &y) < 2e-3, "{}", max_diff(&x, &y));
}
/// The timecode of a frame is that of the timeline, from its first timecode on: a picture of the same numbers is the same wherever they come from.
#[test]
fn the_clock_is_that_of_the_timeline() {
    let (w, h) = (640u32, 360u32);
    let at = |t: f64, tc: f64| shot("timecode", json!({}), w, h, t, 10.0, Some(Time::from_secs(tc)));
    assert!(at(2.0, 3600.0).px == at(0.0, 3602.0).px && at(2.0, 3600.0).px != at(2.0, 0.0).px);
    let f = 1.0 / 24.0;
    assert!(at(1.0, 0.0).px != at(1.0 + f, 0.0).px && at(1.0, 0.0).px == at(0.0, 1.0).px);
}
/// The code that a swatch (sRGB) has in Rec.709.
fn swatch(hex: u32) -> [f64; 3] {
    [16, 8, 0].map(|s| {
        let v = (hex >> s & 255) as f64 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }.powf(1.0 / 2.4)
    })
}
/// Lines of a grid go through the middle and at every spacing from it, as wide as they say, every pixel covered by its share; in their colour; in a preview too.
#[test]
fn a_grid_has_its_lines_where_they_belong() {
    let colour = swatch(0xff8000);
    for (w, h) in [(640u32, 360u32), (320, 180), (360, 640)] {
        // (pixels at 1080 lines)
        let k = h as f64 / 1080.0;
        for (spacing, width) in [(120.0, 12.0), (90.0, 3.0), (200.0, 40.0)] {
            let p = shot("grid", json!({"spacing": spacing, "width": width, "color": "#ff8000"}), w, h, 1.0, 10.0, None);
            let (s, half) = (spacing * k, 0.5 * width * k);
            // the share of a pixel from x to x + 1 that lies in a line
            let cover = |x: f64, size: f64| {
                let (a, b) = (x - size * 0.5, x + 1.0 - size * 0.5);
                (-40..=40).map(|i| (b.min(i as f64 * s + half) - a.max(i as f64 * s - half)).max(0.0)).sum::<f64>().min(1.0)
            };
            let mut worst = 0f64;
            for y in 0..h {
                for x in 0..w {
                    let (cx, cy) = (cover(x as f64, w as f64), cover(y as f64, h as f64));
                    let want = 1.0 - (1.0 - cx) * (1.0 - cy);
                    let c = p.at(x as usize, y as usize);
                    worst = worst.max((c[3] as f64 - want).abs());
                    assert!(c[3] < 0.02 || (0..3).all(|k| ((c[k] / c[3]) as f64 - colour[k]).abs() < 0.01), "{c:?}");
                }
            }
            assert!(worst < 0.02, "{w}x{h} {spacing} {width}: {worst}");
        }
    }
}
/// A gradient goes from its first colour in one corner to its second in the other along its angle (0 to the right, 90 down), a radial one from the middle to the
/// corners; in between every value is the mixture.
#[test]
fn gradients_go_along_their_angle() {
    let (w, h) = (320u32, 180u32);
    for (angle, radial) in [(0.0, false), (90.0, false), (180.0, false), (30.0, false), (-60.0, false), (0.0, true)] {
        let p = shot("gradient", json!({"color_a": "#202020", "color_b": "#e08040", "angle": angle, "radial": radial}), w, h, 1.0, 10.0, None);
        let a = (angle as f64).to_radians();
        let (dx, dy) = (a.cos(), a.sin());
        let (from, to) = (swatch(0x202020), swatch(0xe08040));
        for y in 0..h {
            for x in 0..w {
                let (u, v) = (x as f64 + 0.5 - w as f64 * 0.5, y as f64 + 0.5 - h as f64 * 0.5);
                let t = if radial { u.hypot(v) / (0.5 * (w as f64).hypot(h as f64)) } else { (u * dx + v * dy) / (dx.abs() * w as f64 + dy.abs() * h as f64) + 0.5 };
                let c = p.at(x as usize, y as usize);
                for k in 0..3 {
                    let want = from[k] + (to[k] - from[k]) * t.clamp(0.0, 1.0);
                    assert!((c[k] as f64 - want).abs() < 0.006, "{angle} {radial} at {x},{y}: {c:?}, channel {k} is not {want:.3}");
                }
            }
        }
    }
}
/// The digits that are drawn are those of their moment: of all candidates the right one lies best over them.
#[test]
fn digits_are_those_of_their_moment() {
    use pn_render::titles::{self, Encoding, Request};
    let (w, h) = (640u32, 360u32);
    // white letters of a font at a size (px), as a mask
    let written = |text: &str, font: &str, weight: u32, size: f64, tnum: bool| -> Vec<(i32, i32)> {
        let mut p = ParamSet::default();
        let features = if tnum { "tnum" } else { "" };
        for (k, v) in json!({"text": text, "font": font, "weight": weight, "size": size * 1080.0 / h as f64, "max_width": 4, "features": features}).as_object().unwrap() {
            p.set_json(schemas::title(), k, v, None).unwrap()
        }
        let enc = Encoding::new(pn_color::space("rec709"), 203.0, 100.0);
        let r = Request { params: &p, t: Time::ZERO, tau: 0.0, dur: 4.0, w, h, enc };
        let i = read_image(&pn_gpu::gpu().main, &titles::render_framed(&pn_gpu::gpu().main, &r, &[], Time::ZERO, 0.04).unwrap(), "rec709").unwrap();
        (0..(w * h) as i32).filter(|k| i.px[*k as usize][3] > 0.5).map(|k| (k % w as i32, k / w as i32)).collect()
    };
    // how well a mask lies over the marked pixels, at its best place near by: both ways
    let fits = |mask: &[(i32, i32)], on: &dyn Fn(i32, i32) -> bool, around: i32| -> f64 {
        let own: std::collections::HashSet<(i32, i32)> = mask.iter().copied().collect();
        let (x0, x1) = (mask.iter().map(|p| p.0).min().unwrap(), mask.iter().map(|p| p.0).max().unwrap());
        let (y0, y1) = (mask.iter().map(|p| p.1).min().unwrap(), mask.iter().map(|p| p.1).max().unwrap());
        let mut best = 0f64;
        for dy in -around..=around {
            for dx in -6..=6 {
                let hit = mask.iter().filter(|p| on(p.0 + dx, p.1 + dy)).count() as f64;
                let mut over = 0.0;
                for y in y0 - 4..=y1 + 4 {
                    for x in x0 - 30..=x1 + 30 {
                        over += (on(x + dx, y + dy) && !own.contains(&(x, y))) as u32 as f64
                    }
                }
                best = best.max(hit / (mask.len() as f64 + over))
            }
        }
        best
    };
    let choose = |what: &str, right: &str, others: &[String], of: &dyn Fn(&str) -> f64| {
        let mine = of(right);
        for o in others.iter().filter(|o| *o != right) {
            let x = of(o);
            assert!(x < mine, "{what}: '{o}' fits better ({x:.3}) than '{right}' ({mine:.3})");
        }
    };
    // the leader: dark digits, of the seconds that are left
    for (t, n) in [(0.0, 10), (0.96, 10), (1.0, 9), (6.5, 4), (9.5, 1)] {
        let p = shot("countdown", json!({}), w, h, t, 10.0, None);
        let on = |x: i32, y: i32| (0..w as i32).contains(&x) && (0..h as i32).contains(&y) && p.at(x as usize, y as usize)[0] < 0.2;
        let of = |s: &str| fits(&written(s, "Helvetica Neue", 700, h as f64 * if s.len() > 1 { 0.36 } else { 0.56 }, false), &on, 14);
        choose(&format!("leader at {t}"), &n.to_string(), &(1..=10).map(|k| k.to_string()).collect::<Vec<_>>(), &of);
    }
    // the clock of the timeline: white digits on a plate
    for t in [0.0, 1.0 + 7.0 / 24.0, 3.5] {
        let p = shot("timecode", json!({"size": 120}), w, h, t, 10.0, Some(Time::from_secs(3600.0)));
        let (mut n, mut sy) = (0, 0);
        for y in 0..h as i32 {
            for x in 0..w as i32 {
                if p.at(x as usize, y as usize)[0] > 0.6 {
                    (n, sy) = (n + 1, sy + y)
                }
            }
        }
        // (it stands lower than a title in the middle)
        let down = sy / n.max(1) - h as i32 / 2;
        let on = |x: i32, y: i32| (0..w as i32).contains(&x) && (0..h as i32).contains(&(y + down)) && p.at(x as usize, (y + down) as usize)[0] > 0.6;
        let f = (t * 24.0).round() as i64;
        let tc = |f: i64, hour: i64| format!("{:02}:{:02}:{:02}:{:02}", hour, f / 1440, f / 24 % 60, f % 24);
        let others = vec![tc(f + 1, 1), tc(f + 24, 1), tc((f - 1).max(0) + 2, 1), tc(f, 0), tc(f + 10, 1)];
        let of = |s: &str| fits(&written(s, "Menlo", 700, 120.0 * h as f64 / 1080.0, false), &on, 8);
        choose(&format!("clock at {t}"), &tc(f, 1), &others, &of);
    }
    // a timer
    for (v, t, right, others) in [
        (json!({"size": 240}), 3.0, "0:03", vec!["0:02", "0:04", "0:30", "3:00"]),
        (json!({"size": 240, "mode": "down", "start": 75}), 3.0, "1:12", vec!["1:11", "1:13", "0:03", "1:15"]),
        (json!({"size": 200, "format": "hundredths", "start": 5}), 2.0 + 6.0 / 24.0, "7.25", vec!["7.24", "7.26", "2.25", "7.20"]),
    ] {
        let mut v = v.clone();
        v["plate"] = json!(false);
        let p = shot("timer", v.clone(), w, h, t, 10.0, None);
        let on = |x: i32, y: i32| (0..w as i32).contains(&x) && (0..h as i32).contains(&y) && p.at(x as usize, y as usize)[3] > 0.5;
        let size = v["size"].as_f64().unwrap() * h as f64 / 1080.0;
        let of = |s: &str| fits(&written(s, "SF Pro", 600, size, true), &on, 12);
        choose(&format!("timer {right}"), right, &others.iter().map(|s| s.to_string()).collect::<Vec<_>>(), &of);
    }
}
