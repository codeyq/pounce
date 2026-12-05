//! What files of earlier versions say is said again in the words of this one, so that they look as they did.
use crate::*;
use pn_base::Id;
use std::sync::Arc;

/// Files before minor version 2 took the threshold of a light effect as a number of a picture for a display. The switch says so, so that they keep
/// their look, whatever of the threshold they set.
const SCENE_LIGHT: u32 = 2;
/// Files before minor version 3 counted the audio tracks to say under which one a track ducks; the first one, when they said nothing.
const DUCK_BY_ID: u32 = 3;
/// Jobs in files before minor version 4 looked at the marks when they began.
const OWN_RANGE: u32 = 4;

fn ducks(q: &mut Sequence) {
    let ids: Vec<Id> = q.audio.iter().map(|t| t.id).collect();
    let says = |t: &Track| t.audio.number("duck_source").is_some() || duck::on(t);
    for t in q.audio.iter_mut().filter(|t| says(t)) {
        let t = Arc::make_mut(t);
        let at = t.audio.number("duck_source").map_or(0, |n| n.max(0.0) as usize);
        duck::set_source(&mut t.audio, ids.get(at).copied())
    }
    for b in q.buses.iter_mut().filter(|b| b.audio.number("duck_source").is_some() || duck::switched(&b.audio)) {
        let b = Arc::make_mut(b);
        let at = b.audio.number("duck_source").map_or(0, |n| n.max(0.0) as usize);
        duck::set_source(&mut b.audio, ids.get(at).copied())
    }
    // the main output ducks nothing
    if q.master.number("duck_source").is_some() {
        q.master.reset("duck_source")
    }
}

/// Effects of a project: those of clips, and the nodes that are one.
fn levels(kind: &str, params: &mut ParamSet) {
    let Some(s) = schemas::video_fx(kind) else { return };
    if s.def("scene_light").is_some() && params.is_default("scene_light") {
        let _ = params.set_f(s, "scene_light", 0.0);
    }
}
fn grade(g: &mut Arc<Grade>) {
    if g.nodes.iter().any(|n| n.kind == NodeType::Fx && !n.fx.is_empty()) {
        for n in Arc::make_mut(g).nodes.iter_mut().filter(|n| n.kind == NodeType::Fx) {
            let kind = n.fx.clone();
            levels(&kind, &mut n.params)
        }
    }
}
/// Files before minor version 6 drew documents in grey with a colour profile without the tone curve of the profile: that they look otherwise now is said when
/// such a file is opened, until it is saved.
const GREY_BY_PROFILE: u32 = 6;
static GREY: std::sync::OnceLock<fn(&std::path::Path) -> bool> = std::sync::OnceLock::new();
/// Who tells whether a file is a document in grey that is drawn by the tone curve of its profile (`pn_media`).
pub fn on_grey(f: fn(&std::path::Path) -> bool) {
    let _ = GREY.set(f);
}
fn grey(p: &Project, minor: u32) -> Option<String> {
    let by_profile = GREY.get().filter(|_| minor < GREY_BY_PROFILE)?;
    let document = |m: &MediaItem| m.path.rsplit_once('.').is_some_and(|(_, x)| x.eq_ignore_ascii_case("psd") || x.eq_ignore_ascii_case("psb"));
    let ids: Vec<Id> = p.media.values().filter(|m| document(m) && by_profile(std::path::Path::new(&m.path))).map(|m| m.id).collect();
    if ids.is_empty() {
        return None;
    }
    Some(format!("{} document(s) in grey with a colour profile are drawn by the tone curve of their profile now, and look a little otherwise than when the project was saved: {}", ids.len(), named(&ids)))
}
/// Files before minor version 7 had recordings of a sound field (orders 1 to 3) folded down to stereo: that they sound otherwise now is said when such a file
/// is opened, until it is saved.
const FIELDS_DECODED: u32 = 7;
fn fields(p: &Project, minor: u32) -> Option<String> {
    if minor >= FIELDS_DECODED {
        return None;
    }
    let of = |m: &MediaItem, i: u32| m.info.audio.get(i as usize).is_some_and(|a| ["ambisonic 1", "ambisonic 2", "ambisonic 3"].iter().any(|o| a.layout.starts_with(o)));
    let has: std::collections::HashSet<Id> = p.media.values().filter(|m| (0..m.info.audio.len() as u32).any(|i| of(m, i))).map(|m| m.id).collect();
    if has.is_empty() {
        return None;
    }
    let heard = |c: &Clip| has.contains(&c.media) && p.media.get(&c.media).is_some_and(|m| m.info.streams(c.stream).into_iter().any(|i| of(m, i)));
    let ids: std::collections::BTreeSet<Id> = p.sequences.values().flat_map(|q| &q.audio).flat_map(|t| &t.clips).filter(|c| heard(c)).map(|c| c.media).collect();
    if ids.is_empty() {
        return None;
    }
    Some(format!("{} recording(s) of a sound field are decoded for the loudspeakers of their track now, and sound a little otherwise than when the project was saved: {}", ids.len(), named(&ids.into_iter().collect::<Vec<_>>())))
}
/// Photographs that were developed before the correction of fringes had its two ways look as they did: they were made with the one that is `precise` now. (A
/// film that does not say it is `classic`; photographs of minor version 6 have no such effect but one that was put there by hand.)
const PHOTO_FRINGES: u32 = 7;
fn fringes(p: &mut Project, minor: u32) {
    if minor < PHOTO_FRINGES || !p.sequences.values().any(|q| q.album) {
        return;
    }
    fn says_nothing(e: &Effect) -> bool {
        e.kind == "chromatic_correction" && e.params.is_default("method")
    }
    let mut groups: std::collections::HashSet<Id> = Default::default();
    for q in p.sequences.values_mut().filter(|q| q.album) {
        groups.extend(q.video.iter().flat_map(|t| &t.clips).map(|c| c.group));
        if !q.video.iter().flat_map(|t| &t.clips).any(|c| c.fx.iter().any(says_nothing)) {
            continue;
        }
        for c in Arc::make_mut(q).video.iter_mut().flat_map(|t| &mut Arc::make_mut(t).clips).filter(|c| c.fx.iter().any(says_nothing)) {
            Arc::make_mut(c).fx.iter_mut().filter(|e| says_nothing(e)).for_each(|e| schemas::begin(&e.kind, &mut e.params))
        }
    }
    for e in p.groups.iter_mut().filter(|g| groups.contains(&g.id)).flat_map(|g| &mut g.fx).filter(|e| says_nothing(e)) {
        schemas::begin(&e.kind, &mut e.params)
    }
}
/// The first of them, and how many more there are.
fn named(media: &[Id]) -> String {
    let more = if media.len() > 8 { format!(" and {} more", media.len() - 8) } else { String::new() };
    media[..media.len().min(8)].iter().map(|m| format!("media:{m}")).collect::<Vec<_>>().join(", ") + &more
}
/// Called with the minor version the file was written by. What is said of it.
pub(crate) fn bring_up(p: &mut Project, minor: u32) -> Vec<String> {
    looks(p, minor);
    fringes(p, minor);
    let photos = photos(p);
    let queue = if minor < OWN_RANGE { crate::queue::opened(p) } else { None };
    queue.into_iter().chain(photos).chain(grey(p, minor)).chain(fields(p, minor)).collect()
}
/// A photo was developed for each album by itself once (until 0.4.0; whoever has none of these finds nothing).
fn photos(p: &mut Project) -> Option<String> {
    let n = crate::edit::photos_apart(p);
    (n > 0).then(|| format!("{n} photo(s) that looked otherwise than in another album, or were in one album twice, are second copies now: they look as they did"))
}
fn looks(p: &mut Project, minor: u32) {
    if minor >= DUCK_BY_ID {
        return;
    }
    for q in p.sequences.values_mut().filter(|q| q.audio.iter().any(|t| !t.audio.is_empty()) || q.buses.iter().any(|b| !b.audio.is_empty()) || !q.master.is_empty()) {
        ducks(Arc::make_mut(q))
    }
    if minor >= SCENE_LIGHT {
        return;
    }
    let ids: Vec<Id> = p.sequences.keys().copied().collect();
    for id in ids {
        let Some(q) = p.sequences.get_mut(&id) else { continue };
        let q = Arc::make_mut(q);
        if let Some(g) = &mut q.grade {
            grade(g)
        }
        for t in q.tracks_mut() {
            let touched = t.clips.iter().any(|c| !c.fx.is_empty() || c.grade.is_some() || !c.versions.is_empty());
            if !touched {
                continue;
            }
            for c in &mut Arc::make_mut(t).clips {
                let c = Arc::make_mut(c);
                c.fx.iter_mut().for_each(|e| levels(&e.kind.clone(), &mut e.params));
                c.grade.iter_mut().chain(&mut c.versions).for_each(grade)
            }
        }
    }
    for m in p.media.values_mut().filter(|m| !m.grades.is_empty()) {
        Arc::make_mut(m).grades.iter_mut().for_each(grade)
    }
    for s in &mut p.stills {
        grade(&mut s.grade)
    }
    for g in &mut p.groups {
        g.graphs_mut().for_each(grade)
    }
}
