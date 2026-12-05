//! Snapping (6.7) and the targets of stepped drags (GT-7).
use super::geom::Geom;
use super::prelude::*;

/// What the moved thing lies on.
#[derive(Clone, Debug, PartialEq)]
pub struct Snap {
    /// Where the line is drawn.
    pub t: Time,
    /// Correction of the proposed change.
    pub by: Time,
    /// Index of the offered edge that matched.
    pub offer: usize,
    pub name: String,
}
/// One edge that may land somewhere: its time as proposed.
#[derive(Copy, Clone, Debug)]
pub struct Offer {
    pub t: Time,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    Playhead,
    Marks,
    Marker,
    Edge,
    Home,
    Transition,
    /// Markers of clips: the beats of a song, what somebody marked in a shot.
    Beat,
    Key,
    Start,
}
/// How far apart markers of a clip stand that can be landed on, in points: nearer ones are no grid any more, they are everywhere.
pub const APART: f64 = 2.0 * grammar::SNAP_IN as f64;
pub struct Field<'a> {
    pub s: &'a Session,
    pub seq: &'a Sequence,
    pub g: &'a Geom,
    /// Clips that move: their edges are no targets.
    pub moving: &'a dyn Fn(Id) -> bool,
    /// Where the offers were before the drag (always a target).
    pub home: &'a [Time],
    /// The playhead is no target for itself.
    pub playhead: bool,
    /// Keyframes of rows, in the order of time.
    pub keys: &'a [(Time, String)],
}
impl Field<'_> {
    /// Calls `f(rank, time, name)` for every target in [a, b].
    fn each(&self, a: Time, b: Time, f: &mut dyn FnMut(Rank, Time, &dyn Fn() -> String)) {
        let mut put = |r: Rank, t: Time, n: &dyn Fn() -> String| {
            if t >= a && t <= b {
                f(r, t, n)
            }
        };
        if self.playhead {
            put(Rank::Playhead, self.s.f.t, &|| tr("tl.playhead").text.into());
        }
        for (t, k) in [(self.seq.mark_in, "tl.in"), (self.seq.mark_out, "tl.out")] {
            if let Some(t) = t {
                put(Rank::Marks, t, &|| tr(k).text.into());
            }
        }
        for m in self.seq.markers.iter().filter(|m| !m.off) {
            put(Rank::Marker, m.t, &|| marker_name(self.seq, m));
            if m.dur.0 > 0 {
                put(Rank::Marker, m.t + m.dur, &|| marker_name(self.seq, m));
            }
        }
        for (i, h) in self.home.iter().enumerate() {
            put(Rank::Home, *h, &|| tr(if i % 2 == 0 { "tl.own_start" } else { "tl.own_end" }).text.into());
        }
        for l in &self.g.lanes {
            // the state before the drag: what the drag itself cut or moved is no target
            let track = self.seq.track(l.id).unwrap_or(&l.track);
            let i0 = track.lower_bound(a).saturating_sub(1);
            for c in &track.clips[i0..] {
                if c.start > b {
                    break;
                }
                if (self.moving)(c.id) {
                    continue;
                }
                put(Rank::Edge, c.start, &|| format!("{} {}", crate::objects::clip_name(c), tr("tl.edge_head")));
                put(Rank::Edge, c.end(), &|| format!("{} {}", crate::objects::clip_name(c), tr("tl.edge_tail")));
                self.marks_of(c, a, b, &mut |r, t, name| put(r, t, name));
                if let Some(h) = &c.head {
                    let before = h.dur.mul_f64(h.align as f64);
                    put(Rank::Transition, c.start - before, &|| tr("tl.transition_edge").text.into());
                    put(Rank::Transition, c.start - before + h.dur, &|| tr("tl.transition_edge").text.into());
                }
                if let Some(h) = &c.tail {
                    put(Rank::Transition, c.end() - h.dur, &|| tr("tl.transition_edge").text.into());
                }
            }
        }
        let i = self.keys.partition_point(|k| k.0 < a);
        for (t, name) in self.keys[i..].iter().take_while(|k| k.0 <= b) {
            put(Rank::Key, *t, &|| if name.is_empty() { Kind::Key.name().into() } else { name.clone() });
        }
        put(Rank::Start, Time::ZERO, &|| tr("tl.start").text.into());
    }
    /// The markers of a clip in [a, b], as those of the timeline; among beats a bar counts, and a beat only where it is far enough from the next one.
    fn marks_of(&self, c: &Clip, a: Time, b: Time, f: &mut dyn FnMut(Rank, Time, &dyn Fn() -> String)) {
        if c.markers.is_empty() || !c.enabled {
            return;
        }
        let apart = Time((APART * self.g.ax.fd / self.g.ax.ppf) as i64);
        let at = |m: &Marker| pn_model::edit::at(c, m);
        let there = |m: &&Marker| !m.off && at(m) >= c.start && at(m) < c.end();
        let near: Vec<(usize, &Marker)> = c.markers.iter().enumerate().filter(|(_, m)| at(m) >= a - apart && at(m) <= b + apart && there(m)).collect();
        for (i, m) in &near {
            let beat = m.note == "beat";
            let crowded = beat && near.iter().any(|(k, n)| k != i && n.note == "beat" && (n.t - m.t).abs() < apart && (!n.name.is_empty() || m.name.is_empty()));
            if !crowded && at(m) >= a && at(m) <= b {
                f(if beat { Rank::Beat } else { Rank::Marker }, at(m), &|| {
                    let what = if beat { tr("tl.beat").text } else { Kind::Marker.name() };
                    let own = if m.name.is_empty() || beat { format!("{what} {:02}", i + 1) } else { m.name.clone() };
                    format!("{} {own}", crate::objects::clip_name(c))
                })
            }
        }
    }
    /// The target the offers snap to: within 8 pt, or within 12 pt when it is the one they already lie on.
    pub fn snap(&self, offers: &[Offer], held: Option<&Snap>) -> Option<Snap> {
        let per = self.g.ax.fd / self.g.ax.ppf;
        let (inn, out) = ((grammar::SNAP_IN as f64 * per) as i64, (grammar::SNAP_OUT as f64 * per) as i64);
        let mut best: Option<(Rank, i64, Snap)> = None;
        for (i, o) in offers.iter().enumerate() {
            self.each(o.t - Time(out), o.t + Time(out), &mut |r, t, name| {
                let d = (t - o.t).abs().0;
                let keep = held.is_some_and(|h| h.t == t && h.offer == i);
                if d > if keep { out } else { inn } {
                    return;
                }
                // the one it lies on stays until it is released
                let r = if keep { Rank::Playhead } else { r };
                if best.as_ref().is_none_or(|b| (r, d) < (b.0, b.1)) {
                    best = Some((r, d, Snap { t, by: t - o.t, offer: i, name: name() }));
                }
            });
        }
        best.map(|b| b.2)
    }
    /// ⌘: the nearest target of any kind in view; whole seconds when there is none.
    pub fn land(&self, offers: &[Offer]) -> Option<Snap> {
        let (a, b) = self.g.ax.visible();
        let mut best: Option<(i64, Snap)> = None;
        for (i, o) in offers.iter().enumerate() {
            self.each(a, b, &mut |r, t, name| {
                let d = (t - o.t).abs().0;
                if r != Rank::Transition && best.as_ref().is_none_or(|b| d < b.0) {
                    best = Some((d, Snap { t, by: t - o.t, offer: i, name: name() }));
                }
            });
        }
        best.map(|b| b.1).or_else(|| {
            let o = offers.first()?;
            let fps = self.seq.rate.nominal();
            let f = self.seq.rate.to_frame_round(o.t);
            let t = self.seq.rate.from_frame((f as f64 / fps as f64).round() as i64 * fps);
            Some(Snap { t, by: t - o.t, offer: 0, name: String::new() })
        })
    }
}
pub fn marker_name(seq: &Sequence, m: &Marker) -> String {
    if !m.title().is_empty() {
        return m.title().into();
    }
    let i = seq.markers.iter().position(|x| x.id == m.id).unwrap_or(0);
    format!("{} {:02}", Kind::Marker.name(), i + 1)
}
/// Line through ruler and tracks, disc at the matched edge, plate with the target's name above.
pub fn paint(ui: &mut Ui, g: &Geom, s: &Snap, track: Option<Id>) {
    let t = ui.theme;
    let x = g.ax.x(s.t);
    if x < g.video.x || x > g.video.r() {
        return;
    }
    let hair = ui.draw.hair();
    let y = track.and_then(|id| g.lane_of(id)).map(|l| l.r.cy());
    ui.overlay(|ui| {
        ui.draw.rect(rect(x, g.ruler.y, hair, g.audio.b() - g.ruler.y), t.sel_edge);
        if let Some(y) = y {
            ui.draw.circle(vec2(x, y), 2.5, t.sel_edge);
        }
        if !s.name.is_empty() {
            let w = (ui.draw.text.width(&s.name, T10) + 12.0).ceil();
            let r = rect((x - w * 0.5).clamp(g.ruler.x, (g.ruler.r() - w).max(g.ruler.x)).round(), g.ruler.y - 18.0, w, 16.0);
            ui.draw.rrect(r, R2, t.plate_drag);
            ui.draw.text_in(r, &s.name, T10, t.text_1, Align::Center);
            ui.node(pn_ui::prelude::Id::NONE, "snap.name", r, Role::Text, &s.name, |_| {});
        }
    });
}
