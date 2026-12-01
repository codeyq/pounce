//! What is done to a gap that was chosen (GT-3): its time is closed, filled, copied, made longer or shorter. Everything is the command `gap`.
use super::cut;
use crate::objects::*;
use crate::session::{FILE_ID, Session};
use pn_base::*;
use pn_model::edit::{Gap, gap_at};
use pn_model::*;
use pn_ui::i18n::Entry;
use pn_ui::prelude::{Ui, tr};
use serde_json::{Value, json};

pub const STRINGS: &[Entry] = &[
    ("gap.length", "Length", "长度"),
    ("gap.no_source", "Open the media that fill it in the source viewer", "先在源查看器中打开用来填充的素材"),
    ("gap.source", "Source", "素材"),
    ("gap.one", "One gap at a time", "一次只能选一个空隙"),
];
/// A gap of the timeline as it is now.
pub fn of(q: &Sequence, o: &Obj) -> Option<Gap> {
    let Obj::Gap(track, from) = o else { return None };
    gap_at(q, *track, *from).filter(|g| g.from == *from)
}
/// The chosen gaps.
pub fn chosen(s: &Session) -> Vec<Gap> {
    let Some(q) = s.seq() else { return vec![] };
    s.sel.iter().filter_map(|o| of(q, o)).collect()
}
pub fn addr(q: &Sequence, g: &Gap) -> String {
    format!("{}@{}f", q.track_label(g.track), q.rate.to_frame_round(g.from))
}
pub fn addrs(q: &Sequence, v: &[Gap]) -> Vec<String> {
    v.iter().map(|g| addr(q, g)).collect()
}
/// What fills a gap: what the source viewer shows, from in to out where it is marked.
fn source(s: &Session) -> Option<Value> {
    (s.source.media != 0 && s.source.media != FILE_ID && s.f.p.media.contains_key(&s.source.media)).then(|| json!({"media": format!("media:{}", s.source.media)}))
}
/// Why the chosen gaps cannot be filled.
pub fn fillable(s: &Session) -> std::result::Result<(), &'static str> {
    let v = chosen(s);
    match v.len() {
        0 => Err(tr("cut.no_gap").text),
        1 => source(s).map(drop).ok_or(tr("gap.no_source").text),
        2 if (v[0].from, v[0].to) == (v[1].from, v[1].to) => source(s).map(drop).ok_or(tr("gap.no_source").text),
        _ => Err(tr("gap.one").text),
    }
}
/// The gap is gone: its clips are what comes next.
pub fn fill(s: &mut Session, ui: &mut Ui, speed: bool) {
    let Some(q) = s.seq().cloned() else { return };
    if let Err(e) = fillable(s) {
        ui.set_hint(e);
        return;
    }
    let (v, Some(src)) = (chosen(s), source(s)) else { return };
    let id = if speed { "gap.fillSpeed" } else { "gap.fill" };
    let label = format!("{} · {}", ui.cmds.label(id), q.track_label(v[0].track));
    let a = json!({"op": "fill", "gaps": addrs(&q, &v), "source": src, "how": if speed { "speed" } else { "trim" }, "label": label});
    if let Some(o) = s.run(ui, "gap", a) {
        let made: Vec<Id> = ["video", "audio"].iter().flat_map(|k| o.json[k].as_array().into_iter().flatten().filter_map(pn_commands::id_of).collect::<Vec<_>>()).collect();
        crate::timeline::take_clips(s, &made);
    }
}
/// Whether it was done.
pub fn length(s: &mut Session, ui: &mut Ui, v: &[Gap], frames: i64, label: String) -> bool {
    let Some(q) = s.seq().cloned() else { return true };
    let a = json!({"op": "set", "gaps": addrs(&q, v), "length": format!("{frames}f"), "label": label});
    let name = tr("gap.length").text;
    cut::rippling(s, ui, name, &[], |s, ui| s.run(ui, "gap", a).map(|o| o.json)).is_some()
}
pub fn verb(s: &mut Session, ui: &mut Ui, id: &str, objs: &[Obj], label: String) {
    let Some(q) = s.seq().cloned() else { return };
    let v: Vec<Gap> = objs.iter().filter_map(|o| of(&q, o)).collect();
    if v.is_empty() {
        return;
    }
    let name = ui.cmds.label(id);
    let all = addrs(&q, &v);
    match id {
        "object.remove" | "object.removeClose" | "object.cut" => {
            let op = if id == "object.cut" { "cut" } else { "close" };
            if op == "cut" && v.len() > 1 {
                ui.set_hint(tr("gap.one").text);
                return;
            }
            let a = json!({"op": op, "gaps": all, "label": label});
            if cut::rippling(s, ui, &name, &[], |s, ui| s.run(ui, "gap", a).map(|o| o.json)).is_some() {
                s.sel.clear();
                s.held = false;
            }
        }
        "object.copy" => {
            if v.len() > 1 {
                ui.set_hint(tr("gap.one").text);
                return;
            }
            s.run(ui, "gap", json!({"op": "copy", "gaps": all}));
        }
        // a second one behind it: as long again
        "object.duplicate" => {
            let calls: Vec<Value> = v
                .iter()
                .map(|g| json!({"tool": "gap", "args": {"op": "set", "gaps": [addr(&q, g)], "length": format!("{}f", q.rate.to_frame_round(g.dur()) * 2)}}))
                .rev()
                .collect();
            cut::rippling(s, ui, &name, &[], |s, ui| s.run(ui, "batch", json!({"ops": calls, "label": label})).map(|o| o.json));
        }
        x if x.starts_with("object.nudge") => {
            let [g] = &v[..] else {
                ui.set_hint(tr("gap.one").text);
                return;
            };
            let n = super::object::nudge(s, x, &[g.to], &Default::default());
            let a = json!({"op": "trim", "gaps": all, "edge": "tail", "delta": format!("{n}f"), "merge": true, "label": label});
            cut::rippling(s, ui, &name, &[], |s, ui| s.run(ui, "gap", a).map(|o| o.json));
        }
        _ => {}
    }
}
/// A length on the clipboard opens as a gap at the playhead, on the target tracks.
pub fn paste(s: &mut Session, ui: &mut Ui) {
    let Some(q) = s.seq().cloned() else { return };
    let on: Vec<String> = q.tracks().filter(|t| t.target && !t.locked).map(|t| q.track_label(t.id)).collect();
    let name = ui.cmds.label("object.paste");
    let label = format!("{name} · {}", Kind::Gap.name());
    let mut a = json!({"op": "paste", "at": format!("{}f", q.rate.to_frame_round(q.rate.snap_down(s.f.t))), "label": label});
    if !on.is_empty() {
        a["tracks"] = json!(on);
    }
    cut::rippling(s, ui, &name, &[], |s, ui| s.run(ui, "gap", a).map(|o| o.json));
}
/// Gaps of the same track, in order.
pub fn siblings(q: &Sequence, track: Id) -> Vec<Obj> {
    pn_model::edit::gaps_of(q, &[track]).iter().map(|g| Obj::Gap(g.track, g.from)).collect()
}
