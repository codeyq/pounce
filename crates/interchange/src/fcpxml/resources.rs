//! The `resources` of a document: formats, assets, effects and compound media, each written once.
use super::{BASIC_TITLE, REEL_KEY};
use crate::exact::secs;
use crate::notes::Notes;
use crate::url;
use crate::xml::Element;
use pn_base::*;
use pn_model::*;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Resources {
    list: Vec<Element>,
    formats: HashMap<(Option<FrameRate>, u32, u32, String), String>,
    assets: HashMap<Id, String>,
    effects: HashMap<String, String>,
}
impl Resources {
    pub fn next_id(&self) -> String {
        format!("r{}", self.list.len() + 1)
    }
    /// Reserves a place so that the resource can be filled after the ones it needs.
    pub fn reserve(&mut self) -> (usize, String) {
        let id = self.next_id();
        self.list.push(Element::default());
        (self.list.len() - 1, id)
    }
    pub fn fill(&mut self, slot: usize, e: Element) {
        self.list[slot] = e
    }
    pub fn into_element(self) -> Element {
        Element::new("resources").with_all(self.list.into_iter().filter(|e| !e.name.is_empty()))
    }
    /// `rate` None: media without a frame rate (stills, sound).
    pub fn format(&mut self, rate: Option<FrameRate>, w: u32, h: u32, color: &str) -> String {
        let key = (rate, w, h, color.to_string());
        if let Some(id) = self.formats.get(&key) {
            return id.clone();
        }
        let id = self.next_id();
        let mut e = Element::new("format").attr("id", &id);
        match rate {
            Some(r) => {
                if let Some(n) = format_name(r, w, h) {
                    e.set("name", n);
                }
                e.set("frameDuration", format!("{}/{}s", r.den, r.num));
            }
            None => e.set("name", "FFVideoFormatRateUndefined"),
        }
        if w > 0 && h > 0 {
            e.set("width", w);
            e.set("height", h);
        }
        if !color.is_empty() {
            e.set("colorSpace", color);
        }
        self.list.push(e);
        self.formats.insert(key, id.clone());
        id
    }
    pub fn effect(&mut self, name: &str, uid: &str) -> String {
        if let Some(id) = self.effects.get(uid) {
            return id.clone();
        }
        let id = self.next_id();
        self.list.push(Element::new("effect").attr("id", &id).attr("name", name).attr("uid", uid));
        self.effects.insert(uid.into(), id.clone());
        id
    }
    pub fn title(&mut self) -> String {
        self.effect("Basic Title", BASIC_TITLE)
    }
    pub fn asset(&mut self, m: &MediaItem, notes: &mut Notes) -> String {
        if let Some(id) = self.assets.get(&m.id) {
            return id.clone();
        }
        let i = &m.info;
        let video = i.video.first();
        let still = i.is_still();
        let format =
            video.map(|v| self.format(Some(v.rate).filter(|r| !still && r.num > 0 && r.den > 0), v.width, v.height, &color_space(&v.tags)));
        let id = self.next_id();
        let mut e =
            Element::new("asset").attr("id", &id).attr("name", &m.name).attr("uid", format!("{:016X}", hash64(m.path.as_bytes(), 0)));
        e.set("start", secs(asset_start(m)));
        e.set("duration", if still { "0s".into() } else { secs(i.duration) });
        if let Some(f) = format {
            e.set("hasVideo", 1);
            e.set("format", f);
            e.set("videoSources", i.video.len());
        }
        if i.has_audio() {
            e.set("hasAudio", 1);
            e.set("audioSources", i.audio.len());
            e.set("audioChannels", i.audio.iter().map(|a| a.channels.max(1)).sum::<u32>());
            e.set("audioRate", i.audio[0].sample_rate);
        }
        if m.path.is_empty() {
            notes.assumed("media without a file: written with a path that does not exist", &m.name);
        }
        let src = if m.path.is_empty() { url::from_path(&format!("/offline/{}", m.name)) } else { url::from_path(&m.path) };
        e.push(Element::new("media-rep").attr("kind", "original-media").attr("src", src));
        if !i.reel.is_empty() {
            e.push(Element::new("metadata").with(Element::new("md").attr("key", REEL_KEY).attr("value", &i.reel)));
        }
        self.list.push(e);
        self.assets.insert(m.id, id.clone());
        id
    }
}
/// Time of a media's first frame: its timecode, as assets count.
pub(super) fn asset_start(m: &MediaItem) -> Time {
    let rate = m.info.tc_rate.or(m.info.video.first().map(|v| v.rate)).filter(|r| r.num > 0 && r.den > 0);
    m.info.start_tc.zip(rate).map_or(Time::ZERO, |(n, r)| r.from_frame(n))
}
/// "1-1-1 (Rec. 709)" from the code points.
fn color_space(t: &ColorTags) -> String {
    if [t.primaries, t.transfer, t.matrix].contains(&2) {
        return String::new();
    }
    let name = match (t.primaries, t.transfer) {
        (1, 1) => " (Rec. 709)",
        (9, 16) => " (Rec. 2020 PQ)",
        (9, 18) => " (Rec. 2020 HLG)",
        (9, 1 | 14) => " (Rec. 2020)",
        _ => "",
    };
    format!("{}-{}-{}{name}", t.primaries, t.transfer, t.matrix)
}
const RATES: [(&str, FrameRate); 8] = [
    ("2398", FrameRate::new(24000, 1001)),
    ("24", FrameRate::new(24, 1)),
    ("25", FrameRate::new(25, 1)),
    ("2997", FrameRate::new(30000, 1001)),
    ("30", FrameRate::new(30, 1)),
    ("50", FrameRate::new(50, 1)),
    ("5994", FrameRate::new(60000, 1001)),
    ("60", FrameRate::new(60, 1)),
];
/// Names of the formats Final Cut Pro has built in.
fn format_name(r: FrameRate, w: u32, h: u32) -> Option<String> {
    let rate = RATES.iter().find(|x| x.1 == r)?.0;
    match (w, h) {
        (1280, 720) | (1920, 1080) => Some(format!("FFVideoFormat{h}p{rate}")),
        (3840, 2160) | (4096, 2160) => Some(format!("FFVideoFormat{w}x{h}p{rate}")),
        _ => None,
    }
}
/// Rate and size behind a built-in name ("FFVideoFormat1080p2398", "FFVideoFormat3840x2160p25").
pub(super) fn parse_format_name(name: &str) -> (Option<FrameRate>, Option<(u32, u32)>) {
    let Some(rest) = name.strip_prefix("FFVideoFormat") else { return (None, None) };
    let Some((size, rate)) = rest.rsplit_once(['p', 'i']) else { return (None, None) };
    // interlaced formats are named by their field rate
    let rate = RATES
        .iter()
        .find(|x| x.0 == rate)
        .map(|x| if rest.contains('i') && x.1.nominal() >= 50 { FrameRate::new(x.1.num / 2, x.1.den) } else { x.1 });
    let digits = size.trim_start_matches(|c: char| c.is_ascii_alphabetic());
    let size = match digits.split_once('x') {
        Some((w, h)) => w.parse().ok().zip(h.parse().ok()),
        None => match digits {
            "1080" => Some((1920, 1080)),
            "720" => Some((1280, 720)),
            _ => None,
        },
    };
    (rate, size)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn built_in_formats() {
        for (_, r) in RATES {
            for (w, h) in [(1920, 1080), (1280, 720), (3840, 2160), (4096, 2160)] {
                assert_eq!(parse_format_name(&format_name(r, w, h).unwrap()), (Some(r), Some((w, h))));
            }
        }
        assert_eq!(parse_format_name("FFVideoFormat1080i5994"), (Some(FrameRate::new(30000, 1001)), Some((1920, 1080))));
        assert_eq!(parse_format_name("FFVideoFormatRateUndefined"), (None, None));
        assert_eq!(format_name(FrameRate::new(24, 1), 1080, 1920), None);
        assert_eq!(color_space(&ColorTags { primaries: 1, transfer: 1, matrix: 1, ..Default::default() }), "1-1-1 (Rec. 709)");
    }
}
