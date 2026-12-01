//! The platform presets against the table of what the platforms take, and what may be asked of a render in the new formats.
use pn_base::FrameRate;
use pn_engine::export::*;
use pn_engine::job;
use pn_media::VideoCodec::{self, *};
use pn_model::*;

/// id, size, codec, Mb/s, loudness, extension.
const TABLE: &[(&str, u32, u32, VideoCodec, f64, f64, &str)] = &[
    ("youtube_4k", 3840, 2160, Hevc10, 68.0, -14.0, "mp4"),
    ("youtube_shorts", 1080, 1920, Hevc10, 20.0, -14.0, "mp4"),
    ("tiktok", 1080, 1920, H264, 16.0, -14.0, "mp4"),
    ("douyin", 1080, 1920, H264, 16.0, -14.0, "mp4"),
    ("instagram_reels", 1080, 1920, H264, 12.0, -14.0, "mp4"),
    ("instagram_feed", 1080, 1350, H264, 10.0, -14.0, "mp4"),
    ("xiaohongshu", 1080, 1440, H264, 14.0, -14.0, "mp4"),
    ("wechat_channels", 1080, 1920, H264, 10.0, -14.0, "mp4"),
    ("weibo", 1920, 1080, H264, 12.0, -14.0, "mp4"),
    ("bilibili_4k", 3840, 2160, Hevc10, 60.0, -14.0, "mp4"),
    ("bilibili_1080", 1920, 1080, H264, 20.0, -14.0, "mp4"),
    ("bilibili_hdr", 3840, 2160, Hevc10, 60.0, -14.0, "mp4"),
    ("vimeo_4k", 3840, 2160, Hevc10, 60.0, -14.0, "mp4"),
    ("x_1080", 1920, 1080, H264, 20.0, -14.0, "mp4"),
];
#[test]
fn platforms() {
    for (id, w, h, codec, mbps, lufs, ext) in TABLE {
        let s = preset(id).unwrap_or_else(|| panic!("{id}"));
        assert_eq!((s.width, s.height, s.codec, s.bitrate_mbps, s.loudness_lufs), (*w, *h, *codec, *mbps, Some(*lufs)), "{id}");
        let p = job::preset_params(id).unwrap();
        assert_eq!(job::extension(&p), *ext, "{id}");
        assert!(matches!(s.audio, pn_media::AudioCodec::Aac) && s.sample_rate == 48000 && (s.true_peak + 1.0).abs() < 1e-9, "{id}");
        // an upright or a wide timeline: every preset gives a frame that is valid
        for (sw, sh) in [(3840, 2160), (2160, 3840), (1920, 1080)] {
            let q = Sequence { width: sw, height: sh, ..Default::default() };
            assert!(s.problems(&q, ext).is_empty(), "{id}: {:?}", s.problems(&q, ext));
        }
    }
    // ids are part of the file format
    let mut ids: Vec<&str> = PRESETS.iter().map(|p| p.id).collect();
    let n = ids.len();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), n, "two presets of one id");
}
#[test]
fn what_cannot_be_is_said() {
    let seq = Sequence { width: 1920, height: 1080, rate: FrameRate::new(60, 1), ..Default::default() };
    let d = ExportSettings::default;
    for (s, ext, words) in [
        (ExportSettings { alpha: Alpha::Straight, codec: Prores422Hq, ..d() }, "mov", "ProRes 4444"),
        (ExportSettings { alpha: Alpha::Straight, codec: Prores4444, full_range: true, ..d() }, "mov", "video range"),
        (ExportSettings { alpha: Alpha::Straight, codec: Hevc, ..d() }, "mp4", ".mov"),
        (ExportSettings { kind: Kind::Animation, animation: AnimationFormat::Gif, ..d() }, "gif", "at most 50"),
        (ExportSettings { kind: Kind::Animation, alpha: Alpha::Premultiplied, rate: Some(FrameRate::new(25, 1)), ..d() }, "webp", "straight"),
        (ExportSettings { max_cll: 400.0, max_fall: 900.0, ..d() }, "mov", "MaxFALL"),
        (ExportSettings { master_max: 1.0, master_min: 2.0, ..d() }, "mov", "black"),
        (ExportSettings { cover: "/not/there.jpg".into(), ..d() }, "mov", "cover"),
        (ExportSettings { watermark: "/not/there.png".into(), ..d() }, "mov", "watermark"),
        (ExportSettings { burn_top: "{nope}".into(), ..d() }, "mov", "{nope}"),
        (ExportSettings { kind: Kind::Still, mode: Mode::Individual, ..d() }, "png", "individual"),
    ] {
        let p = s.problems(&seq, ext);
        assert!(p.iter().any(|p| p.contains(words)), "{words}: {p:?}");
    }
    assert!(ExportSettings { alpha: Alpha::Premultiplied, codec: Hevc, ..d() }.problems(&seq, "mov").is_empty());
}
