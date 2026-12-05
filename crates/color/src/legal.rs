//! Broadcast safe (color-broadcast-safe): the code values of a picture inside of a legal range, as EBU R 103 v3.0 (May 2020), Annex 1, Table 1 gives them:
//! the R, G and B components and the luminance Y' between black and nominal peak (Nominal Video Range, 10 bits 64 to 940), or within the Preferred Min. /
//! Max. (10 bits 20 to 984). Values are those of the display-encoded picture, 0 at black and 1 at nominal peak.
//!
//! What is outside is brought inside without a change of hue: Y' is held at the edge it went over, then the colour is taken towards the grey of that Y' just
//! as far as all three components are inside. A component alone is never cut. What is inside stays as it is, bit for bit. The GPU does the same in
//! `ends.metal` (end_fs); `pn-render` holds the two together.

/// (id, name, Chinese name, lowest, highest), in code values of 10 bits as Table 1 has them.
pub const RANGES: [(&str, &str, &str, f64, f64); 2] = [("nominal", "Nominal (0 to 100 %)", "标称（0 至 100%）", 64.0, 940.0), ("preferred", "Preferred (-5 to 105 %)", "建议（-5% 至 105%）", 20.0, 984.0)];

/// The legal range of an id, as values of the picture (0 black, 1 nominal peak).
pub fn range(id: &str) -> Option<[f64; 2]> {
    RANGES.iter().find(|r| r.0 == id).map(|r| [(r.3 - 64.0) / 876.0, (r.4 - 64.0) / 876.0])
}
/// Y' of a picture of BT.2020 is that of its matrix (ITU-R BT.2020, Table 4), of every other that of BT.709 (ITU-R BT.709-6, 3.2): the matrices that
/// movies are written with.
pub fn luma(bt2020: bool) -> [f64; 3] {
    if bt2020 { [0.2627, 0.6780, 0.0593] } else { [0.2126, 0.7152, 0.0722] }
}
/// Whether all three components are inside (so is Y', which lies between them).
pub fn inside(v: [f64; 3], r: [f64; 2]) -> bool {
    v.iter().all(|x| *x >= r[0] && *x <= r[1])
}
/// The value brought inside of the range.
pub fn limit(v: [f64; 3], k: [f64; 3], r: [f64; 2]) -> [f64; 3] {
    if inside(v, r) {
        return v;
    }
    let y = v[0] * k[0] + v[1] * k[1] + v[2] * k[2];
    let yc = y.clamp(r[0], r[1]);
    let mut t = 1.0f64;
    for x in v {
        let c = x - y;
        if c > 0.0 {
            t = t.min((r[1] - yc) / c)
        } else if c < 0.0 {
            t = t.min((r[0] - yc) / c)
        }
    }
    let t = t.max(0.0);
    v.map(|x| (yc + t * (x - y)).clamp(r[0], r[1]))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_outside_comes_in_with_its_hue_and_what_is_inside_stays() {
        let r = range("nominal").unwrap();
        assert_eq!(r, [0.0, 1.0]);
        let p = range("preferred").unwrap();
        assert!((p[0] + 44.0 / 876.0).abs() < 1e-12 && (p[1] - 920.0 / 876.0).abs() < 1e-12);
        let k = luma(false);
        for v in [[0.5, 0.2, 0.9], [0.0, 1.0, 0.0], [1.0; 3], [0.0; 3]] {
            assert_eq!(limit(v, k, r), v);
        }
        // super-white: grey at the top
        assert_eq!(limit([1.2, 1.2, 1.2], k, r), [1.0; 3]);
        // a colour that is too saturated keeps its Y' and its hue
        let v = [1.3, 0.4, -0.2];
        let o = limit(v, k, r);
        assert!(inside(o, r));
        let y = |v: [f64; 3]| v[0] * k[0] + v[1] * k[1] + v[2] * k[2];
        assert!((y(o) - y(v)).abs() < 1e-12, "{o:?}");
        let (a, b) = ([v[0] - y(v), v[1] - y(v), v[2] - y(v)], [o[0] - y(o), o[1] - y(o), o[2] - y(o)]);
        let s = b[0] / a[0];
        assert!(s > 0.0 && s < 1.0 && (0..3).all(|i| (b[i] - s * a[i]).abs() < 1e-12), "{a:?} {b:?}");
        // and touches the edge
        assert!(o.iter().any(|x| (*x - 1.0).abs() < 1e-12 || x.abs() < 1e-12), "{o:?}");
    }
}
