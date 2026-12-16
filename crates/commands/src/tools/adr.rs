//! ADR (aud-adr): a cue is a marker of the timeline (`marker role=cue`): its range, its name the number, its note the line, who speaks it. Here cues are
//! listed with their takes and how these were rated, made of subtitles, and recorded (`audio_record op=start marker`).
use super::*;
use pn_engine::takes;
use pn_model::edit as ed;

/// The marker of a cue, by its id.
pub(super) fn cue<'a>(seq: &'a Sequence, id: Id) -> Result<&'a Marker> {
    let m = seq.markers.iter().find(|m| m.id == id).with_context(|| format!("no marker:{id} on {}", seq.name))?;
    ensure!(m.cue.is_some(), "marker:{id} '{}' is no cue; marker(op=set, id, role=cue) makes it one", m.name);
    Ok(m)
}
/// Takes of a cue: those that were recorded for it, wherever the cut has moved it since, and others that were recorded over its range. Their media, number,
/// rating, and whether a clip of the timeline plays it there.
fn takes_of(p: &Project, seq: &Sequence, cue: &Marker) -> Vec<Value> {
    let (a, b) = (cue.t, cue.t + cue.dur);
    let num = |m: &MediaItem, k: &str| m.info.meta.get(k).and_then(|v| v.parse::<i64>().ok());
    let mut v: Vec<(i64, Value)> = p
        .media
        .values()
        .filter_map(|m| {
            // (of a copy of the timeline, the takes of the cues that it was copied with)
            let here = num(m, takes::SEQ) == Some(seq.id as i64);
            let len = m.info.audio.first().map_or(m.info.duration, |x| x.duration);
            match takes::cue_of(seq, m) {
                Some((c, _)) => (c.id == cue.id).then_some(())?,
                None if !here => return None,
                None => {
                    let t0 = takes::began(Some(seq), m)?;
                    (t0 < b && t0 + len > a).then_some(())?
                }
            }
            let used = seq.audio.iter().flat_map(|t| &t.clips).any(|c| c.media == m.id && c.start < b && c.end() > a);
            let n = num(m, takes::NUMBER).unwrap_or(0);
            Some((n, json!({"media": mid(m.id), "take": n, "name": m.name, "rating": m.rating, "used": used})))
        })
        .collect();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}
/// The cues of a timeline in their order, of one character or of all.
pub(super) fn cues(app: &App, a: &Args, seq: &Sequence) -> Result<Out> {
    let p = app.project();
    let who = a.str("character").map(str::trim);
    let mut all: Vec<&Marker> =
        seq.markers.iter().filter(|m| m.cue.as_ref().is_some_and(|c| who.is_none_or(|w| c.character == w))).collect();
    all.sort_by_key(|m| (m.t, m.id));
    let list: Vec<Value> = all
        .iter()
        .map(|m| {
            let takes = takes_of(&p, seq, m);
            let done = takes.iter().any(|t| t["used"] == true);
            json!({"cue": format!("marker:{}", m.id), "number": m.name, "character": m.cue.as_ref().map_or("", |c| &c.character), "line": m.note, "from": time_json(seq, m.t), "to": time_json(seq, m.t + m.dur), "takes": takes, "done": done})
        })
        .collect();
    let mut characters: Vec<&str> =
        seq.markers.iter().filter_map(|m| m.cue.as_ref()).map(|c| c.character.as_str()).filter(|c| !c.is_empty()).collect();
    characters.sort();
    characters.dedup();
    Ok(json!({"cues": list, "characters": characters}).into())
}
/// Who speaks a subtitle that begins with a name in capitals and a colon ("ANNA: Where were you?", "安娜：你去哪儿了？"), and what is said.
fn spoken(text: &str) -> (String, String) {
    let t = text.trim();
    if let Some((who, rest)) = t.split_once([':', '：']) {
        let who = who.trim().trim_start_matches(['-', '–', '—']).trim();
        let letters = || who.chars().filter(|c| c.is_alphabetic());
        if letters().next().is_some() && letters().all(|c| !c.is_lowercase()) && who.chars().count() <= 24 {
            return (who.into(), rest.trim().into());
        }
    }
    (String::new(), t.into())
}
/// A cue of every subtitle of a track, numbered on from the last cue; one that is there already at the same place with the same words is not made twice.
pub(super) fn from_subtitles(app: &App, a: &Args, seq: &Sequence) -> Result<Out> {
    let id = a.track("track", seq)?.context("track is required: a track of subtitles (S1)")?;
    let t = seq.subs.iter().find(|t| t.id == id).with_context(|| {
        format!(
            "{} is no track of subtitles; tracks of subtitles: {}",
            seq.track_label(id),
            seq.subs.iter().map(|t| seq.track_label(t.id)).collect::<Vec<_>>().join(", ")
        )
    })?;
    let sc = schemas::title();
    let lines: Vec<(Time, Time, String, String)> = t
        .clips
        .iter()
        .filter(|c| c.enabled)
        .map(|c| {
            let (who, line) = spoken(c.gen_params.text(sc.defs[schemas::tt::TEXT].id));
            (c.start, c.dur, who, line)
        })
        .filter(|x| !x.3.is_empty())
        .collect();
    ensure!(!lines.is_empty(), "{} has no subtitle with words", seq.track_label(id));
    let there = |at: Time, line: &str| seq.markers.iter().any(|m| m.cue.is_some() && m.t == at && m.note == line);
    let last = seq.markers.iter().filter(|m| m.cue.is_some()).filter_map(|m| m.name.trim().parse::<u32>().ok()).max().unwrap_or(0);
    let (made, info) = app.mutate(a, "Cues from subtitles", |p| {
        let mut made = vec![];
        for (k, (at, dur, who, line)) in lines.iter().filter(|x| !there(x.0, &x.3)).enumerate() {
            let m = Marker {
                t: *at,
                dur: *dur,
                name: (last + 1 + k as u32).to_string(),
                note: line.clone(),
                color: LabelColor::Yellow,
                cue: Some(Box::new(Cue { character: who.clone(), of: 0 })),
                ..Default::default()
            };
            made.push(format!("marker:{}", ed::add_marker(p, seq.id, m)?));
        }
        Ok(made)
    })?;
    let left = lines.len() - made.len();
    let mut o = with(info, json!({"cues": made}));
    if left > 0 {
        o["there_already"] = json!(left)
    }
    Ok(o.into())
}
