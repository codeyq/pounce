//! Macros in the window (script-macro): recorded by a switch, listed in the Inspector of the application, run by one of nine commands that a key can be given
//! to (Settings, Keyboard). What a macro does is `macro op=run`: one step that undo takes back.
use crate::session::Session;
use parking_lot::Mutex;
use pn_base::*;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Instant;

pub const STRINGS: &[Entry] = &[
    ("macros.title", "Macros", "宏"),
    ("macros.none", "Record a macro: what is done until it is stopped is done again", "录制宏：停止前所做的操作可以重复执行"),
    ("macros.name", "Name the recording", "为录制命名"),
    ("macros.recording", "A macro is being recorded", "正在录制宏"),
    ("macros.kept", "Macro {name} kept, {n} steps", "已保留宏 {name}，共 {n} 步"),
    ("macros.done", "{name}: {n} steps", "{name}：{n} 步"),
    ("macros.done_on", "{name}: {n} steps, for what it was recorded on: {what}", "{name}：{n} 步，作用于录制时的对象：{what}"),
    ("macros.slot", "Command that runs {name}", "运行 {name} 的命令"),
    ("macros.no_slot", "None", "无"),
    ("macros.run", "Run {name}", "运行 {name}"),
    ("macros.remove", "Remove {name}", "移除 {name}"),
    ("macros.steps", "{n} steps", "{n} 步"),
    ("macros.broken", "Cannot be read", "无法读取"),
    ("macros.whose", "Is the macro {name} yours?", "宏“{name}”是你的吗？"),
    ("macros.whose_why", "Nobody knows who made it: it is from before this version, or whoever made it was removed. It does:", "制作者未知：它来自此版本之前，或其制作者已被移除。它会执行："),
    ("macros.mine", "It is mine", "是我的"),
    ("reason.no_macro", "No macro has this command", "此命令没有对应的宏"),
];
pub const SLOTS: [&str; 9] = ["macro.run1", "macro.run2", "macro.run3", "macro.run4", "macro.run5", "macro.run6", "macro.run7", "macro.run8", "macro.run9"];
#[derive(Clone, Debug, PartialEq)]
struct Row {
    name: String,
    steps: usize,
    broken: bool,
}
type Answer = (Value, std::result::Result<Value, String>);
#[derive(Default)]
pub struct Macros {
    rows: Vec<Row>,
    pub recording: bool,
    name: String,
    focus: bool,
    asked: Option<Instant>,
    done: Arc<Mutex<Vec<Answer>>>,
}
fn ask(s: &Session, ui: &Ui, args: Value) {
    let (app, here, wake, done) = (s.app.clone(), s.app.here(), ui.waker(), s.win.macros.done.clone());
    sys::spawn("pounce.macros", sys::Qos::UserInitiated, move || {
        let c = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
        let r = app.for_project(&here, || app.call(&c, "macro", args.clone())).map(|o| o.json).map_err(|e| format!("{e:#}"));
        done.lock().push((args, r));
        wake.wake()
    });
}
fn slot_key(n: usize) -> String {
    format!("macros/slot.{}", n + 1)
}
/// The macro that the n-th command runs.
pub fn slot(ui: &Ui, n: usize) -> Option<String> {
    ui.persist.get(&slot_key(n)).filter(|x| !x.is_empty()).map(str::to_string)
}
fn put(ui: &mut Ui, n: usize, name: &str) {
    ui.persist.set(&slot_key(n), name)
}
/// Once per pass: answers, and what the commands are called.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    let done = std::mem::take(&mut *s.win.macros.done.lock());
    for (a, r) in done {
        let op = a["op"].as_str().unwrap_or("");
        let o = match r {
            Ok(o) => o,
            Err(e) if op == "list" || op == "state" => {
                logw!("macros", "{e}");
                continue;
            }
            Err(e) if op == "run" && pn_commands::scopes::nobody_knows(&e) && whose(s, ui, a["name"].as_str().unwrap_or("")) => continue,
            Err(e) => {
                s.refused(ui, "macro", None, &e);
                continue;
            }
        };
        let name = a["name"].as_str().unwrap_or("");
        match op {
            "list" => {
                let n = |v: &Value| v.as_u64().unwrap_or(0) as usize;
                let rows: Vec<Row> = o["macros"].as_array().into_iter().flatten().map(|m| Row { name: m["name"].as_str().unwrap_or("").into(), steps: n(&m["steps"]), broken: m["problem"].is_string() }).collect();
                if rows != s.win.macros.rows {
                    s.win.macros.rows = rows;
                    ui.relayout()
                }
                continue;
            }
            "state" => {
                s.win.macros.recording = o["recording"] == true;
                continue;
            }
            "record" => {
                s.win.macros.recording = true;
                let stop = ui.cmds.label("macro.record");
                s.toast(ui, Toast::new(ToastKind::Info, tr("macros.recording").text).action(&stop, "macro.record"))
            }
            "stop" => {
                s.win.macros.recording = false;
                let n = o["steps"].as_array().map_or(0, Vec::len);
                s.toast(ui, Toast::new(ToastKind::Ok, trf("macros.kept", &[("name", name), ("n", &n.to_string())])));
                if let Some(k) = (0..9).find(|k| slot(ui, *k).is_none()) {
                    put(ui, k, name)
                }
            }
            "run" => {
                let n = o["steps"].as_u64().or(o["results"].as_array().map(|r| r.len() as u64)).unwrap_or(0);
                let n = n.to_string();
                match others(s, &o) {
                    // (what is chosen is not what it was for: whose values changed is said, with the way there, G-84)
                    Some((what, at)) => {
                        s.win.result = Some(crate::verbs::answer::Place::Time(at));
                        let t = trf("macros.done_on", &[("name", name), ("n", &n), ("what", &what)]);
                        s.toast(ui, Toast::new(ToastKind::Warn, t).action(tr("answer.show").text, "result.show"))
                    }
                    None => s.toast(ui, Toast::new(ToastKind::Ok, trf("macros.done", &[("name", name), ("n", &n)]))),
                }
            }
            "remove" => {
                for k in 0..9 {
                    if slot(ui, k).as_deref() == Some(name) {
                        put(ui, k, "")
                    }
                }
            }
            _ => {}
        }
        s.win.macros.asked = None;
        ui.relayout()
    }
    ui.cmds.set_on("macro.record", s.win.macros.recording);
    for (n, id) in SLOTS.iter().enumerate() {
        let name = slot(ui, n);
        ui.cmds.enable(id, if name.is_some() { Ok(()) } else { Err(tr("reason.no_macro").text) });
        ui.cmds.set_label(id, name.map(|x| trf("macros.run", &[("name", &x)])).as_deref())
    }
}
/// The clips that a macro changed and that are not chosen, by their names, and where the first of them begins. None: it was for what is chosen.
fn others(s: &Session, o: &Value) -> Option<(String, Time)> {
    let ids = o["changed"].as_array().into_iter().flatten().filter_map(|c| c.as_str()?.strip_prefix("clip:")?.parse::<pn_base::Id>().ok());
    let chosen = s.target_clips();
    let mine = |c: &pn_model::Clip| chosen.iter().any(|x| x.id == c.id || c.link != 0 && x.link == c.link);
    let v: Vec<pn_model::ClipRef> = ids.filter_map(|i| s.clip_ref(i).cloned()).filter(|c| !mine(c)).collect();
    let names: Vec<String> = v.iter().take(2).map(|c| s.name(&crate::Obj::Clip(c.id))).collect();
    let more = if v.len() > 2 { format!(" +{}", v.len() - 2) } else { String::new() };
    Some((names.join(", ") + &more, v.first()?.start))
}
/// A macro that nobody knows who has made does little; the person reads it, and says once that it is theirs.
fn whose(s: &mut Session, ui: &mut Ui, name: &str) -> bool {
    let c = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
    let Ok(m) = s.app.call(&c, "macro", json!({"op": "get", "name": name})) else { return false };
    let (steps, params) = (m.json["steps"].clone(), if m.json["params"].is_null() { json!([]) } else { m.json["params"].clone() });
    let text: Vec<String> = steps.as_array().into_iter().flatten().map(|x| crate::asked::call(x["tool"].as_str().unwrap_or(""), &x["args"])).collect();
    let name = name.to_string();
    s.win.ask.push_back(crate::win::Ask {
        key: "macro",
        secret: String::new(),
        title: trf("macros.whose", &[("name", &name)]),
        body: format!("{}\n{}", tr("macros.whose_why").text, text.join("\n")),
        safe: tr("ui.cancel").text.into(),
        proceed: tr("macros.mine").text.into(),
        then: Box::new(move |s, ui| {
            // (the person's word, and for what they have read)
            if s.app.activity.operated_by().is_empty() {
                let c = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
                match s.app.call(&c, "macro", json!({"op": "set", "name": name, "steps": steps, "params": params})) {
                    Ok(_) => ask(s, ui, json!({"op": "run", "name": name})),
                    Err(e) => s.refused(ui, "macro", None, &format!("{e:#}")),
                }
            }
        }),
        otherwise: None,
        cancel: None,
    });
    ui.relayout();
    true
}
/// The commands; false when it is none of them.
pub fn run(s: &mut Session, ui: &mut Ui, id: &str) -> bool {
    match id {
        "macro.record" if s.win.macros.recording => {
            // it is named where it is kept
            s.click(crate::Obj::App, None);
            crate::layout::show(ui, s.page, crate::layout::PanelId::Inspector);
            ui.bring_section("app/macros");
            s.win.macros.focus = true
        }
        "macro.record" => ask(s, ui, json!({"op": "record"})),
        _ => {
            let Some(n) = SLOTS.iter().position(|x| *x == id) else { return false };
            match slot(ui, n) {
                Some(name) => ask(s, ui, json!({"op": "run", "name": name})),
                None => ui.set_hint(tr("reason.no_macro").text),
            }
        }
    }
    true
}
/// The section of the application's Inspector.
pub fn section(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    if !Section::new(tr("macros.title")).addr("app/macros").persist("app/macros").closed(true).show(ui).open {
        s.win.macros.asked = None;
        return;
    }
    if s.win.macros.asked.is_none_or(|a| a.elapsed().as_secs() >= 2) {
        s.win.macros.asked = Some(Instant::now());
        ask(s, ui, json!({"op": "list"}));
        ask(s, ui, json!({"op": "state"}));
    }
    if s.win.macros.recording {
        let field = ui.alloc_fill(32.0);
        let enter = ui.input.peek_key().is_some_and(|k| k.key == Key::Enter);
        let mut name = std::mem::take(&mut s.win.macros.name);
        let f = TextField::new(Caption::keyed("macro-name", tr("macros.name").text)).placeholder(tr("macros.name").text).at(field.inset2(10.0, 5.0)).show(ui, &mut name);
        if std::mem::take(&mut s.win.macros.focus) {
            ui.set_focus(f.id, true);
            ui.reveal(field)
        }
        if f.ended && enter && !name.trim().is_empty() {
            ask(s, ui, json!({"op": "stop", "name": name.trim()}));
            name.clear()
        }
        s.win.macros.name = name;
    } else {
        ui.row(28.0, |ui| {
            ui.space(10.0);
            Button::cmd("macro.record").show(ui);
        });
    }
    let rows = s.win.macros.rows.clone();
    if rows.is_empty() {
        let r = ui.alloc_fill(34.0);
        ui.draw.text_wrapped(r.inset2(10.0, 2.0), tr("macros.none").text, T11, t.text_3, Align::Left, 2);
    }
    for p in &rows {
        let r = ui.alloc_fill(26.0);
        let id = ui.make_id(("macro", &*p.name));
        let o = ui.interact(r, id, Sense::CLICK);
        let lit = ui.row_fill(r, false, o.hovered, false);
        let mut b = rect(r.x + 10.0, r.y, r.w - 16.0, r.h);
        let gone = trf("macros.remove", &[("name", &p.name)]);
        let x = b.cut_r(22.0);
        if IconButton::new("trash", Caption::keyed("macro-remove", &gone)).at(x).show(ui).clicked {
            ask(s, ui, json!({"op": "remove", "name": p.name}))
        }
        if !p.broken {
            let x = b.cut_r(22.0);
            let what = trf("macros.run", &[("name", &p.name)]);
            if IconButton::new("play", Caption::keyed("macro-run", &what)).at(x).show(ui).clicked {
                ask(s, ui, json!({"op": "run", "name": p.name}))
            }
            let mut names = vec![(0usize, tr("macros.no_slot").text.to_string())];
            names.extend((0..9).map(|n| (n + 1, ui.cmds.get(SLOTS[n]).map_or(String::new(), |d| d.name().to_string()))));
            let items: Vec<Choice> = names.iter().map(|n| Choice::new(if n.0 == 0 { "none" } else { SLOTS[n.0 - 1] }, &n.1)).collect();
            let was = (0..9).find(|n| slot(ui, *n).as_deref() == Some(&*p.name)).map_or(0, |n| n + 1);
            let mut i = was;
            let x = b.cut_r(112.0);
            let cap = trf("macros.slot", &[("name", &p.name)]);
            if Dropdown::new(Caption::keyed(&format!("slot.{}", p.name), &cap), &items).bare().at(x).show(ui, &mut i).changed && crate::agent::hand(s, ui) {
                if was > 0 {
                    put(ui, was - 1, "")
                }
                if i > 0 {
                    put(ui, i - 1, &p.name)
                }
            }
        }
        let note = if p.broken { tr("macros.broken").text.to_string() } else { trf("macros.steps", &[("n", &p.steps.to_string())]) };
        ui.draw.text_elided(b, &format!("{} · {note}", p.name), T11, t.promote_if(t.text_1, lit), Align::Left, Elide::End);
        ui.node(id, ("macro", &*p.name), r, Role::Row, &p.name, |n| {
            n.value(note.clone());
        });
    }
    ui.space(6.0);
}
