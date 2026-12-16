//! Time code in the window (aud-chase): Play › Timecode sync… opens a popover of the bottom bar with the fields of `device op=timecode`; while code is
//! chased or sent, a light there says what holds (held, running free, no code) and opens the same popover.
use crate::audio::routing::row;
use crate::number_field::Number;
use crate::session::Session;
use parking_lot::Mutex;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("tc.title", "Timecode sync", "时间码同步"),
    ("tc.mode", "Mode", "模式"),
    ("tc.off", "Off", "关"),
    ("tc.chase", "Chase", "跟随"),
    ("tc.generate", "Send MIDI time code", "发送 MIDI 时间码"),
    ("tc.source", "Source", "来源"),
    ("tc.ltc", "LTC of an input", "输入的 LTC"),
    ("tc.mtc", "MIDI time code", "MIDI 时间码"),
    ("tc.device", "Device", "设备"),
    ("tc.system", "System input", "系统输入"),
    ("tc.channel", "Channel", "声道"),
    ("tc.offset", "Offset (frames)", "偏移（帧）"),
    ("tc.freewheel", "Freewheel (frames)", "自由运行（帧）"),
    ("tc.locking", "Waiting for code", "等待时间码"),
    ("tc.locked", "Held at {tc}", "已锁定于 {tc}"),
    ("tc.free", "Running free at {tc}", "自由运行于 {tc}"),
    ("tc.lost", "No code", "无时间码"),
    ("tc.sending", "Sending to {device}", "正在发送到 {device}"),
    ("tc.no_midi", "No MIDI device: switch on control surfaces (Connections)", "没有 MIDI 设备：请在“连接”中开启控制设备"),
];
/// What a chase has that says nothing else, as the command has it.
const OFFSET: i64 = 0;
const FREEWHEEL: i64 = 15;
/// What the popover holds between frames.
#[derive(Clone, Default)]
pub struct Timecode {
    mode: usize,
    /// 0 LTC, 1 MIDI time code.
    source: usize,
    device: String,
    channel: usize,
    /// Frames of the timeline; None: as it comes (0, and 15).
    offset: Option<i64>,
    freewheel: Option<i64>,
    /// Input devices (identifier, name), asked off the interface.
    inputs: Arc<Mutex<Option<Vec<(String, String)>>>>,
    asked: bool,
    /// What ran when it was last looked at.
    runs: String,
}
/// What runs: the answer of `device op=timecode`.
fn state(s: &Session) -> Value {
    let c = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
    s.app.call(&c, "device", json!({"op": "timecode"})).map(|o| o.json).unwrap_or_default()
}
/// Something is chased or sent (an atomic, every frame).
pub fn running(s: &Session) -> bool {
    s.app.engine.chase.busy()
}
/// The word of the light, and how it is coloured: 0 fine, 1 warn, 2 wrong.
pub fn light(s: &Session) -> (String, u8) {
    let o = state(s);
    let c = &o["chase"];
    if c.is_object() {
        let tc = c["timecode"].as_str().unwrap_or("");
        return match c["state"].as_str().unwrap_or("") {
            _ if c["problem"].as_str().is_some_and(|p| !p.is_empty()) => (tr("tc.lost").text.into(), 2),
            "locked" => (tc.to_string(), 0),
            "freewheel" => (tc.to_string(), 1),
            "locking" => (tr("tc.locking").text.into(), 1),
            _ => (tr("tc.lost").text.into(), 2),
        };
    }
    match o["generate"]["problem"].as_str() {
        Some(p) if !p.is_empty() => ("MTC".into(), 2),
        Some(_) => ("MTC".into(), 0),
        None => (String::new(), 0),
    }
}
fn midi(s: &Session, sends: bool) -> Vec<String> {
    s.app.control.midi_port().and_then(|w| w.upgrade()).map(|m| m.devices().into_iter().filter(|d| if sends { d.sends } else { d.receives }).map(|d| d.name).collect()).unwrap_or_default()
}
/// The popover: every field is the command.
pub fn popover(s: &mut Session, ui: &mut Ui) {
    let t = ui.theme;
    crate::bars::title(ui, tr("tc.title").text);
    let now = state(s);
    let mut v = s.win.timecode.clone();
    // what runs is what is shown, when it changes (whoever changed it); a choice that was refused stays chosen, with what was said
    let chase = &now["chase"];
    let runs = format!("{}/{}/{}", chase["source"], chase["device"], now["generate"]["device"]);
    if runs != v.runs {
        v.runs = runs;
        if chase.is_object() {
            v.mode = 1;
            v.source = (chase["source"] == "mtc") as usize;
            v.device = chase["device"].as_str().unwrap_or("").into();
        } else if now["generate"].is_object() {
            (v.mode, v.device) = (2, now["generate"]["device"].as_str().unwrap_or("").into());
        }
    }
    let mut apply = false;
    let modes = [Choice::new("off", tr("tc.off").text), Choice::new("chase", tr("tc.chase").text), Choice::new("generate", tr("tc.generate").text)];
    let r = row(ui, tr("tc.mode").text);
    apply |= Dropdown::new(Caption::keyed("mode", tr("tc.mode").text), &modes).at(r).show(ui, &mut v.mode).changed;
    if v.mode == 1 {
        let sources = [Choice::new("ltc", tr("tc.ltc").text), Choice::new("mtc", tr("tc.mtc").text)];
        let r = row(ui, tr("tc.source").text);
        apply |= Dropdown::new(Caption::keyed("source", tr("tc.source").text), &sources).at(r).show(ui, &mut v.source).changed;
    }
    let ltc = v.mode == 1 && v.source == 0;
    if v.mode > 0 {
        // devices: inputs of sound for LTC, MIDI devices for MIDI time code
        let names: Vec<(String, String)> = if ltc {
            if !v.asked {
                v.asked = true;
                let (into, quiet) = (v.inputs.clone(), s.app.engine.sound.is_silent());
                pn_base::sys::spawn("inputs", pn_base::sys::Qos::Utility, move || {
                    let all = if quiet { vec![] } else { pn_audio::device::input::inputs().into_iter().map(|i| (i.uid, i.name)).collect() };
                    *into.lock() = Some(all)
                });
            }
            std::iter::once((String::new(), tr("tc.system").text.to_string())).chain(v.inputs.lock().clone().unwrap_or_default()).collect()
        } else {
            midi(s, v.mode == 1).into_iter().map(|n| (n.clone(), n)).collect()
        };
        if names.is_empty() {
            let r = ui.alloc_fill(34.0);
            ui.draw.text_wrapped(r, tr("tc.no_midi").text, T11, t.text_3, Align::Left, 2);
        } else {
            let items: Vec<Choice> = names.iter().map(|(k, n)| Choice::new(k, n)).collect();
            // (one that is not there any more is the first one, for whatever is chosen next)
            let mut i = names.iter().position(|n| n.0 == v.device).unwrap_or(0);
            let r = row(ui, tr("tc.device").text);
            apply |= Dropdown::new(Caption::keyed("device", tr("tc.device").text), &items).at(r).show(ui, &mut i).changed;
            v.device = names[i].0.clone();
        }
    }
    if ltc {
        let words: Vec<String> = (1..=8).map(|n| n.to_string()).collect();
        let items: Vec<Choice> = words.iter().map(|w| Choice::new(w, w)).collect();
        let r = row(ui, tr("tc.channel").text);
        apply |= Dropdown::new(Caption::keyed("channel", tr("tc.channel").text), &items).at(r).show(ui, &mut v.channel).changed;
    }
    if v.mode == 1 {
        for (key, label, soft) in [("offset", "tc.offset", (-250.0, 250.0)), ("freewheel", "tc.freewheel", (0.0, 250.0))] {
            let r = row(ui, tr(label).text);
            let (now, usual) = if key == "offset" { (&mut v.offset, OFFSET) } else { (&mut v.freewheel, FREEWHEEL) };
            let frames = Number::of(key, tr(label).text, "device", key).soft(soft.0, soft.1).usual(usual as f64);
            if let Some(x) = frames.show(ui, r, Some(now.unwrap_or(usual) as f64)) {
                *now = x.v.map(|x| x as i64);
                apply |= x.done
            }
        }
    }
    // what holds
    let (word, how) = light(s);
    let status = match (now["chase"].is_object(), now["generate"].is_object()) {
        (true, _) => match now["chase"]["state"].as_str().unwrap_or("") {
            "locked" => trf("tc.locked", &[("tc", &word)]),
            "freewheel" => trf("tc.free", &[("tc", &word)]),
            _ => word.clone(),
        },
        (false, true) => trf("tc.sending", &[("device", now["generate"]["device"].as_str().unwrap_or(""))]),
        _ => String::new(),
    };
    let problem = now["chase"]["problem"].as_str().or(now["generate"]["problem"].as_str()).filter(|p| !p.is_empty()).map(|p| crate::said::told(p));
    if !status.is_empty() || problem.is_some() {
        let r = ui.alloc_fill(20.0);
        let c = [t.text_1, t.warn, t.err][how.min(2) as usize];
        let text = problem.map_or(status.clone(), |p| format!("{status} · {p}"));
        ui.draw.text_elided(r, &text, T11.weight(600), c, Align::Left, Elide::End);
        ui.node(Id::NONE, "tc-state", r, Role::Text, &text, |_| {});
    }
    ui.space(4.0);
    s.win.timecode = v.clone();
    if apply {
        let mut a = json!({"op": "timecode", "mode": modes[v.mode.min(2)].key});
        if v.mode == 1 {
            a["source"] = json!(if v.source == 0 { "ltc" } else { "mtc" });
            if v.source == 0 {
                a["channel"] = json!(v.channel + 1)
            }
            a["offset"] = json!(v.offset.unwrap_or(OFFSET));
            a["freewheel"] = json!(v.freewheel.unwrap_or(FREEWHEEL));
        }
        if v.mode > 0 && !v.device.is_empty() {
            a["device"] = json!(v.device)
        }
        if v.mode == 0 && !running(s) {
            return;
        }
        // one way at a time here: what ran before ends
        if v.mode > 0 && running(s) {
            s.run(ui, "device", json!({"op": "timecode", "mode": "off"}));
        }
        s.run(ui, "device", a);
    }
}
