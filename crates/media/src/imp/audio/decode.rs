//! Sequential audio decoding on the media clock: PCM directly, compressed packets through AudioConverter, whole files through ExtAudioFile.
//!
//! Every source yields one continuous stream of interleaved f32 whose frame 0 is media time 0: priming before it is dropped, gaps and late
//! starts become silence, so audio lines up with the picture to the sample.
use crate::imp::cf::{os_err, url};
use crate::imp::source::{self, Opened};
use crate::imp::track::{File, FileId};
use crate::imp::write::audio_enc::{check, float_format, layout_tag, set};
use crate::{Fault, MediaError};
use objc2_audio_toolbox::*;
use objc2_core_audio_types::*;
use pn_base::*;
use pn_demux::{AudioDesc, Container, Kind, Sample, Track};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;

pub trait Source: Send {
    fn rate(&self) -> u32;
    fn channels(&self) -> u32;
    /// Total frames at `rate`, counted from media time 0.
    fn frames(&self) -> i64;
    /// Appends the next interleaved frames; false at the end. What cannot be read is an error, what cannot be decoded is silent (see `damage`).
    fn next(&mut self, out: &mut Vec<f32>) -> Result<bool>;
    /// Ranges of frames whose data could not be decoded.
    fn damage(&self) -> &[(i64, i64)];
}
pub fn file(path: &Path) -> Result<Box<dyn Source>> {
    Ok(Box::new(FileSource::open(path)?))
}
pub fn open(path: &Path, stream: u32) -> Result<Box<dyn Source>> {
    match source::open(path) {
        Ok(Opened { c, data }) => {
            let t = c.nth(Kind::Audio, stream).with_context(|| format!("{} has no audio stream {stream}", path.display()))?.clone();
            if let Some(why) = crate::unheard_of(&t.codec) {
                return Err(MediaError::new(Fault::Decoder, why).into());
            }
            if t.samples.is_empty() {
                let elementary = if c.format == "avi" { source::elementary(path, stream)? } else { path.into() };
                return Ok(match mpeg(&elementary) {
                    Some(s) => Box::new(s?),
                    None => Box::new(FileSource::open(&elementary)?),
                });
            }
            Ok(Box::new(TrackSource::open(&data, c, t)?))
        }
        // MP3, AMR and other plain audio files the demuxer does not know
        Err(e) if stream == 0 => FileSource::open(path).map(|s| Box::new(s) as Box<dyn Source>).map_err(|_| e),
        Err(e) => Err(e),
    }
}

/// A file of MP3: frame by frame, since the system knows nothing of what is said of its ends where it is mono or of less than 32 kHz.
fn mpeg(path: &Path) -> Option<Result<TrackSource>> {
    let c = pn_demux::open(path).ok()?;
    let w = pn_demux::mpa_frames(&c)?;
    let t = c.nth(Kind::Audio, 0)?.clone();
    Some(TrackSource::open(&[path.into()], c, t).map(|s| TrackSource { grow: Some(w), ..s }))
}

// ------------------------------------------------------------------ PCM
#[derive(Copy, Clone, Debug, PartialEq)]
enum Pcm {
    U8,
    I16,
    I24,
    I32,
    /// Low-aligned integer of n bits in 4 bytes.
    Low(u32),
    F32,
    F64,
    MuLaw,
    ALaw,
    /// Words of AES3 as IMX has them (ST 331): the channel in the four lowest bits, 24 of sound, four that say what they are.
    Aes3,
}
#[derive(Copy, Clone, Debug)]
struct PcmFormat {
    kind: Pcm,
    be: bool,
    bytes: usize,
    frame: usize,
    channels: usize,
}
fn pcm_format(codec: &str, a: &AudioDesc) -> Option<PcmFormat> {
    let ch = a.channels.max(1) as usize;
    let frame = a.bytes_per_frame as usize;
    let bytes = frame / ch;
    let kind = match codec {
        "mulaw" => Pcm::MuLaw,
        "alaw" => Pcm::ALaw,
        "aes3_d10" => return (frame >= 4 * ch).then_some(PcmFormat { kind: Pcm::Aes3, be: false, bytes: 4, frame, channels: ch }),
        "pcm" => match (a.float, bytes, a.bits) {
            (true, 4, _) => Pcm::F32,
            (true, 8, _) => Pcm::F64,
            (false, 1, _) if a.signed => return Some(PcmFormat { kind: Pcm::Low(8), be: false, bytes: 1, frame, channels: ch }),
            (false, 1, _) => Pcm::U8,
            (false, 2, _) => Pcm::I16,
            (false, 3, _) => Pcm::I24,
            (false, 4, 1..=31) => Pcm::Low(a.bits),
            (false, 4, _) => Pcm::I32,
            _ => return None,
        },
        _ => return None,
    };
    (frame >= bytes * ch && bytes > 0).then_some(PcmFormat { kind, be: a.big_endian, bytes, frame, channels: ch })
}
fn mulaw(b: u8) -> f32 {
    let u = !b;
    let t = (((u as i32 & 15) << 3) + 0x84) << (u >> 4 & 7);
    (if u & 0x80 != 0 { 0x84 - t } else { t - 0x84 }) as f32 / 32768.0
}
fn alaw(b: u8) -> f32 {
    let a = b ^ 0x55;
    let seg = a >> 4 & 7;
    let t = (a as i32 & 15) << 4;
    let t = match seg {
        0 => t + 8,
        1 => t + 0x108,
        s => (t + 0x108) << (s - 1),
    };
    (if a & 0x80 != 0 { t } else { -t }) as f32 / 32768.0
}
/// Interleaved bytes to f32. Integers map exactly (value / 2^(bits-1)).
fn unpack(f: PcmFormat, d: &[u8], out: &mut Vec<f32>) {
    out.reserve(d.len() / f.bytes);
    for fr in d.chunks_exact(f.frame) {
        for s in fr[..f.bytes * f.channels].chunks_exact(f.bytes) {
            let i32of = |n: usize| {
                let mut b = [0u8; 4];
                // left-justified
                for k in 0..n {
                    b[4 - n + k] = if f.be { s[n - 1 - k] } else { s[k] }
                }
                i32::from_le_bytes(b)
            };
            out.push(match f.kind {
                Pcm::U8 => (s[0] as f32 - 128.0) / 128.0,
                Pcm::I16 => (if f.be { i16::from_be_bytes([s[0], s[1]]) } else { i16::from_le_bytes([s[0], s[1]]) }) as f32 / 32768.0,
                Pcm::I24 => (i32of(3) >> 8) as f32 / 8_388_608.0,
                Pcm::I32 => (i32of(4) as f64 / 2_147_483_648.0) as f32,
                Pcm::Low(8) => s[0] as i8 as f32 / 128.0,
                Pcm::Low(n) => ((i32of(4) << (32 - n)) as f64 / 2_147_483_648.0) as f32,
                Pcm::F32 => {
                    let b = [s[0], s[1], s[2], s[3]];
                    if f.be { f32::from_be_bytes(b) } else { f32::from_le_bytes(b) }
                }
                Pcm::F64 => {
                    let b: [u8; 8] = s[..8].try_into().unwrap_or_default();
                    (if f.be { f64::from_be_bytes(b) } else { f64::from_le_bytes(b) }) as f32
                }
                Pcm::Aes3 => (i32of(4) << 4 >> 8) as f32 / 8_388_608.0,
                Pcm::MuLaw => mulaw(s[0]),
                Pcm::ALaw => alaw(s[0]),
            })
        }
    }
}

// ------------------------------------------------------------------ AudioConverter
struct Converter {
    c: AudioConverterRef,
    channels: usize,
    data: Vec<u8>,
    desc: Vec<AudioStreamPacketDescription>,
    at: usize,
    /// Packets that may be taken now.
    until: usize,
    ending: bool,
    /// Which channel is the n-th, where they do not lie in the order of film.
    order: Option<Vec<usize>>,
}
// SAFETY: an AudioConverter may be used from any single thread at a time.
unsafe impl Send for Converter {}
const PAUSE: i32 = i32::from_be_bytes(*b"wait");
unsafe extern "C-unwind" fn feed(
    _c: AudioConverterRef,
    n: NonNull<u32>,
    list: NonNull<AudioBufferList>,
    d: *mut *mut AudioStreamPacketDescription,
    user: *mut c_void,
) -> i32 {
    // SAFETY: user is the Converter passed to AudioConverterFillComplexBuffer, alive and not otherwise borrowed during the call.
    let me = unsafe { &mut *(user as *mut Converter) };
    let left = me.until.min(me.desc.len()).saturating_sub(me.at);
    // SAFETY: CoreAudio passes valid pointers; packets and descriptions stay valid until the next call.
    unsafe {
        if left == 0 {
            *n.as_ptr() = 0;
            return if me.ending { 0 } else { PAUSE };
        }
        // one packet at a time: after a decode error we know exactly which one was bad
        let l = &mut *list.as_ptr();
        l.mNumberBuffers = 1;
        l.mBuffers[0] =
            AudioBuffer { mNumberChannels: me.channels as u32, mDataByteSize: me.data.len() as u32, mData: me.data.as_mut_ptr().cast() };
        if !d.is_null() {
            *d = me.desc.as_mut_ptr().add(me.at)
        }
        me.at += 1;
        *n.as_ptr() = 1;
    }
    0
}
/// Apple Positional Audio: of a scene of sound (ambisonics).
const APAC: u32 = u32::from_be_bytes(*b"apac");
/// Channels and their layout as the decoder of the system says; of `apac` the container says something else.
pub fn positional(cookie: &[u8]) -> Option<(u32, u32)> {
    let f = richest(cookie, APAC)?;
    Some((f.mASBD.mChannelsPerFrame, f.mChannelLayoutTag))
}
/// (format, cookie to give the decoder) for a compressed track.
fn packet_format(t: &Track, a: &AudioDesc) -> Result<(AudioStreamBasicDescription, Vec<u8>)> {
    let id = match t.codec.as_str() {
        "aac" => kAudioFormatMPEG4AAC,
        "usac" => kAudioFormatMPEGD_USAC,
        "alac" => kAudioFormatAppleLossless,
        "mp3" => kAudioFormatMPEGLayer3,
        "mp2" => kAudioFormatMPEGLayer2,
        "mp1" => kAudioFormatMPEGLayer1,
        "ac3" => kAudioFormatAC3,
        "eac3" => kAudioFormatEnhancedAC3,
        "opus" => kAudioFormatOpus,
        "flac" => kAudioFormatFLAC,
        "ima4" => kAudioFormatAppleIMA4,
        "apac" => APAC,
        "adpcm_ima_wav" | "adpcm_ms" => u32::from_be_bytes(t.fourcc),
        c => {
            let why = crate::unheard_of(c);
            ensure!(why.is_none(), MediaError::new(Fault::Decoder, why.unwrap_or_default()));
            bail!("audio codec '{c}' is not supported")
        }
    };
    let fixed = matches!(t.codec.as_str(), "ima4");
    let mut f = AudioStreamBasicDescription {
        mSampleRate: a.sample_rate,
        mFormatID: id,
        mFormatFlags: 0,
        mBytesPerPacket: if fixed { 34 * a.channels } else { 0 },
        mFramesPerPacket: a.frames_per_packet,
        mBytesPerFrame: 0,
        mChannelsPerFrame: a.channels,
        mBitsPerChannel: 0,
        mReserved: 0,
    };
    let mut cookie = a.cookie.clone();
    match t.codec.as_str() {
        "aac" => {
            cookie = aac_cookie(&a.cookie);
            if let Some(x) = richest_format(&cookie, id) {
                f = x
            }
        }
        "usac" => {
            cookie = aac_cookie(&a.cookie);
            f = richest_format(&cookie, id).context("its configuration is not understood")?
        }
        "apac" => f = richest_format(&cookie, id).context("its configuration is not understood")?,
        "alac" | "flac" => {
            f.mFormatFlags = match a.bits {
                16 => 1,
                20 => 2,
                24 => 3,
                32 => 4,
                _ => 0,
            }
        }
        // only CoreAudio's own cookie means something to its decoder, and only its own files have packets of one length: of others each says its own (RFC 6716, 3.1),
        // and the decoder refuses what is not as long as it was told, or keeps silent
        "opus" if cookie.len() != 28 => (cookie, f.mFramesPerPacket) = (vec![], 0),
        _ => {}
    }
    Ok((f, cookie))
}
/// Opus of more than two channels: a packet is one of each of several streams, of one or two channels, which are decoded each by itself.
struct Surround {
    streams: Vec<Converter>,
    /// Of each channel, in the order of film: its stream and which of that; None: silence.
    from: Vec<Option<(usize, usize)>>,
    out: Vec<Vec<f32>>,
}
impl Surround {
    fn new(head: &[u8], rate: f64) -> Result<Surround> {
        let (ch, family) = (head[9] as usize, head[18]);
        let table = head.get(19..21 + ch).context("Opus of several channels without their places")?;
        let (n, coupled) = (table[0] as usize, table[1] as usize);
        ensure!(matches!(family, 1 | 2 | 255) && ch > 0 && n > 0 && coupled <= n && n + coupled <= 255, "Opus with channels of another kind ({family})");
        let place = |m: u8| match m as usize {
            m if m < 2 * coupled => Some((m / 2, m % 2)),
            m if m < n + coupled => Some((m - coupled, 0)),
            _ => None,
        };
        // (RFC 7845, 5.1.1.2: family 1 has the channels of Vorbis)
        let order = if family == 1 { pn_vorbis::Setup::film_order(ch).to_vec() } else { vec![] };
        let from = (0..ch).map(|i| place(table[2 + order.get(i).copied().unwrap_or(i)])).collect();
        let one = |channels| AudioStreamBasicDescription {
            mSampleRate: rate,
            mFormatID: kAudioFormatOpus,
            mFormatFlags: 0,
            mBytesPerPacket: 0,
            mFramesPerPacket: 0,
            mBytesPerFrame: 0,
            mChannelsPerFrame: channels,
            mBitsPerChannel: 0,
            mReserved: 0,
        };
        let streams = (0..n).map(|k| Converter::new(&one(if k < coupled { 2 } else { 1 }), &[])).collect::<Result<_>>()?;
        Ok(Surround { streams, from, out: vec![vec![]; n] })
    }
    fn reset(&mut self) {
        self.streams.iter_mut().for_each(Converter::reset);
    }
    /// A packet, appended; or what is wrong with it.
    fn decode(&mut self, d: &[u8], frames: u32, x: &mut Vec<f32>) -> std::result::Result<(), String> {
        let parts = opus_streams(d, self.streams.len()).ok_or("a packet makes no sense")?;
        let mut n = None;
        for ((c, p), o) in self.streams.iter_mut().zip(parts).zip(&mut self.out) {
            o.clear();
            let desc = AudioStreamPacketDescription { mStartOffset: 0, mVariableFramesInPacket: frames, mDataByteSize: p.len() as u32 };
            c.load(p, vec![desc]);
            c.pull(o).map_err(os_err)?;
            let k = o.len() / c.channels;
            if *n.get_or_insert(k) != k {
                return Err("its streams are not of one length".into());
            }
        }
        self.weave(n.unwrap_or(0), x);
        Ok(())
    }
    fn weave(&self, frames: usize, x: &mut Vec<f32>) {
        for i in 0..frames {
            for f in &self.from {
                x.push(f.map_or(0.0, |(s, c)| self.out[s][i * self.streams[s].channels + c]));
            }
        }
    }
    /// What the decoders still hold.
    fn end(&mut self, x: &mut Vec<f32>) {
        for (c, o) in self.streams.iter_mut().zip(&mut self.out) {
            o.clear();
            c.end(o);
        }
        let n = self.streams.iter().zip(&self.out).map(|(c, o)| o.len() / c.channels).min().unwrap_or(0);
        self.weave(n, x);
    }
}
/// The packets of its streams that a packet is made of: all but the last are delimited by themselves (RFC 6716, appendix B), which is taken out here.
fn opus_streams(d: &[u8], n: usize) -> Option<Vec<Vec<u8>>> {
    let mut at = 0;
    let mut out = Vec::with_capacity(n);
    for k in 0..n {
        if k + 1 == n {
            out.push(d.get(at..)?.to_vec());
            break;
        }
        let begin = at;
        let byte = |at: &mut usize| {
            let b = *d.get(*at)?;
            *at += 1;
            Some(b as usize)
        };
        // (3.2.1: one byte, or two from 252 on)
        let size = |at: &mut usize| match byte(at)? {
            b if b < 252 => Some(b),
            b => Some(b + 4 * byte(at)?),
        };
        let toc = byte(&mut at)?;
        let (head, frames, rest) = match toc & 3 {
            0 => {
                let n = size(&mut at)?;
                (begin..begin + 1, n, 0)
            }
            1 => {
                let n = size(&mut at)?;
                (begin..begin + 1, n * 2, 0)
            }
            2 => {
                let a = size(&mut at)?;
                let head = begin..at;
                (head, a + size(&mut at)?, 0)
            }
            _ => {
                let count = byte(&mut at)?;
                let (vbr, padded, m) = (count & 0x80 != 0, count & 0x40 != 0, count & 63);
                let mut pad = 0;
                while padded {
                    let b = byte(&mut at)?;
                    pad += if b == 255 { 254 } else { b };
                    if b < 255 {
                        break;
                    }
                }
                let mut sum = 0;
                if vbr {
                    for _ in 1..m {
                        sum += size(&mut at)?;
                    }
                }
                let head = begin..at;
                let last = size(&mut at)?;
                (head, if vbr { sum + last } else { last * m }, pad)
            }
        };
        let body = d.get(at..at.checked_add(frames + rest)?)?;
        out.push([&d[head], body].concat());
        at += body.len();
    }
    Some(out)
}
/// The header of Opus in Ogg (RFC 7845, 5.1), of itself or of the box of MP4 that says the same in the other byte order (`dOps`: Encapsulation of Opus in ISO
/// Base Media File Format 0.6.8, 4.3.2).
pub fn opus_head(c: &[u8]) -> Option<Vec<u8>> {
    if c.starts_with(b"OpusHead") {
        return Some(c.to_vec());
    }
    let mut o = b"OpusHead\x01".to_vec();
    o.push(*c.get(1)?);
    for r in [2..4, 4..8, 8..10] {
        o.extend(c.get(r)?.iter().rev());
    }
    o.extend(c.get(10..)?);
    Some(o)
}
/// How the channels that a decoder of the system gives lie: which of them is the n-th in the order of film. None: they lie so.
fn film_order(c: AudioConverterRef, ch: usize) -> Option<Vec<usize>> {
    let mut n = 0u32;
    // SAFETY: size query of a valid converter.
    if unsafe { AudioConverterGetPropertyInfo(c, kAudioConverterOutputChannelLayout, &mut n, std::ptr::null_mut()) } != 0 || (n as usize) < size_of::<AudioChannelLayout>() {
        return None;
    }
    let bytes = |n: u32| vec![0u64; (n as usize).div_ceil(8) + 4];
    let mut l = bytes(n);
    // SAFETY: a buffer of that size, aligned for the structure.
    if unsafe { AudioConverterGetProperty(c, kAudioConverterOutputChannelLayout, NonNull::from(&mut n), NonNull::new(l.as_mut_ptr().cast())?) } != 0 {
        return None;
    }
    // SAFETY: as long as the structure at least, which is plain data.
    let tag = unsafe { (*l.as_ptr().cast::<AudioChannelLayout>()).mChannelLayoutTag };
    if tag != kAudioChannelLayoutTag_UseChannelDescriptions && tag != kAudioChannelLayoutTag_UseChannelBitmap {
        let spec = (&raw const tag).cast::<c_void>();
        // SAFETY: size query, then a read into a buffer of that size; the tag outlives both calls.
        unsafe {
            if AudioFormatGetPropertyInfo(kAudioFormatProperty_ChannelLayoutForTag, 4, spec, NonNull::from(&mut n)) != 0 || (n as usize) < size_of::<AudioChannelLayout>() {
                return None;
            }
            l = bytes(n);
            if AudioFormatGetProperty(kAudioFormatProperty_ChannelLayoutForTag, 4, spec, &mut n, l.as_mut_ptr().cast()) != 0 {
                return None;
            }
        }
    }
    let layout = l.as_ptr().cast::<AudioChannelLayout>();
    // SAFETY: as above; descriptions are read only as far as the buffer goes.
    let labels: Vec<u32> = unsafe {
        let have = (n as usize).saturating_sub(std::mem::offset_of!(AudioChannelLayout, mChannelDescriptions)) / size_of::<AudioChannelDescription>();
        let first = (&raw const (*layout).mChannelDescriptions).cast::<AudioChannelDescription>();
        (0..((*layout).mNumberChannelDescriptions as usize).min(have)).map(|i| (*first.add(i)).mChannelLabel).collect()
    };
    if labels.len() != ch {
        return None;
    }
    let rank = |l: u32| {
        const ORDER: [&[u32]; 8] = [
            &[kAudioChannelLabel_Left],
            &[kAudioChannelLabel_Right],
            &[kAudioChannelLabel_Center, kAudioChannelLabel_Mono],
            &[kAudioChannelLabel_LFEScreen],
            &[kAudioChannelLabel_LeftSurround, kAudioChannelLabel_LeftSideSurround],
            &[kAudioChannelLabel_RightSurround, kAudioChannelLabel_RightSideSurround],
            &[kAudioChannelLabel_LeftSurroundDirect, kAudioChannelLabel_RearSurroundLeft, kAudioChannelLabel_LeftBackSurround],
            &[kAudioChannelLabel_RightSurroundDirect, kAudioChannelLabel_RearSurroundRight, kAudioChannelLabel_RightBackSurround],
        ];
        ORDER.iter().position(|o| o.contains(&l)).unwrap_or(ORDER.len())
    };
    let mut o: Vec<usize> = (0..ch).collect();
    o.sort_by_key(|i| rank(labels[*i]));
    o.iter().enumerate().any(|(i, k)| i != *k).then_some(o)
}
/// Frames of `ch` channels become frames of those that `order` names; how many samples there are then.
fn reorder(x: &mut [f32], ch: usize, order: &[usize]) -> usize {
    let mut f = [0f32; 64];
    let (ch, n) = (ch.clamp(1, 64), order.len());
    let frames = x.len() / ch;
    for i in 0..frames {
        f[..ch].copy_from_slice(&x[i * ch..][..ch]);
        order.iter().enumerate().for_each(|(k, o)| x[i * n + k] = f[*o]);
    }
    frames * n
}
/// Elementary stream descriptor, whether the container gave the whole `esds` payload, the descriptor, or just the AudioSpecificConfig.
fn aac_cookie(c: &[u8]) -> Vec<u8> {
    if c.first() == Some(&3) {
        return c.to_vec();
    }
    if c.len() > 4 && c[..4] == [0; 4] && c[4] == 3 {
        return c[4..].to_vec();
    }
    if c.is_empty() {
        return vec![];
    }
    let n = c.len() as u8;
    let mut o =
        vec![3, 25u8.saturating_add(n - 2), 0, 0, 0, 4, 17u8.saturating_add(n - 2), 0x40, 0x15, 0, 0x18, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5, n];
    o.extend(c);
    o.extend([6, 1, 2]);
    let total = o.len() as u8 - 2;
    o[1] = total;
    o[6] = 13 + 2 + n;
    o
}
/// The best decodable interpretation of an AAC stream (with SBR/PS when present), straight from CoreAudio.
fn richest_format(cookie: &[u8], id: u32) -> Option<AudioStreamBasicDescription> {
    richest(cookie, id).map(|i| i.mASBD)
}
fn richest(cookie: &[u8], id: u32) -> Option<AudioFormatListItem> {
    if cookie.is_empty() {
        return None;
    }
    let mut f = AudioStreamBasicDescription {
        mSampleRate: 0.,
        mFormatID: id,
        mFormatFlags: 0,
        mBytesPerPacket: 0,
        mFramesPerPacket: 0,
        mBytesPerFrame: 0,
        mChannelsPerFrame: 0,
        mBitsPerChannel: 0,
        mReserved: 0,
    };
    let info =
        AudioFormatInfo { mASBD: f, mMagicCookie: NonNull::new(cookie.as_ptr() as *mut c_void)?, mMagicCookieSize: cookie.len() as u32 };
    let size = std::mem::size_of::<AudioFormatInfo>() as u32;
    let spec = (&raw const info).cast::<c_void>();
    let mut n = 0u32;
    // SAFETY: size query, then a read into a buffer of that size; the cookie outlives both calls.
    unsafe {
        if AudioFormatGetPropertyInfo(kAudioFormatProperty_FormatList, size, spec, NonNull::from(&mut n)) == 0 && n > 0 {
            let count = n as usize / std::mem::size_of::<AudioFormatListItem>();
            let mut items: Vec<std::mem::MaybeUninit<AudioFormatListItem>> = Vec::with_capacity(count.max(1));
            if AudioFormatGetProperty(kAudioFormatProperty_FormatList, size, spec, &mut n, items.as_mut_ptr().cast()) == 0
                && n as usize >= std::mem::size_of::<AudioFormatListItem>()
            {
                items.set_len(1);
                return Some(items[0].assume_init_ref().clone());
            }
        }
        let mut n = std::mem::size_of::<AudioStreamBasicDescription>() as u32;
        (AudioFormatGetProperty(kAudioFormatProperty_FormatInfo, size, spec, &mut n, (&raw mut f).cast()) == 0).then_some(AudioFormatListItem { mASBD: f, mChannelLayoutTag: 0 })
    }
}
impl Converter {
    fn new(input: &AudioStreamBasicDescription, cookie: &[u8]) -> Result<Converter> {
        let ch = input.mChannelsPerFrame.max(1);
        let output = float_format(input.mSampleRate, ch);
        let mut c: AudioConverterRef = std::ptr::null_mut();
        // SAFETY: valid descriptions and out pointer.
        let r = unsafe { AudioConverterNew(NonNull::from(input), NonNull::from(&output), NonNull::from(&mut c)) };
        check(r, "no decoder for this audio")?;
        let mut me = Converter { c, channels: ch as usize, data: vec![], desc: vec![], at: 0, until: 0, ending: false, order: None };
        if !cookie.is_empty() {
            // SAFETY: cookie is valid for its length; formats that need none ignore it.
            let r = unsafe {
                AudioConverterSetProperty(
                    c,
                    kAudioConverterDecompressionMagicCookie,
                    cookie.len() as u32,
                    NonNull::new(cookie.as_ptr() as *mut c_void).unwrap(),
                )
            };
            if r != 0 {
                logd!("media", "audio decoder configuration not accepted: {}", os_err(r))
            }
        }
        // (a scene of sound is handed out as it is)
        if matches!(ch, 3..=5 | 7) && input.mFormatID != APAC {
            me.order = film_order(c, ch as usize);
        } else if ch > 2 && input.mFormatID != APAC {
            // film order, as the mixer expects it
            let l = AudioChannelLayout {
                mChannelLayoutTag: layout_tag(ch),
                mChannelBitmap: AudioChannelBitmap(0),
                mNumberChannelDescriptions: 0,
                mChannelDescriptions: [AudioChannelDescription {
                    mChannelLabel: 0,
                    mChannelFlags: AudioChannelFlags(0),
                    mCoordinates: [0.; 3],
                }],
            };
            set(c, kAudioConverterOutputChannelLayout, &l);
        }
        Ok(me)
    }
    /// Channels of what `pull` gives.
    fn gives(&self) -> usize {
        self.order.as_ref().map_or(self.channels, Vec::len)
    }
    /// The places of its channels (`AudioChannelBitmap`), which come in their order.
    fn places(&mut self, bitmap: u32) {
        let l = AudioChannelLayout {
            mChannelLayoutTag: kAudioChannelLayoutTag_UseChannelBitmap,
            mChannelBitmap: AudioChannelBitmap(bitmap),
            mNumberChannelDescriptions: 0,
            mChannelDescriptions: [AudioChannelDescription { mChannelLabel: 0, mChannelFlags: AudioChannelFlags(0), mCoordinates: [0.; 3] }],
        };
        if set(self.c, kAudioConverterOutputChannelLayout, &l) == 0 {
            self.order = None;
        }
    }
    fn load(&mut self, data: Vec<u8>, desc: Vec<AudioStreamPacketDescription>) {
        (self.data, self.until, self.desc, self.at) = (data, desc.len(), desc, 0)
    }
    /// Decode loaded packets until they are used up (Ok) or one fails (Err; `at` then points past it).
    fn pull(&mut self, out: &mut Vec<f32>) -> std::result::Result<(), i32> {
        const N: usize = 4096;
        loop {
            let from = out.len();
            out.resize(from + N * self.channels, 0.0);
            let mut list = AudioBufferList {
                mNumberBuffers: 1,
                mBuffers: [AudioBuffer {
                    mNumberChannels: self.channels as u32,
                    mDataByteSize: (N * self.channels * 4) as u32,
                    mData: out[from..].as_mut_ptr().cast(),
                }],
            };
            let mut n = N as u32;
            let user = self as *mut Converter as *mut c_void;
            // SAFETY: feed only touches self through user; the output buffer outlives the call.
            let r = unsafe {
                AudioConverterFillComplexBuffer(
                    self.c,
                    Some(feed),
                    user,
                    NonNull::from(&mut n),
                    NonNull::from(&mut list),
                    std::ptr::null_mut(),
                )
            };
            out.truncate(from + n as usize * self.channels);
            if let Some(o) = &self.order {
                let n = reorder(&mut out[from..], self.channels, o);
                out.truncate(from + n);
            }
            if r == PAUSE || (r == 0 && n == 0) {
                return Ok(());
            }
            if r != 0 {
                return Err(r);
            }
        }
    }
    /// What it still holds; then it begins anew.
    fn end(&mut self, x: &mut Vec<f32>) {
        self.load(vec![], vec![]);
        self.ending = true;
        let _ = self.pull(x);
        self.reset();
    }
    fn reset(&mut self) {
        // SAFETY: valid converter.
        unsafe { AudioConverterReset(self.c) };
        self.ending = false
    }
}
impl Drop for Converter {
    fn drop(&mut self) {
        // SAFETY: created by AudioConverterNew, disposed once.
        unsafe { AudioConverterDispose(self.c) };
    }
}

/// What every decoder of MP3 is late; that of the system leaves it out.
const MP3_LATE: i64 = pn_demux::MPEG_LATE;

// ------------------------------------------------------------------ container tracks
enum Codec {
    Pcm(PcmFormat),
    /// Inside of the pictures of DV; the second two channels.
    Dv(bool),
    Packets(Converter),
    Surround(Surround),
    /// Pounce's own.
    Vorbis(Box<pn_vorbis::Decoder>),
}
struct TrackSource {
    c: Container,
    t: Track,
    file: File,
    codec: Codec,
    rate: u32,
    channels: u32,
    frames: i64,
    /// Next sample to read.
    i: usize,
    /// Frames handed out so far (= media clock position).
    written: i64,
    /// Where the run that is decoded ends at the latest: there the sound of the next file begins (`Track::joins`).
    stop: i64,
    /// Current run of gapless packets: position of its first frame, frames decoded and frames its packets stand for.
    run: i64,
    produced: i64,
    expected: i64,
    /// Media position at which the next packet is expected; None at the start of a run.
    next_at: Option<i64>,
    ended: bool,
    /// Files of MPEG sound: the frames that are not in the table yet.
    grow: Option<pn_demux::MpaFrames>,
    errors: usize,
    damage: Vec<(i64, i64)>,
    /// Raw DV that the system reads: frames of a picture, through which a channel with a sample that DV marks as lost is silent (`lost_in_dv`).
    dv: Option<i64>,
    scratch: Vec<f32>,
}
impl TrackSource {
    fn open(paths: &[std::path::PathBuf], c: Container, t: Track) -> Result<TrackSource> {
        let a = t.audio.clone().context("not an audio track")?;
        let (codec, rate, channels) = match pcm_format(&t.codec, &a) {
            Some(p) => (Codec::Pcm(p), a.sample_rate, a.channels.max(1)),
            None if t.codec == "dv" => (Codec::Dv(a.cookie == [1]), a.sample_rate, 2),
            None if t.codec == "vorbis" => {
                let h = pn_vorbis::laced(&a.cookie).context("Vorbis without its headers")?;
                let s = pn_vorbis::Setup::new(h[0], h[2]).map_err(|e| anyhow!(MediaError::new(Fault::Damaged, format!("Vorbis: {e}"))))?;
                let (rate, channels) = (s.rate as f64, s.channels as u32);
                (Codec::Vorbis(Box::new(pn_vorbis::Decoder::new(s))), rate, channels)
            }
            None if t.codec == "opus" && a.channels > 2 => {
                let head = opus_head(&a.cookie).filter(|h| h.len() > 18).context("Opus of several channels without its header")?;
                (Codec::Surround(Surround::new(&head, a.sample_rate)?), a.sample_rate, head[9] as u32)
            }
            None => {
                let (mut f, cookie) = packet_format(&t, &a)?;
                // (the system's decoder of AC-3 makes what it takes for usual of as many channels as it is asked for: rare ones are taken out of more)
                let places = matches!(t.codec.as_str(), "ac3" | "eac3")
                    .then(|| t.samples.first().and_then(|s| c.read_sample(&t, s).ok()).and_then(|d| pn_demux::ac3_places(&d)))
                    .flatten()
                    .filter(|m| m.count_ones() == f.mChannelsPerFrame);
                let of = places.map(|m| match m {
                    0x4 | 0x3 | 0x7 | 0x37 | 0x3f | 0x107 => m,
                    0x103 => 0x107,
                    m if m & !0x37 == 0 => 0x37,
                    m if m & !0x3f == 0 => 0x3f,
                    m => m,
                });
                f.mChannelsPerFrame = of.map_or(f.mChannelsPerFrame, u32::count_ones);
                let mut conv = Converter::new(&f, &cookie).with_context(|| format!("audio codec '{}'", t.codec))?;
                if let (Some(m), Some(of)) = (places, of) {
                    conv.places(of);
                    let of = (0..32).filter(|b| of >> b & 1 == 1);
                    let pick: Vec<usize> = of.enumerate().filter(|x| m >> x.1 & 1 == 1).map(|x| x.0).collect();
                    conv.order = Some(pick).filter(|p| p.len() < conv.channels);
                }
                let channels = conv.gives() as u32;
                (Codec::Packets(conv), f.mSampleRate, channels.max(1))
            }
        };
        ensure!((1.0..=1e7).contains(&rate), "bad audio sample rate {rate}");
        let rate = rate.round() as u32;
        let frames = (t.start + t.duration).to_scale(rate as i64).max(0);
        let dv = (c.format == "dv" && matches!(&codec, Codec::Pcm(PcmFormat { kind: Pcm::I16, .. })))
            .then(|| c.tracks.iter().find(|v| v.kind == Kind::Video).and_then(|v| v.samples.first().map(|s| s.dur as i64 * rate as i64 / v.timescale.max(1))))
            .flatten()
            .filter(|n| *n > 0);
        Ok(TrackSource {
            file: File::joined(paths)?,
            c,
            t,
            codec,
            rate,
            channels,
            frames,
            i: 0,
            written: 0,
            stop: i64::MAX,
            run: 0,
            produced: 0,
            expected: 0,
            next_at: None,
            ended: false,
            grow: None,
            errors: 0,
            damage: vec![],
            dv,
            scratch: vec![],
        })
    }
    /// Media position of a sample in frames.
    fn position(&self, s: &Sample) -> i64 {
        (self.t.start + Time::from_scale(s.pts, self.t.timescale)).to_scale(self.rate as i64)
    }
    /// Frames a timestamp may be off before it means a real gap: one tick of the clock, or 20 ms for coarse clocks.
    fn tolerance(&self) -> i64 {
        let tick = self.rate as i64 / self.t.timescale.max(1) + 1;
        if self.t.timescale >= self.rate as i64 { tick.max(2) } else { (self.rate as i64 / 50).max(tick) }
    }
    /// Place decoded frames at a media position: cut what was already written, fill gaps with silence.
    fn place(&mut self, at: i64, x: &[f32], out: &mut Vec<f32>) {
        let ch = self.channels as usize;
        // what lies behind the beginning of the next file is the filling of a packet
        if at >= self.stop {
            return;
        }
        let x = &x[..(self.stop.saturating_sub(at).clamp(0, (x.len() / ch) as i64) as usize) * ch];
        let n = (x.len() / ch) as i64;
        let skip = (self.written - at).clamp(0, n);
        let gap = (at - self.written).clamp(0, (self.frames - self.written).max(0));
        out.resize(out.len() + gap as usize * ch, 0.0);
        self.written += gap;
        out.extend_from_slice(&x[skip as usize * ch..]);
        self.written += n - skip
    }
    fn read(&self, from: usize, n: usize) -> Result<(Vec<u8>, Vec<(usize, usize)>)> {
        let s = &self.t.samples[from..from + n];
        let total: usize = s.iter().map(|x| x.size as usize).sum();
        let mut buf = Vec::with_capacity(total);
        let mut parts = Vec::with_capacity(n);
        if self.t.ts.is_some() {
            for x in s {
                let d = self.c.read_sample(&self.t, x).map_err(|e| anyhow!(MediaError::new(Fault::Unreadable, format!("{e:#}"))))?;
                parts.push((buf.len(), d.len()));
                buf.extend(d)
            }
            return Ok((buf, parts));
        }
        buf.resize(total, 0);
        let (mut k, mut at) = (0, 0);
        while k < n {
            // one read per contiguous stretch
            let (start, mut len, mut j) = (s[k].offset, 0usize, k);
            while j < n && s[j].offset == start + len as u64 {
                parts.push((at + len, s[j].size as usize));
                len += s[j].size as usize;
                j += 1
            }
            self.file.read_into(start, &mut buf[at..at + len])?;
            at += len;
            k = j
        }
        Ok((buf, parts))
    }
    fn pcm(&mut self, f: PcmFormat, out: &mut Vec<f32>) -> Result<()> {
        let s = self.t.samples[self.i];
        let at = self.position(&s);
        self.i += 1;
        let n = s.size as usize / f.frame * f.frame;
        if n == 0 {
            return Ok(());
        }
        let mut x = std::mem::take(&mut self.scratch);
        x.clear();
        let (d, _) = self.read(self.i - 1, 1)?;
        unpack(f, &d[..n.min(d.len())], &mut x);
        // runs are contiguous by construction: only real gaps move the write position
        let at = if (at - self.written).abs() <= self.tolerance() && self.written > 0 { self.written } else { at };
        if let Some(per) = self.dv {
            self.lost_in_dv(at, &mut x, f.channels, per);
        }
        self.place(at, &x, out);
        self.scratch = x;
        Ok(())
    }
    fn dv(&mut self, second: bool, out: &mut Vec<f32>) -> Result<()> {
        let s = self.t.samples[self.i];
        let (d, _) = self.read(self.i, 1)?;
        self.i += 1;
        let mut x = std::mem::take(&mut self.scratch);
        x.clear();
        if super::dv::read(&d, second, self.rate, &mut x).is_none() {
            x.resize(s.dur as usize * 2, 0.0);
            self.damaged_at("a picture of DV says nothing of its sound", s.pts, s.dur as usize)?
        }
        // (a picture has a sample or two more or less than its time: they go on from one to the next, unless some are missing)
        let at = if (s.pts - self.written).abs() <= self.rate as i64 / 50 { self.written } else { s.pts };
        self.place(at, &x, out);
        self.scratch = x;
        Ok(())
    }
    /// Undecodable audio becomes silence of the same length, and is remembered; only a hopeless stream is an error.
    fn damaged(&mut self, why: &str, frames: usize, x: &mut Vec<f32>) -> Result<()> {
        let at = (self.run + self.produced + (x.len() / self.channels as usize) as i64).max(0);
        x.resize(x.len() + frames * self.channels as usize, 0.0);
        self.damaged_at(why, at, frames)
    }
    fn damaged_at(&mut self, why: &str, at: i64, frames: usize) -> Result<()> {
        if self.errors == 0 {
            logw!(
                "media",
                "audio of {} is damaged near {} ({why}); silent there, further places are in the damage list",
                self.c.format,
                Time::from_scale(at, self.rate as i64).clock()
            )
        }
        self.errors += 1;
        ensure!(self.errors < 64 || self.errors * 2 < self.i, "audio cannot be decoded: {why}");
        self.silent(at, frames);
        Ok(())
    }
    /// DV marks a sample that it lost with a code of its own (IEC 61834-4, the audio error code: 8000h of 16 bits, 800h of 12 bits). The system's reader
    /// gives them as -1 and as -32640/32768 (measured: the most negative value of samples.ffmpeg.org's small_test2.dv, 540 times in one channel, where
    /// FFmpeg's sound is silent), and the samples around them in the same picture as noise: through that picture the channel is silent, and that is told.
    fn lost_in_dv(&mut self, at: i64, x: &mut [f32], ch: usize, per: i64) {
        const LOST: [f32; 2] = [-1.0, -32640.0 / 32768.0];
        let frames = x.len() / ch.max(1);
        for c in 0..ch {
            let mut k = 0;
            while k < frames {
                let end = ((((at + k as i64).div_euclid(per) + 1) * per - at).max(k as i64 + 1) as usize).min(frames);
                if (k..end).any(|i| LOST.contains(&x[i * ch + c])) {
                    (k..end).for_each(|i| x[i * ch + c] = 0.);
                    let (from, to) = (at + k as i64, at + end as i64);
                    match self.damage.last_mut() {
                        Some(d) if from <= d.1 => d.1 = d.1.max(to),
                        _ => self.damage.push((from, to)),
                    }
                }
                k = end;
            }
        }
        // (of all channels: in order and apart)
        self.damage.sort_unstable();
        self.damage.dedup_by(|b, a| {
            let joined = b.0 <= a.1;
            a.1 = if joined { a.1.max(b.1) } else { a.1 };
            joined
        });
    }
    fn silent(&mut self, at: i64, frames: usize) {
        // packets decode into their neighbours
        let (from, to) = (at.saturating_sub(1024).max(0), at + frames as i64 + 1024);
        match self.damage.last_mut() {
            Some(d) if from <= d.1 => d.1 = d.1.max(to),
            _ => self.damage.push((from, to)),
        }
    }
    /// The packets that are loaded, of MP3, one at a time. What the decoder gives for one ends where the packet ends, but for what every decoder is late;
    /// it leaves that out at its beginning, and again after a fault, and frames that refer to lost ones entirely: so nothing but the end tells where it lies.
    fn mp3(&mut self, packets: usize, x: &mut Vec<f32>) -> Result<()> {
        let ch = self.channels as usize;
        // (the time of the last one may be shorter in a film; what it decodes to is not)
        let d = if self.rate < 32000 { 576 } else { 1152 };
        for k in 0..packets {
            let Codec::Packets(c) = &mut self.codec else { bail!("not a packet codec") };
            (c.at, c.until) = (k, k + 1);
            let from = x.len();
            let r = c.pull(x);
            if r.is_err() {
                c.reset();
                x.truncate(from)
            }
            self.expected += d;
            let n = ((x.len() - from) / ch) as i64;
            let end = self.expected - MP3_LATE;
            let (have, begins) = (self.produced + (from / ch) as i64, end - n);
            if n > 0 && begins > have {
                x.splice(from..from, std::iter::repeat_n(0.0, (begins - have) as usize * ch));
            }
            let missing = if n > 0 { (begins - have).max(0) } else { 0 };
            match r {
                Err(e) => self.damaged_at(&os_err(e), (self.run + end - d).max(0), d as usize)?,
                Ok(()) if missing > 0 && self.errors == 0 => self.damaged_at("frames are missing", (self.run + have).max(0), missing as usize)?,
                Ok(()) if missing > 0 => self.silent((self.run + have).max(0), missing as usize),
                Ok(()) => {}
            }
        }
        Ok(())
    }
    /// Packets one by one: of Vorbis, the first of a run of which has no frames, and of Opus of several streams.
    fn each(&mut self, data: &[u8], parts: &[(usize, usize)], durations: &[i64], x: &mut Vec<f32>) -> Result<()> {
        let ch = self.channels as usize;
        for (p, d) in parts.iter().zip(durations) {
            let (from, packet) = (x.len(), &data[p.0..p.0 + p.1]);
            let done = match &mut self.codec {
                Codec::Vorbis(v) => {
                    let r = v.decode(packet, x);
                    let order = pn_vorbis::Setup::film_order(ch);
                    if !order.is_empty() {
                        reorder(&mut x[from..], ch, order);
                    }
                    r.map(|n| n as i64).map_err(|e| {
                        v.reset();
                        e.0.to_string()
                    })
                }
                Codec::Surround(s) => s.decode(packet, *d as u32, x).map(|()| *d).inspect_err(|_| s.reset()),
                _ => bail!("not a codec of such packets"),
            };
            match done {
                Ok(n) => self.expected += n,
                Err(e) => {
                    x.truncate(from);
                    self.expected += d;
                    let have = self.produced + (x.len() / ch) as i64;
                    let missing = (self.expected - have).max(0) as usize;
                    self.damaged(&e, missing, x)?;
                }
            }
        }
        Ok(())
    }
    /// The frames that are decoded next come into the table.
    fn grow(&mut self) -> Result<()> {
        let Some(w) = &mut self.grow else { return Ok(()) };
        if self.t.samples.len() > self.i + 256 {
            return Ok(());
        }
        let v = std::sync::Arc::make_mut(&mut self.t.samples);
        while v.len() < self.i + 1024 {
            let Some((offset, size)) = w.next().map_err(|e| anyhow!(MediaError::new(Fault::Unreadable, format!("{e:#}"))))? else {
                self.grow = None;
                break;
            };
            let pts = v.len() as i64 * w.per - w.before;
            v.push(Sample { offset, size, dts: pts, pts, dur: w.per as u32, sync: true })
        }
        Ok(())
    }
    /// Feed the next group of packets. Returns after a discontinuity with the old run flushed.
    fn packets(&mut self, out: &mut Vec<f32>) -> Result<()> {
        let n = self.t.samples.len();
        let first = self.t.samples[self.i];
        let at = self.position(&first);
        if let Some(e) = self.next_at {
            if (at - e).abs() > self.tolerance() {
                self.flush(out)?;
            }
        }
        self.other(out)?;
        if self.next_at.is_none() {
            let late = if self.t.codec == "mp3" { MP3_LATE } else { 0 };
            (self.run, self.produced, self.expected) = (at + late, 0, 0)
        }
        let join = self.t.joins.iter().find(|j| j.0 > self.i).copied();
        self.stop = join.map_or(i64::MAX, |j| (self.t.start + Time::from_scale(j.1, self.t.timescale)).to_scale(self.rate as i64));
        // gapless packets, at most 256 of them or 512 KB
        let (mut j, mut bytes, mut pos) = (self.i, 0usize, at);
        while j < n && j - self.i < 256 && bytes < 512 << 10 && join.is_none_or(|x| j < x.0) {
            let s = &self.t.samples[j];
            if j > self.i && (self.position(s) - pos).abs() > self.tolerance() {
                break;
            }
            pos += self.frames_of(s);
            bytes += s.size as usize;
            j += 1
        }
        let (from, count) = (self.i, j - self.i);
        self.i = j;
        self.next_at = Some(pos);
        let durations: Vec<i64> = self.t.samples[from..j].iter().map(|s| self.frames_of(s)).collect();
        let mut x = std::mem::take(&mut self.scratch);
        x.clear();
        match self.read(from, count) {
            Ok((data, parts)) => {
                let desc: Vec<AudioStreamPacketDescription> = parts
                    .iter()
                    .zip(&durations)
                    .map(|(p, d)| AudioStreamPacketDescription {
                        mStartOffset: p.0 as i64,
                        mVariableFramesInPacket: self.variable(*d),
                        mDataByteSize: p.1 as u32,
                    })
                    .collect();
                if matches!(self.codec, Codec::Vorbis(_) | Codec::Surround(_)) {
                    self.each(&data, &parts, &durations, &mut x)?;
                }
                if let Codec::Packets(c) = &mut self.codec {
                    c.load(data, desc);
                }
                if self.t.codec == "mp3" {
                    self.mp3(count, &mut x)?
                }
                while let Codec::Packets(c) = &mut self.codec {
                    let before = c.at;
                    let r = c.pull(&mut x);
                    let used: i64 = durations[before..c.at].iter().sum();
                    self.expected += used;
                    if let Err(e) = r {
                        c.reset();
                        // everything up to and including the bad packet is accounted for, then decoding goes on after it
                        let have = self.produced + (x.len() / self.channels as usize) as i64;
                        let missing = (self.expected - have).max(0) as usize;
                        self.damaged(&os_err(e), missing, &mut x)?;
                        continue;
                    }
                    break;
                }
            }
            Err(e) => return Err(e),
        }
        let got = (x.len() / self.channels as usize) as i64;
        if self.produced == 0 {
            // CoreAudio's decoders return their first frame without the decoding delay that packet timestamps count on (measured)
            self.run += match self.t.codec.as_str() {
                "opus" => 120,
                "ac3" | "eac3" => 256,
                "mp1" | "mp2" => {
                    (count as i64 * self.t.audio.as_ref().map_or(1152, |a| a.frames_per_packet) as i64 - got).clamp(0, 1152)
                }
                _ => 0,
            }
        }
        let at = self.run + self.produced;
        self.produced += got;
        self.place(at, &x, out);
        self.scratch = x;
        Ok(())
    }
    /// A part of a chained file begins: what its sound is decoded with begins anew, by its own headers.
    fn other(&mut self, out: &mut Vec<f32>) -> Result<()> {
        if self.t.ts != Some(pn_demux::ogg::LAYOUT) {
            return Ok(());
        }
        let Some(cookie) = self.t.desc_runs.iter().find(|r| r.first as usize == self.i).and_then(|r| r.atoms.iter().find(|a| a.0 == pn_demux::ogg::PART)).map(|a| a.1.clone()) else { return Ok(()) };
        self.flush(out)?;
        match &mut self.codec {
            Codec::Vorbis(v) => {
                let h = pn_vorbis::laced(&cookie).context("Vorbis without its headers")?;
                **v = pn_vorbis::Decoder::new(pn_vorbis::Setup::new(h[0], h[2]).map_err(|e| anyhow!(MediaError::new(Fault::Damaged, format!("Vorbis: {e}"))))?);
            }
            Codec::Surround(s) => *s = Surround::new(&cookie, self.rate as f64)?,
            // (a new one: one that begins anew gives its first packet otherwise than the first time)
            Codec::Packets(c) => {
                let (f, cookie) = packet_format(&self.t, &AudioDesc { cookie, ..self.t.audio.clone().context("not an audio track")? })?;
                *c = Converter::new(&f, &cookie)?
            }
            Codec::Pcm(_) | Codec::Dv(_) => {}
        }
        Ok(())
    }
    fn frames_of(&self, s: &Sample) -> i64 {
        Time::from_scale(s.dur as i64, self.t.timescale).to_scale(self.rate as i64).max(1)
    }
    /// Frame count for the packet description of formats with variable packets.
    fn variable(&self, frames: i64) -> u32 {
        match self.t.audio.as_ref().map_or(0, |a| a.frames_per_packet) {
            _ if self.t.codec == "opus" => frames as u32,
            0 => frames as u32,
            _ => 0,
        }
    }
    /// End of a run: let the decoder give up what it holds, but never more than the packets stand for.
    fn flush(&mut self, out: &mut Vec<f32>) -> Result<()> {
        self.next_at = None;
        let mut x = vec![];
        match &mut self.codec {
            Codec::Pcm(_) | Codec::Dv(_) => return Ok(()),
            Codec::Vorbis(v) => v.reset(),
            Codec::Surround(s) => s.end(&mut x),
            Codec::Packets(c) => c.end(&mut x),
        }
        let left = (self.expected - self.produced).max(0) as usize * self.channels as usize;
        x.truncate(left);
        let at = self.run + self.produced;
        self.produced += (x.len() / self.channels as usize) as i64;
        self.place(at, &x, out);
        Ok(())
    }
}
impl Source for TrackSource {
    fn damage(&self) -> &[(i64, i64)] {
        &self.damage
    }
    fn rate(&self) -> u32 {
        self.rate
    }
    fn channels(&self) -> u32 {
        self.channels
    }
    fn frames(&self) -> i64 {
        self.frames
    }
    fn next(&mut self, out: &mut Vec<f32>) -> Result<bool> {
        if self.ended || self.written >= self.frames {
            return Ok(false);
        }
        self.grow()?;
        if self.i < self.t.samples.len() {
            match self.codec {
                Codec::Pcm(f) => self.pcm(f, out)?,
                Codec::Dv(second) => self.dv(second, out)?,
                Codec::Packets(_) | Codec::Vorbis(_) | Codec::Surround(_) => self.packets(out)?,
            }
        } else {
            self.ended = true;
            self.flush(out)?
        }
        Ok(true)
    }
}

// ------------------------------------------------------------------ whole files
struct FileSource {
    path: PathBuf,
    id: FileId,
    damage: Vec<(i64, i64)>,
    f: ExtAudioFileRef,
    rate: u32,
    channels: u32,
    frames: i64,
    given: i64,
}
// SAFETY: an ExtAudioFile may be used from any single thread at a time.
unsafe impl Send for FileSource {}
impl FileSource {
    fn open(path: &Path) -> Result<FileSource> {
        let u = url(path)?;
        let mut f: ExtAudioFileRef = std::ptr::null_mut();
        // SAFETY: valid URL and out pointer.
        check(unsafe { ExtAudioFileOpenURL(&u, NonNull::from(&mut f)) }, &format!("cannot read audio from {}", path.display()))?;
        let mut me = FileSource { path: path.into(), id: FileId::of(path)?, damage: vec![], f, rate: 0, channels: 0, frames: 0, given: 0 };
        let mut d = float_format(0., 0);
        let mut n = std::mem::size_of_val(&d) as u32;
        // SAFETY: the buffer has the size the property needs.
        check(
            unsafe {
                ExtAudioFileGetProperty(f, kExtAudioFileProperty_FileDataFormat, NonNull::from(&mut n), NonNull::from(&mut d).cast())
            },
            "audio format",
        )?;
        me.rate = d.mSampleRate.round() as u32;
        me.channels = d.mChannelsPerFrame;
        ensure!(me.rate > 0 && me.channels > 0, "audio without a sample rate");
        let client = float_format(me.rate as f64, me.channels);
        // SAFETY: as above.
        check(
            unsafe {
                ExtAudioFileSetProperty(
                    f,
                    kExtAudioFileProperty_ClientDataFormat,
                    std::mem::size_of_val(&client) as u32,
                    NonNull::from(&client).cast(),
                )
            },
            "audio decoder",
        )?;
        let mut len = 0i64;
        let mut n = 8u32;
        // SAFETY: as above.
        check(
            unsafe {
                ExtAudioFileGetProperty(f, kExtAudioFileProperty_FileLengthFrames, NonNull::from(&mut n), NonNull::from(&mut len).cast())
            },
            "audio length",
        )?;
        me.frames = len.max(0);
        Ok(me)
    }
}
impl Drop for FileSource {
    fn drop(&mut self) {
        // SAFETY: opened by ExtAudioFileOpenURL, disposed once.
        unsafe { ExtAudioFileDispose(self.f) };
    }
}
impl Source for FileSource {
    fn damage(&self) -> &[(i64, i64)] {
        &self.damage
    }
    fn rate(&self) -> u32 {
        self.rate
    }
    fn channels(&self) -> u32 {
        self.channels
    }
    fn frames(&self) -> i64 {
        self.frames
    }
    fn next(&mut self, out: &mut Vec<f32>) -> Result<bool> {
        const N: usize = 32768;
        let ch = self.channels as usize;
        let from = out.len();
        out.resize(from + N * ch, 0.0);
        let mut n = N as u32;
        let mut list = AudioBufferList {
            mNumberBuffers: 1,
            mBuffers: [AudioBuffer {
                mNumberChannels: self.channels,
                mDataByteSize: (N * ch * 4) as u32,
                mData: out[from..].as_mut_ptr().cast(),
            }],
        };
        // SAFETY: one interleaved buffer of the announced size.
        let r = unsafe { ExtAudioFileRead(self.f, NonNull::from(&mut n), NonNull::from(&mut list)) };
        out.truncate(from + n as usize * ch);
        self.given += n as i64;
        if r != 0 && self.given < self.frames {
            // CoreAudio does not tell a disk that fails from data that makes no sense
            readable(&self.path, &self.id)?;
            logw!(
                "media",
                "audio of {} is damaged after {} ({}); the rest is silent",
                self.path.display(),
                Time::from_scale(self.given, self.rate as i64).clock(),
                os_err(r)
            );
            self.damage.push((self.given, self.frames));
            return Ok(false);
        }
        if n == 0 && self.given < self.frames {
            // shorter than announced: an estimate, or a file that was cut short meanwhile
            readable(&self.path, &self.id)?
        }
        Ok(n > 0)
    }
}

/// The whole file is there and can be read.
fn readable(path: &Path, id: &FileId) -> Result<()> {
    let gone = |e: String| anyhow!(MediaError::new(Fault::Unreadable, format!("{} cannot be read: {e}", path.display())));
    crate::reach(path)?;
    let now = FileId::of(path).map_err(|e| gone(format!("{e:#}")))?;
    if now != *id {
        return Err(gone("it changed while it was being read".into()));
    }
    let mut f = pn_base::bounded::open(path).map_err(|e| gone(e.to_string()))?.0;
    let n = std::io::copy(&mut f, &mut std::io::sink()).map_err(|e| gone(e.to_string()))?;
    if n == id.size { Ok(()) } else { Err(gone(format!("{n} of {} bytes", id.size))) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pcm_conversion_is_exact() {
        let f = |kind, be, bytes| PcmFormat { kind, be, bytes, frame: bytes, channels: 1 };
        let get = |f: PcmFormat, d: &[u8]| {
            let mut o = vec![];
            unpack(f, d, &mut o);
            o
        };
        assert_eq!(get(f(Pcm::I16, false, 2), &[0, 0x80, 0xff, 0x7f]), [-1.0, 32767. / 32768.]);
        assert_eq!(get(f(Pcm::I16, true, 2), &[0x80, 0, 0x40, 0]), [-1.0, 0.5]);
        assert_eq!(get(f(Pcm::I24, false, 3), &[0, 0, 0x80, 1, 0, 0]), [-1.0, 1. / 8388608.]);
        assert_eq!(get(f(Pcm::I24, true, 3), &[0xff, 0xff, 0xff]), [-1. / 8388608.]);
        assert_eq!(get(f(Pcm::I32, true, 4), &[0xc0, 0, 0, 0]), [-0.5]);
        assert_eq!(get(f(Pcm::Low(24), false, 4), &[0, 0, 0x40, 0]), [0.5]);
        assert_eq!(get(f(Pcm::U8, false, 1), &[0, 128, 255]), [-1.0, 0.0, 127. / 128.]);
        assert_eq!(get(f(Pcm::F32, true, 4), &0.125f32.to_be_bytes()), [0.125]);
        assert_eq!(get(f(Pcm::F64, false, 8), &(-0.25f64).to_le_bytes()), [-0.25]);
        assert_eq!((mulaw(0xff), mulaw(0x80), alaw(0xd5)), (0.0, 32124. / 32768., 8. / 32768.));
        assert_eq!((mulaw(0x00), alaw(0x2a)), (-32124. / 32768., -32256. / 32768.));
        // 2 channels with padding after each frame
        assert_eq!(get(PcmFormat { kind: Pcm::I16, be: false, bytes: 2, frame: 6, channels: 2 }, &[0, 0x40, 0, 0xc0, 9, 9]), [0.5, -0.5]);
    }
    #[test]
    fn cookies() {
        let es = [3u8, 25, 0, 0];
        assert_eq!(aac_cookie(&es), es);
        assert_eq!(aac_cookie(&[0, 0, 0, 0, 3, 25, 0, 0]), es);
        let w = aac_cookie(&[0x11, 0x90]);
        assert_eq!((w[0], w[1] as usize, w.len()), (3, w.len() - 2, 2 + w[1] as usize));
        assert_eq!(&w[w.len() - 7..], &[5, 2, 0x11, 0x90, 6, 1, 2]);
        let f = richest_format(&w, kAudioFormatMPEG4AAC).unwrap();
        assert_eq!((f.mSampleRate, f.mChannelsPerFrame, f.mFramesPerPacket), (48000., 2, 1024));
    }
}
