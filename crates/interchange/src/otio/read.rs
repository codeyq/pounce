use super::time::Rates;
use super::write::average_speed;
use super::{NS, others, resolve};
use crate::build::{Cut, Draft, Import, TrackDraft};
use crate::media::{Source, Timing};
use crate::{labels, text, transitions, url};
use pn_base::*;
use pn_model::*;
use serde_json::Value;
use std::collections::HashMap;

pub(crate) fn read(bytes: &[u8], imp: &mut Import) -> Result<()> {
    let text = text::decode(bytes, imp.opts.encoding)?.text;
    let v: Value = serde_json::from_str(&text).context("not valid OpenTimelineIO JSON")?;
    let mut r = Reader { imp, rates: Rates::default(), nested: HashMap::new() };
    let roots: Vec<&Value> = match schema(&v) {
        "SerializableCollection" | "SerializeableCollection" => list(&v, "children").collect(),
        _ => vec![&v],
    };
    let mut timelines = 0;
    for root in roots {
        match schema(root) {
            "Timeline" | "Stack" | "Track" | "Sequence" => {
                r.timeline(root)?;
                timelines += 1;
            }
            "Clip" => {
                r.clip(root, false, Time::ZERO);
                r.imp.notes.approximated("clips outside of timelines: added as media", str(root, "name"));
            }
            other => r.imp.notes.dropped(&format!("OTIO object {other}"), str(root, "name")),
        }
    }
    ensure!(timelines > 0 || !matches!(schema(&v), "" | "Timeline"), "no OTIO_SCHEMA: this is not an OpenTimelineIO document");
    Ok(())
}
/// "Clip" of "Clip.2".
fn schema(v: &Value) -> &str {
    v.get("OTIO_SCHEMA").and_then(Value::as_str).and_then(|s| s.split('.').next()).unwrap_or("")
}
fn str<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}
fn list<'a>(v: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    v.get(key).and_then(Value::as_array).into_iter().flatten()
}
fn own<'a>(v: &'a Value, key: &str) -> Option<&'a Value> {
    v.get("metadata")?.get(NS)?.get(key)
}
/// Our own description of an object; damaged metadata counts as absent.
fn own_as<T: serde::de::DeserializeOwned>(v: &Value, key: &str) -> Option<T> {
    serde_json::from_value(own(v, key)?.clone()).ok()
}
fn enabled(v: &Value) -> bool {
    v.get("enabled").and_then(Value::as_bool).unwrap_or(true)
}

struct Reader<'a, 'b> {
    imp: &'a mut Import<'b>,
    rates: Rates,
    /// Nested timelines by the id Pounce wrote: their content and the draft made from it.
    nested: HashMap<u64, (Vec<Value>, Id)>,
}
impl Reader<'_, '_> {
    fn timeline(&mut self, v: &Value) -> Result<Id> {
        let tracks = if schema(v) == "Timeline" { v.get("tracks").unwrap_or(&Value::Null) } else { v };
        let mut seq = self.settings(v, tracks);
        let of: &[(&str, &Value)] = if schema(v) == "Timeline" { &[("item", v), ("stack", tracks)] } else { &[("stack", v)] };
        seq.others = self.others(of, str(v, "name"));
        let mut d = Draft { seq, main: true, ..Default::default() };
        if !self.imp.opts.name.is_empty() {
            d.seq.name = self.imp.opts.name.clone();
        }
        if let Some(start) = v.get("global_start_time").and_then(|t| self.rates.time(t)) {
            d.seq.start_tc = start;
        }
        self.content(&mut d, v, tracks, false);
        let end = d.tracks_mut().map(|t| end_of(t)).max().unwrap_or_default();
        self.timeline_markers(&mut d.seq, tracks, end);
        Ok(self.imp.draft(d))
    }
    /// Timeline settings from our metadata, or guessed from the content.
    fn settings(&mut self, v: &Value, tracks: &Value) -> Sequence {
        if let Some(mut s) = own_as::<Sequence>(v, "timeline") {
            self.rates.know(s.rate);
            s.name = [str(v, "name"), str(tracks, "name")].into_iter().find(|n| !n.is_empty()).unwrap_or("").into();
            return s;
        }
        let name = [str(v, "name"), str(tracks, "name")].into_iter().find(|n| !n.is_empty()).unwrap_or("Timeline").to_string();
        let rate = v.get("global_start_time").and_then(|t| self.rates.frame_rate(t)).or_else(|| self.common_rate(tracks));
        if rate.is_none() {
            self.imp.notes.assumed("no frame rate in the document: the project's is used", &name);
        }
        let (width, height) = self.imp.size;
        Sequence { name, rate: rate.unwrap_or(self.imp.rate), width, height, ..Default::default() }
    }
    /// The picture rate most clips are measured in.
    fn common_rate(&self, tracks: &Value) -> Option<FrameRate> {
        let mut count: Vec<(FrameRate, usize)> = vec![];
        let items =
            list(tracks, "children").filter(|t| str(t, "kind") != "Audio").flat_map(|t| list(t, "children").chain(std::iter::once(t)));
        for d in items.filter_map(|i| i.get("source_range")?.get("duration")) {
            let Some(r) = self.rates.frame_rate(d) else { continue };
            match count.iter_mut().find(|c| c.0 == r) {
                Some(c) => c.1 += 1,
                None => count.push((r, 1)),
            }
        }
        // the first one wins a tie
        count.into_iter().rev().max_by_key(|c| c.1).map(|c| c.0)
    }
    /// Tracks and subtitles of a timeline or a nested stack. `angles`: the enabled flags of its tracks select an angle and are not muting.
    fn content(&mut self, d: &mut Draft, owner: &Value, stack: &Value, angles: bool) {
        if stack.get("source_range").is_some_and(|r| !r.is_null()) && !angles && owner != stack {
            self.imp.notes.dropped("trim of a whole timeline", &d.seq.name);
        }
        let alone = [stack];
        let children: Vec<&Value> =
            if matches!(schema(stack), "Track" | "Sequence") { alone.to_vec() } else { list(stack, "children").collect() };
        for t in children {
            let audio = str(t, "kind") == "Audio";
            let draft = match schema(t) {
                "Track" | "Sequence" => self.track(t, audio, angles),
                // a clip directly in a stack is a track of one clip
                _ => {
                    let mut td = TrackDraft::new(TrackKind::Video, "");
                    self.child(&mut td, t, false, &mut Time::default());
                    td
                }
            };
            match draft.track.kind {
                TrackKind::Audio => d.audio.push(draft),
                TrackKind::Subtitle => d.subs.push(draft),
                TrackKind::Video => d.video.push(draft),
            }
        }
        for mut track in own_as::<Vec<Track>>(owner, "subtitles").unwrap_or_default() {
            let clips = std::mem::take(&mut track.clips)
                .iter()
                .map(|c| Clip { kind: ClipKind::Title, media: 0, sequence: 0, ..(**c).clone() })
                .collect();
            d.subs.push(TrackDraft { track, clips, ..Default::default() });
        }
    }
    fn track(&mut self, v: &Value, audio: bool, angles: bool) -> TrackDraft {
        let mut track = own_as::<Track>(v, "track").unwrap_or_default();
        track.name = str(v, "name").into();
        track.clips.clear();
        track.others = self.others(&[("item", v)], str(v, "name"));
        // the id of another project is none here, and may be that of another track
        if pn_model::duck::source(&track.audio).is_some() {
            pn_model::duck::set_source(&mut track.audio, None);
            match own(v, "ducks_under").and_then(|d| d["audio_track"].as_u64()) {
                Some(i) => pn_model::duck::set_source(&mut track.audio, Some(crate::build::PLACE + i)),
                None => self.imp.notes.dropped("what a track ducks under", str(v, "name")),
            }
        }
        for k in [pn_model::duck::GATE_KEY, pn_model::duck::COMP_KEY] {
            if pn_model::duck::named(&track.audio, k).is_some() {
                let of = own(v, k).and_then(|d| d["audio_track"].as_u64());
                pn_model::duck::set_named(&mut track.audio, k, of.map(|i| crate::build::PLACE + i));
                if of.is_none() {
                    self.imp.notes.dropped("what a gate or compressor listens to", str(v, "name"))
                }
            }
        }
        track.kind = match str(v, "kind") {
            "Audio" => TrackKind::Audio,
            "Video" | "" => TrackKind::Video,
            k if ["subtitle", "subtitles", "caption", "captions"].contains(&k.to_lowercase().as_str()) => TrackKind::Subtitle,
            k => {
                self.imp.notes.approximated(&format!("track kind '{k}': read as video"), str(v, "name"));
                TrackKind::Video
            }
        };
        if !angles {
            track.muted = !enabled(v);
        }
        if let Some(r) = v.get("metadata").and_then(|m| m.get("Resolve_OTIO")).filter(|_| own(v, "track").is_none()) {
            track.locked = r.get("Locked").and_then(Value::as_bool).unwrap_or(false);
            track.solo = r.get("SoloOn").and_then(Value::as_bool).unwrap_or(false);
        }
        if list(v, "effects").next().is_some() {
            self.imp.notes.dropped("track effects", str(v, "name"));
        }
        if list(v, "markers").next().is_some() {
            self.imp.notes.dropped("track markers", str(v, "name"));
        }
        let subtitle = track.kind == TrackKind::Subtitle;
        let mut td = TrackDraft { track, ..Default::default() };
        let mut at = Time::ZERO;
        // a trimmed track shows only a part of its content
        let trim = v.get("source_range").and_then(|r| self.rates.range(r));
        if let Some((start, _)) = trim {
            at = -start;
        }
        for c in list(v, "children") {
            self.child(&mut td, c, audio, &mut at);
        }
        if let Some((_, dur)) = trim {
            td.clips.retain(|c| c.start < dur && c.end().0 > 0);
            for c in &mut td.clips {
                c.dur = c.dur.min(dur - c.start);
            }
        }
        if subtitle {
            for c in &mut td.clips {
                (c.kind, c.media) = (ClipKind::Title, 0);
                if c.gen_params.text("text").is_empty() {
                    c.gen_params.set_text("text", &c.name.clone());
                }
            }
        }
        td
    }
    /// One child of a track; moves `at` behind it.
    fn child(&mut self, td: &mut TrackDraft, v: &Value, audio: bool, at: &mut Time) {
        match schema(v) {
            "Gap" | "Filler" => *at += v.get("source_range").and_then(|r| self.rates.range(r)).map_or(Time::ZERO, |r| r.1),
            "Transition" => td.cuts.extend(self.transition(v, audio, *at)),
            "Clip" => {
                if let Some(c) = self.clip(v, audio, *at) {
                    *at = c.end();
                    td.clips.push(c);
                }
            }
            "Stack" | "Track" | "Sequence" | "Timeline" => {
                if let Some(c) = self.compound(v, *at) {
                    *at = c.end();
                    td.clips.push(c);
                }
            }
            other => {
                *at += v.get("source_range").and_then(|r| self.rates.range(r)).map_or(Time::ZERO, |r| r.1);
                self.imp.notes.dropped(&format!("OTIO object '{other}'"), str(v, "name"));
            }
        }
    }
    fn transition(&mut self, v: &Value, audio: bool, at: Time) -> Option<Cut> {
        if !enabled(v) {
            self.imp.notes.dropped("a disabled transition", at.clock());
            return None;
        }
        let side = |k: &str| v.get(k).and_then(|t| self.rates.time(t)).unwrap_or_default();
        let (before, after) = (side("in_offset"), side("out_offset"));
        let tr = own_as::<Transition>(v, "transition").unwrap_or_else(|| {
            let resolve = v.get("metadata").and_then(|m| m.get("Resolve_OTIO")).map_or("", |m| str(m, "Transition Type"));
            let name = [resolve, str(v, "name"), str(v, "transition_type")].into_iter().find(|n| !n.is_empty()).unwrap_or("");
            let (tr, same) = transitions::from_name(name, audio);
            // a plain dissolve may carry any name
            if same || str(v, "transition_type") == "SMPTE_Dissolve" {
                return if same { tr } else { transitions::from_name("SMPTE_Dissolve", audio).0 };
            }
            self.imp.notes.approximated("an unknown transition: the nearest known one is used", format!("'{name}' at {}", at.clock()));
            tr
        });
        let others = self.others(&[("item", v)], "a transition");
        Some(Cut { at, before, after, tr: Transition { others, ..tr }, told: false })
    }

    // ---- clips
    fn clip(&mut self, v: &Value, audio: bool, at: Time) -> Option<Clip> {
        let mine = own_as::<Clip>(v, "clip");
        let mut c = mine.clone().unwrap_or_default();
        c.name = str(v, "name").into();
        c.enabled = enabled(v);
        c.start = at;
        let key = v.get("active_media_reference_key").and_then(Value::as_str).unwrap_or("DEFAULT_MEDIA");
        let refs = v.get("media_references");
        let reference = refs
            .and_then(|r| r.get(key).or_else(|| r.as_object()?.values().next()))
            .or_else(|| v.get("media_reference"))
            .unwrap_or(&Value::Null);
        let item = own_as::<MediaItem>(reference, "media");
        if let Some(i) = &item {
            i.info.tc_rate.into_iter().chain(i.info.video.iter().map(|v| v.rate)).for_each(|r| self.rates.know(r));
        }
        let available = reference.get("available_range").and_then(|r| self.rates.range(r));
        let (start, dur) = match v.get("source_range").and_then(|r| self.rates.range(r)).or(available) {
            Some(r) => r,
            None => {
                self.imp.notes.dropped("a clip without a usable range", &c.name);
                return None;
            }
        };
        let generator = self.generator(&mut c, reference, mine.is_some());
        let origin = if generator { start } else { available.map_or(Time::ZERO, |a| a.0) };
        let retime = self.retime(v);
        place_source(&mut c, mine.as_ref(), start - origin, dur, retime);
        self.item(&mut c, v, start);
        c.others = self.others(&[("item", v), ("media", reference)], &c.name);
        if !generator {
            c.kind = ClipKind::Media;
            let mut s = self.source(reference, &c, available);
            (s.video_streams, s.audio_streams) = if audio { (0, c.stream + 1) } else { (c.stream + 1, 0) };
            let (a, b) = used(&c);
            s.uses(a, b);
            s.item = item;
            if s.name.is_empty() {
                s.name = c.name.clone();
            }
            if c.name.is_empty() {
                c.name = s.name.clone();
            }
            let size = s.item.as_ref().and_then(|m| m.info.video.first()).map(|v| (v.width, v.height));
            c.media = self.imp.source(s);
            if mine.is_none() {
                resolve::apply(v, &mut c, size, self.imp);
            }
        }
        Some(c)
    }
    /// What other applications keep about an object.
    fn others(&mut self, of: &[(&str, &Value)], at: &str) -> Others {
        others::read(of).unwrap_or_else(|()| {
            self.imp.notes.dropped(&format!("metadata of other applications larger than {} KB", others::MAX >> 10), at);
            None
        })
    }
    /// Fields that clips and nested timelines share.
    fn item(&mut self, c: &mut Clip, v: &Value, start: Time) {
        c.markers = list(v, "markers").filter_map(|m| self.marker(m, |t| c.key_origin + (t - start))).collect();
        if c.link == 0 {
            let group = v.get("metadata").and_then(|m| m.get("Resolve_OTIO")).and_then(|r| r.get("Link Group ID")).and_then(Value::as_u64);
            c.link = group.unwrap_or(0);
        }
    }
    /// Titles, generators and adjustment clips. Returns whether the reference is one.
    fn generator(&mut self, c: &mut Clip, reference: &Value, mine: bool) -> bool {
        if schema(reference) != "GeneratorReference" {
            return false;
        }
        if mine && matches!(c.kind, ClipKind::Title | ClipKind::Generator | ClipKind::Adjustment) {
            return true;
        }
        let kind = str(reference, "generator_kind");
        let text = reference
            .get("parameters")
            .map_or("", |p| ["text", "Text", "str"].into_iter().map(|k| str(p, k)).find(|t| !t.is_empty()).unwrap_or(""));
        match schemas::generator(kind) {
            Some(s) => {
                (c.kind, c.generator) = (ClipKind::Generator, s.id.into());
                for (k, x) in reference.get("parameters").and_then(Value::as_object).into_iter().flatten() {
                    let _ = c.gen_params.set_json(s, k, x, None);
                }
            }
            None => {
                c.kind = ClipKind::Title;
                c.gen_params.set_text("text", if text.is_empty() { &c.name } else { text });
                self.imp.notes.approximated(&format!("generator '{kind}': read as a title"), &c.name);
            }
        }
        true
    }
    /// Speed factor (negative = reversed, None = unchanged) and whether the clip is frozen.
    fn retime(&mut self, v: &Value) -> Retime {
        let mut r = Retime::default();
        for e in list(v, "effects").filter(|e| enabled(e)) {
            match schema(e) {
                "FreezeFrame" => r.freeze = true,
                "LinearTimeWarp" => {
                    let s = e.get("time_scalar").and_then(Value::as_f64).unwrap_or(1.0);
                    r.scalar = Some(r.scalar.unwrap_or(1.0) * s);
                }
                "TimeEffect" => {
                    let ratio =
                        e.get("metadata").and_then(|m| m.get("Resolve_OTIO")).and_then(|m| m.get("Speed Ratio")).and_then(Value::as_f64);
                    match ratio {
                        Some(x) => {
                            r.scalar = Some(r.scalar.unwrap_or(1.0) * x);
                            self.imp.notes.approximated("a speed ramp of another application: its average speed is used", str(v, "name"));
                        }
                        None => self.imp.notes.dropped("a time effect without a speed", str(v, "name")),
                    }
                }
                // Resolve's inspector settings are read elsewhere
                "Effect" if str(e, "effect_name") == "Resolve Effect" => {}
                _ => self.imp.notes.dropped(
                    &format!(
                        "effect '{}'",
                        [str(e, "effect_name"), str(e, "name")].into_iter().find(|n| !n.is_empty()).unwrap_or("unnamed")
                    ),
                    str(v, "name"),
                ),
            }
        }
        r
    }
    fn source(&mut self, reference: &Value, c: &Clip, available: Option<(Time, Time)>) -> Source {
        let mut s = Source { name: str(reference, "name").into(), ..Default::default() };
        let base = self.imp.opts.base_dir.as_deref();
        match schema(reference) {
            "ExternalReference" => {
                let target = str(reference, "target_url");
                match url::to_path(target, base) {
                    Some(p) if p.starts_with('/') => s.path = p,
                    Some(p) => s.name = file_name(&p).into(),
                    None => s.name = file_name(&url::decode(target)).into(),
                }
            }
            "ImageSequenceReference" => {
                let pad = reference.get("frame_zero_padding").and_then(Value::as_u64).unwrap_or(0).min(12);
                let name = format!("{}%0{pad}d{}", str(reference, "name_prefix"), str(reference, "name_suffix"));
                let dir = str(reference, "target_url_base");
                s.path = url::to_path(dir, base)
                    .filter(|p| p.starts_with('/'))
                    .map_or_else(String::new, |d| format!("{}/{name}", d.trim_end_matches('/')));
                s.name = name;
                self.imp.notes.approximated("image sequences: kept as offline media with the file pattern", &s.name);
            }
            "MissingReference" | "" => {}
            other => self.imp.notes.dropped(&format!("media reference '{other}'"), &c.name),
        }
        match available {
            Some((start, dur)) => {
                s.duration = Some(dur);
                let rate = reference.get("available_range").and_then(|r| self.rates.frame_rate(r.get("start_time")?));
                (s.rate, s.tc_rate) = (rate, rate);
                s.start_tc = rate.filter(|_| start.0 != 0).map(|r| r.to_frame_round(start));
            }
            None => s.timing = Timing::Unstated,
        }
        s
    }
    /// A stack inside a track: a compound (or multicam) clip with a timeline of its own.
    fn compound(&mut self, v: &Value, at: Time) -> Option<Clip> {
        let mine = own_as::<Clip>(v, "clip").filter(|c| c.is_nested());
        let mut c = mine.clone().unwrap_or(Clip { kind: ClipKind::Compound, ..Default::default() });
        c.name = str(v, "name").into();
        c.enabled = enabled(v);
        c.start = at;
        let (handle, length) = self.nested_timeline(v, c.kind == ClipKind::Multicam);
        c.sequence = handle;
        let (start, dur) = v.get("source_range").and_then(|r| self.rates.range(r)).unwrap_or((Time::ZERO, length));
        let retime = self.retime(v);
        place_source(&mut c, mine.as_ref(), start, dur, retime);
        self.item(&mut c, v, start);
        c.others = self.others(&[("item", v)], &c.name);
        Some(c)
    }
    /// Draft of a nested timeline and its length. Uses of the same Pounce timeline share one draft while their content is the same.
    fn nested_timeline(&mut self, v: &Value, angles: bool) -> (Id, Time) {
        let id = own(v, "timeline_id").and_then(Value::as_u64);
        let stack = if schema(v) == "Timeline" { v.get("tracks").unwrap_or(&Value::Null) } else { v };
        let content: Vec<Value> = list(stack, "children").map(|t| strip_enabled(t.clone())).collect();
        if let Some((known, handle)) = id.and_then(|i| self.nested.get(&i)) {
            let sound: Vec<&Value> = known.iter().filter(|t| str(t, "kind") == "Audio").collect();
            if *known == content || content.iter().collect::<Vec<_>>() == sound {
                return (*handle, Time::ZERO);
            }
        }
        let handle = self.imp.reserve();
        if let Some(i) = id {
            self.nested.insert(i, (content, handle));
        }
        let mut seq = self.settings(v, stack);
        if let Some(n) = own(v, "timeline_name").and_then(Value::as_str) {
            seq.name = n.into();
        }
        let mut d = Draft { seq, ..Default::default() };
        // the markers of a nested stack belong to the clip; those of its timeline are in our settings
        self.content(&mut d, v, stack, angles);
        let end = d.tracks_mut().map(|t| end_of(t)).max().unwrap_or_default();
        self.imp.set(handle, d);
        (handle, end)
    }

    // ---- markers
    fn marker(&mut self, v: &Value, at: impl Fn(Time) -> Time) -> Option<Marker> {
        let range = v.get("marked_range").or_else(|| v.get("range")).and_then(|r| self.rates.range(r));
        let Some((t, dur)) = range else {
            self.imp.notes.dropped("a marker without a usable range", str(v, "name"));
            return None;
        };
        let name = v.get("color").map_or("", |c| c.as_str().unwrap_or_else(|| str(c, "name")));
        let color = match own_as::<LabelColor>(v, "color") {
            Some(c) => c,
            None => {
                let c = labels::from_otio(name).unwrap_or_default();
                if labels::otio(c).is_some_and(|o| !o.eq_ignore_ascii_case(name)) {
                    self.imp.notes.approximated("marker colors without an equal label color", format!("{name}: {}", str(v, "name")));
                }
                c
            }
        };
        let note = [str(v, "comment"), v.get("metadata").and_then(|m| m.get("Resolve_OTIO")).map_or("", |m| str(m, "Note"))]
            .into_iter()
            .find(|s| !s.is_empty())
            .unwrap_or("");
        let others = self.others(&[("item", v)], str(v, "name"));
        Some(Marker { others, t: at(t), dur, name: str(v, "name").into(), note: note.into(), color, keywords: own_as(v, "keywords").unwrap_or_default(), chapter: own_as(v, "chapter"), cue: own_as(v, "cue"), shapes: own_as(v, "shapes").unwrap_or_default(), ..Default::default() })
    }
    /// Stack markers count from the start of the timeline; some writers use its timecode instead.
    fn timeline_markers(&mut self, seq: &mut Sequence, stack: &Value, end: Time) {
        let start = seq.start_tc;
        let mut found: Vec<Marker> = list(stack, "markers").filter_map(|m| self.marker(m, |t| t)).collect();
        let by_timecode = start.0 > 0 && found.iter().any(|m| m.t > end) && found.iter().all(|m| m.t >= start);
        if by_timecode {
            found.iter_mut().for_each(|m| m.t -= start);
        }
        seq.markers = found;
    }
}
fn end_of(t: &TrackDraft) -> Time {
    t.clips.iter().map(|c| c.end()).max().unwrap_or_default()
}
/// Enabled flags of tracks select angles in our own nests, so they do not make two uses different.
fn strip_enabled(mut v: Value) -> Value {
    if let Some(m) = v.as_object_mut() {
        m.shift_remove("enabled");
    }
    v
}
/// Source times a clip reads.
pub(super) fn used(c: &Clip) -> (Time, Time) {
    if c.remap.len() > 1 && !c.freeze {
        let points = c.remap.iter().map(|r| r.src);
        return (points.clone().min().unwrap_or_default(), points.max().unwrap_or_default());
    }
    (c.src_in, c.src_in + c.source_span())
}

#[derive(Copy, Clone, Debug, Default)]
struct Retime {
    scalar: Option<f64>,
    freeze: bool,
}
/// Sets duration, source and speed as the document has them. Where our metadata already says the same, it is kept to the last bit; where the clip
/// was trimmed by another application, its keyframes and ramp stay on the same pictures.
fn place_source(c: &mut Clip, mine: Option<&Clip>, src: Time, dur: Time, r: Retime) {
    let Some(old) = mine else {
        (c.dur, c.src_in, c.freeze) = (dur, src, r.freeze);
        let s = r.scalar.unwrap_or(1.0);
        (c.speed, c.reverse) = (s.abs(), s < 0.0);
        return;
    };
    let ramp = old.remap.len() > 1 && !old.freeze;
    let same_speed = match (old.freeze, ramp) {
        (true, _) => r.freeze,
        (_, true) => !r.freeze && r.scalar == Some(average_speed(&Clip { start: Time::ZERO, ..old.clone() })),
        _ => !r.freeze && r.scalar.unwrap_or(1.0) == if old.reverse { -old.speed } else { old.speed },
    };
    let lowest = if ramp { old.remap.iter().map(|p| p.src).min().unwrap_or_default() } else { old.src_in };
    let sourced = old.has_source();
    c.dur = dur;
    if !same_speed {
        let s = r.scalar.unwrap_or(1.0);
        (c.src_in, c.freeze, c.speed, c.reverse) = (src, r.freeze, s.abs(), s < 0.0);
        c.remap.clear();
        return;
    }
    if !sourced || (src == lowest && dur == old.dur) {
        return;
    }
    let moved = src - lowest;
    if ramp {
        let at = |t: Time| old.source_time(old.start + t);
        let want = at(Time::ZERO) + moved;
        let (mut lo, mut hi) = (Time::ZERO, old.dur);
        while hi - lo > Time(1) {
            let mid = Time((lo.0 + hi.0) / 2);
            if at(mid) <= want { lo = mid } else { hi = mid }
        }
        c.key_origin += lo;
        return;
    }
    c.src_in = src;
    if old.freeze {
        return;
    }
    let trimmed = if old.reverse { (old.src_in + old.source_span()) - (src + dur.mul_f64(old.speed)) } else { moved };
    c.key_origin += trimmed.mul_f64(1.0 / old.speed);
}
