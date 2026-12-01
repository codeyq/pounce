//! WAV files (RF64 beyond 4 GB), written atomically.
use super::audio_enc::pack;
use pn_base::*;
use std::path::Path;

pub fn write(path: &Path, rate: u32, channels: u32, bits: u32, samples: &[f32]) -> Result<()> {
    ensure!(matches!(bits, 16 | 24 | 32), "WAV with {bits} bits is not supported (16, 24 or 32 float)");
    ensure!((1..=1024).contains(&channels) && rate > 0, "WAV needs at least one channel and a sample rate");
    ensure!(samples.len().is_multiple_of(channels as usize), "audio must be whole frames of {channels} channels");
    let float = bits == 32;
    let data = pack(samples, bits, float);
    let align = channels * bits / 8;
    let pad = data.len() % 2;
    // fmt: plain for mono/stereo, extensible (with speaker positions) beyond
    let ext = channels > 2;
    let mut fmt = vec![];
    fmt.extend(
        if ext {
            0xfffeu16
        } else if float {
            3
        } else {
            1
        }
        .to_le_bytes(),
    );
    fmt.extend((channels as u16).to_le_bytes());
    fmt.extend(rate.to_le_bytes());
    fmt.extend((rate * align).to_le_bytes());
    fmt.extend((align as u16).to_le_bytes());
    fmt.extend((bits as u16).to_le_bytes());
    if ext {
        let mask: u32 = match channels {
            3 => 0x7,
            4 => 0x33,
            5 => 0x37,
            6 => 0x3f,
            8 => 0x63f,
            _ => 0,
        };
        fmt.extend(22u16.to_le_bytes());
        fmt.extend((bits as u16).to_le_bytes());
        fmt.extend(mask.to_le_bytes());
        fmt.extend((if float { 3u16 } else { 1 }).to_le_bytes());
        fmt.extend([0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71]);
    }
    let body = 4 + 8 + fmt.len() + 8 + data.len() + pad;
    let big = body > u32::MAX as usize;
    let mut o = Vec::with_capacity(body + 64);
    o.extend(if big { b"RF64" } else { b"RIFF" });
    o.extend((if big { u32::MAX } else { body as u32 }).to_le_bytes());
    o.extend(b"WAVE");
    if big {
        o.extend(b"ds64");
        o.extend(28u32.to_le_bytes());
        o.extend((body as u64 + 36).to_le_bytes());
        o.extend((data.len() as u64).to_le_bytes());
        o.extend(((samples.len() / channels as usize) as u64).to_le_bytes());
        o.extend(0u32.to_le_bytes());
    }
    o.extend(b"fmt ");
    o.extend((fmt.len() as u32).to_le_bytes());
    o.extend(fmt);
    o.extend(b"data");
    o.extend((if big { u32::MAX } else { data.len() as u32 }).to_le_bytes());
    o.extend(&data);
    o.extend(vec![0; pad]);
    write_atomic(path, &o)
}
