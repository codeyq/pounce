//! Sound at its samples: cuts at places where the wave goes through zero, and samples that are made anew.
use super::produce::only_clips;
use super::*;
use pn_audio::{Mixer, Plays, RenderOpts};
use pn_model::edit::{SoundBy, nudge_sound};
use pn_model::samples::{self, CHANNELS, EDITS, KIND, LONGEST, MOST, RATE, Recording, SampleEdit, from_text, to_text};
use std::sync::Arc;

/// A stretch of what a clip sounds like without its effects, volume and fades, both sides, from a frame of the timeline on.
fn bare(app: &App, p: &ProjectRef, seq: &SequenceRef, id: Id, from: i64, n: usize) -> Result<Vec<[f32; 2]>> {
    let mut q = (**p).clone();
    let c = q.clip_mut(seq.id, id)?;
    // (what was repaired in its recording is of it)
    c.afx.retain(|e| e.kind == KIND);
    for k in ["volume", "pan"] {
        c.audio.reset(k)
    }
    (c.head, c.tail, c.fade_in, c.fade_out) = (None, None, Time::ZERO, Time::ZERO);
    (c.fade_in_part, c.fade_out_part) = Default::default();
    let s = q.seq(seq.id).cloned().context("timeline")?;
    let (p, s) = only_clips(&q, &s, &[id])?;
    let mut out = vec![0f32; n * 2];
    let o = RenderOpts { meters: false, edge_ms: 0.0, ..RenderOpts::offline() };
    let mut m = Mixer::new(RATE as u32);
    m.render(&p, &s, from, &mut out, &*app.engine.sound.assets, &o);
    if let Some(e) = m.take_fault() {
        bail!("cannot read the sound of {e}")
    }
    Ok(out.as_chunks::<2>().0.to_vec())
}
fn sounds(seq: &Sequence, id: Id) -> Result<()> {
    let (t, _, c) = seq.find(id).context("clip")?;
    ensure!(t.kind == TrackKind::Audio, "'{}' is not sound; give the clip on the audio track", c.name);
    ensure!(!t.locked, "track {} is locked", seq.track_label(t.id));
    Ok(())
}
/// Edges go to the nearest place where the wave goes through zero.
pub(super) fn zero_crossing(app: &App, a: &Args) -> Result<Out> {
    let (p, seq) = (app.project(), app.seq(a)?);
    let ids = a.need_clips("clips", app, &seq)?;
    let within = a.f64("within").unwrap_or(0.01);
    ensure!((0.0005..=0.1).contains(&within), "within is from 0.0005 to 0.1 s");
    let edge = a.str("edge").unwrap_or("both");
    ensure!(matches!(edge, "head" | "tail" | "both"), "edge is head, tail or both");
    let reach = (within * RATE as f64) as i64;
    let mut moves: Vec<(Id, SoundBy, Time, Value)> = vec![];
    let mut rows = vec![];
    for id in &ids {
        sounds(&seq, *id)?;
        let (t, i, c) = seq.find(*id).context("clip")?;
        for head in [true, false] {
            if edge == "head" && !head || edge == "tail" && head {
                continue;
            }
            // a cut belongs to the clip that begins there
            if !head && t.adjacent_next(i).is_some_and(|n| ids.contains(&n.id)) {
                continue;
            }
            let at = if head { c.start } else { c.end() };
            let k = at.to_scale(RATE);
            let first = (k - reach).max(0);
            // (a little more of it is played than the clip shows: of the handles)
            let x = bare_wide(app, &p, &seq, *id, first, (k + reach - first + 1) as usize, reach)?;
            let m: Vec<f32> = x.iter().map(|f| f[0] + f[1]).collect();
            let here = (k - first) as usize;
            let crossing = |j: usize| j > 0 && j < m.len() && (m[j - 1] < 0.0 && m[j] >= 0.0 || m[j - 1] > 0.0 && m[j] <= 0.0);
            let found = (0..m.len() as i64).flat_map(|d| [here as i64 + d, here as i64 - d]).find(|j| *j > 0 && crossing(*j as usize));
            let mut o = json!({"clip": cid(*id), "edge": if head { "head" } else { "tail" }});
            match found {
                None => o["left"] = json!("the wave does not go through zero near by"),
                Some(j) => {
                    let by = j - here as i64;
                    o["moved_smp"] = json!(by);
                    o["level"] = json!([(m[here.min(m.len() - 1)] as f64 * 0.5 * 1e4).round() / 1e4, (m[j as usize] as f64 * 0.5 * 1e4).round() / 1e4]);
                    let how = match head {
                        true if t.adjacent_prev(i).is_some() => SoundBy::Roll,
                        true => SoundBy::Head,
                        false if t.adjacent_next(i).is_some() => SoundBy::Roll,
                        false => SoundBy::Tail,
                    };
                    let who = if !head && how == SoundBy::Roll { t.adjacent_next(i).map_or(*id, |n| n.id) } else { *id };
                    if by != 0 {
                        moves.push((who, how, Time::from_scale(by, RATE), o.clone()));
                    }
                }
            }
            rows.push(o);
        }
    }
    let ((), info) = app.mutate(a, "To zero crossings", |p| {
        for (id, how, by, o) in &moves {
            let done = nudge_sound(p, seq.id, &[*id], *by, *how)?;
            ensure!(done == *by, "too little media or room beside {} for its {} to go {} samples further", cid(*id), o["edge"].as_str().unwrap_or("edge"), by.to_scale(RATE));
        }
        Ok(())
    })?;
    Ok(with(info, json!({"edges": rows})).into())
}
/// The same with `more` frames of its media on both sides of the clip, as far as there are.
fn bare_wide(app: &App, p: &ProjectRef, seq: &SequenceRef, id: Id, from: i64, n: usize, more: i64) -> Result<Vec<[f32; 2]>> {
    let mut q = (**p).clone();
    // alone on its track it has room on both sides
    let s = q.seq_mut(seq.id)?;
    for t in &mut s.audio {
        if t.clips.iter().any(|c| c.id == id) {
            std::sync::Arc::make_mut(t).clips.retain(|c| c.id == id)
        }
    }
    for how in [SoundBy::Head, SoundBy::Tail] {
        let by = if how == SoundBy::Head { -more } else { more };
        // (what there is not is not played)
        let _ = nudge_sound(&mut q, seq.id, &[id], Time::from_scale(by, RATE), how);
    }
    let q = std::sync::Arc::new(q);
    let s = q.seq(seq.id).cloned().context("timeline")?;
    bare(app, &q, &s, id, from, n)
}
/// Frames of the recording that a clip plays, every channel by itself, with what was repaired in it.
fn recorded(app: &App, p: &ProjectRef, c: &Clip, first: i64, n: usize) -> Result<Vec<Vec<f32>>> {
    let at = |k: i64| Time::from_scale(k, RATE);
    let own = c.kind == ClipKind::Media;
    let channels = if own { p.media_item(c.media).map_or(0, |m| pn_audio::recorded::count(m, c.stream)) } else { 2 };
    ensure!(channels > 0, "'{}' has no sound", c.name);
    let mut out = vec![];
    for k in 0..if own { channels } else { 1 } {
        // as it was recorded, at its own speed, with nothing done to it
        let mut x = Clip { id: 1, kind: c.kind, media: c.media, stream: c.stream, sequence: c.sequence, angle: c.angle, generator: c.generator.clone(), gen_params: c.gen_params.clone(), src_in: at(first), dur: at(n as i64), ..Clip::default() };
        x.afx = c.afx.iter().filter(|e| e.kind == KIND).cloned().collect();
        x.channel_mode = if own { 4 + k as u8 } else { 0 };
        let mut q = (**p).clone();
        if own {
            q.media_mut(c.media)?.channel_order.clear();
        }
        let t = Arc::new(Track { id: 2, kind: TrackKind::Audio, clips: vec![Arc::new(x)], ..Default::default() });
        let s = Arc::new(Sequence { id: q.new_id(), sample_rate: RATE as u32, audio: vec![t], ..Default::default() });
        let mut y = vec![0f32; n * 2];
        let o = RenderOpts { meters: false, edge_ms: 0.0, ..RenderOpts::offline() };
        let mut m = Mixer::new(RATE as u32);
        m.render(&Arc::new(q), &s, 0, &mut y, &*app.engine.sound.assets, &o);
        if let Some(e) = m.take_fault() {
            bail!("cannot read the sound of {e}")
        }
        for side in 0..if own { 1 } else { 2 } {
            out.push(y.iter().skip(side).step_by(2).copied().collect());
        }
    }
    Ok(out)
}
/// The channels of its recording that are heard on one side, and nowhere else.
fn channels_of(p: &Project, seq: &Sequence, c: &Clip, left: bool) -> Result<Vec<u8>> {
    let (t, ..) = seq.find(c.id).context("clip")?;
    let Some(g) = pn_audio::formats::of_clip(p, c, t.feed.format) else { return Ok(vec![if left { 1 } else { 2 }]) };
    let (a, b) = if left { (0, 1) } else { (1, 0) };
    let v: Vec<u8> = (0..g.len()).filter(|k| g[*k][a] != 0.0).map(|k| k as u8 + 1).collect();
    let word = if left { "left" } else { "right" };
    ensure!(!v.is_empty(), "nothing of '{}' is heard on the {word}", c.name);
    if let Some(k) = v.iter().find(|k| g[**k as usize - 1][b] != 0.0) {
        bail!("channel {k} of the recording is heard on both sides, not on the {word} alone: leave channels out")
    }
    Ok(v)
}
/// Samples of the recording are filled in from what is around them, or are those that are given.
pub(super) fn repair(app: &App, a: &Args) -> Result<Out> {
    let (p, seq) = (app.project(), app.seq(a)?);
    let id = match &a.need_clips("clips", app, &seq)?[..] {
        [one] => *one,
        v => bail!("samples of one clip are repaired at a time, not of {}", v.len()),
    };
    sounds(&seq, id)?;
    let c = seq.clip(id).context("clip")?;
    let of = Recording::of(&p, c).with_context(|| format!("clip:{id} has no recording"))?;
    let (track, ..) = seq.find(id).context("clip")?;
    ensure!(c.kind != ClipKind::Multicam || c.stream != ALL_STREAMS || track.feed.format.channels() <= 2, "'{}' plays every channel of its angle, which its two sides are not: repair it in the timeline inside, or flatten it first (multicam op=flatten)", c.name);
    let plays = Plays::of(c, RATE as u32).with_context(|| format!("nothing of clip:{id} is heard: it stands still"))?;
    let at = |k: &str| -> Result<Option<i64>> { Ok(a.get(k).map(|v| everyday::fine(v, &seq).or_else(|| crate::args::parse_time(v, app, &seq).ok()).with_context(|| format!("'{k}': cannot read {v} as a time"))).transpose()?.map(|t| t.to_scale(RATE))) };
    let from = at("from")?.context("from is required: a time of the timeline (\"1.25\", \"60500smp\")")?;
    let given: Option<Vec<f32>> = a.get("samples").map(|v| v.as_array().into_iter().flatten().filter_map(Value::as_f64).map(|x| x as f32).collect());
    let (lo, hi) = (c.start.to_scale(RATE), c.end().to_scale(RATE));
    let outside = || format!("it is not inside of clip:{id}, which is from {:.5} to {:.5} s", c.start.secs(), c.end().secs());
    let (first, n, back) = match &given {
        Some(v) => {
            ensure!(!v.is_empty() && v.len() <= LONGEST, "samples: 1 to {LONGEST} values from -1 to 1");
            ensure!(a.get("to").is_none(), "to is not needed: the samples say how long it is");
            ensure!(from >= lo && from < hi, "{}", outside());
            let (k, _, back) = plays.frames(from, from + 1).context("the clip stands still there")?;
            let n = v.len() as i64;
            let first = if back { k + 1 - n } else { k };
            // all of them are of what the clip plays
            let (x, y) = c.source_range();
            let there = if plays.unity() { from + n <= hi } else { first >= x.to_scale(RATE) && first + n <= y.to_scale(RATE) + 1 };
            ensure!(there, "{}", outside());
            (first, n, back)
        }
        None => {
            let to = at("to")?.context("to is required, or samples")?;
            ensure!(to > from, "the range is empty");
            ensure!(from >= lo && to <= hi, "{}", outside());
            ensure!(to - from <= MOST as i64, "{} samples at once: at most {LONGEST}", to - from);
            plays.frames(from, to).context("the clip stands still there, or turns round")?
        }
    };
    ensure!(n <= LONGEST as i64, "{n} samples at once: at most {LONGEST}");
    ensure!(given.is_some() || n <= 960, "{n} samples cannot be filled in from what is around them: at most 960 (20 ms); give samples for more");
    ensure!(first >= 0, "the recording begins after {:.5} s", Time::from_scale(from, RATE).secs());
    let n = n as usize;
    let only = match a.str("channels") {
        None | Some("both") => None,
        Some("left") => Some(channels_of(&p, &seq, c, true)?),
        Some("right") => Some(channels_of(&p, &seq, c, false)?),
        Some(x) => bail!("channels is both, left or right, not '{x}'"),
    };
    let mut count = 2;
    let edits: Vec<SampleEdit> = match given {
        Some(mut values) => {
            if back {
                values.reverse()
            }
            only.unwrap_or_else(|| vec![0]).into_iter().map(|channel| SampleEdit { start: first, channel, values: values.clone() }).collect()
        }
        None => {
            // with what was repaired before
            const AROUND: i64 = 1024;
            let from = (first - AROUND).max(0);
            let x = recorded(app, &p, c, from, (first + n as i64 + AROUND - from) as usize)?;
            count = x.len().min(CHANNELS as usize) as u8;
            let k = (first - from) as usize;
            let mut v = vec![];
            for (channel, mut one) in (1..=CHANNELS).zip(x).filter(|x| only.as_ref().is_none_or(|o| o.contains(&x.0))) {
                ensure!(pn_audio::fx::mend(&mut one, k, k + n), "there is too little sound around it to go by");
                v.push(SampleEdit { start: first, channel, values: one[k..k + n].to_vec() });
            }
            v
        }
    };
    if let (Recording::Media { .. }, Some(m)) = (&of, p.media_item(c.media)) {
        count = pn_audio::recorded::count(m, c.stream).min(CHANNELS as usize) as u8
    }
    let made = edits.len();
    let (fx, info) = app.mutate(a, "Repair samples", |p| {
        let new = p.new_id();
        let c = p.clip_mut(seq.id, id)?;
        let k = match c.afx.iter().position(|e| e.kind == KIND && e.enabled && samples::recording(e.params.text(EDITS)).is_some_and(|r| r.is(&of))) {
            Some(k) => k,
            None => {
                // before everything else, as what it has is
                c.afx.insert(0, Effect::new(new, KIND));
                0
            }
        };
        let mut all = from_text(c.afx[k].params.text(EDITS));
        edits.into_iter().for_each(|e| samples::put(&mut all, e, count));
        ensure!(all.iter().map(|e| e.values.len()).sum::<usize>() <= MOST, "clip:{id} has too many repaired samples: bounce it first");
        c.afx[k].params.set_text(EDITS, &to_text(Some(&of), &all));
        Ok(c.afx[k].id)
    })?;
    Ok(with(info, json!({"clip": cid(id), "fx": format!("fx:{fx}"), "samples": n, "from_smp": from, "recorded_from_smp": first, "edits": made})).into())
}
