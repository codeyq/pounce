//! Colours of a picture: the few that stand for it, and a generator that shows them.
use super::*;
use pn_model::edit as ed;

/// OKLab of an sRGB colour, and back.
fn oklab(c: [f64; 3]) -> [f64; 3] {
    let l = c.map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
    let m = |a: f64, b: f64, c: f64| (a * l[0] + b * l[1] + c * l[2]).cbrt();
    let (x, y, z) = (
        m(0.4122214708, 0.5363325363, 0.0514459929),
        m(0.2119034982, 0.6806995451, 0.1073969566),
        m(0.0883024619, 0.2817188376, 0.6299787005),
    );
    [
        0.2104542553 * x + 0.7936177850 * y - 0.0040720468 * z,
        1.9779984951 * x - 2.4285922050 * y + 0.4505937099 * z,
        0.0259040371 * x + 0.7827717662 * y - 0.8086757660 * z,
    ]
}
fn srgb(c: [f64; 3]) -> [f64; 3] {
    let x = (c[0] + 0.3963377774 * c[1] + 0.2158037573 * c[2]).powi(3);
    let y = (c[0] - 0.1055613458 * c[1] - 0.0638541728 * c[2]).powi(3);
    let z = (c[0] - 0.0894841775 * c[1] - 1.2914855480 * c[2]).powi(3);
    let l = [
        4.0767416621 * x - 3.3077115913 * y + 0.2309699292 * z,
        -1.2684380046 * x + 2.6097574011 * y - 0.3413193965 * z,
        -0.0041960863 * x - 0.7034186147 * y + 1.7076147010 * z,
    ];
    l.map(|v| (if v <= 0.0031308 { 12.92 * v } else { 1.055 * v.max(0.0).powf(1.0 / 2.4) - 0.055 }).clamp(0.0, 1.0))
}
fn far(a: &[f64; 3], b: &[f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum()
}
/// At most `n` colours that stand for the picture (sRGB), with their share of it: most first. The same picture gives the same colours.
pub fn colors_of(px: &[[f64; 3]], n: usize) -> Vec<([f64; 3], f64)> {
    // pixels that all but look the same count together
    let mut cells: std::collections::BTreeMap<[i32; 3], ([f64; 3], f64)> = Default::default();
    for p in px {
        let c = oklab(*p);
        let e = cells.entry(c.map(|v| (v * 40.0).round() as i32)).or_insert(([0.0; 3], 0.0));
        (0..3).for_each(|i| e.0[i] += c[i]);
        e.1 += 1.0;
    }
    let pts: Vec<([f64; 3], f64)> = cells.into_values().map(|(s, k)| (s.map(|v| v / k), k)).collect();
    if pts.is_empty() {
        return vec![];
    }
    // the largest, then always what is far from those taken and not a speck
    let top = pts.iter().max_by(|a, b| a.1.total_cmp(&b.1)).expect("points");
    let mut at = vec![top.0];
    while at.len() < n {
        let gain = |p: &([f64; 3], f64)| at.iter().map(|c| far(c, &p.0)).fold(f64::INFINITY, f64::min) * p.1.sqrt();
        let next = pts.iter().max_by(|a, b| gain(a).total_cmp(&gain(b))).expect("points");
        // what is left is all but one of them
        if at.iter().any(|c| far(c, &next.0) < 0.02 * 0.02) {
            break;
        }
        at.push(next.0);
    }
    let mut share = vec![0.0; at.len()];
    for _ in 0..40 {
        let mut sum = vec![([0.0; 3], 0.0); at.len()];
        for (p, k) in &pts {
            let i = (0..at.len()).min_by(|a, b| far(&at[*a], p).total_cmp(&far(&at[*b], p))).expect("colours");
            (0..3).for_each(|j| sum[i].0[j] += p[j] * k);
            sum[i].1 += k;
        }
        let next: Vec<[f64; 3]> = sum.iter().zip(&at).map(|(s, c)| if s.1 > 0.0 { s.0.map(|v| v / s.1) } else { *c }).collect();
        share = sum.iter().map(|s| s.1 / px.len() as f64).collect();
        if next == at {
            break;
        }
        at = next;
    }
    let mut o: Vec<([f64; 3], f64)> = at.into_iter().map(srgb).zip(share).filter(|c| c.1 > 0.0).collect();
    o.sort_by(|a, b| b.1.total_cmp(&a.1));
    o
}
/// "#1b2a41".
fn hex(c: &[f64; 3]) -> String {
    c.iter().fold("#".into(), |s, v| s + &format!("{:02x}", (v * 255.0).round() as u8))
}
pub(super) fn run(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let n = a.f64("count").unwrap_or(5.0);
    ensure!((2.0..=8.0).contains(&n) && n.fract() == 0.0, "count: 2 to 8 colours, not {n}");
    let at = a.time("at", app, &seq)?.unwrap_or(app.playhead(&seq));
    ensure!(at >= Time::ZERO && at < seq.duration(), "at: {} is outside of the timeline ({})", tc(&seq, at), tc(&seq, seq.duration()));
    let (w, h) = pn_engine::Engine::fit_size(&seq, 192, 192);
    let img = super::view::real(super::view::shot(app, &seq, at, &pn_render::RenderOpts::new(w, h))?)?;
    let (from, to) = (pn_color::space(&img.color_space), pn_color::space("srgb"));
    let px: Vec<[f64; 3]> =
        img.px.iter().map(|p| from.convert(to, [p[0] as f64, p[1] as f64, p[2] as f64]).map(|v| v.clamp(0.0, 1.0))).collect();
    let found = colors_of(&px, n as usize);
    let list: Vec<Value> = found.iter().map(|(c, k)| json!({"color": hex(c), "share": (k * 1000.0).round() / 1000.0})).collect();
    let mut o = json!({"at": time_json(&seq, at), "colors": list});
    if found.len() < n as usize {
        value::warn(format!("the picture has {} colours that differ, not {n}", found.len()));
    }
    if a.bool("add") == Some(true) {
        let dur = a.dur("dur", seq.rate)?.unwrap_or(Time::SECOND * 5);
        ensure!(dur > Time::ZERO, "dur: longer than nothing");
        let spec = ed::SourceSpec {
            kind: ClipKind::Generator,
            generator: "palette".into(),
            src_in: Some(Time::ZERO),
            src_out: Some(dur),
            ..Default::default()
        };
        let (id, info) = app.mutate(a, "Palette", |p| {
            let r = ed::place(p, seq.id, &spec, ed::PlaceMode::PlaceOnTop, at, None, None, None)?;
            let id = *r.video.first().context("a picture")?;
            let s = schemas::generator("palette").context("palette")?;
            let c = p.clip_mut(seq.id, id)?;
            c.gen_params.set_f(s, "count", found.len() as f32)?;
            // a band at the bottom: the picture it is of is seen over it
            c.gen_params.set_f(s, "layout", 2.0)?;
            // from dark to light
            let mut v: Vec<[f64; 3]> = found.iter().map(|c| c.0).collect();
            v.sort_by(|a, b| oklab(*a)[0].total_cmp(&oklab(*b)[0]));
            for (i, x) in v.iter().enumerate() {
                c.gen_params.set(s, &format!("color{}", i + 1), [x[0] as f32, x[1] as f32, x[2] as f32, 1.0], None)?
            }
            Ok(id)
        })?;
        o["clip"] = json!(cid(id));
        return Ok(with(info, o).into());
    }
    Ok(o.into())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn colors_are_those_of_the_picture() {
        // four fields and a speck
        let f = [([0.10, 0.16, 0.25], 4000), ([0.77, 0.27, 0.21], 3000), ([0.95, 0.91, 0.81], 2000), ([0.22, 0.40, 0.25], 1000)];
        let px: Vec<[f64; 3]> = f.iter().flat_map(|(c, n)| (0..*n).map(move |_| *c)).chain([[1.0, 0.0, 1.0]; 2]).collect();
        let o = colors_of(&px, 4);
        assert_eq!(o.len(), 4);
        for ((c, n), (g, k)) in f.iter().zip(&o) {
            assert!((0..3).all(|i| (c[i] - g[i]).abs() < 0.012), "{c:?} {g:?}");
            assert!((*n as f64 / px.len() as f64 - k).abs() < 0.002, "{k}");
        }
        // noise around a colour is that colour; the order of the pixels does not matter
        let noisy: Vec<[f64; 3]> = (0..9000).map(|i| f[i % 3].0.map(|v| v + ((i * 7919 % 101) as f64 / 101.0 - 0.5) * 0.02)).collect();
        let a = colors_of(&noisy, 3);
        let b = colors_of(&noisy.iter().rev().copied().collect::<Vec<_>>(), 3);
        assert!(a.iter().zip(&b).all(|(x, y)| far(&oklab(x.0), &oklab(y.0)) < 1e-12));
        for (c, _) in &f[..3] {
            assert!(a.iter().any(|x| far(&oklab(x.0), &oklab(*c)) < 0.01 * 0.01), "{c:?} {a:?}");
        }
        // a picture of one colour has one, an empty one none
        assert!(colors_of(&[[0.5; 3]; 100], 5).len() == 1 && colors_of(&[], 5).is_empty());
        for c in [[0.0; 3], [1.0; 3], [0.2, 0.6, 0.9]] {
            assert!((0..3).all(|i| (srgb(oklab(c))[i] - c[i]).abs() < 1e-5));
        }
    }
}
