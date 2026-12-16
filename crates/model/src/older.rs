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
/// Masks of skin, hair, clothes and parts of faces are found otherwise since minor version 9. One that is in the cache stays as it is; one that has to be made
/// again may look otherwise: that is said when a file of before that has any is opened, until it is saved.
const PARTS_OF_PEOPLE: u32 = 9;
fn parts_of_people(p: &Project, minor: u32) -> Option<String> {
    if minor >= PARTS_OF_PEOPLE {
        return None;
    }
    let part = |o: OutlineOf| match o {
        OutlineOf::Skin | OutlineOf::FaceSkin | OutlineOf::Eyes | OutlineOf::Brows | OutlineOf::Lips | OutlineOf::Teeth | OutlineOf::Hair | OutlineOf::Clothes => true,
        OutlineOf::People | OutlineOf::EachPerson | OutlineOf::Objects | OutlineOf::Depth | OutlineOf::Sky | OutlineOf::Faces | OutlineOf::Surface => false,
        OutlineOf::Water | OutlineOf::Plants | OutlineOf::Buildings | OutlineOf::Mountains | OutlineOf::Ground => false,
    };
    let has = |g: &Arc<Grade>| g.nodes.iter().flat_map(|n| &n.windows).filter_map(|w| w.outline.as_ref()).any(|o| part(o.of));
    let groups: std::collections::HashSet<Id> = p.groups.iter().filter(|g| g.graphs().any(has)).map(|g| g.id).collect();
    let clips = p.sequences.values().flat_map(|q| &q.video).flat_map(|t| &t.clips);
    let seen = clips.filter(|c| groups.contains(&c.group) || c.grade.iter().chain(&c.versions).any(has)).map(|c| c.media);
    let kept = p.media.values().filter(|m| m.grades.iter().any(has)).map(|m| m.id);
    let ids: std::collections::BTreeSet<Id> = seen.chain(kept).filter(|m| p.media.contains_key(m)).collect();
    if ids.is_empty() {
        return None;
    }
    Some(format!("{} media have masks of skin, hair, clothes or parts of a face, which are found otherwise now: one that has to be made again may look otherwise than when the project was saved: {}", ids.len(), named(&ids.into_iter().collect::<Vec<_>>())))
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
/// Perspective, vignettes and how large effects of photographs are (the radius of sharpening, grain, clarity) went by the frame of their album until minor version 7;
/// they go by the photo now. A photo that is not of the shape of its album and has any of them keeps the frame (`Clip::by_frame`), in all of its albums: it looks as it did.
const BY_PHOTO: u32 = 8;
fn by_frame(p: &mut Project, minor: u32) {
    if minor < BY_PHOTO {
        framed(p, &|_| true);
    }
}
/// The photos (clips) of albums that `made` says 0.4 made that need the frame of their album to look as they did: they keep it. Their clips.
fn framed(p: &mut Project, made: &dyn Fn(Id) -> bool) -> Vec<Id> {
    if !p.sequences.values().any(|q| q.album) {
        return vec![];
    }
    let photo = |c: &Clip| c.kind == ClipKind::Media && made(c.id) && !c.by_frame && p.media.get(&c.media).is_some_and(|m| m.info.is_still());
    let needs: std::collections::HashSet<Id> =
        p.sequences.values().filter(|q| q.album).flat_map(|q| q.video.iter().flat_map(|t| &t.clips).filter(|c| photo(c) && frame_counts(p, c, q)).map(|c| c.media)).collect();
    if needs.is_empty() {
        return vec![];
    }
    let mut out = vec![];
    let of = |c: &Clip| c.kind == ClipKind::Media && needs.contains(&c.media) && made(c.id);
    for q in p.sequences.values_mut().filter(|q| q.album && q.video.iter().flat_map(|t| &t.clips).any(|c| of(c))) {
        for t in Arc::make_mut(q).video.iter_mut().filter(|t| t.clips.iter().any(|c| of(c))) {
            for c in Arc::make_mut(t).clips.iter_mut().filter(|c| of(c)) {
                Arc::make_mut(c).by_frame = true;
                out.push(c.id)
            }
        }
    }
    // (and as it is kept where it is in no album)
    for m in p.media.values_mut().filter(|m| needs.contains(&m.id) && m.photo.as_ref().is_some_and(|c| made(c.id))) {
        if let Some(c) = &mut Arc::make_mut(m).photo {
            Arc::make_mut(c).by_frame = true
        }
    }
    out
}
/// The photo of a clip looks otherwise by its own size than by the frame of its album: it is of another shape, and is turned in space, or has effects.
fn frame_counts(p: &Project, c: &Clip, q: &Sequence) -> bool {
    if crate::edit::filled(p, c, q).is_none_or(|k| k.iter().all(|k| (k - 1.0).abs() < 0.005)) {
        return false;
    }
    let turned = !c.video.is_default("pitch") || !c.video.is_default("yaw");
    let group = p.groups.iter().find(|g| c.group != 0 && g.id == c.group);
    let graphs = c.grade.iter().chain(&c.versions).chain(group.into_iter().flat_map(|g| g.graphs()));
    // (effects as nodes, and what a corrector lays over the picture as a photograph has it)
    const OVER: [&str; 4] = ["dehaze", "clarity", "texture", "grain"];
    let node = |n: &Node| n.kind == NodeType::Fx && !n.fx.is_empty() || n.kind == NodeType::Corrector && OVER.iter().any(|k| !n.params.is_default(k));
    turned || !c.fx.is_empty() || group.is_some_and(|g| !g.fx.is_empty()) || graphs.flat_map(|g| &g.nodes).any(node)
}
/// Camera RAW was developed with the tone curve that a DNG holds taken back out of its light above white until minor version 7: a DNG with one keeps that
/// (`Develop::curve_out`), so that it looks as it did.
const CURVE_KEPT: u32 = 8;
static CURVED: std::sync::OnceLock<fn(&std::path::Path) -> bool> = std::sync::OnceLock::new();
/// Who tells whether a DNG holds a tone curve (ProfileToneCurve).
pub fn on_curve(f: fn(&std::path::Path) -> bool) {
    let _ = CURVED.set(f);
}
fn curves(p: &mut Project, minor: u32) {
    if minor < CURVE_KEPT {
        curved_out(p, &|_| true);
    }
}
/// The DNGs that hold a tone curve and that `made` says 0.4 made: they keep it taken out (`Develop::curve_out`). Their ids.
fn curved_out(p: &mut Project, made: &dyn Fn(Id) -> bool) -> Vec<Id> {
    let Some(curved) = CURVED.get() else { return vec![] };
    let dng = |m: &MediaItem| made(m.id) && !m.decode.raw.curve_out && m.is_raw() && m.info.is_still() && m.path.rsplit_once('.').is_some_and(|(_, x)| x.eq_ignore_ascii_case("dng"));
    let ids: Vec<Id> = p.media.values().filter(|m| dng(m) && curved(std::path::Path::new(&m.path))).map(|m| m.id).collect();
    for id in &ids {
        if let Ok(m) = p.media_mut(*id) {
            m.decode.raw.curve_out = true
        }
    }
    // (a clip that reads it its own way, its white balance set on the clip, read it so too)
    let own: Vec<(Id, Id)> = p.sequences.values().flat_map(|s| s.video.iter().flat_map(|t| t.clips.iter()).filter(|c| ids.contains(&c.media) && c.input.raw.is_some_and(|r| !r.curve_out)).map(|c| (s.id, c.id)).collect::<Vec<_>>()).collect();
    for (s, c) in own {
        if let Some(r) = p.clip_mut(s, c).ok().and_then(|c| c.input.raw.as_mut()) {
            r.curve_out = true
        }
    }
    ids
}

// ------------------------------------------------------------------ saved by somebody else
/// What this version notes on a film that it saved, beside its bytes (an extended attribute: it goes with the file, and 0.4.x keeps it when it saves over
/// the film, as it keeps every attribute): the hash of the bytes that it wrote and the first id that it had not given then. 0.4.x writes nothing into a film
/// or beside it that tells its version, and keeps the minor of 8 of a film of 0.5: a film whose bytes are not those of the note was saved since by somebody
/// else (a version before 8, or another program), and what has an id from there on was made there.
pub const WRITTEN: &str = "com.pounce.written";
/// The note of a film that is written so.
pub fn written(text: &[u8], next: Id) -> String {
    format!("{:016x} {next}", pn_base::hash64(text, 0))
}
/// Notes beside a film that this version has just written (`text`, with `next` the first id that it had not given): every way in which it writes a film
/// does (a save, the project manager, a snapshot or a template written as a film, an archive, the states that it keeps).
pub fn note_written(file: &std::path::Path, text: &[u8], next: Id) {
    let _ = pn_base::sys::note(file, WRITTEN, &written(text, next));
    let _ = pn_base::sys::note(file, FIELDS, crate::foreign::fields_mark());
}
/// The fields of the build that wrote a file (`foreign::fields_mark`).
pub const FIELDS: &str = "com.pounce.fields";
/// The build that wrote the file last knows the fields that this one knows, and no others: what it wrote of a timeline is read later as it would be now
/// (`timelines`).
pub(crate) fn fields_as_here(file: &std::path::Path) -> bool {
    pn_base::sys::noted(file, FIELDS).is_some_and(|m| m == crate::foreign::fields_mark())
}
/// A copy of the bytes of a film takes its note along (states that go with a film, a library that is backed up): what it says of them is true of the copy.
pub fn note_along(from: &std::path::Path, to: &std::path::Path) {
    if let Some(n) = pn_base::sys::noted(from, WRITTEN) {
        let _ = pn_base::sys::note(to, WRITTEN, &n);
    }
    if let Some(n) = pn_base::sys::noted(from, FIELDS) {
        let _ = pn_base::sys::note(to, FIELDS, &n);
    }
}
/// Notes beside a film what this version noted of it where it could not be kept beside it (the list of contents of a package): only where that is of
/// these very bytes, and the film has no note of its own.
pub fn note_as(file: &std::path::Path, note: &str) {
    let Some((sum, _)) = note.split_once(' ') else { return };
    let Ok(bytes) = pn_base::bounded::read(file, pn_base::bounded::PROJECT) else { return };
    if pn_base::sys::noted(file, WRITTEN).is_none() && u64::from_str_radix(sum, 16).is_ok_and(|s| s == pn_base::hash64(&bytes, 0)) {
        let _ = pn_base::sys::note(file, WRITTEN, note);
    }
}
/// Work that comes home (a hand-off, `project_package op=return`) in a film that this version did not write last: what has an id from `since` on (the
/// first id that was not given when it was handed off) was made there, where that may have been 0.4.x, and looks as it did there (`made_since`). What is
/// said of it.
pub fn came_home(p: &mut Project, film: &std::path::Path, since: Id) -> Vec<String> {
    let Ok(text) = pn_base::bounded::text(film, crate::load::MAX_FILE as u64) else { return vec![] };
    if writer(film, &text) == Writer::This {
        return vec![];
    }
    made_since(p, Some(since))
}
/// Of the notes of a film: what they say of what was made where somebody else wrote it (`made_since`, `unmarked`, `work`).
pub fn of_others(notes: &[String]) -> Vec<String> {
    // (parts of the sentences of this file, which the words of the window read whole)
    let of = |n: &&String| ["since this version did (a version before 8, 0.4, or another program)", "no note of the version that wrote it", "may have been made by an older Pounce"].iter().any(|s| n.contains(s));
    notes.iter().filter(of).cloned().collect()
}
/// What is known of who wrote a film last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Writer {
    /// This version, as it noted.
    This,
    /// Somebody else, since this version saved it: what has an id from here on was made there.
    Since(Id),
    /// It carries no note (copied without its attributes, written anew by somebody else, of a version before).
    Unknown,
}
/// Who wrote `file` last (a film of this or a later minor version, as `text` holds it).
pub(crate) fn writer(file: &std::path::Path, text: &str) -> Writer {
    let Some(note) = pn_base::sys::noted(file, WRITTEN) else { return Writer::Unknown };
    let read = || -> Option<(u64, Id)> {
        let (sum, next) = note.split_once(' ')?;
        Some((u64::from_str_radix(sum, 16).ok()?, next.trim().parse().ok()?))
    };
    match read() {
        Some((sum, _)) if sum == pn_base::hash64(text.as_bytes(), 0) => Writer::This,
        Some((_, next)) => Writer::Since(next),
        None => Writer::Unknown,
    }
}
/// What somebody else made in a film of minor 8 that this version had saved (ids from `since` on) looks as it did there, where that may have been 0.4.x:
/// DNGs that hold a tone curve keep it taken out, photos of albums keep the frame of their album where that makes a difference. What is said of it.
pub(crate) fn made_since(p: &mut Project, since: Option<Id>) -> Vec<String> {
    let Some(since) = since.filter(|s| *s < p.next_id) else { return vec![] };
    let made = |id: Id| id >= since;
    let dngs = curved_out(p, &made);
    let photos = framed(p, &made);
    let clips = |c: &[Id]| c.iter().take(8).map(|c| format!("clip:{c}")).collect::<Vec<_>>().join(", ") + &if c.len() > 8 { format!(" and {} more", c.len() - 8) } else { String::new() };
    let mut out = vec![];
    if !dngs.is_empty() {
        out.push(format!(
            "somebody else saved this film since this version did (a version before 8, 0.4, or another program): {} DNG(s) that were made there are developed as there, with their tone curve taken out of the light above white: {}",
            dngs.len(),
            named(&dngs)
        ))
    }
    if !photos.is_empty() {
        out.push(format!(
            "somebody else saved this film since this version did (a version before 8, 0.4, or another program): {} photo(s) that were placed there keep the frame of their album for their perspective and effects, as there: {}",
            photos.len(),
            clips(&photos)
        ))
    }
    out
}
/// The mark in the header of work that is in no file which this version writes (`doc::Unkept::header`): the minor version of the files that it writes.
/// Work without it was kept by a version before 8 (0.4.x writes the same header otherwise), or by one of 8 that did not mark its work.
pub const MARK: &str = "minor";
/// Work that is in no file (`text` begins with its header; None: it is no such work), kept by a version that does not mark its work: 0.4.x, or 0.5.0, and
/// nothing in it tells which. It is taken up as this version shows it (0.5.0 showed it so), and what 0.4 showed otherwise is named: of what was made in that
/// work (an id from the first one that the film it was begun from had not given, where that film, or a state of it that is kept, is known as this version
/// wrote it), else of all of it. What is said of it.
pub(crate) fn work(p: &Project, text: &str) -> Option<Vec<String>> {
    #[derive(serde::Deserialize)]
    struct Head {
        journal: Option<serde_json::Value>,
    }
    let j = serde_json::from_str::<Head>(text).ok()?.journal.filter(serde_json::Value::is_object)?;
    if j.get(MARK).is_some() || !p.sequences.values().any(|q| q.album) && !p.media.values().any(|m| m.is_raw()) {
        return Some(vec![]);
    }
    let film = ["path", "of"].iter().find_map(|k| j[k].as_str().filter(|f| !f.is_empty())).map(std::path::PathBuf::from);
    let since = film.zip(crate::whose::Begun::read(&j).hash).and_then(|(f, h)| begun_at(&f, &p.uuid, h)).unwrap_or(0);
    // (on a copy: nothing of the work changes)
    let mut q = p.clone();
    let made = |id: Id| id >= since;
    let dngs = curved_out(&mut q, &made);
    let photos = framed(&mut q, &made);
    let clips = |c: &[Id]| c.iter().take(8).map(|c| format!("clip:{c}")).collect::<Vec<_>>().join(", ") + &if c.len() > 8 { format!(" and {} more", c.len() - 8) } else { String::new() };
    let mut out = vec![];
    if !dngs.is_empty() {
        out.push(format!(
            "this unsaved work may have been made by an older Pounce (0.4, or 0.5.0) and is shown as this version shows it: {} DNG(s) in it look otherwise in 0.4, which took their tone curve out of the light above white: {}",
            dngs.len(),
            named(&dngs)
        ))
    }
    if !photos.is_empty() {
        out.push(format!(
            "this unsaved work may have been made by an older Pounce (0.4, or 0.5.0) and is shown as this version shows it: {} photo(s) in it look otherwise in 0.4, where their perspective and effects went by the frame of their album: {}",
            photos.len(),
            clips(&photos)
        ))
    }
    Some(out)
}
/// The first id that this version had not given when it wrote what `film` held when it had the hash `hash`: of the film, or of a state of it that is kept.
fn begun_at(film: &std::path::Path, uuid: &str, hash: u64) -> Option<Id> {
    let noted = |f: &std::path::Path| -> Option<Id> {
        let note = pn_base::sys::noted(f, WRITTEN)?;
        let (sum, next) = note.split_once(' ')?;
        (u64::from_str_radix(sum, 16).ok()? == hash).then(|| next.trim().parse().ok()).flatten()
    };
    noted(film).or_else(|| {
        let kept = crate::saves::all(film, Some(uuid)).into_iter().flat_map(|d| std::fs::read_dir(d.0).into_iter().flatten().flatten());
        kept.map(|e| e.path()).filter(|f| f.extension().is_some_and(|x| x == "pounce")).find_map(|f| noted(&f))
    })
}
/// The states of a film that were given a name (`Project::snapshots`) hold what was made where somebody else saved it (ids from `since` on) as it was
/// there: restored, it looks as it did there (`made_since`). Those of them that change are written again, as this version writes a state. What is said of it.
pub(crate) fn kept_since(p: &mut Project, since: Option<Id>) -> Option<String> {
    let since = since?;
    if p.snapshots.is_empty() {
        return None;
    }
    let states = crate::named::readable(&p.snapshots);
    // (what lies behind a state that cannot be read cannot be either: they stay as they are)
    if states.len() < p.snapshots.len() {
        return None;
    }
    let mut changed = 0;
    let mut out = Vec::with_capacity(states.len());
    for (s, v) in p.snapshots.iter().zip(states) {
        let v = match state_since(&v, since) {
            Some(w) => {
                changed += 1;
                w
            }
            None => v,
        };
        out.push((crate::Snapshot { hash: crate::named::hash(&v), ..s.clone() }, v));
    }
    if changed == 0 {
        return None;
    }
    p.snapshots = crate::named::chain(out);
    Some(format!("somebody else saved this film since this version did (a version before 8, 0.4, or another program): {changed} of its snapshots hold what was made there, and are restored as it looked there"))
}
/// A state of a snapshot in which what was made since `since` looks as it did there, as this version writes a state; None: nothing in it changes.
fn state_since(v: &serde_json::Value, since: Id) -> Option<serde_json::Value> {
    let mut v = v.clone();
    v["format"] = serde_json::json!("pounce");
    let mut q = crate::serialize::project_from_str(&v.to_string(), None).ok()?;
    if made_since(&mut q, Some(since)).is_empty() {
        return None;
    }
    let mut w = crate::serialize::project_value(&q).ok()?;
    if let Some(o) = w.as_object_mut() {
        for k in ["snapshots", "handoffs", "ui"] {
            o.shift_remove(k);
        }
    }
    Some(w)
}
/// A film without the note was copied without its attributes (zip, some services, git), or written anew by somebody else: a version before 8 (0.4.x
/// writes a new file without it: Save As, Duplicate), or another program. Its content does not tell which (0.4.x writes a film of 0.5 that it read with
/// its fields where 0.5 has them), so what was made where it was written last cannot be told from what this version made: it is shown as this version shows
/// it, and the DNGs and photos that 0.4 showed otherwise are named. Of a film of a version before 8 they are brought up (`bring_up`), and none are left; work
/// that is in no file (a journal) is this version's. What is said of it.
pub(crate) fn unmarked(p: &Project, text: &str) -> Vec<String> {
    if p.sealed.is_some() || !p.sequences.values().any(|q| q.album) && !p.media.values().any(|m| m.is_raw()) {
        return vec![];
    }
    let mut q = p.clone();
    let dngs = curved_out(&mut q, &|_| true);
    let photos = framed(&mut q, &|_| true);
    #[derive(serde::Deserialize)]
    struct Head {
        journal: Option<serde::de::IgnoredAny>,
    }
    if dngs.is_empty() && photos.is_empty() || serde_json::from_str::<Head>(text).is_ok_and(|h| h.journal.is_some()) {
        return vec![];
    }
    let clips = |c: &[Id]| c.iter().take(8).map(|c| format!("clip:{c}")).collect::<Vec<_>>().join(", ") + &if c.len() > 8 { format!(" and {} more", c.len() - 8) } else { String::new() };
    let mut out = vec![];
    if !dngs.is_empty() {
        out.push(format!(
            "this film has no note of the version that wrote it (a copy without its attributes, or written anew by a version before 8, 0.4, with Save As or Duplicate, or by another program), and what was made where it was written cannot be told from what this version made; {} DNG(s) that hold a tone curve are developed as this version develops them, those of them that were made in 0.4 had the curve taken out of the light above white there: {}",
            dngs.len(),
            named(&dngs)
        ))
    }
    if !photos.is_empty() {
        out.push(format!(
            "this film has no note of the version that wrote it (a copy without its attributes, or written anew by a version before 8, 0.4, with Save As or Duplicate, or by another program), and what was made where it was written cannot be told from what this version made; {} photo(s) of albums size their perspective and effects by the photo, as this version does, those of them that were placed in 0.4 went by the frame of their album there: {}",
            photos.len(),
            clips(&photos)
        ))
    }
    out
}
/// The first of them, and how many more there are.
fn named(media: &[Id]) -> String {
    let more = if media.len() > 8 { format!(" and {} more", media.len() - 8) } else { String::new() };
    media[..media.len().min(8)].iter().map(|m| format!("media:{m}")).collect::<Vec<_>>().join(", ") + &more
}
/// Called with the minor version the file was written by. What is said of it.
pub(crate) fn bring_up(p: &mut Project, minor: u32) -> Vec<String> {
    let numbers = crate::older_numbers::bring_up(p, minor);
    looks(p, minor);
    fringes(p, minor);
    by_frame(p, minor);
    curves(p, minor);
    let photos = photos(p);
    let queue = if minor < OWN_RANGE { crate::queue::opened(p) } else { None };
    let out = crate::edit::photos_rejected(p);
    let out = (out > 0).then(|| format!("{out} photo(s) that were rejected in the pool are rejected in their albums as well"));
    numbers.into_iter().chain(queue).chain(photos).chain(out).chain(grey(p, minor)).chain(fields(p, minor)).chain(parts_of_people(p, minor)).collect()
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
