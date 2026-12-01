//! Seeking decodes no more than the picture needs: of the pictures between a sync picture and the one that is wanted, hardware encoders make three of
//! four for their own sake only (two B pictures that nothing refers to and one that only those do, per P picture), without saying so in the stream
//! other than by what the others refer to. That is read from the heads of the slices (`pn_demux::refs`).
//!
//! What is left out are holes of the cursor. The last picture of a way is decoded with everything that the pictures behind it may refer to, so that a
//! cursor that arrived goes on as if nothing had been left out. A decoder that fails behind a hole is not asked why: from then on everything of this
//! file is decoded, as it is where heads cannot be read (other codecs, layers, fields, long-term references, slow disks).
use super::cursor::{Cursor, Job};
use super::*;
use pn_demux::refs::{self, Head, Sets};
use std::sync::atomic::AtomicBool;

/// Ways longer than this are not planned.
const LONGEST: u32 = 1200;
/// Heads that took longer than this were not there yet, and so many of them on a way are too many: a disk that is so slow has read the pictures
/// meanwhile. (Not the time of all of them: a busy machine is not a slow disk.) Tests count, whatever the machine does.
const SLOW: Duration = Duration::from_millis(3);
const SLOW_ONES: usize = if cfg!(debug_assertions) { usize::MAX } else { 6 };
/// Heads that are kept.
const HEADS: usize = 1 << 16;
/// The frames in front of one that was looked for, which are made when there is nothing else to do: the next step is often one back.
pub(super) const BEFORE: i64 = 6;

pub(super) struct Thin {
    sets: Sets,
    nal_len: usize,
    own: Vec<Vec<u8>>,
    heads: Mutex<HashMap<u32, Option<Head>>>,
    off: AtomicBool,
}
impl Thin {
    pub(super) fn of(t: &VTrack) -> Option<Thin> {
        let [run] = &t.runs[..] else { return None };
        let b = &run.bits;
        let plain = !t.intra() && t.plain() && !t.desc.alpha && !t.desc.spatial && !t.info.interlaced;
        if !plain || b.codec != super::super::nal::Codec::Hevc || b.framing != pn_demux::Framing::LengthPrefixed {
            return None;
        }
        let sets = Sets::new(&b.sets)?;
        Some(Thin { sets, nal_len: b.nal_len, own: b.sets.clone(), heads: Mutex::default(), off: AtomicBool::new(false) })
    }
    pub(super) fn on(&self) -> bool {
        !self.off.load(Relaxed)
    }
    /// A decoder failed behind a hole: true for the first one.
    pub(super) fn failed(&self) -> bool {
        !self.off.swap(true, Relaxed)
    }
    /// The head of a sample, read from the first bytes of it. Err: it cannot be read now.
    fn read(&self, t: &VTrack, s: &pn_demux::Sample) -> Result<Option<Head>> {
        let (mut buf, mut at, mut have) = ([0u8; 1024], 0u64, 0usize);
        let mut from = 0u64;
        for _ in 0..8 {
            let n = (s.size as u64 - from).min(buf.len() as u64) as usize;
            t.file.read_into(s.offset + from, &mut buf[..n])?;
            have = have.max(n);
            loop {
                let k = (at - from) as usize;
                let Some(l) = buf[..n].get(k..k + self.nal_len) else { break };
                let len = l.iter().fold(0u64, |a, b| a << 8 | *b as u64);
                let body = at + self.nal_len as u64;
                if len < 2 || body + len > s.size as u64 {
                    return Ok(None);
                }
                let here = &buf[(k + self.nal_len).min(n)..n];
                let here = &here[..here.len().min(len as usize)];
                if here.len() < 2 {
                    break;
                }
                match here[0] >> 1 & 63 {
                    ..32 if here.len() < (len as usize).min(refs::HEAD) => break,
                    ..32 => return Ok(self.sets.head(here)),
                    // parameter sets in between that say something else
                    32..=34 if here.len() < len as usize => {
                        if len as usize > buf.len() {
                            return Ok(None);
                        }
                        break;
                    }
                    32..=34 if !self.own.iter().any(|o| o == here) => return Ok(None),
                    _ => at = body + len,
                }
            }
            // (more than lies here)
            if at == from && n as u64 + from >= s.size as u64 {
                return Ok(None);
            }
            from = at;
            if from + self.nal_len as u64 >= s.size as u64 {
                return Ok(None);
            }
        }
        Ok(None)
    }
    /// The heads of some samples, None when one of them cannot be had (in time).
    fn heads(&self, t: &VTrack, from: u32, to: u32) -> Option<Vec<Head>> {
        let missing: Vec<u32> = {
            let mut g = self.heads.lock();
            if g.len() > HEADS {
                g.clear()
            }
            (from..=to).filter(|k| !g.contains_key(k)).collect()
        };
        if missing.len() > 4 {
            missing.iter().map(|k| &t.samples[*k as usize]).for_each(|s| t.file.advise(s.offset, (s.size as u64).min(1024)))
        }
        let mut slow = 0;
        for k in &missing {
            let since = Instant::now();
            let h = self.read(t, &t.samples[*k as usize]).ok()?;
            slow += (since.elapsed() > SLOW) as usize;
            let known = h.is_some();
            self.heads.lock().insert(*k, h);
            if !known || slow > SLOW_ONES {
                return None;
            }
        }
        let g = self.heads.lock();
        (from..=to).map(|k| g.get(&k).cloned().flatten()).collect()
    }
}
/// What of the samples `start..=target` is decoded.
pub(super) struct Plan {
    pub(super) start: u32,
    pub(super) target: u32,
    need: Vec<bool>,
    own: Vec<Option<Vec<u32>>>,
}
impl Plan {
    /// Sample `p` is needed for what is wanted.
    pub(super) fn needs(&self, p: u32) -> bool {
        p.checked_sub(self.start).and_then(|k| self.need.get(k as usize)).copied().unwrap_or(p > self.target)
    }
    /// Something that was left out on the way is needed now.
    pub(super) fn hits(&self, holes: &[u32]) -> bool {
        holes.iter().any(|h| self.needs(*h))
    }
    /// Nothing that a sample refers to was left out.
    pub(super) fn whole(&self, p: u32, holes: &[u32]) -> bool {
        let own = p.checked_sub(self.start).and_then(|k| self.own.get(k as usize));
        own.is_some_and(|o| o.as_ref().is_some_and(|o| o.iter().all(|k| holes.binary_search(&(self.start + k)).is_err())))
    }
    /// Those that are decoded, as (first byte, bytes) of what lies (almost) together.
    pub(super) fn bytes(&self, samples: &[pn_demux::Sample]) -> Vec<(u64, u64)> {
        let mut v: Vec<(u64, u64)> = vec![];
        for p in (self.start..=self.target).filter(|p| self.needs(*p)) {
            let s = &samples[p as usize];
            match v.last_mut() {
                Some(l) if s.offset >= l.0 && s.offset <= l.0 + l.1 + (64 << 10) => l.1 = (s.offset + s.size as u64 - l.0).max(l.1),
                _ => v.push((s.offset, s.size as u64)),
            }
        }
        v
    }
}
impl Inner {
    /// What has to be decoded from `start` on, for `target` and everything behind it, and for `also` (samples in front of it). None: everything.
    fn plan(&self, start: u32, target: u32, also: &[u32]) -> Option<Plan> {
        let th = self.thin.as_ref().filter(|t| t.on())?;
        if target < start + 2 || target - start > LONGEST {
            return None;
        }
        let r = refs::resolve(&th.sets, &th.heads(&self.t, start, target)?);
        let need = refs::needed(&r, also.iter().filter_map(|p| p.checked_sub(start)))?;
        Some(Plan { start, target, need, own: r.into_iter().map(|x| x.map(|x| x.0)).collect() })
    }
    /// The plan for a job of a cursor that is at `from`; None where everything is decoded, or wanted.
    pub(super) fn planned(&self, c: &mut Cursor, job: &Job, from: u32) {
        if c.plan.as_ref().is_some_and(|p| (p.start, p.target) == (job.start, job.target)) {
            return;
        }
        c.plan = None;
        if self.thin.as_ref().is_none_or(|t| !t.on()) || (from >= job.target && c.holes.is_empty()) {
            return;
        }
        let also: Vec<u32> = {
            let st = self.st.lock();
            // the whole way where something is not as it should be
            if !st.troubles.none() {
                return;
            }
            let wanted = |p: &u32| {
                let f = self.t.pres[*p as usize] as i64;
                f >= 0 && (self.asked(&st, f) || (job.whole.0..=job.whole.1).contains(&f))
            };
            (from..job.target).filter(wanted).collect()
        };
        if also.len() as u32 == job.target - from && c.holes.is_empty() {
            return;
        }
        c.plan = self.plan(job.start, job.target, &also)
    }
    /// Somebody waits for this frame, or a window has it.
    pub(super) fn asked(&self, st: &State, frame: i64) -> bool {
        st.reqs.iter().any(|r| r.frame == frame || (frame == self.t.first_decodable() && r.frame < frame)) || st.streams.iter().any(|x| self.wants(x, frame))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_a_plan_says() {
        // samples 10..=14, of which 12 and 13 are left out; 13 refers to 12
        let own = vec![Some(vec![]), Some(vec![0]), Some(vec![0, 1]), Some(vec![2]), Some(vec![1])];
        let p = Plan { start: 10, target: 14, need: vec![true, true, false, false, true], own };
        assert_eq!((9..=16).map(|s| p.needs(s)).collect::<Vec<_>>(), [false, true, true, false, false, true, true, true]);
        assert!(!p.hits(&[]) && !p.hits(&[7, 12, 13]) && p.hits(&[7, 11]) && p.hits(&[14]));
        assert!(p.whole(12, &[]) && p.whole(13, &[]) && !p.whole(13, &[12]) && !p.whole(14, &[11]) && p.whole(14, &[12, 13]) && !p.whole(15, &[]));
    }
}
