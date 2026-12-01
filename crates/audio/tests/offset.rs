//! The monitoring offset of an output device: it shifts what is seen against what is heard by exactly so much, at every speed, and nothing else.
mod common;
use common::*;
use pn_audio::{DeviceChoice, Player, PlayerConfig};
use pn_base::{FLICKS, Time};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

const NS: u64 = 1_000_000_000;
struct Deck {
    p: Arc<Player>,
    host: u64,
}
/// The silent clock has no identifier.
fn of(ms: f64) -> BTreeMap<String, f64> {
    BTreeMap::from([(String::new(), ms)])
}
impl Deck {
    fn new(ms: f64) -> Deck {
        // every sample value encodes its position
        let mut r = Rig::new(1);
        let m = r.mono((0..48000 * 20).map(|i| (i % 48000) as f32 / 48000.0 * 0.5 + 0.1).collect());
        r.clip(0, m, 0.0, 20.0, 0.0);
        let a = Arc::new(TestAssets(r.assets.0.clone()));
        let p = Player::new(PlayerConfig { rate: SR, device: DeviceChoice::Manual, offsets: of(ms), ..Default::default() }, a).unwrap();
        let (proj, seq) = r.snap();
        p.set_project(&proj, &seq);
        Deck { p, host: 10 * NS }
    }
    /// What comes out, and the position that is shown when each frame is audible.
    fn pull(&mut self, frames: usize) -> (Vec<f32>, Vec<Time>) {
        let (mut out, mut at) = (vec![0.0; frames * 2], vec![]);
        for c in out.chunks_mut(512) {
            let n = (c.len() / 2) as u64;
            let t = Instant::now();
            while self.p.stats().queued < n && t.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_micros(200));
            }
            self.p.pump(c, self.host);
            at.extend((0..n).map(|i| self.p.position_at(self.host + i * NS / SR as u64)));
            self.host += n * NS / SR as u64;
        }
        (out.chunks_exact(2).map(|f| f[0]).collect(), at)
    }
    fn play(&mut self, from: f64, speed: f64) {
        self.p.play(Time::from_secs(from), speed);
        let t = Instant::now();
        while !self.p.is_playing() && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_micros(200));
        }
    }
}
/// Frames of an offset.
fn frames(ms: f64) -> i64 {
    (ms * SR as f64 / 1000.0).round() as i64
}
fn near(a: Time, b: Time, speed: f64) -> bool {
    (a - b).0.abs() as f64 <= FLICKS as f64 / SR as f64 * (1.0 + speed.abs())
}
#[test]
fn picture_and_sound_are_shifted_by_exactly_that() {
    for speed in [1.0, 0.5, 2.0, 1.25, 4.0, -1.0, -2.0] {
        let mut d = Deck::new(0.0);
        d.play(8.0, speed);
        let (sound, shown) = d.pull(24000);
        assert!(near(shown[12000], Time::from_secs(8.0 + 0.25 * speed), speed), "{speed}: {}", shown[12000].secs());
        for ms in [40.0, 120.0, 333.0, 500.0, -7.0, -40.0, -150.0, -333.0, -500.0] {
            let n = frames(ms);
            let mut d = Deck::new(ms);
            d.play(8.0, speed);
            let (s, v) = d.pull(24000 + n.unsigned_abs() as usize);
            let (late, quiet) = (n.max(0) as usize, (-n).max(0) as usize);
            // the sound is the same, only later when the picture has to come first
            assert!(s[..quiet].iter().all(|x| *x == 0.0), "{speed} {ms}: silence before it");
            if let Some(i) = (0..24000).find(|i| s[quiet + i] != sound[*i]) {
                panic!("{speed} {ms}: sample {i}: {} and {}", s[quiet + i], sound[i]);
            }
            // when sample i is heard: shown is what was shown with it before, and `ms` more or less
            for i in (0..24000).step_by(97) {
                let want = shown[i] - Time::from_secs(ms * 1e-3 * speed);
                let got = v[quiet + i];
                if i < late {
                    assert!(near(got, Time::from_secs(8.0), speed), "{speed} {ms}: the picture waits for the sound at {i}: {}", got.secs());
                } else {
                    assert!(near(got, want, speed), "{speed} {ms}: at {i} {} not {}", got.secs(), want.secs());
                }
            }
            // and it never jumps
            let step = FLICKS as f64 / SR as f64 * speed;
            for w in v.windows(2) {
                let d = (w[1] - w[0]).0 as f64;
                assert!(d * speed.signum() >= -2.0 && (d - step).abs() <= step.abs() + 2.0, "{speed} {ms}: {} {}", w[0].secs(), w[1].secs());
            }
        }
    }
}
/// Pausing shows what was seen; playing on goes on from there.
#[test]
fn pausing_stays_where_the_picture_is() {
    for ms in [0.0, 200.0, -200.0] {
        let mut d = Deck::new(ms);
        d.play(3.0, 1.0);
        let (_, v) = d.pull(24000);
        let shown = d.p.position_at(d.host);
        let before = v.last().unwrap();
        assert!(near(shown, *before + Time::from_scale(1, SR as i64), 1.0), "{ms}");
        // the host clock of `pause` is the real one; what was heard last counts
        let t = d.p.pause();
        assert!((t - shown).abs() <= Time::from_secs(0.2) && near(d.p.position_at(d.host + NS), t, 1.0), "{ms}: {} {}", t.secs(), shown.secs());
        d.play(t.secs(), 1.0);
        let (_, v) = d.pull(4800);
        assert!(near(v[0], t, 1.0), "{ms}: {} {}", v[0].secs(), t.secs());
    }
}
/// In a loop it is wrapped like the position.
#[test]
fn loops_are_kept() {
    for ms in [0.0, 60.0, -60.0] {
        let mut d = Deck::new(ms);
        d.p.set_loop(Some((Time::from_secs(2.0), Time::from_secs(2.25))));
        d.play(2.0, 1.0);
        let (s, v) = d.pull(48000);
        let quiet = frames(ms).min(0).unsigned_abs() as usize;
        // (the picture of a positive one has waited by then)
        for i in (4000..40000).step_by(501) {
            let heard = ((s[quiet + i] - 0.1) / 0.5) as f64;
            let sound = 2.0 + (i as f64 / 48000.0) % 0.25;
            assert!((heard - (sound - 2.0)).abs() < 1e-3, "{ms}: {i} {heard}");
            let want = 2.0 + (sound - 2.0 - ms * 1e-3).rem_euclid(0.25);
            let got = v[quiet + i].secs();
            assert!((got - want).abs() < 1e-3 || (got - want).abs() > 0.249, "{ms}: {i} {got} {want}");
        }
    }
}
/// Another offset while it plays: picture and sound start again where the picture is, and are then shifted by the new one.
#[test]
fn it_changes_while_playing() {
    let mut d = Deck::new(0.0);
    d.play(3.0, 1.0);
    d.pull(9600);
    for ms in [250.0, -120.0, 0.0] {
        let now = d.p.position_at(d.host);
        d.p.set_offsets(of(ms));
        let t = Instant::now();
        while !d.p.is_playing() && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_micros(200));
        }
        let (s, v) = d.pull(48000);
        // a paused host clock: at most what one device buffer holds is gone back
        assert!((v[0] - now).abs() < Time::from_secs(0.25), "{ms}: {} {}", v[0].secs(), now.secs());
        assert!(v.windows(2).all(|w| w[1] >= w[0]), "{ms}: it never goes back");
        for i in [30000usize, 40000, 47000] {
            let heard = ((s[i] - 0.1) / 0.5) as f64;
            let shown = v[i].secs().rem_euclid(1.0);
            let shift = (heard - shown).rem_euclid(1.0);
            let want = (ms * 1e-3f64).rem_euclid(1.0);
            assert!((shift - want).abs() < 1e-3 || (shift - want).abs() > 0.999, "{ms}: heard {heard} shown {shown}");
        }
    }
}
/// Only the device that plays is asked; more than half a second is not a monitoring offset.
#[test]
fn each_device_has_its_own() {
    let mut d = Deck::new(0.0);
    d.p.set_offsets(BTreeMap::from([("Speakers".to_string(), 300.0)]));
    assert_eq!(d.p.offset(), 0.0);
    d.play(3.0, 1.0);
    let (s, v) = d.pull(9600);
    assert!(((s[6000] - 0.1) / 0.5 - v[6000].secs().rem_euclid(1.0) as f32).abs() < 1e-3);
    d.p.set_offsets(BTreeMap::from([("Speakers".to_string(), 300.0), (String::new(), 9000.0)]));
    assert_eq!(d.p.offset(), 500.0);
    d.p.set_offsets(BTreeMap::from([(String::new(), f64::NAN)]));
    assert_eq!(d.p.offset(), 0.0);
}
/// The meters move with what is heard: silence before the sound is silence.
#[test]
fn meters_follow() {
    let mut d = Deck::new(-400.0);
    d.play(3.0, 1.0);
    d.pull(4800);
    assert!(d.p.meters().master.peak[0] < 1e-4, "{:?}", d.p.meters().master.peak);
}
