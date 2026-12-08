//! Viewers of nodes (comp-viewers): two beside each other, each with two buffers (A, B) that hold a node of a composition, one or both with a line between
//! them; one channel, with or without the LUT of the viewer, a part of the frame alone (only that is made), a small second picture in the corner, and a
//! stretch that is made ahead and runs in a loop. What they show is what the node makes, whatever comes behind it.
use super::picture::Painter;
use super::renders::{Renders, Want};
use super::state::WipeLine;
use crate::session::Session;
use pn_base::{Id, Time};
use pn_engine::playback::ViewerFrame;
use pn_model::{Sequence, SequenceRef};
use pn_render::scopes::Source as Shot;
use pn_render::viewer::{Channel, Compare as Mode, ViewerParams};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::{Id as Wid, *};
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("nview.title", "Node viewers", "节点查看器"),
    ("nview.n", "Viewer {n}", "查看器 {n}"),
    ("nview.empty", "Show a node here: its menu, or drop it", "在此显示节点：使用节点菜单或拖放"),
    ("nview.a", "Buffer A", "缓冲 A"),
    ("nview.b", "Buffer B", "缓冲 B"),
    ("nview.split", "A and B with a line between them", "A 与 B 以分界线对比"),
    ("nview.channel", "Channel", "通道"),
    ("nview.lut", "LUT of the viewer", "查看器 LUT"),
    ("nview.roi", "Part of the frame", "画面局部"),
    ("nview.sub", "Small picture", "小画面"),
    ("nview.sub_off", "None", "无"),
    ("nview.sub_other", "The other buffer", "另一缓冲"),
    ("nview.sub_result", "Result", "结果"),
    ("nview.sub_map", "Whole frame", "全画面"),
    ("nview.flip", "Flipbook", "翻书预览"),
    ("nview.one", "One viewer", "单个查看器"),
    ("nview.close", "Close viewer", "关闭查看器"),
    ("nview.made", "{n} of {all} frames", "{n} / {all} 帧"),
    ("nview.gone", "The node is not there any more", "节点已不存在"),
    ("nview.away", "No clip under the playhead shows this composition", "播放头下没有片段显示此合成"),
];
const SLOT: u32 = 400;
const FLIP: u32 = 1000;
/// Frames of a flipbook, and how wide they are at most.
pub const FRAMES: usize = 120;
const WIDE: u32 = 640;
const HEAD: f32 = 24.0;

/// The small picture in a corner of a viewer.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Sub {
    #[default]
    Off,
    /// What the other buffer holds.
    Other,
    /// What the composition makes in the end.
    Result,
    /// The whole frame, with the part that is shown.
    Map,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Flip {
    pub from: Time,
    pub frames: usize,
    /// Seconds of the clock when it began to run.
    pub since: f64,
    pub node: (Id, Id),
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NodeView {
    /// What the buffers hold: (composition, node).
    pub buffers: [Option<(Id, Id)>; 2],
    pub shown: usize,
    pub split: bool,
    pub line: WipeLine,
    /// None: as the viewer.
    pub channel: Option<Channel>,
    pub no_lut: bool,
    /// x, y, width, height, 0..1 of the frame.
    pub roi: Option<[f32; 4]>,
    /// A rectangle is being drawn for it.
    pub choosing: bool,
    pub sub: Sub,
    pub flip: Option<Flip>,
}
impl NodeView {
    pub fn node(&self) -> Option<(Id, Id)> {
        self.buffers[self.shown.min(1)]
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct NodeViews {
    pub on: bool,
    /// The first one alone.
    pub one: bool,
    pub views: [NodeView; 2],
}
impl super::State {
    /// A node into a viewer: into the buffer that it shows.
    pub fn show_node(&mut self, view: usize, node: (Id, Id)) {
        let v = &mut self.nodes.views[view.min(1)];
        v.buffers[v.shown.min(1)] = Some(node);
        v.flip = None;
        self.nodes.on = true;
        if view > 0 {
            self.nodes.one = false
        }
    }
}
const CHANNELS: [Channel; 6] = [Channel::Color, Channel::Red, Channel::Green, Channel::Blue, Channel::Alpha, Channel::Luma];

/// The clip that shows a composition now, and the effect it is, where it is one.
fn user(s: &Session, q: &Sequence, comp: Id, t: Time) -> Option<(Id, Option<Id>)> {
    let _ = t;
    let c = s.comp_clip(comp)?;
    q.clip(c.id)?;
    let fx = if c.kind == pn_model::ClipKind::Comp && c.comp == comp { None } else { c.fx.iter().find(|f| f.comp == comp).map(|f| f.id) };
    Some((c.id, fx))
}
#[derive(Default)]
pub struct Views {
    painters: [[Painter; 2]; 2],
    subs: [Painter; 2],
    used: bool,
    drag: Option<(usize, Vec2)>,
}
/// What is wished for of a node.
fn want(s: &Session, q: &SequenceRef, node: (Id, Id), t: Time, size: (u32, u32), roi: Option<[f32; 4]>, draft: bool) -> Result<Want, &'static str> {
    if s.comp_node(node.0, node.1).is_none() {
        return Err("nview.gone");
    }
    let (clip, fx) = user(s, q, node.0, t).ok_or("nview.away")?;
    let c = q.clip(clip).ok_or("nview.away")?;
    if t < c.start || t >= c.end() {
        return Err("nview.away");
    }
    Ok(Want::Node { project: s.f.p.clone(), seq: q.id, t, w: size.0, h: size.1, clip, fx, comp: node.0, node: node.1, roi: roi.map(|r| r.map(f32::to_bits)), draft })
}
impl Views {
    pub fn forget(&mut self, r: &Renders) {
        if std::mem::take(&mut self.used) {
            (0..8).for_each(|i| r.clear(SLOT + i));
            (0..2 * FRAMES as u32).for_each(|i| r.clear(FLIP + i))
        }
    }
    pub fn show(&mut self, ui: &mut Ui, s: &mut Session, r: &Renders, q: &SequenceRef, f: &Arc<ViewerFrame>, area: Rect, base: &ViewerParams) {
        self.used = true;
        let one = s.viewer.nodes.one;
        let w = if one { area.w } else { ((area.w - 8.0) * 0.5).floor() };
        let halves = [rect(area.x, area.y, w, area.h), rect(area.r() - w, area.y, w, area.h)];
        for i in 0..if one { 1 } else { 2 } {
            ui.push_scope(("node.view", i));
            self.one(ui, s, r, q, f, halves[i], base, i);
            ui.pop_scope();
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn one(&mut self, ui: &mut Ui, s: &mut Session, r: &Renders, q: &SequenceRef, f: &Arc<ViewerFrame>, area: Rect, base: &ViewerParams, i: usize) {
        let mut area = area;
        let head = area.cut_t(HEAD);
        self.header(ui, s, q, f, head, i);
        // what is dropped on it is shown
        if let Some(d) = ui.drop_target::<crate::objects::ObjDrag>(area, |d| matches!(d.0.first(), Some(crate::objects::Obj::CompNode(..)))) {
            if d.over {
                ui.draw.stroke(area.inset(1.0), 0.0, 2.0, ui.theme.accent);
            }
            if d.dropped
                && let Some(crate::objects::Obj::CompNode(c, n)) = ui.dragged::<crate::objects::ObjDrag>().and_then(|d| d.0.first().cloned())
            {
                s.viewer.show_node(i, (c, n))
            }
        }
        let v = s.viewer.nodes.views[i].clone();
        let t = ui.theme;
        let Some(node) = v.node() else {
            let text = tr("nview.empty").text;
            ui.draw.text_wrapped(area.centered((area.w - 32.0).max(40.0), 40.0), text, T11, t.text_3, Align::Center, 3);
            ui.node(Wid::NONE, "nview.empty", area, Role::Text, text, |_| {});
            return;
        };
        let a = q.width.max(1) as f32 / q.height.max(1) as f32;
        let w = (area.w - 16.0).min((area.h - 16.0) * a).max(8.0).floor();
        let cell = area.centered(w, (w / a).floor());
        ui.draw.rect(cell, t.bg_black);
        let k = ui.draw.scale;
        let px = ((cell.w * k) as u32, (cell.h * k) as u32);
        let mut p = base.clone();
        if let Some(c) = v.channel {
            p.channel = c
        }
        if v.no_lut {
            p.lut = None
        }
        let slot = SLOT + i as u32 * 4;
        // a stretch in a loop, or the moment that is shown
        if let Some(fl) = v.flip.clone().filter(|x| x.node == node) {
            self.flipbook(ui, s, r, q, &fl, cell, &p, i);
            return;
        }
        let shot = |s: &Session, n: Option<(Id, Id)>, slot: u32, roi: Option<[f32; 4]>, size: (u32, u32), draft: bool| -> Result<Option<Shot>, &'static str> {
            let Some(n) = n else { return Ok(None) };
            let w = want(s, q, n, f.t, size, roi, draft)?;
            Ok(r.get(slot, w).0.and_then(|d| d.shot.clone()))
        };
        let (first, second) = (shot(s, v.buffers[v.shown], slot, v.roi, px, false), shot(s, v.buffers[1 - v.shown].filter(|_| v.split), slot + 1, v.roi, px, false));
        match (first, second) {
            (Err(why), _) => {
                let text = tr(why).text;
                ui.draw.text_wrapped(area.centered((area.w - 32.0).max(40.0), 40.0), text, T11, t.text_3, Align::Center, 3);
                ui.node(Wid::NONE, "nview.why", area, Role::Text, text, |_| {});
                return;
            }
            (Ok(Some(x)), other) => {
                let other = other.ok().flatten();
                if v.split && other.is_some() {
                    p.compare = Mode::Wipe { at: [v.line.x, v.line.y], angle: v.line.angle, soft: 0.0 };
                }
                self.painters[i][0].draw(ui, &x, other.as_ref(), &p, cell, cell);
            }
            _ => {}
        }
        if v.split {
            // the line is pulled
            let x = cell.x + cell.w * v.line.x;
            let grab = rect(x - 6.0, cell.y, 12.0, cell.h);
            let id = ui.make_id("line");
            let o = ui.interact(grab, id, Sense::CLICK | Sense::DRAG);
            ui.draw.line(vec2(x, cell.y), vec2(x, cell.b()), 1.0, t.sel_edge);
            if o.double_clicked {
                s.viewer.nodes.views[i].line.x = WipeLine::default().x
            } else if o.dragging {
                s.viewer.nodes.views[i].line.x = ((ui.input.mouse.x - cell.x) / cell.w).clamp(0.0, 1.0)
            }
            ui.node(id, "nview.line", grab, Role::Slider, tr("nview.split").text, |n| {
                n.value(pn_ui::num!("{:.2}", v.line.x));
            });
        }
        self.part(ui, s, cell, &v, i);
        // the small picture
        let small = match v.sub {
            Sub::Off => None,
            Sub::Other => Some((v.buffers[1 - v.shown], None)),
            Sub::Result => Some((s.f.p.comp(node.0).map(|c| (node.0, c.output)).filter(|n| n.1 != 0), None)),
            Sub::Map => Some((Some(node), v.roi)),
        };
        if let Some((n, mark)) = small {
            let sw = (cell.w * 0.28).max(48.0).round();
            let m = rect(cell.r() - sw - 6.0, cell.b() - (sw / a).round() - 6.0, sw, (sw / a).round());
            ui.draw.rect(m, t.bg_black);
            if let Ok(Some(x)) = shot(s, n, slot + 2, None, ((m.w * k) as u32, (m.h * k) as u32), true) {
                self.subs[i].draw(ui, &x, None, base, m, m);
            }
            ui.draw.stroke(m, 0.0, 1.0, t.line_firm);
            if let Some([x, y, w, h]) = mark {
                ui.draw.stroke(rect(m.x + x * m.w, m.y + y * m.h, w * m.w, h * m.h), 0.0, 1.0, t.accent);
            }
            ui.node(Wid::NONE, "nview.sub", m, Role::Text, tr("nview.sub").text, |_| {});
        }
    }
    /// The part that is made alone: drawn with the pointer, shown as a frame.
    fn part(&mut self, ui: &mut Ui, s: &mut Session, cell: Rect, v: &NodeView, i: usize) {
        if let Some([x, y, w, h]) = v.roi {
            ui.draw.stroke(rect(cell.x + x * cell.w, cell.y + y * cell.h, w * cell.w, h * cell.h), 0.0, 1.0, ui.theme.accent);
        }
        if !v.choosing {
            return;
        }
        let id = ui.make_id("roi");
        let o = ui.interact(cell, id, Sense::CLICK | Sense::DRAG);
        let at = |p: Vec2| vec2(((p.x - cell.x) / cell.w).clamp(0.0, 1.0), ((p.y - cell.y) / cell.h).clamp(0.0, 1.0));
        if o.drag_started {
            self.drag = Some((i, at(o.origin)));
        }
        if let Some((_, a)) = self.drag.filter(|d| d.0 == i) {
            let b = at(ui.input.mouse);
            let r = [a.x.min(b.x), a.y.min(b.y), (a.x - b.x).abs(), (a.y - b.y).abs()];
            ui.draw.stroke(rect(cell.x + r[0] * cell.w, cell.y + r[1] * cell.h, r[2] * cell.w, r[3] * cell.h), 0.0, 1.5, ui.theme.accent);
            if o.drag_ended || o.cancelled {
                self.drag = None;
                let x = &mut s.viewer.nodes.views[i];
                x.choosing = false;
                if !o.cancelled && r[2] > 0.02 && r[3] > 0.02 {
                    x.roi = Some(r)
                }
            }
        }
        ui.node(id, "nview.roi", cell, Role::Canvas, tr("nview.roi").text, |_| {});
    }
    /// Pictures of a stretch: those that are there run in their rhythm, the others are made meanwhile.
    #[allow(clippy::too_many_arguments)]
    fn flipbook(&mut self, ui: &mut Ui, s: &mut Session, r: &Renders, q: &SequenceRef, fl: &Flip, cell: Rect, p: &ViewerParams, i: usize) {
        let v = &s.viewer.nodes.views[i];
        let k = (WIDE as f32 / q.width.max(1) as f32).min(1.0);
        let size = ((q.width as f32 * k) as u32, (q.height as f32 * k) as u32);
        let mut made = vec![];
        for n in 0..fl.frames {
            let t = fl.from + q.rate.from_frame(n as i64);
            let Ok(w) = want(s, q, fl.node, t, size, v.roi, true) else { continue };
            let (d, fresh) = r.get(FLIP + (i * FRAMES + n) as u32, w);
            made.push(d.filter(|_| fresh).and_then(|d| d.shot.clone()))
        }
        let ready = made.iter().filter(|m| m.is_some()).count();
        let now = ui.time();
        let pace = q.rate.fps().max(1.0);
        let at = if made.is_empty() { 0 } else { (((now - fl.since) * pace) as usize) % made.len() };
        // one that is not there yet: the last that is
        let shot = (0..made.len()).find_map(|b| made[(at + made.len() - b) % made.len()].clone());
        if let Some(x) = shot {
            self.painters[i][1].draw(ui, &x, None, p, cell, cell);
        }
        let text = trf("nview.made", &[("n", &ready.to_string()), ("all", &fl.frames.to_string())]);
        if ready < fl.frames {
            let m = rect(cell.x + 6.0, cell.b() - 24.0, ui.draw.text.width(&text, T10).ceil() + 12.0, 18.0);
            ui.draw.rrect(m, R2, ui.theme.plate);
            ui.draw.text_in(m.inset2(6.0, 0.0), &text, T10, ui.theme.text_1, Align::Left);
        }
        ui.node(Wid::NONE, "nview.flip", cell, Role::Image, tr("nview.flip").text, |n| {
            n.value(format!("{at} {text}"));
        });
        ui.repaint_after((1.0 / pace) as f32);
    }
    fn header(&mut self, ui: &mut Ui, s: &mut Session, q: &SequenceRef, f: &Arc<ViewerFrame>, r: Rect, i: usize) {
        let t = ui.theme;
        ui.draw.rect(r, t.bg_panel);
        let mut r = r.inset2(6.0, 0.0);
        let v = s.viewer.nodes.views[i].clone();
        let name = |n: Option<(Id, Id)>| n.and_then(|(c, n)| s.comp_node(c, n)).map(crate::comp::node_name).unwrap_or_default();
        let names = [name(v.buffers[0]), name(v.buffers[1])];
        let b = |ui: &mut Ui, r: &mut Rect, w: f32| { let x = r.cut_l(w); r.cut_l(2.0); let _ = ui; x.mid_strip(dim::CTL_S) };
        let caption = trf("nview.n", &[("n", &(i + 1).to_string())]);
        ui.draw.text_elided(r.cut_l(64.0), &caption, T11, t.text_2, Align::Left, Elide::End);
        for k in 0..2 {
            let x = b(ui, &mut r, 22.0);
            let key = if k == 0 { "nview.a" } else { "nview.b" };
            let o = Button::new(Caption::keyed(key, if k == 0 { "A" } else { "B" })).small().on(v.shown == k).at(x).show(ui);
            ui.tooltip(&o, &format!("{} {}", tr(key).text, names[k]), None, None);
            if o.clicked {
                s.viewer.nodes.views[i].shown = k;
            }
        }
        if IconButton::new("wipe", tr("nview.split")).small().on(v.split).at(b(ui, &mut r, 22.0)).show(ui).clicked {
            s.viewer.nodes.views[i].split = !v.split;
        }
        let o = IconButton::new("rgb_mixer", tr("nview.channel")).small().on(v.channel.is_some()).menu().at(b(ui, &mut r, 22.0)).show(ui);
        let menu = || CHANNELS.iter().fold(Menu::new(), |m, c| m.item(&format!("{c:?}"), super::header::channel_name(*c)).checked(v.channel.unwrap_or(Channel::Color) == *c));
        if let Some(x) = ui.menu_button(&o, menu) {
            s.viewer.nodes.views[i].channel = CHANNELS.into_iter().find(|c| format!("{c:?}") == x && *c != Channel::Color);
        }
        if IconButton::new("lut", tr("nview.lut")).small().on(!v.no_lut).at(b(ui, &mut r, 22.0)).show(ui).clicked {
            s.viewer.nodes.views[i].no_lut = !v.no_lut;
        }
        if IconButton::new("crop", tr("nview.roi")).small().on(v.roi.is_some() || v.choosing).at(b(ui, &mut r, 22.0)).show(ui).clicked {
            let x = &mut s.viewer.nodes.views[i];
            if x.roi.is_some() || x.choosing {
                (x.roi, x.choosing) = (None, false)
            } else {
                x.choosing = true
            }
        }
        let o = IconButton::new("place_on_top", tr("nview.sub")).small().on(v.sub != Sub::Off).menu().at(b(ui, &mut r, 22.0)).show(ui);
        const SUBS: [(Sub, &str); 4] = [(Sub::Off, "nview.sub_off"), (Sub::Other, "nview.sub_other"), (Sub::Result, "nview.sub_result"), (Sub::Map, "nview.sub_map")];
        let menu = || SUBS.iter().fold(Menu::new(), |m, x| m.item(x.1, tr(x.1).text).checked(v.sub == x.0));
        if let Some(x) = ui.menu_button(&o, menu) {
            s.viewer.nodes.views[i].sub = SUBS.iter().find(|y| y.1 == x).map_or(Sub::Off, |y| y.0);
        }
        if IconButton::new("loop", tr("nview.flip")).small().on(v.flip.is_some()).at(b(ui, &mut r, 22.0)).show(ui).clicked {
            let flip = match (&v.flip, v.node()) {
                (None, Some(n)) => stretch(s, q, n, f.t).map(|(from, frames)| Flip { from, frames, since: ui.time(), node: n }),
                _ => None,
            };
            s.viewer.nodes.views[i].flip = flip;
        }
        if i == 0 {
            if IconButton::new("close", tr("nview.close")).small().at(r.cut_r(22.0).mid_strip(dim::CTL_S)).show(ui).clicked {
                s.viewer.nodes.on = false;
            }
            if IconButton::new("split_screen", tr("nview.one")).small().on(!s.viewer.nodes.one).at(r.cut_r(22.0).mid_strip(dim::CTL_S)).show(ui).clicked {
                s.viewer.nodes.one = !s.viewer.nodes.one;
            }
        }
        ui.draw.text_elided(r, &names[v.shown.min(1)], T11, t.text_1, Align::Left, Elide::End);
    }
}
/// Of which frames a flipbook is: from in to out, as far as the clip shows the composition; without marks around the playhead.
fn stretch(s: &Session, q: &Sequence, node: (Id, Id), t: Time) -> Option<(Time, usize)> {
    let (clip, _) = user(s, q, node.0, t)?;
    let c = q.clip(clip)?;
    let (i, o) = crate::verbs::time::marks(s, crate::session::Axis::Timeline);
    let rate = q.rate;
    let (a, b) = match (i, o) {
        (None, None) => (t.max(c.start), c.end()),
        _ => (i.unwrap_or(c.start).max(c.start), o.unwrap_or(c.end()).min(c.end())),
    };
    let n = (rate.to_frame_round(b) - rate.to_frame_round(a)).clamp(0, FRAMES as i64) as usize;
    (n > 0).then_some((a, n))
}
