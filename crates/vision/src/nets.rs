//! The networks that Pounce has (ai-models): those that come with it, and packages that people gave it. Nothing is fetched from anywhere: there is no place that networks
//! are loaded from. A package is one file (a zip archive) that says what it is for, whose it is and what it is made of, with its licence; it is taken only when its
//! numbers are those that it says, and looked at again whenever it is read.
pub use crate::forms::Form;
use crate::unet::{self, Net};
use parking_lot::Mutex;
use pn_base::sys::tls;
use pn_base::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

/// What a network does in Pounce. What it is called, what it sees and what it says are the same for every one of them: one can stand for another.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum For {
    /// Noise of film (`film_noise`).
    FilmNoise,
    /// Softness of a lens, and of what was enlarged (`detail`).
    Detail,
    /// The apparent age of faces (the effect `face_age`). Pounce has none of its own: `forms::Form` says what one is.
    FaceAge,
    /// A voice that speaks text (`audio_process op=tts`). Pounce has none of its own; the system's voices are no packages.
    Speech,
    /// A voice that another one is turned into (`audio_process op=convert`). Pounce has none of its own.
    Voice,
    /// A style of pictures (the effect `style_transfer`): a model of Core ML (`style`). Pounce has none of its own.
    Style,
}
/// Every purpose that a package may be for.
pub const FOR: [For; 6] = [For::FilmNoise, For::Detail, For::FaceAge, For::Speech, For::Voice, For::Style];
/// Those of them that Pounce has a network of its own for, which stands in where the chosen one is not there. Their networks are all alike.
pub const OWN: [For; 2] = [For::FilmNoise, For::Detail];
impl For {
    pub fn id(self) -> &'static str {
        ["film_noise", "detail", "face_age", "speech", "voice", "style"][self as usize]
    }
    /// Pounce has a network of its own for it.
    pub fn has_own(self) -> bool {
        OWN.contains(&self)
    }
    pub fn find(id: &str) -> Option<For> {
        FOR.into_iter().find(|f| f.id() == id)
    }
    fn channels(self) -> (usize, usize) {
        [crate::film_noise::SEEN, crate::detail::SEEN][self as usize]
    }
    fn own(self) -> &'static [u8] {
        [include_bytes!("film_noise.bin") as &[u8], include_bytes!("detail.bin")][self as usize]
    }
    /// Bytes of its numbers (of those that Pounce has one of its own for: the others say it in their form).
    pub fn bytes(self) -> usize {
        let (i, o) = self.channels();
        unet::bytes(i, o)
    }
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Words {
    pub en: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub zh: String,
}
/// What one needs of a Mac.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Needs {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub macos: String,
    #[serde(skip_serializing_if = "is_zero")]
    pub memory_gb: u32,
}
fn is_zero(n: &u32) -> bool {
    *n == 0
}
/// What a package says of itself (`network.json`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    /// Of this list: 1.
    pub pounce_network: u32,
    pub id: String,
    pub name: Words,
    #[serde(default)]
    pub version: String,
    #[serde(rename = "for")]
    pub is_for: String,
    /// Whose it is, and what it has learned from.
    #[serde(default)]
    pub by: String,
    #[serde(default)]
    pub made_of: String,
    pub licence: String,
    pub licence_sha256: String,
    pub bytes: u64,
    pub sha256: String,
    #[serde(default)]
    pub needs: Needs,
    /// How its numbers are laid out, where its purpose allows more than one shape (face_age, speech, voice).
    #[serde(default, skip_serializing_if = "Form::is_empty")]
    pub form: Form,
}
/// A package that was read and is what it says.
#[derive(Clone, Debug, PartialEq)]
pub struct Package {
    pub manifest: Manifest,
    pub is_for: For,
    pub numbers: Vec<u8>,
    /// The text of its licence, letter by letter (its checksum is of that).
    pub licence: String,
}
pub fn sha256(b: &[u8]) -> String {
    tls::sha256(b).iter().map(|b| format!("{b:02x}")).collect()
}
/// What files of packages are called.
pub const ENDING: &str = "pouncenet";
const MOST: usize = 1 << 28;
const AGAIN: &str = "Nothing was installed; get it again from whoever made it";
impl Package {
    pub fn read(b: &[u8]) -> Result<Package> {
        let m: Manifest = serde_json::from_slice(&zip::read(b, "network.json", 1 << 20).context("this is no package of a network: it has no network.json")?).context("network.json of the package cannot be read")?;
        ensure!(m.pounce_network == 1, "the package is written in a form of its own ({}) that this version does not read", m.pounce_network);
        let plain = |s: &str| !s.is_empty() && s.len() <= 80 && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')) && !s.starts_with('.');
        ensure!(plain(&m.id), "'{}' is no id of a package: letters, digits, dots and dashes", m.id.chars().take(80).collect::<String>());
        let is_for = For::find(&m.is_for).with_context(|| format!("the package is for '{}', which nothing in this version of Pounce asks a network for. There are {}", m.is_for, FOR.map(For::id).join(" and ")))?;
        let numbers = zip::read(b, "network.bin", MOST)?;
        let have = sha256(&numbers);
        ensure!(have == m.sha256.to_lowercase() && numbers.len() as u64 == m.bytes, "the package was changed after it was made: its numbers have the SHA-256 {have}, it says {}. {AGAIN}", m.sha256);
        let text = zip::read(b, "LICENSE.txt", 1 << 20).context("the package has no LICENSE.txt: nobody knows who may use it")?;
        ensure!(sha256(&text) == m.licence_sha256.to_lowercase(), "the package was changed after it was made: its licence is not the one that it says. {AGAIN}");
        let licence = String::from_utf8_lossy(&text).into_owned();
        ensure!(!licence.trim().is_empty() && !m.licence.trim().is_empty(), "the licence of the package is empty: nobody knows who may use it");
        if is_for == For::Style {
            // (a model of Core ML, as it came)
            ensure!(m.form.is_empty(), "a style has no form: it is a model of Core ML");
            crate::style::Spec::read(&numbers)?;
            return Ok(Package { manifest: m, is_for, numbers, licence });
        }
        let want = m.form.bytes(is_for).context("the package does not say rightly what it is")?;
        ensure!(numbers.len() == want, "a network for {} of this form has {want} bytes of numbers, this one {}", is_for.id(), numbers.len());
        ensure!(numbers.as_chunks::<2>().0.iter().all(|b| half::f16::from_le_bytes(*b).is_finite()), "the package has numbers that are none");
        Ok(Package { manifest: m, is_for, numbers, licence })
    }
    /// The same as one file.
    pub fn write(&self) -> Result<Vec<u8>> {
        zip::write(&[("network.json".into(), serde_json::to_vec_pretty(&self.manifest)?), ("LICENSE.txt".into(), self.licence.clone().into_bytes()), ("network.bin".into(), self.numbers.clone())])
    }
}
/// Why it does not run on this Mac.
pub fn unfit(n: &Needs) -> Option<String> {
    let parts = |s: &str| s.split('.').map(|p| p.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    let (have, gb) = (sys::about(c"kern.osproductversion"), (sys::physical_memory() >> 30) as u32);
    if !n.macos.is_empty() && parts(&have) < parts(&n.macos) {
        return Some(format!("it needs macOS {}, this Mac has {have}", n.macos));
    }
    (n.memory_gb > gb).then(|| format!("it needs {} GB of memory, this Mac has {gb}", n.memory_gb))
}
fn dir() -> PathBuf {
    support_path().join("Networks")
}
/// One that a person gave, or why it cannot be used.
pub struct Given {
    pub file: PathBuf,
    pub package: Result<Package, String>,
}
/// The packages of this Mac, by name.
pub fn given() -> Vec<Given> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir()).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == ENDING)).collect();
    v.sort();
    v.into_iter().map(|f| Given { package: read_file(&f).map_err(|e| format!("{e:#}")), file: f }).collect()
}
fn read_file(p: &Path) -> Result<Package> {
    read_whole(p).map(|x| x.0)
}
/// The package, and the file as it is.
fn read_whole(p: &Path) -> Result<(Package, Vec<u8>)> {
    let n = std::fs::metadata(p).with_context(|| format!("cannot read {}", p.display()))?;
    ensure!(n.is_file() && n.len() <= MOST as u64, "{} is no package of a network", p.display());
    let b = pn_base::bounded::read(p, MOST as u64).with_context(|| format!("cannot read {}", p.display()))?;
    // (a style as its program saves it)
    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case(crate::style::FILE)) {
        let k = crate::style::package(&p.file_stem().unwrap_or_default().to_string_lossy(), b)?;
        let b = k.write()?;
        return Ok((k, b));
    }
    Ok((Package::read(&b)?, b))
}
/// Where the system's versions of models lie.
pub(crate) fn compiled() -> PathBuf {
    dir().join("Compiled")
}
/// What is in a file.
pub fn look(p: &Path) -> Result<Package> {
    read_file(p)
}
/// A package of the library as it came, for another Mac.
pub fn file_of(id: &str) -> Result<Vec<u8>> {
    read_whole(&dir().join(format!("{id}.{ENDING}"))).map(|x| x.1)
}
/// Another package that has its name in the library.
pub fn other(k: &Package) -> Option<PathBuf> {
    let f = dir().join(format!("{}.{ENDING}", k.manifest.id));
    // (the same one again changes nothing)
    let same = read_file(&f).is_ok_and(|o| o.manifest.sha256.eq_ignore_ascii_case(&k.manifest.sha256));
    (!same && f.exists()).then_some(f)
}
/// Puts a package into the library. It is kept as it came. Another one of its name stays there unless `overwrite` says otherwise, and is kept aside then.
pub fn install(p: &Path, overwrite: bool) -> Result<Package> {
    let (k, file) = read_whole(p)?;
    if let Some(why) = unfit(&k.manifest.needs) {
        bail!("{} does not run here: {why}", k.manifest.name.en)
    }
    ensure!(!OWN.iter().any(|f| own_id(*f) == k.manifest.id), "{} is the name of one that comes with Pounce: the package needs another id", k.manifest.id);
    std::fs::create_dir_all(dir()).with_context(|| format!("cannot make {}", dir().display()))?;
    let to = dir().join(format!("{}.{ENDING}", k.manifest.id));
    let other = other(&k);
    ensure!(overwrite || other.is_none(), "{} is there already, as another one: overwrite=true puts this one in its place, or model(op=remove) takes it away first", k.manifest.id);
    if let Some(f) = &other {
        let was = std::fs::read(f).with_context(|| format!("cannot read {}", f.display()))?;
        write_own(&aside()?.join(format!("{}.{ENDING}", k.manifest.id)), &was, Taken::Number)?;
    }
    if other.is_some() || !to.exists() {
        write_own(&to, &file, Taken::said(overwrite))?;
    }
    forget();
    Ok(k)
}
/// Where packages lie that were taken out.
fn aside() -> Result<PathBuf> {
    let d = dir().join("Removed");
    std::fs::create_dir_all(&d).with_context(|| format!("cannot make {}", d.display()))?;
    Ok(d)
}
/// Takes one out of the library. Its file is kept aside, and can be put in again.
pub fn remove(id: &str) -> Result<PathBuf> {
    ensure!(!OWN.iter().any(|f| own_id(*f) == id), "{id} comes with Pounce and stays");
    let g = given().into_iter().find(|g| g.file.file_stem().is_some_and(|s| s.to_string_lossy() == id)).with_context(|| format!("there is no package {id} on this Mac"))?;
    let aside = aside()?;
    let to = (1..).map(|n| aside.join(if n == 1 { format!("{id}.{ENDING}") } else { format!("{id} {n}.{ENDING}") })).find(|p| !p.exists()).context("no free name")?;
    std::fs::rename(&g.file, &to).with_context(|| format!("cannot move {}", g.file.display()))?;
    forget();
    Ok(to)
}
/// What the network that comes with Pounce is called ("": there is none for it).
pub fn own_id(f: For) -> &'static str {
    ["pounce.film-noise", "pounce.detail", "", "", "", ""][f as usize]
}
/// One that comes with Pounce, as a package: to keep it, or to see what one looks like.
pub fn own(f: For) -> Package {
    let numbers = f.own().to_vec();
    let name = [("Noise of film", "视频降噪"), ("Detail", "细节恢复")][f as usize];
    let licence = OWN_LICENCE.trim().to_string();
    let manifest = Manifest {
        pounce_network: 1,
        id: own_id(f).into(),
        name: Words { en: name.0.into(), zh: name.1.into() },
        version: env!("CARGO_PKG_VERSION").into(),
        is_for: f.id().into(),
        by: "Pounce".into(),
        made_of: "panoramas of polyhaven.com (CC0 1.0) and shapes that Pounce draws".into(),
        licence: "MIT with the Commons Clause".into(),
        licence_sha256: sha256(licence.as_bytes()),
        bytes: numbers.len() as u64,
        sha256: sha256(&numbers),
        needs: Needs::default(),
        form: Form::default(),
    };
    Package { manifest, is_for: f, numbers, licence }
}
/// They are a part of Pounce, and under its licence.
const OWN_LICENCE: &str = include_str!("../../../LICENSE");
/// What else comes with Pounce and stands for itself: name, what it is for, file, SHA-256.
pub struct Fixed {
    pub id: &'static str,
    pub en: &'static str,
    pub zh: &'static str,
    pub bytes: usize,
    pub sha256: &'static str,
}
pub const FIXED: [Fixed; 2] = [
    Fixed { id: "pounce.photo-noise", en: "Noise of photos", zh: "照片降噪", bytes: include_bytes!("clean/net.bin").len(), sha256: "619b1d3c8765051e13662cd46c0086bc1bff1e37f41ec652e16c120b376ca6b1" },
    Fixed { id: "pounce.sky", en: "Where the sky is", zh: "天空识别", bytes: include_bytes!("sky/trees.bin").len(), sha256: "c5fb6932d0418cb05473e2854606aeb7ec85162f5f4da9e389ab9388df64c95d" },
];
type Made = Result<Arc<Net>, String>;
/// By the folder of packages, what it is for and the SHA-256 (none: Pounce's own).
static NETS: Mutex<Option<HashMap<(PathBuf, For, String), Made>>> = Mutex::new(None);
/// Packages are read again when they are asked for.
pub fn forget() {
    *NETS.lock() = None;
    crate::style::forget();
    crate::face_age::forget()
}
/// A network that was asked for.
pub struct Chosen {
    pub net: Arc<Net>,
    /// Pictures that were made with other numbers are others.
    pub version: u64,
    /// Why another one than the one that was chosen stands here.
    pub instead: Option<String>,
}
/// The network with these numbers (SHA-256); Pounce's own where none was chosen, and where the chosen one is not on this Mac. Only of purposes that Pounce has
/// one of its own for (`given_for` for the others).
pub fn get(f: For, sha: Option<&str>) -> Result<Chosen> {
    ensure!(f.has_own(), "Pounce has no network of its own for {}", f.id());
    let here = dir();
    let key = |s: &str| (if s.is_empty() { PathBuf::new() } else { here.clone() }, f, s.to_string());
    let make = |s: &str| -> Made {
        let mut m = NETS.lock();
        let m = m.get_or_insert_default();
        if let Some(x) = m.get(&key(s)) {
            return x.clone();
        }
        let (i, o) = f.channels();
        let r = || -> Result<Arc<Net>> {
            if s.is_empty() {
                return Ok(Arc::new(Net::new(f.own(), i, o)?));
            }
            let p = given().into_iter().filter_map(|g| g.package.ok()).find(|p| p.is_for == f && p.manifest.sha256.eq_ignore_ascii_case(s)).context("it is not on this Mac")?;
            Ok(Arc::new(Net::new(&p.numbers, i, o)?))
        };
        let r = r().map_err(|e| format!("{e:#}"));
        m.insert(key(s), r.clone());
        r
    };
    if let Some(s) = sha.filter(|s| !s.is_empty()) {
        match make(s) {
            Ok(net) => return Ok(Chosen { net, version: hash64(s.as_bytes(), 1), instead: None }),
            Err(e) => {
                let net = make("").map_err(|e| anyhow!("{e}"))?;
                return Ok(Chosen { net, version: version(f), instead: Some(e) });
            }
        }
    }
    Ok(Chosen { net: make("").map_err(|e| anyhow!("{e}"))?, version: version(f), instead: None })
}
/// Of Pounce's own.
pub fn version(f: For) -> u64 {
    static V: OnceLock<[u64; 2]> = OnceLock::new();
    V.get_or_init(|| OWN.map(|f| hash64(f.own(), 1)))[f as usize]
}
/// A package that a person gave for a purpose that Pounce has nothing of its own for: the one with these numbers (SHA-256), or the one of this id; why not, with
/// what helps. It is read again from its file, and has to be what it says.
pub fn given_for(f: For, sha_or_id: &str) -> Result<Package> {
    let all: Vec<Package> = given().into_iter().filter_map(|g| g.package.ok()).filter(|p| p.is_for == f).collect();
    let k = sha_or_id.trim();
    if let Some(p) = all.iter().find(|p| p.manifest.sha256.eq_ignore_ascii_case(k) || p.manifest.id == k) {
        return Ok(p.clone());
    }
    let there: Vec<&str> = all.iter().map(|p| p.manifest.id.as_str()).collect();
    if there.is_empty() {
        bail!("there is no network for {} on this Mac, and Pounce has none of its own and downloads none: model(op=install, path=its package) brings one that somebody gave", f.id())
    }
    bail!("the network {k} for {} is not on this Mac; there are: {}. model(op=install, path=its package) brings it", f.id(), there.join(", "))
}
/// Packages of this Mac for a purpose, by their ids.
pub fn given_ids(f: For) -> Vec<Package> {
    given().into_iter().filter_map(|g| g.package.ok()).filter(|p| p.is_for == f).collect()
}
