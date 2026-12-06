//! Databases of other programs, read with the SQLite that comes with macOS (https://sqlite.org/c3ref). They are read and never written: a file is opened so that nothing
//! is made beside it and nobody else is kept from it.
use crate::*;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;

type Ref = *mut c_void;
crate::system! { "/usr/lib/libsqlite3.dylib";
    fn sqlite3_open_v2(file: *const c_char, db: *mut Ref, flags: c_int, vfs: *const c_char) -> c_int;
    fn sqlite3_close_v2(db: Ref) -> c_int;
    fn sqlite3_errmsg(db: Ref) -> *const c_char;
    fn sqlite3_prepare_v2(db: Ref, sql: *const c_char, n: c_int, s: *mut Ref, rest: *mut *const c_char) -> c_int;
    fn sqlite3_step(s: Ref) -> c_int;
    fn sqlite3_finalize(s: Ref) -> c_int;
    fn sqlite3_column_count(s: Ref) -> c_int;
    fn sqlite3_column_type(s: Ref, i: c_int) -> c_int;
    fn sqlite3_column_int64(s: Ref, i: c_int) -> i64;
    fn sqlite3_column_double(s: Ref, i: c_int) -> f64;
    fn sqlite3_column_blob(s: Ref, i: c_int) -> *const c_void;
    fn sqlite3_column_bytes(s: Ref, i: c_int) -> c_int;
}
const OPEN_READONLY: c_int = 1;
const OPEN_READWRITE: c_int = 2;
const OPEN_URI: c_int = 0x40;
const ROW: c_int = 100;
const DONE: c_int = 101;

#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Null,
    Int(i64),
    Real(f64),
    /// Text as it is stored.
    Text(Vec<u8>),
    Blob(Vec<u8>),
}
impl Cell {
    pub fn int(&self) -> Option<i64> {
        match self {
            Cell::Int(v) => Some(*v),
            Cell::Real(v) if v.is_finite() => Some(*v as i64),
            Cell::Text(t) => std::str::from_utf8(t).ok()?.trim().parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| v as i64),
            _ => None,
        }
    }
    pub fn real(&self) -> Option<f64> {
        match self {
            Cell::Int(v) => Some(*v as f64),
            Cell::Real(v) => Some(*v).filter(|v| v.is_finite()),
            Cell::Text(t) => std::str::from_utf8(t).ok()?.trim().parse::<f64>().ok().filter(|v| v.is_finite()),
            _ => None,
        }
    }
    /// Text that says something.
    pub fn text(&self) -> Option<String> {
        let t = match self {
            Cell::Text(t) => String::from_utf8_lossy(t).into_owned(),
            Cell::Int(v) => v.to_string(),
            Cell::Real(v) => v.to_string(),
            _ => return None,
        };
        (!t.is_empty()).then_some(t)
    }
    pub fn bytes(&self) -> Option<&[u8]> {
        match self {
            Cell::Text(b) | Cell::Blob(b) => Some(b),
            _ => None,
        }
    }
}
/// An open database.
pub struct Db {
    db: Ref,
    api: &'static Api,
}
impl Drop for Db {
    fn drop(&mut self) {
        // SAFETY: ours, once; its statements are gone.
        unsafe { (self.api.sqlite3_close_v2)(self.db) };
    }
}
impl Db {
    /// A file that nobody changes meanwhile: nothing is locked, and no file is made beside it. (What other programs have not written into it yet is not seen.)
    pub fn open(p: &Path) -> Result<Db> {
        let name: String = p.as_os_str().as_encoded_bytes().iter().map(|b| if b.is_ascii_alphanumeric() || b"/-_.".contains(b) { (*b as char).to_string() } else { format!("%{b:02X}") }).collect();
        Db::with(&format!("file:{name}?mode=ro&immutable=1"), OPEN_READONLY | OPEN_URI, p)
    }
    /// A copy that is one's own, with the files beside it that belong to it: what was not finished when it was copied is put right in the copy.
    pub fn open_copy(p: &Path) -> Result<Db> {
        let name = p.to_str().with_context(|| format!("{} is no name in UTF-8", p.display()))?;
        Db::with(name, OPEN_READWRITE, p)
    }
    fn with(name: &str, flags: c_int, p: &Path) -> Result<Db> {
        let api = api().context("this macOS has no SQLite")?;
        let c = CString::new(name).map_err(|_| anyhow!("{} is no name of a file", p.display()))?;
        let mut db: Ref = std::ptr::null_mut();
        // SAFETY: a valid C string and a place for the handle; it is closed even when it could not be opened, as the documentation asks.
        let r = unsafe { (api.sqlite3_open_v2)(c.as_ptr(), &mut db, flags, std::ptr::null()) };
        let d = Db { db, api };
        ensure!(r == 0 && !db.is_null(), "{} cannot be opened: {}", p.display(), d.why());
        // (functions of a schema that a stranger made are none of ours)
        d.rows("PRAGMA trusted_schema=0", &mut |_| Ok(()))?;
        d.rows("PRAGMA query_only=1", &mut |_| Ok(()))?;
        Ok(d)
    }
    fn why(&self) -> String {
        if self.db.is_null() {
            return "there is no memory for it".into();
        }
        // SAFETY: a valid handle; the text is copied before anything else is asked of it.
        unsafe { CStr::from_ptr((self.api.sqlite3_errmsg)(self.db)) }.to_string_lossy().into_owned()
    }
    /// Every row of a question, one after the other.
    pub fn rows(&self, sql: &str, take: &mut dyn FnMut(&[Cell]) -> Result<()>) -> Result<()> {
        struct Asked(Ref, &'static Api);
        impl Drop for Asked {
            fn drop(&mut self) {
                // SAFETY: ours, once (nothing: no statement).
                unsafe { (self.1.sqlite3_finalize)(self.0) };
            }
        }
        let c = CString::new(sql).context("a question has no zero in it")?;
        let mut s: Ref = std::ptr::null_mut();
        // SAFETY: a valid handle and C string; the statement is ours.
        let r = unsafe { (self.api.sqlite3_prepare_v2)(self.db, c.as_ptr(), -1, &mut s, std::ptr::null_mut()) };
        let s = Asked(s, self.api);
        ensure!(r == 0, "{}", self.why());
        // SAFETY: a valid statement.
        let n = unsafe { (self.api.sqlite3_column_count)(s.0) };
        let mut row = vec![];
        loop {
            // SAFETY: a valid statement.
            match unsafe { (self.api.sqlite3_step)(s.0) } {
                ROW => {}
                DONE => return Ok(()),
                _ => bail!("{}", self.why()),
            }
            row.clear();
            row.extend((0..n).map(|i| self.cell(s.0, i)));
            take(&row)?
        }
    }
    fn cell(&self, s: Ref, i: c_int) -> Cell {
        let a = self.api;
        // SAFETY: a column of the row that the statement stands at. The pointer is asked for before the length, as the documentation asks, and what it
        // points to is copied before the next step.
        unsafe {
            let bytes = || {
                let p = (a.sqlite3_column_blob)(s, i) as *const u8;
                let n = (a.sqlite3_column_bytes)(s, i).max(0) as usize;
                if p.is_null() { vec![] } else { std::slice::from_raw_parts(p, n).to_vec() }
            };
            match (a.sqlite3_column_type)(s, i) {
                1 => Cell::Int((a.sqlite3_column_int64)(s, i)),
                2 => Cell::Real((a.sqlite3_column_double)(s, i)),
                3 => Cell::Text(bytes()),
                4 => Cell::Blob(bytes()),
                _ => Cell::Null,
            }
        }
    }
    /// Its tables (views are none), each with the names of its columns.
    pub fn tables(&self) -> Result<std::collections::BTreeMap<String, Vec<String>>> {
        let mut out = std::collections::BTreeMap::new();
        self.rows("SELECT m.name, c.name FROM sqlite_master AS m, pragma_table_info(m.name) AS c WHERE m.type = 'table'", &mut |r| {
            if let (Some(t), Some(c)) = (r[0].text(), r[1].text()) {
                out.entry(t).or_insert_with(Vec::new).push(c)
            }
            Ok(())
        })?;
        Ok(out)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A database for the test, made by the program of the system.
    fn made(name: &str, sql: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let d = std::env::temp_dir().join(format!("pn-sqlite-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join("a b?%.db");
        let _ = std::fs::remove_file(&f);
        let o = std::process::Command::new("/usr/bin/sqlite3").arg(&f).arg(sql).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        (d, f)
    }
    fn gone(d: &Path, f: &Path) {
        let _ = std::fs::remove_file(f);
        std::fs::remove_dir(d).unwrap()
    }
    #[test]
    fn what_is_in_a_database() {
        let (d, f) = made("read", "CREATE TABLE a(n INTEGER, r REAL, t TEXT, b BLOB); INSERT INTO a VALUES(7, 0.5, '沙丘', x'00ff'), (NULL, 2, '', x''); CREATE VIEW v AS SELECT n FROM a;");
        let was = std::fs::read(&f).unwrap();
        {
            let db = Db::open(&f).unwrap();
            let mut all = vec![];
            db.rows("SELECT * FROM a", &mut |r| { all.push(r.to_vec()); Ok(()) }).unwrap();
            assert_eq!(all[0], [Cell::Int(7), Cell::Real(0.5), Cell::Text("沙丘".into()), Cell::Blob(vec![0, 255])]);
            assert_eq!((all[1][0].int(), all[1][1].int(), all[1][2].text(), all[1][3].bytes()), (None, Some(2), None, Some(&[][..])));
            assert_eq!(db.tables().unwrap(), [("a".to_string(), ["n", "r", "t", "b"].map(String::from).to_vec())].into());
            // it is never written, and whoever asks for something that is not there is told
            assert!(db.rows("INSERT INTO a(n) VALUES(1)", &mut |_| Ok(())).is_err());
            assert!(db.rows("SELECT x FROM a", &mut |_| Ok(())).unwrap_err().to_string().contains("no such column"));
            assert!(db.rows("SELECT n FROM a", &mut |_| bail!("enough")).unwrap_err().to_string().contains("enough"));
        }
        assert_eq!(std::fs::read(&f).unwrap(), was);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "a file was made beside it");
        gone(&d, &f)
    }
    #[test]
    fn no_database() {
        let (d, f) = made("not", "CREATE TABLE a(n);");
        std::fs::write(&f, "this is no database, whatever it is called").unwrap();
        assert!(Db::open(&f).and_then(|d| d.tables()).is_err());
        assert!(Db::open(&d.join("none")).is_err());
        gone(&d, &f)
    }
}
