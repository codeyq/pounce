//! The timecode in picture files: DPX and OpenEXR have a place for it, and for the rate that it counts by.
use crate::ImageFormat;
use pn_base::*;

/// Hours, minutes, seconds and frames as a timecode says them.
fn parts(n: i64, rate: FrameRate, drop: bool) -> Option<[u32; 4]> {
    let s = rate.timecode(n, drop);
    let mut it = s.split([':', ';']).map(|x| x.parse::<u32>().ok());
    let v = [it.next()??, it.next()??, it.next()??, it.next()??];
    (v[0] < 24 && v[1] < 60 && v[2] < 60 && v[3] < 100 && it.next().is_none()).then_some(v)
}
fn bcd(v: u32) -> u32 {
    v / 10 << 4 | v % 10
}
fn digits(b: u32) -> Option<u32> {
    (b & 15 < 10 && b >> 4 & 15 < 10).then_some((b >> 4 & 15) * 10 + (b & 15))
}
/// What a file says: "HH:MM:SS:FF", with ";" before the frames where numbers are dropped.
fn label(h: u32, m: u32, s: u32, f: u32, drop: bool) -> Option<String> {
    (h < 24 && m < 60 && s < 60).then(|| format!("{h:02}:{m:02}:{s:02}{}{f:02}", if drop { ';' } else { ':' }))
}
/// SMPTE 12M as OpenEXR packs it for 60 fields. More than 30 frames a second are counted in pairs, as tape did.
pub fn pack(n: i64, rate: FrameRate, drop: bool) -> Option<u32> {
    let [h, m, s, f] = parts(n, rate, drop)?;
    let (f, second) = if rate.nominal() > 30 { (f / 2, f % 2) } else { (f, 0) };
    (f < 40).then(|| bcd(h) << 24 | bcd(m) << 16 | second << 15 | bcd(s) << 8 | (drop as u32) << 6 | bcd(f))
}
pub fn unpack(v: u32, rate: Option<FrameRate>) -> Option<String> {
    let f = digits(v & 0x3f)?;
    let f = if rate.is_some_and(|r| r.nominal() > 30) { f * 2 + (v >> 15 & 1) } else { f };
    label(digits(v >> 24 & 0x3f)?, digits(v >> 16 & 0x7f)?, digits(v >> 8 & 0x7f)?, f, v >> 6 & 1 == 1)
}
/// Eight digits of DPX, the hours first. Drop frame is a bit that no frame number of 29.97 needs (59.94 has none left for it).
pub fn digits_of(n: i64, rate: FrameRate, drop: bool) -> Option<u32> {
    let [h, m, s, f] = parts(n, rate, drop)?;
    (f < 80).then(|| bcd(h) << 24 | bcd(m) << 16 | bcd(s) << 8 | (drop && rate.nominal() == 30) as u32 * 0x40 | bcd(f))
}
pub fn of_digits(v: u32, rate: Option<FrameRate>) -> Option<String> {
    // (a rate with numbers that are dropped has at most 59 of them)
    let drop = rate.is_some_and(|r| r.den == 1001 && r.nominal() == 30) && v & 0x40 != 0;
    let f = digits(if drop { v & 0x3f } else { v & 0xff })?;
    label(digits(v >> 24)?, digits(v >> 16 & 0xff)?, digits(v >> 8 & 0xff)?, f, drop)
}
/// The same from the first four bytes of SMPTE 331M, 8.3 (CinemaDNG 1.1, table 1): frames, seconds, minutes, hours, with flags in the high bits.
pub fn of_bytes(t: [u8; 4], rate: Option<FrameRate>) -> Option<String> {
    let drop = t[0] & 0x40 != 0 && rate.is_some_and(|r| r.den == 1001 && r.nominal() == 30);
    let n = |v: u8| digits(v as u32);
    label(n(t[3] & 0x3f)?, n(t[2] & 0x7f)?, n(t[1] & 0x7f)?, n(t[0] & 0x3f)?, drop)
}
/// Writes it into a picture file that was encoded without. Formats that have no place for it stay as they are.
pub fn write(d: &mut Vec<u8>, format: ImageFormat, n: i64, rate: FrameRate, drop: bool) {
    match format {
        // (a rate, and no place for a timecode)
        ImageFormat::Cineon if d.len() >= 2048 => d[super::cineon::RATE..][..4].copy_from_slice(&(rate.fps() as f32).to_be_bytes()),
        ImageFormat::Dpx10 | ImageFormat::Dpx12 | ImageFormat::Dpx16 if d.len() >= 2048 => {
            let Some(v) = digits_of(n, rate, drop) else { return };
            d[1920..1924].copy_from_slice(&v.to_be_bytes());
            let r = (rate.fps() as f32).to_be_bytes();
            d[1724..1728].copy_from_slice(&r);
            d[1940..1944].copy_from_slice(&r);
        }
        ImageFormat::Exr => {
            let Some(v) = pack(n, rate, drop) else { return };
            let attr = |name: &str, kind: &str, data: &[u8]| [name.as_bytes(), &[0], kind.as_bytes(), &[0], &(data.len() as u32).to_le_bytes(), data].concat();
            let new = [
                attr("framesPerSecond", "rational", &[&(rate.num as i32).to_le_bytes()[..], &(rate.den as u32).to_le_bytes()].concat()),
                attr("timeCode", "timecode", &[&v.to_le_bytes()[..], &[0; 4]].concat()),
            ]
            .concat();
            super::exr::insert(d, &new);
        }
        _ => {}
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_packed_is_unpacked() {
        for (n, d, drops) in [(24, 1, false), (24_000, 1001, false), (25, 1, false), (30_000, 1001, true), (30_000, 1001, false), (30, 1, false), (50, 1, false), (60, 1, false), (60_000, 1001, true), (48, 1, false)] {
            let r = FrameRate::new(n, d);
            for k in [0i64, 1, 23, 29, 1799, 1800, 17_981, 17_982, 86_399, 107_892, 1_000_003] {
                let want = r.timecode(k, drops);
                assert_eq!(pack(k, r, drops).and_then(|v| unpack(v, Some(r))).as_deref(), Some(want.as_str()), "{r} {k}");
                let dpx = digits_of(k, r, drops).and_then(|v| of_digits(v, Some(r))).unwrap();
                // DPX has no bit of its own for 59.94: the digits are right
                assert_eq!(dpx.replace(';', ":"), want.replace(';', ":"), "{r} {k}");
                assert!(r.nominal() > 30 || dpx == want, "{r} {k}");
            }
        }
        // nonsense is nothing
        for v in [u32::MAX, 0x2400_0000, 0x0060_0000, 0x0000_7a00, 0xa0] {
            assert_eq!(of_digits(v, Some(FrameRate::new(25, 1))), None, "{v:x}");
        }
        assert_eq!(unpack(0x2f00_0000, None), None);
    }
}
