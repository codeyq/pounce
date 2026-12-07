//! Verbs of buses (GT-3): what the mixer, the menus and the keys do with a selected bus.
use crate::objects::*;
use crate::session::Session;
use pn_base::Id;
use pn_model::*;
use pn_ui::prelude::{Ui, tr};
use serde_json::json;

/// Selected buses, the main output left out.
pub fn selected(s: &Session) -> Vec<Id> {
    let Some(q) = s.seq() else { return vec![] };
    s.ids(Kind::Bus).into_iter().filter(|i| q.bus(*i).is_some()).collect()
}
/// False: the verb is not one of buses.
pub fn run(s: &mut Session, ui: &mut Ui, v: &str, ids: &[Id]) -> bool {
    let Some(q) = s.seq().cloned() else { return false };
    let Some(first) = ids.first().and_then(|i| q.bus(*i)).cloned() else { return false };
    let addr = |i: &Id| format!("bus:{i}");
    let label = format!("{} · {}", ui.cmds.label(v), crate::audio::routing::bus_name(&q, first.id));
    let all = |ops: Vec<serde_json::Value>| json!({"ops": ops, "label": label});
    match v {
        "object.remove" | "object.removeClose" => {
            let ops = ids.iter().map(|i| json!({"tool": "audio_bus", "args": {"op": "remove", "bus": addr(i)}})).collect();
            s.run(ui, "batch", all(ops));
            s.sel.replace(crate::audio::MAIN);
        }
        "object.enable" | "object.solo" => {
            let solo = v == "object.solo";
            let on = ids.iter().filter_map(|i| q.bus(*i)).any(|b| if solo { b.solo } else { b.muted });
            let key = if solo { "solo" } else { "muted" };
            let ops = ids.iter().map(|i| json!({"tool": "audio_bus", "args": {"op": "set", "bus": addr(i), "values": {key: !on}}})).collect();
            s.run(ui, "batch", all(ops));
        }
        "object.duplicate" => {
            // a new bus with the same strip; what feeds the old one stays with it
            let Some(new) = s.run(ui, "audio_bus", json!({"op": "add", "name": first.name, "label": label})).and_then(|o| o.json["bus"].as_str().map(String::from)) else { return true };
            s.run(ui, "param_set", json!({"target": new, "values": first.audio.to_view(schemas::track_audio(), None), "label": label}));
            let fx: Vec<String> = first.afx.iter().map(|e| format!("fx:{}", e.id)).collect();
            if !fx.is_empty() {
                s.run(ui, "fx", json!({"op": "copy", "fxs": fx, "target": new, "label": label}));
            }
        }
        "object.copy" => {
            let payload = json!({"pounce": "strip", "of": "bus", "values": first.audio.to_view(schemas::track_audio(), None)});
            ui.plat.set_clipboard_text(&payload.to_string());
            s.app.set_clipboard(payload);
        }
        "object.paste" | "object.pasteOnto" => crate::mixer::paste_strip(s, ui, &ids.iter().map(addr).collect::<Vec<_>>(), &label),
        "object.reset" => {
            let a: Vec<String> = ids.iter().map(addr).collect();
            s.run(ui, "param_set", json!({"targets": a, "values": {"volume": null, "pan": null}, "label": format!("{} · {}", ui.cmds.label(v), tr("audio.fader").text)}));
        }
        "object.address" => ui.plat.set_clipboard_text(&ids.iter().map(addr).collect::<Vec<_>>().join(" ")),
        _ => return false,
    }
    true
}
