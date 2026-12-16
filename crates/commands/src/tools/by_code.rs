//! `place mode=timecode_overlay`: a recording lies over what was recorded at the same time, by the timecode of both; every frame of it on the frame of that time.
use super::*;
use super::sync::{clock_times, code};
use pn_model::edit as ed;

/// A part of a recording and where it belongs.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    /// Time of the timeline, on its frames.
    pub from: Time,
    pub len: Time,
    /// Time of the recording at `from`.
    pub source: Time,
    /// Over what: the clips whose time it is.
    pub over: Vec<Id>,
}
/// Clips that go on one second a second.
fn plain(c: &Clip) -> bool {
    c.kind == ClipKind::Media && c.speed == 1.0 && !c.reverse && !c.freeze && c.remap.len() < 2
}
/// Where the time from `a` to `b` of a recording belongs on a timeline: over the pictures of other recordings whose time it is, once where several of them have it.
pub fn pieces(p: &Project, s: &Sequence, media: Id, a: Time, b: Time) -> Vec<Piece> {
    let Some(mine) = p.media_item(media).and_then(|m| code(m)) else { return vec![] };
    // (the same clock for all of them)
    let clips: Vec<(&ClipRef, super::sync::Code)> = s
        .video
        .iter()
        .filter(|t| !t.muted)
        .flat_map(|t| &t.clips)
        .filter(|c| plain(c) && c.enabled && c.media != media)
        .filter_map(|c| Some((c, code(p.media_item(c.media)?)?)))
        .collect();
    let codes: Vec<&super::sync::Code> = std::iter::once(&mine).chain(clips.iter().map(|c| &c.1)).collect();
    let (at, _) = clock_times(&codes);
    let half = Time(s.rate.frame_dur().0 / 2);
    let mut found: Vec<(Time, Time, Time, Vec<Id>)> = vec![];
    for (i, (c, _)) in clips.iter().enumerate() {
        // how much later a time of the clock is on the timeline
        let late = c.start - (at[i + 1] + c.source_time(c.start));
        let from = (at[0] + a + late).max(c.start);
        let to = (at[0] + b + late).min(c.end());
        if to - from > half {
            found.push((late, from, to, vec![c.id]))
        }
    }
    found.sort_by_key(|f| (f.1, f.0));
    // parts that go on are one; what another part has already is not covered twice
    let mut out: Vec<(Time, Time, Time, Vec<Id>)> = vec![];
    for f in found {
        match out.last_mut() {
            Some(l) if (l.0 - f.0).abs() < half && f.1 <= l.2 + half => {
                l.2 = l.2.max(f.2);
                l.3.extend(f.3);
            }
            Some(l) if f.1 < l.2 => {
                let rest = l.2;
                if f.2 - rest > half {
                    out.push((f.0, rest, f.2, f.3))
                }
            }
            _ => out.push(f),
        }
    }
    out.into_iter()
        .filter_map(|(late, from, to, over)| {
            let (from, to) = (s.rate.snap(from), s.rate.snap(to));
            // a frame of the timeline shows what is recorded at its time
            let mut source = from - late - at[0];
            let mut from = from;
            // (a timeline's frame that begins before the recording does shows nothing of it: the next one shows its picture of that time. Its first picture there
            // would put every picture behind it as much too early)
            if source < -Time(64) {
                from += s.rate.frame_dur();
                source += s.rate.frame_dur();
            }
            // (its last frame there begins before the recording ends: rounded up, there would be nothing left of it)
            let to = if source + (to - from) > b + Time(64) { s.rate.snap_down(from + (b - source)).max(from) } else { to };
            (to > from && source >= -half).then(|| Piece { from, len: to - from, source: source.max(Time::ZERO), over })
        })
        .collect()
}
/// Places them on the first track above that is free there.
pub fn put(p: &mut Project, seq: Id, media: Id, list: &[Piece], sound: bool) -> Result<Vec<Id>> {
    let mut made = vec![];
    let rate = p.media_item(media).and_then(|m| m.info.video.first().map(|v| v.rate));
    for x in list {
        let one = |p: &mut Project, len: Time| -> Result<ed::Placed> {
            // placed from the beginning of the picture that runs then (a place begins on the nearest one), then at its very time: every frame of the timeline shows
            // the picture whose time it is, and there is as much of it as there is time
            let from = rate.map_or(x.source, |r| r.snap_down(x.source + Time(64)).min(x.source));
            let src = ed::SourceSpec { media, src_in: Some(from), src_out: Some(x.source + len), want_audio: sound, ..Default::default() };
            let r = ed::place(p, seq, &src, ed::PlaceMode::PlaceOnTop, x.from, None, None, Some(len))?;
            for id in r.video.iter().chain(&r.audio) {
                p.clip_mut(seq, *id)?.src_in = x.source
            }
            Ok(r)
        };
        // (its last frame may begin behind the last picture of the recording)
        let fd = p.seq(seq).map_or(Time::ZERO, |s| s.rate.frame_dur());
        let mut q = p.clone();
        let r = match one(&mut q, x.len) {
            Ok(r) => r,
            Err(e) if x.len <= fd => return Err(e),
            Err(_) => {
                q = p.clone();
                one(&mut q, x.len - fd)?
            }
        };
        *p = q;
        made.extend(r.video);
    }
    Ok(made)
}
/// The same over a clip that is slower, faster, backwards, along a curve or still: it goes as that does, so that every picture is of the time of the one below.
fn along(p: &mut Project, seq: Id, media: Id, c: &Clip, x: &Piece) -> Result<Vec<Id>> {
    // (there is room for it at any speed: how it goes is said below)
    let src = ed::SourceSpec { media, speed: ed::SPEED_MIN, want_audio: false, ..Default::default() };
    let made = ed::place(p, seq, &src, ed::PlaceMode::PlaceOnTop, x.from, None, None, Some(x.len))?.video;
    let by = x.source - c.source_time(x.from);
    let fd = p.seq(seq).map_or(Time::SECOND, |s| s.rate.frame_dur());
    for id in &made {
        let k = p.clip_mut(seq, *id)?;
        (k.speed, k.reverse, k.freeze, k.retime, k.flow) = (c.speed, c.reverse, c.freeze, c.retime, c.flow);
        let point = |r: RemapPoint| RemapPoint { src: (r.src + by).max(Time::ZERO), ..r };
        (k.remap, k.key_origin) = (shown(c, x.from, x.from + x.len, fd).into_iter().map(point).collect(), c.local_time(x.from));
        k.src_in = Time::ZERO;
        // (as it stands where it begins)
        k.src_in = if k.remap.len() > 1 { k.source_range().0 } else { x.source - k.source_time(x.from) }.max(Time::ZERO)
    }
    Ok(made)
}
/// The points of a clip's curve between two times of the timeline: what lies outside may be of a time when another recording did not run yet.
fn shown(c: &Clip, from: Time, to: Time, frame: Time) -> Vec<RemapPoint> {
    let (a, b) = (c.local_time(from), c.local_time(to));
    let at = |t: Time| c.source_time(t - c.key_origin + c.start);
    let mut out: Vec<RemapPoint> = vec![];
    for w in c.remap.windows(2).filter(|w| w[0].t < b && w[1].t > a) {
        let (x, y) = (w[0].t.max(a), w[1].t.min(b));
        if (x, y) == (w[0].t, w[1].t) {
            out.push(w[0])
        } else if matches!(w[0].interp, Interp::Linear | Interp::Hold) {
            out.push(RemapPoint { t: x, src: at(x), ..w[0] })
        } else {
            // (a part of a curve: where it is with every frame)
            out.extend((0..).map(|i| x + frame * i).take_while(|t| *t < y).map(|t| RemapPoint::new(t, at(t))))
        }
        // (a curve ends where the next one begins)
        if w[1].t >= b || c.remap.last().is_some_and(|l| l.t == w[1].t) {
            out.push(if y == w[1].t { w[1] } else { RemapPoint::new(y, at(y)) })
        }
    }
    match (out.len(), c.remap.first(), c.remap.last()) {
        // before its first point and behind its last one it goes on as it was recorded
        (0, Some(_), Some(_)) => vec![RemapPoint::new(a, at(a)), RemapPoint::new(b, at(b))],
        _ => out,
    }
}
/// A recording that was running at a moment of a timeline.
#[derive(Clone, Debug, PartialEq)]
pub struct Angle {
    pub media: Id,
    /// Its time at that moment.
    pub source: Time,
    /// Until when it runs, in time of the timeline.
    pub until: Time,
    /// It is what is shown there already.
    pub here: bool,
}
/// The recordings of a moment, what lies there, and how long that stays so.
#[derive(Clone, Debug, PartialEq)]
pub struct Moment {
    pub angles: Vec<Angle>,
    /// The clip whose time it is, and its track.
    pub clip: Id,
    pub track: Id,
    /// Times of the timeline from which on, and up to which, the same ones run.
    pub from: Time,
    pub to: Time,
}
/// What was recorded at the time of what lies lowest at `t`: every picture with a timecode that covers it, by name.
pub fn angles(p: &Project, s: &Sequence, t: Time) -> Vec<Angle> {
    moment(p, s, t).map(|m| m.angles).unwrap_or_default()
}
pub fn moment(p: &Project, s: &Sequence, t: Time) -> Option<Moment> {
    let coded = |c: &Clip| c.enabled && c.kind == ClipKind::Media && p.media_item(c.media).is_some_and(|m| code(m).is_some());
    let (track, c) = s.video.iter().filter(|k| !k.muted).filter_map(|k| Some((k.id, k.at(t)?.1))).find(|x| coded(x.1))?;
    let trash = p.trashed_bins();
    let there: Vec<(&std::sync::Arc<MediaItem>, super::sync::Code)> = p.media.values().filter(|m| m.info.has_video() && !m.info.is_still() && !trash.contains(&m.bin)).filter_map(|m| Some((m, code(m)?))).collect();
    let mine = p.media_item(c.media).and_then(|m| code(m))?;
    let codes: Vec<&super::sync::Code> = std::iter::once(&mine).chain(there.iter().map(|x| &x.1)).collect();
    let (at, _) = clock_times(&codes);
    let now = at[0] + c.source_time(t);
    let shown = s.video.iter().rev().filter(|k| !k.muted).filter_map(|k| k.at(t)).map(|x| x.1).find(|c| c.enabled).map(|c| c.media);
    // as long as the same clips lie there on every track
    let (mut from, mut to) = (Time::ZERO, Time(i64::MAX / 4));
    for k in s.video.iter().filter(|k| !k.muted) {
        let i = k.clips.partition_point(|c| c.start <= t);
        for edge in k.clips[i.saturating_sub(1)..(i + 1).min(k.clips.len())].iter().flat_map(|c| [c.start, c.end()]) {
            if edge <= t { from = from.max(edge) } else { to = to.min(edge) }
        }
    }
    let mut out: Vec<Angle> = vec![];
    for ((m, _), begun) in there.iter().zip(&at[1..]) {
        let source = now - *begun;
        // (and the same recordings run: they begin and end when what lies there passes that time, as fast as it is shown and whichever way)
        let edges = if plain(c) {
            vec![t - source, t - source + m.info.duration]
        } else {
            let zero = c.source_time(t) - source;
            [zero, zero + m.info.duration].into_iter().flat_map(|x| c.moments(x)).collect()
        };
        let mut until = if plain(c) { Time::MAX } else { c.end() };
        for edge in edges {
            if edge <= t { from = from.max(edge) } else { (to, until) = (to.min(edge), until.min(edge)) }
        }
        if source.0 >= 0 && source < m.info.duration {
            out.push(Angle { media: m.id, source, until, here: shown == Some(m.id) })
        }
    }
    out.sort_by_key(|x| (p.media.get(&x.media).map(|m| m.name.to_lowercase()).unwrap_or_default(), x.media));
    Some(Moment { angles: out, clip: c.id, track, from, to })
}
/// `place mode=synced_angle`: one of them over what is there, from a moment on.
pub(super) fn angle(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    ensure!(a.get("source").is_none() && a.get("sources").is_none(), "synced_angle takes a recording by angle=media:7: leave source out");
    let t = seq.rate.snap_down(a.time("at", app, &seq)?.unwrap_or(app.playhead(&seq)));
    let media = a.id("angle")?;
    let p = app.project();
    let m = p.media_item(media).with_context(|| format!("no media:{media}"))?;
    let now = moment(&p, &seq, t);
    let below = now.as_ref().and_then(|m| seq.clip(m.clip));
    let all = now.as_ref().map_or(&[][..], |m| &m.angles);
    let names: Vec<String> = all.iter().filter_map(|x| p.media.get(&x.media).map(|m| format!("{} '{}'", mid(m.id), m.name))).collect();
    let names = if names.is_empty() { "none".into() } else { names.join(", ") };
    let x = all.iter().find(|x| x.media == media).with_context(|| format!("'{}' was not recorded at the time of {}. There were: {names}", m.name, tc(&seq, t)))?;
    // as long as what lies there shows on, and as it runs itself
    let there = below.map_or(x.until, |c| c.end());
    let end = a.dur("duration", seq.rate)?.map_or(there, |d| (t + d).min(there)).min(seq.rate.snap_down(x.until));
    ensure!(end > t, "nothing of '{}' is left behind {}", m.name, tc(&seq, t));
    let piece = Piece { from: t, len: end - t, source: x.source, over: vec![] };
    let (made, info) = app.mutate(a, "Synced angle", |p| match below {
        Some(c) if !plain(c) => along(p, seq.id, media, c, &piece),
        _ => put(p, seq.id, media, std::slice::from_ref(&piece), false),
    })?;
    let now = app.project();
    let q = now.seq(seq.id).cloned().unwrap_or_else(|| seq.clone());
    let on = made.first().and_then(|c| q.find(*c)).map(|f| q.track_label(f.0.id));
    Ok(with(info, json!({"video": made.iter().map(|c| cid(*c)).collect::<Vec<_>>(), "track": on, "from": time_json(&q, t), "to": time_json(&q, end)})).into())
}
pub(super) fn run(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let v = a.get("source").context("source is required: {\"media\": \"media:7\", \"in\": \"2s\", \"out\": \"5s\"}")?;
    let src = super::edit::spec(app, v, &seq)?;
    let p = app.project();
    ensure!(src.kind == ClipKind::Media, "only a recording has a timecode: source is media");
    let m = p.media_item(src.media).with_context(|| format!("no media:{}", src.media))?;
    ensure!(m.info.has_video(), "'{}' has no picture", m.name);
    ensure!(code(m).is_some(), "'{}' has no timecode", m.name);
    let (i, o) = (src.src_in.or(m.mark_in).unwrap_or_default(), src.src_out.or(m.mark_out).unwrap_or(m.info.duration));
    ensure!(o > i, "out must be after in");
    let list = pieces(&p, &seq, src.media, i, o);
    ensure!(!list.is_empty(), "none of the clips of '{}' was recorded at the time of '{}'", seq.name, m.name);
    let sound = Args::new(v.as_str().map_or_else(|| v.clone(), |_| json!({})))?.bool("audio").unwrap_or(false);
    let (made, info) = app.mutate(a, "Timecode overlay", |p| put(p, seq.id, src.media, &list, sound))?;
    let now = app.project();
    let q = now.seq(seq.id).cloned().unwrap_or_else(|| seq.clone());
    let tell = |x: &Piece, c: Option<&Id>| {
        json!({"clip": c.map(|c| cid(*c)), "track": c.and_then(|c| q.find(*c)).map(|f| q.track_label(f.0.id)), "from": time_json(&q, x.from), "to": time_json(&q, x.from + x.len), "over": x.over.iter().map(|c| cid(*c)).collect::<Vec<_>>()})
    };
    Ok(with(info, json!({"video": made.iter().map(|c| cid(*c)).collect::<Vec<_>>(), "placed": list.iter().enumerate().map(|(i, x)| tell(x, made.get(i))).collect::<Vec<_>>()})).into())
}
