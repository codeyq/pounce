//! The plain line formats: SBV, LRC and text.
use super::{Cue, CueList, no_empty_lines, parse_clock, report_speakers, report_style};
use crate::notes::Notes;
use crate::text;
use pn_base::*;

// ---- SBV: "0:00:01.000,0:00:02.000", text, empty line
pub(super) fn read_sbv(s: &str, list: &mut CueList, notes: &mut Notes) {
    let lines = text::lines(s);
    let head = |l: &str| {
        l.split_once(',')
            .and_then(|(a, b)| Some((parse_clock(a).filter(|_| a.contains(':'))?, parse_clock(b).filter(|_| b.contains(':'))?)))
    };
    let heads: Vec<usize> = (0..lines.len()).filter(|i| head(lines[*i]).is_some()).collect();
    for (n, &at) in heads.iter().enumerate() {
        let next = heads.get(n + 1).copied().unwrap_or(lines.len());
        let Some((start, end)) = head(lines[at]) else { continue };
        let text = lines[at + 1..next].join("\n").trim().to_string();
        if text.is_empty() || end <= start {
            notes.dropped("captions without text or length", format!("line {}", at + 1));
            continue;
        }
        list.cues.push(Cue { start, end, text, ..Default::default() });
    }
    if let Some(i) = heads.first().copied().filter(|i| lines[..*i].iter().any(|l| !l.trim().is_empty())) {
        notes.dropped("text before the first caption", format!("line {i}"));
    }
}
pub(super) fn write_sbv(list: &CueList, notes: &mut Notes) -> String {
    report_style(list, &[], notes);
    super::parts::report_runs(list, &[], notes);
    report_speakers(list, notes);
    let clock = |t: Time| {
        let ms = t.to_scale(1000).max(0);
        format!("{}:{:02}:{:02}.{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
    };
    list.cues.iter().map(|c| format!("{},{}\n{}\n\n", clock(c.start), clock(c.end), no_empty_lines(&c.text, notes))).collect()
}

// ---- LRC: "[mm:ss.xx]line"; a line lasts until the next one
const LAST: Time = Time(FLICKS * 5);
pub(super) fn read_lrc(s: &str, list: &mut CueList, notes: &mut Notes) {
    let mut found: Vec<(Time, String)> = vec![];
    let (mut offset, mut length) = (Time::ZERO, None);
    for (i, line) in text::lines(s).into_iter().enumerate() {
        let mut rest = line.trim();
        let mut times = vec![];
        while let Some((tag, after)) = rest.strip_prefix('[').and_then(|r| r.split_once(']')) {
            match (parse_clock(tag).filter(|_| tag.contains(':')), tag.split_once(':')) {
                (Some(t), _) => times.push(t),
                (None, Some((key, v))) => match key.trim().to_ascii_lowercase().as_str() {
                    // a positive offset shows the lines earlier
                    "offset" => {
                        offset = v
                            .trim()
                            .parse::<i64>()
                            .ok()
                            .filter(|o| o.abs() < 100_000_000)
                            .map_or(Time::ZERO, |ms| Time::from_scale(-ms, 1000))
                    }
                    "ti" => list.title = v.trim().into(),
                    "la" => list.language = v.trim().into(),
                    "length" => length = parse_clock(v),
                    "ar" | "al" | "au" | "by" | "re" | "ve" | "lr" | "tool" => {
                        notes.dropped(&format!("LRC tag '{}'", key.trim()), v.trim())
                    }
                    _ => break,
                },
                _ => break,
            }
            rest = after;
        }
        if times.is_empty() {
            if !rest.is_empty() && !line.trim().starts_with('[') {
                notes.dropped("lines without a time", format!("line {}", i + 1));
            }
            continue;
        }
        let (text, words) = without_word_times(rest);
        if words {
            notes.dropped("times of single words", format!("line {}", i + 1));
        }
        found.extend(times.into_iter().map(|t| (t, text.clone())));
    }
    found.sort_by_key(|f| f.0);
    let next_after = |t: Time| found.get(found.partition_point(|f| f.0 <= t)).map(|f| f.0);
    for (t, text) in &found {
        let end = next_after(*t).unwrap_or(length.filter(|l| l > t).unwrap_or(*t + LAST));
        // an empty line ends the one before it
        if !text.is_empty() && end + offset > Time::ZERO {
            list.cues.push(Cue { start: (*t + offset).max(Time::ZERO), end: end + offset, text: text.clone(), ..Default::default() });
        }
    }
    if found.last().is_some_and(|l| !l.1.is_empty()) && length.is_none() {
        notes.assumed("the last line lasts five seconds", "");
    }
}
/// `<00:12.34>word` → `word`
fn without_word_times(s: &str) -> (String, bool) {
    let (mut out, mut rest, mut any) = (String::new(), s, false);
    while let Some(i) = rest.find('<') {
        let tag = super::tag(&rest[i + 1..], '>').filter(|t| t.contains(':') && parse_clock(t).is_some());
        out.push_str(&rest[..i]);
        match tag {
            Some(t) => {
                any = true;
                rest = &rest[i + t.len() + 2..];
            }
            None => {
                out.push('<');
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    (if any { out.split_whitespace().collect::<Vec<_>>().join(" ") } else { out.trim().to_string() }, any)
}
pub(super) fn write_lrc(list: &CueList, notes: &mut Notes) -> String {
    report_style(list, &[], notes);
    super::parts::report_runs(list, &[], notes);
    report_speakers(list, notes);
    let mut out = String::new();
    if !list.title.is_empty() {
        out.push_str(&format!("[ti:{}]\n", list.title.replace(['\n', ']'], " ")));
    }
    let clock = |t: Time| {
        let cs = t.to_scale(100).max(0);
        format!("[{:02}:{:02}.{:02}]", cs / 6000, cs / 100 % 60, cs % 100)
    };
    for (i, c) in list.cues.iter().enumerate() {
        if c.text.contains('\n') {
            notes.approximated("captions of several lines: joined", c.start.clock());
        }
        let next = list.cues.get(i + 1).map(|n| n.start);
        if next.is_some_and(|n| n < c.end) {
            notes.approximated("overlapping captions: each ends where the next begins", c.start.clock());
        }
        let text = c.text.split('\n').map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ");
        out.push_str(&format!("{}{text}\n", clock(c.start)));
        if next.is_none_or(|n| n > c.end) {
            out.push_str(&format!("{}\n", clock(c.end)));
        }
    }
    out
}
pub(super) fn write_text(list: &CueList, notes: &mut Notes) -> String {
    report_style(list, &[], notes);
    super::parts::report_runs(list, &[], notes);
    notes.dropped("caption times", "");
    list.cues.iter().map(|c| if c.speaker.is_empty() { format!("{}\n", c.text) } else { format!("{}: {}\n", c.speaker, c.text) }).collect()
}
