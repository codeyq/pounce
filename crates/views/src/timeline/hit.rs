//! What is under the pointer (GT-4, 2.18): the thing, and which of its handles.
use super::clip::Cx;
use super::geom::{Lane, Parts};
use super::lines;
use super::near::{self, TRIM};
use super::prelude::*;
use super::trans::Trans;

/// Held keys that change what a press does (GT-5).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Quasi {
    pub blade: bool,
    pub ripple: bool,
    pub slip: bool,
    pub slide: bool,
    /// A range of time is chosen, whatever is pressed.
    pub range: bool,
    /// Sound: the upper half of a clip chooses a range, the lower half is the pointer's.
    pub focus: bool,
}
impl Quasi {
    pub fn now(ui: &Ui) -> Quasi {
        Quasi { blade: ui.quasimode("cut.split"), ripple: ui.quasimode("trim.ripple"), slip: ui.quasimode("trim.slip"), slide: ui.quasimode("trim.slide"), range: ui.quasimode("range.pick"), focus: ui.quasimode("range.focus") }
    }
}
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Part {
    /// Away from every handle: moves the clip.
    Body,
    Trim {
        edge: Edge,
        ripple: bool,
    },
    /// The cut with the touching neighbour.
    Roll,
    Slip,
    Slide,
    Fade {
        out: bool,
    },
    /// The drawn curve of a fade: along its length, upright its bend.
    FadeLine {
        out: bool,
    },
    /// Gain, opacity or the subject's line.
    Line,
    /// Keyframe on the line.
    Key(usize),
    /// Boundary at the end of a stretch of the speed lane.
    Speed(usize),
    /// A stretch of the speed lane away from its boundaries: it is not pulled, its boundaries are.
    SpeedLane,
    TransBody,
    TransFrom,
    TransTo,
    Marker(Id),
    /// A warp marker of a clip of sound, where it stands on the timeline.
    Warp(Time),
}
#[derive(Clone, Debug)]
pub struct Hit {
    pub lane: usize,
    pub track: Id,
    pub clip: Id,
    /// Roll: the clip on the left of the cut.
    pub left: Id,
    pub part: Part,
    /// The transition of `Trans…`.
    pub trans: Option<Trans>,
    pub r: Rect,
    pub parts: Parts,
    /// Frame under the pointer.
    pub t: Time,
}
#[derive(Clone, Debug, Default)]
pub enum Place {
    Clip(Box<Hit>),
    /// Empty part of a lane; `to` is missing behind the last clip.
    Gap {
        lane: usize,
        from: Time,
        to: Option<Time>,
        t: Time,
    },
    /// Automation lane of a track.
    Auto {
        lane: usize,
        /// Index in the lane's list.
        row: usize,
        key: Option<usize>,
        on_line: bool,
        t: Time,
    },
    /// Above the top track, below the last one.
    Above,
    Below,
    #[default]
    None,
}
impl Place {
    pub fn clip(&self) -> Option<&Hit> {
        match self {
            Place::Clip(h) => Some(h),
            _ => None,
        }
    }
    pub fn time(&self) -> Option<Time> {
        match self {
            Place::Clip(h) => Some(h.t),
            Place::Gap { t, .. } | Place::Auto { t, .. } => Some(*t),
            _ => None,
        }
    }
}
pub const ROLL: f32 = 3.0;
/// Below this width handles lie outside of a selected clip.
const NARROW: f32 = 24.0;
pub const GRIP: (f32, f32) = (28.0, 12.0);
/// Clips from this width on have grips.
pub const GRIP_MIN: f32 = 72.0;

/// Where a clip is slid and slipped, in its visible part (`near::grips`).
pub fn grips(cx: &Cx, l: &Lane, c: &Clip, r: Rect, body: Rect) -> [Option<Rect>; 2] {
    near::grips(cx, l, c, r, body, !c.has_source() || pn_model::edit::handle_tail(cx.p, c) == Time::MAX)
}
/// Boundaries of the speed lane: (which, x, percent of the stretch before it). The last one is the end of the clip; those of stretches that were trimmed away
/// are none.
pub fn speed_marks(cx: &Cx, c: &Clip) -> Vec<(usize, f32, f64)> {
    let ax = &cx.g.ax;
    if c.remap.len() < 2 {
        return vec![(0, ax.x(c.end()), if c.reverse { -c.speed } else { c.speed })];
    }
    let all = c.remap.windows(2).enumerate().map(|(n, w)| (n, c.start + (w[1].t - c.key_origin), (w[1].src - w[0].src).0 as f64 / (w[1].t - w[0].t).0.max(1) as f64));
    all.filter(|m| m.1 > c.start).map(|(n, t, k)| (n, ax.x(t.min(c.end())), k)).collect()
}
/// The boundary of the speed lane at x: they are drawn 3 pt wide and are taken 3 pt more on both sides.
fn boundary(cx: &Cx, c: &Clip, x: f32) -> Option<usize> {
    let near = speed_marks(cx, c).into_iter().map(|m| (m.0, (m.1 - 1.5 - x).abs())).filter(|m| m.1 <= 4.5);
    near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|m| m.0)
}
pub fn at(cx: &Cx, p: Vec2, q: Quasi) -> Place {
    let g = cx.g;
    let Some(li) = g.lane_at(p) else {
        for (li, l) in g.lanes.iter().enumerate() {
            for (row, (param, r)) in l.auto.iter().enumerate() {
                if r.contains(p) && g.part(l.kind).contains(p) {
                    return auto(cx, li, l, row, *param, *r, p);
                }
            }
        }
        return if g.video.contains(p) && p.y < g.top {
            Place::Above
        } else if g.audio.contains(p) && p.y >= g.bottom {
            Place::Below
        } else {
            Place::None
        };
    };
    let l = &g.lanes[li];
    let t = g.ax.time_at(p.x);
    if p.x < g.video.x || p.x >= g.video.r() {
        return Place::None;
    }
    if let Some(h) = on_clip(cx, li, l, p, q, t) {
        return Place::Clip(Box::new(h));
    }
    let i = l.track.lower_bound(t);
    let from = if i == 0 { Time::ZERO } else { l.track.clips[i - 1].end() };
    Place::Gap { lane: li, from, to: l.track.clips.get(i).map(|c| c.start), t }
}
/// The edge of a chosen gap under the pointer (true: where it begins), inside of it: outside is the clip's own edge.
pub fn gap_edge(cx: &Cx, place: &Place, p: Vec2) -> Option<(pn_model::edit::Gap, bool)> {
    let Place::Gap { lane, t, .. } = place else { return None };
    let l = cx.g.lanes.get(*lane).filter(|l| !l.track.locked)?;
    let gap = crate::verbs::gap::chosen(cx.s).into_iter().find(|x| x.track == l.id && x.from <= *t && *t < x.to)?;
    let r = cx.g.span(l.r, gap.from, gap.to);
    if r.w < NARROW {
        return None;
    }
    let (a, b) = (p.x - r.x, r.r() - p.x);
    (a.min(b) <= TRIM).then_some((gap, a < b))
}
fn auto(cx: &Cx, li: usize, l: &Lane, row: usize, param: usize, r: Rect, p: Vec2) -> Place {
    let k = lines::of_track(l, &l.track, param, r, cx.seq.duration().max(Time::SECOND));
    let t = cx.g.ax.time_at(p.x);
    let key = k.keys().iter().position(|q| {
        let a = k.key_pos(&cx.g.ax, q);
        (a.x - p.x).abs() <= 5.5 && (a.y - p.y).abs() <= 5.5
    });
    let on_line = (k.y(k.value(Time((cx.g.ax.frame_at(p.x) * cx.g.ax.fd) as i64))) - p.y).abs() <= 4.0;
    Place::Auto { lane: li, row, key, on_line, t }
}
fn on_clip(cx: &Cx, li: usize, l: &Lane, p: Vec2, q: Quasi, t: Time) -> Option<Hit> {
    let ax = &cx.g.ax;
    let clips = &l.track.clips;
    let exact = Time((ax.frame_at(p.x) * ax.fd) as i64);
    let i = l.track.lower_bound(exact);
    let span = |k: usize| cx.g.span(l.r, clips[k].start, clips[k].end());
    let parts = |k: usize| Parts::of(span(k), cx.speed.contains(&clips[k].id));
    let mk = |k: usize, part: Part, left: Id, trans: Option<Trans>| Hit { lane: li, track: l.id, clip: clips[k].id, left, part, trans, r: span(k), parts: parts(k), t };
    let near = i.saturating_sub(1)..(i + 2).min(clips.len());
    let inside = clips.get(i).filter(|c| c.start <= exact).map(|_| i);
    let any = q.blade || q.slip || q.slide;
    if any {
        let k = inside?;
        return Some(mk(k, if q.slip { Part::Slip } else if q.slide { Part::Slide } else { Part::Body }, 0, None));
    }
    let strip = Parts::of(l.r, false).strip;
    let on_strip = strip.h > 0.0 && p.y < strip.b();
    // the line of the value of the clip under the pointer answers where it is drawn; beside it the nearer thing does (G-20)
    let value = inside.and_then(|k| near::line(cx, l, &clips[k], span(k), parts(k).body, p, near::LINE));
    let nearer = |d: f32| value.is_some_and(|v| v <= d);
    // the last boundary of a speed lane is taken from behind the end of its clip too
    for k in near.clone() {
        let ps = parts(k).speed;
        if ps.h > 0.0 && p.y >= ps.y && p.y < ps.b() && !ps.contains(p) {
            if let Some(n) = boundary(cx, &clips[k], p.x).filter(|n| speed_marks(cx, &clips[k]).iter().all(|m| m.0 != *n || !nearer((m.1 - p.x).abs()))) {
                return Some(mk(k, Part::Speed(n), 0, None));
            }
        }
    }
    // keyframes, fade ears, clip markers of the clip under the pointer
    if let Some(k) = inside {
        let (c, r, ps) = (&clips[k], span(k), parts(k));
        if r.w >= 24.0 {
            if let Some(line) = lines::of(cx.s, cx.seq, l, c, ps.body) {
                let key = line.keys().iter().position(|q| {
                    let a = line.key_pos(ax, q);
                    (a.x - p.x).abs() <= 5.5 && (a.y - p.y).abs() <= 5.5
                });
                if let Some(n) = key {
                    return Some(mk(k, Part::Key(n), 0, None));
                }
            }
        }
        if r.w >= 48.0 && ps.body.h >= 14.0 && l.kind != TrackKind::Subtitle {
            for out in [false, true] {
                if near::ear(lines::ear(cx.g, c, ps.body, out), out, p, value) {
                    return Some(mk(k, Part::Fade { out }, 0, None));
                }
            }
        }
        if ps.speed.h > 0.0 && ps.speed.contains(p) {
            return Some(mk(k, boundary(cx, c, p.x).map_or(Part::SpeedLane, Part::Speed), 0, None));
        }
        for (t, _) in pn_model::edit::warp::markers(c) {
            if l.kind == TrackKind::Audio && (ax.x(t) - p.x).abs() <= 5.0 && p.y >= ps.body.b() - super::clip::WARP - 2.0 && ps.body.contains(p) {
                return Some(mk(k, Part::Warp(t), 0, None));
            }
        }
        for m in super::clip::marks(ax, c) {
            let x = ax.x(c.start + (m.t - c.key_origin));
            if near::marker(x, ps.body, p, value) {
                return Some(mk(k, Part::Marker(m.id), 0, None));
            }
        }
    }
    // transitions
    let mut over = None;
    if !on_strip {
        for k in near.clone() {
            for e in [Edge::Head, Edge::Tail] {
                let Some(x) = Trans::of(cx.p, &l.track, k, e) else { continue };
                let r = x.rect(cx.g, l);
                if p.x < r.x - 3.0 || p.x > r.r() + 3.0 {
                    continue;
                }
                if r.w >= 18.0 && (p.x - r.x).abs() <= 5.0 && !nearer((p.x - r.x).abs()) && (x.joined || e == Edge::Tail) {
                    return Some(mk(k, Part::TransFrom, 0, Some(x)));
                }
                if r.w >= 18.0 && (p.x - r.r()).abs() <= 5.0 && !nearer((p.x - r.r()).abs()) && (x.joined || e == Edge::Head) {
                    return Some(mk(k, Part::TransTo, 0, Some(x)));
                }
                if p.x >= r.x && p.x <= r.r() {
                    over = Some((k, x));
                }
            }
        }
    }
    // edges
    let edge = |k: usize, e: Edge| mk(k, Part::Trim { edge: e, ripple: q.ripple || on_strip }, 0, None);
    // the curve of a fade is a line like that of the value
    let fade = inside.filter(|_| over.is_none()).and_then(|k| lines::fade_near(cx.g, l, &clips[k], span(k), parts(k).body, p));
    let nearer = |d: f32| value.is_some_and(|v| v <= d) || fade.is_some_and(|f| f.1 <= d);
    if over.is_none() {
        // handles outside of narrow selected clips: brackets, 5 pt wide
        for k in near.clone() {
            let r = span(k);
            if r.w < NARROW && cx.selected(clips[k].id) {
                if p.x >= r.x - TRIM && p.x < r.x && !nearer((r.x - 4.5 - p.x).abs()) {
                    return Some(edge(k, Edge::Head));
                }
                if p.x > r.r() && p.x <= r.r() + TRIM && !nearer((r.r() + 4.5 - p.x).abs()) {
                    return Some(edge(k, Edge::Tail));
                }
            }
        }
        if let Some(k) = inside {
            let r = span(k);
            let (roll, trim) = (ROLL.min(r.w * 0.25), TRIM.min(r.w * 0.25));
            let (d0, d1) = (p.x - r.x, r.r() - p.x);
            let (prev, next) = (l.track.adjacent_prev(k).map(|c| c.id), l.track.adjacent_next(k).map(|c| c.id));
            if d0 <= roll && d0 <= d1 && !q.ripple && !nearer(d0) {
                if let Some(left) = prev {
                    return Some(mk(k, Part::Roll, left, None));
                }
            }
            if d1 <= roll && !q.ripple && !nearer(d1) {
                if next.is_some() {
                    return Some(Hit { part: Part::Roll, left: clips[k].id, ..mk(k + 1, Part::Roll, 0, None) });
                }
            }
            if d0 <= trim && d0 <= d1 && !nearer(d0) {
                return Some(edge(k, Edge::Head));
            }
            if d1 <= trim && !nearer(d1) {
                return Some(edge(k, Edge::Tail));
            }
        } else {
            if let Some(k) = i.checked_sub(1).filter(|k| *k < clips.len() && p.x - span(*k).r() <= ROLL) {
                return Some(edge(k, Edge::Tail));
            }
            if i < clips.len() && span(i).x - p.x <= ROLL {
                return Some(edge(i, Edge::Head));
            }
        }
    }
    let k = match (inside, &over) {
        (Some(k), _) => k,
        (None, Some((k, _))) => *k,
        _ => return None,
    };
    let (c, r, ps) = (&clips[k], span(k), parts(k));
    if inside.is_some() {
        // the curve of a fade, and the line of a value: the nearer one
        if value.is_some_and(|d| fade.is_none_or(|f| d <= f.1)) {
            return Some(mk(k, Part::Line, 0, None));
        }
        if let Some((out, _)) = fade {
            return Some(mk(k, Part::FadeLine { out }, 0, None));
        }
        if over.is_none() && ps.body.contains(p) {
            let g = grips(cx, l, c, r, ps.body);
            let far = near::line(cx, l, c, r, ps.body, p, near::LINE + 6.0);
            if let Some(i) = near::grip(g, p, far) {
                return Some(mk(k, [Part::Slide, Part::Slip][i], 0, None));
            }
            if far.is_some_and(|d| near::beside(g, p, d)) {
                return Some(mk(k, Part::Line, 0, None));
            }
        }
    }
    if let Some((k, x)) = over {
        return Some(mk(k, Part::TransBody, 0, Some(x)));
    }
    Some(mk(k, Part::Body, 0, None))
}
/// Cursor of a handle (6.10).
pub fn cursor(p: &Part, q: Quasi, locked: bool) -> Option<Cursor> {
    if locked {
        return Some(Cursor::NotAllowed);
    }
    if q.blade {
        return Some(Cursor::Icon("blade", 12.0, 12.0));
    }
    Some(match p {
        Part::Body => return None,
        Part::Trim { edge: Edge::Head, ripple: true } => Cursor::Icon("ripple", 8.25, 12.0),
        Part::Trim { edge: Edge::Tail, ripple: true } => Cursor::Icon("ripple_in", 15.75, 12.0),
        Part::Trim { .. } => Cursor::Icon("trim", 12.0, 12.0),
        Part::Roll => Cursor::Icon("roll", 12.0, 12.0),
        Part::Slip => Cursor::Icon("slip", 12.0, 12.0),
        Part::Slide => Cursor::Icon("slide", 12.0, 12.0),
        Part::FadeLine { .. } => Cursor::Crosshair,
        Part::Fade { out: false } => Cursor::Icon("fade_in", 3.0, 19.5),
        Part::Fade { out: true } => Cursor::Icon("fade_out", 21.0, 19.5),
        Part::Line => Cursor::ResizeV,
        Part::Key(_) => Cursor::Pointer,
        Part::Speed(_) => Cursor::Icon("rate_stretch", 12.0, 12.0),
        Part::SpeedLane => return None,
        Part::TransFrom | Part::TransTo => Cursor::Icon("trim", 12.0, 12.0),
        Part::TransBody => Cursor::Icon("roll", 12.0, 12.0),
        Part::Marker(_) => Cursor::Pointer,
        Part::Warp(_) => Cursor::Icon("rate_stretch", 12.0, 12.0),
    })
}
