//! The undo history beyond its window (core-undo): a state as objects that are written once each, named by what they hold. What two states share is
//! there once, also where it was moved: a clip is kept without its start, and the list of a track in pieces whose starts count from the beginning of
//! the piece. A ripple over 5,000 clips is a few hundred bytes.
//!
//! Objects are gathered to blocks, and blocks are packed. Some megabytes of them stay in memory; what is beyond goes into files of the cache, one for
//! each block: `undo/<process>-<when it began>-<opening>-<block>.steps`. A state holds on to the blocks that it needs; a block that nothing needs any
//! more takes its file with it. Nothing is asked of the disk for a state that is in memory, and nothing that is in a file is the only copy of what is
//! open.
//!
//! Every object is read back and compared with what it was made from before its state is let go. One that does not come back the same stays as it is.
use crate::foreign::Foreign;
use crate::model::*;
use crate::records::Snapshot;
use parking_lot::Mutex;
use pn_base::*;
use serde::{Serialize, de::DeserializeOwned};
use std::any::Any;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// How much of the history is kept where. There is no limit of it as a whole.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Limits {
    /// Bytes of states as they are, around the current one (which is there in any case and is not counted).
    pub window: usize,
    /// Bytes of packed ones in memory; what is beyond goes into files.
    pub packed: usize,
    /// The same as long as no file can be written: beyond it the oldest steps go.
    pub most: usize,
    /// Bytes that are gathered before they are packed.
    pub block: usize,
    /// What is left free on the disk.
    pub free: u64,
}
impl Default for Limits {
    fn default() -> Limits {
        Limits { window: 128 << 20, packed: 16 << 20, most: 128 << 20, block: 1 << 20, free: 1 << 30 }
    }
}
/// What there is of the history, and where.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Room {
    pub steps: usize,
    /// Steps that are in memory as they are, and about how many bytes they take.
    pub window: usize,
    pub window_bytes: usize,
    /// Those of them that the current one has by itself: it is there in any case, and does not count for the limit of the window.
    pub own_bytes: usize,
    /// Bytes of packed ones in memory.
    pub packed_bytes: usize,
    pub files: usize,
    pub file_bytes: u64,
    /// Objects that are kept as they are: they would not come back the same.
    pub whole: usize,
    /// Oldest steps that had to go since the project was opened, and why.
    pub gone: usize,
    pub why: String,
    /// Steps that could not be read back, and what was wrong with the last of them.
    pub lost: usize,
    pub lost_why: String,
    /// Why nothing can be written now; "" = it can.
    pub full: String,
    /// Processor time that putting states away has taken.
    pub spent: Duration,
}

/// What is to be known of the history, said once.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// Nothing can be put on the disk, and why.
    Full(String),
    /// The state after a step could not be read back.
    Lost { label: String, why: String },
}
impl std::fmt::Display for News {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            News::Full(why) => write!(f, "older undo steps cannot be put on the disk ({why}): they stay in memory, and the oldest go when it is too much"),
            News::Lost { label, why } => write!(f, "the state after '{label}' cannot be read back and is no longer in the history ({why})"),
        }
    }
}

// ------------------------------------------------------------------ blocks
/// What outlives single blocks.
#[derive(Default)]
struct Shared {
    memory: AtomicUsize,
    disk: AtomicU64,
    files: AtomicUsize,
    whole: AtomicUsize,
    /// Files that nothing needs any more.
    trash: Mutex<Vec<PathBuf>>,
}
impl Shared {
    fn empty(&self) {
        for p in std::mem::take(&mut *self.trash.lock()) {
            let _ = std::fs::remove_file(p);
        }
    }
}
impl Drop for Shared {
    fn drop(&mut self) {
        self.empty()
    }
}
enum What {
    /// It is being filled (`Store::fill`).
    Open,
    Memory(Packed),
    File { path: PathBuf, raw: usize, len: usize, sum: u64, seen: Instant },
    /// An object as it is, and about how large it is.
    Whole(Arc<dyn Any + Send + Sync>, usize),
}
#[derive(Clone)]
struct Packed {
    d: Arc<[u8]>,
    raw: usize,
}
impl Packed {
    fn new(d: &[u8]) -> Packed {
        Packed { d: sys::squeeze(d).map_or_else(|| d.into(), Into::into), raw: d.len() }
    }
    fn open(&self) -> Result<Vec<u8>> {
        if self.d.len() == self.raw {
            return Ok(self.d.to_vec());
        }
        sys::unsqueeze(&self.d, self.raw).context("it is damaged")
    }
}
struct Block {
    no: u32,
    what: Mutex<What>,
    shared: Arc<Shared>,
}
impl Block {
    /// Its file, if it has one, is as long as it was written, as far as it was looked at in this time.
    fn there(&self, lately: Duration) -> bool {
        match &mut *self.what.lock() {
            What::File { path, len, seen, .. } => {
                if seen.elapsed() >= lately {
                    if std::fs::metadata(path).map_or(true, |m| m.len() != (*len + MAGIC.len()) as u64) {
                        return false;
                    }
                    *seen = Instant::now()
                }
                true
            }
            _ => true,
        }
    }
}
impl Drop for Block {
    fn drop(&mut self) {
        match self.what.get_mut() {
            What::Open => {}
            What::Memory(p) => drop(self.shared.memory.fetch_sub(p.d.len(), Relaxed)),
            What::Whole(_, n) => {
                self.shared.memory.fetch_sub(*n, Relaxed);
                self.shared.whole.fetch_sub(1, Relaxed);
            }
            What::File { path, len, .. } => {
                self.shared.disk.fetch_sub(*len as u64, Relaxed);
                self.shared.files.fetch_sub(1, Relaxed);
                self.shared.trash.lock().push(std::mem::take(path))
            }
        }
    }
}
/// Where an object is.
#[derive(Copy, Clone)]
struct At {
    block: u32,
    at: u32,
    len: u32,
}
/// A state that is kept: its first object, and the blocks that it needs.
#[derive(Clone)]
pub(crate) struct Kept {
    root: u32,
    name: Arc<str>,
    needs: Arc<[Arc<Block>]>,
}
impl Kept {
    /// The name of the project in that state.
    pub fn name(&self) -> &str {
        &self.name
    }
}
/// The blocks of a state while it is taken apart.
#[derive(Default)]
struct Needs {
    v: BTreeMap<u32, Arc<Block>>,
    last: Option<u32>,
}

// ------------------------------------------------------------------ numbers
fn put(v: &mut Vec<u8>, mut n: u64) {
    while n >= 0x80 {
        v.push(n as u8 | 0x80);
        n >>= 7
    }
    v.push(n as u8)
}
/// Small in both directions.
fn put_i(v: &mut Vec<u8>, n: i64) {
    put(v, (n << 1 ^ n >> 63) as u64)
}
struct Numbers<'a>(&'a [u8]);
impl Numbers<'_> {
    fn get(&mut self) -> Result<u64> {
        let mut n = 0u64;
        for k in 0..10 {
            let (b, rest) = self.0.split_first().context("a record is too short")?;
            self.0 = rest;
            n |= ((b & 0x7f) as u64) << (7 * k);
            if b & 0x80 == 0 {
                return Ok(n);
            }
        }
        bail!("a number is too long")
    }
    fn get_i(&mut self) -> Result<i64> {
        let n = self.get()?;
        Ok((n >> 1) as i64 ^ -((n & 1) as i64))
    }
    fn id(&mut self) -> Result<u32> {
        Ok(u32::try_from(self.get()?)?)
    }
    /// How many follow; each takes a byte at least.
    fn count(&mut self) -> Result<usize> {
        let n = self.get()? as usize;
        ensure!(n <= self.0.len(), "a record is too short");
        Ok(n)
    }
    fn text(&mut self) -> Result<String> {
        let n = self.count()?;
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(std::str::from_utf8(a)?.to_string())
    }
    fn ids(&mut self) -> Result<Vec<u32>> {
        (0..self.count()?).map(|_| self.id()).collect()
    }
    fn pairs(&mut self) -> Result<BTreeMap<Id, u32>> {
        let mut last = 0i64;
        (0..self.count()?)
            .map(|_| {
                last = last.wrapping_add(self.get_i()?);
                Ok((last as Id, self.id()?))
            })
            .collect()
    }
}
fn put_ids(v: &mut Vec<u8>, l: &[u32]) {
    put(v, l.len() as u64);
    l.iter().for_each(|x| put(v, *x as u64))
}
fn put_pairs(v: &mut Vec<u8>, l: &BTreeMap<Id, u32>) {
    put(v, l.len() as u64);
    let mut last = 0i64;
    for (id, x) in l {
        put_i(v, (*id as i64).wrapping_sub(last));
        last = *id as i64;
        put(v, *x as u64)
    }
}

// ------------------------------------------------------------------ states
/// A state whose objects are known: what others share with it is found by looking at it, without writing or reading anything.
struct Near {
    p: ProjectRef,
    kept: Kept,
    media: BTreeMap<Id, NearMedia>,
    comps: BTreeMap<Id, u32>,
    seqs: BTreeMap<Id, NearSeq>,
    stills: Vec<u32>,
    snaps: Vec<u32>,
    story: u32,
    scores: u32,
    /// Its timelines that are not read, as they are (`timelines`): an object + 1, 0 = none.
    unread: u32,
    /// Those timelines: what they were when it was put away, not what is read of them now.
    later: crate::timelines::Timelines,
}
#[derive(Clone)]
struct NearMedia {
    at: u32,
    light: u32,
    words: Vec<(u32, Arc<crate::Transcript>)>,
    seen: Vec<(u32, Arc<crate::seen::Seen>)>,
}
#[derive(Clone)]
struct NearSeq {
    at: u32,
    light: u32,
    tracks: BTreeMap<Id, NearTrack>,
}
#[derive(Clone)]
struct NearTrack {
    at: u32,
    light: u32,
    pieces: Arc<[Piece]>,
    /// Of every clip.
    bodies: Arc<[u32]>,
}
/// A piece of the list of a track.
#[derive(Clone)]
struct Piece {
    at: u32,
    len: usize,
    /// Of its first clip.
    start: i64,
    /// The blocks that it and its clips are in.
    needs: Arc<[u32]>,
}
#[derive(Default)]
struct Store {
    /// "<process>-<when it began>-<opening>"
    name: String,
    /// Bytes of a block.
    block: usize,
    blocks: Vec<Weak<Block>>,
    objects: Vec<At>,
    known: HashMap<(u64, u64), u32>,
    /// How large that may be before it is gone through.
    most: usize,
    fill: Vec<u8>,
    open: Option<Arc<Block>>,
    /// Packed blocks in memory, oldest first.
    memory: VecDeque<Weak<Block>>,
    /// Blocks that were read a moment ago.
    read: VecDeque<(u32, Arc<Vec<u8>>)>,
    /// The last ones that were taken apart, and that were put together.
    packed: VecDeque<Near>,
    shown: VecDeque<Near>,
    foreign: Vec<Arc<Foreign>>,
    /// Blocks that could not be read: nothing new builds on what is in them.
    bad: Vec<u32>,
}
/// How many clips of a track are a piece of its list, about.
const PIECE: u64 = 64;
/// Where a piece ends: the same clips make the same pieces wherever they are in the list.
fn ends(c: &Clip) -> bool {
    hash64(&c.id.to_le_bytes(), 0x91ece).is_multiple_of(PIECE)
}
/// Nothing but the place of the clip is another one. (Every field is named: a new one is decided about here.)
fn moved(a: &Clip, b: &Clip) -> bool {
    macro_rules! same {
        ($($f:ident)*) => {{
            let Clip { start: _, grade, versions, $($f,)* } = a;
            let one = |x: &Arc<Grade>, y: &Arc<Grade>| Arc::ptr_eq(x, y) || x == y;
            let grades = match (grade, &b.grade) {
                (Some(x), Some(y)) => one(x, y),
                (x, y) => x.is_none() && y.is_none(),
            };
            $(*$f == b.$f &&)* grades && versions.len() == b.versions.len() && versions.iter().zip(&b.versions).all(|(x, y)| one(x, y))
        }};
    }
    same!(by_ai id dur src_in link role kind media sequence comp runs stream conform_lock input burn others angle connected angle_grade grade_off takes take name enabled off_with label flags note speed reverse
        freeze preserve_pitch retime flow remap key_origin video fx shared group by_frame way trims gen_params generator stabilization audio afx channel_mode channel_order fade_in
        fade_out fade_in_part fade_out_part life head tail keys_go keys_from markers data words hdrs_beside looked shares_beside)
}
fn stand_by(l: &mut VecDeque<Near>, n: Near) {
    l.push_back(n);
    while l.len() > 2 {
        l.pop_front();
    }
}
/// Grades of a clip that are those of another state become the same objects: what compares grades sees at once that nothing changed.
fn share(c: &mut Clip, o: &Clip) {
    for g in c.grade.iter_mut().chain(&mut c.versions) {
        if let Some(x) = o.grade.iter().chain(&o.versions).find(|x| **x == *g) {
            *g = x.clone()
        }
    }
}
impl Store {
    fn needs(&self, n: &mut Needs, id: u32) -> Result<()> {
        let no = self.objects.get(id as usize).context("no such object")?.block;
        if n.last == Some(no) {
            return Ok(());
        }
        if let std::collections::btree_map::Entry::Vacant(e) = n.v.entry(no) {
            e.insert(self.blocks[no as usize].upgrade().context("a block is gone")?);
        }
        n.last = Some(no);
        Ok(())
    }
    fn block(&mut self, what: What, shared: &Arc<Shared>) -> Arc<Block> {
        let b = Arc::new(Block { no: self.blocks.len() as u32, what: Mutex::new(what), shared: shared.clone() });
        self.blocks.push(Arc::downgrade(&b));
        b
    }
    /// The number of an object that holds this.
    fn bytes_in(&mut self, n: &mut Needs, shared: &Arc<Shared>, d: &[u8]) -> Result<u32> {
        let key = (hash64(d, 0x5e7), hash64(d, 0xa11));
        if let Some(id) = self.known.get(&key).copied()
            && self.objects[id as usize].len as usize == d.len()
            && self.needs(n, id).is_ok()
        {
            return Ok(id);
        }
        let b = match &self.open {
            Some(b) => b.clone(),
            None => {
                let b = self.block(What::Open, shared);
                self.open = Some(b.clone());
                b
            }
        };
        let id = u32::try_from(self.objects.len())?;
        self.objects.push(At { block: b.no, at: u32::try_from(self.fill.len())?, len: u32::try_from(d.len())? });
        self.fill.extend_from_slice(d);
        self.known.insert(key, id);
        n.v.insert(b.no, b);
        n.last = None;
        if self.fill.len() >= self.block {
            self.seal(shared)
        }
        Ok(id)
    }
    /// The block that is being filled is full.
    fn seal(&mut self, shared: &Shared) {
        let Some(b) = self.open.take() else { return };
        let raw = std::mem::take(&mut self.fill);
        let p = Packed::new(&raw);
        shared.memory.fetch_add(p.d.len(), Relaxed);
        *b.what.lock() = What::Memory(p);
        self.memory.push_back(Arc::downgrade(&b));
        self.saw(b.no, Arc::new(raw));
        if self.memory.len() > 256 {
            self.memory.retain(|b| b.strong_count() > 0)
        }
        // (what nothing needs any more does not stay in the table for ever)
        if self.known.len() > self.most {
            let (objects, blocks) = (&self.objects, &self.blocks);
            self.known.retain(|_, id| blocks[objects[*id as usize].block as usize].strong_count() > 0);
            self.most = 2 * self.known.len().max(4096)
        }
    }
    fn saw(&mut self, no: u32, d: Arc<Vec<u8>>) -> Arc<Vec<u8>> {
        self.read.push_back((no, d.clone()));
        while self.read.len() > 4 {
            self.read.pop_front();
        }
        d
    }
    fn load(&mut self, no: u32) -> Result<Arc<Vec<u8>>> {
        if let Some(i) = self.read.iter().position(|r| r.0 == no) {
            let r = self.read.remove(i).context("no block")?;
            return Ok(self.saw(no, r.1));
        }
        let b = self.blocks.get(no as usize).and_then(Weak::upgrade).context("a block is gone")?;
        let (path, raw, len, sum) = match &*b.what.lock() {
            What::Memory(p) => {
                let p = p.clone();
                return Ok(self.saw(no, Arc::new(p.open()?)));
            }
            What::File { path, raw, len, sum, .. } => (path.clone(), *raw, *len, *sum),
            What::Open | What::Whole(..) => bail!("a block that cannot be read"),
        };
        match read_file(&path, len, sum).and_then(|d| Packed { d: d.into(), raw }.open()) {
            Ok(d) => Ok(self.saw(no, Arc::new(d))),
            Err(e) => {
                self.bad.push(no);
                Err(anyhow!("{}: {e:#}", path.display()))
            }
        }
    }
    /// A file could not be read: what else is not there any more either, and what comes from now on does not need any of it.
    fn mistrust(&mut self) {
        if self.bad.is_empty() {
            return;
        }
        let mut bad = std::mem::take(&mut self.bad);
        bad.extend(self.blocks.iter().filter_map(Weak::upgrade).filter(|b| !b.there(Duration::ZERO)).map(|b| b.no));
        let objects = &self.objects;
        self.known.retain(|_, id| !bad.contains(&objects[*id as usize].block));
        for l in [&mut self.packed, &mut self.shown] {
            l.retain(|x| !x.kept.needs.iter().any(|b| bad.contains(&b.no)))
        }
    }
    fn bytes(&mut self, id: u32) -> Result<Vec<u8>> {
        let a = *self.objects.get(id as usize).context("no such object")?;
        let r = a.at as usize..a.at as usize + a.len as usize;
        if self.open.as_ref().is_some_and(|b| b.no == a.block) {
            return Ok(self.fill.get(r).context("a block is too short")?.to_vec());
        }
        Ok(self.load(a.block)?.get(r).context("a block is too short")?.to_vec())
    }
    /// The number of an object that is this. What would not come back the same stays as it is.
    fn keep<T: Serialize + DeserializeOwned + PartialEq + Send + Sync + 'static>(&mut self, n: &mut Needs, shared: &Arc<Shared>, x: T) -> Result<u32> {
        let d = serde_json::to_vec(&x).unwrap_or_default();
        // (two that are written in the same way need not be the same)
        if serde_json::from_slice::<T>(&d).is_ok_and(|y| y == x) {
            return self.bytes_in(n, shared, &d);
        }
        logd!("undo", "a {} stays as it is", std::any::type_name::<T>());
        let about = 2 * d.len() + size_of::<T>();
        let b = self.block(What::Whole(Arc::new(x), about), shared);
        shared.memory.fetch_add(about, Relaxed);
        shared.whole.fetch_add(1, Relaxed);
        let id = u32::try_from(self.objects.len())?;
        self.objects.push(At { block: b.no, at: 0, len: 0 });
        n.v.insert(b.no, b);
        Ok(id)
    }
    /// The number of an object that is kept as it is, in memory: what is not to be written (`about`: how large it is, about).
    fn keep_as_it_is<T: Send + Sync + 'static>(&mut self, n: &mut Needs, shared: &Arc<Shared>, x: T) -> Result<u32> {
        let about = 256;
        let b = self.block(What::Whole(Arc::new(x), about), shared);
        shared.memory.fetch_add(about, Relaxed);
        shared.whole.fetch_add(1, Relaxed);
        let id = u32::try_from(self.objects.len())?;
        self.objects.push(At { block: b.no, at: 0, len: 0 });
        n.v.insert(b.no, b);
        Ok(id)
    }
    fn get<T: DeserializeOwned + Clone + Send + Sync + 'static>(&mut self, id: u32) -> Result<T> {
        let a = self.objects.get(id as usize).context("no such object")?;
        if let Some(b) = self.blocks[a.block as usize].upgrade()
            && let What::Whole(x, _) = &*b.what.lock()
        {
            return Ok(x.downcast_ref::<T>().context("another kind of object")?.clone());
        }
        Ok(serde_json::from_slice(&self.bytes(id)?)?)
    }
    // -------------------------------------------------------------- taking apart
    fn need(&self, n: &mut Needs, no: u32) -> Result<()> {
        if let std::collections::btree_map::Entry::Vacant(e) = n.v.entry(no) {
            e.insert(self.blocks[no as usize].upgrade().context("a block is gone")?);
        }
        Ok(())
    }
    fn piece(&self, at: u32, bodies: &[u32], start: i64) -> Piece {
        let mut needs: Vec<u32> = std::iter::once(&at).chain(bodies).map(|id| self.objects[*id as usize].block).collect();
        needs.sort_unstable();
        needs.dedup();
        Piece { at, len: bodies.len(), start, needs: needs.into() }
    }
    /// The objects of a track. `old`: the track in a state whose objects are known.
    fn track(&mut self, n: &mut Needs, shared: &Arc<Shared>, t: &Track, old: Option<(&Track, &NearTrack)>) -> Result<NearTrack> {
        let light = self.keep(n, shared, Track { clips: vec![], ..t.clone() })?;
        let mut bodies: Vec<u32> = Vec::with_capacity(t.clips.len());
        let mut pieces: Vec<Piece> = vec![];
        // its pieces, by the clip that each begins with
        let mut first = HashMap::new();
        if let Some((o, k)) = old {
            let mut from = 0;
            for p in k.pieces.iter() {
                first.insert(o.clips[from].id, (p, from));
                from += p.len
            }
        }
        let (mut i, mut at, mut table) = (0, 0, None::<HashMap<Id, usize>>);
        while i < t.clips.len() {
            let rest = &t.clips[i..];
            // a piece as it was, or moved as a whole
            if let Some((o, k)) = old
                && let Some((p, from)) = first.get(&rest[0].id).copied()
                && p.len <= rest.len()
                && (p.len == rest.len() || p.len as u64 == 4 * PIECE || ends(&rest[p.len - 1]))
            {
                let was = &o.clips[from..from + p.len];
                let by = rest[0].start.0.wrapping_sub(was[0].start.0);
                let mut both = rest.iter().zip(was);
                if both.all(|(a, b)| if Arc::ptr_eq(a, b) { by == 0 } else { a.start.0.wrapping_sub(b.start.0) == by && moved(a, b) }) {
                    for no in p.needs.iter() {
                        self.need(n, *no)?
                    }
                    bodies.extend_from_slice(&k.bodies[from..from + p.len]);
                    pieces.push(Piece { start: rest[0].start.0, ..p.clone() });
                    (i, at) = (i + p.len, from + p.len);
                    continue;
                }
            }
            let len = rest.iter().take(4 * PIECE as usize).position(|c| ends(c)).map_or(rest.len().min(4 * PIECE as usize), |k| k + 1);
            let mut d = vec![];
            put(&mut d, len as u64);
            let (mut body, mut start) = (0i64, rest[0].start.0);
            for c in &rest[..len] {
                let was = old.and_then(|(o, k)| {
                    let near = o.clips[at..].iter().take(4).position(|x| x.id == c.id).map(|i| at + i);
                    let i = near.or_else(|| table.get_or_insert_with(|| o.clips.iter().enumerate().map(|(i, x)| (x.id, i)).collect()).get(&c.id).copied())?;
                    at = i + 1;
                    (Arc::ptr_eq(c, &o.clips[i]) || moved(c, &o.clips[i])).then_some(k.bodies[i])
                });
                let b = match was {
                    Some(id) => id,
                    None => self.keep(n, shared, Clip { start: Time::ZERO, ..Clip::clone(c) })?,
                };
                self.needs(n, b)?;
                put_i(&mut d, b as i64 - body);
                put_i(&mut d, c.start.0.wrapping_sub(start));
                (body, start) = (b as i64, c.start.0);
                bodies.push(b)
            }
            let p = self.bytes_in(n, shared, &d)?;
            pieces.push(self.piece(p, &bodies[i..], rest[0].start.0));
            i += len
        }
        let mut v = vec![];
        put(&mut v, light as u64);
        put(&mut v, pieces.len() as u64);
        let (mut id, mut start) = (0i64, 0i64);
        for p in &pieces {
            put_i(&mut v, p.at as i64 - id);
            put_i(&mut v, p.start.wrapping_sub(start));
            (id, start) = (p.at as i64, p.start)
        }
        Ok(NearTrack { at: self.bytes_in(n, shared, &v)?, light, pieces: pieces.into(), bodies: bodies.into() })
    }
    fn pack(&mut self, shared: &Arc<Shared>, p: &ProjectRef) -> Result<Kept> {
        let (packed, shown) = (std::mem::take(&mut self.packed), std::mem::take(&mut self.shown));
        let near: Vec<&Near> = packed.iter().rev().chain(shown.iter().rev()).collect();
        let r = self.pack_by(shared, p, &near);
        (self.packed, self.shown) = (packed, shown);
        self.mistrust();
        let near = r?;
        let kept = near.kept.clone();
        stand_by(&mut self.packed, near);
        Ok(kept)
    }
    fn pack_by(&mut self, shared: &Arc<Shared>, p: &ProjectRef, near: &[&Near]) -> Result<Near> {
        let mut n = Needs::default();
        let mut media = BTreeMap::new();
        for (id, m) in &p.media {
            let known = near.iter().find(|x| x.p.media.get(id).is_some_and(|o| Arc::ptr_eq(o, m))).map(|x| x.media[id].clone());
            let of = match known {
                Some(of) => of,
                None => {
                    let word = |x: &&Near, t| x.media.get(id).and_then(|o| o.words.iter().find(|w| Arc::ptr_eq(&w.1, t))).map(|w| w.0);
                    let mut words = vec![];
                    for t in &m.transcripts {
                        let at = match near.iter().find_map(|x| word(x, t)) {
                            Some(at) => at,
                            None => self.keep(&mut n, shared, crate::Transcript::clone(t))?,
                        };
                        words.push((at, t.clone()))
                    }
                    let word = |x: &&Near, t| x.media.get(id).and_then(|o| o.seen.iter().find(|w| Arc::ptr_eq(&w.1, t))).map(|w| w.0);
                    let mut seen = vec![];
                    for s in &m.seen {
                        let at = match near.iter().find_map(|x| word(x, s)) {
                            Some(at) => at,
                            None => self.keep(&mut n, shared, crate::seen::Seen::clone(s))?,
                        };
                        seen.push((at, s.clone()))
                    }
                    // (what this session found of its file is put in when the state is shown)
                    let light = MediaItem { transcripts: vec![], seen: vec![], info: m.imported().clone(), replaced: None, offline: false, proxy_gone: false, ..MediaItem::clone(m) };
                    let light = self.keep(&mut n, shared, light)?;
                    let mut v = vec![];
                    put(&mut v, light as u64);
                    put_ids(&mut v, &words.iter().map(|w| w.0).collect::<Vec<_>>());
                    put_ids(&mut v, &seen.iter().map(|w| w.0).collect::<Vec<_>>());
                    NearMedia { at: self.bytes_in(&mut n, shared, &v)?, light, words, seen }
                }
            };
            for id in [of.at, of.light].into_iter().chain(of.words.iter().map(|w| w.0)).chain(of.seen.iter().map(|w| w.0)) {
                self.needs(&mut n, id)?
            }
            media.insert(*id, of);
        }
        let mut comps = BTreeMap::new();
        for (id, c) in &p.comps {
            let known = near.iter().find(|x| x.p.comps.get(id).is_some_and(|o| Arc::ptr_eq(o, c))).map(|x| x.comps[id]);
            let at = known.map_or_else(|| self.keep(&mut n, shared, crate::comp::Comp::clone(c)), Ok)?;
            self.needs(&mut n, at)?;
            comps.insert(*id, at);
        }
        let mut seqs = BTreeMap::new();
        // (each timeline is asked once whether it is read: one that another thread reads meanwhile is kept one way or the other, never neither)
        let parts = p.sequences.parted();
        for (id, s) in &parts.read {
            let s = self.sequence(&mut n, shared, s, near)?;
            seqs.insert(**id, s);
        }
        // (timelines that are not read are kept as they are, the text of their file: they are not read for it)
        let later = parts.unread_only();
        drop(parts);
        let unread = match later.is_empty() {
            true => 0,
            false => match near.iter().find(|x| x.unread != 0 && x.later.same_slots(&later)) {
                Some(x) => {
                    self.needs(&mut n, x.unread - 1)?;
                    x.unread
                }
                None => self.keep_as_it_is(&mut n, shared, later.clone())? + 1,
            },
        };
        let mut stills = vec![];
        for s in &p.stills {
            let known = near.iter().find_map(|x| x.p.stills.iter().zip(&x.stills).find(|(o, _)| o.id == s.id && Arc::ptr_eq(&o.grade, &s.grade) && *o == s).map(|o| *o.1));
            let at = known.map_or_else(|| self.keep(&mut n, shared, s.clone()), Ok)?;
            self.needs(&mut n, at)?;
            stills.push(at)
        }
        let mut snaps = vec![];
        let nothing = crate::states::NamedState::default();
        for s in &p.snapshots {
            let light = |s: &Snapshot| Snapshot { state: nothing.clone(), ..s.clone() };
            let known = near.iter().find_map(|x| x.p.snapshots.iter().zip(&x.snaps).find(|(o, _)| o.state.same(&s.state) && light(o) == light(s)).map(|o| *o.1));
            let at = known.map_or_else(|| self.keep(&mut n, shared, s.clone()), Ok)?;
            self.needs(&mut n, at)?;
            snaps.push(at)
        }
        let story = match near.iter().find(|x| Arc::ptr_eq(&x.p.story, &p.story)) {
            Some(x) => x.story,
            None => self.keep(&mut n, shared, crate::story::Story::clone(&p.story))?,
        };
        self.needs(&mut n, story)?;
        let scores = match near.iter().find(|x| Arc::ptr_eq(&x.p.scores, &p.scores)) {
            Some(x) => x.scores,
            None => self.keep(&mut n, shared, Vec::clone(&p.scores))?,
        };
        self.needs(&mut n, scores)?;
        let foreign = self.foreign.iter().position(|f| Arc::ptr_eq(f, &p.foreign)).unwrap_or_else(|| {
            self.foreign.push(p.foreign.clone());
            self.foreign.len() - 1
        });
        let light = Project {
            path: String::new(),
            foreign: Default::default(),
            media: Default::default(),
            sequences: Default::default(),
            comps: Default::default(),
            stills: vec![],
            snapshots: vec![],
            story: Default::default(),
            scores: Default::default(),
            ..Project::clone(p)
        };
        let mut v = vec![];
        put(&mut v, self.keep(&mut n, shared, light)? as u64);
        put(&mut v, foreign as u64);
        put(&mut v, p.path.len() as u64);
        v.extend_from_slice(p.path.as_bytes());
        put_pairs(&mut v, &media.iter().map(|(id, m)| (*id, m.at)).collect());
        put_pairs(&mut v, &comps);
        put_pairs(&mut v, &seqs.iter().map(|(id, s)| (*id, s.at)).collect());
        put_ids(&mut v, &stills);
        put_ids(&mut v, &snaps);
        put(&mut v, story as u64);
        put(&mut v, scores as u64);
        put(&mut v, unread as u64);
        let root = self.bytes_in(&mut n, shared, &v)?;
        // consecutive states need the same blocks, mostly
        let same = near.iter().find(|x| x.kept.needs.len() == n.v.len() && x.kept.needs.iter().zip(n.v.keys()).all(|(a, b)| a.no == *b));
        let needs = same.map_or_else(|| n.v.into_values().collect(), |x| x.kept.needs.clone());
        let name = near.iter().find(|x| x.p.name == p.name).map_or_else(|| p.name.as_str().into(), |x| x.kept.name.clone());
        Ok(Near { p: p.clone(), kept: Kept { root, name, needs }, media, comps, seqs, stills, snaps, story, scores, unread, later })
    }
    fn sequence(&mut self, n: &mut Needs, shared: &Arc<Shared>, s: &SequenceRef, near: &[&Near]) -> Result<NearSeq> {
        let mut tracks = BTreeMap::new();
        for t in s.tracks() {
            let known = near.iter().find_map(|x| {
                x.p.sequences.read_get(&s.id)?.track(t.id).filter(|o| Arc::ptr_eq(o, t))?;
                x.seqs.get(&s.id)?.tracks.get(&t.id).cloned()
            });
            let of = match known {
                Some(of) => of,
                None => {
                    let old = near.iter().find_map(|x| Some((x.p.sequences.read_get(&s.id)?.track(t.id)?, x.seqs.get(&s.id)?.tracks.get(&t.id)?)));
                    self.track(n, shared, t, old.map(|(t, o)| (&**t, o)))?
                }
            };
            self.needs(n, of.at)?;
            self.needs(n, of.light)?;
            for no in of.pieces.iter().flat_map(|p| p.needs.iter()) {
                self.need(n, *no)?
            }
            tracks.insert(t.id, of);
        }
        let light = Sequence { video: vec![], audio: vec![], subs: vec![], ..Sequence::clone(s) };
        let light = self.keep(n, shared, light)?;
        let mut v = vec![];
        put(&mut v, light as u64);
        for l in [&s.video, &s.audio, &s.subs] {
            put_ids(&mut v, &l.iter().map(|t| tracks[&t.id].at).collect::<Vec<_>>())
        }
        // (what hands did stays the same from ripple to ripple)
        let (hands, opened) = crate::went::keep(s);
        put(&mut v, self.bytes_in(n, shared, hands.as_bytes())? as u64);
        v.extend_from_slice(opened.as_bytes());
        Ok(NearSeq { at: self.bytes_in(n, shared, &v)?, light, tracks })
    }
    // -------------------------------------------------------------- putting together
    fn unpack(&mut self, kept: &Kept) -> Result<ProjectRef> {
        if let Some(x) = self.shown.iter().chain(&self.packed).find(|x| x.kept.root == kept.root) {
            return Ok(x.p.clone());
        }
        let (packed, shown) = (std::mem::take(&mut self.packed), std::mem::take(&mut self.shown));
        let near: Vec<&Near> = shown.iter().rev().chain(packed.iter().rev()).collect();
        let r = self.unpack_by(kept, &near);
        (self.packed, self.shown) = (packed, shown);
        self.mistrust();
        let near = r?;
        let p = near.p.clone();
        stand_by(&mut self.shown, near);
        Ok(p)
    }
    fn unpack_by(&mut self, kept: &Kept, near: &[&Near]) -> Result<Near> {
        let d = self.bytes(kept.root)?;
        let mut r = Numbers(&d);
        let mut p: Project = self.get(r.id()?)?;
        p.foreign = self.foreign.get(r.get()? as usize).context("no such notes")?.clone();
        p.path = r.text()?;
        let (items, comps, timelines) = (r.pairs()?, r.pairs()?, r.pairs()?);
        let (stills, snaps, story, scores, unread) = (r.ids()?, r.ids()?, r.id()?, r.id()?, r.id()?);
        let mut media = BTreeMap::new();
        for (id, at) in &items {
            let (m, of) = match near.iter().find(|x| x.media.get(id).is_some_and(|m| m.at == *at)) {
                Some(x) => (x.p.media[id].clone(), x.media[id].clone()),
                None => {
                    let d = self.bytes(*at)?;
                    let mut r = Numbers(&d);
                    let light = r.id()?;
                    let mut m: MediaItem = self.get(light)?;
                    let mut words = vec![];
                    for t in r.ids()? {
                        let known = near.iter().find_map(|x| x.media.get(id)?.words.iter().find(|w| w.0 == t).map(|w| w.1.clone()));
                        let w = known.map_or_else(|| self.get::<crate::Transcript>(t).map(Arc::new), Ok)?;
                        words.push((t, w.clone()));
                        m.transcripts.push(w)
                    }
                    let mut seen = vec![];
                    for s in r.ids()? {
                        let known = near.iter().find_map(|x| x.media.get(id)?.seen.iter().find(|w| w.0 == s).map(|w| w.1.clone()));
                        let w = known.map_or_else(|| self.get::<crate::seen::Seen>(s).map(Arc::new), Ok)?;
                        seen.push((s, w.clone()));
                        m.seen.push(w)
                    }
                    (Arc::new(m), NearMedia { at: *at, light, words, seen })
                }
            };
            p.media.insert(*id, m);
            media.insert(*id, of);
        }
        for (id, at) in &comps {
            let c = match near.iter().find(|x| x.comps.get(id) == Some(at)) {
                Some(x) => x.p.comps[id].clone(),
                None => Arc::new(self.get::<crate::comp::Comp>(*at)?),
            };
            p.comps.insert(*id, c);
        }
        let mut seqs = BTreeMap::new();
        for (id, at) in &timelines {
            let (s, n) = match near.iter().find(|x| x.seqs.get(id).is_some_and(|s| s.at == *at)) {
                Some(x) => (x.p.sequences[id].clone(), x.seqs[id].clone()),
                None => self.sequence_back(*id, *at, near)?,
            };
            p.sequences.insert(*id, s);
            seqs.insert(*id, n);
        }
        for at in &stills {
            let known = near.iter().find_map(|x| x.stills.iter().position(|s| s == at).map(|i| x.p.stills[i].clone()));
            let s = known.map_or_else(|| self.get::<Still>(*at), Ok)?;
            p.stills.push(s)
        }
        for at in &snaps {
            let known = near.iter().find_map(|x| x.snaps.iter().position(|s| s == at).map(|i| x.p.snapshots[i].clone()));
            let s = known.map_or_else(|| self.get::<Snapshot>(*at), Ok)?;
            p.snapshots.push(s)
        }
        p.story = match near.iter().find(|x| x.story == story) {
            Some(x) => x.p.story.clone(),
            None => Arc::new(self.get::<crate::story::Story>(story)?),
        };
        p.scores = match near.iter().find(|x| x.scores == scores) {
            Some(x) => x.p.scores.clone(),
            None => Arc::new(self.get::<Vec<crate::score::Score>>(scores)?),
        };
        let later = match unread {
            0 => Default::default(),
            _ => self.get::<crate::timelines::Timelines>(unread - 1)?,
        };
        // (what was read since in it is read in this one too, and the same object: those that it has read stay)
        p.sequences.join(later.clone());
        Ok(Near { p: Arc::new(p), kept: kept.clone(), media, comps, seqs, stills, snaps, story, scores, unread, later })
    }
    fn sequence_back(&mut self, id: Id, at: u32, near: &[&Near]) -> Result<(SequenceRef, NearSeq)> {
        let d = self.bytes(at)?;
        let mut r = Numbers(&d);
        let light = r.id()?;
        let mut s: Sequence = self.get(light)?;
        let mut tracks = BTreeMap::new();
        // clips of states that are there, by their objects
        let mut clips: Option<HashMap<u32, ClipRef>> = None;
        for k in 0..3 {
            for at in r.ids()? {
                let known = near.iter().find_map(|x| {
                    let (t, of) = x.seqs.get(&id)?.tracks.iter().find(|t| t.1.at == at)?;
                    Some((x.p.sequences.read_get(&id)?.track(*t)?.clone(), of.clone()))
                });
                let (t, of) = match known {
                    Some(k) => k,
                    None => {
                        let there = clips.get_or_insert_with(|| {
                            let mut m = HashMap::new();
                            for x in near.iter().rev() {
                                let (Some(s), Some(o)) = (x.p.sequences.read_get(&id), x.seqs.get(&id)) else { continue };
                                for t in s.tracks() {
                                    if let Some(o) = o.tracks.get(&t.id) {
                                        m.extend(o.bodies.iter().copied().zip(t.clips.iter().cloned()))
                                    }
                                }
                            }
                            m
                        });
                        self.track_back(at, there)?
                    }
                };
                tracks.insert(t.id, of);
                [&mut s.video, &mut s.audio, &mut s.subs][k].push(t)
            }
        }
        let hands = r.id()?;
        s.went = crate::went::kept(s.rate, &self.bytes(hands)?, r.0);
        Ok((Arc::new(s), NearSeq { at, light, tracks }))
    }
    fn track_back(&mut self, at: u32, there: &HashMap<u32, ClipRef>) -> Result<(TrackRef, NearTrack)> {
        let d = self.bytes(at)?;
        let mut r = Numbers(&d);
        let light = r.id()?;
        let mut t: Track = self.get(light)?;
        let (mut bodies, mut pieces) = (vec![], vec![]);
        let (mut piece, mut begin) = (0i64, 0i64);
        let mut by_id = None;
        for _ in 0..r.count()? {
            piece += r.get_i()?;
            begin = begin.wrapping_add(r.get_i()?);
            let from = bodies.len();
            let d = self.bytes(u32::try_from(piece)?)?;
            let mut r = Numbers(&d);
            let (mut body, mut start) = (0i64, begin);
            for _ in 0..r.count()? {
                body += r.get_i()?;
                start = start.wrapping_add(r.get_i()?);
                let b = u32::try_from(body)?;
                let c = match there.get(&b) {
                    Some(c) if c.start.0 == start => c.clone(),
                    Some(c) => Arc::new(Clip { start: Time(start), ..Clip::clone(c) }),
                    None => {
                        let mut c = Clip { start: Time(start), ..self.get::<Clip>(b)? };
                        if c.grade.is_some() || !c.versions.is_empty() {
                            let l = by_id.get_or_insert_with(|| there.values().map(|c| (c.id, c)).collect::<HashMap<_, _>>());
                            if let Some(o) = l.get(&c.id) {
                                share(&mut c, o)
                            }
                        }
                        Arc::new(c)
                    }
                };
                t.clips.push(c);
                bodies.push(b)
            }
            pieces.push(self.piece(u32::try_from(piece)?, &bodies[from..], begin))
        }
        Ok((Arc::new(t), NearTrack { at, light, pieces: pieces.into(), bodies: bodies.into() }))
    }
}

// ------------------------------------------------------------------ files
const MAGIC: &[u8; 8] = b"PNSTEPS1";
fn full() -> std::io::Error {
    std::io::Error::from_raw_os_error(28)
}
fn read_file(p: &Path, len: usize, sum: u64) -> Result<Vec<u8>> {
    let d = std::fs::read(p)?;
    ensure!(d.len() == len + MAGIC.len(), "the file of older steps has {} bytes instead of {}", d.len(), len + MAGIC.len());
    ensure!(d.starts_with(MAGIC) && hash64(&d[MAGIC.len()..], 0x57e9) == sum, "the file of older steps is damaged");
    Ok(d[MAGIC.len()..].to_vec())
}
/// A new file of the cache, with nothing in it that anybody else wrote.
fn write_file(name: &str, d: &[u8], free: u64) -> Result<PathBuf> {
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    let dir = cache_dir().join("undo");
    let said = |p: &Path, e: std::io::Error| anyhow!("{}: {e}", p.display());
    if fault::take("undo.write") {
        return Err(said(&dir, full()));
    }
    match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
        Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => return Err(said(&dir, e)),
        _ => {}
    }
    if let Some(f) = sys::free_space(&dir) {
        ensure!(f >= free.saturating_add(d.len() as u64), "{}: only {} MB are free on the disk", dir.display(), f >> 20)
    }
    let p = dir.join(name);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&p).map_err(|e| said(&p, e))?;
    let half = fault::take("undo.half");
    let r = f.write_all(MAGIC).and_then(|_| if half { Err(full()) } else { f.write_all(d) });
    if let Err(e) = r {
        let _ = std::fs::remove_file(&p);
        return Err(said(&p, e));
    }
    Ok(p)
}
/// Whose files they are: this process.
fn own() -> String {
    format!("{}-{}", std::process::id(), sys::process_began(std::process::id() as i32).unwrap_or(0))
}
/// The process that made it does not live any more.
fn left(name: &str) -> bool {
    let mut p = name.split('-');
    let (Some(pid), Some(began)) = (p.next().and_then(|x| x.parse::<i32>().ok()), p.next().and_then(|x| x.parse::<u64>().ok())) else { return false };
    if pid == std::process::id() as i32 {
        // (one that had this number before)
        return sys::process_began(pid).is_some_and(|b| b != began);
    }
    // (where it cannot be told when it began, it counts as alive)
    !sys::process_alive(pid) || sys::process_began(pid).is_some_and(|b| b != began)
}
/// What processes that ended without tidying up have left; once in a process, before it writes for the first time.
fn sweep() {
    static SWEPT: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);
    let d = cache_dir();
    let mut s = SWEPT.lock();
    if !s.contains(&d) {
        s.push(d);
        let n = cache::sweep("undo", &left);
        if n > 0 {
            logd!("undo", "{n} files of earlier sessions were removed")
        }
    }
}

// ------------------------------------------------------------------ the whole
/// What a document keeps of its history outside of the window.
pub(crate) struct Past {
    shared: Arc<Shared>,
    store: Mutex<Store>,
    /// Bytes of the states in the window, and those of the current one.
    pub held: AtomicUsize,
    pub own: AtomicUsize,
    /// Somebody puts states away.
    pub busy: std::sync::atomic::AtomicBool,
    pub turn: Mutex<()>,
    writing: Mutex<()>,
    /// Who does it runs in the class of who waits for it.
    waited: sys::Waited,
    spent: AtomicU64,
    /// More than may be was left in memory when it was written.
    tight: std::sync::atomic::AtomicBool,
    /// The process ends.
    ended: std::sync::atomic::AtomicBool,
    limits: Mutex<Limits>,
    /// Why nothing can be written, and when it is tried again.
    full: Mutex<Option<(String, Instant)>>,
    gone: Mutex<Gone>,
}
#[derive(Default)]
struct Gone {
    steps: usize,
    why: String,
    lost: usize,
    lost_why: String,
    news: Option<News>,
    told: bool,
}
pub(crate) struct AtWork<'a> {
    _in: Option<sys::Inside<'a>>,
    past: &'a Past,
    since: Duration,
}
impl Drop for AtWork<'_> {
    fn drop(&mut self) {
        self.past.spent.fetch_add((sys::thread_time() - self.since).as_nanos() as u64, Relaxed);
    }
}
/// How long a file that was there counts as being there.
const LATELY: Duration = Duration::from_secs(1);
/// How long nothing is written after it did not work.
const PAUSE: Duration = Duration::from_secs(5);
impl Past {
    pub fn new(limits: Limits) -> Arc<Past> {
        static OPENINGS: AtomicU64 = AtomicU64::new(1);
        let name = format!("{}-{}", own(), OPENINGS.fetch_add(1, Relaxed));
        Arc::new(Past {
            shared: Default::default(),
            store: Mutex::new(Store { name, block: limits.block, most: 8192, ..Default::default() }),
            held: Default::default(),
            own: Default::default(),
            busy: Default::default(),
            turn: Default::default(),
            writing: Default::default(),
            waited: Default::default(),
            spent: Default::default(),
            tight: Default::default(),
            ended: Default::default(),
            limits: Mutex::new(limits),
            full: Default::default(),
            gone: Default::default(),
        })
    }
    /// Bytes of the window that can be put away.
    pub fn more(&self) -> usize {
        self.held.load(Relaxed).saturating_sub(self.own.load(Relaxed))
    }
    pub fn limits(&self) -> Limits {
        *self.limits.lock()
    }
    pub fn set_limits(&self, l: Limits) {
        self.store.lock().block = l.block;
        *self.limits.lock() = l
    }
    pub fn pack(&self, p: &ProjectRef) -> Result<Kept> {
        let mut s = self.store.lock();
        for _ in 0..4 {
            let k = s.pack(&self.shared, p)?;
            // (what it shares with others may have gone from the disk meanwhile)
            let bad: Vec<u32> = k.needs.iter().filter(|b| !b.there(LATELY)).map(|b| b.no).collect();
            if bad.is_empty() {
                return Ok(k);
            }
            s.bad.extend(bad);
            s.mistrust()
        }
        bail!("the files of older steps go while they are written")
    }
    /// What it needs is there, as far as that can be seen without reading it.
    pub fn sound(&self, k: &Kept) -> bool {
        k.needs.iter().all(|b| b.there(LATELY))
    }
    /// On this thread states are put away until the answer is dropped. `alone`: it does nothing else, and who waits for it makes it run.
    pub fn enter(&self, alone: bool) -> AtWork<'_> {
        AtWork { _in: alone.then(|| self.waited.enter()), past: self, since: sys::thread_time() }
    }
    /// Somebody waits for what is done there.
    pub fn wait(&self) {
        self.waited.lift(sys::Qos::UserInteractive);
    }
    pub fn unpack(&self, k: &Kept) -> Result<ProjectRef> {
        let mut s = match self.store.try_lock() {
            Some(s) => s,
            None => {
                self.wait();
                self.store.lock()
            }
        };
        s.unpack(k)
    }
    /// The files that there are now.
    pub fn files(&self) -> Vec<PathBuf> {
        let blocks: Vec<_> = self.store.lock().blocks.iter().filter_map(Weak::upgrade).collect();
        let path = |b: &Arc<Block>| match &*b.what.lock() {
            What::File { path, .. } => Some(path.clone()),
            _ => None,
        };
        blocks.iter().filter_map(path).collect()
    }
    /// Nothing is read back any more: the files go.
    pub fn end(&self) {
        self.ended.store(true, Relaxed);
        for p in self.files() {
            let _ = std::fs::remove_file(p);
        }
        self.shared.empty()
    }
    /// Writes what is too much for the memory into files.
    pub fn write_out(&self) {
        if self.ended.load(Relaxed) {
            return;
        }
        // (one at a time)
        let Some(_turn) = self.writing.try_lock() else { return };
        self.try_again();
        let l = self.limits();
        if self.shared.memory.load(Relaxed) <= l.packed {
            return;
        }
        let wait = self.full.lock().as_ref().is_some_and(|f| Instant::now() < f.1);
        // (a new file system, a little less in memory: not for every step again)
        while !wait && self.shared.memory.load(Relaxed) > l.packed / 2 {
            let (b, name) = {
                let mut s = self.store.lock();
                let Some(b) = s.memory.pop_front() else { break };
                let Some(b) = b.upgrade() else { continue };
                let name = format!("{}-{}.steps", s.name, b.no);
                (b, name)
            };
            let p = match &*b.what.lock() {
                What::Memory(p) => p.clone(),
                _ => continue,
            };
            sweep();
            match write_file(&name, &p.d, l.free) {
                Ok(path) => {
                    self.shared.memory.fetch_sub(p.d.len(), Relaxed);
                    self.shared.disk.fetch_add(p.d.len() as u64, Relaxed);
                    self.shared.files.fetch_add(1, Relaxed);
                    *b.what.lock() = What::File { path, raw: p.raw, len: p.d.len(), sum: hash64(&p.d, 0x57e9), seen: Instant::now() };
                    *self.full.lock() = None;
                    self.gone.lock().told = false
                }
                Err(e) => {
                    self.store.lock().memory.push_front(Arc::downgrade(&b));
                    let why = format!("{e:#}");
                    logw!("undo", "older steps cannot be written: {why}");
                    let mut g = self.gone.lock();
                    if !g.told {
                        g.told = true;
                        g.news = Some(News::Full(why.clone()))
                    }
                    *self.full.lock() = Some((why, Instant::now() + PAUSE));
                    break;
                }
            }
        }
        self.tight.store(self.shared.memory.load(Relaxed) > l.most, Relaxed)
    }
    /// The files that nothing needs go, and what was full has room again.
    fn try_again(&self) {
        if !self.shared.trash.lock().is_empty() {
            self.shared.empty();
            if let Some(f) = self.full.lock().as_mut() {
                f.1 = Instant::now()
            }
        }
    }
    /// Files are about to go.
    pub fn frees(&self) -> bool {
        !self.shared.trash.lock().is_empty()
    }
    /// More is in memory than may be, also without `gone` bytes of the window, and nothing of it can be written now.
    pub fn over(&self, gone: usize) -> bool {
        let l = self.limits();
        let m = self.shared.memory.load(Relaxed);
        // (the window is larger than it may be for a moment only, unless states cannot be put away)
        if self.held.load(Relaxed).saturating_sub(gone) > l.window.saturating_mul(4).saturating_add(l.most) {
            return true;
        }
        m > l.most && self.tight.load(Relaxed) && self.full.lock().as_ref().is_none_or(|f| Instant::now() < f.1)
    }
    /// The oldest steps had to go.
    pub fn went(&self, n: usize) {
        let why = self.full.lock().as_ref().map_or_else(|| "they cannot be kept in a smaller form".into(), |f| f.0.clone());
        let mut g = self.gone.lock();
        g.steps += n;
        g.why = why
    }
    /// A step could not be read back.
    pub fn lost(&self, label: &str, why: &AnyError) {
        let mut g = self.gone.lock();
        g.lost += 1;
        g.lost_why = format!("{why:#}");
        g.news = Some(News::Lost { label: label.into(), why: g.lost_why.clone() })
    }
    pub fn news(&self) -> Option<News> {
        self.gone.lock().news.take()
    }
    pub fn room(&self) -> Room {
        // (not worth waiting for)
        let filling = self.store.try_lock().map_or(0, |s| s.fill.len());
        let full = self.full.lock().as_ref().map_or(String::new(), |f| f.0.clone());
        let g = self.gone.lock();
        Room {
            window_bytes: self.held.load(Relaxed),
            own_bytes: self.own.load(Relaxed),
            packed_bytes: self.shared.memory.load(Relaxed) + filling,
            files: self.shared.files.load(Relaxed),
            file_bytes: self.shared.disk.load(Relaxed),
            whole: self.shared.whole.load(Relaxed),
            gone: g.steps,
            why: g.why.clone(),
            lost: g.lost,
            lost_why: g.lost_why.clone(),
            full,
            spent: Duration::from_nanos(self.spent.load(Relaxed)),
            ..Default::default()
        }
    }
}
#[cfg(test)]
mod kept_unread {
    use super::*;
    use crate::*;
    /// A film of reels that are read later (core-scale, `timelines`), opened from its file.
    fn opened(dir: &std::path::Path) -> ProjectRef {
        let r = pn_base::FrameRate::new(25, 1);
        let mut p = Project { name: "Kept".into(), ..Project::for_new() };
        let m = p.add_media(MediaItem { name: "M.MOV".into(), path: "/no/such/disk/M.MOV".into(), offline: true, ..Default::default() });
        for n in 0..6 {
            let clips = (0..20).map(|i| Arc::new(Clip { id: p.new_id(), media: m, name: format!("c{i}"), start: r.from_frame(50 * i), dur: r.from_frame(50), ..Default::default() })).collect();
            let t = Arc::new(Track { id: p.new_id(), kind: TrackKind::Video, clips, ..Default::default() });
            p.active_sequence = p.add_sequence(Sequence { name: format!("Reel {n}"), rate: r, width: 320, height: 180, video: vec![t], ..Default::default() });
        }
        let f = dir.join("kept.pounce");
        Document::new(p).save(Some(&f)).unwrap();
        Arc::new(crate::serialize::load_project(&f).unwrap())
    }
    /// A state is put away while a reel is not read; the reel is read (a person opens it, another thread reads it) and a state without it is put away;
    /// two more states, so that neither is near any more. The state without the reel comes back without it: what the first kept of its unread reels is
    /// what they were then, and the second has none of it that it has not (`Near::later`), though both have the same unread now.
    #[test]
    fn a_state_keeps_the_reels_that_were_not_read_when_it_was_put_away() {
        let dir = std::env::temp_dir().join(format!("pounce-kept-unread-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p0 = opened(&dir);
        let reel = *p0.sequences.all_keys().find(|k| !p0.sequences.is_read(k)).unwrap();
        assert!(p0.sequences.unread() >= 4, "read later");
        let past = Past::new(Limits { window: 0, ..Default::default() });
        let renamed = |p: &ProjectRef, n: &str| Arc::new(Project { name: n.into(), ..Project::clone(p) });
        past.pack(&p0).unwrap();
        // (read meanwhile, in every state that has it)
        let _ = p0.sequences.get(&reel);
        let mut s = p0.sequences.clone();
        s.retain_ids(|k| *k != reel);
        let p1 = Arc::new(Project { sequences: s, name: "Without".into(), ..Project::clone(&p0) });
        let k1 = past.pack(&p1).unwrap();
        past.pack(&renamed(&p1, "Two")).unwrap();
        past.pack(&renamed(&p1, "Three")).unwrap();
        let back = past.unpack(&k1).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!back.sequences.contains_key(&reel), "the state without the reel came back with it");
        assert_eq!(back.sequences.len(), p1.sequences.len());
    }
}
