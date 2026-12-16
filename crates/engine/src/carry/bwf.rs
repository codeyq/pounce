//! Sound of recordings as Broadcast Wave: every channel, 24 bit or 32 bit float, the timecode of the recording as time reference, tracks named.
use pn_base::*;
use pn_model::MediaItem;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Sound that is read and written at a time.
const CHUNK: usize = 1 << 16;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Depth {
    Int24,
    Float32,
}
/// The header of a file of `frames`: sizes are RF64 ones when they have to be.
fn header(rate: u32, channels: u32, d: Depth, frames: u64, reference: u64, ixml: &str) -> Vec<u8> {
    let bytes = if d == Depth::Int24 { 3 } else { 4 };
    let data = frames * channels as u64 * bytes;
    let mut bext = vec![0u8; 602];
    let origin = b"Pounce";
    bext[256..256 + origin.len()].copy_from_slice(origin);
    bext[338..346].copy_from_slice(&reference.to_le_bytes());
    bext[346..348].copy_from_slice(&1u16.to_le_bytes());
    let mut body = vec![];
    let mut chunk = |id: &[u8; 4], d: &[u8]| {
        body.extend(id);
        body.extend((d.len() as u32).to_le_bytes());
        body.extend(d);
        if d.len() % 2 == 1 {
            body.push(0);
        }
    };
    // room for the sizes of a file above 4 GiB
    let large = data + 4096 + ixml.len() as u64 > u32::MAX as u64;
    let mut ds = vec![0u8; 28];
    if large {
        ds[8..16].copy_from_slice(&data.to_le_bytes());
        ds[16..24].copy_from_slice(&frames.to_le_bytes());
    }
    chunk(if large { b"ds64" } else { b"JUNK" }, &ds);
    chunk(b"bext", &bext);
    let mut f = vec![];
    f.extend(if d == Depth::Int24 { 1u16 } else { 3 }.to_le_bytes());
    f.extend((channels as u16).to_le_bytes());
    f.extend(rate.to_le_bytes());
    f.extend((rate * channels * bytes as u32).to_le_bytes());
    f.extend((channels as u16 * bytes as u16).to_le_bytes());
    f.extend((bytes as u16 * 8).to_le_bytes());
    chunk(b"fmt ", &f);
    chunk(b"iXML", ixml.as_bytes());
    let total = 4 + body.len() as u64 + 8 + data + data % 2;
    let mut h = vec![];
    h.extend(if large { b"RF64" } else { b"RIFF" });
    h.extend(if large { u32::MAX } else { total as u32 }.to_le_bytes());
    h.extend(b"WAVE");
    let at = h.len();
    h.extend(body);
    if large {
        h[at + 8..at + 16].copy_from_slice(&total.to_le_bytes());
    }
    h.extend(b"data");
    h.extend(if large { u32::MAX } else { data as u32 }.to_le_bytes());
    h
}
/// Sound of a recording in a file of its own.
#[derive(Clone, Debug, PartialEq)]
pub struct Written {
    pub path: PathBuf,
    /// Where the samples lie in it, and how many bytes they are.
    pub data: (u64, u64),
    pub channels: u32,
    pub rate: u32,
    pub bits: u32,
    /// The sample of the recording, at that rate, that is its first.
    pub first: i64,
}
/// One file for all streams of one rate; returns what was written.
pub fn extract(m: &MediaItem, to: &Path, d: Depth, step: &mut dyn FnMut(f64) -> Result<()>) -> Result<PathBuf> {
    ensure!(m.info.has_audio(), "{} has no sound", m.name);
    let rate = m.info.audio[0].sample_rate.max(8000);
    let all: Vec<u32> = (0..m.info.audio.len() as u32).collect();
    let assets = open(m, &all, rate)?;
    // the whole recording: as long as its longest stream
    let whole = assets.iter().map(|a| a.frames()).max().unwrap_or(0).max(0);
    Ok(write(m, &assets, rate, (0, whole), (to, Taken::Fail), d, step)?.path)
}
fn open(m: &MediaItem, streams: &[u32], rate: u32) -> Result<Vec<std::sync::Arc<dyn pn_media::AudioAsset>>> {
    streams.iter().map(|i| pn_media::open_audio(Path::new(&m.path), *i, rate)).collect()
}
/// Samples [a, b) of these streams at this rate; what lies before the recording and behind it is silence.
pub fn range(m: &MediaItem, streams: &[u32], rate: u32, (a, b): (i64, i64), (to, taken): (&Path, Taken), d: Depth, step: &mut dyn FnMut(f64) -> Result<()>) -> Result<Written> {
    write(m, &open(m, streams, rate)?, rate, (a, b), (to, taken), d, step)
}
fn write(m: &MediaItem, assets: &[std::sync::Arc<dyn pn_media::AudioAsset>], rate: u32, (a, b): (i64, i64), (to, taken): (&Path, Taken), d: Depth, step: &mut dyn FnMut(f64) -> Result<()>) -> Result<Written> {
    let channels: u32 = assets.iter().map(|a| a.channels()).sum();
    ensure!((1..=64).contains(&channels), "{} has {channels} channels; up to 64 are written", m.name);
    let whole = assets.iter().map(|a| a.frames()).max().unwrap_or(0).max(0);
    // (what lies before the recording and behind it is silence: what a transition plays there)
    ensure!(b > a && b > 0 && a < whole, "{} has no sound there", m.name);
    let frames = b - a;
    let tc = m.info.start_tc.zip(m.tc_rate());
    let reference = (tc.map_or(0, |(tc, r)| r.from_frame(tc).to_scale(rate as i64).max(0)) + a).max(0) as u64;
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    // the rate that its timecode counts at, and whether labels are dropped (iXML 1.61, SPEED): without it the time reference is read in milliseconds
    let speed = tc.map_or(String::new(), |(_, r)| {
        let flag = if m.info.drop_frame && r.has_drop_frame() { "DF" } else { "NDF" };
        format!(
            "<SPEED><TIMECODE_RATE>{}/{}</TIMECODE_RATE><TIMECODE_FLAG>{flag}</TIMECODE_FLAG><FILE_SAMPLE_RATE>{rate}</FILE_SAMPLE_RATE><AUDIO_BIT_DEPTH>{}</AUDIO_BIT_DEPTH><TIMESTAMP_SAMPLE_RATE>{rate}</TIMESTAMP_SAMPLE_RATE><TIMESTAMP_SAMPLES_SINCE_MIDNIGHT_HI>{}</TIMESTAMP_SAMPLES_SINCE_MIDNIGHT_HI><TIMESTAMP_SAMPLES_SINCE_MIDNIGHT_LO>{}</TIMESTAMP_SAMPLES_SINCE_MIDNIGHT_LO></SPEED>",
            r.num,
            r.den,
            if d == Depth::Int24 { 24 } else { 32 },
            reference >> 32,
            reference & 0xffff_ffff
        )
    });
    let tracks: String = (0..channels).map(|c| format!("<TRACK><CHANNEL_INDEX>{0}</CHANNEL_INDEX><INTERLEAVE_INDEX>{0}</INTERLEAVE_INDEX><NAME>{1} {0}</NAME></TRACK>", c + 1, "Channel")).collect();
    let field = |k: &str| esc(m.field(k));
    let ixml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><BWFXML><IXML_VERSION>1.61</IXML_VERSION><SCENE>{}</SCENE><TAKE>{}</TAKE><TAPE>{}</TAPE><NOTE>{}</NOTE>{speed}<TRACK_LIST><TRACK_COUNT>{channels}</TRACK_COUNT>{tracks}</TRACK_LIST></BWFXML>",
        field("scene"),
        field("take"),
        field("reel"),
        esc(&m.notes)
    );
    let mut out = Output::create(to, taken)?;
    let say = || format!("cannot write {}", to.display());
    let head = header(rate, channels, d, frames as u64, reference, &ixml);
    out.write_all(&head).with_context(say)?;
    let from = a;
    let mut bufs: Vec<Vec<f32>> = assets.iter().map(|a| vec![0.0; CHUNK * a.channels() as usize]).collect();
    let mut bytes = Vec::with_capacity(CHUNK * channels as usize * 4);
    let mut at = 0i64;
    while at < frames {
        let n = (frames - at).min(CHUNK as i64) as usize;
        for (a, b) in assets.iter().zip(&mut bufs) {
            let c = a.channels() as usize;
            let (lo, hi) = ((from + at).clamp(0, a.frames()), (from + at + n as i64).clamp(0, a.frames()));
            b[..n * c].fill(0.0);
            if hi > lo {
                a.wait_ready(hi).with_context(|| format!("cannot read the sound of {}", m.name))?;
                let k = (lo - from - at) as usize;
                a.read(lo, &mut b[k * c..(k + (hi - lo) as usize) * c]);
            }
        }
        bytes.clear();
        for i in 0..n {
            for (a, b) in assets.iter().zip(&bufs) {
                let c = a.channels() as usize;
                for x in &b[i * c..(i + 1) * c] {
                    match d {
                        Depth::Float32 => bytes.extend(x.to_le_bytes()),
                        Depth::Int24 => bytes.extend(&((x.clamp(-1.0, 1.0) as f64 * 8_388_607.0).round() as i32).to_le_bytes()[..3]),
                    }
                }
            }
        }
        out.write_all(&bytes).with_context(say)?;
        at += n as i64;
        step(at as f64 / frames.max(1) as f64)?;
    }
    if (frames as u64 * channels as u64 * if d == Depth::Int24 { 3 } else { 4 }) % 2 == 1 {
        out.write_all(&[0]).with_context(say)?;
    }
    let bits = if d == Depth::Int24 { 24 } else { 32 };
    let data = (head.len() as u64, frames as u64 * channels as u64 * bits as u64 / 8);
    Ok(Written { path: out.commit()?, data, channels, rate, bits, first: from })
}
