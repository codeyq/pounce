//! Providers in the application's Inspector (ai-gen-media, ai-gen-extend): programs of other people that make pictures, films and sound. Each is read whole and allowed by the
//! person's own hand before anything of it runs; what something costs stands on the button that has it made, and what leaves this Mac stands above it. Everything calls the
//! command `model`, on another thread. An agent that operates the window presses none of these buttons.
use crate::objects::Kind;
use crate::session::Session;
use parking_lot::Mutex;
use pn_base::*;
use pn_commands::providers::Asked;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

pub const STRINGS: &[Entry] = &[
    ("providers.title", "Providers", "生成服务"),
    ("providers.about", "Pounce has no model for pictures, films or music. A provider is a program of somebody else that makes them, with your own key and at your cost; it may use the network. Nothing of it runs before you have read and allowed it", "Pounce 不含生成图片、视频或音乐的模型。生成服务是他人编写的程序，使用你自己的密钥，费用由你承担，并可能联网。在你阅读并允许之前，它不会运行"),
    ("providers.add", "Add a provider…", "添加生成服务…"),
    ("providers.added", "Read {name} below, then allow it", "请在下方阅读 {name}，然后决定是否允许"),
    ("providers.allowed", "Allowed", "已允许"),
    ("providers.not", "Not allowed yet", "尚未允许"),
    ("providers.damaged", "Changed or damaged", "已被更改或损坏"),
    ("providers.allow", "I have read it: allow", "我已阅读：允许"),
    ("providers.remove", "Remove {name}", "移除 {name}"),
    ("providers.gone", "{name} was removed", "{name} 已移除"),
    ("providers.show", "Show {name}", "显示 {name}"),
    ("providers.by", "By", "作者"),
    ("providers.to", "Says it sends to", "声明发送到"),
    ("providers.sends", "Says it sends", "声明发送"),
    ("providers.today", "Spent today", "今日费用"),
    ("providers.key", "Key", "密钥"),
    ("providers.key_there", "A key is in the keychain; type another one to replace it", "钥匙串中已有密钥；输入新密钥可替换"),
    ("providers.keep_key", "Keep in keychain", "存入钥匙串"),
    ("providers.key_kept", "The key of {name} is in the keychain", "{name} 的密钥已存入钥匙串"),
    ("providers.per_day", "Per day without asking", "每日免询问额度"),
    ("providers.set", "Set", "设定"),
    ("providers.text", "Files of the provider", "生成服务的文件"),
    ("providers.can", "It is a program. Once you allow it, it can do whatever you can on this Mac: read, change and send your files", "它是一个程序。一旦允许，它就能在这台 Mac 上做你能做的任何事：读取、更改和发送你的文件"),
    ("providers.price", "Price", "价格"),
    ("providers.a_second", "{x} a second", "每秒 {x}"),
    ("providers.kind", "Make", "生成"),
    ("providers.k_extend", "More of the chosen clip", "延长所选片段"),
    ("providers.k_image", "Picture", "图片"),
    ("providers.k_video", "Video", "视频"),
    ("providers.k_music", "Music", "音乐"),
    ("providers.k_sfx", "Sound effect", "音效"),
    ("providers.prompt", "In words", "文字描述"),
    ("providers.dur", "Length", "时长"),
    ("providers.seconds", "{n} s", "{n} 秒"),
    ("providers.edge", "Where", "位置"),
    ("providers.tail", "After its end", "片尾之后"),
    ("providers.head", "Before its beginning", "片头之前"),
    ("providers.make", "Make for {cost}", "生成（{cost}）"),
    ("providers.making", "Generating", "正在生成"),
    ("providers.no_words", "Write what is made first", "请先写下要生成的内容"),
    ("providers.no_clip", "Choose one clip on the timeline first", "请先在时间线上选择一个片段"),
    ("providers.looking", "What it costs is being looked up", "正在查询费用"),
    ("providers.persons", "providers are added, allowed and paid by the person's own hand", "生成服务只能由本人亲手添加、允许和付费"),
];
/// What opens the section.
pub const CMD: &str = "media.generate";
const KINDS: [(&str, &str); 5] = [("extend", "providers.k_extend"), ("image", "providers.k_image"), ("video", "providers.k_video"), ("music", "providers.k_music"), ("sfx", "providers.k_sfx")];
const SECONDS: [f64; 7] = [0.5, 1.0, 2.0, 3.0, 5.0, 10.0, 30.0];
const ROW: f32 = 24.0;
type Answer = (Value, std::result::Result<Value, String>);
type Preview = Arc<Mutex<Option<(String, std::result::Result<Asked, String>)>>>;
#[derive(Default)]
pub struct Providers {
    list: Value,
    /// The one that is shown whole.
    open: String,
    whole: Value,
    asked: Option<Instant>,
    done: Arc<Mutex<Vec<Answer>>>,
    panel: Option<Ticket<Vec<PathBuf>>>,
    pub kind: usize,
    pub prompt: String,
    dur: Option<usize>,
    edge: usize,
    key: String,
    per_day: String,
    /// What the form asks for, as the command understands it, and for what it was asked.
    preview: Preview,
    looked: String,
    pub focus: bool,
}
/// This version does not have them (`pn_commands::doors::HELD`).
pub fn held() -> bool {
    pn_commands::doors::held(pn_commands::doors::Door::Providers)
}
fn ask(s: &Session, ui: &Ui, args: Value) {
    let (app, here, wake, done) = (s.app.clone(), s.app.here(), ui.waker(), s.win.providers.done.clone());
    let who = app.activity.operated_by();
    sys::spawn("pounce.providers.ask", sys::Qos::UserInitiated, move || {
        let c = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
        let r = app.activity.for_driver(who, || app.for_project(&here, || app.call(&c, "model", args.clone()))).map(|o| o.json).map_err(|e| format!("{e:#}"));
        // (no key stays in memory for longer than it has to)
        let args = pn_commands::secrets::masked("model", &args);
        done.lock().push((args, r));
        wake.wake()
    });
}
/// The command of the menus: the section is opened, its words in focus.
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    if id != CMD {
        return false;
    }
    if crate::verbs::acts(phase) && !held() {
        s.click(crate::Obj::App, None);
        crate::layout::show(ui, s.page, crate::layout::PanelId::Inspector);
        ui.persist.set_bool("section/app/providers", true);
        s.win.providers.focus = true;
        ui.relayout()
    }
    true
}
/// Once per pass: answers of the panel and of the command.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    if let Some(v) = s.win.providers.panel.as_ref().and_then(|t| t.poll()) {
        s.win.providers.panel = None;
        if let Some(f) = v.first() {
            ask(s, ui, json!({"op": "provider_add", "path": f}))
        }
    }
    let done = std::mem::take(&mut *s.win.providers.done.lock());
    for (a, r) in done {
        let op = a["op"].as_str().unwrap_or("");
        let id = a["id"].as_str().unwrap_or("").to_string();
        match r {
            Ok(o) if op == "providers" && id.is_empty() => {
                if o != s.win.providers.list {
                    s.win.providers.list = o;
                    ui.relayout()
                }
                continue;
            }
            Ok(o) if op == "providers" => {
                if s.win.providers.open == id {
                    s.win.providers.whole = o;
                    ui.relayout()
                }
                continue;
            }
            Err(e) if op == "providers" => logw!("providers", "{e}"),
            Err(e) => s.refused(ui, "model", None, &e),
            Ok(o) => {
                let name = pick(o["name"].as_str().unwrap_or(""), o["name_zh"].as_str().unwrap_or("")).to_string();
                let name = if name.is_empty() { id.clone() } else { name };
                match op {
                    "provider_add" => {
                        s.win.providers.open = o["id"].as_str().unwrap_or("").into();
                        s.toast(ui, Toast::new(ToastKind::Info, trf("providers.added", &[("name", &name)])));
                        s.win.providers.whole = o;
                    }
                    "provider_allow" => s.win.providers.open.clear(),
                    "provider_key" => s.toast(ui, Toast::new(ToastKind::Ok, trf("providers.key_kept", &[("name", &id)]))),
                    "provider_remove" => s.toast(ui, Toast::new(ToastKind::Ok, trf("providers.gone", &[("name", &id)]))),
                    _ => {}
                }
            }
        }
        s.win.providers.asked = None;
        s.win.providers.looked.clear();
        ui.relayout()
    }
}
fn note(ui: &mut Ui, key: &'static str, text: &str, ink: Color) {
    let w = ui.avail().w - 20.0;
    let h = ui.draw.text.wrap(text, T11, w).height;
    let a = ui.alloc_fill(h + 8.0);
    let r = rect(a.x + 10.0, a.y + 4.0, w, h);
    Label::new(text).wrap(0).color(ink).at(r).show(ui);
    ui.node(pn_ui::prelude::Id::NONE, key, r, Role::Text, text, |_| {});
}
/// The section of the application's Inspector.
pub fn section(ui: &mut Ui, s: &mut Session) {
    if held() {
        return;
    }
    if !Section::new(tr("providers.title")).addr("app/providers").persist("app/providers").closed(true).show(ui).open {
        s.win.providers.asked = None;
        return;
    }
    if s.win.providers.asked.is_none_or(|a| a.elapsed().as_secs() >= 3) {
        s.win.providers.asked = Some(Instant::now());
        ask(s, ui, json!({"op": "providers"}));
        let open = s.win.providers.open.clone();
        if !open.is_empty() {
            ask(s, ui, json!({"op": "providers", "id": open}))
        }
    }
    ui.scope("providers", |ui| {
        form(ui, s);
        list(ui, s);
        let t = ui.theme;
        note(ui, "about", tr("providers.about").text, t.text_3);
        ui.row(22.0, |ui| {
            ui.space(10.0);
            if Button::new(tr("providers.add")).ghost().small().show(ui).clicked {
                if s.driven {
                    ui.held_back(tr("providers.persons").text)
                } else {
                    s.win.providers.panel = Some(ui.plat.open_panel(OpenPanel::folder().title(tr("providers.add").text.trim_end_matches('…'))))
                }
            }
        });
        ui.space(6.0);
    });
}
/// What providers that may run make, in the order of `KINDS`.
fn offered(list: &Value) -> Vec<usize> {
    let has = |k: &str| list["providers"].as_array().into_iter().flatten().any(|p| p["allowed"] == true && p["price"].get(k).is_some());
    (0..KINDS.len()).filter(|i| has(KINDS[*i].0)).collect()
}
/// The form as a call; or why it is none yet.
fn wanted(s: &Session, kind: usize) -> std::result::Result<Value, &'static str> {
    let p = &s.win.providers;
    let (k, words) = (KINDS[kind].0, p.prompt.trim());
    let mut a = json!({"op": "generate", "kind": k});
    if !words.is_empty() {
        a["prompt"] = json!(words)
    }
    let secs = SECONDS[p.dur.unwrap_or(match k { "extend" => 1, "music" => 6, "sfx" => 3, _ => 4 }).min(SECONDS.len() - 1)];
    if k == "extend" {
        let [clip] = s.ids(Kind::Clip)[..] else { return Err(tr("providers.no_clip").text) };
        (a["clip"], a["edge"], a["dur"]) = (json!(format!("clip:{clip}")), json!(["tail", "head"][p.edge.min(1)]), json!(secs));
        return Ok(a);
    }
    if words.is_empty() {
        return Err(tr("providers.no_words").text);
    }
    if k != "image" {
        a["dur"] = json!(secs)
    }
    // (onto the timeline at the playhead, where there is one)
    if s.seq().is_some() {
        a["at"] = json!("playhead")
    }
    Ok(a)
}
fn form(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    let kinds = offered(&s.win.providers.list);
    if kinds.is_empty() {
        s.win.providers.focus = false;
        return;
    }
    let mut at = kinds.iter().position(|k| *k == s.win.providers.kind).unwrap_or(0);
    let items: Vec<Choice> = kinds.iter().map(|k| Choice::new(KINDS[*k].0, tr(KINDS[*k].1).text)).collect();
    let r = ui.alloc_fill(28.0).inset2(10.0, 3.0);
    Dropdown::new(Caption::keyed("kind", tr("providers.kind").text), &items).at(r).show(ui, &mut at);
    let kind = kinds[at.min(kinds.len() - 1)];
    s.win.providers.kind = kind;
    let mut text = std::mem::take(&mut s.win.providers.prompt);
    let f = TextField::new(Caption::keyed("prompt", tr("providers.prompt").text)).multiline(3.0, 10.0).placeholder(tr("providers.prompt").text).show(ui, &mut text);
    if std::mem::take(&mut s.win.providers.focus) {
        ui.set_focus(f.id, true);
    }
    s.win.providers.prompt = text;
    if KINDS[kind].0 != "image" {
        let names: Vec<String> = SECONDS.iter().map(|x| trf("providers.seconds", &[("n", &num!("{}", x))])).collect();
        let items: Vec<Choice> = names.iter().map(|n| Choice::new(n, n)).collect();
        let mut dur = s.win.providers.dur.unwrap_or(match KINDS[kind].0 { "extend" => 1, "music" => 6, "sfx" => 3, _ => 4 });
        let r = ui.alloc_fill(28.0).inset2(10.0, 3.0);
        if Dropdown::new(Caption::keyed("dur", tr("providers.dur").text), &items).at(r).show(ui, &mut dur).changed {
            s.win.providers.dur = Some(dur)
        }
    }
    if KINDS[kind].0 == "extend" {
        let items = [Choice::new("tail", tr("providers.tail").text), Choice::new("head", tr("providers.head").text)];
        let r = ui.alloc_fill(28.0).inset2(10.0, 3.0);
        Dropdown::new(Caption::keyed("edge", tr("providers.edge").text), &items).at(r).show(ui, &mut s.win.providers.edge);
    }
    // what it makes, what it gets and what it costs, before anybody presses
    let want = wanted(s, kind);
    let mut why = want.as_ref().err().copied().map(str::to_string);
    let mut cost = String::new();
    if let Ok(a) = &want {
        let key = format!("{a} {}", s.app.engine.doc.revision());
        if s.win.providers.looked != key {
            s.win.providers.looked = key.clone();
            let (app, here, wake, out, a) = (s.app.clone(), s.app.here(), ui.waker(), s.win.providers.preview.clone(), a.clone());
            sys::spawn("pounce.providers.cost", sys::Qos::UserInitiated, move || {
                let r = app.for_project(&here, || pn_commands::tools::generated(&app, &a)).map_err(|e| format!("{e:#}"));
                *out.lock() = Some((key, r));
                wake.wake()
            });
        }
        let got = s.win.providers.preview.lock().clone().filter(|x| x.0 == s.win.providers.looked);
        match got {
            Some((_, Ok(x))) => {
                note(ui, "what", &crate::agent::provider_words(&x), t.text_2);
                cost = x.cost
            }
            Some((_, Err(e))) => why = Some(crate::said::why(&e)),
            None => why = Some(tr("providers.looking").text.into()),
        }
    }
    let shown = if cost == "unknown" { tr("agent.p_unknown").text.to_string() } else { cost.clone() };
    let label = if cost.is_empty() { tr("providers.kind").text.to_string() } else { trf("providers.make", &[("cost", &shown)]) };
    ui.row(28.0, |ui| {
        ui.space(10.0);
        if Button::new(Caption::keyed("make", &label)).unavailable(why.as_deref()).show(ui).clicked && why.is_none() {
            if s.driven {
                ui.held_back(tr("providers.persons").text)
            } else if let Ok(mut a) = want {
                a["cost"] = json!(cost);
                crate::verbs::media::background(s, ui, tr("providers.making").text, "agent", "model", a);
                s.win.providers.looked.clear()
            }
        }
    });
}
fn list(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    let rows: Vec<Value> = s.win.providers.list["providers"].as_array().cloned().unwrap_or_default();
    for (i, p) in rows.iter().enumerate() {
        let id = p["id"].as_str().unwrap_or("").to_string();
        let name = match pick(p["name"].as_str().unwrap_or(""), p["name_zh"].as_str().unwrap_or("")) {
            "" => id.clone(),
            n => n.to_string(),
        };
        let (allowed, damaged) = (p["allowed"] == true, p["damaged"].is_string());
        let state = tr(if damaged { "providers.damaged" } else if allowed { "providers.allowed" } else { "providers.not" }).text;
        let r = ui.alloc_fill(ROW);
        let rid = ui.make_id(("provider", i));
        let o = ui.interact(r, rid, Sense::CLICK);
        let lit = ui.row_fill(r, false, o.hovered, false);
        let mut b = rect(r.x + 10.0, r.y, r.w - 16.0, r.h);
        let x = b.cut_r(22.0);
        let label = trf("providers.remove", &[("name", &name)]);
        let bid = ui.make_id(("remove", i));
        let bo = ui.interact(x, bid, Sense::PART);
        ui.draw.icon(x, "trash", 14.0, if bo.hovered { t.text_1 } else { t.promote_if(t.text_3, lit) });
        ui.tooltip(&bo, &label, None, None);
        ui.node(bid, ("remove", i), x, Role::Button, &label, |_| {});
        if bo.clicked {
            if s.driven { ui.held_back(tr("providers.persons").text) } else { ask(s, ui, json!({"op": "provider_remove", "id": id})) }
        }
        let w = ui.draw.text.width(state, T11).ceil();
        let x = b.cut_r(w + 8.0);
        ui.draw.text_in(x, state, T11, t.promote_if(if allowed { t.text_3 } else { t.warn }, lit), Align::Right);
        ui.draw.text_elided(b, &name, T11, t.promote_if(t.text_1, lit), Align::Left, Elide::End);
        ui.tooltip(&o, &trf("providers.show", &[("name", &name)]), None, None);
        ui.node(rid, ("provider", i), r, Role::Row, &name, |n| {
            n.value(state);
        });
        let open = s.win.providers.open == id;
        if o.clicked {
            let w = &mut s.win.providers;
            (w.open, w.whole, w.asked) = (if open { String::new() } else { id.clone() }, Value::Null, None);
            w.key.clear();
            w.per_day = p["per_day"].as_f64().filter(|x| *x > 0.0).map(|x| num!("{}", x)).unwrap_or_default();
            ui.relayout()
        } else if open && !damaged {
            ui.scope(("whole", i), |ui| whole(ui, s, &id, p, allowed))
        }
    }
}
fn pair(ui: &mut Ui, key: &'static str, name: &str, value: &str) {
    if value.trim().is_empty() {
        return;
    }
    let t = ui.theme;
    note(ui, key, &format!("{name}: {value}"), t.text_2)
}
/// What it charges for a kind of thing: "Picture 0.04 USD", "Video 0.1 USD a second".
fn charged(kind: &str, v: &Value) -> String {
    let name = KINDS.iter().find(|k| k.0 == kind).map_or_else(|| kind.to_string(), |k| tr(k.1).text.to_string());
    let Some(cur) = v["currency"].as_str() else { return format!("{name} {}", tr("agent.p_unknown").text) };
    let (each, second) = (v["each"].as_f64().unwrap_or(0.0), v["second"].as_f64().unwrap_or(0.0));
    let one = |x: f64| format!("{} {cur}", num!("{}", x));
    let mut all = vec![];
    if each > 0.0 || second <= 0.0 {
        all.push(one(each))
    }
    if second > 0.0 {
        all.push(trf("providers.a_second", &[("x", &one(second))]))
    }
    format!("{name} {}", all.join(" + "))
}
/// All of it, as the person reads it before they allow it.
fn whole(ui: &mut Ui, s: &mut Session, id: &str, p: &Value, allowed: bool) {
    let t = ui.theme;
    let word = |v: &Value| pick(v["en"].as_str().unwrap_or(""), v["zh"].as_str().unwrap_or("")).to_string();
    pair(ui, "by", tr("providers.by").text, p["by"].as_str().unwrap_or(""));
    pair(ui, "sends", tr("providers.sends").text, &word(&p["sends"]));
    pair(ui, "to", tr("providers.to").text, p["to"].as_str().unwrap_or(""));
    let price = p["price"].as_object().cloned().unwrap_or_default();
    pair(ui, "price", tr("providers.price").text, &price.iter().map(|(k, v)| charged(k, v)).collect::<Vec<_>>().join(", "));
    let currency = price.values().find_map(|v| v["currency"].as_str()).unwrap_or("").to_string();
    let of = |x: f64| format!("{} {currency}", num!("{}", x)).trim().to_string();
    if let Some(x) = p["spent_today"].as_f64().filter(|x| *x > 0.0) {
        pair(ui, "today", tr("providers.today").text, &of(x))
    }
    let w = s.win.providers.whole.clone();
    if w["id"] != id {
        return;
    }
    // every file of it: a text as it is
    let text: Vec<String> = w["files"].as_array().into_iter().flatten().map(|f| format!("── {} · {}\n{}", f["name"].as_str().unwrap_or(""), crate::status::bytes(f["bytes"].as_u64().unwrap_or(0)), f["text"].as_str().map_or_else(|| format!("SHA-256 {}", f["sha256"].as_str().unwrap_or("")), str::to_string))).collect();
    let text = text.join("\n\n");
    let area = ui.alloc_fill(188.0).inset2(10.0, 4.0);
    ui.draw.rrect(area, R4, t.bg_sel_dim);
    ScrollArea::vertical("files").show(ui, area.inset2(6.0, 4.0), |ui| {
        let h = ui.draw.text.wrap(&text, T11, ui.avail().w).height;
        let x = ui.alloc_fill(h);
        ui.draw.text_wrapped(x, &text, T11, t.text_1, Align::Left, 0);
        ui.node(pn_ui::prelude::Id::NONE, "files", x, Role::Text, tr("providers.text").text, |n| {
            // (some keep a key of their own in their files)
            n.value(text.clone()).secret(text.clone());
        });
    });
    // its key: to the keychain, and to its program alone
    if let Some(k) = p.get("key") {
        let about = word(&k["about"]);
        pair(ui, "key-about", tr("providers.key").text, &about);
        let r = ui.alloc_fill(28.0).inset2(10.0, 3.0);
        let hint = if k["has"] == true { tr("providers.key_there").text } else { tr("providers.key").text };
        let mut b = r;
        let press = b.cut_r(110.0);
        b.cut_r(6.0);
        TextField::new(Caption::keyed("key", tr("providers.key").text)).placeholder(hint).secret().at(b).show(ui, &mut s.win.providers.key);
        if Button::new(tr("providers.keep_key")).small().at(press).show(ui).clicked && !s.win.providers.key.trim().is_empty() {
            let key = std::mem::take(&mut s.win.providers.key);
            if s.driven { ui.held_back(tr("providers.persons").text) } else { ask(s, ui, json!({"op": "provider_key", "id": id, "key": key.trim()})) }
        }
    }
    let per_day = |s: &Session| s.win.providers.per_day.trim().replace(',', ".").parse::<f64>().unwrap_or(0.0).max(0.0);
    if allowed {
        let r = ui.alloc_fill(28.0).inset2(10.0, 3.0);
        let mut b = r;
        let press = b.cut_r(60.0);
        b.cut_r(6.0);
        let name = if currency.is_empty() { tr("providers.per_day").text.to_string() } else { format!("{} ({currency})", tr("providers.per_day").text) };
        TextField::new(Caption::keyed("per-day", &name)).placeholder(&name).at(b).show(ui, &mut s.win.providers.per_day);
        if Button::new(tr("providers.set")).small().at(press).show(ui).clicked {
            if s.driven { ui.held_back(tr("providers.persons").text) } else { ask(s, ui, json!({"op": "provider_allow", "id": id, "hash": w["hash"], "per_day": per_day(s)})) }
        }
        return;
    }
    note(ui, "can", tr("providers.can").text, t.warn);
    ui.row(28.0, |ui| {
        ui.space(10.0);
        if Button::new(tr("providers.allow")).show(ui).clicked {
            // (exactly what is shown: the command compares its mark)
            if s.driven { ui.held_back(tr("providers.persons").text) } else { ask(s, ui, json!({"op": "provider_allow", "id": id, "hash": w["hash"]})) }
        }
    });
}
