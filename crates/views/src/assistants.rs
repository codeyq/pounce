//! Connecting assistants of this Mac from the agent's panel: which are there, what will be written before it is written, whether it answers. Everything that
//! happens to a file is `assistants`, the command of the person; an agent that operates the interface does not press these buttons.
use crate::session::Session;
use parking_lot::Mutex;
use pn_base::sys;
use pn_commands::Ctx;
use pn_commands::assistants::{self, State};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("assist.connect", "Connect…", "连接…"),
    ("assist.disconnect", "Disconnect", "断开"),
    ("assist.test", "Test", "试连接"),
    ("assist.write", "Write", "写入"),
    ("assist.take_out", "Take out", "取出"),
    ("assist.cancel", "Cancel", "取消"),
    ("assist.connected", "Connected", "已连接"),
    ("assist.not_connected", "Not connected", "未连接"),
    ("assist.other", "Names another Pounce", "指向另一个 Pounce"),
    ("assist.unreadable", "Settings not understood", "无法读懂其设置"),
    ("assist.will", "Writes into {file}:", "将写入 {file}："),
    ("assist.out", "Takes the entry of Pounce out of {file}", "从 {file} 中取出 Pounce 一项"),
    ("assist.done", "{name} knows Pounce; restart it", "{name} 已可使用 Pounce，请重新启动它"),
    ("assist.gone", "{name} does not know Pounce any more", "{name} 已不再使用 Pounce"),
    ("assist.trying", "Trying", "正在试连接"),
    ("assist.answers", "Answers: Pounce {version}, {n} commands", "已应答：Pounce {version}，{n} 个命令"),
    ("assist.none", "No assistant found on this Mac", "本机没有找到助手"),
    ("assist.person", "the person at this Mac connects assistants, not an agent's gestures", "助手由本机用户连接，不由智能体的操作连接"),
];
#[derive(Clone, Debug, Default)]
struct Found {
    id: String,
    name: String,
    state: String,
    file: String,
    why: String,
    writes: String,
}
#[derive(Default)]
struct Shared {
    list: Option<Arc<Vec<Found>>>,
    busy: bool,
    /// The one that is tried, and what came of it.
    tried: Option<(String, Option<std::result::Result<String, String>>)>,
}
#[derive(Default)]
pub struct View {
    shared: Arc<Mutex<Shared>>,
    read: Option<f64>,
    /// Asked before something is written: which, and whether it goes in or out.
    ask: Option<(String, bool)>,
}
/// Seconds between two looks at the settings while the list is open.
const REST: f64 = 3.0;
fn read() -> Vec<Found> {
    let one = |a: &assistants::Assistant| {
        let (state, why) = match a.state() {
            State::Absent => ("not_connected", String::new()),
            State::Connected => ("connected", String::new()),
            State::Other(c) => ("other", c),
            State::Unreadable(w) => ("unreadable", w),
        };
        Found { id: a.id.into(), name: a.name.into(), state: state.into(), file: a.path().to_string_lossy().into_owned(), why, writes: a.text() }
    };
    assistants::ALL.iter().filter(|a| a.installed()).map(one).collect()
}
/// What agents may do here without being asked, as the setting has it; pressed, the setting.
fn rights(s: &mut Session, ui: &mut Ui) {
    let Some(d) = crate::prefs::find("agent_rights") else { return };
    let (t, now) = (ui.theme, d.show(&s.prefs));
    ui.row(22.0, |ui| {
        ui.alloc(14.0, 22.0);
        ui.right(|ui| {
            if Button::new(Caption::keyed("rights", &now)).key("rights").ghost().show(ui).clicked {
                crate::bars::show_setting(s, ui, "agent_rights");
            }
            let r = ui.alloc_fill(22.0);
            ui.draw.text_elided(r, d.name(), T11, t.text_2, Align::Left, Elide::End);
            ui.node(Id::NONE, "permissions", r, Role::Text, d.name(), |n| {
                n.value(now.clone());
            });
        });
    });
}
impl View {
    fn look(&mut self, ui: &mut Ui) -> Option<Arc<Vec<Found>>> {
        let now = ui.time();
        let mut x = self.shared.lock();
        if !x.busy && self.read.is_none_or(|t| now - t > REST) {
            (x.busy, self.read) = (true, Some(now));
            let (shared, wake) = (self.shared.clone(), ui.waker());
            sys::spawn("pounce.assistants", sys::Qos::Utility, move || {
                let v = read();
                let mut x = shared.lock();
                (x.list, x.busy) = (Some(Arc::new(v)), false);
                drop(x);
                wake.wake()
            });
        }
        ui.repaint_after(REST as f32 + 0.1);
        x.list.clone()
    }
    fn try_it(&self, s: &Session, ui: &Ui, id: &str) {
        self.shared.lock().tried = Some((id.into(), None));
        let (app, shared, wake, id, here) = (s.app.clone(), self.shared.clone(), ui.waker(), id.to_string(), s.app.here());
        sys::spawn("pounce.assistants", sys::Qos::UserInitiated, move || {
            let r = app.for_project(&here, || app.call(&Ctx { actor: "person", ..Ctx::none() }, "assistants", json!({"op": "test", "id": id})));
            let said = match r {
                Ok(o) => Ok(trf("assist.answers", &[("version", o.json["version"].as_str().unwrap_or("")), ("n", &o.json["tools"].as_u64().unwrap_or(0).to_string())])),
                Err(e) => Err(crate::said::error(&format!("{e:#}")).unwrap_or_else(|| format!("{e:#}"))),
            };
            shared.lock().tried = Some((id, Some(said)));
            wake.wake()
        });
    }
    /// The assistants that are here, one under the other.
    pub fn ui(&mut self, s: &mut Session, ui: &mut Ui) {
        let Some(list) = self.look(ui) else { return };
        if list.is_empty() {
            return crate::bars::note(ui, tr("assist.none").text);
        }
        ui.push_scope("assistants");
        for f in list.iter() {
            ui.push_scope(f.id.as_str());
            self.row(s, ui, f);
            ui.pop_scope();
        }
        rights(s, ui);
        ui.pop_scope();
        ui.space(4.0);
    }
    fn row(&mut self, s: &mut Session, ui: &mut Ui, f: &Found) {
        let t = ui.theme;
        let on = f.state == "connected";
        let tried = self.shared.lock().tried.clone().filter(|x| x.0 == f.id);
        let word = match f.state.as_str() {
            "connected" => "assist.connected",
            "other" => "assist.other",
            "unreadable" => "assist.unreadable",
            _ => "assist.not_connected",
        };
        let (said, ink) = match &tried {
            Some((_, None)) => (tr("assist.trying").text.to_string(), t.text_2),
            Some((_, Some(Ok(x)))) => (x.clone(), t.text_2),
            Some((_, Some(Err(x)))) => (x.clone(), t.err),
            None => (tr(word).text.to_string(), t.text_3),
        };
        let mut pressed = None;
        ui.row(22.0, |ui| {
            let r = ui.alloc(14.0, 22.0);
            let dot = if on { t.ok } else if f.state == "not_connected" { t.text_4 } else { t.warn };
            ui.status_dot(vec2(r.x + 4.0, r.cy()), dot);
            let r = ui.alloc(96.0, 22.0);
            ui.draw.text_elided(r, &f.name, T11.weight(600), t.text_1, Align::Left, Elide::End);
            ui.right(|ui| {
                if f.state != "unreadable" && Button::new(tr(if on { "assist.disconnect" } else { "assist.connect" })).key("switch").show(ui).clicked {
                    pressed = Some("switch")
                }
                if on && Button::new(tr("assist.test")).key("test").show(ui).clicked {
                    pressed = Some("test")
                }
                let r = ui.alloc_fill(22.0);
                ui.draw.text_elided(r, &said, T11, ink, Align::Left, Elide::End);
                let id = ui.make_id("state");
                let o = ui.interact(r, id, Sense::HOVER);
                let more = if f.why.is_empty() { f.file.clone() } else { format!("{}\n{}", f.why, f.file) };
                ui.tooltip(&o, &more, None, None);
                ui.node(id, "state", r, Role::Text, &f.name, |n| {
                    n.value(said.clone());
                });
            });
        });
        match pressed {
            Some(_) if s.driven => ui.held_back(tr("assist.person").text),
            Some("test") => self.try_it(s, ui, &f.id),
            Some(_) => {
                self.ask = Some((f.id.clone(), !on));
                ui.relayout();
            }
            None => {}
        }
        if self.ask.as_ref().is_some_and(|a| a.0 == f.id) {
            self.asked(s, ui, f);
        }
    }
    /// What will be written, and the two buttons.
    fn asked(&mut self, s: &mut Session, ui: &mut Ui, f: &Found) {
        let t = ui.theme;
        let with = self.ask.as_ref().is_some_and(|a| a.1);
        let words = trf(if with { "assist.will" } else { "assist.out" }, &[("file", &f.file)]);
        let r = ui.alloc_fill(16.0);
        ui.draw.text_elided(r, &words, T11, t.text_2, Align::Left, Elide::Middle);
        ui.node(Id::NONE, "where", r, Role::Text, &words, |_| {});
        if with {
            let r = ui.alloc_fill(f.writes.lines().count() as f32 * 16.0 + 12.0);
            ui.draw.rrect(r, R3, t.bg_well);
            ui.clip(r, |ui| {
                for (i, l) in f.writes.lines().enumerate() {
                    ui.draw.text_elided(pn_base::rect(r.x + 8.0, r.y + 6.0 + i as f32 * 16.0, r.w - 16.0, 16.0), l, MONO, t.text_1, Align::Left, Elide::Middle);
                }
            });
            ui.node(Id::NONE, "writes", r, Role::Text, &words, |n| {
                n.value(f.writes.clone());
            });
        }
        let mut go = None;
        ui.row(22.0, |ui| {
            if Button::new(tr(if with { "assist.write" } else { "assist.take_out" })).key("agree").show(ui).clicked {
                go = Some(true)
            }
            if Button::new(tr("assist.cancel")).key("cancel").ghost().show(ui).clicked {
                go = Some(false)
            }
        });
        match go {
            Some(true) if s.driven => return ui.held_back(tr("assist.person").text),
            Some(true) => {
                let op = if with { "connect" } else { "disconnect" };
                if s.run(ui, "assistants", json!({"op": op, "id": f.id, "agreed": true})).is_some() {
                    s.toast(ui, Toast::new(ToastKind::Ok, trf(if with { "assist.done" } else { "assist.gone" }, &[("name", &f.name)])));
                }
                self.shared.lock().tried = None;
                // looked at again at once
                self.read = None;
            }
            Some(false) => {}
            None => return,
        }
        self.ask = None;
        ui.relayout();
    }
}
