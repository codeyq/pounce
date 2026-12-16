//! Of a large photo what is on the screen comes first. At 100 % that is a twentieth of it: while a slider is dragged nothing else is drawn in full, and around it stands the same
//! picture in a smaller size, for whoever looks at all of it (scopes) or moves on. The whole photo follows when nothing changes any more.
use super::*;

/// What is on the screen of a frame that is there in a smaller size, in full.
pub struct Detail {
    pub tex: Tex,
    /// Where it lies in the frame (left, top, width, height, 0..1), and the part of it that is meant.
    pub at: [f32; 4],
    pub seen: [f32; 4],
}
/// Pixels of a picture up to which all of it is drawn as quickly.
const LARGE: u64 = 12_000_000;
/// The longer side of what stands around it.
const AROUND: u32 = 2400;
/// Nothing was changed for so many milliseconds: the whole photo is drawn.
pub(super) const WHOLE: u64 = 150;

impl Playback {
    /// What is on the screen of the frame (left, top, width, height, 0..1). None: all of it is looked at.
    pub fn set_seen(&self, part: Option<[f32; 4]>) {
        *self.seen.lock() = part
    }
    /// Draws what is on the screen of a large photo, and the rest of it smaller. None: the whole one is there, or comes as quickly.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn seen_first(self: &Arc<Self>, p: &ProjectRef, seq: &SequenceRef, f: i64, view: &ViewSettings, rev: u64, stale: &dyn Fn() -> bool) -> Option<()> {
        let (w, h) = (view.w, view.h);
        let [x, y, sw, sh] = (*self.seen.lock())?.map(|v| v.clamp(0.0, 1.0));
        if w as u64 * h as u64 <= LARGE || view.job.is_some() || self.trouble.lock().small > 0 {
            return None;
        }
        let whole = |c: &ViewerFrame| c.complete && (c.seq, c.frame, c.rev, c.tex.width(), c.tex.height()) == (seq.id, f, rev, w, h);
        if self.cur.load().as_ref().is_some_and(|c| whole(c)) {
            return None;
        }
        let epoch = self.epoch.load(Acquire);
        let t = seq.rate.from_frame(f);
        let (plan, o) = self.plan(p, seq, t, view, view.quality);
        let (x0, y0) = ((x * w as f32) as u32, (y * h as f32) as u32);
        let seen = [x0, y0, (((x + sw) * w as f32).ceil() as u32).min(w).saturating_sub(x0), (((y + sh) * h as f32).ceil() as u32).min(h).saturating_sub(y0)];
        let r = Renderer::global();
        let part = r.part_of(&plan, seen)?;
        let set = self.reader.collect_until(&plan, Some(stale));
        if !set.faults.is_empty() || self.over.load(Acquire) {
            return None;
        }
        let lookup = self.reader.lookup(&set);
        let q = &gpu().main;
        let (cut, less) = (plan.cut(part), plan.reduced(w.max(h).div_ceil(AROUND)));
        let (detail, tex) = (cut.target(q, view.fmt), less.target(q, view.fmt));
        let mut cmd = q.cmd_unless("viewer", &|| self.over.load(Acquire))?;
        let drawn = r.render(&mut cmd, &cut, &lookup, &detail, q).and_then(|a| Ok(a.complete && r.render(&mut cmd, &less, &lookup, &tex, q)?.complete));
        // (what is wrong with it is said when all of it is drawn)
        if !matches!(drawn, Ok(true)) {
            return None;
        }
        let of = |[x, y, sw, sh]: [u32; 4]| [x as f32 / w as f32, y as f32 / h as f32, sw as f32 / w as f32, sh as f32 / h as f32];
        let v = Arc::new(ViewerFrame {
            state: Arc::new(DRAWING.into()),
            shown: AtomicU64::new(0),
            epoch,
            tex,
            detail: Some(Detail { tex: detail, at: of(part), seen: of(seen) }),
            seq: seq.id,
            frame: f,
            t,
            photo: crate::photos::of_frame(seq, t),
            complete: false,
            faults: vec![],
            peak: plan.peak,
            out_space: o.output.unwrap_or_else(|| p.color_of(seq).output.clone()),
            rev,
            serial: self.serial.fetch_add(1, Relaxed),
            kept: None,
        });
        self.begin(cmd, &v, false);
        self.rendered.fetch_add(1, Relaxed);
        Some(())
    }
}
