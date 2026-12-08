//! Where files may be made. One question, asked by whatever makes a file or a folder (`Output`, `folder`, `sys::copy_file`, `sys::rename_new`) at the moment it is
//! made, about the place that it really gets: links, upper and lower case, forms of a letter and other names of a disk are led back before. Who chose the place is
//! said by `by`: a person in the window puts files where they want; an agent into the folders that it was given (`Given`); and nobody else, whoever asks, into places
//! whose files run by themselves or change what runs (`runs`), nor into what Pounce keeps for itself.
use crate::*;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// Who chose where the files go that are made now. (Another thread begins with nobody: work that goes on there for somebody says so, as renders do.)
#[derive(Clone, Default)]
pub enum Hand {
    /// The command line, and work that Pounce does by itself.
    #[default]
    Nobody,
    /// The person in the window.
    Person,
    Agent(Arc<Given>),
}
/// The folders that the files of an agent go into.
#[derive(Clone, Debug, Default)]
pub struct Given {
    pub folders: Vec<PathBuf>,
}
impl Given {
    pub fn new(folders: impl IntoIterator<Item = PathBuf>) -> Given {
        // (a disk as a whole, and the folder above all homes, are nobody's folder)
        let whole = |d: &PathBuf| d.components().count() < 2 || d == Path::new("/users") || d == Path::new("/volumes");
        Given { folders: folders.into_iter().filter(|d| d.is_absolute()).map(|d| plain(&d)).filter(|d| !whole(d)).collect() }
    }
    /// `me`: a place as `plain` names it. Hidden folders and files on the way to it are not given with the folder around them.
    pub fn holds(&self, me: &Path) -> bool {
        self.folders.iter().filter_map(|d| me.strip_prefix(d).ok()).any(|rest| !rest.components().any(|c| hidden(&c.as_os_str().to_string_lossy())))
    }
}
/// The states beside a project, in a hidden folder of Pounce's.
fn states(n: &str) -> bool {
    n.starts_with('.') && [".lock", ".saves", ".backups", ".shared"].iter().any(|e| n.ends_with(e))
}
/// A hidden name that is none of those which Pounce gives itself: what is not finished yet, the states beside a project, the note beside a template of a graphic (which every archive and package has
/// that holds one).
fn hidden(n: &str) -> bool {
    n.starts_with('.') && n != ".mark" && !states(n) && !n.starts_with(".pounce-") && ![".part", ".staging-", ".removed"].iter().any(|m| n.contains(m))
}
thread_local!(static NOW: RefCell<Hand> = const { RefCell::new(Hand::Nobody) });
thread_local!(static AGENT: std::cell::Cell<u64> = const { std::cell::Cell::new(0) });
/// What is made now is made by an agent of this session (its number), or by something that an agent stands behind, wherever it may put it; 0: by nobody like that.
/// (Another thread begins with no: work that goes on there for somebody says so.)
pub fn for_agent() -> u64 {
    AGENT.get()
}
/// Runs `f`, whose files are those of an agent of session `of`, or of nobody (0).
pub fn of_agent<R>(of: u64, f: impl FnOnce() -> R) -> R {
    struct Back(u64);
    impl Drop for Back {
        fn drop(&mut self) {
            AGENT.set(self.0)
        }
    }
    let _back = Back(AGENT.replace(of));
    f()
}
pub fn now() -> Hand {
    NOW.with_borrow(Clone::clone)
}
/// Runs `f`, whose files go where `hand` chose.
pub fn by<R>(hand: Hand, f: impl FnOnce() -> R) -> R {
    struct Back(Hand);
    impl Drop for Back {
        fn drop(&mut self) {
            NOW.set(std::mem::take(&mut self.0))
        }
    }
    let _back = Back(NOW.replace(hand));
    f()
}

/// A path as the file system sees it: links resolved and every other name of a folder led back to its own (`sys::full_path`) as far as the path exists, upper and
/// lower case alike. What is compared with a folder is compared by this.
pub fn plain(p: &Path) -> PathBuf {
    let p = abs_path(&p.to_string_lossy());
    let mut rest = vec![];
    let mut at = p.as_path();
    let real = loop {
        match real_path(at) {
            Some(r) => break r,
            None => match (at.parent(), at.file_name()) {
                (Some(up), Some(n)) => {
                    rest.push(n.to_os_string());
                    at = up
                }
                _ => break at.to_path_buf(),
            },
        }
    };
    same_letters(&rest.into_iter().rev().fold(real, |d, n| d.join(n)))
}
fn same_letters(p: &Path) -> PathBuf {
    let s = sys::nfc(&p.to_string_lossy()).to_lowercase();
    PathBuf::from(s.strip_prefix("/system/volumes/data").filter(|r| r.starts_with('/')).unwrap_or(&s))
}
/// Where a file is that is made under this name: a link that has the name gives way to it, those on the way to it are followed.
fn place(p: &Path) -> PathBuf {
    let p = abs_path(&p.to_string_lossy());
    match (p.parent(), p.file_name()) {
        (Some(d), Some(n)) => plain(d).join(same_letters(Path::new(n))),
        _ => p,
    }
}

static PLUG_INS: OnceLock<fn() -> Vec<PathBuf>> = OnceLock::new();
/// Says which folders hold plug-ins of other makers. What lies there are programs that Pounce runs, so that no command writes into them: a bundle that an agent copied
/// there would be one that it may look at.
pub fn plug_ins_lie_in(dirs: fn() -> Vec<PathBuf>) {
    let _ = PLUG_INS.set(dirs);
}
pub const OF_PLUG_INS: &str = "plug-ins are installed there, which are programs: the person installs them, outside of Pounce";
/// (`me`: as `plain` names it, here and below)
pub fn of_plug_ins(me: &Path) -> Option<String> {
    let dirs = PLUG_INS.get()?();
    dirs.iter().any(|d| me.starts_with(plain(d))).then(|| OF_PLUG_INS.into())
}

/// Folders that are programs, or parts of some; those of the second list are called like other things as well, and known by the folder in them.
const PROGRAMS: &[&str] = &["app", "framework", "bundle", "plugin", "component", "vst", "vst3", "clap", "lv2", "aaxplugin", "ofx", "kext", "dext", "appex", "xpc", "systemextension", "prefpane", "saver", "scptd", "osax"];
const WITH_CONTENTS: &[&str] = &["workflow", "action", "service", "qlgenerator", "mdimporter", "dpm"];
/// Folders whose files are run by the programs that keep them, wherever they lie.
const KEPT: &[&str] = &[".git", ".hg", ".svn", ".husky", ".vscode", ".idea", ".github", "plug-ins", "plugins"];
const SYSTEM: &[&str] = &["system", "library", "usr", "bin", "sbin", "etc", "opt", "applications", "dev", "cores", "nix", "var", "private"];
const RUN: &str = ", where files run by themselves or say what runs";
/// Why files in this place run by themselves, or change what runs. Nothing is put there, whoever asks, but by the person in the window.
pub fn runs(me: &Path) -> Option<String> {
    let all: Vec<String> = me.components().filter_map(|c| if let std::path::Component::Normal(s) = c { Some(s.to_string_lossy().into_owned()) } else { None }).collect();
    let mut v: Vec<&str> = all.iter().map(String::as_str).collect();
    let here = |n: usize| -> PathBuf { Path::new("/").join(all[..n].iter().collect::<PathBuf>()) };
    // a disk that a Mac can start from has those folders as well
    if v.len() > 2 && v[0] == "volumes" && here(2).join("System/Library/CoreServices").is_dir() {
        v.drain(..2);
    }
    let of_system = || Some(format!("it is in a folder of the system{RUN}"));
    // (the root itself)
    if all.len() < 2 {
        return of_system();
    }
    let first = *v.first()?;
    if SYSTEM.contains(&first) {
        // what is there for a while: of this start of the Mac, of this person
        let passing = match v.as_slice() {
            ["private", "tmp", ..] | ["private", "var", "tmp", ..] => true,
            ["private", "var", "folders", _, _, kind, ..] => matches!(*kind, "t" | "c"),
            _ => false,
        };
        return if passing { odd(&v[1..]) } else { of_system() };
    }
    let home = plain(&home_dir());
    let rest: Option<Vec<&str>> = match me.strip_prefix(&home) {
        Ok(r) => Some(v[v.len() - r.components().count()..].to_vec()),
        _ if first == "users" && v.len() > 2 && v[1] != "shared" => Some(v[2..].to_vec()),
        _ => None,
    };
    match rest.as_deref() {
        // documents that are kept on a server as well
        Some(["library", "cloudstorage", _, _, ..] | ["library", "mobile documents", "com~apple~clouddocs", _, ..]) => {}
        Some(["library", ..]) => return Some(format!("it is in the Library of a home folder{RUN}")),
        Some(["applications" | "bin" | "sbin", ..]) => return Some(format!("it is in a folder of programs{RUN}")),
        Some([n, ..]) if hidden(n) => return Some(format!("it is hidden in a home folder{RUN}")),
        _ => {}
    }
    odd(&v)
}
fn odd(v: &[&str]) -> Option<String> {
    let ending = |n: &str| n.rsplit_once('.').filter(|x| !x.0.is_empty()).map_or("", |x| x.1).to_string();
    let one = v.iter().enumerate().find(|(i, n)| PROGRAMS.contains(&&*ending(n)) || WITH_CONTENTS.contains(&&*ending(n)) && v.get(i + 1) == Some(&"contents"));
    if let Some((_, n)) = one {
        return Some(format!("it is inside {n}, which belongs to another application"));
    }
    v.iter().find(|n| KEPT.contains(n)).map(|n| format!("it is in a folder {n}{RUN}"))
}

/// What a place is to Pounce itself.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Own {
    /// None of its own.
    No,
    /// Pictures and sound: what is made in passing, and what projects without a file have. Nothing that lies there says what runs.
    Data,
    /// Settings and the library: changed by the commands for them (`write_own`), and by no file that comes there by its name.
    Kept,
}
const DATA: &[&str] = &["luts", "movies", "own", "sound", "stills"];
fn own(me: &Path) -> Own {
    if me.starts_with(plain(&cache_dir())) {
        return Own::Data;
    }
    match me.strip_prefix(plain(&support_path())) {
        Err(_) => Own::No,
        Ok(r) => {
            let mut c = r.components();
            let first = c.next().map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
            if DATA.contains(&first.as_str()) { Own::Data } else { Own::Kept }
        }
    }
}
pub const OF_POUNCE: &str = "it is in the folder that Pounce keeps for itself (library, versions, autosaves)";
/// Why nothing is made here by whoever runs now. `kept`: what is made is Pounce's own (its settings, its library), by a command for it.
fn why(me: &Path, kept: bool) -> Option<String> {
    let hand = now();
    if matches!(hand, Hand::Person) {
        return None;
    }
    match own(me) {
        Own::Data => return None,
        Own::Kept => return (!kept).then(|| OF_POUNCE.into()),
        // (a project is kept where it is)
        Own::No if kept && me.components().any(|c| states(&c.as_os_str().to_string_lossy())) => return None,
        Own::No => {}
    }
    if let Some(w) = of_plug_ins(me).or_else(|| runs(me)) {
        return Some(w);
    }
    match &hand {
        Hand::Agent(g) if !g.holds(me) => Some(NOT_GIVEN.into()),
        _ => None,
    }
}
pub const NOT_GIVEN: &str = "an agent writes into the folder of the project, into the temporary folder and into folders that the person at this Mac has given it, and this is none of them";
/// Why no file is made under this name by whoever runs now.
pub fn why_not(p: &Path) -> Option<String> {
    why(&place(p), false)
}
/// May a file be made under this name by whoever runs now?
pub fn file(p: &Path) -> Result<()> {
    ask(p, false).map(drop)
}
/// Where it will lie.
pub(crate) fn ask(p: &Path, kept: bool) -> Result<PathBuf> {
    let at = place(p);
    match why(&at, kept) {
        Some(w) => bail!("cannot write {}: {w}; choose another place", p.display()),
        None => Ok(at),
    }
}
/// The same of a file that was just made, to be `p`: it lies where the disk says that it does, whatever became of the folders since it was asked about.
pub fn opened(f: &std::fs::File, p: &Path) -> Result<()> {
    still(f, p, Path::new(""), false)
}
/// (`asked`: where `ask` saw it; the same folder is no question)
pub(crate) fn still(f: &std::fs::File, p: &Path, asked: &Path, kept: bool) -> Result<()> {
    let Some(at) = sys::path_of(f).map(|at| same_letters(&at)).filter(|at| at.parent() != asked.parent()) else { return Ok(()) };
    match why(&at, kept) {
        Some(w) => bail!("cannot write {}: {w}; choose another place", p.display()),
        None => Ok(()),
    }
}
/// Why nothing may be made in a folder by whoever runs now.
pub fn closed(d: &Path) -> Option<String> {
    why(&plain(d), false)
}
/// Makes a folder that somebody named, with those it lies in.
pub fn folder(d: &Path) -> std::io::Result<()> {
    if let Some(w) = closed(d) {
        return Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, format!("cannot write into {}: {w}; choose another folder", d.display())));
    }
    std::fs::create_dir_all(d).map_err(|e| std::io::Error::new(e.kind(), format!("cannot create {}: {e}", d.display())))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(s: &str) -> PathBuf {
        s.strip_prefix('~').map_or_else(|| PathBuf::from(s), |r| PathBuf::from(format!("{}{r}", plain(&home_dir()).display())))
    }
    #[test]
    fn places_whose_files_run_are_closed() {
        let closed = [
            "/", "/a.mov", "/library/launchagents/a.plist", "/library/audio/plug-ins/vst3/a.mov", "/system/a", "/usr/local/bin/a", "/etc/zshrc", "/private/etc/zshrc", "/private/var/at/tabs/a", "/applications/a.mov", "/opt/homebrew/bin/a", "/private/var/folders/aa/bb/x/a",
            "~/library/launchagents/a.plist", "~/library/application scripts/a/b.scpt", "~/library/scripts/a", "~/library/audio/plug-ins/components/a.mov", "~/library/input methods/a", "~/library/preferences/a.plist", "~/library", "~/.zshrc", "~/.ssh/authorized_keys", "~/.config/fish/config.fish", "~/applications/a", "~/bin/a",
            "~/library/mobile documents/com~apple~scripteditor2/a.scpt", "/users/somebody/library/launchagents/a", "/users/somebody/.zshrc",
            "~/movies/film/.git/hooks/pre-commit", "/volumes/work/a.app/contents/macos/a", "/volumes/work/free.ofx.bundle/contents/a", "~/documents/maya/plug-ins/a.py", "/private/tmp/a.workflow/contents/b",
        ];
        for s in closed {
            assert!(runs(&at(s)).is_some(), "{s}");
        }
        let open = [
            "~/movies/film/a.mov", "~/desktop/a.mov", "/volumes/work/library/a.mov", "/volumes/work/2026/a.mov", "/users/shared/a.mov", "/private/tmp/a.mov", "/private/var/folders/aa/bb/t/a.mov",
            "~/library/cloudstorage/dropbox/film/a.mov", "~/library/mobile documents/com~apple~clouddocs/film/a.mov", "~/movies/app/a.mov", "~/movies/sunday.service/a.mov", "~/movies/.film.pounce.saves/1.pounce", "~/.film.pounce.part-1-2-3-4",
        ];
        for s in open {
            assert_eq!(runs(&at(s)), None, "{s}");
        }
    }
    #[test]
    fn an_agent_has_the_folders_that_it_was_given() {
        let d = std::env::temp_dir().join(format!("pn-ground-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for x in ["Film", "Other", "Mine.app"] {
            std::fs::create_dir_all(d.join(x)).unwrap();
        }
        std::os::unix::fs::symlink(d.join("Other"), d.join("Film/away")).unwrap();
        let given = || Hand::Agent(Arc::new(Given::new([d.join("Film")])));
        let said = |f: &str| by(given(), || file(&d.join(f))).err().map(|e| e.to_string());
        for f in ["Film/a.mov", "film/A/B/c.mov", "Film/.a.mov.part-1", "Film/.film.pounce.saves/1"] {
            assert_eq!(said(f), None, "{f}");
        }
        // through a link, up and out, hidden, beside it
        for f in ["Film/away/a.mov", "Film/../Other/a.mov", "Other/a.mov", "Film/.hidden/a.mov", "Film/.envrc", "Films/a.mov"] {
            assert!(said(f).is_some_and(|w| w.contains(f) && w.contains("has given it")), "{f}: {:?}", said(f));
        }
        assert!(said("Film/Mine.app/a").is_some_and(|w| w.contains("another application")));
        // the command line writes where no file runs; the person in the window wherever they want
        assert!(file(&d.join("Other/a.mov")).is_ok() && file(&d.join("Mine.app/a")).is_err());
        assert!(by(Hand::Person, || file(&d.join("Mine.app/a"))).is_ok());
        // what is written asks by itself, and nothing is left behind
        let f = d.join("Other/b.txt");
        assert!(by(given(), || write_output(&f, b"x", Taken::Fail)).is_err() && by(given(), || folder(&d.join("Other/new"))).is_err());
        assert_eq!(std::fs::read_dir(d.join("Other")).unwrap().count(), 0);
        // the folder gave way to another one behind the question: the file lies there, whatever it was to be called
        let f = std::fs::File::create(d.join("Other/late.txt")).unwrap();
        assert!(by(given(), || opened(&f, &d.join("Film/late.txt"))).is_err());
        assert!(by(given(), || write_output(&d.join("Film/b.txt"), b"x", Taken::Fail)).is_ok());
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn settings_come_by_their_commands_alone() {
        let _h = Home::new();
        let own = support_dir();
        for f in ["openfx.json", "settings.json", "Scripts/a.json", "Plug-ins/a/b", "new"] {
            let f = own.join(f);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            assert!(write_output(&f, b"{}", Taken::Fail).unwrap_err().to_string().contains("keeps for itself"), "{}", f.display());
            write_atomic(&f, b"{}").unwrap();
        }
        assert!(folder(&own).is_err() && folder(&own.join("Macros/x")).is_err());
        folder(&own.join("Stills/x")).unwrap();
        write_output(&own.join("Stills/x/a.png"), b"x", Taken::Fail).unwrap();
    }
}
