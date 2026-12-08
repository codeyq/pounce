//! photo-tether as a command (`capture op=tether`): a camera on a cable is used from here. What it takes is written into a folder and comes from there into an album (`photo op=follow`), under
//! the names and with the settings that were asked for.
use super::*;
use crate::doors::Door;
use crate::permit::{self, Thing};
use parking_lot::Mutex;
use pn_engine::tether::{Focus, SETTINGS, To};
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// What a camera was connected for: the film, the folder, the album of it, and since when.
#[derive(Clone)]
struct For {
    uuid: String,
    film: String,
    folder: PathBuf,
    album: Id,
    /// What the album is called that is made when the first picture comes.
    name: String,
    preset: Option<Value>,
    since: std::time::SystemTime,
}
static FOR: Mutex<BTreeMap<u64, For>> = Mutex::new(BTreeMap::new());
/// Where the pictures of the camera go.
#[derive(Clone, Debug, PartialEq)]
pub enum Goes {
    /// No camera is connected, or they come into their album.
    Well,
    /// Another film is open than the one of this name: they lie in the folder, and come into no album.
    Nowhere(String),
    /// That film is open again: those that came meanwhile can be taken in (`capture op=tether`, by the person).
    Back,
}
pub fn goes(app: &App) -> Goes {
    let (Some(s), Some(f)) = (app.engine.tether.status(), FOR.lock().get(&app.session).cloned()) else { return Goes::Well };
    if s.folder != f.folder {
        return Goes::Well;
    }
    if let Some(x) = super::photo_follow::now(app).into_iter().find(|x| x.0 == f.folder) {
        noted(app, Some(x.1));
        return Goes::Well;
    }
    if app.project().uuid == f.uuid { Goes::Back } else { Goes::Nowhere(f.film) }
}
/// The film that the camera was connected for is open again: its folder is followed as before, and what came meanwhile comes into the album.
fn back(app: &App, c: &Ctx) -> Result<()> {
    let Some(f) = FOR.lock().get(&app.session).cloned() else { return Ok(()) };
    let mut a = json!({"op": "follow", "folder": f.folder});
    let p = app.project();
    // (the album that it was connected for, else the one that has pictures of this folder; else one is made)
    let of_folder = |s: &Sequence| s.video.iter().flat_map(|t| &t.clips).any(|c| p.media.get(&c.media).is_some_and(|m| std::path::Path::new(&m.path).parent() == Some(&*f.folder)));
    let album = p.seq(f.album).filter(|s| s.album).or_else(|| p.sequences.values().find(|s| s.album && of_folder(s))).map(|s| format!("timeline:{}", s.id));
    match &album {
        Some(x) => a["album"] = json!(x),
        None => a["new_album"] = json!(f.name),
    }
    if let Some(v) = &f.preset {
        a["values"] = v.clone()
    }
    app.call(c, "photo", a)?;
    let p = app.project();
    let known: HashSet<&str> = p.media.values().map(|m| m.path.as_str()).collect();
    let new = |x: &PathBuf| x.is_file() && !file_name(&x.to_string_lossy()).starts_with('.') && !known.contains(&*x.to_string_lossy()) && x.metadata().and_then(|m| m.modified()).is_ok_and(|t| t >= f.since);
    let mut came: Vec<PathBuf> = std::fs::read_dir(&f.folder).into_iter().flatten().flatten().map(|e| e.path()).filter(new).collect();
    came.sort();
    if !came.is_empty() {
        let ids = app.call(c, "media_import", json!({"paths": came}))?.json["imported"].as_array().into_iter().flatten().map(|m| m["id"].clone()).collect::<Vec<_>>();
        if !ids.is_empty() {
            let mut a = json!({"op": "album", "ids": ids});
            let made = album.is_none();
            match album {
                Some(x) => a["album"] = json!(x),
                None => a["name"] = json!(f.name),
            }
            let o = app.call(c, "photo", a)?.json;
            // (what comes from now on goes into the one that was made)
            if made && o["album"].is_string() {
                app.call(c, "photo", json!({"op": "follow", "folder": f.folder, "album": o["album"]}))?;
            }
        }
    }
    Ok(())
}
/// The album of the camera is made when its first picture comes.
fn noted(app: &App, album: Option<Id>) {
    if let (Some(x), Some(a)) = (FOR.lock().get_mut(&app.session), album.filter(|a| *a != 0)) {
        x.album = a
    }
}
fn state(app: &App) -> Value {
    let t = &app.engine.tether;
    let mut o = match t.status() {
        Some(s) => {
            let mut o = serde_json::to_value(&s).unwrap_or_default();
            let album = super::photo_follow::now(app).into_iter().find(|f| f.0 == s.folder).map(|f| f.1);
            noted(app, album);
            if let Some(q) = album.and_then(|a| app.project().seq(a).cloned()) {
                (o["album"], o["album_name"]) = (json!(format!("timeline:{}", q.id)), json!(q.name))
            }
            o["on"] = json!(true);
            o
        }
        None => json!({"on": false}),
    };
    let e = t.error();
    if !e.is_empty() {
        o["error"] = json!(e)
    } else if let Goes::Nowhere(film) = goes(app) {
        o["error"] = json!(format!("another film is open than '{film}', which the camera was connected for: what it takes lies in {} and comes into no album until that film is open again", o["folder"].as_str().unwrap_or("")))
    }
    o
}
/// What the camera took last is in its album, or it has been waited for long enough.
fn taken_in(app: &App, folder: &std::path::Path) {
    let end = Instant::now() + Duration::from_secs(8);
    while Instant::now() < end {
        let p = app.project();
        let known: std::collections::HashSet<&str> = p.media.values().map(|m| m.path.as_str()).collect();
        let all = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path()).filter(|f| f.is_file() && !file_name(&f.to_string_lossy()).starts_with('.'));
        if app.engine.watched.waiting(folder).is_empty() && all.into_iter().all(|f| known.contains(&*f.to_string_lossy())) {
            // (what is in the project is in its album when that look at the folder is through)
            app.engine.watched.settled(end.saturating_duration_since(Instant::now()).max(Duration::from_secs(1)));
            return;
        }
        std::thread::sleep(Duration::from_millis(100))
    }
}
pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Value> {
    let t = &app.engine.tether;
    let person = crate::doors::person(app, c);
    Ok(match a.str("action").unwrap_or("state") {
        "state" => {
            if person && goes(app) == Goes::Back {
                back(app, c)?
            }
            state(app)
        }
        "start" => {
            app.through(Door::Capture)?;
            ensure!(person, "only the person at this Mac connects a camera, in the window; an agent cannot, nor ask for it. Nothing was opened");
            ensure!(t.status().is_none(), "a camera is connected already: capture op=tether action=stop ends it");
            let name = a.str("name").unwrap_or("").trim().to_string();
            pn_engine::ingest_presets::check("name", &name)?;
            if a.get("album").is_some() {
                super::photo_named(&app.project(), a)?;
            }
            let folder = a.str("folder").map_or_else(|| super::record::sound_dir(app, "Tethered"), abs_path);
            pn_base::ground::folder(&folder)?;
            permit::device(app, c, Thing::Camera, t.stands_in())?;
            t.start(t.link(a.str("source").map(str::trim).filter(|s| !s.is_empty()))?, To { folder: folder.clone(), name })?;
            let since = std::time::SystemTime::now();
            let mut f = json!({"op": "follow", "folder": folder});
            for (k, to) in [("album", "album"), ("new_album", "new_album"), ("preset", "values")] {
                if let Some(v) = a.get(k) {
                    f[to] = v.clone()
                }
            }
            if let Err(e) = app.call(c, "photo", f) {
                t.end();
                return Err(e);
            }
            let p = app.project();
            let name = if p.path.is_empty() { p.name.clone() } else { file_stem(&p.path).to_string() };
            FOR.lock().insert(app.session, For { uuid: p.uuid.clone(), film: name, album: 0, name: a.str("new_album").map_or_else(|| file_name(&folder.to_string_lossy()).to_string(), str::to_string), folder, preset: a.get("preset").cloned(), since });
            state(app)
        }
        "stop" => {
            let s = t.status();
            ensure!(s.is_some() || !t.error().is_empty(), "no camera is connected");
            crate::doors::ends_recording(app, c, "")?;
            t.end();
            if let Some(s) = s.filter(|s| super::photo_follow::now(app).iter().any(|f| f.0 == s.folder)) {
                taken_in(app, &s.folder);
                app.call(c, "photo", json!({"op": "follow", "folder": s.folder, "stop": true}))?;
            }
            state(app)
        }
        x @ ("set" | "focus" | "live" | "shoot") => {
            ensure!(t.status().is_some(), "no camera is connected: the person at this Mac connects one (capture op=tether action=start)");
            match x {
                "set" => {
                    let id = a.need("setting")?;
                    ensure!(SETTINGS.contains(&id), "setting: {}", SETTINGS.join(", "));
                    t.set(id, a.need("value")?)?
                }
                "focus" => {
                    let n = a.i64("steps").unwrap_or(0);
                    ensure!((-100..=100).contains(&n), "steps: -100 (near) to 100 (far)");
                    if n == 0 {
                        ensure!(t.focus(Focus::Auto)?, "the camera found nothing to focus on")
                    } else {
                        t.focus(Focus::Step(n as i32))?;
                    }
                }
                // (what a camera sees and takes is the person's to show)
                "live" => {
                    let on = a.bool("on").unwrap_or(true);
                    ensure!(person || !on, "only the person at this Mac shows what a camera sees, in the window. Nothing was shown");
                    t.live(on)?
                }
                _ => {
                    ensure!(person, "only the person at this Mac takes a picture, in the window; an agent cannot, nor ask for it. None was taken");
                    t.shoot()?
                }
            }
            state(app)
        }
        x => bail!("action: start, set, focus, live, shoot, stop or state, not {x}"),
    })
}
