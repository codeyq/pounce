//! Project data model. Everything lives in Arcs and is immutable once published by `Document`; the renderer, audio thread,
//! UI and MCP read snapshots without locks and undo is a list of snapshots. Edits clone-on-write with `Arc::make_mut`.
use crate::params::*;
use crate::records::{Comment, Folders, Handoff, Snapshot};
use crate::schemas;
use pn_base::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

// serde helpers: sparse output
pub(crate) fn dflt<T: Default + PartialEq>(t: &T) -> bool { *t == T::default() }
fn yes() -> bool { true }
fn is_true(b: &bool) -> bool { *b }
fn is_one32(v: &f32) -> bool { *v == 1.0 }
fn is_48k(v: &u32) -> bool { *v == 48000 }
fn one64() -> f64 { 1.0 }
fn is_one64(v: &f64) -> bool { *v == 1.0 }

// choices of newer versions (`foreign`)
crate::foreign::lenient!(LabelColor, PipelineMode, MaskOp, WarpPlane, OutlineOf, StabModel, StabReadout, NodeType, ClipKind, RetimeMode, FlowRange, FlowQuality, KeysGo, TrackKind, AngleSound, AngleGrade);
/// The file format: a newer main number is refused, a newer second one is opened (`foreign`).
pub const FORMAT: u32 = 1;
/// 2: thresholds of light effects count as light of the scene and are automatic unless set (`older`: files of 1 keep their look).
/// 3: what a track ducks under is named by its id, not by its place (`older`); `Clip::off_with`.
/// 4: a job of the render queue has its own range (`queue`; jobs of earlier files get the one that they have then).
/// 5: what a cut divides stays what it was (`Beyond`: fades, the life of a title, transitions over the parts of a clip).
/// 6: documents in grey with a colour profile are drawn by the tone curve of the profile (`older`: files of before say so when they are opened).
/// 7: gapless timelines, compound nodes and node layers, cues, the sound field of a medium, broadcast safe, shot folders, plug-ins of VST3; sound fields
/// are decoded for the loudspeakers of their track (`older`: files of before say so when they are opened).
/// 8: masks of photos: somebody in a set, hair and clothes, strokes that stop at edges, more than all of what a node changes; profiles of cameras; networks that a project uses; what is seen in pictures; light above white of photos; jobs of photos in the render queue. (0.5.0 was published with it.)
/// 9: the word of real people about their voices, HTML graphics, timelines that came from other programs and metadata of Dolby Vision, the text encoding of tables of titles, seams of what was removed; what versions before 8 keep by its place, beside it (`hdrs`, `pressed`). (0.6.0 was published with it.)
/// 10: a rendering that keeps the hue of saturated colours (`drt` `pounce2`), a LUT for the output of a video card, the effect style_transfer with a network of the person's.
/// 11: how much of it a stroke of a mask makes; what hands did to places (`went`).
/// 12: photos whose bright blue goes to white later.
/// 13: masks of landscapes. (0.10.0 and 0.11.0 were published with it.)
/// 14: borders of photos that are rendered.
pub const FORMAT_MINOR: u32 = 14;

// ------------------------------------------------------------------ media
/// ISO/IEC 23091-2 (H.273) code points; 2 = unspecified.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorTags {
    pub primaries: u16, pub transfer: u16, pub matrix: u16, pub full_range: bool,
    /// Container-carried log curve name, e.g. "com.apple.log".
    #[serde(skip_serializing_if = "dflt")] pub log_transfer: String,
    #[serde(skip_serializing_if = "dflt")] pub max_cll: f32, #[serde(skip_serializing_if = "dflt")] pub max_fall: f32,
    #[serde(skip_serializing_if = "dflt")] pub master_max: f32, #[serde(skip_serializing_if = "dflt")] pub master_min: f32,
}
impl Default for ColorTags { fn default() -> Self { ColorTags { primaries: 2, transfer: 2, matrix: 2, full_range: false, log_transfer: String::new(), max_cll: 0., max_fall: 0., master_max: 0., master_min: 0. } } }

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoStream {
    /// Container track index.
    pub track: u32,
    /// "h264","hevc","prores_422_hq","prores_4444","prores_raw","av1","vp9","image",...
    pub codec: String,
    /// Friendly, e.g. "Main 4:2:2 10 Intra".
    pub profile: String,
    pub fourcc: String,
    /// Display size in square pixels after rotation and clean aperture.
    pub width: u32, pub height: u32,
    pub coded_w: u32, pub coded_h: u32,
    pub par: f64,
    /// Degrees clockwise to apply for display: 0/90/180/270.
    pub rotation: u16, pub mirrored: bool,
    pub rate: FrameRate, pub vfr: bool, pub frames: i64, pub duration: Time,
    /// chroma: 420/422/444, 0 = RGB.
    pub bit_depth: u8, pub chroma: u16,
    pub alpha: bool, pub interlaced: bool, pub top_field_first: bool, pub intra_only: bool,
    /// Bayer raw (ProRes RAW).
    pub raw: bool,
    pub bitrate: f64, pub tags: ColorTags,
    /// Both eyes are in it (MV-HEVC): what is decoded is one of them.
    #[serde(skip_serializing_if = "dflt")] pub spatial: bool,
    /// How both eyes were recorded, as far as the file says.
    #[serde(skip_serializing_if = "Option::is_none")] pub stereo: Option<crate::around::Stereo>,
    /// What its picture shows of everything around: "equirect", "half_equirect"; "" = it is a picture.
    #[serde(skip_serializing_if = "dflt")] pub projection: String,
}
/// What a track of a file is there for.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TrackRole {
    pub track: u32,
    /// "picture", "spatial picture", "sound", "ambisonic sound", "depth", "disparity", "auxiliary picture", "cinematic metadata", "metadata", "timecode".
    pub role: String,
    pub codec: String,
}
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioStream { pub track: u32, pub codec: String, pub sample_rate: u32, pub channels: u32, pub bit_depth: u8, pub duration: Time, pub start: Time, pub language: String, pub layout: String }

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaInfo {
    pub container: String, pub duration: Time, pub file_size: u64, pub mtime_ns: i64, pub fingerprint: u64,
    pub video: Vec<VideoStream>, pub audio: Vec<AudioStream>,
    /// Start timecode in frames at tc_rate.
    #[serde(skip_serializing_if = "Option::is_none")] pub start_tc: Option<i64>,
    pub drop_frame: bool, #[serde(skip_serializing_if = "Option::is_none")] pub tc_rate: Option<FrameRate>, pub reel: String,
    /// What each track is there for, of files that have more than pictures, sound and time (spatial video, depth, Cinematic, ambisonic sound).
    #[serde(skip_serializing_if = "Vec::is_empty")] pub tracks: Vec<TrackRole>,
    /// "camera.make","camera.model","lens","iso","shutter","date","gps","encoder",...
    pub meta: BTreeMap<String, String>,
    /// Detected color-space id (pn-color registry), "" = unknown.
    pub color_space: String,
    /// Human-readable evidence, e.g. "Sony NRTM CaptureGammaEquation=s-log3-cine".
    pub color_reason: String,
    pub color_confidence: f32,
    /// -1 unknown, 0 video range, 1 full range: what the footage really is when the flag is known to lie.
    pub range_hint: i8,
    /// What the other files of a recording have become since they were seen first (chapters, pieces, sound beside the picture); 0: nothing. Of this
    /// session.
    #[serde(skip)] pub others: u64,
    /// Of an image sequence: what each of its pictures was.
    #[serde(skip_serializing_if = "Members::is_empty")] pub members: Members,
}
/// How the pictures under a path are meant.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum Pictures {
    /// As the path says it: a pattern is a sequence, a file is itself.
    #[default] Auto,
    /// The one file, whatever lies beside it.
    One,
    /// The files that are numbered from `first` on, whether they are there or not: at a rate (None: what they say), in a shape (zeros: that of the first
    /// that is there).
    Run { first: i64, frames: u32, rate: Option<FrameRate>, shape: (u32, u32) },
}
impl Pictures {
    /// A run of which nothing else is known.
    pub fn run(first: i64, frames: u32) -> Pictures { Pictures::Run { first, frames, rate: None, shape: (0, 0) } }
    pub fn at_rate(self, rate: Option<FrameRate>) -> Pictures {
        match self {
            Pictures::Run { first, frames, shape, .. } => Pictures::Run { first, frames, rate, shape },
            x => x,
        }
    }
}
/// Pictures of these sizes have one shape, but for what rounding to whole pixels makes of it.
pub fn same_shape(a: (u32, u32), b: (u32, u32)) -> bool {
    let (w, h) = inside(a, b);
    w.abs_diff(a.0) <= 1 && h.abs_diff(a.1) <= 1
}
/// The smallest picture of the shape `b` that a picture of the size `a` lies in whole.
pub fn inside(a: (u32, u32), b: (u32, u32)) -> (u32, u32) {
    let (w, h, x, y) = (a.0 as u64, a.1 as u64, b.0.max(1) as u64, b.1.max(1) as u64);
    let round = |n: u64, d: u64| ((n + d / 2) / d).clamp(1, u32::MAX as u64) as u32;
    if w * y >= h * x { (a.0, round(w * y, x).max(a.1)) } else { (round(h * x, y).max(a.0), a.1) }
}
/// The pictures of an image sequence by their place: what the file held and how large it was (upper half), and that with its time (lower half). 0 where
/// no file lay.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Members(pub Arc<[u64]>);
impl Members {
    /// Of a file that is no picture.
    const BAD: u64 = 1;
    /// Of a file that was there before anybody remembered what it was.
    pub const LOST: u64 = 2 << 32;
    pub fn is_empty(&self) -> bool { self.0.is_empty() }
    /// `content`: of what it holds; None = it is no picture. `file`: of its size and time.
    pub fn one(content: Option<u64>, file: u64) -> u64 {
        let half = |h: u64| (h ^ h >> 32) & 0xffff_ffff;
        content.map_or(Members::BAD, |c| half(c).max(3)) << 32 | half(file)
    }
    pub fn bad(one: u64) -> bool { one >> 32 == Members::BAD }
    /// The same picture, whatever its time says.
    pub fn same(was: u64, now: u64) -> bool {
        match () {
            _ if was == Members::LOST => now != 0,
            _ if Members::bad(was) || Members::bad(now) => was == now,
            _ => was >> 32 == now >> 32,
        }
    }
}
impl std::fmt::Debug for Members {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { write!(f, "{} members", self.0.len()) }
}
impl Serialize for Members {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use std::fmt::Write;
        let mut t = String::with_capacity(self.0.len() * 16);
        self.0.iter().for_each(|m| drop(write!(t, "{m:016x}")));
        s.serialize_str(&t)
    }
}
impl<'de> Deserialize<'de> for Members {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        // (what somebody made of it by hand says nothing)
        let t = String::deserialize(d)?;
        let v: Option<Vec<u64>> = t.as_bytes().chunks(16).map(|c| std::str::from_utf8(c).ok().filter(|c| c.len() == 16).and_then(|c| u64::from_str_radix(c, 16).ok())).collect();
        Ok(Members(v.unwrap_or_default().into()))
    }
}
impl MediaInfo {
    pub fn has_video(&self) -> bool { !self.video.is_empty() }
    pub fn has_audio(&self) -> bool { !self.audio.is_empty() }
    /// Texts and colours of an animation that clips can have others of.
    pub fn slots(&self) -> Vec<Slot> {
        self.meta.get("lottie.slots").and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default()
    }
    /// Streams of sound that are heard unless others are chosen: an ambisonic one that lies beside another is of the same moment and place, for a
    /// listener who turns the head.
    pub fn heard(&self) -> Vec<u32> {
        let all = 0..self.audio.len() as u32;
        let plain: Vec<u32> = all.clone().filter(|i| !self.audio[*i as usize].layout.starts_with("ambisonic")).collect();
        if plain.is_empty() { all.collect() } else { plain }
    }
    /// The streams that `stream` of a clip means: one, or (`ALL_STREAMS`) all that are heard.
    pub fn streams(&self, stream: u32) -> Vec<u32> { if stream == ALL_STREAMS { self.heard() } else { vec![stream] } }
    pub fn is_still(&self) -> bool { self.video.len() == 1 && self.video[0].codec == "image" && self.video[0].frames <= 1 && self.container != "image_sequence" }
    /// Which recording these are the facts of: its size, its time and its ends. Whatever is kept of media is kept under this, beside its path.
    pub fn stamp(&self) -> u64 {
        let h = [self.file_size, self.mtime_ns as u64, self.fingerprint, self.others].iter().fold(0x7374, |h, v| hash64(&v.to_le_bytes(), h));
        self.members.0.iter().fold(h, |h, v| hash64(&v.to_le_bytes(), h))
    }
    /// How its file, or its files, are read.
    pub fn pictures(&self) -> Pictures {
        match self.container.as_str() {
            "image" => Pictures::One,
            "image_sequence" => {
                let first = self.meta.get("sequence.first").and_then(|x| x.parse().ok());
                let frames = self.video.first().and_then(|v| u32::try_from(v.frames).ok()).filter(|n| *n > 0);
                // (as many pixels as the files have: how wide one of them is shown is a choice)
                let size = |v: &VideoStream| if v.coded_w > 0 && v.coded_h > 0 { (v.coded_w, v.coded_h) } else { (v.width, v.height) };
                let of = self.video.first().map(|v| (v.rate, size(v)));
                first.zip(frames).map_or(Pictures::Auto, |(first, frames)| Pictures::Run { first, frames, rate: of.map(|x| x.0).filter(|r| r.fps() > 0.0), shape: of.map_or((0, 0), |x| x.1) })
            }
            _ => Pictures::Auto,
        }
    }
    pub fn camera(&self) -> &str { self.meta.get("camera.model").map(String::as_str).unwrap_or("") }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum LabelColor { #[default] None, Orange, Apricot, Yellow, Lime, Olive, Green, Teal, Navy, Blue, Purple, Violet, Pink, Tan, Beige, Brown, Chocolate }

/// A place as files and this program write it (ISO 6709: "+48.858400+002.294500/", a height may follow) or as people do ("48.8584, 2.2945"): latitude and
/// longitude in degrees. None: no place, also 0, 0, which is what a receiver says that has not found one.
pub fn place_of(s: &str) -> Option<[f64; 2]> {
    let s = s.trim().trim_end_matches('/');
    let v: Vec<f64> = if s.contains([',', ' ', ';']) {
        s.split([',', ' ', ';']).filter(|x| !x.is_empty()).map(|x| x.parse().ok()).collect::<Option<Vec<f64>>>()?
    } else {
        // signed numbers, one after the other
        let starts: Vec<usize> = s.char_indices().filter(|(i, c)| matches!(c, '+' | '-') && (*i == 0 || !s[..*i].ends_with(['e', 'E']))).map(|x| x.0).collect();
        (0..starts.len()).map(|k| s[starts[k]..starts.get(k + 1).copied().unwrap_or(s.len())].parse().ok()).collect::<Option<Vec<f64>>>()?
    };
    let (a, o) = (*v.first()?, *v.get(1)?);
    (v.len() <= 3 && a.abs() <= 90.0 && o.abs() <= 180.0 && (a, o) != (0.0, 0.0) && a.is_finite() && o.is_finite()).then_some([a, o])
}
/// A place as it is kept (the field `gps` of an item): six digits are a tenth of a metre.
pub fn place_text([a, o]: [f64; 2]) -> String {
    format!("{a:+010.6}{o:+011.6}/")
}
/// `Clip::channel_order` as it is written and read: "2 1", a place without a channel is "–".
pub fn channel_text(order: &[u8]) -> String {
    order.iter().map(|n| if *n == 0 { "–".to_string() } else { n.to_string() }).collect::<Vec<_>>().join(" ")
}
/// Channels of a source at most that an order names.
pub const MOST_CHANNELS: u8 = 64;
/// What such a text says; None: it is none. The order that every source has anyway is an empty list.
pub fn channel_order(text: &str) -> Option<Vec<u8>> {
    let one = |w: &str| match w {
        "–" | "—" | "-" | "0" | "x" | "off" => Some(0),
        w => w.parse::<u8>().ok().filter(|n| *n <= MOST_CHANNELS),
    };
    let mut v: Vec<u8> = text.split([' ', ',', '，', '、', '/']).filter(|w| !w.is_empty()).map(one).collect::<Option<_>>()?;
    while v.last().is_some_and(|n| *n as usize == v.len()) {
        v.pop();
    }
    (v.len() <= MOST_CHANNELS as usize).then_some(v)
}
/// Flags as they are kept: each colour once, in the order of `LabelColor`.
pub fn flags_of(colors: impl IntoIterator<Item = LabelColor>) -> Vec<LabelColor> {
    let mut v: Vec<LabelColor> = colors.into_iter().filter(|c| *c != LabelColor::None).collect();
    v.sort_by_key(|c| *c as u8);
    v.dedup();
    v
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum PipelineMode { #[default] Inherit, Managed, Lut, Bypass }
/// How camera code values get to the screen. Resolution order: clip -> media -> project camera rule -> project default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorPipeline {
    pub mode: PipelineMode,
    /// Lut mode: absolute path or "builtin:<id>".
    #[serde(skip_serializing_if = "dflt")] pub lut: String,
    /// Color-space id the LUT expects ("" = the clip's own space, no conversion).
    #[serde(skip_serializing_if = "dflt")] pub lut_input: String,
    /// Color-space id the LUT emits ("" = rec709 gamma 2.4).
    #[serde(skip_serializing_if = "dflt")] pub lut_output: String,
    #[serde(skip_serializing_if = "is_one32")] pub lut_mix: f32,
    /// Creative look LUT applied after the transform (display referred), works in every mode.
    #[serde(skip_serializing_if = "dflt")] pub look: String,
    #[serde(skip_serializing_if = "is_one32")] pub look_mix: f32,
    /// Of a photograph: how much of its light above white an HDR display gets: 0 none, 1 all of it, 2 twice as many stops. None: as its file has it.
    #[serde(skip_serializing_if = "Option::is_none")] pub hdr: Option<f32>,
    /// Of a resolved one (`Project::resolve_pipeline`): a node that is on says `late_blue`. In no file.
    #[serde(skip)] pub late_blue: bool,
}
impl Default for ColorPipeline { fn default() -> Self { ColorPipeline { mode: PipelineMode::Inherit, lut: String::new(), lut_input: String::new(), lut_output: String::new(), lut_mix: 1.0, look: String::new(), look_mix: 1.0, hdr: None, late_blue: false } } }

/// How the file that lies under the path of an item differs from the one that was imported.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// The same size and the same ends, another time: it was copied, or written to somewhere in between.
    Touched,
    /// The same, and it was written to while this project was open.
    Written,
    /// Another recording.
    Other,
    /// Of an image sequence: pictures that are gone, others, or none that can be read.
    Members,
    /// Of an image sequence: it is as it was, and more pictures lie beside it.
    Grown,
    /// Nothing that can be read.
    Broken,
}
impl Change {
    /// It is said: a copy has another time without being another recording.
    pub fn told(self) -> bool { !matches!(self, Change::Touched | Change::Grown) }
    /// Not the recording that was imported, for all that is known.
    pub fn another(self) -> bool { matches!(self, Change::Other | Change::Broken | Change::Members) }
}
/// A recording or a sequence that a watched folder brought before it was whole (its writer paused longer than the folder waits): how long it was then, and
/// how long the folder waited. It was taken up again whole, in a step of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Grew {
    pub was: Time,
    pub wait: Time,
}
/// What lies under the path of an item now. `MediaItem::info` is this too: what asks for the facts of an item asks for what it can read.
#[derive(Clone, Debug, PartialEq)]
pub struct Replaced {
    pub change: Change,
    pub now: MediaInfo,
    /// What was imported, and is saved.
    pub imported: MediaInfo,
    /// Why it cannot be read.
    pub why: String,
    /// Of a recording that grew while it was written (media-growing) and is not there any more: as far as it grew, which is saved in place of its beginning.
    pub grown: Option<Box<MediaInfo>>,
}
impl Replaced {
    /// What a look found under the path of an item (`now`), of which an earlier look knew `old`.
    pub fn found(old: Option<&Replaced>, change: Change, now: MediaInfo, imported: &MediaInfo, why: String) -> Replaced {
        let r = Replaced { change, now, imported: imported.clone(), why, grown: None };
        let grown = if r.grew().is_some() { None } else { old.and_then(Replaced::grew).map(|g| Box::new(g.clone())) };
        Replaced { grown, ..r }
    }
    /// The recording that was imported, as far as it grew while it was written. None: it never did.
    pub fn grew(&self) -> Option<&MediaInfo> {
        let grows = self.change == Change::Grown && !matches!(self.imported.pictures(), Pictures::Run { .. });
        if grows { Some(&self.now) } else { self.grown.as_deref() }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, remote = "Self")]
pub struct MediaItem {
    pub id: Id, pub name: String,
    /// Absolute path in memory; the project file also stores a path relative to itself.
    pub path: String,
    /// Of the file that is there (see `replaced`).
    pub info: MediaInfo,
    #[serde(skip_serializing_if = "dflt")] pub bin: Id,
    #[serde(skip_serializing_if = "dflt")] pub label: LabelColor,
    /// Flags: colours, each once, in the order of `LabelColor` (`flags_of`).
    #[serde(skip_serializing_if = "dflt")] pub flags: Vec<LabelColor>,
    #[serde(skip_serializing_if = "dflt")] pub rating: i8,
    #[serde(skip_serializing_if = "dflt")] pub notes: String,
    #[serde(skip_serializing_if = "dflt")] pub keywords: Vec<String>,
    #[serde(skip_serializing_if = "dflt")] pub mark_in: Option<Time>,
    #[serde(skip_serializing_if = "dflt")] pub mark_out: Option<Time>,
    /// Marks of its sound, where they are not those of the picture.
    #[serde(skip_serializing_if = "dflt")] pub sound_in: Option<Time>,
    #[serde(skip_serializing_if = "dflt")] pub sound_out: Option<Time>,
    /// "" = use info.color_space, or rec709 when that is empty.
    #[serde(skip_serializing_if = "dflt")] pub color_space_override: String,
    /// None auto, Some(false) video range, Some(true) full range.
    #[serde(skip_serializing_if = "dflt")] pub range_override: Option<bool>,
    /// Stops, applied in linear light at input.
    #[serde(skip_serializing_if = "dflt")] pub exposure: f32,
    #[serde(skip_serializing_if = "dflt")] pub pipeline: ColorPipeline,
    /// As `Clip::channel_mode`: how clips of it that do not choose for themselves (0) are routed.
    #[serde(skip_serializing_if = "dflt")] pub channel_mode: u8,
    /// As `Clip::channel_order`, for clips of it that have none of their own.
    #[serde(skip_serializing_if = "dflt")] pub channel_order: Vec<u8>,
    /// Sound recorded by another device at the same time (`edit::attach_sound`).
    #[serde(skip_serializing_if = "dflt")] pub synced: Vec<SyncedSound>,
    #[serde(skip_serializing_if = "dflt")] pub proxy_path: String,
    /// How its file is read.
    #[serde(skip_serializing_if = "dflt")] pub decode: crate::decode::Decode,
    /// Place in the manual order of its bin, 0 = where its id puts it (see `place`).
    #[serde(skip_serializing_if = "dflt")] pub order: f64,
    /// What is said in it, at most one per audio stream and language.
    #[serde(skip_serializing_if = "dflt")] pub transcripts: Vec<Arc<crate::transcript::Transcript>>,
    /// How loud its sound is over time and where its beats are, for parameters that follow it; at most one per audio stream.
    #[serde(skip_serializing_if = "dflt")] pub measured: Vec<Arc<crate::heard::Heard>>,
    /// What can be read in its pictures and what things they show, at most one of a kind.
    #[serde(skip_serializing_if = "dflt")] pub seen: Vec<Arc<crate::seen::Seen>>,
    /// What people write about the take: scene, shot, take, camera, and fields of one's own. Wins over what the file says (`field`).
    #[serde(skip_serializing_if = "dflt")] pub fields: BTreeMap<String, String>,
    /// The good take.
    #[serde(skip_serializing_if = "dflt")] pub good: bool,
    /// A subclip: edits stay inside this range of the source.
    #[serde(skip_serializing_if = "dflt")] pub limit: Option<[Time; 2]>,
    /// The clip that it was rendered from (`render_in_place`), for going back to it.
    #[serde(skip_serializing_if = "Option::is_none")] pub original: Option<ClipRef>,
    /// And where that begins in it, after its handle (before the beginning, when the file was cut since); None: of an older file, in the middle.
    #[serde(skip_serializing_if = "Option::is_none")] pub original_in: Option<Time>,
    /// A photo that is in no album: as it was developed when it left the last one (`edit::spread_photos`), in a frame of 2160 by 2160.
    #[serde(skip_serializing_if = "Option::is_none")] pub photo: Option<ClipRef>,
    /// Versions of a grade that clips of it share (`Clip::shared` names one): the same for all of them, keyframes in the time of the source.
    #[serde(skip_serializing_if = "Vec::is_empty")] pub grades: Vec<Arc<Grade>>,
    /// The one that clips begin with that are made of it; "" = none.
    #[serde(skip_serializing_if = "dflt")] pub default_grade: String,
    /// Media whose pictures are mattes of it, frame by frame, in their order.
    #[serde(skip_serializing_if = "dflt")] pub mattes: Vec<crate::mattes::Attached>,
    /// It came out of a watched folder before it was whole, and was taken up again when it was.
    #[serde(skip_serializing_if = "Option::is_none")] pub grew: Option<Grew>,
    /// The file is still being written (a recording that goes on, a transfer): what is added to it is taken up as it comes, as length and
    /// pictures, without being told as another file.
    #[serde(skip_serializing_if = "dflt")] pub growing: bool,
    /// What an AI did to it that changes every clip of it (its colour, how it is read, its sound), by whom (`by_ai`).
    #[serde(skip_serializing_if = "dflt")] pub by_ai: crate::by_ai::ByAi,
    /// What `decode` holds that versions before 8 do not know (the right eye, a fisheye, a DNG of 0.4, who develops a RAW movie) is written here, beside it: they write `decode` from what
    /// they know and leave it out where that is all as by default, but keep what they do not know beside it. Only while the item is written or read
    /// (`decode::beside`); it is always empty, and `decode` has it.
    #[doc(hidden)] #[serde(rename = "right_eye", skip_serializing_if = "Option::is_none")] pub eye_beside: Option<crate::around::RightEye>,
    #[doc(hidden)] #[serde(rename = "fisheye", skip_serializing_if = "dflt")] pub fisheye_beside: bool,
    #[doc(hidden)] #[serde(rename = "fisheye_fov", skip_serializing_if = "dflt")] pub fov_beside: u16,
    #[doc(hidden)] #[serde(rename = "curve_out", skip_serializing_if = "dflt")] pub curve_beside: bool,
    #[doc(hidden)] #[serde(rename = "processor", skip_serializing_if = "dflt")] pub processor_beside: crate::decode::RawProcessor,
    /// `hdr` of its pipeline, beside it, as of a grade (`Grade::hdr_beside`): only while the item is written or read.
    #[doc(hidden)] #[serde(rename = "hdr", skip_serializing_if = "Option::is_none")] pub hdr_beside: Option<f32>,
    /// The HDR light of its shared versions (`grades`), by their names, beside them: versions before 8 name them by their place (`twin`). Only while
    /// the item is written or read.
    #[doc(hidden)] #[serde(rename = "hdrs", skip_serializing_if = "Option::is_none")] pub hdrs_beside: Option<crate::twin::Lights>,
    /// It was read as a fisheye beside a `decode` to which a version before 8 gave another projection, which counts (`decode::beside`): said in the notes
    /// when the film is opened, and then forgotten.
    #[doc(hidden)] #[serde(skip)] pub fisheye_set_aside: bool,
    #[serde(skip)] pub offline: bool,
    /// Nothing lies under `proxy_path`. Of this session, like `offline`.
    #[serde(skip)] pub proxy_gone: bool,
    /// Another file lies there than the one that was imported. Of this session, like `offline`; `Document::refresh_media` knows it.
    #[serde(skip)] pub replaced: Option<Arc<Replaced>>,
}
/// What this session found under the path is no difference between two states of the work: what was imported is compared.
impl PartialEq for MediaItem {
    fn eq(&self, o: &MediaItem) -> bool {
        let MediaItem { id, name, path, bin, label, flags, rating, notes, keywords, mark_in, mark_out, sound_in, sound_out, color_space_override, range_override, exposure, pipeline, channel_mode, channel_order, synced, proxy_path, decode, order, transcripts, measured, seen, fields, good, limit, original, original_in, photo, grades, default_grade, mattes, grew, growing, by_ai, offline, proxy_gone, info: _, replaced: _, eye_beside: _, fisheye_beside: _, fov_beside: _, curve_beside: _, processor_beside: _, hdr_beside: _, hdrs_beside: _, fisheye_set_aside: _ } = self;
        self.imported() == o.imported()
            && *id == o.id
            && *name == o.name
            && *path == o.path
            && *bin == o.bin
            && *label == o.label
            && *flags == o.flags
            && *rating == o.rating
            && *notes == o.notes
            && *keywords == o.keywords
            && *mark_in == o.mark_in
            && *mark_out == o.mark_out
            && *sound_in == o.sound_in
            && *sound_out == o.sound_out
            && *color_space_override == o.color_space_override
            && *range_override == o.range_override
            && *exposure == o.exposure
            && *pipeline == o.pipeline
            && *channel_mode == o.channel_mode
            && *channel_order == o.channel_order
            && *synced == o.synced
            && *proxy_path == o.proxy_path
            && *decode == o.decode
            && *order == o.order
            && *transcripts == o.transcripts
            && *measured == o.measured
            && *seen == o.seen
            && *fields == o.fields
            && *good == o.good
            && *limit == o.limit
            && *original == o.original
            && *original_in == o.original_in
            && *photo == o.photo
            && *grades == o.grades
            && *default_grade == o.default_grade
            && *mattes == o.mattes
            && *grew == o.grew
            && *growing == o.growing
            && *by_ai == o.by_ai
            && *offline == o.offline
            && *proxy_gone == o.proxy_gone
    }
}
/// What was imported is saved: that another file is there is known again when the project is opened.
impl Serialize for MediaItem {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let twins = crate::twin::in_file() && crate::decode::beside::has(self);
        if self.replaced.is_none() && !twins {
            return MediaItem::serialize(self, s);
        }
        let mut m = self.clone();
        // (a recording that grew while it was written is what it grew into: media-growing)
        if self.replaced.is_some() {
            (m.info, m.replaced) = (self.recording().clone(), None);
        }
        if twins {
            crate::decode::beside::out(&mut m)
        }
        MediaItem::serialize(&m, s)
    }
}
impl<'de> Deserialize<'de> for MediaItem {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let mut m = MediaItem::deserialize(d)?;
        crate::decode::beside::back(&mut m);
        Ok(m)
    }
}
impl MediaItem {
    /// The clip that it was rendered from in place, and where that begins in it (before its beginning, when the file was cut).
    pub fn rendered_from(&self) -> Option<(&ClipRef, Time)> {
        let o = self.original.as_ref()?;
        Some((o, self.original_in.unwrap_or_else(|| ((self.info.duration - o.dur) / 2).max(Time::ZERO))))
    }
    /// A field of the take: what was written, else what the slate or the file says; "" = nothing.
    pub fn field(&self, name: &str) -> &str {
        let meta = |k: &str| self.info.meta.get(k).map(String::as_str).filter(|s| !s.is_empty());
        let file = || match name {
            "reel" if !self.info.reel.is_empty() => Some(self.info.reel.as_str()),
            "camera" => meta("camera.model"),
            _ => None,
        };
        self.fields.get(name).map(String::as_str).filter(|s| !s.is_empty()).or_else(|| meta(&format!("slate.{name}"))).or_else(file).or_else(|| meta(name)).unwrap_or("")
    }
    /// Where it was taken, latitude and longitude in degrees: as it was told here (the field `gps`), else as its file says. None: nowhere that is known.
    pub fn located(&self) -> Option<[f64; 2]> {
        place_of(self.field("gps"))
    }
    /// How its file, or its files, are read.
    pub fn pictures(&self) -> Pictures { self.imported().pictures() }
    /// Something lies under its path: the file, or of a sequence one of its pictures.
    pub fn lies_there(&self) -> bool {
        let p = std::path::Path::new(&self.path);
        if p.exists() { return true }
        let Pictures::Run { first, frames, .. } = self.pictures() else { return false };
        numbered::Numbered::any(p).is_some_and(|n| (first..first + frames as i64).any(|k| n.has(k)))
    }
    /// How many of its files lie under its path: one, or of a sequence so many of its pictures.
    pub fn lie_there(&self) -> usize {
        let p = std::path::Path::new(&self.path);
        match (self.pictures(), numbered::Numbered::any(p)) {
            (Pictures::Run { first, frames, .. }, Some(n)) => (first..first + frames as i64).filter(|k| n.has(*k)).count(),
            _ => p.exists() as usize,
        }
    }
    /// The facts of the file that was imported.
    pub fn imported(&self) -> &MediaInfo { self.replaced.as_ref().map_or(&self.info, |r| &r.imported) }
    /// The facts of the recording that was imported, as far as it is known: of one that grew while it was written what it grew into.
    pub fn recording(&self) -> &MediaInfo { self.replaced.as_ref().map_or(&self.info, |r| r.grew().unwrap_or(&r.imported)) }
    /// What was found under the path, or that it is what was imported.
    pub fn becomes(&mut self, r: Option<Arc<Replaced>>) {
        self.info = match &r {
            Some(r) => r.now.clone(),
            None => self.imported().clone(),
        };
        self.replaced = r;
    }
    /// The small copy that stands for it, if it is there and one of this recording.
    pub fn proxy(&self) -> &str {
        if self.proxy_gone || self.proxy_of_another() { "" } else { &self.proxy_path }
    }
    /// The small copy was made of another recording than this.
    pub fn proxy_of_another(&self) -> bool {
        let other = self.replaced.as_ref().is_some_and(|r| r.change.another());
        // those that were made here carry what they were made of in their name: the content, and the (small) number of the item
        let name = file_stem(&self.proxy_path).split_once('-').filter(|x| x.0.len() == 16 && !x.1.is_empty() && x.1.bytes().all(|c| c.is_ascii_digit()));
        let of = name.and_then(|x| u64::from_str_radix(x.0, 16).ok());
        other || of.is_some_and(|f| (f ^ self.info.fingerprint) >> 40 != 0)
    }
    /// What the manual order sorts by: items that were never moved stand in the order in which they came.
    pub fn place(&self) -> f64 { if self.order == 0.0 { self.id as f64 } else { self.order } }
    /// Data range when it is known better than the stream's own flag: set by hand, else a camera whose flag is known to be wrong.
    pub fn full_range(&self) -> Option<bool> { self.range_override.or(match self.info.range_hint { 0 => Some(false), 1 => Some(true), _ => None }) }
    pub fn color_space(&self) -> &str { if !self.color_space_override.is_empty() { &self.color_space_override } else if !self.info.color_space.is_empty() { &self.info.color_space } else { "rec709" } }
}
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Bin {
    pub id: Id, #[serde(skip_serializing_if = "dflt")] pub parent: Id, pub name: String, #[serde(skip_serializing_if = "dflt")] pub label: LabelColor,
    /// Smart bin: shows every media item that matches; nothing is in it.
    #[serde(skip_serializing_if = "dflt")] pub query: String,
    /// What was removed from the project, until it is taken out again or the bin is emptied (G-62).
    #[serde(skip_serializing_if = "dflt")] pub trash: bool,
    /// Disabled: what is in it is left out of searches and smart bins.
    #[serde(skip_serializing_if = "dflt")] pub off: bool,
    /// Place among its neighbours; 0 = never moved: behind those, by name.
    #[serde(skip_serializing_if = "dflt")] pub order: u32,
}

// ------------------------------------------------------------------ effects & grade
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Effect {
    pub id: Id,
    #[serde(rename = "type")] pub kind: String,
    #[serde(default = "yes", skip_serializing_if = "is_true")] pub enabled: bool,
    #[serde(default, skip_serializing_if = "dflt")] pub params: ParamSet,
    /// Type `comp`: the composition it is (its published parameters are `params`). Types `surface` and `sky`: the composition that they show, 0 = none.
    #[serde(default, skip_serializing_if = "dflt")] pub comp: Id,
    /// Outlines in which it works; none = everywhere. `schemas::window` places and tracks them all together (`mask_params`).
    #[serde(default, skip_serializing_if = "dflt")] pub masks: Vec<Arc<crate::vector::VShape>>,
    #[serde(default, skip_serializing_if = "dflt")] pub mask_params: ParamSet,
    /// Effects of light (`found_light::MEASURED`): what is bright where it stands. It is the clip's: a preset or another clip has none of it.
    #[serde(default, skip_serializing_if = "Option::is_none")] pub light: Option<crate::found_light::FoundLight>,
}
impl Effect {
    pub fn new(id: Id, kind: &str) -> Self { Effect { id, kind: kind.into(), enabled: true, params: ParamSet::default(), comp: 0, masks: vec![], mask_params: ParamSet::default(), light: None } }
    /// It is a composition, or shows one (the graphic of a surface, a sky).
    pub fn composed(&self) -> bool { self.kind == "comp" || self.comp != 0 }
    /// Something of it has keyframes, its outlines among them.
    pub fn animated(&self) -> bool { self.params.any_animated() || self.mask_params.any_animated() || self.masks.iter().any(|m| m.animated()) }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CurveKind { Y, R, G, B, HueHue, HueSat, HueLum, LumSat, SatSat, SatLum }
pub const CURVE_KINDS: [CurveKind; 10] = [CurveKind::Y, CurveKind::R, CurveKind::G, CurveKind::B, CurveKind::HueHue, CurveKind::HueSat, CurveKind::HueLum, CurveKind::LumSat, CurveKind::SatSat, CurveKind::SatLum];
/// Control points (x, y) sorted by x. Y/R/G/B: identity when empty. Hue*/Lum*/Sat*: y = 0.5 is neutral; Hue curves are periodic. Monotone cubic.
pub type Curve = Vec<[f32; 2]>;
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Curves {
    #[serde(skip_serializing_if = "Vec::is_empty")] pub y: Curve, #[serde(skip_serializing_if = "Vec::is_empty")] pub r: Curve,
    #[serde(skip_serializing_if = "Vec::is_empty")] pub g: Curve, #[serde(skip_serializing_if = "Vec::is_empty")] pub b: Curve,
    #[serde(skip_serializing_if = "Vec::is_empty")] pub hue_hue: Curve, #[serde(skip_serializing_if = "Vec::is_empty")] pub hue_sat: Curve,
    #[serde(skip_serializing_if = "Vec::is_empty")] pub hue_lum: Curve, #[serde(skip_serializing_if = "Vec::is_empty")] pub lum_sat: Curve,
    #[serde(skip_serializing_if = "Vec::is_empty")] pub sat_sat: Curve, #[serde(skip_serializing_if = "Vec::is_empty")] pub sat_lum: Curve,
}
impl Curves {
    pub fn get(&self, k: CurveKind) -> &Curve { use CurveKind::*; match k { Y => &self.y, R => &self.r, G => &self.g, B => &self.b, HueHue => &self.hue_hue, HueSat => &self.hue_sat, HueLum => &self.hue_lum, LumSat => &self.lum_sat, SatSat => &self.sat_sat, SatLum => &self.sat_lum } }
    pub fn get_mut(&mut self, k: CurveKind) -> &mut Curve { use CurveKind::*; match k { Y => &mut self.y, R => &mut self.r, G => &mut self.g, B => &mut self.b, HueHue => &mut self.hue_hue, HueSat => &mut self.hue_sat, HueLum => &mut self.hue_lum, LumSat => &mut self.lum_sat, SatSat => &mut self.sat_sat, SatLum => &mut self.sat_lum } }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowType {
    #[default] Circle, Linear, Polygon, Bezier, Gradient,
    /// The outline of a person or thing, frame by frame (`Window::outline`).
    Matte,
    /// A kind this version does not know: kept in the file as it is, without effect.
    Unknown,
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum MaskOp { #[default] Add, Subtract, Intersect }
/// Corners of a polygon window, vertices of a Bezier window: what is drawn exactly.
pub const MAX_POLYGON: usize = 256;
pub const MAX_BEZIER: usize = 64;
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, remote = "Self")]
pub struct Window {
    pub id: Id, #[serde(rename = "type")] pub kind: WindowType,
    #[serde(skip_serializing_if = "dflt")] pub name: String,
    #[serde(skip_serializing_if = "dflt")] pub disabled: bool,
    #[serde(skip_serializing_if = "dflt")] pub invert: bool,
    #[serde(skip_serializing_if = "dflt")] pub op: MaskOp,
    /// schemas::window(): center, size, rotation, softness, opacity + tracking — animatable.
    #[serde(skip_serializing_if = "dflt")] pub params: ParamSet,
    /// Polygon: vertices; Bezier: triples (in handle, vertex, out handle). Normalized 0..1 of the frame.
    #[serde(skip_serializing_if = "dflt")] pub points: Vec<[f32; 2]>,
    /// Polygon, Bezier: the points of its keys (`shapes`, parameter "shape"); while there are some `points` are what is there without them.
    #[serde(skip_serializing_if = "dflt")] pub shapes: Vec<Vec<[f32; 2]>>,
    /// Matte: whose outline. Its mask is a file in the cache, made again from this when it is not there.
    #[serde(skip_serializing_if = "Option::is_none")] pub outline: Option<Outline>,
    /// Matte: what was mended by hand, in this order.
    #[serde(skip_serializing_if = "dflt")] pub paint: Vec<Arc<MaskStroke>>,
    /// It lies on the picture and goes with it, however that lies in the frame; its numbers are shares of the picture. The shape (width over height) of the one that it was
    /// drawn on: in one of another shape it is at the same place of it. 0: it stands in the frame. (An outline is of the picture always.)
    #[serde(skip_serializing_if = "dflt")] pub on_picture: f32,
    /// Unknown: what the file says.
    #[serde(skip)] pub raw: Option<Arc<serde_json::Value>>,
    /// `press` and `kept` of the strokes of `paint` again, each with its mark, beside them: versions before 8 name strokes by their place
    /// (`twin`). Only while the window is written or read; it is always empty, and the strokes have it.
    #[doc(hidden)] #[serde(rename = "pressed", skip_serializing_if = "Vec::is_empty")] pub pressed_beside: Vec<crate::twin::Pressed>,
}
/// A stroke over the mask of an outline, in places of the picture of its media (0..1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MaskStroke {
    /// Takes away instead of adding.
    #[serde(skip_serializing_if = "dflt")] pub erase: bool,
    /// Half its width, heights of the picture, and the share of it that is soft.
    pub radius: f32, pub soft: f32,
    /// The source frame it was painted in, and those it is for: in the others it goes along with the mask.
    pub frame: i64, pub first: i64, pub last: i64,
    /// In the window of a group: of whose picture it is (0: whichever is there).
    #[serde(skip_serializing_if = "dflt")] pub media: Id,
    pub points: Vec<[f32; 2]>,
    /// How hard each point was pressed, 0..1: the share of the width that it has there. Empty: all of it everywhere.
    #[serde(skip_serializing_if = "Vec::is_empty")] pub press: Vec<f32>,
    /// Where it stopped at an edge of the picture (`pn_vision::mask::kept`); empty: all of it is there.
    #[serde(skip_serializing_if = "dflt")] pub kept: String,
    /// How much of it there is, 0..1: several strokes over each other come to more.
    #[serde(skip_serializing_if = "is_one32")] pub flow: f32,
    /// Of a thing on a photo that somebody pressed on: where.
    #[serde(skip_serializing_if = "Option::is_none")] pub pressed_at: Option<[f32; 2]>,
    /// How wide that press was, heights of the photo (0: as wide as one is when nothing says it).
    #[serde(skip_serializing_if = "dflt")] pub pressed_with: f32,
    /// Of the things that the press can mean: which one this is, from 1, and how many there are. 0: nobody looked.
    #[serde(skip_serializing_if = "dflt")] pub meant: [u8; 2],
}
impl MaskStroke {
    /// Strokes of a window, and points of one.
    pub const MOST: usize = 512;
    pub const POINTS: usize = 2048;
}
impl Default for MaskStroke { fn default() -> Self { MaskStroke { erase: false, radius: 0.02, soft: 0.5, frame: 0, first: 0, last: 0, media: 0, points: vec![], press: vec![], kept: String::new(), flow: 1.0, pressed_at: None, pressed_with: 0.0, meant: [0; 2] } } }
/// What a segmentation looks for.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum OutlineOf {
    /// Everybody together.
    #[default] People,
    EachPerson,
    Objects,
    /// How near everything is: 1 nearest, 0 farthest.
    Depth,
    Sky,
    /// The points of every face.
    Faces,
    /// The points of a surface that bends, from `quad` in `frame` on.
    Surface,
    /// Parts of everybody's face, or of the one at `at`.
    FaceSkin,
    Eyes,
    Brows,
    Lips,
    Teeth,
    /// Of everybody whose face is seen, or of the one at `at`.
    Hair,
    Clothes,
    /// All of it: face, ears, neck, arms and hands.
    Skin,
    /// What a landscape is made of.
    Water,
    Plants,
    Buildings,
    Mountains,
    Ground,
}
/// The subject of a matte window in the frames of its clip's media.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Outline {
    pub of: OutlineOf,
    /// A place on the subject in source frame `frame` (0..1 of the picture); None: everything that was found.
    #[serde(skip_serializing_if = "Option::is_none")] pub at: Option<[f32; 2]>,
    pub frame: i64,
    /// Source frames that are analysed, and the longest side of the mask.
    pub first: i64, pub last: i64, pub size: u32,
    /// Of a surface: its corners in `frame` (0..1 of the picture; top left, top right, bottom right, bottom left).
    #[serde(skip_serializing_if = "Option::is_none")] pub quad: Option<[[f32; 2]; 4]>,
    /// Of somebody in a set of photos: the media of those that they are in, and a place on them there. In the others they are not.
    #[serde(skip_serializing_if = "Vec::is_empty")] pub who: Vec<(Id, [f32; 2])>,
    /// It comes of a list of everything that was found: what the list had at this place, as it was; not what a press there is (which looks closer).
    #[serde(skip_serializing_if = "dflt")] pub listed: bool,
    /// The way in which it was looked for when somebody had it made again (`pn_vision::mask::WAY` of that version); 0: as it was found first. Another way is another mask: the one before stays, and comes
    /// back when making again is undone.
    #[serde(skip_serializing_if = "dflt")] pub way: u32,
}
impl Outline {
    /// What it asks for in a photo. None: who is meant is not in it.
    pub fn in_photo(&self, media: Id) -> Option<std::borrow::Cow<'_, Outline>> {
        if self.who.is_empty() {
            return Some(std::borrow::Cow::Borrowed(self));
        }
        let at = self.who.iter().find(|w| w.0 == media)?.1;
        Some(std::borrow::Cow::Owned(Outline { of: self.of, at: Some(at), frame: self.frame, first: self.first, last: self.last, size: self.size, quad: self.quad, who: vec![], listed: self.listed, way: self.way }))
    }
}

/// Motion that a stabilisation corrects.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum StabModel {
    Translation, #[default] Similarity, Perspective,
    /// The turns that the camera recorded.
    Gyro,
    /// The holes along the edges of scanned film: the film is held where it lay, shifts alone.
    Perforations,
}
/// Time a sensor takes from its first to its last row.
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum StabReadout { Off, #[default] Measure, Ms(f64) }
/// How a clip is stabilised. What was measured is a file in the cache, made again from this when it is not there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stabilize {
    // the measurement: source frames, most general motion, rolling shutter
    pub first: i64, pub last: i64,
    pub measured: StabModel,
    pub readout: StabReadout,
    /// Of recorded turns: what a person says beside the file, in its place. Focal length in mm (of a picture 36 mm wide), and how late the readings are in ms.
    #[serde(skip_serializing_if = "Option::is_none")] pub focal: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")] pub sync: Option<f64>,
    // the virtual camera
    pub model: StabModel,
    /// 0 = stills, even moves and gentle accelerations; else everything faster than this many seconds is taken out.
    pub smooth: f64,
    /// Hold still wherever the crop allows it.
    pub lock: bool,
    /// Largest crop, as a zoom factor.
    pub max_zoom: f64,
    /// Zoom as much as needed at each moment instead of one zoom per shot.
    pub adaptive: bool,
    /// Straighten the rolling shutter that was measured.
    pub rolling_shutter: bool,
}
impl Default for Stabilize {
    fn default() -> Self { Stabilize { first: 0, last: 0, measured: StabModel::Similarity, readout: StabReadout::Measure, focal: None, sync: None, model: StabModel::Similarity, smooth: 0.0, lock: false, max_zoom: 1.2, adaptive: false, rolling_shutter: true } }
}
/// Never written empty, and empty it is said: the colour settings have a field of this name that always has a value, and what is said goes by the name.
fn not_empty<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<f32>, D::Error> {
    let v = Option::<f32>::deserialize(d)?;
    if v.is_none() { crate::watch::strange(crate::watch::Why::Form); }
    Ok(v)
}
/// Earlier files hold the path of a cache file here: the settings in it are lost with it, so it reads as none.
fn stabilize_or_path<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Box<Stabilize>>, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    if v.is_object() { return Stabilize::deserialize(crate::watch::Watch::new(v)).map(|s| Some(Box::new(s))).map_err(serde::de::Error::custom) }
    if !v.is_null() { crate::watch::strange(crate::watch::Why::Form); }
    Ok(None)
}
/// `foreign::known_fields` for windows, which are read by hand.
pub(crate) fn window_fields<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Window, D::Error> { Window::deserialize(d) }
impl Window {
    fn known(v: &serde_json::Value) -> bool {
        v.get("type").is_none_or(|t| serde_json::from_value::<WindowType>(t.clone()).is_ok_and(|k| k != WindowType::Unknown))
    }
}
/// As its fields are.
struct Plain(Window);
impl Serialize for Plain {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> { Window::serialize(&self.0, s) }
}
impl Serialize for Window {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let Some(raw) = self.raw.as_ref().filter(|_| self.kind == WindowType::Unknown) else {
            // (what the strokes hold that versions before 8 do not know stands beside them too: `twin`)
            let (pressed, flows) = (crate::twin::paint_out(&self.paint), crate::twin::flows_out(&self.paint));
            if pressed.is_empty() && flows.is_empty() {
                return Window::serialize(self, s);
            }
            let plain = Plain(Window { pressed_beside: pressed, ..self.clone() });
            return if flows.is_empty() { plain.serialize(s) } else { crate::twin::WithFlows { window: plain, flows }.serialize(s) };
        };
        // what can be changed without knowing the kind
        let mut v = serde_json::Value::clone(raw);
        if let Some(o) = v.as_object_mut() {
            o.insert("id".into(), self.id.into());
            for (k, x, off) in [("name", self.name.clone().into(), self.name.is_empty()), ("disabled", self.disabled.into(), !self.disabled)] {
                if off { o.remove(k); } else { o.insert(k.into(), x); }
            }
        }
        v.serialize(s)
    }
}
impl<'de> Deserialize<'de> for Window {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Window, D::Error> {
        let mut v = serde_json::Value::deserialize(d)?;
        if Window::known(&v) {
            // (no field of its own: it is gone when the strokes have it. What cannot be read is none)
            let flows = v.as_object_mut().and_then(|o| o.shift_remove("flows")).and_then(|f| serde_json::from_value(f).ok()).unwrap_or_default();
            let mut w = Window::deserialize(crate::watch::Watch::new(v)).map_err(serde::de::Error::custom)?;
            let p = std::mem::take(&mut w.pressed_beside);
            crate::twin::paint_back(&mut w.paint, p);
            crate::twin::flows_back(&mut w.paint, flows);
            return Ok(w);
        }
        Ok(Window {
            id: v["id"].as_u64().unwrap_or(0),
            kind: WindowType::Unknown,
            name: v["name"].as_str().unwrap_or("").into(),
            disabled: v["disabled"].as_bool().unwrap_or(false),
            raw: Some(Arc::new(v)),
            ..Window::default()
        })
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum NodeType { #[default] Corrector, Parallel, Layer, Splitter, Combiner, Fx, Transform, /// A graph in one node (`edit::compound`): its nodes stand `inside` it.
    Compound }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Node {
    pub id: Id, #[serde(rename = "type")] pub kind: NodeType,
    #[serde(skip_serializing_if = "dflt")] pub label: String,
    /// Whom or what it covers in its clip, as `privacy` found them: `person:1, plate:2`. "" = it is no cover, whatever it is called (`edit::is_cover`).
    #[serde(skip_serializing_if = "dflt")] pub hides: String,
    /// Marks the node in the graph.
    #[serde(skip_serializing_if = "dflt")] pub color: LabelColor,
    #[serde(skip_serializing_if = "is_true")] pub enabled: bool,
    /// It was on when its grade went off as a whole (`Grade::off`).
    #[serde(skip_serializing_if = "dflt")] pub held: bool,
    /// Graph editor position.
    pub pos: [f32; 2],
    /// RGB inputs: node ids, 0 = graph source. Corrector/Fx/Transform use inputs[0]; mixers use all, in order (bottom to top).
    pub inputs: Vec<Id>,
    /// Optional node whose key (matte) is multiplied in; 0 = none.
    #[serde(skip_serializing_if = "dflt")] pub key_in: Id,
    /// schemas::node() for Corrector, layer() for mixers, transform_node() for Transform, the fx schema for Fx.
    #[serde(skip_serializing_if = "dflt")] pub params: ParamSet,
    #[serde(skip_serializing_if = "dflt")] pub curves: Curves,
    /// The curves of its keys (`shapes`, parameter "curve_shape"); while there are some `curves` are what is there without them.
    #[serde(skip_serializing_if = "dflt")] pub shapes: Vec<Curves>,
    #[serde(skip_serializing_if = "dflt")] pub windows: Vec<Window>,
    /// LUT at the end of the node: absolute path or "builtin:<id>".
    #[serde(skip_serializing_if = "dflt")] pub lut: String,
    #[serde(skip_serializing_if = "is_one32")] pub lut_mix: f32,
    /// Fx node type id.
    #[serde(skip_serializing_if = "dflt")] pub fx: String,
    /// What was drawn in the picture for a key by volume, in the order in which it was.
    #[serde(skip_serializing_if = "dflt")] pub strokes: Vec<KeyStroke>,
    /// Colours that are taken to others, and those that stay (`pn_render::warp`).
    #[serde(skip_serializing_if = "dflt")] pub warp: Vec<WarpPoint>,
    /// Nodes of clips that say the same are one node (`edit::shared_nodes`); "" = its clip's own.
    #[serde(skip_serializing_if = "dflt")] pub shared: String,
    /// Where the keyframes of a shared one count from, in the time of its own.
    #[serde(skip_serializing_if = "dflt")] pub shared_at: Time,
    /// A shared one that cannot be changed.
    #[serde(skip_serializing_if = "dflt")] pub locked: bool,
    /// The compound node (or the layer, `Grade::layers`) whose graph it is a part of; 0 = the first graph. Its inputs and its key are of that graph,
    /// where 0 is what goes into the compound (of a layer: the source).
    #[serde(skip_serializing_if = "dflt")] pub inside: Id,
    /// Of a compound node: the node of its graph whose picture comes out of it; 0 = what goes in.
    #[serde(skip_serializing_if = "dflt")] pub output: Id,
    /// Of a photograph: what it does was found for a rendering in which bright blue keeps its colour for longer, and so the photograph is rendered.
    #[serde(skip_serializing_if = "dflt")] pub late_blue: bool,
}
impl Default for Node { fn default() -> Self { Node { id: 0, kind: NodeType::Corrector, label: String::new(), hides: String::new(), color: LabelColor::None, enabled: true, held: false, pos: [0.0; 2], inputs: vec![0], key_in: 0, params: ParamSet::default(), curves: Curves::default(), shapes: vec![], windows: vec![], lut: String::new(), lut_mix: 1.0, fx: String::new(), strokes: vec![], warp: vec![], shared: String::new(), shared_at: Time::ZERO, locked: false, inside: 0, output: 0, late_blue: false } } }
impl Window {
    /// Its points at a moment. Of two outlines with as many points each goes its way; of others the nearer one is there.
    pub fn points_at(&self, t: Time) -> std::borrow::Cow<'_, [[f32; 2]]> {
        use std::borrow::Cow;
        let Some((a, b, k)) = crate::shapes::between(&self.params, crate::shapes::POINTS, t) else { return Cow::Borrowed(&self.points) };
        let of = |i: usize| self.shapes.get(i).or(self.shapes.last()).unwrap_or(&self.points);
        let (a, b) = (of(a), of(b));
        match () {
            _ if k == 0.0 || a == b => Cow::Borrowed(a),
            _ if a.len() != b.len() => Cow::Borrowed(if k < 0.5 { a } else { b }),
            _ => Cow::Owned(a.iter().zip(b).map(|(p, q)| [0, 1].map(|i| p[i] + (q[i] - p[i]) * k)).collect()),
        }
    }
}
impl Node {
    /// It bends colours: by curves, keyed or not, or by a warp.
    pub fn bends(&self) -> bool {
        self.curves != Curves::default() || !self.shapes.is_empty() || !self.warp.is_empty()
    }
    /// Its curves at a moment: from which to which, and how far between them.
    pub fn curves_between(&self, t: Time) -> (&Curves, &Curves, f32) {
        match crate::shapes::between(&self.params, crate::shapes::CURVES, t) {
            None => (&self.curves, &self.curves, 0.0),
            Some((a, b, k)) => {
                let of = |i: usize| self.shapes.get(i).or(self.shapes.last()).unwrap_or(&self.curves);
                (of(a), of(b), k)
            }
        }
    }
    pub fn schema(&self) -> &'static ParamSchema { match self.kind { NodeType::Parallel | NodeType::Layer | NodeType::Compound => schemas::layer(), NodeType::Transform => schemas::transform_node(), NodeType::Fx => schemas::video_fx(&self.fx).unwrap_or(schemas::node()), _ => schemas::node() } }
}
/// Of which colours a warp is: hue and saturation, or chroma along an axis and lightness.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum WarpPlane { #[default] HueSat, ChromaLuma }
/// A colour that a warp takes to another: hue (0 to 1 around) and saturation (1 is more than any colour of Rec.709 has), or chroma (-1 to 1) and lightness (1 is
/// white). What is nearer than `range` goes along; a pin stays, and what is near it less and less moves.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WarpPoint { #[serde(skip_serializing_if = "dflt")] pub plane: WarpPlane, pub from: [f32; 2], pub to: [f32; 2], pub range: f32, #[serde(skip_serializing_if = "dflt")] pub pin: bool }
impl Default for WarpPoint { fn default() -> Self { WarpPoint { plane: WarpPlane::HueSat, from: [0.0; 2], to: [0.0; 2], range: 0.25, pin: false } } }
/// Points of a warp of one node.
pub const MAX_WARP: usize = 128;
/// Colours that one stroke of a key by volume went over, as the qualifier sees them (0 to 1): they are in the key, or with `sub` taken out of it.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyStroke { #[serde(skip_serializing_if = "dflt")] pub sub: bool, pub colors: Vec<[f32; 3]> }
/// Colours of a node's strokes that are looked at; those of more strokes than that are thinned.
pub const MAX_KEY_COLORS: usize = 96;
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, remote = "Self")]
pub struct Grade {
    #[serde(skip_serializing_if = "dflt")] pub name: String,
    pub nodes: Vec<Node>,
    /// Output node id, 0 = source passthrough.
    pub output: Id,
    #[serde(skip_serializing_if = "dflt")] pub pipeline: ColorPipeline,
    /// Switched off as a whole: `Node::held` says which nodes that took.
    #[serde(skip_serializing_if = "dflt")] pub off: bool,
    /// Graphs over the first one, from below: compound nodes that read the source as it does, each laid over what is below it by its blend and
    /// opacity and where its key is, as a layer mixer does (`edit::compound`).
    #[serde(skip_serializing_if = "dflt")] pub layers: Vec<Id>,
    /// `hdr` of its pipeline is written here too, beside it: versions before 8 (0.4.x) write `pipeline` from what they know and leave it out where that is
    /// all as by default (as it is of a photo), and with it what they did not know there, but keep what they do not know of the grade itself (measured with
    /// the release build of 0.4). (It stays in `pipeline` as well, where builds before this one read
    /// it.) Only while the grade is written into a file or read (`twin`); it is always empty, and `pipeline` has it.
    #[doc(hidden)] #[serde(rename = "hdr", skip_serializing_if = "Option::is_none")] pub hdr_beside: Option<f32>,
}
/// `hdr` of the pipeline stands beside it in a file (`Grade::hdr_beside`, `twin`).
impl Serialize for Grade {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if self.pipeline.hdr.is_none() || !crate::twin::in_file() {
            return Grade::serialize(self, s);
        }
        let mut g = self.clone();
        g.hdr_beside = g.pipeline.hdr;
        Grade::serialize(&g, s)
    }
}
impl<'de> Deserialize<'de> for Grade {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let mut g = Grade::deserialize(d)?;
        // (up to 0.19.0 a cover was known by its name alone)
        for n in g.nodes.iter_mut().filter(|n| n.hides.is_empty()) {
            n.hides = n.label.strip_prefix(crate::edit::COVER).unwrap_or_default().into()
        }
        // (what stands beside it is its: what a version before 8 kept; a file of before said it inside only)
        if let Some(h) = g.hdr_beside.take() {
            g.pipeline.hdr = Some(h)
        }
        Ok(g)
    }
}
impl Grade {
    /// Every id of its own nodes that it holds: theirs, what they read, where they stand, what comes out of them, its output and its layers.
    pub fn map_ids(&mut self, mut to: impl FnMut(Id) -> Id) {
        self.output = to(self.output);
        self.layers.iter_mut().for_each(|l| *l = to(*l));
        for n in &mut self.nodes {
            (n.id, n.key_in, n.inside, n.output) = (to(n.id), to(n.key_in), to(n.inside), to(n.output));
            n.inputs.iter_mut().for_each(|i| *i = to(*i));
        }
    }
    /// One graph of nodes, without compounds and layers: what the renderer reads.
    pub fn is_flat(&self) -> bool { self.layers.is_empty() && self.nodes.iter().all(|n| n.kind != NodeType::Compound) }
    pub fn node(&self, id: Id) -> Option<&Node> { self.nodes.iter().find(|n| n.id == id) }
    pub fn node_mut(&mut self, id: Id) -> Option<&mut Node> { self.nodes.iter_mut().find(|n| n.id == id) }
    /// One node by itself: what the whole grade remembers of it is no longer true.
    pub fn set_enabled(&mut self, id: Id, on: bool) -> bool { self.node_mut(id).map(|n| (n.enabled, n.held) = (on, false)).is_some() }
    /// Everything off; which nodes that took is remembered. What covers somebody stays, and what it stands in: it goes off by its own switch alone.
    pub fn switch_off(&mut self) {
        let mut stays: Vec<Id> = self.nodes.iter().filter(|n| crate::edit::is_cover(n)).map(|n| n.id).collect();
        let mut k = 0;
        while let Some(i) = stays.get(k).copied() {
            stays.extend(self.node(i).map(|n| n.inside).filter(|i| *i != 0 && !stays.contains(i)));
            k += 1
        }
        for n in self.nodes.iter_mut().filter(|n| !stays.contains(&n.id)) {
            n.held = n.enabled || self.off && n.held;
            n.enabled = false
        }
        self.off = true
    }
    /// Nothing of it is on, but for what covers somebody.
    pub fn is_off(&self) -> bool {
        let own = || self.nodes.iter().filter(|n| !crate::edit::is_cover(n));
        !self.nodes.is_empty() && if own().next().is_some() { own().all(|n| !n.enabled) } else { self.nodes.iter().all(|n| !n.enabled) }
    }
    /// Brings back exactly what went off with the whole. Without that memory (a project of an older version) a grade of which nothing is on goes on
    /// as a whole, and those nodes are returned; one with a node on is on, and its nodes stay as they are.
    pub fn switch_on(&mut self) -> Vec<Id> {
        let known = std::mem::take(&mut self.off);
        let all = !known && self.is_off();
        let mut on = vec![];
        for n in &mut self.nodes {
            let held = std::mem::take(&mut n.held);
            let was = n.enabled;
            n.enabled |= all || known && held;
            if all && !was {
                on.push(n.id)
            }
        }
        on
    }
}
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Still { pub id: Id, pub name: String, #[serde(skip_serializing_if = "dflt")] pub album: String, pub grade: Arc<Grade>, pub image_path: String, pub source_clip: Id, pub time: Time,
    /// Size of the timeline that it was grabbed from; 0 = an earlier version grabbed it.
    #[serde(skip_serializing_if = "dflt")] pub frame: (u32, u32),
    /// schemas::reference_sizing(): where it lies beside what it is compared with.
    #[serde(skip_serializing_if = "dflt")] pub sizing: ParamSet }
impl Still {
    /// Its grade for a timeline of a size.
    pub fn grade_for(&self, to: (u32, u32)) -> Arc<Grade> {
        if self.frame == (0, 0) || self.frame == to { self.grade.clone() } else { Arc::new(crate::edit::grade_into(&self.grade, self.frame, to)) }
    }
}
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LutFile { pub path: String, pub content: u64 }
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GradeGroup { pub id: Id, pub name: String, pub pre: Option<Arc<Grade>>, pub post: Option<Arc<Grade>>,
    /// Alternatives, in their order, with the one in use as it was when another was chosen last; none: there is only what is in use.
    #[serde(skip_serializing_if = "Vec::is_empty")] pub versions: Vec<GroupVersion>,
    /// Which of them is in use.
    #[serde(skip_serializing_if = "dflt")] pub version: String,
    /// Effects of its clips, after their own. Their keyframes are in the time of the timeline.
    #[serde(skip_serializing_if = "dflt")] pub fx: Vec<Effect>,
    /// Photographs that were made one set: the white balance (kelvin, tint) that their camera RAW was given then.
    #[serde(skip_serializing_if = "Option::is_none")] pub white: Option<[f32; 2]>,
    /// What an AI did to it, by whom (`by_ai`): every clip of the group shows it.
    #[serde(skip_serializing_if = "dflt")] pub by_ai: crate::by_ai::ByAi }
/// What a group grades its clips with, under a name.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GroupVersion { pub name: String, pub pre: Option<Arc<Grade>>, pub post: Option<Arc<Grade>> }
impl GradeGroup {
    /// Every graph of it, those of the versions too.
    pub fn graphs(&self) -> impl Iterator<Item = &Arc<Grade>> { self.pre.iter().chain(&self.post).chain(self.versions.iter().flat_map(|v| v.pre.iter().chain(&v.post))) }
    pub fn graphs_mut(&mut self) -> impl Iterator<Item = &mut Arc<Grade>> { self.pre.iter_mut().chain(&mut self.post).chain(self.versions.iter_mut().flat_map(|v| v.pre.iter_mut().chain(&mut v.post))) }
}

// ------------------------------------------------------------------ timeline
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Marker { pub id: Id, pub t: Time, #[serde(skip_serializing_if = "dflt")] pub dur: Time, #[serde(skip_serializing_if = "dflt")] pub name: String, #[serde(skip_serializing_if = "dflt")] pub note: String, pub color: LabelColor, /// Hidden: not snapped to, not exported.
    #[serde(skip_serializing_if = "dflt")] pub off: bool,
    #[serde(skip_serializing_if = "dflt")] pub keywords: Vec<String>,
    /// What is drawn on its picture.
    #[serde(skip_serializing_if = "dflt")] pub shapes: Vec<crate::records::Drawing>,
    /// A chapter of the film begins here (markers of timelines only). (Every edit copies the markers of its timeline, and hardly any is a chapter or a cue.)
    #[serde(skip_serializing_if = "dflt")] pub chapter: Option<Box<Chapter>>,
    /// A line to be spoken again (ADR) over the range of the marker: its name is the number of the cue, its note the line (markers of timelines only).
    #[serde(skip_serializing_if = "dflt")] pub cue: Option<Box<Cue>>,
    /// The comment of the timeline that it stands for (`review op=to_markers`, `sync`): it follows its status and answers.
    #[serde(skip_serializing_if = "dflt")] pub comment: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub others: Others }
/// What a marker says as a cue of ADR.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cue {
    /// Who speaks it.
    #[serde(skip_serializing_if = "dflt")] pub character: String,
    /// The cue that it was copied from, with its timeline: what was recorded for that one was recorded for it.
    #[serde(skip_serializing_if = "dflt")] pub of: Id,
}
/// What other applications keep in an interchange file about an object (`{"item": {their name: …}}`; of a clip also "media", of a timeline also
/// "stack"): handed on to the next one as it is, and without any effect here.
pub type Others = Option<Arc<serde_json::Value>>;
/// What a marker says as a chapter.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chapter {
    /// Empty: the name of the marker.
    #[serde(skip_serializing_if = "dflt")] pub title: String,
    /// The picture that stands for it, from the marker on.
    #[serde(skip_serializing_if = "dflt")] pub thumb: Time,
}

/// How much of something lies before what a clip shows of it, and how much behind that: a cut fell into it. Nothing: all of it is there.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Beyond {
    #[serde(skip_serializing_if = "dflt")] pub before: Time,
    #[serde(skip_serializing_if = "dflt")] pub after: Time,
}
/// Attached to a clip edge; a head transition blends from the adjacent previous clip (or from nothing).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Transition {
    /// Transition schema id ("cross_dissolve", ...; audio: "audio_fade").
    #[serde(rename = "type")] pub kind: String,
    pub dur: Time,
    /// Head transition: fraction placed BEFORE the cut (0.5 centered, 0 = starts at cut, 1 = ends at cut).
    pub align: f32,
    #[serde(skip_serializing_if = "dflt")] pub params: ParamSet,
    /// Disabled: plays as a cut and keeps its place.
    #[serde(skip_serializing_if = "dflt")] pub off: bool,
    /// Type `comp`: the composition it is, of the picture before (its first input) and the one after. Its published parameters are `params`.
    #[serde(skip_serializing_if = "dflt")] pub comp: Id,
    #[serde(skip_serializing_if = "Option::is_none")] pub others: Others,
}
impl Default for Transition { fn default() -> Self { Transition { kind: "cross_dissolve".into(), dur: Time::SECOND, align: 0.5, params: ParamSet::default(), off: false, comp: 0, others: None } } }

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum ClipKind { #[default] Media, Title, Generator, Adjustment, Compound, Multicam, /// The picture a composition makes (`Clip::comp`).
    Comp }
/// Another source for the place of a clip: what `Clip` says of its source, with the range that was in use.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Take {
    pub kind: ClipKind,
    #[serde(skip_serializing_if = "dflt")] pub media: Id,
    #[serde(skip_serializing_if = "dflt")] pub sequence: Id,
    #[serde(skip_serializing_if = "dflt")] pub stream: u32,
    #[serde(skip_serializing_if = "dflt")] pub input: crate::camera_rules::Reading,
    #[serde(skip_serializing_if = "dflt")] pub angle: u32,
    pub name: String,
    #[serde(skip_serializing_if = "dflt")] pub src_in: Time,
    pub dur: Time,
    #[serde(skip_serializing_if = "dflt")] pub key_origin: Time,
    #[serde(default = "one64", skip_serializing_if = "is_one64")] pub speed: f64,
    #[serde(skip_serializing_if = "dflt")] pub reverse: bool,
    #[serde(skip_serializing_if = "dflt")] pub freeze: bool,
    #[serde(skip_serializing_if = "dflt")] pub remap: Vec<RemapPoint>,
    #[serde(skip_serializing_if = "Option::is_none")] pub stabilization: Option<Box<Stabilize>>,
    /// -1 rejected, 0 unrated, 1 to 5 stars.
    #[serde(skip_serializing_if = "dflt")] pub rating: i8,
    #[serde(skip_serializing_if = "dflt")] pub note: String,
}
impl Default for Take { fn default() -> Self { Take { kind: ClipKind::Media, media: 0, sequence: 0, stream: 0, input: Default::default(), angle: 0, name: String::new(), src_in: Time::ZERO, dur: Time::ZERO, key_origin: Time::ZERO, speed: 1.0, reverse: false, freeze: false, remap: vec![], stabilization: None, rating: 0, note: String::new() } } }
/// What is heard when the angle of a multicam clip changes.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum AngleSound {
    /// One angle all the time.
    #[default] Locked,
    /// The angle that is seen.
    Follow,
    /// All angles, as the faders of the multicam timeline mix them.
    Mix,
    /// One angle all the time, each track that it recorded on a track of its own.
    Tracks,
    /// One angle all the time, every channel that it recorded as the channels of one sound.
    Adaptive,
}
/// `Clip::stream` of a sound that has the channels of every stream, one stream behind the other.
pub const ALL_STREAMS: u32 = u32::MAX;
/// How the grade of a multicam clip meets that of its angle.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum AngleGrade {
    /// On the angle as it is graded, in the output space, like the grade of a compound clip.
    #[default] Over,
    /// In its place, where the recording is graded.
    Replace,
}
/// Sound of another file that belongs to a media item.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SyncedSound {
    pub media: Id,
    /// Time of this item at which time 0 of the other lies; negative: it began earlier.
    pub at: Time,
    /// Seconds of the other per second of this item (the clocks of two devices differ).
    #[serde(default = "one64", skip_serializing_if = "is_one64")] pub speed: f64,
    /// It is placed instead of this item's own sound, else beside it.
    pub replace: bool,
    /// How `at` was found: timecode, waveform, in, out, marker, start, offset.
    pub method: String,
    #[serde(skip_serializing_if = "dflt")] pub confidence: f32,
    /// What was heard when it was found: the contents of the item and of the other (`MediaInfo::fingerprint`); 0 = nothing was.
    #[serde(skip_serializing_if = "dflt")] pub of: [u64; 2],
}
impl SyncedSound {
    /// It was found by the sound of other recordings than those that lie there now.
    pub fn stale(&self, item: &MediaItem, other: &MediaItem) -> bool {
        let another = |was: u64, i: &MediaInfo| was != 0 && i.fingerprint != 0 && was != i.fingerprint;
        another(self.of[0], &item.info) || another(self.of[1], &other.info)
    }
}
impl Default for SyncedSound { fn default() -> Self { SyncedSound { media: 0, at: Time::ZERO, speed: 1.0, replace: true, method: String::new(), confidence: 0.0, of: [0; 2] } } }
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum RetimeMode { #[default] Nearest, Blend, OpticalFlow,
    /// By the frame processor of the system; optical flow where there is none.
    Ml }
/// How far something may move from frame to frame: `Small` looks near by alone and is not led astray by what is alike further away.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum FlowRange { Small, #[default] Medium, Large }
/// The size of the pictures in which motion is estimated: half of the usual one, the usual one, twice that.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum FlowQuality { Faster, #[default] Better, Best }
/// How `RetimeMode::OpticalFlow` estimates motion.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Flow {
    #[serde(skip_serializing_if = "dflt")] pub range: FlowRange,
    #[serde(skip_serializing_if = "dflt")] pub quality: FlowQuality,
}
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RemapPoint {
    pub t: Time, pub src: Time,
    #[serde(skip_serializing_if = "dflt")] pub interp: Interp,
    /// Bezier: the inner two of the four points of the curve of the stretch that begins here, as of a keyframe, each from 0 to 1: inside of a stretch
    /// the source goes one way.
    #[serde(skip_serializing_if = "ease_is_plain")] pub ease: [f32; 4],
}
impl Default for RemapPoint { fn default() -> Self { RemapPoint { t: Time::ZERO, src: Time::ZERO, interp: Interp::Linear, ease: EASE_DEFAULT } } }
impl RemapPoint {
    pub fn new(t: Time, src: Time) -> Self { RemapPoint { t, src, ..Default::default() } }
    pub(crate) fn ease_sound(&self) -> bool { self.ease.iter().all(|x| x.is_finite() && (0.0..=1.0).contains(x)) }
}
fn ease_is_plain(e: &[f32; 4]) -> bool { *e == EASE_DEFAULT }

/// A text or a colour of an animation that can be another one in a clip.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Slot {
    pub id: String,
    pub name: String,
    /// "text" or "color".
    pub kind: String,
    /// What the file says.
    pub value: String,
}
/// Where a connected clip hangs on a clip of the primary storyline: that clip, and the moment of its content (its local time, `Clip::local_time`) at which
/// the connected clip begins. `to` 0: none.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Connection {
    pub to: Id,
    pub at: Time,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, remote = "Self")]
pub struct Clip {
    pub id: Id,
    /// Clips sharing a non-zero link move/trim/select together.
    #[serde(skip_serializing_if = "dflt")] pub link: Id,
    pub kind: ClipKind,
    #[serde(skip_serializing_if = "dflt")] pub media: Id,
    /// Compound/Multicam: nested sequence id.
    #[serde(skip_serializing_if = "dflt")] pub sequence: Id,
    /// Comp: the composition.
    #[serde(skip_serializing_if = "dflt")] pub comp: Id,
    /// Title: characters that look different (`rich`).
    #[serde(skip_serializing_if = "dflt")] pub runs: Vec<crate::rich::TextRun>,
    /// Video or audio stream index inside the media.
    #[serde(skip_serializing_if = "dflt")] pub stream: u32,
    /// Its recording is settled: conforming leaves it.
    #[serde(skip_serializing_if = "dflt")] pub conform_lock: bool,
    /// Its picture is read otherwise than its medium says.
    #[serde(skip_serializing_if = "dflt")] pub input: crate::camera_rules::Reading,
    /// What it writes over its pictures in a render that takes the project's burn-ins; before those of the project.
    #[serde(skip_serializing_if = "dflt")] pub burn: crate::burns::Burn,
    /// Multicam: nested video track index.
    #[serde(skip_serializing_if = "dflt")] pub angle: u32,
    /// In a gapless timeline (`Sequence::gapless`): the clip of the primary storyline that it moves with (`edit::gapless`).
    #[serde(skip_serializing_if = "dflt")] pub connected: Connection,
    /// Multicam: how its own grade meets that of its angle, and whether it is set aside (kept, not seen: the angle's alone).
    #[serde(skip_serializing_if = "dflt")] pub angle_grade: AngleGrade,
    #[serde(skip_serializing_if = "dflt")] pub grade_off: bool,
    /// Takes that share this place, in order; empty = only this one. `takes[take]` is in use: its content is written when another is chosen.
    #[serde(skip_serializing_if = "dflt")] pub takes: Vec<Take>,
    #[serde(skip_serializing_if = "dflt")] pub take: u32,
    pub name: String,
    #[serde(default = "yes", skip_serializing_if = "is_true")] pub enabled: bool,
    /// Disabled: of linked clips those that were disabled together have one number, 0 when it was all of them. Enabling one enables its partners of
    /// that number and no other.
    #[serde(skip_serializing_if = "dflt")] pub off_with: Id,
    #[serde(skip_serializing_if = "dflt")] pub label: LabelColor,
    /// Flags of this clip, besides those of its media (`flags_of`).
    #[serde(skip_serializing_if = "dflt")] pub flags: Vec<LabelColor>,
    #[serde(skip_serializing_if = "dflt")] pub note: String,
    /// What an AI did to it, by whom (`by_ai`).
    #[serde(skip_serializing_if = "dflt")] pub by_ai: crate::by_ai::ByAi,
    /// What it is for: an id of `roles::BUILT_IN` or a name of one's own; "" = that of its track.
    #[serde(skip_serializing_if = "dflt")] pub role: String,
    /// Timeline placement [start, start+dur).
    pub start: Time, pub dur: Time,
    /// Smallest source time used (media time); source span = dur * speed.
    #[serde(skip_serializing_if = "dflt")] pub src_in: Time,
    #[serde(default = "one64", skip_serializing_if = "is_one64")] pub speed: f64,
    #[serde(skip_serializing_if = "dflt")] pub reverse: bool,
    /// Whole clip shows the frame at src_in.
    #[serde(skip_serializing_if = "dflt")] pub freeze: bool,
    #[serde(default = "yes", skip_serializing_if = "is_true")] pub preserve_pitch: bool,
    #[serde(skip_serializing_if = "dflt")] pub retime: RetimeMode,
    #[serde(skip_serializing_if = "dflt")] pub flow: Flow,
    /// Optional speed ramp: local time -> source time, overrides speed (sorted by t).
    #[serde(skip_serializing_if = "dflt")] pub remap: Vec<RemapPoint>,
    /// Local time of the clip head; grows when the head is trimmed so keyframes stay on content.
    #[serde(skip_serializing_if = "dflt")] pub key_origin: Time,
    // video
    #[serde(skip_serializing_if = "dflt")] pub video: ParamSet,
    #[serde(skip_serializing_if = "dflt")] pub fx: Vec<Effect>,
    #[serde(skip_serializing_if = "Option::is_none")] pub grade: Option<Arc<Grade>>,
    /// Grade versions in order. The one named like `grade` is the place of the grade in use (its content is written when another is chosen).
    #[serde(skip_serializing_if = "dflt")] pub versions: Vec<Arc<Grade>>,
    /// The shared version of its source that is in use (`MediaItem::grades`): `grade` is that, with ids of its own. "" = one of its own.
    #[serde(skip_serializing_if = "dflt")] pub shared: String,
    #[serde(skip_serializing_if = "dflt")] pub group: Id,
    /// A photo of an album that 0.4 saved: its perspective, its vignette and how large its effects are go by the frame of the album, as they did then (they go by the
    /// photo now, whatever the shape of its album is). Opening sets it where it makes a difference (`older`), so that the photo looks as it did.
    #[serde(skip_serializing_if = "dflt")] pub by_frame: bool,
    /// The way (`Outline::way`) in which that was looked for in its recording which its effects go by (the sky, who and what is there, depth, faces), when somebody had it made again.
    #[serde(skip_serializing_if = "dflt")] pub way: u32,
    /// What it has for targets (`trims`), by their names in order.
    #[serde(skip_serializing_if = "dflt")] pub trims: Vec<Arc<crate::trims::Trim>>,
    /// Title: schemas::title(); Generator: schemas::generator(generator).
    #[serde(skip_serializing_if = "dflt")] pub gen_params: ParamSet,
    #[serde(skip_serializing_if = "dflt")] pub generator: String,
    /// None = not stabilised.
    /// (Hardly any clip has one: it takes no more room than a pointer where there is none.)
    #[serde(deserialize_with = "stabilize_or_path", skip_serializing_if = "Option::is_none")] pub stabilization: Option<Box<Stabilize>>,
    // audio
    #[serde(skip_serializing_if = "dflt")] pub audio: ParamSet,
    #[serde(skip_serializing_if = "dflt")] pub afx: Vec<Effect>,
    /// 0 = all/stereo, 1 = left→both, 2 = right→both, 3 = mono mix, 4+n = single channel n→both.
    #[serde(skip_serializing_if = "dflt")] pub channel_mode: u8,
    /// Which channel of its source stands at the first place, the second …: 1 is the first one, 0 is none (the place is silent). Places behind the
    /// list have their own channel. `channel_mode` and the format of the track route the places.
    #[serde(skip_serializing_if = "dflt")] pub channel_order: Vec<u8>,
    // both
    #[serde(skip_serializing_if = "dflt")] pub fade_in: Time,
    #[serde(skip_serializing_if = "dflt")] pub fade_out: Time,
    /// `fade_in` and `fade_out` are what the clip shows of its fades; where a cut fell into one, this is the rest of it.
    #[serde(skip_serializing_if = "dflt")] pub fade_in_part: Beyond,
    #[serde(skip_serializing_if = "dflt")] pub fade_out_part: Beyond,
    /// What the clip is a part of, where that counts from its beginning or to its end: animations of titles, counters, fitted templates.
    #[serde(skip_serializing_if = "dflt")] pub life: Beyond,
    /// It may be longer than the clip where the clips beside it show the same on (`through`): a cut that fell into it.
    #[serde(skip_serializing_if = "Option::is_none")] pub head: Option<Transition>,
    /// Only plays when nothing is adjacent after this clip.
    #[serde(skip_serializing_if = "Option::is_none")] pub tail: Option<Transition>,
    /// What its keyframes do when it is trimmed or gets another speed.
    #[serde(skip_serializing_if = "dflt")] pub keys_go: KeysGo,
    /// The length that its keyframes were set for, when it has another one now.
    #[serde(skip_serializing_if = "dflt")] pub keys_from: Option<Arc<KeysFrom>>,
    /// Clip-local content time.
    #[serde(skip_serializing_if = "dflt")] pub markers: Vec<Marker>,
    /// Titles and graphics: the table or the words that their fields are filled with.
    #[serde(skip_serializing_if = "Option::is_none")] pub data: Option<Arc<crate::data_of::DataOf>>,
    /// Captions: their words and when they are said.
    #[serde(skip_serializing_if = "dflt")] pub words: Vec<crate::transcript::CaptionWord>,
    #[serde(skip_serializing_if = "Option::is_none")] pub others: Others,
    /// The HDR light of its grade in use and of its versions, by their names, beside them: versions before 8 name versions by their place
    /// (`twin`). Only while the clip is written or read; it is always empty, and the grades have it (so it takes no more room than a pointer).
    #[doc(hidden)] #[serde(rename = "hdrs", skip_serializing_if = "Option::is_none")] pub hdrs_beside: Option<Box<crate::twin::ClipLights>>,
    /// What it showed when somebody looked at it to cover who is in it (`looked`).
    #[serde(skip_serializing_if = "Option::is_none")] pub looked: Option<Arc<crate::looked::Looked>>,
    /// The version of its source that it shares, where it has covers behind that (`edit::is_cover`): versions up to 0.19.0 take them away with the next step, so that for them it is a
    /// grade of its own (`twin`). Only while the clip is written or read; it is always empty, and `shared` has it.
    #[doc(hidden)] #[serde(rename = "shares", skip_serializing_if = "Option::is_none")] pub shares_beside: Option<Box<crate::twin::Shares>>,
}
/// The HDR light of its grades stands beside them too (`twin`).
impl Serialize for Clip {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match (crate::twin::clip_out(self), crate::twin::shares_out(self)) {
            (None, None) => Clip::serialize(self, s),
            (l, of) => Clip::serialize(&Clip { hdrs_beside: l.map(Box::new), shared: if of.is_some() { String::new() } else { self.shared.clone() }, shares_beside: of.map(Box::new), ..self.clone() }, s),
        }
    }
}
impl<'de> Deserialize<'de> for Clip {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let mut c = Clip::deserialize(d)?;
        if let Some(l) = c.hdrs_beside.take() {
            crate::twin::clip_back(&mut c, *l)
        }
        if let Some(x) = c.shares_beside.take() {
            crate::twin::shares_back(&mut c, *x)
        }
        Ok(c)
    }
}
impl Default for Clip {
    fn default() -> Self {
        Clip { id: 0, link: 0, kind: ClipKind::Media, media: 0, sequence: 0, comp: 0, runs: vec![], stream: 0, conform_lock: false, input: Default::default(), burn: Default::default(), connected: Connection::default(), angle: 0, angle_grade: AngleGrade::Over, grade_off: false, takes: vec![], take: 0, name: String::new(), enabled: true, off_with: 0, label: LabelColor::None, flags: vec![], note: String::new(), by_ai: Default::default(), role: String::new(), start: Time::ZERO, dur: Time::ZERO, src_in: Time::ZERO, speed: 1.0, reverse: false, freeze: false, preserve_pitch: true, retime: RetimeMode::Nearest, flow: Flow::default(), remap: vec![], key_origin: Time::ZERO, video: ParamSet::default(), fx: vec![], grade: None, versions: vec![], shared: String::new(), group: 0, by_frame: false, way: 0, trims: vec![], gen_params: ParamSet::default(), generator: String::new(), stabilization: None, audio: ParamSet::default(), afx: vec![], channel_mode: 0, channel_order: vec![], fade_in: Time::ZERO, fade_out: Time::ZERO, fade_in_part: Beyond::default(), fade_out_part: Beyond::default(), life: Beyond::default(), head: None, tail: None, keys_go: KeysGo::Content, keys_from: None, markers: vec![], data: None, words: vec![], others: None, hdrs_beside: None, looked: None, shares_beside: None }
    }
}
/// d * |speed| rounded up (exact for rational speeds). Every source position is rounded this one way: a frame that starts exactly at
/// the position is always the frame shown, however often a clip was cut.
pub(crate) fn scale_up(d: Time, speed: f64) -> Time {
    let s = speed.abs();
    if s == 1.0 { return d }
    if let Some((n, k)) = small_ratio(s) { return Time(mul_div_ceil(d.0, n, k)) }
    let x = d.0 as f64 * s;
    let r = x.round();
    Time(if (x - r).abs() <= (x.abs() * 5e-16).max(1e-9) { r } else { x.ceil() } as i64)
}
impl Clip {
    /// The compositions that its transitions are.
    pub fn transition_comps(&self) -> impl Iterator<Item = Id> + '_ { self.head.iter().chain(&self.tail).map(|t| t.comp).filter(|i| *i != 0) }
    pub fn transition_comps_mut(&mut self) -> impl Iterator<Item = &mut Id> { self.head.iter_mut().chain(&mut self.tail).map(|t| &mut t.comp).filter(|i| **i != 0) }
    pub fn end(&self) -> Time { self.start + self.dur }
    pub fn contains(&self, t: Time) -> bool { t >= self.start && t < self.end() }
    pub fn local_time(&self, tl: Time) -> Time { tl - self.start + self.key_origin }
    /// Its own grade, as far as it is seen.
    pub fn own_grade(&self) -> Option<&Arc<Grade>> { self.grade.as_ref().filter(|_| !(self.grade_off && self.kind == ClipKind::Multicam)) }
    pub fn is_nested(&self) -> bool { matches!(self.kind, ClipKind::Compound | ClipKind::Multicam) }
    pub fn has_source(&self) -> bool { matches!(self.kind, ClipKind::Media | ClipKind::Compound | ClipKind::Multicam) }
    /// Media time consumed by this clip.
    pub fn source_span(&self) -> Time { let (a, b) = self.source_range(); b - a }
    /// Where the fade-in begins, and how long all of it is.
    pub fn fade_in_run(&self) -> (Time, Time) { let x = self.fade_in_part; (self.start - x.before, x.before + self.fade_in + x.after) }
    /// Where the fade-out ends, and how long all of it is.
    pub fn fade_out_run(&self) -> (Time, Time) { let x = self.fade_out_part; (self.end() + x.after, x.before + self.fade_out + x.after) }
    /// Where that begins that it is a part of, and how long all of it is; where no cut fell into it, its own.
    pub fn life_run(&self) -> (Time, Time) { let x = self.life; (self.start - x.before, x.before + self.dur + x.after) }
    /// A whole fade of that length. Of the other one, where a cut fell into it, as much is shown as there is room for now.
    pub fn set_fade_in(&mut self, t: Time) { (self.fade_in, self.fade_in_part) = (t, Beyond::default()); self.rest_of_fade_out() }
    pub fn set_fade_out(&mut self, t: Time) { (self.fade_out, self.fade_out_part) = (t, Beyond::default()); self.rest_of_fade_in() }
    /// Media time [lo, hi) this clip uses; lo = hi when frozen.
    pub fn source_range(&self) -> (Time, Time) {
        if self.freeze { return (self.src_in, self.src_in) }
        if self.remap.len() < 2 || self.dur.0 <= 0 { return (self.src_in, self.src_in + scale_up(self.dur, self.speed)) }
        let (a, b) = (self.key_origin, self.key_origin + self.dur);
        let inner = self.remap.iter().map(|p| p.t).filter(|t| *t > a && *t < b).flat_map(|t| [t - Time(1), t]);
        let used = || [a, b - Time(1)].into_iter().chain(inner.clone()).map(|t| self.remap_at(t));
        (used().min().unwrap_or_default(), used().max().unwrap_or_default() + Time(1))
    }
    /// Timeline time -> media time. Exact on frame boundaries for rational speeds. Reverse: the first timeline instant shows the
    /// last source instant (one flick before src_in + span) so that frame lookup lands on the last used source frame.
    pub fn source_time(&self, tl: Time) -> Time {
        if self.freeze { return self.src_in }
        if self.remap.len() > 1 { return self.remap_at(self.local_time(tl)) }
        if self.reverse { self.src_in + scale_up(self.end() - tl, self.speed) - Time(1) } else { self.src_in + scale_up(tl - self.start, self.speed) }
    }
    fn remap_at(&self, t: Time) -> Time {
        let r = &self.remap;
        if t < r[0].t { return r[0].src + (t - r[0].t) }
        let i = r.partition_point(|p| p.t <= t);
        if i == r.len() { let l = r[i - 1]; return l.src + (t - l.t) }
        let (a, b) = (r[i - 1], r[i]);
        if a.interp == Interp::Hold { return a.src }
        let d = (b.t - a.t).0.max(1);
        let off = if a.interp == Interp::Linear { mul_div_ceil((t - a.t).0, (b.src - a.src).0, d) } else {
            ((b.src - a.src).0 as f64 * crate::curves::eased(a.ease, (t - a.t).0 as f64 / d as f64)).round() as i64
        };
        // backwards: the instant just before, as for reversed clips, so that no frame shows twice
        if b.src < a.src { (a.src + Time(off - 1)).max(b.src) } else { a.src + Time(off) }
    }
    /// When a moment of the media is passed, forwards or backwards: times of the timeline from which on the other side of it is shown.
    pub fn moments(&self, src: Time) -> Vec<Time> {
        if self.freeze || self.dur.0 <= 0 { return vec![] }
        let (from, to) = (self.start, self.end());
        // stretches in which the media goes one way
        let mut at: Vec<Time> = if self.remap.len() > 1 { self.remap.iter().map(|p| p.t - self.key_origin + self.start).filter(|t| *t > from && *t < to).collect() } else { vec![] };
        at.push(to);
        let before = |t: Time| self.source_time(t) < src;
        let (mut out, mut a) = (vec![], from);
        for b in at {
            // the first time in it at which it is on the other side
            let (mut lo, mut hi, side) = (a, b - Time(1), before(a));
            if before(hi) != side {
                while hi.0 - lo.0 > 1 {
                    let m = Time(lo.0 + (hi.0 - lo.0) / 2);
                    if before(m) == side { lo = m } else { hi = m }
                }
                out.push(hi);
            }
            if b < to && before(b) != before(b - Time(1)) { out.push(b) }
            a = b;
        }
        out
    }
    /// Signed instantaneous speed.
    pub fn speed_at(&self, tl: Time) -> f64 {
        if self.freeze { return 0.0 }
        if self.remap.len() > 1 { let d = Time(FLICKS / 100); return (self.source_time(tl + d) - self.source_time(tl)).0 as f64 / d.0 as f64 }
        if self.reverse { -self.speed.abs() } else { self.speed.abs() }
    }
}
pub type ClipRef = Arc<Clip>;
/// Where keyframes of a clip are when it gets another length: on what they were set on, as far from its edges as they were, or on the same part of it.
/// None is lost: those that lie beyond the clip come back with it.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum KeysGo { #[default] Content, Edges, Stretch }
/// Where keyframes that go by the length of their clip were set, while it has another length: they come back exactly. One that is not among them was set, or moved
/// by hand, since then.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeysFrom {
    /// The length that they were set for, and the one that they go by now; with another one, all of this means nothing.
    pub base: Time,
    pub len: Time,
    /// They are on parts of the clip now, not as far from its edges as they were.
    pub shared: bool,
    pub go: KeysGo,
    /// In order: where one is now and where it was set, behind the head, and whether it goes with the tail.
    pub keys: Vec<(Time, Time, bool)>,
}

#[cfg(debug_assertions)]
thread_local! { static SEARCHED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) } }
/// How many clips this thread has looked at in searches for a clip by its id, or for what an edit changed; counted in debug builds only, for tests of cost.
#[cfg(debug_assertions)]
pub fn searched() -> u64 { SEARCHED.with(|n| n.get()) }
/// What two lists of clips do not begin or end with in common (the same objects), and how many they begin with: whoever asks what an edit changed
/// goes through these and leaves the thousands of others alone.
pub fn clips_apart<'a>(old: &'a [ClipRef], new: &'a [ClipRef]) -> (usize, &'a [ClipRef], &'a [ClipRef]) {
    let same = |x: &(&ClipRef, &ClipRef)| Arc::ptr_eq(x.0, x.1);
    let from = old.iter().zip(new).take_while(same).count();
    let (old, new) = (&old[from..], &new[from..]);
    let n = old.iter().rev().zip(new.iter().rev()).take_while(same).count();
    let (old, new) = (&old[..old.len() - n], &new[..new.len() - n]);
    #[cfg(debug_assertions)]
    SEARCHED.with(|n| n.set(n.get() + (old.len() + new.len()) as u64));
    (from, old, new)
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum TrackKind { #[default] Video, Audio, Subtitle }
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
    pub id: Id, pub kind: TrackKind, pub name: String,
    #[serde(skip_serializing_if = "dflt")] pub label: LabelColor,
    #[serde(skip_serializing_if = "dflt")] pub locked: bool,
    /// Its clips stay where they are: nothing is put on it, moved, trimmed or taken away; grades, effects and levels are changed as ever.
    #[serde(skip_serializing_if = "dflt")] pub position_lock: bool,
    /// Audio: muted. Video: hidden.
    #[serde(skip_serializing_if = "dflt")] pub muted: bool,
    #[serde(skip_serializing_if = "dflt")] pub solo: bool,
    #[serde(skip_serializing_if = "is_true")] pub sync_lock: bool,
    #[serde(skip_serializing_if = "is_true")] pub target: bool,
    /// Paste, marks and navigation look at this track.
    #[serde(skip_serializing_if = "is_true")] pub auto_select: bool,
    /// The track of a source that lands here: 1 = its first (V1, A1), 2 = its second …, 0 = none. As soon as one track of a kind has a source, tracks
    /// of a source that are nobody's are not placed (`edit::set_destination`).
    #[serde(skip_serializing_if = "dflt")] pub source: u32,
    /// UI height, 0 = default.
    #[serde(skip_serializing_if = "dflt")] pub height: f32,
    /// schemas::track_audio(): volume, pan, eq, dynamics.
    #[serde(skip_serializing_if = "dflt")] pub audio: ParamSet,
    #[serde(skip_serializing_if = "dflt")] pub afx: Vec<Effect>,
    /// Video: effects of what the track shows, by itself. Their keyframes are in the time of the timeline.
    #[serde(skip_serializing_if = "dflt")] pub fx: Vec<Effect>,
    /// Audio: bus, sends, group, channel format.
    #[serde(skip_serializing_if = "dflt")] pub feed: crate::mixing::Feed,
    /// The folder it is in (`Sequence::folders`), 0 = none.
    #[serde(skip_serializing_if = "dflt")] pub folder: Id,
    /// Subtitle tracks: schemas::title().
    #[serde(skip_serializing_if = "dflt")] pub style: ParamSet,
    /// Subtitle tracks: language, BCP 47 ("" = not stated).
    #[serde(skip_serializing_if = "dflt")] pub language: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub others: Others,
    /// What an AI did to the whole track, by whom (`by_ai`).
    #[serde(skip_serializing_if = "dflt")] pub by_ai: crate::by_ai::ByAi,
    /// Sorted by start, never overlapping.
    pub clips: Vec<ClipRef>,
}
impl Default for Track { fn default() -> Self { Track { id: 0, kind: TrackKind::Video, name: String::new(), label: LabelColor::None, locked: false, position_lock: false, muted: false, solo: false, sync_lock: true, target: true, auto_select: true, source: 0, height: 0.0, audio: ParamSet::default(), afx: vec![], fx: vec![], style: ParamSet::default(), language: String::new(), feed: Default::default(), folder: 0, others: None, by_ai: Default::default(), clips: vec![] } } }
impl Track {
    /// First index whose clip ends after t.
    pub fn lower_bound(&self, t: Time) -> usize { self.clips.partition_point(|c| c.end() <= t) }
    pub fn at(&self, t: Time) -> Option<(usize, &ClipRef)> { let i = self.lower_bound(t); self.clips.get(i).filter(|c| c.start <= t).map(|c| (i, c)) }
    pub fn end(&self) -> Time { self.clips.last().map(|c| c.end()).unwrap_or_default() }
    pub fn index_of(&self, clip: Id) -> Option<usize> {
        let i = self.clips.iter().position(|c| c.id == clip);
        #[cfg(debug_assertions)]
        SEARCHED.with(|n| n.set(n.get() + i.map_or(self.clips.len(), |i| i + 1) as u64));
        i
    }
    /// The clip directly touching clips[i] on the left / right.
    pub fn adjacent_prev(&self, i: usize) -> Option<&ClipRef> { i.checked_sub(1).and_then(|p| self.clips.get(p)).filter(|p| p.end() == self.clips[i].start) }
    pub fn adjacent_next(&self, i: usize) -> Option<&ClipRef> { self.clips.get(i + 1).filter(|n| n.start == self.clips[i].end()) }
}
pub type TrackRef = Arc<Track>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, remote = "Self")]
pub struct Sequence {
    pub id: Id, pub name: String, pub rate: FrameRate, pub width: u32, pub height: u32, pub sample_rate: u32,
    #[serde(skip_serializing_if = "dflt")] pub start_tc: Time,
    #[serde(skip_serializing_if = "dflt")] pub drop_frame: bool,
    #[serde(skip_serializing_if = "dflt")] pub bin: Id,
    #[serde(skip_serializing_if = "dflt")] pub multicam: bool,
    /// The first video track is a primary storyline without gaps, and clips of the other tracks move with the clip of it that they are connected to
    /// (`edit::gapless`).
    #[serde(skip_serializing_if = "dflt")] pub gapless: bool,
    /// Multicam: what its clips sound like when their angle changes, and the angle that is heard all the time.
    #[serde(skip_serializing_if = "dflt")] pub angle_sound: AngleSound,
    #[serde(skip_serializing_if = "dflt")] pub sound_angle: u32,
    /// Nobody chose rate and size: the first footage that is placed decides them (G-96).
    #[serde(skip_serializing_if = "dflt")] pub auto: bool,
    /// Disabled: left out of searches and of Render all.
    #[serde(skip_serializing_if = "dflt")] pub off: bool,
    /// Placed on another timeline it is not one clip: it is taken apart into its clips.
    #[serde(skip_serializing_if = "dflt")] pub decompose: bool,
    /// Its clips are photographs, each a picture of its own size.
    #[serde(skip_serializing_if = "dflt")] pub album: bool,
    /// Its picture is everything around (equirectangular).
    #[serde(skip_serializing_if = "dflt")] pub sphere: bool,
    /// Both eyes are seen: what is made of it has two pictures.
    #[serde(skip_serializing_if = "dflt")] pub stereo: bool,
    /// Of a picture of everything around: the half in front (VR180), 180 degrees across and from top to bottom, as wide as high.
    #[serde(skip_serializing_if = "dflt")] pub vr180: bool,
    /// video[0] is the bottom track.
    pub video: Vec<TrackRef>, pub audio: Vec<TrackRef>,
    #[serde(skip_serializing_if = "dflt")] pub subs: Vec<TrackRef>,
    #[serde(skip_serializing_if = "dflt")] pub markers: Vec<Marker>,
    #[serde(skip_serializing_if = "dflt")] pub comments: Vec<Comment>,
    #[serde(skip_serializing_if = "dflt")] pub mark_in: Option<Time>,
    #[serde(skip_serializing_if = "dflt")] pub mark_out: Option<Time>,
    /// Marks of its sound, where they are not those of the picture.
    #[serde(skip_serializing_if = "dflt")] pub sound_in: Option<Time>,
    #[serde(skip_serializing_if = "dflt")] pub sound_out: Option<Time>,
    /// Timeline grade, applied to the final composite (display referred).
    #[serde(skip_serializing_if = "Option::is_none")] pub grade: Option<Arc<Grade>>,
    /// Effects of the whole picture, in the time of the timeline; the timeline grade comes after them.
    #[serde(skip_serializing_if = "dflt")] pub fx: Vec<Effect>,
    /// schemas::output_sizing(): where the finished picture lies in the frame, and what of the frame is blank. Keys in the time of the timeline.
    #[serde(skip_serializing_if = "dflt")] pub sizing: ParamSet,
    /// Master bus: schemas::track_audio().
    #[serde(skip_serializing_if = "dflt")] pub master: ParamSet,
    #[serde(skip_serializing_if = "dflt")] pub master_fx: Vec<Effect>,
    /// The main output is silent, in playback and in renders.
    #[serde(skip_serializing_if = "dflt")] pub master_muted: bool,
    /// What its main output is: mono, stereo, 5.1 or 7.1.
    #[serde(skip_serializing_if = "dflt")] pub main_format: crate::mixing::ChannelFormat,
    /// Automation of tracks goes with the clips under it when they are moved.
    #[serde(skip_serializing_if = "dflt")] pub automation_follows: bool,
    /// Lines to lay things on, in every viewer that shows them.
    #[serde(skip_serializing_if = "dflt")] pub guides: Vec<crate::drawn::Guide>,
    /// Ripples leave its markers where they are.
    #[serde(skip_serializing_if = "dflt")] pub markers_stay: bool,
    /// The clips of all of its tracks stay where they are (`Track::position_lock`).
    #[serde(skip_serializing_if = "dflt")] pub position_lock: bool,
    /// Submixes and effect returns, in the order in which they stand in the mixer.
    #[serde(skip_serializing_if = "dflt")] pub buses: Vec<crate::mixing::BusRef>,
    #[serde(skip_serializing_if = "dflt")] pub vcas: Vec<crate::mixing::Vca>,
    /// Strips whose controls move together.
    #[serde(skip_serializing_if = "dflt")] pub linked: Vec<crate::linked::Linked>,
    #[serde(skip_serializing_if = "dflt")] pub folders: Vec<crate::mixing::Folder>,
    /// What the prompter shows while voice is recorded: lines, each may begin with its time, "[00:00:05:00] text".
    #[serde(skip_serializing_if = "dflt")] pub script: String,
    /// What is to be known of it; a new one begins with those of the project.
    #[serde(skip_serializing_if = "dflt")] pub notes: String,
    /// How pictures of another shape are scaled where their clips do not say it: index of `fit` in `schemas::clip_video`.
    #[serde(skip_serializing_if = "dflt")] pub scaling: u8,
    /// Its pixels are not square where it is stored: `width` is as it is seen.
    #[serde(skip_serializing_if = "Option::is_none")] pub pixels: Option<crate::pixels::Pixels>,
    /// Colour space that it is shown and written in, "" = the project's, and the display peak, None = the project's (`Project::color_of`).
    #[serde(skip_serializing_if = "dflt")] pub output: String,
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "not_empty")] pub peak_nits: Option<f32>,
    /// The target that it is seen and written for, "" = none; and what it has for targets itself.
    #[serde(skip_serializing_if = "dflt")] pub target: String,
    #[serde(skip_serializing_if = "dflt")] pub trims: Vec<Arc<crate::trims::Trim>>,
    /// Loudness (LUFS) and true peak (dBTP) that its meters aim at, None = the project's.
    #[serde(skip_serializing_if = "Option::is_none")] pub loudness: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")] pub true_peak: Option<f32>,
    /// What an AI did to all of it, by whom (`by_ai`).
    #[serde(skip_serializing_if = "dflt")] pub by_ai: crate::by_ai::ByAi,
    /// The project of another program that it was exported from.
    #[serde(skip_serializing_if = "Option::is_none")] pub came: crate::came::CameRef,
    /// Metadata of Dolby Vision for the master of it, as they came and as they go out.
    #[serde(skip_serializing_if = "Option::is_none")] pub dolby: crate::came::CarriedRef,
    #[serde(skip_serializing_if = "Option::is_none")] pub others: Others,
    /// What hands did to the places of its things, and how much time was opened (`went`). In files only.
    #[doc(hidden)] #[serde(rename = "rel", skip_serializing_if = "crate::went::Went::unsaid")] pub went: crate::went::Went,
}
impl Serialize for Sequence {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match crate::went::for_file(self) {
            None => Sequence::serialize(self, s),
            Some(went) => Sequence::serialize(&Sequence { went, ..self.clone() }, s),
        }
    }
}
impl<'de> Deserialize<'de> for Sequence {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let mut s = Sequence::deserialize(d)?;
        crate::went::from_file(&mut s);
        Ok(s)
    }
}
/// Timelines inside timelines, counted from the one that is played.
pub const MAX_NESTING: usize = 9;
impl Default for Sequence { fn default() -> Self { Sequence { id: 0, name: "Timeline 1".into(), rate: FrameRate::default(), width: 3840, height: 2160, sample_rate: 48000, start_tc: Time::ZERO, drop_frame: false, bin: 0, gapless: false, multicam: false, angle_sound: AngleSound::Locked, sound_angle: 0, auto: false, off: false, decompose: false, album: false, sphere: false, stereo: false, vr180: false, video: vec![], audio: vec![], subs: vec![], markers: vec![], comments: vec![], mark_in: None, mark_out: None, sound_in: None, sound_out: None, grade: None, fx: vec![], sizing: ParamSet::default(), master: ParamSet::default(), master_fx: vec![], master_muted: false, main_format: Default::default(), automation_follows: false, guides: vec![], markers_stay: false, position_lock: false, buses: vec![], vcas: vec![], linked: vec![], folders: vec![], script: String::new(), notes: String::new(), scaling: 0, pixels: None, output: String::new(), peak_nits: None, target: String::new(), trims: vec![], loudness: None, true_peak: None, by_ai: Default::default(), came: None, dolby: None, others: None, went: Default::default() } } }
/// Frames of what is so long (`Sequence::frame_count`).
pub(crate) fn frames_of(rate: FrameRate, d: Time) -> i64 { if d.0 <= 0 { 0 } else { rate.to_frame(d - Time(1)) + 1 } }
impl Sequence {
    /// Effects of the picture that are no clip's: of its tracks, and of all of it.
    pub fn picture_fx(&self) -> impl Iterator<Item = &Effect> { self.video.iter().flat_map(|t| &t.fx).chain(&self.fx) }
    pub fn picture_fx_mut(&mut self) -> impl Iterator<Item = &mut Effect> { self.video.iter_mut().filter(|t| !t.fx.is_empty()).flat_map(|t| Arc::make_mut(t).fx.iter_mut()).chain(&mut self.fx) }
    /// A link of pictures or sound: captions with it are linked to a clip. (Captions alone are linked as translations of one another.)
    pub fn links_clips(&self, link: Id) -> bool { link != 0 && self.video.iter().chain(&self.audio).flat_map(|t| &t.clips).any(|c| c.link == link) }
    pub fn tracks(&self) -> impl Iterator<Item = &TrackRef> { self.video.iter().chain(&self.audio).chain(&self.subs) }
    pub fn tracks_mut(&mut self) -> impl Iterator<Item = &mut TrackRef> { self.video.iter_mut().chain(&mut self.audio).chain(&mut self.subs) }
    pub fn duration(&self) -> Time { self.tracks().map(|t| t.end()).max().unwrap_or_default() }
    /// Clips of the track stay where they are: nothing is put on it, moved, trimmed or taken away.
    pub fn holds(&self, t: &Track) -> bool { self.position_lock || t.position_lock }
    /// What no edit of places reaches: locked, or its clips stay where they are.
    pub fn fixed(&self, t: &Track) -> bool { t.locked || self.holds(t) }
    /// The frame as it is stored: with its own pixels.
    pub fn stored(&self) -> (u32, u32) { (self.pixels.map_or(self.width, |p| p.columns), self.height) }
    /// Width of a pixel over its height.
    pub fn pixel_aspect(&self) -> (u32, u32) { self.pixels.map_or((1, 1), |p| (p.num, p.den)) }
    /// How the picture of a clip is scaled into it: what the clip says, else what is usual here.
    pub fn scaling_of(&self, c: &Clip, lt: Time) -> i32 {
        let s = crate::schemas::clip_video();
        if c.video.find("fit").is_none() || c.video.is_off("fit") { self.scaling as i32 } else { c.video.i(s, crate::schemas::cv::FIT, lt) }
    }
    /// It says itself what it got from here (where it goes, something else may be usual).
    pub fn spell_out(&self, c: &mut Clip) {
        if self.scaling != 0 && (c.video.find("fit").is_none() || c.video.is_off("fit")) {
            c.video.reset("fit");
            let _ = c.video.set_f(crate::schemas::clip_video(), "fit", self.scaling as f32);
        }
    }
    pub fn frame_count(&self) -> i64 { frames_of(self.rate, self.duration()) }
    pub fn list(&self, k: TrackKind) -> &Vec<TrackRef> { match k { TrackKind::Video => &self.video, TrackKind::Audio => &self.audio, TrackKind::Subtitle => &self.subs } }
    pub fn list_mut(&mut self, k: TrackKind) -> &mut Vec<TrackRef> { match k { TrackKind::Video => &mut self.video, TrackKind::Audio => &mut self.audio, TrackKind::Subtitle => &mut self.subs } }
    pub fn track(&self, id: Id) -> Option<&TrackRef> { self.tracks().find(|t| t.id == id) }
    pub fn track_mut(&mut self, id: Id) -> Option<&mut Track> { self.tracks_mut().find(|t| t.id == id).map(Arc::make_mut) }
    /// (track, index in track, clip)
    pub fn find(&self, clip: Id) -> Option<(&TrackRef, usize, &ClipRef)> {
        // where this thread found it last, if it is there: what is selected and shown is asked for many times in every frame
        type Seen = std::cell::Cell<(Id, usize, usize)>;
        // and where it found the last ones that it searched for: whoever asks for thousands goes along their tracks, and the next one is the next one
        type Last = std::cell::Cell<(usize, usize)>;
        thread_local! {
            static SEEN: [Seen; 16] = const { [const { Seen::new((0, 0, 0)) }; 16] };
            static LAST: [Last; 4] = const { [const { Last::new((usize::MAX, 0)) }; 4] };
        }
        let nth = |k: usize| {
            let (v, a) = (self.video.len(), self.audio.len());
            if k < v { self.video.get(k) } else if k < v + a { self.audio.get(k - v) } else { self.subs.get(k - v - a) }
        };
        let at = |k: usize, i: usize| nth(k).and_then(|t| Some((t, i, t.clips.get(i)?))).filter(|x| x.2.id == clip);
        SEEN.with(|seen| {
            let slot = &seen[(clip % 16) as usize];
            let (id, k, i) = slot.get();
            if id == clip
                && let Some(x) = at(k, i)
            {
                return Some(x);
            }
            LAST.with(|last| {
                for l in last {
                    let (k, i) = (l.get().0, l.get().1 + 1);
                    if let Some(x) = at(k, i) {
                        l.set((k, i));
                        slot.set((clip, k, i));
                        return Some(x);
                    }
                }
                let (k, t, i) = self.tracks().enumerate().find_map(|(k, t)| Some((k, t, t.index_of(clip)?)))?;
                slot.set((clip, k, i));
                (1..last.len()).rev().for_each(|j| last[j].set(last[j - 1].get()));
                last[0].set((k, i));
                Some((t, i, &t.clips[i]))
            })
        })
    }
    pub fn clip(&self, id: Id) -> Option<&ClipRef> { self.find(id).map(|f| f.2) }
    pub fn clip_mut(&mut self, id: Id) -> Option<&mut Clip> {
        let (tid, i) = self.find(id).map(|f| (f.0.id, f.1))?;
        let t = self.track_mut(tid)?;
        let i = if t.clips.get(i).is_some_and(|c| c.id == id) { i } else { t.index_of(id)? };
        Some(Arc::make_mut(&mut t.clips[i]))
    }
    /// "V1", "A2", "S1" labels; index within kind + 1.
    pub fn track_label(&self, id: Id) -> String {
        for (p, l) in [("V", &self.video), ("A", &self.audio), ("S", &self.subs)] { if let Some(i) = l.iter().position(|t| t.id == id) { return format!("{p}{}", i + 1) } }
        String::new()
    }
}
pub type SequenceRef = Arc<Sequence>;

// ------------------------------------------------------------------ project
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColorSettings {
    /// Node working space id.
    pub working: String,
    /// Timeline/output space id.
    pub output: String,
    /// Display peak for the DRT (HDR: 1000/4000).
    pub peak_nits: f32,
    /// SDR white in HDR output, nits.
    pub paper_white: f32,
    /// "pounce2" | "pounce" | "filmic" | "aces" | "aces2" | "hue" | "ocio" (a view of `ocio`) | "none"
    pub drt: String,
    /// Of the rendering, against that of its look (1).
    #[serde(skip_serializing_if = "is_one32")]
    pub contrast: f32,
    pub defaults: ColorPipeline,
    /// Colours of the output stay in this gamut: "" (all of it) | "p3" | "rec709".
    #[serde(skip_serializing_if = "dflt")] pub gamut_limit: String,
    /// The white that pictures have in the output: "" (its own) | "d60" | "dci".
    #[serde(skip_serializing_if = "dflt")] pub white: String,
    /// The light of cameras is compressed into AP1 (ACES 1.3) before anything else.
    #[serde(skip_serializing_if = "dflt")] pub gamut_compress: bool,
    /// SDR in HDR: "" (as it is, its white at `paper_white`) | "expand".
    #[serde(skip_serializing_if = "dflt")] pub sdr_to_hdr: String,
    /// HDR in SDR: "" (rendered as light) | "bt2408".
    #[serde(skip_serializing_if = "dflt")] pub hdr_to_sdr: String,
    /// An OpenColorIO configuration (a path; "" = none), and the view of a display that is the rendering of the project where `drt` is "ocio".
    #[serde(skip_serializing_if = "dflt")] pub ocio: String,
    #[serde(skip_serializing_if = "dflt")] pub ocio_display: String,
    #[serde(skip_serializing_if = "dflt")] pub ocio_view: String,
    /// Looks in place of those of the view ("" = its own).
    #[serde(skip_serializing_if = "dflt")] pub ocio_looks: String,
    /// LUTs between the picture and what shows it (a path or "builtin:<id>"; "" = none): the viewers, the clean feed, the scopes, the output of a video card. Never in a render.
    #[serde(skip_serializing_if = "dflt")] pub viewer_lut: String,
    #[serde(skip_serializing_if = "dflt")] pub feed_lut: String,
    #[serde(skip_serializing_if = "dflt")] pub scopes_lut: String,
    #[serde(skip_serializing_if = "dflt")] pub output_lut: String,
    /// Broadcast safe: "" (off) | "nominal" | "preferred" (`pn_color::legal::RANGES`): what lies outside of it is brought inside at the output.
    #[serde(skip_serializing_if = "dflt")] pub broadcast_safe: String,
    /// The viewers stripe what the limit brings inside.
    #[serde(skip_serializing_if = "dflt")] pub broadcast_show: bool,
}
impl ColorSettings {
    /// What a new project begins with. (`default` is what a file means that does not say it: every film keeps the rendering it was made with.)
    pub fn for_new() -> ColorSettings { ColorSettings { drt: crate::colour_ids::NEW.into(), ..Default::default() } }
    /// What `color_manage` and the Inspector call them.
    pub const MONITORS: [&'static str; 4] = ["viewer", "feed", "scopes", "output"];
    /// What pictures are made of: without what monitors show.
    pub fn rendered(&self) -> ColorSettings { ColorSettings { viewer_lut: String::new(), feed_lut: String::new(), scopes_lut: String::new(), output_lut: String::new(), ..self.clone() } }
    pub fn monitor_lut(&self, surface: &str) -> Option<&String> { match surface { "viewer" => Some(&self.viewer_lut), "feed" => Some(&self.feed_lut), "scopes" => Some(&self.scopes_lut), "output" => Some(&self.output_lut), _ => None } }
    pub fn monitor_lut_mut(&mut self, surface: &str) -> Option<&mut String> { match surface { "viewer" => Some(&mut self.viewer_lut), "feed" => Some(&mut self.feed_lut), "scopes" => Some(&mut self.scopes_lut), "output" => Some(&mut self.output_lut), _ => None } }
}
impl Default for ColorSettings { fn default() -> Self { ColorSettings { working: "davinci-intermediate".into(), output: "rec709-g24".into(), peak_nits: 100.0, paper_white: 203.0, drt: "pounce".into(), contrast: 1.0, defaults: ColorPipeline { mode: PipelineMode::Managed, ..Default::default() }, gamut_limit: String::new(), white: String::new(), gamut_compress: false, sdr_to_hdr: String::new(), hdr_to_sdr: String::new(), ocio: String::new(), ocio_display: String::new(), ocio_view: String::new(), ocio_looks: String::new(), viewer_lut: String::new(), feed_lut: String::new(), scopes_lut: String::new(), output_lut: String::new(), broadcast_safe: String::new(), broadcast_show: false } } }
/// `matches`: color-space id, or "model:<camera model>" (case-insensitive substring).
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CameraRule { #[serde(rename = "match")] pub matches: String, pub pipeline: ColorPipeline }

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState { #[default] Queued, Running, Done, Failed, Cancelled }
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RenderJob {
    pub id: Id,
    /// Given by the user; "" = the file name.
    #[serde(skip_serializing_if = "dflt")] pub name: String,
    /// Timeline to render, 0 = the active one.
    #[serde(skip_serializing_if = "dflt")] pub sequence: Id,
    /// Preset the settings started from ("" = none); reset returns to it.
    #[serde(skip_serializing_if = "dflt")] pub preset: String,
    /// The file that had this job's name already when it was given a number.
    #[serde(skip_serializing_if = "dflt")] pub renamed: String,
    /// schemas::job(): file, video, colour, audio, burn-in.
    #[serde(skip_serializing_if = "dflt")] pub params: ParamSet,
    /// Skipped by Render all.
    #[serde(skip_serializing_if = "dflt")] pub held: bool,
    /// The range in timeline time (`queue`). None in the draft: what the `range` parameter and the marks say.
    #[serde(skip_serializing_if = "dflt")] pub mark_in: Option<Time>,
    #[serde(skip_serializing_if = "dflt")] pub mark_out: Option<Time>,
    /// A job of photos: `sequence` is their album, the folder is the `location` of `params`, `preset` a preset of photos.
    #[serde(skip_serializing_if = "Option::is_none")] pub photos: Option<PhotoJob>,
    /// What an AI chose of the settings of the job that change its film (`by_ai::of_job`): its movies say it with what was done to the timeline.
    #[serde(skip_serializing_if = "dflt")] pub by_ai: crate::by_ai::ByAi,
}
/// What a job of photos writes, by the names of `photo op=export`.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PhotoJob {
    /// Photos of the album that are meant; none: every one of it that is not rejected.
    #[serde(skip_serializing_if = "dflt")] pub clips: Vec<Id>,
    /// "" = jpeg.
    #[serde(skip_serializing_if = "dflt")] pub format: String,
    /// No larger than this: long, short, width, height, percent, megapixels.
    #[serde(skip_serializing_if = "dflt")] pub within: BTreeMap<String, f64>,
    #[serde(skip_serializing_if = "Option::is_none")] pub quality: Option<f64>,
    /// "" = that of the project.
    #[serde(skip_serializing_if = "dflt")] pub space: String,
    /// off | screen | paper, and how much (0..100).
    #[serde(skip_serializing_if = "dflt")] pub sharpen: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub sharpness: Option<f64>,
    /// all | camera | none ("" = all); where it was taken; who made it, and whose it is.
    #[serde(skip_serializing_if = "dflt")] pub metadata: String,
    #[serde(skip_serializing_if = "dflt")] pub location: bool,
    #[serde(skip_serializing_if = "dflt")] pub artist: String,
    #[serde(skip_serializing_if = "dflt")] pub copyright: String,
    /// A text, or the path of a picture, as on renders.
    #[serde(skip_serializing_if = "dflt")] pub watermark: String,
    #[serde(skip_serializing_if = "dflt")] pub watermark_position: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub watermark_size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")] pub watermark_opacity: Option<f64>,
    /// A border around the photo (`photo::border`): its kind, the shape of the whole, and what is written on it.
    #[serde(skip_serializing_if = "dflt")] pub border: String,
    #[serde(skip_serializing_if = "dflt")] pub border_shape: String,
    #[serde(skip_serializing_if = "dflt")] pub border_words: String,
    /// Names of the files ({name}_{n}); "" = that of the photo.
    #[serde(skip_serializing_if = "dflt")] pub name: String,
    /// Light above white in a gain map (None = yes).
    #[serde(skip_serializing_if = "Option::is_none")] pub hdr: Option<bool>,
    /// What was made of these photos is replaced, and nothing else; files that are there are replaced.
    #[serde(skip_serializing_if = "dflt")] pub again: bool,
    #[serde(skip_serializing_if = "dflt")] pub overwrite: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    pub format: String, pub version: u32, pub minor: u32, pub uuid: String,
    pub name: String,
    #[serde(skip)] pub path: String,
    /// What a newer version wrote into the file.
    #[serde(skip)] pub foreign: Arc<crate::foreign::Foreign>,
    /// The name of the key that its file is written with.
    #[serde(skip)] pub sealed: Option<Arc<str>>,
    pub next_id: Id,
    /// While it is edited: where its numbers come from, when that is not the next one (`Document`). Empty in every state that is seen.
    #[serde(skip)] pub lane: crate::origins::Lane,
    /// Who gave the numbers below it.
    #[serde(skip_serializing_if = "crate::origins::Origins::is_empty")] pub origins: crate::origins::Origins,
    pub default_rate: FrameRate, pub default_w: u32, pub default_h: u32,
    /// Rate and size were chosen: the first footage does not decide them.
    #[serde(skip_serializing_if = "dflt")] pub default_chosen: bool,
    /// Audio rate of new timelines, Hz.
    #[serde(skip_serializing_if = "is_48k")] pub default_sample_rate: u32,
    /// How new timelines scale pictures of another shape (`Sequence::scaling`).
    #[serde(skip_serializing_if = "dflt")] pub default_scaling: u8,
    /// New timelines have such pixels (`default_w` is as it is seen).
    #[serde(skip_serializing_if = "Option::is_none")] pub default_pixels: Option<crate::pixels::Pixels>,
    #[serde(skip_serializing_if = "dflt")] pub notes: String,
    pub color: ColorSettings,
    #[serde(skip_serializing_if = "dflt")] pub camera_rules: Vec<CameraRule>,
    pub media: crate::shared::Shared<BTreeMap<Id, Arc<MediaItem>>>,
    /// Timelines that are not open when a file is opened are read when they are first used (`timelines`).
    pub sequences: crate::timelines::Timelines,
    #[serde(skip_serializing_if = "dflt")] pub comps: BTreeMap<Id, crate::comp::CompRef>,
    #[serde(skip_serializing_if = "dflt")] pub bins: Vec<Bin>,
    /// Fields of media of one's own: what they are called and what stands in them (`MediaItem::fields`).
    #[serde(skip_serializing_if = "dflt")] pub media_fields: Vec<crate::drawn::FieldDef>,
    pub active_sequence: Id,
    #[serde(skip_serializing_if = "dflt")] pub stills: Vec<Still>,
    #[serde(skip_serializing_if = "dflt")] pub groups: Vec<GradeGroup>,
    #[serde(skip_serializing_if = "dflt")] pub queue: Vec<RenderJob>,
    /// The next job before it is queued (id 0, always there).
    #[serde(skip_serializing_if = "dflt")] pub draft: RenderJob,
    #[serde(skip_serializing_if = "dflt")] pub lut_dirs: Vec<String>,
    /// Words that stand for something in names and burn-ins ("{client}").
    #[serde(skip_serializing_if = "dflt")] pub vars: BTreeMap<String, String>,
    /// How camera RAW is developed that has nothing of its own: new items begin with it, and those that are as it says follow when it changes.
    #[serde(skip_serializing_if = "dflt")] pub raw: crate::decode::Develop,
    /// What renders write over pictures when they take the project's burn-ins.
    #[serde(skip_serializing_if = "dflt")] pub burn: crate::burns::Burn,
    #[serde(skip_serializing_if = "dflt")] pub folders: Folders,
    /// States that were given a name, oldest first.
    #[serde(skip_serializing_if = "dflt")] pub snapshots: Vec<Snapshot>,
    /// Hand-offs this project went through, oldest first.
    #[serde(skip_serializing_if = "dflt")] pub handoffs: Vec<Handoff>,
    /// Workflows and variants (`story`).
    #[serde(skip_serializing_if = "dflt")] pub story: Arc<crate::story::Story>,
    /// Notes and controllers that parameters follow (`@midi:4`).
    #[serde(skip_serializing_if = "dflt")] pub scores: Arc<Vec<crate::score::Score>>,
    /// Fonts that may be used, and words that are right.
    #[serde(skip_serializing_if = "dflt")] pub writing: crate::writing::Writing,
    /// What the LUT files held when they were chosen.
    #[serde(skip_serializing_if = "dflt")] pub luts: Vec<LutFile>,
    /// Deliverables that its timelines are trimmed for.
    #[serde(skip_serializing_if = "dflt")] pub targets: Vec<crate::trims::Target>,
    /// Colour spaces of one's own that it names, with what they are made of.
    #[serde(skip_serializing_if = "dflt")] pub spaces: Vec<crate::own_spaces::OwnSpace>,
    /// Networks that were chosen in place of Pounce's own, by what they are for (`pn_vision::nets::For`).
    #[serde(skip_serializing_if = "dflt")] pub networks: BTreeMap<String, Network>,
    /// What an AI did to what every timeline of it shows (colour management, compositions, LUTs, variables, burn-ins), by whom (`by_ai`).
    #[serde(skip_serializing_if = "dflt")] pub by_ai: crate::by_ai::ByAi,
    /// The word of real people that their voice may be used (aud-voice-tools), in the order in which they were written down.
    #[serde(skip_serializing_if = "dflt")] pub consents: Vec<Consent>,
    /// Opaque UI state (layout, open tabs).
    #[serde(skip_serializing_if = "dflt")] pub ui: serde_json::Value,
}
/// That a real person agreed that their voice is used: who, that they agreed, when, for what. A voice that is a real person's speaks in a project, or another
/// voice is turned into it, only where a record of theirs says yes (`audio_process op=consent`). Written by the person at this Mac, never by an agent alone.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Consent {
    pub id: Id,
    /// Whose voice it is, as its package names them.
    pub who: String,
    /// What they said: a record of a no is kept too.
    pub agreed: bool,
    /// When they said it: a day, as 2026-12-06.
    pub when: String,
    /// What for: the work and the use that they agreed to.
    #[serde(rename = "for")] pub purpose: String,
    /// The voice that it is about (the id of its package); "" = every voice of theirs.
    #[serde(skip_serializing_if = "dflt")] pub voice: String,
    /// Who wrote it down, and when (seconds since 1970).
    #[serde(skip_serializing_if = "dflt")] pub written_by: String,
    #[serde(skip_serializing_if = "dflt")] pub written: i64,
}
/// A network that somebody gave: what it is called, and the SHA-256 of its numbers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Network { pub id: String, pub name: String, pub sha256: String }
impl Project {
    /// A new one, with nothing in it.
    pub fn for_new() -> Project { Project { color: ColorSettings::for_new(), ..Default::default() } }
}
impl Default for Project { fn default() -> Self { Project { format: "pounce".into(), version: FORMAT, minor: FORMAT_MINOR, uuid: String::new(), name: "Untitled".into(), path: String::new(), foreign: Default::default(), sealed: None, next_id: 1, lane: Default::default(), origins: Default::default(), default_rate: FrameRate::default(), default_w: 3840, default_h: 2160, default_chosen: false, default_sample_rate: 48000, default_scaling: 0, default_pixels: None, notes: String::new(), color: ColorSettings::default(), camera_rules: vec![], media: Default::default(), sequences: Default::default(), comps: BTreeMap::new(), media_fields: vec![], bins: vec![], active_sequence: 0, stills: vec![], groups: vec![], queue: vec![], draft: RenderJob::default(), lut_dirs: vec![], luts: vec![], targets: vec![], spaces: vec![], vars: BTreeMap::new(), raw: Default::default(), burn: BTreeMap::new(), folders: Folders::default(), snapshots: vec![], handoffs: vec![], story: Default::default(), scores: Default::default(), writing: Default::default(), networks: BTreeMap::new(), by_ai: Default::default(), consents: vec![], ui: serde_json::Value::Null } } }
impl Project {
    pub fn new_id(&mut self) -> Id {
        if self.lane.next < self.lane.end {
            self.lane.next += 1;
            return self.lane.next - 1;
        }
        let i = self.next_id.max(1);
        self.next_id = i + 1;
        i
    }
    pub fn seq(&self, id: Id) -> Option<&SequenceRef> { self.sequences.get(&id) }
    pub fn active(&self) -> Option<&SequenceRef> { self.sequences.get(&self.active_sequence) }
    pub fn media_item(&self, id: Id) -> Option<&Arc<MediaItem>> { self.media.get(&id) }
    /// Flags that are seen on a clip: its own and those of its media.
    pub fn flags_seen(&self, c: &Clip) -> Vec<LabelColor> {
        let media = self.media.get(&c.media).filter(|m| c.kind == ClipKind::Media && !m.flags.is_empty());
        match media {
            None => c.flags.clone(),
            Some(m) => flags_of(c.flags.iter().chain(&m.flags).copied()),
        }
    }
    pub fn seq_mut(&mut self, id: Id) -> Result<&mut Sequence> { self.sequences.get_mut(&id).map(Arc::make_mut).with_context(|| format!("no timeline with id {id}")) }
    pub fn media_mut(&mut self, id: Id) -> Result<&mut MediaItem> { self.media.get_mut(&id).map(Arc::make_mut).with_context(|| format!("no media with id {id}")) }
    pub fn track_mut(&mut self, seq: Id, track: Id) -> Result<&mut Track> { self.seq_mut(seq)?.track_mut(track).with_context(|| format!("no track with id {track}")) }
    pub fn clip_mut(&mut self, seq: Id, clip: Id) -> Result<&mut Clip> { self.seq_mut(seq)?.clip_mut(clip).with_context(|| format!("no clip with id {clip}")) }
    /// Bins for which `f` holds, with everything inside them.
    fn bins_where(&self, f: impl Fn(&Bin) -> bool) -> HashSet<Id> {
        let mut v: Vec<Id> = self.bins.iter().filter(|b| f(b)).map(|b| b.id).collect();
        let mut set: HashSet<Id> = v.iter().copied().collect();
        if v.is_empty() {
            return set;
        }
        let mut inside: HashMap<Id, Vec<Id>> = HashMap::new();
        self.bins.iter().for_each(|b| inside.entry(b.parent).or_default().push(b.id));
        while let Some(i) = v.pop() {
            v.extend(inside.get(&i).into_iter().flatten().copied().filter(|b| set.insert(*b)));
        }
        set
    }
    /// The Trash and the bins in it: what they hold is removed from the project but not gone yet.
    pub fn trashed_bins(&self) -> HashSet<Id> { self.bins_where(|b| b.trash) }
    /// The Trash, disabled bins, and the bins in them: left out of searches and smart bins.
    pub fn quiet_bins(&self) -> HashSet<Id> { self.bins_where(|b| b.trash || b.off) }
    pub fn add_media(&mut self, mut m: MediaItem) -> Id { if m.decode.raw == Default::default() && m.is_raw() && self.raw != Default::default() { m.decode.raw = self.raw; m.set_raw_space() } for w in crate::load::settle_media(&mut m) { pn_base::logw!("media", "{w}") } if m.id == 0 { m.id = self.new_id() } let id = m.id; self.media.insert(id, Arc::new(m)); id }
    pub fn add_sequence(&mut self, mut s: Sequence) -> Id { if s.id == 0 { s.id = self.new_id() } let id = s.id; let mut s = Arc::new(s); crate::went::start(&mut s); self.sequences.insert(id, s); if self.active_sequence == 0 { self.active_sequence = id } id }
    /// Colour settings that a timeline is shown and written with: the project's, with what the timeline has of its own.
    pub fn color_of(&self, s: &Sequence) -> std::borrow::Cow<'_, ColorSettings> {
        let mut c = self.color_own(s);
        // (a target is what a deliverable is made for: it says it alone)
        if let Some(t) = self.target_of(s) {
            c.to_mut().for_target(t)
        }
        c
    }
    /// The same without the target that it is seen for.
    pub fn color_own(&self, s: &Sequence) -> std::borrow::Cow<'_, ColorSettings> {
        if s.output.is_empty() && s.peak_nits.is_none() {
            return std::borrow::Cow::Borrowed(&self.color);
        }
        let mut c = self.color.clone();
        if !s.output.is_empty() {
            c.output = s.output.clone();
        }
        if let Some(p) = s.peak_nits {
            c.peak_nits = p;
        }
        std::borrow::Cow::Owned(c)
    }
    /// The same of the timeline that is open.
    pub fn color_shown(&self) -> std::borrow::Cow<'_, ColorSettings> {
        self.active().map_or(std::borrow::Cow::Borrowed(&self.color), |s| self.color_of(s))
    }
    /// Effective pipeline for a clip; never returns Mode::Inherit. A look set at a closer level wins; look is inherited separately.
    pub fn resolve_pipeline(&self, grade: Option<&Grade>, media: Option<&MediaItem>) -> ColorPipeline {
        let mut chain: Vec<&ColorPipeline> = vec![];
        if let Some(g) = grade { chain.push(&g.pipeline) }
        if let Some(m) = media {
            chain.push(&m.pipeline);
            chain.extend(self.rule_of(m).map(|r| &r.pipeline));
        }
        chain.push(&self.color.defaults);
        let mut out = chain.iter().find(|p| p.mode != PipelineMode::Inherit).map(|p| (*p).clone()).unwrap_or_default();
        if out.mode == PipelineMode::Inherit { out.mode = PipelineMode::Managed }
        if let Some(l) = chain.iter().find(|p| !p.look.is_empty()) { out.look = l.look.clone(); out.look_mix = l.look_mix }
        // (it is of the photograph that was developed)
        out.hdr = grade.and_then(|g| g.pipeline.hdr);
        out.late_blue = grade.is_some_and(|g| g.nodes.iter().any(|n| n.late_blue && n.enabled));
        out
    }
}
pub type ProjectRef = Arc<Project>;
