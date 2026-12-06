//! The pairs of a Scenarist file: lines of them from a frame on, one pair for every frame of 29.97.
use crate::{Caption, Row, line21};
use std::collections::BTreeMap;

/// What a receiver shows of pairs that come at these frames: each caption from when it is seen until it is gone. Letters that are added to what is seen go on in the
/// same one; what is shown at once is another one, whatever its words are.
pub fn captions(lines: &[(i64, Vec<line21::Pair>)]) -> Vec<Caption> {
    let (mut r, mut turn) = (line21::Receiver::new(false), 0);
    let (mut out, mut now, mut since): (Vec<Caption>, Vec<Row>, i64) = (vec![], vec![], 0);
    // (a line that begins before the one above it is over waits: there is one pair a frame)
    let mut end = i64::MIN;
    let mut close = |now: &mut Vec<Row>, since: i64, to: i64| {
        let rows = std::mem::take(now);
        if !rows.is_empty() && to > since {
            out.push(Caption { from: since, to, rows });
        }
    };
    for (from, v) in lines {
        for (k, [a, b]) in v.iter().enumerate() {
            let at = (from + k as i64).max(end);
            r.feed(*a, *b);
            end = at + 1;
            // (letters alone change nothing that is seen but in captions that are written on the screen)
            let (rows, new) = (r.now(), std::mem::replace(&mut turn, r.turns) != r.turns);
            if rows == now && !new {
                continue;
            }
            let text = |v: &[Row]| v.iter().map(Row::text).collect::<Vec<_>>().join("\n");
            if new || now.is_empty() || !text(&rows).starts_with(&text(&now)) {
                close(&mut now, since, at);
                since = at;
            }
            now = rows;
        }
    }
    close(&mut now, since, end);
    out
}
/// Pairs that follow each other without a hole: from this frame on.
pub fn lines(v: &BTreeMap<i64, line21::Pair>) -> Vec<(i64, Vec<line21::Pair>)> {
    let mut out: Vec<(i64, Vec<line21::Pair>)> = vec![];
    for (at, p) in v {
        match out.last_mut() {
            Some((from, v)) if *from + v.len() as i64 == *at => v.push(*p),
            _ => out.push((*at, vec![*p])),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pairs(s: &str) -> Vec<line21::Pair> {
        s.split(' ').map(|w| u16::from_str_radix(w, 16).unwrap().to_be_bytes()).collect()
    }
    fn texts(v: &[(i64, Vec<line21::Pair>)]) -> Vec<(i64, i64, String)> {
        captions(v).iter().map(|c| (c.from, c.to, c.rows.iter().map(Row::text).collect::<Vec<_>>().join("/"))).collect()
    }
    /// Captions that roll up are a caption a line, from its first letter to the next one; letters that are written on the screen are one caption.
    #[test]
    fn captions_that_roll_and_that_are_painted() {
        let roll = [(0, pairs("9425 9425 94ad 94ad 9470 9470 cfce c580")), (40, pairs("94ad 94ad 9470 9470 d457 4f80")), (80, pairs("942c 942c"))];
        assert_eq!(texts(&roll), [(6, 40, "ONE".to_string()), (44, 80, "TWO".into())]);
        let paint = [(10, pairs("9429 9429 9470 9470 4845 4c4c cf80")), (60, pairs("942c 942c"))];
        assert_eq!(texts(&paint), [(14, 60, "HELLO".to_string())]);
    }
    /// A line that comes before the one above it has been sent waits for it: no caption is lost.
    #[test]
    fn lines_that_are_too_close() {
        let v = [(0, pairs("9420 9420 9470 9470 cfce c580 942f 942f")), (5, pairs("942c 942c 9420 9420 9470 9470 d457 4f80 942f 942f")), (40, pairs("942c 942c"))];
        assert_eq!(texts(&v), [(6, 8, "ONE".to_string()), (16, 40, "TWO".into())]);
    }
}
