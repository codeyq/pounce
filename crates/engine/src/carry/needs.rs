//! What a project needs from outside: media with the ranges its timelines use, proxies, LUTs, pictures of stills, fonts, templates of graphics.
use super::fonts::{Font, named};
use pn_base::*;
use pn_model::places::{Place, list};
use pn_model::*;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaUse {
    pub media: Id,
    /// Clips that show or play it.
    pub clips: usize,
    pub timelines: BTreeSet<Id>,
    /// Source ranges that are used, in order, apart from each other. Transitions, blending and effects that look at neighbours are in them.
    pub ranges: Vec<(Time, Time)>,
    /// The same without those neighbours: what is seen and heard.
    pub shown: Vec<(Time, Time)>,
}
impl MediaUse {
    /// The used ranges with `handle` on both sides, inside the media; ranges that touch are one.
    pub fn with_handles(&self, m: &MediaItem, handle: Time) -> Vec<(Time, Time)> {
        let end = length(m);
        let v = self.ranges.iter().map(|(a, b)| ((*a - handle).max(Time::ZERO), (*b + handle).min(end))).filter(|(a, b)| a < b).collect();
        join(v)
    }
    pub fn total(&self) -> Time {
        Time(self.ranges.iter().map(|(a, b)| (*b - *a).0).sum())
    }
}
/// How long a media item is, sound that outlasts the picture included.
pub fn length(m: &MediaItem) -> Time {
    let v = m.info.video.iter().map(|v| if v.duration.0 > 0 { v.duration } else { v.rate.from_frame(v.frames.max(0)) }).max().unwrap_or_default();
    let a = m.info.audio.iter().map(|a| a.start + a.duration).max().unwrap_or_default();
    match v.max(a) {
        Time::ZERO => m.info.duration,
        t => t,
    }
}
fn join(mut v: Vec<(Time, Time)>) -> Vec<(Time, Time)> {
    v.sort();
    let mut out: Vec<(Time, Time)> = vec![];
    for (a, b) in v {
        match out.last_mut() {
            Some(l) if a <= l.1 => l.1 = l.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}
/// Frames beside the ones that are shown: frame blending, optical flow, temporal noise reduction.
const NEIGHBOURS: i64 = 8;

/// Compositions a clip is made with: its own, those of its effects, and those their expressions name.
pub fn comps_of(p: &Project, c: &Clip) -> BTreeSet<Id> {
    let mut seen = BTreeSet::new();
    let named = |s: &ParamSet| s.links().flat_map(|l| l.1.refs()).filter_map(|r| if let expr::Who::Comp(g, _) = r.who { Some(g) } else { None }).collect::<Vec<_>>();
    let mut todo: Vec<Id> = merge::comps_of(c).collect();
    let nodes = c.grade.iter().flat_map(|g| &g.nodes).map(|n| &n.params);
    [&c.video, &c.gen_params].into_iter().chain(c.fx.iter().map(|f| &f.params)).chain(nodes).filter(|s| s.has_links()).for_each(|s| todo.extend(named(s)));
    while let Some(id) = todo.pop() {
        if let Some(g) = p.comp(id).filter(|_| seen.insert(id)) {
            g.visit(&mut |n| todo.extend(named(&n.params)))
        }
    }
    seen
}
/// Compositions that timelines need, also what clips were before they were rendered.
pub fn comps(p: &Project, timelines: &[Id]) -> BTreeSet<Id> {
    let clips = timelines.iter().filter_map(|id| p.seq(*id)).flat_map(|s| s.tracks()).flat_map(|t| &t.clips);
    clips.flat_map(|c| [Some(c.clone()), before(p, c)]).flatten().flat_map(|c| comps_of(p, &c)).collect()
}
/// What a clip was before it was rendered in place: it can be gone back to.
fn before(p: &Project, c: &ClipRef) -> Option<ClipRef> {
    p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media).and_then(|m| m.original.clone())
}
/// Timelines a set of timelines needs: themselves and everything nested in them.
pub fn reached(p: &Project, from: &[Id]) -> BTreeSet<Id> {
    let mut seen = BTreeSet::new();
    let mut todo: Vec<Id> = from.to_vec();
    while let Some(id) = todo.pop() {
        let Some(s) = p.seq(id) else { continue };
        if seen.insert(id) {
            let clips = s.tracks().flat_map(|t| &t.clips);
            todo.extend(clips.flat_map(|c| [Some(c.clone()), before(p, c)]).flatten().flat_map(|c| {
                let takes = c.takes.iter().filter(|t| t.sequence != 0).map(|t| t.sequence);
                let loaded = comps_of(p, &c).into_iter().filter_map(|g| p.comp(g)).flat_map(|g| g.sources().1);
                c.is_nested().then_some(c.sequence).into_iter().chain(takes).chain(loaded).collect::<Vec<_>>()
            }));
        }
    }
    seen
}
/// Use of every media item in `timelines` (empty = all of them). What a rendered clip was before is used too: it can be gone back to.
pub fn uses(p: &Project, timelines: &[Id]) -> BTreeMap<Id, MediaUse> {
    let all: Vec<Id> = if timelines.is_empty() { p.sequences.keys().copied().collect() } else { reached(p, timelines).into_iter().collect() };
    let mut out: BTreeMap<Id, MediaUse> = BTreeMap::new();
    for s in all.iter().filter_map(|id| p.seq(*id)) {
        for t in s.tracks() {
            // pictures that drive transitions: whole, they run as long as the transition does
            for id in t.clips.iter().flat_map(|c| pn_model::transition::pictures(c)) {
                let Some(m) = p.media.get(&id) else { continue };
                let u = out.entry(id).or_insert_with(|| MediaUse { media: id, ..Default::default() });
                u.timelines.insert(s.id);
                if !m.info.is_still() {
                    u.ranges.push((Time::ZERO, length(m)));
                    u.shown.push((Time::ZERO, length(m)));
                }
            }
            for (i, c) in t.clips.iter().enumerate() {
                // the parts of transitions that lie outside of the clip
                let before = c.head.as_ref().map(|h| Time((h.dur.0 as f64 * h.align.clamp(0.0, 1.0) as f64).ceil() as i64)).unwrap_or_default();
                let next = t.adjacent_next(i).and_then(|n| n.head.as_ref());
                let after = next.map(|h| Time((h.dur.0 as f64 * (1.0 - h.align.clamp(0.0, 1.0)) as f64).ceil() as i64)).unwrap_or_default();
                add(&mut out, p, s.id, c, before, after);
                // other takes of the same place
                for (_, k) in c.takes.iter().enumerate().filter(|(i, k)| *i != c.take as usize && k.kind == ClipKind::Media) {
                    let (media, src_in, dur, remap) = (k.media, k.src_in, k.dur, k.remap.clone());
                    let x = Clip { media, src_in, dur, remap, speed: k.speed, reverse: k.reverse, freeze: k.freeze, key_origin: k.key_origin, stabilization: k.stabilization.clone(), ..Default::default() };
                    add(&mut out, p, s.id, &x, Time::ZERO, Time::ZERO);
                }
            }
        }
    }
    // compositions show their media from any place on
    for s in all.iter().filter_map(|id| p.seq(*id)) {
        for id in comps(p, &[s.id]).into_iter().filter_map(|g| p.comp(g)).flat_map(|g| g.sources().0).collect::<BTreeSet<_>>() {
            let Some(m) = p.media.get(&id) else { continue };
            let u = out.entry(id).or_insert_with(|| MediaUse { media: id, ..Default::default() });
            u.clips += 1;
            u.timelines.insert(s.id);
            u.ranges.push((Time::ZERO, length(m)));
            u.shown.push((Time::ZERO, length(m)));
        }
    }
    // sound that was recorded at the same time goes with its picture, whole; so do its mattes
    let with: Vec<(Id, BTreeSet<Id>)> =
        out.values().flat_map(|u| p.media.get(&u.media).into_iter().flat_map(|m| m.synced.iter().map(|s| s.media).chain(m.mattes.iter().map(|a| a.media))).map(|i| (i, u.timelines.clone()))).collect();
    for (id, timelines) in with {
        let Some(m) = p.media.get(&id) else { continue };
        let u = out.entry(id).or_insert_with(|| MediaUse { media: id, ..Default::default() });
        u.timelines.extend(timelines);
        u.ranges.push((Time::ZERO, length(m)));
        u.shown.push((Time::ZERO, length(m)));
    }
    for u in out.values_mut() {
        u.ranges = join(std::mem::take(&mut u.ranges));
        u.shown = join(std::mem::take(&mut u.shown));
    }
    out
}
fn add(out: &mut BTreeMap<Id, MediaUse>, p: &Project, timeline: Id, c: &Clip, before: Time, after: Time) {
    let Some(m) = p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media) else { return };
    let u = out.entry(c.media).or_insert_with(|| MediaUse { media: c.media, ..Default::default() });
    u.clips += 1;
    u.timelines.insert(timeline);
    if !m.info.is_still() {
        let (mut a, mut b) = c.source_range();
        let speed = c.speed.abs().max(1.0);
        let (before, after) = if c.reverse { (after, before) } else { (before, after) };
        a = a - before.mul_f64(speed);
        b = b + after.mul_f64(speed);
        let frame = m.info.video.first().map_or(Time::ZERO, |v| v.rate.frame_dur());
        // whole source frames, and their neighbours
        let on = |t: Time, up: bool| match m.info.video.first() {
            Some(v) if v.rate.num > 0 && !v.vfr => {
                let f = v.rate.to_frame(t);
                let start = v.rate.from_frame(f);
                if up && start < t { v.rate.from_frame(f + 1) } else { start }
            }
            _ => t,
        };
        (a, b) = (on(a, false), on(b, true));
        u.shown.push((a.max(Time::ZERO), b.min(length(m)).max(a)));
        a = (a - frame * NEIGHBOURS).max(Time::ZERO);
        b += frame * NEIGHBOURS;
        if let Some(st) = &c.stabilization {
            // what the measurement covers stays measurable
            if let Some(v) = m.info.video.first().filter(|_| st.last > st.first) {
                a = a.min(v.rate.from_frame(st.first.max(0)));
                b = b.max(v.rate.from_frame(st.last + 1));
            }
        }
        if let (Some((first, last)), Some(v)) = (super::tied::frames(c), m.info.video.first()) {
            a = a.min(v.rate.from_frame(first));
            b = b.max(v.rate.from_frame(last + 1));
        }
        u.ranges.push((a, b.min(length(m).max(a))));
        // keys of a composition and expressions run in the time of the source: that of a cut file would be another one
        if p.reaches_far(c) {
            u.ranges.push((Time::ZERO, length(m)))
        }
    }
    // a clip is not rendered from itself: the numbers of media fall on the way back
    if let Some(o) = m.original.as_ref().filter(|o| o.media != c.media && o.media < m.id) {
        add(out, p, timeline, o, before, after);
    }
}
/// Files a media item consists of: one, all pictures of a sequence, or all pieces of a recording (and sound beside it).
pub fn files_of(m: &MediaItem) -> Vec<PathBuf> {
    let p = PathBuf::from(&m.path);
    if m.info.container == "image_sequence" {
        if let Ok(v) = pn_media::files_of(&p, &m.source()) {
            return v;
        }
    }
    let mut v = vec![p.clone()];
    v.extend(pn_media::others(&p));
    v
}
/// The same files with their names in a folder of their own. Cards that know their pieces by folders (AVCHD, P2) keep these.
pub fn layout(m: &MediaItem) -> Vec<(PathBuf, PathBuf)> {
    let v = files_of(m);
    let dir = Path::new(&m.path).parent().unwrap_or(Path::new("/")).to_path_buf();
    let by_folder = v.len() > 1 && dir.file_name().and_then(|d| d.to_str()).is_some_and(|d| ["STREAM", "VIDEO"].contains(&d.to_ascii_uppercase().as_str()));
    let root = if by_folder { dir.parent().unwrap_or(&dir).to_path_buf() } else { dir };
    v.into_iter()
        .map(|f| {
            let rel = f.strip_prefix(&root).map(Path::to_path_buf).unwrap_or_else(|_| PathBuf::from(f.file_name().unwrap_or_default()));
            (f, rel)
        })
        .collect()
}
#[derive(Clone, Debug, Default)]
pub struct Needs {
    pub uses: BTreeMap<Id, MediaUse>,
    /// Media no timeline uses.
    pub unused: Vec<Id>,
    pub offline: Vec<Id>,
    /// LUT files with the number of places that name them.
    pub luts: BTreeMap<String, usize>,
    pub missing_luts: Vec<String>,
    pub pictures: Vec<String>,
    pub fonts: Vec<Font>,
    /// HTML graphics by their keys, and those of them whose template is not in the library of this Mac (`along`).
    pub graphics: BTreeSet<String>,
    pub missing_graphics: Vec<String>,
    /// Bytes of the files that are there: media, proxies.
    pub media_bytes: u64,
    pub proxy_bytes: u64,
}
pub fn needs(p: &Project) -> Needs {
    let uses = uses(p, &[]);
    let unused = p.media.keys().filter(|id| !uses.contains_key(id)).copied().collect();
    let offline = p.media.values().filter(|m| m.offline).map(|m| m.id).collect();
    let graphics = super::along::keys(p);
    let missing_graphics = graphics.iter().filter(|k| pn_media::web::installed(k).is_err()).cloned().collect();
    let mut n = Needs { uses, unused, offline, fonts: named(p), graphics, missing_graphics, ..Default::default() };
    let mut sizes: HashMap<PathBuf, u64> = HashMap::new();
    let mut size = |p: PathBuf| *sizes.entry(p.clone()).or_insert_with(|| std::fs::metadata(&p).map_or(0, |m| m.len()));
    for m in p.media.values() {
        n.media_bytes += files_of(m).into_iter().map(&mut size).sum::<u64>();
        if !m.proxy_path.is_empty() {
            n.proxy_bytes += size(m.proxy_path.clone().into());
        }
    }
    for ((k, s), c) in list(p) {
        match k {
            Place::Lut => {
                if !Path::new(&s).is_file() {
                    n.missing_luts.push(s.clone());
                }
                n.luts.insert(s, c);
            }
            Place::Picture => n.pictures.push(s),
            _ => {}
        }
    }
    n
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    fn media(p: &mut Project, frames: i64) -> Id {
        let r = FrameRate::new(25, 1);
        let v = VideoStream { codec: "prores_422".into(), width: 64, height: 64, rate: r, frames, duration: r.from_frame(frames), ..Default::default() };
        p.add_media(MediaItem { name: "m".into(), path: "/m.mov".into(), info: MediaInfo { video: vec![v], duration: r.from_frame(frames), ..Default::default() }, ..Default::default() })
    }
    fn seq(p: &mut Project, clips: Vec<Clip>) -> Id {
        let t = Track { id: p.new_id(), clips: clips.into_iter().map(Arc::new).collect(), ..Default::default() };
        p.add_sequence(Sequence { rate: FrameRate::new(25, 1), video: vec![Arc::new(t)], ..Default::default() })
    }
    #[test]
    fn ranges_cover_what_is_shown_and_no_more() {
        let r = FrameRate::new(25, 1);
        let f = |n: i64| r.from_frame(n);
        let mut p = Project::default();
        let m = media(&mut p, 1000);
        let clip = |id: Id, start: i64, dur: i64, src: i64| Clip { id, media: m, start: f(start), dur: f(dur), src_in: f(src), ..Default::default() };
        let a = clip(10, 0, 50, 100);
        let mut b = clip(11, 50, 50, 600);
        b.head = Some(Transition { dur: f(20), align: 0.5, ..Default::default() });
        seq(&mut p, vec![a, b]);
        let u = &uses(&p, &[])[&m];
        assert_eq!((u.clips, u.timelines.len()), (2, 1));
        // the dissolve takes ten frames more on each side, and eight neighbours
        assert_eq!(u.ranges, [(f(92), f(168)), (f(582), f(658))]);
        let mi = p.media[&m].clone();
        assert_eq!(u.with_handles(&mi, f(25)), [(f(67), f(193)), (f(557), f(683))]);
        // the picture of an image wipe is used, whole
        let wipe = media(&mut p, 40);
        let mut x = Transition { kind: "matte_wipe".into(), dur: f(20), ..Default::default() };
        pn_model::transition::set_picture(&mut x, Some(wipe));
        let mut q = p.clone();
        let sid = *q.sequences.keys().next().unwrap();
        pn_model::edit::set_transition(&mut q, sid, 11, true, Some(x)).unwrap();
        assert_eq!(needs(&p).unused, [wipe]);
        assert!(needs(&q).unused.is_empty());
        assert_eq!(uses(&q, &[])[&wipe].ranges, [(f(0), f(40))]);
        // handles that meet are one range, and none leaves the media
        assert_eq!(u.with_handles(&mi, f(400)), [(f(0), f(1000))]);
        assert_eq!(u.total(), f(152));
    }
    #[test]
    fn speed_reverse_and_nesting() {
        let r = FrameRate::new(25, 1);
        let f = |n: i64| r.from_frame(n);
        let mut p = Project::default();
        let m = media(&mut p, 1000);
        let c = Clip { id: 20, media: m, dur: f(10), src_in: f(200), speed: 4.0, reverse: true, ..Default::default() };
        let inner = seq(&mut p, vec![c]);
        let n = Clip { id: 30, kind: ClipKind::Compound, sequence: inner, dur: f(10), ..Default::default() };
        let outer = seq(&mut p, vec![n]);
        let other = seq(&mut p, vec![]);
        assert_eq!(uses(&p, &[outer])[&m].ranges, [(f(192), f(248))]);
        assert!(uses(&p, &[other]).is_empty());
        assert_eq!(reached(&p, &[outer]), [inner, outer].into());
        assert_eq!(needs(&p).unused, Vec::<Id>::new());
    }
}
