//! Which language a recording is in (`language=auto`). A few short pieces of what is said in it, spread over its length, are listened to in every language that it may be
//! in and that is on this Mac. A recogniser that hears another language than its own finds few words, or doubts them, or (those of Chinese and Japanese) writes them in
//! Latin letters: so the languages are compared by how much of the speech became words and by how sure those are. What is close is decided by what is likely here: other
//! transcripts of the project, the languages of this Mac, what the file says of itself. The last alone decides nothing: cameras and programs write "eng" into everything.
use crate::recognise::{Ctl, Heard, Read, Recogniser, Request, State};
use crate::{Language, recognise};
use pn_audio::analysis::activity;
use pn_base::*;
use pn_model::transcript::is_wide;

/// Why a recording may be in a language, the strongest reason first.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Because {
    /// Other recordings of the project are.
    Project,
    /// The person at this Mac reads it.
    Preferred,
    /// The file says so.
    Tag,
    /// It is on this Mac.
    Here,
}
impl Because {
    pub fn say(self) -> &'static str {
        match self {
            Because::Project => "other transcripts of this project are in it",
            Because::Preferred => "this Mac is set to it",
            Because::Tag => "the file says so",
            Because::Here => "it is on this Mac",
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Likely {
    pub language: Language,
    pub because: Because,
}
/// Languages that are tried at most.
const MOST: usize = 4;
/// Those that sound the same: spoken Chinese is one, however it is written, and so is English of any country.
fn tongue(l: &Language) -> &str {
    match l.id.as_str() {
        "zh-Hans" | "zh-Hant" => "zh",
        id => id.split('-').next().unwrap_or(id),
    }
}
/// A language by a name of the system ("zh-Hans-CN", "en-GB", "pt-BR"): as it is named, else without its region; one that is on this Mac rather than one that is not.
fn named(r: &dyn Recogniser, tag: &str) -> Option<Language> {
    let tag = tag.trim().replace('_', "-");
    let parts: Vec<&str> = tag.split('-').collect();
    let mut all: Vec<Language> = (1..=parts.len()).rev().filter_map(|n| Language::find(&parts[..n].join("-"))).collect();
    all.retain(|l| r.installed(l) != State::Unsupported);
    all.iter().find(|l| r.installed(l) == State::Ready).or(all.first()).cloned()
}
/// What a recording may be in, the likeliest first, on this Mac or not. `project`: languages of the other transcripts, the most frequent first; `tag`: what the file says.
pub fn likely(r: &dyn Recogniser, project: &[String], tag: &str) -> Vec<Likely> {
    let tag = Some(tag).filter(|t| !matches!(*t, "" | "und" | "mul" | "zxx"));
    let mine = r.preferred();
    let first = project.iter().map(|l| (l.as_str(), Because::Project)).chain(mine.iter().map(|l| (l.as_str(), Because::Preferred))).chain(tag.map(|t| (t, Because::Tag)));
    let mut out: Vec<Likely> = vec![];
    let mut add = |l: Language, because| {
        if !out.iter().any(|x| tongue(&x.language) == tongue(&l)) {
            out.push(Likely { language: l, because })
        }
    };
    first.filter_map(|(l, b)| Some((named(r, l)?, b))).for_each(|(l, b)| add(l, b));
    let here = |l: &Language| r.installed(l) == State::Ready;
    let usual = ["zh-Hans", "en", "ja", "yue", "zh-Hant"].iter().filter_map(|l| Language::find(l));
    usual.chain(r.languages()).filter(here).for_each(|l| add(l, Because::Here));
    out
}
/// Those of them that can be listened to now; none: all of them, the first says why.
pub fn ready(r: &dyn Recogniser, likely: &[Likely]) -> Vec<Language> {
    let v: Vec<Language> = likely.iter().map(|l| l.language.clone()).filter(|l| r.state(l) == State::Ready).take(MOST).collect();
    match v.is_empty() {
        false => v,
        true if likely.is_empty() => ["zh-Hans", "en"].iter().filter_map(|l| Language::find(l)).collect(),
        true => likely.iter().map(|l| l.language.clone()).collect(),
    }
}

// ------------------------------------------------------------------ pieces
/// How many pieces are listened to at most (one for every half minute), how long one is, and the least that says anything (seconds).
const PIECES: usize = 4;
const LONG: f64 = 8.0;
const SHORT: f64 = 1.2;
/// Seconds that are looked through for speech at a time, and how often in each part of the recording.
const WINDOW: f64 = 24.0;
const WINDOWS: usize = 8;
/// A piece of speech: where it begins (frames), its sound, seconds of voice in it.
struct Piece {
    start: i64,
    x: Vec<f32>,
    voiced: f64,
}
/// The most talkative part of a window, as samples: (from, to, samples of voice). `spans`: where somebody speaks.
fn talk(spans: &[(usize, usize)], rate: u32, len: usize) -> Option<(usize, usize, usize)> {
    let sec = |s: f64| (s * rate as f64) as usize;
    let mut best: Option<(usize, usize, usize)> = None;
    for (i, first) in spans.iter().enumerate() {
        let (from, mut to, mut voice) = (first.0, first.0, 0);
        for s in &spans[i..] {
            // (a breath; what comes after a pause may be somebody else)
            if s.0 > to.max(from) + sec(0.8) || s.0 >= from + sec(LONG) {
                break;
            }
            to = s.1.min(from + sec(LONG));
            voice += to - s.0
        }
        if best.is_none_or(|b| voice > b.2) {
            best = Some((from, to, voice))
        }
    }
    best.map(|(a, b, v)| (a.saturating_sub(sec(0.2)), (b + sec(0.2)).min(len), v)).filter(|b| b.2 >= sec(SHORT))
}
/// Pieces of what is said, one from each part of the recording.
fn pieces(read: Read, frames: i64, rate: u32, ctl: &Ctl) -> Result<Vec<Piece>> {
    let window = (WINDOW * rate as f64) as i64;
    let parts = ((frames / (rate as i64 * 30)) as usize).clamp(1, PIECES) as i64;
    let mut out = vec![];
    // first where a voice is heard; where none is known for one (music under it), whatever is not silent
    for voices in [true, false] {
        for k in 0..parts {
            let (lo, hi) = (frames * k / parts, frames * (k + 1) / parts);
            let mut best: Option<Piece> = None;
            for w in 0..WINDOWS as i64 {
                let at = lo + w * window;
                if at >= hi {
                    break;
                }
                ctl.check()?;
                let x = read(at, window.min(hi - at) as usize)?;
                let spans: Vec<(usize, usize)> = match voices {
                    true => activity::speech(&x, rate, &Default::default()).iter().map(|s| (s.span.start.max(0) as usize, s.span.end.max(0) as usize)).collect(),
                    false => recognise::stretches(&x, rate, true).0,
                };
                let Some((a, b, v)) = talk(&spans, rate, x.len()) else { continue };
                let voiced = v as f64 / rate as f64;
                if best.as_ref().is_none_or(|b| voiced > b.voiced) {
                    best = Some(Piece { start: at + a as i64, x: x[a..b].to_vec(), voiced })
                }
                if voiced > LONG / 2.0 {
                    break;
                }
            }
            out.extend(best)
        }
        if !out.is_empty() {
            break;
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ what each hears
/// What a language made of a piece.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Ear {
    /// Seconds of voice.
    pub voiced: f64,
    /// How much of it became words, 0 to 1.
    pub heard: f64,
    /// How sure the words are, 0 to 1; None: the recogniser does not say.
    pub sure: Option<f64>,
    /// How much of what was written is in Latin letters, 0 to 1.
    pub latin: f64,
}
/// A word lasts no longer than this for what it says: a recogniser that is lost stretches one over a sentence. (A syllable is one character of Chinese, or three letters.)
fn lasts(text: &str) -> f64 {
    let (w, n) = text.chars().filter(|c| c.is_alphanumeric()).fold((0, 0), |(w, n), c| (w + is_wide(c) as usize, n + 1));
    0.4 + 0.35 * (w as f64 + (n - w) as f64 / 3.0)
}
impl Ear {
    fn of(heard: &[Heard], voiced: f64) -> Ear {
        let time = |h: &Heard| (h.end - h.start).clamp(0.0, lasts(&h.text));
        let total: f64 = heard.iter().map(time).sum();
        let said: Vec<&Heard> = heard.iter().filter(|h| h.confidence > 0.0).collect();
        let told: f64 = said.iter().map(|h| time(h)).sum();
        let sure = (told > 0.0).then(|| said.iter().map(|h| h.confidence as f64 * time(h)).sum::<f64>() / told);
        let letters = heard.iter().flat_map(|h| h.text.chars()).filter(|c| c.is_alphabetic());
        // (a letter is a third of a syllable, a character is one)
        let (latin, all) = letters.fold((0.0, 0.0), |(l, n), c| if c.is_ascii() { (l + 1.0 / 3.0, n + 1.0 / 3.0) } else { (l, n + 1.0) });
        Ear { voiced, heard: (total / voiced.max(0.1)).min(1.0), sure, latin: if all > 0.0 { latin / all } else { 0.0 } }
    }
    /// 0 to 1. Without a word about how sure it is, half.
    fn score(&self, wide: bool) -> f64 {
        let s = self.heard * self.sure.unwrap_or(0.5);
        // English that was written down by the ear of another: that ear does not count for its own language
        if wide && self.latin > FOREIGN { s * 0.5 } else { s }
    }
}
/// More of it in Latin letters than this is no Chinese or Japanese; from the lesser on, English is spoken in it too.
const FOREIGN: f64 = 0.6;
const SOME: f64 = 0.2;
/// What a language made of all pieces.
#[derive(Clone, Debug)]
pub struct Tried {
    pub language: Language,
    pub ears: Vec<Ear>,
}
impl Tried {
    fn mean(&self, f: impl Fn(&Ear) -> f64) -> f64 {
        let all: f64 = self.ears.iter().map(|e| e.voiced).sum();
        self.ears.iter().map(|e| e.voiced * f(e)).sum::<f64>() / all.max(1e-9)
    }
    pub fn score(&self) -> f64 {
        self.mean(|e| e.score(self.language.wide()))
    }
    pub fn heard(&self) -> f64 {
        self.mean(|e| e.heard)
    }
    pub fn sure(&self) -> Option<f64> {
        let v: Vec<f64> = self.ears.iter().filter_map(|e| e.sure).collect();
        (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
    }
    fn latin(&self) -> f64 {
        self.mean(|e| e.latin)
    }
}
/// How it was decided.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum How {
    /// By what was heard.
    Heard,
    /// Two were heard about as well: the likelier.
    Close,
    /// There was nothing to choose from.
    Alone,
    /// Nobody was found to speak: the likeliest.
    Silent,
}
impl How {
    pub fn id(self) -> &'static str {
        match self {
            How::Heard => "heard",
            How::Close => "close",
            How::Alone => "only_one",
            How::Silent => "no_speech",
        }
    }
}
#[derive(Clone, Debug)]
pub struct Verdict {
    pub language: Language,
    pub how: How,
    pub because: Because,
    /// What was tried, the best first.
    pub tried: Vec<Tried>,
    pub pieces: usize,
    /// Seconds of voice in them.
    pub seconds: f64,
    /// Another language that is spoken in it too.
    pub mixed: Option<Language>,
    /// It is probably none of those that were tried, but this one if it is known.
    pub unlike: Option<Option<Language>>,
}
/// Two that are closer than this are told apart by what is likely.
const CLOSE: f64 = 0.08;
/// Less than this is no understanding: the words are nonsense. (Four fifths of the speech without a word about how sure it is are 0.4.)
const LOW: f64 = 0.3;
/// Seconds of a recording that is short.
const BRIEF: i64 = 90;
/// A piece is clearly in a language from here on, and with this much more than any other.
const CLEAR: f64 = 0.4;
const MORE: f64 = 0.15;
/// Which of the likely languages a recording is in. Listens only in languages that are ready.
pub fn choose(r: &dyn Recogniser, read: Read, frames: i64, rate: u32, likely: &[Likely], ctl: &Ctl) -> Result<Verdict> {
    let ready = ready(r, likely);
    let first = ready.first().context("no language to listen to")?.clone();
    ensure!(r.state(&first) == State::Ready, "{}", r.state(&first).say(&first.en));
    let because = |l: &Language| likely.iter().find(|x| x.language == *l).map_or(Because::Here, |x| x.because);
    // those that it may be as well and that are not on this Mac (what the file alone says is too little to have one installed)
    let absent: Vec<&Likely> = likely.iter().filter(|l| r.state(&l.language) == State::NotInstalled).collect();
    let missing = || absent.iter().find(|l| l.because != Because::Tag).map(|l| l.language.clone());
    let plain = |how| Verdict { because: because(&first), language: first.clone(), how, tried: vec![], pieces: 0, seconds: 0.0, mixed: None, unlike: None };
    if ready.len() < 2 && absent.is_empty() {
        return Ok(plain(How::Alone));
    }
    let pieces = pieces(read, frames, rate, ctl)?;
    if pieces.is_empty() {
        return Ok(plain(How::Silent));
    }
    let mut tried: Vec<Tried> = ready.iter().map(|l| Tried { language: l.clone(), ears: vec![] }).collect();
    let mut voiced = vec![];
    for p in &pieces {
        for t in &mut tried {
            ctl.check()?;
            let heard = r.recognise(&Request { samples: &p.x, rate, start: p.start as f64 / rate as f64, language: &t.language, hints: &[] }, ctl)?;
            t.ears.push(Ear::of(&heard, p.voiced))
        }
        voiced.push(p.voiced);
        // (a short one is in one language: what is clear needs no more of it)
        let mut s: Vec<f64> = tried.iter().map(Tried::score).collect();
        s.sort_by(|a, b| b.total_cmp(a));
        if frames < rate as i64 * BRIEF && s[0] >= CLEAR && s.get(1).is_none_or(|x| s[0] - x >= 2.0 * MORE) {
            break;
        }
    }
    Ok(judge(tried, &voiced, &because, &missing))
}
/// The verdict on what was heard; `tried` in the order of what is likely.
fn judge(tried: Vec<Tried>, voiced: &[f64], because: &dyn Fn(&Language) -> Because, missing: &dyn Fn() -> Option<Language>) -> Verdict {
    let top = tried.iter().map(Tried::score).fold(0.0, f64::max);
    let near: Vec<usize> = (0..tried.len()).filter(|i| tried[*i].score() >= top - CLOSE).collect();
    let k = near.first().copied().unwrap_or(0);
    let won = tried[k].clone();
    // pieces that are clearly in another one
    let mut other: Vec<(f64, &Language)> = vec![];
    for (i, v) in voiced.iter().enumerate() {
        let mut s: Vec<(f64, &Language)> = tried.iter().map(|t| (t.ears[i].score(t.language.wide()), &t.language)).collect();
        s.sort_by(|a, b| b.0.total_cmp(&a.0));
        if s[0].1 != &won.language && s[0].0 >= CLEAR && s.get(1).is_none_or(|x| s[0].0 - x.0 >= MORE) {
            other.push((*v, s[0].1))
        }
    }
    let english = || Language::find("en");
    let wide = won.language.wide();
    let mixed = other.iter().max_by(|a, b| a.0.total_cmp(&b.0)).map(|o| o.1.clone());
    let mixed = mixed.or_else(|| english().filter(|_| wide && (SOME..=FOREIGN).contains(&won.latin())));
    // (the ear of Chinese that hears English and nothing else, where there was no other)
    let latin = wide && won.latin() > FOREIGN && tried.iter().all(|t| t.language.wide());
    let unlike = if latin { Some(english()) } else { (top < LOW).then(missing) };
    let how = match (tried.len(), near.len()) {
        (1, _) => How::Alone,
        (_, 1) => How::Heard,
        _ => How::Close,
    };
    let mut tried = tried;
    tried.sort_by(|a, b| b.score().total_cmp(&a.score()));
    Verdict { because: because(&won.language), language: won.language, how, pieces: voiced.len(), seconds: voiced.iter().sum(), tried, mixed, unlike }
}
impl Verdict {
    /// Why, for an agent: one sentence.
    pub fn say(&self) -> String {
        let l = &self.language;
        let ear = |t: &Tried| format!("{}: {:.0} % of the speech became words{}", t.language.id, t.heard() * 100.0, t.sure().map_or(String::new(), |s| format!(", {:.0} % sure", s * 100.0)));
        let all = || self.tried.iter().map(ear).collect::<Vec<_>>().join("; ");
        let of = format!("{} of speech in {} from all over it", format_args!("{:.0} s", self.seconds), if self.pieces == 1 { "a piece".into() } else { format!("{} pieces", self.pieces) });
        match self.how {
            How::Heard => format!("{} was heard best in {of} ({})", l.en, all()),
            How::Close => format!("it was heard about as well in {} ({}), and {}", self.tried.iter().take(2).map(|t| t.language.en.as_str()).collect::<Vec<_>>().join(" and "), all(), format_args!("{}: {}", l.en, self.because.say())),
            How::Alone if self.tried.is_empty() => format!("{} is the one language that is likely and on this Mac", l.en),
            How::Alone => format!("{} is the one likely language on this Mac ({})", l.en, all()),
            How::Silent => format!("nobody was found to speak in it; {}: {}", l.en, self.because.say()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::{Script, voice};
    const RATE: u32 = 16000;
    fn l(id: &str) -> Language {
        Language::find(id).unwrap()
    }
    /// Words of a third of a second over a stretch of time.
    fn says(from: f64, to: f64, text: &str, confidence: f32) -> Vec<Heard> {
        let n = ((to - from) / 0.4) as usize;
        (0..n).map(|i| Heard { start: from + i as f64 * 0.4, end: from + i as f64 * 0.4 + 0.36, text: text.into(), confidence }).collect()
    }
    /// Sentences of two and a half seconds, with a breath between them.
    fn talks(parts: &[(f64, f64)]) -> Vec<(f64, f64)> {
        parts.iter().flat_map(|p| (0..).map(move |i| p.0 + i as f64 * 3.0).take_while(move |t| t + 2.5 <= p.1).map(|t| (t, t + 2.5))).collect()
    }
    fn of(r: &Script, x: &[f32], likely: &[Likely]) -> Verdict {
        let read = |a: i64, n: usize| Ok(x[a as usize..(a as usize + n).min(x.len())].to_vec());
        choose(r, &read, x.len() as i64, RATE, likely, &Ctl::NONE).unwrap()
    }
    fn both() -> Vec<Likely> {
        vec![Likely { language: l("zh-Hans"), because: Because::Preferred }, Likely { language: l("en"), because: Because::Here }]
    }
    #[test]
    fn what_is_heard_decides() {
        // nothing for a minute and a half, then somebody speaks
        let x = voice(240.0, &talks(&[(100.0, 115.0), (130.0, 150.0), (200.0, 230.0)]), RATE);
        let spoken = |t: &str, c: f32| [says(100.0, 115.0, t, c), says(130.0, 150.0, t, c), says(200.0, 230.0, t, c)].concat();
        for (zh, en, won) in [(0.85, 0.4, "zh-Hans"), (0.35, 0.8, "en")] {
            let mut r = Script::new("zh-Hans", spoken("词", zh));
            r.add("en", spoken("word", en));
            let v = of(&r, &x, &both());
            assert!(v.language.id == won && v.how == How::Heard && v.mixed.is_none() && v.unlike.is_none(), "{v:?}");
            // pieces of speech, short ones, from more than one part of it
            let asked = r.asked();
            assert!(asked.iter().all(|a| a.1 - a.0 <= LONG + 0.5 && a.0 > 99.0), "{asked:?}");
            assert!(asked.iter().any(|a| a.0 < 160.0) && asked.iter().any(|a| a.0 > 190.0), "{asked:?}");
            assert!(v.say().contains("was heard best") && v.say().contains("% sure"), "{}", v.say());
        }
        // how much of it became words: as sure, and half as many
        let mut r = Script::new("zh-Hans", spoken("词", 0.8).into_iter().step_by(3).collect());
        r.add("en", spoken("word", 0.8));
        assert_eq!(of(&r, &x, &both()).language.id, "en");
        // one that says nothing about how sure it is
        let mut r = Script::new("zh-Hans", spoken("词", 0.0));
        r.add("en", spoken("word", 0.0).into_iter().step_by(4).collect());
        assert_eq!(of(&r, &x, &both()).language.id, "zh-Hans");
        // one word over a whole sentence is no understanding
        let mut r = Script::new("zh-Hans", [(100.0, 115.0), (130.0, 150.0), (200.0, 230.0)].iter().flat_map(|s| says(s.0, s.1, "词", 0.6)).collect());
        r.add("en", [(100.0, 115.0), (130.0, 150.0), (200.0, 230.0)].iter().flat_map(|s| (0..3).map(|i| Heard { start: s.0 + i as f64 * 5.0, end: s.0 + i as f64 * 5.0 + 4.9, text: "oh".into(), confidence: 0.9 }).collect::<Vec<_>>()).collect());
        assert_eq!(of(&r, &x, &both()).language.id, "zh-Hans");
    }
    #[test]
    fn what_is_close_is_decided_by_what_is_likely() {
        let x = voice(60.0, &talks(&[(5.0, 25.0), (35.0, 55.0)]), RATE);
        let spoken = |t: &str, c: f32| [says(5.0, 25.0, t, c), says(35.0, 55.0, t, c)].concat();
        let mut r = Script::new("zh-Hans", spoken("词", 0.66));
        r.add("en", spoken("word", 0.7));
        let v = of(&r, &x, &both());
        assert!(v.language.id == "zh-Hans" && v.how == How::Close && v.say().contains("this Mac is set to it"), "{v:?} {}", v.say());
        let mut swapped = both();
        swapped.reverse();
        swapped[0].because = Because::Project;
        let v = of(&r, &x, &swapped);
        assert!(v.language.id == "en" && v.say().contains("other transcripts"), "{}", v.say());
    }
    #[test]
    fn two_languages_in_one_recording() {
        let x = voice(120.0, &talks(&[(2.0, 28.0), (32.0, 58.0), (62.0, 88.0), (92.0, 118.0)]), RATE);
        // Chinese for three quarters, then English; each ear is lost in the other's
        let zh = [says(2.0, 88.0, "词", 0.9), says(92.0, 118.0, "啊", 0.2)].concat();
        let en = [says(2.0, 88.0, "ah", 0.25), says(92.0, 118.0, "word", 0.9)].concat();
        let mut r = Script::new("zh-Hans", zh);
        r.add("en", en);
        let v = of(&r, &x, &both());
        assert!(v.language.id == "zh-Hans" && v.mixed == Some(l("en")), "{v:?}");
        // English words in Chinese sentences
        let mut w = says(2.0, 118.0, "这个", 0.9);
        w.iter_mut().step_by(3).for_each(|h| h.text = "function".into());
        let mut r = Script::new("zh-Hans", w);
        r.add("en", says(2.0, 118.0, "ah", 0.3));
        let v = of(&r, &x, &both());
        assert!(v.language.id == "zh-Hans" && v.mixed == Some(l("en")), "{v:?}");
    }
    #[test]
    fn what_fits_nothing_is_said() {
        let x = voice(60.0, &talks(&[(5.0, 25.0), (35.0, 55.0)]), RATE);
        let spoken = |t: &str, c: f32| [says(5.0, 25.0, t, c), says(35.0, 55.0, t, c)].concat();
        // English alone is here, and it is lost; Chinese is what this Mac is set to
        let r = Script::new("en", spoken("ah", 0.15));
        let v = of(&r, &x, &both());
        assert!(v.language.id == "en" && v.unlike == Some(Some(l("zh-Hans"))), "{v:?}");
        // understood: nothing is said
        let v = of(&Script::new("en", spoken("word", 0.8)), &x, &both());
        assert!(v.language.id == "en" && v.unlike.is_none() && v.how == How::Alone, "{v:?}");
        // the ear of Chinese that writes English
        let v = of(&Script::new("zh-Hans", spoken("word", 0.8)), &x, &both());
        assert_eq!(v.unlike, Some(Some(l("en"))), "{v:?}");
        // nothing else is likely: it is not even tried
        let r = Script::new("en", spoken("ah", 0.15));
        let v = of(&r, &x, &both()[1..]);
        assert!(v.language.id == "en" && v.unlike.is_none() && r.asked().is_empty(), "{v:?}");
        // nobody speaks
        let mut r = Script::new("zh-Hans", vec![]);
        r.add("en", vec![]);
        let v = of(&r, &voice(40.0, &[], RATE), &both());
        assert!(v.how == How::Silent && v.language.id == "zh-Hans" && r.asked().is_empty(), "{v:?}");
    }
    /// What a Mac has and is set to.
    struct Here(&'static [&'static str], &'static [&'static str]);
    impl Recogniser for Here {
        fn name(&self) -> String {
            "here".into()
        }
        fn state(&self, l: &Language) -> State {
            match l.id.as_str() {
                x if self.0.contains(&x) => State::Ready,
                "xx" | "en-CN" | "zh-CN" => State::Unsupported,
                _ => State::NotInstalled,
            }
        }
        fn languages(&self) -> Vec<Language> {
            Language::all()
        }
        fn recognise(&self, _: &Request, _: &Ctl) -> Result<Vec<Heard>> {
            Ok(vec![])
        }
        fn preferred(&self) -> Vec<String> {
            self.1.iter().map(|s| s.to_string()).collect()
        }
    }
    #[test]
    fn what_is_likely() {
        let of = |r: &Here, project: &[&str], tag: &str| -> Vec<(String, Because)> {
            likely(r, &project.iter().map(|s| s.to_string()).collect::<Vec<_>>(), tag).into_iter().map(|l| (l.language.id, l.because)).collect()
        };
        let say = |v: &[(&str, Because)]| v.iter().map(|(l, b)| (l.to_string(), *b)).collect::<Vec<_>>();
        let mac = Here(&["zh-Hans", "en"], &["zh-Hans-CN", "en-CN"]);
        assert_eq!(of(&mac, &[], "eng"), say(&[("zh-Hans", Because::Preferred), ("en", Because::Preferred)]));
        // what the project has comes first, and what the file says last: "eng" is written into everything
        assert_eq!(of(&mac, &["en"], "eng")[0], ("en".to_string(), Because::Project));
        assert_eq!(of(&Here(&["zh-Hans", "en"], &["zh-Hans-CN"]), &[], "eng"), say(&[("zh-Hans", Because::Preferred), ("en", Because::Tag)]));
        // spoken Chinese is one, and so is English: the one that is here
        assert_eq!(of(&Here(&["zh-Hant", "en"], &["zh-Hant-TW", "en-GB"]), &[], "und"), say(&[("zh-Hant", Because::Preferred), ("en", Because::Preferred)]));
        // what is not here is known as well, for what to install
        assert_eq!(of(&Here(&["en"], &["zh-Hans-CN"]), &[], ""), say(&[("zh-Hans", Because::Preferred), ("en", Because::Here)]));
        let r = Here(&["en"], &["zh-Hans-CN"]);
        assert_eq!(ready(&r, &likely(&r, &[], "")).iter().map(|l| l.id.as_str()).collect::<Vec<_>>(), ["en"]);
        let r = Here(&[], &["zh-Hans-CN"]);
        assert_eq!(ready(&r, &likely(&r, &[], ""))[0].id, "zh-Hans", "the first says why");
    }
}
