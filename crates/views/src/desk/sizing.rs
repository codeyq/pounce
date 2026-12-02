//! Sizing (C-31b): the five places in which a picture is sized, their values, presets and what goes back.
use crate::Kind;
use crate::objects::Obj;
use crate::params::{Params, Table};
use crate::session::Session;
use crate::viewer::state::Reference;
use pn_commands::tools::sizing::{PLACES, SizingPreset, presets};
use pn_ui::i18n::Lang;
use pn_ui::prelude::*;
use serde_json::{Value, json};

pub const PLACE: [&str; 5] = ["sizing.input", "sizing.edit", "sizing.node", "sizing.output", "sizing.reference"];
/// What is sized in a place, and the table and group of its values. Err: why there is nothing.
pub fn target(s: &Session, place: usize, nodes: &[Obj]) -> Result<(Vec<Obj>, Table, &'static str), &'static str> {
    let clips = || -> Vec<Obj> {
        let chosen: Vec<Obj> = s.ids(Kind::Clip).into_iter().filter(|c| s.is_video(*c)).map(Obj::Clip).collect();
        if chosen.is_empty() { s.target_clip().map(|c| c.id).filter(|c| s.is_video(*c)).map(Obj::Clip).into_iter().collect() } else { chosen }
    };
    let some = |v: Vec<Obj>, t: Table, g: &'static str, why: &'static str| if v.is_empty() { Err(why) } else { Ok((v, t, g)) };
    match PLACES[place.min(4)] {
        "input" => {
            let v: Vec<Obj> = clips().into_iter().filter(|o| !matches!(o, Obj::Clip(i) if s.clip_ref(*i).is_some_and(|c| c.kind == pn_model::ClipKind::Adjustment))).collect();
            some(v, Table::Main, "input_sizing", "sizing.no_picture")
        }
        "edit" => some(clips(), Table::Main, "transform", "desk.no_video"),
        "node" => {
            let v: Vec<Obj> = nodes.iter().filter(|o| s.node_of(o).and_then(|(k, n)| s.node(k, n)).is_none_or(|n| n.kind == pn_model::NodeType::Corrector)).cloned().collect();
            some(v, Table::Main, "sizing", "desk.no_grade")
        }
        "output" => some(s.seq().map(|q| Obj::Timeline(q.id)).into_iter().collect(), Table::Sizing, "output_sizing", "desk.no_video"),
        _ => match s.viewer.reference {
            Reference::Still(id) if s.f.p.stills.iter().any(|x| x.id == id) => Ok((vec![Obj::Still(id)], Table::Sizing, "reference_sizing")),
            _ => Err("sizing.no_reference"),
        },
    }
}
/// Its name in the language of the interface.
pub fn preset_name(p: &SizingPreset) -> String {
    let zh = pn_ui::i18n::lang() == Lang::Zh;
    p.delivered.filter(|_| zh).map_or(p.name.clone(), |d| d.into())
}
/// Presets that fit a place; one that is looked at is seen (G-81).
pub fn chooser(ui: &mut Ui, s: &mut Session, r: Rect, place: usize, objs: &[Obj]) {
    let word = PLACES[place.min(4)];
    let all: Vec<SizingPreset> = presets().into_iter().filter(|p| p.fits(word)).collect();
    let name = tr("sizing.preset");
    let mut items = vec![Choice::new("none", tr("sizing.choose").text)];
    let names: Vec<String> = all.iter().map(preset_name).collect();
    items.extend(all.iter().zip(&names).map(|(p, n)| Choice::new(crate::params::look::intern(&p.name), n)));
    let (mut i, mut hover) = (0usize, None);
    let o = Dropdown::new(Caption::keyed("sizing_preset", name.text), &items).at(r.mid_strip(dim::CTL)).show_preview(ui, &mut i, &mut hover);
    let addrs: Vec<String> = objs.iter().map(|o| s.addr(o)).collect();
    let args = |n: usize| -> Option<(String, Value)> {
        let x = all.get(n.checked_sub(1)?)?;
        Some((preset_name(x), json!({"op": "apply", "place": word, "targets": addrs, "name": x.name})))
    };
    if let Some((n, a)) = hover.and_then(args) {
        s.hover_choice(ui, &format!("{} · {n}", name.text), "sizing.preset", "sizing", a, None);
    }
    if o.changed {
        if let Some((n, mut a)) = args(i) {
            a["label"] = json!(format!("{} · {n}", name.text));
            s.run(ui, "sizing", a);
        }
    }
}
/// What is there is kept under a name that is free.
fn keep(ui: &mut Ui, s: &mut Session, place: usize, objs: &[Obj]) {
    let Some(o) = objs.first() else { return };
    let base = tr(PLACE[place.min(4)]).text;
    let taken: Vec<String> = presets().into_iter().map(|p| p.name).collect();
    let free = (1..).map(|i| format!("{base} {i}")).find(|n| !taken.contains(n)).unwrap_or_default();
    let a = json!({"op": "save", "place": PLACES[place.min(4)], "target": s.addr(o), "at": "playhead", "name": free});
    if s.run(ui, "sizing", a).is_some() {
        ui.set_hint(&trf("nodes.preset_kept", &[("name", &free)]));
    }
}
pub fn body(ui: &mut Ui, s: &mut Session, place: &mut usize, nodes: &[Obj], area: Rect) {
    let mut r = area.inset2(0.0, 4.0);
    let head = r.cut_t(26.0).inset2(dim::PAD, 2.0);
    let items: Vec<Choice> = PLACE.iter().zip(PLACES).map(|(k, id)| Choice::new(id, tr(k).text)).collect();
    *place = (*place).min(4);
    Segmented::new(tr("sizing.place"), &items).key("place").at(head.mid_strip(dim::CTL)).show(ui, place);
    let (objs, table, group) = match target(s, *place, nodes) {
        Ok(x) => x,
        Err(why) => {
            super::note(ui, r, "crop", tr(why).text);
            return;
        }
    };
    let Some(mut p) = Params::table(s, &objs, table, |d| d.group == group) else { return };
    p.with_ui(ui);
    let mut line = r.cut_t(26.0).inset2(dim::PAD, 2.0);
    let touched = p.groups().iter().any(|g| p.modified(Some(g)));
    let reset = line.cut_r(24.0);
    let save = line.cut_r(24.0);
    let name = objs.first().map(|o| s.name(o)).unwrap_or_default();
    let why = (!touched).then(|| tr("sizing.nothing").text);
    if IconButton::new("reset", tr("sizing.reset")).small().unavailable(why).at(reset.centered(20.0, 20.0)).show(ui).clicked {
        let addrs: Vec<String> = objs.iter().map(|o| s.addr(o)).collect();
        s.run(ui, "sizing", json!({"op": "reset", "place": PLACES[*place], "targets": addrs, "label": format!("{} · {name}", tr("sizing.reset").text)}));
    }
    if IconButton::new("save", tr("sizing.keep")).small().unavailable(why).at(save.centered(20.0, 20.0)).show(ui).clicked {
        keep(ui, s, *place, &objs);
    }
    chooser(ui, s, line, *place, &objs);
    ScrollArea::vertical("sizing").show(ui, r, |ui| {
        ui.gap(0.0);
        for i in p.of_group(group) {
            let id = p.def(i).id;
            let line = ui.alloc_fill(dim::ROW);
            super::show(ui, &mut p, line, id, ParamLook::Row, None);
        }
    });
    p.apply(ui, s);
}
