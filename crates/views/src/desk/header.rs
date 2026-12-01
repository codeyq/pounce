//! The inspector header at desk size: target, path, why, and what to do when the target is not on the screen (C-25, G-05 to G-07).
use super::target::Why;
use crate::objects::Obj;
use crate::session::Session;
use crate::verbs::suggest::{self, Offer};
use pn_engine::thumbs::Prio;
use pn_gpu::Tex;
use pn_ui::prelude::*;
use std::cell::RefCell;

/// What was pressed in the header.
pub enum Act {
    Show(Obj),
    GoTo,
    EnableNode,
    /// The exposure that automatic grading has suggested.
    Take(Offer),
}
pub struct Info {
    path: Vec<(Obj, String)>,
    why: String,
    off: bool,
    thumb: Option<Tex>,
    disabled: bool,
    locked: Option<String>,
    take: RefCell<Option<Offer>>,
}
impl Info {
    pub fn of(ui: &mut Ui, s: &Session, locked: Option<String>) -> Info {
        let path: Vec<(Obj, String)> = match s.target_node() {
            Some((k, n)) if s.sub.is_empty() => {
                let mut v = vec![s.settle(Obj::Clip(k))];
                if n != 0 {
                    v.push(Obj::Node(k, n));
                }
                v
            }
            _ => s.path(),
        }
        .into_iter()
        .map(|o| {
            let n = label(s, &o);
            (o, n)
        })
        .collect();
        // several clips are not one of them
        let mut path = path;
        let n = s.target_clips().len();
        if let (Some((Obj::Clip(_), name)), true) = (path.first_mut(), n > 1) {
            *name = trf("desk.n_clips", &[("n", &n.to_string())]);
        }
        let why = match s.target_why() {
            Why::Current => tr("desk.current").text.to_string(),
            Why::Following => tr("desk.following").text.to_string(),
            Why::Selected(n) => trf("desk.selected_n", &[("n", &n.to_string())]),
            Why::UnderPlayhead => tr("desk.under_playhead").text.to_string(),
            Why::None => String::new(),
        };
        let off = s.off_screen();
        let thumb = if off { s.target_clip().and_then(|c| clip_picture(ui, s, c.id, 44, Prio::Pointer)) } else { None };
        let disabled = s.target_node().and_then(|(k, n)| s.node(k, n)).is_some_and(|n| !n.enabled);
        Info { path, why, off, thumb, disabled, locked, take: RefCell::new(suggest::of_target(s)) }
    }
    /// Natural width.
    pub fn width(&self, ui: &mut Ui) -> f32 {
        let names: f32 = self.path.iter().map(|p| ui.draw.text.width(&p.1, T11) + 16.0).sum();
        let side = if self.off { 150.0 } else { ui.draw.text.width(&self.why, T10) + 14.0 };
        names + side + if self.disabled { 64.0 } else { 0.0 } + self.take_width(ui) + 12.0
    }
    fn take_width(&self, ui: &mut Ui) -> f32 {
        self.take.borrow().as_ref().map_or(0.0, |o| button_width(ui, o) + 6.0)
    }
    /// Draws into `r` from the right.
    pub fn show(&self, ui: &mut Ui, r: Rect, out: &RefCell<Vec<Act>>) {
        let t = ui.theme;
        let mut b = r;
        b.cut_r(6.0);
        if self.off {
            let go = Button::new(tr("desk.go_to_it")).small().ghost();
            let w = (ui.draw.text.width(tr("desk.go_to_it").text, T11.weight(500)) + 16.0).min(b.w);
            let g = b.cut_r(w);
            if go.at(g.centered(w, 18.0)).show(ui).clicked {
                out.borrow_mut().push(Act::GoTo);
            }
            b.cut_r(4.0);
            let p = ui.draw.snap_rect(b.cut_r(39.0).centered(39.0, 22.0));
            ui.draw.rect(p, t.bg_black);
            if let Some(x) = &self.thumb {
                ui.draw.image(super::fit_picture(p, x), x, &ImageOpts { opaque: true, ..Default::default() });
            }
            b.cut_r(6.0);
            let w = ui.draw.text.width(tr("desk.off_screen").text, T10).min((b.w * 0.5).max(0.0));
            ui.draw.text_elided(b.cut_r(w), tr("desk.off_screen").text, T10, t.warn, Align::Right, Elide::End);
        } else if self.take.borrow().is_none() || r.w >= self.width(ui) - 0.5 {
            // (what can be done goes before why this is the target)
            let w = ui.draw.text.width(&self.why, T10).min(b.w);
            ui.draw.text_in(b.cut_r(w), &self.why, T10, t.text_3, Align::Right);
        }
        b.cut_r(8.0);
        if self.disabled {
            let w = ui.draw.text.width(tr("desk.disabled").text, T10) + 18.0;
            let c = b.cut_r(w.min(b.w));
            let id = ui.make_id("disabled");
            let o = ui.interact(c.mid_strip(20.0), id, Sense::CLICK);
            ui.draw.icon(rect(c.x, c.cy() - 6.0, 12.0, 12.0), "power", 12.0, if o.hovered { t.text_1 } else { t.warn });
            ui.draw.text_in(rect(c.x + 15.0, c.y, c.w - 15.0, c.h), tr("desk.disabled").text, T10, if o.hovered { t.text_1 } else { t.warn }, Align::Left);
            let node = self.path.iter().rev().find(|p| matches!(p.0, Obj::Node(..))).map_or("", |p| p.1.as_str());
            let name = switch_word(false, node);
            ui.tooltip(&o, &name, None, None);
            ui.node(id, "disabled", c, Role::Button, &name, |_| {});
            if o.clicked {
                out.borrow_mut().push(Act::EnableNode);
            }
            b.cut_r(6.0);
        }
        if let Some(l) = &self.locked {
            let c = b.cut_r(16.0);
            let id = ui.make_id("locked");
            let o = ui.interact(c, id, Sense::HOVER);
            ui.draw.icon(c, "lock", 12.0, t.warn);
            ui.tooltip(&o, l, None, None);
        }
        let offer = self.take.borrow_mut().take();
        if let Some(o) = offer {
            let w = button_width(ui, &o).min(b.w);
            let c = b.cut_r(w);
            let button = Button::new(Caption::keyed("suggested", &o.label)).small().tip(&o.why).unavailable(self.locked.as_deref());
            let pressed = button.at(c.centered(c.w, 18.0)).show(ui).clicked;
            b.cut_r(6.0);
            if pressed {
                out.borrow_mut().push(Act::Take(o));
            } else {
                *self.take.borrow_mut() = Some(o);
            }
        }
        // the path keeps its right end: the subject is what matters
        let sep = 12.0;
        let widths: Vec<f32> = self.path.iter().map(|p| ui.draw.text.width(&p.1, T11).ceil()).collect();
        let total: f32 = widths.iter().sum::<f32>() + sep * widths.len().saturating_sub(1) as f32;
        let spare = (total - b.w).max(0.0);
        let first = widths.first().map_or(0.0, |w| (w - spare).max(24.0f32.min(*w)));
        let total = total - widths.first().unwrap_or(&0.0) + first;
        let mut x = (b.r() - total).max(b.x);
        ui.scope("path", |ui| {
            let n = self.path.len();
            for (i, (o, name)) in self.path.iter().enumerate() {
                let w = if i == 0 { first } else { widths[i] }.min((b.r() - x).max(0.0));
                let c = rect(x, b.y, w, b.h);
                let id = ui.make_id(i);
                let resp = ui.interact(c.mid_strip(20.0), id, Sense::CLICK);
                let last = i + 1 == n;
                let ink = if last || resp.hovered { t.text_1 } else { t.text_2 };
                ui.draw.text_elided(c, name, T11, ink, Align::Left, if i == 0 { Elide::Middle } else { Elide::End });
                let kind = o.kind().name();
                ui.tooltip(&resp, name, None, Some(kind));
                ui.node(id, i, c, Role::Link, name, |n| {
                    n.flag(Flags::SELECTED, last);
                    n.min_hit = 0.0;
                });
                if resp.clicked {
                    out.borrow_mut().push(Act::Show(o.clone()));
                }
                x += w;
                if !last {
                    ui.draw.icon(rect(x + 1.0, b.cy() - 5.0, 10.0, 10.0), "chevron_right", 10.0, t.text_4);
                    x += sep;
                }
            }
        });
    }
}
fn button_width(ui: &mut Ui, o: &Offer) -> f32 {
    ui.draw.text.width(&o.label, T11.weight(500)).ceil() + 16.0
}
/// Name of a curve of a node: "Y", "Hue-sat".
pub fn curve_name(k: &str) -> String {
    match super::curves::HUE.iter().find(|h| h.1 == k) {
        Some(h) => tr(h.2).text.to_string(),
        None => k.to_uppercase(),
    }
}
/// Name of a path element; parameters by their schema names.
pub(crate) fn label(s: &Session, o: &Obj) -> String {
    match o {
        Obj::Param(a) => {
            let tail = a.rsplit('.').next().unwrap_or("").split('[').next().unwrap_or("");
            if a.contains(".curves.") {
                let n = curve_name(tail);
                return if n.len() == 1 { format!("{} {n}", tr("desk.curve")) } else { n };
            }
            let owner = crate::objects::owner_of(a).map(|o| s.settle(o));
            owner.and_then(|o| s.param_ref(&o, false)).and_then(|r| r.schema.def(tail)).map(|d| crate::params::param_name(d).to_string()).unwrap_or_else(|| s.name(o))
        }
        Obj::Point(a, i) => {
            // of an outline, or of a curve
            let of = if a.contains(".curves.") { curve_name(a.rsplit('.').next().unwrap_or("")) } else { crate::Kind::Point.name().into() };
            format!("{of} {}", i + 1)
        }
        Obj::Window(k, n, w) => {
            let w = s.node(*k, *n).and_then(|n| n.windows.iter().find(|x| x.id == *w));
            match w {
                Some(w) if !w.name.is_empty() => w.name.clone(),
                Some(w) => super::windows::kind_name(w.kind).to_string(),
                None => s.name(o),
            }
        }
        Obj::Node(k, n) => node_label(s, *k, *n),
        o => s.name(o),
    }
}
/// "02 Sky", also for nodes of the timeline and of groups.
pub fn node_label(s: &Session, owner: pn_base::Id, n: pn_base::Id) -> String {
    let Some(g) = s.grade_with(owner, n) else { return "01".into() };
    let i = g.nodes.iter().position(|x| x.id == n).unwrap_or(0);
    let l = &g.nodes[i].label;
    if l.is_empty() { format!("{:02}", i + 1) } else { format!("{:02} {l}", i + 1) }
}
/// A clip alone as the viewer shows it, at the playhead when that rests inside it.
pub fn clip_picture(ui: &mut Ui, s: &Session, clip: pn_base::Id, h: u32, prio: Prio) -> Option<Tex> {
    let seq = s.seq()?.clone();
    let key = crate::stamp::clip(s, clip)?;
    let t = crate::stamp::time(ui, s, clip);
    s.app.engine.thumbs.timeline(key, &s.f.p, &seq, t, Some(clip), h, prio)
}
