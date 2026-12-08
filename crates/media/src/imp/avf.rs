//! Containers only AVFoundation understands: their compressed samples are copied once into a cache file, which then reads like any movie.
use super::cf::*;
use super::source::{self, Opened};
use objc2::msg_send;
use objc2::rc::Retained;
use objc2_av_foundation::*;
use objc2_core_audio_types::AudioStreamBasicDescription;
use objc2_core_foundation::*;
use objc2_core_media::*;
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};
use pn_base::*;
use pn_demux::{AudioDesc, Container, Framing, Kind, Reader, Sample, Track, VideoDesc};
use pn_model::ColorTags;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::ptr::NonNull;
use std::sync::Arc;

/// What is kept about one track next to its samples. Times are in flicks.
#[derive(Serialize, Deserialize)]
struct Saved {
    video: bool,
    fourcc: [u8; 4],
    codec: String,
    size: (u32, u32),
    par: (u32, u32),
    depth: u8,
    chroma: u16,
    interlaced: bool,
    top_field_first: bool,
    full_range: bool,
    rate: f64,
    channels: u32,
    bits: u32,
    flags: u32,
    bytes_per_frame: u32,
    frames_per_packet: u32,
    cookie: Vec<u8>,
    atoms: Vec<(String, Vec<u8>)>,
    /// (size, pts, dts, duration, sync)
    samples: Vec<(u32, i64, i64, i64, bool)>,
}
#[derive(Serialize, Deserialize)]
struct Index {
    tracks: Vec<Saved>,
}
/// The index goes last into the same file, so that a copy is either complete or absent.
fn index(r: &Reader) -> Result<Index> {
    let tail = r.read_vec(r.len.saturating_sub(8), 8)?;
    let n = u64::from_be_bytes(tail.try_into().unwrap_or_default());
    ensure!(n > 0 && n <= r.len - 8, "no index");
    Ok(serde_json::from_slice(&r.read_vec(r.len - 8 - n, n as usize)?)?)
}
pub fn open(path: &Path) -> Result<Opened> {
    let make = || source::spool(path, ".samples", |w| copy(path, w));
    let mut data = make()?;
    let mut r = Reader::open(&data)?;
    let index = match index(&r) {
        Ok(i) => i,
        Err(e) => {
            logw!("media", "{}: damaged cache file ({e:#}), making it again", data.display());
            std::fs::remove_file(&data)?;
            data = make()?;
            r = Reader::open(&data)?;
            index(&r)?
        }
    };
    let mut tracks: Vec<Track> = vec![];
    let mut at = 0;
    // the clock starts with the first picture
    let zero = index.tracks.iter().filter(|t| t.video).flat_map(|t| t.samples.iter().map(|s| s.1)).min();
    let zero = zero.or(index.tracks.iter().flat_map(|t| t.samples.iter().map(|s| s.1)).min()).unwrap_or(0);
    for (i, s) in index.tracks.into_iter().enumerate() {
        let mut t = track(i as u32 + 1, s, zero, &mut at);
        // (which field comes first is what the pictures say)
        if let (Some(v), Some(x), "mpeg2") = (t.video.as_mut().filter(|v| v.interlaced), t.samples.first(), t.codec.as_str())
            && let Some(upper) = pn_demux::mpeg2_upper_first(&r.read_some(x.offset, x.size.min(1 << 14) as usize))
        {
            v.top_field_first = upper
        }
        tracks.push(t)
    }
    let duration = tracks.iter().map(|t| t.start + t.duration).max().unwrap_or_default();
    let mut c = Container { format: file_ext(&path.to_string_lossy()), reader: r, tracks, meta: BTreeMap::new(), duration, blobs: vec![] };
    c.meta.insert("reader".into(), extension(path).map_or("AVFoundation".into(), |n| format!("{n} (a media extension)")));
    Ok(Opened { c, data: vec![data] })
}
fn track(id: u32, s: Saved, zero: i64, at: &mut u64) -> Track {
    let first = s.samples.iter().map(|x| x.1).min().unwrap_or(zero);
    let end = s.samples.iter().map(|x| x.1 + x.3).max().unwrap_or(first);
    // flicks are too fine for 32-bit durations
    const SCALE: i64 = FLICKS / 8;
    let mut samples = Vec::with_capacity(s.samples.len());
    for (size, pts, dts, dur, sync) in &s.samples {
        samples.push(Sample {
            offset: *at,
            size: *size,
            pts: (pts - first) / 8,
            dts: (dts - first) / 8,
            dur: (dur / 8).clamp(0, u32::MAX as i64) as u32,
            sync: *sync,
        });
        *at += *size as u64
    }
    let video = s.video.then(|| VideoDesc {
        coded_w: s.size.0,
        coded_h: s.size.1,
        par: s.par,
        bit_depth: s.depth,
        chroma: s.chroma,
        interlaced: s.interlaced,
        top_field_first: s.top_field_first,
        tags: ColorTags { full_range: s.full_range, ..Default::default() },
        ..Default::default()
    });
    let audio = (!s.video).then_some(AudioDesc {
        sample_rate: s.rate,
        channels: s.channels,
        bits: s.bits,
        float: s.flags & 1 != 0,
        big_endian: s.flags & 2 != 0,
        signed: s.flags & 4 != 0,
        bytes_per_frame: s.bytes_per_frame,
        frames_per_packet: s.frames_per_packet,
        layout_tag: 0,
        cookie: s.cookie,
    });
    let open_gop = leads(&samples);
    Track {
        id,
        kind: if s.video { Kind::Video } else { Kind::Audio },
        fourcc: s.fourcc,
        codec: s.codec,
        timescale: SCALE,
        samples: Arc::new(samples),
        atoms: s.atoms,
        framing: if matches!(&s.fourcc, b"avc1" | b"hvc1") { Framing::LengthPrefixed } else { Framing::Raw },
        video,
        audio,
        language: String::new(),
        start: Time(first - zero),
        duration: Time(end - first),
        timecode: None,
        meta_head: vec![],
        open_gop,
        desc_runs: vec![],
        joins: vec![],
        nominal_rate: None,
        ts: None,
    }
}
/// First sync sample with pictures after it that are shown before it. Whether they need the GOP before is unknown; starting one GOP earlier is
/// always right, except at the very first one, whose leading pictures count as decodable.
fn leads(s: &[Sample]) -> Option<u32> {
    let mut key = None;
    for (i, x) in s.iter().enumerate() {
        match key {
            _ if x.sync => key = Some(i),
            Some(k) if k > 0 && x.pts < s[k].pts => return Some(k as u32),
            _ => {}
        }
    }
    None
}
#[link(name = "MediaToolbox", kind = "framework")]
unsafe extern "C" {
    /// The readers of professional formats, and those that media extensions bring (MediaToolbox, MTProfessionalVideoWorkflow.h).
    fn MTRegisterProfessionalVideoWorkflowFormatReaders();
}
/// What reads files that Pounce does not: the system, and the media extensions that somebody installed.
pub fn register_readers() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    // SAFETY: documented to be callable any time, once per process.
    ONCE.call_once(|| unsafe { MTRegisterProfessionalVideoWorkflowFormatReaders() });
}
/// The media extension that reads a file, if one does (AVURLAsset.mediaExtensionProperties, macOS 15).
fn extension(path: &Path) -> Option<String> {
    register_readers();
    let url = NSURL::fileURLWithPath(&NSString::from_str(path.to_str()?));
    // SAFETY: plain object construction and getters.
    pn_gpu::autorelease(|| unsafe { AVURLAsset::URLAssetWithURL_options(&url, None).mediaExtensionProperties().map(|p| p.extensionName().to_string()) })
}
fn copy(path: &Path, w: &mut dyn Write) -> Result<()> {
    register_readers();
    let _p = perf::scope("media.avfoundation_copy");
    let text = path.to_str().context("path is not UTF-8")?;
    let url = NSURL::fileURLWithPath(&NSString::from_str(text));
    // SAFETY: constant key; plain object construction.
    let tracks = unsafe {
        let o = NSDictionary::from_slices(&[AVURLAssetPreferPreciseDurationAndTimingKey], &[&*NSNumber::new_bool(true)]);
        let a = AVURLAsset::URLAssetWithURL_options(&url, Some(o.cast_unchecked()));
        #[allow(deprecated)]
        let t = a.tracks();
        (a, t)
    };
    let (asset, tracks) = tracks;
    let mut index = Index { tracks: vec![] };
    for t in tracks.iter() {
        // SAFETY: plain getters.
        let kind = unsafe { t.mediaType() }.to_string();
        if kind != "vide" && kind != "soun" {
            continue;
        }
        match pn_gpu::autorelease(|| one_track(&asset, &t, kind == "vide", w)) {
            Ok(s) if !s.samples.is_empty() => index.tracks.push(s),
            Ok(_) => {}
            Err(e) => logw!("media", "{}: a {kind} track cannot be read: {e:#}", path.display()),
        }
    }
    ensure!(!index.tracks.is_empty(), "AVFoundation finds nothing readable");
    let j = serde_json::to_vec(&index)?;
    w.write_all(&j)?;
    w.write_all(&(j.len() as u64).to_be_bytes())?;
    Ok(())
}
fn error_text(e: Option<Retained<objc2_foundation::NSError>>) -> String {
    e.map_or_else(|| "unknown error".into(), |e| e.localizedDescription().to_string())
}
fn one_track(asset: &AVURLAsset, t: &AVAssetTrack, video: bool, w: &mut dyn Write) -> Result<Saved> {
    // SAFETY: documented call order; adding an output is only done when the reader accepts it (otherwise it would throw).
    let (reader, out) = unsafe {
        let r = AVAssetReader::assetReaderWithAsset_error(asset).map_err(|e| anyhow!("{}", e.localizedDescription()))?;
        let o = AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(t, None);
        o.setAlwaysCopiesSampleData(false);
        ensure!(r.canAddOutput(&o), "not readable");
        r.addOutput(&o);
        ensure!(r.startReading(), "{}", error_text(r.error()));
        (r, o)
    };
    let mut s: Option<Saved> = None;
    while let Some(sb) = next_sample(&out) {
        pn_gpu::autorelease(|| append(&sb, video, &mut s, w))?;
    }
    // SAFETY: plain getter.
    let (status, error) = unsafe { (reader.status(), reader.error()) };
    ensure!(status == AVAssetReaderStatus::Completed, "{}", error_text(error));
    s.context("no samples")
}
fn next_sample(out: &AVAssetReaderTrackOutput) -> Option<CFRetained<CMSampleBuffer>> {
    // SAFETY: called from one thread only, after startReading succeeded; the method returns a +1 reference or null.
    unsafe {
        let p: *mut CMSampleBuffer = msg_send![out, copyNextSampleBuffer];
        own(p)
    }
}
fn append(sb: &CMSampleBuffer, video: bool, s: &mut Option<Saved>, w: &mut dyn Write) -> Result<()> {
    // SAFETY: plain getters on a valid sample buffer.
    let (n, data, fd) = unsafe { (sb.num_samples(), sb.data_buffer(), sb.format_description()) };
    let (Some(data), Some(fd), true) = (data, fd, n > 0) else { return Ok(()) };
    let me = match s {
        Some(s) => s,
        None => s.insert(describe(&fd, video)?),
    };
    // SAFETY: the block buffer is valid; the copy stays inside it and the vector.
    let len = unsafe { data.data_length() };
    let mut bytes = vec![0u8; len];
    // SAFETY: as above.
    check(unsafe { data.copy_data_bytes(0, len, NonNull::new(bytes.as_mut_ptr()).context("empty buffer")?.cast()) }, "copying samples")?;
    // constant-size audio comes as one run
    let run = !video && me.bytes_per_frame > 0 && me.frames_per_packet <= 1;
    let mut at = 0usize;
    for i in 0..if run { 1 } else { n } {
        let mut t = CMSampleTimingInfo { duration: cm_invalid(), presentationTimeStamp: cm_invalid(), decodeTimeStamp: cm_invalid() };
        // SAFETY: index in range, out pointer valid.
        check(unsafe { sb.sample_timing_info(i, NonNull::from(&mut t)) }, "sample timing")?;
        let pts = from_cm(t.presentationTimeStamp).context("sample without a time")?;
        let dts = from_cm(t.decodeTimeStamp).unwrap_or(pts);
        let dur = from_cm(t.duration).unwrap_or_default();
        // SAFETY: index in range.
        let size = if run { len } else { unsafe { sb.sample_size(i) } };
        ensure!(at + size <= len, "inconsistent sample sizes");
        let dur = if run { Time(dur.0.saturating_mul(n as i64)) } else { dur };
        me.samples.push((size as u32, pts.0, dts.0, dur.0, !not_sync(sb, i)));
        at += size
    }
    w.write_all(&bytes[..at])?;
    Ok(())
}
fn not_sync(sb: &CMSampleBuffer, i: isize) -> bool {
    // SAFETY: attachments are an array of dictionaries, one per sample; the key is a constant.
    unsafe {
        let Some(a) = sb.sample_attachments_array(false) else { return false };
        if i >= a.count() {
            return false;
        }
        let d = a.value_at_index(i) as *const CFDictionary;
        let Some(d) = d.as_ref() else { return false };
        let v = d.value((&raw const *kCMSampleAttachmentKey_NotSync).cast()) as *const CFBoolean;
        v.as_ref().is_some_and(|b| b.value())
    }
}
fn describe(fd: &CMFormatDescription, video: bool) -> Result<Saved> {
    // SAFETY: plain getters on a valid description.
    let (subtype, ext) = unsafe { (fd.media_sub_type(), fd.extensions()) };
    let fourcc = subtype.to_be_bytes();
    let mut s = Saved {
        video,
        fourcc,
        codec: codec_id(&fourcc).with_context(|| format!("codec '{}'", pn_gpu::fourcc_str(subtype)))?.into(),
        size: (0, 0),
        par: (1, 1),
        depth: 8,
        chroma: 420,
        interlaced: false,
        top_field_first: true,
        full_range: false,
        rate: 0.,
        channels: 0,
        bits: 0,
        flags: 0,
        bytes_per_frame: 0,
        frames_per_packet: 0,
        cookie: vec![],
        atoms: vec![],
        samples: vec![],
    };
    if video {
        // SAFETY: a video description.
        let d = unsafe { CMVideoFormatDescriptionGetDimensions(fd) };
        s.size = (d.width.max(0) as u32, d.height.max(0) as u32);
        // SAFETY: extensions are a string-keyed dictionary; constant keys.
        unsafe {
            if let Some(e) = ext.map(|e| CFRetained::cast_unchecked::<Dict>(e)) {
                s.interlaced = get_i64(&e, kCMFormatDescriptionExtension_FieldCount) == Some(2);
                s.top_field_first = get_str(&e, kCMFormatDescriptionExtension_FieldDetail)
                    .is_none_or(|f| f.contains("TopFirst") || f.contains("TopLineFirst"));
                if let Some(p) = sub(&e, kCMFormatDescriptionExtension_PixelAspectRatio) {
                    let g = |k| get_i64(&p, k).filter(|v| (1..=100_000).contains(v)).map(|v| v as u32);
                    if let (Some(h), Some(v)) = (
                        g(kCMFormatDescriptionKey_PixelAspectRatioHorizontalSpacing),
                        g(kCMFormatDescriptionKey_PixelAspectRatioVerticalSpacing),
                    ) {
                        s.par = (h, v)
                    }
                }
                if let Some(a) = sub(&e, kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms) {
                    for k in ["avcC", "hvcC", "esds", "vpcC", "av1C"] {
                        if let Some(d) = a.get(&cfstr(k)).and_then(|v| v.downcast_ref::<CFData>().map(|d| d.to_vec())) {
                            s.atoms.push((k.into(), d))
                        }
                    }
                }
            }
        }
        // 4:1:1 and 4:2:2 DV, 4:2:2 MPEG-2 are delivered as the decoder likes
        s.chroma = 420;
        return Ok(s);
    }
    // SAFETY: an audio description; the pointers live as long as it does.
    unsafe {
        let a: &AudioStreamBasicDescription = CMAudioFormatDescriptionGetStreamBasicDescription(fd).as_ref().context("no audio format")?;
        (s.rate, s.channels, s.bits, s.flags) = (a.mSampleRate, a.mChannelsPerFrame, a.mBitsPerChannel, a.mFormatFlags);
        (s.bytes_per_frame, s.frames_per_packet) = (a.mBytesPerFrame, a.mFramesPerPacket);
        let mut n = 0usize;
        let c = CMAudioFormatDescriptionGetMagicCookie(fd, &mut n);
        if !c.is_null() && n > 0 && n < 1 << 20 {
            s.cookie = std::slice::from_raw_parts(c.cast::<u8>(), n).to_vec()
        }
    }
    Ok(s)
}
fn codec_id(f: &[u8; 4]) -> Option<&'static str> {
    Some(match f {
        b"mp1v" | b"mp2v" | b"mp4v" => match f {
            b"mp4v" => "mpeg4",
            _ => "mpeg2",
        },
        b"avc1" => "h264",
        b"hvc1" => "hevc",
        b"dvc " | b"dvcp" | b"dvpp" | b"dv5n" | b"dv5p" => "dv",
        b"jpeg" => "mjpeg",
        b"lpcm" => "pcm",
        b"aac " | b"mp4a" => "aac",
        b".mp1" => "mp1",
        b".mp2" => "mp2",
        b".mp3" => "mp3",
        b"ac-3" => "ac3",
        b"ec-3" => "eac3",
        _ => return None,
    })
}
