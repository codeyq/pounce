//! A scene of `axml` and `chna`. References are followed as ITU-R BS.2076-2 has them: programme, contents, objects, the tracks of those, their channels. What
//! a mixer of beds and objects cannot use is left out and said.
use crate::time::{self, Time};
use crate::xml::{Element, Event, Reader};
use crate::{Block, CONTENT_KINDS, CONTENTS, Content, Item, Kind, Loudness, Scene, Speaker, common, limits, place};
use pn_base::*;
use std::collections::{HashMap, HashSet};
use std::ops::RangeInclusive;

/// Objects inside of one another, at most: a file can say anything.
const DEEP: usize = 32;
/// Channels of a pack, of an object or of a loudspeaker's names that are looked at, at most (the largest layout has 24).
const WIDE: usize = 256;

/// What was left out or not understood: every sentence once, and not more of them than somebody reads.
#[derive(Default)]
struct Notes {
    list: Vec<String>,
    more: usize,
}
impl Notes {
    fn say(&mut self, s: impl Into<String>) {
        let s = s.into();
        if self.list.contains(&s) {
        } else if self.list.len() < 100 {
            self.list.push(s);
        } else {
            self.more += 1;
        }
    }
    fn done(mut self) -> Vec<String> {
        if self.more > 0 {
            self.list.push(format!("{} more things of this kind", self.more));
        }
        self.list
    }
    /// A number that has a range: what is outside is brought to its edge, what is none is the usual one.
    fn number(&mut self, what: &str, text: Option<&str>, range: RangeInclusive<f64>, usual: f64) -> f64 {
        let Some(t) = text else { return usual };
        match t.trim().parse::<f64>() {
            Ok(v) if range.contains(&v) => v,
            Ok(v) if v.is_finite() => {
                let near = v.clamp(*range.start(), *range.end());
                self.say(format!("{what} is out of range and taken as {near}"));
                near
            }
            _ => {
                self.say(format!("{what} is not a number and taken as {usual}"));
                usual
            }
        }
    }
    /// ITU-R BS.2076-2 12: linear, or in decibels where that is said.
    fn gain(&mut self, e: Option<&Element>) -> f64 {
        let Some(e) = e else { return 1.0 };
        if !e.attr("gainUnit").is_some_and(|u| u.trim().eq_ignore_ascii_case("dB")) {
            return self.number("a gain", Some(e.text()), limits::GAIN, 1.0);
        }
        // ("-INF" is silence)
        if e.text().parse() == Ok(f64::NEG_INFINITY) {
            return 0.0;
        }
        10f64.powf(self.number("a gain in dB", Some(e.text()), -400.0..=120.0, 0.0) / 20.0)
    }
    fn time(&mut self, e: &Element, name: &str, rate: u32) -> Option<Time> {
        let t = e.attr(name)?;
        let at = time::read(t, rate);
        if at.is_none() {
            self.say(format!("a time is not readable and left out: \"{}\"", t.chars().take(40).collect::<String>()));
        }
        at
    }
}
fn flag(e: &Element, name: &str) -> bool {
    e.text_of(name).and_then(|t| t.parse::<f64>().ok()).is_some_and(|v| v != 0.0)
}
/// ITU-R BS.2076-2 6: IDs are the same in upper and lower case.
fn id(s: &str) -> String {
    s.trim().to_ascii_uppercase()
}
/// An ID of zeros stands for nothing.
fn nothing(id: &str) -> bool {
    id.bytes().skip_while(|c| *c != b'_').all(|c| matches!(c, b'_' | b'0'))
}
#[derive(Clone, Copy, PartialEq)]
enum Type {
    Speakers,
    Objects,
    Other(&'static str),
}
/// ITU-R BS.2076-2 Table 10, by the digits behind "AC_" or "AP_", which are always there.
fn type_of(id: &str) -> Type {
    match id.get(3..7) {
        Some("0001") => Type::Speakers,
        Some("0003") => Type::Objects,
        Some("0002") => Type::Other("sound in a matrix"),
        Some("0004") => Type::Other("a sound field (ambisonics)"),
        Some("0005") => Type::Other("sound for headphones (binaural)"),
        _ => Type::Other("sound of a type that is not known"),
    }
}
/// A block as it is written: its times may be missing.
struct Raw {
    at: Option<Time>,
    dur: Option<Time>,
    jump: Option<u64>,
    block: Block,
}
#[derive(Default)]
struct Channel {
    name: String,
    low: bool,
    blocks: Vec<Raw>,
    speaker: Option<Speaker>,
    /// The loudspeaker was found by its place, not by its name.
    guessed: bool,
}
#[derive(Default)]
struct Model<'a> {
    programmes: Vec<Element<'a>>,
    contents: Vec<Element<'a>>,
    /// In the order of the document.
    order: Vec<String>,
    objects: HashMap<String, Element<'a>>,
    packs: HashMap<String, Element<'a>>,
    channels: HashMap<String, Channel>,
    /// The channel of a stream, or its pack where it is coded.
    streams: HashMap<String, String>,
    /// The stream of a track.
    tracks: HashMap<String, String>,
    uids: Vec<(String, Element<'a>)>,
}
impl<'a> Model<'a> {
    fn read(axml: &'a str, rate: u32, notes: &mut Notes) -> Result<Model<'a>> {
        let mut m = Model::default();
        if axml.trim_matches(|c: char| c == '\0' || c.is_whitespace()).is_empty() {
            return Ok(m);
        }
        let mut r = Reader::new(axml);
        while let Some(event) = r.next()? {
            let Event::Open(e) = event else { continue };
            let own = |e: &Element, name: &str| id(e.attr(name).unwrap_or_default());
            match e.name {
                "audioProgramme" => m.programmes.push(r.whole(e)?),
                "audioContent" => m.contents.push(r.whole(e)?),
                "audioObject" => {
                    let (e, k) = (r.whole(e)?, m.objects.len());
                    let o = own(&e, "audioObjectID");
                    m.objects.entry(o.clone()).or_insert(e);
                    if m.objects.len() > k { m.order.push(o) } else { notes.say(format!("{o} is there twice: the first one is used")) }
                }
                "audioPackFormat" => {
                    let e = r.whole(e)?;
                    m.packs.entry(own(&e, "audioPackFormatID")).or_insert(e);
                }
                "audioChannelFormat" => {
                    let k = own(&e, "audioChannelFormatID");
                    let c = channel(&mut r, e, type_of(&k), rate, notes)?;
                    m.channels.entry(k).or_insert(c);
                }
                "audioStreamFormat" => {
                    let e = r.whole(e)?;
                    let k = own(&e, "audioStreamFormatID");
                    for t in e.all("audioTrackFormatIDRef") {
                        m.tracks.entry(id(t.text())).or_insert(k.clone());
                    }
                    if let Some(c) = e.text_of("audioChannelFormatIDRef").or(e.text_of("audioPackFormatIDRef")) {
                        m.streams.entry(k).or_insert(id(c));
                    }
                }
                "audioTrackFormat" => {
                    let e = r.whole(e)?;
                    if let Some(s) = e.text_of("audioStreamFormatIDRef") {
                        m.tracks.insert(own(&e, "audioTrackFormatID"), id(s));
                    }
                }
                "audioTrackUID" => {
                    let e = r.whole(e)?;
                    m.uids.push((own(&e, "UID"), e));
                }
                _ => {}
            }
        }
        Ok(m)
    }
    /// The channel that a track has: ITU-R BS.2088-1 8.2, `trackRef`. Without elements of its own it has the digits of its channel (ITU-R BS.2076-2 5.9).
    fn channel_of(&self, format: &str) -> Option<String> {
        if nothing(format) {
            return None;
        }
        if format.starts_with("AT_") {
            if let Some(c) = self.tracks.get(format).and_then(|s| self.streams.get(s)) {
                return Some(c.clone());
            }
        }
        Some(format!("AC_{}", format.get(3..11)?))
    }
    /// The channels of packs and of the packs in them.
    fn channels_of(&self, packs: Vec<String>) -> Vec<String> {
        let (mut open, mut seen, mut out) = (packs, HashSet::new(), vec![]);
        open.reverse();
        while let Some(p) = open.pop() {
            if seen.len() + out.len() + open.len() > WIDE || !seen.insert(p.clone()) {
                continue;
            }
            if let Some((_, c)) = fixed(&p).and_then(common::pack) {
                out.extend(c.iter().map(|c| format!("AC_000100{c:02X}")));
            } else if let Some(e) = self.packs.get(&p) {
                out.extend(e.all("audioChannelFormatIDRef").take(WIDE).map(|c| id(c.text())));
                let inner: Vec<String> = e.all("audioPackFormatIDRef").take(WIDE).map(|c| id(c.text())).collect();
                open.extend(inner.into_iter().rev());
            }
        }
        out
    }
}
/// The number of a common definition for loudspeakers (ITU-R BS.2094-1 4).
fn fixed(id: &str) -> Option<u32> {
    if type_of(id) != Type::Speakers {
        return None;
    }
    u32::from_str_radix(id.get(7..11)?, 16).ok().filter(|n| *n < 0x1000)
}
/// What is inside of an audioChannelFormat whose start tag was read.
fn channel<'a>(r: &mut Reader<'a>, e: Element<'a>, kind: Type, rate: u32, notes: &mut Notes) -> Result<Channel> {
    let mut c = Channel { name: e.attr("audioChannelFormatName").unwrap_or_default().to_string(), ..Default::default() };
    let mut first: Option<Element> = None;
    while let Some(event) = r.next()? {
        match event {
            Event::Open(e) => {
                let e = r.whole(e)?;
                match (e.name, kind) {
                    ("audioBlockFormat", Type::Objects) => c.blocks.push(block(&e, rate, notes)),
                    ("audioBlockFormat", Type::Speakers) if first.is_none() => first = Some(e),
                    ("audioBlockFormat", Type::Speakers) => {
                        notes.say(format!("the loudspeaker \"{}\" changes: it is used as it begins", c.name))
                    }
                    // ITU-R BS.2127-1 6.3: up to 120 Hz it is a channel of low frequencies
                    ("frequency", _) if e.attr("typeDefinition") == Some("lowPass") => {
                        c.low = e.text().parse().is_ok_and(|v: f64| v <= 120.0)
                    }
                    _ => {}
                }
            }
            Event::Text(_) => {}
            Event::Close => break,
        }
    }
    if let Some(e) = first {
        let b = block(&e, rate, notes);
        c.speaker = e.all("speakerLabel").take(WIDE).find_map(|l| Speaker::read(l.text()));
        if c.speaker.is_none() {
            let at = room(&e, notes);
            c.guessed = true;
            let near = || Speaker::near(b.block.azimuth, b.block.elevation);
            c.speaker = if c.low { Speaker::named("LFE") } else { Some(at.map_or_else(near, Speaker::in_room)) };
        }
        c.blocks = vec![b];
    }
    Ok(c)
}
/// The exact value of a coordinate, not its bounds.
fn axis<'b>(e: &'b Element, name: &'b str) -> Option<&'b str> {
    e.all("position").find(|p| p.attr("coordinate") == Some(name) && p.attr("bound").is_none()).map(Element::text)
}
/// The place of a block that has one in the room (ITU-R BS.2076-2 8).
fn room(e: &Element, notes: &mut Notes) -> Option<[f64; 3]> {
    axis(e, "X").or(axis(e, "Y"))?;
    Some(["X", "Y", "Z"].map(|a| notes.number("a coordinate of a room", axis(e, a), -100.0..=100.0, 0.0)))
}
fn block(e: &Element, rate: u32, notes: &mut Notes) -> Raw {
    let mut b = Block { gain: notes.gain(e.child("gain")), ..Default::default() };
    if let Some(at) = room(e, notes) {
        (b.azimuth, b.elevation, b.distance) = place::polar(at);
        let size = ["width", "depth", "height"].map(|n| notes.number("the size of an object", e.text_of(n), limits::PART, 0.0));
        (b.width, b.height, b.depth) = place::extent(b.azimuth, b.elevation, size);
    } else {
        b.azimuth = turned(notes.number("an azimuth", axis(e, "azimuth"), -720.0..=720.0, 0.0));
        b.elevation = notes.number("an elevation", axis(e, "elevation"), limits::ELEVATION, 0.0);
        b.distance = notes.number("a distance", axis(e, "distance"), limits::DISTANCE, 1.0);
        b.width = notes.number("the width of an object", e.text_of("width"), limits::ANGLE, 0.0);
        b.height = notes.number("the height of an object", e.text_of("height"), limits::ANGLE, 0.0);
        b.depth = notes.number("the depth of an object", e.text_of("depth"), limits::PART, 0.0);
    }
    b.diffuse = notes.number("the diffuseness of an object", e.text_of("diffuse"), limits::PART, 0.0);
    for (name, what) in [
        ("channelLock", "objects are not locked to the nearest loudspeaker"),
        ("objectDivergence", "objects are not divided between two places (divergence)"),
        ("screenRef", "places are not moved with the size of the screen"),
        ("headLocked", "objects do not follow the head"),
    ] {
        if flag(e, name) {
            notes.say(what);
        }
    }
    if e.child("zoneExclusion").is_some_and(|z| !z.children.is_empty()) {
        notes.say("objects are not kept out of a part of the room");
    }
    // ITU-R BS.2076-2 10.3: without a length it jumps at once
    let jump = flag(e, "jumpPosition").then(|| {
        let length = e.child("jumpPosition").and_then(|j| j.attr("interpolationLength"));
        (notes.number("the time of a move", length, 0.0..=1e6, 0.0) * rate as f64).round() as u64
    });
    Raw { at: notes.time(e, "rtime", rate), dur: notes.time(e, "duration", rate), jump, block: b }
}
fn turned(azimuth: f64) -> f64 {
    if limits::AZIMUTH.contains(&azimuth) { azimuth } else { (azimuth + 180.0).rem_euclid(360.0) - 180.0 }
}
/// What `chna` says of a channel of the file.
struct Row {
    uid: String,
    track: usize,
    format: String,
    pack: String,
}
/// ITU-R BS.2088-1 8: two counts, then 40 bytes for each UID; what is not used is zero.
fn rows(chna: &[u8], channels: usize, notes: &mut Notes) -> Vec<Row> {
    if chna.len() < 4 {
        if !chna.is_empty() {
            notes.say("the list of channels (chna) is too short and left out");
        }
        return vec![];
    }
    let n16 = |b: &[u8]| u16::from_le_bytes([b[0], b[1]]) as usize;
    let text = |b: &[u8]| id(String::from_utf8_lossy(b).split('\0').next().unwrap_or_default());
    let used = chna[4..].as_chunks::<40>().0.iter().filter(|r| n16(*r) > 0);
    let mut out = vec![];
    let mut count = 0;
    for r in used {
        count += 1;
        let track = n16(r);
        if track > channels {
            notes.say(format!("the list of channels (chna) names channel {track}, the file has {channels}"));
            continue;
        }
        out.push(Row { track: track - 1, uid: text(&r[2..14]), format: text(&r[14..28]), pack: text(&r[28..39]) });
    }
    if count != n16(&chna[2..]) {
        notes.say(format!("the list of channels (chna) says that it has {} entries, it has {count}", n16(&chna[2..])));
    }
    out
}
/// What an object takes over from what has it.
#[derive(Clone, Copy)]
struct Up {
    gain: f64,
    content: Content,
    importance: u8,
    /// Azimuth, elevation, distance.
    offset: [f64; 3],
}
struct Walk<'m, 'a> {
    m: &'m Model<'a>,
    notes: Notes,
    rows: HashMap<String, Row>,
    rate: u32,
    frames: u64,
    /// The objects that the one at hand is in.
    path: Vec<String>,
    seen: HashSet<String>,
    /// Objects that are there in place of another one.
    others: HashSet<String>,
    /// Blocks that may still be made: as a channel can be used by many objects, a small file could ask for more than there is memory.
    blocks: usize,
    items: Vec<Item>,
}
impl Walk<'_, '_> {
    fn object(&mut self, o: &str, up: Up) -> Result<()> {
        let m = self.m;
        let Some(e) = m.objects.get(o) else {
            self.notes.say(format!("{o} is named and not there"));
            return Ok(());
        };
        let name = e.attr("audioObjectName").unwrap_or_default();
        if self.path.iter().any(|p| p == o) {
            self.notes.say(format!("\"{name}\" is inside of itself: that is left out"));
            return Ok(());
        }
        if self.others.contains(o) {
            self.notes.say(format!("\"{name}\" is there to be chosen in place of another object and left out"));
            return Ok(());
        }
        if self.path.len() == DEEP {
            self.notes.say(format!("\"{name}\" and what is in it is left out: objects are more than {DEEP} deep"));
            return Ok(());
        }
        if !self.seen.insert(o.to_string()) {
            self.notes.say(format!("\"{name}\" is named more than once and heard once"));
            return Ok(());
        }
        if flag(e, "mute") {
            self.notes.say(format!("\"{name}\" is muted and left out"));
            return Ok(());
        }
        if e.child("alternativeValueSet").is_some() {
            self.notes.say(format!("\"{name}\" has other values to choose from: its own are used"));
        }
        let mut up = Up { gain: (up.gain * self.notes.gain(e.child("gain"))).clamp(*limits::GAIN.start(), *limits::GAIN.end()), ..up };
        if let Some(i) = e.attr("importance") {
            up.importance = up.importance.min(self.notes.number("an importance", Some(i), 0.0..=10.0, 10.0) as u8);
        }
        if up.content == Content::Unsaid {
            up.content = e.attr("dialogue").map_or(Content::Unsaid, |d| content(d, None));
        }
        for p in e.all("positionOffset") {
            match ["azimuth", "elevation", "distance"].iter().position(|c| p.attr("coordinate") == Some(c)) {
                Some(k) => up.offset[k] += self.notes.number("an offset", Some(p.text()), -360.0..=360.0, 0.0),
                None => self.notes.say(format!("\"{name}\" is moved along the walls of a room: that is left out")),
            }
        }
        self.sound(e, name, up)?;
        self.path.push(o.to_string());
        for inner in e.all("audioObjectIDRef") {
            self.object(&id(inner.text()), up)?;
        }
        self.path.pop();
        Ok(())
    }
    /// The tracks of an object: one bed of its loudspeakers, and an object for every other channel.
    fn sound(&mut self, e: &Element, name: &str, up: Up) -> Result<()> {
        let m = self.m;
        let start = self.notes.time(e, "start", self.rate).map_or(0, |t| t.at);
        let dur = self.notes.time(e, "duration", self.rate);
        let end = dur.map_or(self.frames, |d| start.saturating_add(d.at));
        // (two rounded times can miss the end by a sample)
        let end = if end.abs_diff(self.frames) <= 1 && dur.is_some_and(|d| !d.exact) { self.frames } else { end };
        let packs: Vec<String> = e.all("audioPackFormatIDRef").map(|p| id(p.text())).collect();
        let mut uids: Vec<String> = e.all("audioTrackUIDRef").take(WIDE + 1).map(|u| id(u.text())).collect();
        if uids.len() > WIDE {
            self.notes.say(format!("\"{name}\" has more than {WIDE} channels: the others are left out"));
            uids.truncate(WIDE);
        }
        if uids.is_empty() {
            if !packs.is_empty() {
                self.notes.say(format!("\"{name}\" has no channel of the file and is left out"));
            }
            return Ok(());
        }
        if start >= end.min(self.frames) {
            self.notes.say(format!("\"{name}\" begins behind the end and is left out"));
            return Ok(());
        }
        if end > self.frames {
            self.notes.say(format!("\"{name}\" ends behind the end of the file: it is shortened"));
        }
        let end = end.min(self.frames);
        let item = |tracks, gain: f64, kind| Item {
            name: name.to_string(),
            start,
            end,
            gain: gain.clamp(*limits::GAIN.start(), *limits::GAIN.end()),
            importance: up.importance,
            content: up.content,
            tracks,
            kind,
        };
        let asked = m.channels_of(packs);
        let mut bed: Vec<(f64, Vec<usize>, Vec<Speaker>)> = vec![];
        let mut objects: Vec<(usize, &Channel)> = vec![];
        let (mut found, mut named) = (HashSet::new(), vec![]);
        for (n, uid) in uids.iter().enumerate() {
            if nothing(uid) {
                // 5.6.2: a channel that is silent
                continue;
            }
            let Some(row) = self.rows.get(uid) else {
                self.notes.say(format!("{uid} of \"{name}\" is no channel of the file"));
                continue;
            };
            let Some(c) = m.channel_of(&row.format).or_else(|| asked.get(n).cloned()) else {
                self.notes.say(format!("channel {} of the file says nothing of its sound (\"{name}\")", row.track + 1));
                continue;
            };
            found.insert(c.clone());
            let own = m.channels.get(&c);
            let common = fixed(&c).and_then(Speaker::of_id);
            match (type_of(&c), common, own) {
                (Type::Other(what), ..) => self.notes.say(format!("\"{name}\" is {what} and left out")),
                (Type::Speakers, Some(s), _) => put(&mut bed, 1.0, row.track, s),
                (Type::Speakers, None, Some(Channel { speaker: Some(s), guessed, name: own, blocks, .. })) => {
                    if *guessed {
                        self.notes.say(format!("the loudspeaker \"{own}\" of \"{name}\" is taken as {}", s.label()));
                    }
                    put(&mut bed, blocks.first().map_or(1.0, |b| b.block.gain), row.track, *s);
                    named.push(*s);
                }
                (Type::Objects, _, Some(o)) if !o.blocks.is_empty() => objects.push((row.track, o)),
                _ => self.notes.say(format!("{c} of \"{name}\" has no place and is left out")),
            }
        }
        let missing = asked.iter().filter(|c| !found.contains(*c)).count();
        if missing > 0 && !uids.iter().any(|u| nothing(u)) {
            self.notes.say(format!("\"{name}\" has no sound for {missing} of its {} channels", asked.len()));
        }
        for (gain, tracks, mut speakers) in bed {
            one_lfe(&mut speakers, &named);
            self.items.push(item(tracks, up.gain * gain, Kind::Bed { speakers }));
        }
        let many = objects.len() > 1;
        for (n, (track, c)) in objects.into_iter().enumerate() {
            self.blocks = self.blocks.checked_sub(c.blocks.len()).context("too many objects of the model share one channel")?;
            let blocks = timed(&c.blocks, end - start, name, &mut self.notes);
            if blocks.is_empty() {
                self.notes.say(format!("\"{name}\" has no place while it is heard and is left out"));
                continue;
            }
            let blocks = blocks.into_iter().map(|b| moved(b, up.offset)).collect();
            let mut i = item(vec![track], up.gain, Kind::Object { blocks });
            if many {
                i.name = format!("{name} {}", n + 1);
            }
            self.items.push(i);
        }
        Ok(())
    }
}
/// Into the bed of this gain, which has every loudspeaker once.
fn put(beds: &mut Vec<(f64, Vec<usize>, Vec<Speaker>)>, gain: f64, track: usize, s: Speaker) {
    match beds.iter_mut().find(|b| b.0 == gain && !b.2.contains(&s)) {
        Some(b) => {
            b.1.push(track);
            b.2.push(s);
        }
        None => beds.push((gain, vec![track], vec![s])),
    }
}
/// ITU-R BS.2127-1 8.2: a layout with one channel of low frequencies calls it LFE or LFE1. It is LFE here, unless the common definition of LFE1 itself is used.
fn one_lfe(bed: &mut [Speaker], named: &[Speaker]) {
    let (one, first, second) = (Speaker::named("LFE"), Speaker::named("LFE1"), Speaker::named("LFE2"));
    if bed.iter().any(|s| Some(*s) == one || Some(*s) == second) {
        return;
    }
    if let (Some(one), Some(s)) = (one, bed.iter_mut().find(|s| Some(**s) == first && named.contains(s))) {
        *s = one;
    }
}
fn moved(b: Block, [azimuth, elevation, distance]: [f64; 3]) -> Block {
    if [azimuth, elevation, distance] == [0.0; 3] {
        return b;
    }
    Block {
        azimuth: turned(b.azimuth + azimuth),
        elevation: (b.elevation + elevation).clamp(-90.0, 90.0),
        distance: (b.distance + distance).clamp(*limits::DISTANCE.start(), *limits::DISTANCE.end()),
        ..b
    }
}
/// The blocks of an object that is heard for `len` samples, one behind the other. 5.4.1: without a start a block begins at 0, without a duration it lasts as
/// long as the object (or up to the next one).
fn timed(raw: &[Raw], len: u64, name: &str, notes: &mut Notes) -> Vec<Block> {
    let mut order: Vec<&Raw> = raw.iter().collect();
    let at = |r: &Raw| r.at.map_or(0, |t| t.at);
    order.sort_by_key(|r| at(r));
    let mut out = Vec::with_capacity(order.len());
    for (n, r) in order.iter().enumerate() {
        let from = at(r);
        if from > len || (from == len && len > 0 && r.dur.is_none_or(|d| d.at > 0)) {
            notes.say(format!("\"{name}\" has places behind its end: they are left out"));
            break;
        }
        let next = order.get(n + 1).map_or(len, |r| at(r).min(len));
        let mut end = r.dur.map_or(next, |d| from.saturating_add(d.at));
        // (two rounded times can miss the next block by a sample; exact ones mean what they say)
        let exact =
            r.at.is_none_or(|t| t.exact) && r.dur.is_none_or(|t| t.exact) && order.get(n + 1).is_none_or(|r| r.at.is_none_or(|t| t.exact));
        if !exact && end.abs_diff(next) <= 1 {
            end = next;
        }
        if end > next {
            notes.say(format!("places of \"{name}\" overlap: the later one is used"));
            end = next;
        }
        let dur = end.max(from) - from;
        out.push(Block { at: from, dur, jump: r.jump.map(|j| j.min(dur)), ..r.block });
    }
    out
}
/// ITU-R BS.2076-2 5.7.3.
fn content(dialogue: &str, kind: Option<&str>) -> Content {
    let Ok(d) = dialogue.trim().parse::<u8>() else { return Content::Unsaid };
    let k = kind.and_then(|k| k.trim().parse::<u8>().ok()).unwrap_or(0);
    let find = |k| CONTENTS.iter().find(|c| (c.1, c.2) == (d, k)).map(|c| c.0);
    find(k).or_else(|| find(0)).unwrap_or_default()
}
/// The scene of the chunks `axml` and `chna` (either can be empty) of a file with so many samples in a second, channels and samples in each. Behind it what was left
/// out or not understood, in words. XML that is none is an error.
pub fn read(axml: &str, chna: &[u8], rate: u32, channels: usize, frames: u64) -> Result<(Scene, Vec<String>)> {
    ensure!(rate > 0, "the file has no sample rate");
    let mut notes = Notes::default();
    let m = Model::read(axml, rate, &mut notes)?;
    let mut list = rows(chna, channels, &mut notes);
    if list.is_empty() && !m.uids.is_empty() {
        notes.say("there is no list of channels (chna): they are taken in the order of the model");
        list = m
            .uids
            .iter()
            .take(channels)
            .enumerate()
            .map(|(track, u)| Row { uid: u.0.clone(), track, format: String::new(), pack: String::new() })
            .collect();
    }
    // what the list does not say, the model does
    let uids: HashMap<&str, &Element> = m.uids.iter().map(|(k, e)| (k.as_str(), e)).collect();
    for r in &mut list {
        let Some(e) = uids.get(r.uid.as_str()) else { continue };
        if nothing(&r.format) {
            r.format = id(e.text_of("audioTrackFormatIDRef").or(e.text_of("audioChannelFormatIDRef")).unwrap_or_default());
        }
    }
    let mut scene = Scene { rate, frames, ..Default::default() };
    if m.objects.is_empty() {
        scene.items = by_list(&m, &list, frames, &mut notes);
        return Ok((scene, notes.done()));
    }
    let mut others = HashSet::new();
    for o in &m.order {
        if !others.contains(o) {
            others.extend(m.objects[o].all("audioComplementaryObjectIDRef").map(|c| id(c.text())).filter(|c| c != o));
        }
    }
    let blocks = m.channels.values().map(|c| c.blocks.len()).sum::<usize>() * 4 + 1_000_000;
    let rows: HashMap<String, Row> = list.into_iter().rev().map(|r| (r.uid.clone(), r)).collect();
    let mut w = Walk { m: &m, notes, rows, rate, frames, path: vec![], seen: HashSet::new(), others, blocks, items: vec![] };
    let up = Up { gain: 1.0, content: Content::Unsaid, importance: 10, offset: [0.0; 3] };
    // 5.8: the programme with the lowest ID is the one that is played
    let programme = m.programmes.iter().min_by_key(|p| id(p.attr("audioProgrammeID").unwrap_or_default()));
    for p in &m.programmes {
        if !programme.is_some_and(|q| std::ptr::eq(p, q)) {
            w.notes.say(format!("the programme \"{}\" is another one and left out", p.attr("audioProgrammeName").unwrap_or_default()));
        }
    }
    let mut contents: Vec<&Element> = vec![];
    match programme {
        Some(p) => {
            scene.name = p.attr("audioProgrammeName").unwrap_or_default().to_string();
            scene.loudness = p.child("loudnessMetadata").and_then(|l| loudness(l, &mut w.notes));
            let by: HashMap<String, &Element> =
                m.contents.iter().rev().map(|c| (id(c.attr("audioContentID").unwrap_or_default()), c)).collect();
            let mut seen = HashSet::new();
            for c in p.all("audioContentIDRef").map(|c| id(c.text())) {
                match by.get(&c) {
                    Some(e) if seen.insert(c.clone()) => contents.push(e),
                    Some(_) => {}
                    None => w.notes.say(format!("{c} is named and not there")),
                }
            }
        }
        None => contents.extend(&m.contents),
    }
    for c in &contents {
        let kind = c.child("dialogue").map_or(Content::Unsaid, |d| content(d.text(), CONTENT_KINDS.iter().find_map(|k| d.attr(k))));
        for o in c.all("audioObjectIDRef") {
            w.object(&id(o.text()), Up { content: kind, ..up })?;
        }
    }
    // 5.10.1: programmes and contents can be missing
    if m.programmes.is_empty() && m.contents.is_empty() {
        let inner: HashSet<String> = m.objects.values().flat_map(|e| e.all("audioObjectIDRef")).map(|o| id(o.text())).collect();
        for o in m.order.iter().filter(|o| !inner.contains(*o)) {
            w.object(o, up)?;
        }
    }
    scene.items = w.items;
    Ok((scene, w.notes.done()))
}
fn loudness(e: &Element, notes: &mut Notes) -> Option<Loudness> {
    let [integrated, range, max_true_peak, max_momentary, max_short] =
        crate::write::LOUDNESS.map(|n| e.text_of(n).map(|t| notes.number("a loudness", Some(t), limits::LOUDNESS, 0.0)));
    let l = Loudness { integrated, range, max_true_peak, max_momentary, max_short };
    (l != Loudness::default()).then_some(l)
}
/// A file without objects: beds of the packs that its list of channels names (ITU-R BS.2094-1 3).
fn by_list(m: &Model, list: &[Row], frames: u64, notes: &mut Notes) -> Vec<Item> {
    let mut items: Vec<(String, Item)> = vec![];
    for r in list {
        if items.len() == WIDE {
            notes.say(format!("the list of channels (chna) has more than {WIDE} beds: the others are left out"));
            break;
        }
        let c = m.channel_of(&r.format).unwrap_or_default();
        let speaker = match fixed(&c).and_then(Speaker::of_id) {
            Some(s) => s,
            None => match m.channels.get(&c).and_then(|c| c.speaker) {
                Some(s) => s,
                None => {
                    notes.say(format!("channel {} of the file is no loudspeaker and left out", r.track + 1));
                    continue;
                }
            },
        };
        let same = |(p, i): &&mut (String, Item)| *p == r.pack && matches!(&i.kind, Kind::Bed { speakers } if !speakers.contains(&speaker));
        match items.iter_mut().find(same) {
            Some((_, Item { tracks, kind: Kind::Bed { speakers }, .. })) => {
                tracks.push(r.track);
                speakers.push(speaker);
            }
            _ => {
                let name = fixed(&r.pack).and_then(common::pack).map_or("Bed", |p| p.0).to_string();
                let kind = Kind::Bed { speakers: vec![speaker] };
                items.push((
                    r.pack.clone(),
                    Item { name, start: 0, end: frames, gain: 1.0, importance: 10, content: Content::Unsaid, tracks: vec![r.track], kind },
                ));
            }
        }
    }
    items.into_iter().map(|i| i.1).filter(|_| frames > 0).collect()
}
