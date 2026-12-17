//! Expressions and modifiers of what the Inspector shows (key-expressions, key-modifiers): each as one text that is typed, with what it makes now and why it makes
//! nothing; its modifiers as rows. A modifier that is lit in the list is seen in the viewer (G-81).
use super::grid::{Grid, Head, labelled};
use crate::objects::*;
use crate::params::{Params, Table};
use crate::session::Session;
use pn_model::expr::{ArgKind, MODS, Stages, Who};
use pn_model::{heard, links};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::path::PathBuf;

pub const STRINGS: &[Entry] = &[
    ("formula.title", "Expressions", "表达式"),
    ("formula.text", "Expression", "表达式"),
    ("formula.remove", "Remove expression", "移除表达式"),
    ("formula.add", "Add modifier", "添加修饰器"),
    ("formula.drop", "Remove modifier", "移除修饰器"),
    ("formula.now", "Now {v}", "现值 {v}"),
    ("formula.measure", "Measure sound", "测量声音"),
    ("formula.own", "This clip", "本片段"),
    ("formula.all", "Timeline", "时间线"),
    ("formula.file", "MIDI file…", "MIDI 文件…"),
    ("formula.none", "Choose a parameter of a clip, effect, title, node or composition", "先选择片段、特效、标题、节点或合成的参数"),
    ("formula.alone", "There is no other clip that could be followed", "没有可以跟随的其他片段"),
];
/// The parameter whose expression is to be written, and the one whose modifier waits for a file.
#[derive(Default)]
pub struct Asked {
    addr: String,
    /// Its field gets the focus when it is drawn.
    focus: bool,
    file: Option<(String, Option<usize>, Ticket<Vec<PathBuf>>)>,
}
/// Opens the field of a parameter.
pub fn ask(s: &mut Session, ui: &mut Ui, addr: &str) {
    s.win.formula.addr = addr.into();
    s.win.formula.focus = true;
    ui.persist.set_bool("section/formulas", true);
    ui.relayout();
}
/// "=…" was typed into the number of a parameter. A formula that fails comes back into it with why, as whatever is refused there; what stood there stays.
pub fn typed(s: &mut Session, ui: &mut Ui, addr: &str, text: &str, label: &str) {
    if !heard_already(s, text) {
        crate::verbs::media::background(s, ui, label, "waveform", "keyframe", json!({"op": "expression", "target": addr, "expr": text, "label": label}));
        return;
    }
    s.run(ui, "keyframe", json!({"op": "expression", "target": addr, "expr": text, "label": label}));
}
/// What can have an expression: (object, table, parameter).
pub fn able(s: &Session, addr: &str) -> bool {
    let Some((o, t, id)) = s.param_at(addr) else { return false };
    matches!(o, Obj::Clip(_) | Obj::Fx(..) | Obj::Node(..) | Obj::CompNode(..))
        && t != Table::Audio
        && s.table_ref(&o, t).is_some_and(|r| r.schema.def(&id).is_some() && links::linkable(r.schema).is_ok() && r.schema.id != "clip_audio")
}
struct Item {
    obj: Obj,
    table: Table,
    /// "clip:12", and the parameter.
    target: String,
    param: String,
    addr: String,
    /// None: it is only asked for.
    text: Option<String>,
}
fn items(s: &Session, asked: &str) -> Vec<Item> {
    let mut v = vec![];
    for (obj, table, _) in crate::keyframes::sources(s) {
        let target = s.table_addr(&obj, table);
        let Some(r) = s.table_ref(&obj, table) else { continue };
        if !r.set.has_links() && !asked.starts_with(&target) {
            continue;
        }
        for d in r.schema.defs {
            let addr = format!("{target}.{}", d.id);
            let text = r.set.link(d.id).map(|e| e.text.to_string());
            if text.is_some() || addr == asked {
                v.push(Item { obj: obj.clone(), table, target: target.clone(), param: d.id.into(), addr, text })
            }
        }
    }
    v
}
#[derive(Default)]
struct Draft {
    /// What it was typed over.
    of: String,
    text: String,
}
pub fn show(g: &mut Grid, ui: &mut Ui, s: &mut Session) {
    let asked = s.win.formula.addr.clone();
    let list = items(s, &asked);
    if list.is_empty() {
        return;
    }
    let names: Vec<String> = list.iter().map(|i| crate::params::title_of(&i.addr, s.seq().map(|q| &**q))).collect();
    if !g.plain(tr("formula.title").text) && !names.iter().any(|n| g.plain(n)) {
        return;
    }
    let inside = s.win.formula.focus || g.reveal.as_ref().is_some_and(|a| list.iter().any(|i| i.addr == *a && i.text.is_some()));
    let o = g.head(ui, &Head { title: tr("formula.title").text, ..Head::new("formulas") }, inside);
    g.shown += list.len();
    if !o.open {
        return;
    }
    ui.push_scope("formulas");
    for (i, name) in list.iter().zip(&names) {
        ui.push_scope(i.addr.as_str());
        one(ui, s, i, name, g.reason.as_deref());
        ui.pop_scope();
    }
    ui.space(6.0);
    ui.pop_scope();
}
fn step(key: &'static str, name: &str) -> String {
    format!("{} · {name}", tr(key).text)
}
fn args(i: &Item, op: &str, more: Value) -> Value {
    let mut a = json!({"op": op, "target": i.target, "param": i.param});
    if let (Some(a), Some(m)) = (a.as_object_mut(), more.as_object()) {
        m.iter().for_each(|(k, v)| drop(a.insert(k.clone(), v.clone())))
    }
    a
}
/// What a formula listens to has been measured; else the command takes a while.
fn heard_already(s: &Session, text: &str) -> bool {
    let (Some(q), p) = (s.seq(), &s.f.p) else { return true };
    let e = pn_model::expr::Expr::new(text);
    e.refs().iter().filter(|r| r.is_signal()).all(|r| {
        let of = match r.who {
            Who::Track(t) => heard::Source::Track(t),
            Who::Clip(c) => heard::Source::Clip(c),
            Who::Score(_) => return true,
            // (the sound of the clip itself is one of the timeline's)
            _ => heard::Source::Timeline,
        };
        heard::clips(q, of, None).is_ok_and(|l| l.iter().all(|c| !heard::unmeasured(p, c)))
    })
}
fn unmeasured(s: &Session, text: &str) -> bool {
    !heard_already(s, text)
}
/// At once, or as a task where sound has to be listened to first.
fn run(ui: &mut Ui, s: &mut Session, text: &str, label: String, mut a: Value) -> bool {
    a["label"] = json!(label);
    if heard_already(s, text) && a.get("file").is_none() {
        return s.run(ui, "keyframe", a).is_some();
    }
    crate::verbs::media::background(s, ui, &label, "waveform", "keyframe", a);
    true
}
/// Where a text of several lines is typed: as high as it is, within the edges of the panel.
pub(super) fn lines_of(ui: &mut Ui, text: &str, min: f32, max: f32) -> Rect {
    let w = ui.avail().w - 2.0 * dim::PAD - 12.0;
    let n = ui.draw.text.wrap(text, T11, w.max(8.0)).lines.len() as f32;
    ui.alloc_fill(n.clamp(min, max) * T11.lh + 8.0).inset2(dim::PAD, 0.0)
}
fn one(ui: &mut Ui, s: &mut Session, i: &Item, name: &str, reason: Option<&str>) {
    let t = ui.theme;
    let standing = i.text.clone().unwrap_or_else(|| "value".into());
    let here = Params::table(s, std::slice::from_ref(&i.obj), i.table, |d| d.id == i.param);
    let row = here.as_ref().and_then(|p| Some((p, p.index(&i.param)?)));
    let now = row.as_ref().map_or(String::new(), |(p, k)| p.desc(*k).text_of(&p.value(*k)));
    let broken = row.as_ref().and_then(|(p, k)| p.broken(*k).map(str::to_string));
    // name, what it makes now, and away with it
    let mut r = ui.alloc_fill(24.0).inset2(dim::PAD, 0.0);
    if i.text.is_some() {
        let b = r.cut_r(24.0).mid_strip(dim::CTL_S);
        if IconButton::new("trash", Caption::keyed("remove", tr("formula.remove").text)).small().unavailable(reason).at(b).show(ui).clicked {
            s.run(ui, "keyframe", {
                let mut a = args(i, "expression", json!({"remove": true}));
                a["label"] = json!(step("formula.remove", name));
                a
            });
        }
    }
    let v = trf("formula.now", &[("v", &now)]);
    let w = (ui.draw.text.width(&v, N11) + 4.0).min(r.w * 0.5);
    let vr = r.cut_r(w);
    ui.draw.text_elided(vr, &v, N11, if broken.is_some() { t.text_4 } else { t.info }, Align::Right, Elide::Middle);
    let id = ui.id_of("now");
    ui.node(id, "now", vr, Role::Text, &now, |_| {});
    ui.draw.text_elided(r, name, T11.weight(600), t.text_2, Align::Left, Elide::Middle);
    // the text: a formula that fails is kept in the field, with why below it (`held`), and what stood there stays
    let slot = ui.id_of("draft");
    let d = ui.state::<Draft>(slot);
    if d.of != standing {
        *d = Draft { of: standing.clone(), text: standing.clone() }
    }
    let mut text = d.text.clone();
    if s.win.formula.focus && s.win.formula.addr == i.addr {
        s.win.formula.focus = false;
        let f = ui.id_of("text");
        ui.set_focus(f, true);
    }
    let r = lines_of(ui, &text, 1.0, 6.0);
    let esc = ui.input.peek_key().is_some_and(|k| k.key == Key::Escape);
    let f = TextField::new(Caption::keyed("text", tr("formula.text").text)).placeholder("value + 10 * sin(time)").multiline(1.0, 6.0).at(r).held().unavailable(reason).show(ui, &mut text);
    if f.cancelled {
        text = standing.clone()
    }
    // (asked for, and left with nothing in it: there is no expression)
    if i.text.is_none() && (f.cancelled || f.ended && esc && text.trim().is_empty()) {
        s.win.formula.addr.clear()
    }
    if f.ended && text.trim() != standing.trim() {
        // (nothing left of it: its own value again)
        let a = args(i, "expression", if text.trim().is_empty() { json!({"remove": true}) } else { json!({"expr": text.trim()}) });
        run(ui, s, &text, step("formula.text", name), a);
    }
    ui.state::<Draft>(slot).text = text;
    if let Some(why) = &broken {
        let r = ui.alloc_fill(16.0).inset2(dim::PAD, 0.0);
        let id = ui.id_of("why");
        let o = ui.interact(r, id, Sense::HOVER);
        ui.draw.text_elided(r, why, T10, t.warn, Align::Left, Elide::End);
        ui.tooltip(&o, why, None, None);
        ui.node(id, "why", r, Role::Text, why, |_| {});
        if unmeasured(s, &standing) {
            let r = ui.alloc_fill(26.0).inset2(dim::PAD, 0.0);
            if Button::new(Caption::keyed("measure", tr("formula.measure").text)).at(r.left_strip(140.0).mid_strip(dim::CTL)).show(ui).clicked {
                let l = tr("formula.measure").text.to_string();
                crate::verbs::media::background(s, ui, &l, "waveform", "keyframe", json!({"op": "measure", "label": l}));
            }
        }
    }
    let st = Stages::of(&standing);
    for k in 0..st.mods.len() {
        ui.push_scope(("mod", k));
        modifier(ui, s, i, name, &st, k, reason);
        ui.pop_scope();
    }
    add(ui, s, i, name, &st, reason);
    ui.space(4.0);
}
pub fn mod_name(k: usize) -> &'static str {
    pn_ui::i18n::pick(MODS[k].en, MODS[k].zh)
}
/// What can be listened to, as it is written, and what it is called.
fn sounds(s: &Session, i: &Item) -> Vec<(String, String)> {
    let Some(q) = s.seq() else { return vec![] };
    let mut v = vec![];
    if let Some(c) = s.clip_of(&i.obj).filter(|c| c.link != 0 && q.audio.iter().flat_map(|t| &t.clips).any(|x| x.link == c.link)) {
        let _ = c;
        v.push(("@clip".to_string(), tr("formula.own").text.to_string()))
    }
    v.push(("@timeline".into(), tr("formula.all").text.into()));
    for (k, t) in q.audio.iter().enumerate() {
        let name = if t.name.is_empty() { format!("A{}", k + 1) } else { format!("A{} {}", k + 1, t.name) };
        v.push((format!("@track:{}", t.id), name))
    }
    v
}
/// What a modifier does it does in time: it is seen doing it on the frame of the playhead.
fn runs(s: &Session, i: &Item) -> Option<crate::moving::About> {
    s.clip_of(&i.obj).map(|c| crate::moving::About::Runs(vec![c.id], true))
}
fn modifier(ui: &mut Ui, s: &mut Session, i: &Item, name: &str, st: &Stages, k: usize, reason: Option<&str>) {
    let t = ui.theme;
    let m = &st.mods[k];
    let d = m.def();
    let title = mod_name(m.kind);
    let mut r = ui.alloc_fill(24.0).inset2(dim::PAD, 0.0);
    let b = r.cut_r(24.0).mid_strip(dim::CTL_S);
    if IconButton::new("close", Caption::keyed("drop", tr("formula.drop").text)).small().unavailable(reason).at(b).show(ui).clicked {
        let mut a = args(i, "modifier", json!({"index": k, "remove": true}));
        a["label"] = json!(format!("{} · {title}", step("formula.drop", name)));
        s.run(ui, "keyframe", a);
    }
    let id = ui.id_of("head");
    let o = ui.interact(r, id, Sense::HOVER);
    ui.draw.text_elided(r, title, T11, t.text_2, Align::Left, Elide::End);
    ui.tooltip(&o, title, None, Some(pn_ui::i18n::pick(d.does, d.does_zh)));
    ui.node(id, "head", r, Role::Text, title, |_| {});
    for (n, p) in d.params.iter().enumerate() {
        let label = pn_ui::i18n::pick(p.en, p.zh);
        let l = format!("{title} · {label} · {name}");
        let set = |v: Value| args(i, "modifier", json!({"index": k, "params": {p.id: v}}));
        let now = m.arg(n).unwrap_or("").to_string();
        ui.push_scope(p.id);
        match p.kind {
            ArgKind::Number if now.is_empty() || now.parse::<f64>().is_ok() => {
                let x = now.parse::<f64>().unwrap_or(p.def) as f32;
                let (lo, hi) = (p.range[0] as f32, p.range[1] as f32);
                let wide = (p.def.abs() as f32 * 10.0).max(if p.unit == "s" { 2.0 } else { 10.0 });
                let addr = format!("{}#{k}.{}", i.addr, p.id);
                let whole = matches!(p.id, "seed" | "detail" | "every" if p.unit.is_empty()) || matches!(p.id, "note" | "controller" | "channel");
                let desc = ParamDesc { unit: p.unit, decimals: Some(if whole { 0 } else { 2 }), min: lo, max: hi, smin: lo.max(-wide), smax: hi.min(wide), ..ParamDesc::float(p.id, label).def(p.def as f32) };
                let val = ParamVal { addr: &addr, reason, ..ParamVal::scalar(x) };
                for a in ui.param_row(&desc, &val) {
                    match a {
                        ParamAct::Set { v, phase, .. } => s.set(ui, phase, &l, "keyframe", set(json!(if whole { v[0].round() } else { v[0] }))),
                        ParamAct::Reset => {
                            let mut a = set(Value::Null);
                            a["label"] = json!(l);
                            s.run(ui, "keyframe", a);
                        }
                        // a formula in the place of a number
                        ParamAct::Expr(text) => {
                            let mut a = set(json!(text.trim().trim_start_matches(['=', '＝']).trim()));
                            a["label"] = json!(l);
                            s.run(ui, "keyframe", a);
                        }
                        _ => {}
                    }
                }
            }
            ArgKind::Number | ArgKind::Param => {
                let r = ui.alloc_fill(dim::ROW);
                let v = labelled(ui, r, label);
                let slot = ui.id_of("draft");
                let dr = ui.state::<Draft>(slot);
                if dr.of != now {
                    *dr = Draft { of: now.clone(), text: now.clone() }
                }
                let mut text = dr.text.clone();
                let f = TextField::new(Caption::keyed("value", label)).at(v.mid_strip(22.0)).held().unavailable(reason).show(ui, &mut text);
                if f.cancelled {
                    text = now.clone()
                }
                let mut put = (f.ended && text.trim() != now).then(|| text.trim().to_string());
                if p.kind == ArgKind::Param {
                    // a parameter that is dragged here by its link glyph
                    if let Some(x) = ui.drop_target::<LinkDrag>(r, |_| true) {
                        if x.over {
                            ui.draw.stroke(r.inset(1.0), R2, 1.0, t.accent);
                        }
                        if x.dropped {
                            put = ui.dragged::<LinkDrag>().map(|d| format!("@{}", d.addr));
                        }
                    }
                }
                ui.state::<Draft>(slot).text = text;
                if let Some(x) = put {
                    let mut a = set(if x.is_empty() { Value::Null } else { json!(x) });
                    a["label"] = json!(l);
                    s.run(ui, "keyframe", a);
                }
            }
            ArgKind::Sound | ArgKind::Score => {
                let mut list: Vec<(String, String)> = match p.kind {
                    ArgKind::Sound => sounds(s, i),
                    _ => s.f.p.scores.iter().map(|x| (format!("@midi:{}", x.id), x.name.clone())).collect(),
                };
                if !p.need {
                    list.insert(0, (String::new(), "—".into()))
                }
                if !list.iter().any(|x| x.0 == now) {
                    list.push((now.clone(), now.clone()))
                }
                if p.kind == ArgKind::Score {
                    list.push(("file".into(), tr("formula.file").text.into()))
                }
                let r = ui.alloc_fill(dim::ROW);
                let v = labelled(ui, r, label);
                let choices: Vec<Choice> = list.iter().map(|x| Choice::new(&x.0, &x.1)).collect();
                let was = list.iter().position(|x| x.0 == now).unwrap_or(0);
                let (mut n, mut hover) = (was, None);
                let o = Dropdown::new(Caption::keyed("source", label), &choices).unavailable(reason).at(v.mid_strip(dim::CTL)).show_preview(ui, &mut n, &mut hover);
                let of = |n: usize| if list[n].0.is_empty() { Value::Null } else { json!(list[n].0) };
                if let Some(h) = hover.filter(|h| list[*h].0 != "file" && heard_already(s, &format!("value | audio({})", list[*h].0))) {
                    s.hover_choice(ui, &format!("{label} · {}", list[h].1), &format!("formula.{}.{k}", i.addr), "keyframe", set(of(h)), runs(s, i));
                }
                if o.changed && n != was {
                    match list[n].0.as_str() {
                        "file" => pick_file(s, ui, i, Some(k)),
                        x => {
                            let text = format!("value | audio({x})");
                            run(ui, s, if x.is_empty() { "value" } else { &text }, l, set(of(n)));
                        }
                    }
                }
            }
        }
        ui.pop_scope();
    }
}
fn pick_file(s: &mut Session, ui: &mut Ui, i: &Item, k: Option<usize>) {
    let t = ui.plat.open_panel(OpenPanel::file().types(&["mid", "midi", "smf"]).title(tr("formula.file").text));
    s.win.formula.file = Some((i.addr.clone(), k, t));
}
/// Once per pass: the answer of the panel.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    let Some(v) = s.win.formula.file.as_ref().and_then(|f| f.2.poll()) else { return };
    let Some((addr, k, _)) = s.win.formula.file.take() else { return };
    if let Some(f) = v.first() {
        let label = step("formula.add", &crate::params::title_of(&addr, s.seq().map(|q| &**q)));
        let mut a = json!({"op": "modifier", "target": addr, "file": f, "label": label});
        match k {
            Some(k) => a["index"] = json!(k),
            None => a["type"] = json!("midi"),
        }
        crate::verbs::media::background(s, ui, &label, "waveform", "keyframe", a);
    }
    ui.relayout();
}
/// Something else that a follower could begin with: the same parameter of the nearest other clip.
fn to_follow(s: &Session, i: &Item) -> Option<String> {
    let (q, me) = (s.seq()?, s.clip_of(&i.obj)?);
    let near = |c: &pn_model::ClipRef| (c.start - me.start).0.abs();
    let c = q.video.iter().flat_map(|t| &t.clips).filter(|c| c.id != me.id).min_by_key(|c| (near(c), c.id))?;
    let id = if i.target.starts_with("clip:") { i.param.as_str() } else { "position" };
    Some(format!("@clip:{}.{id}", c.id))
}
fn add(ui: &mut Ui, s: &mut Session, i: &Item, name: &str, st: &Stages, reason: Option<&str>) {
    let r = ui.alloc_fill(28.0).inset2(dim::PAD, 0.0);
    let title = tr("formula.add").text;
    let mut items = vec![Choice::new("", title)];
    items.extend((0..MODS.len()).map(|k| Choice::new(MODS[k].id, mod_name(k))));
    let (mut n, mut hover) = (0, None);
    let o = Dropdown::new(Caption::keyed("add", title), &items).unavailable(reason).at(r.left_strip(150.0f32.min(r.w)).mid_strip(dim::CTL)).show_preview(ui, &mut n, &mut hover);
    let make = |s: &Session, k: usize| -> Option<Value> {
        let m = &MODS[k];
        let params = match m.id {
            "follow" => json!({"source": to_follow(s, i)?}),
            "beat" if s.seq().is_none_or(|q| q.audio.iter().all(|t| t.clips.is_empty())) => json!({"bpm": 120}),
            _ => json!({}),
        };
        Some(args(i, "modifier", json!({"type": m.id, "params": params})))
    };
    // (a number that is not seen at this size is seen with one that is of it)
    let listens = |k: usize| matches!(MODS[k].id, "audio" | "beat");
    let all = "value | audio(@timeline)";
    if let Some(k) = hover.and_then(|h| h.checked_sub(1)).filter(|k| MODS[*k].id != "midi" && (!listens(*k) || heard_already(s, all))) {
        if let Some(a) = make(s, k) {
            s.hover_choice(ui, &format!("{title} · {}", mod_name(k)), &format!("formula.add.{}", i.addr), "keyframe", a, runs(s, i));
        }
    }
    let Some(k) = (o.changed && n > 0).then(|| n - 1) else { return };
    let label = format!("{} · {}", step("formula.add", name), mod_name(k));
    let _ = st;
    match MODS[k].id {
        "midi" if s.f.p.scores.is_empty() => pick_file(s, ui, i, None),
        _ => match make(s, k) {
            Some(a) => {
                run(ui, s, if listens(k) { all } else { "value" }, label, a);
            }
            None => s.toast(ui, Toast::new(ToastKind::Info, tr("formula.alone").text)),
        },
    }
}
