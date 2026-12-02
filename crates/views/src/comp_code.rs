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
];
#[derive(Default, Clone)]
struct Draft {
    text: String,
    /// What the node has that it was made of.
    of: String,
    on: bool,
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
        d = Draft { text: code.clone(), of: code.clone(), on: false }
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
    *ui.state::<Draft>(id) = d;
    ui.pop_scope();
}
