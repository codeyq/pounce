//! The person's word about the voices of real people, kept on this Mac outside of every film (aud-voice-tools): the book `Voices.json` of Pounce's own
//! folder. Only the person at this Mac writes it, with their own hand (`decisions::by_hand`): no agent, no program of the command line, no film.
//!
//! - **The last word counts**, in the order in which they were said here: never by the time that a record claims.
//! - **A no holds everywhere**: in every film, copy, backup and version, until the person says yes again here. A word that was taken back holds like it.
//! - **A yes is for the film it was said in.** In a film in which nothing was said about the voice on this Mac, its own records decide, as they do where
//!   this Mac has no word about the voice at all: a yes for one film is none for another.
//! - **A voice is what it is made of** (the SHA-256 of its numbers), whatever its package and the person in it are called; it is known by its name too. Of two
//!   people whose voice it is said to be, the yes of one is no yes of the other.
//!
//! Films carry their records for other Macs, with the last word of this one (`in_film`, whenever a film is written). A book that cannot be read is no
//! permission: no voice of a real person is used until it can.
use crate::decisions::{by_hand, deciding, same_person};
use crate::model::*;
use parking_lot::Mutex;
use pn_base::*;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Said {
    Yes,
    No,
    /// A yes was taken back, and nothing was said since.
    TakenBack,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Word {
    /// Whose voice.
    pub who: String,
    pub said: Said,
    /// The day, as the person wrote it.
    #[serde(default)]
    pub when: String,
    #[serde(default, rename = "for")]
    pub purpose: String,
    /// The voice that it is about (the id of its package); "" = every one of theirs.
    #[serde(default)]
    pub voice: String,
    /// What the voices are made of that it is about, as far as it is known here: SHA-256 of their numbers.
    #[serde(default)]
    pub made_of: Vec<String>,
    /// The film in which it was said.
    #[serde(default)]
    pub film: String,
    /// When it was written down, for people to read: the order of the book decides.
    #[serde(default)]
    pub written: i64,
}
#[derive(Default, Serialize, Deserialize)]
struct Book {
    words: Vec<Word>,
}
/// A voice that is asked about.
#[derive(Clone, Copy, Debug, Default)]
pub struct Voice<'a> {
    /// Whose it says it is.
    pub who: &'a str,
    pub id: &'a str,
    pub made_of: &'a str,
}
impl Word {
    fn made_of(&self, v: &Voice) -> bool {
        !v.made_of.is_empty() && self.made_of.iter().any(|m| m.eq_ignore_ascii_case(v.made_of))
    }
    fn named(&self, v: &Voice) -> bool {
        !v.who.is_empty() && same_person(&self.who, v.who) && (self.voice.is_empty() || self.voice == v.id)
    }
}
fn file() -> PathBuf {
    support_path().join("Voices.json")
}
/// Every word, in the order in which they were said; read again when the book is another one.
pub fn words() -> Result<Arc<Vec<Word>>> {
    static KEPT: Mutex<Option<(PathBuf, Seen, Arc<Vec<Word>>)>> = Mutex::new(None);
    let f = file();
    let Some(now) = Seen::of(&f) else { return Ok(Default::default()) };
    if let Some(k) = KEPT.lock().as_ref().filter(|k| k.0 == f && k.1 == now) {
        return Ok(k.2.clone());
    }
    let read = || -> Result<Book> { Ok(serde_json::from_slice(&std::fs::read(&f)?)?) };
    let b = read().with_context(|| format!("what the person said about voices on this Mac cannot be read ({}): no voice of a real person is used until it can. Nothing was made", f.display()))?;
    let v = Arc::new(b.words);
    *KEPT.lock() = Some((f, now, v.clone()));
    Ok(v)
}
fn add(w: Word) -> Result<()> {
    static ONE: Mutex<()> = Mutex::new(());
    ensure!(by_hand(), "what is said about voices is kept on this Mac by the person alone");
    let _one = ONE.lock();
    let mut b = Book { words: words()?.to_vec() };
    b.words.push(w);
    let f = support_dir().join("Voices.json");
    write_atomic(&f, &serde_json::to_vec_pretty(&b)?).context("what was said about the voice could not be kept on this Mac")
}
/// The last word about a voice: of everybody who is spoken of as the one whose voice it is (by what it is made of, or by the name that it has), the last one
/// each, and a refusal before a yes: nobody speaks for another, whatever a package says whose voice it is.
fn last<'a>(all: &'a [Word], v: &Voice) -> Option<&'a Word> {
    let mut each: Vec<&Word> = vec![];
    for w in all.iter().rev().filter(|w| w.made_of(v) || w.named(v)) {
        if !each.iter().any(|x| same_person(&x.who, &w.who)) {
            each.push(w)
        }
    }
    each.iter().find(|w| w.said != Said::Yes).or(each.first()).copied()
}
fn decided<'a>(all: &'a [Word], film: &str, v: &Voice) -> Option<&'a Word> {
    last(all, v).filter(|w| w.said != Said::Yes || all.iter().any(|x| x.film == film && (x.made_of(v) || x.named(v))))
}
/// The word of this Mac that decides in this film (its uuid) whether the voice may be used; None: the records of the film do.
pub fn decides(film: &str, v: &Voice) -> Result<Option<Word>> {
    Ok(decided(&words()?, film, v).cloned())
}
fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}
/// A word as the person says it now in a film with the record `c`. `made_of`: the voices on this Mac that it is about, and those that were known before.
fn word(film: &str, c: &Consent, said: Said, made_of: &[String]) -> Result<Word> {
    let mut of: Vec<String> = made_of.iter().map(|m| m.to_lowercase()).collect();
    for w in words()?.iter().filter(|w| same_person(&w.who, &c.who) && (c.voice.is_empty() || w.voice == c.voice)) {
        of.extend(w.made_of.iter().cloned())
    }
    of.sort();
    of.dedup();
    Ok(Word { who: c.who.clone(), said, when: c.when.clone(), purpose: c.purpose.clone(), voice: c.voice.clone(), made_of: of, film: film.into(), written: now() })
}
/// The person wrote this record into a film. `made_of`: what the voices on this Mac are made of that it is about.
pub fn said(p: &Project, c: &Consent, made_of: &[String]) -> Result<()> {
    add(word(&p.uuid, c, if c.agreed { Said::Yes } else { Said::No }, made_of)?)
}
/// The person took this record out of a film, whose records are as `p` has them now. A yes that is taken out is taken back; a no, where it was the last
/// word and was said in this film: what the film says of the person without it counts again. A no that was said in another film stays.
pub fn taken_out(p: &Project, c: &Consent) -> Result<()> {
    let of = |x: &Consent| same_person(&x.who, &c.who);
    let yes = deciding(&p.consents, |x| of(x) && (x.voice.is_empty() || x.voice == c.voice)).is_some_and(|x| x.agreed);
    let here = words()?.iter().rfind(|w| same_person(&w.who, &c.who) && w.voice == c.voice).is_some_and(|w| w.said != Said::Yes && w.film == p.uuid);
    if if c.agreed { yes } else { !here } {
        return Ok(());
    }
    add(word(&p.uuid, c, Said::TakenBack, &[])?)?;
    if c.agreed {
        return Ok(());
    }
    let mut left: Vec<&Consent> = p.consents.iter().filter(|x| of(x) && (x.voice.is_empty() || c.voice.is_empty() || x.voice == c.voice)).collect();
    left.sort_by_key(|x| x.written);
    left.into_iter().try_for_each(|x| said(p, x, &[]))
}
/// The person went in the history over steps that wrote records down or took them back (`decisions::ACTS`): one of them, from `a` to `b`.
pub(crate) fn moved(a: &Project, b: &Project) {
    for c in a.consents.iter().filter(|c| !b.consents.iter().any(|x| x.id == c.id)) {
        if let Err(e) = taken_out(b, c) {
            logw!("voices", "{e:#}")
        }
    }
    for c in b.consents.iter().filter(|c| !a.consents.iter().any(|x| x.id == c.id)) {
        if let Err(e) = said(b, c, &[]) {
            logw!("voices", "{e:#}")
        }
    }
}
/// A film as it is written: of the people of whom it has records, with the last word of this Mac where its records say another one. Nothing about people
/// of whom it says nothing, and nothing of what was said in another film but that it was a no.
pub fn in_film(p: &Project) -> Cow<'_, Project> {
    if p.consents.is_empty() {
        return Cow::Borrowed(p);
    }
    let all = match words() {
        Ok(w) => w,
        Err(e) => {
            logw!("voices", "{e:#}");
            return Cow::Borrowed(p);
        }
    };
    let mut q = Cow::Borrowed(p);
    let mut seen: Vec<(&str, &str)> = vec![];
    for w in all.iter() {
        if seen.iter().any(|s| same_person(s.0, &w.who) && s.1 == w.voice) {
            continue;
        }
        seen.push((&w.who, &w.voice));
        let of = |c: &Consent| same_person(&c.who, &w.who) && (c.voice.is_empty() || c.voice == w.voice);
        let Some(d) = decided(&all, &p.uuid, &Voice { who: &w.who, id: &w.voice, made_of: "" }) else { continue };
        let Some(own) = deciding(&q.consents, of).cloned() else { continue };
        match d.said {
            Said::TakenBack => {
                while let Some(i) = deciding(&q.consents, of).filter(|c| c.agreed).map(|c| c.id) {
                    q.to_mut().consents.retain(|c| c.id != i)
                }
            }
            _ if own.agreed != (d.said == Said::Yes) => {
                let p = q.to_mut();
                let (id, written) = (p.new_id(), crate::decisions::after_all(p, d.written));
                p.consents.push(Consent { id, agreed: d.said == Said::Yes, when: d.when.clone(), voice: w.voice.clone(), written_by: "person".into(), written, ..own })
            }
            _ => {}
        }
    }
    q
}
#[cfg(test)]
mod tests {
    use super::*;
    fn rec(id: Id, who: &str, agreed: bool) -> Consent {
        Consent { id, who: who.into(), agreed, when: "2026-12-01".into(), purpose: "x".into(), written_by: "person".into(), written: 100 + id as i64, ..Default::default() }
    }
    fn film(uuid: &str, consents: Vec<Consent>) -> Project {
        Project { uuid: uuid.into(), next_id: 50, consents, ..Default::default() }
    }
    const ANN: Voice = Voice { who: "Ann", id: "ann.voice", made_of: "aa" };
    fn at(film: &str, v: &Voice) -> Option<Said> {
        decides(film, v).unwrap().map(|w| w.said)
    }
    /// The order of the book decides; a no holds in every film, a yes in the film it was said in; a voice is what it is made of.
    #[test]
    fn the_last_word_on_this_mac() {
        let _home = Home::new();
        assert_eq!(at("f", &ANN), None);
        said(&film("f", vec![]), &Consent { written: i64::MAX, ..rec(1, "ann", true) }, &["AA".into()]).unwrap();
        assert_eq!((at("f", &ANN), at("g", &ANN)), (Some(Said::Yes), None));
        said(&film("f", vec![]), &rec(2, "Ann", false), &[]).unwrap();
        // (what it is made of was known before)
        for v in [ANN, Voice { who: "", id: "other", made_of: "aa" }, Voice { who: "Bo", id: "ann.voice", made_of: "aA" }, Voice { made_of: "bb", ..ANN }] {
            assert_eq!((at("f", &v), at("g", &v)), (Some(Said::No), Some(Said::No)), "{v:?}");
        }
        assert_eq!(at("f", &Voice { who: "Bo", id: "bo.voice", made_of: "cc" }), None);
        // another's yes, by the name that a package says, does not stand before what the voice is made of
        said(&film("f", vec![]), &rec(3, "Bo", true), &["cc".into()]).unwrap();
        assert_eq!(at("f", &Voice { who: "Bo", id: "bo.voice", made_of: "aa" }), Some(Said::No));
        // yes again, in another film: there, and where it was spoken of on this Mac before
        said(&film("g", vec![]), &rec(4, "Ann", true), &["aa".into()]).unwrap();
        assert_eq!((at("f", &ANN), at("g", &ANN), at("h", &ANN)), (Some(Said::Yes), Some(Said::Yes), None));
        // nobody else writes it
        for who in ["agent:x", "cli"] {
            assert!(crate::acting_as(who, || said(&film("f", vec![]), &rec(5, "Ann", true), &[])).is_err(), "{who}");
        }
        assert_eq!(words().unwrap().len(), 4);
        // what cannot be read is no permission
        std::fs::write(file(), "{").unwrap();
        assert!(decides("f", &ANN).is_err() && said(&film("f", vec![]), &rec(6, "Ann", true), &[]).is_err());
    }
    #[test]
    fn what_is_taken_out_of_a_film() {
        let _home = Home::new();
        let (yes, no) = (rec(1, "Ann", true), rec(2, "Ann", false));
        let f = |c: &[&Consent]| film("f", c.iter().map(|c| (*c).clone()).collect());
        said(&f(&[&yes]), &yes, &["aa".into()]).unwrap();
        said(&f(&[&yes, &no]), &no, &[]).unwrap();
        // the no that was the last word, taken out of the film in which it was said: the yes counts again
        taken_out(&f(&[&yes]), &no).unwrap();
        assert_eq!(at("f", &ANN), Some(Said::Yes));
        taken_out(&f(&[]), &yes).unwrap();
        assert_eq!((at("f", &ANN), at("g", &ANN)), (Some(Said::TakenBack), Some(Said::TakenBack)));
        // a no of another film stays, whatever is taken out here
        said(&film("g", vec![no.clone()]), &no, &[]).unwrap();
        taken_out(&f(&[&yes]), &no).unwrap();
        assert_eq!(at("f", &ANN), Some(Said::No));
    }
    /// What is written of a film has the last word of this Mac, of the people that it names.
    #[test]
    fn a_film_is_written_with_the_last_word() {
        let _home = Home::new();
        let of = |p: &Project| in_film(p).consents.iter().map(|c| (c.who.clone(), c.agreed, c.purpose.clone())).collect::<Vec<_>>();
        let old = film("f", vec![Consent { written: 1 << 40, ..rec(1, "Ann", true) }]);
        assert!(matches!(in_film(&old), Cow::Borrowed(_)));
        said(&film("g", vec![]), &Consent { purpose: "a secret film".into(), ..rec(1, "Ann", false) }, &[]).unwrap();
        said(&film("g", vec![]), &rec(2, "Bo", false), &[]).unwrap();
        assert_eq!(of(&old), [("Ann".to_string(), true, "x".to_string()), ("Ann".into(), false, "x".into())]);
        let q = in_film(&old).into_owned();
        assert_eq!(deciding(&q.consents, |_| true).map(|c| c.agreed), Some(false), "{:?}", q.consents);
        assert!(crate::validate::validate(&q).is_empty() && q.next_id > 50 && of(&q) == of(&old));
        // a film that says nothing of people says nothing
        assert!(of(&film("h", vec![])).is_empty());
        // said again in that film: yes; taken back: no yes is left
        said(&old, &rec(3, "Ann", true), &[]).unwrap();
        assert_eq!(of(&q).last().map(|x| x.1), Some(true));
        taken_out(&film("f", vec![]), &rec(3, "Ann", true)).unwrap();
        assert!(of(&old).is_empty());
    }
}
