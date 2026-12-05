//! Numbered pictures as clips: what an import makes of them, and which photographs look like a time-lapse.
use pn_base::*;
use pn_model::*;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Pictures that are numbered: what an import makes of them.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Numbers {
    /// Auto: frames of film and effects (EXR, DPX, ...) become clips, photographs stay photographs.
    pub runs: Numbered,
    /// Rate of the clips; None = what the files say, else that of the project.
    pub rate: Option<FrameRate>,
    /// Layers of Photoshop documents and pages of PDFs one by one.
    pub parts: bool,
}
/// How many parts a document has: an item for each.
fn parts(f: &Path) -> u16 {
    let one = |d: &Decode| pn_media::probe_as(f, d).ok().and_then(|i| i.meta.get("pages").and_then(|n| n.parse().ok()));
    match file_ext(&f.to_string_lossy()).as_str() {
        "psd" | "psb" | "exr" => pn_media::layers(f).map_or(0, |l| l.len().min(u16::MAX as usize) as u16),
        "pdf" | "ai" => one(&Decode::default()).unwrap_or(0),
        _ => 0,
    }
}
/// What is to be imported, each with how it is read.
#[derive(Debug, Default)]
pub struct Taken {
    pub take: Vec<(PathBuf, Decode)>,
    /// Files that were to be a sequence, and why they are none.
    pub failed: Vec<(String, String)>,
    /// Stills that look like the pictures of one: their first, their last, how many.
    pub alike: Vec<(String, String, usize, String)>,
    /// Stills that were to be a sequence, and files that have several names (`numbers::Taken`).
    pub single: Vec<(String, bool)>,
    pub same: Vec<(String, String)>,
}
/// The files to import, each with how it is read; members of a run are represented by the first. `named`: files that were named, not found in folders.
pub fn gather(files: Vec<PathBuf>, named: &HashSet<PathBuf>, how: Numbers) -> Taken {
    // pieces of a recording come with the first of them
    let pieces: HashSet<PathBuf> = files.iter().flat_map(|f| pn_media::others(f)).collect();
    let files: Vec<PathBuf> = files.into_iter().filter(|f| !pieces.contains(f)).collect();
    let t = crate::numbers::gather(files, named, how.runs);
    let mut out = Taken { failed: t.failed, alike: t.alike, single: t.single, same: t.same, ..Default::default() };
    for x in t.take {
        let run = matches!(x.pictures, Pictures::Run { .. });
        let d = match how.runs {
            _ if run => Decode { pictures: x.pictures, numbered: Numbered::Run, rate: how.rate, ..Default::default() },
            Numbered::Single => Decode { pictures: x.pictures, numbered: Numbered::Single, ..Default::default() },
            _ => Decode { pictures: x.pictures, ..Default::default() },
        };
        match if how.parts && !run { parts(&x.path) } else { 0 } {
            0 => out.take.push((x.path, d)),
            n => out.take.extend((1..=n).map(|part| (x.path.clone(), Decode { part, ..d }))),
        }
    }
    out
}
/// "DSC_0100-0250.NEF", "poster.psd · Title", "plan.pdf · 3"
pub fn name(m: &MediaItem) -> Option<String> {
    if m.decode.part > 0 {
        let part = m.info.meta.get("layer").cloned().unwrap_or_else(|| m.decode.part.to_string());
        return Some(format!("{} · {part}", file_name(&m.path)));
    }
    let last = m.info.meta.get("sequence.last").filter(|_| m.info.container == "image_sequence")?;
    let (stem, ext) = (file_stem(&m.path).to_string(), file_ext(&m.path));
    let digits = stem.bytes().rev().take_while(u8::is_ascii_digit).count();
    let own = file_name(&m.path);
    let ext = &own[own.len() - ext.len()..];
    (digits > 0).then(|| format!("{stem}-{last:0>digits$}.{ext}"))
}
/// Photographs that were taken one after the other at equal intervals.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Lapse {
    pub first: String,
    pub last: String,
    pub count: usize,
    pub interval_s: f64,
    /// It was imported as one clip.
    pub one_clip: bool,
    #[serde(skip)]
    pub files: Vec<PathBuf>,
}
/// Fewer pictures are a burst, or chance.
const LEAST: usize = 24;
/// Seconds since the year 0 of "2026:09:03 06:45:12" (EXIF).
pub fn seconds(s: &str) -> Option<i64> {
    let n: Vec<i64> = s.split([':', ' ', '-', 'T']).take(6).map(|x| x.trim().get(..x.trim().len().min(4)).and_then(|x| x.parse().ok())).collect::<Option<_>>()?;
    let [y, m, d, h, mi, s] = n[..] else { return None };
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // days from civil (Howard Hinnant)
    let y = if m <= 2 { y - 1 } else { y };
    let (era, doy) = (y.div_euclid(400), (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1);
    let yoe = y.rem_euclid(400);
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(days * 86_400 + h * 3600 + mi * 60 + s)
}
/// Where in a row of photographs equal intervals begin and end (the numbers of a camera go on with whatever is taken next). One exposure in ten
/// may be late, missed or without a time, up to two intervals and a half; what is further apart, or of another size, is another row.
fn stretches<S: PartialEq>(at: &[Option<i64>], sizes: &[S]) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut a = 0;
    while a + LEAST <= at.len() {
        let step = |i: usize| Some(at[i + 1]? - at[i]?);
        let mut first: Vec<i64> = (a..a + LEAST - 1).filter_map(step).collect();
        first.sort_unstable();
        let Some(every) = first.get(first.len() / 2).copied().filter(|m| (1..=600).contains(m)) else {
            a += 1;
            continue;
        };
        let even = |s: i64| (s - every).abs() <= 1 + every / 20;
        // (exposure times are whole seconds here: bursts are 0 s apart)
        let (mut b, mut odd, mut end) = (a + 1, 0, a + 1);
        while b < at.len() && sizes[b] == sizes[a] {
            match step(b - 1) {
                Some(s) if even(s) => end = b + 1,
                Some(s) if s < 0 || s * 2 > every * 5 + 2 => break,
                _ => {
                    odd += 1;
                    if odd * 10 > (b - a).max(LEAST) {
                        break;
                    }
                }
            }
            b += 1
        }
        if at[a].is_some() && end - a >= LEAST {
            out.push((a, end));
            a = end
        } else {
            a += 1
        }
    }
    out
}
/// Runs of photographs among new items that were taken at equal intervals.
pub fn lapses(items: &[MediaItem]) -> Vec<Lapse> {
    let stills: HashMap<PathBuf, &MediaItem> = items.iter().filter(|m| m.info.is_still()).map(|m| (PathBuf::from(&m.path), m)).collect();
    let mut files: Vec<PathBuf> = stills.keys().cloned().collect();
    files.sort();
    let mut out = vec![];
    for r in pn_media::runs(&files) {
        if r.len() < LEAST || pn_media::is_film(&r[0]) {
            continue;
        }
        let at: Vec<Option<i64>> = r.iter().map(|f| stills[f].info.meta.get("date").and_then(|d| seconds(d))).collect();
        let size = |f: &PathBuf| stills[f].info.video.first().map(|v| (v.width, v.height));
        let sizes: Vec<_> = r.iter().map(size).collect();
        for (a, b) in stretches(&at, &sizes) {
            let known: Vec<i64> = at[a..b].iter().flatten().copied().collect();
            let span = (known[known.len() - 1] - known[0]) as f64 / (b - a - 1) as f64;
            out.push(Lapse {
                first: r[a].to_string_lossy().into_owned(),
                last: r[b - 1].to_string_lossy().into_owned(),
                count: b - a,
                interval_s: (span * 100.0).round() / 100.0,
                one_clip: false,
                files: r[a..b].to_vec(),
            });
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates() {
        let d = |s| seconds(s).unwrap();
        assert_eq!(d("2026:03:01 00:00:00") - d("2026:02:28 23:59:50"), 10);
        assert_eq!(d("2024:03:01 00:00:00") - d("2024:02:28 23:59:50"), 86_410);
        assert_eq!(d("2027:01:01 00:00:01") - d("2026:12:31 23:59:59"), 2);
        assert!(seconds("").is_none() && seconds("2026:13:01 00:00:00").is_none() && seconds("yesterday").is_none());
    }
    fn photo(i: usize, date: &str) -> MediaItem {
        let mut m = MediaItem { path: format!("/a/DSC_{i:04}.NEF"), ..Default::default() };
        m.info.video.push(VideoStream { codec: "image".into(), frames: 1, width: 6048, height: 4032, ..Default::default() });
        m.info.meta.insert("date".into(), date.into());
        m
    }
    #[test]
    fn a_time_lapse_is_noticed_and_an_evening_is_not() {
        let at = |s: i64| format!("2026:09:03 06:{:02}:{:02}", s / 60, s % 60);
        let lapse: Vec<MediaItem> = (0..60).map(|i| photo(i + 1, &at(i as i64 * 5 + (i as i64 % 7 == 3) as i64))).collect();
        let l = lapses(&lapse);
        assert_eq!(l.len(), 1, "{l:?}");
        assert!(l[0].count == 60 && (l[0].interval_s - 5.0).abs() < 0.1 && l[0].first.ends_with("DSC_0001.NEF") && l[0].last.ends_with("DSC_0060.NEF"));
        // what the camera took before and behind it has the next numbers and is no part of it; a missed exposure is
        let mut day: Vec<MediaItem> = (0..30).map(|i| photo(i + 1, &at(i as i64 * i as i64))).collect();
        day.extend((0..200).filter(|i| *i != 77).map(|i| photo(i + 31 - (i > 77) as usize, &at(1200 + i as i64 * 5))));
        day.extend((0..20).map(|i| photo(i + 230, &at(3000 + (i as i64 * 37) % 400))));
        let l = lapses(&day);
        assert_eq!(l.iter().map(|l| (l.first.clone(), l.last.clone(), l.count)).collect::<Vec<_>>(), [("/a/DSC_0031.NEF".to_string(), "/a/DSC_0229.NEF".to_string(), 199)]);
        // photographs of somebody walking around
        let walk: Vec<MediaItem> = (0..60).map(|i| photo(i + 1, &at((i * i) as i64 / 2))).collect();
        assert!(lapses(&walk).is_empty());
        // a burst
        let burst: Vec<MediaItem> = (0..60).map(|i| photo(i + 1, &at(i as i64 / 10))).collect();
        assert!(lapses(&burst).is_empty());
        assert!(lapses(&lapse[..20]).is_empty());
    }
    #[test]
    fn what_becomes_a_clip() {
        let f = |n: String| PathBuf::from(format!("/a/{n}"));
        let mut v: Vec<PathBuf> = (1..=30).map(|i| f(format!("DSC_{i:04}.NEF"))).collect();
        v.extend((1..=30).filter(|i| *i != 17).map(|i| f(format!("shot.{i:04}.exr"))));
        v.push(f("clip.mov".into()));
        let shape = |how: Numbers| gather(v.clone(), &HashSet::new(), how).take.into_iter().map(|x| x.1.numbered).fold((0, 0, 0), |a, n| match n {
            Numbered::Auto => (a.0 + 1, a.1, a.2),
            Numbered::Single => (a.0, a.1 + 1, a.2),
            Numbered::Run => (a.0, a.1, a.2 + 1),
        });
        assert_eq!(shape(Numbers::default()), (31, 0, 1));
        assert_eq!(shape(Numbers { runs: Numbered::Run, ..Default::default() }), (1, 0, 2));
        assert_eq!(shape(Numbers { runs: Numbered::Single, ..Default::default() }), (0, 60, 0));
    }
}
