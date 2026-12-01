//! Where the sound of a strip goes (Inspector section of a track or bus): output, sends, fader group, channel format.
use super::*;
use crate::params::Params;
use pn_base::Id;
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("route.title", "Routing", "路由"),
    ("route.output", "Output", "输出"),
    ("route.none", "Sends only", "仅发送"),
    ("route.group", "Fader group", "推子编组"),
    ("route.no_group", "None", "无"),
    ("route.new_group", "New group", "新建编组"),
    ("route.add_send", "Add send", "添加发送"),
    ("route.remove_send", "Remove send", "移除发送"),
    ("route.new_bus", "New bus", "新建总线"),
    ("route.no_sends", "No sends", "没有发送"),
    ("route.to", "Send to {n}", "发送到 {n}"),
    ("route.group_level", "Group fader", "编组推子"),
    ("route.fed_by", "Fed by", "来源"),
    ("route.nothing", "nothing", "无"),
];
/// A labelled row whose control stands in the value column of the panel.
pub(crate) fn row(ui: &mut Ui, label: &str) -> Rect {
    let r = ui.alloc_fill(dim::ROW);
    crate::inspector::grid::labelled(ui, r, label).mid_strip(dim::CTL)
}
/// The row of a parameter as everywhere.
fn plain_row(ui: &mut Ui, p: &mut Params, id: &'static str) {
    let Some(i) = p.index(id) else { return };
    let acts = {
        let (d, v) = (p.desc(i), p.value(i));
        ui.param_row(&d, &v)
    };
    for a in acts {
        p.push(id, a);
    }
}
/// The same for one whose choices are objects of the project: name, menu, reset and address of a row, `pick` is its control.
fn named_row(ui: &mut Ui, p: &mut Params, id: &'static str, mut pick: impl FnMut(&mut Ui, Rect)) {
    let Some(i) = p.index(id) else { return };
    let acts = {
        // (whatever it is in the model, here it is a list)
        let (d, v) = (ParamDesc { kind: ParamKind::Choice, ..p.desc(i) }, p.value(i));
        let r = ui.alloc_fill(dim::ROW);
        ui.param_frame(r, &d, &v, |ui, _| {
            let r = crate::inspector::grid::named(ui, r, d.name);
            pick(ui, r.mid_strip(dim::CTL));
        })
    };
    for a in acts {
        p.push(id, a);
    }
}
pub fn bus_name(q: &Sequence, id: Id) -> String {
    match q.bus(id) {
        Some(b) if b.name.is_empty() => q.bus_label(id),
        Some(b) => b.name.clone(),
        None => tr("audio.main").text.into(),
    }
}
/// Buses a strip may feed: none that would close a circle.
pub fn open_buses(q: &Sequence, from: Id) -> Vec<Id> {
    q.buses.iter().map(|b| b.id).filter(|b| !closes_circle(q, from, *b)).collect()
}
/// Choices of the output of a strip: (value, name).
pub fn outputs(q: &Sequence, id: Id) -> Vec<(String, String)> {
    let mut v = vec![("main".to_string(), tr("audio.main").text.to_string())];
    v.extend(open_buses(q, id).into_iter().map(|b| (format!("bus:{b}"), bus_name(q, b))));
    if q.feed(id).is_some_and(|f| !f.sends.is_empty() || f.sends_only) {
        v.push(("none".into(), tr("route.none").text.into()));
    }
    v
}
pub fn output_value(q: &Sequence, id: Id) -> String {
    match q.feed(id) {
        Some(f) if f.sends_only => "none".into(),
        Some(f) if f.out != 0 => format!("bus:{}", f.out),
        _ => "main".into(),
    }
}
/// Output dropdown of a strip; a change is a command.
pub fn output(ui: &mut Ui, q: &Sequence, id: Id, r: Rect, bare: bool) -> Option<String> {
    let all = outputs(q, id);
    let items: Vec<Choice> = all.iter().map(|(v, n)| Choice::new(v, n)).collect();
    let cur = output_value(q, id);
    let mut i = all.iter().position(|x| x.0 == cur).unwrap_or(0);
    let was = i;
    let mut d = Dropdown::new(Caption::keyed(if bare { "output" } else { "value" }, tr("route.output").text), &items);
    if bare {
        d = d.bare();
    }
    d.at(r).show(ui, &mut i);
    (i != was).then(|| all[i].0.clone())
}
pub fn section(ui: &mut Ui, s: &mut Session, id: Id) {
    let Some(q) = s.seq().cloned() else { return };
    let Some(f) = q.feed(id).cloned() else { return };
    let addr = strip_addr(s, id);
    let sec = format!("{addr}.routing");
    let modified = f != Feed::default();
    let o = Section::new(Caption::keyed("routing", tr("route.title").text)).addr(&sec).modified(modified).show(ui);
    if o.reset {
        let mut ops = vec![json!({"tool": "param_set", "args": {"target": addr, "values": {"output": "main", "group": ""}}})];
        ops.extend(f.sends.iter().map(|x| json!({"tool": "audio_bus", "args": {"op": "send_remove", "source": addr, "to": format!("bus:{}", x.bus)}})));
        s.run(ui, "batch", json!({"ops": ops, "label": tr("route.title").text}));
        return;
    }
    if !o.open {
        return;
    }
    ui.push_scope("routing");
    let obj = strip_obj(&q, id);
    let mut own = Params::own(s, std::slice::from_ref(&obj), |d| d.group == "routing");
    if let Some(p) = &mut own {
        p.with_ui(ui);
        let mut to = None;
        named_row(ui, p, "output", |ui, r| to = output(ui, &q, id, r, false));
        if let Some(v) = to {
            s.run(ui, "param_set", json!({"target": addr, "values": {"output": v}}));
        }
        plain_row(ui, p, "format");
    }
    super::surround::channels_row(ui, s, &q, id, &addr);
    if q.bus(id).is_some() {
        let from: Vec<String> = q.feeds().filter(|(_, f)| f.goes_to(id)).map(|(i, _)| s.name(&strip_obj(&q, i))).collect();
        let r = row(ui, tr("route.fed_by").text);
        let t = ui.theme;
        let text = if from.is_empty() { tr("route.nothing").text.to_string() } else { from.join(", ") };
        ui.draw.text_elided(r, &text, T11, if from.is_empty() { t.text_3 } else { t.text_1 }, Align::Left, Elide::End);
    }
    if let Some(p) = &mut own {
        plain_row(ui, p, "automation");
        group(ui, s, &q, p, &f, &addr);
    }
    if let Some(p) = own {
        p.apply(ui, s);
    }
    for x in &f.sends {
        send(ui, s, &q, x, &addr);
    }
    let t = ui.theme;
    let mut r = ui.alloc_fill(30.0).inset2(10.0, 3.0);
    let b = r.cut_r(130.0);
    if f.sends.is_empty() {
        ui.draw.text_in(r, tr("route.no_sends").text, T11, t.text_3, Align::Left);
    }
    let free: Vec<Id> = open_buses(&q, id).into_iter().filter(|b| f.sends.iter().all(|x| x.bus != *b)).collect();
    let names: Vec<(String, String)> = free.iter().map(|b| (format!("bus:{b}"), bus_name(&q, *b))).collect();
    let press = Button::new(tr("route.add_send").text).icon("plus").at(b).show(ui);
    if let Some(x) = ui.menu_button(&press, || {
        let mut m = Menu::new();
        for (v, n) in &names {
            m = m.item(v, n);
        }
        m.sep().item("new", tr("route.new_bus").text)
    }) {
        if x == "new" {
            s.run(ui, "audio_bus", json!({"op": "add", "sources": [addr], "how": "send"}));
        } else {
            s.run(ui, "audio_bus", json!({"op": "send", "source": addr, "to": x}));
        }
    }
    ui.space(4.0);
    ui.pop_scope();
}
fn group(ui: &mut Ui, s: &mut Session, q: &Sequence, own: &mut Params, f: &Feed, addr: &str) {
    let mut names = vec![(String::new(), tr("route.no_group").text.to_string())];
    names.extend(q.vcas.iter().map(|v| (format!("group:{}", v.id), v.name.clone())));
    names.push(("new".into(), tr("route.new_group").text.into()));
    let items: Vec<Choice> = names.iter().map(|(v, n)| Choice::new(v, n)).collect();
    let cur = if f.vca == 0 { String::new() } else { format!("group:{}", f.vca) };
    let mut i = names.iter().position(|n| n.0 == cur).unwrap_or(0);
    let was = i;
    named_row(ui, own, "group", |ui, r| drop(Dropdown::new(Caption::keyed("value", tr("route.group").text), &items).at(r).show(ui, &mut i)));
    if i != was {
        match names[i].0.as_str() {
            "new" => {
                // the selected strips, or this one
                let mut v: Vec<String> = s.sel.iter().filter(|o| strip_id(o).is_some_and(|i| i != 0)).map(|o| s.addr(o)).collect();
                if v.is_empty() || !v.contains(&addr.to_string()) {
                    v = vec![addr.to_string()];
                }
                s.run(ui, "audio_bus", json!({"op": "group", "sources": v, "label": tr("route.new_group").text}));
            }
            g => {
                s.run(ui, "param_set", json!({"target": addr, "values": {"group": g}}));
            }
        }
    }
    if f.vca != 0
        && let Some(mut p) = Params::of(s, &[Obj::Group(f.vca)], true, |_| true)
    {
        ui.push_scope("group");
        if let Some(i) = p.index("volume") {
            let acts = {
                let mut d = p.desc(i);
                d.scale = Scale::Fader;
                let v = p.value(i);
                ui.param_row(&d, &v)
            };
            for a in acts {
                p.push("volume", a);
            }
        }
        ui.pop_scope();
        p.apply(ui, s);
    }
}
fn send(ui: &mut Ui, s: &mut Session, q: &Sequence, x: &SendTo, addr: &str) {
    let t = ui.theme;
    let name = trf("route.to", &[("n", &bus_name(q, x.bus))]);
    ui.push_scope(("send", x.id));
    let mut r = ui.alloc_fill(24.0).inset2(10.0, 2.0);
    let k = r.cut_r(20.0);
    ui.draw.text_elided(r, &name, T11.weight(600), t.text_1, Align::Left, Elide::End);
    let nid = ui.make_id("to");
    ui.node(nid, "to", r, Role::Text, &name, |n| n.addr = format!("send:{}", x.id));
    let gone = IconButton::new("close", Caption::keyed("remove", tr("route.remove_send").text)).small().at(k).show(ui).clicked;
    if let Some(mut p) = Params::of(s, &[Obj::Send(x.id)], true, |_| true) {
        for id in ["level", "pan", "pre", "on"] {
            let Some(i) = p.index(id) else { continue };
            let acts = {
                let mut d = p.desc(i);
                if id == "level" {
                    d.scale = Scale::Fader;
                }
                let v = p.value(i);
                ui.param_row(&d, &v)
            };
            for a in acts {
                p.push(id, a);
            }
        }
        p.apply(ui, s);
    }
    ui.pop_scope();
    if gone {
        s.run(ui, "audio_bus", json!({"op": "send_remove", "source": addr, "to": format!("bus:{}", x.bus)}));
    }
}
