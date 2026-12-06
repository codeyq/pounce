//! Codec configuration -> CMVideoFormatDescription, output pixel formats, and decoded buffer -> `VideoFrame`.
use super::cf::*;
use super::nal::{self, Codec};
use crate::*;
use objc2_core_foundation::*;
use objc2_core_media::*;
use objc2_core_video::*;
use pn_demux::{Framing, Track, VideoDesc};
use pn_gpu::{fourcc, fourcc_str};
use std::ptr::NonNull;

pub fn nal_codec(id: &str) -> Codec {
    match id {
        "h264" => Codec::H264,
        "hevc" => Codec::Hevc,
        _ => Codec::Other,
    }
}
/// FourCC VideoToolbox knows the codec by.
pub fn codec_type(id: &str, entry: [u8; 4]) -> u32 {
    let f = |s: &[u8; 4]| fourcc(s);
    match id {
        "h264"
            if matches!(
                &entry,
                b"ai5p" | b"ai5q" | b"ai52" | b"ai53" | b"ai55" | b"ai56" | b"ai1p" | b"ai1q" | b"ai12" | b"ai13" | b"ai15" | b"ai16"
            ) =>
        {
            u32::from_be_bytes(entry)
        }
        "h264" => f(b"avc1"),
        "hevc" => f(b"hvc1"),
        "prores_422_proxy" => f(b"apco"),
        "prores_422_lt" => f(b"apcs"),
        "prores_422" => f(b"apcn"),
        "prores_422_hq" => f(b"apch"),
        "prores_4444" => f(b"ap4h"),
        "prores_4444_xq" => f(b"ap4x"),
        "prores_raw" => f(b"aprn"),
        "prores_raw_hq" => f(b"aprh"),
        "av1" => f(b"av01"),
        "vp9" => f(b"vp09"),
        "mpeg2" => f(b"mp2v"),
        // (Motion JPEG A is JPEG with a segment of its own, which the decoder of JPEG passes over)
        "mjpeg" if !matches!(&entry, b"mjpb" | b"dmb1") => f(b"jpeg"),
        _ => u32::from_be_bytes(entry),
    }
}
/// Configuration atoms the codecs read; color atoms are deliberately left out so that VideoToolbox never color-converts.
const CONFIG_ATOMS: [&str; 8] = ["avcC", "hvcC", "lhvC", "av1C", "vpcC", "esds", "glbl", "ddsx"];

/// `alpha`: the stream carries an alpha channel; decoders refuse some streams that do not say so.
pub fn describe(codec: u32, w: u32, h: u32, atoms: &[(&str, &[u8])], alpha: bool) -> Result<FormatDesc> {
    let names: Vec<CFRetained<CFString>> = atoms.iter().map(|a| cfstr(a.0)).collect();
    let datas: Vec<CFRetained<CFData>> = atoms.iter().map(|a| cfdata(a.1)).collect();
    let items: Vec<(&CFString, &CFType)> = names.iter().zip(&datas).map(|(n, d)| (&**n, (**d).as_ref())).collect();
    let inner = dict(&items);
    let depth = cfnum32(32);
    // SAFETY: constant keys exported by CoreMedia.
    let (ka, kd, kc) = unsafe {
        (
            kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms,
            kCMFormatDescriptionExtension_Depth,
            kCMFormatDescriptionExtension_ContainsAlphaChannel,
        )
    };
    let mut ext: Vec<(&CFString, &CFType)> = vec![];
    if !items.is_empty() {
        ext.push((ka, inner.as_ref()))
    }
    if alpha {
        ext.extend([(kd, depth.as_ref()), (kc, cfbool(true))])
    }
    let ext = dict(&ext);
    let mut out: *const CMVideoFormatDescription = std::ptr::null();
    // SAFETY: valid dictionary and out pointer.
    let r = unsafe { CMVideoFormatDescriptionCreate(None, codec, w as i32, h as i32, Some(untyped(&ext)), NonNull::from(&mut out)) };
    check(r, &format!("format description for '{}' {w}x{h}", fourcc_str(codec)))?;
    Ok(Shared(own(out as *mut CMFormatDescription).context("no format description")?))
}
/// Format description from raw parameter sets (no emulation prevention removal).
pub fn describe_sets(c: Codec, sets: &[Vec<u8>], nal_len: usize) -> Result<FormatDesc> {
    ensure!(nal::complete(c, sets), "stream has no complete parameter sets");
    let mut ptrs: Vec<NonNull<u8>> = sets.iter().map(|s| NonNull::from(&s[0])).collect();
    let mut lens: Vec<usize> = sets.iter().map(|s| s.len()).collect();
    let mut out: *const CMFormatDescription = std::ptr::null();
    let (p, l, o) = (NonNull::from(&mut ptrs[0]), NonNull::from(&mut lens[0]), NonNull::from(&mut out));
    // SAFETY: arrays of matching length, alive for the call.
    let r = unsafe {
        match c {
            Codec::H264 => CMVideoFormatDescriptionCreateFromH264ParameterSets(None, sets.len(), p, l, nal_len as i32, o),
            _ => CMVideoFormatDescriptionCreateFromHEVCParameterSets(None, sets.len(), p, l, nal_len as i32, None, o),
        }
    };
    check(r, "format description from parameter sets")?;
    Ok(Shared(own(out as *mut CMFormatDescription).context("no format description")?))
}
/// Bitstream facts the decoder loop needs.
#[derive(Clone, Debug, Default)]
pub struct Bits {
    pub codec: Codec,
    pub framing: Framing,
    pub nal_len: usize,
    /// Highest temporal sub-layer (HEVC).
    pub max_tid: u8,
    /// Parameter sets currently described by the format description (empty when they only come in band).
    pub sets: Vec<Vec<u8>>,
}
/// Build the initial format description of a track. `first` is the first sync access unit as stored in the file.
pub fn track_format(t: &Track, first: &[u8]) -> Result<(FormatDesc, Bits)> {
    let v = t.video.as_ref().context("not a video track")?;
    let codec = nal_codec(&t.codec);
    let mut b = Bits { codec, framing: t.framing, nal_len: 4, max_tid: 0, sets: vec![] };
    // FFV1 of version 3: its configuration record (RFC 9043 4.3), for the decoder
    if let Some(r) = t.atom("glbl").filter(|_| t.codec == "ffv1") {
        b.sets = vec![r.to_vec()];
    }
    // QuickTime Animation: depth and colours of its sample description
    if let Some(r) = t.atom(pn_demux::ANIMATION) {
        b.sets = vec![r.to_vec()];
    }
    if codec != Codec::Other {
        let cfg = match codec {
            Codec::H264 => t.atom("avcC").and_then(nal::parse_avcc),
            _ => t.atom("hvcC").and_then(nal::parse_hvcc).map(|(n, s, tl)| {
                b.max_tid = tl.saturating_sub(1);
                (n, s)
            }),
        };
        if t.framing == Framing::LengthPrefixed {
            if let Some((n, _)) = &cfg {
                b.nal_len = *n
            }
        }
        let mut sets = cfg.map(|c| c.1).unwrap_or_default();
        if !nal::complete(codec, &sets) {
            sets = match t.framing {
                Framing::LengthPrefixed => nal::parameter_sets(codec, nal::Prefixed::new(first, b.nal_len)),
                _ => nal::parameter_sets(codec, nal::AnnexB::new(first)),
            };
        }
        if let Some(m) = sets.iter().find_map(|s| nal::hevc_max_tid(s)).filter(|_| codec == Codec::Hevc) {
            b.max_tid = m
        }
        b.sets = sets;
        let name = if codec == Codec::H264 { "avcC" } else { "hvcC" };
        if t.framing == Framing::LengthPrefixed
            && t.atom(name).is_some_and(|a| match codec {
                Codec::H264 => nal::parse_avcc(a).is_some_and(|c| nal::complete(codec, &c.1)),
                _ => nal::parse_hvcc(a).is_some_and(|c| nal::complete(codec, &c.1)),
            })
        {
            let atoms: Vec<(&str, &[u8])> =
                t.atoms.iter().filter(|a| CONFIG_ATOMS.contains(&a.0.as_str())).map(|a| (a.0.as_str(), a.1.as_slice())).collect();
            return Ok((describe(codec_type(&t.codec, t.fourcc), v.coded_w, v.coded_h, &atoms, v.alpha || hevc_alpha(t))?, b));
        }
        let fd = describe_sets(codec, &b.sets, b.nal_len)?;
        return Ok((fd, b));
    }
    let mut atoms: Vec<(&str, &[u8])> =
        t.atoms.iter().filter(|a| CONFIG_ATOMS.contains(&a.0.as_str())).map(|a| (a.0.as_str(), a.1.as_slice())).collect();
    let vpcc = vp9_config(v);
    if t.codec == "vp9" && t.atom("vpcC").is_none() {
        atoms.push(("vpcC", &vpcc))
    }
    let fd = describe(codec_type(&t.codec, t.fourcc), v.coded_w, v.coded_h, &atoms, v.alpha)?;
    Ok((fd, b))
}
/// HEVC with an alpha layer: announced by an alpha channel information SEI in the configuration record.
pub fn hevc_alpha(t: &Track) -> bool {
    t.codec == "hevc" && t.atom("hvcC").is_some_and(nal::announces_alpha)
}
/// VP9 configuration record for containers that carry none (WebM).
fn vp9_config(v: &VideoDesc) -> [u8; 12] {
    let depth = v.bit_depth.clamp(8, 12);
    let (chroma, sub) = match v.chroma {
        444 => (3, true),
        422 => (2, true),
        _ => (1, false),
    };
    let profile = match (depth > 8, sub) {
        (false, false) => 0,
        (false, true) => 1,
        (true, false) => 2,
        _ => 3,
    };
    [
        1,
        0,
        0,
        0,
        profile,
        51,
        depth << 4 | chroma << 1 | v.tags.full_range as u8,
        v.tags.primaries as u8,
        v.tags.transfer as u8,
        v.tags.matrix as u8,
        0,
        0,
    ]
}
pub fn dimensions(fd: &CMFormatDescription) -> (u32, u32) {
    // SAFETY: video format descriptions only.
    let d = unsafe { CMVideoFormatDescriptionGetDimensions(fd) };
    (d.width.max(0) as u32, d.height.max(0) as u32)
}

// ------------------------------------------------------------------ output formats
/// Output pixel formats to try, best first. The first one the codec produces natively (shared pool) wins; the first entry is the fallback.
pub fn output_formats(codec: &str, v: &VideoDesc) -> Vec<u32> {
    let f = |a: &[u8; 4]| fourcc(a);
    if codec.starts_with("prores_raw") {
        // (the sensor's values and nothing else: what the system would make of them says no space)
        return vec![f(b"bp16")];
    }
    if codec.starts_with("prores_4444") {
        return vec![if v.alpha { f(b"s4as") } else { f(b"sv44") }];
    }
    if codec.starts_with("prores") {
        return vec![f(b"sv22")];
    }
    // (the one that these decoders make: every other one is made of it, with colours between where they were)
    if matches!(codec, "mpeg2" | "mpeg1" | "dv") {
        return vec![f(PACKED), f(b"422v")];
    }
    if v.alpha {
        return vec![f(b"v0a8")];
    }
    if v.chroma == 0 {
        return vec![if v.bit_depth > 8 { f(b"l64r") } else { f(b"BGRA") }];
    }
    let (video, full): (&[u8; 4], &[u8; 4]) = match (v.bit_depth, v.chroma) {
        (0..=8, 422) => (b"422v", b"422f"),
        (0..=8, 444) => (b"444v", b"444f"),
        (0..=8, _) => (b"420v", b"420f"),
        (9..=10, 422) => (b"x422", b"xf22"),
        (9..=10, 444) => (b"x444", b"xf44"),
        (9..=10, _) => (b"x420", b"xf20"),
        (_, 444) => return vec![f(b"sv44")],
        _ => return vec![f(b"sv22")],
    };
    if v.tags.full_range { vec![f(full), f(video)] } else { vec![f(video), f(full)] }
}
/// Cb Y Cr Y, as decoders of tape and discs make them. The renderer takes luma and colours apart (`apart`).
pub const PACKED: &[u8; 4] = b"2vuy";
///
/// `halved`: the stream has half as many lines of colour, each of which the decoder gives twice, also where they are of two fields: they become again what
/// they were.
fn apart(from: &PixelBuffer, halved: bool) -> Result<PixelBuffer> {
    let (w, h) = (from.width(), from.height());
    let mut pb = PixelBuffer::new(w, h, fourcc(if halved { b"420v" } else { b"422v" }))?;
    let (wu, hu) = (w as usize, h as usize);
    pb.map_write_all(|planes| {
        let [luma, chroma] = planes else { bail!("the buffer has other planes") };
        from.map_read(0, |d, row| {
            for y in 0..hu {
                let s = &d[y * row..][..wu / 2 * 4];
                let l = &mut luma.0[y * luma.1..][..wu / 2 * 2];
                if halved && y % 2 == 1 {
                    for (s, l) in s.as_chunks::<4>().0.iter().zip(l.as_chunks_mut::<2>().0) {
                        *l = [s[1], s[3]];
                    }
                    continue;
                }
                let c = &mut chroma.0[if halved { y / 2 } else { y } * chroma.1..][..wu / 2 * 2];
                for ((s, l), c) in s.as_chunks::<4>().0.iter().zip(l.as_chunks_mut::<2>().0).zip(c.as_chunks_mut::<2>().0) {
                    *l = [s[1], s[3]];
                    *c = [s[0], s[2]];
                }
            }
        })
    })??;
    Ok(pb.freeze())
}
pub fn is_full_range(format: u32) -> bool {
    matches!(
        &format.to_be_bytes(),
        b"420f" | b"422f" | b"444f" | b"xf20" | b"xf22" | b"xf44" | b"BGRA" | b"RGhA" | b"RGfA" | b"l64r" | b"bp16" | b"bp64"
    )
}
/// Layout of a decoded buffer; None when the renderer cannot sample it.
/// A picture of RGB (matrix 0) or of video as it is, as decoders give theirs: one frame, at the beginning.
pub fn frame_of(pb: PixelBuffer, matrix: u16) -> Result<VideoFrame> {
    let format = pb.format();
    let layout = layout(format, 0).with_context(|| format!("no picture of the form '{}'", fourcc_str(format)))?;
    let color = FrameColor { matrix: if layout == Layout::Rgba { 0 } else { matrix }, full_range: is_full_range(format), ..Default::default() };
    let planes = planes(&pb)?;
    let (w, h) = (pb.width() as f32, pb.height() as f32);
    Ok(VideoFrame { pb, index: 0, pts: Time::ZERO, dur: Time::SECOND, crop: [0.0, 0.0, w, h], layout, color, planes, concealed: false })
}
pub fn layout(format: u32, bayer: u8) -> Option<Layout> {
    Some(match &format.to_be_bytes() {
        b"420v" | b"420f" => Layout::BiPlanar { chroma_w: 2, chroma_h: 2, bits: 8 },
        b"422v" | b"422f" => Layout::BiPlanar { chroma_w: 2, chroma_h: 1, bits: 8 },
        b"444v" | b"444f" => Layout::BiPlanar { chroma_w: 1, chroma_h: 1, bits: 8 },
        b"x420" | b"xf20" => Layout::BiPlanar { chroma_w: 2, chroma_h: 2, bits: 10 },
        b"x422" | b"xf22" => Layout::BiPlanar { chroma_w: 2, chroma_h: 1, bits: 10 },
        b"x444" | b"xf44" => Layout::BiPlanar { chroma_w: 1, chroma_h: 1, bits: 10 },
        b"sv22" => Layout::BiPlanar { chroma_w: 2, chroma_h: 1, bits: 16 },
        b"sv44" => Layout::BiPlanar { chroma_w: 1, chroma_h: 1, bits: 16 },
        b"s4as" => Layout::BiPlanarAlpha { chroma_w: 1, chroma_h: 1, bits: 16 },
        b"v0a8" => Layout::BiPlanarAlpha { chroma_w: 2, chroma_h: 2, bits: 8 },
        b"BGRA" | b"RGhA" | b"RGfA" | b"l64r" | b"l10r" => Layout::Rgba,
        b"bp16" => Layout::Bayer { pattern: bayer },
        _ => return None,
    })
}
/// Metal views of every plane.
pub fn planes(pb: &PixelBuffer) -> Result<Vec<Tex>> {
    let f = pb.format();
    (0..pb.planes().max(1))
        .map(|i| {
            let m = PixelBuffer::plane_format(f, i).with_context(|| format!("pixel format '{}' cannot be sampled", fourcc_str(f)))?;
            pb.texture(i, m)
        })
        .collect()
}

/// Black picture in a decoder output format.
pub fn black(format: u32, w: u32, h: u32) -> Result<PixelBuffer> {
    let format = if format == fourcc(PACKED) { fourcc(b"422v") } else { format };
    let l = layout(format, 0).context("no output format yet")?;
    let mut pb = PixelBuffer::new(w, h, format)?;
    let full = is_full_range(format);
    let (bits, rgb) = match l {
        Layout::BiPlanar { bits, .. } | Layout::BiPlanarAlpha { bits, .. } => (bits, false),
        _ => (16, true),
    };
    for p in 0..pb.planes().max(1) {
        pb.map_write(p, |d, _| {
            // luma black, chroma neutral, alpha opaque; RGB and Bayer zero
            let code = match (rgb, p) {
                (true, _) => 0u16,
                (_, 0) => {
                    if full {
                        0
                    } else {
                        16 << 8
                    }
                }
                (_, 1) => 128 << 8,
                _ => u16::MAX,
            };
            if bits == 8 {
                d.fill((code >> 8) as u8)
            } else {
                for c in d.as_chunks_mut::<2>().0 {
                    *c = code.to_le_bytes()
                }
            }
        })?;
    }
    Ok(pb.freeze())
}

// ------------------------------------------------------------------ frames
/// Everything about a source that is the same for all of its frames.
#[derive(Clone, Debug)]
pub struct Proto {
    /// Coded size the crop refers to.
    pub coded: (u32, u32),
    pub crop: [f64; 4],
    pub matrix: u16,
    pub siting: u8,
    /// What the container says about alpha.
    pub premultiplied: bool,
    /// Colours have half as many lines as a decoder that packs them gives.
    pub halved: bool,
}
impl Proto {
    pub fn new(v: &VideoDesc) -> Proto {
        let coded = (v.coded_w.max(1), v.coded_h.max(1));
        let matrix = match v.tags.matrix {
            2 | 3 => {
                if coded.1 >= 720 || coded.0 >= 1280 {
                    1
                } else {
                    6
                }
            }
            5 => 6,
            10 => 9,
            m => m,
        };
        Proto { coded, crop: v.clap.unwrap_or([0., 0., coded.0 as f64, coded.1 as f64]), matrix, siting: 0, premultiplied: v.premultiplied, halved: false }
    }
    pub fn frame(&self, pb: PixelBuffer, index: i64, pts: Time, dur: Time) -> Result<VideoFrame> {
        let said = chroma_siting(&pb);
        let pb = if pb.format() == fourcc(PACKED) { apart(&pb, self.halved)? } else { pb };
        let format = pb.format();
        let mut color = FrameColor { matrix: self.matrix, full_range: is_full_range(format), siting: self.siting, ..Default::default() };
        let mut bayer = 0;
        let (w, h) = (pb.width() as f64, pb.height() as f64);
        let (sx, sy) = (w / self.coded.0 as f64, h / self.coded.1 as f64);
        let c = self.crop;
        let mut crop = [c[0] * sx, c[1] * sy, c[2] * sx, c[3] * sy];
        match &format.to_be_bytes() {
            b"bp16" => bayer = raw_parameters(&pb, &mut color, &mut crop),
            b"BGRA" | b"RGhA" | b"RGfA" | b"l64r" => color.matrix = 0,
            b"v0a8" | b"s4as" => color.premultiplied = self.premultiplied || premultiplied(&pb, &format.to_be_bytes() == b"v0a8"),
            _ => {}
        }
        if let Some(s) = said {
            color.siting = s
        }
        // crop that had to move inside the buffer (some files declare apertures larger than the coded size)
        crop[0] = crop[0].clamp(0., w);
        crop[1] = crop[1].clamp(0., h);
        crop[2] = if crop[2] > 0. { crop[2].min(w - crop[0]) } else { w - crop[0] };
        crop[3] = if crop[3] > 0. { crop[3].min(h - crop[1]) } else { h - crop[1] };
        let layout =
            layout(format, bayer).with_context(|| format!("decoder produced unsupported pixel format '{}'", fourcc_str(format)))?;
        let planes = planes(&pb)?;
        Ok(VideoFrame { pb, index, pts, dur, crop: crop.map(|v| v as f32), layout, color, planes, concealed: false })
    }
}
fn attachment(pb: &PixelBuffer, key: &CFString) -> Option<CFRetained<CFType>> {
    // SAFETY: valid buffer and key; the result is retained for us.
    unsafe { pb.cf().attachment(key, std::ptr::null_mut()) }
}
/// 0 left, 1 center, 2 top-left; None when the buffer does not say.
pub fn chroma_siting(pb: &PixelBuffer) -> Option<u8> {
    // SAFETY: constant keys exported by CoreVideo.
    let (k, center, tl, top) = unsafe {
        (
            kCVImageBufferChromaLocationTopFieldKey,
            kCVImageBufferChromaLocation_Center,
            kCVImageBufferChromaLocation_TopLeft,
            kCVImageBufferChromaLocation_Top,
        )
    };
    let v = attachment(pb, k)?;
    let v = v.downcast_ref::<CFString>()?;
    Some(if *v == *tl || *v == *top {
        2
    } else if *v == *center {
        1
    } else {
        0
    })
}
fn premultiplied(pb: &PixelBuffer, default: bool) -> bool {
    // SAFETY: constant keys exported by CoreVideo.
    let (k, p) = unsafe { (kCVImageBufferAlphaChannelModeKey, kCVImageBufferAlphaChannelMode_PremultipliedAlpha) };
    attachment(pb, k).and_then(|v| v.downcast_ref::<CFString>().map(|s| *s == *p)).unwrap_or(default)
}
fn floats(v: Option<CFRetained<CFType>>, n: usize) -> Option<Vec<f32>> {
    let v = v?;
    let d = v.downcast_ref::<CFData>()?.to_vec();
    (d.len() >= n * 4).then(|| d.as_chunks::<4>().0.iter().take(n).map(|c| f32::from_ne_bytes(*c)).collect())
}
/// ProRes RAW attachments: gains [red, 1, blue, overall], camera RGB -> linear Rec.2020 matrix, levels normalized to 16 bits. Returns the Bayer pattern.
fn raw_parameters(pb: &PixelBuffer, c: &mut FrameColor, crop: &mut [f64; 4]) -> u8 {
    // SAFETY: constant keys exported by CoreVideo (macOS 11+).
    let k = unsafe {
        (
            kCVPixelBufferVersatileBayerKey_BayerPattern,
            kCVPixelBufferProResRAWKey_BlackLevel,
            kCVPixelBufferProResRAWKey_WhiteLevel,
            kCVPixelBufferProResRAWKey_WhiteBalanceRedFactor,
            kCVPixelBufferProResRAWKey_WhiteBalanceBlueFactor,
            kCVPixelBufferProResRAWKey_ColorMatrix,
            kCVPixelBufferProResRAWKey_GainFactor,
            kCVPixelBufferProResRAWKey_RecommendedCrop,
            kCVPixelBufferProResRAWKey_WhiteBalanceCCT,
        )
    };
    let num = |key: &CFString| attachment(pb, key).and_then(|v| as_f64(&v));
    let pattern = num(k.0).unwrap_or(0.) as u8 & 3;
    c.matrix = 0;
    c.full_range = true;
    c.raw_levels = [(num(k.1).unwrap_or(0.) / 65535.) as f32, (num(k.2).unwrap_or(65535.) / 65535.) as f32];
    c.raw_gain = [num(k.3).unwrap_or(1.) as f32, 1., num(k.4).unwrap_or(1.) as f32, num(k.6).unwrap_or(1.) as f32];
    c.raw_kelvin = num(k.8).filter(|v| (1000.0..=40_000.0).contains(v)).unwrap_or(0.) as f32;
    if let Some(m) = floats(attachment(pb, k.5), 9) {
        let to_xyz = pn_color::Mat3(std::array::from_fn(|i| m[i] as f64));
        c.raw_matrix = pn_color::Gamut::Rec2020.to_xyz().inverse().mul(&to_xyz).0.map(|v| v as f32)
    }
    if let Some(v) = floats(attachment(pb, k.7), 4) {
        let (w, h) = (pb.width() as f64, pb.height() as f64);
        let cut = |x: f32| x.clamp(0., 256.) as f64;
        let (l, r, t, b) = (cut(v[0]), cut(v[1]), cut(v[2]), cut(v[3]));
        if w > l + r + 64. && h > t + b + 64. {
            *crop = [l, t, w - l - r, h - t - b]
        }
    }
    pattern
}
