//! Dockable panels and saved workspaces (C-19, 4.4).
use super::*;
use crate::core::{Cursor, RectExt, Sense};
use crate::i18n::tr;
use crate::render::Align;
use crate::text::Elide;
use crate::theme::*;
use pn_base::{Rect, rect, vec2};
use std::fmt::Write;

/// Layout tree of dockable panels.
#[derive(Clone, Debug, PartialEq)]
pub enum DockNode {
    Split { horizontal: bool, kids: Vec<(f32, DockNode)> },
    Tabs { panels: Vec<String>, active: usize },
}
/// Dock area: panels in tab groups that can be dragged between groups and to the edges of other groups.
#[derive(Clone, Debug, PartialEq)]
pub struct Dock {
    pub root: DockNode,
    pub maximized: Option<String>,
}
/// Payload of a dragged dock tab.
struct DockDrag(String);
impl Dock {
    pub fn new(root: DockNode) -> Dock {
        Dock { root, maximized: None }
    }
    pub fn tabs(p: &[&str]) -> DockNode {
        DockNode::Tabs { panels: p.iter().map(|s| s.to_string()).collect(), active: 0 }
    }
    pub fn split(horizontal: bool, kids: Vec<(f32, DockNode)>) -> DockNode {
        DockNode::Split { horizontal, kids }
    }
    /// Compact text form for saved workspaces: `h(0.3:[media,fx],0.7:v(0.6:[viewer],0.4:[timeline]))`.
    pub fn save(&self) -> String {
        fn w(n: &DockNode, o: &mut String) {
            match n {
                DockNode::Tabs { panels, active } => {
                    let _ = write!(
                        o,
                        "[{}",
                        panels
                            .iter()
                            .enumerate()
                            .map(|(i, p)| if i == *active { format!("*{p}") } else { p.clone() })
                            .collect::<Vec<_>>()
                            .join(",")
                    );
                    o.push(']');
                }
                DockNode::Split { horizontal, kids } => {
                    o.push(if *horizontal { 'h' } else { 'v' });
                    o.push('(');
                    for (i, (f, k)) in kids.iter().enumerate() {
                        if i > 0 {
                            o.push(',');
                        }
                        let _ = write!(o, "{f:.4}:");
                        w(k, o);
                    }
                    o.push(')');
                }
            }
        }
        let mut o = String::new();
        w(&self.root, &mut o);
        o
    }
    pub fn load(s: &str) -> Option<Dock> {
        fn p(b: &[u8], i: &mut usize, depth: u32) -> Option<DockNode> {
            if depth > 16 {
                return None;
            }
            match *b.get(*i)? {
                b'[' => {
                    *i += 1;
                    let st = *i;
                    while *b.get(*i)? != b']' {
                        *i += 1;
                    }
                    let s = std::str::from_utf8(&b[st..*i]).ok()?;
                    *i += 1;
                    let mut active = 0;
                    let panels: Vec<String> = s
                        .split(',')
                        .filter(|x| !x.is_empty())
                        .enumerate()
                        .map(|(n, x)| {
                            if let Some(x) = x.strip_prefix('*') {
                                active = n;
                                x.to_string()
                            } else {
                                x.to_string()
                            }
                        })
                        .collect();
                    (!panels.is_empty()).then_some(DockNode::Tabs { panels, active })
                }
                c @ (b'h' | b'v') => {
                    *i += 1;
                    if *b.get(*i)? != b'(' {
                        return None;
                    }
                    *i += 1;
                    let mut kids = vec![];
                    loop {
                        let st = *i;
                        while *b.get(*i)? != b':' {
                            *i += 1;
                        }
                        let f: f32 = std::str::from_utf8(&b[st..*i]).ok()?.parse().ok()?;
                        *i += 1;
                        kids.push((f.clamp(0.01, 1.0), p(b, i, depth + 1)?));
                        match *b.get(*i)? {
                            b',' => *i += 1,
                            b')' => {
                                *i += 1;
                                break;
                            }
                            _ => return None,
                        }
                    }
                    Some(DockNode::Split { horizontal: c == b'h', kids })
                }
                _ => None,
            }
        }
        let mut i = 0;
        let root = p(s.as_bytes(), &mut i, 0)?;
        (i == s.len()).then_some(Dock { root, maximized: None })
    }
    pub fn panels(&self) -> Vec<String> {
        fn f(n: &DockNode, o: &mut Vec<String>) {
            match n {
                DockNode::Tabs { panels, .. } => o.extend(panels.iter().cloned()),
                DockNode::Split { kids, .. } => kids.iter().for_each(|k| f(&k.1, o)),
            }
        }
        let mut o = vec![];
        f(&self.root, &mut o);
        o
    }
    /// Remove a panel; empty groups disappear.
    pub fn close(&mut self, panel: &str) {
        fn f(n: &mut DockNode, p: &str) -> bool {
            match n {
                DockNode::Tabs { panels, active } => {
                    if let Some(i) = panels.iter().position(|x| x == p) {
                        panels.remove(i);
                        *active = (*active).min(panels.len().saturating_sub(1));
                        if i < *active {
                            *active -= 1;
                        }
                    }
                    panels.is_empty()
                }
                DockNode::Split { kids, .. } => {
                    kids.retain_mut(|k| !f(&mut k.1, p));
                    if kids.len() == 1 {
                        *n = kids.pop().unwrap().1;
                        return false;
                    }
                    let sum: f32 = kids.iter().map(|k| k.0).sum();
                    kids.iter_mut().for_each(|k| k.0 /= sum.max(1e-4));
                    kids.is_empty()
                }
            }
        }
        if self.panels().len() > 1 {
            f(&mut self.root, panel);
        }
    }
    /// Show a panel's tab.
    pub fn focus(&mut self, panel: &str) {
        fn f(n: &mut DockNode, p: &str) {
            match n {
                DockNode::Tabs { panels, active } => {
                    if let Some(i) = panels.iter().position(|x| x == p) {
                        *active = i;
                    }
                }
                DockNode::Split { kids, .. } => kids.iter_mut().for_each(|k| f(&mut k.1, p)),
            }
        }
        f(&mut self.root, panel);
    }
    /// Insert a panel into the group holding `near` (edge None) or split that group on a side.
    pub fn insert(&mut self, panel: &str, near: &str, edge: Option<Edge>) {
        fn f(n: &mut DockNode, p: &str, near: &str, e: Option<Edge>) -> bool {
            match n {
                DockNode::Tabs { panels, active } => {
                    let Some(i) = panels.iter().position(|x| x == near) else { return false };
                    match e {
                        None => {
                            panels.insert(i + 1, p.into());
                            *active = i + 1;
                        }
                        Some(e) => {
                            let old = std::mem::replace(n, DockNode::Tabs { panels: vec![p.into()], active: 0 });
                            let new = std::mem::replace(n, DockNode::Tabs { panels: vec![], active: 0 });
                            let h = matches!(e, Edge::Left | Edge::Right);
                            let kids = if matches!(e, Edge::Left | Edge::Top) {
                                vec![(0.5, new), (0.5, old)]
                            } else {
                                vec![(0.5, old), (0.5, new)]
                            };
                            *n = DockNode::Split { horizontal: h, kids };
                        }
                    }
                    true
                }
                DockNode::Split { kids, .. } => kids.iter_mut().any(|k| f(&mut k.1, p, near, e)),
            }
        }
        f(&mut self.root, panel, near, edge);
    }
    /// Draw the dock. `info(panel)` gives (title, icon); `body(ui, panel, rect)` draws a panel's content.
    pub fn show(&mut self, ui: &mut Ui, r: Rect, info: &dyn Fn(&str) -> (String, &'static str), body: &mut dyn FnMut(&mut Ui, &str, Rect)) {
        let mut act: Option<Act> = None;
        if let Some(p) = self.maximized.clone().filter(|p| self.panels().contains(p)) {
            let mut n = DockNode::Tabs { panels: vec![p], active: 0 };
            group(ui, r, &mut n, info, body, &mut act, true);
        } else {
            self.maximized = None;
            node(ui, r, &mut self.root, info, body, &mut act, "dock");
        }
        match act {
            Some(Act::Move(p, near, e)) if p != near || e.is_some() => {
                let alone = matches!(&self.root, DockNode::Tabs { panels, .. } if panels.len() == 1);
                if !alone {
                    // Splitting a group with its own only tab would do nothing.
                    let same_only = {
                        fn only(n: &DockNode, p: &str) -> bool {
                            match n {
                                DockNode::Tabs { panels, .. } => panels.len() == 1 && panels[0] == p,
                                DockNode::Split { kids, .. } => kids.iter().any(|k| only(&k.1, p)),
                            }
                        }
                        p == near && only(&self.root, &p)
                    };
                    if !same_only {
                        let near = if p == near { self.sibling(&p).unwrap_or(near) } else { near };
                        self.close(&p);
                        self.insert(&p, &near, e);
                        ui.relayout();
                    }
                }
            }
            Some(Act::Maximize(p)) => {
                self.maximized = if self.maximized.is_some() { None } else { Some(p) };
                ui.relayout();
            }
            Some(Act::Reorder(p, to)) => {
                fn f(n: &mut DockNode, p: &str, to: usize) {
                    match n {
                        DockNode::Tabs { panels, active } => {
                            if let Some(i) = panels.iter().position(|x| x == p) {
                                let x = panels.remove(i);
                                let to = to.min(panels.len());
                                panels.insert(to, x);
                                *active = to;
                            }
                        }
                        DockNode::Split { kids, .. } => kids.iter_mut().for_each(|k| f(&mut k.1, p, to)),
                    }
                }
                f(&mut self.root, &p, to);
                ui.relayout();
            }
            _ => {}
        }
    }
    fn sibling(&self, p: &str) -> Option<String> {
        fn f(n: &DockNode, p: &str) -> Option<String> {
            match n {
                DockNode::Tabs { panels, .. } if panels.iter().any(|x| x == p) => panels.iter().find(|x| *x != p).cloned(),
                DockNode::Tabs { .. } => None,
                DockNode::Split { kids, .. } => kids.iter().find_map(|k| f(&k.1, p)),
            }
        }
        f(&self.root, p)
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}
enum Act {
    Move(String, String, Option<Edge>),
    Maximize(String),
    Reorder(String, usize),
}
fn node(
    ui: &mut Ui,
    r: Rect,
    n: &mut DockNode,
    info: &dyn Fn(&str) -> (String, &'static str),
    body: &mut dyn FnMut(&mut Ui, &str, Rect),
    act: &mut Option<Act>,
    path: &str,
) {
    match n {
        DockNode::Tabs { .. } => group(ui, r, n, info, body, act, false),
        DockNode::Split { horizontal, kids } => {
            let horizontal = *horizontal;
            let total = if horizontal { r.w } else { r.h } - dim::GUTTER * (kids.len() - 1) as f32;
            let sum: f32 = kids.iter().map(|k| k.0).sum::<f32>().max(1e-4);
            let mut at = 0.0;
            let mut rects = vec![];
            for (i, k) in kids.iter().enumerate() {
                let e = if i + 1 == kids.len() { total } else { ((at + k.0 / sum * total).round()).min(total) };
                let o = at + i as f32 * dim::GUTTER;
                rects.push(if horizontal { rect(r.x + o, r.y, e - at, r.h) } else { rect(r.x, r.y + o, r.w, e - at) });
                at = e;
            }
            let t = ui.theme;
            for i in 0..kids.len().saturating_sub(1) {
                let g = if horizontal { rect(rects[i].r(), r.y, dim::GUTTER, r.h) } else { rect(r.x, rects[i].b(), r.w, dim::GUTTER) };
                let id = ui.make_id((path, i));
                let hit = if horizontal { g.inset2(-3.0, 0.0) } else { g.inset2(0.0, -3.0) };
                let cur = if horizontal { Cursor::ResizeH } else { Cursor::ResizeV };
                ui.draw.rect(g, t.line_gap);
                let o = ui.grip(hit, |ui| {
                    let o = ui.interact(hit, id, Sense::CLICK | Sense::DRAG).cursor(ui, cur);
                    if o.hovered || o.held {
                        let c = if o.held { t.accent } else { t.line_strong };
                        ui.draw.rect(g, c);
                        ui.draw.slit_dir(g.center(), 3.0, 24.0, !horizontal, c, None);
                    }
                    o
                });
                let pulled = ui.edge(id, g);
                if o.drag_started || pulled != 0.0 {
                    *ui.state::<(f32, f32)>(id) = (kids[i].0, kids[i + 1].0);
                }
                // (Esc in the middle: as wide as before)
                if ui.taken_back(&o) {
                    if o.dragging {
                        (kids[i].0, kids[i + 1].0) = *ui.state::<(f32, f32)>(id);
                    }
                } else if o.dragging || pulled != 0.0 {
                    let (a, b) = *ui.state::<(f32, f32)>(id);
                    let d = match pulled {
                        0.0 if horizontal => o.total.x,
                        0.0 => o.total.y,
                        d => d,
                    } / total
                        * sum;
                    let min = (120.0 / total * sum).min((a + b) * 0.45);
                    let d = d.clamp(min - a, b - min);
                    kids[i].0 = a + d;
                    kids[i + 1].0 = b - d;
                    ui.relayout();
                }
                // as two panels come beside each other: each has a half (G-31)
                if o.double_clicked {
                    let half = (kids[i].0 + kids[i + 1].0) * 0.5;
                    (kids[i].0, kids[i + 1].0) = (half, half);
                    ui.relayout();
                }
                ui.node(id, (path, i), g, Role::Splitter, if horizontal { tr("ui.splitter_h") } else { tr("ui.splitter_v") }.text, |nd| {
                    nd.hit(hit);
                    nd.min_hit = 7.0;
                });
            }
            for (i, k) in kids.iter_mut().enumerate() {
                node(ui, rects[i], &mut k.1, info, body, act, &format!("{path}.{i}"));
            }
        }
    }
}
fn group(
    ui: &mut Ui,
    r: Rect,
    n: &mut DockNode,
    info: &dyn Fn(&str) -> (String, &'static str),
    body: &mut dyn FnMut(&mut Ui, &str, Rect),
    act: &mut Option<Act>,
    max: bool,
) {
    let DockNode::Tabs { panels, active } = n else { return };
    let t = ui.theme;
    *active = (*active).min(panels.len() - 1);
    let infos: Vec<(String, &'static str)> = panels.iter().map(|p| info(p)).collect();
    let cur = panels[*active].clone();
    let gid = ui.id_of(("group", cur.as_str()));
    ui.draw.rect(r, t.bg_panel);
    ui.draw.push_clip(r);
    let mut b = r;
    let head = b.cut_t(dim::HEADER);
    ui.draw.rect(head, t.bg_header);
    let hair = ui.draw.hair();
    ui.draw.rect(rect(head.x, head.b() - hair, head.w, hair), t.bg_app);
    ui.panel_scope(gid, |ui| {
        ui.interact(r, gid, Sense::CLICK);
        let marked = ui.panel_marked();
        let mut x = head.x;
        let mut tab_rects = vec![];
        for (i, p) in panels.iter().enumerate() {
            let w = (ui.draw.text.width(&infos[i].0, T11.weight(500)) + 24.0).ceil().max(44.0);
            let s = rect(x, head.y, w, head.h);
            x += w;
            tab_rects.push(s);
            let id = Id::new(("dock-tab", p.as_str()));
            let o = ui.interact(s, id, Sense::PART | Sense::DRAG);
            let on = i == *active;
            if on {
                ui.draw.rect(s, t.bg_panel);
                ui.draw.slit(vec2(s.x + 9.0, s.cy()), 2.5, 12.0, if marked { t.accent } else { t.text_3 }, None);
            }
            let ink = if on || o.hovered { t.text_1 } else { t.text_3 };
            ui.draw.text_elided(rect(s.x + 14.0, s.y, s.w - 20.0, s.h), &infos[i].0, T11.weight(500), ink, Align::Left, Elide::End);
            if o.pressed || o.clicked {
                *active = i;
                ui.relayout();
            }
            if on && ui.over(r) && ui.command("view.maximize") {
                *act = Some(Act::Maximize(p.clone()));
            }
            if !max {
                let (icon, name, key) = (infos[i].1, infos[i].0.clone(), p.clone());
                ui.drag_source(&o, || DockDrag(key), move |ui, q| ui.drag_ghost(q, icon, &name, 1));
            }
            ui.node(id, p.as_str(), s, Role::Tab, &infos[i].0, |nd| {
                nd.flag(Flags::SELECTED, on);
            });
        }
        // Drop zones.
        if let Some(d) = ui.dragged::<DockDrag>() {
            let m = ui.input.mouse;
            if ui.over(head) {
                let to = tab_rects.iter().position(|s| m.x < s.cx()).unwrap_or(panels.len());
                let lx = tab_rects.get(to).map_or(x, |s| s.x);
                ui.draw.rect(rect(lx - 1.0, head.y, 2.0, head.h), t.accent);
                if ui.drop_target::<DockDrag>(head, |_| true).is_some_and(|x| x.dropped) {
                    *act =
                        Some(if panels.contains(&d.0) { Act::Reorder(d.0.clone(), to) } else { Act::Move(d.0.clone(), cur.clone(), None) });
                }
            } else if ui.over(b) {
                let (fx, fy) = ((m.x - b.x) / b.w, (m.y - b.y) / b.h);
                let e = [(fx, Edge::Left), (1.0 - fx, Edge::Right), (fy, Edge::Top), (1.0 - fy, Edge::Bottom)]
                    .into_iter()
                    .min_by(|a, b| a.0.total_cmp(&b.0))
                    .filter(|e| e.0 < 0.25)
                    .map(|e| e.1);
                let z = match e {
                    Some(Edge::Left) => b.left_strip(b.w * 0.5),
                    Some(Edge::Right) => b.right_strip(b.w * 0.5),
                    Some(Edge::Top) => b.top_strip(b.h * 0.5),
                    Some(Edge::Bottom) => b.bottom_strip(b.h * 0.5),
                    None => b,
                };
                ui.overlay(|ui| ui.drop_mark(z));
                if ui.drop_target::<DockDrag>(b, |_| true).is_some_and(|x| x.dropped) {
                    *act = Some(Act::Move(d.0.clone(), cur.clone(), e));
                }
            }
        }
        ui.draw.push_clip(b);
        ui.push_scope(cur.as_str());
        let p = panels[*active].clone();
        ui.column(b, |ui| body(ui, &p, b));
        ui.node(gid, "", r, Role::Panel, &infos[*active].0, |nd| {
            nd.flag(Flags::SELECTED, marked);
        });
        ui.pop_scope();
        ui.draw.pop_clip();
    });
    ui.draw.pop_clip();
}
/// Named layouts stored in `ui.persist` under "workspace/<page>/<name>".
pub struct Workspaces<'a> {
    pub page: &'a str,
}
impl Workspaces<'_> {
    fn prefix(&self) -> String {
        format!("workspace/{}/", self.page)
    }
    pub fn names(&self, ui: &Ui) -> Vec<String> {
        let p = self.prefix();
        ui.persist.keys().filter_map(|k| k.strip_prefix(&p)).map(str::to_string).collect()
    }
    pub fn save(&self, ui: &mut Ui, name: &str, d: &Dock) {
        let k = format!("{}{name}", self.prefix());
        ui.persist.set(&k, d.save());
    }
    pub fn load(&self, ui: &Ui, name: &str) -> Option<Dock> {
        Dock::load(ui.persist.get(&format!("{}{name}", self.prefix()))?)
    }
    pub fn delete(&self, ui: &mut Ui, name: &str) {
        let k = format!("{}{name}", self.prefix());
        ui.persist.remove(&k);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dock_round_trip_and_edits() {
        let d = Dock::new(Dock::split(
            true,
            vec![
                (0.3, Dock::tabs(&["media", "fx"])),
                (0.7, Dock::split(false, vec![(0.6, Dock::tabs(&["viewer"])), (0.4, Dock::tabs(&["timeline"]))])),
            ],
        ));
        let s = d.save();
        assert_eq!(Dock::load(&s).unwrap(), d);
        assert!(Dock::load("h(0.3:[a]").is_none() && Dock::load("").is_none() && Dock::load("[]").is_none());
        let mut e = d.clone();
        e.close("viewer");
        assert_eq!(e.panels(), ["media", "fx", "timeline"]);
        e.insert("viewer", "timeline", Some(Edge::Top));
        assert_eq!(e.panels(), ["media", "fx", "viewer", "timeline"]);
        e.insert("inspector", "media", None);
        assert_eq!(e.panels()[1], "inspector");
        e.focus("fx");
        assert!(e.save().contains("*fx"));
        for p in ["media", "fx", "viewer", "timeline", "inspector"] {
            e.close(p);
        }
        assert_eq!(e.panels().len(), 1);
    }
}
