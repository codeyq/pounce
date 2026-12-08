//! A style of the person's own (fx-artistic, the effect `style_transfer`): a Core ML model that makes a picture of a picture (a file .mlmodel, as Create ML makes one of a painting). Pounce has none and
//! downloads none; `nets::install` takes one, as a package or as the bare file.
//!
//! What is read here of the file itself (Core ML specification, Model.proto and FeatureTypes.proto of coremltools, BSD 3-Clause: the numbers of the fields) is what it takes and gives and whose it is;
//! everything else is Core ML's.
use crate::apple::coreml::Model;
use crate::nets::{self, For, Manifest, Needs, Package, Words};
use parking_lot::Mutex;
use pn_base::*;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

/// Sides of the picture that a model takes.
const SIDES: std::ops::RangeInclusive<u64> = 64..=2048;
/// What a file says of itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spec {
    pub input: String,
    pub output: String,
    pub width: u32,
    pub height: u32,
    pub by: String,
    pub licence: String,
}
/// A value of a message: a number, or bytes.
enum V<'a> {
    N(u64),
    B(&'a [u8]),
}
fn varint(b: &mut &[u8]) -> Option<u64> {
    let mut v = 0u64;
    for i in 0..10 {
        let (x, rest) = b.split_first()?;
        *b = rest;
        v |= ((x & 127) as u64) << (7 * i).min(63);
        if x & 128 == 0 {
            return Some(v);
        }
    }
    None
}
/// The fields of a message, in their order (Protocol Buffers, "Encoding"). None: it is none.
fn fields(mut b: &[u8]) -> Option<Vec<(u64, V<'_>)>> {
    let mut out = vec![];
    while !b.is_empty() {
        let k = varint(&mut b)?;
        let v = match k & 7 {
            0 => V::N(varint(&mut b)?),
            2 => {
                let n = usize::try_from(varint(&mut b)?).ok()?;
                let (x, rest) = b.split_at_checked(n)?;
                b = rest;
                V::B(x)
            }
            5 | 1 => {
                let (_, rest) = b.split_at_checked(if k & 7 == 5 { 4 } else { 8 })?;
                b = rest;
                continue;
            }
            _ => return None,
        };
        out.push((k >> 3, v));
    }
    Some(out)
}
fn bytes<'a>(f: &[(u64, V<'a>)], id: u64) -> impl Iterator<Item = &'a [u8]> {
    f.iter().filter_map(move |x| match x { (k, V::B(b)) if *k == id => Some(*b), _ => None }).collect::<Vec<_>>().into_iter()
}
fn number(f: &[(u64, V)], id: u64) -> u64 {
    f.iter().find_map(|x| match x { (k, V::N(n)) if *k == id => Some(*n), _ => None }).unwrap_or(0)
}
fn text(f: &[(u64, V)], id: u64, most: usize) -> String {
    bytes(f, id).next().map_or(String::new(), |b| plain::name(&String::from_utf8_lossy(b), most))
}
/// A picture that a model takes or gives: its name, its size. None: it is none; `Err`: it has to be there and is no picture.
fn picture(b: &[u8]) -> Option<std::result::Result<(String, u64, u64), String>> {
    let f = fields(b)?;
    let name = String::from_utf8(bytes(&f, 1).next()?.to_vec()).ok()?;
    let ty = fields(bytes(&f, 3).next()?)?;
    match bytes(&ty, 4).next().and_then(fields) {
        Some(i) => Some(Ok((name, number(&i, 1), number(&i, 2)))),
        None if number(&ty, 1000) == 1 => None,
        None => Some(Err(name)),
    }
}
impl Spec {
    pub fn read(b: &[u8]) -> Result<Spec> {
        let f = fields(b).filter(|f| (1..1000).contains(&number(f, 1))).context("this is no model of Core ML")?;
        let d = bytes(&f, 2).next().and_then(fields).context("this is no model of Core ML")?;
        let pictures = |id: u64| bytes(&d, id).filter_map(picture).collect::<Vec<_>>();
        let (ins, outs) = (pictures(1), pictures(10));
        if let Some(Err(n)) = ins.iter().find(|x| x.is_err()) {
            bail!("the model wants '{n}' besides a picture: only one that makes a picture of a picture is a style")
        }
        let (Some(Ok(i)), Some(o), 1) = (ins.first(), outs.iter().find_map(|o| o.as_ref().ok()), ins.len()) else { bail!("the model does not make a picture of a picture: it is no style") };
        ensure!(i.1 == o.1 && i.2 == o.2, "the model makes a picture of {} x {} of one of {} x {}: a style keeps the size", o.1, o.2, i.1, i.2);
        ensure!(SIDES.contains(&i.1) && SIDES.contains(&i.2), "the model takes pictures of {} x {}; those of {} to {} pixels a side are taken", i.1, i.2, SIDES.start(), SIDES.end());
        let m = bytes(&d, 100).next().and_then(fields).unwrap_or_default();
        Ok(Spec { input: i.0.clone(), output: o.0.clone(), width: i.1 as u32, height: i.2 as u32, by: text(&m, 3, 200), licence: text(&m, 4, 2000) })
    }
}
/// The ending of a bare file.
pub const FILE: &str = "mlmodel";
/// A bare file as a package, called after the file.
pub fn package(stem: &str, b: Vec<u8>) -> Result<Package> {
    let s = Spec::read(&b)?;
    let id: String = stem.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).take(60).collect();
    let id = format!("style.{}", id.trim_matches('-'));
    ensure!(id.len() > 6, "the file needs a name of letters or digits");
    let licence = if s.licence.is_empty() { "The file names no licence: whoever brought it knows who may use it.".to_string() } else { s.licence.clone() };
    let manifest = Manifest {
        pounce_network: 1,
        id,
        name: Words { en: plain::name(stem, 60), zh: String::new() },
        version: String::new(),
        is_for: For::Style.id().into(),
        by: s.by,
        made_of: String::new(),
        licence: if s.licence.is_empty() { "not named".into() } else { licence.chars().take(60).collect() },
        licence_sha256: nets::sha256(licence.as_bytes()),
        bytes: b.len() as u64,
        sha256: nets::sha256(&b),
        needs: Needs::default(),
        form: Default::default(),
    };
    Ok(Package { manifest, is_for: For::Style, numbers: b, licence })
}
/// A style that is ready.
pub struct Style {
    pub width: u32,
    pub height: u32,
    model: Mutex<Model>,
    /// What it made last, by what it saw.
    made: Mutex<VecDeque<((u64, u64), Arc<Vec<u8>>)>>,
}
/// Pictures that are kept of a style: those around a moment of the film, and of a few clips.
const KEPT: usize = 24;
impl Style {
    fn new(p: &Package) -> Result<Style> {
        let s = Spec::read(&p.numbers)?;
        let home = nets::compiled();
        let sha = p.manifest.sha256.to_lowercase();
        std::fs::create_dir_all(&home)?;
        // (compiled for this system: another one may compile otherwise)
        let to = home.join(format!("{sha}-{}.mlmodelc", sys::about(c"kern.osversion")));
        let file = home.join(format!("{sha}-{}.{FILE}", std::process::id()));
        if !to.exists() {
            write_atomic(&file, &p.numbers)?
        }
        let model = Model::open(&file, &to, &s.input, &s.output, (s.width, s.height));
        let _ = std::fs::remove_file(&file);
        let model = model?;
        Ok(Style { width: s.width, height: s.height, model: Mutex::new(model), made: Mutex::default() })
    }
    /// What it makes of a picture: rows of blue, green, red, alpha.
    pub fn made(&self, bgra: &[u8]) -> Result<Arc<Vec<u8>>> {
        let key = (hash64(bgra, 1), hash64(bgra, 2));
        let found = |m: &VecDeque<((u64, u64), Arc<Vec<u8>>)>| m.iter().find(|x| x.0 == key).map(|x| x.1.clone());
        if let Some(x) = found(&self.made.lock()) {
            return Ok(x);
        }
        let mut model = self.model.lock();
        // (somebody else may have asked for the same one meanwhile)
        if let Some(x) = found(&self.made.lock()) {
            return Ok(x);
        }
        let x = Arc::new(model.predict(bgra)?);
        let mut m = self.made.lock();
        m.push_back((key, x.clone()));
        while m.len() > KEPT {
            m.pop_front();
        }
        Ok(x)
    }
}
type Made = Result<Arc<Style>, String>;
/// By the folder of packages and the SHA-256.
static STYLES: Mutex<Option<HashMap<(std::path::PathBuf, String), Made>>> = Mutex::new(None);
/// The style with these numbers (SHA-256), as it is on this Mac; why not, with what helps. Read once, until packages change (`forget`).
pub fn of(sha256: &str) -> Made {
    let key = (nets::compiled(), sha256.trim().to_lowercase());
    let mut m = STYLES.lock();
    let m = m.get_or_insert_default();
    if let Some(x) = m.get(&key) {
        return x.clone();
    }
    let r = nets::given_for(For::Style, &key.1).and_then(|p| Style::new(&p)).map(Arc::new).map_err(|e| format!("{e:#}"));
    m.insert(key, r.clone());
    r
}
/// Which of them are on this Mac.
static HERE: Mutex<Option<HashMap<(std::path::PathBuf, String), bool>>> = Mutex::new(None);
/// Pictures of this style are others than those of another one, and than those without it (0: it is not on this Mac). Asked for wherever pictures are named: nothing is made
/// ready for it.
pub fn version(sha256: &str) -> u64 {
    let key = (nets::compiled(), sha256.trim().to_lowercase());
    let of = hash64(key.1.as_bytes(), 0x57);
    let here = *HERE.lock().get_or_insert_default().entry(key).or_insert_with_key(|k| nets::given_for(For::Style, &k.1).is_ok());
    if here { of } else { 0 }
}
/// Packages are read again when they are asked for.
pub fn forget() {
    *HERE.lock() = None;
    *STYLES.lock() = None
}
