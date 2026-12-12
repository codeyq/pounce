//! Story: cuts, workflows and judgements that are made by rule, explained, and applied as ordinary edits. The rules are in `pn_story`; here is
//! what they are asked about (media, music, timelines) and what becomes of their answers.
use super::*;
use pn_audio::Assets;
use pn_model::edit as ed;
use pn_story::facts::{Facts, Shelf};
use pn_story::montage::Source;
use pn_story::music::Music;
use pn_vision::frames::Ctl;
use std::sync::Arc;

mod apply;
mod assemble;
pub(crate) mod bins;
mod cover;
pub(crate) mod glyphs;
mod eval;
pub(crate) mod preview;
mod qc;
pub(crate) mod qc_pace;
pub(crate) mod qc_flash;
mod qc_scan;
mod qc_sound;
mod qc_verify;
mod recipe;
pub(crate) mod reel;
mod search;
pub(crate) mod summary;
pub mod reviews;
pub(crate) mod seen;
mod script_film;
mod shorts;
mod variant;

pub use seen::{Run, runs};
pub(crate) use variant::sentences;
/// Workflows that come with Pounce.
pub fn bundled_recipes() -> &'static [pn_story::recipe::Recipe] {
    recipe::builtin()
}
/// Recipes that a call would run and that nobody has reviewed on this Mac: the person is asked about each by its name (the window), and nobody else.
pub fn unread_recipes(app: &App, tool: &str, args: &Value) -> Vec<reviews::Unread> {
    recipe::unread(app, tool, args)
}
/// Workflows of the person's library and of a project that are sound and were reviewed on this Mac as they are; a project's before the library's of the same id.
/// What a recipe does, a step in a line, and its mark: read once, so that the two are of one text.
pub(crate) fn recipe_shown(app: &App, id: &str) -> Option<(String, String)> {
    recipe::shown(&app.project(), id)
}
/// Runs and reviews of workflows of an agent that is gone.
pub(crate) fn recipes_forgotten(its: &dyn Fn(&str) -> bool) -> Result<()> {
    recipe::forgotten(its)
}
/// The mark of the workflow of this name, as it is now.
pub(crate) fn recipe_hash(app: &App, id: &str) -> Option<String> {
    recipe::mark(&app.project(), id)
}
/// The library has a workflow of the person under this name, or under that of the one in a file.
pub(crate) fn recipe_of_the_person(id: &str, file: Option<&str>) -> bool {
    recipe::of_the_person(id, file)
}
pub fn own_recipes(p: &Project) -> Vec<pn_story::recipe::Recipe> {
    recipe::own(p)
}
pub(super) fn tools() -> Vec<ToolDef> {
    let mut v = vec![];
    v.extend(assemble::tools());
    v.extend(recipe::tools());
    v.extend(qc::tools());
    v.extend(variant::tools());
    v.extend(cover::tools());
    v.extend(search::tools());
    v.extend(super::vision::privacy::tools());
    v.push(
        D { name: "collab", title: "Work together", zh: "协同", core: false, ro: false, destr: false, idem: true, ops: &["list", "changes", "follow", "lease", "release", "share", "unshare", "lock", "unlock", "refresh", "say", "join", "leave", "cloud"],
            desc: "Several agents and people in one project. op=list reservations and who is here ; changes(since: the revision you read last) what others changed, by whom ; follow(after: the number of the last one you know, kinds?: edits, selection, playhead, jobs, wait? seconds until there is one) what happened, in order, each with who did it; none is left out and none comes twice ; lease(objects, seconds=120, note) reserves clips, tracks, a timeline or a stretch of it (\"timeline:3@10-25\" in seconds) or media: edits of other agents to them are refused with your note; your own edits renew it; a person is never refused and you are told ; release(lease?). To edit beside others without reserving: batch(expect_rev, rebase=true). What one editor did is taken back with history(op=undo, actor). On several computers: share(name?) lets others open the file of this project (on storage that all of them see) at the same time; whoever opens it has it open with the others, unshare ends it (nobody else has it open) ; join(name?) shares it and goes along with the others: what they save comes in by itself, what you make goes to them, and your undo takes back your own steps from under theirs; leave saves, unlocks and ends that ; cloud: a film in a folder that a service keeps in step (iCloud Drive, Dropbox and the like): what of it is here, in the cloud, on its way or only on this Mac, copies that came of two computers writing at once, and the steps, each with what it needs, its bytes and what happens without a network; cloud(step=bring, bytes: as told) fetches what lies in the cloud, cloud(step=join, copy?, prefer?, resolve?) makes such copies one film with this one ; lock(objects: bin:2, timeline:3, clip:12, media:7) keeps others from changing them, unlock(objects?) ; list tells who has it open and where they work (say(note)), and what is locked by whom ; refresh(prefer? mine|theirs, resolve? {key: mine|theirs}) brings in what others have saved, as a step that undo does not go behind; what both changed is told and nothing is done until it is decided; what loses is kept as a state of the film (kept); what another than you has made here and not saved is given up with their word only (discard=true says that they have given it). A lock keeps others from changing a thing from then on and decides nothing that was made before. project(op=save) does the same before it writes.",
            schema: || obj(json!({"objects": strs("clip:12, track:V1, timeline:3, timeline:3@10-25 (seconds), media:7, project:"), "seconds": num("How long, default 120; every edit of yours renews it."), "note": st("What you are doing; others see it."), "lease": int("Number of a lease (default: all of yours)."), "since": int("Revision."), "mine": boolean("changes: your own as well; follow: also your own (default true)."), "after": int("follow: number of the last one you know (default 0: all that are kept)."), "kinds": strs("follow: edits, selection, playhead, jobs (default: all)."), "wait": num("follow: seconds to wait for the next one, at most 25."), "name": st("share, join: what you call yourself."),  "step": en(&["bring", "join"], "cloud: what is done (without it: told)."), "bytes": int("cloud: what it costs, as it was told."), "copy": st("cloud: one copy (default: all)."), "prefer": en(&["mine", "theirs"], "refresh: which holds where both changed a thing."), "resolve": free("refresh: {conflict: \"mine\" or \"theirs\"}."), "discard": boolean("refresh: the person has said that what they have made and not saved may be given up.")})), run: crate::together::run }.into(),
    );
    v
}
/// The running command is part of a batch or a preview: what it makes is not there yet for the player.
pub(super) fn in_draft() -> bool {
    crate::BATCH.with(|b| b.borrow().is_some())
}
pub(super) fn r3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}
/// Progress of one of `n` equal parts between `a` and `b` of a command.
pub(super) fn part<'a>(c: &'a Ctx<'a>, what: String, a: f64, b: f64, i: usize, n: usize) -> impl Fn(f64) + 'a {
    move |x| (c.progress)(a + (b - a) * (i as f64 + x.clamp(0.0, 1.0)) / n.max(1) as f64, &what)
}
/// Moving pictures that may be used without being named: not in the Trash, not in bins that are off.
pub(super) fn all_footage(p: &Project) -> Vec<Id> {
    let quiet = p.quiet_bins();
    p.media.values().filter(|m| m.info.has_video() && !m.info.is_still() && !quiet.contains(&m.bin)).map(|m| m.id).collect()
}
/// Photos that may be used without being named: not rejected, not in the Trash, not in bins that are off.
pub(super) fn all_photos(p: &Project) -> Vec<Id> {
    let quiet = p.quiet_bins();
    p.media.values().filter(|m| m.info.has_video() && m.info.is_still() && m.rating >= 0 && !m.offline && !quiet.contains(&m.bin)).map(|m| m.id).collect()
}
/// When something was recorded, as a number that sorts: the camera's date, else the file's.
pub(super) fn recorded(m: &MediaItem) -> f64 {
    let d = m.info.meta.get("date").map(String::as_str).unwrap_or("");
    let n: Vec<i64> = d.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).take(6).filter_map(|s| s.parse().ok()).collect();
    match n[..] {
        [y, mo, dd, ref t @ ..] if y > 1970 => {
            let t = |i: usize| t.get(i).copied().unwrap_or(0);
            (((y * 372 + mo * 31 + dd) * 24 + t(0)) * 3600 + t(1) * 60 + t(2)) as f64
        }
        _ => ((1970 * 372) as f64 * 86400.0) + m.info.mtime_ns as f64 / 1e9,
    }
}
/// Facts of media, measured where they are not known yet; what cannot be looked at is named. `photos`: of photos too.
pub(super) fn footage(app: &App, c: &Ctx, ids: &[Id], photos: bool, a: f64, b: f64) -> Result<(Vec<Source>, Vec<String>)> {
    let p = app.project();
    let shelf = Shelf::default();
    let (mut out, mut skipped) = (vec![], vec![]);
    // (photos are many and each is quickly looked at: several at once)
    let new: Vec<&Arc<MediaItem>> = ids.iter().filter_map(|i| p.media.get(i)).filter(|m| photos && m.info.is_still() && m.info.has_video() && !m.offline && shelf.known(m).is_none()).collect();
    if new.len() > 1 {
        let look = |i: usize| drop(shelf.get(new[i], &Ctl { progress: &|_| {}, cancelled: &|| false }));
        super::photo::all_of(c, new.len(), "looking at photos", &|i| { look(i); Ok(()) })?;
    }
    for (i, id) in ids.iter().enumerate() {
        ensure!(!(c.cancelled)(), "cancelled");
        let m = p.media.get(id).with_context(|| format!("no media:{id}"))?;
        if !m.info.has_video() || m.info.is_still() && !photos {
            skipped.push(format!("{} {}: no moving picture", mid(*id), m.name));
            continue;
        }
        let go = part(c, format!("looking at {}", m.name), a, b, i, ids.len());
        match shelf.get(m, &Ctl { progress: &go, cancelled: &|| (c.cancelled)() }) {
            Ok(f) => out.push(source(m, f)),
            Err(e) if (c.cancelled)() => return Err(e),
            Err(e) => skipped.push(format!("{} {}: {e:#}", mid(*id), m.name)),
        }
    }
    Ok((out, skipped))
}
pub(super) fn source(m: &MediaItem, facts: Facts) -> Source {
    Source { media: m.id, name: m.name.clone(), when: recorded(m), facts }
}
/// Facts that are known already, without measuring.
pub(super) fn known(p: &Project, id: Id) -> Option<Facts> {
    Shelf::default().known(p.media.get(&id)?)
}
/// Sound of a media item as one channel at 48 kHz.
pub(super) fn mono(app: &App, m: &Arc<MediaItem>) -> Result<Vec<f32>> {
    ensure!(!m.offline, "'{}' is offline; relink it with media_relink", m.name);
    ensure!(m.info.has_audio(), "'{}' has no sound", m.name);
    let a = app.engine.sound.assets.get(m, 0, 48000).with_context(|| format!("the sound of '{}' cannot be read", m.name))?;
    let n = a.frames().max(0) as usize;
    ensure!(n < 48000 * 3600 * 6, "'{}' is longer than six hours", m.name);
    pn_audio::analysis::read_mono(&*a, 0, n)
}
/// Beats and sections of a piece of music, measured once per file and session.
pub(super) fn music(app: &App, m: &Arc<MediaItem>) -> Result<Arc<Music>> {
    static KNOWN: Mutex<Vec<(u64, Arc<Music>)>> = Mutex::new(vec![]);
    let k = hash64(m.path.as_bytes(), m.info.stamp());
    if let Some(x) = KNOWN.lock().iter().find(|x| x.0 == k) {
        return Ok(x.1.clone());
    }
    let x = mono(app, m)?;
    let r = Arc::new(pn_story::music::analyze(&x, 48000).with_context(|| format!("no pulse was found in '{}': without music=, cuts follow an even pulse", m.name))?);
    let mut l = KNOWN.lock();
    l.push((k, r.clone()));
    if l.len() > 32 {
        l.remove(0);
    }
    Ok(r)
}
/// A media id as an argument, with words when it is something else.
pub(super) fn media_arg<'p>(p: &'p Project, a: &Args, k: &str) -> Result<Option<&'p Arc<MediaItem>>> {
    if a.get(k).is_none() {
        return Ok(None);
    }
    let id = a.ids(k, "media")?;
    crate::there::media(p, &id)?;
    ensure!(id.len() == 1, "'{k}' must name one media item");
    Ok(Some(p.media.get(&id[0]).with_context(|| format!("no media:{}. media_get lists them", id[0]))?))
}
/// Media by `ids`, or everything that may be used.
pub(super) fn media_ids(p: &Project, a: &Args) -> Result<Vec<Id>> {
    let ids = a.ids("ids", "media")?;
    for i in &ids {
        ensure!(p.media.contains_key(i), "no media:{i}. media_get lists them");
    }
    Ok(if ids.is_empty() { all_footage(p) } else { ids })
}
