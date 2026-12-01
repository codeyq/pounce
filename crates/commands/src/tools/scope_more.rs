//! What scope_read says of a frame besides the counters of the scopes: of a part of it, of its zones, its mean colour in Lab, its noise.
use super::*;
use crate::difference::Lab;
use pn_media::Image as Img;

/// The part of a picture: [x, y, w, h] as fractions of it, whole pixels, at least one.
pub(super) fn part(img: Img, region: Option<[f64; 4]>) -> Img {
    let Some([x, y, w, h]) = region else { return img };
    let span = |at: f64, len: f64, size: u32| {
        let a = ((at * size as f64).round() as u32).min(size - 1);
        (a, ((at + len) * size as f64).round().max(a as f64 + 1.0).min(size as f64) as u32)
    };
    let ((x0, x1), (y0, y1)) = (span(x, w, img.w), span(y, h, img.h));
    let px = (y0..y1).flat_map(|y| img.px[(y * img.w + x0) as usize..(y * img.w + x1) as usize].iter().copied()).collect();
    Img { w: x1 - x0, h: y1 - y0, px, color_space: img.color_space }
}
/// `region`: a place in the frame that has a size.
pub(super) fn region(a: &Args) -> Result<Option<[f64; 4]>> {
    let v = a.list("region");
    if a.get("region").is_none() {
        return Ok(None);
    }
    let n: Vec<f64> = v.iter().filter_map(|x| x.as_f64()).collect();
    let ok = n.len() == 4 && v.len() == 4 && n.iter().all(|x| (0.0..=1.0).contains(x)) && n[2] > 0.0 && n[3] > 0.0 && n[0] + n[2] <= 1.0 + 1e-6 && n[1] + n[3] <= 1.0 + 1e-6;
    ensure!(ok, "region is [x, y, w, h] in fractions of the frame from the top left (0..1), and lies in it: not {}", json!(v));
    Ok(Some([n[0], n[1], n[2], n[3]]))
}
fn r3(v: f64) -> Value {
    json!((v * 1e4).round() / 1e4)
}
fn luma(sp: pn_color::ColorSpace) -> [f64; 3] {
    pn_render::scopes::luma_weights(sp)
}
fn of(k: &[f64; 3], p: &[f32; 4]) -> f64 {
    k[0] * p[0] as f64 + k[1] * p[1] as f64 + k[2] * p[2] as f64
}
/// Mean of L*, a* and b* of the pixels (D65; white is 1, of PQ and HLG 203 nits).
pub(super) fn lab(img: &Img) -> Value {
    let l = Lab::of(&img.color_space);
    let n = img.px.len().max(1) as f64;
    let s = img.px.iter().map(|p| l.at(*p)).fold([0.0; 3], |a, x| [a[0] + x[0], a[1] + x[1], a[2] + x[2]]).map(|v| v / n);
    json!({"l": r3(s[0]), "a": r3(s[1]), "b": r3(s[2])})
}
/// Standard deviation of the noise of luma, R, G and B in code values of the signal (0..1): the median of the second differences of the picture
/// (Immerkær's mask), so edges and gradients do not count. None where there are too few pixels.
pub(super) fn noise(img: &Img) -> Option<Value> {
    let (w, h) = (img.w as usize, img.h as usize);
    if w < 16 || h < 16 {
        return None;
    }
    let k = luma(pn_color::space(&img.color_space));
    let one = |ch: usize| -> f64 {
        let v = |x: usize, y: usize| {
            let p = &img.px[y * w + x];
            if ch == 0 { of(&k, p) } else { p[ch - 1] as f64 }
        };
        let mut d: Vec<f64> = (1..h - 1)
            .flat_map(|y| (1..w - 1).map(move |x| (x, y)))
            .map(|(x, y)| {
                let side = v(x - 1, y) + v(x + 1, y) + v(x, y - 1) + v(x, y + 1);
                let corner = v(x - 1, y - 1) + v(x + 1, y - 1) + v(x - 1, y + 1) + v(x + 1, y + 1);
                (4.0 * v(x, y) - 2.0 * side + corner).abs()
            })
            .collect();
        let m = d.len() / 2;
        let (_, m, _) = d.select_nth_unstable_by(m, f64::total_cmp);
        // the mask has a norm of 6, the median of |x| of a normal distribution is 0.6745 of its deviation
        *m / (6.0 * 0.6744897501960817)
    };
    Some(json!({"luma": r3(one(0)), "r": r3(one(1)), "g": r3(one(2)), "b": r3(one(3))}))
}
/// Shadows, midtones and highlights: pixels by thirds of the luma signal, each with its share and its channels.
pub(super) fn zones(img: &Img) -> Value {
    let k = luma(pn_color::space(&img.color_space));
    let n = img.px.len().max(1) as f64;
    let mut z: [Vec<&[f32; 4]>; 3] = Default::default();
    for p in &img.px {
        z[((of(&k, p) * 3.0).floor().clamp(0.0, 2.0)) as usize].push(p)
    }
    let channel = |px: &[&[f32; 4]], ch: usize| -> Value {
        let mut v: Vec<f64> = px.iter().map(|p| if ch == 0 { of(&k, p) } else { p[ch - 1] as f64 }).collect();
        v.sort_by(f64::total_cmp);
        let at = |q: f64| r3(v[(q * (v.len() - 1) as f64).round() as usize]);
        let pct = |f: &dyn Fn(f64) -> bool| r3(v.iter().filter(|x| f(**x)).count() as f64 / v.len() as f64 * 100.0);
        // the first and the last of 256 bins of the 10 bit signal, as of the whole picture
        let code = |x: f64| (x * 1023.0 + 0.5).floor();
        json!({"min": at(0.0), "p05": at(0.05), "median": at(0.5), "mean": r3(v.iter().sum::<f64>() / v.len() as f64), "p95": at(0.95), "max": at(1.0), "clip_low_pct": pct(&|x| code(x) < 4.0), "clip_high_pct": pct(&|x| code(x) >= 1020.0)})
    };
    let one = |i: usize, name: &str, range: [f64; 2]| -> Value {
        let px = &z[i];
        let mut o = json!({"zone": name, "luma_from": r3(range[0]), "luma_to": r3(range[1]), "pct": r3(px.len() as f64 / n * 100.0)});
        if !px.is_empty() {
            for (c, key) in ["luma", "r", "g", "b"].iter().enumerate() {
                o[*key] = channel(px, c)
            }
        }
        o
    };
    json!([one(0, "shadows", [0.0, 1.0 / 3.0]), one(1, "midtones", [1.0 / 3.0, 2.0 / 3.0]), one(2, "highlights", [2.0 / 3.0, 1.0])])
}
