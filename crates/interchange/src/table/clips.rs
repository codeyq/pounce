//! Clip lists: one row per clip, readable as a timeline again. Reads the edit index of Resolve too.
use super::{Lines, Row, Sheet, Stamp, stamp};
use crate::audit::{Feature, inventory};
use crate::build::{Draft, Import, TrackDraft, sane_rate};
use crate::clock::{Clock, can_drop, parse_label};
use crate::exact::{SPEEDS, from_percent, on_grid, percent};
use crate::labels;
use crate::media::{Source, Timing};
use crate::notes::{Notes, Outcome};
use crate::walk::place;
use pn_base::*;
use pn_model::*;
use std::collections::{BTreeMap, HashMap};

const CARRIED: &[Feature] = &[
    Feature::StartTimecode,
    Feature::AudioTracks,
    Feature::DisabledClips,
    Feature::ClipLabels,
    Feature::ClipNotes,
    Feature::Links,
    Feature::Titles,
    Feature::Subtitles,
    Feature::Streams,
    Feature::Speed,
    Feature::Reverse,
    Feature::Freeze,
];
const HEAD: [&str; 19] = [
    "#",
    "Name",
    "Track",
    "Kind",
    "Record In",
    "Record Out",
    "Source In",
    "Source Out",
    "Speed",
    "Enabled",
    "Link",
    "Media",
    "Reel",
    "Stream",
    "Label",
    "Note",
    "Path",
    "Rate",
    "Timeline Start",
];

pub(crate) fn write(p: &Project, s: &Sequence, tabs: bool, notes: &mut Notes) -> String {
    inventory(p, s, false).report(CARRIED, Outcome::Dropped, notes);
    let clock = Clock::of(s);
    let mut links: BTreeMap<Id, usize> = BTreeMap::new();
    let mut out = Lines::new(tabs);
    out.row(HEAD);
    let mut n = 0;
    for t in s.tracks() {
        for c in &t.clips {
            n += 1;
            let at = place(s, t, c);
            if c.has_source() && c.kind != ClipKind::Media {
                notes.approximated("nested timelines: only their place is in the list", &at);
            }
            let m = p.media_item(c.media).filter(|_| c.kind == ClipKind::Media);
            let (src_in, src_out) =
                if c.kind == ClipKind::Media { source(c, m.map(|m| &m.info), s.rate, &at, notes) } else { Default::default() };
            let next = links.len() + 1;
            let link = if c.link == 0 { String::new() } else { links.entry(c.link).or_insert(next).to_string() };
            let frame = |t: Time| s.rate.to_frame_round(t);
            let kind = serde_json::to_value(c.kind).ok().and_then(|k| k.as_str().map(str::to_string)).unwrap_or_default();
            let speed = if c.freeze {
                0.0
            } else if c.reverse {
                -c.speed
            } else {
                c.speed
            };
            // a title reads back from what it says
            let name = if c.kind == ClipKind::Title { c.gen_params.text("text") } else { &c.name };
            let row: [&str; 19] = [
                &n.to_string(),
                name,
                &s.track_label(t.id),
                &kind,
                &clock.label(frame(c.start)),
                &clock.label(frame(c.end())),
                &src_in,
                &src_out,
                &format!("{}%", percent(speed)),
                if c.enabled { "yes" } else { "no" },
                &link,
                m.map_or("", |m| &m.name),
                m.map_or("", |m| &m.info.reel),
                &if c.stream > 0 && c.stream != pn_model::ALL_STREAMS { (c.stream + 1).to_string() } else { String::new() },
                if c.label == LabelColor::None { "" } else { labels::id(c.label) },
                &c.note,
                m.map_or("", |m| &m.path),
                &String::from(s.rate),
                &clock.label(0),
            ];
            out.row(row);
        }
    }
    out.text()
}
/// Source timecode of the first frame and after the last, counted at the timeline rate.
pub(super) fn source(c: &Clip, info: Option<&MediaInfo>, rate: FrameRate, at: &str, notes: &mut Notes) -> (String, String) {
    let clock = info.map_or(Clock::new(rate, false, 0), |i| Clock::of_media(i, rate));
    let (a, b) = c.source_range();
    if info.and_then(|i| i.video.first()).is_some_and(|v| v.rate != rate && v.rate.num > 0) {
        notes.approximated("sources of another frame rate: their timecode is counted at the timeline rate", at);
    }
    if !on_grid(rate, a) {
        notes.approximated("source in points between frames: rounded", at);
    }
    let (a, b) = (rate.to_frame_round(a), rate.to_frame_round(b));
    (clock.label(a), clock.label(if c.freeze { a + 1 } else { b }))
}

const KNOWN: [&[&str]; 18] = [
    &["Name", "Clip Name", "EDL Clip Name", "Clip", "名称"],
    &["Track", "V", "Channel", "轨道"],
    &["Kind", "Type"],
    &["Record In", "Rec In", "Timeline In", "Timecode In", "入点"],
    &["Record Out", "Rec Out", "Timeline Out", "Timecode Out", "出点"],
    &["Source In", "Src In", "Source Start In"],
    &["Source Out", "Src Out"],
    &["Speed", "速度"],
    &["Enabled", "启用"],
    &["Link"],
    &["Media", "File Name", "Filename", "File", "Source File", "媒体"],
    &["Reel", "Reel Name", "Tape", "卷"],
    &["Stream"],
    &["Label", "Color", "Clip Color", "颜色"],
    &["Note", "Notes", "Comments", "Comment", "备注"],
    &["Path", "File Path", "Source File Path", "Full Path", "路径"],
    &["Rate", "FPS", "Frame Rate", "帧率"],
    &["Timeline Start"],
];
/// Cells of one row by what they mean.
struct Cells<'a> {
    row: &'a Row,
    columns: &'a [Option<usize>; 18],
}
impl<'a> Cells<'a> {
    fn get(&self, name: &str) -> &'a str {
        KNOWN.iter().position(|k| k[0] == name).map_or("", |i| self.row.get(self.columns[i]))
    }
}
pub(crate) fn read(bytes: &[u8], imp: &mut Import) -> Result<()> {
    let sheet = Sheet::read(bytes, imp.opts.encoding, &mut imp.notes)?;
    let columns = KNOWN.map(|k| sheet.column(k));
    sheet.report_rest(&[&columns[..], &[sheet.column(&["#", "No"])]].concat(), &mut imp.notes);
    let cells = |row| Cells { row, columns: &columns };
    ensure!(
        sheet.column(KNOWN[5]).is_some() || sheet.column(KNOWN[3]).is_some(),
        "no column for source or record times: expected Source In or Record In"
    );
    let stated = sheet.rows.iter().find_map(|r| FrameRate::parse(cells(r).get("Rate"))).filter(|r| sane_rate(*r));
    let rate = imp.opts.rate.or(stated).unwrap_or(imp.rate);
    if imp.opts.rate.or(stated).is_none() {
        imp.notes.assumed("the list states no frame rate", format!("{rate} fps"));
    }
    let drop = can_drop(rate) && sheet.rows.iter().any(|r| cells(r).get("Record In").contains(';'));
    // the timeline starts on the hour before the first clip, unless the list says where
    let records = |r| if let Some(Stamp::Label(n)) = stamp(cells(r).get("Record In"), rate, drop) { Some(n) } else { None };
    let first = sheet.rows.iter().filter_map(records).min().unwrap_or(0);
    let hour = parse_label(rate, "01:00:00:00", drop).unwrap_or(1).max(1);
    let start = sheet
        .rows
        .iter()
        .find_map(|r| parse_label(rate, cells(r).get("Timeline Start"), drop))
        .filter(|s| *s <= first)
        .unwrap_or(first / hour * hour);
    let mut r = Reader { rate, drop, start, at: HashMap::new(), bases: HashMap::new(), rows: vec![], imp };
    for row in &sheet.rows {
        r.row(&cells(row));
    }
    let Reader { rows, bases, imp, .. } = r;
    ensure!(!rows.is_empty(), "no row has usable times");
    let name = if imp.opts.name.is_empty() { "Clip list".to_string() } else { imp.opts.name.clone() };
    let mut d = Draft {
        main: true,
        seq: Sequence {
            name,
            rate,
            start_tc: rate.from_frame(start),
            drop_frame: drop,
            width: imp.size.0,
            height: imp.size.1,
            ..Default::default()
        },
        ..Default::default()
    };
    for Planned { track: (kind, n), mut clip, source } in rows {
        if let Some(mut s) = source {
            let base = bases.get(&key(&s)).copied().unwrap_or(0);
            s.start_tc = Some(base);
            clip.src_in -= rate.from_frame(base);
            s.uses(clip.src_in, clip.src_in + clip.source_span().max(rate.frame_dur()));
            clip.media = imp.source(s);
        }
        let list = if kind == TrackKind::Audio {
            &mut d.audio
        } else if kind == TrackKind::Video {
            &mut d.video
        } else {
            &mut d.subs
        };
        while list.len() < n {
            list.push(TrackDraft::new(kind, ""));
        }
        list[n - 1].clips.push(clip);
    }
    imp.draft(d);
    Ok(())
}
struct Planned {
    track: (TrackKind, usize),
    clip: Clip,
    source: Option<Source>,
}
struct Reader<'a, 'b> {
    rate: FrameRate,
    drop: bool,
    start: i64,
    /// Where the next clip without a record time goes, per track.
    at: HashMap<(TrackKind, usize), Time>,
    /// First source frame used, per source.
    bases: HashMap<String, i64>,
    rows: Vec<Planned>,
    imp: &'a mut Import<'b>,
}
impl Reader<'_, '_> {
    fn row(&mut self, c: &Cells) {
        let (rate, at) = (self.rate, c.row.at());
        let record = |s: &str| match stamp(s, rate, self.drop) {
            Some(Stamp::Label(n)) => crate::exact::frame_time(rate, n - self.start),
            Some(Stamp::Clock(t)) => Some(t),
            None => None,
        };
        // source times that are no timecodes count from the start of the file
        let src = |s: &str| match stamp(s, rate, s.contains(';')) {
            Some(Stamp::Label(n)) => Some(n),
            Some(Stamp::Clock(t)) => Some(rate.to_frame_round(t)),
            None => None,
        };
        let (src_in, src_out) = (src(c.get("Source In")), src(c.get("Source Out")));
        let track = track(c.get("Track"));
        let speed = speed(c.get("Speed"));
        if speed.is_none() {
            self.imp.notes.repaired("speeds that are not numbers: 100 %", format!("{at}: {}", c.get("Speed")));
        }
        let speed = speed.unwrap_or(1.0);
        let frames = src_in.zip(src_out).map(|(a, b)| b - a).filter(|n| *n > 0);
        let natural = frames.map(|n| rate.snap(rate.from_frame(n).mul_f64(if speed == 0.0 { 1.0 } else { 1.0 / speed.abs() })));
        let start =
            if c.get("Record In").is_empty() { Some(self.at.get(&track).copied().unwrap_or_default()) } else { record(c.get("Record In")) };
        let end = record(c.get("Record Out"));
        let dur = start.zip(end).map(|(a, b)| b - a).or(natural);
        let (Some(start), Some(dur)) = (start.filter(|s| s.0 >= 0), dur.filter(|d| d.0 > 0)) else {
            self.imp.notes.dropped("rows without a usable place and length", at);
            return;
        };
        self.at.insert(track, start + dur);
        let label = labels::from_name(c.get("Label"));
        if label.is_none() {
            self.imp.notes.approximated("unknown colors: left out", c.get("Label"));
        }
        let no = |s: &str| ["no", "false", "0", "off", "否"].contains(&s.to_lowercase().as_str());
        let mut clip = Clip {
            name: c.get("Name").into(),
            start,
            dur,
            enabled: !no(c.get("Enabled")),
            label: label.unwrap_or_default(),
            note: c.get("Note").into(),
            ..Default::default()
        };
        clip.link = c.get("Link").parse().unwrap_or(0);
        clip.stream = c.get("Stream").parse::<u32>().map_or(0, |s| s.clamp(1, 64) - 1);
        let kind = c.get("Kind").to_lowercase();
        if track.0 == TrackKind::Subtitle || kind == "title" {
            clip.kind = ClipKind::Title;
            clip.gen_params.set_text("text", &clip.name);
            self.rows.push(Planned { track, clip, source: None });
            return;
        }
        if ["generator", "adjustment", "compound", "multicam"].contains(&kind.as_str()) {
            self.imp.notes.dropped(&format!("rows of kind '{kind}'"), at);
            return;
        }
        (clip.freeze, clip.speed, clip.reverse) = (speed == 0.0, if speed == 0.0 { 1.0 } else { speed.abs() }, speed < 0.0);
        let first = src_in.unwrap_or(0);
        clip.src_in = rate.from_frame(first);
        let path = c.get("Path");
        let path = crate::url::to_path(path, self.imp.opts.base_dir.as_deref()).filter(|p| p.starts_with('/')).unwrap_or_default();
        let mut s = Source {
            path,
            name: c.get("Media").into(),
            reel: c.get("Reel").into(),
            timing: Timing::Timecode,
            tc_rate: Some(rate),
            rate: Some(rate),
            drop: c.get("Source In").contains(';'),
            ..Default::default()
        };
        if s.name.is_empty() && s.path.is_empty() {
            s.name = if clip.name.is_empty() { at } else { clip.name.clone() };
        }
        if clip.name.is_empty() {
            clip.name = if s.name.is_empty() { file_name(&s.path).into() } else { s.name.clone() };
        }
        if track.0 == TrackKind::Audio {
            s.audio_streams = clip.stream + 1;
        } else {
            s.video_streams = clip.stream + 1;
        }
        let base = self.bases.entry(key(&s)).or_insert(first);
        *base = (*base).min(first);
        self.rows.push(Planned { track, clip, source: Some(s) });
    }
}
fn key(s: &Source) -> String {
    if s.path.is_empty() { format!("{}\n{}", s.name, s.reel) } else { s.path.clone() }
}
/// "V2", "A1", "S1", "2"; V1 without a name.
fn track(s: &str) -> (TrackKind, usize) {
    let number = s.trim_start_matches(|c: char| !c.is_ascii_digit()).parse::<usize>().unwrap_or(1).clamp(1, 64);
    let kind = match s.chars().next().map(|c| c.to_ascii_uppercase()) {
        Some('A') => TrackKind::Audio,
        Some('S') => TrackKind::Subtitle,
        _ => TrackKind::Video,
    };
    (kind, number)
}
/// "200%", "200", "-50 %"; 0 = freeze.
fn speed(s: &str) -> Option<f64> {
    if s.is_empty() {
        return Some(1.0);
    }
    let v = from_percent(s.trim_end_matches('%').trim())?;
    (v == 0.0 || SPEEDS.contains(&v.abs())).then_some(v)
}
