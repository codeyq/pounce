//! What is checked when a project file is opened (docs/PROJECT_FORMAT.md, "Damage"). One pass over everything that was read: what can be
//! put right is put right and said, object by object; what could only be guessed is refused with the object and the reason. Nothing is
//! changed silently, no clip is dropped, and the cost grows with the file and nothing else.
use crate::edit::{Src, max_inputs, settle_sequence, standard_rate, timeline_rate, trim_head};
use crate::limits::{self, NAME, TEXT};
use crate::model::*;
use crate::schemas;
use crate::validate::{
    MAX_ID, MAX_T, comments_sound, highest_id, limit_sound, mend_comments, mend_take, mend_transcripts, take_sound, transcript_errors, validate,
};
use crate::watch::Step;
use pn_base::*;
use serde_json::Value;
use std::cell::Cell;
use crate::ids::{HashMap, HashSet};
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};
use std::sync::Arc;

mod judge;
pub use judge::{beyond, looked};

/// What happens to a file that breaks a rule.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Repaired,
    Refused,
    /// Left in the file as it is, and said at every opening.
    Kept,
}
use Outcome::*;
/// Every rule: its name, what happens, and what holds afterwards.
pub const RULES: &[(&str, Outcome, &str)] = &[
    ("file.size", Refused, "at most 512 MB, 4 million objects and 40 million values"),
    ("file.field", Refused, "every field holds its kind of value"),
    ("file.twice", Repaired, "a key stands once in an object; of several the last one counts"),
    ("file.missing", Repaired, "what is always written is there; what is not has its default"),
    ("file.lost", Refused, "the timelines are there, and the frame rate of each"),
    ("file.number", Repaired, "a number is a number; one that is none has its default"),
    ("id.room", Refused, "ids are far below 2^53, so that there is room for new ones"),
    ("id", Repaired, "every object has an id of its own; the first one keeps it"),
    ("id.next", Repaired, "the counter of ids is above every id"),
    ("text", Repaired, "names and paths have at most 4,096 bytes, texts 1 MB"),
    ("project.uuid", Repaired, "the identity is letters, digits and dashes"),
    ("project.defaults", Repaired, "new timelines have a frame rate, size, pixels, sample rate and scaling that a timeline can have"),
    ("project.color", Repaired, "display peak and reference white are 1 to 10,000 nits, mixes 0 to 1"),
    ("color.own", Repaired, "a project carries each colour space of one's own once, with its definition"),
    ("color.id", Kept, "colour spaces and display transforms are known; one that is not stays, named, with a stand-in that is named too"),
    ("project.fields", Repaired, "fields of one's own have names, each its own"),
    ("project.active", Repaired, "one of the timelines is the open one"),
    ("bin.place", Repaired, "bins lie in each other without circles; what is in a bin that is not there lies outside"),
    ("media.key", Repaired, "media is filed under its own id"),
    ("media.info", Repaired, "sizes, rates, lengths and counts of streams are possible"),
    ("media.values", Repaired, "rating, exposure, order and turns are possible"),
    ("media.marks", Repaired, "in lies before out"),
    ("media.limit", Repaired, "a subclip has a range that is not empty"),
    ("media.transcript", Repaired, "words of a transcript have text and length and follow each other; one per stream and language"),
    ("media.measured", Repaired, "beats follow each other; levels of one stream are there once"),
    ("media.seen", Repaired, "what is seen in pictures has a text, a time and a place in them; at most 20,000 of a kind"),
    ("media.eye", Repaired, "the right eye of a recording of both eyes is a recording of the project"),
    ("project.writing", Repaired, "words and fonts that a project knows stand there once"),
    ("project.scores", Repaired, "notes and controllers are possible ones, in order"),
    ("groups.count", Refused, "at most 2,000 grade groups"),
    ("timeline.rate", Repaired, "a rate close to one that a timeline can have becomes that one"),
    ("timeline.rate.unknown", Refused, "the frame rate is one that a timeline can have"),
    ("timeline.size", Repaired, "sides are 16 to 16,384 and even"),
    ("timeline.sample_rate", Repaired, "8,000 to 768,000 Hz"),
    ("timeline.pixels", Repaired, "a pixel is 0.25 to 4 times as wide as high, and the stored columns are as wide as the frame is seen"),
    ("timeline.settings", Repaired, "scaling is one there is, display peak 1 to 10,000 nits, loudness −60 to 0 LUFS, true peak −24 to 0 dBTP"),
    ("timeline.start", Repaired, "the first timecode is a possible time"),
    ("timeline.marks", Repaired, "in lies before out"),
    ("timeline.lost", Repaired, "what clips are linked to is in the file"),
    ("timeline.markers", Repaired, "markers are in order and at possible times"),
    ("timeline.comments", Repaired, "comments are at possible times and their drawings can be drawn"),
    ("timeline.guides", Repaired, "guides lie in the frame or near it"),
    ("trims", Repaired, "a clip and a timeline have one trim for a target, and nothing of it moves"),
    ("timeline.mixer", Repaired, "tracks and buses go to buses and groups that are there, and no bus feeds itself"),
    ("track.count", Refused, "at most 1,000 tracks of a kind"),
    ("track.kind", Repaired, "a track is of the kind of its list"),
    ("track.height", Repaired, "0 to 10,000"),
    ("clip.order", Repaired, "clips of a track are in order"),
    ("clip.place", Repaired, "clips lie between 0 and 1,000 hours"),
    ("clip.place.full", Refused, "what has no place fits behind the rest"),
    ("clip.length", Repaired, "clips last from one frame to 1,000 hours"),
    ("clip.grid", Repaired, "pictures and subtitles begin and end with a frame; sound may lie between two"),
    ("clip.overlap", Repaired, "clips of a track do not overlap"),
    ("clip.overlap.many", Refused, "at most 1,000 clips lie over each other"),
    ("clip.speed", Repaired, "0.01 to 100"),
    ("clip.source", Repaired, "the source begins at a possible time"),
    ("clip.ramp", Repaired, "points of a speed ramp are in order and at possible times"),
    ("clip.fades", Repaired, "fades fit into their clip"),
    ("clip.transition", Repaired, "transitions fit between their clips"),
    ("clip.markers", Repaired, "markers are at possible times"),
    ("marker.shapes", Repaired, "what is drawn on a marker can be drawn"),
    ("clip.chapters", Repaired, "chapters are markers of timelines"),
    ("clip.cues", Repaired, "cues of ADR are markers of timelines"),
    ("clip.media", Repaired, "the media of a clip is in the project"),
    ("clip.timeline", Repaired, "the timeline of a compound or multicam clip is in the project"),
    ("clip.loop", Repaired, "no timeline contains itself"),
    ("clip.deep", Refused, "timelines lie in each other at most 64 deep"),
    ("clip.take", Repaired, "the take that is shown is one of the clip's, and takes begin and run at possible values"),
    ("clip.runs", Repaired, "looks of characters have possible values, at most 1,000"),
    ("clip.comp", Repaired, "the composition of a clip or an effect is in the project"),
    ("clip.angle", Repaired, "the angle of a multicam clip is one of its timeline"),
    ("clip.group", Repaired, "the grade group of a clip is in the project"),
    ("clip.link", Repaired, "linked clips have a partner on the same timeline"),
    ("clip.stabilise", Repaired, "settings of a stabilisation are possible"),
    ("grade.wires", Repaired, "nodes are connected to nodes that are there, with as many inputs as they take"),
    ("grade.circle", Repaired, "nodes do not read themselves"),
    ("grade.compound", Repaired, "nodes stand inside compound nodes, wires stay in their graph, layers are compound nodes of the first graph"),
    ("grade.values", Repaired, "places, mixes, curves and outlines are possible; curves are in order"),
    ("comp", Repaired, "compositions are filed under their own id; their nodes, wires and published parameters are possible"),
    ("param.form", Repaired, "a parameter holds its kind of value"),
    ("param.value", Repaired, "values are inside their limits"),
    ("param.keys", Repaired, "keyframes are in order and at possible times"),
    ("param.links", Repaired, "linked parameters do not follow themselves"),
];

// ------------------------------------------------------------------ limits
pub(crate) const MAX_FILE: usize = 512 << 20;
const MAX_OBJECTS: usize = 4_000_000;
const MAX_VALUES: usize = 40_000_000;
const MAX_GROUPS: usize = limits::GROUPS;
pub(crate) const MAX_TRACKS: usize = limits::TRACKS;
const MAX_DEPTH: usize = 64;
/// 1000 hours, as edits allow.
const END: Time = limits::TIMELINE;
const SIZE: std::ops::RangeInclusive<u32> = limits::SIDE[0]..=limits::SIDE[1];
const RATES: std::ops::RangeInclusive<u32> = limits::SAMPLE_RATE[0]..=limits::SAMPLE_RATE[1];
const POINTS: std::ops::RangeInclusive<f32> = limits::POINT[0]..=limits::POINT[1];
const COUNT: i64 = 1_000_000_000_000;
/// Objects that are named per rule; the rest is counted.
const SHOW: usize = 12;

/// Sides of a timeline.
pub(crate) fn size_ok(w: u32, h: u32) -> bool {
    SIZE.contains(&w) && SIZE.contains(&h) && w.is_multiple_of(2) && h.is_multiple_of(2)
}
/// What is refused before anything is built from it: the memory that a file takes is bounded by these.
pub fn check_size(text: &str) -> Result<()> {
    if !on("file.size") {
        return Ok(());
    }
    check_bytes(text.len() as u64)?;
    let (mut objects, mut values) = (0usize, 0usize);
    // counted in pieces so short that a byte holds the count: that is sixteen bytes at a time
    for part in text.as_bytes().chunks(255) {
        let (mut o, mut v) = (0u8, 0u8);
        for b in part {
            o += (*b == b'{') as u8;
            v += (*b == b',') as u8 + (*b == b'[') as u8;
        }
        objects += o as usize;
        values += v as usize;
    }
    values += objects;
    ensure!(objects <= MAX_OBJECTS, "the file holds {objects} objects, a project at most {MAX_OBJECTS}");
    ensure!(values <= MAX_VALUES, "the file holds {values} values, a project at most {MAX_VALUES}");
    Ok(())
}
pub(crate) fn check_bytes(n: u64) -> Result<()> {
    ensure!(n <= MAX_FILE as u64, "the file has {} MB, a project at most {}", n >> 20, MAX_FILE >> 20);
    Ok(())
}

thread_local! { static SKIP: Cell<Option<&'static str>> = const { Cell::new(None) }; }
/// Opens without one rule: shows in tests that it is needed.
#[doc(hidden)]
pub fn without<R>(rule: &'static str, f: impl FnOnce() -> R) -> R {
    struct Back(Option<&'static str>);
    impl Drop for Back {
        fn drop(&mut self) {
            SKIP.with(|s| s.set(self.0))
        }
    }
    let _back = Back(SKIP.with(|s| s.replace(Some(rule))));
    f()
}
fn on(rule: &'static str) -> bool {
    debug_assert!(RULES.iter().any(|r| r.0 == rule), "no rule {rule}");
    SKIP.with(Cell::get) != Some(rule)
}

// ------------------------------------------------------------------ notes
/// What was put right, by rule: the first objects by name, the rest by number.
#[derive(Default)]
pub(crate) struct Notes {
    list: Vec<(&'static str, Vec<String>, usize)>,
    /// Nothing is put right: what would be is an answer to an edit that may not be stored (`judge`).
    judge: Option<Vec<(&'static str, String)>>,
    /// The part of the object that is looked at: a marker, a node, an effect.
    part: Option<String>,
}
impl Notes {
    /// Says what is done about a broken rule; false = the rule is off.
    pub(crate) fn fix(&mut self, rule: &'static str, say: impl FnOnce() -> String) -> bool {
        if !on(rule) {
            return false;
        }
        if self.judge.is_some() {
            return self.refuse(rule, RULES.iter().find(|r| r.0 == rule).map_or(String::new(), |r| r.2.into()));
        }
        let i = self.list.iter().position(|n| n.0 == rule).unwrap_or_else(|| {
            self.list.push((rule, vec![], 0));
            self.list.len() - 1
        });
        let (_, list, n) = &mut self.list[i];
        *n += 1;
        if list.len() < SHOW {
            list.push(say());
        }
        true
    }
    /// Why an edit may not be stored; nothing is changed.
    fn refuse(&mut self, rule: &'static str, why: String) -> bool {
        if let Some(j) = self.judge.as_mut().filter(|_| on(rule)) {
            j.push((rule, self.part.as_ref().map_or(why.clone(), |p| format!("{p}: {why}"))));
        }
        false
    }
    pub(crate) fn lines(self) -> Vec<String> {
        self.lines_apart().0
    }
    /// The lines, those of what a version before 8 may do (`BY_OLDER`) last, and how many those are.
    fn lines_apart(mut self) -> (Vec<String>, usize) {
        self.list.sort_by_key(|n| BY_OLDER.contains(&n.0));
        let older = self.list.iter().filter(|n| BY_OLDER.contains(&n.0)).map(|n| n.1.len() + (n.2 > n.1.len()) as usize).sum();
        let mut out = vec![];
        for (rule, list, n) in self.list {
            let more = n - list.len();
            out.extend(list);
            if more > 0 {
                let what = RULES.iter().find(|r| r.0 == rule).map_or("", |r| r.2);
                out.push(format!("and {more} more like these ({what})"));
            }
        }
        (out, older)
    }
}
/// How many things a line of `Notes::lines` speaks of.
pub(crate) fn said(line: &str) -> usize {
    let more = line.strip_prefix("and ").and_then(|l| l.split_once(" more like these (")?.0.parse().ok());
    more.unwrap_or(1)
}
/// A name as it is said: short, on one line.
pub(crate) fn short(s: &str) -> String {
    let mut t: String = s.chars().take(40).map(|c| if c.is_control() { ' ' } else { c }).collect();
    if s.chars().nth(40).is_some() {
        t.push('…');
    }
    t
}
fn secs(t: Time) -> String {
    if t.abs() > MAX_T { format!("{}", t.0) } else { t.clock() }
}

// ------------------------------------------------------------------ the text
/// Whether a key may stand several times in one object (by the hash of the keys; nothing is built).
fn any_twice(text: &str) -> bool {
    use serde::de::{DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
    struct Look<'a>(&'a mut Vec<u64>, &'a mut bool);
    impl<'de> DeserializeSeed<'de> for Look<'_> {
        type Value = ();
        fn deserialize<D: Deserializer<'de>>(self, d: D) -> std::result::Result<(), D::Error> {
            d.deserialize_any(self)
        }
    }
    struct Key;
    impl<'de> DeserializeSeed<'de> for Key {
        type Value = u64;
        fn deserialize<D: Deserializer<'de>>(self, d: D) -> std::result::Result<u64, D::Error> {
            d.deserialize_str(self)
        }
    }
    impl Visitor<'_> for Key {
        type Value = u64;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a key")
        }
        fn visit_str<E>(self, s: &str) -> std::result::Result<u64, E> {
            Ok(hash64(s.as_bytes(), 1))
        }
    }
    macro_rules! plain { ($($f:ident $t:ty),*) => { $( fn $f<E>(self, _: $t) -> std::result::Result<(), E> { Ok(()) } )* } }
    impl<'de> Visitor<'de> for Look<'_> {
        type Value = ();
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("JSON")
        }
        plain!(visit_bool bool, visit_i64 i64, visit_u64 u64, visit_f64 f64, visit_str &str);
        fn visit_unit<E>(self) -> std::result::Result<(), E> {
            Ok(())
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> std::result::Result<(), A::Error> {
            while a.next_element_seed(Look(self.0, self.1))?.is_some() {}
            Ok(())
        }
        fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> std::result::Result<(), A::Error> {
            let from = self.0.len();
            while let Some(k) = a.next_key_seed(Key)? {
                self.0.push(k);
                a.next_value_seed(Look(self.0, self.1))?;
            }
            self.0[from..].sort_unstable();
            *self.1 |= self.0[from..].windows(2).any(|w| w[0] == w[1]);
            self.0.truncate(from);
            Ok(())
        }
    }
    let mut found = false;
    let _ = Look(&mut vec![], &mut found).deserialize(&mut serde_json::Deserializer::from_str(text));
    found
}
/// Keys that stand several times in one object.
pub(crate) fn twice(text: &str, file: &Value, notes: &mut Notes) {
    use serde::de::{DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
    struct Look<'a> {
        path: &'a mut Vec<Step>,
        out: &'a mut Vec<Vec<Step>>,
    }
    impl<'de> DeserializeSeed<'de> for Look<'_> {
        type Value = ();
        fn deserialize<D: Deserializer<'de>>(self, d: D) -> std::result::Result<(), D::Error> {
            d.deserialize_any(self)
        }
    }
    macro_rules! plain { ($($f:ident $t:ty),*) => { $( fn $f<E>(self, _: $t) -> std::result::Result<(), E> { Ok(()) } )* } }
    impl<'de> Visitor<'de> for Look<'_> {
        type Value = ();
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("JSON")
        }
        plain!(visit_bool bool, visit_i64 i64, visit_u64 u64, visit_f64 f64, visit_str &str);
        fn visit_unit<E>(self) -> std::result::Result<(), E> {
            Ok(())
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> std::result::Result<(), A::Error> {
            let mut i = 0;
            loop {
                self.path.push(Step::At(i));
                let more = a.next_element_seed(Look { path: self.path, out: self.out })?;
                self.path.pop();
                i += 1;
                if more.is_none() {
                    return Ok(());
                }
            }
        }
        fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> std::result::Result<(), A::Error> {
            let mut seen = HashSet::default();
            while let Some(k) = a.next_key::<String>()? {
                self.path.push(Step::Key(k.clone()));
                if seen.contains(&k) && self.out.len() < 10_000 {
                    self.out.push(self.path.clone());
                }
                seen.insert(k);
                a.next_value_seed(Look { path: self.path, out: self.out })?;
                self.path.pop();
            }
            Ok(())
        }
    }
    if !any_twice(text) {
        return;
    }
    let (mut path, mut out) = (vec![], vec![]);
    let _ = Look { path: &mut path, out: &mut out }.deserialize(&mut serde_json::Deserializer::from_str(text));
    for p in out {
        notes.fix("file.twice", || format!("{} stands in the file several times, the last one counts", place_of(file, &p)));
    }
}
/// The place of a value in the file, as text.
pub(crate) fn pointer(path: &[Step]) -> String {
    path.iter().map(|s| format!("/{}", step(s))).collect()
}
fn step(s: &Step) -> String {
    match s {
        Step::Key(k) => k.clone(),
        Step::At(i) => i.to_string(),
        Step::Uid(u) => u.clone(),
    }
}
/// What is always written and is not there: by name, object by object. A clip without a start has no place.
pub(crate) fn missing(file: &Value, clean: &mut std::borrow::Cow<Value>, n: &mut Notes) -> Result<()> {
    let lacks = |v: &Value, object: &str| -> Vec<&'static str> {
        let Some(o) = v.as_object() else { return vec![] };
        crate::watch::always(object).iter().copied().filter(|k| !o.contains_key(*k)).collect()
    };
    fn list<'a>(v: &'a Value, k: &str) -> &'a [Value] {
        v.get(k).and_then(Value::as_array).map_or(&[], |a| a)
    }
    fn objects<'a>(v: &'a Value, k: &str) -> impl Iterator<Item = (&'a String, &'a Value)> {
        v.get(k).and_then(Value::as_object).into_iter().flatten()
    }
    let name = |v: &Value| short(v.get("name").and_then(Value::as_str).unwrap_or(""));
    let id = |v: &Value| v.get("id").and_then(Value::as_u64).unwrap_or(0);
    let say = |n: &mut Notes, who: &str, k: &str| {
        n.fix("file.missing", || match k {
            "video" => format!("{who}: its picture tracks are not in the file"),
            "audio" => format!("{who}: its sound tracks are not in the file"),
            "media" => format!("{who}: its media are not in the file"),
            "clips" => format!("{who}: its clips are not in the file"),
            "nodes" => format!("{who}: the nodes of a grade are not in the file"),
            _ => format!("{who}: its {k} is not in the file, it has its default"),
        });
    };
    fn grade(g: &Value, who: &str, n: &mut Notes, lacks: &dyn Fn(&Value, &str) -> Vec<&'static str>, say: &dyn Fn(&mut Notes, &str, &str)) {
        for k in lacks(g, "Grade") {
            say(n, who, k);
        }
        for x in g.get("nodes").and_then(Value::as_array).into_iter().flatten() {
            for k in lacks(x, "Node") {
                say(n, who, k);
            }
        }
    }
    for k in lacks(file, "Project") {
        let open = file.get("active_sequence").and_then(Value::as_u64).unwrap_or(0);
        ensure!(
            k != "sequences" || open == 0 || !on("file.lost"),
            "project file is damaged: the project: its timelines are not in the file"
        );
        if k != "active_sequence" || file.get("sequences").and_then(Value::as_object).is_some_and(|s| !s.is_empty()) {
            say(n, "the project", k);
        }
    }
    for (key, m) in objects(file, "media") {
        for k in lacks(m, "MediaItem") {
            say(n, &format!("media {key} '{}'", name(m)), k);
        }
    }
    for x in list(file, "stills") {
        grade(x.get("grade").unwrap_or(&Value::Null), &format!("still {} '{}'", id(x), name(x)), n, &lacks, &say);
    }
    for x in list(file, "groups") {
        for k in ["pre", "post"] {
            grade(x.get(k).unwrap_or(&Value::Null), &format!("grade group {} '{}'", id(x), name(x)), n, &lacks, &say);
        }
    }
    for (key, c) in objects(file, "comps") {
        // what it would be again is no reason to refuse what it is
        let Some(m) = c.get("made").filter(|m| !m.is_null()) else { continue };
        if on("comp")
            && <Vec<crate::comp::CompNode> as serde::Deserialize>::deserialize(m).is_err()
            && let Some(o) = clean.to_mut().pointer_mut(&format!("/comps/{key}")).and_then(Value::as_object_mut)
        {
            o.insert("made".into(), Value::Null);
            n.fix("comp", || format!("composition {key} '{}': what it was made of cannot be read, it cannot be reset", name(c)));
        }
    }
    for (key, s) in objects(file, "sequences") {
        let who = format!("timeline {key} '{}'", name(s));
        for k in lacks(s, "Sequence") {
            ensure!(k != "rate" || !on("file.lost"), "project file is damaged: {who}: its frame rate is not in the file");
            say(n, &who, k);
        }
        grade(s.get("grade").unwrap_or(&Value::Null), &who, n, &lacks, &say);
        for (kind, l) in [("video", "V"), ("audio", "A"), ("subs", "S")] {
            for (i, t) in list(s, kind).iter().enumerate() {
                let at = format!("track {l}{} of '{}'", i + 1, name(s));
                for k in lacks(t, "Track") {
                    say(n, &at, k);
                }
                for (j, c) in list(t, "clips").iter().enumerate() {
                    let who = || format!("clip {} '{}' on {at}", id(c), name(c));
                    for k in lacks(c, "Clip") {
                        if k != "start" {
                            say(n, &who(), k);
                        } else if on("file.missing")
                            && let Some(c) =
                                clean.to_mut().pointer_mut(&format!("/sequences/{key}/{kind}/{i}/clips/{j}")).and_then(Value::as_object_mut)
                        {
                            // said where it is found a place
                            c.insert("start".into(), i64::MIN.into());
                        }
                    }
                    for g in c.get("grade").into_iter().chain(c.get("versions").and_then(Value::as_array).into_iter().flatten()) {
                        grade(g, &who(), n, &lacks, &say);
                    }
                }
            }
        }
    }
    Ok(())
}
/// Numbers that are none (null, beyond every range) and were taken out of what is read. `kept` = places that stay in the file as they are.
pub(crate) fn numbers(file: &Value, clean: &Value, empty: &BTreeSet<&'static str>, kept: &HashSet<String>, notes: &mut Notes) {
    struct Look<'a> {
        empty: &'a BTreeSet<&'static str>,
        kept: &'a HashSet<String>,
        notes: &'a mut Notes,
        /// The place in the file, the nearest object with an id, and where its place ends.
        at: String,
        owner: Option<&'a Value>,
        from: usize,
    }
    impl<'a> Look<'a> {
        fn lost(&mut self, say: &dyn Fn(&str) -> String) {
            let place = self.at[self.from..].trim_start_matches('/').replace('/', ".");
            let owner = || self.owner.and_then(owner).unwrap_or_else(|| "the project".into());
            self.notes.fix("file.number", || say(&format!("{}: {}", owner(), short(&place))));
        }
        fn go(&mut self, a: &'a Value, b: &Value) {
            match (a, b) {
                _ if !self.kept.is_empty() && self.kept.contains(&self.at) => {}
                (Value::Object(x), Value::Object(y)) => {
                    let outer = (self.owner, self.from);
                    if speaks(a) || !self.owner.is_some_and(speaks) && x.get("id").is_some_and(Value::is_u64) {
                        (self.owner, self.from) = (Some(a), self.at.len());
                    }
                    for (k, v) in x {
                        let n = self.at.len();
                        self.at.push('/');
                        self.at.push_str(k);
                        match y.get(k) {
                            // said by `missing`
                            Some(w) if k == "made" && w.is_null() => {}
                            Some(w) => self.go(v, w),
                            None if v.is_null() && self.empty.contains(k.as_str()) || self.kept.contains(&self.at) => {}
                            // (the white of a delivery target may be none, then it is the project's, which has one always)
                            None if v.is_null() && k == "paper_white" && self.at.starts_with("/targets/") => {}
                            None if v.is_null() => self.lost(&|x| format!("{x} is empty, it has its default")),
                            None => self.lost(&|x| format!("{x} is no number, it has its default")),
                        }
                        self.at.truncate(n);
                    }
                    (self.owner, self.from) = outer;
                }
                (Value::Array(x), Value::Array(y)) => {
                    for (i, (v, w)) in x.iter().zip(y).enumerate() {
                        let n = self.at.len();
                        self.at.push_str(&format!("/{i}"));
                        self.go(v, w);
                        self.at.truncate(n);
                    }
                }
                _ if a != b => self.lost(&|x| format!("{x} is no number, it counts as {b}")),
                _ => {}
            }
        }
    }
    if on("file.number") {
        Look { empty, kept, notes, at: String::new(), from: 0, owner: None }.go(file, clean);
    }
}
/// Whether an object has a name that says something to people: a node or an effect has none, its clip has.
fn speaks(v: &Value) -> bool {
    v.get("id").is_some_and(Value::is_u64) && v.get("name").and_then(Value::as_str).is_some_and(|n| !n.is_empty())
}
/// How an object that has an id is named.
fn owner(v: &Value) -> Option<String> {
    let id = v.get("id")?.as_u64()?;
    Some(format!("object {id}{}", v.get("name").and_then(Value::as_str).map_or(String::new(), |n| format!(" '{}'", short(n)))))
}
/// Where a value of the wrong kind stands, in words: the nearest object with an id, and the field.
pub(crate) fn place_of(file: &Value, path: &[Step]) -> String {
    if !on("file.field") {
        return String::new();
    }
    let (mut v, mut who, mut from, mut named) = (Some(file), "the project".to_string(), 0, false);
    for (i, s) in path.iter().enumerate() {
        if let Some(o) = v.filter(|v| i > 0 && (speaks(v) || !named)).and_then(owner) {
            (who, from, named) = (o, i, named || v.is_some_and(speaks));
        }
        v = v.and_then(|v| match s {
            Step::Key(k) => v.get(k),
            Step::At(i) => v.get(i),
            Step::Uid(u) => v.as_array().and_then(|l| l.iter().find(|x| x["uid"] == **u)),
        });
    }
    let words: Vec<String> = path[from..].iter().map(step).collect();
    format!("{who}: {}", short(&words.join(".")))
}

// ------------------------------------------------------------------ the pass
/// Puts a project that was read right. `known` = the file is not of a newer version, so that the limits of its parameters are known.
/// Returns what was done, in words; an error names what could only be guessed.
pub fn settle(p: &mut Project, known: bool) -> Result<Vec<String>> {
    settle_apart(p, known).map(|x| x.0)
}
/// Rules whose repair puts right what a version before 8 (0.4.x) does to a film of 8 by what it may do there: no damage. A right eye that it removed
/// (nothing uses it there).
pub(crate) const BY_OLDER: &[&str] = &["media.eye"];
/// The same, with the lines of the rules of `BY_OLDER` last, and how many those are.
pub(crate) fn settle_apart(p: &mut Project, known: bool) -> Result<(Vec<String>, usize)> {
    let mut notes = Notes::default();
    let mut load = Load::new(p, known, &mut notes)?;
    load.run(p)?;
    let sound = validate(p).is_empty() || {
        load.ends(p);
        validate(p).is_empty()
    };
    let (mut out, older) = notes.lines_apart();
    let theirs = out.split_off(out.len() - older);
    // the pass knows every rule of `validate`; what a rule is missing for is put right all the same, and said
    if !sound {
        let before = p.clone();
        crate::validate::repair(p);
        out.extend(differences(&before, p));
        let left = validate(p);
        ensure!(left.is_empty(), "the project cannot be put right: {}", left.iter().take(3).cloned().collect::<Vec<_>>().join("; "));
    }
    out.extend(theirs);
    Ok((out, older))
}
/// What was found in a file, inside the limits of a project: clamped, as opening would do it. Returns what was changed.
pub fn settle_media(m: &mut MediaItem) -> Vec<String> {
    let mut notes = Notes::default();
    let name = short(&m.name);
    media_values(&mut notes, m, &|| format!("'{name}'"));
    notes.lines()
}
/// Objects that differ, for what is put right without a word of its own.
fn differences(a: &Project, b: &Project) -> Vec<String> {
    let mut out = vec![];
    let mut say = |what: String| {
        if out.len() < SHOW {
            out.push(format!("{what} was damaged and has been put right"))
        }
    };
    for (id, s) in &b.sequences {
        if a.sequences.get(id).is_none_or(|o| **o != **s) {
            say(format!("timeline {id} '{}'", short(&s.name)));
        }
    }
    for (id, m) in &b.media {
        if a.media.get(id).is_none_or(|o| **o != **m) {
            say(format!("media {id} '{}'", short(&m.name)));
        }
    }
    for (id, c) in &b.comps {
        if a.comps.get(id).is_none_or(|o| **o != **c) {
            say(format!("composition {id} '{}'", short(&c.name)));
        }
    }
    if (&a.bins, &a.groups, &a.stills, &a.queue) != (&b.bins, &b.groups, &b.stills, &b.queue) {
        say("a bin, grade group, still or render job".into());
    }
    if a.story != b.story {
        say("a workflow or what a timeline follows".into());
    }
    if out.is_empty() {
        out.push("the project was damaged and has been put right".into());
    }
    out
}

/// A clip that cannot lie where it was, and whether it has a place at all.
struct Displaced {
    c: Clip,
    place: bool,
}
struct Load<'n> {
    n: &'n mut Notes,
    known: bool,
    used: HashSet<Id>,
    next: Id,
    /// Objects that got another id, where others refer to them.
    media: HashMap<Id, Id>,
    timelines: HashMap<Id, Id>,
    comps: HashMap<Id, Id>,
    groups: HashSet<Id>,
    bins: HashSet<Id>,
}
/// The object whose parameters they are, as a note names it.
fn whose(p: &Project, o: crate::links::Owner) -> String {
    use crate::links::Owner;
    let clip = |f: &dyn Fn(&Clip) -> bool| {
        let c = p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).find(|c| f(c));
        c.map(|c| (format!("clip {} '{}'", c.id, short(&c.name)), c.clone()))
    };
    match o {
        Owner::Clip(id) | Owner::Own(id) => clip(&|c| c.id == id).map_or(format!("object {id}"), |c| c.0),
        Owner::Node(id, n) => clip(&|c| c.id == id).map_or(format!("object {id}"), |c| format!("node {n} of {}", c.0)),
        Owner::Fx(id) => clip(&|c| c.fx.iter().any(|f| f.id == id)).map_or(format!("object {id}"), |(who, c)| {
            let kind = c.fx.iter().find(|f| f.id == id).map_or(String::new(), |f| short(&f.kind));
            format!("effect '{kind}' of {who}")
        }),
        Owner::Comp(id, n) => format!("node {n} of composition {id} '{}'", p.comps.get(&id).map_or(String::new(), |c| short(&c.name))),
    }
}
/// The compositions a clip uses.
fn comps_of(c: &Clip) -> impl Iterator<Item = Id> + '_ {
    [c.comp].into_iter().chain(c.fx.iter().map(|f| f.comp)).filter(|i| *i != 0).chain(c.transition_comps())
}
fn every_node(c: &mut crate::comp::Comp, f: &mut dyn FnMut(&mut crate::comp::CompNode)) {
    for n in &mut c.nodes {
        f(n);
        if let Some(g) = &mut n.inner {
            every_node(Arc::make_mut(g), f)
        }
    }
}
fn cut(n: &mut Notes, s: &mut String, max: usize, who: &dyn Fn() -> String, what: &str) {
    if n.judge.is_some() {
        if s.len() > max {
            n.refuse("text", format!("its {what} has {} bytes, at most {max} are possible", s.len()));
        }
        return;
    }
    if s.len() > max && n.fix("text", || format!("{}: its {what} had {} bytes, {max} are left", who(), s.len())) {
        let mut to = max;
        while !s.is_char_boundary(to) {
            to -= 1;
        }
        s.truncate(to);
    }
}
/// Clamps a number that has a nearest possible value.
fn clamp<T: Copy + PartialOrd + std::fmt::Display>(
    n: &mut Notes,
    rule: &'static str,
    x: &mut T,
    (lo, hi): (T, T),
    who: &dyn Fn() -> String,
    what: &str,
) {
    if !(*x >= lo && *x <= hi) {
        if n.judge.is_some() {
            n.refuse(rule, format!("{what} is {x}, possible are {lo} to {hi}"));
            return;
        }
        let to = if *x > hi { hi } else { lo };
        if n.fix(rule, || format!("{}: {what} was {}, it is {to}", who(), *x)) {
            *x = to;
        }
    }
}
/// A light level: of nothing, or less, nothing is the nearest; it is the usual one.
fn light(n: &mut Notes, x: &mut f32, usual: f32, who: &dyn Fn() -> String, what: &str) {
    const RULE: &str = "project.color";
    let none = x.is_nan() || *x <= 0.0;
    if none && n.judge.is_none() && n.fix(RULE, || format!("{}: {what} was {x}, it is {usual}", who())) {
        *x = usual;
    }
    clamp(n, RULE, x, limits::NITS_IN_FILES.into(), who, what);
}
fn clamp_time(n: &mut Notes, rule: &'static str, x: &mut Time, lo: Time, hi: Time, who: &dyn Fn() -> String, what: &str) {
    if !(lo..=hi).contains(x) {
        if n.judge.is_some() {
            n.refuse(rule, format!("{what} is {}, possible are {} to {}", secs(*x), secs(lo), secs(hi)));
            return;
        }
        let to = (*x).clamp(lo, hi);
        if n.fix(rule, || format!("{}: {what} was {}, it is {}", who(), secs(*x), to.clock())) {
            *x = to;
        }
    }
}
fn settle_params(n: &mut Notes, set: &mut crate::params::ParamSet, s: Option<&crate::params::ParamSchema>, who: &dyn Fn() -> String) {
    if n.judge.is_some() {
        crate::colour_ids::params(set, &mut |what, id, _| name_known(n, what, id));
    }
    set.settle(s, &mut |rule, id, what| {
        if n.judge.is_none() {
            return n.fix(rule, || format!("{}: {id} {what}", who()));
        }
        // what was repaired in a file, as a reason: "was 9, it is 1 (limits 0 to 1)"
        let limits =
            what.split_once(" (limits ").and_then(|(a, b)| Some((a.strip_prefix("was ")?.split_once(", it is ")?.0, b.strip_suffix(')')?)));
        match limits {
            _ if rule == "param.keys" => {
                n.refuse(rule, format!("a keyframe of {id} lies beyond the possible times, {} to {}", secs(-MAX_T), secs(MAX_T)))
            }
            _ if rule == "text" => n.refuse(rule, format!("{id} has more than {TEXT} bytes")),
            Some((x, limits)) => n.refuse(rule, format!("{id} is {x}, possible are {limits}")),
            None => n.refuse(rule, format!("{id}: {}", RULES.iter().find(|r| r.0 == rule).map_or("", |r| r.2))),
        }
    });
}
fn letter(k: TrackKind) -> &'static str {
    match k {
        TrackKind::Video => "V",
        TrackKind::Audio => "A",
        TrackKind::Subtitle => "S",
    }
}
/// In before out, both at possible times; else both go (which of them is wrong cannot be known).
fn marks(n: &mut Notes, rule: &'static str, a: &mut Option<Time>, b: &mut Option<Time>, who: &dyn Fn() -> String) {
    let bad = |t: &Option<Time>| t.is_some_and(|t| t.0 < 0 || t > MAX_T);
    let crossed = matches!((*a, *b), (Some(a), Some(b)) if b <= a);
    if (bad(a) || bad(b) || crossed) && n.fix(rule, || format!("{}: its in and out points were impossible, they are gone", who())) {
        (*a, *b) = (None, None);
    }
}
impl<'n> Load<'n> {
    fn new(p: &Project, known: bool, n: &'n mut Notes) -> Result<Load<'n>> {
        let top = highest_id(p);
        ensure!(!on("id.room") || top < MAX_ID - (1 << 32), "an object has the id {top}, which leaves no room for new ones");
        ensure!(
            !on("groups.count") || p.groups.len() <= MAX_GROUPS,
            "the project has {} grade groups, at most {MAX_GROUPS} are possible",
            p.groups.len()
        );
        let next = (top + 1).max(if p.next_id < MAX_ID { p.next_id } else { 0 });
        Ok(Load {
            n,
            known,
            used: HashSet::default(),
            next,
            media: HashMap::default(),
            timelines: HashMap::default(),
            comps: HashMap::default(),
            groups: HashSet::default(),
            bins: HashSet::default(),
        })
    }
    fn run(&mut self, p: &mut Project) -> Result<()> {
        if (p.next_id >= MAX_ID || p.next_id < self.next)
            && self.n.fix("id.next", || format!("the counter of ids was {}, it is {}", p.next_id, self.next))
        {
            p.next_id = self.next;
        }
        self.project(p);
        self.media(p);
        self.timeline_ids(p);
        self.others(p);
        self.comps(p);
        self.bins(p);
        let ids: Vec<Id> = p.sequences.keys().copied().collect();
        for id in &ids {
            let Some(s) = p.sequences.get_mut(id) else { continue };
            self.timeline(Arc::make_mut(s))?;
        }
        self.consents(p);
        self.elsewhere(p);
        self.references(p);
        self.loops(p)?;
        self.angles(p);
        self.links(p);
        self.expressions(p);
        self.active(p);
        p.next_id = p.next_id.max(self.next);
        Ok(())
    }
    /// Where a refusal is about a part: only then it has a name.
    fn part(&mut self, name: impl FnOnce() -> String) {
        if self.n.judge.is_some() {
            self.n.part = Some(name());
        }
    }
    fn fresh(&mut self) -> Id {
        self.next += 1;
        self.next - 1
    }
    fn claim(&mut self, id: &mut Id, who: &dyn Fn() -> String) {
        let bad = *id == 0 || *id >= MAX_ID;
        if self.n.judge.is_some() || !bad && self.used.insert(*id) {
            return;
        }
        let new = self.next;
        let why = if bad { "which is none" } else { "which another object has" };
        if self.n.fix("id", || format!("{}: had the id {id}, {why}; it has {new}", who())) {
            *id = self.fresh();
            self.used.insert(*id);
        }
    }

    // -------------------------------------------------------------- project
    fn project(&mut self, p: &mut Project) {
        if !crate::drawn::fields_sound(p) && self.n.fix("project.fields", || "fields of one's own without a name, or of one name, were left out".into()) {
            crate::drawn::mend_fields(p);
        }
        let who = || "the project".to_string();
        if !p.uuid.is_empty()
            && !crate::doc::safe_uuid(&p.uuid)
            && self.n.fix("project.uuid", || {
                "the identity of the project was damaged: it has a new one, so the steps and versions kept under the old one are not found"
                    .into()
            })
        {
            // the same file has the same identity at every opening
            p.uuid = format!("{:016x}{:016x}", hash64(p.uuid.as_bytes(), 1), hash64(p.uuid.as_bytes(), 2));
        }
        cut(self.n, &mut p.name, NAME, &who, "name");
        cut(self.n, &mut p.notes, TEXT, &who, "notes");
        if !timeline_rate(p.default_rate) {
            let to = standard_rate(p.default_rate);
            if self.n.fix("project.defaults", || format!("the frame rate of new timelines was {}, it is {to}", say_rate(p.default_rate))) {
                p.default_rate = to;
            }
        }
        if !size_ok(p.default_w, p.default_h) {
            let to = near_size(p.default_w, p.default_h, (3840, 2160));
            if self.n.fix("project.defaults", || {
                format!("the size of new timelines was {}x{}, it is {}x{}", p.default_w, p.default_h, to.0, to.1)
            }) {
                (p.default_w, p.default_h) = to;
            }
        }
        if let Some(x) = p.default_pixels {
            let to = x.mended(p.default_w);
            if to != p.default_pixels && self.n.fix("project.defaults", || match to {
                Some(t) => format!("the {} columns of {}x{} of new timelines did not fit their width, they are {}", x.columns, x.num, x.den, t.columns),
                None => format!("the pixels of new timelines were {}x{} with {} columns, they are square", x.num, x.den, x.columns),
            }) {
                p.default_pixels = to;
            }
        }
        if !RATES.contains(&p.default_sample_rate)
            && self.n.fix("project.defaults", || format!("the sample rate of new timelines was {}, it is 48000", p.default_sample_rate))
        {
            p.default_sample_rate = 48000;
        }
        clamp(self.n, "project.defaults", &mut p.default_scaling, (0, crate::schemas::FIT.len() as u8 - 1), &|| "new timelines".to_string(), "scaling");
        let c = &mut p.color;
        crate::colour_ids::settings(c, &mut |what, id, _| name_known(self.n, what, id));
        light(self.n, &mut c.peak_nits, 100.0, &who, "display peak");
        light(self.n, &mut c.paper_white, 203.0, &who, "reference white");
        if c.contrast.is_nan() && self.n.judge.is_none() && self.n.fix("project.color", || format!("{}: contrast was {}, it is 1", who(), c.contrast)) {
            c.contrast = 1.0;
        }
        clamp(self.n, "project.color", &mut c.contrast, limits::CONTRAST.into(), &who, "contrast");
        for s in [&mut c.working, &mut c.output, &mut c.drt, &mut c.gamut_limit, &mut c.white, &mut c.sdr_to_hdr, &mut c.hdr_to_sdr] {
            cut(self.n, s, NAME, &who, "colour space");
        }
        pipeline(self.n, &mut c.defaults, &who);
        for r in &mut p.camera_rules {
            cut(self.n, &mut r.matches, NAME, &who, "camera rule");
            crate::colour_ids::rule(r, &mut |what, id, _| name_known(self.n, what, id));
            pipeline(self.n, &mut r.pipeline, &who);
        }
        p.lut_dirs.iter_mut().for_each(|d| cut(self.n, d, NAME, &who, "LUT folder"));
        p.luts.iter_mut().for_each(|l| cut(self.n, &mut l.path, NAME, &who, "LUT"));
        own_spaces(self.n, &mut p.spaces);
        if p.writing.errors() && self.n.fix("project.writing", || "words and fonts that stood there twice are gone".into()) {
            p.writing.repair()
        }
        if p.scores.iter().any(|s| s.errors()) && self.n.fix("project.scores", || "notes that cannot be are gone".into()) {
            Arc::make_mut(&mut p.scores).iter_mut().for_each(|s| s.repair())
        }
        job(self.n, &mut p.draft, self.known);
    }
    fn media(&mut self, p: &mut Project) {
        let keys: Vec<Id> = p.media.keys().copied().collect();
        for k in keys {
            let Some(m) = p.media.get_mut(&k) else { continue };
            let m = Arc::make_mut(m);
            let name = short(&m.name);
            let who = || format!("media {k} '{name}'");
            if m.id != k && self.n.fix("media.key", || format!("{}: was also called {}", who(), m.id)) {
                m.id = k;
            }
            let mut id = k;
            self.claim(&mut id, &who);
            media_values(self.n, m, &who);
            for g in &mut m.grades {
                self.grade(g, false, &who);
            }
            cut(self.n, &mut m.default_grade, NAME, &who, "name");
            if id != k
                && let Some(m) = p.media.remove(&k)
            {
                self.media.insert(k, id);
                p.media.insert(id, Arc::new(MediaItem { id, ..Arc::unwrap_or_clone(m) }));
            }
        }
    }
    fn timeline_ids(&mut self, p: &mut Project) {
        let keys: Vec<Id> = p.sequences.keys().copied().collect();
        for k in keys {
            let Some(s) = p.sequences.get_mut(&k) else { continue };
            let name = short(&s.name);
            let mut id = k;
            self.claim(&mut id, &|| format!("timeline {k} '{name}'"));
            if s.id != id {
                let old = s.id;
                if id == k && !self.n.fix("id", || format!("timeline {k} '{name}': was also called {old}")) {
                    continue;
                }
                Arc::make_mut(s).id = id;
            }
            if id != k
                && let Some(s) = p.sequences.remove(&k)
            {
                self.timelines.insert(k, id);
                p.sequences.insert(id, s);
            }
        }
        let moved = |id: &mut Id, map: &HashMap<Id, Id>| {
            if let Some(n) = map.get(id) {
                *id = *n
            }
        };
        moved(&mut p.active_sequence, &self.timelines);
        p.queue.iter_mut().for_each(|j| moved(&mut j.sequence, &self.timelines));
        moved(&mut p.draft.sequence, &self.timelines);
    }
    /// The word of people about their voices: each record under a number of its own. What else has that number keeps it: nothing names a record.
    fn consents(&mut self, p: &mut Project) {
        for c in &mut p.consents {
            let name = short(&c.who);
            let mut id = c.id;
            self.claim(&mut id, &|| format!("the record of consent of '{name}'"));
            c.id = id;
        }
    }
    fn others(&mut self, p: &mut Project) {
        for b in &mut p.bins {
            let name = short(&b.name);
            let mut id = b.id;
            self.claim(&mut id, &|| format!("bin '{name}'"));
            b.id = id;
            cut(self.n, &mut b.name, NAME, &|| format!("bin {id}"), "name");
            cut(self.n, &mut b.query, TEXT, &|| format!("bin {id} '{name}'"), "search");
        }
        for g in &mut p.groups {
            let name = short(&g.name);
            let mut id = g.id;
            self.claim(&mut id, &|| format!("grade group '{name}'"));
            g.id = id;
            let who = || format!("grade group {id} '{name}'");
            cut(self.n, &mut g.name, NAME, &|| format!("grade group {id}"), "name");
            for v in &mut g.versions {
                cut(self.n, &mut v.name, NAME, &who, "name");
            }
            cut(self.n, &mut g.version, NAME, &who, "name");
            self.effects(&mut g.fx, schemas::video_fx, &who);
            for g in g.graphs_mut() {
                self.grade(g, false, &who);
            }
        }
        self.groups = p.groups.iter().map(|g| g.id).collect();
        for x in &mut p.stills {
            let name = short(&x.name);
            let mut id = x.id;
            self.claim(&mut id, &|| format!("still '{name}'"));
            x.id = id;
            let who = || format!("still {id} '{name}'");
            for (s, what) in [(&mut x.name, "name"), (&mut x.album, "album"), (&mut x.image_path, "path")] {
                cut(self.n, s, NAME, &|| format!("still {id}"), what);
            }
            clamp_time(self.n, "timeline.markers", &mut x.time, -MAX_T, MAX_T, &who, "time");
            self.grade(&mut x.grade, false, &who);
            self.params(&mut x.sizing, Some(schemas::reference_sizing()), &who);
        }
        for j in &mut p.queue {
            let name = short(&j.name);
            let mut id = j.id;
            self.claim(&mut id, &|| format!("render job '{name}'"));
            j.id = id;
            job(self.n, j, self.known);
        }
    }
    fn comps(&mut self, p: &mut Project) {
        for k in p.comps.keys().copied().collect::<Vec<_>>() {
            let Some(mut c) = p.comps.remove(&k).map(Arc::unwrap_or_clone) else { continue };
            let name = short(&c.name);
            let who = || format!("composition {k} '{name}'");
            if c.id != k && self.n.fix("comp", || format!("{}: was also called {}", who(), c.id)) {
                c.id = k;
            }
            let mut id = k;
            self.claim(&mut id, &who);
            if id != k {
                self.comps.insert(k, id);
                c.id = id;
            }
            cut(self.n, &mut c.name, NAME, &|| format!("composition {k}"), "name");
            self.comp(&mut c, &who);
            p.comps.insert(id, Arc::new(c));
        }
    }
    /// What a composition holds.
    fn comp(&mut self, c: &mut crate::comp::Comp, who: &dyn Fn() -> String) {
        for x in &mut c.published {
            cut(self.n, &mut x.id, NAME, who, "published parameter");
            cut(self.n, &mut x.name, NAME, who, "published parameter");
            cut(self.n, &mut x.name_zh, NAME, who, "published parameter");
        }
        if let Some(t) = &mut c.template {
            let t = Arc::make_mut(t);
            cut(self.n, &mut t.id, NAME, who, "template");
            cut(self.n, &mut t.name, NAME, who, "template");
        }
        for t in [&mut c.duration, &mut c.intro, &mut c.outro] {
            clamp_time(self.n, "comp", t, Time::ZERO, MAX_T, who, "length");
        }
        clamp_time(self.n, "comp", &mut c.start, -MAX_T, MAX_T, who, "start");
        let wrong = crate::comp::comp_errors(c, MAX_ID);
        if !wrong.is_empty()
            && self.n.fix("comp", || {
                format!("{}: {} of its nodes, wires or published parameters were impossible, they are put right or gone", who(), wrong.len())
            })
        {
            let next = &mut self.next;
            crate::comp::repair_comp(
                c,
                &mut || {
                    *next += 1;
                    *next - 1
                },
                MAX_ID,
            );
        }
        self.nodes(c, who);
    }
    fn nodes(&mut self, c: &mut crate::comp::Comp, who: &dyn Fn() -> String) {
        for n in &mut c.nodes {
            for (s, what) in [(&mut n.label, "label of a node"), (&mut n.lut, "LUT"), (&mut n.kind, "type of a node")] {
                cut(self.n, s, NAME, who, what);
            }
            clamp(self.n, "comp", &mut n.lut_mix, limits::MIX.into(), who, "mix of a LUT");
            n.pos.iter_mut().for_each(|x| clamp(self.n, "comp", x, limits::GRAPH.into(), who, "place of a node"));
            clamp_time(self.n, "comp", &mut n.src_in, -MAX_T, MAX_T, who, "start of a loader");
            let (schema, id) = (n.schema(), n.id);
            self.params(&mut n.params, schema, &|| format!("node {id} of {}", who()));
            if let Some(g) = &mut n.inner {
                self.nodes(Arc::make_mut(g), who);
            }
        }
        // what it was made of, under the same limits
        if let Some(m) = c.made.take() {
            let mut was = crate::comp::Comp { nodes: Arc::unwrap_or_clone(m), ..Default::default() };
            self.nodes(&mut was, who);
            c.made = Some(Arc::new(was.nodes));
        }
    }
    fn bins(&mut self, p: &mut Project) {
        let at: HashMap<Id, usize> = p.bins.iter().enumerate().map(|(i, b)| (b.id, i)).collect();
        self.bins = at.keys().copied().collect();
        // 1 = on the way that is being followed, 2 = leads to the root
        let mut state = vec![0u8; p.bins.len()];
        for i in 0..p.bins.len() {
            let (mut way, mut k) = (vec![], i);
            while state[k] == 0 {
                state[k] = 1;
                way.push(k);
                let up = p.bins[k].parent;
                if up == 0 {
                    break;
                }
                match at.get(&up) {
                    Some(j) if state[*j] != 1 => k = *j,
                    j => {
                        let (b, why) = (&p.bins[k], if j.is_some() { "lay in itself" } else { "lay in a bin that is not there" });
                        if self.n.fix("bin.place", || format!("bin {} '{}': {why}, it lies outside", b.id, short(&b.name))) {
                            p.bins[k].parent = 0;
                        }
                        break;
                    }
                }
            }
            way.into_iter().for_each(|k| state[k] = 2);
        }
        for m in p.media.values_mut().filter(|m| m.bin != 0 && !self.bins.contains(&m.bin)) {
            if self.n.fix("bin.place", || format!("media {} '{}': its bin is not there, it lies outside", m.id, short(&m.name))) {
                Arc::make_mut(m).bin = 0;
            }
        }
        for c in p.comps.values_mut().filter(|c| c.bin != 0 && !self.bins.contains(&c.bin)) {
            if self.n.fix("bin.place", || format!("composition {} '{}': its bin is not there, it lies outside", c.id, short(&c.name))) {
                Arc::make_mut(c).bin = 0;
            }
        }
    }

    // -------------------------------------------------------------- timelines
    fn timeline(&mut self, s: &mut Sequence) -> Result<()> {
        let (id, name) = (s.id, short(&s.name));
        let who = || format!("timeline {id} '{name}'");
        cut(self.n, &mut s.name, NAME, &|| format!("timeline {id}"), "name");
        let mut regrid = false;
        if !timeline_rate(s.rate) {
            let to = standard_rate(s.rate);
            let near = (s.rate.num > 0 && s.rate.den > 0) && (to.fps() / s.rate.fps() - 1.0).abs() < 0.02;
            ensure!(
                near || !on("timeline.rate.unknown"),
                "{}: its frame rate is {}, and no timeline can have that",
                who(),
                say_rate(s.rate)
            );
            if self.n.fix("timeline.rate", || {
                format!("{}: its frame rate was {}, it is {to}, and its clips begin with its frames", who(), say_rate(s.rate))
            }) {
                (s.rate, regrid) = (to, true);
            }
        }
        self.timeline_values(s, &who);
        let rate = s.rate;
        for kind in [TrackKind::Video, TrackKind::Audio, TrackKind::Subtitle] {
            let count = s.list(kind).len();
            ensure!(
                count <= MAX_TRACKS || !on("track.count"),
                "{}: it has {count} tracks of a kind, at most {MAX_TRACKS} are possible",
                who()
            );
            let mut lost: Vec<Displaced> = vec![];
            for (i, t) in s.list_mut(kind).iter_mut().enumerate() {
                let t = Arc::make_mut(t);
                let at = || format!("track {}{} of '{name}'", letter(kind), i + 1);
                let mut id = t.id;
                self.claim(&mut id, &at);
                t.id = id;
                if t.kind != kind && self.n.fix("track.kind", || format!("{}: was filed as another kind", at())) {
                    t.kind = kind;
                }
                self.track_values(t, &at);
                self.track(t, kind, rate, regrid, &at, &mut lost);
            }
            if !lost.is_empty() {
                self.recover(s, kind, lost, &who)?;
            }
        }
        self.mixer(s, &who);
        Ok(())
    }
    /// Buses, groups and sends, when the tracks have their ids.
    fn mixer(&mut self, s: &mut Sequence, who: &dyn Fn() -> String) {
        if !self.mixer_values(s, who) {
            return;
        }
        for b in s.buses.iter_mut().map(Arc::make_mut) {
            let name = short(&b.name);
            for e in &mut b.afx {
                let kind = short(&e.kind);
                self.claim(&mut e.id, &|| format!("effect '{kind}' of bus '{name}' of {}", who()));
            }
        }
        crate::mixing::repair(s, &mut |id| self.claim(id, &|| format!("a bus, group or send of {}", who())));
    }
    /// What a mixer holds; false = its connections are wrong and stay so.
    fn mixer_values(&mut self, s: &mut Sequence, who: &dyn Fn() -> String) -> bool {
        let wrong = crate::mixing::errors(s, MAX_ID);
        if !wrong.is_empty()
            && !self.n.fix("timeline.mixer", || format!("{}: {} connections of its mixer were impossible, they are gone", who(), wrong.len()))
            && self.n.judge.is_none()
        {
            return false;
        }
        for b in s.buses.iter_mut().map(Arc::make_mut) {
            let name = short(&b.name);
            let me = || format!("bus '{name}' of {}", who());
            cut(self.n, &mut b.name, NAME, &|| format!("a bus of {}", who()), "name");
            self.params(&mut b.audio, Some(schemas::track_audio()), &me);
            self.effect_values(&mut b.afx, schemas::audio_fx, &me);
        }
        for v in &mut s.vcas {
            cut(self.n, &mut v.name, NAME, &|| format!("a group of {}", who()), "name");
            self.params(&mut v.params, Some(schemas::vca()), who);
        }
        for f in &mut s.folders {
            cut(self.n, &mut f.name, NAME, &|| format!("a folder of {}", who()), "name");
        }
        for l in &mut s.linked {
            cut(self.n, &mut l.name, NAME, &|| format!("a link of strips of {}", who()), "name");
        }
        for t in s.audio.iter_mut().filter(|t| !t.feed.sends.is_empty()).map(Arc::make_mut) {
            t.feed.sends.iter_mut().for_each(|x| self.params(&mut x.params, Some(schemas::send()), who));
        }
        for b in s.buses.iter_mut().filter(|b| !b.feed.sends.is_empty()).map(Arc::make_mut) {
            b.feed.sends.iter_mut().for_each(|x| self.params(&mut x.params, Some(schemas::send()), who));
        }
        true
    }
    /// What a track has beside its clips.
    fn track_values(&mut self, t: &mut Track, at: &dyn Fn() -> String) {
        cut(self.n, &mut t.name, NAME, at, "name");
        cut(self.n, &mut t.language, NAME, at, "language");
        clamp(self.n, "track.height", &mut t.height, limits::TRACK_HEIGHT_IN_FILES.into(), at, "height");
        self.params(&mut t.audio, Some(schemas::track_audio()), at);
        self.params(&mut t.style, Some(schemas::title()), at);
        self.effects(&mut t.afx, schemas::audio_fx, at);
        self.effects(&mut t.fx, schemas::video_fx, at);
    }
    /// What a timeline has beside its tracks and its mixer.
    fn timeline_values(&mut self, s: &mut Sequence, who: &dyn Fn() -> String) {
        if !size_ok(s.width, s.height) {
            let to = near_size(s.width, s.height, (1920, 1080));
            if self
                .n
                .fix("timeline.size", || format!("{}: was {}x{}, it is {}x{} (16 to 16384, even)", who(), s.width, s.height, to.0, to.1))
            {
                (s.width, s.height) = to;
            }
        }
        if !RATES.contains(&s.sample_rate)
            && self.n.fix("timeline.sample_rate", || format!("{}: its sample rate was {}, it is 48000", who(), s.sample_rate))
        {
            s.sample_rate = 48000;
        }
        if let Some(p) = s.pixels {
            let to = p.mended(s.width);
            if to != s.pixels
                && self.n.fix("timeline.pixels", || match to {
                    Some(t) => format!("{}: its {} columns of {}x{} did not fit its width, they are {}", who(), p.columns, p.num, p.den, t.columns),
                    None => format!("{}: its pixels were {}x{} with {} columns, they are square", who(), p.num, p.den, p.columns),
                })
            {
                s.pixels = to;
            }
        }
        const OWN: &str = "timeline.settings";
        clamp(self.n, OWN, &mut s.scaling, (0, crate::schemas::FIT.len() as u8 - 1), who, "scaling");
        for (v, range, what) in [(&mut s.peak_nits, (1.0, 10_000.0), "display peak"), (&mut s.loudness, (-60.0, 0.0), "loudness target"), (&mut s.true_peak, (-24.0, 0.0), "true peak limit")] {
            if let Some(v) = v {
                clamp(self.n, OWN, v, range, who, what);
            }
        }
        if !s.output.is_empty() && !crate::colour_ids::known_space(&s.output) {
            name_known(self.n, "output colour space", &s.output);
        }
        clamp_time(self.n, "timeline.start", &mut s.start_tc, -MAX_T, MAX_T, who, "first timecode");
        if s.bin != 0
            && self.n.judge.is_none()
            && !self.bins.contains(&s.bin)
            && self.n.fix("bin.place", || format!("{}: its bin is not there, it lies outside", who()))
        {
            s.bin = 0;
        }
        marks(self.n, "timeline.marks", &mut s.mark_in, &mut s.mark_out, who);
        marks(self.n, "timeline.marks", &mut s.sound_in, &mut s.sound_out, who);
        for m in &mut s.markers {
            self.marker(m, "timeline.markers", Time::ZERO, who);
        }
        if !s.markers.is_sorted_by_key(|m| m.t) && self.n.fix("timeline.markers", || format!("{}: its markers were not in order", who())) {
            s.markers.sort_by_key(|m| (m.t, m.id));
        }
        if !comments_sound(s)
            && self.n.fix("timeline.comments", || format!("{}: comments stood at impossible times or had drawings that are none", who()))
        {
            mend_comments(s);
        }
        if !crate::drawn::guides_sound(s) && self.n.fix("timeline.guides", || format!("{}: guides that lie far outside were left out", who())) {
            crate::drawn::mend_guides(s);
        }
        if let Some(g) = &mut s.grade {
            self.grade(g, false, who);
        }
        self.params(&mut s.master, Some(schemas::track_audio()), who);
        self.params(&mut s.sizing, Some(schemas::output_sizing()), who);
        self.trims(&mut s.trims, who);
        self.effects(&mut s.master_fx, schemas::audio_fx, who);
        self.effects(&mut s.fx, schemas::video_fx, who);
    }
    /// What a clip or a timeline has for targets: values that do not move, one of every target.
    fn trims(&mut self, list: &mut Vec<Arc<crate::trims::Trim>>, who: &dyn Fn() -> String) {
        for t in list.iter_mut() {
            let mut x = crate::trims::Trim::clone(t);
            self.params(&mut x.params, Some(schemas::node()), who);
            self.params(&mut x.sizing, Some(schemas::output_sizing()), who);
            if x != **t {
                *t = Arc::new(x)
            }
        }
        let n = list.len();
        let sound = list.windows(2).all(|w| w[0].target < w[1].target) && list.iter().all(|t| !t.target.is_empty() && !t.params.any_animated() && !t.sizing.any_animated());
        if !sound && self.n.fix("trims", || format!("{}: trims that move, or are there twice, were left out", who())) {
            list.retain(|t| !t.target.is_empty() && !t.params.any_animated() && !t.sizing.any_animated());
            list.sort_by(|a, b| a.target.cmp(&b.target));
            list.dedup_by(|a, b| a.target == b.target);
            pn_base::logw!("model", "{} of {n} trims are left", list.len())
        }
    }
    fn marker(&mut self, m: &mut Marker, rule: &'static str, lo: Time, who: &dyn Fn() -> String) {
        let name = short(&m.name);
        let me = || format!("{}, marker '{name}'", who());
        let mut id = m.id;
        self.claim(&mut id, &me);
        m.id = id;
        self.part(|| format!("marker '{name}'"));
        clamp_time(self.n, rule, &mut m.t, lo, MAX_T, &me, "time");
        clamp_time(self.n, rule, &mut m.dur, Time::ZERO, MAX_T, &me, "length");
        cut(self.n, &mut m.name, NAME, &me, "name");
        cut(self.n, &mut m.note, TEXT, &me, "note");
        m.keywords.iter_mut().for_each(|k| cut(self.n, k, NAME, &me, "keyword"));
        if let Some(c) = &mut m.cue {
            cut(self.n, &mut c.character, NAME, &me, "character");
        }
        if let Some(c) = &mut m.chapter {
            cut(self.n, &mut c.title, NAME, &me, "title");
            clamp_time(self.n, rule, &mut c.thumb, -MAX_T, MAX_T, &me, "picture");
        }
        if !crate::drawn::shapes_sound(m) && self.n.fix("marker.shapes", || format!("{}: shapes that cannot be drawn were left out", me())) {
            m.shapes.retain(|x| x.problem().is_none());
            m.shapes.truncate(crate::drawn::MAX_SHAPES);
        }
        if rule == "clip.markers" && m.chapter.is_some() && self.n.fix("clip.chapters", || format!("{}: it was a chapter, which markers of clips are not", me())) {
            m.chapter = None;
        }
        if rule == "clip.markers" && m.cue.is_some() && self.n.fix("clip.cues", || format!("{}: it was a cue of ADR, which markers of clips are not", me())) {
            m.cue = None;
        }
        self.n.part = None;
    }
    /// Clips of one track: each put right, in order, without overlap. What does not fit goes to `lost`.
    fn track(&mut self, t: &mut Track, kind: TrackKind, rate: FrameRate, regrid: bool, at: &dyn Fn() -> String, lost: &mut Vec<Displaced>) {
        let mut late: Vec<Clip> = vec![];
        let mut keep = vec![true; t.clips.len()];
        for (i, c) in t.clips.iter_mut().enumerate() {
            let c = Arc::make_mut(c);
            let id = c.id;
            cut(self.n, &mut c.name, NAME, &|| format!("clip {id} on {}", at()), "name");
            let name = std::mem::take(&mut c.name);
            let me = || format!("clip {id} '{}' on {}", short(&name), at());
            self.clip(c, &me);
            let fit = self.time(c, kind, rate, regrid, &me);
            c.name = name;
            match fit {
                Fit::Good => {}
                // its length is a guess: the others come first
                Fit::Length => {
                    late.push(c.clone());
                    keep[i] = false;
                }
                Fit::Nowhere => {
                    lost.push(Displaced { c: c.clone(), place: false });
                    keep[i] = false;
                }
            }
        }
        if keep.contains(&false) {
            let mut k = keep.iter();
            t.clips.retain(|_| *k.next().unwrap_or(&true));
        }
        if !t.clips.is_sorted_by_key(|c| c.start) && self.n.fix("clip.order", || format!("{}: its clips were not in order", at())) {
            t.clips.sort_by_key(|c| c.start);
        }
        if t.clips.windows(2).any(|w| w[0].end() > w[1].start) {
            let mut end = Time::ZERO;
            for c in std::mem::take(&mut t.clips) {
                let id = c.id;
                if c.start < end
                    && self.n.fix("clip.overlap", || {
                        format!("clip {id} '{}' on {}: lay over the clip before it, it is on a track 'Recovered'", short(&c.name), at())
                    })
                {
                    lost.push(Displaced { c: Arc::unwrap_or_clone(c), place: true });
                    continue;
                }
                end = end.max(c.end());
                t.clips.push(c);
            }
        }
        for c in late {
            let i = t.clips.partition_point(|x| x.end() <= c.start);
            if t.clips.get(i).is_none_or(|x| x.start >= c.end()) {
                t.clips.insert(i, Arc::new(c));
            } else {
                self.n.fix("clip.overlap", || {
                    format!("clip {} '{}' on {}: does not fit there, it is on a track 'Recovered'", c.id, short(&c.name), at())
                });
                lost.push(Displaced { c, place: true });
            }
        }
    }
    /// Tracks 'Recovered' for clips that cannot lie where they were: as few as hold those that have a place; those that have none come
    /// behind everything, one after the other.
    fn recover(&mut self, s: &mut Sequence, kind: TrackKind, lost: Vec<Displaced>, who: &dyn Fn() -> String) -> Result<()> {
        let (mut placed, mut none): (Vec<Displaced>, Vec<Displaced>) = lost.into_iter().partition(|d| d.place);
        placed.sort_by_key(|d| d.c.start);
        let mut tracks: Vec<Vec<Clip>> = vec![];
        // the track that is free first
        let mut free: BinaryHeap<std::cmp::Reverse<(Time, usize)>> = BinaryHeap::new();
        for d in placed {
            let i = match free.peek() {
                Some(std::cmp::Reverse((end, i))) if *end <= d.c.start => {
                    let i = *i;
                    free.pop();
                    i
                }
                _ => {
                    tracks.push(vec![]);
                    tracks.len() - 1
                }
            };
            free.push(std::cmp::Reverse((d.c.end(), i)));
            tracks[i].push(d.c);
        }
        let fd = s.rate.frame_dur();
        let last = s.tracks().map(|t| t.end()).chain(tracks.iter().flatten().map(|c| c.end())).max().unwrap_or_default();
        let mut at = s.rate.from_frame(s.rate.to_frame(last + fd - Time(1)));
        if !none.is_empty() && tracks.is_empty() {
            tracks.push(vec![]);
        }
        for d in &mut none {
            d.c.start = at;
            at = s.rate.from_frame(s.rate.to_frame(d.c.end() + fd - Time(1)));
            ensure!(at <= END || !on("clip.place.full"), "{}: clips without a possible place do not fit behind the others", who());
            tracks[0].push(d.c.clone());
        }
        let all = s.list(kind).len() + tracks.len();
        ensure!(all <= MAX_TRACKS || !on("clip.overlap.many"), "{}: {} clips lie over each other", who(), tracks.len());
        for clips in tracks {
            let id = self.fresh();
            self.used.insert(id);
            let clips = clips.into_iter().map(Arc::new).collect();
            s.list_mut(kind).push(Arc::new(Track { id, kind, name: "Recovered".into(), clips, ..Default::default() }));
        }
        Ok(())
    }
    /// Everything of a clip but its place.
    fn clip(&mut self, c: &mut Clip, me: &dyn Fn() -> String) {
        let mut id = c.id;
        self.claim(&mut id, me);
        c.id = id;
        if let Some(m) = self.media.get(&c.media) {
            c.media = *m;
        }
        if let Some(q) = self.timelines.get(&c.sequence) {
            c.sequence = *q;
        }
        self.repaired(c);
        for id in [&mut c.comp].into_iter().chain(c.fx.iter_mut().map(|f| &mut f.comp)) {
            if let Some(n) = self.comps.get(id) {
                *id = *n
            }
        }
        for id in c.transition_comps_mut() {
            if let Some(n) = self.comps.get(id) {
                *id = *n
            }
        }
        if c.take as usize >= c.takes.len().max(1)
            && self.n.fix("clip.take", || format!("{}: showed take {} of {}, it shows the first", me(), c.take as u64 + 1, c.takes.len()))
        {
            c.take = 0;
        }
        if crate::rich::problem(&c.runs).is_some() {
            let odd = c.runs.iter().filter(|r| r.problem().is_some()).count() + c.runs.len().saturating_sub(crate::rich::MOST_RUNS);
            if self.n.fix("clip.runs", || format!("{}: {odd} of its looks of characters were impossible, they are gone", me())) {
                c.runs.retain(|r| r.problem().is_none());
                c.runs.truncate(crate::rich::MOST_RUNS);
            }
        }
        let odd = c.takes.iter().filter(|t| !take_sound(t)).count();
        if odd > 0 && self.n.fix("clip.take", || format!("{}: {odd} of its takes began or ran at impossible values", me())) {
            c.takes.iter_mut().filter(|t| !take_sound(t)).for_each(mend_take);
        }
        for (s, max, what) in [(&mut c.generator, NAME, "generator"), (&mut c.note, TEXT, "note"), (&mut c.shared, NAME, "version"), (&mut c.input.space, NAME, "colour space")] {
            cut(self.n, s, max, me, what);
        }
        c.takes.iter_mut().for_each(|t| cut(self.n, &mut t.input.space, NAME, me, "colour space"));
        crate::colour_ids::reading(c, &mut |what, id, _| name_known(self.n, what, id));
        if c.speed < 0.0 && self.n.fix("clip.speed", || format!("{}: its speed was {}, it runs backwards at {}", me(), c.speed, -c.speed)) {
            (c.speed, c.reverse) = (-c.speed, !c.reverse);
        }
        if c.speed == 0.0 && self.n.fix("clip.speed", || format!("{}: its speed was 0, it is 1", me())) {
            c.speed = 1.0;
        }
        clamp(self.n, "clip.speed", &mut c.speed, limits::SPEED.into(), me, "speed");
        clamp_time(self.n, "clip.source", &mut c.src_in, Time::ZERO, MAX_T, me, "source in");
        clamp_time(self.n, "clip.source", &mut c.key_origin, -MAX_T, MAX_T, me, "origin of keyframes");
        let odd = |p: &RemapPoint| p.t.abs() > MAX_T || p.src.0 < 0 || p.src > MAX_T;
        if (c.remap.iter().any(odd) || c.remap.windows(2).any(|w| w[0].t >= w[1].t))
            && self.n.fix("clip.ramp", || format!("{}: points of its speed ramp were impossible or not in order", me()))
        {
            c.remap.retain(|p| !odd(p));
            c.remap.sort_by_key(|p| p.t);
            c.remap.dedup_by_key(|p| p.t);
        }
        if c.remap.iter().any(|p| !p.ease_sound()) && self.n.fix("clip.ramp", || format!("{}: curves of its speed ramp were impossible, they are the usual ones", me())) {
            c.remap.iter_mut().filter(|p| !p.ease_sound()).for_each(|p| p.ease = crate::EASE_DEFAULT);
        }
        for t in [&mut c.head, &mut c.tail] {
            let Some(x) = t else { continue };
            cut(self.n, &mut x.kind, NAME, me, "transition");
            clamp(self.n, "clip.transition", &mut x.align, limits::ALIGN.into(), me, "place of its transition");
            let kind = schemas::transition(&x.kind);
            self.params(&mut x.params, kind, me);
            if (x.dur.0 <= 0 || x.dur > END)
                && self.n.fix("clip.transition", || format!("{}: its transition had no possible length, it is gone", me()))
            {
                *t = None;
            }
        }
        for m in &mut c.markers {
            self.marker(m, "clip.markers", -MAX_T, me);
        }
        if c.group != 0
            && self.n.judge.is_none()
            && !self.groups.contains(&c.group)
            && self.n.fix("clip.group", || format!("{}: its grade group is not there, it is in none", me()))
        {
            c.group = 0;
        }
        self.params(&mut c.video, Some(schemas::clip_video()), me);
        self.params(&mut c.audio, Some(schemas::clip_audio()), me);
        let own = if c.kind == ClipKind::Title { Some(schemas::title()) } else { schemas::generator(&c.generator) };
        self.params(&mut c.gen_params, own, me);
        self.effects(&mut c.fx, schemas::video_fx, me);
        self.effects(&mut c.afx, schemas::audio_fx, me);
        if let Some(g) = &mut c.grade {
            self.grade(g, true, me);
        }
        for g in &mut c.versions {
            self.grade(g, false, me);
        }
        self.trims(&mut c.trims, me);
        if let Some(x) = &mut c.stabilization {
            let ms = if let StabReadout::Ms(v) = x.readout { v } else { 0.0 };
            let odd = !(0..=COUNT).contains(&x.first)
                || !(x.first..=COUNT).contains(&x.last)
                || !(limits::STAB_SMOOTH_IN_FILES[0] as f64..=limits::STAB_SMOOTH_IN_FILES[1] as f64).contains(&x.smooth)
                || !(limits::STAB_ZOOM_IN_FILES[0] as f64..=limits::STAB_ZOOM_IN_FILES[1] as f64).contains(&x.max_zoom)
                || !(0.0..=1000.0).contains(&ms);
            if odd
                && self
                    .n
                    .fix("clip.stabilise", || format!("{}: settings of its stabilisation were impossible, they are the usual ones", me()))
            {
                c.stabilization = Some(Box::new(Stabilize {
                    first: x.first.clamp(0, COUNT),
                    last: x.last.clamp(x.first.clamp(0, COUNT), COUNT),
                    ..Default::default()
                }));
            }
        }
    }
    /// The place of a clip and its length.
    fn time(&mut self, c: &mut Clip, kind: TrackKind, rate: FrameRate, regrid: bool, me: &dyn Fn() -> String) -> Fit {
        let fd = rate.frame_dur();
        if !regrid && placed(c, kind, rate) {
            return Fit::Good;
        }
        // the last frame border of a timeline
        let limit = if fd.0 > 0 { rate.snap_down(END) } else { END };
        let mut fit = Fit::Good;
        let start = c.start;
        if c.dur.0 <= 0 || c.dur > END {
            let to = if c.dur.0 <= 0 { fd } else { (END - start.clamp(Time::ZERO, END)).max(fd) };
            if self.n.fix("clip.length", || format!("{}: its length was {}, it is {}", me(), secs(c.dur), to.clock())) {
                (c.dur, fit) = (to, Fit::Length);
            }
        }
        if start.0 == i64::MIN
            && self
                .n
                .fix("clip.place", || format!("{}: its start is not in the file; it is behind everything, on a track 'Recovered'", me()))
        {
            return Fit::Nowhere;
        }
        if (start.0 < 0 && c.end().0 <= 0 || start > limit - fd)
            && self.n.fix("clip.place", || {
                format!("{}: began at {}, where nothing can lie; it is behind everything, on a track 'Recovered'", me(), secs(start))
            })
        {
            return Fit::Nowhere;
        }
        if c.start.0 < 0 && self.n.fix("clip.place", || format!("{}: began at {}, what lay before 0 is cut off", me(), secs(start))) {
            let d = -c.start;
            trim_head(c, d, &Src::default());
        }
        if c.end() > END
            && self.n.fix("clip.place", || format!("{}: reached to {}, it ends at the limit of a timeline", me(), secs(c.end())))
        {
            (c.dur, fit) = (END - c.start, Fit::Length);
        }
        if kind != TrackKind::Audio && rate.num > 0 && fd.0 > 0 && (c.start.0 % fd.0 != 0 || c.dur.0 % fd.0 != 0) {
            let a = rate.snap(c.start);
            let d = (rate.snap(c.end()).min(limit) - a).max(fd);
            if regrid || self.n.fix("clip.grid", || format!("{}: lay between two frames, it begins at {}", me(), a.clock())) {
                (c.start, c.dur) = (a, d);
            }
        }
        let mut n = c.fades_alone();
        if !n.fit_fades() && self.n.fix("clip.fades", || format!("{}: its fades did not fit, they are {} and {}", me(), n.fade_in.clock(), n.fade_out.clock())) {
            c.set_fades([(n.fade_in, n.fade_in_part), (n.fade_out, n.fade_out_part)]);
            c.life = n.life;
        }
        fit
    }
    fn effects(&mut self, l: &mut [Effect], schema: fn(&str) -> Option<&'static crate::params::ParamSchema>, who: &dyn Fn() -> String) {
        for e in l.iter_mut() {
            let kind = short(&e.kind);
            self.claim(&mut e.id, &|| format!("effect '{kind}' of {}", who()));
        }
        self.effect_values(l, schema, who);
    }
    fn effect_values(&mut self, l: &mut [Effect], schema: fn(&str) -> Option<&'static crate::params::ParamSchema>, who: &dyn Fn() -> String) {
        for e in l {
            cut(self.n, &mut e.kind, NAME, &|| format!("an effect of {}", who()), "type");
            e.light = e.light.filter(|l| l.is_sound());
            let Effect { kind, params, mask_params, .. } = e;
            self.part(|| format!("effect '{}'", short(kind)));
            let me = || format!("effect '{}' of {}", short(kind), who());
            self.params(params, schema(kind), &me);
            self.params(mask_params, Some(schemas::window()), &me);
            self.n.part = None;
        }
    }
    fn params(&mut self, set: &mut crate::params::ParamSet, s: Option<&crate::params::ParamSchema>, who: &dyn Fn() -> String) {
        if set.is_empty() {
            return;
        }
        let n = &mut *self.n;
        settle_params(n, set, s.filter(|_| self.known), who);
    }
    /// `own`: the ids of its nodes are its own in the project (other copies of a grade share them).
    fn grade(&mut self, g: &mut Arc<Grade>, own: bool, who: &dyn Fn() -> String) {
        let g = Arc::make_mut(g);
        cut(self.n, &mut g.name, NAME, who, "grade's name");
        pipeline(self.n, &mut g.pipeline, who);
        let mut here: HashSet<Id> = HashSet::with_capacity_and_hasher(g.nodes.len(), Default::default());
        let mut renamed: HashMap<Id, Id> = HashMap::default();
        for n in &mut g.nodes {
            let old = n.id;
            self.part(|| format!("node {old}"));
            cut(self.n, &mut n.label, NAME, &|| format!("node {old} of {}", who()), "label");
            let label = std::mem::take(&mut n.label);
            let me =
                || format!("node {old}{} of {}", if label.is_empty() { String::new() } else { format!(" '{}'", short(&label)) }, who());
            let first = here.insert(old);
            let mut id = n.id;
            if own {
                self.claim(&mut id, &me);
            } else if old == 0 || old >= MAX_ID || !first {
                let new = self.next;
                if self.n.fix("id", || format!("{}: another node has its id, it has {new}", me())) {
                    id = self.fresh();
                }
            }
            if id != old {
                here.insert(id);
                // what reads the first node of that name keeps reading it
                if first && old != 0 {
                    renamed.insert(old, id);
                }
                n.id = id;
            }
            let mut windows: HashSet<Id> = HashSet::default();
            for w in &mut n.windows {
                let mut id = w.id;
                if own {
                    self.claim(&mut id, &|| format!("window of {}", me()));
                } else if id == 0 || id >= MAX_ID || !windows.insert(id) {
                    let new = self.next;
                    if self.n.fix("id", || format!("window of {}: had no id of its own, it has {new}", me())) {
                        id = self.fresh();
                        windows.insert(id);
                    }
                }
                w.id = id;
                cut(self.n, &mut w.name, NAME, &me, "window's name");
                self.window(w, &me);
            }
            for (s, what) in [(&mut n.lut, "LUT"), (&mut n.fx, "effect")] {
                cut(self.n, s, NAME, &me, what);
            }
            clamp(self.n, "grade.values", &mut n.lut_mix, limits::MIX.into(), &me, "mix of its LUT");
            let [x, y] = &mut n.pos;
            clamp(self.n, "grade.values", x, limits::GRAPH.into(), &me, "place in the graph");
            clamp(self.n, "grade.values", y, limits::GRAPH.into(), &me, "place in the graph");
            if n.warp.iter().any(|w| !w.from.iter().chain(&w.to).all(|x| (-4.0..=4.0).contains(x)) || !(0.0..=4.0).contains(&w.range))
                && self.n.fix("grade.values", || format!("{}: points of its warp were impossible", me()))
            {
                for w in &mut n.warp {
                    w.from.iter_mut().chain(&mut w.to).for_each(|x| *x = if x.is_finite() { x.clamp(-4.0, 4.0) } else { 0.0 });
                    w.range = if w.range.is_finite() { w.range.clamp(0.0, 4.0) } else { 0.25 }
                }
            }
            if n.warp.len() > MAX_WARP && self.n.fix("grade.values", || format!("{}: its warp had {} points, it has {MAX_WARP}", me(), n.warp.len())) {
                n.warp.truncate(MAX_WARP)
            }
            if n.shapes.len() > crate::shapes::MOST && self.n.fix("grade.values", || format!("{}: more curves than keys can be", me())) {
                n.shapes.truncate(crate::shapes::MOST)
            }
            let Node { curves, shapes, .. } = &mut *n;
            for of in std::iter::once(curves).chain(shapes) {
                for k in CURVE_KINDS {
                    let c = of.get_mut(k);
                    if c.iter().flatten().any(|x| !POINTS.contains(x))
                        && self.n.fix("grade.values", || format!("{}: points of a curve were impossible", me()))
                    {
                        c.iter_mut().flatten().for_each(|x| *x = if x.is_finite() { x.clamp(limits::POINT[0], limits::POINT[1]) } else { 0.0 });
                    }
                    if c.windows(2).any(|w| w[0][0] > w[1][0])
                        && self.n.fix("grade.values", || format!("{}: points of a curve were not in order", me()))
                    {
                        c.sort_by(|a, b| a[0].total_cmp(&b[0]));
                    }
                }
            }
            let s = n.schema();
            self.params(&mut n.params, Some(s), &me);
            let most = max_inputs(n.kind);
            if n.inputs.len() > most && self.n.fix("grade.wires", || format!("{}: had {} inputs, it has {most}", me(), n.inputs.len())) {
                n.inputs.truncate(most);
            }
            n.label = label;
            self.n.part = None;
        }
        // wires to what is not there
        let wire = |id: &mut Id, what: &dyn Fn() -> String, n: &mut Notes| {
            if let Some(x) = renamed.get(id) {
                *id = *x;
            }
            if *id != 0
                && !here.contains(id)
                && n.fix("grade.wires", || format!("{}: {} was connected to node {id}, which is not there", who(), what()))
            {
                *id = 0;
            }
        };
        for n in &mut g.nodes {
            let id = n.id;
            n.inputs.iter_mut().for_each(|i| wire(i, &|| format!("node {id}"), self.n));
            wire(&mut n.key_in, &|| format!("the key of node {id}"), self.n);
            wire(&mut n.inside, &|| format!("node {id} as what it stands inside"), self.n);
            wire(&mut n.output, &|| format!("what comes out of node {id}"), self.n);
        }
        wire(&mut g.output, &|| "the output".into(), self.n);
        for l in &mut g.layers {
            wire(l, &|| "a layer".into(), self.n);
        }
        g.layers.retain(|l| *l != 0);
        if !crate::edit::compound::errors(g).is_empty() {
            let mut x = g.clone();
            let lines = crate::edit::compound::mend(&mut x);
            if self.n.fix("grade.compound", || format!("{}: {}", who(), lines.join("; "))) {
                *g = x;
            }
        }
        self.circles(g, who);
    }
    /// Cuts the wires that close a circle, each once, in the order of the nodes.
    fn circles(&mut self, g: &mut Grade, who: &dyn Fn() -> String) {
        // nearly every graph: each node reads what stands before it
        let early = |i: usize, id: &Id| *id == 0 || g.nodes[..i].iter().any(|n| n.id == *id);
        if g.nodes.len() <= 32 && g.nodes.iter().enumerate().all(|(i, n)| n.inputs.iter().chain([&n.key_in]).all(|id| early(i, id))) {
            return;
        }
        let at: HashMap<Id, usize> = g.nodes.iter().enumerate().map(|(i, n)| (n.id, i)).collect();
        let deps: Vec<Vec<Option<usize>>> =
            g.nodes.iter().map(|n| n.inputs.iter().chain([&n.key_in]).map(|id| at.get(id).copied()).collect()).collect();
        let mut state = vec![0u8; g.nodes.len()];
        let mut cuts: Vec<(usize, usize)> = vec![];
        for root in 0..g.nodes.len() {
            if state[root] != 0 {
                continue;
            }
            state[root] = 1;
            let mut stack = vec![(root, 0)];
            while let Some((i, k)) = stack.last_mut() {
                let Some(d) = deps[*i].get(*k) else {
                    state[*i] = 2;
                    stack.pop();
                    continue;
                };
                *k += 1;
                match d {
                    Some(d) if state[*d] == 0 => {
                        state[*d] = 1;
                        stack.push((*d, 0));
                    }
                    Some(d) if state[*d] == 1 => cuts.push((*i, *k - 1)),
                    _ => {}
                }
            }
        }
        for (i, k) in cuts {
            let n = &mut g.nodes[i];
            if self.n.fix("grade.circle", || format!("{}: node {} read itself, that connection is cut", who(), n.id)) {
                match n.inputs.get_mut(k) {
                    Some(x) => *x = 0,
                    None => n.key_in = 0,
                }
            }
        }
    }
    fn window(&mut self, w: &mut Window, who: &dyn Fn() -> String) {
        let id = w.id;
        let me = || format!("window {id} of {}", who());
        if w.kind == WindowType::Unknown {
            return;
        }
        if !(0.0..=1000.0).contains(&w.on_picture) && self.n.fix("grade.values", || format!("{}: its outline was impossible", me())) {
            w.on_picture = 0.0
        }
        let Window { points, shapes, .. } = &mut *w;
        if points.iter().chain(shapes.iter().flatten()).flatten().any(|x| !POINTS.contains(x))
            && self.n.fix("grade.values", || format!("{}: its outline was impossible", me()))
        {
            points.iter_mut().chain(shapes.iter_mut().flatten()).flatten().for_each(|x| *x = if x.is_finite() { x.clamp(limits::POINT[0], limits::POINT[1]) } else { 0.0 });
        }
        if w.shapes.len() > crate::shapes::MOST && self.n.fix("grade.values", || format!("{}: more outlines than keys can be", me())) {
            w.shapes.truncate(crate::shapes::MOST)
        }
        let bad = |s: &Arc<MaskStroke>| {
            !(0.0..=4.0).contains(&s.radius) || !(0.0..=1.0).contains(&s.soft) || !(0.0..=1.0).contains(&s.flow) || s.points.len() > MaskStroke::POINTS || s.points.iter().flatten().any(|x| !POINTS.contains(x)) || !(s.press.is_empty() || s.press.len() == s.points.len()) || s.press.iter().any(|x| !(0.0..=1.0).contains(x)) || s.first > s.last || !(0..=COUNT).contains(&s.frame) || !(0..=COUNT).contains(&s.first) || !(0..=COUNT).contains(&s.last)
        };
        if (w.paint.len() > MaskStroke::MOST || w.paint.iter().any(bad)) && self.n.fix("grade.values", || format!("{}: strokes over its mask were impossible", me())) {
            w.paint.retain(|s| !bad(s));
            w.paint.truncate(MaskStroke::MOST)
        }
        if let Some(o) = &mut w.outline {
            let odd = !(0..=COUNT).contains(&o.first)
                // one that is open at its end has no last frame: 0 to -1 (`pn_vision::mask::open`)
                || !(o.first - 1..=COUNT).contains(&o.last)
                || !(0..=COUNT).contains(&o.frame)
                || o.size > 16384
                || o.at.iter().chain(o.who.iter().map(|w| &w.1)).flatten().any(|x| !(-10.0..=10.0).contains(x));
            if odd && self.n.fix("grade.values", || format!("{}: what it follows was impossible", me())) {
                (o.first, o.frame, o.size) = (o.first.clamp(0, COUNT), o.frame.clamp(0, COUNT), o.size.min(16384));
                o.last = o.last.clamp(o.first - 1, COUNT);
                o.at = o.at.filter(|a| a.iter().all(|x| (-10.0..=10.0).contains(x)));
                o.who.retain(|w| w.1.iter().all(|x| (-10.0..=10.0).contains(x)));
            }
        }
        self.params(&mut w.params, Some(schemas::window()), &me);
    }

    // -------------------------------------------------------------- references
    /// Placeholders for media and timelines that clips need and the file lacks.
    fn references(&mut self, p: &mut Project) {
        let mut media: BTreeMap<Id, (Id, String, usize)> = BTreeMap::new();
        let mut lines: BTreeMap<Id, (Id, Sequence, usize)> = BTreeMap::new();
        // (of all of them: while a file is opened, those that are read later are passed over, and are there all the same: `timelines::opening`)
        let there: HashSet<Id> = p.sequences.all_keys().copied().collect();
        for s in p.sequences.values_mut() {
            let lacks =
                |c: &Clip| c.kind == ClipKind::Media && !p.media.contains_key(&c.media) || c.is_nested() && !there.contains(&c.sequence);
            if !s.tracks().any(|t| t.clips.iter().any(|c| lacks(c))) {
                continue;
            }
            let s = Arc::make_mut(s);
            let (rate, size) = (s.rate, (s.width, s.height));
            for t in s.tracks_mut().map(Arc::make_mut) {
                for c in t.clips.iter_mut().filter(|c| lacks(c)) {
                    let c = Arc::make_mut(c);
                    if c.kind == ClipKind::Media {
                        let e = media.entry(c.media).or_insert((0, c.name.clone(), 0));
                        e.2 += 1;
                        if e.0 == 0 {
                            e.0 = c.media;
                            self.claim_quietly(&mut e.0);
                        }
                        if on("clip.media") {
                            c.media = e.0;
                        }
                    } else {
                        let e = lines.entry(c.sequence).or_insert_with(|| {
                            let name = format!("Missing: {}", c.name);
                            (0, Sequence { name, rate, width: size.0, height: size.1, ..Default::default() }, 0)
                        });
                        e.2 += 1;
                        if e.0 == 0 {
                            e.0 = c.sequence;
                            self.claim_quietly(&mut e.0);
                        }
                        if on("clip.timeline") {
                            c.sequence = e.0;
                        }
                    }
                }
            }
        }
        for (old, (id, name, n)) in media {
            if self.n.fix("clip.media", || {
                format!("media {old} is not in the file: {n} clip(s) such as '{}' use media {id}, which is offline", short(&name))
            }) {
                p.media.insert(id, Arc::new(MediaItem { id, name, offline: true, ..Default::default() }));
            }
        }
        let mut graphs: BTreeMap<Id, (Id, String, usize)> = BTreeMap::new();
        for s in p.sequences.values_mut() {
            let lacks = |c: &Clip| {
                (c.kind == ClipKind::Comp && !p.comps.contains_key(&c.comp))
                    || c.fx.iter().any(|f| f.composed() && !p.comps.contains_key(&f.comp))
                    || c.transition_comps().any(|i| !p.comps.contains_key(&i))
            };
            if !s.tracks().any(|t| t.clips.iter().any(|c| lacks(c))) {
                continue;
            }
            for t in Arc::make_mut(s).tracks_mut().map(Arc::make_mut) {
                for c in t.clips.iter_mut().filter(|c| lacks(c)).map(Arc::make_mut) {
                    let (own, name) = (c.kind == ClipKind::Comp, c.name.clone());
                    let (own_comp, fx, ends) = (&mut c.comp, &mut c.fx, c.head.iter_mut().chain(&mut c.tail));
                    let used = own.then_some(own_comp).into_iter().chain(fx.iter_mut().filter(|f| f.composed()).map(|f| &mut f.comp)).chain(ends.map(|t| &mut t.comp).filter(|i| **i != 0));
                    for id in used.filter(|id| !p.comps.contains_key(id)) {
                        let e = graphs.entry(*id).or_insert((0, name.clone(), 0));
                        e.2 += 1;
                        if e.0 == 0 {
                            e.0 = *id;
                            self.claim_quietly(&mut e.0);
                        }
                        if on("clip.comp") {
                            *id = e.0;
                        }
                    }
                }
            }
        }
        for (old, (id, name, n)) in graphs {
            if self.n.fix("clip.comp", || {
                format!("composition {old} is not in the file: {n} clip(s) or effect(s) such as of '{}' use the empty composition {id}", short(&name))
            }) {
                p.comps.insert(id, Arc::new(crate::comp::Comp { id, name: format!("Missing: {name}"), ..Default::default() }));
            }
        }
        for (old, (id, s, n)) in lines {
            if self.n.fix("clip.timeline", || {
                format!("timeline {old} is not in the file: {n} clip(s) use the empty timeline {id} '{}'", short(&s.name))
            }) {
                p.sequences.insert(id, Arc::new(Sequence { id, ..s }));
            }
        }
        // (a version before 8 does not know pairs: the right recording is one that nothing uses there, and may be removed)
        let eyes: Vec<(Id, Id)> = p.media.values().filter_map(|m| m.decode.right_eye.filter(|e| !p.media.contains_key(&e.media)).map(|e| (m.id, e.media))).collect();
        for (left, right) in eyes {
            let Some(m) = p.media.get_mut(&left) else { continue };
            let name = short(&m.name);
            if self.n.fix("media.eye", || {
                format!("media {left} '{name}': its right eye, media {right}, is not in the project (a version before 8, 0.4, does not know pairs and may have removed it there): this recording is shown in both eyes")
            }) {
                Arc::make_mut(m).decode.right_eye = None
            }
        }
    }
    /// The recordings whose samples were made anew got another id.
    fn repaired(&self, c: &mut Clip) {
        if crate::samples::has(&c.afx) && !(self.media.is_empty() && self.timelines.is_empty()) {
            let to = |map: &HashMap<Id, Id>, i: Id| Some(map.get(&i).copied().unwrap_or(i));
            crate::samples::renamed(&mut c.afx, &mut |i| to(&self.media, i), &mut |i| to(&self.timelines, i));
        }
    }
    /// What else names media and timelines that got another id: takes, sounds beside pictures, what media were rendered from, compositions,
    /// timelines that follow others.
    fn elsewhere(&mut self, p: &mut Project) {
        if self.media.is_empty() && self.timelines.is_empty() {
            return;
        }
        let to = |map: &HashMap<Id, Id>, id: &mut Id| {
            if let Some(n) = map.get(id) {
                *id = *n
            }
        };
        let clip = |c: &mut Clip| {
            for t in &mut c.takes {
                to(&self.media, &mut t.media);
                to(&self.timelines, &mut t.sequence);
            }
            crate::transition::map_pictures(c, &mut |i| Some(self.media.get(&i).copied().unwrap_or(i)));
        };
        for s in p.sequences.values_mut() {
            let names = |c: &Clip| !c.takes.is_empty() || crate::transition::pictures(c).next().is_some();
            if s.tracks().any(|t| t.clips.iter().any(|c| names(c))) {
                for t in Arc::make_mut(s).tracks_mut().map(Arc::make_mut) {
                    t.clips.iter_mut().filter(|c| names(c)).for_each(|c| clip(Arc::make_mut(c)));
                }
            }
        }
        for m in p.media.values_mut().filter(|m| m.original.is_some() || m.photo.is_some() || !m.synced.is_empty() || !m.mattes.is_empty() || m.decode.right_eye.is_some()) {
            let m = Arc::make_mut(m);
            m.synced.iter_mut().for_each(|s| to(&self.media, &mut s.media));
            m.mattes.iter_mut().for_each(|s| to(&self.media, &mut s.media));
            m.decode.right_eye.iter_mut().for_each(|e| to(&self.media, &mut e.media));
            for c in m.original.iter_mut().chain(&mut m.photo) {
                let c = Arc::make_mut(c);
                to(&self.media, &mut c.media);
                to(&self.timelines, &mut c.sequence);
                self.repaired(c);
                clip(c);
            }
        }
        for g in p.comps.values_mut() {
            every_node(Arc::make_mut(g), &mut |n| {
                to(&self.media, &mut n.media);
                to(&self.timelines, &mut n.sequence);
            });
        }
        if !p.story.variants.is_empty() {
            let s = Arc::make_mut(&mut p.story);
            s.variants = std::mem::take(&mut s.variants)
                .into_iter()
                .map(|(mut k, mut v)| {
                    to(&self.timelines, &mut k);
                    to(&self.timelines, &mut v.master);
                    for c in v.made.values_mut().map(Arc::make_mut) {
                        to(&self.media, &mut c.media);
                        to(&self.timelines, &mut c.sequence);
                        self.repaired(c);
                        clip(c);
                    }
                    (k, v)
                })
                .collect();
        }
    }
    /// Parameters that follow themselves, through others, published parameters or compositions.
    fn expressions(&mut self, p: &mut Project) {
        if on("param.links") {
            for (o, id, _) in crate::links::break_circles(p) {
                self.n.fix("param.links", || format!("{}: {id} followed itself through a link, its own value stands again", whose(p, o)));
            }
        }
    }
    fn claim_quietly(&mut self, id: &mut Id) {
        if *id == 0 || *id >= MAX_ID || !self.used.insert(*id) {
            *id = self.fresh();
            self.used.insert(*id);
        }
    }
    /// No timeline contains itself, and none lies too deep: clips that close a circle show an empty timeline instead.
    fn loops(&mut self, p: &mut Project) -> Result<()> {
        // a timeline lies in another one also when a composition there loads it
        let loads: HashMap<Id, Vec<Id>> = p.comps.iter().map(|(k, c)| (*k, c.sources().1.into_iter().collect())).collect();
        let inner: BTreeMap<Id, Vec<Id>> = p
            .sequences
            .iter()
            .map(|(id, s)| {
                let mut v: Vec<Id> = s.tracks().flat_map(|t| &t.clips).filter(|c| c.is_nested()).map(|c| c.sequence).collect();
                let graphs: std::collections::BTreeSet<Id> = s.tracks().flat_map(|t| &t.clips).flat_map(|c| comps_of(c)).collect();
                v.extend(graphs.iter().filter_map(|g| loads.get(g)).flatten());
                v.sort_unstable();
                v.dedup();
                (*id, v)
            })
            .collect();
        let (mut open, mut depth): (HashSet<Id>, HashMap<Id, usize>) = Default::default();
        let mut back: Vec<(Id, Id)> = vec![];
        for root in inner.keys() {
            if depth.contains_key(root) {
                continue;
            }
            open.insert(*root);
            let mut stack = vec![(*root, 0usize)];
            while let Some((id, k)) = stack.last_mut() {
                let list = inner.get(id).map_or(&[][..], |v| v);
                let Some(x) = list.get(*k) else {
                    let d = list.iter().filter_map(|x| depth.get(x)).map(|d| d + 1).max().unwrap_or(0);
                    depth.insert(*id, d);
                    open.remove(id);
                    stack.pop();
                    continue;
                };
                *k += 1;
                if open.contains(x) {
                    back.push((*id, *x));
                } else if !depth.contains_key(x) && inner.contains_key(x) {
                    open.insert(*x);
                    stack.push((*x, 0));
                }
            }
        }
        let deep: Vec<(&Id, &usize)> = depth.iter().filter(|d| *d.1 > MAX_NESTING).collect();
        if let Some((id, d)) = deep.iter().max_by_key(|d| d.1).filter(|d| *d.1 > MAX_DEPTH && on("clip.deep")) {
            let name = p.sequences.get(id).map_or(String::new(), |s| short(&s.name));
            bail!("timeline {id} '{name}': timelines lie in each other {d} deep below it, at most {MAX_DEPTH} can be opened");
        }
        let mut empty: BTreeMap<Id, Id> = BTreeMap::new();
        for (from, to) in back {
            let Some(s) = p.sequences.get(&from).cloned() else { continue };
            let what = p.sequences.get(&to).map_or(String::new(), |s| short(&s.name));
            if !self.n.fix("clip.loop", || {
                format!("timeline {from} '{}': contained itself through '{what}'; those clips show an empty timeline", short(&s.name))
            }) {
                continue;
            }
            let id = *empty.entry(to).or_insert_with(|| {
                self.next += 1;
                self.used.insert(self.next - 1);
                self.next - 1
            });
            let (rate, width, height) = (s.rate, s.width, s.height);
            p.sequences
                .entry(id)
                .or_insert_with(|| Arc::new(Sequence { id, name: format!("Missing: {what}"), rate, width, height, ..Default::default() }));
            if let Some(s) = p.sequences.get_mut(&from) {
                for t in Arc::make_mut(s).tracks_mut().map(Arc::make_mut) {
                    for c in t.clips.iter_mut().filter(|c| c.is_nested() && c.sequence == to) {
                        Arc::make_mut(c).sequence = id;
                    }
                }
            }
            let graphs: std::collections::BTreeSet<Id> = s.tracks().flat_map(|t| &t.clips).flat_map(|c| comps_of(c)).collect();
            for g in graphs.iter().filter(|g| loads.get(g).is_some_and(|l| l.contains(&to))) {
                if let Some(c) = p.comps.get_mut(g) {
                    every_node(Arc::make_mut(c), &mut |n| if n.sequence == to { n.sequence = id });
                }
            }
        }
        Ok(())
    }
    fn angles(&mut self, p: &mut Project) {
        let count: HashMap<Id, [u32; 2]> = p.sequences.iter().map(|(id, s)| (*id, [s.video.len() as u32, s.audio.len() as u32])).collect();
        for s in p.sequences.values_mut() {
            for kind in [TrackKind::Video, TrackKind::Audio] {
                let last = |c: &Clip| count.get(&c.sequence).map_or(u32::MAX, |n| n[(kind == TrackKind::Audio) as usize].saturating_sub(1));
                let wrong = |c: &Clip| c.kind == ClipKind::Multicam && c.angle > last(c);
                if !s.list(kind).iter().any(|t| t.clips.iter().any(|c| wrong(c))) {
                    continue;
                }
                for t in Arc::make_mut(s).list_mut(kind).iter_mut().map(Arc::make_mut) {
                    for c in t.clips.iter_mut().filter(|c| wrong(c)) {
                        let to = last(c);
                        if self.n.fix("clip.angle", || {
                            format!(
                                "clip {} '{}': showed angle {}, the last one is {}",
                                c.id,
                                short(&c.name),
                                c.angle as u64 + 1,
                                to as u64 + 1
                            )
                        }) {
                            Arc::make_mut(c).angle = to;
                        }
                    }
                }
            }
        }
    }
    /// A link belongs to one timeline and joins at least two clips (on a locked track one may be left alone: nothing changes there).
    fn links(&mut self, p: &mut Project) {
        let mut home: HashMap<Id, Id> = HashMap::default();
        for (q, s) in &mut p.sequences {
            let mut n: HashMap<Id, usize> = HashMap::default();
            s.tracks().flat_map(|t| &t.clips).for_each(|c| *n.entry(c.link).or_default() += 1);
            n.remove(&0);
            let mut to: BTreeMap<Id, Id> = BTreeMap::new();
            for link in n.keys() {
                if *link >= MAX_ID || *home.entry(*link).or_insert(*q) != *q {
                    to.insert(*link, 0);
                }
            }
            for id in to.values_mut() {
                *id = self.fresh();
            }
            let alone = |c: &Clip, locked: bool| c.link != 0 && n[&c.link] < 2 && !locked;
            // what they were linked to was in the file once: how much of it, and of what
            for kind in [TrackKind::Audio, TrackKind::Video] {
                let left = || s.list(kind).iter().flat_map(|t| t.clips.iter().filter(|c| alone(c, t.locked)));
                let count = left().count();
                if count > 0 {
                    let mut names: Vec<String> = vec![];
                    for c in left() {
                        let x = format!("'{}'", short(&c.name));
                        if !names.contains(&x) && names.len() < 4 {
                            names.push(x);
                        }
                    }
                    let (tl, of) = (short(&s.name), names.join(", "));
                    self.n.fix("timeline.lost", || match kind {
                        TrackKind::Audio => {
                            format!("timeline {q} '{tl}': {count} picture clip(s) that sound is linked to are not in the file, of {of}")
                        }
                        _ => format!("timeline {q} '{tl}': {count} sound clip(s) that pictures are linked to are not in the file, of {of}"),
                    });
                }
            }
            let moved = |c: &Clip| to.contains_key(&c.link);
            if !s.tracks().any(|t| t.clips.iter().any(|c| alone(c, t.locked) || moved(c))) {
                continue;
            }
            let name = short(&s.name);
            for t in Arc::make_mut(s).tracks_mut().map(Arc::make_mut) {
                let locked = t.locked;
                for c in t.clips.iter_mut().filter(|c| alone(c, locked) || moved(c)) {
                    let c = Arc::make_mut(c);
                    let (id, what) = (c.id, short(&c.name));
                    if alone(c, locked) {
                        if self
                            .n
                            .fix("clip.link", || format!("clip {id} '{what}' of '{name}': its linked clip is not there, it is unlinked"))
                        {
                            c.link = 0;
                        }
                    } else if self.n.fix("clip.link", || {
                        format!("clip {id} '{what}' of '{name}': was linked to another timeline, it is linked here only")
                    }) {
                        c.link = to[&c.link];
                        home.insert(c.link, *q);
                    }
                }
            }
        }
    }
    fn active(&mut self, p: &mut Project) {
        if p.sequences.contains_key(&p.active_sequence) || p.active_sequence == 0 && p.sequences.is_empty() {
            return;
        }
        let to = p.sequences.keys().next().copied().unwrap_or(0);
        let name = p.sequences.get(&to).map_or(String::new(), |s| short(&s.name));
        let said = if to == 0 {
            "there is no timeline to open".into()
        } else {
            format!("'{name}' is the open timeline: the one that was is not there")
        };
        if self.n.fix("project.active", || said) {
            p.active_sequence = to;
        }
    }
    /// Transitions that do not fit between their clips are shortened, as edits do it.
    fn ends(&mut self, p: &mut Project) {
        if !on("clip.transition") {
            return;
        }
        let ids: Vec<Id> = p.sequences.keys().copied().collect();
        for id in ids {
            let Some(old) = p.sequences.get(&id).cloned() else { continue };
            settle_sequence(p, id);
            let Some(new) = p.sequences.get(&id) else { continue };
            for c in new.changes_since(&old).changed {
                let name = new.clip(c).map_or(String::new(), |c| short(&c.name));
                self.n.fix("clip.transition", || {
                    format!("clip {c} '{name}' of '{}': its transitions or fades did not fit, they are shorter", short(&new.name))
                });
            }
        }
    }
}
/// Whether a clip lies where one can lie, as long as one can be, with fades that fit.
fn placed(c: &Clip, kind: TrackKind, rate: FrameRate) -> bool {
    let fd = rate.frame_dur();
    let fits = c.start.0 >= 0 && c.dur.0 > 0 && c.start <= END && c.dur <= END && c.end() <= END;
    let grid = kind == TrackKind::Audio || fd.0 <= 0 || c.start.0 % fd.0 == 0 && c.dur.0 % fd.0 == 0;
    fits && grid && c.fades_fit()
}
enum Fit {
    Good,
    /// Its length was not possible: what it is now is the nearest.
    Length,
    /// It has no possible place.
    Nowhere,
}
fn say_rate(r: FrameRate) -> String {
    format!("{}/{}", r.num, r.den)
}
/// The nearest possible size; a side of 0 says nothing.
fn near_size(w: u32, h: u32, default: (u32, u32)) -> (u32, u32) {
    if w == 0 || h == 0 {
        return default;
    }
    let side = |x: u32| x.clamp(*SIZE.start(), *SIZE.end()) & !1;
    (side(w), side(h))
}
/// What a project carries of colour spaces: each once, of a size that a definition has.
fn own_spaces(n: &mut Notes, v: &mut Vec<crate::own_spaces::OwnSpace>) {
    let mut seen = HashSet::default();
    let sound = crate::own_spaces::sound;
    let odd: Vec<String> = v.iter().filter(|s| !sound(s) || !seen.insert(s.id.clone())).map(|s| short(&s.id)).collect();
    if !odd.is_empty() && n.fix("color.own", || format!("the project: {} colour spaces that it carried were none or stood there twice: {}", odd.len(), odd.iter().take(SHOW).cloned().collect::<Vec<_>>().join(", "))) {
        seen.clear();
        v.retain(|s| sound(s) && seen.insert(s.id.clone()));
    }
    if v.len() > crate::own_spaces::MOST && n.fix("color.own", || format!("the project: it carried {} colour spaces, {} of them are kept", v.len(), crate::own_spaces::MOST)) {
        v.truncate(crate::own_spaces::MOST)
    }
}
/// An edit cannot set a name that nothing knows; in a file it stays (`colour_notes`).
fn name_known(n: &mut Notes, what: &'static str, id: &str) {
    if n.judge.is_some() {
        n.refuse("color.id", unknown_name(what, id));
    }
}
fn unknown_name(what: &str, id: &str) -> String {
    format!("the {what} '{}' is unknown", short(id))
}
fn pipeline(n: &mut Notes, p: &mut ColorPipeline, who: &dyn Fn() -> String) {
    crate::colour_ids::pipeline(p, &mut |what, id, _| name_known(n, what, id));
    clamp(n, "project.color", &mut p.lut_mix, limits::LOOKS.into(), who, "mix of its LUT");
    clamp(n, "project.color", &mut p.look_mix, limits::LOOKS.into(), who, "mix of its look");
    if let Some(h) = &mut p.hdr {
        clamp(n, "project.color", h, limits::LOOKS.into(), who, "HDR amount");
    }
    for s in [&mut p.lut, &mut p.lut_input, &mut p.lut_output, &mut p.look] {
        cut(n, s, NAME, who, "LUT");
    }
}
fn job(n: &mut Notes, j: &mut RenderJob, known: bool) {
    let (id, name) = (j.id, short(&j.name));
    let who = || format!("render job {id} '{name}'");
    for s in [&mut j.name, &mut j.preset, &mut j.renamed] {
        cut(n, s, NAME, &who, "name");
    }
    marks(n, "timeline.marks", &mut j.mark_in, &mut j.mark_out, &who);
    settle_params(n, &mut j.params, known.then(schemas::job), &who);
    if let Some(x) = &mut j.photos {
        photo_job(n, x, &who)
    }
}
/// What a job of photos writes: names of things are names, numbers lie where `photo op=export` takes them.
fn photo_job(n: &mut Notes, x: &mut PhotoJob, who: &dyn Fn() -> String) {
    for (s, what) in [(&mut x.format, "format"), (&mut x.space, "colour space"), (&mut x.sharpen, "sharpening"), (&mut x.metadata, "metadata"), (&mut x.artist, "artist"), (&mut x.copyright, "copyright"), (&mut x.watermark, "watermark"), (&mut x.watermark_position, "place of the watermark"), (&mut x.border, "border"), (&mut x.border_shape, "shape of the border"), (&mut x.border_words, "words on the border"), (&mut x.name, "names of files")] {
        cut(n, s, NAME, who, what);
    }
    for (v, (lo, hi), what) in [(&mut x.quality, (0.0, 1.0), "quality"), (&mut x.sharpness, (0.0, 100.0), "sharpness"), (&mut x.watermark_size, (0.0, 100.0), "size of the watermark"), (&mut x.watermark_opacity, (0.0, 100.0), "opacity of the watermark")] {
        if let Some(v) = v {
            clamp(n, "param.value", v, (lo, hi), who, what);
        }
    }
    let fits = |k: &str, v: f64| matches!(k, "long" | "short" | "width" | "height" | "percent" | "megapixels") && v.is_finite() && v > 0.0;
    if x.within.iter().all(|(k, v)| fits(k, *v)) {
        return;
    }
    if n.judge.is_some() {
        n.refuse("param.value", "a job of photos is no larger than long, short, width, height, percent or megapixels, each more than 0".into());
    } else if n.fix("param.value", || format!("{}: what its photos are no larger than had sizes that there are not; they went", who())) {
        x.within.retain(|k, v| fits(k, *v))
    }
}
fn media_values(n: &mut Notes, m: &mut MediaItem, who: &dyn Fn() -> String) {
    for (s, max, what) in [
        (&mut m.name, NAME, "name"),
        (&mut m.path, NAME, "path"),
        (&mut m.proxy_path, NAME, "proxy's path"),
        (&mut m.color_space_override, NAME, "colour space"),
        (&mut m.notes, TEXT, "notes"),
    ] {
        cut(n, s, max, who, what);
    }
    m.keywords.iter_mut().for_each(|k| cut(n, k, NAME, who, "keyword"));
    pipeline(n, &mut m.pipeline, who);
    clamp(n, "media.values", &mut m.rating, limits::RATING.into(), who, "rating");
    clamp(n, "media.values", &mut m.exposure, limits::EXPOSURE_IN_FILES.into(), who, "exposure");
    clamp(n, "media.values", &mut m.order, (-1e15, 1e15), who, "place in its bin");
    let turn = m.decode.turn;
    if turn % 90 != 0 && n.fix("media.values", || format!("{}: was turned by {turn} degrees by hand, and is as its file says", who())) || turn >= 360 {
        m.decode.turn = if turn % 90 == 0 { turn % 360 } else { 0 };
    }
    if let Some(t) = &mut m.decode.start_tc {
        clamp(n, "media.values", t, (0, COUNT), who, "first timecode");
    }
    if let Some(t) = &mut m.original_in {
        clamp_time(n, "media.values", t, Time::ZERO - MAX_T, MAX_T, who, "beginning of the clip it was rendered from");
    }
    marks(n, "media.marks", &mut m.mark_in, &mut m.mark_out, who);
    marks(n, "media.marks", &mut m.sound_in, &mut m.sound_out, who);
    if !limit_sound(m) && n.fix("media.limit", || format!("{}: the range of the subclip was empty, all of the media is its", who())) {
        m.limit = None;
    }
    let wrong = transcript_errors(m).len();
    if wrong > 0
        && n.fix("media.transcript", || format!("{}: {wrong} of its transcripts had words that are none or stood twice, that is gone", who()))
    {
        mend_transcripts(m);
    }
    if let Some(why) = crate::heard::wrong(m).filter(|w| n.fix("media.measured", || format!("{}: what was measured of its sound had {w}, that is gone", who()))) {
        let _ = why;
        crate::heard::mend(m)
    }
    if let Some(why) = crate::seen::wrong(m).filter(|w| n.fix("media.seen", || format!("{}: what is seen in its pictures had {w}, that is gone", who()))) {
        let _ = why;
        crate::seen::mend(m)
    }
    crate::colour_ids::media(m, &mut |what, id, _| name_known(n, what, id));
    let i = &mut m.info;
    for (s, what) in [(&mut i.container, "container"), (&mut i.reel, "reel"), (&mut i.color_space, "colour space")] {
        cut(n, s, NAME, who, what);
    }
    cut(n, &mut i.color_reason, TEXT, who, "evidence");
    i.meta.values_mut().for_each(|v| cut(n, v, TEXT, who, "metadata"));
    const R: &str = "media.info";
    clamp_time(n, R, &mut i.duration, Time::ZERO, MAX_T, who, "length");
    clamp(n, R, &mut i.color_confidence, (0.0, 1.0), who, "confidence");
    clamp(n, R, &mut i.range_hint, (-1, 1), who, "range");
    if let Some(t) = &mut i.start_tc {
        clamp(n, R, t, (-COUNT, COUNT), who, "first timecode");
    }
    for (what, len) in [("pictures", i.video.len()), ("sounds", i.audio.len())] {
        if len > 256 && n.fix(R, || format!("{}: had {len} streams of {what}, 256 are left", who())) {
            i.video.truncate(256);
            i.audio.truncate(256);
        }
    }
    i.tracks.truncate(256);
    for t in &mut i.tracks {
        cut(n, &mut t.role, NAME, who, "role of a track");
        cut(n, &mut t.codec, NAME, who, "codec");
    }
    for v in &mut i.video {
        for s in [&mut v.codec, &mut v.profile, &mut v.fourcc, &mut v.tags.log_transfer] {
            cut(n, s, NAME, who, "codec");
        }
        for x in [&mut v.width, &mut v.height, &mut v.coded_w, &mut v.coded_h] {
            clamp(n, R, x, (0, 65536), who, "size");
        }
        clamp(n, R, &mut v.par, (0.0, 1000.0), who, "shape of pixels");
        if v.rotation % 90 != 0 || v.rotation > 270 {
            let was = v.rotation;
            if n.fix(R, || format!("{}: was turned by {was} degrees, it is not turned", who())) {
                v.rotation = 0;
            }
        }
        if !(0.001..=100_000.0).contains(&v.rate.fps()) {
            let was = say_rate(v.rate);
            if n.fix(R, || format!("{}: its frame rate was {was}, it counts as 24", who())) {
                v.rate = FrameRate::new(24, 1);
            }
        }
        clamp(n, R, &mut v.frames, (0, COUNT), who, "number of frames");
        clamp_time(n, R, &mut v.duration, Time::ZERO, MAX_T, who, "length");
        clamp(n, R, &mut v.bit_depth, (0, 64), who, "bit depth");
        clamp(n, R, &mut v.bitrate, (0.0, 1e15), who, "bit rate");
        for x in [&mut v.tags.max_cll, &mut v.tags.max_fall, &mut v.tags.master_max, &mut v.tags.master_min] {
            clamp(n, R, x, (0.0, 1e6), who, "light level");
        }
    }
    for a in &mut i.audio {
        for s in [&mut a.codec, &mut a.language, &mut a.layout] {
            cut(n, s, NAME, who, "codec");
        }
        clamp(n, R, &mut a.sample_rate, (0, 12_288_000), who, "sample rate");
        clamp(n, R, &mut a.channels, (0, 1024), who, "number of channels");
        clamp(n, R, &mut a.bit_depth, (0, 64), who, "bit depth");
        clamp_time(n, R, &mut a.duration, Time::ZERO, MAX_T, who, "length");
        clamp_time(n, R, &mut a.start, -MAX_T, MAX_T, who, "start");
    }
}
/// Names of colour spaces that this version does not know: said at every opening, nothing is changed.
pub(crate) fn colour_notes(p: &Project) -> Vec<String> {
    let all = if on("color.id") { crate::colour_ids::unknown(p) } else { vec![] };
    all.iter().take(SHOW).map(|u| u.line()).collect()
}
/// Timelines inside each other deeper than anything shows: said at every opening, nothing is changed.
pub(crate) fn depth_note(p: &Project) -> Option<String> {
    // (one that deep has as many above it that show another; of those that are not read, their text says whether they can)
    let can = p.sequences.loaded().count() + p.sequences.unread_texts().iter().filter(|t| t.contains("\"sequence\": ") || t.contains("\"comp\": ")).count();
    if can <= MAX_NESTING {
        return None;
    }
    let depth = depths(p);
    let deep: Vec<String> =
        p.sequences.all_keys().filter(|s| depth.get(s).is_some_and(|d| *d > MAX_NESTING)).take(SHOW).filter_map(|s| p.sequences.glance(s)).map(|s| short(&s.name)).collect();
    (!deep.is_empty())
        .then(|| format!("timelines lie inside each other more than {MAX_NESTING} deep, the innermost are not shown: {}", deep.join(", ")))
}
/// How many timelines lie in each other below each one; none contains itself. Of those that are not read, what their text says: none is read for it.
fn depths(p: &Project) -> HashMap<Id, usize> {
    let unread: HashMap<Id, Vec<Id>> = p.sequences.unread_lights().map(|(k, l)| (*k, l.clips.iter().flat_map(|u| crate::comp::timelines_of_use(p, u)).collect())).collect();
    let mut depth: HashMap<Id, usize> = HashMap::default();
    for root in p.sequences.all_keys() {
        let mut stack = vec![(*root, false)];
        while let Some((id, done)) = stack.pop() {
            if depth.contains_key(&id) {
                continue;
            }
            let shown: Vec<Id> = match unread.get(&id) {
                Some(v) => v.clone(),
                None => {
                    let Some(s) = p.sequences.get(&id) else { continue };
                    s.tracks().flat_map(|t| &t.clips).flat_map(|c| crate::comp::timelines_of(p, c)).collect()
                }
            };
            let inner = || shown.iter().copied();
            if done {
                let d = inner().filter_map(|x| depth.get(&x)).map(|d| d + 1).max().unwrap_or(0);
                depth.insert(id, d);
            } else {
                stack.push((id, true));
                stack.extend(inner().filter(|x| !depth.contains_key(x)).map(|x| (x, false)));
            }
        }
    }
    depth
}
/// A timeline of a file that is read when it is first used (`timelines`), as the rest of its file was: what opening does to every timeline (its places
/// as they are here, what hands did to it, what its tracks share) is done to it now. This version wrote it, so that nothing in it is put right; what
/// would not survive being written is said in the log (a file of the same version from a build with other fields: none is read later, `older::fields`).
pub(crate) fn later(text: &str, how: &crate::timelines::How) -> SequenceRef {
    let mut s = later_as_written(text, how);
    how.places.timeline(&mut s);
    crate::went::begin_one(&mut s);
    if let Some(x) = Arc::get_mut(&mut s) {
        crate::tight::timeline(x)
    }
    s
}
/// The same as its text has it: what it names is not settled where its file is now (`places::Settling`).
pub(crate) fn later_as_written(text: &str, how: &crate::timelines::How) -> SequenceRef {
    let read = || {
        let mut d = serde_json::Deserializer::from_str(text);
        // (as a timeline of a file is read whole: with what it says of what hands did, `went::from_file`. `Sequence::deserialize` alone is the reading of its
        // fields, without that)
        crate::watch::watching(|| <Sequence as serde::Deserialize>::deserialize(crate::watch::Watch::new(&mut d)))
    };
    let (s, strange) = crate::twin::read(how.known, read);
    let s = match s {
        Ok(s) => Arc::new(s),
        Err(e) => {
            logw!("project", "a timeline of the file could not be read when it was first used: {e}");
            Arc::new(Sequence::default())
        }
    };
    if strange {
        logw!("project", "timeline {} '{}' was read later and has what this version does not keep", s.id, s.name);
    }
    s
}
