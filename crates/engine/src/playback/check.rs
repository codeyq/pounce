//! Playback, looked at on a real display: which pictures came to the screen, when, and what was heard at that moment. The player itself counts what it gave out (`Stats`); a picture
//! that was given out in time can still come too late for its refresh, and only the display knows. Whoever shows the pictures says which one it draws (`draws`) and, when the
//! display has said so, at which moment it came (`came`).
use super::*;

/// A picture that came to the screen.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Came {
    pub frame: i64,
    pub t: Time,
    /// Host time, ns.
    pub host: u64,
    /// What was heard at that moment; None: no sound goes out.
    pub heard: Option<Time>,
}
/// What was seen.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Checked {
    /// Between the first picture that counts and the last.
    pub seconds: f64,
    /// Pictures that had to come in that time, and those of them that did not.
    pub due: u64,
    pub missed: u64,
    /// How long a picture of the timeline stands; between two pictures that came one after the other: 99 of 100 no longer than this, and the longest.
    pub frame_ms: f64,
    pub between_ms: f64,
    pub longest_ms: f64,
    /// How much later than its sound a picture came (less than 0: earlier): in the middle, and the one that was furthest away from it. None: no sound went out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub behind_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub apart_ms: Option<f64>,
    /// Refreshes of the display in a second; with fewer than the timeline has pictures not all of them can come.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refresh: Option<f64>,
    /// The display is too slow for all pictures of the timeline: none is called missed.
    pub display_slower: bool,
}
/// What a start takes is not counted: the sound begins to run, the first pictures are drawn.
const WARM: Duration = Duration::from_millis(1000);
/// Less than this says nothing.
const LEAST: Duration = Duration::from_secs(2);
pub(super) struct Check {
    begun: Instant,
    lasts: Duration,
    /// What plays was to be repeated, and is again when this is over: a test plays on.
    looped: bool,
    /// Pictures that are drawn and have not come yet: which, and what they are of.
    drawn: VecDeque<(u64, i64, Time)>,
    came: Vec<Came>,
    /// It plays; that it does not any more is its end.
    played: bool,
}
/// What `came` says, for a timeline of this rate. None: too little.
pub fn report(came: &[Came], rate: FrameRate, refresh: Option<f64>) -> Option<Checked> {
    let first = came.first()?.host;
    let v: Vec<&Came> = came.iter().filter(|c| c.host - first >= WARM.as_nanos() as u64).collect();
    let (a, z) = (v.first()?, v.last()?);
    let ns = z.host - a.host;
    if ns < (LEAST - WARM).as_nanos() as u64 {
        return None;
    }
    let frame_ms = rate.frame_dur().secs() * 1e3;
    let (mut due, mut missed) = (1u64, 0u64);
    let mut between = vec![];
    for w in v.windows(2) {
        between.push((w[1].host - w[0].host) as f64 * 1e-6);
        // (a loop begins again: what came before and behind its seam is one after the other)
        let step = if w[1].frame > w[0].frame { (w[1].frame - w[0].frame) as u64 } else { 1 };
        due += step;
        missed += step - 1
    }
    between.sort_by(f64::total_cmp);
    let of = |v: &[f64], share: f64| v[((v.len() - 1) as f64 * share).round() as usize];
    let mut apart: Vec<f64> = v.iter().filter_map(|c| Some((c.heard? - c.t).secs() * 1e3)).collect();
    // (those beside the seam of a loop are told by nobody)
    apart.retain(|x| x.abs() < 500.0);
    apart.sort_by(f64::total_cmp);
    let heard = apart.len() * 2 > v.len();
    let slow = refresh.is_some_and(|r| r * 1.01 < rate.fps());
    let r1 = |x: f64| (x * 10.0).round() / 10.0;
    Some(Checked {
        seconds: r1(ns as f64 * 1e-9),
        due,
        missed: if slow { 0 } else { missed },
        frame_ms: r1(frame_ms),
        between_ms: r1(of(&between, 0.99)),
        longest_ms: r1(*between.last()?),
        behind_ms: heard.then(|| r1(of(&apart, 0.5))),
        apart_ms: heard.then(|| r1(apart.iter().copied().max_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(0.0))),
        refresh: refresh.map(r1),
        display_slower: slow,
    })
}
impl Playback {
    /// From now on what comes to the screen is written down, for so long or until playing ends. Whoever asks for it starts the playing.
    pub fn check(&self, lasts: Duration) {
        *self.checked.lock() = None;
        let mut g = self.check.lock();
        let looped = self.state().looping || g.as_ref().is_some_and(|c| c.looped);
        *g = Some(Check { begun: Instant::now(), lasts, looped, drawn: VecDeque::new(), came: vec![], played: false });
        drop(g);
        if looped {
            self.set_loop(false)
        }
        self.checks.store(true, Release)
    }
    /// It is being checked.
    pub fn checks(&self) -> bool {
        self.checks.load(Acquire)
    }
    /// How far it is, 0 to 1.
    pub fn check_done(&self) -> Option<f32> {
        self.check.lock().as_ref().map(|c| (c.begun.elapsed().as_secs_f32() / c.lasts.as_secs_f32()).min(1.0))
    }
    /// What was seen the last time; until then nothing.
    pub fn checked(&self) -> Option<Checked> {
        self.checked.lock().clone()
    }
    /// This picture is being drawn into the window now.
    pub fn draws(&self, f: &ViewerFrame) {
        if !self.checks() || !self.is_playing() {
            return;
        }
        if let Some(c) = &mut *self.check.lock() {
            c.played = true;
            if c.drawn.back().is_none_or(|d| d.0 != f.serial) && c.came.last().is_none_or(|x| x.frame != f.frame) {
                c.drawn.push_back((f.serial, f.frame, f.t));
                if c.drawn.len() > 32 {
                    c.drawn.pop_front();
                }
            }
        }
    }
    /// The window with this picture came to the screen at this moment of the host clock (ns). A picture that stands for several refreshes is told of as often: the first one counts.
    pub fn came(&self, serial: u64, host: u64) {
        let heard = self.master_clock().and_then(|c| c.heard_at(host));
        if let Some(c) = &mut *self.check.lock()
            && let Some(i) = c.drawn.iter().position(|d| d.0 == serial)
        {
            let (_, frame, t) = c.drawn[i];
            c.drawn.drain(..=i);
            if c.came.last().is_none_or(|x| x.frame != frame && x.host < host) {
                c.came.push(Came { frame, t, host, heard })
            }
        }
    }
    /// It is over (its time is up, or playing has ended): what was seen, once. `Some(None)`: too little was. `refresh`: of the display.
    pub fn check_over(&self, refresh: Option<f64>) -> Option<Option<Checked>> {
        if !self.checks() {
            return None;
        }
        let plays = self.is_playing();
        let mut g = self.check.lock();
        let c = g.as_ref()?;
        let over = c.begun.elapsed() >= c.lasts || c.played && !plays || !plays && c.begun.elapsed() > Duration::from_secs(5);
        if !over {
            return None;
        }
        let c = g.take()?;
        drop(g);
        self.checks.store(false, Release);
        if c.looped {
            self.set_loop(true)
        }
        let r = report(&c.came, self.live.load().rate, refresh);
        self.checked.lock().clone_from(&r);
        Some(r)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const R60: FrameRate = FrameRate::new(60, 1);
    /// A timeline of 60 on a display of 60, its sound `late` ms ahead of its pictures, as the display would tell it; `skip`: this one does not come.
    fn seen(n: i64, late: f64, skip: impl Fn(i64) -> bool) -> Vec<Came> {
        (0..n)
            .filter(|i| !skip(*i))
            .map(|i| {
                let t = R60.from_frame(i);
                Came { frame: i, t, host: 5_000_000_000 + (i as f64 * 1e9 / 60.0) as u64, heard: Some(t + Time::from_secs(late * 1e-3)) }
            })
            .collect()
    }
    #[test]
    fn all_came() {
        let r = report(&seen(600, 4.0, |_| false), R60, Some(60.0)).unwrap();
        assert_eq!((r.due, r.missed, r.behind_ms, r.apart_ms), (540, 0, Some(4.0), Some(4.0)), "{r:?}");
        assert!((r.seconds - 9.0).abs() < 0.11 && (r.between_ms - 16.7).abs() < 0.06 && (r.longest_ms - 16.7).abs() < 0.06 && (r.frame_ms - 16.7).abs() < 0.06, "{r:?}");
    }
    #[test]
    fn each_that_does_not_come_is_told() {
        // (three in a row, one alone, and two in the first second, which are not counted)
        let r = report(&seen(600, 0.0, |i| matches!(i, 20 | 21 | 200..=202 | 400)), R60, Some(60.0)).unwrap();
        assert_eq!((r.due, r.missed), (540, 4), "{r:?}");
        assert!((r.longest_ms - 66.7).abs() < 0.1 && (r.between_ms - 16.7).abs() < 0.1, "{r:?}");
    }
    #[test]
    fn sound_that_drifts_is_told_by_the_one_furthest_away() {
        let mut v = seen(600, 0.0, |_| false);
        for (i, c) in v.iter_mut().enumerate() {
            c.heard = Some(c.t - Time::from_secs(i as f64 * 1e-4))
        }
        let r = report(&v, R60, None).unwrap();
        assert!((r.behind_ms.unwrap() + 33.0).abs() < 0.2 && (r.apart_ms.unwrap() + 59.9).abs() < 0.1, "{r:?}");
        v.iter_mut().for_each(|c| c.heard = None);
        let r = report(&v, R60, None).unwrap();
        assert_eq!((r.behind_ms, r.apart_ms, r.missed), (None, None, 0), "without sound nothing is said of it");
    }
    #[test]
    fn a_loop_and_a_slow_display_miss_nothing() {
        let mut v = seen(300, 0.0, |_| false);
        for i in 0..300i64 {
            let t = R60.from_frame(i);
            v.push(Came { frame: i, t, host: 5_000_000_000 + ((300 + i) as f64 * 1e9 / 60.0) as u64, heard: Some(t) })
        }
        let r = report(&v, R60, Some(60.0)).unwrap();
        assert_eq!((r.due, r.missed), (540, 0), "{r:?}");
        // every other one, as a display of 30 shows them
        let half = seen(600, 0.0, |i| i % 2 == 1);
        assert_eq!(report(&half, R60, Some(60.0)).unwrap().missed, 269);
        let r = report(&half, R60, Some(30.0)).unwrap();
        assert!(r.missed == 0 && r.display_slower, "{r:?}");
        assert!(report(&seen(90, 0.0, |_| false), R60, None).is_none() && report(&[], R60, None).is_none(), "too little says nothing");
    }
}
