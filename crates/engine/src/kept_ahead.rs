//! How far ahead of the playhead the pictures are kept: where they are, nothing is announced to a decoder, so that a loop that was seen decodes
//! nothing. One new frame is looked at per frame that is played. What is announced begins a whole window before the first picture that is not kept.

/// Frames that are announced.
pub(crate) const WINDOW: i64 = 10;

/// What the count is about; another place, project, size or speed begins anew.
pub(crate) type Of = (u64, usize, u64, (u32, u32), i64);
#[derive(Default)]
pub(crate) struct KeptAhead {
    of: Option<Of>,
    /// The furthest frame that was looked at, in running numbers.
    far: i64,
    /// So many frames up to it, one after the other, are kept.
    n: i64,
    /// Something is announced.
    announced: bool,
}
impl KeptAhead {
    /// The window of the frame `next` is kept from its first to its last frame. `step`: to the frame that is played after it.
    pub fn whole(&mut self, of: Of, next: i64, step: i64, kept: &dyn Fn(i64) -> bool) -> bool {
        let far = next + step * WINDOW;
        if self.of == Some(of) && self.far + step == far {
            self.n = if kept(far) { self.n + 1 } else { 0 };
        } else {
            (self.of, self.n) = (Some(of), 0);
            for i in 0..=WINDOW {
                self.n = if kept(next + step * i) { self.n + 1 } else { 0 };
            }
        }
        self.far = far;
        self.n > WINDOW
    }
    /// Something is announced.
    pub fn announce(&mut self) {
        self.announced = true
    }
    /// What was announced is to be taken back. Once.
    pub fn over(&mut self) -> bool {
        std::mem::take(&mut self.announced)
    }
    /// A picture was not there after all.
    pub fn missed(&mut self) {
        self.of = None
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::HashSet;
    const A: Of = (1, 2, 3, (4, 5), 1);
    #[test]
    fn a_window_is_announced_before_the_first_picture_that_is_not_kept() {
        for (step, not) in [(1i64, 40i64), (2, 60), (-1, -30)] {
            let looked = RefCell::new(vec![]);
            let kept = |f: i64| {
                looked.borrow_mut().push(f);
                f != not
            };
            let mut k = KeptAhead::default();
            let mut open = vec![];
            for i in 0..60 {
                let next = step * i;
                if !k.whole(A, next, step, &kept) {
                    open.push(next)
                }
            }
            // from the first frame whose window holds it to the frame itself, and no others
            let want: Vec<i64> = (0..60).map(|i| step * i).filter(|f| (0..=WINDOW).any(|w| f + step * w == not)).collect();
            assert_eq!(open, want, "step {step}");
            // one frame each, but for the first window
            let n = looked.borrow().len() as i64;
            assert_eq!((n, looked.borrow().iter().collect::<HashSet<_>>().len() as i64), (60 + WINDOW, 60 + WINDOW));
        }
    }
    #[test]
    fn another_place_begins_anew() {
        let all = |_: i64| true;
        let mut k = KeptAhead::default();
        assert!(k.whole(A, 0, 1, &all) && k.whole(A, 1, 1, &all));
        // a jump, another project, size or speed
        let after = |n: i64| move |f: i64| f >= n;
        assert!(!k.whole(A, 100, 1, &after(101)));
        for of in [(2, 2, 3, (4, 5), 1), (1, 9, 3, (4, 5), 1), (1, 2, 3, (4, 6), 1), (1, 2, 3, (4, 5), 2)] {
            let mut k = KeptAhead::default();
            assert!(k.whole(A, 0, 1, &all));
            assert!(!k.whole(of, 1, 1, &after(2)), "{of:?}");
        }
        // what was not there is looked at from the beginning
        let mut k = KeptAhead::default();
        assert!(k.whole(A, 0, 1, &all));
        k.missed();
        assert!(!k.whole(A, 1, 1, &after(2)));
    }
    /// What lies behind the end of a lap is not decoded: the next pass begins at its start.
    #[test]
    fn no_window_reaches_past_the_end_of_a_lap() {
        use crate::frames::tests::rig;
        use crate::playback::{Playback, ViewSettings};
        use pn_media::Priority;
        use std::time::{Duration, Instant};
        let (spy, fs, p) = rig(&[90]);
        let r = pn_base::FrameRate::new(60, 1);
        let mut q = (*p).clone();
        let id = *q.sequences.keys().next().unwrap();
        let s = q.seq_mut(id).unwrap();
        (s.mark_in, s.mark_out) = (Some(r.from_frame(20)), Some(r.from_frame(60)));
        let pb = Playback::new(std::sync::Arc::new(pn_model::Document::new(q)), fs);
        pb.set_view(ViewSettings { w: 64, h: 36, ..ViewSettings::default() });
        pb.set_loop(true);
        pb.play(1.0);
        // two laps: their ends are announced, whenever that is
        let t = Instant::now();
        let ends = || spy.all.lock().windows(2).filter(|w| w[0].2 >= 50 && w[1].2 < 30).count();
        while ends() < 2 {
            assert!(t.elapsed() < Duration::from_secs(120), "it never came round");
            pb.current();
            std::thread::sleep(Duration::from_millis(5));
        }
        pb.shutdown();
        let all = spy.all.lock().clone();
        let told: Vec<(i64, u32)> = all.iter().filter(|x| x.0 == Priority::Interactive && x.3 == 1).map(|x| (x.2, x.4)).collect();
        assert!(told.len() > 20 && told.iter().all(|(next, ahead)| next + i64::from(*ahead) < 60), "{told:?}");
        assert!(told.iter().any(|(next, ahead)| next + i64::from(*ahead) == 59), "and up to it: {told:?}");
    }
}
