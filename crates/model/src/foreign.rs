//! What a newer version wrote into a project file and this one does not know: fields and choices. They never make a file "damaged":
//! they have no effect here, are named in the notes of the opened project, and are written back as they were as long as the object they
//! belong to is there and nobody has chosen something else in their place. Copies of an object do not carry them.
use crate::comp::{Comp, CompNode, Published};
use crate::decode::*;
use crate::model::*;
use crate::records::*;
use crate::story::{Story, Variant};
use crate::transcript::{CaptionWord, Speaker, Transcript};
use crate::watch::{self, Step, Watch, Why};
use pn_base::*;
use serde::Deserialize;
use serde::de::value::{MapAccessDeserializer, StrDeserializer};
use serde::de::{Deserializer, Error as _, IntoDeserializer, MapAccess, Visitor};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Foreign {
    entries: Vec<Entry>,
    /// What to tell the user when the project is opened: what was repaired first, then what has no effect here.
    pub notes: Vec<String>,
    /// Media of which another file lies beside the project, or lay where the project was before.
    pub(crate) beside: BTreeMap<Id, crate::beside::Beside>,
    /// How many of the notes say what was repaired.
    mended: usize,
    /// Names of colour spaces that nothing knows and that came with a file into this project (a bin, a grade).
    pub(crate) came: BTreeSet<String>,
    /// How many of the repairs, the last ones, put right what a version before 8 did to a film of 8 by what it may do there, and are no damage
    /// (`load::BY_OLDER`: a right eye that it removed).
    pub(crate) by_older: usize,
}
impl Foreign {
    /// The notes of what was changed because the file was damaged. With any of them the project is not what its file holds.
    pub fn repairs(&self) -> &[String] {
        &self.notes[..self.mended.min(self.notes.len())]
    }
    /// The repairs of what was damaged: without those of what a version before 8 did to a film of 8 by what it may do there (a right eye that it
    /// removed, which nothing uses there), which a film brings in all the same.
    pub fn damage(&self) -> &[String] {
        let r = self.repairs();
        &r[..r.len() - self.by_older.min(r.len())]
    }
    /// How many things were repaired; the notes name only the first ones of a kind.
    pub fn repaired(&self) -> usize {
        self.repairs().iter().map(|l| crate::load::said(l)).sum()
    }
    /// More that was repaired, after the rest of it.
    pub(crate) fn add_repairs(&mut self, lines: Vec<String>) {
        let at = self.repairs().len();
        self.mended = at + lines.len();
        self.notes.splice(at..at, lines);
    }
    /// What else an item may be, as long as it is the file that was chosen at opening.
    pub fn beside(&self, m: &crate::model::MediaItem) -> Option<&crate::beside::Beside> {
        self.beside.get(&m.id).filter(|b| b.used == m.path)
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.notes.is_empty()
    }
    /// It holds what a newer version wrote.
    pub fn carries(&self) -> bool {
        !self.entries.is_empty()
    }
}
/// One place: from the nearest object with an id (0 = the project).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    owner: Id,
    path: Vec<Step>,
    /// What this version writes there and what the file says; None = nothing.
    here: Option<Value>,
    file: Option<Value>,
}

// ------------------------------------------------------------------ choices
/// Reads a choice. While a project is opened one that does not exist here becomes the default; everywhere else it is an error.
pub(crate) fn read_choice<'de, T: Default, D: Deserializer<'de>>(
    d: D,
    word: impl FnOnce(StrDeserializer<serde::de::value::Error>) -> Result<T, serde::de::value::Error>,
    full: impl FnOnce(&Value) -> serde_json::Result<T>,
) -> Result<T, D::Error> {
    struct Choice<F, G>(F, G);
    impl<'de, T: Default, F, G> Visitor<'de> for Choice<F, G>
    where
        F: FnOnce(StrDeserializer<serde::de::value::Error>) -> Result<T, serde::de::value::Error>,
        G: FnOnce(&Value) -> serde_json::Result<T>,
    {
        type Value = T;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a choice")
        }
        fn visit_str<E: serde::de::Error>(self, s: &str) -> Result<T, E> {
            (self.0)(s.into_deserializer()).or_else(|e| unknown_choice(s, e))
        }
        fn visit_map<A: MapAccess<'de>>(self, a: A) -> Result<T, A::Error> {
            let v = Value::deserialize(MapAccessDeserializer::new(a))?;
            (self.1)(&v).or_else(|e| match name(&v) {
                Some(n) => unknown_choice(n, e),
                None => Err(A::Error::custom(e)),
            })
        }
    }
    d.deserialize_any(Choice(word, full))
}
fn unknown_choice<T: Default, E: serde::de::Error>(name: &str, why: impl std::fmt::Display) -> Result<T, E> {
    if watch::strange(Why::Choice(name.into())) { Ok(T::default()) } else { Err(E::custom(why)) }
}
/// "choice" or {"choice": ...}.
fn name(v: &Value) -> Option<&str> {
    match v {
        Value::String(s) => Some(s),
        Value::Object(o) if o.len() == 1 => o.keys().next().map(String::as_str),
        _ => None,
    }
}
macro_rules! lenient {
    ($($t:ty),*) => { $(
        impl serde::Serialize for $t {
            fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> { <$t>::serialize(self, s) }
        }
        impl<'de> serde::Deserialize<'de> for $t {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
                crate::foreign::read_choice(d, |s| <$t>::deserialize(s), |v| <$t>::deserialize(v))
            }
        }
    )* };
}
pub(crate) use lenient;

// ------------------------------------------------------------------ opening
/// The project in a file that holds nothing this version does not know, read once and directly; None = look closer (`open`).
#[doc(hidden)]
pub fn open_known(text: &str) -> Option<Project> {
    // what has no format is judged there too
    if !text.trim_start().strip_prefix('{')?.trim_start().starts_with("\"format\"") {
        return None;
    }
    let mut d = serde_json::Deserializer::from_str(text);
    let (p, strange) = watch::watching(|| Project::deserialize(Watch::project(&mut d)));
    let mut p = p.ok().filter(|p| !strange && d.end().is_ok() && p.format == "pounce" && p.version <= FORMAT)?;
    let mut notes: Vec<String> = newer(&p).into_iter().chain(unknown_windows(&p)).collect();
    let was = p.minor;
    notes.extend(crate::older::bring_up(&mut p, was));
    p.minor = p.minor.max(FORMAT_MINOR);
    p.foreign = std::sync::Arc::new(Foreign { notes, ..Default::default() });
    Some(p)
}
fn newer(p: &Project) -> Option<String> {
    (p.minor > FORMAT_MINOR)
        .then(|| format!("made by a newer Pounce (format {}.{}, this one writes {FORMAT}.{FORMAT_MINOR})", p.version, p.minor))
}
/// Windows of unknown kinds keep their own JSON.
fn unknown_windows(p: &Project) -> Option<String> {
    let clips = p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips);
    let grades = clips.flat_map(|c| c.grade.iter().chain(&c.versions)).chain(p.sequences.values().filter_map(|s| s.grade.as_ref()));
    let grades = grades.chain(p.groups.iter().flat_map(|g| g.graphs()).chain(p.media.values().flat_map(|m| &m.grades))).chain(p.stills.iter().map(|s| &s.grade));
    let n = grades.flat_map(|g| &g.nodes).flat_map(|n| &n.windows).filter(|w| w.kind == WindowType::Unknown).count();
    (n > 0).then(|| format!("{n} window(s) are of a kind this version does not know: kept in the file, without effect"))
}
/// The project in a file in which something is damaged or unknown.
pub(crate) fn open(file: &Value) -> Result<Project> {
    let Fields { known, empty } = known_fields();
    let mut clean = std::borrow::Cow::Borrowed(file);
    let mut damage = crate::load::Notes::default();
    if has_lost(file) {
        scrub(clean.to_mut(), known, "");
    }
    crate::load::missing(file, &mut clean, &mut damage)?;
    let read = |v: &Value| watch::places(|| Project::deserialize(Watch::project(v)));
    let (p, odd) = read(&clean);
    let place = || watch::failed().map_or(String::new(), |f| crate::load::place_of(file, &f));
    let (mut p, mut odd) = (p.map_err(|e| anyhow!("project file is damaged: {}: {e}", place()))?, odd);
    if let std::borrow::Cow::Owned(clean) = &clean {
        let kept = odd.iter().filter(|o| !matches!(o.1, Why::Order | Why::Missing)).map(|o| crate::load::pointer(&o.0)).collect();
        crate::load::numbers(file, clean, empty, &kept, &mut damage);
    }
    odd.retain(|o| {
        let order = o.1 == Why::Order;
        if order {
            damage.fix("param.keys", || format!("{}: its keyframes were not in order", crate::load::place_of(file, &o.0)));
        }
        !order && o.1 != Why::Missing
    });
    // something with an unknown choice in it must not take part as if it had the default one
    let off: Vec<(Vec<Step>, Value)> = odd.iter().filter(|o| matches!(o.1, Why::Choice(_))).flat_map(|o| silence(&clean, &o.0)).collect();
    if !off.is_empty() {
        let quiet = clean.to_mut();
        for (path, v) in &off {
            if let (Some((Step::Key(k), way)), true) = (path.split_last(), path.len() > 1)
                && let Some(o) = find_mut(quiet, way).and_then(Value::as_object_mut)
            {
                o.insert(k.clone(), v.clone());
            }
        }
        p = read(&clean).0.context("project file is damaged")?;
        let known: std::collections::HashSet<String> = odd.iter().map(|x| format!("{:?}", x.0)).collect();
        odd.extend(off.into_iter().filter(|o| !known.contains(&format!("{:?}", o.0))).map(|o| (o.0, Why::Unread)));
    }
    // what this version writes at the places that it reads
    let here = odd.iter().any(|o| find(file, &o.0).is_none() || o.1 != Why::Unread).then(|| crate::twin::file(|| serde_json::to_value(&p))).transpose()?;
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let (mut entries, mut stabilised): (Vec<Entry>, usize) = (vec![], 0);
    let mut there = std::collections::HashSet::new();
    for (path, why) in odd {
        let e = entry(file, here.as_ref(), &path);
        if !there.insert(format!("{} {:?}", e.owner, e.path)) {
            continue;
        }
        let keys = e.path.iter().filter_map(|s| if let Step::Key(k) = s { Some(k.as_str()) } else { None });
        let field = keys.collect::<Vec<_>>().join(".");
        match &why {
            _ if field == "stabilization" && e.file.as_ref().is_some_and(Value::is_string) => stabilised += 1,
            Why::Choice(n) => *seen.entry(format!("{field} '{}'", crate::load::short(n))).or_default() += 1,
            // turned off because of a choice
            Why::Unread if e.here.is_some() => {}
            _ => *seen.entry(crate::load::short(&field)).or_default() += 1,
        }
        entries.push(e);
    }
    let mut notes = vec![];
    if stabilised > 0 {
        notes.push(format!(
            "{stabilised} clip(s) were stabilised by an earlier version whose result was only in the cache: stabilise them again"
        ));
    }
    notes.extend(newer(&p));
    notes.extend(unknown_windows(&p));
    if !seen.is_empty() {
        let more = seen.len().saturating_sub(8);
        let list: Vec<String> = seen.into_iter().take(8).map(|(l, n)| if n > 1 { format!("{l} ({n} times)") } else { l }).collect();
        notes.push(format!(
            "kept in the file but without effect, because this version does not know it: {}{}",
            list.join(", "),
            if more > 0 { format!(" and {more} more") } else { String::new() }
        ));
    }
    let was = p.minor;
    notes.extend(crate::older::bring_up(&mut p, was));
    p.minor = p.minor.max(FORMAT_MINOR);
    let mut foreign = Foreign { entries, notes, ..Default::default() };
    foreign.add_repairs(damage.lines());
    p.foreign = std::sync::Arc::new(foreign);
    Ok(p)
}
fn id_of(v: &Value) -> Option<Id> {
    v.get("id").and_then(Value::as_u64).filter(|id| *id != 0)
}
fn uid_of(v: &Value) -> Option<&str> {
    v.get("uid").and_then(Value::as_str).filter(|u| !u.is_empty())
}
/// How an element of a list is named: by its word where no other one has it, else by its place.
fn element(list: &[Value], i: usize) -> Step {
    match list.get(i).and_then(uid_of) {
        Some(u) if list.iter().filter(|y| uid_of(y) == Some(u)).count() == 1 => Step::Uid(u.into()),
        _ => Step::At(i),
    }
}
fn step<'v>(v: &'v Value, s: &Step) -> Option<&'v Value> {
    match s {
        Step::Key(k) => v.get(k),
        Step::At(i) => v.get(i),
        Step::Uid(u) => v.as_array()?.iter().find(|x| uid_of(x) == Some(u)),
    }
}
fn find<'v>(v: &'v Value, path: &[Step]) -> Option<&'v Value> {
    path.iter().try_fold(v, step)
}
fn find_mut<'v>(v: &'v mut Value, path: &[Step]) -> Option<&'v mut Value> {
    path.iter().try_fold(v, |v, s| match s {
        Step::Key(k) => v.get_mut(k),
        Step::At(i) => v.get_mut(i),
        Step::Uid(u) => v.as_array_mut()?.iter_mut().find(|x| uid_of(x) == Some(u)),
    })
}
/// The place from the nearest object with an id, with what is there in the file and what this version writes.
fn entry(file: &Value, here: Option<&Value>, path: &[Step]) -> Entry {
    let (mut v, mut owner, mut from, mut named) = (Some(file), 0, 0, vec![]);
    for (i, s) in path.iter().enumerate() {
        if let Some(id) = v.and_then(id_of).filter(|_| !path[..i].iter().any(|s| COPIES.iter().any(|c| *s == Step::Key(c.to_string())))) {
            (owner, from) = (id, i);
        }
        named.push(match (s, v) {
            (Step::At(i), Some(Value::Array(list))) => element(list, *i),
            _ => s.clone(),
        });
        v = v.and_then(|v| step(v, s));
    }
    Entry { owner, path: named.split_off(from), here: here.and_then(|h| find(h, path)).cloned(), file: v.cloned() }
}
/// What turns off the object around an unknown choice, where the default one would do something.
fn silence(v: &Value, path: &[Step]) -> Vec<(Vec<Step>, Value)> {
    let Some((Step::Key(k), way)) = path.split_last() else { return vec![] };
    let Some(o) = find(v, way) else { return vec![] };
    let set = |k: &str, v: Value| (way.iter().cloned().chain([Step::Key(k.into())]).collect(), v);
    match k.as_str() {
        "kind" if o.get("dur").is_some() => vec![set("kind", "adjustment".into()), set("enabled", false.into())],
        "type" if o.get("inputs").is_some() => vec![set("enabled", false.into())],
        "op" if o.get("type").is_some() => vec![set("disabled", true.into())],
        _ => vec![],
    }
}

/// Kept as it is: the interface's own state, the state in a snapshot (its hash is that of what was kept), workflows, what is of other applications.
fn opaque(key: &str) -> bool {
    matches!(key, "ui" | "state" | "recipes" | "others" | "origins")
}
/// Copies of clips as they were (`Variant::made`, `MediaItem::original`): their ids name the clips that they became.
const COPIES: [&str; 2] = ["made", "original"];

// ------------------------------------------------------------------ damage
fn lost(x: &Value) -> bool {
    x.is_null() || x.is_f64() && x.as_f64().is_some_and(|f| f.abs() > 1e38)
}
fn has_lost(v: &Value) -> bool {
    match v {
        Value::Object(o) => o.values().any(|x| lost(x) || has_lost(x)),
        Value::Array(a) => a.iter().any(|x| lost(x) || has_lost(x)),
        _ => false,
    }
}
/// JSON has no NaN: a number that was not finite is saved as null. Drops it (and what f32 cannot hold) where this version would read
/// it, so that the default applies instead of losing the file.
fn scrub(v: &mut Value, known: &BTreeSet<&'static str>, list: &str) {
    match v {
        // kept to the letter
        Value::Object(o) if list == "windows" && o.get("type").is_some_and(|t| WindowType::deserialize(t).is_err()) => {}
        Value::Object(o) => {
            let params = ["params", "video", "audio", "gen_params", "master", "style", "mask_params"].contains(&list);
            let read = |k: &str| params || known.contains(k) || k.parse::<Id>().is_ok();
            o.retain(|k, x| !lost(x) || opaque(k) || !read(k));
            o.iter_mut().filter(|(k, _)| !opaque(k) && read(k)).for_each(|(k, x)| scrub(x, known, k));
        }
        Value::Array(a) => {
            let list = if list == "windows" { list } else { "" };
            a.iter_mut().for_each(|x| if lost(x) { *x = 0.into() } else { scrub(x, known, list) })
        }
        _ => {}
    }
}

// ------------------------------------------------------------------ saving
impl Foreign {
    /// Nothing has to be put back.
    pub(crate) fn plain(&self) -> bool {
        self.entries.is_empty()
    }
}
/// Puts everything foreign back into what is about to be written.
pub(crate) fn restore(v: &mut Value, f: &Foreign) {
    if f.entries.is_empty() {
        return;
    }
    let mut by_owner: HashMap<Id, Vec<&Entry>> = HashMap::new();
    f.entries.iter().for_each(|e| by_owner.entry(e.owner).or_default().push(e));
    fn go(v: &mut Value, owner: Option<Id>, all: &HashMap<Id, Vec<&Entry>>) {
        match v {
            Value::Object(o) => o.iter_mut().filter(|(k, _)| !opaque(k) && !COPIES.contains(&k.as_str())).for_each(|(_, x)| {
                let id = id_of(x);
                go(x, id, all)
            }),
            Value::Array(a) => a.iter_mut().for_each(|x| {
                let id = id_of(x);
                go(x, id, all)
            }),
            _ => {}
        }
        // last: what is put back may hold anything, also this id
        for e in owner.and_then(|o| all.get(&o)).into_iter().flatten() {
            put(v, e);
        }
    }
    go(v, Some(0), &by_owner);
}
fn put(v: &mut Value, e: &Entry) {
    let Some((Step::Key(last), way)) = e.path.split_last() else { return };
    let Some(at) = find_mut(v, way) else { return };
    let Some(o) = at.as_object_mut() else { return };
    if o.get(last) == e.here.as_ref() {
        match &e.file {
            Some(x) => drop(o.insert(last.clone(), x.clone())),
            // the order of the others stays
            None => drop(o.shift_remove(last)),
        }
    }
}

// ------------------------------------------------------------------ field names
/// Every field name of the file format (docs/PROJECT_FORMAT.md lists them all).
pub fn field_names() -> BTreeSet<&'static str> {
    known_fields().known.clone()
}
struct Fields {
    known: BTreeSet<&'static str>,
    /// Those for which null is a value like any other.
    empty: BTreeSet<&'static str>,
}
/// What the fields of this build are, in a word: a file noted so (`older::note_written`) has no field that this build does not know.
pub(crate) fn fields_mark() -> &'static str {
    static MARK: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    MARK.get_or_init(|| {
        let f = known_fields();
        let all: Vec<&str> = f.known.iter().chain([&"|"]).chain(&f.empty).copied().collect();
        format!("{:016x}", pn_base::hash64(all.join(",").as_bytes(), 0))
    })
}
/// Every field name this version has, taken from the types themselves.
fn known_fields() -> &'static Fields {
    static FIELDS: std::sync::OnceLock<Fields> = std::sync::OnceLock::new();
    FIELDS.get_or_init(read_fields)
}
fn read_fields() -> Fields {
    struct Names<'a>(&'a mut Vec<&'static str>);
    impl<'de> Deserializer<'de> for Names<'_> {
        type Error = serde::de::value::Error;
        fn deserialize_any<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Self::Error> {
            Err(Self::Error::custom("names only"))
        }
        fn deserialize_struct<V: Visitor<'de>>(
            self,
            _: &'static str,
            fields: &'static [&'static str],
            _: V,
        ) -> Result<V::Value, Self::Error> {
            self.0.extend(fields);
            Err(Self::Error::custom("names only"))
        }
        serde::forward_to_deserialize_any! {
            bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf option unit unit_struct newtype_struct seq
            tuple tuple_struct map enum identifier ignored_any
        }
    }
    let mut out: Vec<&'static str> = vec![];
    let mut null: BTreeMap<&'static str, bool> = BTreeMap::new();
    macro_rules! of { ($($t:ty),*) => { $(
        let from = out.len();
        let _ = <$t>::deserialize(Names(&mut out));
        for k in &out[from..] {
            let takes = <$t>::deserialize(&serde_json::json!({ *k: null })).is_ok();
            null.entry(*k).and_modify(|n| *n &= takes).or_insert(takes);
        }
    )* } }
    of!(Project, MediaItem, MediaInfo, VideoStream, AudioStream, ColorTags, ColorPipeline, ColorSettings, CameraRule, Bin, Effect, Curves);
    of!(Node, Grade, Still, GradeGroup, Marker, Transition, RemapPoint, Clip, Track, Sequence, RenderJob, PhotoJob, Outline, Stabilize, FrameRate);
    of!(crate::rich::TextRun, Transcript, Speaker, CaptionWord, Comment, Reply, Drawing, Snapshot, Handoff, Folders, Story, Variant);
    of!(crate::Bus, crate::SendTo, crate::Feed, crate::Vca, crate::Cue, crate::Connection);
    of!(Decode, Develop, Take, SyncedSound, Network, crate::Consent, crate::mattes::Attached, crate::around::Stereo, crate::seen::Seen, crate::twin::ClipLights, crate::twin::Shares, crate::looked::Looked, crate::looked::Kind, crate::twin::Light, crate::twin::Pressed, crate::twin::Flow);
    of!(Comp, CompNode, Published, crate::comp::FromTemplate, crate::comp::NodeState, crate::comp::GraphNote, crate::vector::VShape, crate::vector::VState, crate::vector::VPoint);
    let _ = window_fields(Names(&mut out));
    // (read by hand as well, beside the strokes of a window)
    out.push("flows");
    // (of the strokes themselves, whose first fields are older than the lists of names)
    out.extend(["pressed_at", "pressed_with", "meant"]);
    Fields { known: out.into_iter().collect(), empty: null.into_iter().filter(|n| n.1).map(|n| n.0).collect() }
}
