//! Shot lists for people: the picture clips in the order they appear, with what is known about their media.
use super::Lines;
use super::clips::source;
use crate::clock::Clock;
use crate::exact::percent;
use crate::labels;
use crate::notes::Notes;
use crate::walk::place;
use pn_model::*;

const HEAD: [&str; 23] = [
    "Shot",
    "Name",
    "Track",
    "Record In",
    "Record Out",
    "Frames",
    "Seconds",
    "Source In",
    "Source Out",
    "Speed",
    "Media",
    "Reel",
    "Camera",
    "Lens",
    "ISO",
    "Shutter",
    "Date",
    "Size",
    "Rate",
    "Codec",
    "Label",
    "Note",
    "Path",
];
pub(crate) fn write(p: &Project, s: &Sequence, tabs: bool, notes: &mut Notes) -> String {
    let clock = Clock::of(s);
    let mut list: Vec<(&Track, &Clip)> =
        s.video.iter().flat_map(|t| t.clips.iter().map(move |c| (&**t, &**c))).filter(|(_, c)| c.kind != ClipKind::Adjustment).collect();
    list.sort_by_key(|(_, c)| c.start);
    let hidden = list.iter().filter(|(t, c)| t.muted || !c.enabled).count();
    if hidden > 0 {
        notes.add_many(crate::Outcome::Dropped, "disabled and hidden clips", hidden, &s.name);
    }
    list.retain(|(t, c)| !t.muted && c.enabled);
    let mut out = Lines::new(tabs);
    out.row(HEAD);
    for (i, (t, c)) in list.into_iter().enumerate() {
        let m = p.media_item(c.media).filter(|_| c.kind == ClipKind::Media);
        let meta = |k: &str| m.and_then(|m| m.info.meta.get(k)).map_or("", String::as_str);
        let (a, b) = (s.rate.to_frame_round(c.start), s.rate.to_frame_round(c.end()));
        let (src_in, src_out) =
            if m.is_some() { source(c, m.map(|m| &m.info), s.rate, &place(s, t, c), notes) } else { Default::default() };
        let v = m.and_then(|m| m.info.video.first());
        let ramp = c.remap.len() > 1 && !c.freeze;
        let speed = if c.freeze {
            0.0
        } else if c.reverse {
            -c.speed
        } else {
            c.speed
        };
        let row: [&str; 23] = [
            &(i + 1).to_string(),
            &c.name,
            &s.track_label(t.id),
            &clock.label(a),
            &clock.label(b),
            &(b - a).to_string(),
            &format!("{:.3}", c.dur.secs()),
            &src_in,
            &src_out,
            &if ramp { "ramp".to_string() } else { format!("{}%", percent(speed)) },
            m.map_or("", |m| &m.name),
            m.map_or("", |m| &m.info.reel),
            meta("camera.model"),
            meta("lens"),
            meta("iso"),
            meta("shutter"),
            meta("date"),
            &v.map_or(String::new(), |v| format!("{}x{}", v.width, v.height)),
            &v.map_or(String::new(), |v| v.rate.to_string()),
            v.map_or("", |v| &v.codec),
            if c.label == LabelColor::None { "" } else { labels::id(c.label) },
            &c.note,
            m.map_or("", |m| &m.path),
        ];
        out.row(row);
    }
    out.text()
}
