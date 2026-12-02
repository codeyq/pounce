//! Named snapshots (History, restore points): the states that were given a name stand above the ones that were kept by themselves. They are in
//! the project file; bringing one back is one step that can be undone.
use crate::session::Session;
use pn_base::{Rect, rect};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("snapshots.name", "Name this state", "给当前状态起名"),
    ("snapshots.restore", "Bring back {name}", "恢复 {name}"),
    ("snapshots.remove", "Remove {name}", "移除 {name}"),
    ("snapshots.label", "Snapshot {name}", "快照 {name}"),
];
const ROW: f32 = 28.0;
#[derive(Default)]
pub struct Snapshots {
    name: String,
}
impl Snapshots {
    /// Takes its part of the top; what is left belongs to the points.
    pub fn section(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) -> Rect {
        let t = ui.theme;
        let mut rest = area;
        let field = rest.cut_t(32.0);
        let enter = ui.input.peek_key().is_some_and(|k| k.key == Key::Enter);
        let f = TextField::new(Caption::keyed("snapshot", tr("snapshots.name").text)).placeholder(tr("snapshots.name").text).at(field.inset2(6.0, 5.0)).show(ui, &mut self.name);
        if f.ended && enter && !self.name.trim().is_empty() {
            let name = self.name.trim().to_string();
            if s.run(ui, "snapshot", json!({"op": "add", "name": name, "label": trf("snapshots.label", &[("name", &name)])})).is_some() {
                self.name.clear();
            }
        }
        let list: Vec<(String, String, u64, String)> = s.f.p.snapshots.iter().rev().map(|x| (x.uid.clone(), x.name.clone(), x.at, x.note.clone())).collect();
        if list.is_empty() {
            return rest;
        }
        let h = (ROW * list.len() as f32).min((rest.h * 0.5).max(ROW));
        let r = rest.cut_t(h);
        let mut act: Option<(usize, bool)> = None;
        VirtualList::new("snapshots", list.len(), ROW).show(ui, r, |ui, i, r| {
            let (_, name, at, note) = &list[i];
            let id = ui.make_id(("snapshot", i));
            let o = ui.interact(r, id, Sense::CLICK);
            let lit = ui.row_fill(r, false, o.hovered, false);
            ui.draw.icon(rect(r.x + 10.0, r.y, 14.0, r.h), "pin", 14.0, t.promote_if(t.text_3, lit));
            let mut b = rect(r.x + 30.0, r.y, r.w - 36.0, r.h);
            let mut looked = false;
            for (key, icon, tip, remove) in [("remove", "trash", "snapshots.remove", true), ("restore", "undo", "snapshots.restore", false)] {
                let x = b.cut_r(22.0);
                let bid = ui.make_id((key, i));
                let bo = ui.interact(x, bid, Sense::PART);
                looked |= !remove && ui.walks() && ui.has_focus(bid);
                let label = trf(tip, &[("name", name)]);
                ui.draw.icon(x, icon, 14.0, if bo.hovered { t.text_1 } else { t.promote_if(t.text_3, lit) });
                ui.tooltip(&bo, &label, None, None);
                ui.node(bid, (key, i), x, Role::Button, &label, |_| {});
                if bo.clicked {
                    act = Some((i, remove));
                }
            }
            let time = pn_base::sys::local_time(*at as i64);
            let w = ui.draw.text.width(&time, N10).ceil();
            let x = b.cut_r(w + 8.0);
            ui.draw.text_in(x, &time, N10, t.promote_if(t.text_3, lit), Align::Right);
            ui.draw.text_elided(b, name, T11, t.promote_if(t.text_1, lit), Align::Left, Elide::End);
            ui.tooltip(&o, name, None, (!note.is_empty()).then_some(note.as_str()));
            ui.node(id, ("snapshot", i), r, Role::Row, name, |n| {
                n.value(time.clone());
            });
            if o.double_clicked {
                act = Some((i, false));
            }
            if (o.hovered || looked) && !ui.pointer_busy() {
                let (uid, name) = (&list[i].0, &list[i].1);
                s.hover_preview(ui, name, &format!("snapshot/{uid}"), "snapshot", json!({"op": "restore", "id": uid}));
            }
        });
        if let Some((i, remove)) = act {
            let (uid, name, ..) = &list[i];
            let (op, key) = if remove { ("remove", "snapshots.remove") } else { ("restore", "snapshots.restore") };
            s.run(ui, "snapshot", json!({"op": op, "id": uid, "label": trf(key, &[("name", name)])}));
        }
        let hair = ui.draw.hair();
        ui.draw.rect(rect(rest.x, rest.y, rest.w, hair), t.line_soft);
        rest
    }
}
