//! What a group offers outside (comp-macro): names, pages, sliders and order of its published parameters, in the Inspector of the group. A saved macro
//! takes them along.
use crate::inspector::grid::{Grid, Head, labelled};
use crate::session::Session;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use serde_json::{Value, json};

type Id = pn_base::Id;

pub const STRINGS: &[Entry] = &[
    ("macro.title", "Published parameters", "发布的参数"),
    ("macro.none", "Publish parameters of its nodes: right-click a parameter", "发布组内节点的参数：右键单击参数"),
    ("macro.name", "Name", "名称"),
    ("macro.page", "Page", "页面"),
    ("macro.range", "Slider", "滑块范围"),
    ("macro.usual", "as the parameter", "与参数相同"),
    ("macro.up", "Up", "上移"),
    ("macro.down", "Down", "下移"),
    ("macro.remove", "Unpublish", "取消发布"),
    ("macro.more", "More", "更多"),
    ("macro.bad_range", "A slider is two numbers: 0 .. 100", "滑块范围为两个数：0 .. 100"),
];
#[derive(Default, Clone)]
struct Typing {
    text: String,
    on: bool,
}
/// A field of text that is set when it is left or ended.
fn field(ui: &mut Ui, r: Rect, key: &str, name: &str, value: &str, hint: &str) -> Option<String> {
    let id = ui.make_id(key);
    let mut st = ui.remove_state::<Typing>(id).unwrap_or_default();
    if !st.on {
        st.text = value.to_string()
    }
    let o = TextField::new(Caption::keyed(key, name)).placeholder(hint).at(r.mid_strip(dim::CTL)).show(ui, &mut st.text);
    st.on = ui.focus() == o.id;
    let done = (o.ended || o.focus_lost) && !o.cancelled && st.text != value;
    let out = done.then(|| st.text.clone());
    if done || o.cancelled {
        st.on = false
    }
    *ui.state::<Typing>(id) = st;
    out
}
fn range_text(r: Option<[f32; 2]>) -> String {
    r.map_or(String::new(), |r| format!("{} .. {}", r[0], r[1]))
}
/// "0 .. 100", "0 100", "0, 100"; nothing: as the parameter. Err: neither.
fn range_of(t: &str) -> Result<Option<[f32; 2]>, ()> {
    if t.trim().is_empty() {
        return Ok(None);
    }
    let t = t.replace("..", " ").replace([',', '–', '~'], " ");
    // (each of them as every number: 1920/2)
    let v: Vec<f32> = t.split_whitespace().map(|x| pn_ui::core::value::parse_number(x, 0.0, "").map(|x| x as f32).ok_or(())).collect::<Result<_, _>>()?;
    match v[..] {
        [a, b] if a < b => Ok(Some([a, b])),
        _ => Err(()),
    }
}
pub fn show(g: &mut Grid, ui: &mut Ui, s: &mut Session, comp: Id, group: Id) {
    let Some(inner) = s.comp_node(comp, group).and_then(|n| n.inner.clone()) else { return };
    let o = g.head(ui, &Head { title: tr("macro.title").text, depth: 1, ..Head::new("comp/macro") }, false);
    g.shown += 1;
    if !o.open {
        return;
    }
    if inner.published.is_empty() {
        g.hint(ui, tr("macro.none").text, ui.theme.text_3);
        return;
    }
    ui.push_scope(("comp/macro", group));
    let n = inner.published.len();
    for (i, x) in inner.published.iter().enumerate() {
        ui.push_scope(&x.id);
        let label = format!("{} · {}", tr("macro.title").text, x.name);
        let set = |v: Value| {
            let mut a = json!({"op": "publish_set", "comp": comp, "group": group, "id": x.id, "label": label});
            for (k, v) in v.as_object().into_iter().flatten() {
                a[k.as_str()] = v.clone()
            }
            a
        };
        let r = ui.alloc_fill(dim::ROW);
        let mut v = labelled(ui, r, tr("macro.name").text);
        let more = v.cut_r(22.0);
        if let Some(t) = field(ui, v, "name", tr("macro.name").text, &x.name, "") {
            s.run(ui, "comp", set(json!({"name": t})));
        }
        let b = IconButton::new("more", tr("macro.more")).small().menu().at(more.mid_strip(dim::CTL_S)).show(ui);
        let menu = || {
            let first = (i == 0).then_some("");
            let last = (i + 1 == n).then_some("");
            Menu::new().item("up", tr("macro.up").text).unavailable(first).item("down", tr("macro.down").text).unavailable(last).sep().item("remove", tr("macro.remove").text)
        };
        match ui.menu_button(&b, menu).as_deref() {
            Some("up") if i > 0 => {
                s.run(ui, "comp", set(json!({"place": i - 1})));
            }
            Some("down") if i + 1 < n => {
                s.run(ui, "comp", set(json!({"place": i + 1})));
            }
            Some("remove") => {
                s.run(ui, "comp", json!({"op": "unpublish", "comp": comp, "group": group, "id": x.id, "label": label}));
            }
            _ => {}
        }
        let r = ui.alloc_fill(dim::ROW);
        let v = labelled(ui, r, tr("macro.page").text);
        if let Some(t) = field(ui, v, "page", tr("macro.page").text, &x.page, "") {
            s.run(ui, "comp", set(json!({"page": t})));
        }
        // a slider is of numbers
        let numbers = inner.find(x.node).and_then(|n| n.schema()).and_then(|s| s.def(&x.param)).is_some_and(|d| matches!(d.ty, pn_model::ParamType::Float | pn_model::ParamType::Int | pn_model::ParamType::Angle | pn_model::ParamType::Vec2));
        if numbers {
            let r = ui.alloc_fill(dim::ROW);
            let v = labelled(ui, r, tr("macro.range").text);
            if let Some(t) = field(ui, v, "range", tr("macro.range").text, &range_text(x.range), tr("macro.usual").text) {
                match range_of(&t) {
                    Ok(r) => {
                        s.run(ui, "comp", set(json!({"range": r.unwrap_or([0.0; 2])})));
                    }
                    Err(()) => ui.set_hint(tr("macro.bad_range").text),
                }
            }
        }
        ui.pop_scope();
    }
    ui.pop_scope();
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_slider_is_two_numbers() {
        for (t, want) in [("", Ok(None)), ("0 .. 100", Ok(Some([0.0, 100.0]))), ("-1,1", Ok(Some([-1.0, 1.0]))), ("0.5 2", Ok(Some([0.5, 2.0]))), ("2 1", Err(())), ("x", Err(())), ("1", Err(()))] {
            assert_eq!(range_of(t), want, "{t}");
        }
        assert_eq!(range_of(&range_text(Some([0.5, 4.0]))), Ok(Some([0.5, 4.0])));
    }
}
