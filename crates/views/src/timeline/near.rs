//! Things that lie close together on a clip: which of them a point belongs to (G-20). What is drawn as a line answers wherever it is drawn; beside it
//! the nearer thing does. The grips of slide and slip stand where no line, ear, marker or transition is.
use super::clip::Cx;
use super::geom::Lane;
use super::hit::{GRIP, GRIP_MIN};
use super::lines;
use super::prelude::*;
use super::trans::Trans;

/// A line is taken within this distance.
pub const LINE: f32 = 4.0;
/// Less than this between a line and a grip is no place of its own: the nearer of the two is meant.
const BETWEEN: f32 = 6.0;
/// Inside of an edge that is trimmed there.
pub const TRIM: f32 = 10.0;

/// Distance of a point from a rectangle.
pub fn off(r: Rect, p: Vec2) -> f32 {
    let d = |v: f32, a: f32, b: f32| (a - v).max(v - b).max(0.0);
    vec2(d(p.x, r.x, r.r()), d(p.y, r.y, r.b())).len()
}
/// How far the line of a clip is from a point of its body, up to `reach`: to the side as well, so that steep stretches are as easy as level ones.
pub fn line(cx: &Cx, l: &Lane, c: &Clip, r: Rect, body: Rect, p: Vec2, reach: f32) -> Option<f32> {
    if r.w < 24.0 || body.h < 20.0 || !body.contains(p) {
        return None;
    }
    let k = lines::of(cx.s, cx.seq, l, c, body).filter(|k| k.scalar())?;
    let ax = &cx.g.ax;
    let y = |x: f32| k.y(k.value(Time((ax.frame_at(x) * ax.fd) as i64)));
    let d = if k.keys().is_empty() {
        (y(p.x) - p.y).abs()
    } else {
        let n = reach as i32;
        (-n..=n).map(|i| p.x + i as f32).filter(|x| *x >= r.x && *x < r.r()).map(|x| (p - vec2(x, y(x))).len()).fold(f32::MAX, f32::min)
    };
    (d <= reach).then_some(d)
}
/// The ear of a fade is meant, not the line that passes it.
pub fn ear(e: Rect, out: bool, p: Vec2, line: Option<f32>) -> bool {
    // the corner of the triangle that has its weight
    let m = vec2(if out { e.r() - 2.7 } else { e.x + 2.7 }, e.y + 2.7);
    // what the line takes of it at the top it has at the bottom
    let z = e.inset(-2.0);
    let z = rect(z.x, z.y, z.w, z.h + if line.is_some() { 3.0 } else { 0.0 });
    z.contains(p) && line.is_none_or(|d| d > (p - m).len())
}
/// The sign of a marker of the clip is meant: it stands in front of the line, beside it the nearer one counts.
pub fn marker(x: f32, body: Rect, p: Vec2, line: Option<f32>) -> bool {
    let house = rect(x - 4.0, body.y, 8.0, 9.0);
    rect(x - 6.0, body.y - 1.0, 12.0, 12.0).contains(p) && line.is_none_or(|d| d > off(house, p))
}
/// What a grip on the body of a clip would cover, or be covered by.
struct Body<'a> {
    cx: &'a Cx<'a>,
    l: &'a Lane,
    c: &'a Clip,
    r: Rect,
    body: Rect,
    /// Ears, markers, transitions.
    things: Vec<Rect>,
    /// What is kept from a line.
    keep: f32,
}
impl Body<'_> {
    /// The heights of the body between `x0` and `x1` where nothing is, from the top to the bottom.
    fn free(&self, x0: f32, x1: f32) -> Vec<(f32, f32)> {
        let (cx, l, c, r, body) = (self.cx, self.l, self.c, self.r, self.body);
        let mut taken: Vec<(f32, f32)> = self.things.iter().filter(|t| t.x < x1 && t.r() > x0).map(|t| (t.y, t.b())).collect();
        let ax = &cx.g.ax;
        let value = lines::of(cx.s, cx.seq, l, c, body).filter(|k| k.scalar() && r.w >= 24.0 && body.h >= 20.0);
        let audio = l.kind == TrackKind::Audio;
        let fades = [false, true].map(|out| lines::fade_at(cx.g, l, c, r, out, x0).filter(|_| lines::pulls(r, body)).map(|f| f.1));
        let mut last = [None::<f32>; 3];
        let (mut x, end) = ((x0 - LINE).max(r.x), (x1 + LINE).min(r.r()));
        while x <= end {
            let now = [
                value.as_ref().map(|k| k.y(k.value(Time((ax.frame_at(x) * ax.fd) as i64)))),
                fades[0].and_then(|w| height(c, audio, false, (x - r.x) / w, body)),
                fades[1].and_then(|w| height(c, audio, true, (r.r() - x) / w, body)),
            ];
            for (a, b) in last.iter().zip(&now) {
                if let Some(y) = *b {
                    let y0 = a.unwrap_or(y);
                    taken.push((y.min(y0) - self.keep, y.max(y0) + self.keep));
                }
            }
            last = now;
            x += 2.0;
        }
        taken.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut out, mut y) = (vec![], body.y);
        for (a, b) in taken {
            if a > y {
                out.push((y, a.min(body.b())));
            }
            y = y.max(b);
        }
        if y < body.b() {
            out.push((y, body.b()));
        }
        out.retain(|f| f.1 - f.0 >= GRIP.1);
        out
    }
}
/// Height of the curve of a fade at a part of it.
fn height(c: &Clip, audio: bool, out: bool, u: f32, body: Rect) -> Option<f32> {
    (0.0..=1.0).contains(&u).then(|| body.b() - lines::fade_gain(c, audio, out, u) * body.h)
}
/// Where slide and slip are taken on a clip: slide at the top, slip at the bottom of the middle of what is seen of it, as far as no line is drawn
/// there; where there is room for one only, side by side; else further from the middle. `endless`: there is nothing to slip.
pub fn grips(cx: &Cx, l: &Lane, c: &Clip, r: Rect, body: Rect, endless: bool) -> [Option<Rect>; 2] {
    let view = cx.g.part(l.kind);
    let (a, b) = (r.x.max(view.x), r.r().min(view.r()));
    if b - a < GRIP_MIN || body.h < 28.0 {
        return [None; 2];
    }
    let mut things: Vec<Rect> = vec![];
    if l.kind != TrackKind::Subtitle && lines::pulls(r, body) {
        things.extend([false, true].map(|out| lines::ear(cx.g, c, body, out).inset(-2.0)));
    }
    things.extend(super::clip::marks(&cx.g.ax, c).iter().map(|m| cx.g.ax.x(c.start + (m.t - c.key_origin))).map(|x| rect(x - 6.0, body.y - 1.0, 12.0, 12.0)));
    let i = l.track.lower_bound(c.start);
    for k in i.saturating_sub(1)..(i + 2).min(l.track.clips.len()) {
        things.extend([Edge::Head, Edge::Tail].into_iter().filter_map(|e| Trans::of(cx.p, &l.track, k, e)).map(|x| x.rect(cx.g, l).inset2(-3.0, 0.0)));
    }
    // (one more: what is less than BETWEEN after the rounding of either belongs to the nearer)
    let mut on = Body { cx, l, c, r, body, things, keep: LINE + BETWEEN + 1.0 };
    let mid = (a + b) * 0.5;
    let room = b - a - 2.0 * TRIM;
    let half = ((room - 2.0) * 0.5).clamp(24.0, GRIP.0);
    let pair = |on: &Body, x: f32, w: f32| -> Option<[Option<Rect>; 2]> {
        let free = on.free(x, x + w);
        let (first, last) = (*free.first()?, *free.last()?);
        let (slide, slip) = (rect(x, first.0.ceil(), w, GRIP.1), rect(x, (last.1 - GRIP.1).floor(), w, GRIP.1));
        if endless {
            return Some([Some(slide), None]);
        }
        (slip.y >= slide.b()).then_some([Some(slide), Some(slip)])
    };
    let beside = |on: &Body, x: f32| -> Option<[Option<Rect>; 2]> {
        let last = *on.free(x, x + 2.0 * half + 2.0).last()?;
        let y = (last.1 - GRIP.1).floor();
        Some([Some(rect(x, y, half, GRIP.1)), Some(rect(x + half + 2.0, y, half, GRIP.1))])
    };
    // further and further from the middle
    let places = |wide: f32| {
        let (lo, hi) = (a + TRIM, b - TRIM - wide);
        (0..12).flat_map(move |n| [1.0, -1.0].map(move |s| (mid - wide * 0.5 + s * 16.0 * n as f32).round())).filter(move |x| *x >= lo - 1.0 && *x <= hi + 1.0)
    };
    let one_above_the_other = |on: &Body, near: bool| places(GRIP.0).take(if near { 1 } else { 24 }).find_map(|x| pair(on, x, GRIP.0));
    let find = |on: &Body| {
        one_above_the_other(on, true)
            .or_else(|| if endless { None } else { places(2.0 * half + 2.0).take(1).find_map(|x| beside(on, x)) })
            .or_else(|| one_above_the_other(on, false))
            .or_else(|| if endless { None } else { places(2.0 * half + 2.0).find_map(|x| beside(on, x)) })
    };
    // a place of its own between the line and them; where there is none, as far as it goes
    if let Some(g) = find(&on) {
        return g;
    }
    on.keep = LINE;
    find(&on)
        // one of them at least
        .or_else(|| places(half).find_map(|x| Some([Some(rect(x, (on.free(x, x + half).last()?.1 - GRIP.1).floor(), half, GRIP.1)), None])))
        .unwrap_or([None; 2])
}
/// The grip that a point means: it is in it, or between it and a line, nearer to the grip, with no room for anything else in between.
pub fn grip(grips: [Option<Rect>; 2], p: Vec2, line: Option<f32>) -> Option<usize> {
    let near = (0..2).filter_map(|i| Some((i, off(grips[i]?, p)))).min_by(|a, b| a.1.total_cmp(&b.1))?;
    let (i, d) = near;
    // what lies between the two belongs to the nearer one, when it is less than a place of its own
    let gap = match grips {
        [Some(a), Some(b)] => (b.y - a.b()).max(b.x - a.r()),
        _ => 0.0,
    };
    let between = if gap < BETWEEN + 2.0 && d <= gap * 0.5 { grips.iter().flatten().all(|g| off(*g, p) <= gap) } else { false };
    match line {
        _ if d <= 1.0 || between => Some(i),
        Some(x) if x > LINE && x - LINE + d < BETWEEN && d < x - LINE => Some(i),
        _ => None,
    }
}
/// A point beside the line, between it and a grip, with no room for anything else in between, and nearer to the line.
pub fn beside(grips: [Option<Rect>; 2], p: Vec2, line: f32) -> bool {
    let d = grips.iter().flatten().map(|g| off(*g, p)).fold(f32::MAX, f32::min);
    line - LINE + d < BETWEEN && line - LINE <= d
}
