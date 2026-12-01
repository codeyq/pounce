//! What was shown of what was due. Counted by the running numbers of the frames that the display got, not by what was made: a frame that was
//! never drawn, because the player was behind and went on from the playhead, is lost like one that was drawn too late or whose source was late.
use std::time::{Duration, Instant};

#[derive(Debug, Default)]
pub struct Tally {
    /// The jump (`Playback::jump`) since which it counts: what lies before a seek or a start is not compared with what comes after.
    run: u64,
    /// Number of the frame that was given to the display, or given up, last.
    last: Option<i64>,
    /// When the display asked last.
    asked: Option<Instant>,
    /// Frames whose time is over since then, while nothing new came.
    pending: u64,
    pub shown: u64,
    dropped: u64,
}
/// Frames from `a` to `b` when every `step`th is played (negative: backwards).
fn between(a: i64, b: i64, step: i64) -> u64 {
    ((b - a) / step.signum() / step.abs().max(1)).max(0) as u64
}
impl Tally {
    /// The display asks. Nobody looked when it has not asked for `away` (a hidden window): what went by then was not lost to anybody.
    pub fn ask(&mut self, jump: u64, now: Instant, away: Duration) {
        let unseen = self.asked.is_some_and(|t| now.saturating_duration_since(t) > away);
        if self.run != jump || unseen {
            self.dropped += std::mem::take(&mut self.pending);
            (self.run, self.last) = (jump, None);
        }
        self.asked = Some(now)
    }
    /// Frame `u` is on the display; `skipped` that were drawn and due before it are not shown any more. `own`: its picture is its own, and not
    /// the one before it, because its source is late.
    pub fn show(&mut self, u: i64, step: i64, skipped: u64, own: bool) {
        // drawn twice: the player asked for it again while the first was being taken
        if self.last == Some(u) {
            return;
        }
        // the first after a start: nothing is said about how long it took to start
        self.dropped += self.last.map_or(skipped, |l| between(l, u, step).saturating_sub(1));
        (self.last, self.pending) = (Some(u), 0);
        if own { self.shown += 1 } else { self.dropped += 1 }
    }
    /// Frame `u` was due and is given up, with `n - 1` before it.
    pub fn lose(&mut self, u: i64, step: i64, n: u64) {
        self.dropped += self.last.map_or(n, |l| between(l, u, step));
        (self.last, self.pending) = (Some(u), 0)
    }
    /// The playhead is at `u`: the frames between it and the last one are over.
    pub fn due(&mut self, u: i64, step: i64) {
        self.pending = self.last.map_or(0, |l| between(l, u, step).saturating_sub(1))
    }
    /// Number of the frame that the display got last, since `jump`.
    pub fn last(&self, jump: u64) -> Option<i64> {
        self.last.filter(|_| self.run == jump)
    }
    pub fn dropped(&self) -> u64 {
        self.dropped + self.pending
    }
    pub fn reset(&mut self) {
        (self.shown, self.dropped) = (0, 0);
        // (what is being missed right now is counted from here)
        self.last = self.last.filter(|_| self.pending == 0);
        self.pending = 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const AWAY: Duration = Duration::from_secs(1);
    #[test]
    fn every_frame_that_is_due_is_shown_or_dropped() {
        for step in [1, -1, 4, -4] {
            let mut t = Tally::default();
            t.ask(7, Instant::now(), AWAY);
            // 0 and 1 are shown, 1 is drawn twice, 2 to 4 are never drawn, 5 is, 6 has the picture of 5, 7 is lost, 8 comes
            [0, 1, 1, 5].into_iter().for_each(|n| t.show(n * step, step, 0, true));
            assert_eq!((t.shown, t.dropped()), (3, 3));
            t.show(6 * step, step, 0, false);
            t.lose(7 * step, step, 1);
            t.due(7 * step, step);
            assert_eq!((t.shown, t.dropped()), (3, 5), "{step}");
            t.show(8 * step, step, 0, true);
            assert_eq!(t.shown + t.dropped(), 9, "all of 0 to 8");
            // nothing comes while ten frames go by: the last of them may still come
            t.due(18 * step, step);
            assert_eq!((t.shown, t.dropped()), (4, 14));
            t.show(18 * step, step, 0, true);
            assert_eq!((t.shown, t.dropped()), (5, 14), "it is said once");
        }
    }
    #[test]
    fn a_jump_and_a_start_are_no_loss() {
        let now = Instant::now();
        let mut t = Tally::default();
        t.ask(1, now, AWAY);
        t.due(30, 1);
        assert_eq!(t.dropped(), 0, "what a start takes is not counted");
        t.show(30, 1, 2, true);
        assert_eq!((t.dropped(), t.shown), (2, 1), "what was drawn too late for it");
        t.ask(2, now, AWAY);
        t.show(500, 1, 0, true);
        t.due(500, 1);
        assert_eq!(t.dropped(), 2);
        // a stretch without a picture is kept when the playhead jumps out of it
        t.due(511, 1);
        assert_eq!(t.dropped(), 12);
        t.ask(3, now, AWAY);
        t.show(0, 1, 0, true);
        assert_eq!(t.dropped(), 12);
        t.reset();
        t.show(2, 1, 0, true);
        assert_eq!((t.dropped(), t.shown), (1, 1), "counted on from the frame that is shown");
    }
    #[test]
    fn what_went_by_while_nobody_looked_is_not_lost() {
        let now = Instant::now();
        let mut t = Tally::default();
        t.ask(1, now, AWAY);
        t.show(0, 1, 0, true);
        // a window of the interface that stands still for less than that is seen
        t.ask(1, now + AWAY / 2, AWAY);
        t.show(30, 1, 0, true);
        assert_eq!(t.dropped(), 29);
        t.ask(1, now + AWAY * 10, AWAY);
        t.show(600, 1, 0, true);
        assert_eq!((t.dropped(), t.shown), (29, 3));
    }
}
