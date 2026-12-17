//! What limits a clip (media length and frame rate), handles, and turning a `SourceSpec` into clips.
use super::primitives::unscale;
use super::transaction::Ed;
use super::{SPEED_MAX, SPEED_MIN, SourceSpec};
use crate::model::*;
use crate::schemas;
use pn_base::*;
use std::collections::{HashMap, HashSet};

/// Source positions closer than this (45 ns) are the same position: absorbs rounding of speeds that are not whole flicks per frame.
pub(crate) const SLOP: Time = Time(32);
const DEFAULT_DUR: Time = Time(5 * FLICKS);

/// Facts about a clip's source: frame rate (None: not frame based or variable) and end of the usable range (None: endless).
#[derive(Copy, Clone, Debug, Default)]
pub(crate) struct Src {
    pub rate: Option<FrameRate>,
    pub end: Option<Time>,
    /// First usable moment (a subclip).
    pub start: Time,
    /// One picture at any time: there is no source position to move.
    pub still: bool,
    /// Frame duration of the timeline the clip is on (0 = unknown).
    pub grid: Time,
}
impl Src {
    /// The part of a source from `lo` to `hi` that is asked for, on frames; what is not there is refused, with what is.
    pub fn part(&self, lo: Time, hi: Time, name: &str) -> Result<(Time, Time)> {
        let end = self.end.unwrap_or(Time::MAX / 4);
        let on_frame = |t: Time| self.rate.map_or(t, |r| r.snap(t));
        let frame = self.rate.map_or(Time::ZERO, |r| r.frame_dur());
        let (lo, hi) = (on_frame(lo), on_frame(hi));
        // (a subclip begins where it begins)
        ensure!(lo >= self.start && lo < end, "source in {} is outside '{name}' ({} to {})", lo.clock(), self.start.clock(), end.clock());
        ensure!(
            // the last frame of a file may be a part of one
            hi > lo && (hi <= end || hi < end + frame),
            "source out {} must be after the in point and inside '{name}' ({} to {})",
            hi.clock(),
            lo.clock(),
            end.clock()
        );
        Ok((lo, hi.min(end)))
    }
    /// `track` decides whether the video or the audio length counts; None uses the video length when there is any.
    pub fn of(p: &Project, c: &Clip, track: Option<TrackKind>) -> Src {
        match c.kind {
            ClipKind::Media => p.media.get(&c.media).map(|m| Src::media(m, c.stream, track)).unwrap_or_default(),
            ClipKind::Compound | ClipKind::Multicam => p
                .sequences
                .get(&c.sequence)
                .map(|s| Src { rate: Some(s.rate), end: Some(s.duration()), ..Default::default() })
                .unwrap_or_default(),
            _ => Src::default(),
        }
    }
    pub fn media(m: &MediaItem, stream: u32, track: Option<TrackKind>) -> Src {
        if m.info.is_still() {
            return Src { still: true, ..Default::default() };
        }
        let known = |t: Time| (t.0 > 0).then_some(t);
        let v = m.info.video.get(stream as usize).or(m.info.video.first());
        let a = m.info.audio.get(stream as usize).or(m.info.audio.first());
        let rate = v.map(|v| v.rate).filter(|r| r.num > 0 && r.den > 0);
        let video = v.and_then(|v| known(v.duration).or_else(|| rate.filter(|_| v.frames > 0).map(|r| r.from_frame(v.frames))));
        let audio = a.and_then(|a| known(a.duration).map(|d| a.start + d));
        let end = match (video, audio) {
            // one length for picture and sound, but sound that outlasts the picture stays reachable on audio tracks
            (Some(v), Some(a)) if track == Some(TrackKind::Audio) => Some(v.max(a)),
            (Some(v), _) => Some(v),
            (None, Some(a)) if v.is_none() => Some(a),
            _ => known(m.info.duration),
        };
        let limit = m.limit.unwrap_or([Time::ZERO, Time::MAX]);
        let end = end.map(|e| e.min(limit[1]));
        Src { rate: rate.filter(|_| v.is_some_and(|v| !v.vfr)), end, start: limit[0], ..Default::default() }
    }
    /// Pulls a source position that is a rounding error away from an exact one onto it, so that no sequence of edits can drift. Exact
    /// positions are source frame boundaries and what lies whole timeline frames away from one at the clip's speed. Where they are
    /// not whole flicks a forward clip takes the flick after, a reversed one the flick before.
    pub fn settle(&self, t: Time, c: &Clip) -> Time {
        let Some(r) = self.rate else { return t };
        let per_frame = FLICKS as i128 * r.den as i128;
        let frame = r.snap(t);
        if (frame - t).abs() <= SLOP {
            let whole = r.to_frame(frame) as i128 * per_frame % r.num as i128 == 0;
            return if c.reverse && !whole { frame - Time(1) } else { frame };
        }
        let exact = per_frame % r.num as i128 == 0;
        let Some((n, d)) = small_ratio(c.speed.abs()).filter(|_| exact && self.grid.0 > 0) else { return t };
        // in units of 1/d flick: multiples of g
        let (mut g, mut b, d) = (r.frame_dur().0 as i128 * d as i128, self.grid.0 as i128 * n as i128, d as i128);
        while b != 0 {
            (g, b) = (b, g % b);
        }
        let x = t.0 as i128 * d;
        let near = (x + g / 2).div_euclid(g) * g;
        if g < 8 * SLOP.0 as i128 * d || (near - x).abs() > SLOP.0 as i128 * d {
            return t;
        }
        Time(if c.reverse { near.div_euclid(d) } else { -(-near).div_euclid(d) } as i64)
    }
    /// Unused source before the head / after the tail, as timeline time; never negative, MAX = endless.
    pub fn room(&self, c: &Clip, slop: Time) -> (Time, Time) {
        let Some(end) = self.end.filter(|_| c.has_source() && !c.freeze) else { return (Time::MAX, Time::MAX) };
        let (h, t) = if c.remap.len() > 1 {
            let (a, b) = (c.remap[0], c.remap[c.remap.len() - 1]);
            (a.src - self.start + (c.key_origin - a.t) + slop, end - b.src + (b.t - c.key_origin - c.dur) + slop)
        } else {
            let (before, after) = (c.src_in - self.start, end - c.src_in - c.source_span());
            let (h, t) = if c.reverse { (after, before) } else { (before, after) };
            (unscale(h + slop, c.speed), unscale(t + slop, c.speed))
        };
        (h.max(Time::ZERO), t.max(Time::ZERO))
    }
}
/// `Src` for a clip whose track is not at hand.
fn src_anywhere(p: &Project, c: &Clip) -> Src {
    let (v, a) = (Src::of(p, c, Some(TrackKind::Video)), Src::of(p, c, Some(TrackKind::Audio)));
    let on_audio = || p.active().into_iter().chain(p.sequences.having_id(c.id)).any(|s| s.audio.iter().any(|t| t.index_of(c.id).is_some()));
    if v.end != a.end && on_audio() { a } else { v }
}
/// Available media before the used range, in timeline time; Time::MAX for stills/generators/titles.
pub fn handle_head(p: &Project, c: &Clip) -> Time {
    src_anywhere(p, c).room(c, Time::ZERO).0
}
/// Available media after the used range, in timeline time; Time::MAX for stills/generators/titles.
pub fn handle_tail(p: &Project, c: &Clip) -> Time {
    src_anywhere(p, c).room(c, Time::ZERO).1
}

/// True when `from` is `to` or contains it at any depth.
pub(crate) fn nests(p: &Project, from: Id, to: Id) -> bool {
    let (mut seen, mut todo) = (HashSet::new(), vec![from]);
    while let Some(id) = todo.pop() {
        if id == to {
            return true;
        }
        if seen.insert(id) {
            todo.extend(nested_in(p, id));
        }
    }
    false
}
/// How many timelines lie inside each other below this one (0 = it contains none).
pub(crate) fn nested_below(p: &Project, id: Id) -> usize {
    // deeper than anything that is opened it does not matter by how much: every caller compares with MAX_NESTING
    const FAR: usize = 4 * MAX_NESTING;
    fn go(p: &Project, id: Id, known: &mut HashMap<Id, usize>, at: usize) -> usize {
        if let Some(n) = known.get(&id) {
            return *n;
        }
        if at > FAR {
            return 0;
        }
        // a cycle is reported elsewhere; here it only has to end
        known.insert(id, 0);
        let inner: HashSet<Id> = nested_in(p, id).into_iter().collect();
        let n = inner.into_iter().map(|x| go(p, x, known, at + 1) + 1).max().unwrap_or(0);
        known.insert(id, n);
        n
    }
    go(p, id, &mut HashMap::new(), 0)
}
/// The timelines that one shows; of one that is not read by what its text says.
fn nested_in(p: &Project, id: Id) -> Vec<Id> {
    if !p.sequences.is_read(&id) {
        return p.sequences.clip_uses(&id).iter().flat_map(|u| crate::comp::timelines_of_use(p, u)).collect();
    }
    p.seq(id).into_iter().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).flat_map(|c| crate::comp::timelines_of(p, c)).collect()
}
/// Refuses a nested clip that has `below` timelines inside its own when that is deeper than anything can be shown (seen from any timeline).
pub(crate) fn check_nesting(p: &Project, into: Id, below: usize, name: &str) -> Result<()> {
    let mut users: HashMap<Id, HashSet<Id>> = HashMap::new();
    for (id, shows) in crate::comp::shown_by_each(p) {
        for x in shows {
            users.entry(x).or_default().insert(id);
        }
    }
    // longest way up: levels are few, timelines do not contain themselves
    let (mut above, mut level) = (0, HashSet::from([into]));
    while above <= MAX_NESTING {
        level = level.iter().filter_map(|x| users.get(x)).flatten().copied().collect();
        if level.is_empty() {
            break;
        }
        above += 1;
    }
    ensure!(
        above + 1 + below <= MAX_NESTING,
        "'{name}' cannot be placed here: timelines can lie inside each other {MAX_NESTING} deep at most"
    );
    Ok(())
}
pub(crate) fn check_speed(speed: f64) -> Result<()> {
    ensure!(
        speed.is_finite() && (SPEED_MIN..=SPEED_MAX).contains(&speed),
        "speed {:.4} is out of range: use {SPEED_MIN} to {SPEED_MAX} (1 = 100 %)",
        speed
    );
    Ok(())
}

/// Timeline length a source has to fill.
#[derive(Copy, Clone)]
pub(crate) enum Want {
    Natural,
    Exactly(Time),
    /// Change the speed so that the whole source range fits.
    Fit(Time),
}
/// A source ready to be placed: `clip` is complete except for id, start, link and stream.
pub(crate) struct Plan {
    pub clip: Clip,
    pub video: Option<u32>,
    pub audio: Vec<u32>,
    /// The sound begins and ends so much later (earlier: < 0) than the picture.
    pub sound: (Time, Time),
    /// The source has an end of its own (a still or a title has none).
    pub ends: bool,
}

/// Default name, video stream, audio streams, limits.
fn describe(e: &Ed, s: &SourceSpec, c: &mut Clip) -> Result<(String, Option<u32>, Vec<u32>, Src)> {
    match s.kind {
        ClipKind::Media => {
            let m = e.p.media_item(s.media).with_context(|| format!("no media with id {}", s.media))?;
            c.media = m.id;
            let n = m.info.video.len() as u32;
            let video = (s.want_video && n > 0).then_some(s.video_stream);
            ensure!(video.is_none_or(|v| v < n), "'{}' has no video stream {} (it has {n})", m.name, s.video_stream);
            let audio: Vec<u32> = match &s.sound_streams {
                _ if !s.want_audio => vec![],
                Some(v) => {
                    let all = m.info.audio.len() as u32;
                    ensure!(!v.is_empty() && v.iter().all(|i| *i < all), "'{}' has no sound stream {:?} (it has {all})", m.name, v);
                    // each once, in the order in which they were named
                    let mut seen = HashSet::new();
                    v.iter().copied().filter(|i| seen.insert(*i)).collect()
                }
                None => m.info.heard(),
            };
            let src = Src::media(m, s.video_stream, Some(if video.is_some() { TrackKind::Video } else { TrackKind::Audio }));
            Ok((if m.name.is_empty() { file_name(&m.path).into() } else { m.name.clone() }, video, audio, src))
        }
        ClipKind::Compound | ClipKind::Multicam => {
            let n = e.p.seq(s.sequence).with_context(|| format!("no timeline with id {}", s.sequence))?;
            ensure!(!nests(e.p, n.id, e.s.id), "'{}' cannot be placed here: it would contain itself", n.name);
            check_nesting(e.p, e.s.id, nested_below(e.p, n.id), &n.name)?;
            c.sequence = n.id;
            let has = |l: &[TrackRef]| l.iter().any(|t| !t.clips.is_empty());
            let src = Src { rate: Some(n.rate), end: Some(n.duration()), ..Default::default() };
            ensure!(n.duration().0 > 0, "timeline '{}' is empty", n.name);
            // (of a multicam clip each recorded track can be a sound of its own)
            let sounds = if s.kind == ClipKind::Multicam { super::multicam::sounds(e.p, n) } else { vec![0] };
            Ok((n.name.clone(), (s.want_video && has(&n.video)).then_some(0), if s.want_audio && has(&n.audio) { sounds } else { vec![] }, src))
        }
        ClipKind::Title => {
            let id = if s.generator.is_empty() { "basic" } else { &s.generator };
            let t = schemas::TITLE_PRESETS.iter().find(|t| t.id == id);
            let t = t.with_context(|| {
                format!("no title preset '{id}'. Valid: {}", schemas::TITLE_PRESETS.iter().map(|t| t.id).collect::<Vec<_>>().join(", "))
            })?;
            c.gen_params = t.params(e.s.width, e.s.height).context("damaged title preset")?;
            Ok((t.en.into(), s.want_video.then_some(0), vec![], Src::default()))
        }
        ClipKind::Generator => {
            let g = schemas::generator(&s.generator);
            let g = g.with_context(|| {
                format!(
                    "no generator '{}'. Valid: {}",
                    s.generator,
                    schemas::GENERATORS.iter().map(|g| g.id).collect::<Vec<_>>().join(", ")
                )
            })?;
            c.generator = g.id.into();
            // a tone and time code are only heard; bars come with theirs
            let video = (s.want_video && !schemas::sound_alone(g.id)).then_some(0);
            let audio = if s.want_audio && (schemas::tone_of(g.id, &c.gen_params).is_some() || schemas::ltc_of(g.id, &c.gen_params).is_some()) { vec![0] } else { vec![] };
            Ok((g.en.into(), video, audio, Src::default()))
        }
        ClipKind::Adjustment => Ok(("Adjustment Clip".into(), s.want_video.then_some(0), vec![], Src::default())),
        ClipKind::Comp => {
            let g = e.p.comp(s.comp).with_context(|| format!("no composition with id {}", s.comp))?;
            for t in g.sources().1 {
                ensure!(!nests(e.p, t, e.s.id), "'{}' cannot be placed here: it shows this timeline", g.name);
                check_nesting(e.p, e.s.id, nested_below(e.p, t) + 1, &g.name)?;
            }
            c.comp = g.id;
            let name = if g.name.is_empty() { "Composition".into() } else { g.name.clone() };
            Ok((name, s.want_video.then_some(0), vec![], Src::default()))
        }
    }
}

pub(crate) fn plan(e: &Ed, s: &SourceSpec, want: Want) -> Result<Plan> {
    let mut c = Clip { kind: s.kind, ..Default::default() };
    let (name, video, audio, src) = describe(e, s, &mut c)?;
    let src = Src { grid: e.fd(), ..src };
    ensure!(
        video.is_some() || !audio.is_empty(),
        "nothing to place: '{name}' has no {}",
        if s.want_video && s.want_audio {
            "video or audio"
        } else if s.want_video {
            "video"
        } else {
            "audio"
        }
    );
    c.name = s.name.clone().unwrap_or(name);
    // (its grade is made when the edit is done: `shared::spread`)
    if let Some(m) = e.p.media.get(&s.media).filter(|m| s.kind == ClipKind::Media && video.is_some() && !m.default_grade.is_empty()) {
        c.shared = m.default_grade.clone()
    }
    let pace = if s.kind == ClipKind::Media { e.p.media_item(s.media).map_or(1.0, |m| m.pace()) } else { 1.0 };
    // what is played at another rate is heard as a tape is
    c.preserve_pitch &= pace == 1.0;
    let count = |d: Time| e.s.rate.to_frame_round(e.snap(d)).max(1);
    let Some(end) = src.end else {
        // endless sources: stills, titles, generators, adjustment clips
        let asked = match (s.src_in, s.src_out) {
            (a, Some(b)) => Some(b - a.unwrap_or_default()),
            _ => None,
        };
        let d = match want {
            Want::Exactly(d) | Want::Fit(d) => d,
            Want::Natural => asked.unwrap_or(DEFAULT_DUR),
        };
        ensure!(d.0 > 0, "the duration must be positive");
        c.dur = e.frames(count(d));
        if s.kind == ClipKind::Media && !src.still {
            ensure!(asked.is_some() || !matches!(want, Want::Natural), "the length of '{}' is unknown: give a source out point", c.name);
            check_speed(s.speed.abs() * pace)?;
            (c.src_in, c.speed, c.reverse) = (s.src_in.unwrap_or_default().max(Time::ZERO), s.speed.abs() * pace, s.speed < 0.0);
        }
        return Ok(Plan { clip: c, video, audio, sound: Default::default(), ends: false });
    };
    ensure!(s.speed != 0.0, "speed must not be 0: freeze the clip instead");
    c.reverse = s.speed < 0.0;
    c.speed = s.speed.abs() * pace;
    let (mut lo, hi) = src.part(s.src_in.unwrap_or(src.start), s.src_out.unwrap_or(end), &c.name)?;
    let most = |lo: Time, speed: f64| e.s.rate.to_frame(unscale(end - lo + SLOP, speed));
    let n = match want {
        Want::Natural => {
            check_speed(c.speed)?;
            let n = count(Time(((hi - lo).0 as f64 / c.speed).round() as i64)).min(most(lo, c.speed));
            ensure!(n > 0, "the source range of '{}' is shorter than one frame of this timeline", c.name);
            n
        }
        Want::Exactly(d) => {
            check_speed(c.speed)?;
            let n = count(d);
            if s.src_in.is_none() && s.src_out.is_some() {
                let need = scale_up(e.frames(n), c.speed);
                lo = hi - need;
                ensure!(
                    lo >= src.start - SLOP,
                    "not enough media before the out point of '{}': {} needed, {} available",
                    c.name,
                    need.clock(),
                    hi.clock()
                );
                lo = src.settle(lo, &c).max(Time::ZERO);
            }
            let max = most(lo, c.speed);
            ensure!(n <= max, "not enough media in '{}': {n} frames needed, {max} available from the in point", c.name);
            n
        }
        Want::Fit(d) => {
            let n = count(d);
            c.speed = (hi - lo).0 as f64 / e.frames(n).0 as f64;
            check_speed(c.speed)?;
            n
        }
    };
    c.dur = e.frames(n);
    c.src_in = if c.reverse && !matches!(want, Want::Exactly(_)) { src.settle(hi - c.source_span(), &c).max(Time::ZERO) } else { lo };
    Ok(Plan { clip: c, video, audio, sound: Default::default(), ends: true })
}
