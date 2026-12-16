//! Notes, underlays and bookmarks of the graph of a composition (comp-organize): they lie behind the cards. A note says something, an underlay holds the
//! nodes that lie in it when it is moved, a bookmark is a view that can be gone back to.
use crate::session::Session;
use pn_model::comp::{Comp, GraphNote, GraphNoteKind};
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use serde_json::{Map, Value, json};

type Id = pn_base::Id;

pub const STRINGS: &[Entry] = &[
    ("marks.note", "Note", "便签"),
    ("marks.underlay", "Underlay", "底板"),
    ("marks.bookmark", "Bookmark", "书签"),
    ("marks.move", "Move note", "移动便签"),
    ("marks.size", "Size of note", "便签大小"),
    ("marks.text", "Text", "文字"),
    ("marks.edit", "Edit text", "编辑文字"),
    ("marks.remove", "Remove note", "移除便签"),
    ("marks.color", "Colour", "颜色"),
    ("marks.go", "Go to bookmark", "前往书签"),
];
pub fn key(kind: &str) -> &'static str {
    match kind {
        "underlay" => "marks.underlay",
        "bookmark" => "marks.bookmark",
        _ => "marks.note",
    }
}
const HEAD: f32 = 20.0;
struct Drag {
    id: Id,
    size: bool,
    base: [f32; 4],
    nodes: Vec<(Id, Vec2)>,
    last: [f32; 4],
}
#[derive(Default)]
pub struct Marks {
    drag: Option<Drag>,
    edit: Option<(Id, String, bool)>,
    menu: Id,
}
impl Marks {
    /// The text of a new one is typed at once.
    pub fn edit(&mut self, id: Id) {
        self.edit = Some((id, String::new(), true))
    }
}
pub enum Act {
    Place(Id, [f32; 4], Vec<(Id, Vec2)>, bool, EditPhase),
    Text(Id, String),
    Menu,
    Go([f32; 4]),
    /// The nodes that lie in an underlay, which a double-click opens.
    Choose(Vec<Id>),
}
fn color(ui: &Ui, m: &GraphNote) -> Color {
    LABELS.iter().find(|l| l.id == m.color).map_or(if m.kind == GraphNoteKind::Underlay { ui.theme.line_strong } else { ui.theme.accent }, |l| l.chip(ui.theme))
}
pub fn draw(ui: &mut Ui, area: Rect, v: &View, g: &Comp, at: &dyn Fn(Id) -> Vec2, st: &mut Marks, acts: &mut Vec<Act>) {
    let k = v.zx as f32;
    // what is large lies below
    let mut order: Vec<&GraphNote> = g.marks.iter().collect();
    order.sort_by(|a, b| (b.kind == GraphNoteKind::Underlay).cmp(&(a.kind == GraphNoteKind::Underlay)).then((b.rect[2] * b.rect[3]).total_cmp(&(a.rect[2] * a.rect[3]))));
    for m in order {
        let book = m.kind == GraphNoteKind::Bookmark;
        let r = if book { [m.rect[0], m.rect[1], 110.0, HEAD] } else { m.rect };
        let r = v.rect(area, rect(r[0], r[1], r[2], r[3]));
        let c = color(ui, m);
        let name = if m.text.is_empty() { tr(key(match m.kind { GraphNoteKind::Underlay => "underlay", GraphNoteKind::Bookmark => "bookmark", GraphNoteKind::Note => "note" })).text } else { m.text.as_str() };
        let head = rect(r.x, r.y, r.w, (HEAD * k).min(r.h));
        let t = ui.theme;
        match m.kind {
            GraphNoteKind::Underlay => {
                ui.draw.rrect(r, R4, Color { a: 0.10, ..c });
                ui.draw.rrect(head, R4, Color { a: 0.35, ..c });
                ui.draw.stroke(r, R4, ui.draw.hair(), Color { a: 0.6, ..c });
            }
            GraphNoteKind::Note => {
                ui.draw.rrect(r, R4, t.bg_raised);
                ui.draw.rect(rect(r.x, r.y, 3.0, r.h), c);
                ui.draw.stroke(r, R4, ui.draw.hair(), t.line_firm);
            }
            GraphNoteKind::Bookmark => {
                ui.draw.rrect(r, R4, t.bg_raised);
                ui.draw.rect(rect(r.x, r.y, 3.0, r.h), c);
            }
        }
        // where it is taken hold of: a note as a whole, an underlay by its head (nodes lie on the rest)
        let hold = if m.kind == GraphNoteKind::Underlay { head } else { r };
        let id = ui.make_id(("mark", m.id));
        let o = ui.interact(hold, id, Sense::CLICK | Sense::DRAG);
        ui.tooltip(&o, name, None, None);
        if st.edit.as_ref().is_none_or(|e| e.0 != m.id) && k >= 0.5 {
            let inner = if m.kind == GraphNoteKind::Note { r.inset2(8.0, 4.0) } else { head.inset2(6.0, 0.0) };
            if m.kind == GraphNoteKind::Note {
                let lines = ((inner.h / 14.0).floor() as usize).max(1);
                ui.draw.push_clip(inner);
                ui.draw.text_wrapped(inner, name, T11, if m.text.is_empty() { t.text_3 } else { t.text_1 }, Align::Left, lines);
                ui.draw.pop_clip();
            } else {
                ui.draw.text_elided(inner, name, T11, t.text_1, Align::Left, Elide::End);
            }
        }
        // a double-click opens it: a note what it says, for typing; an underlay what lies in it, chosen. It never names an underlay (G-18): its menu
        // does
        if o.double_clicked && m.kind == GraphNoteKind::Underlay {
            let inside = |p: Vec2| p.x >= m.rect[0] && p.y >= m.rect[1] && p.x <= m.rect[0] + m.rect[2] && p.y <= m.rect[1] + m.rect[3];
            acts.push(Act::Choose(g.nodes.iter().filter(|n| inside(at(n.id))).map(|n| n.id).collect()));
        } else if o.double_clicked && !book {
            st.edit = Some((m.id, m.text.clone(), true));
        } else if o.clicked && book {
            acts.push(Act::Go(m.rect));
        }
        if o.right_clicked {
            st.menu = m.id;
            acts.push(Act::Menu);
        }
        // a corner sizes it
        let mut size = None;
        if !book {
            let h = rect(r.r() - 10.0, r.b() - 10.0, 10.0, 10.0);
            let sid = ui.make_id(("mark.size", m.id));
            let o = ui.interact(h, sid, Sense::CLICK | Sense::DRAG);
            if o.hovered || o.held {
                ui.draw.line(vec2(h.x, h.b()), vec2(h.r(), h.y), 1.5, t.text_2);
            }
            size = Some(o);
        }
        for (o, sized) in [(Some(o), false), (size, true)] {
            let Some(o) = o else { continue };
            if o.drag_started {
                let inside = |p: Vec2| p.x >= m.rect[0] && p.y >= m.rect[1] && p.x <= m.rect[0] + m.rect[2] && p.y <= m.rect[1] + m.rect[3];
                let nodes = if m.kind == GraphNoteKind::Underlay && !sized { g.nodes.iter().map(|n| (n.id, at(n.id))).filter(|n| inside(n.1)).collect() } else { vec![] };
                st.drag = Some(Drag { id: m.id, size: sized, base: m.rect, nodes, last: m.rect });
            }
            let Some(d) = st.drag.as_mut().filter(|d| d.id == m.id && d.size == sized) else { continue };
            let by = o.total * (1.0 / k);
            let to = if sized { [d.base[0], d.base[1], (d.base[2] + by.x).max(60.0).round(), (d.base[3] + by.y).max(HEAD).round()] } else { [(d.base[0] + by.x).round(), (d.base[1] + by.y).round(), d.base[2], d.base[3]] };
            let moved = |r: [f32; 4]| -> Vec<(Id, Vec2)> { d.nodes.iter().map(|(n, p)| (*n, vec2((p.x + r[0] - d.base[0]).round(), (p.y + r[1] - d.base[1]).round()))).collect() };
            if o.drag_started {
                acts.push(Act::Place(m.id, to, moved(to), sized, EditPhase::Begin));
            }
            if o.dragging && to != d.last {
                acts.push(Act::Place(m.id, to, moved(to), sized, EditPhase::Change));
                d.last = to;
            }
            if o.cancelled {
                acts.push(Act::Place(m.id, d.base, moved(d.base), sized, EditPhase::Cancel));
                st.drag = None;
            } else if o.drag_ended {
                acts.push(Act::Place(m.id, d.last, moved(d.last), sized, EditPhase::End));
                st.drag = None;
            }
        }
        if let Some((e, text, fresh)) = st.edit.as_mut().filter(|e| e.0 == m.id) {
            let f = TextField::new(tr("marks.text")).at(rect(r.x + 4.0, r.y + 2.0, (r.w - 8.0).max(80.0), dim::CTL_S)).show(ui, text);
            if std::mem::take(fresh) {
                ui.set_focus(f.id, false);
            } else if f.ended || f.cancelled || f.focus_lost {
                let (e, text) = (*e, text.clone());
                if !f.cancelled && text != m.text {
                    acts.push(Act::Text(e, text));
                }
                st.edit = None;
            }
        }
        ui.node(id, ("mark", m.id), r, Role::Button, name, |n| {
            n.value(m.text.clone());
        });
    }
}
/// What was done to them. A part of the graph that is gone to.
pub fn act(ui: &mut Ui, s: &mut Session, comp: &Comp, group: Id, g: &Comp, st: &mut Marks, acts: Vec<Act>) -> Option<[f32; 4]> {
    let c = comp.id;
    let within = |mut a: Value| {
        if group != 0 {
            a["group"] = json!(group)
        }
        a
    };
    let label = |k: &'static str| format!("{} · {}", tr(k).text, comp.name);
    let mid = ui.id_of("marks.menu");
    let mut go = None;
    for a in acts {
        match a {
            Act::Place(id, r, nodes, sized, phase) => {
                let mut ops = vec![json!({"tool": "comp", "args": within(json!({"op": "annotate", "comp": c, "mark": id, "rect": r}))})];
                if !nodes.is_empty() {
                    let pos: Map<String, Value> = nodes.iter().map(|(n, p)| (n.to_string(), json!([p.x, p.y]))).collect();
                    ops.push(json!({"tool": "comp", "args": {"op": "move", "comp": c, "positions": pos}}));
                }
                s.set(ui, phase, &label(if sized { "marks.size" } else { "marks.move" }), "batch", json!({"ops": ops}));
            }
            Act::Text(id, t) => {
                s.run(ui, "comp", within(json!({"op": "annotate", "comp": c, "mark": id, "text": t, "label": label("marks.text")})));
            }
            Act::Menu => ui.open_context_menu(mid),
            Act::Go(r) => go = Some(r),
            Act::Choose(nodes) => {
                s.sub.set(nodes.iter().map(|n| crate::objects::Obj::CompNode(c, *n)));
                s.sub.lead = nodes.last().map(|n| crate::objects::Obj::CompNode(c, *n));
                ui.relayout();
            }
        }
    }
    if ui.popup_open(mid) {
        let Some(m) = g.marks.iter().find(|m| m.id == st.menu).cloned() else { return go };
        let menu = || {
            let colors = LABELS.iter().fold(Menu::new(), |x, l| x.item(&format!("color.{}", l.id), pick(l.en, l.zh)).checked(m.color == l.id));
            Menu::new().item("edit", tr("marks.edit").text).sub(format!("{}##color", tr("marks.color").text), colors).sep().item("remove", tr("marks.remove").text)
        };
        if let Some(x) = ui.context_menu_at(mid, menu) {
            match x.as_str() {
                "edit" => st.edit = Some((m.id, m.text.clone(), true)),
                "remove" => {
                    s.run(ui, "comp", within(json!({"op": "annotate", "comp": c, "mark": m.id, "remove": true, "label": label("marks.remove")})));
                }
                x => {
                    if let Some(l) = x.strip_prefix("color.") {
                        s.run(ui, "comp", within(json!({"op": "annotate", "comp": c, "mark": m.id, "color": if m.color == l { "" } else { l }, "label": label("marks.color")})));
                    }
                }
            }
        }
    }
    go
}
