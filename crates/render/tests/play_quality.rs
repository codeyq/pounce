//! What playing gives up to keep its rate (play-perf-mode): drafts are scaled the quick way whatever filter is chosen, and codecs that can are decoded smaller. (How a
//! sensor is read while it plays: fx_develop `detail_is_kept_where_it_was`. When it is given up: engine adaptive.rs.)
mod common;
use common::*;
use pn_base::*;
use pn_render::*;
use std::sync::Arc;

const W: usize = 320;
const H: usize = 180;
fn zoomed(filter: &str, quality: Quality) -> Pic {
    let f = scene_frame(Scene::Chart, W, H);
    let mut s = Setup::new(W as u32, H as u32);
    let schema = pn_model::schemas::clip_video();
    s.clip.video.set_json(schema, "zoom", &serde_json::json!([1.7, 1.7]), None).unwrap();
    s.clip.video.set_json(schema, "filter", &serde_json::json!(filter), None).unwrap();
    let (p, q) = s.build();
    render_at(&p, &q, Time::ZERO, &RenderOpts { quality, ..opts(W as u32, H as u32) }, &move |_: &Need| Some(f.clone()))
}
/// The quality of the scaler: in a file the filter that was chosen, while it plays the quick one for all of them.
#[test]
fn drafts_are_scaled_the_quick_way() {
    let quick = zoomed("bilinear", Quality::High);
    for filter in ["bicubic", "lanczos", "auto"] {
        let (draft, file) = (zoomed(filter, Quality::Draft), zoomed(filter, Quality::High));
        let (d, f) = (psnr(&draft, &quick), psnr(&file, &quick));
        println!("{filter}: a draft is {d:.1} dB from the quick way, a file {f:.1}");
        assert!(d > 60.0 && f < 45.0, "{filter}: a draft is {d:.1} dB from the quick way, a file {f:.1}");
    }
}
/// The quality of the decoder: half and quarter are asked of codecs that can be decoded smaller, of those alone, and only while it plays at them.
#[test]
fn codecs_that_can_are_decoded_smaller() {
    let asked = |codec: &str, decode: u8, raw: bool| {
        let mut s = Setup::new(W as u32, H as u32);
        let m = Arc::make_mut(s.p.media.values_mut().next().unwrap());
        (m.info.video[0].codec, m.info.video[0].raw) = (codec.into(), raw);
        let (p, q) = s.build();
        let plan = Plan::build(&p, &q, Time::ZERO, &RenderOpts { quality: Quality::Draft, decode, ..opts(W as u32, H as u32) });
        assert!(!plan.needs.is_empty(), "{codec}");
        plan.needs[0].scale
    };
    for k in [1u8, 2, 4] {
        assert_eq!((asked("prores_422_hq", k, false), asked("prores_4444", k, false)), (k, k));
        assert_eq!((asked("h264", k, false), asked("hevc", k, false), asked("prores_raw", k, true)), (1, 1, 1));
    }
}
