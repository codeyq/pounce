//! A deserializer that notices what its reader leaves out: fields nobody reads, numbers that are none. Reading is as fast as without it,
//! and nothing has to be read twice to know that nothing was lost.
use serde::de::{DeserializeSeed, Deserializer, EnumAccess, Error, MapAccess, SeqAccess, Unexpected, Visitor};
use std::cell::RefCell;
use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Key(String),
    At(usize),
    /// The element of a list with this word for an identity (`foreign::element`).
    Uid(String),
}
/// Why a place does not survive being written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Why {
    /// A field nobody reads.
    Unread,
    /// A choice that does not exist.
    Choice(String),
    /// A value in a form that is not understood.
    Form,
    /// Keyframes that are not in order: they are sorted.
    Order,
    /// An object without something that is always written.
    Missing,
}
#[derive(Default)]
struct Log {
    strange: bool,
    /// Kept only when the places are wanted.
    places: Option<Vec<(Vec<Step>, Why)>>,
    path: Vec<Step>,
}
thread_local! { static FAILED: RefCell<Option<Vec<Step>>> = const { RefCell::new(None) }; }
/// Where the last reading with places ended, if it did.
pub(crate) fn failed() -> Option<Vec<Step>> {
    FAILED.with(|f| f.borrow_mut().take())
}
thread_local! { static LOG: RefCell<Option<Log>> = const { RefCell::new(None) }; }
fn log<R>(f: impl FnOnce(&mut Log) -> R) -> Option<R> {
    LOG.with(|l| l.borrow_mut().as_mut().map(f))
}
/// Says that what is being read does not survive being written. False when nobody watches.
pub(crate) fn strange(why: Why) -> bool {
    log(|l| {
        l.strange = true;
        if let Some(p) = &mut l.places {
            p.push((l.path.clone(), why))
        }
    })
    .is_some()
}
/// The same for a key of the object that is being read.
pub(crate) fn strange_at(key: &str, why: Why) {
    log(|l| l.path.push(Step::Key(key.into())));
    strange(why);
    log(|l| l.path.pop());
}
fn scope<R>(new: Log, f: impl FnOnce() -> R) -> (R, Log) {
    struct Restore(Option<Log>);
    impl Drop for Restore {
        fn drop(&mut self) {
            LOG.with(|l| *l.borrow_mut() = self.0.take());
        }
    }
    let _outer = Restore(LOG.with(|l| l.borrow_mut().replace(new)));
    let r = f();
    (r, LOG.with(|l| l.borrow_mut().take()).unwrap_or_default())
}
/// Runs `f`; true when something strange was read.
pub(crate) fn watching<R>(f: impl FnOnce() -> R) -> (R, bool) {
    let (r, l) = scope(Log::default(), f);
    (r, l.strange)
}
/// Runs `f`; the places where something strange was read.
pub(crate) fn places<R>(f: impl FnOnce() -> R) -> (R, Vec<(Vec<Step>, Why)>) {
    failed();
    let (r, l) = scope(Log { places: Some(vec![]), ..Default::default() }, f);
    (r, l.places.unwrap_or_default())
}
/// Places are wanted by whoever reads now. (Asked once, and handed on: a file has a hundred thousand values.)
fn wanted() -> bool {
    log(|l| l.places.is_some()) == Some(true)
}
/// Reads something inside, with its place known when places are wanted.
fn inside<T, E>(places: bool, step: impl FnOnce() -> Step, f: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
    if !places {
        return f();
    }
    log(|l| l.path.push(step()));
    let r = f();
    if r.is_err() {
        log(|l| FAILED.with(|f| _ = f.borrow_mut().get_or_insert_with(|| l.path.clone())));
    }
    log(|l| l.path.pop());
    r
}
/// JSON has no infinity: what f32 cannot hold was none.
pub(crate) fn number(x: f64) -> f64 {
    if x.abs() > 1e38 {
        strange(Why::Form);
    }
    x
}

thread_local! { static NOTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// The file that was read last on this thread says where its files lay (`aside`: "places").
pub(crate) fn noted() -> bool {
    NOTED.get()
}
pub(crate) fn forget_noted() {
    NOTED.set(false)
}
/// Not content, read separately: where files lie next to this one, and what a recovery copy says about itself.
fn aside(project: bool, key: &str) -> bool {
    key == "rel" || project && (key == "places" || key == "journal")
}
pub(crate) struct Watch<D> {
    d: D,
    /// The value of something that is read separately (`aside`).
    aside: bool,
    /// The whole file.
    project: bool,
    /// Places are wanted (`wanted`).
    places: bool,
}
impl<D> Watch<D> {
    pub(crate) fn new(d: D) -> Watch<D> {
        Watch { d, aside: false, project: false, places: wanted() }
    }
    pub(crate) fn project(d: D) -> Watch<D> {
        Watch { d, aside: false, project: true, places: wanted() }
    }
}
macro_rules! plain { ($($f:ident)*) => { $( fn $f<V: Visitor<'de>>(self, v: V) -> Result<V::Value, D::Error> { self.d.$f(v) } )* } }
macro_rules! inner { ($($f:ident)*) => { $( fn $f<V: Visitor<'de>>(self, v: V) -> Result<V::Value, D::Error> { self.d.$f(Inner(v, What::Other, &[], self.places)) } )* } }
impl<'de, D: Deserializer<'de>> Deserializer<'de> for Watch<D> {
    type Error = D::Error;
    plain!(deserialize_bool deserialize_i8 deserialize_i16 deserialize_i32 deserialize_i64 deserialize_i128 deserialize_u8 deserialize_u16
        deserialize_u32 deserialize_u64 deserialize_u128 deserialize_char deserialize_str deserialize_string deserialize_bytes
        deserialize_byte_buf deserialize_unit deserialize_identifier);
    inner!(deserialize_any deserialize_option deserialize_seq);
    fn deserialize_map<V: Visitor<'de>>(self, v: V) -> Result<V::Value, D::Error> {
        self.d.deserialize_map(Inner(v, What::Map, &[], self.places))
    }
    fn deserialize_f32<V: Visitor<'de>>(self, v: V) -> Result<V::Value, D::Error> {
        self.d.deserialize_f32(Number(v))
    }
    fn deserialize_f64<V: Visitor<'de>>(self, v: V) -> Result<V::Value, D::Error> {
        self.d.deserialize_f64(Number(v))
    }
    fn deserialize_ignored_any<V: Visitor<'de>>(self, v: V) -> Result<V::Value, D::Error> {
        if !self.aside {
            strange(Why::Unread);
        }
        self.d.deserialize_ignored_any(v)
    }
    fn deserialize_unit_struct<V: Visitor<'de>>(self, n: &'static str, v: V) -> Result<V::Value, D::Error> {
        self.d.deserialize_unit_struct(n, v)
    }
    fn deserialize_newtype_struct<V: Visitor<'de>>(self, n: &'static str, v: V) -> Result<V::Value, D::Error> {
        self.d.deserialize_newtype_struct(n, Inner(v, What::Other, &[], self.places))
    }
    fn deserialize_tuple<V: Visitor<'de>>(self, n: usize, v: V) -> Result<V::Value, D::Error> {
        self.d.deserialize_tuple(n, Inner(v, What::Other, &[], self.places))
    }
    fn deserialize_tuple_struct<V: Visitor<'de>>(self, n: &'static str, k: usize, v: V) -> Result<V::Value, D::Error> {
        self.d.deserialize_tuple_struct(n, k, Inner(v, What::Other, &[], self.places))
    }
    fn deserialize_struct<V: Visitor<'de>>(self, n: &'static str, f: &'static [&'static str], v: V) -> Result<V::Value, D::Error> {
        self.d.deserialize_struct(n, f, Inner(v, if self.project { What::Project } else { What::Object }, always(n), self.places))
    }
    fn deserialize_enum<V: Visitor<'de>>(self, n: &'static str, f: &'static [&'static str], v: V) -> Result<V::Value, D::Error> {
        self.d.deserialize_enum(n, f, v)
    }
    fn is_human_readable(&self) -> bool {
        self.d.is_human_readable()
    }
}
#[derive(Copy, Clone, PartialEq)]
enum What {
    Other,
    /// What has fields, which a list is not (serde would count its elements as the fields).
    Object,
    /// The project itself: some of its fields are read aside.
    Project,
    /// What is filed by a key: of two with the same one the first would be lost.
    Map,
}
/// What every file says of an object, in the order in which it is written: where it is not there something was lost.
pub(crate) fn always(object: &str) -> &'static [&'static str] {
    match object {
        "Project" => &["name", "next_id", "color", "media", "sequences", "active_sequence"],
        "MediaItem" => &["id", "name", "path", "info"],
        "Sequence" => &["id", "name", "rate", "width", "height", "sample_rate", "video", "audio"],
        "Track" => &["id", "kind", "name", "clips"],
        "Clip" => &["id", "kind", "name", "start", "dur"],
        "Grade" => &["nodes", "output"],
        "Node" => &["id", "type", "inputs"],
        _ => &[],
    }
}
/// Passes the watch on to what is inside.
struct Inner<V>(V, What, &'static [&'static str], bool);
macro_rules! visit { ($($f:ident $t:ty),*) => { $( fn $f<E: Error>(self, x: $t) -> Result<V::Value, E> { self.0.$f(x) } )* } }
impl<'de, V: Visitor<'de>> Visitor<'de> for Inner<V> {
    type Value = V::Value;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.0.expecting(f)
    }
    visit!(visit_bool bool, visit_i64 i64, visit_u64 u64, visit_f64 f64, visit_str &str, visit_borrowed_str &'de str, visit_string String,
        visit_bytes &[u8]);
    fn visit_none<E: Error>(self) -> Result<V::Value, E> {
        self.0.visit_none()
    }
    fn visit_unit<E: Error>(self) -> Result<V::Value, E> {
        self.0.visit_unit()
    }
    fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<V::Value, D::Error> {
        self.0.visit_some(Watch { d, aside: false, project: false, places: self.3 })
    }
    fn visit_newtype_struct<D: Deserializer<'de>>(self, d: D) -> Result<V::Value, D::Error> {
        self.0.visit_newtype_struct(Watch { d, aside: false, project: false, places: self.3 })
    }
    fn visit_seq<A: SeqAccess<'de>>(self, a: A) -> Result<V::Value, A::Error> {
        if matches!(self.1, What::Object | What::Project) {
            return Err(A::Error::invalid_type(Unexpected::Seq, &self));
        }
        self.0.visit_seq(Seq(a, 0, self.3))
    }
    fn visit_map<A: MapAccess<'de>>(self, a: A) -> Result<V::Value, A::Error> {
        let keys = (self.1 == What::Map).then(Default::default);
        self.0.visit_map(Map { a, key: String::new(), aside: false, project: self.1 == What::Project, keys, need: self.2, got: 0, places: self.3 })
    }
    fn visit_enum<A: EnumAccess<'de>>(self, a: A) -> Result<V::Value, A::Error> {
        self.0.visit_enum(a)
    }
}
struct Number<V>(V);
impl<'de, V: Visitor<'de>> Visitor<'de> for Number<V> {
    type Value = V::Value;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.0.expecting(f)
    }
    visit!(visit_i64 i64, visit_u64 u64);
    fn visit_f64<E: Error>(self, x: f64) -> Result<V::Value, E> {
        self.0.visit_f64(number(x))
    }
}
struct Seq<A>(A, usize, bool);
impl<'de, A: SeqAccess<'de>> SeqAccess<'de> for Seq<A> {
    type Error = A::Error;
    fn next_element_seed<S: DeserializeSeed<'de>>(&mut self, s: S) -> Result<Option<S::Value>, A::Error> {
        let i = self.1;
        self.1 += 1;
        let places = self.2;
        inside(places, || Step::At(i), || self.0.next_element_seed(Seed { s, aside: false, places }))
    }
    fn size_hint(&self) -> Option<usize> {
        self.0.size_hint()
    }
}
struct Map<A> {
    a: A,
    /// The key of the value that comes next, when places are wanted.
    key: String,
    aside: bool,
    project: bool,
    /// All of them so far.
    keys: Option<std::collections::HashSet<String>>,
    /// What has to be there, and how many of it were, in this order.
    need: &'static [&'static str],
    got: usize,
    places: bool,
}
impl<'de, A: MapAccess<'de>> MapAccess<'de> for Map<A> {
    type Error = A::Error;
    fn next_key_seed<S: DeserializeSeed<'de>>(&mut self, s: S) -> Result<Option<S::Value>, A::Error> {
        self.aside = false;
        let key = self.keys.is_some() || self.places;
        let next = self.need.get(self.got).copied().unwrap_or("");
        let mut hit = false;
        let seen = Seen { project: self.project, aside: &mut self.aside, key: key.then_some(&mut self.key), next, hit: &mut hit };
        let k = self.a.next_key_seed(Key { s, seen })?;
        self.got += hit as usize;
        if k.is_none() && self.got < self.need.len() {
            strange(Why::Missing);
        }
        Ok(k)
    }
    fn next_value_seed<S: DeserializeSeed<'de>>(&mut self, s: S) -> Result<S::Value, A::Error> {
        if self.keys.as_mut().is_some_and(|k| !k.insert(self.key.clone())) {
            strange(Why::Form);
        }
        let (a, key, aside, places) = (&mut self.a, &mut self.key, self.aside, self.places);
        inside(places, || Step::Key(std::mem::take(key)), || a.next_value_seed(Seed { s, aside, places }))
    }
    fn size_hint(&self) -> Option<usize> {
        self.a.size_hint()
    }
}
struct Seed<S> {
    s: S,
    aside: bool,
    places: bool,
}
impl<'de, S: DeserializeSeed<'de>> DeserializeSeed<'de> for Seed<S> {
    type Value = S::Value;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<S::Value, D::Error> {
        self.s.deserialize(Watch { d, aside: self.aside, project: false, places: self.places })
    }
}
/// What is kept of a key on the way.
struct Seen<'a> {
    project: bool,
    aside: &'a mut bool,
    key: Option<&'a mut String>,
    /// What comes next of what has to be there, and whether this is it.
    next: &'static str,
    hit: &'a mut bool,
}
impl Seen<'_> {
    fn see(self, x: &str) {
        *self.aside = aside(self.project, x);
        if self.project && x == "places" {
            NOTED.set(true)
        }
        *self.hit = x == self.next;
        if let Some(k) = self.key {
            k.clear();
            k.push_str(x);
        }
    }
}
struct Key<'a, S> {
    s: S,
    seen: Seen<'a>,
}
impl<'de, S: DeserializeSeed<'de>> DeserializeSeed<'de> for Key<'_, S> {
    type Value = S::Value;
    fn deserialize<D: Deserializer<'de>>(self, d: D) -> Result<S::Value, D::Error> {
        self.s.deserialize(KeyOf { d, seen: self.seen })
    }
}
struct KeyOf<'a, D> {
    d: D,
    seen: Seen<'a>,
}
macro_rules! named { ($($f:ident)*) => { $( fn $f<V: Visitor<'de>>(self, v: V) -> Result<V::Value, D::Error> { self.d.$f(Name { v, seen: self.seen }) } )* } }
impl<'de, D: Deserializer<'de>> Deserializer<'de> for KeyOf<'_, D> {
    type Error = D::Error;
    named!(deserialize_any deserialize_identifier deserialize_str deserialize_string deserialize_u64);
    plain!(deserialize_bool deserialize_i8 deserialize_i16 deserialize_i32 deserialize_i64 deserialize_i128 deserialize_u8 deserialize_u16
        deserialize_u32 deserialize_u128 deserialize_f32 deserialize_f64 deserialize_char deserialize_bytes deserialize_byte_buf
        deserialize_option deserialize_unit deserialize_seq deserialize_map deserialize_ignored_any);
    fn deserialize_unit_struct<V: Visitor<'de>>(self, n: &'static str, v: V) -> Result<V::Value, D::Error> {
        self.d.deserialize_unit_struct(n, v)
    }
    fn deserialize_newtype_struct<V: Visitor<'de>>(self, n: &'static str, v: V) -> Result<V::Value, D::Error> {
        self.d.deserialize_newtype_struct(n, v)
    }
    fn deserialize_tuple<V: Visitor<'de>>(self, n: usize, v: V) -> Result<V::Value, D::Error> {
        self.d.deserialize_tuple(n, v)
    }
    fn deserialize_tuple_struct<V: Visitor<'de>>(self, n: &'static str, k: usize, v: V) -> Result<V::Value, D::Error> {
        self.d.deserialize_tuple_struct(n, k, v)
    }
    fn deserialize_struct<V: Visitor<'de>>(self, n: &'static str, f: &'static [&'static str], v: V) -> Result<V::Value, D::Error> {
        self.d.deserialize_struct(n, f, v)
    }
    fn deserialize_enum<V: Visitor<'de>>(self, n: &'static str, f: &'static [&'static str], v: V) -> Result<V::Value, D::Error> {
        self.d.deserialize_enum(n, f, v)
    }
}
struct Name<'a, V> {
    v: V,
    seen: Seen<'a>,
}
impl<'de, V: Visitor<'de>> Visitor<'de> for Name<'_, V> {
    type Value = V::Value;
    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        self.v.expecting(f)
    }
    fn visit_u64<E: Error>(self, x: u64) -> Result<V::Value, E> {
        self.seen.see(&x.to_string());
        self.v.visit_u64(x)
    }
    fn visit_str<E: Error>(self, x: &str) -> Result<V::Value, E> {
        self.seen.see(x);
        self.v.visit_str(x)
    }
    fn visit_borrowed_str<E: Error>(self, x: &'de str) -> Result<V::Value, E> {
        self.seen.see(x);
        self.v.visit_borrowed_str(x)
    }
    fn visit_string<E: Error>(self, x: String) -> Result<V::Value, E> {
        self.seen.see(&x);
        self.v.visit_string(x)
    }
}
