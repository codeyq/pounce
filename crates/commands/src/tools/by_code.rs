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
            // (a timeline's frame that begins before the recording does shows its first picture, when that is the nearest; pictures that are shorter than that begin
            // with the next frame, each at its time)
            let one = p.media_item(media).and_then(|m| m.info.video.first().map(|v| v.rate.frame_dur())).unwrap_or(s.rate.frame_dur());
            if source.0 * 2 < -one.0 {
                from += s.rate.frame_dur();
                source += s.rate.frame_dur();
            }
            // (its last frame there begins before the recording ends: rounded up, there would be nothing left of it)
            let fd = s.rate.frame_dur();
            let to = if source + (to - from) > b + Time(64) { s.rate.snap_down(from + (b - source)).max(from) } else { to };
            (to > from && source >= -half).then(|| Piece { from, len: to - from, source: source.max(Time::ZERO), over })
        })
        .collect()
}
/// Places them on the first track above that is free there.
pub fn put(p: &mut Project, seq: Id, media: Id, list: &[Piece], sound: bool) -> Result<Vec<Id>> {
    let mut made = vec![];
    for x in list {
        let mut one = |p: &mut Project, len: Time| {
            let src = ed::SourceSpec { media, src_in: Some(x.source), src_out: Some(x.source + len), want_audio: sound, ..Default::default() };
            ed::place(p, seq, &src, ed::PlaceMode::PlaceOnTop, x.from, None, None, Some(len))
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
/// What was recorded at the time of what lies lowest at `t`: every picture with a timecode that covers it, by name.
pub fn angles(p: &Project, s: &Sequence, t: Time) -> Vec<Angle> {
    let under = s.video.iter().filter(|k| !k.muted).filter_map(|k| k.at(t)).map(|x| x.1).find(|c| c.enabled && plain(c) && p.media_item(c.media).is_some_and(|m| code(m).is_some()));
    let Some(c) = under else { return vec![] };
    let trash = p.trashed_bins();
    let there: Vec<(&std::sync::Arc<MediaItem>, super::sync::Code)> = p.media.values().filter(|m| m.info.has_video() && !m.info.is_still() && !trash.contains(&m.bin)).filter_map(|m| Some((m, code(m)?))).collect();
    let Some(mine) = p.media_item(c.media).and_then(|m| code(m)) else { return vec![] };
    let codes: Vec<&super::sync::Code> = std::iter::once(&mine).chain(there.iter().map(|x| &x.1)).collect();
    let (at, _) = clock_times(&codes);
    let now = at[0] + c.source_time(t);
    let shown = s.video.iter().rev().filter(|k| !k.muted).filter_map(|k| k.at(t)).map(|x| x.1).find(|c| c.enabled).map(|c| c.media);
    let mut out: Vec<Angle> = there
        .iter()
        .zip(&at[1..])
        .map(|((m, _), from)| (m, now - *from))
        .filter(|(m, src)| src.0 >= 0 && *src < m.info.duration)
        .map(|(m, source)| Angle { media: m.id, source, until: t + m.info.duration - source, here: shown == Some(m.id) })
        .collect();
    out.sort_by_key(|x| (p.media.get(&x.media).map(|m| m.name.to_lowercase()).unwrap_or_default(), x.media));
    out
}
/// `place mode=synced_angle`: one of them over what is there, from a moment on.
pub(super) fn angle(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    ensure!(a.get("source").is_none() && a.get("sources").is_none(), "synced_angle takes a recording by angle=media:7: leave source out");
    let t = seq.rate.snap_down(a.time("at", app, &seq)?.unwrap_or(app.playhead(&seq)));
    let media = a.id("angle")?;
    let p = app.project();
    let m = p.media_item(media).with_context(|| format!("no media:{media}"))?;
    let all = angles(&p, &seq, t);
    let names: Vec<String> = all.iter().filter_map(|x| p.media.get(&x.media).map(|m| format!("{} '{}'", mid(m.id), m.name))).collect();
    let names = if names.is_empty() { "none".into() } else { names.join(", ") };
    let x = all.iter().find(|x| x.media == media).with_context(|| format!("'{}' was not recorded at the time of {}. There were: {names}", m.name, tc(&seq, t)))?;
    // as long as what lies there shows on, and as it runs itself
    let there = seq.video.iter().filter(|k| !k.muted).filter_map(|k| k.at(t)).map(|x| x.1).find(|c| c.enabled && plain(c)).map_or(x.until, |c| c.end());
    let end = a.dur("duration", seq.rate)?.map_or(there, |d| (t + d).min(there)).min(seq.rate.snap_down(x.until));
    ensure!(end > t, "nothing of '{}' is left behind {}", m.name, tc(&seq, t));
    let piece = Piece { from: t, len: end - t, source: x.source, over: vec![] };
    let (made, info) = app.mutate(a, "Synced angle", |p| put(p, seq.id, media, std::slice::from_ref(&piece), false))?;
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
