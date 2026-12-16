//! The Mac sleeps and wakes (plat-resilience). Before: what is not saved is on disk, nothing is in the hardware encoder, what plays or is recorded stops and is kept.
//! After: the sound is opened anew, the playhead is where it was, renders go on, the locks of shared films are looked at, for somebody may have taken one over.
//!
//! That it is awake again is known by whatever shows it, not by one word of the system, which may not come: in 0.18.0 a render stood still for four hours
//! after a wake that the program did not hear, and no resume let it go. The system's word, the person's resume and the clocks (`Seen`) end the rest at
//! once (`Engine::alive`). A command of a program, a cancel and the person's hand in the window do so only once the clocks have seen the Mac sleep, or it
//! has run so long after the word that no sleep comes (`Engine::sign_of_life`): the system sleeps seconds after the word, and a render that such a sign set
//! going in those seconds would go on into the sleep.
use crate::Engine;
use parking_lot::Mutex;
use pn_base::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::*};
use std::time::{Duration, Instant, SystemTime};

/// The system waits half a minute for who has something to finish.
const ENCODER: Duration = Duration::from_secs(20);
/// How often the clocks are looked at while the Mac is said to sleep.
const LOOK: Duration = Duration::from_secs(1);
/// The wall clock went so far ahead of the clock of the machine, which stands still while it sleeps: it slept, and runs again.
pub(crate) const SLEPT: Duration = Duration::from_secs(5);
/// So long after the word that it goes to sleep it has not slept: it does not (the system sleeps seconds after everybody has answered).
pub(crate) const NEVER: Duration = Duration::from_secs(90);
/// So long has it run since it slept, with every display dark: it is awake (it is awake in the dark, Power Nap, for a few minutes at most).
pub(crate) const DARK: Duration = Duration::from_secs(300);

/// Since when the Mac is said to sleep, and what says that it is awake again. Kept by the exporter, which is what stands still for it.
#[derive(Default)]
pub(crate) struct Nap {
    /// What was said of it; None: it is awake.
    at: Mutex<Option<Word>>,
    /// What a test says of the clocks and the displays.
    pretend: Mutex<Option<Pretend>>,
    /// A thread looks at the clocks.
    watching: AtomicBool,
    /// What the clocks have shown since it was said to sleep (by the time of that word).
    seen: Mutex<(Option<Instant>, Seen)>,
    /// How often it was awake again.
    woke: AtomicU64,
}
/// That the Mac goes to sleep. It may be said once more before anything showed that it woke (a wake that nobody heard, then the lid again).
#[derive(Copy, Clone)]
struct Word {
    /// When it was said first, by the wall clock: everything stands still since then, until the rest ends.
    first: SystemTime,
    /// When it was said last, by the clock of the machine and by the wall clock: what the clocks show is counted from there, for the sleep of a word comes
    /// seconds after that word.
    last: (Instant, SystemTime),
}
/// What the clocks and the displays say, for tests: `ran` is added to both clocks, `slept` to the wall clock alone, `lit` is what the displays say.
#[doc(hidden)]
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Pretend {
    pub slept: Duration,
    pub ran: Duration,
    pub lit: Option<bool>,
}
impl Nap {
    pub(crate) fn begins(&self) {
        let last = (Instant::now(), SystemTime::now());
        let mut at = self.at.lock();
        *at = Some(Word { first: at.map_or(last.1, |w| w.first), last })
    }
    /// It is awake: since when it was said to sleep (the first word since it was awake), by the wall clock; None: it was not.
    pub(crate) fn ends(&self) -> Option<SystemTime> {
        self.at.lock().take().map(|w| w.first)
    }
    pub(crate) fn pretend(&self, p: Option<Pretend>) {
        *self.pretend.lock() = p
    }
    /// When it was last said to sleep; how long it ran since, how long went by on the wall clock, and whether a display is lit. None: it is not said to sleep.
    fn clocks(&self) -> Option<(Instant, (Duration, Duration, Option<bool>))> {
        let (i, w) = (*self.at.lock())?.last;
        let p = *self.pretend.lock();
        let (ran, slept) = p.map_or((Duration::ZERO, Duration::ZERO), |p| (p.ran, p.slept));
        let lit = match p {
            Some(p) => p.lit,
            // (no test depends on the displays of this Mac)
            None if person::is_of_cargo() => None,
            None => sys::display_lit(),
        };
        Some((i, (i.elapsed() + ran, w.elapsed().unwrap_or_default() + ran + slept, lit)))
    }
    pub(crate) fn woke(&self) -> u64 {
        self.woke.load(Acquire)
    }
    /// What the clocks say now, with what they have shown since it was said to sleep. None: it is not said to sleep.
    fn look(&self) -> Option<Look> {
        let (at, c) = self.clocks()?;
        let mut g = self.seen.lock();
        // (said to sleep once more: what was seen of the last one is nothing to this one)
        if g.0 != Some(at) {
            *g = (Some(at), Seen::default())
        }
        let awake = g.1.awake(c);
        Some(Look { awake, slept: g.1.since.is_some(), ran: c.0 })
    }
}
/// What the clocks show at a look.
struct Look {
    /// They say that it is awake, and why.
    awake: Option<&'static str>,
    /// It slept since it was said to.
    slept: bool,
    /// How long it ran since it was said to sleep.
    ran: Duration,
}
impl Look {
    /// A sign of life (a program's command, the person's hand) shows that it is awake: it slept and runs again, or no sleep came.
    fn signs(&self) -> bool {
        self.awake.is_some() || self.slept || self.ran >= NEVER
    }
}
/// What a sign of life did (`Engine::sign_of_life`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Sign {
    /// Nothing stood still for a sleep.
    Nothing,
    /// What stood still goes on: so long it stood, by the wall clock.
    Woke(Duration),
    /// The Mac was said to sleep and has not slept yet: what stands still stays so until the clocks show it awake, or the person resumes it.
    Waits,
}
/// What the clocks have shown since the Mac was said to sleep.
#[derive(Default)]
pub(crate) struct Seen {
    /// How far the wall clock was ahead of the clock of the machine.
    gap: Duration,
    /// When it was last seen to have slept, by the clock of the machine.
    since: Option<Duration>,
}
impl Seen {
    /// Whether the clocks say that it is awake, and how: it did not go to sleep at all, or it slept and a display is lit, or it has run for some minutes since.
    pub(crate) fn awake(&mut self, (ran, wall, lit): (Duration, Duration, Option<bool>)) -> Option<&'static str> {
        let gap = wall.saturating_sub(ran);
        if gap >= self.gap + SLEPT {
            self.since = Some(ran)
        }
        self.gap = gap;
        match self.since {
            None => (ran >= NEVER).then_some("it did not go to sleep"),
            Some(_) if lit == Some(true) => Some("it slept, and a display is lit"),
            Some(s) => (ran.saturating_sub(s) >= DARK).then_some("it has run for five minutes since it slept"),
        }
    }
}
impl Engine {
    /// Returns when the Mac may sleep.
    pub fn before_sleep(self: &Arc<Self>) {
        let t = Instant::now();
        self.playback.pause();
        self.source.pause();
        // (nobody looks at a Mac that sleeps, and it does not begin again by itself)
        self.live.stop(None);
        self.live_in.stop();
        // (both at once: the disk may take its time, and so may the encoder)
        let keep = || {
            let me = self.clone();
            sys::spawn("pounce.sleep", sys::Qos::UserInitiated, move || crate::health::keep(&me.doc))
        };
        let mut kept = vec![keep()];
        for (what, r) in [("voice", self.voice.busy().then(|| self.voice.stop().map(drop))), ("capture", self.capture.busy().then(|| self.capture.stop().map(drop)))] {
            match r {
                Some(Err(e)) => logw!("sleep", "the recording ({what}) was ended by the Mac's sleep: {e:#}"),
                None => continue,
                _ => {}
            }
            // what was recorded is on the timeline now: with it once more
            kept.push(keep())
        }
        if !self.exporter.rest(ENCODER) {
            loge!("sleep", "a render did not leave the encoder before the Mac sleeps")
        }
        self.watch_sleep();
        kept.into_iter().for_each(|k| _ = k.join());
        logi!("sleep", "ready after {} ms", t.elapsed().as_millis())
    }
    /// It is awake again: the system says so.
    pub fn after_sleep(self: &Arc<Self>) {
        self.woke("the system says so", true);
    }
    /// Somebody is there for certain (the person's resume, the clocks): what stands still for the Mac's sleep goes on, whether or not the system said
    /// that it woke. Says how long it stood still, by the wall clock, when it did.
    pub fn alive(self: &Arc<Self>, how: &str) -> Option<Duration> {
        if self.exporter.asleep() { self.woke(how, false) } else { None }
    }
    /// A command of a program, or the person's hand in the window: it shows that the Mac is awake only once the clocks have seen it sleep, or it has run so long
    /// since the word that no sleep comes (`NEVER`). Before, the system sleeps seconds later, and what went on now would go on into the sleep.
    pub fn sign_of_life(self: &Arc<Self>, how: &str) -> Sign {
        if !self.exporter.asleep() {
            return Sign::Nothing;
        }
        if self.exporter.nap.look().is_some_and(|l| !l.signs()) {
            return Sign::Waits;
        }
        self.woke(how, false).map_or(Sign::Nothing, Sign::Woke)
    }
    /// Somebody resumes what stands still: the person's word (in the window, or here without a command) ends the rest at once; a program's (an agent, a
    /// script, `pounce call`) is a sign of life, as its command is. (A cancel, of whoever, is a sign of life: it lets the one cancelled end, and nothing else.)
    pub fn resumed(self: &Arc<Self>, how: &str) -> Sign {
        match pn_model::actor().as_str() {
            "" | "person" => self.alive(how).map_or(Sign::Nothing, Sign::Woke),
            _ => self.sign_of_life(how),
        }
    }
    /// How often the Mac was awake again, by whatever showed it.
    pub fn wakes(&self) -> u64 {
        self.exporter.nap.woke()
    }
    /// What the clocks and the displays say from now on (None: what they say).
    #[doc(hidden)]
    pub fn pretend_clocks(&self, p: Option<Pretend>) {
        self.exporter.nap.pretend(p)
    }
    /// `always`: the system said so, also when nothing was said to sleep.
    fn woke(self: &Arc<Self>, how: &str, always: bool) -> Option<Duration> {
        let since = self.exporter.nap.ends();
        if since.is_none() && !always {
            return None;
        }
        logi!("sleep", "awake again: {how}");
        self.sound.reopen();
        pn_gpu::lost::again();
        self.frames.look_again_at_all();
        [&self.playback, &self.source].into_iter().for_each(|p| p.invalidate());
        self.exporter.woke(since.map(|t| (how, t)));
        self.exporter.nap.woke.fetch_add(1, AcqRel);
        // the disk of the project may have to wake as well: nobody waits for it
        let me = self.clone();
        sys::spawn("pounce.wake", sys::Qos::Utility, move || {
            if let Some(h) = me.doc.beat() {
                logw!("sleep", "the project was taken over by {h} while this Mac slept")
            }
            me.doc.look_soon()
        });
        Some(since?.elapsed().unwrap_or_default())
    }
    /// A thread looks at the clocks once a second while the Mac is said to sleep, and ends the rest when they say that it is awake.
    fn watch_sleep(self: &Arc<Self>) {
        let nap = &self.exporter.nap;
        if nap.watching.swap(true, AcqRel) {
            return;
        }
        let me = Arc::downgrade(self);
        sys::spawn("pounce.awake", sys::Qos::Utility, move || {
            loop {
                std::thread::sleep(LOOK);
                let Some(e) = me.upgrade() else { return };
                let nap = &e.exporter.nap;
                match nap.look().filter(|_| !e.exporter.is_closed()) {
                    Some(l) => {
                        if let Some(how) = l.awake {
                            e.alive(how);
                        }
                    }
                    None => {
                        nap.watching.store(false, Release);
                        // (it was said to sleep again meanwhile, and saw this thread)
                        if nap.at.lock().is_none() || e.exporter.is_closed() || nap.watching.swap(true, AcqRel) {
                            return;
                        }
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(n: u64) -> Duration {
        Duration::from_secs(n)
    }
    /// What the clocks say: (how long it ran, how long went by on the wall clock, a display is lit) since it was said to sleep.
    #[test]
    fn the_clocks_say_when_it_is_awake() {
        // the sleep did not come: awake after a minute and a half of running, not before, lit or not (the displays are lit before it sleeps)
        let mut x = Seen::default();
        assert_eq!(x.awake((s(2), s(2), Some(true))), None, "lit before it sleeps");
        assert_eq!(x.awake((s(89), s(89), Some(true))), None);
        assert!(x.awake((s(90), s(90), None)).is_some(), "a sleep that never came holds the renders");
        // an hour of sleep, then running in the dark: asleep for five minutes, then awake
        let mut x = Seen::default();
        assert_eq!(x.awake((s(3), s(3603), Some(false))), None, "awake in the dark (Power Nap) is no wake");
        assert_eq!(x.awake((s(302), s(3902), Some(false))), None);
        assert!(x.awake((s(303), s(3903), Some(false))).is_some(), "five minutes after it slept");
        // a display is lit after it slept: awake at once
        let mut x = Seen::default();
        assert_eq!(x.awake((s(3), s(3603), None)), None);
        assert!(x.awake((s(4), s(3604), Some(true))).is_some(), "a lit display after a sleep is no wake");
        // asleep again in the dark: the minutes count from the last sleep
        let mut x = Seen::default();
        assert_eq!(x.awake((s(200), s(3800), Some(false))), None);
        assert_eq!(x.awake((s(260), s(7460), Some(false))), None);
        assert_eq!(x.awake((s(520), s(7720), Some(false))), None, "five minutes since the first sleep, four since the last");
        assert!(x.awake((s(560), s(7760), Some(false))).is_some());
        // a wall clock that is set back says nothing
        let mut x = Seen::default();
        assert_eq!(x.awake((s(10), s(0), Some(true))), None);
    }
    /// Said to sleep once more before it was seen awake: what stands still has stood since the first word, and the clocks count from the last one (the ninety
    /// seconds of the first would end the rest just as the Mac goes to sleep).
    #[test]
    fn a_second_word_keeps_the_time_and_begins_the_clocks_again() {
        let n = Nap::default();
        n.begins();
        let first = n.at.lock().unwrap().first;
        std::thread::sleep(Duration::from_millis(60));
        n.begins();
        assert!(n.clocks().unwrap().1.0 < Duration::from_millis(50), "the clocks count from the first word: {:?}", n.clocks());
        assert_eq!(n.ends(), Some(first), "the time that it stood still is counted from the second word");
        assert_eq!(n.ends(), None, "awake");
        n.begins();
        assert!(n.ends().unwrap() > first, "the next sleep has its own time");
    }
    /// A sign of life (a program's command, the person's hand) shows that it is awake once the clocks have seen it sleep, or no sleep came in a minute and a
    /// half; in the seconds between the word and the sleep it shows nothing (the system sleeps seconds after everybody has answered).
    #[test]
    fn a_sign_of_life_counts_once_the_clocks_have_seen_a_sleep() {
        let look = |x: &mut Seen, c: (Duration, Duration, Option<bool>)| {
            let awake = x.awake(c);
            Look { awake, slept: x.since.is_some(), ran: c.0 }.signs()
        };
        let mut x = Seen::default();
        assert!(!look(&mut x, (s(0), s(0), Some(true))), "at the word");
        assert!(!look(&mut x, (s(2), s(2), Some(true))), "two seconds after the word, before the sleep, lit");
        assert!(!look(&mut x, (s(89), s(89), None)), "no sleep yet");
        assert!(look(&mut x, (s(90), s(90), None)), "no sleep came");
        // it slept an hour and runs in the dark: the clocks wait five minutes, a sign does not
        let mut x = Seen::default();
        assert!(!look(&mut x, (s(1), s(1), Some(false))));
        assert!(look(&mut x, (s(3), s(3603), Some(false))), "after a sleep");
        assert!(look(&mut x, (s(4), s(3604), Some(false))), "and from then on");
    }
}
