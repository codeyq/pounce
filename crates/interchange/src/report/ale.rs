//! A list as an Avid log: name, tracks, start and end as every log has them, then the columns of the list under the names that logs use.
use super::Table;
use pn_base::*;
use std::collections::HashSet;

const ALWAYS: [&str; 4] = ["Name", "Tracks", "Start", "End"];
/// Columns whose name in a log is another one.
const NAMES: [(&str, &str); 6] = [("media", "Source File"), ("file", "Source File"), ("reel", "Tape"), ("note", "Comments"), ("notes", "Comments"), ("rate", "FPS")];

pub(super) fn write(t: &Table) -> Result<String> {
    let a = t.ale.as_ref().context("this list cannot be written as .ale: its rows are no recordings and no places in them (events, shots, markers and media are)")?;
    let mut taken: HashSet<&str> = ALWAYS.into();
    let mut heads = ALWAYS.to_vec();
    let mut columns = vec![];
    for (i, c) in t.columns.iter().enumerate() {
        // what is said of every row already
        if matches!(c.id, "name" | "track" | "in" | "out" | "start") {
            continue;
        }
        let name = NAMES.iter().find(|n| n.0 == c.id).map_or(c.en, |n| n.1);
        let name = if taken.contains(name) { c.en } else { name };
        taken.insert(name);
        heads.push(name);
        columns.push(i);
    }
    let mut s = String::from("Heading\r\n");
    a.head.iter().for_each(|(k, v)| s += &format!("{k}\t{v}\r\n"));
    s += &format!("\r\nColumn\r\n{}\r\n\r\nData\r\n", heads.join("\t"));
    let cell = |x: &str| x.replace("\r\n", " ").replace(['\t', '\n', '\r'], " ");
    for (row, always) in t.rows.iter().zip(&a.rows) {
        let all: Vec<String> = always.iter().chain(columns.iter().map(|i| &row[*i])).map(|x| cell(x)).collect();
        s += &(all.join("\t") + "\r\n");
    }
    Ok(s)
}
