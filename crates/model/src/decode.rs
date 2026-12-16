//! How the file of a media item is read: what a person chooses before its data become pictures. Whole numbers, so that equal settings are one
//! key of every cache, and so that a project file says exactly what was decoded.
use crate::model::{Grade, MediaItem, Pictures, dflt};
use pn_base::*;
use serde::{Deserialize, Serialize};

crate::foreign::lenient!(Numbered, AlphaMode, RawSpace, Deinterlace, FieldOrder, Demosaic, RawGamut, SoundField, RawProcessor);

/// What a recording of sound is, in place of what its file says (aud-ambisonics): a sound field in the channel order and normalisation of AmbiX
/// (ACN, SN3D), of Furse-Malham B-format or of N3D (ACN). It applies to streams of 4, 9 or 16 channels, a field of order 1, 2 or 3.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum SoundField {
    /// What the file says.
    #[default]
    Auto,
    Ambix,
    Fuma,
    N3d,
}
impl SoundField {
    pub const NAMES: &[&str] = &["auto", "ambix", "fuma", "n3d"];
    pub const ALL: [SoundField; 4] = [SoundField::Auto, SoundField::Ambix, SoundField::Fuma, SoundField::N3d];
}
/// Is a picture with a number in its name one picture, or a frame of a run?
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum Numbered {
    /// Film and effects formats (EXR, DPX, PNG, TIFF) in numbers are runs, photographs are not.
    #[default]
    Auto,
    Single,
    Run,
}
/// What the alpha channel of a file means.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum AlphaMode {
    /// What the file says.
    #[default]
    Auto,
    Ignore,
    Straight,
    Premultiplied,
}
/// How two fields become a whole picture.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum Deinterlace {
    /// Still parts of both, moving ones of one.
    #[default]
    Adaptive,
    /// The lines of one field, and what lies between them.
    Linear,
    /// Both at once: movement is double.
    Blend,
    /// As they are woven: combs where something moves.
    Off,
}
/// Which field comes first, in place of what the file says.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum FieldOrder {
    #[default]
    Auto,
    Progressive,
    Top,
    Bottom,
}
/// Film that was spread over the fields of 29.97: 2:3, and 2:3:3:2 of cameras.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Pulldown {
    pub advanced: bool,
    /// Which frame of the recording, 0 to 4, is the first that shows one picture of film in both fields.
    pub phase: u8,
}
impl Pulldown {
    /// As a project says it: 1 to 5, and 6 to 10 of the advanced kind.
    pub fn of(n: u8) -> Option<Pulldown> {
        (1..=10).contains(&n).then(|| Pulldown { advanced: n > 5, phase: (n - 1) % 5 })
    }
    pub fn number(self) -> u8 {
        self.phase + 1 + self.advanced as u8 * 5
    }
    /// The picture of film at a moment of media of a rate: its frame that has the first field, and the one that has the second.
    pub fn at(self, t: Time, rate: FrameRate) -> (i64, i64) {
        let fd = rate.frame_dur().0.max(1);
        // pictures of film since the first one; each lasts five quarters of a frame
        let into = t.0 - self.phase as i64 * fd;
        let k = (into * 4 + 2).div_euclid(fd * 5);
        let (g, r) = (k.div_euclid(4), k.rem_euclid(4));
        let base = g * 5 + self.phase as i64;
        let (a, b) = match (r, self.advanced) {
            (0, _) => (0, 0),
            (1, _) => (1, 1),
            (2, false) => (3, 2),
            (2, true) => (3, 3),
            _ => (4, 4),
        };
        // (before the first frame there is nothing: the frame itself)
        ((base + a).max(0), (base + b).max(0))
    }
}
/// What a RAW photograph is developed into: a logarithmic space that holds all a sensor sees, so that proxies, LUTs and looks treat it like log
/// footage (N-Log and S-Log3: like that of the same camera), or linear light.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum RawSpace {
    #[default]
    Intermediate,
    Nlog,
    Slog3,
    Acescct,
    Linear,
}
impl RawSpace {
    /// Colour space of the registry.
    pub fn id(self) -> &'static str {
        match self {
            RawSpace::Intermediate => "davinci-intermediate",
            RawSpace::Nlog => "nlog",
            RawSpace::Slog3 => "slog3-sgamut3cine",
            RawSpace::Acescct => "acescct",
            RawSpace::Linear => "linear-rec2020",
        }
    }
}
/// The gamut that camera RAW is developed into, apart from the curve.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum RawGamut {
    /// That of the space.
    #[default]
    Auto,
    DavinciWide,
    Rec2020,
    P3D65,
    Sgamut3cine,
    Ap1,
    Ap0,
}
impl RawGamut {
    pub const ALL: [RawGamut; 7] = [RawGamut::Auto, RawGamut::DavinciWide, RawGamut::Rec2020, RawGamut::P3D65, RawGamut::Sgamut3cine, RawGamut::Ap1, RawGamut::Ap0];
    /// As the registry of colour spaces names it (`pn_color::GAMUTS`).
    pub fn id(self) -> &'static str {
        ["", "davinci-wide", "rec2020", "p3-d65", "sgamut3cine", "ap1", "ap0"][self as usize]
    }
}
impl Develop {
    /// Colour space of the registry that it is developed into: the curve with its own gamut, or with the one that was chosen ("nlog+ap1").
    pub fn space_id(&self) -> String {
        match self.gamut {
            RawGamut::Auto => self.space.id().into(),
            g => format!("{}+{}", self.space.id(), g.id()),
        }
    }
}
/// How the colours of a sensor that every place has one of become pictures (movies; photographs are developed by the system).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum Demosaic {
    /// Fine, and fast where it has to be.
    #[default]
    Auto,
    Fast,
    Fine,
}
/// What makes pictures of what the sensor saw in a movie: Pounce, by the settings here, or the RAW processor of macOS for its format (VideoToolbox), which
/// a media extension of the camera's maker brings, by settings of its own.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", remote = "Self")]
pub enum RawProcessor {
    #[default]
    Pounce,
    System,
}
/// Development of camera RAW. Everything here happens in linear scene light, before it is encoded.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Develop {
    #[serde(skip_serializing_if = "dflt")]
    pub space: RawSpace,
    #[serde(skip_serializing_if = "dflt")]
    pub gamut: RawGamut,
    /// Hundredths of a stop, on top of what the camera's profile asks for.
    #[serde(skip_serializing_if = "dflt")]
    pub exposure: i16,
    /// The sensitivity that it is developed for, where the file says what it was shot with; 0 = that one.
    #[serde(skip_serializing_if = "dflt")]
    pub iso: u32,
    /// White balance in kelvin; 0 = as shot.
    #[serde(skip_serializing_if = "dflt")]
    pub kelvin: u16,
    /// Tenths, green to magenta; used with `kelvin`.
    #[serde(skip_serializing_if = "dflt")]
    pub tint: i16,
    /// Clipped channels stay clipped instead of being rebuilt from the others.
    #[serde(skip_serializing_if = "dflt")]
    pub clip_highlights: bool,
    /// Per cent of noise reduction; None = as the camera's profile asks for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub noise: Option<u8>,
    /// Per cent of sharpening; None = as the camera's profile asks for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sharpness: Option<u8>,
    /// Lens corrections; None = as the file asks for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lens: Option<bool>,
    /// 2 = half size, 4 = a quarter; 0 and 1 = full size.
    #[serde(skip_serializing_if = "dflt")]
    pub reduce: u8,
    #[serde(skip_serializing_if = "dflt")]
    pub demosaic: Demosaic,
    /// As until 0.4: the tone curve that a DNG holds (ProfileToneCurve) is taken back out of its light above white, which was never put through it. A DNG of an album
    /// that 0.4 saved keeps it (`older`), so that it looks as it did; nothing else has it.
    #[serde(skip_serializing_if = "dflt")]
    pub curve_out: bool,
    /// Of a movie: who develops it. Everything else here is Pounce's, and of no use to the system's processor.
    #[serde(skip_serializing_if = "dflt")]
    pub processor: RawProcessor,
}
impl std::hash::Hash for Develop {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        let Develop { space, gamut, exposure, iso, kelvin, tint, clip_highlights, noise, sharpness, lens, reduce, demosaic, curve_out, processor } = self;
        (space, gamut, exposure, iso, kelvin, tint, clip_highlights, noise, sharpness, lens, reduce, demosaic).hash(h);
        // (what was kept of pictures before it was there is found under the same key)
        if *curve_out {
            curve_out.hash(h)
        }
        if *processor != RawProcessor::Pounce {
            processor.hash(h)
        }
    }
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Decode {
    /// Which files are meant: of an item what was imported says it (`MediaItem::source`), it is no setting.
    #[serde(skip)]
    pub pictures: Pictures,
    /// Of a clip, it is no setting of a medium.
    #[serde(skip)]
    pub over: Over,
    #[serde(skip_serializing_if = "dflt")]
    pub numbered: Numbered,
    /// Rate of a run of pictures; None = what the files say, else 24.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rate: Option<FrameRate>,
    #[serde(skip_serializing_if = "dflt")]
    pub alpha: AlphaMode,
    /// Width of a pixel over its height in 1/10 000; 0 = what the file says.
    #[serde(skip_serializing_if = "dflt")]
    pub par: u32,
    /// Vector graphics: pixels of the long side; 0 = as large as the file says.
    #[serde(skip_serializing_if = "dflt")]
    pub long_side: u16,
    /// Photoshop: the layer, 1 = the lowest; PDF: the page. 0 = the whole picture, the first page.
    #[serde(skip_serializing_if = "dflt")]
    pub part: u16,
    /// Degrees clockwise on top of how the file is turned: 0, 90, 180, 270.
    #[serde(skip_serializing_if = "dflt")]
    pub turn: u16,
    /// First timecode in frames, in place of the file's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_tc: Option<i64>,
    #[serde(skip_serializing_if = "dflt")]
    pub raw: Develop,
    /// The rate that its frames are played at, one after the other: footage of 120 frames a second at 24 lasts five times as long, with its sound.
    /// None = as it was recorded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conform: Option<FrameRate>,
    #[serde(skip_serializing_if = "dflt")]
    pub deinterlace: Deinterlace,
    #[serde(skip_serializing_if = "dflt")]
    pub field_order: FieldOrder,
    /// `Pulldown::of`; 0 = there is none.
    #[serde(skip_serializing_if = "dflt")]
    pub pulldown: u8,
    /// Which eye of a spatial recording: 0 = the one that a flat picture shows, 1 the left, 2 the right one. Of what is drawn, it is no setting.
    #[serde(skip)]
    pub eye: u8,
    /// With the light above white that its file has a gain map of. Of what is drawn, it is no setting.
    #[serde(skip)]
    pub gain: bool,
    /// What the picture shows of everything around, in place of what the file says.
    #[serde(skip_serializing_if = "dflt")]
    pub around: crate::around::Around,
    /// What its sound is, in place of what the file says: a sound field of one of three conventions.
    #[serde(skip_serializing_if = "dflt")]
    pub field: SoundField,
    /// Of a fisheye (`around`): tenths of a degree that its circle sees across; 0 = 180 degrees.
    #[serde(skip_serializing_if = "dflt")]
    pub fisheye_fov: u16,
    /// Of a recording of the left eye: the one of the right eye that goes with it (`immersive op=pair`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right_eye: Option<crate::around::RightEye>,
}
/// What stands in the place of texts and colours that a file holds (Lottie: `lottie.slots`). The same object for the same words, so that how something is decoded can
/// be compared and kept as ever; it is of clips (`Reading::over`).
#[derive(Copy, Clone, Default, PartialEq, Eq, Hash)]
pub struct Over(Option<&'static str>);
impl Over {
    pub fn of(m: &std::collections::BTreeMap<String, String>) -> Over {
        static KNOWN: std::sync::Mutex<std::collections::BTreeSet<&'static str>> = std::sync::Mutex::new(std::collections::BTreeSet::new());
        if m.is_empty() {
            return Over(None);
        }
        let text = serde_json::to_string(m).unwrap_or_default();
        let mut k = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
        Over(Some(match k.get(text.as_str()) {
            Some(t) => t,
            None => {
                let t: &'static str = Box::leak(text.into_boxed_str());
                k.insert(t);
                t
            }
        }))
    }
    pub fn map(self) -> std::collections::BTreeMap<String, String> {
        self.0.and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default()
    }
}
impl std::fmt::Debug for Over {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(self.0.unwrap_or("-"))
    }
}
impl Decode {
    /// Settings that decide what the decoder hands out. The others (alpha, pixel aspect, how it is turned, when it was recorded) are not its business.
    pub fn source(&self) -> Decode {
        Decode { alpha: AlphaMode::Auto, par: 0, turn: 0, start_tc: None, conform: None, deinterlace: Deinterlace::Adaptive, field_order: FieldOrder::Auto, pulldown: 0, around: Default::default(), field: SoundField::Auto, right_eye: None, fisheye_fov: 0, ..*self }
    }
    /// Pixel aspect, when it was set.
    pub fn aspect(&self) -> Option<f64> {
        (self.par > 0).then(|| self.par as f64 / 1e4)
    }
}
/// What is known of a picture whose file has a map of its light above white.
pub const GAIN_MAP: &str = "hdr.gain_map";
/// Where the sensor of camera RAW was full.
pub const RAW_FULL: &str = "raw.full";
impl MediaItem {
    /// How much of the light above white of a photograph an HDR display gets (`ColorPipeline::hdr`): as it is developed, else as its file has it.
    pub fn above_white(&self, g: Option<&Grade>) -> f32 {
        let own = if self.info.meta.contains_key(GAIN_MAP) { 1.0 } else { 0.0 };
        g.and_then(|g| g.pipeline.hdr).unwrap_or(own).clamp(0.0, 2.0)
    }
    /// Light of camera RAW as it is developed, at which its sensor was full (1: diffuse white). What the engine says of it is known of files that were imported since 0.8; else it is what it is of
    /// most cameras.
    pub fn raw_full(&self) -> f32 {
        let says = self.info.meta.get(RAW_FULL).and_then(|t| t.parse::<f32>().ok()).filter(|v| (0.05..50.0).contains(v));
        let dji = || self.info.meta.get("camera.make").is_some_and(|m| m.to_lowercase().contains("dji"));
        says.unwrap_or_else(|| if dji() { 0.6 } else { 1.16 }) * (self.decode.raw.exposure as f32 / 100.0).exp2()
    }
    /// The layout of a stream of its sound as it is heard: what its file says ("stereo", "ambisonic 1", ...), or the sound field that was chosen
    /// (`Decode::field`) where the stream has as many channels as one of order 1 to 3 ("ambisonic 2 b-format").
    pub fn sound_layout(&self, stream: u32) -> std::borrow::Cow<'_, str> {
        let Some(a) = self.info.audio.get(stream as usize) else { return "".into() };
        let order = match a.channels {
            4 => 1,
            9 => 2,
            16 => 3,
            _ => 0,
        };
        let tail = match self.decode.field {
            _ if order == 0 => return a.layout.as_str().into(),
            SoundField::Auto => return a.layout.as_str().into(),
            SoundField::Ambix => "",
            SoundField::Fuma => " b-format",
            SoundField::N3d => " n3d",
        };
        format!("ambisonic {order}{tail}").into()
    }
}
/// Where the file's own first timecode is kept while another one is chosen.
pub const FILE_TC: &str = "file.timecode";
/// `MediaInfo::meta`: whose decoder hands out what the sensor saw (`pn_media::adapters`).
pub const ADAPTER: &str = "raw.adapter";
impl MediaItem {
    /// How its file, or its files, are read: what was chosen about them, and which they are.
    pub fn source(&self) -> Decode {
        Decode { pictures: self.pictures(), ..self.decode.source() }
    }
    /// Of pictures that are two fields: the top one is first, and how they become whole. None: they are whole, or stay as they are woven.
    pub fn fields(&self, v: &crate::model::VideoStream) -> Option<(bool, Deinterlace)> {
        let top = match self.decode.field_order {
            FieldOrder::Auto => v.interlaced.then_some(v.top_field_first),
            FieldOrder::Progressive => None,
            FieldOrder::Top => Some(true),
            FieldOrder::Bottom => Some(false),
        };
        top.map(|t| (t, self.decode.deinterlace)).filter(|f| f.1 != Deinterlace::Off)
    }
    /// Film that is taken out of the fields of a recording.
    pub fn film(&self, v: &crate::model::VideoStream) -> Option<(Pulldown, bool)> {
        let top = match self.decode.field_order {
            FieldOrder::Bottom => false,
            FieldOrder::Top => true,
            _ => !v.interlaced || v.top_field_first,
        };
        Pulldown::of(self.decode.pulldown).map(|p| (p, top))
    }
    /// Seconds of the recording that one second of a clip of it shows, when nobody asks for a speed: 1 as it was recorded, 0.2 for 120 frames a second
    /// that are played at 24.
    pub fn pace(&self) -> f64 {
        self.pace_at(self.decode.conform)
    }
    /// The same if it were played at a rate.
    pub fn pace_at(&self, conform: Option<FrameRate>) -> f64 {
        let own = self.info.video.first().map(|v| v.rate).filter(|r| r.num > 0 && r.den > 0);
        match (conform, own) {
            // one division, so that a frame is a frame
            (Some(c), Some(r)) => (c.num as f64 * r.den as f64) / (c.den as f64 * r.num as f64),
            _ => 1.0,
        }
    }
    /// Rate of a run of pictures, and with it how long it is.
    pub fn set_run_rate(&mut self, rate: FrameRate) {
        let i = &mut self.info;
        if let Some(v) = i.video.first_mut() {
            (v.rate, v.duration) = (rate, rate.from_frame(v.frames));
            (i.duration, i.tc_rate) = (v.duration, Some(rate));
        }
    }
    /// A camera RAW photograph, which is developed as settings say.
    pub fn is_raw_photo(&self) -> bool {
        self.info.video.first().is_some_and(|v| v.raw && v.codec == "image")
    }
    /// A movie that playback can decode smaller than it is (`decode` of the project): ProRes, CineForm, JPEG 2000 (these two at most at half size) and
    /// RAW.
    pub fn decodes_smaller(&self) -> bool {
        self.info.video.first().is_some_and(|v| !v.raw && (v.codec.starts_with("prores") || matches!(v.codec.as_str(), "cineform" | "jpeg2000"))) || self.is_raw_movie()
    }
    /// A movie of what a sensor saw, which the renderer develops.
    pub fn is_raw_movie(&self) -> bool {
        self.info.video.first().is_some_and(|v| v.raw && (v.codec.starts_with("prores_raw") || v.codec == "cinemadng" || self.info.meta.contains_key(ADAPTER)))
    }
    pub fn is_raw(&self) -> bool {
        self.is_raw_photo() || self.is_raw_movie()
    }
    /// Colour of camera RAW: what it is developed into.
    /// (What the system's RAW processor makes is in the space that it says: `pn_media::processed_space`.)
    pub fn set_raw_space(&mut self) {
        if self.is_raw() && self.decode.raw.processor == RawProcessor::Pounce {
            self.info.color_space = self.decode.raw.space_id();
        }
    }
    /// Turns its pictures: by so many degrees clockwise on top of how the file is turned.
    pub fn set_turn(&mut self, turn: u16) {
        let turn = turn / 90 % 4 * 90;
        let more = (turn + 360 - self.decode.turn) % 360;
        for v in &mut self.info.video {
            v.rotation = (v.rotation + more) % 360;
            if more % 180 == 90 {
                (v.width, v.height) = (v.height, v.width)
            }
        }
        self.decode.turn = turn;
    }
    /// What is measured in its pictures is kept under this: the recording, and how a person turned it and gave its pixels another shape. (0: it is not known which
    /// recording it is.) A measurement of the picture as it lay before is none of the one that is shown.
    pub fn pictured(&self) -> u64 {
        match (self.info.fingerprint, self.decode.turn, self.decode.par) {
            (f, 0, 0) | (f @ 0, ..) => f,
            (f, turn, par) => hash64(&[f.to_le_bytes(), (turn as u64).to_le_bytes(), (par as u64).to_le_bytes()].concat(), 0x7475).max(1),
        }
    }
    /// Frames that a second of its timecode counts.
    pub fn tc_rate(&self) -> Option<FrameRate> {
        self.info.tc_rate.or(self.info.video.first().map(|v| v.rate)).filter(|r| r.num > 0 && r.den > 0)
    }
    /// The first timecode, in frames and whether labels are dropped; None = what the file says.
    pub fn set_start_tc(&mut self, tc: Option<(i64, bool)>) {
        let i = &mut self.info;
        if self.decode.start_tc.is_none() {
            // what the file says, for when the choice is taken back
            let own = i.start_tc.map_or(String::new(), |t| format!("{t}{}", if i.drop_frame { ";" } else { "" }));
            i.meta.insert(FILE_TC.into(), own);
        }
        match tc {
            Some((t, drop)) => (i.start_tc, i.drop_frame, self.decode.start_tc) = (Some(t), drop, Some(t)),
            None => {
                let own = i.meta.remove(FILE_TC).unwrap_or_default();
                i.drop_frame = own.ends_with(';');
                i.start_tc = own.trim_end_matches(';').parse().ok();
                self.decode.start_tc = None;
            }
        }
    }
    /// Pixel aspect of the first picture stream, and with it how wide its pictures are: what was set, else `own`, what the file says.
    pub fn set_aspect(&mut self, own: f64) {
        let par = self.decode.aspect().unwrap_or(own);
        for v in &mut self.info.video {
            let sound = |x: f64| x.is_finite() && x > 0.0;
            if !sound(par) || !sound(v.par) {
                continue;
            }
            // the side that pixels are stretched along
            let side = if v.rotation % 180 == 90 { &mut v.height } else { &mut v.width };
            *side = ((*side as f64 / v.par * par).round() as u32).max(1);
            v.par = par;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::VideoStream;
    /// What playback decodes smaller: ProRes, CineForm and JPEG 2000 movies, RAW movies; not ProRes RAW as ProRes, not other codecs, not stills (a J2C is a
    /// still).
    #[test]
    fn what_decodes_smaller() {
        let of = |codec: &str, raw: bool| {
            let mut m = MediaItem::default();
            m.info.video.push(VideoStream { codec: codec.into(), raw, ..Default::default() });
            m.decodes_smaller()
        };
        for (codec, raw, smaller) in [
            ("prores_422_hq", false, true),
            ("cineform", false, true),
            ("jpeg2000", false, true),
            ("prores_raw", true, true),
            ("cinemadng", true, true),
            ("h264", false, false),
            ("hevc", false, false),
            ("dnxhd", false, false),
            ("image", false, false),
            ("image", true, false),
        ] {
            assert_eq!(of(codec, raw), smaller, "{codec}, raw {raw}");
        }
        assert!(!MediaItem::default().decodes_smaller());
    }
    #[test]
    fn aspect_is_set_and_taken_back() {
        let mut m = MediaItem::default();
        m.info.video.push(VideoStream { width: 1920, height: 1080, par: 1.0, ..Default::default() });
        m.info.video.push(VideoStream { width: 1080, height: 1920, par: 1.0, rotation: 90, ..Default::default() });
        m.decode.par = 13_333;
        m.set_aspect(1.0);
        assert_eq!((m.info.video[0].width, m.info.video[0].height), (2560, 1080));
        assert_eq!((m.info.video[1].width, m.info.video[1].height), (1080, 2560));
        m.decode.par = 0;
        m.set_aspect(1.0);
        assert_eq!((m.info.video[0].width, m.info.video[0].par, m.info.video[1].height), (1920, 1.0, 1920));
    }
    /// What is measured in pictures is of the way in which they lie: turned, it is another one, and turned back it is the first one again.
    #[test]
    fn what_is_measured_is_of_the_picture_as_it_lies() {
        let mut m = MediaItem::default();
        m.info.fingerprint = 77;
        let mut seen = vec![m.pictured()];
        assert_eq!(seen, [77], "what was kept before is found");
        for (turn, par) in [(90, 0), (180, 0), (270, 0), (0, 13_333), (90, 13_333)] {
            (m.decode.turn, m.decode.par) = (turn, par);
            seen.push(m.pictured());
        }
        let n = seen.len();
        seen.sort();
        seen.dedup();
        assert_eq!(seen.len(), n);
        (m.decode.turn, m.decode.par) = (0, 0);
        assert_eq!(m.pictured(), 77);
        // nobody knows which recording it is: nothing is kept, turned or not
        m.info.fingerprint = 0;
        m.decode.turn = 90;
        assert_eq!(m.pictured(), 0);
    }
    #[test]
    fn turned_and_turned_back() {
        let mut m = MediaItem::default();
        m.info.video.push(VideoStream { width: 1920, height: 1080, par: 1.0, ..Default::default() });
        m.info.video.push(VideoStream { width: 1080, height: 1920, par: 1.0, rotation: 270, mirrored: true, ..Default::default() });
        let was = m.clone();
        let at = |m: &MediaItem| m.info.video.iter().map(|v| (v.width, v.height, v.rotation)).collect::<Vec<_>>();
        for (turn, want) in [(90, [(1080, 1920, 90), (1920, 1080, 0)]), (180, [(1920, 1080, 180), (1080, 1920, 90)]), (270, [(1080, 1920, 270), (1920, 1080, 180)]), (90, [(1080, 1920, 90), (1920, 1080, 0)])] {
            m.set_turn(turn);
            assert_eq!((at(&m), m.decode.turn), (want.to_vec(), turn));
        }
        // the pixels stay as wide as they were, along the same side of the file
        m.decode.par = 20_000;
        m.set_aspect(1.0);
        assert_eq!(at(&m), [(1080, 3840, 90), (3840, 1080, 0)]);
        m.set_turn(0);
        assert_eq!(at(&m), [(3840, 1080, 0), (1080, 3840, 270)]);
        m.decode.par = 0;
        m.set_aspect(1.0);
        assert_eq!(m, was);
    }
    #[test]
    fn a_timecode_is_chosen_and_taken_back() {
        for (own, drop) in [(Some(90_000), false), (Some(1798), true), (None, false)] {
            let mut m = MediaItem::default();
            (m.info.start_tc, m.info.drop_frame) = (own, drop);
            let was = m.clone();
            for t in [(10, true), (0, false), (12_345, false)] {
                m.set_start_tc(Some(t));
                assert_eq!((m.info.start_tc, m.info.drop_frame, m.decode.start_tc), (Some(t.0), t.1, Some(t.0)));
            }
            m.set_start_tc(None);
            assert_eq!(m, was);
        }
    }
    #[test]
    fn written_only_when_chosen_and_read_back() {
        let m = MediaItem::default();
        assert!(serde_json::to_value(&m).unwrap().get("decode").is_none());
        let d = Decode { numbered: Numbered::Run, rate: Some(FrameRate::new(25, 1)), raw: Develop { exposure: 100, lens: Some(false), ..Default::default() }, ..Default::default() };
        let v = serde_json::to_value(d).unwrap();
        assert_eq!(v, serde_json::json!({"numbered": "run", "rate": "25", "raw": {"exposure": 100, "lens": false}}));
        assert_eq!(serde_json::from_value::<Decode>(v).unwrap(), d);
    }
}

/// What `decode` holds that versions before 8 (0.4.x) do not know is written beside it, as fields of the media item: they write `decode` from what they know
/// and leave it out where that is all as by default (and with it what they did not know there), but keep what they do not know of the item itself
/// (measured with the release builds of 0.4). A fisheye says `around` "flat" in `decode`: so it is shown there.
pub mod beside {
    use super::*;
    use crate::around::Around;
    pub(crate) fn has(m: &MediaItem) -> bool {
        let d = &m.decode;
        d.right_eye.is_some() || d.around == Around::Fisheye || d.raw.curve_out || d.raw.processor != RawProcessor::Pounce || d.fisheye_fov != 0 || m.pipeline.hdr.is_some() || m.grades.iter().any(|g| g.pipeline.hdr.is_some())
    }
    /// As it is written into a file (`twin`).
    pub(crate) fn out(m: &mut MediaItem) {
        let d = &mut m.decode;
        m.eye_beside = d.right_eye.take();
        m.curve_beside = std::mem::take(&mut d.raw.curve_out);
        m.processor_beside = std::mem::take(&mut d.raw.processor);
        m.fov_beside = std::mem::take(&mut d.fisheye_fov);
        // (and `hdr` of its pipeline, which 0.4.x leaves out with the pipeline where that says nothing else, as of a grade)
        m.hdr_beside = m.pipeline.hdr;
        // (and the light of its shared versions, by their names: `twin`)
        m.hdrs_beside = crate::twin::grades_out(&m.grades);
        if d.around == Around::Fisheye {
            (d.around, m.fisheye_beside) = (Around::Flat, true);
        }
    }
    /// As it is read: what stands beside `decode` is its, also what a file of before said inside it.
    pub(crate) fn back(m: &mut MediaItem) {
        let d = &mut m.decode;
        if let Some(e) = m.eye_beside.take() {
            d.right_eye = Some(e)
        }
        d.raw.curve_out |= std::mem::take(&mut m.curve_beside);
        match std::mem::take(&mut m.processor_beside) {
            RawProcessor::Pounce => {}
            p => d.raw.processor = p,
        }
        if let Some(h) = m.hdr_beside.take() {
            m.pipeline.hdr = Some(h)
        }
        if let Some(l) = m.hdrs_beside.take() {
            crate::twin::grades_back(&mut m.grades, l)
        }
        if std::mem::take(&mut m.fisheye_beside) {
            // (this version writes `around` "flat" beside it: another one was set by a version before 8, which wrote `decode` anew, and counts)
            if crate::twin::still(Around::Flat, d.around) {
                d.around = Around::Fisheye
            } else {
                (m.fisheye_set_aside, m.fov_beside) = (true, 0)
            }
        }
        match std::mem::take(&mut m.fov_beside) {
            0 => {}
            fov => d.fisheye_fov = fov,
        }
    }
    /// What a version before 8 set in the place of a fisheye counts: said once, when the film is opened.
    pub(crate) fn set_aside(p: &mut crate::model::Project) -> Option<String> {
        let ids: Vec<Id> = p.media.values().filter(|m| m.fisheye_set_aside).map(|m| m.id).collect();
        for id in &ids {
            if let Ok(m) = p.media_mut(*id) {
                m.fisheye_set_aside = false
            }
        }
        let named = ids.iter().take(8).map(|m| format!("media:{m}")).collect::<Vec<_>>().join(", ") + &if ids.len() > 8 { format!(" and {} more", ids.len() - 8) } else { String::new() };
        (!ids.is_empty()).then(|| format!("{} recording(s) that this version showed as fisheyes were given another projection by a version before 8 (0.4), which counts now: {named}", ids.len()))
    }
}
