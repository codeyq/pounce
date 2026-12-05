//! What every preset of a movie makes of a timeline of 3840 x 2160, written down beside the presets: files are held against this table.
#![allow(dead_code)]

/// id, extension, codec, bits, chroma, width, height, Mb/s (0: a matter of the quality), loudness, colour (primaries, transfer, matrix), sound codec, its bits.
pub type Row = (&'static str, &'static str, &'static str, u8, u16, u32, u32, f64, Option<f64>, [u16; 3], &'static str, u8);
const SDR: [u16; 3] = [1, 1, 1];
const PQ: [u16; 3] = [9, 16, 9];
const HLG: [u16; 3] = [9, 18, 9];
const S: Option<f64> = Some(-14.0);
pub const MOVIES: &[Row] = &[
    // the web
    ("youtube_4k", "mp4", "hevc", 10, 420, 3840, 2160, 68.0, S, SDR, "aac", 0),
    ("youtube_1080", "mp4", "hevc", 10, 420, 1920, 1080, 20.0, S, SDR, "aac", 0),
    ("bilibili_4k", "mp4", "hevc", 10, 420, 3840, 2160, 60.0, S, SDR, "aac", 0),
    ("bilibili_1080", "mp4", "h264", 8, 420, 1920, 1080, 20.0, S, SDR, "aac", 0),
    ("vimeo_4k", "mp4", "hevc", 10, 420, 3840, 2160, 60.0, S, SDR, "aac", 0),
    ("weibo", "mp4", "h264", 8, 420, 1920, 1080, 12.0, S, SDR, "aac", 0),
    ("x_1080", "mp4", "h264", 8, 420, 1920, 1080, 20.0, S, SDR, "aac", 0),
    ("hevc_4k", "mp4", "hevc", 10, 420, 3840, 2160, 0.0, None, SDR, "aac", 0),
    ("h264_4k", "mp4", "h264", 8, 420, 3840, 2160, 60.0, None, SDR, "aac", 0),
    ("h264_1080", "mp4", "h264", 8, 420, 1920, 1080, 20.0, None, SDR, "aac", 0),
    ("av1_10", "mp4", "av1", 10, 420, 3840, 2160, 0.0, None, SDR, "aac", 0),
    ("webm_vp9", "webm", "vp9", 8, 420, 3840, 2160, 0.0, None, SDR, "opus", 0),
    ("hls_1080", "m3u8", "h264", 8, 420, 1920, 1080, 8.0, None, SDR, "aac", 0),
    // upright and square
    ("vertical_1080", "mp4", "hevc", 10, 420, 1080, 1920, 20.0, S, SDR, "aac", 0),
    ("vertical_4k", "mp4", "hevc", 10, 420, 2160, 3840, 60.0, S, SDR, "aac", 0),
    ("portrait_4x5", "mp4", "hevc", 10, 420, 1080, 1350, 16.0, S, SDR, "aac", 0),
    ("square", "mp4", "hevc", 10, 420, 1080, 1080, 14.0, S, SDR, "aac", 0),
    ("youtube_shorts", "mp4", "hevc", 10, 420, 1080, 1920, 20.0, S, SDR, "aac", 0),
    ("tiktok", "mp4", "h264", 8, 420, 1080, 1920, 16.0, S, SDR, "aac", 0),
    ("douyin", "mp4", "h264", 8, 420, 1080, 1920, 16.0, S, SDR, "aac", 0),
    ("instagram_reels", "mp4", "h264", 8, 420, 1080, 1920, 12.0, S, SDR, "aac", 0),
    ("instagram_feed", "mp4", "h264", 8, 420, 1080, 1350, 10.0, S, SDR, "aac", 0),
    ("xiaohongshu", "mp4", "h264", 8, 420, 1080, 1440, 14.0, S, SDR, "aac", 0),
    // (wide as the timeline is)
    ("wechat_channels", "mp4", "h264", 8, 420, 1920, 1080, 10.0, S, SDR, "aac", 0),
    // HDR
    ("hdr10_4k", "mp4", "hevc", 10, 420, 3840, 2160, 85.0, None, PQ, "aac", 0),
    ("hlg_4k", "mp4", "hevc", 10, 420, 3840, 2160, 85.0, None, HLG, "aac", 0),
    ("youtube_hdr", "mp4", "hevc", 10, 420, 3840, 2160, 85.0, S, PQ, "aac", 0),
    ("bilibili_hdr", "mp4", "hevc", 10, 420, 3840, 2160, 60.0, S, PQ, "aac", 0),
    // masters
    ("master_prores", "mov", "prores_422_hq", 0, 0, 3840, 2160, 0.0, None, SDR, "pcm", 24),
    ("master_prores4444", "mov", "prores_4444", 0, 0, 3840, 2160, 0.0, None, SDR, "pcm", 24),
    ("prores_xq", "mov", "prores_4444_xq", 0, 0, 3840, 2160, 0.0, None, SDR, "pcm", 24),
    ("prores_422", "mov", "prores_422", 0, 0, 3840, 2160, 0.0, None, SDR, "pcm", 24),
    ("prores_lt", "mov", "prores_422_lt", 0, 0, 3840, 2160, 0.0, None, SDR, "pcm", 16),
    ("hevc_422", "mov", "hevc", 10, 422, 3840, 2160, 0.0, None, SDR, "pcm", 24),
    ("alpha_prores", "mov", "prores_4444", 0, 0, 3840, 2160, 0.0, None, SDR, "pcm", 24),
    ("alpha_hevc", "mov", "hevc", 8, 420, 3840, 2160, 0.0, None, SDR, "aac", 0),
    // for looking at
    ("prores_proxy", "mov", "prores_422_proxy", 0, 0, 3840, 2160, 0.0, None, SDR, "pcm", 16),
    ("review_720", "mp4", "h264", 8, 420, 1280, 720, 6.0, None, SDR, "aac", 0),
    ("dailies", "mp4", "h264", 8, 420, 1920, 1080, 10.0, None, SDR, "aac", 0),
];
/// Packages for cinemas and masters are folders, not movies: (id, package, how the picture is written, width, height, frames a second, 0: those of the timeline).
/// The sizes of cinemas are those of SMPTE ST 428-1 for flat and scope.
pub const PACKAGES: &[(&str, &str, &str, u32, u32, u32)] = &[
    ("dcp_2k_flat", "dcp", "jpeg2000", 1998, 1080, 24),
    ("dcp_2k_scope", "dcp", "jpeg2000", 2048, 858, 24),
    ("dcp_4k_flat", "dcp", "jpeg2000", 3996, 2160, 24),
    ("imf_j2k", "imf", "jpeg2000", 3840, 2160, 0),
    ("imf_prores", "imf", "prores_422_hq", 3840, 2160, 0),
];
/// A file for every clip, in the kind of its source: (id, codec, sound, frames before and behind).
pub const CLIPS: (&str, &str, &str, u32) = ("source_clips", "prores_422_hq", "pcm24", 12);
