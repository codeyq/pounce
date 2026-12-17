//! The menu of a control that is nothing else (G-24): a button, a tab, a list to choose from, a field, a handle. What belongs to a parameter has the menu of
//! the parameter, what runs a command has the command in its menu, with its key and, when it cannot be used now, the reason.
use crate::session::Session;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;

pub const STRINGS: &[Entry] = &[
    ("control.press", "Press", "按下"),
    ("control.button", "Button", "按钮"),
    ("control.toggle", "Switch", "开关"),
    ("control.tab", "Tab", "标签页"),
    ("control.slider", "Slider", "滑块"),
    ("control.field", "Field", "输入框"),
    ("control.list", "List", "列表"),
    ("control.divider", "Divider", "分隔线"),
    ("control.handle", "Handle", "控制点"),
    ("control.meter", "Meter", "电平表"),
    ("control.ruler", "Ruler", "标尺"),
    ("control.row", "Row", "行"),
    ("control.area", "Area", "区域"),
];
#[derive(Clone)]
struct Asked(Node);
fn menu_id() -> Id {
    Id::new("control.menu")
}
pub(crate) fn kind(r: Role) -> &'static str {
    tr(match r {
        Role::Button | Role::Link => "control.button",
        Role::Toggle | Role::Checkbox | Role::Radio | Role::Switch => "control.toggle",
        Role::Tab => "control.tab",
        Role::Slider | Role::Knob | Role::Fader | Role::Wheel | Role::Color => "control.slider",
        Role::Field | Role::TextArea | Role::Number | Role::Timecode => "control.field",
        Role::Dropdown => "control.list",
        Role::Splitter => "control.divider",
        Role::Key | Role::Node => "control.handle",
        Role::Meter => "control.meter",
        Role::Ruler => "control.ruler",
        Role::Row | Role::TreeItem | Role::GridItem | Role::Header => "control.row",
        _ => "control.area",
    })
    .text
}
fn pressed(r: Role) -> bool {
    matches!(r, Role::Button | Role::Link | Role::Toggle | Role::Checkbox | Role::Radio | Role::Switch | Role::Tab | Role::Dropdown | Role::Header)
}
/// Once everything of a pass is drawn.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    let id = menu_id();
    if let Some(n) = ui.control_asked().filter(|n| n.win == pn_ui::core::WindowId::MAIN) {
        if s.param(&n.addr).is_some() {
            s.choose(&n.addr);
            ui.choose_subject(&n.addr);
        }
        ui.open_control_menu(id, &n);
        *ui.state::<Option<Asked>>(id) = Some(Asked(n));
    }
    if !ui.popup_open(id) {
        return;
    }
    let Some(Asked(n)) = ui.state::<Option<Asked>>(id).clone() else { return };
    // a handle of a parameter, a value of it somewhere else: the menu that the parameter has
    if let Some((mut params, i)) = s.param(&n.addr) {
        let acts = {
            let (d, v) = (params.desc(i), params.value(i));
            match ui.param_menu_at(id, &d, &v, &n.addr) {
                Some(x) => ui.verb_of_param(&x, &d, &v, &n.addr),
                None => vec![],
            }
        };
        for a in acts {
            params.act(i, a);
        }
        params.apply(ui, s);
        return;
    }
    let why = if n.reason.is_empty() { ui.cmds.reason(&n.command).unwrap_or_default().to_string() } else { n.reason.clone() };
    let name = if n.label.is_empty() { n.path.rsplit('/').next().unwrap_or("").to_string() } else { n.label.clone() };
    // (by the names of the commands, and of this control: theirs are about what is selected)
    let said = |id: &str| ui.cmds.label(id);
    let (words, address, explain) = (["object.cut", "object.copy", "object.paste", "selection.all"].map(|c| (c, said(c))), said("object.address"), said("object.why"));
    let head = format!("{}/open", n.path);
    let section = n.role == Role::Group && ui.tree().nodes.iter().any(|x| x.path == head);
    let what = if section { tr("inspector.section").text } else { kind(n.role) };
    let chosen = ui.context_menu_at(id, || {
        let mut m = Menu::new();
        if matches!(n.role, Role::Field | Role::TextArea) {
            for (c, text) in &words {
                m = m.item(&format!("control.{c}"), text.clone());
            }
        } else if !n.command.is_empty() {
            m = m.cmd(&n.command);
        } else if pressed(n.role) {
            m = m.item("control.press", tr("control.press").text).unavailable((!why.is_empty()).then_some(why.as_str()));
        }
        let mut m = Menu::object(what, &name, &n.path, &|_| Err(String::new()), m);
        m.items.retain(|x| !matches!(&*x.id, "object.why" | "object.address" | "app.palette"));
        // what is there and can be used has nothing to explain
        if !why.is_empty() || !n.desc.is_empty() {
            m = m.item("control.why", explain.clone()).icon("info");
        }
        m.item("control.address", address.clone()).icon("mcp").cmd("app.palette")
    });
    let cmd = Mods::CMD;
    let key = |ui: &mut Ui, k: Key| {
        ui.set_focus(n.id, false);
        ui.type_next(cmd, k);
    };
    match chosen.as_deref() {
        Some("control.press") => ui.press_next(n.id),
        Some("control.object.cut") => key(ui, Key::Char('x')),
        Some("control.object.copy") => key(ui, Key::Char('c')),
        Some("control.object.paste") => key(ui, Key::Char('v')),
        Some("control.selection.all") => key(ui, Key::Char('a')),
        Some("control.why") => s.toast(ui, Toast::new(ToastKind::Info, if why.is_empty() { n.desc.clone() } else { why })),
        Some("control.address") => ui.plat.set_clipboard_text(&n.path),
        _ => {}
    }
}
