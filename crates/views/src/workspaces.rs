//! Workspaces (ui-workspaces): where the panels of every page stand and how large they are, kept by name, loaded, replaced and removed, on this Mac. What was
//! there before one is loaded comes back with one press.
use crate::session::Session;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Map, Value, json};

pub const STRINGS: &[Entry] = &[
    ("workspace.title", "Workspaces", "工作区"),
    ("workspace.name", "Name this layout of the panels", "给当前面板布局起名"),
    ("workspace.load", "Load {name}", "载入 {name}"),
    ("workspace.remove", "Remove {name}", "移除 {name}"),
    ("workspace.kept", "Workspace {name} kept", "已保留工作区 {name}"),
    ("workspace.replaced", "Workspace {name} replaced", "已替换工作区 {name}"),
    ("workspace.loaded", "Workspace {name}", "工作区 {name}"),
    ("workspace.removed", "Workspace {name} removed", "已移除工作区 {name}"),
    ("workspace.now", "In use", "使用中"),
    ("workspace.usual", "Usual", "默认"),
    ("workspace.fast_cut", "Fast cutting", "快剪"),
    ("workspace.vertical", "Vertical pictures", "竖屏"),
];
const KEPT: &str = "workspace/";
/// What a layout is made of: where panels stand, how large they are, which have windows of their own, which pages are shown, and the second window.
const PARTS: [&str; 5] = ["dock/", "split/", "layout/", "timeline/quick", "second."];
/// Those that come with Pounce. As they are chosen they are as they come; nobody's are changed by them.
pub const USUAL: &str = "usual";
pub const FAST_CUT: &str = "fast_cut";
pub const VERTICAL: &str = "vertical";
const BUILT_IN: [(&str, &str); 3] = [(USUAL, "workspace.usual"), (FAST_CUT, "workspace.fast_cut"), (VERTICAL, "workspace.vertical")];
#[derive(Default)]
pub struct Workspaces {
    name: String,
    focus: bool,
    /// What was there before the last one was loaded or removed.
    before: Option<(Map<String, Value>, Option<(String, String)>)>,
}
pub fn names(ui: &Ui) -> Vec<String> {
    let mut v: Vec<String> = ui.persist.keys().filter_map(|k| k.strip_prefix(KEPT)).map(str::to_string).collect();
    v.sort();
    v
}
fn now(ui: &Ui) -> Map<String, Value> {
    ui.persist.keys().filter(|k| PARTS.iter().any(|p| k.starts_with(p))).map(|k| (k.to_string(), json!(ui.persist.get(k).unwrap_or("")))).collect()
}
fn of(ui: &Ui, name: &str) -> Option<Map<String, Value>> {
    serde_json::from_str::<Value>(ui.persist.get(&format!("{KEPT}{name}"))?).ok()?.as_object().cloned()
}
fn put(ui: &mut Ui, v: &Map<String, Value>) {
    for p in PARTS {
        ui.persist.remove_prefix(p)
    }
    for (k, x) in v.iter().filter(|(k, _)| PARTS.iter().any(|p| k.starts_with(p))) {
        ui.persist.set(k, x.as_str().unwrap_or(""))
    }
    ui.relayout()
}
pub fn save(s: &mut Session, ui: &mut Ui, name: &str) {
    let there = of(ui, name).is_some();
    let v = Value::Object(now(ui)).to_string();
    ui.persist.set(&format!("{KEPT}{name}"), v);
    s.toast(ui, Toast::new(ToastKind::Ok, trf(if there { "workspace.replaced" } else { "workspace.kept" }, &[("name", name)])))
}
/// One by its name: one that was kept, else one that comes with Pounce. False: there is none.
pub fn load(s: &mut Session, ui: &mut Ui, name: &str) -> bool {
    let before = now(ui);
    let called = match (of(ui, name), BUILT_IN.iter().find(|b| b.0 == name)) {
        (Some(v), _) => {
            put(ui, &v);
            name.to_string()
        }
        (None, Some(b)) => {
            built_in(s, ui, b.0);
            tr(b.1).text.to_string()
        }
        (None, None) => return false,
    };
    settled(s, ui);
    s.win.workspaces.before = Some((before, None));
    let undo = ui.cmds.get("workspace.back").map_or("", |d| d.name());
    s.toast(ui, Toast::new(ToastKind::Ok, trf("workspace.loaded", &[("name", &called)])).action(undo, "workspace.back"));
    true
}
/// What is not read from the layout in every pass follows it.
fn settled(s: &mut Session, ui: &mut Ui) {
    s.win.max = None;
    let second = ui.persist.bool("second.open") == Some(true);
    if second != s.win.second.is_some() {
        crate::displays::set_second(ui, s, second)
    }
    if crate::layout::page_hidden(ui, s.page) {
        if let Some(p) = crate::session::PAGES.into_iter().find(|p| !crate::layout::page_hidden(ui, *p)) {
            crate::verbs::view::go_page(s, ui, p)
        }
    }
}
fn built_in(s: &mut Session, ui: &mut Ui, id: &str) {
    use crate::layout::{self, PanelId};
    match id {
        USUAL => put(ui, &Map::new()),
        // the whole film and the part that is worked on, the strip with what is changed most; the Inspector gives its room to the picture
        FAST_CUT => {
            crate::verbs::view::go_page(s, ui, crate::session::Page::Edit);
            ui.persist.set_bool("timeline/quick", true);
            layout::show(ui, crate::session::Page::Edit, PanelId::Timeline);
            layout::show(ui, crate::session::Page::Edit, PanelId::Browser);
            layout::hide(ui, crate::session::Page::Edit, PanelId::Inspector)
        }
        _ => ui.persist.set_bool("layout/vertical", true),
    }
    ui.relayout()
}
/// Names that `load` knows: the ones that were kept, and those that come with Pounce.
pub fn known(ui: &Ui) -> Vec<String> {
    let mut v = names(ui);
    v.extend(BUILT_IN.iter().map(|b| b.0.to_string()).filter(|b| !v.contains(b)).collect::<Vec<_>>());
    v
}
/// The one whose layout is the layout now.
pub fn used(ui: &Ui) -> Option<String> {
    let same = now(ui);
    names(ui).into_iter().find(|n| of(ui, n).is_some_and(|v| v == same))
}
/// Takes one that was kept away; it comes back with `workspace.back`.
pub fn remove(s: &mut Session, ui: &mut Ui, n: &str) -> bool {
    let k = format!("{KEPT}{n}");
    let Some(text) = ui.persist.get(&k).map(str::to_string) else { return false };
    ui.persist.remove(&k);
    s.win.workspaces.before = Some((Map::new(), Some((n.to_string(), text))));
    let undo = ui.cmds.get("workspace.back").map_or("", |d| d.name());
    s.toast(ui, Toast::new(ToastKind::Ok, trf("workspace.removed", &[("name", n)])).action(undo, "workspace.back"));
    ui.relayout();
    true
}
/// The commands; false when it is none of them.
pub fn run(s: &mut Session, ui: &mut Ui, id: &str) -> bool {
    match id {
        "workspace.save" => {
            s.click(crate::Obj::App, None);
            crate::layout::show(ui, s.page, crate::layout::PanelId::Inspector);
            ui.persist.set_bool("section/app/workspaces", true);
            s.win.workspaces.focus = true
        }
        "workspace.back" => {
            if let Some((v, removed)) = s.win.workspaces.before.take() {
                match removed {
                    Some((name, text)) => ui.persist.set(&format!("{KEPT}{name}"), text),
                    None => {
                        put(ui, &v);
                        settled(s, ui)
                    }
                }
                ui.relayout()
            }
        }
        _ => return false,
    }
    true
}
/// The section of the application's Inspector.
pub fn section(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    if !Section::new(tr("workspace.title")).addr("app/workspaces").persist("app/workspaces").closed(true).show(ui).open {
        return;
    }
    let field = ui.alloc_fill(32.0);
    let enter = ui.input.peek_key().is_some_and(|k| k.key == Key::Enter);
    let mut name = std::mem::take(&mut s.win.workspaces.name);
    let f = TextField::new(Caption::keyed("workspace-name", tr("workspace.name").text)).placeholder(tr("workspace.name").text).at(field.inset2(10.0, 5.0)).show(ui, &mut name);
    if std::mem::take(&mut s.win.workspaces.focus) {
        ui.set_focus(f.id, true);
        ui.reveal(field)
    }
    if f.ended && enter && !name.trim().is_empty() {
        save(s, ui, &name.trim().replace('/', "∕"));
        name.clear()
    }
    s.win.workspaces.name = name;
    // those that come with Pounce, in one line
    let mut line = ui.alloc_fill(28.0).inset2(10.0, 3.0);
    for (id, name) in BUILT_IN {
        let w = (ui.draw.text.width(tr(name).text, T11.weight(500)) + 24.0).min(line.w);
        let b = line.cut_l(w);
        line.cut_l(6.0);
        if w > 30.0 && Button::new(Caption::keyed(id, tr(name).text)).ghost().at(b).show(ui).clicked {
            load(s, ui, id);
        }
    }
    let same = now(ui);
    for n in names(ui) {
        let r = ui.alloc_fill(24.0);
        let id = ui.make_id(("workspace", &*n));
        let o = ui.interact(r, id, Sense::CLICK);
        let lit = ui.row_fill(r, false, o.hovered, false);
        ui.draw.icon(rect(r.x + 10.0, r.y, 14.0, r.h), "layout", 14.0, t.promote_if(t.text_3, lit));
        let mut b = rect(r.x + 30.0, r.y, r.w - 36.0, r.h);
        let gone = trf("workspace.remove", &[("name", &n)]);
        let x = b.cut_r(22.0);
        if IconButton::new("trash", Caption::keyed("workspace-remove", &gone)).at(x).show(ui).clicked {
            remove(s, ui, &n);
            continue;
        }
        let go = trf("workspace.load", &[("name", &n)]);
        let x = b.cut_r(22.0);
        if IconButton::new("check", Caption::keyed("workspace-load", &go)).at(x).show(ui).clicked || o.double_clicked {
            load(s, ui, &n);
        }
        let used = of(ui, &n).is_some_and(|v| v == same);
        if used {
            let x = b.cut_r(72.0);
            ui.draw.text_in(x, tr("workspace.now").text, T11, t.promote_if(t.text_3, lit), Align::Right);
        }
        ui.draw.text_elided(b, &n, T11, t.promote_if(t.text_1, lit), Align::Left, Elide::End);
        ui.node(id, ("workspace", &*n), r, Role::Row, &n, |x| {
            x.value(if used { tr("workspace.now").text } else { "" }.to_string());
        });
    }
    ui.space(6.0);
}
