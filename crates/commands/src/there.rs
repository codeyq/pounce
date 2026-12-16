//! What is asked for and is not there (Z6): refused with what was asked and what there is, never answered with something else. The end of a range is
//! brought to the end of what it is a part of, and told under `clamped`.
use crate::args::{SELECTORS, tc};
use crate::{App, Args, ToolDef, empties, value};
use pn_base::*;
use pn_model::*;
use serde_json::Value;

/// What is written as it is given, and arguments whose empty value means something: no undo name, no LUT, the main bin, no mark, no folder of its own.
/// Every other text names or finds something, and an empty one names nothing: it is refused, never read as everything.
pub const MAY_BE_EMPTY: &[(&str, &[&str])] = &[
    ("*", &["label"]),
    // ("": the prompter is cleared)
    ("audio_record", &["text"]),
    // (a recipe whose brief was left out hands on an empty one)
    ("assemble", &["brief"]),
    // ("": the folder of Pounce again)
    ("cache", &["folder"]),
    ("color_manage", &["lut", "look", "config", "looks"]),
    ("compound", &["name"]),
    ("grade", &["lut", "look", "album", "name"]),
    ("grade_group", &["name"]),
    ("grade_node", &["label", "name"]),
    ("grade_version", &["name"]),
    ("interchange", &["name"]),
    ("library", &["folder"]),
    ("lut", &["lut"]),
    ("macro", &["note"]),
    ("marker", &["name", "note"]),
    ("media_ingest", &["name"]),
    ("media_set", &["bin", "parent", "lut", "look", "query", "in", "out", "sound_in", "sound_out"]),
    ("media_import", &["bin"]),
    ("place", &["fill"]),
    ("project", &["name"]),
    // ("": what a kind has when no preset is its own)
    ("project_template", &["name"]),
    ("render", &["from", "to", "name"]),
    ("render_preset", &["icon", "note"]),
    ("snapshot", &["note"]),
    ("still", &["name", "album"]),
    ("subtitle", &["text", "with", "find", "language"]),
    // (op=set: the words are taken out of the transcript)
    ("transcript", &["text"]),
    ("timeline", &["name", "in", "out", "sound_in", "sound_out"]),
    ("title", &["text", "with", "find"]),
    ("track", &["name"]),
    ("ui_control", &["value", "path", "gesture"]),
    ("variables", &["value"]),
];
pub fn may_be_empty(tool: &str, arg: &str) -> bool {
    MAY_BE_EMPTY.iter().any(|(t, l)| (*t == "*" || *t == tool) && l.contains(&arg))
}
/// Before a command runs, whatever its operation reads: the lists name something, the timeline is there.
pub(crate) fn admit(app: &App, t: &ToolDef, a: &Args, actor: &str) -> Result<()> {
    // a list that came out empty is not everything, nor what is selected; whoever calls
    if let Some(k) = a.map().iter().find(|(k, v)| v.as_array().is_some_and(Vec::is_empty) && !empties::means_something(t.name, a.op(), k)).map(|x| x.0) {
        let how = if k == "clips" && actor != "person" { selectors() } else { String::new() };
        bail!("{}: '{k}' is an empty list and names nothing; leave it out for what is meant without it, or name what is meant{how}", t.name)
    }
    // (what is typed in the window may not be finished)
    if actor != "person" {
        let empty = |v: &Value| match v {
            Value::String(s) => crate::args::blank(s),
            Value::Array(l) => l.iter().any(|x| x.as_str().is_some_and(crate::args::blank)),
            _ => false,
        };
        if let Some(k) = a.map().iter().find(|(k, v)| empty(v) && !may_be_empty(t.name, k)).map(|x| x.0) {
            let how = if k == "clips" || k == "clip" { selectors() } else { String::new() };
            bail!("{}: '{k}' is empty and names nothing; leave it out for what is meant without it, or say what is meant{how}", t.name)
        }
    }
    // also where the operation has no use for it
    if a.get("timeline").is_some() && !(t.name == "timeline" && a.op() == "create") {
        app.seq_id(a)?;
    }
    Ok(())
}
fn selectors() -> String {
    format!(". Use ids like \"clip:12\" or selectors: {}", SELECTORS.join(", "))
}
/// "the 3 clips of 'Cut': clip:12 Interview, …"
fn clips_of(seq: &Sequence) -> String {
    let all: Vec<&ClipRef> = seq.tracks().flat_map(|t| &t.clips).collect();
    let some = all.iter().take(6).map(|c| format!("clip:{} {}", c.id, c.name)).collect::<Vec<_>>().join(", ");
    match all.len() {
        0 => format!("the clips of '{}', it has none", seq.name),
        n => format!("the {n} clips of '{}' ({some}{})", seq.name, if n > 6 { " and more" } else { "" }),
    }
}
/// A selector that fits no clip; None: nothing was asked for at all.
pub(crate) fn no_match(k: &str, asked: Option<&str>, seq: &Sequence) -> AnyError {
    let why = match asked {
        Some(x) => format!("'{x}' fits none of {}", clips_of(seq)),
        None => "none were given".into(),
    };
    anyhow!("'{k}' matched no clips: {why}{}", selectors())
}
/// The effects of a timeline, for an id that is none of them.
pub(crate) fn no_fx(seq: &Sequence, id: Id) -> AnyError {
    let clips = seq.tracks().flat_map(|t| t.clips.iter().flat_map(|c| c.fx.iter().chain(&c.afx)).chain(&t.afx)).chain(seq.picture_fx());
    let all: Vec<String> = clips.chain(&seq.master_fx).map(|e| format!("fx:{} {}", e.id, e.kind)).collect();
    let some = all.iter().take(8).cloned().collect::<Vec<_>>().join(", ");
    anyhow!(
        "no fx:{id} in '{}'. Effects: {}",
        seq.name,
        if all.is_empty() {
            "none".into()
        } else if all.len() > 8 {
            format!("{some} and more")
        } else {
            some
        }
    )
}
/// The stills of a project, for an id that is none of them.
pub(crate) fn no_still(p: &Project, id: Id) -> AnyError {
    let all = p.stills.iter().take(8).map(|s| format!("still:{} {}", s.id, s.name)).collect::<Vec<_>>().join(", ");
    anyhow!("no such still: still:{id}. Stills: {}", if all.is_empty() { "none" } else { &all })
}
/// The nodes of a grade, for an id that is none of them.
pub(crate) fn no_node(g: &Grade, id: Id) -> AnyError {
    anyhow!("no such node: {id}; nodes: {}", g.nodes.iter().map(|n| n.id.to_string()).collect::<Vec<_>>().join(", "))
}
/// A node by its id, else by its place (1 is the first), as node:<clip>/<node> names it.
pub(crate) fn node(g: &mut Grade, id: Id) -> Result<&mut Node> {
    let place = || (id as usize).checked_sub(1).filter(|i| *i < g.nodes.len());
    match g.nodes.iter().position(|n| n.id == id).or_else(place) {
        Some(i) => Ok(&mut g.nodes[i]),
        None => Err(no_node(g, id)),
    }
}
/// Media items of the project, all of them.
pub(crate) fn media(p: &Project, ids: &[Id]) -> Result<()> {
    match ids.iter().find(|i| !p.media.contains_key(i)) {
        Some(i) => bail!("no media:{i}; media_get lists the media of the project: there are {}", p.media.len()),
        None => Ok(()),
    }
}
/// Jobs of the queue, all of them (0 is the draft).
pub(crate) fn jobs(p: &Project, ids: &[Id]) -> Result<()> {
    let all = || p.queue.iter().map(|j| format!("job:{}", j.id)).collect::<Vec<_>>().join(", ");
    match ids.iter().find(|i| **i != 0 && !p.queue.iter().any(|j| j.id == **i)) {
        Some(i) => bail!("no job:{i}. Jobs: {}", if p.queue.is_empty() { "none".into() } else { all() }),
        None => Ok(()),
    }
}
/// The keys of a parameter, for a time that has none.
pub(crate) fn no_key(param: &str, at: Time, keys: &[Keyframe], c: Option<(&Sequence, &Clip)>) -> AnyError {
    // as times of the timeline where it is a clip's, as they were asked for
    let show = |t: Time| match c {
        Some((s, c)) => tc(s, t - c.local_time(c.start) + c.start),
        None => format!("{:.3} s", t.secs()),
    };
    let all = keys.iter().take(8).map(|k| show(k.t)).collect::<Vec<_>>().join(", ");
    anyhow!("no keyframe of {param} at {}. Keyframes: {}", show(at), if all.is_empty() { "none" } else { &all })
}
/// A time that shows something: the end means the last frame, what lies behind it is a mistake.
pub(crate) fn inside(seq: &Sequence, t: Time) -> Result<Time> {
    let end = seq.duration();
    ensure!(t <= end, "{} is beyond the end of '{}' ({})", tc(seq, t), seq.name, tc(seq, end));
    Ok(if t == end { (end - seq.rate.frame_dur()).max(Time::ZERO) } else { t })
}
/// The same of a clip.
pub(crate) fn within(seq: &Sequence, c: &Clip, t: Time) -> Result<Time> {
    ensure!(
        t >= c.start && t <= c.end(),
        "{} is not inside clip:{} {} ({} to {})",
        tc(seq, t),
        c.id,
        c.name,
        tc(seq, c.start),
        tc(seq, c.end())
    );
    Ok(if t == c.end() { (t - seq.rate.frame_dur()).max(c.start) } else { t })
}
/// A time of a media item that shows something; `asked`: as it was written.
pub(crate) fn of_media(m: &MediaItem, asked: &Value, t: Time) -> Result<Time> {
    let d = m.info.duration;
    ensure!(t.0 >= 0 && t <= d, "{} is outside of media:{} {}, which has {:.3} seconds", plain(asked), m.id, m.name, d.secs());
    let rate = m.info.video.first().map(|v| v.rate).unwrap_or_default();
    Ok(if t == d { (d - rate.frame_dur()).max(Time::ZERO) } else { t })
}
fn plain(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_string)
}
/// `t`, or the last time that is possible, told under `clamped`.
fn at_most(k: &str, t: Time, range: (Time, Time)) -> Time {
    if t > range.1 { value::brought(k, t, range.1, range) } else { t }
}
/// `from` and `to` of a part of something that lies at `range` of its time: `from` is before its end, `to` behind `from`; an end behind the end is the
/// end. `show` writes a time, `what` is what has it.
fn part(
    from: Option<Time>,
    to: Option<Time>,
    range: (Time, Time),
    what: &str,
    show: &dyn Fn(Time) -> String,
) -> Result<(Option<Time>, Option<Time>)> {
    let (a, b) = range;
    if b <= a {
        return Ok((from, to));
    }
    let here = || format!("{what} ({} to {})", show(a), show(b));
    if let Some(f) = from {
        ensure!(f < b, "'from' {} is not before the end of {}", show(f), here());
    }
    if let Some(t) = to {
        ensure!(t > a, "'to' {} is not behind the beginning of {}", show(t), here());
        let f = from.unwrap_or(a);
        ensure!(t > f, "'to' must be after 'from': the range is empty, {} to {} of {}", show(f), show(t), here());
    }
    let from = from.map(|f| if f < a { value::brought("from", f, a, range) } else { f });
    Ok((from, to.map(|t| at_most("to", t, range))))
}
/// `from` and `to` as a part of the timeline that is read, measured, rendered or taken away. An empty text is no time.
pub(crate) fn range(app: &App, a: &Args, seq: &Sequence) -> Result<(Option<Time>, Option<Time>)> {
    let get = |k: &str| if a.str(k) == Some("") { Ok(None) } else { a.time(k, app, seq) };
    part(get("from")?, get("to")?, (Time::ZERO, seq.duration()), &format!("'{}'", seq.name), &|t| tc(seq, t))
}
/// The same as a part of a stretch of the timeline that has a name.
pub(crate) fn range_in(app: &App, a: &Args, seq: &Sequence, range: (Time, Time), what: &str) -> Result<(Option<Time>, Option<Time>)> {
    part(a.time("from", app, seq)?, a.time("to", app, seq)?, range, what, &|t| tc(seq, t))
}
/// The same as a part of a clip.
pub(crate) fn range_of_clip(app: &App, a: &Args, seq: &Sequence, c: &Clip) -> Result<(Option<Time>, Option<Time>)> {
    part(a.time("from", app, seq)?, a.time("to", app, seq)?, (c.start, c.end()), &format!("clip:{} {}", c.id, c.name), &|t| tc(seq, t))
}
/// The same as a part of a media item, in its own time.
pub(crate) fn range_of_media(a: &Args, m: &MediaItem, rate: FrameRate) -> Result<(Option<Time>, Option<Time>)> {
    let (from, to) = (a.dur("from", rate)?, a.dur("to", rate)?);
    for (k, t) in [("from", from), ("to", to)] {
        ensure!(
            t.is_none_or(|t| t.0 >= 0),
            "'{k}': {} is before the beginning of media:{} {}",
            plain(a.get(k).unwrap_or(&Value::Null)),
            m.id,
            m.name
        );
    }
    part(from, to, (Time::ZERO, m.info.duration), &format!("media:{} {}", m.id, m.name), &|t| {
        format!("{} s", (t.secs() * 1e3).round() / 1e3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Ctx, tools};
    use serde_json::json;
    /// W2 of gate V-6, run 5: every text that names or finds something, of every tool, with nothing in it, alone and in a list. A new argument that may
    /// be empty has to say so in `MAY_BE_EMPTY`.
    #[test]
    fn an_empty_name_names_nothing() {
        crate::doors::with_all(); // what this version holds back is tested as if it were there
        let app = App::new(pn_engine::Engine::new());
        let rev = app.engine.doc.revision();
        let (mut n, mut free, mut bad) = (0, std::collections::BTreeSet::new(), vec![]);
        for t in tools::all() {
            let s = t.input_schema();
            for (k, p) in s["properties"].as_object().unwrap() {
                let text = |p: &Value| p["type"] == "string" && p["enum"].is_null();
                let list = p["type"] == "array" && text(&p["items"]);
                if k == "op" || !(text(p) || list) {
                    continue;
                }
                if may_be_empty(t.name, k) {
                    free.insert((t.name, k.clone()));
                    continue;
                }
                // an operation that uses it, and what the schema wants besides
                let op = crate::uses::takers(t.name, k).first().map(|o| o.to_string()).or(t.ops.first().map(|o| o.to_string()));
                for b in ["", " ", "\t\n", "\u{200b}", "\u{3000}", "\u{a0}\u{feff}"] {
                    for v in if list { vec![json!([b]), json!(["x", b])] } else { vec![json!(b)] } {
                        n += 1;
                        let mut a = json!({k: v});
                        if let Some(o) = &op {
                            a["op"] = json!(o)
                        }
                        for r in s["required"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|r| r != k && *r != "op") {
                            a[r] = if s["properties"][r]["enum"].is_array() { s["properties"][r]["enum"][0].clone() } else if s["properties"][r]["type"] == "object" { json!({}) } else if s["properties"][r]["type"] == "array" { json!(["x"]) } else { json!("x") }
                        }
                        for actor in ["agent:t", "cli"] {
                            match app.call(&Ctx { actor, ..Ctx::none() }, t.name, a.clone()) {
                                Ok(_) => bad.push(format!("{} {a} is taken", t.name)),
                                Err(e) => {
                                    let e = format!("{e:#}");
                                    // (what the schema itself refuses is refused)
                                    if !e.contains(&format!("'{k}'")) && !e.contains(&format!("{k}:")) && !e.contains(&format!("{k}[")) {
                                        bad.push(format!("{} {a}: {e}", t.name))
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(app.engine.doc.revision(), rev);
        assert!(bad.is_empty() && n > 800, "{n}; {} of {:#?}", bad.len(), &bad[..bad.len().min(30)]);
        for (t, l) in MAY_BE_EMPTY.iter().filter(|x| x.0 != "*") {
            let s = crate::find(t).unwrap_or_else(|| panic!("no tool {t}")).input_schema();
            assert!(l.iter().all(|k| s["properties"][k].is_object()), "{t}: {l:?}");
        }
        free.retain(|x| x.1 != "label");
        assert!(free.len() < 62, "{} {free:?}", free.len());
    }
}
