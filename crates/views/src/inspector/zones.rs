//! Places for media in a composition on a clip (the drop zones of a template, title-templates): what is in each of them, filled from its list or by dropping media on
//! its row. Seen in the viewer while it is lit (G-81).
use super::grid::{Grid, Head, labelled};
use crate::objects::*;
use crate::session::Session;
use pn_model::*;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use serde_json::{Value, json};

pub const STRINGS: &[Entry] = &[("zones.title", "Media zones", "媒体位置"), ("zones.empty", "Empty", "空")];
/// Media that a list offers.
const MOST: usize = 200;

pub fn show(g: &mut Grid, ui: &mut Ui, s: &mut Session, objs: &[Obj]) {
    let [Obj::Clip(clip)] = objs else { return };
    let p = s.f.p.clone();
    let Some(c) = s.clip_ref(*clip).filter(|c| c.kind == ClipKind::Comp) else { return };
    let (id, name) = (c.comp, c.name.clone());
    let Some(comp) = p.comp(id).filter(|g| g.nodes.iter().any(|n| n.drop_zone || n.inner.is_some())) else { return };
    let zones: Vec<(pn_base::Id, String, pn_base::Id)> = comp.all_nodes().into_iter().filter(|n| n.drop_zone && n.kind == "media").map(|n| (n.id, n.title().to_string(), n.media)).collect();
    if zones.is_empty() {
        return;
    }
    let mut pool: Vec<(pn_base::Id, String)> = p.media.values().filter(|m| m.info.has_video()).map(|m| (m.id, m.name.clone())).collect();
    pool.sort_by(|a, b| a.1.cmp(&b.1));
    pool.truncate(MOST);
    let o = g.head(ui, &Head { title: tr("zones.title").text, ..Head::new("comp/zones") }, false);
    g.shown += zones.len();
    if !o.open {
        return;
    }
    ui.push_scope("comp/zones");
    for (node, title, media) in zones {
        if !g.plain(&title) {
            continue;
        }
        let r = ui.alloc_fill(dim::ROW);
        if !ui.builds(r) {
            continue;
        }
        let v = labelled(ui, r, &title);
        let mut items = vec![(String::from("none"), tr("zones.empty").text.to_string())];
        items.extend(pool.iter().map(|m| (m.0.to_string(), m.1.clone())));
        // what is there and beyond the list
        if media != 0 && !pool.iter().any(|m| m.0 == media) {
            items.push((media.to_string(), p.media.get(&media).map_or_else(String::new, |m| m.name.clone())));
        }
        let of = |n: usize| -> Option<pn_base::Id> { items.get(n).map(|x| x.0.parse().unwrap_or(0)) };
        let mut i = items.iter().position(|x| x.0.parse().unwrap_or(0) == media).unwrap_or(0);
        let mut hover = None;
        let choices: Vec<Choice> = items.iter().map(|x| Choice::new(&x.0, &x.1)).collect();
        let key = format!("zone{node}");
        let d = Dropdown::new(Caption::keyed(&key, &title), &choices).at(v.mid_strip(dim::CTL)).show_preview(ui, &mut i, &mut hover);
        let args = |m: pn_base::Id| -> Value {
            let m = if m == 0 { Value::Null } else { json!(format!("media:{m}")) };
            json!({"op": "set", "comp": format!("comp:{id}"), "node": format!("comp:{id}/{node}"), "values": {"media": m}})
        };
        if let Some(m) = hover.and_then(of) {
            s.hover_choice(ui, &format!("{title} · {}", items[hover.unwrap_or(0)].1), "zones", "comp", args(m), None);
        }
        let mut put = d.changed.then(|| of(i)).flatten();
        if let Some(x) = ui.drop_target::<ObjDrag>(r, |d| matches!(&d.0[..], [Obj::Media(_)])) {
            if x.over {
                ui.draw.stroke(r.inset(1.0), R2, 1.0, ui.theme.accent);
            }
            if x.dropped {
                put = ui.dragged::<ObjDrag>().and_then(|d| if let Some(Obj::Media(m)) = d.0.first() { Some(*m) } else { None });
            }
        }
        if let Some(m) = put.filter(|m| *m != media) {
            let mut a = args(m);
            a["label"] = json!(format!("{title} · {name}"));
            s.run(ui, "comp", a);
        }
    }
    ui.pop_scope();
}
