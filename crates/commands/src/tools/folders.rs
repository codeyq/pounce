//! Folders of tracks: `track op=folder`.
use super::*;
use pn_model::mixing::Folder;

/// Tracks come into a new folder or one that is there, or out of theirs; a folder gets another name or is closed. Gone with its last track.
pub(super) fn put(p: &mut Project, seq: &Sequence, a: &Args) -> Result<Value> {
    let mut tracks = a.tracks("tracks", seq)?;
    tracks.extend(a.track("track", seq)?);
    let named = a.str("folder");
    let of = match named {
        None | Some("none") => None,
        Some(n) => Some(find(seq, n)?.id),
    };
    ensure!(!tracks.is_empty() || of.is_some(), "tracks is required (the ones that come into a folder), or folder (the one that is meant)");
    ensure!(named != Some("none") || a.get("closed").is_none() && a.get("name").is_none(), "folder=none takes tracks out of theirs: there is no folder to name or close");
    let own = if tracks.is_empty() || named.is_some() { 0 } else { p.new_id() };
    let s = p.seq_mut(seq.id)?;
    let home = match (named, of) {
        (Some("none"), _) => 0,
        (_, Some(id)) => id,
        _ => {
            ensure!(s.folders.len() < Folder::MOST, "a timeline has at most {} folders", Folder::MOST);
            let n = s.folders.len() + 1;
            s.folders.push(Folder { id: own, name: a.str("name").map_or_else(|| format!("Folder {n}"), str::to_string), ..Default::default() });
            own
        }
    };
    if let Some(f) = s.folders.iter_mut().find(|f| f.id == home) {
        if let Some(n) = a.str("name") {
            ensure!(!n.trim().is_empty(), "name is empty");
            f.name = n.into()
        }
        if let Some(c) = a.bool("closed") {
            f.closed = c
        }
    }
    for t in &tracks {
        s.track_mut(*t).context("track")?.folder = home;
        // its layers lie with it
        let layers: Vec<Id> = s.layers(*t).map(|l| l.id).collect();
        for l in layers {
            s.track_mut(l).context("track")?.folder = home
        }
    }
    Ok(json!({"folders": list(p.seq(seq.id).context("timeline")?)}))
}
fn find<'a>(seq: &'a Sequence, n: &str) -> Result<&'a Folder> {
    let id = n.strip_prefix("folder:").unwrap_or(n).parse::<Id>().ok();
    seq.folders.iter().find(|f| Some(f.id) == id).or_else(|| seq.folders.iter().find(|f| f.name.eq_ignore_ascii_case(n))).with_context(|| {
        let have: Vec<String> = seq.folders.iter().map(|f| format!("folder:{} {}", f.id, f.name)).collect();
        format!("there is no folder '{n}'. Folders: {}", if have.is_empty() { "none".into() } else { have.join(", ") })
    })
}
/// The folders that are left once empty ones are gone.
pub(super) fn list(seq: &Sequence) -> Value {
    let of = |id: Id| seq.tracks().filter(move |t| t.folder == id).map(|t| seq.track_label(t.id)).collect::<Vec<_>>();
    json!(seq.folders.iter().filter(|f| !of(f.id).is_empty()).map(|f| json!({"folder": format!("folder:{}", f.id), "name": f.name, "closed": f.closed, "tracks": of(f.id)})).collect::<Vec<_>>())
}
