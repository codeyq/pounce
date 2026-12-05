use super::{NS, others};
use super::time::{range, rational};
use crate::audit::{Feature, inventory};
use crate::notes::{Notes, Outcome};
use crate::transitions;
use crate::walk::{Joint, Piece, joints, pieces};
use crate::{labels, url};
use pn_base::*;
use pn_model::*;
use serde_json::{Map, Value, json};
use std::collections::HashSet;

/// What other readers of OTIO understand; the rest is in our metadata.
const NATIVE: &[Feature] = &[
    Feature::StartTimecode,
    Feature::TimelineMarkers,
    Feature::ClipMarkers,
    Feature::MarkerRanges,
    Feature::MarkerNotes,
    Feature::Chapters,
    Feature::TrackNames,
    Feature::SoundTrackNames,
    Feature::SubtitleTrackNames,
    Feature::MutedTracks,
    Feature::AudioTracks,
    Feature::DisabledClips,
    Feature::Compounds,
    Feature::Speed,
    Feature::Reverse,
    Feature::Freeze,
    Feature::Dissolves,
    Feature::AudioCrossfades,
    Feature::TransitionPlacement,
    Feature::SubFrameEdits,
];
/// Nested timelines are written out wherever they are used; this bounds what that can grow to.
const MAX_CLIPS: usize = 200_000;
const MAX_NEST: usize = 16;

pub(crate) fn write(p: &Project, s: &Sequence, notes: &mut Notes) -> Result<Vec<u8>> {
    inventory(p, s, true).report(NATIVE, Outcome::Private, notes);
    let mut w = Writer { p, full: HashSet::new(), clips: 0, path: vec![s.id], notes };
    let tracks = w.stack(s, "tracks", Scope::All, None)?;
    let mut root = json!({
        "OTIO_SCHEMA": "Timeline.1",
        "metadata": {NS: {"version": 1, "timeline": without(timeline_settings(s)?, &["markers", "others"]), "subtitles": s.subs.iter().map(|t| serde_json::to_value(&**t)).collect::<Result<Vec<_>, _>>()?}},
        "name": s.name,
        "global_start_time": if s.start_tc.0 != 0 { rational(s.start_tc, &[s.rate]) } else { Value::Null },
        "tracks": tracks,
    });
    others::write(&mut root, &s.others, "item");
    others::write(&mut root["tracks"], &s.others, "stack");
    Ok(serde_json::to_vec_pretty(&root)?)
}
fn without(mut v: Value, keys: &[&str]) -> Value {
    if let Some(m) = v.as_object_mut() {
        for k in keys {
            m.shift_remove(*k);
        }
    }
    v
}
fn timeline_settings(s: &Sequence) -> Result<Value> {
    Ok(without(serde_json::to_value(s)?, &["video", "audio", "subs", "bin", "name"]))
}

/// Which tracks of a nested timeline are written.
#[derive(Copy, Clone, PartialEq)]
enum Scope {
    All,
    Audio,
}
struct Writer<'a> {
    p: &'a Project,
    /// Nested timelines already written with all their tracks.
    full: HashSet<Id>,
    clips: usize,
    path: Vec<Id>,
    notes: &'a mut Notes,
}
impl Writer<'_> {
    /// `angle`: only this track index plays (multicam).
    fn stack(&mut self, s: &Sequence, name: &str, scope: Scope, angle: Option<u32>) -> Result<Value> {
        let mut children = vec![];
        for (list, on) in [(&s.video, scope == Scope::All), (&s.audio, true)] {
            for (i, t) in list.iter().enumerate().filter(|_| on) {
                let plays = !t.muted && angle.is_none_or(|a| a as usize == i);
                children.push(self.track(s, t, plays)?);
            }
        }
        Ok(json!({
            "OTIO_SCHEMA": "Stack.1",
            "metadata": {},
            "name": name,
            "source_range": null,
            "effects": [],
            "markers": s.markers.iter().map(|m| marker(m, m.t, s.rate)).collect::<Vec<_>>(),
            "enabled": true,
            "children": children,
        }))
    }
    fn track(&mut self, s: &Sequence, t: &Track, plays: bool) -> Result<Value> {
        let joints = joints(t);
        let at_head = |i: usize| joints.iter().find(|j| j.right == Some(i));
        let at_tail = |i: usize| joints.iter().find(|j| j.right.is_none() && j.left == Some(i));
        let mut children = vec![];
        for piece in pieces(t) {
            match piece {
                Piece::Gap { dur, .. } => children.push(item("Gap.1", "", range(Time::ZERO, dur, &[s.rate]))),
                Piece::Clip(i, c) => {
                    children.extend(at_head(i).map(|j| transition(j, s.rate)));
                    children.push(self.clip(s, t, i, c).with_context(|| format!("'{}'", c.name))?);
                    children.extend(at_tail(i).map(|j| transition(j, s.rate)));
                }
            }
        }
        let mut v = item("Track.1", &t.name, Value::Null);
        v["enabled"] = json!(plays);
        v["metadata"] = json!({NS: {"track": without(serde_json::to_value(t)?, &["id", "clips", "name", "others"])}});
        // ids are of this project: what a track ducks under is said by its place among the tracks of sound
        if let Some(i) = pn_model::duck::place(s, t) {
            v["metadata"][NS]["ducks_under"] = json!({"audio_track": i, "name": s.audio[i].name})
        }
        for k in [pn_model::duck::GATE_KEY, pn_model::duck::COMP_KEY] {
            if let pn_model::duck::Ear::Track(i) = pn_model::duck::ear(s, t.id, &t.audio, k) {
                v["metadata"][NS][k] = json!({"audio_track": i, "name": s.audio[i].name})
            }
        }
        v["kind"] = json!(if t.kind == TrackKind::Audio { "Audio" } else { "Video" });
        v["children"] = Value::Array(children);
        others::write(&mut v, &t.others, "item");
        Ok(v)
    }
    fn clip(&mut self, s: &Sequence, t: &Track, i: usize, c: &Clip) -> Result<Value> {
        self.clips += 1;
        ensure!(self.clips <= MAX_CLIPS, "nested timelines add up to more than {MAX_CLIPS} clips");
        let mut own = without(serde_json::to_value(c)?, &["id", "media", "sequence", "name", "enabled", "markers", "head", "tail", "takes", "take", "others"]);
        // what does not play is not for others
        if c.tail.as_ref().is_some_and(|x| x.off) || c.tail.is_some() && t.adjacent_next(i).is_some() {
            own["tail"] = serde_json::to_value(&c.tail)?;
        }
        if c.head.as_ref().is_some_and(|x| x.off) {
            own["head"] = serde_json::to_value(&c.head)?;
        }
        let media = self.p.media_item(c.media).filter(|_| c.kind == ClipKind::Media);
        let (origin, rates) = match media {
            Some(m) => media_clock(m, s.rate),
            None => (Time::ZERO, vec![s.rate]),
        };
        let lowest = c.remap.iter().map(|r| r.src).min().filter(|_| c.remap.len() > 1 && !c.freeze).unwrap_or(c.src_in);
        let src = if c.has_source() { origin + lowest } else { Time::ZERO };
        let source_range =
            json!({"OTIO_SCHEMA": "TimeRange.1", "duration": rational(c.dur, &[s.rate]), "start_time": rational(src, &rates)});
        let mut v = match c.kind {
            ClipKind::Compound | ClipKind::Multicam => self.nested(t, c)?,
            _ => item("Clip.2", "", Value::Null),
        };
        v["name"] = json!(c.name);
        v["enabled"] = json!(c.enabled);
        v["source_range"] = source_range;
        v["effects"] = Value::Array(self.speed(c));
        v["markers"] = c.markers.iter().map(|m| marker(m, src + (m.t - c.key_origin), s.rate)).collect();
        let mut meta = json!({NS: {"clip": own, "source_start": src}});
        if c.is_nested() {
            meta[NS]["timeline_id"] = json!(c.sequence);
            if let Some(n) = self.p.seq(c.sequence) {
                meta[NS]["timeline"] = timeline_settings(n)?;
                meta[NS]["timeline_name"] = json!(n.name);
                meta[NS]["subtitles"] = n.subs.iter().map(|t| serde_json::to_value(&**t)).collect::<Result<_, _>>()?;
            }
        }
        if c.link != 0 {
            meta["Resolve_OTIO"] = json!({"Link Group ID": c.link});
        }
        v["metadata"] = meta;
        others::write(&mut v, &c.others, "item");
        if !c.is_nested() {
            v["media_references"] = json!({"DEFAULT_MEDIA": self.reference(c, media.map(|m| &**m), s.rate)?});
            v["active_media_reference_key"] = json!("DEFAULT_MEDIA");
        }
        Ok(v)
    }
    fn nested(&mut self, t: &Track, c: &Clip) -> Result<Value> {
        let n = self.p.seq(c.sequence).with_context(|| format!("no timeline with id {}", c.sequence))?;
        ensure!(!self.path.contains(&n.id), "timeline '{}' contains itself", n.name);
        ensure!(self.path.len() < MAX_NEST, "timelines are nested deeper than {MAX_NEST}");
        if !n.markers.is_empty() {
            self.notes.add(Outcome::Private, "markers of nested timelines", &n.name);
        }
        if t.kind == TrackKind::Audio && c.kind == ClipKind::Multicam && c.stream != 0 {
            self.notes.approximated("recorded tracks of multicam clips: the first one is written", &c.name);
        }
        // sound of a nest whose picture is written elsewhere needs only the sound
        let scope = if t.kind == TrackKind::Audio && !self.full.insert(n.id) { Scope::Audio } else { Scope::All };
        self.full.insert(n.id);
        self.path.push(n.id);
        let v = self.stack(n, &n.name, scope, (c.kind == ClipKind::Multicam).then_some(c.angle));
        self.path.pop();
        v
    }
    fn speed(&mut self, c: &Clip) -> Vec<Value> {
        if c.freeze {
            return vec![effect("FreezeFrame.1", 0.0)];
        }
        if c.remap.len() > 1 {
            self.notes.add(Outcome::Approximated, "speed ramps: other applications see the average speed", &c.name);
            return vec![effect("LinearTimeWarp.1", average_speed(c))];
        }
        if c.speed == 1.0 && !c.reverse { vec![] } else { vec![effect("LinearTimeWarp.1", if c.reverse { -c.speed } else { c.speed })] }
    }
    fn reference(&self, c: &Clip, media: Option<&MediaItem>, rate: FrameRate) -> Result<Value> {
        let mut r = Map::new();
        let schema = match (c.kind, media) {
            (ClipKind::Media, Some(m)) => {
                let (origin, rates) = media_clock(m, rate);
                r.insert("name".into(), json!(m.name));
                r.insert(
                    "available_range".into(),
                    if m.info.duration.0 > 0 { range(origin, m.info.duration, &rates) } else { Value::Null },
                );
                r.insert("metadata".into(), json!({NS: {"media": without(serde_json::to_value(m)?, &["id", "path", "bin"])}}));
                if m.path.is_empty() {
                    "MissingReference.1"
                } else {
                    r.insert("target_url".into(), json!(url::from_path(&m.path)));
                    "ExternalReference.1"
                }
            }
            (ClipKind::Media, None) => "MissingReference.1",
            (kind, _) => {
                let (id, schema) = match kind {
                    ClipKind::Title => ("pounce.title".to_string(), Some(schemas::title())),
                    ClipKind::Adjustment => ("pounce.adjustment".into(), None),
                    // its graph is an object of the project
                    ClipKind::Comp => ("pounce.composition".into(), None),
                    _ => (format!("pounce.generator.{}", c.generator), schemas::generator(&c.generator)),
                };
                r.insert("generator_kind".into(), json!(id));
                r.insert("parameters".into(), schema.map_or(json!({}), |s| c.gen_params.to_view(s, None)));
                "GeneratorReference.1"
            }
        };
        let mut v = json!({"OTIO_SCHEMA": schema, "metadata": {}, "name": "", "available_range": null, "available_image_bounds": null});
        for (k, x) in r {
            v[k.as_str()] = x;
        }
        others::write(&mut v, &c.others, "media");
        Ok(v)
    }
}
/// Label time of a media's first frame and the rates its times are written in.
pub(super) fn media_clock(m: &MediaItem, seq: FrameRate) -> (Time, Vec<FrameRate>) {
    let video = m.info.video.first().map(|v| v.rate).filter(|r| r.num > 0 && r.den > 0);
    let tc = m.info.start_tc.zip(m.info.tc_rate.or(video));
    let origin = tc.map_or(Time::ZERO, |(n, r)| r.from_frame(n));
    (origin, tc.map(|t| t.1).into_iter().chain(video).chain([seq]).collect())
}
pub(super) fn average_speed(c: &Clip) -> f64 {
    let (a, b) = (c.source_time(c.start), c.source_time(c.end()));
    if c.dur.0 > 0 { (b - a).0 as f64 / c.dur.0 as f64 } else { 1.0 }
}
/// The fields every item has.
fn item(schema: &str, name: &str, source_range: Value) -> Value {
    json!({"OTIO_SCHEMA": schema, "metadata": {}, "name": name, "source_range": source_range, "effects": [], "markers": [], "enabled": true})
}
fn effect(schema: &str, scalar: f64) -> Value {
    let name = schema.split('.').next().unwrap_or("");
    json!({"OTIO_SCHEMA": schema, "metadata": {}, "name": "", "effect_name": name, "enabled": true, "time_scalar": scalar})
}
fn transition(j: &Joint, rate: FrameRate) -> Value {
    let dissolve = transitions::is_dissolve(&j.tr.kind) || j.tr.kind == transitions::AUDIO_FADE;
    let mut v = json!({
        "OTIO_SCHEMA": "Transition.1",
        "metadata": {NS: {"transition": Transition { others: None, ..j.tr.clone() }}},
        "name": transitions::display_name(&j.tr.kind),
        "transition_type": if dissolve { "SMPTE_Dissolve" } else { "Custom_Transition" },
        "in_offset": rational(j.before, &[rate]),
        "out_offset": rational(j.after, &[rate]),
    });
    others::write(&mut v, &j.tr.others, "item");
    v
}
fn marker(m: &Marker, at: Time, rate: FrameRate) -> Value {
    let mut own = json!({"color": m.color});
    if !m.keywords.is_empty() {
        own["keywords"] = json!(m.keywords)
    }
    if let Some(c) = &m.chapter {
        own["chapter"] = json!(c)
    }
    if let Some(c) = &m.cue {
        own["cue"] = json!(c)
    }
    if !m.shapes.is_empty() {
        own["shapes"] = json!(m.shapes)
    }
    let mut v = json!({
        "OTIO_SCHEMA": "Marker.2",
        "metadata": {NS: own},
        "name": m.name,
        "color": labels::otio(m.color).unwrap_or("GREEN"),
        "marked_range": range(at, m.dur, &[rate]),
        "comment": m.note,
    });
    others::write(&mut v, &m.others, "item");
    v
}
