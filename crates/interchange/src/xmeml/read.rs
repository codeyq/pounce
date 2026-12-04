use super::links::{finish, join_stereo, link_groups};
use super::params::{self, KeyClock};
use super::span::{Over, Remap, Span, over};
use super::{BLENDS, Frame, TICKS, read_rate};
use crate::build::{Cut, Draft, Import};
use crate::clock::{can_drop, parse_label};
use crate::exact::{bounded, frame_time, from_units};
use crate::media::Source;
use crate::xml::{self, Element};
use crate::{labels, transitions, url};
use pn_base::*;
use pn_model::*;
use std::collections::{HashMap, VecDeque};

pub(crate) fn read(bytes: &[u8], imp: &mut Import) -> Result<()> {
    let root = xml::parse(bytes)?;
    ensure!(root.name == "xmeml", "the root element is <{}>, not <xmeml>", root.name);
    let mut defs = HashMap::new();
    index(&root, &mut defs);
    let mut main = vec![];
    timelines(&root, &mut main);
    ensure!(!main.is_empty(), "the document contains no sequence");
    let mut r = Reader { imp, defs, sequences: HashMap::new(), files: HashMap::new(), todo: VecDeque::new() };
    for e in main {
        r.sequence(e, true);
        // what lies in it, however deep: one after the other, not one within the other
        while let Some((handle, e, main)) = r.todo.pop_front() {
            r.content(handle, e, main)
        }
    }
    Ok(())
}
/// Full definitions of everything that can be referred to by id.
fn index<'a>(e: &'a Element, out: &mut HashMap<(&'a str, &'a str), &'a Element>) {
    for c in e.elements() {
        if let (Some(id), true, "file" | "sequence") = (c.get("id"), c.elements().next().is_some(), c.name.as_str()) {
            out.entry((c.name.as_str(), id)).or_insert(c);
        }
        index(c, out);
    }
}
/// Sequences of the document itself, not those nested in clips.
fn timelines<'a>(e: &'a Element, out: &mut Vec<&'a Element>) {
    for c in e.elements() {
        match c.name.as_str() {
            "sequence" => out.push(c),
            "project" | "children" | "bin" => timelines(c, out),
            _ => {}
        }
    }
}

/// What a `file` element says.
#[derive(Clone, Default)]
struct File {
    source: Source,
    size: Option<(u32, u32)>,
    /// Channels per audio stream.
    channels: Vec<u32>,
    length: Time,
}
pub(super) enum Ref {
    Id(String),
    /// Audio, track, clip (one-based).
    Spot(bool, usize, usize),
}
pub(super) struct Item {
    pub clip: Clip,
    pub id: String,
    /// One-based channel of the media, audio only.
    pub channel: usize,
    /// Streams of the media, audio only.
    pub channels: Vec<u32>,
    pub links: Vec<Ref>,
    pub group: Option<i64>,
}
#[derive(Default)]
pub(super) struct Lane {
    pub items: Vec<Item>,
    pub cuts: Vec<Cut>,
    pub muted: bool,
    pub locked: bool,
    /// Index and count of the tracks one track was split into.
    pub part: Option<(i64, i64)>,
}
struct Reader<'a, 'x, 'b> {
    imp: &'a mut Import<'b>,
    defs: HashMap<(&'x str, &'x str), &'x Element>,
    sequences: HashMap<String, Id>,
    files: HashMap<String, File>,
    /// Sequences that have their handle and are read next.
    todo: VecDeque<(Id, &'x Element, bool)>,
}
/// The timeline that is being read.
#[derive(Copy, Clone)]
struct Scope {
    rate: FrameRate,
    size: (u32, u32),
    /// Written by Premiere, whose nested clips count their center from the top left.
    premiere: bool,
}
impl<'x> Reader<'_, 'x, '_> {
    fn sequence(&mut self, e: &'x Element, main: bool) -> Id {
        let id = e.get("id").unwrap_or("");
        if let Some(h) = self.sequences.get(id).copied() {
            if main {
                self.imp.mark_main(h);
            }
            return h;
        }
        let e = self.defs.get(&("sequence", id)).copied().unwrap_or(e);
        let handle = self.imp.reserve();
        if !id.is_empty() {
            self.sequences.insert(id.into(), handle);
        }
        self.todo.push_back((handle, e, main));
        handle
    }
    fn content(&mut self, handle: Id, e: &'x Element, main: bool) {
        let mut d = Draft { main, ..Default::default() };
        d.seq = self.settings(e);
        if main && !self.imp.opts.name.is_empty() {
            d.seq.name = self.imp.opts.name.clone();
        }
        let premiere = e.attrs.iter().any(|a| a.0.starts_with("MZ.") || a.0.starts_with("TL."));
        let scope = Scope { rate: d.seq.rate, size: (d.seq.width, d.seq.height), premiere };
        let media = |kind: &str| e.path(&["media"]).and_then(|m| m.child(kind));
        let video: Vec<Lane> = media("video").into_iter().flat_map(|v| v.all("track")).map(|t| self.lane(t, scope, false)).collect();
        let audio: Vec<Lane> = media("audio").into_iter().flat_map(|a| a.all("track")).map(|t| self.lane(t, scope, true)).collect();
        let links = link_groups(&video, &audio);
        let audio = join_stereo(audio);
        d.video = video.into_iter().map(|l| finish(l, TrackKind::Video, &links)).collect();
        d.audio = audio.into_iter().map(|l| finish(l, TrackKind::Audio, &links)).collect();
        self.imp.set(handle, d);
    }
    fn settings(&mut self, e: &Element) -> Sequence {
        let name = e.value("name").unwrap_or("Sequence").to_string();
        let rate = e.child("rate").or_else(|| e.path(&["media", "video", "format", "samplecharacteristics", "rate"])).and_then(read_rate);
        if rate.is_none() {
            self.imp.notes.assumed("no frame rate in the sequence: the project's is used", &name);
        }
        let rate = rate.unwrap_or(self.imp.rate);
        let picture = e.path(&["media", "video", "format", "samplecharacteristics"]);
        let size = picture.and_then(|p| Some((u32::try_from(p.integer("width")?).ok()?, u32::try_from(p.integer("height")?).ok()?)));
        let (width, height) = size.unwrap_or(self.imp.size);
        if picture.and_then(|p| p.value("pixelaspectratio")).is_some_and(|p| !p.eq_ignore_ascii_case("square")) {
            self.imp.notes.dropped("pixel aspect ratio of the sequence", &name);
        }
        let sample_rate = e
            .path(&["media", "audio", "format", "samplecharacteristics"])
            .and_then(|s| s.integer("samplerate"))
            .and_then(|r| u32::try_from(r).ok())
            .unwrap_or(48_000);
        let mark = |k: &str| e.integer(k).filter(|f| *f >= 0).and_then(|f| frame_time(rate, f));
        let mut s = Sequence { name, rate, width, height, sample_rate, mark_in: mark("in"), mark_out: mark("out"), ..Default::default() };
        if let Some(tc) = e.child("timecode") {
            let own = tc.child("rate").and_then(read_rate).unwrap_or(rate);
            s.drop_frame = tc.value("displayformat") == Some("DF") && can_drop(rate);
            let frame = tc.integer("frame").or_else(|| parse_label(own, tc.value("string")?, s.drop_frame));
            s.start_tc = frame.filter(|f| *f >= 0).and_then(|f| frame_time(rate, f)).unwrap_or_default();
        }
        s.markers = e.all("marker").filter_map(|m| self.marker(m, rate, 0, Time::ZERO)).collect();
        s
    }
    fn marker(&mut self, e: &Element, rate: FrameRate, zero: i64, origin: Time) -> Option<Marker> {
        let at = e.integer("in")?;
        let t = frame_time(rate, at.checked_sub(zero)?)?;
        let dur = e.integer("out").filter(|o| *o > at).and_then(|o| frame_time(rate, o - at)).unwrap_or_default();
        let rgb = match (e.value("pproColor").and_then(|c| c.parse::<u32>().ok()), e.child("color")) {
            (Some(c), _) => Some([c.to_le_bytes()[0], c.to_le_bytes()[1], c.to_le_bytes()[2]]),
            (None, Some(c)) => Some(["red", "green", "blue"].map(|k| c.number(k).unwrap_or(0.0).clamp(0.0, 255.0) as u8)),
            _ => None,
        };
        let color = rgb.map_or(LabelColor::None, labels::nearest);
        if rgb.is_some_and(|c| labels::rgb(color) != Some(c)) {
            self.imp.notes.approximated("marker colors: the nearest label color is used", e.value("name").unwrap_or(""));
        }
        Some(Marker {
            t: origin + t,
            dur,
            name: e.value("name").unwrap_or("").into(),
            note: e.value("comment").unwrap_or("").into(),
            color,
            ..Default::default()
        })
    }

    // ---- tracks
    fn lane(&mut self, e: &'x Element, scope: Scope, audio: bool) -> Lane {
        let part =
            e.get("currentExplodedTrackIndex").and_then(|i| Some((i.parse().ok()?, e.get("totalExplodedTrackCount")?.parse().ok()?)));
        let mut lane = Lane { muted: e.flag("enabled") == Some(false), locked: e.flag("locked") == Some(true), part, ..Default::default() };
        let row: Vec<&Element> =
            e.elements().filter(|c| ["clipitem", "generatoritem", "transitionitem"].contains(&c.name.as_str())).collect();
        let joints: Vec<Option<Over>> = (0..row.len()).map(|i| over(&row, i)).collect();
        for (i, c) in row.iter().enumerate() {
            let name = c.value("name").unwrap_or("");
            if c.name == "transitionitem" {
                match &joints[i] {
                    Some(o) => lane.cuts.extend(self.transition(c, o, scope, audio)),
                    None => self.imp.notes.dropped("a transition without start and end", name),
                }
                continue;
            }
            let before = i.checked_sub(1).and_then(|j| joints[j].as_ref());
            let after = joints.get(i + 1).and_then(|j| j.as_ref());
            match Span::of(c, before, after) {
                Some(span) => lane.items.extend(self.item(c, span, scope, audio)),
                None => self.imp.notes.dropped("a clip without a usable position", name),
            }
        }
        lane
    }
    fn transition(&mut self, e: &Element, o: &Over, scope: Scope, audio: bool) -> Option<Cut> {
        let effect = e.child("effect");
        let name = effect.and_then(|x| x.value("effectid").or(x.value("name"))).or(e.value("name")).unwrap_or("Cross Dissolve");
        // the ids of audio crossfades are internal names
        let name = if name.starts_with("KGAudioTrans") { "Cross Fade" } else { name };
        let (tr, same) = transitions::from_name(name, audio);
        let time = |f: i64| frame_time(scope.rate, f);
        let (start, cut, end) = (time(o.start)?, time(o.cut)?, time(o.end)?);
        if !same {
            self.imp.notes.approximated("an unknown transition: the nearest known one is used", format!("'{name}' at {}", cut.clock()));
        }
        Some(Cut { at: cut, before: cut - start, after: end - cut, tr, told: false })
    }

    // ---- clips
    fn item(&mut self, e: &'x Element, span: Span, scope: Scope, audio: bool) -> Option<Item> {
        let name = e.value("name").unwrap_or("").to_string();
        let at = format!("'{name}' at frame {}", span.start);
        let (start, end) = (frame_time(scope.rate, span.start)?, frame_time(scope.rate, span.end)?);
        let mut c = Clip { name, enabled: e.flag("enabled") != Some(false), start, dur: end - start, ..Default::default() };
        c.label =
            e.child("labels").and_then(|l| l.value("label2").or(l.value("label"))).and_then(labels::from_premiere).unwrap_or_default();
        c.note = note(e);
        let rate = e.child("rate").and_then(read_rate).unwrap_or(scope.rate);
        let mut item =
            Item { clip: Clip::default(), id: e.get("id").unwrap_or("").into(), channel: 0, channels: vec![], links: vec![], group: None };
        for l in e.all("link") {
            let spot = || {
                Some(Ref::Spot(
                    l.value("mediatype") == Some("audio"),
                    usize::try_from(l.integer("trackindex")?).ok()?,
                    usize::try_from(l.integer("clipindex")?).ok()?,
                ))
            };
            item.links.extend(l.value("linkclipref").map(|r| Ref::Id(r.into())).or_else(spot));
            item.group = item.group.or(l.integer("groupindex"));
        }
        let effects: Vec<&Element> = e
            .all("filter")
            .filter(|f| f.flag("enabled") != Some(false))
            .filter_map(|f| f.child("effect"))
            .filter(|x| x.value("pproBypass") != Some("true"))
            .collect();
        let mut size = None;
        let mut nested = false;
        // frame of the filters at the first visible frame
        let mut zero = span.first;
        if e.name == "generatoritem" {
            self.generator(e, &mut c, scope, &at)?;
        } else if let Some(text) = graphic(&effects) {
            c.kind = ClipKind::Title;
            c.gen_params.set_text("text", &text);
            self.imp.notes.approximated("Premiere graphics: only their text is read", &at);
        } else if e.child("file").is_none() && e.child("sequence").is_none() {
            self.imp.notes.dropped("clips without a file (multiclips, offline effects)", &at);
            return None;
        } else {
            let mut length = Time::ZERO;
            let mut source = None;
            if let Some(n) = e.child("sequence") {
                c.kind = ClipKind::Compound;
                c.sequence = self.sequence(n, false);
                nested = true;
                let def = n.get("id").and_then(|id| self.defs.get(&("sequence", id)).copied()).unwrap_or(n);
                let r = def.child("rate").and_then(read_rate).unwrap_or(scope.rate);
                length = def.integer("duration").and_then(|d| frame_time(r, d)).unwrap_or_default();
                let picture = def.path(&["media", "video", "format", "samplecharacteristics"]);
                size = picture.and_then(|p| Some((u32::try_from(p.integer("width")?).ok()?, u32::try_from(p.integer("height")?).ok()?)));
                item.channels = vec![2];
            } else if let Some(f) = e.child("file") {
                let file = self.file(f, e);
                (length, size) = (file.length, file.size);
                item.channels = file.channels.clone();
                source = Some(file.source);
            }
            zero = self.place_source(&mut c, e, &span, rate, scope.rate, length, &effects, &at);
            if audio {
                item.channel = e
                    .path(&["sourcetrack"])
                    .and_then(|t| t.integer("trackindex"))
                    .and_then(|i| usize::try_from(i).ok())
                    .unwrap_or(1)
                    .clamp(1, 1024);
            } else if let Some(i) =
                e.path(&["sourcetrack"]).filter(|t| t.value("mediatype") == Some("video")).and_then(|t| t.integer("trackindex"))
            {
                c.stream = i.clamp(1, 64) as u32 - 1;
            }
            if let Some(s) = source {
                self.attach(&mut c, s, &mut item, audio);
            }
        }
        if !audio {
            let mode = e.value("compositemode").unwrap_or("normal").to_ascii_lowercase();
            match BLENDS.iter().find(|b| b.1 == mode).and_then(|b| schemas::BLEND_MODES.iter().position(|m| *m == b.0)) {
                Some(i) => drop(c.video.set_f(schemas::clip_video(), "blend", i as f32)),
                None => self.imp.notes.dropped(&format!("composite mode '{mode}'"), &at),
            }
        }
        let frame = Frame::new(scope.size, size, 0);
        let clock = KeyClock { rate, zero, origin: Time::ZERO };
        let top_left = nested && (scope.premiere || half_up_left(&effects));
        let moved = effects.iter().any(|x| x.value("effectid").is_some_and(|i| i.eq_ignore_ascii_case("basic")));
        for x in &effects {
            let id = x.value("effectid").or(x.value("name")).unwrap_or("").to_ascii_lowercase();
            if id == "timeremap" || id == "time remap" || id == "graphicandtype" {
                continue;
            }
            if !params::apply(x, &mut c, audio, &frame, clock, top_left, &at, &mut self.imp.notes) {
                self.imp.notes.dropped(&format!("filter '{}'", x.value("name").unwrap_or(&id)), &at);
            }
        }
        // without a motion filter a clip is shown pixel for pixel
        if !audio && !moved && frame.scale != 1.0 && c.has_source() {
            let z = (1.0 / frame.scale) as f32;
            let _ = c.video.set(schemas::clip_video(), "zoom", [z, z, 0.0, 0.0], None);
            self.imp.notes.assumed("clips of another size without scale: shown at 100 % of their own pixels", &at);
        }
        c.markers = e.all("marker").filter_map(|m| self.marker(m, rate, zero, Time::ZERO)).collect();
        item.clip = c;
        Some(item)
    }
    /// None = nothing to show (a slug).
    fn generator(&mut self, e: &Element, c: &mut Clip, scope: Scope, at: &str) -> Option<()> {
        let Some(effect) = e.child("effect") else {
            self.imp.notes.dropped("a generator without an effect", at);
            return None;
        };
        c.kind = ClipKind::Title;
        if params::read_title(effect, c, scope.size.1, at, &mut self.imp.notes) {
            return Some(());
        }
        let id = effect.value("effectid").or(effect.value("name")).unwrap_or("");
        if id.eq_ignore_ascii_case("slug") {
            return None;
        }
        let same = |s: &&ParamSchema| {
            s.id.eq_ignore_ascii_case(id) || s.en.eq_ignore_ascii_case(id) || (id.to_lowercase().contains("color") && s.id == "solid")
        };
        match schemas::GENERATORS.iter().find(same) {
            Some(g) => {
                (c.kind, c.generator) = (ClipKind::Generator, g.id.into());
                self.imp.notes.approximated(&format!("generator '{id}': its settings are the defaults"), at);
            }
            None => {
                self.imp.notes.dropped(&format!("generator '{id}'"), at);
                return None;
            }
        }
        Some(())
    }
    /// Source, speed and ramp of a clip; returns the filter frame of its first visible frame.
    fn place_source(
        &mut self,
        c: &mut Clip,
        e: &Element,
        span: &Span,
        own: FrameRate,
        seq: FrameRate,
        length: Time,
        effects: &[&Element],
        at: &str,
    ) -> i64 {
        let remap = Remap::of(effects);
        c.retime = if remap.blend { RetimeMode::Blend } else { RetimeMode::Nearest };
        let shown = span.end - span.start;
        // in and out count in the item's rate, or in the timeline's when that is what fits
        let taken = span.last - span.first;
        let rate =
            if own != seq && (taken - shown).abs() <= 1 && (own.from_frame(taken) - seq.from_frame(shown)).abs() > own.frame_dur() * 2 {
                seq
            } else {
                own
            };
        let first = frame_time(rate, span.first).unwrap_or_default();
        // the exact time, when it is the same one; what transitions cover is cut off as in the frames
        let cut_off = first - frame_time(rate, span.raw_first).unwrap_or_default();
        let ticks = e.value("pproTicksIn").and_then(|t| t.parse::<i128>().ok()).and_then(|t| t.checked_add(cut_off.0 as i128 * TICKS));
        let ticks = ticks.filter(|t| bounded(t / TICKS).is_some_and(|t| (t - first).abs() <= rate.frame_dur()));
        if remap.variable && remap.graph.len() > 1 {
            let src = |v: f64| from_units(v, rate.num as i64, rate.den as i64).unwrap_or_default();
            let same = remap.graph.iter().all(|g| g.1 == remap.graph[0].1);
            if same {
                (c.freeze, c.src_in) = (true, src(remap.graph[0].1));
                return span.first;
            }
            c.remap = remap
                .graph
                .iter()
                .filter_map(|g| Some(RemapPoint { t: frame_time(rate, g.0 - span.first)?, src: src(g.1), interp: Interp::Linear, ..Default::default() }))
                .collect();
            c.src_in = c.source_time(c.start).max(Time::ZERO);
            return span.first;
        }
        let speed = remap.speed.abs();
        if speed == 0.0 {
            (c.freeze, c.src_in) = (true, first);
            return span.first;
        }
        (c.speed, c.reverse) = (speed, remap.reverse || remap.speed < 0.0);
        // a range as long as the source it reads is in source frames, not in retimed ones
        let in_source = speed != 1.0 && (taken as f64 - shown as f64 * speed).abs() <= 1.5 && (taken - shown).abs() > 1;
        let factor = if in_source { 1.0 } else { speed };
        let src = ticks.map_or(first.mul_f64(factor), |t| from_ticks(t, factor));
        c.src_in = src;
        if c.reverse {
            let used = c.source_span();
            if length.0 <= 0 && !in_source {
                self.imp.notes.assumed("length of a reversed source is unknown: its in point is read forward", at);
            } else if !in_source {
                c.src_in = length - src - used;
            }
        }
        span.first
    }
    fn attach(&mut self, c: &mut Clip, mut s: Source, item: &mut Item, audio: bool) {
        if audio {
            let (stream, channel) = stream_of(&item.channels, item.channel);
            c.stream = stream as u32;
            let width = item.channels.get(stream).copied().unwrap_or(2);
            c.channel_mode = if width == 1 { 0 } else { [1, 2].get(channel).copied().unwrap_or((4 + channel).min(255) as u8) };
            s.audio_streams = c.stream + 1;
        } else {
            s.video_streams = c.stream + 1;
        }
        if s.name.is_empty() && s.path.is_empty() {
            s.name = c.name.clone();
        }
        let points = c.remap.iter().map(|r| r.src);
        let (a, b) = if c.remap.len() > 1 {
            (points.clone().min().unwrap_or_default(), points.max().unwrap_or_default())
        } else {
            (c.src_in, c.src_in + c.source_span())
        };
        s.uses(a.max(Time::ZERO), b.max(Time::ZERO));
        c.media = self.imp.source(s);
    }
    fn file(&mut self, e: &Element, clip: &Element) -> File {
        let id = e.get("id").unwrap_or("");
        if let Some(f) = self.files.get(id).filter(|_| !id.is_empty()) {
            return f.clone();
        }
        let e = self.defs.get(&("file", id)).copied().unwrap_or(e);
        let mut s = Source { name: e.value("name").unwrap_or("").into(), ..Default::default() };
        if let Some(u) = e.value("pathurl") {
            match url::to_path(u, self.imp.opts.base_dir.as_deref()) {
                Some(p) if p.starts_with('/') => s.path = p,
                Some(p) => s.name = file_name(&p).into(),
                None => s.name = file_name(&url::decode(u)).into(),
            }
        }
        let rate = e.child("rate").and_then(read_rate).or_else(|| clip.child("rate").and_then(read_rate));
        s.rate = e.path(&["media", "video", "samplecharacteristics", "rate"]).and_then(read_rate).or(rate);
        let length = rate.zip(e.integer("duration")).and_then(|(r, d)| frame_time(r, d)).filter(|d| d.0 > 0);
        s.duration = length;
        s.still = clip.flag("stillframe") == Some(true)
            || ["png", "jpg", "jpeg", "tif", "tiff", "psd", "heic", "bmp", "gif"].contains(&file_ext(file_name(&s.path)).as_str());
        if let Some(tc) = e.child("timecode") {
            let own = tc.child("rate").and_then(read_rate).or(rate).unwrap_or(self.imp.rate);
            let drop = tc.value("displayformat") == Some("DF");
            s.start_tc = tc.integer("frame").or_else(|| parse_label(own, tc.value("string")?, drop));
            (s.tc_rate, s.drop) = (Some(own), drop && can_drop(own));
            s.reel = tc.path(&["reel"]).and_then(|r| r.value("name")).unwrap_or("").into();
        }
        let picture = e.path(&["media", "video", "samplecharacteristics"]);
        let size = picture.and_then(|p| Some((u32::try_from(p.integer("width")?).ok()?, u32::try_from(p.integer("height")?).ok()?)));
        s.size = size;
        s.video_streams = e.child("media").map_or(0, |m| m.all("video").count().min(64) as u32);
        let streams: Vec<&Element> = e.child("media").into_iter().flat_map(|m| m.all("audio")).take(64).collect();
        let channels: Vec<u32> = streams.iter().map(|a| a.integer("channelcount").unwrap_or(1).clamp(1, 64) as u32).collect();
        s.channels = channels.clone();
        s.sample_rate = streams
            .first()
            .and_then(|a| a.path(&["samplecharacteristics"]))
            .and_then(|c| c.integer("samplerate"))
            .and_then(|r| u32::try_from(r).ok())
            .unwrap_or(0);
        let f = File { source: s, size, channels, length: length.unwrap_or_default() };
        if !id.is_empty() {
            self.files.insert(id.into(), f.clone());
        }
        f
    }
}
/// Ticks times a speed, rounded only once.
fn from_ticks(ticks: i128, speed: f64) -> Time {
    let exact = small_ratio(speed).and_then(|(n, d)| {
        let den = d as i128 * TICKS;
        bounded((ticks.checked_mul(n as i128)? * 2 + den).div_euclid(den * 2))
    });
    exact.unwrap_or_else(|| bounded((ticks as f64 * speed / TICKS as f64).round() as i128).unwrap_or_default())
}
/// The comments of an item, else its log note.
fn note(e: &Element) -> String {
    let comments: Vec<&str> =
        e.child("comments").into_iter().flat_map(Element::elements).map(Element::text).filter(|t| !t.is_empty()).collect();
    if comments.is_empty() { e.path(&["logginginfo"]).and_then(|l| l.value("lognote")).unwrap_or("").into() } else { comments.join("\n") }
}
/// Text of a Premiere graphic: its layers are filters named after what they say.
fn graphic(effects: &[&Element]) -> Option<String> {
    let layers: Vec<&str> =
        effects.iter().filter(|x| x.value("effectid") == Some("GraphicAndType")).filter_map(|x| x.value("name")).collect();
    (!layers.is_empty()).then(|| layers.join("\n"))
}
/// A nested clip exactly half a frame up and left: how Premiere writes a centered one.
fn half_up_left(effects: &[&Element]) -> bool {
    let center =
        effects.iter().flat_map(|x| x.all("parameter")).find(|p| p.value("parameterid") == Some("center")).and_then(|p| p.child("value"));
    center.is_some_and(|v| v.number("horiz") == Some(-0.5) && v.number("vert") == Some(-0.5))
}
/// Stream and channel inside it of a one-based channel counted over all streams.
pub(super) fn stream_of(streams: &[u32], channel: usize) -> (usize, usize) {
    let mut left = channel.saturating_sub(1);
    for (i, n) in streams.iter().enumerate() {
        if left < *n as usize {
            return (i, left);
        }
        left -= *n as usize;
    }
    (streams.len().saturating_sub(1), left + streams.last().map_or(0, |n| *n as usize))
}
