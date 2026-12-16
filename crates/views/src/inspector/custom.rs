//! Fields of media of one's own (media-metadata-custom): what stands in them, each edited as its kind is, for all chosen items at once; and, of the project, what
//! fields there are.
use super::grid::{Grid, Head, labelled};
use super::rules::typed;
use crate::objects::Obj;
use crate::session::Session;
use pn_model::drawn::{FieldDef, FieldKind};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};

pub const STRINGS: &[Entry] = &[
    ("custom.title", "Fields of one's own", "自定义字段"),
    ("custom.none", "None yet", "还没有"),
    ("custom.name", "Name", "名称"),
    ("custom.kind", "Kind", "类型"),
    ("custom.choices", "Choices, between commas", "选项，以逗号分隔"),
    ("custom.add", "Add field", "添加字段"),
    ("custom.remove", "Remove {name}", "移除 {name}"),
    ("custom.text", "Text", "文本"),
    ("custom.number", "Number", "数字"),
    ("custom.date", "Date", "日期"),
    ("custom.choice", "Choice", "选项"),
    ("custom.checkbox", "Checkbox", "勾选"),
    ("custom.mixed", "Several", "多个值"),
    ("custom.empty", "Nothing", "无"),
    ("custom.date_hint", "Year-month-day", "年-月-日"),
];
fn kind_name(k: FieldKind) -> &'static str {
    tr(["custom.text", "custom.number", "custom.date", "custom.choice", "custom.checkbox"][k as usize]).text
}
/// The fields of the chosen items.
pub fn media(g: &mut Grid, ui: &mut Ui, s: &mut Session, objs: &[Obj]) {
    let defs = s.f.p.media_fields.clone();
    let title = tr("custom.title").text;
    if defs.is_empty() || !g.plain(title) && !defs.iter().any(|f| g.plain(&f.name)) {
        return;
    }
    let o = g.head(ui, &Head { key: "media/custom", title, ..Default::default() }, false);
    g.shown += 1;
    if !o.open {
        return;
    }
    ui.push_scope("custom");
    let ids: Vec<pn_base::Id> = objs.iter().filter_map(|o| if let Obj::Media(i) = o { Some(*i) } else { None }).collect();
    for f in &defs {
        let values: Vec<String> = ids.iter().filter_map(|i| s.f.p.media.get(i)).map(|m| m.fields.get(&f.name).cloned().unwrap_or_default()).collect();
        let one = values.first().cloned().unwrap_or_default();
        let mixed = values.iter().any(|v| *v != one);
        if let Some(v) = row(ui, f, &one, mixed) {
            let list: Vec<String> = ids.iter().map(|i| format!("media:{i}")).collect();
            let name = objs.first().map(|o| s.name(o)).unwrap_or_default();
            s.run(ui, "media_set", json!({"op": "set", "ids": list, "values": {"custom": {f.name.as_str(): v}}, "label": format!("{} · {name}", f.name)}));
        }
    }
    ui.space(6.0);
    ui.pop_scope();
}
/// Some: another value.
fn row(ui: &mut Ui, f: &FieldDef, now: &str, mixed: bool) -> Option<Value> {
    ui.push_scope(f.name.as_str());
    let r = ui.alloc_fill(28.0);
    let v = labelled(ui, r, &f.name);
    let at = v.mid_strip(22.0);
    let out = match f.kind {
        FieldKind::Checkbox => {
            let mut on = now == "yes" && !mixed;
            let o = Toggle::new(Caption::keyed("value", &f.name)).bare().at(v.left_strip(26.0).mid_strip(dim::CTL)).show(ui, &mut on);
            o.changed.then(|| json!(on))
        }
        FieldKind::Choice => {
            let mut list: Vec<Choice> = vec![Choice::new("", tr(if mixed { "custom.mixed" } else { "custom.empty" }).text)];
            list.extend(f.choices.iter().map(|c| Choice::new(c.as_str(), c.as_str())));
            let was = if mixed { 0 } else { f.choices.iter().position(|c| c == now).map_or(0, |i| i + 1) };
            let mut i = was;
            let o = Dropdown::new(Caption::keyed("value", &f.name), &list).at(at).show(ui, &mut i);
            (o.changed && i != was).then(|| if i == 0 { json!("") } else { json!(f.choices[i - 1]) })
        }
        FieldKind::Number => {
            let n = crate::number_field::Number::new("value", &f.name, (-1e12, 1e12)).soft(0.0, 100.0).decimals(6);
            let has = (!mixed).then(|| now.parse::<f64>().ok()).flatten();
            n.show(ui, at, has).filter(|x| x.done && x.v != has).map(|x| x.v.map_or(json!(""), |v| json!(v)))
        }
        _ => {
            let shown = if mixed { "" } else { now };
            typed(ui, "value", &f.name, at, shown).map(|x| json!(x))
        }
    };
    ui.pop_scope();
    out
}
/// What fields the project has.
pub fn project(g: &mut Grid, ui: &mut Ui, s: &mut Session) {
    #[derive(Default)]
    struct New {
        kind: usize,
        choices: String,
    }
    let title = tr("custom.title").text;
    if !g.plain(title) {
        return;
    }
    let o = g.head(ui, &Head { key: "project/fields", title, closed: true, ..Default::default() }, false);
    g.shown += 1;
    if !o.open {
        return;
    }
    ui.push_scope("fields");
    let defs = s.f.p.media_fields.clone();
    if defs.is_empty() {
        g.hint(ui, tr("custom.none").text, ui.theme.text_3);
    }
    for f in &defs {
        ui.push_scope(f.name.as_str());
        let r = ui.alloc_fill(28.0);
        let v = labelled(ui, r, &f.name);
        let mut row = v.mid_strip(22.0);
        if IconButton::new("close", Caption::keyed("remove", &trf("custom.remove", &[("name", &f.name)]))).small().at(row.cut_r(22.0)).show(ui).clicked {
            s.run(ui, "media_table", json!({"op": "undefine", "name": f.name, "label": trf("custom.remove", &[("name", &f.name)])}));
        }
        let t = ui.theme;
        let text = if f.choices.is_empty() { kind_name(f.kind).to_string() } else { f.choices.join(", ") };
        ui.draw.text_elided(row, &text, T11, t.text_2, Align::Left, Elide::End);
        ui.pop_scope();
    }
    // a new one: its kind, its choices, its name; the name makes it
    let id = ui.id_of("new");
    let mut new = ui.remove_state::<New>(id).unwrap_or_default();
    let kinds: Vec<Choice> = FieldKind::ALL.iter().map(|k| Choice::new(k.id(), kind_name(*k))).collect();
    let r = ui.alloc_fill(28.0);
    let v = labelled(ui, r, tr("custom.kind").text);
    Dropdown::new(Caption::keyed("kind", tr("custom.kind").text), &kinds).at(v.mid_strip(22.0)).show(ui, &mut new.kind);
    let kind = FieldKind::ALL[new.kind.min(FieldKind::ALL.len() - 1)];
    if kind == FieldKind::Choice {
        let r = ui.alloc_fill(28.0);
        let v = labelled(ui, r, tr("custom.choices").text);
        TextField::new(Caption::keyed("choices", tr("custom.choices").text)).at(v.mid_strip(22.0)).show(ui, &mut new.choices);
    }
    let r = ui.alloc_fill(28.0);
    let v = labelled(ui, r, tr("custom.add").text);
    if let Some(name) = typed(ui, "name", tr("custom.name").text, v.mid_strip(22.0), "") {
        let mut a = json!({"op": "define", "name": name, "kind": kind.id(), "label": format!("{} · {name}", tr("custom.add").text)});
        if kind == FieldKind::Choice {
            a["choices"] = json!(new.choices.split([',', '，']).map(str::trim).filter(|c| !c.is_empty()).collect::<Vec<_>>());
        }
        if s.run(ui, "media_table", a).is_some() {
            new.choices.clear();
        }
    }
    *ui.state::<New>(id) = new;
    ui.space(6.0);
    ui.pop_scope();
}
