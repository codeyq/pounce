//! Following time code that comes in (aud-chase): words that were read (`crate::ltc::Reader`) become a line from samples of the clock that read
//! them to frames, which is said with an offset while it holds, runs on by itself for a while when the code stops coming (freewheel), and is let go
//! after that. Nothing is allocated: it may run where sound comes in.
use crate::ltc::{Found, per_day};
use pn_base::FrameRate;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// No code.
    #[default]
    Off,
    /// Words come, but not yet enough in a row.
    Locking,
    Locked,
    /// No word came for a while: the line runs on.
    Freewheel,
}
/// Where the code is: its frame at a sample, with the offset, and how fast it runs.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Position {
    /// Frames from midnight at the rate of the words, with the fraction, the offset added.
    pub frame: f64,
    /// Words a second over the rate.
    pub speed: f64,
    pub state: State,
}
pub struct Chase {
    rate: FrameRate,
    sample_rate: f64,
    /// Frames added to what the code says.
    pub offset: f64,
    /// Frames that the line runs on without code.
    pub freewheel: f64,
    /// Words in a row that agree before it holds.
    pub needed: u32,
    state: State,
    /// The line: frame `f0` at sample `t0`, `per` samples a frame.
    f0: f64,
    t0: f64,
    per: f64,
    last: f64,
    good: u32,
    /// Frames from one time that comes to the next: 1 of LTC, 2 of MIDI time code.
    spacing: f64,
    /// 1 forwards, -1 backwards.
    way: f64,
    /// A word that said another place while the line held: (frame, sample). One of them was read wrong; with the next one that goes on from it, it is elsewhere.
    odd: Option<(f64, f64)>,
}
impl Chase {
    pub fn new(rate: FrameRate, sample_rate: u32) -> Chase {
        let per = sample_rate as f64 / rate.fps();
        Chase {
            rate,
            sample_rate: sample_rate as f64,
            offset: 0.0,
            freewheel: 15.0,
            needed: 4,
            state: State::Off,
            f0: 0.0,
            t0: 0.0,
            per,
            last: f64::NEG_INFINITY,
            good: 0,
            spacing: 1.0,
            way: 1.0,
            odd: None,
        }
    }
    /// Frames from one time that comes to the next, where it is known before two have come (MIDI time code: 2).
    pub fn every(mut self, frames: f64) -> Chase {
        self.spacing = frames;
        self
    }
    pub fn rate(&self) -> FrameRate {
        self.rate
    }
    /// A word that was read, at its sample of the clock that read it.
    pub fn word(&mut self, w: &Found) {
        let Some(f) = w.word.frame(self.rate) else { return };
        // known when the word has ended: read backwards, where it began
        let known = if w.backwards { w.at } else { w.at + 80.0 * w.bit };
        self.frame(f, w.at, w.backwards, 80.0 * w.bit, known)
    }
    /// A frame (of words) that begins at sample `at` and was known at `known`; `per`: samples a frame, as far as it was measured (MIDI time code
    /// comes as frames whose length is that of its rate).
    pub fn frame(&mut self, f: i64, at: f64, backwards: bool, per: f64, known: f64) {
        let (f, a) = (f as f64, at);
        let way = if backwards { -1.0 } else { 1.0 };
        let measured = per;
        // (after the last frame of a day comes its first)
        let day = [false, true].map(|d| per_day(self.rate, d) as f64);
        let apart = |from: f64| day.iter().map(|d| ((f - from) - d * ((f - from) / d).round()).abs()).fold(f64::INFINITY, f64::min);
        let goes_on = |f0: f64, t0: f64, per: f64| a > t0 && apart(f0 + way * (a - t0) / per) < 0.5;
        let fits = self.state != State::Off && goes_on(self.f0, self.t0, self.per);
        let held = matches!(self.state, State::Locked | State::Freewheel);
        let mut before = 0;
        if !fits && held {
            if !self.odd.is_some_and(|(f0, t0)| goes_on(f0, t0, measured)) {
                self.odd = Some((f, a));
                return;
            }
            before = 1
        }
        self.odd = None;
        if fits {
            // the speed follows the words, the place is that of the last one
            let words = ((a - self.t0) / self.per).round().max(1.0);
            self.per += ((a - self.t0) / words - self.per) * 0.3;
            self.good = self.good.saturating_add(1);
            self.spacing = words;
        } else {
            (self.per, self.good) = (measured, 1 + before);
        }
        (self.f0, self.t0, self.last) = (f, a, known);
        self.state = if self.good >= self.needed { State::Locked } else { State::Locking };
        self.way = way;
    }
    /// Where the code is at sample `t` of the clock that reads it; None when there is none. A line that has not been fed for a word and a half after
    /// the last word ended runs on by itself, and is let go after `freewheel` frames.
    pub fn at(&mut self, t: f64) -> Option<Position> {
        if self.state == State::Off {
            return None;
        }
        let since = (t - self.last) / self.per;
        if since > self.spacing + 0.5 + self.freewheel {
            self.state = State::Off;
            self.good = 0;
            return None;
        }
        if since > self.spacing + 0.5 && self.state == State::Locked {
            self.state = State::Freewheel
        }
        if self.state == State::Locking {
            return Some(Position { frame: self.f0 + self.offset, speed: 0.0, state: State::Locking });
        }
        let speed = self.sample_rate / self.per / self.rate.fps();
        Some(Position { frame: self.f0 + self.way * (t - self.t0) / self.per + self.offset, speed: self.way * speed, state: self.state })
    }
    pub fn state(&self) -> State {
        self.state
    }
}
