//! A photo has one edit, the same in all albums: what is done to it in one of them is done to it in the others, whatever came by to do it. A photo is a media item, so a
//! second copy (which is to go its own way) is an item of its own, of the same file. What is of an album is where a photo lies in it and whether it was rejected there.
//! A photo that left its last album is kept as it was developed (`MediaItem::photo`), and is there again when it comes back.
use super::refit::clip_into;
use super::shared::numbered;
use crate::*;
use pn_base::*;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// The frame that a photo is kept for which is in no album.
const KEPT: (u32, u32) = (2160, 2160);

fn is_photo(p: &Project, c: &Clip) -> bool {
    c.kind == ClipKind::Media && p.media.get(&c.media).is_some_and(|m| m.info.is_still())
}
/// The edit of a photo: everything of its clip that is not of its place in an album.
macro_rules! edit {
    ($c:expr) => {
        (&$c.grade_off, &$c.shared, &$c.group, &$c.input, &$c.burn, &$c.video, &$c.fx, &$c.trims, &$c.stabilization)
    };
}
fn same_grade(a: &Option<Arc<Grade>>, b: &Option<Arc<Grade>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a == b,
        (None, None) => true,
        _ => false,
    }
}
fn same(a: &Clip, b: &Clip) -> bool {
    let versions = a.versions.len() == b.versions.len() && a.versions.iter().zip(&b.versions).all(|(a, b)| Arc::ptr_eq(a, b) || a == b);
    versions && same_grade(&a.grade, &b.grade) && edit!(a) == edit!(b)
}
/// A clip with the edit of another one.
fn with(c: &Clip, o: &Clip) -> Clip {
    let o = o.clone();
    Clip { grade: o.grade, versions: o.versions, grade_off: o.grade_off, shared: o.shared, group: o.group, input: o.input, burn: o.burn, video: o.video, fx: o.fx, trims: o.trims, stabilization: o.stabilization, ..c.clone() }
}
/// An edit without the numbers that its nodes and effects have: they are of one clip and say nothing.
fn plain(c: &Clip) -> Clip {
    let mut c = with(&Clip::default(), c);
    c.grade.iter_mut().chain(&mut c.versions).for_each(|g| *g = Arc::new(numbered(g)));
    for e in &mut c.fx {
        e.id = 0;
        e.masks.iter_mut().for_each(|m| Arc::make_mut(m).id = 0)
    }
    c
}
/// What is inside of a clip has the numbers that it had there before, by its place; what is new gets new ones.
fn own_numbers(p: &mut Project, c: &mut Clip, old: &Clip) {
    let from = crate::links::linked(c).then(|| c.clone());
    let mut id = |had: Option<Id>| had.unwrap_or_else(|| p.new_id());
    let graphs: Vec<&Arc<Grade>> = old.grade.iter().chain(&old.versions).collect();
    for (k, g) in c.grade.iter_mut().chain(&mut c.versions).enumerate() {
        let was = graphs.get(k);
        let mut n = Grade::clone(g);
        let ids: HashMap<Id, Id> = n.nodes.iter().enumerate().map(|(i, x)| (x.id, id(was.and_then(|g| g.nodes.get(i)).map(|x| x.id)))).collect();
        n.map_ids(|i| ids.get(&i).copied().unwrap_or(0));
        let windows: Vec<Id> = was.into_iter().flat_map(|g| &g.nodes).flat_map(|x| &x.windows).map(|w| w.id).collect();
        n.nodes.iter_mut().flat_map(|x| &mut x.windows).enumerate().for_each(|(i, w)| w.id = id(windows.get(i).copied()));
        *g = Arc::new(n)
    }
    let masks: Vec<Id> = old.fx.iter().flat_map(|e| &e.masks).map(|m| m.id).collect();
    for (i, e) in c.fx.iter_mut().enumerate() {
        e.id = id(old.fx.get(i).map(|e| e.id))
    }
    c.fx.iter_mut().flat_map(|e| &mut e.masks).enumerate().for_each(|(i, m)| Arc::make_mut(m).id = id(masks.get(i).copied()));
    if let Some(o) = from {
        crate::links::follow_copy(&o, c)
    }
}
/// Where the clips of some photos are, in all albums: album, track and place.
fn places(p: &Project, of: &dyn Fn(Id) -> bool) -> HashMap<Id, Vec<(Id, usize, usize)>> {
    let mut out: HashMap<Id, Vec<(Id, usize, usize)>> = HashMap::new();
    for q in p.sequences.values().filter(|q| q.album) {
        for (t, k) in q.video.iter().enumerate() {
            for (i, c) in k.clips.iter().enumerate().filter(|(_, c)| c.kind == ClipKind::Media && of(c.media)) {
                out.entry(c.media).or_default().push((q.id, t, i))
            }
        }
    }
    out
}
fn frame(q: &Sequence) -> (u32, u32) {
    (q.width, q.height)
}
/// A photo as it is in an album, from another one of whatever size.
fn into(p: &Project, c: &Clip, from: (u32, u32), to: &Sequence) -> Clip {
    if from == frame(to) { c.clone() } else { clip_into(p, c, from, to) }
}
/// After an edit: what was done to a photo in one album is done to it in all of them; photos that come into an album come as they were developed; what left its last album
/// is kept. Costs what was changed: an edit of film nothing, an edit of a photo a look at the albums.
pub fn spread_photos(before: &Project, p: &mut Project) {
    let was = |q: &Sequence| before.sequences.get(&q.id);
    let touched: Vec<SequenceRef> = p.sequences.values().filter(|q| q.album && !was(q).is_some_and(|b| Arc::ptr_eq(b, q))).cloned().collect();
    let gone: Vec<&SequenceRef> = before.sequences.values().filter(|b| b.album && p.sequences.get(&b.id).is_none_or(|q| !q.album)).collect();
    if touched.is_empty() && gone.is_empty() {
        return;
    }
    // what photos became, which ones came, and which ones left
    let mut became: HashMap<Id, Vec<(ClipRef, (u32, u32))>> = HashMap::new();
    let mut came: Vec<(Id, ClipRef)> = vec![];
    let mut left: HashMap<Id, (ClipRef, (u32, u32))> = HashMap::new();
    for q in &touched {
        let old = was(q).filter(|b| b.album);
        for t in &q.video {
            let there = old.and_then(|b| b.track(t.id)).map_or(&[][..], |o| &o.clips);
            let (_, o, n) = clips_apart(there, &t.clips);
            let by: HashMap<Id, &ClipRef> = o.iter().map(|c| (c.id, c)).collect();
            for c in n {
                match by.get(&c.id).copied().or_else(|| old?.clip(c.id)).filter(|o| o.media == c.media) {
                    // (what another size of the album does to its photos is nothing that a person did to them)
                    Some(o) if old.is_some_and(|b| frame(b) != frame(q)) || same(o, c) => {}
                    Some(_) if is_photo(p, c) => became.entry(c.media).or_default().push((c.clone(), frame(q))),
                    None if is_photo(p, c) => came.push((q.id, c.clone())),
                    _ => {}
                }
            }
            // (one that is taken out moves all behind it)
            let now: HashMap<Id, Id> = n.iter().map(|c| (c.id, c.media)).collect();
            let stays = |c: &Clip| now.get(&c.id).copied().or_else(|| q.clip(c.id).map(|n| n.media)) == Some(c.media);
            for c in o.iter().filter(|c| c.kind == ClipKind::Media && !stays(c)) {
                left.insert(c.media, (c.clone(), frame(old.unwrap_or(q))));
            }
        }
        // (a track that went with its photos)
        for t in old.into_iter().flat_map(|b| &b.video).filter(|t| q.track(t.id).is_none()) {
            left.extend(t.clips.iter().filter(|c| c.kind == ClipKind::Media && q.clip(c.id).is_none()).map(|c| (c.media, (c.clone(), frame(q)))))
        }
    }
    for b in gone {
        left.extend(b.video.iter().flat_map(|t| &t.clips).filter(|c| c.kind == ClipKind::Media).map(|c| (c.media, (c.clone(), frame(b)))))
    }
    if became.is_empty() && came.is_empty() && left.is_empty() {
        return;
    }
    let meant: HashSet<Id> = became.keys().chain(left.keys()).copied().chain(came.iter().map(|c| c.1.media)).collect();
    let one = if meant.len() == 1 { meant.iter().next().copied() } else { None };
    let mut at = places(p, &|m| one.map_or_else(|| meant.contains(&m), |o| o == m));
    let mut coming: HashSet<Id> = came.iter().map(|c| c.1.id).collect();
    for (album, c) in &came {
        coming.remove(&c.id);
        let others: Vec<(Id, usize, usize)> = at.get(&c.media).into_iter().flatten().filter(|x| clip_at(p, **x).is_some_and(|o| o.id != c.id && !coming.contains(&o.id))).copied().collect();
        // a photo is in an album once: another clip of it is a second copy
        if others.iter().any(|x| x.0 == *album) {
            let new = second(p, c.media);
            let mine = at.get(&c.media).and_then(|v| v.iter().position(|x| clip_at(p, *x).is_some_and(|o| o.id == c.id)));
            if let Some(x) = mine.zip(at.get_mut(&c.media)).map(|(i, v)| v.remove(i)) {
                becomes(p, x, new)
            }
            continue;
        }
        // as it is elsewhere, or as it was when it was in an album last
        let there = others.first().and_then(|x| Some((clip_at(p, *x)?.clone(), frame(p.seq(x.0)?))));
        let kept = || p.media.get(&c.media).and_then(|m| m.photo.clone()).map(|k| (k, KEPT));
        if let Some(x) = there.or_else(|| left.get(&c.media).cloned()).or_else(kept) {
            let v = became.entry(c.media).or_default();
            if v.is_empty() {
                v.push(x)
            }
        }
    }
    let mut sets: HashSet<Id> = HashSet::new();
    for (m, from) in &became {
        let there: Vec<(Id, usize, usize)> = at.get(m).into_iter().flatten().copied().collect();
        // as it is in an album when it is as it is in that one
        let is = |p: &Project, x: (Id, usize, usize), o: &(ClipRef, (u32, u32))| -> Option<Clip> {
            let (c, q) = (clip_at(p, x).filter(|c| c.id != o.0.id)?, p.seq(x.0)?);
            let n = with(c, &into(p, &o.0, o.1, q));
            (plain(&n) != plain(c)).then_some(n)
        };
        // (changed in several albums at once, as the one that the others were made of)
        let Some(of) = from.iter().find(|o| from.len() > 1 && there.iter().all(|x| is(p, *x, o).is_none())).or(from.first()) else { continue };
        for x in &there {
            if let Some(mut n) = is(p, *x, of) {
                let old = clip_at(p, *x).cloned().unwrap_or_default();
                own_numbers(p, &mut n, &old);
                sets.extend((old.group != n.group).then_some(old.group));
                set(p, *x, |k| *k = n)
            }
        }
        if !there.is_empty() && p.media.get(m).is_some_and(|m| m.photo.is_some()) && let Ok(m) = p.media_mut(*m) {
            m.photo = None
        }
    }
    // a set that lost its last photo goes, as it does when they are taken out of it
    if sets.iter().any(|g| *g != 0) {
        let used = super::grade::in_use(p);
        p.groups.retain(|g| !sets.contains(&g.id) || used.contains(&g.id))
    }
    for (m, (c, from)) in left {
        if at.get(&m).is_some_and(|v| !v.is_empty()) || !is_photo(p, &c) {
            continue;
        }
        let k = clip_into(p, &c, from, &Sequence { width: KEPT.0, height: KEPT.1, ..Default::default() });
        // (nobody else has its place in time)
        let k = Clip { id: 0, link: 0, start: Time::ZERO, head: None, tail: None, markers: vec![], ..k };
        if let Ok(m) = p.media_mut(m) {
            m.photo = Some(Arc::new(k))
        }
    }
}
fn clip_at(p: &Project, (q, t, i): (Id, usize, usize)) -> Option<&ClipRef> {
    p.seq(q)?.video.get(t)?.clips.get(i)
}
fn set(p: &mut Project, (q, t, i): (Id, usize, usize), f: impl FnOnce(&mut Clip)) {
    if let Some(c) = p.seq_mut(q).ok().and_then(|q| q.video.get_mut(t)).and_then(|t| Arc::make_mut(t).clips.get_mut(i)) {
        f(Arc::make_mut(c))
    }
}
/// A second copy of a photo: an item of its own, of the same file, with everything that is said of it and how its file is developed.
pub fn second(p: &mut Project, media: Id) -> Id {
    let Some(m) = p.media.get(&media).map(|m| MediaItem::clone(m)) else { return media };
    p.add_media(MediaItem { id: 0, photo: None, order: 0.0, ..m })
}
/// A photo is a second copy from now on: what was painted in it is there too, and what was painted over the masks of its set.
fn becomes(p: &mut Project, x: (Id, usize, usize), media: Id) {
    let Some((of, group)) = clip_at(p, x).map(|c| (c.media, c.group)) else { return };
    set(p, x, |k| {
        k.media = media;
        k.grade.iter_mut().chain(&mut k.versions).for_each(|g| painted_too(g, of, media, true))
    });
    for g in p.groups.iter_mut().filter(|g| group != 0 && g.id == group).flat_map(|g| g.graphs_mut()) {
        painted_too(g, of, media, false)
    }
}
/// What was painted in a photo is there in one that was made of it; `alone`: of these two only there.
pub fn painted_too(g: &mut Arc<Grade>, from: Id, to: Id, alone: bool) {
    if !g.nodes.iter().flat_map(|n| &n.windows).flat_map(|w| &w.paint).any(|s| s.media == from) {
        return;
    }
    for w in Arc::make_mut(g).nodes.iter_mut().flat_map(|n| &mut n.windows) {
        if alone {
            w.paint.iter_mut().filter(|s| s.media == from).for_each(|s| Arc::make_mut(s).media = to);
            continue;
        }
        let new: Vec<_> = w.paint.iter().filter(|s| s.media == from).map(|s| Arc::new(MaskStroke { media: to, ..MaskStroke::clone(s) })).take(MaskStroke::MOST.saturating_sub(w.paint.len())).collect();
        w.paint.extend(new)
    }
}
/// The same edit in albums of two sizes: what counts pixels was worked out from one to the other, and is as good as the same.
fn alike(a: &Clip, b: &Clip) -> bool {
    fn near(a: &serde_json::Value, b: &serde_json::Value) -> bool {
        use serde_json::Value::*;
        match (a, b) {
            (Number(x), Number(y)) => x == y || x.as_f64().zip(y.as_f64()).is_some_and(|(x, y)| (x - y).abs() <= 1e-3 * x.abs().max(y.abs()).max(1.0)),
            (Array(x), Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| near(x, y)),
            (Object(x), Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| near(v, w))),
            (x, y) => x == y,
        }
    }
    let of = |c: &Clip| serde_json::to_value(plain(c)).unwrap_or_default();
    same(a, b) || near(&of(a), &of(b))
}
/// Albums of before, where an edit was of the place in an album: photos that look otherwise there than elsewhere, or are in an album twice, are second copies now, so that
/// all stay as they are. How many there were.
pub(crate) fn apart(p: &mut Project) -> usize {
    struct Seen {
        media: Id,
        clip: ClipRef,
        frame: (u32, u32),
        album: Id,
    }
    let (mut seen, mut n): (HashMap<Id, Vec<Seen>>, usize) = (HashMap::new(), 0);
    let albums: Vec<SequenceRef> = p.sequences.values().filter(|q| q.album).cloned().collect();
    for q in albums {
        for (t, k) in q.video.iter().enumerate() {
            for (i, c) in k.clips.iter().enumerate() {
                if !is_photo(p, c) {
                    continue;
                }
                let known = seen.entry(c.media).or_default();
                let free = |x: &&Seen| !known.iter().any(|y| y.media == x.media && y.album == q.id);
                let is = known.iter().filter(free).find(|x| alike(&with(c, &into(p, &x.clip, x.frame, &q)), c)).map(|x| x.media);
                let media = match is {
                    Some(m) => m,
                    None if known.is_empty() => c.media,
                    None => second(p, c.media),
                };
                known.push(Seen { media, clip: c.clone(), frame: frame(&q), album: q.id });
                if media != c.media {
                    n += 1;
                    becomes(p, (q.id, t, i), media)
                }
            }
        }
    }
    n
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit as ed;
    struct Desk {
        d: Document,
        a: Id,
        b: Id,
    }
    fn photo(p: &mut Project, i: usize) -> Id {
        let info = MediaInfo { container: "image".into(), video: vec![VideoStream { codec: "image".into(), width: 600, height: 400, frames: 1, par: 1.0, ..Default::default() }], ..Default::default() };
        p.add_media(MediaItem { name: format!("P{i}"), path: format!("/nowhere/{i}.jpg"), info, offline: true, ..Default::default() })
    }
    fn album(p: &mut Project, name: &str, size: (u32, u32), media: &[Id]) -> Id {
        let clips = media.iter().enumerate().map(|(i, m)| Arc::new(Clip { id: p.new_id(), media: *m, name: format!("P{m}"), start: Time::SECOND * i as i64, dur: Time::SECOND, ..Default::default() })).collect();
        let t = Arc::new(Track { id: p.new_id(), kind: TrackKind::Video, clips, ..Default::default() });
        p.add_sequence(Sequence { name: name.into(), width: size.0, height: size.1, album: true, video: vec![t], ..Default::default() })
    }
    impl Desk {
        /// Three photos in an album, two of them in another one of another size.
        fn new() -> (Desk, Vec<Id>) {
            let mut p = Project::default();
            let m: Vec<Id> = (0..3).map(|i| photo(&mut p, i)).collect();
            let a = album(&mut p, "All", (3240, 2160), &m);
            let b = album(&mut p, "Best", (2160, 2160), &m[1..]);
            (Desk { d: Document::new(p), a, b }, m)
        }
        fn clip(&self, q: Id, m: Id) -> ClipRef {
            self.d.snapshot().seq(q).unwrap().video[0].clips.iter().find(|c| c.media == m).unwrap().clone()
        }
        fn expose(&self, q: Id, m: Id, v: f32) {
            let c = self.clip(q, m).id;
            self.d.edit("x", "", |p| ed::mutate_grade(p, q, c, |g| g.nodes[0].params.set_f(schemas::node(), "exposure", v))).unwrap()
        }
        fn exposure(&self, q: Id, m: Id) -> f32 {
            self.clip(q, m).grade.as_ref().map_or(0.0, |g| g.nodes[0].params.float(schemas::node(), "exposure", Time::ZERO))
        }
    }
    #[test]
    fn a_photo_has_one_edit() {
        let (d, m) = Desk::new();
        d.expose(d.a, m[1], 1.5);
        assert_eq!((d.exposure(d.b, m[1]), d.exposure(d.b, m[2]), d.exposure(d.a, m[0])), (1.5, 0.0, 0.0));
        // from the other one, and a crop that counts pixels
        let c = d.clip(d.b, m[2]).id;
        d.d.edit("crop", "", |p| p.clip_mut(d.b, c)?.video.set(schemas::clip_video(), "crop", [216.0, 0.0, 0.0, 0.0], None)).unwrap();
        let crop = d.clip(d.a, m[2]).video.value(schemas::clip_video(), "crop", Time::ZERO)[0];
        assert!((crop - 324.0).abs() < 0.01, "a tenth of the photo in an album where it is wider: {crop}");
        // rejected it is in one album only; one step takes all of it back
        d.d.edit("off", "", |p| { p.clip_mut(d.b, c)?.enabled = false; Ok(()) }).unwrap();
        assert!(!d.clip(d.b, m[2]).enabled && d.clip(d.a, m[2]).enabled);
        d.d.undo();
        d.d.undo();
        d.d.undo();
        assert_eq!((d.exposure(d.a, m[1]), d.exposure(d.b, m[1])), (0.0, 0.0));
    }
    /// A photo is in a set in all albums, and a set that nobody is in is gone.
    #[test]
    fn sets_are_of_all_albums() {
        let (d, m) = Desk::new();
        let c: Vec<Id> = m[1..].iter().map(|m| d.clip(d.a, *m).id).collect();
        let g = d.d.edit("set", "", |p| ed::group_clips(p, d.a, &c, None, "")).unwrap();
        assert_eq!((d.clip(d.b, m[1]).group, d.clip(d.b, m[2]).group), (g, g));
        d.d.edit("out", "", |p| ed::ungroup_clips(p, d.a, &c)).unwrap();
        assert_eq!((d.clip(d.b, m[1]).group, d.d.snapshot().groups.len()), (0, 0));
    }
    #[test]
    fn what_left_its_albums_comes_back_as_it_was() {
        let (d, m) = Desk::new();
        d.expose(d.a, m[0], 1.0);
        let c = d.clip(d.a, m[0]).id;
        d.d.edit("out", "", |p| ed::remove_clips(p, d.a, &[c], true, false)).unwrap();
        assert!(d.d.snapshot().media[&m[0]].photo.is_some());
        let come = |q: Id, m: Id| d.d.edit("in", "", |p| {
            let at = p.seq(q).map_or(Time::ZERO, |s| s.duration());
            let c = Clip { id: p.new_id(), media: m, start: at, dur: Time::SECOND, ..Default::default() };
            Arc::make_mut(&mut p.seq_mut(q)?.video[0]).clips.push(Arc::new(c));
            Ok(())
        }).unwrap();
        come(d.b, m[0]);
        assert_eq!(d.exposure(d.b, m[0]), 1.0);
        assert!(d.d.snapshot().media[&m[0]].photo.is_none());
        // and where it is in another album still it is as it is there
        come(d.a, m[0]);
        assert_eq!(d.exposure(d.a, m[0]), 1.0);
        // an album that goes takes no edit along
        d.expose(d.b, m[2], 2.0);
        let (p, ids) = (d.d.snapshot(), [d.a, d.b]);
        d.d.edit("gone", "", |p| { ids.iter().for_each(|q| drop(p.sequences.remove(q))); p.active_sequence = 0; Ok(()) }).unwrap();
        assert_eq!(p.media.len(), d.d.snapshot().media.len());
        assert!(d.d.snapshot().media.values().all(|m| m.photo.is_some()));
    }
    #[test]
    fn a_second_one_is_a_photo_of_its_own() {
        let (d, m) = Desk::new();
        d.expose(d.a, m[1], 1.0);
        let of = d.clip(d.a, m[1]);
        d.d.edit("twice", "", |p| {
            let mut c = Clip::clone(&of);
            ed::fresh_ids(p, &mut c);
            c.start = p.seq(d.a).unwrap().duration();
            Arc::make_mut(&mut p.seq_mut(d.a)?.video[0]).clips.push(Arc::new(c));
            Ok(())
        }).unwrap();
        let p = d.d.snapshot();
        let new = p.seq(d.a).unwrap().video[0].clips[3].media;
        assert!(new != m[1] && p.media[&new].path == p.media[&m[1]].path);
        assert_eq!(d.exposure(d.a, new), 1.0);
        d.expose(d.a, new, -1.0);
        assert_eq!((d.exposure(d.a, m[1]), d.exposure(d.b, m[1])), (1.0, 1.0));
    }
    /// What was developed for each album by itself stays as it looks; what is the same stays one photo.
    #[test]
    fn albums_of_before() {
        let mut p = Project::default();
        let m: Vec<Id> = (0..3).map(|i| photo(&mut p, i)).collect();
        let a = album(&mut p, "All", (3240, 2160), &m);
        let b = album(&mut p, "Best", (2160, 2160), &[m[0], m[1], m[2], m[2]]);
        let look = |p: &mut Project, q: Id, i: usize, v: f32| {
            let c = p.seq(q).unwrap().video[0].clips[i].id;
            ed::mutate_grade(p, q, c, |g| g.nodes[0].params.set_f(schemas::node(), "exposure", v)).unwrap()
        };
        look(&mut p, a, 0, 1.0);
        look(&mut p, b, 0, 1.0);
        look(&mut p, b, 1, 1.0);
        assert_eq!(apart(&mut p), 2);
        let of = |q: Id, i: usize| p.seq(q).unwrap().video[0].clips[i].media;
        assert_eq!((of(b, 0), of(b, 2)), (m[0], m[2]), "the same edit is one photo");
        assert!(of(b, 1) != m[1] && of(b, 3) != m[2]);
        assert_eq!(apart(&mut p), 0, "once");
    }
    /// Of many photos only what was changed is looked at: an edit of one of ten thousand costs little.
    #[test]
    fn ten_thousand_photos_are_not_felt() {
        let mut p = Project::default();
        let m: Vec<Id> = (0..10_000).map(|i| photo(&mut p, i)).collect();
        let a = album(&mut p, "All", (3240, 2160), &m);
        album(&mut p, "Best", (3240, 2160), &m[4000..9000]);
        let before = p.clone();
        let c = p.seq(a).unwrap().video[0].clips[5000].id;
        ed::mutate_grade(&mut p, a, c, |g| g.nodes[0].params.set_f(schemas::node(), "exposure", 1.0)).unwrap();
        let mut t: Vec<f64> = (0..21).map(|_| { let mut q = p.clone(); let s = std::time::Instant::now(); spread_photos(&before, &mut q); s.elapsed().as_secs_f64() * 1e3 }).collect();
        t.sort_by(f64::total_cmp);
        println!("one of 10000 photos, in two albums: {:.3} ms", t[10]);
        assert!(t[10] < if cfg!(debug_assertions) { 20.0 } else { 2.0 }, "{t:?}");
    }
}
