//! aud-monitor-control: what comes out of a device. The matrix of every mode, the levels of the room, trims, delays and test signals, channel by channel, and a bus
//! that is heard instead of the main output. No device of the Mac: a virtual one is asked for its sound.
mod common;
use common::*;
use pn_audio::device::ports::{Ports, Virtual};
use pn_audio::listen::{DELAY_MAX, Generator, LISTEN_MODES, ListenMode, Signal};
use pn_audio::{DeviceChoice, Mixer, Player, PlayerConfig, RenderOpts};
use pn_base::*;
use pn_model::*;
use std::sync::Arc;
use std::time::{Duration, Instant};

const NS: u64 = 1_000_000_000;
struct Deck {
    p: Arc<Player>,
    hw: Arc<Virtual>,
    host: u64,
}
impl Deck {
    fn new(r: &Rig, channels: u32, pair: [u32; 2]) -> Deck {
        let hw = Virtual::new();
        hw.plug(Virtual::device("desk", channels));
        let a = Arc::new(TestAssets(r.assets.0.clone()));
        let cfg = PlayerConfig { rate: SR, device: DeviceChoice::Default, ports: Ports::from(hw.clone()), pairs: [("desk".to_string(), pair)].into(), ..Default::default() };
        let p = Player::new(cfg, a).unwrap();
        let (proj, seq) = r.snap();
        p.set_project(&proj, &seq);
        Deck { p, hw, host: 10 * NS }
    }
    /// The next frames of every channel of the device.
    fn pull(&mut self, frames: usize) -> Vec<f32> {
        let mut out = vec![];
        let mut left = frames;
        while left > 0 {
            let n = left.min(256);
            let t = Instant::now();
            while self.p.is_playing() && self.p.stats().queued < n as u64 && t.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_micros(200));
            }
            out.extend(self.hw.pump(n, self.host).unwrap());
            self.host += n as u64 * NS / SR as u64;
            left -= n;
        }
        out
    }
    fn play(&mut self) {
        self.p.play(Time::ZERO, 1.0);
        let t = Instant::now();
        while !self.p.is_playing() && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_micros(200));
        }
        self.pull(4800);
    }
}
fn channel(x: &[f32], channels: usize, k: usize) -> Vec<f32> {
    x.iter().skip(k).step_by(channels).copied().collect()
}
fn level(x: &[f32]) -> f64 {
    db(rms(x).max(1e-12))
}
/// Left 440 Hz at 0.2, right 1000 Hz at 0.1: in whole turns of 4800 frames, so that the two can be told apart by their product with a sine.
fn rig() -> Rig {
    let n = SR as usize * 60;
    let mut x = vec![0.0f32; 2 * n];
    for i in 0..n {
        let t = i as f64 / SR as f64 * std::f64::consts::TAU;
        x[2 * i] = ((440.0 * t).sin() * 0.2) as f32;
        x[2 * i + 1] = ((1000.0 * t).sin() * 0.1) as f32;
    }
    let mut r = Rig::new(1);
    let m = r.media(2, x);
    r.clip(0, m, 0.0, 60.0, 0.0);
    r
}
/// Amplitude of a frequency.
fn tone(x: &[f32], hz: f64) -> f64 {
    let (mut a, mut b) = (0.0, 0.0);
    for (i, v) in x.iter().enumerate() {
        let t = i as f64 / SR as f64 * std::f64::consts::TAU * hz;
        a += *v as f64 * t.sin();
        b += *v as f64 * t.cos();
    }
    2.0 * a.hypot(b) / x.len() as f64
}
fn near(is: f64, want: f64) -> bool {
    if want < 1e-9 { is < 1e-6 } else { db(is / want).abs() < 0.05 }
}
/// Every way from a side of the programme to a channel of the device, with every mode, trim, dim and level: to 0.05 dB.
#[test]
fn the_matrix_is_what_the_room_says() {
    let mut d = Deck::new(&rig(), 8, [6, 3]);
    d.play();
    let l = d.p.listen().clone();
    let mut looked = 0;
    for (n, m) in LISTEN_MODES.into_iter().enumerate() {
        for (trim, dim, lv, reference) in [([0.0f32, 0.0], 0.0f32, 0.0f32, false), ([-3.5, 1.25], 0.0, -7.0, false), ([2.0, -11.0], -20.0, -3.0, false), ([0.0, -1.0], -12.0, 5.0, true)] {
            l.set_mode(m);
            l.set_speakers(trim, [0.0; 2]);
            l.set_dim(pn_audio::dsp::math::lin(dim));
            l.set_level(lv);
            l.set_reference(-9.25);
            l.to_reference(reference);
            d.pull(960);
            let x = d.pull(4800);
            let g = 10f64.powf((dim + if reference { -9.25 } else { lv }) as f64 / 20.0);
            let k = [[1.0, 0.0, 0.0, 1.0], [0.5, 0.5, 0.5, 0.5], [1.0, 0.0, 1.0, 0.0], [0.0, 1.0, 0.0, 1.0], [0.5, 0.5, 0.5, 0.5], [0.0, 1.0, 1.0, 0.0]][n];
            for c in 0..8 {
                let y = channel(&x, 8, c);
                let side = match c {
                    5 => 0,
                    2 => 1,
                    _ => {
                        assert!(y.iter().all(|v| *v == 0.0), "{m:?} channel {}", c + 1);
                        continue;
                    }
                };
                let t = 10f64.powf(trim[side] as f64 / 20.0);
                for (hz, amp, i) in [(440.0, 0.2, 0), (1000.0, 0.1, 1)] {
                    let want = amp * k[2 * side + i] * g * t;
                    assert!(near(tone(&y, hz), want), "{m:?} channel {} {hz}: {} of {want}", c + 1, tone(&y, hz));
                    looked += 1;
                }
            }
            if m == ListenMode::Side {
                // the right is taken away from the left, not added
                let y = channel(&x, 8, 5);
                assert!(y.iter().all(|v| v.abs() < 1.0));
            }
        }
    }
    assert_eq!(looked, 6 * 4 * 4);
    l.set_mode(ListenMode::Stereo);
    l.to_reference(false);
    l.set_mute(true);
    d.pull(960);
    assert!(d.pull(960).iter().all(|v| *v == 0.0));
    // what is heard is turned, what is measured is not
    let m = d.p.meters();
    assert!(near(m.master.peak[0] as f64, 0.2), "{:?}", m.master);
    l.set_mute(false);
}
/// Delays are whole frames, each loudspeaker its own, and a new one does not click.
#[test]
fn loudspeakers_wait() {
    let mut d = Deck::new(&rig(), 2, [0, 0]);
    d.play();
    let l = d.p.listen().clone();
    let before = d.pull(9600);
    l.set_speakers([0.0; 2], [12.5, 100.0]);
    let x = d.pull(9600);
    let jump = |x: &[f32], c: usize| channel(x, 2, c).windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    for c in 0..2 {
        assert!(jump(&x, c) < 1.3 * jump(&before, c), "{c}: {} of {}", jump(&x, c), jump(&before, c));
    }
    let x = d.pull(24000);
    // where the programme is now is known from the one that is not late
    l.set_speakers([0.0; 2], [0.0; 2]);
    for (c, late, hz) in [(0usize, 600i64, 440.0), (1, (DELAY_MAX * SR as f64) as i64, 1000.0)] {
        // the phase against a sine that goes on from the beginning of what was pulled before
        let phase = |x: &[f32], at: i64| {
            let (mut a, mut b) = (0.0f64, 0.0f64);
            for (i, v) in x[..4800].iter().enumerate() {
                let t = (at + i as i64) as f64 / SR as f64 * std::f64::consts::TAU * hz;
                a += *v as f64 * t.sin();
                b += *v as f64 * t.cos();
            }
            b.atan2(a)
        };
        let p = phase(&channel(&before, 2, c), 0) - phase(&channel(&x, 2, c), 19200);
        let want = late as f64 / SR as f64 * hz * std::f64::consts::TAU;
        let off = (p - want).rem_euclid(std::f64::consts::TAU);
        let off = off.min(std::f64::consts::TAU - off) / (hz * std::f64::consts::TAU) * SR as f64;
        assert!(off < 0.05, "{c}: {off} frames");
    }
}
fn generator(signal: Signal, level: f32) -> Generator {
    Generator { signal, level, ..Default::default() }
}
/// "generator levels exact within 0.05 dB", each signal at several levels and rates of the player, on the sides that are asked for, through trim and level.
#[test]
fn test_signals_are_as_loud_as_they_say() {
    let mut d = Deck::new(&rig(), 2, [0, 0]);
    d.play();
    let l = d.p.listen().clone();
    for (lv, trim) in [(-20.0f32, [0.0f32, 0.0]), (-6.0, [-2.0, 3.0]), (-43.5, [1.0, -30.0])] {
        l.set_speakers(trim, [0.0; 2]);
        for hz in [60.0f32, 1000.0, 12500.0] {
            l.set_generator(Generator { hz, ..generator(Signal::Tone, lv) });
            d.pull(4800);
            let x = d.pull(48000);
            for c in 0..2 {
                let is = level(&channel(&x, 2, c)) + 20.0 * 2f64.sqrt().log10();
                assert!((is - (lv + trim[c]) as f64).abs() < 0.05, "tone {hz} at {lv}: {is}");
                assert!(near(tone(&channel(&x, 2, c), hz as f64), 10f64.powf((lv + trim[c]) as f64 / 20.0)), "{hz}");
            }
        }
        for s in [Signal::Pink, Signal::White] {
            l.set_generator(generator(s, lv));
            d.pull(9600);
            let x = d.pull(1 << 18);
            for c in 0..2 {
                let is = level(&channel(&x, 2, c)) + 20.0 * 2f64.sqrt().log10();
                assert!((is - (lv + trim[c]) as f64).abs() < 0.05, "{s:?} at {lv}: {is}");
            }
        }
        l.set_generator(generator(Signal::Beep, lv));
        d.pull(9600);
        let x = d.pull(96000);
        let y = channel(&x, 2, 0);
        // two beeps in two seconds, each of a tenth of a second; the level is that of its middle
        let loud: Vec<usize> = y.chunks(480).enumerate().filter(|(_, c)| rms(c) > 1e-5).map(|x| x.0).collect();
        assert!((20..=24).contains(&loud.len()), "{loud:?}");
        let mid = y.chunks(480).map(rms).fold(0.0, f64::max);
        assert!((db(mid) + 20.0 * 2f64.sqrt().log10() - (lv + trim[0]) as f64).abs() < 0.05, "beep {}", db(mid));
    }
    l.set_speakers([0.0; 2], [0.0; 2]);
    l.set_generator(Generator { to: [false, true], ..generator(Signal::Tone, -20.0) });
    d.pull(4800);
    let x = d.pull(4800);
    assert!(channel(&x, 2, 0).iter().all(|v| *v == 0.0) && near(tone(&channel(&x, 2, 1), 1000.0), 0.1));
    // off: the programme again, as it was
    l.set_generator(generator(Signal::Off, -20.0));
    d.pull(4800);
    let x = d.pull(4800);
    assert!(near(tone(&channel(&x, 2, 0), 440.0), 0.2) && tone(&channel(&x, 2, 1), 440.0) < 1e-6);
    // it also sounds when nothing plays
    d.p.pause();
    d.pull(9600);
    l.set_generator(generator(Signal::Tone, -20.0));
    d.pull(4800);
    assert!(near(tone(&channel(&d.pull(4800), 2, 0), 1000.0), 0.1));
}
/// Pink has as much in every third of an octave, white as much in every hertz; nothing below 20 Hz and above 20 kHz.
#[test]
fn noise_has_its_colour() {
    let mut d = Deck::new(&rig(), 2, [0, 0]);
    let l = d.p.listen().clone();
    for s in [Signal::Pink, Signal::White] {
        l.set_generator(generator(s, -20.0));
        d.pull(9600);
        let x = channel(&d.pull(1 << 18), 2, 0);
        let n = x.len();
        let mut f = pn_audio::dsp::fft::RealFft::<f32>::new(n);
        let (mut re, mut im) = (vec![0.0; n / 2 + 1], vec![0.0; n / 2 + 1]);
        f.forward(&x, &mut re, &mut im);
        let band = |lo: f64, hi: f64| -> f64 {
            let at = |h: f64| (h * n as f64 / SR as f64).round() as usize;
            (at(lo)..at(hi)).map(|k| (re[k] as f64).powi(2) + (im[k] as f64).powi(2)).sum::<f64>()
        };
        let thirds: Vec<f64> = (0..27).map(|k| 31.5 * 2f64.powf(k as f64 / 3.0)).map(|c| 10.0 * (band(c * 2f64.powf(-1.0 / 6.0), c * 2f64.powf(1.0 / 6.0)) / if s == Signal::White { c } else { 1.0 }).log10()).collect();
        let (lo, hi) = thirds.iter().fold((f64::MAX, f64::MIN), |r, v| (r.0.min(*v), r.1.max(*v)));
        assert!(hi - lo < 0.6, "{s:?}: {thirds:?}");
        assert!(band(0.0, 19.0) + band(20100.0, 23900.0) < 1e-6 * band(20.0, 20000.0), "{s:?}");
    }
}
/// A bus is heard at the moment at which it is in the main output, whatever latency lies between them; the meters stay with the main output; and it comes and goes
/// without a click.
#[test]
fn a_bus_is_heard_instead() {
    let n = SR as usize * 2;
    let mut r = Rig::new(3);
    for t in 0..3 {
        let m = r.media(2, stereo_noise(40 + t as u64, 0.1, n));
        r.clip(t, m, 0.0, 2.0, 0.0);
    }
    let ids: Vec<Id> = (0..2).map(|_| r.p.new_id()).collect();
    for id in &ids {
        r.seq_mut().buses.push(Arc::new(Bus { id: *id, name: format!("b{id}"), ..Default::default() }));
    }
    r.track_mut(0).feed.out = ids[0];
    r.track_mut(1).feed.out = ids[0];
    r.track_mut(2).feed.out = ids[1];
    let s = schemas::track_audio();
    let late = |kind: &str, id: Id| Effect { id, kind: kind.into(), ..Effect::new(id, kind) };
    let (a, b) = (r.p.new_id(), r.p.new_id());
    {
        let x = r.seq_mut().bus_mut(ids[0]).unwrap();
        x.audio.set_f(s, "volume", -6.0).unwrap();
        x.afx.push(late("de_click", a));
    }
    r.seq_mut().bus_mut(ids[1]).unwrap().audio.set_f(s, "volume", -3.0).unwrap();
    r.seq_mut().master_fx.push(late("de_click", b));
    // alone it is what comes out when nothing else goes to the main output and that does nothing: the same chain, at the same moment
    let alone = |bus: Id| {
        let mut q = r.p.clone();
        let s = q.seq_mut(r.seq).unwrap();
        s.audio.iter_mut().filter(|t| t.feed.out != bus).for_each(|t| Arc::make_mut(t).muted = true);
        let q = Arc::new(q);
        let s = q.seq(r.seq).unwrap().clone();
        let mut out = vec![0.0; 2 * n];
        Mixer::new(SR).render(&q, &s, 0, &mut out, &r.assets, &RenderOpts { offline: true, ..Default::default() });
        out
    };
    let (p, q) = r.snap();
    for bus in &ids {
        for start in [0i64, 4801, 30000] {
            let mut m = Mixer::new(SR);
            let mut out = vec![0.0; 2 * 24000];
            let want = alone(*bus);
            let o = RenderOpts { offline: true, listen: *bus, ..Default::default() };
            let f = m.render(&p, &q, start, &mut out, &r.assets, &o).clone();
            let want = &want[2 * start as usize..][..out.len()];
            let miss = out.iter().zip(want).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
            assert!(miss < 2e-5, "bus {bus} from {start}: {miss}");
            let mut main = vec![0.0; out.len()];
            let g = Mixer::new(SR).render(&p, &q, start, &mut main, &r.assets, &RenderOpts { offline: true, ..Default::default() }).clone();
            assert_eq!((f.master.peak, f.loudness.momentary), (g.master.peak, g.loudness.momentary));
            assert!(main.iter().zip(&out).any(|(a, b)| (a - b).abs() > 0.01));
        }
    }
    // a bus that is not there: the main output
    let mut out = vec![0.0; 9600];
    Mixer::new(SR).render(&p, &q, 0, &mut out, &r.assets, &RenderOpts { offline: true, listen: 99999, ..Default::default() });
    assert_eq!(out, r.render(0, 4800));
    // while it plays: every change is a fade of 11 ms, and comes to rest at the very sound
    let mut tones = Rig::new(2);
    for (t, hz) in [(0, 200.0), (1, 310.0)] {
        let m = tones.mono(sine(hz, 0.3, n));
        tones.clip(t, m, 0.0, 2.0, 0.0);
    }
    let id = tones.p.new_id();
    tones.seq_mut().buses.push(Arc::new(Bus { id, ..Default::default() }));
    tones.track_mut(0).feed.out = id;
    let mut d = Deck::new(&tones, 2, [0, 0]);
    d.play();
    let steep = |x: &[f32]| channel(x, 2, 0).windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    let was = steep(&d.pull(4800));
    for to in [id, 0, id, 99999, 0] {
        d.p.listen_at(to);
        assert_eq!(d.p.listens_at(), to);
        let x = d.pull(9600);
        assert!(steep(&x) < 1.2 * was, "to {to}: {} of {was}", steep(&x));
        let y = channel(&d.pull(4800), 2, 0);
        assert!(near(tone(&y, 200.0), 0.3), "to {to}: {}", tone(&y, 200.0));
        assert!(near(tone(&y, 310.0), if to == id { 0.0 } else { 0.3 }), "to {to}: {}", tone(&y, 310.0));
    }
}
