//! The inventory of a timeline: every feature it uses, so that each writer can be held to "carried or reported" (E-3).
use crate::notes::{Notes, Outcome};
use crate::transitions;
use crate::walk::{joints, place, timelines};
use crate::{clock, exact};
use pn_model::*;
use std::collections::BTreeMap;

macro_rules! features { ($($name:ident = $text:literal,)*) => {
    /// Something a timeline can contain and a format may not know.
    #[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub(crate) enum Feature { $($name),* }
    impl Feature {
        #[cfg(test)]
        pub const ALL: &'static [Feature] = &[$(Feature::$name),*];
        pub fn text(self) -> &'static str { match self { $(Feature::$name => $text),* } }
    }
} }
features! {
    StartTimecode = "timeline start timecode",
    TimelineMarkers = "timeline markers",
    ClipMarkers = "clip markers",
    MarkerRanges = "marker durations",
    MarkerNotes = "marker notes",
    MarkerColors = "marker colors",
    MarkerKeywords = "marker keywords",
    MarkerDrawings = "drawings on markers",
    Chapters = "chapters",
    Cues = "cues of ADR",
    InOutMarks = "timeline in and out points",
    TimelineGrade = "timeline grade",
    MasterStrip = "master bus processing",
    Buses = "buses, sends and fader groups",
    PrompterText = "prompter text",
    Subtitles = "subtitle tracks",
    SubtitleStyle = "subtitle styling",
    TrackNames = "track names",
    SoundTrackNames = "names of audio tracks",
    SubtitleTrackNames = "names of subtitle tracks",
    TrackLabels = "track labels",
    TrackState = "track locks, targets and sync locks",
    MutedTracks = "hidden or muted tracks",
    SoloTracks = "soloed tracks",
    TrackStrip = "track audio processing",
    AudioTracks = "audio tracks",
    DisabledClips = "disabled clips",
    ClipLabels = "clip labels",
    ClipNotes = "clip notes",
    ClipRoles = "roles of clips",
    KeyPolicies = "what keyframes do with trims",
    Links = "links between clips",
    Titles = "titles",
    TitleStyle = "title font and layout",
    TitleStroke = "title strokes",
    TitleShadow = "title shadows",
    TitleBox = "title backgrounds",
    TitleLine = "title accent lines",
    TitleAnimation = "title animation",
    Generators = "generators",
    Adjustments = "adjustment clips",
    Compounds = "compound clips",
    Multicams = "multicam clips",
    Streams = "choice of media stream",
    ChannelModes = "audio channel choice",
    ChannelOrder = "audio channel order",
    Speed = "constant speed changes",
    Reverse = "reversed clips",
    Freeze = "freeze frames",
    SpeedRamps = "speed ramps",
    RetimeQuality = "retime processing",
    FlowChoices = "choices of optical flow",
    PitchFollowsSpeed = "pitch that follows speed",
    Position = "position",
    Zoom = "zoom",
    Rotation = "rotation",
    Anchor = "anchor points",
    InputSizing = "input sizing",
    OutputSizing = "output sizing and blanking",
    Orient = "turning along the path",
    Perspective = "pitch and yaw",
    Flip = "flips",
    Crop = "crops",
    CropSoftness = "crop softness",
    Opacity = "opacity",
    Blend = "blend modes",
    Scaling = "scaling modes",
    ResizeFilter = "resize filters",
    LensDistortion = "lens distortion",
    MotionBlur = "motion blur",
    Stabilization = "stabilization",
    FadeCurves = "fade curves",
    TransformKeys = "transform keyframes",
    CropKeys = "crop keyframes",
    OpacityKeys = "opacity keyframes",
    VolumeKeys = "volume keyframes",
    PanKeys = "pan keyframes",
    OtherKeys = "other keyframes",
    EasedKeys = "eased keyframes",
    HoldKeys = "hold keyframes",
    Volume = "clip volume",
    Pan = "clip pan",
    PitchShift = "pitch shift",
    VideoFades = "video fades",
    AudioFades = "audio fades",
    VideoEffects = "video effects",
    AudioEffects = "audio effects",
    Grades = "grades",
    Mosaics = "mosaics and blurs: what they hide is seen",
    NodeEffects = "effects inside grades",
    GradeVersions = "grade versions",
    Takes = "takes",
    GradeGroups = "grade groups",
    Dissolves = "dissolves",
    Wipes = "wipes",
    OtherTransitions = "other transitions",
    AudioCrossfades = "audio crossfades",
    TransitionParams = "transition settings",
    TransitionPlacement = "placement of transitions on the cut",
    IdleTransitions = "transitions that do not play",
    SubFrameEdits = "edits between frames",
    MediaSettings = "media color and exposure settings",
    ClipInput = "color spaces, levels and alpha of single clips",
    MediaFields = "fields and good takes of media",
    Subclips = "subclips",
    Comments = "comments",
    TimelineNotes = "notes of the timeline",
    Gapless = "gapless storyline",
}
#[derive(Debug, Default)]
pub(crate) struct Usage(BTreeMap<Feature, (usize, String)>);
impl Usage {
    fn add(&mut self, f: Feature, at: impl FnOnce() -> String) {
        self.0.entry(f).or_insert_with(|| (0, at())).0 += 1
    }
    #[cfg(test)]
    pub fn has(&self, f: Feature) -> bool {
        self.0.contains_key(&f)
    }
    /// Reports everything used that is not in `carried`.
    pub fn report(&self, carried: &[Feature], outcome: Outcome, notes: &mut Notes) {
        for (f, (n, at)) in &self.0 {
            if !carried.contains(f) {
                notes.add_many(outcome, f.text(), *n, at);
            }
        }
    }
}
/// Features of a timeline; `deep` looks into nested timelines too.
pub(crate) fn inventory(p: &Project, s: &Sequence, deep: bool) -> Usage {
    let mut u = Usage::default();
    let all = if deep { timelines(p, s.id) } else { vec![s] };
    for s in all {
        timeline(p, s, &mut u);
    }
    u
}
fn timeline(p: &Project, s: &Sequence, u: &mut Usage) {
    use Feature::*;
    let name = || s.name.clone();
    let mut on = |yes: bool, f: Feature| {
        if yes {
            u.add(f, name);
        }
    };
    on(s.start_tc.0 != 0, StartTimecode);
    on(s.mark_in.is_some() || s.mark_out.is_some() || s.sound_in.is_some() || s.sound_out.is_some(), InOutMarks);
    on(!s.comments.is_empty(), Comments);
    on(!s.notes.is_empty(), TimelineNotes);
    on(s.gapless, Gapless);
    on(s.grade.is_some(), TimelineGrade);
    on(!s.sizing.is_empty(), OutputSizing);
    on(!s.master.is_empty() || !s.master_fx.is_empty(), MasterStrip);
    on(!s.buses.is_empty() || !s.vcas.is_empty() || s.feeds().any(|f| *f.1 != Feed::default()), Buses);
    on(!s.script.is_empty(), PrompterText);
    markers(&s.markers, TimelineMarkers, &s.name, u);
    for t in s.tracks() {
        let label = s.track_label(t.id);
        let at = || format!("{} '{}'", s.track_label(t.id), t.name);
        let mut on = |yes: bool, f: Feature| {
            if yes {
                u.add(f, at);
            }
        };
        let named = match t.kind {
            TrackKind::Audio => SoundTrackNames,
            TrackKind::Subtitle => SubtitleTrackNames,
            _ => TrackNames,
        };
        on(!t.name.is_empty() && t.name != label, named);
        on(t.label != LabelColor::None, TrackLabels);
        on(t.locked || t.position_lock || !t.sync_lock || !t.target || !t.auto_select || t.source != 0 || t.height != 0.0, TrackState);
        on(t.muted && !t.clips.is_empty(), MutedTracks);
        on(t.solo && !t.clips.is_empty(), SoloTracks);
        on(!t.audio.is_empty() || !t.afx.is_empty(), TrackStrip);
        on(t.kind == TrackKind::Subtitle && !t.clips.is_empty(), Subtitles);
        on(t.kind == TrackKind::Subtitle && !t.style.is_empty(), SubtitleStyle);
        on(t.kind == TrackKind::Audio && !t.clips.is_empty(), AudioTracks);
        for c in &t.clips {
            clip(s, t, c, u);
            if let Some(m) = p.media_item(c.media).filter(|m| c.kind == ClipKind::Media && media_settings(m)) {
                u.add(MediaSettings, || m.name.clone());
            }
            if let Some(m) = p.media_item(c.media).filter(|_| c.kind == ClipKind::Media) {
                if !m.fields.is_empty() || m.good {
                    u.add(MediaFields, || m.name.clone());
                }
                if m.limit.is_some() {
                    u.add(Subclips, || m.name.clone());
                }
            }
        }
        for j in joints(t) {
            transition(s, t, &j, u);
        }
        let idle = t.clips.iter().enumerate().filter(|(i, c)| c.tail.is_some() && t.adjacent_next(*i).is_some() || c.head.iter().chain(&c.tail).any(|x| x.off));
        for (_, c) in idle {
            u.add(IdleTransitions, || place(s, t, c));
        }
    }
}
fn media_settings(m: &MediaItem) -> bool {
    !m.color_space_override.is_empty() || m.range_override.is_some() || m.exposure != 0.0 || m.pipeline != ColorPipeline::default() || m.decode != Decode::default()
}
fn markers(list: &[Marker], kind: Feature, at: &str, u: &mut Usage) {
    for m in list {
        let at = || format!("{at}: marker '{}'", m.name);
        u.add(kind, at);
        for (yes, f) in [
            (m.dur.0 > 0, Feature::MarkerRanges),
            (!m.note.is_empty(), Feature::MarkerNotes),
            (m.color != LabelColor::None, Feature::MarkerColors),
            (!m.keywords.is_empty(), Feature::MarkerKeywords),
            (!m.shapes.is_empty(), Feature::MarkerDrawings),
            (m.chapter.is_some(), Feature::Chapters),
            (m.cue.is_some(), Feature::Cues),
        ] {
            if yes {
                u.add(f, at);
            }
        }
    }
}
fn transition(s: &Sequence, t: &Track, j: &crate::walk::Joint, u: &mut Usage) {
    let at = || format!("{} {}", s.track_label(t.id), clock::Clock::of(s).label(s.rate.to_frame_round(j.at)));
    u.add(
        match &*j.tr.kind {
            _ if t.kind == TrackKind::Audio => Feature::AudioCrossfades,
            k if transitions::is_dissolve(k) => Feature::Dissolves,
            k if transitions::is_wipe(k) => Feature::Wipes,
            _ => Feature::OtherTransitions,
        },
        at,
    );
    if !j.tr.params.is_empty() {
        u.add(Feature::TransitionParams, at);
    }
    if j.left.is_some() && j.right.is_some() && j.before.0 != 0 {
        u.add(Feature::TransitionPlacement, at);
    }
}
fn clip(s: &Sequence, t: &Track, c: &Clip, u: &mut Usage) {
    use Feature::*;
    let (video, title) = (t.kind != TrackKind::Audio, c.kind == ClipKind::Title);
    let at = || place(s, t, c);
    let mut on = |yes: bool, f: Feature| {
        if yes {
            u.add(f, at);
        }
    };
    on(!c.enabled, DisabledClips);
    on(c.label != LabelColor::None, ClipLabels);
    on(!c.note.is_empty(), ClipNotes);
    on(!c.role.is_empty(), ClipRoles);
    on(c.keys_go != KeysGo::default(), KeyPolicies);
    on(c.link != 0, Links);
    on(title && t.kind == TrackKind::Video, Titles);
    on(matches!(c.kind, ClipKind::Generator | ClipKind::Comp), Generators);
    on(c.kind == ClipKind::Adjustment, Adjustments);
    on(c.kind == ClipKind::Compound, Compounds);
    on(c.kind == ClipKind::Multicam, Multicams);
    on(c.stream != 0, Streams);
    on(c.channel_mode != 0, ChannelModes);
    on(!c.channel_order.is_empty(), ChannelOrder);
    on(c.speed != 1.0 && !c.freeze && c.remap.len() < 2, Speed);
    on(c.reverse && !c.freeze && c.remap.len() < 2, Reverse);
    on(c.freeze, Freeze);
    on(c.remap.len() > 1 && !c.freeze, SpeedRamps);
    on(c.retime != RetimeMode::Nearest, RetimeQuality);
    on(c.flow != Flow::default(), FlowChoices);
    on(!c.preserve_pitch, PitchFollowsSpeed);
    on(c.stabilization.is_some(), Stabilization);
    on(c.input.is_own(), ClipInput);
    on(!c.fx.is_empty(), VideoEffects);
    on(!c.afx.is_empty(), AudioEffects);
    on(c.grade.is_some(), Grades);
    // what hides something is not one of many looks
    let hides = |k: &str| k == "mosaic" || schemas::video_fx(k).is_some_and(|s| s.category == "blur");
    let in_nodes = || c.grade.iter().flat_map(|g| &g.nodes).filter(|n| n.enabled && !n.fx.is_empty()).map(|n| n.fx.as_str());
    on(in_nodes().chain(c.fx.iter().filter(|e| e.enabled).map(|e| e.kind.as_str())).any(hides), Mosaics);
    on(in_nodes().any(|k| !hides(k)), NodeEffects);
    on(!c.versions.is_empty(), GradeVersions);
    on(c.takes.len() > 1, Takes);
    on(c.group != 0, GradeGroups);
    on(c.fade_in.0 > 0 || c.fade_out.0 > 0, if video { VideoFades } else { AudioFades });
    on([c.fade_in_part, c.fade_out_part].iter().any(|x| *x != Beyond::default()), FadeCurves);
    on(!exact::on_grid(s.rate, c.start) || !exact::on_grid(s.rate, c.end()), SubFrameEdits);
    for p in c.video.iter().chain(c.audio.iter()) {
        let (f, keys) = match &*p.id {
            "position" => (Position, TransformKeys),
            "zoom" => (Zoom, TransformKeys),
            "rotation" => (Rotation, TransformKeys),
            "orient" => (Orient, OtherKeys),
            k if k.starts_with("input_") => (InputSizing, OtherKeys),
            "anchor" => (Anchor, TransformKeys),
            "pitch" if video => (Perspective, OtherKeys),
            "pitch" => (PitchShift, OtherKeys),
            "yaw" => (Perspective, OtherKeys),
            "flip_h" | "flip_v" => (Flip, OtherKeys),
            "crop" => (Crop, CropKeys),
            "crop_soft" => (CropSoftness, OtherKeys),
            "opacity" => (Opacity, OpacityKeys),
            "blend" => (Blend, OtherKeys),
            "fit" => (Scaling, OtherKeys),
            "filter" => (ResizeFilter, OtherKeys),
            "distort" | "distort_edge" => (LensDistortion, OtherKeys),
            "motion_blur" => (MotionBlur, OtherKeys),
            "volume" => (Volume, VolumeKeys),
            "pan" => (Pan, PanKeys),
            "fade_curve" | "fade_in_curve" | "fade_out_curve" => (FadeCurves, OtherKeys),
            _ => (Stabilization, OtherKeys),
        };
        on(true, f);
        animated(p, keys, &mut on);
    }
    for p in c.gen_params.iter().filter(|_| title) {
        let f = match schemas::title().def(&p.id).map_or("", |d| d.group) {
            _ if &*p.id == "text" => continue,
            _ if t.kind == TrackKind::Subtitle => SubtitleStyle,
            "stroke" => TitleStroke,
            "shadow" => TitleShadow,
            "box" => TitleBox,
            "line" => TitleLine,
            "animation" | "hold" | "letters" | "roll" => TitleAnimation,
            _ => TitleStyle,
        };
        on(true, f);
        animated(p, OtherKeys, &mut on);
    }
    // characters that look different
    on(title && !c.runs.is_empty(), if t.kind == TrackKind::Subtitle { SubtitleStyle } else { TitleStyle });
    markers(&c.markers, ClipMarkers, &c.name, u);
}
fn animated(p: &ParamValue, keys: Feature, on: &mut impl FnMut(bool, Feature)) {
    let Some(k) = p.keys.as_ref().filter(|k| !k.is_empty()) else { return };
    on(true, keys);
    let inner = &k[..k.len() - 1];
    on(inner.iter().any(|k| !matches!(k.interp, Interp::Linear | Interp::Hold)), Feature::EasedKeys);
    on(inner.iter().any(|k| k.interp == Interp::Hold), Feature::HoldKeys);
}

#[cfg(test)]
mod tests {
    use super::*;
    use pn_base::*;
    use std::collections::HashSet;
    #[test]
    fn texts_are_distinct() {
        let texts: HashSet<&str> = Feature::ALL.iter().map(|f| f.text()).collect();
        assert_eq!(texts.len(), Feature::ALL.len());
    }
    #[test]
    fn finds_what_is_there() {
        let mut p = Project::default();
        let mut c = Clip { id: 5, dur: Time::SECOND, speed: 2.0, enabled: false, ..Default::default() };
        c.video.set_f(schemas::clip_video(), "opacity", 50.0).unwrap();
        c.video
            .set_keys(
                schemas::clip_video(),
                "position",
                vec![Keyframe::vec(Time::ZERO, [1.; 4]).with(Interp::Bezier), Keyframe::vec(Time::SECOND, [2.; 4])],
            )
            .unwrap();
        let t = Track { id: 4, name: "Dialogue".into(), clips: vec![c.into()], ..Default::default() };
        let s = Sequence { id: 3, video: vec![t.into()], ..Default::default() };
        let id = p.add_sequence(s);
        let u = inventory(&p, p.seq(id).unwrap(), true);
        use Feature::*;
        for f in [DisabledClips, Speed, Opacity, Position, TransformKeys, EasedKeys, TrackNames] {
            assert!(u.has(f), "{f:?}");
        }
        assert!(!u.has(OpacityKeys) && !u.has(Grades));
        let mut n = Notes::default();
        u.report(&[Opacity, Speed], Outcome::Dropped, &mut n);
        let v = n.into_vec();
        assert!(v.iter().any(|w| w.to_string() == "not carried over: disabled clips (V1 '' 00:00:00:00)"), "{v:?}");
        assert!(v.iter().all(|w| w.what != "opacity"));
    }
    /// What is said of single clips is in no document: it is told.
    #[test]
    fn how_a_clip_is_read_is_told() {
        use pn_model::camera_rules::Reading;
        for (input, told) in [(Reading::default(), false), (Reading { space: "nlog".into(), full: None, ..Default::default() }, true), (Reading { space: String::new(), full: Some(true), ..Default::default() }, true)] {
            let mut p = Project::default();
            let m = p.add_media(MediaItem { name: "m".into(), ..Default::default() });
            let c = Clip { id: p.new_id(), media: m, dur: Time::SECOND, input, ..Default::default() };
            let t = Track { id: p.new_id(), clips: vec![c.into()], ..Default::default() };
            let s = p.add_sequence(Sequence { video: vec![t.into()], ..Default::default() });
            let u = inventory(&p, p.seq(s).unwrap(), false);
            assert_eq!(u.has(Feature::ClipInput), told);
        }
    }
}
