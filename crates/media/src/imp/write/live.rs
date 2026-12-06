//! Pictures and sound of this moment for who looks at them elsewhere: H.264 of the hardware encoder in the form of a stream (Annex B), AAC with ADTS headers.
use super::audio_enc::Converter;
use super::encoder::{Encoded, Encoder, Output};
use crate::{AudioCodec, NewPixelBuffer, PixelBuffer, Profile, VideoCodec, WriterSettings};
use objc2_core_media::{CMTime, CMTimeFlags};
use pn_base::*;
use std::sync::Arc;

/// An access unit (number of the picture, does it stand alone, bytes), or why there is none.
pub type OnUnit = Arc<dyn Fn(Result<(i64, bool, Vec<u8>)>) + Send + Sync>;
struct To(OnUnit);
impl Output for To {
    fn encoded(&self, r: std::result::Result<Encoded, i32>) {
        let unit = |e: Encoded| -> Result<(i64, bool, Vec<u8>)> {
            let head = if e.sync { e.atoms().into_iter().find(|a| a.0 == "avcC").map(|a| a.1).unwrap_or_default() } else { vec![] };
            Ok((e.frame, e.sync, e.with_bytes(|b| annex_b(&head, b))??))
        };
        (self.0)(match r {
            Ok(e) => unit(e),
            Err(e) => Err(anyhow!("the hardware encoder failed ({e})")),
        })
    }
}
/// Units with their lengths in front (ISO/IEC 14496-15) as a stream (H.264, Annex B), behind the delimiter that a transport stream wants (H.222.0, 2.14.1) and the
/// parameter sets of `avcc`.
pub fn annex_b(avcc: &[u8], mut b: &[u8]) -> Result<Vec<u8>> {
    let mut o = vec![0, 0, 0, 1, 9, 0xf0];
    let start = |o: &mut Vec<u8>, n: &[u8]| {
        o.extend([0, 0, 0, 1]);
        o.extend(n)
    };
    if avcc.len() > 6 {
        let mut at = 5;
        for (mask, _) in [(31, "sequence"), (255, "picture")] {
            let n = *avcc.get(at).context("a short configuration")? & mask;
            at += 1;
            for _ in 0..n {
                let len = avcc.get(at..at + 2).map(|x| u16::from_be_bytes([x[0], x[1]]) as usize).context("a short configuration")?;
                start(&mut o, avcc.get(at + 2..at + 2 + len).context("a short configuration")?);
                at += 2 + len
            }
        }
    }
    while let Some((n, rest)) = b.split_first_chunk::<4>() {
        let n = u32::from_be_bytes(*n) as usize;
        let unit = rest.get(..n).context("a short unit")?;
        // (its own delimiter is there already)
        if unit.first().is_some_and(|x| x & 31 != 9) {
            start(&mut o, unit)
        }
        b = &rest[n..]
    }
    Ok(o)
}
/// H.264 of the hardware encoder. It takes its turn at it and gives it back when it goes.
pub struct Avc {
    e: Encoder,
    unit: i32,
    scale: i32,
}
impl Avc {
    pub fn new(width: u32, height: u32, rate: FrameRate, bits: u64, on: OnUnit) -> Result<Avc> {
        let s = WriterSettings { codec: VideoCodec::H264, profile: Profile::Main, width, height, rate, bitrate: bits, b_frames: false, gop_secs: 1.0, primaries: 1, transfer: 1, matrix: 1, full_range: false, audio: AudioCodec::None, ..Default::default() };
        let e = Encoder::new(&s, Arc::new(To(on)))?;
        e.at_once();
        Ok(Avc { e, unit: rate.den, scale: rate.num })
    }
    pub fn pixel_buffer(&self) -> Result<NewPixelBuffer> {
        self.e.pixel_buffer()
    }
    pub fn encode(&self, n: i64, pb: &PixelBuffer) -> Result<()> {
        let t = |v: i64| CMTime { value: v, timescale: self.scale, flags: CMTimeFlags::Valid, epoch: 0 };
        self.e.encode(n, pb, t(n * self.unit as i64), t(self.unit as i64))
    }
}
impl Drop for Avc {
    fn drop(&mut self) {
        // what is inside comes out first
        if let Err(e) = self.e.complete() {
            logw!("live", "{e:#}")
        }
    }
}
/// AAC at 48 kHz, two channels: packets of 1024 samples, each behind its ADTS header (ISO/IEC 13818-7, 6.2).
pub struct Aac(Converter);
impl Aac {
    pub fn new(bits: u32) -> Result<Aac> {
        // ("aac ")
        Ok(Aac(Converter::raw(u32::from_be_bytes(*b"aac "), 0, 1024, 48000, 2, bits)?))
    }
    pub fn push(&mut self, x: &[f32]) -> Result<Vec<Vec<u8>>> {
        Ok(self.0.push(x)?.into_iter().map(|p| adts(&p)).collect())
    }
}
fn adts(p: &[u8]) -> Vec<u8> {
    let n = p.len() + 7;
    // sync, MPEG-4, no CRC; profile LC (1), 48 kHz (3), two channels (2); length; a full buffer
    let mut o = vec![0xff, 0xf1, 1 << 6 | 3 << 2, 2 << 6 | (n >> 11) as u8 & 3, (n >> 3) as u8, (n as u8) << 5 | 0x1f, 0xfc];
    o.extend(p);
    o
}
