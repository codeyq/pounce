//! What is not heard because of its speed: the stretcher follows a source up to 16 times its speed, and one that hardly moves is faded away. The same
//! formulas as where it is played (`Stretcher::process`, the resampled voice); `tests/heard.rs` holds them against rendered sound.
use crate::stretch::FASTEST;
use pn_base::*;
use pn_model::{Clip, schemas};

/// How loud a source is (0 silent, 1 as it is) that is played at `speed` times (positive) with a pitch of so many semitones.
pub fn level(speed: f64, preserve: bool, semitones: f32) -> f64 {
    let pitched = semitones.abs() > 1e-3;
    if speed == 1.0 && !pitched {
        return 1.0;
    }
    // resampled: the speed is heard as pitch
    if !preserve && !pitched {
        return ((speed - 0.01) / 0.02).clamp(0.0, 1.0);
    }
    let p = 2f64.powf(semitones as f64 / 12.0);
    let ratio = if preserve { p } else { p * speed.clamp(0.02, 32.0) };
    let fast = if !preserve && ratio >= 31.9 { FASTEST + 1.0 } else { speed / ratio };
    ((speed - 0.02) / 0.04).clamp(0.0, 1.0) * (FASTEST + 1.0 - fast).clamp(0.0, 1.0)
}
/// A part of a clip, in time of its timeline, that is not heard as it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub from: Time,
    pub to: Time,
    /// The speed that is farthest from what can be followed.
    pub speed: f64,
    /// Nothing of it is heard; else it is quieter.
    pub silent: bool,
    /// With the pitch not kept it is heard, by so many octaves higher (lower).
    pub instead: Option<f64>,
}
/// The parts of a clip of an audio track that are silent or quieter by their speed. Nothing for one that stands: that has no sound.
pub fn parts(c: &Clip, rate: FrameRate) -> Vec<Part> {
    let ramp = c.remap.len() > 1;
    let def = &schemas::clip_audio();
    let pitch = |t: Time| c.audio.float(def, "pitch", t);
    let moves = c.audio.keys("pitch").is_some_and(|k| k.len() > 1);
    if c.freeze || c.dur.0 <= 0 || !ramp && (c.speed.abs() < 1e-3 || c.speed == 1.0 && !moves && pitch(Time::ZERO).abs() < 1e-3) {
        return vec![];
    }
    let one = |from: Time, to: Time| -> Option<Part> {
        let mid = from + (to - from) / 2;
        let v = c.speed_at(mid).abs();
        // one that stands in a ramp has no sound to be missed
        if v < 1e-3 {
            return None;
        }
        let st = pitch(mid - c.start + c.key_origin);
        let l = level(v, c.preserve_pitch, st);
        (l < 1.0).then(|| Part { from, to, speed: v, silent: l <= 0.0, instead: (c.preserve_pitch && level(v, false, st) > 0.0).then(|| v.log2() + st as f64 / 12.0) })
    };
    if !ramp && !moves {
        return one(c.start, c.end()).into_iter().collect();
    }
    let step = rate.frame_dur();
    let mut out: Vec<Part> = vec![];
    let mut t = c.start;
    while t < c.end() {
        let to = (t + step).min(c.end());
        if let Some(p) = one(t, to) {
            match out.last_mut().filter(|l| l.to == t && l.silent == p.silent && (l.speed > 1.0) == (p.speed > 1.0)) {
                Some(l) => {
                    l.to = p.to;
                    if if p.speed > 1.0 { p.speed > l.speed } else { p.speed < l.speed } {
                        (l.speed, l.instead) = (p.speed, p.instead)
                    }
                }
                None => out.push(p),
            }
        }
        t = to;
    }
    out
}
