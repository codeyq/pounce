//! Recipes in the application's Inspector (mcp-recipes): what there is, where it comes from, and whether a person has reviewed it on this Mac. One is read here,
//! step by step, and found good with a button: that is the person's word, for exactly this text. The section calls the command `recipe`, on another thread.
use crate::session::Session;
use parking_lot::Mutex;
use pn_base::*;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Instant;

pub const STRINGS: &[Entry] = &[
    ("recipes.title", "Recipes", "工作流"),
    ("recipes.here", "Reviewed here", "本机已审核"),
    ("recipes.not", "Not reviewed here", "本机未审核"),
    ("recipes.pounce", "Comes with Pounce", "随 Pounce 提供"),
    ("recipes.broken", "Cannot be read", "无法读取"),
    ("recipes.unsound", "Cannot run", "无法运行"),
    ("recipes.of_project", "of this project", "来自此项目"),
    ("recipes.of_library", "of the library", "来自资料库"),
    ("recipes.show", "Show what {name} does", "查看 {name} 的内容"),
    ("recipes.hide", "Hide what {name} does", "隐藏 {name} 的内容"),
    ("recipes.good", "It is good", "审核通过"),
    ("recipes.why", "Agents run it from now on without asking, until it changes", "此后智能体无需询问即可运行，直到内容更改"),
    ("recipes.changed", "It has just changed", "内容刚刚更改"),
    ("recipes.done", "{name} is reviewed on this Mac", "{name} 已在本机审核"),
    ("recipes.hand", "A person reviews recipes", "须由本人审核工作流"),
];
const ROW: f32 = 24.0;
/// What changes while it is being read is not found good by a press that was meant for what stood there before, seconds.
const READ: f32 = 1.0;
#[derive(Clone, Debug, Default, PartialEq)]
struct Row {
    id: String,
    /// In both languages.
    en: String,
    zh: String,
    /// pounce, library, project
    home: String,
    reviewed: bool,
    damaged: bool,
}
impl Row {
    fn name(&self) -> &str {
        match pick(&self.en, &self.zh) {
            "" if self.en.is_empty() && self.zh.is_empty() => &self.id,
            "" => if self.en.is_empty() { &self.zh } else { &self.en },
            n => n,
        }
    }
}
/// What one does: asked for when it is opened.
#[derive(Clone, Debug, Default, PartialEq)]
struct Told {
    id: String,
    about: [String; 2],
    steps: Vec<String>,
    /// Of exactly this text.
    hash: String,
    sound: bool,
}
type Answer = (Value, std::result::Result<Value, String>);
#[derive(Default)]
pub struct Recipes {
    rows: Vec<Row>,
    open: Option<String>,
    told: Option<Told>,
    /// When what is told of the one that is open became another text.
    changed: Option<Instant>,
    /// With these recipes of the project, then (others keep some as well).
    asked: Option<(usize, Instant)>,
    done: Arc<Mutex<Vec<Answer>>>,
}
fn ask(s: &Session, ui: &Ui, args: Value) {
    let (app, here, wake, done) = (s.app.clone(), s.app.here(), ui.waker(), s.win.recipes.done.clone());
    sys::spawn("pounce.recipes", sys::Qos::UserInitiated, move || {
        let c = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
        let r = app.for_project(&here, || app.call(&c, "recipe", args.clone())).map(|o| o.json).map_err(|e| format!("{e:#}"));
        done.lock().push((args, r));
        wake.wake()
    });
}
/// Once per pass: answers of the command.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    let done = std::mem::take(&mut *s.win.recipes.done.lock());
    for (a, r) in done {
        let o = match r {
            Ok(o) => o,
            Err(e) if a["op"] == "review" => {
                s.refused(ui, "recipe", None, &e);
                s.win.recipes.told = None;
                continue;
            }
            Err(e) => {
                logw!("recipes", "{e}");
                continue;
            }
        };
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        match a["op"].as_str().unwrap_or("") {
            "list" => {
                let mut rows: Vec<Row> = o["recipes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|r| {
                        let both = text(&r["name"]);
                        // ("English / 中文")
                        let (en, zh) = both.split_once(" / ").map_or((both.clone(), both.clone()), |(e, z)| (e.to_string(), z.to_string()));
                        Row { id: text(&r["id"]), en, zh, home: text(&r["in"]), reviewed: r["reviewed"] == true, damaged: r["damaged"].is_string() }
                    })
                    .collect();
                // what asks for something first
                rows.sort_by_key(|r| (r.home == "pounce", r.reviewed, r.name().to_lowercase()));
                if rows != s.win.recipes.rows {
                    s.win.recipes.rows = rows;
                    ui.relayout()
                }
            }
            "get" => {
                let r = &o["recipe"];
                // all that runs is there to be read: what its parameters are, each step with what is looked at after it, and what is looked at in the end
                let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
                let call = |x: &Value| {
                        let op = x["args"]["op"].as_str().map_or(text(&x["tool"]), |p| format!("{} {p}", text(&x["tool"])));
                        let about = text(&x["about"]);
                        let args: Vec<String> = x["args"].as_object().into_iter().flatten().filter(|(k, _)| *k != "op").map(|(k, v)| format!("{k}={v}")).collect();
                        format!("{op}{}{}", if about.is_empty() { String::new() } else { format!(" · {about}") }, if args.is_empty() { String::new() } else { format!(" · {}", args.join(" ")) })
                };
                let looks = |v: &Value| list(v).iter().filter(|c| !text(&c["tool"]).is_empty()).map(|c| format!("    ? {}", call(c))).collect::<Vec<_>>();
                let mut steps: Vec<String> = list(&r["params"]).iter().map(|p| format!("${{{}}} = {}", text(&p["id"]), if p["default"].is_null() { "…".into() } else { p["default"].to_string() })).collect();
                for (k, x) in list(&r["steps"]).iter().enumerate() {
                    steps.push(format!("{}. {}", k + 1, call(x)));
                    steps.extend(looks(&x["expect"]))
                }
                steps.extend(looks(&r["checks"]));
                let about = ["en", "zh"].map(|l| text(&r["about"][l]));
                let sound = o["problems"].as_array().is_none_or(Vec::is_empty);
                let t = Told { id: text(&a["id"]), about, steps, hash: text(&o["hash"]), sound };
                if s.win.recipes.told.as_ref() != Some(&t) {
                    if s.win.recipes.told.as_ref().is_some_and(|x| x.id == t.id && x.hash != t.hash) {
                        s.win.recipes.changed = Some(Instant::now())
                    }
                    s.win.recipes.told = Some(t);
                    ui.relayout()
                }
            }
            _ => {
                let name = s.win.recipes.rows.iter().find(|r| a["id"] == json!(r.id)).map_or(text(&a["id"]), |r| r.name().to_string());
                s.toast(ui, Toast::new(ToastKind::Ok, trf("recipes.done", &[("name", &name)])));
                s.win.recipes.asked = None;
                ui.relayout()
            }
        }
    }
}
/// The section of the application's Inspector.
pub fn section(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    if !Section::new(tr("recipes.title")).addr("app/recipes").persist("app/recipes").closed(true).show(ui).open {
        s.win.recipes.asked = None;
        return;
    }
    let of = crate::number::number(&s.f.p.story);
    if s.win.recipes.asked.is_none_or(|a| a.0 != of || a.1.elapsed().as_secs() >= 2) {
        s.win.recipes.asked = Some((of, Instant::now()));
        ask(s, ui, json!({"op": "list"}));
        if let Some(id) = s.win.recipes.open.clone() {
            ask(s, ui, json!({"op": "get", "id": id}));
        }
    }
    let rows = s.win.recipes.rows.clone();
    let (mut turn, mut good) = (None, None);
    for (i, r) in rows.iter().enumerate() {
        let name = r.name().to_string();
        let open = s.win.recipes.open.as_deref() == Some(&*r.id);
        let state = match (r.damaged, &*r.home, r.reviewed) {
            (true, ..) => "recipes.broken",
            (_, "pounce", _) => "recipes.pounce",
            (_, _, true) => "recipes.here",
            _ => "recipes.not",
        };
        let note = match &*r.home {
            "pounce" => tr(state).text.to_string(),
            h => format!("{} · {}", tr(state).text, tr(if h == "project" { "recipes.of_project" } else { "recipes.of_library" }).text),
        };
        ui.scope(("recipe", i), |ui| {
            let a = ui.alloc_fill(ROW);
            let mut b = rect(a.x + 10.0, a.y, a.w - 16.0, a.h);
            let x = b.cut_r(22.0);
            if !r.damaged {
                let label = trf(if open { "recipes.hide" } else { "recipes.show" }, &[("name", &name)]);
                if IconButton::new(if open { "chevron_down" } else { "chevron_right" }, Caption::keyed("turn", &label)).small().at(x.inset2(1.0, 2.0)).show(ui).clicked {
                    turn = Some(r.id.clone())
                }
            }
            let id = ui.make_id("row");
            let w = ui.draw.text.width(&note, T11).ceil();
            let n = b.cut_r((w + 8.0).min(b.w * 0.6));
            let ink = if state == "recipes.not" || r.damaged { t.warn } else { t.text_3 };
            ui.draw.text_elided(n, &note, T11, ink, Align::Right, Elide::End);
            ui.draw.text_elided(b, &name, T11, t.text_1, Align::Left, Elide::End);
            ui.node(id, "row", a, Role::Row, &name, |x| {
                x.value(note.clone());
            });
            let told = s.win.recipes.told.as_ref().filter(|x| open && x.id == r.id).cloned();
            let Some(told) = told else { return };
            let mut lines = vec![];
            let about = pick(&told.about[0], &told.about[1]);
            if !about.is_empty() {
                lines.push(about.to_string())
            }
            lines.extend(told.steps.iter().cloned());
            for (k, line) in lines.iter().enumerate() {
                let w = ui.avail().w - 34.0;
                let h = ui.draw.text.wrap(line, T11, w).height;
                let a = ui.alloc_fill(h + 4.0);
                let a = rect(a.x + 24.0, a.y + 2.0, w, h);
                Label::new(line).wrap(0).color(t.text_2).at(a).show(ui);
                let id = ui.make_id(("line", k));
                ui.node(id, ("line", k), a, Role::Text, line, |_| {});
            }
            if !told.sound {
                let a = ui.alloc_fill(ROW);
                ui.draw.text_in(rect(a.x + 24.0, a.y, a.w - 34.0, a.h), tr("recipes.unsound").text, T11, t.warn, Align::Left);
            } else if let Some(c) = s.win.recipes.changed.filter(|c| r.home != "pounce" && !r.reviewed && c.elapsed().as_secs_f32() < READ) {
                let a = ui.alloc_fill(ROW + 4.0);
                ui.draw.text_in(rect(a.x + 24.0, a.y, a.w - 34.0, a.h), tr("recipes.changed").text, T11, t.warn, Align::Left);
                ui.repaint_after(READ - c.elapsed().as_secs_f32().min(READ))
            } else if r.home != "pounce" && !r.reviewed {
                let a = ui.alloc_fill(ROW + 4.0);
                let o = Button::new(Caption::keyed("good", tr("recipes.good").text)).small().at(rect(a.x + 24.0, a.y + 3.0, 110.0, 22.0)).show(ui);
                ui.tooltip(&o, tr("recipes.good").text, None, Some(tr("recipes.why").text));
                if o.clicked {
                    good = Some((r.id.clone(), told.hash.clone()))
                }
            }
            ui.space(4.0);
        });
    }
    if let Some(id) = turn {
        let open = s.win.recipes.open.as_deref() == Some(&*id);
        s.win.recipes.told = None;
        s.win.recipes.changed = None;
        s.win.recipes.open = (!open).then(|| id.clone());
        if !open {
            ask(s, ui, json!({"op": "get", "id": id}))
        }
        ui.relayout()
    }
    if let Some((id, hash)) = good {
        // whoever operates the window in place of the person is not the person
        if s.driven {
            s.toast(ui, Toast::new(ToastKind::Warn, tr("recipes.hand").text));
            s.undone = Some("the person at this Mac reviews recipes: when an agent runs one, they are asked".into());
        } else {
            // what was read, and nothing that came in its place since
            ask(s, ui, json!({"op": "review", "id": id, "hash": hash}))
        }
    }
    ui.space(6.0);
}
