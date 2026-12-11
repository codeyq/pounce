//! The movie of a photo that moves: which of its pictures the photo is (QuickTime File Format, timed metadata).
use super::mux::{Media, Muxer, Out, Track, bx};
use crate::WriterSettings;
use crate::moving_photo::STILL;
use pn_base::*;

/// A description of samples that have one value, a signed byte, of the key.
fn entry() -> Vec<u8> {
    let name = bx(b"keyd", Out::default().raw(b"mdta").raw(STILL.as_bytes()).0);
    let of = bx(b"dtyp", Out::default().u32(0).u32(65).0);
    let key = bx(&1u32.to_be_bytes(), [name, of].concat());
    bx(b"mebx", Out::default().zeros(6).u16(1).raw(bx(b"keys", key)).0)
}
pub fn add(m: &mut Muxer, s: &WriterSettings) -> Result<()> {
    let Some(at) = s.metadata.iter().find(|x| x.0 == STILL).and_then(|x| x.1.trim().parse::<f64>().ok()).filter(|t| t.is_finite() && *t >= 0.0) else { return Ok(()) };
    let (unit, scale) = (m.tracks[0].unit, m.tracks[0].timescale);
    let frames = m.progress(0).0 as i64;
    if frames == 0 {
        return Ok(());
    }
    let n = ((at * scale as f64 / unit as f64).round() as i64).clamp(0, frames - 1);
    let mut t = Track::new(Media::Moments, scale, unit);
    t.entry = entry();
    m.tracks.push(t);
    let k = m.tracks.len() - 1;
    // its size, the number of its key, the value
    m.sample(k, &[0, 0, 0, 9, 0, 0, 0, 1, 0xff], n * unit as i64, true)
}
