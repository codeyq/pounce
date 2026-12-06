//! A catalogue of Lightroom (.lrcat): an SQLite file. Adobe describes its tables nowhere; what is read is what others wrote down about them (doc/lrcat_format.md of
//! lrcat-extractor, users in the forums of Adobe and of The Lightroom Queen;  says what is from where). So a column that is not there is done without.
//!
//! It is opened so that it cannot be written, and where Lightroom has it open a copy of it is read.
use super::*;
use pn_base::sys::sqlite::{Cell, Db};
use std::collections::{BTreeMap, HashMap};

/// A photo as the catalogue has it.
#[derive(Clone, Debug, Default)]
pub(super) struct Image {
    pub id: i64,
    /// Where its file is, or was; `there`: it is.
    pub path: PathBuf,
    pub there: bool,
    /// Of a virtual copy: whose.
    pub copy_of: Option<i64>,
    pub rating: i8,
    /// 1 picked, -1 rejected.
    pub pick: i8,
    pub label: Option<String>,
    pub orientation: Option<u8>,
    pub keywords: Vec<String>,
    /// The name of its folder: the folder itself and the one that it is in.
    pub folder: [String; 2],
}
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Album {
    /// The sets that it lies in, from the outermost.
    pub within: Vec<String>,
    pub name: String,
    pub images: Vec<i64>,
}
#[derive(Default)]
pub(super) struct Contents {
    pub images: Vec<Image>,
    pub albums: Vec<Album>,
    /// Albums that look for their photos by rules.
    pub smart: Vec<String>,
    /// Photos that lie on each other, the uppermost first.
    pub stacks: Vec<Vec<i64>>,
    /// Films that it has as well.
    pub films: usize,
}
/// Files that were made for a copy; they go with it.
struct Copied {
    dir: PathBuf,
    file: PathBuf,
}
impl Copied {
    fn with(&self, end: &str) -> PathBuf {
        ended(&self.file, end)
    }
}
impl Drop for Copied {
    fn drop(&mut self) {
        // (by their names; the folder only when it is empty)
        ["", "-wal", "-shm", "-journal"].iter().for_each(|e| drop(std::fs::remove_file(self.with(e))));
        let _ = std::fs::remove_dir(&self.dir);
    }
}
fn ended(f: &Path, end: &str) -> PathBuf {
    let mut n = f.as_os_str().to_os_string();
    n.push(end);
    n.into()
}
/// Somebody has it open, or left it so.
fn in_use(f: &Path) -> bool {
    ended(f, ".lock").exists() || ["-wal", "-journal"].iter().any(|e| std::fs::metadata(ended(f, e)).is_ok_and(|m| m.len() > 0))
}
/// A copy in a temporary folder, with what was not written into the catalogue yet. Of a moment in which nothing was written meanwhile.
fn copied(f: &Path) -> Result<Copied> {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!("pounce-catalogue-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir(&dir).with_context(|| format!("cannot make {}", dir.display()))?;
    let c = Copied { file: dir.join("catalogue"), dir };
    let now = || ["", "-wal", "-journal"].map(|e| std::fs::metadata(ended(f, e)).ok().map(|m| (m.len(), m.modified().ok())));
    for _ in 0..5 {
        let was = now();
        for (e, there) in ["", "-wal", "-journal"].iter().zip(&was) {
            let _ = std::fs::remove_file(c.with(e));
            if there.is_some() {
                std::fs::copy(ended(f, e), c.with(e)).with_context(|| format!("cannot copy {}", f.display()))?;
            }
        }
        if now() == was {
            return Ok(c);
        }
    }
    bail!("{} is being written all the time: close Lightroom and try again", f.display())
}
pub(super) struct Catalogue {
    db: Db,
    tables: BTreeMap<String, Vec<String>>,
    file: PathBuf,
    _copy: Option<Copied>,
}
impl Catalogue {
    pub fn open(f: &Path) -> Result<Catalogue> {
        ensure!(f.is_file(), "{} is no file", f.display());
        ensure!(pn_base::bounded::head(f, 16)?.starts_with(b"SQLite format 3\0"), "{} is no catalogue of Lightroom", f.display());
        let copy = if in_use(f) { Some(copied(f)?) } else { None };
        let db = match &copy {
            Some(c) => Db::open_copy(&c.file),
            None => Db::open(f),
        }?;
        let why = || format!("{} cannot be read; Lightroom mends a damaged catalogue when it opens it", f.display());
        let tables = db.tables().with_context(why)?;
        ensure!(["Adobe_images", "AgLibraryFile", "AgLibraryFolder", "AgLibraryRootFolder"].iter().all(|t| tables.contains_key(*t)), "{} is no catalogue of Lightroom: it has no tables of photos", f.display());
        Ok(Catalogue { db, tables, file: f.into(), _copy: copy })
    }
    fn has(&self, table: &str, column: &str) -> bool {
        self.tables.get(table).is_some_and(|c| c.iter().any(|x| x == column))
    }
    /// A column where there is one.
    fn col(&self, short: &str, table: &str, column: &str) -> String {
        if self.has(table, column) { format!("{short}.{column}") } else { "NULL".into() }
    }
    fn rows(&self, table: &str, columns: &[&str], more: &str, take: &mut dyn FnMut(&[Cell]) -> Result<()>) -> Result<()> {
        if !self.tables.contains_key(table) {
            return Ok(());
        }
        let c: Vec<String> = columns.iter().map(|c| self.col("t", table, c)).collect();
        self.asked(&format!("SELECT {} FROM {table} AS t {more}", c.join(", ")), take)
    }
    /// (what somebody who takes the rows says is said as it is)
    fn asked(&self, sql: &str, take: &mut dyn FnMut(&[Cell]) -> Result<()>) -> Result<()> {
        let mut ours = false;
        let r = self.db.rows(sql, &mut |r| take(r).inspect_err(|_| ours = true));
        if ours { r } else { r.with_context(|| format!("{} cannot be read; Lightroom mends a damaged catalogue when it opens it", self.file.display())) }
    }
    /// `folder`: where the photos lie now, when they are not where they were.
    pub fn contents(&self, folder: Option<&Path>, stop: &dyn Fn() -> bool) -> Result<Contents> {
        let mut o = Contents::default();
        let go = || { ensure!(!stop(), "cancelled; nothing was changed"); Ok(()) };
        // ------------------------------------------------ photos and their files
        let i = |c: &str| self.col("i", "Adobe_images", c);
        let sql = format!(
            "SELECT i.id_local, {}, {}, {}, {}, {}, {}, f.baseName, f.extension, d.pathFromRoot, r.absolutePath, {}, {} FROM Adobe_images AS i LEFT JOIN AgLibraryFile AS f ON f.id_local = i.rootFile \
             LEFT JOIN AgLibraryFolder AS d ON d.id_local = f.folder LEFT JOIN AgLibraryRootFolder AS r ON r.id_local = d.rootFolder ORDER BY {}, i.id_local",
            i("masterImage"), i("rating"), i("pick"), i("colorLabels"), i("orientation"), i("fileFormat"), self.col("r", "AgLibraryRootFolder", "relativePathFromCatalog"), self.col("r", "AgLibraryRootFolder", "name"), i("captureTime"),
        );
        let here = self.file.parent().unwrap_or(Path::new("/")).to_path_buf();
        let mut known: HashMap<PathBuf, bool> = HashMap::new();
        let mut there = |p: &Path| *known.entry(p.to_path_buf()).or_insert_with(|| p.is_file());
        self.asked(&sql, &mut |r| {
            go()?;
            let Some(id) = r[0].int() else { return Ok(()) };
            if r[6].text().as_deref() == Some("VIDEO") {
                o.films += 1;
                return Ok(());
            }
            let t = |i: usize| r[i].text().unwrap_or_default();
            let name = match r[8].text() {
                Some(e) => format!("{}.{e}", t(7)),
                None => t(7),
            };
            let (within, root) = (t(9), t(10));
            let was = Path::new(&root).join(&within).join(&name);
            // where it was, where it lies beside a catalogue that was moved with its photos, and where somebody says
            let mut at = vec![was.clone()];
            at.extend(r[11].text().map(|rel| here.join(rel).join(&within).join(&name)));
            at.extend(folder.into_iter().flat_map(|f| [f.join(t(12)).join(&within).join(&name), f.join(&within).join(&name)]));
            let found = at.iter().find(|p| there(p)).cloned();
            let whole = format!("{}/{}/{within}", r[12].text().filter(|_| root.is_empty()).unwrap_or_default(), root);
            let mut up = whole.split('/').filter(|d| !d.is_empty()).rev().map(str::to_string);
            let dir = [up.next().unwrap_or_default(), up.next().unwrap_or_default()];
            o.images.push(Image {
                id,
                there: found.is_some(),
                path: found.map_or(was, |p| std::fs::canonicalize(&p).unwrap_or(p)),
                copy_of: r[1].int().filter(|m| *m != 0 && *m != id),
                rating: r[2].real().filter(|v| (0.0..=5.0).contains(v)).map_or(0, |v| v.round() as i8),
                pick: r[3].real().map_or(0, |v| v.signum() as i8 * (v != 0.0) as i8),
                label: r[4].text(),
                // letters of the corners that lie above
                orientation: r[5].text().and_then(|t| ["AB", "", "CD", "", "", "BC", "", "DA"].iter().position(|o| *o == t).map(|i| i as u8 + 1)),
                keywords: vec![],
                folder: dir,
            });
            Ok(())
        })?;
        // (a virtual copy is of the file of its photo)
        let files: HashMap<i64, (PathBuf, bool, [String; 2])> = o.images.iter().filter(|x| x.copy_of.is_none()).map(|x| (x.id, (x.path.clone(), x.there, x.folder.clone()))).collect();
        for x in o.images.iter_mut().filter(|x| !x.there) {
            if let Some(f) = x.copy_of.and_then(|m| files.get(&m)) {
                (x.path, x.there, x.folder) = f.clone()
            }
        }
        let place: HashMap<i64, usize> = o.images.iter().enumerate().map(|(i, x)| (x.id, i)).collect();
        // ------------------------------------------------ keywords
        let mut words: HashMap<i64, String> = HashMap::new();
        self.rows("AgLibraryKeyword", &["id_local", "name"], "", &mut |r| { r[0].int().zip(r[1].text()).map(|(i, n)| words.insert(i, n)); Ok(()) })?;
        self.rows("AgLibraryKeywordImage", &["image", "tag"], "", &mut |r| {
            go()?;
            if let Some((i, w)) = r[0].int().and_then(|i| place.get(&i)).zip(r[1].int().and_then(|t| words.get(&t))) {
                let k = &mut o.images[*i].keywords;
                if !k.contains(w) {
                    k.push(w.clone())
                }
            }
            Ok(())
        })?;
        // ------------------------------------------------ albums
        let mut sets: BTreeMap<i64, (String, Option<i64>, String)> = BTreeMap::new();
        self.rows("AgLibraryCollection", &["id_local", "name", "parent", "creationId", "systemOnly"], "", &mut |r| {
            if let (Some(i), Some(n), false) = (r[0].int(), r[1].text(), r[4].real() == Some(1.0)) {
                sets.insert(i, (n, r[2].int(), r[3].text().unwrap_or_default()));
            }
            Ok(())
        })?;
        let mut of: HashMap<i64, Vec<(f64, i64)>> = HashMap::new();
        self.rows("AgLibraryCollectionImage", &["collection", "image", "positionInCollection"], "", &mut |r| {
            go()?;
            if let Some((c, i)) = r[0].int().zip(r[1].int()).filter(|x| place.contains_key(&x.1)) {
                of.entry(c).or_default().push((r[2].real().unwrap_or(f64::MAX), place[&i] as i64))
            }
            Ok(())
        })?;
        for (id, (name, parent, kind)) in &sets {
            let end = kind.rsplit('.').next().unwrap_or("");
            match end {
                "group" => continue,
                "smart_collection" => {
                    o.smart.push(name.clone());
                    continue;
                }
                // (slide shows, books and pages of print keep theirs under other kinds)
                "collection" | "" => {}
                _ => continue,
            }
            let (mut within, mut up) = (vec![], *parent);
            while let Some(x) = up.and_then(|u| sets.get(&u)).filter(|_| within.len() < 16) {
                within.insert(0, x.0.clone());
                up = x.1
            }
            let mut v = of.remove(id).unwrap_or_default();
            v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            o.albums.push(Album { within, name: name.clone(), images: v.iter().map(|x| o.images[x.1 as usize].id).collect() })
        }
        // ------------------------------------------------ stacks
        let mut piles: BTreeMap<i64, Vec<(f64, i64)>> = BTreeMap::new();
        self.rows("AgLibraryFolderStackImage", &["stack", "image", "position"], "", &mut |r| {
            if let Some((s, i)) = r[0].int().zip(r[1].int()).filter(|x| place.contains_key(&x.1)) {
                piles.entry(s).or_default().push((r[2].real().unwrap_or(f64::MAX), i))
            }
            Ok(())
        })?;
        for (_, mut v) in piles.into_iter().filter(|p| p.1.len() > 1) {
            v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            o.stacks.push(v.into_iter().map(|x| x.1).collect())
        }
        Ok(o)
    }
    /// What is said of photos in words (the packet that the catalogue keeps of each), and how each was developed.
    pub fn said(&self, take: &mut dyn FnMut(i64, Option<pn_interchange::xmp::Xmp>, Option<Found>) -> Result<()>) -> Result<()> {
        // a table of settings decides over the packet: that one is as old as the last time it was written
        let mut done: std::collections::HashSet<i64> = Default::default();
        let mut bad = 0;
        self.rows("Adobe_imageDevelopSettings", &["image", "text"], "WHERE t.text IS NOT NULL", &mut |r| {
            let Some((i, b)) = r[0].int().zip(r[1].bytes()) else { return Ok(()) };
            let s = crs::unpacked(b).ok().and_then(|b| crs::table(&String::from_utf8_lossy(&b)).ok());
            match s {
                // (a photo that nobody touched has the settings that it began with: they are none)
                Some(settings) => {
                    done.insert(i);
                    take(i, None, Some(Found { settings, orientation: None }))?
                }
                None => bad += 1,
            }
            Ok(())
        })?;
        self.rows("Adobe_AdditionalMetadata", &["image", "xmp"], "WHERE t.xmp IS NOT NULL", &mut |r| {
            let Some((i, b)) = r[0].int().zip(r[1].bytes()) else { return Ok(()) };
            let Ok(packet) = crs::unpacked(b) else { return Ok(()) };
            let words = pn_interchange::xmp::read(&packet).ok();
            let edits = if done.contains(&i) { None } else { crs::read(&packet).ok().flatten() };
            take(i, words, edits)
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// What a program that has the catalogue open has not written into it yet is seen, its files stay as they are, and nothing is left of the copy.
    #[test]
    fn a_catalogue_in_use() {
        let d = std::env::temp_dir().join(format!("pn-catalogue-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("a.lrcat");
        let keep = [f.clone(), ended(&f, "-wal"), ended(&f, "-shm"), ended(&f, "-journal"), ended(&f, ".lock")];
        keep.iter().for_each(|f| drop(std::fs::remove_file(f)));
        // (the shell of SQLite would write it on its way out)
        let mut other = std::process::Command::new("/usr/bin/sqlite3").arg(&f).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
        {
            use std::io::{BufRead, Write};
            let i = other.stdin.as_mut().unwrap();
            i.write_all(b"PRAGMA journal_mode=WAL; CREATE TABLE AgLibraryFile(id_local, baseName, extension, folder); CREATE TABLE AgLibraryFolder(id_local, pathFromRoot, rootFolder); CREATE TABLE AgLibraryRootFolder(id_local, absolutePath); CREATE TABLE Adobe_images(id_local, rootFile);\nINSERT INTO Adobe_images VALUES(1, 2); INSERT INTO AgLibraryFile VALUES(2, 'a', 'jpg', 3);\nSELECT 'ready';\n").unwrap();
            i.flush().unwrap();
            let mut o = std::io::BufReader::new(other.stdout.as_mut().unwrap());
            let mut l = String::new();
            while !l.contains("ready") {
                l.clear();
                assert!(o.read_line(&mut l).unwrap() > 0)
            }
        }
        let was: Vec<Option<Vec<u8>>> = keep.iter().map(|f| std::fs::read(f).ok()).collect();
        assert!(in_use(&f) && was[1].as_ref().is_some_and(|w| !w.is_empty()), "the test is of something else");
        let temp = {
            let c = Catalogue::open(&f).unwrap();
            assert_eq!(c.contents(None, &|| false).unwrap().images.len(), 1);
            c._copy.as_ref().unwrap().dir.clone()
        };
        assert!(!temp.exists(), "{} is left", temp.display());
        // (what SQLite shares between its readers is no part of the catalogue)
        keep.iter().zip(&was).filter(|k| !k.0.to_string_lossy().ends_with("-shm")).for_each(|(f, w)| assert!(std::fs::read(f).ok() == *w, "{} was changed", f.display()));
        drop(other.stdin.take());
        other.wait().unwrap();
        keep.iter().for_each(|f| drop(std::fs::remove_file(f)));
        std::fs::remove_dir(&d).unwrap()
    }
}
