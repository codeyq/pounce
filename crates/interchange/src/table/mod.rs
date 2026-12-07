//! Lists in comma or tab separated text (RFC 4180) and Avid logs. Columns are found by name, so lists of other applications read as well.
mod ale;
mod clips;
mod markers;
mod shots;
pub(crate) use ale::{heading as ale_head, read as read_ale, write as write_ale};
pub(crate) use clips::{read as read_clips, write as write_clips};
pub(crate) use markers::{read as read_markers, write as write_markers};
pub(crate) use shots::write as write_shots;

use crate::clock::parse_label;
use crate::exact::bounded;
use crate::notes::Notes;
use crate::subtitle::parse_clock;
use crate::text::{self, Encoding};
use pn_base::*;

const MAX_ROWS: usize = 500_000;
const MAX_COLUMNS: usize = 1000;

#[derive(Debug, Default)]
pub(crate) struct Sheet {
    /// Names as written.
    names: Vec<String>,
    rows: Vec<Row>,
}
#[derive(Debug, Default)]
pub(crate) struct Row {
    line: usize,
    cells: Vec<String>,
}
pub(crate) fn cells(bytes: &[u8], stated: Option<Encoding>) -> Result<Vec<Vec<String>>> {
    let s = Sheet::read(bytes, stated, &mut Notes::default())?;
    Ok(std::iter::once(s.names).chain(s.rows.into_iter().map(|r| r.cells)).collect())
}
impl Row {
    /// Trimmed cell, "" when the column or the cell is missing.
    fn get(&self, column: Option<usize>) -> &str {
        column.and_then(|c| self.cells.get(c)).map_or("", |c| c.trim())
    }
    fn at(&self) -> String {
        format!("line {}", self.line)
    }
}
impl Sheet {
    pub fn read(bytes: &[u8], encoding: Option<Encoding>, notes: &mut Notes) -> Result<Sheet> {
        let t = text::decode(bytes, encoding)?;
        if t.read.guessed() {
            notes.assumed("text encoding", t.read.said());
        }
        let (sep, body) = separator(&t.text);
        let mut rows = split(body, sep)?;
        rows.retain(|r| r.cells.iter().any(|c| !c.trim().is_empty()));
        ensure!(!rows.is_empty(), "the list is empty");
        ensure!(rows.len() <= MAX_ROWS, "more than {MAX_ROWS} rows");
        let names = rows.remove(0).cells.into_iter().map(|c| c.trim().to_string()).collect();
        Ok(Sheet { names, rows })
    }
    /// The column with the first of these names that the list has.
    fn column(&self, names: &[&str]) -> Option<usize> {
        names.iter().find_map(|n| self.names.iter().position(|c| same(c, n)))
    }
    /// Reports columns with content that nobody asked for.
    fn report_rest(&self, used: &[Option<usize>], notes: &mut Notes) {
        for (i, name) in self.names.iter().enumerate().filter(|(i, n)| !used.contains(&Some(*i)) && !n.is_empty()) {
            let n = self.rows.iter().filter(|r| !r.get(Some(i)).is_empty()).count();
            if n > 0 {
                notes.add_many(crate::Outcome::Dropped, &format!("column '{name}'"), n, "");
            }
        }
    }
}
/// Names match without regard to case, spaces and underscores.
fn same(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.chars().filter(|c| !c.is_whitespace() && !"_-.".contains(*c)).flat_map(char::to_lowercase).collect::<String>();
    norm(a) == norm(b)
}
/// The separator of a list and where it begins; Excel may name it in a first line "sep=;".
fn separator(text: &str) -> (char, &str) {
    let first = text::lines(text).into_iter().find(|l| !l.trim().is_empty()).unwrap_or("");
    if let Some(c) = first.strip_prefix("sep=").and_then(|s| s.chars().next()) {
        return (c, text.trim_start().get(first.len()..).unwrap_or(""));
    }
    let mut quoted = false;
    let mut count = [0; 3];
    for c in first.chars() {
        quoted ^= c == '"';
        if let Some(i) = [',', '\t', ';'].iter().position(|s| *s == c && !quoted) {
            count[i] += 1;
        }
    }
    let best = (0..3).max_by_key(|i| (count[*i], std::cmp::Reverse(*i))).unwrap_or(0);
    ([',', '\t', ';'][best], text)
}
fn split(text: &str, sep: char) -> Result<Vec<Row>> {
    let mut rows = vec![];
    let mut row = Row { line: 1, cells: vec![] };
    let (mut cell, mut line, mut was_quoted) = (String::new(), 1, false);
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        if c == '"' && cell.is_empty() && !was_quoted {
            was_quoted = true;
            let opened = line;
            loop {
                match it.next() {
                    Some('"') if it.next_if_eq(&'"').is_some() => cell.push('"'),
                    Some('"') => break,
                    Some(x) => {
                        line += (x == '\n') as usize;
                        cell.push(x);
                    }
                    None => bail!("the quote opened in line {opened} is never closed"),
                }
            }
        } else if c == sep {
            row.cells.push(std::mem::take(&mut cell));
            was_quoted = false;
            ensure!(row.cells.len() <= MAX_COLUMNS, "more than {MAX_COLUMNS} columns in line {line}");
        } else if c == '\n' || c == '\r' {
            if c == '\r' {
                it.next_if_eq(&'\n');
            }
            line += 1;
            row.cells.push(std::mem::take(&mut cell));
            was_quoted = false;
            rows.push(std::mem::replace(&mut row, Row { line, cells: vec![] }));
        } else {
            cell.push(c);
        }
    }
    if !cell.is_empty() || !row.cells.is_empty() {
        row.cells.push(cell);
        rows.push(row);
    }
    Ok(rows)
}

/// Text of a list under construction.
pub(crate) struct Lines {
    sep: char,
    out: String,
}
impl Lines {
    pub fn new(tabs: bool) -> Self {
        Lines { sep: if tabs { '\t' } else { ',' }, out: String::new() }
    }
    pub fn row<S: AsRef<str>>(&mut self, cells: impl IntoIterator<Item = S>) {
        for (i, c) in cells.into_iter().enumerate() {
            let c = c.as_ref();
            if i > 0 {
                self.out.push(self.sep);
            }
            if c.contains([self.sep, '"', '\n', '\r']) || c.trim() != c {
                self.out.push_str(&format!("\"{}\"", c.replace('"', "\"\"")));
            } else {
                self.out.push_str(c);
            }
        }
        self.out.push_str("\r\n");
    }
    pub fn text(self) -> String {
        self.out
    }
}

/// What a cell says about a moment.
#[derive(Copy, Clone, Debug, PartialEq)]
enum Stamp {
    /// Frame of a timecode.
    Label(i64),
    /// Clock time or seconds.
    Clock(Time),
}
/// "01:00:00:12", "00:01:02.500", "62.5", "12f".
fn stamp(s: &str, rate: FrameRate, drop: bool) -> Option<Stamp> {
    if s.matches([':', ';']).count() == 3 {
        return parse_label(rate, s, drop).map(Stamp::Label);
    }
    if let Some(n) = s.strip_suffix(['f', 'F']).and_then(|n| n.trim().parse::<i64>().ok()) {
        return crate::exact::frame_time(rate, n).map(Stamp::Clock);
    }
    parse_clock(s.strip_suffix(['s', 'S']).unwrap_or(s)).map(Stamp::Clock)
}
/// A length; timecodes count from zero.
fn length(s: &str, rate: FrameRate, drop: bool) -> Option<Time> {
    match stamp(s, rate, drop)? {
        Stamp::Label(n) => bounded(rate.from_frame(n).0 as i128),
        Stamp::Clock(t) => Some(t),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cells(s: &str) -> Vec<Vec<String>> {
        let (sep, body) = separator(s);
        split(body, sep).unwrap().into_iter().map(|r| r.cells).collect()
    }
    #[test]
    fn quoting() {
        assert_eq!(cells("a,\"b, \"\"c\"\"\",d\r\n1,\"two\nlines\",\r\n"), [["a", "b, \"c\"", "d"], ["1", "two\nlines", ""]]);
        assert_eq!(cells("a;b;c\n1,5;2;3"), [["a", "b", "c"], ["1,5", "2", "3"]]);
        assert_eq!(cells("sep=|\na|b\r1|2"), [vec![""], vec!["a", "b"], vec!["1", "2"]]);
        assert_eq!(cells("5\" disk,x"), [["5\" disk", "x"]]);
        assert!(split("a,\"b", ',').unwrap_err().to_string().contains("line 1"));
        let mut l = Lines::new(false);
        l.row(["plain", "a,b", "q\"q", " space", "two\nlines", ""]);
        assert_eq!(cells(&l.text())[0], ["plain", "a,b", "q\"q", " space", "two\nlines", ""]);
    }
    #[test]
    fn stamps() {
        let r = FrameRate::new(25, 1);
        for (s, want) in [
            ("01:00:00:12", Some(Stamp::Label(90_012))),
            ("00:01:02.5", Some(Stamp::Clock(Time::from_scale(625, 10)))),
            ("1:02", Some(Stamp::Clock(Time::SECOND * 62))),
            ("62.5", Some(Stamp::Clock(Time::from_scale(625, 10)))),
            ("50f", Some(Stamp::Clock(Time::SECOND * 2))),
            ("2 s", Some(Stamp::Clock(Time::SECOND * 2))),
            ("00:00:00:25", None),
            ("later", None),
            ("", None),
        ] {
            assert_eq!(stamp(s, r, false), want, "{s}");
        }
        assert!(same("Source In", "source_in") && same("Dur.", "DUR") && !same("In", "Out"));
    }
}
