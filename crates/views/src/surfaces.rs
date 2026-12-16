//! Control surfaces in the window (hw-midi, hw-hid, hw-osc), and what is open to devices, ports and scripts at all: a light in the bottom bar while something is,
//! with what goes through it and how it is switched off. What a control does is done by this window as its own controls do it: a drag is a drag.
use crate::keyboard::key_text;
use crate::session::Session;
use crate::win::Ask;
use pn_base::{Context, Result, bail, ensure, logw, rect, sys};
use pn_commands::activity::Activity;
use pn_commands::control::{Event, Hand, Move, Phase, Raw, keys, map::Chosen, steps};
use pn_commands::doors::{self, Door};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::collections::HashSet;

pub const STRINGS: &[Entry] = &[
    ("surface.title", "Control surfaces", "控制设备"),
    ("surface.off", "Switch on control surfaces or OSC to use devices", "开启控制设备或 OSC 后即可使用"),
    ("surface.none", "Click a parameter, then learn a control", "点按一个参数，然后学习控制"),
    ("surface.no_param", "Click a parameter first", "请先点按一个参数"),
    ("surface.learning", "Press a key or move a control", "请按一个键，或转动或按下一个控制"),
    ("surface.learning_key", "Press a key", "请按一个键"),
    ("surface.learning_osc", "Press a key or move a control that sends OSC", "请按一个键，或转动或按下一个发送 OSC 的控制"),
    ("surface.osc_instead", "From OSC instead", "改用 OSC"),
    ("surface.stop", "Stop learning", "停止学习"),
    ("surface.learn_ended", "Stopped learning: nothing was learnt", "已停止学习，没有学习任何控制"),
    ("surface.f11", "macOS uses F11 for Show Desktop unless that is turned off in System Settings › Keyboard › Keyboard Shortcuts › Mission Control", "macOS 把 F11 用于“显示桌面”，除非在系统设置 › 键盘 › 键盘快捷键 › 调度中心中关闭了它"),
    ("surface.bright", "macOS uses {key} for the brightness of the display unless that is turned off in System Settings › Keyboard › Keyboard Shortcuts › Display", "macOS 把 {key} 用于调节显示器亮度，除非在系统设置 › 键盘 › 键盘快捷键 › 显示器中关闭了它"),
    ("surface.remove", "Remove {name}", "移除 {name}"),
    ("surface.speaks", "{name} speaks", "{name} 的协议"),
    ("surface.by_agent", "made by {who}", "由 {who} 创建"),
    ("surface.imported", "imported", "导入"),
    ("surface.ask", "Use {name} as a control?", "将 {name} 用作控制设备？"),
    ("surface.ask_what", "Pounce opens it and reads its buttons and wheels while control surfaces are on", "开启控制设备期间，Pounce 会打开它并读取其按键与转轮"),
    ("surface.open", "Use", "使用"),
    ("surface.not", "Do not use", "不使用"),
    ("surface.close", "Stop using {name}", "停止使用 {name}"),
    ("surface.key", "Key {key}", "按键 {key}"),
    ("surface.instead", "instead of {name}", "代替“{name}”"),
    ("surface.shortcut_stays", "{name} keeps the key", "此键仍属于“{name}”"),
    ("open.title", "Open to the outside", "对外开放"),
    ("open.none", "Nothing is open", "没有开放任何连接"),
    ("open.off", "Switch off {name}", "关闭 {name}"),
    ("open.settings", "Connections", "连接"),
    ("open.rec", "Recording", "正在录制"),
    // what goes through Screen and camera recording (hooks::CAPTURE_WORDS)
    ("open.recording", "recording", "录制中"),
    ("open.live_grade", "live grade", "实时调色"),
    ("open.camera", "camera", "联机相机"),
    ("open.deck", "deck", "录机"),
];
/// What the window keeps of it.
#[derive(Default)]
pub struct Surfaces {
    /// Targets that are written as automation in this gesture.
    riding: HashSet<String>,
    /// Others are dragged.
    dragging: bool,
    applied: Option<(Vec<Door>, u32, String)>,
    listening: bool,
    rows: Vec<Value>,
    seen: Option<std::time::Instant>,
    /// The keymap that the commands were told of, and the keys of profiles that the toolkit was told of: (what is kept, page).
    keymap: Option<u64>,
    keys: Option<(u64, &'static str)>,
    /// A control was learnt at the last pass.
    learning: bool,
}
impl Surfaces {
    /// A gesture of a device goes on.
    pub fn carries(&self) -> bool {
        self.dragging || !self.riding.is_empty()
    }
}
/// Whose passes of the window are those of commands on controls (`Ui::done_for`).
pub const BY: u32 = pn_ui::core::doer::CONTROL;
/// The hand of the window.
struct Window<'a> {
    s: &'a mut Session,
    ui: &'a mut Ui,
}
fn one(m: &Move) -> Value {
    json!({"target": m.target, "values": m.values, "at": "playhead"})
}
impl Hand for Window<'_> {
    fn chosen(&self, _: &pn_commands::App) -> Chosen {
        let clip = self.s.target_clip().or_else(|| self.s.clip_under_playhead()).map(|c| c.id);
        Chosen { clip, node: self.s.target_node(), bank: 0 }
    }
    fn page(&self) -> String {
        self.s.page.id().into()
    }
    fn moved(&mut self, _: &pn_commands::App, phase: Phase, label: &str, all: &[Move], fresh: &[Move]) -> Result<()> {
        let (s, ui) = (&mut *self.s, &mut *self.ui);
        if phase == Phase::End {
            let ridden = std::mem::take(&mut s.win.surfaces.riding);
            for m in all.iter().filter(|m| ridden.contains(&m.target)) {
                s.set(ui, EditPhase::End, label, "param_set", one(m))
            }
            if std::mem::take(&mut s.win.surfaces.dragging) {
                let rest: Vec<Move> = all.iter().filter(|m| !ridden.contains(&m.target)).cloned().collect();
                s.set_now(ui, EditPhase::End, label, "batch", steps(&rest))
            }
            return Ok(());
        }
        // a fader of a strip that writes automation while it plays is a fader that is ridden
        for m in fresh {
            let ph = if s.win.surfaces.riding.contains(&m.target) { EditPhase::Change } else { EditPhase::Begin };
            if (ph == EditPhase::Change || s.f.playing) && s.ride(ui, ph, label, &one(m)) {
                s.win.surfaces.riding.insert(m.target.clone());
            }
        }
        let rest: Vec<Move> = all.iter().filter(|m| !s.win.surfaces.riding.contains(&m.target)).cloned().collect();
        if rest.is_empty() || s.dragging() && !s.win.surfaces.dragging {
            return Ok(());
        }
        let ph = if s.win.surfaces.dragging { EditPhase::Change } else { EditPhase::Begin };
        match s.drag(ph, label, "batch", steps(&rest)) {
            Ok(()) => {
                s.win.surfaces.dragging = true;
                Ok(())
            }
            Err(e) => {
                s.win.surfaces.dragging = s.dragging();
                bail!("{e}")
            }
        }
    }
    fn call(&mut self, _: &pn_commands::App, by: &str, tool: &str, args: Value) -> Result<()> {
        // (a macro of somebody else asks the person, who cannot answer while this waits)
        let slow = pn_commands::find(tool).is_some_and(|t| t.slow()) || tool == "macro";
        if by == "person" && !slow {
            return self.s.try_run(self.ui, tool, args).map(drop);
        }
        // whoever has to be asked, and what takes long, waits elsewhere
        let (app, here, by, tool, wake) = (self.s.app.clone(), self.s.app.here(), by.to_string(), tool.to_string(), self.ui.waker());
        let hand = Activity::hand();
        sys::spawn("pounce.surface", sys::Qos::UserInitiated, move || {
            let c = pn_commands::Ctx { actor: &by, ..pn_commands::Ctx::none() };
            if let Err(e) = Activity::by_hand(hand, || app.for_project(&here, || app.call(&c, &tool, args))) {
                logw!("surface", "{tool}: {e:#}")
            }
            wake.wake()
        });
        Ok(())
    }
    fn verb(&mut self, app: &pn_commands::App, by: &str, id: &str) -> Result<()> {
        if let Some(a) = id.strip_prefix("select:") {
            let o = crate::host::parse(self.s, a).with_context(|| format!("no {a}"))?;
            self.s.click(o, None);
            self.ui.relayout();
            return Ok(());
        }
        ensure!(self.ui.cmds.get(id).is_some(), "there is no command '{id}'");
        if by != "person" {
            // (as the call that operates the interface: the person is asked whether it may)
            return self.call(app, by, "command_run", json!({"id": id}));
        }
        // when it is carried out it is still the control's, and not the person's hand
        self.ui.doing(BY, |ui| ui.run(id));
        Ok(())
    }
    fn said(&mut self, text: &str) {
        let text = crate::said::told(text);
        self.s.toast(self.ui, Toast::new(ToastKind::Info, text))
    }
}
/// What is done now, by the mouse or a key, comes after what a device moves.
pub fn settle(s: &mut Session, ui: &mut Ui) {
    let app = s.app.clone();
    app.control.settle(&app, &mut Window { s, ui })
}
/// Once per pass: the ports follow the settings, what came is done, what changed is shown.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    let app = s.app.clone();
    if !std::mem::replace(&mut s.win.surfaces.listening, true) {
        let (a, b) = (ui.waker(), ui.waker());
        app.control.set_waker(move || a.wake());
        app.doors.listen(move || b.wake())
    }
    if s.real {
        let want = (s.prefs.doors(), s.prefs.osc_port, s.prefs.osc_hosts.clone());
        if s.win.surfaces.applied.as_ref() != Some(&want) && (!want.0.is_empty() || s.win.surfaces.applied.is_some()) {
            s.win.surfaces.applied = Some(want.clone());
            let app = app.clone();
            // opening devices takes a moment
            sys::spawn("pounce.surfaces", sys::Qos::UserInitiated, move || {
                if let Err(e) = app.follow_surfaces(want.1 as u16, &want.2) {
                    logw!("surface", "{e:#}")
                }
            });
        }
    }
    keys(s, ui);
    let learning = app.control.learning();
    ui.cmds.set_on("surface.learn", learning);
    // (a learning that ended, by Esc, by what was learnt, by Stop or by its time, takes away its notice: "Press a key" is not so any more, and its button
    // would begin another)
    if std::mem::replace(&mut s.win.surfaces.learning, learning) && !learning {
        ui.drop_toasts_of("surface.learn");
        // (a key that macOS keeps as it comes and that people free for a macro pad is told so: F11, Show Desktop; F14 and F15, the brightness of the
        // display. Apple, "Mac keyboard shortcuts", Fn-F11; KeyboardSettings.appex, DefaultShortcutsTable.xml)
        let learnt = app.control.learnt().and_then(|b| b.control.strip_prefix(keys::DEVICE).map(|k| k.trim_start_matches('/').to_uppercase()));
        let kept = match learnt.as_deref() {
            Some("F11") => Some(tr("surface.f11").text.to_string()),
            Some(k @ ("F14" | "F15")) => Some(trf("surface.bright", &[("key", k)])),
            _ => None,
        };
        if let Some(t) = kept {
            s.toast(ui, Toast::new(ToastKind::Info, t))
        }
    }
    // (a key is learnt as every control is, and keys need no switch: the Mac gives them to the window)
    let able = if app.control.learning() {
        Ok(())
    } else if !learnable(ui.subject()) {
        Err(tr("surface.no_param").text)
    } else {
        Ok(())
    };
    ui.cmds.enable("surface.learn", able);
    if app.control.idle() || s.driven {
        return;
    }
    // what the hand at this Mac does now is a step of its own; what a device says meanwhile waits
    // (a key of a profile is a control itself: held, it goes on with its gesture)
    let key = ui.input.peek_key().is_some_and(|k| ui.device_key(Shortcut { mods: k.mods, key: k.key }).is_none());
    if key || ui.pointer_busy() {
        settle(s, ui)
    }
    if ui.pointer_busy() {
        return ui.repaint_after(0.1);
    }
    app.control.frame(&app, &mut Window { s, ui });
    // (what was learnt ends the learning: the next key is the keymap's again)
    ui.set_learn_keys(app.control.learns_keys());
    asks(s, ui);
    if app.control.busy() {
        ui.repaint_after(0.1)
    }
}
/// Keys of the keyboard and of macro pads that type keys (hw-hid): those that profiles have on the page that is shown go to them, and not to the keymap
/// (`Ui::set_device_keys`); what they did comes as from a device, `hid:keys`. No device is opened: the Mac gives the window these keys as every other. The
/// commands are told the keymap, to say what a key is mapped over.
fn keys(s: &mut Session, ui: &mut Ui) {
    let app = s.app.clone();
    // Esc ended the learning (G-26): nothing is learnt, and it is said
    if ui.take_learn_end() && app.control.forget_learn() {
        s.toast(ui, Toast::new(ToastKind::Info, tr("surface.learn_ended").text))
    }
    // while the person learns a control, the next key that is pressed is one too
    ui.set_learn_keys(app.control.learns_keys());
    let rev = ui.cmds.revision();
    if s.win.surfaces.keymap != Some(rev) {
        s.win.surfaces.keymap = Some(rev);
        let mut k = keys::Keymap::new();
        for d in ui.cmds.iter() {
            for sc in ui.cmds.shortcuts(d.id) {
                k.entry(key_text(sc)).or_insert_with(|| keys::Has { id: d.id.into(), en: d.en.into(), zh: d.zh.into() });
            }
        }
        app.control.set_keymap(k);
    }
    let want = (app.control.changes(), s.page.id());
    if s.win.surfaces.keys != Some(want) {
        s.win.surfaces.keys = Some(want);
        let all = app.control.keys_on(want.1).into_iter().filter_map(|o| {
            let key = Shortcut::parse(&o.key)?;
            Some(DeviceKey { key, own: o.own, repeat: o.repeat, does: does(ui, &o.does), profile: o.profile })
        });
        let all = all.collect();
        ui.set_device_keys(all);
    }
    for (k, down) in ui.take_device_keys() {
        let m = sys::hid::Moved { device: "keys".into(), control: key_text(&k), value: down as i64, range: (0, 1), relative: false };
        app.control.feed(Event::now(keys::DEVICE, Raw::Hid(m)));
    }
}
/// What a control does, as the window names it: a command of the interface by its name.
pub fn does(ui: &Ui, what: &str) -> String {
    match ui.cmds.get(what) {
        Some(_) => ui.cmds.label(what),
        None => what.to_string(),
    }
}
/// A device that could be a control is there for the first time: the person is asked, by the name that it gives itself. It stays closed until then.
fn asks(s: &mut Session, ui: &mut Ui) {
    for d in s.app.control.take_asks() {
        let name = pn_base::plain::shown(d.trim_start_matches("hid:"));
        let (yes, no) = (d.clone(), d);
        let say = |op: &'static str, d: String| {
            move |s: &mut Session, ui: &mut Ui| {
                s.run(ui, "device", json!({"op": op, "device": d}));
                s.win.surfaces.seen = None
            }
        };
        s.win.ask.push_back(Ask {
            key: "device",
            secret: String::new(),
            title: trf("surface.ask", &[("name", &name)]),
            body: tr("surface.ask_what").text.into(),
            safe: tr("surface.not").text.into(),
            proceed: tr("surface.open").text.into(),
            then: Box::new(say("allow", yes)),
            otherwise: Some(Box::new(say("refuse", no))),
            cancel: None,
        });
        ui.relayout()
    }
}
fn learnable(a: &str) -> bool {
    let k = a.split(':').next().unwrap_or("");
    a.contains('.') && matches!(k, "clip" | "node" | "fx" | "title" | "generator" | "transition" | "window" | "track" | "bus" | "send" | "group" | "master" | "comp") || a.starts_with("master.")
}
/// The commands; false when it is none of them.
pub fn run(s: &mut Session, ui: &mut Ui, id: &str) -> bool {
    match id {
        "connections.show" => {
            ui.bring_section("app/surfaces");
            crate::bars::show_setting(s, ui, "control_surfaces")
        }
        // a desk is taught by a desk or a key, and by nothing that a program sends: OSC is asked for (where both are on, by the next press). A key needs
        // no switch: with none on, the next key is learnt
        "surface.learn" => {
            let (desk, osc_on) = (s.app.doors.open(Door::Surfaces), s.app.doors.open(Door::Osc));
            let both = desk && osc_on;
            let osc = match s.app.control.learns_osc() {
                Some(osc) if osc || !both => {
                    s.app.control.forget_learn();
                    return true;
                }
                Some(_) => true,
                None => !desk && osc_on,
            };
            let a = ui.subject().split('@').next().unwrap_or("").to_string();
            if s.run(ui, "device", json!({"op": if osc { "osc_map" } else { "midi_map" }, "learn": true, "param": a})).is_some() {
                let next = tr(if both && !osc { "surface.osc_instead" } else { "surface.stop" }).text;
                let text = tr(if osc { "surface.learning_osc" } else if desk { "surface.learning" } else { "surface.learning_key" }).text;
                s.toast(ui, Toast::new(ToastKind::Info, text).action(next, "surface.learn"))
            }
        }
        _ => return false,
    }
    true
}
fn rows(s: &mut Session) {
    let now = std::time::Instant::now();
    if s.win.surfaces.seen.is_none_or(|t| now - t > std::time::Duration::from_secs(1)) {
        s.win.surfaces.seen = Some(now);
        let c = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
        s.win.surfaces.rows = match s.app.call(&c, "device", json!({"op": "list"})) {
            Ok(o) => vec![o.json],
            Err(_) => vec![],
        }
    }
}
/// The section of the application's Inspector: devices, and what each control does.
pub fn section(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    if !Section::new(tr("surface.title")).addr("app/surfaces").persist("app/surfaces").closed(true).show(ui).open {
        s.win.surfaces.seen = None;
        return;
    }
    rows(s);
    let o = s.win.surfaces.rows.first().cloned().unwrap_or_default();
    ui.row(28.0, |ui| {
        ui.space(10.0);
        Button::cmd("surface.learn").show(ui);
    });
    for d in o["devices"].as_array().into_iter().flatten().filter(|d| d["there"] == true || d["problem"].is_string()) {
        let name = d["device"].as_str().unwrap_or("");
        let plain = name.split_once(':').map_or(name, |x| x.1);
        let r = ui.alloc_fill(26.0);
        let mut b = rect(r.x + 10.0, r.y, r.w - 16.0, r.h);
        if name.starts_with("midi:") {
            let items = [Choice::new("midi", "MIDI"), Choice::new("mcu", "Mackie Control"), Choice::new("hui", "HUI")];
            let mut i = items.iter().position(|c| Some(c.key) == d["protocol"].as_str()).unwrap_or(0);
            let cap = trf("surface.speaks", &[("name", plain)]);
            let x = b.cut_r(124.0);
            if Dropdown::new(Caption::keyed(&format!("speaks.{plain}"), &cap), &items).bare().at(x).show(ui, &mut i).changed {
                s.run(ui, "device", json!({"op": "protocol", "device": plain, "protocol": items[i].key}));
                s.win.surfaces.seen = None
            }
        }
        // one that the person was asked about: the other answer
        if name.starts_with("hid:") {
            let shut = d["closed"] == true;
            let cap = if shut { trf("surface.ask", &[("name", plain)]) } else { trf("surface.close", &[("name", plain)]) };
            let x = b.cut_r(22.0);
            if IconButton::new(if shut { "plus" } else { "close" }, Caption::keyed(&format!("hid.{plain}"), &cap)).at(x).show(ui).clicked {
                s.run(ui, "device", json!({"op": if shut { "allow" } else { "refuse" }, "device": name}));
                s.win.surfaces.seen = None
            }
        }
        let problem = d["problem"].as_str().map(|p| crate::said::told(p));
        let text = problem.map_or(plain.to_string(), |p| format!("{plain} · {p}"));
        ui.draw.text_elided(b, &text, T11, t.text_1, Align::Left, Elide::End);
        ui.node(Id::NONE, ("device", name), r, Role::Row, plain, |_| {});
    }
    let mut any = false;
    for p in o["profiles"].as_array().into_iter().flatten() {
        let (profile, page) = (p["profile"].as_str().unwrap_or("").to_string(), p["page"].as_str().unwrap_or(""));
        for c in p["controls"].as_array().into_iter().flatten() {
            any = true;
            let control = c["control"].as_str().unwrap_or("").to_string();
            let what = c["param"].as_str().or(c["command"].as_str()).unwrap_or("").to_string();
            let by = match c["by"].as_str().unwrap_or("") {
                "person" | "cli" => String::new(),
                w if w.starts_with("import") => tr("surface.imported").text.to_string(),
                w => trf("surface.by_agent", &[("who", w.trim_start_matches("agent:"))]),
            };
            let r = ui.alloc_fill(26.0);
            let id = ui.make_id(("control", &*format!("{profile}/{control}")));
            let hit = ui.interact(r, id, Sense::CLICK);
            let lit = ui.row_fill(r, false, hit.hovered, false);
            let mut b = rect(r.x + 10.0, r.y, r.w - 16.0, r.h);
            let gone = trf("surface.remove", &[("name", &control)]);
            let x = b.cut_r(22.0);
            if IconButton::new("trash", Caption::keyed(&format!("remove.{profile}.{control}"), &gone)).at(x).show(ui).clicked {
                s.run(ui, "device", json!({"op": "unmap", "control": control, "profile": profile}));
                s.win.surfaces.seen = None
            }
            // a key by its signs, and what it is had instead of, or not
            let key = control.strip_prefix("hid:keys/").and_then(Shortcut::parse).map(|k| trf("surface.key", &[("key", &k.label())]));
            let mut text = format!("{} → {}", key.as_deref().unwrap_or(&control), does(ui, &what));
            let over = |k: &'static str, id: &Value| id.as_str().map(|id| trf(k, &[("name", &ui.cmds.label(id))]));
            let keymap = over("surface.instead", &c["instead_of"])
                .or_else(|| over("surface.shortcut_stays", &c["keymap_first"]))
                .unwrap_or_default();
            for more in [if page == "all" { "" } else { page }, &by, &keymap] {
                if !more.is_empty() {
                    text += &format!(" · {more}")
                }
            }
            ui.draw.text_elided(b, &text, T11, t.promote_if(t.text_1, lit), Align::Left, Elide::Middle);
            ui.node(id, ("control", &*format!("{profile}/{control}")), r, Role::Row, &control, |n| {
                n.value(text.clone());
            });
        }
    }
    if !any {
        let on = s.app.doors.open(Door::Surfaces) || s.app.doors.open(Door::Osc);
        let r = ui.alloc_fill(34.0);
        ui.draw.text_wrapped(r.inset2(10.0, 2.0), tr(if on { "surface.none" } else { "surface.off" }).text, T11, t.text_3, Align::Left, 2);
    }
    ui.space(6.0);
}
// ------------------------------------------------------------------ what is open
/// Names of what is open, for the bottom bar; empty when nothing is.
pub fn open_words(s: &Session) -> Vec<(Door, String)> {
    s.app.doors.now().into_iter().map(|(d, w)| (d, through(&w))).collect()
}
/// What goes through a switch, in the language of the interface where its words are known.
fn through(words: &str) -> String {
    let known = |w: &str| match pn_commands::hooks::CAPTURE_WORDS.iter().position(|x| *x == w) {
        Some(0) => tr("open.recording").text.to_string(),
        Some(1) => tr("open.live_grade").text.to_string(),
        Some(2) => tr("open.camera").text.to_string(),
        Some(_) => tr("open.deck").text.to_string(),
        None => w.to_string(),
    };
    words.split(", ").map(known).collect::<Vec<_>>().join(pn_ui::i18n::pick(", ", "，"))
}
pub fn name(d: Door) -> &'static str {
    pick(d.name(), d.name_zh())
}
/// Switches one off.
pub fn close(s: &mut Session, ui: &mut Ui, d: Door) {
    let mut p = s.prefs.clone();
    if let Some(x) = crate::prefs::find(d.id()) {
        (x.set)(&mut p, crate::prefs::Val::N(0.0))
    }
    s.set_prefs(p);
    ui.relayout()
}
/// The popover of the light.
pub fn popover(s: &mut Session, ui: &mut Ui) {
    let t = ui.theme;
    crate::bars::title(ui, tr("open.title").text);
    let open = open_words(s);
    if open.is_empty() {
        let r = ui.alloc_fill(20.0);
        ui.draw.text_in(r, tr("open.none").text, T11, t.text_3, Align::Left);
    }
    for (d, words) in open {
        let r = ui.alloc_fill(24.0);
        let mut b = r;
        let off = trf("open.off", &[("name", name(d))]);
        let x = b.cut_r(22.0);
        if IconButton::new("close", Caption::keyed(&format!("off.{}", d.id()), &off)).at(x).show(ui).clicked {
            close(s, ui, d)
        }
        ui.draw.text_in(b, name(d), T11, t.text_1, Align::Left);
        let w = ui.draw.text.width(name(d), T11) + 10.0;
        let rest = rect(b.x + w, b.y, (b.w - w - 6.0).max(0.0), b.h);
        ui.draw.text_elided(rest, &words, T11, t.text_3, Align::Right, Elide::End);
        ui.node(Id::NONE, ("open", d.id()), r, Role::Row, name(d), |n| {
            n.value(words.clone());
        });
    }
    ui.space(4.0);
    ui.row(22.0, |ui| {
        Button::cmd("connections.show").show(ui);
    });
}
/// Every switch of the table is one of the settings (a test holds it).
pub fn all() -> [Door; doors::ALL.len()] {
    doors::ALL
}
