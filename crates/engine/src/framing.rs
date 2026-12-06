//! The timeline as a job writes it: a picture of another shape (bars or cut edges instead of a distorted one) and what is burned in (`burnin`).
//! Both are ordinary timelines around the original one, so that everything else (grades, titles, subtitles, transitions) is untouched.
use crate::burnin::Marks;
use crate::export::{ExportSettings, Fit};
use pn_base::*;
use pn_model::*;
use std::sync::Arc;

pub struct Framing {
    p: ProjectRef,
    s: SequenceRef,
    /// Outer timeline when one is needed: (the first free id, template).
    outer: Option<(Id, Sequence)>,
    /// The picture has another shape than the timeline.
    shaped: bool,
    marks: Option<Marks>,
    /// The picture of the watermark.
    media: Id,
}
impl Framing {
    /// For a file that is written of these frames: everything that lies over the pictures is there.
    pub fn whole(self, range: (i64, i64)) -> Result<Framing> {
        let at = |f: i64| self.s.rate.from_frame(f);
        let bad = self.marks.as_ref().map_or(vec![], |m| m.unread(&self.s, (at(range.0), at(range.1))));
        ensure!(bad.is_empty(), "{}", bad.join("; "));
        Ok(self)
    }
    /// `w`, `h`: size of the written picture.
    pub fn new(p: &ProjectRef, s: &SequenceRef, set: &ExportSettings, w: u32, h: u32) -> Framing {
        let shape = |w: u32, h: u32| w as f64 / h.max(1) as f64;
        // both eyes in one picture: each in its half
        let (w, h) = match set.eyes {
            crate::export::Eyes::SideBySide if s.stereo => ((w / 2).max(1), h),
            crate::export::Eyes::TopBottom if s.stereo => (w, (h / 2).max(1)),
            _ => (w, h),
        };
        // as wide as it is seen: the frame that is written holds that in pixels of their own width
        let (pw, ph) = set.par_of(s);
        let w = if pw == ph { w } else { ((w as f64 * pw as f64 / ph as f64).round() as u32).max(1) };
        let other = (shape(w, h) / shape(s.width, s.height) - 1.0).abs() > 0.005 && !matches!(set.fit, Fit::Stretch | Fit::Inside);
        let mut f = Framing { p: p.clone(), s: s.clone(), outer: None, shaped: other, marks: Marks::of(set, p, s), media: 0 };
        if !(other || f.marks.is_some()) {
            return f;
        }
        let mut next = p.next_id.max(1);
        let mut id = || {
            next += 1;
            next
        };
        let (sid, cid, t1) = (id(), id(), id());
        let over: Vec<Id> = (0..f.marks.as_ref().map_or(0, Marks::tracks)).map(|_| id()).collect();
        f.media = id();
        // what is drawn has the shape of the timeline, in the size in which it is written
        if let Some(m) = &mut f.marks {
            let k = (w as f64 / s.width.max(1) as f64).max(h as f64 / s.height.max(1) as f64).min(8192.0 / s.width.max(s.height).max(1) as f64);
            if let Err(e) = m.draw(((s.width as f64 * k).round() as u32).max(2), ((s.height as f64 * k).round() as u32).max(2)) {
                logw!("export", "annotations: {e:#}")
            }
        }
        // (a picture each)
        let pictures = f.marks.as_ref().map_or(vec![], |m| m.media(f.media));
        for _ in 1..pictures.len() {
            id();
        }
        // the outer frame has the shape of the output; the height keeps nested pictures at full detail
        let (ow, oh) = if other { (w, h) } else { (s.width, s.height) };
        let mut c = Clip { id: cid, kind: ClipKind::Compound, sequence: s.id, dur: s.duration(), name: s.name.clone(), ..Default::default() };
        let fit = if set.fit == Fit::Fill { 1.0 } else { 0.0 };
        c.video.set_f(schemas::clip_video(), "fit", fit).expect("clips have 'fit'");
        let outer = Sequence {
            id: sid,
            name: s.name.clone(),
            rate: s.rate,
            width: ow,
            height: oh,
            sample_rate: s.sample_rate,
            start_tc: s.start_tc,
            drop_frame: s.drop_frame,
            stereo: s.stereo,
            video: std::iter::once(Track { id: t1, clips: vec![Arc::new(c)], ..Default::default() })
                .chain(over.iter().map(|t| Track { id: *t, ..Default::default() }))
                .map(Arc::new)
                .collect(),
            ..Default::default()
        };
        if !pictures.is_empty() {
            let mut proj = (**p).clone();
            proj.media.extend(pictures.into_iter().map(|m| (m.id, Arc::new(m))));
            f.p = Arc::new(proj);
        }
        if f.marks.is_none() {
            let mut proj = (**p).clone();
            proj.next_id = next + 1;
            let outer = Arc::new(outer);
            proj.sequences.insert(sid, outer.clone());
            f.p = Arc::new(proj);
            f.s = outer;
            return f;
        }
        f.outer = Some((next + 1, outer));
        f
    }
    /// Nothing is written over frame time `t`, and it has the shape of the timeline: the timeline itself shows it.
    pub fn bare(&self, t: Time) -> bool {
        let Some(marks) = self.marks.as_ref().filter(|_| !self.shaped) else { return !self.shaped };
        marks.clips(&self.p, &self.s, t, (self.s.width, self.s.height), 1, self.media).is_empty()
    }
    /// Project and timeline that show frame time `t`.
    pub fn at(&self, t: Time) -> (ProjectRef, SequenceRef) {
        let (Some((free, outer)), Some(marks)) = (&self.outer, &self.marks) else { return (self.p.clone(), self.s.clone()) };
        let mut q = outer.clone();
        let clips = marks.clips(&self.p, &self.s, t, (q.width, q.height), *free, self.media);
        let next = free + clips.len() as u64;
        // (those that have nothing to say at this time leave their track empty)
        for (k, c) in clips.into_iter().enumerate() {
            Arc::make_mut(&mut q.video[k + 1]).clips = vec![Arc::new(c)];
        }
        let mut proj = (*self.p).clone();
        proj.next_id = next;
        let q = Arc::new(q);
        proj.sequences.insert(q.id, q.clone());
        (Arc::new(proj), q)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wraps_only_when_needed() {
        let mut p = Project::default();
        let t = Track { id: 900, clips: vec![Arc::new(Clip { id: 901, kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND * 4, ..Default::default() })], ..Default::default() };
        p.next_id = 1000;
        let id = p.add_sequence(Sequence { width: 3840, height: 2160, rate: FrameRate::new(25, 1), video: vec![Arc::new(t)], ..Default::default() });
        let p = Arc::new(p);
        let s = p.seq(id).unwrap().clone();
        let set = ExportSettings::default();
        let same = Framing::new(&p, &s, &set, 1920, 1080);
        assert!(Arc::ptr_eq(&same.at(Time::ZERO).1, &s));
        let tall = Framing::new(&p, &s, &ExportSettings { fit: Fit::Fill, ..set.clone() }, 1080, 1920).at(Time::ZERO);
        assert_eq!((tall.1.width, tall.1.height), (1080, 1920));
        assert_eq!(tall.1.video[0].clips[0].sequence, id);
        assert_eq!(tall.1.video[0].clips[0].video.float(schemas::clip_video(), "fit", Time::ZERO), 1.0);
        assert!(Arc::ptr_eq(&Framing::new(&p, &s, &ExportSettings { fit: Fit::Stretch, ..set.clone() }, 1080, 1920).at(Time::ZERO).1, &s));
        let f = Framing::new(&p, &s, &ExportSettings { burn_timecode: true, ..set }, 1920, 1080);
        let (bp, b) = f.at(Time::SECOND);
        assert_eq!(b.video[1].clips[0].gen_params.text("text"), "00:00:01:00");
        assert!(b.video[1].clips[0].contains(Time::SECOND));
        assert!(pn_model::validate::validate(&bp).is_empty(), "{:?}", pn_model::validate::validate(&bp));
    }
}
