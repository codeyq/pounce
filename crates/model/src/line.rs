//! The line of a film: every state that Pounce wrote into it or replaced there, in the file `line` of its folder of states. What turns states out of the
//! folder leaves the line as it is: what a film held once is known however often it was saved since.
//!
//! Lines of text: `begun <number> <hash>` (what the film was when the folder was made: perhaps a copy of another one), `<number> <hash>` for each state,
//! `at <volume> <path>` (where it lies: again now and then), `?` (here states are missing: a version of Pounce that writes none, another program), and
//! `from` (what stands before it was another file's: the folder was copied along, or came from elsewhere).
use crate::saves::{Film, Of, Seen};
use pn_base::*;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const LINE: &str = "line";
/// So long at most, bytes: more than four thousand states.
const LONG: u64 = 128 << 10;
/// And so many of its lines stay then.
const STAY: usize = 3000;
/// What a save reads of it.
const TAIL: u64 = 1024;

#[derive(Clone, Debug, Default)]
pub(crate) struct Line {
    pub begun: Option<Seen>,
    /// And whether they were another file's.
    pub states: Vec<(Seen, bool)>,
    /// `begun` was another file's.
    pub inherited: bool,
    /// Something is missing.
    pub gap: bool,
    /// The volume and the path.
    pub at: Option<(String, PathBuf)>,
}
fn seen(l: &str) -> Option<Seen> {
    let (i, h) = l.split_once(' ')?;
    Some(Seen { ino: i.parse().ok()?, hash: u64::from_str_radix(h, 16).ok().filter(|_| h.len() == 16)? })
}
fn parse(text: &str) -> Line {
    let mut o = Line::default();
    for l in text.lines() {
        if let Some(s) = l.strip_prefix("begun ").and_then(seen) {
            (o.begun, o.inherited) = (Some(s), false)
        } else if let Some((v, p)) = l.strip_prefix("at ").and_then(|l| l.split_once(' ')) {
            o.at = Some((v.into(), p.into()))
        } else if l == "from" {
            o.inherited = true;
            o.states.iter_mut().for_each(|s| s.1 = true)
        } else if let Some(s) = seen(l) {
            o.states.push((s, false))
        } else {
            // also what was not written to its end
            o.gap = true
        }
    }
    o
}
fn place(film: &Path) -> (String, PathBuf) {
    (sys::volume(film).unwrap_or_else(|| "-".into()), film.into())
}
impl Line {
    /// What is known of a folder; of one that has none what the folder says itself.
    pub fn of(dir: &Path, o: Option<&Of>) -> Line {
        match pn_base::bounded::text(&dir.join(LINE), pn_base::bounded::DOCUMENT) {
            Ok(t) => parse(&t),
            // (what cannot be read may say anything)
            Err(e) => {
                let l = Line::without(dir, o);
                Line { gap: l.gap || e.kind() != std::io::ErrorKind::NotFound, ..l }
            }
        }
    }
    fn without(dir: &Path, o: Option<&Of>) -> Line {
        let begun = o.and_then(|o| o.begun);
        // just made
        if let (Some(b), Some(o)) = (begun, o)
            && o.seen == [b]
        {
            return Line { begun, ..Default::default() };
        }
        let all = std::fs::read_dir(dir).map(|v| v.flatten().map(|e| e.path()).filter(|f| f.extension().is_some_and(|x| x == "pounce")).collect::<Vec<_>>());
        let none = all.as_ref().is_ok_and(|v| v.is_empty());
        let states = all.into_iter().flatten().filter_map(|f| Some(Seen { ino: 0, hash: hash64(&pn_base::bounded::read(&f, pn_base::bounded::PROJECT).ok()?, 0) }));
        let states = states.chain(o.into_iter().flat_map(|o| o.seen.iter().rev().copied())).map(|s| (s, false)).collect();
        Line { begun, states, gap: o.is_some() || !none, ..Default::default() }
    }
    pub fn is_at(&self, film: &Path) -> bool {
        // (a place has more than one spelling: a linked folder)
        self.at.as_ref().is_some_and(|a| *a == place(film) || a.0 == place(film).0 && crate::guard::same(&a.1, film))
    }
    /// The film held this, whatever its number was.
    pub fn has(&self, hash: u64) -> bool {
        self.states.iter().any(|s| s.0.hash == hash)
    }
}
/// When it was written last.
pub(crate) fn written(dir: &Path) -> Option<std::time::SystemTime> {
    let at = |n: &str| std::fs::metadata(dir.join(n)).and_then(|m| m.modified()).ok();
    at(LINE).max(at(crate::saves::OF))
}
/// The folder was just made, for this film.
pub(crate) fn begin(dir: &Path, film: &Path, s: Seen) {
    let (v, p) = place(film);
    let _ = std::fs::write(dir.join(LINE), format!("begun {}\nat {v} {}\n", s.text(), p.display()));
    fault::step("line");
}
/// The film holds `now`, and held `was`. `same`: it is the file that the folder was of. (`before`: what the folder said until now.)
pub(crate) fn add(dir: &Path, film: &Film, before: Option<&Of>, now: Seen, was: Option<Seen>, same: bool) {
    let f = dir.join(LINE);
    let tail = match tail(&f) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // of a version before: what can be known of what it did. Of a folder in which nothing is yet the film's first save made it (an agent's)
            let l = Line::without(dir, before);
            let begun = l.begun.or(was.filter(|w| !l.gap && *w != now));
            let mut t: String = begun.map_or(String::new(), |s| format!("begun {}\n", s.text()));
            if l.gap {
                t.push_str("?\n");
                l.states.iter().for_each(|s| t.push_str(&format!("{}\n", s.0.text())))
            }
            t
        }
        Err(_) => return,
    };
    let new = std::fs::symlink_metadata(&f).is_err();
    let mut add = if new { tail.clone() } else { String::new() };
    if !new && !tail.is_empty() && !tail.ends_with('\n') {
        // (a process died while it wrote)
        add.push('\n')
    }
    let l = parse(&tail);
    let all: Vec<Seen> = l.begun.into_iter().chain(l.states.iter().map(|s| s.0)).collect();
    if !same && !new && !Line::of(dir, before).is_at(film.path) {
        add.push_str("from\n")
    }
    if l.at.as_ref() != Some(&place(film.path)) && film.path.to_str().is_some_and(|p| !p.contains('\n')) {
        let (v, p) = place(film.path);
        add.push_str(&format!("at {v} {}\n", p.display()))
    }
    if let Some(w) = was.filter(|w| *w != now && !all.contains(w)) {
        // (the same content under another number is the same state: a service that writes the file anew)
        let known = || all.iter().any(|s| s.hash == w.hash) || pn_base::bounded::text(&f, pn_base::bounded::DOCUMENT).is_ok_and(|t| { let l = parse(&t); l.has(w.hash) || l.begun.is_some_and(|b| b.hash == w.hash) });
        if !known() {
            add.push_str("?\n")
        }
        add.push_str(&format!("{}\n", w.text()))
    }
    if !all.contains(&now) {
        add.push_str(&format!("{}\n", now.text()))
    }
    if add.is_empty() {
        return;
    }
    // (a pipe that has its name is nothing to write into)
    if std::fs::symlink_metadata(&f).is_ok_and(|m| !m.is_file()) {
        return;
    }
    let _ = std::fs::File::options().append(true).create(true).open(&f).and_then(|mut x| x.write_all(add.as_bytes()));
    fault::step("line");
    if std::fs::metadata(&f).is_ok_and(|m| m.len() > LONG) {
        shorten(&f)
    }
}
fn tail(f: &Path) -> std::io::Result<String> {
    let (mut x, n) = pn_base::bounded::open(f)?;
    x.seek(SeekFrom::Start(n.saturating_sub(TAIL)))?;
    let mut b = vec![];
    x.read_to_end(&mut b)?;
    let t = String::from_utf8_lossy(&b).into_owned();
    // (a line that was cut begins somewhere)
    Ok(if n > TAIL { t.split_once('\n').map_or(String::new(), |x| x.1.into()) } else { t })
}
/// What the film held while there was work on it, as work is compared with it (`unsaved::state`).
const HELD: &str = "held";
pub(crate) fn held(dir: &Path, states: impl Iterator<Item = [u64; 2]>) {
    let f = dir.join(HELD);
    let was = pn_base::bounded::text(&f, pn_base::bounded::DOCUMENT).unwrap_or_default();
    let new: Vec<String> = states.map(|s| format!("{:016x}{:016x}", s[0], s[1])).filter(|s| !was.lines().any(|l| l == s)).collect();
    if new.is_empty() {
        return;
    }
    let keep = was.lines().skip(was.lines().count().saturating_sub(4000)).map(String::from);
    let text: String = keep.chain(new).map(|l| l + "\n").collect();
    let part = f.with_extension("part");
    let _ = std::fs::write(&part, text).and_then(|()| std::fs::rename(&part, &f));
}
pub(crate) fn has_held(dir: &Path, s: [u64; 2]) -> bool {
    let s = format!("{:016x}{:016x}", s[0], s[1]);
    pn_base::bounded::text(&dir.join(HELD), pn_base::bounded::DOCUMENT).is_ok_and(|t| t.lines().any(|l| l == s))
}
/// The beginning and the last ones stay.
fn shorten(f: &Path) {
    let Ok(t) = pn_base::bounded::text(f, pn_base::bounded::DOCUMENT) else { return };
    let lines: Vec<&str> = t.lines().collect();
    let head = lines.first().filter(|l| l.starts_with("begun ")).map_or(String::new(), |l| format!("{l}\n"));
    let from = if lines.iter().rev().take(STAY).any(|l| *l == "from") || !lines.contains(&"from") { "" } else { "from\n" };
    let text = format!("{head}{from}?\n{}\n", lines[lines.len().saturating_sub(STAY)..].join("\n"));
    let part = f.with_extension("part");
    let _ = std::fs::write(&part, text).and_then(|()| std::fs::rename(&part, f));
    fault::step("line");
}
