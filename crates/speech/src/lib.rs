//! Speech for Pounce: what is said, when, by whom, and what is made of it. Everything runs on this Mac; nothing is sent or fetched.
//!
//! | Task | Entry points |
//! |---|---|
//! | May we listen, in which languages | [`recogniser`], [`Recogniser::state`], [`apple::ask`] |
//! | Which language it is | [`which::choose`] |
//! | Sound -> words | [`recognise::transcribe`], kept by [`store`] |
//! | Spelling of a transcript | [`text::respell`] |
//! | Words that are in no dictionary | [`spell`] |
//! | Words of a timeline, sentences, where to cut | [`timeline`] |
//! | Words -> captions, line breaks | [`captions::make`], [`breaks`] |
//! | Caption rules | [`rules::check`], [`rules::fix`] |
//! | Fillers, pauses | [`filler`] |
//! | Search | [`search`] |
//! | A written script -> the words that say it | [`paper`] |
//! | Who speaks | [`speakers`] |
//! | Text said by a voice, a voice turned into another | [`apple::voices`] (the system's), [`made`] (voices that a person gave) |
//!
//! `unsafe` exists only in [`apple`], the bindings of Speech and of the spell checker. The recogniser is replaced by a [`script::Script`] in tests:
//! everything else is plain arithmetic on words and samples, the same input gives the same result.
#![deny(unsafe_code)]

pub mod apple;
pub mod breaks;
pub mod captions;
pub mod filler;
pub mod language;
pub mod made;
pub mod paper;
pub mod recognise;
pub mod rules;
pub mod script;
pub mod search;
pub mod speakers;
pub mod spell;
pub mod store;
pub mod takes;
pub mod text;
pub mod timeline;
pub mod which;

pub use language::Language;
pub use recognise::{Access, Ctl, Heard, Recogniser, Request, State};

use std::sync::{Arc, Mutex};

static CHOSEN: Mutex<Option<Arc<dyn Recogniser>>> = Mutex::new(None);
/// The recogniser of this process: Apple's, or the script that `POUNCE_SPEECH_SCRIPT` names (tests and demonstrations without a microphone
/// permission; transcripts made with it say so in their source). What Cargo starts has one that neither reads a permission nor listens.
pub fn recogniser() -> Arc<dyn Recogniser> {
    let mut c = CHOSEN.lock().unwrap_or_else(|e| e.into_inner());
    c.get_or_insert_with(|| match std::env::var_os("POUNCE_SPEECH_SCRIPT").filter(|p| !p.is_empty()) {
        Some(p) => Arc::new(script::Script::read(std::path::Path::new(&p))),
        None if pn_base::person::is_of_cargo() => Arc::new(apple::Quiet),
        None => Arc::new(apple::Apple),
    })
    .clone()
}
/// Another one from now on (tests).
pub fn use_recogniser(r: Arc<dyn Recogniser>) {
    *CHOSEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(r)
}
