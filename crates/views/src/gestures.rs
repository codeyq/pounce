//! Gestures of the trackpad beyond scrolling and zooming, which every surface has by itself (ui-spec 7.3). Each is a second way to something that
//! a key or a click does, with the same meaning on every page: a swipe of three fingers goes back and forward (`⌥←` `⌥→`), a press harder than
//! a click opens the object under the pointer, as a double click does (GT-1).
use crate::objects::{Kind, Obj};
use crate::session::Session;
use pn_ui::prelude::Ui;

/// Once per pass, after the panels.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    if let Some(d) = ui.take_swipe().filter(|d| d.x != 0.0 && d.x.abs() > d.y.abs() && s.open) {
        ui.run(if d.x > 0.0 { "go.back" } else { "go.forward" });
    }
    // collections open their items by themselves (`Items`); a surface like the timeline is one widget, its objects are found by what is drawn
    if ui.force_press()
        && let Some(o) = under(s, ui)
    {
        ui.end_press();
        if !s.sel.contains(&o) && !s.sub.contains(&o) {
            s.click(o, None);
        }
        // judged by what was selected before the press
        ui.cmds.enable("object.open", Ok(()));
        ui.run("object.open");
    }
}
/// The object that is drawn topmost under the pointer. Parameters, points and places in time are values, not things that open.
fn under(s: &Session, ui: &Ui) -> Option<Obj> {
    let p = ui.input.mouse;
    let hit = ui.tree().nodes.iter().rev().filter(|n| n.win == ui.input.win && !n.addr.is_empty() && n.visible.contains(p));
    hit.filter_map(|n| s.object_at(&n.addr)).find(|o| {
        matches!(
            o.kind(),
            Kind::Clip
                | Kind::Media
                | Kind::Bin
                | Kind::Timeline
                | Kind::Node
                | Kind::Still
                | Kind::Preset
                | Kind::Lut
                | Kind::Job
                | Kind::File
        )
    })
}
