//! Copying camera media: every file is copied with its companions, read back from the disk and compared by checksum, and listed in an MHL file
//! beside the copies. Nothing is overwritten; a cancelled copy leaves whole files only, and they are listed. What could not be read is part of
//! the report: a copy without failures is complete.
use crate::files::{companions, volumes};
use crate::hash::{Sum, Verify};
use crate::walk::{Limits, Missed, walk};
use parking_lot::{Condvar, Mutex};
use pn_base::*;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant, SystemTime};

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub from: PathBuf,
    pub to: PathBuf,
    pub size: u64,
    pub modified: SystemTime,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// Folder that receives the copies.
    pub folder: PathBuf,
    pub items: Vec<Item>,
    pub bytes: u64,
    /// What could not be looked into: it is missing from the items, and from the copy.
    pub missed: Vec<Missed>,
    /// Folders that are copied as a whole: looked through again at the end.
    roots: Vec<PathBuf>,
}
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
    /// Files finished and in all.
    pub file: usize,
    pub files: usize,
    pub name: String,
    pub bytes_per_s: f64,
    pub verifying: bool,
    /// Another copy into the same folder has to end first.
    pub waiting: bool,
}
impl Progress {
    pub fn fraction(&self) -> f32 {
        if self.total == 0 { 1.0 } else { (self.done as f64 / self.total as f64) as f32 }
    }
    pub fn left_s(&self) -> f64 {
        if self.bytes_per_s > 0.0 { self.total.saturating_sub(self.done) as f64 / self.bytes_per_s } else { 0.0 }
    }
}
/// One file of a copy.
#[derive(Clone, Debug, PartialEq)]
pub struct Done {
    pub from: PathBuf,
    /// Where it lies; empty: nowhere.
    pub to: PathBuf,
    pub size: u64,
    /// Checksum of the original, "" without verification.
    pub sum: String,
    /// It was there already.
    pub existing: bool,
    pub proven: bool,
    /// Why it is not in the copy.
    pub why: String,
}
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Report {
    /// Copies, in order; companions included.
    pub copied: Vec<String>,
    /// Already there with the same contents.
    pub existing: Vec<String>,
    /// What is not in the copy, and why: files, and folders that could not be looked into.
    pub failed: Vec<Missed>,
    pub bytes: u64,
    pub seconds: f64,
    /// Checksum list that was written.
    pub list: String,
    /// Files (copied and existing) whose copy was read back from the disk and has the checksum of the original.
    pub verified: usize,
    /// Why files were compared but not read back from the disk itself.
    pub note: String,
    pub cancelled: bool,
    /// The same for each file, in order.
    #[serde(skip)]
    pub files: Vec<Done>,
}
impl Report {
    /// Everything is there, and all of it was read back from the disk.
    pub fn proven(&self) -> bool {
        !self.cancelled && self.failed.is_empty() && self.verified == self.copied.len() + self.existing.len()
    }
}
/// Name of the folder for copies from `path`: the volume, else the folder it is in.
fn source_name(path: &Path) -> String {
    let s = path.to_string_lossy();
    if let Some(v) = volumes().iter().filter(|v| v.path != "/" && s.starts_with(&format!("{}/", v.path)) || *s == *v.path).max_by_key(|v| v.path.len()) {
        return v.name.clone();
    }
    let d = if path.is_dir() { Some(path) } else { path.parent() };
    d.and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Media".into())
}
/// What would be copied: files with their companions, folders with everything in them. `name` = subfolder, "" = the name of the source.
pub fn plan(paths: &[String], to: &Path, name: &str) -> Result<Plan> {
    ensure!(!paths.is_empty(), "nothing to copy");
    if !name.is_empty() {
        one_part("name", name)?
    }
    let first = abs_path(&paths[0]);
    let folder = to.join(if name.is_empty() { part_of(&source_name(&first), "Media") } else { name.to_string() });
    let mut p = Plan { folder: folder.clone(), ..Default::default() };
    let mut seen = HashSet::new();
    let mut taken = HashSet::new();
    for s in paths {
        let path = abs_path(s);
        let meta = std::fs::metadata(&path).map_err(|e| anyhow!("{}: {}", path.display(), crate::walk::why(&e)))?;
        ensure!(!folder.starts_with(&path), "{} lies inside {}", folder.display(), path.display());
        if meta.is_dir() {
            let base = if path.parent().is_none() || volumes().iter().any(|v| Path::new(&v.path) == path) {
                folder.clone()
            } else {
                folder.join(path.file_name().unwrap_or_default())
            };
            let w = walk(&path, Limits::default(), &|_| true, &|| false);
            p.missed.extend(w.missed);
            for f in w.found {
                let to = base.join(&f.rel);
                add(&mut p, &mut seen, &mut taken, f.path, to, f.size, f.modified);
            }
            p.roots.push(path);
        } else {
            let (side, missed) = companions(&path);
            p.missed.extend(missed);
            for f in std::iter::once(path).chain(side) {
                let to = folder.join(f.file_name().unwrap_or_default());
                match std::fs::metadata(&f) {
                    Ok(m) => add(&mut p, &mut seen, &mut taken, f, to, m.len(), m.modified().unwrap_or(SystemTime::UNIX_EPOCH)),
                    Err(e) => p.missed.push((f.to_string_lossy().into_owned(), crate::walk::why(&e))),
                }
            }
        }
    }
    Ok(p)
}
fn add(p: &mut Plan, seen: &mut HashSet<PathBuf>, taken: &mut HashSet<PathBuf>, from: PathBuf, to: PathBuf, size: u64, modified: SystemTime) {
    if !seen.insert(from.clone()) {
        return;
    }
    // two sources of the same name (C0001 of two cards) both keep their copy
    let mut t = to.clone();
    let mut n = 2;
    while !taken.insert(t.clone()) {
        t = numbered(&to, n);
        n += 1;
    }
    p.bytes += size;
    p.items.push(Item { from, to: t, size, modified });
}
fn numbered(p: &Path, n: u32) -> PathBuf {
    let s = p.to_string_lossy();
    let (stem, ext) = (file_stem(&s).to_string(), p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default());
    p.with_file_name(format!("{stem} {n}{ext}"))
}
/// Folders that are being copied into. One copy at a time: two cards with the same file names are told apart by what is there already.
struct Claim(PathBuf);
static BUSY: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);
static FREE: Condvar = Condvar::new();
impl Claim {
    fn wait(folder: &Path, waiting: &mut dyn FnMut(), cancelled: &dyn Fn() -> bool) -> Option<Claim> {
        let key = std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf());
        let mut g = BUSY.lock();
        while g.contains(&key) {
            if cancelled() {
                return None;
            }
            waiting();
            FREE.wait_for(&mut g, Duration::from_millis(100));
        }
        g.push(key.clone());
        Some(Claim(key))
    }
}
impl Drop for Claim {
    fn drop(&mut self) {
        BUSY.lock().retain(|k| *k != self.0);
        FREE.notify_all();
    }
}
const CHUNK: usize = 4 << 20;
/// A line of the checksum list.
struct Line {
    file: String,
    size: u64,
    modified: SystemTime,
    sum: String,
}
/// Copies and verifies. `cancelled` is asked between chunks; whole files that are done stay and are listed.
pub fn run(plan: &Plan, verify: Verify, progress: &(dyn Fn(&Progress) + Sync), cancelled: &(dyn Fn() -> bool + Sync)) -> Result<Report> {
    run_after(plan, &HashMap::new(), verify, progress, cancelled)
}
/// The same where files were copied to another place before: what is proven there is read instead of the original, and must still be what the original was.
pub(crate) fn run_after(plan: &Plan, first: &HashMap<PathBuf, (PathBuf, String)>, verify: Verify, progress: &(dyn Fn(&Progress) + Sync), cancelled: &(dyn Fn() -> bool + Sync)) -> Result<Report> {
    let t0 = Instant::now();
    // known to who wants to eject
    let running = crate::copies::begin(plan);
    let progress: &(dyn Fn(&Progress) + Sync) = &|p| {
        running.at(p);
        progress(p)
    };
    if let Some(free) = sys::free_space(&plan.folder) {
        ensure!(free > plan.bytes + (64 << 20), "{} needs {} but has {} free", plan.folder.display(), size(plan.bytes), size(free));
    }
    let mut made = vec![];
    make(&plan.folder, &mut made)?;
    let passes = if verify == Verify::Off { 1 } else { 2 };
    let mut pr = Progress { total: plan.bytes * passes, files: plan.items.len(), ..Default::default() };
    let mut rep = Report { failed: plan.missed.clone(), ..Default::default() };
    let claim = {
        let wait = Progress { waiting: true, ..pr.clone() };
        Claim::wait(&plan.folder, &mut || progress(&wait), cancelled)
    };
    rep.cancelled = claim.is_none();
    if claim.is_some() {
        let dirs: HashSet<&Path> = plan.items.iter().filter_map(|i| i.to.parent()).collect();
        dirs.into_iter().for_each(sweep);
    }
    let mut list: Vec<Line> = vec![];
    let mut touched: HashSet<PathBuf> = HashSet::new();
    let started = SystemTime::now();
    let mut shown = Instant::now();
    let mut buf = vec![0u8; CHUNK];
    for it in plan.items.iter().filter(|_| claim.is_some()) {
        if cancelled() {
            rep.cancelled = true;
            break;
        }
        pr.name = file_name(&it.from.to_string_lossy()).to_string();
        let mut tick = |pr: &mut Progress, n: u64, force: bool| {
            pr.done += n;
            if force || shown.elapsed().as_millis() > 60 {
                shown = Instant::now();
                pr.bytes_per_s = pr.done as f64 / t0.elapsed().as_secs_f64().max(1e-3);
                progress(pr)
            }
        };
        tick(&mut pr, 0, true);
        let before = pr.done;
        let done = |to: &Path, sum: &str, existing: bool, proven: bool, why: String| Done { from: it.from.clone(), to: to.into(), size: it.size, sum: sum.into(), existing, proven, why };
        let r = one(it, first.get(&it.from), verify, &mut buf, &mut made, &mut |n, v| {
            pr.verifying = v;
            tick(&mut pr, n, false)
        }, cancelled);
        match r {
            Ok(c) => {
                if let Some(d) = c.to.parent() {
                    touched.insert(d.to_path_buf());
                }
                if !c.sum.is_empty() {
                    let file = c.to.strip_prefix(&plan.folder).unwrap_or(&c.to).to_string_lossy().into_owned();
                    list.push(Line { file, size: it.size, modified: it.modified, sum: c.sum });
                }
                rep.verified += c.proven as usize;
                rep.files.push(done(&c.to, list.last().filter(|_| verify != Verify::Off).map_or("", |l| &l.sum), !c.new, c.proven, String::new()));
                if !c.proven && verify != Verify::Off && rep.note.is_empty() {
                    rep.note = "this disk cannot be read past the memory of the system: the checksums agree, but they say nothing about the disk".into();
                }
                let to = c.to.to_string_lossy().into_owned();
                if c.new {
                    rep.bytes += it.size;
                    rep.copied.push(to)
                } else {
                    rep.existing.push(to)
                }
            }
            Err(_) if cancelled() => {
                rep.cancelled = true;
                break;
            }
            Err(e) => {
                rep.files.push(done(Path::new(""), "", false, false, format!("{e:#}")));
                rep.failed.push((it.from.to_string_lossy().into_owned(), format!("{e:#}")))
            }
        }
        pr.done = before + it.size * passes;
        pr.file += 1;
    }
    // the names are on the disk too, not only the contents
    for d in &touched {
        let _ = std::fs::File::open(d).and_then(|f| f.sync_all());
    }
    if !rep.cancelled {
        again(plan, &mut rep);
    }
    // also of a part
    if !list.is_empty() {
        rep.list = life::rest(|| write_list(&plan.folder, &list, verify, started))?.to_string_lossy().into_owned();
    }
    if rep.cancelled {
        // the folders in which nothing came to lie
        for d in made.iter().rev() {
            let _ = std::fs::remove_dir(d);
        }
    }
    rep.seconds = t0.elapsed().as_secs_f64();
    if !rep.cancelled {
        pr.done = pr.total;
        progress(&pr);
    }
    Ok(rep)
}
/// Looks through the sources once more: what came or changed while they were copied is not in the copy.
fn again(plan: &Plan, rep: &mut Report) {
    let had: HashMap<&Path, (u64, SystemTime)> = plan.items.iter().map(|i| (&*i.from, (i.size, i.modified))).collect();
    let told: HashSet<String> = rep.failed.iter().map(|f| f.0.clone()).collect();
    let mut add = |p: &Path, why: &str| {
        let p = p.to_string_lossy().into_owned();
        if !told.contains(&p) {
            rep.failed.push((p, why.to_string()))
        }
    };
    for r in &plan.roots {
        let w = walk(r, Limits::default(), &|_| true, &|| false);
        for f in &w.found {
            match had.get(&*f.path) {
                None => add(&f.path, "it appeared while the rest was copied"),
                Some(x) if *x != (f.size, f.modified) => add(&f.path, "it changed while it was copied"),
                _ => {}
            }
        }
        for (p, why) in &w.missed {
            add(Path::new(p), why);
        }
    }
}
/// A list of its own for every run: none is written over.
fn write_list(folder: &Path, list: &[Line], verify: Verify, started: SystemTime) -> Result<PathBuf> {
    let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let stamp = sys::local_time(unix(started)).replace([':', ' '], "-");
    let base = folder.join(format!("{name}_{stamp}.mhl"));
    let part = part_name(&base);
    write_atomic(&part, mhl(list, verify, started).as_bytes())?;
    give_name(&part, &base)
}
/// This Mac in names of unfinished files: a server is shared by several.
fn host() -> &'static str {
    static H: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    H.get_or_init(|| format!("{:08x}", hash64(sys::host_name().as_bytes(), 0) as u32))
}
/// A name for a file that is not finished, never used twice, never mistaken for media.
fn part_name(to: &Path) -> PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    let name = to.file_name().unwrap_or_default().to_string_lossy().into_owned();
    to.with_file_name(format!(".{name}.{}-{}-{}.part", host(), std::process::id(), N.fetch_add(1, Relaxed)))
}
/// Unfinished files of processes of this Mac that are gone (a crash, a power cut) are removed.
fn sweep(d: &Path) {
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let Some(id) = n.strip_prefix('.').and_then(|n| n.strip_suffix(".part")).and_then(|n| n.rsplit_once('.')) else { continue };
        let mut w = id.1.split('-');
        if let (Some(h), Some(Ok(pid)), Some(_), None) = (w.next(), w.next().map(str::parse::<i32>), w.next(), w.next()) {
            if h == host() && !sys::process_alive(pid) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}
/// Gives a finished file the first free name.
fn give_name(part: &Path, want: &Path) -> Result<PathBuf> {
    let mut to = want.to_path_buf();
    let mut n = 2;
    loop {
        match sys::rename_new(part, &to) {
            Ok(()) => return Ok(to),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                to = numbered(want, n);
                n += 1;
            }
            Err(e) => {
                let _ = std::fs::remove_file(part);
                return Err(e).with_context(|| format!("cannot write {}", to.display()));
            }
        }
    }
}
/// A folder with those it lies in; what was not there yet is remembered, in the order in which it was made.
fn make(dir: &Path, made: &mut Vec<PathBuf>) -> Result<()> {
    let missing: Vec<PathBuf> = dir.ancestors().take_while(|d| !d.exists()).map(Path::to_path_buf).collect();
    std::fs::create_dir_all(dir).with_context(|| format!("cannot create {}", dir.display()))?;
    made.extend(missing.into_iter().rev());
    Ok(())
}
struct Copied {
    to: PathBuf,
    /// Checksum of the original, "" without verification.
    sum: String,
    new: bool,
    /// The copy was read from the disk itself and agrees.
    proven: bool,
}
fn one(it: &Item, first: Option<&(PathBuf, String)>, verify: Verify, buf: &mut [u8], made: &mut Vec<PathBuf>, step: &mut dyn FnMut(u64, bool), cancelled: &dyn Fn() -> bool) -> Result<Copied> {
    make(it.to.parent().context("no folder")?, made)?;
    // what is there already is never replaced; when it is the same, it is the copy
    let how = if verify == Verify::Off { Verify::Xxh64 } else { verify };
    let mut original = first.filter(|_| verify != Verify::Off).map(|f| f.1.clone());
    let mut to = it.to.clone();
    let mut n = 2;
    while std::fs::symlink_metadata(&to).is_ok() {
        if std::fs::metadata(&to).is_ok_and(|m| m.is_file() && m.len() == it.size) {
            let sum = match &original {
                Some(s) => String::clone(s),
                None => original.insert(read_sum(&it.from, how, buf, cancelled)?.0).clone(),
            };
            let (there, proven) = read_sum(&to, how, buf, cancelled)?;
            if there == sum {
                let sum = if verify == Verify::Off { String::new() } else { sum };
                return Ok(Copied { to, proven: proven && verify != Verify::Off, sum, new: false });
            }
        }
        to = numbered(&it.to, n);
        n += 1;
    }
    let part = part_name(&to);
    let first = first.filter(|_| verify != Verify::Off);
    let mut r = copy(it, first, &part, verify, buf, step, cancelled);
    if first.is_some() && r.is_err() && !cancelled() {
        // the first copy is not there any more, or not what it was: the original is
        let _ = std::fs::remove_file(&part);
        r = copy(it, None, &part, verify, buf, &mut |_, v| step(0, v), cancelled);
    }
    let r = r.and_then(|(sum, proven)| {
        ensure!(!cancelled(), "cancelled");
        let to = give_name(&part, &to)?;
        life::did_file(&to);
        Ok(Copied { to, sum, new: true, proven })
    });
    if r.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    r
}
/// Copies into `part` and reads it back: (checksum, read from the disk itself).
fn copy(it: &Item, first: Option<&(PathBuf, String)>, part: &Path, verify: Verify, buf: &mut [u8], step: &mut dyn FnMut(u64, bool), cancelled: &dyn Fn() -> bool) -> Result<(String, bool)> {
    let from = first.map_or(&it.from, |f| &f.0);
    let mut src = std::fs::File::open(from).with_context(|| format!("cannot read {}", from.display()))?;
    let mut dst = std::fs::OpenOptions::new().write(true).create_new(true).open(part).with_context(|| format!("cannot write {}", part.display()))?;
    sys::uncached(&src);
    // what writing leaves in memory would answer the reading below
    let mut direct = sys::uncached(&dst);
    let mut sum = Sum::new(verify);
    let mut total = 0;
    loop {
        ensure!(!cancelled(), "cancelled");
        let n = src.read(buf).with_context(|| format!("cannot read {}", from.display()))?;
        if n == 0 {
            break;
        }
        sum.update(&buf[..n]);
        dst.write_all(&buf[..n])?;
        total += n as u64;
        step(n as u64, false);
    }
    let now = src.metadata()?;
    ensure!(total == it.size && now.len() == it.size, "it has {total} bytes instead of {}: it changed while it was copied", it.size);
    // (a copy is known by its sum: some disks keep dates to two seconds)
    ensure!(first.is_some() || now.modified().is_ok_and(|t| t == it.modified), "it changed while it was copied");
    dst.sync_all()?;
    let _ = dst.set_modified(it.modified);
    let want = sum.hex();
    if let Some(f) = first {
        ensure!(f.1 == want, "the first copy {} is not what the original was any more", f.0.display());
    }
    if verify == Verify::Off {
        return Ok((String::new(), false));
    }
    drop(dst);
    direct &= std::fs::File::open(part).is_ok_and(|f| sys::evict(&f));
    #[cfg(test)]
    let read = sys::disk_read();
    let (got, past) = read_back(part, verify, buf, &mut |n| step(n, true), cancelled)?;
    #[cfg(test)]
    tests::READ_BACK.fetch_add(sys::disk_read() - read, Relaxed);
    ensure!(got == want, "the copy differs from the original ({} {want}, copy {got}); it was removed", verify.name());
    Ok((want, direct && past))
}
fn read_back(p: &Path, v: Verify, buf: &mut [u8], step: &mut dyn FnMut(u64), cancelled: &dyn Fn() -> bool) -> Result<(String, bool)> {
    let mut f = std::fs::File::open(p)?;
    let past = sys::uncached(&f);
    let mut s = Sum::new(v);
    loop {
        ensure!(!cancelled(), "cancelled");
        let n = f.read(buf)?;
        if n == 0 {
            return Ok((s.hex(), past));
        }
        s.update(&buf[..n]);
        step(n as u64);
    }
}
/// Checksum of a file as it is on its disk: (checksum, read past the system's memory).
pub(crate) fn read_sum(p: &Path, v: Verify, buf: &mut [u8], cancelled: &dyn Fn() -> bool) -> Result<(String, bool)> {
    let gone = std::fs::File::open(p).is_ok_and(|f| sys::evict(&f));
    let (s, past) = read_back(p, v, buf, &mut |_| {}, cancelled).with_context(|| format!("cannot read {}", p.display()))?;
    Ok((s, past && gone))
}
/// "186 GB"
pub fn size(b: u64) -> String {
    let (mut v, mut u) = (b as f64, 0);
    while v >= 1000.0 && u < 5 {
        v /= 1000.0;
        u += 1;
    }
    let unit = ["B", "KB", "MB", "GB", "TB", "PB"][u];
    if u == 0 || v >= 100.0 { format!("{v:.0} {unit}") } else if v >= 10.0 { format!("{v:.1} {unit}") } else { format!("{v:.2} {unit}") }
}
fn unix(t: SystemTime) -> i64 {
    t.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}
/// Days since 1970 -> civil date, UTC.
fn utc(t: SystemTime) -> String {
    let s = unix(t);
    let (d, s) = (s.div_euclid(86400), s.rem_euclid(86400));
    let z = d + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let year = yoe + era * 400 + (month <= 2) as i64;
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", s / 3600, s / 60 % 60, s % 60)
}
fn mhl(list: &[Line], v: Verify, started: SystemTime) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let tag = if v == Verify::Md5 { "md5" } else { "xxhash64be" };
    let now = utc(SystemTime::now());
    let mut o = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<hashlist version=\"1.1\">\n  <creatorinfo>\n    <tool>Pounce {}</tool>\n    <startdate>{}</startdate>\n    <finishdate>{now}</finishdate>\n  </creatorinfo>\n",
        env!("CARGO_PKG_VERSION"),
        utc(started)
    );
    for l in list {
        o += &format!(
            "  <hash>\n    <file>{}</file>\n    <size>{}</size>\n    <lastmodificationdate>{}</lastmodificationdate>\n    <{tag}>{}</{tag}>\n    <hashdate>{now}</hashdate>\n  </hash>\n",
            esc(&l.file),
            l.size,
            utc(l.modified),
            l.sum
        );
    }
    o + "</hashlist>\n"
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::walk::tests::{close, tmp};
    use std::sync::atomic::AtomicUsize;
    /// Bytes that verifying read from disks.
    pub static READ_BACK: AtomicU64 = AtomicU64::new(0);
    fn noise(n: usize, seed: u64) -> Vec<u8> {
        let mut x = seed | 1;
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x as u8
            })
            .collect()
    }
    fn s(p: &Path) -> String {
        p.to_string_lossy().into_owned()
    }
    #[test]
    fn copies_verify_and_never_overwrite() {
        let (src, dst) = (tmp("ingest-src"), tmp("ingest-dst"));
        let big = noise(9_000_000, 7);
        std::fs::write(src.join("C0001.MP4"), &big).unwrap();
        std::fs::write(src.join("C0001M01.XML"), b"<x/>").unwrap();
        std::fs::write(src.join("C0002.MP4"), b"two").unwrap();
        let paths = vec![s(&src.join("C0001.MP4")), s(&src.join("C0002.MP4"))];
        let p = plan(&paths, &dst, "Card A").unwrap();
        assert_eq!((p.items.len(), p.bytes), (3, 9_000_007));
        let calls = AtomicUsize::new(0);
        let r = run(&p, Verify::Xxh64, &|_| { calls.fetch_add(1, Relaxed); }, &|| false).unwrap();
        assert_eq!((r.copied.len(), r.existing.len(), r.failed.len(), r.verified), (3, 0, 0, 3));
        assert!(r.proven() && r.note.is_empty(), "{r:?}");
        assert!(calls.load(Relaxed) >= 3);
        assert_eq!(std::fs::read(dst.join("Card A/C0001.MP4")).unwrap(), big);
        let list = std::fs::read_to_string(&r.list).unwrap();
        assert!(list.contains("<file>C0001M01.XML</file>") && list.contains("<xxhash64be>"), "{list}");
        // again: everything is there already, checked with the checksum that was asked for, and listed
        let r = run(&p, Verify::Md5, &|_| {}, &|| false).unwrap();
        assert_eq!((r.copied.len(), r.existing.len(), r.verified), (0, 3, 3));
        let list = std::fs::read_to_string(&r.list).unwrap();
        assert_eq!((list.matches("<file>").count(), list.matches("<md5>").count()), (3, 3), "{list}");
        // same name, other contents: both stay
        std::fs::write(src.join("C0002.MP4"), b"other").unwrap();
        let p = plan(&paths, &dst, "Card A").unwrap();
        let r = run(&p, Verify::Md5, &|_| {}, &|| false).unwrap();
        assert_eq!(r.copied.len(), 1);
        assert_eq!(std::fs::read(dst.join("Card A/C0002.MP4")).unwrap(), b"two");
        assert_eq!(std::fs::read(dst.join("Card A/C0002 2.MP4")).unwrap(), b"other");
        // without verification nothing is claimed
        let r = run(&p, Verify::Off, &|_| {}, &|| false).unwrap();
        assert_eq!((r.existing.len(), r.verified, r.proven(), r.list.as_str()), (3, 0, false, ""));
    }
    /// B-4: whatever cannot be read is named, so that nobody formats the card.
    #[test]
    fn what_cannot_be_read_is_told() {
        let (src, dst) = (tmp("ingest-closed"), tmp("ingest-closed-dst"));
        for f in ["DCIM/100/A.MOV", "DCIM/101/B.MOV", "DCIM/102/C.MOV"] {
            std::fs::create_dir_all(src.join(f).parent().unwrap()).unwrap();
            std::fs::write(src.join(f), f).unwrap();
        }
        close(&src.join("DCIM/101"));
        close(&src.join("DCIM/102/C.MOV"));
        let p = plan(&[s(&src)], &dst, "x").unwrap();
        assert_eq!((p.items.len(), p.missed.len()), (2, 1));
        let r = run(&p, Verify::Xxh64, &|_| {}, &|| false).unwrap();
        assert_eq!((r.copied.len(), r.verified, r.proven()), (1, 1, false));
        let failed: Vec<&str> = r.failed.iter().map(|f| f.0.as_str()).collect();
        assert_eq!(failed.len(), 2, "{:?}", r.failed);
        assert!(failed[0].ends_with("DCIM/101") && failed[1].ends_with("DCIM/102/C.MOV"), "{:?}", r.failed);
        assert!(r.failed[0].1.contains("permission denied"), "{:?}", r.failed);
        // a folder beside a clip that may not be listed: its companions are unknown
        let (d, clip) = (src.join("DCIM/100"), src.join("DCIM/100/A.MOV"));
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o311)).unwrap();
        }
        let p = plan(&[s(&clip)], &dst, "y").unwrap();
        assert_eq!((p.items.len(), p.missed.len()), (1, 1), "{:?}", p.missed);
        let _ = tmp("ingest-closed");
    }
    /// B-4: a second look at the end finds what came or changed meanwhile.
    #[test]
    fn what_changes_during_the_copy_is_told() {
        let (src, dst) = (tmp("ingest-alive"), tmp("ingest-alive-dst"));
        for i in 0..3 {
            std::fs::write(src.join(format!("C{i}.MOV")), noise(1_000_000, i + 1)).unwrap();
        }
        let p = plan(&[s(&src)], &dst, "x").unwrap();
        let once = AtomicUsize::new(0);
        let r = run(
            &p,
            Verify::Xxh64,
            &|pr| {
                if pr.file == 1 && once.fetch_add(1, Relaxed) == 0 {
                    std::fs::write(src.join("C9.MOV"), b"new").unwrap();
                    // the third one is written on, the first was copied already
                    std::fs::write(src.join("C2.MOV"), b"longer or shorter").unwrap();
                    std::fs::write(src.join("C0.MOV"), noise(1_000_000, 99)).unwrap();
                }
            },
            &|| false,
        )
        .unwrap();
        let mut failed: Vec<(&str, &str)> = r.failed.iter().map(|f| (file_name(&f.0), f.1.as_str())).collect();
        failed.sort();
        assert_eq!(failed.len(), 3, "{failed:?}");
        assert!(failed[0].0 == "C0.MOV" && failed[0].1.contains("changed"), "{failed:?}");
        assert!(failed[1].0 == "C2.MOV" && failed[1].1.contains("changed"), "{failed:?}");
        assert!(failed[2].0 == "C9.MOV" && failed[2].1.contains("appeared"), "{failed:?}");
        assert!(!r.proven());
    }
    /// B-5: the checksum is that of the disk, not of the memory that the copy left behind.
    #[test]
    fn verification_reads_the_disk() {
        let (src, dst) = (tmp("ingest-disk"), tmp("ingest-disk-dst"));
        let n = 64 << 20;
        std::fs::write(src.join("A.MOV"), noise(n, 3)).unwrap();
        std::fs::write(src.join("B.MOV"), noise(100_001, 5)).unwrap();
        let p = plan(&[s(&src)], &dst, "x").unwrap();
        // everything that verifying reads in this process is counted; other tests can only add to it, so the least of some rounds is looked at
        let mut least = u64::MAX;
        for _ in 0..3 {
            let _ = std::fs::remove_dir_all(dst.join("x"));
            let a = READ_BACK.load(Relaxed);
            let r = run(&p, Verify::Xxh64, &|_| {}, &|| false).unwrap();
            assert_eq!(r.verified, 2, "{r:?}");
            least = least.min(READ_BACK.load(Relaxed) - a);
        }
        assert!(least >= n as u64, "{least} bytes of {n} were read from the disk");
    }
    /// B-16: what was copied before a cancel is listed, and what was there already is listed by the next run.
    #[test]
    fn interrupted_copies_are_listed() {
        let (src, dst) = (tmp("ingest-cancel"), tmp("ingest-cancel-dst"));
        for i in 0..5u64 {
            std::fs::write(src.join(format!("C{i}.MOV")), noise(3_000_000, i + 1)).unwrap();
        }
        let p = plan(&[s(&src)], &dst, "x").unwrap();
        let n = AtomicUsize::new(0);
        let r = run(&p, Verify::Xxh64, &|p| n.store(p.file, Relaxed), &|| n.load(Relaxed) >= 3).unwrap();
        assert!(r.cancelled && !r.proven());
        assert_eq!((r.copied.len(), r.verified), (3, 3));
        assert_eq!(std::fs::read_to_string(&r.list).unwrap().matches("<file>").count(), 3);
        let r2 = run(&p, Verify::Xxh64, &|_| {}, &|| false).unwrap();
        assert_eq!((r2.copied.len(), r2.existing.len(), r2.verified, r2.proven()), (2, 3, 5, true));
        assert_eq!(std::fs::read_to_string(&r2.list).unwrap().matches("<file>").count(), 5);
        // both lists are there
        assert!(Path::new(&r.list).exists() && r.list != r2.list);
        // whole files only
        let w = walk(&dst, Limits::default(), &|_| true, &|| false);
        assert!(w.found.iter().all(|f| f.size == 3_000_000 || f.path.extension().is_some_and(|e| e == "mhl")), "{:?}", w.found);
        assert!(std::fs::read_dir(dst.join("x")).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().ends_with(".part")));
    }
    /// B-17: two cards called "Untitled" at once.
    #[test]
    fn two_copies_into_one_folder() {
        for round in 0..20u8 {
            let (a, b, dst) = (tmp("ingest-two-a"), tmp("ingest-two-b"), tmp("ingest-two"));
            std::fs::write(a.join("C0001.MP4"), vec![1u8; 2_000_000]).unwrap();
            // of the same size in every other round
            std::fs::write(b.join("C0001.MP4"), vec![2u8; 2_000_000 + (round % 2) as usize]).unwrap();
            let pa = plan(&[s(&a.join("C0001.MP4"))], &dst, "Untitled").unwrap();
            let pb = plan(&[s(&b.join("C0001.MP4"))], &dst, "Untitled").unwrap();
            let (ra, rb) = std::thread::scope(|t| {
                let x = t.spawn(|| run(&pa, Verify::Xxh64, &|_| {}, &|| false).unwrap());
                let y = t.spawn(|| run(&pb, Verify::Xxh64, &|_| {}, &|| false).unwrap());
                (x.join().unwrap(), y.join().unwrap())
            });
            for (r, v) in [(&ra, 1u8), (&rb, 2)] {
                assert!(r.proven() && r.copied.len() == 1, "{r:?}");
                assert!(std::fs::read(&r.copied[0]).unwrap().iter().all(|x| *x == v), "{r:?}");
            }
            assert_ne!(ra.copied, rb.copied);
            assert_ne!(ra.list, rb.list);
        }
        // the same card twice: one copy, the other one finds it
        let (a, dst) = (tmp("ingest-two-a"), tmp("ingest-two"));
        for i in 0..4u64 {
            std::fs::write(a.join(format!("C{i}.MP4")), noise(500_000, i + 1)).unwrap();
        }
        let p = plan(&[s(&a)], &dst, "Untitled").unwrap();
        let v: Vec<Report> = std::thread::scope(|t| {
            let h: Vec<_> = (0..3).map(|_| t.spawn(|| run(&p, Verify::Xxh64, &|_| {}, &|| false).unwrap())).collect();
            h.into_iter().map(|h| h.join().unwrap()).collect()
        });
        assert!(v.iter().all(Report::proven), "{v:?}");
        assert_eq!(v.iter().map(|r| r.copied.len()).sum::<usize>(), 4);
        // a copy that waits for another one can be cancelled
        let folder = dst.join("Untitled");
        let held = Claim::wait(&folder, &mut || {}, &|| false).unwrap();
        let waited = AtomicUsize::new(0);
        let r = run(&p, Verify::Xxh64, &|x| { waited.fetch_add(x.waiting as usize, Relaxed); }, &|| waited.load(Relaxed) > 1).unwrap();
        assert!(r.cancelled && r.copied.is_empty());
        drop(held);
    }
    #[test]
    fn part_names_and_names_are_exclusive() {
        let d = tmp("ingest-names");
        assert_ne!(part_name(&d.join("A.MOV")), part_name(&d.join("A.MOV")));
        // what a dead process of this Mac left is removed, what another one may be writing stays
        let mine = format!(".B.MOV.{}-{}-0.part", host(), std::process::id());
        let dead = format!(".B.MOV.{}-99999999-0.part", host());
        for f in [mine.as_str(), &dead, ".B.MOV.00000000-99999999-0.part", ".B.MOV.part", "C.part"] {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        sweep(&d);
        let left = |f: &str| d.join(f).exists();
        assert!(left(&mine) && !left(&dead) && left(".B.MOV.00000000-99999999-0.part") && left(".B.MOV.part") && left("C.part"));
        std::fs::write(d.join("A.MOV"), b"mine").unwrap();
        std::fs::write(d.join("x"), b"new").unwrap();
        assert_eq!(sys::rename_new(&d.join("x"), &d.join("A.MOV")).unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(give_name(&d.join("x"), &d.join("A.MOV")).unwrap(), d.join("A 2.MOV"));
        assert_eq!((std::fs::read(d.join("A.MOV")).unwrap(), std::fs::read(d.join("A 2.MOV")).unwrap()), (b"mine".to_vec(), b"new".to_vec()));
    }
    /// A damaged copy is found and not kept.
    #[test]
    fn a_damaged_copy_is_removed() {
        let (src, dst) = (tmp("ingest-damage"), tmp("ingest-damage-dst"));
        std::fs::write(src.join("A.MOV"), noise(8_000_000, 1)).unwrap();
        let p = plan(&[s(&src.join("A.MOV"))], &dst, "x").unwrap();
        let asked = AtomicUsize::new(0);
        let damage = || {
            // before the second part is read the first one is written: somebody writes into it
            if asked.fetch_add(1, Relaxed) == 2 {
                for e in std::fs::read_dir(dst.join("x")).unwrap().flatten() {
                    use std::os::unix::fs::FileExt;
                    if e.file_name().to_string_lossy().ends_with(".part") {
                        std::fs::OpenOptions::new().write(true).open(e.path()).unwrap().write_all_at(b"damage", 100).unwrap();
                    }
                }
            }
            false
        };
        let r = run(&p, Verify::Xxh64, &|_| {}, &damage).unwrap();
        assert!(r.copied.is_empty() && r.failed.len() == 1 && r.failed[0].1.contains("differs"), "{r:?}");
        assert!(!dst.join("x/A.MOV").exists() && r.verified == 0);
        // nothing is left of it
        assert_eq!(std::fs::read_dir(dst.join("x")).unwrap().count(), 0);
    }
    #[test]
    fn sizes_and_dates() {
        assert_eq!((size(512), size(1_500), size(186_000_000_000)), ("512 B".into(), "1.50 KB".into(), "186 GB".into()));
        assert_eq!(utc(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000)), "2023-11-14T22:13:20Z");
    }
}
