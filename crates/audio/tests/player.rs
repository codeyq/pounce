//! Player behaviour on a manual (silent) device: sample-accurate clock, fades, transport, underrun accounting.
mod common;
use common::*;
use pn_audio::{DeviceChoice, Player, PlayerConfig};
use pn_base::Time;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct Deck {
    p: Arc<Player>,
    host: u64,
}
const NS: u64 = 1_000_000_000;
impl Deck {
    fn new(r: &Rig) -> Deck {
        let a = Arc::new(TestAssets(r.assets.0.clone()));
        let p = Player::new(PlayerConfig { rate: SR, device: DeviceChoice::Manual, ..Default::default() }, a).unwrap();
        let (proj, seq) = r.snap();
        p.set_project(&proj, &seq);
        Deck { p, host: 10 * NS }
    }
    /// Pulls `frames` in device-sized buffers once enough audio is queued.
    fn pull(&mut self, frames: usize) -> Vec<f32> {
        let mut out = vec![0.0; frames * 2];
        for c in out.chunks_mut(512) {
            let n = (c.len() / 2) as u64;
            let t = Instant::now();
            while self.p.stats().queued < n && t.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_micros(200));
            }
            self.p.pump(c, self.host);
            self.host += n * NS / SR as u64;
        }
        out
    }
    fn settle(&self) {
        let t = Instant::now();
        while !self.p.is_playing() && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_micros(200));
        }
    }
}
fn ramp_rig() -> Rig {
    // a recognisable signal: every sample value encodes its position
    let mut r = Rig::new(1);
    let m = r.mono((0..48000 * 12).map(|i| (i % 48000) as f32 / 48000.0 * 0.5).collect());
    r.clip(0, m, 0.0, 12.0, 0.0);
    r
}
fn tone_rig() -> Rig {
    let mut r = Rig::new(2);
    let a = r.mono(sine(110.0, 0.4, 48000 * 20));
    r.clip(0, a, 0.0, 20.0, 0.0);
    r
}
const CLICK: f32 = 3.5e-3;

#[test]
fn clock_is_sample_accurate() {
    let mut d = Deck::new(&ramp_rig());
    d.p.play(Time::from_secs(0.25), 1.0);
    d.settle();
    let t0 = d.host;
    let y = left(&d.pull(4800));
    // fade-in is 5 ms; afterwards samples identify the position exactly
    for k in [300usize, 1000, 4000] {
        assert!((y[k] - (12000 + k) as f32 / 48000.0 * 0.5).abs() < 1e-6, "{k}");
        let host = t0 + k as u64 * NS / SR as u64;
        let want = Time::from_scale(12000 + k as i64, 48000);
        let got = d.p.position_at(host);
        assert!((got - want).abs().0 <= pn_base::FLICKS / 48000 * 2, "{k}: {} vs {}", got.secs(), want.secs());
    }
    let stats = d.p.stats();
    assert_eq!(stats.underruns, 0);
    assert!(stats.device.is_none() && stats.callbacks > 0);
}

/// The virtual device with a fault in it: a buffer that was pulled and not played, one that is played twice. What is heard says so: the ramp is
/// read sample by sample, as `clock_is_sample_accurate` reads it.
#[test]
fn a_device_that_skips_or_repeats_is_heard() {
    let breaks = |y: &[f32]| -> Vec<usize> { (1..y.len()).filter(|k| (y[*k] - y[k - 1] - 0.5 / 48000.0).abs() > 1e-6).collect() };
    let mut d = Deck::new(&ramp_rig());
    d.p.play(Time::from_secs(0.25), 1.0);
    d.settle();
    // behind the fade-in
    d.pull(1024);
    let whole = left(&d.pull(4096));
    assert!(breaks(&whole).is_empty(), "{:?}", breaks(&whole));
    d.pull(256);
    let after = left(&d.pull(4096));
    let skipped: Vec<f32> = whole.iter().chain(&after).copied().collect();
    assert_eq!(breaks(&skipped), [4096], "a buffer that is missing");
    let twice: Vec<f32> = whole.iter().chain(&whole[whole.len() - 256..]).chain(&after).copied().collect();
    assert!(breaks(&twice).contains(&4096), "a buffer that comes twice");
}

#[test]
fn position_runs_on_from_the_start_without_a_jump() {
    let mut d = Deck::new(&ramp_rig());
    d.p.play(Time::from_secs(0.5), 1.0);
    d.settle();
    d.pull(4800);
    d.p.pause();
    // a long break: what the device reported before must not count
    d.host += 30 * NS;
    let value = |y: f32| (y as f64 / 0.5 * 48000.0).round();
    for from in [2.0, 3.25, 1.125, 7.0] {
        // from a standstill first, then as jumps during playback
        d.p.play(Time::from_secs(from), 1.0);
        for k in 0..60u64 {
            // at once, while the mix thread prepares, and when the sound is queued but not yet heard
            assert_eq!(d.p.position_at(d.host + k * NS / 100), Time::from_secs(from));
            std::thread::sleep(Duration::from_micros(300));
        }
        d.settle();
        assert_eq!(d.p.position_at(d.host + NS), Time::from_secs(from));
        let t0 = d.host;
        let y = left(&d.pull(4800));
        // what is heard says where the clock must be
        for k in [600usize, 1000, 2000, 4000, 4700] {
            let pos = d.p.position_at(t0 + k as u64 * NS / SR as u64).secs() * 48000.0;
            let heard = value(y[k]) + (pos / 48000.0).floor() * 48000.0;
            assert!((pos - heard).abs() < 1.01, "{from}, {k}: clock {pos}, heard {heard}");
        }
        // and it has not moved before the first new sample
        let first = d.p.position_at(t0).secs();
        assert!((first - from).abs() < 1e-9, "{first}");
    }
    // a pause holds what was heard
    let at = d.p.pause();
    assert!((at - d.p.clock().0).abs().0 <= 1);
    d.p.seek(Time::from_secs(4.0), 1.0);
    assert_eq!(d.p.clock().0, Time::from_secs(4.0));
    d.p.scrub(Time::from_secs(5.0));
    for _ in 0..20 {
        assert_eq!(d.p.clock().0, Time::from_secs(5.0));
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn position_is_monotonic_on_a_running_device() {
    let r = tone_rig();
    let a = Arc::new(TestAssets(r.assets.0.clone()));
    let p = Player::new(PlayerConfig { rate: SR, device: DeviceChoice::Null, ..Default::default() }, a).unwrap();
    let (proj, seq) = r.snap();
    p.set_project(&proj, &seq);
    for from in [1.0, 4.0, 2.0] {
        // the later ones are jumps during playback
        p.play(Time::from_secs(from), 1.0);
        let (mut last, h0) = p.clock();
        assert_eq!(last, Time::from_secs(from));
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(250) {
            let (c, h) = p.clock();
            assert!(c >= last, "backwards: {} after {}", c.secs(), last.secs());
            let gone = (h - h0) as f64 * 1e-9;
            assert!((c.secs() - from) <= gone + 1e-6, "ahead of time: {} after {gone}", c.secs() - from);
            last = c;
            std::thread::sleep(Duration::from_micros(500));
        }
        assert!(p.is_playing() && last.secs() > from + 0.02, "{}", last.secs() - from);
    }
}

#[test]
fn pause_resume_and_seek_do_not_click() {
    let mut d = Deck::new(&tone_rig());
    d.p.play(Time::from_secs(1.0), 1.0);
    d.settle();
    let mut y = d.pull(9600);
    d.p.pause();
    assert!(!d.p.is_playing());
    let mut z = vec![0.0; 4800];
    d.p.pump(&mut z, d.host);
    assert!(peak(&z[1200..]) == 0.0, "silent 12 ms after pause");
    y.extend(&z);
    d.p.play(Time::from_secs(2.0), 1.0);
    d.settle();
    y.extend(d.pull(9600));
    for t in [5.0, 3.0, 7.7] {
        d.p.seek(Time::from_secs(t), 1.0);
        std::thread::sleep(Duration::from_millis(60));
        y.extend(d.pull(9600));
        let pos = d.p.position_at(d.host).secs();
        assert!((pos - (t + 0.2)).abs() < 0.03, "{t}: {pos}");
    }
    let l = left(&y);
    assert!(roughness(&l) < CLICK, "{:?}", roughest(&l));
    assert!(rms(&l) > 0.1);
    // seeking while stopped only moves the position
    d.p.pause();
    d.p.seek(Time::from_secs(9.0), 1.0);
    assert!((d.p.clock().0.secs() - 9.0).abs() < 1e-6);
}

#[test]
fn reverse_playback_is_the_exact_mirror() {
    let mut d = Deck::new(&ramp_rig());
    d.p.play(Time::from_secs(3.5), -1.0);
    d.settle();
    let t0 = d.host;
    let y = left(&d.pull(48000));
    for k in [300usize, 5000, 8192, 8300, 20000, 47000] {
        let i = 168000 - 1 - k;
        assert!((y[k] - (i % 48000) as f32 / 48000.0 * 0.5).abs() < 2e-6, "{k}: {} vs {}", y[k], (i % 48000) as f32 / 48000.0 * 0.5);
    }
    let pos = d.p.position_at(t0 + NS / 2).secs();
    assert!((pos - 3.0).abs() < 0.001, "{pos}");
}

/// The frequency of a tone near `f`, to a hundredth of a cent: the phase that a window half a second later is ahead by.
fn tone_near(y: &[f32], f: f64) -> (f64, f64) {
    let n = y.len() / 3;
    let gap = n;
    let at = |from: usize| {
        let (mut a, mut b, mut w) = (0.0f64, 0.0f64, 0.0f64);
        for i in 0..n {
            let h = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / n as f64).cos();
            let p = 2.0 * std::f64::consts::PI * f * (from + i) as f64 / SR as f64;
            a += y[from + i] as f64 * h * p.cos();
            b -= y[from + i] as f64 * h * p.sin();
            w += h;
        }
        (b.atan2(a), 2.0 * a.hypot(b) / w)
    };
    // (what is off by less than half a turn in that time: the nearest of several gaps)
    let steps: Vec<(f64, f64)> = (0..=8).map(|k| at(k * gap / 8 + n / 8)).collect();
    let mut turns = 0.0;
    for w in steps.windows(2) {
        let d = w[1].0 - w[0].0;
        turns += d - 2.0 * std::f64::consts::PI * (d / (2.0 * std::f64::consts::PI)).round();
    }
    (f + turns / (2.0 * std::f64::consts::PI) / (gap as f64 / SR as f64), steps.iter().map(|s| s.1).sum::<f64>() / 9.0)
}
fn cents(f: f64, of: f64) -> f64 {
    1200.0 * (f / of).log2()
}
/// play-speeds: a tone keeps its pitch within 5 cents and its level at every speed from a quarter to sixteen, both ways, as a low one, a middle one and a high
/// one; the position is where it has to be, nothing is missed; what is faster than that is silent, and its position runs on.
#[test]
fn speeds_keep_the_pitch() {
    let mut worst = 0.0f64;
    for hz in [100.0, 440.0, 2000.0, 5000.0] {
        for v in [0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0, 8.0, 16.0] {
            for speed in [v, -v] {
                // (above four times one of them is enough)
                if v > 4.0 && hz != 440.0 {
                    continue;
                }
                let mut r = Rig::new(1);
                let m = r.mono(sine(hz, 0.4, 48000 * 70));
                r.clip(0, m, 0.0, 70.0, 0.0);
                let mut d = Deck::new(&r);
                let from = if speed > 0.0 { 2.0 } else { 60.0 };
                d.p.play(Time::from_secs(from), speed);
                d.settle();
                let t0 = d.host;
                let y = left(&d.pull(96000));
                let (f, a) = tone_near(&y[12000..90000], hz);
                worst = worst.max(cents(f, hz).abs());
                assert!(cents(f, hz).abs() < 5.0, "{hz} Hz at {speed}: {f:.3} Hz, {:.2} cents", cents(f, hz));
                assert!((20.0 * (a / 0.4).log10()).abs() < 1.0, "{hz} Hz at {speed}: level {:.2} dB", 20.0 * (a / 0.4).log10());
                // no moment of it falls out
                let least = y[4800..].chunks_exact(960).map(|c| rms(c) * 2f64.sqrt()).fold(f64::MAX, f64::min);
                assert!(least > 0.28, "{hz} Hz at {speed}: {least:.3}");
                let pos = d.p.position_at(t0 + NS).secs();
                assert!((pos - (from + speed)).abs() < 0.0002, "{speed}: {pos}");
                assert_eq!(d.p.stats().underruns, 0);
            }
        }
    }
    println!("at most {worst:.2} cents");
    for speed in [16.5, -32.0] {
        let mut d = Deck::new(&tone_rig());
        let from = if speed > 0.0 { 1.0 } else { 19.0 };
        d.p.play(Time::from_secs(from), speed);
        d.settle();
        let t0 = d.host;
        let y = d.pull(9600);
        assert_eq!(peak(&y), 0.0, "{speed}");
        let pos = d.p.position_at(t0 + NS / 10).secs();
        assert!((pos - (from + 0.1 * speed)).abs() < 0.001, "{speed}: {pos}");
    }
}
/// Where a beep is: about every quarter of a second, and by how much beside it says which it is.
fn beep_at(k: usize) -> f64 {
    0.25 * k as f64 + [0.0, 0.04, 0.09, 0.02, 0.07, 0.1, 0.01][k % 7]
}
/// The nearest of them.
fn beep_near(x: f64) -> f64 {
    let k = (x * 4.0) as usize;
    (k.saturating_sub(2)..k + 3).map(beep_at).min_by(|a, b| (a - x).abs().total_cmp(&(b - x).abs())).unwrap()
}
/// Beeps of 12 ms at these places.
fn beeps_rig(secs: usize) -> Rig {
    let mut r = Rig::new(1);
    let mut x = vec![0.0f32; 48000 * secs];
    for k in 1..secs * 4 - 1 {
        for i in 0..576 {
            let u = i as f64 / 48000.0;
            x[(beep_at(k) * 48000.0) as usize + i] = (0.5 * (2.0 * std::f64::consts::PI * 1000.0 * u).sin() * (-u * 250.0).exp()) as f32;
        }
    }
    let m = r.mono(x);
    r.clip(0, m, 0.0, secs as f64, 0.0);
    r
}
/// Output frames at which a beep begins.
fn begins(y: &[f32]) -> Vec<usize> {
    let mut v: Vec<usize> = vec![];
    for (i, s) in y.iter().enumerate() {
        if s.abs() > 0.1 && v.last().is_none_or(|l| i - l > 1200) {
            v.push(i)
        }
    }
    v
}
/// A speed that changes while it plays: exactly at the place that was named, for the position to the sample and for the sound within the 12 ms by which a
/// stretcher looks for its place; a tone goes on without a click, a gap or another pitch.
#[test]
fn a_speed_changes_where_it_is_told() {
    // (from which second, the speed); the first is that of play
    let plans: [(f64, &[(f64, f64)]); 4] = [
        (2.0, &[(2.0, 1.0), (3.0, 2.0), (5.0, 4.0), (9.0, 0.5), (9.5, 1.0), (10.25, 3.0), (13.0, 1.0)]),
        (2.0, &[(2.0, 4.0), (6.013, 1.0), (6.5, 0.25), (6.75, 1.5), (8.0, 8.0), (14.0, 1.0)]),
        (30.0, &[(30.0, -1.0), (29.0, -2.0), (27.0, -4.0), (23.01, -0.5), (22.5, -1.0)]),
        (30.0, &[(30.0, -3.0), (24.0, -1.0), (23.2, -2.5), (20.0, -1.0)]),
    ];
    for tone in [true, false] {
        for (from, plan) in plans {
            let r = if tone {
                let mut r = Rig::new(1);
                let m = r.mono(sine(440.0, 0.4, 48000 * 40));
                r.clip(0, m, 0.0, 40.0, 0.0);
                r
            } else {
                beeps_rig(40)
            };
            let mut d = Deck::new(&r);
            let way = plan[0].1.signum();
            d.p.play(Time::from_secs(from), plan[0].1);
            d.settle();
            let t0 = d.host;
            // where it is at a moment, worked out here
            let at = |t: f64| -> f64 {
                let (mut x, mut left) = (from, t);
                for (k, (_, v)) in plan.iter().enumerate() {
                    let till = plan.get(k + 1).map_or(f64::MAX, |n| ((n.0 - x) / v).max(0.0));
                    if left <= till {
                        return x + left * v;
                    }
                    (x, left) = (plan[k + 1].0, left - till);
                }
                x
            };
            let (mut y, mut next) = (vec![], 1);
            while next < plan.len() || y.len() < 48000 {
                // (asked for a quarter of a second of what is heard before: as the player's side does)
                let now = y.len() as f64 / SR as f64;
                if next < plan.len() && (plan[next].0 - at(now)) / plan[next - 1].1 < 0.35 {
                    d.p.set_speed(plan[next].1.abs(), Time::from_secs(plan[next].0));
                    next += 1;
                    std::thread::sleep(Duration::from_millis(3));
                }
                y.extend(left(&d.pull(480)));
            }
            // (the last one plays for half a second)
            let last = {
                let mut t = 0.0;
                while (at(t) - plan[plan.len() - 1].0) * way < 0.5 {
                    t += 0.01;
                    if t > 60.0 {
                        panic!("never")
                    }
                }
                t
            };
            while (y.len() as f64) < last * SR as f64 {
                y.extend(left(&d.pull(480)));
            }
            assert_eq!(d.p.stats().underruns, 0, "{plan:?}");
            // the position (told for what has been heard up to now and what follows)
            for k in 1..40 {
                let t = last - 0.005 * k as f64;
                let pos = d.p.position_at(t0 + (t * 1e9) as u64).secs();
                let end = d.p.position_at(d.host).secs();
                assert!((pos - at(t)).abs() < 0.0003 * plan[plan.len() - 1].1.abs().max(1.0) || (end - pos) * way < 0.0, "{plan:?}: at {t:.3} s {pos:.5}, not {:.5}", at(t));
            }
            assert_eq!(d.p.speed(), plan[plan.len() - 1].1);
            if tone {
                assert!(roughness(&y) < CLICK, "{plan:?}: {:?}", roughest(&y));
                let least = y[2400..].chunks_exact(480).map(|c| rms(c) * 2f64.sqrt()).fold(f64::MAX, f64::min);
                assert!(least > 0.25, "{plan:?}: {least:.3}");
                for part in y[4800..].chunks_exact(24000) {
                    let (f, _) = tone_near(part, 440.0);
                    assert!(cents(f, 440.0).abs() < 8.0, "{plan:?}: {f:.2} Hz");
                }
            } else {
                // every beep that is heard is heard where the position says that it is (a beep is found at its beginning, or, backwards, at its end)
                let hits = begins(&y);
                assert!(hits.len() > 10, "{plan:?}: {}", hits.len());
                let mut off = 0.0f64;
                for h in &hits {
                    let t = *h as f64 / SR as f64;
                    let x = at(t);
                    let v = |t: f64| (at(t + 0.001) - at(t)).abs() / 0.001;
                    let beep = beep_near(x);
                    // (12 ms by which a stretcher looks, and the 10 ms of a grain, which runs at 1 whatever the speed is, now or just before: 22 ms of what
                    // is heard)
                    let fast = [t, t - 0.005, t - 0.01].iter().map(|t| v(*t)).fold(1.0, f64::max);
                    let d = (x - beep).abs() / fast;
                    off = off.max(d);
                    assert!(d < 0.022, "{plan:?}: a beep is heard at {x:.4}, {beep} was meant");
                }
                println!("{plan:?}: {} beeps, at most {:.1} ms off", hits.len(), off * 1e3);
            }
        }
    }
}
/// The position at moments of a deck that has been pulled up to now.
fn run_to(d: &mut Deck, t0: u64, secs: f64) {
    while d.host < t0 + (secs * 1e9) as u64 {
        d.pull(240);
    }
}
/// What is wanted and does not come: another wish takes its place, `pause`, `seek`, `play` and `scrub` drop it, without playing there is none; what has
/// passed is now; a direction stays.
#[test]
fn a_wanted_speed_is_replaced_and_dropped() {
    let start = |from: f64, v: f64| -> (Deck, u64) {
        let mut r = Rig::new(1);
        let m = r.mono(sine(440.0, 0.4, 48000 * 40));
        r.clip(0, m, 0.0, 40.0, 0.0);
        let d = Deck::new(&r);
        d.p.play(Time::from_secs(from), v);
        d.settle();
        let t0 = d.host;
        (d, t0)
    };
    let pos = |d: &Deck, t0: u64, t: f64| d.p.position_at(t0 + (t * 1e9) as u64).secs();
    let near = |a: f64, b: f64| assert!((a - b).abs() < 0.0005, "{a:.5}, not {b:.5}");
    let secs = Time::from_secs;
    let mean = || std::thread::sleep(Duration::from_millis(5));
    // the later wish counts, whether it is nearer or farther
    for (a, b, stays) in [((2.0, 3.0), (4.0, 2.5), false), ((4.0, 2.5), (2.0, 3.0), true)] {
        let (mut d, t0) = start(2.0, 1.0);
        d.p.set_speed(a.0, secs(a.1));
        d.p.set_speed(b.0, secs(b.1));
        mean();
        run_to(&mut d, t0, 1.5);
        near(pos(&d, t0, 1.45), if stays { 3.0 + 2.0 * 0.45 } else { 2.5 + 4.0 * 0.95 });
    }
    // passed: now, which is heard within what is mixed ahead; no jump
    let (mut d, t0) = start(2.0, 1.0);
    run_to(&mut d, t0, 0.5);
    d.p.set_speed(2.0, secs(1.0));
    mean();
    run_to(&mut d, t0, 1.0);
    let all: Vec<f64> = (0..990).map(|k| pos(&d, t0, k as f64 * 0.001)).collect();
    let steps: Vec<f64> = all.windows(2).map(|w| (w[1] - w[0]) / 0.001).collect();
    assert!(steps.iter().all(|s| (0.97..=2.03).contains(s)), "a jump");
    let when = steps.iter().position(|s| *s > 1.9).unwrap();
    assert!((500..640).contains(&when), "at {when} ms");
    assert!(steps[when + 2..].iter().all(|s| *s > 1.95));
    // dropped
    for how in 0..4 {
        let (mut d, t0) = start(2.0, 1.0);
        d.p.set_speed(2.0, secs(3.0));
        mean();
        run_to(&mut d, t0, 0.2);
        match how {
            0 => d.p.seek(secs(2.6), 1.0),
            1 => d.p.play(secs(2.6), 1.0),
            2 => {
                d.p.pause();
                d.p.play(secs(2.6), 1.0)
            }
            _ => {
                d.p.scrub(secs(2.6));
                mean();
                d.p.play(secs(2.6), 1.0)
            }
        }
        std::thread::sleep(Duration::from_millis(30));
        d.settle();
        let t1 = d.host;
        run_to(&mut d, t1, 1.0);
        // (what sounded fades out within 5 ms first)
        assert!((pos(&d, t1, 0.95) - 3.55).abs() < 0.006, "{how}: {}", pos(&d, t1, 0.95));
        assert_eq!(d.p.speed(), 1.0, "{how}");
    }
    // nothing plays: nothing is wanted, and nothing begins
    let (mut d, t0) = start(2.0, 1.0);
    run_to(&mut d, t0, 0.1);
    d.p.pause();
    d.p.set_speed(4.0, secs(0.0));
    mean();
    assert!(!d.p.is_playing());
    d.p.play(secs(5.0), 1.0);
    d.settle();
    let t1 = d.host;
    run_to(&mut d, t1, 0.5);
    assert!((pos(&d, t1, 0.4) - 5.4).abs() < 0.006, "{}", pos(&d, t1, 0.4));
    // backwards it stays, whatever sign the speed has; what is no speed is none
    for v in [2.0, -2.0] {
        let (mut d, t0) = start(10.0, -1.0);
        d.p.set_speed(v, secs(9.5));
        d.p.set_speed(f64::NAN, secs(9.9));
        d.p.set_speed(0.0, secs(9.9));
        mean();
        run_to(&mut d, t0, 1.0);
        near(pos(&d, t0, 0.95), 9.5 - 2.0 * 0.45);
    }
    // bounds
    let (mut d, t0) = start(2.0, 1.0);
    d.p.set_speed(400.0, secs(2.5));
    mean();
    run_to(&mut d, t0, 0.8);
    near(pos(&d, t0, 0.75), 2.5 + 16.0 * 0.25);
}
/// In a loop: what lies behind is reached when it comes round again, what lies behind its end is not.
#[test]
fn a_wanted_speed_in_a_loop() {
    let mut r = Rig::new(1);
    let m = r.mono(sine(440.0, 0.4, 48000 * 10));
    r.clip(0, m, 0.0, 10.0, 0.0);
    let secs = Time::from_secs;
    let go = |at: f64, v: f64| -> (Deck, u64) {
        let mut d = Deck::new(&r);
        d.p.set_loop(Some((secs(2.0), secs(4.0))));
        d.p.play(secs(3.0), 1.0);
        d.settle();
        let t0 = d.host;
        d.p.set_speed(v, secs(at));
        std::thread::sleep(Duration::from_millis(5));
        run_to(&mut d, t0, 2.4);
        (d, t0)
    };
    let pos = |d: &Deck, t0: u64, t: f64| d.p.position_at(t0 + (t * 1e9) as u64).secs();
    let (d, t0) = go(2.5, 2.0);
    for (t, want) in [(0.5, 3.5), (0.99, 3.99), (1.25, 2.25), (1.5, 2.5), (1.75, 3.0), (2.0, 3.5), (2.3, 2.1)] {
        assert!((pos(&d, t0, t) - want).abs() < 0.001, "{t}: {} not {want}", pos(&d, t0, t));
    }
    // (a cut at the end of a loop is one that it never comes to)
    for at in [4.5, 4.0, 4.005] {
        let (d, t0) = go(at, 2.0);
        for (t, want) in [(0.5, 3.5), (1.5, 2.5), (2.3, 3.3)] {
            assert!((pos(&d, t0, t) - want).abs() < 0.001, "{at}, {t}: {} not {want}", pos(&d, t0, t));
        }
        assert_eq!(d.p.speed(), 1.0, "{at}");
    }
    // a moment behind it is behind it: now, and not in a round
    let mut d = Deck::new(&r);
    d.p.set_loop(Some((secs(2.0), secs(4.0))));
    d.p.play(secs(3.0), 1.0);
    d.settle();
    let t0 = d.host;
    run_to(&mut d, t0, 0.4);
    d.p.set_speed(2.0, secs(3.3));
    std::thread::sleep(Duration::from_millis(5));
    run_to(&mut d, t0, 0.6);
    assert_eq!(d.p.speed(), 2.0);
}
/// With a monitoring offset the position turns where it was told, and the sound so much before it or behind it as the offset is; what is wanted outlives a
/// start that another offset makes.
#[test]
fn a_speed_changes_with_an_offset() {
    for ms in [-180.0f64, 0.0, 180.0] {
        let r = beeps_rig(20);
        let mut d = Deck::new(&r);
        d.p.set_offsets([(String::new(), ms)].into());
        d.p.play(Time::from_secs(2.0), 1.0);
        d.settle();
        let t0 = d.host;
        d.p.set_speed(2.0, Time::from_secs(3.0));
        std::thread::sleep(Duration::from_millis(5));
        let mut y = vec![];
        while y.len() < 96000 {
            if y.len() == 48000 {
                d.p.set_speed(1.0, Time::from_secs(4.0));
                std::thread::sleep(Duration::from_millis(5));
            }
            y.extend(left(&d.pull(480)));
        }
        // what the picture shows when the sound of a frame is heard: later by a positive offset (it waits), and the sound later by a negative one
        let shown = |t: f64| if t < 1.0 { 2.0 + t.max(0.0) } else if t < 1.5 { 3.0 + 2.0 * (t - 1.0) } else { 4.0 + t - 1.5 };
        let (picture, sound) = (ms.max(0.0) * 1e-3, (-ms).max(0.0) * 1e-3);
        for k in 1..19 {
            let t = k as f64 * 0.1;
            let pos = d.p.position_at(t0 + (t * 1e9) as u64).secs();
            assert!((pos - shown(t - picture)).abs() < 0.0005, "{ms} ms: at {t:.2} s {pos:.4}, not {:.4}", shown(t - picture));
        }
        let hits = begins(&y);
        assert!(hits.len() >= 7, "{ms}: {hits:?}");
        for h in &hits {
            let x = shown(*h as f64 / SR as f64 - sound);
            assert!((x - beep_near(x)).abs() < 0.03, "{ms} ms: a beep is heard where {x:.4} sounds");
        }
        assert_eq!(d.p.stats().underruns, 0);
    }
    // the position has turned and the sound has not when something else is played: the sound of that does not turn
    let r = beeps_rig(20);
    let mut d = Deck::new(&r);
    d.p.set_offsets([(String::new(), -400.0)].into());
    d.p.play(Time::from_secs(2.0), 1.0);
    d.settle();
    let t0 = d.host;
    d.p.set_speed(4.0, Time::from_secs(2.3));
    std::thread::sleep(Duration::from_millis(5));
    run_to(&mut d, t0, 0.35);
    assert_eq!(d.p.speed(), 4.0);
    d.p.play(Time::from_secs(5.1), 1.0);
    std::thread::sleep(Duration::from_millis(60));
    d.settle();
    let y = left(&d.pull(96000));
    let hits = begins(&y);
    // (what sounded fades out within 5 ms first)
    let x: Vec<f64> = hits.iter().map(|h| 5.1 + *h as f64 / SR as f64 - 0.4).collect();
    assert!(hits.len() >= 5 && x.iter().all(|x| (x - beep_near(*x)).abs() < 0.0065), "{x:?}");
    let mut r = Rig::new(1);
    let m = r.mono(sine(440.0, 0.4, 48000 * 10));
    r.clip(0, m, 0.0, 10.0, 0.0);
    let mut d = Deck::new(&r);
    d.p.play(Time::from_secs(2.0), 1.0);
    d.settle();
    let t0 = d.host;
    d.p.set_speed(2.0, Time::from_secs(3.0));
    run_to(&mut d, t0, 0.3);
    // (the clock of a deck is its own: the player asks the host's, at which nothing is heard any more)
    d.p.set_offsets([(String::new(), 40.0)].into());
    std::thread::sleep(Duration::from_millis(60));
    d.settle();
    let mut n = 0;
    while d.p.speed() == 1.0 && n < 4000 {
        d.pull(240);
        n += 1
    }
    assert_eq!(d.p.speed(), 2.0, "it is still wanted");
}
/// A clip of forty and of a hundred times (a time lapse with its sound) is silent, and what comes behind it is heard: playing goes on.
#[test]
fn the_fastest_clips_do_not_stop_the_player() {
    for speed in [40.0, 100.0] {
        let mut r = Rig::new(1);
        let mut x = sine(440.0, 0.4, 48000 * 210);
        x.chunks_mut(24000).for_each(|c| c[..2400].iter_mut().for_each(|s| *s *= 0.2));
        let m = r.mono(x);
        let c = r.clip(0, m, 0.0, 1.0, 0.0);
        r.edit(c, |c| c.speed = speed);
        r.clip(0, m, 1.0, 3.0, 10.0);
        let mut d = Deck::new(&r);
        d.p.play(Time::ZERO, 1.0);
        d.settle();
        let y = left(&d.pull(48000 * 2));
        assert!(rms(&y[12000..45000]) < 1e-6 && rms(&y[56000..]) > 0.2, "{speed}: {} {}", rms(&y[12000..45000]), rms(&y[56000..]));
        assert_eq!(d.p.stats().underruns, 0);
    }
}
#[test]
fn scrubbing_plays_short_grains() {
    let mut d = Deck::new(&tone_rig());
    let mut all = vec![];
    for k in 0..6 {
        d.p.scrub(Time::from_secs(1.0 + 0.3 * k as f64));
        std::thread::sleep(Duration::from_millis(30));
        let mut b = vec![0.0; 2048];
        d.p.pump(&mut b, d.host);
        d.host += 1024 * NS / SR as u64;
        all.extend(b);
        assert!((d.p.clock().0.secs() - (1.0 + 0.3 * k as f64)).abs() < 1e-6, "position stays put");
    }
    for _ in 0..20 {
        let mut b = vec![0.0; 1024];
        d.p.pump(&mut b, d.host);
        d.host += 512 * NS / SR as u64;
        all.extend(b);
        std::thread::sleep(Duration::from_millis(2));
    }
    let l = left(&all);
    assert!(peak(&l) > 0.2, "audible");
    assert!(peak(&l[l.len() - 4000..]) == 0.0, "stops by itself");
    assert!(roughness(&l) < CLICK, "{:?}", roughest(&l));
    assert_eq!(d.p.stats().underruns, 0);
    assert!(!d.p.is_playing());
}

/// A grain holds exactly the samples around the place, under its window, a quarter of it before: what a frame step is heard as.
#[test]
fn a_grain_is_the_mix_at_the_place() {
    let mut d = Deck::new(&ramp_rig());
    let n = (SR as usize * 80 / 1000).next_multiple_of(64);
    // frame by frame at 25 fps, and off the grid
    for at in [24_000i64, 25_920, 27_840, 100_001] {
        d.p.scrub(Time::from_scale(at, 48000));
        let t = Instant::now();
        while d.p.stats().queued < n as u64 && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_micros(200));
        }
        let mut b = vec![0.0; 2 * n];
        d.p.pump(&mut b, d.host);
        d.host += n as u64 * NS / SR as u64;
        let y = left(&b);
        let mut heard = 0;
        for (i, v) in y.iter().enumerate() {
            let e = (i.min(n - 1 - i) as f32 / (n / 5) as f32).min(1.0);
            let g = 0.5 - 0.5 * (std::f32::consts::PI * e).cos();
            let want = ((at - n as i64 / 4 + i as i64) % 48000) as f32 / 48000.0 * 0.5 * g;
            // the first 5 ms come in from silence (underrun fade of the device)
            assert!((v - want).abs() < 2e-5 || i < 256 && *v <= want + 2e-5, "at {at} sample {i}: {v} want {want}");
            heard += (i >= 256 && want > 0.01) as usize;
        }
        assert!(heard > n / 2, "{heard}");
    }
}
/// Five times round without a gap: every sample is the one of its place.
#[test]
fn five_loops_without_a_gap() {
    let mut d = Deck::new(&ramp_rig());
    d.p.set_loop(Some((Time::from_secs(1.0), Time::from_secs(1.5))));
    d.p.play(Time::from_secs(1.0), 1.0);
    d.settle();
    let y = left(&d.pull(24000 * 5 + 4800));
    let wrong = y.iter().enumerate().skip(400).filter(|(k, v)| (**v - (k % 24000) as f32 / 48000.0 * 0.5).abs() > 1e-6).count();
    assert_eq!((wrong, d.p.stats().underruns), (0, 0));
}
#[test]
fn looping_wraps_audio_and_clock() {
    let mut d = Deck::new(&ramp_rig());
    d.p.set_loop(Some((Time::from_secs(1.0), Time::from_secs(1.5))));
    d.p.play(Time::from_secs(1.25), 1.0);
    d.settle();
    let t0 = d.host;
    let y = left(&d.pull(72000));
    for k in [400usize, 11999, 12001, 24000, 47000, 71000] {
        let i = 48000 + (12000 + k) % 24000;
        assert!((y[k] - (i % 48000) as f32 / 48000.0 * 0.5).abs() < 1e-6, "{k}");
    }
    let pos = d.p.position_at(t0 + 5 * NS / 4).secs();
    assert!((pos - 1.0).abs() < 1e-3 || (pos - 1.5).abs() < 1e-3, "{pos}");
}

#[test]
fn edits_during_playback_are_heard_and_smooth() {
    let mut r = tone_rig();
    let mut d = Deck::new(&r);
    d.p.play(Time::ZERO, 1.0);
    d.settle();
    let mut y = d.pull(9600);
    r.strip(0, &[("volume", -20.0)]);
    let (p, s) = r.snap();
    d.p.set_project(&p, &s);
    y.extend(d.pull(24000));
    let l = left(&y);
    assert!(roughness(&l[300..]) < CLICK, "{:?}", roughest(&l[300..]));
    let end = rms(&l[l.len() - 4800..]) * 2f64.sqrt();
    assert!((db(end) - (db(0.4) - 20.0)).abs() < 0.2, "{}", db(end));
}

#[test]
fn fast_transport_commands_end_in_the_last_state() {
    let d = Deck::new(&tone_rig());
    for k in 0..150u64 {
        d.p.play(Time::from_secs(1.0), 1.0);
        // at any moment of the start on the mix thread
        std::thread::sleep(Duration::from_micros(k * 37 % 2500));
        d.p.pause();
        if k % 10 == 0 {
            // the mix thread answers: nothing is under way any more
            std::thread::sleep(Duration::from_millis(40));
            assert!(!d.p.is_playing(), "{k}");
        }
    }
    let t = Instant::now();
    while d.p.is_playing() && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(!d.p.is_playing());
    assert!((d.p.clock().0.secs() - 1.0).abs() < 1e-6);
    assert_eq!(d.p.stats().underruns, 0);
    // a jump right after play wins
    for _ in 0..20 {
        d.p.play(Time::from_secs(1.0), 1.0);
        d.p.seek(Time::from_secs(6.0), 1.0);
        let t = Instant::now();
        while !(d.p.is_playing() && d.p.clock().0.secs() >= 6.0) && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_micros(300));
        }
        assert!(d.p.clock().0.secs() >= 6.0 && d.p.clock().0.secs() < 6.2, "{}", d.p.clock().0.secs());
        d.p.pause();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn start_waits_a_moment_for_the_conform() {
    let mut r = Rig::new(1);
    let data: Vec<f32> = sine(110.0, 0.4, 48000 * 4);
    let m = r.mono(data.clone());
    r.clip(0, m, 0.0, 4.0, 0.0);
    let a = Arc::new(pn_audio::MemAsset::mono(SR, data));
    a.set_ready(0);
    r.assets.0.insert(m, a.clone());
    let mut d = Deck::new(&r);
    d.p.play(Time::from_secs(1.0), 1.0);
    std::thread::sleep(Duration::from_millis(40));
    a.set_ready(96000);
    d.settle();
    let y = left(&d.pull(9600));
    assert!(rms(&y[480..1440]) > 0.2, "sounds from the start: {}", rms(&y[480..1440]));
    // what does not arrive is silent, but playback starts
    d.p.pause();
    a.set_ready(0);
    let t = Instant::now();
    d.p.play(Time::from_secs(1.0), 1.0);
    d.settle();
    assert!(d.p.is_playing() && t.elapsed() < Duration::from_millis(1500));
    assert!(peak(&d.pull(2400)[1200..]) == 0.0);
}

#[test]
fn underruns_are_counted_and_land_softly() {
    let mut d = Deck::new(&tone_rig());
    d.p.play(Time::ZERO, 1.0);
    d.settle();
    let mut y = d.pull(4800);
    // drain faster than anything can refill
    let mut b = vec![0.0; 40000];
    d.p.pump(&mut b, d.host);
    y.extend(&b);
    // (the mix thread may manage to refill in between and run dry again)
    assert!(d.p.stats().underruns >= 1);
    let l = left(&y);
    assert!(roughness(&l) < 8e-3, "{:?}", roughest(&l));
}

#[test]
fn volume_is_smoothed_and_meters_follow_the_audible_audio() {
    let mut d = Deck::new(&tone_rig());
    d.p.play(Time::ZERO, 1.0);
    d.settle();
    d.pull(9600);
    d.p.set_volume(0.25);
    let y = left(&d.pull(9600));
    assert!((peak(&y[4800..]) - 0.1).abs() < 2e-3);
    assert!(roughness(&y) < CLICK);
}

#[test]
fn null_device_runs_in_real_time() {
    let r = tone_rig();
    let a = Arc::new(TestAssets(r.assets.0.clone()));
    let p = Player::new(PlayerConfig { rate: SR, device: DeviceChoice::Null, ..Default::default() }, a).unwrap();
    let (proj, seq) = r.snap();
    p.set_project(&proj, &seq);
    p.play(Time::from_secs(1.0), 1.0);
    let t = Instant::now();
    while !p.is_playing() && t.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(1));
    }
    std::thread::sleep(Duration::from_millis(100));
    let (a, ha) = p.clock();
    std::thread::sleep(Duration::from_millis(400));
    let (b, hb) = p.clock();
    let (d, h) = ((b - a).secs(), (hb - ha) as f64 * 1e-9);
    assert!((d - h).abs() < 0.004, "clock advanced {d} s in {h} s");
    let m = p.meters();
    assert!((m.master.peak[0] - 0.4).abs() < 0.01 && m.tracks.len() == 2, "{:?}", m.master);
    assert_eq!(p.stats().underruns, 0);
    let t = p.pause();
    assert!((p.clock().0 - t).abs().secs() < 1e-6);
    assert!(p.meters().master.peak[0] == 0.0);
}

/// Opens the real default device at zero volume. Run by hand: `cargo test -p pn-audio --test player -- --ignored`.
#[test]
#[ignore]
fn real_device_at_zero_volume() {
    let r = tone_rig();
    let a = Arc::new(TestAssets(r.assets.0.clone()));
    let p = Player::new(PlayerConfig { rate: SR, ..Default::default() }, a).unwrap();
    p.set_volume(0.0);
    let (proj, seq) = r.snap();
    p.set_project(&proj, &seq);
    p.play(Time::ZERO, 1.0);
    std::thread::sleep(Duration::from_millis(400));
    let (a, ha) = p.clock();
    std::thread::sleep(Duration::from_millis(1000));
    let (b, hb) = p.clock();
    println!("{:#?}", p.stats());
    println!("clock: {:.6} s in {:.6} s", (b - a).secs(), (hb - ha) as f64 * 1e-9);
    assert!(((b - a).secs() - (hb - ha) as f64 * 1e-9).abs() < 0.003);
    assert_eq!(p.stats().underruns, 0);
}
