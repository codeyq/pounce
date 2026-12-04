//! The program of a custom node in the Inspector (comp-custom): checked at every letter, with what is wrong and where; set when it is left sound.
//! What is not sound yet stays in its field, and the node as it was.
use crate::inspector::grid::{Grid, Head};
use crate::session::Session;
use pn_model::pixel_code;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use serde_json::json;

type Id = pn_base::Id;

pub const STRINGS: &[Entry] = &[
    ("code.title", "Program", "程序"),
    ("code.hint", "a * 2    or    let v = …; out = …;", "a * 2    或    let v = …; out = …;"),
    ("code.unsound", "{why}. The node stays as it was", "{why}。节点保持不变"),
    ("code.stranger", "This program came from elsewhere and was not reviewed on this Mac: it is not compiled, the node hands its first picture on", "此程序来自别处，未在本机审核：不编译，节点传出第一个输入的画面"),
    ("code.review", "Reviewed: compile and draw", "已审核：编译并绘制"),
    ("code.reviewing", "Compiled apart…", "正在单独编译…"),
    ("code.hand", "The person at this Mac reviews programs from elsewhere", "来自别处的程序只能由本机的人审核"),
];
type Answer = std::sync::Arc<parking_lot::Mutex<Option<Result<(), String>>>>;
#[derive(Default, Clone)]
struct Draft {
    text: String,
    /// What the node has that it was made of.
    of: String,
    on: bool,
    /// A review that runs (the compiler takes its time, apart).
    review: Option<Answer>,
}
pub fn show(g: &mut Grid, ui: &mut Ui, s: &mut Session, comp: Id, node: Id) {
    let Some(code) = s.comp_node(comp, node).map(|n| n.params.text(pixel_code::CODE).to_string()) else { return };
    let o = g.head(ui, &Head { title: tr("code.title").text, depth: 1, ..Head::new("comp/code") }, false);
    g.shown += 1;
    if !o.open {
        return;
    }
    ui.push_scope(("comp/code", node));
    let id = ui.make_id("draft");
    let mut d = ui.remove_state::<Draft>(id).unwrap_or_default();
    if !d.on || d.of != code {
        d = Draft { text: code.clone(), of: code.clone(), on: false, review: d.review.take() }
    }
    let wrong = |t: &str| match t.trim().is_empty() {
        true => None,
        false => pixel_code::parse(t).err().map(|e| e.to_string()).map(|e| crate::said::error(&e).unwrap_or(e)),
    };
    let why = wrong(&d.text);
    let f = TextField::new(Caption::keyed("code", tr("code.title").text)).multiline(5.0, 18.0).placeholder(tr("code.hint").text).invalid(why.as_deref()).show(ui, &mut d.text);
    let why = wrong(&d.text);
    d.on = d.text != code;
    if f.cancelled {
        d.on = false
    } else if (f.ended || f.focus_lost) && d.on {
        match &why {
            None => {
                let label = format!("{} · {}", tr("code.title").text, s.comp_node(comp, node).map(crate::comp::node_name).unwrap_or_default());
                if s.run(ui, "param_set", json!({"target": format!("comp:{comp}/{node}"), "values": {"code": d.text}, "label": label})).is_some() {
                    d.on = false
                }
            }
            Some(w) => ui.set_hint(&trf("code.unsound", &[("why", w)])),
        }
    }
    if let Some(w) = &why {
        let r = ui.alloc_fill(20.0).inset2(dim::PAD, 0.0);
        ui.draw.text_elided(r, w, T10, ui.theme.err, Align::Left, Elide::End);
        ui.node(id.child("why"), "why", r, Role::Text, w, |_| {});
    }
    stranger(ui, s, comp, node, &code, &mut d);
    *ui.state::<Draft>(id) = d;
    ui.pop_scope();
}
/// A program from elsewhere that nobody reviewed here: said where it is read, and reviewed there by the person.
fn stranger(ui: &mut Ui, s: &mut Session, comp: Id, node: Id, code: &str, d: &mut Draft) {
    if let Some(r) = d.review.as_ref().and_then(|a| a.lock().take()) {
        d.review = None;
        if let Err(e) = r {
            s.refused(ui, "comp", None, &e)
        }
        ui.relayout()
    }
    if code.trim().is_empty() || pixel_code::program(code).is_err() || pn_engine::code::state(code) != pn_engine::code::State::Stranger {
        return;
    }
    let r = ui.alloc_fill(34.0).inset2(dim::PAD, 2.0);
    ui.draw.text_wrapped(r, tr("code.stranger").text, T10, ui.theme.warn, Align::Left, 2);
    let at = ui.make_id("stranger");
    ui.node(at, "stranger", r, Role::Text, tr("code.stranger").text, |_| {});
    let r = ui.alloc_fill(28.0).inset2(dim::PAD, 3.0);
    let busy = d.review.is_some();
    let b = Button::new(tr("code.review")).icon("check").busy(busy.then_some(tr("code.reviewing").text)).at(r.left_strip(200.0)).show(ui);
    if !b.clicked || busy {
        return;
    }
    // whoever operates the window in place of the person is not the person
    if s.driven {
        s.toast(ui, Toast::new(ToastKind::Warn, tr("code.hand").text));
        s.undone = Some("the person at this Mac reviews programs that came from elsewhere".into());
        return;
    }
    let answer: Answer = Default::default();
    d.review = Some(answer.clone());
    let (app, here, wake) = (s.app.clone(), s.app.here(), ui.waker());
    let args = json!({"op": "review", "comp": format!("comp:{comp}"), "node": format!("comp:{comp}/{node}"), "values": {"code": code}});
    pn_base::sys::spawn("pounce.code.review", pn_base::sys::Qos::UserInitiated, move || {
        let c = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
        let r = app.for_project(&here, || app.call(&c, "comp", args)).map(drop).map_err(|e| format!("{e:#}"));
        *answer.lock() = Some(r);
        wake.wake()
    });
}
