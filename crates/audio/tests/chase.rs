//! aud-chase: a generator of LTC says the timecode of its timeline where it plays (pairs of frames above 30), in pieces of any size; code that Pounce
//! writes, read back as it comes in (a loopback), holds within a frame in two seconds, runs on through ten frames without code, and is let go after
//! its freewheel; the offset is added; MIDI time code is chased too.
mod common;
use common::*;
use pn_audio::analysis::timecode::understand;
use pn_audio::chase::{Chase, State};
use pn_audio::ltc::{Reader, Writer};
use pn_base::FrameRate;

/// Samples a device gives at once.
const BLOCK: usize = 256;

/// Code from `first` on, with silence where `gaps` say (in frames from the start).
fn code(rate: FrameRate, first: i64, secs: f64, gaps: &[(f64, f64)]) -> Vec<f32> {
    let mut v = vec![0f32; (secs * SR as f64) as usize];
    Writer::new(rate, false, SR, first).fill(&mut v);
    let n = v.len();
    let at = |f: f64| ((f / rate.fps() * SR as f64) as usize).min(n);
    for (a, b) in gaps {
        v[at(*a)..at(*b)].iter_mut().for_each(|x| *x = 0.0);
    }
    v
}
/// Block by block, as it would come in: the state and the error in frames at the end of every block.
fn chase(rate: FrameRate, first: i64, x: &[f32], offset: f64) -> Vec<(f64, State, Option<f64>)> {
    let (mut r, mut c) = (Reader::new(SR), Chase::new(rate, SR));
    c.offset = offset;
    let mut out = vec![];
    for (k, b) in x.chunks(BLOCK).enumerate() {
        r.push(b, &mut |f| c.word(&f));
        let t = ((k + 1) * BLOCK) as f64;
        let truth = first as f64 + t / SR as f64 * rate.fps() + offset;
        let p = c.at(t);
        out.push((t / SR as f64, c.state(), p.map(|p| p.frame - truth)));
    }
    out
}

#[test]
fn a_loopback_holds_within_a_frame_in_two_seconds() {
    for rate in [FrameRate::new(24000, 1001), FrameRate::new(25, 1), FrameRate::new(30, 1)] {
        let first = 90_000;
        let x = code(rate, first, 3.0, &[]);
        let v = chase(rate, first, &x, 0.0);
        let locked = v.iter().find(|x| x.1 == State::Locked).map(|x| x.0).unwrap();
        assert!(locked < 0.5, "{rate}: held after {locked} s");
        // from then on within a frame, and at two seconds within a tenth
        for (t, s, e) in v.iter().filter(|x| x.0 >= locked) {
            assert_eq!(*s, State::Locked, "{rate} at {t}");
            assert!(e.unwrap().abs() < 1.0, "{rate}: {e:?} frames at {t} s");
        }
        let two = v.iter().find(|x| x.0 >= 2.0).unwrap();
        assert!(two.2.unwrap().abs() < 0.1, "{two:?}");
    }
}

/// After the last frame of a day comes its first: the line goes on.
#[test]
fn midnight_is_no_drop_out() {
    for rate in [FrameRate::new(25, 1), FrameRate::new(30, 1)] {
        let (day, first) = (rate.nominal() * 86_400, rate.nominal() * 86_400 - 2 * rate.nominal());
        let v = chase(rate, first, &code(rate, first, 5.0, &[]), 0.0);
        let held: Vec<_> = v.iter().filter(|x| x.0 > 1.0).collect();
        assert!(held.iter().all(|x| x.1 == State::Locked), "{:?}", held.iter().find(|x| x.1 != State::Locked));
        let off = |e: f64| e.abs().min((e + day as f64).abs());
        assert!(held.iter().all(|x| off(x.2.unwrap()) < 1.0), "{rate}");
    }
}
#[test]
fn ten_frames_without_code_are_run_through() {
    let rate = FrameRate::new(25, 1);
    let first = 3_600 * 25;
    // ten frames gone after two seconds
    let x = code(rate, first, 4.0, &[(50.0, 60.0)]);
    let v = chase(rate, first, &x, 0.0);
    let gone: Vec<_> = v.iter().filter(|x| x.0 > 2.0 && x.0 < 2.4).collect();
    assert!(gone.iter().any(|x| x.1 == State::Freewheel), "{gone:?}");
    for (t, s, e) in v.iter().filter(|x| x.0 > 1.0) {
        assert!(*s != State::Off && e.is_some_and(|e| e.abs() < 1.0), "at {t}: {s:?} {e:?}");
    }
    assert_eq!(v.last().unwrap().1, State::Locked);
    // twenty frames are more than the freewheel of fifteen: let go, and held again when the code comes back
    let x = code(rate, first, 4.0, &[(50.0, 70.0)]);
    let v = chase(rate, first, &x, 0.0);
    assert!(v.iter().any(|x| x.0 > 2.0 && x.0 < 2.8 && x.1 == State::Off), "let go");
    assert!(v.iter().filter(|x| x.0 > 3.4).all(|x| x.1 == State::Locked && x.2.unwrap().abs() < 1.0));
}

#[test]
fn the_offset_is_added() {
    let rate = FrameRate::new(30, 1);
    let x = code(rate, 1000, 2.0, &[]);
    let v = chase(rate, 1000, &x, -12.0);
    assert!(v.last().unwrap().2.unwrap().abs() < 0.1, "{:?}", v.last());
}

/// The generator, on a timeline from 01:00:00:00 on, from 2 s to 6 s, trimmed by half a second at its head: what is read of it is the timecode of the
/// timeline at every word, at every rate; 60 frames are words of pairs.
#[test]
fn the_generator_says_the_timecode_of_its_timeline() {
    for (rate, drop) in [
        (FrameRate::new(24000, 1001), false),
        (FrameRate::new(25, 1), false),
        (FrameRate::new(30000, 1001), true),
        (FrameRate::new(60000, 1001), true),
        (FrameRate::new(50, 1), false),
    ] {
        let mut r = Rig::new(1);
        let m = r.mono(vec![0.0; 480]);
        let c = r.clip(0, m, 2.0, 4.0, 0.5);
        r.edit(c, |c| (c.kind, c.media, c.generator) = (pn_model::ClipKind::Generator, 0, "ltc".into()));
        let start = rate.from_frame(rate.parse_timecode(if drop { "01:00:00;00" } else { "01:00:00:00" }).unwrap().0);
        (r.seq_mut().rate, r.seq_mut().drop_frame, r.seq_mut().start_tc) = (rate, drop, start);
        let x = r.render_blocks(SR as i64, 6 * SR as usize, &[64, 333, 1024]);
        assert_eq!(peak(&r.render(0, 2 * SR as usize - 10)), 0.0);
        let mut found = vec![];
        Reader::new(SR).push(&left(&x), &mut |f| found.push(f));
        // words of pairs above 30
        let words = if rate.nominal() > 30 { pn_audio::ltc::halved(rate) } else { rate };
        assert!(found.len() as f64 >= 3.9 * words.fps(), "{rate}: {} words", found.len());
        for f in &found {
            // the timeline's own time where the word begins: 1 s before the first sample that was rendered
            let t = start + pn_base::Time::from_secs((f.at + SR as f64) / SR as f64);
            let want = words.to_frame_round(t);
            assert_eq!(f.word.frame(words), Some(want), "{rate}: {} at {:.1}", f.word.label(), f.at);
            assert_eq!(f.word.drop, drop);
        }
        // the level of a generator: -18 dBFS
        assert!((db(peak(&x) as f64) + 18.0).abs() < 0.1, "{}", db(peak(&x) as f64));
        let r = understand(&found, SR as f64, Some(rate), (SR as f64, 6.0 * SR as f64)).unwrap();
        assert_eq!((r.rate, r.drop), (words, drop));
    }
}

/// MIDI time code as it comes: quarter frames read as they arrive hold the line within a frame in two seconds (the transport follows them as it follows
/// LTC); a full frame is where it is at once.
#[test]
fn midi_time_code_is_chased_too() {
    use pn_audio::mtc;
    for (rate, drop) in [(FrameRate::new(25, 1), false), (FrameRate::new(30000, 1001), true)] {
        let first = 90_000;
        let (mut r, mut c) = (mtc::Reader::new(None), Chase::new(rate, SR));
        let per = SR as f64 / rate.fps();
        let mut worst: f64 = 0.0;
        for (q, m) in mtc::running(first, (2.0 * rate.fps() * 4.0) as usize + 8, rate, drop) {
            // (MIDI comes in seconds of a clock; the line is of samples)
            let at = q as f64 * per / 4.0;
            r.push(&m, at / SR as f64, &mut |h| c.frame(h.frame, h.at * SR as f64, h.backwards, per, at));
            if at > SR as f64 * 1.0 {
                let p = c.at(at).unwrap();
                worst = worst.max((p.frame - (first as f64 + at / per)).abs());
            }
        }
        assert!(c.state() == State::Locked && worst < 1.0, "{rate}: {worst} frames");
        let mut got = vec![];
        r.push(&mtc::full_frame(4321, rate, drop), 0.0, &mut |h| got.push(h));
        assert!(got[0].located && got[0].frame == 4321);
    }
}
