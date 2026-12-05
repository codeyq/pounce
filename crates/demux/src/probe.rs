//! `MediaInfo` assembly.
use crate::*;
use pn_model::{AudioStream, VideoStream};

pub fn probe(path: &Path) -> Result<MediaInfo> {
    let mut c = open(path)?;
    let mut o = MediaInfo { container: c.format.clone(), duration: c.duration, file_size: Reader::open(path)?.len, range_hint: -1, ..Default::default() };
    o.mtime_ns = std::fs::metadata(path).ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos().min(i64::MAX as u128) as i64);
    // of the file that is named, also when there are others of the recording
    o.fingerprint = fingerprint(&Reader::open(path)?);
    let roles: Vec<pn_model::TrackRole> = c.tracks.iter().map(|t| pn_model::TrackRole { track: t.id, role: role(t).into(), codec: t.codec.clone() }).collect();
    if roles.iter().any(|r| !matches!(r.role.as_str(), "picture" | "sound" | "timecode" | "metadata" | "")) {
        o.tracks = roles.into_iter().filter(|r| !r.role.is_empty()).collect();
    }
    for t in &c.tracks {
        match t.kind {
            Kind::Video => o.video.push(video_stream(t)),
            Kind::Audio => o.audio.push(audio_stream(t)),
            Kind::Timecode if o.start_tc.is_none() => {
                if let Some((n, r, d)) = t.timecode {
                    (o.start_tc, o.tc_rate, o.drop_frame) = (Some(n), Some(r), d);
                }
            }
            _ => {}
        }
    }
    // recorded faster than it plays (conformed slow motion)
    if let (Some(v), Some(f)) = (o.video.first(), c.meta.get("x.nikon.fps").or(c.meta.get("x.rdd18.capture_fps")).and_then(|f| f.parse::<f64>().ok())) {
        if f > 0. && (f / v.rate.fps() - 1.).abs() > 0.01 {
            meta::put(&mut c.meta, "capture_fps", vendor::trim_num(f, 3));
        }
    }
    let d = detect(&c, path);
    (o.color_space, o.color_reason, o.color_confidence, o.range_hint) = (d.id.into(), d.reason, d.confidence, d.range_hint);
    o.reel = c.meta.get("reel").cloned().unwrap_or_default();
    if let Some(t) = c.nth(Kind::Video, 0) {
        let l = codec::level_text(t);
        let dv = t.atom("dvvC").or(t.atom("dvcC")).filter(|d| d.len() >= 5).map(|d| format!("{}.{}", d[2] >> 1, d[4] >> 4));
        let kelvin = t.video.as_ref().map_or(0, |v| v.raw_kelvin);
        let dynamic = dynamic::first(&c, t).iter().map(|k| k.id()).collect::<Vec<_>>().join(", ");
        meta::put(&mut c.meta, "video.level", l);
        meta::put(&mut c.meta, "raw.kelvin", if (1000..=40_000).contains(&kelvin) { kelvin.to_string() } else { String::new() });
        meta::put(&mut c.meta, "video.dolby_vision", dv.unwrap_or_default());
        meta::put(&mut c.meta, "video.dynamic_hdr", dynamic);
    }
    meta::put(&mut c.meta, "picture_profile", d.profile);
    let ch = texts::chapters(&c);
    if !ch.is_empty() {
        c.meta.insert("chapters".into(), ch.len().to_string());
    }
    let subs = texts::streams(&c);
    if !subs.is_empty() {
        let words = subs.iter().map(|s| if s.language.is_empty() { s.codec.clone() } else { format!("{} ({})", s.language, s.codec) });
        c.meta.insert("subtitles".into(), words.collect::<Vec<_>>().join(", "));
    }
    // "x." keys are raw detector evidence
    c.meta.retain(|k, _| !k.starts_with("x."));
    o.meta = c.meta;
    Ok(o)
}
/// What a track is there for; "" = nothing that is known.
fn role(t: &Track) -> &'static str {
    let keys = || t.atom("keys").map(|k| String::from_utf8_lossy(k).to_ascii_lowercase()).unwrap_or_default();
    match (t.kind, &t.fourcc) {
        (_, b"dish") => "disparity",
        (_, b"deph") => "depth",
        (Kind::Video, _) if t.video.as_ref().is_some_and(|v| v.spatial) => "spatial picture",
        (Kind::Video, _) => "picture",
        (Kind::Audio, _) if t.audio.as_ref().is_some_and(|a| layout_name(a.layout_tag, a.channels).starts_with("ambisonic")) || t.codec == "apac" => "ambisonic sound",
        (Kind::Audio, _) => "sound",
        (Kind::Timecode, _) => "timecode",
        (Kind::Metadata, b"mebx") if keys().contains("cinematic") => "cinematic metadata",
        (Kind::Metadata, _) => "metadata",
        (Kind::Other, _) if t.video.is_some() && !matches!(t.codec.as_str(), "mjpeg" | "png") => "auxiliary picture",
        _ => "",
    }
}
/// Content id that survives renames and moves: size plus the first and last 64 KB.
pub fn fingerprint(r: &Reader) -> u64 {
    content_id(r.len, |at, n| r.read_some(at, n))
}
fn video_stream(t: &Track) -> VideoStream {
    let ix = frame_index(t);
    let v = t.video.clone().unwrap_or_default();
    let (cw, ch) = v.clap.map_or((v.coded_w as f64, v.coded_h as f64), |c| (c[2], c[3]));
    let par = if v.par.1 > 0 && v.par.0 > 0 { v.par.0 as f64 / v.par.1 as f64 } else { 1.0 };
    let (mut w, mut h) = ((cw * par).round() as u32, ch.round() as u32);
    if v.rotation % 180 == 90 {
        (w, h) = (h, w);
    }
    let bytes: u64 = t.samples.iter().map(|s| s.size as u64).sum();
    let secs = ix.duration.secs();
    VideoStream {
        track: t.id,
        codec: t.codec.clone(),
        profile: v.profile,
        fourcc: bytes::fcc(&t.fourcc),
        width: w,
        height: h,
        coded_w: v.coded_w,
        coded_h: v.coded_h,
        par,
        rotation: v.rotation,
        mirrored: v.mirrored,
        rate: ix.rate,
        vfr: ix.vfr,
        frames: ix.frames.len() as i64,
        duration: ix.duration,
        bit_depth: v.bit_depth,
        chroma: v.chroma,
        alpha: v.alpha,
        interlaced: v.interlaced,
        top_field_first: v.top_field_first,
        intra_only: ix.intra_only,
        spatial: v.spatial,
        stereo: v.stereo.filter(|_| v.spatial),
        projection: v.projection,
        raw: t.codec.starts_with("prores_raw") || matches!(t.codec.as_str(), "braw" | "canon_raw"),
        bitrate: if secs > 0. { bytes as f64 * 8. / secs } else { 0. },
        tags: v.tags,
    }
}
fn audio_stream(t: &Track) -> AudioStream {
    let a = t.audio.clone().unwrap_or_default();
    AudioStream { track: t.id, codec: t.codec.clone(), sample_rate: a.sample_rate.round().clamp(0., 1e9) as u32, channels: a.channels, bit_depth: a.bits.min(255) as u8, duration: t.duration, start: t.start, language: t.language.clone(), layout: if t.codec == "apac" && a.layout_tag >> 16 != 190 { "ambisonic".into() } else { layout_name(a.layout_tag, a.channels) } }
}
/// Friendly channel layout.
pub fn layout_name(tag: u32, ch: u32) -> String {
    let order = |n: u32| (n as f64).sqrt() as u32 - 1;
    match (tag >> 16, ch) {
        // ACN order, SN3D and N3D
        (190, n @ (4 | 9 | 16 | 25 | 36)) => format!("ambisonic {}", order(n)),
        (191, n @ (4 | 9 | 16 | 25 | 36)) => format!("ambisonic {} n3d", order(n)),
        (107, 4) => "ambisonic 1 b-format".into(),
        (_, 1) => "mono".into(),
        (_, 2) => "stereo".into(),
        (_, 3) => "3.0".into(),
        (108 | 132, 4) => "quad".into(),
        (_, 4) => "4 channels".into(),
        (117..=120, 5) => "5.0".into(),
        (121..=124, 6) => "5.1".into(),
        (126..=129 | 143, 8) => "7.1".into(),
        (_, n) => format!("{n} channels"),
    }
}
/// The layout that such a name is of, its channels in the order of film (`layout_name` says the name again).
pub fn layout_of(name: &str, ch: u32) -> u32 {
    let kind = match name {
        n if n.starts_with("ambisonic") => if n.ends_with(" n3d") { 191 } else if n.ends_with(" b-format") { 107 } else { 190 },
        "mono" => 100,
        "stereo" => 101,
        "quad" => 108,
        "5.0" => 117,
        "5.1" => 121,
        "7.1" => 128,
        // (one beside another, and nothing is said of them)
        _ => 147,
    };
    kind << 16 | ch & 0xffff
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn layouts_come_back_by_their_names() {
        for (n, ch) in [("mono", 1), ("stereo", 2), ("3.0", 3), ("quad", 4), ("4 channels", 4), ("5.0", 5), ("5 channels", 5), ("5.1", 6), ("6 channels", 6), ("7.1", 8), ("8 channels", 8), ("16 channels", 16), ("ambisonic 1", 4), ("ambisonic 2 n3d", 9), ("ambisonic 3", 16), ("ambisonic 1 b-format", 4)] {
            assert_eq!(layout_name(layout_of(n, ch), ch), n);
        }
    }
}
