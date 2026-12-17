//! Which picture a display gets at a refresh. What it shows then stands until the next one, so it is the picture whose sound is heard in the middle of that time: a picture comes at most half
//! a refresh before its sound and at most half a refresh after it, and no choice among the refreshes comes nearer (the last one that is due at the refresh is up to a whole one behind).
//! Where the clock of the film and that of the display keep the same pace, the moment at which a picture is due can fall on that middle and stay there: what little the clock is off from one
//! refresh to the next then made one picture stand twice and the next not at all, again and again. So the film goes on from refresh to refresh by its speed, and what the clock says
//! takes it along only where they are further apart than `SLACK`: whatever is crossed is crossed once.
use super::*;

/// A refresh of a display: when what is drawn for it is seen (host time, ns), and how long it stands there (ns; 0: not known, then it is what is due at that moment).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Refresh {
    pub at: u64,
    pub lasts: u64,
}
/// So far the way of the film may be from what the clock says (ns of the host clock). What devices say of their time is off by less; and on a display of 60 refreshes half of one is 8.3 of
/// the ten milliseconds within which picture and sound belong together.
const SLACK: f64 = 500_000.0;
/// A display whose rate changes goes as slowly again as it has within this time (ns).
const CHANGES: u64 = 2_000_000_000;
/// The way of the film beside the refreshes of one display.
#[derive(Debug, Default)]
pub struct Pace {
    /// Since which jump, at which speed, and where the film was when (host time, ns).
    last: Option<(u64, f64, Time, u64)>,
    /// The longest refresh of late, and when it was (host time, ns).
    long: Option<(u64, u64)>,
}
impl Pace {
    /// How much later than the refresh the moment is (ns) whose sound belongs to its picture: half of what it stands, or of the time for which it is due where that is less. A display whose
    /// rate changes does not say how long the next refresh will be: as long as the longest of late.
    pub(super) fn middle(&mut self, r: Refresh, rate: FrameRate, speed: f64) -> u64 {
        if r.lasts == 0 {
            return 0;
        }
        // (above its own speed only every second, third … frame is drawn)
        let each = speed.abs().max(1.0).round() * rate.frame_dur().secs() * 1e9 / speed.abs().max(1e-3);
        let long = match self.long {
            // (what differs by less than one in a hundred is the same)
            Some((l, _)) if (r.lasts as f64 / l as f64 - 1.0).abs() < 0.01 => (l, r.at),
            Some((l, at)) if r.lasts < l && r.at.saturating_sub(at) < CHANGES => (l, at),
            _ => (r.lasts, r.at),
        };
        self.long = Some(long);
        ((long.0 as f64).min(each) * 0.5) as u64
    }
    /// Where the film is at `at` (host time, ns), of which the clock says `t`.
    pub(super) fn steady(&mut self, jump: u64, speed: f64, t: Time, at: u64) -> Time {
        let slack = Time::from_secs(SLACK * 1e-9 * speed.abs());
        let t = match self.last {
            Some((j, v, was, then)) if j == jump && v == speed && at >= then => {
                let on = was + Time::from_secs((at - then) as f64 * 1e-9 * speed);
                // (a loop, or a clock that stood)
                if (on - t).abs() > slack * 4 { t } else { on.clamp(t - slack, t + slack) }
            }
            _ => t,
        };
        self.last = Some((jump, speed, t, at));
        t
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const MS: f64 = 1e6;
    /// What a display showed: of each picture its number, how much later than its sound it came (ms of the host clock), and for how many refreshes it stood.
    struct Shown(Vec<(i64, f64, u32)>);
    /// A film at `speed` beside a display whose refreshes last as `lasts` says (ns, by their number); its sound begins `phase` ns after the first of them and what its clock says is off by up to
    /// `noise` ns, another bit each time. Nothing here waits: three hundred refreshes of the display, at the first of which nothing is compared yet.
    fn shown(rate: FrameRate, speed: f64, phase: f64, noise: f64, lasts: &dyn Fn(u64) -> f64) -> Shown {
        let (mut p, mut at, mut v) = (Pace::default(), 1e12, Vec::<(i64, f64, u32)>::new());
        let begins = 1e12 + phase - 1e9;
        let film = |host: f64| if speed > 0.0 { (host - begins) * speed } else { 3600e9 + (host - begins) * speed };
        let step = speed.abs().max(1.0).round() as i64;
        for n in 0..300u64 {
            let r = Refresh { at: at as u64, lasts: lasts(n) as u64 };
            let then = at + p.middle(r, rate, speed) as f64;
            let off = noise * (((n * 7919) % 1000) as f64 / 500.0 - 1.0);
            let t = p.steady(1, speed, Time::from_secs((film(then) + off * speed) * 1e-9), then as u64);
            // (of the frames every `step`th is there)
            let u = rate.to_frame(t);
            let u = if speed > 0.0 { u.div_euclid(step) * step } else { -(-u).div_euclid(step) * step };
            match v.last_mut() {
                Some(x) if x.0 == u => x.2 += 1,
                _ => {
                    // it begins at its first moment, which is its end when it goes backwards
                    let due = rate.from_frame(if speed > 0.0 { u } else { u + 1 }).secs() * 1e9;
                    v.push((u, (film(at) - due) / speed / MS, 1))
                }
            }
            // (the display says how long the refresh before this one was)
            at += lasts(n + 1);
        }
        v.remove(0);
        v.pop();
        Shown(v)
    }
    const RATES: [FrameRate; 9] = [
        FrameRate::new(24000, 1001),
        FrameRate::new(24, 1),
        FrameRate::new(25, 1),
        FrameRate::new(30000, 1001),
        FrameRate::new(30, 1),
        FrameRate::new(50, 1),
        FrameRate::new(60000, 1001),
        FrameRate::new(60, 1),
        FrameRate::new(120, 1),
    ];
    /// Within nine milliseconds at every rate, speed and refresh from 60 on, wherever between two refreshes the sound begins; below 60 half a refresh, which is what a display can do.
    #[test]
    fn a_picture_comes_with_its_sound() {
        let mut most = std::collections::BTreeMap::<u32, f64>::new();
        for hz in [24.0, 50.0, 59.94, 60.0, 75.0, 100.0, 120.0, 144.0] {
            let each = 1e9 / hz;
            for rate in RATES {
                for speed in [0.1, 0.25, 0.5, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0, 8.0, 16.0, -0.5, -1.0, -2.0] {
                    for k in 0..40 {
                        for (n, ms, _) in shown(rate, speed, each * k as f64 / 40.0, 0.3 * MS, &|_| each).0 {
                            let limit = (each / MS / 2.0).max(8.4) + 0.55;
                            assert!(ms.abs() <= limit, "{rate:?} at {speed} on {hz} Hz, {k}/40: picture {n} is {ms:+.2} ms from its sound");
                            let m = most.entry(hz as u32).or_default();
                            *m = m.max(ms.abs())
                        }
                    }
                }
            }
        }
        println!("furthest from their sound, ms, by refreshes in a second: {most:.1?}");
        // (no more than there: half a refresh where that is less)
        assert!(most[&120] <= 4.8 && most[&144] <= 4.1 && most[&60] <= 8.9, "{most:?}");
    }
    /// Pictures that come as fast as refreshes, or in a whole number of them, all come and stand as long as each other, wherever they begin and however unsteady the clock is; what the two clocks
    /// differ is made up for by one picture now and then, not by several one after the other.
    #[test]
    fn pictures_stand_as_long_as_each_other() {
        for (rate, hz, each) in [(FrameRate::new(60, 1), 60.0, 1), (FrameRate::new(60, 1), 120.0, 2), (FrameRate::new(30, 1), 60.0, 2), (FrameRate::new(24, 1), 120.0, 5), (FrameRate::new(25, 1), 50.0, 2)] {
            for k in 0..200 {
                let v = shown(rate, 1.0, 1e9 / hz * k as f64 / 200.0, 0.4 * MS, &|_| 1e9 / hz).0;
                // (the first ones find where they are; then each is where it was)
                let late = &v[v.len() / 3..];
                assert!(late.iter().all(|x| x.2 == each) && late.windows(2).all(|w| w[1].0 == w[0].0 + 1), "{rate:?} on {hz} Hz, {k}/200: {late:?}");
            }
        }
        // a film of 60 on a display of 59.94, and one of 59.94 on one of 60: one in a thousand too many, or too few
        for (rate, hz) in [(FrameRate::new(60, 1), 60000.0 / 1001.0), (FrameRate::new(60000, 1001), 60.0)] {
            for k in 0..200 {
                let v = shown(rate, 1.0, 1e9 / hz * k as f64 / 200.0, 0.4 * MS, &|_| 1e9 / hz).0;
                let odd = v[20..].windows(2).filter(|w| w[0].2 != 1 || w[1].0 != w[0].0 + 1).count();
                assert!(odd <= 1, "{rate:?} on {hz} Hz, {k}/200: {odd} of {}", v.len());
            }
        }
    }
    /// A display whose rate changes: nearly always as near as one of its slowest rate; only where it becomes slower for the first time a picture may have been promised an earlier refresh.
    #[test]
    fn a_display_that_changes_its_rate() {
        // 120 and 60 by turns, then whatever it likes
        let turns = |n: u64| if (n / 20) % 2 == 0 { 1e9 / 120.0 } else { 1e9 / 60.0 };
        let likes = |n: u64| 1e9 / [120.0, 60.0, 80.0, 96.0, 75.0][((n * 7919) % 5) as usize];
        let ways: [&dyn Fn(u64) -> f64; 2] = [&turns, &likes];
        for rate in RATES {
            for speed in [0.5, 1.0, 2.0] {
                let (mut all, mut far) = (0, 0);
                for k in 0..40 {
                    for lasts in ways {
                        let v = shown(rate, speed, 1e9 / 120.0 * k as f64 / 40.0, 0.3 * MS, lasts).0;
                        all += v.len();
                        far += v.iter().filter(|x| x.1.abs() > 8.9).count();
                        assert!(v.iter().all(|x| x.1.abs() < 13.1), "{rate:?} at {speed}: {v:?}")
                    }
                }
                assert!(far * 200 <= all, "{rate:?} at {speed}: {far} of {all}")
            }
        }
    }
    /// What nobody can know is not guessed: without the length of a refresh it is what is due at that moment.
    #[test]
    fn a_moment_is_a_moment() {
        let mut p = Pace::default();
        assert_eq!(p.middle(Refresh { at: 5, lasts: 0 }, FrameRate::new(25, 1), 1.0), 0);
        // a jump, another speed, a clock that stood: from there
        let (s, t) = (1_000_000_000, Time::SECOND * 9);
        assert_eq!(p.steady(1, 1.0, t, s), t);
        assert_eq!(p.steady(1, 1.0, t + Time::SECOND + Time::SECOND / 5000, 2 * s), t + Time::SECOND, "off by less than is looked at");
        assert_eq!(p.steady(2, 1.0, t + Time::SECOND / 5000, 2 * s), t + Time::SECOND / 5000);
        assert_eq!(p.steady(2, 2.0, t, 2 * s), t);
        assert_eq!(p.steady(2, 2.0, t, 3 * s), t);
        assert_eq!(p.steady(2, 2.0, t, 2 * s), t, "a display that is not as far as it was");
    }
}
