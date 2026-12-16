//! A multicam clip whose angle shows one recording at a moment, plain and as large as its timeline, and nothing else there: it is drawn as a clip of that
//! recording, read and sized once, as the recording is drawn on its own. Through its timeline the picture of one that is scaled or turned was resampled twice,
//! and in another way: an extended clip (`model op=generate kind=extend`, a multicam clip of one angle) did not show what it showed before.
use pn_base::Time;
use pn_model::*;

/// The clip as a clip of that recording at `t` of the timeline that it is on; None where its timeline shows more, or shows it otherwise.
pub(crate) fn of(p: &Project, c: &Clip, t: Time) -> Option<Clip> {
    if c.kind != ClipKind::Multicam || !c.shared.is_empty() {
        return None;
    }
    // its grade goes onto the recording where it replaces that of the angle; one that is made over the angle's picture is made there
    let graded = c.own_grade().is_some() || c.group != 0;
    if graded && c.angle_grade != AngleGrade::Replace {
        return None;
    }
    let seq = p.seq(c.sequence)?;
    if seq.sphere || seq.album || seq.grade.is_some() || !seq.sizing.is_empty() || seq.fx.iter().any(|f| f.enabled) {
        return None;
    }
    let tr = seq.video.get(c.angle as usize)?;
    if tr.fx.iter().any(|f| f.enabled) || tr.clips.iter().any(|x| x.head.as_ref().is_some_and(|h| !h.off) || x.tail.is_some()) {
        return None;
    }
    let nt = seq.rate.from_frame(p.shown(c, TrackKind::Video, t).frame(&seq.frames()));
    if seq.subs.iter().any(|s| !s.muted && s.at(nt).is_some_and(|(_, x)| x.end() > nt)) {
        return None;
    }
    let (_, k) = tr.at(nt).filter(|(_, k)| k.end() > nt)?;
    let sc = schemas::clip_video();
    // (scaling and its filter do nothing to a picture as large as its frame)
    let plain = k.video.iter().all(|v| matches!(&*v.id, "fit" | "filter") || (v.keys.is_none() && v.text.is_none() && sc.def(&v.id).is_some_and(|d| d.def == v.v)));
    let still = k.speed == 1.0 && !k.reverse && !k.freeze && k.remap.is_empty() && k.fade_in.0 == 0 && k.fade_out.0 == 0;
    let bare = k.grade.is_none() && k.group == 0 && k.trims.is_empty() && k.stabilization.is_none() && !k.fx.iter().any(|f| f.enabled);
    if !k.enabled || k.kind != ClipKind::Media || !plain || !still || !bare || pn_model::links::resolved(p, seq, k, nt).is_some() {
        return None;
    }
    let m = p.media.get(&k.media)?;
    let v = m.info.video.get(k.stream as usize).or(m.info.video.first())?;
    let whole = |x: Time| seq.rate.from_frame(seq.rate.to_frame(x)) == x;
    if (v.width, v.height) != (seq.width, seq.height) || (v.par - 1.0).abs() > 1e-6 || v.rate != seq.rate || !whole(k.start) || !whole(k.src_in) {
        return None;
    }
    // the timeline's time is the recording's, by so much
    let shift = k.src_in - k.start;
    let mut x = c.clone();
    (x.kind, x.media, x.stream, x.input, x.sequence, x.angle) = (ClipKind::Media, k.media, k.stream, k.input.clone(), 0, 0);
    (x.grade, x.grade_off, x.angle_grade) = (c.own_grade().cloned(), false, AngleGrade::default());
    x.src_in = c.src_in + shift;
    x.remap.iter_mut().for_each(|r| r.src = r.src + shift);
    Some(x)
}
