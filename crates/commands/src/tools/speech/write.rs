//! Transcripts as documents, and corrected documents as transcripts.
use super::*;
use pn_interchange as ix;

/// One stretch that somebody says without a longer pause.
struct Turn {
    start: Time,
    end: Time,
    speaker: String,
    text: String,
}
/// What times of a document are called: the timecode of the recording or of the timeline, else the clock.
enum Clock {
    Frames { rate: FrameRate, first: i64, drop: bool },
    Plain,
}
impl Clock {
    fn of(m: &MediaItem) -> Clock {
        match m.tc_rate() {
            Some(rate) => Clock::Frames { rate, first: m.info.start_tc.unwrap_or(0), drop: m.info.drop_frame },
            None => Clock::Plain,
        }
    }
    fn say(&self, t: Time) -> String {
        match self {
            Clock::Frames { rate, first, drop } => rate.timecode(first + rate.to_frame(t), *drop),
            Clock::Plain => {
                let ms = (t.secs() * 1000.0).round() as i64;
                format!("{:02}:{:02}:{:02}.{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
            }
        }
    }
}
fn cell(s: &str) -> String {
    // (a cell that begins like a formula is text)
    let s = if s.starts_with(['=', '+', '-', '@']) && s.len() > 1 && s.parse::<f64>().is_err() { format!("'{s}") } else { s.to_string() };
    if s.contains([',', '"', '\n', '\r']) || s.trim() != s { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
}
pub(super) fn export(app: &App, a: &Args) -> Result<Out> {
    let p = app.project();
    let path = abs_path(a.need("path")?);
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut ids = a.ids("ids", "media")?;
    ids.extend(a.opt_id("id")?);
    ensure!(ids.len() < 2, "one file is one transcript: give one id");
    let media = match ids.first() {
        Some(id) => Some(transcript_of(&p, *id, a)?),
        None => None,
    };
    let (w, clock, from, to, language) = match &media {
        Some((m, i)) => {
            let t = &m.transcripts[*i];
            let (from, to) = crate::there::range_of_media(a, m, FrameRate::new(1000, 1))?;
            let (lo, hi) = m.limit.map_or((None, None), |[a, b]| (Some(a), Some(b)));
            (timeline::of_transcript(m.id, t), Clock::of(m), from.or(lo), to.or(hi), t.language.clone())
        }
        None => {
            let seq = app.seq(a)?;
            let w = spoken(app, &seq)?;
            let (from, to) = crate::there::range(app, a, &seq)?;
            let lang = w.first().and_then(|w| p.media.get(&w.media)?.transcript(w.stream)).map(|t| t.language.clone()).unwrap_or_default();
            (w, Clock::Frames { rate: seq.rate, first: seq.rate.to_frame(seq.start_tc), drop: seq.drop_frame }, from, to, lang)
        }
    };
    let of = |w: &Said| match &media {
        Some((m, i)) => Some(&m.transcripts[*i]),
        None => p.media.get(&w.media).and_then(|m| m.transcript(w.stream)),
    };
    let who = |w: &Said| of(w).map(|t| t.speaker_name(w.speaker)).unwrap_or_default();
    let (x, y) = read::part(a, &w, from, to)?;
    let whose = read::Whose::of(a);
    let mut all: Vec<&Transcript> = vec![];
    for t in w.iter().filter_map(of) {
        if !all.iter().any(|x| std::ptr::eq(*x, &**t)) {
            all.push(t)
        }
    }
    whose.check(&all)?;
    let speak: Vec<Vec<u32>> = all.iter().map(|t| whose.who(t)).collect();
    let mine = |i: usize| whose.everybody() || of(&w[i]).is_some_and(|t| all.iter().position(|x| std::ptr::eq(*x, &**t)).is_some_and(|k| speak[k].contains(&w[i].speaker)));
    let parts = read::stretches(x, y, &mine);
    ensure!(!parts.is_empty(), "nothing is said there");
    let turns = |cut: &dyn Fn(&[Said]) -> Vec<std::ops::Range<usize>>| -> Vec<Turn> {
        let one = |r: std::ops::Range<usize>| {
            let (s, e) = (&w[r.start], &w[r.end - 1]);
            Turn { start: s.start, end: e.end, speaker: who(s), text: timeline::text(&w[r]) }
        };
        parts.iter().flat_map(|p| cut(&w[p.clone()]).into_iter().map(|r| one(p.start + r.start..p.start + r.end)).collect::<Vec<_>>()).collect()
    };
    let detail = a.str("detail").unwrap_or("sentences");
    ensure!(ext == "csv" || a.get("detail").is_none() || pn_model::actor() == "person", "detail is of a table: path of a .csv");
    let (text, rows) = match ext.as_str() {
        "txt" => {
            let v = turns(&|w| timeline::paragraphs(w));
            let one = |t: &Turn| format!("[{}]{}{}\n{}\n", clock.say(t.start), if t.speaker.is_empty() { "" } else { " " }, t.speaker, t.text);
            (v.iter().map(one).collect::<Vec<_>>().join("\n"), v.len())
        }
        "csv" => {
            let v = turns(&|w| if detail == "words" { (0..w.len()).map(|i| i..i + 1).collect() } else if detail == "text" { timeline::paragraphs(w) } else { timeline::sentences(w) });
            let mut out = String::from("Start,End,Start (s),End (s),Speaker,Text\r\n");
            for t in &v {
                let s = |t: Time| format!("{:.3}", t.secs());
                out += &format!("{},{},{},{},{},{}\r\n", cell(&clock.say(t.start)), cell(&clock.say(t.end)), s(t.start), s(t.end), cell(&t.speaker), cell(&t.text));
            }
            (out, v.len())
        }
        "srt" => {
            let all: String = w.iter().take(400).map(|w| w.text.as_str()).collect();
            let rules = pn_speech::captions::rules_for(&language, &all);
            let rate = match &clock { Clock::Frames { rate, .. } => *rate, Clock::Plain => FrameRate::new(1000, 1) };
            let mut list = ix::subtitle::CueList { rate, ..Default::default() };
            for p in &parts {
                let v = &w[p.clone()];
                for c in pn_speech::captions::make(v, &[], rate, &rules) {
                    let name = v.iter().find(|x| x.end > c.start).map(&who).unwrap_or_default();
                    let text = if name.is_empty() { c.text } else { format!("{name}: {}", c.text) };
                    list.cues.push(ix::subtitle::Cue { start: c.start, end: c.end, text, ..Default::default() });
                }
            }
            let n = list.cues.len();
            (String::from_utf8(ix::subtitle::write(&list, ix::Format::Srt, &Default::default())?.0)?, n)
        }
        _ => bail!("path: a transcript is written as .txt, .csv or .srt, not '.{ext}'"),
    };
    crate::files::put(app, a, &path, text.as_bytes())?;
    Ok(json!({"path": path.display().to_string(), "format": ext, "words": parts.iter().map(|r| r.len()).sum::<usize>(), "parts": rows, "bytes": text.len()}).into())
}

// ------------------------------------------------------------------ and back
/// A piece of a corrected document: who says it ("" = the document does not say; None = it does not change who), and the text.
#[derive(Debug, PartialEq)]
struct Piece {
    who: Option<String>,
    text: String,
}
fn stamp(s: &str) -> Option<(&str, &str)> {
    let (t, rest) = s.strip_prefix('[')?.split_once(']')?;
    (t.contains(':') && t.chars().all(|c| c.is_ascii_digit() || matches!(c, ':' | ';' | '.' | ','))).then_some((t, rest.trim()))
}
/// "Anna: …" where Anna is one of those who speak.
fn said_by<'a>(line: &'a str, known: &[String]) -> Option<(&'a str, &'a str)> {
    let (n, rest) = line.split_once([':', '：'])?;
    known.iter().any(|k| k.to_lowercase() == n.trim().to_lowercase()).then(|| (n.trim(), rest.trim()))
}
/// Text with lines "[01:00:00:12] Anna" in front of what she says, or plain text (with "Anna: " in front of it).
fn of_text(s: &str, known: &[String]) -> Vec<Piece> {
    let mut out: Vec<Piece> = vec![];
    for l in s.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some((_, name)) = stamp(l) {
            // (text on the same line: "[…] Anna: …")
            match said_by(name, known) {
                Some((n, text)) => out.push(Piece { who: Some(n.into()), text: text.into() }),
                None => out.push(Piece { who: Some(name.into()), text: String::new() }),
            }
        } else if let Some((n, text)) = said_by(l, known) {
            out.push(Piece { who: Some(n.into()), text: text.into() })
        } else {
            match out.last_mut() {
                Some(p) => {
                    p.text.push('\n');
                    p.text += l
                }
                None => out.push(Piece { who: None, text: l.into() }),
            }
        }
    }
    out.retain(|p| !p.text.trim().is_empty());
    out
}
fn of_table(bytes: &[u8]) -> Result<Vec<Piece>> {
    let t = ix::cells(bytes)?;
    let at = |n: &str| t[0].iter().position(|c| c.trim().eq_ignore_ascii_case(n));
    let text = at("Text").context("path: the table has no column 'Text'")?;
    let who = at("Speaker");
    // (a word that looks like a formula was written with a mark in front of it)
    let plain = |s: &str| s.strip_prefix('\'').filter(|r| r.starts_with(['=', '+', '-', '@'])).unwrap_or(s).trim().to_string();
    let cell = |r: &Vec<String>, c: usize| r.get(c).map(|s| plain(s)).unwrap_or_default();
    Ok(t[1..].iter().map(|r| Piece { who: who.map(|c| cell(r, c)), text: cell(r, text) }).filter(|p| !p.text.is_empty()).collect())
}
/// Whether an import is of a document that somebody corrected: it says so, or it has no times of its own.
pub(super) fn is_corrected(a: &Args) -> bool {
    a.bool("corrected").unwrap_or_else(|| a.str("path").is_some_and(|f| matches!(file_ext(f).as_str(), "txt" | "csv")))
}
/// The words of the transcript that is there, as a corrected document spells them, in the times at which they are said.
pub(super) fn corrected(app: &App, a: &Args) -> Result<Out> {
    app.of_what_is(|| as_corrected(app, a))
}
fn as_corrected(app: &App, a: &Args) -> Result<Out> {
    let id = a.id("id")?;
    let (m, i) = transcript_of(&app.project(), id, a)?;
    let t = &m.transcripts[i];
    let path = abs_path(a.str("path").context("corrected: give path, the corrected document (.txt, .csv, .srt)")?);
    let bytes = pn_base::bounded::read(&path, pn_base::bounded::DOCUMENT).with_context(|| path.display().to_string())?;
    let known: Vec<String> = t.speakers.iter().map(|s| t.speaker_name(s.id)).collect();
    let ext = file_ext(&path.to_string_lossy());
    let pieces = match ext.as_str() {
        "csv" => of_table(&bytes)?,
        "txt" | "md" => of_text(&ix::decode(&bytes)?, &known),
        _ => {
            let format = ix::Format::detect(&ext, &bytes).filter(|f| f.info().class == ix::Class::Subtitles).with_context(|| format!("path: '.{ext}' is not read as a transcript (txt, csv, srt and other subtitles)"))?;
            let l = ix::subtitle::parse(&bytes, format, &Default::default())?.0;
            let one = |c: &ix::subtitle::Cue| {
                let one = c.text.replace('\n', " ");
                match said_by(&one, &known) {
                    Some((n, text)) => Piece { who: Some(n.into()), text: text.into() },
                    None => Piece { who: (!c.speaker.is_empty()).then(|| c.speaker.clone()), text: one },
                }
            };
            l.cues.iter().map(one).collect()
        }
    };
    let text = pieces.iter().map(|p| p.text.as_str()).collect::<Vec<_>>().join("\n");
    ensure!(!text::key(&text).is_empty(), "there are no words in {}", path.display());
    // a document about something else is not a correction of this one
    let keys = |s: &str| text::units(s);
    let (old, new): (Vec<String>, Vec<String>) = (t.words.iter().flat_map(|w| keys(&w.text)).collect(), keys(&text));
    let same = text::matches(&old, &new).len();
    ensure!(same * 4 >= old.len().min(new.len()), "{} has little in common with the transcript of '{}' ({same} of {} words): it is not a correction of it", path.display(), m.name, old.len());
    let ear = read::ear(app, &m, t.stream);
    let words = text::respell_by(&t.words, &text, ear.as_deref());
    let mut next = Transcript { words, ..Transcript::clone(t) };
    name_speakers(&mut next, &pieces);
    next.tidy();
    let moved = next.words.iter().filter(|w| !t.words.iter().any(|o| o.start == w.start && o.text == w.text)).count();
    let (n, edited) = (next.words.len(), next.words.iter().filter(|w| w.edited).count());
    pn_base::fault::step("read");
    let (_, info) = app.mutate(a, "Corrected transcript", |p| {
        read::still(p, id, i, &m)?;
        p.media_mut(id)?.transcripts[i] = Arc::new(next.clone());
        Ok(())
    })?;
    let mut o = json!({"media": mid(id), "words": n, "was": t.words.len(), "changed": moved, "corrected": edited, "timed_by": if ear.is_some() { "sound" } else { "length" }});
    if !next.speakers.is_empty() {
        o["speakers"] = json!(next.speakers.iter().map(|s| json!({"speaker": s.id, "name": next.speaker_name(s.id), "words": next.words.iter().filter(|w| w.speaker == s.id).count()})).collect::<Vec<_>>())
    }
    Ok(with(info, o).into())
}
/// Who says the pieces of a document says its words. A name that stands where all words of somebody were is their name from now on.
fn name_speakers(t: &mut Transcript, pieces: &[Piece]) {
    let mut of: Vec<Option<&str>> = Vec::with_capacity(t.words.len());
    let mut w = 0;
    for p in pieces {
        let mut left = text::key(&p.text).len();
        while let Some(k) = t.words.get(w).map(|x| text::key(&x.text).len()).filter(|k| left > 0 || *k == 0) {
            left = left.saturating_sub(k);
            of.push(p.who.as_deref());
            w += 1
        }
    }
    of.resize(t.words.len(), None);
    let mut names: Vec<&str> = of.iter().flatten().copied().filter(|n| !n.is_empty()).collect();
    names.sort_unstable();
    names.dedup();
    for n in names {
        let mine: Vec<usize> = (0..of.len()).filter(|i| of[*i] == Some(n)).collect();
        let id = t.speakers.iter().map(|s| s.id).find(|s| t.speaker_name(*s).to_lowercase() == n.to_lowercase()).unwrap_or_else(|| {
            // everything that one of them said is under this name now
            let mut whom: Vec<u32> = mine.iter().map(|i| t.words[*i].speaker).filter(|s| *s != 0).collect();
            whom.sort_unstable();
            whom.dedup();
            let one = whom.first().copied().filter(|s| whom.len() == 1 && (0..of.len()).all(|i| t.words[i].speaker != *s || of[i] == Some(n)));
            match one {
                Some(s) => {
                    t.speakers.iter_mut().filter(|x| x.id == s).for_each(|x| x.name = n.into());
                    s
                }
                None => {
                    let s = t.speakers.iter().map(|s| s.id).max().unwrap_or(0) + 1;
                    t.speakers.push(Speaker { id: s, name: n.into(), ..Default::default() });
                    s
                }
            }
        });
        mine.into_iter().for_each(|i| t.words[i].speaker = id)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn p(who: Option<&str>, text: &str) -> Piece {
        Piece { who: who.map(str::to_string), text: text.into() }
    }
    #[test]
    fn documents_are_read_as_they_are_written() {
        let known = ["Anna".to_string(), "Speaker 2".into()];
        let v = of_text("[01:00:00:12] Anna\nWe had driven.\nNote: all night\n\n[01:00:04:00] Bob\nYes.\n\n[01:00:05:00]\nAnd so on", &known);
        assert_eq!(v, [p(Some("Anna"), "\nWe had driven.\nNote: all night"), p(Some("Bob"), "\nYes."), p(Some(""), "\nAnd so on")]);
        assert_eq!(of_text("Anna: hello\nyou\nspeaker 2： no\nNote: that", &known), [p(Some("Anna"), "hello\nyou"), p(Some("speaker 2"), "no\nNote: that")]);
        assert_eq!(of_text("[laughs] he said\n[00:01] Anna: so", &known), [p(None, "[laughs] he said"), p(Some("Anna"), "so")]);
        assert_eq!(of_table(b"Start,Speaker,Text\r\n0,Anna,\"a, b\"\r\n1,,\'-3\r\n").unwrap(), [p(Some("Anna"), "a, b"), p(Some(""), "-3")]);
        assert!(of_table(b"a,b\r\n1,2\r\n").is_err());
        assert_eq!((cell("=1+1"), cell("-3"), cell("a\"b")), ("'=1+1".into(), "-3".into(), "\"a\"\"b\"".into()));
    }
}
