//! Pixels that are not square. A timeline is worked on as it is seen (`Sequence::width`, `height`: square pixels, a circle is a circle), and is stored, in the
//! files that are delivered of it, with other columns that are wider or narrower than they are high.
use crate::limits;
use pn_base::*;
use serde::{Deserialize, Serialize};

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pixels {
    /// Columns that a frame is stored with.
    pub columns: u32,
    /// Width of a pixel over its height.
    pub num: u32,
    pub den: u32,
}
/// Width of a pixel over its height, at most and at least.
pub const RANGE: [f64; 2] = [0.25, 4.0];
/// Ratios with a name, as they are told of formats.
pub const NAMED: [(&str, u32, u32); 8] = [
    ("square", 1, 1),
    ("hd_anamorphic", 4, 3),
    ("anamorphic_1.5", 3, 2),
    ("anamorphic_2", 2, 1),
    ("ntsc", 8, 9),
    ("ntsc_wide", 32, 27),
    ("pal", 16, 15),
    ("pal_wide", 64, 45),
];
fn reduced(num: u32, den: u32) -> (u32, u32) {
    let (mut a, mut b) = (num, den);
    while b > 0 {
        (a, b) = (b, a % b);
    }
    (num / a.max(1), den / a.max(1))
}
/// A ratio as a fraction: one that is meant (4:3, 64:45), else in ten-thousandths.
pub fn fraction(x: f64) -> Result<(u32, u32)> {
    ensure!(x.is_finite() && (RANGE[0]..=RANGE[1]).contains(&x), "pixel_aspect {x} is out of range: a pixel is 0.25 to 4 times as wide as high (1 = square)");
    const MORE: [(u32, u32); 6] = [(10, 11), (40, 33), (12, 11), (16, 11), (3, 4), (1, 2)];
    let known = NAMED.iter().map(|n| (n.1, n.2)).chain(MORE);
    Ok(known.into_iter().find(|k| (k.0 as f64 / k.1 as f64 - x).abs() < 6e-4).unwrap_or_else(|| reduced((x * 10_000.0).round() as u32, 10_000)))
}
/// "4:3", "1.3333", "square", "pal_wide".
pub fn parse(s: &str) -> Result<(u32, u32)> {
    let w = s.trim();
    if let Some(n) = NAMED.iter().find(|n| n.0 == w) {
        return Ok((n.1, n.2));
    }
    let no = || anyhow!("pixel_aspect '{w}' is no ratio: give width:height of a pixel (4:3), a number (1.333) or one of {}", NAMED.map(|n| n.0).join(", "));
    let Some((a, b)) = w.split_once([':', '/']) else { return fraction(w.parse().map_err(|_| no())?) };
    let (a, b): (f64, f64) = (a.trim().parse().map_err(|_| no())?, b.trim().parse().map_err(|_| no())?);
    ensure!(a.is_finite() && b.is_finite() && a > 0.0 && b > 0.0, "pixel_aspect '{w}': both sides are above 0");
    let whole = |x: f64| x.fract() == 0.0 && x <= 10_000.0;
    let (x, exact) = (a / b, whole(a) && whole(b));
    ensure!((RANGE[0]..=RANGE[1]).contains(&x), "pixel_aspect {x} is out of range: a pixel is 0.25 to 4 times as wide as high (1 = square)");
    if exact { Ok(reduced(a as u32, b as u32)) } else { fraction(x) }
}
/// "4:3"
pub fn said((num, den): (u32, u32)) -> String {
    format!("{num}:{den}")
}
impl Pixels {
    /// `columns` pixels of this shape, and how wide that is as it is seen (pictures are coded in pairs of columns). None: they are square.
    pub fn new(columns: u32, (num, den): (u32, u32)) -> Result<(Option<Pixels>, u32)> {
        let (num, den) = reduced(num, den.max(1));
        if num == den {
            return Ok((None, columns));
        }
        let p = Pixels { columns, num, den };
        let [lo, hi] = limits::SIDE;
        ensure!((lo..=hi).contains(&p.seen()), "{columns} pixels of {}:{} are {} wide as they are seen: at most {hi}, at least {lo}", num, den, p.seen());
        Ok((Some(p), p.seen()))
    }
    pub fn ratio(self) -> f64 {
        self.num as f64 / self.den.max(1) as f64
    }
    /// Width of the frame as it is seen.
    pub fn seen(self) -> u32 {
        (self.columns as f64 * self.ratio() / 2.0).round() as u32 * 2
    }
    /// "4:3"
    pub fn name(self) -> String {
        said((self.num, self.den))
    }
    /// As it belongs to a frame that is `width` wide as it is seen; None: there is no such thing. (A version that does not know pixels may have changed the width.)
    pub fn mended(self, width: u32) -> Option<Pixels> {
        let ok = self.num > 0 && self.den > 0 && self.num != self.den && (RANGE[0] - 1e-9..=RANGE[1] + 1e-9).contains(&self.ratio());
        if !ok {
            return None;
        }
        if self.seen() == width && self.columns % 2 == 0 && (limits::SIDE[0]..=limits::SIDE[1]).contains(&self.columns) {
            return Some(self);
        }
        let columns = (width as f64 / self.ratio() / 2.0).round() as u32 * 2;
        (limits::SIDE[0]..=limits::SIDE[1]).contains(&columns).then_some(Pixels { columns, ..self })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ratios() {
        for (s, want) in [("1:1", (1, 1)), ("square", (1, 1)), ("4:3", (4, 3)), ("1.3333", (4, 3)), ("1.3333333", (4, 3)), ("64:45", (64, 45)), ("1.42222", (64, 45)), ("2", (2, 1)), ("8:9", (8, 9)), ("16/15", (16, 15)), ("1.85", (37, 20)), ("pal_wide", (64, 45)), ("1.25:1", (5, 4)), (" 2 : 1 ", (2, 1))] {
            assert_eq!(parse(s).unwrap(), want, "{s}");
        }
        for s in ["wide", "", "0", "-1", "0:1", "4:0", "5", "0.2", "1:5", "nan", "4:3:2", "inf"] {
            let e = parse(s).unwrap_err().to_string();
            assert!(e.starts_with("pixel_aspect") && e.len() > 20, "{s}: {e}");
        }
        for (columns, r, seen) in [(1440, (4, 3), 1920), (720, (64, 45), 1024), (720, (16, 15), 768), (720, (32, 27), 854), (720, (8, 9), 640), (1920, (2, 1), 3840), (960, (1, 2), 480)] {
            let (p, w) = Pixels::new(columns, r).unwrap();
            assert_eq!((w, p.unwrap().seen()), (seen, seen));
            assert_eq!(p.unwrap().mended(seen), p, "{columns} {r:?}");
        }
        assert_eq!(Pixels::new(1920, (3, 3)).unwrap(), (None, 1920));
        assert!(Pixels::new(16384, (4, 1)).unwrap_err().to_string().contains("as they are seen"));
        // what a version made of it that does not know it
        let p = Pixels { columns: 1440, num: 4, den: 3 };
        assert_eq!(p.mended(1280), Some(Pixels { columns: 960, num: 4, den: 3 }));
        for bad in [Pixels { num: 0, ..p }, Pixels { den: 0, ..p }, Pixels { num: 9, den: 1, ..p }, Pixels { num: 2, den: 2, ..p }] {
            assert_eq!(bad.mended(1920), None, "{bad:?}");
        }
    }
}
