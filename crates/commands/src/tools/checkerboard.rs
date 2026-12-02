//! Mixed dialogue parted onto tracks that take turns: by who speaks, or by the shots of the picture.
use super::*;
use pn_model::edit as ed;
use pn_speech::timeline::{self, Said};

/// A stretch of a clip that belongs to one track.
#[derive(Clone, Debug, PartialEq)]
struct Part {
    from: Time,
    to: Time,
    /// Who or which turn: what makes two parts different.
    key: usize,
}
pub(super) fn run(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let by = a.str("by").unwrap_or("speaker");
    let xf = match a.get("crossfade") {
        Some(_) => a.dur("crossfade", seq.rate)?.unwrap_or_default(),
        None => Time::SECOND / 50,
    };
    ensure!(xf.0 >= 0 && xf <= Time::SECOND, "crossfade: 0 to 1 second");
    let half = ed::on_sample(seq.sample_rate, xf / 2);
    let mut clips: Vec<(Id, ClipRef)> = vec![];
    for id in a.need_clips("clips", app, &seq)? {
        let Some((t, c)) = seq.audio.iter().find_map(|t| t.clips.iter().find(|c| c.id == id).map(|c| (t, c))) else {
            bail!("clips: {} is not sound; name the clips on audio tracks", cid(id))
        };
        ensure!(!t.locked, "track {} is locked: unlock it to edit it", seq.track_label(t.id));
        clips.push((t.id, c.clone()))
    }
    clips.sort_by_key(|c| (seq.audio.iter().position(|t| t.id == c.0), c.1.start));
    let p = app.project();
    // names of the keys, in the order in which they come; parts of each clip
    let mut names: Vec<String> = vec![];
    let (mut whole, mut parted) = (vec![], vec![]);
    if by == "speaker" {
        let said = timeline::said(&p, &seq, false);
        for (t, c) in &clips {
            let w: Vec<&Said> = said.iter().filter(|w| w.clip == c.id && w.end > c.start && w.start < c.end()).collect();
            let who = |w: &Said| p.media.get(&w.media).and_then(|m| m.transcript(w.stream)).map(|t| t.speaker_name(w.speaker)).unwrap_or_default();
            let parts = by_speaker(&seq, c, &w, &who, &mut names);
            if parts.is_empty() { whole.push(c.id) } else { parted.push((*t, c.clone(), parts)) }
        }
        ensure!(!parted.is_empty(), "nobody is told apart in these clips: transcribe(op=create) writes what is said, transcribe(op=speakers) who says it");
        ensure!(names.len() > 1, "only {} speaks in these clips: there is nothing to part", names[0]);
    } else {
        let cuts = shots(&seq);
        names = vec![String::new(); 2];
        for (t, c) in &clips {
            parted.push((*t, c.clone(), by_shot(c, &cuts)))
        }
        ensure!(parted.iter().any(|x| x.2.len() > 1), "there is no cut of the picture inside these clips");
    }
    let ((made, tracks), info) = app.mutate(a, "Checkerboard", |p| {
        // the track of a key: the first that comes on a track stays there, the others get new ones below it, each with the strip of where it comes from
        let mut of: Vec<(Id, usize, Id)> = vec![];
        let mut made = vec![];
        for (from, c, parts) in &parted {
            let mut keys: Vec<usize> = vec![];
            parts.iter().for_each(|x| if !keys.contains(&x.key) { keys.push(x.key) });
            for key in keys {
                if of.iter().any(|x| (x.0, x.1) == (*from, key)) {
                    continue;
                }
                let first = !of.iter().any(|x| x.0 == *from);
                let tid = if first {
                    *from
                } else {
                    let s = p.seq(seq.id).context("timeline")?;
                    let like = s.audio.iter().find(|t| t.id == *from).context("track")?.clone();
                    let at = of.iter().filter(|x| x.0 == *from).filter_map(|x| s.audio.iter().position(|t| t.id == x.2)).max().unwrap_or(0) + 1;
                    let tid = ed::add_track(p, seq.id, TrackKind::Audio, Some(at), "")?;
                    strip_like(p, seq.id, tid, &like)?;
                    tid
                };
                if !names[key].is_empty() {
                    let t = p.track_mut(seq.id, tid)?;
                    if t.name.is_empty() || !first {
                        t.name = names[key].clone()
                    }
                }
                of.push((*from, key, tid))
            }
            let n = parts.len();
            let parts: Vec<ed::SoundPart> = parts
                .iter()
                .enumerate()
                .map(|(i, x)| ed::SoundPart {
                    from: if i == 0 { x.from } else { x.from - half },
                    to: if i + 1 == n { x.to } else { x.to + half },
                    track: of.iter().find(|o| (o.0, o.1) == (*from, x.key)).map_or(*from, |o| o.2),
                    fade_in: if i == 0 { Time::ZERO } else { half * 2 },
                    fade_out: if i + 1 == n { Time::ZERO } else { half * 2 },
                })
                .collect();
            let ids = ed::sound_parts(p, seq.id, c.id, &parts)?;
            for (id, x) in ids.iter().zip(&parts) {
                go_on(p, seq.id, *id, c, x)?
            }
            made.extend(ids.into_iter().zip(&parts).map(|(id, x)| (id, x.track)));
        }
        let mut tracks: Vec<(Id, usize)> = of.iter().map(|x| (x.2, x.1)).collect();
        tracks.dedup();
        Ok((made, tracks))
    })?;
    let now = app.seq(a)?;
    let label = |t: Id| now.track_label(t);
    let mut o = json!({
        "by": by,
        "tracks": tracks.iter().map(|(t, k)| { let mut v = json!({"track": label(*t)}); if !names[*k].is_empty() { v["speaker"] = json!(names[*k]) } v }).collect::<Vec<_>>(),
        "count": made.len(),
        "parts": made.iter().take(400).filter_map(|(id, t)| now.clip(*id).map(|c| json!({"clip": cid(*id), "track": label(*t), "from": tc(&now, c.start), "to": tc(&now, c.end())}))).collect::<Vec<_>>(),
    });
    if !whole.is_empty() {
        o["left_whole"] = json!(whole.iter().map(|c| cid(*c)).collect::<Vec<_>>());
        o["note"] = json!("what was left whole has no transcript that tells speakers apart")
    }
    Ok(with(info, o).into())
}
/// Fades of the clip that go on in a part which begins (ends) over another one: that edge has the fade of the parts, the rest of its own is in its volume.
fn go_on(p: &mut Project, seq: Id, id: Id, c: &Clip, x: &ed::SoundPart) -> Result<()> {
    let sch = schemas::clip_audio();
    let curve = |idx: usize| pn_audio::FadeCurve::from_index(c.audio.i(sch, idx, c.key_origin));
    let ((from, up), (to, down)) = (c.fade_in_run(), c.fade_out_run());
    let at = |t: Time, a: Time, long: Time| (t - a).0 as f64 / long.0.max(1) as f64;
    let (rise, fall) = (curve(schemas::ca::FADE_IN_CURVE), curve(schemas::ca::FADE_OUT_CURVE));
    // what of them this part has not got as a fade
    let (first, last) = (x.from <= c.start || x.fade_in.0 == 0, x.to >= c.end() || x.fade_out.0 == 0);
    let ups = (!first && c.fade_in.0 > 0 && from + up > x.from).then(|| (x.from, (from + up).min(x.to)));
    let downs = (!last && c.fade_out.0 > 0 && to - down < x.to).then(|| ((to - down).max(x.from), x.to));
    for (a, b, rising) in ups.map(|r| (r.0, r.1, true)).into_iter().chain(downs.map(|r| (r.0, r.1, false))) {
        // (a hundred points a second, and more where it is nearly silent: there a decibel is soon gone)
        let n = ((b - a).0 / (FLICKS / 100)).clamp(2, 20_000);
        let gain = |t: Time| if rising { rise.gain(at(t, from, up)) } else { fall.gain(at(to, t, down)) };
        let local = p.seq(seq).and_then(|s| s.clip(id)).context("clip")?.clone();
        let mut pts: Vec<(Time, f32)> = (0..=n).map(|i| a + (b - a).mul_f64(i as f64 / n as f64)).map(|t| (local.local_time(t), 20.0 * gain(t).max(1e-5).log10())).collect();
        pts.dedup_by_key(|x| x.0);
        let m = automation::Merge { back: Time(1), held: false, trim: true, tol: 0.004 };
        automation::write(&mut p.clip_mut(seq, id)?.audio, sch, "volume", &pts, m)?
    }
    Ok(())
}
/// The sound of a track goes through the same strip and the same way as that of another.
fn strip_like(p: &mut Project, seq: Id, track: Id, like: &Track) -> Result<()> {
    let mut afx = like.afx.clone();
    for e in &mut afx {
        e.id = p.new_id()
    }
    let mut feed = like.feed.clone();
    for s in &mut feed.sends {
        s.id = p.new_id()
    }
    let t = p.track_mut(seq, track)?;
    (t.audio, t.afx, t.feed, t.muted, t.solo, t.label) = (like.audio.clone(), afx, feed, like.muted, like.solo, like.label);
    Ok(())
}
/// Parts by who speaks: they change in the middle of the pause between two words. What nobody is known to say belongs to whoever spoke before.
fn by_speaker(seq: &Sequence, c: &Clip, w: &[&Said], who: &dyn Fn(&Said) -> String, names: &mut Vec<String>) -> Vec<Part> {
    let known = |w: &&&Said| w.speaker != 0 && !who(w).is_empty();
    let mut out: Vec<Part> = vec![];
    let mut last: Option<&Said> = None;
    for x in w {
        if known(&x) {
            let n = who(x);
            let key = names.iter().position(|k| *k == n).unwrap_or_else(|| {
                names.push(n);
                names.len() - 1
            });
            match out.last_mut() {
                None => out.push(Part { from: c.start, to: c.end(), key }),
                Some(l) if l.key != key => {
                    let before = last.map_or(x.start, |l| l.end).min(x.start);
                    let at = ed::on_sample(seq.sample_rate, before + (x.start - before) / 2).clamp(c.start, c.end());
                    l.to = at;
                    out.push(Part { from: at, to: c.end(), key })
                }
                _ => {}
            }
        }
        last = Some(x)
    }
    out.retain(|p| p.to > p.from);
    out
}
/// Where the picture that is seen changes.
fn shots(seq: &Sequence) -> Vec<Time> {
    let mut v: Vec<Time> = seq
        .video
        .iter()
        .filter(|t| !t.muted)
        .flat_map(|t| &t.clips)
        .filter(|c| c.enabled && matches!(c.kind, ClipKind::Media | ClipKind::Compound | ClipKind::Multicam))
        .flat_map(|c| [c.start, c.end()])
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}
/// Parts by the shots, in turn: the same turn for all clips at one time.
fn by_shot(c: &Clip, cuts: &[Time]) -> Vec<Part> {
    let first = cuts.partition_point(|t| *t <= c.start);
    let mut out = vec![Part { from: c.start, to: c.end(), key: first % 2 }];
    for (k, t) in cuts.iter().enumerate().skip(first).take_while(|(_, t)| **t < c.end()) {
        if let Some(l) = out.last_mut() {
            l.to = *t
        }
        out.push(Part { from: *t, to: c.end(), key: (k + 1) % 2 })
    }
    out
}
