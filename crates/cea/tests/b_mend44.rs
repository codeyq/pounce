//! What is one caption and what is another, in both standards, and what of line 21 is none. Commands of CEA-708 as a broadcaster's encoder sends them.
use pn_cea::digital;
use pn_cea::line21::{Pair, Receiver, parity, text};
use pn_cea::{Row, scc};

fn pairs(s: &str) -> Vec<Pair> {
    s.split(' ').map(|w| u16::from_str_radix(w, 16).unwrap().to_be_bytes()).collect()
}
fn say(r: &mut Receiver, v: &[Pair]) {
    v.iter().for_each(|p| r.feed(parity(p[0]), parity(p[1])));
}
fn words(s: &str) -> Vec<Pair> {
    s.as_bytes().chunks(2).map(|c| [c[0], *c.get(1).unwrap_or(&0)]).collect()
}
/// Somebody says the same twice: two captions (FFmpeg reads two).
#[test]
fn the_same_words_again() {
    let no = |at: i64| (at, pairs("94ae 94ae 9420 9420 9470 9470 ceef ae80 942f 942f"));
    let got: Vec<_> = scc::captions(&[no(30), no(90), (150, pairs("942c 942c"))]).iter().map(|c| (c.from, c.to, c.rows.iter().map(Row::text).collect::<String>())).collect();
    assert_eq!(got, [(38, 98, "No.".to_string()), (98, 150, "No.".into())]);
}
/// Text comes between two lines that roll up: what is seen of them stays, and they go on.
#[test]
fn captions_that_roll_up_go_on_behind_text() {
    let mut r = Receiver::new(false);
    say(&mut r, &[[0x14, 0x25], [0x14, 0x25], [0x14, 0x2d], [0x14, 0x2d], [0x14, 0x70], [0x14, 0x70]]);
    say(&mut r, &words("ONE"));
    say(&mut r, &[[0x14, 0x2b], [0x14, 0x2b], [0x14, 0x2d], [0x14, 0x2d], [0x14, 0x50], [0x14, 0x50]]);
    say(&mut r, &words("WEATHER"));
    assert_eq!(text(&r.shown), "ONE");
    say(&mut r, &[[0x14, 0x25], [0x14, 0x25], [0x14, 0x2d], [0x14, 0x2d], [0x14, 0x70], [0x14, 0x70]]);
    say(&mut r, &words("TWO"));
    assert_eq!((text(&r.shown).as_str(), r.words().as_str()), ("ONE\nTWO", "TWO"));
}
/// The first field says nothing of the programme: a byte that went wrong there takes no letters with it.
#[test]
fn a_byte_that_went_wrong() {
    let mut r = Receiver::new(false);
    say(&mut r, &[[0x14, 0x29], [0x14, 0x29], [0x14, 0x70], [0x14, 0x70]]);
    say(&mut r, &words("He"));
    say(&mut r, &[[0x03, 0x6c]]);
    say(&mut r, &words("llo"));
    assert_eq!(text(&r.shown), "Hello");
}
/// What a service shows after every block, with the turn it is of.
fn service(blocks: &[&[u8]]) -> Vec<(u32, String)> {
    let mut r = digital::Receiver::new(1);
    let mut one = |(n, b): (usize, &&[u8])| {
        let p = digital::packet(n as i64, &[(1, b)]);
        p.chunks(2).enumerate().for_each(|(i, c)| drop(r.feed(if i == 0 { 3 } else { 2 }, c[0], c[1])));
        (r.turns, r.words())
    };
    blocks.iter().enumerate().map(&mut one).collect()
}
/// Lines that roll up in a window of two rows: each is a caption from its first letter on, as in line 21.
#[test]
fn lines_of_cea_708_that_roll_up() {
    // a window of two rows that is seen, the pen in the lower one
    let open: &[u8] = &[0x98, 0x3b, 0x80, 0x0f, 0x01, 0x1f, 0x11, 0x90, 0x05, 0x03, 0x91, 0x3f, 0, 0, 0x92, 1, 0];
    let cr: &[u8] = &[0x0d, 0x03];
    let got = service(&[cr, open, b"ON", b"E", cr, open, b"TWO", cr, open, b"THREE"]);
    let seen: Vec<&str> = got.iter().map(|g| g.1.as_str()).collect();
    assert_eq!(seen, ["", "", "ON", "ONE", "", "", "TWO", "", "", "THREE"]);
    // two lines that are written one below the other, before anything has to go up, are one caption
    let two = service(&[&[0x98, 0x3b, 0x80, 0x0f, 0x01, 0x1f, 0x11], b"First", cr, b"second"]);
    assert_eq!((two[3].1.as_str(), two[1].0), ("First\nsecond", two[3].0));
}
/// A window that is emptied and written again in one packet says something else, though it begins alike.
#[test]
fn a_window_that_is_written_again() {
    let got = service(&[&[0x98, 0x38, 0x80, 0x0f, 0x00, 0x1f, 0x11], b"Wait.", &[&[0x88, 1][..], b"Wait. I know him."].concat(), b" Do you?"]);
    assert_eq!(got[2].1, "Wait. I know him.");
    assert_ne!(got[1].0, got[2].0);
    assert_eq!((got[3].0, got[3].1.as_str()), (got[2].0, "Wait. I know him. Do you?"));
}
