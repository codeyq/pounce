//! Whose work that is in no file is, among the films of one identity (docs/PROJECT_FORMAT.md, "Whose it is": the table). One question, one answer: of the
//! films that there are the work is of the one that fits best.
use crate::identity::identity;
use crate::saves::{self, Film};
use pn_base::*;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Whose {
    This,
    Another,
    /// It can be, and so can others: nobody can tell.
    Unknown,
}
/// What work says of the film that it was begun from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Begun {
    /// The volume by its own identity, or as the system called it (versions before).
    pub volume: Option<String>,
    pub dev: Option<u64>,
    pub number: Option<u64>,
    /// What the film held.
    pub hash: Option<u64>,
    pub how: How,
}
/// What was opened.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub enum How {
    #[default]
    Film,
    /// An older state in its place, or brought back into it: what the film held is not what the work was made from.
    Older,
    Restored,
    /// A thing that is kept, as a copy.
    Copy,
}
const HOW: [(How, &str); 4] = [(How::Film, "film"), (How::Older, "older"), (How::Restored, "restored"), (How::Copy, "copy")];
impl Begun {
    /// The film as it is now.
    pub(crate) fn of(film: &Path, how: How) -> Option<Begun> {
        let m = std::fs::metadata(film).ok()?;
        Some(Begun { volume: sys::volume(film), dev: Some(m.dev()), number: Some(m.ino()), hash: Some(hash64(&pn_base::bounded::read(film, pn_base::bounded::PROJECT).ok()?, 0)), how })
    }
    pub(crate) fn header(&self) -> serde_json::Value {
        let how = HOW.iter().find(|h| h.0 == self.how).map_or("", |h| h.1);
        serde_json::json!({"volume": self.volume, "number": self.number, "hash": self.hash.map(|h| format!("{h:016x}")), "how": how})
    }
    /// From the header of work, also of versions before.
    pub(crate) fn read(j: &serde_json::Value) -> Begun {
        let hash = |v: &serde_json::Value| v.as_str().and_then(|h| u64::from_str_radix(h, 16).ok());
        let file = j["file"].as_array().and_then(|a| Some((a.first()?.as_u64()?, a.get(1)?.as_u64()?)));
        let f = &j["from"];
        if !f.is_object() {
            return Begun { volume: None, dev: file.map(|f| f.0), number: file.map(|f| f.1), hash: hash(&j["base"]), how: How::Film };
        }
        let how = HOW.iter().find(|h| f["how"] == h.1).map_or(How::Film, |h| h.0);
        Begun { volume: f["volume"].as_str().map(String::from), dev: file.map(|f| f.0), number: f["number"].as_u64(), hash: hash(&f["hash"]), how }
    }
    /// The number that counts on the volume of a file.
    fn number_on(&self, volume: Option<&str>, dev: u64) -> Option<u64> {
        let same = match (&self.volume, self.dev) {
            (Some(v), _) => volume == Some(v),
            (None, Some(d)) => volume.is_some() && d == dev,
            (None, None) => false,
        };
        self.number.filter(|n| same && *n != 0)
    }
}
#[derive(Clone, Copy, Debug)]
pub struct From<'a> {
    pub uuid: &'a str,
    /// The place.
    pub path: &'a Path,
    pub begun: &'a Begun,
}
/// How well a film fits (the rows a to f of the table, the best last).
#[derive(Copy, Clone, Debug, PartialEq, PartialOrd)]
enum Fit {
    Another,
    Unknown,
    Copy,
    Hash,
    Pair,
    Number,
}
#[derive(Clone, Debug)]
struct Candidate {
    film: PathBuf,
    fit: Fit,
    place: bool,
    /// A folder there has the line, but is not the one of this film; or it is a copy of another one that has it.
    stranger: bool,
    /// It lies on another volume: it may be the file, moved there.
    far: bool,
    /// Its number says that it is another file, and nothing says that the film goes on in it.
    other: bool,
}
pub(crate) fn in_trash(f: &Path) -> bool {
    f.components().any(|c| matches!(c.as_os_str().to_str(), Some(".Trash" | ".Trashes")))
}
impl From<'_> {
    /// (By its path: a library that was brought to another Mac has other volumes and other numbers.)
    fn is_place(&self, film: &Path) -> bool {
        film == self.path || crate::guard::same(film, self.path)
    }
    /// The file that has the number, wherever it is.
    fn by_number(&self) -> Option<PathBuf> {
        let there = self.path.ancestors().find_map(|p| std::fs::metadata(p).ok())?;
        let dev = match &self.begun.volume {
            Some(v) => (sys::volume(self.path).as_ref() == Some(v)).then(|| there.dev())?,
            None => self.begun.dev?,
        };
        sys::file_by_number(dev, self.begun.number?).filter(|f| identity(f).is_some_and(|i| i.0 == self.uuid))
    }
    fn is_far(&self, film: &Path) -> bool {
        sys::volume(film) != self.begun.volume.clone().or_else(|| sys::volume(self.path))
    }
    /// The place may hold a film that nobody can look at.
    fn hidden(&self) -> bool {
        identity(self.path).is_none() && !saves::gone(self.path)
    }
    /// `last`: what the library knows of the files of its films.
    fn fit(&self, film: &Path, last: Option<&[saves::Last]>) -> (Fit, bool, bool) {
        let Ok(m) = std::fs::metadata(film) else { return (Fit::Another, false, false) };
        let here = self.begun.number_on(sys::volume(film).as_deref(), m.dev());
        if here == Some(m.ino()) {
            return (Fit::Number, false, false);
        }
        let content = || Some(hash64(&pn_base::bounded::read(film, pn_base::bounded::PROJECT).ok()?, 0));
        // what has the folder of the file that had the number goes on as it. (The same content is not enough: a new copy has it as well.)
        let was = last.and_then(|v| v.iter().find(|e| Some(&e.volume) == self.begun.volume.as_ref() && Some(e.seen.ino) == self.begun.number));
        let has_folder = |d: &Path| last.is_none() || was.is_some_and(|e| e.dir != 0 && std::fs::metadata(d).is_ok_and(|m| m.ino() == e.dir));
        let f = Film::at(film, self.uuid);
        // (its folder comes along with its next save)
        let left = || saves::left(&f).into_iter().find(|d| saves::is_the_file(&f, d));
        let own = saves::own(&f).or_else(left);
        let Some(hash) = self.begun.hash else { return (Fit::Unknown, false, false) };
        let says = |d: &PathBuf| { let l = saves::line(d); l.has(hash) || l.begun.is_some_and(|b| b.hash == hash) };
        let stranger = || saves::called(&f).iter().any(|d| Some(d) != own.as_ref() && says(d));
        let Some(dir) = own.clone() else {
            return (if content() == Some(hash) { Fit::Copy } else { Fit::Unknown }, stranger(), here.is_some() && last.is_some());
        };
        let l = saves::line(&dir);
        let (volume, dev) = (sys::volume(&dir), std::fs::metadata(&dir).map_or(0, |m| m.dev()));
        let number = self.begun.number_on(volume.as_deref(), dev);
        // (a folder that came along with a copy)
        let along = !l.is_at(film) && !saves::is_the_file(&f, &dir);
        let pair = |s: &saves::Seen| s.hash == hash && Some(s.ino) == number;
        if !along && (l.states.iter().any(|s| !s.1 && pair(&s.0)) || !l.inherited && l.begun.as_ref().is_some_and(pair)) {
            return (Fit::Pair, false, false);
        }
        // (on the same volume it was another file that held this: a copy that was made of it, unless it goes on from that file where the work was begun)
        let may_be = number.is_none() || self.is_place(film) && has_folder(&dir);
        let fit = if l.has(hash) || (l.inherited || along) && l.begun.is_some_and(|b| b.hash == hash) {
            if may_be { Fit::Hash } else { Fit::Copy }
        } else if saves::earlier_lines(&f).iter().any(|e| e.has(hash) || e.begun.is_some_and(|b| b.hash == hash)) {
            Fit::Hash
        } else if l.begun.is_some_and(|b| b.hash == hash) || content() == Some(hash) {
            Fit::Copy
        } else if l.gap {
            Fit::Unknown
        } else {
            Fit::Another
        };
        let other = match fit {
            Fit::Copy => says(&dir),
            Fit::Unknown => true,
            _ => false,
        };
        (fit, fit <= Fit::Copy && stranger(), here.is_some() && other && !has_folder(&dir))
    }
}
/// What is said at the films that are known, and at `asked`.
pub fn judge(from: &From, asked: Option<&Path>) -> Vec<(PathBuf, Whose)> {
    use Whose::*;
    let number = from.by_number();
    let trash = number.as_ref().is_some_and(|f| in_trash(f));
    let mut films: Vec<PathBuf> = saves::films(from.uuid, &[&[from.path][..], &asked.into_iter().collect::<Vec<_>>()].concat());
    // (and what went on from a film that had the place, wherever it was put)
    let went = saves::gone_on(&Film::at(from.path, from.uuid));
    let trash = trash || went.iter().any(|f| in_trash(f));
    let last = saves::last(from.uuid);
    let moved = saves::moved(last.as_deref().unwrap_or_default(), from.uuid);
    for f in number.iter().chain(&went).chain(&moved).map(PathBuf::as_path).chain(asked) {
        if !films.iter().any(|x| crate::guard::same(x, f)) && f.is_file() {
            films.push(f.into())
        }
    }
    let binned: Vec<PathBuf> = films.iter().filter(|f| in_trash(f)).cloned().collect();
    films.retain(|f| !in_trash(f));
    let fit = |f: &Path| from.fit(f, last.as_deref());
    let trash = trash || binned.iter().any(|f| fit(f).0 >= Fit::Pair);
    // nobody else can be it better: the very file, and the film at its place whose line has it
    let known = number.filter(|_| !trash).or_else(|| {
        let p = films.iter().find(|f| from.is_place(f))?;
        (fit(p).0 >= Fit::Pair).then(|| p.clone())
    });
    let out = match known {
        Some(k) => films.into_iter().map(|f| { let w = if crate::guard::same(&f, &k) { This } else { Another }; (f, w) }).collect(),
        None => {
            let mut all: Vec<Candidate> = films.into_iter().map(|film| { let (fit, stranger, other) = fit(&film); Candidate { place: from.is_place(&film), far: from.is_far(&film), film, fit, stranger, other } }).collect();
            // (a copy of what the film was saved as may be the film that came back)
            if let Some(i) = all.iter().position(|c| c.place && c.other) {
                let held = pn_base::bounded::read(&all[i].film, pn_base::bounded::PROJECT).map(|b| hash64(&b, 0)).ok();
                let of = |c: &Candidate| saves::own(&Film::at(&c.film, from.uuid)).zip(held).is_some_and(|(d, h)| saves::line(&d).has(h));
                all[i].stranger |= all.iter().any(|c| c.fit == Fit::Hash && of(c))
            }
            let said = decide(&all, trash, from.hidden());
            all.into_iter().map(|c| c.film).zip(said).collect::<Vec<_>>()
        }
    };
    // what lies in a Trash was thrown away: it is asked about by who opens it there
    let asked_binned = binned.into_iter().filter(|f| asked.is_some_and(|a| crate::guard::same(a, f)));
    let binned = asked_binned.map(|f| { let w = if fit(&f).0 >= Fit::Copy { Unknown } else { Another }; (f, w) }).collect::<Vec<_>>();
    out.into_iter().chain(binned).collect()
}
/// The second table. `trash`: the very file lies in a Trash; `hidden`: the place cannot be looked at.
fn decide(all: &[Candidate], trash: bool, hidden: bool) -> Vec<Whose> {
    use Whose::*;
    let best = all.iter().map(|c| c.fit).fold(Fit::Another, |a, b| if b > a { b } else { a });
    let of_best = all.iter().filter(|c| c.fit == best).count();
    let place = all.iter().find(|c| c.place);
    let at_place = place.filter(|p| p.fit == best);
    let one = |c: &Candidate| match best {
        Fit::Number | Fit::Pair => match at_place {
            Some(_) if c.place => This,
            Some(_) => Another,
            None if c.fit != best => Another,
            None if of_best == 1 => This,
            None => Unknown,
        },
        Fit::Hash => match at_place {
            Some(_) if c.place => if trash { Unknown } else { This },
            Some(_) => Another,
            None => {
                // (a file that is known to be another one, and has nothing of the film beside it, is no film of this)
                let new = place.is_some_and(|p| p.other && !p.stranger);
                let taken = place.is_some_and(|p| p.fit >= Fit::Unknown) && !new;
                let sure = of_best == 1 && !taken && !hidden && !trash;
                match (c.fit == best, sure) {
                    (true, true) => This,
                    (true, false) => Unknown,
                    (false, _) if c.place && c.fit >= Fit::Unknown && !(sure && new) => Unknown,
                    _ if c.place && !sure => Unknown,
                    _ => Another,
                }
            }
        },
        Fit::Copy | Fit::Unknown => match place.filter(|p| p.fit >= Fit::Unknown) {
            Some(p) => {
                let alone = !all.iter().any(|x| !x.place && x.fit >= p.fit);
                let its = alone && !trash && !p.stranger && !p.other;
                match c.place {
                    true if its => This,
                    true => Unknown,
                    // (it may be the film, moved to another volume)
                    false => if c.far && c.fit >= Fit::Unknown && !its { Unknown } else { Another },
                }
            }
            // (where it was begun it most likely still is)
            None if hidden => Another,
            None => if c.fit >= Fit::Unknown || c.place { Unknown } else { Another },
        },
        Fit::Another => if c.place { Unknown } else { Another },
    };
    all.iter().map(one).collect()
}
pub fn whose(from: &From, film: &Path) -> Whose {
    judge(from, Some(film)).into_iter().find(|x| crate::guard::same(&x.0, film)).map_or(Whose::Another, |x| x.1)
}
