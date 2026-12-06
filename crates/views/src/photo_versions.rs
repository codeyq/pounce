//! Versions of a photo, or of its set, in Info: one row each, seen on the photo while the pointer is on it, in use with a press. And the dot of a photo that differs from
//! its set, the photo in which spots stand out, and the brush that takes away while `D` is held.
use crate::gallery::{self, version_name};
use crate::objects::Obj;
use crate::session::Session;
use pn_commands::tools::color::{group_state, versions_of};
use pn_commands::tools::photo_copy;
use pn_model::Clip;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("look.versions", "Versions", "版本"),
    ("look.differs", "It differs from its group. Press: as the group", "与所在分组不同。点按：恢复与分组一致"),
    ("look.as_set", "As its group", "与分组一致"),
    ("look.spots", "Show spots", "突出斑点"),
];
type Num = pn_base::Id;
/// Whose versions are shown, what they are called, and which one is in use.
fn list(s: &Session, c: &Clip) -> (Num, Vec<(String, bool)>) {
    if let Some(g) = s.group_shown() {
        let (now, v) = group_state(g);
        return (g.id, v.iter().enumerate().map(|(i, v)| (version_name(&v.name, i), i == now)).collect());
    }
    (c.id, versions_of(&s.f.p, c).iter().enumerate().map(|(i, v)| (version_name(&v.name, i), v.current)).collect())
}
/// The section of the tab Info.
pub fn ui(ui: &mut Ui, s: &mut Session, c: &Clip) {
    if !crate::photo_desk::head(ui, "look.versions") {
        return;
    }
    let (owner, all) = list(s, c);
    for (i, (name, on)) in all.iter().enumerate().filter(|_| all.len() > 1) {
        let r = ui.alloc_fill(dim::ROW).inset2(dim::PAD, 1.0);
        let key = format!("version.{i}");
        let o = crate::photo_desk::line(ui, &key, name, *on, r);
        let v = Obj::Version(owner, i as u32);
        if o.hovered && !on && !s.dragging() && let Some((tool, a)) = gallery::preview(s, &v) {
            s.hover_preview(ui, name, &key, tool, a)
        }
        if o.clicked && !on {
            // (of several photos each goes to its own of that number, where it has one)
            let others: Vec<_> = crate::photo_desk::all(s, c).into_iter().skip(1).filter(|x| owner == c.id && versions_of(&s.f.p, x).len() > i).collect();
            if others.is_empty() {
                gallery::put(ui, s, &v);
                continue;
            }
            let calls = std::iter::once(c.id).chain(others.iter().map(|x| x.id)).map(|k| gallery::version_call(s, k, i as u32, json!({"op": "select", "clips": [format!("clip:{k}")]})));
            let ops: Vec<_> = calls.map(|a| json!({"tool": "grade_version", "args": a})).collect();
            s.run(ui, "batch", json!({"ops": ops, "label": format!("{name} · {}", crate::photo_parts::photos(ops.len()))}));
        }
    }
    let r = ui.alloc_fill(dim::ROW).inset2(dim::PAD, 1.0);
    Button::cmd("version.new").small().at(r).show(ui);
}
/// A photo that differs from its set has a dot; a press gives it back to the set.
pub fn dot(ui: &mut Ui, s: &mut Session, c: &Clip, r: Rect) {
    let all: Vec<_> = crate::photo_desk::all(s, c).into_iter().filter(|c| photo_copy::differs(&s.f.p, c)).collect();
    if all.is_empty() {
        return;
    }
    let b = rect(r.x, r.cy() - 8.0, 16.0, 16.0);
    let id = ui.make_id("differs");
    let o = ui.interact(b, id, Sense::CLICK);
    ui.draw.circle(b.center(), if o.hovered { 4.0 } else { 3.0 }, ui.theme.accent);
    let text = tr("look.differs").text;
    ui.tooltip(&o, text, None, None);
    ui.node(id, "differs", b, Role::Button, text, |_| {});
    if o.clicked {
        let name = if let [one] = &all[..] { one.name.clone() } else { crate::photo_parts::photos(all.len()) };
        // (each to its own)
        let ops: Vec<_> = all.iter().map(|c| json!({"tool": "photo", "args": {"op": "join", "ids": [format!("clip:{}", c.id)], "to": format!("group:{}", c.group)}})).collect();
        s.run(ui, "batch", json!({"ops": ops, "label": format!("{} · {name}", tr("look.as_set").text)}));
    }
}
/// Dust is hard to see on a photo as it is: grey and with all of its contrast it stands out. (The photo itself stays as it is.)
pub fn spots(ui: &mut Ui, s: &mut Session, c: &Clip, hovered: bool) {
    let id = Id::new("photo.spots");
    let mut on = *ui.state::<bool>(id);
    let r = ui.alloc_fill(24.0);
    Checkbox::new(crate::desk::cap("look.spots")).at(r).show(ui, &mut on);
    *ui.state::<bool>(id) = on;
    if (on || hovered) && !s.dragging() {
        let a = json!({"op": "edit", "ids": [format!("clip:{}", c.id)], "alone": true, "values": SPOTS.iter().map(|(k, v)| (k.to_string(), json!(v))).collect::<serde_json::Map<_, _>>()});
        let key = format!("spots.{}", c.id);
        s.hover_preview(ui, tr("look.spots").text, &key, "photo", a)
    }
}
const SPOTS: [(&str, f64); 4] = [("black_and_white", 100.0), ("clarity", 100.0), ("dehaze", 100.0), ("contrast", 60.0)];
#[cfg(test)]
mod tests {
    #[test]
    fn what_stands_out_can_be_asked_for() {
        let names: Vec<&str> = super::SPOTS.iter().map(|s| s.0).collect();
        assert!(names.iter().all(|n| pn_commands::tools::photo_effects::ALL.iter().any(|e| e.0 == *n) || pn_model::schemas::node().def(n).is_some()), "{names:?}");
    }
}
