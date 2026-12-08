//! Commands of the registry turned into calls of `pn-commands` (G-16, G-69). Each area is one file: a command that is not handled in any of them
//! says so instead of doing nothing (G-73).
pub mod answer;
pub mod arrange;
pub mod audio;
pub mod bus;
pub mod cut;
pub mod cutting;
pub mod document;
pub mod everyday;
pub mod gap;
pub mod eject;
pub mod grade;
pub mod keyframe;
pub mod media;
pub mod mend;
pub mod multicam;
pub mod object;
pub mod outline;
pub mod points;
pub mod range;
pub mod speech;
pub mod story;
pub mod suggest;
pub mod numbers;
pub mod sync;
pub mod taken;
pub mod time;
pub mod title;
pub mod trans;
pub mod trimming;
pub mod view;
pub mod vision;

use crate::session::Session;
use pn_ui::prelude::{CmdPhase, Ui, tr};

pub type Handler = fn(&mut Session, &mut Ui, &str, CmdPhase) -> bool;
const AREAS: [Handler; 26] = [crate::settle::run, crate::providers::run, crate::cloud::run, crate::along::run, crate::trims::run, arrange::run, cutting::run, outline::run, trimming::run, title::run, range::run, everyday::run, time::run, multicam::run, trans::run, cut::run, keyframe::run, object::run, grade::run, vision::run, speech::run, story::run, audio::run, media::run, document::run, view::run];

/// States that buttons, menus and the palette show: availability with a reason, on/off, labels with a direction. Once per frame, before the panels.
pub fn update(s: &mut Session, ui: &mut Ui) {
    crate::kinds::frame(s, ui);
    time::update(s, ui);
    everyday::update(s, ui);
    cut::update(s, ui);
    cutting::update(s, ui);
    multicam::update(s, ui);
    sync::update(s, ui);
    trans::update(s, ui);
    trimming::update(s, ui);
    object::update(s, ui);
    keyframe::update(s, ui);
    grade::update(s, ui);
    audio::update(s, ui);
    media::update(s, ui);
    document::update(s, ui);
    view::update(s, ui);
    vision::update(s, ui);
    arrange::update(s, ui);
    mend::update(s, ui);
    outline::update(s, ui);
    speech::update(s, ui);
    story::update(s, ui);
    range::update(s, ui);
    crate::photo_crop::update(s, ui);
    crate::settle::update(s, ui);
    crate::trims::update(s, ui);
    crate::photo_keys::update(s, ui);
    ui.cmds.enable(pn_ui::widgets::typed::TYPE_AGAIN, if ui.refused_left().is_some() { Ok(()) } else { Err(tr("reason.nothing_left").text) });
    // what protects the work runs beside a field whose text is refused; playback is stopped, not started
    let keep = ["project.save", "project.saveCopy", "edit.undo", "edit.redo", "play.toggle", "play.stop"];
    let playing = s.f.playing || s.app.engine.source.is_playing();
    ui.protect(if playing { &keep } else { &keep[..4] });
}
/// Commands of the panel under the pointer, or of what is selected in it: without one they have nothing to act on.
const LOCAL: [&str; 8] = ["param.", "trim.", "tab.close", "find.", "track.display", "view.", "selection.", "go."];
/// Commands that no panel took, after the panels.
pub fn dispatch(s: &mut Session, ui: &mut Ui) {
    crate::kinds::frame(s, ui);
    ui.answers(|ui| dispatch_all(s, ui))
}
fn dispatch_all(s: &mut Session, ui: &mut Ui) {
    media::dropped(s, ui);
    while let Some((id, phase)) = ui.any_command() {
        if matches!(phase, CmdPhase::Begin | CmdPhase::End) && !ui.cmds.get(&id).is_some_and(|d| d.kind != pn_ui::prelude::CmdKind::Action) {
            continue;
        }
        let before = acts(phase).then(|| answer::Before::of(s, ui));
        let taken = AREAS.iter().any(|f| f(s, ui, &id, phase));
        if let Some(b) = before.filter(|_| taken) {
            answer::after(s, ui, &id, b);
        } else if !taken && acts(phase) {
            let why = if LOCAL.iter().any(|p| id.starts_with(p)) { "reason.no_panel" } else { "reason.not_built" };
            let hint = format!("{}: {}", ui.cmds.label(&id), tr(why));
            ui.held_back(format!("{id}: {hint}"));
            ui.set_hint(&hint);
        }
    }
}
/// A verb that a list took by itself: it answers like one that goes the way of all commands.
pub fn answered(s: &mut Session, ui: &mut Ui, id: &str, f: impl FnOnce(&mut Session, &mut Ui)) {
    ui.answers(|ui| {
        let before = answer::Before::of(s, ui);
        f(s, ui);
        answer::after(s, ui, id, before)
    })
}
/// One command, as if it were pressed, outside of the queue: to see what it would run (`Session::dry`).
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    AREAS.iter().any(|f| f(s, ui, id, phase))
}
/// True when the command should act now (pressed, tapped or run from a menu).
pub fn acts(phase: CmdPhase) -> bool {
    matches!(phase, CmdPhase::Press | CmdPhase::Tap)
}
