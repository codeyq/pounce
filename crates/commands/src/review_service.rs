//! Places where people look at versions of a film and write to it (collab-review-services). One way for all of them: the version is put there, what was written there comes
//! into the timeline, and what was written here goes there. What a service answers when it is busy, gone or has forgotten who asks is dealt with here, once.
//!
//! The one service of this version is a folder that others see (a disk of the network, a folder that a cloud keeps in step): it needs no account and Pounce opens no
//! connection for it. Services of the web need accounts of the person and an agreement with each: they come as another `Service`, and nothing else changes.
use pn_base::*;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Why a service did not do it.
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    /// Too many at once: after so long again.
    Busy(Duration),
    /// No answer: it may be there in a moment.
    Away(String),
    /// It does not know any more who asks.
    Expired,
    /// It will not, and will not in a moment either.
    No(String),
}
/// Comments travel as the files of `review op=export` do.
pub trait Service {
    fn name(&self) -> String;
    /// Puts a movie there as the newest version; how it is called there.
    fn put(&self, movie: &Path) -> Result<String, Trouble>;
    /// What was written there; None: nothing yet.
    fn take(&self) -> Result<Option<Vec<u8>>, Trouble>;
    /// What was written here.
    fn give(&self, sheet: &[u8]) -> Result<(), Trouble>;
    /// Signs in again with what the person gave once; false: only they can.
    fn renew(&self) -> bool {
        false
    }
}
/// How often something is tried, and how long a service may ask to be left alone.
const TRIES: u32 = 5;
const PATIENCE: Duration = Duration::from_secs(120);
/// Asks a service until it answers. `wait`: false when the caller has gone.
pub fn asked<T>(s: &dyn Service, what: &str, wait: &dyn Fn(Duration) -> bool, f: &dyn Fn() -> Result<T, Trouble>) -> Result<T> {
    let (mut renewed, mut waited) = (false, Duration::ZERO);
    let mut last = String::new();
    for n in 0..TRIES {
        let pause = match f() {
            Ok(v) => return Ok(v),
            Err(Trouble::No(e)) => bail!("review service {}: cannot {what}: {e}", s.name()),
            Err(Trouble::Expired) => {
                ensure!(!renewed && s.renew(), "review service {}: cannot {what}: it does not know any more who asks. Sign in there again", s.name());
                renewed = true;
                continue;
            }
            Err(Trouble::Busy(d)) => {
                last = format!("it is busy and asks to be left alone for {} s", d.as_secs());
                d
            }
            Err(Trouble::Away(e)) => {
                last = e;
                Duration::from_secs(1 << n)
            }
        };
        waited += pause;
        if n + 1 == TRIES || waited > PATIENCE {
            break;
        }
        ensure!(wait(pause), "cancelled: what {} has got until now stays there", s.name())
    }
    bail!("review service {}: cannot {what}: {last}. Nothing is lost: try it again later", s.name())
}
/// A folder that others see.
pub struct Folder(pub PathBuf);
const SHEET: &str = "comments.json";
fn away(e: std::io::Error) -> Trouble {
    match e.kind() {
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::StorageFull => Trouble::No(e.to_string()),
        _ => Trouble::Away(e.to_string()),
    }
}
impl Service for Folder {
    fn name(&self) -> String {
        file_name(&self.0.to_string_lossy()).to_string()
    }
    fn put(&self, movie: &Path) -> Result<String, Trouble> {
        if !self.0.is_dir() {
            return Err(Trouble::Away(format!("the folder {} is not there", self.0.display())));
        }
        let name = movie.file_name().ok_or_else(|| Trouble::No("the movie has no name".into()))?;
        let (size, there) = (std::fs::metadata(movie).map_err(away)?.len(), self.0.join(name));
        // (the same version is not put there twice)
        if std::fs::metadata(&there).is_ok_and(|m| m.len() == size) && pn_media::fingerprint(&there).ok() == pn_media::fingerprint(movie).ok() {
            return Ok(name.to_string_lossy().into());
        }
        let to = pn_engine::job::free_path(&there);
        let modified = std::fs::metadata(movie).and_then(|m| m.modified()).map_err(away)?;
        let w = pn_engine::carry::package::Watch { progress: &|_, _| {}, cancelled: &|| false };
        pn_engine::carry::folder::copy_file(movie, &to, (size, modified), true, &mut vec![0; 4 << 20], &w, &mut |_| {}).map_err(|e| Trouble::No(format!("{e:#}")))?;
        Ok(to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
    }
    fn take(&self) -> Result<Option<Vec<u8>>, Trouble> {
        if !self.0.is_dir() {
            return Err(Trouble::Away(format!("the folder {} is not there", self.0.display())));
        }
        let f = self.0.join(SHEET);
        match f.exists() {
            true => bounded::read(&f, 64 << 20).map(Some).map_err(away),
            false => Ok(None),
        }
    }
    fn give(&self, sheet: &[u8]) -> Result<(), Trouble> {
        write_atomic(&self.0.join(SHEET), sheet).map_err(|e| Trouble::Away(format!("{e:#}")))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    /// What a service answers, one after the other.
    struct Mock(RefCell<Vec<Trouble>>, bool, RefCell<u32>);
    impl Service for Mock {
        fn name(&self) -> String {
            "Mock".into()
        }
        fn put(&self, _: &Path) -> Result<String, Trouble> {
            *self.2.borrow_mut() += 1;
            let mut l = self.0.borrow_mut();
            if l.is_empty() { Ok("v1".into()) } else { Err(l.remove(0)) }
        }
        fn take(&self) -> Result<Option<Vec<u8>>, Trouble> {
            Ok(None)
        }
        fn give(&self, _: &[u8]) -> Result<(), Trouble> {
            Ok(())
        }
        fn renew(&self) -> bool {
            self.1
        }
    }
    /// How it ends, how long it waited each time, how often the service was asked.
    fn run(says: Vec<Trouble>, renews: bool) -> (Result<String, String>, Vec<u64>, u32) {
        let (m, waits) = (Mock(says.into(), renews, 0.into()), RefCell::new(vec![]));
        let r = asked(&m, "put the version there", &|d| { waits.borrow_mut().push(d.as_secs()); true }, &|| m.put(Path::new("/x"))).map_err(|e| e.to_string());
        let n = *m.2.borrow();
        (r, waits.into_inner(), n)
    }
    #[test]
    fn a_service_that_is_busy_gone_or_forgetful() {
        let s = Duration::from_secs;
        let gone = || Trouble::Away("no answer".into());
        // it comes back: a little longer each time
        assert_eq!(run(vec![gone(), gone(), gone()], false), (Ok("v1".into()), vec![1, 2, 4], 4));
        // as long as it asks for, and no sooner
        assert_eq!(run(vec![Trouble::Busy(s(30)), gone()], false), (Ok("v1".into()), vec![30, 2], 3));
        // it is asked five times and no more, and not for ever
        let (r, w, n) = run((0..9).map(|_| gone()).collect(), false);
        assert!(r.unwrap_err().contains("no answer") && n == 5 && w == [1, 2, 4, 8], "{w:?}");
        let (r, w, n) = run(vec![Trouble::Busy(s(3600))], false);
        assert!(r.unwrap_err().contains("3600 s") && n == 1 && w.is_empty());
        // a sign-in that is over: once again by itself, and never in a circle; else the person
        assert_eq!(run(vec![Trouble::Expired], true), (Ok("v1".into()), vec![], 2));
        assert!(run(vec![Trouble::Expired, Trouble::Expired], true).0.unwrap_err().contains("Sign in there again"));
        assert!(run(vec![Trouble::Expired], false).0.unwrap_err().contains("Sign in there again"));
        // what it will not do is not asked twice
        let (r, _, n) = run(vec![Trouble::No("too large".into())], false);
        assert!(r.unwrap_err().contains("too large") && n == 1);
        // whoever waits can go
        let m = Mock(vec![gone()].into(), false, 0.into());
        assert!(asked(&m, "x", &|_| false, &|| m.put(Path::new("/x"))).unwrap_err().to_string().contains("cancelled"));
    }
}
