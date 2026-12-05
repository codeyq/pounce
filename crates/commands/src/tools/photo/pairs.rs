//! Camera RAW and the picture that the camera wrote beside it are one photo: of one name, in one folder, taken in the same second. The RAW stands for both.
use super::*;
use std::collections::{HashMap, HashSet};

/// The picture that a camera writes beside camera RAW.
fn written(m: &MediaItem) -> bool {
    m.info.is_still() && m.path.rsplit_once('.').is_some_and(|x| ["jpg", "jpeg", "heic", "heif", "hif"].contains(&x.1.to_ascii_lowercase().as_str()))
}
/// Of every picture that lies beside its camera RAW the RAW, where both are in the project. (A second copy of a RAW is none: the first one is.)
pub fn beside(p: &Project) -> HashMap<Id, Id> {
    // (without one kind or the other there is nothing to look for)
    if !p.media.values().any(|m| m.is_raw_photo()) {
        return HashMap::new();
    }
    fn key(m: &MediaItem) -> Option<(&str, &str)> {
        let second = m.info.meta.get("date").and_then(|d| d.get(..19))?;
        Some((m.path.rsplit_once('.')?.0, second))
    }
    let mut raw: HashMap<(&str, &str), Id> = HashMap::new();
    for m in p.media.values().filter(|m| m.is_raw_photo()) {
        if let Some(k) = key(m) {
            raw.entry(k).or_insert(m.id);
        }
    }
    p.media.values().filter(|m| written(m)).filter_map(|m| Some((m.id, *raw.get(&key(m)?)?))).collect()
}
/// Photos that are in no album, and whether each was in one before. `apart`: a RAW and the picture beside it are two.
pub fn loose(p: &Project, apart: bool) -> Vec<(Id, bool)> {
    let kept: HashSet<Id> = albums(p).flat_map(|q| q.video.iter().flat_map(|t| &t.clips).map(|c| c.media)).collect();
    let (trash, with) = (p.trashed_bins(), if apart { HashMap::new() } else { beside(p) });
    let free = |m: &MediaItem| m.info.is_still() && !m.offline && !trash.contains(&m.bin) && !kept.contains(&m.id) && !with.contains_key(&m.id);
    p.media.values().filter(|m| free(m)).map(|m| (m.id, m.photo.is_some())).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    fn item(id: Id, path: &str, date: &str) -> MediaItem {
        let mut info = MediaInfo { container: "image".into(), video: vec![VideoStream { codec: "image".into(), raw: path.ends_with("NEF"), width: 6, height: 4, frames: 1, ..Default::default() }], ..Default::default() };
        info.meta.insert("date".into(), date.into());
        MediaItem { id, path: path.into(), name: pn_base::file_name(path).into(), info, ..Default::default() }
    }
    #[test]
    fn a_raw_and_its_picture_are_one() {
        let mut p = Project::default();
        let t = "2026:05:04 10:00:00";
        for (i, (path, date)) in [("/a/D1.NEF", t), ("/a/D1.JPG", t), ("/b/D1.JPG", t), ("/a/D2.JPG", t), ("/a/D3.NEF", t), ("/a/D3.JPG", "2026:05:04 10:00:01"), ("/a/D1.TIF", t)].into_iter().enumerate() {
            p.add_media(item(i as Id + 1, path, date));
        }
        assert!(p.media.values().filter(|m| m.is_raw_photo()).count() == 2, "the test makes camera RAW");
        assert_eq!(beside(&p), [(2, 1)].into());
        assert_eq!(loose(&p, false).iter().map(|x| x.0).collect::<Vec<_>>(), [1, 3, 4, 5, 6, 7]);
        assert_eq!(loose(&p, true).len(), 7);
    }
}
