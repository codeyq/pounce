//! Photos of a card or a folder that are not here yet: what was imported or copied before is found by its content, whatever it is called now.
use super::*;
use pn_engine::files::{self, EntryKind};
use rayon::prelude::*;
use std::collections::HashMap;

pub(super) fn incoming(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let dir = abs_path(a.need("folder")?);
    let l = files::list(&dir.to_string_lossy(), true);
    ensure!(l.error.is_empty(), "cannot read {}: {}", dir.display(), l.error);
    let p = app.project();
    // what is as large may be the same
    let mut sizes: HashMap<u64, Vec<&std::sync::Arc<MediaItem>>> = HashMap::new();
    p.media.values().filter(|m| m.info.is_still()).for_each(|m| sizes.entry(m.info.file_size).or_default().push(m));
    let all: Vec<_> = l.entries.iter().filter(|e| e.kind == EntryKind::Image).collect();
    let same = |e: &&&files::Entry| -> Result<Option<Id>> {
        ensure!(!(c.cancelled)(), "cancelled");
        let Some(v) = sizes.get(&e.size) else { return Ok(None) };
        if let Some(m) = v.iter().find(|m| *m.path == *e.path) {
            return Ok(Some(m.id));
        }
        let f = pn_media::fingerprint(std::path::Path::new(&*e.path))?;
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
