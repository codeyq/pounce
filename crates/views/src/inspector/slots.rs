//! Texts and colours of an animation that a clip can have others of (title-lottie), and what a title is filled from (title-data).
use super::grid::{Grid, Head, labelled};
use crate::objects::*;
use crate::session::Session;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};

pub const STRINGS: &[Entry] = &[
    ("slots.title", "Animation", "动画"),
    ("slots.not_drawn", "Not drawn: {what}", "未绘制：{what}"),
    ("slots.back", "As in the file", "恢复为文件内容"),
    ("data.section", "Data", "数据"),
    ("data.from_clips", "Filled from the clip below", "由下方片段填充"),
    ("data.from_row", "{file}, row {row}", "{file}，第 {row} 行"),
    ("data.from_key", "{file}, {key} {row}", "{file}，{key} 为 {row}"),
    ("data.update", "Update", "更新"),
    ("data.choose", "Choose table…", "选择表格…"),
    ("data.release", "Release", "脱离"),
];
#[derive(Default)]
struct Draft {
    of: String,
    text: String,
}
pub fn show(g: &mut Grid, ui: &mut Ui, s: &mut Session, objs: &[Obj]) {
    let [Obj::Clip(id)] = objs else { return };
    let Some(c) = s.clip_ref(*id).cloned() else { return };
    data(g, ui, s, &c);
    let Some(m) = s.f.p.media.get(&c.media).filter(|_| c.kind == pn_model::ClipKind::Media).cloned() else { return };
    if !m.info.meta.contains_key("lottie.slots") && !m.info.meta.contains_key("lottie.left_out") {
        return;
    }
    let slots = m.info.slots();
    if !g.plain(tr("slots.title").text) && !slots.iter().any(|x| g.plain(&x.name)) {
        return;
    }
    let o = g.head(ui, &Head { title: tr("slots.title").text, ..Head::new("clip/slots") }, false);
    g.shown += slots.len();
    if !o.open {
        return;
    }
    ui.push_scope("slots");
    let t = ui.theme;
    let reason = g.reason.clone();
    let put = |k: &str, v: Value, name: &str| json!({"op": "override", "clips": [format!("clip:{id}")], "values": {k: v}, "label": format!("{} · {name}", tr("slots.title").text)});
    for x in &slots {
        ui.push_scope(x.id.as_str());
        let now = c.input.over.get(&x.id).cloned();
        let shown = now.clone().unwrap_or_else(|| x.value.clone());
        if x.kind == "color" {
            let hex = |s: &str| pn_image_hex(s);
            let addr = format!("clip:{id}.{}", x.id);
            let desc = ParamDesc { name: &x.name, def: hex(&x.value), ..ParamDesc::color("slot", &x.name) };
            let val = ParamVal { addr: &addr, reason: reason.as_deref(), ..ParamVal::new(hex(&shown)) };
            for a in ui.param_row(&desc, &val) {
                match a {
                    ParamAct::Set { v, phase, .. } => s.set(ui, phase, &format!("{} · {}", tr("slots.title").text, x.name), "title", put(&x.id, json!(Color::from_array(v).to_hex()), &x.name)),
                    ParamAct::Reset => {
                        s.run(ui, "title", put(&x.id, Value::Null, &x.name));
                    }
                    _ => {}
                }
            }
        } else {
            let lines = shown.lines().count().clamp(1, 4) as f32;
            let r = ui.alloc_fill(16.0 + 6.0).inset2(dim::PAD, 0.0);
            let mut r2 = r;
            if now.is_some() {
                let b = r2.cut_r(22.0).mid_strip(dim::CTL_S);
                if IconButton::new("undo", Caption::keyed("back", tr("slots.back").text)).small().unavailable(reason.as_deref()).at(b).show(ui).clicked {
                    s.run(ui, "title", put(&x.id, Value::Null, &x.name));
                }
            }
            ui.draw.text_elided(r2, &x.name, T11, if now.is_some() { t.text_1 } else { t.text_3 }, Align::Left, Elide::Middle);
            let slot = ui.id_of("draft");
            let d = ui.state::<Draft>(slot);
            if d.of != shown {
                *d = Draft { of: shown.clone(), text: shown.clone() }
            }
            let mut text = d.text.clone();
            let r = super::formulas::lines_of(ui, &text, lines, 5.0);
            let f = TextField::new(Caption::keyed("text", &x.name)).multiline(lines, 5.0).at(r).held().unavailable(reason.as_deref()).show(ui, &mut text);
            if f.cancelled {
                text = shown.clone()
            }
            if f.ended && text != shown {
                s.run(ui, "title", put(&x.id, json!(text), &x.name));
            }
            ui.state::<Draft>(slot).text = text;
        }
        ui.pop_scope();
    }
    if let Some(l) = m.info.meta.get("lottie.left_out") {
        let text = trf("slots.not_drawn", &[("what", &left(l))]);
        let r = ui.alloc_fill(18.0).inset2(dim::PAD, 0.0);
        ui.draw.text_elided(r, &text, T10, t.warn, Align::Left, Elide::End);
        ui.node(Id::NONE, "left", r, Role::Text, &text, |_| {});
    }
    ui.space(6.0);
    ui.pop_scope();
}
/// "#rrggbb".
fn pn_image_hex(s: &str) -> [f32; 4] {
    pn_model::schemas::title().def("color").and_then(|d| pn_model::params::parse_value(d, &json!(s)).ok()).unwrap_or([0.0, 0.0, 0.0, 1.0])
}
/// What is not drawn, in words.
fn left(l: &str) -> String {
    let word = |w: &str| -> String {
        let zh = match w {
            "expressions" => "表达式",
            "rotation in space" => "三维旋转",
            "outlines that are cut out of each other" => "路径布尔运算",
            "zig-zag" => "锯齿",
            "offset paths" => "路径偏移",
            "twist" => "扭曲",
            "shapes of an unknown kind" => "未知图形",
            "animations of letters" => "逐字动画",
            "text on a path" => "路径文字",
            "effects" => "效果",
            "layer styles" => "图层样式",
            "sound" => "声音",
            "cameras" => "摄影机",
            "layers of an unknown kind" => "未知图层",
            "expansion of masks" => "蒙版扩展",
            w => w,
        };
        pn_ui::i18n::pick(w, zh).to_string()
    };
    l.split(", ").map(word).collect::<Vec<_>>().join(pn_ui::i18n::pick(", ", "、"))
}
/// What a title is filled from.
fn data(g: &mut Grid, ui: &mut Ui, s: &mut Session, c: &pn_model::ClipRef) {
    let Some(d) = c.data.clone() else { return };
    if !g.plain(tr("data.section").text) {
        return;
    }
    let o = g.head(ui, &Head { title: tr("data.section").text, ..Head::new("clip/data") }, false);
    g.shown += 1;
    if !o.open {
        return;
    }
    ui.push_scope("data");
    let file = pn_base::file_name(&d.path);
    let from = match (d.path.is_empty(), d.key.is_empty()) {
        (true, _) => tr("data.from_clips").text.to_string(),
        (_, true) => trf("data.from_row", &[("file", &file), ("row", &d.row)]),
        _ => trf("data.from_key", &[("file", &file), ("key", &d.key), ("row", &d.row)]),
    };
    let t = ui.theme;
    let r = ui.alloc_fill(18.0).inset2(dim::PAD, 0.0);
    ui.draw.text_elided(r, &from, T11, t.text_2, Align::Left, Elide::Middle);
    ui.node(Id::NONE, "from", r, Role::Text, &from, |_| {});
    for (k, v) in &d.fields {
        let name = pn_model::links::own_schema(&s.f.p, c).and_then(|x| x.def(k)).map_or(k.clone(), |d| crate::params::param_name(d).to_string());
        let r = ui.alloc_fill(18.0);
        let b = labelled(ui, r, &name);
        ui.draw.text_elided(b, &v.replace('\n', " ⏎ "), T11, t.text_3, Align::Left, Elide::End);
    }
    // what the letters of the table are, for all titles of it
    if !d.path.is_empty() {
        let r = ui.alloc_fill(dim::ROW);
        let b = labelled(ui, r, tr("data.encoding").text);
        let items = crate::writing::encodings(tr("data.auto").text);
        let was = crate::writing::encoding_at(&d.encoding);
        let (mut i, mut hover) = (was, None);
        let o = Dropdown::new(Caption::keyed("encoding", tr("data.encoding").text), &items).unavailable(g.reason.as_deref()).at(b.mid_strip(dim::CTL)).show_preview(ui, &mut i, &mut hover);
        let of = |x: &&pn_model::ClipRef| x.data.as_ref().is_some_and(|x| x.path == d.path);
        let all: Vec<String> = s.seq().map_or(vec![], |q| q.video.iter().flat_map(|t| &t.clips).filter(of).map(|x| format!("clip:{}", x.id)).collect());
        let put = |i: usize| json!({"op": "data_update", "clips": all, "encoding": crate::writing::encoding_id(i), "label": format!("{} · {}", tr("data.encoding").text, items[i].text)});
        if let Some(h) = hover.filter(|h| *h != was) {
            s.hover_choice(ui, items[h].text, "data.encoding", "title", put(h), None)
        }
        if o.changed && i != was {
            crate::writing::update(s, ui, put(i));
        }
    }
    let mut r = ui.alloc_fill(28.0).inset2(dim::PAD, 0.0);
    let clip = format!("clip:{}", c.id);
    let b = r.cut_l(86.0).mid_strip(dim::CTL);
    if Button::new(Caption::keyed("update", tr("data.update").text)).unavailable(g.reason.as_deref()).at(b).show(ui).clicked {
        crate::writing::update(s, ui, json!({"op": "data_update", "clips": [clip], "label": format!("{} · {}", tr("data.update").text, c.name)}));
    }
    r.cut_l(6.0);
    let b = r.cut_l(86.0).mid_strip(dim::CTL);
    if Button::new(Caption::keyed("release", tr("data.release").text)).unavailable(g.reason.as_deref()).at(b).show(ui).clicked {
        s.run(ui, "title", json!({"op": "data_release", "clips": [clip], "label": format!("{} · {}", tr("data.release").text, c.name)}));
    }
    // (where it lies now, for all titles of that table)
    if !d.path.is_empty() {
        r.cut_l(6.0);
        if Button::new(Caption::keyed("choose", tr("data.choose").text)).unavailable(g.reason.as_deref()).at(r.mid_strip(dim::CTL)).show(ui).clicked {
            crate::writing::choose(s, ui, &d.path)
        }
    }
    ui.space(6.0);
    ui.pop_scope();
}
