//! Timecode by another hand (media-ltc, aud-chase): LTC that this file writes bit by bit, as a recorder would (SMPTE ST 12-1: 80 bits a frame, the lowest first,
//! biphase mark, sync word 0011 1111 1111 1101), is read by Pounce; what Pounce writes is read by a decoder of this file; MIDI time code likewise
//! (MIDI 1.0, quarter frame messages). Nothing of the product's own writer or reader is on both sides.
use pn_audio::analysis::timecode::understand;
use pn_audio::ltc::{Found, Reader, Writer};
use pn_audio::mtc;
use pn_base::FrameRate;

fn rates() -> Vec<(i32, i32, bool)> {
    vec![(24000, 1001, false), (24, 1, false), (25, 1, false), (30000, 1001, false), (30000, 1001, true), (30, 1, false)]
}
/// hh, mm, ss, ff of the n-th frame since midnight, labels left out by the rule (two at every minute but every tenth).
fn digits(n: i64, count: i64, drop: bool) -> [i64; 4] {
    let mut n = n;
    if drop {
        let (tens, rest) = (n / 17982, n % 17982);
        n += 18 * tens + if rest >= 2 { 2 * ((rest - 2) / 1798) } else { 0 };
    }
    [n / (count * 3600) % 24, n / (count * 60) % 60, n / count % 60, n % count]
}
fn number([h, m, s, f]: [i64; 4], count: i64, drop: bool) -> i64 {
    let all = ((h * 60 + m) * 60 + s) * count + f;
    if drop { all - 2 * ((h * 60 + m) - (h * 60 + m) / 10) } else { all }
}
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 20
    }
    fn unit(&mut self) -> f64 {
        (self.next() % 2_000_001) as f64 / 1_000_000.0 - 1.0
    }
}
fn word([h, m, s, f]: [i64; 4], drop: bool, user: u64) -> [bool; 80] {
    let mut b = [false; 80];
    let mut put = |at: usize, n: usize, v: i64| (0..n).for_each(|i| b[at + i] = v >> i & 1 == 1);
    for (at, n, v) in [(0, 4, f % 10), (8, 2, f / 10), (16, 4, s % 10), (24, 3, s / 10), (32, 4, m % 10), (40, 3, m / 10), (48, 4, h % 10), (56, 2, h / 10)] {
        put(at, n, v)
    }
    (0..8).for_each(|g| put(4 + 8 * g, 4, (user >> (4 * g)) as i64 & 15));
    put(10, 1, drop as i64);
    for (i, c) in "0011111111111101".chars().enumerate() {
        b[64 + i] = c == '1'
    }
    b
}
/// Code as a recorder leaves it: edges that take a while, a level that is not in the middle, the highs of a tape, noise.
fn recorded(sr: f64, fps: f64, count: i64, drop: bool, first: i64, words: i64, lead: f64, r: &mut Rng, noise: f64) -> Vec<f32> {
    let mut edges: Vec<f64> = vec![];
    let bit = sr / fps / 80.0;
    for k in 0..words {
        let w = word(digits(first + k, count, drop), drop, r.next());
        for (i, one) in w.iter().enumerate() {
            let at = lead + (k * 80 + i as i64) as f64 * bit;
            edges.push(at);
            if *one {
                edges.push(at + bit / 2.0)
            }
        }
    }
    let n = (lead + words as f64 * 80.0 * bit + 40.0) as usize;
    let mut x = vec![0f64; n];
    // a level for every moment, over an edge of 60 microseconds
    let rise = 60e-6 * sr / 2.0;
    let (mut e, mut level) = (0usize, -1.0);
    for (i, v) in x.iter_mut().enumerate() {
        let t = i as f64;
        while e < edges.len() && edges[e] + rise <= t {
            level = -level;
            e += 1
        }
        *v = if t < edges[0] - rise || e >= edges.len() { 0.0 } else if (t - edges[e]).abs() < rise { -level * (t - edges[e]) / rise } else { level };
        *v *= 0.3;
    }
    // a tape: nothing above some 7 kHz
    let a = 1.0 - (-std::f64::consts::TAU * 7000.0 / sr).exp();
    let mut y = 0.0;
    x.iter()
        .map(|v| {
            y += a * (v - y);
            (y + 0.03 + noise * r.unit()) as f32
        })
        .collect()
}
fn read(x: &[f32], sr: u32) -> Vec<Found> {
    let mut v = vec![];
    let mut r = Reader::new(sr);
    x.chunks(733).for_each(|c| r.push(c, &mut |f| v.push(f)));
    v
}
/// 23.976 to 60 frames a second (pairs above 30: the code of 50 and 60 runs at 25 and 30), at four rates of samples, with noise: no frame is wrong, and the
/// start is that of the first sample.
#[test]
fn code_of_another_hand_is_read_without_a_frame_wrong() {
    let mut r = Rng(41);
    for (num, den, drop) in rates() {
        let rate = FrameRate::new(num, den);
        let (fps, count) = (rate.fps(), rate.nominal());
        for sr in [32000u32, 44100, 48000, 96000] {
            for (noise, at) in [(0.0, [0, 59, 58, count - 5]), (0.05, [9, 59, 59, 3]), (0.05, [23, 59, 57, 7])] {
                let first = number(at, count, drop);
                let lead = 100.0 + (r.next() % 3000) as f64 + 0.37;
                let words = (4.0 * fps) as i64;
                let x = recorded(sr as f64, fps, count, drop, first, words, lead, &mut r, noise);
                let found = read(&x, sr);
                let what = format!("{rate} drop {drop}, {sr} Hz, noise {noise}, from {at:?}");
                assert!(found.len() as i64 >= words - 2, "{what}: {} of {words} words", found.len());
                for f in &found {
                    let k = ((f.at - lead) * fps / sr as f64).round() as i64;
                    let [h, m, s, n] = digits(first + k, count, drop);
                    assert_eq!((f.word.hours as i64, f.word.minutes as i64, f.word.seconds as i64, f.word.frames as i64, f.word.drop), (h, m, s, n, drop), "{what}: word {k}");
                }
                // what it says of the recording: the rate, and the frame at the first sample
                let u = understand(&found, sr as f64, Some(rate), (0.0, x.len() as f64)).unwrap();
                let start = first as f64 - lead * fps / sr as f64;
                assert_eq!((u.rate, u.drop), (rate, drop), "{what}: {u:?}");
                let day = number([23, 59, 59, count - 1], count, drop) + 1;
                let off = (u.start - start).rem_euclid(day as f64);
                assert!(off.min(day as f64 - off) < 0.1, "{what}: starts at {} and not {start}", u.start);
            }
        }
    }
}
/// A dropped label never comes, and the one behind it does: my own count and the product's are one over a whole day, at every minute.
#[test]
fn the_labels_of_a_day_are_those_of_the_rule() {
    let rate = FrameRate::new(30000, 1001);
    for minute in 0..1440i64 {
        for d in -3..4 {
            let n = number([minute / 60, minute % 60, 0, 2], 30, true) + d;
            if n < 0 {
                continue;
            }
            let w = pn_audio::ltc::Word::of(n, rate, true);
            assert_eq!([w.hours as i64, w.minutes as i64, w.seconds as i64, w.frames as i64], digits(n, 30, true), "frame {n}");
        }
    }
}
/// A decoder of its own: an edge in the middle of a bit is a one.
fn decode(x: &[f32], bit: f64) -> Vec<(f64, [bool; 80])> {
    let mut edges = vec![];
    for i in 1..x.len() {
        let (a, b) = (x[i - 1] as f64, x[i] as f64);
        if a != 0.0 && b != 0.0 && (a < 0.0) != (b < 0.0) || a == 0.0 && b != 0.0 {
            edges.push(i as f64 - if a == 0.0 { 1.0 } else { b / (b - a) })
        }
    }
    let mut bits: Vec<(f64, bool)> = vec![];
    let mut i = 0;
    while i + 1 < edges.len() {
        let d = edges[i + 1] - edges[i];
        if d < 0.75 * bit {
            bits.push((edges[i], true));
            i += 2
        } else {
            bits.push((edges[i], false));
            i += 1
        }
    }
    let sync: Vec<bool> = "0011111111111101".chars().map(|c| c == '1').collect();
    let mut out = vec![];
    for k in 79..bits.len() {
        if (0..16).all(|j| bits[k - 15 + j].1 == sync[j]) {
            let mut w = [false; 80];
            (0..80).for_each(|j| w[j] = bits[k - 79 + j].1);
            out.push((bits[k - 79].0, w))
        }
    }
    out
}
#[test]
fn what_pounce_writes_is_read_by_another_hand() {
    for (num, den, drop) in rates() {
        let rate = FrameRate::new(num, den);
        let (fps, count) = (rate.fps(), rate.nominal());
        let first = number([1, 0, 59, count - 8], count, drop);
        let mut x = vec![0f32; 48000 * 3];
        Writer::new(rate, drop, 48000, first).fill(&mut x);
        let w = decode(&x, 48000.0 / fps / 80.0);
        assert!(w.len() as f64 >= 2.9 * fps, "{rate}: {}", w.len());
        let mut turned = 0;
        for (at, b) in &w {
            let k = (at * fps / 48000.0).round() as i64;
            assert!((at - k as f64 * 48000.0 / fps).abs() < 1.5, "{rate}: word {k} at {at}");
            let want = word(digits(first + k, count, drop), drop, 0);
            for i in (0..80).filter(|i| !matches!(i, 27 | 43 | 58 | 59)) {
                assert_eq!(b[i], want[i], "{rate} drop {drop}: bit {i} of word {k}");
            }
            // the polarity correction (bit 27, at 25 frames bit 59) makes the zeros even, so that every word begins with the same edge
            turned += (b.iter().filter(|x| !**x).count() % 2 != 0) as usize;
            assert!(!b[if count == 25 { 27 } else { 59 }], "{rate}: a flag of the binary groups");
        }
        assert_eq!(turned, 0, "{rate}: words of another polarity");
    }
}
/// MIDI 1.0: F1, then 0nnndddd; the time is that of the frame in which the first of the eight went out; four a frame.
#[test]
fn quarter_frames_are_those_of_the_specification() {
    for ((num, den, drop), code) in [((24, 1, false), 0), ((24000, 1001, false), 0), ((25, 1, false), 1), ((30000, 1001, true), 2), ((30, 1, false), 3)] {
        let rate = FrameRate::new(num, den);
        let count = rate.nominal();
        let first = number([13, 59, 59, count - 4], count, drop);
        let q = mtc::running(first, 8 * 6, rate, drop);
        for (k, eight) in q.chunks(8).enumerate() {
            let mut d = [0i64; 8];
            for (i, (at, b)) in eight.iter().enumerate() {
                assert_eq!((b[0], (b[1] >> 4) as usize, *at as usize), (0xF1, i, 8 * k + i), "{rate}");
                d[i] = (b[1] & 15) as i64
            }
            let got = [d[6] | (d[7] & 1) << 4, d[4] | d[5] << 4, d[2] | d[3] << 4, d[0] | d[1] << 4];
            assert_eq!(got, digits(first + 2 * k as i64, count, drop), "{rate}");
            assert_eq!(d[7] >> 1, code, "{rate}");
        }
        let f = mtc::full_frame(first, rate, drop);
        let [h, m, s, n] = digits(first, count, drop);
        assert_eq!(f, [0xF0, 0x7F, 0x7F, 1, 1, (code << 5 | h) as u8, m as u8, s as u8, n as u8, 0xF7], "{rate}");
    }
}
/// A chase of code that comes by another hand, with the pauses of a machine that was started late: held within a frame at two seconds, ten frames that are gone
/// are run through, whatever is at the place of the gap (silence, or noise of a switched cable).
#[test]
fn a_chase_holds_over_a_gap_of_ten_frames_of_noise() {
    use pn_audio::chase::{Chase, State};
    let mut r = Rng(7);
    for (num, den) in [(24000, 1001), (25, 1), (30, 1)] {
        let rate = FrameRate::new(num, den);
        let (fps, count) = (rate.fps(), rate.nominal());
        let first = number([1, 0, 0, 0], count, false);
        for noisy in [false, true] {
            let mut x = recorded(48000.0, fps, count, false, first, (5.0 * fps) as i64, 5000.0, &mut r, 0.02);
            let at = |f: f64| (5000.0 + f * 48000.0 / fps) as usize;
            let from = (2.5 * fps).floor();
            for v in &mut x[at(from)..at(from + 10.0)] {
                *v = if noisy { 0.4 * r.unit() as f32 } else { 0.0 }
            }
            let (mut rd, mut c) = (Reader::new(48000), Chase::new(rate, 48000));
            for (k, b) in x[..at(4.5 * fps)].chunks(512).enumerate() {
                rd.push(b, &mut |f| c.word(&f));
                let t = ((k + 1) * 512) as f64;
                let p = c.at(t);
                if t > 5000.0 + 1.0 * 48000.0 {
                    let truth = first as f64 + (t - 5000.0) * fps / 48000.0;
                    let e = p.map(|p| p.frame - truth);
                    assert!(c.state() != State::Off && e.is_some_and(|e| e.abs() < 1.0), "{rate}, noise {noisy}: {:?} {e:?} at {} s", c.state(), t / 48000.0);
                }
            }
            assert_eq!(c.state(), State::Locked, "{rate}, noise {noisy}");
        }
    }
}
/// Code that begins after the recording and ends before it: both ends are said as what they are, parts without code, and how long.
#[test]
fn a_recording_longer_than_its_code_says_so_at_both_ends() {
    let mut r = Rng(5);
    let x = recorded(48000.0, 25.0, 25, false, 90_000, 50, 48_000.0, &mut r, 0.01);
    let mut y = x[..48_000 + 96_000].to_vec();
    y.resize(48_000 + 96_000 + 72_000, 0.0);
    let u = understand(&read(&y, 48_000), 48_000.0, None, (0.0, y.len() as f64)).unwrap();
    let v: Vec<(f64, f64, i64)> = u.gaps.iter().map(|g| (g.from / 48_000.0, g.to / 48_000.0, g.words)).collect();
    assert!(v.len() == 2, "{v:?}");
    assert!(v[0].0 == 0.0 && (v[0].1 - 1.0).abs() < 0.05 && (24..=26).contains(&v[0].2), "before it: {v:?}");
    assert!((v[1].0 - 3.0).abs() < 0.05 && (v[1].1 - 4.5).abs() < 0.001 && (36..=38).contains(&v[1].2), "behind it: {v:?}");
}
