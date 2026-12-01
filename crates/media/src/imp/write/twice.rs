//! Whether the encoder of this Mac takes two passes of a movie: it is asked with a session that encodes nothing, once for every kind of movie, and what it
//! said is kept as long as the program runs. A session that has room for what a first pass finds may still refuse to begin (macOS 27.0.1: H.265 of ten bits,
//! -17691), so nothing but beginning one says it.
//!
//! What the program itself sets for speed and for clean cuts is left out where the encoder takes two passes only without it; what the person chose never is.
use super::encoder::{self, Encoder, Output};
use crate::WriterSettings;
use parking_lot::Mutex;
use pn_base::*;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

/// What was found out.
#[derive(Clone, Debug, PartialEq)]
pub enum TwoPasses {
    Takes,
    /// What the encoder said.
    Refuses(String),
    /// It could not be asked (yet), and why.
    NotAsked(String),
}
/// The answer, and whether the settings of the program stand in the way.
type Kept = (TwoPasses, bool);
/// What the program sets that the person did not choose, by the names of `Encoder::configure`.
pub const OWN: &[&str] = &["speed mode", "closed GOPs", "bit rate limit", "expected frame rate", "real-time mode"];
static KEPT: Mutex<BTreeMap<String, Kept>> = Mutex::new(BTreeMap::new());
static ASKING: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
type Said = Box<dyn Fn(&WriterSettings) -> TwoPasses + Send>;
static SAID: Mutex<Option<Said>> = Mutex::new(None);

/// Two movies of one key are one question (how many bits there are to share out is none: a person moves that all the time).
fn key(s: &WriterSettings) -> String {
    let c = encoder::coding(s);
    format!("{:?} {}x{} {} {:?} {} {} {} {:?} {} {:?}", s.codec, s.width, s.height, s.rate, s.profile, s.level, c.intra, c.b_frames, c.key_every, s.multi_pass, s.alpha)
}
/// What is known; with `wait` it is asked now, else by another thread, and what is known then is said when it is asked again.
pub fn two_passes(s: &WriterSettings, wait: bool) -> TwoPasses {
    if let Some(f) = &*SAID.lock() {
        return f(s);
    }
    let k = key(s);
    if let Some(x) = KEPT.lock().get(&k) {
        return x.0.clone();
    }
    if !wait {
        if ASKING.lock().insert(k.clone()) {
            let s = s.clone();
            sys::spawn("pn.media.ask", sys::Qos::Utility, move || {
                ask(&s);
                ASKING.lock().remove(&k);
            });
        }
        return TwoPasses::NotAsked("the encoder is being asked".into());
    }
    ask(s)
}
/// Whether the settings of the program are left out of a movie of two passes.
pub fn bare(s: &WriterSettings) -> bool {
    KEPT.lock().get(&key(s)).is_some_and(|x| x.1)
}
fn ask(s: &WriterSettings) -> TwoPasses {
    let (said, bare) = decide(|two, bare| session(s, two, bare));
    if !matches!(said, TwoPasses::NotAsked(_)) {
        logi!("media", "two passes of {}: {said:?}{}", key(s), if bare { ", without the settings of the program" } else { "" });
        KEPT.lock().insert(key(s), (said.clone(), bare));
    }
    said
}
/// Why a session could not be begun: nobody could ask, or the encoder said so.
#[derive(Debug)]
pub enum No {
    Now(String),
    Said(String),
}
/// What an encoder takes, by whether a session (two passes, without what the program sets) begins.
fn decide(mut begins: impl FnMut(bool, bool) -> std::result::Result<(), No>) -> Kept {
    let mut why = String::new();
    for bare in [false, true] {
        match begins(true, bare) {
            Ok(()) => return (TwoPasses::Takes, bare),
            Err(No::Now(e)) => return (TwoPasses::NotAsked(e), false),
            Err(No::Said(e)) => {
                if why.is_empty() {
                    why = e
                }
            }
        }
    }
    // (an encoder that begins nothing now says nothing about passes)
    match begins(false, false) {
        Ok(()) => (TwoPasses::Refuses(why), false),
        Err(No::Now(e) | No::Said(e)) => (TwoPasses::NotAsked(e), false),
    }
}
struct Nothing;
impl Output for Nothing {
    fn encoded(&self, _: std::result::Result<encoder::Encoded, i32>) {}
}
/// Begins a session and ends it; no picture goes into it.
pub fn session(s: &WriterSettings, two: bool, bare: bool) -> std::result::Result<(), No> {
    let turn = encoder::turn().map_err(|e| No::Now(format!("{e:#}")))?;
    let s = WriterSettings { two_passes: two, split: None, ..s.clone() };
    match Encoder::begin(&s, Arc::new(Nothing), turn, if bare { OWN } else { &[] }) {
        Ok(_) => Ok(()),
        Err(e) => {
            let e = format!("{e:#}");
            // (others have it: kVTVideoEncoderNotAvailableNowErr)
            Err(if e.contains("(-12915)") { No::Now(e) } else { No::Said(e) })
        }
    }
}
/// For tests of what is made of the answer: what the encoder says instead of being asked. None: it is asked again.
pub fn simulate_two_passes(f: Option<Said>) {
    *SAID.lock() = f
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AudioCodec, VideoCodec};
    /// What follows from what a session did: only an encoder that begins a pass and not two of them refuses two.
    #[test]
    fn what_an_encoder_takes_is_decided_by_what_it_begins() {
        let of = |as_it_is: Option<&str>, bare: Option<&str>, one: Option<&str>| {
            let mut asked = vec![];
            let got = decide(|two, b| {
                asked.push((two, b));
                let e = match (two, b) {
                    (true, false) => as_it_is,
                    (true, true) => bare,
                    _ => one,
                };
                match e {
                    None => Ok(()),
                    Some(x) if x.starts_with("now") => Err(No::Now(x.into())),
                    Some(x) => Err(No::Said(x.into())),
                }
            });
            (got, asked.len())
        };
        let refuses = |s: &str| (TwoPasses::Refuses(s.into()), false);
        let not = |s: &str| (TwoPasses::NotAsked(s.into()), false);
        assert_eq!(of(None, None, None), ((TwoPasses::Takes, false), 1));
        assert_eq!(of(Some("no"), None, None), ((TwoPasses::Takes, true), 2));
        assert_eq!(of(Some("no -17691"), Some("other"), None), (refuses("no -17691"), 3));
        // nothing begins, or others have the encoder: that is no answer
        assert_eq!(of(Some("no"), Some("no"), Some("nothing")), (not("nothing"), 3));
        assert_eq!(of(Some("now"), None, None), (not("now"), 1));
        assert_eq!(of(Some("no"), Some("now"), None), (not("now"), 2));
    }
    /// What could not be asked is not kept, and a file is written as it always was; one question for movies that are alike.
    #[test]
    fn an_encoder_that_cannot_be_asked_is_not_one_that_refuses() {
        let s = WriterSettings { codec: VideoCodec::Hevc10, width: 1920, height: 1080, bitrate: 8_000_000, two_passes: true, audio: AudioCodec::None, ..Default::default() };
        assert_eq!(key(&s), key(&WriterSettings { max_cll: 900.0, transfer: 16, metadata: vec![("title".into(), "x".into())], faststart: false, bitrate: 9_000_000, ..s.clone() }));
        for other in [
            WriterSettings { codec: VideoCodec::H264, ..s.clone() },
            WriterSettings { width: 3840, ..s.clone() },
            WriterSettings { all_intra: true, ..s.clone() },
            WriterSettings { b_frames: false, ..s.clone() },
            WriterSettings { gop_secs: 2.0, ..s.clone() },
            WriterSettings { multi_pass: true, ..s.clone() },
            WriterSettings { rate: FrameRate::new(25, 1), ..s.clone() },
        ] {
            assert_ne!(key(&s), key(&other));
        }
        if std::env::var("POUNCE_ENCODER_LOCK").is_ok_and(|p| p.starts_with("/nonexistent")) {
            // (a closed lid is asked about before the lock)
            let said = two_passes(&s, true);
            assert!(matches!(&said, TwoPasses::NotAsked(e) if e.contains("POUNCE_ENCODER_LOCK") || e.contains("the lid is closed")), "{said:?}");
            assert!(KEPT.lock().is_empty() && !bare(&s));
        }
    }
    /// `out-encoder-advanced`, two passes: what this Mac says of every codec, asked as a render asks it, and that a session begins exactly where the answer
    /// says so (no picture is encoded here). Printed too: which of the settings of the program stands in the way, alone.
    #[test]
    #[ignore = "uses the hardware encoder"]
    fn what_this_mac_says_of_two_passes() {
        use VideoCodec::*;
        let mut takes = 0;
        for codec in [H264, Hevc, Hevc10, Hevc42210] {
            for (w, h) in [(1920, 1080), (3840, 2160)] {
                let s = WriterSettings { codec, width: w, height: h, rate: FrameRate::new(25, 1), bitrate: 8_000_000, two_passes: true, audio: AudioCodec::None, ..Default::default() };
                let said = two_passes(&s, true);
                println!("{codec:?} {w}x{h}: {said:?}, without the settings of the program: {}", bare(&s));
                assert!(!matches!(said, TwoPasses::NotAsked(_)), "{codec:?} {w}x{h}: {said:?}");
                for one in OWN {
                    let r = Encoder::begin(&s, Arc::new(Nothing), encoder::turn().unwrap(), std::slice::from_ref(one)).map(|_| ());
                    println!("    without {one}: {}", r.map_or_else(|e| format!("{e:#}"), |_| "begins".into()));
                }
                let begun = Encoder::new(&s, Arc::new(Nothing));
                assert_eq!(begun.is_ok(), said == TwoPasses::Takes, "{codec:?} {w}x{h}: {said:?}");
                takes += usize::from(begun.is_ok());
                // a look ahead and two passes do not go together: the mode of quality is asked for and begins all the same
                if said == TwoPasses::Takes {
                    let both = WriterSettings { multi_pass: true, ..s };
                    assert_eq!(two_passes(&both, true), TwoPasses::Takes, "{codec:?} {w}x{h} with the mode of quality");
                }
            }
        }
        println!("{takes} of 8 take two passes");
    }
}
