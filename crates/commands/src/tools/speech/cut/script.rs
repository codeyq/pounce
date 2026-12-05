//! A screenplay cut from its takes (txt-script-align): the lines of a Fountain, Final Draft or text file are looked for in the transcripts, and
//! a new timeline has each line in the order of the script, said by the take that fits it best, on V1 and A1; the other takes of it lie at the
//! same time on the tracks above, which are switched off ("Alternates 1", 2, ...): switched on, or moved down, one is seen and heard instead.
use super::*;
use pn_interchange::screenplay::{self, Kind};
use pn_speech::takes;

/// Alternates kept of one line, the best first.
const MOST: usize = 8;

pub(super) fn align(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p = app.project();
    let handle = handles(a, 0.1)?;
    let (bytes, name) = match (a.str("script"), a.str("text")) {
        (Some(f), None) => {
            let path = abs_path(f);
            (pn_base::bounded::read(&path, 20 << 20).with_context(|| path.display().to_string())?, path.display().to_string())
        }
        (None, Some(t)) => (t.as_bytes().to_vec(), String::new()),
        (Some(_), Some(_)) => bail!("script (a file) or text, not both"),
        (None, None) => bail!("script is required: a Fountain (.fountain), Final Draft (.fdx) or text file; or the script itself as text"),
    };
    let kind = match a.str("format") {
        Some(f) => Kind::parse(f).with_context(|| format!("format: {f} is none of {}", Kind::NAMES.join(", ")))?,
        None => Kind::of(&name, &String::from_utf8_lossy(&bytes[..bytes.len().min(4096)])),
    };
    let play = screenplay::read(&bytes, kind).with_context(|| if name.is_empty() { "the script".to_string() } else { name.clone() })?;
    ensure!(play.lines.len() <= 5000, "the script has {} lines that are said; 5000 at most", play.lines.len());
    let chosen: Vec<Id> = a.ids("ids", "media")?;
    let own = |m: &MediaItem, t: &Arc<Transcript>| match m.limit {
        Some([x, y]) => Arc::new(Transcript { words: t.words.iter().filter(|w| w.start >= x && w.end <= y).cloned().collect(), ..Transcript::clone(t) }),
        None => t.clone(),
    };
    let all: Vec<(Arc<MediaItem>, Arc<Transcript>)> = timeline::transcripts(&p).filter(|(m, _)| chosen.is_empty() || chosen.contains(&m.id)).map(|(m, t)| (m.clone(), own(m, t))).collect();
    for id in &chosen {
        ensure!(all.iter().any(|(m, _)| m.id == *id), "media:{id} has no transcript; make one with transcribe(op=create, ids=[\"media:{id}\"])");
    }
    ensure!(!all.is_empty(), "there are no transcripts; make them with transcribe(op=create)");
    (c.progress)(0.1, "looking for the lines");
    let texts: Vec<String> = play.lines.iter().map(|l| l.text.clone()).collect();
    let found = takes::reads(&texts, &all, &|| (c.cancelled)())?;
    let most = a.u32("alternates").map_or(MOST, |n| n as usize);
    ensure!(most <= 32, "alternates: at most 32 of a line, not {most}");
    let ranges: Vec<Vec<(usize, (Time, Time), f32)>> = found
        .iter()
        .map(|v| v.iter().take(most + 1).map(|r| Ok((r.take, within(&all[r.take].0, paper::span(&all[r.take].1, &r.words, handle))?, r.score))).collect::<Result<Vec<_>>>())
        .collect::<Result<_>>()?;
    ensure!(ranges.iter().any(|v| !v.is_empty()), "none of the {} lines is said in a transcript ({} looked at)", play.lines.len(), all.len());
    let title = a.str("name").map(str::trim).filter(|n| !n.is_empty()).map(str::to_string).unwrap_or_else(|| if play.title.is_empty() { "Script".into() } else { play.title.clone() });
    let ((sid, rows), info) = app.mutate(a, "Align script", |p| {
        let v = all.iter().find_map(|(m, _)| m.info.video.first().filter(|v| v.rate.num > 0 && !m.info.is_still()));
        let (rate, w, h) = v.map_or((p.default_rate, p.default_w, p.default_h), |v| (v.rate, (v.width.max(16) & !1).min(16384), (v.height.max(16) & !1).min(16384)));
        let sid = ed::new_sequence(p, &title, usual_rate(rate), w, h, 1, 1)?;
        p.active_sequence = sid;
        let mut at = Time::ZERO;
        let mut rows = vec![];
        let mut scene = String::new();
        // what lies on each pair of tracks: where it is taken up to
        let mut busy: Vec<Time> = vec![Time::ZERO];
        for (l, v) in play.lines.iter().zip(&ranges) {
            let mut row = json!({"line": l.number, "speaker": l.speaker, "scene": l.scene, "text": l.text});
            let Some(first) = v.first() else {
                row["found"] = json!(false);
                rows.push(row);
                continue;
            };
            if l.scene != scene && !l.scene.is_empty() {
                scene = l.scene.clone();
                let id = p.new_id();
                p.seq_mut(sid)?.markers.push(Marker { id, t: at, name: scene.clone(), ..Default::default() });
            }
            let x = put(p, sid, &mut busy, l, 0, (&all[first.0].0, first.1), at)?;
            let mut alts = vec![];
            for (take, r, score) in &v[1..] {
                // the first pair of alternate tracks with room
                let k = (1..).find(|k| busy.get(*k).is_none_or(|b| *b <= at)).unwrap_or(1);
                put(p, sid, &mut busy, l, k, (&all[*take].0, *r), at)?;
                alts.push(json!({"media": mid(all[*take].0.id), "source": [secs(r.0), secs(r.1)], "score": (score * 1000.0).round() / 1000.0, "track": k}));
            }
            let s = p.seq(sid).context("timeline")?;
            row["found"] = json!(true);
            row["media"] = json!(mid(all[first.0].0.id));
            row["source"] = json!([secs(first.1.0), secs(first.1.1)]);
            row["score"] = json!((first.2 * 1000.0).round() / 1000.0);
            row["start"] = time_json(s, x.start);
            row["alternates"] = json!(alts);
            at = x.end;
            rows.push(row);
        }
        // the alternates are there to be chosen, not seen or heard all at once
        let s = p.seq_mut(sid)?;
        for t in s.video.iter_mut().skip(1).chain(s.audio.iter_mut().skip(1)) {
            Arc::make_mut(t).muted = true;
        }
        Ok((sid, rows))
    })?;
    let missing: Vec<Value> = rows.iter().filter(|r| r["found"] == false).map(|r| r["line"].clone()).collect();
    let n = rows.len();
    let mut o = with(info, json!({"timeline": format!("timeline:{sid}"), "format": Kind::NAMES[kind as usize], "title": play.title, "scenes": play.scenes.len(), "lines": rows, "found": n - missing.len(), "of": n}));
    if !missing.is_empty() {
        o["not_found"] = json!(missing);
        o["warnings"] = json!([format!("{} of {n} lines are said in no transcript", missing.len())])
    }
    Ok(o.into())
}
/// One read of a line on the `k`th pair of tracks (made where it is missing), named by the line.
#[allow(clippy::too_many_arguments)]
fn put(p: &mut Project, sid: Id, busy: &mut Vec<Time>, l: &screenplay::Spoken, k: usize, (m, r): (&Arc<MediaItem>, (Time, Time)), at: Time) -> Result<ed::Placed> {
    while busy.len() <= k {
        let name = format!("Alternates {}", busy.len());
        ed::add_track(p, sid, TrackKind::Video, None, &name)?;
        ed::add_track(p, sid, TrackKind::Audio, None, &name)?;
        busy.push(Time::ZERO);
    }
    let s = p.seq(sid).context("timeline")?.clone();
    let (vt, st) = (s.video.get(k).map(|t| t.id), s.audio.get(k).map(|t| t.id));
    let x = ed::place(p, sid, &spec(m, r), ed::PlaceMode::Overwrite, at, vt, st, None)?;
    busy[k] = x.end;
    for id in x.video.iter().chain(&x.audio) {
        let c = p.clip_mut(sid, *id)?;
        c.name = if l.speaker.is_empty() { format!("{}", l.number) } else { format!("{} {}", l.number, l.speaker) };
        c.note = l.text.clone();
    }
    Ok(x)
}
