//! A movie written as an Interoperable Master Package (`pn_dcp::imf`), into a folder `.imf`: pictures of JPEG 2000 (R'G'B' of 12 bits, without
//! loss or within a bit rate) or of ProRes, the mix in stereo, the first subtitles. The writer is that of `dcp.rs`; this file says what goes in.
use crate::*;
use pn_dcp::imf::{Coding, Colour, Settings};

/// The colour system of ST 2067-21 that a movie's tags (H.273) name.
fn colour(s: &WriterSettings) -> Option<Colour> {
    Some(match (s.primaries, s.transfer, s.matrix) {
        (1, 1 | 6 | 13..=15, 1) => Colour::Bt709,
        (9, 1 | 6 | 14 | 15, 9) => Colour::Bt2020,
        (9, 16, 9) => Colour::Bt2100Pq,
        (9, 18, 9) => Colour::Bt2100Hlg,
        (12, 16, _) => Colour::P3Pq,
        _ => return None,
    })
}
fn coding(c: VideoCodec) -> Option<Coding> {
    use VideoCodec::*;
    Some(match c {
        Jpeg2000 => Coding::Jpeg2000,
        Prores422Lt => Coding::ProRes(*b"apcs"),
        Prores422 => Coding::ProRes(*b"apcn"),
        Prores422Hq => Coding::ProRes(*b"apch"),
        Prores4444 => Coding::ProRes(*b"ap4h"),
        Prores4444Xq => Coding::ProRes(*b"ap4x"),
        _ => return None,
    })
}
/// What an IMF master of these settings cannot be, in words. `colours`: the tags are known (they are where the movie is written).
pub fn problem(s: &WriterSettings, colours: bool) -> Option<String> {
    let m = s.imf.as_ref()?;
    if coding(s.codec).is_none() {
        return Some("an IMF master is JPEG 2000 or ProRes (422 LT, 422, 422 HQ, 4444, 4444 XQ): choose one of them as the codec".into());
    }
    if colours && colour(s).is_none() {
        return Some("an IMF master is of BT.709, BT.2020, BT.2100 (PQ, HLG) or P3 D65 PQ: choose such an output".into());
    }
    if s.full_range && s.codec.is_prores() {
        return Some("an IMF master of ProRes has video range; switch full range off".into());
    }
    let set = settings(s, m)?;
    if let Some(p) = set.problem() {
        return Some(p);
    }
    // (before the job knows how long it is, its length is not asked about)
    let set = if m.frames > 0 { set } else { Settings { frames: m.base.as_ref().and_then(|b| pn_dcp::imf::frames(b).ok()).unwrap_or(1), ..set } };
    set.of_base().unwrap_or_else(|e| Some(format!("the package to supplement: {e}")))
}
pub fn settings(s: &WriterSettings, m: &ImfPackage) -> Option<Settings> {
    let title = if m.title.is_empty() { "Untitled".into() } else { m.title.clone() };
    Some(Settings {
        coding: coding(s.codec)?,
        colour: colour(s).unwrap_or(Colour::Bt709),
        seed: pn_dcp::Ids::seed_of(&title),
        title,
        kind: m.kind.clone(),
        rate: (s.rate.num as u32, s.rate.den as u32),
        size: (s.width, s.height),
        frames: m.frames.max(1),
        sample_rate: s.audio_rate,
        channels: s.audio_channels.max(2),
        language: [m.language.as_str(), s.subtitles.first().map_or("", |t| t.language.as_str()), "en"]
            .into_iter()
            .find(|l| !l.is_empty())
            .unwrap_or("en")
            .into(),
        subtitles: super::dcp::cues(s, &m.cues),
        base: m.base.clone(),
        timecode: s.start_timecode.unwrap_or(0),
        issued: pn_dcp::now(),
    })
}
/// Factors of red and blue of the matrix that the renderer made Y'CbCr with (H.273).
pub fn matrix(s: &WriterSettings) -> (f64, f64) {
    match s.matrix {
        9 | 10 => (0.2627, 0.0593),
        5 | 6 => (0.299, 0.114),
        _ => (0.2126, 0.0722),
    }
}
/// `pn_media::package_findings`.
pub fn findings(dir: &Path, others: &[std::path::PathBuf], on: &mut dyn FnMut(u64, u64) -> bool) -> Option<(&'static str, Vec<String>)> {
    if !["ASSETMAP.xml", "ASSETMAP"].iter().any(|n| dir.join(n).is_file()) {
        return None;
    }
    let mut v = pn_dcp::check::watched(dir, !others.is_empty(), on);
    // (a composition of IMF has segments, one of a DCP reels)
    let imf = pn_dcp::imf::is_one(dir);
    if imf {
        v.extend(pn_dcp::imf_check::compositions(dir, others));
    }
    Some((if imf { "imf" } else { "dcp" }, v))
}
