//! MIDI Time Code of the MIDI 1.0 Detailed Specification (MIDI Time Code): quarter frames and full frames, made and read. Bytes alone: devices are
//! elsewhere.
//!
//!   quarter frame  F1 0nnn dddd   n = 0 frames, low nibble     1 frames, high bit       2 seconds, low nibble   3 seconds, high bits
//!                                 4 minutes, low nibble        5 minutes, high bits     6 hours, low nibble     7 0rrh: rate, high bit of hours
//!   full frame     F0 7F 7F 01 01 hh mm ss ff F7   hh = 0rrhhhhh
//!   rate rr        0 24, 1 25, 2 30 drop frame (29.97), 3 30
//!
//! Four quarter frames go out in every frame, the eight of one time in two frames, in order 0 to 7 while it runs forwards and 7 to 0 backwards; the
//! time they carry is that of the frame in which the first of them went out, so that it is two frames old when the last one comes.
use pn_base::FrameRate;

/// The code of a rate, and the rate of a code (the count of frames; 29.97 is drop frame).
pub fn rate_code(rate: FrameRate, drop: bool) -> Option<u8> {
    match (rate.nominal(), drop) {
        (24, false) => Some(0),
        (25, false) => Some(1),
        (30, true) => Some(2),
        (30, false) => Some(3),
        _ => None,
    }
}
fn rate_of(code: u8, picture: Option<FrameRate>) -> (FrameRate, bool) {
    let ntsc = picture.is_some_and(|p| p.is_ntsc());
    match code & 3 {
        0 if ntsc => (FrameRate::new(24000, 1001), false),
        0 => (FrameRate::new(24, 1), false),
        1 => (FrameRate::new(25, 1), false),
        2 => (FrameRate::new(30000, 1001), true),
        _ if ntsc => (FrameRate::new(30000, 1001), false),
        _ => (FrameRate::new(30, 1), false),
    }
}
/// Hours, minutes, seconds, frames of a frame counted from midnight.
fn digits(frame: i64, rate: FrameRate, drop: bool) -> [u8; 4] {
    let w = crate::ltc::Word::of(frame, rate, drop);
    [w.hours, w.minutes, w.seconds, w.frames]
}
/// A full frame: where the code is, at once (a locate).
pub fn full_frame(frame: i64, rate: FrameRate, drop: bool) -> [u8; 10] {
    let [h, m, s, f] = digits(frame, rate, drop);
    let rr = rate_code(rate, drop).unwrap_or(3);
    [0xF0, 0x7F, 0x7F, 0x01, 0x01, rr << 5 | h, m, s, f, 0xF7]
}
/// Quarter frame `piece` (0 to 7) of the time of `frame`.
pub fn quarter_frame(frame: i64, piece: u8, rate: FrameRate, drop: bool) -> [u8; 2] {
    let [h, m, s, f] = digits(frame, rate, drop);
    let rr = rate_code(rate, drop).unwrap_or(3);
    let d = match piece & 7 {
        0 => f & 15,
        1 => f >> 4 & 1,
        2 => s & 15,
        3 => s >> 4 & 3,
        4 => m & 15,
        5 => m >> 4 & 3,
        6 => h & 15,
        _ => rr << 1 | h >> 4 & 1,
    };
    [0xF1, (piece & 7) << 4 | d]
}
/// What goes out while the code runs: from `first` on, a quarter frame every quarter of a frame, the eight of a time in two frames. `count` quarter
/// frames, each with the quarter of a frame (from the start) at which it goes out.
pub fn running(first: i64, count: usize, rate: FrameRate, drop: bool) -> Vec<(u32, [u8; 2])> {
    (0..count)
        .map(|q| {
            // the time of the pair of frames in which piece 0 went out
            let frame = first + (q / 8 * 2) as i64;
            (q as u32, quarter_frame(frame, (q % 8) as u8, rate, drop))
        })
        .collect()
}

/// Bytes that are time code and nothing else: quarter frames and full frames (with real-time bytes between them), which nothing but a chase reads.
pub fn only_time_code(b: &[u8]) -> bool {
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            0xF1 if i + 1 < b.len() && b[i + 1] < 0x80 => i += 2,
            0xF0 if b.len() >= i + 10 && b[i + 1..i + 5] == [0x7F, 0x7F, 0x01, 0x01] && b[i + 9] == 0xF7 => i += 10,
            0xF8.. => i += 1,
            _ => return false,
        }
    }
    !b.is_empty()
}
/// A time that came, in frames of its rate from midnight, with the moment at which that frame begins (the clock of whoever reads, in seconds).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Heard {
    pub frame: i64,
    pub rate: FrameRate,
    pub drop: bool,
    pub at: f64,
    /// A full frame: a locate, not running code.
    pub located: bool,
    pub backwards: bool,
}
/// Reads MIDI bytes as they come, each with the moment it came.
#[derive(Default)]
pub struct Reader {
    pieces: [Option<u8>; 8],
    last: Option<u8>,
    /// Quarter frames in a row that come in order (forwards or backwards).
    run: u32,
    way: i8,
    sysex: Vec<u8>,
    in_sysex: bool,
    /// The rate of the pictures, which says 23.976 from 24 and 29.97 from 30.
    pub picture: Option<FrameRate>,
    /// When the last piece came, and frames a second of the last time (30 before one came).
    last_at: f64,
    fps: f64,
}
impl Reader {
    pub fn new(picture: Option<FrameRate>) -> Reader {
        Reader { picture, sysex: Vec::with_capacity(16), last_at: f64::NEG_INFINITY, fps: 30.0, ..Reader::default() }
    }
    /// Bytes that came at `at`; what they say goes to `out`.
    pub fn push(&mut self, bytes: &[u8], at: f64, out: &mut impl FnMut(Heard)) {
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            if self.in_sysex {
                if self.sysex.len() < 16 {
                    self.sysex.push(b)
                }
                if b == 0xF7 {
                    self.in_sysex = false;
                    self.full(at, out);
                }
                i += 1;
                continue;
            }
            match b {
                0xF0 => {
                    self.in_sysex = true;
                    self.sysex.clear();
                    self.sysex.push(b);
                    i += 1;
                }
                0xF1 if i + 1 < bytes.len() => {
                    self.quarter(bytes[i + 1], at, out);
                    i += 2;
                }
                _ => i += 1,
            }
        }
    }
    fn full(&mut self, at: f64, out: &mut impl FnMut(Heard)) {
        let s = &self.sysex;
        if s.len() == 10 && s[..5] == [0xF0, 0x7F, 0x7F, 0x01, 0x01] {
            let (rate, drop) = rate_of(s[5] >> 5, self.picture);
            let w = crate::ltc::Word { hours: s[5] & 31, minutes: s[6], seconds: s[7], frames: s[8], drop, ..Default::default() };
            if let Some(frame) = w.frame(rate) {
                (self.pieces, self.run) = ([None; 8], 0);
                out(Heard { frame, rate, drop, at, located: true, backwards: false });
            }
        }
    }
    fn quarter(&mut self, d: u8, at: f64, out: &mut impl FnMut(Heard)) {
        let piece = d >> 4 & 7;
        // pieces that come after a silence longer than two of them (and what MIDI may wait besides) begin anew: after a gap of whole pairs the next
        // piece would seem to go on from the last one, and make a time of pieces of two times
        if at - std::mem::replace(&mut self.last_at, at) > 0.5 / self.fps + 0.02 {
            (self.pieces, self.run, self.last, self.way) = ([None; 8], 0, None, 0);
        }
        let way = match self.last {
            Some(l) if (l + 1) & 7 == piece => 1,
            Some(l) if (piece + 1) & 7 == l => -1,
            _ => 0,
        };
        // (the first piece of a run has no way yet)
        if way == 0 || self.way != 0 && way != self.way {
            self.pieces = [None; 8];
            self.run = 0;
        }
        (self.way, self.last) = (way, Some(piece));
        self.run += 1;
        self.pieces[piece as usize] = Some(d & 15);
        // a whole time when the eighth piece came in its order
        let done = if way >= 0 { piece == 7 } else { piece == 0 };
        if !done || self.run < 8 {
            return;
        }
        let Some(p) = self.pieces.iter().copied().collect::<Option<Vec<u8>>>() else { return };
        let (rate, drop) = rate_of(p[7] >> 1, self.picture);
        self.fps = rate.fps();
        let w = crate::ltc::Word {
            frames: p[0] | (p[1] & 1) << 4,
            seconds: p[2] | (p[3] & 3) << 4,
            minutes: p[4] | (p[5] & 3) << 4,
            hours: p[6] | (p[7] & 1) << 4,
            drop,
            ..Default::default()
        };
        let Some(f) = w.frame(rate) else { return };
        // forwards, the time is of the frame in which piece 0 went out: two frames ago, when piece 7 comes at the end of the second one (a quarter
        // later the next frame begins). Backwards piece 7 went out first, and the time is of the frame that is now ending.
        let day = crate::ltc::per_day(rate, drop);
        let (frame, at) = if way >= 0 { ((f + 2).rem_euclid(day), at + 0.25 / rate.fps()) } else { (f, at) };
        out(Heard { frame, rate, drop, at, located: false, backwards: way < 0 });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Quarter frames that go out are read back as the frame that runs when the last of a time came, at every rate, over midnight and the frames that
    /// drop frame leaves out; full frames are locates; backwards too.
    #[test]
    fn what_goes_out_comes_back() {
        for (rate, drop) in [
            (FrameRate::new(24, 1), false),
            (FrameRate::new(25, 1), false),
            (FrameRate::new(30000, 1001), true),
            (FrameRate::new(30, 1), false),
        ] {
            let day = crate::ltc::per_day(rate, drop);
            for first in [0, 1798, day - 6] {
                let mut r = Reader::new(None);
                let mut got = vec![];
                for (q, m) in running(first, 64, rate, drop) {
                    // a quarter frame goes out at the start of each quarter of a frame
                    r.push(&m, q as f64 / 4.0 / rate.fps(), &mut |h| got.push(h));
                }
                assert_eq!(got.len(), 8, "{rate}");
                for (k, h) in got.iter().enumerate() {
                    // the last piece of the k-th time goes out at quarter 8k+7, in frame 2k+1: frame 2k+2 begins a quarter later
                    let now = (first + 2 * k as i64 + 2).rem_euclid(day);
                    assert_eq!((h.frame, h.drop, h.backwards, h.located), (now, drop, false, false), "{rate} from {first}");
                    assert!((h.at * rate.fps() - (2 * k + 2) as f64).abs() < 1e-9, "{}", h.at * rate.fps());
                }
            }
            let mut r = Reader::new(None);
            let mut got = vec![];
            r.push(&full_frame(123_456 % day, rate, drop), 0.0, &mut |h| got.push(h));
            assert_eq!(got, [Heard { frame: 123_456 % day, rate, drop, at: 0.0, located: true, backwards: false }]);
        }
        // backwards: pieces 7 to 0
        let rate = FrameRate::new(25, 1);
        let mut r = Reader::new(None);
        let mut got = vec![];
        for k in (0..4).rev() {
            let frame = 1000 + 2 * k;
            for piece in (0..8).rev() {
                r.push(&quarter_frame(frame, piece, rate, false), 0.0, &mut |h| got.push(h));
            }
        }
        assert_eq!(
            got.iter().map(|h| (h.frame, h.backwards)).collect::<Vec<_>>(),
            [(1006, true), (1004, true), (1002, true), (1000, true)]
        );
    }
    /// After a silence of whole pairs the pieces begin anew: no time is made of pieces of two times, and the first one after it is right.
    #[test]
    fn a_gap_of_whole_pairs_begins_anew() {
        let rate = FrameRate::new(25, 1);
        let mut r = Reader::new(None);
        let mut got = vec![];
        for (q, m) in running(1000, 160, rate, false) {
            // pieces 40 to 79 are lost: five pairs, and the next piece seems to follow the last one
            if !(43..83).contains(&q) {
                r.push(&m, q as f64 / 4.0 / rate.fps(), &mut |h| got.push((q, h.frame)));
            }
        }
        for (q, f) in &got {
            assert_eq!(*f, 1000 + 2 * (*q as i64 / 8) + 2, "piece {q}");
        }
        assert!(got.iter().any(|g| g.0 > 83 && g.0 < 100), "{got:?}");
    }
    /// Time code alone is told from what controls say, also when they come in one packet.
    #[test]
    fn time_code_is_told_apart() {
        let r = FrameRate::new(25, 1);
        let q = quarter_frame(10, 3, r, false);
        let f = full_frame(10, r, false);
        assert!(only_time_code(&q) && only_time_code(&f) && only_time_code(&[q.as_slice(), &[0xF8], &f, &q].concat()));
        assert!(!only_time_code(&[q.as_slice(), &[0xB0, 7, 100]].concat()) && !only_time_code(&[]) && !only_time_code(&[0xF1]));
        assert!(!only_time_code(&[0xF0, 0, 0, 0x66, 0x14, 0x12, 0, 0x41, 0x42, 0xF7]), "a desk's text is none");
    }
    /// The rate of 24 frames is 23.976 beside pictures of 23.976 (MTC has no code of its own for it).
    #[test]
    fn the_pictures_say_23_976() {
        let mut r = Reader::new(Some(FrameRate::new(24000, 1001)));
        let mut got = vec![];
        r.push(&full_frame(100, FrameRate::new(24, 1), false), 0.0, &mut |h| got.push(h));
        assert_eq!(got[0].rate, FrameRate::new(24000, 1001));
    }
}
