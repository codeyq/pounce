//! Playback resolution by load: playing keeps its rate by drawing fewer pixels, never by skipping frames unseen. What is given up, and what it was
//! given up for, is there to be shown (I-5): the divisor, and the rate that was reached at full size.
use std::collections::VecDeque;

/// What playing at full size came to, as far as it was tried.
#[derive(Copy, Clone, Debug, Default, PartialEq, serde::Serialize)]
pub struct Reached {
    /// Frames per second that were shown before pixels were given up.
    pub fps: f32,
    /// That the timeline wants.
    pub wanted: f32,
}
#[derive(Debug)]
pub struct Adaptive {
    divisor: u32,
    /// (when, shown, dropped) of the last seconds.
    seen: VecDeque<(f64, u64, u64)>,
    /// Since when nothing was dropped.
    good: f64,
    /// Windows with drops in a row.
    bad: u32,
    /// When more pixels were tried last and were too many, and how long to wait before the next try.
    failed: Option<f64>,
    patience: f64,
    raised: Option<f64>,
    reached: Option<Reached>,
}
impl Default for Adaptive {
    fn default() -> Adaptive {
        Adaptive { divisor: 1, seen: VecDeque::new(), good: 0.0, bad: 0, failed: None, patience: FIRST, raised: None, reached: None }
    }
}
pub const MOST: u32 = 4;
/// Seconds between two looks.
const LOOK: f64 = 0.5;
/// Calm seconds before more pixels are tried; twice as many after each try that failed.
const FIRST: f64 = 6.0;
const LONGEST: f64 = 60.0;
impl Adaptive {
    /// Looks at the counters of playback (frames shown and dropped so far); what to divide the size by.
    pub fn look(&mut self, now: f64, shown: u64, dropped: u64, wanted: f32) -> u32 {
        match self.seen.back() {
            // another start of playback, or the counters were reset
            Some(l) if now - l.0 > 1.5 || shown < l.1 || dropped < l.2 => {
                self.seen.clear();
                self.bad = 0;
                self.good = now;
            }
            Some(l) if now - l.0 < LOOK => return self.divisor,
            _ => {}
        }
        if self.seen.is_empty() {
            self.good = now;
        }
        let last = self.seen.back().copied();
        self.seen.push_back((now, shown, dropped));
        if self.seen.len() > 8 {
            self.seen.pop_front();
        }
        let Some((t, s, d)) = last else { return self.divisor };
        let (lost, got) = (dropped - d, shown - s);
        // one frame late in half a second is an accident
        if lost >= 2 && lost * 20 >= lost + got {
            self.good = now;
            self.bad += 1;
            if let Some(at) = self.raised.take().filter(|at| now - at < 3.0) {
                // the try for more pixels failed: wait longer before the next
                self.failed = Some(at);
                self.patience = (self.patience * 2.0).min(LONGEST);
                return self.lower(now, t, got, wanted);
            }
            if self.bad >= 2 {
                return self.lower(now, t, got, wanted);
            }
        } else {
            self.bad = 0;
            if self.divisor > 1 && now - self.good > self.patience {
                self.divisor /= 2;
                self.good = now;
                self.raised = Some(now);
                if self.divisor == 1 {
                    self.reached = None
                }
            }
        }
        self.divisor
    }
    fn lower(&mut self, now: f64, since: f64, got: u64, wanted: f32) -> u32 {
        if self.divisor == 1 {
            self.reached = Some(Reached { fps: (got as f64 / (now - since).max(0.05)) as f32, wanted });
        }
        self.divisor = (self.divisor * 2).min(MOST);
        self.bad = 0;
        self.divisor
    }
    pub fn divisor(&self) -> u32 {
        self.divisor
    }
    /// Why there are fewer pixels: what playing at full size came to.
    pub fn reached(&self) -> Option<Reached> {
        self.reached.filter(|_| self.divisor > 1)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A machine that draws a full-size frame in `cost` frame times: plays `secs` at `fps`, returns (frames shown per second in the last five
    /// seconds, divisor at the end, changes).
    fn play(a: &mut Adaptive, cost: f64, fps: f64, secs: f64, from: f64) -> (f64, u32, u32) {
        let (mut shown, mut dropped, mut debt, mut changes, mut tail) = (0u64, 0u64, 0.0f64, 0, 0);
        let mut last = a.divisor();
        for i in 0..(secs * fps) as u64 {
            let now = from + i as f64 / fps;
            let c = cost / (last * last) as f64;
            debt += c;
            if debt <= 1.0 {
                shown += 1;
                tail += (now >= from + secs - 5.0 - 1e-9) as u64;
                debt = 0.0;
            } else {
                dropped += 1;
                debt = (debt - 1.0).max(0.0);
            }
            let d = a.look(now, shown, dropped, fps as f32);
            changes += (d != last) as u32;
            last = d;
        }
        (tail as f64 / 5.0, last, changes)
    }
    #[test]
    fn what_keeps_up_stays_whole() {
        let mut a = Adaptive::default();
        assert_eq!(play(&mut a, 0.9, 24.0, 30.0, 0.0), (24.0, 1, 0));
        assert_eq!(a.reached(), None);
    }
    /// play-perf-mode: a timeline three times over budget holds its rate.
    #[test]
    fn three_times_over_budget_holds_its_rate() {
        for fps in [24.0, 25.0, 60.0] {
            let mut a = Adaptive::default();
            let (got, d, _) = play(&mut a, 3.0, fps, 30.0, 0.0);
            assert!(got >= fps - 0.4 && d >= 2, "{fps}: {got} at 1/{d}");
            // and it says what it was given up for
            let r = a.reached().unwrap();
            assert!(r.fps < fps as f32 * 0.6 && r.wanted == fps as f32, "{r:?}");
        }
    }
    #[test]
    fn pixels_come_back_and_do_not_swing() {
        let mut a = Adaptive::default();
        play(&mut a, 3.0, 24.0, 20.0, 0.0);
        // cheap again
        let (got, d, _) = play(&mut a, 0.5, 24.0, 40.0, 30.0);
        assert_eq!((got, d, a.reached()), (24.0, 1, None));
        // just too much for half a size more: tries get rarer
        let mut a = Adaptive::default();
        let (got, _, changes) = play(&mut a, 3.0, 24.0, 300.0, 0.0);
        assert!(changes <= 20 && got >= 23.4, "{changes} {got}");
        let (_, _, later) = play(&mut a, 3.0, 24.0, 300.0, 300.0);
        assert!(later <= 10, "{later}");
    }
    #[test]
    fn an_accident_changes_nothing() {
        let mut a = Adaptive::default();
        for i in 0..200 {
            let now = i as f64 * 0.5;
            // a frame lost now and again
            assert_eq!(a.look(now, i * 12, i / 3, 24.0), 1);
        }
    }
}
