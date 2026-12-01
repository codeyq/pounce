//! Movie writing. The default back end pipes exact code values to software encoders of ffmpeg (x264, x265, prores_ks; see docs/WORKING.md: no hardware
//! encoder outside the machine-wide lock); with the `media` feature the product's own writer is used for the codecs it supports.
use crate::encode::*;
use crate::profile::*;
use pn_base::*;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{SyncSender, sync_channel};

#[derive(Clone, Debug)]
pub struct VideoSpec { pub w: u32, pub h: u32, pub rate: FrameRate, pub bitrate: u64, pub timecode: Option<String>, pub audio: Option<PathBuf>, /* top field first interlaced coding */ pub interlaced: bool, pub no_b: bool }
pub fn ffmpeg_available() -> bool { Command::new("ffmpeg").arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success()) }
/// x265 sizes its own thread pool and is chatty.
const X265: &str = "log-level=error:pools=4";
fn tag_names(p: &Profile) -> [String; 3] {
    let pr = match p.primaries { 1 => "bt709", 9 => "bt2020", 12 => "smpte432", _ => "unknown" };
    let tr = match p.transfer { 1 => "bt709", 14 => "bt2020-10", 16 => "smpte2084", 18 => "arib-std-b67", _ => "unknown" };
    let mx = match p.matrix_tag { 1 => "bt709", 9 => "bt2020nc", 6 => "smpte170m", _ => "unknown" };
    [pr.into(), tr.into(), mx.into()]
}
/// Encoder process fed with raw semi-planar frames from a bounded queue.
pub struct Pipe { child: Child, tx: Option<SyncSender<Vec<u8>>>, th: Option<std::thread::JoinHandle<Result<()>>>, pub frames: i64 }
impl Pipe {
    pub fn open(path: &Path, p: &Profile, v: &VideoSpec, pix: &str) -> Result<Pipe> {
        if let Some(d) = path.parent() { std::fs::create_dir_all(d)? }
        let [pr, tr, mx] = tag_names(p);
        let range = if p.full { "pc" } else { "tv" };
        let rate = format!("{}/{}", v.rate.num, v.rate.den);
        let mut a: Vec<String> = ["-y", "-v", "error", "-nostats", "-f", "rawvideo", "-pix_fmt", pix, "-s", &format!("{}x{}", v.w, v.h), "-framerate", &rate, "-color_range", range, "-color_primaries", &pr, "-color_trc", &tr, "-colorspace", &mx, "-i", "-"].map(String::from).to_vec();
        if let Some(w) = &v.audio { a.extend(["-i".into(), w.to_string_lossy().into_owned(), "-map".into(), "0:v".into(), "-map".into(), "1:a".into()]) }
        let push = |a: &mut Vec<String>, s: &[&str]| a.extend(s.iter().map(|x| x.to_string()));
        let gop = ((p.gop as f64 * v.rate.fps()).round() as i64).max(1).to_string();
        let br = v.bitrate.to_string();
        let bf = if v.no_b || p.codec == Codec::H264 || matches!(p.vendor, Vendor::DjiDrone | Vendor::DjiHandheld) { "0" } else { "2" };
        match p.codec {
            Codec::Hevc420 => push(&mut a, &["-c:v", "libx265", "-preset", "ultrafast", "-profile:v", "main10", "-pix_fmt", "yuv420p10le", "-tag:v", "hvc1", "-b:v", &br, "-g", &gop, "-bf", bf, "-x265-params", X265]),
            Codec::Hevc8 => push(&mut a, &["-c:v", "libx265", "-preset", "ultrafast", "-profile:v", "main", "-pix_fmt", "yuv420p", "-tag:v", "hvc1", "-b:v", &br, "-g", &gop, "-bf", bf, "-x265-params", X265]),
            Codec::Hevc422 => push(&mut a, &["-c:v", "libx265", "-preset", "ultrafast", "-profile:v", "main422-10", "-pix_fmt", "yuv422p10le", "-tag:v", "hvc1", "-b:v", &br, "-g", &gop, "-bf", bf, "-x265-params", X265]),
            Codec::H264 if v.interlaced => push(&mut a, &["-c:v", "libx264", "-preset", "medium", "-profile:v", "high", "-pix_fmt", "yuv420p", "-b:v", &br, "-g", &gop, "-bf", bf, "-flags", "+ilme+ildct", "-x264-params", "tff=1", "-field_order", "tt"]),
            Codec::H264 => push(&mut a, &["-c:v", "libx264", "-preset", "veryfast", "-profile:v", "high", "-pix_fmt", "yuv420p", "-b:v", &br, "-g", &gop, "-bf", bf]),
            Codec::H264Intra422 => push(&mut a, &["-c:v", "libx264", "-preset", "veryfast", "-profile:v", "high422", "-pix_fmt", "yuv422p10le", "-g", "1", "-b:v", &br, "-maxrate", &br, "-bufsize", &br, "-x264-params", &format!("fullrange={}:colormatrix=bt709:slices=8", if p.full { "on" } else { "off" })]),
            // prores_ks takes the tags of its frame header from the frames, not from the output options
            Codec::ProresHq => push(&mut a, &["-vf", &format!("format=yuv422p10le,setparams=range={range}:color_primaries={pr}:color_trc={tr}:colorspace={mx}"), "-c:v", "prores_ks", "-profile:v", "3", "-vendor", "apl0", "-pix_fmt", "yuv422p10le"]),
        }
        push(&mut a, &["-threads", "4"]);
        push(&mut a, &["-color_range", range, "-color_primaries", &pr, "-color_trc", &tr, "-colorspace", &mx, "-chroma_sample_location", "left"]);
        if v.audio.is_some() {
            match p.audio {
                Audio::Aac => push(&mut a, &["-c:a", "aac", "-b:a", "256k"]),
                Audio::Pcm16be => push(&mut a, &["-c:a", "pcm_s16be"]),
                Audio::Pcm24le => push(&mut a, &["-c:a", "pcm_s24le"]),
                Audio::None => push(&mut a, &["-an"]),
            }
        }
        if let Some(tc) = &v.timecode { push(&mut a, &["-timecode", tc]) }
        let mux = match p.vendor { Vendor::Sony | Vendor::Nikon | Vendor::Apple => "mov", _ if p.ext.eq_ignore_ascii_case("mov") => "mov", _ => "mp4" };
        push(&mut a, &["-map_metadata", "-1", "-fflags", "+bitexact", "-flags:v", "+bitexact", "-video_track_timescale", &(v.rate.num * if v.rate.num < 1000 { 1000 } else { 1 }).to_string(), "-f", mux]);
        a.push(path.to_string_lossy().into_owned());
        let mut child = Command::new("ffmpeg").args(&a).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().context("cannot start ffmpeg")?;
        let mut stdin = child.stdin.take().context("ffmpeg stdin")?;
        let (tx, rx) = sync_channel::<Vec<u8>>(3);
        let th = std::thread::Builder::new().name("testgen.pipe".into()).spawn(move || -> Result<()> { for f in rx { stdin.write_all(&f).context("encoder closed its input")? } Ok(()) })?;
        Ok(Pipe { child, tx: Some(tx), th: Some(th), frames: 0 })
    }
    pub fn frame(&mut self, d: Vec<u8>) -> Result<()> {
        self.frames += 1;
        if self.tx.as_ref().unwrap().send(d).is_err() { bail!("encoder stopped: {}", self.stderr()) }
        Ok(())
    }
    fn stderr(&mut self) -> String { use std::io::Read; let mut s = String::new(); if let Some(e) = self.child.stderr.as_mut() { let _ = e.read_to_string(&mut s); } s }
    pub fn finish(mut self) -> Result<()> {
        drop(self.tx.take());
        let r = self.th.take().unwrap().join().map_err(|_| anyhow!("pipe thread panicked"))?;
        let err = self.stderr();
        let st = self.child.wait()?;
        ensure!(st.success(), "ffmpeg failed: {err}");
        r
    }
}
/// Run ffmpeg with arguments; used for proxies, thumbnails and checks.
pub fn ffmpeg(args: &[&str]) -> Result<Vec<u8>> {
    let o = Command::new("ffmpeg").args(["-y", "-v", "error", "-nostdin"]).args(args).output().context("cannot start ffmpeg")?;
    ensure!(o.status.success(), "ffmpeg {}: {}", args.join(" "), String::from_utf8_lossy(&o.stderr));
    Ok(o.stdout)
}
pub fn ffprobe(path: &Path) -> Result<serde_json::Value> {
    let o = Command::new("ffprobe").args(["-v", "error", "-show_streams", "-show_format", "-of", "json"]).arg(path).output().context("cannot start ffprobe")?;
    ensure!(o.status.success(), "ffprobe: {}", String::from_utf8_lossy(&o.stderr));
    Ok(serde_json::from_slice(&o.stdout)?)
}
/// Decode one frame to planar 10-bit (or 8-bit) code values: (y, cb, cr) with no range or matrix conversion.
pub fn decode_frame(path: &Path, p: &Profile, w: u32, h: u32, index: i64) -> Result<[Vec<u16>; 3]> {
    let pix = match (p.codec.bits(), p.codec.sub()) { (8, _) => "yuv420p", (_, (2, 2)) => "yuv420p10le", _ => "yuv422p10le" };
    let raw = ffmpeg(&["-noautorotate", "-i", &path.to_string_lossy(), "-vf", &format!("select=eq(n\\,{index})"), "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", pix, "-"])?;
    split_planar(&raw, p, w, h)
}
/// Same, but seeking by time (fast; used for previews).
pub fn decode_frame_at(path: &Path, p: &Profile, w: u32, h: u32, secs: f64) -> Result<[Vec<u16>; 3]> {
    let pix = match (p.codec.bits(), p.codec.sub()) { (8, _) => "yuv420p", (_, (2, 2)) => "yuv420p10le", _ => "yuv422p10le" };
    let raw = ffmpeg(&["-noautorotate", "-ss", &format!("{secs:.4}"), "-i", &path.to_string_lossy(), "-frames:v", "1", "-f", "rawvideo", "-pix_fmt", pix, "-"])?;
    split_planar(&raw, p, w, h)
}
fn split_planar(raw: &[u8], p: &Profile, w: u32, h: u32) -> Result<[Vec<u16>; 3]> {
    let (cw, ch) = p.codec.sub();
    let px = if p.codec.bits() == 8 { raw.iter().map(|b| *b as u16).collect::<Vec<_>>() } else { raw.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect() };
    let (n, m) = ((w * h) as usize, (w / cw * (h / ch)) as usize);
    ensure!(px.len() >= n + 2 * m, "short frame: {} values", px.len());
    Ok([px[..n].to_vec(), px[n..n + m].to_vec(), px[n + m..n + 2 * m].to_vec()])
}
/// Split a semi-planar frame produced by `CameraEncoder::bytes` into code values.
pub fn split_codes(e: &CameraEncoder, d: &[u8], w: u32, h: u32) -> [Vec<u16>; 3] {
    let (cw, ch) = e.profile.codec.sub();
    let bits = e.profile.codec.bits();
    let px: Vec<u16> = if bits == 8 { d.iter().map(|b| *b as u16).collect() } else { d.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c) >> (16 - bits)).collect() };
    let (n, m) = ((w * h) as usize, (w.div_ceil(cw) * h.div_ceil(ch)) as usize);
    let c = &px[n..n + 2 * m];
    [px[..n].to_vec(), c.iter().step_by(2).copied().collect(), c.iter().skip(1).step_by(2).copied().collect()]
}

/// Finished code values go either to ffmpeg or (feature `media`) straight into the product's hardware writer.
pub enum Out {
    Pipe(Pipe),
    #[cfg(feature = "media")]
    Media { w: Box<dyn pn_media::MovieWriter>, n: i64 },
}
impl Out {
    /// True when pn-media can write this profile.
    pub fn media_ok(p: &Profile, v: &VideoSpec) -> bool { cfg!(feature = "media") && !v.interlaced && p.codec != Codec::H264Intra422 }
    pub fn open(path: &Path, p: &Profile, v: &VideoSpec, pix: &str, prefer_media: bool) -> Result<Out> {
        #[cfg(feature = "media")]
        if (prefer_media || !ffmpeg_available()) && Out::media_ok(p, v) {
            use pn_media::{AudioCodec as A, VideoCodec as V};
            ensure!(std::env::var_os("POUNCE_ENCODER_LOCK").is_some(), "POUNCE_ENCODER_LOCK is not set: start this through cargo, or export it (docs/WORKING.md)");
            if let Some(d) = path.parent() { std::fs::create_dir_all(d)? }
            let s = pn_media::WriterSettings {
                codec: match p.codec { Codec::Hevc420 => V::Hevc10, Codec::Hevc422 => V::Hevc42210, Codec::Hevc8 => V::Hevc, Codec::H264 => V::H264, _ => V::Prores422Hq }, width: v.w, height: v.h, rate: v.rate, bitrate: if p.codec == Codec::ProresHq { 0 } else { v.bitrate }, gop_secs: p.gop,
                b_frames: !(v.no_b || p.codec == Codec::H264 || matches!(p.vendor, Vendor::DjiDrone | Vendor::DjiHandheld)), primaries: p.primaries, transfer: p.transfer, matrix: p.matrix_tag, full_range: p.full,
                audio: if v.audio.is_none() { A::None } else { match p.audio { Audio::None => A::None, Audio::Aac => A::Aac, Audio::Pcm16be => A::Pcm16, Audio::Pcm24le => A::Pcm24 } }, audio_rate: 48000, audio_channels: 2, start_timecode: v.timecode.as_ref().and_then(|t| v.rate.parse_timecode(t)).map(|t| t.0), faststart: false, replace: true, ..Default::default()
            };
            return Ok(Out::Media { w: pn_media::create_writer(path, &s)?, n: 0 });
        }
        let _ = prefer_media;
        Ok(Out::Pipe(Pipe::open(path, p, v, pix)?))
    }
    pub fn frame(&mut self, g: &crate::engine::Gfx, enc: &CameraEncoder, img: &pn_gpu::Tex, n: u32) -> Result<()> {
        match self {
            Out::Pipe(p) => p.frame(enc.bytes(g, img, n)?),
            #[cfg(feature = "media")]
            Out::Media { w, n: k } => {
                let pb = w.pixel_buffer()?;
                let f = |i: usize| pn_gpu::PixelBuffer::plane_format(pb.format(), i).context("unsupported encoder buffer");
                let (y, c) = (pb.texture(0, f(0)?)?, pb.texture(1, f(1)?)?);
                enc.run(g, img, &y, &c, n)?;
                w.append_video(*k, pb.freeze())?;
                *k += 1;
                Ok(())
            }
        }
    }
    /// Raw frame (interlaced weaving, patterns).
    pub fn raw(&mut self, d: Vec<u8>) -> Result<()> {
        match self {
            Out::Pipe(p) => p.frame(d),
            #[cfg(feature = "media")]
            Out::Media { .. } => bail!("raw frames need the ffmpeg back end"),
        }
    }
    pub fn finish(self, _audio: &[f32]) -> Result<()> {
        match self {
            Out::Pipe(p) => p.finish(),
            #[cfg(feature = "media")]
            Out::Media { mut w, .. } => { if !_audio.is_empty() { w.append_audio(_audio)? } w.finish()?; Ok(()) }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    /// Smooth full-swing codes in, the same codes out: no range, matrix or bit-depth conversion on the way through any encoder, and the tags of the profile.
    #[test]
    fn encoders_keep_code_values() {
        if !ffmpeg_available() { return }
        let (w, h) = (128u32, 96u32);
        for id in ["zf_nlog", "a7rv_slog3", "a7rv_slog3_i", "pocket4_dlog", "iphone_applelog", "iphone_hevc", "rec709_h264"] {
            let p = crate::profile::profile(id).unwrap();
            let (bits, (cw, ch)) = (p.codec.bits(), p.codec.sub());
            let top = ((1u32 << bits) - 1) as f32;
            let (lo, hi) = if p.full { (4.0, top - 4.0) } else { (top * 64.0 / 1023.0, top * 940.0 / 1023.0) };
            let code = |f: f32| (lo + (hi - lo) * f).round() as u16;
            let y: Vec<u16> = (0..w * h).map(|i| code((i % w) as f32 / (w - 1) as f32)).collect();
            let (u, v) = (w / cw, h / ch);
            let c: Vec<u16> = (0..u * v).flat_map(|i| [code(0.3 + 0.4 * (i / u) as f32 / v as f32), code(0.7 - 0.4 * (i % u) as f32 / u as f32)]).collect();
            let raw: Vec<u8> = y.iter().chain(&c).flat_map(|s| if bits == 8 { vec![*s as u8] } else { (s << (16 - bits)).to_le_bytes().to_vec() }).collect();
            let pix = match (bits, ch) { (8, _) => "nv12", (_, 2) => "p010le", _ => "p210le" };
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/scratch/testgen/{}-{id}.{}", std::process::id(), p.ext));
            let spec = VideoSpec { w, h, rate: FrameRate::new(25, 1), bitrate: 20_000_000, timecode: None, audio: None, interlaced: false, no_b: false };
            let mut e = Pipe::open(&path, &p, &spec, pix).unwrap();
            for _ in 0..3 { e.frame(raw.clone()).unwrap() }
            e.finish().unwrap();
            let (got, tags, file) = (decode_frame(&path, &p, w, h, 2), ffprobe(&path), std::fs::read(&path).unwrap());
            let _ = std::fs::remove_file(&path);
            let (got, tags) = (got.unwrap(), tags.unwrap());
            if p.codec == Codec::ProresHq {
                // in the frame header; the colr box is added by `vendor::finish`
                let at = file.windows(4).position(|b| b == b"icpf").unwrap();
                assert_eq!(file[at + 18..at + 21], [p.primaries as u8, p.transfer as u8, p.matrix_tag as u8], "{id}");
            } else {
                let tag = |k: &str| tags["streams"][0][k].as_str().unwrap_or("unknown").to_string();
                assert_eq!([tag("color_primaries"), tag("color_transfer"), tag("color_space")], tag_names(&p), "{id}");
                assert_eq!(tag("color_range"), if p.full { "pc" } else { "tv" }, "{id}");
            }
            let want = [y, c.iter().step_by(2).copied().collect(), c.iter().skip(1).step_by(2).copied().collect()];
            for k in 0..3 {
                let d: Vec<f32> = got[k].iter().zip(&want[k]).map(|(a, b)| *a as f32 - *b as f32).collect();
                let (bias, rms) = (d.iter().sum::<f32>() / d.len() as f32, (d.iter().map(|x| x * x).sum::<f32>() / d.len() as f32).sqrt());
                assert!(bias.abs() < 0.5 && rms < top * 0.004, "{id} plane {k}: bias {bias} rms {rms}");
            }
        }
    }
}
