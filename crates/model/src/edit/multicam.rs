//! Multicam timelines. An angle is the video track and the audio track of the same index, with one name; its recordings lie on them where
//! the common clock puts them. Clips that show a multicam timeline choose the angle; what is done here keeps them in sync with each other.
use super::nest::{check_rate, standard_rate, timeline_rate, unused_name};
use super::primitives::{fresh_ids, unscale};
use super::refit::Met;
use super::source::{SLOP, Src};
use super::transaction::{Ed, MAX_TIMELINE, Sel, Tr, all_or_nothing, in_place, tx};
use crate::model::*;
use pn_base::*;
use std::collections::HashMap;
use std::sync::Arc;

/// Angles a multicam timeline can have: what a person can tell apart, and what the keys and grids are made for.
pub const MAX_ANGLES: usize = 64;

/// One file of an angle.
#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    pub media: Id,
    /// Moment of the common clock at which its time 0 lies.
    pub at: Time,
    /// Its seconds per second of the common clock (clocks of devices differ by some ten millionths); 1 = exact, bit for bit.
    pub speed: f64,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Angle {
    pub name: String,
    pub recordings: Vec<Recording>,
}
#[derive(Clone, Debug, Default)]
pub struct MulticamSpec {
    /// "" = "Multicam 1".
    pub name: String,
    /// None = that of the first picture.
    pub rate: Option<FrameRate>,
    pub sound: AngleSound,
    /// The angle that is heard (`AngleSound::Locked`).
    pub sound_angle: u32,
    pub bin: Id,
    /// Timecode at time 0.
    pub start_tc: Time,
    /// What the recording that begins first shows there (frame of its timecode, at which rate, drop frame): the timeline shows the same. It counts before `start_tc`.
    pub timecode: Option<(i64, FrameRate, bool)>,
}
/// What changes the angle.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Switch {
    Picture,
    Sound,
    Both,
}

/// How many angles a multicam timeline has.
pub fn angles(s: &Sequence) -> usize {
    s.video.len().max(s.audio.len())
}
/// The name of an angle, "" when nobody gave it one.
pub fn angle_name(s: &Sequence, i: usize) -> &str {
    [&s.video, &s.audio].into_iter().filter_map(|l| l.get(i)).map(|t| t.name.as_str()).find(|n| !n.is_empty()).unwrap_or("")
}
fn check_angle(s: &Sequence, i: usize) -> Result<()> {
    let n = angles(s);
    ensure!(s.multicam, "'{}' is not a multicam timeline", s.name);
    ensure!(i < n, "'{}' has no angle {}: it has {n}", s.name, i + 1);
    Ok(())
}
fn multicam(p: &Project, id: Id) -> Result<SequenceRef> {
    let s = p.seq(id).with_context(|| format!("no timeline with id {id}"))?;
    ensure!(s.multicam, "'{}' is not a multicam timeline", s.name);
    Ok(s.clone())
}
/// First frame boundary at or after t.
fn up(rate: FrameRate, t: Time) -> Time {
    rate.from_frame(rate.to_frame(t + rate.frame_dur() - Time(1)))
}

/// The recordings of one angle as clips of a track, in order. Pictures begin on the first frame they cover whole and keep their sub-frame
/// position; a recording that goes on where the one before it ended leaves no hole, in the sound to the sample.
fn lay_out(p: &mut Project, rate: FrameRate, kind: TrackKind, name: &str, recordings: &[(MediaItem, Time, f64, Id)]) -> Result<Vec<ClipRef>> {
    let fd = rate.frame_dur();
    let mut out: Vec<Clip> = vec![];
    // where the last one really ended
    let mut ended: Option<Time> = None;
    for (m, at, speed, link) in recordings {
        let has = if kind == TrackKind::Video { m.info.has_video() } else { m.info.has_audio() };
        if !has {
            continue;
        }
        let src = Src::media(m, 0, Some(kind));
        let mut c = Clip { link: *link, media: m.id, name: m.name.clone(), speed: *speed, preserve_pitch: *speed == 1.0, ..Default::default() };
        c.start = up(rate, *at);
        // it goes on where the last one ended: less than a frame between them
        let goes_on = ended.is_some_and(|e| (*at - e).abs() < fd);
        if let Some(l) = out.last_mut().filter(|_| kind == TrackKind::Audio && goes_on) {
            // the sound is cut between frames, where the second one begins
            c.start = (*at).max(Time::ZERO);
            l.dur = c.start - l.start;
        }
        c.src_in = scale_up(c.start - *at, *speed);
        let room = src.end.map_or(Time::SECOND * 5, |end| unscale(end - c.src_in + SLOP, *speed));
        c.dur = rate.snap_down(c.start + room) - c.start;
        ended = src.end.map(|end| *at + unscale(end, *speed));
        if let Some(l) = out.last_mut() {
            let over = l.end() - c.start;
            // recorders write files one after the other whose ends run on a little over the beginning of the next one
            let runs_on = over < Time::SECOND && over * 2 < l.dur;
            ensure!(
                over < fd || goes_on || runs_on,
                "'{}' and '{}' of angle '{name}' were recorded at the same time ({} together): they need angles of their own",
                l.name,
                c.name,
                over.clock()
            );
            // a picture is held for the part of a frame that nobody recorded
            if over.0 > 0 || goes_on {
                l.dur = c.start - l.start;
            }
        }
        ensure!(c.dur.0 > 0, "'{}' is shorter than one frame", m.name);
        c.id = p.new_id();
        out.push(c);
    }
    Ok(out.into_iter().map(Arc::new).collect())
}
fn angle_tracks(p: &mut Project, rate: FrameRate, a: &Angle, zero: Time, number: usize) -> Result<[Track; 2]> {
    ensure!(!a.recordings.is_empty(), "angle {number} has no media");
    let mut v = vec![];
    for r in &a.recordings {
        let m = p.media_item(r.media).with_context(|| format!("no media with id {}", r.media))?;
        ensure!((0.5..=2.0).contains(&r.speed), "the clock of '{}' cannot run at {}: 1 is the same speed", m.name, r.speed);
        ensure!(m.info.has_video() || m.info.has_audio(), "'{}' has neither picture nor sound", m.name);
        let at = r.at - zero;
        ensure!((Time::ZERO..=MAX_TIMELINE).contains(&at), "the media start more than {} apart", MAX_TIMELINE.clock());
        v.push((MediaItem::clone(m), at, r.speed, m.info.has_video() && m.info.has_audio()));
    }
    v.sort_by_key(|x| x.1);
    let v: Vec<(MediaItem, Time, f64, Id)> = v.into_iter().map(|(m, at, k, both)| (m, at, k, if both { p.new_id() } else { 0 })).collect();
    let mut track = |kind: TrackKind| -> Result<Track> {
        let clips = lay_out(p, rate, kind, &a.name, &v)?;
        Ok(Track { id: p.new_id(), kind, name: a.name.clone(), clips, ..Default::default() })
    };
    Ok([track(TrackKind::Video)?, track(TrackKind::Audio)?])
}
/// A timeline of angles. The earliest recording begins at time 0.
pub fn make_multicam_of(p: &mut Project, list: &[Angle], o: &MulticamSpec) -> Result<Id> {
    ensure!(!list.is_empty() && list.len() <= MAX_ANGLES, "a multicam clip has 1 to {MAX_ANGLES} angles, not {}", list.len());
    ensure!((o.sound_angle as usize) < list.len(), "there is no angle {} to listen to: {} are given", o.sound_angle + 1, list.len());
    let zero = list.iter().flat_map(|a| &a.recordings).map(|r| r.at).min().unwrap_or_default();
    let first = list.iter().flat_map(|a| &a.recordings).filter_map(|r| p.media_item(r.media)).find_map(|m| {
        let v = m.info.video.first()?;
        (v.width >= 16 && v.height >= 16).then_some((v.width.min(16384) & !1, v.height.min(16384) & !1, v.rate, v.vfr || m.info.is_still()))
    });
    let (w, h) = first.map_or((p.default_w, p.default_h), |f| (f.0, f.1));
    let shown: Vec<Arc<MediaItem>> = list.iter().flat_map(|a| &a.recordings).filter_map(|r| p.media_item(r.media).cloned()).collect();
    let (sphere, stereo) = (crate::around::all_around(&shown, (w, h)), crate::around::all_eyes(&shown));
    let rate = o.rate.unwrap_or_else(|| first.map_or(p.default_rate, |f| if timeline_rate(f.2) && !f.3 { f.2 } else { standard_rate(f.2) }));
    check_rate(rate)?;
    let name = if o.name.is_empty() { unused_name(p, "Multicam") } else { o.name.clone() };
    let drops = rate.is_ntsc() && rate.nominal() % 30 == 0;
    let first_shows = o.timecode.and_then(|(n, of, dropped)| {
        // (drop frame keeps with the clock, as whole frames a second do)
        let drop = drops && (dropped || !of.is_ntsc());
        Some((rate.from_frame(of.same_timecode(n, dropped, rate, drop)?), drop))
    });
    let (start_tc, drop_frame) = first_shows.unwrap_or((rate.snap_down(o.start_tc.max(Time::ZERO)), drops));
    all_or_nothing(p, |p| {
        let mut s = Sequence {
            id: p.new_id(),
            name,
            rate,
            width: w,
            height: h,
            multicam: true,
            sphere,
            stereo,
            angle_sound: o.sound,
            sound_angle: o.sound_angle,
            bin: o.bin,
            start_tc: start_tc.max(Time::ZERO),
            drop_frame,
            ..Default::default()
        };
        for (i, a) in list.iter().enumerate() {
            let a = Angle { name: if a.name.is_empty() { format!("Angle {}", i + 1) } else { a.name.clone() }, ..a.clone() };
            let [v, sound] = angle_tracks(p, rate, &a, zero, i + 1)?;
            s.video.push(Arc::new(v));
            s.audio.push(Arc::new(sound));
        }
        Ok(p.add_sequence(s))
    })
}
/// Another angle behind the last one; its times count from time 0 of the timeline. Returns its index.
pub fn add_angle(p: &mut Project, id: Id, a: &Angle) -> Result<usize> {
    let s = multicam(p, id)?;
    let n = angles(&s);
    ensure!(n < MAX_ANGLES, "a multicam clip has at most {MAX_ANGLES} angles");
    let early = a.recordings.iter().map(|r| r.at).min().unwrap_or_default();
    ensure!(early >= Time::ZERO, "the new angle begins {} before the others: make the multicam clip again with all of them", (-early).clock());
    let a = Angle { name: if a.name.is_empty() { format!("Angle {}", n + 1) } else { a.name.clone() }, ..a.clone() };
    all_or_nothing(p, |p| {
        let t = angle_tracks(p, s.rate, &a, Time::ZERO, n + 1)?;
        let q = p.seq_mut(id)?;
        for (t, kind) in t.into_iter().zip([TrackKind::Video, TrackKind::Audio]) {
            let l = q.list_mut(kind);
            ensure!(l.len() == n, "the tracks of '{}' are no longer pairs of picture and sound: an angle has one of each", s.name);
            l.push(Arc::new(t));
        }
        Ok(n)
    })
}
/// Clips of other timelines that show or play this angle.
pub fn angle_users(p: &Project, id: Id, angle: usize) -> Vec<(Id, Id)> {
    let uses = |c: &ClipRef| c.kind == ClipKind::Multicam && c.sequence == id && c.angle as usize == angle;
    // (of timelines that are not read, those that show it at a glance)
    p.sequences.showing(&[id]).flat_map(|s| s.tracks().flat_map(|t| &t.clips).filter(|c| uses(c)).map(|c| (s.id, c.id))).collect()
}
/// Takes an angle out of the multicam timeline; clips that show it keep it from going.
pub fn remove_angle(p: &mut Project, id: Id, angle: usize) -> Result<()> {
    let s = multicam(p, id)?;
    check_angle(&s, angle)?;
    ensure!(angles(&s) > 1, "'{}' has only this angle", s.name);
    let n = angle_users(p, id, angle).len();
    ensure!(n == 0, "{n} clips show angle {}: switch them to another one first", angle + 1);
    all_or_nothing(p, |p| {
        for t in [&s.video, &s.audio].into_iter().filter_map(|l| l.get(angle)) {
            super::remove_track(p, id, t.id)?;
        }
        Ok(())
    })
}
/// Moves an angle to another place; the clips that show it go on showing it.
pub fn move_angle(p: &mut Project, id: Id, from: usize, to: usize) -> Result<()> {
    let s = multicam(p, id)?;
    check_angle(&s, from)?;
    check_angle(&s, to)?;
    all_or_nothing(p, |p| {
        for l in [&s.video, &s.audio] {
            if let (Some(t), true) = (l.get(from), to < l.len()) {
                super::move_track(p, id, t.id, to)?;
            }
        }
        Ok(())
    })
}
pub fn rename_angle(p: &mut Project, id: Id, angle: usize, name: &str) -> Result<()> {
    check_angle(&*multicam(p, id)?, angle)?;
    let s = p.seq_mut(id)?;
    for k in [TrackKind::Video, TrackKind::Audio] {
        if let Some(t) = s.list_mut(k).get_mut(angle) {
            Arc::make_mut(t).name = name.into();
        }
    }
    Ok(())
}
/// A disabled angle is left out of the grid and of the mix; clips that show it go on showing it.
pub fn enable_angle(p: &mut Project, id: Id, angle: usize, on: bool) -> Result<()> {
    check_angle(&*multicam(p, id)?, angle)?;
    let s = p.seq_mut(id)?;
    for k in [TrackKind::Video, TrackKind::Audio] {
        if let Some(t) = s.list_mut(k).get_mut(angle) {
            Arc::make_mut(t).muted = !on;
        }
    }
    Ok(())
}
/// Everything an angle recorded happens `by` later (negative: earlier) on the common clock. Pictures stay on the frame grid and keep the rest
/// in their source position, sound is exact. What would begin before time 0 is cut off there.
pub fn shift_angle(p: &mut Project, id: Id, angle: usize, by: Time) -> Result<()> {
    check_angle(&*multicam(p, id)?, angle)?;
    ensure!(by.abs() <= MAX_TIMELINE, "an angle cannot move by {}", by.abs().clock());
    tx(p, id, |e| {
        let fd = e.fd();
        for k in [TrackKind::Video, TrackKind::Audio] {
            let tr = Tr(k, angle);
            if angle >= e.s.list(k).len() {
                continue;
            }
            e.unlocked(tr)?;
            let moved: Vec<Clip> = e.t(tr).clips.iter().map(|c| shifted(c, by, fd, e.s.rate, &e.src(tr, c))).collect::<Result<_>>()?;
            let mut kept: Vec<Clip> = vec![];
            for c in moved.into_iter().filter(|c| c.dur.0 > 0) {
                // rounding to frames may make two neighbours meet
                if let Some(l) = kept.last_mut().filter(|l| l.end() > c.start) {
                    l.dur = c.start - l.start;
                }
                kept.push(c);
            }
            kept.retain(|c| c.dur.0 > 0);
            e.tm(tr).clips = kept.into_iter().map(Arc::new).collect();
        }
        Ok(())
    })
}
/// A clip whose content happens `by` later: whole frames move it, the rest moves the source under it.
fn shifted(c: &Clip, by: Time, fd: Time, rate: FrameRate, src: &Src) -> Result<Clip> {
    ensure!(
        c.kind == ClipKind::Media && c.remap.len() < 2 && !c.freeze && !c.reverse,
        "'{}' is retimed inside the angle: reset its speed first",
        c.name
    );
    let mut n = c.clone();
    let frames = rate.to_frame(by);
    let rest = by - rate.from_frame(frames);
    n.start += rate.from_frame(frames);
    // content `rest` later: each moment shows what was `rest` earlier
    if !src.still {
        n.src_in -= scale_up(rest, n.speed);
        if n.src_in.0 < 0 {
            let cut = up(rate, unscale(-n.src_in, n.speed)).max(fd);
            n.start += cut;
            n.dur -= cut;
            n.key_origin += cut;
            n.src_in += scale_up(cut, n.speed);
        }
        let (_, tail) = src.room(&n, SLOP);
        let over = unscale(n.source_span() + n.src_in - src.end.unwrap_or(Time::MAX / 4), n.speed);
        if tail.0 == 0 && over > SLOP {
            n.dur -= up(rate, over);
        }
    }
    if n.start.0 < 0 {
        let cut = -n.start;
        n.start = Time::ZERO;
        n.dur -= cut;
        n.key_origin += cut;
        n.src_in += scale_up(cut, n.speed);
    }
    Ok(n)
}

// ------------------------------------------------------------------ showing
/// The recording an angle of the multicam timeline shows (or plays) at its time t.
pub fn recording_at(s: &Sequence, kind: TrackKind, angle: usize, t: Time) -> Option<&ClipRef> {
    s.list(kind).get(angle)?.at(t).map(|x| x.1)
}
/// The grade of the angle a multicam clip shows: that of the first recording in it.
pub fn angle_grade(p: &Project, c: &Clip) -> Option<Arc<Grade>> {
    let s = p.seq(c.sequence).filter(|_| c.kind == ClipKind::Multicam)?;
    let (a, b) = c.source_range();
    let t = s.video.get(c.angle as usize)?;
    t.clips.get(t.lower_bound(s.rate.snap_down(a))).filter(|x| x.start < b.max(a + Time(1)))?.grade.clone()
}
/// What is seen of the grades of a multicam clip and of its angle.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Graded {
    /// The angle's alone, shared by all its cuts; the clip's own is kept.
    Angle,
    /// The clip's own on the angle as it is graded.
    Over,
    /// The clip's own in place of the angle's.
    Replace,
}
impl Graded {
    pub fn of(c: &Clip) -> Graded {
        match c.angle_grade {
            _ if c.grade_off => Graded::Angle,
            AngleGrade::Over => Graded::Over,
            AngleGrade::Replace => Graded::Replace,
        }
    }
}
/// Both grades are kept whatever is seen, so that going back and forth loses nothing; a first own grade in place of the angle's starts as a
/// copy of it.
pub fn set_angle_grade(p: &mut Project, seq: Id, clips: &[Id], how: Graded) -> Result<()> {
    in_place(p, seq, |e| {
        for id in clips {
            let (tr, i) = e.target(*id)?;
            let c = e.c(tr, i);
            ensure!(c.kind == ClipKind::Multicam && tr.0 == TrackKind::Video, "'{}' is not a multicam clip with a picture", c.name);
            let start = (how == Graded::Replace && c.grade.is_none()).then(|| angle_grade(e.p, c)).flatten();
            let copy = start.map(|g| Arc::new(super::primitives::fresh_grade(e.p, &g)));
            let c = e.cm(tr, i);
            c.grade_off = how == Graded::Angle;
            match how {
                Graded::Angle => {}
                Graded::Over => c.angle_grade = AngleGrade::Over,
                Graded::Replace => (c.angle_grade, c.grade) = (AngleGrade::Replace, c.grade.take().or(copy)),
            }
        }
        Ok(())
    })
}
/// How many tracks of sound an angle recorded, at most at one time.
pub fn recorded_tracks(p: &Project, s: &Sequence, angle: usize) -> usize {
    let n = |c: &ClipRef| p.media_item(c.media).filter(|_| c.kind == ClipKind::Media).map_or(1, |m| m.info.heard().len());
    s.audio.get(angle).into_iter().flat_map(|t| &t.clips).map(n).max().unwrap_or(0)
}
/// `Clip::stream` of the sounds that a multicam clip has where it is placed.
pub(crate) fn sounds(p: &Project, s: &Sequence) -> Vec<u32> {
    match s.angle_sound {
        AngleSound::Tracks => (0..recorded_tracks(p, s, s.sound_angle as usize).max(1) as u32).collect(),
        AngleSound::Adaptive => vec![ALL_STREAMS],
        _ => vec![0],
    }
}
/// The sound (and the first picture) of a multicam clip that is placed, by the setting of its timeline.
pub(crate) fn first_angle(p: &Project, kind: TrackKind, c: &mut Clip) {
    let Some(s) = p.seq(c.sequence).filter(|s| c.kind == ClipKind::Multicam && s.multicam) else { return };
    let filled = |l: &[TrackRef]| l.iter().position(|t| !t.clips.is_empty()).unwrap_or(0) as u32;
    let picture = filled(&s.video);
    c.angle = match (kind, s.angle_sound) {
        (TrackKind::Audio, AngleSound::Locked | AngleSound::Tracks | AngleSound::Adaptive) if s.audio.get(s.sound_angle as usize).is_some_and(|t| !t.clips.is_empty()) => s.sound_angle,
        (TrackKind::Audio, AngleSound::Mix) => {
            c.kind = ClipKind::Compound;
            0
        }
        (TrackKind::Audio, _) if s.audio.get(picture as usize).is_some_and(|t| !t.clips.is_empty()) => picture,
        (TrackKind::Audio, _) => filled(&s.audio),
        _ => picture,
    };
}

// ------------------------------------------------------------------ switching
impl Ed<'_> {
    /// The multicam clip of timeline `mc` at t on a track.
    fn shows(&self, tr: Tr, mc: Id, t: Time) -> Option<usize> {
        self.t(tr).at(t).filter(|(_, c)| c.kind == ClipKind::Multicam && c.sequence == mc).map(|x| x.0)
    }
    /// From t to the end of the clip there (or in all of it) another angle; true when something changed.
    fn turn(&mut self, tr: Tr, i: usize, t: Time, angle: u32, cut: bool) -> Result<bool> {
        if self.c(tr, i).angle == angle {
            return Ok(false);
        }
        let mut i = i;
        if cut && t > self.c(tr, i).start {
            let right = self.cut(tr, i, t, false)?;
            i = self.find(right)?.1;
        }
        self.cm(tr, i).angle = angle;
        Ok(true)
    }
}
/// Shows (or plays) other angles of the multicam clip from the given times on, each up to the next cut that is there. Cuts lie on the track of
/// the clip and may be in later clips of the same multicam timeline. The sound follows on every track that is linked to the picture, except to
/// an angle that recorded none there. `cut` false: in the whole clips. Returns how many clips changed.
pub fn switch_angles(p: &mut Project, seq: Id, clip: Id, cuts: &[(Time, u32)], what: Switch, cut: bool) -> Result<usize> {
    ensure!(!cuts.is_empty(), "no cuts given");
    in_place(p, seq, |e| {
        let (tr, i) = e.target(clip)?;
        let c = e.c(tr, i);
        ensure!(c.kind == ClipKind::Multicam, "'{}' is not a multicam clip", c.name);
        let (mc, name) = (c.sequence, c.name.clone());
        let inner = multicam(e.p, mc)?;
        let on_sound = tr.0 == TrackKind::Audio;
        let mut cuts: Vec<(Time, u32)> = cuts.iter().map(|(t, a)| (e.snap(*t), *a)).collect();
        // of two at one frame the later one counts
        cuts.sort_by_key(|c| c.0);
        let mut n = 0;
        for k in 0..cuts.len() {
            let (t, angle) = cuts[k];
            if cuts.get(k + 1).is_some_and(|x| x.0 == t) {
                continue;
            }
            check_angle(&inner, angle as usize)?;
            let t = if cut { t } else { e.find(clip).map(|(tr, i)| e.c(tr, i).start)? };
            let at = e.shows(tr, mc, t).with_context(|| {
                let c = e.find(clip).map(|(tr, i)| e.c(tr, i).clone()).unwrap_or_default();
                format!("{} is not inside '{name}' ({} to {})", e.tc(t), e.tc(c.start), e.tc(c.end()))
            })?;
            let partners: Vec<Tr> = {
                let mut v: Vec<Tr> = e.partners(tr, at).into_iter().map(|s| s.tr).filter(|x| x.0 != tr.0).collect();
                v.sort_by_key(|t| (t.0 as u8, t.1));
                v.dedup();
                v
            };
            let source = e.c(tr, at).source_time(t);
            let picture = !on_sound && what != Switch::Sound || on_sound && what == Switch::Both;
            let sound = on_sound && what != Switch::Picture || !on_sound && what != Switch::Picture;
            for x in [tr].into_iter().chain(partners) {
                let is_sound = x.0 == TrackKind::Audio;
                if !(if is_sound { sound } else { picture }) {
                    continue;
                }
                let kind = if is_sound { TrackKind::Audio } else { TrackKind::Video };
                ensure!((angle as usize) < inner.list(kind).len(), "angle {} of '{name}' has no {} track", angle + 1, if is_sound { "sound" } else { "picture" });
                // silence is never what following the picture means
                if is_sound && x != tr && recording_at(&inner, kind, angle as usize, source.max(Time::ZERO)).is_none() {
                    continue;
                }
                if let Some(i) = e.shows(x, mc, t) {
                    n += e.turn(x, i, t, angle, cut)? as usize;
                }
            }
            e.relink();
        }
        Ok(n)
    })
}
/// Cuts between neighbours that show the same angle without a break are removed. Returns how many.
pub fn join_angles(p: &mut Project, seq: Id, mc: Id) -> Result<usize> {
    let mut n = 0;
    loop {
        let Some(s) = p.seq(seq).cloned() else { return Ok(n) };
        let same = |t: &TrackRef| {
            (1..t.clips.len()).find(|i| {
                let (l, r) = (&t.clips[i - 1], &t.clips[*i]);
                let both = |c: &Clip| c.kind == ClipKind::Multicam && c.sequence == mc;
                both(l) && both(r) && l.angle == r.angle && l.end() == r.start
            })
        };
        let lefts: Vec<Id> = s.tracks().filter(|t| !t.locked).filter_map(|t| same(t).map(|i| t.clips[i - 1].id)).collect();
        let before = n;
        for id in lefts {
            n += super::join_through(p, seq, id).is_ok() as usize;
        }
        if n == before {
            return Ok(n);
        }
    }
}
/// What the clips of a multicam timeline sound like: one angle, the angle that is seen, or all of them mixed. It is the setting of the
/// timeline for clips that are placed and switched from now on, and the given sound clips (and those linked to the given pictures) are
/// brought to it. Returns how many sound clips changed.
pub fn set_angle_sound(p: &mut Project, seq: Id, mc: Id, clips: &[Id], mode: AngleSound, angle: Option<u32>) -> Result<usize> {
    let inner = multicam(p, mc)?;
    let angle = angle.unwrap_or(inner.sound_angle);
    ensure!((angle as usize) < inner.audio.len(), "'{}' has no angle {}: it has {}", inner.name, angle + 1, inner.audio.len());
    all_or_nothing(p, |p| {
        let q = p.seq_mut(mc)?;
        (q.angle_sound, q.sound_angle) = (mode, angle);
        if clips.is_empty() {
            return Ok(0);
        }
        in_place(p, seq, |e| {
            let of = |c: &Clip| c.is_nested() && c.sequence == mc;
            let sel = e.select(clips, true)?;
            let mut ids: Vec<(Tr, Id)> = sel.iter().filter(|s| s.tr.0 == TrackKind::Audio && of(e.c(s.tr, s.i))).map(|s| (s.tr, s.id)).collect();
            ids.sort_by_key(|x| (x.0.1, x.1));
            ids.dedup();
            let before: HashMap<Id, Clip> = ids.iter().filter_map(|(_, id)| e.find(*id).ok().map(|(tr, i)| (*id, e.c(tr, i).clone()))).collect();
            // the further tracks of a sound go with its first one
            let further = |c: &Clip| c.kind == ClipKind::Multicam && c.stream != 0 && c.stream != ALL_STREAMS;
            let first = |c: &Clip| before.values().any(|o| !further(o) && o.link != 0 && o.link == c.link && o.start == c.start && o.dur == c.dur);
            let gone: Vec<Id> = ids.iter().filter(|(_, id)| before.get(id).is_some_and(|c| further(c) && first(c))).map(|x| x.1).collect();
            let mut n = 0;
            for id in &gone {
                let (tr, i) = e.find(*id)?;
                e.take(&[Sel { tr, i, id: *id, explicit: true }]);
                n += 1;
            }
            for id in ids.into_iter().map(|x| x.1).filter(|id| !gone.contains(id)) {
                let (tr, i) = e.find(id)?;
                let c = e.cm(tr, i);
                c.stream = if mode == AngleSound::Adaptive { ALL_STREAMS } else { 0 };
                match mode {
                    AngleSound::Locked | AngleSound::Tracks | AngleSound::Adaptive => (c.kind, c.angle) = (ClipKind::Multicam, angle),
                    AngleSound::Mix => (c.kind, c.angle) = (ClipKind::Compound, 0),
                    AngleSound::Follow => n += e.follow(tr, i, mc, &inner)?,
                }
                if mode == AngleSound::Tracks {
                    n += e.lay_tracks(id, recorded_tracks(e.p, &inner, angle as usize) as u32)?;
                }
                n += e.find(id).is_ok_and(|(tr, i)| before.get(&id) != Some(e.c(tr, i))) as usize;
            }
            Ok(n)
        })
    })
}
impl Ed<'_> {
    /// Beside the first track of a recorded sound the others, on the next tracks that are free there. Returns how many.
    fn lay_tracks(&mut self, id: Id, tracks: u32) -> Result<usize> {
        let (tr, i) = self.find(id)?;
        if tracks > 1 && self.c(tr, i).link == 0 {
            let link = self.p.new_id();
            self.cm(tr, i).link = link;
        }
        let c = self.c(tr, i).clone();
        let mut used = vec![tr];
        for k in 1..tracks {
            let to = self.free_track(TrackKind::Audio, tr.1 + 1, c.start, c.end(), &used)?;
            used.push(to);
            let mut n = Clip { stream: k, ..c.clone() };
            super::primitives::fresh_ids(self.p, &mut n);
            n.link = c.link;
            self.put(to, n);
        }
        Ok(tracks.saturating_sub(1) as usize)
    }
    /// Cuts a sound clip where the picture linked to it changes its angle, and plays those angles. Returns the pieces it made.
    fn follow(&mut self, tr: Tr, i: usize, mc: Id, inner: &Sequence) -> Result<usize> {
        let c = self.c(tr, i).clone();
        let mut seen: Vec<(Time, Time, u32)> = self
            .partners(tr, i)
            .into_iter()
            .filter(|s| s.tr.0 == TrackKind::Video)
            .map(|s| self.c(s.tr, s.i))
            .filter(|x| x.kind == ClipKind::Multicam && x.sequence == mc)
            .map(|x| (x.start.max(c.start), x.end().min(c.end()), x.angle))
            .filter(|x| x.0 < x.1)
            .collect();
        seen.sort_by_key(|x| x.0);
        ensure!(!seen.is_empty(), "'{}' has no linked picture to follow", c.name);
        let (mut i, mut made) = (i, 0);
        self.cm(tr, i).kind = ClipKind::Multicam;
        let mut last = c.angle.min(inner.audio.len().saturating_sub(1) as u32);
        for (t, _, angle) in seen {
            let source = c.source_time(t).max(Time::ZERO);
            let angle = if recording_at(inner, TrackKind::Audio, angle as usize, source).is_some() { angle } else { last };
            if t > self.c(tr, i).start && angle != last {
                let id = self.cut(tr, i, t, false)?;
                i = self.find(id)?.1;
                made += 1;
            }
            self.cm(tr, i).angle = angle;
            last = angle;
        }
        Ok(made)
    }
}

// ------------------------------------------------------------------ flattening
/// Replaces multicam clips (pictures and sounds) by the recordings they show, with what was set on either side. Returns the new clips.
pub fn flatten(p: &mut Project, seq: Id, clips: &[Id]) -> Result<Vec<Id>> {
    in_place(p, seq, |e| {
        let sel = e.select(clips, true)?;
        let mut ids: Vec<Id> = sel.iter().filter(|s| e.c(s.tr, s.i).kind == ClipKind::Multicam).map(|s| s.id).collect();
        ensure!(!ids.is_empty(), "none of the clips is a multicam clip");
        ids.sort_unstable();
        ids.dedup();
        let mut out = vec![];
        for id in ids {
            let (tr, i) = e.target(id)?;
            let c = e.c(tr, i).clone();
            let inner = e.p.seq(c.sequence).with_context(|| format!("no timeline with id {}", c.sequence))?.clone();
            let parts = flat(e, tr, &c, &inner)?;
            ensure!(!parts.is_empty(), "angle {} of '{}' recorded nothing here", c.angle + 1, c.name);
            let gone = super::transaction::Sel { tr, i, id, explicit: true };
            e.take(&[gone]);
            for (k, mut n) in parts.into_iter().enumerate() {
                // effects and nodes may come from inside
                fresh_ids(e.p, &mut n);
                if k == 0 {
                    n.id = id;
                }
                out.push(n.id);
                e.put(tr, n);
            }
        }
        Ok(out)
    })
}
/// The sound of an angle with the recorded track that the clip plays; a recording without it plays nothing.
fn of_tracks(p: &Project, c: &Clip, t: &Track) -> Result<Track> {
    let mut v = vec![];
    for x in &t.clips {
        let mut n = Clip::clone(x);
        if let Some(m) = p.media_item(x.media).filter(|_| x.kind == ClipKind::Media) {
            let heard = m.info.heard();
            if c.stream == ALL_STREAMS {
                ensure!(heard.len() < 2, "'{}' plays every track of '{}' as one sound, which one clip of it cannot: choose another sound for it before flattening", c.name, m.name);
                n.channel_order = vec![];
            }
            let Some(k) = heard.get(if c.stream == ALL_STREAMS { 0 } else { c.stream as usize }) else { continue };
            n.stream = *k;
        }
        v.push(Arc::new(n));
    }
    Ok(Track { clips: v, ..t.clone() })
}
/// The recordings under a multicam clip, with the places, source positions and settings they need to look and sound the same.
fn flat(e: &Ed, tr: Tr, c: &Clip, inner: &Sequence) -> Result<Vec<Clip>> {
    let list = inner.list(tr.0);
    let track = list.get(c.angle as usize).with_context(|| format!("'{}' has no angle {}", c.name, c.angle + 1))?;
    let retimed = c.remap.len() > 1 || c.speed != 1.0 || c.reverse;
    let recorded;
    let track = if tr.0 == TrackKind::Audio && c.stream != 0 {
        recorded = of_tracks(e.p, c, track)?;
        &recorded
    } else {
        &**track
    };
    if tr.0 == TrackKind::Audio {
        ensure!(track.audio.is_empty() && track.afx.is_empty(), "angle {} has faders or effects of its own inside, which would be lost: reset them first", c.angle + 1);
    } else {
        let shape = |w: u32, h: u32| w as u64 * 1_000_000 / h.max(1) as u64;
        ensure!(shape(inner.width, inner.height).abs_diff(shape(e.s.width, e.s.height)) < 1500, "'{}' has another frame shape than this timeline", inner.name);
    }
    // what counts pixels counts those of the timeline inside
    let mut met = Met::new(e.p, (inner.width, inner.height), &e.s, track.clips.iter().map(|c| &**c));
    let mut here = |x: &Clip| -> Result<Clip> {
        let mut n = x.clone();
        if tr.0 == TrackKind::Video {
            if inner.scaling != e.s.scaling && n.video.find("fit").is_none() {
                n.video.set_f(crate::schemas::clip_video(), "fit", inner.scaling as f32)?;
            }
            met.clip(e.p, &mut n)
        }
        Ok(n)
    };
    // a picture shows whole frames of the timeline inside
    let grid = |t: Time| if tr.0 == TrackKind::Video { inner.rate.snap_down(t) } else { t };
    let (n0, n1) = (grid(c.src_in), c.src_in + scale_up(c.dur, c.speed));
    if c.freeze {
        let x = track.at(n0).map(|x| x.1).with_context(|| format!("angle {} of '{}' recorded nothing here", c.angle + 1, c.name))?;
        let mut n = merged(e.p, c, &here(x)?, tr.0)?;
        (n.freeze, n.src_in) = (true, x.source_time(n0));
        return Ok(vec![n]);
    }
    // what plays a recording at its own rate can be retimed; keyframes of a recording count in the time inside
    let plain = |x: &Clip| -> Result<()> {
        ensure!(x.kind == ClipKind::Media && x.remap.len() < 2 && !x.freeze && !x.reverse, "'{}' inside is retimed or nested: flatten by hand", x.name);
        ensure!(!(retimed && keyed(x)), "'{}' inside has keyframes and '{}' runs at another speed: set it to 100 % first", x.name, c.name);
        Ok(())
    };
    // the moment of the recording at the beginning of `x`, and how fast it runs, where it is shown from `from` to `to`: of a retimed picture a whole
    // frame and at its own rate, for a frame inside shows the frame of the recording that began before it; the rest by which it was shifted and
    // what corrects a clock show nothing between them. (Where the clock takes a frame more or less meanwhile it runs as it does inside.)
    let shown = |x: &Clip, from: Time, to: Time| -> (Time, f64) {
        let r = inner.rate;
        let of = e.p.media.get(&x.media).and_then(|m| m.info.video.get(x.stream as usize).or(m.info.video.first())).map(|v| v.rate);
        if tr.0 == TrackKind::Video && retimed && (x.speed - 1.0).abs() < 0.005 && of == Some(r) {
            let seen = || (0..(to - from).0 / e.fd().0.max(1)).map(|n| r.to_frame(c.source_time(from + e.fd() * n)));
            let k = [seen().min().unwrap_or_default(), seen().max().unwrap_or_default()];
            let m = k.map(|k| r.to_frame(x.source_time(r.from_frame(k).max(x.start))));
            if m[1] - m[0] == k[1] - k[0] {
                return (r.from_frame(m[0]) - (r.from_frame(k[0]) - x.start), 1.0);
            }
        }
        (x.src_in, x.speed)
    };
    // its place in what is left of `c`, with the fades and transitions of the ends that it has
    let lay = |n: &mut Clip, from: Time, to: Time| {
        (n.start, n.dur) = (from, to - from);
        // a fade that the edge of a recording falls into goes on
        let mut fades = c.fades_alone();
        if from > c.start {
            n.head = None;
            let x = fades.fades_behind(from);
            (fades.start, fades.dur) = (from, c.end() - from);
            fades.set_fades(x);
        }
        if to < c.end() {
            n.tail = None;
            let x = fades.fades_before(to);
            fades.dur = to - fades.start;
            fades.set_fades(x);
        }
        n.set_fades([(fades.fade_in, fades.fade_in_part), (fades.fade_out, fades.fade_out_part)]);
    };
    let mut out = vec![];
    if c.remap.len() > 1 {
        // pieces in which the ramp stays in one recording, whichever way it goes
        let mut cuts = vec![c.start, c.end()];
        for x in track.clips.iter().filter(|x| x.enabled) {
            cuts.extend(c.moments(x.start).into_iter().chain(c.moments(x.end())));
        }
        if tr.0 == TrackKind::Video {
            cuts.iter_mut().for_each(|t| *t = up(e.s.rate, *t).min(c.end()));
        }
        cuts.sort();
        cuts.dedup();
        for w in cuts.windows(2) {
            let Some((_, x)) = track.at(grid(c.source_time(w[0]))).filter(|x| x.1.enabled) else { continue };
            plain(x)?;
            let mut n = merged(e.p, c, &here(x)?, tr.0)?;
            lay(&mut n, w[0], w[1]);
            n.key_origin = c.key_origin + (w[0] - c.start);
            let (src, speed) = shown(x, w[0], w[1]);
            let at = |p: &RemapPoint| RemapPoint { src: src + (p.src - x.start).mul_f64(speed), ..*p };
            n.remap = c.remap.iter().map(at).collect();
            let local = |t: Time| t - c.start + c.key_origin;
            n.remap = within(&n.remap, (Time::ZERO, e.src(tr, &n).end.unwrap_or(Time::MAX)), (local(w[0]), local(w[1]))).with_context(|| format!("the speed of '{}' eases over the beginning or the end of '{}': make the ramp straight there first", c.name, x.name))?;
            n.preserve_pitch = c.preserve_pitch && x.preserve_pitch;
            if n.remap.len() < 2 {
                // before the first point, and behind the last one, it runs on at its own rate
                n.remap.clear();
                (n.speed, n.reverse, n.src_in) = (1.0, false, (src + (c.source_time(w[0]) - x.start).mul_f64(speed)).max(Time::ZERO));
            }
            super::primitives::refresh_src_in(&mut n);
            out.push(n);
        }
        return Ok(out);
    }
    for x in &track.clips[track.lower_bound(n0)..] {
        if x.start >= n1 {
            break;
        }
        if !x.enabled {
            continue;
        }
        plain(x)?;
        let (a, b) = (x.start.max(n0), x.end().min(n1));
        // where [a, b) of the inside lies here
        let o = if retimed { c.src_in } else { n0 };
        let place = |t: Time| if c.reverse { c.end() - unscale(t - o, c.speed) } else { c.start + unscale(t - o, c.speed) };
        let (mut from, mut to) = if c.reverse { (place(b), place(a)) } else { (place(a), place(b)) };
        if tr.0 == TrackKind::Video {
            (from, to) = (up(e.s.rate, from), up(e.s.rate, to));
        }
        let (from, to) = (from.max(c.start), to.min(c.end()));
        if from >= to {
            continue;
        }
        let mut n = merged(e.p, c, &here(x)?, tr.0)?;
        let (src, speed) = shown(x, from, to);
        n.speed = c.speed * speed;
        lay(&mut n, from, to);
        n.key_origin = if keyed(c) { c.key_origin + (from - c.start) } else { x.local_time(a) };
        let first = o + scale_up(if c.reverse { c.end() - to } else { from - c.start }, c.speed);
        (n.reverse, n.preserve_pitch) = (c.reverse, c.preserve_pitch && x.preserve_pitch);
        let at = src + scale_up(first - x.start, speed);
        n.src_in = at.max(Time::ZERO);
        if at.0 < 0 && c.reverse && tr.0 == TrackKind::Video {
            // its last frame, backwards, would go on before the recording begins: what a speed cannot say, two points do
            let point = |t, src| RemapPoint { t: n.key_origin + (t - from), src, interp: crate::Interp::Linear, ..Default::default() };
            let inside = |t: Time| src + scale_up(t - x.start, speed);
            // (a hair early: where it meets the edge of a frame the rounding of the points must not reach over it)
            let hair = Time(1 + (1.0 / n.speed).ceil() as i64);
            let first = a.max(x.start - src);
            n.remap = vec![point(from, inside(o + scale_up(c.end() - from, c.speed)) - Time(1)), point(place(first) - hair, inside(first))];
            (n.speed, n.reverse) = (1.0, false);
        }
        out.push(n);
    }
    Ok(out)
}
/// A ramp without what lies before a recording begins or after it ends, of which nothing is shown in `seen`. None: a curve in it would be another one.
fn within(ramp: &[RemapPoint], (lo, hi): (Time, Time), seen: (Time, Time)) -> Option<Vec<RemapPoint>> {
    let mut v: Vec<RemapPoint> = vec![];
    for (i, b) in ramp.iter().enumerate() {
        if let Some(a) = i.checked_sub(1).map(|k| ramp[k]).filter(|a| a.interp != crate::Interp::Hold) {
            let mut over: Vec<Time> = vec![];
            over.extend(Some(lo).filter(|k| (a.src < *k) != (b.src < *k)));
            over.extend(Some(hi).filter(|k| (a.src > *k) != (b.src > *k)));
            if !over.is_empty() && a.interp != crate::Interp::Linear && a.t < seen.1 && b.t > seen.0 {
                return None;
            }
            if b.src < a.src {
                over.reverse()
            }
            for k in over {
                let t = a.t + (b.t - a.t).mul_f64((k - a.src).0 as f64 / (b.src - a.src).0 as f64);
                if v.last().is_none_or(|l| l.t < t) && t < b.t {
                    v.push(RemapPoint { t, src: k, interp: crate::Interp::Linear, ..Default::default() })
                }
            }
        }
        if (lo..=hi).contains(&b.src) {
            v.push(*b)
        }
    }
    Some(v)
}
fn keyed(c: &Clip) -> bool {
    let fx = |l: &[Effect]| l.iter().any(|e| e.animated());
    let g = c.grade.iter().any(|g| g.nodes.iter().any(|n| n.params.any_animated() || n.windows.iter().any(|w| w.params.any_animated())));
    c.video.any_animated() || c.audio.any_animated() || fx(&c.fx) || fx(&c.afx) || g || !c.markers.is_empty()
}
/// The clip of the timeline with the source of the recording: its grade when that stands in place of the angle's, effects after its effects.
fn merged(p: &Project, c: &Clip, x: &Clip, kind: TrackKind) -> Result<Clip> {
    let own = c.own_grade().is_some();
    ensure!(
        c.angle_grade == AngleGrade::Replace || !own && c.group == 0,
        "'{}' is graded over its angle, which one clip cannot hold: let its grade replace the angle's, or remove it, before flattening",
        c.name
    );
    ensure!(own || c.group == 0 || x.group == 0, "'{}' and its recording are in two grade groups: take one of them out", c.name);
    let both = |a: &crate::params::ParamSet, b: &crate::params::ParamSet, what: &str| -> Result<crate::params::ParamSet> {
        ensure!(a.is_empty() || b.is_empty(), "'{}' and its recording '{}' both have {what} settings: reset one of them first", c.name, x.name);
        Ok(if a.is_empty() { b.clone() } else { a.clone() })
    };
    ensure!(!(keyed(c) && keyed(x)), "'{}' and its recording '{}' both have keyframes: remove those of one first", c.name, x.name);
    let mut n = Clip {
        kind: x.kind,
        media: x.media,
        sequence: 0,
        angle: 0,
        angle_grade: AngleGrade::Over,
        grade_off: false,
        conform_lock: c.conform_lock || x.conform_lock,
        by_ai: crate::by_ai::both(&c.by_ai, &x.by_ai),
        trims: if c.trims.is_empty() { x.trims.clone() } else { c.trims.clone() },
        takes: vec![],
        take: 0,
        stream: x.stream,
        name: x.name.clone(),
        channel_mode: if c.channel_mode == 0 { x.channel_mode } else { c.channel_mode },
        channel_order: if c.channel_order.is_empty() { x.channel_order.clone() } else { c.channel_order.clone() },
        stabilization: x.stabilization.clone(),
        retime: if c.retime == RetimeMode::Nearest { x.retime } else { c.retime },
        flow: if c.retime == RetimeMode::Nearest { x.flow } else { c.flow },
        ..c.clone()
    };
    if kind == TrackKind::Video {
        n.video = both(&c.video, &x.video, "picture")?;
        ensure!(c.stabilization.is_none() || x.stabilization.is_none(), "'{}' and its recording are both stabilised", c.name);
        if !own {
            (n.grade, n.versions) = (x.grade.clone(), x.versions.clone());
            n.group = if c.group == 0 { x.group } else { c.group };
        }
        n.fx = x.fx.iter().chain(&c.fx).cloned().collect();
    } else {
        n.audio = both(&c.audio, &x.audio, "sound")?;
        let mut own = c.afx.clone();
        crate::samples::taken_out(p, &mut own, c, x);
        n.afx = x.afx.iter().cloned().chain(own).collect();
    }
    Ok(n)
}
