use super::params::{self, KeyClock};
use super::shape::{Edge, Shape, transition};
use super::{BLENDS, Frame, TICKS, can_name, rate_element};
use crate::audit::{Feature, inventory};
use crate::clock::{Clock, can_drop};
use crate::exact::LIMIT;
use crate::labels;
use crate::notes::{Notes, Outcome};
use crate::transitions::is_dissolve;
use crate::url;
use crate::walk::{Joint, joint_frames, joints, place};
use crate::xml::{self, Element};
use pn_base::*;
use pn_model::*;
use std::collections::HashMap;

/// Carried, at least in part; what a part is lost of is reported where it is written.
const CARRIED: &[Feature] = &[
    Feature::StartTimecode,
    Feature::TimelineMarkers,
    Feature::ClipMarkers,
    Feature::MarkerRanges,
    Feature::MarkerNotes,
    Feature::MarkerColors,
    Feature::InOutMarks,
    Feature::MutedTracks,
    Feature::AudioTracks,
    Feature::DisabledClips,
    Feature::ClipLabels,
    Feature::ClipNotes,
    Feature::Links,
    Feature::Titles,
    Feature::TitleStyle,
    Feature::Compounds,
    Feature::Multicams,
    Feature::Streams,
    Feature::ChannelModes,
    Feature::Speed,
    Feature::Reverse,
    Feature::Freeze,
    Feature::SpeedRamps,
    Feature::RetimeQuality,
    Feature::Position,
    Feature::Zoom,
    Feature::Rotation,
    Feature::Anchor,
    Feature::Crop,
    Feature::CropSoftness,
    Feature::Opacity,
    Feature::Blend,
    Feature::Scaling,
    Feature::TransformKeys,
    Feature::CropKeys,
    Feature::OpacityKeys,
    Feature::VolumeKeys,
    Feature::PanKeys,
    Feature::EasedKeys,
    Feature::HoldKeys,
    Feature::Volume,
    Feature::Pan,
    Feature::VideoFades,
    Feature::Dissolves,
    Feature::Wipes,
    Feature::OtherTransitions,
    Feature::AudioCrossfades,
    Feature::TransitionPlacement,
    Feature::SubFrameEdits,
];
const MAX_NEST: usize = 16;
/// Scaling mode that the format has no uniform scale for.
const STRETCH: i32 = 2;

pub(crate) fn write(p: &Project, s: &Sequence, notes: &mut Notes) -> Result<Vec<u8>> {
    inventory(p, s, true).report(CARRIED, Outcome::Dropped, notes);
    let mut w = Writer { p, notes, files: HashMap::new(), sequences: HashMap::new(), path: vec![], clips: 0 };
    let root = Element::new("xmeml").attr("version", 5).with(w.sequence(s, None)?);
    let (bytes, bad) = xml::write(&root, Some("xmeml"));
    if bad > 0 {
        w.notes.add_many(Outcome::Approximated, "characters that XML cannot hold", bad, &s.name);
    }
    Ok(bytes)
}
/// Where a clip item stands, for links.
#[derive(Clone, Debug)]
struct Spot {
    id: String,
    audio: bool,
    track: usize,
    index: usize,
}
struct Writer<'a> {
    p: &'a Project,
    notes: &'a mut Notes,
    files: HashMap<Id, usize>,
    /// Timelines already written, per multicam angle.
    sequences: HashMap<(Id, Option<u32>), usize>,
    path: Vec<Id>,
    clips: usize,
}
/// One clip as one or two (stereo) items.
struct Planned<'a> {
    clip: &'a Clip,
    index: usize,
    spots: Vec<Spot>,
}
impl Writer<'_> {
    fn sequence(&mut self, s: &Sequence, angle: Option<u32>) -> Result<Element> {
        ensure!(!self.path.contains(&s.id), "timeline '{}' contains itself", s.name);
        ensure!(self.path.len() < MAX_NEST, "timelines are nested deeper than {MAX_NEST}");
        let next = self.sequences.len() + 1;
        if let Some(n) = self.sequences.get(&(s.id, angle)) {
            return Ok(Element::new("sequence").attr("id", format!("sequence-{n}")));
        }
        self.sequences.insert((s.id, angle), next);
        if !can_name(s.rate) {
            self.notes.approximated("a frame rate that xmeml cannot name", format!("{}: {}", s.name, s.rate));
        }
        self.path.push(s.id);
        let frame = |t: Time| s.rate.to_frame_round(t);
        // plan first: links name items that come later
        let mut links: HashMap<Id, Vec<Spot>> = HashMap::new();
        let video: Vec<Vec<Planned>> = s.video.iter().enumerate().map(|(i, t)| self.plan(t, &[i + 1], &mut links)).collect();
        let mut audio: Vec<(Vec<Planned>, usize)> = vec![];
        let mut lanes = 0;
        for t in &s.audio {
            let width = t.clips.iter().map(|c| self.channels(c).len()).max().unwrap_or(1).max(1);
            let numbers: Vec<usize> = (1..=width).map(|n| lanes + n).collect();
            lanes += width;
            audio.push((self.plan(t, &numbers, &mut links), width));
        }
        let mut vtracks = vec![];
        for (i, (t, plan)) in s.video.iter().zip(&video).enumerate() {
            let mut e = self.track(s, t, plan, 0, &links)?;
            e.push(Element::leaf("enabled", upper(!t.muted && angle.is_none_or(|a| a as usize == i))));
            e.push(Element::leaf("locked", upper(t.locked)));
            vtracks.push(e);
        }
        let mut atracks = vec![];
        for (i, (t, (plan, width))) in s.audio.iter().zip(&audio).enumerate() {
            for lane in 0..*width {
                let mut e = self.track(s, t, plan, lane, &links)?;
                e.set("currentExplodedTrackIndex", lane);
                e.set("totalExplodedTrackCount", width);
                e.set("premiereTrackType", if *width > 1 { "Stereo" } else { "Mono" });
                e.push(Element::leaf("enabled", upper(!t.muted && angle.is_none_or(|a| a as usize == i))));
                e.push(Element::leaf("locked", upper(t.locked)));
                e.push(Element::leaf("outputchannelindex", lane % 2 + 1));
                atracks.push(e);
            }
        }
        self.path.pop();
        let group = |i: usize| {
            Element::new("group")
                .with(Element::leaf("index", i))
                .with(Element::leaf("numchannels", 1))
                .with(Element::leaf("downmix", 0))
                .with(Element::new("channel").with(Element::leaf("index", i)))
        };
        let media = Element::new("media")
            .with(
                Element::new("video")
                    .with(Element::new("format").with(picture(s.rate, s.width, s.height).with(Element::leaf("colordepth", 24))))
                    .with_all(vtracks),
            )
            .with(
                Element::new("audio")
                    .with(Element::leaf("numOutputChannels", 2))
                    .with(
                        Element::new("format").with(
                            Element::new("samplecharacteristics")
                                .with(Element::leaf("depth", 16))
                                .with(Element::leaf("samplerate", s.sample_rate)),
                        ),
                    )
                    .with(Element::new("outputs").with(group(1)).with(group(2)))
                    .with_all(atracks),
            );
        let clock = Clock::of(s);
        let mark = |t: Option<Time>| t.map_or(-1, frame);
        Ok(Element::new("sequence")
            .attr("id", format!("sequence-{next}"))
            .with(Element::leaf("name", &s.name))
            .with(Element::leaf("duration", frame(s.duration())))
            .with(rate_element(s.rate))
            .with(Element::leaf("in", mark(s.mark_in)))
            .with(Element::leaf("out", mark(s.mark_out)))
            .with(media)
            .with(timecode(s.rate, clock.start, clock.drop, ""))
            .with_all(s.markers.iter().map(|m| marker(m, frame(m.t), frame(m.dur)))))
    }
    /// Media channels each item of an audio clip takes, counted over all streams of the media; one entry for picture.
    fn channels(&mut self, c: &Clip) -> Vec<usize> {
        let streams: Vec<u32> = self
            .p
            .media_item(c.media)
            .filter(|_| c.kind == ClipKind::Media)
            .map_or(vec![2], |m| m.info.audio.iter().map(|a| a.channels.max(1)).collect());
        // (what is nested is one stream, whichever track of an angle is heard of it)
        let stream = if c.kind == ClipKind::Media { c.stream as usize } else { 0 };
        let base: usize = streams.iter().take(stream).map(|c| *c as usize).sum();
        let own = streams.get(stream).copied().unwrap_or(2) as usize;
        match c.channel_mode {
            1 => vec![base + 1],
            2 => vec![base + 2],
            0 | 3 if own == 1 => vec![base + 1],
            0 | 3 => {
                if c.channel_mode == 3 {
                    self.notes.approximated("mono mixes: written as stereo", &c.name);
                } else if own > 2 {
                    self.notes.approximated("sound of more than two channels: the first two are written", &c.name);
                }
                vec![base + 1, base + 2]
            }
            n => vec![base + 1 + (n - 4) as usize],
        }
    }
    fn plan<'s>(&mut self, t: &'s Track, numbers: &[usize], links: &mut HashMap<Id, Vec<Spot>>) -> Vec<Planned<'s>> {
        let audio = t.kind == TrackKind::Audio;
        let mut counts = vec![0; numbers.len()];
        let mut out = vec![];
        for (index, clip) in t
            .clips
            .iter()
            .enumerate()
            .filter(|(_, c)| !matches!(c.kind, ClipKind::Generator | ClipKind::Adjustment | ClipKind::Comp) && !(audio && c.kind == ClipKind::Title))
        {
            let width = if audio { self.channels(clip).len() } else { 1 };
            let mut spots = vec![];
            for (lane, count) in counts.iter_mut().enumerate().take(width) {
                self.clips += 1;
                *count += 1;
                spots.push(Spot { id: format!("clipitem-{}", self.clips), audio, track: numbers[lane], index: *count });
            }
            // the two items of a stereo clip belong together even when nothing else is linked
            let key = if clip.link != 0 { clip.link } else { clip.id };
            links.entry(key).or_default().extend(spots.iter().cloned());
            out.push(Planned { clip, index, spots });
        }
        out
    }
    fn track(&mut self, s: &Sequence, t: &Track, plan: &[Planned], lane: usize, links: &HashMap<Id, Vec<Spot>>) -> Result<Element> {
        let here = |i: usize| plan.iter().any(|p| p.index == i && p.spots.len() > lane);
        // the second item of a stereo clip repeats what the first one reported
        let mut quiet = Notes::default();
        let edges: Vec<Edge> =
            joints(t).iter().filter_map(|j| self.edge(s, t, j, here, if lane == 0 { None } else { Some(&mut quiet) })).collect();
        let mut e = Element::new("track");
        for p in plan.iter().filter(|p| p.spots.len() > lane) {
            let head = edges.iter().find(|x| x.right == Some(p.index));
            let tail = edges.iter().find(|x| x.left == Some(p.index));
            e.extend(head.map(|h| transition(h, s.rate, t.kind == TrackKind::Audio)));
            let shape = Shape::of(s, p.clip, head, tail);
            e.push(match p.clip.kind {
                ClipKind::Title => self.title(s, t, p.clip, &shape, &p.spots[lane], links),
                _ => self.clip(s, t, p, &shape, lane, links)?,
            });
            e.extend(tail.filter(|x| x.right.is_none()).map(|x| transition(x, s.rate, t.kind == TrackKind::Audio)));
        }
        Ok(e)
    }
    /// A transition in frames between the items that are written, shortened to the source frames that exist: the format cannot point before
    /// the first one or behind the last.
    fn edge<'t>(
        &mut self,
        s: &Sequence,
        t: &'t Track,
        j: &Joint<'t>,
        here: impl Fn(usize) -> bool,
        quiet: Option<&mut Notes>,
    ) -> Option<Edge<'t>> {
        let (mut before, mut after) = joint_frames(j, s.rate);
        let (left, right) = (j.left.filter(|l| here(*l)), j.right.filter(|r| here(*r)));
        let at = t.clips.get(right.or(left)?).map_or(String::new(), |c| place(s, t, c));
        if let (Some(l), Some(r)) = (left, right) {
            let (room_before, room_after) = (self.head_room(s, &t.clips[r]), self.tail_room(s, &t.clips[l]));
            if before > room_before || after > room_after {
                (before, after) = (before.min(room_before), after.min(room_after));
                let notes = quiet.unwrap_or(self.notes);
                if before + after <= 0 {
                    notes.dropped("transitions without source frames", &at);
                } else {
                    notes.approximated("transitions without enough source frames: shortened", &at);
                }
            }
        }
        if ![crate::transitions::AUDIO_FADE, "wipe", "dip_to_color", "push"].contains(&&*j.tr.kind) && !is_dissolve(&j.tr.kind) {
            self.notes.approximated("transitions that other applications may not know", &at);
        }
        (before + after > 0).then(|| Edge { cut: s.rate.to_frame_round(j.at), before, after, tr: j.tr, left, right })
    }
    /// Timeline frames of source in front of the clip.
    fn head_room(&self, s: &Sequence, c: &Clip) -> i64 {
        let src = if c.reverse { self.length(c).unwrap_or_default() - c.src_in - c.source_span() } else { c.src_in };
        self.room(s, c, src)
    }
    /// Timeline frames of source behind the clip.
    fn tail_room(&self, s: &Sequence, c: &Clip) -> i64 {
        let src = if c.reverse { c.src_in } else { self.length(c).unwrap_or(LIMIT) - c.src_in - c.source_span() };
        self.room(s, c, src)
    }
    fn room(&self, s: &Sequence, c: &Clip, src: Time) -> i64 {
        // stills, titles and ramps (whose graph can be extended) have no end
        let endless = !c.has_source() || c.freeze || c.remap.len() > 1 || self.p.media_item(c.media).is_some_and(|m| m.info.is_still());
        if endless { i64::MAX / 4 } else { s.rate.to_frame(src.max(Time::ZERO).mul_f64(1.0 / c.speed)) }
    }
    fn length(&self, c: &Clip) -> Option<Time> {
        match c.kind {
            ClipKind::Media => self.p.media_item(c.media).map(|m| file_length(m)),
            _ => self.p.seq(c.sequence).map(|n| n.duration()),
        }
        .filter(|l| l.0 > 0)
    }
    fn clip(
        &mut self,
        s: &Sequence,
        t: &Track,
        p: &Planned,
        shape: &Shape,
        lane: usize,
        links: &HashMap<Id, Vec<Spot>>,
    ) -> Result<Element> {
        let c = p.clip;
        let audio = t.kind == TrackKind::Audio;
        let at = place(s, t, c);
        let nested = self.p.seq(c.sequence).filter(|_| c.is_nested()).cloned();
        let media = self.p.media_item(c.media).filter(|_| c.kind == ClipKind::Media).cloned();
        let length = self.length(c).unwrap_or_default();
        let time = shape.source(s, c, length, &at, self.notes);
        let mut e = Element::new("clipitem").attr("id", &p.spots[lane].id);
        if audio {
            e.set("premiereChannelType", if p.spots.len() > 1 { "stereo" } else { "mono" });
        }
        if let Some(m) = &media {
            let n = self.file_number(m.id).0;
            e.push(Element::leaf("masterclipid", format!("masterclip-{n}")));
        }
        e.extend([
            Element::leaf("name", &c.name),
            Element::leaf("enabled", upper(c.enabled)),
            Element::leaf("duration", time.duration),
            rate_element(s.rate),
            Element::leaf("start", shape.start),
            Element::leaf("end", shape.end),
            Element::leaf("in", time.first),
            Element::leaf("out", time.first + shape.frames),
        ]);
        if let Some(t) = time.ticks {
            let len = s.rate.from_frame(shape.frames).0 as i128 * TICKS;
            e.extend([Element::leaf("pproTicksIn", t), Element::leaf("pproTicksOut", t + len)]);
        }
        if !audio {
            e.push(Element::leaf("alphatype", "none"));
            e.push(Element::leaf("compositemode", self.blend(c, &at)));
        }
        match (&media, &nested) {
            (Some(m), _) => e.push(self.file(m)),
            (None, Some(n)) => {
                if c.kind == ClipKind::Multicam {
                    self.notes.approximated("multicam clips: written as nested timelines that show the chosen angle", &at);
                    if audio && c.stream != 0 {
                        self.notes.approximated("recorded tracks of multicam clips: the first one is written", &at);
                    }
                }
                e.push(self.sequence(n, (c.kind == ClipKind::Multicam).then_some(c.angle))?)
            }
            _ => {}
        }
        if audio || c.stream != 0 {
            let index = if audio { self.channels(c).get(lane).copied().unwrap_or(1) } else { c.stream as usize + 1 };
            e.push(
                Element::new("sourcetrack")
                    .with(Element::leaf("mediatype", if audio { "audio" } else { "video" }))
                    .with(Element::leaf("trackindex", index)),
            );
        }
        e.extend(shape.retime(c, &time, audio, &at, self.notes));
        let size =
            media.as_ref().and_then(|m| m.info.video.first()).map(|v| (v.width, v.height)).or(nested.as_ref().map(|n| (n.width, n.height)));
        let mode = c.video.float(schemas::clip_video(), "fit", Time::ZERO) as i32;
        if mode == STRETCH {
            self.notes.approximated("stretched scaling: written as fitted", &at);
        }
        let frame = Frame::new((s.width, s.height), size, mode);
        let clock = KeyClock { rate: s.rate, zero: time.first + shape.lead, origin: c.key_origin };
        e.extend(params::filters(c, audio, &frame, clock, &at, self.notes));
        e.extend(c.markers.iter().map(|m| marker(m, clock.zero + s.rate.to_frame_round(m.t - c.key_origin), s.rate.to_frame_round(m.dur))));
        Self::tags(&mut e, c, links);
        Ok(e)
    }
    fn blend(&mut self, c: &Clip, at: &str) -> &'static str {
        let schema = schemas::clip_video();
        let id = schemas::BLEND_MODES.get(c.video.float(schema, "blend", c.key_origin) as usize).copied().unwrap_or("normal");
        match BLENDS.iter().find(|b| b.0 == id) {
            Some(b) => b.1,
            None => {
                self.notes.dropped(&format!("blend mode '{id}'"), at);
                "normal"
            }
        }
    }
    /// Note, label and links.
    fn tags(e: &mut Element, c: &Clip, links: &HashMap<Id, Vec<Spot>>) {
        if !c.note.is_empty() {
            e.push(Element::new("comments").with(Element::leaf("clipcommenta", &c.note)));
        }
        if let Some(l) = labels::premiere(c.label) {
            e.push(Element::new("labels").with(Element::leaf("label2", l)));
        }
        let group = links.get(&if c.link != 0 { c.link } else { c.id }).map_or(&[][..], |g| g);
        for l in group.iter().filter(|_| group.len() > 1) {
            let mut x = Element::new("link")
                .with(Element::leaf("linkclipref", &l.id))
                .with(Element::leaf("mediatype", if l.audio { "audio" } else { "video" }))
                .with(Element::leaf("trackindex", l.track))
                .with(Element::leaf("clipindex", l.index));
            if l.audio {
                x.push(Element::leaf("groupindex", 1));
            }
            e.push(x);
        }
    }
    /// Number of a media file and whether it is new.
    fn file_number(&mut self, id: Id) -> (usize, bool) {
        let next = self.files.len() + 1;
        match self.files.get(&id) {
            Some(n) => (*n, false),
            None => (next, true),
        }
    }
    fn file(&mut self, m: &MediaItem) -> Element {
        let (n, new) = self.file_number(m.id);
        let mut e = Element::new("file").attr("id", format!("file-{n}"));
        if !new {
            return e;
        }
        self.files.insert(m.id, n);
        let i = &m.info;
        let rate = media_rate(m, FrameRate::new(30, 1));
        e.push(Element::leaf("name", &m.name));
        if !m.path.is_empty() {
            e.push(Element::leaf("pathurl", url::from_path_localhost(&m.path)));
        }
        e.push(rate_element(rate));
        e.push(Element::leaf("duration", rate.to_frame_round(i.duration)));
        if let Some(tc) = i.start_tc {
            e.push(timecode(i.tc_rate.unwrap_or(rate), tc, i.drop_frame, &i.reel));
        } else if !i.reel.is_empty() {
            e.push(timecode(rate, 0, false, &i.reel));
        }
        let video = i.video.iter().map(|v| Element::new("video").with(picture(v.rate, v.width, v.height)));
        let audio = i.audio.iter().map(|a| {
            Element::new("audio")
                .with(
                    Element::new("samplecharacteristics")
                        .with(Element::leaf("depth", if a.bit_depth > 0 { a.bit_depth } else { 16 }))
                        .with(Element::leaf("samplerate", a.sample_rate)),
                )
                .with(Element::leaf("channelcount", a.channels.max(1)))
        });
        e.push(Element::new("media").with_all(video).with_all(audio));
        e
    }
    fn title(&mut self, s: &Sequence, t: &Track, c: &Clip, shape: &Shape, spot: &Spot, links: &HashMap<Id, Vec<Spot>>) -> Element {
        let at = place(s, t, c);
        let mut e = Element::new("generatoritem").attr("id", &spot.id);
        e.extend([
            Element::leaf("name", &c.name),
            Element::leaf("enabled", upper(c.enabled)),
            Element::leaf("duration", shape.frames),
            rate_element(s.rate),
            Element::leaf("start", shape.start),
            Element::leaf("end", shape.end),
            Element::leaf("in", 0),
            Element::leaf("out", shape.frames),
            Element::leaf("anamorphic", "FALSE"),
            Element::leaf("alphatype", "black"),
            Element::leaf("compositemode", self.blend(c, &at)),
        ]);
        e.push(super::params::title(c, s, &at, self.notes));
        let frame = Frame::new((s.width, s.height), None, 0);
        let clock = KeyClock { rate: s.rate, zero: shape.lead, origin: c.key_origin };
        e.extend(params::filters(c, false, &frame, clock, &at, self.notes));
        e.extend(c.markers.iter().map(|m| marker(m, clock.zero + s.rate.to_frame_round(m.t - c.key_origin), s.rate.to_frame_round(m.dur))));
        Self::tags(&mut e, c, links);
        e
    }
}
pub(super) fn upper(b: bool) -> &'static str {
    if b { "TRUE" } else { "FALSE" }
}
pub(super) fn media_rate(m: &MediaItem, fallback: FrameRate) -> FrameRate {
    m.info.video.first().map(|v| v.rate).filter(|r| r.num > 0 && r.den > 0).unwrap_or(fallback)
}
/// Length of a file as its `duration` element says it.
fn file_length(m: &MediaItem) -> Time {
    let r = media_rate(m, FrameRate::new(30, 1));
    let r = super::read_rate(&rate_element(r)).unwrap_or(r);
    r.from_frame(media_rate(m, FrameRate::new(30, 1)).to_frame_round(m.info.duration))
}
fn picture(rate: FrameRate, w: u32, h: u32) -> Element {
    Element::new("samplecharacteristics")
        .with(rate_element(rate))
        .with(Element::leaf("width", w))
        .with(Element::leaf("height", h))
        .with(Element::leaf("anamorphic", "FALSE"))
        .with(Element::leaf("pixelaspectratio", "square"))
        .with(Element::leaf("fielddominance", "none"))
}
fn timecode(rate: FrameRate, frame: i64, drop: bool, reel: &str) -> Element {
    let drop = drop && can_drop(rate);
    let mut e = Element::new("timecode")
        .with(rate_element(rate))
        .with(Element::leaf("string", rate.timecode(frame, drop)))
        .with(Element::leaf("frame", frame))
        .with(Element::leaf("displayformat", if drop { "DF" } else { "NDF" }));
    if !reel.is_empty() {
        e.push(Element::new("reel").with(Element::leaf("name", reel)));
    }
    e
}
fn marker(m: &Marker, at: i64, frames: i64) -> Element {
    let mut e = Element::new("marker")
        .with(Element::leaf("comment", &m.note))
        .with(Element::leaf("name", &m.name))
        .with(Element::leaf("in", at))
        .with(Element::leaf("out", if frames > 0 { at + frames } else { -1 }));
    if let Some([r, g, b]) = labels::rgb(m.color) {
        e.push(Element::leaf("pproColor", u32::from_le_bytes([r, g, b, 255])));
    }
    e
}
