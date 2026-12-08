//! What a replay draws over the window: the rest of it darker, what is pressed lit, the card beside it that says what to do, the pointer, the strip with what moves it, the list of
//! the steps, the card at the end.
use super::lesson::Act;
use super::plan;
use super::{Ghost, Phase, Replay, SPEEDS, STRIP};
use crate::layout::PanelId;
use crate::shell::Shell;
use crate::win::Pop;
use pn_commands::replay::Fate;
use pn_ui::i18n::{tr, trf};
use pn_ui::prelude::*;

pub(super) fn all(r: &mut Replay, sh: &mut Shell, ui: &mut Ui) {
    let full = ui.screen();
    let mut window = full;
    let strip = window.cut_b(STRIP);
    let watch = !r.follow;
    ui.above_world(strip, watch, |ui| {
        ui.push_scope_id(Id::new("replay"), "replay");
        if watch {
            let id = ui.make_id("window");
            let o = ui.interact(window, id, Sense::CLICK);
            if o.clicked {
                // whoever presses what is lit goes on
                let on = r.phase == Phase::Stand && r.aim.is_some_and(|a| grown(a, 6.0).contains(ui.input.mouse));
                if on && !r.list {
                    r.next()
                }
                r.list = false
            }
        }
        ui.draw.push_clip(window);
        let lit = marks(r, ui, window);
        if r.phase != Phase::End && r.phase != Phase::Wait {
            pointer(r, ui);
        }
        ui.draw.pop_clip();
        match r.phase {
            Phase::End => end(r, ui, window),
            Phase::Set => {}
            _ => card(r, ui, window, lit),
        }
        bar(r, sh, ui, strip);
        if r.list {
            list(r, ui, window);
        }
        ui.pop_scope();
    });
}
/// What lies over the dark is light, whatever the theme is.
fn bright(ui: &Ui) -> Color {
    if !ui.theme.opts.light { ui.theme.accent } else { pn_ui::theme::LIT }
}
fn grown(r: Rect, n: f32) -> Rect {
    rect(r.x - n, r.y - n, r.w + 2.0 * n, r.h + 2.0 * n)
}
fn between(a: Rect, b: Rect, k: f32) -> Rect {
    let f = |a: f32, b: f32| a + (b - a) * k;
    rect(f(a.x, b.x), f(a.y, b.y), f(a.w, b.w), f(a.h, b.h))
}
fn both(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    rect(x, y, a.r().max(b.r()) - x, a.b().max(b.b()) - y)
}
/// `r` without `hole`, in pieces.
fn cut(r: Rect, hole: Rect, out: &mut Vec<Rect>) {
    let h = hole.intersect(&r);
    if h.w <= 0.0 || h.h <= 0.0 {
        return out.push(r);
    }
    for s in [rect(r.x, r.y, r.w, h.y - r.y), rect(r.x, h.b(), r.w, r.b() - h.b()), rect(r.x, h.y, h.x - r.x, h.h), rect(h.r(), h.y, r.r() - h.r(), h.h)] {
        if s.w > 0.0 && s.h > 0.0 {
            out.push(s)
        }
    }
}
/// A control with its name beside it.
fn row(r: &Replay, ui: &Ui, a: Rect) -> Rect {
    // (of several numbers in a row one is lit, and not the row)
    let set = !r.single && matches!(r.now().map(|m| &m.act), Some(Act::Set(_) | Act::Develop(_) | Act::Pick { .. }));
    let has = |n: &&Node| n.role == Role::Group && n.rect.contains(vec2(a.cx(), a.cy())) && n.rect.h <= a.h + 12.0 && n.rect.w <= 420.0 && n.visible.w > 0.0;
    // (a row of several values is none of one)
    let others = |g: &&Node| !r.at_addr.is_empty() && ui.tree().nodes.iter().any(|n| matches!(n.role, Role::Number | Role::Slider | Role::Knob | Role::Dropdown) && !n.addr.is_empty() && n.addr != r.at_addr && n.visible.w > 0.0 && g.rect.contains(n.visible.center()));
    ui.tree().nodes.iter().filter(|_| set).filter(has).filter(|g| !others(g)).map(|n| n.visible).min_by(|x, y| (x.w * x.h).total_cmp(&(y.w * y.h))).map_or(a, |n| both(n, a))
}
/// What is pressed is lit and the rest is darker; what is dragged shows where to. Gives what the card keeps clear of.
fn marks(r: &Replay, ui: &mut Ui, window: Rect) -> Option<Rect> {
    let lit_ink = bright(ui);
    let drag = r.pulled(ui).filter(|_| matches!(r.phase, Phase::Go | Phase::Stand | Phase::Press | Phase::Run | Phase::Wait));
    let lit = match &drag {
        Some(p) => Some(p.lit),
        None => r.aim.map(|a| row(r, ui, a)),
    }
    // (what is only shown asks nobody to press anything)
    .filter(|_| !r.now().is_some_and(|m| m.told || matches!(m.act, Act::Whole | Act::Others(_))))
    .map(|a| grown(a, 5.0).intersect(&window));
    let picture = r.inner.as_ref().and_then(|i| i.s.win.rect_of(PanelId::Viewer));
    // the picture is seen wherever it changes
    let seen = match r.now().map(|m| &m.act) {
        Some(Act::Set(_) | Act::Develop(_) | Act::Pick { .. } | Act::Invert(_) | Act::Drag(_) | Act::Look(_) | Act::Item(_) | Act::Press(_) | Act::At(_) | Act::Type(..) | Act::Spot(_) | Act::Stroke(_) | Act::Draw(_) | Act::Crop(..) | Act::Outline(_) | Act::Take(..) | Act::Onto(_) | Act::Others(_) | Act::Key(_) | Act::Whole) => matches!(r.phase, Phase::Run | Phase::Rest | Phase::Wait) || drag.is_some(),
        _ => false,
    } || r.before || r.phase == Phase::End;
    let dark = match r.phase {
        Phase::Rest => 0.3,
        Phase::Wait => 0.4,
        _ => 0.62,
    };
    let mut left = vec![window];
    let on = |x: &Rect| r.phase != Phase::Set && r.phase != Phase::End && x.w > 0.0;
    let holes: Vec<Rect> = [lit.filter(on), picture.filter(|_| seen)].into_iter().flatten().chain(r.others(ui).into_iter().filter(on)).collect();
    for h in holes {
        let mut v = vec![];
        left.iter().for_each(|x| cut(*x, h, &mut v));
        left = v
    }
    if r.phase != Phase::End || !r.before {
        left.iter().for_each(|x| ui.draw.rect(*x, veil(dark)));
    }
    if matches!(r.phase, Phase::Set | Phase::End) {
        return None;
    }
    let Some(a) = lit else { return None };
    if r.phase == Phase::Rest {
        return Some(a);
    }
    // it breathes
    let k = if ui.reduced_motion() || r.phase != Phase::Stand && r.phase != Phase::Wait { 0.0 } else { ((ui.time() % 1.3) / 1.3) as f32 };
    if k > 0.0 && drag.is_none() {
        ui.draw.push_alpha((1.0 - k) * 0.8);
        ui.draw.stroke(grown(a, 2.0 + 12.0 * k), R6, 2.0, lit_ink);
        ui.draw.pop_alpha();
    }
    if drag.is_none() {
        ui.draw.stroke(grown(a, 1.5), R6, 3.0, lit_ink);
    }
    // (everything that is clicked)
    for x in r.others(ui) {
        ui.draw.stroke(grown(x, 1.5), R6, 3.0, lit_ink)
    }
    ui.node(Id::NONE, "here", a, Role::Image, tr("replay.your_turn").text, |_| {});
    // what it will be like; where the hand begins, its way, where it ends
    if let Some(p) = &drag {
        match &p.ghost {
            Ghost::Round(x) => ellipse(ui, *x, lit_ink),
            Ghost::Box(x) => ui.draw.dashed_rect(*x, 2.5, lit_ink, 7.0, 5.0, 0.0),
            Ghost::Curve(v, own) => {
                ui.draw.polyline_ex(v, 2.5, &|_| lit_ink, false, Some((7.0, 5.0, 0.0)));
                own.iter().for_each(|p| ui.draw.ring(*p, 8.0, 2.5, lit_ink))
            }
            Ghost::Line(v, closed) => ui.draw.polyline_ex(v, 2.5, &|_| lit_ink, *closed, Some((7.0, 5.0, 0.0))),
        }
        if let (Some(first), [.., q, e]) = (p.way.first(), p.way.as_slice())
            && r.phase != Phase::Run
            && (*e - *first).len().max(p.way.windows(2).map(|w| (w[1] - w[0]).len()).sum()) > 14.0
        {
            let far = (*e - *q).len().max(0.01);
            let u = (*e - *q) * (1.0 / far);
            if p.way.len() == 2 {
                ui.draw.line(*q + u * 8.0, *e - u * 12.0, 3.0, lit_ink);
            }
            let n = vec2(-u.y, u.x);
            ui.draw.poly(&[*e, *e - u * 13.0 + n * 7.0, *e - u * 13.0 - n * 7.0], lit_ink, None);
            ui.draw.circle(*first, 5.0, lit_ink);
        }
    }
    // old and new, at the control
    if let Some(c) = r.card.as_ref().filter(|c| !c.numbers.is_empty() && drag.is_none()) {
        let w = ui.draw.text.width(&c.numbers, N13).ceil() + 20.0;
        let mut b = rect(a.cx() - w / 2.0, a.b() + 20.0, w, 26.0);
        if b.b() > window.b() - 4.0 || r.role == Some(Role::Wheel) {
            b.y = a.y - 8.0 - b.h
        }
        b.x = b.x.clamp(window.x + 4.0, (window.r() - w - 4.0).max(window.x + 4.0));
        ui.draw.rrect(b, R6, lit_ink);
        ui.draw.text_in(b, &c.numbers, N13.weight(600), pn_ui::theme::ON_LIT, Align::Center);
        return Some(both(a, b));
    }
    Some(a)
}
/// Where a round shape will be.
fn ellipse(ui: &mut Ui, r: Rect, c: Color) {
    let pts: Vec<Vec2> = (0..72).map(|i| (i as f32 / 72.0 * std::f32::consts::TAU).sin_cos()).map(|(s, k)| vec2(r.cx() + r.w / 2.0 * k, r.cy() + r.h / 2.0 * s)).collect();
    ui.draw.polyline_ex(&pts, 2.5, &|_| c, true, Some((7.0, 5.0, 0.0)));
}
/// The arrow, its tip at the place.
fn pointer(r: &Replay, ui: &mut Ui) {
    let shown = matches!(r.phase, Phase::Go | Phase::Stand | Phase::Press | Phase::Run) || r.phase == Phase::Rest && r.t < 0.4;
    if !shown || r.aim.is_none() || r.now().is_some_and(|m| m.told || m.act == Act::Whole) {
        return;
    }
    let (lit_ink, p) = (bright(ui), r.pointer);
    if r.down {
        let k = if r.phase == Phase::Press { (r.t / super::PRESS).min(1.0) } else { 1.0 };
        ui.draw.ring(p, 6.0 + 10.0 * k, 2.5, lit_ink);
    }
    const ARROW: [(f32, f32); 7] = [(0.0, 0.0), (0.0, 17.0), (4.0, 13.4), (7.0, 20.0), (10.2, 18.6), (7.3, 12.2), (12.6, 11.8)];
    let pts: Vec<Vec2> = ARROW.iter().map(|(x, y)| vec2(p.x + x * 1.5, p.y + y * 1.5)).collect();
    let low: Vec<Vec2> = pts.iter().map(|q| vec2(q.x + 1.0, q.y + 2.0)).collect();
    ui.draw.poly(&low, veil(0.45), None);
    ui.draw.poly(&pts, pn_ui::theme::ARROW.0, Some((1.4, pn_ui::theme::ARROW.1)));
    ui.node(Id::NONE, "pointer", rect(p.x, p.y, 19.0, 30.0), Role::Image, tr("replay.open").text, |_| {});
}
/// Where a card of this size stands: beside what is lit, with an arrow to it, inside of the window.
fn beside(a: Rect, (w, h): (f32, f32), window: Rect, keep: &[Rect]) -> (Rect, Option<[Vec2; 3]>) {
    const GAP: f32 = 22.0;
    let s = window.inset(12.0);
    let y = (a.cy() - h / 2.0).clamp(s.y, (s.b() - h).max(s.y));
    let x = (a.cx() - w / 2.0).clamp(s.x, (s.r() - w).max(s.x));
    let at = [rect(a.r() + GAP, y, w, h), rect(a.x - GAP - w, y, w, h), rect(x, a.y - GAP - h, w, h), rect(x, a.b() + GAP, w, h)];
    let fits = |r: &Rect| r.x >= s.x && r.r() <= s.r() && r.y >= s.y && r.b() <= s.b();
    let clear = |r: &Rect| keep.iter().all(|k| { let i = k.intersect(r); i.w <= 0.0 || i.h <= 0.0 });
    let i = (0..4).find(|i| fits(&at[*i]) && clear(&at[*i])).or_else(|| (0..4).find(|i| fits(&at[*i])));
    let Some(i) = i else {
        // (what is lit fills the window)
        return (rect(s.r() - w, s.b() - h, w, h), None);
    };
    let c = at[i];
    let (cy, cx) = (a.cy().clamp(c.y + 18.0, c.b() - 18.0), a.cx().clamp(c.x + 18.0, c.r() - 18.0));
    let tip = 6.0;
    let p = match i {
        0 => [vec2(a.r() + tip, a.cy()), vec2(c.x + 1.0, cy - 10.0), vec2(c.x + 1.0, cy + 10.0)],
        1 => [vec2(a.x - tip, a.cy()), vec2(c.r() - 1.0, cy + 10.0), vec2(c.r() - 1.0, cy - 10.0)],
        2 => [vec2(a.cx(), a.y - tip), vec2(cx + 10.0, c.b() - 1.0), vec2(cx - 10.0, c.b() - 1.0)],
        _ => [vec2(a.cx(), a.b() + tip), vec2(cx - 10.0, c.y + 1.0), vec2(cx + 10.0, c.y + 1.0)],
    };
    (c, Some(p))
}
/// What to do, in one sentence, beside where it is done.
fn card(r: &mut Replay, ui: &mut Ui, window: Rect, lit: Option<Rect>) {
    let t = ui.theme;
    let Some(c) = r.card.clone() else { return };
    const PAD: f32 = 16.0;
    const NO: f32 = 28.0;
    let w = 348f32.min(window.w - 24.0);
    let inner = w - 2.0 * PAD - NO - 12.0;
    // what stands in it
    let turn = r.follow && r.phase == Phase::Wait;
    let asked = (r.m == 0 && !r.asked.is_empty()).then(|| trf("replay.asked", &[("what", &short(&r.asked, 120))]));
    let (order, ink) = match () {
        _ if r.says.right => (tr("replay.right").text.to_string(), t.ok),
        _ if turn => (trf("replay.turn", &[("what", &c.order)]), t.text_1),
        _ => (c.order.clone(), t.text_1),
    };
    let (why, wink) = match &r.says.text {
        Some(d) if turn => (d.clone(), t.warn),
        _ if r.says.right => (String::new(), t.text_2),
        _ => (c.why.clone(), if c.told && r.step().is_some_and(|s| s.fate == Fate::Failed) { t.err } else { t.text_2 }),
    };
    let of = T15;
    let ah = asked.as_ref().map_or(0.0, |s| ui.draw.text.wrap_limited(s, T12, w - 2.0 * PAD, 3).height + 18.0);
    let oh = ui.draw.text.wrap_limited(&order, of, inner, 3).height;
    let how = if r.says.right { String::new() } else { c.how.clone() };
    // (words that are typed stand there to their end)
    let lines = if matches!(r.now().map(|m| &m.act), Some(Act::Type(..))) { 14 } else { 3 };
    let hh = if how.is_empty() { 0.0 } else { ui.draw.text.wrap_limited(&how, T12, inner, lines).height + 6.0 };
    let or = if r.says.right { String::new() } else { c.or.clone() };
    let orh = if or.is_empty() { 0.0 } else { ui.draw.text.wrap_limited(&or, T12, inner, 3).height + 6.0 };
    let kh = if c.key.is_some() && !r.says.right { 24.0 } else { 0.0 };
    let wh = if why.is_empty() { 0.0 } else { ui.draw.text.wrap_limited(&why, T12, inner, 4).height + 6.0 };
    let rough = if c.rough && !r.says.right { tr("replay.may_differ").text } else { "" };
    let rh = if rough.is_empty() { 0.0 } else { ui.draw.text.wrap_limited(rough, T11, inner, 2).height + 6.0 };
    let h = PAD + ah + oh.max(NO - 8.0) + kh + hh + orh + wh + rh + PAD;
    let picture = r.inner.as_ref().and_then(|i| i.s.win.rect_of(PanelId::Viewer)).filter(|_| matches!(r.now().map(|m| &m.act), Some(Act::Set(_) | Act::Develop(_) | Act::Pick { .. })));
    // (everything that is clicked stays free)
    let others = r.others(ui);
    let keep: Vec<Rect> = picture.into_iter().chain(others.iter().copied()).collect();
    let (b, arrow) = match lit {
        Some(a) => beside(others.iter().fold(a, |x, o| both(x, *o)), (w, h), window, &keep),
        // (what is in the menu bar is above the window)
        None if matches!(r.now().map(|m| &m.act), Some(Act::Press(Some(_)))) => (rect((window.x + 96.0).min(window.r() - w - 12.0), window.y + 52.0, w, h), None),
        None => (rect(window.cx() - w / 2.0, window.cy() - h / 2.0, w, h), None),
    };
    // (who listens is told each of them once: how far it is, what to do, where, by which key, what it is good for)
    let key = c.key.map(|k| k.label()).unwrap_or_default();
    let said: Vec<String> = [asked.clone().unwrap_or_default(), count(r), order.clone(), c.numbers.clone(), r.under.join(" › "), key, how.clone(), or.clone(), why.clone(), rough.to_string()].into_iter().filter(|s| !s.is_empty()).collect();
    ui.node(Id::NONE, "line", b, Role::Toast, &said.join(". "), |_| {});
    // (what came of it is looked at)
    if r.phase == Phase::Rest && !r.says.right {
        return;
    }
    ui.draw.shadow(b, R10, &E2, true);
    if let Some(p) = arrow {
        let ink = bright(ui);
        ui.draw.poly(&p, ink, None);
    }
    ui.draw.rrect(b, R10, t.bg_popover);
    let line = bright(ui);
    ui.draw.stroke(b, R10, 2.0, line);
    let mut x = rect(b.x + PAD, b.y + PAD, b.w - 2.0 * PAD, b.h - 2.0 * PAD);
    if let Some(s) = &asked {
        let q = x.cut_t(ah);
        ui.draw.text_wrapped(q, s, T12, t.text_2, Align::Left, 3);
        ui.draw.rect(rect(q.x, q.b() - 10.0, q.w, ui.draw.hair()), t.line_firm);
    }
    // its number
    let no = rect(x.x, x.y - 4.0, NO, NO);
    if r.says.right {
        ui.draw.circle(vec2(no.cx(), no.cy()), NO / 2.0, t.ok);
        ui.draw.icon(no, "check", 16.0, t.text_inv);
    } else {
        ui.draw.circle(vec2(no.cx(), no.cy()), NO / 2.0, t.accent);
        ui.draw.text_in(no, &(r.m + 1).to_string(), N13.weight(700), t.text_inv, Align::Center);
    }
    x.cut_l(NO + 12.0);
    ui.draw.text_wrapped(x, &order, of, ink, Align::Left, 3);
    x.cut_t(oh.max(NO - 8.0));
    if let Some(k) = c.key.filter(|_| kh > 0.0) {
        let y = x.cut_t(kh);
        let s = tr("replay.key").text;
        let tw = ui.draw.text.width(s, T12).ceil();
        ui.draw.text_in(rect(y.x, y.y + 5.0, tw, 16.0), s, T12, t.text_3, Align::Left);
        let kw: f32 = pn_ui::core::popup::keycaps(&k).iter().map(|c| ui.keycap_width(c) + 2.0).sum();
        ui.draw_shortcut(rect(y.x + tw + 8.0, y.y + 5.0, kw, 16.0), &k);
    }
    if !how.is_empty() {
        x.cut_t(6.0);
        ui.draw.text_wrapped(x, &how, T12, t.text_1, Align::Left, lines);
        x.cut_t(hh - 6.0);
    }
    if !or.is_empty() {
        x.cut_t(6.0);
        ui.draw.text_wrapped(x, &or, T12, t.text_1, Align::Left, 3);
        x.cut_t(orh - 6.0);
    }
    if !why.is_empty() {
        x.cut_t(6.0);
        ui.draw.text_wrapped(x, &why, T12, wink, Align::Left, 4);
        x.cut_t(wh - 6.0);
    }
    if rh > 0.0 {
        x.cut_t(6.0);
        ui.draw.text_wrapped(x, rough, T11, t.text_3, Align::Left, 2);
    }
}
pub(super) fn short(s: &str, most: usize) -> String {
    let one = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= most { one } else { one.chars().take(most - 1).chain(['…']).collect() }
}
fn count(r: &Replay) -> String {
    trf("replay.step", &[("n", &(r.m + 1).to_string()), ("all", &r.moves.len().max(1).to_string())])
}
/// What was done, once more, and what one can do now.
fn end(r: &mut Replay, ui: &mut Ui, window: Rect) {
    if r.before {
        return;
    }
    let t = ui.theme;
    let all: Vec<String> = (0..r.steps.len()).map(|i| r.told(ui, i)).collect();
    const MOST: usize = 8;
    let more = all.len().saturating_sub(MOST);
    let mut lines: Vec<String> = all.into_iter().take(if more > 0 { MOST - 1 } else { MOST }).collect();
    if more > 0 {
        lines.push(trf("replay.and_more", &[("n", &(more + 1).to_string())]))
    }
    let w = 420f32.min(window.w - 24.0);
    let asked = (!r.asked.is_empty()).then(|| trf("replay.asked", &[("what", &short(&r.asked, 120))]));
    let ah = asked.as_ref().map_or(0.0, |s| ui.draw.text.wrap_limited(s, T12, w - 40.0, 3).height + 6.0);
    let h = 20.0 + ah + 28.0 + lines.len() as f32 * 24.0 + 28.0 + 16.0 + 32.0 + 20.0;
    // (what came of it is seen beside it)
    let picture = r.inner.as_ref().and_then(|i| i.s.win.rect_of(PanelId::Viewer));
    let b = picture.map(|p| beside(p, (w, h), window, &[])).filter(|b| b.1.is_some()).map_or(rect(window.cx() - w / 2.0, (window.cy() - h / 2.0).max(8.0), w, h), |b| b.0);
    ui.draw.shadow(b, R10, &E2, true);
    ui.draw.rrect(b, R10, t.bg_popover);
    ui.draw.stroke(b, R10, 2.0, t.accent);
    let mut x = b.inset(20.0);
    if let Some(s) = &asked {
        let q = x.cut_t(ah);
        ui.draw.text_wrapped(q, s, T12, t.text_2, Align::Left, 3);
    }
    ui.draw.text_in(x.cut_t(22.0), tr("replay.done").text, T15, t.text_1, Align::Left);
    x.cut_t(6.0);
    for (i, l) in lines.iter().enumerate() {
        let mut y = x.cut_t(24.0);
        let no = y.cut_l(18.0);
        ui.draw.circle(vec2(no.cx(), no.cy()), 9.0, t.accent);
        ui.draw.text_in(no, &(i + 1).to_string(), N10.weight(700), t.text_inv, Align::Center);
        y.cut_l(10.0);
        ui.draw.text_elided(y, l, T12, t.text_1, Align::Left, Elide::End);
    }
    ui.draw.text_in(x.cut_t(28.0), tr("replay.see_before").text, T12, t.text_2, Align::Left);
    ui.node(Id::NONE, "line", b, Role::Toast, &format!("{}: {}", tr("replay.done").text, lines.join(", ")), |_| {});
    let mut y = rect(x.x, b.b() - 20.0 - 30.0, x.w, 30.0);
    let again = Button::new(tr("replay.again")).large();
    let aw = again.wide(ui).ceil() + 12.0;
    if again.at(y.cut_l(aw)).show(ui).clicked {
        r.turn(0)
    }
    y.cut_l(10.0);
    let own = Button::new(tr("replay.try_all")).large().primary();
    let ow = own.wide(ui).ceil() + 12.0;
    if own.at(y.cut_l(ow)).show(ui).clicked {
        (r.follow, r.playing) = (true, false);
        r.turn(0)
    }
}
/// A large button of the strip.
fn large(ui: &mut Ui, at: Rect, key: &str, text: &str, keycap: &str, first: bool, off: bool) -> bool {
    let t = ui.theme;
    let id = ui.make_id(key);
    let o = ui.interact(at, id, if off { Sense::HOVER } else { Sense::BUTTON });
    let hv = if off { 0.0 } else { ui.hover(id, o.hovered) };
    let sf = ui.surface();
    let (fill, ink) = match () {
        _ if off => (sf.off, t.text_4),
        _ if first => (if o.held { t.accent_lo } else { t.accent.mix(t.accent_hi, hv) }, t.text_inv),
        _ => (if o.held { t.bg_pressed } else { sf.control.mix(sf.hover, hv) }, t.text_1),
    };
    ui.draw.rrect(at, R6, fill);
    let w = ui.draw.text.width(text, T15).ceil();
    let kw = ui.draw.text.width(keycap, T13).ceil();
    let c = at.centered((w + 10.0 + kw).min(at.w - 12.0), at.h);
    let (a, b) = if first { (rect(c.x, c.y, w, c.h), rect(c.x + w + 10.0, c.y, kw, c.h)) } else { (rect(c.x + kw + 10.0, c.y, w, c.h), rect(c.x, c.y, kw, c.h)) };
    ui.draw.text_elided(a, text, T15, ink, Align::Left, Elide::End);
    ui.draw.push_alpha(0.65);
    ui.draw.text_in(b, keycap, T13, ink, Align::Left);
    ui.draw.pop_alpha();
    if o.focused && ui.focus_ring(id) {
        ui.ring(at, R6);
    }
    ui.node(id, key, at, Role::Button, text, |n| {
        n.flag(Flags::PRIMARY, first);
    });
    o.clicked
}
/// Below the window: how far it is, and what moves it.
fn bar(r: &mut Replay, sh: &mut Shell, ui: &mut Ui, s: Rect) {
    let t = ui.theme;
    ui.draw.rect(s, t.bg_header);
    let hair = ui.draw.hair();
    ui.draw.rect(rect(s.x, s.y, s.w, hair), t.bg_app);
    ui.node(Id::new("replay.strip"), "strip", s, Role::Group, tr("replay.open").text, |_| {});
    let n = r.moves.len().max(1);
    // how far it is: a part for each, which is pressed to go there
    let w = s.w / n as f32;
    for i in 0..n {
        let c = match r.moves.get(i).and_then(|m| r.steps.get(m.step)).map(|s| s.fate) {
            _ if r.phase == Phase::End => t.accent_dim,
            _ if i == r.m => t.accent,
            Some(Fate::Failed) => t.err,
            _ if i < r.m => t.accent_dim,
            _ => t.line_firm,
        };
        ui.draw.rect(rect(s.x + w * i as f32, s.y + hair, (w - 1.0).max(1.0), 4.0), c);
    }
    let id = ui.make_id("progress");
    let o = ui.interact(rect(s.x, s.y, s.w, 10.0), id, Sense::CLICK);
    if o.clicked {
        r.turn((((ui.input.mouse.x - s.x) / w) as usize).min(n - 1))
    }
    let b = rect(s.x + 16.0, s.y + 10.0, s.w - 28.0, s.h - 14.0);
    let cy = b.cy();
    // ---------------------------------------------------------------- at the right: the rest
    let mut x = b.r();
    let mut right = |w: f32, gap: f32| {
        x -= w;
        let a = rect(x, cy - 12.0, w, 24.0);
        x -= gap;
        a
    };
    let leave = Button::new(tr("replay.leave"));
    let wide = leave.wide(ui).ceil();
    let at = right(wide, 6.0);
    let o = leave.at(at).show(ui);
    ui.tooltip(&o, tr("replay.leave_tip").text, None, None);
    if o.clicked {
        r.leaving = true;
        ui.leave_world()
    }
    let take = Button::new(tr(if r.follow { "replay.watch" } else { "replay.try" })).ghost();
    let wide = take.wide(ui).ceil();
    let at = right(wide, 10.0);
    if take.at(at).show(ui).clicked {
        (r.follow, r.playing) = (!r.follow, false);
        let m = if r.phase == Phase::End { 0 } else { r.m };
        r.turn(m)
    }
    let at = right(26.0, 2.0);
    if IconButton::new("list_view", tr("replay.list")).on(r.list).at(at).show(ui).clicked {
        r.list = !r.list
    }
    let at = right(26.0, 2.0);
    let there = r.was().is_some();
    let o = IconButton::new("split_screen", tr("replay.before")).on(r.before).unavailable((!there).then(|| tr("replay.nothing").text)).at(at).show(ui);
    if o.hovered && ui.input.any_down() && there {
        r.before = true
    }
    if !r.follow {
        let at = right(40.0, 2.0);
        let speed = format!("{}×", SPEEDS[r.speed]);
        if Button::new(Caption::keyed("speed", &speed)).ghost().at(at).show(ui).clicked {
            r.speed = (r.speed + 1) % SPEEDS.len()
        }
        let at = right(26.0, 10.0);
        if IconButton::new(if r.playing { "pause" } else { "play" }, tr(if r.playing { "replay.pause" } else { "replay.play_all" })).on(r.playing).at(at).show(ui).clicked {
            r.toggle()
        }
    }
    // an agent waits for an answer behind it
    if !sh.s.agent.waiting().is_empty() {
        let ask = Button::new(tr("replay.agent_asks")).icon("agent");
        let wide = ask.wide(ui).ceil();
        let at = right(wide, 10.0);
        if ask.at(at).show(ui).clicked {
            sh.s.win.pop = Some(Pop::Agent);
            r.leaving = true;
            ui.leave_world()
        }
    }
    // ---------------------------------------------------------------- in the middle: back and on
    let turn = r.follow && r.phase == Phase::Wait;
    let (nw, bw) = if b.w < 1100.0 { (140.0, 112.0) } else { (168.0, 132.0) };
    let mx = (b.cx() - (nw + bw + 12.0) / 2.0).min(x - 12.0 - (nw + bw + 12.0)).max(b.x + 80.0);
    let (back, on) = (rect(mx, cy - 19.0, bw, 38.0), rect(mx + bw + 12.0, cy - 19.0, nw, 38.0));
    if turn {
        if large(ui, back, "replay.skip", tr("replay.skip").text, "", false, false) {
            super::follow::skip(r, ui)
        }
        if large(ui, on, "replay.show_me", tr("replay.show_me").text, "", true, false) {
            super::follow::show(r, ui)
        }
    } else {
        if large(ui, back, "replay.go_back", tr("replay.go_back").text, "←", false, r.m == 0 && matches!(r.phase, Phase::Set | Phase::Go | Phase::Stand)) {
            r.back()
        }
        if large(ui, on, "replay.go_on", tr("replay.go_on").text, "→", true, r.phase == Phase::End) {
            r.next()
        }
    }
    // ---------------------------------------------------------------- at the left: how far
    let at = format!("{} / {n}", if r.phase == Phase::End { n } else { r.m + 1 });
    let w = ui.draw.text.width(&at, N18).ceil();
    let mut l = rect(b.x, cy - 12.0, (mx - b.x - 16.0).max(0.0), 24.0);
    ui.draw.text_in(l.cut_l(w.min(l.w)), &at, N18, t.text_1, Align::Left);
    l.cut_l(14.0);
    // (what was done, as it is told everywhere; what to do is on the card)
    if let Some(what) = r.line().map(|w| w.done.clone().unwrap_or_else(|| w.what.clone())).filter(|_| l.w > 60.0 && r.phase != Phase::End) {
        ui.draw.text_elided(l, &what, T12, t.text_2, Align::Left, Elide::End);
    }
}
/// All steps, to go to one.
fn list(r: &mut Replay, ui: &mut Ui, window: Rect) {
    let t = ui.theme;
    let n = r.steps.len();
    let (w, h) = (420f32.min(window.w - 24.0), (n as f32 * 26.0 + 12.0).min(window.h - 60.0).min(460.0));
    let p = rect(window.r() - w - 12.0, window.b() - h - 8.0, w, h);
    ui.draw_popover(p, R6);
    let mut go = None;
    let at = r.at;
    ui.push_scope("steps");
    VirtualList::new("list", n, 26.0).reveal(Some(at)).show(ui, p.inset(6.0), |ui, i, x| {
        let (Some(s), Some(plan)) = (r.steps.get(i), r.plans.get(i)) else { return };
        let id = ui.make_id(("step", i));
        let o = ui.press_row("replay.steps", x, id);
        let lit = ui.row_fill(x, i == at, o.hovered, false);
        let (icon, ink) = match s.fate {
            Fate::Failed => ("error", t.err),
            Fate::Undone => ("undo", t.text_3),
            _ if s.states.is_err() => ("eye_off", t.text_3),
            Fate::Outside => ("external", t.text_3),
            _ if plan.only.is_some() => ("command", t.text_3),
            _ if s.more > 0 => ("more", t.text_3),
            _ => ("check", t.ok),
        };
        let mut b = x.inset2(8.0, 0.0);
        let no = (i + 1).to_string();
        ui.draw.text_in(b.cut_l(22.0), &no, N10, t.promote_if(t.text_3, lit), Align::Left);
        ui.draw.icon(b.cut_l(14.0), icon, 14.0, ink);
        b.cut_l(8.0);
        let words = plan::words(ui, s, plan);
        let what = words.done.as_ref().unwrap_or(&words.what);
        ui.draw.text_elided(b, what, T11, t.promote_if(if s.states.is_err() { t.text_3 } else { t.text_1 }, lit), Align::Left, Elide::End);
        if let Some(n) = words.note.as_ref().filter(|_| o.hovered) {
            ui.tooltip(&o, n, None, None);
        }
        ui.node(id, ("step", i), x, Role::Row, what, |nd| {
            nd.value(words.note.clone().unwrap_or_default()).flag(Flags::SELECTED, i == at);
        });
        if o.clicked {
            go = Some(i)
        }
    });
    ui.pop_scope();
    if let Some(i) = go {
        r.go(i);
        r.list = false
    }
}
