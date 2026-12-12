//! Plug-ins of pictures on this Mac (fx-plugin): where they lie, which of them a person has reviewed, and what changes while Pounce is open. One folder each in the
//! user's library, shared by the application, the CLI and agents; a plug-in that is being written stays where it is and is followed. What a plug-in says of itself
//! counts for nothing: a person reviews exactly what it is, and one that differs in a sign is another one.
use pn_base::*;
use parking_lot::Mutex;
use pn_model::plug::{self, EXT, MANIFEST, Package, Plugin};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

const FOLDER: &str = "Plug-ins";
const FOLLOW: &str = "follow.json";
const SEALED: &str = "kernels.sealed";
const EVERY: Duration = Duration::from_millis(400);
/// Reviews that are kept; the oldest go.
const MOST: usize = 500;

pub fn folder() -> PathBuf {
    support_dir().join(FOLDER)
}
fn place(key: &str) -> PathBuf {
    folder().join(key.trim_start_matches(plug::PLUG))
}
// ------------------------------------------------------------------ what a person has reviewed
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Review {
    pub key: String,
    /// All of it. A hash alone could be met by another text.
    pub text: String,
    /// Whatever lies in this folder from then on, as it changes: a person writes it there.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub follows: String,
    pub by: String,
    /// Seconds since 1970.
    pub at: u64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
}
static ONE: Mutex<()> = Mutex::new(());
fn reviews_file() -> PathBuf {
    folder().join("Reviewed.json")
}
fn reviews() -> Vec<Review> {
    std::fs::read(reviews_file()).ok().and_then(|b| serde_json::from_slice(&b).map_err(|e| logw!("plug", "{}: {e}", reviews_file().display())).ok()).unwrap_or_default()
}
/// The review of exactly this, or of the folder that it lies in, on this Mac.
pub fn reviewed(p: &Package, followed: Option<&Path>) -> Option<Review> {
    let (t, key) = (p.text(), p.manifest.key());
    let here = followed.map(|f| f.to_string_lossy().into_owned());
    reviews().into_iter().rev().find(|r| r.key == key && !r.by.is_empty() && (r.text == t || !r.follows.is_empty() && here.as_deref() == Some(&*r.follows)))
}
fn keep(r: Review) -> Result<()> {
    let _one = ONE.lock();
    let mut v = reviews();
    v.retain(|x| x.key != r.key || x.text != r.text || x.follows != r.follows);
    v.push(r);
    let n = v.len().saturating_sub(MOST);
    v.drain(..n);
    std::fs::create_dir_all(folder())?;
    write_atomic(&reviews_file(), &serde_json::to_vec_pretty(&v)?)
}
/// What a person's answer is for: exactly this text.
pub fn token(p: &Package) -> String {
    format!("plug-in {} {}", p.manifest.key(), p.text())
}
pub fn hash(p: &Package) -> String {
    plain::mark(p.text().as_bytes())
}
fn now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}
// ------------------------------------------------------------------ what the compiler made of it
/// What was compiled apart on this Mac, and what was refused in this session.
#[derive(Default)]
struct Compiled {
    /// By the folder that the library is in.
    homes: HashMap<PathBuf, Vec<String>>,
    refused: HashMap<String, pn_gpu::apart::Refused>,
}
static COMPILED: std::sync::LazyLock<Mutex<Compiled>> = std::sync::LazyLock::new(Default::default);
fn compiled_file() -> PathBuf {
    folder().join("Compiled.json")
}
/// What the compiler is given, by this system: another one compiles otherwise.
fn mark(p: &Package) -> String {
    let m = sys::hmac(sys::about(c"kern.osversion").as_bytes(), &[pn_render::fx::plug::source(p).as_bytes()]);
    m.iter().map(|b| format!("{b:02x}")).collect()
}
/// Whether the compiler takes it. It is asked once for what it is, in a process of its own, in so much time and memory (`pn_gpu::apart`). Only what a person has
/// reviewed comes here.
fn taken(p: &Package) -> std::result::Result<(), pn_gpu::apart::Refused> {
    if p.msl.is_empty() || p.works.is_empty() {
        return Ok(());
    }
    let m = mark(p);
    let home = folder();
    {
        let c = COMPILED.lock();
        if let Some(e) = c.refused.get(&m) {
            return Err(e.clone());
        }
    }
    if was_taken(p) {
        return Ok(());
    }
    match pn_render::fx::plug::check(p, pn_gpu::apart::LIMITS) {
        Ok(t) => {
            logi!("plug", "{}: compiled in {:.1} s and {} MB", p.manifest.key(), t.time.as_secs_f64(), t.memory >> 20);
            let mut c = COMPILED.lock();
            let known = c.homes.entry(home).or_default();
            if !known.contains(&m) {
                known.push(m)
            }
            let n = known.len().saturating_sub(MOST);
            known.drain(..n);
            let b = serde_json::to_vec_pretty(known).unwrap_or_default();
            if let Err(e) = std::fs::create_dir_all(folder()).map_err(AnyError::from).and_then(|_| write_atomic(&compiled_file(), &b)) {
                logw!("plug", "{e:#}")
            }
            Ok(())
        }
        Err(e) => {
            loge!("plug", "{}: {e}: {e:?}", p.manifest.key());
            // (what failed for another reason than itself is tried again)
            if !matches!(e, pn_gpu::apart::Refused::Failed(_)) {
                COMPILED.lock().refused.insert(m, e.clone());
            }
            Err(e)
        }
    }
}
/// It was compiled apart on this Mac, for this system, before.
fn was_taken(p: &Package) -> bool {
    if p.msl.is_empty() || p.works.is_empty() {
        return true;
    }
    let mut c = COMPILED.lock();
    let known = c.homes.entry(folder()).or_insert_with(|| std::fs::read(compiled_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default());
    known.contains(&mark(p))
}
/// What was compiled apart is made here as well, before it is asked for.
fn ready(p: &Package) -> std::result::Result<(), pn_gpu::apart::Refused> {
    if p.msl.is_empty() || p.works.is_empty() {
        return Ok(());
    }
    pn_gpu::autorelease(|| pn_render::fx::plug::compile(p)).map(drop).map_err(|e| pn_gpu::apart::Refused::Compiler(format!("{e:#}")))
}
/// Why the compiler did not take it, when it was asked.
fn refused(p: &Package) -> Option<pn_gpu::apart::Refused> {
    let c = COMPILED.lock();
    if c.refused.is_empty() { None } else { c.refused.get(&mark(p)).cloned() }
}
// ------------------------------------------------------------------ sealed kernels
/// Kernels that only a password opens: AES-256 with a key that the password gives (PBKDF2, HMAC-SHA-256), and a mark over both.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Sealed {
    rounds: u32,
    salt: String,
    iv: String,
    mark: String,
    data: String,
}
const ROUNDS: u32 = 600_000;
/// A file may say more; it would hold the program up for long.
const MOST_ROUNDS: u32 = 5_000_000;
impl Sealed {
    fn close(files: &BTreeMap<String, String>, password: &str) -> Result<Sealed> {
        ensure!(password.chars().count() >= 4, "a password has at least four characters");
        let (salt, iv) = (sys::unguessable::<16>(), sys::unguessable::<16>());
        let k = sys::stretched(&sys::nfc(password), &salt, ROUNDS).context("no key can be made of this")?;
        let data = sys::aes(true, &k[..32].try_into()?, &iv, &serde_json::to_vec(files)?).context("it cannot be sealed")?;
        let mark = sys::hmac(&k[32..], &[&iv, &data]);
        Ok(Sealed { rounds: ROUNDS, salt: base64_encode(&salt), iv: base64_encode(&iv), mark: base64_encode(&mark), data: base64_encode(&data) })
    }
    fn key(&self, password: &str) -> Result<[u8; 64]> {
        ensure!((1..=MOST_ROUNDS).contains(&self.rounds), "the sealed kernels are damaged");
        let salt = base64_decode(&self.salt).context("the sealed kernels are damaged")?;
        sys::stretched(&sys::nfc(password), &salt, self.rounds).context("no key can be made of this")
    }
    fn open(&self, k: &[u8; 64]) -> Result<BTreeMap<String, String>> {
        let of = |x: &str| base64_decode(x).context("the sealed kernels are damaged");
        let (iv, mark, data) = (of(&self.iv)?, of(&self.mark)?, of(&self.data)?);
        let iv: [u8; 16] = iv.try_into().ok().context("the sealed kernels are damaged")?;
        ensure!(sys::hmac(&k[32..], &[&iv, &data])[..] == mark[..], "this is not the password of the plug-in");
        let text = sys::aes(false, &k[..32].try_into()?, &iv, &data).context("the sealed kernels are damaged")?;
        serde_json::from_slice(&text).context("the sealed kernels are damaged")
    }
}
/// Keys of sealed plug-ins whose password was given here: what the password made, not the password.
fn keys_file() -> PathBuf {
    folder().join("Keys.json")
}
fn keys() -> HashMap<String, String> {
    std::fs::read(keys_file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
fn keep_key(salt: &str, k: &[u8; 64]) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let _one = ONE.lock();
    let mut v = keys();
    v.insert(salt.into(), base64_encode(k));
    std::fs::create_dir_all(folder())?;
    write_atomic(&keys_file(), &serde_json::to_vec_pretty(&v)?)?;
    std::fs::set_permissions(keys_file(), std::fs::Permissions::from_mode(0o600))?;
    Ok(())
}
fn known_key(salt: &str) -> Option<[u8; 64]> {
    base64_decode(keys().get(salt)?).ok()?.try_into().ok()
}
// ------------------------------------------------------------------ what lies there
/// A file of a plug-in: one of its folder, no way out of it, and as long as such a file is.
fn text(f: &Path, most: usize) -> Result<String> {
    let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let m = std::fs::symlink_metadata(f).with_context(|| format!("there is no file {name}"))?;
    ensure!(m.is_file(), "{name} is no file of its own");
    ensure!(m.len() as usize <= most, "{name} is longer than {} KB", most >> 10);
    let b = pn_base::bounded::read(f, most as u64).with_context(|| format!("{name} cannot be read"))?;
    String::from_utf8(b).ok().with_context(|| format!("{name} is no text"))
}
/// What is wrong with a plug-in, one thing a line.
fn wrong(v: Vec<String>) -> AnyError {
    anyhow!("the plug-in is not sound: {}", v.join("; "))
}
/// Reads a plug-in: a folder, or one file with kernels.
pub fn read(path: &Path, password: Option<&str>) -> Result<Package> {
    let m = std::fs::metadata(path).with_context(|| format!("there is nothing at {}", path.display()))?;
    if m.is_file() {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if name.to_lowercase().ends_with(".dctl") {
            return Package::parse_dctl(&name, &text(path, plug::kernel::MAX_TEXT)?).map_err(wrong);
        }
        ensure!(name.ends_with(".metal"), "{name} is no plug-in: a folder with {MANIFEST}, one file that ends with .metal, or a DCTL file");
        return Package::parse_file(&name, &text(path, plug::kernel::MAX_TEXT)?).map_err(wrong);
    }
    // a shader that was installed lies there as the file that it was
    if !path.join(MANIFEST).exists()
        && let Some(f) = std::fs::read_dir(path)?.flatten().map(|e| e.path()).find(|f| f.extension().is_some_and(|e| e == "metal" || e.eq_ignore_ascii_case("dctl")))
        && path.starts_with(folder())
    {
        let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if name.to_lowercase().ends_with(".dctl") {
            return Package::parse_dctl(&name, &text(&f, plug::kernel::MAX_TEXT)?).map_err(wrong);
        }
        return Package::parse_file(&name, &text(&f, plug::kernel::MAX_TEXT)?).map_err(wrong);
    }
    ensure!(path.join(MANIFEST).exists(), "{} is no plug-in: there is no {MANIFEST} in it", path.display());
    let manifest = text(&path.join(MANIFEST), 1 << 18)?;
    if path.join(SEALED).exists() {
        let s = text(&path.join(SEALED), 4 << 20)?;
        let sealed: Sealed = serde_json::from_str(&s).with_context(|| format!("{SEALED} is damaged"))?;
        let key = match password {
            Some(p) => {
                let k = sealed.key(p)?;
                sealed.open(&k)?;
                keep_key(&sealed.salt, &k)?;
                Some(k)
            }
            None => known_key(&sealed.salt),
        };
        let files = key.map(|k| sealed.open(&k)).transpose()?;
        return Package::parse(&manifest, files, s).map_err(wrong);
    }
    // (only what it says are its kernels is read; when it says nonsense, the package says so)
    let names: Vec<String> = serde_json::from_str::<Value>(&manifest).ok().and_then(|v| v["kernels"].as_array().map(|l| l.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())).unwrap_or_else(|| vec!["kernels.metal".into()]);
    let mut files = BTreeMap::new();
    for n in names.iter().take(16) {
        let plain = !n.contains(['/', '\\']) && !n.starts_with('.') && n.ends_with(".metal");
        if plain && path.join(n).symlink_metadata().is_ok() {
            files.insert(n.clone(), text(&path.join(n), plug::kernel::MAX_TEXT)?);
        }
    }
    Package::parse(&manifest, Some(files), String::new()).map_err(wrong)
}
/// The files that make it up, with when they were written.
fn stamp(path: &Path) -> Vec<(PathBuf, Option<SystemTime>, u64)> {
    let one = |p: PathBuf| std::fs::symlink_metadata(&p).ok().map(|m| (p, m.modified().ok(), m.len()));
    let mut v: Vec<_> = match std::fs::read_dir(path) {
        Ok(d) => d.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "metal" || e == "json" || e == "sealed" || e.eq_ignore_ascii_case("dctl"))).filter_map(one).collect(),
        Err(_) => one(path.to_path_buf()).into_iter().collect(),
    };
    v.sort();
    v
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Follow {
    path: PathBuf,
}
/// Where it is read from: what it follows, else its folder of the library.
fn follows(dir: &Path) -> Option<PathBuf> {
    let f: Follow = serde_json::from_slice(&std::fs::read(dir.join(FOLLOW)).ok()?).ok()?;
    Some(f.path)
}
/// A plug-in of the library.
#[derive(Clone, Debug)]
pub struct Known {
    pub key: String,
    /// What is known of it; None: what lies there is none.
    pub plugin: Option<Arc<Plugin>>,
    pub follows: Option<PathBuf>,
    /// Why what lies there now is not what is drawn.
    pub problem: String,
}
type Stamp = Vec<(PathBuf, Option<SystemTime>, u64)>;
struct Seen {
    stamp: Stamp,
    known: Known,
}
#[derive(Default)]
struct Shelf {
    /// By home and key.
    seen: BTreeMap<(Option<Arc<Path>>, String), Seen>,
    running: HashSet<Option<Arc<Path>>>,
    told: u64,
}
static SHELF: std::sync::LazyLock<Mutex<Shelf>> = std::sync::LazyLock::new(Default::default);
type Tell = Box<dyn Fn() -> bool + Send + Sync>;
static TOLD: Mutex<Vec<Tell>> = Mutex::new(vec![]);
/// Called when plug-ins came, went or are others now; until it says false.
pub fn on_changed(f: impl Fn() -> bool + Send + Sync + 'static) {
    TOLD.lock().push(Box::new(f))
}
pub(crate) fn tell() {
    SHELF.lock().told += 1;
    let mut l = std::mem::take(&mut *TOLD.lock());
    l.retain(|f| f());
    TOLD.lock().extend(l)
}
/// Another number when something of it may be other.
pub fn told() -> u64 {
    SHELF.lock().told
}
/// Looks at one of them again when it was touched; whether it is another one now.
fn look(home: &Option<Arc<Path>>, key: &str, dir: &Path, again: bool) -> bool {
    look_or_later(home, key, dir, again, false)
}
/// The same; `later`: what was reviewed is compiled in the background (`start`).
fn look_or_later(home: &Option<Arc<Path>>, key: &str, dir: &Path, again: bool, later: bool) -> bool {
    let f = follows(dir);
    let from = f.clone().filter(|p| p.exists()).unwrap_or_else(|| dir.to_path_buf());
    let mut s = stamp(&from);
    s.extend(stamp(dir));
    let at = (home.clone(), key.to_string());
    if !again && SHELF.lock().seen.get(&at).is_some_and(|x| x.stamp == s && x.known.follows == f) {
        return false;
    }
    let was = SHELF.lock().seen.get(&at).map(|x| (x.known.problem.clone(), x.known.plugin.as_ref().map(|p| (p.stamp, p.reviewed))));
    let of = |p: &Package| -> Result<()> {
        ensure!(p.manifest.key() == key, "it is {} {} now, and not {}", p.manifest.id, p.manifest.version, key.trim_start_matches(plug::PLUG));
        Ok(())
    };
    let mut problem = String::new();
    if f.as_ref().is_some_and(|p| !p.exists()) {
        problem = format!("{} is not there: what was installed is drawn", f.as_ref().map(|p| p.display().to_string()).unwrap_or_default())
    }
    let read = read(&from, None).and_then(|p| of(&p).map(|_| p)).map(|p| (reviewed(&p, f.as_deref()).is_some(), p)).and_then(|(ok, p)| {
        if ok && later {
            // (what was compiled apart before is drawn at once and made here meanwhile; what was not is drawn when it was)
            let before = was_taken(&p);
            if !before {
                plug::set_compiling(key, true)
            }
            LATER.lock().push((home.clone(), key.to_string(), dir.to_path_buf(), before));
            return Ok((true, p));
        }
        // (who is asked to draw it has no time to wait for the compiler; what nobody has reviewed is not given to it)
        match if ok { taken(&p).and_then(|_| ready(&p)).err() } else { refused(&p) } {
            // what was drawn before is drawn on; where there is none, it is known, and is not
            Some(e) if ok && plug::find(key).is_some_and(|x| x.runs()) => bail!("{e}"),
            Some(e) => {
                problem = e.to_string();
                Ok((false, p))
            }
            None => Ok((ok, p)),
        }
    });
    let plugin = match read {
        Ok((ok, p)) => {
            match plug::register(p, ok, problem.clone()) {
                Ok(p) => Some(p),
                Err(e) => {
                    problem = e;
                    plug::find(key)
                }
            }
        }
        // the last one that was sound is drawn on
        Err(e) => {
            problem = format!("{e:#}");
            plug::find(key).map(|p| plug::register((*p.package).clone(), p.reviewed, problem.clone()).unwrap_or(p))
        }
    };
    let is = (problem.clone(), plugin.as_ref().map(|p| (p.stamp, p.reviewed)));
    SHELF.lock().seen.insert(at, Seen { stamp: s, known: Known { key: key.into(), plugin, follows: f, problem } });
    was != Some(is)
}
/// The library as it lies there now; what changed is known from then on. Whether anything did.
pub fn refresh() -> bool {
    refresh_or_later(false)
}
/// What is compiled when the program begins: the home, the key, its folder, and whether it was compiled apart before.
type Later = (Option<Arc<Path>>, String, PathBuf, bool);
static LATER: Mutex<Vec<Later>> = Mutex::new(vec![]);
/// The library when the program begins. What a person reviewed is known at once; what was compiled apart on this Mac before is drawn at once and made here in
/// the background, what was not (a library of before, an update of macOS) is compiled apart in the background and drawn when it is ready: nothing of it holds
/// the engine up (a delivery waits for it, the viewer goes on without it and draws it when it is there).
pub fn start() {
    refresh_or_later(true);
    let home = own_home();
    let later: Vec<Later> = {
        let mut l = LATER.lock();
        let (mine, rest) = std::mem::take(&mut *l).into_iter().partition(|x| x.0 == home);
        *l = rest;
        mine
    };
    if later.is_empty() {
        return;
    }
    sys::spawn("pounce.plugs.start", sys::Qos::Utility, move || {
        // (what can be drawn at once is made first)
        let (before, apart): (Vec<Later>, Vec<Later>) = later.into_iter().partition(|x| x.3);
        for (_, key, ..) in before {
            if let Some(p) = plug::find(&key)
                && let Err(e) = pn_gpu::autorelease(|| ready(&p.package))
            {
                logw!("plug", "{key}: {e}")
            }
        }
        for (h, key, dir, _) in apart {
            // (what the compiler does not take apart is not drawn: it was known as reviewed meanwhile, not drawn)
            if let Some(p) = plug::find(&key) {
                let _ = plug::register((*p.package).clone(), false, String::new());
            }
            pn_gpu::autorelease(|| look(&h, &key, &dir, true));
            plug::set_compiling(&key, false);
            tell()
        }
    });
}
fn refresh_or_later(later: bool) -> bool {
    let home = own_home();
    let dir = support_path().join(FOLDER);
    let mut there = vec![];
    for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let key = format!("{}{name}", plug::PLUG);
        if plug::parts(&key).is_some_and(|(id, n)| plug::is_id(id) && n.is_some()) && e.path().is_dir() {
            there.push((key, e.path()))
        }
    }
    let mut changed = false;
    for (k, d) in &there {
        changed |= look_or_later(&home, k, d, false, later)
    }
    let gone: Vec<String> = SHELF.lock().seen.keys().filter(|k| k.0 == home && !there.iter().any(|t| t.0 == k.1)).map(|k| k.1.clone()).collect();
    for k in gone {
        SHELF.lock().seen.remove(&(home.clone(), k.clone()));
        plug::forget(&k);
        changed = true
    }
    if changed {
        tell()
    }
    if !there.is_empty() {
        watch(home)
    }
    changed
}
/// Looks every now and then, as long as there are some.
fn watch(home: Option<Arc<Path>>) {
    if !SHELF.lock().running.insert(home.clone()) {
        return;
    }
    sys::spawn("pounce.plugs", sys::Qos::Utility, move || {
        loop {
            std::thread::sleep(EVERY);
            // (a home of a test is gone with it)
            if home.as_ref().is_some_and(|h| !h.exists()) || !SHELF.lock().seen.keys().any(|k| k.0 == home) {
                SHELF.lock().running.remove(&home);
                return;
            }
            pn_gpu::autorelease(|| refresh());
        }
    });
}
pub fn list() -> Vec<Known> {
    refresh();
    let home = own_home();
    SHELF.lock().seen.iter().filter(|x| x.0.0 == home).map(|x| x.1.known.clone()).collect()
}
pub fn known(key: &str) -> Option<Known> {
    SHELF.lock().seen.get(&(own_home(), key.to_string())).map(|x| x.known.clone())
}
// ------------------------------------------------------------------ installing
pub struct How<'a> {
    /// It stays where it is, and what is changed there is seen.
    pub follow: bool,
    /// Also over a newer version, and over one that projects could not be brought to.
    pub overwrite: bool,
    pub password: Option<&'a str>,
}
/// What an installation would do, or why it would not.
pub struct Plan {
    pub package: Package,
    /// The version that it takes the place of.
    pub replaces: Option<String>,
    /// What projects that use that one would miss.
    pub breaks: Vec<String>,
}
pub fn plan(path: &Path, how: &How) -> Result<Plan> {
    let package = read(path, how.password)?;
    let key = package.manifest.key();
    let old = read(&follows(&place(&key)).filter(|p| p.exists()).unwrap_or_else(|| place(&key)), None).ok();
    let replaces = old.as_ref().map(|o| o.manifest.version.clone());
    let breaks = old.as_ref().map_or(vec![], |o| package.breaks(&o.manifest));
    if let Some(o) = old.filter(|_| !how.overwrite) {
        let (m, w) = (&package.manifest, &o.manifest);
        ensure!(m.numbers() >= w.numbers(), "{} {} is here, which is newer than {}; overwrite=true takes the older one", w.id, w.version, m.version);
        ensure!(breaks.is_empty(), "{} {} is none that projects with {} can use: {}. Raise the first number of its version, or overwrite=true", m.id, m.version, w.version, breaks.join("; "));
        ensure!(m.numbers() != w.numbers() || package.text() == o.text() || how.follow, "{} {} is here and is another one: raise its version, or overwrite=true", m.id, m.version);
    }
    // (nobody has reviewed it: the compiler does not see it)
    Ok(Plan { package, replaces, breaks })
}
/// Into the library. It is drawn when a person has reviewed it.
pub fn install(path: &Path, how: &How) -> Result<(Plan, Known)> {
    let p = plan(path, how)?;
    let key = p.package.manifest.key();
    let to = place(&key);
    std::fs::create_dir_all(folder()).with_context(|| format!("cannot make {}", folder().display()))?;
    let own = path.canonicalize().ok().zip(to.canonicalize().ok()).is_some_and(|(a, b)| a == b);
    ensure!(!own, "this is the plug-in of the library itself");
    // all of it beside, then in its place
    let new = folder().join(format!(".new-{}", sys::unguessable::<6>().iter().map(|b| format!("{b:02x}")).collect::<String>()));
    let put = || -> Result<()> {
        std::fs::create_dir_all(&new)?;
        if path.is_file() {
            write_atomic(&new.join(path.file_name().unwrap_or_default()), &pn_base::bounded::read(path, pn_base::bounded::DOCUMENT)?)?
        } else {
            write_atomic(&new.join(MANIFEST), &pn_base::bounded::read(&path.join(MANIFEST), pn_base::bounded::DOCUMENT)?)?;
            match (&p.package.files, p.package.sealed.is_empty()) {
                (Some(f), true) => f.iter().try_for_each(|(n, t)| write_atomic(&new.join(n), t.as_bytes()))?,
                _ => write_atomic(&new.join(SEALED), p.package.sealed.as_bytes())?,
            }
        }
        if how.follow {
            let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
            write_atomic(&new.join(FOLLOW), &serde_json::to_vec_pretty(&Follow { path })?)?
        }
        if to.exists() {
            aside(&to)?
        }
        sys::rename_new(&new, &to).with_context(|| format!("cannot write {}", to.display()))
    };
    put().inspect_err(|_| drop(std::fs::remove_dir_all(&new)))?;
    look(&own_home(), &key, &to, true);
    tell();
    watch(own_home());
    let k = known(&key).context("the plug-in cannot be read where it was put")?;
    Ok((p, k))
}
/// Kept, as everything that is taken out of the library.
fn aside(dir: &Path) -> Result<()> {
    let to = folder().join(".Removed");
    std::fs::create_dir_all(&to)?;
    let to = crate::job::free_path(&to.join(dir.file_name().unwrap_or_default()));
    sys::rename_new(dir, &to).with_context(|| format!("cannot move {}", dir.display()))
}
/// Out of the library; projects that use it keep what they say of it.
pub fn uninstall(key: &str) -> Result<PathBuf> {
    let d = place(key);
    ensure!(d.is_dir(), "there is no plug-in {} on this Mac", key.trim_start_matches(plug::PLUG));
    aside(&d)?;
    refresh();
    Ok(folder().join(".Removed"))
}
/// A person has reviewed exactly this; `follow`: and what is written in the folder that it follows from then on.
pub fn review(key: &str, hash_seen: Option<&str>, follow: bool, by: &str, note: &str) -> Result<Known> {
    let k = known(key).with_context(|| format!("there is no plug-in {} on this Mac", key.trim_start_matches(plug::PLUG)))?;
    let p = k.plugin.clone().with_context(|| format!("there is nothing sound to review: {}", k.problem))?;
    // (what was read, and nothing that came in its place since)
    ensure!(hash_seen.is_none_or(|h| h == hash(&p.package)), "plug-in {} is another one than the one that was read: read it again. Nothing was done", key.trim_start_matches(plug::PLUG));
    let follows = match &k.follows {
        Some(f) if follow => f.to_string_lossy().into_owned(),
        _ => String::new(),
    };
    // a person has read it: now the compiler does
    if let Err(e) = taken(&p.package) {
        look(&own_home(), key, &place(key), true);
        tell();
        bail!("plug-in {} is not reviewed: {e}", key.trim_start_matches(plug::PLUG))
    }
    keep(Review { key: key.into(), text: p.package.text(), follows, by: by.into(), at: now(), note: note.into() })?;
    look(&own_home(), key, &place(key), true);
    tell();
    known(key).context("gone meanwhile")
}
/// Opens a sealed one: its password is the one that it was sealed with.
pub fn unseal(key: &str, password: &str) -> Result<Known> {
    let k = known(key).with_context(|| format!("there is no plug-in {} on this Mac", key.trim_start_matches(plug::PLUG)))?;
    read(&k.follows.filter(|p| p.exists()).unwrap_or_else(|| place(key)), Some(password))?;
    look(&own_home(), key, &place(key), true);
    tell();
    known(key).context("gone meanwhile")
}
/// A copy of a plug-in whose kernels only a password opens.
pub fn seal(path: &Path, to: &Path, password: &str) -> Result<Package> {
    let p = read(path, None)?;
    let files = p.files.as_ref().filter(|_| p.sealed.is_empty()).context("it is sealed already")?;
    let s = Sealed::close(files, password)?;
    ensure!(!to.exists(), "{} is there already", to.display());
    pn_base::ground::folder(to)?;
    write_atomic(&to.join(MANIFEST), &serde_json::to_vec_pretty(&p.manifest)?)?;
    write_atomic(&to.join(SEALED), &serde_json::to_vec_pretty(&s)?)?;
    Ok(p)
}
/// The folder of a plug-in is called so.
pub fn named(id: &str) -> String {
    format!("{id}.{EXT}")
}
/// A plug-in to begin with: an effect, a transition or a generator that does something small.
pub fn starter(kind: plug::Kind, id: &str, name: &str) -> (Value, String) {
    let params = json!([{"id": "amount", "name": {"en": "Amount", "zh": "强度"}, "type": "float", "default": 50, "min": 0, "max": 100, "unit": "%"}]);
    let m = json!({"pounce_plugin": plug::FORMAT, "id": id, "version": "1.0.0", "kind": kind.word(), "name": {"en": name, "zh": name}, "params": params});
    let k = match kind {
        plug::Kind::Effect => "float4 shade(Pixel at, Params p, Picture source) {\n    float4 c = source.sample(at.uv);\n    float3 grey = luma(c.rgb);\n    return float4(mix(c.rgb, grey, p.amount / 100.0), c.a);\n}\n",
        plug::Kind::Transition => "float4 shade(Pixel at, Params p, Picture from, Picture to) {\n    float edge = at.progress * (1.0 + p.amount / 100.0);\n    float k = smoothstep(edge - p.amount / 100.0 - 0.001, edge, at.uv.x);\n    return mix(to.sample(at.uv), from.sample(at.uv), k);\n}\n",
        plug::Kind::Generator => "float4 shade(Pixel at, Params p) {\n    float v = noise2(at.position / at.px / 40.0) * p.amount / 100.0;\n    return float4(float3(v), 1.0);\n}\n",
    };
    (m, k.to_string())
}
