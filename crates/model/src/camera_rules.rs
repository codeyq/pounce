//! Which recordings a camera rule is for, and how a single clip is read.
use crate::{CameraRule, Clip, MediaItem, Project};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// How the picture of a clip is read, where that is not what its medium says.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Reading {
    /// Colour space id; "" = that of the medium.
    #[serde(skip_serializing_if = "String::is_empty")] pub space: String,
    /// Code values are full range (true) or video range; None = as the medium says.
    #[serde(skip_serializing_if = "Option::is_none")] pub full: Option<bool>,
    /// What the alpha channel means; `Auto` = as the medium says.
    #[serde(skip_serializing_if = "crate::model::dflt")] pub alpha: crate::decode::AlphaMode,
    /// Camera RAW: how it is developed; None = as the medium is.
    #[serde(skip_serializing_if = "Option::is_none")] pub raw: Option<crate::decode::Develop>,
    /// Texts and colours in the place of those that an animation holds, by their slots (`MediaInfo::slots`).
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")] pub over: std::collections::BTreeMap<String, String>,
}
impl Reading {
    pub fn is_own(&self) -> bool { *self != Reading::default() }
    /// What is left of it where another recording takes the place of the one it was said of: it stays with one that says the same of itself, as a new
    /// copy of the same picture does, and where nothing was known of the one before.
    pub fn onto(&self, from: &MediaItem, to: &MediaItem) -> Reading {
        let says = |m: &MediaItem| (m.info.color_space.clone(), m.color_space_override.clone(), m.full_range());
        let silent = from.info.color_space.is_empty() && from.color_space_override.is_empty();
        let mut r = if silent || says(from) == says(to) { self.clone() } else { Reading::default() };
        // alpha is of pictures that have it, as they have it
        let channel = |m: &MediaItem| (m.info.video.first().is_some_and(|v| v.alpha), m.decode.alpha);
        if channel(from) != channel(to) && !from.info.video.is_empty() {
            r.alpha = Default::default()
        }
        // and development of what is developed
        if !to.is_raw() {
            r.raw = None
        }
        // and what another animation has too
        let has = to.info.slots();
        r.over.retain(|k, _| has.iter().any(|s| s.id == *k));
        r
    }
}
impl Project {
    /// The medium of a clip as that clip reads it.
    pub fn read_by(&self, c: &Clip) -> Option<Arc<MediaItem>> {
        Some(self.read_as(self.media.get(&c.media)?, &c.input))
    }
    /// The recording of the right eye of `left` (`immersive op=pair`) as a clip with this reading reads the left one: how the left recording is read
    /// (its colour space, range, exposure, colour pipeline, development and decoding) holds for both eyes, which are one recording.
    pub fn read_right(&self, left: &MediaItem, right: &MediaItem, input: &Reading) -> Arc<MediaItem> {
        let mut m = right.clone();
        (m.color_space_override, m.range_override, m.exposure, m.pipeline) = (left.color_space_override.clone(), left.range_override, left.exposure, left.pipeline.clone());
        let own = m.decode;
        m.decode = crate::decode::Decode { pictures: own.pictures, right_eye: None, ..left.decode };
        if m.is_raw() && own.raw.space_id() != m.decode.raw.space_id() {
            m.set_raw_space();
        }
        self.read_as(&Arc::new(m), input)
    }
    /// A medium as a clip with this reading reads it.
    pub fn read_as(&self, m: &Arc<MediaItem>, input: &Reading) -> Arc<MediaItem> {
        if !input.is_own() {
            return m.clone();
        }
        let mut m = MediaItem::clone(m);
        if !input.space.is_empty() {
            m.color_space_override = input.space.clone();
        }
        m.range_override = input.full.or(m.range_override);
        if input.alpha != Default::default() {
            m.decode.alpha = input.alpha
        }
        m.decode.over = crate::decode::Over::of(&input.over);
        if let Some(d) = input.raw.filter(|_| m.is_raw()) {
            let space = m.decode.raw.space_id() != d.space_id();
            // (who develops it is the medium's: the decoder of a clip is that of its medium)
            m.decode.raw = crate::decode::Develop { processor: m.decode.raw.processor, ..d };
            // (a movie that is known for longer may be read in another space than this says)
            if space || m.is_raw_photo() {
                m.set_raw_space();
            }
        }
        Arc::new(m)
    }
}
/// What a part of a rule looks at. `key=text` asks for any tag of the file.
pub const FIELDS: [&str; 7] = ["model", "make", "lens", "iso", "reel", "codec", "file"];
/// Parts of a rule stand together with this between them: all of them hold.
pub const AND: &str = " & ";
/// One part of a rule.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Asks<'a> {
    Space(&'a str),
    Field(&'a str, &'a str),
    Tag(&'a str, &'a str),
}
impl<'a> Asks<'a> {
    pub fn of(part: &'a str) -> Asks<'a> {
        let part = part.trim();
        match part.split_once(':') {
            Some((f, v)) if FIELDS.contains(&f) => Asks::Field(f, v.trim()),
            _ => part.split_once('=').map_or(Asks::Space(part), |(k, v)| Asks::Tag(k.trim(), v.trim())),
        }
    }
    fn holds(self, m: &MediaItem) -> bool {
        let has = |text: &str, v: &str| !v.is_empty() && text.to_lowercase().contains(&v.to_lowercase());
        let tag = |k: &str| m.info.meta.get(k).map_or("", String::as_str);
        match self {
            Asks::Space(s) => s == m.color_space(),
            Asks::Field("model", v) => has(m.info.camera(), v),
            Asks::Field("make", v) => has(tag("camera.make"), v),
            Asks::Field("iso", v) => sensitivity(tag("iso"), v),
            Asks::Field("reel", v) => has(m.field("reel"), v),
            Asks::Field("codec", v) => m.info.video.iter().any(|s| has(&s.codec, v) || has(&s.profile, v)),
            Asks::Field("file", v) => has(m.path.rsplit('/').next().unwrap_or(""), v),
            Asks::Field(k, v) => has(tag(k), v),
            // a number is that number, not a part of another one
            Asks::Tag(k, v) => match (tag(k).parse::<f64>(), v.parse::<f64>()) {
                (Ok(a), Ok(b)) => a == b,
                _ => has(tag(k), v),
            },
        }
    }
}
/// `800`, or `800-3200`.
fn sensitivity(iso: &str, v: &str) -> bool {
    let n = |s: &str| s.trim().parse::<f64>().ok();
    let Some(x) = n(iso) else { return false };
    match v.split_once('-') {
        Some((a, b)) => n(a).zip(n(b)).is_some_and(|(a, b)| (a..=b).contains(&x)),
        None => n(v) == Some(x),
    }
}
impl CameraRule {
    pub fn parts(&self) -> impl Iterator<Item = Asks<'_>> { self.matches.split(AND).map(Asks::of) }
    /// It is for this recording: every part of it holds.
    pub fn hits(&self, m: &MediaItem) -> bool { !self.matches.trim().is_empty() && self.parts().all(|p| p.holds(m)) }
}
impl Project {
    /// The rule of a recording: the first one that is for it.
    pub fn rule_of(&self, m: &MediaItem) -> Option<&CameraRule> { self.camera_rules.iter().find(|r| r.hits(m)) }
}
