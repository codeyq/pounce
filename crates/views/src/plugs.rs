//! Plug-ins of pictures in the application's Inspector (fx-plugin): which there are, where they are read from, whether a person has reviewed them on this Mac, and
//! what is wrong with them. One is read here with its kernels and found good with a button: that is the person's word, for exactly this. Under them are the folders of
//! OpenFX plug-ins, which nobody but the person adds to. The section calls the commands `fx` and `openfx`, on another thread.
use crate::session::Session;
use parking_lot::Mutex;
use pn_base::*;
use pn_model::plug;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

pub const STRINGS: &[Entry] = &[
    ("plugs.title", "Plug-ins", "插件"),
    ("plugs.none", "Effects, transitions and generators of others, or of your own, come in here", "在此添加他人或自己编写的特效、转场和生成器"),
    ("plugs.here", "Reviewed here", "本机已审核"),
    ("plugs.not", "Not reviewed here", "本机未审核"),
    ("plugs.broken", "Cannot be read", "无法读取"),
    ("plugs.shut", "Sealed", "已加密"),
    ("plugs.follows", "follows {path}", "跟随 {path}"),
    ("plugs.show", "Show what {name} is", "查看 {name} 的内容"),
    ("plugs.hide", "Hide what {name} is", "隐藏 {name} 的内容"),
    ("plugs.good", "It is good", "审核通过"),
    ("plugs.unseen", "Its kernels were read and bounded; they are compiled when you review it", "内核已读取并限制用量，审核时才会编译"),
    ("plugs.compiling", "Compiling…", "正在编译…"),
    ("plugs.why", "It is drawn from now on, until it changes", "此后开始生效，直到内容更改"),
    ("plugs.good_follow", "It is good, as it changes", "审核通过，含后续更改"),
    ("plugs.why_follow", "It is drawn from now on, also when somebody writes something else there", "此后开始生效，该位置的后续更改也一并生效"),
    ("plugs.changed", "It has just changed", "内容刚刚更改"),
    ("plugs.done", "{name} is reviewed on this Mac", "{name} 已在本机审核"),
    ("plugs.came", "{name} is in the library; it is drawn when you have reviewed it", "{name} 已加入资料库，审核后生效"),
    ("plugs.gone", "{name} was taken out of the library", "{name} 已移出资料库"),
    ("plugs.hand", "A person reviews plug-ins", "须由本人审核插件"),
    ("plugs.install", "Install a plug-in…", "安装插件…"),
    ("plugs.follow", "Follow a plug-in…", "跟随插件…"),
    ("plugs.follow_why", "It stays where it is, and what is changed there is seen at once", "文件留在原处，更改后立即生效"),
    ("plugs.remove", "Take {name} out of the library", "将 {name} 移出资料库"),
    ("plugs.password", "Password", "密码"),
    ("plugs.open", "Open it", "解密"),
    ("plugs.unreviewed", "This plug-in was not reviewed on this Mac", "此插件尚未在本机审核"),
    ("plugs.unusable", "Not drawn: {why}", "未绘制：{why}"),
    ("plugs.blocked", "Blocked, not drawn: {why}", "已阻止，未绘制：{why}"),
    ("plugs.missing", "The plug-in {name} is not on this Mac; what uses it is kept", "本机没有插件 {name}，相关内容会保留"),
    ("plugs.review", "Review it", "前往审核"),
    ("plugs.sealed", "Its kernels are sealed: nobody reads them here", "内核已加密，无法在此查看"),
    ("plugs.ofx", "OpenFX plug-ins", "OpenFX 插件"),
    ("plugs.ofx_why", "OpenFX plug-ins are programs of other makers. Pounce runs those in the folder of this Mac and in folders that you add. Add only folders you trust: whatever is in them may run, also what comes there later", "OpenFX 插件是其他厂商编写的程序。Pounce 会运行本机插件文件夹及你所添加文件夹中的插件。请只添加可信的文件夹：其中的内容（包括日后放入的）都可能运行"),
    ("plugs.ofx_add", "Add folder…", "添加文件夹…"),
    ("plugs.ofx_remove", "Do not use plug-ins in {path} any more", "不再使用 {path} 中的插件"),
    ("plugs.ofx_new", "{n} bundles are new: nobody has looked at them yet", "{n} 个新的插件包尚未查看"),
    ("plugs.ofx_hand", "Only the person at this Mac adds folders of plug-ins", "只有使用本机的人可以添加插件文件夹"),
    ("plugs.kind.effect", "Effect", "特效"),
    ("plugs.kind.transition", "Transition", "转场"),
    ("plugs.kind.generator", "Generator", "生成器"),
];
const ROW: f32 = 24.0;
/// What changes while it is being read is not found good by a press that was meant for what stood there before, seconds.
const READ: f32 = 1.0;
/// Lines of kernels that are shown of one.
const LINES: usize = 400;
#[derive(Clone, Debug, Default, PartialEq)]
struct Row {
    key: String,
    en: String,
    zh: String,
    version: String,
    kind: String,
    reviewed: bool,
    drawn: bool,
    shut: bool,
    follows: String,
    problem: String,
}
impl Row {
    fn name(&self) -> &str {
        match pick(&self.en, &self.zh) {
            "" => self.key.trim_start_matches(plug::PLUG),
            n => n,
        }
    }
    fn state(&self) -> &'static str {
        match () {
            _ if self.en.is_empty() && !self.problem.is_empty() => "plugs.broken",
            _ if self.shut => "plugs.shut",
            _ if self.reviewed => "plugs.here",
            _ => "plugs.not",
        }
    }
}
/// What one is: asked for when it is opened.
#[derive(Clone, Debug, Default, PartialEq)]
struct Told {
    key: String,
    lines: Vec<String>,
    kernels: Vec<String>,
    /// Of exactly this.
    hash: String,
}
type Answer = (&'static str, Value, std::result::Result<Value, String>);
/// The folders of OpenFX plug-ins, as they were said last.
#[derive(Default)]
struct Folders {
    all: Vec<String>,
    added: Vec<String>,
    /// Bundles that nobody has looked at.
    new: usize,
    panel: Option<Ticket<Vec<PathBuf>>>,
}
#[derive(Default)]
pub struct Plugs {
    rows: Vec<Row>,
    open: Option<String>,
    told: Option<Told>,
    /// When what is told of the one that is open became another text.
    changed: Option<Instant>,
    asked: Option<(u64, Instant)>,
    done: Arc<Mutex<Vec<Answer>>>,
    panel: Option<(bool, Ticket<Vec<PathBuf>>)>,
    password: String,
    focus: bool,
    /// One that is being compiled because it was found good.
    compiling: Option<String>,
    openfx: Folders,
}
fn ask(s: &Session, ui: &Ui, args: Value) {
    ask_of(s, ui, "fx", args)
}
fn ask_of(s: &Session, ui: &Ui, tool: &'static str, args: Value) {
    let (app, here, wake, done) = (s.app.clone(), s.app.here(), ui.waker(), s.win.plugs.done.clone());
    // (whoever operates the window does so on the other thread too)
    let who = app.activity.operated_by();
    sys::spawn("pounce.plugs.ask", sys::Qos::UserInitiated, move || {
        let c = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
        let r = app.activity.for_driver(who, || app.for_project(&here, || app.call(&c, tool, args.clone()))).map(|o| o.json).map_err(|e| format!("{e:#}"));
        done.lock().push((tool, args, r));
        wake.wake()
    });
}
/// Why an effect, transition or generator of a plug-in cannot be chosen; None: it can, or it is none.
pub fn why_not(kind: &str) -> Option<String> {
    if let Some(name) = kind.strip_prefix(pn_model::plugins::OFX) {
        use pn_media::ofx::Not;
        let said = |w: &str| crate::said::error(w).unwrap_or_else(|| w.to_string());
        // (as what it is asked about it is known by: what is none of it has no row)
        let of = [plug::Kind::Effect, plug::Kind::Transition, plug::Kind::Generator].into_iter().find(|k| pn_media::ofx::seen(kind, *k).plugin.is_some()).unwrap_or_default();
        return Some(match pn_media::ofx::seen(kind, of).not? {
            Not::Here => trf("plugs.missing", &[("name", name)]),
            Not::Usable(w) => trf("plugs.unusable", &[("why", &said(&w))]),
            Not::Allowed(w) => trf("plugs.blocked", &[("why", &said(&w))]),
        });
    }
    if !kind.starts_with(plug::PLUG) {
        return None;
    }
    match plug::find(kind) {
        None => Some(trf("plugs.missing", &[("name", kind.trim_start_matches(plug::PLUG))])),
        Some(p) => (!p.runs()).then(|| tr(if p.shut { "plugs.sealed" } else { "plugs.unreviewed" }).text.to_string()),
    }
}
/// The same of something of the library ("fx:plug:…"), in words that are there for good.
pub fn blocked(preset: &str) -> Option<&'static str> {
    let kind = preset.split_once(':').map_or(preset, |p| p.1);
    let p = plug::find(kind)?;
    (!p.runs()).then(|| tr(if p.shut { "plugs.sealed" } else { "plugs.unreviewed" }).text)
}
/// Opens the section, at one of them.
pub fn show(s: &mut Session, ui: &mut Ui, key: Option<&str>) {
    s.click(crate::Obj::App, None);
    crate::layout::show(ui, s.page, crate::layout::PanelId::Inspector);
    ui.persist.set_bool("section/app/plugs", true);
    s.win.plugs.focus = true;
    if let Some(k) = key {
        s.win.plugs.open = Some(k.into());
        s.win.plugs.told = None;
        ask(s, ui, json!({"op": "list", "type": k}))
    }
}
fn panel(s: &mut Session, ui: &mut Ui, follow: bool) {
    let title = tr(if follow { "plugs.follow" } else { "plugs.install" }).text.trim_end_matches('…').to_string();
    let o = OpenPanel { title: title.clone(), prompt: title, extensions: vec!["metal".into()], directories: true, files: true, multiple: false, dir: None, choice: None };
    s.win.plugs.panel = Some((follow, ui.plat.open_panel(o)))
}
/// The commands; false when it is none of them.
pub fn run(s: &mut Session, ui: &mut Ui, id: &str) -> bool {
    match id {
        "plugin.install" => panel(s, ui, false),
        "plugin.follow" => panel(s, ui, true),
        "plugin.show" => show(s, ui, None),
        _ => return false,
    }
    true
}
fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}
fn row(v: &Value) -> Row {
    Row {
        key: text(&v["type"]),
        en: text(&v["name"]),
        zh: text(&v["name_zh"]),
        version: text(&v["version"]),
        kind: text(&v["kind"]),
        reviewed: v["reviewed"] == true,
        drawn: v["drawn"] == true,
        shut: v["sealed"] == true && v["why"].as_str().is_some_and(|w| w.contains("is sealed")),
        follows: text(&v["follows"]),
        problem: text(&v["problem"]),
    }
}
/// What the command says of OpenFX.
fn heard(s: &mut Session, ui: &mut Ui, a: &Value, r: std::result::Result<Value, String>) {
    let o = match r {
        Ok(o) => o,
        Err(e) if a["folders"].is_null() && a["op"] == "folders" => return logw!("plugs", "{e}"),
        Err(e) => return s.refused(ui, "openfx", None, &e),
    };
    let list = |v: &Value| v.as_array().into_iter().flatten().map(text).collect::<Vec<_>>();
    let f = &mut s.win.plugs.openfx;
    let was = (std::mem::take(&mut f.all), std::mem::take(&mut f.added), f.new);
    (f.all, f.added, f.new) = (list(&o["folders"]), list(&o["added"]), o["new"].as_array().map_or(0, Vec::len));
    if was != (f.all.clone(), f.added.clone(), f.new) {
        ui.relayout()
    }
    // (who adds a folder wants what is in it)
    if !a["folders"].is_null() && s.win.plugs.openfx.new > 0 {
        look(s, ui)
    }
}
fn look(s: &mut Session, ui: &mut Ui) {
    let label = tr("audio.vst3_scan").text.to_string();
    crate::verbs::media::background(s, ui, &label, "plugin", "openfx", json!({"op": "list"}));
}
/// The folders of OpenFX plug-ins: what it means to add one, those there are, and a look at what is new in them.
fn openfx(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    let line = |ui: &mut Ui, key: &str, l: &str, ink: Color| {
        let w = ui.avail().w - 20.0;
        let h = ui.draw.text.wrap(l, T11, w).height;
        let a = ui.alloc_fill(h + 6.0);
        Label::new(l).wrap(0).color(ink).at(rect(a.x + 10.0, a.y + 3.0, w, h)).show(ui);
        let id = ui.make_id(key);
        ui.node(id, key, a, Role::Text, l, |_| {});
    };
    ui.space(6.0);
    line(ui, "openfx", tr("plugs.ofx").text, t.text_1);
    line(ui, "openfx_why", tr("plugs.ofx_why").text, t.text_2);
    let (all, added, new) = (s.win.plugs.openfx.all.clone(), s.win.plugs.openfx.added.clone(), s.win.plugs.openfx.new);
    let mut gone = None;
    for (i, f) in all.iter().enumerate() {
        ui.scope(("openfx", i), |ui| {
            let a = ui.alloc_fill(ROW);
            let mut b = rect(a.x + 10.0, a.y, a.w - 16.0, a.h);
            let x = b.cut_r(26.0);
            if added.contains(f) && IconButton::new("trash", Caption::keyed("remove", &trf("plugs.ofx_remove", &[("path", f)]))).small().at(x.inset2(1.0, 2.0)).show(ui).clicked {
                gone = Some(f.clone())
            }
            ui.draw.text_elided(b, f, T11, t.text_1, Align::Left, Elide::Middle);
            let id = ui.make_id("row");
            ui.node(id, "row", a, Role::Row, f, |_| {});
        });
    }
    if new > 0 {
        line(ui, "openfx_new", &trf("plugs.ofx_new", &[("n", &new.to_string())]), t.warn)
    }
    let a = ui.alloc_fill(ROW + 8.0);
    let mut b = rect(a.x + 10.0, a.y + 5.0, a.w - 20.0, 22.0);
    for (key, id) in [("plugs.ofx_add", "openfx_add"), ("audio.vst3_scan", "openfx_look")] {
        let w = ui.draw.text.width(tr(key).text, T11).ceil() + 24.0;
        let o = Button::new(Caption::keyed(id, tr(key).text)).small().at(b.cut_l(w)).show(ui);
        b.cut_l(6.0);
        if !o.clicked {
            continue;
        }
        if id == "openfx_look" {
            look(s, ui)
        } else if s.driven {
            s.toast(ui, Toast::new(ToastKind::Warn, tr("plugs.ofx_hand").text));
            s.undone = Some("only the person at this Mac adds folders of OpenFX plug-ins".into())
        } else {
            let title = tr("plugs.ofx_add").text.trim_end_matches('…').to_string();
            let o = OpenPanel { title: title.clone(), prompt: title, extensions: vec![], directories: true, files: false, multiple: false, dir: None, choice: None };
            s.win.plugs.openfx.panel = Some(ui.plat.open_panel(o))
        }
    }
    if let Some(f) = gone {
        let left: Vec<String> = added.into_iter().filter(|x| *x != f).collect();
        ask_of(s, ui, "openfx", json!({"op": "folders", "folders": left}))
    }
}
/// Once per pass: answers of the panel and of the command.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    if let Some(v) = s.win.plugs.openfx.panel.as_ref().and_then(|t| t.poll()) {
        s.win.plugs.openfx.panel = None;
        if let Some(f) = v.first() {
            let mut l = s.win.plugs.openfx.added.clone();
            l.push(f.to_string_lossy().into_owned());
            ask_of(s, ui, "openfx", json!({"op": "folders", "folders": l}))
        }
    }
    if let Some((follow, v)) = s.win.plugs.panel.as_ref().and_then(|t| t.1.poll().map(|v| (t.0, v))) {
        s.win.plugs.panel = None;
        if let Some(f) = v.first() {
            ask(s, ui, json!({"op": "install", "path": f, "follow": follow}))
        }
    }
    let done = std::mem::take(&mut *s.win.plugs.done.lock());
    for (tool, a, r) in done {
        if tool == "openfx" {
            heard(s, ui, &a, r);
            continue;
        }
        let op = a["op"].as_str().unwrap_or("").to_string();
        if op == "review" {
            s.win.plugs.compiling = None;
            ui.relayout()
        }
        let o = match r {
            Ok(o) => o,
            Err(e) if op == "list" => {
                logw!("plugs", "{e}");
                continue;
            }
            Err(e) => {
                s.refused(ui, "fx", None, &e);
                s.win.plugs.told = None;
                s.win.plugs.asked = None;
                continue;
            }
        };
        let called = |s: &Session, k: &str| s.win.plugs.rows.iter().find(|r| r.key == k).map_or(k.trim_start_matches(plug::PLUG).to_string(), |r| r.name().to_string());
        match op.as_str() {
            "list" if a.get("type").is_some() => {
                let m = &o["plugin"];
                let mut lines = vec![format!("{} {} · {}", a["type"].as_str().unwrap_or("").trim_start_matches(plug::PLUG).split('@').next().unwrap_or(""), text(&o["version"]), tr(kind_word(&text(&o["kind"]))).text)];
                let about = pick(m["about"]["en"].as_str().unwrap_or(""), m["about"]["zh"].as_str().unwrap_or("")).to_string();
                let by: Vec<String> = [&o["author"], &o["license"]].iter().map(|v| text(v)).filter(|t| !t.is_empty()).collect();
                lines.extend([about, by.join(" · ")].into_iter().filter(|l| !l.is_empty()));
                let names: Vec<String> = m["params"].as_array().into_iter().flatten().map(|p| pick(p["name"]["en"].as_str().unwrap_or(""), p["name"]["zh"].as_str().unwrap_or("")).to_string()).collect();
                if !names.is_empty() {
                    lines.push(names.join(", "))
                }
                let mut kernels: Vec<String> = vec![];
                for (f, t) in o["kernels"].as_object().into_iter().flatten() {
                    kernels.push(f.clone());
                    kernels.extend(t.as_str().unwrap_or("").lines().map(|l| format!("  {}", l.replace('\t', "    "))))
                }
                if kernels.is_empty() {
                    lines.push(tr("plugs.sealed").text.into())
                }
                let t = Told { key: text(&o["type"]), lines, kernels, hash: text(&o["hash"]) };
                if s.win.plugs.told.as_ref() != Some(&t) {
                    if s.win.plugs.told.as_ref().is_some_and(|x| x.key == t.key && x.hash != t.hash) {
                        s.win.plugs.changed = Some(Instant::now())
                    }
                    s.win.plugs.told = Some(t);
                    ui.relayout()
                }
            }
            "list" => {
                let mut rows: Vec<Row> = o["plug_ins"].as_array().into_iter().flatten().map(row).collect();
                // what asks for something first
                rows.sort_by_key(|r| (r.drawn, r.name().to_lowercase()));
                if rows != s.win.plugs.rows {
                    s.win.plugs.rows = rows;
                    ui.relayout()
                }
            }
            "install" => {
                let r = row(&o);
                s.toast(ui, Toast::new(ToastKind::Ok, trf("plugs.came", &[("name", r.name())])));
                show(s, ui, Some(&r.key));
                s.win.plugs.asked = None;
            }
            "uninstall" => {
                let name = called(s, a["type"].as_str().unwrap_or(""));
                s.toast(ui, Toast::new(ToastKind::Ok, trf("plugs.gone", &[("name", &name)])));
                s.win.plugs.open = None;
                s.win.plugs.asked = None;
                ui.relayout()
            }
            _ => {
                let name = called(s, a["type"].as_str().unwrap_or(""));
                s.toast(ui, Toast::new(ToastKind::Ok, trf("plugs.done", &[("name", &name)])));
                s.win.plugs.asked = None;
                s.win.plugs.password.clear();
                ui.relayout()
            }
        }
    }
}
fn kind_word(k: &str) -> &'static str {
    match k {
        "transition" => "plugs.kind.transition",
        "generator" => "plugs.kind.generator",
        _ => "plugs.kind.effect",
    }
}
/// The section of the application's Inspector.
pub fn section(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    let focus = std::mem::take(&mut s.win.plugs.focus);
    let sec = Section::new(tr("plugs.title")).addr("app/plugs").persist("app/plugs").closed(true).show(ui);
    if focus {
        ui.set_focus(sec.resp.id, true)
    }
    if !sec.open {
        s.win.plugs.asked = None;
        return;
    }
    let now = pn_engine::plug::told();
    if s.win.plugs.asked.is_none_or(|a| a.0 != now || a.1.elapsed().as_secs() >= 2) {
        s.win.plugs.asked = Some((now, Instant::now()));
        ask(s, ui, json!({"op": "list", "text": ""}));
        ask_of(s, ui, "openfx", json!({"op": "folders"}));
        if let Some(k) = s.win.plugs.open.clone() {
            ask(s, ui, json!({"op": "list", "type": k}));
        }
    }
    let rows = s.win.plugs.rows.clone();
    if rows.is_empty() {
        let line = tr("plugs.none").text;
        let w = ui.avail().w - 20.0;
        let h = ui.draw.text.wrap(line, T11, w).height;
        let a = ui.alloc_fill(h + 8.0);
        Label::new(line).wrap(0).color(t.text_3).at(rect(a.x + 10.0, a.y + 4.0, w, h)).show(ui);
    }
    let (mut turn, mut good, mut gone, mut unseal) = (None, None, None, None);
    for (i, r) in rows.iter().enumerate() {
        let name = r.name().to_string();
        let open = s.win.plugs.open.as_deref() == Some(&*r.key);
        let state = r.state();
        let mut note = tr(state).text.to_string();
        if !r.follows.is_empty() {
            note = format!("{note} · {}", trf("plugs.follows", &[("path", file_name(&r.follows))]))
        }
        ui.scope(("plug", i), |ui| {
            let a = ui.alloc_fill(ROW);
            let mut b = rect(a.x + 10.0, a.y, a.w - 16.0, a.h);
            let x = b.cut_r(22.0);
            let label = trf(if open { "plugs.hide" } else { "plugs.show" }, &[("name", &name)]);
            if IconButton::new(if open { "chevron_down" } else { "chevron_right" }, Caption::keyed("turn", &label)).small().at(x.inset2(1.0, 2.0)).show(ui).clicked {
                turn = Some(r.key.clone())
            }
            let id = ui.make_id("row");
            let w = ui.draw.text.width(&note, T11).ceil();
            let n = b.cut_r((w + 8.0).min(b.w * 0.6));
            let ink = if r.drawn && r.problem.is_empty() { t.text_3 } else { t.warn };
            ui.draw.text_elided(n, &note, T11, ink, Align::Right, Elide::End);
            ui.draw.text_elided(b, &name, T11, t.text_1, Align::Left, Elide::End);
            ui.node(id, "row", a, Role::Row, &name, |x| {
                x.value(note.clone());
            });
            if !open {
                return;
            }
            let line = |ui: &mut Ui, k: usize, l: &str, ink: Color| {
                let w = ui.avail().w - 34.0;
                let h = ui.draw.text.wrap(l, T11, w).height;
                let a = ui.alloc_fill(h + 4.0);
                Label::new(l).wrap(0).color(ink).at(rect(a.x + 24.0, a.y + 2.0, w, h)).show(ui);
                let id = ui.make_id(("line", k));
                ui.node(id, ("line", k), a, Role::Text, l, |_| {});
            };
            if !r.problem.is_empty() {
                let said = crate::said::error(&r.problem).unwrap_or(r.problem.clone());
                line(ui, 9999, &said, t.warn)
            }
            let Some(told) = s.win.plugs.told.as_ref().filter(|x| x.key == r.key).cloned() else { return };
            for (k, l) in told.lines.iter().enumerate() {
                line(ui, k, l, t.text_2)
            }
            for (k, l) in told.kernels.iter().take(LINES).enumerate() {
                let a = ui.alloc_fill(15.0);
                let id = ui.make_id(("kernel", k));
                ui.draw.text_elided(rect(a.x + 24.0, a.y, a.w - 34.0, a.h), l, T10, t.text_2, Align::Left, Elide::End);
                ui.node(id, ("kernel", k), a, Role::Text, l, |_| {});
            }
            if told.kernels.len() > LINES {
                line(ui, 9998, &format!("+{}", told.kernels.len() - LINES), t.text_3)
            }
            if !r.reviewed && !r.shut {
                line(ui, 9997, tr("plugs.unseen").text, t.text_2)
            }
            if r.shut {
                let a = ui.alloc_fill(ROW + 6.0);
                let mut b = rect(a.x + 24.0, a.y + 3.0, a.w - 34.0, 22.0);
                let press = b.cut_r(90.0);
                b.cut_r(6.0);
                TextField::new(Caption::keyed("password", tr("plugs.password").text)).placeholder(tr("plugs.password").text).secret().at(b).show(ui, &mut s.win.plugs.password);
                let o = Button::new(Caption::keyed("open", tr("plugs.open").text)).small().at(press).show(ui);
                if o.clicked && !s.win.plugs.password.is_empty() {
                    unseal = Some((r.key.clone(), told.hash.clone()))
                }
            }
            if let Some(c) = s.win.plugs.changed.filter(|c| !r.reviewed && c.elapsed().as_secs_f32() < READ) {
                let a = ui.alloc_fill(ROW + 4.0);
                ui.draw.text_in(rect(a.x + 24.0, a.y, a.w - 34.0, a.h), tr("plugs.changed").text, T11, t.warn, Align::Left);
                ui.repaint_after(READ - c.elapsed().as_secs_f32().min(READ))
            } else {
                let a = ui.alloc_fill(ROW + 4.0);
                let mut b = rect(a.x + 24.0, a.y + 3.0, a.w - 34.0, 22.0);
                if s.win.plugs.compiling.as_deref() == Some(&*r.key) {
                    let w = b.cut_l(120.0);
                    ui.draw.text_in(w, tr("plugs.compiling").text, T11, t.text_2, Align::Left);
                    let id = ui.make_id("compiling");
                    ui.node(id, "compiling", w, Role::Text, tr("plugs.compiling").text, |_| {});
                } else if !r.reviewed && !r.shut {
                    for (key, follow) in [("plugs.good", false), ("plugs.good_follow", true)] {
                        if follow && r.follows.is_empty() {
                            continue;
                        }
                        let w = ui.draw.text.width(tr(key).text, T11).ceil() + 24.0;
                        let o = Button::new(Caption::keyed(if follow { "good_follow" } else { "good" }, tr(key).text)).small().at(b.cut_l(w)).show(ui);
                        b.cut_l(6.0);
                        ui.tooltip(&o, tr(key).text, None, Some(tr(if follow { "plugs.why_follow" } else { "plugs.why" }).text));
                        if o.clicked {
                            good = Some((r.key.clone(), told.hash.clone(), follow))
                        }
                    }
                }
                let label = trf("plugs.remove", &[("name", &name)]);
                if IconButton::new("trash", Caption::keyed("remove", &label)).small().at(b.cut_r(24.0)).show(ui).clicked {
                    gone = Some(r.key.clone())
                }
            }
            ui.space(4.0);
        });
    }
    let a = ui.alloc_fill(ROW + 8.0);
    let mut b = rect(a.x + 10.0, a.y + 5.0, a.w - 20.0, 22.0);
    for (key, id, follow) in [("plugs.install", "install", false), ("plugs.follow", "follow", true)] {
        let w = ui.draw.text.width(tr(key).text, T11).ceil() + 24.0;
        let o = Button::new(Caption::keyed(id, tr(key).text)).small().at(b.cut_l(w)).show(ui);
        b.cut_l(6.0);
        if follow {
            ui.tooltip(&o, tr(key).text, None, Some(tr("plugs.follow_why").text))
        }
        if o.clicked {
            panel(s, ui, follow)
        }
    }
    if let Some(k) = turn {
        let open = s.win.plugs.open.as_deref() == Some(&*k);
        s.win.plugs.told = None;
        s.win.plugs.changed = None;
        s.win.plugs.password.clear();
        s.win.plugs.open = (!open).then(|| k.clone());
        if !open {
            ask(s, ui, json!({"op": "list", "type": k}))
        }
        ui.relayout()
    }
    // whoever operates the window in place of the person is not the person
    let by_hand = |s: &mut Session, ui: &mut Ui| {
        if s.driven {
            s.toast(ui, Toast::new(ToastKind::Warn, tr("plugs.hand").text));
            s.undone = Some("the person at this Mac reviews plug-ins: when an agent uses one, they are asked".into());
        }
        !s.driven
    };
    if let Some((k, hash, follow)) = good
        && by_hand(s, ui)
    {
        // what was read, and nothing that came in its place since
        s.win.plugs.compiling = Some(k.clone());
        ask(s, ui, json!({"op": "review", "type": k, "hash": hash, "follow": follow}))
    }
    if let Some((k, hash)) = unseal
        && by_hand(s, ui)
    {
        // (kept nowhere)
        let p = std::mem::take(&mut s.win.plugs.password);
        ask(s, ui, json!({"op": "review", "type": k, "hash": hash, "password": p}))
    }
    if let Some(k) = gone {
        ask(s, ui, json!({"op": "uninstall", "type": k}))
    }
    if pn_media::ofx::available() {
        openfx(ui, s)
    }
    ui.space(6.0);
}
