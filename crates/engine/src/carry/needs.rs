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
    /// With what something else uses of it.
    pub fn also(&mut self, o: &MediaUse) {
        self.clips += o.clips;
        self.timelines.extend(&o.timelines);
        for (a, b) in [(&mut self.ranges, &o.ranges), (&mut self.shown, &o.shown)] {
            a.extend(b);
            *a = join(std::mem::take(a))
        }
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
                add(&mut out, p, (s, t.kind), c, before, after);
                // other takes of the same place, with what is done to them there
                for (_, k) in c.takes.iter().enumerate().filter(|(i, k)| *i != c.take as usize && k.kind == ClipKind::Media) {
                    let (media, src_in, dur, remap) = (k.media, k.src_in, k.dur, k.remap.clone());
                    let (start, group, fx, video) = (c.start, c.group, c.fx.clone(), c.video.clone());
                    let x = Clip { media, src_in, dur, remap, start, group, fx, video, speed: k.speed, reverse: k.reverse, freeze: k.freeze, key_origin: k.key_origin, stabilization: k.stabilization.clone(), ..Default::default() };
                    add(&mut out, p, (s, t.kind), &x, Time::ZERO, Time::ZERO);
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
    // sound that was recorded at the same time goes with its picture, whole; so do its mattes, and the recording of its right eye
    let mut todo: Vec<Id> = out.keys().copied().collect();
    let mut with: BTreeSet<Id> = BTreeSet::new();
    while let Some(id) = todo.pop() {
        let (Some(m), Some(timelines)) = (p.media.get(&id), out.get(&id).map(|u| u.timelines.clone())) else { continue };
        for id in m.synced.iter().map(|s| s.media).chain(m.mattes.iter().map(|a| a.media)).chain(m.decode.right_eye.map(|e| e.media)) {
            let Some(m) = p.media.get(&id) else { continue };
            let u = out.entry(id).or_insert_with(|| MediaUse { media: id, ..Default::default() });
            let known = u.timelines.len();
            u.timelines.extend(&timelines);
            let more = u.timelines.len() > known;
            if with.insert(id) {
                u.ranges.push((Time::ZERO, length(m)));
                u.shown.push((Time::ZERO, length(m)));
            }
            // (what goes with it goes too)
            if more {
                todo.push(id)
            }
        }
    }
    for u in out.values_mut() {
        u.ranges = join(std::mem::take(&mut u.ranges));
        u.shown = join(std::mem::take(&mut u.shown));
    }
    out
}
fn add(out: &mut BTreeMap<Id, MediaUse>, p: &Project, (s, kind): (&Sequence, TrackKind), c: &Clip, before: Time, after: Time) {
    let Some(m) = p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media) else { return };
    let u = out.entry(c.media).or_insert_with(|| MediaUse { media: c.media, ..Default::default() });
    u.clips += 1;
    u.timelines.insert(s.id);
    if !m.info.is_still() {
        let far = pn_render::looks_at(p, s, kind, c, (c.start - before, c.end() + after));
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
        // the moments that its effects look at besides
        if let Some((x, y)) = far {
            (a, b) = (a.min(on(x, false)), b.max(on(y + Time(1), true)))
        }
        // the frames beside them that drawing it reads: blending, optical flow, noise reduction over time (none for most)
        let near = pn_render::neighbours(p, c);
        a = (a - frame * near).max(Time::ZERO);
        b += frame * near;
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
        add(out, p, (s, kind), o, before, after);
    }
}
/// Files a media item consists of: one, all pictures of a sequence, all pieces of a recording (and sound beside it), an animation and the pictures that it shows.
pub fn files_of(m: &MediaItem) -> Vec<PathBuf> {
    let p = PathBuf::from(&m.path);
    if m.info.container == "image_sequence" {
        if let Ok(v) = pn_media::files_of(&p, &m.source()) {
            return v;
        }
    }
    let mut v = vec![p.clone()];
    v.extend(pn_media::others(&p));
    v.extend(pn_media::pictures_beside(&p).0);
    v
}
/// What a card has of a recording in another folder than its picture (P2: CONTENTS/VIDEO/0001AB.MXF and CONTENTS/CLIP/0001AB.XML; `pn_demux::vendor` reads it there).
fn described(p: &Path) -> Option<PathBuf> {
    let dir = p.parent().filter(|d| d.file_name().is_some_and(|n| n.eq_ignore_ascii_case("VIDEO")))?;
    Some(dir.parent()?.join("CLIP").join(format!("{}.XML", file_stem(&p.to_string_lossy())))).filter(|f| f.is_file())
}
/// Pictures of a run that are not there, in words: those that the film has had, and those that were not there when it was imported. (Of one that is away altogether that is said of it.)
fn lost(m: &MediaItem) -> Vec<String> {
    let (Pictures::Run { first, frames, .. }, Some(n)) = (m.pictures(), numbered::Numbered::any(Path::new(&m.path))) else { return vec![] };
    let (had, never): (Vec<i64>, Vec<i64>) = (0..frames as i64).filter(|i| !n.has(first + i)).partition(|i| m.imported().members.0.get(*i as usize) != Some(&0));
    if had.len() + never.len() == frames as usize {
        return vec![];
    }
    let told = |v: Vec<i64>, what: &str| (!v.is_empty()).then(|| format!("{} of its {frames} pictures {what}: {}", v.len(), gaps(&n, first, &v)));
    [told(had, "are not there any more"), told(never, "were not there when it was imported")].into_iter().flatten().collect()
}
/// "r_0003.png, r_0005.png – r_0009.png": the first of them.
fn gaps(n: &numbered::Numbered, first: i64, v: &[i64]) -> String {
    const NAMED: usize = 6;
    let mut runs: Vec<(i64, i64)> = vec![];
    for i in v {
        match runs.last_mut() {
            Some(r) if r.1 + 1 == *i => r.1 = *i,
            _ => runs.push((*i, *i)),
        }
    }
    let one = |r: &(i64, i64)| if r.0 == r.1 { n.name(first + r.0) } else { format!("{} – {}", n.name(first + r.0), n.name(first + r.1)) };
    let all = if runs.len() > NAMED { ", …" } else { "" };
    format!("{}{all}", runs.iter().take(NAMED).map(one).collect::<Vec<_>>().join(", "))
}
/// All files of one recording of the pool: whoever takes it to another place takes these.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recording {
    /// The folder that all of its own lie in, or below.
    pub root: PathBuf,
    /// Its own, each with its name below that.
    pub files: Vec<(PathBuf, PathBuf)>,
    /// They are read together by their names, and by how they lie: in another place they have a folder of their own, in which each is called as it is.
    pub together: bool,
    /// What cameras wrote beside each of them, the same.
    pub beside: Vec<(PathBuf, PathBuf)>,
    /// What of it is not there, and what lies beside it and could not be looked at: each in words.
    pub missed: Vec<String>,
}
/// `sidecars`: with what cameras wrote beside its files. The small copy of it that the film names goes by itself.
pub fn recording(m: &MediaItem, sidecars: bool) -> Recording {
    recording_in(&mut Default::default(), m, sidecars)
}
/// The same, of many of them.
pub fn recording_in(known: &mut crate::files::Beside, m: &MediaItem, sidecars: bool) -> Recording {
    let (main, sequence) = (Path::new(&m.path), m.info.container == "image_sequence");
    let mut files = files_of(m);
    let dir = main.parent().unwrap_or(Path::new("/")).to_path_buf();
    // the files that it was read of when it was imported (`pn_demux::spans`): where the first is gone, nothing else leads to them
    let mut missed = vec![];
    let was = ["segments", "sound_files"].into_iter().filter_map(|k| m.imported().meta.get(k)).flat_map(|v| v.split(", ")).filter(|n| !n.is_empty() && *n == file_name(n));
    for n in was {
        if files.iter().any(|f| f.file_name().is_some_and(|x| x == n)) {
            continue;
        }
        match [dir.join(n), dir.with_file_name("AUDIO").join(n)].into_iter().find(|f| f.is_file()) {
            Some(f) => files.push(f),
            None => missed.push(format!("{n} is a part of the recording, and is not there")),
        }
    }
    missed.extend(lost(m));
    let mut r = Recording { missed, together: sequence || files.len() > 1, ..Default::default() };
    // cards that know their pieces by folders (AVCHD, P2) keep these
    let card = dir.file_name().and_then(|d| d.to_str()).is_some_and(|d| ["STREAM", "VIDEO"].contains(&d.to_ascii_uppercase().as_str()));
    let more = described(main).filter(|_| sidecars && !sequence);
    r.together |= more.is_some();
    r.root = if card && r.together && !sequence { dir.parent().unwrap_or(&dir).to_path_buf() } else { dir };
    let below = |f: &Path| f.strip_prefix(&r.root).map(Path::to_path_buf).unwrap_or_else(|_| PathBuf::from(f.file_name().unwrap_or_default()));
    r.files = files.into_iter().map(|f| (below(&f), f)).map(|(rel, f)| (f, rel)).collect();
    r.beside.extend(more.map(|f| (below(&f), f)).map(|(rel, f)| (f, rel)));
    r.missed.extend(pn_media::pictures_beside(main).1.into_iter().map(|n| format!("{n} is a picture that the animation shows, and is not there")));
    // (a sequence has thousands of pictures, and nothing beside them)
    for (f, rel) in r.files.iter().filter(|_| sidecars && !sequence) {
        // (of one that is not there that is said, and that is all)
        if !f.exists() {
            continue;
        }
        let (side, missed) = crate::files::companions_in(known, f);
        r.missed.extend(missed.into_iter().map(|x| x.1));
        for s in side {
            let known = s == Path::new(&m.proxy_path) || r.files.iter().chain(&r.beside).any(|x| x.0 == s);
            if let Some(n) = s.file_name().filter(|_| !known) {
                let rel = rel.with_file_name(n);
                r.beside.push((s, rel))
            }
        }
    }
    r
}
/// The same of what a film names besides its pool (`places`): the file, with whatever is read because it is (the parts of a model, the tables of a configuration, every picture of a run). Nothing of what is
/// only written there, or looked for.
pub fn behind(k: Place, s: &str) -> Recording {
    let at = Path::new(s);
    let one = |f: &Path| vec![(f.to_path_buf(), PathBuf::from(f.file_name().unwrap_or_default()))];
    let beside: Vec<PathBuf> = match k {
        Place::Media | Place::Proxy | Place::Package | Place::LutFolder | Place::Render | Place::Written => return Recording::default(),
        Place::Lut | Place::Picture | Place::Response | Place::Data => return Recording { root: at.parent().map(PathBuf::from).unwrap_or_default(), files: one(at), ..Default::default() },
        Place::Model => pn_render::three::assets::load(at).map(|l| l.asset.files()).unwrap_or_default(),
        Place::Config => pn_color::ocio::Config::open(s).map(|c| c.files()).unwrap_or_default().into_iter().filter(|f| f != at).collect(),
        Place::Deep => pn_model::places::frames(s),
    };
    let root = at.parent().and_then(|p| p.canonicalize().ok()).unwrap_or_default();
    let mut r = Recording { root, together: true, ..Default::default() };
    // (a run of pictures is called by its pattern)
    if k != Place::Deep || !s.contains('#') {
        r.files = one(at)
    }
    for f in beside {
        let sub = f.parent().and_then(|p| p.canonicalize().ok()).and_then(|p| p.strip_prefix(&r.root).ok().map(PathBuf::from)).unwrap_or_default();
        let rel = sub.join(f.file_name().unwrap_or_default());
        r.files.push((f, rel))
    }
    r
}
/// Every file that a film has a use for: its recordings with what lies beside them, their small copies, whatever else it names (`behind`); and what a named state of it has that it has not itself any more.
/// Whoever takes a file away asks here first.
pub fn all_files(p: &Project) -> BTreeSet<PathBuf> {
    let mut out = BTreeSet::new();
    let mut known = crate::files::Beside::default();
    let mut take = |out: &mut BTreeSet<PathBuf>, p: &Project, of: &dyn Fn(&MediaItem) -> bool| {
        for m in p.media.values().filter(|m| of(m)) {
            let r = recording_in(&mut known, m, true);
            out.extend(r.files.into_iter().chain(r.beside).map(|f| f.0));
            if places::is_file_name(&m.proxy_path) {
                out.insert(m.proxy_path.clone().into());
            }
        }
        for (k, s) in list(p).into_keys() {
            out.extend(behind(k, &s).files.into_iter().map(|f| f.0))
        }
    };
    take(&mut out, p, &|_| true);
    // (a recording that the film has is found for its states where the film has it: `named::film`)
    for f in named::films(p).into_iter().flatten() {
        take(&mut out, &f, &|m| !p.media.get(&m.id).is_some_and(|o| o.imported().fingerprint == m.imported().fingerprint))
    }
    out
}
/// Recordings in whose pictures something was measured that the film shows: outlines that were followed (masks), how the camera shook. It lies in the cache of this Mac (`package::CACHES`).
pub fn measured(p: &Project) -> [BTreeSet<Id>; 2] {
    let [mut masks, mut steady] = [BTreeSet::new(), BTreeSet::new()];
    let clips = p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).chain(p.media.values().flat_map(|m| m.original.iter().chain(&m.photo)));
    for c in clips {
        if c.grade.iter().chain(&c.versions).any(|g| g.nodes.iter().any(|n| n.windows.iter().any(|w| w.outline.is_some()))) {
            masks.insert(c.media);
        }
        steady.extend(c.stabilization.as_ref().map(|_| c.media));
        steady.extend(c.takes.iter().filter(|t| t.stabilization.is_some()).map(|t| t.media))
    }
    for m in p.media.values().filter(|m| m.grades.iter().any(|g| g.nodes.iter().any(|n| n.windows.iter().any(|w| w.outline.is_some())))) {
        masks.insert(m.id);
    }
    [masks, steady]
}
/// What a film draws or plays with that is installed on each Mac and goes along with no film: plug-ins of other makers and of Pounce's kind, networks that somebody gave. By their names, with
/// what each is.
pub fn installed(p: &Project) -> Vec<(String, &'static str)> {
    fn kinds(v: &serde_json::Value, out: &mut BTreeSet<String>) {
        use serde_json::Value::*;
        match v {
            Object(o) => o.iter().for_each(|(k, v)| match v {
                String(s) if matches!(k.as_str(), "kind" | "fx" | "type" | "generator") => {
                    let s = s.trim_start_matches("fx.").trim_start_matches("gen.");
                    if [plugins::AU, plugins::OFX, plugins::VST3, plug::PLUG].iter().any(|h| s.starts_with(h)) {
                        out.insert(s.into());
                    }
                }
                v => kinds(v, out),
            }),
            Array(a) => a.iter().for_each(|v| kinds(v, out)),
            _ => {}
        }
    }
    let mut found = BTreeSet::new();
    // (found in what the film says, as `along::keys`: no place can be forgotten)
    if let Ok(v) = serde_json::to_value(Project { snapshots: vec![], ui: serde_json::Value::Null, ..p.clone() }) {
        kinds(&v, &mut found)
    }
    let name = |k: &str| match k {
        k if plugins::hosted(k) => pn_audio::au::known(k).map(|x| x.component.name.clone()),
        k => plug::find(k).map(|x| x.package.manifest.id.clone()),
    };
    let plug_ins = found.iter().map(|k| (name(k).filter(|n| !n.is_empty()).unwrap_or_else(|| k.clone()), "a plug-in"));
    plug_ins.chain(p.networks.values().map(|n| (n.name.clone(), "a network"))).collect()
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
        // the dissolve takes ten frames more on each side; nothing blends, and no frame beside them is read
        assert_eq!(u.ranges, [(f(100), f(160)), (f(590), f(650))]);
        let mi = p.media[&m].clone();
        assert_eq!(u.with_handles(&mi, f(25)), [(f(75), f(185)), (f(565), f(675))]);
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
        assert_eq!(u.total(), f(120));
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
        assert_eq!(uses(&p, &[outer])[&m].ranges, [(f(200), f(240))]);
        // blended between frames, it reads the one beside each
        let mut q = p.clone();
        let c = q.seq(inner).unwrap().video[0].clips[0].id;
        q.clip_mut(inner, c).unwrap().retime = RetimeMode::Blend;
        assert_eq!(uses(&q, &[outer])[&m].ranges, [(f(199), f(241))]);
        // noise reduction over two frames on each side, from a key on
        let s = pn_model::schemas::node();
        let mut n = Node { id: 1, ..Default::default() };
        n.params.set_f(s, s.defs[pn_model::schemas::np::NR_T_LUMA].id, 0.5).unwrap();
        n.params.add_key(s, s.defs[pn_model::schemas::np::NR_FRAMES].id, Keyframe::new(f(5), 2.0)).unwrap();
        let mut q = p.clone();
        q.clip_mut(inner, c).unwrap().grade = Some(Arc::new(Grade { nodes: vec![n], output: 1, ..Default::default() }));
        assert_eq!(uses(&q, &[outer])[&m].ranges, [(f(198), f(242))]);
        assert!(uses(&p, &[other]).is_empty());
        assert_eq!(reached(&p, &[outer]), [inner, outer].into());
        assert_eq!(needs(&p).unused, Vec::<Id>::new());
    }
}
