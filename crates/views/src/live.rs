//! The viewer for people elsewhere (Settings › Connections): a page for browsers of the network and SRT for programs. Only the person begins one, here; while it goes
//! on, what is needed to look is shown here, and so is who looks. One press ends it, here or in the list of what is open in the bottom bar.
use crate::outside::{ask, line};
use crate::session::Session;
use pn_commands::doors::Door;
use pn_engine::live::{Kind, Status};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("live.title", "Remote monitoring and SRT", "远程监看与 SRT"),
    ("live.off", "Switch on remote monitoring and SRT to show the viewer to others", "开启远程监看与 SRT 后即可让他人观看检视器"),
    ("live.page", "Show in a browser", "在浏览器中显示"),
    ("live.srt", "Send as SRT", "以 SRT 发送"),
    ("live.network", "Devices of the local network may look", "允许本地网络中的设备观看"),
    ("live.small", "720 lines (less of the network)", "720 行（占用更少网络）"),
    ("live.address", "Address", "地址"),
    ("live.code", "Code", "代码"),
    ("live.print", "Certificate", "证书"),
    ("live.shut", "Too many wrong codes: nobody comes in until there is a new one", "错误代码太多：生成新代码之前无人能进入"),
    ("live.new", "New code", "新代码"),
    ("live.end", "End", "结束"),
    ("live.watch", "{n} watching: {who}", "{n} 人在观看：{who}"),
    ("live.nobody", "Nobody watches", "无人观看"),
    ("live.waits", "Waits while a render has the encoder", "渲染占用编码器时暂停"),
    ("live.left", "{n} pictures left out", "{n} 个画面未发送"),
];
fn of(all: &[Status], k: Kind) -> Option<&Status> {
    all.iter().find(|s| s.kind == k)
}
pub fn section(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    if !Section::new(tr("live.title")).addr("app/live").persist("app/live").closed(true).show(ui).open {
        return;
    }
    if !s.app.doors.open(Door::Streams) {
        line(ui, "live.off", tr("live.off").text, t.text_3);
        return ui.space(6.0);
    }
    let all = s.app.engine.live.status();
    let (near, small) = (ui.persist.bool("live.near") != Some(false), ui.persist.bool("live.small") == Some(true));
    for (kind, op, go) in [(Kind::Monitor, "remote_monitor", "live.page"), (Kind::Srt, "stream_out", "live.srt")] {
        let Some(st) = of(&all, kind) else {
            ui.row(28.0, |ui| {
                ui.space(10.0);
                if Button::new(tr(go)).show(ui).clicked && !s.driven {
                    ask(s, ui, "device", json!({"op": op, "action": "start", "network": near, "height": if small { 720 } else { 1080 }}))
                }
            });
            continue;
        };
        // (the code and the passphrase are the person's to give: no agent reads them in the window)
        for u in &st.urls {
            crate::bars::secret_pair(ui, tr("live.address").text, u, u.split("passphrase=").nth(1).unwrap_or(""))
        }
        if kind == Kind::Monitor {
            crate::bars::secret_pair(ui, tr("live.code").text, &st.code, &st.code);
            crate::bars::pair(ui, tr("live.print").text, str::get(&st.fingerprint, ..23).unwrap_or(""));
            if st.shut {
                line(ui, "live.shut", tr("live.shut").text, t.warn)
            }
        }
        let who = if st.watching.is_empty() { tr("live.nobody").text.to_string() } else { trf("live.watch", &[("n", &st.watching.len().to_string()), ("who", &st.watching.join(", "))]) };
        line(ui, &format!("live.who.{op}"), &who, if st.watching.is_empty() { t.text_3 } else { t.accent });
        if st.waits {
            line(ui, "live.waits", tr("live.waits").text, t.warn)
        }
        if st.left_out > 0 {
            line(ui, "live.left", &trf("live.left", &[("n", &st.left_out.to_string())]), t.text_3)
        }
        if !st.error.is_empty() {
            line(ui, "live.error", &crate::said::error(&st.error).unwrap_or_else(|| st.error.clone()), t.err)
        }
        ui.row(28.0, |ui| {
            ui.space(10.0);
            if Button::new(Caption::keyed(&format!("live.end.{op}"), tr("live.end").text)).show(ui).clicked && !s.driven {
                ask(s, ui, "device", json!({"op": op, "action": "stop"}))
            }
            // (who came with the code or the passphrase before is out)
            if Button::new(Caption::keyed(&format!("live.new.{op}"), tr("live.new").text)).ghost().show(ui).clicked && !s.driven {
                ask(s, ui, "device", json!({"op": op, "action": "new_code"}))
            }
        });
        ui.space(4.0)
    }
    if all.len() < 2 {
        for (key, val, on) in [("live.network", "live.near", near), ("live.small", "live.small", small)] {
            ui.row(24.0, |ui| {
                ui.space(10.0);
                let mut v = on;
                if Checkbox::new(tr(key)).show(ui, &mut v).clicked {
                    ui.persist.set_bool(val, v)
                }
            });
        }
    }
    // who comes and goes is seen
    ui.repaint_after(1.0);
    ui.space(6.0)
}
