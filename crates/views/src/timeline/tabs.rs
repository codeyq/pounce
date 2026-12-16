//! Open timelines (6.12): each keeps its scroll, zoom and playhead; a compound clip opens as a timeline with the way back.
use super::geom::Geom;
use super::nav::fit_scale;
use super::prelude::*;
use serde_json::json;

struct Saved {
    view: TimelineView,
    t: Time,
}
#[derive(Default)]
pub struct Tabs {
    project: String,
    current: Id,
    open: Vec<Id>,
    /// From the outermost timeline to the shown compound.
    path: Vec<Id>,
    saved: HashMap<Id, Saved>,
    last_t: Time,
    /// The timeline whose menu is open.
    menu: Id,
}
impl Tabs {
    pub fn open(&self) -> &[Id] {
        &self.open
    }
    pub fn depth(&self) -> usize {
        self.path.len()
    }
    fn activate(&mut self, ui: &mut Ui, s: &mut Session, id: Id) {
        if s.seq().is_some_and(|q| q.id == id) {
            return;
        }
        s.run(ui, "timeline", json!({"op": "activate", "timeline": format!("timeline:{id}")}));
        s.sel.clear();
        s.sub.clear();
        s.held = false;
        ui.relayout();
    }
    /// Opens what a compound or multicam clip contains.
    pub fn enter(&mut self, ui: &mut Ui, s: &mut Session, id: Id) {
        if !s.f.p.sequences.contains_key(&id) {
            return;
        }
        if let Some(q) = s.seq() {
            if self.path.last() != Some(&q.id) {
                self.path = vec![q.id];
            }
        }
        self.path.push(id);
        self.activate(ui, s, id);
    }
    pub fn up(&mut self, ui: &mut Ui, s: &mut Session) -> bool {
        if self.path.len() < 2 {
            return false;
        }
        self.path.pop();
        let id = self.path[self.path.len() - 1];
        self.activate(ui, s, id);
        true
    }
    /// Closes a tab; the one beside it is shown.
    pub fn close(&mut self, ui: &mut Ui, s: &mut Session, id: Id) -> bool {
        let Some(i) = self.open.iter().position(|x| *x == id) else { return false };
        if self.open.len() < 2 {
            return false;
        }
        self.open.remove(i);
        if self.current == id {
            let next = self.open[i.min(self.open.len() - 1)];
            self.path = vec![next];
            self.activate(ui, s, next);
        }
        true
    }
    /// Keeps what belongs to the shown timeline. True when another one is shown now.
    pub fn sync(&mut self, s: &mut Session, g: &Geom) -> bool {
        let Some(q) = s.seq().cloned() else { return false };
        if self.project != s.f.p.uuid {
            *self = Tabs { project: s.f.p.uuid.clone(), ..Default::default() };
        }
        self.open.retain(|i| s.f.p.sequences.contains_key(i));
        self.path.retain(|i| s.f.p.sequences.contains_key(i));
        if self.current == q.id {
            self.last_t = s.f.t;
            return false;
        }
        let first = self.current == 0;
        if !first {
            self.saved.insert(self.current, Saved { view: s.tl.clone(), t: self.last_t });
        }
        let (w, follow) = (s.tl.width, s.tl.follow);
        match self.saved.get(&q.id) {
            Some(v) => {
                s.tl = TimelineView { width: w, follow, ..v.view.clone() };
                s.playback().seek(v.t, false);
                s.f.t = s.playback().position();
            }
            None => {
                let fresh = s.tl.scale == TimelineView::default().scale && s.tl.origin == Time::ZERO;
                if !first || fresh {
                    s.tl = TimelineView { width: w, follow, scale: fit_scale(&q, g.video.w), ..Default::default() };
                }
                if !first {
                    s.playback().seek(Time::ZERO, false);
                    s.f.t = s.playback().position();
                }
            }
        }
        if !self.open.contains(&q.id) {
            let at = self.open.iter().position(|i| *i == self.current).map_or(self.open.len(), |i| i + 1);
            self.open.insert(at, q.id);
        }
        match self.path.iter().position(|i| *i == q.id) {
            Some(i) => self.path.truncate(i + 1),
            None => self.path = vec![q.id],
        }
        self.current = q.id;
        self.last_t = s.f.t;
        true
    }
    /// The key and the entry of menus that close the tab that is shown.
    fn command(&mut self, ui: &mut Ui, s: &mut Session) {
        ui.cmds.enable("tab.close", if self.open.len() > 1 { Ok(()) } else { Err(tr("reason.only_tab").text) });
        if self.open.len() > 1 && ui.command("tab.close") {
            self.close(ui, s, self.current);
        }
    }
    /// The header row; the area below it is returned.
    pub fn show(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) -> Rect {
        self.command(ui, s);
        if self.open.len() < 2 && self.path.len() < 2 {
            return area;
        }
        let t = ui.theme;
        let mut area = area;
        let row = area.cut_t(dim::HEADER);
        ui.draw.rect(row, t.bg_header);
        let hair = ui.draw.hair();
        ui.draw.rect(rect(row.x, row.b() - hair, row.w, hair), t.bg_app);
        let names: Vec<(String, String)> = self.open.iter().map(|i| (format!("timeline:{i}"), s.f.p.sequences.glance(i).map(|q| q.name).unwrap_or_default())).collect();
        let items: Vec<Choice> = names.iter().map(|(k, n)| Choice::new(k, n)).collect();
        let Some(mut index) = self.open.iter().position(|i| Some(*i) == s.seq().map(|q| q.id)) else { return area };
        let out = pn_ui::prelude::Tabs::new(Caption::keyed("tabs", ""), &items).closable().movable().show(ui, rect(row.x, row.y, row.w * 0.7, row.h), &mut index);
        if out.changed {
            let id = self.open[index.min(self.open.len() - 1)];
            self.path = vec![id];
            self.activate(ui, s, id);
        }
        if let Some(i) = out.closed.and_then(|i| self.open.get(i).copied()) {
            self.close(ui, s, i);
        }
        // a right press shows its timeline, as a press does, and opens the timeline's menu
        if let Some(id) = out.context.and_then(|i| self.open.get(i).copied()) {
            self.path = vec![id];
            self.activate(ui, s, id);
            s.click(Obj::Timeline(id), None);
            self.menu = id;
        }
        let menu = ui.make_id("tab_menu");
        if out.context.is_some() || ui.popup_open(menu) {
            let (o, extra) = (Obj::Timeline(self.menu), crate::menus::timeline_items(s, self.menu));
            crate::menus::object_menu_at(s, ui, menu, out.context.is_some(), &o, extra);
        }
        if let Some((a, b)) = out.moved.filter(|(a, b)| *a < self.open.len() && *b < self.open.len()) {
            let x = self.open.remove(a);
            self.open.insert(b, x);
        }
        // the way back out of a compound
        if self.path.len() > 1 {
            let mut x = row.x + out.width + 16.0;
            let f = T11;
            let n = self.path.len();
            let mut go = None;
            ui.push_scope("path");
            for (i, id) in self.path.clone().into_iter().enumerate() {
                let name = s.f.p.sequences.glance(&id).map(|q| q.name).unwrap_or_default();
                let w = ui.draw.text.width(&name, f).ceil();
                let r = rect(x, row.y, w, row.h);
                let last = i + 1 == n;
                if last {
                    ui.draw.text_in(r, &name, f, t.text_1, Align::Left);
                } else {
                    let wid = ui.make_id(i);
                    let o = ui.press_row("tl.path", r, wid);
                    ui.draw.text_in(r, &name, f, if o.hovered { t.text_1 } else { t.text_2 }, Align::Left);
                    ui.node(wid, i, r, Role::Button, &name, |n| n.min_hit = 14.0);
                    if o.clicked {
                        go = Some((i, id));
                    }
                }
                x += w;
                if !last {
                    ui.draw.text_in(rect(x, row.y, 18.0, row.h), "›", f, t.text_3, Align::Center);
                    x += 18.0;
                }
            }
            ui.pop_scope();
            if let Some((i, id)) = go {
                self.path.truncate(i + 1);
                self.activate(ui, s, id);
            }
        }
        area
    }
}
