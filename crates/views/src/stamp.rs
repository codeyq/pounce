//! Content hashes: what a picture depends on. The same hash never needs its picture made twice, and an edit asks only for the pictures it
//! changed (E-6).
use crate::session::Session;
use pn_base::*;
use pn_model::*;
use pn_ui::prelude::Ui;
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

fn json<T: serde::Serialize>(x: &T) -> u64 {
    hash64(&serde_json::to_vec(x).unwrap_or_default(), 1)
}
pub fn mix(a: u64, b: u64) -> u64 {
    let mut h = StableHasher::default();
    (a, b).hash(&mut h);
    h.finish()
}
struct ClipEntry {
    clip: ClipRef,
    media: Option<Arc<MediaItem>>,
    /// Without its grade.
    body: u64,
    whole: u64,
}
type Nodes = Arc<HashMap<Id, u64>>;
#[derive(Default)]
struct Cache {
    /// Colour settings, camera rules, groups, size and grade of the timeline.
    frame: Option<(ProjectRef, u64)>,
    /// The same of albums that are not open.
    albums: HashMap<Id, (ProjectRef, u64)>,
    clips: HashMap<Id, ClipEntry>,
    nodes: HashMap<(Id, usize), (Arc<Grade>, Nodes)>,
    objects: Objects,
}
thread_local! {
    static CACHE: RefCell<Cache> = RefCell::default();
}
fn frame(c: &mut Cache, s: &Session) -> u64 {
    match &c.frame {
        Some((p, h)) if Arc::ptr_eq(p, &s.f.p) => *h,
        _ => {
            let p = &s.f.p;
            let seq = s.seq().map(|q| json(&(q.id, q.width, q.height, &q.grade, q.scaling, &q.output, q.peak_nits)));
            let h = mix(json(&(&p.color, &p.camera_rules, &p.groups)), seq.unwrap_or(0));
            c.frame = Some((p.clone(), h));
            h
        }
    }
}
/// What a picture of a media item depends on.
fn media_hash(m: &MediaItem) -> u64 {
    json(&(&m.path, m.info.stamp(), &m.pipeline, m.color_space(), m.full_range(), m.exposure.to_bits(), m.offline, m.measured.iter().map(|h| (h.stream, hash64(&h.levels, h.beats.len() as u64))).collect::<Vec<_>>()))
}
/// Hashes of objects, as long as they are the same objects.
#[derive(Default)]
struct Objects {
    comps: HashMap<Id, (pn_model::comp::CompRef, u64)>,
    seqs: HashMap<Id, (SequenceRef, u64)>,
    media: HashMap<Id, (Arc<MediaItem>, u64)>,
}
fn kept<T>(map: &mut HashMap<Id, (Arc<T>, u64)>, id: Id, x: &Arc<T>, make: impl FnOnce(&T) -> u64) -> u64 {
    match map.get(&id) {
        Some((o, h)) if Arc::ptr_eq(o, x) => *h,
        _ => {
            if map.len() > 4000 {
                map.clear()
            }
            let h = make(x);
            map.insert(id, (x.clone(), h));
            h
        }
    }
}
impl Objects {
    /// What a clip shows beside itself, its own media and its group: compositions and what they load, nested timelines, what its parameters are
    /// linked to. 0: nothing.
    fn beyond(&mut self, p: &Project, seq: &Sequence, clip: &Clip) -> u64 {
        if !p.reaches_far(clip) {
            return 0;
        }
        let mut h = 1;
        for r in p.reach(seq.id, clip) {
            let x = match r {
                Reach::Comp(i) => p.comp(i).map(|g| kept(&mut self.comps, i, g, |g| json(g))),
                Reach::Timeline(i) => p.seq(i).map(|s| kept(&mut self.seqs, i, s, |s| json(s))),
                Reach::Media(i) => p.media.get(&i).map(|m| kept(&mut self.media, i, m, media_hash)),
                Reach::Group(i) => p.groups.iter().find(|g| g.id == i).map(json),
                Reach::Clip(i) => seq.clip(i).map(|c| json(&**c)),
                Reach::Score(i) => p.scores.iter().find(|s| s.id == i).map(json),
            };
            h = mix(h, mix(json(&r), x.unwrap_or(0)))
        }
        h
    }
}
/// What a composition is, with what it loads.
pub fn comp(s: &Session, g: &pn_model::comp::CompRef) -> u64 {
    CACHE.with_borrow_mut(|c| {
        let own = kept(&mut c.objects.comps, g.id, g, |g| json(g));
        let Some(q) = s.seq() else { return own };
        let shown = Clip { kind: ClipKind::Comp, comp: g.id, ..Default::default() };
        mix(own, c.objects.beyond(&s.f.p, q, &shown))
    })
}
fn entry(c: &mut Cache, s: &Session, id: Id) -> Option<(u64, u64)> {
    let (q, clip) = (s.seq()?, s.seq()?.clip(id)?);
    let extra = c.objects.beyond(&s.f.p, q, clip);
    let (body, whole) = own_entry(c, s, id)?;
    Some(if extra == 0 { (body, whole) } else { (mix(body, extra), mix(whole, extra)) })
}
fn own_entry(c: &mut Cache, s: &Session, id: Id) -> Option<(u64, u64)> {
    entry_of(c, s, s.seq()?, id)
}
fn entry_of(c: &mut Cache, s: &Session, q: &Sequence, id: Id) -> Option<(u64, u64)> {
    let clip = q.clip(id)?;
    let media = s.f.p.media.get(&clip.media);
    if let Some(e) = c.clips.get(&id) {
        let same = match (&e.media, media) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (a, b) => a.is_none() && b.is_none(),
        };
        if same && Arc::ptr_eq(&e.clip, clip) {
            return Some((e.body, e.whole));
        }
    }
    let mut bare = Clip::clone(clip);
    let grade = bare.grade.take();
    bare.versions.clear();
    bare.audio = Default::default();
    bare.afx.clear();
    (bare.start, bare.name) = (Time::ZERO, String::new());
    let m = media.map(|m| media_hash(m));
    let body = mix(json(&bare), m.unwrap_or(0));
    let whole = mix(body, grade.as_ref().map_or(0, |g| json(&**g)));
    c.clips.insert(id, ClipEntry { clip: clip.clone(), media: media.cloned(), body, whole });
    if c.clips.len() > 4000 {
        c.clips.clear();
    }
    Some((body, whole))
}
/// The same of a photo of an album that is not open.
pub fn photo(s: &Session, q: &SequenceRef, id: Id) -> Option<u64> {
    CACHE.with_borrow_mut(|c| {
        let p = &s.f.p;
        let known = c.albums.get(&q.id).filter(|x| Arc::ptr_eq(&x.0, p)).map(|x| x.1);
        let f = known.unwrap_or_else(|| {
            let h = json(&(&p.color, &p.groups, q.id, q.width, q.height, &q.grade));
            c.albums.insert(q.id, (p.clone(), h));
            h
        });
        entry_of(c, s, q, id).map(|e| mix(f, e.1))
    })
}
/// Everything the picture of a clip depends on, except the time.
pub fn clip(s: &Session, id: Id) -> Option<u64> {
    CACHE.with_borrow_mut(|c| {
        let f = frame(c, s);
        entry(c, s, id).map(|e| mix(f, e.1))
    })
}
/// What every node of a graph makes out of its source: equal chains of nodes have equal stamps.
pub fn nodes(g: &Arc<Grade>) -> Nodes {
    CACHE.with_borrow_mut(|c| {
        let key = (g.output, Arc::as_ptr(g) as usize);
        if let Some((a, n)) = c.nodes.get(&key) {
            if Arc::ptr_eq(a, g) {
                return n.clone();
            }
        }
        if c.nodes.len() > 64 {
            c.nodes.clear();
        }
        // (of the graph that is drawn: a compound node is what comes out of it)
        let whole = g;
        let f = pn_model::edit::compound::flat(whole);
        let g: &Grade = &f;
        let own: HashMap<Id, u64> = g
            .nodes
            .iter()
            .map(|n| {
                let mut x = n.clone();
                (x.pos, x.inputs, x.key_in, x.id) = ([0.0; 2], vec![], 0, 0);
                x.label.clear();
                (n.id, json(&x))
            })
            .collect();
        let mut out: HashMap<Id, u64> = HashMap::from([(0, 0)]);
        for id in order(g) {
            let Some(n) = g.node(id) else { continue };
            let mut h = own.get(&id).copied().unwrap_or(0);
            for i in n.inputs.iter().chain([&n.key_in]) {
                h = mix(h, out.get(i).copied().unwrap_or(1));
            }
            out.insert(id, h);
        }
        for n in whole.nodes.iter().filter(|n| n.kind == NodeType::Compound) {
            let h = out.get(&pn_model::edit::compound::comes_out(whole, n.id)).copied().unwrap_or(0);
            out.insert(n.id, h);
        }
        let out = Arc::new(out);
        c.nodes.insert(key, (whole.clone(), out.clone()));
        out
    })
}
/// All nodes, every node after the ones it reads (nodes that nothing reads too).
pub fn order(g: &Grade) -> Vec<Id> {
    let mut out: Vec<Id> = vec![];
    let mut left: Vec<&Node> = g.nodes.iter().collect();
    while !left.is_empty() {
        let n = left.len();
        left.retain(|x| {
            let ready = x.inputs.iter().chain([&x.key_in]).all(|i| *i == 0 || out.contains(i) || g.node(*i).is_none());
            if ready {
                out.push(x.id);
            }
            !ready
        });
        if left.len() == n {
            out.extend(left.iter().map(|n| n.id));
            break;
        }
    }
    out
}
/// What the source of an owner's graph depends on, with the time of the picture.
pub fn source(s: &Session, owner: Id, t: Time) -> u64 {
    CACHE.with_borrow_mut(|c| {
        let f = frame(c, s);
        let base = match entry(c, s, owner) {
            Some((body, _)) => mix(f, body),
            // the timeline's own graph works on everything below it
            None if s.seq().is_some_and(|q| q.id == owner) => mix(s.f.rev, 7),
            None => s.target_clip().and_then(|t| entry(c, s, t.id)).map_or(0, |e| mix(f, e.1)),
        };
        mix(base, t.0 as u64)
    })
}
/// Stamp of one node's output, or of its key.
pub fn node(s: &Session, owner: Id, node: Id, t: Time, key: bool) -> u64 {
    let chain = s.grade_with(owner, node).map(|g| nodes(g).get(&node).copied().unwrap_or(0)).unwrap_or(0);
    mix(mix(source(s, owner, t), chain), key as u64 + 1)
}
#[derive(Default)]
struct Still {
    seen: Time,
    at: f64,
    held: Time,
    started: bool,
}
/// Time of the pictures of an owner: the playhead when it rests inside it, its middle otherwise. While the playhead moves the pictures stay.
pub fn time(ui: &mut Ui, s: &Session, owner: Id) -> Time {
    let now = ui.time();
    let (t, playing) = (s.f.t, s.f.playing);
    let id = pn_ui::prelude::Id::new("still-time");
    let st = ui.state::<Still>(id);
    if !st.started {
        *st = Still { seen: t, at: now - 1.0, held: t, started: true };
    }
    if t != st.seen || playing {
        (st.seen, st.at) = (t, now);
    }
    let rest = now - st.at;
    let mut wait = None;
    if st.held != st.seen {
        if rest >= 0.12 || rest < 0.0 {
            st.held = st.seen;
        } else if !playing {
            wait = Some(0.12 - rest as f32);
        }
    }
    let held = st.held;
    if let Some(w) = wait {
        ui.repaint_after(w.max(0.01));
    }
    place(s, owner, held)
}
/// `t` when it is inside the owner, else the middle of the clip (of the target clip for groups).
pub fn place(s: &Session, owner: Id, t: Time) -> Time {
    let Some(q) = s.seq() else { return t };
    if q.id == owner {
        return t;
    }
    match q.clip(owner).cloned().or_else(|| s.target_clip()) {
        Some(c) if !c.contains(t) => q.rate.snap_down(c.start + c.dur / 2),
        _ => t,
    }
}
