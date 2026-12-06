//! Photos of a card or a folder that are not here yet: what was imported or copied before is found by its content, whatever it is called now. Of what is on a card only a copy elsewhere is
//! here: whoever reads that all of it is here already erases the card. On every other disk, also one that can be pulled out, a photo that was imported from where it lies is here.
use super::*;
use pn_engine::files::{self, EntryKind};
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The cards that are connected: disks with a DCIM at their top, and not the one that the system or the home folder lies on. A DCIM anywhere else is a folder.
fn cards() -> Vec<PathBuf> {
    let all: Vec<PathBuf> = sys::mounts().into_iter().map(|m| m.path.into()).collect();
    let home = home_dir().canonicalize().ok().and_then(|h| all.iter().filter(|m| h.starts_with(m)).max_by_key(|m| m.as_os_str().len()).cloned());
    // (a server is not asked: it may have gone away)
    let disks = all.into_iter().filter(|m| files::volume_of(m) == files::VolumeKind::External && Some(m) != home.as_ref());
    disks.chain(sys::pretended_volumes()).filter(|m| m.join("DCIM").is_dir()).filter_map(|m| m.canonicalize().ok()).collect()
}
pub(super) fn incoming(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let dir = abs_path(a.need("folder")?);
    let l = files::list(&dir.to_string_lossy(), true);
    ensure!(l.error.is_empty(), "cannot read {}: {}", dir.display(), l.error);
    let p = app.project();
    // what is as large may be the same
    let mut sizes: HashMap<u64, Vec<&std::sync::Arc<MediaItem>>> = HashMap::new();
    p.media.values().filter(|m| m.info.is_still()).for_each(|m| sizes.entry(m.info.file_size).or_default().push(m));
    let all: Vec<_> = l.entries.iter().filter(|e| e.kind == EntryKind::Image).collect();
    let cards = cards();
    let on_card = |p: &Path| cards.iter().any(|c| p.starts_with(c));
    let same = |e: &&&files::Entry| -> Result<Option<Id>> {
        ensure!(!(c.cancelled)(), "cancelled");
        let Some(v) = sizes.get(&e.size) else { return Ok(None) };
        let path = Path::new(&*e.path);
        // (imported from where it lies: that is enough, unless it goes when the card does)
        let real = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        if let Some(m) = v.iter().find(|m| *m.path == *e.path && !on_card(&real)) {
            return Ok(Some(m.id));
        }
        // (it is there, and stays when the card is gone)
        let stays = |m: &MediaItem| Path::new(&*m.path).canonicalize().is_ok_and(|p| !on_card(&p));
        let v: Vec<_> = v.iter().filter(|m| stays(m)).collect();
        if v.is_empty() {
            return Ok(None);
        }
        let f = pn_media::fingerprint(path)?;
        Ok(v.iter().find(|m| m.info.fingerprint == f && f != 0).map(|m| m.id))
    };
    let found: Vec<Option<Id>> = all.par_iter().map(|e| same(&e)).collect::<Result<_>>()?;
    let most = a.i64("limit").unwrap_or(1000) as usize;
    let new: Vec<&str> = all.iter().zip(&found).filter(|x| x.1.is_none()).map(|x| &*x.0.path).collect();
    let known: Vec<Value> = all.iter().zip(&found).filter_map(|(e, m)| Some(json!({"path": e.path, "media": mid((*m)?)}))).collect();
    let mut o = json!({"new": new.iter().take(most).collect::<Vec<_>>(), "new_count": new.len(), "here_already": known.iter().take(most).collect::<Vec<_>>(), "here_count": known.len()});
    if let Some(c) = &l.card {
        o["card"] = json!(c.system)
    }
    Ok(o.into())
}
/// Photos are copied, checked and imported as film is (`media_ingest`), and come into an album with the stars that they were given on their card: one step.
pub(super) fn ingest(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let p0 = app.project();
    let paths = a.strings("paths");
    ensure!(!paths.is_empty(), "paths: the photos that are copied");
    let there = named(&p0, a)?.map(|s| s.id);
    let mut stars: HashMap<u64, i8> = HashMap::new();
    for (f, v) in a.get("ratings").and_then(Value::as_object).into_iter().flatten() {
        ensure!(paths.contains(f), "ratings: {f} is none of the paths");
        let n = v.as_i64().filter(|n| (-1..=5).contains(n)).with_context(|| format!("ratings: {v} is none of -1 (rejected) to 5"))?;
        let path = abs_path(f);
        stars.insert(pn_media::fingerprint(&path).with_context(|| format!("cannot read {}", path.display()))?, n as i8);
    }
    let mut inner = json!({"paths": paths, "to": a.need("to")?, "label": a.label("Copy photos")});
    for k in ["name", "dry_run", "also"] {
        if let Some(v) = a.get(k) {
            inner[k] = v.clone()
        }
    }
    let copying = crate::find("media_ingest").context("media_ingest")?;
    let args = Args::new(inner)?;
    crate::scopes::admit(app, copying, &args, c.actor)?;
    crate::files::admit(app, copying, &args)?;
    let (album, came) = (std::cell::Cell::new(0), std::cell::RefCell::new(vec![]));
    let then = |p: &mut Project, ids: &[Id]| -> Result<()> {
        for id in ids {
            let m = p.media_mut(*id)?;
            if let Some(n) = stars.get(&m.info.fingerprint) {
                m.rating = *n
            }
        }
        // (the picture that a camera wrote beside its RAW is the same photo)
        let beside = if a.bool("apart") == Some(true) { HashMap::new() } else { pairs::beside(p) };
        let items: Vec<_> = ids.iter().filter_map(|i| p.media.get(i)).filter(|m| m.info.is_still() && !beside.contains_key(&m.id)).cloned().collect();
        *came.borrow_mut() = items.iter().map(|m| m.id).collect();
        if !items.is_empty() {
            album.set(put_in(p, there.filter(|s| p.seq(*s).is_some()), a.str("new_album").unwrap_or(""), frame(a, &items)?, &items)?)
        }
        Ok(())
    };
    let mut o = super::super::media::ingest_as(app, c, &args, &super::super::media::How { then: Some(&then), ..Default::default() })?;
    if let Some(s) = app.project().seq(album.get()) {
        (o.json["album"], o.json["album_name"]) = (json!(format!("timeline:{}", s.id)), json!(s.name));
        begin(app, c, a, s.id, &came.take(), &mut o.json)
    }
    Ok(o)
}
