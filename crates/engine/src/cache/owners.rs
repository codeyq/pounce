//! Which projects the kept pictures were made for, so that they can be listed and thrown away by project. A list of keys per project, appended to;
//! what it names and is not there (any more) does not count, and a list that was cut short names fewer pictures: nothing depends on it. A piece
//! of a key that a killed process left at its end goes before anything is added, so that what comes after it is not misread.
use super::store::{Size, Store};
use pn_base::*;
use pn_render::identity::Key;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::PathBuf;

/// What is kept for a project.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Owner {
    /// uuid.
    pub project: String,
    pub name: String,
    pub pictures: u64,
    pub bytes: u64,
    /// Used last, seconds since 1970.
    pub used: u64,
}
fn safe(uuid: &str) -> String {
    uuid.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(64).collect()
}
impl Store {
    fn lists(&self) -> PathBuf {
        self.dir().join("projects")
    }
    /// These pictures were made for this project.
    pub fn own(&self, project: &str, name: &str, keys: &[Key]) {
        let (id, d) = (safe(project), self.lists());
        if id.is_empty() || keys.is_empty() || std::fs::create_dir_all(&d).is_err() {
            return;
        }
        let bytes: Vec<u8> = keys.iter().flat_map(|k| [k.0[0].to_le_bytes(), k.0[1].to_le_bytes()].concat()).collect();
        let r = std::fs::OpenOptions::new().create(true).append(true).open(d.join(&id)).and_then(|mut f| {
            let n = f.metadata()?.len();
            if n % 16 != 0 {
                f.set_len(n - n % 16)?
            }
            f.write_all(&bytes)
        });
        let names = d.join(format!("{id}.name"));
        if std::fs::read_to_string(&names).ok().as_deref() != Some(name) {
            let _ = std::fs::write(names, name);
        }
        if let Err(e) = r {
            logw!("cache", "{e}")
        }
    }
    /// These are of this project, whoever made them: the list names each once.
    pub fn own_all(&self, project: &str, name: &str, keys: &[Key]) {
        let had = self.list(&safe(project));
        let new: Vec<Key> = keys.iter().copied().filter(|k| !had.contains(k)).collect();
        self.own(project, name, &new)
    }
    fn list(&self, id: &str) -> HashSet<Key> {
        let b = std::fs::read(self.lists().join(id)).unwrap_or_default();
        let at = |c: &[u8]| u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]);
        b.as_chunks::<16>().0.iter().map(|c| Key([at(c), at(&c[8..])])).collect()
    }
    /// The folder may be in a place that a person chose: a list is what has its name beside it.
    fn ids(&self) -> Vec<String> {
        let names = std::fs::read_dir(self.lists()).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned());
        let mut v: Vec<String> = names.filter(|n| *n == safe(n) && self.lists().join(format!("{n}.name")).is_file()).collect();
        v.sort();
        v
    }
    /// What is kept, by project, largest first; what belongs to no known project is in none of them.
    pub fn owners(&self) -> Vec<Owner> {
        let there: HashMap<Key, (u32, u32)> = self.entries();
        let mut v: Vec<Owner> = vec![];
        for id in self.ids() {
            let mut o = Owner {
                name: std::fs::read_to_string(self.lists().join(format!("{id}.name"))).unwrap_or_default(),
                project: id.clone(),
                pictures: 0,
                bytes: 0,
                used: 0,
            };
            for (b, used) in self.list(&id).iter().filter_map(|k| there.get(k)) {
                o.pictures += 1;
                o.bytes += *b as u64;
                o.used = o.used.max(*used as u64);
            }
            match o.pictures {
                0 => {
                    let _ = std::fs::remove_file(self.lists().join(&id));
                    let _ = std::fs::remove_file(self.lists().join(format!("{id}.name")));
                }
                _ => v.push(o),
            }
        }
        v.sort_by_key(|o| std::cmp::Reverse(o.bytes));
        v
    }
    /// Throws away what was made for a project, but for what others have as well.
    pub fn disown(&self, project: &str) -> Result<Size> {
        let id = safe(project);
        ensure!(self.ids().contains(&id), "nothing is kept for project '{project}'; op=list says what is");
        let shared: HashSet<Key> = self.ids().iter().filter(|o| **o != id).flat_map(|o| self.list(o)).collect();
        let s = self.forget(self.list(&id).into_iter().filter(|k| !shared.contains(k)));
        let _ = std::fs::remove_file(self.lists().join(&id));
        let _ = std::fs::remove_file(self.lists().join(format!("{id}.name")));
        Ok(s)
    }
}
#[cfg(test)]
mod tests {
    use super::super::pack::pack;
    use super::*;
    use pn_gpu::{fmt, gpu};
    #[test]
    fn by_project() {
        let d = std::env::temp_dir().join(format!("pn-owners-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let s = Store::new(d.clone(), 1 << 30, 0);
        let q = &gpu().background;
        let p = pack(q, &q.texture_from(16, 16, fmt::RGBA16F, &[7; 16 * 16 * 8])).unwrap();
        let k = |n: u64| Key([n.wrapping_mul(0x9e37_79b9_7f4a_7c15), n]);
        for n in 0..6 {
            s.put(k(n), &p, 0).unwrap().unwrap();
        }
        s.own("aaa-1", "Trip", &[k(0), k(1), k(2)]);
        s.own("aaa-1", "Trip 2", &[k(2), k(3), k(77)]);
        s.own("bbb", "Film", &[k(3), k(4)]);
        let v = s.owners();
        assert_eq!(v.iter().map(|o| (o.name.as_str(), o.pictures)).collect::<Vec<_>>(), [("Trip 2", 4), ("Film", 2)]);
        assert_eq!(v[0].bytes, s.size().bytes / 6 * 4);
        // what another project has too stays
        assert_eq!(s.disown("aaa-1").unwrap().pictures, 3);
        assert!(s.has(k(3)) && !s.has(k(0)) && s.has(k(5)));
        assert!(s.disown("aaa-1").is_err() && s.disown("../../etc").is_err());
        // half a key at the end is none
        std::fs::OpenOptions::new().append(true).open(d.join("projects/bbb")).unwrap().write_all(&[1, 2, 3]).unwrap();
        assert_eq!(s.owners()[0].pictures, 2);
        // and what is added after it is not misread
        s.own("bbb", "Film", &[k(5)]);
        assert_eq!(s.owners()[0].pictures, 3);
        s.clean(None);
        assert!(s.owners().is_empty() && std::fs::read_dir(d.join("projects")).unwrap().count() == 0);
        let _ = std::fs::remove_dir_all(&d);
    }
}
