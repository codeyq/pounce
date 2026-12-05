//! Subtitles that leave with a render: as text tracks of the movie, or as files beside it, one per language.
use crate::export::ExportSettings;
use pn_base::output::Taken;
use pn_base::*;
use pn_interchange::{ExportOptions, Format, subtitle};
use pn_media::TextTrack;
use pn_model::*;
use std::path::{Path, PathBuf};

/// Subtitle tracks that can be seen.
fn shown(s: &Sequence) -> impl Iterator<Item = &TrackRef> {
    s.subs.iter().filter(|t| !t.muted && t.clips.iter().any(|c| c.enabled))
}
fn span(s: &Sequence, range: (i64, i64)) -> (Time, Time) {
    (s.rate.from_frame(range.0), s.rate.from_frame(range.1))
}
/// The track that `burn_track` names; None = those that show.
pub fn burnt(s: &Sequence, text: &str) -> Result<Option<Id>> {
    if text.is_empty() {
        return Ok(None);
    }
    let id = text.strip_prefix("track:").and_then(|n| n.parse::<Id>().ok());
    id.filter(|id| s.subs.iter().any(|t| t.id == *id)).map(Some).with_context(|| format!("burn_track: {text} is not a subtitle track of '{}'", s.name))
}
/// For the movie: times from the beginning of the render.
pub fn tracks(s: &Sequence, range: (i64, i64)) -> Vec<TextTrack> {
    let (a, b) = span(s, range);
    let one = |t: &TrackRef| TextTrack {
        language: t.language.clone(),
        cues: t
            .clips
            .iter()
            .filter(|c| c.enabled && c.kind == ClipKind::Title && c.end() > a && c.start < b)
            .map(|c| (c.start.max(a) - a, c.end().min(b) - a, c.gen_params.text("text").to_string()))
            .collect(),
    };
    shown(s).map(one).filter(|t| !t.cues.is_empty()).collect()
}
/// The same in a movie that is faster or slower than its timeline (`ExportSettings::pace`).
pub fn tracks_at(s: &Sequence, range: (i64, i64), pace: Option<(i64, i64)>) -> Vec<TextTrack> {
    let mut v = tracks(s, range);
    if let Some((n, d)) = pace {
        v.iter_mut().flat_map(|t| &mut t.cues).for_each(|c| (c.0, c.1) = (Time(mul_div(c.0.0, d, n)), Time(mul_div(c.1.0, d, n))));
    }
    v
}
/// The files beside a render, with the track of each.
pub(crate) fn names<'s>(s: &'s Sequence, set: &ExportSettings, at: &Path) -> Vec<(&'s TrackRef, PathBuf)> {
    let mut names = vec![];
    let stem = at.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let one = |t: &'s TrackRef| {
        // "film.zh-Hans.srt"; a second one in the same language is told by its track
        let mut name = if t.language.is_empty() { s.track_label(t.id) } else { t.language.clone() };
        if names.contains(&name) {
            name = format!("{name}.{}", s.track_label(t.id))
        }
        names.push(name.clone());
        (t, at.with_file_name(format!("{stem}.{name}.{}", set.sidecar)))
    };
    if set.sidecar.is_empty() { vec![] } else { shown(s).map(one).collect() }
}
/// Writes the files; returns them, and what went wrong.
pub(crate) fn beside(s: &Sequence, range: (i64, i64), set: &ExportSettings, at: &Path, taken: &dyn Fn(&Path) -> Taken) -> (Vec<PathBuf>, Vec<String>) {
    let (mut files, mut bad) = (vec![], vec![]);
    let Some(format) = Format::detect(&set.sidecar, b"") else { return (files, vec![format!("subtitle format '{}'", set.sidecar)]) };
    for (t, to) in names(s, set, at) {
        let list = subtitle::from_track(s, t);
        let o = ExportOptions { range: Some(span(s, range)), language: t.language.clone(), timed_for: set.pace(s).and(set.rate), ..Default::default() };
        match subtitle::write(&list, format, &o).and_then(|(bytes, _)| pn_base::output::write_output(&to, &bytes, taken(&to))) {
            Ok(p) => files.push(p),
            Err(e) => bad.push(format!("the subtitles could not be written to {}: {e:#}", to.display())),
        }
    }
    (files, bad)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    fn seq() -> Sequence {
        let r = FrameRate::new(25, 1);
        let mut id = 1;
        let mut clip = |a: i64, b: i64, t: &str| {
            id += 1;
            let mut c = Clip { id, kind: ClipKind::Title, start: r.from_frame(a), dur: r.from_frame(b - a), ..Default::default() };
            c.gen_params.set_text("text", t);
            Arc::new(c)
        };
        let t = |id, language: &str, clips| {
            Arc::new(Track { id, kind: TrackKind::Subtitle, language: language.into(), clips, ..Default::default() })
        };
        let subs = vec![
            t(100, "zh-Hans", vec![clip(0, 20, "一"), clip(30, 60, "二\n行"), clip(80, 90, "三")]),
            t(101, "en", vec![clip(30, 60, "two")]),
            t(102, "en", vec![clip(10, 20, "x")]),
        ];
        Sequence { rate: r, subs, ..Default::default() }
    }
    #[test]
    fn the_rendered_range_counts_from_its_beginning() {
        let s = seq();
        let v = tracks(&s, (25, 85));
        let f = |n| s.rate.from_frame(n);
        assert_eq!(v.len(), 2, "nothing of the third is in the range");
        assert_eq!(v[0], TextTrack { language: "zh-Hans".into(), cues: vec![(f(5), f(35), "二\n行".into()), (f(55), f(60), "三".into())] });
        // in a movie that is 1001/1000 faster they come as much earlier
        let fast = tracks_at(&s, (25, 85), Some((1001, 1000)));
        assert_eq!(fast[0].cues[1].0, Time(mul_div(f(55).0, 1000, 1001)));
        let mut off = s.clone();
        Arc::make_mut(&mut off.subs[0]).muted = true;
        assert_eq!(tracks(&off, (25, 85)).len(), 1);
    }
    #[test]
    fn a_file_for_every_language() {
        let dir = std::env::temp_dir().join(format!("pn-sidecars-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let set = ExportSettings { sidecar: "srt".into(), ..Default::default() };
        let (files, bad) = beside(&seq(), (25, 85), &set, &dir.join("film.mp4"), &|_| Taken::Replace);
        assert!(bad.is_empty(), "{bad:?}");
        let names: Vec<String> = files.iter().map(|f| f.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["film.zh-Hans.srt", "film.en.srt", "film.en.S3.srt"]);
        let text = std::fs::read_to_string(&files[0]).unwrap();
        assert!(text.starts_with("1\n00:00:00,200 --> 00:00:01,400\n二\n行\n"), "{text}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
