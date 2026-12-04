//! Deliverables of one timeline in the window (cm-trims): which one the timeline is seen for, and what the chosen clips, or the timeline, have for it.
use crate::inspector::grid::{Grid, Head};
use crate::objects::{Kind, Obj};
use crate::params::{Params, Table};
use crate::session::Session;
use crate::verbs::acts;
use pn_model::*;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};

pub const STRINGS: &[Entry] = &[
    ("trims.own", "Its own", "自身设置"),
    ("trims.for", "Trim for {name}", "{name} 的修整"),
    ("trims.hint", "Behind the grade, seen for {name} alone", "位于调色之后，仅用于 {name}"),
    ("reason.no_target", "The timeline has no target", "时间线没有交付版本"),
    ("reason.target_seen", "Show a target first", "请先查看一个版本"),
    ("reason.no_trim", "Nothing is trimmed", "没有修整"),
];
/// What of a node a trim offers here; everything else of it is there by command.
const SHOWN: [&str; 16] = ["exposure", "contrast", "pivot", "saturation", "temp", "tint", "lift", "gamma", "gain", "offset", "highlights", "shadows", "position", "zoom", "rotation", "hue"];

fn target(s: &Session) -> Option<String> {
    let q = s.seq()?;
    s.f.p.target_of(q).map(|t| t.name.clone())
}
pub fn section(g: &mut Grid, ui: &mut Ui, s: &mut Session, objs: &[Obj]) {
    let Some(name) = target(s) else { return };
    let Some(mut p) = Params::table(s, objs, Table::Trim, |d| SHOWN.contains(&d.id)) else { return };
    p.with_ui(ui);
    let title = trf("trims.for", &[("name", &name)]);
    let mut groups: Vec<&str> = vec![];
    for d in schemas::node().defs.iter().filter(|d| SHOWN.contains(&d.id)) {
        if !groups.contains(&d.group) {
            groups.push(d.group)
        }
    }
    let rows: Vec<usize> = groups.iter().flat_map(|k| g.rows(&p, k, &[])).collect();
    let hint = trf("trims.hint", &[("name", &name)]);
    let key = if matches!(objs.first(), Some(Obj::Timeline(_))) { "timeline/trim" } else { "clip/trim" };
    g.listed(ui, s, &mut p, &groups, rows, Head { title: &title, ..Head::new(key) }, |g, ui, _, _| {
        let c = ui.theme.text_3;
        g.hint(ui, &hint, c);
        g.buttons(ui, &["deliverable.reset"])
    });
    p.apply(ui, s)
}
fn clips(s: &Session) -> Vec<ClipRef> {
    let mut v = s.target_clips();
    v.retain(|c| s.track_of(c.id).is_some_and(|t| t.0.kind == TrackKind::Video));
    v
}
pub fn update(s: &mut Session, ui: &mut Ui) {
    let why = |on: bool, id: &'static str| if on { Ok(()) } else { Err(tr(id).text) };
    let (seq, some, seen) = (s.seq().is_some(), !s.f.p.targets.is_empty(), target(s));
    for id in ["deliverable.sdr", "deliverable.hdr"] {
        ui.cmds.enable(id, why(seq, "reason.no_timeline"))
    }
    ui.cmds.enable("deliverable.next", if !seq { why(false, "reason.no_timeline") } else { why(some, "reason.no_target") });
    ui.cmds.enable("deliverable.remove", why(seen.is_some(), "reason.target_seen"));
    let trimmed = seen.as_ref().is_some_and(|t| clips(s).iter().any(|c| trims::of(&c.trims, t).is_some()) || s.seq().is_some_and(|q| trims::of(&q.trims, t).is_some()));
    ui.cmds.enable("deliverable.reset", if seen.is_none() { why(false, "reason.target_seen") } else { why(trimmed, "reason.no_trim") });
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    if !matches!(id, "deliverable.sdr" | "deliverable.hdr" | "deliverable.next" | "deliverable.reset" | "deliverable.remove") {
        return false;
    }
    if !acts(phase) {
        return true;
    }
    let Some(q) = s.seq().cloned() else { return true };
    let label = ui.cmds.label(id).to_string();
    let go = |s: &mut Session, ui: &mut Ui, label: String, a: Value| {
        let mut a = a;
        (a["op"], a["timeline"], a["label"]) = (json!("trim"), json!(format!("timeline:{}", q.id)), json!(label));
        s.run(ui, "color_manage", a)
    };
    match id {
        "deliverable.sdr" | "deliverable.hdr" => {
            let (name, values) = if id == "deliverable.sdr" { ("SDR", json!({"output": "rec709", "peak_nits": 100})) } else { ("HDR", json!({"output": "pq", "peak_nits": 1000})) };
            // (it may be there: then it is shown)
            let a = if s.f.p.target(name).is_some() { json!({"target": name, "show": true}) } else { json!({"target": name, "values": values, "show": true}) };
            go(s, ui, format!("{label} · {}", q.name), a);
            s.click(Obj::Timeline(q.id), None);
        }
        "deliverable.next" => {
            let all: Vec<String> = s.f.p.targets.iter().map(|t| t.name.clone()).collect();
            let at = all.iter().position(|t| *t == q.target);
            let next = match at {
                None => all.first(),
                Some(i) => all.get(i + 1),
            };
            let a = match next {
                Some(t) => json!({"target": t, "show": true}),
                None => json!({"show": false}),
            };
            let said = next.cloned().unwrap_or_else(|| tr("trims.own").text.to_string());
            if go(s, ui, format!("{label} · {said}"), a).is_some() {
                ui.set_hint(&said)
            }
        }
        "deliverable.remove" => {
            let Some(t) = target(s) else { return true };
            go(s, ui, format!("{label} · {t}"), json!({"target": t, "remove": true}));
        }
        _ => {
            let Some(t) = target(s) else { return true };
            let v: Vec<String> = clips(s).iter().filter(|c| trims::of(&c.trims, &t).is_some()).map(|c| format!("clip:{}", c.id)).collect();
            let a = if v.is_empty() || s.ids(Kind::Timeline).contains(&q.id) { json!({"target": t, "whole": true, "remove": true}) } else { json!({"target": t, "clips": v, "remove": true}) };
            go(s, ui, format!("{label} · {t}"), a);
        }
    }
    true
}
