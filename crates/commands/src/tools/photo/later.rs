//! What an agent takes in is there at once; that camera RAW begins as its camera showed it follows behind the answer, as a line of the background work. What shows or writes such a
//! photo waits for it, and only for it.
use super::*;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering::*};
use std::sync::{Arc, Condvar, Mutex};

#[derive(Default)]
struct Left {
    /// Clips and their media.
    photos: HashMap<Id, Id>,
    /// Those that somebody waits for.
    wanted: HashSet<Id>,
}
struct Open {
    app: u64,
    left: Mutex<Left>,
    came: Condvar,
}
static OPEN: Mutex<Vec<Arc<Open>>> = Mutex::new(vec![]);
static COUNT: AtomicUsize = AtomicUsize::new(0);
thread_local! {
    static INSIDE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
fn open(app: &App) -> Vec<Arc<Open>> {
    if COUNT.load(Acquire) == 0 {
        return vec![];
    }
    lock(&OPEN).iter().filter(|o| o.app == app.session).cloned().collect()
}
/// Nobody waits for what nobody does any more.
struct Over(Arc<Open>);
impl Over {
    /// These are being made.
    fn of(app: &App, photos: HashMap<Id, Id>) -> Over {
        let o = Arc::new(Open { app: app.session, left: Mutex::new(Left { photos, wanted: HashSet::new() }), came: Condvar::new() });
        lock(&OPEN).push(o.clone());
        COUNT.fetch_add(1, AcqRel);
        Over(o)
    }
}
impl Drop for Over {
    fn drop(&mut self) {
        lock(&OPEN).retain(|o| !Arc::ptr_eq(o, &self.0));
        COUNT.fetch_sub(1, AcqRel);
        lock(&self.0.left).photos.clear();
        self.0.came.notify_all()
    }
}
/// These photos of an album begin as their camera showed them, behind what is going on. False: there is nobody who could do it.
pub(super) fn begin(app: &App, actor: &str, album: Id, photos: HashMap<Id, Id>) -> bool {
    let Some(me) = app.me.get().and_then(std::sync::Weak::upgrade) else { return false };
    let (here, actor) = (app.here(), actor.to_string());
    let mut ids: Vec<Id> = photos.keys().copied().collect();
    ids.sort_unstable();
    let ids: Vec<String> = ids.into_iter().map(cid).collect();
    let over = Over::of(app, photos);
    sys::spawn("pounce.photo.begin", sys::Qos::UserInitiated, move || {
        let _over = over;
        INSIDE.set(true);
        let c = Ctx { actor: &actor, ..Ctx::none() };
        if let Err(e) = me.for_project(&here, || me.call(&c, "photo", json!({"op": "auto", "album": format!("timeline:{album}"), "ids": ids}))) {
            logw!("photo", "{e:#}")
        }
    });
    true
}
/// Camera RAW that goes into a film and was never in an album begins there as it does in one: as its camera showed it. Inside of a batch, where nothing is done behind it.
pub(in crate::tools) fn for_film(app: &App, c: &Ctx, photos: &std::collections::BTreeSet<Id>) -> Result<()> {
    let p = app.project();
    let in_album: HashSet<Id> = albums(&p).flat_map(|s| s.video.iter().flat_map(|t| &t.clips)).map(|c| c.media).collect();
    let raw = |i: &&Id| !in_album.contains(i) && p.media.get(i).is_some_and(|m| m.is_raw_photo() && !m.offline && m.photo.is_none());
    let ids: Vec<String> = photos.iter().filter(raw).map(|i| mid(*i)).collect();
    if ids.is_empty() {
        return Ok(());
    }
    // (what leaves its last album is kept as it was developed, and comes so into a film)
    let o = app.call(c, "photo", json!({"op": "album", "name": "Photos", "ids": ids, "apart": true}))?.json;
    app.call(c, "timeline", json!({"op": "delete", "timeline": o["album"]}))?;
    Ok(())
}
/// Camera RAW that came into a film (`came`: film, clip, media) begins as its camera showed it, behind what is going on; in the step that brought it, if nothing else was done
/// meanwhile.
pub(crate) fn in_films(app: &App, came: &[(Id, Id, Id)]) {
    let Some(me) = app.me.get().and_then(std::sync::Weak::upgrade) else { return };
    let p = app.engine.doc.snapshot();
    let bare = |x: &&(Id, Id, Id)| p.seq(x.0).and_then(|q| q.clip(x.1)).is_some_and(|c| c.media == x.2 && c.grade.is_none()) && p.media.get(&x.2).is_some_and(|m| !m.offline && m.photo.is_none());
    let photos: HashMap<Id, Id> = came.iter().filter(bare).map(|x| (x.1, x.2)).collect();
    if photos.is_empty() {
        return;
    }
    let (here, actor, step) = (app.here(), pn_model::actor(), app.engine.doc.history().last().map(|h| h.serial));
    let (clips, media): (Vec<Id>, std::collections::BTreeSet<Id>) = (photos.keys().copied().collect(), photos.values().copied().collect());
    let over = Over::of(app, photos);
    sys::spawn("pounce.photo.film", sys::Qos::UserInitiated, move || {
        let _over = over;
        INSIDE.set(true);
        let c = Ctx { actor: &actor, ..Ctx::none() };
        let done = me.for_project(&here, || -> Result<()> {
            let base = me.engine.doc.snapshot();
            let (_, draft) = me.on_draft(&base, || for_film(&me, &c, &media))?;
            let edits: Vec<(Id, ClipRef)> = media.iter().filter_map(|m| Some((*m, draft.media.get(m)?.photo.clone()?))).collect();
            if edits.is_empty() {
                return Ok(());
            }
            let a = Args::new(json!({}))?;
            pn_model::acting_as(&actor, || me.drafts.behind(|| me.mutate_key(&a, "As the camera showed it", &format!("{PASS}film"), |p| ed::photos_developed(p, &edits))))?;
            if let Some(s) = step {
                me.engine.doc.fold_into(s);
            }
            me.engine.playback.invalidate();
            self::came(&me, &clips);
            Ok(())
        });
        if let Err(e) = done {
            logw!("photo", "{e:#}")
        }
    });
}
/// It is done behind a command.
pub(super) fn inside() -> bool {
    INSIDE.get()
}
/// These are as they begin.
pub(super) fn came(app: &App, clips: &[Id]) {
    for o in open(app) {
        lock(&o.left).photos.retain(|c, _| !clips.contains(c));
        o.came.notify_all()
    }
}
/// Somebody waits for one of these.
pub(super) fn wanted(app: &App, clips: impl IntoIterator<Item = Id>) -> bool {
    let all = open(app);
    !all.is_empty() && clips.into_iter().any(|c| all.iter().any(|o| lock(&o.left).wanted.contains(&c)))
}
/// What shows photos, judges or copies how they look, or writes them, and the project with them; also behind what runs other commands (most of these are not listed to agents, who
/// call them through `command_run`).
fn looks(tool: &str, a: &Value) -> bool {
    let op = a["op"].as_str().unwrap_or("");
    match tool {
        "command_run" => a["id"].as_str().is_some_and(|t| t != tool && looks(t, &a["args"])),
        "batch" => a["ops"].as_array().is_some_and(|l| l.iter().any(|o| o["tool"].as_str().is_some_and(|t| t != tool && looks(t, &o["args"])))),
        "photo" if op == "edit" => ["white_balance", "upright"].iter().any(|k| a["values"].get(k).is_some()),
        "photo" => matches!(op, "export" | "export_look" | "print" | "collage" | "tiles" | "gallery" | "document" | "cutout" | "proof" | "merge" | "tone" | "auto" | "point" | "mask" | "paste" | "duplicate" | "sidecar_write" | "denoise" | "enlarge"),
        "grade" => matches!(op, "auto" | "match"),
        "project" => op.starts_with("save") || op == "close",
        "frame_get" | "frame_save" | "frame_sheet" | "still" | "still_export" | "render" | "scope_read" | "review" | "match_frame" | "project_package" => true,
        _ => false,
    }
}
/// Before a command that shows or writes photos: until those that it names are as they begin, or all of them where it names none. True: it had to wait.
pub(crate) fn wait(app: &App, c: &Ctx, tool: &str, a: &Args) -> bool {
    let all = open(app);
    if all.is_empty() || inside() || !looks(tool, a.raw()) {
        return false;
    }
    let of = |kind: &str| -> HashSet<Id> { crate::activity::addresses(a.raw()).iter().filter_map(|s| s.strip_prefix(kind)?.parse().ok()).collect() };
    let (clips, media) = (of("clip:"), of("media:"));
    let meant = |x: (&Id, &Id)| clips.is_empty() && media.is_empty() || clips.contains(x.0) || media.contains(x.1);
    let mut waited = false;
    for o in all {
        let mut g = lock(&o.left);
        let mine: Vec<Id> = g.photos.iter().filter(|x| meant(*x)).map(|x| *x.0).collect();
        g.wanted.extend(&mine);
        while mine.iter().any(|c| g.photos.contains_key(c)) && !(c.cancelled)() {
            waited = true;
            g = o.came.wait_timeout(g, std::time::Duration::from_millis(200)).unwrap_or_else(|e| e.into_inner()).0
        }
        g.wanted.retain(|c| !mine.contains(c))
    }
    waited
}
