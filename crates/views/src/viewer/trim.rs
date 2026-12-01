//! The trim display (6.8): while an edge is dragged the viewer shows the frames on both sides of the cut, slip and slide show four.
use crate::session::{Session, TrimPicture};
use crate::viewer::picture::{PAD, Painter, Side};
use crate::viewer::renders::{Renders, Want};
use pn_base::Id;
use pn_base::*;
use pn_model::Track;
use pn_model::*;
use pn_ui::core::Id as Wid;
use pn_render::viewer::ViewerParams;
use pn_ui::prelude::*;
use std::sync::Arc;

/// Slots of the pictures.
const SLOT: u32 = 16;

#[derive(Default)]
pub struct Trim {
    painters: Vec<Painter>,
    /// Projects that contain nothing but one frame of a clip: made from, clip, time, result.
    made: Vec<Option<(ProjectRef, TrimPicture, ProjectRef, Id)>>,
    used: usize,
}
/// A timeline of one frame: the clip with its grade, effects and transform, showing media time `src`.
pub fn one_frame(p: &ProjectRef, q: &Sequence, clip: Id, src: Time) -> Option<(ProjectRef, Id)> {
    let c = q.clip(clip)?;
    let mut k = (**c).clone();
    let fd = q.rate.frame_dur();
    let speed = if c.speed.abs() < 1e-6 { 1.0 } else { c.speed };
    // keyframes are where they would be when the edge came here
    let local = if c.has_source() { c.local_time(c.start) + (src - c.src_in).mul_f64(1.0 / speed) } else { src };
    (k.start, k.dur, k.src_in, k.freeze, k.reverse) = (Time::ZERO, fd, src.max(Time::ZERO), true, false);
    (k.speed, k.key_origin) = (1.0, local);
    k.set_fade_in(Time::ZERO);
    k.set_fade_out(Time::ZERO);
    (k.head, k.tail) = (None, None);
    k.remap.clear();
    let mut x = (**p).clone();
    let id = x.new_id();
    let t = Track { id: x.new_id(), clips: vec![Arc::new(k)], ..Default::default() };
    let s = Sequence {
        id,
        rate: q.rate,
        width: q.width,
        height: q.height,
        grade: q.grade.clone(),
        video: vec![Arc::new(t)],
        ..Default::default()
    };
    x.sequences.insert(id, Arc::new(s));
    Some((Arc::new(x), id))
}
/// Places of `n` pictures in an area.
pub fn cells(area: Rect, n: usize, aspect: f32) -> Vec<Rect> {
    let n = n.max(1);
    // as large as possible: one row, or two
    let best = [1usize, 2]
        .into_iter()
        .filter(|r| *r <= n)
        .max_by(|a, b| {
            let size = |rows: usize| {
                let cols = n.div_ceil(rows) as f32;
                let (w, h) = ((area.w - 8.0 * (cols - 1.0)) / cols, (area.h - 8.0 * (rows as f32 - 1.0)) / rows as f32);
                (w - 16.0).min((h - 36.0) * aspect)
            };
            size(*a).total_cmp(&size(*b))
        })
        .unwrap_or(1);
    let cols = n.div_ceil(best);
    let (w, h) = ((area.w - 8.0 * (cols as f32 - 1.0)) / cols as f32, (area.h - 8.0 * (best as f32 - 1.0)) / best as f32);
    (0..n).map(|i| rect(area.x + (i % cols) as f32 * (w + 8.0), area.y + (i / cols) as f32 * (h + 8.0), w, h)).collect()
}
impl Trim {
    /// The pictures of `s.trim` in `area`. False: there is nothing to trim.
    pub fn show(&mut self, ui: &mut Ui, s: &Session, r: &Renders, area: Rect, base: &ViewerParams) -> bool {
        let (Some(v), Some(q)) = (s.trim.clone(), s.seq().cloned()) else {
            self.forget(r);
            return false;
        };
        let th = ui.theme;
        let k = ui.draw.scale;
        let size = vec2(q.width as f32, q.height as f32);
        self.used = v.pictures.len().min(4);
        self.painters.resize_with(self.used.max(self.painters.len()), Painter::default);
        self.made.resize_with(self.used.max(self.made.len()), || None);
        for (i, (c, pic)) in cells(area, self.used, size.x / size.y.max(1.0)).into_iter().zip(&v.pictures).enumerate() {
            let mut body = c;
            let cap = body.cut_t(20.0);
            let f = Side::fit_px(body, size, k, PAD);
            let pr = rect(f[0] / k, f[1] / k, f[2] / k, f[3] / k);
            ui.draw.rect(pr, th.bg_black);
            let fresh = self.made[i].as_ref().is_some_and(|m| Arc::ptr_eq(&m.0, &s.f.p) && m.1 == *pic);
            if !fresh {
                self.made[i] = one_frame(&s.f.p, &q, pic.clip, pic.src).map(|(p, id)| (s.f.p.clone(), pic.clone(), p, id));
            }
            if let Some((_, _, p, id)) = &self.made[i] {
                let want = Want::Frame { project: p.clone(), seq: *id, t: Time::ZERO, w: f[2] as u32, h: f[3] as u32, only: None, ungraded: s.toggles.bypass, key: None, draft: true };
                if let (Some(d), _) = r.get(SLOT + i as u32, want) {
                    if let Some(shot) = &d.shot {
                        self.painters[i].draw(ui, shot, None, base, pr, c);
                    }
                }
            }
            let name = s.seq().and_then(|q| q.clip(pic.clip)).map(|c| c.name.clone()).unwrap_or_default();
            let cr = cap.inset2(8.0, 0.0);
            let tw = ui.draw.text.width(&pic.caption, N11).ceil();
            ui.draw.text_in(rect(cr.r() - tw, cr.y, tw, cr.h), &pic.caption, N11, th.text_1, Align::Right);
            ui.draw.text_elided(rect(cr.x, cr.y, (cr.w - tw - 8.0).max(0.0), cr.h), &name, T10, th.text_2, Align::Left, Elide::Middle);
            ui.node(Wid::NONE, ("trim", i), c, Role::Group, &name, |n| {
                n.value(pic.caption.clone());
            });
        }
        // how far, on a plate between the pictures
        let d = format!("{}{}", if v.delta < 0 { "−" } else { "+" }, v.delta.abs());
        let w = ui.draw.text.width(&d, N11).ceil() + 12.0;
        let b = ui.draw.snap_rect(rect(area.cx() - w * 0.5, area.b() - 26.0, w, 18.0));
        ui.draw.rrect(b, R2, th.plate_drag);
        ui.draw.text_in(b, &d, N11, th.text_1, Align::Center);
        true
    }
    fn forget(&mut self, r: &Renders) {
        for i in 0..std::mem::take(&mut self.used) {
            r.clear(SLOT + i as u32);
        }
        self.made.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_pictures_stand_beside_each_other_and_four_in_a_square() {
        let a = rect(0.0, 0.0, 800.0, 400.0);
        let two = cells(a, 2, 16.0 / 9.0);
        assert_eq!(two[0].y, two[1].y);
        assert!(two[1].x > two[0].x);
        let four = cells(rect(0.0, 0.0, 800.0, 500.0), 4, 16.0 / 9.0);
        assert_eq!((four[0].y, four[1].y), (0.0, 0.0));
        assert!(four[2].y > 0.0 && four[2].x == 0.0);
        for (i, c) in four.iter().enumerate() {
            for d in &four[i + 1..] {
                assert!(c.intersect(d).is_empty());
            }
        }
    }
    #[test]
    fn a_frame_of_a_clip_stands_alone() {
        let mut p = Project::default();
        let c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), start: Time::from_secs(5.0), dur: Time::from_secs(2.0), ..Default::default() };
        let cid = c.id;
        let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
        let q = Sequence { width: 64, height: 36, video: vec![Arc::new(t)], ..Default::default() };
        let (x, id) = one_frame(&Arc::new(p), &q, cid, Time::from_secs(0.5)).unwrap();
        let s = x.seq(id).unwrap();
        assert_eq!((s.width, s.video.len(), s.video[0].clips.len()), (64, 1, 1));
        let k = &s.video[0].clips[0];
        assert_eq!((k.start, k.key_origin), (Time::ZERO, Time::from_secs(0.5)));
    }
}
