//! **An archive, as somebody opens it who has nothing else**: another Mac, another home, the originals away. What does not come there, or comes as something else than it is here, is said by its name, before
//! anybody is told that the archive is done: they may wipe the card then.
use super::package::{Copy, LeftOut, Prepared, Watch, read_of};
use super::{along, needs};
use pn_base::*;
use pn_model::places::{Place, list, there};
use pn_model::*;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

/// `text`: the film as it was written into `dir`, in which everything lies.
pub(super) fn look(pre: &Prepared, copies: &[Copy], dir: &Path, text: &str, w: &Watch) -> Result<Vec<LeftOut>> {
    let mut film = pn_model::serialize::project_from_str(text, Some(dir)).context("the archive cannot be opened as it was written; nothing of it was kept")?;
    film.path = dir.join(&pre.manifest.project).to_string_lossy().into_owned();
    let mut out = vec![];
    let mut say = |what: &str, why: String| out.push(LeftOut { what: what.into(), why });
    // the states of it, as they are found there
    let mut films: Vec<Option<Project>> = vec![];
    let mut states = named::readable(&film.snapshots).into_iter();
    for s in pre.states.iter() {
        let f = states.next().and_then(|v| named::film(&film, v).ok());
        if s.film.is_some() {
            if f.is_none() {
                say(&s.kept.name, "this snapshot cannot be gone back to in the archive".into())
            }
            films.push(f)
        }
    }
    let keys = along::keys(&film);
    films.insert(0, Some(film));
    let from: HashMap<&str, &Copy> = copies.iter().map(|c| (c.item.path.as_str(), c)).collect();
    let cut: HashSet<Id> = copies.iter().filter(|c| c.cut.is_some()).flat_map(|c| c.item.media.iter().copied()).collect();
    let (mut asked, mut done) = (HashSet::new(), BTreeSet::new());
    // the name of what lies in the archive (what does not is said already: `prepare`)
    let called = |s: &str| Path::new(s).strip_prefix(dir).ok().map(|r| r.to_string_lossy().into_owned());
    for (was, now) in pre.here.iter().zip(&films) {
        let Some(now) = now else { continue };
        for b in now.media.values() {
            w.go()?;
            let (Some(a), Some(rel)) = (was.media.get(&b.id), called(&b.path)) else { continue };
            if !asked.insert(read_of(b)) || !from.contains_key(rel.as_str()) && !b.lies_there() {
                continue;
            }
            (w.progress)(1.0, &b.name);
            if let Some(why) = other(a, b, cut.contains(&b.id)) {
                say(&b.name, why)
            }
        }
        for (k, s) in list(now).into_keys().filter(|x| x.0.read() && !matches!(x.0, Place::Media | Place::Package)) {
            let Some(rel) = called(&s).filter(|_| done.insert((k, s.clone()))) else { continue };
            let Some(c) = from.get(rel.as_str()) else { continue };
            let n = |s: &str| needs::behind(k, s).files.len();
            let (here, lies) = (n(&c.from.to_string_lossy()), n(&s));
            if !there(k, &s) {
                say(file_name(&s), "it is not in the archive where the project looks for it".into())
            } else if here != lies {
                say(file_name(&s), format!("in the archive it has {lies} of the {here} files that it is read of"))
            }
        }
    }
    let told = |k: &str| pre.manifest.left_out.iter().any(|l| l.what == k);
    for k in keys.iter().filter(|k| !told(k) && !dir.join(along::dir(k)).is_dir()) {
        say(k, "the template of this graphic is not in the archive".into())
    }
    Ok(out)
}
/// What a recording in the archive (`b`) is otherwise than here (`a`).
fn other(a: &MediaItem, b: &MediaItem, cut: bool) -> Option<String> {
    let (here, lies) = (needs::files_of(a).len(), needs::files_of(b).len());
    if here != lies && !cut {
        return Some(format!("in the archive it is read of {lies} files, here of {here}"));
    }
    // (bytes are compared when they are copied: what can be another one is what they are read as, by their names and by what lies beside them)
    let probe = |m: &MediaItem| pn_gpu::autorelease(|| pn_media::probe_as(Path::new(&m.path), &m.source()));
    let facts = |i: &MediaInfo| (i.video.iter().map(|v| (v.width, v.height, v.frames)).collect::<Vec<_>>(), i.audio.iter().map(|s| s.channels).collect::<Vec<_>>());
    let now = probe(b);
    if cut || now.as_ref().is_ok_and(|i| facts(i) == facts(&a.info)) {
        return now.err().map(|e| format!("in the archive it cannot be read: {e:#}"));
    }
    match (probe(a), now) {
        // (it cannot be read here either)
        (Err(_), Err(_)) => None,
        (Ok(x), Ok(y)) if facts(&x) == facts(&y) => None,
        (_, Err(e)) => Some(format!("in the archive it cannot be read: {e:#}")),
        (Err(_), Ok(_)) => None,
        (Ok(x), Ok(y)) => Some(format!("in the archive it is read as another recording than here ({} there, {} here)", told(&y), told(&x))),
    }
}
fn told(i: &MediaInfo) -> String {
    let frames: Vec<String> = i.video.iter().map(|v| format!("{} pictures", v.frames)).collect();
    format!("{}, {} sounds", frames.join(", "), i.audio.len())
}
