//! media-ltc: time code that Pounce writes is read back at every rate without a frame wrong, also when it is spoiled: low and clipped, ten per cent
//! too slow and too fast, in noise, upside down, backwards; where it could not be read and where it jumps is said.
use pn_audio::analysis::timecode::{Reading, understand};
use pn_audio::ltc::{Found, Reader, Word, Writer};
use pn_base::FrameRate;

const SR: u32 = 48_000;

fn rates() -> Vec<(FrameRate, bool)> {
    vec![
        (FrameRate::new(24000, 1001), false),
        (FrameRate::new(24, 1), false),
        (FrameRate::new(25, 1), false),
        (FrameRate::new(30000, 1001), false),
        (FrameRate::new(30000, 1001), true),
        (FrameRate::new(30, 1), false),
    ]
}
/// Samples of silence before the code begins.
const LEAD: usize = 480;
/// Words from `first` on for `secs` seconds and one word more, after `LEAD`.
fn code(rate: FrameRate, drop: bool, first: i64, secs: f64, speed: f64) -> (Vec<f32>, usize) {
    let words = (secs * rate.fps()).round() as usize;
    let n = LEAD + ((words + 1) as f64 * SR as f64 / rate.fps() / speed).ceil() as usize;
    let mut v = vec![0f32; n];
    let mut w = Writer::new(rate, drop, SR, first).speed(speed);
    w.seek(first, -(LEAD as i64));
    w.fill(&mut v);
    (v, words)
}
/// The frame at the first sample, as the code says it.
fn begins(rate: FrameRate, first: i64, speed: f64) -> f64 {
    first as f64 - LEAD as f64 * rate.fps() * speed / SR as f64
}
fn read(x: &[f32]) -> Vec<Found> {
    let mut out = vec![];
    let mut r = Reader::new(SR);
    // in pieces, as a device gives them
    for c in x.chunks(509) {
        r.push(c, &mut |f| out.push(f));
    }
    out
}
/// Every word that was read has the frame that was written at its place; how many were read.
fn exact(found: &[Found], rate: FrameRate, first: i64, speed: f64, len: usize, back: bool) -> usize {
    exact_as(found, rate, first, speed, len, back, "")
}
fn exact_as(found: &[Found], rate: FrameRate, first: i64, speed: f64, len: usize, back: bool, what: &str) -> usize {
    let per = SR as f64 / rate.fps() / speed;
    for (n, f) in found.iter().enumerate() {
        assert_eq!(f.backwards, back, "{f:?}");
        // within a sample; the first edge after silence rises from nothing, and in noise its crossing of zero is not sharp: within half a bit
        let near = if n == 0 { 0.5 * SR as f64 / (80.0 * rate.fps() * speed) } else { 1.0 };
        // where the word begins as it was written
        let at = if back { len as f64 - f.at } else { f.at } - LEAD as f64;
        let k = (at / per).round() as i64;
        assert!(
            (at - k as f64 * per).abs() < near,
            "{what}: a word at {rate}, {speed}, backwards {back}, begins {:.2} samples beside its place",
            at - k as f64 * per
        );
        let want = Word::of(first + k, rate, f.word.drop);
        assert_eq!(f.word.label(), want.label(), "word {k} at {rate}");
    }
    found.len()
}
fn noise(seed: &mut u64) -> f32 {
    // uniform from -1 to 1
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    (*seed >> 40) as f32 / (1u64 << 23) as f32 - 1.0
}
fn first_of(rate: FrameRate, drop: bool) -> i64 {
    // twenty frames before 01:01:00:00, over a minute that drop frame leaves labels out of
    rate.parse_timecode(if drop { "01:01:00;02" } else { "01:01:00:00" }).unwrap().0 - 20
}

#[test]
fn every_rate_is_read_without_a_frame_wrong() {
    for (rate, drop) in rates() {
        let first = first_of(rate, drop);
        let (x, words) = code(rate, drop, first, 3.0, 1.0);
        let found = read(&x);
        assert_eq!(exact(&found, rate, first, 1.0, x.len(), false), words, "{rate} drop {drop}: every word");
        let r = understand(&found, SR as f64, None, (0.0, x.len() as f64)).unwrap();
        assert_eq!((r.rate, r.drop), (rate, drop), "{r:?}");
        assert!((r.start - begins(rate, first, 1.0)).abs() < 0.01, "{rate}: begins at {} not {first}", r.start);
        // clean code: where every word begins, within a quarter of a sample
        let per = SR as f64 / rate.fps();
        // (the first rises from silence: half a bit, as `exact` says)
        let worst = found.iter().skip(1).map(|f| f.at - LEAD as f64).map(|a| (a - (a / per).round() * per).abs()).fold(0.0, f64::max);
        assert!(worst < 0.25, "{rate}: a word {worst:.2} samples beside its place");
        assert!(r.gaps.is_empty() && r.jumps.is_empty(), "{r:?}");
        assert!((r.speed - 1.0).abs() < 1e-4);
    }
}

#[test]
fn spoiled_code_is_read_without_a_frame_wrong() {
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    for (rate, drop) in rates() {
        let first = first_of(rate, drop);
        // level: -46 dB, and clipped at twice full scale
        for peak in [0.005f32, 2.0] {
            let (x, words) = code(rate, drop, first, 2.0, 1.0);
            let x: Vec<f32> = x.iter().map(|v| (v * peak / 0.5).clamp(-1.0, 1.0)).collect();
            assert_eq!(exact_as(&read(&x), rate, first, 1.0, x.len(), false, "level"), words, "{rate} at {peak}");
        }
        // ten per cent too slow and too fast
        for speed in [0.9, 1.1] {
            let (x, words) = code(rate, drop, first, 2.0, speed);
            let found = read(&x);
            assert_eq!(exact(&found, rate, first, speed, x.len(), false), words, "{rate} at {speed}");
            let r = understand(&found, SR as f64, None, (0.0, x.len() as f64)).unwrap();
            // words a second as they were written; 24 and 23.976 (30 and 29.97) cannot be told apart by a clock that runs otherwise, and that is said
            assert!(
                (r.speed * r.rate.fps() - speed * rate.fps()).abs() < 1e-3 && (r.start - begins(rate, first, speed)).abs() < 0.01,
                "{r:?}"
            );
            assert!(r.rate == rate || r.by == "assumed" && r.rate.nominal() == rate.nominal(), "{r:?}");
        }
        // in white noise of a quarter of the level of the code: 12 dB
        let (mut x, words) = code(rate, drop, first, 2.0, 1.0);
        x.iter_mut().for_each(|v| *v += 0.125 * 3f32.sqrt() * noise(&mut seed));
        let found = read(&x);
        let ks: Vec<i64> = found.iter().map(|f| ((f.at - LEAD as f64) * rate.fps() / SR as f64).round() as i64).collect();
        // the first word after silence in noise may go while the reader finds the bits (a drop-out at the start); every other one is read
        let n = exact_as(&found, rate, first, 1.0, x.len(), false, "noise");
        assert!(n == words || n == words - 1 && ks[0] == 1, "{rate} in noise: {ks:?}");
        // upside down
        let (x, words) = code(rate, drop, first, 2.0, 1.0);
        let x: Vec<f32> = x.iter().map(|v| -v).collect();
        assert_eq!(exact(&read(&x), rate, first, 1.0, x.len(), false), words, "{rate} upside down");
        // backwards: every word, and where the code begins when it is played the right way
        let (mut x, words) = code(rate, drop, first, 2.0, 1.0);
        x.reverse();
        let found = read(&x);
        assert!(exact(&found, rate, first, 1.0, x.len(), true) >= words, "{rate} backwards");
        let r = understand(&found, SR as f64, None, (0.0, x.len() as f64)).unwrap();
        let end = x.len() as f64 * rate.fps() / SR as f64;
        assert!(r.backwards && (r.start - (begins(rate, first, 1.0) + end)).abs() < 0.01, "{r:?}");
    }
}

#[test]
fn drop_outs_and_jumps_are_said() {
    let rate = FrameRate::new(25, 1);
    let (mut x, _) = code(rate, false, 90_000, 4.0, 1.0);
    // half a second gone: 12.5 words, of which 12 or 13 are not read whole
    let (a, b) = (SR as usize, SR as usize * 3 / 2);
    x[a..b].iter_mut().for_each(|v| *v = 0.0);
    // and from 3 s on, after five words of silence, another code
    let (y, _) = code(rate, false, 200_000, 1.0, 1.0);
    let at = LEAD + 3 * SR as usize + 5 * 1920;
    x.truncate(at - 5 * 1920);
    x.extend(vec![0.0; 5 * 1920]);
    x.extend(&y[LEAD..]);
    let found = read(&x);
    let r: Reading = understand(&found, SR as f64, None, (0.0, x.len() as f64)).unwrap();
    assert_eq!(r.gaps.len(), 1, "{r:?}");
    let g = r.gaps[0];
    assert!(g.from <= a as f64 + 1.0 && g.to >= b as f64 - 1.0 && g.to - g.from < 0.6 * SR as f64 && (12..=14).contains(&g.words), "{g:?}");
    assert_eq!(r.jumps.len(), 1, "{r:?}");
    let j = r.jumps[0];
    // the last word before it was 90 074; six words later 90 080 would have come. The first word after silence may go while the reader finds the bits
    let m = j.found - 200_000;
    assert!((0..=1).contains(&m) && (j.at - (at + m as usize * 1920) as f64).abs() < 2.0 && j.expected == 90_000 + 80 + m, "{j:?}");
    assert!((r.start - begins(rate, 90_000, 1.0)).abs() < 0.01);
}

#[test]
fn the_clock_or_the_picture_tells_ntsc_rates() {
    for (rate, other) in [(FrameRate::new(24000, 1001), FrameRate::new(24, 1)), (FrameRate::new(30000, 1001), FrameRate::new(30, 1))] {
        for (r, o) in [(rate, other), (other, rate)] {
            let (x, _) = code(r, false, 1000, 3.0, 1.0);
            let found = read(&x);
            let by_clock = understand(&found, SR as f64, None, (0.0, x.len() as f64)).unwrap();
            assert_eq!((by_clock.rate, by_clock.by), (r, "measured"));
            // the picture beside it decides where the clock cannot: here it says the other one
            let p = FrameRate::new(o.num * 2, o.den);
            let by_picture = understand(&found, SR as f64, Some(p), (0.0, x.len() as f64)).unwrap();
            assert_eq!((by_picture.rate, by_picture.by), (o, "the picture"));
        }
    }
}
