//! What a named state holds (`records::Snapshot`): the film as values, or the difference to the state before, and by what it is recognised (`named`).
//!
//! To make it takes as long as a save of the film, and a hand does not wait for that: a film that was named is not changed any more by anybody (an edit makes another one), so it is
//! kept as the object that it is, and made values after the edit, by a thread of its own or by whoever asks for it first. Whatever is written asks: no file of a film, no unsaved work
//! and no step on the disk has a state without what it holds, and one that cannot be made is written nowhere.
use crate::{Project, Snapshot, named};
use parking_lot::Mutex;
use pn_base::*;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;
use std::ops::Deref;
use std::sync::{Arc, OnceLock};

/// By what a state is recognised (`named::hash`).
#[derive(Clone)]
pub struct StateHash(Hash);
#[derive(Clone)]
enum Hash {
    Is(Arc<str>),
    Later(Arc<Later>),
}
/// What it holds.
#[derive(Clone)]
pub enum NamedState {
    Is(Arc<Value>),
    Later(Arc<Later>),
}
/// A film that was named, until it is made values.
pub struct Later {
    film: Mutex<Option<Arc<Project>>>,
    /// Held while it is made. (Not `film`: whoever names the next one looks at that, and does not wait.)
    making: Mutex<()>,
    made: OnceLock<Made>,
}
struct Made {
    hash: Arc<str>,
    value: Arc<Value>,
}
/// The state that `p` is now, behind those that it has.
pub fn later(p: &Project) -> (StateHash, NamedState) {
    let l = Arc::new(Later { film: Mutex::new(Some(Arc::new(p.clone()))), making: Mutex::new(()), made: OnceLock::new() });
    (StateHash(Hash::Later(l.clone())), NamedState::Later(l))
}
impl Later {
    /// One makes it, all others wait for that.
    fn made(&self) -> Result<&Made> {
        if let Some(m) = self.made.get() {
            return Ok(m);
        }
        let _one = self.making.lock();
        if let Some(m) = self.made.get() {
            return Ok(m);
        }
        let p = self.film.lock().clone().context("a named state has no film")?;
        // (by a thread that nothing is set for: who asks may be writing a file, and how that is written, `twin`, `timelines`, `older_numbers`, is not how a state is kept)
        let made = std::thread::scope(|s| sys::spawn_in(s, "pounce.state", sys::Qos::UserInitiated, || make(&p)).join().unwrap_or_else(|e| std::panic::resume_unwind(e)));
        let made = made.inspect_err(|e| logw!("document", "a state that was named cannot be kept: {e:#}"))?;
        let made = self.made.get_or_init(|| made);
        *self.film.lock() = None;
        Ok(made)
    }
    fn is_made(&self) -> bool {
        self.made.get().is_some()
    }
}
fn make(p: &Project) -> Result<Made> {
    let _t = perf::scope("document.state");
    fault::step("state");
    let v = named::kept(p)?;
    let hash: Arc<str> = named::hash(&v).into();
    let state = match p.snapshots.last() {
        None => v,
        // (nobody waits until those that the film brought have been read: where one of them is damaged, this one does not rest on it)
        Some(l) => named::last(&p.snapshots).map_or_else(
            || {
                logw!("document", "the state '{}' cannot be read; the one behind it is kept whole", l.name);
                named::alone(v.clone())
            },
            |before| named::diff(&before, &v),
        ),
    };
    fault::step("state");
    Ok(Made { hash, value: Arc::new(state) })
}
impl NamedState {
    fn value(&self) -> Result<&Arc<Value>> {
        match self {
            NamedState::Is(v) => Ok(v),
            NamedState::Later(l) => Ok(&l.made()?.value),
        }
    }
    /// The same object: nothing is made for it.
    pub fn same(&self, o: &NamedState) -> bool {
        match (self, o) {
            (NamedState::Is(a), NamedState::Is(b)) => Arc::ptr_eq(a, b),
            (NamedState::Later(a), NamedState::Later(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
    /// It is values; else it is made when somebody asks for it.
    pub fn is_made(&self) -> bool {
        !matches!(self, NamedState::Later(l) if !l.is_made())
    }
    /// It is made now, beside the work.
    pub fn make_soon(&self) {
        if let NamedState::Later(l) = self
            && !l.is_made()
        {
            let l = l.clone();
            sys::spawn("pounce.states", sys::Qos::UserInitiated, move || drop(l.made()));
        }
    }
}
impl From<Arc<Value>> for NamedState {
    fn from(value: Arc<Value>) -> NamedState {
        NamedState::Is(value)
    }
}
impl From<Value> for NamedState {
    fn from(v: Value) -> NamedState {
        Arc::new(v).into()
    }
}
impl Default for NamedState {
    fn default() -> NamedState {
        Value::Null.into()
    }
}
/// (One that cannot be made is nothing: it is known by no hash, and what is written says why it is not.)
impl Deref for NamedState {
    type Target = Value;
    fn deref(&self) -> &Value {
        self.value().map_or(&Value::Null, |v| v)
    }
}
impl PartialEq for NamedState {
    fn eq(&self, o: &NamedState) -> bool {
        self.same(o) || **self == **o
    }
}
impl std::fmt::Debug for NamedState {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        (**self).fmt(f)
    }
}
impl Serialize for NamedState {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        self.value().map_err(|e| serde::ser::Error::custom(format!("{e:#}")))?.serialize(s)
    }
}
impl<'de> Deserialize<'de> for NamedState {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<NamedState, D::Error> {
        Value::deserialize(d).map(NamedState::from)
    }
}
impl<T: Into<Arc<str>>> From<T> for StateHash {
    fn from(s: T) -> StateHash {
        StateHash(Hash::Is(s.into()))
    }
}
impl Default for StateHash {
    fn default() -> StateHash {
        "".into()
    }
}
impl Deref for StateHash {
    type Target = str;
    fn deref(&self) -> &str {
        match &self.0 {
            Hash::Is(s) => s,
            Hash::Later(l) => l.made().map_or("", |m| &m.hash),
        }
    }
}
impl PartialEq for StateHash {
    fn eq(&self, o: &StateHash) -> bool {
        matches!((&self.0, &o.0), (Hash::Later(a), Hash::Later(b)) if Arc::ptr_eq(a, b)) || **self == **o
    }
}
impl Eq for StateHash {}
impl PartialOrd for StateHash {
    fn partial_cmp(&self, o: &StateHash) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for StateHash {
    fn cmp(&self, o: &StateHash) -> std::cmp::Ordering {
        (**self).cmp(&**o)
    }
}
impl std::fmt::Debug for StateHash {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        (**self).fmt(f)
    }
}
impl Serialize for StateHash {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        if let Hash::Later(l) = &self.0 {
            l.made().map_err(|e| serde::ser::Error::custom(format!("{e:#}")))?;
        }
        s.serialize_str(self)
    }
}
impl<'de> Deserialize<'de> for StateHash {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<StateHash, D::Error> {
        String::deserialize(d).map(StateHash::from)
    }
}
