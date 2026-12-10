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
/// These photos of an album begin as their camera showed them, behind what is going on. False: there is nobody who could do it.
pub(super) fn begin(app: &App, actor: &str, album: Id, photos: HashMap<Id, Id>) -> bool {
    let Some(me) = app.me.get().and_then(std::sync::Weak::upgrade) else { return false };
    let (here, actor) = (app.here(), actor.to_string());
    let mut ids: Vec<Id> = photos.keys().copied().collect();
    ids.sort_unstable();
    let ids: Vec<String> = ids.into_iter().map(cid).collect();
    let o = Arc::new(Open { app: app.session, left: Mutex::new(Left { photos, wanted: HashSet::new() }), came: Condvar::new() });
    lock(&OPEN).push(o.clone());
    COUNT.fetch_add(1, AcqRel);
    /// Nobody waits for what nobody does any more.
    struct Over(Arc<Open>);
    impl Drop for Over {
        fn drop(&mut self) {
            lock(&OPEN).retain(|o| !Arc::ptr_eq(o, &self.0));
            COUNT.fetch_sub(1, AcqRel);
            lock(&self.0.left).photos.clear();
            self.0.came.notify_all()
        }
    }
    let over = Over(o);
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
        "photo" => matches!(op, "export" | "print" | "proof" | "merge" | "tone" | "auto" | "point" | "mask" | "paste" | "duplicate" | "sidecar_write" | "denoise" | "enlarge"),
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
