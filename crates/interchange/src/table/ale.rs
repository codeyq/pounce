//! Avid Log Exchange: media with their metadata. Known columns have names of their own in Pounce, the others keep theirs.
use super::same;
use crate::build::{Import, sane_rate};
use crate::clock::{can_drop, parse_label};
use crate::media::Source;
use crate::notes::Notes;
use crate::{ImportReport, text, walk};
use pn_base::*;
use pn_model::*;
use std::collections::{BTreeMap, BTreeSet};

/// Pounce's metadata key and the column; the first column is written.
const META: [(&str, &[&str]); 9] = [
    ("camera.model", &["Camera Model", "Camera Type"]),
    ("camera.make", &["Camera Manufacturer", "Manufacturer"]),
    ("lens", &["Lens", "Lens Type"]),
    ("iso", &["ISO", "EI", "ISO Sensitivity", "ASA"]),
    ("shutter", &["Shutter", "Shutter Angle", "Shutter Speed"]),
    ("date", &["Shoot Date", "Date", "Creation Date", "Date Recorded"]),
    ("scene", &["Scene"]),
    ("take", &["Take"]),
    ("shot", &["Shot"]),
];
const TAPE: &[&str] = &["Tape", "TapeID", "Tape ID", "Reel", "Reel Name", "Source Tape", "Camroll"];
const FILE: &[&str] = &["Source File", "Source File Name", "File Name", "Filename", "Source"];
const PATH: &[&str] = &["Source File Path", "Source Path", "File Path", "UNC", "Full Path"];
const COMMENT: &[&str] = &["Comments", "Comment", "Notes", "Description"];

pub(crate) fn write(p: &Project, s: &Sequence, notes: &mut Notes) -> String {
    let used: BTreeSet<Id> = walk::timelines(p, s.id)
        .iter()
        .flat_map(|s| s.tracks())
        .flat_map(|t| &t.clips)
        .filter(|c| c.kind == ClipKind::Media)
        .map(|c| c.media)
        .collect();
    let items: Vec<&MediaItem> = used.iter().filter_map(|id| p.media_item(*id)).map(|m| &**m).collect();
    let rate_of = |m: &MediaItem| m.info.tc_rate.or(m.info.video.first().map(|v| v.rate)).filter(|r| sane_rate(*r)).unwrap_or(s.rate);
    let known = |k: &str| META.iter().find(|m| m.0 == k).map_or(k, |m| m.1[0]).to_string();
    let columns: BTreeMap<String, String> = items.iter().flat_map(|m| m.info.meta.keys()).map(|k| (k.clone(), known(k))).collect();
    let mut head = vec!["Name", "Tracks", "Start", "End", "Duration", "FPS", "Tape", "Source File", "Source File Path", "Comments"];
    head.extend(columns.values().map(String::as_str));
    let lines = |l: Vec<(&str, String)>| l.iter().map(|(k, v)| format!("{k}\t{v}\r\n")).collect::<String>();
    let mut out = format!("Heading\r\n{}\r\nColumn\r\n{}\r\n\r\nData\r\n", lines(heading(s.rate, s.height, s.sample_rate)), head.join("\t"));
    for m in items {
        let rate = rate_of(m);
        let drop = m.info.drop_frame && can_drop(rate);
        let (start, n) = (m.info.start_tc.unwrap_or(0), rate.to_frame_round(m.info.duration));
        if rate.snap(m.info.duration) != m.info.duration {
            notes.approximated("media lengths between frames: rounded", &m.name);
        }
        if m.info.start_tc.is_none() {
            notes.assumed("media without timecode: written from 00:00:00:00", &m.name);
        }
        let channels: u32 = m.info.audio.iter().map(|a| a.channels.max(1)).sum();
        let tracks =
            format!("{}{}", if m.info.has_video() { "V" } else { "" }, (1..=channels.min(64)).map(|n| format!("A{n}")).collect::<String>());
        let mut row = vec![
            m.name.clone(),
            tracks,
            rate.timecode(start, drop),
            rate.timecode(start + n, drop),
            rate.timecode(n, drop),
            fps(rate),
            m.info.reel.clone(),
            file_name(&m.path).into(),
            m.path.clone(),
            m.notes.clone(),
        ];
        row.extend(columns.keys().map(|k| m.info.meta.get(k).cloned().unwrap_or_default()));
        for c in &mut row {
            if c.contains(['\t', '\n', '\r']) {
                notes.approximated("tabs and line ends in a value: written as spaces", &m.name);
                *c = c.replace("\r\n", " ").replace(['\t', '\n', '\r'], " ");
            }
        }
        out.push_str(&(row.join("\t") + "\r\n"));
    }
    out
}
/// The lines above the columns.
pub(crate) fn heading(rate: FrameRate, height: u32, sample_rate: u32) -> Vec<(&'static str, String)> {
    let format = match height {
        2160.. => "UHD",
        720 => "720",
        1080 => "1080",
        _ => "CUSTOM",
    };
    vec![("FIELD_DELIM", "TABS".into()), ("VIDEO_FORMAT", format.into()), ("AUDIO_FORMAT", format!("{}khz", sample_rate / 1000)), ("FPS", fps(rate))]
}
/// The way Avid writes rates.
fn fps(r: FrameRate) -> String {
    match (r.num, r.den) {
        (24000, 1001) => "23.976".into(),
        (30000, 1001) => "29.97".into(),
        (60000, 1001) => "59.94".into(),
        (n, 1) => n.to_string(),
        _ => r.to_string(),
    }
}
pub(crate) fn read(p: &mut Project, bytes: &[u8], mut imp: Import) -> Result<ImportReport> {
    let t = text::decode(bytes, imp.opts.encoding)?;
    if t.read.guessed() {
        imp.notes.assumed("text encoding", t.read.said());
    }
    let mut section = "";
    let (mut rate, mut sep) = (imp.opts.rate, '\t');
    let mut names: Vec<&str> = vec![];
    let mut rows: Vec<(usize, Vec<&str>)> = vec![];
    for (i, line) in text::lines(&t.text).into_iter().enumerate() {
        match line.trim() {
            "" => {}
            "Heading" | "Column" | "Data" => section = line.trim(),
            l if section == "Heading" => match l.split_once(['\t', ' ']).map(|(k, v)| (k.trim(), v.trim())) {
                Some(("FPS", v)) => rate = rate.or_else(|| FrameRate::parse(v).filter(|r| sane_rate(*r))),
                Some(("FIELD_DELIM", v)) if !v.eq_ignore_ascii_case("TABS") => sep = v.chars().next().unwrap_or('\t'),
                _ => {}
            },
            _ if section == "Column" && names.is_empty() => names = line.split(sep).map(str::trim).collect(),
            _ if section == "Data" => rows.push((i + 1, line.split(sep).collect())),
            l => imp.notes.dropped("lines outside of the sections", format!("line {}: {l}", i + 1)),
        }
    }
    ensure!(!names.is_empty(), "no Column section: this is not an Avid log");
    ensure!(!rows.is_empty(), "the log has no rows");
    let rate = rate.unwrap_or_else(|| {
        imp.notes.assumed("the log states no frame rate", format!("{} fps", imp.rate));
        imp.rate
    });
    let column = |list: &[&str]| list.iter().find_map(|n| names.iter().position(|c| same(c, n)));
    let [name, tracks, start, end, dur, own, tape, file, path, comment] =
        [&["Name"][..], &["Tracks"], &["Start"], &["End"], &["Duration"], &["FPS", "CFPS", "Frame Rate"], TAPE, FILE, PATH, COMMENT]
            .map(column);
    ensure!(name.or(file).is_some(), "no column Name or Source File");
    let taken = [name, tracks, start, end, dur, own, tape, file, path, comment];
    let mut handles = vec![];
    for (line, cells) in &rows {
        let get = |c: Option<usize>| c.and_then(|c| cells.get(c)).map_or("", |c| c.trim());
        let rate = FrameRate::parse(get(own)).filter(|r| sane_rate(*r)).unwrap_or(rate);
        let drop = can_drop(rate) && get(start).contains(';');
        let label = |c| parse_label(rate, get(c), drop);
        let (a, b) = (label(start), label(end));
        if a.is_none() && !get(start).is_empty() {
            imp.notes.dropped("timecodes that do not exist at their frame rate", format!("line {line}: {}", get(start)));
        }
        let frames = a.zip(b).map(|(a, b)| b - a).or(label(dur)).filter(|n| *n > 0);
        let path = crate::url::to_path(get(path), imp.opts.base_dir.as_deref()).filter(|p| p.starts_with('/')).unwrap_or_default();
        let title = if get(name).is_empty() { get(file) } else { get(name) };
        if title.is_empty() && path.is_empty() {
            imp.notes.dropped("rows without a name", format!("line {line}"));
            continue;
        }
        let mut item = MediaItem { name: title.into(), notes: get(comment).into(), ..Default::default() };
        for (i, n) in names.iter().enumerate().filter(|(i, n)| !taken.contains(&Some(*i)) && !n.is_empty()) {
            let key = META.iter().find(|m| m.1.iter().any(|c| same(c, n))).map_or(*n, |m| m.0);
            if !get(Some(i)).is_empty() {
                item.info.meta.insert(key.into(), get(Some(i)).into());
            }
        }
        let t = get(tracks).to_uppercase();
        let sound = t.matches('A').count().min(64) as u32;
        let s = Source {
            path,
            name: if get(file).is_empty() { title.into() } else { file_name(get(file)).into() },
            reel: get(tape).into(),
            start_tc: a,
            tc_rate: a.map(|_| rate),
            drop,
            duration: frames.and_then(|n| crate::exact::frame_time(rate, n)),
            rate: Some(rate),
            video_streams: (t.is_empty() || t.contains('V')) as u32,
            audio_streams: (sound > 0) as u32,
            channels: if sound > 0 { vec![sound] } else { vec![] },
            item: Some(item.clone()),
            ..Default::default()
        };
        handles.push((imp.source(s), item));
    }
    ensure!(!handles.is_empty(), "no row names a clip");
    let found = std::mem::take(&mut imp.sources).resolve(p, imp.opts, &mut imp.notes);
    let mut report = ImportReport::default();
    for (h, item) in handles {
        let Some(id) = found.get(h).map(|f| f.id).filter(|id| !found.created.contains(id)) else { continue };
        // what is known already stays
        let m = p.media_mut(id)?;
        let before = m.clone();
        for (k, v) in item.info.meta {
            m.info.meta.entry(k).or_insert(v);
        }
        if m.notes.is_empty() {
            m.notes = item.notes;
        }
        if *m != before && !report.media_updated.contains(&id) {
            report.media_updated.push(id);
        }
    }
    (report.media_created, report.unresolved) = (found.created, found.unresolved);
    report.warnings = imp.notes.into_vec();
    Ok(report)
}
