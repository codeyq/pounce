//! How keyframe rows look (6.14): the extents of the clips, their values, the keyframes; the names, values and steps in the header column.
use super::clip::Cx;
use super::drag::Drag;
use super::geom::{Geom, Lane};
use super::keyrows::{Coarse, CoarseCell, comps_of, GROUP, KeyRows, Kindred, MERGE, Row, Seg, THIN, TrackRows, segs_in, visit};
use super::keyrows_input::{row_rect, value_y};
use super::keyrows_value::{ALL, marks, one_line, range};
use super::prelude::*;
use crate::params::look;
use pn_ui::prelude::key_mark;
use serde_json::json;

/// Below this width of a clip there are only bars.
const NARROW: f32 = 24.0;
/// Clips in view beyond which their rows are not told apart.
const MANY: usize = 400;
/// Curves of components: 3:1 on the grounds they stand on.
const CURVE: f32 = 0.9;
/// What a keyframe count needs to the edge of its clip, with nothing in it.
const COUNT_ROOM: f32 = 24.0;
/// Keyframes that were trimmed away: seen, and clearly not set.
pub const OUTSIDE: f32 = 0.55;

fn interp(i: Interp) -> KeyInterp {
    match i {
        Interp::Linear => KeyInterp::Linear,
        Interp::Hold => KeyInterp::Hold,
        Interp::Bezier => KeyInterp::Bezier,
        Interp::Spline => KeyInterp::Free,
        Interp::Path | Interp::Bounce | Interp::Elastic | Interp::Spring => KeyInterp::Path,
    }
}
/// Clips that a drag shifts without the model: their rows go along.
fn shift_of(cx: &Cx, d: Option<&Drag>) -> (HashSet<Id>, f32) {
    match d {
        Some(d) if d.is_move() && !d.copy && !d.insert => (d.clips().into_iter().collect(), (d.df as f64 * cx.g.ax.ppf) as f32),
        _ => (HashSet::new(), 0.0),
    }
}
/// The drawers of one part of the panel.
pub fn paint(ui: &mut Ui, cx: &Cx, keys: &KeyRows, part: Rect, audio: bool, drag: Option<&Drag>, marks: Option<(Time, Time)>) {
    if !ui.draw.enabled {
        return;
    }
    let g = cx.g;
    if !g.lanes.iter().any(|l| l.drawer.h > 0.0 && (l.kind == TrackKind::Audio) == audio) {
        return;
    }
    let (moving, dx) = shift_of(cx, drag);
    // parameters with selected keyframes
    let mut lit: HashSet<&str> = HashSet::new();
    let mut was: &str = "";
    for o in cx.s.sub.iter() {
        if let Obj::Key(a, _) = o {
            // those of one parameter follow each other
            if **a != *was {
                was = a;
                lit.insert(a);
            }
        }
    }
    for l in g.lanes.iter().filter(|l| l.drawer.h > 0.0 && (l.kind == TrackKind::Audio) == audio) {
        let area = l.drawer.intersect(&part);
        if area.h < 1.0 {
            continue;
        }
        let Some(tr) = keys.rows(l.id) else { continue };
        let t = ui.theme;
        // darker than the lanes: what is no clip is darkest; down to the divider, so that no lane shows between them
        let ground = if flush(l, part) { rect(area.x, area.y, area.w, part.b() - area.y) } else { area };
        ui.draw.rect(ground, t.bg_app);
        ui.draw.push_clip(area);
        let rows = tr.between(area.y - l.drawer.y + l.shift, area.b() - l.drawer.y + l.shift);
        for row in rows {
            if let Row::Param { segs, id, coarse, .. } = &row.2 {
                let r = row_rect(l, row);
                if r.h >= 1.0 {
                    blanks(ui, cx, l, r, segs, keys.info(*id), keys, &moving);
                    extents(ui, cx, l, r, (segs, coarse), keys.info(*id), &moving, dx);
                }
            }
        }
        // outside of in and out
        if let Some((a, b)) = marks {
            let (xa, xb) = (g.ax.x(a), g.ax.x(b));
            if xa > area.x {
                ui.draw.rect(rect(area.x, area.y, xa - area.x, area.h), t.shade(0.25));
            }
            if xb < area.r() {
                ui.draw.rect(rect(xb, area.y, area.r() - xb, area.h), t.shade(0.25));
            }
        }
        for row in rows {
            let r = row_rect(l, row);
            match &row.2 {
                Row::Param { id, segs, coarse, .. } if r.h >= 1.0 => param(ui, cx, l, r, (segs, coarse), keys.info(*id), &lit, &moving, dx),
                Row::Param { .. } => {}
                Row::Group { ids, coarse, .. } => heading(ui, cx, r, (tr, ids, coarse), &lit, &moving, dx),
            }
            row_line(ui, l, r, flush(l, part));
        }
        edges(ui, l, area, flush(l, part));
        ui.draw.pop_clip();
    }
}
/// The end of a drawer stands at the end of its half: the line there (divider, overview) is the one between them.
fn flush(l: &Lane, part: Rect) -> bool {
    l.drawer.b() >= part.b() - 2.0 && l.drawer.b() <= part.b() + 0.5
}
/// The line below a row.
fn row_line(ui: &mut Ui, l: &Lane, r: Rect, flush: bool) {
    if flush && r.b() >= l.drawer.b() - 0.5 {
        return;
    }
    let hair = ui.draw.hair();
    let c = ui.theme.line_soft;
    ui.draw.rect(rect(r.x, ui.draw.snap(r.b()) - hair, r.w, hair), c);
}
/// The firm line above and below a drawer, where its edge is in view and no other line stands.
fn edges(ui: &mut Ui, l: &Lane, area: Rect, flush: bool) {
    let hair = ui.draw.hair();
    let t = ui.theme;
    if l.drawer.y >= area.y - 0.5 {
        ui.draw.rect(rect(area.x, ui.draw.snap(area.y), area.w, hair), t.line_firm);
    }
    if l.drawer.b() <= area.b() + 0.5 && !flush {
        ui.draw.rect(rect(area.x, ui.draw.snap(area.b()) - hair, area.w, hair), t.line_firm);
    }
}
/// Open clips without keyframes of this parameter: their extent, and a thin line for the value that holds all through.
#[allow(clippy::too_many_arguments)]
fn blanks(ui: &mut Ui, cx: &Cx, l: &Lane, r: Rect, segs: &[Seg], k: &Kindred, keys: &KeyRows, moving: &HashSet<Id>) {
    // parameters that every clip of the track has; an effect that a clip does not have has no value
    if !matches!(k.src, super::keyrows::Src::Main | super::keyrows::Src::Audio) {
        return;
    }
    let (t0, t1) = cx.g.ax.visible();
    let t = ui.theme;
    let clips = &l.track.clips;
    let (i, j) = (clips.partition_point(|c| c.end() <= t0), clips.partition_point(|c| c.start < t1));
    let seen = &clips[i..j.max(i)];
    // too many to tell apart: they are told by their strips
    if seen.len() > MANY {
        return;
    }
    let mut own = segs_in(segs, t0, t1).iter().peekable();
    let hair = ui.draw.hair();
    for c in seen {
        while own.peek().is_some_and(|s| s.clip.start < c.start) {
            own.next();
        }
        if own.peek().is_some_and(|s| s.clip.id == c.id) || moving.contains(&c.id) || !keys.is_open(c.id, l.id) {
            continue;
        }
        let x = span(cx.g, r, c, 0.0);
        if x.w < THIN {
            continue;
        }
        ui.draw.rect(rect(x.x, r.y, x.w, r.h - hair), t.bg_lane);
        if x.w >= NARROW {
            let y = ui.draw.snap(value_y(r, (0.0, 0.0), 0.0) - 0.5);
            let seen = x.intersect(&cx.g.part(l.kind));
            ui.draw.rect(rect(seen.x, y, seen.w, hair), t.text_4.alpha(0.55));
        }
    }
}
fn span(g: &Geom, r: Rect, c: &Clip, dx: f32) -> Rect {
    let x = g.span(r, c.start, c.end());
    rect(x.x + dx, r.y, x.w, r.h)
}
#[allow(clippy::too_many_arguments)]
fn extents(ui: &mut Ui, cx: &Cx, l: &Lane, r: Rect, (segs, coarse): (&[Seg], &CoarseCell), k: &Kindred, moving: &HashSet<Id>, dx: f32) {
    let ax = &cx.g.ax;
    // thin clips that a drag carries are painted one by one
    let co = moving.is_empty().then(|| coarse.of(segs, ax.ppf, ax.fd));
    let (t0, t1) = cx.g.ax.visible();
    let t = ui.theme;
    let d = k.def();
    let many = segs_in(segs, t0, t1).len() > 400;
    let hair = ui.draw.hair();
    let plain = |c: &Clip| super::clip::colors(c, l.kind).body.alpha(0.45).over(t.bg_lane);
    // clips of a few pixels are one stretch
    if let Some(co) = &co {
        for (a, b, i) in Coarse::between(&co.runs, t0, t1, |x| (x.0, x.1)) {
            let x = cx.g.span(r, *a, *b);
            ui.draw.rect(rect(x.x, r.y, x.w, r.h - hair), plain(&segs[*i].clip));
        }
    }
    let mut run: Option<(f32, f32, Color)> = None;
    let mut one = |ui: &mut Ui, s: &Seg| {
        visit();
        let own = if !moving.is_empty() && moving.contains(&s.clip.id) { dx } else { 0.0 };
        let x = span(cx.g, r, &s.clip, own);
        if x.w < THIN {
            match &mut run {
                Some(n) if x.x - n.1 <= hair + 0.6 => n.1 = x.r(),
                _ => {
                    let c = plain(&s.clip);
                    if let Some(n) = run.replace((x.x, x.r(), c)) {
                        ui.draw.rect(rect(n.0, r.y, n.1 - n.0, r.h - hair), n.2);
                    }
                }
            }
            return;
        }
        let body = super::clip::look(cx, l, &s.clip).body;
        ui.draw.rect(rect(x.x, x.y, x.w, x.h - ui.draw.hair()), body.alpha(0.45).over(t.bg_lane));
        if x.w < NARROW || many {
            return;
        }
        // the value
        let seen = x.intersect(&cx.g.part(l.kind));
        let range = range(cx.keys, s, d, r);
        let comps = comps_of(d);
        // components that go together are one line
        let one = one_line(s, d);
        for c in 0..if one { 1 } else { comps } {
            let col = if one { t.text_3 } else { [t.ch_r, t.ch_g, t.ch_b, t.text_3][c].alpha(CURVE) };
            curve(ui, cx, r, seen, s, d, c, range, own, col);
        }
    };
    match &co {
        Some(co) => co.wide(segs, t0, t1).for_each(|s| one(ui, s)),
        None => segs_in(segs, t0, t1).iter().for_each(|s| one(ui, s)),
    }
    if let Some(n) = run {
        ui.draw.rect(rect(n.0, r.y, n.1 - n.0, r.h - hair), n.2);
    }
}
#[allow(clippy::too_many_arguments)]
fn curve(ui: &mut Ui, cx: &Cx, r: Rect, seen: Rect, s: &Seg, d: &ParamDef, c: usize, range: (f32, f32), dx: f32, col: Color) {
    let ax = &cx.g.ax;
    let keys = &s.anim().keys;
    let x = |t: Time| ax.xf(ax.frames(s.zero() + t)) + dx;
    let time = |x: f32| Time((ax.frame_at(x - dx) * ax.fd) as i64);
    // whole device pixels: the line is as many high as a point has, and its flat parts lie on them
    let w = line_of(ui.draw.scale);
    let grid = |y: f32| on_grid(y, w, ui.draw.scale);
    let y = |v: f32| grid(value_y(r, range, v));
    if keys.len() < 2 || range.1 - range.0 <= f32::EPSILON * range.1.abs().max(1.0) {
        let y = y(keys.first().map_or(0.0, |k| k.v[c]));
        ui.draw.rect(rect(seen.x, y - w * 0.5, seen.w, w), col);
        return;
    }
    let mut pts: Vec<Vec2> = vec![];
    // between two keyframes the steps of the grid are let go of evenly: no stairs in a bend
    let at = |px: f32| {
        let t = time(px) - s.zero();
        let v = s.value(d, time(px))[c];
        let raw = value_y(r, range, v);
        let i = keys.partition_point(|k| k.t <= t);
        let off = |k: &Keyframe| y(k.v[c]) - value_y(r, range, k.v[c]);
        match (i.checked_sub(1).and_then(|i| keys.get(i)), keys.get(i)) {
            (Some(a), Some(b)) if b.t > a.t && a.interp != Interp::Hold => {
                let u = (t - a.t).0 as f32 / (b.t - a.t).0 as f32;
                vec2(px, raw + off(a) * (1.0 - u) + off(b) * u)
            }
            (Some(a), _) => vec2(px, raw + off(a)),
            (None, Some(b)) => vec2(px, raw + off(b)),
            _ => vec2(px, grid(raw)),
        }
    };
    pts.push(at(seen.x));
    for (i, k) in keys.iter().enumerate() {
        let kx = x(k.t);
        if kx > seen.x && kx < seen.r() {
            // (one of axes of its own may be held)
            if i > 0 && (keys[i - 1].interp == Interp::Hold || keys[i - 1].gathered || d.ty.discrete()) {
                pts.push(vec2(kx, y(s.value(d, s.zero() + k.t - Time(1))[c])));
            }
            pts.push(vec2(kx, y(s.value(d, s.zero() + k.t)[c])));
        }
        // a curve where it is one, as fine as it is seen
        if let (true, Some(n)) = (k.gathered || !matches!(k.interp, Interp::Linear | Interp::Hold), keys.get(i + 1)) {
            let (a, b) = (kx.max(seen.x), x(n.t).min(seen.r()));
            if b > a && !d.ty.discrete() {
                let n = ((b - a) / 4.0).ceil().clamp(2.0, 48.0) as usize;
                pts.extend((1..n).map(|j| at(a + (b - a) * j as f32 / n as f32)));
            }
        }
    }
    pts.push(at(seen.r()));
    // what goes on outside of them
    let around = s.anim().around;
    for (on, a, b) in [(around.before, seen.x, x(keys[0].t)), (around.after, x(keys[keys.len() - 1].t), seen.r())] {
        if on != Again::Stay && b > a {
            let n = ((b - a) / 2.0).ceil().clamp(2.0, 1000.0) as usize;
            pts.extend((1..n).map(|j| at(a + (b - a) * j as f32 / n as f32)));
        }
    }
    pts.sort_by(|a, b| a.x.total_cmp(&b.x));
    // its ends stay in its clip
    ui.draw.push_clip(rect(seen.x, r.y, seen.w, r.h));
    ui.draw.polyline(&pts, w, col, false);
    ui.draw.pop_clip();
}
/// Height of a line of about a point in whole device pixels.
fn line_of(scale: f32) -> f32 {
    scale.round().max(1.0) / scale
}
/// Where the middle of a line has to be so that it covers whole device pixels.
fn on_grid(y: f32, w: f32, scale: f32) -> f32 {
    let n = (w * scale).round();
    let half = if n as i32 % 2 == 1 { 0.5 } else { 0.0 };
    ((y * scale - half).round() + half) / scale
}
/// Keyframes that are closer than they are big.
fn bar(ui: &mut Ui, cy: f32, run: (f32, f32), c: Color) {
    let (a, b) = (ui.draw.snap(run.0 - 1.0), ui.draw.snap(run.1 + 1.0));
    let y = ui.draw.snap(cy - 1.5);
    ui.draw.rect(rect(a, y, b - a, 3.0), c);
}
#[allow(clippy::too_many_arguments)]
fn param(ui: &mut Ui, cx: &Cx, l: &Lane, r: Rect, (segs, coarse): (&[Seg], &CoarseCell), k: &Kindred, lit: &HashSet<&str>, moving: &HashSet<Id>, dx: f32) {
    let g = cx.g;
    let ax = &g.ax;
    let t = ui.theme;
    let d = k.def();
    let (t0, t1) = ax.visible();
    let hair = ui.draw.hair();
    let head = cx.s.f.t;
    let frame = ax.rate.frame_dur();
    let part = g.part(l.kind);
    let mut run: Option<(f32, f32)> = None;
    let add = |ui: &mut Ui, run: &mut Option<(f32, f32)>, a: f32, b: f32| match run {
        Some(n) if a - n.1 < MERGE => n.1 = b.max(n.1),
        _ => {
            if let Some(n) = run.replace((a, b)) {
                bar(ui, r.cy(), n, t.text_2);
            }
        }
    };
    let co = moving.is_empty().then(|| coarse.of(segs, ax.ppf, ax.fd));
    if let Some(co) = &co {
        for (a, b) in Coarse::between(&co.bars, t0, t1, |x| *x) {
            bar(ui, r.cy(), (ax.x(*a), ax.x(*b)), t.text_2);
        }
    }
    let mut one = |ui: &mut Ui, s: &Seg| {
        visit();
        let own = if !moving.is_empty() && moving.contains(&s.clip.id) { dx } else { 0.0 };
        let x = span(g, r, &s.clip, own);
        let keys = &s.anim().keys;
        // keyframes in the visible part of the clip
        let (i0, i1) = (keys.partition_point(|k| k.t < s.clip.key_origin), keys.partition_point(|k| k.t < s.clip.key_origin + s.clip.dur));
        let px = |k: &Keyframe| ax.xf(ax.frames(s.zero() + k.t)) + own;
        let some = !lit.is_empty() && lit.contains(&*s.anim().addr);
        let dots = x.w >= NARROW;
        if !dots {
            if i0 < i1 {
                add(ui, &mut run, px(&keys[i0]), px(&keys[i1 - 1]));
            }
            if !some {
                return;
            }
        }
        let range = range(cx.keys, s, d, r);
        for i in i0..i1 {
            let k = &keys[i];
            let at = s.zero() + k.t;
            if at < t0 || at > t1 {
                continue;
            }
            let selected = some && cx.s.sub.contains(&s.obj(k.t));
            let x = px(k);
            let close = |o: Option<&Keyframe>| o.is_some_and(|o| ((ax.frames(o.t - k.t) * ax.ppf) as f32).abs() < MERGE);
            // too close to its neighbours: a bar
            if !dots || close(i.checked_sub(1).filter(|j| *j >= i0).map(|j| &keys[j])) || close(keys[..i1].get(i + 1)) {
                if dots {
                    add(ui, &mut run, x, x);
                }
                if !selected {
                    continue;
                }
            }
            let under = head >= at && head < at + frame;
            let (fill, border) = if selected && cx.keys_live {
                (t.accent, None)
            } else if selected {
                (t.sel_edge, Some((hair, t.bg_app)))
            } else if under {
                (t.accent, None)
            } else {
                (t.text_2, None)
            };
            for (c, y) in marks(r, s, d, range, k) {
                // in a row of several lines each has its own mark
                let fill = if c != ALL && !selected && !under { [t.ch_r, t.ch_g, t.ch_b, t.text_3][c] } else { fill };
                key_mark(ui, vec2(x, y), interp(k.interp), fill, border, k.off);
            }
        }
        if dots {
            if let Some(n) = run.take() {
                bar(ui, r.cy(), n, t.text_2);
            }
            if i0 > 0 || i1 < keys.len() {
                outside(ui, cx, l, r, x, s, d, range, (i0, keys.len() - i1), part);
            }
        }
    };
    match &co {
        Some(co) => co.wide(segs, t0, t1).for_each(|s| one(ui, s)),
        None => segs_in(segs, t0, t1).iter().for_each(|s| one(ui, s)),
    }
    if let Some(n) = run {
        bar(ui, r.cy(), n, t.text_2);
    }
    // selected keyframes are seen in thin clips too: one as a mark, several that touch as a bar
    if let Some(co) = &co {
        let (fill, border) = if cx.keys_live { (t.accent, None) } else { (t.sel_edge, Some((hair, t.bg_app))) };
        let mut run: Option<(f32, f32, Vec2, &Keyframe)> = None;
        let end = |ui: &mut Ui, n: (f32, f32, Vec2, &Keyframe)| {
            if n.1 - n.0 < 1.0 {
                key_mark(ui, n.2, interp(n.3.interp), fill, border, n.3.off);
            } else {
                bar(ui, r.cy(), (n.0, n.1), fill);
            }
        };
        for s in co.lit(segs, lit, t0, t1) {
            visit();
            // what is this close to the run would only make it as much longer: it is not looked up
            let near = |x: f32, run: &Option<(f32, f32, Vec2, &Keyframe)>| run.as_ref().is_some_and(|n| x - n.1 < MERGE);
            if s.shown().is_none_or(|(_, b)| near(ax.x(b), &run)) {
                continue;
            }
            let range = range(cx.keys, s, d, r);
            for k in s.anim().keys.iter() {
                let (at, inside) = s.at(k);
                let x = ax.x(at);
                if !inside || near(x, &run) || !cx.s.sub.contains(&s.obj(k.t)) {
                    continue;
                }
                match &mut run {
                    Some(n) if x - n.1 < MERGE * 2.0 => n.1 = x,
                    _ => {
                        if let Some(n) = run.replace((x, x, vec2(x, marks(r, s, d, range, k)[0].1), k)) {
                            end(ui, n);
                        }
                    }
                }
            }
        }
        if let Some(n) = run {
            end(ui, n);
        }
    }
}
/// Keyframes that were trimmed away are still there: faded where the track is free, counted at the edge.
#[allow(clippy::too_many_arguments)]
fn outside(ui: &mut Ui, cx: &Cx, l: &Lane, r: Rect, x: Rect, s: &Seg, d: &ParamDef, range: (f32, f32), n: (usize, usize), part: Rect) {
    let ax = &cx.g.ax;
    let t = ui.theme;
    let clips = &l.track.clips;
    let i = clips.partition_point(|c| c.start < s.clip.start);
    let left = i.checked_sub(1).map_or(part.x - 1e6, |j| ax.x(clips[j].end()));
    let right = clips.get(i + 1).map_or(part.r() + 1e6, |c| ax.x(c.start));
    for k in s.anim().keys.iter() {
        let (at, inside) = s.at(k);
        let px = ax.xf(ax.frames(at));
        if inside || px < left || px > right || px < part.x - 8.0 || px > part.r() + 8.0 {
            continue;
        }
        key_mark(ui, vec2(px, marks(r, s, d, range, k)[0].1), interp(k.interp), t.text_2.alpha(OUTSIDE), None, k.off);
    }
    if x.w < 48.0 {
        return;
    }
    let cy = r.cy();
    for (count, at_left) in [(n.0, true), (n.1, false)] {
        if count == 0 {
            continue;
        }
        let text = count.to_string();
        let w = ui.draw.text.width(&text, N10).ceil();
        let (px, dir) = if at_left { (x.x + 3.0, 1.0) } else { (x.r() - 3.0, -1.0) };
        if px < part.x || px > part.r() {
            continue;
        }
        // where a keyframe stands the number does not: it is told under the pointer
        let edge = if at_left { x.x } else { x.r() };
        let near = s.anim().keys.iter().filter(|k| s.at(k).1).map(|k| (ax.xf(ax.frames(s.at(k).0)) - edge).abs()).fold(f32::MAX, f32::min);
        if near < COUNT_ROOM.max(7.0 + w + 5.0) {
            continue;
        }
        // on its own ground, so that the line is not through it
        let back = super::clip::look(cx, l, &s.clip).body.alpha(0.45).over(t.bg_lane);
        let tx = if at_left { px + 7.0 } else { px - 7.0 - w };
        ui.draw.rect(rect(px.min(tx) - 1.0, cy - 5.0, (px + 4.0 * dir).max(px).max(tx + w) - px.min(tx) + 2.0, 10.0), back);
        ui.draw.polyline(&[vec2(px + 4.0 * dir, cy - 4.0), vec2(px, cy), vec2(px + 4.0 * dir, cy + 4.0)], 1.5, t.text_3, false);
        let base = ui.draw.baseline(cy, N10);
        ui.draw.text(tx, base, &text, N10, t.text_3);
    }
}
/// The union of a group.
fn heading(ui: &mut Ui, cx: &Cx, r: Rect, (tr, ids, coarse): (&TrackRows, &[usize], &CoarseCell), lit: &HashSet<&str>, moving: &HashSet<Id>, dx: f32) {
    let ax = &cx.g.ax;
    let t = ui.theme;
    ui.draw.rect(r, t.bg_panel);
    let (t0, t1) = ax.visible();
    let mut at: Vec<(Time, f32, bool)> = vec![];
    // narrow clips: one place of a few points each
    let mut few = vec![false; (r.w / MERGE) as usize + 2];
    let list = || {
        tr.rows.iter().filter_map(|x| match &x.2 {
            Row::Param { id, segs, coarse, .. } if ids.contains(id) => Some((segs.as_slice(), coarse)),
            _ => None,
        })
    };
    let thin = moving.is_empty();
    if thin {
        let co = coarse.union(list().map(|x| x.0), ax.ppf, ax.fd);
        for (a, b) in Coarse::between(&co.bars, t0, t1, |x| *x) {
            bar(ui, r.cy(), (ax.x(*a), ax.x(*b)), t.text_4);
        }
    }
    for (segs, coarse) in list() {
        let co = thin.then(|| coarse.of(segs, ax.ppf, ax.fd));
        let mut one = |s: &Seg| {
            visit();
            let own = if !moving.is_empty() && moving.contains(&s.clip.id) { dx } else { 0.0 };
            let some = !lit.is_empty() && lit.contains(&*s.anim().addr);
            let keys = &s.anim().keys;
            if ((ax.frames(s.clip.dur) * ax.ppf) as f32) < NARROW && !some {
                if let Some(k) = keys.get(keys.partition_point(|k| k.t < s.clip.key_origin)).filter(|k| k.t < s.clip.key_origin + s.clip.dur) {
                    let i = (ax.xf(ax.frames(s.zero() + k.t)) + own - r.x) / MERGE;
                    if i >= 0.0 {
                        if let Some(f) = few.get_mut(i as usize) {
                            *f = true;
                        }
                    }
                }
                return;
            }
            for k in keys.iter() {
                let (x, inside) = s.at(k);
                if inside && x >= t0 && x <= t1 {
                    at.push((x, own, some && cx.s.sub.contains(&s.obj(k.t))));
                }
            }
        };
        match &co {
            Some(co) => co.wide(segs, t0, t1).for_each(&mut one),
            None => segs_in(segs, t0, t1).iter().for_each(&mut one),
        }
        if let Some(co) = &co {
            let mut last = f32::MIN;
            for s in co.lit(segs, lit, t0, t1) {
                visit();
                if s.shown().is_none_or(|(_, b)| ax.x(b) - last < MERGE) {
                    continue;
                }
                for k in s.anim().keys.iter() {
                    let (x, inside) = s.at(k);
                    let px = ax.x(x);
                    if inside && px - last >= MERGE && cx.s.sub.contains(&s.obj(k.t)) {
                        at.push((x, 0.0, true));
                        last = px;
                    }
                }
            }
        }
    }
    let (cy, h) = (r.cy(), 3.5);
    let mut i = 0;
    while i < few.len() {
        if !few[i] {
            i += 1;
            continue;
        }
        let n = few[i..].iter().take_while(|f| **f).count();
        bar(ui, cy, (r.x + i as f32 * MERGE + 1.0, r.x + (i + n) as f32 * MERGE - 1.0), t.text_4);
        i += n;
    }
    at.sort_unstable_by_key(|a| (a.0, a.2));
    let half = Time(ax.fd as i64 / 2);
    let mut i = 0;
    let mut last = f32::MIN;
    while i < at.len() {
        let mut all = at[i].2;
        let mut j = i + 1;
        while j < at.len() && at[j].0 - at[i].0 < half {
            all &= at[j].2;
            j += 1;
        }
        let px = ax.xf(ax.frames(at[i].0)) + at[i].1;
        if px - last >= MERGE {
            ui.draw.poly(&[vec2(px, cy - h), vec2(px + h, cy), vec2(px, cy + h), vec2(px - h, cy)], Color::CLEAR, Some((1.0, if all { t.sel_edge } else { t.text_3 })));
            last = px;
        }
        i = j;
    }
}
/// The clip that the header column speaks for: under the playhead, else selected.
fn speaker<'a>(s: &Session, segs: &'a [Seg]) -> Option<(&'a Seg, bool)> {
    let t = s.f.t;
    if let Some(x) = segs_in(segs, t, t + Time(1)).first() {
        return Some((x, true));
    }
    let id = match s.sel.lead.clone().or_else(|| s.sel.iter().last().cloned()) {
        Some(Obj::Clip(i)) => i,
        _ => return None,
    };
    segs.iter().find(|x| x.clip.id == id).map(|x| (x, false))
}
fn text_of(l: &crate::params::Look, d: &ParamDef, v: [f32; 4]) -> String {
    let n = d.ty.comps();
    if !d.choices.is_empty() && n == 1 {
        return d.choices.get(v[0].round().max(0.0) as usize).map_or(String::new(), |c| crate::params::choice_of(d, c).to_string());
    }
    if d.ty.discrete() && n == 1 && d.max <= 1.0 {
        return tr(if v[0] > 0.5 { "keyrows.on" } else { "keyrows.off" }).text.into();
    }
    let f = l.desc.fmt();
    let one = |c: usize| f.number(l.factor().show(v[c])).replace('-', "−");
    // equal components are one number
    let n = written(d, &v);
    if (1..n).all(|c| v[c] == v[0]) { one(0) } else { (0..n).map(one).collect::<Vec<_>>().join(" ") }
}
/// Side of a hit area (G-74), and width of the header below which the steps are left out.
const HIT: f32 = 22.0;
const STEPS_MIN: f32 = 160.0;
/// Components that are written: all; the opacity of a colour where it is not 1.
fn written(d: &ParamDef, v: &[f32; 4]) -> usize {
    if d.ty == ParamType::Color && (v[3] - 1.0).abs() > 5e-4 { 4 } else { comps_of(d) }
}
/// The component that moves most over the keyframes: what is named when not all fit (the first when none moves).
pub fn changing(keys: &[Keyframe], d: &ParamDef) -> usize {
    let span = |c: usize| {
        let (lo, hi) = keys.iter().fold((f32::MAX, f32::MIN), |a, k| (a.0.min(k.v[c]), a.1.max(k.v[c])));
        hi - lo
    };
    let mut best = 0;
    for c in 1..comps_of(d) {
        if span(c) > span(best) {
            best = c;
        }
    }
    best
}
/// Width that the name keeps at least.
const NAME_MIN: f32 = 26.0;
/// Width that the title of a node, window or effect keeps beside its parameter: its number, or the ends of its name.
fn least_title(ui: &mut Ui, title: &str) -> f32 {
    let num: String = title.chars().take_while(|c| c.is_ascii_digit()).collect();
    if num.is_empty() { 18.0 } else { ui.draw.text.width(&num, T11).ceil() + 3.0 }
}
/// A name in two parts: the parameter is said, the title before it gives way (its number stays, which tells two nodes apart).
fn named(ui: &mut Ui, r: Rect, title: &str, param: &str, ink: Color, quiet: Color) {
    let w = ui.draw.text.width(param, T11).ceil();
    let base = ui.draw.baseline(r.cy(), T11);
    let end = |ui: &mut Ui, x: f32, right: f32| {
        ui.draw.text_elided(rect(x, r.y, (right - x).max(0.0), r.h), param, T11, ink, Align::Left, Elide::End);
    };
    if title.is_empty() {
        end(ui, r.x, r.r());
        return;
    }
    let sep = " \u{00B7} ";
    let sw = ui.draw.text.width(sep, T11);
    let room = (r.w - w - sw).max(0.0);
    let full = ui.draw.text.width(title, T11).ceil();
    let x = if full <= room {
        ui.draw.text(r.x, base, title, T11, quiet);
        ui.draw.text(r.x + full, base, sep, T11, quiet);
        r.x + full + sw
    } else {
        // the number of a node is kept, and of its name both ends ("Gaussian Blur 2" is not the first one)
        let num: String = title.chars().take_while(|c| c.is_ascii_digit()).collect();
        let rest = title[num.len()..].trim_start();
        let mut x = r.x;
        if !num.is_empty() {
            ui.draw.text(x, base, &num, T11, quiet);
            x += ui.draw.text.width(&num, T11).ceil() + 3.0;
        }
        let spare = r.r() - w - 4.0 - x;
        if spare >= 14.0 && !rest.is_empty() {
            x = ui.draw.text_elided(rect(x, r.y, spare, r.h), rest, T11, quiet, Align::Left, Elide::Middle).r() + 4.0;
        }
        x
    };
    end(ui, x, r.r());
}
/// The value of a row as it may be written, the longest first: as it is, without decimals that say nothing, rounded to whole numbers, and one
/// component by its name (the tooltip has all). Every form is a whole number or word: a number is never cut.
pub fn texts_of(l: &crate::params::Look, d: &ParamDef, v: [f32; 4], which: usize) -> Vec<String> {
    let full = text_of(l, d, v);
    let mut out = vec![full.clone()];
    if !d.choices.is_empty() || d.ty.discrete() && d.max <= 1.0 {
        return out;
    }
    let n = written(d, &v);
    let one = (1..n).all(|c| v[c] == v[0]);
    // (worked on with a decimal point, shown as the language writes it)
    let full = if pn_ui::i18n::decimal_comma() { full.replace(',', ".") } else { full };
    let mut add = |s: String| {
        let s = pn_ui::i18n::digits(s);
        if !s.is_empty() && !out.contains(&s) {
            out.push(s)
        }
    };
    // trailing zeros say nothing
    let trim = |s: &str| if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s.to_string() };
    let digits = |s: &str| s.split_once('.').map_or(0, |x| x.1.len());
    let write = |c: usize, n: usize| {
        let m = 10f32.powi(n as i32);
        let x = (l.factor().show(v[c]) * m).round() / m;
        // (no minus zero)
        let s = format!("{:.*}", n, if x == 0.0 { 0.0 } else { x });
        if s.contains('.') { trim(&s) } else { s }.replace('-', "\u{2212}")
    };
    add(full.split(' ').map(trim).collect::<Vec<_>>().join(" "));
    let parts: Vec<usize> = if one { vec![0] } else { (0..n).collect() };
    // with one decimal less at a time, as long as a value does not become a zero that it is not
    let most = full.split(' ').map(digits).max().unwrap_or(0);
    for left in (0..most).rev() {
        if parts.iter().any(|c| l.factor().show(v[*c]) != 0.0 && write(*c, left).trim_start_matches('\u{2212}').parse() == Ok(0.0f32)) {
            break;
        }
        add(parts.iter().map(|c| write(*c, left)).collect::<Vec<_>>().join(" "));
    }
    if most == 0 {
        add(parts.iter().map(|c| write(*c, 0)).collect::<Vec<_>>().join(" "));
    }
    let round = |c: usize| write(c, 0);
    if !one {
        let name = l.desc.comp_names.get(which).copied().unwrap_or("");
        add(format!("{name} {}", round(which)).trim().to_string());
    }
    out
}
/// Names, values and steps of all drawers, and the button of each track that has keyframes.
pub fn heads(ui: &mut Ui, s: &mut Session, g: &Geom, seq: &Sequence, keys: &mut KeyRows) {
    let t = ui.theme;
    for l in &g.lanes {
        let part = if l.kind == TrackKind::Audio { g.audio_head } else { g.video_head };
        if l.head.h >= 44.0 && l.head.w >= 130.0 && keys.rows(l.id).is_some_and(|r| r.any) && l.head.overlaps(&part) {
            ui.draw.push_clip(part);
            ui.push_scope(l.label());
            let r = rect(l.head.r() - 32.0, l.head.y + 4.0, 18.0, 18.0);
            let (some, all) = keys.rows(l.id).map_or((false, false), |x| (x.some, x.all));
            let id = ui.make_id("keyrows");
            let hit = rect(r.x - 2.0, r.y - 2.0, 22.0, 22.0);
            let o = ui.interact(hit, id, Sense::PART);
            if all {
                ui.draw.rrect(r, R3, t.bg_on);
            } else if o.hovered {
                ui.draw.rrect(r, R3, t.bg_hover);
            }
            let ink = match (all, some || o.hovered) {
                (true, _) => t.accent,
                (_, true) => t.text_1,
                _ => t.text_3,
            };
            ui.draw.icon(r, "keyframe", 14.0, ink);
            let name = ui.cmds.label("keyframe.rows");
            ui.tooltip(&o, &name, ui.cmds.shortcut("keyframe.rows"), None);
            ui.node(id, "keyrows", hit, Role::Toggle, &name, |n| {
                n.flag(Flags::CHECKED, all);
                n.icon_only = true;
            });
            if o.clicked {
                keys.toggle_tracks(ui, seq, &[l.id]);
            }
            ui.pop_scope();
            ui.draw.pop_clip();
        }
        if l.drawer.h <= 0.0 {
            continue;
        }
        let area = rect(part.x, l.drawer.y, part.w, l.drawer.h).intersect(&part);
        if area.h < 1.0 {
            continue;
        }
        ui.draw.push_clip(area);
        ui.draw.rect(area, t.bg_void);
        ui.push_scope(format!("{}.rows", l.label()));
        let mut asks: Vec<Ask> = vec![];
        let end = flush(l, part);
        if let Some(tr) = keys.rows(l.id) {
            for row in tr.between(area.y - l.drawer.y + l.shift, area.b() - l.drawer.y + l.shift) {
                let r = rect(part.x, l.drawer.y + row.0 - l.shift, part.w, row.1);
                match &row.2 {
                    Row::Group { key, title, folded, .. } => group_head(ui, r, key, title, *folded, &mut asks),
                    Row::Param { id, segs, indent, .. } if r.h >= 1.0 => param_head(ui, s, l, r, keys.info(*id), segs, *indent, &mut asks),
                    _ => {}
                }
                row_line(ui, l, r, end);
            }
        }
        let hair = ui.draw.hair();
        ui.draw.rect(rect(part.r() - hair, area.y, hair, area.h), t.bg_app);
        edges(ui, l, area, end);
        ui.pop_scope();
        ui.draw.pop_clip();
        for a in asks {
            match a {
                Ask::Fold(k) => keys.fold(ui, &k),
                Ask::Subject(clip, addr) => {
                    keys.input.own = true;
                    if !s.sel.contains(&Obj::Clip(clip)) {
                        s.held = false;
                        s.sel.replace(Obj::Clip(clip));
                    }
                    // of several it is the one that is looked at
                    s.sel.lead = Some(Obj::Clip(clip));
                    s.choose_clip();
                    s.choose(&addr);
                    ui.choose_subject(&addr);
                    crate::keyframes::open_graph(ui, s, &addr);
                }
                Ask::Menu(clip, addr) => {
                    keys.input.own = true;
                    if !s.sel.contains(&Obj::Clip(clip)) {
                        s.held = false;
                        s.sel.replace(Obj::Clip(clip));
                    }
                    s.sel.lead = Some(Obj::Clip(clip));
                    s.choose_clip();
                    s.choose(&addr);
                    ui.choose_subject(&addr);
                    keys.input.menu = Some(addr);
                    ui.open_context_menu(param_menu());
                }
                Ask::Key { addr, target, on } => {
                    let param = addr.rsplit('.').next().unwrap_or("");
                    let label = format!("{} · {}", ui.cmds.label("keyframe.set"), crate::params::title_of(&addr, Some(seq)));
                    let at = s.f.t.secs();
                    let args = match on {
                        Some(t) => json!({"op": "edit", "edits": [{"target": target, "param": param, "at": t.secs(), "remove": true}], "label": label}),
                        None => json!({"op": "add", "target": target, "param": param, "at": at, "label": label}),
                    };
                    s.run(ui, "keyframe", args);
                }
                Ask::Go(t) => {
                    s.push_back();
                    s.place_playhead(t, false);
                    ui.relayout();
                }
            }
        }
    }
    menu(ui, s, keys);
}
fn param_menu() -> pn_ui::prelude::Id {
    pn_ui::prelude::Id::new("keyrows.param")
}
/// The menu of the parameter of a row: that of the Inspector.
fn menu(ui: &mut Ui, s: &mut Session, keys: &KeyRows) {
    if !ui.popup_open(param_menu()) {
        return;
    }
    let Some(addr) = keys.input.menu.clone() else { return };
    let Some((mut params, i)) = s.param(&addr) else { return };
    let acts = {
        let (d, v) = (params.desc(i), params.value(i));
        match ui.param_menu_at(param_menu(), &d, &v, &addr) {
            Some(id) => ui.verb_of_param(&id, &d, &v, &addr),
            None => vec![],
        }
    };
    for a in acts {
        params.act(i, a);
    }
    params.apply(ui, s);
}
enum Ask {
    /// The menu of a parameter.
    Menu(Id, Arc<str>),
    Fold(String),
    Subject(Id, Arc<str>),
    /// Set a keyframe at the playhead, or remove the one that stands there.
    Key { addr: Arc<str>, target: String, on: Option<Time> },
    Go(Time),
}
fn group_head(ui: &mut Ui, r: Rect, key: &str, title: &str, folded: bool, asks: &mut Vec<Ask>) {
    let t = ui.theme;
    let seg = format!("group.{key}");
    let id = ui.make_id(&seg);
    let o = ui.press_row("keyrows", r, id);
    let x = rect(r.x + 4.0, r.y, 12.0, GROUP);
    ui.draw.icon(x, if folded { "chevron_right" } else { "chevron_down" }, 10.0, if o.hovered { t.text_1 } else { t.text_3 });
    ui.draw.text_elided(rect(r.x + 18.0, r.y, r.w - 24.0, r.h), title, T10, if o.hovered { t.text_1 } else { t.text_3 }, Align::Left, Elide::End);
    ui.node(id, &seg, r, Role::Toggle, title, |n| {
        n.flag(Flags::CHECKED, !folded);
        n.min_hit = 18.0;
    });
    if o.clicked {
        asks.push(Ask::Fold(key.into()));
    }
}
#[allow(clippy::too_many_arguments)]
fn param_head(ui: &mut Ui, s: &Session, l: &Lane, r: Rect, k: &Kindred, segs: &[Seg], indent: bool, asks: &mut Vec<Ask>) {
    let t = ui.theme;
    let d = k.def();
    let who = speaker(s, segs);
    let h = r.h.min(24.0);
    debug_assert!(h >= HIT, "a row is high enough to be pressed");
    // names stand at the top of high rows
    let line = rect(r.x, r.y + if r.h > 40.0 { 2.0 } else { (r.h - h) * 0.5 }, r.w, h);
    let seg = format!("{}.{}", k.group, d.id);
    ui.push_scope(&seg);
    let subject = who.is_some_and(|(x, _)| s.sub.iter().any(|o| matches!(o, Obj::Param(a) | Obj::Key(a, _) if **a == *x.anim().addr)));
    if subject {
        ui.draw.rect(r, t.bg_sel);
    }
    let pro = |c: Color| if subject { t.promote(c) } else { c };
    let mut c = line;
    c.cut_r(3.0);
    // steps: with 22 x 22 each (G-74); where the header is narrow the keyboard has them, the diamond stays
    let wide = r.w >= STEPS_MIN;
    let next = if wide { c.cut_r(HIT) } else { Rect::default() };
    let dia = c.cut_r(HIT);
    let prev = if wide { c.cut_r(HIT) } else { Rect::default() };
    let head = s.f.t;
    let frame = s.rate().frame_dur();
    let steps = |forward: bool| -> Option<Time> {
        let times = |x: &Seg| -> Vec<Time> { x.anim().keys.iter().map(|k| x.at(k)).filter(|k| k.1).map(|k| k.0).collect() };
        if forward {
            let i = segs.partition_point(|x| x.clip.end() <= head);
            segs[i..].iter().find_map(|x| times(x).into_iter().filter(|t| *t >= head + frame).min())
        } else {
            let i = segs.partition_point(|x| x.clip.start < head);
            segs[..i].iter().rev().find_map(|x| times(x).into_iter().filter(|t| *t < head).max())
        }
    };
    for (key, at, icon, forward) in [("prev", prev, "chevron_left", false), ("next", next, "chevron_right", true)] {
        if !wide {
            continue;
        }
        let to = steps(forward);
        let id = ui.make_id(key);
        let o = ui.press_row("keyrows", at, id);
        let ink = match (to.is_some(), o.hovered) {
            (false, _) => t.text_4,
            (true, true) => t.text_1,
            _ => pro(t.text_2),
        };
        ui.draw.icon(at, icon, 10.0, ink);
        let name = tr(if forward { "keyrows.next" } else { "keyrows.prev" });
        ui.tooltip(&o, name.text, None, None);
        ui.node(id, key, at, Role::Button, name.text, |n| {
            n.flag(Flags::UNAVAILABLE, to.is_none());
            n.icon_only = true;
        });
        if let (true, Some(t)) = (o.clicked, to) {
            asks.push(Ask::Go(t));
        }
    }
    {
        let here = who.filter(|w| w.1).map(|w| w.0);
        let key = here.and_then(|x| x.anim().keys.iter().map(|k| x.at(k).0).find(|t| (*t - head).abs() < Time(frame.0 / 2)));
        let on = key.is_some();
        let free = here.is_some() && !l.track.locked;
        let id = ui.make_id("key");
        let o = ui.press_row("keyrows", dia, id);
        let (name, ink) = match (free, on) {
            (false, _) => ("keyframe", pro(t.text_4)),
            (true, true) => ("keyframe_filled", t.accent),
            (true, false) => ("keyframe", if o.hovered { t.accent_hi } else { t.accent }),
        };
        ui.draw.icon(dia, name, 12.0, ink);
        let label = ui.cmds.label("keyframe.set");
        ui.tooltip(&o, &label, ui.cmds.shortcut("keyframe.set"), None);
        ui.node(id, "key", dia, Role::Toggle, &label, |n| {
            n.flag(Flags::CHECKED, on).flag(Flags::UNAVAILABLE, !free);
            n.icon_only = true;
        });
        if let (true, true, Some(x)) = (o.clicked, free, here) {
            asks.push(Ask::Key { addr: x.anim().addr.clone(), target: x.anim().target.clone(), on: key });
        }
    }
    // value at the playhead
    c.cut_r(2.0);
    let look = look::look(&look::looks(k.schema)[k.index], k.schema, d);
    let alone = indent || k.title.is_empty() || matches!(k.src, super::keyrows::Src::Main | super::keyrows::Src::Audio);
    let param = k.name().to_string();
    let (value, full) = match who {
        Some((x, true)) => {
            let all = texts_of(&look, d, x.value(d, head), changing(&x.anim().keys, d));
            // the node gives way first, then the number is written shorter, then the parameter; a number is never cut
            let room = c.w - 1.0 - if indent { 18.0 } else { 10.0 };
            let width = |ui: &mut Ui, v: &str| ui.draw.text.width(v, N10).ceil() + 2.0;
            let name = ui.draw.text.width(&param, T11).ceil();
            let short_title = if alone { 0.0 } else { least_title(ui, &k.title) };
            // the forms that still show every component
            let every = &all[..all.iter().take_while(|v| !v.starts_with(|c: char| c.is_alphabetic())).count()];
            let whole = every.iter().find(|v| room - width(ui, v) >= name + short_title);
            let parts = every.iter().rev().find(|v| room - width(ui, v) >= NAME_MIN);
            let fit = all.iter().find(|v| room - width(ui, v) >= NAME_MIN);
            let short = whole.or(parts).or(fit).or(all.last()).cloned().unwrap_or_default();
            (short, all.into_iter().next().unwrap_or_default())
        }
        _ => ("—".to_string(), String::new()),
    };
    // (right-aligned: what is left of it belongs to the name)
    let vw = ui.draw.text.width(&value, N10).ceil() + 2.0;
    let vr = c.cut_r(vw.min(c.w));
    let ink = if matches!(who, Some((_, true))) { t.text_1 } else { pro(t.text_4) };
    let base = ui.draw.baseline(vr.cy(), N10);
    let w = ui.draw.text.width(&value, N10);
    ui.draw.text(vr.r() - w, base, &value, N10, ink);
    c.cut_r(1.0);
    c.cut_l(if indent { 18.0 } else { 10.0 });
    let nr = rect(r.x, r.y, c.r() - r.x, r.h);
    let id = ui.make_id("name");
    let o = ui.press_row("keyrows", nr, id);
    let ink = if subject || o.hovered { t.text_1 } else { t.text_2 };
    let label = if alone { param.clone() } else { format!("{} · {param}", k.title) };
    let short = if alone { String::new() } else { k.title.clone() };
    named(ui, c, &short, &param, ink, if subject { t.text_2 } else { t.text_3 });
    if o.hovered {
        ui.set_hint(&format!("{label} · {}", tr("keyrows.name_hint")));
    }
    let tip = if full.is_empty() || full == value { label.clone() } else { format!("{label} · {full}") };
    ui.tooltip(&o, &tip, None, None);
    ui.node(id, "name", nr, Role::Row, &label, |n| {
        n.value(value.clone()).flag(Flags::SELECTED, subject);
        n.min_hit = 18.0;
        if let Some((x, _)) = who {
            n.addr = x.anim().addr.to_string();
        }
    });
    let speaks = who.or(segs.first().map(|x| (x, false))).map(|x| x.0);
    if let (true, Some(x)) = (o.clicked, speaks) {
        asks.push(Ask::Subject(x.clip.id, x.anim().addr.clone()));
    }
    // a right press on any part of the row opens the menu of its parameter, as in the Inspector
    let right = ui.input.pressed.is_some_and(|p| p.0 == MouseButton::Right || (p.0 == MouseButton::Left && ui.input.mods.ctrl()));
    if let (true, Some(x)) = (right && ui.over(r) && !ui.any_popup(), speaks) {
        asks.push(Ask::Menu(x.clip.id, x.anim().addr.clone()));
    }
    ui.pop_scope();
}
/// What the automation tree says about the keyframes on screen.
pub fn nodes(ui: &mut Ui, cx: &Cx, keys: &KeyRows) {
    if !ui.recording() {
        return;
    }
    let g = cx.g;
    let (t0, t1) = g.ax.visible();
    for l in g.lanes.iter().filter(|l| l.drawer.h > 0.0) {
        let part = g.part(l.kind);
        let area = l.drawer.intersect(&part);
        let Some(tr) = keys.rows(l.id).filter(|_| area.h >= 1.0) else { continue };
        for row in tr.between(area.y - l.drawer.y + l.shift, area.b() - l.drawer.y + l.shift) {
            let Row::Param { id, segs, .. } = &row.2 else { continue };
            let r = row_rect(l, row);
            if r.h < 1.0 {
                continue;
            }
            let k = keys.info(*id);
            let d = k.def();
            for s in segs_in(segs, t0, t1).iter().take(500) {
                let range = range(cx.keys, s, d, r);
                for key in s.anim().keys.iter() {
                    let (at, inside) = s.at(key);
                    if !inside || at < t0 || at > t1 {
                        continue;
                    }
                    // in a tall row of several lines there is one for each
                    for (c, y) in marks(r, s, d, range, key) {
                        let p = vec2(g.ax.xf(g.ax.frames(at)), y);
                        let hit = rect(p.x - 7.0, p.y - 9.0, 14.0, 18.0).intersect(&part);
                        if hit.is_empty() {
                            continue;
                        }
                        let which = if c == ALL || c == 0 { String::new() } else { format!("[{c}]") };
                        let name = format!("{}{which}@{}", s.anim().addr, g.ax.rate.to_frame_round(at));
                        let sel = cx.s.sub.contains(&s.obj(key.t));
                        ui.node(pn_ui::prelude::Id::NONE, &name, hit, Role::Key, k.name(), |n| {
                            n.value(super::drag::timecode(cx.seq, at)).flag(Flags::SELECTED, sel).flag(Flags::OFF, key.off);
                            n.min_hit = 14.0;
                            n.addr = format!("{}@{}", s.anim().addr, key.t.secs());
                        });
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::params::look;
    fn texts(schema: &'static ParamSchema, id: &str, v: [f32; 4]) -> Vec<String> {
        let i = schema.find(id).unwrap();
        texts_of(&look::looks(schema)[i], &schema.defs[i], v, 0)
    }
    /// Shorter forms are rounded, never cut: what is shown is within half a step of what is there.
    #[test]
    fn shorter_numbers_are_rounded() {
        let zoom = schemas::clip_video();
        let all = texts(zoom, "position", [99.94, -0.4, 0.0, 0.0]);
        assert_eq!(all.last().unwrap(), "X 100", "{all:?}");
        assert!(all.iter().all(|s| !s.contains('…')), "{all:?}");
        assert!(all.iter().any(|s| s == "100 0"), "minus zero is zero: {all:?}");
        assert!(texts(zoom, "position", [0.0, -80.0, 0.0, 0.0]).iter().any(|s| s == "0 \u{2212}80"));
        // decimals go one by one, and a value does not become zero
        assert!(texts(zoom, "rotation", [-0.468, 0.0, 0.0, 0.0]).iter().all(|s| !s.trim_start_matches('\u{2212}').starts_with('0') || s.contains('.')), "{:?}", texts(zoom, "rotation", [-0.468, 0.0, 0.0, 0.0]));
        // equal components are one number, of which there is no component to name
        for s in texts(zoom, "zoom", [1.0, 1.0, 0.0, 0.0]) {
            assert!(!s.starts_with('X'), "{s}");
        }
        // each is no longer than the one before
        for v in [[1.25, 100.0, 0.0, 0.0], [-123.456, 7.5, 0.0, 0.0], [100.0, 100.0, 0.0, 0.0]] {
            let all = texts(zoom, "position", v);
            assert!(all.windows(2).all(|w| w[1].chars().count() <= w[0].chars().count()), "{all:?}");
        }
    }
    /// Not all components fit: the one that moves is named.
    #[test]
    fn the_changing_component_is_named() {
        let s = schemas::clip_video();
        let i = s.find("position").unwrap();
        let d = &s.defs[i];
        let k = |x: f32, y: f32| Keyframe::vec(Time(0), [x, y, 0.0, 0.0]);
        assert_eq!(changing(&[k(0.0, 0.0), k(0.0, 50.0)], d), 1);
        assert_eq!(changing(&[k(0.0, 0.0), k(30.0, 50.0)], d), 1);
        assert_eq!(changing(&[k(0.0, 0.0), k(90.0, 50.0)], d), 0);
        assert_eq!(changing(&[k(5.0, 5.0)], d), 0, "nothing moves: the first");
        let y = texts_of(&look::looks(s)[i], d, [123.0, -777.0, 0.0, 0.0], 1);
        assert_eq!(y.last().unwrap(), "Y \u{2212}777", "{y:?}");
    }
    /// No component is left out without a word: four of four, and the opacity of a colour where it says something.
    #[test]
    fn all_components_are_written() {
        let crop = texts(schemas::clip_video(), "crop", [1.7, 2.6, 3.7, 4.8]);
        assert_eq!(crop[0].split(' ').count(), 4, "{crop:?}");
        assert!(crop.iter().any(|s| s == "2 3 4 5"), "{crop:?}");
        let s = schemas::title();
        let d = s.defs.iter().find(|d| d.ty == ParamType::Color).expect("a colour");
        assert_eq!(texts(s, d.id, [0.1, 0.2, 0.3, 1.0])[0].split(' ').count(), 3);
        assert_eq!(texts(s, d.id, [0.1, 0.2, 0.3, 0.5])[0].split(' ').count(), 4);
        assert_eq!(texts(s, d.id, [0.5, 0.5, 0.5, 0.2])[0].split(' ').count(), 4, "not one number for four");
    }
    /// Keyframes are seen on every ground they stand on (C-35: at least 3:1), in the theme as it is and with more contrast.
    #[test]
    fn keyframes_stand_out() {
        use pn_ui::theme::{Theme, ThemeOpts};
        for contrast in [false, true] {
            let t = Theme::get(ThemeOpts { contrast, ..Default::default() });
            let clip = super::super::clip::colors(&Clip::default(), TrackKind::Video).body;
            let audio = super::super::clip::colors(&Clip::default(), TrackKind::Audio).body;
            for ground in [t.bg_app, t.bg_lane, t.bg_well, clip.alpha(0.45).over(t.bg_lane), audio.alpha(0.45).over(t.bg_lane)] {
                let faded = t.text_2.alpha(OUTSIDE).over(ground);
                for (name, c) in [("keyframe", t.text_2), ("trimmed away", faded), ("under the playhead", t.accent), ("selected, not live", t.sel_edge)] {
                    assert!(c.contrast(ground) >= 3.0, "{name} on {ground:?}: {:.2} (more contrast: {contrast})", c.contrast(ground));
                }
            }
            // the diamond of a row that has none here, and of a chosen row
            for (ink, ground) in [(t.text_4, t.bg_well), (t.promote(t.text_4), t.bg_sel), (t.text_3, t.bg_panel)] {
                assert!(ink.contrast(ground) >= 3.0, "{ink:?} on {ground:?}: {:.2}", ink.contrast(ground));
            }
        }
    }
}
