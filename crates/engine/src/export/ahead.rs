//! The shaders of pictures that come later are made beside those that are rendered now. A clip with another grade is another program; a render waits for its
//! programs (all pictures of a file are made by the same code), and one that begins to make each at its cut stands still there, with the encoder, for as long
//! as the compiler takes: a quarter of a second, four times that on a Mac that has other work.
use super::*;
use pn_render::{Content, Item};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::*};

/// Where the render is.
#[derive(Default)]
pub(super) struct Place {
    at: AtomicI64,
    over: AtomicBool,
}
impl Place {
    /// Picture `n` is begun.
    pub fn at(&self, n: i64) {
        self.at.store(n, Relaxed)
    }
}
/// It is over when this goes.
pub(super) struct Until<'a>(pub &'a Place);
impl Drop for Until<'_> {
    fn drop(&mut self) {
        self.0.over.store(true, Release)
    }
}
/// Seconds of the timeline that it looks ahead: the compiler makes three programs a second, a film has a cut every two or three.
const LEAD: i64 = 8;
/// The frames of a timeline, from the beginning of `range`, at which other clips are shown than before.
pub(super) fn cuts(seq: &Sequence, range: (i64, i64)) -> Vec<i64> {
    let mut v: Vec<i64> = vec![range.0];
    for c in seq.video.iter().filter(|t| !t.muted).flat_map(|t| &t.clips).filter(|c| c.enabled) {
        let at = seq.rate.to_frame_round(c.start);
        // (both sides of a transition are there from its beginning on)
        let before = c.head.as_ref().map_or(0, |h| seq.rate.to_frame_round(h.dur.mul_f64(h.align.clamp(0.0, 1.0) as f64)));
        v.extend([at - before, at])
    }
    v.retain(|f| (range.0..range.1).contains(f));
    v.sort_unstable();
    v.dedup();
    v
}
/// The thread beside it.
pub(super) fn run(frames: &Arc<FrameServer>, p: &ProjectRef, seq: &SequenceRef, range: (i64, i64), s: &ExportSettings, place: &Place) {
    sys::set_thread_qos(sys::Qos::UserInitiated);
    let o = Exporter::opts(p, seq, s);
    let Ok(frame) = Framing::new(p, seq, s, o.w, o.h).whole(range) else { return };
    let over = || place.over.load(Acquire);
    let plan = |f: i64| {
        let t = seq.rate.from_frame(f);
        let (fp, fs) = frame.at(t);
        Plan::build(&fp, &fs, t, &o)
    };
    let of = Renderer::global();
    let lead = LEAD * seq.rate.nominal().max(1);
    // (counted in the pictures of the file)
    let rate = seq.rate.fps() / s.rate.unwrap_or(seq.rate).fps();
    for (k, f) in cuts(seq, range).into_iter().enumerate() {
        while !over() && f - range.0 > (place.at.load(Relaxed) as f64 * rate) as i64 + lead {
            std::thread::sleep(std::time::Duration::from_millis(10))
        }
        if over() {
            return;
        }
        autorelease(|| {
            let plan = plan(f);
            if k == 0 {
                // (decoded while its shaders are made)
                let r = frames.reader(Priority::Background);
                r.hint(&plan, 1, 4, seq.rate);
                if let Err(e) = pn_render::output::warm() {
                    logd!("export", "ahead: {e:#}")
                }
                of.ahead(&plan);
                first(&r, &plan, of)
            } else {
                of.ahead(&plan);
            }
        })
    }
}
/// The first picture is recorded and not drawn while the encoder is being opened: what it needs beside the programs of its grades is there then.
fn first(r: &crate::frames::Reader, plan: &Plan, of: &Renderer) {
    // (nothing that keeps something of what it draws)
    let plain = |i: &Item| matches!(i, Item::Layer(l) if !l.clip.fx.iter().any(|f| f.enabled) && matches!(l.content, Content::Frame { .. }));
    if !plan.items.iter().all(plain) {
        return;
    }
    let q = &gpu().background;
    let set = r.collect(plan);
    let Some(mut cmd) = q.cmd_unless("export.first", &|| false) else { return };
    let tex = plan.target(q, fmt::RGBA16F);
    if let Err(e) = of.render(&mut cmd, plan, &r.lookup(&set), &tex, q) {
        logd!("export", "ahead: {e:#}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Every frame at which other clips are shown than before: cuts, both ends of what is seen of a transition, on every track that is seen; once, in order,
    /// and the first one of the range.
    #[test]
    fn where_other_clips_are_shown() {
        let r = FrameRate::new(25, 1);
        let clip = |id: Id, at: i64, n: i64| Clip { id, start: r.from_frame(at), dur: r.from_frame(n), ..Default::default() };
        let mut b = clip(2, 50, 40);
        b.head = Some(Transition { dur: r.from_frame(20), align: 0.5, ..Default::default() });
        let one = Track { id: 10, clips: vec![Arc::new(clip(1, 0, 50)), Arc::new(b), Arc::new(clip(3, 90, 10))], ..Default::default() };
        let two = Track { id: 11, clips: vec![Arc::new(clip(4, 90, 5)), Arc::new(Clip { enabled: false, ..clip(5, 97, 5) })], ..Default::default() };
        let hidden = Track { id: 12, muted: true, clips: vec![Arc::new(clip(6, 33, 5))], ..Default::default() };
        let s = Sequence { rate: r, video: vec![Arc::new(one), Arc::new(two), Arc::new(hidden)], ..Default::default() };
        assert_eq!(cuts(&s, (0, 200)), [0, 40, 50, 90]);
        assert_eq!(cuts(&s, (45, 90)), [45, 50]);
        assert_eq!(cuts(&Sequence::default(), (3, 9)), [3]);
    }
}
