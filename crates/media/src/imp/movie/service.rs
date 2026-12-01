//! When it is not the file: the decoders of the system are sometimes not there, or fail on data that is sound, for a moment (too many of them, a
//! service that starts again). Nothing of that says anything about the file. It is tried again with a decoder made anew, after growing
//! pauses that hold up nobody else, and after a while whoever waits is told that the frame is not available.
use super::*;

/// Who a status is about.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub(super) enum Blame {
    /// The session, the decoder or the service behind it.
    Service,
    /// There is no decoder for this format, and there will not be one.
    Format,
    /// The data, if it happens again and again (`damage`): the decoders say this of sound data as well when they are in trouble.
    Data,
}
pub(super) fn blame(status: i32) -> Blame {
    match status {
        // invalid session, allocation failed, no instance, malfunction, not available now
        -12903 | -12904 | -12907 | -12911 | -12913 => Blame::Service,
        // decoder removed, session malfunction, callback messaging, unknown
        -17690 | -17691 | -17695 | -17696 => Blame::Service,
        // the same in the numbers of the old codecs: codecErr, codecImageBufErr, codecScreenBufErr, codecSpoolErr, codecAbortErr, memFullErr
        -8960 | -8964 | -8965 | -8966 | -8967 => Blame::Service,
        // no memory, no picture buffer
        -108 | -6662 => Blame::Service,
        // no decoder, unsupported format (also in the old number), authorization, Rosetta, extension
        -12906 | -12910 | -8970 | -8961 | -12210 | -17692 | -17697 | -19510 => Blame::Format,
        _ => Blame::Data,
    }
}
/// When there was last evidence in this process that the decoders of the system are in trouble.
/// Where it was seen: file and group of pictures, None for decoders that are not there at all.
type Seen = Option<(u32, u32)>;
static SHAKY: Mutex<Vec<(Seen, Instant)>> = Mutex::new(vec![]);
pub(super) fn shake(seen: Seen) {
    let now = Instant::now();
    let mut g = SHAKY.lock();
    // the last time of each
    g.retain(|s| s.0 != seen);
    if g.len() >= 64 {
        g.remove(0);
    }
    g.push((seen, now));
}
/// Something failed that is sound, or there was no decoder or no memory, after this: what fails meanwhile says nothing about data. That the
/// failures of one group of pictures move is not evidence for that group.
pub(super) fn shaken_since(t: Instant, group: (u32, u32)) -> bool {
    SHAKY.lock().iter().any(|s| s.1 >= t && s.0 != Some(group))
}
/// Statuses that damaged data does not cause.
fn resources(status: i32) -> bool {
    matches!(status, -12907 | -12913 | -17690 | -17696 | -108 | -6662)
}
/// How long to wait before the next try. Whoever begins to wait in the middle of an outage sees several tries.
pub(super) fn pause(tries: u32) -> Duration {
    let ms = [50, 100, 300, 800, 1500].get(tries.saturating_sub(1) as usize).copied().unwrap_or(2000);
    Duration::from_millis(ms).min(crate::patience() / 4)
}
/// The decoders of a source cannot be had.
#[derive(Clone)]
pub(super) struct Outage {
    pub(super) tries: u32,
    pub(super) next: Instant,
    pub(super) status: i32,
}
impl Inner {
    /// Not the data's fault. Nothing is decoded for a moment.
    pub(super) fn outage(&self, st: &mut State, status: i32) {
        let now = Instant::now();
        if resources(status) {
            shake(None)
        }
        let o = st.outage.get_or_insert(Outage { tries: 0, next: now, status });
        // several frames that fail together are one failure
        if o.tries == 0 || now >= o.next {
            o.tries += 1;
            o.next = now + pause(o.tries);
        }
        o.status = status;
        if !self.told_service.swap(true, Relaxed) {
            logw!("media", "{}: the decoder is not available at the moment ({}); tried again", self.t.path.display(), os_err(status))
        }
    }
    /// A decoder gave a picture, or took a sample: there are decoders.
    pub(super) fn works(&self, st: &mut State, decoder: u64) {
        st.outage = None;
        st.works = st.works.max(decoder);
    }
    /// The same, of a sample in front of the one that failed, when that is heard of only afterwards: as if it had been the other way round, where
    /// the failure is the first of an outage.
    pub(super) fn worked(&self, st: &mut State, decoder: u64) {
        if let Some(o) = &mut st.outage {
            o.tries = o.tries.min(1);
            o.next = o.next.min(Instant::now() + pause(1));
        }
        st.works = st.works.max(decoder);
    }
    /// Why a frame cannot be had at the moment: how often it was tried, what the decoder said.
    fn trouble(&self, st: &State, frame: i64) -> Option<(u32, i32)> {
        if let Some(o) = &st.outage {
            return Some((o.tries, o.status));
        }
        let s = self.t.sample_of(frame.max(self.t.first_decodable()));
        self.doubt(st, self.t.start_for(s), s).map(|b| (b.tries as u32, b.status))
    }
    /// Those who wait for something that does not come for too long are told: from the first trouble on, whatever else is decoded meanwhile.
    pub(super) fn tell_unavailable(&self, st: &mut State) {
        if st.outage.is_none() && !st.troubles.doubtful() && st.reqs.iter().all(|r| r.troubled.is_none()) {
            return;
        }
        let limit = crate::patience();
        let mut k = 0;
        while k < st.reqs.len() {
            let trouble = self.trouble(st, st.reqs[k].frame);
            let r = &mut st.reqs[k];
            if trouble.is_some() {
                r.troubled.get_or_insert_with(Instant::now);
            }
            let Some(since) = r.troubled.filter(|t| t.elapsed() > limit) else {
                k += 1;
                continue;
            };
            let (tries, status) = trouble.unwrap_or((0, 0));
            let why = match status {
                0 => "it fails now and then".into(),
                NO_PICTURE => "the decoder returned no picture".into(),
                s => os_err(s),
            };
            let tries = if tries > 0 { format!("tried {tries} times") } else { "tried".into() };
            let (secs, path) = (since.elapsed().as_secs_f32(), self.t.path.display());
            let text =
                format!("frame {} of {path} is not available: the decoder fails at the moment ({why}); {tries} in {secs:.1} s", r.frame);
            finish(st.reqs.swap_remove(k).waiters, Err(MediaError::new(Fault::Unavailable, text)))
        }
        self.note_interactive(st);
    }
    /// It is too early for a frame; what is behind it can be had meanwhile.
    pub(super) fn doubted(&self, st: &State, frame: i64) -> bool {
        let s = self.t.sample_of(frame.max(self.t.first_decodable()));
        st.troubles.doubtful() && self.too_early(st, self.t.start_for(s), s)
    }
    /// It is too early to try a sample (again) that is decoded from `start` on.
    pub(super) fn too_early(&self, st: &State, start: u32, s: u32) -> bool {
        st.troubles.doubtful() && self.doubt(st, start, s).is_some_and(|b| b.next > Instant::now())
    }
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::super::tests::{ALONE, intra, movie, turns, until};
    use super::*;
    use crate::{Ask, inject};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::AtomicU32;

    fn of(p: &Path, f: impl Fn(Option<u32>) -> Option<i32> + Send + Sync + 'static) -> inject::Injected {
        let p = p.to_path_buf();
        inject::rule(move |q, s| if q == p { f(s) } else { None })
    }
    struct Patience;
    impl Patience {
        fn new(ms: u64) -> Patience {
            inject::set_patience(Some(Duration::from_millis(ms)));
            Patience
        }
    }
    impl Drop for Patience {
        fn drop(&mut self) {
            inject::set_patience(None)
        }
    }
    fn need(m: &Arc<Movie>, i: i64) -> Result<FrameRef> {
        crate::need(&[(m.clone() as Arc<dyn VideoSource>, i)], &Ask { limit: Duration::from_secs(60), ..Ask::default() }).pop().unwrap()
    }
    fn sound(m: &Arc<Movie>, i: i64) {
        let f = need(m, i).unwrap_or_else(|e| panic!("frame {i}: {e:#}"));
        assert_eq!((f.index, f.concealed), (i, false), "frame {i}");
    }
    fn decoders(m: &Movie) -> u64 {
        m.i.st.lock().decoders
    }
    /// A file of intra frames and one of long GOPs.
    fn both() -> Vec<PathBuf> {
        [intra(), turns(1, 60, "2")].into_iter().flatten().collect()
    }
    #[test]
    fn who_is_to_blame() {
        // others set the patience
        let _alone = ALONE.lock();
        // what a decoder says of bad data it also says when it is in trouble; everything unknown as well
        assert!([-12909, -8969, -17694, NO_PICTURE, BAD_SAMPLE, -1].iter().all(|s| blame(*s) == Blame::Data));
        assert!([-12903, -12904, -12911, -12913, -17690, -17691, -17695, -8960].iter().all(|s| blame(*s) == Blame::Service));
        assert!([-12906, -12910, -8970].iter().all(|s| blame(*s) == Blame::Format));
        assert!((1..20).map(pause).is_sorted() && pause(1) < Duration::from_millis(100) && pause(99) == Duration::from_secs(2));
    }
    /// Every decode fails for a while, with what the decoders said in M-4 and with other things: the frames come when it is over, and nothing
    /// is said about the file.
    #[test]
    fn a_service_that_fails_is_not_damage() {
        let _alone = ALONE.lock();
        for (k, p) in both().iter().enumerate() {
            for status in [-8969, -12909, -12911, -12903] {
                cache().clear();
                let m = movie(9500 + k as u32, p);
                sound(&m, 3);
                let t = Instant::now();
                let _r = of(p, move |s| s.filter(|_| t.elapsed() < Duration::from_millis(1200)).map(|_| status));
                // several frames, also some in a row, from several threads
                std::thread::scope(|sc| {
                    for i in [20, 21, 22, 40, 59] {
                        let m = &m;
                        sc.spawn(move || sound(m, i));
                    }
                });
                assert!(t.elapsed() >= Duration::from_millis(1200), "{status}");
                (0..60).for_each(|i| sound(&m, i));
                assert!(m.damage().is_empty(), "{status}: {:?}", m.damage());
                let st = m.i.st.lock();
                assert!(st.outage.is_none() && !st.troubles.doubtful() && st.decoders > 1, "{status}");
            }
        }
    }
    /// No decoder can be made for a while. Frames that are there are given out at once meanwhile: nobody is held up.
    #[test]
    fn no_decoder_for_a_while() {
        let _alone = ALONE.lock();
        for (k, p) in both().iter().enumerate() {
            cache().clear();
            let m = movie(9510 + k as u32, p);
            let n = Arc::new(AtomicU32::new(0));
            let c = n.clone();
            let _r = of(p, move |s| if s.is_none() && c.fetch_add(1, Relaxed) < 5 { Some(-12913) } else { None });
            sound(&m, 30);
            assert_eq!(n.load(Relaxed), 6);
            drop(_r);
            // again, with a picture in the cache: the decoder in use is taken away first
            let n = Arc::new(AtomicU32::new(0));
            let c = n.clone();
            let _r = of(p, move |s| match s {
                Some(_) if c.load(Relaxed) < 6 => Some(-12911),
                None if c.fetch_add(1, Relaxed) < 6 => Some(-12913),
                _ => None,
            });
            std::thread::scope(|sc| {
                let h = sc.spawn(|| sound(&m, 55));
                until("it is tried", || n.load(Relaxed) > 2);
                let t = Instant::now();
                (0..50).for_each(|_| sound(&m, 30));
                assert!(t.elapsed() < Duration::from_millis(500), "the scheduler was held up: {:?}", t.elapsed());
                h.join().unwrap();
            });
            assert!(m.damage().is_empty());
        }
    }
    /// It stays away: whoever waits is told after a while, with the cause and the time; nothing of that is kept.
    #[test]
    fn a_service_that_stays_away() {
        let _alone = ALONE.lock();
        for (k, p) in both().iter().enumerate() {
            for (what, status) in [(true, -12913), (false, -8969), (false, -12909), (false, -17690)] {
                cache().clear();
                let m = movie(9520 + k as u32, p);
                sound(&m, 1);
                let _p = Patience::new(1500);
                let r = of(p, move |s| (s.is_none() == what || !what).then_some(status));
                // a decoder that cannot be made is one that is needed: the one in use goes
                let _q = what.then(|| of(p, |s| s.filter(|s| *s > 20).map(|_| -12911)));
                for i in [50, 51] {
                    let (t, e) = (Instant::now(), need(&m, i).err().unwrap_or_else(|| panic!("{status}: frame {i} came")));
                    let text = format!("{e:#}");
                    assert_eq!(MediaError::of(&e), Some(Fault::Unavailable), "{text}");
                    let name = p.file_name().unwrap().to_str().unwrap();
                    assert!(text.contains(name) && text.contains("tried") && !text.contains("damaged"), "{text}");
                    assert!(text.contains(&status.to_string()) || text.contains("-12911"), "{status}: {text}");
                    assert!(t.elapsed() < Duration::from_secs(6), "{:?}", t.elapsed());
                }
                assert!(m.damage().is_empty(), "{status}: {:?}", m.damage());
                drop((r, _q));
                for i in [50, 51, 2, 59] {
                    sound(&m, i)
                }
                assert!(m.damage().is_empty() && m.i.st.lock().outage.is_none());
            }
        }
    }
    /// A sample that fails each time, in decoders made anew that decode the others: that, and what depends on it, is damaged.
    #[test]
    fn damage_is_what_fails_again_and_again() {
        let _alone = ALONE.lock();
        for (k, p) in both().iter().enumerate() {
            let m = movie(9530 + k as u32, p);
            let intra = m.i.t.intra();
            // in the middle of a GOP, and its first sample
            for at in [34u32, 40] {
                for status in [-8969, -12909, -12911] {
                    cache().clear();
                    drop(movie(9540, p));
                    let m = movie(9540, p);
                    let frame = m.i.t.pres[at as usize] as i64;
                    let end = if intra { at + 1 } else { m.i.t.next_sync(at) };
                    let hit: Vec<i64> = (at..end).map(|s| m.i.t.pres[s as usize] as i64).filter(|f| *f >= 0).collect();
                    let _r = of(p, move |s| (s == Some(at)).then_some(status));
                    let t = Instant::now();
                    let f = need(&m, frame).unwrap_or_else(|e| panic!("{status} at {at}: {e:#}"));
                    assert!(f.concealed, "{status} at {at}");
                    assert!(t.elapsed() >= Duration::from_millis(300), "{status} at {at} after {:?}", t.elapsed());
                    assert!(decoders(&m) >= 3, "{} decoders", decoders(&m));
                    let mut list: Vec<i64> = m.damage().iter().flat_map(|d| d.from..d.to).collect();
                    list.sort_unstable();
                    let mut want = hit.clone();
                    want.sort_unstable();
                    assert_eq!(list, want, "{status} at {at}");
                    for i in (0..60).filter(|i| !hit.contains(i)) {
                        sound(&m, i)
                    }
                    assert_eq!(m.damage().iter().map(|d| d.to - d.from).sum::<i64>(), want.len() as i64);
                }
            }
        }
    }
    /// M-6: the sample right behind the key frame, asked for first in a file that was just opened. The failure is there before the picture of the
    /// key frame, which all the same is what shows that the decoders work.
    #[test]
    fn damage_right_behind_the_key_frame() {
        let _alone = ALONE.lock();
        let _p = Patience::new(60_000);
        let Some(p) = turns(1, 60, "2") else { return };
        for at in [0u32, 13, 25] {
            for status in [-12911, -12909, -8969] {
                cache().clear();
                let m = movie(9545, &p);
                let at = m.i.t.sync_at(at) + 1;
                let frame = m.i.t.pres[at as usize] as i64;
                let _r = of(&p, move |s| (s == Some(at)).then_some(status));
                let t = Instant::now();
                let f = need(&m, frame).unwrap_or_else(|e| panic!("{status} at {at}: {e:#}"));
                assert!(f.concealed, "{status} at {at}");
                let ms = t.elapsed().as_millis();
                println!("KEY {status} at {at}: {ms} ms, {} decoders", decoders(&m));
                // not how long it took, which the machine decides: how often it was tried
                assert!((3..=12).contains(&decoders(&m)), "{status} at {at}: {} decoders", decoders(&m));
                let before = m.i.t.pres[m.i.t.sync_at(at) as usize] as i64;
                sound(&m, before);
            }
        }
    }
    /// Sixty frames in one group of pictures; None without ffmpeg.
    fn one_group() -> Option<PathBuf> {
        let p = turns(1, 60, "0")?.with_file_name("one_group.mp4");
        let a = ["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25,trim=end_frame=180", "-threads", "4"];
        let b = ["-pix_fmt", "yuv420p", "-c:v", "libx264", "-g", "60", "-bf", "0", "-x264-params", "scenecut=0"];
        if !p.exists() && !std::process::Command::new("ffmpeg").args(a).args(b).arg(&p).status().is_ok_and(|s| s.success()) {
            return None;
        }
        Some(p)
    }
    /// M-6: the decoder notices at one sample or at another. It is the data all the same, from the first of them on.
    #[test]
    fn damage_whose_failures_move() {
        let _alone = ALONE.lock();
        let _p = Patience::new(60_000);
        let Some(p) = one_group() else { return };
        // the n-th time that sample 84 is decoded; whoever gets past it fails at 85 or 86
        let ways: [(u32, fn(u32) -> bool); 4] = [(85, |n| n % 2 == 0), (85, |n| n % 2 == 1), (86, |n| n % 3 != 1), (85, |n| n == 0)];
        for (k, (always, first)) in ways.into_iter().enumerate() {
            cache().clear();
            let m = movie(9546, &p);
            let n = AtomicU32::new(0);
            let _r = of(&p, move |s| match s {
                Some(84) => first(n.fetch_add(1, SeqCst)).then_some(-12909),
                Some(s) if s == always => Some(-12909),
                _ => None,
            });
            // as a render reads
            for i in 0..180 {
                m.i.hint(Priority::Interactive, 5, i, 1, 12, 1);
                let f = need(&m, i).unwrap_or_else(|e| panic!("way {k} frame {i}: {e:#}"));
                // a decoder that got past them delivered these before anybody knew
                let either = (84..always as i64).contains(&i);
                assert!(either || f.concealed == (always as i64..120).contains(&i), "way {k} frame {i}: marked {}", f.concealed);
            }
            let list: Vec<(i64, i64)> = m.damage().iter().map(|d| (d.from, d.to)).collect();
            assert!(list == [(84, 120)] || list == [(always as i64, 120)], "way {k}: {list:?}");
            assert!(decoders(&m) <= 16, "way {k}: {} decoders", decoders(&m));
        }
    }
    /// Decoders that fail here and there are not about the data, nor is a place that one of them gets past.
    #[test]
    fn failures_here_and_there_are_not_damage() {
        let _alone = ALONE.lock();
        let _p = Patience::new(60_000);
        let Some(p) = one_group() else { return };
        // one after the other, each nearer to the front than the one before: the same decoder does not meet two of them
        let far: &[u32] = &[112, 104, 97, 90, 83, 77, 70, 65];
        let parts: [(&str, &[&[u32]]); 3] = [
            ("far apart", &[far]),
            ("three times in a place", &[&[86, 85, 84]]),
            ("a place that one got past", &[&[86, 85], &[86, 85], &[86, 84]]),
        ];
        for (what, parts) in parts {
            let m = movie(9547, &p);
            for part in parts {
                cache().clear();
                let k = Arc::new(AtomicUsize::new(0));
                let (c, list) = (k.clone(), part.to_vec());
                let _r = of(&p, move |s| {
                    let hit = s.is_some() && s == list.get(c.load(SeqCst)).copied();
                    hit.then(|| {
                        c.fetch_add(1, SeqCst);
                        -12909
                    })
                });
                for i in 0..180 {
                    m.i.hint(Priority::Interactive, 5, i, 1, 12, 1);
                    let f = need(&m, i).unwrap_or_else(|e| panic!("{what} frame {i}: {e:#}"));
                    assert_eq!((f.index, f.concealed), (i, false), "{what} frame {i}");
                }
                assert!(k.load(SeqCst) >= part.len().min(2), "{what}: nothing was injected");
            }
            assert!(m.damage().is_empty(), "{what}: {:?}", m.damage());
        }
    }
    /// Twice is not enough, nor is it when nothing else is decoded in between.
    #[test]
    fn what_fails_twice_is_sound() {
        let _alone = ALONE.lock();
        for (k, p) in both().iter().enumerate() {
            cache().clear();
            let m = movie(9550 + k as u32, p);
            let n = Arc::new(AtomicU32::new(0));
            let c = n.clone();
            let _r = of(p, move |s| (s == Some(33) && c.fetch_add(1, Relaxed) < 2).then_some(-8969));
            (0..60).for_each(|i| sound(&m, i));
            assert!(n.load(Relaxed) >= 3 && m.damage().is_empty());
        }
    }
}
