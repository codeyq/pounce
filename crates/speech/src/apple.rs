//! Apple's Speech framework behind plain data types: the only `unsafe` in this crate.
//!
//! * Only on this Mac: every request says `requiresOnDeviceRecognition`, and a language whose files are not installed is refused before a request
//!   is made (the framework would otherwise send the sound to a server).
//! * Nothing here asks for permission except [`ask`], which the interface calls when a person presses a button. Asking needs a usage text in the
//!   bundle of the *responsible* process; without one the system ends the process. [`can_ask`] is the guard.
//! * The macOS 26 `SpeechAnalyzer` and `SpeechTranscriber` exist only as Swift types (actors and async sequences, nothing of them is visible to
//!   Objective-C), so they cannot be reached from Rust without a shim compiled by swiftc.
//! * Objects live inside one call; the answer handler runs on a queue of its own and only sends owned values through a channel.
#![allow(unsafe_code)]
use crate::Language;
pub use crate::recognise::Access;
use crate::recognise::{Ctl, Heard, Recogniser, Request, State};
use block2::RcBlock;
use crossbeam_channel::{RecvTimeoutError, Sender};
use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{class, msg_send};
use objc2_foundation::{NSArray, NSBundle, NSError, NSLocale, NSOperationQueue, NSRange, NSSet, NSString, NSURL};
use pn_base::*;
use std::time::{Duration, Instant};

pub mod spell;
pub mod translate;
pub mod voices;

#[link(name = "Speech", kind = "framework")]
unsafe extern "C" {}
#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {}

fn recognizer_class() -> &'static AnyClass {
    class!(SFSpeechRecognizer)
}
fn access_of(v: isize) -> Access {
    match v {
        1 => Access::Refused,
        2 => Access::Restricted,
        3 => Access::Allowed,
        _ => Access::NotAsked,
    }
}
/// What was decided about this process. Never shows anything.
pub fn access() -> Access {
    // SAFETY: a class method without arguments that returns an NSInteger enum; it only reads the decision.
    access_of(unsafe { msg_send![recognizer_class(), authorizationStatus] })
}
/// Why a person cannot be asked from this process: the system ends processes that ask without saying what for, and looks for the text in the
/// program that is responsible for this one (the terminal it was started from, unless it was opened from the Finder).
pub fn can_ask() -> std::result::Result<(), &'static str> {
    let b = NSBundle::mainBundle();
    let says = b.objectForInfoDictionaryKey(&NSString::from_str("NSSpeechRecognitionUsageDescription")).is_some();
    if !says || !b.bundlePath().to_string().ends_with(".app") {
        return Err("this is not the Pounce application: open Pounce from the Finder");
    }
    if getppid() != 1 {
        return Err("Pounce was started by another program, which would have to ask: open it from the Finder");
    }
    Ok(())
}
// SAFETY: POSIX; takes nothing and cannot fail.
unsafe extern "C" {
    safe fn getppid() -> i32;
}
/// Shows the system's question, if it has not been answered. The answer arrives on another thread.
pub fn ask(done: impl Fn(Access) + Send + 'static) -> Result<()> {
    if access() != Access::NotAsked {
        done(access());
        return Ok(());
    }
    can_ask().map_err(|e| anyhow!("{e}"))?;
    let block = RcBlock::new(move |s: isize| done(access_of(s)));
    // SAFETY: the class method copies the block (an Objective-C block with the declared signature void(NSInteger)); `can_ask` has made sure that
    // the bundle says what the permission is for.
    unsafe { msg_send![recognizer_class(), requestAuthorization: &*block] }
    Ok(())
}
/// Locales that the system can listen to, on this Mac or with a server.
pub fn locales() -> Vec<String> {
    static L: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    L.get_or_init(|| {
        autoreleasepool(|_| {
            // SAFETY: a class method that returns an immutable set of NSLocale.
            let set: Option<Retained<NSSet<NSLocale>>> = unsafe { msg_send![recognizer_class(), supportedLocales] };
            let mut v: Vec<String> =
                set.iter().flat_map(|s| s.iter().map(|l| l.localeIdentifier().to_string().replace('_', "-")).collect::<Vec<_>>()).collect();
            v.sort();
            v
        })
    })
    .clone()
}
fn recognizer(locale: &str) -> Option<Retained<AnyObject>> {
    let l = NSLocale::localeWithLocaleIdentifier(&NSString::from_str(locale));
    // SAFETY: alloc and the designated initializer with a live NSLocale; nil is None.
    unsafe {
        let a: Allocated<AnyObject> = msg_send![recognizer_class(), alloc];
        msg_send![a, initWithLocale: &*l]
    }
}
/// (its files are on this Mac, the service answers)
fn readiness(locale: &str) -> Option<(bool, bool)> {
    autoreleasepool(|_| {
        let r = recognizer(locale)?;
        // SAFETY: property reads of a live recognizer.
        unsafe {
            // it falls back to the language of the keyboard when it does not know one
            let own: Retained<NSLocale> = msg_send![&*r, locale];
            if own.localeIdentifier().to_string().replace('_', "-") != locale {
                return None;
            }
            let on_device: Bool = msg_send![&*r, supportsOnDeviceRecognition];
            let available: Bool = msg_send![&*r, isAvailable];
            Some((on_device.as_bool(), available.as_bool()))
        }
    })
}
/// `state` without regard to the permission.
pub fn installed(l: &Language) -> State {
    if !locales().contains(&l.locale) {
        return State::Unsupported;
    }
    match readiness(&l.locale) {
        None => State::Unsupported,
        Some((false, _)) => State::NotInstalled,
        Some((_, false)) => State::Unavailable,
        _ => State::Ready,
    }
}

/// What the service said: segments of an utterance so far, whether the utterance (or everything) is over.
enum Answer {
    Text { words: Vec<Heard>, utterance: bool, last: bool },
    Failed(String, isize),
}
/// Whether the words have times; those of partial results are all zero.
fn timed(w: &[Heard]) -> bool {
    w.windows(2).all(|p| p[0].start < p[1].start) && w.iter().any(|h| h.end - h.start > 0.021)
}
/// Words without times get them by their length, over the whole stretch.
fn spread(w: &mut [Heard], seconds: f64) {
    let len = |h: &Heard| h.text.chars().count().max(1) as f64;
    let total: f64 = w.iter().map(len).sum();
    let mut at = 0.0;
    for h in w {
        let d = len(h) / total * seconds;
        (h.start, h.end) = (at, at + d);
        at += d
    }
}
/// Utterances as they come. The service starts over with an empty text after a pause, so what it said before that is kept.
#[derive(Default)]
struct Gather {
    done: Vec<Heard>,
    open: Vec<Heard>,
}
impl Gather {
    fn take(&mut self, words: Vec<Heard>, utterance: bool) {
        if words.is_empty() || !timed(&words) && !utterance {
            if utterance {
                self.done.append(&mut self.open)
            }
            return;
        }
        // begins behind what was open: a new utterance, whose predecessor was never closed
        let end = self.open.last().map_or(f64::MIN, |w| w.end);
        if words[0].start >= end - 0.05 && !self.open.is_empty() {
            self.done.append(&mut self.open)
        }
        // a text that includes what is done already counts from where that ends
        let from = self.done.last().map_or(f64::MIN, |w| w.end - 0.05);
        self.open = words.into_iter().filter(|w| w.start >= from).collect();
        if utterance {
            self.done.append(&mut self.open)
        }
    }
    fn finish(mut self) -> Vec<Heard> {
        self.done.append(&mut self.open);
        self.done
    }
}
/// Segments of a transcription with the punctuation that follows them. Times of a partial result are zero until it is settled.
fn segments(result: &AnyObject) -> Vec<Heard> {
    // SAFETY: property reads of immutable result objects; the types are those of SFTranscription.h and SFTranscriptionSegment.h.
    unsafe {
        let best: Option<Retained<AnyObject>> = msg_send![result, bestTranscription];
        let Some(best) = best else { return vec![] };
        let text: Retained<NSString> = msg_send![&*best, formattedString];
        let list: Retained<NSArray<AnyObject>> = msg_send![&*best, segments];
        let full: Vec<u16> = text.to_string().encode_utf16().collect();
        let ranges: Vec<NSRange> = list.iter().map(|s| msg_send![&*s, substringRange]).collect();
        list.iter()
            .enumerate()
            .filter_map(|(i, s)| {
                let t: f64 = msg_send![&*s, timestamp];
                let d: f64 = msg_send![&*s, duration];
                let c: f32 = msg_send![&*s, confidence];
                let sub: Retained<NSString> = msg_send![&*s, substring];
                let a = ranges[i].location;
                let b = ranges.get(i + 1).map_or(full.len(), |r| r.location);
                let own =
                    (a < b && b <= full.len()).then(|| String::from_utf16_lossy(&full[a..b]).trim().to_string()).filter(|s| !s.is_empty());
                let text = own.unwrap_or_else(|| sub.to_string());
                (t.is_finite() && d.is_finite() && !text.is_empty()).then(|| Heard { start: t, end: t + d.max(0.02), text, confidence: c })
            })
            .collect()
    }
}
fn answer(result: *mut AnyObject, error: *mut NSError, to: &Sender<Answer>) {
    autoreleasepool(|_| {
        // SAFETY: the framework passes live objects or nil for the duration of the call.
        if let Some(r) = unsafe { result.as_ref() } {
            // SAFETY: property reads of an SFSpeechRecognitionResult.
            let (last, meta): (Bool, Option<Retained<AnyObject>>) =
                unsafe { (msg_send![r, isFinal], msg_send![r, speechRecognitionMetadata]) };
            let _ = to.send(Answer::Text { words: segments(r), utterance: meta.is_some() || last.as_bool(), last: last.as_bool() });
        }
        // SAFETY: as above.
        if let Some(e) = unsafe { error.as_ref() } {
            let _ = to.send(Answer::Failed(e.localizedDescription().to_string(), e.code()));
        }
    })
}

/// A request for a file that stays on this Mac.
fn request(wav: &std::path::Path, hints: &[String]) -> Retained<AnyObject> {
    // SAFETY: the documented initializer with a file URL, and property writes with arguments of the declared types.
    unsafe {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&wav.to_string_lossy()));
        let a: Allocated<AnyObject> = msg_send![class!(SFSpeechURLRecognitionRequest), alloc];
        let request: Retained<AnyObject> = msg_send![a, initWithURL: &*url];
        let _: () = msg_send![&*request, setRequiresOnDeviceRecognition: Bool::YES];
        let _: () = msg_send![&*request, setShouldReportPartialResults: Bool::YES];
        let _: () = msg_send![&*request, setAddsPunctuation: Bool::YES];
        // SFSpeechRecognitionTaskHintDictation
        let _: () = msg_send![&*request, setTaskHint: 1isize];
        if !hints.is_empty() {
            let v: Vec<Retained<NSString>> = hints.iter().take(100).map(|h| NSString::from_str(h)).collect();
            let _: () = msg_send![&*request, setContextualStrings: &*NSArray::from_retained_slice(&v)];
        }
        request
    }
}
/// The recogniser of what Cargo starts (tests, examples): it knows the languages of this system, as a Mac on which nobody was asked, and that is all. No permission is
/// read or asked for, and nothing is listened to.
pub struct Quiet;
impl Recogniser for Quiet {
    fn name(&self) -> String {
        "quiet".into()
    }
    fn state(&self, l: &Language) -> State {
        if locales().contains(&l.locale) { State::NotAsked } else { State::Unsupported }
    }
    fn languages(&self) -> Vec<Language> {
        Apple.languages()
    }
    fn recognise(&self, r: &Request, _: &Ctl) -> Result<Vec<Heard>> {
        bail!("{}", State::NotAsked.say(&r.language.en))
    }
    fn access(&self) -> Access {
        Access::NotAsked
    }
    fn can_ask(&self) -> std::result::Result<(), &'static str> {
        Err("this is not the Pounce application: open Pounce from the Finder")
    }
    fn ask(&self, _: Box<dyn Fn(Access) + Send>) -> Result<()> {
        self.can_ask().map_err(|e| anyhow!("{e}"))
    }
}
pub struct Apple;
impl Apple {
    fn listen(&self, r: &Request, wav: &std::path::Path, ctl: &Ctl) -> Result<Vec<Heard>> {
        let (send, got) = crossbeam_channel::unbounded();
        let handler = RcBlock::new(move |result: *mut AnyObject, error: *mut NSError| answer(result, error, &send));
        let rec = recognizer(&r.language.locale).context("the recogniser could not be made")?;
        let queue = NSOperationQueue::new();
        let request = request(wav, r.hints);
        // SAFETY: documented initializers, property writes and the start of a task, with arguments of the declared types; the block has the
        // declared signature and is copied by the framework; `rec`, `request` and `task` live until the end of this function.
        let task: Retained<AnyObject> = unsafe {
            let _: () = msg_send![&*rec, setQueue: &*queue];
            msg_send![&*rec, recognitionTaskWithRequest: &*request, resultHandler: &*handler]
        };
        struct Cancel<'a>(&'a AnyObject, bool);
        impl Drop for Cancel<'_> {
            fn drop(&mut self) {
                if !self.1 {
                    // SAFETY: a live task; cancelling one that is over does nothing.
                    unsafe { msg_send![self.0, cancel] }
                }
            }
        }
        let mut guard = Cancel(&task, false);
        // the service is ten times faster than the sound; one that says nothing for this long has died
        let patience = Duration::from_secs_f64(30.0 + r.samples.len() as f64 / r.rate as f64);
        let mut heard = Gather::default();
        let mut since = Instant::now();
        loop {
            ctl.check()?;
            match got.recv_timeout(Duration::from_millis(50)) {
                Ok(Answer::Text { words, utterance, last }) => {
                    since = Instant::now();
                    heard.take(words, utterance);
                    if last {
                        guard.1 = true;
                        return Ok(heard.finish());
                    }
                }
                // "no speech detected" (1110, 203) is an answer
                Ok(Answer::Failed(_, 1110 | 203)) => {
                    guard.1 = true;
                    return Ok(heard.finish());
                }
                Ok(Answer::Failed(e, code)) => bail!("speech recognition failed: {e} ({code})"),
                Err(RecvTimeoutError::Timeout) => {
                    ensure!(since.elapsed() < patience, "speech recognition did not answer for {} s", patience.as_secs())
                }
                Err(RecvTimeoutError::Disconnected) => bail!("speech recognition ended without an answer"),
            }
        }
    }
}
impl Recogniser for Apple {
    fn name(&self) -> String {
        // results change with the system
        static N: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        N.get_or_init(|| format!("apple-{}", objc2_foundation::NSProcessInfo::processInfo().operatingSystemVersionString())).clone()
    }
    fn state(&self, l: &Language) -> State {
        let here = installed(l);
        if here == State::Unsupported {
            return here;
        }
        match access() {
            Access::Refused => State::Refused,
            Access::Restricted => State::Restricted,
            Access::NotAsked => State::NotAsked,
            Access::Allowed => here,
        }
    }
    fn access(&self) -> Access {
        access()
    }
    fn can_ask(&self) -> std::result::Result<(), &'static str> {
        can_ask()
    }
    fn ask(&self, done: Box<dyn Fn(Access) + Send>) -> Result<()> {
        ask(done)
    }
    fn installed(&self, l: &Language) -> State {
        installed(l)
    }
    fn preferred(&self) -> Vec<String> {
        spell::preferred()
    }
    fn languages(&self) -> Vec<Language> {
        let have = locales();
        Language::all().into_iter().filter(|l| have.contains(&l.locale)).collect()
    }
    fn recognise(&self, r: &Request, ctl: &Ctl) -> Result<Vec<Heard>> {
        // whoever asks without permission would make the system ask, or be ended
        let state = self.state(r.language);
        ensure!(state == State::Ready, "{}", state.say(&r.language.en));
        // the framework reads files; this one is gone again when it has
        struct Gone(std::path::PathBuf);
        impl Drop for Gone {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(&self.0);
            }
        }
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = cache_dir().join("transcripts");
        std::fs::create_dir_all(&dir)?;
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let wav = Gone(dir.join(format!("listen-{}-{n}.wav", std::process::id())));
        pn_audio::offline::write_wav(&wav.0, r.rate, 1, 16, r.samples)?;
        let mut v = autoreleasepool(|_| self.listen(r, &wav.0, ctl))?;
        if !timed(&v) {
            logw!("speech", "the recogniser gave no times for {} words; they are spread over the stretch", v.len());
            spread(&mut v, r.samples.len() as f64 / r.rate as f64)
        }
        for h in &mut v {
            h.start += r.start;
            h.end += r.start
        }
        v.sort_by(|a, b| a.start.total_cmp(&b.start));
        Ok(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn h(a: f64, b: f64, t: &str) -> Heard {
        Heard { start: a, end: b, text: t.into(), confidence: 1.0 }
    }
    fn texts(g: Gather) -> String {
        g.finish().iter().map(|h| h.text.clone()).collect::<Vec<_>>().join(" ")
    }
    #[test]
    fn utterances_are_kept() {
        // grows, is closed, starts over
        let mut g = Gather::default();
        g.take(vec![h(0.0, 0.4, "a")], false);
        g.take(vec![h(0.0, 0.4, "a"), h(0.4, 0.8, "b")], true);
        g.take(vec![h(2.0, 2.4, "c")], false);
        g.take(vec![h(2.0, 2.4, "c"), h(2.4, 2.8, "d")], true);
        g.take(vec![], true);
        assert_eq!(texts(g), "a b c d");
        // starts over without having been closed
        let mut g = Gather::default();
        g.take(vec![h(0.0, 0.4, "a"), h(0.4, 0.8, "b")], false);
        g.take(vec![h(2.0, 2.4, "c")], true);
        assert_eq!(texts(g), "a b c");
        // the last result repeats everything
        let mut g = Gather::default();
        g.take(vec![h(0.0, 0.4, "a"), h(0.4, 0.8, "b")], true);
        g.take(vec![h(0.0, 0.4, "a"), h(0.4, 0.8, "b"), h(2.0, 2.4, "c")], true);
        assert_eq!(texts(g), "a b c");
        // it corrects itself while it goes
        let mut g = Gather::default();
        g.take(vec![h(0.0, 0.4, "won")], false);
        g.take(vec![h(0.0, 0.3, "one"), h(0.3, 0.6, "two")], false);
        g.take(vec![h(0.0, 0.3, "one"), h(0.3, 0.6, "two")], true);
        assert_eq!(texts(g), "one two");
    }
    #[test]
    fn partial_results_have_no_times() {
        let mut g = Gather::default();
        g.take(vec![h(0.0, 0.02, "a")], false);
        g.take(vec![h(0.0, 0.02, "a"), h(0.0, 0.02, "b")], false);
        g.take(vec![h(0.1, 0.4, "a"), h(0.4, 0.8, "b")], true);
        g.take(vec![h(0.0, 0.02, "c"), h(0.0, 0.02, "d")], false);
        g.take(vec![h(1.1, 1.4, "c"), h(1.4, 1.8, "d")], true);
        assert_eq!(texts(g), "a b c d");
        let mut v = vec![h(0.0, 0.02, "ab"), h(0.0, 0.02, "abcdef")];
        assert!(!timed(&v));
        spread(&mut v, 4.0);
        assert_eq!((v[0].end, v[1].start, v[1].end), (1.0, 1.0, 4.0));
    }
    #[test]
    fn requests_stay_on_this_mac() {
        let r = request(std::path::Path::new("/tmp/none.wav"), &["Sayram".into(), "赛里木湖".into()]);
        // SAFETY: property reads of a live request.
        let (here, marks, hint): (Bool, Bool, isize) =
            unsafe { (msg_send![&*r, requiresOnDeviceRecognition], msg_send![&*r, addsPunctuation], msg_send![&*r, taskHint]) };
        assert!(here.as_bool() && marks.as_bool() && hint == 1);
        // SAFETY: as above.
        let terms: Retained<NSArray<NSString>> = unsafe { msg_send![&*r, contextualStrings] };
        assert_eq!(terms.len(), 2);
    }
    /// What Cargo starts reads no permission, asks for none and listens to nothing; a process without a bundle cannot ask.
    #[test]
    fn a_test_asks_for_nothing() {
        assert!(can_ask().is_err());
        let r = crate::recogniser();
        assert_eq!((r.name().as_str(), r.access()), ("quiet", Access::NotAsked));
        assert!(r.can_ask().is_err() && r.ask(Box::new(|_| panic!("asked"))).is_err());
        let x = vec![0.0; 16000];
        for l in ["en", "zh-Hans", "ja"] {
            let l = Language::find(l).unwrap();
            assert_eq!((r.state(&l), r.installed(&l)), (State::NotAsked, State::NotAsked));
            let e = r.recognise(&Request { samples: &x, rate: 16000, start: 0.0, language: &l, hints: &[] }, &Ctl::NONE).unwrap_err();
            assert!(e.to_string().contains("not been allowed"), "{e}");
        }
        assert!(locales().iter().any(|l| l == "en-US"), "{:?}", locales());
    }
}
