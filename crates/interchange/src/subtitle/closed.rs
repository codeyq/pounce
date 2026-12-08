//! Captions on the grid of closed captions (CEA-608 and CEA-708: 15 rows of 32 letters in the middle 80 % of the picture), and back. As files: Scenarist (SCC).
use super::parts::{Look, Rich, pieces, report_runs};
use super::{CARRIED_ANYWAY, Cue, CueList, report_speakers, report_style, set, set_f, value};
use crate::notes::Notes;
use crate::clock::Clock;
use crate::{Warning, clock, text};
use pn_base::*;
use pn_cea::stream::{SERVICES, Service, Stream};
use pn_cea::{COLOURS, COLS, Caption, Cell, ROWS, Row, line21, scc};

/// Where the grid begins, and how much of the picture it has.
const EDGE: f32 = 0.1;
const WIDE: f32 = 0.8;
/// Lines of a caption at most.
const LINES: usize = 4;
/// Line 21 has a pair for every frame of this.
pub(super) const NTSC: FrameRate = FrameRate { num: 30000, den: 1001 };
const HEAD: &str = "Scenarist_SCC V1.0";

/// Letters that are written otherwise.
const OTHERWISE: [(char, &str); 22] = [
    ('…', "..."), ('–', "-"), ('‐', "-"), ('‑', "-"), ('―', "—"), ('„', "“"), ('‟', "”"), ('‚', "‘"), ('‛', "’"), ('\u{2009}', " "), ('\u{202f}', " "), ('\u{3000}', " "), ('Œ', "OE"), ('œ', "oe"), ('Æ', "AE"), ('æ', "ae"),
    ('ÿ', "y"), ('Ý', "Y"), ('ý', "y"), ('♫', "♪"), ('♩', "♪"), ('`', "'"),
];
fn letters(c: char, missing: &mut Vec<char>) -> String {
    if c == '\t' {
        return " ".into();
    }
    if pn_cea::has(c) {
        return c.into();
    }
    if let Some(o) = OTHERWISE.iter().find(|o| o.0 == c) {
        return o.1.into();
    }
    if !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{feff}') {
        missing.push(c);
    }
    String::new()
}
/// The nearest of the colours that there are.
fn colour(c: &[f32; 4]) -> u8 {
    let far = |k: &[u8; 3]| (0..3).map(|i| (c[i] - k[i] as f32 / 255.0).powi(2)).sum::<f32>();
    (0..COLOURS.len()).min_by(|a, b| far(&COLOURS[*a]).total_cmp(&far(&COLOURS[*b]))).unwrap_or(0) as u8
}
/// Lines of 32 letters at most, broken at spaces.
fn broken(line: Vec<Cell>) -> Vec<Vec<Cell>> {
    let mut out = vec![];
    let mut rest = &line[..];
    while rest.len() > COLS {
        let cut = (1..=COLS).rev().find(|i| rest[*i].c == ' ').unwrap_or(COLS);
        out.push(rest[..cut].to_vec());
        rest = &rest[cut..];
        rest = &rest[rest.iter().take_while(|c| c.c == ' ').count()..];
    }
    out.push(rest.to_vec());
    out
}
/// The column of a line.
fn column(align: u8, x: f32, n: usize) -> usize {
    let x = (x - EDGE) / WIDE * COLS as f32;
    let at = match align {
        0 | 3 => (x + 1e-3).round(),
        2 => (x + 1e-3).round() - n as f32,
        _ => (x - n as f32 / 2.0 + 1e-3).floor(),
    };
    (at.max(0.0) as usize).min(COLS - n.min(COLS))
}
/// The row of the first of so many lines.
fn row(valign: u8, y: f32, n: usize) -> usize {
    let y = (y - EDGE) / WIDE * ROWS as f32;
    let at = match valign {
        0 => y.round(),
        1 => (y - n as f32 / 2.0).round(),
        _ => y.round() - n as f32,
    };
    (at.max(0.0) as usize).min(ROWS - n.min(ROWS))
}
/// Captions as both standards send them. `frame`: the frame of a time. An error: there is hardly a letter that they have.
fn captions(list: &CueList, frame: &dyn Fn(Time) -> i64, notes: &mut Notes) -> Result<Vec<Caption>> {
    report_style(list, &[&["italic", "color", "align", "valign", "position"][..], &CARRIED_ANYWAY].concat(), notes);
    report_runs(list, &["italic", "color", "underline"], notes);
    report_speakers(list, notes);
    let (mut out, mut all, mut gone): (Vec<Caption>, usize, Vec<char>) = (vec![], 0, vec![]);
    for c in &list.cues {
        let look = list.look(c);
        let at = || c.start.clock();
        let base = Cell { c: ' ', colour: colour(&value(&look, "color")), italic: value(&look, "italic")[0] > 0.5, underline: false };
        let mut rows: Vec<Vec<Cell>> = vec![vec![]];
        let mut missing = vec![];
        for (t, r) in pieces(c) {
            let own = Cell { colour: r.color.as_ref().map_or(base.colour, colour), italic: r.italic.unwrap_or(base.italic), underline: r.underline == Some(true), ..base };
            for ch in t.chars() {
                if ch == '\n' {
                    rows.push(vec![]);
                    continue;
                }
                all += !ch.is_whitespace() as usize;
                let sent = letters(ch, &mut missing);
                rows.last_mut().into_iter().for_each(|l| l.extend(sent.chars().map(|c| Cell { c, ..own })));
            }
        }
        if !missing.is_empty() {
            notes.dropped("letters that closed captions do not have", format!("{}: {}", at(), missing.iter().take(12).collect::<String>()));
            gone.extend(missing);
        }
        let before = rows.len();
        for r in &mut rows {
            while r.last().is_some_and(|c| c.blank()) {
                r.pop();
            }
        }
        let mut rows: Vec<Vec<Cell>> = rows.into_iter().flat_map(broken).filter(|r| !r.is_empty()).collect();
        if rows.len() > before {
            notes.approximated("lines of more than 32 letters: broken", at());
        }
        if rows.len() > LINES {
            notes.dropped("lines of a caption from the fifth on", at());
            rows.truncate(LINES);
        }
        if rows.is_empty() {
            continue;
        }
        let p = value(&look, "position");
        let (align, first) = (value(&look, "align")[0] as u8, row(value(&look, "valign")[0] as u8, p[1], rows.len()));
        let place = |(i, cells): (usize, Vec<Cell>)| Row { row: first + i, col: column(align, p[0], cells.len()), cells };
        out.push(Caption { from: frame(c.start), to: frame(c.end), rows: rows.into_iter().enumerate().map(place).collect() });
    }
    match strange(&gone, all) {
        Some(e) => bail!("{e}"),
        None => Ok(out),
    }
}
/// Half of the letters have no code.
fn strange(gone: &[char], all: usize) -> Option<String> {
    (!gone.is_empty() && gone.len() * 2 >= all).then(|| {
        format!(
            "closed captions (CEA-608, CEA-708) have Latin letters alone: '{}' cannot be written; choose a subtitle track in English, Spanish, French, German, Italian or Portuguese",
            gone.iter().take(8).collect::<String>()
        )
    })
}
/// The letters of a text as they are sent, without what is between them: what is read of closed captions says the same.
pub fn words(text: &str) -> String {
    text.chars().flat_map(|c| letters(c, &mut vec![]).chars().collect::<Vec<_>>()).filter(|c| c.is_alphanumeric()).collect()
}
/// Why a list cannot be closed captions, in words.
pub fn refused(list: &CueList) -> Option<String> {
    let mut gone = vec![];
    let all = list.cues.iter().flat_map(|c| c.text.chars()).filter(|c| !c.is_whitespace()).inspect(|c| drop(letters(*c, &mut gone))).count();
    strange(&gone, all)
}
/// What standing like this means: nothing where captions stand anyway, else an edge and a place.
fn place(rows: &[Row], style: &mut pn_model::ParamSet) {
    let n = rows.len();
    let first = rows.first().map_or(0, |r| r.row);
    let last = rows.last().map_or(0, |r| r.row);
    let usual = value(&Default::default(), "position");
    let fits = |align: u8, x: f32| rows.iter().all(|r| column(align, x, r.cells.len()) == r.col);
    let x_at = |c: f32| EDGE + WIDE * c / COLS as f32;
    let left = rows.iter().map(|r| r.col).min().unwrap_or(0);
    let right = rows.iter().map(|r| r.col + r.cells.len()).max().unwrap_or(0);
    // in the middle (a hair beside it where the file has it so), from the left, from the right, or in the middle of where they are
    let widest = rows.iter().max_by_key(|r| r.cells.len()).map_or(0.0, |r| r.col as f32 + r.cells.len() as f32 / 2.0);
    let ways = [(1u8, 0.5), (1, x_at(widest)), (1, x_at(widest + 0.25)), (0, x_at(left as f32)), (2, x_at(right as f32))];
    let near = |w: &&(u8, f32)| fits(w.0, w.1) && (w.0 != 1 || (w.1 - 0.5).abs() < 1.1 * WIDE / COLS as f32);
    let (align, x) = ways.iter().find(near).or_else(|| ways[1..].iter().find(|w| fits(w.0, w.1))).copied().unwrap_or((1, x_at(widest)));
    let (valign, y) = if row(2, usual[1], n) == first && last + 1 == first + n {
        (2, usual[1])
    } else if first < ROWS / 2 {
        (0, EDGE + WIDE * first as f32 / ROWS as f32)
    } else {
        (2, EDGE + WIDE * (last + 1) as f32 / ROWS as f32)
    };
    set_f(style, "align", align as f32);
    set_f(style, "valign", valign as f32);
    set(style, "position", [x, y, 0.0, 0.0]);
}
fn cue(c: &Caption, time: &dyn Fn(i64) -> Time) -> Cue {
    let mut out = Cue { start: time(c.from), end: time(c.to), ..Default::default() };
    let mut rich = Rich::default();
    for (i, r) in c.rows.iter().enumerate() {
        if i > 0 {
            rich.push("\n", &Look::default());
        }
        for x in &r.cells {
            let look = Look {
                italic: x.italic,
                underline: x.underline,
                color: (x.colour > 0).then(|| {
                    let k = COLOURS[x.colour as usize % COLOURS.len()].map(|v| v as f32 / 255.0);
                    [k[0], k[1], k[2], 1.0]
                }),
                ..Default::default()
            };
            rich.push(x.c.encode_utf8(&mut [0; 4]), &look);
        }
    }
    rich.finish(&mut out);
    place(&c.rows, &mut out.style);
    out
}

pub(super) fn read(s: &str, rate: Option<FrameRate>, list: &mut CueList, notes: &mut Notes) -> Result<()> {
    let lines = text::lines(s);
    ensure!(lines.first().is_some_and(|l| l.trim().starts_with("Scenarist_SCC")), "these are no Scenarist captions: the first line is not {HEAD}");
    let mut all: Vec<(i64, Vec<line21::Pair>)> = vec![];
    // (its frames are those of 29.97; a file that counts those of a film says it by nobody but the person who reads it)
    let counted = rate.filter(|r| r.nominal() < 30);
    for (n, l) in lines.iter().enumerate().skip(1).filter(|(_, l)| !l.trim().is_empty()) {
        let (label, codes) = l.trim().split_once(char::is_whitespace).unwrap_or((l, ""));
        let drop = label.contains([';', ',']);
        let Some(at) = clock::parse_label(counted.unwrap_or(NTSC), label, false) else {
            notes.dropped("lines without a time code", format!("line {}", n + 1));
            continue;
        };
        list.drop |= drop;
        let at = counted.map_or(at, |r| NTSC.to_frame_round(r.from_frame(at)));
        let mut pairs = vec![];
        for w in codes.split_whitespace() {
            match u16::from_str_radix(w, 16).ok().filter(|_| w.len() == 4) {
                Some(v) => pairs.push(v.to_be_bytes()),
                None => notes.dropped("codes that are none", format!("line {}: {}", n + 1, crate::notes::clip(w, 12))),
            }
        }
        all.push((at, pairs));
    }
    all.sort_by_key(|l| l.0);
    list.rate = NTSC;
    list.labels = Some((counted.unwrap_or(NTSC), list.drop));
    list.cues = scc::captions(&all).iter().map(|c| cue(c, &|f| NTSC.from_frame(f))).collect();
    Ok(())
}
/// `clock`: what its time code shows at the beginning of the list.
pub(super) fn write(list: &CueList, clock: Clock, notes: &mut Notes) -> Result<String> {
    let v = captions(list, &|t| NTSC.to_frame_round(t), notes)?;
    let (pairs, told) = line21::send(&v, Default::default(), &|f| f, &|s| s);
    report(&told, &v, NTSC, notes);
    let mut out = format!("{HEAD}\n\n");
    for (at, p) in scc::lines(&pairs) {
        let codes: Vec<String> = p.iter().map(|[a, b]| format!("{a:02x}{b:02x}")).collect();
        out.push_str(&format!("{}\t{}\n\n", NTSC.timecode(at + clock.start, clock.drop), codes.join(" ")));
    }
    Ok(out)
}
/// The captions of a movie: the first two lists as both standards send them. `frame`: the frame of the movie at a time.
pub fn stream(lists: &[CueList], rate: FrameRate, frame: &dyn Fn(Time) -> i64) -> Result<(Stream, Vec<Warning>)> {
    let mut notes = Notes::default();
    let mut v = vec![];
    for l in lists.iter().take(SERVICES) {
        v.push(Service { language: l.language.clone(), captions: captions(l, frame, &mut notes)? });
    }
    if let Some(l) = lists.get(SERVICES) {
        notes.dropped("subtitle tracks from the third on (closed captions hold two)", &l.language);
    }
    let (s, told) = Stream::new(&v, rate.nominal() as u32);
    for (t, v) in told.iter().zip(&v) {
        report(t, &v.captions, rate, &mut notes);
    }
    Ok((s, notes.into_vec()))
}
/// What could not be sent as it is said.
fn report(told: &pn_cea::Told, v: &[Caption], rate: FrameRate, notes: &mut Notes) {
    for (i, late) in &told.late {
        notes.approximated("captions that come later: there is no time to send them before", format!("{}: {late} frames", rate.from_frame(v[*i].from).clock()));
    }
    for i in &told.gone {
        notes.dropped("captions too short to be sent", rate.from_frame(v[*i].from).clock());
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A line without end (a damaged file): its pieces take the room of what is in them, not each that of the whole line.
    #[test]
    fn a_line_without_end_is_broken_in_its_own_room() {
        let cells = |s: &str| s.chars().map(|c| Cell { c, ..Default::default() }).collect::<Vec<_>>();
        let words = |v: &[Vec<Cell>]| v.iter().map(|r| r.iter().map(|c| c.c).collect::<String>()).collect::<Vec<_>>();
        let v = broken(cells(&"{\\an".repeat(5_000)));
        assert!(v.len() == 625 && v.iter().all(|r| r.len() == COLS && r.capacity() <= 2 * COLS), "{} {:?}", v.len(), v.iter().map(|r| r.capacity()).max());
        assert_eq!(words(&v).concat(), "{\\an".repeat(5_000));
        assert_eq!(words(&broken(cells("what is said here is longer   than a line of it"))), ["what is said here is longer  ", "than a line of it"]);
        assert_eq!(words(&broken(cells("short"))), ["short"]);
    }
}
