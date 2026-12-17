//! Photos that are written into a folder while one photographs, as the program of a camera does: each comes into an album as soon as it is whole. One that is like the photo before it
//! is of the same group and shares its edit; another one gets the settings of that photo. Camera RAW takes the place of the picture that its camera sent first.
use super::*;
use parking_lot::Mutex;
use std::path::{Path, PathBuf};

#[derive(Clone)]
struct Follows {
    app: u64,
    /// The project that it is for.
    opened: u64,
    folder: PathBuf,
    album: Id,
    /// Of the album, where there is none yet.
    name: String,
    /// They stay as they come.
    plain: bool,
    /// Values of `edit` that each gets, in place of the settings of the photo before it.
    preset: Option<Value>,
    actor: String,
}
static ALL: Mutex<Vec<Follows>> = Mutex::new(vec![]);
fn of(app: &App, folder: &Path) -> Option<Follows> {
    let opened = pn_engine::watched::of_project(&app.engine, folder)?;
    ALL.lock().iter().find(|f| f.app == app.session && f.folder == folder && f.opened == opened).cloned()
}
/// What was followed for a project that was closed is not any more.
fn let_go(app: &App) {
    pn_engine::watched::closed(&app.engine);
    ALL.lock().retain(|f| f.app != app.session || app.engine.doc.is_open(f.opened))
}
/// What of a picture that its camera sent first is the work of whoever looked at it, and goes to its RAW: not how it was developed, which the RAW begins anew.
const OF_THE_PERSON: [&str; 4] = ["frame", "repair", "masks", "effects"];
/// Where a person says something of a picture: of its recording (Library, `photo op=tag`, `media_set`), or of its photo in the album (`D`, the timeline).
enum Of {
    Media(fn(&MediaItem, &mut MediaItem)),
    Clip(fn(&Clip, &mut Clip)),
}
/// Everything that a person says of a picture, by its name: the RAW that takes the place of the picture that its camera sent first says it too, where it
/// says nothing of its own. (What was done to the picture is `OF_THE_PERSON`.)
const SAID: [(&str, Of); 11] = [
    ("rating", Of::Media(|a, b| if b.rating == 0 { b.rating = a.rating })),
    ("label", Of::Media(|a, b| if b.label == Default::default() { b.label = a.label })),
    ("flags", Of::Media(|a, b| if b.flags.is_empty() { b.flags = a.flags.clone() })),
    ("keywords", Of::Media(|a, b| if b.keywords.is_empty() { b.keywords = a.keywords.clone() })),
    ("notes", Of::Media(|a, b| if b.notes.is_empty() { b.notes = a.notes.clone() })),
    // title, artist, copyright, scene, shot, take, camera and fields of one's own
    ("fields", Of::Media(|a, b| a.fields.iter().for_each(|(k, v)| drop(b.fields.entry(k.clone()).or_insert_with(|| v.clone()))))),
    ("good", Of::Media(|a, b| b.good |= a.good)),
    ("enabled", Of::Clip(|a, b| b.enabled &= a.enabled)),
    ("clip label", Of::Clip(|a, b| if b.label == Default::default() { b.label = a.label })),
    ("clip flags", Of::Clip(|a, b| if b.flags.is_empty() { b.flags = a.flags.clone() })),
    ("clip note", Of::Clip(|a, b| if b.note.is_empty() { b.note = a.note.clone() })),
];
/// The folders that are followed, and where their photos go. (Asked for with every frame: the watcher may be looking into them, and is not waited for.)
pub fn now(app: &App) -> Vec<(PathBuf, Id)> {
    let l = ALL.lock();
    if l.is_empty() {
        return vec![];
    }
    let opened = app.engine.doc.opened();
    l.iter().filter(|f| f.app == app.session && f.opened == opened).map(|f| (f.folder.clone(), f.album)).collect()
}
/// It is watched no more, whoever ended it.
pub(in crate::tools) fn ended(app: &App, folder: &Path) {
    ALL.lock().retain(|f| f.app != app.session || f.folder != folder)
}
fn told(app: &App) -> Value {
    let p = app.project();
    let one = |(folder, album): (PathBuf, Id)| {
        let mut o = json!({"folder": folder, "waiting": app.engine.watched.waiting(&folder).len()});
        // (a card that was pulled out, a folder that was renamed: what is taken is not seen until it is back)
        if !folder.is_dir() {
            (o["gone"], o["note"]) = (json!(true), json!("the folder is not there: nothing comes from it until it is back (a card that is put in again goes on)"))
        }
        if let Some(s) = p.seq(album) {
            (o["album"], o["album_name"], o["photos"]) = (json!(format!("timeline:{album}")), json!(s.name), json!(of_album(&p, s).len()))
        }
        o
    };
    json!({"follows": now(app).into_iter().map(one).collect::<Vec<_>>()})
}
pub(super) fn follow(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let Some(folder) = a.str("folder") else {
        ensure!(a.get("stop").is_none() && a.get("album").is_none() && a.get("new_album").is_none(), "folder: which one");
        return Ok(told(app).into());
    };
    let folder = abs_path(folder);
    let_go(app);
    if a.bool("stop") == Some(true) {
        ensure!(now(app).iter().any(|f| f.0 == folder), "{} is not followed", folder.display());
        if !app.rehearsing(a) {
            app.engine.watched.end(Some(&folder));
            ended(app, &folder)
        }
        return Ok(told(app).into());
    }
    ensure!(folder.is_dir(), "{} is no folder", folder.display());
    let opened = app.engine.doc.opened();
    ensure!(!app.engine.doc.open_projects().first().is_some_and(|x| x.read_only), "this project is open to be looked at: nothing that is photographed could come into it. project(op=save_as) makes a copy that can be changed");
    let other = pn_engine::watched::of_project(&app.engine, &folder).filter(|o| *o != opened);
    if let Some(o) = other {
        let name = app.engine.doc.open_projects().into_iter().find(|x| x.id == o).map_or_else(String::new, |x| x.name);
        bail!("{} is followed for the project '{name}', which is open beside this one: project(op=activate) goes there", folder.display())
    }
    ensure!(now(app).iter().any(|f| f.0 == folder) || !app.engine.watched.folders().iter().any(|f| f.path == folder), "{} is watched for media already: media_import(watch, stop=true) ends that", folder.display());
    // (followed again without an album, to change how its photos come: they go on coming into the album that they came into)
    let before = ALL.lock().iter().find(|f| f.app == app.session && f.opened == opened && f.folder == folder).cloned();
    let before = before.filter(|_| a.get("album").is_none() && a.get("new_album").is_none());
    let album = named(&app.project(), a)?.map_or(before.as_ref().map_or(0, |b| b.album), |s| s.id);
    let preset = match a.get("values").map(|v| v.as_object().context("values: those of photo(op=edit), as {\"exposure\": 0.3}")).transpose()? {
        None => before.as_ref().and_then(|b| b.preset.clone()),
        Some(o) if o.is_empty() => None,
        Some(o) => {
            checked(o)?;
            Some(Value::Object(o.clone()))
        }
    };
    if app.rehearsing(a) {
        return Ok(told(app).into());
    }
    let name = match a.str("new_album").map(str::trim).filter(|n| !n.is_empty()) {
        Some(n) => n.to_string(),
        None => before.as_ref().map_or_else(|| file_name(&folder.to_string_lossy()).to_string(), |b| b.name.clone()),
    };
    {
        let mut l = ALL.lock();
        l.retain(|f| f.app != app.session || f.opened != opened || f.folder != folder);
        l.push(Follows { app: app.session, opened, folder: folder.clone(), album, name, plain: a.bool("plain") == Some(true), preset, actor: c.actor.to_string() })
    }
    app.engine.watched.begin(opened, &folder, 0);
    app.engine.watched.photos(&folder, true);
    pn_engine::watched::run(&app.engine);
    Ok(told(app).into())
}
/// Photos that came into a folder go into its album, together with their development (`then`): nothing is seen of them before it, neither as their camera
/// shows them. Of the picture that its camera sent first, what was said stays with its RAW, which takes its place: those pairs.
fn place(f: &Follows, p: &mut Project, ids: &[Id]) -> Result<(Id, Vec<(Id, Id)>)> {
    let beside = pairs::beside(p);
    let new: Vec<_> = ids.iter().filter_map(|i| p.media.get(i)).filter(|m| m.info.is_still() && !beside.contains_key(&m.id)).cloned().collect();
    if new.is_empty() {
        return Ok((f.album, vec![]));
    }
    let there = Some(f.album).filter(|s| p.seq(*s).is_some_and(|s| s.album));
    let size = if there.is_some() { None } else { frame(&Args::new(json!({}))?, &new)? };
    let album = put_in(p, there, &f.name, size, &new)?;
    // the picture that its camera sent first was the same photo: what was said of it stays, and what was done to it goes to the RAW (`instead`), which takes its place
    let mut instead = vec![];
    for (jpeg, raw) in beside.iter().filter(|b| new.iter().any(|m| m.id == *b.1)) {
        let Some(was) = p.media.get(jpeg).cloned() else { continue };
        instead.extend(p.seq(album).iter().flat_map(|s| s.video.iter().flat_map(|t| &t.clips)).filter(|c| c.media == *jpeg).map(|c| (c.id, *raw)));
        let m = p.media_mut(*raw)?;
        SAID.iter().for_each(|(_, of)| if let Of::Media(say) = of { say(&was, m) });
    }
    Ok((album, instead))
}
/// The pictures that their camera RAW takes the place of: what was done to them goes to it, and they go.
fn instead(app: &App, c: &Ctx, album: Id, pairs: &[(Id, Id)]) -> Result<()> {
    let p = app.project();
    let s = p.seq(album).cloned().context("there is no album")?;
    let (mut gone, mut to_raw) = (vec![], vec![]);
    for (jpeg, raw) in pairs.iter().filter(|x| s.clip(x.0).is_some()) {
        if let Some(to) = of_album(&p, &s).iter().find(|c| c.media == *raw) {
            app.call(c, "photo", json!({"op": "paste", "ids": [cid(to.id)], "from": cid(*jpeg), "what": OF_THE_PERSON, "alone": true}))?;
            to_raw.push((*jpeg, to.id));
        }
        gone.push(*jpeg)
    }
    if !gone.is_empty() {
        app.mutate(&Args::new(json!({}))?, "Remove", |p| {
            // what was said of its photo in the album (a picture that was switched off stays off: Render n photos does not write it)
            for (jpeg, to) in &to_raw {
                let was = p.seq(album).and_then(|s| s.clip(*jpeg)).cloned().context("the picture before its RAW")?;
                let now = p.clip_mut(album, *to)?;
                SAID.iter().for_each(|(_, of)| if let Of::Clip(say) = of { say(&was, now) });
            }
            ed::remove_clips(p, album, &gone, true, false)
        })?;
    }
    Ok(())
}
/// Then they come into their album: what was done to the picture that the camera sent first goes to its RAW, they begin as their camera showed them and are
/// developed as the photo before them. All of it is seen at once, in the step that brought them, which one undo takes back.
fn then(app: &App, folder: &Path, ids: &[Id]) -> Result<()> {
    let Some(f) = of(app, folder) else { return Ok(()) };
    if !ids.iter().any(|i| app.project().media.get(i).is_some_and(|m| m.info.is_still())) {
        return Ok(());
    }
    // a RAW takes the place of the picture that its camera sent first: not while the person writes its title, pulls one of its values or has its menu open (what they are at would be gone; a minute at most)
    let (began, takes) = (std::time::Instant::now(), pairs::beside(&app.project()).values().any(|raw| ids.contains(raw)));
    while takes && app.at_hand.load(std::sync::atomic::Ordering::Relaxed) && began.elapsed() < std::time::Duration::from_secs(60) {
        std::thread::sleep(std::time::Duration::from_millis(20))
    }
    let c = Ctx { actor: &f.actor, ..Ctx::none() };
    let came = app.engine.doc.history().last().filter(|h| h.label == pn_engine::watched::label(folder)).map(|h| h.serial);
    let none = Args::new(json!({}))?;
    let brought = |develop: bool, pairs: bool| {
        app.batch(&none, "Photographed", || {
            let (album, instead_of) = app.mutate(&none, "Photographed", |p| place(&f, p, ids))?.0;
            if pairs {
                instead(app, &c, album, &instead_of)?;
            }
            if develop && !f.plain {
                self::develop(app, &c, album, ids, f.preset.as_ref())?
            }
            Ok(album)
        })
    };
    // (where they could not be developed, what was done to the picture that the camera sent first goes to its RAW all the same, in the same step: only the
    // development is missing, and the log says why. Where not even that can be done, the picture stays beside its RAW: nothing of the person is lost)
    // (what is changed meanwhile, by the window or by what reads the new files, does not keep them out: they come again on what is there now)
    let meanwhile = |e: String| e.contains("changed by someone else while the batch ran");
    let mut tries = 0;
    let r = loop {
        match brought(true, true) {
            Err(e) if meanwhile(format!("{e:#}")) && tries < 5 => tries += 1,
            r => break r,
        }
    };
    let r = r.or_else(|e| {
        logw!("photo", "{}: {e:#}", folder.display());
        brought(false, true)
    });
    let r = r.or_else(|e| {
        logw!("photo", "{}: {e:#}", folder.display());
        app.mutate(&none, "Photographed", |p| place(&f, p, ids)).map(|((album, _), info)| (album, info))
    });
    if let Ok((album, _)) = &r {
        ALL.lock().iter_mut().filter(|x| x.app == f.app && x.folder == f.folder && x.opened == f.opened).for_each(|x| x.album = *album);
    }
    if let Some(s) = came {
        app.engine.doc.fold_into(s);
    }
    r.map(drop)
}
fn develop(app: &App, c: &Ctx, album: Id, ids: &[Id], preset: Option<&Value>) -> Result<()> {
    let p = app.project();
    let s = p.seq(album).cloned().context("there is no album")?;
    let all = of_album(&p, &s);
    let mut new: Vec<usize> = all.iter().enumerate().filter(|x| ids.contains(&x.1.media)).map(|x| x.0).collect();
    new.sort_unstable();
    if new.is_empty() {
        return Ok(());
    }
    let raw: Vec<String> = new.iter().map(|i| &all[*i]).filter(|c| p.media.get(&c.media).is_some_and(|m| m.is_raw_photo())).map(|c| cid(c.id)).collect();
    if !raw.is_empty() {
        app.call(c, "photo", json!({"op": "auto", "album": format!("timeline:{}", s.id), "ids": raw}))?;
    }
    let of = |c: &Clip| p.media.get(&c.media).cloned().context("media");
    for i in new {
        let now = &all[i];
        let before = if i > 0 { Some(&all[i - 1]) } else { None };
        let one = match before {
            Some(b) => sets::of_one(&*of(b)?, &*of(now)?)?,
            None => false,
        };
        let op = match (before, preset) {
            // (of one group: one edit, which has the preset already)
            (Some(b), _) if one => json!({"op": "join", "ids": [cid(now.id)], "to": cid(b.id)}),
            (_, Some(v)) => json!({"op": "edit", "ids": [cid(now.id)], "values": v, "alone": true}),
            (Some(b), None) => json!({"op": "paste", "ids": [cid(now.id)], "from": cid(b.id)}),
            (None, None) => continue,
        };
        app.call(c, "photo", op)?;
    }
    Ok(())
}
/// What comes into folders that are followed is taken here.
pub(crate) fn hook_up(app: &std::sync::Arc<App>) {
    let b = std::sync::Arc::downgrade(app);
    app.engine.watched.on_photos(pn_engine::watched::Photos {
        // (they come into their album with their development: `then`)
        place: Box::new(|_, _, _| Ok(())),
        then: Box::new(move |f, ids| {
            if let Some(Err(e)) = b.upgrade().map(|app| then(&app, f, ids)) {
                logw!("photo", "{}: {e:#}", f.display())
            }
        }),
    })
}
