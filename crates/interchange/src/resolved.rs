//! A timeline as other applications must see it: what Pounce decides while it plays (disabled parameters, channels prescribed by the media) is
//! decided before it is written. Courses of keyframes that no format has a place for are written frame by frame.
use crate::notes::Notes;
use crate::walk;
use pn_base::*;
use pn_model::*;
use std::sync::Arc;

/// Disabled parameters at their defaults, disabled transitions as cuts, disabled keyframes left out, sound clips with the channels their media prescribes, pictures scaled as their
/// timeline says (no format has a place for it).
pub(crate) fn resolved(p: &Project, seq: Id, notes: &mut Notes) -> Project {
    let mut out = p.clone();
    for s in walk::timelines(p, seq) {
        let Some(slot) = out.sequences.get_mut(&s.id) else { continue };
        for (t, new) in s.tracks().zip(Arc::make_mut(slot).tracks_mut()) {
            let at = || format!("{} of {}", s.track_label(t.id), s.name);
            let mut settings = [t.audio.clone(), t.style.clone()];
            if enabled_in(&mut settings) {
                notes.dropped(DISABLED, at());
                let t = Arc::make_mut(new);
                [t.audio, t.style] = settings;
            }
            let frame = s.rate.frame_dur();
            let mut audio = new.audio.clone();
            if spelled(schemas::track_audio(), &mut audio, Time::ZERO, (Time::ZERO, s.duration()), frame) {
                notes.approximated(SPELLED, at());
                Arc::make_mut(new).audio = audio;
            }
            for (i, c) in t.clips.iter().enumerate() {
                let mut x = (**c).clone();
                if enabled_in(clip_params(&mut x)) {
                    notes.dropped(DISABLED, walk::place(s, t, c));
                }
                // (in a transition it plays beyond its ends)
                let more = |t: &Option<Transition>| t.as_ref().map_or(Time::ZERO, |t| t.dur);
                let (from, to) = (x.key_origin, x.key_origin + x.dur);
                let span = (from - more(&x.head), to + more(&x.tail));
                let spell = |sc, set: &mut ParamSet| spelled(sc, set, from, span, frame);
                let title = x.kind == ClipKind::Title && spell(schemas::title(), &mut x.gen_params);
                if spell(schemas::clip_video(), &mut x.video) | spell(schemas::clip_audio(), &mut x.audio) | title {
                    notes.approximated(SPELLED, walk::place(s, t, c));
                }
                if [&c.video, &c.audio, &c.gen_params].into_iter().any(|p| p.iter().any(|v| v.axes.is_some())) {
                    notes.approximated(AXES, walk::place(s, t, c));
                }
                if t.kind == TrackKind::Video && (c.kind == ClipKind::Media || c.is_nested()) {
                    s.spell_out(&mut x);
                }
                // one that is off plays as a cut
                for edge in [&mut x.head, &mut x.tail] {
                    if edge.take_if(|t| t.off).is_some() {
                        notes.dropped("disabled transitions", walk::place(s, t, c));
                    }
                }
                if t.kind == TrackKind::Audio && c.kind == ClipKind::Media && c.channel_mode == 0 {
                    x.channel_mode = p.media_item(c.media).map_or(0, |m| m.channel_mode);
                }
                if t.kind == TrackKind::Audio && c.kind == ClipKind::Media && c.channel_order.is_empty() {
                    x.channel_order = p.media_item(c.media).map_or(vec![], |m| m.channel_order.clone());
                }
                if x != **c {
                    Arc::make_mut(new).clips[i] = Arc::new(x);
                }
            }
        }
    }
    out
}
const AXES: &str = "keyframes of single axes: written as keyframes of the whole, of every frame";
const SPELLED: &str = "curves and repeats of keyframes: written as keyframes of every frame";
/// What no format has (free curves and paths, courses, what repeats outside of the keyframes) as a keyframe on every frame of `span`, counted
/// from `base`; whether there was any.
fn spelled(s: &ParamSchema, p: &mut ParamSet, base: Time, span: (Time, Time), frame: Time) -> bool {
    let odd = |v: &&ParamValue| {
        v.keys.as_ref().is_some_and(|k| v.axes.is_some() || k.len() > 1 && ( !v.around.stays() || k[..k.len() - 1].iter().any(|k| k.interp.is_free() || k.interp.is_course())))
    };
    let ids: Vec<Arc<str>> = p.iter().filter(odd).map(|v| v.id.clone()).collect();
    let mut any = false;
    for id in ids {
        let (Some(i), Some(v)) = (s.find(&id), p.find(&id)) else { continue };
        let (Some(k), d) = (v.keys.clone(), &s.defs[i]) else { continue };
        let (first, last) = (k[0].t, k[k.len() - 1].t);
        let (a, b) = if v.around.stays() { (span.0.max(first), span.1.min(last)) } else { span };
        let (a, b) = ((a - base).0.div_euclid(frame.0), (b - base).0.div_euclid(frame.0) + 1);
        let at = |n: i64| base + Time(n * frame.0);
        let mut keys: Vec<Keyframe> = vec![];
        for n in a..=b.max(a) {
            let v = p.get(s, i, at(n));
            // of a stretch that stands still the two ends
            if let [.., x, y] = keys[..]
                && x.v == v
                && y.v == v
            {
                keys.pop();
            }
            keys.push(Keyframe::vec(at(n), v).with(if d.ty.discrete() { Interp::Hold } else { Interp::Linear }));
        }
        // (fails for texts only, and they have no keyframes)
        any |= p.set_around(s, &id, Around::STAY).and_then(|()| p.replace_keys(s, &id, keys)).is_ok();
    }
    any
}
const DISABLED: &str = "disabled parameters and keyframes";
fn clip_params(c: &mut Clip) -> impl Iterator<Item = &mut ParamSet> {
    [&mut c.video, &mut c.audio, &mut c.gen_params].into_iter().chain(c.head.iter_mut().chain(&mut c.tail).map(|t| &mut t.params))
}
fn enabled_in<'a>(sets: impl IntoIterator<Item = &'a mut ParamSet>) -> bool {
    sets.into_iter().map(enabled_only).filter(|any| *any).count() > 0
}
/// Removes what is disabled; true if there was anything.
pub(crate) fn enabled_only(s: &mut ParamSet) -> bool {
    let off: Vec<Arc<str>> = s.iter().filter(|p| s.is_off(&p.id)).map(|p| p.id.clone()).collect();
    for id in &off {
        s.reset(id);
    }
    let disabled = |p: &ParamValue| p.keys.iter().flat_map(|k| k.iter()).filter(|k| k.off).map(|k| k.t).collect::<Vec<Time>>();
    let keys: Vec<(Arc<str>, Vec<Time>)> = s.iter().map(|p| (p.id.clone(), disabled(p))).filter(|k| !k.1.is_empty()).collect();
    for (id, times) in &keys {
        // the first key last: when all are disabled its value stands
        for t in times.iter().rev() {
            s.remove_key(id, *t, Time::ZERO);
        }
    }
    !off.is_empty() || !keys.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disabled_is_default() {
        let schema = schemas::clip_video();
        let key = |t: i64, v: f32, off: bool| Keyframe { off, ..Keyframe::new(Time::SECOND * t, v) };
        let mut s = ParamSet::default();
        s.set_f(schema, "rotation", 10.0).unwrap();
        s.set_off(schema, "rotation", true).unwrap();
        s.set_f(schema, "blend", 2.0).unwrap();
        s.set_keys(schema, "opacity", vec![key(0, 10.0, false), key(1, 20.0, true), key(2, 30.0, false)]).unwrap();
        let mut all = ParamSet::default();
        all.set_keys(schema, "opacity", vec![key(0, 10.0, true), key(1, 20.0, true)]).unwrap();
        let look = |s: &ParamSet| (0..5).map(|t| s.float(schema, "opacity", Time::SECOND * t / 2)).collect::<Vec<_>>();
        let before = (look(&s), look(&all));
        assert!(enabled_only(&mut s) && enabled_only(&mut all) && !enabled_only(&mut s));
        assert_eq!((look(&s), look(&all)), before);
        assert_eq!((s.find("rotation"), s.keys("opacity").unwrap().len(), all.keys("opacity")), (None, 2, None));
        assert!(s.find("blend").is_some());
    }
}
