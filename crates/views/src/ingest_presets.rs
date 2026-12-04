//! Presets of an ingest (media-ingest): the section 导入预设 of the application's Inspector keeps and changes them, the bar of the files view copies with one,
//! and a camera card that is connected is offered. All of it is `media_manage op=ingest…`.
use crate::inspector::grid::labelled;
use crate::inspector::rules::typed;
use crate::session::Session;
use parking_lot::Mutex;
use pn_base::*;
use pn_engine::hash::Verify;
use pn_engine::ingest_presets::Preset;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("ingest.title", "Ingest presets", "拷贝预设"),
    ("ingest.preset", "Preset", "预设"),
    ("ingest.none", "No preset", "无预设"),
    ("ingest.name", "Name a new preset", "新预设的名称"),
    ("ingest.remove", "Remove {name}", "移除 {name}"),
    ("ingest.removed", "Preset {name} removed", "已移除预设 {name}"),
    ("ingest.to", "Copy to", "拷贝到"),
    ("ingest.folder", "Subfolder", "子文件夹"),
    ("ingest.rename", "Rename to", "重命名为"),
    ("ingest.bin", "Bin", "素材箱"),
    ("ingest.keywords", "Keywords", "关键词"),
    ("ingest.scene", "Scene", "场"),
    ("ingest.space", "Colour space", "色彩空间"),
    ("ingest.lut", "LUT", "LUT"),
    ("ingest.auto", "As detected", "按检测结果"),
    ("ingest.no_lut", "None", "无"),
    ("ingest.proxy", "Proxies", "代理"),
    ("ingest.no_proxy", "None", "不生成"),
    ("ingest.choose", "Choose", "选择"),
    ("ingest.words", "{words}: filled in for each file", "{words}：按每个文件填入"),
    ("ingest.rules", "{n} rules of an agent or the command line are kept", "保留由智能体或命令行设置的 {n} 条规则"),
    ("ingest.card", "Camera card {name} · {system}", "相机存储卡 {name} · {system}"),
    ("reason.no_card", "No camera card is connected", "没有连接相机存储卡"),
    ("reason.no_ingest_preset", "Choose an ingest preset first", "请先选择拷贝预设"),
    ("verify.same", "{n} files are as their checksum list says", "{n} 个文件与校验列表一致"),
    ("verify.bad", "{n} of {all} files are not as their checksum list says: {names}", "{all} 个文件中有 {n} 个与校验列表不一致：{names}"),
    ("verify.more", "{n} files are in no checksum list", "{n} 个文件不在任何校验列表中"),
    ("reason.no_list", "Select a folder with a checksum list (.mhl)", "请选择含校验列表（.mhl）的文件夹"),
];
const PROXIES: [(&str, &str); 4] = [("prores422_proxy", "ProRes 422 Proxy"), ("prores422_lt", "ProRes 422 LT"), ("hevc10", "HEVC 10 bit"), ("h264", "H.264")];
type Answer = (Value, std::result::Result<Value, String>);
#[derive(Default)]
pub struct Ingest {
    name: String,
    focus: bool,
    /// The one whose values are shown.
    open: Option<String>,
    done: Arc<Mutex<Vec<Answer>>>,
    /// Which value of which preset a panel chooses.
    asks: Vec<(String, &'static str, Ticket<Vec<PathBuf>>)>,
    removed: Option<Value>,
    /// Cards that were there the last time, after the first look.
    cards: Option<BTreeSet<String>>,
}
impl Ingest {
    /// The disks were looked at: a card that comes now is a new one.
    pub fn is_ready(&self) -> bool {
        self.cards.is_some()
    }
}
pub fn ask(s: &Session, ui: &Ui, args: Value) {
    let (app, here, wake, done) = (s.app.clone(), s.app.here(), ui.waker(), s.win.ingest.done.clone());
    sys::spawn("pounce.ingest", sys::Qos::UserInitiated, move || {
        let c = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
        let r = app.for_project(&here, || app.call(&c, "media_manage", args.clone())).map(|o| o.json).map_err(|e| format!("{e:#}"));
        done.lock().push((args, r));
        wake.wake()
    });
}
fn keep(s: &Session, ui: &Ui, p: &Preset) {
    ask(s, ui, json!({"op": "ingest_save", "name": p.name, "values": p.values, "overwrite": true}))
}
/// The preset that the files view copies with.
pub fn chosen(ui: &Ui) -> Option<Preset> {
    let n = ui.persist.get("browser/ingest_preset").filter(|n| !n.is_empty())?;
    pn_engine::ingest_presets::shelf().iter().find(|p| p.name == n).cloned()
}
pub fn choose(ui: &mut Ui, name: &str) {
    ui.persist.set("browser/ingest_preset", name)
}
/// Cards that are connected, as far as the disks were looked at.
pub fn cards(s: &Session) -> Vec<(String, String, &'static str)> {
    let v = s.app.engine.files.volumes();
    v.iter().flat_map(|v| v.iter()).filter_map(|v| Some((v.path.clone(), v.name.clone(), v.card.as_ref()?.system))).collect()
}
/// Once per pass: what panels and the command answered, and cards that came.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    for k in (0..s.win.ingest.asks.len()).rev() {
        let Some(v) = s.win.ingest.asks[k].2.poll() else { continue };
        let (name, what, _) = s.win.ingest.asks.remove(k);
        let Some(mut p) = pn_engine::ingest_presets::shelf().iter().find(|p| p.name == name).cloned() else { continue };
        let Some(f) = v.first() else { continue };
        match what {
            "to" => {
                p.values.insert("to".into(), json!(f));
                if v.len() > 1 { p.values.insert("also".into(), json!(v[1..])) } else { p.values.remove("also") };
            }
            _ => {
                let t = p.values.entry("transform").or_insert(json!({}));
                (t["mode"], t["lut"]) = (json!("lut"), json!(f))
            }
        }
        keep(s, ui, &p)
    }
    let done = std::mem::take(&mut *s.win.ingest.done.lock());
    for (a, r) in done {
        pn_engine::ingest_presets::look_again();
        ui.relayout();
        match (a["op"].as_str().unwrap_or(""), r) {
            (_, Err(e)) => _ = s.refused(ui, "media_manage", None, &e),
            ("ingest_remove", Ok(o)) => {
                s.win.ingest.removed = Some(o["back"].clone());
                let undo = ui.cmds.get("ingest.back").map_or("", |d| d.name());
                let t = trf("ingest.removed", &[("name", a["name"].as_str().unwrap_or(""))]);
                s.toast(ui, Toast::new(ToastKind::Ok, t).action(undo, "ingest.back"));
            }
            ("ingest_save", Ok(o)) if a["overwrite"] != true => {
                let n = o["name"].as_str().unwrap_or("").to_string();
                choose(ui, &n);
                s.win.ingest.open = Some(n)
            }
            _ => {}
        }
    }
    if s.app.engine.files.volumes().is_some() {
        let now = cards(s);
        let paths: BTreeSet<String> = now.iter().map(|c| c.0.clone()).collect();
        if let Some(had) = &s.win.ingest.cards {
            for (_, name, system) in now.iter().filter(|c| !had.contains(&c.0)).cloned().collect::<Vec<_>>() {
                let id = if chosen(ui).is_some() { "media.ingestCard" } else { "media.showCard" };
                let what = ui.cmds.get(id).map_or("", |d| d.name());
                s.toast(ui, Toast::new(ToastKind::Info, trf("ingest.card", &[("name", &name), ("system", system)])).action(what, id));
            }
        }
        s.win.ingest.cards = Some(paths)
    }
}
/// The commands; false when it is none of them.
pub fn run(s: &mut Session, ui: &mut Ui, id: &str) -> bool {
    match id {
        "media.ingestPresets" => {
            s.click(crate::Obj::App, None);
            crate::layout::show(ui, s.page, crate::layout::PanelId::Inspector);
            ui.persist.set_bool("section/app/ingest", true);
            s.win.ingest.focus = true
        }
        "ingest.back" => {
            if let Some(a) = s.win.ingest.removed.take() {
                ask(s, ui, a)
            }
        }
        _ => return false,
    }
    true
}
fn text(m: &Map<String, Value>, k: &str) -> String {
    m.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}
fn put(m: &mut Map<String, Value>, k: &str, v: &str) {
    if v.trim().is_empty() { m.remove(k) } else { m.insert(k.into(), json!(v.trim())) };
}
/// The section of the application's Inspector.
pub fn section(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    if !Section::new(tr("ingest.title")).addr("app/ingest").persist("app/ingest").closed(true).show(ui).open {
        return;
    }
    let field = ui.alloc_fill(32.0);
    let enter = ui.input.peek_key().is_some_and(|k| k.key == Key::Enter);
    let mut name = std::mem::take(&mut s.win.ingest.name);
    let f = TextField::new(Caption::keyed("ingest-name", tr("ingest.name").text)).placeholder(tr("ingest.name").text).at(field.inset2(10.0, 5.0)).show(ui, &mut name);
    if std::mem::take(&mut s.win.ingest.focus) {
        ui.set_focus(f.id, true);
        ui.reveal(field)
    }
    if f.ended && enter && !name.trim().is_empty() {
        // what the bar of the files view says is where it begins
        let mut v = Map::new();
        if !s.media.copy_to.as_os_str().is_empty() {
            v.insert("to".into(), json!(s.media.copy_to));
        }
        if !s.media.copy_also.is_empty() {
            v.insert("also".into(), json!(s.media.copy_also));
        }
        v.insert("verify".into(), json!(s.media.verify.id()));
        ask(s, ui, json!({"op": "ingest_save", "name": name.trim(), "values": v}));
        name.clear()
    }
    s.win.ingest.name = name;
    let all = pn_engine::ingest_presets::shelf();
    for p in all.iter() {
        let r = ui.alloc_fill(24.0);
        let id = ui.make_id(("ingest", &*p.name));
        let o = ui.press_row("ingest.presets", r, id);
        let open = s.win.ingest.open.as_ref() == Some(&p.name);
        let lit = ui.row_fill(r, open, o.hovered, false);
        ui.draw.icon(rect(r.x + 10.0, r.y, 14.0, r.h), "memory_card", 14.0, t.promote_if(t.text_3, lit));
        let mut b = rect(r.x + 30.0, r.y, r.w - 36.0, r.h);
        let x = b.cut_r(22.0);
        let gone = trf("ingest.remove", &[("name", &p.name)]);
        if IconButton::new("trash", Caption::keyed("ingest-remove", &gone)).at(x).show(ui).clicked {
            ask(s, ui, json!({"op": "ingest_remove", "name": p.name}))
        }
        ui.draw.text_elided(b, &p.name, T11, t.promote_if(t.text_1, lit), Align::Left, Elide::End);
        ui.node(id, ("ingest", &*p.name), r, Role::Row, &p.name, |n| {
            n.flag(Flags::EXPANDED, open);
        });
        if o.clicked {
            s.win.ingest.open = if open { None } else { Some(p.name.clone()) }
        }
        if open {
            ui.scope(&*p.name, |ui| values(ui, s, p))
        }
    }
    ui.space(6.0);
}
fn values(ui: &mut Ui, s: &mut Session, p: &Preset) {
    let t = ui.theme;
    let mut new = p.clone();
    let row = |ui: &mut Ui, key: &'static str| {
        let r = ui.alloc_fill(26.0);
        (labelled(ui, r, tr(key).text).mid_strip(22.0), tr(key).text)
    };
    let (r, name) = row(ui, "ingest.to");
    let to = text(&p.values, "to");
    let shown = if to.is_empty() { tr("ingest.choose").text.to_string() } else { crate::browser::locations::place_name(&to) };
    if Button::new(Caption::keyed("to", &shown)).icon("folder").tip(&format!("{name} {to}")).at(r).show(ui).clicked {
        let k = ui.plat.open_panel(OpenPanel { multiple: true, ..OpenPanel::folder() });
        s.win.ingest.asks.push((p.name.clone(), "to", k))
    }
    for (key, k) in [("ingest.folder", "name"), ("ingest.rename", "rename"), ("ingest.bin", "bin")] {
        let (r, name) = row(ui, key);
        if let Some(v) = typed(ui, k, name, r, &text(&p.values, k)) {
            put(&mut new.values, k, &v)
        }
    }
    let words = pn_engine::ingest_presets::WORDS.iter().map(|w| format!("{{{w}}}")).collect::<Vec<_>>().join(" ");
    let note = trf("ingest.words", &[("words", &words)]);
    let w = ui.draw.text.width(&note, T11).max(1.0);
    let inside = ui.area().w - 20.0;
    let h = (w / inside.max(60.0)).ceil().max(1.0) * 15.0 + 4.0;
    let r = ui.alloc_fill(h);
    ui.draw.text_wrapped(r.inset2(10.0, 2.0), &note, T11, t.text_3, Align::Left, 4);
    let (r, name) = row(ui, "browser.verify");
    let hashes: Vec<Choice> = Verify::ALL.iter().map(|v| Choice::new(v.id(), v.name())).collect();
    let mut i = Verify::parse(&text(&p.values, "verify")).unwrap_or_default();
    let mut n = Verify::ALL.iter().position(|v| *v == i).unwrap_or(0);
    if Dropdown::new(Caption::keyed("verify", name), &hashes).at(r).show(ui, &mut n).changed {
        i = Verify::ALL[n];
        new.values.insert("verify".into(), json!(i.id()));
    }
    let of = |k: &str| p.values.get("values").map_or(Value::Null, |v| v[k].clone());
    let set = |new: &mut Preset, k: &str, v: Value| {
        let m = new.values.entry("values").or_insert(json!({}));
        if let Some(m) = m.as_object_mut() {
            if v.is_null() { m.remove(k) } else { m.insert(k.into(), v) };
        }
    };
    let (r, name) = row(ui, "ingest.keywords");
    let keys: Vec<&str> = match &p.values.get("values").map(|v| &v["keywords"]) {
        Some(Value::Array(l)) => l.iter().filter_map(Value::as_str).collect(),
        _ => vec![],
    };
    if let Some(v) = typed(ui, "keywords", name, r, &keys.join(", ")) {
        let l: Vec<&str> = v.split([',', '，', '、']).map(str::trim).filter(|x| !x.is_empty()).collect();
        set(&mut new, "keywords", if l.is_empty() { Value::Null } else { json!(l) })
    }
    let (r, name) = row(ui, "ingest.scene");
    let meta = of("meta");
    if let Some(v) = typed(ui, "scene", name, r, meta["scene"].as_str().unwrap_or("")) {
        let mut m = meta.as_object().cloned().unwrap_or_default();
        put(&mut m, "scene", &v);
        set(&mut new, "meta", if m.is_empty() { Value::Null } else { json!(m) })
    }
    let (r, name) = row(ui, "ingest.space");
    let spaces: Vec<(&str, &str)> = pn_color::spaces().into_iter().filter(|d| d.cat != pn_color::Category::Working).map(|d| (d.id, crate::said::space(d))).collect();
    let mut items = vec![Choice::new("auto", tr("ingest.auto").text)];
    items.extend(spaces.iter().map(|d| Choice::new(d.0, d.1)));
    items.extend(crate::pipeline::closed_choices());
    let mut n = items.iter().position(|c| Some(c.key) == of("color_space").as_str()).unwrap_or(0);
    if Dropdown::new(Caption::keyed("space", name), &items).searchable().at(r).show(ui, &mut n).changed {
        set(&mut new, "color_space", if n == 0 { Value::Null } else { json!(items[n].key) })
    }
    let (mut r, name) = row(ui, "ingest.lut");
    let lut = p.values.get("transform").map_or("", |t| t["lut"].as_str().unwrap_or(""));
    if !lut.is_empty() {
        let x = r.cut_r(24.0);
        if IconButton::new("close", tr("ingest.no_lut").text).key("no-lut").at(x).show(ui).clicked {
            new.values.remove("transform");
        }
    }
    let shown = if lut.is_empty() { tr("ingest.no_lut").text.to_string() } else { crate::browser::colour::lut_name(lut) };
    if Button::new(Caption::keyed("lut", &shown)).icon("lut").tip(&format!("{name} {lut}")).at(r).show(ui).clicked {
        let k = ui.plat.open_panel(OpenPanel::file().types(&["cube", "3dl"]));
        s.win.ingest.asks.push((p.name.clone(), "lut", k))
    }
    let (r, name) = row(ui, "ingest.proxy");
    let mut items = vec![Choice::new("none", tr("ingest.no_proxy").text)];
    items.extend(PROXIES.iter().map(|x| Choice::new(x.0, x.1)));
    let now = p.values.get("proxy").filter(|v| v.is_object());
    let mut n = now.map_or(0, |v| PROXIES.iter().position(|x| x.0 == v["codec"].as_str().unwrap_or("prores422_proxy")).map_or(0, |i| i + 1));
    if Dropdown::new(Caption::keyed("proxy", name), &items).at(r).show(ui, &mut n).changed {
        if n == 0 {
            new.values.remove("proxy");
        } else {
            let mut v = now.cloned().unwrap_or(json!({}));
            v["codec"] = json!(items[n].key);
            new.values.insert("proxy".into(), v);
        }
    }
    if let Some(l) = p.values.get("rules").and_then(Value::as_array).filter(|l| !l.is_empty()) {
        let r = ui.alloc_fill(22.0);
        ui.draw.text_elided(r.inset2(10.0, 0.0), &trf("ingest.rules", &[("n", &l.len().to_string())]), T11, t.text_3, Align::Left, Elide::End);
    }
    if new != *p {
        keep(s, ui, &new)
    }
}
