//! Audio for movie files: PCM packing and AAC / ALAC through AudioConverter.
use super::mux::{Brand, Out, bx, full};
use crate::imp::cf::os_err;
use crate::{AudioCodec, WriterSettings};
use objc2_audio_toolbox::*;
use objc2_core_audio_types::*;
use pn_base::*;
use std::ffi::c_void;
use std::ptr::NonNull;

/// Data for the muxer: PCM bytes, or encoded packets.
pub enum Block {
    Pcm(Vec<u8>),
    Packets(Vec<Vec<u8>>),
}
pub enum Encoder {
    Pcm { bits: u32, float: bool },
    Conv(Converter),
    Opus(Opus),
}
/// Opus, also of 5.1 and 7.1: pairs and single channels are encoded each by themselves, and a packet is one of each of them (RFC 7845, 5.1.1.2: mapping family 1).
pub struct Opus {
    streams: Vec<(Converter, Vec<usize>)>,
    /// Packets of each stream that wait for those of the others.
    wait: Vec<std::collections::VecDeque<Vec<u8>>>,
    /// Of each channel in the order of Vorbis, which of the decoded ones it is.
    mapping: Vec<u8>,
    coupled: usize,
    channels: usize,
    total: i64,
}
pub const OPUS_FRAMES: u32 = 960;
impl Opus {
    pub fn new(rate: u32, channels: u32, bitrate: u32) -> Result<Opus> {
        ensure!(rate == 48000, "Opus has 48 kHz, not {rate} Hz");
        // (channels in the order of film)
        let (streams, coupled, mapping): (&[&[usize]], usize, &[u8]) = match channels {
            1 => (&[&[0]], 0, &[0]),
            2 => (&[&[0, 1]], 1, &[0, 1]),
            6 => (&[&[0, 1], &[4, 5], &[2], &[3]], 2, &[0, 4, 1, 2, 3, 5]),
            8 => (&[&[0, 1], &[4, 5], &[6, 7], &[2], &[3]], 3, &[0, 6, 1, 2, 3, 4, 5, 7]),
            n => bail!("Opus is written mono, stereo, 5.1 or 7.1, not with {n} channels"),
        };
        // (the deep channel takes a quarter of what another one does)
        let weight = |s: &[usize]| if channels > 2 && s == [3] { 0.25 } else { s.len() as f64 };
        let all: f64 = streams.iter().map(|s| weight(s)).sum();
        let each = |s: &[usize]| if bitrate == 0 { 0 } else { ((bitrate as f64 * weight(s) / all) as u32).clamp(8000 * s.len() as u32, 256_000 * s.len() as u32) };
        let streams = streams.iter().map(|s| Ok((Converter::raw(kAudioFormatOpus, 0, OPUS_FRAMES, rate, s.len() as u32, each(s))?, s.to_vec()))).collect::<Result<Vec<_>>>()?;
        Ok(Opus { wait: streams.iter().map(|_| Default::default()).collect(), streams, mapping: mapping.to_vec(), coupled, channels: channels as usize, total: 0 })
    }
    fn packets(&mut self, x: &[f32], end: bool) -> Result<Vec<Vec<u8>>> {
        self.total += (x.len() / self.channels) as i64;
        for ((c, of), wait) in self.streams.iter_mut().zip(&mut self.wait) {
            let own: Vec<f32> = x.chunks_exact(self.channels).flat_map(|f| of.iter().map(|k| f[*k])).collect();
            let mut v = c.push(&own)?;
            if end {
                v.extend(c.end()?);
            }
            wait.extend(v);
        }
        let mut out = vec![];
        while self.wait.iter().all(|w| !w.is_empty()) {
            let n = self.wait.len();
            let mut p = vec![];
            for (k, w) in self.wait.iter_mut().enumerate() {
                let one = w.pop_front().unwrap_or_default();
                p.extend(if k + 1 < n { delimited(&one).context("a packet of the Opus encoder is not understood")? } else { one });
            }
            out.push(p);
        }
        Ok(out)
    }
    fn leading(&self) -> u32 {
        self.streams.first().map_or(0, |s| s.0.prime())
    }
    fn family(&self, o: &mut Vec<u8>) {
        if self.channels <= 2 {
            return o.push(0);
        }
        o.extend([1, self.streams.len() as u8, self.coupled as u8]);
        o.extend(&self.mapping);
    }
    /// The same in MP4 (Encapsulation of Opus in ISO Base Media File Format 0.6.8, 4.3.2).
    fn dops(&self) -> Vec<u8> {
        let mut o = vec![0, self.channels as u8];
        o.extend((self.leading() as u16).to_be_bytes());
        o.extend(48000u32.to_be_bytes());
        o.extend([0, 0]);
        self.family(&mut o);
        o
    }
}
/// A packet of Opus that says how long it is (RFC 6716, appendix B).
fn delimited(d: &[u8]) -> Option<Vec<u8>> {
    let size = |n: usize| if n < 252 { vec![n as u8] } else { vec![252 + (n & 3) as u8, ((n - 252 - (n & 3)) / 4) as u8] };
    let read = |at: &mut usize| {
        let b = *d.get(*at)? as usize;
        *at += 1;
        if b < 252 {
            return Some(b);
        }
        let c = *d.get(*at)? as usize;
        *at += 1;
        Some(b + 4 * c)
    };
    let mut at = 1;
    let n = match d.first()? & 3 {
        0 => d.len() - 1,
        1 => (d.len() - 1) / 2,
        2 => {
            let a = read(&mut at)?;
            d.len().checked_sub(at + a)?
        }
        _ => {
            let count = *d.get(at)? as usize;
            at += 1;
            let (vbr, m, mut pad) = (count & 0x80 != 0, count & 63, 0);
            while count & 0x40 != 0 {
                let b = *d.get(at)? as usize;
                at += 1;
                pad += if b == 255 { 254 } else { b };
                if b < 255 {
                    break;
                }
            }
            let mut sum = 0;
            if vbr {
                for _ in 1..m {
                    sum += read(&mut at)?;
                }
            }
            let body = d.len().checked_sub(at + pad)?;
            if vbr { body.checked_sub(sum)? } else { body.checked_div(m)? }
        }
    };
    Some([&d[..at], &size(n), &d[at..]].concat())
}
/// What the muxer needs to know once encoding has ended.
#[derive(Copy, Clone, Debug, Default)]
pub struct Summary {
    pub leading: u32,
    pub frames: i64,
}
pub struct Converter {
    c: AudioConverterRef,
    channels: usize,
    /// Interleaved input not yet consumed and how far it has been read.
    fifo: Vec<f32>,
    at: usize,
    ending: bool,
    max_packet: usize,
    pub frames_per_packet: u32,
    pub cookie: Vec<u8>,
    total: i64,
}
// SAFETY: an AudioConverter may be used from any single thread at a time.
unsafe impl Send for Converter {}
/// `AudioStreamBasicDescription`, plain.
#[derive(Default)]
#[repr(C)]
struct Described {
    rate: f64,
    id: u32,
    flags: u32,
    packet: u32,
    frames: u32,
    frame: u32,
    channels: u32,
    bits: u32,
    reserved: u32,
}
const PAUSE: i32 = i32::from_be_bytes(*b"wait");
unsafe extern "C-unwind" fn feed(
    _c: AudioConverterRef,
    n: NonNull<u32>,
    list: NonNull<AudioBufferList>,
    _d: *mut *mut AudioStreamPacketDescription,
    user: *mut c_void,
) -> i32 {
    // SAFETY: user is the Converter passed to AudioConverterFillComplexBuffer, alive and not otherwise borrowed during the call.
    let me = unsafe { &mut *(user as *mut Converter) };
    let left = (me.fifo.len() - me.at) / me.channels;
    // SAFETY: CoreAudio passes valid pointers; one interleaved buffer.
    unsafe {
        if left == 0 {
            *n.as_ptr() = 0;
            return if me.ending { 0 } else { PAUSE };
        }
        let take = left.min(*n.as_ptr() as usize);
        let l = &mut *list.as_ptr();
        l.mNumberBuffers = 1;
        l.mBuffers[0] = AudioBuffer {
            mNumberChannels: me.channels as u32,
            mDataByteSize: (take * me.channels * 4) as u32,
            mData: me.fifo.as_mut_ptr().add(me.at).cast(),
        };
        me.at += take * me.channels;
        *n.as_ptr() = take as u32;
    }
    0
}
pub fn check(r: i32, what: &str) -> Result<()> {
    if r == 0 { Ok(()) } else { bail!("{what}: {}", os_err(r)) }
}
pub fn set<T>(c: AudioConverterRef, id: u32, v: &T) -> i32 {
    // SAFETY: v is a plain value of the size the property expects.
    unsafe { AudioConverterSetProperty(c, id, std::mem::size_of::<T>() as u32, NonNull::from(v).cast()) }
}
pub fn get<T: Default>(c: AudioConverterRef, id: u32) -> Option<T> {
    let mut v = T::default();
    let mut n = std::mem::size_of::<T>() as u32;
    // SAFETY: v has room for n bytes.
    let r = unsafe { AudioConverterGetProperty(c, id, NonNull::from(&mut n), NonNull::from(&mut v).cast()) };
    (r == 0).then_some(v)
}
pub fn get_bytes(c: AudioConverterRef, id: u32) -> Vec<u8> {
    let mut n = 0u32;
    // SAFETY: size query followed by a read into a buffer of that size.
    unsafe {
        if AudioConverterGetPropertyInfo(c, id, &mut n, std::ptr::null_mut()) != 0 || n == 0 {
            return vec![];
        }
        let mut v = vec![0u8; n as usize];
        if AudioConverterGetProperty(c, id, NonNull::from(&mut n), NonNull::new(v.as_mut_ptr()).unwrap().cast()) != 0 {
            return vec![];
        }
        v.truncate(n as usize);
        v
    }
}
pub fn float_format(rate: f64, channels: u32) -> AudioStreamBasicDescription {
    AudioStreamBasicDescription {
        mSampleRate: rate,
        mFormatID: kAudioFormatLinearPCM,
        mFormatFlags: kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked,
        mBytesPerPacket: channels * 4,
        mFramesPerPacket: 1,
        mBytesPerFrame: channels * 4,
        mChannelsPerFrame: channels,
        mBitsPerChannel: 32,
        mReserved: 0,
    }
}
/// CoreAudio layout for a channel count: film order (L R C LFE Ls Rs ...), as editors mix it.
pub fn layout_tag(channels: u32) -> u32 {
    match channels {
        1 => kAudioChannelLayoutTag_Mono,
        2 => kAudioChannelLayoutTag_Stereo,
        6 => kAudioChannelLayoutTag_MPEG_5_1_A,
        8 => kAudioChannelLayoutTag_MPEG_7_1_C,
        n => kAudioChannelLayoutTag_DiscreteInOrder | n,
    }
}
impl Converter {
    fn new(s: &WriterSettings) -> Result<Converter> {
        let (rate, ch) = (s.audio_rate as f64, s.audio_channels);
        let input = float_format(rate, ch);
        let alac = s.audio == AudioCodec::Alac;
        let output = AudioStreamBasicDescription {
            mSampleRate: rate,
            mFormatID: if alac { kAudioFormatAppleLossless } else { kAudioFormatMPEG4AAC },
            mFormatFlags: if alac { kAppleLosslessFormatFlag_24BitSourceData } else { 0 },
            mBytesPerPacket: 0,
            mFramesPerPacket: if alac { 4096 } else { 1024 },
            mBytesPerFrame: 0,
            mChannelsPerFrame: ch,
            mBitsPerChannel: 0,
            mReserved: 0,
        };
        let mut c: AudioConverterRef = std::ptr::null_mut();
        // SAFETY: valid descriptions and out pointer.
        let r = unsafe { AudioConverterNew(NonNull::from(&input), NonNull::from(&output), NonNull::from(&mut c)) };
        check(r, &format!("{:?} audio at {} Hz with {ch} channels is not supported", s.audio, s.audio_rate))?;
        let mut me = Converter {
            c,
            channels: ch as usize,
            fifo: vec![],
            at: 0,
            ending: false,
            max_packet: 0,
            frames_per_packet: output.mFramesPerPacket,
            cookie: vec![],
            total: 0,
        };
        if ch > 2 {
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
            set(c, kAudioConverterInputChannelLayout, &l);
            let out = match (alac, ch) {
                (false, 6) => kAudioChannelLayoutTag_AAC_5_1,
                (false, 8) => kAudioChannelLayoutTag_AAC_7_1,
                _ => l.mChannelLayoutTag,
            };
            let l = AudioChannelLayout { mChannelLayoutTag: out, ..l };
            set(c, kAudioConverterOutputChannelLayout, &l);
        }
        if !alac {
            set(c, kAudioConverterCodecQuality, &kAudioConverterQuality_Max);
            if s.audio_bitrate > 0 {
                let r = set(c, kAudioConverterEncodeBitRate, &s.audio_bitrate);
                check(r, &format!("AAC bit rate {} is not available at {} Hz with {ch} channels", s.audio_bitrate, s.audio_rate))?;
            }
        }
        me.max_packet = get::<u32>(c, kAudioConverterPropertyMaximumOutputPacketSize).unwrap_or(0) as usize;
        ensure!(me.max_packet > 0, "audio encoder did not report a packet size");
        me.cookie = get_bytes(c, kAudioConverterCompressionMagicCookie);
        Ok(me)
    }
    /// Another format than those of movies, from float.
    pub fn raw(id: u32, flags: u32, frames: u32, rate: u32, channels: u32, bitrate: u32) -> Result<Converter> {
        let input = float_format(rate as f64, channels);
        let output = AudioStreamBasicDescription {
            mSampleRate: rate as f64,
            mFormatID: id,
            mFormatFlags: flags,
            mBytesPerPacket: 0,
            mFramesPerPacket: frames,
            mBytesPerFrame: 0,
            mChannelsPerFrame: channels,
            mBitsPerChannel: 0,
            mReserved: 0,
        };
        let mut c: AudioConverterRef = std::ptr::null_mut();
        // SAFETY: valid descriptions and out pointer.
        let r = unsafe { AudioConverterNew(NonNull::from(&input), NonNull::from(&output), NonNull::from(&mut c)) };
        check(r, &format!("sound at {rate} Hz with {channels} channels is not supported"))?;
        let mut me = Converter { c, channels: channels as usize, fifo: vec![], at: 0, ending: false, max_packet: 0, frames_per_packet: frames, cookie: vec![], total: 0 };
        if bitrate > 0 {
            check(set(c, kAudioConverterEncodeBitRate, &bitrate), &format!("{bitrate} bit/s is not available at {rate} Hz with {channels} channels"))?;
        }
        if let Some(d) = get::<Described>(c, kAudioConverterCurrentOutputStreamDescription).filter(|d| d.frames > 0) {
            me.frames_per_packet = d.frames;
        }
        me.max_packet = get::<u32>(c, kAudioConverterPropertyMaximumOutputPacketSize).unwrap_or(0) as usize;
        ensure!(me.max_packet > 0, "audio encoder did not report a packet size");
        me.cookie = get_bytes(c, kAudioConverterCompressionMagicCookie);
        Ok(me)
    }
    /// Frames that the encoder puts in front.
    fn prime(&self) -> u32 {
        #[derive(Default)]
        #[repr(C)]
        struct Prime {
            leading: u32,
            _trailing: u32,
        }
        get::<Prime>(self.c, kAudioConverterPrimeInfo).unwrap_or_default().leading
    }
    pub fn push(&mut self, x: &[f32]) -> Result<Vec<Vec<u8>>> {
        self.total += (x.len() / self.channels) as i64;
        self.fifo.extend_from_slice(x);
        self.pull()
    }
    pub fn end(&mut self) -> Result<Vec<Vec<u8>>> {
        self.ending = true;
        self.pull()
    }
    fn pull(&mut self) -> Result<Vec<Vec<u8>>> {
        let mut out = vec![];
        const N: usize = 16;
        let mut buf = vec![0u8; self.max_packet * N];
        loop {
            let mut desc = [AudioStreamPacketDescription { mStartOffset: 0, mVariableFramesInPacket: 0, mDataByteSize: 0 }; N];
            let mut list = AudioBufferList {
                mNumberBuffers: 1,
                mBuffers: [AudioBuffer {
                    mNumberChannels: self.channels as u32,
                    mDataByteSize: buf.len() as u32,
                    mData: buf.as_mut_ptr().cast(),
                }],
            };
            let mut n = N as u32;
            let user = self as *mut Converter as *mut c_void;
            // SAFETY: feed only touches self through user; buffers and descriptions outlive the call.
            let r = unsafe {
                AudioConverterFillComplexBuffer(
                    self.c,
                    Some(feed),
                    user,
                    NonNull::from(&mut n),
                    NonNull::from(&mut list),
                    desc.as_mut_ptr(),
                )
            };
            for d in &desc[..(n as usize).min(N)] {
                let a = d.mStartOffset as usize;
                out.push(buf[a..a + d.mDataByteSize as usize].to_vec())
            }
            if r == PAUSE || (r == 0 && n == 0) {
                break;
            }
            check(r, "encoding audio")?;
        }
        self.fifo.drain(..self.at);
        self.at = 0;
        Ok(out)
    }
}
impl Drop for Converter {
    fn drop(&mut self) {
        // SAFETY: created by AudioConverterNew, disposed once.
        unsafe { AudioConverterDispose(self.c) };
    }
}
impl Encoder {
    pub fn new(s: &WriterSettings) -> Result<Option<Encoder>> {
        if s.audio == AudioCodec::None {
            return Ok(None);
        }
        ensure!((8000..=384_000).contains(&s.audio_rate), "audio rate {} Hz is out of range (8000 to 384000)", s.audio_rate);
        ensure!((1..=64).contains(&s.audio_channels), "{} audio channels are not supported (1 to 64)", s.audio_channels);
        Ok(Some(match s.audio {
            AudioCodec::Pcm16 => Encoder::Pcm { bits: 16, float: false },
            AudioCodec::Pcm24 => Encoder::Pcm { bits: 24, float: false },
            AudioCodec::Pcm32f => Encoder::Pcm { bits: 32, float: true },
            AudioCodec::Opus => Encoder::Opus(Opus::new(s.audio_rate, s.audio_channels, s.audio_bitrate)?),
            _ => Encoder::Conv(Converter::new(s)?),
        }))
    }
    /// Encode interleaved samples; may return nothing until enough have accumulated.
    pub fn push(&mut self, x: &[f32]) -> Result<Block> {
        Ok(match self {
            Encoder::Pcm { bits, float } => Block::Pcm(pack(x, *bits, *float)),
            Encoder::Conv(c) => {
                c.total += (x.len() / c.channels) as i64;
                c.fifo.extend_from_slice(x);
                Block::Packets(c.pull()?)
            }
            Encoder::Opus(o) => Block::Packets(o.packets(x, false)?),
        })
    }
    pub fn finish(&mut self) -> Result<(Block, Summary)> {
        Ok(match self {
            Encoder::Pcm { .. } => (Block::Pcm(vec![]), Summary::default()),
            Encoder::Conv(c) => {
                c.ending = true;
                let p = c.pull()?;
                (Block::Packets(p), Summary { leading: c.prime(), frames: c.total })
            }
            Encoder::Opus(o) => {
                let p = o.packets(&[], true)?;
                (Block::Packets(p), Summary { leading: o.leading(), frames: o.total })
            }
        })
    }
}
/// Little-endian PCM. Integers round to nearest and saturate.
pub fn pack(x: &[f32], bits: u32, float: bool) -> Vec<u8> {
    let mut o = Vec::with_capacity(x.len() * bits as usize / 8);
    match (bits, float) {
        (32, true) => x.iter().for_each(|v| o.extend(v.to_le_bytes())),
        (16, _) => x.iter().for_each(|v| o.extend(((*v as f64 * 32768.0).round().clamp(-32768.0, 32767.0) as i16).to_le_bytes())),
        (24, _) => {
            x.iter().for_each(|v| o.extend(&((*v as f64 * 8388608.0).round().clamp(-8388608.0, 8388607.0) as i32).to_le_bytes()[..3]))
        }
        _ => x.iter().for_each(|v| o.extend(((*v as f64 * 2147483648.0).round().clamp(-2147483648.0, 2147483647.0) as i32).to_le_bytes())),
    }
    o
}
/// Sound sample entry. `said`: what its channels are is in it also where there are no more than two (0: as so many usually lie).
pub fn entry(s: &WriterSettings, e: &Encoder, brand: Brand, said: Option<u32>) -> Vec<u8> {
    let (rate, ch) = (s.audio_rate, s.audio_channels);
    let head = |version: u16| Out::default().zeros(6).u16(1).u16(version).u16(0).u32(0);
    // QuickTime version 2 description
    let v2 = |bits: u32, flags: u32, packet: u32, frames: u32| {
        head(2)
            .u16(3)
            .u16(16)
            .u16(0xfffe)
            .u16(0)
            .u32(0x10000)
            .u32(72)
            .u64((rate as f64).to_bits())
            .u32(ch)
            .u32(0x7f00_0000)
            .u32(bits)
            .u32(flags)
            .u32(packet)
            .u32(frames)
    };
    let chan = || if ch > 2 || said.is_some() { full(b"chan", 0, 0, Out::default().u32(said.filter(|t| *t != 0).unwrap_or_else(|| layout_tag(ch))).u32(0).u32(0).0) } else { vec![] };
    let v0 = |bits: u16| head(0).u16(ch as u16).u16(bits).u16(0).u16(0).u32(if rate < 65536 { rate << 16 } else { 0 });
    match e {
        Encoder::Pcm { bits, float } if brand == Brand::Mov => {
            let flags = if *float { 1 | 8 } else { 4 | 8 };
            bx(b"lpcm", v2(*bits, flags, bits / 8 * ch, 1).raw(chan()).0)
        }
        Encoder::Pcm { bits, float } => {
            // ISO/IEC 23003-5
            let pcmc = full(b"pcmC", 0, 0, [1, *bits as u8]);
            let chnl = if ch > 2 { full(b"chnl", 0, 0, Out::default().u8(1).u8(0).raw(vec![127u8; ch as usize]).0) } else { vec![] };
            bx(if *float { b"fpcm" } else { b"ipcm" }, v0(*bits as u16).raw(pcmc).raw(chnl).0)
        }
        Encoder::Opus(o) => {
            let d = bx(b"dOps", o.dops());
            bx(b"Opus", v0(16).raw(d).0)
        }
        Encoder::Conv(c) if s.audio == AudioCodec::Alac => {
            let cookie = alac_config(&c.cookie);
            let atom = full(b"alac", 0, 0, cookie);
            match brand {
                Brand::Mov => bx(
                    b"alac",
                    v2(0, 3, 0, c.frames_per_packet)
                        .raw(bx(b"wave", [bx(b"frma", b"alac"), atom, vec![0, 0, 0, 8, 0, 0, 0, 0]].concat()))
                        .raw(chan())
                        .0,
                ),
                Brand::Mp4 => bx(b"alac", v0(24).raw(atom).0),
            }
        }
        Encoder::Conv(c) => {
            let esds = full(b"esds", 0, 0, &c.cookie);
            match brand {
                Brand::Mov => bx(
                    b"mp4a",
                    head(1)
                        .u16(ch as u16)
                        .u16(16)
                        .u16(0xfffe)
                        .u16(0)
                        .u32(if rate < 65536 { rate << 16 } else { 0 })
                        .u32(1024)
                        .u32(1)
                        .u32(2 * ch)
                        .u32(2)
                        .raw(bx(b"wave", [bx(b"frma", b"mp4a"), bx(b"mp4a", [0; 4]), esds, vec![0, 0, 0, 8, 0, 0, 0, 0]].concat()))
                        .raw(chan())
                        .0,
                ),
                Brand::Mp4 => bx(b"mp4a", v0(16).raw(esds).0),
            }
        }
    }
}
/// ALACSpecificConfig out of a magic cookie that may wrap it in `frma`/`alac` atoms.
fn alac_config(cookie: &[u8]) -> Vec<u8> {
    match cookie.windows(4).position(|w| w == b"alac").filter(|_| cookie.len() > 24) {
        // [size]["alac"][version/flags][config]; a leading frma atom also contains the tag
        Some(_) => {
            let p = cookie.windows(4).rposition(|w| w == b"alac").unwrap();
            cookie[(p + 8).min(cookie.len())..].iter().copied().take(24).collect()
        }
        None => cookie.iter().copied().take(24).collect(),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// The bit rate of AAC is kept to (the system's encoder, in software).
    #[test]
    fn aac_has_the_bit_rate_that_was_set() {
        let mut seed = 1u32;
        let x: Vec<f32> = (0..48000 * 2 * 5)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 8) as f32 / (1 << 24) as f32 * 0.4 - 0.2
            })
            .collect();
        for kbps in [64u32, 128, 192, 256, 320] {
            let s = WriterSettings { audio: AudioCodec::Aac, audio_rate: 48000, audio_channels: 2, audio_bitrate: kbps * 1000, ..Default::default() };
            let mut e = Encoder::new(&s).unwrap().unwrap();
            let mut n = 0;
            let mut count = |b: Block| if let Block::Packets(v) = b { n += v.iter().map(Vec::len).sum::<usize>() };
            count(e.push(&x).unwrap());
            count(e.finish().unwrap().0);
            let got = n as f64 * 8.0 / 5.0 / 1000.0;
            assert!((got / kbps as f64 - 1.0).abs() < 0.1, "{kbps} kbit/s: {got:.0}");
        }
    }
    #[test]
    fn packing() {
        assert_eq!(pack(&[0.0, 1.0, -1.0, 0.5], 16, false), [0, 0, 0xff, 0x7f, 0, 0x80, 0, 0x40]);
        assert_eq!(pack(&[-1.0, 1.0], 24, false), [0, 0, 0x80, 0xff, 0xff, 0x7f]);
        assert_eq!(pack(&[0.25], 32, true), 0.25f32.to_le_bytes());
    }
}
