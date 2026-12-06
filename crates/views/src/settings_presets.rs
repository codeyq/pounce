//! Presets of the settings (G-59): kept by name, loaded, saved to a file and read from one. The section 预设 of the application's Inspector and
//! the commands `settings.…` call the command `prefs`, on another thread: its answer comes through the window. What is loaded takes effect at
//! once, and what was there before comes back with one press.
use crate::prefs::{self, Prefs};
use crate::session::Session;
use parking_lot::Mutex;
use pn_base::*;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

pub const STRINGS: &[Entry] = &[
    ("presets.title", "Presets", "预设"),
    ("presets.name", "Name these settings", "给当前设置起名"),
    ("presets.load", "Load {name}", "载入 {name}"),
    ("presets.remove", "Remove {name}", "移除 {name}"),
    ("presets.kept", "Preset {name} kept", "已保留预设 {name}"),
    ("presets.replaced", "Preset {name} replaced", "已替换预设 {name}"),
    ("presets.removed", "Preset {name} removed", "已移除预设 {name}"),
    ("presets.loaded", "{name}: {n} settings changed", "{name}：更改了 {n} 项设置"),
    ("presets.same", "{name}: nothing to change", "{name}：没有要更改的设置"),
    ("presets.skipped", "left out: {list}", "未采用：{list}"),
    ("presets.defaults", "Defaults", "默认设置"),
    ("presets.exported", "Settings saved to {name}", "设置已存储到 {name}"),
    ("presets.import", "Import", "导入"),
    ("presets.export", "Save to a file", "存储为文件"),
    ("presets.reset", "Reset all", "全部恢复默认"),
    ("presets.now", "In use", "使用中"),
    ("presets.differs", "{n} differ", "{n} 项不同"),
    ("presets.unreadable", "Cannot be read", "无法读取"),
    ("presets.this_mac", "Agent access, cache location and autosave stay as they are on this Mac", "智能体访问、缓存位置和自动存储保持本机的设置"),
];
const ROW: f32 = 24.0;
#[derive(Clone, Debug, PartialEq)]
struct Row {
    name: String,
    /// Settings that are something else now; None: the file cannot be read.
    differs: Option<usize>,
}
type Answer = (Value, std::result::Result<Value, String>);
#[derive(Default)]
pub struct Presets {
    name: String,
    /// The field wants the keyboard.
    focus: bool,
    rows: Vec<Row>,
    /// The list was asked for with these settings, then (others keep presets too).
    asked: Option<(Prefs, Instant)>,
    done: Arc<Mutex<Vec<Answer>>>,
    open: Option<Ticket<Vec<PathBuf>>>,
    save: Option<Ticket<Option<PathBuf>>>,
    /// Settings before the last load.
    before: Option<Prefs>,
    /// How a removed preset comes back.
    removed: Option<Value>,
}
pub fn ask(s: &Session, ui: &Ui, args: Value) {
    let (app, here, wake, done) = (s.app.clone(), s.app.here(), ui.waker(), s.win.presets.done.clone());
    sys::spawn("pounce.settings", sys::Qos::UserInitiated, move || {
        let c = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
        let r = app.for_project(&here, || app.call(&c, "prefs", args.clone())).map(|o| o.json).map_err(|e| format!("{e:#}"));
        done.lock().push((args, r));
        wake.wake()
    });
}
/// Changes the settings; they are remembered first.
fn change(s: &mut Session, ui: &Ui, args: Value) {
    s.win.presets.before = Some(s.prefs.clone());
    ask(s, ui, args)
}
/// The commands; false when it is none of them.
pub fn run(s: &mut Session, ui: &mut Ui, id: &str) -> bool {
    match id {
        "settings.preset" => {
            s.click(crate::Obj::App, None);
            crate::layout::show(ui, s.page, crate::layout::PanelId::Inspector);
            ui.persist.set_bool("section/app/presets", true);
            s.win.presets.focus = true;
        }
        "settings.import" => {
            let title = ui.cmds.label(id);
            s.win.presets.open = Some(ui.plat.open_panel(OpenPanel::file().types(&[pn_commands::tools::settings_files::EXT]).title(title)))
        }
        "settings.export" => {
            let p = SavePanel { title: ui.cmds.label(id), name: format!("Pounce.{}", pn_commands::tools::settings_files::EXT), extensions: vec![pn_commands::tools::settings_files::EXT.into()], ..Default::default() };
            s.win.presets.save = Some(ui.plat.save_panel(p))
        }
        "settings.reset" => change(s, ui, json!({"op": "reset", "keys": ["all"]})),
        "settings.back" => {
            if let Some(mut p) = s.win.presets.before.take() {
                // (who may do what is not part of it)
                prefs::keep_theirs(&mut p, &s.prefs);
                s.set_prefs(p);
                ui.relayout()
            } else if let Some(a) = s.win.presets.removed.take() {
                ask(s, ui, a)
            }
        }
        _ => return false,
    }
    true
}
/// Once per pass: answers of system panels and of the command.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    if let Some(v) = s.win.presets.open.as_ref().and_then(|t| t.poll()) {
        s.win.presets.open = None;
        if let Some(f) = v.first() {
            change(s, ui, json!({"op": "import", "path": f}))
        }
    }
    if let Some(v) = s.win.presets.save.as_ref().and_then(|t| t.poll()) {
        s.win.presets.save = None;
        if let Some(f) = v {
            // the panel asked whether an existing file is replaced
            ask(s, ui, json!({"op": "export", "path": f, "overwrite": true}))
        }
    }
    let done = std::mem::take(&mut *s.win.presets.done.lock());
    for (a, r) in done {
        answer(s, ui, &a, r)
    }
}
fn answer(s: &mut Session, ui: &mut Ui, a: &Value, r: std::result::Result<Value, String>) {
    let op = a["op"].as_str().unwrap_or("");
    let o = match r {
        Ok(o) => o,
        Err(e) if op == "presets" => return logw!("settings", "{e}"),
        Err(e) => {
            // (what was there before is of what is loaded)
            if op.starts_with("keymap_") {
                return s.refused(ui, "prefs", None, &e);
            }
            // a name that is taken: the person sees which one it is and that it is replaced
            if op == "preset_save" && a["overwrite"] != true && e.contains("already") {
                let mut again = a.clone();
                again["overwrite"] = true.into();
                return ask(s, ui, again);
            }
            s.win.presets.before = None;
            return s.refused(ui, "prefs", None, &e);
        }
    };
    let undo = ui.cmds.get("settings.back").map_or("", |d| d.name());
    match op {
        _ if op.starts_with("keymap_") => return crate::keyboard::answer(s, ui, a, &o),
        "presets" => {
            let rows: Vec<Row> = o["presets"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|x| Row { name: x["name"].as_str().unwrap_or("").into(), differs: x["differs"].as_array().map(Vec::len) })
                .collect();
            if rows != s.win.presets.rows {
                s.win.presets.rows = rows;
                ui.relayout()
            }
            return;
        }
        "preset_save" => {
            let k = if a["overwrite"] == true { "presets.replaced" } else { "presets.kept" };
            let t = trf(k, &[("name", a["name"].as_str().unwrap_or(""))]);
            s.toast(ui, Toast::new(ToastKind::Ok, t));
        }
        "preset_remove" => {
            let t = Toast::new(ToastKind::Ok, trf("presets.removed", &[("name", a["name"].as_str().unwrap_or(""))]));
            s.win.presets.before = None;
            s.win.presets.removed = Some(o["back"].clone()).filter(|b| b.is_object());
            let t = if s.win.presets.removed.is_some() { t.action(undo, "settings.back") } else { t };
            s.toast(ui, t);
        }
        "export" => {
            let n = file_name(o["exported"].as_str().unwrap_or("")).to_string();
            s.toast(ui, Toast::new(ToastKind::Ok, trf("presets.exported", &[("name", &n)])));
        }
        _ => {
            let name = o["name"].as_str().map_or_else(|| tr("presets.defaults").text.to_string(), str::to_string);
            let n = o["changed"].as_object().map_or(0, |m| m.len());
            let mut text = if n == 0 { trf("presets.same", &[("name", &name)]) } else { trf("presets.loaded", &[("name", &name), ("n", &n.to_string())]) };
            if let Some(m) = o["skipped"].as_object().filter(|m| !m.is_empty()) {
                let l: Vec<&str> = m.keys().map(|k| prefs::find(k).map_or(k.as_str(), |d| d.name())).collect();
                text = format!("{text} · {}", trf("presets.skipped", &[("list", &l.join(", "))]));
            }
            let t = Toast::new(ToastKind::Ok, text);
            let t = if n > 0 { t.action(undo, "settings.back") } else { t };
            if n == 0 {
                s.win.presets.before = None
            }
            s.toast(ui, t);
        }
    }
    s.win.presets.asked = None;
    ui.relayout()
}
/// The section of the application's Inspector.
pub fn section(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    let open = Section::new(tr("presets.title")).addr("app/presets").persist("app/presets").closed(true).show(ui).open;
    if !open {
        s.win.presets.asked = None;
        return;
    }
    if s.win.presets.asked.as_ref().is_none_or(|a| a.0 != s.prefs || a.1.elapsed().as_secs() >= 2) {
        s.win.presets.asked = Some((s.prefs.clone(), Instant::now()));
        ask(s, ui, json!({"op": "presets"}));
    }
    let field = ui.alloc_fill(32.0);
    let enter = ui.input.peek_key().is_some_and(|k| k.key == Key::Enter);
    let mut name = std::mem::take(&mut s.win.presets.name);
    let f = TextField::new(Caption::keyed("preset", tr("presets.name").text)).placeholder(tr("presets.name").text).at(field.inset2(10.0, 5.0)).show(ui, &mut name);
    if std::mem::take(&mut s.win.presets.focus) {
        ui.set_focus(f.id, true);
        ui.reveal(field)
    }
    if f.ended && enter && !name.trim().is_empty() {
        ask(s, ui, json!({"op": "preset_save", "name": name.trim()}));
        name.clear()
    }
    s.win.presets.name = name;
    let rows = s.win.presets.rows.clone();
    let area = ui.alloc_fill(ROW * rows.len() as f32);
    let mut act: Option<(usize, &'static str)> = None;
    for (i, p) in rows.iter().enumerate() {
        let r = rect(area.x, area.y + ROW * i as f32, area.w, ROW);
        let id = ui.make_id(("preset", i));
        let o = ui.interact(r, id, Sense::CLICK);
        let lit = ui.row_fill(r, false, o.hovered, false);
        ui.draw.icon(rect(r.x + 10.0, r.y, 14.0, r.h), "sliders", 14.0, t.promote_if(t.text_3, lit));
        let mut b = rect(r.x + 30.0, r.y, r.w - 36.0, r.h);
        for (key, icon, tip, op) in [("remove", "trash", "presets.remove", "preset_remove"), ("load", "check", "presets.load", "preset_load")] {
            if op == "preset_load" && p.differs.is_none() {
                continue;
            }
            let x = b.cut_r(22.0);
            let bid = ui.make_id((key, i));
            let bo = ui.interact(x, bid, Sense::PART);
            let label = trf(tip, &[("name", &p.name)]);
            ui.draw.icon(x, icon, 14.0, if bo.hovered { t.text_1 } else { t.promote_if(t.text_3, lit) });
            ui.tooltip(&bo, &label, None, None);
            ui.node(bid, (key, i), x, Role::Button, &label, |_| {});
            if bo.clicked {
                act = Some((i, op))
            }
        }
        let note = match p.differs {
            None => tr("presets.unreadable").text.to_string(),
            Some(0) => tr("presets.now").text.to_string(),
            Some(n) => trf("presets.differs", &[("n", &n.to_string())]),
        };
        let w = ui.draw.text.width(&note, T11).ceil();
        let x = b.cut_r(w + 8.0);
        ui.draw.text_in(x, &note, T11, t.promote_if(if p.differs.is_none() { t.warn } else { t.text_3 }, lit), Align::Right);
        ui.draw.text_elided(b, &p.name, T11, t.promote_if(t.text_1, lit), Align::Left, Elide::End);
        ui.tooltip(&o, &p.name, None, Some(tr("presets.this_mac").text));
        ui.node(id, ("preset", i), r, Role::Row, &p.name, |n| {
            n.value(note.clone());
        });
        if o.double_clicked && p.differs.is_some() {
            act = Some((i, "preset_load"))
        }
    }
    if let Some((i, op)) = act {
        let a = json!({"op": op, "name": rows[i].name});
        if op == "preset_load" { change(s, ui, a) } else { ask(s, ui, a) }
    }
    ui.space(4.0);
    ui.row(22.0, |ui| {
        ui.space(10.0);
        for (id, key) in [("settings.import", "presets.import"), ("settings.export", "presets.export"), ("settings.reset", "presets.reset")] {
            if Button::new(tr(key)).ghost().small().show(ui).clicked {
                ui.run(id)
            }
        }
    });
    ui.space(6.0);
}
