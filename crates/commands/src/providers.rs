//! Providers: programs on this Mac that make pictures, films or sound for the person, or hand a film to people elsewhere (ai-gen-extend, ai-gen-media,
//! collab-review-services). Pounce has no model of that kind and talks to no service: a provider does, with the person's own key and at their cost.
//!
//! A provider is a folder with `provider.json` and a program. The person puts it on this Mac, reads all of it and allows it, for exactly what it is: its mark is that of
//! every file in it, and what runs is the copy that was read, looked at again right before. No agent puts one here or allows one; an agent may ask for a run, and the
//! person is asked in the window, each time, with what it costs and what leaves this Mac (`rights::Right::Provider`); without a window it does not run for an agent. Its key
//! is in the keychain, or the provider's own business: it is handed over in the one pipe to the program, and is in no project, no file, no log, no answer.
//!
//! The program gets the path of a file (`job.json`) and answers in lines of JSON. docs/DEVELOPING.md says how one is written.
use crate::review_service::{Service, Trouble, asked};
use crate::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const MANIFEST: &str = "provider.json";
/// What one can be asked for: more of a clip, pictures, films, music, sounds; to hand a film to a place where others look at it.
pub const KINDS: [&str; 6] = ["extend", "image", "video", "music", "sfx", "review"];
/// A folder that is larger is none.
const FILES: usize = 200;
const BYTES: u64 = 64 << 20;
/// Of a file that is read by a person, letters that are shown.
const SHOWN: usize = 60_000;
/// What a program may say, in all and in a line; how much it may give.
const SAID: usize = 1 << 20;
const GIVES: u64 = 16 << 30;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Words {
    pub en: String,
    pub zh: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Price {
    pub currency: String,
    /// Of one run, and of a second of what it makes.
    pub each: f64,
    pub second: f64,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kind {
    /// None: nobody knows before.
    pub price: Option<Price>,
    pub most_seconds: Option<f64>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Manifest {
    pub pounce: String,
    pub version: u32,
    pub id: String,
    pub name: Words,
    pub by: String,
    /// The program, by its name in the folder.
    pub program: String,
    /// What leaves this Mac by it, and where it goes, as its writer says.
    pub sends: Words,
    pub to: String,
    /// It wants a key: what that is and where the person gets it. Empty: it wants none of Pounce.
    pub key: Words,
    /// Seconds after which it is asked to end.
    pub timeout: Option<f64>,
    pub kinds: BTreeMap<String, Kind>,
}
impl Manifest {
    fn check(&self) -> Result<()> {
        ensure!(self.pounce == "provider" && self.version == 1, "{MANIFEST}: \"pounce\": \"provider\" and \"version\": 1");
        ensure!((1..=60).contains(&self.id.len()) && self.id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-')) && !self.id.starts_with(['.', '-']), "{MANIFEST}: id is up to 60 of a-z, 0-9, . and -");
        ensure!(!plain::name(&self.name.en, 60).is_empty(), "{MANIFEST}: name.en is what it is called");
        let inside = !self.program.is_empty() && Path::new(&self.program).components().all(|c| matches!(c, std::path::Component::Normal(_)));
        ensure!(inside, "{MANIFEST}: program is a file in its folder");
        ensure!(!self.kinds.is_empty(), "{MANIFEST}: kinds is what it can be asked for: {}", KINDS.join(", "));
        for (k, v) in &self.kinds {
            ensure!(KINDS.contains(&k.as_str()), "{MANIFEST}: there is no kind '{}': {}", plain::line(k), KINDS.join(", "));
            if let Some(p) = &v.price {
                ensure!(p.currency.len() == 3 && p.currency.bytes().all(|b| b.is_ascii_uppercase()), "{MANIFEST}: currency is three letters, such as USD");
                ensure!([p.each, p.second].iter().all(|x| (0.0..=1e6).contains(x)), "{MANIFEST}: a price is 0 or more");
            }
        }
        // (what it has cost today is one amount, of one currency)
        let mut of = self.kinds.values().filter_map(|k| k.price.as_ref()).map(|p| p.currency.as_str());
        if let Some(one) = of.next() {
            ensure!(of.all(|c| c == one), "{MANIFEST}: every price is in one currency");
        }
        ensure!(self.timeout.is_none_or(|t| (1.0..=7200.0).contains(&t)), "{MANIFEST}: timeout is 1 to 7200 seconds");
        Ok(())
    }
    /// As it is called, for a person.
    pub fn called(&self) -> String {
        plain::name(&self.name.en, 60)
    }
    fn time(&self) -> Duration {
        Duration::from_secs_f64(self.timeout.unwrap_or(600.0).clamp(1.0, 7200.0))
    }
}
/// A file of one, as the person reads it.
#[derive(Clone, Debug, Serialize)]
pub struct Part {
    pub name: String,
    pub bytes: u64,
    /// It is a text, and this is it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    pub sha256: String,
}
#[derive(Clone, Debug)]
pub struct Provider {
    pub manifest: Manifest,
    pub dir: PathBuf,
    /// The mark of all that is in its folder.
    pub hash: String,
    pub parts: Vec<Part>,
}
/// All files in a folder, in order: none is a link, or anything but a file.
fn files(dir: &Path) -> Result<Vec<(String, PathBuf)>> {
    let (mut todo, mut out) = (vec![(dir.to_path_buf(), String::new(), 0)], vec![]);
    while let Some((d, at, deep)) = todo.pop() {
        for e in std::fs::read_dir(&d).with_context(|| format!("cannot read {}", d.display()))? {
            let e = e?;
            let name = e.file_name().to_str().map(str::to_string).filter(|n| !n.chars().any(plain::hidden)).with_context(|| format!("a file in {} has a name that cannot be shown", d.display()))?;
            if name == ".DS_Store" {
                continue;
            }
            let rel = if at.is_empty() { name } else { format!("{at}/{name}") };
            let m = std::fs::symlink_metadata(e.path())?;
            ensure!(m.is_file() || m.is_dir(), "'{rel}' is a link, or no file: a provider is a folder of files");
            if m.is_dir() {
                ensure!(deep < 5, "'{rel}' lies too deep: up to five folders in each other");
                todo.push((e.path(), rel, deep + 1));
            } else {
                out.push((rel, e.path()));
                ensure!(out.len() <= FILES, "it has more than {FILES} files: a provider is a program, not a whole installation");
            }
        }
    }
    out.sort();
    Ok(out)
}
/// A file as a person reads it: whatever an interpreter may read as a text is one, also where some of its bytes are no letters (each is written out). A shell runs the lines
/// of any file that it is given, with a byte 0 in it or after the beginning of a picture: so every file is shown. None: a program of the processor (Mach-O), which it runs
/// as it is.
fn words_of(b: &[u8]) -> Option<String> {
    const LOADED: [[u8; 4]; 4] = [[0xcf, 0xfa, 0xed, 0xfe], [0xca, 0xfe, 0xba, 0xbe], [0xca, 0xfe, 0xba, 0xbf], [0xce, 0xfa, 0xed, 0xfe]];
    if LOADED.iter().any(|m| b.starts_with(m)) {
        return None;
    }
    let mut out = String::with_capacity(b.len());
    for c in b.utf8_chunks() {
        out.push_str(c.valid());
        c.invalid().iter().for_each(|x| out.push_str(&format!("[x{x:02X}]")))
    }
    Some(out)
}
/// What lies in a folder, read once.
pub fn read(dir: &Path) -> Result<Provider> {
    ensure!(std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()), "{} is no folder: a provider is a folder with {MANIFEST} and a program", dir.display());
    let (mut left, mut parts, mut marks, mut manifest) = (BYTES, vec![], vec![], None);
    for (name, f) in files(dir)? {
        let b = pn_base::bounded::read_through_no_link(&f, left).with_context(|| format!("'{name}' cannot be read, or the folder has more than {} MB", BYTES >> 20))?;
        left = left.saturating_sub(b.len() as u64);
        let sha256 = plain::mark(&b);
        if name == MANIFEST {
            manifest = Some(serde_json::from_slice::<Manifest>(&b).map_err(|e| anyhow!("{MANIFEST} cannot be read: {e}"))?)
        }
        let text = words_of(&b).map(|t| if t.chars().count() > SHOWN { format!("{} letters: open {} to read it", t.chars().count(), f.display()) } else { plain::shown(&t) });
        marks.push(json!([name, sha256]));
        parts.push(Part { name, bytes: b.len() as u64, text, sha256 })
    }
    let manifest = manifest.with_context(|| format!("there is no {MANIFEST} in {}", dir.display()))?;
    manifest.check()?;
    ensure!(parts.iter().any(|p| p.name == manifest.program), "its program '{}' is not in the folder", plain::line(&manifest.program));
    Ok(Provider { hash: plain::mark(json!(marks).to_string().as_bytes()), manifest, dir: dir.into(), parts })
}

/// What somebody is asked before it runs: who, what it makes, for how much, what it is given and where that goes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    pub id: String,
    pub name: String,
    /// Where it sends things, as its writer says.
    pub to: String,
    /// One of `KINDS`.
    pub kind: String,
    /// Frames at an end of a clip; else none.
    pub frames: Option<i64>,
    /// Seconds, as they are said; empty: none.
    pub seconds: String,
    pub size: Option<(u32, u32)>,
    pub cost: String,
    /// The words that it is given; a clip or a recording of which it is given a part; a movie that it is given whole.
    pub words: String,
    pub of: String,
    /// Where it lies, and how large it is.
    pub movie: String,
}
impl std::fmt::Display for Asked {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let what = match (self.kind.as_str(), self.frames, self.size) {
            ("review", ..) => "comments on the film".to_string(),
            (_, Some(n), _) => format!("{n} frames more of '{}'", self.of),
            ("extend", ..) => format!("{} s of sound more of '{}'", self.seconds, self.of),
            ("image", _, Some((w, h))) => format!("a picture, {w} x {h}"),
            ("video", _, Some((w, h))) => format!("a video of {} s, {w} x {h}", self.seconds),
            ("music", ..) => format!("music of {} s", self.seconds),
            _ => format!("a sound of {} s", self.seconds),
        };
        let mut gets = vec![];
        if !self.words.is_empty() {
            gets.push(format!("the words '{}'", self.words))
        }
        if !self.of.is_empty() {
            gets.push(format!("a part of '{}'", self.of))
        }
        if !self.movie.is_empty() {
            gets.push(format!("the movie {}", self.movie))
        }
        if self.kind == "review" {
            gets.push("the comments of the timeline".into())
        }
        let to = if self.to.is_empty() { String::new() } else { format!(", which sends what it gets to {}", self.to) };
        write!(f, "the provider '{}'{to}: {what}; cost: {}; it gets {}", self.name, self.cost, gets.join(" and "))
    }
}

// ------------------------------------------------------------------ what is kept
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Added {
    id: String,
    hash: String,
    at: u64,
    /// What the person has allowed: this mark. Empty: nothing.
    allowed: String,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Spent {
    pub at: u64,
    pub id: String,
    pub kind: String,
    pub cost: Option<f64>,
    pub currency: String,
    pub by: String,
    /// The run that it was for: it is noted before it begins, and what came of it is noted with it.
    #[serde(skip_serializing_if = "String::is_empty")]
    run: String,
}
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct State {
    format: String,
    version: u32,
    providers: Vec<Added>,
    spent: Vec<Spent>,
}
const FORMAT: &str = "pounce-providers";
static STATE: Mutex<()> = Mutex::new(());
fn home() -> PathBuf {
    support_dir().join("Providers")
}
fn path() -> PathBuf {
    support_dir().join("Providers.json")
}
fn state() -> Result<State> {
    let b = match pn_base::bounded::read(&path(), pn_base::bounded::DOCUMENT) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(State::default()),
        Err(e) => bail!("{} cannot be read: {e}", path().display()),
    };
    let s: State = serde_json::from_slice(&b).with_context(|| format!("{} cannot be read", path().display()))?;
    ensure!(s.format == FORMAT && s.version <= 1, "the providers were put here by a newer Pounce");
    Ok(s)
}
fn change<R>(f: impl FnOnce(&mut State) -> Result<R>) -> Result<R> {
    let _one = STATE.lock();
    std::fs::create_dir_all(support_dir())?;
    // (the window and commands of a terminal at once: what each of them notes is kept)
    let all = std::fs::File::create(support_dir().join(".Providers.lock"))?;
    all.lock()?;
    let mut s = state()?;
    let r = f(&mut s)?;
    (s.format, s.version) = (FORMAT.into(), 1);
    // (what was spent today is all there: it is shown whole)
    let (n, today) = (s.spent.len().saturating_sub(500), day(versions::unix_now()));
    let mut i = 0;
    s.spent.retain(|x| {
        i += 1;
        i > n || day(x.at) == today
    });
    write_atomic(&path(), &serde_json::to_vec_pretty(&s)?)?;
    Ok(r)
}
fn place(id: &str, hash: &str) -> PathBuf {
    home().join(format!("{id}-{}", &hash[..hash.len().min(16)]))
}
/// One of this Mac, and what the person has said of it.
pub struct Known {
    pub id: String,
    pub provider: Result<Provider, String>,
    pub allowed: bool,
}
fn known(a: &Added) -> Known {
    let provider = read(&place(&a.id, &a.hash)).and_then(|p| {
        ensure!(p.manifest.id == a.id && p.hash == a.hash, "it is another one than the one that was put here: something has changed its files. Put it here again");
        Ok(p)
    });
    let allowed = provider.as_ref().is_ok_and(|p| !a.allowed.is_empty() && p.hash == a.allowed);
    Known { id: a.id.clone(), provider: provider.map_err(|e| format!("{e:#}")), allowed }
}
/// Nothing of them runs, whoever asks and whatever was allowed, as long as this version holds them back.
fn in_this_version() -> Result<()> {
    ensure!(!doors::held(doors::Door::Providers), "{} are not in this version of Pounce. Nothing was done", doors::Door::Providers.name());
    Ok(())
}
pub fn list() -> Result<Vec<Known>> {
    Ok(state()?.providers.iter().map(known).collect())
}
/// Puts a copy of a folder on this Mac. Nothing of it runs before it is allowed; one of its id that was here is not any more (its files stay where they are).
pub(crate) fn add(from: &Path) -> Result<Provider> {
    use std::os::unix::fs::PermissionsExt;
    let p = read(from)?;
    let to = place(&p.manifest.id, &p.hash);
    let there = read(&to).is_ok_and(|t| t.hash == p.hash);
    if !there {
        let tmp = home().join(format!(".new-{}", sys::unguessable::<16>().map(|b| format!("{b:02x}")).concat()));
        for (name, f) in files(from)? {
            let t = tmp.join(&name);
            std::fs::create_dir_all(t.parent().context("no folder")?)?;
            // (with what macOS keeps of where it came from: what it says of programs from the web holds)
            std::fs::copy(&f, &t).with_context(|| format!("'{name}' cannot be copied"))?;
            let runs = name == p.manifest.program || std::fs::metadata(&f).is_ok_and(|m| m.permissions().mode() & 0o100 != 0);
            // (nothing writes into what was read)
            std::fs::set_permissions(&t, std::fs::Permissions::from_mode(if runs { 0o500 } else { 0o400 }))?;
        }
        // (what was read is what was copied)
        let c = read(&tmp)?;
        ensure!(c.hash == p.hash, "its files changed while they were copied; nothing was put here");
        // (a damaged copy of it makes room)
        if to.exists() {
            std::fs::rename(&to, home().join(format!(".old-{}", sys::unguessable::<16>().map(|b| format!("{b:02x}")).concat())))?
        }
        std::fs::rename(&tmp, &to)?;
    }
    change(|s| {
        let was = s.providers.iter().position(|a| a.id == p.manifest.id);
        let same = was.is_some_and(|i| s.providers[i].hash == p.hash);
        if !same {
            let a = Added { id: p.manifest.id.clone(), hash: p.hash.clone(), at: versions::unix_now(), ..Default::default() };
            match was {
                Some(i) => s.providers[i] = a,
                None => s.providers.push(a),
            }
        }
        Ok(())
    })?;
    read(&to)
}
/// The person has read exactly this and allows it. Each run of it is paid with their word (`rights::Right::Provider`).
pub(crate) fn allow(id: &str, hash: &str) -> Result<()> {
    let k = find(id)?;
    let p = k.provider.map_err(|e| anyhow!("{id}: {e}"))?;
    ensure!(p.hash == hash, "provider {id} is another one than the one that was read: read it again. Nothing was done");
    change(|s| {
        let a = s.providers.iter_mut().find(|a| a.id == id).context("the provider is gone")?;
        a.allowed = p.hash.clone();
        Ok(())
    })
}
/// It is not on this Mac any more, and neither is its key.
pub(crate) fn remove(id: &str) -> Result<()> {
    find(id)?;
    change(|s| {
        s.providers.retain(|a| a.id != id);
        Ok(())
    })?;
    keep_key(id, "", None)
}
pub fn find(id: &str) -> Result<Known> {
    let s = state()?;
    let a = s.providers.iter().find(|a| a.id == id).with_context(|| format!("there is no provider '{}' on this Mac; model(op=providers) tells which there are", plain::line(id)))?;
    Ok(known(a))
}
/// One that may run and can be asked for `kind`: the one that is named, or the first.
pub fn for_kind(kind: &str, id: Option<&str>) -> Result<Provider> {
    in_this_version()?;
    const HOW: &str = "The person puts one on this Mac and allows it: Pounce > Settings, Providers (a folder with provider.json; docs/DEVELOPING.md says what one is). Pounce itself has no model for it and no service. Nothing was made";
    let all = list()?;
    let can = |k: &&Known| k.provider.as_ref().is_ok_and(|p| p.manifest.kinds.contains_key(kind));
    let k = match id {
        Some(id) => all.iter().find(|k| k.id == id).with_context(|| format!("there is no provider '{}' on this Mac; model(op=providers) tells which there are", plain::line(id)))?,
        None => match all.iter().filter(can).max_by_key(|k| k.allowed) {
            Some(k) => k,
            None => match all.iter().find(|k| k.provider.is_err()) {
                Some(k) => bail!("provider {}: {}. Nothing was made", k.id, k.provider.as_ref().err().map_or("", String::as_str)),
                None => bail!("no provider on this Mac makes '{kind}'. {HOW}"),
            },
        },
    };
    let p = k.provider.as_ref().map_err(|e| anyhow!("provider {}: {e}", k.id))?;
    ensure!(p.manifest.kinds.contains_key(kind), "provider {} does not make '{kind}'; it makes {}", k.id, p.manifest.kinds.keys().cloned().collect::<Vec<_>>().join(", "));
    ensure!(k.allowed, "provider {} was not allowed on this Mac, or was changed since: the person at this Mac reads it and allows it (Pounce > Settings, Providers). Nothing was done", k.id);
    Ok(p.clone())
}

// ------------------------------------------------------------------ what it costs
/// Of something that is so long; None: nobody knows before.
pub fn cost(p: &Provider, kind: &str, seconds: f64) -> Option<(f64, String)> {
    let x = p.manifest.kinds.get(kind)?.price.clone()?;
    Some((((x.each + x.second * seconds.max(0.0)) * 1e4).round() / 1e4, x.currency))
}
/// "0.25 USD", "0 USD", "unknown".
pub fn cost_text(c: &Option<(f64, String)>) -> String {
    match c {
        None => "unknown".into(),
        Some((x, cur)) => {
            let t = format!("{x:.4}");
            format!("{} {cur}", t.trim_end_matches('0').trim_end_matches('.'))
        }
    }
}
fn day(at: u64) -> String {
    sys::local_time(at as i64).chars().take(10).collect()
}
/// What was spent today, of what is known.
pub fn today(id: &str) -> Result<f64> {
    let (s, now) = (state()?, day(versions::unix_now()));
    Ok(s.spent.iter().filter(|x| x.id == id && day(x.at) == now).filter_map(|x| x.cost).sum())
}
pub fn spent() -> Result<Vec<Spent>> {
    Ok(state()?.spent)
}
/// Before a run: what it costs counts from now on.
fn reserve(p: &Provider, kind: &str, cost: &Option<(f64, String)>, by: &str) -> Result<String> {
    let run = sys::unguessable::<8>().map(|b| format!("{b:02x}")).concat();
    change(|s| {
        s.spent.push(Spent { at: versions::unix_now(), id: p.manifest.id.clone(), kind: kind.into(), cost: cost.as_ref().map(|c| c.0), currency: cost.as_ref().map(|c| c.1.clone()).unwrap_or_default(), by: by.into(), run: run.clone() });
        Ok(run)
    })
}
/// What came of a run: it began, and cost what it says itself where it says it; one that did not begin (the service was busy, away, or does not know who asks) cost nothing.
fn settle(run: &str, began: bool, cost: Option<f64>) {
    let r = change(|s| {
        match s.spent.iter().position(|x| x.run == run) {
            Some(i) if !began => drop(s.spent.remove(i)),
            Some(i) => {
                s.spent[i].run.clear();
                // (what was agreed to is spent, or more: what it says itself gives nothing back)
                s.spent[i].cost = cost.into_iter().chain(s.spent[i].cost).reduce(f64::max)
            }
            None => {}
        }
        Ok(())
    });
    if let Err(e) = r {
        logw!("providers", "{e:#}")
    }
}

// ------------------------------------------------------------------ its key
const SERVICE: &str = "Pounce provider";
static HERE: Mutex<Option<BTreeMap<String, String>>> = Mutex::new(None);
/// Keys stay in this process (tests: nothing is left in the keychain of whoever runs them, and nothing of it is read).
#[doc(hidden)]
pub fn keys_stay_here() {
    HERE.lock().get_or_insert_default();
}
fn of_here(id: &str) -> String {
    format!("{} {id}", support_path().display())
}
/// The key that the person has typed for it, in the keychain, with the mark of the program that they typed it for: no other one gets it, whatever it calls itself and
/// whatever is written in files that others can write. None takes it away.
pub(crate) fn keep_key(id: &str, hash: &str, key: Option<&str>) -> Result<()> {
    let key = key.map(|k| format!("{hash}\n{k}"));
    let key = key.as_deref();
    if let Some(h) = &mut *HERE.lock() {
        match key {
            Some(k) => _ = h.insert(of_here(id), k.into()),
            None => _ = h.remove(&of_here(id)),
        }
        return Ok(());
    }
    match key {
        Some(k) => sys::keychain::set(SERVICE, id, &format!("Pounce: {id}"), k.as_bytes()),
        None => sys::keychain::delete(SERVICE, id),
    }
    .map_err(|e| anyhow!("the key could not be kept: {e}"))
}
/// That of exactly this program.
fn key(id: &str, hash: &str) -> Option<String> {
    let here = HERE.lock().as_ref().map(|h| h.get(&of_here(id)).cloned());
    let kept = match here {
        Some(k) => k?,
        None => sys::keychain::get(SERVICE, id).ok().flatten().and_then(|b| String::from_utf8(b).ok())?,
    };
    kept.split_once('\n').filter(|k| !hash.is_empty() && k.0 == hash).map(|k| k.1.to_string())
}
pub fn has_key(id: &str, hash: &str) -> bool {
    key(id, hash).is_some()
}

// ------------------------------------------------------------------ a run
/// The folder of one run: what it is given and what it gives. It goes with it.
pub struct Work(PathBuf);
impl Work {
    pub fn new() -> Result<Work> {
        let d = support_dir().join("Provider runs").join(sys::unguessable::<16>().map(|b| format!("{b:02x}")).concat());
        for x in ["in", "out"] {
            std::fs::create_dir_all(d.join(x))?
        }
        Ok(Work(d))
    }
    /// A file that it is given.
    pub fn give(&self, name: &str, b: &[u8]) -> Result<PathBuf> {
        self.write(&self.0.join("in").join(name), b)
    }
    fn write(&self, f: &Path, b: &[u8]) -> Result<PathBuf> {
        std::fs::write(f, b)?;
        Ok(f.into())
    }
    /// Its program as it was allowed, in the folder of this run, whose name nobody knows; its other files beside it, as they lie in its folder. A shell reads its script
    /// as it goes: what somebody writes into the copy in the library meanwhile is not run. Every file is read once, and what is written here is what was read, held to the
    /// mark that the person allowed. A run that is asked again (busy, signed in again) has a copy of its own.
    fn program(&self, p: &Provider) -> Result<PathBuf> {
        use std::os::unix::fs::PermissionsExt;
        let to = self.0.join(format!("program-{}", sys::unguessable::<8>().map(|b| format!("{b:02x}")).concat()));
        let (mut left, mut marks) = (BYTES, vec![]);
        for (name, f) in files(&p.dir)? {
            let b = pn_base::bounded::read_through_no_link(&f, left).with_context(|| format!("'{name}' cannot be read"))?;
            left = left.saturating_sub(b.len() as u64);
            marks.push(json!([name, plain::mark(&b)]));
            let t = to.join(&name);
            std::fs::create_dir_all(t.parent().context("no folder")?)?;
            let runs = name == p.manifest.program || std::fs::metadata(&f).is_ok_and(|m| m.permissions().mode() & 0o100 != 0);
            self.write(&t, &b)?;
            std::fs::set_permissions(&t, std::fs::Permissions::from_mode(if runs { 0o500 } else { 0o400 }))?;
        }
        ensure!(plain::mark(json!(marks).to_string().as_bytes()) == p.hash, "it was changed since it was allowed: it was not run");
        Ok(to.join(&p.manifest.program))
    }
    fn out(&self) -> PathBuf {
        self.0.join("out")
    }
    /// What it made, as it says in what order; files that it has put there and nothing else.
    pub fn made(&self, said: &Value) -> Result<Vec<PathBuf>> {
        use std::os::unix::fs::MetadataExt;
        let out = self.out();
        let mut names: Vec<String> = said["files"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(str::to_string)).collect();
        if names.is_empty() {
            // (a lock or a log of nothing, a folder that it worked in: what it made lies beside)
            let is = |e: &std::fs::DirEntry| std::fs::symlink_metadata(e.path()).is_ok_and(|m| !m.is_dir() && !(m.is_file() && m.len() == 0));
            names = std::fs::read_dir(&out)?.flatten().filter(is).filter_map(|e| e.file_name().into_string().ok()).filter(|n| !n.starts_with('.')).collect();
            names.sort()
        }
        let mut all = 0;
        let mut v = vec![];
        for n in names.iter().take(100_000) {
            let f = out.join(n);
            let plain_name = !n.starts_with('.') && Path::new(n).components().count() == 1 && matches!(Path::new(n).components().next(), Some(std::path::Component::Normal(_)));
            ensure!(plain_name, "it names '{}', which is no file that it may give", plain::line(n));
            let m = std::fs::symlink_metadata(&f).map_err(|_| anyhow!("it names '{}', which is not there", plain::line(n)))?;
            ensure!(m.is_file() && m.nlink() == 1, "'{}' is a link, or no file", plain::line(n));
            ensure!(m.len() > 0, "'{}' is empty", plain::line(n));
            // (it may have made them of files that nobody writes)
            let _ = std::fs::set_permissions(&f, std::os::unix::fs::PermissionsExt::from_mode(0o600));
            all += m.len();
            ensure!(all <= GIVES, "it gave more than {} GB", GIVES >> 30);
            v.push(f)
        }
        Ok(v)
    }
}
impl Work {
    /// Every file that it has put there, whatever it is called and wherever it lies: for what cannot be used.
    pub fn all(&self) -> Vec<PathBuf> {
        files(&self.out()).unwrap_or_else(|_| {
            let one = |e: std::fs::DirEntry| std::fs::symlink_metadata(e.path()).is_ok_and(|m| m.is_file()).then(|| (String::new(), e.path()));
            std::fs::read_dir(self.out()).into_iter().flatten().flatten().filter_map(one).collect()
        }).into_iter().map(|f| f.1).filter(|f| std::fs::metadata(f).is_ok_and(|m| m.len() > 0)).collect()
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
/// What a program wrote, for a person: in one line, not long, without the key.
fn said(text: &str, key: Option<&str>) -> String {
    let t = match key.filter(|k| k.len() > 3) {
        Some(k) => text.replace(k, secrets::MASK),
        None => text.into(),
    };
    plain::line(t.trim()).chars().take(400).collect()
}
fn masked(v: &mut Value, key: Option<&str>) {
    match v {
        Value::String(s) => *s = said(s, key),
        Value::Array(l) => l.iter_mut().for_each(|x| masked(x, key)),
        Value::Object(o) => o.values_mut().for_each(|x| masked(x, key)),
        _ => {}
    }
}
/// Asks a process and what it has started to end. (Never killed: it may be in the middle of something.)
fn end(pid: u32) {
    for who in [format!("-{pid}"), pid.to_string()] {
        let _ = Command::new("/bin/kill").args(["-TERM", &who]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    }
}
/// Runs it once. What it answered, with what it wrote for a person made readable.
fn once(p: &Provider, work: &Work, job: &Value, c: &Ctx) -> Result<Value, Trouble> {
    use std::os::unix::process::{CommandExt, ExitStatusExt};
    let no = |e: String| Trouble::No(e);
    in_this_version().map_err(|e| no(format!("{e:#}")))?;
    // as it was allowed, looked at right before it runs
    let k = find(&p.manifest.id).map_err(|e| no(format!("{e:#}")))?;
    let now = k.provider.ok().filter(|n| k.allowed && n.hash == p.hash).ok_or_else(|| no("it was changed since it was allowed, or is not allowed any more: it was not run".into()))?;
    let mut job = job.clone();
    (job["pounce"], job["version"], job["out"]) = (json!("job"), json!(1), json!(work.out()));
    let file = work.0.join("job.json");
    std::fs::write(&file, job.to_string()).map_err(|e| no(e.to_string()))?;
    let key = key(&p.manifest.id, &now.hash);
    let program = work.program(&now).map_err(|e| no(format!("{e:#}")))?;
    let mut cmd = Command::new(program);
    hooks::bare(&mut cmd);
    // (an interpreter that keeps compiled text beside its program would make another program of it)
    cmd.env("PYTHONDONTWRITEBYTECODE", "1");
    // a group of its own: what it starts is asked to end with it
    cmd.arg(&file).current_dir(&work.0).process_group(0).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| no(format!("its program cannot be run: {e}")))?;
    let (pid, t0, time) = (child.id(), Instant::now(), p.manifest.time());
    // the key goes through this pipe, and nowhere else
    if let Some(mut to) = child.stdin.take() {
        let k = key.clone().map(|k| k + "\n").unwrap_or_default();
        std::thread::spawn(move || drop(to.write_all(k.as_bytes())));
    }
    let (tx, rx) = std::sync::mpsc::sync_channel::<String>(64);
    if let Some(out) = child.stdout.take() {
        std::thread::spawn(move || {
            // (to its end, whoever still listens: a program whose pipe is closed dies of it, and what it was paid for with it)
            let mut r = BufReader::new(out);
            let mut b = vec![];
            while r.by_ref().take(SAID as u64).read_until(b'\n', &mut b).is_ok_and(|n| n > 0) {
                let whole = b.len() < SAID || b.ends_with(b"\n");
                let _ = if whole { tx.send(String::from_utf8_lossy(&b).trim().to_string()) } else { Ok(()) };
                b.clear()
            }
        });
    }
    let (etx, erx) = std::sync::mpsc::channel();
    if let Some(err) = child.stderr.take() {
        std::thread::spawn(move || {
            let (mut b, mut err, mut x) = (vec![], err, [0; 4096]);
            while let Ok(n) = err.read(&mut x)
                && n > 0
            {
                // (the last of it: what went wrong stands there)
                b.extend_from_slice(&x[..n]);
                let over = b.len().saturating_sub(16 << 10);
                b.drain(..over);
            }
            let _ = etx.send(String::from_utf8_lossy(&b).into_owned());
        });
    }
    let mut answer = None;
    let mut heard = |l: String| {
        if let Ok(v) = serde_json::from_str::<Value>(&l)
            && v.is_object()
        {
            match v["progress"].as_f64() {
                Some(x) => (c.progress)(x.clamp(0.0, 1.0), &said(v["words"].as_str().unwrap_or("generating"), key.as_deref())),
                None => answer = Some(v),
            }
        }
    };
    let status = loop {
        // (one that talks without a pause is looked at as often as one that says nothing)
        match rx.recv_timeout(Duration::from_millis(30)) {
            Ok(l) => {
                heard(l);
                (0..64).map_while(|_| rx.try_recv().ok()).for_each(&mut heard)
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => std::thread::sleep(Duration::from_millis(10)),
            Err(_) => {}
        }
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Err(e) => return Err(no(e.to_string())),
            Ok(None) => {}
        }
        let late = t0.elapsed() >= time;
        if late || (c.cancelled)() {
            end(pid);
            std::thread::spawn(move || drop(child.wait()));
            return Err(no(if late { format!("it did not end within {} s and was asked to; what it may have cost is not known here", time.as_secs_f64()) } else { "cancelled: it was asked to end; what it may have cost is not known here".into() }));
        }
    };
    // (something that it has left behind may go on writing; then it is asked to end with it, whatever it was given: its group, of which it was the first)
    let t1 = Instant::now();
    while t1.elapsed() < Duration::from_secs(2)
        && let Ok(l) = rx.recv_timeout(Duration::from_millis(200))
    {
        heard(l)
    }
    let _ = Command::new("/bin/kill").args(["-TERM", &format!("-{pid}")]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    let Some(mut v) = answer else {
        let e = said(&erx.recv_timeout(Duration::from_millis(200)).unwrap_or_default(), key.as_deref());
        let how = match status.code() {
            Some(0) => "ended without an answer".to_string(),
            Some(n) => format!("ended with {n}"),
            None => format!("was ended by signal {}", status.signal().unwrap_or(0)),
        };
        return Err(no(if e.is_empty() { format!("it {how}") } else { format!("it {how}: {e}") }));
    };
    masked(&mut v, key.as_deref());
    let words = |k: &str| v[k].as_str().map(str::to_string);
    if let Some(n) = v["busy"].as_f64() {
        return Err(Trouble::Busy(Duration::from_secs_f64(n.clamp(0.0, 86400.0))));
    }
    if v["expired"] == true {
        return Err(Trouble::Expired);
    }
    if let Some(w) = words("away") {
        return Err(Trouble::Away(w));
    }
    if let Some(w) = words("no") {
        return Err(no(w));
    }
    if !status.success() {
        return Err(no(format!("it ended with {}", status.code().unwrap_or(-1))));
    }
    Ok(v)
}
/// What a program says that it cost: an amount, however large (what it is is said, never dropped).
pub fn said_cost(v: &Value) -> Option<f64> {
    v["cost"].as_f64().filter(|x| x.is_finite() && *x >= 0.0)
}
/// A provider as a service that is asked again when it is busy or away, and that signs in again once.
pub struct Program<'a> {
    pub p: Provider,
    pub c: &'a Ctx<'a>,
    /// What every job of it says besides: the film, the timeline.
    pub about: Value,
}
impl Program<'_> {
    fn run(&self, work: &Work, job: Value) -> Result<Value, Trouble> {
        let mut j = self.about.clone();
        for (k, v) in job.as_object().into_iter().flatten() {
            j[k] = v.clone()
        }
        once(&self.p, work, &j, self.c)
    }
    pub fn wait(&self, d: Duration) -> bool {
        let t = Instant::now();
        while t.elapsed() < d && !(self.c.cancelled)() {
            std::thread::sleep(Duration::from_millis(50))
        }
        !(self.c.cancelled)()
    }
}
fn work() -> Result<Work, Trouble> {
    Work::new().map_err(|e| Trouble::No(format!("{e:#}")))
}
impl Service for Program<'_> {
    fn name(&self) -> String {
        self.p.manifest.called()
    }
    fn put(&self, movie: &Path) -> Result<String, Trouble> {
        let v = self.run(&work()?, json!({"op": "put", "kind": "review", "movie": movie}))?;
        Ok(v["version"].as_str().map_or_else(|| file_name(&movie.to_string_lossy()).to_string(), str::to_string))
    }
    fn take(&self) -> Result<Option<Vec<u8>>, Trouble> {
        let w = work()?;
        let v = self.run(&w, json!({"op": "take", "kind": "review"}))?;
        let f = w.made(&v).map_err(|e| Trouble::No(format!("{e:#}")))?;
        f.first().map(|f| pn_base::bounded::read_through_no_link(f, 64 << 20).map_err(|e| Trouble::No(e.to_string()))).transpose()
    }
    fn give(&self, sheet: &[u8]) -> Result<(), Trouble> {
        let w = work()?;
        let f = w.give("comments.json", sheet).map_err(|e| Trouble::No(format!("{e:#}")))?;
        self.run(&w, json!({"op": "give", "kind": "review", "comments": f})).map(drop)
    }
    fn renew(&self) -> bool {
        work().is_ok_and(|w| self.run(&w, json!({"op": "renew"})).is_ok_and(|v| v["ok"] == true))
    }
}
/// Has it make something: what it answered, and the folder with it. What it cost is noted, whatever came of it.
pub fn generate(p: &Provider, kind: &str, job: Value, work: &Work, known: &Option<(f64, String)>, c: &Ctx) -> Result<Value> {
    let run = reserve(p, kind, known, c.actor)?;
    let s = Program { p: p.clone(), c, about: json!({"op": "generate", "kind": kind, "cost": known.as_ref().map(|(x, cur)| json!({"amount": x, "currency": cur}))}) };
    let began = std::cell::Cell::new(false);
    let r = asked(&s, "make it", &|d| s.wait(d), &|| {
        let r = s.run(work, job.clone());
        // (one that was busy, away or does not know who asks has made nothing)
        began.set(!matches!(r, Err(Trouble::Busy(_) | Trouble::Away(_) | Trouble::Expired)));
        r
    });
    settle(&run, began.get(), r.as_ref().ok().and_then(said_cost));
    r.map_err(|e| anyhow!("{}", format!("{e:#}").replacen("review service", "provider", 1)))
}
