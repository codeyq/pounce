//! Chapters and subtitles that are inside media.
use super::*;
pub(super) fn tools() -> Vec<ToolDef> {
    vec![D {
        name: "media_text", title: "Chapters and subtitles in media", zh: "媒体内的章节与字幕", core: false, ro: false, destr: false, idem: false,
        ops: &["list", "cues", "subtitles", "markers"],
        desc: "What a file says in words: chapters and subtitle streams of MKV, WebM, MP4 and MOV, closed captions (CEA-608, CEA-708) of MXF, TS, MP4 and MOV. op=list(id) both ; cues(id, stream=0) the text of a stream, seconds of the media ; subtitles(id, stream=0) puts them on the subtitle track, markers(id) makes its chapters those of the timeline (markers): at the place of clip (default: the first clip of it on the timeline), else from offset seconds on. Subtitles that are pictures (PGS, VobSub) are listed and cannot be read.",
        schema: || obj(json!({"id": st("media id"), "stream": int("Subtitle stream, 0 = first."), "clip": st("Clip of it on the timeline."), "offset": num("Seconds of the timeline where the media begins, instead of a clip."), "limit": int("Most cues to return (default 500)."), "timeline": tl_s()})),
        run,
    }.into()]
}
/// Media time to timeline time.
enum Place {
    At(Time),
    Clip(std::sync::Arc<Clip>),
}
impl Place {
    /// The part of [a, b) that is seen.
    fn span(&self, a: Time, b: Time) -> Option<(Time, Time)> {
        match self {
            Place::At(o) => Some(((a + *o).max(Time::ZERO), b + *o)),
            Place::Clip(c) => {
                let k = c.speed.abs();
                if k <= 0.0 || c.freeze || !c.remap.is_empty() {
                    return None;
                }
                let end = c.src_in + c.dur.mul_f64(k);
                let (a, b) = (a.max(c.src_in), b.min(end));
                if b <= a {
                    return None;
                }
                let at = |t: Time| c.start + if c.reverse { (end - t).mul_f64(1.0 / k) } else { (t - c.src_in).mul_f64(1.0 / k) };
                Some(if c.reverse { (at(b), at(a)) } else { (at(a), at(b)) })
            }
        }
    }
}
fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let id = a.get("id").and_then(id_of).context("'id' is required (media:7)")?;
    let m = p.media.get(&id).with_context(|| format!("no media:{id}"))?.clone();
    let path = std::path::Path::new(&m.path);
    // the clip that was asked for, before the file is read
    if let Some(v) = a.get("clip") {
        let c = a.clip("clip", app, &*app.seq(a)?)?;
        ensure!(app.seq(a)?.clip(c).is_some_and(|c| c.media == id), "{v} is no clip of '{}'", m.name);
    }
    let w = pn_media::words(path).with_context(|| format!("'{}' has no words to read", m.name))?;
    let stream = a.u32("stream").unwrap_or(0);
    let place = |seq: &Sequence| -> Result<Place> {
        if let Some(o) = a.f64("offset") {
            return Ok(Place::At(Time::from_secs(o)));
        }
        let want = a.get("clip").map(|_| a.clip("clip", app, seq)).transpose()?;
        let found = seq.video.iter().chain(&seq.audio).flat_map(|t| t.clips.iter()).filter(|x| x.media == id && want.is_none_or(|w| x.id == w)).min_by_key(|x| x.start);
        let found = found.cloned().with_context(|| format!("'{}' is not on this timeline; give offset, or a clip of it", m.name))?;
        ensure!(!found.freeze && found.remap.is_empty(), "the clip changes its speed; give offset");
        Ok(Place::Clip(found))
    };
    let secs = |t: Time| (t.secs() * 1e4).round() / 1e4;
    Ok(match a.op() {
        "list" => json!({
            "chapters": w.chapters.iter().map(|(t, n)| json!({"at": secs(*t), "title": n})).collect::<Vec<_>>(),
            "subtitles": w.streams.iter().enumerate().map(|(i, s)| json!({"stream": i, "language": s.language, "codec": s.codec, "readable": s.readable, "count": s.count})).collect::<Vec<_>>(),
        }),
        "cues" => {
            let v = pn_media::cues(path, stream)?;
            let n = a.i64("limit").unwrap_or(500) as usize;
            json!({"total": v.len(), "cues": v.iter().take(n).map(|q| json!({"start": secs(q.0), "end": secs(q.1), "text": q.2})).collect::<Vec<_>>()})
        }
        "subtitles" => {
            let seq = app.seq(a)?;
            let at = place(&seq)?;
            let items: Vec<Value> = pn_media::cues(path, stream)?.iter().filter_map(|q| at.span(q.0, q.1).map(|s| json!({"start": s.0.secs(), "end": s.1.secs(), "text": q.2}))).collect();
            ensure!(!items.is_empty(), "no subtitle of it lies in this part");
            let n = items.len();
            let r = app.call(c, "subtitle", json!({"op": "add_many", "items": items, "timeline": format!("timeline:{}", seq.id)}))?;
            with(r.json, json!({"added": n}))
        }
        _ => {
            let seq = app.seq(a)?;
            let at = place(&seq)?;
            ensure!(!w.chapters.is_empty(), "'{}' has no chapters", m.name);
            let list: Vec<(Time, String)> = w.chapters.iter().filter_map(|(t, n)| at.span(*t, *t + Time(1)).map(|s| (seq.rate.snap(s.0), n.clone()))).collect();
            ensure!(!list.is_empty(), "no chapter of it lies in this part");
            let n = list.len();
            let (_, info) = app.mutate(a, "Chapters", |p| {
                for (t, name) in list {
                    let id = p.new_id();
                    p.seq_mut(seq.id)?.markers.push(Marker { id, t, name, chapter: Some(Box::new(Chapter::default())), ..Default::default() });
                }
                p.seq_mut(seq.id)?.markers.sort_by_key(|m| m.t);
                Ok(Value::Null)
            })?;
            with(info, json!({"added": n}))
        }
    }
    .into())
}
