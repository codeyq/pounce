//! The networks of this Mac in the application's Inspector (ai-models): what each is for, whose it is, which the project uses, and those that it asks for and that are not
//! here. The section calls the command `model`, on another thread.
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
    ("nets.title", "Networks", "模型"),
    ("nets.used", "In use", "使用中"),
    ("nets.own", "Comes with Pounce", "Pounce 自带"),
    ("nets.damaged", "Damaged", "已损坏"),
    ("nets.unfit", "Does not run here", "本机无法运行"),
    ("nets.missing", "Not on this Mac", "本机没有"),
    ("nets.use", "Use {name} in this project", "在此项目中使用 {name}"),
    ("nets.remove", "Take {name} out of the library", "将 {name} 移出资料库"),
    ("nets.install", "Install a network…", "安装模型…"),
    ("nets.came", "{name} is in the library", "{name} 已加入资料库"),
    ("nets.gone", "{name} was taken out of the library", "{name} 已移出资料库"),
    ("nets.instead", "Pounce's own stands in for it", "已由 Pounce 自带的代替"),
    ("nets.where", "Nothing is downloaded: a network comes as a file", "不会下载任何内容：模型以文件形式安装"),
];
const ROW: f32 = 24.0;
#[derive(Clone, Debug, Default, PartialEq)]
struct Row {
    id: String,
    en: String,
    zh: String,
    note: &'static str,
    warn: bool,
    /// More of it, for who rests on it.
    more: String,
    can_use: bool,
    can_remove: bool,
}
impl Row {
    fn name(&self) -> &str {
        match pick(&self.en, &self.zh) {
            "" => &self.id,
            n => n,
        }
    }
}
type Answer = (Value, std::result::Result<Value, String>);
#[derive(Default)]
pub struct Nets {
    rows: Vec<Row>,
    asked: Option<(u64, Instant)>,
    done: Arc<Mutex<Vec<Answer>>>,
    panel: Option<Ticket<Vec<PathBuf>>>,
}
fn ask(s: &Session, ui: &Ui, args: Value) {
    let (app, here, wake, done) = (s.app.clone(), s.app.here(), ui.waker(), s.win.nets.done.clone());
    let who = app.activity.operated_by();
    sys::spawn("pounce.nets.ask", sys::Qos::UserInitiated, move || {
        let c = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
        let r = app.activity.for_driver(who, || app.for_project(&here, || app.call(&c, "model", args.clone()))).map(|o| o.json).map_err(|e| format!("{e:#}"));
        done.lock().push((args, r));
        wake.wake()
    });
}
fn read(o: &Value) -> Vec<Row> {
    let text = |x: &Value, k: &str| x[k].as_str().unwrap_or("").to_string();
    let size = |x: &Value| x["bytes"].as_u64().map_or(String::new(), |b| num!("{:.1} MB", b as f64 / 1e6));
    let mut v: Vec<Row> = vec![];
    for x in o["missing"].as_array().into_iter().flatten() {
        v.push(Row { id: text(x, "id"), en: text(x, "name"), note: "nets.missing", warn: true, more: tr("nets.instead").text.into(), ..Default::default() })
    }
    for x in o["networks"].as_array().into_iter().flatten() {
        let (own, bad, fits) = (x["from"] != "installed", x["damaged"].is_string(), x["runs_here"] == true);
        let note = match () {
            _ if bad => "nets.damaged",
            _ if x["used"] == true => "nets.used",
            _ if !fits => "nets.unfit",
            _ if own => "nets.own",
            _ => "",
        };
        let more: Vec<String> = [text(x, "by"), text(x, "licence"), size(x)].into_iter().filter(|s| !s.is_empty()).collect();
        v.push(Row { id: text(x, "id"), en: text(x, "name"), zh: text(x, "name_zh"), note, warn: bad, more: more.join(" · "), can_use: !bad && fits && x["used"] != true, can_remove: !own })
    }
    v
}
/// Once per pass: answers of the panel and of the command.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    if let Some(v) = s.win.nets.panel.as_ref().and_then(|t| t.poll()) {
        s.win.nets.panel = None;
        if let Some(f) = v.first() {
            ask(s, ui, json!({"op": "install", "path": f}))
        }
    }
    let done = std::mem::take(&mut *s.win.nets.done.lock());
    for (a, r) in done {
        let op = a["op"].as_str().unwrap_or("");
        match r {
            Ok(o) if op == "list" => {
                let rows = read(&o);
                if rows != s.win.nets.rows {
                    s.win.nets.rows = rows;
                    ui.relayout()
                }
                continue;
            }
            Err(e) if op == "list" => logw!("nets", "{e}"),
            Err(e) => s.refused(ui, "model", None, &e),
            Ok(o) => {
                let said = match op {
                    "install" => Some(("nets.came", pick(o["installed"]["name"].as_str().unwrap_or(""), o["installed"]["name_zh"].as_str().unwrap_or("")).to_string())),
                    "remove" => Some(("nets.gone", o["removed"].as_str().unwrap_or("").to_string())),
                    _ => None,
                };
                if let Some((k, n)) = said {
                    s.toast(ui, Toast::new(ToastKind::Ok, trf(k, &[("name", &n)])))
                }
            }
        }
        s.win.nets.asked = None;
        ui.relayout()
    }
}
/// The section of the application's Inspector.
pub fn section(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    if !Section::new(tr("nets.title")).addr("app/nets").persist("app/nets").closed(true).show(ui).open {
        s.win.nets.asked = None;
        return;
    }
    let rev = s.app.engine.doc.revision();
    if s.win.nets.asked.is_none_or(|a| a.0 != rev || a.1.elapsed().as_secs() >= 2) {
        s.win.nets.asked = Some((rev, Instant::now()));
        ask(s, ui, json!({"op": "list"}))
    }
    let rows = s.win.nets.rows.clone();
    let area = ui.alloc_fill(ROW * rows.len() as f32);
    let mut act = None;
    for (i, p) in rows.iter().enumerate() {
        let r = rect(area.x, area.y + ROW * i as f32, area.w, ROW);
        let id = ui.make_id(("net", i));
        let o = ui.interact(r, id, Sense::CLICK);
        let lit = ui.row_fill(r, false, o.hovered, false);
        let mut b = rect(r.x + 10.0, r.y, r.w - 16.0, r.h);
        for (key, icon, tip, can) in [("remove", "trash", "nets.remove", p.can_remove), ("use", "check", "nets.use", p.can_use)] {
            if !can {
                continue;
            }
            let x = b.cut_r(22.0);
            let bid = ui.make_id((key, i));
            let bo = ui.interact(x, bid, Sense::PART);
            let label = trf(tip, &[("name", p.name())]);
            ui.draw.icon(x, icon, 14.0, if bo.hovered { t.text_1 } else { t.promote_if(t.text_3, lit) });
            ui.tooltip(&bo, &label, None, None);
            ui.node(bid, (key, i), x, Role::Button, &label, |_| {});
            if bo.clicked {
                act = Some((i, key))
            }
        }
        let note = if p.note.is_empty() { "" } else { tr(p.note).text };
        let w = ui.draw.text.width(note, T11).ceil();
        let x = b.cut_r(w + 8.0);
        ui.draw.text_in(x, note, T11, t.promote_if(if p.warn { t.warn } else { t.text_3 }, lit), Align::Right);
        ui.draw.text_elided(b, p.name(), T11, t.promote_if(t.text_1, lit), Align::Left, Elide::End);
        ui.tooltip(&o, p.name(), None, Some(&p.more));
        ui.node(id, ("net", i), r, Role::Row, p.name(), |n| {
            n.value(note);
        });
    }
    if let Some((i, op)) = act {
        ask(s, ui, json!({"op": op, "id": rows[i].id}))
    }
    let line = tr("nets.where").text;
    let w = ui.avail().w - 20.0;
    let h = ui.draw.text.wrap(line, T11, w).height;
    let a = ui.alloc_fill(h + 8.0);
    Label::new(line).wrap(0).color(t.text_3).at(rect(a.x + 10.0, a.y + 4.0, w, h)).show(ui);
    ui.row(22.0, |ui| {
        ui.space(10.0);
        if Button::new(tr("nets.install")).ghost().small().show(ui).clicked {
            s.win.nets.panel = Some(ui.plat.open_panel(OpenPanel::file().types(&[pn_commands::tools::NETWORK_PACKAGE, "mlmodel"]).title(tr("nets.install").text.trim_end_matches('…'))))
        }
    });
    ui.space(6.0);
}
