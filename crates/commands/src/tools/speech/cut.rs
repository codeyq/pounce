//! Cutting by words: taking out, moving, placing, building a rough cut.
use super::*;
mod script;

pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "delete" => delete(app, a),
        "move" => shift(app, a),
        "place" => place(app, a),
        "fillers" => fillers(app, a),
        "pauses" => pauses(app, a),
        "align_script" => script::align(app, c, a),
        _ => assemble(app, c, a),
    }
}
/// Ranges of time with the tracks they are taken out of.
type Parts = Vec<(Time, Time, Vec<Id>)>;

fn extent(seq: &Sequence) -> impl Fn(Id) -> Option<(Time, Time)> + '_ {
    |c| seq.clip(c).map(|c| (c.start, c.end()))
}
/// Words named by number or by what they say.
fn chosen(a: &Args, w: &[Said]) -> Result<Vec<usize>> {
    let mut v: Vec<usize> = word_ranges(a, "words", w.len())?.into_iter().flatten().collect();
    if let Some(t) = a.str("text") {
        ensure!(!pn_speech::text::key(t).is_empty(), "text: there are no letters in it");
        let hits = search::Index::of(w).find(t, false);
        ensure!(!hits.is_empty(), "'{t}' is not said on this timeline; transcript(op=search, fuzzy=true) finds what sounds similar");
        ensure!(
            hits.len() == 1 || a.bool("all") == Some(true),
            "'{t}' is said {} times (words {}); give words, or all=true for every one",
            hits.len(),
            hits.iter().take(12).map(|h| h.words.start.to_string()).collect::<Vec<_>>().join(", ")
        );
        v.extend(hits.into_iter().flat_map(|h| h.words))
    }
    v.sort_unstable();
    v.dedup();
    ensure!(!v.is_empty(), "give words ([first, last]) or text");
    Ok(v)
}
fn taken(seq: &Sequence, took: &[(Time, Time)]) -> Value {
    let sum: Time = took.iter().fold(Time::ZERO, |s, r| s + (r.1 - r.0));
    json!({"removed_s": secs(sum), "ranges": took.iter().take(500).map(|r| json!({"from": time_json(seq, r.0), "to": time_json(seq, r.1)})).collect::<Vec<_>>()})
}
fn delete(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let w = spoken(app, &seq)?;
    let v = chosen(a, &w)?;
    let what: Parts = timeline::parts(&seq, &w, &v);
    let close = a.bool("close").unwrap_or(true);
    let (took, info) = app.mutate(a, "Delete words", |p| timeline::take_out(p, seq.id, &what, close))?;
    let said: String = timeline::runs(&w, &v).into_iter().map(|r| timeline::text(&w[r])).collect::<Vec<_>>().join(" … ");
    Ok(with(with(with(info, taken(&seq, &took)), json!({"words": v.len(), "text": said.chars().take(300).collect::<String>()})), guessed(&w, &v)).into())
}
/// What is said of cuts that may go through a word.
fn guessed(w: &[Said], chosen: &[usize]) -> Value {
    match timeline::guessed(w, chosen) {
        0 => json!({}),
        n => json!({"estimated_cuts": n, "say": format!("{n} of these cuts lie between words whose times are estimated, and may go through one: have the person listen, or take whole sentences")}),
    }
}
fn shift(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let w = spoken(app, &seq)?;
    let v = word_ranges(a, "words", w.len())?;
    let [r] = &v[..] else { bail!("words: one range at a time") };
    let before = match a.get("before") {
        Some(v) if v.as_str().is_some_and(|s| s == "end") => w.len(),
        Some(v) => v
            .as_u64()
            .map(|x| x as usize)
            .filter(|x| *x < w.len())
            .with_context(|| format!("before: the number of a word (0 to {}) or \"end\", not {v}", w.len() - 1))?,
        None => bail!("missing 'before': the word in front of which they go, or \"end\""),
    };
    ensure!(before < r.start || before > r.end, "before: the words are there already");
    let at = extent(&seq);
    // whole clips and parts of clips: everything between the first and the last word on the tracks that say them
    let (x, y) = (timeline::cut_range(&w, &(r.start..r.start + 1), &at).0, timeline::cut_range(&w, &(r.end - 1..r.end), &at).1);
    let mut tracks: Vec<Id> = w[r.clone()].iter().flat_map(|k| timeline::tracks_of(&seq, k.clip)).collect();
    tracks.sort_unstable();
    tracks.dedup();
    // the place: in the pause in front of the word, behind the last one
    let t = match w.get(before) {
        Some(_) => timeline::cut_range(&w, &(before..before + 1), &at).0,
        None => seq.tracks().filter(|t| tracks.contains(&t.id)).map(|t| t.end()).max().unwrap_or_default(),
    };
    let near = |t: Time| seq.rate.from_frame(seq.rate.to_frame_round(t));
    let (x, y, t) = (near(x), near(y), near(t));
    ensure!(t <= x || t >= y, "before: that word is said at the same time as those that move");
    let (clips, info) = app.mutate(a, "Move words", |p| {
        // carve the part out of its clips
        for cut in [x, y] {
            let s = p.seq(seq.id).context("timeline")?;
            let hit: Vec<Id> =
                s.tracks().filter(|k| tracks.contains(&k.id) && k.at(cut).is_some_and(|c| c.1.start < cut)).map(|k| k.id).collect();
            if !hit.is_empty() {
                ed::split(p, seq.id, cut, &hit, false)?;
            }
        }
        let s = p.seq(seq.id).context("timeline")?;
        let ids: Vec<Id> = s
            .tracks()
            .filter(|k| tracks.contains(&k.id))
            .flat_map(|k| &k.clips)
            .filter(|c| c.start >= x && c.end() <= y)
            .map(|c| c.id)
            .collect();
        ensure!(!ids.is_empty(), "there is nothing to move");
        let load = ed::copy_clips(p, seq.id, &ids)?;
        let first = ed::copied_at(&load);
        ed::extract(p, seq.id, x, y, &tracks)?;
        let to = if t >= y { t - (y - x) } else { t };
        // where they go into a clip, what is linked to it is cut with it and makes room as it does
        let s = p.seq(seq.id).context("timeline")?;
        let mut into: Vec<Id> = s.tracks().filter(|k| tracks.contains(&k.id)).filter_map(|k| k.at(to).map(|c| c.1)).filter(|c| c.start < to).flat_map(|c| timeline::tracks_of(s, c.id)).collect();
        into.retain(|k| s.track(*k).and_then(|k| k.at(to)).is_some_and(|c| c.1.start < to));
        into.sort_unstable();
        into.dedup();
        if !into.is_empty() {
            ed::split(p, seq.id, to, &into, false)?;
        }
        // a pause in front of the part comes along
        ed::paste_clips(p, seq.id, &load, to + (first - x), ed::PlaceMode::Insert, 0)
    })?;
    let all: Vec<usize> = r.clone().collect();
    Ok(with(with(info, json!({"clips": clips.into_iter().map(cid).collect::<Vec<_>>(), "text": timeline::text(&w[r.clone()]).chars().take(300).collect::<String>()})), guessed(&w, &all)).into())
}
/// Source range of a span: words, or seconds.
fn source(p: &Project, m: &Arc<MediaItem>, v: &Value, stream: Option<u32>, handle: Time) -> Result<(Time, Time)> {
    let own = Args::new(json!({"from": v["from"], "to": v["to"]}))?;
    let (from, to) = crate::there::range_of_media(&own, m, FrameRate::new(1000, 1))?;
    let (lo, hi) = match v.get("words").filter(|w| !w.is_null()) {
        Some(w) => {
            let mut o = json!({"words": w});
            if let Some(s) = stream {
                o["stream"] = json!(s)
            }
            let args = Args::new(o)?;
            let (_, i) = transcript_of(p, m.id, &args)?;
            let t = &m.transcripts[i];
            let r = word_ranges(&args, "words", t.words.len())?;
            let (a, b) = (r.iter().map(|r| r.start).min().unwrap_or(0), r.iter().map(|r| r.end).max().unwrap_or(1));
            paper::span(t, &(a..b), handle)
        }
        None => (from.context("a span needs words, or from and to")?, to.context("a span needs words, or from and to")?),
    };
    within(m, (lo, hi))
}
/// What of a range there is in a recording, or in the part of one that a subclip is.
fn within(m: &MediaItem, (lo, hi): (Time, Time)) -> Result<(Time, Time)> {
    let end = m.info.duration.max(m.info.audio.iter().map(|a| a.duration).max().unwrap_or_default());
    let (first, end) = m.limit.map_or((Time::ZERO, end), |[a, b]| (a, if end.0 > 0 { b.min(end) } else { b }));
    let (lo, hi) = (lo.max(first), if end.0 > 0 { hi.min(end) } else { hi });
    ensure!(hi > lo, "'{}': the span is empty or behind its end", m.name);
    Ok((lo, hi))
}
fn spec(m: &MediaItem, r: (Time, Time)) -> ed::SourceSpec {
    ed::SourceSpec {
        media: m.id,
        src_in: Some(r.0),
        src_out: Some(r.1),
        want_video: m.info.has_video() && !m.info.is_still(),
        want_audio: m.info.has_audio(),
        ..Default::default()
    }
}
fn handles(a: &Args, d: f64) -> Result<Time> {
    let h = a.f64("handles").unwrap_or(d);
    ensure!((0.0..=60.0).contains(&h), "handles: {h} s is not between 0 and 60");
    Ok(Time::from_secs(h))
}
fn place(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let p = app.project();
    let id = a.id("id")?;
    let m = p.media.get(&id).with_context(|| format!("no media:{id}"))?.clone();
    let r = source(&p, &m, a.raw(), a.u32("stream"), handles(a, 0.1)?)?;
    let mode = match a.str("mode").unwrap_or("insert") {
        "append" => ed::PlaceMode::Append,
        "overwrite" => ed::PlaceMode::Overwrite,
        _ => ed::PlaceMode::Insert,
    };
    let at = a.time("at", app, &seq)?.unwrap_or_else(|| app.playhead(&seq));
    let (placed, info) = app.mutate(a, "Place words", |p| ed::place(p, seq.id, &spec(&m, r), mode, at, None, None, None))?;
    Ok(with(info, json!({"clips": placed.video.iter().chain(&placed.audio).map(|i| cid(*i)).collect::<Vec<_>>(), "start": time_json(&seq, placed.start), "end": time_json(&seq, placed.end), "source": [secs(r.0), secs(r.1)]})).into())
}
/// Only what certain clips say.
fn of_clips(app: &App, a: &Args, seq: &Sequence, w: &[Said]) -> Result<Option<std::collections::HashSet<Id>>> {
    if a.get("clips").is_none() {
        return Ok(None);
    }
    let ids: std::collections::HashSet<Id> = ed::expand_linked(seq, &a.need_clips("clips", app, seq)?).into_iter().collect();
    ensure!(w.iter().any(|w| ids.contains(&w.clip)), "clips: nobody says anything in them");
    Ok(Some(ids))
}
/// A list of things that would go: previewed, taken out, or marked.
fn carry_out(app: &App, a: &Args, seq: &Sequence, label: &str, what: &[(Time, Time, Vec<Id>, String)], list: Vec<Value>) -> Result<Out> {
    let sum: Time = what.iter().fold(Time::ZERO, |s, r| s + (r.1 - r.0));
    let about = json!({"count": list.len(), "seconds": secs(sum), "found": list});
    let action = a.str("action").unwrap_or("preview");
    if action == "preview" || what.is_empty() {
        return Ok(with(about, json!({"preview": action == "preview"})).into());
    }
    let (took, info) = app.mutate(a, label, |p| {
        if action == "mark" {
            for (x, y, _, n) in what {
                let t = seq.rate.from_frame(seq.rate.to_frame(*x));
                ed::add_marker(
                    p,
                    seq.id,
                    Marker {
                        id: 0,
                        t,
                        dur: seq.rate.snap(*y - t),
                        name: n.clone(),
                        note: String::new(),
                        color: LabelColor::Orange,
                        ..Default::default()
                    },
                )?;
            }
            return Ok(vec![]);
        }
        let parts: Parts = what.iter().map(|w| (w.0, w.1, w.2.clone())).collect();
        timeline::take_out_sound(p, seq.id, &parts, action == "delete")
    })?;
    let mut o = with(info, about);
    if action != "mark" {
        o = with(o, taken(seq, &took))
    }
    Ok(o.into())
}
fn fillers(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let w = spoken(app, &seq)?;
    let only = of_clips(app, a, &seq, &w)?;
    let found = filler::find(&w, &filler::tongues(&app.project()), a.bool("phrases") == Some(true), a.bool("repeats") == Some(true), &a.strings("more"));
    let found: Vec<filler::Found> = found.into_iter().filter(|f| only.as_ref().is_none_or(|o| o.contains(&w[f.from].clip))).collect();
    let list = found.iter().map(|f| json!({"words": [f.from, f.to - 1], "text": timeline::text(&w[f.from..f.to]), "why": f.why, "start": secs(w[f.from].start), "end": secs(w[f.to - 1].end), "clip": cid(w[f.from].clip)})).collect();
    let chosen: Vec<usize> = found.iter().flat_map(|f| f.from..f.to).collect();
    let said = |a: Time, b: Time| {
        found.iter().find(|f| w[f.from].start < b && w[f.to - 1].end > a).map_or(String::new(), |f| timeline::text(&w[f.from..f.to]))
    };
    let what: Vec<(Time, Time, Vec<Id>, String)> =
        timeline::parts(&seq, &w, &chosen).into_iter().map(|(x, y, t)| (x, y, t, said(x, y))).collect();
    let mut o = carry_out(app, a, &seq, "Remove fillers", &what, list)?;
    if a.str("action") != Some("mark") {
        o.json = with(o.json, guessed(&w, &chosen))
    }
    Ok(o)
}
fn pauses(app: &App, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let w = spoken(app, &seq)?;
    let only = of_clips(app, a, &seq, &w)?;
    let (longest, keep) = (a.f64("longest").unwrap_or(0.8), a.f64("keep").unwrap_or(0.15));
    ensure!((0.1..=60.0).contains(&longest) && (0.0..=10.0).contains(&keep), "longest: 0.1 to 60 s; keep: 0 to 10 s");
    let v: Vec<(usize, Time, Time)> = filler::pauses(&w, Time::from_secs(longest), Time::from_secs(keep))
        .into_iter()
        .filter(|x| only.as_ref().is_none_or(|o| o.contains(&w[x.0].clip)))
        .collect();
    let list = v.iter().map(|(i, x, y)| json!({"after_word": i, "start": secs(*x), "end": secs(*y), "clip": cid(w[*i].clip)})).collect();
    let what: Vec<(Time, Time, Vec<Id>, String)> =
        v.iter().map(|(i, x, y)| (*x, *y, timeline::tracks_of(&seq, w[*i].clip), "pause".to_string())).collect();
    carry_out(app, a, &seq, "Shorten pauses", &what, list)
}
/// Where the recordings of clips are silent, by level.
pub(crate) fn silence(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    use pn_audio::analysis::activity::{self, SilenceOpts};
    const RATE: u32 = 48000;
    let seq = app.seq(a)?;
    let p = app.project();
    let pad = a.f64("pad").unwrap_or(0.1);
    let min = a.f64("min_silence").unwrap_or(0.5);
    ensure!((0.0..=10.0).contains(&pad) && (0.05..=60.0).contains(&min), "pad: 0 to 10 s; min_silence: 0.05 to 60 s");
    // a picture clip stands for the sound linked to it
    let ids = ed::expand_linked(&seq, &a.need_clips("clips", app, &seq)?);
    let clips: Vec<(Id, ClipRef)> =
        seq.audio.iter().flat_map(|t| t.clips.iter().filter(|c| ids.contains(&c.id)).map(|c| (t.id, c.clone()))).collect();
    ensure!(!clips.is_empty(), "clips: none of them has sound");
    let (mut what, mut list, mut done) = (vec![], vec![], std::collections::HashSet::new());
    for (i, (_, k)) in clips.iter().enumerate() {
        (c.progress)(i as f64 / clips.len() as f64, "looking for silence");
        ensure!(!(c.cancelled)(), "cancelled");
        // partners of a link are cut with it
        if k.link != 0 && !done.insert(k.link) {
            continue;
        }
        ensure!(k.kind == ClipKind::Media, "'{}' has no recording of its own", k.name);
        ensure!(!k.reverse && !k.freeze && k.remap.len() < 2, "'{}' is played backwards, frozen or ramped; render it first", k.name);
        let m = p.media.get(&k.media).context("media")?;
        ensure!(!m.offline, "'{}' is offline; relink it with media_relink", m.name);
        let asset = app.engine.sound.assets.get(m, k.stream, RATE).with_context(|| format!("the sound of '{}' cannot be read", m.name))?;
        let (lo, hi) = k.source_range();
        let (from, n) = (lo.to_scale(RATE as i64), (hi - lo).to_scale(RATE as i64).max(1) as usize);
        asset.wait_until((from + n as i64).min(asset.frames()), &|| (c.cancelled)())?;
        let x = pn_audio::analysis::read_mono(&*asset, from, n)?;
        // (seconds are those of the timeline)
        let min = min * k.speed;
        let o = SilenceOpts { threshold: a.f64("threshold").map(|v| v as f32), min_silence: min, pad: 0.0, ..Default::default() };
        let (found, gate) = activity::silence_gated(&x, RATE, &o);
        let gate = json!({"dbfs_rms": (gate.threshold as f64 * 10.0).round() / 10.0, "is": if gate.found { "found" } else { "chosen" }});
        for s in found {
            // what is shorter stays, at the ends of a clip too
            if (s.len() as f64) < min * RATE as f64 {
                continue;
            }
            // the ends of a clip need no pad on their outer side
            let pads = Time::from_secs(pad * k.speed);
            let (a0, b0) = s.times(RATE);
            let (x0, y0) = (if s.start <= 0 { lo } else { lo + a0 + pads }, if s.end >= n as i64 { hi } else { lo + b0 - pads });
            let (Some(x0), Some(y0)) = (timeline::plays_at(k, x0), timeline::plays_at(k, y0)) else { continue };
            let (x0, y0) = (x0.max(k.start), y0.min(k.end()));
            if y0 - x0 < seq.rate.frame_dur() {
                continue;
            }
            list.push(json!({"start": secs(x0), "end": secs(y0), "clip": cid(k.id), "gate": gate}));
            what.push((x0, y0, timeline::tracks_of(&seq, k.id), "silence".to_string()))
        }
    }
    let mut o = carry_out(app, a, &seq, "Remove silence", &what, list)?;
    o.json["pad_s"] = json!(pad);
    Ok(o)
}
fn assemble(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let handle = handles(a, 0.1)?;
    let mut spans: Vec<(Arc<MediaItem>, (Time, Time), String)> = vec![];
    let mut missing: Vec<String> = vec![];
    let script = match a.str("path") {
        Some(f) => {
            let path = abs_path(f);
            let bytes = pn_base::bounded::read(&path, 10 << 20).with_context(|| path.display().to_string())?;
            Some(String::from_utf8(bytes).with_context(|| format!("{}: not a text file in UTF-8", path.display()))?)
        }
        None => a.str("text").map(String::from),
    };
    ensure!(script.as_ref().is_none_or(|s| !pn_speech::text::key(s).is_empty()), "{}: there are no words in it", if a.get("path").is_some() { "path" } else { "text" });
    for v in a.list("spans") {
        let id = v.get("id").and_then(id_of).context("spans: each needs the id of its media")?;
        let m = p.media.get(&id).with_context(|| format!("spans: no media:{id}"))?;
        let r = source(&p, m, &v, v["stream"].as_u64().map(|x| x as u32), handle)?;
        spans.push((m.clone(), r, String::new()))
    }
    if let Some(s) = &script {
        ensure!(spans.is_empty(), "give spans, or a script, not both");
        // (a subclip says what is said in it)
        let own = |m: &MediaItem, t: &Arc<Transcript>| match m.limit {
            Some([a, b]) => Arc::new(Transcript { words: t.words.iter().filter(|w| w.start >= a && w.end <= b).cloned().collect(), ..Transcript::clone(t) }),
            None => t.clone(),
        };
        let all: Vec<(Arc<MediaItem>, Arc<Transcript>)> = timeline::transcripts(&p).map(|(m, t)| (m.clone(), own(m, t))).collect();
        ensure!(!all.is_empty(), "there are no transcripts; make them with transcribe(op=create)");
        let lines = paper::lines_of(s);
        ensure!(!lines.is_empty(), "the script has no lines");
        ensure!(lines.len() <= 5000, "the script has {} lines; 5000 at most", lines.len());
        (c.progress)(0.1, "looking for the lines");
        for l in paper::find(&lines, &all, &|| (c.cancelled)())? {
            match l.found {
                Some((i, w, _)) => {
                    let (m, t) = &all[i];
                    spans.push((m.clone(), within(m, paper::span(t, &w, handle))?, l.text))
                }
                None => missing.push(l.text),
            }
        }
    }
    ensure!(
        !spans.is_empty(),
        "{}",
        if missing.is_empty() {
            "give spans, text or path".into()
        } else {
            format!("none of the {} lines is said in a transcript", missing.len())
        }
    );
    let target = if a.get("timeline").is_some() { Some(app.seq(a)?) } else { None };
    let ((sid, out), info) = app.mutate(a, "Assemble", |p| {
        let sid = match &target {
            Some(s) => s.id,
            None => {
                // as the first recording with a picture is
                let v = spans.iter().find_map(|s| s.0.info.video.first().filter(|v| v.rate.num > 0 && !s.0.info.is_still()));
                let (rate, w, h) = v.map_or((p.default_rate, p.default_w, p.default_h), |v| (v.rate, (v.width.max(16) & !1).min(16384), (v.height.max(16) & !1).min(16384)));
                let name = match a.str("name") {
                    Some(n) if !n.trim().is_empty() => n.trim().to_string(),
                    _ => "Rough cut".into(),
                };
                let id = ed::new_sequence(p, &name, usual_rate(rate), w, h, 1, 1)?;
                p.active_sequence = id;
                id
            }
        };
        let mut out = vec![];
        for (m, r, text) in &spans {
            let x = ed::place(p, sid, &spec(m, *r), ed::PlaceMode::Append, Time::ZERO, None, None, None)?;
            let s = p.seq(sid).context("timeline")?;
            let mut o = json!({"media": mid(m.id), "source": [secs(r.0), secs(r.1)], "start": time_json(s, x.start), "end": time_json(s, x.end), "clips": x.video.iter().chain(&x.audio).map(|i| cid(*i)).collect::<Vec<_>>()});
            if !text.is_empty() {
                o["line"] = json!(text)
            }
            out.push(o)
        }
        Ok((sid, out))
    })?;
    let mut o = with(info, json!({"timeline": format!("timeline:{sid}"), "count": out.len(), "parts": out}));
    if !missing.is_empty() {
        o["not_found"] = json!(missing);
        o["warnings"] = json!([format!("{} lines of the script are not said in any transcript", missing.len())])
    }
    Ok(o.into())
}
/// A rate that a timeline can have: footage of a variable rate is close to one of them.
fn usual_rate(r: FrameRate) -> FrameRate {
    const USUAL: [(i32, i32); 10] =
        [(24000, 1001), (24, 1), (25, 1), (30000, 1001), (30, 1), (48, 1), (50, 1), (60000, 1001), (60, 1), (120, 1)];
    let f = r.fps();
    USUAL.iter().map(|(n, d)| FrameRate::new(*n, *d)).min_by(|a, b| (a.fps() - f).abs().total_cmp(&(b.fps() - f).abs())).unwrap_or(r)
}
