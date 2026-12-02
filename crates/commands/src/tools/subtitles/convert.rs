//! Captions and the clips they belong to; captions as titles, titles as captions.
use super::*;

pub(super) fn link(app: &App, a: &Args) -> Result<Out> {
    needs_names(a, &*app.seq(a)?)?;
    let seq = app.seq(a)?;
    let mine = captions_of(app, a, &seq)?;
    ensure!(!mine.is_empty(), "there are no subtitles");
    if a.op() == "unlink" {
        let ids: Vec<Id> = mine.iter().map(|x| x.1).filter(|c| seq.clip(*c).is_some_and(|c| seq.links_clips(c.link))).collect();
        ensure!(!ids.is_empty(), "none of these subtitles is linked");
        // translations stay the pair they are
        let pairs: Vec<Vec<Id>> = mine.iter().filter(|x| ids.contains(&x.1)).filter_map(|x| Some((x, seq.clip(x.1)?))).map(|(x, c)| std::iter::once(x.1).chain(twins(&seq, x.0, c).into_iter().map(|t| t.1)).collect::<Vec<_>>()).filter(|v| v.len() > 1).collect();
        let (_, info) = app.mutate(a, "Unlink subtitles", |p| {
            let all: Vec<Id> = ids.iter().chain(pairs.iter().flatten()).copied().collect();
            ed::unlink(p, seq.id, &all)?;
            for v in &pairs {
                let link = p.new_id();
                for c in v {
                    p.clip_mut(seq.id, *c)?.link = link
                }
            }
            Ok(())
        })?;
        return Ok(with(info, json!({"unlinked": ids.len(), "subtitles": named(&seq, &ids)})).into());
    }
    let said = timeline::said(&app.project(), &seq, true);
    let (mut pairs, mut alone) = (vec![], vec![]);
    for (t, id) in &mine {
        let Some(c) = seq.clip(*id) else { continue };
        match under(&seq, &said, c) {
            // (its translations come along)
            Some(clip) => {
                for id in std::iter::once(*id).chain(twins(&seq, *t, c).into_iter().map(|x| x.1)) {
                    if !pairs.iter().any(|p: &(Id, Id)| p.0 == id) {
                        pairs.push((id, clip))
                    }
                }
            }
            None => alone.push(*id),
        }
    }
    ensure!(!pairs.is_empty(), "under {} lies no clip", if mine.len() == 1 { "this subtitle" } else { "these subtitles" });
    let (_, info) = app.mutate(a, "Link subtitles", |p| ed::link_captions(p, seq.id, &pairs))?;
    let mut to: Vec<Id> = pairs.iter().map(|x| x.1).collect();
    to.sort_unstable();
    to.dedup();
    let mut o = json!({"linked": pairs.len(), "clips": to.iter().map(|c| cid(*c)).collect::<Vec<_>>()});
    if !alone.is_empty() {
        o["alone"] = named(&seq, &alone)
    }
    Ok(with(info, o).into())
}
/// The clip that a caption belongs to: the one that says most of it, else the picture that it stands over, else the sound.
fn under(seq: &Sequence, said: &[Said], c: &Clip) -> Option<Id> {
    let mut by: Vec<(Id, i64)> = vec![];
    for w in &said[said.partition_point(|w| w.end <= c.start)..] {
        if w.start >= c.end() {
            break;
        }
        let d = (w.end.min(c.end()) - w.start.max(c.start)).0;
        match by.iter_mut().find(|b| b.0 == w.clip) {
            Some(b) => b.1 += d,
            None => by.push((w.clip, d)),
        }
    }
    // (of equals the first)
    if let Some((id, _)) = by.into_iter().rev().max_by_key(|b| b.1) {
        return Some(id);
    }
    let mid = c.start + c.dur / 2;
    let at = |t: &TrackRef| t.at(mid).map(|x| x.1.clone()).filter(|k| k.enabled);
    let seen = seq.video.iter().rev().filter(|t| !t.muted).filter_map(at).find(|k| matches!(k.kind, ClipKind::Media | ClipKind::Compound | ClipKind::Multicam));
    seen.or_else(|| seq.audio.iter().filter(|t| !t.muted).find_map(at)).map(|k| k.id)
}

/// The first track from `from` on, upwards, where nothing lies in the way.
fn free(list: &[TrackRef], clips: &[Arc<Clip>]) -> Option<usize> {
    let hit = |t: &TrackRef| clips.iter().any(|c| t.clips[t.lower_bound(c.start)..].iter().take_while(|x| x.start < c.end()).any(|x| x.end() > c.start));
    list.iter().position(|t| !t.locked && !hit(t))
}
pub(super) fn convert(app: &App, a: &Args) -> Result<Out> {
    match a.need("into")? {
        "titles" => to_titles(app, a),
        _ => to_captions(app, a),
    }
}
/// What a title on a subtitle track (or, where nobody placed it, on a track of pictures) really is.
fn resolved(seq: &Sequence, c: &Clip) -> ParamSet {
    let plain = Clip { runs: vec![], ..c.clone() };
    pn_render::titles::params(seq, &plain).into_owned()
}
fn to_titles(app: &App, a: &Args) -> Result<Out> {
    needs_names(a, &*app.seq(a)?)?;
    let seq = app.seq(a)?;
    let mine = captions_of(app, a, &seq)?;
    ensure!(!mine.is_empty(), "there are no subtitles");
    ensure!(a.get("track").is_none() || a.get("clips").is_none(), "track: titles go above everything; which subtitles are meant is said by clips or by track");
    // track by track, the lower one first: two that are shown together stay on each other
    let mut rows: Vec<(Id, Vec<Arc<Clip>>)> = vec![];
    for t in &seq.subs {
        let v: Vec<Arc<Clip>> = t.clips.iter().filter(|c| mine.iter().any(|m| m.1 == c.id)).map(|c| Arc::new(Clip { gen_params: resolved(&seq, c), ..Clip::clone(c) })).collect();
        if !v.is_empty() {
            ensure!(!t.locked, "track {} is locked: unlock it to edit it", seq.track_label(t.id));
            rows.push((t.id, v))
        }
    }
    let (tracks, info) = app.mutate(a, "Subtitles to titles", |p| {
        let mut to = vec![];
        for (from, clips) in &rows {
            let s = p.seq(seq.id).context("timeline")?;
            // above everything that is seen there, and above the row before
            let least = to.last().and_then(|t| s.video.iter().position(|x| x.id == *t)).map_or(0, |i| i + 1);
            let top = s.video.iter().rposition(|t| clips.iter().any(|c| t.clips[t.lower_bound(c.start)..].iter().take_while(|x| x.start < c.end()).any(|x| x.end() > c.start))).map_or(0, |i| i + 1).max(least);
            let place = free(&s.video[top.min(s.video.len())..], clips).map(|i| s.video[top + i].id);
            let tid = match place {
                Some(t) => t,
                None => ed::add_track(p, seq.id, TrackKind::Video, None, "")?,
            };
            take(p, seq.id, *from, clips)?;
            put_on(p, &seq, tid, clips)?;
            to.push(tid)
        }
        Ok(to)
    })?;
    let now = app.seq(a)?;
    let ids: Vec<Id> = rows.iter().flat_map(|r| r.1.iter().map(|c| c.id)).collect();
    Ok(with(info, json!({"titles": ids.len(), "clips": ids.iter().map(|c| cid(*c)).collect::<Vec<_>>(), "tracks": tracks.iter().map(|t| now.track_label(*t)).collect::<Vec<_>>()})).into())
}
fn take(p: &mut Project, seq: Id, track: Id, clips: &[Arc<Clip>]) -> Result<()> {
    p.track_mut(seq, track)?.clips.retain(|c| !clips.iter().any(|x| x.id == c.id));
    Ok(())
}
fn put_on(p: &mut Project, seq: &Sequence, track: Id, clips: &[Arc<Clip>]) -> Result<()> {
    let t = p.track_mut(seq.id, track)?;
    ensure!(!t.locked, "track {} is locked: unlock it to edit it", seq.track_label(track));
    t.clips.extend(clips.iter().cloned());
    settle(t, seq)
}
fn to_captions(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let ids = a.need_clips("clips", app, &seq)?;
    let mut mine: Vec<(Id, Arc<Clip>)> = vec![];
    for id in &ids {
        let at = seq.video.iter().find_map(|t| t.clips.iter().find(|c| c.id == *id).map(|c| (t, c)));
        let Some((t, c)) = at.filter(|x| x.1.kind == ClipKind::Title) else {
            bail!("clips: {} is no title on a track of pictures", cid(*id))
        };
        ensure!(!t.locked, "track {} is locked: unlock it to edit it", seq.track_label(t.id));
        ensure!(!text_of(c).trim().is_empty(), "clips: {} has no text", cid(*id));
        mine.push((t.id, c.clone()))
    }
    mine.sort_by_key(|m| m.1.start);
    if let Some(w) = mine.windows(2).find(|w| w[0].1.end() > w[1].1.start) {
        bail!("{} and {} are shown at the same time: subtitles of one track are not; convert them one after the other, with track", cid(w[0].1.id), cid(w[1].1.id))
    }
    let clips: Vec<Arc<Clip>> = mine.iter().map(|m| m.1.clone()).collect();
    let want = a.track("track", &seq)?;
    if let Some(t) = want {
        let t = seq.subs.iter().find(|s| s.id == t).context("track: that is not a subtitle track")?;
        ensure!(free(std::slice::from_ref(t), &clips).is_some(), "there are subtitles on {} at that time (or it is locked): choose another track, or none for a new one", seq.track_label(t.id));
    }
    let (tid, info) = app.mutate(a, "Titles to subtitles", |p| {
        let s = p.seq(seq.id).context("timeline")?;
        let tid = match want.or_else(|| free(&s.subs, &clips).map(|i| s.subs[i].id)) {
            Some(t) => t,
            None => ed::add_track(p, seq.id, TrackKind::Subtitle, None, "")?,
        };
        // what differs from what a subtitle of that track is anyway is its own
        let mut probe = Sequence::clone(p.seq(seq.id).context("timeline")?);
        let far = probe.duration() + Time::SECOND;
        let t = probe.subs.iter_mut().find(|t| t.id == tid).context("track")?;
        let empty = Clip { id: Id::MAX, kind: ClipKind::Title, start: far, dur: Time::SECOND, ..Default::default() };
        Arc::make_mut(t).clips.push(Arc::new(empty.clone()));
        let base = resolved(&probe, &empty);
        let mut out = vec![];
        for (from, c) in &mine {
            let mut g = resolved(&seq, c);
            for d in schemas::title().defs.iter().filter(|d| d.id != "text") {
                if same(&g, &base, d) {
                    g.reset(d.id)
                } else if g.find(d.id).is_none() {
                    put(&mut g, d.id, &pn_model::params::value_json(d, &d.def))?
                }
            }
            out.push(Arc::new(Clip { gen_params: g, ..Clip::clone(c) }));
            take(p, seq.id, *from, std::slice::from_ref(c))?
        }
        put_on(p, &seq, tid, &out)?;
        Ok(tid)
    })?;
    let now = app.seq(a)?;
    let ids: Vec<Id> = clips.iter().map(|c| c.id).collect();
    Ok(with(info, json!({"track": now.track_label(tid), "count": ids.len(), "subtitles": named(&now, &ids)})).into())
}
/// A parameter is the same in both, whatever says so.
fn same(a: &ParamSet, b: &ParamSet, d: &ParamDef) -> bool {
    a.keys(d.id) == b.keys(d.id) && a.axes(d.id) == b.axes(d.id) && a.is_off(d.id) == b.is_off(d.id) && a.text(d.id) == b.text(d.id) && (a.keys(d.id).is_some() || a.value(schemas::title(), d.id, Time::ZERO) == b.value(schemas::title(), d.id, Time::ZERO))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Captions whose style moves in another way are of another style, though the keyframes are at the same times with the same values.
    #[test]
    fn a_style_is_the_same_with_the_ways_of_its_axes() {
        let s = schemas::title();
        let d = s.def("position").unwrap();
        let mut a = ParamSet::default();
        a.set_keys(s, "position", vec![Keyframe::vec(Time::ZERO, [0.1, 0.2, 0.0, 0.0]), Keyframe::vec(Time::SECOND, [0.5, 0.6, 0.0, 0.0])]).unwrap();
        a.separate(s, "position").unwrap();
        let mut b = a.clone();
        assert!(same(&a, &b, d));
        b.change_keys(s, "position", |c, l| Ok(l.iter().map(|k| if c == Some(0) { k.with(Interp::Hold) } else { *k }).collect())).unwrap();
        assert!(a.keys("position") == b.keys("position") && !same(&a, &b, d));
    }
}
