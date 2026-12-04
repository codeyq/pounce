//! NSSpellChecker of AppKit; one call at a time, its objects live inside of it.
use crate::spell::{Miss, Speller};
use objc2::rc::{Retained, autoreleasepool};
use objc2::{class, msg_send};
use objc2_foundation::{NSArray, NSRange, NSString};
use std::sync::Mutex;

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}

/// The checker of macOS.
pub struct Apple;
fn one_at_a_time() -> &'static Mutex<()> {
    static M: Mutex<()> = Mutex::new(());
    &M
}
impl Speller for Apple {
    fn languages(&self) -> Vec<String> {
        let _g = one_at_a_time().lock().unwrap_or_else(|e| e.into_inner());
        autoreleasepool(|_| {
            // SAFETY: the shared checker is there for the life of the process; the list is retained while it is read.
            unsafe {
                let c: Option<Retained<objc2::runtime::AnyObject>> = msg_send![class!(NSSpellChecker), sharedSpellChecker];
                let Some(c) = c else { return vec![] };
                let l: Option<Retained<NSArray<NSString>>> = msg_send![&c, availableLanguages];
                l.map_or(vec![], |l| l.iter().map(|s| s.to_string()).collect())
            }
        })
    }
    fn check(&self, text: &str, language: &str) -> Vec<Miss> {
        let _g = one_at_a_time().lock().unwrap_or_else(|e| e.into_inner());
        autoreleasepool(|_| {
            let (s, l) = (NSString::from_str(text), NSString::from_str(language));
            let units: Vec<u16> = text.encode_utf16().collect();
            // characters in front of a place that is counted in UTF-16
            let chars = |at: usize| char::decode_utf16(units[..at.min(units.len())].iter().copied()).count();
            let mut out = vec![];
            // SAFETY: as above; ranges that come back are checked against the text before they are used.
            unsafe {
                let c: Option<Retained<objc2::runtime::AnyObject>> = msg_send![class!(NSSpellChecker), sharedSpellChecker];
                let Some(c) = c else { return out };
                let mut at = 0isize;
                while (at as usize) < units.len() {
                    let r: NSRange = msg_send![&c, checkSpellingOfString: &*s, startingAt: at, language: &*l, wrap: false, inSpellDocumentWithTag: 0isize, wordCount: std::ptr::null_mut::<isize>()];
                    if r.length == 0 || r.location >= units.len() || r.location + r.length > units.len() || (r.location as isize) < at {
                        break;
                    }
                    let g: Option<Retained<NSArray<NSString>>> = msg_send![&c, guessesForWordRange: r, inString: &*s, language: &*l, inSpellDocumentWithTag: 0isize];
                    out.push(Miss {
                        from: chars(r.location),
                        to: chars(r.location + r.length),
                        word: String::from_utf16_lossy(&units[r.location..r.location + r.length]),
                        guesses: g.map_or(vec![], |g| g.iter().take(5).map(|s| s.to_string()).collect()),
                    });
                    at = (r.location + r.length) as isize
                }
            }
            out
        })
    }
}
/// Languages that the person at this Mac reads, the first one first.
pub fn preferred() -> Vec<String> {
    autoreleasepool(|_| {
        // SAFETY: class method without arguments that returns a list of texts.
        let l: Option<Retained<NSArray<NSString>>> = unsafe { msg_send![class!(NSLocale), preferredLanguages] };
        l.map_or(vec![], |l| l.iter().map(|s| s.to_string()).collect())
    })
}
