//! Playback at a smaller size asks CineForm for smaller pictures, as it asks ProRes; other codecs and interlaced pictures are asked for whole.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::*;
use std::sync::Arc;

const R: FrameRate = FrameRate::new(24, 1);

/// The size that a plan at playback size `decode` (1, 2, 4) asks the decoder for, of a clip of `codec`.
fn scale(codec: &str, interlaced: bool, decode: u8) -> u8 {
    let mut p = Project::default();
    let v = VideoStream {
        codec: codec.into(),
        width: 64,
        height: 64,
        coded_w: 64,
        coded_h: 64,
        par: 1.0,
        rate: R,
        frames: 240,
        duration: R.from_frame(240),
        bit_depth: 10,
        chroma: 422,
        interlaced,
        ..Default::default()
    };
    let info =
        MediaInfo { video: vec![v], duration: R.from_frame(240), color_space: "rec709".into(), range_hint: -1, ..Default::default() };
    let media = p.add_media(MediaItem { name: "/m".into(), path: "/m".into(), info, ..Default::default() });
    let clip = Clip { id: p.new_id(), media, dur: R.from_frame(24), ..Default::default() };
    let t = Track { id: p.new_id(), clips: vec![Arc::new(clip)], ..Default::default() };
    let s = p.add_sequence(Sequence { width: 64, height: 64, rate: R, video: vec![Arc::new(t)], ..Default::default() });
    let p = Arc::new(p);
    let s = p.seq(s).unwrap().clone();
    let plan = Plan::build(&p, &s, R.from_frame(3), &RenderOpts { decode, ..opts(64, 64) });
    // (the picture and those around it that are read ahead: all of one size)
    let needs = plan.all_needs();
    assert!(!needs.is_empty() && needs.iter().all(|n| n.scale == needs[0].scale), "{codec}: one size");
    needs[0].scale
}

#[test]
fn cineform_is_decoded_smaller_as_prores_is() {
    for decode in [1, 2, 4] {
        assert_eq!(scale("cineform", false, decode), decode, "CineForm at 1/{decode}");
        assert_eq!(scale("prores_422_hq", false, decode), decode, "ProRes at 1/{decode}");
        assert_eq!(scale("h264", false, decode), 1, "H.264 at 1/{decode}");
        assert_eq!(scale("cineform", true, decode), 1, "interlaced CineForm at 1/{decode}");
    }
}
