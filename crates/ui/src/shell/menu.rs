//! Native menu bar from the application's table; names, shortcuts and states come from the command registry.
#![allow(unsafe_code)]
use super::app::{self, g};
use super::frame;
use crate::core::{Key, Mods, Shortcut};
use crate::widgets::{Menu, MenuItem, MenuKind, MenuRole};
use objc2::rc::Retained;
use objc2::runtime::{ProtocolObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::*;
use objc2_foundation::*;

#[derive(Default)]
pub(super) struct MenuState {
    /// Command of every item, by tag - 1.
    ids: Vec<String>,
    dirty: bool,
}
pub(super) fn command_of(tag: isize) -> Option<String> {
    g(|s| s.menu.borrow().ids.get((tag - 1).max(0) as usize).cloned()).filter(|_| tag > 0)
}
pub(super) fn invalidate() {
    g(|s| s.menu.borrow_mut().dirty = true);
}
pub(super) fn rebuild_if_needed() {
    if g(|s| std::mem::take(&mut s.menu.borrow_mut().dirty)) {
        if let Some(m) = MainThreadMarker::new() {
            build(m);
        }
    }
}
fn title_of(i: &MenuItem) -> String {
    if !i.text.is_empty() {
        return i.text.clone();
    }
    frame::with_core(|c| c.ui.cmds.label(&i.id)).unwrap_or_else(|| i.id.clone())
}
/// The application's table, or the least a menu bar needs.
fn table() -> Option<Vec<Menu>> {
    let m = frame::with_core(|c| c.app.menus())?;
    Some(if m.is_empty() { vec![Menu::new().role(MenuRole::Hide, "Hide").role(MenuRole::Quit, "Quit")] } else { m })
}
pub(super) fn build(mtm: MainThreadMarker) {
    let Some(menus) = table() else { return };
    let app = NSApplication::sharedApplication(mtm);
    let bar = NSMenu::new(mtm);
    for m in &menus {
        let top = NSMenuItem::new(mtm);
        let sub = menu(m, mtm);
        top.setTitle(&NSString::from_str(&m.title));
        top.setSubmenu(Some(&sub));
        bar.addItem(&top);
        for i in &m.items {
            match i.role {
                Some(MenuRole::Minimize | MenuRole::BringAllToFront) => app.setWindowsMenu(Some(&sub)),
                Some(MenuRole::Help) => app.setHelpMenu(Some(&sub)),
                _ => {}
            }
        }
    }
    app.setMainMenu(Some(&bar));
}
fn menu(m: &Menu, mtm: MainThreadMarker) -> Retained<NSMenu> {
    let o = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(&m.title));
    if let Some(d) = app::delegate() {
        o.setDelegate(Some(ProtocolObject::from_ref(&*d)));
    }
    fill(&o, m, mtm);
    o
}
fn fill(o: &NSMenu, m: &Menu, mtm: MainThreadMarker) {
    for i in &m.items {
        match i.kind {
            MenuKind::Separator => o.addItem(&NSMenuItem::separatorItem(mtm)),
            MenuKind::Title | MenuKind::Object => {
                o.addItem(&NSMenuItem::sectionHeaderWithTitle(&NSString::from_str(&i.text), mtm));
            }
            _ => {
                let it = item(i, mtm);
                if let Some(s) = &i.sub {
                    it.setSubmenu(Some(&menu(s, mtm)));
                }
                o.addItem(&it);
            }
        }
    }
}
fn item(i: &MenuItem, mtm: MainThreadMarker) -> Retained<NSMenuItem> {
    let title = title_of(i);
    let role: Option<Sel> = i.role.and_then(|r| {
        Some(match r {
            MenuRole::About => sel!(orderFrontStandardAboutPanel:),
            MenuRole::Hide => sel!(hide:),
            MenuRole::HideOthers => sel!(hideOtherApplications:),
            MenuRole::ShowAll => sel!(unhideAllApplications:),
            MenuRole::Quit => sel!(terminate:),
            MenuRole::Close => sel!(performClose:),
            MenuRole::Minimize => sel!(performMiniaturize:),
            MenuRole::Zoom => sel!(performZoom:),
            MenuRole::FullScreen => sel!(toggleFullScreen:),
            MenuRole::BringAllToFront => sel!(arrangeInFront:),
            MenuRole::Services | MenuRole::Help => return None,
        })
    });
    if let Some(action) = role {
        // (its key is the role's: the keys that never come to the window are held to it)
        let (key, mods) = i.role.and_then(MenuRole::key).and_then(Shortcut::parse).and_then(equivalent).unwrap_or((String::new(), NSEventModifierFlags::Command));
        // SAFETY: standard actions, sent along the responder chain.
        let it = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(&title),
                Some(action),
                &NSString::from_str(&key),
            )
        };
        it.setKeyEquivalentModifierMask(mods);
        return it;
    }
    if i.role == Some(MenuRole::Services) {
        let it = NSMenuItem::new(mtm);
        it.setTitle(&NSString::from_str(&title));
        let s = NSMenu::new(mtm);
        it.setSubmenu(Some(&s));
        NSApplication::sharedApplication(mtm).setServicesMenu(Some(&s));
        return it;
    }
    // SAFETY: pounceCommand: is implemented by the delegate, which is the target.
    let it = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            NSMenuItem::alloc(mtm),
            &NSString::from_str(&title),
            Some(sel!(pounceCommand:)),
            &NSString::new(),
        )
    };
    if let Some(d) = app::delegate() {
        // SAFETY: the delegate lives as long as the process.
        unsafe { it.setTarget(Some(&d)) };
    }
    let tag = g(|s| {
        let mut m = s.menu.borrow_mut();
        match m.ids.iter().position(|x| *x == i.id) {
            Some(n) => n as isize + 1,
            None => {
                m.ids.push(i.id.clone());
                m.ids.len() as isize
            }
        }
    });
    it.setTag(tag);
    if let Some((k, m)) = frame::with_core(|c| key_equivalent(&c.ui.cmds, i)).flatten() {
        it.setKeyEquivalent(&NSString::from_str(&k));
        it.setKeyEquivalentModifierMask(m);
    }
    it
}
/// The key equivalent of an entry: its key, where that is the command's on the page that is shown (a key that a profile of the person's has there is
/// no equivalent: it would run the command in place of the profile).
fn key_equivalent(cmds: &crate::core::Commands, i: &MenuItem) -> Option<(String, NSEventModifierFlags)> {
    i.shortcut.or_else(|| cmds.shortcut(&i.id)).filter(|s| cmds.free(*s)).and_then(equivalent)
}
/// Key equivalent string and modifiers.
fn equivalent(s: Shortcut) -> Option<(String, NSEventModifierFlags)> {
    let c = match s.key {
        Key::Char(c) => c.to_string(),
        Key::Space => " ".into(),
        Key::Enter => "\r".into(),
        Key::Tab => "\t".into(),
        Key::Escape => "\u{1b}".into(),
        Key::Backspace => "\u{8}".into(),
        Key::Delete => "\u{7f}".into(),
        Key::Left => "\u{F702}".into(),
        Key::Right => "\u{F703}".into(),
        Key::Up => "\u{F700}".into(),
        Key::Down => "\u{F701}".into(),
        Key::Home => "\u{F729}".into(),
        Key::End => "\u{F72B}".into(),
        Key::PageUp => "\u{F72C}".into(),
        Key::PageDown => "\u{F72D}".into(),
        Key::F(n) => char::from_u32(0xF703 + n as u32)?.to_string(),
    };
    let mut m = NSEventModifierFlags::empty();
    for (k, f) in [
        (Mods::CMD, NSEventModifierFlags::Command),
        (Mods::SHIFT, NSEventModifierFlags::Shift),
        (Mods::ALT, NSEventModifierFlags::Option),
        (Mods::CTRL, NSEventModifierFlags::Control),
    ] {
        if s.mods.has(k) {
            m |= f;
        }
    }
    Some((c, m))
}
/// State of an item when its menu opens.
pub(super) fn validate(item: &NSMenuItem) -> bool {
    let Some(id) = command_of(item.tag()) else { return true };
    frame::with_core(|c| {
        let st = c.ui.cmds.state(&id);
        item.setState(if st.on == Some(true) && st.label.is_none() { NSControlStateValueOn } else { NSControlStateValueOff });
        if c.ui.cmds.get(&id).is_some() {
            let t = c.ui.cmds.label(&id);
            if item.title().to_string() != t {
                item.setTitle(&NSString::from_str(&t));
            }
        }
        // Unavailable entries say why (G-73).
        item.setToolTip(st.reason.as_deref().map(NSString::from_str).as_deref());
        st.reason.is_none()
    })
    .unwrap_or(true)
}
/// A menu of the bar is about to open: its entries are what the application has now (recent files, panels, languages).
pub(super) fn refresh(m: &NSMenu) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(bar) = NSApplication::sharedApplication(mtm).mainMenu() else { return };
    let at = bar.itemArray().iter().position(|i| i.submenu().is_some_and(|s| std::ptr::eq(&*s, m)));
    if let Some(t) = at.and_then(|i| table()?.into_iter().nth(i)) {
        // The system adds entries of its own to these; they stay as they are.
        if !t
            .items
            .iter()
            .any(|i| matches!(i.role, Some(MenuRole::Minimize | MenuRole::BringAllToFront | MenuRole::Help | MenuRole::Services)))
        {
            m.removeAllItems();
            fill(m, &t, mtm);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{DeviceKey, Headless, cmd};
    use crate::widgets::Menu;
    /// A key that a profile of the person's has on the page that is shown is no key equivalent of the menu bar there, so the menu does not run the
    /// command in place of the profile; the bar is built again when that changes, and on another page the key is the command's again.
    #[test]
    fn a_key_of_a_profile_is_no_key_equivalent() {
        let mut h = Headless::new(200.0, 100.0, 1.0);
        h.ui.cmds.register(&[cmd("marker.add", "Add marker", "添加标记").key("m"), cmd("place.insert", "Insert", "插入").key(",, f9")]);
        let items = Menu::new().cmds(&["marker.add", "place.insert"]).items;
        let eq = |h: &Headless, i: usize| key_equivalent(&h.ui.cmds, &items[i]).map(|x| x.0);
        let f9 = Some("\u{F70C}".to_string());
        assert_eq!((eq(&h, 0), eq(&h, 1)), (Some("m".into()), Some(",".into())));
        let own = |k: &str| DeviceKey { key: Shortcut::parse(k).unwrap(), own: true, repeat: false, does: "play".into(), profile: "Pad".into() };
        let rev = h.ui.cmds.revision();
        h.ui.set_device_keys(vec![own("m"), own(",")]);
        assert_eq!((eq(&h, 0), eq(&h, 1)), (None, f9.clone()), "the page of the profile");
        assert_ne!(h.ui.cmds.revision(), rev, "the bar is built again");
        // what is not the person's takes no key that a command has
        h.ui.set_device_keys(vec![DeviceKey { own: false, ..own("m") }]);
        assert_eq!((eq(&h, 0), eq(&h, 1)), (Some("m".into()), Some(",".into())));
        // another page
        h.ui.set_device_keys(vec![own("m")]);
        let rev = h.ui.cmds.revision();
        h.ui.set_device_keys(vec![]);
        assert_eq!(eq(&h, 0), Some("m".into()));
        assert_ne!(h.ui.cmds.revision(), rev);
    }
}
