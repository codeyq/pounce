//! Story: what footage and music are like, and cuts that follow from it. Everything here *proposes*: facts, cut lists with the reason for every
//! cut, and judgements of a cut by numbers. Applying a proposal is the job of the commands.
//!
//! | Task | Entry points |
//! |---|---|
//! | What every shot is like | [`facts::analyze`], kept on disk by [`facts::Shelf`] |
//! | Beats, bars and sections of music | [`music::analyze`] |
//! | Montage to music | [`montage::plan`] |
//! | Rough cut from what is said | [`rough::plan`] |
//! | Key moments of long footage | [`moments::plan`] |
//! | How good is a cut | [`judge::judge`] |
//! | A picture that stands for a film | [`cover::see`], [`cover::choose`] |
//! | Footage by words or by example | [`find::search`] |
//! | Workflows as data | [`recipe::Recipe`] |
//!
//! # Conventions
//! * Deterministic: same facts, same options, same seed, same result. Ties are broken by the seed, never by the order of a hash table.
//! * Nothing leaves the machine and no model is asked: what is measured on this Mac decides, by rules that are written here.
//! * Source times are seconds of the media; frames of a plan are frames of the timeline it is for.
#![forbid(unsafe_code)]

pub mod cover;
pub mod facts;
pub mod find;
pub mod horizon;
pub mod judge;
pub mod lexicon;
pub mod moments;
pub mod montage;
pub mod music;
pub mod pace;
pub mod plan;
pub mod recipe;
pub mod rough;
mod seed;
pub mod shorts;
