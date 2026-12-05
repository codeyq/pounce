//! Sounds that keys play at once (the sampler of foley, aud-adr): kept in memory, started by a word from another thread, heard where the listener hears
//! (`listen::Ear`), as loud as the key was struck. A sound of a choke group ends those of its group that still sound (in 5 ms) where it begins. Nothing is
//! allocated, locked or freed where it is heard: a sound that has ended goes back to the side that started it.
use crossbeam_channel::{Receiver, Sender, bounded};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::*};

/// Interleaved stereo at the rate of the player.
pub type Sound = Arc<[f32]>;
/// A key that was struck.
pub struct Hit {
    pub sound: Sound,
    /// Linear: what the velocity says.
    pub gain: f32,
    /// 0: none.
    pub group: u8,
    /// Host time (ns) at which it begins; one that has passed begins at once.
    pub at: u64,
}
/// Sounds that may play at once; one more takes the place of the one that has played longest.
pub const VOICES: usize = 32;
/// How long a sound takes to end when another one of its group begins, seconds.
pub const CHOKE: f64 = 0.005;
pub struct Pads {
    tx: Sender<Hit>,
    rx: Receiver<Hit>,
    back: (Sender<Sound>, Receiver<Sound>),
    /// Hits sent and not yet taken, sounds that sound: while both are none the ear does nothing.
    waiting: AtomicU32,
    sounding: AtomicU32,
    heard: AtomicU64,
}
impl Default for Pads {
    fn default() -> Pads {
        let (tx, rx) = bounded(64);
        Pads { tx, rx, back: bounded(2 * VOICES + 64), waiting: AtomicU32::new(0), sounding: AtomicU32::new(0), heard: AtomicU64::new(0) }
    }
}
impl Pads {
    /// Plays a sound. False: too many wait to be heard (nobody listens).
    pub fn hit(&self, h: Hit) -> bool {
        // what has ended is freed here
        while self.back.1.try_recv().is_ok() {}
        let ok = self.tx.try_send(h).is_ok();
        if ok {
            self.waiting.fetch_add(1, Release);
        }
        ok
    }
    /// Hits that began to sound.
    pub fn heard(&self) -> u64 {
        self.heard.load(Acquire)
    }
    /// Sounds that sound now.
    pub fn sounding(&self) -> u32 {
        self.sounding.load(Acquire)
    }
}
#[derive(Default)]
struct Voice {
    sound: Option<Sound>,
    /// Frames of it that were heard.
    pos: usize,
    gain: f32,
    group: u8,
    start: u64,
    /// Host time at which it begins to end; how far it has ended (1: not at all).
    choke: Option<u64>,
    fade: f32,
}
/// The side of the device callback.
pub(crate) struct Voices {
    v: [Voice; VOICES],
    rate: f64,
}
impl Voices {
    pub fn new(rate: u32) -> Voices {
        Voices { v: std::array::from_fn(|_| Voice::default()), rate: rate as f64 }
    }
    /// Frame of a block of `host` at which host time `t` is reached.
    fn frame(&self, host: u64, t: u64, n: usize) -> usize {
        if t <= host { 0 } else { (((t - host) as f64 * self.rate * 1e-9).ceil() as usize).min(n) }
    }
    /// Adds what sounds to interleaved stereo whose first frame is heard at `host`.
    pub fn process(&mut self, p: &Pads, out: &mut [f32], host: u64) {
        if p.waiting.load(Acquire) == 0 && p.sounding.load(Relaxed) == 0 {
            return;
        }
        while let Ok(h) = p.rx.try_recv() {
            p.waiting.fetch_sub(1, AcqRel);
            if h.group > 0 {
                for v in self.v.iter_mut().filter(|v| v.sound.is_some() && v.group == h.group && v.choke.is_none()) {
                    v.choke = Some(h.at.max(host));
                }
            }
            let k = self.v.iter().position(|v| v.sound.is_none()).unwrap_or_else(|| (0..VOICES).max_by_key(|k| self.v[*k].pos).unwrap_or(0));
            if let Some(s) = self.v[k].sound.take() {
                let _ = p.back.0.try_send(s);
            } else {
                p.sounding.fetch_add(1, Release);
            }
            self.v[k] = Voice { sound: Some(h.sound), pos: 0, gain: h.gain, group: h.group, start: h.at, choke: None, fade: 1.0 };
        }
        let n = out.len() / 2;
        let step = (1.0 / (CHOKE * self.rate)) as f32;
        for k in 0..VOICES {
            let Some(s) = self.v[k].sound.clone() else { continue };
            let v = &self.v[k];
            let first = if v.pos == 0 { self.frame(host, v.start, n) } else { 0 };
            let fades = v.choke.map_or(n, |c| self.frame(host, c, n));
            if first >= n {
                continue;
            }
            let v = &mut self.v[k];
            if v.pos == 0 {
                p.heard.fetch_add(1, AcqRel);
            }
            let mut over = false;
            for i in first..n {
                if 2 * v.pos + 1 >= s.len() || v.fade <= 0.0 {
                    over = true;
                    break;
                }
                if i >= fades {
                    v.fade = (v.fade - step).max(0.0);
                }
                let g = v.gain * v.fade;
                out[2 * i] += s[2 * v.pos] * g;
                out[2 * i + 1] += s[2 * v.pos + 1] * g;
                v.pos += 1;
            }
            over |= 2 * v.pos + 1 >= s.len() || v.fade <= 0.0;
            drop(s);
            if over && let Some(s) = v.sound.take() {
                let _ = p.back.0.try_send(s);
                p.sounding.fetch_sub(1, AcqRel);
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const R: u32 = 48_000;
    fn ns(frames: u64) -> u64 {
        frames * 1_000_000_000 / R as u64
    }
    /// A hit begins at the frame of its time, as loud as it was struck; another of its group ends it there in 5 ms, one of no group does not; what ended
    /// goes back.
    #[test]
    fn a_hit_sounds_where_it_was_struck_and_its_group_ends_it() {
        let p = Pads::default();
        let mut v = Voices::new(R);
        let one: Sound = vec![1.0f32; 2 * 4000].into();
        let half: Sound = vec![0.5f32; 2 * 4000].into();
        let host = 1_000_000_000u64;
        let mut x = vec![0.0f32; 2 * 4096];
        let mut run = |v: &mut Voices, x: &mut Vec<f32>| {
            x.fill(0.0);
            for (k, b) in x.chunks_mut(2 * 256).enumerate() {
                v.process(&p, b, host + ns(256 * k as u64));
            }
        };
        // nothing: nothing is done
        run(&mut v, &mut x);
        assert!(x.iter().all(|s| *s == 0.0));
        assert!(p.hit(Hit { sound: one.clone(), gain: 0.5, group: 1, at: host + ns(100) }));
        assert!(p.hit(Hit { sound: half.clone(), gain: 1.0, group: 1, at: host + ns(1000) }));
        assert!(p.hit(Hit { sound: one.clone(), gain: 0.25, group: 0, at: host + ns(2000) }));
        run(&mut v, &mut x);
        let l = |i: usize| x[2 * i];
        assert_eq!((l(99), l(100), l(999)), (0.0, 0.5, 0.5), "begins at its frame, at half");
        // at 1000 the second begins and the first ends over 240 frames
        let n = (CHOKE * R as f64) as usize;
        assert!((l(1000) - (0.5 + 0.5 * (1.0 - 1.0 / n as f32))).abs() < 1e-4, "{}", l(1000));
        assert!((l(1000 + n / 2) - (0.5 + 0.25)).abs() < 0.01, "{}", l(1000 + n / 2));
        assert!((l(1000 + n + 1) - 0.5).abs() < 1e-5, "the first is over: {}", l(1000 + n + 1));
        // the third has no group: both sound
        assert_eq!((l(1999), l(2000)), (0.5, 0.75));
        assert_eq!(p.heard(), 3);
        // all of them end; what ended went back and is freed where hits are sent
        run(&mut v, &mut x);
        run(&mut v, &mut x);
        assert_eq!(p.sounding(), 0);
        assert!(p.hit(Hit { sound: half, gain: 1.0, group: 0, at: 0 }));
        assert_eq!(Arc::strong_count(&one), 1, "sounds that ended are not kept");
    }
}
