//! What a command answers (G-14, G-73, G-84): where its result is when the page does not show it, or that there was nothing to do. A key is never
//! silent.
use crate::layout::{self, PanelId};
use crate::objects::Obj;
use crate::session::{Page, Session};
use crate::verbs::document::changed;
use pn_base::Time;
use pn_model::{Clip, Project, ProjectRef, Sequence};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::{Toast, ToastKind, Ui, tr};
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[("answer.show", "Show", "显示"), ("answer.hidden", "{what}. Not shown here: {photos}", "{what}。此处未显示：{photos}")];
/// Where a result can be seen.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Place {
    Time(Time),
    Page(Page),
    /// All photos: what is looked for hides some.
    Photos,
}
/// The world before a command.
pub struct Before {
    p: ProjectRef,
    serial: u64,
    sel: Vec<Obj>,
    sub: Vec<Obj>,
    solo: usize,
    armed: Vec<pn_engine::takes::Armed>,
    popup: bool,
    notices: usize,
    tasks: usize,
    said: Option<u64>,
    t: Time,
    page: Page,
    focus: pn_ui::prelude::Id,
    clipboard: u64,
    panels: usize,
    pending: usize,
}
impl Before {
    pub fn of(s: &Session, ui: &mut Ui) -> Before {
        let doc = &s.app.engine.doc;
        Before {
            p: doc.snapshot(),
            serial: doc.position().1,
            sel: s.sel.to_vec(),
            sub: s.sub.to_vec(),
            solo: s.solo.len(),
            armed: s.audio.voice.armed.clone(),
            popup: ui.any_popup(),
            notices: s.notices.len(),
            tasks: s.tasks.list().len(),
            said: ui.said().map(|x| x.1),
            t: s.playback().position(),
            page: s.page,
            focus: ui.focus(),
            clipboard: stamp(s),
            panels: s.win.panels.len(),
            pending: ui.commands_pending(),
        }
    }
}
fn stamp(s: &Session) -> u64 {
    pn_base::hash64(s.app.clipboard().to_string().as_bytes(), 0)
}
/// Commands that change something: one that changed nothing owes an answer.
fn edits(id: &str) -> bool {
    const AREAS: [&str; 23] = [
        "cut.",
        "trim.",
        "place.",
        "gap.",
        "range.",
        "fade.",
        "transition.",
        "clip.",
        "keyframe.",
        "mark.",
        "marker.add",
        "node.",
        "grade.",
        "window.",
        "version.",
        "still.",
        "bin.",
        "title.add",
        "subtitle.add",
        "audio.normalize",
        "job.add",
        "job.quick",
        "go.",
    ];
    const VERBS: [&str; 16] = [
        "object.remove",
        "object.removeClose",
        "object.enable",
        "object.solo",
        "object.reset",
        "object.cut",
        "object.copy",
        "object.paste",
        "object.pasteInsert",
        "object.pasteOnto",
        "object.duplicate",
        "object.edit",
        "object.open",
        "selection.prev",
        "selection.next",
        "selection.all",
    ];
    // these open a panel of the system
    if id.starts_with("grade.save") || id.starts_with("grade.import") {
        return false;
    }
    // the answer of `clip.speed` is the open value
    id != "window.fullscreen"
        && id != "clip.speed"
        && id != "window.second"
        && (AREAS.iter().any(|a| id.starts_with(a)) || VERBS.contains(&id) || id.starts_with("object.nudge"))
}
/// After a command: its answer.
pub fn after(s: &mut Session, ui: &mut Ui, id: &str, b: Before) {
    let doc = s.app.engine.doc.clone();
    let now = doc.snapshot();
    // (a job of photos comes into the queue by no step)
    if doc.position().1 != b.serial || now.queue.len() > b.p.queue.len() {
        if s.page == b.page {
            announce(s, ui, id, &b, &now);
        }
        return;
    }
    let quiet = s.sel.iter().eq(b.sel.iter())
        && s.sub.iter().eq(b.sub.iter())
        && s.solo.len() == b.solo
        && s.audio.voice.armed == b.armed
        && ui.any_popup() == b.popup
        && s.notices.len() == b.notices
        && s.tasks.list().len() == b.tasks
        && ui.said().map(|x| x.1) == b.said
        && s.playback().position() == b.t
        && s.page == b.page
        && ui.focus() == b.focus
        && stamp(s) == b.clipboard
        && s.win.panels.len() == b.panels
        && ui.commands_pending() == b.pending;
    if quiet && edits(id) {
        let t = trf("said.nothing", &[("what", &ui.cmds.label(id))]);
        ui.held_back(format!("{id}: {t}"));
        s.say(ui, t);
    }
}
/// Pages and panels that show what is different; None = it is in sight.
fn unseen(s: &Session, ui: &Ui, id: &str, a: &Project, b: &Project) -> Option<Place> {
    let shown = |p| layout::shown(ui, s.page, p);
    if a.queue != b.queue {
        return (!shown(PanelId::Queue)).then_some(Place::Page(Page::Deliver));
    }
    let same = |x: &Sequence, y: &Sequence| std::ptr::eq(x, y) || x == y;
    let (x, y) = (a.active()?, b.active()?);
    // (what is done to photos is done to those that are chosen, and one of them is in the viewer)
    if x.id != y.id || same(x, y) || y.album {
        return None;
    }
    let grade_only = {
        let strip = |q: &Sequence| {
            let mut q = q.clone();
            q.grade = None;
            for t in q.tracks_mut() {
                for c in &mut Arc::make_mut(t).clips {
                    let c = Arc::make_mut(c);
                    c.grade = None;
                    c.versions.clear();
                    c.group = 0;
                }
            }
            q
        };
        // only after a step of one person: the copy is cheap enough
        strip(x) == strip(y)
    };
    if grade_only {
        // a look can be seen in the picture; a new node or version cannot
        let plain = ["node.", "version.", "grade.group", "grade.ungroup", "grade.save"].iter().any(|p| id.starts_with(p));
        return (plain && s.page != Page::Color && !shown(PanelId::Nodes)).then_some(Place::Page(Page::Color));
    }
    let (t0, t1) = changed(a, b)?;
    if shown(PanelId::Timeline) {
        let r = s.win.rect_of(PanelId::Timeline)?;
        let (x0, x1) = (s.tl.x(t0), s.tl.x(t1.max(t0 + Time(1))));
        return (x1 < 0.0 || x0 > r.w).then_some(Place::Time(t0));
    }
    // the overview shows marks and markers
    let markers = x.markers != y.markers && x.video == y.video && x.audio == y.audio && x.subs == y.subs;
    if markers && s.page == Page::Color {
        return None;
    }
    Some(Place::Time(t0))
}
fn announce(s: &mut Session, ui: &mut Ui, id: &str, before: &Before, b: &Project) {
    let a = &*before.p;
    if matches!(id, "edit.undo" | "edit.redo" | "undo.goToIt" | "result.show" | "history.goTo" | "timeline.new" | "timeline.fromMedia")
        || s.dragging()
    {
        return;
    }
    let n = hidden(s, ui, a, b);
    if n > 0 {
        let what = s.app.engine.doc.undo_label().map(|l| crate::history::localise(&l)).unwrap_or_default();
        s.win.result = Some(Place::Photos);
        let text = trf("answer.hidden", &[("what", &what), ("photos", &crate::photo_grid::photos_of(n))]);
        return s.toast(ui, Toast::new(ToastKind::Warn, text).action(tr("answer.show").text, "result.show"));
    }
    let Some(p) = unseen(s, ui, id, a, b) else { return };
    let doc = &s.app.engine.doc;
    let Some(what) = (if doc.position().1 != before.serial { doc.undo_label().map(|l| crate::history::localise(&l)) } else { Some(ui.cmds.label(id)) }) else { return };
    s.win.result = Some(p);
    let show = tr("answer.show").text;
    if s.notices.len() > before.notices {
        // it was named already: one action, one toast
        return ui.act_on_toast(show, "result.show");
    }
    s.toast(ui, Toast::new(ToastKind::Ok, what).action(show, "result.show"));
}
/// Photos that were chosen, and that what is looked for hides: how many of them were changed or are gone. (The one in the viewer is seen.)
fn hidden(s: &Session, ui: &mut Ui, a: &Project, b: &Project) -> usize {
    use crate::photo_grid as grid;
    let (Some(x), Some(y)) = (a.active(), b.active()) else { return 0 };
    if x.id != y.id || !y.album || std::ptr::eq(&**x, &**y) || grid::view(ui).ask.text.trim().is_empty() {
        return 0;
    }
    let v = grid::View { folded: Default::default(), ..grid::view(ui).clone() };
    let shown: std::collections::HashSet<pn_base::Id> = grid::list(a, x, &v).0.iter().filter_map(|f| f.clip.as_ref().map(|c| c.id)).collect();
    let looked = if grid::on(ui) { None } else { s.clip_under_playhead().map(|c| c.id) };
    // (those behind one that went stand further in front)
    let same = |c: &Clip, d: &Clip| { let mut c = c.clone(); c.start = d.start; c == *d };
    x.video.iter().flat_map(|t| &t.clips).filter(|c| !shown.contains(&c.id) && looked != Some(c.id) && y.clip(c.id).is_none_or(|d| !Arc::ptr_eq(c, d) && !same(c, d))).count()
}
/// Something large is gone from where it cannot be seen that it is: what, and 撤销 (G-84).
pub fn removed(s: &mut Session, ui: &mut Ui) {
    let what = s.app.engine.doc.undo_label().map(|l| crate::history::localise(&l)).unwrap_or_default();
    let undo = ui.cmds.get("edit.undo").map_or("", |d| d.name());
    s.toast(ui, Toast::new(ToastKind::Info, what).action(undo, "edit.undo"));
}
/// 显示: to the place of the last result.
pub fn show(s: &mut Session, ui: &mut Ui) {
    match s.win.result.take() {
        Some(Place::Page(p)) => super::view::go_page(s, ui, p),
        Some(Place::Photos) => {
            crate::photo_grid::view(ui).ask = Default::default();
            ui.relayout()
        }
        Some(Place::Time(t)) => {
            if !layout::shown(ui, s.page, PanelId::Timeline) {
                super::view::go_page(s, ui, Page::Edit);
            }
            s.push_back();
            s.place_playhead(t, false);
        }
        None => {}
    }
}
