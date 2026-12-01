//! Marker EDL as DaVinci Resolve writes it: one event per marker, then ` |C:ResolveColorBlue |M:name |D:frames`, the note before the first bar.
use crate::build::Import;
use crate::clock::{Clock, can_drop, parse_label};
use crate::notes::Notes;
use crate::{labels, text};
use pn_base::*;
use pn_model::*;

pub(crate) fn write_markers(s: &Sequence, notes: &mut Notes) -> String {
    let clock = Clock::of(s);
    let mut list: Vec<(i64, &Marker)> = s.markers.iter().map(|m| (s.rate.to_frame_round(m.t), m)).collect();
    for t in s.tracks() {
        for c in &t.clips {
            for m in &c.markers {
                notes.approximated("clip markers: they become timeline markers", crate::walk::place(s, t, c));
                list.push((s.rate.to_frame_round(c.start + m.t - c.key_origin), m));
            }
        }
    }
    list.sort_by_key(|m| m.0);
    let mut out = vec![
        format!("TITLE: {}", clean(&s.name)),
        format!("FCM: {}", if clock.drop { "DROP FRAME" } else { "NON-DROP FRAME" }),
        String::new(),
    ];
    for (i, (at, m)) in list.into_iter().enumerate() {
        let frames = s.rate.to_frame_round(m.dur).max(1);
        let (a, b) = (clock.label(at), clock.label(at + 1));
        out.push(format!("{:03}  001      V     C        {a} {b} {a} {b}  ", i + 1));
        if m.chapter.is_some() {
            notes.approximated("chapters: they are written as markers", m.title());
        }
        let color = labels::resolve(m.color).unwrap_or("Blue");
        if m.color == LabelColor::None {
            notes.approximated("markers without a color: written as blue", &m.name);
        }
        out.push(format!("{} |C:ResolveColor{color} |M:{} |D:{frames}", clean(&m.note), clean(&m.name)));
        out.push(String::new());
    }
    out.join("\r\n") + "\r\n"
}
fn clean(s: &str) -> String {
    s.replace(['\n', '\r', '\t'], " ").replace('|', "/")
}

/// Markers with times from the start of the timeline.
pub(crate) fn read_markers(bytes: &[u8], s: &Sequence, imp: &mut Import) -> Result<Vec<Marker>> {
    let (rate, start) = (s.rate, s.rate.to_frame_round(s.start_tc));
    let text = text::decode(bytes, imp.opts.encoding)?.text;
    let mut out: Vec<Marker> = vec![];
    let mut drop = false;
    let mut at: Option<i64> = None;
    for (i, line) in text::lines(&text).into_iter().enumerate() {
        if let Some(m) = line.trim().to_ascii_uppercase().strip_prefix("FCM:") {
            drop = !m.contains("NON") && can_drop(rate);
        } else if let Some(bar) = line.find("|C:") {
            let Some(frame) = at.take() else { continue };
            let mut m = Marker { t: rate.from_frame(frame), note: line[..bar].trim().into(), ..Default::default() };
            for field in line[bar..].split('|') {
                match field.trim_end().split_once(':') {
                    Some(("C", c)) => {
                        m.color = labels::from_resolve(c.trim().strip_prefix("ResolveColor").unwrap_or(c)).unwrap_or_default()
                    }
                    Some(("M", n)) => m.name = n.trim().into(),
                    // one frame is how the format writes no duration
                    Some(("D", d)) => {
                        m.dur = d
                            .trim()
                            .parse::<i64>()
                            .ok()
                            .filter(|d| (2..1_000_000_000).contains(d))
                            .map_or(Time::ZERO, |d| rate.from_frame(d))
                    }
                    _ => {}
                }
            }
            out.push(m);
        } else {
            let w: Vec<&str> = line.split_whitespace().collect();
            if w.len() >= 8 && w[0].bytes().all(|b| b.is_ascii_digit()) {
                let label = w[w.len() - 2];
                match parse_label(rate, label, drop).map(|n| n - start) {
                    Some(n) if n >= 0 => at = Some(n),
                    _ => imp.notes.dropped("markers outside the timeline or with a wrong timecode", format!("line {}: {label}", i + 1)),
                }
            }
        }
    }
    Ok(out)
}
