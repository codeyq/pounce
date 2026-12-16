//! Keyboard overview (⌘/: held it peeks, tapped it stays) and the shortcut editor in the application's Inspector (7.2). One key is one command
//! everywhere (G-14); the picture of the keyboard is drawn from the same registry the keys run.
use crate::prefs::Prefs;
use crate::registry;
use crate::session::Session;
use crate::win;
use pn_base::{Rect, rect, vec2};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};

pub const STRINGS: &[Entry] = &[
    ("shortcuts.title", "Shortcuts", "快捷键"),
    ("keys.search", "Search commands and keys", "搜索命令和按键"),
    ("keys.press", "Press the new shortcut · ⌫ removes it · Esc cancels", "按下新的快捷键 · ⌫ 移除 · Esc 取消"),
    ("keys.taken", "Used by {name} · press again to take it over", "已用于 {name} · 再按一次以接管"),
    ("keys.reserved", "{key} belongs to the system", "{key} 由系统使用"),
    ("keys.load", "Load", "载入"),
    ("keys.save", "Save", "存储"),
    ("keys.reset", "Reset", "重置"),
    ("keys.reset_all", "Reset all", "全部重置"),
    ("keys.none", "No shortcut", "没有快捷键"),
    ("keys.legend", "Hold ⇧ ⌥ ⌃ ⌘ to see their keys", "按住 ⇧ ⌥ ⌃ ⌘ 查看对应按键"),
    ("keys.change", "Change the shortcut", "更改快捷键"),
    ("keys.lost", "Shortcuts loaded · {names} lost theirs", "快捷键已载入 · {names} 失去了原有按键"),
    ("keys.gave", "{names} lost theirs", "{names} 失去了原有按键"),
    ("keys.of_profile", "{what}, a key of the profile {profile}", "{what}，控制方案“{profile}”的按键"),
];
/// State of the keyboard overview.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Overlay {
    #[default]
    Off,
    Peek,
    Kept,
}
#[derive(Default)]
pub struct Keyboard {
    /// The tree was recorded before the overview opened.
    was: Option<bool>,
}
/// "cmd+shift+z" as `Shortcut::parse` reads it.
pub fn key_text(s: &Shortcut) -> String {
    let mut o = String::new();
    for (m, n) in [(Mods::CTRL, "ctrl"), (Mods::ALT, "alt"), (Mods::SHIFT, "shift"), (Mods::CMD, "cmd")] {
        if s.mods.has(m) {
            o.push_str(n);
            o.push('+');
        }
    }
    o.push_str(&match s.key {
        Key::Char('+') => "plus".into(),
        Key::Char('-') => "minus".into(),
        Key::Char(c) => c.to_string(),
        Key::F(n) => format!("f{n}"),
        k => format!("{k:?}").to_lowercase(),
    });
    o
}
/// The user's keys over the delivered ones.
pub fn apply_keys(ui: &mut Ui, p: &Prefs) {
    for d in registry::CMDS {
        match p.keys.get(d.id) {
            Some(k) => ui.cmds.bind(d.id, k.iter().filter_map(|k| Shortcut::parse(k)).collect()),
            None => ui.cmds.bind_default(d.id),
        }
    }
}
/// Keys the system keeps for itself, or that the menu bar does first: they never come to the window (the same that no profile of controls has).
pub fn reserved(s: &Shortcut) -> bool {
    pn_commands::control::keys::RESERVED.contains(&key_text(s).as_str())
}
/// The same, as the toolkit holds the keymap to them.
pub fn never() -> Vec<Shortcut> {
    pn_commands::control::keys::RESERVED.iter().filter_map(|k| Shortcut::parse(k)).collect()
}
/// Gives a command its keys and takes them from whoever had them; None: those it comes with. (The person saw who has them: `record`.)
fn give(s: &Session, ui: &Ui, id: &str, keys: Option<Vec<Shortcut>>) {
    let k = keys.map(|k| k.iter().map(key_text).collect::<Vec<_>>());
    crate::settings_presets::ask(s, ui, json!({"op": "keymap_set", "values": {id: k}, "take": true}))
}
/// What the command says of keys that were changed here.
pub fn answer(s: &mut Session, ui: &mut Ui, a: &Value, o: &Value) {
    let name = |id: &Value| ui.cmds.get(id.as_str().unwrap_or("")).map_or("", |d| d.name()).to_string();
    let mut lost: Vec<String> = o["lost"].as_array().into_iter().flatten().map(|x| name(&x["command"])).collect();
    lost.dedup();
    let names = lost.join(pn_ui::i18n::pick(", ", "、"));
    // (who loses a key that was pressed is said before it is taken)
    let said = match a["op"].as_str().unwrap_or("") {
        "keymap_import" => Some("keys.lost"),
        "keymap_set" if a["values"].as_object().is_some_and(|v| v.values().all(Value::is_null)) => Some("keys.gave"),
        _ => None,
    };
    if let Some(k) = said.filter(|_| !lost.is_empty()) {
        s.toast(ui, Toast::new(ToastKind::Info, trf(k, &[("names", &names)])));
    }
}
// ------------------------------------------------------------------ editor
/// Section Shortcuts of the application's Inspector.
pub fn section(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    let o = Section::new(tr("shortcuts.title")).addr("app/shortcuts").persist("app/shortcuts").closed(true).modified(!s.prefs.keys.is_empty()).show(ui);
    if o.reset {
        crate::settings_presets::ask(s, ui, json!({"op": "keymap_preset", "name": "pounce"}))
    }
    if !o.open {
        return;
    }
    let id = ui.make_id("shortcuts");
    let mut find = ui.remove_state::<String>(id).unwrap_or_default();
    ui.space(6.0);
    ui.row(22.0, |ui| {
        ui.space(10.0);
        ui.right(|ui| {
            ui.space(10.0);
            if Button::new(tr("keys.save")).ghost().small().show(ui).clicked {
                let t = ui.plat.save_panel(SavePanel {
                    name: "Pounce shortcuts.json".into(),
                    extensions: vec!["json".into()],
                    ..Default::default()
                });
                s.win.panels.push(win::Panel::KeysSave(t));
            }
            if Button::new(tr("keys.load")).ghost().small().show(ui).clicked {
                let t = ui.plat.open_panel(OpenPanel::file().types(&["json"]));
                s.win.panels.push(win::Panel::KeysLoad(t));
            }
        });
        SearchField::new(Caption::keyed("find", tr("keys.search").text)).placeholder(tr("keys.search").text).fill().show(ui, &mut find);
    });
    ui.space(4.0);
    let q = find.to_lowercase();
    let mut list: Vec<&'static str> = vec![];
    for d in registry::CMDS {
        if crate::keymap::found(d, ui.cmds.shortcuts(d.id), &q) {
            list.push(d.id);
        }
    }
    let area = ui.alloc_fill(264.0);
    ui.draw.rect(area, t.bg_void);
    VirtualList::new("list", list.len(), 24.0).show(ui, area, |ui, i, r| row(s, ui, list[i], r));
    ui.space(6.0);
    *ui.state::<String>(id) = find;
    record(s, ui);
}
fn row(s: &mut Session, ui: &mut Ui, cmd: &'static str, r: Rect) {
    let t = ui.theme;
    let id = ui.make_id(cmd);
    let o = ui.press_row("keys", r, id);
    let on = s.win.record.as_deref() == Some(cmd);
    let lit = ui.row_fill(r, on, o.hovered, false);
    let d = ui.cmds.get(cmd).copied();
    let name = d.map_or(cmd, |d| d.name());
    if let Some(d) = d.filter(|d| !d.icon.is_empty()) {
        ui.draw.icon(rect(r.x + 10.0, r.y, 14.0, r.h), d.icon, 14.0, t.promote_if(t.text_3, lit));
    }
    let mut c = rect(r.x + 32.0, r.y, r.w - 40.0, r.h);
    if s.prefs.keys.contains_key(cmd) {
        let b = c.cut_r(20.0);
        let mid = id.child("modified");
        let m = ui.interact(b, mid, Sense::PART);
        ui.draw.circle(vec2(b.cx(), b.cy()), if m.hovered { 2.5 } else { 2.0 }, if m.hovered { t.text_1 } else { t.text_2 });
        ui.tooltip(&m, tr("keys.reset").text, None, None);
        ui.node(mid, (cmd, "reset"), b, Role::Button, tr("keys.reset").text, |_| {});
        if m.clicked {
            give(s, ui, cmd, None)
        }
    }
    let mut prompt = None;
    if on {
        let text = match ui.state_ref::<Pending>(Id::new("keys-pending")).and_then(|p| p.0) {
            Some(k) => {
                let other = ui.cmds.lookup(k).map(|d| d.name()).unwrap_or("");
                let w = trf("keys.taken", &[("name", other)]);
                format!("{} · {w}", k.label())
            }
            None => tr("keys.press").text.to_string(),
        };
        ui.draw.text_elided(c, &text, T11, t.accent, Align::Right, Elide::End);
        prompt = Some(text);
    } else {
        let keys: Vec<Shortcut> = ui.cmds.shortcuts(cmd).to_vec();
        for k in keys.iter().rev() {
            let w = ui.draw_shortcut(c, k);
            c.cut_r(w + 8.0);
        }
        ui.draw.text_elided(c, name, T11, t.promote_if(t.text_1, lit), Align::Left, Elide::End);
    }
    let v = ui.cmds.shortcuts(cmd).iter().map(|k| k.label()).collect::<Vec<_>>().join(", ");
    ui.node(id, cmd, r, Role::Row, name, |n| {
        // (while it is recorded: what is asked for, or who has the key)
        n.value(prompt.unwrap_or_else(|| if v.is_empty() { tr("keys.none").text.to_string() } else { v.clone() })).flag(Flags::SELECTED, on);
        n.command = cmd.into();
    });
    ui.tooltip(&o, name, None, Some(tr("keys.change").text));
    if o.clicked {
        s.win.record = if on { None } else { Some(cmd.into()) };
        ui.remove_state::<Pending>(Id::new("keys-pending"));
        ui.set_focus(Id::NONE, false);
        ui.relayout();
    }
}
/// A shortcut that another command has, waiting for the second press.
#[derive(Default)]
struct Pending(Option<Shortcut>);
/// The next key belongs to the command being edited.
fn record(s: &mut Session, ui: &mut Ui) {
    let Some(cmd) = s.win.record.clone() else { return };
    if ui.editing_text() {
        s.win.record = None;
        return;
    }
    let Some(k) = ui.input.peek_key() else { return };
    ui.input.take(k.mods, k.key);
    let key = Shortcut { mods: k.mods, key: k.key };
    let pid = Id::new("keys-pending");
    ui.relayout();
    match k.key {
        Key::Escape => s.win.record = None,
        Key::Backspace | Key::Delete if k.mods.is_empty() => {
            s.win.record = None;
            give(s, ui, &cmd, Some(vec![]));
        }
        _ if reserved(&key) => {
            let h = trf("keys.reserved", &[("key", &key.label())]);
            // (it stays until something else is pressed: a hint is gone with the next frame)
            ui.say(&h);
            return;
        }
        _ => {
            let other = ui.cmds.lookup(key).map(|d| d.id).filter(|o| *o != cmd);
            let again = ui.state_ref::<Pending>(pid).and_then(|p| p.0) == Some(key);
            if other.is_some() && !again {
                ui.state::<Pending>(pid).0 = Some(key);
                return;
            }
            s.win.record = None;
            give(s, ui, &cmd, Some(vec![key]));
        }
    }
    ui.remove_state::<Pending>(pid);
}
// ------------------------------------------------------------------ overview
const ROWS: [&[(&str, f32)]; 6] = [
    &[
        ("escape", 1.0),
        ("", 0.5),
        ("f1", 1.0),
        ("f2", 1.0),
        ("f3", 1.0),
        ("f4", 1.0),
        ("f5", 1.0),
        ("f6", 1.0),
        ("f7", 1.0),
        ("f8", 1.0),
        ("f9", 1.0),
        ("f10", 1.0),
        ("f11", 1.0),
        ("f12", 1.0),
        ("", 1.5),
        ("home", 1.0),
    ],
    &[
        ("`", 1.0),
        ("1", 1.0),
        ("2", 1.0),
        ("3", 1.0),
        ("4", 1.0),
        ("5", 1.0),
        ("6", 1.0),
        ("7", 1.0),
        ("8", 1.0),
        ("9", 1.0),
        ("0", 1.0),
        ("minus", 1.0),
        ("=", 1.0),
        ("backspace", 1.5),
        ("", 0.5),
        ("end", 1.0),
    ],
    &[
        ("tab", 1.5),
        ("q", 1.0),
        ("w", 1.0),
        ("e", 1.0),
        ("r", 1.0),
        ("t", 1.0),
        ("y", 1.0),
        ("u", 1.0),
        ("i", 1.0),
        ("o", 1.0),
        ("p", 1.0),
        ("[", 1.0),
        ("]", 1.0),
        ("\\", 1.0),
        ("", 1.5),
    ],
    &[
        ("", 1.75),
        ("a", 1.0),
        ("s", 1.0),
        ("d", 1.0),
        ("f", 1.0),
        ("g", 1.0),
        ("h", 1.0),
        ("j", 1.0),
        ("k", 1.0),
        ("l", 1.0),
        (";", 1.0),
        ("'", 1.0),
        ("enter", 1.75),
        ("", 1.5),
    ],
    &[
        ("", 2.25),
        ("z", 1.0),
        ("x", 1.0),
        ("c", 1.0),
        ("v", 1.0),
        ("b", 1.0),
        ("n", 1.0),
        ("m", 1.0),
        (",", 1.0),
        (".", 1.0),
        ("/", 1.0),
        ("", 1.25),
        ("up", 1.0),
        ("", 2.0),
    ],
    &[("", 3.75), ("space", 5.5), ("", 2.25), ("left", 1.0), ("down", 1.0), ("right", 1.0), ("", 1.5)],
];
/// Names and shortcuts of everything on screen, and the keyboard with the commands of the modifiers being held.
pub fn overlay(k: &mut Keyboard, s: &mut Session, ui: &mut Ui) {
    if s.win.keys == Overlay::Off {
        if k.was.take() == Some(false) {
            ui.set_recording(false);
        }
        return;
    }
    if k.was.is_none() {
        k.was = Some(!ui.tree().nodes.is_empty());
        ui.set_recording(true);
        ui.relayout();
    }
    let t = ui.theme;
    let screen = ui.screen();
    let unit = ((screen.w - 96.0) / 16.0).clamp(44.0, 68.0);
    let h = 34.0f32;
    let (w, kh) = (unit * 16.0, h * 6.0 + 36.0);
    let card = rect(((screen.w - w) * 0.5 - 12.0).round(), (screen.b() - dim::BOTTOM - kh - 24.0).round(), w + 24.0, kh + 12.0);
    // what is on screen, before the card covers it
    let mut tags: Vec<(Rect, String, Option<Shortcut>)> = vec![];
    for n in &ui.tree().nodes {
        if !n.icon_only || n.visible.is_empty() || n.label.is_empty() || n.visible.overlaps(&card) {
            continue;
        }
        // the bars of the window, the transport and the edit bar; heads and lanes would be covered by their own names
        if !["top/", "bottom/", "transport/", "editbar/"].iter().any(|p| n.path.starts_with(p) || n.path.contains(&format!("/{p}"))) {
            continue;
        }
        let key = (!n.command.is_empty()).then(|| ui.cmds.shortcut(&n.command)).flatten();
        tags.push((n.visible, n.label.clone(), key));
    }
    let mods = ui.mods();
    ui.overlay(|ui| {
        let mut taken: Vec<Rect> = vec![card];
        for (at, name, key) in &tags {
            let text = match key {
                Some(k) => format!("{name}  {}", k.label()),
                None => name.clone(),
            };
            let tw = ui.draw.text.width(&text, T10).ceil() + 8.0;
            let up = at.y > screen.h * 0.5;
            let x = (at.cx() - tw * 0.5).clamp(2.0, (screen.w - tw - 2.0).max(2.0));
            let mut r = rect(x, if up { at.y - 17.0 } else { at.b() + 2.0 }, tw, 15.0);
            let step = if up { -16.0 } else { 16.0 };
            let mut tries = 0;
            while taken.iter().any(|o| o.overlaps(&r)) && tries < 9 {
                r.y += step;
                tries += 1;
            }
            if tries == 9 || r.y < 0.0 || r.b() > screen.h {
                continue;
            }
            taken.push(r);
            ui.draw.line(
                vec2(at.cx(), if up { at.y } else { at.b() }),
                vec2(at.cx().clamp(r.x + 2.0, r.r() - 2.0), if up { r.b() } else { r.y }),
                1.0,
                t.text_4,
            );
            ui.draw.rrect(r, R2, t.bg_popover);
            ui.draw.text_in(r, &text, T10, t.text_1, Align::Center);
        }
        // the keyboard
        ui.draw.shadow(card, R10, &E2, false);
        let hair = ui.draw.hair();
        ui.draw.boxed(card, &BoxStyle::new(t.bg_popover).radius(R10).border(hair, t.line_firm));
        let mut y = card.y + 10.0;
        for row in ROWS {
            let mut x = card.x + 12.0;
            for (name, u) in row {
                let b = rect(x + 1.0, y + 1.0, unit * u - 2.0, h - 2.0);
                x += unit * u;
                let Some(key) = Key::parse(name).filter(|_| !name.is_empty()) else { continue };
                // what a profile of controls has the key for on this page, before the keymap (hw-hid)
                let profile = ui.device_key(Shortcut { mods, key });
                let cmd = ui.cmds.lookup(Shortcut { mods, key }).map(|d| (d.name(), d.id));
                ui.draw.rrect(b, R3, if cmd.is_some() || profile.is_some() { t.bg_sel_dim } else { t.bg_header });
                ui.draw.text_in(
                    rect(b.x + 4.0, b.y + 1.0, b.w - 8.0, 13.0),
                    &key.symbol(),
                    T10,
                    if cmd.is_some() || profile.is_some() { t.text_2 } else { t.text_4 },
                    Align::Left,
                );
                if let Some(d) = profile {
                    ui.draw.text_elided(rect(b.x + 4.0, b.y + 15.0, b.w - 8.0, 14.0), &d.does, T10, t.accent, Align::Left, Elide::End);
                    let shown = trf("keys.of_profile", &[("what", &d.does), ("profile", &d.profile)]);
                    ui.node(Id::new(("key", *name)), ("key", *name), b, Role::Text, &shown, |_| {});
                } else if let Some((n, id)) = cmd {
                    ui.draw.text_elided(rect(b.x + 4.0, b.y + 15.0, b.w - 8.0, 14.0), n, T10, t.text_1, Align::Left, Elide::End);
                    let shown = n.to_string();
                    ui.node(Id::new(("key", *name)), ("key", *name), b, Role::Text, &shown, |nd| nd.command = id.into());
                }
            }
            y += h;
        }
        let keys: String = [(Mods::CTRL, "⌃"), (Mods::ALT, "⌥"), (Mods::SHIFT, "⇧"), (Mods::CMD, "⌘")]
            .iter()
            .filter(|m| mods.has(m.0))
            .map(|m| m.1)
            .collect();
        let legend = if keys.is_empty() { tr("keys.legend").text.to_string() } else { keys };
        ui.draw.text_in(rect(card.x + 12.0, y + 2.0, card.w - 24.0, 20.0), &legend, T11, t.text_3, Align::Left);
        ui.node(Id::new("keys-card"), "shortcuts", card, Role::Dialog, &ui.cmds.label("app.shortcuts"), |_| {});
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shortcuts_round_trip() {
        for d in registry::CMDS {
            for k in d.keys.split(", ").filter(|k| !k.is_empty()) {
                let s = Shortcut::parse(k).unwrap_or_else(|| panic!("{}: {k}", d.id));
                assert_eq!(Shortcut::parse(&key_text(&s)), Some(s), "{k}");
                assert!(!reserved(&s), "{}: {k} is reserved by macOS", d.id);
            }
        }
        assert_eq!(never().len(), pn_commands::control::keys::RESERVED.len(), "a key that never comes cannot be read");
        assert!(never().iter().all(reserved));
    }
    /// The keys of the menu bar's own items (Hide, Hide Others, Quit, Minimize) never come to the window: each is one of those that no profile has.
    #[test]
    fn the_keys_of_the_menu_bar_never_come_to_the_window() {
        fn roles(m: &pn_ui::widgets::Menu, out: &mut Vec<pn_ui::widgets::MenuRole>) {
            for i in &m.items {
                out.extend(i.role);
                if let Some(s) = &i.sub {
                    roles(s, out)
                }
            }
        }
        let mut all = vec![];
        for m in crate::menus::bar(&[]) {
            roles(&m, &mut all)
        }
        assert!(all.contains(&pn_ui::widgets::MenuRole::HideOthers), "{all:?}");
        for r in all {
            if let Some(k) = r.key() {
                assert!(pn_commands::control::keys::RESERVED.contains(&k), "{r:?}: {k} is done by the menu bar, and is no key that never comes to the window");
                assert_eq!(Shortcut::parse(k).map(|s| key_text(&s)).as_deref(), Some(k), "written as the keymap writes it");
            }
        }
    }
}
