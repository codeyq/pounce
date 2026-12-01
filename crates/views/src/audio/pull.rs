//! Lines of the dynamics graphs are pulled (C-49, G-20): the line follows the hand by the parameter that bends it there. They have no points, so
//! ⌥-click adds none. What cannot be pulled says why.
use super::dynamics::{Unit, level_text, transfer};
use super::eq_line::{REACH, nearest};
use super::*;
use crate::params::Params;
use pn_ui::prelude::*;

pub const STRINGS: &[Entry] = &[
    ("pull.gate_above", "Above the threshold the gate changes nothing", "高于阈值时噪声门不起作用"),
    ("pull.lim_below", "Below the ceiling the limiter changes nothing", "低于上限时限幅器不起作用"),
    ("pull.no_mix", "Mix is 0 %: the ratio changes nothing", "混合为 0 %：压缩比不起作用"),
    ("pull.history", "What ducking did in the last five seconds", "最近五秒的闪避量"),
];
/// How the hand changes the value.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum How {
    /// A line that stands upright.
    Across,
    Up,
    Down,
    /// A bend that lies on the diagonal.
    Along,
    /// The part above the threshold: the ratio that brings it to the hand.
    Ratio,
    Not(&'static str),
}
#[derive(Copy, Clone, Debug)]
pub struct Grip {
    pub param: &'static str,
    pub how: How,
    /// Where the line is.
    pub at: Vec2,
    off: f32,
}
#[derive(Clone)]
struct Live {
    grip: Grip,
    origin: Vec2,
    travel: grammar::Travel,
    v0: f32,
    /// Input level of the press, level of the line there.
    x: f32,
    y: f32,
    /// Units per point, frozen for the drag (G-19).
    per: Vec2,
    last: Option<f32>,
}
fn grip(param: &'static str, how: How, line: &[Vec2], p: Vec2) -> Option<Grip> {
    nearest(line, p).filter(|x| x.0 <= REACH).map(|(off, at)| Grip { param, how, at, off })
}
/// The drawn line of a transfer graph under the pointer. Where two lie on each other the first one is taken.
pub fn under(g: Rect, u: Unit, v: &dyn Fn(&str) -> f32, p: Vec2) -> Option<Grip> {
    let (lo, pt) = (u.lo(), |g: Rect, x: f32, y: f32| u.at(g, x, y));
    let upright = |x: f32| [vec2(pt(g, x, 0.0).x, g.y), vec2(pt(g, x, 0.0).x, g.b())];
    let part = |a: f32, b: f32| -> Vec<Vec2> {
        let n = 48;
        (0..=n).map(|i| a + (b - a) * i as f32 / n as f32).map(|x| pt(g, x, transfer(u, x, v))).collect()
    };
    let all: Vec<Option<Grip>> = match u {
        Unit::Gate => {
            let (th, range) = (v("gate_threshold"), v("gate_range"));
            let floor = [pt(g, lo, th - range), pt(g, th, th - range)];
            vec![
                grip("gate_range", How::Down, &part(lo, th - 0.01), p),
                grip("gate_range", How::Down, &floor, p),
                grip("gate_threshold", How::Across, &upright(th), p),
                grip("", How::Not("pull.gate_above"), &part(th, 0.0), p),
            ]
        }
        Unit::Compressor => {
            let th = v("comp_threshold");
            let room = (v("comp_knee") * 0.5).min(6.0).max(8.0 * -lo / g.w);
            let ratio = if v("comp_mix") > 0.0 { How::Ratio } else { How::Not("pull.no_mix") };
            let mut all = vec![
                grip("comp_threshold", How::Along, &part((th - room).max(lo), (th + room).min(0.0)), p),
                grip("comp_threshold", How::Across, &upright(th), p),
            ];
            if th + room < 0.0 {
                all.push(grip("comp_ratio", ratio, &part(th + room, 0.0), p));
            }
            if th - room > lo {
                all.push(grip("comp_makeup", How::Up, &part(lo, th - room), p));
            }
            all
        }
        Unit::Limiter => {
            let c = v("lim_ceiling");
            let level = [pt(g, lo, c), pt(g, 0.0, c)];
            vec![
                grip("lim_ceiling", How::Up, &level, p),
                grip("lim_ceiling", How::Across, &upright(c), p),
                grip("", How::Not("pull.lim_below"), &part(lo, c), p),
            ]
        }
    };
    all.into_iter().flatten().reduce(|a, b| if b.off < a.off - 0.01 { b } else { a })
}
/// Ratio of the compressor whose curve has the level `y` at the input level `x`.
pub fn ratio_at(x: f32, y: f32, max: f32, v: &dyn Fn(&str) -> f32) -> f32 {
    let at = |r: f32| transfer(Unit::Compressor, x, &|k| if k == "comp_ratio" { r } else { v(k) });
    let (mut lo, mut hi) = (1.0f32, max);
    if at(lo) <= y {
        return lo;
    }
    if at(hi) >= y {
        return hi;
    }
    for _ in 0..40 {
        let m = (lo + hi) * 0.5;
        if at(m) > y { lo = m } else { hi = m }
    }
    (lo + hi) * 0.5
}
/// The lines of a transfer graph.
pub fn graph(ui: &mut Ui, g: Rect, u: Unit, p: &Params, v: &dyn Fn(&str) -> f32, acts: &mut Vec<(&'static str, ParamAct)>) {
    let found = ui.over_free(g).then(|| under(g, u, v, ui.input.mouse)).flatten();
    let lo = u.lo();
    let per = vec2(-lo / g.w, -lo / g.h);
    let level = |q: Vec2| {
        let x = lo + (q.x - g.x) * per.x;
        (x, transfer(u, x, v))
    };
    lines(ui, found, p, per, &level, &|l, max| ratio_at(l.x, l.y - l.travel.total.y * l.per.y, max, v), acts);
}
/// The line of the amount of ducking; the history is what was measured. `y` of a level, `per` dB a point.
pub fn duck(ui: &mut Ui, g: Rect, p: &Params, amount_y: f32, history: &[Vec2], per: f32, acts: &mut Vec<(&'static str, ParamAct)>) {
    let at = ui.input.mouse;
    let found = ui.over_free(g).then(|| [grip("duck_amount", How::Down, &[vec2(g.x, amount_y), vec2(g.r(), amount_y)], at), grip("", How::Not("pull.history"), history, at)]).and_then(|x| {
        x.into_iter().flatten().reduce(|a, b| if b.off < a.off - 0.01 { b } else { a })
    });
    lines(ui, found, p, vec2(0.0, per), &|_| (0.0, 0.0), &|_, _| 0.0, acts);
}
fn state(ui: &mut Ui) -> pn_ui::prelude::Id {
    ui.id_of("pulled")
}
/// Units per point of the drag in progress.
pub fn frozen(ui: &mut Ui) -> Option<f32> {
    let id = state(ui);
    ui.state::<Option<Live>>(id).as_ref().map(|l| l.per.y)
}
fn lines(ui: &mut Ui, found: Option<Grip>, p: &Params, per: Vec2, level: &dyn Fn(Vec2) -> (f32, f32), ratio: &dyn Fn(&Live, f32) -> f32, acts: &mut Vec<(&'static str, ParamAct)>) {
    let key = state(ui);
    let live = ui.state::<Option<Live>>(key).clone();
    let Some(gr) = live.as_ref().map(|l| l.grip).or(found) else { return };
    let c = live.as_ref().map_or(ui.input.mouse, |l| l.origin);
    let hit = rect(c.x - 8.0, c.y - 8.0, 16.0, 16.0);
    if let How::Not(why) = gr.how {
        let id = ui.id_of("still");
        let o = ui.interact(hit, id, Sense::CLICK | Sense::DRAG);
        let why = tr(why).text;
        if o.hovered || o.held {
            ui.cursor(Cursor::NotAllowed);
            ui.set_hint(why);
        }
        if o.pressed || o.held || o.dragging {
            ui.drag_plate(why, true);
        }
        let held = o.held || o.dragging;
        *ui.state::<Option<Live>>(key) = held.then(|| live.unwrap_or(Live { grip: gr, origin: ui.input.mouse, travel: Default::default(), v0: 0.0, x: 0.0, y: 0.0, per, last: None }));
        return;
    }
    let Some(i) = p.index(gr.param) else { return };
    let (d, v) = (p.desc(i), p.value(i));
    let out = ui.scope("line", |ui| {
        ui.param_fleeting(hit, &d, &v, |ui, c| {
            let id = ui.id_of("pull");
            let o = ui.interact(hit, id, Sense::CLICK | Sense::DRAG);
            c.take(ui, &o);
            let o = o.cursor(
                ui,
                match gr.how {
                    How::Across => Cursor::ResizeH,
                    How::Along => Cursor::Crosshair,
                    _ => Cursor::ResizeV,
                },
            );
            let mut live = live;
            if live.is_none() && o.hovered && !o.held {
                ui.draw.circle_bordered(gr.at, 3.5, Color::CLEAR, 1.0, ui.theme.text_1);
            }
            if o.pressed && o.button == MouseButton::Left && !o.unavailable {
                let (x, y) = level(ui.input.mouse);
                live = Some(Live { grip: gr, origin: ui.input.mouse, travel: Default::default(), v0: v.v[0], x, y, per, last: None });
            }
            let Some(mut l) = live else { return };
            let set = |c: &mut ParamCtx, x: f32, phase: EditPhase| c.acts.push(ParamAct::Set { v: [x, 0.0, 0.0, 0.0], comps: 1, delta: None, phase });
            let mut keep = true;
            if (o.held || o.dragging || o.released) && ui.input.take(Mods::NONE, Key::Escape) {
                ui.release();
                ui.relayout();
                if l.last.is_some() {
                    set(c, l.v0, EditPhase::Cancel);
                }
                keep = false;
            } else if o.drag_ended || (!o.held && !o.dragging && !o.pressed) {
                if let Some(x) = l.last {
                    set(c, x, EditPhase::End);
                }
                keep = false;
            } else if o.dragging && o.button == MouseButton::Left && !(l.last.is_none() && grammar::makes_copy(ui.input.mods)) {
                let m = ui.input.mods;
                l.travel.add(if o.drag_started { o.total } else { o.delta }, m);
                let t = vec2(l.travel.total.x * l.per.x, -l.travel.total.y * l.per.y);
                let mut x = match gr.how {
                    How::Across => l.v0 + t.x,
                    How::Up => l.v0 + t.y,
                    How::Down => l.v0 - t.y,
                    How::Along => l.v0 + (t.x + t.y) * 0.5,
                    How::Ratio => ratio(&l, d.max),
                    How::Not(_) => l.v0,
                };
                if grammar::stepped(m) {
                    x = if gr.how == How::Ratio { x.round() } else { grammar::Steps::Decibel.land(x) };
                }
                let x = ((x * 100.0).round() / 100.0).clamp(d.min, d.max);
                if l.last != Some(x) {
                    set(c, x, if l.last.is_none() { EditPhase::Begin } else { EditPhase::Change });
                    l.last = Some(x);
                }
                ui.drag_plate(&format!("{} {} {}", d.name, level_text(x, 1), d.unit), false);
            }
            *ui.state::<Option<Live>>(key) = keep.then_some(l);
        })
    });
    acts.extend(out.into_iter().map(|a| (gr.param, a)));
}
