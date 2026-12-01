//! What of keyframe rows is in view (6.14): a drawer that does not hold all its rows has a scrollbar (C-18) and follows what is chosen, as other lists
//! do; and whether the rows are open that `keyframe.rows` acts on.
use super::geom::Geom;
use super::keyrows::{GROUP, KeyRows, Row, TrackRows};
use super::prelude::*;
use super::Timeline;
use super::tracks::TrackViews;

/// Room that a row keeps to the edge it comes in at.
const PAD: f32 = 4.0;

/// What the state of the command was worked out for.
#[derive(Default)]
pub struct Checked {
    of: Option<(SequenceRef, u64, u64, bool, Option<Id>)>,
    on: bool,
}
/// Where the rows of a parameter stand in their drawer; those of a folded group are its heading.
fn place(r: &TrackRows, addr: &str) -> Option<(f32, f32)> {
    let row = r.rows.iter().find(|x| matches!(&x.2, Row::Param { segs, .. } if segs.iter().any(|s| *s.anim().addr == *addr)))?;
    Some(if row.1 > 0.0 { (row.0, row.0 + row.1) } else { ((row.0 - GROUP).max(0.0), row.0) })
}
impl KeyRows {
    /// What is chosen comes into view once, with the least movement. What was chosen in a drawer is in view: a press moves nothing.
    pub fn follow(&mut self, ui: &mut Ui, s: &Session, q: &Sequence, tv: &mut TrackViews) {
        let lead = s.sub.lead.clone().or_else(|| s.sub.iter().last().cloned()).filter(|o| matches!(o, Obj::Key(..) | Obj::Param(_)));
        let own = std::mem::take(&mut self.input.own) || self.input.busy();
        if lead != self.followed {
            let addr = match &lead {
                Some(Obj::Key(a, _) | Obj::Param(a)) if !own => Some(a.split('[').next().unwrap_or("").to_string()),
                _ => None,
            };
            self.followed = lead;
            for t in addr.iter().flat_map(|_| q.tracks()) {
                let (Some(a), Some(r)) = (&addr, self.tracks.get(&t.id)) else { continue };
                if r.h <= r.shown + 0.5 {
                    continue;
                }
                let Some((top, low)) = place(r, a) else { continue };
                let at = self.scroll.get(&t.id).copied().unwrap_or(0.0);
                let to = if top < at { top - PAD } else if low > at + r.shown { low - r.shown + PAD } else { continue };
                self.glide.insert(t.id, to.clamp(0.0, r.h - r.shown));
            }
        }
        if self.glide.is_empty() {
            return;
        }
        // as other lists glide; far away they jump to two views before it
        let k = if ui.reduced_motion() { 1.0 } else { 1.0 - 0.5f32.powf(ui.dt() / 0.035) };
        let (tracks, scroll) = (&self.tracks, &mut self.scroll);
        self.glide.retain(|id, to| {
            let Some(r) = tracks.get(id) else { return false };
            let at = scroll.entry(*id).or_default();
            let far = 2.0 * r.shown;
            if (*to - *at).abs() > far {
                *at = *to - far * (*to - *at).signum();
            }
            *at += (*to - *at) * k;
            let there = (*to - *at).abs() < 0.5;
            if there {
                *at = *to;
            }
            tv.row_scroll.insert(*id, *at);
            !there
        });
        ui.repaint();
    }
}
impl Timeline {
    /// Scrollbars of the drawers that do not hold all their rows. Where their half scrolls its bar stands for them too: one bar, not two beside each
    /// other.
    pub(super) fn drawer_bars(&mut self, ui: &mut Ui, g: &Geom) {
        for l in g.lanes.iter().filter(|l| l.drawer.h > 0.0) {
            let part = g.part(l.kind);
            let area = l.drawer.intersect(&part);
            let Some((h, shown)) = self.keyrows.rows(l.id).map(|r| (r.h, r.shown)) else { continue };
            if area.h < 16.0 || h <= shown + 0.5 {
                continue;
            }
            if g.scroll_room(l.kind != TrackKind::Audio) > 0.0 {
                continue;
            }
            let was = l.shift as f64;
            let mut pos = was;
            ui.push_scope(format!("keyrows.scroll.{}", l.label()));
            if ui.scroller("bar", area, true, h as f64, shown as f64, &mut pos) {
                self.keyrows.scroll_by(l.id, (pos - was) as f32);
            }
            ui.pop_scope();
        }
    }
    /// Rows of the drawers of a half that are not shown, and how far they are scrolled.
    pub(super) fn hidden_rows(&self, seq: &Sequence, video: bool) -> (f32, f32) {
        let tracks: Vec<&TrackRef> = if video { seq.video.iter().chain(&seq.subs).collect() } else { seq.audio.iter().collect() };
        tracks.iter().filter_map(|t| self.keyrows.hidden(t.id)).fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1))
    }
    /// A half is scrolled by its bar as by the wheel: first the rows of the drawers in view, then the half, then what came into view with it.
    pub(super) fn scroll_half(&mut self, s: &mut Session, g: &Geom, seq: &Sequence, video: bool, mut d: f32) {
        let part = if video { g.video } else { g.audio };
        let mut drawers: Vec<(f32, Id, bool)> = g.lanes.iter().filter(|l| (l.kind != TrackKind::Audio) == video && l.drawer.h > 0.0).map(|l| (l.drawer.y, l.id, l.drawer.intersect(&part).h > 1.0)).collect();
        // drawers that are far out of view have no lane
        let far = if video { seq.video.iter().chain(&seq.subs).collect::<Vec<_>>() } else { seq.audio.iter().collect() };
        for t in far {
            if !drawers.iter().any(|x| x.1 == t.id) {
                drawers.push((f32::MAX, t.id, false));
            }
        }
        drawers.sort_by(|a, b| a.0.total_cmp(&b.0));
        if d < 0.0 {
            drawers.reverse();
        }
        for pass in [true, false] {
            for (_, id, _) in drawers.iter().filter(|x| x.2 == pass) {
                let was = self.keyrows.hidden(*id).map_or(0.0, |x| x.1);
                self.keyrows.scroll_by(*id, d);
                d -= self.keyrows.hidden(*id).map_or(0.0, |x| x.1) - was;
            }
            if pass {
                let max = g.scroll_room(video);
                let pos = if video { max - s.tl.scroll_video } else { s.tl.scroll_audio };
                let to = (pos + d).clamp(0.0, max);
                d -= to - pos;
                if video {
                    s.tl.scroll_video = max - to;
                } else {
                    s.tl.scroll_audio = to;
                }
            }
        }
    }
    /// What `keyframe.rows` acts on: the selected tracks, else the clips with keyframes (and their track) among the selected ones, among what is
    /// linked to them, or the clip under the playhead. In one pass over the timeline, however many are selected.
    pub(super) fn rows_targets(&mut self, s: &Session, q: &Sequence) -> (Vec<Id>, Vec<(Id, Id)>) {
        let tracks = s.ids(Kind::Track);
        if !tracks.is_empty() {
            return (tracks, vec![]);
        }
        let mut ids = s.ids(Kind::Clip);
        if ids.is_empty() {
            ids = s.target_clip().map(|c| c.id).into_iter().collect();
        }
        if s.toggles.linked {
            ids = pn_model::edit::expand_linked(q, &ids);
        }
        let ids: HashSet<Id> = ids.into_iter().collect();
        let mut v = vec![];
        if !ids.is_empty() {
            for t in q.tracks() {
                for c in t.clips.iter().filter(|c| ids.contains(&c.id)) {
                    if self.keyrows.animated(c, t.kind) {
                        v.push((c.id, t.id));
                    }
                }
            }
        }
        (vec![], v)
    }
    /// The check mark of `keyframe.rows`: all that it acts on is open. Worked out when something of it changes.
    pub(super) fn rows_checked(&mut self, ui: &mut Ui, s: &Session) {
        let Some(q) = s.seq().cloned() else { return };
        // the clip under the playhead counts only where nothing is selected
        let under = if s.sel.iter().next().is_some_and(|o| matches!(o.kind(), Kind::Clip | Kind::Track)) { None } else { s.target_clip().map(|c| c.id) };
        let now = (q, s.sel.rev(), self.keyrows.rev(), s.toggles.linked, under);
        let same = self.checked.of.as_ref().is_some_and(|o| Arc::ptr_eq(&o.0, &now.0) && (o.1, o.2, o.3, o.4) == (now.1, now.2, now.3, now.4));
        if !same {
            let (tracks, clips) = self.rows_targets(s, &now.0);
            let k = &self.keyrows;
            self.checked.on = if tracks.is_empty() { !clips.is_empty() && clips.iter().all(|c| k.is_open(c.0, c.1)) } else { tracks.iter().all(|t| k.track_open(*t)) };
            self.checked.of = Some(now);
        }
        ui.cmds.set_on("keyframe.rows", self.checked.on);
    }
}
