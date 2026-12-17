//! Reading, finding and correcting words.
use super::*;
use std::collections::HashMap;

pub(super) fn languages() -> Result<Out> {
    let r = pn_speech::recogniser();
    let list: Vec<Value> = r
        .languages()
        .iter()
        .map(|l| {
            let s = r.state(l);
            let mut o = json!({"language": l.id, "name": l.en, "state": s.id()});
            if s != State::Ready {
                o["say"] = json!(s.say(&l.en))
            }
            o
        })
        .collect();
    let mut o = json!({"permission": permit::permission(&*r), "languages": list});
    if r.name().starts_with("script") {
        o["source"] = json!("a script (POUNCE_SPEECH_SCRIPT), not the system")
    }
    Ok(o.into())
}
fn word_json(i: usize, w: &Said, media: bool) -> Value {
    let mut o = json!({"i": i, "text": w.text, "start": secs(w.start), "end": secs(w.end)});
    if w.confidence > 0.0 {
        o["confidence"] = json!((w.confidence as f64 * 100.0).round() / 100.0)
    }
    if w.speaker != 0 {
        o["speaker"] = json!(w.speaker)
    }
    if w.estimated {
        o["estimated"] = json!(true)
    }
    if !media {
        o["clip"] = json!(cid(w.clip));
        o["media"] = json!(mid(w.media));
        o["word"] = json!(w.word)
    }
    o
}
/// Whose words are meant: one speaker by number or name, or everybody.
pub(super) struct Whose {
    number: Option<u32>,
    name: Option<String>,
}
impl Whose {
    pub fn of(a: &Args) -> Whose {
        Whose { number: a.u32("speaker"), name: a.str("name").map(str::to_lowercase) }
    }
    pub fn everybody(&self) -> bool {
        self.number.is_none() && self.name.is_none()
    }
    /// Who of a transcript that is, by number.
    pub fn who(&self, t: &Transcript) -> Vec<u32> {
        let fits = |id: u32| self.number.is_none_or(|n| n == id) && self.name.as_ref().is_none_or(|n| t.speaker_name(id).to_lowercase() == *n);
        let mut v: Vec<u32> = t.words.iter().map(|w| w.speaker).filter(|s| *s != 0).collect();
        v.sort_unstable();
        v.dedup();
        v.retain(|id| fits(*id));
        v
    }
    /// It is said of somebody who speaks in these transcripts, and by a number of one person.
    pub fn check(&self, ts: &[&Transcript]) -> Result<()> {
        if self.everybody() {
            return Ok(());
        }
        let list = |v: Vec<String>| -> Vec<String> { let mut v = v; v.sort(); v.dedup(); v };
        let named = list(ts.iter().flat_map(|t| self.who(t).into_iter().map(|id| t.speaker_name(id).to_lowercase())).collect());
        let all = list(ts.iter().flat_map(|t| Whose { number: None, name: None }.who(t).into_iter().map(|id| t.speaker_name(id))).collect());
        let here = ts.iter().any(|t| !self.who(t).is_empty());
        let asked = || self.name.clone().or_else(|| self.number.map(|n| n.to_string())).unwrap_or_default();
        ensure!(here, "{}: nobody called {} says anything there. {}", if self.name.is_some() { "name" } else { "speaker" }, asked(), if all.is_empty() { "Speakers are told apart with transcribe(op=speakers) or given with op=speaker".to_string() } else { format!("Speakers: {}", all.join(", ")) });
        ensure!(named.len() < 2, "speaker: {} is {} in different recordings: give name, or ids", asked(), named.join(" and "));
        Ok(())
    }
}
/// The stretches of a part that certain words make up.
pub(super) fn stretches(x: usize, y: usize, is: &dyn Fn(usize) -> bool) -> Vec<std::ops::Range<usize>> {
    let mut out: Vec<std::ops::Range<usize>> = vec![];
    for i in (x..y).filter(|i| is(*i)) {
        match out.last_mut().filter(|r| r.end == i) {
            Some(r) => r.end += 1,
            None => out.push(i..i + 1),
        }
    }
    out
}
/// Words in the detail that was asked for.
fn present(a: &Args, w: &[Said], parts: &[std::ops::Range<usize>], media: bool, name: &dyn Fn(&Said) -> String) -> Value {
    let to = parts.last().map_or(0, |r| r.end);
    let pieces = |cut: &dyn Fn(&[Said]) -> Vec<std::ops::Range<usize>>| -> Vec<std::ops::Range<usize>> {
        parts.iter().flat_map(|p| cut(&w[p.clone()]).into_iter().map(|r| p.start + r.start..p.start + r.end)).collect()
    };
    match a.str("detail").unwrap_or("sentences") {
        "text" => json!({"text": pieces(&|w| timeline::paragraphs(w)).into_iter().map(|r| timeline::text(&w[r])).collect::<Vec<_>>().join("\n")}),
        "words" => {
            const MOST: usize = 2000;
            let all: Vec<usize> = parts.iter().cloned().flatten().collect();
            let mut o = json!({"words": all.iter().take(MOST).map(|i| word_json(*i, &w[*i], media)).collect::<Vec<_>>()});
            if all.len() > MOST {
                o["more"] = json!(format!("{} more words; ask for words=[[{}, {}]]", all.len() - MOST, all[MOST], to - 1))
            }
            o
        }
        _ => {
            const MOST: usize = 400;
            let all = pieces(&|w| timeline::sentences(w));
            let say = |r: &std::ops::Range<usize>| {
                let (x, y) = (&w[r.start], &w[r.end - 1]);
                let mut o = json!({"words": [r.start, r.end - 1], "start": secs(x.start), "end": secs(y.end), "text": timeline::text(&w[r.clone()])});
                if x.speaker != 0 {
                    o["speaker"] = json!(name(x))
                }
                if !media {
                    o["clip"] = json!(cid(x.clip))
                }
                o
            };
            let mut o = json!({"sentences": all.iter().take(MOST).map(say).collect::<Vec<_>>()});
            if all.len() > MOST {
                o["more"] = json!(format!("{} more sentences; ask for words=[[{}, {}]]", all.len() - MOST, all[MOST].start, to - 1))
            }
            o
        }
    }
}
pub(super) fn part(a: &Args, w: &[Said], from: Option<Time>, to: Option<Time>) -> Result<(usize, usize)> {
    if a.get("words").is_some() {
        let r = word_ranges(a, "words", w.len())?;
        let (x, y) = (r.iter().map(|r| r.start).min().unwrap_or(0), r.iter().map(|r| r.end).max().unwrap_or(w.len()));
        return Ok((x, y));
    }
    let x = from.map_or(0, |t| w.partition_point(|w| w.end <= t));
    let y = to.map_or(w.len(), |t| w.partition_point(|w| w.start < t));
    Ok((x, y.max(x)))
}
pub(super) fn get(app: &App, a: &Args) -> Result<Out> {
    let p = app.project();
    let mut ids = a.ids("ids", "media")?;
    ids.extend(a.opt_id("id")?);
    if ids.is_empty() {
        let seq = app.seq(a)?;
        let w = spoken(app, &seq)?;
        let (from, to) = crate::there::range(app, a, &seq)?;
        let (x, y) = part(a, &w, from, to)?;
        let whose = Whose::of(a);
        let of = |w: &Said| p.media.get(&w.media).and_then(|m| m.transcript(w.stream));
        let mut ts: Vec<&Transcript> = vec![];
        for t in w.iter().filter_map(of) {
            if !ts.iter().any(|x| std::ptr::eq(*x, &**t)) {
                ts.push(t)
            }
        }
        whose.check(&ts)?;
        let mine = |i: usize| whose.everybody() || of(&w[i]).is_some_and(|t| whose.who(t).contains(&w[i].speaker));
        let who =
            |w: &Said| p.media.get(&w.media).and_then(|m| m.transcript(w.stream)).map(|t| t.speaker_name(w.speaker)).unwrap_or_default();
        return Ok(with(
            json!({"timeline": format!("timeline:{}", seq.id), "rev": app.engine.doc.revision(), "count": w.len()}),
            present(a, &w, &stretches(x, y, &mine), false, &who),
        )
        .into());
    }
    let mut out = vec![];
    for id in ids {
        let (m, i) = transcript_of(&p, id, a)?;
        let t = &m.transcripts[i];
        let w = timeline::of_transcript(id, t);
        let (from, to) = crate::there::range_of_media(a, &m, FrameRate::new(1000, 1))?;
        // a subclip reads its own part
        let (lo, hi) = m.limit.map_or((None, None), |[a, b]| (Some(a), Some(b)));
        let (x, y) = part(a, &w, from.or(lo), to.or(hi))?;
        let mut o = json!({"media": mid(id), "name": m.name, "language": t.language, "source": t.source, "count": w.len()});
        if t.fingerprint != 0 && t.fingerprint != m.info.fingerprint {
            o["warning"] = json!("made from another version of this file")
        }
        if !t.speakers.is_empty() {
            o["speakers"] = json!(
                t.speakers.iter().map(|s| json!({"speaker": s.id, "name": t.speaker_name(s.id), "color": s.label})).collect::<Vec<_>>()
            )
        }
        if m.transcripts.len() > 1 {
            o["others"] = json!(m.transcripts.iter().map(|t| json!({"stream": t.stream, "language": t.language})).collect::<Vec<_>>())
        }
        let whose = Whose::of(a);
        whose.check(&[t])?;
        let ids = whose.who(t);
        let mine = |i: usize| whose.everybody() || ids.contains(&w[i].speaker);
        out.push(with(o, present(a, &w, &stretches(x, y, &mine), true, &|w| t.speaker_name(w.speaker))))
    }
    Ok(json!({"transcripts": out}).into())
}
/// The words around a hit, with the hit between « and ».
fn excerpt(w: &[Said], r: &std::ops::Range<usize>) -> String {
    let (a, b) = (r.start.saturating_sub(5), (r.end + 5).min(w.len()));
    let t = |x: usize, y: usize| timeline::text(&w[x..y]);
    let gap = |l: &str, n: &str| if pn_model::transcript::spaced(l, n) { " " } else { "" };
    let (l, m, n) = (t(a, r.start), t(r.start, r.end), t(r.end, b));
    format!("{l}{}«{m}»{}{n}", gap(&l, &m), gap(&m, &n))
}
pub(super) fn search(app: &App, a: &Args) -> Result<Out> {
    const MOST: usize = 500;
    let q = a.need("query")?;
    ensure!(!text::key(q).is_empty(), "query: there are no letters in it");
    let fuzzy = a.bool("fuzzy") == Some(true);
    let place = a.str("in").unwrap_or("all");
    let p = app.project();
    let only = a.ids("ids", "media")?;
    crate::there::media(&p, &only)?;
    let whose = Whose::of(a);
    let scope: Vec<&Transcript> = timeline::transcripts(&p).filter(|(m, _)| only.is_empty() || only.contains(&m.id)).map(|(_, t)| &**t).collect();
    whose.check(&scope)?;
    // (who speaks in a transcript is looked up once)
    let speak: HashMap<(Id, u32), Vec<u32>> = if whose.everybody() { HashMap::new() } else { timeline::transcripts(&p).map(|(m, t)| ((m.id, t.stream), whose.who(t))).collect() };
    let mine = |w: &Said| whose.everybody() || speak.get(&(w.media, w.stream)).is_some_and(|v| v.contains(&w.speaker));
    let mut hits = vec![];
    let mut count = 0;
    if place != "timeline" {
        for (m, t) in timeline::transcripts(&p).filter(|(m, _)| only.is_empty() || only.contains(&m.id)) {
            let w = timeline::of_transcript(m.id, t);
            let inside = |r: &std::ops::Range<usize>| m.limit.is_none_or(|[a, b]| w[r.start].start >= a && w[r.end - 1].end <= b);
            for h in search::Index::of(&w).find(q, fuzzy).into_iter().filter(|h| inside(&h.words) && w[h.words.clone()].iter().all(mine)) {
                count += 1;
                if hits.len() < MOST {
                    let mut o = json!({"media": mid(m.id), "name": m.name, "words": [h.words.start, h.words.end - 1], "start": secs(w[h.words.start].start), "end": secs(w[h.words.end - 1].end), "text": excerpt(&w, &h.words)});
                    if fuzzy {
                        o["score"] = json!((h.score as f64 * 100.0).round() / 100.0)
                    }
                    hits.push(o)
                }
            }
        }
    }
    let mut marks: Vec<(Id, Time, Time)> = vec![];
    if place != "media" && only.is_empty() {
        // the one that is named, else all of them
        let named = a.get("timeline").is_some() || a.bool("mark") == Some(true);
        let seqs: Vec<SequenceRef> = if named { vec![app.seq(a)?] } else { p.sequences.values().cloned().collect() };
        for s in seqs {
            let w = timeline::said(&p, &s, true);
            for h in search::Index::of(&w).find(q, fuzzy).into_iter().filter(|h| w[h.words.clone()].iter().all(mine)) {
                count += 1;
                let (x, y) = (&w[h.words.start], &w[h.words.end - 1]);
                marks.push((s.id, x.start, y.end));
                if hits.len() < MOST {
                    hits.push(json!({"timeline": format!("timeline:{}", s.id), "name": s.name, "clip": cid(x.clip), "words": [h.words.start, h.words.end - 1], "start": secs(x.start), "end": secs(y.end), "text": excerpt(&w, &h.words)}))
                }
            }
        }
    }
    let mut o = json!({"query": q, "count": count, "hits": hits});
    if count > MOST {
        o["more"] = json!(format!("{} more", count - MOST))
    }
    if a.bool("mark") == Some(true) && !marks.is_empty() {
        let (n, info) = app.mutate(a, "Mark words", |p| {
            for (s, x, y) in &marks {
                let rate = p.seq(*s).context("timeline")?.rate;
                let t = rate.from_frame(rate.to_frame(*x));
                ed::add_marker(
                    p,
                    *s,
                    Marker { id: 0, t, dur: rate.snap(*y - t), name: q.into(), note: String::new(), color: LabelColor::Yellow, ..Default::default() },
                )?;
            }
            Ok(marks.len())
        })?;
        o = with(with(o, info), json!({"marked": n}))
    }
    Ok(o.into())
}
/// The levels of a recording, when it is here.
pub(super) fn ear(app: &App, m: &Arc<MediaItem>, stream: u32) -> Option<Box<dyn Fn(Time, Time) -> Vec<f32>>> {
    const RATE: u32 = 48000;
    (!m.offline && (stream as usize) < m.info.audio.len()).then_some(())?;
    let asset = app.engine.sound.assets.get(m, stream, RATE)?;
    Some(Box::new(move |from: Time, to: Time| {
        let step = Time::to_scale(text::STEP, RATE as i64).max(1);
        let (a, b) = (from.to_scale(RATE as i64).max(0), to.to_scale(RATE as i64).min(asset.frames()));
        if a >= b || asset.wait_until(b, &|| false).is_err() {
            return vec![];
        }
        let Ok(x) = pn_audio::analysis::read_mono(&*asset, a, (b - a) as usize) else { return vec![] };
        x.chunks(step as usize).map(|c| 10.0 * (c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32 + 1e-12).log10()).collect()
    }))
}
/// The transcript is the one that was read of `m`, where it was: what somebody else has made of it meanwhile is not written over.
pub(super) fn still(p: &Project, id: Id, i: usize, m: &MediaItem) -> Result<()> {
    crate::as_read(p.media.get(&id).and_then(|n| n.transcripts.get(i)).is_some_and(|t| *t == m.transcripts[i]))
}
pub(super) fn set(app: &App, a: &Args) -> Result<Out> {
    app.of_what_is(|| respelled(app, a))
}
fn respelled(app: &App, a: &Args) -> Result<Out> {
    let id = a.id("id")?;
    let (m, i) = transcript_of(&app.project(), id, a)?;
    let t = &m.transcripts[i];
    let new = a.need("text")?;
    ensure!(pn_model::actor() == "person" || a.get("words").is_some(), "words: which of the {} words are spelled so: [first, last]", t.words.len());
    let r = match word_ranges(a, "words", t.words.len())?[..] {
        [] => 0..t.words.len(),
        [ref r] => r.clone(),
        _ => bail!("words: one range at a time"),
    };
    let spelled = text::respell(&t.words[r.clone()], new);
    // an empty spelling takes the words out of the transcript (the recording keeps its sound)
    let n = spelled.len();
    let at = r.start;
    let mut words = t.words.clone();
    words.splice(r.clone(), spelled);
    let mut next = Transcript { words, ..Transcript::clone(t) };
    next.tidy();
    pn_base::fault::step("read");
    let (_, info) = app.mutate(a, "Correct transcript", |p| {
        still(p, id, i, &m)?;
        p.media_mut(id)?.transcripts[i] = Arc::new(next.clone());
        Ok(())
    })?;
    Ok(with(
        info,
        json!({"media": mid(id), "words": if n == 0 { Value::Null } else { json!([at, at + n - 1]) }, "count": next.words.len()}),
    )
    .into())
}
/// Words from a subtitle file or a list: each line's time is shared by its words, by their length.
pub(super) fn import(app: &App, a: &Args) -> Result<Out> {
    let id = a.id("id")?;
    let p = app.project();
    let m = p.media.get(&id).with_context(|| format!("no media:{id}"))?;
    let stream = a.u32("stream").unwrap_or(0);
    ensure!((stream as usize) < m.info.audio.len(), "'{}' has no audio stream {stream}", m.name);
    let mut lines: Vec<(Time, Time, String)> = vec![];
    if let Some(f) = a.str("path") {
        let path = abs_path(f);
        let bytes = pn_base::bounded::read(&path, pn_base::bounded::DOCUMENT).with_context(|| path.display().to_string())?;
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let format = pn_interchange::Format::detect(&ext, &bytes)
            .filter(|f| f.info().class == pn_interchange::Class::Subtitles)
            .unwrap_or(pn_interchange::Format::Srt);
        lines.extend(
            pn_interchange::subtitle::parse(&bytes, format, &Default::default())?.0.cues.into_iter().map(|c| (c.start, c.end, c.text)),
        )
    }
    for v in a.list("items") {
        let t = |k: &str| {
            parse_dur(&v[k], FrameRate::new(1000, 1)).with_context(|| format!("items: each needs {k} in source seconds, got {v}"))
        };
        lines.push((t("start")?, t("end")?, v["text"].as_str().context("items: each needs text")?.into()))
    }
    ensure!(!lines.is_empty(), "give path or items");
    let mut words = vec![];
    let len = m.info.audio[stream as usize].duration.max(m.info.duration);
    for (x, y, text) in &lines {
        ensure!(len.0 == 0 || *x < len || pn_model::actor() == "person", "'{}' would be said at {:.3} s, and '{}' is {:.3} s long", text.chars().take(30).collect::<String>(), x.secs(), m.name, len.secs());
        ensure!(y > x && x.0 >= 0, "the end of '{}' must be behind its start", text.chars().take(30).collect::<String>());
        let v = text::tokens(text);
        let len = |t: &String| text::key(t).len().max(1) as i64;
        let total: i64 = v.iter().map(len).sum();
        let mut sum = 0;
        for t in &v {
            let a = *x + Time(mul_div((*y - *x).0, sum, total));
            sum += len(t);
            words.push(Word::new(a, *x + Time(mul_div((*y - *x).0, sum, total)), t))
        }
    }
    let all: String = lines.iter().map(|l| l.2.as_str()).collect();
    let language = match a.str("language") {
        Some(l) => Language::find(l).with_context(|| format!("language: '{}' is not known", l.chars().take(40).collect::<String>()))?.id,
        None => {
            if pn_speech::language::looks_wide(&all) {
                "zh-Hans".into()
            } else {
                "en".into()
            }
        }
    };
    let mut t = Transcript { stream, language, source: "import".into(), fingerprint: m.info.fingerprint, speakers: vec![], words };
    t.tidy();
    ensure!(!t.words.is_empty(), "there are no words in it");
    let n = t.words.len();
    let language = t.language.clone();
    let (_, info) = app.mutate(a, "Import transcript", |p| {
        let m = p.media_mut(id)?;
        m.transcripts.retain(|x| (x.stream, &x.language) != (t.stream, &t.language));
        m.transcripts.insert(0, Arc::new(t));
        Ok(())
    })?;
    Ok(with(info, json!({"media": mid(id), "language": language, "words": n})).into())
}
pub(super) fn speaker(app: &App, a: &Args) -> Result<Out> {
    app.of_what_is(|| spoken_by(app, a))
}
fn spoken_by(app: &App, a: &Args) -> Result<Out> {
    let id = a.id("id")?;
    let (m, i) = transcript_of(&app.project(), id, a)?;
    let mut t = Transcript::clone(&m.transcripts[i]);
    let k = a.u32("speaker").context("missing 'speaker' (its number)")?;
    let ranges = word_ranges(a, "words", t.words.len())?;
    if !ranges.is_empty() {
        if k != 0 && t.speaker(k).is_none() {
            t.speakers.push(Speaker { id: k, ..Default::default() })
        }
        ranges.into_iter().flatten().for_each(|w| t.words[w].speaker = k)
    } else {
        let names = || t.speakers.iter().map(|s| format!("{} {}", s.id, s.name)).collect::<Vec<_>>().join(", ");
        ensure!(t.speaker(k).is_some(), "there is no speaker {k}. Speakers: {}", names());
        if let Some(into) = a.u32("into") {
            ensure!(into != k && t.speaker(into).is_some(), "into: there is no other speaker {into}. Speakers: {}", names());
            t.words.iter_mut().filter(|w| w.speaker == k).for_each(|w| w.speaker = into);
            t.speakers.retain(|s| s.id != k)
        }
    }
    let label: Option<LabelColor> = a
        .str("color")
        .map(|c| serde_json::from_value(json!(c)).with_context(|| format!("color: '{c}' is not a label colour")))
        .transpose()?;
    if let Some(s) = t.speakers.iter_mut().find(|s| s.id == k) {
        if let Some(n) = a.str("name") {
            s.name = n.trim().into()
        }
        if let Some(l) = label {
            s.label = l
        }
    }
    let said = json!(
        t.speakers
            .iter()
            .map(|s| json!({"speaker": s.id, "name": t.speaker_name(s.id), "words": t.words.iter().filter(|w| w.speaker == s.id).count()}))
            .collect::<Vec<_>>()
    );
    pn_base::fault::step("read");
    let (_, info) = app.mutate(a, "Speakers", |p| {
        still(p, id, i, &m)?;
        p.media_mut(id)?.transcripts[i] = Arc::new(t);
        Ok(())
    })?;
    Ok(with(info, json!({"media": mid(id), "speakers": said})).into())
}
pub(super) fn remove(app: &App, a: &Args) -> Result<Out> {
    let mut ids = a.ids("ids", "media")?;
    ids.extend(a.opt_id("id")?);
    ensure!(!ids.is_empty(), "give ids (media:7, …)");
    let p = app.project();
    for id in &ids {
        transcript_of(&p, *id, a)?;
    }
    let (_, info) = app.mutate(a, "Remove transcript", |p| {
        for id in &ids {
            p.media_mut(*id)?.transcripts.retain(|t| a.u32("stream").is_some_and(|s| s != t.stream))
        }
        Ok(())
    })?;
    Ok(info.into())
}
