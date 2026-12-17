//! Export: settings, presets and the render queue. Decode, GPU render and hardware encode run as a pipeline with bounded in-flight frames.
use crate::damage::{Concealed, Damaged, Ledger};
use crate::framing::Framing;
use crate::job_log::{Line, Logs, What};

pub(crate) mod animation;
mod ahead;
pub mod alone;
pub mod credentials;
pub mod individual;
mod store;
pub mod streams;
mod tempo;
mod through;
pub use streams::problems as stream_problems;
use crate::frames::FrameServer;
use parking_lot::{Condvar, Mutex};
use pn_base::*;
use pn_color::*;
use pn_gpu::*;
use pn_media::*;
use pn_model::*;
use pn_render::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use std::time::{Duration, Instant};

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Movie,
    ImageSequence,
    AudioOnly,
    Still,
    /// Pictures that move, in one file without sound.
    Animation,
}
/// What becomes of places where the timeline is transparent.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Alpha {
    /// They are black.
    #[default]
    None,
    Straight,
    Premultiplied,
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnimationFormat {
    #[default]
    Gif,
    Apng,
    Webp,
    Heics,
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DitherKind {
    #[default]
    Diffusion,
    Ordered,
    None,
}
/// One file for the range, or one for every clip in it.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Single,
    Individual,
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Streams {
    #[default]
    Main,
    Tracks,
    MainAndTracks,
    Buses,
    MainAndBuses,
    /// What tracks are for: dialogue, music, effects, ambience, and the others together.
    Roles,
    MainAndRoles,
}
impl Streams {
    pub fn main(self) -> bool {
        matches!(self, Streams::Main | Streams::MainAndTracks | Streams::MainAndBuses | Streams::MainAndRoles)
    }
}
/// What subtitle tracks of a movie are written as.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmbedAs {
    /// tx3g (mov_text): what players of Apple and most others offer.
    #[default]
    TimedText,
    /// wvtt: WebVTT in MP4.
    Webvtt,
    /// CEA-608 and CEA-708, as broadcasters have them: in the pictures, in ancillary data of MXF, or as a track beside ProRes.
    ClosedCaptions,
}
/// How an MXF file is made (`pn_model::schemas_job::MXF_PATTERNS`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MxfPattern {
    /// Pictures and sound in one file.
    #[default]
    Op1a,
    /// A file for the pictures and one for every stream of sound.
    OpAtom,
}
/// A movie as a file, or as a package of files (`pn_model::schemas_job::PACKAGES`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackageKind {
    #[default]
    None,
    /// A D-Cinema Package: a folder `.dcp` of track files and documents.
    Dcp,
    /// An interoperable master of IMF: a folder `.imf` of the same kind.
    Imf,
    /// What stores take, made of such a master: a film package (`.itmsp`, metadata of film5.3), or one of the Media Manifest Core.
    Film5,
    Mmc,
}
/// The DCP of SMPTE or of Interop (`DCP_STANDARDS`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DcpStandard {
    #[default]
    Smpte,
    Interop,
}
/// A package for cinemas in place of a movie file; its settings have the names of the job's parameters.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DcpJob {
    pub package: PackageKind,
    pub dcp_standard: DcpStandard,
    /// One of `DCP_FORMATS`: 2K or 4K, flat, scope or full.
    pub dcp_format: String,
    /// One of `DCP_KINDS`.
    pub content_kind: String,
    /// Minutes of a reel; 0: one reel.
    pub reel_minutes: i64,
    /// The font file of the subtitles.
    pub subtitle_font: String,
    /// The folder of the package that this one supplements.
    pub base_package: String,
    /// Packages for stores: the folder of the master that they are made of; what a person has from the store: their short name and the film's number;
    /// whether the picture has no burnt-in text.
    pub master_package: String,
    pub store_provider: String,
    pub store_title: String,
    pub store_textless: bool,
    /// A DCP whose pictures, sound and subtitles open with a key delivery message alone.
    pub encrypt: bool,
}
impl Default for DcpJob {
    fn default() -> DcpJob {
        DcpJob {
            package: PackageKind::None,
            dcp_standard: DcpStandard::Smpte,
            dcp_format: "2k_flat".into(),
            content_kind: "feature".into(),
            reel_minutes: 0,
            subtitle_font: String::new(),
            base_package: String::new(),
            master_package: String::new(),
            store_provider: String::new(),
            store_title: String::new(),
            store_textless: true,
            encrypt: false,
        }
    }
}
impl DcpJob {
    /// The job writes a DCP.
    pub fn on(&self) -> bool {
        self.package == PackageKind::Dcp
    }
    /// The job writes an interoperable master.
    pub fn imf(&self) -> bool {
        self.package == PackageKind::Imf
    }
    /// The job makes a package for a store of a master: nothing is rendered.
    pub fn store(&self) -> bool {
        matches!(self.package, PackageKind::Film5 | PackageKind::Mmc)
    }
    /// The container of ST 429-2 Table 1.
    pub fn size(&self) -> (u32, u32) {
        match self.dcp_format.as_str() {
            "2k_scope" => (2048, 858),
            "2k_full" => (2048, 1080),
            "4k_flat" => (3996, 2160),
            "4k_scope" => (4096, 1716),
            "4k_full" => (4096, 2160),
            _ => (1998, 1080),
        }
    }
}
/// What a movie at another rate than its timeline keeps (`pn_model::schemas_job::RATE_CHANGES`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RateChange {
    /// The time: frames are dropped or come twice.
    #[default]
    Time,
    /// The frames: each is shown once, the sound is as much faster or slower (`ExportSettings::pace`).
    Frames,
}
/// `ExportSettings::audio_channels`: a number, and "timeline" for 0.
mod channels {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};
    #[derive(Serialize, Deserialize)]
    #[serde(untagged)]
    enum Said {
        Number(u32),
        Text(String),
    }
    pub fn serialize<S: Serializer>(v: &u32, s: S) -> Result<S::Ok, S::Error> {
        if *v == 0 { s.serialize_str("timeline") } else { s.serialize_u32(*v) }
    }
    pub fn deserialize<'a, D: Deserializer<'a>>(d: D) -> Result<u32, D::Error> {
        match Said::deserialize(d)? {
            Said::Number(n) if n > 0 => Ok(n),
            Said::Text(t) if t == "timeline" => Ok(0),
            Said::Number(n) => Err(D::Error::custom(format!("audio_channels {n}: 1, 2, 6, 8 or \"timeline\""))),
            Said::Text(t) => match pn_model::ChannelFormat::parse(&t).filter(|f| f.of_main()) {
                Some(f) => Ok(f.channels() as u32),
                None => Err(D::Error::custom(format!("audio_channels {t}: 1, 2, 6, 8 or \"timeline\""))),
            },
        }
    }
}
/// What a bit rate means.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RateMode {
    /// An average; without a bit rate the same quality everywhere.
    #[default]
    Variable,
    /// Of every second.
    Constant,
}
/// How a timeline of another shape fills the written frame.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    /// Whole picture, bars around it.
    #[default]
    Fit,
    /// Whole frame, edges cut off.
    Fill,
    /// Distorted.
    Stretch,
    /// The frame keeps the shape of the timeline inside the given size (turned for upright timelines): no bars, nothing cut.
    Inside,
}
/// The node that `matte_of` names, as a renderer takes it (clip, or 0 for the timeline's own grade, and node); None = the picture is rendered.
pub fn matte_of(s: &Sequence, text: &str) -> Result<Option<(Id, Id)>> {
    if text.is_empty() {
        return Ok(None);
    }
    let of = text.strip_prefix("node:").and_then(|t| t.split_once('/')).and_then(|(a, b)| Some((a.parse::<Id>().ok()?, b.parse::<Id>().ok()?)));
    let there = of.filter(|(k, n)| {
        let g = if *k == s.id { s.grade.as_ref() } else { s.clip(*k).and_then(|c| c.grade.as_ref()) };
        g.is_some_and(|g| g.node(*n).is_some())
    });
    let (k, n) = there.with_context(|| format!("matte_of: {text} is not a node of '{}'", s.name))?;
    Ok(Some((if k == s.id { 0 } else { k }, n)))
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExportSettings {
    pub kind: Kind,
    /// Container is chosen from the file extension (.mov/.mp4).
    pub codec: VideoCodec,
    /// 0 = timeline size.
    pub width: u32,
    pub height: u32,
    /// What happens when the written frame has another shape than the timeline.
    pub fit: Fit,
    /// None = timeline rate.
    pub rate: Option<FrameRate>,
    /// What stays when that is not the timeline's: the time, or every frame.
    pub rate_change: RateChange,
    /// Mbit/s; 0 = quality.
    pub bitrate_mbps: f64,
    pub quality: f32,
    pub all_intra: bool,
    pub gop_secs: f32,
    pub b_frames: bool,
    pub rate_control: RateMode,
    /// Of H.264.
    pub profile: pn_media::Profile,
    /// "4.1"; "auto" = the lowest that fits.
    pub level: String,
    /// Width of a pixel over its height.
    pub pixel_aspect: f64,
    /// The encoder takes its time.
    pub best_quality: bool,
    /// Encoders at once: "off", "auto" (as many as the Mac has), or how many.
    pub parallel: String,
    /// Every picture is encoded twice (an average bit rate, one encoder).
    pub two_passes: bool,
    /// MXF: one file, or a file for each track.
    pub mxf_pattern: MxfPattern,
    /// JPEG 2000 and HTJ2K: bits of a sample (8, 10, 12, 16); 0: 10 of films, 12 of pictures.
    pub j2k_bits: u8,
    /// A DCP in place of a movie file.
    #[serde(flatten)]
    pub dcp: DcpJob,
    pub exr_compression: pn_media::ExrCompression,
    /// 32 bits a value.
    pub exr_float: bool,
    /// Output color space id; "" = project output.
    pub color_space: String,
    /// Target of the project it is made for (`trims`); "" = what the timeline is seen for.
    pub target: String,
    pub full_range: bool,
    /// Video range: what lies below black and above white is kept instead of cut off.
    pub excursions: bool,
    /// None = video + audio as available.
    pub video: bool,
    pub audio: AudioCodec,
    pub audio_bitrate_kbps: u32,
    /// Of the main output; 0: as many as it has.
    #[serde(with = "channels")]
    pub audio_channels: u32,
    pub sample_rate: u32,
    pub image_format: ImageFormat,
    pub burn_timecode: bool,
    /// What is drawn on markers is written over the pictures of their times.
    pub burn_annotations: bool,
    pub burn_subtitles: bool,
    /// Watermarks that lie on the timeline are left out.
    pub without_watermark: bool,
    /// Subtitle tracks become text tracks of the movie.
    pub embed_subtitles: bool,
    pub embed_as: EmbedAs,
    /// The subtitle track that is burnt in, shown or not: "" = those that show, "track:12".
    pub burn_track: String,
    /// The version of grades that is rendered, where there is one of that name.
    pub grade_version: String,
    /// Only clips of these roles are seen and heard, between commas (`pn_model::roles`); "" = all.
    pub roles: String,
    /// The node whose key is rendered instead of the picture: "" = none, "node:12/1".
    pub matte_of: String,
    /// Hooks of this Mac that run before and after it, by their names between commas.
    pub hooks: String,
    /// Format of subtitle files beside the result, "" = none.
    pub sidecar: String,
    pub bypass_grades: bool,
    /// Integrated loudness target for a final gain, None = as mixed.
    pub loudness_lufs: Option<f64>,
    /// True-peak limit of a loudness-normalised render, dBTP.
    pub true_peak: f64,
    pub timecode_track: bool,
    pub faststart: bool,
    pub peak_nits: f32,
    pub metadata: Vec<(String, String)>,
    pub use_proxies: bool,
    /// Pictures of the render cache are taken where they prove to be equal.
    pub use_kept: bool,
    /// Camera code values untouched (proxies, transcodes that keep log).
    pub raw: bool,
    /// What happens when media cannot be decoded in places.
    pub damaged: Damaged,
    /// It is not rendered where LUTs, fonts, colour spaces or networks of the project are not on this Mac.
    pub refuse_missing: bool,
    /// Of a timeline of both eyes (`pn_model::schemas_job::EYES`): the eye that a flat picture shows (of HEVC both), one of them, or both in one picture.
    pub eyes: Eyes,
    /// Override H.273 (primaries, transfer, matrix) tags, e.g. to carry the source tags of raw transcodes.
    pub tags: Option<[u16; 3]>,
    pub alpha: Alpha,
    pub animation: AnimationFormat,
    /// How often an animation plays; 0 = for ever.
    pub loops: u32,
    /// Colours of a GIF.
    pub colors: u32,
    pub dither: DitherKind,
    pub mode: Mode,
    /// Individual clips: frames of the source before and after what is used.
    pub handles: u32,
    /// Individual clips: size and rate of their source instead of the timeline's.
    pub source_size: bool,
    pub audio_tracks: Streams,
    /// Language of the main stream, and of others by their names: "zh, Narration=en, A2=ja".
    pub audio_languages: String,
    /// Audio only: the kind of file, and what is in it ("" = the main output, "track:12", "bus:5").
    pub audio_file: pn_media::SoundFormat,
    pub audio_of: String,
    /// Texts over the picture; words in braces are replaced (`burnin::TOKENS`).
    pub burn_top_left: String,
    pub burn_top: String,
    pub burn_top_right: String,
    pub burn_bottom_left: String,
    pub burn_bottom: String,
    pub burn_bottom_right: String,
    pub burn_size: f32,
    /// What the project and its clips write over pictures is written too, where nothing is said here (`pn_model::burns`).
    pub burn_project: bool,
    /// A text, or the path of a picture.
    pub watermark: String,
    pub watermark_position: String,
    /// Per cent of the frame's width.
    pub watermark_size: f32,
    pub watermark_opacity: f32,
    /// The movie (or .m4a file) has the chapters of the timeline.
    pub chapters: bool,
    /// Path of a cover picture.
    pub cover: String,
    /// HDR10 metadata; 0 = measured (light levels) or that of the display the output is made for.
    pub max_cll: f32,
    pub max_fall: f32,
    pub master_max: f32,
    pub master_min: f32,
    pub master_display: pn_media::MasterDisplay,
    /// The pictures of the range go into the movie that is there, from its picture `patch_at` on; everything else of it stays.
    pub patch: bool,
    pub patch_at: i64,
    /// Pictures that nothing has changed are copied from their recording; the others are encoded.
    pub passthrough: bool,
    /// Dynamic HDR metadata in front of every picture: of the sources, of `dynamic_hdr_file`, or made by the system.
    pub dynamic_hdr: crate::dynamic_hdr::Carry,
    pub dynamic_hdr_file: String,
    /// The movie says what an AI did to it (C2PA), signed with a key that is made for it; and how the person wants to be called in it, "" = not at all.
    pub credentials: bool,
    pub credentials_name: String,
    /// It goes into a timeline that ends as this one does (`RenderOpts::unfinished`).
    #[serde(skip)]
    pub unfinished: bool,
    /// Streams of sound of the recording that its timeline shows (`analysis::source_timeline`): they are in the movie as they are, each with all its channels, and
    /// nothing is mixed. Empty: the mix.
    #[serde(skip)]
    pub recorded: Vec<u32>,
    /// What an AI chose of the settings of its job (`RenderJob::by_ai`): the credentials say it of the whole film.
    #[serde(skip)]
    pub by_ai: pn_model::by_ai::ByAi,
}
impl Default for ExportSettings {
    fn default() -> Self {
        ExportSettings {
            kind: Kind::Movie,
            codec: VideoCodec::Hevc10,
            width: 0,
            height: 0,
            fit: Fit::Fit,
            rate: None,
            rate_change: RateChange::Time,
            bitrate_mbps: 0.0,
            quality: 0.75,
            all_intra: false,
            gop_secs: 1.0,
            b_frames: true,
            rate_control: RateMode::Variable,
            profile: Default::default(),
            level: "auto".into(),
            pixel_aspect: 0.0,
            best_quality: false,
            parallel: "off".into(),
            two_passes: false,
            mxf_pattern: MxfPattern::Op1a,
            j2k_bits: 0,
            dcp: DcpJob::default(),
            exr_compression: Default::default(),
            exr_float: false,
            color_space: String::new(),
            target: String::new(),
            full_range: false,
            excursions: false,
            video: true,
            audio: AudioCodec::Aac,
            audio_bitrate_kbps: 320,
            audio_channels: 2,
            sample_rate: 48000,
            image_format: ImageFormat::Png16,
            burn_timecode: false,
            burn_annotations: false,
            burn_subtitles: true,
            without_watermark: false,
            embed_subtitles: false,
            embed_as: EmbedAs::TimedText,
            burn_track: String::new(),
            grade_version: String::new(),
            roles: String::new(),
            matte_of: String::new(),
            hooks: String::new(),
            sidecar: String::new(),
            bypass_grades: false,
            loudness_lufs: None,
            true_peak: -1.0,
            timecode_track: true,
            faststart: true,
            damaged: Damaged::Fail,
            refuse_missing: false,
            eyes: Eyes::Shown,
            peak_nits: 0.0,
            metadata: vec![],
            use_proxies: false,
            use_kept: false,
            raw: false,
            tags: None,
            alpha: Alpha::None,
            animation: AnimationFormat::Gif,
            loops: 0,
            colors: 256,
            dither: DitherKind::Diffusion,
            mode: Mode::Single,
            handles: 0,
            source_size: false,
            audio_tracks: Streams::Main,
            audio_languages: String::new(),
            audio_file: Default::default(),
            audio_of: String::new(),
            burn_top_left: String::new(),
            burn_top: String::new(),
            burn_top_right: String::new(),
            burn_bottom_left: String::new(),
            burn_bottom: String::new(),
            burn_bottom_right: String::new(),
            burn_size: 34.0,
            burn_project: false,
            watermark: String::new(),
            watermark_position: "bottom_right".into(),
            watermark_size: 12.0,
            watermark_opacity: 60.0,
            chapters: false,
            cover: String::new(),
            max_cll: 0.0,
            max_fall: 0.0,
            master_max: 0.0,
            master_min: 0.0,
            master_display: Default::default(),
            patch: false,
            patch_at: 0,
            passthrough: false,
            dynamic_hdr: Default::default(),
            dynamic_hdr_file: String::new(),
            credentials: false,
            credentials_name: String::new(),
            unfinished: false,
            recorded: vec![],
            by_ai: Default::default(),
        }
    }
}
pub struct Preset {
    pub id: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
    pub ext: &'static str,
    /// web, social, hdr, master, review, audio, images.
    pub group: &'static str,
    pub json: &'static str,
}
const fn pre(id: &'static str, en: &'static str, zh: &'static str, ext: &'static str, group: &'static str, json: &'static str) -> Preset {
    Preset { id, en, zh, ext, group, json }
}
pub const PRESETS: &[Preset] = &[
    pre("youtube_4k", "YouTube 4K", "YouTube 4K 视频", "mp4", "web", r#"{"codec":"hevc10","width":3840,"height":2160,"fit":"inside","bitrate_mbps":68,"loudness_lufs":-14}"#),
    pre("youtube_1080", "YouTube 1080p", "YouTube 1080p 视频", "mp4", "web", r#"{"codec":"hevc10","width":1920,"height":1080,"fit":"inside","bitrate_mbps":20,"loudness_lufs":-14}"#),
    pre("bilibili_4k", "Bilibili 4K", "哔哩哔哩 4K", "mp4", "web", r#"{"codec":"hevc10","width":3840,"height":2160,"fit":"inside","bitrate_mbps":60,"loudness_lufs":-14}"#),
    pre("hevc_4k", "H.265 10 bit, high quality", "H.265 10 bit 高质量", "mp4", "web", r#"{"codec":"hevc10","quality":0.78}"#),
    pre("h264_4k", "H.264 4K", "H.264 4K", "mp4", "web", r#"{"codec":"h264","width":3840,"height":2160,"fit":"inside","bitrate_mbps":60}"#),
    pre("h264_1080", "H.264 1080p", "H.264 1080p", "mp4", "web", r#"{"codec":"h264","width":1920,"height":1080,"fit":"inside","bitrate_mbps":20}"#),
    pre("vertical_1080", "Vertical 1080 × 1920", "竖屏 1080 × 1920", "mp4", "social", r#"{"codec":"hevc10","width":1080,"height":1920,"fit":"fill","bitrate_mbps":20,"loudness_lufs":-14}"#),
    pre("vertical_4k", "Vertical 2160 × 3840", "竖屏 2160 × 3840", "mp4", "social", r#"{"codec":"hevc10","width":2160,"height":3840,"fit":"fill","bitrate_mbps":60,"loudness_lufs":-14}"#),
    pre("portrait_4x5", "Portrait 4:5, 1080 × 1350", "竖幅 4:5，1080 × 1350", "mp4", "social", r#"{"codec":"hevc10","width":1080,"height":1350,"fit":"fill","bitrate_mbps":16,"loudness_lufs":-14}"#),
    pre("square", "Square 1080 × 1080", "方形 1080 × 1080", "mp4", "social", r#"{"codec":"hevc10","width":1080,"height":1080,"fit":"fill","bitrate_mbps":14,"loudness_lufs":-14}"#),
    pre("hdr10_4k", "HDR10 4K (PQ)", "HDR10 4K（PQ）", "mp4", "hdr", r#"{"codec":"hevc10","width":3840,"height":2160,"fit":"inside","bitrate_mbps":85,"color_space":"pq","peak_nits":1000}"#),
    pre("hlg_4k", "HLG 4K", "HLG 4K", "mp4", "hdr", r#"{"codec":"hevc10","width":3840,"height":2160,"fit":"inside","bitrate_mbps":85,"color_space":"hlg","peak_nits":1000}"#),
    pre("youtube_hdr", "YouTube 4K HDR (PQ)", "YouTube 4K HDR（PQ）", "mp4", "hdr", r#"{"codec":"hevc10","width":3840,"height":2160,"fit":"inside","bitrate_mbps":85,"color_space":"pq","peak_nits":1000,"loudness_lufs":-14}"#),
    pre("master_prores", "ProRes 422 HQ master", "ProRes 422 HQ 母版", "mov", "master", r#"{"codec":"prores422_hq","audio":"pcm24"}"#),
    pre("master_prores4444", "ProRes 4444 master", "ProRes 4444 母版", "mov", "master", r#"{"codec":"prores4444","audio":"pcm24"}"#),
    pre("prores_xq", "ProRes 4444 XQ", "ProRes 4444 XQ", "mov", "master", r#"{"codec":"prores4444_xq","audio":"pcm24"}"#),
    pre("prores_422", "ProRes 422", "ProRes 422", "mov", "master", r#"{"codec":"prores422","audio":"pcm24"}"#),
    pre("prores_lt", "ProRes 422 LT", "ProRes 422 LT", "mov", "master", r#"{"codec":"prores422_lt","audio":"pcm16"}"#),
    pre("hevc_422", "H.265 4:2:2 10 bit master", "H.265 4:2:2 10 bit 母版", "mov", "master", r#"{"codec":"hevc42210","quality":0.85,"audio":"pcm24"}"#),
    pre("review_720", "Review 720p with timecode", "审片 720p 带时间码", "mp4", "review", r#"{"codec":"h264","width":1280,"height":720,"fit":"inside","bitrate_mbps":6,"burn_timecode":true}"#),
    pre("prores_proxy", "ProRes Proxy", "ProRes Proxy 离线", "mov", "review", r#"{"codec":"prores422_proxy","audio":"pcm16"}"#),
    pre("wav", "WAV 24 bit", "WAV 24 bit", "wav", "audio", r#"{"kind":"audio_only","audio":"pcm24"}"#),
    pre("wav_float", "WAV 32 bit float", "WAV 32 bit 浮点", "wav", "audio", r#"{"kind":"audio_only","audio":"pcm32f"}"#),
    pre("aiff", "AIFF 24 bit", "AIFF 24 bit", "aiff", "audio", r#"{"kind":"audio_only","audio_file":"aiff","audio":"pcm24"}"#),
    pre("m4a", "M4A, AAC 256 kb/s", "M4A，AAC 256 kb/s", "m4a", "audio", r#"{"kind":"audio_only","audio_file":"m4a","audio":"aac","audio_bitrate_kbps":256}"#),
    pre("alac", "M4A, Apple Lossless", "M4A，Apple 无损", "m4a", "audio", r#"{"kind":"audio_only","audio_file":"m4a","audio":"alac"}"#),
    pre("flac", "FLAC 24 bit", "FLAC 24 bit", "flac", "audio", r#"{"kind":"audio_only","audio_file":"flac","audio":"pcm24"}"#),
    pre("exr_acescg", "EXR sequence (ACEScg)", "EXR 序列（ACEScg）", "exr", "images", r#"{"kind":"image_sequence","image_format":"exr","color_space":"acescg"}"#),
    pre("dpx10", "DPX 10 bit sequence", "DPX 10 bit 序列", "dpx", "images", r#"{"kind":"image_sequence","image_format":"dpx10"}"#),
    pre("tiff16", "TIFF 16 bit sequence", "TIFF 16 bit 序列", "tif", "images", r#"{"kind":"image_sequence","image_format":"tiff16"}"#),
    // platforms: what they take without coding it more than once more (sizes, rates and loudness of their own advice)
    pre("youtube_shorts", "YouTube Shorts", "YouTube Shorts 竖屏", "mp4", "social", r#"{"codec":"hevc10","width":1080,"height":1920,"fit":"fill","bitrate_mbps":20,"loudness_lufs":-14}"#),
    pre("tiktok", "TikTok", "TikTok", "mp4", "social", r#"{"codec":"h264","width":1080,"height":1920,"fit":"fill","bitrate_mbps":16,"audio_bitrate_kbps":256,"loudness_lufs":-14}"#),
    pre("douyin", "Douyin", "抖音", "mp4", "social", r#"{"codec":"h264","width":1080,"height":1920,"fit":"fill","bitrate_mbps":16,"audio_bitrate_kbps":256,"loudness_lufs":-14}"#),
    pre("instagram_reels", "Instagram Reels", "Instagram Reels", "mp4", "social", r#"{"codec":"h264","width":1080,"height":1920,"fit":"fill","bitrate_mbps":12,"audio_bitrate_kbps":256,"loudness_lufs":-14}"#),
    pre("instagram_feed", "Instagram feed 4:5", "Instagram 帖子 4:5", "mp4", "social", r#"{"codec":"h264","width":1080,"height":1350,"fit":"fill","bitrate_mbps":10,"audio_bitrate_kbps":256,"loudness_lufs":-14}"#),
    pre("xiaohongshu", "Xiaohongshu 3:4", "小红书 3:4", "mp4", "social", r#"{"codec":"h264","width":1080,"height":1440,"fit":"fill","bitrate_mbps":14,"audio_bitrate_kbps":256,"loudness_lufs":-14}"#),
    pre("wechat_channels", "WeChat Channels", "微信视频号", "mp4", "social", r#"{"codec":"h264","width":1080,"height":1920,"fit":"inside","bitrate_mbps":10,"audio_bitrate_kbps":192,"loudness_lufs":-14}"#),
    pre("weibo", "Weibo 1080p", "微博 1080p", "mp4", "web", r#"{"codec":"h264","width":1920,"height":1080,"fit":"inside","bitrate_mbps":12,"audio_bitrate_kbps":256,"loudness_lufs":-14}"#),
    pre("bilibili_1080", "Bilibili 1080p", "哔哩哔哩 1080p", "mp4", "web", r#"{"codec":"h264","width":1920,"height":1080,"fit":"inside","bitrate_mbps":20,"loudness_lufs":-14}"#),
    pre("bilibili_hdr", "Bilibili 4K HDR (PQ)", "哔哩哔哩 4K HDR（PQ）", "mp4", "hdr", r#"{"codec":"hevc10","width":3840,"height":2160,"fit":"inside","bitrate_mbps":60,"color_space":"pq","peak_nits":1000,"loudness_lufs":-14}"#),
    pre("vimeo_4k", "Vimeo 4K", "Vimeo 4K", "mp4", "web", r#"{"codec":"hevc10","width":3840,"height":2160,"fit":"inside","bitrate_mbps":60,"loudness_lufs":-14}"#),
    pre("x_1080", "X 1080p", "X 1080p", "mp4", "web", r#"{"codec":"h264","width":1920,"height":1080,"fit":"inside","bitrate_mbps":20,"audio_bitrate_kbps":128,"loudness_lufs":-14}"#),
    pre("alpha_prores", "ProRes 4444 with alpha", "ProRes 4444 带 Alpha", "mov", "master", r#"{"codec":"prores4444","audio":"pcm24","alpha":"straight"}"#),
    pre("av1_10", "AV1 10 bit", "AV1 10 位", "mp4", "web", r#"{"codec":"av1_10","quality":0.75,"audio":"aac"}"#),
    pre("webm_vp9", "WebM, VP9 and Opus", "WebM 影片（VP9、Opus）", "webm", "web", r#"{"codec":"vp9","quality":0.75,"audio":"opus","audio_bitrate_kbps":192}"#),
    pre("hls_1080", "HLS 1080p", "HLS 分段 1080p", "m3u8", "web", r#"{"codec":"h264","width":1920,"height":1080,"fit":"inside","bitrate_mbps":8,"gop_secs":2,"audio_bitrate_kbps":192}"#),
    pre("alpha_hevc", "H.265 with alpha", "H.265 带 Alpha", "mov", "master", r#"{"codec":"hevc","quality":0.85,"alpha":"premultiplied"}"#),
    pre("alpha_png", "PNG 16 bit with alpha", "PNG 16 bit 带 Alpha", "png", "images", r#"{"kind":"image_sequence","image_format":"png16","alpha":"straight"}"#),
    pre("alpha_exr", "EXR with alpha (ACEScg)", "EXR 带 Alpha（ACEScg）", "exr", "images", r#"{"kind":"image_sequence","image_format":"exr","color_space":"acescg","alpha":"premultiplied"}"#),
    pre("gif_480", "GIF 480 px", "GIF 480 像素", "gif", "images", r#"{"kind":"animation","animation":"gif","width":480,"rate":"15","audio":"none"}"#),
    pre("webp_720", "Animated WebP 720 px", "动态 WebP 720 像素", "webp", "images", r#"{"kind":"animation","animation":"webp","width":720,"rate":"15","audio":"none"}"#),
    pre("apng_480", "Animated PNG 480 px", "动态 PNG 480 像素", "png", "images", r#"{"kind":"animation","animation":"apng","width":480,"rate":"15","audio":"none"}"#),
    pre("dailies", "Dailies 1080p with names and timecode", "样片 1080p 带名称与时间码", "mp4", "review", r#"{"codec":"h264","width":1920,"height":1080,"fit":"inside","bitrate_mbps":10,"burn_top_left":"{clip}","burn_top_right":"{camera}","burn_bottom_left":"{source_timecode}","burn_bottom_right":"{timecode}","burn_size":26}"#),
    pre("source_clips", "Every clip as ProRes 422 HQ, as it was shot", "逐片段 ProRes 422 HQ（原样）", "mov", "master", r#"{"codec":"prores422_hq","audio":"pcm24","mode":"individual","source_size":true,"bypass_grades":true,"handles":12}"#),
    pre("stems_wav", "Stems, WAV 24 bit", "分轨 WAV 24 bit", "wav", "audio", r#"{"kind":"audio_only","audio":"pcm24","audio_tracks":"main_and_tracks"}"#),
    pre("png16", "PNG 16 bit sequence", "PNG 16 bit 序列", "png", "images", r#"{"kind":"image_sequence","image_format":"png16"}"#),
    // packages for cinemas (SMPTE ST 429-2): 24 frames, 5.1 of 48 kHz
    pre("dcp_2k_flat", "DCP 2K flat", "DCP 2K 遮幅", "dcp", "master", r#"{"package":"dcp","dcp_format":"2k_flat","content_kind":"feature","rate":"24","audio":"pcm24","audio_channels":"timeline","sample_rate":48000}"#),
    pre("dcp_2k_scope", "DCP 2K scope", "DCP 2K 宽银幕", "dcp", "master", r#"{"package":"dcp","dcp_format":"2k_scope","content_kind":"feature","rate":"24","audio":"pcm24","audio_channels":"timeline","sample_rate":48000}"#),
    pre("dcp_4k_flat", "DCP 4K flat", "DCP 4K 遮幅", "dcp", "master", r#"{"package":"dcp","dcp_format":"4k_flat","content_kind":"feature","rate":"24","audio":"pcm24","audio_channels":"timeline","sample_rate":48000}"#),
    // interoperable masters (SMPTE ST 2067-21, RDD 45)
    pre("imf_j2k", "IMF master, JPEG 2000 lossless", "IMF 母版，JPEG 2000 无损", "imf", "master", r#"{"package":"imf","codec":"jpeg2000","content_kind":"feature","audio":"pcm24","audio_channels":"timeline","sample_rate":48000}"#),
    pre("imf_prores", "IMF master, ProRes 422 HQ", "IMF 母版，ProRes 422 HQ", "imf", "master", r#"{"package":"imf","codec":"prores422_hq","content_kind":"feature","audio":"pcm24","audio_channels":"timeline","sample_rate":48000}"#),
];
pub fn preset(id: &str) -> Option<ExportSettings> {
    PRESETS.iter().find(|p| p.id == id).and_then(|p| serde_json::from_str(p.json).ok())
}

impl ExportSettings {
    /// With the channels of the timeline's main output, where the job has as many as that.
    pub fn heard(&self, seq: &Sequence) -> std::borrow::Cow<'_, ExportSettings> {
        if self.audio_channels != 0 {
            return std::borrow::Cow::Borrowed(self);
        }
        std::borrow::Cow::Owned(ExportSettings { audio_channels: seq.main_format.channels() as u32, ..self.clone() })
    }
    /// A package that plays the pictures of another one: it has none of its own, and none are made.
    pub fn supplements(&self) -> bool {
        self.kind == Kind::Movie && (self.dcp.on() || self.dcp.imf()) && !self.dcp.base_package.is_empty()
    }
    /// A package that has the subtitles as text has them not in its pictures too (a track that is named for it is burnt in all the same).
    pub fn carries_subtitles(&self) -> bool {
        self.kind == Kind::Movie && (self.dcp.on() || self.dcp.imf()) && self.embed_subtitles && self.burn_track.is_empty()
    }
    /// Ten times the level; 0 = the lowest that fits.
    pub fn level(&self) -> u8 {
        self.level.parse::<f32>().map_or(0, |v| (v * 10.0).round() as u8)
    }
    /// The language of a package's sound: the main stream's, where the job names it (else the subtitles').
    fn package_language(&self) -> String {
        self.audio_languages.split(',').next().map(str::trim).filter(|l| !l.is_empty() && !l.contains('=')).unwrap_or_default().into()
    }
    /// Encoders that a movie is shared out among.
    pub fn encoders(&self) -> u32 {
        match self.parallel.as_str() {
            _ if self.passes_twice() || self.codec.is_soft() => 1,
            "off" | "" => 1,
            "auto" => pn_media::engines(),
            n => n.parse().unwrap_or(1).clamp(1, 8),
        }
    }
    /// A movie whose rate is the cap of every moment.
    pub fn capped(&self) -> bool {
        self.kind == Kind::Movie && self.rate_control == RateMode::Constant && self.bitrate_mbps > 0.0 && !self.codec.is_prores()
    }
    /// A rate that the encoder of this Mac has to keep: it does not take its time beside it (`best_quality`). One that looks ahead does not keep a constant rate (measured, macOS 27: of 4 Mb/s H.264
    /// makes 11, and up to 55 in a second). The encoders of the processor keep theirs either way.
    pub fn rate_first(&self) -> bool {
        self.capped() && !self.codec.is_soft()
    }
    /// Two passes are for an average bit rate that the encoder can share out.
    pub fn passes_twice(&self) -> bool {
        self.two_passes && !self.codec.is_prores() && !self.codec.is_soft() && self.bitrate_mbps > 0.0 && self.rate_control == RateMode::Variable && self.alpha == Alpha::None
    }
    /// Width and height of a pixel of what is written of a timeline: the job's, else the timeline's. (Pictures and animations have square ones.)
    pub fn par_of(&self, seq: &Sequence) -> (u32, u32) {
        if self.as_timeline() { seq.pixel_aspect() } else { self.par() }
    }
    /// The job says nothing of the shape of pixels.
    pub fn as_timeline(&self) -> bool {
        self.kind == Kind::Movie && self.pixel_aspect == 0.0
    }
    /// Width and height of a pixel, as a file says them.
    pub fn par(&self) -> (u32, u32) {
        let x = self.pixel_aspect;
        if self.kind != Kind::Movie || !x.is_finite() || x <= 0.0 || (x - 1.0).abs() < 1e-4 {
            return (1, 1);
        }
        // the ratios that are meant: 4:3, 10:11 (NTSC), 12:11 and 16:11 (PAL), 40:33, 2:1 ...
        const KNOWN: [(u32, u32); 12] = [(4, 3), (3, 2), (2, 1), (10, 11), (40, 33), (12, 11), (16, 11), (8, 9), (32, 27), (16, 15), (64, 45), (3, 4)];
        if let Some(k) = KNOWN.iter().find(|k| (k.0 as f64 / k.1 as f64 - x).abs() < 6e-4) {
            return *k;
        }
        let (mut a, mut b) = ((x * 10_000.0).round().max(1.0) as u32, 10_000u32);
        while b > 0 {
            (a, b) = (b, a % b);
        }
        ((x * 10_000.0).round() as u32 / a, 10_000 / a)
    }
    /// What an encoder is asked of a movie of a timeline before it is begun.
    pub fn asked(&self, seq: &Sequence) -> WriterSettings {
        let (width, height) = self.frame_size(seq);
        WriterSettings { width, height, rate: self.rate.unwrap_or(seq.rate), audio: AudioCodec::None, ..self.coding() }
    }
    /// What a movie file is told of these settings that does not depend on the timeline.
    pub fn coding(&self) -> WriterSettings {
        WriterSettings {
            codec: self.codec,
            bitrate: (self.bitrate_mbps * 1e6) as u64,
            quality: self.quality,
            gop_secs: self.gop_secs,
            all_intra: self.all_intra,
            b_frames: self.b_frames,
            multi_pass: self.best_quality && !self.rate_first(),
            two_passes: self.passes_twice(),
            constant: self.rate_control == RateMode::Constant,
            profile: self.profile,
            level: self.level(),
            par: self.par(),
            full_range: self.full_range,
            audio: self.audio,
            audio_rate: self.sample_rate,
            audio_bitrate: self.audio_bitrate_kbps * 1000,
            metadata: self.metadata.clone(),
            faststart: self.faststart,
            op_atom: self.mxf_pattern == MxfPattern::OpAtom,
            j2k_bits: self.j2k_bits,
            // (title and frames are known where the movie is written)
            imf: self.dcp.imf().then(|| pn_media::ImfPackage {
                kind: if self.dcp.content_kind.is_empty() { "feature".into() } else { self.dcp.content_kind.clone() },
                language: self.package_language(),
                base: (!self.dcp.base_package.is_empty()).then(|| pn_base::abs_path(&self.dcp.base_package)),
                ..Default::default()
            }),
            dcp: self.dcp.on().then(|| pn_media::DcpPackage {
                interop: self.dcp.dcp_standard == DcpStandard::Interop,
                kind: if self.dcp.content_kind.is_empty() { "feature".into() } else { self.dcp.content_kind.clone() },
                // (the main stream's language, where the job names it; else the subtitles')
                language: self.package_language(),
                font: (!self.dcp.subtitle_font.is_empty()).then(|| pn_base::abs_path(&self.dcp.subtitle_font)),
                base: (!self.dcp.base_package.is_empty()).then(|| pn_base::abs_path(&self.dcp.base_package)),
                ..Default::default()
            }),
            ..Default::default()
        }
    }
}
/// H.273 code points for an output space; 2 (unspecified) for what has none: a claim that is wrong is a wrong picture in other programs.
pub fn tags_for(s: ColorSpace) -> (u16, u16, u16) {
    let p = match s.gamut {
        Gamut::Rec709 => 1,
        Gamut::Rec2020 => 9,
        Gamut::P3D65 => 12,
        Gamut::P3Dci => 11,
        Gamut::Xyz => 10,
        _ => 2,
    };
    let t = match s.tf {
        Transfer::Pq => 16,
        Transfer::Hlg => 18,
        Transfer::Srgb => 13,
        Transfer::Linear => 8,
        Transfer::Gamma26 | Transfer::Dcdm => 17,
        // what a display makes of a Rec.709 or Rec.2020 picture
        Transfer::Rec709Oetf | Transfer::Gamma24 | Transfer::Gamma22 if p != 2 => 1,
        _ => 2,
    };
    // (that of the numbers that are written, whatever the colours are)
    let m = match s.gamut {
        Gamut::Rec2020 => 9,
        _ => 1,
    };
    (p, t, m)
}

/// How the eyes of a movie of a timeline of both lie, as its recordings say it; None: the movie has one picture a frame.
fn both_eyes(p: &Project, seq: &Sequence, s: &ExportSettings) -> Option<pn_model::around::Stereo> {
    if !seq.stereo || !writes_eyes(s) {
        return None;
    }
    let said = seq.video.iter().flat_map(|t| &t.clips).filter_map(|c| p.media.get(&c.media)?.info.video.get(c.stream as usize)?.stereo).next();
    Some(pn_model::around::Stereo { hero: 1, ..said.unwrap_or_default() })
}
/// A movie that can have both eyes in it.
/// The shape of the picture of one eye, as the smallest whole numbers across and down, of a frame that may hold both.
fn eyes_shape(w: u32, h: u32, seq: &Sequence, s: &ExportSettings) -> (u32, u32) {
    let (w, h) = match s.eyes {
        Eyes::SideBySide if seq.stereo => (w / 2, h),
        Eyes::TopBottom if seq.stereo => (w, h / 2),
        _ => (w, h),
    };
    let g = (1..=w.min(h)).rev().find(|k| w % k == 0 && h % k == 0).unwrap_or(1);
    (w / g, h / g)
}
/// What a timeline of both eyes writes into a file (`pn_model::schemas_job::EYES`); by its number, what `RenderOpts::eye` draws.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Eyes {
    #[default]
    Shown,
    Left,
    Right,
    SideBySide,
    TopBottom,
    Anaglyph,
}
impl ExportSettings {
    /// What it writes may be coded by the hardware (work that its caller does, as photos, has the settings of a movie: it may).
    fn on_encoder(&self) -> bool {
        use VideoCodec::*;
        match self.kind {
            Kind::Movie => !matches!(self.codec, Av1 | Av1Ten | Vp9 | Vp9Ten | Jpeg2000 | Htj2k) && !self.codec.is_vc3(),
            Kind::ImageSequence | Kind::Still => self.image_format == ImageFormat::Heic,
            Kind::AudioOnly | Kind::Animation => false,
        }
    }
}
pub fn writes_eyes(s: &ExportSettings) -> bool {
    s.eyes == Eyes::Shown && s.kind == Kind::Movie && matches!(s.codec, VideoCodec::Hevc | VideoCodec::Hevc10) && s.alpha == Alpha::None && !s.passes_twice()
}

/// What a movie cannot say of its colours, in words; None: it says all, or the job says it.
fn untold(id: &str, out: ColorSpace, tags: (u16, u16, u16)) -> Option<String> {
    let what = match (tags.0 == 2 && tags_for(out).0 == 2, tags.1 == 2 && tags_for(out).1 == 2) {
        (true, true) => "primaries and transfer function",
        (true, false) => "primaries",
        (false, true) => "transfer function",
        _ => return None,
    };
    let name = pn_color::find_space(id).map_or(id, |s| s.name);
    Some(format!("the file does not say its {what}: movie files have no code for those of {name}, and nothing is claimed instead. Programs that read it take it for Rec.709 unless they are told"))
}
/// The tags that a movie gets: those of its space, or what the job says instead, one by one (0 = automatic).
fn movie_tags(out: ColorSpace, said: Option<[u16; 3]>) -> (u16, u16, u16) {
    let d = tags_for(out);
    let [a, b, c] = said.unwrap_or_default();
    let or = |x: u16, y: u16| if x == 0 { y } else { x };
    let mx = or(c, d.2);
    (or(a, d.0), or(b, d.1), if matches!(mx, 1 | 5 | 6 | 7 | 9 | 10) { mx } else { 1 })
}

/// Codec, bits and chroma of a movie with this codec, as a probe names them (0: a matter of the codec's name alone).
pub fn coding_of(c: VideoCodec) -> (&'static str, u8, u16) {
    use VideoCodec::*;
    match c {
        H264 => ("h264", 8, 420),
        Hevc => ("hevc", 8, 420),
        Hevc10 => ("hevc", 10, 420),
        Hevc42210 => ("hevc", 10, 422),
        Prores422Proxy => ("prores_422_proxy", 0, 0),
        Prores422Lt => ("prores_422_lt", 0, 0),
        Prores422 => ("prores_422", 0, 0),
        Prores422Hq => ("prores_422_hq", 0, 0),
        Prores4444 => ("prores_4444", 0, 0),
        Prores4444Xq => ("prores_4444_xq", 0, 0),
        Av1 => ("av1", 8, 420),
        Av1Ten => ("av1", 10, 420),
        Vp9 => ("vp9", 8, 420),
        Vp9Ten => ("vp9", 10, 420),
        DnxhrLb | DnxhrSq | DnxhrHq => ("dnxhd", 8, 422),
        DnxhrHqx => ("dnxhd", 10, 422),
        Dnxhr444 => ("dnxhd", 10, 444),
        // (as many bits as the job asks for)
        Jpeg2000 | Htj2k => ("jpeg2000", 0, 422),
    }
}
/// Codec and bits of the sound of a job's file, as a probe names them (0: none to speak of). None: there is no sound in it.
pub fn sound_of(s: &ExportSettings) -> Option<(&'static str, u8)> {
    if s.kind == Kind::AudioOnly {
        match s.audio_file {
            pn_media::SoundFormat::Flac => return Some(("flac", 0)),
            pn_media::SoundFormat::Mp3 => return Some(("mp3", 0)),
            _ => {}
        }
    }
    Some(match if s.kind == Kind::AudioOnly { alone::codec(s) } else { s.audio } {
        AudioCodec::None => return None,
        AudioCodec::Aac => ("aac", 0),
        AudioCodec::Pcm16 => ("pcm", 16),
        AudioCodec::Pcm24 => ("pcm", 24),
        AudioCodec::Pcm32f => ("pcm", 32),
        AudioCodec::Alac => ("alac", 0),
        AudioCodec::Opus => ("opus", 0),
    })
}
/// Primaries, transfer and matrix that a movie of a timeline with these settings says it has.
pub fn tags_of(p: &Project, seq: &Sequence, s: &ExportSettings) -> [u16; 3] {
    let out = pn_color::space(&s.space(p, seq));
    let t = movie_tags(out, s.tags);
    [t.0, t.1, t.2]
}
/// File of frame `n` of an image sequence: "shot.png" and "shot.%04d.png" give "shot.000012.png".
pub fn frame_path(path: &std::path::Path, n: i64) -> PathBuf {
    let (before, after) = frame_name(path);
    path.with_file_name(format!("{before}{n:06}{after}"))
}
/// The frames of a sequence that are there.
pub(crate) fn frames_there(path: &std::path::Path, range: (i64, i64)) -> Vec<(i64, PathBuf)> {
    let (before, after) = frame_name(path);
    let plain = |s: &str| sys::nfc(s).to_lowercase();
    let (before, after) = (plain(&before), plain(&after));
    // volumes may not tell upper from lower case, nor the two ways to write an accent
    let number = |name: &str| -> Option<i64> {
        let n = plain(name);
        let n = n.strip_prefix(&before)?.strip_suffix(&after)?;
        n.bytes().all(|b| b.is_ascii_digit()).then(|| n.parse().ok())?.filter(|i| format!("{i:06}") == n)
    };
    let there = path.parent().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten().map(|e| e.path());
    there.filter_map(|f| Some((number(&f.file_name()?.to_string_lossy()).filter(|n| (range.0..range.1).contains(n))?, f))).collect()
}
/// The pictures of a sequence of this name that are there.
pub fn frames_of(path: &std::path::Path) -> Vec<PathBuf> {
    let mut v = frames_there(path, (0, i64::MAX));
    v.sort();
    v.into_iter().map(|x| x.1).collect()
}
/// The recording of a camera that a job would replace (`pn_media::recorded_by`) and the camera; of an image sequence every frame is looked at.
pub fn original_at(path: &std::path::Path, kind: Kind, range: (i64, i64)) -> Option<(PathBuf, String)> {
    let one = |f: &std::path::Path| pn_media::recorded_by(f).map(|c| (f.to_path_buf(), c));
    if kind != Kind::ImageSequence {
        return one(path);
    }
    let frames: Vec<PathBuf> = frames_there(path, range).into_iter().map(|x| x.1).collect();
    // thousands of frames of an earlier render are read in a moment by several threads
    let (hit, one) = (&Mutex::new(None), &one);
    std::thread::scope(|s| {
        for part in frames.chunks(frames.len().div_ceil(8).max(1)) {
            s.spawn(move || {
                for f in part {
                    if hit.lock().is_some() {
                        return;
                    }
                    if let Some(x) = autorelease(|| one(f)) {
                        *hit.lock() = Some(x)
                    }
                }
            });
        }
    });
    hit.lock().take()
}
/// What was agreed to be replaced when a job was started: the files that were there then, as they were. None: nothing may be replaced.
#[derive(Clone, Debug, Default, PartialEq)]
struct Agreed(Option<std::collections::HashMap<i64, Seen>>, Arc<std::collections::HashMap<PathBuf, Seen>>);
impl Agreed {
    fn now(path: &std::path::Path, kind: Kind, range: (i64, i64)) -> Agreed {
        let files = match kind {
            Kind::ImageSequence => frames_there(path, range).into_iter().filter_map(|(n, f)| Some((n, Seen::of(&f)?))).collect(),
            _ => Seen::of(path).map(|s| (0, s)).into_iter().collect(),
        };
        Agreed(Some(files), Default::default())
    }
    /// Of that only what was named: a file that nobody was asked about is not replaced, whatever came of the settings since.
    fn only(mut self, named: &std::collections::HashSet<Seen>) -> Agreed {
        if let Some(m) = &mut self.0 {
            m.retain(|_, s| named.contains(s))
        }
        Arc::make_mut(&mut self.1).retain(|_, s| named.contains(s));
        self
    }
    /// With all files of the folder as they are: for jobs that write several under names of their own (clips, stems, subtitles). Not with those that the project
    /// uses: nobody can agree to that.
    fn wide(mut self, path: &std::path::Path, p: &Project) -> Agreed {
        use std::os::unix::fs::MetadataExt;
        if self.0.is_some() {
            let id = |f: &std::path::Path| std::fs::metadata(f).ok().map(|m| (m.dev(), m.ino()));
            let used: std::collections::HashSet<(u64, u64)> = p.media.values().flat_map(|m| [&m.path[..], &m.proxy_path]).filter(|f| !f.is_empty()).filter_map(|f| id(std::path::Path::new(f))).collect();
            let there = path.parent().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten().map(|e| e.path());
            self.1 = Arc::new(there.filter(|f| id(f).is_none_or(|i| !used.contains(&i))).filter_map(|f| Some((f.clone(), Seen::of(&f)?))).collect());
        }
        self
    }
    /// For another file beside it.
    pub(crate) fn file(&self, to: &std::path::Path) -> Taken {
        match &self.0 {
            Some(_) => Taken::Only(self.1.get(to).copied()),
            None => Taken::Number,
        }
    }
    /// For a part of it that is a render of its own.
    fn part(&self, to: &std::path::Path, kind: Kind, range: (i64, i64)) -> Agreed {
        if self.0.is_none() {
            return Agreed::default();
        }
        let files = match kind {
            Kind::ImageSequence => (range.0..range.1).filter_map(|n| Some((n, *self.1.get(&frame_path(to, n))?))).collect(),
            _ => self.1.get(to).map(|s| (0, *s)).into_iter().collect(),
        };
        Agreed(Some(files), self.1.clone())
    }
    /// For a movie, sound or still.
    fn whole(&self) -> Taken {
        match &self.0 {
            Some(m) => Taken::Only(m.get(&0).copied()),
            None => Taken::Number,
        }
    }
    /// For a frame: it has its number already, what else is in its place is an error.
    fn frame(&self, n: i64) -> Taken {
        match &self.0 {
            Some(m) => Taken::OnlyOrFail(m.get(&n).copied()),
            None => Taken::Fail,
        }
    }
    /// A frame that came or changed since the job was started.
    fn other(&self, path: &std::path::Path, range: (i64, i64)) -> Option<PathBuf> {
        let m = self.0.as_ref()?;
        frames_there(path, range).into_iter().find(|(n, f)| m.get(n).copied() != Seen::of(f)).map(|x| x.1)
    }
}
fn stays(f: &std::path::Path) -> AnyError {
    anyhow!("{} came or changed after this job was started and is not replaced; start the job again, or choose another name", f.display())
}
fn untouchable((f, camera): (PathBuf, String)) -> AnyError {
    anyhow!("cannot write {}: it is an original, recorded by {camera}; choose another name", f.display())
}
/// Name of the frames of a sequence before and after their number. Only the file name is looked at: folders may contain "%".
fn frame_name(path: &std::path::Path) -> (String, String) {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (stem, ext) = match name.rfind('.').filter(|i| *i > 0) {
        Some(i) => name.split_at(i),
        None => (name.as_str(), ""),
    };
    for (i, _) in stem.match_indices('%') {
        let digits = stem[i + 1..].bytes().take_while(u8::is_ascii_digit).count();
        if stem[i + 1 + digits..].starts_with('d') {
            return (stem[..i].into(), format!("{}{ext}", &stem[i + digits + 2..]));
        }
    }
    (format!("{stem}."), ext.into())
}
/// Names that a job writes into one folder. Volumes may not tell upper from lower case.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Claim {
    dir: PathBuf,
    name: String,
    /// Image sequences: what comes after the number, and the numbers.
    frames: Option<(String, i64, i64)>,
}
impl Claim {
    pub(crate) fn of(path: &std::path::Path, kind: Kind, range: (i64, i64)) -> Claim {
        let dir = path.parent().unwrap_or(std::path::Path::new("/"));
        let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.into());
        // one file, however its name is written
        let plain = |s: &str| sys::nfc(s).to_lowercase();
        let dir = PathBuf::from(plain(&dir.to_string_lossy()));
        if kind == Kind::ImageSequence {
            let (a, b) = frame_name(path);
            return Claim { dir, name: plain(&a), frames: Some((plain(&b), range.0, range.1)) };
        }
        let name = path.file_name().map(|n| plain(&n.to_string_lossy())).unwrap_or_default();
        Claim { dir, name, frames: None }
    }
    pub(crate) fn meets(&self, o: &Claim) -> bool {
        let inside = |one: &str, s: &Claim, after: &str, a: i64, b: i64| {
            let n = one.strip_prefix(&*s.name).and_then(|x| x.strip_suffix(after)).filter(|x| x.len() >= 6);
            n.and_then(|x| x.parse::<i64>().ok()).is_some_and(|n| (a..b).contains(&n))
        };
        self.dir == o.dir
            && match (&self.frames, &o.frames) {
                (None, None) => self.name == o.name,
                (Some((e, a, b)), Some((f, c, d))) => self.name == o.name && e == f && a < d && c < b,
                (Some((e, a, b)), None) => inside(&o.name, self, e, *a, *b),
                (None, Some((e, a, b))) => inside(&self.name, o, e, *a, *b),
            }
    }
}
/// A job: its project and its number there. Work outside of a queue (proxies) belongs to no project.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct JobKey {
    pub project: Arc<str>,
    pub id: Id,
}
/// Audio mixdown source used by the exporter (implemented by the audio integration).
pub trait MixSource: Send {
    /// Interleaved stereo f32 starting at sample position `start`.
    fn render(&mut self, start: i64, out: &mut [f32]) -> Result<()>;
    /// All channels of the main output (`Sequence::main_format`), interleaved.
    fn render_bed(&mut self, _start: i64, _out: &mut [f32]) -> Result<()> {
        bail!("this sound has two channels")
    }
    /// How many those are.
    fn bed_channels(&self) -> usize {
        2
    }
    /// Once this is true, `render` does not wait for media any more and fails.
    fn stop_with(&mut self, _stop: Arc<AtomicBool>) {}
}
pub type MixFactory = Arc<dyn Fn(&ProjectRef, &SequenceRef, u32) -> Result<Box<dyn MixSource>> + Send + Sync>;

/// The mix of a render: at its loudness, with what it was measured to need (gain, ceiling).
pub struct AsWritten {
    f: MixFactory,
    p: ProjectRef,
    seq: SequenceRef,
    rate: u32,
    stop: Option<Arc<AtomicBool>>,
    normal: Option<((f64, f64), crate::loudness::Reached)>,
}
impl AsWritten {
    /// The mix from its beginning on; it can be opened as often as it is needed.
    pub fn open(&self) -> Result<Box<dyn MixSource>> {
        let mut m = (self.f)(&self.p, &self.seq, self.rate)?;
        if let Some(s) = &self.stop {
            m.stop_with(s.clone())
        }
        Ok(match self.normal {
            Some(((gain, ceiling), _)) => Box::new(crate::loudness::Normalised::new(m, self.rate, gain, ceiling)),
            None => m,
        })
    }
    #[allow(clippy::too_many_arguments)]
    fn new(f: MixFactory, p: &ProjectRef, seq: &SequenceRef, range: (i64, i64), s: &ExportSettings, stop: Option<Arc<AtomicBool>>, told: &dyn Fn(f32), go_on: &dyn Fn() -> Result<()>) -> Result<AsWritten> {
        let rate = s.sample_rate;
        let mut out = AsWritten { f, p: p.clone(), seq: seq.clone(), rate, stop, normal: None };
        let Some(target) = s.loudness_lufs else { return Ok(out) };
        let make = || out.open();
        let r = (seq.rate.from_frame(range.0).to_scale(rate as i64), seq.rate.from_frame(range.1).to_scale(rate as i64));
        const PASSES: u32 = 6;
        // loudness, and the true peak as whoever receives the file may measure it
        let measure = |m: &mut dyn MixSource, pass: u32| -> Result<(pn_audio::analysis::measure::Measure, f64)> {
            let mut strict = pn_audio::dsp::strictpeak::StrictPeak::default();
            let stop = std::cell::RefCell::new(None);
            let rp = crate::loudness::measure_with(
                rate,
                r,
                // (as whoever receives it measures it)
                s.audio_channels == 1,
                &mut |at, out| {
                    m.render(at, out)?;
                    if pass > 0 {
                        strict.push(out)
                    }
                    Ok(())
                },
                &|x| told((pass as f32 + x as f32) / PASSES as f32),
                &|| match go_on() {
                    Ok(()) => false,
                    Err(e) => {
                        *stop.borrow_mut() = Some(e);
                        true
                    }
                },
            );
            if let Some(e) = stop.into_inner() {
                return Err(e);
            }
            Ok((rp?.measure, 20.0 * (strict.finish().max(1e-10) as f64).log10()))
        };
        let first = measure(&mut *make()?, 0)?.0;
        // silence stays silence
        let Some(mut gain) = crate::loudness::gain_to(&first, target) else { return Ok(out) };
        let before = target - gain;
        // the limiter takes some loudness away: a little more gain, but a mix is not crushed to meet a number
        let most = gain + 6.0;
        let (mut reached, mut ceiling) = (before, s.true_peak);
        for pass in 1..PASSES {
            let mut m = crate::loudness::Normalised::new(make()?, rate, gain, ceiling);
            let (m, peak) = measure(&mut m, pass)?;
            let d = crate::loudness::gain_to(&m, target).unwrap_or(0.0);
            reached = target - d;
            let next = (gain + d).min(most);
            // the limiter, which has to keep up, does not see all of what lies near the end of the band: by so much it is told to stay lower
            let over = peak - s.true_peak;
            let (there, below) = (d.abs() < 0.1 || (next - gain).abs() < 0.05, over <= 0.02);
            if there && below || pass + 1 == PASSES {
                break;
            }
            if !there {
                gain = next;
            }
            if !below {
                ceiling -= (over + 0.02).min(1.5);
            }
        }
        let done = crate::loudness::Reached { before: before as f32, gain: gain as f32, lufs: reached as f32, target: target as f32 };
        out.normal = Some(((gain, ceiling), done));
        Ok(out)
    }
}

/// What a running job is doing.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    #[default]
    Waiting,
    /// Measuring the mix for loudness normalisation.
    Loudness,
    Rendering,
    /// It has failed: how much of its media is damaged.
    Checking,
}
/// Why a job failed, where there is something to do about it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Cause {
    #[default]
    Other,
    /// Pictures or sound that could not be read.
    Media { media: Vec<Id>, frame: i64 },
    DiskFull,
    NoAccess,
}
impl Cause {
    fn of<T>(r: &Result<T>) -> Cause {
        let Err(e) = r else { return Cause::Other };
        if let Some(u) = e.downcast_ref::<Unread>() {
            return Cause::Media { media: u.media.clone(), frame: u.frame };
        }
        match e.chain().find_map(|c| c.downcast_ref::<std::io::Error>()).map(|e| e.kind()) {
            Some(std::io::ErrorKind::StorageFull) => Cause::DiskFull,
            Some(std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::ReadOnlyFilesystem) => Cause::NoAccess,
            _ => Cause::Other,
        }
    }
    pub fn is_other(&self) -> bool {
        *self == Cause::Other
    }
}
impl ExportSettings {
    /// What is written holds codes beyond those of a signal: a movie of the video range that keeps super-white, pictures of floating numbers.
    pub fn beyond(&self) -> bool {
        if matches!(self.kind, Kind::ImageSequence | Kind::Still) { self.image_format == ImageFormat::Exr } else { self.levels() == Levels::VideoExtended }
    }
    /// Code values of a movie. Camera code values reach beyond white: `raw` keeps them.
    pub fn levels(&self) -> Levels {
        // (a DCP: X'Y'Z' in codes of 0 to 4095, the renderer's full range turned back exactly)
        // (and an interoperable master of JPEG 2000, R'G'B' of QE.2)
        if self.dcp.on() || self.dcp.imf() && self.codec == VideoCodec::Jpeg2000 {
            return Levels::Full;
        }
        match (self.full_range, self.excursions || self.raw) {
            (true, _) => Levels::Full,
            (_, true) => Levels::VideoExtended,
            _ => Levels::Video,
        }
    }
}
/// Media that could not be read while rendering; `frame` < 0: sound.
#[derive(Debug)]
struct Unread {
    media: Vec<Id>,
    frame: i64,
    text: String,
    /// Only damage: `Damaged::Conceal` would get past it.
    concealable: bool,
}
impl std::fmt::Display for Unread {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}
impl std::error::Error for Unread {}
/// The frames of a plan. The decoders of the system fail at times, which is nobody's fault: what is not available is waited for, several times
/// as long as the frames themselves are tried again.
fn had(frames: &crate::frames::Reader, plan: &Plan, frame: i64, p: &Project, rep: &Report) -> Result<crate::frames::FrameSet> {
    let (t, limit) = (Instant::now(), pn_media::patience() * 6);
    loop {
        let mut set = frames.collect_until(plan, Some(&|| rep.ctl.cancelled()));
        rep.ctl.check()?;
        let Some(f) = set.faults.iter_mut().find(|f| f.fault == Fault::Unavailable) else { break Ok(set) };
        let name = p.media.get(&f.media).map_or("?", |m| m.name.as_str());
        if t.elapsed() >= limit {
            f.text = format!("{}; the render waited {:.0} s for it", f.text, t.elapsed().as_secs_f64());
            break Ok(set);
        }
        let text = format!("frame {frame}: waits for a decoder for {name}");
        logw!("export", "{text}: {}", f.text);
        let mut new = false;
        rep.update(|st| {
            new = st.waiting != text;
            st.waiting = text.clone()
        });
        if new {
            rep.log(What::Waits, text)
        }
        std::thread::sleep(Duration::from_millis(200).min(limit / 10));
    }
    .inspect(|_| {
        if t.elapsed() > Duration::from_millis(500) {
            rep.update(|st| st.waiting.clear())
        }
    })
}
/// A film is not delivered without an effect that it has.
pub(crate) fn all_drawn(info: &pn_render::RenderInfo, frame: i64) -> Result<()> {
    crate::drawn(info).map_err(|e| anyhow!("frame {frame}: {e:#}"))
}
/// Fails with what is missing from a frame, or is not what the files hold there (a picture that stands in for damage is nothing to deliver).
fn whole(p: &Project, set: &crate::frames::FrameSet, complete: bool, frame: i64, step: i64, how: Damaged, rep: &Report) -> Result<()> {
    if complete && set.faults.is_empty() {
        return Ok(());
    }
    rep.ctl.check()?;
    let concealable = complete && set.faults.iter().all(|f| f.shown);
    if concealable && how == Damaged::Conceal {
        let mut l = rep.ledger.lock();
        set.faults.iter().for_each(|f| l.picture(p, frame, step, f));
        return Ok(());
    }
    let mut media: Vec<Id> = vec![];
    for f in &set.faults {
        if !media.contains(&f.media) {
            media.push(f.media);
        }
    }
    let Some(first) = set.faults.first() else { bail!("frame {frame} could not be rendered completely; see the log") };
    let names: Vec<&str> = media.iter().take(3).map(|i| p.media.get(i).map_or("?", |m| m.name.as_str())).collect();
    let what = match first.fault {
        Fault::Missing => "is missing",
        Fault::NotMounted => "is not available (its volume is not mounted)",
        Fault::Forbidden => "must not be read (no permission)",
        Fault::Unreadable => "cannot be read",
        Fault::Damaged => "is damaged",
        Fault::Decoder => "cannot be decoded",
        Fault::Unavailable => "is not available",
        Fault::Late | Fault::Cancelled => "was not decoded in time",
    };
    let text = format!("frame {frame}: {} {what} ({})", names.join(", "), first.text);
    Err(anyhow!(Unread { media, frame, text, concealable }))
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct JobStatus {
    pub id: Id,
    pub name: String,
    pub path: String,
    pub state: JobState,
    pub stage: Stage,
    pub paused: bool,
    pub progress: f32,
    pub fps: f64,
    pub frames_done: i64,
    pub frames_total: i64,
    pub elapsed: f64,
    pub eta: f64,
    pub error: String,
    #[serde(skip_serializing_if = "Cause::is_other")]
    pub cause: Cause,
    pub size: u64,
    /// What loudness normalisation came to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub normalised: Option<crate::loudness::Reached>,
    /// Content light level of a PQ movie, as it stands in its metadata.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub light: Option<crate::light::Light>,
    /// What the movie holds of a constant rate (of several, the one that was farthest over it).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rate: Option<pn_media::Held>,
    /// What is not as it was asked for although the job is done.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    /// Clips rendered as files of their own: those that were written. (Whoever is called around a job is told of every file that it writes, `told`.)
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// Done: places where something stands in for damaged media. Failed because of damage: how much of it there is.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub damage: Vec<Concealed>,
    /// There may be more than `damage` lists.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub damage_partial: bool,
    /// File that lists the damage of a finished render.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub damage_report: String,
    /// It failed only because media is damaged: it can be delivered with `damaged` = conceal.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub can_conceal: bool,
    /// What it waits for at the moment, when that is not its own work.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub waiting: String,
    /// uuid and name of the project that queued it.
    pub project: String,
    pub project_name: String,
    /// Unix seconds when it ended.
    pub ended: i64,
    /// Frames that were taken from the render cache.
    #[serde(skip_serializing_if = "is_zero")]
    pub kept_frames: i64,
    /// Frames that were taken over from their recordings as they are coded.
    #[serde(skip_serializing_if = "is_zero")]
    pub copied_frames: i64,
    /// Nobody waits for it (proxies): it lets others go first, and waits while somebody plays.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub background: bool,
    /// It waits while somebody plays or records ("pause on foreground activity") or everything is paused; `render op=resume` lets it go on meanwhile.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub held: Option<crate::background::Why>,
    /// The chapters of what it renders, from its beginning, as the timeline had them when it was queued (`chapters`). Of this session.
    #[serde(skip)]
    pub chapters: Vec<(Time, String)>,
    /// It wrote photos (a job of photos, `begin_work`): what a film of the same job made is no result of it, nor this of a film. A version before 8 writes
    /// none of it, also where it rendered a job of photos as the film that it shows.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub photos: bool,
}
fn is_zero(n: &i64) -> bool {
    *n == 0
}
impl JobStatus {
    pub fn key(&self) -> JobKey {
        JobKey { project: if self.id > OWN { "".into() } else { self.project.as_str().into() }, id: self.id }
    }
    pub fn live(&self) -> bool {
        matches!(self.state, JobState::Queued | JobState::Running)
    }
    /// Its render was cancelled or failed: it writes nothing until somebody starts it again.
    pub fn stopped(&self) -> bool {
        matches!(self.state, JobState::Cancelled | JobState::Failed)
    }
    /// Delivered, with something in the place of damaged media.
    pub fn done_with_damage(&self) -> bool {
        self.state == JobState::Done && !self.damage.is_empty()
    }
}
/// Lines of the log that the window says in its own words: resumed while somebody plays or records, cancelled before it began.
pub const THROUGH: &str = "goes on while somebody plays or records";
pub const UNBEGUN: &str = "before it was started";
/// A line of the log: it stands still, for the Mac goes to sleep (and how long it stood, and why it goes on, when it does: `Exporter::wake`).
pub const ASLEEP: &str = "the Mac goes to sleep";
/// A time as hours, minutes and seconds: 1:02:03, 2:03.
pub fn hms(d: Duration) -> String {
    let s = d.as_secs_f64().round() as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}
/// Switches of a running job.
#[derive(Default)]
struct Ctl {
    cancel: Arc<AtomicBool>,
    pause: AtomicBool,
    /// Nobody waits for it.
    background: AtomicBool,
    /// Somebody waits for what comes after it.
    hurry: AtomicBool,
    /// Nanoseconds spent paused.
    idle: AtomicU64,
    /// The Mac sleeps, or is about to (`Exporter::rest`).
    asleep: Arc<AtomicBool>,
    /// It has an encoder, which it leaves by itself before it stands still (`stands`, `stand`): `check` does not wait then.
    encodes: AtomicBool,
    /// It stands still with nothing in an encoder.
    rests: AtomicBool,
    /// What a person does in the foreground.
    front: Arc<Front>,
    /// How fast proxies may go.
    pace: Arc<crate::background::Own>,
    /// The person let it go on while they play or record.
    through: AtomicBool,
    /// The person let it go on while everything is paused: which pause that was (`Front::paused`).
    let_by: AtomicU64,
    /// It stands still at this moment, with nothing in an encoder: nobody has to wait for it.
    still: AtomicBool,
    /// What it waits for at this moment.
    held: Mutex<Option<crate::background::Why>>,
}
/// What a person does in the foreground (plays, records), and whether all work in the background is paused: renders of the queue wait for it ("at low priority; pause on
/// foreground activity"), unless the person lets one go on (`Exporter::pause` off). Told by the engine (`background::connect`); nobody tells it: nothing waits.
#[derive(Default)]
pub(crate) struct Front {
    now: Mutex<Option<Arc<dyn Fn() -> Option<crate::background::Why> + Send + Sync>>>,
    paused: Mutex<Option<Arc<dyn Fn() -> u64 + Send + Sync>>>,
    ex: Mutex<std::sync::Weak<Exporter>>,
}
impl Front {
    fn now(&self) -> Option<crate::background::Why> {
        let f = self.now.lock().clone();
        f.and_then(|f| f())
    }
    /// The number of the pause of everything that lasts; 0: there is none.
    fn paused(&self) -> u64 {
        let f = self.paused.lock().clone();
        f.map_or(0, |f| f())
    }
}
impl Ctl {
    /// What it stands still for by itself: everything is paused, or somebody plays or records; not where the person let this one go on.
    fn kept(&self) -> Option<crate::background::Why> {
        if self.paused_with_all() {
            return Some(crate::background::Why::Paused);
        }
        // (one that nobody waits for goes by its pace)
        if self.background.load(Acquire) || self.through.load(Acquire) { None } else { self.front.now() }
    }
    /// Everything is paused, and the person did not let this one go on.
    fn paused_with_all(&self) -> bool {
        let all = self.front.paused();
        all != 0 && self.let_by.load(Acquire) != all
    }
    fn stands_while(&self, f: impl FnOnce()) {
        self.still.store(true, Release);
        f();
        self.still.store(false, Release)
    }
    /// Waits while paused, while the Mac sleeps and while a person plays or records; an error when cancelled. One that has frames in an encoder waits only
    /// where it has given them back (`stand`): no long wait, cancel or quit finds a compression session with frames in flight (docs/WORKING.md 1).
    fn check(&self) -> Result<()> {
        let t = Instant::now();
        if !self.encodes.load(Acquire) {
            self.wait()
        } else if self.background.load(Acquire) && self.pace.get(pace::Class::Proxies) != pace::Pace::Hold {
            // (a gentle pace is a short rest between two pictures; one that holds them back is waited for where nothing is in the encoder)
            self.breathe()
        }
        self.idle.fetch_add(t.elapsed().as_nanos() as u64, Relaxed);
        ensure!(!self.cancel.load(Acquire), "cancelled");
        Ok(())
    }
    fn cancelled(&self) -> bool {
        self.cancel.load(Acquire)
    }
    fn wait(&self) {
        if self.asleep.load(Acquire) {
            self.rest()
        }
        self.yield_to_front();
        if self.pause.load(Acquire) {
            self.rests.store(true, Release);
            self.stands_while(|| {
                while self.pause.load(Acquire) && !self.cancel.load(Acquire) {
                    std::thread::sleep(Duration::from_millis(20));
                }
            });
            self.rests.store(false, Release)
        }
        if self.background.load(Acquire) {
            if self.pace.get(pace::Class::Proxies) == pace::Pace::Hold {
                self.stands_while(|| self.breathe())
            } else {
                self.breathe()
            }
        }
    }
    fn breathe(&self) {
        self.pace.breathe(pace::Class::Proxies, &|| self.cancelled() || self.hurry.load(Acquire));
    }
    /// It would stand still now (`check`): the Mac sleeps, it is paused, a person plays or records, or (nobody waits for it) its pace holds it back. Asked
    /// once a picture.
    fn stands(&self) -> bool {
        let background = self.background.load(Acquire);
        let held_back = || background && !self.hurry.load(Acquire) && self.pace.get(pace::Class::Proxies) == pace::Pace::Hold;
        !self.cancelled() && (self.asleep.load(Acquire) || self.pause.load(Acquire) || held_back() || self.kept().is_some())
    }
    /// With nothing in an encoder any more: stands still for as long as `check` would.
    fn stand(&self) {
        let t = Instant::now();
        self.wait();
        self.idle.fetch_add(t.elapsed().as_nanos() as u64, Relaxed);
    }
    /// While a person plays or records, or everything is paused, a render of the queue stands still between two frames (proxies wait by their pace); what it waits for is told.
    fn yield_to_front(&self) {
        loop {
            // (the Mac that sleeps is looked after by `rest`)
            let free = self.cancelled() || self.asleep.load(Acquire);
            let w = if free { None } else { self.kept() };
            self.still.store(w.is_some(), Release);
            if std::mem::replace(&mut *self.held.lock(), w) != w {
                if let Some(x) = self.front.ex.lock().upgrade() {
                    x.tell()
                }
            }
            if w.is_none() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20))
        }
    }
    /// Until the Mac is awake again.
    fn rest(&self) {
        self.rests.store(true, Release);
        self.stands_while(|| {
            while self.asleep.load(Acquire) && !self.cancel.load(Acquire) {
                std::thread::sleep(Duration::from_millis(20));
            }
        });
        self.rests.store(false, Release)
    }
}
struct Job {
    st: JobStatus,
    seq: SequenceRef,
    project: ProjectRef,
    range: (i64, i64),
    set: ExportSettings,
    /// What of that which is there may be replaced.
    agreed: Agreed,
    claim: Claim,
    ctl: Arc<Ctl>,
    /// Order of arrival.
    n: u64,
    /// Who brought it into the state that it has; empty: the queue by itself.
    by: String,
    /// Who asked for it.
    of: String,
    /// Who chose where its files go, and whether they are an agent's.
    hand: (ground::Hand, u64),
    /// Work that its caller does in its place (`begin_work`), until it runs.
    work: Option<Work>,
}
impl Job {
    fn works(&self) -> bool {
        self.st.state == JobState::Running && !self.ctl.still.load(Acquire)
    }
    /// Its state, with what it waits for at this moment.
    fn status(&self) -> JobStatus {
        let mut st = self.st.clone();
        use crate::background::Why;
        st.held = match st.state {
            _ if st.paused => None,
            // (nothing begins or goes on while the Mac sleeps)
            JobState::Queued | JobState::Running if self.ctl.asleep.load(Acquire) => Some(Why::Asleep),
            // (one that nobody waits for waits by its pace, before it is begun too)
            JobState::Queued | JobState::Running if st.background => self.ctl.pace.held(pace::Class::Proxies).filter(|_| !self.ctl.hurry.load(Acquire)).or(*self.ctl.held.lock()),
            JobState::Running => *self.ctl.held.lock(),
            _ => None,
        };
        if let (Some(w), true) = (st.held, st.waiting.is_empty()) {
            let why = match w {
                Why::Recording => "while something is recorded",
                Why::Playing => "while somebody plays",
                Why::Paused => "while the work in the background is paused",
                Why::Hot => "until this Mac is cooler",
                Why::Battery => "until this Mac has its power supply",
                Why::LowPower => "while this Mac saves energy",
                Why::Asleep => "while this Mac sleeps",
                Why::Rendering | Why::Other => "for what is wanted more",
            };
            st.waiting = format!("waits {why}{}", if st.background { "" } else { "; render op=resume lets it go on meanwhile" })
        }
        st
    }
}
/// Work of a job of the queue that its caller does (photos): run when its turn comes, as a render is. Says how far it is by `Doing`.
pub type Work = Box<dyn FnOnce(&Doing) -> Result<WorkDone> + Send>;
/// What work tells, and is told, while it runs.
pub struct Doing<'a> {
    rep: &'a Report<'a>,
    ctl: &'a Ctl,
}
impl Doing<'_> {
    /// So much of it is done (0..1).
    pub fn progress(&self, part: f64) {
        let e = self.rep.t0.elapsed().as_secs_f64() - self.ctl.idle.load(Relaxed) as f64 * 1e-9;
        let part = part.clamp(0.0, 1.0);
        self.rep.update(|st| {
            st.stage = Stage::Rendering;
            st.progress = part as f32;
            st.frames_done = (part * st.frames_total as f64).floor() as i64;
            st.elapsed = e;
            st.fps = st.frames_done as f64 / e.max(1e-3);
            st.eta = if part > 0.0 { e * (1.0 - part) / part } else { 0.0 }
        })
    }
    /// It was cancelled; while it is paused this waits.
    pub fn cancelled(&self) -> bool {
        self.ctl.check().is_err()
    }
    /// What is not as it was asked for although it goes on.
    pub fn warn(&self, w: &[String]) {
        self.rep.warn(w)
    }
    /// The files that it has written so far: known also when it is cancelled or fails, and its own to write again.
    pub fn wrote(&self, files: Vec<String>) {
        self.rep.update(|st| st.files = files)
    }
}
/// What work has made.
#[derive(Clone, Debug, Default)]
pub struct WorkDone {
    pub files: Vec<String>,
    pub bytes: u64,
    pub warnings: Vec<String>,
}
/// Reports of a running job.
struct Report<'a> {
    ex: &'a Exporter,
    key: &'a JobKey,
    t0: Instant,
    ctl: &'a Ctl,
    /// What stands in for damaged media.
    ledger: Mutex<Ledger>,
    /// Frames of the parts before this one, and of all of them (0 = there is one part).
    part: Mutex<(i64, i64)>,
    /// The other files of the folder that may be replaced, as they were.
    beside: Arc<std::collections::HashMap<PathBuf, Seen>>,
    /// What it was asked of is what it is made of: asked before a file gets its name, which may be that of an earlier one.
    still: &'a (dyn Fn() -> Result<()> + Sync),
}
impl Report<'_> {
    /// The next part of a render that writes several files begins.
    fn base(&self, done: i64, all: i64) {
        *self.part.lock() = (done, all);
        if all > 0 {
            self.update(|st| st.frames_total = all)
        }
    }
    /// Frames that will be written.
    fn total(&self, n: i64) {
        if self.part.lock().1 == 0 {
            self.update(|st| st.frames_total = n)
        }
    }
    fn update(&self, f: impl FnOnce(&mut JobStatus)) {
        if let Some(j) = self.ex.jobs.lock().get_mut(self.key) {
            f(&mut j.st)
        }
        self.ex.changed();
    }
    fn log(&self, what: What, text: impl Into<String>) {
        self.ex.log(self.key, what, text)
    }
    fn stage(&self, s: Stage, p: f32) {
        self.at(s, |st| st.progress = p)
    }
    /// The stage it is at, with what is known of it; a new one is a line of the log.
    fn at(&self, s: Stage, f: impl FnOnce(&mut JobStatus)) {
        let mut was = s;
        self.update(|st| {
            was = std::mem::replace(&mut st.stage, s);
            f(st)
        });
        if was != s {
            match s {
                Stage::Waiting => {}
                Stage::Loudness => self.log(What::Loudness, ""),
                Stage::Rendering => self.log(What::Rendering, ""),
                Stage::Checking => self.log(What::Checking, ""),
            }
        }
    }
    fn frames(&self, done: i64) {
        let done = self.part.lock().0 + done;
        let e = self.t0.elapsed().as_secs_f64() - self.ctl.idle.load(Relaxed) as f64 * 1e-9;
        self.at(Stage::Rendering, |st| {
            st.frames_done = done;
            st.progress = done as f32 / st.frames_total.max(1) as f32;
            st.elapsed = e;
            st.fps = done as f64 / e.max(1e-3);
            st.eta = (st.frames_total - done) as f64 / st.fps.max(1e-3)
        })
    }
    /// What the renderer could not do as asked (a missing LUT, a failed effect) belongs to the job, once.
    /// What a movie that was written holds of its constant rate.
    fn held(&self, f: &std::path::Path, ws: &WriterSettings) {
        let h = match pn_media::held(f, ws.bitrate, ws.rate) {
            Ok(h) => h,
            Err(e) => return logw!("export", "{}: its rate cannot be read: {e:#}", f.display()),
        };
        self.update(|st| {
            if st.rate.is_none_or(|r| r.ahead < h.ahead) {
                st.rate = Some(h)
            }
        });
        if !h.kept() {
            self.warn(&[format!("the encoder went {:.2} s over the constant rate, which has a buffer of {} s: up to {:.2} of {} Mb/s in a second", h.ahead, pn_media::AHEAD, h.most, h.asked)])
        }
    }
    fn warn(&self, found: &[String]) {
        let mut new = vec![];
        if !found.is_empty() {
            self.update(|st| {
                for w in found {
                    if st.warnings.len() < 50 && !st.warnings.contains(w) {
                        st.warnings.push(w.clone());
                        new.push(w.clone())
                    }
                }
            })
        }
        new.into_iter().for_each(|w| self.log(What::Warning, w));
    }
}
type Listener = Arc<dyn Fn() + Send + Sync>;
/// Around a job of somebody's queue.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Around {
    Before,
    /// Done, failed or cancelled: the status says which.
    After,
}
/// The files that whoever is called around a job is told of (`JobStatus::files`): those that it writes under its own name (before it begins) or has written (when it is
/// done), and nothing else. Not the name that it was given where it writes nothing under it (pictures of a sequence, clips by themselves, photos), not what lies there
/// when it failed or was cancelled.
fn told(j: &Job, when: Around, work: bool) -> Vec<String> {
    if when == Around::After && j.st.state != JobState::Done {
        return vec![];
    }
    if work || j.set.mode == Mode::Individual {
        return if when == Around::After { j.st.files.clone() } else { vec![] };
    }
    let path = std::path::Path::new(&j.st.path);
    let v = if j.set.kind == Kind::ImageSequence { (j.range.0..j.range.1).map(|n| frame_path(path, n)).collect() } else { crate::job::files_at(path, &j.set, &j.seq) };
    v.into_iter().map(|f| f.to_string_lossy().into_owned()).collect()
}
/// Is called before a job begins (which waits for it) and after it ended; with the names of its hooks, and whether it was cancelled meanwhile.
pub type AroundJob = Arc<dyn Fn(Around, &JobStatus, &str, &dyn Fn() -> bool) + Send + Sync>;
type Gently = (Arc<crate::background::Own>, Option<Arc<dyn Fn() + Send + Sync>>);
pub struct Exporter {
    doc: Arc<Document>,
    frames: Arc<FrameServer>,
    jobs: Mutex<BTreeMap<JobKey, Job>>,
    cv: Condvar,
    next: Mutex<Id>,
    running: AtomicBool,
    /// The process is ending: nothing new is started.
    closing: AtomicBool,
    /// The Mac sleeps, or is about to: nothing begins, and what runs stands still (`rest`) until something shows that it is awake (`asleep.rs`).
    asleep: Arc<AtomicBool>,
    pub(crate) nap: crate::asleep::Nap,
    /// Who is told that somebody is there (`alive`): the engine, which wakes everything.
    waker: Mutex<Option<Arc<dyn Fn(&str) + Send + Sync>>>,
    mix: Mutex<Option<MixFactory>>,
    assets: Mutex<Option<Arc<pn_audio::MediaAssets>>>,
    kept: Mutex<Option<std::sync::Weak<crate::cache::Cache>>>,
    /// Results of earlier sessions: (project, its jobs).
    past: Mutex<(String, BTreeMap<Id, JobStatus>)>,
    logs: Logs,
    /// Latest written frame of the running job.
    preview: Mutex<Option<(JobKey, Tex, Instant)>>,
    listeners: Mutex<Vec<Listener>>,
    told: Mutex<Option<Instant>>,
    around: Mutex<Option<AroundJob>>,
    /// Jobs that have ended, or run, and whose end nobody was told of yet.
    untold: AtomicU64,
    front: Arc<Front>,
    /// How fast what nobody waits for may go, and who is told that there is some.
    gently: Mutex<Gently>,
}
/// Work that is not in a project's queue (proxies) is numbered from here.
const OWN: Id = 1 << 32;
impl Exporter {
    pub fn new(doc: Arc<Document>, frames: Arc<FrameServer>) -> Arc<Exporter> {
        Arc::new(Exporter {
            doc,
            frames,
            jobs: Mutex::default(),
            cv: Condvar::new(),
            next: Mutex::new(OWN),
            running: false.into(),
            closing: false.into(),
            asleep: Arc::default(),
            nap: Default::default(),
            waker: Mutex::default(),
            mix: Mutex::new(None),
            assets: Mutex::new(None),
            kept: Mutex::new(None),
            past: Mutex::default(),
            logs: Logs::default(),
            preview: Mutex::new(None),
            listeners: Mutex::default(),
            told: Mutex::new(None),
            around: Mutex::default(),
            untold: AtomicU64::new(0),
            front: Arc::default(),
            gently: Mutex::default(),
        })
    }
    /// How fast what nobody waits for (proxies) may go; `begun` is called when there is some.
    pub(crate) fn set_pace(&self, pace: Arc<crate::background::Own>, begun: impl Fn() + Send + Sync + 'static) {
        *self.gently.lock() = (pace, Some(Arc::new(begun)))
    }
    /// What a person does in the foreground, which renders of the queue wait for (None: nothing); `pause` off lets a job go on meanwhile.
    pub fn set_front(self: &Arc<Self>, f: impl Fn() -> Option<crate::background::Why> + Send + Sync + 'static) {
        *self.front.now.lock() = Some(Arc::new(f));
        *self.front.ex.lock() = Arc::downgrade(self)
    }
    /// Who says whether everything is paused (`Front::paused`).
    pub fn set_paused(&self, f: impl Fn() -> u64 + Send + Sync + 'static) {
        *self.front.paused.lock() = Some(Arc::new(f))
    }
    /// Who is called around jobs.
    pub fn set_around(&self, f: AroundJob) {
        *self.around.lock() = Some(f)
    }
    /// Everybody who is called around jobs was called.
    pub fn told_around(&self) -> bool {
        self.untold.load(Acquire) == 0
    }
    /// (copies of media, proxies and the like are nobody's renders) `work`: of its caller (`begin_work`).
    fn around(&self, key: &JobKey, when: Around, hooks: &str, ctl: &Ctl, work: bool) {
        let Some(f) = self.around.lock().clone() else { return };
        let Some(st) = self.jobs.lock().get(key).filter(|j| !j.st.background && j.st.id < OWN).map(|j| JobStatus { files: told(j, when, work), ..j.st.clone() }) else { return };
        let cancelled = || ctl.cancelled() || self.closing.load(Acquire);
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(when, &st, hooks, &cancelled))).is_err() {
            loge!("export", "a hook panicked")
        }
    }
    pub fn set_mix(&self, f: MixFactory) {
        *self.mix.lock() = Some(f)
    }
    /// Kept pictures, for jobs that ask for them.
    pub fn set_kept(&self, c: &Arc<crate::cache::Cache>) {
        *self.kept.lock() = Some(Arc::downgrade(c))
    }
    fn deliver(&self, s: &ExportSettings) -> Option<crate::cache::deliver::Deliver> {
        let c = self.kept.lock().as_ref().filter(|_| s.use_kept)?.upgrade()?;
        Some(crate::cache::deliver::Deliver::new(c))
    }
    /// Sound of media, to name what cannot be read before anything is written.
    pub fn set_assets(&self, a: Arc<pn_audio::MediaAssets>) {
        *self.assets.lock() = Some(a)
    }
    /// Called (on any thread, at most ten times a second) when the state of a job changes.
    pub fn on_change(&self, f: impl Fn() + Send + Sync + 'static) {
        self.listeners.lock().push(Arc::new(f))
    }
    fn changed(&self) {
        let mut t = self.told.lock();
        if t.is_some_and(|t| t.elapsed() < Duration::from_millis(100)) {
            return;
        }
        *t = Some(Instant::now());
        drop(t);
        self.tell()
    }
    fn tell(&self) {
        let l = self.listeners.lock().clone();
        for f in l {
            f()
        }
    }
    fn own_id(&self) -> Id {
        let mut n = self.next.lock();
        *n += 1;
        *n
    }
    /// The job that a number means here: numbers of the queue are those of the project that is open.
    fn key(&self, id: Id) -> JobKey {
        JobKey { project: if id > OWN { "".into() } else { self.doc.snapshot().uuid.as_str().into() }, id }
    }
    /// Queue work outside of the project's queue; it starts as soon as what was queued before is finished. The snapshot is taken now.
    pub fn add(self: &Arc<Self>, seq: Id, path: &str, set: ExportSettings, range: Option<(Time, Time)>) -> Result<Id> {
        let project = self.doc.snapshot();
        let seq = project.seq(if seq == 0 { project.active_sequence } else { seq }).cloned().context("no such timeline")?;
        ensure!(seq.frame_count() > 0, "timeline '{}' is empty", seq.name);
        let (a, b) = match range {
            Some((a, b)) => (a, b),
            None => (seq.mark_in.unwrap_or(Time::ZERO), seq.mark_out.unwrap_or(seq.duration())),
        };
        let (fa, fb) = (seq.rate.to_frame(a.max(Time::ZERO)), seq.rate.to_frame(b - Time(1)) + 1);
        self.submit(self.own_id(), project, seq, &abs_path(path), set, (fa, fb), (false, None), false)
    }
    /// Queue work on an explicit snapshot (proxies, stills of throwaway timelines). `replace`: an older result may go.
    pub fn add_snapshot(
        self: &Arc<Self>,
        project: ProjectRef,
        seq: SequenceRef,
        path: &std::path::Path,
        set: ExportSettings,
        replace: bool,
    ) -> Result<Id> {
        let total = seq.frame_count();
        self.submit(self.own_id(), project, seq, path, set, (0, total), (replace, None), false)
    }
    /// The same for frames [from, to) of it. Nothing that lies there is replaced.
    pub fn add_snapshot_range(self: &Arc<Self>, project: ProjectRef, seq: SequenceRef, path: &std::path::Path, set: ExportSettings, range: (i64, i64)) -> Result<Id> {
        self.submit(self.own_id(), project, seq, path, set, range, (false, None), false)
    }
    /// The same for something nobody waits for (proxies).
    pub fn add_background(self: &Arc<Self>, project: ProjectRef, seq: SequenceRef, path: &std::path::Path, set: ExportSettings, replace: bool) -> Result<Id> {
        let total = seq.frame_count();
        self.submit(self.own_id(), project, seq, path, set, (0, total), (replace, None), true)
    }
    /// Render a job of the project's queue (0 = the draft is not a job: queue it first). The project as it is now is rendered. `replace`: it
    /// was agreed that what is at the path goes.
    pub fn start(self: &Arc<Self>, id: Id, path: &std::path::Path, replace: bool) -> Result<()> {
        self.begin(id, path, replace, None)
    }
    /// The same, where these very files were named (`job::replaces`): they go, and no other one.
    pub fn start_over(self: &Arc<Self>, id: Id, path: &std::path::Path, named: &[(PathBuf, Seen)]) -> Result<()> {
        self.begin(id, path, true, Some(named.iter().map(|f| f.1).collect()))
    }
    fn begin(self: &Arc<Self>, id: Id, path: &std::path::Path, replace: bool, named: Option<std::collections::HashSet<Seen>>) -> Result<()> {
        let project = self.doc.snapshot();
        let j = project.queue.iter().find(|j| j.id == id).cloned().with_context(|| format!("no job:{id}"))?;
        ensure!(!self.status(id).is_some_and(|s| s.live()), "job:{id} is being rendered already");
        let seq = crate::job::sequence(&project, &j).cloned().context("its timeline is gone; choose another one")?;
        let set = ExportSettings { by_ai: j.by_ai.clone(), ..ExportSettings::from_params(&j.params)? };
        if let Some(e) = crate::burnin::own_words(&set, &project).problems(&seq, &file_ext(&path.to_string_lossy())).into_iter().next() {
            bail!("{e}")
        }
        let range = crate::job::range(&j, &seq)?;
        if let Some(why) = guard::never(&project, path) {
            bail!("cannot write {}: {why}; choose another place", path.display())
        }
        self.submit(id, project, seq, path, set, range, (replace, named), false).map(drop)
    }
    /// A job of the project's queue whose work its caller does (`Work`): it waits for those before it and is held, paused, cancelled and logged as a render.
    /// `folder` is where it writes, `total` how many things it makes (photos), `what` the first line of its log.
    pub fn begin_work(self: &Arc<Self>, id: Id, name: &str, folder: &std::path::Path, total: i64, what: &str, work: Work) -> Result<()> {
        let project = self.doc.snapshot();
        let j = project.queue.iter().find(|j| j.id == id).cloned().with_context(|| format!("no job:{id}"))?;
        ensure!(!self.status(id).is_some_and(|s| s.live()), "job:{id} is being rendered already");
        // (whose work it is asks of each file whether it may be written there)
        let seq = crate::job::sequence(&project, &j).cloned().context("its album is gone")?;
        life::check()?;
        let key = JobKey { project: project.uuid.as_str().into(), id };
        let st = JobStatus { id, name: name.into(), path: folder.to_string_lossy().into(), frames_total: total, project: project.uuid.clone(), project_name: project.name.clone(), photos: true, ..Default::default() };
        // (it gives its files names when it runs: nothing that it writes is another job's place)
        let claim = Claim { dir: folder.into(), name: format!("\u{0}job {id}"), frames: None };
        let mut g = self.jobs.lock();
        let n = g.values().map(|j| j.n).max().unwrap_or(0) + 1;
        let uuid = project.uuid.clone();
        let mut what = what.to_string();
        match pn_model::actor().as_str() {
            "" | "person" => {}
            who => what += &format!(" · {who}"),
        }
        let ctl = Ctl { asleep: self.asleep.clone(), front: self.front.clone(), ..Default::default() };
        life::commit(|| {
            g.insert(key.clone(), Job { st, seq, project, range: (0, total), set: ExportSettings::default(), agreed: Agreed::default(), claim, ctl: Arc::new(ctl), n, by: pn_model::actor(), of: pn_model::actor(), hand: (ground::now(), ground::for_agent()), work: Some(work) })
        })?;
        drop(g);
        self.log(&key, What::Queued, what);
        if let Some(l) = life::now() {
            let me = Arc::downgrade(self);
            life::did(|| format!("job:{id} was begun, and is cancelled"));
            l.owns(move || {
                if let Some(x) = me.upgrade() {
                    x.cancel_key(&key);
                }
            });
        }
        let mut past = self.past.lock();
        if past.0 == uuid {
            past.1.remove(&id);
        }
        drop(past);
        self.kick();
        self.tell();
        Ok(())
    }
    /// Who is writing to this place already.
    pub fn claimed(&self, path: &std::path::Path, kind: Kind, range: (i64, i64)) -> Option<JobStatus> {
        let c = Claim::of(path, kind, range);
        self.jobs.lock().values().find(|j| j.st.live() && j.claim.meets(&c)).map(|j| j.st.clone())
    }
    fn submit(
        self: &Arc<Self>,
        id: Id,
        project: ProjectRef,
        seq: SequenceRef,
        path: &std::path::Path,
        set: ExportSettings,
        range: (i64, i64),
        (replace, named): (bool, Option<std::collections::HashSet<Seen>>),
        background: bool,
    ) -> Result<Id> {
        ensure!(range.1 > range.0, "empty render range");
        let (project, seq) = crate::versions::named(&project, &seq, &set.grade_version);
        let (project, seq) = crate::versions::of_roles(&project, &seq, &set.roles)?;
        let seq = crate::job::for_target(&project, &seq, &set.target)?;
        let set = set.heard(&seq).into_owned();
        // what Pounce keeps for itself (proxies, previews) is its own to write; everywhere else the rule of every file holds, whoever renders
        let own = path.parent().is_some_and(|d| guard::reserved(d).is_some());
        if let Some(why) = guard::never(&project, path).filter(|_| !own || path.is_dir()) {
            bail!("cannot write {}: {why}; choose another place", path.display())
        }
        let agreed = if replace { Agreed::now(path, set.kind, range) } else { Agreed::default() };
        // several files under names of their own: clips, stems, subtitles
        let many = set.mode == Mode::Individual || set.audio_tracks != Streams::Main || !set.sidecar.is_empty() || set.mxf_pattern == MxfPattern::OpAtom;
        let agreed = if many { agreed.wide(path, &project) } else { agreed };
        // (the sound of OP-Atom lies beside its pictures, under their name)
        for f in crate::job::files_at(path, &set, &seq).into_iter().skip(1).filter(|f| replace && f.exists()) {
            if let Some(why) = guard::never(&project, &f) {
                bail!("cannot write {}: {why}; choose another name", f.display())
            }
            if let Some(x) = original_at(&f, set.kind, range) {
                return Err(untouchable(x));
            }
        }
        let agreed = match &named {
            Some(n) => agreed.only(n),
            None => agreed,
        };
        if let Some(x) = original_at(path, set.kind, range).filter(|_| replace) {
            return Err(untouchable(x));
        }
        life::check()?;
        if let Some(d) = path.parent() {
            pn_base::ground::folder(d)?
        }
        let key = JobKey { project: if id > OWN { "".into() } else { project.uuid.as_str().into() }, id };
        let claim = Claim::of(path, set.kind, range);
        if let Some(m) = project.media.values().find(|m| !m.path.is_empty() && claim.meets(&Claim::of(std::path::Path::new(&m.path), Kind::Movie, range))) {
            bail!("{} is media of this project ('{}'); choose another name", path.display(), m.name);
        }
        let st = JobStatus {
            id,
            name: file_stem(&path.to_string_lossy()).into(),
            path: path.to_string_lossy().into(),
            frames_total: if set.kind == Kind::Still { 1 } else { range.1 - range.0 },
            project: project.uuid.clone(),
            project_name: project.name.clone(),
            background,
            chapters: if set.kind == Kind::Movie { chapters(&seq, range) } else { vec![] },
            ..Default::default()
        };
        let mut g = self.jobs.lock();
        // a place belongs to one job at a time, whatever was agreed to about files
        if let Some(j) = g.iter().find(|(k, j)| **k != key && j.st.live() && j.claim.meets(&claim)).map(|x| &x.1.st) {
            bail!("{} is being written by '{}' (job:{}{}); wait for it, cancel it or choose another name", path.display(), j.name, j.id, if j.project == project.uuid { String::new() } else { format!(" of {}", j.project_name) });
        }
        let n = g.values().map(|j| j.n).max().unwrap_or(0) + 1;
        let uuid = project.uuid.clone();
        let mut what = format!("{} · frames {} to {} of '{}' · {}", path.display(), range.0, range.1, seq.name, set.summary(&seq, &project.color_of(&seq).output));
        // (a person's own doing needs no name)
        match pn_model::actor().as_str() {
            "" | "person" => {}
            who => what += &format!(" · {who}"),
        }
        let ctl = Ctl { background: background.into(), asleep: self.asleep.clone(), front: self.front.clone(), pace: self.gently.lock().0.clone(), ..Default::default() };
        life::commit(|| {
            if !background {
                // the one that is being made can only be finished
                g.values().filter(|j| j.st.background).for_each(|j| j.ctl.hurry.store(true, Release));
            }
            g.insert(key.clone(), Job { st, seq, project, range, set, agreed, claim, ctl: Arc::new(ctl), n, by: pn_model::actor(), of: pn_model::actor(), hand: (ground::now(), ground::for_agent()), work: None })
        })?;
        drop(g);
        self.log(&key, What::Queued, what);
        // it goes on by itself once who asked for it knows its number
        if let Some(l) = life::now() {
            let me = Arc::downgrade(self);
            life::did(|| format!("job:{id} was begun, and is cancelled"));
            l.owns(move || {
                if let Some(x) = me.upgrade() {
                    x.cancel_key(&key);
                }
            });
        }
        let mut past = self.past.lock();
        if past.0 == uuid {
            past.1.remove(&id);
        }
        drop(past);
        if background {
            // (it is looked at how fast it may go before it is begun)
            let begun = self.gently.lock().1.clone();
            if let Some(f) = begun {
                f()
            }
        }
        self.kick();
        self.tell();
        Ok(id)
    }
    /// The next job to render: first come, first served, but jobs of the queue in the order of the queue, and held ones wait.
    fn pick(&self) -> Option<JobKey> {
        let p = self.doc.snapshot();
        // the queue as it is now; of a project that is not open, as it was
        let queue = |k: &JobKey, j: &Job| -> Option<(usize, bool)> {
            let q = if *k.project == *p.uuid { &p.queue } else { &j.project.queue };
            if k.project.is_empty() { None } else { q.iter().position(|x| x.id == k.id).map(|i| (i, q[i].held)) }
        };
        let g = self.jobs.lock();
        let hold = self.gently.lock().0.get(pace::Class::Proxies) == pace::Pace::Hold;
        let ready = || {
            g.iter().filter(|(k, j)| {
                j.st.state == JobState::Queued && !j.st.paused && !(j.st.background && hold) && !queue(k, j).is_some_and(|x| x.1)
            })
        };
        let (first, j) = ready().min_by_key(|(_, j)| (j.st.background, j.n))?;
        if queue(first, j).is_none() {
            return Some(first.clone());
        }
        ready().filter(|(k, _)| k.project == first.project).filter_map(|(k, j)| queue(k, j).map(|x| (x.0, k))).min().map(|x| x.1.clone())
    }
    /// Starts the render thread when there is something to do.
    pub fn kick(self: &Arc<Self>) {
        if self.closing.load(Acquire) || self.running.swap(true, AcqRel) {
            return;
        }
        let me = self.clone();
        // (low priority: what a person does goes first, and while they play or record it waits: `Ctl::yield_to_front`)
        sys::spawn("pounce.export", sys::Qos::Utility, move || {
            loop {
                let next = || me.pick().filter(|_| !me.closing.load(Acquire) && !me.asleep.load(Acquire));
                let Some(key) = next() else {
                    me.running.store(false, Release);
                    me.cv.notify_all();
                    if next().is_some() && !me.running.swap(true, AcqRel) {
                        continue;
                    }
                    return;
                };
                me.run(&key);
            }
        });
    }
    fn run(self: &Arc<Self>, key: &JobKey) {
        // (its files go where whoever started it may put some)
        let (hand, agent) = self.jobs.lock().get(key).map(|j| j.hand.clone()).unwrap_or_default();
        // a render of the queue is somebody's: the process is not napped meanwhile, whether or not the window draws (what nobody waits for may be)
        let _working = self.jobs.lock().get(key).is_some_and(|j| !j.st.background).then(sys::working);
        ground::by(hand, || ground::of_agent(agent, || self.run_it(key)))
    }
    fn run_it(self: &Arc<Self>, key: &JobKey) {
        let (seq, project, range, set, ctl, path, agreed) = {
            let mut g = self.jobs.lock();
            // (it may have been cancelled or paused since it was picked)
            let Some(j) = g.get_mut(key).filter(|j| j.st.state == JobState::Queued && !j.st.paused) else { return };
            j.st.state = JobState::Running;
            j.by.clear();
            if let Some(w) = j.work.take() {
                let ctl = j.ctl.clone();
                drop(g);
                return self.run_work(key, w, &ctl);
            }
            (j.seq.clone(), j.project.clone(), j.range, j.set.clone(), j.ctl.clone(), PathBuf::from(&j.st.path), j.agreed.clone())
        };
        self.tell();
        self.untold.fetch_add(1, AcqRel);
        // nothing of it begins while somebody plays or records
        ctl.yield_to_front();
        if ctl.cancelled() {
            return self.unbegun(key);
        }
        self.around(key, Around::Before, &set.hooks, &ctl, false);
        let _luts = pn_render::luts::LutStore::global().hold();
        // (one render is of one state of them, whatever is installed, followed or taken out meanwhile)
        let _plugs = pn_model::plug::now().bind();
        let held = Arc::new(pn_render::held::Held::default());
        let _held = held.bind();
        // a file may have been replaced since the job was made
        let now = |p: &ProjectRef| crate::reached::as_it_is(p, &seq, seq.rate.from_frame(range.0), seq.rate.from_frame(range.1));
        let (asked, project) = (project.clone(), now(&project));
        // a copy of media (a proxy, optimised media, a transcode) is named after the recording it was asked of, and takes its place
        let moved = |a: &ProjectRef, b: &ProjectRef| if set.raw { crate::reached::another_in(a, b) } else { None };
        let moved_before = moved(&asked, &project);
        let began = crate::reached::files_of(&project, &seq, range);
        let gone = |n: &str| anyhow!("'{n}' was replaced since a copy of it was asked for; ask again");
        let still = || moved(&project, &now(&project)).map_or(Ok(()), |n| Err(gone(&n)));
        let rep = Report { ex: self, key, t0: Instant::now(), ctl: &ctl, ledger: Default::default(), part: Default::default(), beside: agreed.1.clone(), still: &still };
        rep.log(What::Started, "");
        let replace = agreed.0.is_some();
        let (a, b, pictures) = (seq.rate.from_frame(range.0), seq.rate.from_frame(range.1), set.kind != Kind::AudioOnly);
        rep.warn(&crate::needs::stand_ins(&project, &seq, a, b, pictures, set.color_space.is_empty()));
        // (what is made of media is no film, and nobody is covered in it)
        if !set.raw {
            rep.warn(&crate::uncovered::findings(&project, &seq, &set, range).into_iter().map(|f| f.message).collect::<Vec<_>>())
        }
        let lacks = if set.refuse_missing { crate::needs::whole(&project, &seq, a, b, pictures, set.color_space.is_empty()).err().map(|e| e.to_string()) } else { None };
        // a frame that came while the job waited: before anything is written
        let other = if set.kind == Kind::ImageSequence && set.mode == Mode::Single { agreed.other(&path, range) } else { None };
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match set.mode {
            _ if moved_before.is_some() => Err(gone(&moved_before.unwrap_or_default())),
            _ if other.is_some() => Err(stays(&other.unwrap_or_default())),
            _ if lacks.is_some() => Err(anyhow!(lacks.unwrap_or_default())),
            Mode::Single => self.one(&project, &seq, range, &set, &path, &ctl, &rep, &agreed),
            Mode::Individual => self.individual(&project, &seq, range, &set, &path, &ctl, &rep, &agreed),
        }))
        .unwrap_or_else(|_| Err(anyhow!("internal error while rendering (see log)")));
        let r = match (r, moved(&project, &now(&project))) {
            (Ok((_, at)), Some(n)) => {
                // (in the moment in which it got its name) it was made just now, of neither
                pn_base::output::unmake(&at);
                Err(gone(&n))
            }
            // (what lies there now may be shorter, or no film at all: that is why a frame of it failed)
            (Err(_), Some(n)) if !ctl.cancelled() => Err(gone(&n)),
            (r, _) => r,
        };
        // what is too large to be held, if it became another one meanwhile: nothing that is of two states is done without a word
        let others = if r.is_ok() { crate::reached::others(&project, began, &held) } else { vec![] };
        // what the card and the report say about damage
        let unread = r.as_ref().err().and_then(|e| e.downcast_ref::<Unread>()).filter(|u| u.concealable && !ctl.cancelled());
        let mut partial = false;
        let can_conceal = match unread {
            Some(u) => {
                let (all, only) = self.survey(&project, &seq, range, &set, u, &rep);
                partial = !all;
                only
            }
            None => false,
        };
        let damage = rep.ledger.lock().take(&seq);
        let report = match &r {
            Ok((_, at)) if !damage.is_empty() => {
                let text = crate::damage::report(&at.to_string_lossy(), &project.name, &seq.name, &damage);
                let to = PathBuf::from(format!("{}.damage.txt", at.display()));
                // the report of an earlier render may go; another file of that name is somebody's
                let ours = crate::damage::is_report(&to);
                write_output(&to, text.as_bytes(), if ours { Taken::Replace } else { Taken::Number }).map_err(|e| loge!("export", "{}: {e:#}", to.display())).ok()
            }
            // that of the render which this one replaces
            Ok((_, at)) if replace => {
                let old = PathBuf::from(format!("{}.damage.txt", at.display()));
                if crate::damage::is_report(&old) {
                    let _ = std::fs::remove_file(&old);
                }
                None
            }
            _ => None,
        };
        let beside = match &r {
            Ok((_, at)) if !set.sidecar.is_empty() => crate::subtitles::beside(&seq, range, &set, at, &|f| agreed.file(f)).1,
            _ => vec![],
        };
        beside.iter().for_each(|b| logw!("export", "{b}"));
        let mut g = self.jobs.lock();
        // how it ended, and what turned up at the end
        let mut end: Vec<(What, String)> = vec![];
        if let Some(j) = g.get_mut(key) {
            let told = j.st.warnings.len();
            j.st.warnings.extend(others);
            j.st.warnings.extend(beside);
            j.st.elapsed = rep.t0.elapsed().as_secs_f64() - ctl.idle.load(Relaxed) as f64 * 1e-9;
            j.st.paused = false;
            j.st.ended = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
            let cause = Cause::of(&r);
            (j.st.damage_partial, j.st.can_conceal) = (partial, can_conceal);
            j.st.damage_report = report.map_or(String::new(), |p| p.to_string_lossy().into_owned());
            if r.is_ok() {
                j.st.warnings.extend(damage.iter().take(50).map(Concealed::text));
            }
            j.st.damage = damage;
            match r {
                Ok((size, at)) => {
                    // (clips by themselves have the names of their clips)
                    if set.mode == Mode::Individual {
                        j.st.path = at.to_string_lossy().into_owned();
                    } else if at != path {
                        // an agreement to replace is about the file that was there when the job was started
                        let now = Seen::of(&path);
                        let other = now.is_some() && agreed.0.as_ref().is_some_and(|m| m.get(&0).copied() != now);
                        let why = if other { "came or changed after this job was started and is not replaced" } else { "could not be used" };
                        j.st.warnings.push(format!("{} {why}; saved as {}", path.display(), at.display()));
                        j.st.path = at.to_string_lossy().into_owned();
                    }
                    j.st.state = JobState::Done;
                    j.by.clear();
                    j.st.progress = 1.0;
                    j.st.size = size;
                    j.st.eta = 0.0;
                    logi!("export", "{} done: {} frames in {:.1}s ({:.1} fps)", j.st.path, j.st.frames_total, j.st.elapsed, j.st.fps);
                    end.push((What::Done, format!("{} · {} frames in {:.1} s ({:.1} fps) · {}", j.st.path, j.st.frames_total, j.st.elapsed, j.st.fps, crate::job::bytes(size))));
                }
                Err(_) if ctl.cancel.load(Acquire) => {
                    j.st.state = JobState::Cancelled;
                    end.push((What::Cancelled, format!("after {} of {} frames", j.st.frames_done, j.st.frames_total)));
                }
                Err(e) => {
                    j.st.state = JobState::Failed;
                    j.by.clear();
                    j.st.error = format!("{e:#}");
                    j.st.cause = cause;
                    loge!("export", "{}: {e:#}", j.st.path);
                    end.push((What::Failed, j.st.error.clone()));
                }
            }
            end.splice(0..0, j.st.warnings[told..].iter().map(|w| (What::Warning, w.clone())));
        }
        // in the log before anybody sees how it ended (the logs never wait for the jobs)
        end.into_iter().for_each(|(w, t)| rep.log(w, t));
        drop(g);
        let mut v = self.preview.lock();
        if v.as_ref().is_some_and(|x| x.0 == *key) {
            *v = None
        }
        drop(v);
        self.remember(&project.uuid);
        self.cv.notify_all();
        self.tell();
        self.around(key, Around::After, &set.hooks, &ctl, false);
        self.untold.fetch_sub(1, AcqRel);
    }

    /// Cancelled while it waited to begin (for somebody who plays or records): nothing of it began, its hooks neither ("render begins", "render ends").
    fn unbegun(&self, key: &JobKey) {
        let mut g = self.jobs.lock();
        let mut uuid = String::new();
        if let Some(j) = g.get_mut(key) {
            (j.st.state, j.st.paused) = (JobState::Cancelled, false);
            j.st.ended = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
            uuid = j.project.uuid.clone();
        }
        drop(g);
        self.log(key, What::Cancelled, UNBEGUN);
        self.remember(&uuid);
        self.cv.notify_all();
        self.tell();
        self.untold.fetch_sub(1, AcqRel);
    }
    /// Work of its caller, from its beginning to its end, as `run_it` does a render.
    fn run_work(self: &Arc<Self>, key: &JobKey, work: Work, ctl: &Arc<Ctl>) {
        self.tell();
        self.untold.fetch_add(1, AcqRel);
        ctl.yield_to_front();
        if ctl.cancelled() {
            return self.unbegun(key);
        }
        self.around(key, Around::Before, "", ctl, true);
        let rep = Report { ex: self, key, t0: Instant::now(), ctl, ledger: Default::default(), part: Default::default(), beside: Default::default(), still: &|| Ok(()) };
        rep.log(What::Started, "");
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match ctl.check() {
            Ok(()) => work(&Doing { rep: &rep, ctl }),
            Err(e) => Err(e),
        }))
        .unwrap_or_else(|_| Err(anyhow!("internal error while rendering (see log)")));
        let mut end: Vec<(What, String)> = vec![];
        let mut g = self.jobs.lock();
        let mut uuid = String::new();
        if let Some(j) = g.get_mut(key) {
            uuid = j.project.uuid.clone();
            let told = j.st.warnings.len();
            j.st.elapsed = rep.t0.elapsed().as_secs_f64() - ctl.idle.load(Relaxed) as f64 * 1e-9;
            j.st.paused = false;
            j.st.ended = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
            match r {
                Ok(d) => {
                    for w in d.warnings {
                        if j.st.warnings.len() < 50 && !j.st.warnings.contains(&w) {
                            j.st.warnings.push(w)
                        }
                    }
                    (j.st.state, j.st.progress, j.st.eta, j.st.size) = (JobState::Done, 1.0, 0.0, d.bytes);
                    j.st.frames_done = d.files.len() as i64;
                    j.st.files = d.files;
                    j.by.clear();
                    end.push((What::Done, format!("{} · {} of {} in {:.1} s · {}", j.st.path, j.st.frames_done, j.st.frames_total, j.st.elapsed, crate::job::bytes(j.st.size))));
                }
                Err(_) if ctl.cancelled() => {
                    j.st.state = JobState::Cancelled;
                    end.push((What::Cancelled, format!("after {} of {}", j.st.frames_done, j.st.frames_total)));
                }
                Err(e) => {
                    j.st.state = JobState::Failed;
                    j.by.clear();
                    j.st.error = format!("{e:#}");
                    loge!("export", "{}: {e:#}", j.st.path);
                    end.push((What::Failed, j.st.error.clone()));
                }
            }
            end.splice(0..0, j.st.warnings[told..].iter().map(|w| (What::Warning, w.clone())));
        }
        end.into_iter().for_each(|(w, t)| rep.log(w, t));
        drop(g);
        self.remember(&uuid);
        self.cv.notify_all();
        self.tell();
        self.around(key, Around::After, "", ctl, true);
        self.untold.fetch_sub(1, AcqRel);
    }

    /// Renders one file (a sequence of images is one).
    fn one(
        &self,
        p: &ProjectRef,
        seq: &SequenceRef,
        range: (i64, i64),
        s: &ExportSettings,
        path: &std::path::Path,
        ctl: &Ctl,
        rep: &Report,
        agreed: &Agreed,
    ) -> Result<(u64, PathBuf)> {
        match s.kind {
            Kind::Movie if s.dcp.store() => self.store(s, path, ctl, rep),
            Kind::Movie if s.patch => self.patched(p, seq, range, s, path, ctl, rep, agreed.whole()),
            Kind::Movie if s.passthrough => self.through(p, seq, range, s, path, ctl, rep, agreed.whole()),
            Kind::Movie => self.movie(p, seq, range, s, path, ctl, rep, agreed.whole(), None),
            Kind::ImageSequence | Kind::Still => self.images(p, seq, range, s, path, ctl, rep, agreed),
            Kind::AudioOnly => self.audio(p, seq, range, s, path, ctl, rep, agreed),
            Kind::Animation => self.animation(p, seq, range, s, path, ctl, rep, agreed.whole()),
        }
    }

    // ---------------------------------------------------------------- results that outlive the session
    fn past_file(uuid: &str) -> PathBuf {
        let safe: String = uuid.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        support_dir().join("Renders").join(format!("{safe}.json"))
    }
    fn load_past(&self, uuid: &str) {
        let mut g = self.past.lock();
        if g.0 == uuid {
            return;
        }
        let map = std::fs::read(Self::past_file(uuid)).ok().and_then(|b| serde_json::from_slice::<BTreeMap<Id, JobStatus>>(&b).ok()).unwrap_or_default();
        *g = (uuid.into(), map.into_iter().filter(|(_, s)| !s.live()).collect());
    }
    /// Keeps the results of the queue of a project on disk.
    fn remember(&self, uuid: &str) {
        self.load_past(uuid);
        let mut g = self.past.lock();
        for (k, j) in self.jobs.lock().iter().filter(|(k, j)| *k.project == *uuid && !j.st.live()) {
            g.1.insert(k.id, j.st.clone());
        }
        let f = Self::past_file(uuid);
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        match serde_json::to_vec(&g.1) {
            Ok(b) => {
                if let Err(e) = write_atomic(&f, &b) {
                    logw!("export", "{e:#}")
                }
            }
            Err(e) => logw!("export", "{e}"),
        }
    }
    /// State of a job of the project that is open (or of work without a project), also of earlier sessions.
    pub fn status(&self, id: Id) -> Option<JobStatus> {
        let k = self.key(id);
        if let Some(j) = self.jobs.lock().get(&k) {
            return Some(j.status());
        }
        if k.project.is_empty() {
            return None;
        }
        self.load_past(&k.project);
        // (a result of earlier sessions counts where it is of the kind that the job is now: a version before 8 renders a job of photos as a film)
        let photos = self.doc.snapshot().queue.iter().find(|j| j.id == id).map(|j| j.photos.is_some());
        self.past.lock().1.get(&id).filter(|s| photos.is_none_or(|p| p == s.photos)).cloned()
    }
    fn log(&self, key: &JobKey, what: What, text: impl Into<String>) {
        // work without a project (proxies) is in nobody's queue
        if !key.project.is_empty() {
            self.logs.add(&key.project, key.id, what, text.into())
        }
    }
    /// What happened to a job of the project that is open, in this session and before, oldest first.
    pub fn log_of(&self, id: Id) -> Vec<Line> {
        let k = self.key(id);
        if k.project.is_empty() { vec![] } else { self.logs.of(&k.project, id) }
    }
    /// Changes when a line is added to a log.
    pub fn log_stamp(&self) -> usize {
        self.logs.stamp()
    }
    /// The last render of a job of the queue ended before its end (also in an earlier session): it writes nothing until somebody starts it again
    /// (`job::Stopped`, `JobStatus::stopped`).
    pub fn stopped(&self, id: Id) -> bool {
        self.status(id).is_some_and(|s| s.stopped())
    }
    /// Everything of this session, of all projects (`JobStatus::project` says which).
    pub fn list(&self) -> Vec<JobStatus> {
        self.jobs.lock().values().map(Job::status).collect()
    }
    /// The same, each with who brought it into the state that it has (empty: the queue by itself).
    pub fn list_by(&self) -> Vec<(JobStatus, String)> {
        self.jobs.lock().values().map(|j| (j.status(), j.by.clone())).collect()
    }
    /// Something is rendered at this moment. (What stands still, because somebody plays or records or it is paused, leaves the Mac to others.)
    pub fn works(&self) -> bool {
        self.jobs.lock().values().any(Job::works)
    }
    /// And it may be in the hardware encoder.
    pub fn encodes(&self) -> bool {
        self.jobs.lock().values().any(|j| j.works() && j.set.on_encoder())
    }
    /// The job being rendered.
    pub fn current(&self) -> Option<JobStatus> {
        self.jobs.lock().values().find(|j| j.st.state == JobState::Running).map(Job::status)
    }
    /// Latest frame written by a job.
    pub fn preview(&self, id: Id) -> Option<Tex> {
        let k = self.key(id);
        self.preview.lock().as_ref().filter(|x| x.0 == k).map(|x| x.1.clone())
    }
    /// Cancels a job of the project that is open.
    pub fn cancel(&self, id: Id) -> bool {
        self.cancel_key(&self.key(id))
    }
    /// Cancels any job of this session.
    pub fn cancel_key(&self, key: &JobKey) -> bool {
        let mut g = self.jobs.lock();
        let mut waited = false;
        let hit = match g.get_mut(key) {
            Some(j) if j.st.state == JobState::Queued => {
                j.st.state = JobState::Cancelled;
                j.by = pn_model::actor();
                waited = true;
                true
            }
            Some(j) if j.st.state == JobState::Running => {
                j.ctl.cancel.store(true, Release);
                j.by = pn_model::actor();
                true
            }
            _ => false,
        };
        drop(g);
        // one that runs says it when it has stopped
        if waited {
            self.log(key, What::Cancelled, UNBEGUN)
        }
        self.cv.notify_all();
        self.tell();
        hit
    }
    /// Cancels what somebody has asked for who is not here any more.
    pub fn cancel_by(&self, its: &dyn Fn(&str) -> bool) -> usize {
        let keys: Vec<JobKey> = self.jobs.lock().iter().filter(|(_, j)| j.st.live() && its(&j.of)).map(|(k, _)| k.clone()).collect();
        keys.iter().filter(|k| self.cancel_key(k)).count()
    }
    /// The process is ending: cancels what runs, and nothing new starts. Returns at once; `shutdown` waits for the end.
    pub fn close(&self) {
        self.closing.store(true, Release);
        for j in self.jobs.lock().values().filter(|j| j.st.state == JobState::Running) {
            j.ctl.pause.store(false, Release);
            j.ctl.cancel.store(true, Release);
        }
        self.cv.notify_all();
    }
    /// Nothing starts any more.
    pub fn is_closed(&self) -> bool {
        self.closing.load(Acquire)
    }
    /// `close`, then waits until the encoder has let go of every frame and the partial file is gone. A process that ends with frames in the
    /// hardware encoder can take the machine down (docs/WORKING.md). False when `limit` passed first.
    pub fn shutdown(&self, limit: std::time::Duration) -> bool {
        self.close();
        let end = Instant::now() + limit;
        let mut g = self.jobs.lock();
        while self.running.load(Acquire) {
            if self.cv.wait_until(&mut g, end.min(Instant::now() + std::time::Duration::from_millis(50))).timed_out() && Instant::now() >= end {
                loge!("export", "the encoder did not let go within {:.0} s", limit.as_secs_f64());
                return false;
            }
        }
        true
    }
    /// The Mac is about to sleep: what is rendered finishes the frames it has begun, leaves the encoder (WORKING 1) and stands still until `wake`. False when that
    /// took longer than `limit`.
    pub fn rest(&self, limit: Duration) -> bool {
        self.nap.begins();
        self.asleep.store(true, Release);
        // (the log of each says that it stands still for the sleep, and later how long and what ended it; one that the person paused, by itself or with
        // everything, takes no rest)
        for (k, _) in self.live_of(|j| j.st.live() && !j.st.paused).into_iter().filter(|(_, c)| !c.paused_with_all()) {
            self.log(&k, What::Waits, ASLEEP)
        }
        let until = Instant::now() + limit;
        loop {
            // (one that is paused with frames in an encoder gives them back first)
            let busy = |c: &Ctl| !c.rests.load(Acquire) && !(c.pause.load(Acquire) && !c.encodes.load(Acquire));
            let busy = self.jobs.lock().values().any(|j| j.st.state == JobState::Running && busy(&j.ctl));
            if !busy || Instant::now() >= until {
                return !busy;
            }
            std::thread::sleep(Duration::from_millis(5))
        }
    }
    /// It is awake: they go on where they were.
    pub fn wake(self: &Arc<Self>) {
        let since = self.nap.ends();
        self.woke(since.map(|t| ("it was woken", t)))
    }
    /// The same, as the engine says it (`Engine::alive`): what showed that it is awake, and since when it was said to sleep, by the wall clock; the log of each
    /// job that goes on says how long it stood still, and why it goes on. One that does not go on says nothing of it: the person paused it, or everything, or
    /// it waits behind another (it says when it is started).
    pub(crate) fn woke(self: &Arc<Self>, why: Option<(&str, std::time::SystemTime)>) {
        self.nap.ends();
        let was = self.asleep.swap(false, Release);
        if let Some((how, t)) = why.filter(|_| was) {
            let text = format!("stood still {} for the Mac's sleep; goes on because {how}", hms(t.elapsed().unwrap_or_default()));
            let runs = self.live_of(|j| j.st.state == JobState::Running && !j.st.paused);
            for (k, _) in runs.into_iter().filter(|(_, c)| !c.cancelled() && !c.stands()) {
                self.log(&k, What::Resumed, text.clone())
            }
        }
        self.kick();
        self.tell()
    }
    /// Jobs of this session for which `of` is true. (What holds one is asked of it without the lock of all: it is asked of the engine.)
    fn live_of(&self, of: impl Fn(&Job) -> bool) -> Vec<(JobKey, Arc<Ctl>)> {
        self.jobs.lock().iter().filter(|j| of(j.1)).map(|j| (j.0.clone(), j.1.ctl.clone())).collect()
    }
    /// The Mac is said to sleep: what is rendered stands still, and nothing begins.
    pub fn asleep(&self) -> bool {
        self.asleep.load(Acquire)
    }
    /// Who wakes everything when somebody is there (`alive`).
    pub fn set_waker(&self, f: impl Fn(&str) + Send + Sync + 'static) {
        *self.waker.lock() = Some(Arc::new(f))
    }
    /// Somebody is there (a resume, a command): the Mac is awake, whatever was or was not said of it.
    pub fn alive(self: &Arc<Self>, how: &str) {
        if !self.asleep() {
            return;
        }
        let f = self.waker.lock().clone();
        match f {
            Some(f) => f(how),
            None => {
                let since = self.nap.ends();
                self.woke(since.map(|t| (how, t)))
            }
        }
    }
    /// Stop writing for a while, or go on. A job that waits lets the others pass. Going on while somebody plays or records, or everything is paused: it goes on meanwhile.
    pub fn pause(self: &Arc<Self>, id: Id, on: bool) -> bool {
        // (whoever lets it go on is there: the Mac is awake, and what stands still for its sleep goes on too)
        if !on {
            self.alive("a render was resumed")
        }
        let k = self.key(id);
        let (front, all) = if on { (None, 0) } else { (self.front.now(), self.front.paused()) };
        let mut g = self.jobs.lock();
        let Some(j) = g.get_mut(&k).filter(|j| j.st.live()) else { return false };
        j.ctl.pause.store(on, Release);
        let was = std::mem::replace(&mut j.st.paused, on);
        let mine = !on && !j.st.background;
        let for_front = front.is_some() || j.ctl.held.lock().is_some_and(|w| w != crate::background::Why::Paused);
        let through = mine && for_front && !j.ctl.through.swap(true, AcqRel);
        let let_by = mine && all != 0 && j.ctl.let_by.swap(all, AcqRel) != all;
        drop(g);
        if was != on || through || let_by {
            self.log(&k, if on { What::Paused } else { What::Resumed }, if through { THROUGH } else { "" })
        }
        self.kick();
        self.tell();
        true
    }
    /// Forget what is known about a job that is not being rendered.
    pub fn forget(&self, id: Id) {
        let k = self.key(id);
        let mut g = self.jobs.lock();
        if g.get(&k).is_some_and(|j| !j.st.live()) {
            g.remove(&k);
        }
        drop(g);
        let uuid = self.doc.snapshot().uuid.clone();
        self.load_past(&uuid);
        if self.past.lock().1.remove(&id).is_some() {
            self.remember(&uuid);
        }
        self.tell();
    }
    /// Jobs that are being rendered, or wait for it, of timelines for which `of` is true.
    pub fn rendering(&self, of: &dyn Fn(&Project, &Sequence) -> bool) -> Vec<(Id, String)> {
        self.jobs.lock().values().filter(|j| j.st.live() && of(&j.project, &j.seq)).map(|j| (j.st.id, j.st.name.clone())).collect()
    }
    /// Jobs of any project that are rendered or wait for it, and where they write.
    pub fn writing(&self) -> Vec<(Id, String)> {
        self.jobs.lock().values().filter(|j| j.st.live()).map(|j| (j.st.id, j.st.path.clone())).collect()
    }
    /// Forgets what is finished of the project that is open.
    pub fn clear_finished(&self) {
        let uuid = self.doc.snapshot().uuid.clone();
        self.jobs.lock().retain(|_, j| j.st.live() || j.project.uuid != uuid);
        self.tell();
    }
    /// Wait until the job leaves Queued/Running or the timeout passes.
    pub fn wait(&self, id: Id, timeout: std::time::Duration) -> Option<JobStatus> {
        let end = Instant::now() + timeout;
        let k = self.key(id);
        let mut g = self.jobs.lock();
        loop {
            let Some(s) = g.get(&k).map(|j| j.st.clone()) else {
                drop(g);
                return self.status(id);
            };
            if !s.live() || Instant::now() >= end {
                return Some(s);
            }
            self.cv.wait_until(&mut g, end);
        }
    }

    // ---------------------------------------------------------------- rendering
    /// How the pictures of a render are made; the viewer shows them with the same, and a finished file is compared with them.
    pub fn opts(p: &Project, seq: &Sequence, s: &ExportSettings) -> RenderOpts {
        let (w, h) = s.frame_size(seq);
        let key = matte_of(seq, &s.matte_of).ok().flatten();
        RenderOpts {
            key,
            only: key.map(|k| k.0).filter(|c| *c != 0),
            quality: Quality::High,
            exact: true,
            bypass_grades: s.bypass_grades,
            raw: s.raw,
            proxy: s.use_proxies,
            hide_subtitles: !s.burn_subtitles || key.is_some() || s.carries_subtitles(),
            subtitles_of: crate::subtitles::burnt(seq, &s.burn_track).unwrap_or(Some(0)),
            hide_watermark: s.without_watermark || key.is_some(),
            transparent: s.alpha != Alpha::None,
            output: (s.dcp.on() || !s.color_space.is_empty() || !seq.output.is_empty()).then(|| s.space(p, seq)),
            peak_nits: Some(s.peak(p, seq)),
            unfinished: s.unfinished,
            beyond: s.beyond(),
            eye: if seq.stereo { s.eyes as u8 } else { 0 },
            ..RenderOpts::new(w, h)
        }
    }
    /// The mix of a render, at its loudness when one is asked for.
    fn mix_of(&self, p: &ProjectRef, seq: &SequenceRef, range: (i64, i64), s: &ExportSettings, ctl: &Ctl, rep: &Report) -> Result<Box<dyn MixSource>> {
        if let Some(e) = s.bed_problem(seq) {
            bail!("{e}")
        }
        let f = self.mixer(p, seq, s)?;
        if let Some(a) = self.assets.lock().clone() {
            let v = pn_audio::offline::missing_media_until(p, seq, s.sample_rate, samples(seq, range, s.sample_rate), &*a, &|| ctl.cancelled());
            ctl.check()?;
            if !v.is_empty() {
                return Err(anyhow!(Unread { text: unheard(p, &v), media: v, frame: -1, concealable: false }));
            }
        }
        let m = AsWritten::new(f, p, seq, range, s, Some(ctl.cancel.clone()), &|x| rep.stage(Stage::Loudness, x), &|| ctl.check())?;
        if let Some((_, done)) = m.normal {
            rep.update(|st| st.normalised = Some(done));
            if done.missed() {
                rep.warn(&[format!("loudness is {:.1} LUFS instead of {:.1}: the peaks meet the limit of {:.1} dBTP; treat them in the mix or lower the target", done.lufs, done.target, s.true_peak)]);
            }
        }
        m.open()
    }
    fn mixer(&self, p: &ProjectRef, seq: &SequenceRef, s: &ExportSettings) -> Result<MixFactory> {
        let f = self.mix.lock().clone().context("the audio engine is not available")?;
        crate::plugins::needed_in(p, seq, s.audio_tracks != Streams::Main)?;
        Ok(f)
    }
    /// What a render with these settings writes as its sound, for whoever compares a file with it. It is measured first when it has a loudness.
    pub fn sound_as_written(&self, p: &ProjectRef, seq: &SequenceRef, range: (i64, i64), s: &ExportSettings, told: &dyn Fn(f32), go_on: &dyn Fn() -> Result<()>) -> Result<AsWritten> {
        AsWritten::new(self.mixer(p, seq, s)?, p, seq, range, s, None, told, go_on)
    }
    #[allow(clippy::too_many_arguments)]
    fn movie(
        &self,
        p: &ProjectRef,
        seq: &SequenceRef,
        range: (i64, i64),
        s: &ExportSettings,
        path: &std::path::Path,
        ctl: &Ctl,
        rep: &Report,
        taken: Taken,
        // pictures that are there already, as they are coded: nothing is rendered
        coded: Option<&through::Whole>,
    ) -> Result<(u64, PathBuf)> {
        let place = ahead::Place::default();
        std::thread::scope(|scope| {
            // (it ends with the pictures, however they end)
            let place = ahead::Until(&place);
            // (where nothing is rendered there is nothing to get ready for)
            if coded.is_none() && !s.supplements() {
                let (plugs, held) = (pn_model::plug::now(), pn_render::held::now());
                scope.spawn(move || {
                    let _plugs = plugs.bind();
                    let _held = held.as_ref().map(|h| h.bind());
                    ahead::run(&self.frames, p, seq, range, s, place.0)
                });
            }
            self.pictures(p, seq, range, s, path, ctl, rep, taken, coded, place.0)
        })
    }
    #[allow(clippy::too_many_arguments)]
    fn pictures(
        &self,
        p: &ProjectRef,
        seq: &SequenceRef,
        range: (i64, i64),
        s: &ExportSettings,
        path: &std::path::Path,
        ctl: &Ctl,
        rep: &Report,
        taken: Taken,
        coded: Option<&through::Whole>,
        place: &ahead::Place,
    ) -> Result<(u64, PathBuf)> {
        let o = Self::opts(p, seq, s);
        let out_id = o.output.clone().unwrap_or_else(|| p.color.output.clone());
        let out = space(&out_id);
        let (pr, tr, mx) = movie_tags(out, s.tags);
        if let Some(t) = untold(&out_id, out, (pr, tr, mx)) {
            rep.warn(&[t])
        }
        if seq.stereo && !writes_eyes(s) && s.eyes == Eyes::Shown {
            rep.warn(&["the timeline has both eyes and the file one picture a frame, that of the eye which a flat picture shows: both are written by HEVC without transparency, in one pass, or both in one picture (eyes: side_by_side, top_bottom, anaglyph)".into()])
        }
        let levels = s.levels();
        let rate = s.rate.unwrap_or(seq.rate);
        let audio_on = s.audio != AudioCodec::None && seq.audio.iter().any(|t| !t.clips.is_empty()) && self.mix.lock().is_some();
        // (more than two: the main output as it is, `bed_problem`)
        let bed = Some(s.sound_format()).filter(|f| f.pairs() > 1);
        let channels = bed.map_or(s.audio_channels.clamp(1, 2), |f| f.channels() as u32);
        let hdr = out.tf == Transfer::Pq;
        // read ahead of the writer: it creates the file
        let recorded = audio_on && !s.recorded.is_empty();
        let stems = if audio_on && !recorded { streams::Stems::of(p, seq, s) } else { Default::default() };
        let mut mix = stems.open(|p, seq, s| self.mix_of(p, seq, range, s, ctl, rep), s)?;
        let mut labels = stems.labels();
        if recorded {
            let a = self.assets.lock().clone().context("the audio engine is not available")?;
            (labels, mix) = streams::recorded(p, seq, s, &*a, &ctl.cancel)?
        }
        let (t0, pace) = (seq.rate.from_frame(range.0), s.pace(seq));
        let a0 = t0.to_scale(s.sample_rate as i64);
        if let Some(x) = pace {
            mix = mix.into_iter().map(|m| Box::new(tempo::Paced::new(m, a0, x)) as Box<dyn MixSource>).collect();
            rep.warn(&[crate::job::every_frame(seq.rate, rate)]);
        }
        rep.stage(Stage::Rendering, 0.0);
        let tc = crate::job::start_timecode(seq, range.0, rate).filter(|_| s.timecode_track);
        let ws = WriterSettings {
            width: o.w,
            height: o.h,
            rate,
            primaries: pr,
            transfer: tr,
            matrix: mx,
            master_max: if hdr { chosen(s.master_max, s.peak(p, seq)) } else { 0.0 },
            master_min: if hdr { chosen(s.master_min, 0.0001) } else { 0.0 },
            master_display: s.master_display,
            // what the pictures have is known when they are rendered
            max_cll: if hdr { chosen(s.max_cll, s.peak(p, seq)) } else { 0.0 },
            max_fall: if hdr { chosen(s.max_fall, s.peak(p, seq) * 0.4) } else { 0.0 },
            audio: if mix.is_empty() { AudioCodec::None } else { s.audio },
            audio_channels: channels,
            subtitles: if s.embed_subtitles && !s.closed_captions() { crate::subtitles::tracks_at(seq, range, pace) } else { vec![] },
            webvtt: s.embed_as == EmbedAs::Webvtt,
            start_timecode: tc.map(|t| t.0),
            drop_frame: tc.is_some_and(|t| t.1),
            replace: matches!(taken, Taken::Only(_)),
            only: if let Taken::Only(was) = taken { Some(was) } else { None },
            beside: rep.beside.clone(),
            alpha: (s.alpha != Alpha::None).then_some(s.alpha == Alpha::Premultiplied),
            streams: labels,
            chapters: if s.chapters { chapters(seq, range).into_iter().map(|(t, n)| (tempo::then(t, pace), n)).collect() } else { vec![] },
            cover: cover(s)?,
            par: s.par_of(seq),
            // (a frame of another shape is no picture of everything around)
            // (both eyes beside each other: twice as wide, above each other: twice as high)
            sphere: seq.sphere && !seq.vr180 && eyes_shape(o.w, o.h, seq, s) == (2, 1),
            half: seq.sphere && seq.vr180 && eyes_shape(o.w, o.h, seq, s) == (1, 1),
            layout: if seq.stereo { [0, 0, 0, 2, 1, 0][s.eyes as usize] } else { 0 },
            eyes: both_eyes(p, seq, s),
            credentials: credentials::wanted(p, seq, (t0, seq.rate.from_frame(range.1)), s, &|t| tempo::then(t - t0, pace)),
            ..s.coding()
        };
        // (frame by frame, or as long as the timeline)
        let each = rate == seq.rate || pace.is_some();
        let total = if each {
            range.1 - range.0
        } else {
            rate.to_frame(seq.rate.from_frame(range.1) - seq.rate.from_frame(range.0) - Time(1)) + 1
        };
        // several encoders at once: each has its part of the movie, and whoever reads for it stays there
        // (a DCP: one writer, which knows its frames, reels and title)
        let split = if ws.dcp.is_some() || ws.imf.is_some() { None } else { pn_media::Split::of(&ws, s.encoders(), total) };
        // what is said of every picture for displays that map its light
        let (dynamic, said) = crate::dynamic_hdr::of_render(p, seq, s, range, rate, total, tr, &|| ctl.cancelled())?;
        rep.warn(&said);
        let (captions, said) = if s.closed_captions() { crate::subtitles::closed(seq, range, rate, each)? } else { Default::default() };
        rep.warn(&said);
        let ws = WriterSettings { split, dynamic, captions, dolby_vision: s.dynamic_hdr == crate::dynamic_hdr::Carry::Dv84, ..ws };
        // (their look, which other movies have no place for)
        let captions = if s.embed_subtitles && (ws.dcp.is_some() || ws.imf.is_some()) { crate::captions::of(seq, range, s, rate)? } else { Default::default() };
        rep.warn(&captions.notes);
        let (cues, font_data) = (captions.cues, captions.font);
        // (markers of the timeline that have the names of a cinema's)
        let frame = |t: Time| if each { seq.rate.to_frame_round(t) - range.0 } else { ((t - t0).secs() * rate.fps()).round() as i64 };
        let markers: Vec<(String, i64)> = seq.markers.iter().filter(|m| !m.off && pn_media::MARKERS.contains(&m.name.trim())).map(|m| (m.name.trim().to_string(), frame(m.t))).collect();
        let ws = match ws.dcp.clone() {
            Some(d) => {
                let title = path.file_stem().map_or_else(String::new, |x| x.to_string_lossy().into_owned());
                let reel_frames = s.dcp.reel_minutes.max(0) * 60 * rate.nominal();
                WriterSettings { dcp: Some(pn_media::DcpPackage { frames: total, reel_frames, title, cues: cues.clone(), font_data, markers, vault: crate::cinema::vault(s.dcp.encrypt)?, ..d }), ..ws }
            }
            None => ws,
        };
        let ws = match ws.imf.clone() {
            Some(m) => {
                let title = path.file_stem().map_or_else(String::new, |x| x.to_string_lossy().into_owned());
                WriterSettings { imf: Some(pn_media::ImfPackage { frames: total, title, cues, ..m }), ..ws }
            }
            None => ws,
        };
        rep.warn(&pn_media::dcp_notes(&ws));
        let (ws, split) = if coded.is_some() { (through::settings(ws), None) } else { (ws, split) };
        let frame = Framing::new(p, seq, s, o.w, o.h).whole(range)?;
        let mut w = writer(path, &ws)?;
        let meter = if hdr { Some(crate::light::Meter::new()?) } else { None };
        let r = (|| -> Result<()> {
            rep.total(total);
            let mut a_done = 0i64;
            let q = &gpu().background;
            let mut inflight: std::collections::VecDeque<(i64, NewPixelBuffer, Fence, Tex, Option<crate::light::Reading>, Option<(NewPixelBuffer, Fence, Tex)>)> = Default::default();
            // of a movie of two eyes every frame is drawn twice
            let eyes = ws.eyes.is_some();
            let o = RenderOpts { eye: eyes as u8, ..o };
            let mut light = crate::light::Light::default();
            let (mut appended, mut planned) = (0i64, if ws.two_passes { total * 2 } else { total });
            let readers: Vec<_> = (0..split.filter(|x| !x.alone).map_or(1, |x| x.lanes.max(1))).map(|_| self.frames.reader(Priority::Background)).collect();
            let mut kept = self.deliver(s);
            // timeline frames between two pictures
            let step = (seq.rate.fps() / rate.fps() - 1e-6).ceil().max(1.0) as i64;
            let mut order: Box<dyn Iterator<Item = i64>> = match split {
                None => Box::new(0..total),
                Some(x) => Box::new(x.order(total).into_iter()),
            };
            // the sound up to where so many pictures end
            let mut sound = |w: &mut Box<dyn pn_media::MovieWriter>, made: i64| -> Result<()> {
                if mix.is_empty() {
                    return Ok(());
                }
                // keep audio slightly ahead of video for interleaving
                let want = if pace.is_some() { rate.from_frame(made).to_scale(s.sample_rate as i64) } else { (t0 + rate.from_frame(made)).to_scale(s.sample_rate as i64) - a0 };
                let len = (want - a_done).max(0) as usize;
                if len > 0 {
                    for (k, m) in mix.iter_mut().enumerate() {
                        if bed.is_some() || recorded {
                            let mut buf = vec![0f32; len * if recorded { m.bed_channels() } else { bed.map_or(2, |f| f.channels()) }];
                            m.render_bed(a0 + a_done, &mut buf)?;
                            w.append_stream(k, &buf)?;
                            continue;
                        }
                        let mut buf = vec![0f32; len * 2];
                        m.render(a0 + a_done, &mut buf)?;
                        w.append_stream(k, &to_channels(buf, channels))?;
                    }
                    // once a second, and at the end
                    if want / s.sample_rate as i64 != a_done / s.sample_rate as i64 || made == total {
                        let heard = pace.map_or(want, |(n, d)| mul_div(want, n, d));
                        self.sound_whole(p, seq, (a0, a0 + heard), s, rep)?
                    }
                    a_done = want
                }
                Ok(())
            };
            // a picture, or that of one eye, into a buffer of the writer
            let draw = |n: i64, plan: &Plan, pb: &NewPixelBuffer, kept: &mut Option<crate::cache::deliver::Deliver>, frames: &crate::frames::Reader| -> Result<(Fence, Tex, Option<crate::light::Reading>)> {
                let (right, f) = (plan.opts.eye == 2 && eyes, seq.rate.to_frame(plan.t));
                let mut cmd = q.cmd(if right { "export.right" } else { "export" });
                let ready = kept.as_mut().and_then(|k| k.picture(plan, frames, q, &mut cmd));
                let tex = match ready {
                    Some(t) => t,
                    None => {
                        let set = {
                            let _p = perf::scope("export.wait_frames");
                            had(frames, plan, f, p, rep)?
                        };
                        let lookup = frames.lookup(&set);
                        let tex = plan.target(q, fmt::RGBA16F);
                        let info = Renderer::global().render(&mut cmd, plan, &lookup, &tex, q)?;
                        rep.warn(&info.warnings);
                        all_drawn(&info, f)?;
                        whole(p, &set, info.complete, f, step, s.damaged, rep)?;
                        tex
                    }
                };
                // (one that was kept does not know)
                tex.set_beyond(plan.reaches_beyond());
                let seed = (n as u32).wrapping_mul(2654435761) | 1;
                if s.alpha == Alpha::None || right {
                    to_pixel_buffer(&mut cmd, &tex, pb, mx, levels, seed)?;
                } else {
                    let straight = if s.alpha == Alpha::Straight { Some(pn_render::alpha::straighten(&mut cmd, q, &tex)?) } else { None };
                    to_pixel_buffer(&mut cmd, straight.as_ref().unwrap_or(&tex), pb, mx, levels, seed)?;
                    pn_render::alpha::to_plane(&mut cmd, &tex, pb, 2)?;
                }
                let lit = meter.as_ref().filter(|_| !right).map(|m| m.record(&mut cmd, q, &tex));
                Ok((cmd.commit(), tex, lit))
            };
            // until it is drawn; once more when the GPU gave up meanwhile
            let drawn = |n: i64, eye: u8, pb: &NewPixelBuffer, made: (Fence, Tex, Option<crate::light::Reading>), frames: &crate::frames::Reader| {
                let mut made = Some(made);
                pn_gpu::lost::retried(&|| ctl.cancelled(), || {
                    let (f, tex, lit) = match made.take() {
                        Some(m) => m,
                        None => {
                            let t = if each { seq.rate.from_frame(range.0 + n) } else { seq.rate.snap_down(t0 + rate.from_frame(n)) };
                            let (fp, fs) = frame.at(t);
                            draw(n, &Plan::build(&fp, &fs, t, &RenderOpts { eye, ..o.clone() }), pb, &mut None, frames)?
                        }
                    };
                    f.wait()?;
                    Ok((tex, lit))
                })
            };
            // (pictures of this pass: all of them, and of a second one those that the encoder wants again)
            let (mut these, mut made) = (total, 0i64);
            ctl.encodes.store(coded.is_none() && !s.supplements(), Release);
            if let Some(from) = coded {
                through::copy(&mut w, from, &|| ctl.check(), &mut |w, made| {
                    rep.frames(made);
                    sound(w, made)
                })?;
            }
            // a package that supplements another one plays its pictures: its sound alone is made, a second at a time
            let own = !s.supplements();
            if !own {
                for made in (0..total).step_by(rate.nominal().max(1) as usize).skip(1).chain([total]) {
                    ctl.check()?;
                    sound(&mut w, made)?;
                    rep.frames(made);
                }
            }
            loop {
                let Some(n) = order.next().filter(|_| coded.is_none() && own) else {
                    let Some(again) = w.next_pass()? else { break };
                    let again: Vec<i64> = again.into_iter().flat_map(|(a, b)| a.max(0)..b.min(total)).collect();
                    (these, made) = (again.len() as i64, 0);
                    planned = total + these;
                    order = Box::new(again.into_iter());
                    continue;
                };
                made += 1;
                place.at(n);
                ctl.check()?;
                let frames = &readers[split.map_or(0, |x| x.lane(n)) % readers.len()];
                autorelease(|| -> Result<()> {
                    let t = if each { seq.rate.from_frame(range.0 + n) } else { seq.rate.snap_down(t0 + rate.from_frame(n)) };
                    let (fp, fs) = frame.at(t);
                    let plan = Plan::build(&fp, &fs, t, &o);
                    frames.hint(&plan, 1, 8, seq.rate);
                    if n % 12 == 0 {
                        let (at, span) = (|k: i64| Plan::build(&fp, &fs, t + seq.rate.frame_dur() * k, &o), seq.rate.nominal() / 2);
                        frames.hint_next(&plan, &at(span), span, &|k| Some(at(k)), 1, 4, seq.rate)
                    }
                    let pb = {
                        let _p = perf::scope("export.wait_encoder");
                        w.pixel_buffer_of(n)?
                    };
                    let (fence, tex, lit) = draw(n, &plan, &pb, &mut kept, frames)?;
                    let other = match eyes {
                        false => None,
                        true => {
                            let plan = Plan::build(&fp, &fs, t, &RenderOpts { eye: 2, ..o.clone() });
                            let pb = w.pixel_buffer_of(n)?;
                            let (fence, tex, _) = draw(n, &plan, &pb, &mut None, frames)?;
                            Some((pb, fence, tex))
                        }
                    };
                    inflight.push_back((n, pb, fence, tex, lit, other));
                    let stands = ctl.stands();
                    let most = if stands { 0 } else { 4 };
                    while inflight.len() > most || (made == these && !inflight.is_empty()) {
                        let (k, pb, f, tex, lit, other) = inflight.pop_front().unwrap();
                        let (tex, lit) = {
                            let _p = perf::scope("export.wait_gpu");
                            drawn(k, eyes as u8, &pb, (f, tex, lit), frames)?
                        };
                        if let Some(x) = lit {
                            light.join(x.read());
                        }
                        self.show(rep.key, tex);
                        let _p = perf::scope("export.append");
                        match other {
                            None => w.append_video(k, pb.freeze())?,
                            Some((right, f, tex)) => {
                                drawn(k, 2, &right, (f, tex, None), frames)?;
                                w.append_eyes(k, pb.freeze(), right.freeze())?
                            }
                        }
                        appended += 1;
                        rep.frames(if ws.two_passes { (appended * total / planned.max(1)).min(total) } else { appended })
                    }
                    // what it stands still for (the Mac sleeps, it is paused, a person plays or records) finds nothing of it in the encoder
                    if stands && inflight.is_empty() {
                        w.rest()?;
                        ctl.stand()
                    }
                    Ok(())
                })?;
                if !ws.two_passes {
                    sound(&mut w, made)?
                }
            }
            if ws.two_passes {
                // what was encoded is written along with it
                for made in (0..total).step_by(rate.nominal().max(1) as usize).skip(1).chain([total]) {
                    ctl.check()?;
                    sound(&mut w, made)?
                }
            }
            if let Some(k) = &kept {
                rep.update(|st| st.kept_frames = k.used.min(total as _));
                if let Some(why) = &k.broken {
                    rep.warn(&[format!("pictures of the render cache were not used any more: {why}")])
                }
            }
            if hdr && coded.is_none() && own {
                w.set_light(chosen(s.max_cll, light.max_cll), chosen(s.max_fall, light.max_fall))?;
                rep.update(|st| st.light = Some(light));
            }
            (rep.still)()
        })();
        // (what comes after it waits where it is: no frame of it is drawn any more)
        ctl.encodes.store(false, Release);
        match r {
            Ok(()) => {
                let (size, at, said) = w.finish_told()?;
                rep.warn(&said);
                // (sound of an earlier render that had more streams belongs to pictures that are not there any more)
                let next = pn_media::atom_sound(&at, if ws.audio == AudioCodec::None { 1 } else { ws.streams.len().max(1) + 1 });
                if ws.op_atom && ws.replace && next.exists() {
                    rep.warn(&[format!("{} lies beside the pictures from before and does not belong to them", file_name(&next.to_string_lossy()))]);
                }
                if s.capped() {
                    rep.held(&at, &ws)
                }
                Ok((size, at))
            }
            Err(e) => {
                w.cancel();
                Err(e)
            }
        }
    }
    /// Sound up to a time of the timeline (it has been mixed): where its media is damaged it is silent. Listed, or the end of the render.
    fn sound_whole(&self, p: &ProjectRef, seq: &SequenceRef, span: (i64, i64), s: &ExportSettings, rep: &Report) -> Result<()> {
        let Some(a) = self.assets.lock().clone() else { return Ok(()) };
        let found = pn_audio::offline::damaged_media(p, seq, s.sample_rate, span, &*a);
        let Some(first) = found.iter().min_by_key(|d| d.from) else { return Ok(()) };
        rep.ledger.lock().sound(p, seq, &found);
        if s.damaged == Damaged::Conceal {
            return Ok(());
        }
        let name = p.media.get(&first.media).map_or("?", |m| m.name.as_str());
        let tc = seq.rate.timecode(seq.rate.to_frame(first.from + seq.start_tc), seq.drop_frame);
        let text = format!("the sound of {name} is damaged at {tc} and would be silent there");
        Err(anyhow!(Unread { media: vec![first.media], frame: -1, text, concealable: true }))
    }
    /// How much of a render that failed is damaged: decodes the media it is about, and nothing else. (everything was looked at, only damage was
    /// found).
    fn survey(&self, p: &ProjectRef, seq: &SequenceRef, range: (i64, i64), s: &ExportSettings, u: &Unread, rep: &Report) -> (bool, bool) {
        const LIMIT: Duration = Duration::from_secs(30);
        rep.stage(Stage::Checking, 0.0);
        let o = Self::opts(p, seq, s);
        let frames = self.frames.reader(Priority::Background);
        let mine = |n: &Need| u.media.contains(&n.media);
        let stop = || rep.ctl.cancelled();
        let (t0, from) = (Instant::now(), if u.frame < 0 { range.1 } else { u.frame.clamp(range.0, range.1) });
        let mut only = true;
        for f in from..range.1 {
            if stop() || t0.elapsed() > LIMIT {
                return (false, only);
            }
            autorelease(|| {
                let plan = Plan::build(p, seq, seq.rate.from_frame(f), &o);
                frames.hint_of(&plan, 1, 12, seq.rate, &mine);
                let set = frames.collect_of(&plan, Some(&stop), &mine);
                only &= set.faults.iter().all(|x| x.shown || x.fault == Fault::Cancelled);
                let mut l = rep.ledger.lock();
                set.faults.iter().filter(|x| x.shown).for_each(|x| l.picture(p, f, 1, x));
            });
            if f % 8 == 0 {
                rep.stage(Stage::Checking, (f - from) as f32 / (range.1 - from).max(1) as f32)
            }
        }
        // sound that was conformed by now
        if u.frame < 0 || s.audio != AudioCodec::None {
            let span = samples(seq, range, s.sample_rate);
            let _ = self.sound_whole(p, seq, span, &ExportSettings { damaged: Damaged::Conceal, ..s.clone() }, rep);
        }
        (true, only)
    }
    /// Keep a written frame for the job's card, a few times a second.
    fn show(&self, key: &JobKey, tex: Tex) {
        let mut v = self.preview.lock();
        if v.as_ref().is_none_or(|x| x.0 != *key || x.2.elapsed() > Duration::from_millis(300)) {
            *v = Some((key.clone(), tex, Instant::now()));
        }
    }
    /// The same of a picture that is not on the GPU: as large as the queue shows it.
    fn show_small(&self, key: &JobKey, img: &Image) {
        if self.preview.lock().as_ref().is_some_and(|x| x.0 == *key && x.2.elapsed() <= Duration::from_millis(300)) {
            return;
        }
        let k = (img.w.max(img.h) / 320).max(1);
        let (w, h) = ((img.w / k).max(1), (img.h / k).max(1));
        let at = |x: u32, y: u32| img.px[((y * k).min(img.h - 1) * img.w + (x * k).min(img.w - 1)) as usize];
        let px: Vec<u8> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).flat_map(|(x, y)| at(x, y).map(|v| half::f16::from_f32(v).to_le_bytes()).concat()).collect();
        self.show(key, gpu().background.texture_from(w, h, fmt::RGBA16F, &px));
    }
    fn images(
        &self,
        p: &ProjectRef,
        seq: &SequenceRef,
        range: (i64, i64),
        s: &ExportSettings,
        path: &std::path::Path,
        ctl: &Ctl,
        rep: &Report,
        agreed: &Agreed,
    ) -> Result<(u64, PathBuf)> {
        let o = Self::opts(p, seq, s);
        let mut at = path.to_path_buf();
        let name = |n: i64| if s.kind == Kind::Still { path.into() } else { frame_path(path, n) };
        let frame = Framing::new(p, seq, s, o.w, o.h).whole(range)?;
        let (a, b) = if s.kind == Kind::Still { (range.0, range.0 + 1) } else { range };
        let mut size = 0;
        let frames = self.frames.reader(Priority::Background);
        let out = o.output.as_deref().unwrap_or(&p.color.output);
        let (id, out) = pn_color::find_space(out).map_or((out, out), |s| (s.id, s.name));
        if s.image_format.is_j2k() && id != "srgb" {
            rep.warn(&[format!("a codestream of JPEG 2000 has no place for its colour space ({out}): Pounce knows it again, other programs take it for sRGB unless they are told")]);
        }
        for f in a..b {
            ctl.check()?;
            autorelease(|| -> Result<()> {
                let t = seq.rate.from_frame(f);
                let (fp, fs) = frame.at(t);
                let plan = Plan::build(&fp, &fs, t, &o);
                frames.hint(&plan, 1, 6, seq.rate);
                let set = had(&frames, &plan, f, p, rep)?;
                let lookup = frames.lookup(&set);
                let q = &gpu().background;
                let img = pn_gpu::lost::retried(&|| ctl.cancelled(), || {
                    // files of 16 bits hold more than half floats do
                    let tex = q.texture(o.w, o.h, fmt::RGBA32F);
                    let mut cmd = q.cmd("export");
                    let info = Renderer::global().render(&mut cmd, &plan, &lookup, &tex, q)?;
                    cmd.commit().wait()?;
                    rep.warn(&info.warnings);
                    all_drawn(&info, f)?;
                    whole(p, &set, info.complete, f, 1, s.damaged, rep)?;
                    read_image(q, &tex, o.output.as_deref().unwrap_or(&p.color.output))
                })?;
                self.show_small(rep.key, &img);
                let img = laid_out(img, s.alpha, s.image_format);
                // every picture of a sequence is laid out alike, the opaque ones too
                let d = if s.image_format == ImageFormat::Exr {
                    pn_media::encode_exr(&img, s.alpha != Alpha::None, pn_media::Exr { compression: s.exr_compression, float: s.exr_float })?
                } else if s.image_format == ImageFormat::Htj2k {
                    pn_media::encode_htj2k(&img, s.alpha != Alpha::None, s.j2k_bits)?
                } else if s.image_format == ImageFormat::J2c {
                    pn_media::encode_j2c(&img, s.alpha != Alpha::None, s.j2k_bits)?
                } else if s.alpha == Alpha::None { encode_image(&img, s.image_format, 0.95)? } else { pn_media::encode_image_with_alpha(&img, s.image_format, 0.95)? };
                let mut d = d;
                if let Some((n, drop)) = crate::job::start_timecode(seq, f, seq.rate).filter(|_| s.timecode_track) {
                    pn_media::stamp_timecode(&mut d, s.image_format, n, seq.rate, drop);
                }
                size += d.len() as u64;
                let to = write_frame(&name(f), &d, agreed, f, s.kind)?;
                if s.kind == Kind::Still {
                    at = to;
                }
                Ok(())
            })?;
            rep.frames(f - a + 1);
        }
        Ok((size, at))
    }
    fn audio(
        &self,
        p: &ProjectRef,
        seq: &SequenceRef,
        range: (i64, i64),
        s: &ExportSettings,
        path: &std::path::Path,
        ctl: &Ctl,
        rep: &Report,
        agreed: &Agreed,
    ) -> Result<(u64, PathBuf)> {
        if s.audio_tracks != Streams::Main {
            return self.stem_files(p, seq, range, s, path, ctl, rep, agreed);
        }
        let one = alone::of(p, seq, &s.audio_of)?;
        let (p, seq) = (&one.0, &one.1);
        let mut m = self.mix_of(p, seq, range, s, ctl, rep)?;
        rep.stage(Stage::Rendering, 0.0);
        let rate = s.sample_rate;
        let (a, b) = (seq.rate.from_frame(range.0).to_scale(rate as i64), seq.rate.from_frame(range.1).to_scale(rate as i64));
        let channels = s.audio_channels.clamp(1, 2);
        let bed = Some(s.sound_format()).filter(|f| f.pairs() > 1);
        let mut w = alone::Writer::create(path, s, cover(s)?, if s.chapters { chapters(seq, range) } else { vec![] }, agreed.whole())?;
        let mut at = a;
        while at < b {
            ctl.check()?;
            let n = (b - at).min(rate as i64);
            match bed {
                Some(f) => {
                    let mut buf = vec![0f32; n as usize * f.channels()];
                    m.render_bed(at, &mut buf)?;
                    w.write(&buf)?
                }
                None => {
                    let mut buf = vec![0f32; n as usize * 2];
                    m.render(at, &mut buf)?;
                    w.write(&to_channels(buf, channels))?
                }
            }
            at += n;
            self.sound_whole(p, seq, (a, at), s, rep)?;
            rep.frames((at - a) * (range.1 - range.0) / (b - a).max(1));
        }
        let at = w.finish()?;
        Ok((std::fs::metadata(&at)?.len(), at))
    }
}
/// A value that was chosen, else the automatic one.
fn chosen(v: f32, auto: f32) -> f32 {
    if v > 0.0 { v } else { auto }
}
/// The chapters of the range, from its beginning (`pn_model::edit::chapters`); one without a title is left out.
pub fn chapters(seq: &Sequence, range: (i64, i64)) -> Vec<(Time, String)> {
    let (a, b) = (seq.rate.from_frame(range.0), seq.rate.from_frame(range.1));
    pn_model::edit::chapters(seq, a, b).into_iter().filter(|c| !c.title.is_empty()).map(|c| (c.t - a, c.title)).collect()
}
/// The cover picture as players take it: JPEG and PNG files as they are, others as JPEG.
fn cover(s: &ExportSettings) -> Result<Vec<u8>> {
    if s.cover.is_empty() {
        return Ok(vec![]);
    }
    let p = abs_path(&s.cover);
    let d = pn_base::bounded::read(&p, pn_base::bounded::DOCUMENT).with_context(|| format!("the cover {} cannot be read", p.display()))?;
    if d.starts_with(&[0xff, 0xd8]) || d.starts_with(b"\x89PNG") {
        return Ok(d);
    }
    encode_image(&load_image(&p)?, ImageFormat::Jpeg, 0.92)
}
/// A composite (premultiplied) as a picture file holds it. Files of this writer have straight colours, EXR multiplies them itself.
fn laid_out(mut img: Image, alpha: Alpha, f: ImageFormat) -> Image {
    let straight = match alpha {
        Alpha::None => return img,
        // by convention colours in EXR are premultiplied
        Alpha::Straight => true,
        Alpha::Premultiplied => f == ImageFormat::Exr,
    };
    // EXR with straight colours: what the writer multiplies is divided twice
    let twice = f == ImageFormat::Exr && alpha == Alpha::Straight;
    for p in img.px.iter_mut().filter(|p| p[3] < 1.0) {
        let a = p[3].max(0.0);
        let k = if !straight {
            1.0
        } else if a < 1e-6 {
            0.0
        } else if twice {
            1.0 / (a * a)
        } else {
            1.0 / a
        };
        *p = [p[0] * k, p[1] * k, p[2] * k, a];
    }
    img
}
/// Frames of a timeline as samples.
pub(crate) fn samples(s: &Sequence, range: (i64, i64), rate: u32) -> (i64, i64) {
    (s.rate.from_frame(range.0).to_scale(rate as i64), s.rate.from_frame(range.1).to_scale(rate as i64))
}
/// Names media whose sound cannot be read.
pub fn unheard(p: &Project, ids: &[Id]) -> String {
    let names: Vec<&str> = ids.iter().take(3).map(|i| p.media.get(i).map_or("?", |m| m.name.as_str())).collect();
    let more = if ids.len() > 3 { format!(" and {} more", ids.len() - 3) } else { String::new() };
    format!("the sound of {}{more} cannot be read; relink it or disable its clips", names.join(", "))
}
/// A picture takes its name: over what was agreed to, else a still under the next number, and a frame is an error.
fn write_frame(to: &std::path::Path, d: &[u8], agreed: &Agreed, n: i64, kind: Kind) -> Result<PathBuf> {
    if kind == Kind::Still {
        return write_output(to, d, agreed.whole());
    }
    write_output(to, d, agreed.frame(n)).map_err(|e| {
        let other = agreed.0.is_some() && e.chain().any(|c| c.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == std::io::ErrorKind::AlreadyExists));
        if other { stays(to) } else { e }
    })
}
/// Interleaved stereo as the file wants it.
fn to_channels(x: Vec<f32>, channels: u32) -> Vec<f32> {
    if channels != 1 {
        return x;
    }
    x.as_chunks::<2>().0.iter().map(|f| (f[0] + f[1]) * 0.5).collect()
}

/// The writer of a movie. (Tests have one that encodes nothing.)
fn writer(path: &std::path::Path, ws: &WriterSettings) -> Result<Box<dyn pn_media::MovieWriter>> {
    #[cfg(test)]
    if let Some(w) = tests::Recorder::of(path, ws) {
        return Ok(w);
    }
    if ws.two_passes {
        if let pn_media::TwoPasses::Refuses(why) = pn_media::two_passes(ws, true) {
            bail!("{}", crate::job::one_pass(crate::job::codec_name(ws.codec), &why))
        }
    }
    create_writer(path, ws)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Did {
        /// Its number, and how light its middle is.
        Picture(i64, u8),
        /// Sample frames.
        Sound(usize),
        Pass,
    }
    #[derive(Default)]
    struct Seen2 {
        did: Vec<Did>,
        sound: Vec<f32>,
        ws: Option<WriterSettings>,
        /// What comes again in a second pass.
        again: Vec<(i64, i64)>,
        pass: u32,
        buffers: Vec<i64>,
        /// What lies there when it is finished.
        file: Vec<u8>,
        /// Pictures that it was given and has not given back: an encoder holds them until it is told to complete (`rest`, the end).
        flying: usize,
        /// How often it was told to give everything back, and how many were in flight when it was cancelled.
        rests: usize,
        cancelled: Option<usize>,
    }
    /// A writer that encodes nothing and remembers what it was given.
    pub struct Recorder(PathBuf, Arc<Mutex<Seen2>>);
    static RECORDERS: Mutex<Vec<(PathBuf, Arc<Mutex<Seen2>>)>> = Mutex::new(vec![]);
    impl Recorder {
        pub fn of(path: &Path, ws: &WriterSettings) -> Option<Box<dyn pn_media::MovieWriter>> {
            let s = RECORDERS.lock().iter().find(|r| r.0 == path)?.1.clone();
            s.lock().ws = Some(ws.clone());
            Some(Box::new(Recorder(path.into(), s)))
        }
    }
    impl pn_media::MovieWriter for Recorder {
        fn pixel_buffer(&self) -> Result<NewPixelBuffer> {
            PixelBuffer::new(64, 36, fourcc(b"420v"))
        }
        fn pixel_buffer_of(&mut self, n: i64) -> Result<NewPixelBuffer> {
            self.1.lock().buffers.push(n);
            self.pixel_buffer()
        }
        fn append_video(&mut self, n: i64, pb: PixelBuffer) -> Result<()> {
            let y = pb.map_read(0, |b, row| b[18 * row + 32])?;
            let mut s = self.1.lock();
            s.did.push(Did::Picture(n, y));
            s.flying += 1;
            Ok(())
        }
        fn rest(&mut self) -> Result<()> {
            let mut s = self.1.lock();
            (s.flying, s.rests) = (0, s.rests + 1);
            Ok(())
        }
        fn next_pass(&mut self) -> Result<Option<Vec<(i64, i64)>>> {
            let mut s = self.1.lock();
            if !s.ws.as_ref().is_some_and(|w| w.two_passes) || s.pass == 2 {
                return Ok(None);
            }
            s.did.push(Did::Pass);
            s.pass += 1;
            Ok(if s.pass == 1 { Some(s.again.clone()) } else { None })
        }
        fn append_stream(&mut self, _: usize, x: &[f32]) -> Result<()> {
            let mut s = self.1.lock();
            s.did.push(Did::Sound(x.len() / 2));
            s.sound.extend_from_slice(x);
            Ok(())
        }
        fn set_light(&mut self, _: f32, _: f32) -> Result<()> {
            Ok(())
        }
        fn finish_named(self: Box<Self>) -> Result<(u64, PathBuf)> {
            let mut s = self.1.lock();
            s.flying = 0;
            std::fs::write(&self.0, if s.file.is_empty() { &b"nothing"[..] } else { &s.file })?;
            Ok((7, self.0.clone()))
        }
        fn cancel(self: Box<Self>) {
            let mut s = self.1.lock();
            s.cancelled = Some(s.flying)
        }
    }
    /// A constant rate, after: the job says what the file holds of it, and is warned of nothing else than a rate that was not kept; a variable one says
    /// nothing. (The movies are of another program: 8 s, the third and the fourth flat.)
    #[test]
    fn what_a_constant_rate_came_to_is_said() {
        let d = std::env::temp_dir().join(format!("pn-constant-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let d = d.canonicalize().unwrap();
        let noise = "testsrc2=size=64x36:rate=25,noise=alls=60:allf=t,trim=duration=2";
        let filter = format!("{noise}[a];color=gray:size=64x36:rate=25,trim=duration=2[b];{noise}[c];[a][b][c]concat=n=3");
        let made = |name: &str, how: &[&str]| -> Option<Vec<u8>> {
            let f = d.join(name);
            let ok = std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-filter_complex", &filter, "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p"]).args(how).arg(&f).status();
            ok.is_ok_and(|s| s.success()).then(|| std::fs::read(&f).unwrap())
        };
        let Some(capped) = made("x.mp4", &["-b:v", "200k", "-maxrate", "200k", "-bufsize", "50k"]) else { return pn_base::skips::missing("ffmpeg") };
        let wild = made("y.mp4", &["-crf", "4"]).unwrap();
        let rate = FrameRate::new(25, 1);
        let mut p = Project::default();
        let mut c = pn_model::Clip { id: p.new_id(), kind: pn_model::ClipKind::Generator, generator: "solid".into(), dur: rate.from_frame(10), ..Default::default() };
        c.name = "x".into();
        let video = pn_model::Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
        let id = p.add_sequence(Sequence { rate, width: 64, height: 36, video: vec![Arc::new(video)], ..Default::default() });
        let e = crate::Engine::with(Document::new(p));
        e.sound.set_silent();
        let p = e.doc.snapshot();
        let seq = p.seq(id).cloned().unwrap();
        let run = |name: &str, file: &[u8], control: RateMode| {
            let f = d.join(name);
            RECORDERS.lock().push((f.clone(), Arc::new(Mutex::new(Seen2 { file: file.to_vec(), ..Default::default() }))));
            let s = ExportSettings { codec: VideoCodec::H264, bitrate_mbps: 0.25, rate_control: control, audio: AudioCodec::None, ..Default::default() };
            let j = e.exporter.add_snapshot(p.clone(), seq.clone(), &f, s, false).unwrap();
            let st = e.exporter.wait(j, Duration::from_secs(120)).unwrap();
            assert_eq!(st.state, JobState::Done, "{name}: {}", st.error);
            st
        };
        let st = run("a.mp4", &capped, RateMode::Constant);
        let h = st.rate.expect("what the file holds");
        assert!(h.kept() && h.asked == 0.25 && h.least < 0.1 && h.most > 0.15 && st.warnings.is_empty(), "{h:?} {:?}", st.warnings);
        assert!(serde_json::to_value(&st).unwrap()["rate"]["least"].as_f64() == Some(h.least), "the answer has it");
        let st = run("b.mp4", &wild, RateMode::Constant);
        assert!(!st.rate.unwrap().kept() && st.warnings.len() == 1 && st.warnings[0].contains("over the constant rate"), "{:?} {:?}", st.rate, st.warnings);
        let st = run("c.mp4", &wild, RateMode::Variable);
        assert!(st.rate.is_none() && st.warnings.is_empty(), "{:?}", st.warnings);
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// Whatever a render of a movie stands still for (somebody plays or records, it is paused, the Mac sleeps, paused while the Mac goes to sleep), it has given
    /// back every picture that it gave its encoder before, as before the Mac sleeps: no cancel, quit or long wait finds a compression session with frames in
    /// flight (docs/WORKING.md 1). The encoder is a stand-in that holds what it is given until it is told to complete.
    #[test]
    fn what_stands_still_has_nothing_in_the_encoder() {
        use crate::background::Why;
        let rate = FrameRate::new(25, 1);
        let mut p = Project::default();
        let c = pn_model::Clip { id: p.new_id(), kind: pn_model::ClipKind::Generator, generator: "noise".into(), dur: rate.from_frame(20_000), ..Default::default() };
        let video = pn_model::Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
        let id = p.add_sequence(Sequence { rate, width: 64, height: 36, video: vec![Arc::new(video)], ..Default::default() });
        let e = crate::Engine::with(Document::new(p));
        e.sound.set_silent();
        let front: Arc<Mutex<Option<Why>>> = Arc::default();
        let f = front.clone();
        e.exporter.set_front(move || *f.lock());
        let p = e.doc.snapshot();
        let seq = p.seq(id).cloned().unwrap();
        let d = std::env::temp_dir().join(format!("pn-in-flight-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let d = d.canonicalize().unwrap();
        #[track_caller]
        fn until(what: &str, f: &dyn Fn() -> bool) {
            let t = Instant::now();
            while !f() {
                assert!(t.elapsed() < Duration::from_secs(30), "{what}: not within 30 s");
                std::thread::sleep(Duration::from_millis(10))
            }
        }
        let x = &e.exporter;
        for how in ["plays", "records", "everything is paused", "paused", "asleep", "paused, then asleep"] {
            let f = d.join(format!("{}.mov", how.replace([',', ' '], "")));
            let seen = Arc::new(Mutex::new(Seen2::default()));
            RECORDERS.lock().push((f.clone(), seen.clone()));
            let s = ExportSettings { codec: VideoCodec::H264, bitrate_mbps: 1.0, audio: AudioCodec::None, ..Default::default() };
            let j = x.add_snapshot(p.clone(), seq.clone(), &f, s, false).unwrap();
            let done = || x.status(j).map_or(0, |s| s.frames_done);
            until(&format!("{how}: pictures"), &|| done() >= 12);
            assert!(x.works() && x.encodes(), "{how}: it has the encoder");
            let flying = || seen.lock().flying;
            match how {
                "plays" => *front.lock() = Some(Why::Playing),
                "records" => *front.lock() = Some(Why::Recording),
                "everything is paused" => e.background.pause_all(true),
                "paused" => assert!(x.pause(j, true)),
                "asleep" => assert!(x.rest(Duration::from_secs(20)), "it did not stand still before the Mac sleeps"),
                _ => {
                    assert!(x.pause(j, true));
                    assert!(x.rest(Duration::from_secs(20)), "it did not stand still before the Mac sleeps");
                    assert_eq!(flying(), 0, "{how}: the Mac may sleep, and the encoder has {} pictures of it", flying());
                }
            }
            // it stands still: it says that it does not work, and no picture comes any more (that alone is no sign of it: on a busy Mac a picture may take
            // longer than that, with others in the encoder)
            until("it stands still", &|| {
                let a = done();
                std::thread::sleep(Duration::from_millis(300));
                done() == a && !x.works() && !x.encodes()
            });
            let st = x.status(j).unwrap();
            assert_eq!(flying(), 0, "{how}: it stands still with {} pictures in the encoder: {st:?}", flying());
            assert!(seen.lock().rests > 0);
            // (who waits for a render that has the encoder waits no longer: a stream)
            assert!(!x.works() && !x.encodes(), "{how}: it stands still, and is said to work");
            match how {
                "plays" => assert_eq!(st.held, Some(Why::Playing)),
                "records" => assert_eq!(st.held, Some(Why::Recording)),
                "everything is paused" => assert_eq!(st.held, Some(Why::Paused)),
                _ => {}
            }
            // cancelled meanwhile: what it ends has nothing in it
            x.cancel(j);
            until("it ends", &|| x.status(j).is_some_and(|s| !s.live()));
            assert_eq!(seen.lock().cancelled, Some(0), "{how}");
            *front.lock() = None;
            e.background.pause_all(false);
            x.wake()
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// A film that stands still for the Mac's sleep goes on when the clocks show that the Mac is awake, though no wake was heard (0.18.0: four hours, and no
    /// resume let it go): every picture once and in order, as a film that never stood still has them, and nothing in the encoder while it rested. The encoder is
    /// a stand-in.
    #[test]
    fn a_film_goes_on_after_a_wake_that_nobody_heard() {
        use crate::asleep::Pretend;
        let rate = FrameRate::new(25, 1);
        let mut p = Project::default();
        let c = pn_model::Clip { id: p.new_id(), kind: pn_model::ClipKind::Generator, generator: "noise".into(), dur: rate.from_frame(200), ..Default::default() };
        let video = pn_model::Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
        let id = p.add_sequence(Sequence { rate, width: 64, height: 36, video: vec![Arc::new(video)], ..Default::default() });
        let e = crate::Engine::with(Document::new(p));
        e.sound.set_silent();
        let p = e.doc.snapshot();
        let seq = p.seq(id).cloned().unwrap();
        let d = std::env::temp_dir().join(format!("pn-wake-film-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let d = d.canonicalize().unwrap();
        let film = |name: &str, sleeps: bool| -> Vec<Did> {
            let f = d.join(name);
            let seen = Arc::new(Mutex::new(Seen2::default()));
            RECORDERS.lock().push((f.clone(), seen.clone()));
            let s = ExportSettings { codec: VideoCodec::H264, bitrate_mbps: 1.0, audio: AudioCodec::None, ..Default::default() };
            let x = &e.exporter;
            let j = x.add_snapshot(p.clone(), seq.clone(), &f, s, false).unwrap();
            let done = || x.status(j).map_or(0, |s| s.frames_done);
            if sleeps {
                let t = Instant::now();
                while done() < 30 {
                    assert!(t.elapsed() < Duration::from_secs(60), "no pictures");
                    std::thread::sleep(Duration::from_millis(5))
                }
                e.pretend_clocks(Some(Pretend::default()));
                e.before_sleep();
                assert_eq!(seen.lock().flying, 0, "the Mac may sleep, and the encoder has pictures of the film");
                let a = done();
                std::thread::sleep(Duration::from_millis(2500));
                let st = x.status(j).unwrap();
                assert!(done() == a && a < 200 && st.held == Some(crate::background::Why::Asleep), "it does not stand still for the sleep, or says nothing of it: {st:?}");
                // no word of the system; the clocks say that it slept an hour, and a display is lit
                e.pretend_clocks(Some(Pretend { slept: Duration::from_secs(3600), lit: Some(true), ..Default::default() }));
            }
            let st = x.wait(j, Duration::from_secs(120)).unwrap();
            assert_eq!(st.state, JobState::Done, "{name}: {st:?}");
            let did = seen.lock().did.clone();
            did
        };
        let (a, b) = (film("a.mov", false), film("b.mov", true));
        e.shutdown(false);
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(a.iter().filter(|x| matches!(x, Did::Picture(..))).count(), 200);
        assert!(a == b, "the film that slept has other pictures: {} against {}", b.len(), a.len());
    }
    /// A proxy (nobody waits for it) that the pace of proxies holds back stands still where it has given its encoder back everything (`stands`, then the drain
    /// of `pictures`), not between two pictures of it (`check` does not wait then).
    #[test]
    fn a_proxy_that_its_pace_holds_back_gives_its_encoder_back_first() {
        let c = Arc::new(Ctl { background: true.into(), encodes: true.into(), ..Default::default() });
        c.pace.set(pace::Class::Proxies, (pace::Pace::Hold, Some(crate::background::Why::Hot)));
        let stands = c.stands();
        let (tx, rx) = std::sync::mpsc::channel();
        let k = c.clone();
        std::thread::spawn(move || _ = tx.send(k.check().is_ok()));
        let went_on = rx.recv_timeout(Duration::from_secs(3)).ok();
        // (one that waited there is let go, so that the test ends)
        c.hurry.store(true, Release);
        c.pace.set(pace::Class::Proxies, (pace::Pace::Free, None));
        assert!(stands, "the pace holds it back, and it would go on drawing pictures");
        assert_eq!(went_on, Some(true), "it waited between two pictures, with its pictures in the encoder");
    }
    /// What is cancelled or paused between being chosen and being begun is not begun.
    #[test]
    fn what_was_cancelled_is_not_begun() {
        let rate = FrameRate::new(25, 1);
        let mut p = Project::default();
        let c = pn_model::Clip { id: p.new_id(), kind: pn_model::ClipKind::Generator, generator: "solid".into(), dur: rate.from_frame(3), ..Default::default() };
        let video = pn_model::Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
        let id = p.add_sequence(Sequence { rate, width: 64, height: 36, video: vec![Arc::new(video)], ..Default::default() });
        let e = crate::Engine::with(Document::new(p));
        let p = e.doc.snapshot();
        let seq = p.seq(id).cloned().unwrap();
        let d = std::env::temp_dir().join(format!("pn-not-begun-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let x = &e.exporter;
        // (nobody but this test starts anything)
        x.running.store(true, Release);
        let add = |n: &str| x.add_snapshot(p.clone(), seq.clone(), &d.canonicalize().unwrap().join(n), ExportSettings { kind: Kind::ImageSequence, ..Default::default() }, false).unwrap();
        for (n, then) in [("cancelled", JobState::Cancelled), ("paused", JobState::Queued), ("begun", JobState::Done)] {
            let j = add(n);
            let key = x.pick().unwrap();
            assert_eq!(key.id, j);
            match n {
                "cancelled" => assert!(x.cancel(j)),
                "paused" => x.jobs.lock().get_mut(&key).unwrap().st.paused = true,
                _ => {}
            }
            x.run(&key);
            assert_eq!(x.status(j).unwrap().state, then, "{n}: {}", x.status(j).unwrap().error);
            x.cancel(j);
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// What a writer is given: every picture once and in order, with the sound beside it; by several encoders in the order in which they get them; in two
    /// passes what the encoder wants again, and then the sound. The sound is the same one however the pictures come.
    #[test]
    fn what_a_writer_is_given() {
        let rate = FrameRate::new(25, 1);
        let mut p = Project::default();
        let total = 300i64;
        let clips = (0..4i64)
            .map(|k| {
                let mut c = pn_model::Clip { id: p.new_id(), kind: pn_model::ClipKind::Generator, generator: "solid".into(), start: rate.from_frame(k * 75), dur: rate.from_frame(75), ..Default::default() };
                let v = 0.1 + 0.25 * k as f32;
                c.gen_params.set_json(pn_model::schemas::generator("solid").unwrap(), "color", &serde_json::json!([v, v, v, 1.0]), None).unwrap();
                Arc::new(c)
            })
            .collect();
        let tone = pn_model::Clip { id: p.new_id(), kind: pn_model::ClipKind::Generator, generator: "tone".into(), dur: rate.from_frame(total), ..Default::default() };
        let video = pn_model::Track { id: p.new_id(), clips, ..Default::default() };
        let audio = pn_model::Track { id: p.new_id(), kind: pn_model::TrackKind::Audio, clips: vec![Arc::new(tone)], ..Default::default() };
        let id = p.add_sequence(Sequence { rate, width: 64, height: 36, video: vec![Arc::new(video)], audio: vec![Arc::new(audio)], ..Default::default() });
        let e = crate::Engine::with(Document::new(p));
        e.sound.set_silent();
        let p = e.doc.snapshot();
        let seq = p.seq(id).cloned().unwrap();
        let d = std::env::temp_dir().join(format!("pn-given-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let d = d.canonicalize().unwrap();
        let again = vec![(50i64, 100i64), (260, 280), (295, 400)];
        let run = |name: &str, s: ExportSettings| {
            let f = d.join(name);
            let seen = Arc::new(Mutex::new(Seen2 { again: again.clone(), ..Default::default() }));
            RECORDERS.lock().push((f.clone(), seen.clone()));
            let j = e.exporter.add_snapshot(p.clone(), seq.clone(), &f, s, false).unwrap();
            let st = e.exporter.wait(j, Duration::from_secs(120)).unwrap();
            assert_eq!((st.state, st.frames_done, st.frames_total), (JobState::Done, total, total), "{name}: {}", st.error);
            let s = seen.lock();
            (s.did.clone(), s.sound.clone(), s.ws.clone().unwrap(), s.buffers.clone())
        };
        let pictures = |did: &[Did]| did.iter().filter_map(|x| if let Did::Picture(n, y) = x { Some((*n, *y)) } else { None }).collect::<Vec<_>>();
        let base = ExportSettings { codec: VideoCodec::H264, bitrate_mbps: 10.0, sample_rate: 48_000, audio: AudioCodec::Aac, ..Default::default() };
        // one encoder
        let (did, sound, ws, buffers) = run("a.mov", base.clone());
        assert!(!ws.two_passes && ws.split.is_none());
        let got = pictures(&did);
        let all: Vec<i64> = (0..total).collect();
        assert_eq!((got.iter().map(|x| x.0).collect::<Vec<_>>(), &buffers), (all.clone(), &all));
        let light: Vec<u8> = (0..4).map(|k| got[k * 75].1).collect();
        assert!(light.windows(2).all(|w| w[1] > w[0] + 20), "{light:?}");
        // (dithered: a code more or less)
        let own = |(n, y): &(i64, u8)| y.abs_diff(light[*n as usize / 75]) <= 1;
        assert!(got.iter().all(own), "each is its own picture");
        assert_eq!(sound.len(), total as usize * 1920 * 2);
        assert!(sound.iter().any(|v| v.abs() > 0.1));
        let (mut v, mut a) = (0usize, 0usize);
        for x in &did {
            match x {
                Did::Picture(..) => v += 1,
                Did::Sound(n) => a += n,
                Did::Pass => panic!("one pass"),
            }
            assert!(a / 1920 + 1 >= v && a / 1920 <= v + 5, "sound and pictures lie beside each other: {v} {}", a / 1920);
        }
        // several: in the order in which they get them, each with its own picture
        let (did, same, ws, buffers) = run("b.mov", ExportSettings { parallel: "2".into(), ..base.clone() });
        let split = ws.split.expect("two encoders");
        let got = pictures(&did);
        assert_eq!((got.iter().map(|x| x.0).collect::<Vec<_>>(), &buffers), (split.order(total), &split.order(total)));
        assert!(split.order(total) != all && got.iter().all(own));
        assert!(same == sound);
        // two passes: what comes again is what was asked for, and no frame that there is not; the sound comes when both are over
        let (did, same, ws, _) = run("c.mov", ExportSettings { two_passes: true, parallel: "4".into(), ..base });
        assert!(ws.two_passes && ws.split.is_none());
        let want: Vec<i64> = all.iter().copied().chain(50..100).chain(260..280).chain(295..300).collect();
        let got = pictures(&did);
        assert_eq!(got.iter().map(|x| x.0).collect::<Vec<_>>(), want);
        assert!(got.iter().all(own));
        let at = |x: Did| did.iter().enumerate().filter(|(_, y)| **y == x).map(|(i, _)| i).collect::<Vec<_>>();
        assert_eq!(at(Did::Pass), [300, 376]);
        assert!(did[377..].iter().all(|x| matches!(x, Did::Sound(_))) && did[377..].len() > 5);
        assert!(same == sound, "{} {}", same.len(), sound.len());
        RECORDERS.lock().retain(|r| !r.0.starts_with(&d));
        std::fs::remove_dir_all(&d).unwrap();
    }
    /// B-15
    #[test]
    fn frames_stay_in_their_folder() {
        let f = |p: &str| frame_path(Path::new(p), 12).to_string_lossy().into_owned();
        assert_eq!(f("/Volumes/Work 100% final/shot.png"), "/Volumes/Work 100% final/shot.000012.png");
        assert_eq!(f("/a/50%d off/shot.%04d.exr"), "/a/50%d off/shot.000012.exr");
        assert_eq!(f("/tmp/SHOT.PNG"), "/tmp/SHOT.000012.PNG");
        assert_eq!(f("/tmp/100%.png"), "/tmp/100%.000012.png");
        assert_eq!(f("/tmp/%d_x.tif"), "/tmp/000012_x.tif");
        assert_eq!(f("/tmp/plain"), "/tmp/plain.000012");
    }
    /// `out-color-tags` as far as it needs no encoder: what a job says arrives as tags. Rec.709 is 1-1-1 (what other programs call 709-A);
    /// 1-2-1, the transfer left open, is the other choice and said by the job.
    #[test]
    fn tags_of_a_movie() {
        let tags = |space: &str, set: &[(&str, f32)]| {
            let mut p = ExportSettings { color_space: space.into(), ..Default::default() }.to_params("mp4").unwrap();
            for (k, v) in set {
                p.set_f(pn_model::schemas::job(), k, *v).unwrap();
            }
            let s = ExportSettings::from_params(&p).unwrap();
            movie_tags(pn_color::space(&s.color_space), s.tags)
        };
        for (space, want) in [
            ("rec709", (1, 1, 1)),
            ("rec709-scene", (1, 1, 1)),
            ("srgb", (1, 13, 1)),
            ("display-p3", (12, 13, 1)),
            ("p3d65-g26", (12, 17, 1)),
            // X'Y'Z' of SMPTE ST 428-1: H.273 primaries 10, transfer 17
            ("dcdm", (10, 17, 1)),
            ("p3d65-pq", (12, 16, 1)),
            ("rec2020", (9, 1, 9)),
            ("pq", (9, 16, 9)),
            ("hlg", (9, 18, 9)),
        ] {
            assert_eq!(tags(space, &[]), want, "{space}");
        }
        assert_eq!(tags("rec709", &[("tag_transfer", 2.)]), (1, 2, 1));
        assert_eq!(tags("rec709", &[("tag_transfer", 1.)]), (1, 1, 1));
        assert_eq!(tags("pq", &[("tag_primaries", 12.)]), (12, 16, 9));
        assert_eq!(tags("rec709", &[("tag_matrix", 6.)]), (1, 1, 6));
        // a matrix that pictures cannot be made with is not written either
        assert_eq!(tags("rec709", &[("tag_matrix", 8.)]), (1, 1, 1));
    }
    /// Nothing is claimed that is not so, and it is said; the matrix is that of the numbers in the file.
    #[test]
    fn spaces_without_a_code_point_claim_none() {
        for d in pn_color::SPACES {
            let (p, t, m) = tags_for(d.space);
            let known = matches!((d.space.gamut, p), (Gamut::Rec709, 1) | (Gamut::Rec2020, 9) | (Gamut::P3D65, 12) | (Gamut::P3Dci, 11) | (Gamut::Xyz, 10));
            assert!(known || p == 2, "{} claims primaries {p}", d.id);
            let curve = match t {
                1 => matches!(d.space.tf, Transfer::Gamma24 | Transfer::Gamma22 | Transfer::Rec709Oetf) && p != 2,
                8 => d.space.tf == Transfer::Linear,
                13 => d.space.tf == Transfer::Srgb,
                16 => d.space.tf == Transfer::Pq,
                17 => matches!(d.space.tf, Transfer::Gamma26 | Transfer::Dcdm),
                18 => d.space.tf == Transfer::Hlg,
                2 => !matches!(d.space.tf, Transfer::Linear | Transfer::Srgb | Transfer::Pq | Transfer::Gamma26 | Transfer::Dcdm | Transfer::Hlg),
                _ => false,
            };
            assert!(curve, "{} claims transfer {t}", d.id);
            assert_eq!(m, if d.space.gamut == Gamut::Rec2020 { 9 } else { 1 }, "{}", d.id);
            assert_eq!(untold(d.id, d.space, (p, t, m)).is_some(), p == 2 || t == 2, "{}", d.id);
        }
        let adobe = pn_color::space("adobe-rgb");
        assert_eq!(tags_for(adobe), (2, 2, 1));
        let w = untold("adobe-rgb", adobe, movie_tags(adobe, None)).unwrap();
        assert!(w.contains("Adobe RGB") && w.contains("primaries and transfer"), "{w}");
        // the job says it: it is the person's word
        assert_eq!(movie_tags(adobe, Some([1, 1, 0])), (1, 1, 1));
        assert!(untold("adobe-rgb", adobe, (1, 1, 1)).is_none() && untold("rec709", pn_color::space("rec709"), (1, 2, 1)).is_none());
    }
    /// V-6, N1: a job that was begun for a request ends with it, until the answer has named it; after the end of the request none is begun, and no folder
    /// is made. (Nothing is rendered here: the exporter is closed.)
    #[test]
    fn a_job_is_begun_for_whoever_asks() {
        let e = crate::Engine::new();
        e.exporter.close();
        let mut p = Project::default();
        let t = pn_model::Track { clips: vec![Arc::new(pn_model::Clip { id: p.new_id(), dur: Time::SECOND, ..Default::default() })], ..Default::default() };
        let id = p.add_sequence(Sequence { video: vec![Arc::new(t)], ..Default::default() });
        let p = Arc::new(p);
        let seq = p.seq(id).cloned().unwrap();
        let d = std::env::temp_dir().join(format!("pn-begun-{}", std::process::id()));
        let add = |n: &str| e.exporter.add_snapshot(p.clone(), seq.clone(), &d.join(n).join("x.mov"), ExportSettings::default(), false);
        let state = |id: Id| e.exporter.list().into_iter().find(|j| j.id == id).unwrap().state;
        let (a, b) = (life::Life::new(), life::Life::new());
        let x = life::of(a.clone(), || add("a")).unwrap();
        assert_eq!(a.did(), [format!("job:{x} was begun, and is cancelled")]);
        a.end();
        assert_eq!(state(x), JobState::Cancelled);
        let e2 = life::of(a, || add("late")).unwrap_err().to_string();
        assert!(e2.starts_with("cancelled; before that: job:") && !d.join("late").exists(), "{e2}");
        let y = life::of(b.clone(), || add("b")).unwrap();
        b.answered();
        b.end();
        assert_eq!(state(y), JobState::Queued, "it goes on by itself");
        // the window asks for none of this
        let z = add("c").unwrap();
        assert_eq!(state(z), JobState::Queued);
        std::fs::remove_dir_all(d).unwrap();
    }
    /// B-6: places that two jobs cannot have at once.
    #[test]
    fn claims() {
        let c = |p: &str, k, r| Claim::of(Path::new(p), k, r);
        use Kind::*;
        for (a, b, meet) in [
            (c("/x/EP01.mp4", Movie, (0, 9)), c("/x/ep01.MP4", Movie, (50, 60)), true),
            (c("/x/EP01.mp4", Movie, (0, 9)), c("/x/EP01.mov", Movie, (0, 9)), false),
            (c("/x/EP01.mp4", Movie, (0, 9)), c("/y/EP01.mp4", Movie, (0, 9)), false),
            (c("/x/s.png", ImageSequence, (0, 9)), c("/x/s.%04d.png", ImageSequence, (8, 20)), true),
            (c("/x/s.png", ImageSequence, (0, 9)), c("/x/s.png", ImageSequence, (9, 20)), false),
            (c("/x/s.png", ImageSequence, (0, 9)), c("/x/s.000008.png", Still, (0, 1)), true),
            (c("/x/s.000009.png", Still, (0, 1)), c("/x/s.png", ImageSequence, (0, 9)), false),
            (c("/x/s.png", ImageSequence, (0, 9)), c("/x/s.exr", ImageSequence, (0, 9)), false),
        ] {
            assert_eq!((a.meets(&b), b.meets(&a)), (meet, meet), "{a:?} {b:?}");
        }
    }
    /// What was agreed to be replaced is what was there when the job was started, every frame by itself, and nothing else is.
    #[test]
    fn frames_that_came_or_changed_stay() {
        let d = std::env::temp_dir().join(format!("pn-export-agreed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (seq, range) = (d.join("s.png"), (0, 5));
        let at = |n: i64| frame_path(&seq, n);
        let put = |n: i64, s: &[u8]| std::fs::write(at(n), s).unwrap();
        for n in [0, 1, 2] {
            put(n, b"earlier render");
        }
        put(9, b"not of this job");
        let agreed = Agreed::now(&seq, Kind::ImageSequence, range);
        assert_eq!(agreed.0.as_ref().unwrap().len(), 3);
        assert_eq!(agreed.other(&seq, range), None);
        // 0 and 1 as they were, 2 is another one now, 3 came, 4 is still free
        put(2, b"somebody's, longer than it was");
        put(3, b"somebody's");
        assert!([at(2), at(3)].contains(&agreed.other(&seq, range).unwrap()));
        for n in [0, 1, 4] {
            assert_eq!(write_frame(&at(n), b"new", &agreed, n, Kind::ImageSequence).unwrap(), at(n));
            assert_eq!(std::fs::read(at(n)).unwrap(), b"new");
        }
        for n in [2, 3] {
            let was = std::fs::read(at(n)).unwrap();
            let e = format!("{:#}", write_frame(&at(n), b"new", &agreed, n, Kind::ImageSequence).unwrap_err());
            assert!(e.contains("came or changed after this job was started") && e.contains(&*at(n).file_name().unwrap().to_string_lossy()), "{e}");
            assert_eq!(std::fs::read(at(n)).unwrap(), was, "frame {n}");
        }
        // one that was written by this job itself is not there when it starts: written twice it would be an error, not replaced
        assert!(write_frame(&at(4), b"again", &agreed, 4, Kind::ImageSequence).is_err());
        // nothing was agreed: nothing is replaced
        assert!(write_frame(&at(0), b"x", &Agreed::default(), 0, Kind::ImageSequence).is_err());
        // a still that came is kept beside, under the next number
        let still = d.join("still.png");
        let agreed = Agreed::now(&still, Kind::Still, range);
        std::fs::write(&still, b"somebody's").unwrap();
        assert_eq!(write_frame(&still, b"new", &agreed, 0, Kind::Still).unwrap(), d.join("still 2.png"));
        assert_eq!(std::fs::read(&still).unwrap(), b"somebody's");
        let agreed = Agreed::now(&still, Kind::Still, range);
        assert_eq!(write_frame(&still, b"new", &agreed, 0, Kind::Still).unwrap(), still);
        assert!(!std::fs::read_dir(&d).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains(".part-")));
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn causes_keep_their_kind() {
        let r: Result<()> = Err(std::io::Error::new(std::io::ErrorKind::StorageFull, "cannot write").into());
        assert_eq!(Cause::of(&r.context("while muxing")), Cause::DiskFull);
        assert_eq!(Cause::of(&Err::<(), _>(anyhow!("x"))), Cause::Other);
    }
}
