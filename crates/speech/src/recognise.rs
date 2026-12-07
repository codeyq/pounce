//! Sound to words: the sound is cut at pauses into stretches that a recogniser can take, each is listened to, and the words get their times back.
use crate::Language;
use pn_audio::analysis::activity;
use pn_base::*;
use pn_model::Word;
use serde::{Deserialize, Serialize};

/// Progress (0..1) and cancellation.
#[derive(Copy, Clone)]
pub struct Ctl<'a> {
    pub progress: &'a dyn Fn(f64),
    pub cancelled: &'a dyn Fn() -> bool,
}
impl Ctl<'_> {
    pub const NONE: Ctl<'static> = Ctl { progress: &|_| {}, cancelled: &|| false };
    pub fn check(&self) -> Result<()> {
        ensure!(!(self.cancelled)(), "cancelled");
        Ok(())
    }
}
/// A word as it was heard, seconds in the media.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Heard {
    pub start: f64,
    pub end: f64,
    pub text: String,
    pub confidence: f32,
}
/// Whether a language can be listened to now, and if not, who can change that.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Ready,
    /// Nobody has been asked yet.
    NotAsked,
    Refused,
    /// Forbidden on this Mac (management, screen time).
    Restricted,
    /// The language works only with a server here: its files are not on this Mac.
    NotInstalled,
    /// This system cannot listen to it at all.
    Unsupported,
    /// The service does not answer.
    Unavailable,
}
impl State {
    pub fn id(self) -> &'static str {
        match self {
            State::Ready => "ready",
            State::NotAsked => "not_asked",
            State::Refused => "refused",
            State::Restricted => "restricted",
            State::NotInstalled => "not_installed",
            State::Unsupported => "unsupported",
            State::Unavailable => "unavailable",
        }
    }
    /// What it means and what a person can do about it.
    pub fn say(self, language: &str) -> String {
        match self {
            State::Ready => "ready".into(),
            State::NotAsked => "speech recognition has not been allowed yet: transcribe(op=create) asks the person in the window of Pounce, who presses Allow; only they can".into(),
            State::Refused => "speech recognition was not allowed: turn Pounce on in System Settings › Privacy & Security › Speech Recognition".into(),
            State::Restricted => "speech recognition is forbidden on this Mac by its administrator".into(),
            State::NotInstalled => format!("{language} is not on this Mac: add it in System Settings › Keyboard › Dictation › Languages, which downloads it (Pounce never does)"),
            State::Unsupported => format!("this system has no speech recognition for {language}"),
            State::Unavailable => "the speech recognition of the system does not answer; try again later".into(),
        }
    }
}
/// What macOS says about the permission.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Access {
    NotAsked,
    Refused,
    Restricted,
    Allowed,
}
/// A stretch of sound.
pub struct Request<'a> {
    /// Mono.
    pub samples: &'a [f32],
    pub rate: u32,
    /// Second of the media at which it begins.
    pub start: f64,
    pub language: &'a Language,
    /// Names and terms that are likely.
    pub hints: &'a [String],
}
pub trait Recogniser: Send + Sync {
    /// Goes into the transcript and the name of cached results; with a version when results change.
    fn name(&self) -> String;
    fn state(&self, language: &Language) -> State;
    /// Languages it knows on this system.
    fn languages(&self) -> Vec<Language>;
    /// Words of a stretch, times in the media, in order.
    fn recognise(&self, r: &Request, ctl: &Ctl) -> Result<Vec<Heard>>;
    /// What was decided about listening. Never shows anything.
    fn access(&self) -> Access {
        Access::Allowed
    }
    /// Why the person cannot be asked from this process.
    fn can_ask(&self) -> std::result::Result<(), &'static str> {
        Ok(())
    }
    /// The system's own question, if it has not been answered; the answer comes on another thread. Only when a person has pressed a button for it.
    fn ask(&self, done: Box<dyn Fn(Access) + Send>) -> Result<()> {
        done(self.access());
        Ok(())
    }
    /// `state` without regard to the permission.
    fn installed(&self, language: &Language) -> State {
        self.state(language)
    }
}

// ------------------------------------------------------------------ stretches
/// Longest stretch that is listened to at once (the service stops after a minute), and how much of it is looked at for a pause to end in.
const LONGEST: f64 = 50.0;
const TAIL: f64 = 25.0;
/// Kept around a stretch of speech.
const PAD: f64 = 0.25;
/// Reads mono sound: first frame, frames.
pub type Read<'a> = &'a dyn Fn(i64, usize) -> Result<Vec<f32>>;

/// Everything that was heard up to a frame: what is kept while a transcript is made, so that it can go on later.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub to: i64,
    pub heard: Vec<Heard>,
}
/// Listens to `frames` frames of sound from where `done` ends. `keep` is told after every stretch.
pub fn transcribe(
    r: &dyn Recogniser,
    read: Read,
    frames: i64,
    rate: u32,
    language: &Language,
    hints: &[String],
    mut done: Progress,
    keep: &mut dyn FnMut(&Progress),
    ctl: &Ctl,
) -> Result<Vec<Heard>> {
    let state = r.state(language);
    ensure!(state == State::Ready, "{}", state.say(&language.en));
    let longest = (LONGEST * rate as f64) as i64;
    while done.to < frames {
        ctl.check()?;
        (ctl.progress)(done.to as f64 / frames as f64);
        let x = read(done.to, longest.min(frames - done.to) as usize)?;
        ensure!(!x.is_empty(), "the sound ended before its time");
        let last = done.to + x.len() as i64 >= frames;
        let (parts, next) = stretches(&x, rate, last);
        for (a, b) in parts {
            ctl.check()?;
            let start = (done.to as f64 + a as f64) / rate as f64;
            let mut heard = r.recognise(&Request { samples: &x[a..b], rate, start, language, hints }, ctl)?;
            refine(&mut heard, &x[a..b], rate, start);
            done.heard.append(&mut heard);
            (ctl.progress)((done.to + b as i64) as f64 / frames as f64);
        }
        done.to += next.max(1) as i64;
        keep(&done)
    }
    (ctl.progress)(1.0);
    Ok(done.heard)
}
/// The parts of a window that are not silent, and where the next window begins: in the longest pause near the end of this one.
fn stretches(x: &[f32], rate: u32, last: bool) -> (Vec<(usize, usize)>, usize) {
    let sec = |s: f64| (s * rate as f64) as usize;
    // everything that is not silent: who is a voice and what is not, the recogniser knows better
    let quiet = activity::silence(x, rate, &activity::SilenceOpts { min_silence: 0.3, min_sound: 0.1, pad: 0.1, threshold: None });
    let spans = pn_audio::analysis::invert(&quiet, x.len() as i64);
    let mut cut = x.len();
    if !last {
        // pauses that begin late enough; without one, the quietest moment
        let from = x.len().saturating_sub(sec(TAIL));
        let mut edges: Vec<(usize, usize)> = spans.windows(2).map(|w| (w[0].end as usize, w[1].start as usize)).collect();
        if let Some(l) = spans.last() {
            edges.push((l.end as usize, x.len()))
        }
        let best = edges.into_iter().filter(|e| e.0 >= from && e.1 > e.0).max_by_key(|e| (e.1 - e.0, e.0));
        cut = match best {
            Some((a, b)) if b == x.len() => (a + sec(PAD)).min(b),
            Some((a, b)) => a + (b - a) / 2,
            None if spans.last().is_none_or(|s| s.end as usize <= from) => x.len(),
            None => {
                let from = x.len().saturating_sub(sec(10.0));
                let (lv, hop) = activity::level_curve(&x[from..], rate);
                let i = (0..lv.len()).min_by(|a, b| lv[*a].total_cmp(&lv[*b])).unwrap_or(0);
                (from + i * hop).max(1)
            }
        }
    }
    let mut parts: Vec<(usize, usize)> = vec![];
    for s in &spans {
        let (a, b) = ((s.start as usize).saturating_sub(sec(PAD)), (s.end as usize + sec(PAD)).min(cut));
        if a >= b {
            continue;
        }
        match parts.last_mut() {
            // sentences in one go: their context helps
            Some(p) if a <= p.1 + sec(2.0) => p.1 = p.1.max(b),
            _ => parts.push((a, b)),
        }
    }
    (parts, cut)
}
/// Words do not reach into silence: a recogniser gives times that touch each other, the level says where sound begins and ends.
fn refine(heard: &mut [Heard], x: &[f32], rate: u32, start: f64) {
    let (lv, hop) = activity::level_curve(x, rate);
    let thr = activity::auto_threshold(&lv);
    let step = hop as f64 / rate as f64;
    let at = |t: f64| (((t - start) / step).round().max(0.0) as usize).min(lv.len());
    for h in heard {
        let (a, b) = (at(h.start), at(h.end));
        if a >= b || lv[a..b].iter().all(|l| *l < thr) {
            continue;
        }
        // half of a word is never taken away
        let half = a + (b - a) / 2;
        let on = (a..half).find(|i| lv[*i] >= thr).unwrap_or(a);
        let off = (half.max(a + 1)..b).rev().find(|i| lv[*i] >= thr).map_or(b, |i| (i + 2).min(b));
        if on > a {
            h.start = start + on as f64 * step - 0.01
        }
        if off < b {
            h.end = (start + off as f64 * step + 0.02).min(h.end)
        }
        if h.end <= h.start {
            h.end = h.start + step
        }
    }
}
/// Heard words as words of a transcript. What the recogniser gives as one may be several ("left to", at times a whole sentence, with one start and one end): each is a
/// word of its own then, with its share of the time by its length, and says that its times are estimated.
pub fn words(heard: &[Heard]) -> Vec<Word> {
    let t = |s: f64| Time::from_scale((s.max(0.0) * 1000.0).round() as i64, 1000);
    let mut out = vec![];
    for h in heard {
        // (a space that holds together what it parts is in a word: 12\u{202f}000, ça\u{a0}!)
        let gap = |c: char| c.is_whitespace() && !matches!(c, '\u{a0}' | '\u{202f}' | '\u{2007}');
        let parts: Vec<&str> = h.text.split(gap).filter(|p| !p.is_empty()).collect();
        // (a mark that stands alone belongs to the word before it)
        let mut each: Vec<String> = vec![];
        for p in parts {
            match each.last_mut() {
                Some(l) if !p.chars().any(char::is_alphanumeric) => *l = format!("{l} {p}"),
                _ => each.push(p.into()),
            }
        }
        // a millisecond is the least that a word has
        let (from, to) = (t(h.start), t(h.end));
        let room = (h.end - h.start) * 1000.0 >= each.len() as f64;
        if each.len() < 2 || !room {
            out.push(Word { confidence: h.confidence, ..Word::new(from, to, &h.text) });
            continue;
        }
        let len = |w: &str| w.chars().count() as f64;
        let total: f64 = each.iter().map(|w| len(w)).sum();
        let (mut sum, mut a) = (0.0, from);
        for (i, w) in each.iter().enumerate() {
            sum += len(w);
            let b = if i + 1 == each.len() { to } else { t(h.start + (h.end - h.start) * sum / total) };
            out.push(Word { confidence: h.confidence, estimated: true, ..Word::new(a, b, w) });
            a = b
        }
    }
    out
}
/// Which of the languages is spoken: each listens to the same half minute of speech and says how sure it is.
pub fn detect(r: &dyn Recogniser, read: Read, frames: i64, rate: u32, candidates: &[Language], ctl: &Ctl) -> Result<Language> {
    let ready: Vec<&Language> = candidates.iter().filter(|l| r.state(l) == State::Ready).collect();
    match ready[..] {
        [] => {
            let first = candidates.first().context("no language to listen to")?;
            bail!("{}", r.state(first).say(&first.en))
        }
        [one] => return Ok(one.clone()),
        _ => {}
    }
    // the first stretch with speech
    let window = (30.0 * rate as f64) as i64;
    let mut at = 0;
    while at < frames {
        ctl.check()?;
        let x = read(at, window.min(frames - at) as usize)?;
        let (parts, _) = stretches(&x, rate, true);
        if let Some((a, b)) = parts.into_iter().max_by_key(|p| p.1 - p.0).filter(|p| p.1 - p.0 > rate as usize) {
            let mut best: Option<(f64, &Language)> = None;
            for l in &ready {
                let heard = r.recognise(
                    &Request { samples: &x[a..b], rate, start: (at as f64 + a as f64) / rate as f64, language: l, hints: &[] },
                    ctl,
                )?;
                // sure of much of it: a recogniser of the wrong language finds few words and doubts them
                let sure: f64 = heard.iter().map(|h| h.confidence as f64 * (h.end - h.start)).sum();
                if best.is_none_or(|b| sure > b.0) {
                    best = Some((sure, l))
                }
            }
            return best.map(|b| b.1.clone()).context("no speech found");
        }
        at += window
    }
    bail!("no speech found")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::Script;
    const RATE: u32 = 16000;
    fn voice(seconds: f64, said: &[(f64, f64)]) -> Vec<f32> {
        crate::script::voice(seconds, said, RATE)
    }
    fn en() -> Language {
        Language::find("en").unwrap()
    }
    #[test]
    fn long_sound_is_heard_in_stretches_that_end_in_pauses() {
        // three minutes: sentences of four seconds with a second between them, ten words each
        let said: Vec<(f64, f64)> = (0..36).map(|i| (i as f64 * 5.0 + 0.4, i as f64 * 5.0 + 4.4)).collect();
        let x = voice(180.0, &said);
        let script: Vec<Heard> = said
            .iter()
            .enumerate()
            .flat_map(|(i, s)| {
                (0..10).map(move |k| Heard {
                    start: s.0 + k as f64 * 0.4,
                    end: s.0 + (k + 1) as f64 * 0.4,
                    text: format!("w{i}_{k}"),
                    confidence: 0.9,
                })
            })
            .collect();
        let r = Script::new("en", script.clone());
        let read = |a: i64, n: usize| Ok(x[a as usize..(a as usize + n).min(x.len())].to_vec());
        let mut kept = vec![];
        let heard = transcribe(&r, &read, x.len() as i64, RATE, &en(), &[], Progress::default(), &mut |p| kept.push(p.clone()), &Ctl::NONE)
            .unwrap();
        assert_eq!(heard.iter().map(|h| &h.text).collect::<Vec<_>>(), script.iter().map(|h| &h.text).collect::<Vec<_>>());
        for (h, s) in heard.iter().zip(&script) {
            assert!((h.start - s.start).abs() < 0.06 && (h.end - s.end).abs() < 0.06, "{h:?} {s:?}");
        }
        // no request was longer than a minute, none cut a word
        assert!(r.asked().iter().all(|(a, b)| b - a <= LONGEST + 0.01), "{:?}", r.asked());
        assert!(
            r.asked().iter().all(|(a, b)| script
                .iter()
                .all(|w| *a <= w.start + 0.05 && *b >= w.end - 0.05 || *b <= w.start + 0.05 || *a >= w.end - 0.05)),
            "{:?}",
            r.asked()
        );
        assert!(kept.len() >= 4);
        // it goes on where it stopped
        let half = kept[1].clone();
        let r2 = Script::new("en", script.clone());
        assert_eq!(transcribe(&r2, &read, x.len() as i64, RATE, &en(), &[], half.clone(), &mut |_| {}, &Ctl::NONE).unwrap(), heard);
        assert!(r2.asked().iter().all(|a| a.0 + 0.5 >= half.to as f64 / RATE as f64));
    }
    /// What the recogniser gives as one and is several words: each has its share of the time, says so, and nothing overlaps.
    #[test]
    fn several_words_in_one_are_parted() {
        let h = |a: f64, b: f64, t: &str| Heard { start: a, end: b, text: t.into(), confidence: 0.7 };
        let w = words(&[h(1.0, 1.4, "nothing"), h(1.4, 2.0, "left to"), h(3.0, 6.0, "We had driven all night."), h(7.0, 7.5, "你好。"), h(8.0, 8.5, "Really ?"), h(9.0, 9.001, "a b c"), h(10.0, 11.0, "12\u{202f}000"), h(11.0, 12.0, "ça\u{a0}!")]);
        let said: Vec<(&str, f64, f64, bool)> = w.iter().map(|w| (w.text.as_str(), w.start.secs(), w.end.secs(), w.estimated)).collect();
        assert_eq!(said[..3], [("nothing", 1.0, 1.4, false), ("left", 1.4, 1.8, true), ("to", 1.8, 2.0, true)]);
        assert_eq!(said[3..8].iter().map(|w| w.0).collect::<Vec<_>>(), ["We", "had", "driven", "all", "night."]);
        assert!(said[3].1 == 3.0 && said[7].2 == 6.0 && said[3..8].iter().all(|w| w.3) && said[5].2 - said[5].1 > said[3].2 - said[3].1, "{said:?}");
        // one word is one word, also with a mark apart; what has no room for several stays as it is
        assert_eq!(said[8..], [("你好。", 7.0, 7.5, false), ("Really ?", 8.0, 8.5, false), ("a b c", 9.0, 9.001, false), ("12\u{202f}000", 10.0, 11.0, false), ("ça\u{a0}!", 11.0, 12.0, false)]);
        assert!(w.windows(2).all(|p| p[0].end <= p[1].start) && w.iter().all(|w| w.end > w.start && w.confidence == 0.7));
    }
    #[test]
    fn silence_and_unbroken_speech() {
        let r = Script::new("en", vec![]);
        let x = voice(130.0, &[]);
        let read = |a: i64, n: usize| Ok(x[a as usize..(a as usize + n).min(x.len())].to_vec());
        assert!(transcribe(&r, &read, x.len() as i64, RATE, &en(), &[], Progress::default(), &mut |_| {}, &Ctl::NONE).unwrap().is_empty());
        assert!(r.asked().is_empty(), "nothing is sent where nobody speaks: {:?}", r.asked());
        let x = voice(130.0, &[(0.0, 130.0)]);
        let read = |a: i64, n: usize| Ok(x[a as usize..(a as usize + n).min(x.len())].to_vec());
        let r = Script::new("en", vec![]);
        transcribe(&r, &read, x.len() as i64, RATE, &en(), &[], Progress::default(), &mut |_| {}, &Ctl::NONE).unwrap();
        let a = r.asked();
        assert!(a.iter().all(|(a, b)| b - a <= LONGEST + 0.01));
        // everything was heard once
        let covered: f64 = a.iter().map(|(a, b)| b - a).sum();
        assert!((129.0..135.0).contains(&covered), "{covered} {a:?}");
    }
    #[test]
    fn it_stops_when_told_and_says_why_it_cannot() {
        let x = voice(120.0, &[(0.5, 20.0), (22.0, 60.0), (63.0, 119.0)]);
        let read = |a: i64, n: usize| Ok(x[a as usize..(a as usize + n).min(x.len())].to_vec());
        let r = Script::new("en", vec![]);
        let n = std::cell::Cell::new(0);
        let cancelled = || {
            n.set(n.get() + 1);
            n.get() > 3
        };
        let ctl = Ctl { progress: &|_| {}, cancelled: &cancelled };
        let e = transcribe(&r, &read, x.len() as i64, RATE, &en(), &[], Progress::default(), &mut |_| {}, &ctl).unwrap_err();
        assert_eq!(e.to_string(), "cancelled");
        assert!(r.asked().len() < 3);
        for (s, word) in [
            (State::NotAsked, "Allow"),
            (State::Refused, "Privacy"),
            (State::NotInstalled, "Dictation"),
            (State::Unsupported, "no speech recognition"),
        ] {
            let r = Script::new("en", vec![]).with_state(s);
            let e = transcribe(&r, &read, x.len() as i64, RATE, &en(), &[], Progress::default(), &mut |_| {}, &Ctl::NONE)
                .unwrap_err()
                .to_string();
            assert!(e.contains(word), "{e}");
            assert!(r.asked().is_empty());
        }
    }
    #[test]
    fn the_language_that_is_surer_wins() {
        let x = voice(40.0, &[(5.0, 12.0)]);
        let read = |a: i64, n: usize| Ok(x[a as usize..(a as usize + n).min(x.len())].to_vec());
        let h = |c: f32| {
            (0..10)
                .map(|i| Heard { start: 5.0 + i as f64 * 0.6, end: 5.5 + i as f64 * 0.6, text: "x".into(), confidence: c })
                .collect::<Vec<_>>()
        };
        let mut r = Script::new("en", h(0.3));
        r.add("zh-Hans", h(0.9));
        let all = [en(), Language::find("zh").unwrap(), Language::find("ja").unwrap()];
        assert_eq!(detect(&r, &read, x.len() as i64, RATE, &all, &Ctl::NONE).unwrap().id, "zh-Hans");
        assert_eq!(detect(&r, &read, x.len() as i64, RATE, &all[..1], &Ctl::NONE).unwrap().id, "en");
        assert!(detect(&r, &read, x.len() as i64, RATE, &all[2..], &Ctl::NONE).is_err());
        let quiet = voice(40.0, &[]);
        let read = |a: i64, n: usize| Ok(quiet[a as usize..(a as usize + n).min(quiet.len())].to_vec());
        assert!(detect(&r, &read, 40 * RATE as i64, RATE, &all, &Ctl::NONE).unwrap_err().to_string().contains("no speech"));
    }
}
