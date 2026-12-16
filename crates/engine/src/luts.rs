//! LUT files that hold something else than when they were chosen. What each held is kept in the project (`Project::luts`); of one that is not kept there
//! counts what it held when this process first looked.
use pn_base::*;
use pn_model::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

static FIRST: parking_lot::Mutex<Option<HashMap<String, u64>>> = parking_lot::Mutex::new(None);
/// What a file holds; read once for what the folder says of it. None: nothing that can be read lies there.
pub fn content(path: &str) -> Option<u64> {
    type Read = HashMap<String, (pn_media::Stamp, u64)>;
    static READ: parking_lot::Mutex<Option<Read>> = parking_lot::Mutex::new(None);
    let stamp = pn_media::stamp(Path::new(path)).ok()?;
    if let Some(r) = READ.lock().as_ref().and_then(|r| r.get(path)).filter(|r| r.0 == stamp) {
        return Some(r.1);
    }
    let data = pn_base::bounded::read(Path::new(path), pn_color::lut::MOST).ok()?;
    let id = hash64(&data, data.len() as u64);
    let mut g = READ.lock();
    let r = g.get_or_insert_default();
    if r.len() >= 1000 {
        r.clear()
    }
    r.insert(path.to_string(), (stamp, id));
    Some(id)
}
fn add<'a>(x: &'a str, out: &mut BTreeSet<&'a str>) {
    // (nearly all have none)
    if !x.is_empty() && !x.starts_with("builtin:") {
        out.insert(x);
    }
}
fn pipe<'a>(x: &'a ColorPipeline, out: &mut BTreeSet<&'a str>) {
    add(&x.lut, out);
    add(&x.look, out)
}
fn grade<'a>(g: &'a Grade, out: &mut BTreeSet<&'a str>) {
    pipe(&g.pipeline, out);
    for n in &g.nodes {
        add(&n.lut, out);
        if n.fx == "lut" {
            add(n.params.text("path"), out)
        }
    }
}
fn of_effects<'a>(fx: &'a [Effect], out: &mut BTreeSet<&'a str>) {
    fx.iter().filter(|e| e.kind == "lut").for_each(|e| add(e.params.text("path"), out))
}
/// Those of the clips of a track.
fn of_track<'a>(t: &'a Track, all: bool, out: &mut BTreeSet<&'a str>) {
    t.clips.iter().for_each(|c| of_clip(c, all, out))
}
fn of_clip<'a>(c: &'a Clip, all: bool, out: &mut BTreeSet<&'a str>) {
    c.grade.iter().for_each(|g| grade(g, out));
    of_effects(&c.fx, out);
    c.versions.iter().filter(|_| all).for_each(|g| grade(g, out));
}
/// The LUT files of a project: those that are shown, with `all` also those of stills and of other versions of grades.
pub fn files(p: &Project, all: bool) -> BTreeSet<&str> {
    // (each timeline asked once whether it is read: one that is read meanwhile is in one part or the other)
    let parts = p.sequences.parted();
    let mut out = around(p, all, &parts.read);
    parts.read.iter().flat_map(|(_, s)| s.tracks()).for_each(|t| of_track(t, all, &mut out));
    // (a timeline that is not read: what its text names, also of other versions of grades; none is read for it)
    out.extend(parts.unread_lut_files());
    out
}
/// The same without those of the clips of timelines (of those of `read`).
fn around<'a>(p: &'a Project, all: bool, read: &[(&'a Id, &'a SequenceRef)]) -> BTreeSet<&'a str> {
    let mut out = BTreeSet::new();
    pipe(&p.color.defaults, &mut out);
    // (what a monitor shows is not what is rendered)
    ColorSettings::MONITORS.iter().filter(|_| all).filter_map(|m| p.color.monitor_lut(m)).for_each(|l| add(l, &mut out));
    p.camera_rules.iter().for_each(|r| pipe(&r.pipeline, &mut out));
    p.media.values().for_each(|m| pipe(&m.pipeline, &mut out));
    p.media.values().flat_map(|m| &m.grades).for_each(|g| grade(g, &mut out));
    p.groups.iter().flat_map(|g| g.graphs()).for_each(|g| grade(g, &mut out));
    p.groups.iter().for_each(|g| of_effects(&g.fx, &mut out));
    // (a timeline that is not read yet brings its LUTs when it is: `timelines`)
    for (_, s) in read {
        s.grade.iter().for_each(|g| grade(g, &mut out));
        s.picture_fx().filter(|e| e.kind == "lut").for_each(|e| add(e.params.text("path"), &mut out));
    }
    fn comp<'a>(c: &'a Comp, out: &mut BTreeSet<&'a str>) {
        for n in &c.nodes {
            add(&n.lut, out);
            if n.kind == "fx.lut" {
                add(n.params.text("path"), out)
            }
            n.inner.iter().for_each(|c| comp(c, out))
        }
    }
    p.comps.values().for_each(|c| comp(c, &mut out));
    p.stills.iter().filter(|_| all).for_each(|s| grade(&s.grade, &mut out));
    out
}
/// What the tracks of a project have, kept for as long as they are the same objects: after an edit only those clips are gone through that it changed.
#[derive(Default)]
struct Tracks(Vec<(TrackRef, Counted)>);
/// Files, and how many of the clips name each.
type Counted = BTreeMap<String, usize>;
fn count(n: &mut Counted, clips: &[ClipRef], sign: isize) {
    #[cfg(test)]
    tests::LOOKED.set(tests::LOOKED.get() + clips.len());
    for c in clips {
        let mut v = BTreeSet::new();
        of_clip(c, false, &mut v);
        for f in v {
            let x = n.entry(f.to_string()).or_default();
            *x = x.saturating_add_signed(sign);
            if *x == 0 {
                n.remove(f);
            }
        }
    }
}
impl Tracks {
    /// `files(p, false)`.
    fn files(&mut self, p: &Project) -> Vec<String> {
        let read = p.sequences.parted().read;
        let mut out: BTreeSet<String> = around(p, false, &read).into_iter().map(str::to_string).collect();
        let old = std::mem::take(&mut self.0);
        let by: HashMap<Id, &(TrackRef, Counted)> = old.iter().map(|x| (x.0.id, x)).collect();
        for t in read.iter().flat_map(|(_, s)| s.tracks()).filter(|t| !t.clips.is_empty()) {
            let n = match by.get(&t.id) {
                Some((was, n)) if std::sync::Arc::ptr_eq(was, t) => n.clone(),
                Some((was, n)) => {
                    let (mut n, (_, gone, come)) = (n.clone(), clips_apart(&was.clips, &t.clips));
                    count(&mut n, gone, -1);
                    count(&mut n, come, 1);
                    n
                }
                None => {
                    let mut n = Counted::new();
                    count(&mut n, &t.clips, 1);
                    n
                }
            };
            out.extend(n.keys().cloned());
            self.0.push((t.clone(), n))
        }
        out.into_iter().collect()
    }
}
/// These were chosen: what they hold is what the project means.
pub fn choose(p: &mut Project, chosen: &[String]) {
    for path in chosen.iter().filter(|c| !c.starts_with("builtin:")) {
        let Some(content) = content(path) else { continue };
        match p.luts.iter_mut().find(|l| l.path == *path) {
            Some(l) => l.content = content,
            None => p.luts.push(LutFile { path: path.clone(), content }),
        }
    }
    let used: BTreeSet<String> = files(p, true).into_iter().map(str::to_string).collect();
    p.luts.retain(|l| used.contains(&l.path));
}
fn was(p: &Project, path: &str) -> Option<u64> {
    p.luts.iter().find(|l| l.path == path).map(|l| l.content).or_else(|| FIRST.lock().as_ref()?.get(path).copied())
}
/// It holds something else now than when it was chosen.
pub fn changed(p: &Project, path: &str) -> bool {
    was(p, path).is_some_and(|w| content(path).is_some_and(|n| n != w))
}
/// What was said of them.
#[derive(Default)]
pub struct Luts(parking_lot::Mutex<Told>);
#[derive(Default)]
struct Told {
    /// Of which project in which state `files` are.
    of: Option<(u64, u64)>,
    files: Vec<String>,
    tracks: Tracks,
    told: HashMap<String, u64>,
    /// Those that were said to have no effect.
    gone: BTreeSet<String>,
}
impl Luts {
    /// Those that were changed since this was asked last.
    pub fn news(&self, doc: &Document) -> Vec<String> {
        let mut t = self.0.lock();
        let of = (doc.opened(), doc.revision());
        let p = doc.snapshot();
        if t.of != Some(of) {
            if t.of.is_none_or(|x| x.0 != of.0) {
                t.told.clear();
                t.gone.clear()
            }
            t.files = t.tracks.files(&p);
            for f in t.files.iter().filter(|f| p.luts.iter().all(|l| l.path != **f)) {
                if let Some(c) = content(f) {
                    FIRST.lock().get_or_insert_default().entry(f.clone()).or_insert(c);
                }
            }
            t.of = Some(of);
        }
        let mut out = vec![];
        for f in t.files.clone() {
            let Some(now) = content(&f) else { continue };
            if was(&p, &f).is_none_or(|w| w == now) {
                t.told.remove(&f);
            } else if t.told.insert(f.clone(), now) != Some(now) {
                out.push(f)
            }
        }
        out
    }
    /// Those that went away or came back since this was asked last, in words that follow on their names. (After `news`.)
    pub fn gone(&self) -> Vec<(String, String)> {
        let mut t = self.0.lock();
        let mut out = vec![];
        for f in t.files.clone() {
            match crate::needs::lut_fault(&f) {
                Some(why) if t.gone.insert(f.clone()) => out.push((f, format!("{why}: what uses it is shown without it; put it back, lut(op=import) or choose another one"))),
                None if t.gone.remove(&f) => out.push((f, "is there again: what uses it is shown with it".into())),
                _ => {}
            }
        }
        // one that nothing uses any more
        let files = std::mem::take(&mut t.files);
        t.gone.retain(|g| files.contains(g));
        t.files = files;
        out
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    thread_local!(pub(super) static LOOKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });
    /// Whatever is edited, the list is that of the whole project, and only the clips of the tracks that changed were gone through.
    #[test]
    fn only_what_changed_is_gone_through() {
        let mut p = Project::default();
        let clip = |p: &mut Project, lut: &str| {
            let node = Node { id: 1, lut: lut.into(), ..Default::default() };
            Arc::new(Clip { id: p.new_id(), grade: Some(Arc::new(Grade { nodes: vec![node], ..Default::default() })), ..Default::default() })
        };
        let tracks: Vec<TrackRef> = (0..4).map(|k| Arc::new(Track { id: 1000 + k, clips: (0..50).map(|i| clip(&mut p, &if i == 7 { format!("/luts/{k}.cube") } else if i == 8 { "builtin:x".into() } else { String::new() })).collect(), ..Default::default() })).collect();
        let q = p.add_sequence(Sequence { video: tracks, ..Default::default() });
        let mut known = Tracks::default();
        let same = |known: &mut Tracks, p: &Project| {
            let before = LOOKED.get();
            let v = known.files(p);
            assert_eq!(v, files(p, false).into_iter().map(str::to_string).collect::<Vec<_>>());
            (v.len(), LOOKED.get() - before)
        };
        assert_eq!(same(&mut known, &p), (4, 200));
        assert_eq!(same(&mut known, &p), (4, 0));
        let s = Arc::make_mut(p.sequences.get_mut(&q).unwrap());
        Arc::make_mut(&mut s.video[2]).clips.remove(7);
        assert_eq!(same(&mut known, &p), (3, 1));
        // one that has another, one that has it beside others, and the last of them that goes
        let s = Arc::make_mut(p.sequences.get_mut(&q).unwrap());
        for (k, lut) in [(3, "/luts/0.cube"), (4, "/luts/0.cube"), (4, "/luts/9.cube"), (3, "")] {
            let c = Arc::make_mut(&mut Arc::make_mut(&mut s.video[0]).clips[k]);
            Arc::make_mut(c.grade.as_mut().unwrap()).nodes[0].lut = lut.into();
        }
        assert_eq!(same(&mut known, &p), (4, 4));
        let s = Arc::make_mut(p.sequences.get_mut(&q).unwrap());
        Arc::make_mut(&mut s.video[0]).clips.remove(7);
        assert_eq!(same(&mut known, &p), (3, 1));
        Arc::make_mut(p.sequences.get_mut(&q).unwrap()).video.swap(0, 3);
        assert_eq!(same(&mut known, &p), (3, 0));
        Arc::make_mut(p.sequences.get_mut(&q).unwrap()).video.clear();
        assert_eq!(same(&mut known, &p), (0, 0));
        assert!(known.0.is_empty());
    }
}
