//! What a drag will do, drawn before it happens (6.8, G-36): ghosts, covered parts, brackets, gained and missing media, the insert point.
use super::clip::{Cx, Vis, bodies, colors, pictures, strips, waves};
use super::drag::{Drag, What};
use super::film::Film;
use super::geom::{Geom, Lane, NEW_H, Parts, letter};
use super::gfx::Batch;
use super::prelude::*;
use super::wave::Waves;

/// Bracket of a head or tail: 3 pt wide with 5 pt legs.
pub fn bracket(ui: &mut Ui, r: Rect, e: Edge, c: Color) {
    let (x, leg) = if e == Edge::Head { (r.x, r.x) } else { (r.r() - 3.0, r.r() - 5.0) };
    ui.draw.rect(rect(x, r.y, 3.0, r.h), c);
    ui.draw.rect(rect(leg, r.y, 5.0, 3.0), c);
    ui.draw.rect(rect(leg, r.b() - 3.0, 5.0, 3.0), c);
}
fn lane(g: &Geom, k: TrackKind, index: i32) -> Option<&Lane> {
    g.lanes.iter().find(|l| l.kind == k && l.index as i32 == index)
}
/// Lane that does not exist yet: dashed, above the top track or below the last one.
pub fn new_lane(g: &Geom, seq: &Sequence, k: TrackKind, index: i32) -> Rect {
    let n = (index - seq.list(k).len() as i32).max(0) as f32;
    if k == TrackKind::Audio {
        rect(g.audio.x, g.bottom + n * (NEW_H + 1.0), g.audio.w, NEW_H)
    } else {
        rect(g.video.x, g.top - (n + 1.0) * (NEW_H + 1.0), g.video.w, NEW_H)
    }
}
pub fn paint_new_lane(ui: &mut Ui, g: &Geom, r: Rect, k: TrackKind) {
    let t = ui.theme;
    let r = r.intersect(&g.part(k));
    if r.is_empty() {
        return;
    }
    ui.draw.rect(r, t.bg_lane);
    ui.draw.dashed_rect(r, 1.0, t.line_strong, 4.0, 3.0, 0.0);
}
pub fn ghost_lane(ui: &mut Ui, g: &Geom, r: Rect, k: TrackKind, index: i32) {
    paint_new_lane(ui, g, r, k);
    let t = ui.theme;
    let hr = rect(g.video_head.x, r.y, g.video_head.w, r.h);
    ui.draw.text_in(rect(hr.x + 6.0, hr.y, hr.w - 12.0, hr.h), &format!("{}{}", letter(k), index + 1), T11.weight(600), t.text_3, Align::Left);
}
/// Everything of a move: the old places, what would be covered, the new places.
pub fn moving(ui: &mut Ui, cx: &Cx, d: &Drag, film: &mut Film, w: &mut Waves, b: &mut Batch) {
    let What::Move { moved, kind, .. } = &d.what else { return };
    let t = ui.theme;
    let g = cx.g;
    let hair = ui.draw.hair();
    let bad = d.err.is_some();
    // where they were
    if !d.copy {
        for m in moved {
            if let Some(l) = lane(g, m.kind, m.index as i32) {
                let r = g.span(l.r, m.c.start, m.c.end());
                ui.draw.push_clip(g.part(l.kind));
                ui.draw.dashed_rect(r, hair, t.text_3, 4.0, 3.0, 0.0);
                ui.draw.pop_clip();
            }
        }
    }
    // what they cover
    if !d.insert && !bad {
        for (track, a, e) in d.covered(moved) {
            if let Some(l) = g.lane_of(track) {
                let r = g.span(l.r, a, e);
                ui.draw.push_clip(g.part(l.kind));
                ui.draw.rect(r, Color::black(0.75));
                ui.draw.pop_clip();
            }
        }
    }
    if d.new_track {
        let n = cx.seq.list(*kind).len() as i32;
        let top = d.ghosts().iter().filter(|x| x.0.kind == *kind).map(|x| x.1).max().unwrap_or(n);
        for i in n..=top {
            ghost_lane(ui, g, new_lane(g, cx.seq, *kind, i), *kind, i);
        }
    }
    let list = d.ghosts();
    for (m, index, start) in &list {
        let (r, li) = match lane(g, m.kind, *index) {
            Some(l) => (l.r, g.lanes.iter().position(|x| x.id == l.id)),
            None if *index >= cx.seq.list(m.kind).len() as i32 => (new_lane(g, cx.seq, m.kind, *index), None),
            None => continue,
        };
        let r = g.span(r, *start, *start + m.c.dur);
        ghost(ui, cx, &m.c, m.kind, r, li, bad, film, w, b);
    }
    // the insert point
    if d.insert && !bad {
        // (between two clips of a storyline: where it lies now)
        let now = moved.iter().filter(|m| d.between && m.explicit).filter_map(|m| cx.seq.clip(m.c.id)).map(|c| c.start).min();
        if let Some(start) = now.or_else(|| list.iter().map(|x| x.2).min()) {
            insert_mark(ui, g, start);
        }
    }
}
/// One dragged clip at 45 % with its name at full strength.
pub fn ghost(ui: &mut Ui, cx: &Cx, c: &ClipRef, kind: TrackKind, r: Rect, lane: Option<usize>, bad: bool, film: &mut Film, w: &mut Waves, b: &mut Batch) {
    let t = ui.theme;
    let part = cx.g.part(kind);
    if !r.overlaps(&part) {
        return;
    }
    ui.draw.push_clip(part);
    ui.draw.shadow(r, R2, &E3, true);
    let parts = Parts::of(r, false);
    let k = colors(c, kind);
    let look = ClipColors { ink: k.ink.fade(0.45), ..k };
    ui.draw.push_alpha(0.45);
    let v = [Vis { lane: lane.unwrap_or(0), c: c.clone(), r, parts, look, selected: false, health: None }];
    match lane {
        Some(_) => {
            bodies(ui, cx, &v, &[], b);
            pictures(ui, cx, &v, film);
            waves(ui, cx, &v, w, b);
            ui.draw.pop_alpha();
            // the name stands on an opaque strip: no other name shows through
            ui.draw.push_alpha(1.0);
            if parts.strip.h > 0.0 {
                ui.draw.rrect(parts.strip, Radii::top(R2), look.head);
            }
        }
        None => {
            ui.draw.rrect(r, R2, look.body);
            ui.draw.rrect(parts.strip, Radii::top(R2), look.head);
        }
    }
    ui.draw.pop_alpha();
    b.flush(&mut ui.draw, part, w.buffer());
    let f = T10.weight(500);
    let line = if parts.strip.h > 0.0 { parts.strip } else { r };
    let x = r.x.max(part.x) + 6.0;
    let base = ui.draw.baseline(line.cy(), f);
    super::text::name(ui, x, base, crate::objects::clip_name(c), f, t.text_1, r.r().min(part.r()) - x - 4.0);
    ui.draw.stroke(r, R2, 1.0, if bad { t.err } else { t.sel_edge });
    ui.draw.pop_clip();
    let _ = strips;
}
/// Where clips will be pushed apart: 3 pt line with a triangle.
pub fn insert_mark(ui: &mut Ui, g: &Geom, at: Time) {
    let t = ui.theme;
    let x = g.ax.x(at);
    if x < g.video.x - 4.0 || x > g.video.r() + 4.0 {
        return;
    }
    let (y0, y1) = (g.video.y, g.audio.b());
    ui.overlay(|ui| {
        ui.draw.push_clip(g.tracks());
        ui.draw.rect(rect(x - 1.5, y0, 3.0, y1 - y0), t.accent);
        ui.draw.triangle(vec2(x - 4.0, y0), vec2(x + 4.0, y0), vec2(x, y0 + 8.0), t.accent);
        ui.draw.pop_clip();
    });
}
/// Brackets, gained and missing parts of trims and their relatives.
pub fn trimming(ui: &mut Ui, cx: &Cx, d: &Drag, vis: &[Vis], b: &mut Batch) {
    let t = ui.theme;
    let g = cx.g;
    let find = |id: Id| vis.iter().find(|v| v.c.id == id);
    let white = Color::white(0.10);
    let px = |n: i64| (n as f64 * g.ax.ppf) as f32;
    match &d.what {
        What::Trim { clip, edge, ripple } => {
            let Some(v) = find(*clip) else { return };
            let part = g.part(g.lanes[v.lane].kind);
            ui.draw.push_clip(part);
            let gained = px(d.applied);
            if d.applied > 0 {
                let r = if *edge == Edge::Tail { rect(v.r.r() - gained, v.r.y, gained, v.r.h) } else { rect(v.r.x, v.r.y, gained, v.r.h) };
                b.hatch(&ui.draw, r.intersect(&part), r.x, white, 6.0, 1.0);
            }
            // what media cannot give
            let want = if *edge == Edge::Tail { d.asked } else { -d.asked };
            if d.err.is_none() && want > d.applied {
                let m = px(want - d.applied);
                let r = if *edge == Edge::Tail { rect(v.r.r(), v.r.y, m, v.r.h) } else { rect(v.r.x - m, v.r.y, m, v.r.h) };
                b.hatch(&ui.draw, r.intersect(&part), r.x, t.warn.alpha(0.8), 4.0, 1.0);
            }
            bracket(ui, v.r, *edge, t.accent);
            ui.draw.pop_clip();
            if *ripple {
                followers(ui, cx, d, vis);
            }
        }
        What::Roll { left, right } => {
            for (id, e) in [(*left, Edge::Tail), (*right, Edge::Head)] {
                if let Some(v) = find(id) {
                    ui.draw.push_clip(g.part(g.lanes[v.lane].kind));
                    bracket(ui, v.r, e, t.accent);
                    ui.draw.pop_clip();
                }
            }
        }
        What::Slip { clip } => {
            let Some(v) = find(*clip) else { return };
            let (h, tail) = (pn_model::edit::handle_head(cx.p, &v.c), pn_model::edit::handle_tail(cx.p, &v.c));
            if h == Time::MAX || tail == Time::MAX {
                return;
            }
            let w = |x: Time| (g.ax.frames(x) * g.ax.ppf) as f32;
            let r = rect(v.r.x - w(h), v.r.y, v.r.w + w(h) + w(tail), v.r.h);
            let hair = ui.draw.hair();
            ui.draw.push_clip(g.part(g.lanes[v.lane].kind));
            ui.draw.dashed_rect(r, hair, t.sel_edge, 4.0, 3.0, 0.0);
            ui.draw.pop_clip();
        }
        What::Slide { clip } => {
            let Some(i) = vis.iter().position(|v| v.c.id == *clip) else { return };
            let v = &vis[i];
            ui.draw.push_clip(g.part(g.lanes[v.lane].kind));
            if let Some(p) = i.checked_sub(1).map(|k| &vis[k]).filter(|p| p.lane == v.lane && p.c.end() == v.c.start) {
                bracket(ui, p.r, Edge::Tail, t.accent);
            }
            if let Some(n) = vis.get(i + 1).filter(|n| n.lane == v.lane && n.c.start == v.c.end()) {
                bracket(ui, n.r, Edge::Head, t.accent);
            }
            ui.draw.stroke(v.r, R2, 1.5, t.accent);
            ui.draw.pop_clip();
        }
        _ => {}
    }
}
/// Clips that move along: a chevron on each.
fn followers(ui: &mut Ui, cx: &Cx, d: &Drag, vis: &[Vis]) {
    let t = ui.theme;
    let right = d.applied > 0;
    for v in vis {
        let Some(old) = d.base.clip(v.c.id) else { continue };
        if old.start == v.c.start || d.clips().contains(&v.c.id) || v.r.w < 14.0 {
            continue;
        }
        let part = cx.g.part(cx.g.lanes[v.lane].kind);
        let x = v.r.x.max(part.x) + 3.0;
        let y = v.parts.body.cy();
        let (a, c, e) = if right { (x, x + 3.0, x) } else { (x + 3.0, x, x + 3.0) };
        ui.draw.polyline(&[vec2(a, y - 3.0), vec2(c, y), vec2(e, y + 3.0)], 1.5, t.accent, false);
    }
}
/// A clip shows what can be done with its edges and body (G-54): the one under the pointer, and the one that is selected alone. Seven clips that
/// are held together would hide their names behind it.
pub fn invites(cx: &Cx, v: &Vis) -> bool {
    cx.hover == Some(v.c.id) || v.selected && cx.s.sel.len() == 1
}
/// Grips, ears and brackets that invite.
pub fn handles(ui: &mut Ui, cx: &Cx, vis: &[Vis], quiet: bool) {
    if !ui.draw.enabled {
        return;
    }
    let t = ui.theme;
    for v in vis {
        let l = &cx.g.lanes[v.lane];
        // the subject
        for e in [Edge::Head, Edge::Tail] {
            if cx.s.sel.contains(&Obj::Cut(v.c.id, e)) {
                bracket(ui, v.r, e, t.sel_edge);
            }
        }
        if quiet || l.track.locked || !invites(cx, v) {
            continue;
        }
        for (r, icon) in super::hit::grips(cx, l, &v.c, v.r, v.parts.body).into_iter().zip(["slide", "slip"]) {
            let Some(r) = r else { continue };
            let over = r.contains(ui.input.mouse) && cx.hover == Some(v.c.id);
            ui.draw.rrect(r.inset2(2.0, 1.0), R2, Color::black(if over { 0.75 } else { 0.45 }));
            ui.draw.icon(r, icon, 10.0, if over { t.text_1 } else { t.text_2 });
        }
        if v.r.w < 24.0 && v.selected {
            let part = cx.g.part(l.kind);
            ui.draw.push_clip(part);
            for (x, e) in [(v.r.x - 7.0, Edge::Head), (v.r.r() + 2.0, Edge::Tail)] {
                bracket(ui, rect(x, v.r.y + 2.0, 5.0, v.r.h - 4.0), e, t.text_2);
            }
            ui.draw.pop_clip();
        }
    }
}
