//! Why (G-48): where a value comes from, from the default to what is used, with the evidence of automatic ones; and the answers to what the
//! parameter component asks for (links).
use crate::objects::*;
use crate::params::{self, ParamRequest, Params, Table};
use crate::session::Session;
use pn_commands::why::{Origin, explain};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("why.default", "Default", "默认"),
    ("why.detected", "Detected", "检测"),
    ("why.project", "Project", "项目"),
    ("why.camera_rule", "Camera rule", "摄影机规则"),
    ("why.media", "Media item", "媒体"),
    ("why.track", "Track", "轨道"),
    ("why.keyframe", "Keyframes", "关键帧"),
    ("why.disabled", "Disabled", "已停用"),
    ("why.preset", "Preset", "预设"),
    ("why.certain", "{n} % certain", "{n} % 可信"),
    ("why.none", "Nothing is known about this value", "没有此数值的来源信息"),
    ("why.empty", "None", "无"),
];
/// Name of a level.
pub fn level(l: &str, o: Option<&Obj>) -> String {
    match l {
        "default" => tr("why.default").text.into(),
        "detected" => tr("why.detected").text.into(),
        "project" => tr("why.project").text.into(),
        "camera_rule" => tr("why.camera_rule").text.into(),
        "media" => tr("why.media").text.into(),
        "track" => tr("why.track").text.into(),
        "keyframe" => tr("why.keyframe").text.into(),
        "disabled" => tr("why.disabled").text.into(),
        "preset" => tr("why.preset").text.into(),
        _ => o.map_or(String::new(), |o| o.kind().name().to_string()),
    }
}
/// Parameter behind an address, with its chain.
fn chain(s: &Session, addr: &str) -> Option<(Params, usize, Obj, Vec<Origin>)> {
    let addr = addr.split(['@', '[']).next().unwrap_or(addr);
    let (o, t, id) = s.param_at(addr)?;
    // "node:12/1" is the first one, whatever its id
    let o = if matches!(o, Obj::Node(..)) { s.settle(o) } else { o };
    let seq = s.f.seq.clone().unwrap_or_default();
    let target = match (&o, t) {
        (Obj::Clip(i), Table::Content) if addr.starts_with("generator:") => pn_commands::tools::params::Target::Generator(*i),
        (Obj::Clip(i), Table::Content) => pn_commands::tools::params::Target::Title(*i),
        (Obj::Timeline(_) | Obj::Bus(0), Table::Main) => pn_commands::tools::params::Target::Master,
        _ => params::target_of(&o)?,
    };
    let c = explain(&s.f.p, &seq, &target, &id, s.f.t)?;
    let p = Params::table(s, std::slice::from_ref(&o), t, |d| d.id == id)?;
    let i = p.index(&id)?;
    Some((p, i, o, c))
}
/// The chain in one line, for the tooltip of the modified dot.
pub fn line(s: &Session, addr: &str) -> String {
    let Some((p, i, o, c)) = chain(s, addr) else { return String::new() };
    let one = |x: &Origin| {
        let v = p.text_value(i, &x.value);
        let v = if v.is_empty() { tr("why.empty").text.to_string() } else { v };
        format!("{} {v}", level(x.level, Some(&o)))
    };
    c.iter().map(one).collect::<Vec<_>>().join("  ›  ")
}
#[derive(Default)]
struct Open {
    addr: String,
    anchor: Rect,
}
fn slot() -> Id {
    Id::new("param.why")
}
/// Where the row of the subject is on screen, for popovers that keys open.
pub fn remember_row(ui: &mut Ui, r: Rect) {
    *ui.state::<Rect>(Id::new("param.row")) = r;
}
/// Once per frame, after the panels: what the parameter component asked for, and the open Why.
pub fn requests(ui: &mut Ui, s: &mut Session) {
    for q in ui.drain::<ParamRequest>() {
        match q.act {
            ParamAct::Why => {
                let row = *ui.state::<Rect>(Id::new("param.row"));
                let at = ui.input.mouse;
                let anchor = if row.w > 0.0 && ui.subject() == q.addr { row } else { rect(at.x, at.y, 1.0, 1.0) };
                *ui.state::<Open>(slot()) = Open { addr: q.addr, anchor };
                ui.open_popup(slot().child("pop"), slot());
            }
            ParamAct::LinkTo(source) => link(s, ui, &q.addr, &source),
            ParamAct::GoToSource => go_to_source(s, ui, &q.addr),
            ParamAct::Formula => super::formulas::ask(s, ui, q.addr.split(['[', '@']).next().unwrap_or("")),
            ParamAct::Expr(_) => {
                ui.held_back(tr("param.no_expressions").text);
                s.toast(ui, Toast::new(ToastKind::Info, tr("param.no_expressions").text))
            }
            // the application's settings have no keyframes
            _ => {}
        }
    }
    for q in ui.drain::<LinkRequest>() {
        link(s, ui, &q.follower, &q.source);
    }
    popover(ui, s);
}
/// One parameter follows another: what a drag of the link glyph asks for.
fn link(s: &mut Session, ui: &mut Ui, follower: &str, source: &str) {
    let of = |a: &str| a.split_once('/').filter(|x| x.0.starts_with("comp:")).map(|x| (x.0.to_string(), x.1.to_string()));
    let text = match (of(follower), of(source)) {
        // in one composition: by the number of the node alone, so that copies of the composition follow their own
        (Some(a), Some(b)) if a.0 == b.0 => format!("@comp/{}", b.1),
        _ => format!("@{source}"),
    };
    let label = format!("{} · {}", tr("param.link"), params::title_of(follower, s.seq().map(|q| &**q)));
    s.run(ui, "link", json!({"op": "set", "target": follower, "expression": text, "label": label}));
}
fn go_to_source(s: &mut Session, ui: &mut Ui, addr: &str) {
    let Some((o, t, id)) = s.param_at(addr) else { return };
    let Some(text) = s.table_ref(&o, t).and_then(|r| r.set.link(&id).map(|e| e.text.to_string())) else { return };
    // more than a name: the text itself
    if text.contains([' ', '(', '+', '-', '*', '/', '|']) && !text.starts_with("@comp") {
        super::formulas::ask(s, ui, addr);
        return;
    }
    let source = text.trim_start_matches('@');
    let source = match (source.strip_prefix("comp/"), &o) {
        (Some(n), Obj::CompNode(c, _)) => format!("comp:{c}/{n}"),
        _ => source.to_string(),
    };
    if s.param_at(&source).is_some() {
        s.choose(&source);
        ui.set_subject(&source);
    }
}
fn popover(ui: &mut Ui, s: &mut Session) {
    let id = slot().child("pop");
    if !ui.popup_open(id) {
        return;
    }
    let (addr, anchor) = {
        let o = ui.state::<Open>(slot());
        (o.addr.clone(), o.anchor)
    };
    let found = chain(s, &addr);
    let title = params::title_of(&addr, s.seq().map(|q| &**q));
    let mut go = None;
    let offer = crate::verbs::suggest::of_value(s, &addr);
    let lock = crate::desk::locked(s);
    let mut take = false;
    ui.popup(id, &PopupOpts::new(anchor, 320.0).side(Side::Left).pad(0.0), |ui| {
        let t = ui.theme;
        ui.gap(0.0);
        ui.push_scope("why");
        let mut h = ui.alloc_fill(32.0).inset2(12.0, 0.0);
        ui.draw.icon(h.cut_l(18.0).left_strip(14.0), "info", 14.0, t.text_3);
        let name = found.as_ref().map(|(_, _, o, _)| s.name(o)).unwrap_or_default();
        let w = ui.draw.text.width(&name, T11).min(h.w * 0.5);
        ui.draw.text_elided(h.cut_r(w), &name, T11, t.text_3, Align::Right, Elide::Middle);
        h.cut_r(8.0);
        ui.draw.text_elided(h, &title, T11.weight(600), t.text_1, Align::Left, Elide::End);
        match &found {
            None => {
                let line = match crate::prefs::find(addr.trim_start_matches("app.")) {
                    Some(d) => format!("{}  ›  {}", tr("why.default"), d.show(&s.prefs)),
                    None => tr("why.none").text.into(),
                };
                let r = ui.alloc_fill(24.0).inset2(12.0, 0.0);
                ui.draw.text_elided(r, &line, T11, t.text_2, Align::Left, Elide::End);
            }
            Some((p, i, o, c)) => {
                for (n, x) in c.iter().enumerate() {
                    if row(ui, p, *i, o, x, n, c.len()) {
                        go = Some(x.address.clone());
                    }
                }
            }
        }
        if let Some(o) = &offer {
            take = suggestion(ui, o, lock.as_deref());
        }
        // the address agents use
        let mut f = ui.alloc_fill(28.0).inset2(12.0, 0.0);
        let hair = ui.draw.hair();
        ui.draw.rect(rect(f.x - 12.0, f.y, f.w + 24.0, hair), t.line_soft);
        let b = IconButton::new("copy", Caption::keyed("copy", &ui.cmds.label("object.address"))).small().at(f.cut_r(20.0).centered(20.0, 20.0)).show(ui);
        if b.clicked {
            ui.plat.set_clipboard_text(&addr);
        }
        ui.draw.text_elided(f, &addr, N10, t.text_3, Align::Left, Elide::Middle);
        ui.pop_scope();
    });
    if let Some(o) = offer.filter(|_| take) {
        crate::verbs::suggest::take(s, ui, o);
    }
    if let Some(a) = go {
        ui.close_popup(id);
        show(s, ui, &a);
    }
}
/// What automatic grading left to the person, and why; true: take it.
fn suggestion(ui: &mut Ui, o: &crate::verbs::suggest::Offer, lock: Option<&str>) -> bool {
    let t = ui.theme;
    let text = format!("{}: {}", ui.cmds.label("grade.auto"), o.why);
    let w = ui.avail().w - 24.0;
    let h = ui.draw.text.wrap_limited(&text, T11, w, 0).height;
    let mut r = ui.alloc_fill(6.0 + h + 6.0 + 18.0 + 8.0).inset2(12.0, 0.0);
    let hair = ui.draw.hair();
    ui.draw.rect(rect(r.x - 12.0, r.y, r.w + 24.0, hair), t.line_soft);
    r.cut_t(6.0);
    Label::new(&text).wrap(0).at(r.cut_t(h)).show(ui);
    r.cut_t(6.0);
    let b = r.cut_t(18.0);
    let w = (ui.draw.text.width(&o.label, T11.weight(500)).ceil() + 16.0).max(44.0).min(b.w);
    Button::new(Caption::keyed("suggested", &o.label)).small().unavailable(lock).at(rect(b.r() - w, b.y, w, b.h)).show(ui).clicked
}
/// One level; true when the user wants to go there.
fn row(ui: &mut Ui, p: &Params, i: usize, o: &Obj, x: &Origin, n: usize, of: usize) -> bool {
    let t = ui.theme;
    let more = !x.evidence.is_empty() || x.confidence.is_some();
    let r = ui.alloc_fill(if more { 40.0 } else { 26.0 });
    let id = ui.make_id(n);
    let resp = ui.press_row("why", r, id);
    if resp.hovered {
        ui.draw.rect(r, t.bg_hover);
    }
    // the chain: a line that joins the levels
    let cx = r.x + 19.0;
    let top = r.y + 13.0;
    if n > 0 {
        ui.draw.vline(cx, r.y, top - r.y, t.line_strong);
    }
    if n + 1 < of {
        ui.draw.vline(cx, top, r.b() - top, t.line_strong);
    }
    if x.used {
        ui.draw.circle(vec2(cx, top), 4.0, t.accent);
    } else {
        ui.draw.circle(vec2(cx, top), 4.0, t.bg_popover);
        ui.draw.ring(vec2(cx, top), 3.5, 1.0, t.line_strong);
    }
    let mut b = rect(r.x + 32.0, r.y, r.w - 44.0, 26.0);
    let name = level(x.level, Some(o));
    ui.draw.text_elided(b.cut_l(88.0), &name, T11, if x.used { t.text_1 } else { t.text_2 }, Align::Left, Elide::End);
    let v = p.text_value(i, &x.value);
    let v = if v.is_empty() { tr("why.empty").text.to_string() } else { v };
    ui.draw.text_elided(b, &v, T11.weight(if x.used { 600 } else { 400 }), if x.used { t.text_1 } else { t.text_3 }, Align::Right, Elide::Middle);
    if more {
        let mut e = rect(r.x + 32.0, r.y + 22.0, r.w - 44.0, 14.0);
        if let Some(c) = x.confidence {
            let c = trf("why.certain", &[("n", &format!("{:.0}", c * 100.0))]);
            let w = ui.draw.text.width(&c, T10).ceil();
            ui.draw.text_in(e.cut_r(w), &c, T10, t.text_3, Align::Right);
            e.cut_r(6.0);
        }
        let words = crate::said::evidence(&x.evidence);
        ui.draw.text_elided(e, &words, T10, t.text_3, Align::Left, Elide::End);
        ui.tooltip(&resp, &words, None, Some(&x.address));
    } else {
        ui.tooltip(&resp, &x.address, None, None);
    }
    let label = format!("{name}: {v}");
    let used = x.used;
    let addr = x.address.clone();
    ui.node(id, n, r, Role::Button, &label, |n| {
        n.flag(Flags::SELECTED, used);
        n.addr = addr;
    });
    resp.clicked
}
/// Show the object an address belongs to and make the parameter the subject.
pub fn show(s: &mut Session, ui: &mut Ui, addr: &str) {
    let (head, param, _) = pn_commands::tools::params::split_param(addr);
    if let Some(o) = s.object_at(&head) {
        if !o.kind().is_part() {
            s.click(o, None);
        }
    }
    if param.is_some() {
        s.choose(addr);
        ui.set_subject(addr);
    }
    ui.relayout();
}
