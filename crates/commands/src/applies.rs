//! What a parameter can have an effect on. A clip of every kind has the same two sets in the file; what does nothing there is refused with the reason and
//! with what it would work on (W4 of gate V-6, run 5; every row is measured in tests/effects.rs). For agents and the command line: the window does not
//! offer these.
use crate::tools::objects;
use crate::tools::params::Target;
use crate::*;

/// What a clip is, as far as its parameters are concerned.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Sort {
    Footage,
    Still,
    Generator,
    Title,
    Subtitle,
    Adjustment,
    Nested,
    Composition,
    Sound,
    NestedSound,
}
pub fn sort(p: &Project, seq: &Sequence, clip: Id) -> Option<Sort> {
    let (t, _, c) = seq.find(clip)?;
    Some(match (t.kind, c.kind) {
        (TrackKind::Audio, ClipKind::Compound | ClipKind::Multicam) => Sort::NestedSound,
        (TrackKind::Audio, _) => Sort::Sound,
        (TrackKind::Subtitle, _) => Sort::Subtitle,
        (_, ClipKind::Title) => Sort::Title,
        (_, ClipKind::Generator) => Sort::Generator,
        (_, ClipKind::Adjustment) => Sort::Adjustment,
        (_, ClipKind::Compound | ClipKind::Multicam) => Sort::Nested,
        (_, ClipKind::Comp) => Sort::Composition,
        _ if p.media.get(&c.media).is_some_and(|m| m.info.is_still()) => Sort::Still,
        _ => Sort::Footage,
    })
}
fn sound(s: Sort) -> bool {
    matches!(s, Sort::Sound | Sort::NestedSound)
}
/// The other half of a clip: its sound, or its picture.
fn partner(seq: &Sequence, clip: Id) -> Option<Id> {
    let (t, _, c) = seq.find(clip)?;
    let heard = t.kind == TrackKind::Audio;
    seq.tracks().filter(|x| (x.kind == TrackKind::Audio) != heard && x.kind != TrackKind::Subtitle).flat_map(|x| &x.clips).find(|x| c.link != 0 && x.link == c.link).map(|x| x.id)
}
/// "its sound is clip:79", "it has no sound of its own"
fn half(seq: &Sequence, clip: Id, what: &str) -> String {
    partner(seq, clip).map_or_else(|| format!("no {what} is linked to it"), |i| format!("its {what} is clip:{i}"))
}
/// Why a parameter does nothing on a target. None: it has an effect there, or is none of its parameters.
pub(crate) fn idle(p: &Project, seq: &Sequence, t: &Target, id: &str) -> Option<String> {
    let name = |c: Id| seq.clip(c).map_or_else(String::new, |k| format!("clip:{c} {}", k.name));
    match t {
        Target::Clip(c) => {
            let k = seq.clip(*c)?;
            let s = sort(p, seq, *c)?;
            // (pitch is both: the tilt of a picture, the height of a sound)
            let of_sound = schemas::clip_audio().def(id).is_some() && id != "pitch" || matches!(id, "channel_mode" | "channel_order" | "preserve_pitch");
            let of_picture = schemas::clip_video().def(id).is_some() && id != "pitch" || matches!(id, "retime" | "flow_range" | "flow_quality" | "freeze" | "color_space" | "range" | "alpha") || id.starts_with("stab_");
            let what = match s {
                Sort::Footage | Sort::Still | Sort::Nested => "a picture",
                Sort::Generator => "a generator",
                Sort::Composition => "a composition",
                Sort::Title => "a title",
                Sort::Subtitle => "a subtitle",
                Sort::Adjustment => "an adjustment",
                Sort::Sound | Sort::NestedSound => "sound",
            };
            if of_sound && !sound(s) {
                return Some(format!("{id} is of sound, and {} is {what}: {}", name(*c), half(seq, *c, "sound")));
            }
            if of_picture && sound(s) {
                return Some(format!("{id} is of a picture, and {} is sound: {}", name(*c), half(seq, *c, "picture")));
            }
            match id {
                "speed" | "reverse" | "freeze" if !matches!(s, Sort::Footage | Sort::Nested | Sort::Sound | Sort::NestedSound) => {
                    Some(format!("{id} is of media that moves, and {} is {}", name(*c), if s == Sort::Still { "a still" } else { what }))
                }
                "range" if matches!(s, Sort::Footage | Sort::Still) && p.media.get(&k.media).is_some_and(|m| of_rgb(m)) => {
                    Some(format!("range is of pictures in Y'CbCr, and those of {} are RGB, which has the full range", name(*c)))
                }
                id if id.starts_with("raw_") && !p.media.get(&k.media).is_some_and(|m| m.is_raw()) => Some(format!("{id} is of camera RAW, and {} is none", name(*c))),
                "color_space" | "range" | "alpha" if !matches!(s, Sort::Footage | Sort::Still) => Some(format!("{id} says how a recorded picture is read, and {} is {what}", name(*c))),
                "stretch" if s == Sort::NestedSound => Some(format!("stretch is of the sound of media; {} is the mix of a timeline, which is always stretched as a whole (general)", name(*c))),
                "channel_mode" | "channel_order" if s == Sort::NestedSound => Some(format!("{id} is of the sound of media; {} is the mix of a timeline", name(*c))),
                "field_yaw" | "field_pitch" | "field_roll" if !pn_audio::recorded_field(p, k) => {
                    Some(format!("{id} turns a recording of a sound field (ambisonic), and {} is none: field_on=true puts it into the field, field_azimuth and field_elevation say where", name(*c)))
                }
                "field_on" | "field_azimuth" | "field_elevation" | "field_spread" if pn_audio::recorded_field(p, k) => {
                    Some(format!("{id} is of a sound that is put into a sound field, and {} is a recording of one: field_yaw, field_pitch and field_roll turn it", name(*c)))
                }
                "pan" if pn_audio::put_into_field(p, k) => Some(format!("pan: {} is in the sound field (field_on), where field_azimuth says where it is", name(*c))),
                "alpha" if k.kind == ClipKind::Media && p.media.get(&k.media).is_some_and(|m| crate::tools::decode::get(m, "alpha").is_none()) => {
                    Some(format!("alpha is of pictures that have an alpha channel, and those of {} have none", name(*c)))
                }
                "sphere" | "look_yaw" | "look_pitch" | "look_roll" | "look_fov" if !(seq.sphere || k.video.i(schemas::clip_video(), schemas::cv::SPHERE, k.key_origin) != 0 || p.media.get(&k.media).map_or_else(|| p.seq(k.sequence).is_some_and(|s| s.sphere), |m| m.around(k.stream) > 0.0)) => {
                    Some(format!("{id} is of 360 pictures, and {} is none in a flat timeline", name(*c)))
                }
                "aperture" | "point" if !p.media.get(&k.media).is_some_and(|m| k.kind == ClipKind::Media && m.depth_track().is_some()) => Some(format!("{id} is of footage that was recorded with depth, and {} has none (the effect focus guesses it)", name(*c))),
                "convergence" | "swap_eyes" if !p.media.get(&k.media).is_some_and(|m| k.kind == ClipKind::Media && m.both_eyes(k.stream)) => Some(format!("{id} is of footage of both eyes, and {} has one picture", name(*c))),
                // (the right eye brought onto the left one, and floating windows: a flat timeline shows one picture)
                "align_vertical" | "align_roll" | "align_zoom" | "window_left" | "window_right" if !seq.stereo => {
                    Some(format!("{id} is of a timeline of both eyes, and '{}' has one picture: timeline(op=settings, values: {{stereo: true}})", seq.name))
                }
                "retime" | "flow_range" | "flow_quality" if s != Sort::Footage => Some(format!("{id} is of the frames of media that moves, and {} is {}", name(*c), if s == Sort::Still { "a still" } else { what })),
                id if id.starts_with("upscale") && !matches!(s, Sort::Footage | Sort::Still) => Some(format!("{id} makes more pixels than were recorded, and {} is {what}: it is drawn as large as it is shown", name(*c))),
                id if id.starts_with("input_") && s == Sort::Adjustment => Some(format!("{id} is of the picture inside of its own frame, and {} has none of its own: position and zoom move what is below it", name(*c))),
                "fit" if matches!(s, Sort::Generator | Sort::Composition | Sort::Title | Sort::Subtitle | Sort::Adjustment) => Some(format!("fit is of pictures with a size of their own; {} is {what}, made as large as the timeline: zoom scales it", name(*c))),
                // (footage may be told before it is analysed, see `later`)
                "stab_strength" | "stab_zoom" if k.stabilization.is_none() && s != Sort::Footage => Some(format!("{id}: {} is {}, which is not stabilised", name(*c), if s == Sort::Still { "a still" } else if s == Sort::Nested { "a nested timeline" } else { what })),
                _ => None,
            }
        }
        // a grade is of a picture
        Target::Node(c, _) if sort(p, seq, *c).is_some_and(sound) => Some(format!("{id} is of a grade, and {} is sound: {}", name(*c), half(seq, *c, "picture"))),
        Target::Node(c, n) if matches!(id, "blend" | "join" | pn_model::shapes::CURVES) => {
            let clip = seq.clip(*c).and_then(|c| c.grade.as_ref());
            let line = p.seq(*c).and_then(|s| s.grade.as_ref());
            let all = clip.into_iter().chain(line).chain(p.groups.iter().filter(|g| g.id == *c).flat_map(|g| g.pre.iter().chain(&g.post)));
            let x = all.flat_map(|g| &g.nodes).find(|x| x.id == *n)?;
            match (id, x.kind) {
                (pn_model::shapes::CURVES, NodeType::Corrector) => (!x.params.animated(id)).then(|| format!("{id} is of the keyframes of curves, and node:{c}/{n} has none: keyframe op=add param={id} makes one")),
                ("blend", NodeType::Parallel) => Some(format!("blend is of a layer mixer, where one picture lies over another; node:{c}/{n} is a parallel mixer, which joins its inputs: opacity is its share, join says whether it is their average or the sum of what they change")),
                ("join", NodeType::Layer) => Some(format!("join is of a parallel mixer, whose inputs are side by side; node:{c}/{n} is a layer mixer, where one picture lies over another: blend says how")),
                _ => None,
            }
        }
        Target::Window(w) if matches!(id, "size" | "track_scale" | pn_model::shapes::POINTS) || id.starts_with("matte_") => {
            let clips = seq.tracks().flat_map(|t| &t.clips).filter_map(|c| c.grade.as_ref());
            let all = clips.chain(seq.grade.iter()).chain(p.groups.iter().flat_map(|g| g.pre.iter().chain(&g.post)));
            let x = all.flat_map(|g| &g.nodes).flat_map(|n| &n.windows).find(|x| x.id == *w)?;
            if id == pn_model::shapes::POINTS {
                let own = matches!(x.kind, WindowType::Polygon | WindowType::Bezier);
                return (!own || !x.params.animated(id)).then(|| format!("{id} is of the keyframes of the points of a polygon or a curve, and window:{w} has none: keyframe op=add param={id} makes one"));
            }
            if id.starts_with("matte_") {
                return (x.kind != WindowType::Matte).then(|| format!("{id} is of the mask of an outline; window:{w} is a shape: softness is its edge"));
            }
            (x.kind == WindowType::Gradient).then(|| format!("{id} is of a shape with an outside; window:{w} is a gradient: softness is its length, center and rotation its place"))
        }
        Target::Master if id.starts_with("duck_") && schemas::track_audio().def(id).is_some() => {
            Some(format!("{id}: the main output has nothing to duck under; ducking is of audio tracks (track:A1 duck_source=A2)"))
        }
        Target::Master if matches!(id, pn_model::duck::GATE_KEY | pn_model::duck::COMP_KEY) && schemas::track_audio().def(id).is_some() => {
            Some(format!("{id}: the main output listens to itself; audio tracks and buses can listen to another track (track:A1 {id}=A2)"))
        }
        Target::Master | Target::Bus(_) if id == "delay" && schemas::track_audio().def(id).is_some() => {
            Some(format!("delay: {} is the time that everything in it is heard at; delay is of audio tracks", if matches!(t, Target::Master) { "the main output" } else { "a bus" }))
        }
        Target::Master if PLACES.contains(&id) => Some(format!("{id} says where a track or bus is in a main output of 5.1 or 7.1; the main output itself is in no place")),
        Target::Bus(i) if PLACES.contains(&id) => nowhere(seq, *i, id),
        Target::Track(i) if PLACES.contains(&id) && seq.track(*i)?.kind == TrackKind::Audio => nowhere(seq, *i, id),
        Target::Track(i) => {
            let k = seq.track(*i)?.kind;
            let l = seq.track_label(*i);
            let own = objects::track().def(id).is_some();
            let audio = schemas::track_audio().def(id).is_some();
            (k != TrackKind::Audio && audio && !own).then(|| {
                let a: Vec<String> = seq.audio.iter().map(|t| seq.track_label(t.id)).collect();
                format!("{id} is of sound, and track:{l} is a {} track: the sound is on {}", if k == TrackKind::Subtitle { "subtitle" } else { "picture" }, if a.is_empty() { "no track yet".into() } else { a.join(", ") })
            })
        }
        Target::Media(m) => of_media(p.media.get(m)?, id),
        _ => None,
    }
}
/// Where a strip is in a main output of more than two channels.
const PLACES: [&str; 3] = ["pan_depth", "divergence", "lfe"];
fn nowhere(seq: &Sequence, strip: Id, id: &str) -> Option<String> {
    let f = seq.feed(strip)?;
    if seq.placed(strip) {
        return None;
    }
    if f.channels != BedChannels::Panned && seq.goes_into(strip).pairs() > 1 {
        return Some(format!("{id} says where the panner puts it, and this goes to certain channels ({}): audio_bus(op=route, channels=panned)", f.channels.id()));
    }
    if seq.bus(strip).is_some() && f.format.pairs() > 1 || seq.keeps(strip) > 1 {
        return Some(format!("{id} is of a strip of two channels: a {} of {} goes on channel by channel", if seq.bus(strip).is_some() { "bus" } else { "track" }, f.format.id()));
    }
    if f.out != 0 || f.sends_only {
        return Some(format!("{id} says where it is in an output of 5.1 or 7.1, and this goes into {}", if f.sends_only { "its sends alone".to_string() } else { format!("a bus that is {}", seq.goes_into(strip).id()) }));
    }
    (seq.main_format.pairs() < 2).then(|| format!("{id} says where it is in a main output of 5.1 or 7.1, and that of '{}' is {}: track(op=set, track=master, values={{format: \"5.1\"}})", seq.name, seq.main_format.id()))
}
/// It is one of the parameters of a target that can have an effect, in this table.
pub(crate) fn in_set(p: &Project, seq: &Sequence, t: &Target, s: &ParamSchema, id: &str) -> bool {
    // (what a plug-in keeps for itself is offered to nobody)
    if s.def(id).is_some_and(|d| d.group == pn_model::plugins::SECRET) {
        return false;
    }
    if let (Target::Clip(c), true) = (t, s.id == schemas::clip_audio().id) {
        if sort(p, seq, *c).is_some_and(|x| !sound(x)) {
            return false;
        }
    }
    idle(p, seq, t, id).is_none()
}
/// The same of a media item.
pub(crate) fn of_media(m: &MediaItem, id: &str) -> Option<String> {
    let picture = ["color_space", "space", "range", "exposure", "mode", "lut", "lut_input", "lut_output", "lut_mix", "look", "look_mix", "proxy", "proxy_path"];
    if picture.contains(&id) && !m.info.has_video() {
        return Some(format!("{id} is of a picture, and media:{} {} has none, it is sound", m.id, m.name));
    }
    (matches!(id, "channel_mode" | "channel_order" | "audio_map") && m.info.audio.is_empty()).then(|| format!("{id} is of sound, and media:{} {} has none", m.id, m.name))
}
/// Its pictures are RGB as they are read: photographs, drawings, raw. Levels are of Y'CbCr.
pub(crate) fn of_rgb(m: &MediaItem) -> bool {
    m.info.video.first().is_some_and(|v| v.codec == "image" || v.raw)
}
pub(crate) fn check_media(m: &MediaItem, id: &str) -> Result<()> {
    match of_media(m, id).filter(|_| pn_model::actor() != "person") {
        Some(why) => bail!("{why}; nothing was done"),
        None => Ok(()),
    }
}
/// The switch that a parameter waits for, where it has one: (schema, what begins so, the switch).
const SWITCHES: &[(&str, &[&str], &str)] = &[
    ("track_audio", &["eq1_", "eq2_", "eq3_", "eq4_", "eq5_", "eq6_"], "eq_on"),
    ("track_audio", &["gate_"], "gate_on"),
    ("track_audio", &["comp_"], "comp_on"),
    ("track_audio", &["lim_"], "lim_on"),
    ("track_audio", &["duck_"], "duck_on"),
    ("clip_audio", &["field_azimuth", "field_elevation", "field_spread"], "field_on"),
    ("node", &["qual_"], "qual_on"),
    ("title", &["shadow_"], "shadow"),
    ("title", &["box_"], "box"),
    ("title", &["line_color", "line_width"], "line"),
];
/// What a parameter waits for, in words, as its set is now. None: nothing.
fn waits(ps: &ParamSet, s: &ParamSchema, id: &str) -> Option<String> {
    let off = |k: &str| s.def(k).is_some() && !ps.animated(k) && (ps.float(s, k, Time::ZERO) < 0.5 || ps.is_off(k));
    if let Some((_, _, switch)) = SWITCHES.iter().find(|x| x.0 == s.id && x.2 != id && x.1.iter().any(|b| id.starts_with(b))).filter(|x| off(x.2)) {
        return Some(format!("{switch} is off, it has an effect with {switch}=true"));
    }
    // a band of the equaliser by its type
    let (band, what) = id.split_once('_').filter(|(b, _)| s.id == "track_audio" && b.len() == 3 && b.starts_with("eq"))?;
    let ty = format!("{band}_type");
    let d = s.def(&ty).filter(|_| what != "type" && !ps.animated(&ty))?;
    match *d.choices.get(ps.float(s, &ty, Time::ZERO) as usize)? {
        "off" => Some(format!("{ty} is off")),
        t @ ("low_cut" | "high_cut" | "notch") if what == "gain" => Some(format!("{ty} is {t}, which has no gain")),
        _ => None,
    }
}
/// What was changed and has an effect only after something else is said.
pub(crate) fn later(name: &str, s: &ParamSchema, before: &ParamSet, after: &ParamSet, id: &str) {
    if pn_model::actor() == "person" || before.find(id) == after.find(id) && before.is_off(id) == after.is_off(id) {
        return;
    }
    if let Some(why) = waits(after, s, id) {
        value::warn(format!("{id} of {name}: {why}"))
    }
}
/// The same of a clip that is not stabilised.
pub(crate) fn later_of_clip(seq: &Sequence, t: &Target, id: &str, v: &Value) {
    if let (Target::Clip(c), "stab_strength" | "stab_zoom", true) = (t, id, pn_model::actor() != "person") {
        let now = |c: &ClipRef| c.video.float(schemas::clip_video(), id, Time::ZERO) as f64;
        if seq.clip(*c).is_some_and(|c| c.stabilization.is_none() && v.as_f64().is_none_or(|v| (v - now(c)).abs() > 1e-6)) {
            value::warn(format!("{id}: clip:{c} is not stabilised yet, it has an effect after stabilize(op=analyze)"))
        }
    }
}
/// A picture has the set of a sound too, for nothing: what both sets have is of its own (pitch is a tilt there).
pub(crate) fn of_other_half(seq: &Sequence, t: &Target, s: &ParamSchema, id: &str) -> bool {
    matches!(t, Target::Clip(c) if s.id == schemas::clip_audio().id && schemas::clip_video().def(id).is_some() && seq.find(*c).is_some_and(|f| f.0.kind != TrackKind::Audio))
}
/// Refuses it for agents and the command line.
pub(crate) fn check(p: &Project, seq: &Sequence, t: &Target, id: &str) -> Result<()> {
    if pn_model::actor() != "person" {
        if let Some(why) = idle(p, seq, t, id) {
            bail!("{why}; nothing was done")
        }

    }
    Ok(())
}
/// The clips of a grade: sound is left out, and that is said; nothing but sound is refused.
pub(crate) fn pictures(seq: &Sequence, clips: Vec<Id>) -> Result<Vec<Id>> {
    let is_sound = |c: &Id| seq.find(*c).is_some_and(|f| f.0.kind == TrackKind::Audio);
    let (out, left): (Vec<Id>, Vec<Id>) = clips.into_iter().partition(|c| !is_sound(c));
    if left.is_empty() {
        return Ok(out);
    }
    let list = |l: &[Id]| l.iter().take(8).map(|c| format!("clip:{c}")).collect::<Vec<_>>().join(", ") + if l.len() > 8 { ", …" } else { "" };
    if out.is_empty() {
        bail!("{} is sound, and a grade is of a picture{}; nothing was done", list(&left), left.first().map_or(String::new(), |c| format!(": {}", half(seq, *c, "picture"))))
    }
    if pn_model::actor() != "person" {
        value::warn(format!("{} of {} clips are sound and have no picture to grade: {}", left.len(), left.len() + out.len(), list(&left)))
    }
    Ok(out)
}
/// What is linked to clips and not one of them: it stays as it is, and that is said.
pub(crate) fn linked_stay(seq: &Sequence, clips: &[Id], what: &str, how: &str) {
    if pn_model::actor() == "person" {
        return;
    }
    let all = pn_model::edit::expand_linked(seq, clips);
    let rest: Vec<String> = all.iter().filter(|c| !clips.contains(c)).map(|c| format!("clip:{c}")).collect();
    if !rest.is_empty() {
        value::warn(format!("{} linked to it stays {what}: {how}", rest.join(", ")))
    }
}
