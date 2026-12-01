//! Gradients of titles: colours between stops in OKLab, so that the way from one to the other has no muddy middle.
use super::raster::caches;
use super::{Encoding, Fill};
use crate::*;

const N: usize = 256;
fn to_lab(c: [f32; 4]) -> [f64; 4] {
    let l = [c[0], c[1], c[2]].map(|v| Transfer::Srgb.decode(v as f64));
    let m = [
        0.4122214708 * l[0] + 0.5363325363 * l[1] + 0.0514459929 * l[2],
        0.2119034982 * l[0] + 0.6806995451 * l[1] + 0.1073969566 * l[2],
        0.0883024619 * l[0] + 0.2817188376 * l[1] + 0.6299787005 * l[2],
    ]
    .map(f64::cbrt);
    [
        0.2104542553 * m[0] + 0.7936177850 * m[1] - 0.0040720468 * m[2],
        1.9779984951 * m[0] - 2.4285922050 * m[1] + 0.4505937099 * m[2],
        0.0259040371 * m[0] + 0.7827717662 * m[1] - 0.8086757660 * m[2],
        c[3] as f64,
    ]
}
fn from_lab(o: [f64; 4]) -> [f32; 4] {
    let m = [
        o[0] + 0.3963377774 * o[1] + 0.2158037573 * o[2],
        o[0] - 0.1055613458 * o[1] - 0.0638541728 * o[2],
        o[0] - 0.0894841775 * o[1] - 1.2914855480 * o[2],
    ]
    .map(|v| v * v * v);
    let l = [
        4.0767416621 * m[0] - 3.3077115913 * m[1] + 0.2309699292 * m[2],
        -1.2684380046 * m[0] + 2.6097574011 * m[1] - 0.3413193965 * m[2],
        -0.0041960863 * m[0] - 0.7034186147 * m[1] + 1.7076147010 * m[2],
    ];
    let c = l.map(|v| Transfer::Srgb.encode(v.clamp(0.0, 1.0)) as f32);
    [c[0], c[1], c[2], o[3] as f32]
}
/// Colour at a place between stops.
pub(super) fn at(stops: &[(f32, [f32; 4])], t: f32) -> [f32; 4] {
    let i = stops.partition_point(|s| s.0 <= t);
    match (i.checked_sub(1).map(|j| stops[j]), stops.get(i)) {
        (None, Some(b)) => b.1,
        (Some(a), None) => a.1,
        (Some(a), Some(b)) => {
            let u = ((t - a.0) / (b.0 - a.0).max(1e-6)) as f64;
            let (x, y) = (to_lab(a.1), to_lab(b.1));
            from_lab(std::array::from_fn(|k| x[k] + (y[k] - x[k]) * u))
        }
        (None, None) => [1.0; 4],
    }
}
/// What tells one space from another in a key. (those of one's own are numbers of 64 bits)
pub(super) fn space_key(s: pn_color::ColorSpace) -> [f32; 2] {
    [s.gamut.number(), s.tf.number()].map(|n| if n < 1 << 63 { n as f32 } else { 1000.0 + (n % 1_000_003) as f32 })
}
/// Rows: fill, first stroke.
pub(super) fn texture(f: &Fill, enc: &Encoding) -> Tex {
    let own = pn_model::rich::stops(&f.stops).unwrap_or_default();
    let two = |c: [[f32; 4]; 2]| vec![(0.0, c[0]), (1.0, c[1])];
    let fill = if own.is_empty() { two(f.colors) } else { own };
    let stroke = two(f.stroke_colors);
    let mut key = hash64(bytemuck::cast_slice(&[space_key(enc.space)[0], space_key(enc.space)[1], enc.paper, enc.peak]), 9);
    for (p, c) in fill.iter().chain(&stroke) {
        key = hash64(bytemuck::cast_slice(&[*p, c[0], c[1], c[2], c[3]]), key)
    }
    if let Some(t) = caches().lock().ramps.get(key) {
        return t;
    }
    let mut px: Vec<half::f16> = Vec::with_capacity(N * 2 * 4);
    for row in [&fill, &stroke] {
        for i in 0..N {
            px.extend(enc.swatch(at(row, i as f32 / (N - 1) as f32)).map(half::f16::from_f32))
        }
    }
    let t = gpu().main.texture_from(N as u32, 2, fmt::RGBA16F, bytemuck::cast_slice(&px));
    caches().lock().ramps.put(key, t.clone(), 1);
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn colours_between_stops() {
        for c in [[0.0, 0.0, 0.0, 1.0], [1.0, 0.2, 0.1, 0.5], [0.3, 0.9, 0.6, 1.0], [1.0; 4]] {
            let d = from_lab(to_lab(c));
            assert!(c.iter().zip(d).all(|(a, b)| (a - b).abs() < 2e-3), "{c:?} {d:?}");
        }
        let s = [(0.2, [1.0, 0.0, 0.0, 1.0]), (0.6, [0.0, 0.0, 1.0, 1.0])];
        assert_eq!(at(&s, 0.0), [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(at(&s, 0.9), [0.0, 0.0, 1.0, 1.0]);
        let m = at(&s, 0.4);
        assert!(m[0] > 0.3 && m[2] > 0.3, "{m:?}");
    }
}
