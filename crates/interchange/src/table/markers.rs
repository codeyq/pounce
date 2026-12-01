//! Marker lists. Reads those of Premiere ("Marker Name", "Description", "In", …) and Resolve ("Record In", "Name", "Notes", "Color") too.
use super::{Lines, Sheet, Stamp, length, stamp};
use crate::build::Import;
use crate::clock::Clock;
use crate::labels;
use crate::notes::Notes;
use crate::walk::place;
use pn_base::*;
use pn_model::*;

const IN: &[&str] =
    &["In", "Start", "Record In", "Timecode", "Timecode In", "Time", "Position", "TC", "Begin", "入点", "开始", "时间码", "时间"];
const OUT: &[&str] = &["Out", "End", "Record Out", "Timecode Out", "出点", "结束"];
const DURATION: &[&str] = &["Duration", "Dur", "Length", "时长"];
const NAME: &[&str] = &["Marker Name", "Name", "Title", "Marker", "Label", "名称", "标记"];
const NOTE: &[&str] = &["Note", "Notes", "Description", "Comment", "Comments", "备注", "注释"];
const KEYWORDS: &[&str] = &["Keywords", "关键词"];
const COLOR: &[&str] = &["Color", "Colour", "Marker Color", "颜色"];

pub(crate) fn write(s: &Sequence, tabs: bool, notes: &mut Notes) -> String {
    let clock = Clock::of(s);
    let mut list: Vec<(Time, &Marker, String)> = s.markers.iter().map(|m| (m.t, m, String::new())).collect();
    for t in s.tracks() {
        for c in &t.clips {
            for m in &c.markers {
                notes.approximated("clip markers: they read back as timeline markers", place(s, t, c));
                list.push((c.start + m.t - c.key_origin, m, format!("{} {}", s.track_label(t.id), c.name)));
            }
        }
    }
    list.sort_by_key(|m| m.0);
    let mut out = Lines::new(tabs);
    out.row(["#", "Name", "Note", "Color", "In", "Out", "Duration", "Clip", "Keywords"]);
    for (i, (at, m, clip)) in list.into_iter().enumerate() {
        let (a, n) = (s.rate.to_frame_round(at), s.rate.to_frame_round(m.dur));
        if s.rate.snap(at) != at || s.rate.snap(m.dur) != m.dur {
            notes.approximated("markers between frames: moved to the nearest frame", &m.name);
        }
        if m.chapter.is_some() {
            notes.approximated("chapters: they are written as markers", m.title());
        }
        let color = if m.color == LabelColor::None { "" } else { labels::id(m.color) };
        out.row([
            &(i + 1).to_string(),
            &m.name,
            &m.note,
            color,
            &clock.label(a),
            &clock.label(a + n),
            &s.rate.timecode(n, clock.drop),
            &clip,
            &m.keywords.join(", "),
        ]);
    }
    out.text()
}
/// Markers with times from the start of the timeline.
pub(crate) fn read(bytes: &[u8], s: &Sequence, imp: &mut Import) -> Result<Vec<Marker>> {
    let sheet = Sheet::read(bytes, imp.opts.encoding, &mut imp.notes)?;
    let [at, end, dur, name, note, color, words] = [IN, OUT, DURATION, NAME, NOTE, COLOR, KEYWORDS].map(|n| sheet.column(n));
    ensure!(at.is_some(), "no column for the time of the markers: expected one of {}", IN.join(", "));
    sheet.report_rest(&[at, end, dur, name, note, color, words, sheet.column(&["#", "No", "Marker Type", "Clip"])], &mut imp.notes);
    let stamps: Vec<Option<Stamp>> = sheet.rows.iter().map(|r| stamp(r.get(at), s.rate, s.drop_frame)).collect();
    // timecodes of a list that ends before the timeline begins count from its first frame
    let first = s.rate.to_frame_round(s.start_tc);
    let labels: Vec<i64> = stamps.iter().flatten().filter_map(|s| if let Stamp::Label(n) = s { Some(*n) } else { None }).collect();
    let relative = first > 0 && !labels.is_empty() && labels.iter().all(|n| *n < first);
    if relative {
        imp.notes.assumed("timecodes before the start of the timeline count from its first frame", "");
    }
    let base = if relative { 0 } else { first };
    let time = |s0: Stamp| match s0 {
        Stamp::Label(n) => crate::exact::frame_time(s.rate, n - base).unwrap_or(Time(-1)),
        Stamp::Clock(t) => t,
    };
    let mut out = vec![];
    for (r, stamp_in) in sheet.rows.iter().zip(stamps) {
        let Some(t) = stamp_in.map(time).filter(|t| t.0 >= 0) else {
            imp.notes.dropped("markers with a time that is not one or before the timeline", format!("{}: {}", r.at(), r.get(at)));
            continue;
        };
        let until = stamp(r.get(end), s.rate, s.drop_frame).map(time).map(|e| e - t);
        let own = length(r.get(dur), s.rate, s.drop_frame).or(until).unwrap_or_default();
        if own.0 < 0 {
            imp.notes.repaired("markers that end before they start", r.at());
        }
        let label = labels::from_name(r.get(color));
        if label.is_none() {
            imp.notes.approximated("unknown colors: left out", r.get(color));
        }
        out.push(Marker {
            t,
            dur: own.max(Time::ZERO),
            name: r.get(name).into(),
            note: r.get(note).into(),
            color: label.unwrap_or_default(),
            keywords: pn_model::edit::keywords_of(r.get(words).split([',', '，'])),
            ..Default::default()
        });
    }
    ensure!(!out.is_empty(), "the list has no marker with a usable time");
    Ok(out)
}
