use super::adjust::{self, Local, Sizes};
use super::lanes::{Merge, offset_cut};
use super::resources::{Resources, asset_start};
use super::retime::{conform, retime};
use super::{AUDIO_CROSSFADE, FcpxmlVersion, title};
use crate::audit::{Feature, inventory};
use crate::exact::secs;
use crate::notes::{Notes, Outcome};
use crate::transitions::{self, display_name, is_dissolve};
use crate::walk::{Joint, Piece, pieces, place};
use crate::xml::{self, Element, Node};
use pn_base::*;
use pn_model::*;
use std::collections::HashMap;

const CARRIED: &[Feature] = &[
    Feature::TimelineNotes,
    Feature::StartTimecode,
    Feature::TimelineMarkers,
    Feature::ClipMarkers,
    Feature::ClipNotes,
    Feature::MarkerRanges,
    Feature::MarkerNotes,
    Feature::Chapters,
    Feature::Subtitles,
    Feature::MutedTracks,
    Feature::SoundTrackNames,
    Feature::SubtitleTrackNames,
    Feature::AudioTracks,
    Feature::DisabledClips,
    Feature::Links,
    Feature::Titles,
    Feature::TitleStyle,
    Feature::TitleStroke,
    Feature::TitleShadow,
    Feature::Compounds,
    Feature::Multicams,
    Feature::Streams,
    Feature::ChannelModes,
    Feature::Speed,
    Feature::Reverse,
    Feature::Freeze,
    Feature::SpeedRamps,
    Feature::RetimeQuality,
    Feature::PitchFollowsSpeed,
    Feature::Position,
    Feature::Zoom,
    Feature::Rotation,
    Feature::Anchor,
    Feature::Flip,
    Feature::Crop,
    Feature::Opacity,
    Feature::Blend,
    Feature::Scaling,
    Feature::FadeCurves,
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
    Feature::AudioFades,
    Feature::Dissolves,
    Feature::Wipes,
    Feature::OtherTransitions,
    Feature::AudioCrossfades,
    Feature::TransitionPlacement,
    Feature::SubFrameEdits,
];
const MAX_NEST: usize = 16;

pub(crate) fn write(p: &Project, s: &Sequence, version: FcpxmlVersion, notes: &mut Notes) -> Result<Vec<u8>> {
    inventory(p, s, true).report(CARRIED, Outcome::Dropped, notes);
    // a role says what a track is for; a name that says more is lost
    for s in crate::walk::timelines(p, s.id) {
        for (i, t) in s.audio.iter().enumerate().filter(|(_, t)| !t.name.is_empty() && t.name != s.track_label(t.id)) {
            let role = role(t, i);
            let same = role.split('.').next().is_some_and(|r| r != "dialogue" && r.eq_ignore_ascii_case(&t.name));
            if !same || t.clips.is_empty() {
                notes.dropped("names of audio tracks", format!("{} '{}'", s.track_label(t.id), t.name));
            }
        }
    }
    let mut w = Writer { p, res: Resources::default(), media: HashMap::new(), styles: 0, path: vec![], notes };
    let sequence = w.sequence(s)?;
    let project = Element::new("project").attr("name", &s.name).with(sequence);
    let event = Element::new("event").attr("name", "Pounce").with(project);
    let Writer { res, notes, .. } = w;
    let root = Element::new("fcpxml").attr("version", version.text()).with(res.into_element()).with(Element::new("library").with(event));
    let (bytes, bad) = xml::write(&root, Some("fcpxml"));
    if bad > 0 {
        notes.add_many(Outcome::Approximated, "characters that XML cannot hold", bad, &s.name);
    }
    Ok(bytes)
}
/// A story element that anchored items can still be put into, at their place among its children.
struct Built {
    e: Element,
    /// Children that come after the anchored ones.
    after: Vec<Element>,
    /// Element time of its first frame.
    start: Time,
}
/// An item anchored to the primary storyline, its `offset` still open.
struct Anchored {
    at: Time,
    e: Element,
}
struct Writer<'a> {
    p: &'a Project,
    res: Resources,
    /// Compound media by timeline.
    media: HashMap<Id, String>,
    styles: usize,
    path: Vec<Id>,
    notes: &'a mut Notes,
}
impl Writer<'_> {
    fn sequence(&mut self, s: &Sequence) -> Result<Element> {
        let layout = match s.sample_rate {
            32_000 => "32k",
            44_100 => "44.1k",
            48_000 => "48k",
            88_200 => "88.2k",
            96_000 => "96k",
            176_400 => "176.4k",
            192_000 => "192k",
            _ => {
                self.notes.approximated("sample rate that FCPXML cannot name: 48 kHz is written", &s.name);
                "48k"
            }
        };
        let e = self.timed("sequence", s).attr("audioLayout", "stereo").attr("audioRate", layout);
        let e = if s.notes.is_empty() { e } else { e.with(Element::leaf("note", &s.notes)) };
        Ok(e.with(Element::new("spine").with_all(self.story(s)?)))
    }
    /// An element with the format and timecode of a timeline.
    fn timed(&mut self, name: &str, s: &Sequence) -> Element {
        let color = match self.p.color_of(s).output.as_str() {
            o if o.contains("pq") => "9-16-9 (Rec. 2020 PQ)",
            o if o.contains("hlg") => "9-18-9 (Rec. 2020 HLG)",
            o if o.starts_with("rec709") => "1-1-1 (Rec. 709)",
            _ => "",
        };
        let format = self.res.format(Some(s.rate), s.width, s.height, color);
        Element::new(name)
            .attr("format", format)
            .attr("duration", secs(s.duration()))
            .attr("tcStart", secs(s.start_tc))
            .attr("tcFormat", if s.drop_frame { "DF" } else { "NDF" })
    }
    /// Children of the primary storyline.
    fn story(&mut self, s: &Sequence) -> Result<Vec<Element>> {
        ensure!(!self.path.contains(&s.id), "timeline '{}' contains itself", s.name);
        ensure!(self.path.len() < MAX_NEST, "timelines are nested deeper than {MAX_NEST}");
        self.path.push(s.id);
        let merge = Merge::of(self.p, s);
        for at in merge.lost_links(s) {
            self.notes.dropped("links between clips that are not parts of one source", at);
        }
        for (at, some) in merge.short(s) {
            match some {
                true => self.notes.approximated("transitions without enough source frames: shortened", at),
                false => self.notes.dropped("transitions without source frames", at),
            }
        }
        for at in merge.gained_links(s) {
            self.notes.approximated("sound that is not linked to the picture of the same source: reads back linked", at);
        }
        let mut anchored = vec![];
        for (i, t) in s.video.iter().enumerate().skip(1) {
            self.lane(s, t, i as i64, &merge, &mut anchored)?;
        }
        for (i, t) in s.audio.iter().enumerate() {
            self.lane(s, t, -(i as i64) - 1, &merge, &mut anchored)?;
        }
        for (i, t) in s.subs.iter().enumerate() {
            self.captions(s, t, (s.video.len().max(1) + i) as i64, &mut anchored);
        }
        anchored.sort_by_key(|a| a.at);
        let mut markers: Vec<&Marker> = s.markers.iter().collect();
        markers.sort_by_key(|m| m.t);
        if !markers.is_empty() {
            self.notes.add_many(Outcome::Approximated, "timeline markers: attached to the clip under them", markers.len(), &s.name);
        }
        for m in markers.iter().filter(|m| m.chapter.is_some() && !m.name.trim().is_empty() && m.name.trim() != m.title()) {
            self.notes.approximated("chapters: a title, the name of the marker is left out", &m.name);
        }
        // the storyline reaches as far as anything attached to it
        let frame = s.rate.frame_dur();
        let end = anchored
            .last()
            .map(|a| a.at + frame)
            .into_iter()
            .chain(markers.last().map(|m| m.t + frame))
            .chain([s.duration()])
            .max()
            .unwrap_or_default();
        let blank = Track::default();
        let track = s.video.first().map_or(&blank, |t| &**t);
        let joints = merge.joints(s, track);
        let mut pieces = pieces(track);
        if track.end() < end {
            pieces.push(Piece::Gap { start: track.end(), dur: end - track.end() });
        }
        let mut out = vec![];
        let mut anchored = anchored.into_iter().peekable();
        let mut markers = markers.into_iter().peekable();
        let count = pieces.len();
        for (n, piece) in pieces.into_iter().enumerate() {
            let (start, dur, mut b, clip) = match piece {
                Piece::Gap { start, dur } => (start, dur, gap(dur), None),
                Piece::Clip(i, c) => {
                    out.extend(
                        joints
                            .iter()
                            .filter(|j| j.right == Some(i))
                            .map(|j| self.transition(s, track, j, s.start_tc, merge.head.contains(&c.id), true)),
                    );
                    (c.start, c.dur, self.clip(s, track, 0, c, &merge)?.unwrap_or_else(|| gap(c.dur)), Some(i))
                }
            };
            b.e.attrs.insert(1.min(b.e.attrs.len()), ("offset".into(), secs(s.start_tc + start)));
            let last = n + 1 == count;
            while let Some(a) = anchored.next_if(|a| last || a.at < start + dur) {
                let mut e = a.e;
                e.set("offset", secs(b.start + (a.at - start)));
                b.e.push(e);
            }
            let mut marks = vec![];
            while let Some(m) = markers.next_if(|m| last || m.t < start + dur) {
                marks.push(marker(m, b.start + (m.t - start), frame));
            }
            b.after.splice(0..0, marks);
            out.push(b.e.with_all(b.after));
            if let Some(i) = clip {
                let c = &track.clips[i];
                out.extend(
                    joints
                        .iter()
                        .filter(|j| j.left == Some(i) && j.right.is_none())
                        .map(|j| self.transition(s, track, j, s.start_tc, merge.tail.contains(&c.id), true)),
                );
            }
        }
        self.path.pop();
        Ok(out)
    }
    /// Clips of a connected track; those joined by transitions form a storyline of their own.
    fn lane(&mut self, s: &Sequence, t: &Track, lane: i64, merge: &Merge, out: &mut Vec<Anchored>) -> Result<()> {
        let here: Vec<usize> =
            (0..t.clips.len()).filter(|i| !merge.merged.contains(&t.clips[*i].id) && has_element(&t.clips[*i], t.kind)).collect();
        let present = |i: Option<usize>| i.is_none_or(|i| here.binary_search(&i).is_ok());
        let joints: Vec<Joint> = merge.joints(s, t).into_iter().filter(|j| present(j.left) && present(j.right)).collect();
        let picture = lane > 0;
        let mut at = 0;
        while at < here.len() {
            let mut end = at + 1;
            while end < here.len() && joints.iter().any(|j| j.left == Some(here[end - 1]) && j.right == Some(here[end])) {
                end += 1;
            }
            let run = &here[at..end];
            at = end;
            let first = t.clips[run[0]].start;
            let joined = joints.iter().any(|j| j.right.is_some_and(|r| run.contains(&r)) || j.left.is_some_and(|l| run.contains(&l)));
            let mut children = vec![];
            for &i in run {
                let c = &t.clips[i];
                children.extend(
                    joints
                        .iter()
                        .filter(|j| j.right == Some(i))
                        .map(|j| self.transition(s, t, j, -first, merge.head.contains(&c.id), picture)),
                );
                if let Some(mut b) = self.clip(s, t, lane, c, merge)? {
                    if joined {
                        b.e.set("offset", secs(c.start - first));
                    }
                    children.push(b.e.with_all(b.after));
                }
                children.extend(
                    joints
                        .iter()
                        .filter(|j| j.left == Some(i) && j.right.is_none())
                        .map(|j| self.transition(s, t, j, -first, merge.tail.contains(&c.id), picture)),
                );
            }
            if joined {
                out.push(Anchored { at: first, e: Element::new("spine").attr("lane", lane).with_all(children) });
            } else {
                out.extend(children.into_iter().map(|mut e| {
                    e.set("lane", lane);
                    Anchored { at: first, e }
                }));
            }
        }
        Ok(())
    }
    fn transition(&mut self, s: &Sequence, t: &Track, j: &Joint, base: Time, sound: bool, picture: bool) -> Element {
        let dissolve = Transition { kind: transitions::DISSOLVE.into(), ..Default::default() };
        let own = transitions::final_cut(j.tr);
        let (video, uid) = own.or_else(|| transitions::final_cut(&dissolve)).unwrap_or_default();
        let name = if picture { video } else { "Audio Crossfade" };
        let mut e =
            Element::new("transition").attr("name", name).attr("offset", secs(base + j.start())).attr("duration", secs(j.before + j.after));
        if picture {
            if !is_dissolve(&j.tr.kind) {
                let at = j.right.or(j.left).map_or(String::new(), |i| place(s, t, &t.clips[i]));
                let what = match own {
                    Some(_) => format!(
                        "transitions other than dissolves: {} becomes Final Cut's {video} with its own settings",
                        display_name(&j.tr.kind)
                    ),
                    None => format!("transitions other than dissolves: {} becomes a cross dissolve", display_name(&j.tr.kind)),
                };
                self.notes.approximated(&what, at);
            }
            let r = self.res.effect(video, uid);
            e.push(Element::new("filter-video").attr("ref", r).attr("name", video));
        }
        if !picture || sound {
            let r = self.res.effect("Audio Crossfade", AUDIO_CROSSFADE);
            e.push(Element::new("filter-audio").attr("ref", r).attr("name", "Audio Crossfade"));
        }
        e
    }
    fn captions(&mut self, s: &Sequence, t: &Track, lane: i64, out: &mut Vec<Anchored>) {
        let han = t.clips.iter().any(|c| c.gen_params.text("text").chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)));
        let name: String = t.name.chars().filter(|c| !".?".contains(*c)).collect();
        let name = if name.trim().is_empty() || t.name == s.track_label(t.id) { "iTT".into() } else { name };
        let role = format!("{name}?captionFormat=ITT.{}", if han { "zh-Hans" } else { "en" });
        if t.muted {
            self.notes.approximated("hidden tracks: their clips are disabled", &t.name);
        }
        for c in &t.clips {
            let style = self.style();
            let mut e = Element::new("caption")
                .attr("lane", lane)
                .attr("name", c.gen_params.text("text").replace('\n', " "))
                .attr("start", "3600s")
                .attr("duration", secs(c.dur));
            e = e.attr_if(!c.enabled || t.muted, "enabled", 0).attr("role", &role).with_all(title::write_caption(c, &style));
            annotate(&mut e, &c.note);
            out.push(Anchored { at: c.start, e });
        }
    }
    fn style(&mut self) -> String {
        self.styles += 1;
        format!("ts{}", self.styles)
    }

    // ---- clips
    /// None: nothing the format has an element for.
    fn clip(&mut self, s: &Sequence, t: &Track, lane: i64, c: &Clip, merge: &Merge) -> Result<Option<Built>> {
        let at = place(s, t, c);
        let sound: &[(usize, &Clip)] = merge.sound.get(&c.id).map_or(&[], |l| l);
        let audio = t.kind == TrackKind::Audio;
        if t.muted {
            self.notes.approximated("hidden or muted tracks: their clips are disabled", &t.name);
        }
        let on = c.enabled && !t.muted;
        let track = if audio { (-lane - 1) as usize } else { 0 };
        let mut b = match c.kind {
            ClipKind::Media => match self.p.media_item(c.media).cloned() {
                Some(m) => self.asset(s, c, &m, audio, sound, role(t, track), &at),
                None => return Ok(None),
            },
            ClipKind::Title if !audio => self.title(s, c, &at),
            ClipKind::Compound | ClipKind::Multicam => self.nested(s, c, audio, sound, &at)?,
            _ => return Ok(None),
        };
        b.e = b.e.attr_if(!on, "enabled", 0);
        annotate(&mut b.e, &c.note);
        if sound.iter().any(|(_, a)| !a.note.is_empty() && a.note != c.note) {
            self.notes.dropped("notes of sound clips that are part of a picture clip", &at);
        }
        Ok(Some(b))
    }
    fn local(&self, s: &Sequence, c: &Clip, start: Time) -> Local {
        Local { start, origin: c.key_origin, frame: s.rate.frame_dur() }
    }
    fn markers(&self, s: &Sequence, c: &Clip, start: Time) -> Vec<Element> {
        c.markers.iter().map(|m| marker(m, start + (m.t - c.key_origin), s.rate.frame_dur())).collect()
    }
    fn asset(&mut self, s: &Sequence, c: &Clip, m: &MediaItem, audio: bool, sound: &[(usize, &Clip)], role: String, at: &str) -> Built {
        let id = self.res.asset(m, self.notes);
        let still = m.info.is_still();
        let rate = m.info.video.first().map(|v| v.rate).filter(|r| r.num > 0 && r.den > 0 && !still);
        // sound decides about pitch
        let pitch = sound.first().map_or(c.preserve_pitch || !audio, |x| x.1.preserve_pitch);
        let time = retime(c, if still { Time::ZERO } else { asset_start(m) }, m.info.duration, pitch, at, self.notes);
        let mut e = Element::new(if still { "video" } else { "asset-clip" })
            .attr("ref", id)
            .attr("name", &c.name)
            .attr("start", secs(time.start))
            .attr("duration", secs(c.dur));
        let split = sound.first().map(|x| x.1).filter(|a| offset_cut(c, a).is_some());
        if !still {
            let (has_video, has_audio) = (m.info.has_video(), m.info.has_audio());
            if audio && has_video {
                e.set("srcEnable", "audio");
            } else if !audio && has_audio && sound.is_empty() {
                e.set("srcEnable", "video");
            }
            if let Some(a) = split {
                e.set("audioStart", secs(time.start + (a.start - c.start)));
                e.set("audioDuration", secs(a.dur));
            }
            let named = sound.first().map(|(i, _)| *i);
            if audio || named.is_some() {
                e.set("audioRole", named.map_or(role.clone(), |i| s.audio.get(i).map_or(role.clone(), |t| self::role(t, i))));
            }
            if m.info.drop_frame {
                e.set("tcFormat", "DF");
            }
            e.extend(conform(rate, s.rate, c.retime, time.map.is_some()));
        }
        e.extend(time.map);
        let size = m.info.video.first().map(|v| (v.width, v.height));
        if !audio {
            let mode = c.video.float(schemas::clip_video(), "fit", Time::ZERO) as i32;
            e.extend(adjust::video(c, &Sizes::new((s.width, s.height), size, mode), self.local(s, c, time.start), at, self.notes));
        }
        if still {
            return Built { e, after: self.markers(s, c, time.start), start: time.start };
        }
        let heard: Vec<(String, &Clip)> = if audio {
            vec![(role, c)]
        } else {
            sound.iter().map(|(i, a)| (s.audio.get(*i).map_or(String::new(), |t| self::role(t, *i)), *a)).collect()
        };
        let streams: Vec<u32> = m.info.audio.iter().map(|a| a.channels.max(1)).collect();
        let simple = heard.len() == 1 && streams.len() == 1 && heard[0].1.channel_mode == 0;
        let mut after = self.markers(s, c, time.start);
        for (role, a) in &heard {
            let local = Local { start: time.start + (a.start - c.start), origin: a.key_origin, frame: s.rate.frame_dur() };
            let levels = adjust::audio(a, local, at, self.notes);
            if simple {
                e.extend(levels);
            } else {
                after.push(
                    Element::new("audio-channel-source").attr("srcCh", self.channels(a, &streams, at)).attr("role", role).with_all(levels),
                );
            }
        }
        if !simple && !heard.is_empty() {
            // channels nobody listens to
            for ch in unused(&streams, &heard.iter().map(|h| h.1).collect::<Vec<_>>()) {
                after.push(Element::new("audio-channel-source").attr("srcCh", ch).attr("enabled", 0));
            }
        }
        Built { e, after, start: time.start }
    }
    fn channels(&mut self, a: &Clip, streams: &[u32], at: &str) -> String {
        if a.channel_mode == 3 {
            self.notes.approximated("mono mixes: written as all channels", at);
        }
        channel_list(a, streams).iter().map(|c| c.to_string()).collect::<Vec<_>>().join(", ")
    }
    fn title(&mut self, s: &Sequence, c: &Clip, at: &str) -> Built {
        let (effect, style) = (self.res.title(), self.style());
        let e = Element::new("title")
            .attr("ref", effect)
            .attr("name", &c.name)
            .attr("start", "3600s")
            .attr("duration", secs(c.dur))
            .attr("role", "titles.titles-1");
        let start = Time::SECOND * 3600;
        let mut e = e.with_all(title::write(c, (s.width, s.height), &style, at, self.notes));
        e.extend(adjust::video(c, &Sizes::new((s.width, s.height), None, 0), self.local(s, c, start), at, self.notes));
        Built { e, after: self.markers(s, c, start), start }
    }
    fn nested(&mut self, s: &Sequence, c: &Clip, audio: bool, sound: &[(usize, &Clip)], at: &str) -> Result<Built> {
        let n = self.p.seq(c.sequence).with_context(|| format!("no timeline with id {}", c.sequence))?.clone();
        let multicam = c.kind == ClipKind::Multicam;
        if (audio || !sound.is_empty()) && n.audio.iter().all(|t| t.clips.is_empty()) {
            self.notes.dropped("sound clips of nested timelines that have no sound", at);
        }
        let id = self.compound(&n, multicam)?;
        let pitch = sound.first().map_or(c.preserve_pitch || !audio, |x| x.1.preserve_pitch);
        let time = retime(c, n.start_tc, n.duration(), pitch, at, self.notes);
        let mut e = Element::new(if multicam { "mc-clip" } else { "ref-clip" })
            .attr("ref", id)
            .attr("name", &c.name)
            .attr("start", secs(time.start))
            .attr("duration", secs(c.dur));
        match (audio, sound.is_empty()) {
            (true, _) => e.set("srcEnable", "audio"),
            (false, true) => e.set("srcEnable", "video"),
            _ => {}
        }
        e.extend(time.map);
        let mut picture = vec![];
        if !audio {
            let mode = c.video.float(schemas::clip_video(), "fit", Time::ZERO) as i32;
            picture = adjust::video(
                c,
                &Sizes::new((s.width, s.height), Some((n.width, n.height)), mode),
                self.local(s, c, time.start),
                at,
                self.notes,
            );
        }
        let heard = if audio { Some(c) } else { sound.first().map(|x| x.1) };
        if multicam && heard.is_some_and(|a| a.stream != 0) {
            self.notes.approximated("recorded tracks of multicam clips: the first one is written", at);
        }
        let levels = heard.map_or(vec![], |a| adjust::audio(a, self.local(s, a, time.start), at, self.notes));
        if multicam {
            e.extend(levels);
            let source =
                |angle: u32, what: &str| Element::new("mc-source").attr("angleID", format!("angle-{}", angle + 1)).attr("srcEnable", what);
            let a = heard.map(|a| a.angle);
            match (audio, a) {
                (true, _) => e.push(source(c.angle, "audio")),
                (false, Some(a)) if a == c.angle => e.push(source(a, "all").with_all(picture)),
                (false, a) => {
                    e.push(source(c.angle, "video").with_all(picture));
                    e.extend(a.map(|a| source(a, "audio")));
                }
            }
        } else {
            e.extend(picture);
            e.extend(levels);
        }
        Ok(Built { e, after: self.markers(s, c, time.start), start: time.start })
    }
    /// The media resource of a nested timeline.
    fn compound(&mut self, n: &Sequence, multicam: bool) -> Result<String> {
        if let Some(id) = self.media.get(&n.id) {
            return Ok(id.clone());
        }
        let (slot, id) = self.res.reserve();
        self.media.insert(n.id, id.clone());
        let content = if multicam { self.multicam(n)? } else { self.sequence(n)? };
        self.res.fill(slot, Element::new("media").attr("id", &id).attr("name", &n.name).with(content));
        Ok(id)
    }
    fn multicam(&mut self, n: &Sequence) -> Result<Element> {
        let mut e = self.timed("multicam", n);
        if n.sample_rate != 48_000 {
            self.notes.dropped("sample rate of a multicam timeline", &n.name);
        }
        if !n.markers.is_empty() {
            self.notes.add_many(Outcome::Dropped, "markers of a multicam timeline", n.markers.len(), &n.name);
        }
        if n.subs.iter().any(|t| !t.clips.is_empty()) {
            self.notes.dropped("captions of a multicam timeline", &n.name);
        }
        for i in 0..n.video.len().max(n.audio.len()) {
            // an angle is a storyline of its picture track with the sound track of the same number
            let angle = Sequence {
                video: n.video.get(i).cloned().into_iter().collect(),
                audio: n.audio.get(i).cloned().into_iter().collect(),
                subs: vec![],
                markers: vec![],
                start_tc: Time::ZERO,
                ..n.clone()
            };
            let name = n.video.get(i).map_or(String::new(), |t| t.name.clone());
            let name = if name.is_empty() { format!("Angle {}", i + 1) } else { name };
            e.push(Element::new("mc-angle").attr("name", name).attr("angleID", format!("angle-{}", i + 1)).with_all(self.story(&angle)?));
        }
        Ok(e)
    }
}
/// Kinds of clips the format has elements for; the others are reported by the inventory.
fn has_element(c: &Clip, kind: TrackKind) -> bool {
    match c.kind {
        ClipKind::Media | ClipKind::Compound | ClipKind::Multicam => true,
        ClipKind::Title => kind != TrackKind::Audio,
        ClipKind::Generator | ClipKind::Adjustment | ClipKind::Comp => false,
    }
}
fn gap(dur: Time) -> Built {
    Built { e: Element::new("gap").attr("name", "Gap").attr("start", "0s").attr("duration", secs(dur)), after: vec![], start: Time::ZERO }
}
/// A note comes after what a title says and before everything else.
fn annotate(e: &mut Element, note: &str) {
    if !note.is_empty() {
        let at = e.elements().take_while(|c| ["param", "text", "text-style-def"].contains(&c.name.as_str())).count();
        e.nodes.insert(at, Node::Element(Element::leaf("note", note)));
    }
}
fn marker(m: &Marker, at: Time, frame: Time) -> Element {
    let (kind, value) = if m.chapter.is_some() { ("chapter-marker", m.title()) } else { ("marker", &*m.name) };
    let e = Element::new(kind).attr("start", secs(at)).attr("duration", secs(m.dur.max(frame))).attr("value", value);
    let e = e.attr_if(!m.note.is_empty(), "note", &m.note);
    match &m.chapter {
        Some(c) => e.attr("posterOffset", secs(c.thumb)),
        None => e,
    }
}
/// "dialogue.dialogue-1": what the track is for and which track it is.
pub(super) fn role(t: &Track, index: usize) -> String {
    let name = t.name.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    let main = if has(&["music", "音乐", "配乐"]) {
        "music"
    } else if has(&["effect", "sfx", "fx", "foley", "ambien", "音效", "环境"]) {
        "effects"
    } else {
        "dialogue"
    };
    format!("{main}.{main}-{}", index + 1)
}
/// One-based channels a clip plays, counted over all streams of the media.
fn channel_list(a: &Clip, streams: &[u32]) -> Vec<u32> {
    let base: u32 = streams.iter().take(a.stream as usize).sum();
    let own = streams.get(a.stream as usize).copied().unwrap_or(2);
    match a.channel_mode {
        0 | 3 => (base + 1..=base + own).collect(),
        n @ (1 | 2) => vec![base + n as u32],
        n => vec![base + 1 + (n as u32 - 4)],
    }
}
fn unused(streams: &[u32], heard: &[&Clip]) -> Vec<u32> {
    let used: Vec<u32> = heard.iter().flat_map(|a| channel_list(a, streams)).collect();
    (1..=streams.iter().sum::<u32>()).filter(|c| !used.contains(c)).collect()
}
