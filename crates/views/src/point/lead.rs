//! The other way round: an answer of the assistant names a control, and a press on that name lights it up where it is. Nothing is pressed or set: the page, the panel and the thing that it
//! belongs to are shown, as Show does it.
use crate::objects::{Kind, Obj};
use crate::session::{Page, Session};
use pn_ui::i18n::tr;
use pn_ui::prelude::*;

/// How long it is lit, and how long it is looked for, seconds.
const LIT: f64 = 4.0;
const LOOK: f64 = 1.2;

#[derive(Clone, Debug, Default)]
pub struct Lit {
    command: String,
    addr: String,
    since: f64,
    found: bool,
}
/// What a link of an answer may lead to: "pounce:cut.split" (a command of the interface), "pounce:clip:12.opacity" (an address). Anything else is no link.
pub fn place(to: &str) -> Option<String> {
    let x = to.strip_prefix("pounce:")?;
    let plain = x.len() <= 100 && x.starts_with(|c: char| c.is_ascii_alphanumeric()) && x.chars().all(|c| c.is_ascii_alphanumeric() || ":./_[]-".contains(c));
    plain.then(|| to.to_string())
}
/// The page on which something is worked on.
fn page(s: &Session, o: &Obj, addr: &str) -> Page {
    let album = s.seq().is_some_and(|q| q.album);
    match o.kind() {
        Kind::Media | Kind::Bin => Page::Media,
        Kind::Job => Page::Deliver,
        _ if album => Page::Photo,
        Kind::Node | Kind::Window | Kind::Still | Kind::Version => Page::Color,
        Kind::Bus => Page::Audio,
        Kind::Track if addr.contains('.') => Page::Audio,
        _ if matches!(s.page, Page::Edit | Page::Cut | Page::Audio | Page::Color | Page::Deliver) && !addr.contains('.') => s.page,
        _ => Page::Edit,
    }
}
/// A press of the person on such a link.
pub fn lead(s: &mut Session, ui: &mut Ui, to: &str) {
    let Some(x) = place(to).map(|t| t["pounce:".len()..].to_string()) else { return };
    let mut lit = Lit { since: ui.time(), ..Default::default() };
    if ui.cmds.get(&x).is_some() {
        lit.command = x
    } else {
        let owner = pn_commands::tools::params::split_param(&x).0;
        let Some(o) = crate::host::parse(s, &owner).or_else(|| s.object_at(&owner)).filter(|o| !s.name(o).is_empty()) else {
            return ui.say(tr("reason.nothing_there").text);
        };
        let p = page(s, &o, &x);
        if p != s.page {
            ui.run(&format!("page.{}", p.id()))
        }
        // (a node is shown with the clip that it is in)
        match &o {
            Obj::Node(c, _) | Obj::Window(c, ..) | Obj::Fx(c, _) if *c != 0 => {
                s.click(Obj::Clip(*c), None);
                s.click(o.clone(), None)
            }
            o => s.click(o.clone(), None),
        }
        if x != owner {
            if s.page != Page::Color {
                crate::layout::show(ui, p, crate::layout::PanelId::Inspector)
            }
            s.choose(&x);
            ui.choose_subject(&x)
        }
        lit.addr = x
    }
    s.win.point.lit = Some(lit);
    ui.relayout();
    ui.repaint()
}
/// Once per pass: what is lit.
pub(super) fn frame(s: &mut Session, ui: &mut Ui) {
    let Some(mut l) = s.win.point.lit.take() else { return };
    let (since, pressed) = (ui.time() - l.since, ui.input.pressed.is_some() && l.found);
    if since > LIT || pressed && since > 0.3 {
        return;
    }
    let is = |n: &&Node| n.visible.w > 2.0 && n.visible.h > 2.0 && (if l.command.is_empty() { n.addr == l.addr } else { n.command == l.command });
    // (the smallest of them is the control itself; of a parameter its whole row)
    let area = |n: &Node| n.visible.w * n.visible.h;
    let all = || ui.things().iter().filter(is);
    let it = if l.command.is_empty() { all().max_by(|a, b| area(a).total_cmp(&area(b))) } else { all().min_by(|a, b| area(a).total_cmp(&area(b))) };
    if let Some((r, win)) = it.map(|n| (n.visible, n.win)) {
        l.found = true;
        let name = if l.command.is_empty() { crate::params::title_of(&l.addr, s.seq().map(|q| &**q)) } else { ui.cmds.label(&l.command) };
        let name = if name == l.addr { String::new() } else { name };
        ui.over_all(win, |ui| {
            ui.push_scope_id(Id::new("point.lit"), "lit");
            super::outline(ui, r);
            if !name.is_empty() {
                super::label(ui, r, &name)
            }
            ui.pop_scope()
        })
    } else if since > LOOK && !l.found {
        // it has no place here: where it is found otherwise
        if l.command.is_empty() {
            return ui.say(tr("reason.nothing_there").text);
        }
        let mut words = vec![ui.cmds.label(&l.command)];
        let menu = crate::replay::hands::menu_of(&l.command);
        if !menu.is_empty() {
            words.push(pn_ui::i18n::trf("replay.menu", &[("menu", &menu.join(" › "))]))
        }
        words.extend(ui.cmds.shortcut(&l.command).map(|k| k.label()));
        return s.toast(ui, Toast::new(ToastKind::Info, words.join(" · ")));
    }
    ui.repaint_after(0.1);
    s.win.point.lit = Some(l)
}
