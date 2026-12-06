//! Markers of a timeline and of its clips.
use super::edit::{label_of, merge_key};
use super::*;
use pn_model::edit as ed;

pub(super) const OPS: &[&str] = &["add", "set", "remove", "list", "next", "prev", "chapters", "annotate"];
pub(super) const DESC: &str = "Markers of the timeline and of clips (those stay on their content). op=add(at, clip?: on that clip, name?, note?, color?, dur?, keywords?, role?, title?, thumbnail?, shapes?) ; annotate(id, shapes: [{kind: arrow|line|ellipse|rectangle|stroke, points: [[x, y], ...] parts of the frame 0 to 1 (two; a stroke has more), color?: \"#rrggbb\", width?: pixels of 1080 lines (6)}], keep?: after those that are there) draws on the picture of the marker, [] takes it away; seen in the viewer at its time, and in files with burn_annotations ; set(id, at?, name?, note?, color?, dur?, keywords?, enabled?, role?, title?, thumbnail?) ; role=chapter: a chapter of the film begins there (none: no longer), with a title (default: the name) and the time of the picture that stands for it (default: its first one) ; role=cue: a line to be spoken again (ADR) over its range, its name the number of the cue, its note the line, character who speaks it (audio_record op=cues lists them with their takes, start(marker) records one) ; chapters(from?, to?, min?): the chapters of a range (default: in to out, or everything) as a movie with chapters=true has them, what is wrong with them (shorter than min, default 10 s; without a title; picture in another chapter; first one behind the beginning; fewer than three) and text, the lines for a description ; without a chapter the markers with a name are the chapters ; remove(id) ; list(clip?, text?, color?, from?, to?) ; next, prev(at?, color?, text?): the marker before or behind a time (default the playhead), which goes there. All times are those of the timeline. A disabled marker is an outline: nothing snaps to it, nobody goes to it and it is not exported.";
pub(super) fn schema() -> Value {
    obj(json!({"id": st("marker id"), "clip": st("op=add: the clip it belongs to (list: only those of this clip)."), "at": time_s(), "name": st("Name."), "note": st("Note."), "color": st("Label color."), "dur": dur_s("Length."), "keywords": strs("Keywords."), "text": st("Words in name, note or keywords."), "enabled": boolean("false hides it."), "shapes": objs("What is drawn: {kind, points, color, width}."), "keep": boolean("annotate: after what is drawn already."), "role": en(&["chapter", "cue", "none"], "What it is for."), "title": st("Of the chapter."), "character": st("Of a cue: who speaks it."), "thumbnail": time_s(), "from": time_s(), "to": time_s(), "min": dur_s("Shortest chapter."), "merge": boolean("Key repeats: joins the same edit of the last second in one undo step."), "timeline": tl_s()}))
}
fn told(s: &Sequence, m: &ed::MarkerAt) -> Value {
    let k = m.marker;
    let mut v = json!({"id": k.id, "at": time_json(s, m.t), "name": k.name, "note": k.note, "color": k.color, "enabled": !k.off});
    if k.dur.0 > 0 {
        v["dur"] = json!(s.rate.to_frame_round(k.dur))
    }
    if !k.keywords.is_empty() {
        v["keywords"] = json!(k.keywords)
    }
    if !k.shapes.is_empty() {
        v["shapes"] = json!(k.shapes)
    }
    if k.chapter.is_some() {
        v["chapter"] = json!({"title": k.title(), "thumbnail": time_json(s, k.thumb())})
    }
    if let Some(c) = &k.cue {
        v["cue"] = json!({"character": c.character})
    }
    if let Some(c) = m.clip {
        v["clip"] = json!(cid(c.id));
        if !m.seen() {
            v["trimmed_away"] = json!(true)
        }
    }
    v
}
/// What is drawn, as it can be.
fn shapes(a: &Args) -> Result<Option<Vec<Drawing>>> {
    super::review::shapes(a)
}
/// Words of a list, or of one text between commas.
fn keywords(a: &Args) -> Option<Vec<String>> {
    a.get("keywords")?;
    let words = a.strings("keywords");
    Some(ed::keywords_of(words.iter().flat_map(|w| w.split([',', '，']))))
}
/// What is asked of a marker as a chapter, beginning with what it is.
fn chapter(app: &App, a: &Args, seq: &Sequence, m: &mut Marker, of_clip: bool) -> Result<()> {
    match a.str("role") {
        Some("none") => (m.chapter, m.cue) = (None, None),
        Some("cue") => {
            ensure!(!of_clip, "a cue is a marker of the timeline, not of a clip: its time is that of the timeline");
            (m.chapter, m.cue) = (None, Some(m.cue.take().unwrap_or_default()))
        }
        // a marker that is moved takes its picture with it
        Some(_) => (m.chapter, m.cue) = (Some(m.chapter.take().unwrap_or_default()), None),
        None => {}
    }
    if let Some(who) = a.str("character") {
        m.cue.as_mut().context("character is of a cue, and this marker is none: role=cue makes it one")?.character = who.trim().into();
    }
    let (title, thumb) = (a.str("title"), a.time("thumbnail", app, seq)?);
    if title.is_none() && thumb.is_none() {
        return Ok(());
    }
    let t = m.t;
    let c = m.chapter.as_mut().context("title and thumbnail are those of a chapter, and this marker is none: role=chapter makes it one")?;
    if let Some(x) = title {
        c.title = x.trim().into()
    }
    if let Some(x) = thumb {
        ensure!(x <= seq.duration().max(t), "the picture of a chapter is one of the timeline, which ends at {}", tc(seq, seq.duration()));
        c.thumb = x - t
    }
    Ok(())
}
fn secs(t: Time) -> f64 {
    (t.secs() * 1000.0).round() / 1000.0
}
/// The chapters of a range and what is wrong with them.
fn chapters(app: &App, a: &Args, seq: &Sequence) -> Result<Value> {
    let (from, to) = crate::there::range(app, a, seq)?;
    let from = from.or(seq.mark_in).unwrap_or_default();
    let to = to.or(seq.mark_out).unwrap_or(seq.duration());
    ensure!(to > from, "the range is empty, {} to {}", tc(seq, from), tc(seq, to));
    let min = a.dur("min", seq.rate)?.unwrap_or(ed::CHAPTER_MIN);
    let list = ed::chapters(seq, from, to);
    let faults: Vec<Value> = ed::chapter_faults(&list, from, min).into_iter().map(|(f, id)| fault(seq, &list, f, id, min)).collect();
    let shown: Vec<Value> = list
        .iter()
        .map(|c| json!({"marker": format!("marker:{}", c.marker), "title": c.title, "at": time_json(seq, c.t), "start": secs(c.t - from), "length": secs(c.end - c.t), "thumbnail": time_json(seq, c.thumb)}))
        .collect();
    Ok(json!({"chapters": shown, "from": time_json(seq, from), "to": time_json(seq, to), "ok": faults.is_empty(), "faults": faults, "text": ed::chapter_text(&list, from)}))
}
fn fault(seq: &Sequence, list: &[ed::ChapterAt], f: ed::ChapterFault, id: Option<Id>, min: Time) -> Value {
    let c = list.iter().find(|c| Some(c.marker) == id);
    let who = c.map(|c| format!("the chapter '{}' at {}", c.title, tc(seq, c.t))).unwrap_or_default();
    let (kind, why) = match f {
        ed::ChapterFault::Close => ("close", format!("{who} is {} s long: at least {} s are asked for", secs(c.map_or(Time::ZERO, |c| c.end - c.t)), secs(min))),
        ed::ChapterFault::Untitled => ("untitled", format!("{who} has no title and no name: it is left out of files and texts")),
        ed::ChapterFault::Thumbnail => ("thumbnail", format!("the picture of {who} lies in another chapter")),
        ed::ChapterFault::Start => ("start", "the first chapter begins behind the beginning: video sites want one at 0:00".into()),
        ed::ChapterFault::Few => ("few", "there are fewer than three chapters: video sites want three".into()),
    };
    let mut v = json!({"kind": kind, "why": why});
    if let Some(i) = id {
        v["marker"] = json!(format!("marker:{i}"))
    }
    v
}
pub(super) fn run(app: &App, _c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    if a.op() == "chapters" {
        return Ok(chapters(app, a, &seq)?.into());
    }
    let color = a.str("color").map(label_of).transpose()?;
    let text = a.str("text").map(str::to_lowercase);
    let pass = |m: &ed::MarkerAt| {
        let k = m.marker;
        let has = |t: &String| k.name.to_lowercase().contains(t) || k.note.to_lowercase().contains(t) || k.keywords.iter().any(|w| w.to_lowercase().contains(t));
        color.is_none_or(|c| k.color == c) && text.as_ref().is_none_or(has)
    };
    let clip = match a.get("clip") {
        Some(_) => Some(a.clip("clip", app, &seq)?),
        None => None,
    };
    match a.op() {
        "list" => {
            let all = ed::markers(&seq);
            let (from, to) = crate::there::range(app, a, &seq)?;
            let v: Vec<Value> = all.iter().filter(|m| from.is_none_or(|t| m.t >= t) && to.is_none_or(|t| m.t < t)).filter(|m| clip.is_none_or(|c| m.clip.is_some_and(|x| x.id == c)) && pass(m)).map(|m| told(&seq, m)).collect();
            return Ok(json!({"markers": v}).into());
        }
        op @ ("next" | "prev") => {
            let t = a.time("at", app, &seq)?.unwrap_or(app.playhead(&seq));
            let Some(m) = ed::next_marker(&seq, t, op == "next", pass) else { bail!("no marker {} {}", if op == "next" { "behind" } else { "before" }, tc(&seq, t)) };
            app.engine.playback.seek(m.t, false);
            return Ok(told(&seq, &m).into());
        }
        _ => {}
    }
    let at = a.time("at", app, &seq)?;
    let key = merge_key(a, &format!("marker:{}:{}", a.op(), a.str("id").unwrap_or("")));
    let (r, info) = app.mutate_key(a, "Markers", &key, |p| {
        Ok(match a.op() {
            "add" => {
                let mut m = Marker {
                    id: 0,
                    t: at.unwrap_or(app.playhead(&seq)),
                    dur: a.dur("dur", seq.rate)?.unwrap_or_default(),
                    name: a.str("name").unwrap_or("").into(),
                    note: a.str("note").unwrap_or("").into(),
                    color: color.unwrap_or(LabelColor::Blue),
                    off: a.bool("enabled") == Some(false),
                    keywords: keywords(a).unwrap_or_default(),
                    shapes: shapes(a)?.unwrap_or_default(),
                    chapter: None,
                    cue: None,
                    comment: String::new(),
                    others: None,
                };
                chapter(app, a, &seq, &mut m, clip.is_some())?;
                let id = match clip {
                    Some(c) => ed::add_clip_marker(p, seq.id, c, m)?,
                    None => ed::add_marker(p, seq.id, m)?,
                };
                json!({"id": id})
            }
            "annotate" => {
                let id = a.id("id")?;
                let x = ed::marker(&seq, id).with_context(|| format!("no marker:{id}"))?;
                let mut m = Marker { t: x.t, ..x.marker.clone() };
                let new = shapes(a)?.context("shapes is required: [{\"kind\": \"arrow\", \"points\": [[0.1, 0.1], [0.5, 0.5]]}], or [] for none")?;
                if a.bool("keep") == Some(true) { m.shapes.extend(new) } else { m.shapes = new }
                let most = pn_model::drawn::MAX_SHAPES;
                ensure!(m.shapes.len() <= most, "a marker has at most {most} shapes, not {}", m.shapes.len());
                let n = m.shapes.len();
                ed::update_marker(p, seq.id, m)?;
                json!({"shapes": n})
            }
            "set" => {
                let id = a.id("id")?;
                let x = ed::marker(&seq, id).with_context(|| format!("no marker:{id}. Markers: {}", ed::markers(&seq).iter().take(12).map(|m| format!("marker:{} '{}'", m.marker.id, m.marker.name)).collect::<Vec<_>>().join(", ")))?;
                let mut m = Marker { t: at.unwrap_or(x.t), ..x.marker.clone() };
                if let Some(s) = a.str("name") {
                    m.name = s.into()
                }
                if let Some(s) = a.str("note") {
                    m.note = s.into()
                }
                if let Some(c) = color {
                    m.color = c
                }
                if let Some(d) = a.dur("dur", seq.rate)? {
                    m.dur = d
                }
                if let Some(k) = keywords(a) {
                    m.keywords = k
                }
                if let Some(on) = a.bool("enabled") {
                    m.off = !on
                }
                chapter(app, a, &seq, &mut m, x.clip.is_some())?;
                ed::update_marker(p, seq.id, m)?;
                Value::Null
            }
            _ => {
                ed::remove_marker(p, seq.id, a.id("id")?)?;
                Value::Null
            }
        })
    })?;
    Ok(with(info, r).into())
}
