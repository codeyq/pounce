//! Folders that a program is held to (mcp-permissions). One gate, where something is taken into a project: whatever a project names after an edit and did
//! not name before lies in those folders, whichever command, parameter, pasted text or imported list it came from. Files are found by `places`, the one
//! list of them, and besides by how they look (`is_path`) wherever nobody writes words: a new parameter that is a file is held here without being
//! thought of. What an open project names was let in once; what Pounce itself puts into it (proxies, recordings, stills, LUTs of the library) is let in.
//!
//! A project that a program opens names what it names: that is let in when Pounce has had this very file before, opened without a limit or written by
//! itself, and it named that then (`keep`: in Pounce's own folder, where no program writes), or when it lies in the folders. A person who opens a project
//! once has let it in.
use crate::guard;
use crate::model::*;
use crate::places;
use crate::records::Folders;
use parking_lot::Mutex;
use pn_base::*;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Folders that a program is held to.
#[derive(Clone, Debug, Default)]
pub struct Fence {
    folders: Vec<PathBuf>,
    /// Places of Pounce's own that it puts things of this project into.
    own: Vec<PathBuf>,
    /// Who decides about it, behind a refusal.
    whose: String,
    /// Another one that holds as well: that of whoever has set up what runs.
    also: Option<Arc<Fence>>,
}
impl Fence {
    pub fn new(folders: &[PathBuf], own: &[PathBuf], whose: &str) -> Fence {
        let plain = |v: &[PathBuf]| v.iter().map(|d| guard::plain(d)).collect();
        Fence { folders: plain(folders), own: plain(own), whose: whose.into(), also: None }
    }
    /// Both hold.
    pub fn and(self, also: Option<Arc<Fence>>) -> Fence {
        match &self.also {
            None => Fence { also, ..self },
            Some(a) => Fence { also: Some(Arc::new(Fence::clone(a).and(also))), ..self },
        }
    }
    /// What a call says: in the folders, links followed.
    pub fn may_name(&self, s: &str) -> bool {
        let f = guard::plain(&leads(s));
        self.folders.iter().any(|d| f.starts_with(d)) && !turns(s) && self.also.as_ref().is_none_or(|a| a.may_name(s))
    }
    /// One of the folders is on this disk.
    pub fn is_on(&self, disk: &str) -> bool {
        let d = guard::plain(Path::new(disk));
        // (the disk of the system holds the others' places as well)
        let here = if d == Path::new("/") { self.folders.iter().any(|f| !f.starts_with("/volumes")) } else { self.folders.iter().any(|f| f.starts_with(&d)) };
        here && self.also.as_ref().is_none_or(|a| a.is_on(disk))
    }
    fn holds(&self, s: &str) -> bool {
        let f = guard::plain(&leads(s));
        self.folders.iter().chain(&self.own).any(|d| f.starts_with(d)) && !turns(s) && self.also.as_ref().is_none_or(|a| a.holds(s))
    }
    /// The words of a refusal: the name as it was given, and nothing of what is there.
    pub fn refused(&self, s: &str) -> AnyError {
        // (by the one that does not let it in)
        if let Some(a) = self.also.as_ref().filter(|a| !a.may_name(s)) {
            return a.refused(s);
        }
        anyhow!("not allowed: {s} is in none of the folders that agents may use ({}). {}", few(&self.folders), self.whose)
    }
}
/// A few of them by name and how many more: a refusal names what it is about, not every file of a project (whose files are the folders of a panel).
pub fn few(folders: &[PathBuf]) -> String {
    const NAMED: usize = 3;
    let named = folders.iter().take(NAMED).map(|d| d.display().to_string()).collect::<Vec<_>>().join(", ");
    match folders.len().saturating_sub(NAMED) {
        0 => named,
        1 => format!("{named} and one more"),
        more => format!("{named} and {more} more"),
    }
}
thread_local! {
    static NOW: RefCell<Option<Arc<Fence>>> = const { RefCell::new(None) };
    static ALSO: RefCell<Vec<ProjectRef>> = const { RefCell::new(vec![]) };
    static KEPT: RefCell<Option<(String, PathBuf)>> = const { RefCell::new(None) };
}
/// Runs `f` with the limits of whoever asked for it. None: a person, or a program without a limit.
pub fn within<R>(fence: Option<Arc<Fence>>, f: impl FnOnce() -> R) -> R {
    struct Back(Option<Arc<Fence>>);
    impl Drop for Back {
        fn drop(&mut self) {
            NOW.set(self.0.take())
        }
    }
    let _back = Back(NOW.replace(fence));
    f()
}
pub fn now() -> Option<Arc<Fence>> {
    NOW.with_borrow(Clone::clone)
}
/// Runs `f`, which takes a state of the open project back that Pounce has kept of it: what that named is let in again.
pub fn again<R>(p: &Project, f: impl FnOnce() -> R) -> R {
    struct Back(Option<(String, PathBuf)>);
    impl Drop for Back {
        fn drop(&mut self) {
            KEPT.set(self.0.take())
        }
    }
    let _back = Back(KEPT.replace((!p.path.is_empty()).then(|| (p.uuid.clone(), PathBuf::from(&p.path)))));
    f()
}
/// Runs `f`, which takes back what was done since these states of the open project were: what they named is let in again.
pub fn back_to<R>(states: Vec<ProjectRef>, f: impl FnOnce() -> R) -> R {
    struct Back(Vec<ProjectRef>);
    impl Drop for Back {
        fn drop(&mut self) {
            ALSO.set(std::mem::take(&mut self.0))
        }
    }
    let _back = Back(ALSO.replace(states));
    f()
}

// ------------------------------------------------------------------ what is a file
/// Parameters and fields whose text is a file or a folder, also when it does not look like one. (The test `every_text_is_a_file_or_words` fails when a
/// text of the model is neither here nor below.)
pub const FILES: &[&str] = &["path", "lut", "look", "ir", "cover", "location", "proxy", "proxy_path", "image_path", "image", "lut_dirs", "viewer_lut", "feed_lut", "scopes_lut", "output_lut", "ocio", "dynamic_hdr_file", "subtitle_font", "base_package", "master_package"];
/// Where people write, or a list of words is chosen from: nothing there is opened. (`file_name` and the words of a name never leave their folder.)
pub const WORDS: &[&str] = &[
    "text", "texts", "name", "name_zh", "names", "title", "label", "labels", "note", "notes", "keywords", "author", "by", "resolved_by", "language", "languages", "script", "ruby", "features", "axes", "metadata", "comment", "message", "description",
    "lines", "words", "query", "glossary", "prompt", "brief", "with", "find", "about", "file_name", "prefix", "suffix", "burn_top_left", "burn_top", "burn_top_right", "burn_bottom_left", "burn_bottom", "burn_bottom_right", "burn_track", "matte", "matte_of",
    "fill_stops", "renamed", "why", "album", "reason", "page", "code", "matrix", "pick", "over", "character", "store_provider", "store_title",
    // who made a photo and whose it is, and the name in the content credentials of a movie
    "artist", "copyright", "credentials_name", "border_words",
    // what somebody agreed to whose voice is used (`Consent::purpose`, "for" in the file)
    "purpose", "for",
];
/// Parts of a project that hold words alone, whatever they are called; what a window keeps for itself; and states that were let in when they were made.
pub const APART: &[&str] = &["meta", "fields", "vars", "ui", "snapshots", "luts", "transcript"];
/// Text that leads somewhere on this Mac.
pub fn is_path(s: &str) -> bool {
    let s = s.trim();
    if s.contains('\n') || s.len() > 4096 {
        return false;
    }
    // ("/2" and "/=2" are arithmetic)
    let rest = s.trim_start_matches('/');
    let root = s.starts_with('/') && rest.starts_with(|c: char| c.is_alphabetic() || matches!(c, '.' | '_' | '~') || c.is_numeric() && rest.contains('/'));
    root || s == "~" || ["~/", "./", "../"].iter().any(|h| s.starts_with(h)) || s.contains("/../") || s.ends_with("/..") || s.get(..5).is_some_and(|h| h.eq_ignore_ascii_case("file:"))
}
/// A ".." behind a link: for the disk it leads somewhere else than it reads.
fn turns(s: &str) -> bool {
    let mut at = if s.trim().starts_with('/') { PathBuf::from("/") } else { std::env::current_dir().unwrap_or_default() };
    for c in Path::new(s.trim().trim_start_matches("file:")).components() {
        match c {
            std::path::Component::ParentDir => {
                if std::fs::symlink_metadata(&at).is_ok_and(|m| m.is_symlink()) {
                    return true;
                }
                at.pop();
            }
            std::path::Component::Normal(n) if n == "~" => at = home_dir(),
            std::path::Component::Normal(n) => at.push(n),
            _ => {}
        }
    }
    false
}
/// Where such a text leads.
pub fn leads(s: &str) -> PathBuf {
    let s = s.trim();
    match s.get(..5).filter(|h| h.eq_ignore_ascii_case("file:")) {
        Some(_) => abs_path(&percent(s[5..].trim_start_matches("//").trim_start_matches("localhost"))),
        None => abs_path(s),
    }
}
/// %20 and the like.
fn percent(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        match (b[i], s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(x)) => {
                out.push(x);
                i += 3
            }
            (x, _) => {
                out.push(x);
                i += 1
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
/// Texts of a tree that lead somewhere, with the name that they stand under.
pub fn texts<'a>(key: &str, v: &'a serde_json::Value, out: &mut Vec<&'a str>) {
    match v {
        serde_json::Value::String(s) if !WORDS.contains(&key) && is_path(s) => out.push(s),
        serde_json::Value::Array(a) => a.iter().for_each(|x| texts(key, x, out)),
        serde_json::Value::Object(o) => o.iter().filter(|(k, _)| !APART.contains(&k.as_str())).for_each(|(k, x)| texts(k, x, out)),
        _ => {}
    }
}
/// `texts` of a value in its JSON text, without reading it into values.
fn raw_texts(text: &str, out: &mut dyn FnMut(String)) {
    let b = text.as_bytes();
    // (what each open object or list is, and the key of the value that is read in an object)
    let mut stack: Vec<(bool, String)> = vec![];
    let mut want_key = false;
    let mut i = 0;
    let string_end = |mut i: usize| {
        let mut escaped = false;
        while i < b.len() {
            match (escaped, b[i]) {
                (true, _) => escaped = false,
                (false, b'\\') => escaped = true,
                (false, b'"') => return i + 1,
                _ => {}
            }
            i += 1
        }
        b.len()
    };
    let unquote = |s: &str| if s.contains('\\') { serde_json::from_str::<String>(s).unwrap_or_default() } else { s[1..s.len() - 1].to_string() };
    while i < b.len() {
        match b[i] {
            b'{' => {
                stack.push((true, String::new()));
                want_key = true;
                i += 1
            }
            b'[' => {
                let key = stack.last().map_or(String::new(), |x| x.1.clone());
                stack.push((false, key));
                i += 1
            }
            b'}' | b']' => {
                stack.pop();
                want_key = false;
                i += 1
            }
            b',' => {
                want_key = stack.last().is_some_and(|x| x.0);
                i += 1
            }
            b'"' => {
                let end = string_end(i + 1);
                let s = unquote(&text[i..end]);
                i = end;
                if want_key {
                    want_key = false;
                    if APART.contains(&s.as_str()) {
                        // (its value is not looked at)
                        let at = i + b[i..].iter().position(|c| *c == b':').map_or(0, |x| x + 1);
                        let at = at + b[at..].iter().position(|c| !c.is_ascii_whitespace()).unwrap_or(0);
                        i = match b.get(at) {
                            Some(b'{' | b'[') => crate::timelines::value_end(b, at).unwrap_or(b.len()),
                            Some(b'"') => string_end(at + 1),
                            _ => at,
                        };
                        continue;
                    }
                    if let Some(x) = stack.last_mut() {
                        x.1 = s
                    }
                } else {
                    let key = stack.last().map_or("", |x| x.1.as_str());
                    if !WORDS.contains(&key) && is_path(&s) {
                        out(s)
                    }
                }
            }
            _ => i += 1,
        }
    }
}
/// A list of another program that is read (EDL, XML, OTIO …): what it spells out lies in the folders, before anything of it is looked for. So the answer
/// is the same whether it is there.
pub fn spelled(list: &[u8]) -> Result<()> {
    let Some(f) = now() else { return Ok(()) };
    // (the end of an element is no path)
    let text = String::from_utf8_lossy(list).replace("</", "<");
    for part in text.split(['"', '\'', '<', '>', '\n', '\r', '\t', ',', ';', '\0']) {
        // ("* SOURCE FILE: /Volumes/A/b.mov")
        for s in [part, part.rsplit_once(": ").map_or("", |x| x.1)] {
            if is_path(s) && !f.holds(s) {
                return Err(f.refused(s.trim()));
            }
        }
    }
    Ok(())
}
/// The places of a project, and the folders that it works in.
fn places_of(p: &Project) -> BTreeSet<String> {
    // (of timelines that are not read yet, what their text names: `names`)
    let unread = p.sequences.unread_texts();
    let read;
    let p = match unread.is_empty() {
        true => p,
        false => {
            read = Project { sequences: p.sequences.read_only(), ..p.clone() };
            &read
        }
    };
    let mut out: BTreeSet<String> = places::list(p).into_keys().map(|x| x.1).collect();
    for t in unread {
        raw_texts(t, &mut |s| _ = out.insert(s));
    }
    for f in [&p.folders.media, &p.folders.proxies, &p.folders.stills, &p.folders.renders, &p.folders.cache].into_iter().chain(&p.folders.shots) {
        out.extend(places::folder(p, f).map(|d| d.to_string_lossy().into_owned()))
    }
    out
}
/// Everything that a project names. Of timelines that are not read yet (`timelines`) what their text names, as `texts` finds it in values.
fn names(p: &Project) -> BTreeSet<String> {
    let unread = p.sequences.unread_texts();
    let read;
    let p = match unread.is_empty() {
        true => p,
        false => {
            read = Project { sequences: p.sequences.read_only(), ..p.clone() };
            &read
        }
    };
    let mut out = places_of(p);
    for t in unread {
        raw_texts(t, &mut |s| _ = out.insert(s));
    }
    // (its folders count from its file: they are in it)
    let p = Project { folders: Folders::default(), ..p.clone() };
    // (what `texts` finds in its tree, without the tree: a film of 5,000 media made one of 20 MB at every opening)
    let mut found = vec![];
    match each_text(&p, &mut |key, s| if !WORDS.contains(&key) && is_path(s) { found.push(s.to_string()) }) {
        Ok(()) => out.extend(found),
        // (two members of one name, where the tree keeps the last one: as the tree has it)
        Err(Walked::Twice) => {
            if let Ok(v) = serde_json::to_value(&p) {
                let mut found = vec![];
                texts("", &v, &mut found);
                out.extend(found.into_iter().map(str::to_string))
            }
        }
        Err(Walked::Not(_)) => {}
    }
    out
}
/// Every text of a value with the key that it stands under (of a list, the key of the list; "" at the top), in the order of `serde_json::to_value`'s
/// tree, without making the tree: members under a key of `APART` are not looked at (as `texts` has it). An error where `to_value` fails, and where an
/// object would have two members of one name (the tree keeps only the last).
#[doc(hidden)]
pub fn each_text<T: serde::Serialize + ?Sized>(v: &T, f: &mut dyn FnMut(&str, &str)) -> Result<(), Walked> {
    v.serialize(Walk { key: "", f: Some(f) })
}
/// Why `each_text` did not walk a value.
#[doc(hidden)]
#[derive(Debug)]
pub enum Walked {
    /// `to_value` fails.
    Not(String),
    /// An object with two members of one name.
    Twice,
}
impl std::fmt::Display for Walked {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Walked {}
impl serde::ser::Error for Walked {
    fn custom<T: std::fmt::Display>(m: T) -> Self {
        Walked::Not(m.to_string())
    }
}
/// `each_text` at a key; without `f`, what is not looked at is only walked through (to fail where `to_value` fails).
struct Walk<'a, 'f> {
    key: &'a str,
    f: Option<&'a mut (dyn FnMut(&str, &str) + 'f)>,
}
impl<'a, 'f> Walk<'a, 'f> {
    fn text(self, s: &str) -> Result<(), Walked> {
        if let Some(f) = self.f {
            f(self.key, s)
        }
        Ok(())
    }
    /// What stands under `key` in an object.
    fn under<'b>(f: &'b mut Option<&'a mut (dyn FnMut(&str, &str) + 'f)>, key: &'b str) -> Walk<'b, 'f> {
        let f = match f {
            Some(f) if !APART.contains(&key) => Some(&mut **f as &mut (dyn FnMut(&str, &str) + 'f)),
            _ => None,
        };
        Walk { key, f }
    }
}
/// The members of an object, with the names that it has had (of fields, which are known: no text is made of them).
struct MembersOf<'a, 'f> {
    f: Option<&'a mut (dyn FnMut(&str, &str) + 'f)>,
    fields: Vec<&'static str>,
    names: HashSet<String>,
    key: Option<String>,
}
impl<'a, 'f> MembersOf<'a, 'f> {
    fn new(f: Option<&'a mut (dyn FnMut(&str, &str) + 'f)>) -> Self {
        MembersOf { f, fields: vec![], names: HashSet::new(), key: None }
    }
    fn member<T: serde::Serialize + ?Sized>(&mut self, key: &str, v: &T) -> Result<(), Walked> {
        if self.fields.contains(&key) || !self.names.insert(key.to_string()) {
            return Err(Walked::Twice);
        }
        v.serialize(Walk::under(&mut self.f, key))
    }
    fn field<T: serde::Serialize + ?Sized>(&mut self, key: &'static str, v: &T) -> Result<(), Walked> {
        if self.fields.contains(&key) || self.names.contains(key) {
            return Err(Walked::Twice);
        }
        self.fields.push(key);
        v.serialize(Walk::under(&mut self.f, key))
    }
}
/// The elements of a list, under the key of the list.
struct Elements<'a, 'f> {
    key: &'a str,
    f: Option<&'a mut (dyn FnMut(&str, &str) + 'f)>,
}
impl<'a, 'f> Elements<'a, 'f> {
    fn element<T: serde::Serialize + ?Sized>(&mut self, v: &T) -> Result<(), Walked> {
        v.serialize(Walk { key: self.key, f: self.f.as_mut().map(|f| &mut **f as &mut (dyn FnMut(&str, &str) + 'f)) })
    }
}
/// A list of elements under the name of a variant (`{"variant": [...]}`), or an object under it.
struct Variant<'a, 'f, T> {
    inner: T,
    _of: std::marker::PhantomData<(&'a (), &'f ())>,
}
impl<'a, 'f> serde::Serializer for Walk<'a, 'f> {
    type Ok = ();
    type Error = Walked;
    type SerializeSeq = Elements<'a, 'f>;
    type SerializeTuple = Elements<'a, 'f>;
    type SerializeTupleStruct = Elements<'a, 'f>;
    type SerializeTupleVariant = Variant<'a, 'f, Elements<'a, 'f>>;
    type SerializeMap = MembersOf<'a, 'f>;
    type SerializeStruct = MembersOf<'a, 'f>;
    type SerializeStructVariant = Variant<'a, 'f, MembersOf<'a, 'f>>;
    fn serialize_bool(self, _: bool) -> Result<(), Walked> { Ok(()) }
    fn serialize_i8(self, _: i8) -> Result<(), Walked> { Ok(()) }
    fn serialize_i16(self, _: i16) -> Result<(), Walked> { Ok(()) }
    fn serialize_i32(self, _: i32) -> Result<(), Walked> { Ok(()) }
    fn serialize_i64(self, _: i64) -> Result<(), Walked> { Ok(()) }
    fn serialize_i128(self, v: i128) -> Result<(), Walked> {
        // (a number of the tree is one of 64 bits)
        if u64::try_from(v).is_ok() || i64::try_from(v).is_ok() { Ok(()) } else { Err(Walked::Not("number out of range".into())) }
    }
    fn serialize_u8(self, _: u8) -> Result<(), Walked> { Ok(()) }
    fn serialize_u16(self, _: u16) -> Result<(), Walked> { Ok(()) }
    fn serialize_u32(self, _: u32) -> Result<(), Walked> { Ok(()) }
    fn serialize_u64(self, _: u64) -> Result<(), Walked> { Ok(()) }
    fn serialize_u128(self, v: u128) -> Result<(), Walked> {
        if u64::try_from(v).is_ok() { Ok(()) } else { Err(Walked::Not("number out of range".into())) }
    }
    fn serialize_f32(self, _: f32) -> Result<(), Walked> { Ok(()) }
    fn serialize_f64(self, _: f64) -> Result<(), Walked> { Ok(()) }
    fn serialize_char(self, c: char) -> Result<(), Walked> { self.text(c.encode_utf8(&mut [0; 4])) }
    fn serialize_str(self, s: &str) -> Result<(), Walked> { self.text(s) }
    fn serialize_bytes(self, _: &[u8]) -> Result<(), Walked> { Ok(()) }
    fn serialize_none(self) -> Result<(), Walked> { Ok(()) }
    fn serialize_some<T: serde::Serialize + ?Sized>(self, v: &T) -> Result<(), Walked> { v.serialize(self) }
    fn serialize_unit(self) -> Result<(), Walked> { Ok(()) }
    fn serialize_unit_struct(self, _: &'static str) -> Result<(), Walked> { Ok(()) }
    fn serialize_unit_variant(self, _: &'static str, _: u32, variant: &'static str) -> Result<(), Walked> { self.text(variant) }
    fn serialize_newtype_struct<T: serde::Serialize + ?Sized>(self, _: &'static str, v: &T) -> Result<(), Walked> { v.serialize(self) }
    fn serialize_newtype_variant<T: serde::Serialize + ?Sized>(self, _: &'static str, _: u32, variant: &'static str, v: &T) -> Result<(), Walked> {
        let mut f = self.f;
        v.serialize(Walk::under(&mut f, variant))
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Elements<'a, 'f>, Walked> { Ok(Elements { key: self.key, f: self.f }) }
    fn serialize_tuple(self, _: usize) -> Result<Elements<'a, 'f>, Walked> { Ok(Elements { key: self.key, f: self.f }) }
    fn serialize_tuple_struct(self, _: &'static str, _: usize) -> Result<Elements<'a, 'f>, Walked> { Ok(Elements { key: self.key, f: self.f }) }
    fn serialize_tuple_variant(self, _: &'static str, _: u32, variant: &'static str, _: usize) -> Result<Variant<'a, 'f, Elements<'a, 'f>>, Walked> {
        let f = self.f.filter(|_| !APART.contains(&variant));
        Ok(Variant { inner: Elements { key: variant, f }, _of: std::marker::PhantomData })
    }
    fn serialize_map(self, _: Option<usize>) -> Result<MembersOf<'a, 'f>, Walked> { Ok(MembersOf::new(self.f)) }
    fn serialize_struct(self, _: &'static str, _: usize) -> Result<MembersOf<'a, 'f>, Walked> { Ok(MembersOf::new(self.f)) }
    fn serialize_struct_variant(self, _: &'static str, _: u32, variant: &'static str, _: usize) -> Result<Variant<'a, 'f, MembersOf<'a, 'f>>, Walked> {
        let f = self.f.filter(|_| !APART.contains(&variant));
        Ok(Variant { inner: MembersOf::new(f), _of: std::marker::PhantomData })
    }
}
impl serde::ser::SerializeSeq for Elements<'_, '_> {
    type Ok = ();
    type Error = Walked;
    fn serialize_element<T: serde::Serialize + ?Sized>(&mut self, v: &T) -> Result<(), Walked> { self.element(v) }
    fn end(self) -> Result<(), Walked> { Ok(()) }
}
impl serde::ser::SerializeTuple for Elements<'_, '_> {
    type Ok = ();
    type Error = Walked;
    fn serialize_element<T: serde::Serialize + ?Sized>(&mut self, v: &T) -> Result<(), Walked> { self.element(v) }
    fn end(self) -> Result<(), Walked> { Ok(()) }
}
impl serde::ser::SerializeTupleStruct for Elements<'_, '_> {
    type Ok = ();
    type Error = Walked;
    fn serialize_field<T: serde::Serialize + ?Sized>(&mut self, v: &T) -> Result<(), Walked> { self.element(v) }
    fn end(self) -> Result<(), Walked> { Ok(()) }
}
impl serde::ser::SerializeTupleVariant for Variant<'_, '_, Elements<'_, '_>> {
    type Ok = ();
    type Error = Walked;
    fn serialize_field<T: serde::Serialize + ?Sized>(&mut self, v: &T) -> Result<(), Walked> { self.inner.element(v) }
    fn end(self) -> Result<(), Walked> { Ok(()) }
}
impl serde::ser::SerializeMap for MembersOf<'_, '_> {
    type Ok = ();
    type Error = Walked;
    fn serialize_key<T: serde::Serialize + ?Sized>(&mut self, k: &T) -> Result<(), Walked> {
        self.key = Some(k.serialize(serde_json::value::Serializer).map_err(|e| Walked::Not(e.to_string())).and_then(|k| match k {
            serde_json::Value::String(s) => Ok(s),
            serde_json::Value::Number(n) => Ok(n.to_string()),
            serde_json::Value::Bool(b) => Ok(b.to_string()),
            _ => Err(Walked::Not("key must be a string".into())),
        })?);
        Ok(())
    }
    fn serialize_value<T: serde::Serialize + ?Sized>(&mut self, v: &T) -> Result<(), Walked> {
        let key = self.key.take().unwrap_or_default();
        self.member(&key, v)
    }
    fn end(self) -> Result<(), Walked> { Ok(()) }
}
impl serde::ser::SerializeStruct for MembersOf<'_, '_> {
    type Ok = ();
    type Error = Walked;
    fn serialize_field<T: serde::Serialize + ?Sized>(&mut self, key: &'static str, v: &T) -> Result<(), Walked> { self.field(key, v) }
    fn end(self) -> Result<(), Walked> { Ok(()) }
}
impl serde::ser::SerializeStructVariant for Variant<'_, '_, MembersOf<'_, '_>> {
    type Ok = ();
    type Error = Walked;
    fn serialize_field<T: serde::Serialize + ?Sized>(&mut self, key: &'static str, v: &T) -> Result<(), Walked> { self.inner.field(key, v) }
    fn end(self) -> Result<(), Walked> { Ok(()) }
}
/// What a film names that is none of the places that are known: text that leads somewhere on this Mac, in a field that nobody has thought of. (What other applications keep in it has no effect here.)
pub fn besides(p: &Project) -> BTreeSet<String> {
    fn without(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Object(o) => {
                o.shift_remove("others");
                o.values_mut().for_each(without)
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(without),
            _ => {}
        }
    }
    let Ok(mut v) = serde_json::to_value(Project { folders: Folders::default(), snapshots: vec![], ..p.clone() }) else { return Default::default() };
    without(&mut v);
    let mut found = vec![];
    texts("", &v, &mut found);
    let known = places_of(p);
    found.into_iter().filter(|s| !known.contains(*s)).map(str::to_string).collect()
}
/// What is not as it was.
fn changed(before: &Project, after: &Project) -> Project {
    let mut p = Project { snapshots: vec![], luts: vec![], ..after.clone() };
    p.media.retain(|i, m| !before.media.get(i).is_some_and(|b| Arc::ptr_eq(b, m)));
    p.comps.retain(|i, c| !before.comps.get(i).is_some_and(|b| Arc::ptr_eq(b, c)));
    p.sequences = after.sequences.changed(&before.sequences).map(|s| (s.id, s.clone())).collect();
    if Arc::ptr_eq(&before.story, &after.story) {
        p.story = Default::default()
    }
    for (i, s) in &mut p.sequences {
        let Some(b) = before.sequences.get(i) else { continue };
        let had: HashSet<*const Clip> = b.tracks().flat_map(|t| t.clips.iter().map(Arc::as_ptr)).collect();
        let s = Arc::make_mut(s);
        for t in s.tracks_mut() {
            if t.clips.iter().any(|c| had.contains(&Arc::as_ptr(c))) {
                Arc::make_mut(t).clips.retain(|c| !had.contains(&Arc::as_ptr(c)))
            }
        }
    }
    p
}
/// Every edit, rehearsed or real: what is named now and was not lies in the folders.
pub fn check(before: &Project, after: &Project) -> Result<()> {
    let Some(f) = now() else { return Ok(()) };
    let new: Vec<String> = names(&changed(before, after)).into_iter().filter(|n| !f.holds(n)).collect();
    if new.is_empty() {
        return Ok(());
    }
    let mut had = names(before);
    // (looked up only when it matters)
    if new.iter().any(|n| !had.contains(n)) {
        had.extend(KEPT.with_borrow(Clone::clone).map(|(u, film)| known(&u, &film)).unwrap_or_default());
        ALSO.with_borrow(Clone::clone).iter().for_each(|p| had.extend(places_of(p)));
    }
    match new.iter().find(|n| !had.contains(*n)) {
        Some(n) => Err(f.refused(n)),
        None => Ok(()),
    }
}

// ------------------------------------------------------------------ projects that are opened
fn kept(uuid: &str) -> Option<PathBuf> {
    crate::doc::safe_uuid(uuid).then(|| support_dir().join("Named").join(format!("{uuid}.json")))
}
fn read(uuid: &str) -> BTreeMap<String, BTreeSet<String>> {
    kept(uuid).and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}
/// What a project file named when Pounce has had it.
fn known(uuid: &str, film: &Path) -> BTreeSet<String> {
    read(uuid).remove(&*guard::plain(film).to_string_lossy()).unwrap_or_default()
}
/// A project that Pounce opens for a person: what it names outside of its own folder is known from now on.
pub(crate) fn opened(p: &Project) {
    if now().is_none() && !p.path.is_empty() {
        keep(&p.uuid, Path::new(&p.path), names(p))
    }
}
/// One that it writes: what is in it was let in.
pub(crate) fn written(p: &Project, film: &Path) -> Written {
    // (only where a fence keeps what it names: what is not read of the film stays so elsewhere)
    let names = if kept(&p.uuid).is_some() { places_of(p) } else { Default::default() };
    Written { uuid: p.uuid.clone(), film: film.into(), names }
}
/// An archive of it that Pounce has written, at `film`: programs may open it as it is.
pub fn wrote(p: &Project, film: &Path) {
    written(p, film).keep()
}
pub(crate) struct Written {
    uuid: String,
    film: PathBuf,
    names: BTreeSet<String>,
}
impl Written {
    /// It has its name.
    pub fn keep(self) {
        keep(&self.uuid, &self.film, self.names)
    }
}
fn keep(uuid: &str, film: &Path, mut names: BTreeSet<String>) {
    let Some(at) = kept(uuid) else { return };
    let dir = film.parent().map(Path::to_path_buf).unwrap_or_default();
    names.retain(|s| !leads(s).starts_with(&dir));
    if names.is_empty() {
        return;
    }
    // (a save that names what the last one did writes nothing)
    static LAST: Mutex<Option<HashMap<PathBuf, u64>>> = Mutex::new(None);
    let mark = hash64(format!("{uuid} {names:?}").as_bytes(), 0);
    if LAST.lock().get_or_insert_default().insert(film.into(), mark) == Some(mark) && at.exists() {
        return;
    }
    let mut all = read(uuid);
    let here = all.entry(guard::plain(film).to_string_lossy().into_owned()).or_default();
    let had = here.len();
    here.extend(names);
    if here.len() == had {
        return;
    }
    let dir = at.parent().map_or(Ok(()), std::fs::create_dir_all).map_err(AnyError::from);
    if let Err(e) = dir.and_then(|()| write_atomic(&at, &serde_json::to_vec(&all)?).map_err(AnyError::from)) {
        logw!("fence", "{}: {e:#}", at.display())
    }
}
/// A project file that is read as `film`: what it names lies in the folders, or is known of it. (What lies in Pounce's own folder was let in before.)
pub fn admit(p: &Project, file: &Path, film: &Path) -> Result<()> {
    let Some(f) = now().filter(|_| !guard::plain(file).starts_with(guard::plain(&support_dir()))) else { return Ok(()) };
    let out: Vec<String> = names(p).into_iter().filter(|n| !f.holds(n)).collect();
    if out.is_empty() {
        return Ok(());
    }
    let known = known(&p.uuid, film);
    match out.iter().find(|n| !known.contains(*n)) {
        Some(n) => Err(f.refused(n).context(format!("{} names files outside of the folders, and Pounce has not had it like that from a person: once a person has opened it here, programs may", film.display()))),
        None => Ok(()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A refusal names a few of the folders and counts the others: a panel's folders are every file of its project.
    #[test]
    fn a_refusal_names_a_few() {
        let files: Vec<PathBuf> = (1..=40).map(|i| PathBuf::from(format!("/Users/someone/Film/clip{i:02}.mov"))).collect();
        let e = Fence::new(&files, &[], "Ask the person.").refused("/etc/hosts").to_string();
        assert!(e.to_lowercase().contains("clip01.mov, /users/someone/film/clip02.mov, /users/someone/film/clip03.mov and 37 more") && !e.contains("clip04"), "{e}");
        assert_eq!(few(&files[..3]), "/Users/someone/Film/clip01.mov, /Users/someone/Film/clip02.mov, /Users/someone/Film/clip03.mov");
        assert!(few(&files[..4]).ends_with("clip03.mov and one more"));
    }
    #[test]
    fn what_leads_somewhere() {
        for s in ["/etc/hosts", "//etc/hosts", "~", "~/x", "./x", "../x", "a/../b", "a/..", "file:///etc/hosts", "FILE:/etc", "/.hidden", "/_x", " /etc ", "/2024/x.cube"] {
            assert!(is_path(s), "{s}");
        }
        for s in ["", "/", "/=2", "/2", "/ 2", "a/b", "a.cube", "builtin:warm", "media:3", "1/2", "Take 3 / 4", "/\n", "http://x/y"] {
            assert!(!is_path(s), "{s}");
        }
        assert_eq!(leads("file:///tmp/a%20b"), abs_path("/tmp/a b"));
        assert_eq!(leads("file://localhost/tmp/a"), abs_path("/tmp/a"));
        assert_eq!(leads("/tmp/x/../a"), abs_path("/tmp/a"));
    }
}
