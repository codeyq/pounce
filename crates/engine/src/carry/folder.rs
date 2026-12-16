//! A project with its media in one folder: every copy is read back from the disk and compared, the list of contents carries the checksums, and
//! the folder gets its name when all of it is there. The folder opens like any project; restoring copies it somewhere else and compares again.
use super::added::{Added, Uses};
use super::inside;
use super::package::{self, Cut, Item, Kind, MANIFEST, Manifest, Options, Restored, Stage, Watch, Written};
use crate::hash::{Sum, Verify};
use crate::ingest;
use pn_base::*;
use pn_model::*;
use std::io::{Read, Write};
use std::path::Path;
use std::time::SystemTime;

/// Copies a file; with `verify` the copy is read back from the disk and compared. Returns the checksum of what was read.
pub fn copy_file(from: &Path, to: &Path, (size, modified): (u64, SystemTime), verify: bool, buf: &mut [u8], w: &Watch, step: &mut dyn FnMut(u64)) -> Result<String> {
    let (mut src, _) = pn_base::bounded::open(from).map_err(|e| anyhow!("{}: {}", from.display(), crate::walk::why(&e)))?;
    let mut out = Output::create(to, Taken::Fail)?;
    let mut sum = Sum::new(Verify::Xxh64);
    let mut total = 0;
    loop {
        w.go()?;
        let n = src.read(buf).with_context(|| format!("cannot read {}", from.display()))?;
        if n == 0 {
            break;
        }
        sum.update(&buf[..n]);
        out.write_all(&buf[..n]).with_context(|| format!("cannot write {}", to.display()))?;
        total += n as u64;
        step(n as u64);
    }
    let now = src.metadata()?;
    ensure!(total == size && now.len() == size && now.modified().is_ok_and(|t| t == modified), "{} changed while it was copied", from.display());
    out.commit()?;
    if let Ok(f) = std::fs::File::options().write(true).open(to) {
        let _ = f.set_modified(modified);
    }
    let sum = sum.hex();
    if verify {
        let made = Seen::of(to);
        let mut look = || -> Result<()> {
            let (got, _) = ingest::read_sum(to, Verify::Xxh64, buf, w.cancelled)?;
            ensure!(got == sum, "the copy of {} differs from it (xxHash64 {sum}, copy {got})", from.display());
            Ok(())
        };
        // (one that is not proven does not stay)
        if let Err(e) = look() {
            made.into_iter().for_each(|s| _ = s.remove_exactly(to));
            return Err(e);
        }
        step(size);
    }
    Ok(sum)
}
/// Writes the folder. `plan_cut` says which part of a movie can be taken out, `cut` takes it out.
pub fn archive(p: &Project, to: &Path, o: &Options, w: &Watch) -> Result<Written> {
    let cutter = |m: &MediaItem, r: &[(Time, Time)]| super::trim::plan(Path::new(&m.path), r).ok().flatten().map(|x| Cut { from: x.0, to: x.1 });
    let mut pre = package::prepare(p, o, &cutter)?;
    let stage = Stage::new(to)?;
    let total: u64 = pre.copies.iter().map(|c| c.item.size).sum();
    package::room(&stage.dir, total)?;
    let passes = if o.verify { 2 } else { 1 };
    let mut done = 0u64;
    let mut buf = vec![0u8; 4 << 20];
    let mut files = vec![];
    let copies = std::mem::take(&mut pre.copies);
    for c in &copies {
        w.go()?;
        let at = inside(&stage.dir, &c.item.path)?;
        let dir = at.parent().context("no folder")?;
        pn_base::ground::folder(dir)?;
        let name = file_name(&c.item.path);
        let start = done;
        let mut item = c.item.clone();
        match &c.cut {
            Some(k) => {
                super::trim::write(&c.from, &at, (k.from, k.to), &mut |f| {
                    (w.progress)((start as f64 + f * c.item.size as f64) / (total * passes).max(1) as f64, name);
                    w.go()
                })?;
                (item.xxh64, item.size) = (ingest::read_sum(&at, Verify::Xxh64, &mut buf, w.cancelled)?.0, std::fs::metadata(&at)?.len());
                // (the film knows what was cut for it, as it knew the whole: whoever goes on with the archive hands it on)
                for f in pre.films_mut() {
                    for id in &item.media {
                        let Some(m) = f.media.get(id).filter(|m| m.path == item.path) else { continue };
                        let i = pn_gpu::autorelease(|| pn_media::probe_as(&at, &m.source())).with_context(|| format!("the part of {} cannot be read", c.from.display()))?;
                        let x = &mut f.media_mut(*id)?.info;
                        (x.fingerprint, x.file_size, x.mtime_ns) = (i.fingerprint, i.file_size, i.mtime_ns)
                    }
                }
            }
            // (what was measured can be measured again, and a cache is cleared while an archive is made: nothing else waits for it)
            None if c.item.kind == Kind::Cache => {
                let sum = copy_file(&c.from, &at, (c.item.size, c.modified), o.verify, &mut buf, w, &mut |n| done += n);
                w.go()?;
                match sum.ok().filter(|_| c.same()) {
                    Some(sum) => item.xxh64 = sum,
                    None => {
                        let _ = std::fs::remove_file(&at);
                        let of = item.media.iter().find_map(|id| pre.project.media.get(id)).map_or(name.to_string(), |m| m.name.clone());
                        pre.manifest.left_out.push(package::LeftOut { what: of, why: package::measured_anew(name).into() });
                        done = start + c.item.size * passes;
                        continue;
                    }
                }
            }
            None => {
                let sum = copy_file(&c.from, &at, (c.item.size, c.modified), o.verify, &mut buf, w, &mut |n| {
                    done += n;
                    (w.progress)(done as f64 / (total * passes).max(1) as f64, name)
                })
                .with_context(|| format!("cannot archive {}", c.from.display()))?;
                ensure!(c.same(), "{} changed while it was copied", c.from.display());
                item.xxh64 = sum;
            }
        }
        done = start + c.item.size * passes;
        files.push(item);
    }
    // (what is the person's own, and locked with a key, is locked there too; what is for others can be read: `pn_model::sealed`)
    let film = pre.film()?;
    let text = if o.keep_private { pn_model::serialize::project_bytes(&film, None)? } else { package::project_text(&film, false)? };
    pn_model::load::check_size(&text)?;
    let file = inside(&stage.dir, &pre.manifest.project)?;
    write_output(&file, text.as_bytes(), Taken::Fail)?;
    // (whoever is told that it is done may wipe the card)
    pre.manifest.left_out.extend(super::opened::look(&pre, &copies, &stage.dir, &text, w)?);
    // (as every film that Pounce writes: `pn_model::older::writer`)
    pn_model::older::note_written(&file, text.as_bytes(), pre.project.next_id);
    let written = pn_model::older::written(text.as_bytes(), pre.project.next_id);
    files.insert(0, Item { path: pre.manifest.project.clone(), kind: Kind::Project, size: text.len() as u64, xxh64: package::sum_of(text.as_bytes()), written, ..Default::default() });
    pre.manifest.files = files;
    write_output(&stage.dir.join(MANIFEST), as_text(&pre.manifest)?.as_bytes(), Taken::Fail)?;
    w.go()?;
    let path = stage.finish()?;
    // (what it names outside of itself was let in here: `pn_model::fence`)
    if o.keep_private {
        pn_model::fence::wrote(&pre.project, &path.join(&pre.manifest.project))
    }
    Ok(Written { path: path.join(&pre.manifest.project), files: pre.manifest.files.len(), bytes: pre.manifest.bytes(), left_out: pre.manifest.left_out, fonts: pre.manifest.fonts, verified: o.verify })
}
pub fn contents(dir: &Path) -> Result<Manifest> {
    Ok(listed(&bytes(dir)?).with_context(|| format!("{} is no archive", dir.display()))?.0)
}
fn bytes(dir: &Path) -> Result<Vec<u8>> {
    let f = dir.join(MANIFEST);
    pn_base::bounded::read(&f, pn_base::bounded::DOCUMENT).map_err(|e| anyhow!("{}: {}", f.display(), crate::walk::why(&e)))
}
/// Sixteen zeros, where the sum of a list stands while it is made.
const BLANK: &str = "0000000000000000";
fn key(sum: &str) -> String {
    format!("\"sum\": \"{sum}\"")
}
/// The list as it is written, with its own sum.
fn as_text(m: &Manifest) -> Result<String> {
    let t = serde_json::to_string_pretty(&Manifest { sum: BLANK.into(), ..m.clone() })?;
    let sum = package::sum_of(t.as_bytes());
    Ok(t.replacen(&key(BLANK), &key(&sum), 1))
}
/// The list of contents, and whether it is as it was written: what is wrong with it.
fn listed(b: &[u8]) -> Result<(Manifest, Option<String>)> {
    let v: serde_json::Value = serde_json::from_slice(b).context("its list of contents cannot be read")?;
    let why = whole(b, &v).err().map(|e| format!("{e:#}"));
    match (Manifest::read(b), why) {
        (Err(_), _) if v.get("sum").is_none() && v["format"] != package::FORMAT => bail!("{}", package::NOT_OURS),
        (Ok(m), why) => Ok((m, why)),
        // (what it says in what is damaged is not what it is)
        (Err(_), Some(why)) => bail!("{why}"),
        (Err(e), None) => Err(e),
    }
}
/// The list of an archive, when it is as it was written.
pub(super) fn whole_list(dir: &Path) -> Option<Manifest> {
    listed(&bytes(dir).ok()?).ok().filter(|l| l.1.is_none()).map(|l| l.0)
}
/// A file of an archive is the one that its list has.
pub(super) fn as_written(dir: &Path, f: &Item) -> bool {
    let Ok(at) = inside(dir, &f.path) else { return false };
    let sum = || ingest::read_sum(&at, Verify::Xxh64, &mut vec![0u8; 1 << 20], &|| false);
    std::fs::symlink_metadata(&at).ok().filter(|m| m.is_file()).zip(sum().ok()).is_some_and(|(m, s)| unlike(f, m.len(), &s.0).is_none())
}
fn whole(b: &[u8], v: &serde_json::Value) -> Result<()> {
    if let Some(sum) = v.get("sum") {
        let (t, k) = (std::str::from_utf8(b)?, key(sum.as_str().unwrap_or("")));
        ensure!(t.matches(&k).count() == 1 && package::sum_of(t.replacen(&k, &key(BLANK), 1).as_bytes()) == sum.as_str().unwrap_or(""), "the list of contents is not as it was written: its checksum is another one");
        return Ok(());
    }
    // a key with a wrong letter is none: what stood there would be left out
    fn known(a: &serde_json::Value, of: &serde_json::Value) -> Option<String> {
        use serde_json::Value::*;
        match (a, of) {
            (Object(x), Object(y)) => x.iter().find_map(|(k, v)| y.get(k).map_or(Some(k.clone()), |w| known(v, w))),
            (Array(x), Array(y)) => x.iter().zip(y).find_map(|(v, w)| known(v, w)),
            _ => None,
        }
    }
    if let Ok(m) = serde_json::from_value::<Manifest>(v.clone())
        && let Some(k) = known(v, &serde_json::to_value(&m)?)
    {
        bail!("the list of contents is not as it was written: there is no '{k}'")
    }
    Ok(())
}
/// A project that Pounce saves in its archive is the archive's from then on: the list has the sum of what was saved. A list that is not whole stays as it is,
/// and so does one of something else.
pub fn saved(path: &Path, text_of: &[u8]) {
    let Some(dir) = path.parent().filter(|d| d.join(MANIFEST).is_file()) else { return };
    let put = || -> Result<()> {
        // (a folder of something else may have a list of that name)
        let b = bytes(dir)?;
        if !String::from_utf8_lossy(&b).contains(package::FORMAT) {
            return Ok(());
        }
        let (mut m, why) = listed(&b)?;
        let name = file_name(&path.to_string_lossy()).to_string();
        if m.project != name {
            return Ok(());
        }
        if let Some(why) = why {
            bail!("{why}; it was not changed")
        }
        let Some(it) = m.files.iter_mut().find(|f| f.kind == Kind::Project && f.path == name) else { return Ok(()) };
        (it.size, it.xxh64) = (text_of.len() as u64, package::sum_of(text_of));
        // (a list without a sum does not get one: nobody knows whether the rest of it is as it was)
        let t = if m.sum.is_empty() { serde_json::to_string_pretty(&m)? } else { as_text(&m)? };
        write_atomic(&dir.join(MANIFEST), t.as_bytes())
    };
    if let Err(e) = put() {
        logw!("carry", "{}: {e:#}", dir.join(MANIFEST).display())
    }
}
/// The project of an archive is another one than the list says.
pub fn project_changed(dir: &Path) -> bool {
    let Ok(m) = contents(dir) else { return false };
    let is = pn_base::bounded::read(&dir.join(&m.project), pn_base::bounded::PROJECT).unwrap_or_default();
    m.files.iter().any(|x| x.kind == Kind::Project && x.path == m.project && unlike(x, is.len() as u64, &package::sum_of(&is)).is_some())
}
/// What a look at an archive says.
#[derive(Default)]
pub struct Checked {
    pub contents: Manifest,
    /// What is not as it was written: (file, why).
    pub damaged: Vec<(String, String)>,
    /// The project file is another one than the one that was archived, or saved in it.
    pub project_changed: bool,
    /// The list has a sum of its own: that it is as it was written is known.
    pub list_has_sum: bool,
    /// What people have put into the folder since: it can be read, and no checksum of it is known.
    pub added: Vec<String>,
    /// What the project uses and does not lie in the folder: where it does.
    pub elsewhere: Vec<String>,
}
const CHANGED: &str = "it is not the project that was archived, and no Pounce that keeps archives saved it here: another program, an older Pounce or the disk changed it. Open it and look; saving it makes it the archive's";
/// Why a file of it is not the one that was written; `sum` and its length as they are now.
fn unlike(f: &Item, size: u64, sum: &str) -> Option<String> {
    if f.xxh64.is_empty() {
        return Some("the list of contents has no checksum of it".into());
    }
    let other = size != f.size || sum != f.xxh64;
    match f.kind {
        _ if !other => None,
        Kind::Project => Some(CHANGED.into()),
        _ if size != f.size => Some(format!("{size} bytes instead of {}", f.size)),
        _ => Some("its checksum is another one".into()),
    }
}
/// Reads everything and compares it with the list.
pub fn verify(dir: &Path, w: &Watch) -> Result<Checked> {
    let mut out = Checked::default();
    match listed(&bytes(dir)?) {
        Ok((m, why)) => {
            out.list_has_sum = !m.sum.is_empty();
            out.damaged.extend(why.map(|why| (MANIFEST.to_string(), why)));
            out.contents = m
        }
        // (a list that is none at all is of no archive)
        Err(e) if !format!("{e:#}").contains(package::NOT_OURS) && !format!("{e:#}").contains("newer Pounce") => {
            out.damaged.push((MANIFEST.into(), format!("{e:#}")));
            return Ok(out);
        }
        Err(e) => return Err(e.context(format!("{} is no archive", dir.display()))),
    }
    let more = Added::of(dir, &out.contents);
    let total = (out.contents.bytes() + more.bytes()).max(1);
    let mut done = 0u64;
    let mut buf = vec![0u8; 4 << 20];
    let mut film = None;
    for f in &out.contents.files {
        w.go()?;
        (w.progress)(done as f64 / total as f64, file_name(&f.path));
        let at = inside(dir, &f.path)?;
        let why = match std::fs::metadata(&at) {
            Err(e) => Some(crate::walk::why(&e)),
            Ok(x) if x.len() != f.size && f.kind != Kind::Project => unlike(f, x.len(), ""),
            Ok(x) => match ingest::read_sum(&at, Verify::Xxh64, &mut buf, w.cancelled) {
                Ok((s, _)) => unlike(f, x.len(), &s),
                Err(_) if (w.cancelled)() => return w.go().map(|_| out),
                Err(e) => Some(format!("{e:#}")),
            },
        };
        if f.kind == Kind::Project {
            out.project_changed = why.is_some();
            match pn_model::serialize::load_project(&at) {
                Ok(p) => film = Some(p).filter(|_| f.path == out.contents.project).or(film),
                Err(e) => {
                    out.damaged.push((f.path.clone(), format!("{e:#}")));
                    done += f.size;
                    continue;
                }
            }
        }
        out.damaged.extend(why.map(|why| (f.path.clone(), why)));
        done += f.size;
    }
    // what people have put there since: whether it can be read
    for (f, size) in &more.files {
        w.go()?;
        (w.progress)(done as f64 / total as f64, file_name(f));
        if let Err(e) = ingest::read_sum(&dir.join(f), Verify::Xxh64, &mut buf, w.cancelled) {
            w.go()?;
            out.damaged.push((f.clone(), format!("{e:#}")))
        }
        done += size;
    }
    out.added = more.names();
    out.damaged.extend(more.left.into_iter().map(|l| (l.what, l.why)));
    // and what the project looks for there by now
    if let Some(u) = film.map(|p| Uses::of(&p, dir)) {
        let told = |name: &str, at: &str| out.contents.left_out.iter().any(|l| l.what == name || l.what == file_name(at)) || out.damaged.iter().any(|d| d.0 == at);
        let gone: Vec<(String, String)> = u.missing.into_iter().filter(|(name, at)| !told(name, at)).map(|x| (x.1, "the project uses it, and it is not there".into())).collect();
        out.damaged.extend(gone);
        out.elsewhere = u.elsewhere
    }
    out.elsewhere.extend(more.away);
    Ok(out)
}
/// Copies an archive to a new folder, with what people have put into it since (`added`); every file of its list is compared with that, nothing is kept when one differs. `anyway`: names of files that are
/// restored as they are, or left out when they are not there; their sums stay what they were, and the new folder says so too.
pub fn restore(dir: &Path, to: &Path, anyway: &[String], w: &Watch) -> Result<Restored> {
    // (what lies in an archive goes along with every restore of it: one that lay in it would be taken along by the next one, and that by the one after)
    let (real, into) = (crate::copies::real(dir), crate::copies::real(to));
    ensure!(!into.starts_with(&real), "{} lies in the archive {}: whatever lies there is restored with it from then on. Choose a folder beside the archive; nothing was restored", to.display(), dir.display());
    let b = bytes(dir)?;
    let (m, why) = listed(&b).with_context(|| format!("{} cannot be restored", dir.display()))?;
    if let Some(n) = anyway.iter().find(|n| *n != MANIFEST && !m.files.iter().any(|f| f.path == **n)) {
        bail!("anyway: there is no '{n}' in it; op=verify names what is not as it was written")
    }
    let mut taken = vec![];
    let mut accept = |name: &str, why: &str| -> Result<()> {
        let all = "op=verify names everything that is not as it was written";
        ensure!(anyway.iter().any(|n| n == name), "'{name}' is damaged: {why}; nothing was restored. anyway=[\"{name}\"] restores it as it is, {all}");
        taken.push(name.to_string());
        Ok(())
    };
    if let Some(why) = why {
        accept(MANIFEST, &why)?
    }
    let mut more = Added::of(dir, &m);
    let stage = Stage::new(to)?;
    let total = m.bytes() + more.bytes();
    package::room(&stage.dir, total)?;
    let mut done = 0u64;
    let mut buf = vec![0u8; 4 << 20];
    let mut whole = vec![];
    for f in &m.files {
        w.go()?;
        let (from, at) = (inside(dir, &f.path)?, inside(&stage.dir, &f.path)?);
        let d = at.parent().context("no folder")?;
        pn_base::ground::folder(d)?;
        let x = match std::fs::metadata(&from) {
            Ok(x) => x,
            Err(e) => {
                let why = crate::walk::why(&e);
                // (a project is nothing without its file)
                ensure!(f.kind != Kind::Project, "{}: {why}; nothing was restored", f.path);
                accept(&f.path, &why)?;
                continue;
            }
        };
        let start = done;
        let sum = copy_file(&from, &at, (x.len(), x.modified()?), true, &mut buf, w, &mut |n| {
            done += n;
            (w.progress)(done as f64 / (total * 2).max(1) as f64, file_name(&f.path))
        })
        .with_context(|| format!("cannot restore {}", f.path))?;
        if f.kind == Kind::Project {
            // (what Pounce noted of the bytes of the film goes with them: `pn_model::older::writer`; also where the folder was copied without it)
            pn_model::older::note_along(&from, &at);
            pn_model::older::note_as(&at, &f.written)
        }
        done = start + f.size * 2;
        match unlike(f, x.len(), &sum) {
            Some(why) => accept(&f.path, &why)?,
            None => whole.push(f.clone()),
        }
    }
    let added = more.take(dir, &stage.dir, &mut buf, w, &mut |n, name| {
        done += n;
        (w.progress)((done as f64 / (total * 2).max(1) as f64).min(1.0), name)
    })?;
    let film = inside(&stage.dir, &m.project)?;
    // (one that is locked with a key that is not here is opened with its code, when it is restored)
    if let Err(e) = pn_model::serialize::load_project(&film)
        && !pn_model::sealed::is(&film)
    {
        return Err(e.context(format!("'{}' cannot be read; nothing was restored", m.project)));
    }
    // what the project uses of what was added is in the list of the new folder (one that is not as it was written stays as it is)
    let own = if taken.iter().any(|n| n == MANIFEST) || added.is_empty() { vec![] } else { pn_model::serialize::load_project(&inside(dir, &m.project)?).map_or(vec![], |p| Uses::of(&p, dir).listed(&added)) };
    let mut list = m.clone();
    list.files.extend(own);
    let text = match () {
        _ if list == m => b,
        _ if m.sum.is_empty() => serde_json::to_string_pretty(&list)?.into_bytes(),
        _ => as_text(&list)?.into_bytes(),
    };
    write_output(&stage.dir.join(MANIFEST), &text, Taken::Fail)?;
    let dir = stage.finish()?;
    // (analyses that are not as they were written do not become known here)
    let left: Vec<Item> = m.files.iter().filter(|f| f.kind != Kind::Cache || whole.contains(f)).cloned().collect();
    let r = package::restored(&dir, &Manifest { files: left, ..m.clone() })?;
    let left_out = r.left_out.iter().cloned().chain(more.left).collect();
    Ok(Restored { files: m.files.len() + added.len(), bytes: m.bytes() + added.iter().map(|f| f.1).sum::<u64>(), anyway: taken, added: added.into_iter().map(|f| f.0).filter(|f| !f.starts_with('.') && !f.contains("/.")).collect(), left_out, ..r })
}
