//! What a person keeps about looks and presets: names, strength, order, what is out of the lists, and presets of their own (GT-3 for LUTs and
//! presets). One file beside the LUT library, shared by the application, the CLI and agents; every change is written before it counts.
//! Items are named by keys: "lut:<path>", "lut:builtin:<id>", "fx:<effect>", "afx:", "transition:", "title:", "generator:", "own:<number>".
use parking_lot::RwLock;
use pn_base::*;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

/// Kinds that presets of one's own can have.
pub const KINDS: [&str; 8] = ["fx", "afx", "transition", "title", "generator", "caption", "section", "lens"];
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    /// "" = its own name.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// Strength a LUT is applied with; None = all of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mix: Option<f32>,
    /// Out of the lists; the file stays where it is.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// Place among its neighbours.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<u32>,
}
/// An effect of a stack that is kept as one preset.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Part {
    /// Id of the effect.
    #[serde(rename = "type")]
    pub base: String,
    /// Switched off in the stack.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
    #[serde(skip_serializing_if = "Map::is_empty")]
    pub values: Map<String, Value>,
    /// Outlines in which it works, and how they are placed and tracked.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub masks: Vec<Value>,
    #[serde(skip_serializing_if = "Map::is_empty")]
    pub place: Map<String, Value>,
}
/// A preset of one's own: something that Pounce has, with other values.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Own {
    pub id: u64,
    pub name: String,
    /// One of `KINDS`.
    pub kind: String,
    /// Id of what it is made from.
    pub base: String,
    #[serde(skip_serializing_if = "Map::is_empty")]
    pub values: Map<String, Value>,
    /// Effects: the whole stack it was made of, in its order, when it is more than one value set (several effects, outlines, one that is off). `base` and
    /// `values` are then those of the first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<Part>,
    /// Comes with Pounce, under this id ("film_grain/mono_400"); never in the file.
    #[serde(skip)]
    pub delivered: Option<&'static str>,
}
/// The presets of effects that come with Pounce.
pub fn delivered() -> &'static [Own] {
    static ALL: std::sync::LazyLock<Vec<Own>> = std::sync::LazyLock::new(|| {
        // a choice is called by its name
        let value = |p: &pn_model::schemas::FxPreset, k: &str, v: f32| match pn_model::schemas::video_fx(p.fx()).and_then(|s| s.def(k)).and_then(|d| d.choices.get(v as usize)) {
            Some(name) => serde_json::json!(name),
            None => serde_json::json!(v),
        };
        let one = |p: &'static pn_model::schemas::FxPreset| Own {
            name: p.en.into(),
            kind: "fx".into(),
            base: p.fx().into(),
            values: p.values.iter().map(|(k, v)| (k.to_string(), value(p, k, *v))).collect(),
            delivered: Some(p.id),
            ..Own::default()
        };
        pn_model::schemas::FX_PRESETS.iter().map(one).collect()
    });
    &ALL
}
impl Own {
    /// What it puts on: the effects, in their order.
    pub fn stack(&self) -> Vec<Part> {
        if self.parts.is_empty() { vec![Part { base: self.base.clone(), values: self.values.clone(), ..Part::default() }] } else { self.parts.clone() }
    }
    pub fn key(&self) -> String {
        match self.delivered {
            Some(id) => format!("{}:{id}", self.kind),
            None => format!("own:{}", self.id),
        }
    }
    /// What it is made from, as a key.
    pub fn base_key(&self) -> String {
        format!("{}:{}", self.kind, self.base)
    }
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shelf {
    pub items: BTreeMap<String, Item>,
    pub own: Vec<Own>,
    /// Presets that were removed, until they are put back.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<Own>,
    pub next: u64,
    /// What is put on a cut when nothing else is said: "video" and "audio" → {type, duration, align, values}. Nothing = as delivered.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub transitions: BTreeMap<String, Map<String, Value>>,
    /// What an effect starts with: "fx:gaussian_blur" → the number of a preset of one's own of it. Nothing = as delivered.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub defaults: BTreeMap<String, u64>,
}
impl Shelf {
    /// The preset an effect starts with; None: as delivered. A preset that was removed since is none.
    pub fn default_of(&self, key: &str) -> Option<&Own> {
        let id = self.defaults.get(key)?;
        self.own.iter().find(|o| o.id == *id && o.base_key() == key && o.parts.is_empty())
    }
    pub fn item(&self, key: &str) -> Option<&Item> {
        self.items.get(key)
    }
    pub fn hidden(&self, key: &str) -> bool {
        self.items.get(key).is_some_and(|i| i.hidden)
    }
    /// Name that was given to an item.
    pub fn name(&self, key: &str) -> Option<&str> {
        if let Some(o) = self.own(key).filter(|o| o.delivered.is_none()) {
            return Some(&o.name);
        }
        self.items.get(key).map(|i| i.name.as_str()).filter(|n| !n.is_empty())
    }
    pub fn mix(&self, path: &str) -> f32 {
        self.items.get(&format!("lut:{path}")).and_then(|i| i.mix).unwrap_or(1.0)
    }
    /// Sorts behind everything that was placed.
    pub fn place(&self, key: &str) -> u32 {
        self.items.get(key).and_then(|i| i.place).unwrap_or(u32::MAX)
    }
    /// The preset that a key is of: one's own, or one that comes with Pounce.
    pub fn own(&self, key: &str) -> Option<&Own> {
        match key.strip_prefix("own:") {
            Some(id) => {
                let id: u64 = id.parse().ok()?;
                self.own.iter().find(|o| o.id == id)
            }
            None => delivered().iter().find(|o| key.split_once(':') == Some((o.kind.as_str(), o.delivered.unwrap_or("")))),
        }
    }
    /// The preset of one's own, to change it.
    pub fn own_mut(&mut self, key: &str) -> Result<&mut Own> {
        let id: Option<u64> = key.strip_prefix("own:").and_then(|x| x.parse().ok());
        self.own.iter_mut().find(|o| Some(o.id) == id).with_context(|| format!("there is no preset {key}"))
    }
    /// Adds a preset of one's own; its name is its own.
    pub fn add(&mut self, kind: &str, base: &str, name: &str, values: Map<String, Value>) -> Result<String> {
        ensure!(KINDS.contains(&kind), "a preset is one of {}", KINDS.join(", "));
        ensure!(!name.trim().is_empty(), "a preset needs a name");
        let taken: BTreeSet<&str> = self.own.iter().filter(|o| o.kind == kind).map(|o| o.name.as_str()).collect();
        let mut n = name.trim().to_string();
        let mut k = 2;
        while taken.contains(n.as_str()) {
            n = format!("{} {k}", name.trim());
            k += 1;
        }
        self.next = self.next.max(self.own.iter().chain(&self.removed).map(|o| o.id).max().unwrap_or(0)) + 1;
        let o = Own { id: self.next, name: n, kind: kind.into(), base: base.into(), values, ..Own::default() };
        let key = o.key();
        self.own.push(o);
        Ok(key)
    }
    /// Nothing that is as it came is kept.
    fn tidy(&mut self) {
        self.items.retain(|_, i| *i != Item::default());
    }
}
struct Kept {
    shelf: Arc<Shelf>,
    at: PathBuf,
    stamp: Option<(SystemTime, u64)>,
    seen: Instant,
}
/// By home: what runs in a home of its own has a shelf of its own.
static KEPT: RwLock<BTreeMap<Option<Arc<Path>>, Kept>> = RwLock::new(BTreeMap::new());
static WRITING: parking_lot::Mutex<()> = parking_lot::Mutex::new(());
pub fn file() -> PathBuf {
    support_dir().join("Library.json")
}
fn stamp(p: &std::path::Path) -> Option<(SystemTime, u64)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}
fn read(p: &std::path::Path) -> Result<Shelf> {
    match std::fs::read(p) {
        Ok(b) => serde_json::from_slice(&b).with_context(|| format!("{} cannot be read", p.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Shelf::default()),
        Err(e) => Err(e.into()),
    }
}
/// The shelf as it is; another process may have changed it, which is looked for once a second.
pub fn shelf() -> Arc<Shelf> {
    let home = own_home();
    if let Some(k) = KEPT.read().get(&home) {
        if k.seen.elapsed() < Duration::from_secs(1) {
            return k.shelf.clone();
        }
    }
    let at = file();
    let now = stamp(&at);
    let mut w = KEPT.write();
    if let Some(k) = w.get_mut(&home) {
        if k.at == at && k.stamp == now {
            k.seen = Instant::now();
            return k.shelf.clone();
        }
    }
    let s = read(&at).map(Arc::new).unwrap_or_else(|e| {
        logw!("library", "{e:#}");
        w.get(&home).filter(|k| k.at == at).map(|k| k.shelf.clone()).unwrap_or_default()
    });
    w.insert(home, Kept { shelf: s.clone(), at, stamp: now, seen: Instant::now() });
    s
}
/// Changes the shelf: all or nothing, on disk before it counts. A file that cannot be read is not written over.
pub fn edit<T>(f: impl FnOnce(&mut Shelf) -> Result<T>) -> Result<T> {
    let _one = WRITING.lock();
    let at = file();
    // another process has its turn in between, not at the same time
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(at.with_extension("lock"))?;
    lock.lock()?;
    let mut s = read(&at)?;
    let out = f(&mut s)?;
    s.tidy();
    write_atomic(&at, &serde_json::to_vec_pretty(&s)?)?;
    KEPT.write().insert(own_home(), Kept { shelf: Arc::new(s), stamp: stamp(&at), at, seen: Instant::now() });
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    /// What one test keeps is never seen by another that runs at the same time (a row of a list stood 40 points lower for it).
    #[test]
    fn homes_have_shelves_of_their_own() {
        let mut n = vec![];
        for i in 0..4 {
            n.push(std::thread::spawn(move || {
                let _home = Home::new();
                for k in 0..20 {
                    edit(|s| s.add("fx", "gaussian_blur", &format!("{i} {k}"), Map::new())).unwrap();
                    let s = shelf();
                    assert!(s.own.len() == k + 1 && s.own.iter().all(|o| o.name.starts_with(&i.to_string())), "{i}: {:?}", s.own);
                }
            }));
        }
        n.into_iter().for_each(|t| t.join().unwrap());
    }
    #[test]
    fn presets_of_ones_own() {
        let mut s = Shelf::default();
        let a = s.add("fx", "gaussian_blur", "Dream", Map::new()).unwrap();
        let b = s.add("fx", "gaussian_blur", "Dream", Map::new()).unwrap();
        assert_ne!(a, b);
        assert_eq!((s.name(&a), s.name(&b)), (Some("Dream"), Some("Dream 2")));
        assert_eq!(s.own(&b).unwrap().base_key(), "fx:gaussian_blur");
        assert!(s.add("fx", "x", " ", Map::new()).is_err() && s.add("clip", "x", "n", Map::new()).is_err());
        // a number is never given twice, not even of one that was removed
        let gone = s.own.pop().unwrap();
        s.removed.push(gone);
        let c = s.add("fx", "gaussian_blur", "New", Map::new()).unwrap();
        assert_ne!(b, c);
        s.items.insert("fx:x".into(), Item::default());
        s.items.insert("lut:/a.cube".into(), Item { mix: Some(0.5), place: Some(3), ..Default::default() });
        s.tidy();
        assert_eq!(s.items.len(), 1);
        assert_eq!((s.mix("/a.cube"), s.mix("/b.cube"), s.place("lut:/a.cube"), s.place("lut:/b.cube")), (0.5, 1.0, 3, u32::MAX));
        let t: Shelf = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
        assert_eq!(s, t);
    }
}
