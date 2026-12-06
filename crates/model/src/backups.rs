//! The states of a project file that were replaced, in a hidden folder beside it (`saves`: whose it is), and how many of them stay.
//!
//! - `1.pounce` to `5.pounce`: the newest five. A save that changes nothing makes none.
//! - `<seconds since 1970>.pounce`: older ones, by the time at which they were saved: the last one of each of seven days, and before those the last
//!   one of each of twelve weeks (days and weeks in which something was replaced). So what was saved before a pause is still there after it.
//! - `person.pounce`: the last state that a person saved and an agent saved over. Agents never turn it out, and no file does that was damaged
//!   meanwhile.
//! - `before-agent.pounce`: the project as it was before the first edit of an agent in a session, also what a person had not saved;
//!   `before-agents.pounce`: the first one since a person saved, when more sessions of agents followed. Both stay until a person saves the file; then
//!   they are the newest of the five.
//!
//! - `replaced-<seconds>.pounce`: what stood in the film when something was saved over it that was not made from it: an older state that was opened,
//!   work that was put back over a newer film. No save turns it out: it stays for thirteen weeks from then, or until somebody throws it away.
//!
//! At most 27 files beside those, and one more while a file is being replaced. Every step leaves every state in some file of the folder.
use crate::model::Project;
use crate::saves::{self, Film, Seen};
use crate::serialize::Held;
use pn_base::*;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// As many of the newest ones.
pub const NEWEST: usize = 5;
pub const DAYS: usize = 7;
pub const WEEKS: usize = 12;
pub const BEFORE: &str = "before-agent.pounce";
pub const BEFORE_FIRST: &str = "before-agents.pounce";
pub const PERSON: &str = "person.pounce";
/// What was replaced by something that was not made from it (an older state was opened and saved, work was put back over a newer film): with the time
/// at which that was (`replaced-1795662571.pounce`). Nothing turns it out.
pub const APART: &str = "replaced";
/// So long, seconds: as long as days and weeks are kept.
const APART_FOR: u64 = (DAYS + 7 * WEEKS) as u64 * 86_400;
/// What is being replaced.
pub(crate) const PENDING: &str = "replaced";
/// What the last saves of agents have written, by its content: a file that is this was saved by one; and what they saved over that was a person's.
const AGENTS: &str = "agents";

// ------------------------------------------------------------------ by age
/// The local day of a time, counted from any day.
fn day(unix: u64) -> i64 {
    let t = sys::local_time(unix as i64);
    let n = |a: usize, b: usize| t.get(a..b).and_then(|s| s.parse::<i64>().ok()).unwrap_or(1);
    let (y, m, d) = (n(0, 4), n(5, 7), n(8, 10));
    // days of the Gregorian calendar, the year begun in March
    let y = if m <= 2 { y - 1 } else { y };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}
/// Weeks begin on a Monday.
fn week(day: i64) -> i64 {
    (day + 3).div_euclid(7)
}
/// The local hour of a time, counted from any hour.
fn hour(unix: u64) -> i64 {
    let t = sys::local_time(unix as i64);
    day(unix) * 24 + t.get(11..13).and_then(|s| s.parse::<i64>().ok()).unwrap_or(0)
}
/// How many copies stay (son, father, grandfather): so many of the newest, and the last one of each of so many hours, days and weeks in which there is one.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Sets {
    pub newest: usize,
    pub hours: usize,
    pub days: usize,
    pub weeks: usize,
}
/// Which of some times (newest first) stay: the newest, the last one of each of the last days in which there is one, and of each of the last weeks
/// before those.
pub fn aged(times: &[u64], newest: usize) -> Vec<bool> {
    aged_by(times, &Sets { newest, hours: 0, days: DAYS, weeks: WEEKS })
}
/// The same by sets of one's own. (Weeks are counted before the days that are kept.)
pub fn aged_by(times: &[u64], s: &Sets) -> Vec<bool> {
    let (mut hours, mut days, mut weeks): (Vec<i64>, Vec<i64>, Vec<i64>) = (vec![], vec![], vec![]);
    let mut stays = vec![];
    for (i, t) in times.iter().enumerate() {
        let d = day(*t);
        let mut stay = i < s.newest;
        if hours.len() < s.hours && !hours.contains(&hour(*t)) {
            hours.push(hour(*t));
            stay = true;
        }
        if days.len() < s.days || days.contains(&d) {
            if !days.contains(&d) {
                days.push(d);
                stay = true;
            }
        } else if !weeks.contains(&week(d)) && weeks.len() < s.weeks {
            weeks.push(week(d));
            stay = true;
        }
        stays.push(stay);
    }
    stays
}
/// Seconds since 1970 in the name of an older one (`1795662571.pounce`, `1795662571-2.pounce`).
pub fn named(file: &Path) -> Option<u64> {
    place(file).map(|p| p.0)
}
/// And which one of that second.
fn place(file: &Path) -> Option<(u64, u32)> {
    file.extension().filter(|x| *x == "pounce")?;
    let mut parts = file.file_stem()?.to_str()?.split('-');
    let t = parts.next()?.parse().ok().filter(|t| *t > 1_000_000)?;
    Some((t, parts.next().map_or(Some(1), |n| n.parse().ok())?))
}
pub(crate) fn saved_at(file: &Path) -> u64 {
    let t = std::fs::metadata(file).ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    t.map_or(0, |d| d.as_secs())
}
/// The last of the newest becomes one of the older ones.
fn grow_old(dir: &Path, f: &Path) {
    if !f.exists() {
        return;
    }
    // what has no time is as old as anything
    let t = saved_at(f).max(1_000_001);
    // the last one of its second
    let there = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| place(&e.path())).filter(|p| p.0 == t).map(|p| p.1).max().unwrap_or(0);
    for n in there + 1..there + 1000 {
        let to = dir.join(if n == 1 { format!("{t}.pounce") } else { format!("{t}-{n}.pounce") });
        match sys::rename_new(f, &to) {
            Ok(()) => return fault::step("turned"),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return logw!("project", "{}: {e}", f.display()),
        }
    }
}
fn newest(dir: &Path, n: usize) -> PathBuf {
    dir.join(format!("{n}.pounce"))
}
/// A file becomes the newest one, the last of them one of the older ones.
fn turn_in(dir: &Path, f: &Path) {
    grow_old(dir, &newest(dir, NEWEST));
    for i in (1..NEWEST).rev() {
        fault::step("turned");
        let _ = std::fs::rename(newest(dir, i), newest(dir, i + 1));
    }
    let _ = std::fs::rename(f, newest(dir, 1));
    fault::step("turned");
}
/// The older ones that are not wanted any more.
fn thin(dir: &Path) {
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
    let mut old: Vec<((u64, u32), PathBuf)> = files.filter_map(|f| Some((place(&f)?, f))).collect();
    old.sort_by(|a, b| b.cmp(a));
    let stays = aged(&old.iter().map(|o| o.0.0).collect::<Vec<_>>(), 0);
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path());
    let apart = files.filter(|f| put_apart(f).is_some_and(|t| t + APART_FOR < now)).collect::<Vec<_>>();
    // (what a process that ended had not finished)
    for part in ["apart.part".to_string(), format!("{PERSON}.part")] {
        let _ = std::fs::remove_file(dir.join(part));
    }
    let parts = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| f.file_name().is_some_and(|n| { let n = n.to_string_lossy(); n.starts_with("apart-") && n.ends_with(".part") }));
    parts.filter(|f| saved_at(f) + 86_400 < now).for_each(|f| _ = std::fs::remove_file(f));
    for f in old.iter().zip(stays).filter(|x| !x.1).map(|x| &x.0.1).chain(&apart) {
        let _ = std::fs::remove_file(f);
        fault::step("thinned");
    }
}

// ------------------------------------------------------------------ who saves
/// In whose name a file is written.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Saver {
    /// What is written holds work of an agent that no person has saved.
    pub agent: bool,
    /// A person asked for it: what was kept because of agents is one of many from now on.
    pub asked: bool,
}
impl Saver {
    /// Whoever acts now.
    pub fn now() -> Saver {
        let agent = crate::doc::actor().starts_with("agent:");
        Saver { agent, asked: !agent }
    }
}
/// What a person saved last and an agent saved over is kept apart: also when the process that did it died before it had.
fn keep_person(dir: &Path) {
    let Some(want) = of_person(dir) else { return };
    let is = |f: &Path| pn_base::bounded::read(f, pn_base::bounded::PROJECT).is_ok_and(|b| mark(&b) == want);
    let kept = dir.join(PERSON);
    if is(&kept) {
        return;
    }
    let Some(from) = (1..=NEWEST).map(|n| newest(dir, n)).find(|f| is(f)) else { return };
    let part = dir.join(format!("{PERSON}.part"));
    let done = std::fs::copy(from, &part).and_then(|_| {
        fault::step("backup");
        std::fs::rename(&part, &kept)
    });
    if let Err(e) = done {
        logw!("project", "what a person saved is not kept apart: {e}")
    }
}
fn mark(bytes: &[u8]) -> String {
    format!("{:016x}", hash64(bytes, bytes.len() as u64))
}
/// Whether an agent has saved it there.
fn by_agent(dir: &Path, mark: &str) -> bool {
    pn_base::bounded::text(&dir.join(AGENTS), pn_base::bounded::DOCUMENT).is_ok_and(|s| s.lines().any(|l| l == mark))
}
/// What a person saved last and an agent saved over.
fn of_person(dir: &Path) -> Option<String> {
    pn_base::bounded::text(&dir.join(AGENTS), pn_base::bounded::DOCUMENT).ok()?.lines().find_map(|l| Some(l.strip_prefix("person ")?.to_string()))
}
/// Before an agent's bytes get the name: they and, if it was one's too, what they replace. Whatever is there after a crash is known, and so is what
/// has to be kept apart.
pub(crate) fn sign(film: &Film, old: Option<&Backup>, new: &[u8]) {
    let dir = saves::to_write(film);
    // (what another film had there is kept with that one's)
    let old = old.filter(|o| o.dir == dir);
    let mut lines = mark(new);
    if let Some(o) = old.filter(|o| o.agents) {
        lines = format!("{lines}\n{}", o.mark);
    }
    let person = old.filter(|o| o.old.as_ref().is_some_and(|b| by_person(&o.dir, b))).map(|o| o.mark.clone()).or_else(|| of_person(&dir));
    if let Some(p) = person {
        lines = format!("{lines}\nperson {p}");
    }
    if let Err(e) = std::fs::create_dir_all(&dir).map_err(AnyError::from).and_then(|()| write_atomic(&dir.join(AGENTS), lines.as_bytes())) {
        logw!("project", "{}: {e:#}", dir.display())
    }
}

// ------------------------------------------------------------------ one save
/// A copy of a project file before it is replaced. It becomes the newest backup once the new file has the name: a save that fails turns nothing
/// out of the backups.
pub(crate) struct Backup {
    dir: PathBuf,
    /// Which film it is a state of, and which file that was.
    uuid: String,
    seen: Seen,
    /// What is replaced is kept apart as well, and whether it was made for that.
    apart: Option<(PathBuf, bool)>,
    made: bool,
    done: bool,
    /// Nothing is replaced by something else: there is nothing to keep.
    same: bool,
    /// What is replaced, and whether an agent, or a person, saved it: neither, when it was damaged since.
    mark: String,
    agents: bool,
    /// What is replaced, where it may be a person's (`by_person`): only an agent's save has to know, and it means reading it as a project.
    old: Option<Vec<u8>>,
}
/// What nobody but a person can have left there. What cannot be opened is nobody's, and what opens only with repairs is better than nothing: it
/// turns out no state that is whole.
fn by_person(dir: &Path, bytes: &[u8]) -> bool {
    match crate::serialize::holds(bytes) {
        Held::Whole => true,
        Held::Repaired => of_person(dir).is_none() && !dir.join(PERSON).exists(),
        Held::Nothing => false,
    }
}
impl Backup {
    /// `new`: what is written by `film`. `keep`: it was promised that what is there is kept. `apart`: it is kept apart from the states that make room.
    pub fn of(film: &Film, new: &[u8], keep: bool, apart: bool) -> Result<Option<Backup>> {
        let path = film.path;
        if !path.exists() {
            return Ok(None);
        }
        let old = pn_base::bounded::read(path, pn_base::bounded::PROJECT)?;
        // a state belongs to the film that it is of; what does not say so to the one that has its place
        let uuid = crate::identity::identity_of(&old).map(|i| i.0).filter(|u| crate::doc::safe_uuid(u)).unwrap_or_else(|| film.uuid.to_string());
        let of = if uuid == film.uuid { *film } else { Film::at(path, &uuid) };
        let dir = saves::to_write(&of);
        let made = !dir.exists();
        std::fs::create_dir_all(&dir).with_context(|| format!("cannot make {}", dir.display()))?;
        if made {
            saves::sign_new(&dir, &of)
        }
        let mark = mark(&old);
        let agents = by_agent(&dir, &mark);
        let seen = Seen::of(&old, std::fs::metadata(path).map_or(0, |m| m.ino()));
        let mut b = Backup { agents, old: None, dir, uuid, seen, apart: None, made, done: false, same: old == new, mark };
        // one that a process which died in between had not turned yet
        if b.pending().exists() && pn_base::bounded::read(&b.pending(), pn_base::bounded::PROJECT).ok().as_ref() != Some(&old) {
            b.rotate();
        }
        if b.same {
            b.old = (!agents).then_some(old);
            return Ok(Some(b));
        }
        // on the disk before it is replaced, when that was promised
        fault::step("backup");
        // whole or not there, if the process ends in between; and nobody reads it who may not read the film
        let m = std::fs::metadata(path)?;
        saves::shut(&b.dir, &m);
        let part = b.dir.join(format!("{PENDING}.part"));
        let _ = std::fs::remove_file(&part);
        let mut f = std::fs::File::options().write(true).create_new(true).mode(m.permissions().mode() & 0o666 | 0o600).open(&part)?;
        let (head, rest) = old.split_at(old.len() / 2);
        std::io::Write::write_all(&mut f, head)?;
        fault::step("backup");
        std::io::Write::write_all(&mut f, rest)?;
        sys::wear(path, &f);
        // (what this version noted of these bytes goes with them: a state that somebody else wrote is known as such when it is restored or opened,
        // `older::writer`)
        if let Some(n) = sys::noted(path, crate::older::WRITTEN) {
            let _ = sys::note(&part, crate::older::WRITTEN, &n);
        }
        // its age is that of the state
        if let Ok(t) = m.modified() {
            let _ = f.set_modified(t);
        }
        if keep {
            f.sync_all()?
        }
        if apart {
            b.apart = Some(keep_apart(&b.dir, &part, &old)?)
        }
        std::fs::rename(part, b.pending())?;
        fault::step("backup");
        b.old = (!agents).then_some(old);
        Ok(Some(b))
    }
    pub fn is_of(&self, film: &Film) -> bool {
        self.uuid == film.uuid
    }
    pub fn seen(&self) -> Seen {
        self.seen
    }
    fn pending(&self) -> PathBuf {
        self.dir.join(PENDING)
    }
    fn rotate(&self) {
        turn_in(&self.dir, &self.pending())
    }
    /// The file is replaced: its copy is the newest backup. And what a person saved is kept apart, when it was an agent who saved over it.
    pub fn turn(mut self, by: Saver) -> Option<PathBuf> {
        if !self.same {
            self.rotate();
            if by.agent {
                keep_person(&self.dir)
            }
            thin(&self.dir);
        }
        self.done = true;
        self.apart.take().map(|a| a.0)
    }
}
/// What `turn` hands out is what it was made from no more: a copy under a name that nothing turns out, until it is old (`thin`) or thrown away. What is
/// there like that is not there twice.
fn keep_apart(dir: &Path, from: &Path, bytes: &[u8]) -> Result<(PathBuf, bool)> {
    let same = |f: &PathBuf| std::fs::metadata(f).is_ok_and(|m| m.len() == bytes.len() as u64) && pn_base::bounded::read(f, pn_base::bounded::PROJECT).is_ok_and(|b| b == bytes);
    let there = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| put_apart(f).is_some());
    if let Some(f) = there.into_iter().find(same) {
        return Ok((f, false));
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let part = dir.join("apart.part");
    let _ = std::fs::remove_file(&part);
    std::fs::copy(from, &part)?;
    if let Ok(t) = std::fs::metadata(from).and_then(|m| m.modified()) {
        let _ = std::fs::File::options().write(true).open(&part).and_then(|f| f.set_modified(t));
    }
    for n in 1..1000 {
        let to = dir.join(if n == 1 { format!("{APART}-{now}.pounce") } else { format!("{APART}-{now}-{n}.pounce") });
        match sys::rename_new(&part, &to) {
            Ok(()) => {
                fault::step("apart");
                return Ok((to, true));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    bail!("no free name in {}", dir.display())
}
/// A state that loses against another one (what both changed was decided, a lock, a merge): kept as what was put apart is.
pub(crate) fn keep_lost(film: &Film, bytes: &[u8]) -> Result<PathBuf> {
    let dir = saves::to_write(film);
    std::fs::create_dir_all(&dir).with_context(|| format!("cannot make {}", dir.display()))?;
    saves::sign_new(&dir, film);
    let m = std::fs::metadata(film.path).ok();
    if let Some(m) = &m {
        saves::shut(&dir, m)
    }
    let same = |f: &PathBuf| std::fs::metadata(f).is_ok_and(|m| m.len() == bytes.len() as u64) && pn_base::bounded::read(f, pn_base::bounded::PROJECT).is_ok_and(|b| b == bytes);
    if let Some(f) = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| put_apart(f).is_some()).find(same) {
        return Ok(f);
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let part = dir.join(format!("apart-{}.part", crate::doc::new_uuid()));
    let write = || -> std::io::Result<()> {
        let mut f = std::fs::File::options().write(true).create_new(true).mode(m.map_or(0o600, |m| m.permissions().mode() & 0o666 | 0o600)).open(&part)?;
        std::io::Write::write_all(&mut f, bytes)?;
        f.sync_all()
    };
    let go = || -> Result<PathBuf> {
        write()?;
        fault::step("apart");
        for n in 1..1000 {
            let to = dir.join(if n == 1 { format!("{APART}-{now}.pounce") } else { format!("{APART}-{now}-{n}.pounce") });
            match sys::rename_new(&part, &to) {
                Ok(()) => return Ok(to),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.into()),
            }
        }
        bail!("no free name in {}", dir.display())
    };
    go().inspect_err(|_| _ = std::fs::remove_file(&part))
}
/// When a state was put apart because something was saved over it that was not made from it, seconds since 1970.
pub fn put_apart(f: &Path) -> Option<u64> {
    let n = f.file_name()?.to_str()?.strip_prefix(APART)?.strip_prefix('-')?.strip_suffix(".pounce")?;
    n.split('-').next()?.parse().ok().filter(|t| *t > 1_000_000)
}
impl Drop for Backup {
    fn drop(&mut self) {
        if !self.done || self.same {
            let _ = std::fs::remove_file(self.pending());
            if let Some((f, _)) = self.apart.take().filter(|a| a.1) {
                // (it is in the film)
                let _ = std::fs::remove_file(f);
            }
            if self.made {
                let _ = std::fs::remove_file(self.dir.join(saves::OF));
                let _ = std::fs::remove_dir(&self.dir);
            }
        }
    }
}
/// What was kept apart becomes the newest of the others. A state that is there anyway is not there twice.
fn among_others(dir: &Path, path: &Path, f: &Path) {
    // what cannot be read is not the same as anything: it is one of the others, as it is
    let Ok(bytes) = pn_base::bounded::read(f, pn_base::bounded::PROJECT) else { return turn_in(dir, f) };
    let others = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|o| o != f && o.extension().is_some_and(|x| x == "pounce"));
    let same = |o: &Path| std::fs::metadata(o).is_ok_and(|m| m.len() == bytes.len() as u64) && pn_base::bounded::read(o, pn_base::bounded::PROJECT).is_ok_and(|b| b == bytes);
    if others.chain([path.to_path_buf()]).any(|o| same(&o)) {
        let _ = std::fs::remove_file(f);
    } else {
        turn_in(dir, f)
    }
}
/// A person has saved it: what was kept because of agents is one of the others.
pub(crate) fn settled(film: &Film) {
    let Some(dir) = saves::own(film) else { return };
    let path = film.path;
    let _ = std::fs::remove_file(dir.join(AGENTS));
    let kept: Vec<PathBuf> = [BEFORE_FIRST, BEFORE].map(|n| dir.join(n)).into_iter().filter(|f| f.exists()).collect();
    if kept.is_empty() {
        return;
    }
    kept.iter().for_each(|f| among_others(&dir, path, f));
    thin(&dir);
}
/// Keeps the project as it was before an agent, once the file is saved. The one of a session before stays too: the first since a person saved.
pub(crate) fn keep_before(p: &Project, path: &Path) -> Result<()> {
    let real = crate::guard::real(path)?;
    let film = Film::at(&real, &p.uuid);
    let dir = saves::to_write(&film);
    std::fs::create_dir_all(&dir).with_context(|| format!("cannot make {}", dir.display()))?;
    let (f, first, text) = (dir.join(BEFORE), dir.join(BEFORE_FIRST), crate::serialize::project_bytes(p, real.parent())?);
    match pn_base::bounded::read(&f, pn_base::bounded::PROJECT) {
        Ok(old) if old == text.as_bytes() => return Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        // (also what cannot be read)
        _ => {
            if sys::rename_new(&f, &first).is_err() {
                among_others(&dir, &real, &f);
            }
        }
    }
    write_atomic(&f, text.as_bytes())?;
    if let Ok(new) = std::fs::File::open(&f) {
        sys::wear(&real, &new);
    }
    crate::older::note_written(&f, text.as_bytes(), p.next_id);
    if let Ok(m) = std::fs::metadata(&real) {
        saves::shut(&dir, &m)
    }
    saves::sign_new(&dir, &film);
    thin(&dir);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Noon of a day, `n` days before 2026-11-27 (a Friday).
    fn ago(n: u64) -> u64 {
        // noon in UTC is the same day in most places; what counts is that days are whole
        1_795_780_800 - n * 86_400
    }
    /// These times are written in UTC: in another zone the test is run again in that one, in a process of its own.
    fn elsewhere(test: &str) -> bool {
        if std::env::var("TZ").is_ok_and(|z| z == "UTC") {
            return false;
        }
        let o = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", &format!("backups::tests::{test}"), "--quiet"]).env("TZ", "UTC").output().unwrap();
        assert!(o.status.success() && String::from_utf8_lossy(&o.stdout).contains("1 passed"), "{}", String::from_utf8_lossy(&o.stdout));
        true
    }
    #[test]
    fn days_and_weeks() {
        if elsewhere("days_and_weeks") {
            return;
        }
        for n in 0..2000 {
            assert_eq!(day(ago(n)), day(ago(0)) - n as i64, "{n}");
        }
        let weekday = |n: u64| (day(ago(n)) + 3).rem_euclid(7);
        // 2026-11-27 is a Friday, 2026-11-23 a Monday
        assert_eq!((weekday(0), weekday(4)), (4, 0));
        assert!(week(day(ago(4))) == week(day(ago(0))) && week(day(ago(5))) == week(day(ago(0))) - 1);
    }
    /// Saved every ten minutes of the day for a year and turned one after the other, as a project does.
    #[test]
    fn a_year_of_saves() {
        if elsewhere("a_year_of_saves") {
            return;
        }
        let (mut newest, mut old): (Vec<u64>, Vec<u64>) = (vec![], vec![]);
        let mut most = 0;
        for n in (0..365u64).rev() {
            for k in 0..60 {
                newest.insert(0, ago(n) + k * 600 - 14_400);
                if newest.len() > NEWEST {
                    old.insert(0, newest.pop().unwrap());
                }
                let stays = aged(&old, 0);
                old = old.iter().zip(stays).filter(|x| x.1).map(|x| *x.0).collect();
                most = most.max(newest.len() + old.len());
            }
        }
        assert_eq!((newest.len(), most), (NEWEST, NEWEST + DAYS + WEEKS));
        let days: Vec<i64> = old.iter().map(|t| day(ago(0)) - day(*t)).collect();
        assert_eq!(days[..DAYS], [0, 1, 2, 3, 4, 5, 6], "{days:?}");
        // the last one of each day, and the Sunday of each week before
        assert!(old[1..DAYS].iter().all(|t| *t % 86_400 == ago(0) % 86_400 + 59 * 600 - 14_400));
        assert!(days[DAYS..].len() == WEEKS && days[DAYS + 1..].windows(2).all(|w| w[1] - w[0] == 7), "{days:?}");
        // after a pause of half a year nothing is lost at once
        let before = old.clone();
        for k in 0..NEWEST as u64 + 2 {
            newest.insert(0, ago(0) + 182 * 86_400 + k * 60);
            old.insert(0, newest.pop().unwrap());
            old = old.iter().zip(aged(&old, 0)).filter(|x| x.1).map(|x| *x.0).collect();
        }
        assert!(before.iter().filter(|t| old.contains(t)).count() >= DAYS + WEEKS - 3, "{old:?}");
    }
    /// Two minutes around midnight, on every day of two years (also those of 23 and 25 hours), in the zone of whoever asks: what was saved before it is
    /// the last one of its day, what was saved after it the first one of the next, whatever the hour is at which somebody looks.
    #[test]
    fn midnight() {
        let mut days = 0;
        let (mut at, end) = (ago(400), ago(0) + 330 * 86_400);
        while at < end {
            // the next midnight, to the second
            let (mut a, mut b) = (at, at + 90_000);
            let d = day(at);
            assert!(day(b) > d, "{at}");
            while b - a > 1 {
                let m = a + (b - a) / 2;
                if day(m) == d { a = m } else { b = m }
            }
            let m = b;
            assert_eq!(day(m), day(m - 1) + 1, "{m}");
            // (the first hour of a day that has 23 may not be there)
            let (clock, last) = (sys::local_time(m as i64), sys::local_time(m as i64 - 1));
            assert!(clock.ends_with(":00:00") && last.ends_with(":59:59") && clock[..10] != last[..10], "{last} {clock}");
            assert_eq!((day(m + 60), day(m - 60)), (day(m), day(m) - 1), "{m}");
            assert_eq!(aged(&[m + 60, m - 60], 0), [true, true], "{m}");
            assert_eq!(aged(&[m + 120, m + 60, m - 60, m - 120], 0), [true, false, true, false], "{m}");
            // just begun, with seven days and more before it: the new day takes nothing but the eighth's place
            let before: Vec<u64> = (0..10).map(|n| m - 60 - n * 86_400).collect();
            let was: Vec<u64> = before.iter().zip(aged(&before, 0)).filter(|x| x.1).map(|x| *x.0).collect();
            let now: Vec<u64> = std::iter::once(m + 60).chain(before.iter().copied()).collect();
            let is: Vec<u64> = now.iter().zip(aged(&now, 0)).filter(|x| x.1).map(|x| *x.0).collect();
            assert!(is[0] == m + 60 && is[1..DAYS] == was[..DAYS - 1], "{m}: {was:?} {is:?}");
            days += 1;
            at = m;
        }
        assert!(days > 700, "{days}");
        // a clock that was wrong: states of the future are days like others, and the last ones of today and yesterday stay with the newest
        let (now, future) = (ago(0), ago(0) + 9 * 86_400);
        assert_eq!(aged(&[future, now, now - 86_400], 2)[..2], [true, true]);
        assert!(aged(&[future, now, now - 86_400], 0).iter().all(|s| *s));
    }
    /// The same in zones with summer time, with half hours, and at the ends of the world (a process of its own each: the zone is the process's).
    #[test]
    fn midnight_elsewhere() {
        for zone in ["UTC", "Europe/Berlin", "America/Los_Angeles", "Asia/Shanghai", "America/St_Johns", "Australia/Lord_Howe", "Pacific/Kiritimati", "Africa/Cairo"] {
            let o = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "backups::tests::midnight", "--quiet"]).env("TZ", zone).output().unwrap();
            assert!(o.status.success() && String::from_utf8_lossy(&o.stdout).contains("1 passed"), "{zone}: {}", String::from_utf8_lossy(&o.stdout));
        }
    }
    #[test]
    fn names_of_older_ones() {
        let n = |s: &str| named(Path::new(s));
        assert_eq!((n("1795662571.pounce"), n("1795662571-2.pounce"), n("a/1.pounce"), n("before-agent.pounce"), n("1795662571.txt")), (Some(1795662571), Some(1795662571), None, None, None));
    }
    /// What a person replaces is not read as a project; only an agent's save has to know whose it was.
    #[test]
    fn a_save_of_a_person_reads_no_project() {
        use crate::serialize::{READ, save_project};
        let d = pn_base::abs_path("target/scratch").join(format!("save-reads-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("film.pounce");
        let mut p = crate::model::Project::default();
        p.uuid = "0123456789abcdef0123456789abcdef".into();
        let mut save = |who: &str, name: &str| {
            p.name = name.into();
            let before = READ.get();
            crate::doc::acting_as(who, || save_project(&p, &f)).unwrap();
            READ.get() - before
        };
        assert_eq!(save("person", "one"), 0);
        assert_eq!(save("person", "two"), 0);
        assert!(save("agent:a", "three") > 0);
        assert_eq!(save("person", "four"), 0);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
