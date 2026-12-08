//! A look for a new version (plat-update). Off until the person switches it on (Settings, Connections), then once a week at most, and one thing is read: the public
//! list of releases. What is asked with says nothing of the person, of this Mac or of the version that asks. Nothing is downloaded and nothing is installed: what is
//! new is told, and its page is opened in the browser when the person wants it.
//!
//! The way back: before another version writes into the library for the first time, what lies there is kept as it was (`keep_before`).
use crate::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

/// What is read.
pub const LIST: &str = "https://api.github.com/repos/codeyq/pounce/releases?per_page=20";
/// What is opened in the browser. No address of an answer is.
const PAGE: &str = "https://github.com/codeyq/pounce/releases";
const DAY: u64 = 24 * 3600;
/// From one look to the next.
pub const EVERY: u64 = 7 * DAY;
/// An answer may be so long, and notes that are shown.
const MOST: usize = 2 << 20;
const NOTES: usize = 6000;

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Release {
    pub version: String,
    /// As it was published: "2026-12-04".
    pub date: String,
    pub notes: String,
}
/// The page with all of them.
pub fn page_of_all() -> &'static str {
    PAGE
}
impl Release {
    pub fn page(&self) -> String {
        format!("{PAGE}/tag/v{}", self.version)
    }
}
/// What is remembered from one start to the next.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Known {
    /// When it was last looked, in seconds since 1970, and when it may be again.
    pub looked: u64,
    pub next: u64,
    /// Why there was no answer.
    pub failed: String,
    pub newest: Release,
    /// The person does not want to hear of this one.
    pub passed: String,
    /// Why it was not looked: when it was could not be written down, and every start would look again.
    #[serde(skip)]
    pub not_asked: String,
}
/// Nobody was reached, or somebody who refused.
pub enum Miss {
    Away(String),
    Refused(String),
}
type Ask = Arc<dyn Fn() -> std::result::Result<Vec<u8>, Miss> + Send + Sync>;
#[derive(Default)]
pub struct Updates {
    allowed: AtomicBool,
    busy: AtomicBool,
    known: Mutex<Option<(PathBuf, Known)>>,
    ask: RwLock<Option<Ask>>,
}
/// "0.5.0", "v0.5.0".
fn number(s: &str) -> Option<[u32; 3]> {
    let mut v = [0; 3];
    let mut parts = s.trim().trim_start_matches('v').split('.');
    for x in &mut v {
        let p = parts.next().filter(|p| p.len() < 6 && p.bytes().all(|b| b.is_ascii_digit()))?;
        *x = p.parse().ok()?;
    }
    parts.next().is_none().then_some(v)
}
pub fn own() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
/// The newest of a list, as GitHub gives it. Drafts and tags that are no version are passed over.
fn newest(list: &[u8]) -> Result<Release> {
    let v: Value = serde_json::from_slice(list).context("the list of releases cannot be read")?;
    let all = v.as_array().context("the list of releases cannot be read")?;
    let text = |x: &Value, k: &str| x[k].as_str().unwrap_or("").to_string();
    let best = all.iter().filter(|x| x["draft"] != true).filter_map(|x| Some((number(x["tag_name"].as_str()?)?, x))).max_by_key(|x| x.0);
    Ok(best.map_or(Release::default(), |([a, b, c], x)| {
        // (words of somebody else's: they are shown and nothing more)
        let notes: String = text(x, "body").replace("\r\n", "\n").chars().filter(|c| *c == '\n' || !plain::hidden(*c)).take(NOTES).collect();
        Release { version: format!("{a}.{b}.{c}"), date: text(x, "published_at").chars().take(10).filter(|c| c.is_ascii_digit() || *c == '-').collect(), notes: notes.trim().into() }
    }))
}
fn file() -> PathBuf {
    support_dir().join("Updates.json")
}
/// Asks with the curl of the system: the address and a name that everybody has. No settings of curl, no cookies, no redirects, no language.
fn ask() -> std::result::Result<Vec<u8>, Miss> {
    if pn_base::person::is_of_cargo() {
        return Err(Miss::Away("a build of Cargo's asks nobody".into()));
    }
    use std::process::{Command, Stdio};
    let o = Command::new("/usr/bin/curl").env_clear().args(asked_with()).stdin(Stdio::null()).output();
    let o = o.map_err(|e| Miss::Away(e.to_string()))?;
    match o.status.code() {
        Some(0) => Ok(o.stdout),
        // no name, no connection, no time
        Some(5..=7 | 28 | 35) | None => Err(Miss::Away(String::from_utf8_lossy(&o.stderr).trim().chars().take(200).collect())),
        _ => Err(Miss::Refused(String::from_utf8_lossy(&o.stderr).trim().chars().take(200).collect())),
    }
}
/// Everything that the other side learns, besides where the question comes from.
pub fn asked_with() -> Vec<String> {
    let most = MOST.to_string();
    ["-q", "--globoff", "--silent", "--show-error", "--fail", "--max-redirs", "0", "--proto", "=https", "--max-time", "20", "--connect-timeout", "10", "--max-filesize", &most, "-A", "Pounce", "--url", LIST].map(str::to_string).to_vec()
}
impl Updates {
    /// What the settings of this Mac say.
    pub fn allow(&self, on: bool) {
        self.allowed.store(on, Ordering::Release)
    }
    pub fn allowed(&self) -> bool {
        self.allowed.load(Ordering::Acquire)
    }
    /// A stand-in for the server: tests open no connection.
    pub fn stand_in(&self, f: impl Fn() -> std::result::Result<Vec<u8>, Miss> + Send + Sync + 'static) {
        *self.ask.write() = Some(Arc::new(f))
    }
    pub fn known(&self) -> Known {
        let f = file();
        let mut k = self.known.lock();
        match &*k {
            Some((at, k)) if *at == f => k.clone(),
            _ => {
                let read: Known = std::fs::read(&f).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
                *k = Some((f, read.clone()));
                read
            }
        }
    }
    /// Written down, and remembered while the program runs also where it cannot be written.
    fn keep(&self, k: Known) -> Result<()> {
        let f = file();
        let written = std::fs::create_dir_all(support_dir()).map_err(Into::into).and_then(|_| write_atomic(&f, &serde_json::to_vec_pretty(&k).unwrap_or_default()));
        if let Err(e) = &written {
            logw!("updates", "{}: {e:#}", f.display())
        }
        *self.known.lock() = Some((f, k));
        written
    }
    /// One that is newer than this, and that the person has not put aside.
    pub fn newer(&self) -> Option<Release> {
        let k = self.known();
        (number(&k.newest.version) > number(own()) && k.passed != k.newest.version).then_some(k.newest)
    }
    /// No more of this one. False: there was none.
    pub fn pass(&self) -> bool {
        let Some(r) = self.newer() else { return false };
        // (where it cannot be written, it is put aside until the program quits)
        let _ = self.keep(Known { passed: r.version, ..self.known() });
        true
    }
    /// It is allowed, and a week has gone by.
    pub fn due(&self, now: u64) -> bool {
        // (a clock that was wrong once does not hold it back for years)
        let k = self.known();
        self.allowed() && (now >= k.next || k.next > now + EVERY)
    }
    /// Looks, if it is due; `done` is called from another thread when something is known. False: not now.
    pub fn look(self: &Arc<Self>, now: u64, done: impl FnOnce() + Send + 'static) -> bool {
        if !self.due(now) || self.busy.swap(true, Ordering::AcqRel) {
            return false;
        }
        let me = self.clone();
        // (kept before it is asked: whatever happens then, it was asked this week. Where that cannot be written down (a full disk) it is not asked, or every start
        // would ask again)
        if let Err(e) = self.keep(Known { looked: now, next: now + EVERY, failed: String::new(), not_asked: String::new(), ..self.known() }) {
            let k = Known { not_asked: format!("{e:#}"), ..self.known() };
            *self.known.lock() = Some((file(), k));
            self.busy.store(false, Ordering::Release);
            return false;
        }
        pn_base::sys::spawn("pounce.updates", pn_base::sys::Qos::Utility, move || {
            let ask = me.ask.read().clone().unwrap_or_else(|| Arc::new(ask));
            let was = me.known();
            let k = match ask() {
                Ok(b) => match newest(&b) {
                    Ok(r) => Known { newest: r, ..was },
                    Err(e) => Known { failed: format!("{e:#}"), ..was },
                },
                Err(Miss::Refused(e)) => Known { failed: e, ..was },
                // nobody was asked
                Err(Miss::Away(e)) => Known { failed: e, next: now + DAY, ..was },
            };
            let _ = me.keep(k);
            me.busy.store(false, Ordering::Release);
            done()
        });
        true
    }
    /// As agents read it.
    pub fn json(&self) -> Value {
        let k = self.known();
        let new = self.newer().map(|r| json!({"version": r.version, "date": r.date, "page": r.page(), "notes": r.notes}));
        let mut o = json!({"allowed": self.allowed(), "looked": k.looked, "next": k.next, "failed": k.failed, "newer": new});
        if !k.not_asked.is_empty() {
            o["not_asked"] = json!(format!("when it was looked cannot be written down ({}), so it is not looked", k.not_asked))
        }
        o
    }
}

// ------------------------------------------------------------------ the way back
/// Large, or made anew by itself.
const NOT_KEPT: &[&str] = &["Projects", "Autosave", "Unsaved", "Posters", "Stills", "Sound", "Tethered", "Proofs", "Logs", "Cache", "Caches"];
const BEFORE: &str = "Before ";
/// What the library was before this version wrote into it for the first time, if it is there.
pub fn before() -> Option<PathBuf> {
    let p = support_dir().join(format!("{BEFORE}{}", own()));
    p.is_dir().then_some(p)
}
/// Why the library of before this version could not be kept, where it could not: of this start, or as `Version.json` says.
pub fn not_kept() -> Option<String> {
    let home = support_dir();
    if let Some((at, why)) = &*MISSED.lock()
        && *at == home
    {
        return Some(why.clone());
    }
    let last: Value = std::fs::read(home.join("Version.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    last["not_kept"].as_str().filter(|_| last["version"] == own()).map(str::to_string)
}
/// Not kept at this start (the window says so once).
pub fn missed_now() -> Option<String> {
    MISSED.lock().as_ref().filter(|m| m.0 == support_dir()).map(|m| m.1.clone())
}
static MISSED: Mutex<Option<(PathBuf, String)>> = Mutex::new(None);
/// Called before anything of the library is read: the first time that a version runs, settings, presets and lists are kept as the one before has left them (the disk
/// shares what is the same). An older version reads what a newer one has written, but for what it does not know: that may be lost when it writes. Where they cannot
/// be kept (a full disk), this version is marked as having run all the same: what it writes from now on is never kept as what the version before has left.
pub fn keep_before() -> Result<Option<PathBuf>> {
    let home = support_dir();
    let mark = home.join("Version.json");
    let last: Value = std::fs::read(&mark).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    if last["version"] == own() {
        return Ok(None);
    }
    let there = std::fs::read_dir(&home).map(|d| d.flatten().collect::<Vec<_>>()).unwrap_or_default();
    let mut kept = None;
    let to = home.join(format!("{BEFORE}{}", own()));
    let mine = |n: &str| n.starts_with('.') || n.starts_with(BEFORE) || n == "Version.json" || NOT_KEPT.contains(&n);
    let what: Vec<_> = there.iter().filter(|e| e.file_name().to_str().is_some_and(|n| !mine(n))).collect();
    if !what.is_empty() && !to.exists() {
        let part = home.join(format!(".{BEFORE}{}", own()));
        let copied = what.iter().try_for_each(|e| copy(&e.path(), &part.join(e.file_name()), 0)).and_then(|_| Ok(pn_base::sys::rename_new(&part, &to)?));
        if let Err(e) = copied {
            let why = format!("{e:#}");
            *MISSED.lock() = Some((home.clone(), why.clone()));
            let marked = std::fs::create_dir_all(&home).map_err(Into::into).and_then(|_| write_atomic(&mark, &serde_json::to_vec_pretty(&json!({"version": own(), "not_kept": why}))?));
            return Err(match marked {
                Ok(()) => e,
                Err(m) => e.context(format!("nor can it be written down that this version has run ({m:#}): the next start keeps what is there then")),
            });
        }
        kept = Some(to)
    }
    std::fs::create_dir_all(&home)?;
    write_atomic(&mark, &serde_json::to_vec_pretty(&json!({"version": own()}))?)?;
    Ok(kept)
}
fn copy(from: &std::path::Path, to: &std::path::Path, deep: usize) -> Result<()> {
    let m = std::fs::symlink_metadata(from)?;
    if m.is_dir() && deep < 8 {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)?.flatten() {
            copy(&e.path(), &to.join(e.file_name()), deep + 1)?
        }
    } else if m.is_file() {
        to.parent().map_or(Ok(()), std::fs::create_dir_all)?;
        std::fs::copy(from, to)?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numbers() {
        assert_eq!(number("v0.5.0"), Some([0, 5, 0]));
        assert!(number("0.10.0") > number("0.9.9"));
        for bad in ["", "0.5", "0.5.0.1", "0.5.0-beta", "preview 17", "0.5.-1", "0.5.4294967296"] {
            assert_eq!(number(bad), None, "{bad}");
        }
        assert!(number(own()).is_some());
    }
}
