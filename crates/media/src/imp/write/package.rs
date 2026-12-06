//! Movies in another container than MOV and MP4: WebM and MKV (RFC 9559; what WebM takes of it: https://www.webmproject.org/docs/container/), and HLS (RFC 8216)
//! of segments that are pieces of MP4. The movie is written as an MP4 beside its place first, by the same writer as any other, and what is coded there is put
//! into the container that was asked for when it is complete.
use super::mux::{self, Out, bx, full};
use crate::*;
use pn_base::{Output, Seen, sys};
use pn_demux::{Container, Kind, Track};
use std::collections::VecDeque;
use std::io::Write;
use std::path::PathBuf;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Form {
    Webm,
    Mkv,
    Hls,
}
/// What a container does not hold, in words.
pub fn problem(ext: &str, s: &WriterSettings) -> Option<String> {
    use VideoCodec::*;
    let sound = |list: &[AudioCodec]| s.audio == AudioCodec::None || list.contains(&s.audio);
    if let Some(p) = super::mxf::problem(ext, s) {
        return Some(p);
    }
    match ext {
        "webm" if !s.codec.is_soft() => Some("WebM holds AV1 and VP9; choose one of them, or .mkv".into()),
        "webm" if !sound(&[AudioCodec::Opus]) => Some("WebM holds Opus; choose it, or .mkv".into()),
        "webm" if !s.subtitles.is_empty() => Some("WebM files get their subtitles beside them (sidecar); for tracks inside choose .mkv or .mp4".into()),
        "mkv" if s.codec.is_prores() => Some("ProRes needs a .mov file".into()),
        "m3u8" if !matches!(s.codec, H264 | Hevc | Hevc10 | Av1 | Av1Ten) => Some("HLS holds H.264, H.265 of 4:2:0 and AV1".into()),
        "m3u8" if !sound(&[AudioCodec::Aac]) => Some("HLS holds AAC sound".into()),
        "m3u8" if s.streams.len() > 1 => Some("HLS gets one audio stream; choose audio_tracks main".into()),
        "m3u8" if !s.subtitles.is_empty() => Some("HLS gets its subtitles beside it (sidecar)".into()),
        "webm" | "mkv" | "m3u8" if s.alpha.is_some() => Some("movies with an alpha channel need a .mov file".into()),
        "mp4" | "m4v" if s.audio == AudioCodec::Opus && !matches!(s.audio_channels, 1 | 2 | 6 | 8) => Some(format!("Opus is written mono, stereo, 5.1 or 7.1, not with {} channels", s.audio_channels)),
        "mov" | "qt" if s.codec.is_soft() => Some("AV1 and VP9 are of .mp4, .webm and .mkv files".into()),
        "mov" | "qt" if s.audio == AudioCodec::Opus => Some("Opus is of .mp4, .webm and .mkv files".into()),
        _ if s.audio == AudioCodec::Opus && s.audio_rate != 48000 => Some("Opus has 48 kHz; choose that sample rate".into()),
        _ => None,
    }
}
pub fn create(path: &Path, s: &WriterSettings) -> Result<Box<dyn MovieWriter>> {
    let ext = file_ext(&path.to_string_lossy());
    let form = match ext.as_str() {
        "webm" => Form::Webm,
        "mkv" => Form::Mkv,
        _ => Form::Hls,
    };
    if let Some(p) = problem(&ext, s) {
        bail!("{p}");
    }
    let out = Output::create(path, super::writer::taken(s))?;
    // (a name that is swept away when the program ends before it is done)
    let mut name = out.temporary().as_os_str().to_owned();
    name.push(".mp4");
    let part = Part(name.into());
    // what a segment has to begin with is a picture that stands alone
    let gop = if form == Form::Hls { if s.gop_secs > 0.0 { s.gop_secs.min(SEGMENT as f32) } else { 2.0 } } else { s.gop_secs };
    let inner = WriterSettings { faststart: false, replace: true, only: None, subtitles: vec![], chapters: vec![], cover: vec![], start_timecode: None, metadata: vec![], gop_secs: gop, ..s.clone() };
    let w = super::writer::create(&part.0, &inner)?;
    Ok(Box::new(Packaged { w: Some(w), out: Some(out), part, form, s: s.clone() }))
}
/// The MP4 beside: gone when it is not needed any more.
struct Part(PathBuf);
impl Drop for Part {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
struct Packaged {
    w: Option<Box<dyn MovieWriter>>,
    out: Option<Output>,
    part: Part,
    form: Form,
    s: WriterSettings,
}
impl Packaged {
    fn w(&mut self) -> Result<&mut Box<dyn MovieWriter>> {
        self.w.as_mut().context("writer is closed")
    }
}
impl MovieWriter for Packaged {
    fn pixel_buffer(&self) -> Result<NewPixelBuffer> {
        self.w.as_ref().context("writer is closed")?.pixel_buffer()
    }
    fn pixel_buffer_of(&mut self, n: i64) -> Result<NewPixelBuffer> {
        self.w()?.pixel_buffer_of(n)
    }
    fn append_video(&mut self, n: i64, pb: PixelBuffer) -> Result<()> {
        self.w()?.append_video(n, pb)
    }
    fn append_packet(&mut self, p: Packet) -> Result<()> {
        self.w()?.append_packet(p)
    }
    fn next_pass(&mut self) -> Result<Option<Vec<(i64, i64)>>> {
        self.w()?.next_pass()
    }
    fn rest(&mut self) -> Result<()> {
        self.w()?.rest()
    }
    fn append_stream(&mut self, stream: usize, samples: &[f32]) -> Result<()> {
        self.w()?.append_stream(stream, samples)
    }
    fn set_light(&mut self, max_cll: f32, max_fall: f32) -> Result<()> {
        (self.s.max_cll, self.s.max_fall) = (max_cll, max_fall);
        self.w()?.set_light(max_cll, max_fall)
    }
    fn finish_named(mut self: Box<Self>) -> Result<(u64, PathBuf)> {
        self.w.take().context("writer is closed")?.finish_named()?;
        let out = self.out.take().context("writer is closed")?;
        package(&self.part.0, out, self.form, &self.s)
    }
    fn cancel(mut self: Box<Self>) {
        if let Some(w) = self.w.take() {
            w.cancel()
        }
    }
}
fn package(part: &Path, out: Output, form: Form, s: &WriterSettings) -> Result<(u64, PathBuf)> {
    let c = pn_demux::open(part)?;
    match form {
        Form::Hls => hls(part, &c, out, s),
        _ => matroska(&c, out, form == Form::Webm, s),
    }
}

// ------------------------------------------------------------------ Matroska
/// An element: its id, how long it is (8 bytes wherever it is written so that it can be told before), and what it holds.
fn el(id: u32, body: impl AsRef<[u8]>) -> Vec<u8> {
    let b = body.as_ref();
    let mut o = id_bytes(id);
    o.extend(size_bytes(b.len() as u64));
    o.extend(b);
    o
}
fn id_bytes(id: u32) -> Vec<u8> {
    let b = id.to_be_bytes();
    b[(id.leading_zeros() / 8) as usize..].to_vec()
}
/// As short as it can be (RFC 8794, 4.1).
fn size_bytes(n: u64) -> Vec<u8> {
    let len = (1..=8).find(|l| n < (1u64 << (7 * l)) - 1).unwrap_or(8);
    let v = n | 1u64 << (7 * len);
    v.to_be_bytes()[8 - len..].to_vec()
}
fn uint(id: u32, v: u64) -> Vec<u8> {
    let b = v.to_be_bytes();
    el(id, &b[(v.leading_zeros() as usize / 8).min(7)..])
}
/// Eight bytes, whatever it is: what is written before it is known.
fn wide(id: u32, v: u64) -> Vec<u8> {
    el(id, v.to_be_bytes())
}
fn float(id: u32, v: f64) -> Vec<u8> {
    el(id, v.to_be_bytes())
}
fn text(id: u32, v: &str) -> Vec<u8> {
    el(id, v.as_bytes())
}
/// What an element is called: RFC 9559, 5.
mod id {
    pub const SEEK_HEAD: u32 = 0x114d_9b74;
    pub const INFO: u32 = 0x1549_a966;
    pub const TRACKS: u32 = 0x1654_ae6b;
    pub const CUES: u32 = 0x1c53_bb6b;
    pub const CHAPTERS: u32 = 0x1043_a770;
    pub const TAGS: u32 = 0x1254_c367;
    pub const CLUSTER: u32 = 0x1f43_b675;
    pub const SEGMENT: u32 = 0x1853_8067;
}
/// Nanoseconds of a tick of a block: a millisecond, as WebM has it.
const TICK: i64 = 1_000_000;
struct Block {
    track: usize,
    ticks: i64,
    key: bool,
    sample: usize,
    size: u32,
    /// Nanoseconds at its end that are not heard.
    pad: i64,
    /// Subtitles: how long it is seen, and its text.
    cue: Option<(i64, usize)>,
}
fn codec_of(t: &Track, s: &WriterSettings) -> Result<(&'static str, Vec<u8>)> {
    let atom = |n: &str| t.atom(n).map(<[u8]>::to_vec).context("the tables of the movie do not agree");
    Ok(match t.codec.as_str() {
        "h264" => ("V_MPEG4/ISO/AVC", atom("avcC")?),
        "hevc" => ("V_MPEGH/ISO/HEVC", atom("hvcC")?),
        "av1" => ("V_AV1", atom("av1C")?),
        // (VP9 Codec Feature Metadata of WebM: profile, level, bit depth, chroma)
        "vp9" => {
            let c = atom("vpcC")?;
            let c = c.get(4..8).filter(|_| c.len() >= 8).context("the tables of the movie do not agree")?;
            ("V_VP9", vec![1, 1, c[0], 2, 1, c[1], 3, 1, c[2] >> 4, 4, 1, c[2] >> 1 & 7])
        }
        "aac" => ("A_AAC", pn_demux::aac_config(&t.audio.as_ref().context("the tables of the movie do not agree")?.cookie).context("the tables of the movie do not agree")?),
        "opus" => ("A_OPUS", crate::imp::audio::opus_head(&t.audio.as_ref().context("the tables of the movie do not agree")?.cookie).context("the tables of the movie do not agree")?),
        "alac" => ("A_ALAC", t.audio.as_ref().context("the tables of the movie do not agree")?.cookie.clone()),
        "pcm" if s.audio == AudioCodec::Pcm32f => ("A_PCM/FLOAT/IEEE", vec![]),
        "pcm" => ("A_PCM/INT/LIT", vec![]),
        c => bail!("{c} is not put into Matroska"),
    })
}
/// Language (RFC 9559, 5.1.4.1.19: of ISO 639-2, the bibliographic code where there are two: the Library of Congress' list) and LanguageBCP47.
fn tongue(tag: &str) -> Vec<u8> {
    let three = super::text::three(tag);
    const TWO: [(&str, &str); 20] = [
        ("zho", "chi"), ("deu", "ger"), ("fra", "fre"), ("nld", "dut"), ("ces", "cze"), ("slk", "slo"), ("ell", "gre"), ("eus", "baq"), ("fas", "per"), ("hye", "arm"),
        ("isl", "ice"), ("kat", "geo"), ("mkd", "mac"), ("mri", "mao"), ("msa", "may"), ("mya", "bur"), ("ron", "rum"), ("sqi", "alb"), ("bod", "tib"), ("cym", "wel"),
    ];
    let mut o = text(0x22b59c, TWO.iter().find(|t| t.0 == three).map_or(three, |t| t.1));
    if !tag.is_empty() {
        o.extend(text(0x22b59d, tag));
    }
    o
}
fn colour(s: &WriterSettings) -> Vec<u8> {
    let mut o = [uint(0x55b1, s.matrix as u64), uint(0x55b9, if s.full_range { 2 } else { 1 }), uint(0x55ba, s.transfer as u64), uint(0x55bb, s.primaries as u64)].concat();
    if s.transfer == 16 {
        if s.max_cll > 0.0 || s.max_fall > 0.0 {
            o.extend(uint(0x55bc, s.max_cll.round().max(1.0) as u64));
            o.extend(uint(0x55bd, s.max_fall.round().max(1.0) as u64));
        }
        if s.master_max > 0.0 {
            let p = s.master_display.primaries();
            let all = [p[0], p[1], p[2], [0.3127, 0.3290]];
            let mut m: Vec<u8> = all.iter().flatten().enumerate().flat_map(|(i, v)| float(0x55d1 + i as u32, *v)).collect();
            m.extend(float(0x55d9, s.master_max as f64));
            m.extend(float(0x55da, s.master_min as f64));
            o.extend(el(0x55d0, m));
        }
    }
    el(0x55b0, o)
}
/// Nanoseconds of the beginning of a track's sound that are not heard.
fn lead(t: &Track) -> i64 {
    let first = t.samples.first().map_or(0, |s| s.pts);
    (Time::from_scale(-first, t.timescale.max(1)) - t.start).to_scale(1_000_000_000).max(0)
}
fn matroska(movie: &Container, mut out: Output, webm: bool, s: &WriterSettings) -> Result<(u64, PathBuf)> {
    let tracks: Vec<&Track> = movie.tracks.iter().filter(|t| matches!(t.kind, Kind::Video | Kind::Audio) && !t.samples.is_empty()).collect();
    let video = tracks.iter().position(|t| t.kind == Kind::Video).context("no picture")?;
    let (mut entries, mut blocks) = (vec![], vec![]);
    let mut end = 0i64;
    let mut sounds = 0usize;
    for (k, t) in tracks.iter().enumerate() {
        let (codec, private) = codec_of(t, s)?;
        let mut e = [uint(0xd7, k as u64 + 1), uint(0x73c5, k as u64 + 1), uint(0x9c, 0)].concat();
        e.extend(text(0x86, codec));
        if !private.is_empty() {
            e.extend(el(0x63a2, &private));
        }
        let ns = |v: i64| mul_div(v, 1_000_000_000, t.timescale.max(1));
        let before = if t.kind == Kind::Audio { lead(t) } else { 0 };
        if t.kind == Kind::Video {
            e.extend(uint(0x83, 1));
            e.extend(uint(0x23e383, mul_div(1_000_000_000, s.rate.den as i64, s.rate.num as i64) as u64));
            let v = t.video.clone().unwrap_or_default();
            let mut d = [uint(0xb0, v.coded_w as u64), uint(0xba, v.coded_h as u64)].concat();
            let (w, h) = (s.par.0.max(1) as u64, s.par.1.max(1) as u64);
            if w != h {
                d.extend(uint(0x54b0, (v.coded_w as u64 * w).div_ceil(h)));
                d.extend(uint(0x54ba, v.coded_h as u64));
            }
            // (a track that says nothing is an English one)
            e.extend(tongue(""));
            // (not interlaced)
            d.extend(uint(0x9a, 2));
            d.extend(colour(s));
            // everything around (RFC 9559, Projection: equirectangular, the whole of it; its private part is an `equi` box of Spherical Video V2 without its head)
            if s.sphere {
                d.extend(el(0x7670, [uint(0x7671, 1), el(0x7672, [0u8; 20])].concat()))
            }
            e.extend(el(0xe0, d));
        } else {
            let a = t.audio.clone().unwrap_or_default();
            e.extend(uint(0x83, 2));
            if before > 0 {
                e.extend(uint(0x56aa, before as u64));
            }
            if t.codec == "opus" {
                e.extend(uint(0x56bb, 80_000_000));
            }
            let mut d = [float(0xb5, a.sample_rate), uint(0x9f, a.channels as u64)].concat();
            if t.codec == "pcm" || t.codec == "alac" {
                d.extend(uint(0x6264, a.bits.max(16) as u64));
            }
            e.extend(el(0xe1, d));
            let l = s.streams.get(sounds).cloned().unwrap_or_default();
            if !l.name.is_empty() {
                e.extend(text(0x536e, &l.name));
            }
            e.extend(tongue(&l.language));
            e.extend(uint(0x88, (sounds == 0) as u64));
            sounds += 1;
        }
        entries.push(el(0xae, e));
        // what is heard ends where the movie says
        let heard = ns((t.start + t.duration).to_scale(t.timescale.max(1)));
        for (i, x) in t.samples.iter().enumerate() {
            let at = ns(t.start.to_scale(t.timescale.max(1)) + x.pts);
            let over = if t.kind == Kind::Audio && i + 1 == t.samples.len() { (at + ns(x.dur as i64) - heard).max(0) } else { 0 };
            blocks.push(Block { track: k, ticks: (at + before + TICK / 2).div_euclid(TICK), key: x.sync || t.kind == Kind::Audio, sample: i, size: x.size, pad: over, cue: None });
        }
        end = end.max(heard);
    }
    // sounds are read in pieces: blocks of one track stay in their order, all of them go by the time of the picture that is decoded then
    let mut cues: Vec<(usize, usize)> = vec![];
    for (i, t) in s.subtitles.iter().enumerate() {
        let k = tracks.len() + i;
        let e = [uint(0xd7, k as u64 + 1), uint(0x73c5, k as u64 + 1), uint(0x9c, 0), uint(0x83, 0x11), text(0x86, "S_TEXT/UTF8"), tongue(&t.language), uint(0x88, 0)].concat();
        entries.push(el(0xae, e));
        for (n, (from, to, words)) in t.cues.iter().enumerate() {
            let (a, b) = (from.to_scale(1_000_000_000 / TICK), to.to_scale(1_000_000_000 / TICK));
            if b <= a || a < 0 || words.len() > 1 << 20 {
                continue;
            }
            cues.push((i, n));
            blocks.push(Block { track: k, ticks: a, key: true, sample: 0, size: words.len() as u32, pad: 0, cue: Some((b - a, cues.len() - 1)) });
        }
    }
    // decoding order of the pictures, with everything else between them where its time is
    let mut order: Vec<usize> = (0..blocks.len()).collect();
    let mut when: Vec<i64> = blocks.iter().map(|b| b.ticks).collect();
    let mut last = i64::MIN;
    for (i, b) in blocks.iter().enumerate() {
        if b.track == video {
            // (a picture that is shown before one that is decoded before it comes when that one does)
            last = if b.key { last.max(b.ticks) } else { last.max(b.ticks.min(last)) };
            when[i] = last;
        }
    }
    order.sort_by_key(|i| (when[*i], blocks[*i].track != video, *i));
    // clusters: one begins with each picture that stands alone, and where a block would be too far from its beginning (16 bits)
    let mut clusters: Vec<(i64, Vec<usize>, u64)> = vec![];
    for i in order {
        let b = &blocks[i];
        let new = clusters.last().is_none_or(|c| b.track == video && b.key && (b.ticks - c.0 >= 500 || c.2 > 1 << 20) || (b.ticks - c.0).abs() > 30_000 || c.2 > 32 << 20 || !tracks.get(b.track).is_some_and(|t| t.kind == Kind::Video) && b.ticks - c.0 > 5_000);
        if new {
            clusters.push((b.ticks.max(0), vec![], 0));
        }
        let c = clusters.last_mut().context("the tables of the movie do not agree")?;
        c.1.push(i);
        c.2 += b.size as u64;
    }
    let body = |b: &Block, at: i64| -> Vec<u8> {
        let mut o = vec![0x80 | (b.track as u8 + 1)];
        o.extend(((b.ticks - at) as i16).to_be_bytes());
        o.push(if b.key && b.pad == 0 && b.cue.is_none() { 0x80 } else { 0 });
        o
    };
    // (what stands in front of the bytes of a block)
    let front = |b: &Block, at: i64| -> Vec<u8> {
        let head = body(b, at);
        let n = head.len() as u64 + b.size as u64;
        if b.pad == 0 && b.cue.is_none() {
            return [id_bytes(0xa3), size_bytes(n), head].concat();
        }
        // a group: its block, how long it is seen, what of it is not heard
        let block = [id_bytes(0xa1), size_bytes(n), head].concat();
        let tail = behind(b);
        [id_bytes(0xa0), size_bytes(block.len() as u64 + b.size as u64 + tail.len() as u64), block].concat()
    };
    let stamp = |c: &(i64, Vec<usize>, u64)| uint(0xe7, c.0 as u64);
    let length = |c: &(i64, Vec<usize>, u64)| -> u64 { stamp(c).len() as u64 + c.1.iter().map(|i| front(&blocks[*i], c.0).len() as u64 + blocks[*i].size as u64 + behind(&blocks[*i]).len() as u64).sum::<u64>() };
    let sizes: Vec<u64> = clusters.iter().map(length).collect();
    // what stands in front of all of it
    let mut info = [uint(0x2ad7b1, TICK as u64), float(0x4489, end as f64 / TICK as f64), text(0x4d80, "Pounce"), text(0x5741, &format!("Pounce {}", env!("CARGO_PKG_VERSION")))].concat();
    if let Some(t) = s.metadata.iter().find(|m| m.0 == "title") {
        info.extend(text(0x7ba9, &t.1));
    }
    let info = el(id::INFO, info);
    let list = el(id::TRACKS, entries.concat());
    let chapters = if s.chapters.is_empty() { vec![] } else { chapters(s) };
    let mut words: Vec<(String, String)> = s.metadata.iter().filter(|m| m.0 != "title").map(|m| (m.0.rsplit('.').next().unwrap_or(&m.0).to_uppercase(), m.1.clone())).collect();
    if let Some(t) = s.start_timecode {
        words.push(("TIMECODE".into(), s.rate.timecode(t, s.drop_frame)));
    }
    let tags = match words.is_empty() {
        true => vec![],
        false => el(id::TAGS, el(0x7373, [el(0x63c0, uint(0x68ca, 50)), words.iter().flat_map(|w| el(0x67c8, [text(0x45a3, &w.0), text(0x4487, &w.1)].concat())).collect()].concat())),
    };
    let marks: Vec<(usize, i64)> = clusters.iter().enumerate().filter_map(|(k, c)| c.1.iter().map(|i| &blocks[*i]).find(|b| b.track == video && b.key).map(|b| (k, b.ticks))).collect();
    let cue_list = |at: &[u64]| -> Vec<u8> {
        el(id::CUES, marks.iter().flat_map(|(k, t)| el(0xbb, [uint(0xb3, *t as u64), el(0xb7, [uint(0xf7, video as u64 + 1), wide(0xf1, at.get(*k).copied().unwrap_or(0))].concat())].concat())).collect::<Vec<u8>>())
    };
    let seek = |at: &[(u32, u64)]| el(id::SEEK_HEAD, at.iter().flat_map(|(i, p)| el(0x4dbb, [el(0x53ab, id_bytes(*i)), wide(0x53ac, *p)].concat())).collect::<Vec<u8>>());
    let parts: Vec<(u32, usize)> = [(id::INFO, info.len()), (id::TRACKS, list.len()), (id::CHAPTERS, chapters.len()), (id::TAGS, tags.len()), (id::CUES, cue_list(&[]).len())].into_iter().filter(|p| p.1 > 0).collect();
    let mut at = seek(&parts.iter().map(|p| (p.0, 0)).collect::<Vec<_>>()).len() as u64;
    let places: Vec<(u32, u64)> = parts
        .iter()
        .map(|p| {
            let here = at;
            at += p.1 as u64;
            (p.0, here)
        })
        .collect();
    let starts: Vec<u64> = sizes
        .iter()
        .map(|n| {
            let here = at;
            at += (id_bytes(id::CLUSTER).len() + size_bytes(*n).len()) as u64 + n;
            here
        })
        .collect();
    let kind = if webm { "webm" } else { "matroska" };
    let head = el(0x1a45_dfa3, [uint(0x4286, 1), uint(0x42f7, 1), uint(0x42f2, 4), uint(0x42f3, 8), text(0x4282, kind), uint(0x4287, 4), uint(0x4285, 2)].concat());
    let mut w = std::io::BufWriter::with_capacity(4 << 20, &mut out);
    w.write_all(&head)?;
    w.write_all(&id_bytes(id::SEGMENT))?;
    w.write_all(&(at | 1 << 56).to_be_bytes())?;
    for part in [seek(&places), info, list, chapters, tags, cue_list(&starts)] {
        w.write_all(&part)?;
    }
    for (c, n) in clusters.iter().zip(&sizes) {
        w.write_all(&id_bytes(id::CLUSTER))?;
        w.write_all(&size_bytes(*n))?;
        w.write_all(&stamp(c))?;
        for i in &c.1 {
            let b = &blocks[*i];
            w.write_all(&front(b, c.0))?;
            match b.cue {
                Some((_, k)) => w.write_all(s.subtitles[cues[k].0].cues[cues[k].1].2.as_bytes())?,
                None => {
                    let t = tracks[b.track];
                    let d = movie.read_sample(t, &t.samples[b.sample])?;
                    ensure!(d.len() == b.size as usize, "the tables of the movie do not agree");
                    w.write_all(&d)?
                }
            }
            w.write_all(&behind(b))?;
        }
    }
    w.flush()?;
    drop(w);
    let p = out.commit()?;
    Ok((std::fs::metadata(&p)?.len(), p))
}
/// What stands behind the bytes of a block in its group: how long it is seen, what of it is not heard.
fn behind(b: &Block) -> Vec<u8> {
    let mut o = vec![];
    if let Some((len, _)) = b.cue {
        o.extend(uint(0x9b, len as u64));
    }
    if b.pad > 0 {
        o.extend(el(0x75a2, &b.pad.to_be_bytes()[..]));
    }
    o
}
fn chapters(s: &WriterSettings) -> Vec<u8> {
    let atoms: Vec<u8> = s
        .chapters
        .iter()
        .enumerate()
        .flat_map(|(i, (at, title))| el(0xb6, [uint(0x73c4, i as u64 + 1), uint(0x91, at.to_scale(1_000_000_000).max(0) as u64), el(0x80, [text(0x85, title), text(0x437c, "und")].concat())].concat()))
        .collect();
    el(id::CHAPTERS, el(0x45b9, [uint(0x45bc, 1), atoms].concat()))
}

// ------------------------------------------------------------------ HLS
/// Seconds that a segment should have at the least.
const SEGMENT: f64 = 6.0;
fn hls(part: &Path, movie: &Container, mut out: Output, s: &WriterSettings) -> Result<(u64, PathBuf)> {
    let tracks: Vec<&Track> = movie.tracks.iter().filter(|t| matches!(t.kind, Kind::Video | Kind::Audio) && !t.samples.is_empty()).collect();
    let video = *tracks.iter().find(|t| t.kind == Kind::Video).context("no picture")?;
    let moov = moov(part)?;
    // pictures that stand alone, about every six seconds: frames of the movie are of one length
    let unit = s.rate.den as i64 * video.timescale / s.rate.num as i64;
    ensure!(unit > 0, "the tables of the movie do not agree");
    let n = video.samples.len();
    let mut cuts = vec![0usize];
    for (i, x) in video.samples.iter().enumerate().skip(1) {
        let from = video.samples[cuts[cuts.len() - 1]].pts;
        if x.sync && Time::from_scale(x.pts - from, video.timescale).secs() >= SEGMENT - 1e-9 {
            cuts.push(i);
        }
    }
    let total = n as i64;
    let name = {
        let stem = out.path().file_stem().context("no file name")?.to_string_lossy().into_owned();
        format!("{stem}.hls")
    };
    let dir = out.path().with_file_name(&name);
    // (what is there of an earlier one is replaced only where its list is, and is that list: the segments of one that has another name by now stay)
    let earlier = |list: &Path| -> Option<PathBuf> {
        let n = listed(list)?;
        // its own one, perhaps with a number
        let rest = n.strip_prefix(name.strip_suffix(".hls")?)?.strip_suffix(".hls")?;
        let own = rest.is_empty() || rest.strip_prefix(' ').is_some_and(|k| !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit()));
        let d = list.with_file_name(&n);
        (own && std::fs::symlink_metadata(&d).is_ok_and(|m| m.is_dir()) && d.join("init.mp4").is_file() && d.join("playlist.m3u8").is_file()).then_some(d)
    };
    // made beside it, and put in its place when all of it is there
    let mut aside = out.temporary().as_os_str().to_owned();
    aside.push(".hls");
    let made = Folder(aside.into());
    pn_base::ground::folder(&made.0)?;
    let write = |f: &str, d: &[u8]| -> Result<u64> {
        pn_base::write_output(&made.0.join(f), d, pn_base::Taken::Replace)?;
        Ok(d.len() as u64)
    };
    let mut all = write("init.mp4", &init(&moov, &tracks)?)?;
    let mut list = String::new();
    let (mut longest, mut peak, mut shown) = (0f64, 0f64, 0i64);
    // each track goes on from where it was; sound goes to the segment in which it begins
    let mut next: Vec<usize> = vec![0; tracks.len()];
    let secs = |f: i64| f as f64 * s.rate.den as f64 / s.rate.num as f64;
    for k in 0..cuts.len() {
        let end = cuts.get(k + 1).copied().unwrap_or(n);
        let frames = (end - cuts[k]) as i64;
        let until = Time::from_scale(video.samples.get(end).map_or(i64::MAX / 4, |x| x.pts), video.timescale);
        let mut trafs = vec![];
        for (i, t) in tracks.iter().enumerate() {
            let from = next[i];
            let to = if t.kind == Kind::Video { end } else if k + 1 == cuts.len() { t.samples.len() } else { from + t.samples[from..].iter().take_while(|x| t.start + Time::from_scale(x.pts, t.timescale) < until).count() };
            next[i] = to;
            trafs.push((i, from, to));
        }
        let d = segment(movie, &tracks, &trafs, k as u32 + 1)?;
        // (times add up to the movie's: each is the difference of two ends)
        let len = (secs(shown + frames) * 1e6).round() / 1e6 - (secs(shown) * 1e6).round() / 1e6;
        shown += frames;
        longest = longest.max(len);
        peak = peak.max(d.len() as f64 * 8.0 / len.max(1e-6));
        list += &format!("#EXTINF:{len:.6},\nsegment{:05}.m4s\n", k + 1);
        all += write(&format!("segment{:05}.m4s", k + 1), &d)?;
    }
    ensure!(shown == total, "the tables of the movie do not agree");
    let playlist = format!("#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:{}\n#EXT-X-MEDIA-SEQUENCE:0\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-INDEPENDENT-SEGMENTS\n#EXT-X-MAP:URI=\"init.mp4\"\n{list}#EXT-X-ENDLIST\n", longest.round().max(1.0) as u64);
    all += write("playlist.m3u8", playlist.as_bytes())?;
    // the playlist of playlists
    let v = video.video.clone().unwrap_or_default();
    let codecs: Vec<String> = tracks.iter().map(|t| rfc6381(t)).collect::<Result<_>>()?;
    let range = match s.transfer {
        16 => "PQ",
        18 => "HLG",
        _ => "SDR",
    };
    let folder = |dir: &Path| -> String { dir.file_name().unwrap_or_default().to_string_lossy().bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect() };
    let master = |dir: &Path| format!(
        "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-INDEPENDENT-SEGMENTS\n#EXT-X-STREAM-INF:BANDWIDTH={},AVERAGE-BANDWIDTH={},CODECS=\"{}\",RESOLUTION={}x{},FRAME-RATE={:.3},VIDEO-RANGE={range}\n{}/playlist.m3u8\n",
        peak.ceil() as u64,
        (all as f64 * 8.0 / secs(total).max(1e-6)).ceil() as u64,
        codecs.join(","),
        v.coded_w,
        v.coded_h,
        s.rate.fps(),
        folder(dir)
    );
    // an earlier one, whose list is the one that may be replaced: new segments for old ones in its folder, and the old ones go when its list is the new one
    let there = Seen::of(out.path()).filter(|t| s.replace && s.only.is_none_or(|o| o == Some(*t)));
    if let Some((there, old)) = there.zip(earlier(out.path())) {
        let to = out.path().to_path_buf();
        if let Ok(turn) = Turn::of(&old, &made.0) {
            let text = master(&old);
            out.write_all(text.as_bytes())?;
            match out.commit_over(there) {
                Ok(true) => {
                    turn.keep();
                    return Ok((all + text.len() as u64, to));
                }
                Ok(false) => {}
                Err(e) => logw!("media", "{e:#}"),
            }
            // (its list is another one by now, or may not be changed: what it plays is in its place again, and this one gets names of its own)
            drop(turn);
            out = Output::create(&to, pn_base::Taken::Number)?;
        }
    }
    let mut k = 1;
    let mut to = dir.clone();
    while let Err(e) = sys::rename_new(&made.0, &to) {
        ensure!(e.kind() == std::io::ErrorKind::AlreadyExists && k < 10_000, "cannot make {}: {e}", to.display());
        k += 1;
        to = dir.with_file_name(format!("{} {k}.hls", dir.file_stem().unwrap_or_default().to_string_lossy()));
    }
    let placed = Folder(to);
    let text = master(&placed.0);
    out.write_all(text.as_bytes())?;
    let at = out.commit()?;
    std::mem::forget(placed);
    Ok((all + text.len() as u64, at))
}
/// The files of a new film in the folder of an earlier one, whose own ones lie aside until it is sure that they may go. Dropped before that, everything is where
/// it was.
struct Turn {
    dir: PathBuf,
    new: PathBuf,
    aside: PathBuf,
    out: Vec<std::ffi::OsString>,
    came: Vec<std::ffi::OsString>,
}
impl Turn {
    fn of(dir: &Path, new: &Path) -> Result<Turn> {
        let mut aside = new.as_os_str().to_owned();
        aside.push(".old");
        std::fs::create_dir(&aside)?;
        let mut t = Turn { dir: dir.into(), new: new.into(), aside: aside.into(), out: vec![], came: vec![] };
        for f in Folder::files(dir)? {
            sys::rename_new(&dir.join(&f), &t.aside.join(&f))?;
            t.out.push(f)
        }
        for f in Folder::files(new)? {
            // (over nothing that somebody put there)
            sys::rename_new(&new.join(&f), &dir.join(&f))?;
            t.came.push(f)
        }
        Ok(t)
    }
    fn keep(mut self) {
        for f in self.out.drain(..) {
            let _ = std::fs::remove_file(self.aside.join(f));
        }
        self.came.clear()
    }
}
impl Drop for Turn {
    fn drop(&mut self) {
        for (v, from, to) in [(&self.came, &self.dir, &self.new), (&self.out, &self.aside, &self.dir)] {
            for f in v {
                if let Err(e) = sys::rename_new(&from.join(f), &to.join(f)) {
                    logw!("media", "{}: {e}", from.join(f).display())
                }
            }
        }
        // (only when nothing is left in it)
        let _ = std::fs::remove_dir(&self.aside);
    }
}
/// The folder of segments that a list of Pounce's plays.
fn listed(list: &Path) -> Option<String> {
    std::fs::symlink_metadata(list).ok().filter(|m| m.is_file())?;
    let t = String::from_utf8(pn_base::bounded::head(list, 1 << 16).ok()?).ok()?;
    let first = t.lines().find(|l| !l.is_empty() && !l.starts_with('#'))?;
    let mut parts = first.split('/');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(d), Some("playlist.m3u8"), None) => plain(d).ok(),
        _ => None,
    }
}
/// The name of a file beside a list, as the list writes it; no other one.
fn plain(n: &str) -> Result<String> {
    let b = n.as_bytes();
    let (mut o, mut i) = (vec![], 0);
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| n.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        o.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    let n = String::from_utf8(o)?;
    ensure!(!n.is_empty() && !n.contains(['/', '\0']) && n != "..", "{n} does not lie beside its playlist");
    Ok(n)
}
/// A folder of segments that is gone when it is not put in its place.
struct Folder(PathBuf);
impl Folder {
    /// "segment00012.m4s"
    fn segment(f: &str) -> bool {
        f.strip_prefix("segment").and_then(|f| f.strip_suffix(".m4s")).is_some_and(|n| n.len() >= 5 && n.bytes().all(|b| b.is_ascii_digit()))
    }
    /// What Pounce writes into one, and nothing else: of the segments those that its list names.
    fn files(d: &Path) -> Result<Vec<std::ffi::OsString>> {
        let list = pn_base::bounded::text(&d.join("playlist.m3u8"), 1 << 24).unwrap_or_default();
        let named: Vec<&str> = list.lines().filter(|l| Folder::segment(l)).chain(["init.mp4", "playlist.m3u8"]).collect();
        Ok(named.into_iter().filter(|f| std::fs::symlink_metadata(d.join(f)).is_ok_and(|m| m.is_file())).map(Into::into).collect())
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        for e in std::fs::read_dir(&self.0).into_iter().flatten().flatten() {
            // (it was made here; whatever somebody else put there stays, and the folder with it)
            if e.file_name().to_str().is_some_and(|f| f == "init.mp4" || f == "playlist.m3u8" || Folder::segment(f)) {
                let _ = std::fs::remove_file(e.path());
            }
        }
        let _ = std::fs::remove_dir(&self.0);
    }
}
/// The movie that an HLS of Pounce's is: its header and its segments in one file of the cache, which is gone with this.
pub struct Whole(Part);
impl Whole {
    pub fn path(&self) -> &Path {
        &self.0.0
    }
    pub fn of(list: &Path) -> Result<Whole> {
        use std::io::Write as _;
        let read = |p: &Path| -> Result<String> {
            let t = pn_base::bounded::text(p, 1 << 24).with_context(|| format!("cannot open {}", p.display()))?;
            ensure!(t.starts_with("#EXTM3U"), "{} is no playlist", p.display());
            Ok(t)
        };
        let master = read(list)?;
        let first = master.lines().find(|l| !l.is_empty() && !l.starts_with('#')).context("the list of lists is empty")?;
        let (folder, name) = first.split_once('/').context("the list of lists names no folder")?;
        let dir = list.with_file_name(plain(folder)?);
        let t = read(&dir.join(plain(name)?))?;
        let map = t.lines().find_map(|l| l.strip_prefix("#EXT-X-MAP:URI=\"")?.split('"').next()).context("the list names no header")?;
        let cache = pn_base::cache_dir().join("hls");
        std::fs::create_dir_all(&cache)?;
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let w = Whole(Part(cache.join(format!("{}-{}.mp4", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)))));
        let mut to = std::fs::File::create(w.path())?;
        for n in std::iter::once(map).chain(t.lines().filter(|l| !l.is_empty() && !l.starts_with('#'))) {
            let p = dir.join(plain(n)?);
            std::io::copy(&mut pn_base::bounded::open(&p).with_context(|| format!("cannot open {}", p.display()))?.0, &mut to)?;
        }
        to.flush()?;
        Ok(w)
    }
}
/// The boxes of a movie's header.
fn moov(part: &Path) -> Result<Vec<u8>> {
    let r = pn_demux::Reader::open(part)?;
    let mut at = 0;
    while at + 8 <= r.len {
        let h = r.read_vec(at, 16.min((r.len - at) as usize))?;
        let be = |i: usize| u32::from_be_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]) as u64;
        let n = match be(0) {
            1 if h.len() == 16 => be(8) << 32 | be(12),
            n => n,
        };
        ensure!(n >= 8, "the tables of the movie do not agree");
        if &h[4..8] == b"moov" {
            ensure!(n < 1 << 30, "a movie header that is too large");
            return Ok(r.read_vec(at, n as usize)?);
        }
        at += n;
    }
    bail!("the tables of the movie do not agree")
}
/// Boxes inside of one: type, and the whole of it.
fn boxes(d: &[u8]) -> Vec<([u8; 4], &[u8])> {
    let (mut at, mut o) = (0, vec![]);
    while let Some(h) = d.get(at..at + 8) {
        let n = u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as usize;
        let Some(b) = d.get(at..at + n).filter(|_| n >= 8) else { break };
        o.push(([h[4], h[5], h[6], h[7]], b));
        at += n;
    }
    o
}
fn inside<'a>(b: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
    path.iter().try_fold(b, |b, k| boxes(&b[8..]).into_iter().find(|x| x.0 == **k).map(|x| x.1))
}
/// The header of all segments (ISO/IEC 14496-12, 8.8): the tracks without samples.
fn init(moov: &[u8], tracks: &[&Track]) -> Result<Vec<u8>> {
    let mut o = vec![];
    let mut trex = vec![];
    for (k, b) in boxes(&moov[8..]) {
        match &k {
            b"mvhd" => o.extend(mvhd(b)),
            b"trak" => {
                let head = inside(b, &[b"tkhd"]).context("the tables of the movie do not agree")?;
                let id = u32::from_be_bytes(head.get(if head[8] == 1 { 28..32 } else { 20..24 }).and_then(|x| x.try_into().ok()).context("the tables of the movie do not agree")?);
                if !tracks.iter().any(|t| t.id == id) {
                    continue;
                }
                o.extend(trak(b)?);
                trex.extend(full(b"trex", 0, 0, Out::default().u32(id).u32(1).u32(0).u32(0).u32(0).0));
            }
            _ => {}
        }
    }
    o.extend(bx(b"mvex", trex));
    Ok([bx(b"ftyp", Out::default().raw(b"iso6").u32(0).raw(b"iso6cmfcmp41").0), bx(b"moov", o)].concat())
}
/// (how long it is is not known in front of segments)
fn mvhd(b: &[u8]) -> Vec<u8> {
    let mut b = b.to_vec();
    let r = if b[8] == 1 { 32..40 } else { 24..28 };
    if let Some(x) = b.get_mut(r) {
        x.fill(0)
    }
    b
}
fn trak(b: &[u8]) -> Result<Vec<u8>> {
    let mut o = vec![];
    for (k, x) in boxes(&b[8..]) {
        match &k {
            b"tkhd" => {
                let mut x = x.to_vec();
                let r = if x[8] == 1 { 36..44 } else { 28..32 };
                if let Some(x) = x.get_mut(r) {
                    x.fill(0)
                }
                o.extend(x)
            }
            // where the sound begins: the same place, of no length
            b"edts" => {
                let e = inside(x, &[b"elst"]).context("the tables of the movie do not agree")?;
                let wide = e[8] == 1;
                let n = u32::from_be_bytes([e[12], e[13], e[14], e[15]]) as usize;
                let one = if wide { 20 } else { 12 };
                let last = e.get(16 + (n.max(1) - 1) * one..).context("the tables of the movie do not agree")?;
                let at = if wide { i64::from_be_bytes(last.get(8..16).and_then(|x| x.try_into().ok()).context("the tables of the movie do not agree")?) } else { i32::from_be_bytes(last.get(4..8).and_then(|x| x.try_into().ok()).context("the tables of the movie do not agree")?) as i64 };
                // (pictures begin at 0 in their segments)
                if inside(b, &[b"mdia", b"minf", b"smhd"]).is_some() && at > 0 {
                    o.extend(bx(b"edts", full(b"elst", 0, 0, Out::default().u32(1).u32(0).u32(at as u32).u32(0x10000).0)));
                }
            }
            b"mdia" => {
                let mut m = vec![];
                for (k, x) in boxes(&x[8..]) {
                    match &k {
                        b"mdhd" => {
                            let mut x = x.to_vec();
                            let r = if x[8] == 1 { 32..40 } else { 24..28 };
                            if let Some(x) = x.get_mut(r) {
                                x.fill(0)
                            }
                            m.extend(x)
                        }
                        b"minf" => {
                            let mut i = vec![];
                            for (k, x) in boxes(&x[8..]) {
                                if &k == b"stbl" {
                                    let entry = inside(x, &[b"stsd"]).context("the tables of the movie do not agree")?;
                                    let empty = |k: &[u8; 4], n: usize| full(k, 0, 0, vec![0; n]);
                                    // (that what a decoder of AAC is late is said, and not to be guessed beside: AVFoundation takes it away twice otherwise)
                                    let roll = inside(x, &[b"sgpd"]).map(<[u8]>::to_vec).unwrap_or_default();
                                    i.extend(bx(b"stbl", [entry.to_vec(), empty(b"stts", 4), empty(b"stsc", 4), empty(b"stsz", 8), empty(b"stco", 4), roll].concat()));
                                } else {
                                    i.extend(x)
                                }
                            }
                            m.extend(bx(b"minf", i))
                        }
                        _ => m.extend(x),
                    }
                }
                o.extend(bx(b"mdia", m))
            }
            _ => {}
        }
    }
    Ok(bx(b"trak", o))
}
/// A segment: of each track the samples `from` to `to`.
fn segment(movie: &Container, tracks: &[&Track], parts: &[(usize, usize, usize)], number: u32) -> Result<Vec<u8>> {
    let parts: Vec<&(usize, usize, usize)> = parts.iter().filter(|p| p.2 > p.1).collect();
    let make = |offsets: &[u32]| -> Vec<u8> {
        let mut moof = full(b"mfhd", 0, 0, number.to_be_bytes());
        for ((i, from, to), at) in parts.iter().zip(offsets) {
            let t = tracks[*i];
            let v = &t.samples[*from..*to];
            // decode times as the movie's own: sorted presentation times
            let pts: Vec<i64> = t.samples.iter().map(|x| x.pts).collect();
            let (dts, _) = mux::decode_times(&pts);
            let base = dts[*from] - dts[0];
            let zero = pts.iter().min().copied().unwrap_or(0);
            let tfhd = full(b"tfhd", 0, 0x2_0000, t.id.to_be_bytes());
            let tfdt = full(b"tfdt", 1, 0, (base as u64).to_be_bytes());
            // (data offset, and of each sample: duration, size, flags, and how far it is shown from where it is decoded)
            let mut o = Out::default().u32(v.len() as u32).u32(*at);
            for (k, x) in v.iter().enumerate() {
                let d = dts.get(from + k + 1).map_or(x.dur as i64, |n| n - dts[from + k]);
                let shown = (x.pts - zero) - (dts[from + k] - dts[0]);
                o = o.u32(d.max(0) as u32).u32(x.size).u32(if x.sync || t.kind == Kind::Audio { 0x0200_0000 } else { 0x0101_0000 }).u32(shown as i32 as u32);
            }
            let roll = if t.codec == "aac" { full(b"sbgp", 0, 0, Out::default().raw(b"roll").u32(1).u32(v.len() as u32).u32(1).0) } else { vec![] };
            moof.extend(bx(b"traf", [tfhd, tfdt, full(b"trun", 1, 0xf01, o.0), roll].concat()));
        }
        bx(b"moof", moof)
    };
    let mut offsets = vec![0u32; parts.len()];
    let head = make(&offsets).len() as u32 + 8;
    let mut data: Vec<u8> = vec![];
    let mut at = VecDeque::new();
    for (i, from, to) in &parts {
        at.push_back(data.len() as u32);
        for x in &tracks[*i].samples[*from..*to] {
            data.extend(movie.read_sample(tracks[*i], x)?);
        }
        ensure!(data.len() < u32::MAX as usize - 8, "a segment that is too large; choose a smaller keyframe interval");
    }
    for (o, a) in offsets.iter_mut().zip(at) {
        *o = head + a;
    }
    let styp = bx(b"styp", Out::default().raw(b"msdh").u32(0).raw(b"msdhmsix").0);
    let moof = make(&offsets);
    Ok([styp, moof, bx(b"mdat", data)].concat())
}
/// What a codec is called in a playlist (RFC 6381; for HEVC ISO/IEC 14496-15 annex E, for AV1 its ISO binding, 5).
fn rfc6381(t: &Track) -> Result<String> {
    Ok(match t.codec.as_str() {
        "h264" => {
            let c = t.atom("avcC").filter(|c| c.len() > 4).context("the tables of the movie do not agree")?;
            format!("avc1.{:02X}{:02X}{:02X}", c[1], c[2], c[3])
        }
        "hevc" => {
            let c = t.atom("hvcC").filter(|c| c.len() > 12).context("the tables of the movie do not agree")?;
            let space = ["", "A", "B", "C"][(c[1] >> 6) as usize];
            let compat = u32::from_be_bytes([c[2], c[3], c[4], c[5]]).reverse_bits();
            let tier = if c[1] >> 5 & 1 == 1 { "H" } else { "L" };
            let mut limits: Vec<String> = c[6..12].iter().map(|b| format!("{b:X}")).collect();
            while limits.last().is_some_and(|l| l == "0") {
                limits.pop();
            }
            let rest: String = limits.iter().map(|l| format!(".{l}")).collect();
            format!("hvc1.{space}{}.{compat:X}.{tier}{}{rest}", c[1] & 31, c[12])
        }
        "av1" => {
            let c = t.atom("av1C").filter(|c| c.len() >= 4).context("the tables of the movie do not agree")?;
            let bits = if c[2] >> 5 & 1 == 1 { 12 } else if c[2] >> 6 & 1 == 1 { 10 } else { 8 };
            format!("av01.{}.{:02}{}.{bits:02}", c[1] >> 5, c[1] & 31, if c[2] >> 7 == 1 { "H" } else { "M" })
        }
        "aac" => "mp4a.40.2".into(),
        c => bail!("{c} is not put into HLS"),
    })
}
