//! Outputs of video cards in the window: the section of the settings (plug-ins and whether they may run, devices, their formats, what is on) and the lines of the menu of
//! displays. Everything goes through the command `device op=video_out`; only the person's hand allows a plug-in.
use crate::allowed;
use crate::outside::{ask, line};
use crate::session::Session;
use pn_engine::video_out::Status;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};

pub const STRINGS: &[Entry] = &[
    ("video_out.title", "Video outputs", "视频输出"),
    ("video_out.none", "A video card (SDI, HDMI) needs a plug-in for it in the folder Video Outputs", "视频卡（SDI、HDMI）需要在“Video Outputs”文件夹中放入对应的插件"),
    ("video_out.format", "Format of {name}", "{name} 的格式"),
    ("video_out.auto", "Automatic", "自动"),
    ("video_out.start", "Show the picture on {name}", "在 {name} 上显示画面"),
    ("video_out.end", "End", "结束"),
    ("video_out.on", "{name} · {format} · {signal}", "{name} · {format} · {signal}"),
    ("video_out.full", "Full range", "全范围"),
    ("video_out.late", "{n} frames were late", "{n} 帧延迟"),
    ("video_out.untold", "This output cannot tell the display that the picture is HDR: set the display to {signal}", "此输出无法告知显示器画面为 HDR：请将显示器设为 {signal}"),
    ("video_out.menu", "Picture on {name}", "画面显示到 {name}"),
];
const OF: allowed::Of = allowed::Of { tool: "device", op: "video_out", kind: &pn_media::allowed::OUTPUTS, none: "video_out.none", look: "video_out.look" };
/// What the section knows: the last answer of the command.
#[derive(Default)]
pub struct Cards {
    pub said: Value,
    asked: bool,
}
fn signal(s: &Status) -> &'static str {
    match &*s.signal {
        "pq" => "HDR PQ",
        "hlg" => "HDR HLG",
        _ => "SDR",
    }
}
fn look(s: &mut Session, ui: &Ui) {
    s.win.cards.asked = true;
    ask(s, ui, "device", json!({"op": "video_out"}))
}
fn start(s: &Session, ui: &Ui, id: &str) {
    let format = ui.persist.get(&format!("video_out.format/{id}")).unwrap_or("auto").to_string();
    let levels = if ui.persist.bool("video_out.full") == Some(true) { "full" } else { "video" };
    ask(s, ui, "device", json!({"op": "video_out", "action": "start", "id": id, "format": format, "levels": levels}))
}
pub fn section(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    if !Section::new(tr("video_out.title")).addr("app/video_out").persist("app/video_out").closed(true).show(ui).open {
        s.win.cards.asked = false;
        return;
    }
    if !s.win.cards.asked {
        look(s, ui)
    }
    let o = s.win.cards.said.clone();
    if allowed::rows(ui, s, &OF, &o) {
        look(s, ui)
    }
    match s.app.engine.video_out.status() {
        Some(st) => on(ui, s, &st),
        None => off(ui, s, &o),
    }
    ui.space(6.0)
}
fn off(ui: &mut Ui, s: &mut Session, o: &Value) {
    let devices = o["devices"].as_array().cloned().unwrap_or_default();
    for d in &devices {
        let (id, name) = (d["id"].as_str().unwrap_or(""), d["name"].as_str().unwrap_or(""));
        let auto = tr("video_out.auto").text;
        let formats: Vec<&str> = d["formats"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let mut items = vec![Choice::new("auto", auto)];
        formats.iter().enumerate().filter(|(i, f)| !formats[..*i].contains(f)).for_each(|(_, f)| items.push(Choice::new(f, f)));
        let key = format!("video_out.format/{id}");
        let mut i = ui.persist.get(&key).and_then(|k| items.iter().position(|c| c.key == k)).unwrap_or(0);
        let cap = trf("video_out.format", &[("name", name)]);
        let r = ui.alloc_fill(28.0);
        let mut b = rect(r.x + 10.0, r.y, r.w - 16.0, r.h);
        let x = b.cut_r(124.0);
        if Dropdown::new(Caption::keyed(&format!("video_out.format.{id}"), &cap), &items).bare().at(x).show(ui, &mut i).changed {
            ui.persist.set(&key, items[i].key.to_string())
        }
        let go = trf("video_out.start", &[("name", name)]);
        if Button::new(Caption::keyed(&format!("video_out.start.{id}"), &go)).at(b.inset2(0.0, 2.0)).show(ui).clicked {
            start(s, ui, id)
        }
    }
    if !devices.is_empty() {
        ui.row(24.0, |ui| {
            ui.space(10.0);
            let mut v = ui.persist.bool("video_out.full") == Some(true);
            if Checkbox::new(tr("video_out.full")).show(ui, &mut v).clicked {
                ui.persist.set_bool("video_out.full", v)
            }
        });
    }
}
fn on(ui: &mut Ui, s: &mut Session, st: &Status) {
    let t = ui.theme;
    if st.error.is_empty() {
        line(ui, "video_out.on", &trf("video_out.on", &[("name", &st.name), ("format", &st.format), ("signal", signal(st))]), t.accent)
    } else {
        line(ui, "video_out.error", &format!("{} · {}", st.name, crate::said::told(&st.error)), t.err)
    }
    if st.signal_not_told {
        line(ui, "video_out.untold", &trf("video_out.untold", &[("signal", signal(st))]), t.warn)
    }
    if st.late > 0 {
        line(ui, "video_out.late", &trf("video_out.late", &[("n", &st.late.to_string())]), t.text_3)
    }
    ui.row(28.0, |ui| {
        ui.space(10.0);
        if Button::new(Caption::keyed("video_out.end", tr("video_out.end").text)).show(ui).clicked {
            ask(s, ui, "device", json!({"op": "video_out", "action": "stop"}))
        }
    });
    ui.repaint_after(1.0)
}
/// The lines of the menu of displays: the outputs that are known, and the one that is on.
pub fn menu_items(s: &Session) -> Vec<(String, String, bool)> {
    let on = s.app.engine.video_out.status();
    let mut v: Vec<(String, String, bool)> = s.win.cards.said["devices"].as_array().into_iter().flatten().filter_map(|d| Some((d["id"].as_str()?.to_string(), d["name"].as_str()?.to_string(), false))).collect();
    if let Some(st) = on {
        match v.iter_mut().find(|x| x.0 == st.device) {
            Some(x) => x.2 = true,
            None => v.push((st.device, st.name, true)),
        }
    }
    v
}
pub fn menu_chosen(s: &Session, ui: &Ui, id: &str, on: bool) {
    if on { ask(s, ui, "device", json!({"op": "video_out", "action": "stop"})) } else { start(s, ui, id) }
}
