//! Leaving a project and ending the application (ui-spec 7.10, G-58, G-62): what has a file is written first, what has none asks once, what cannot
//! be written stays open. The window closes when the encoder has let go.
use crate::files::Then;
use crate::objects::Obj;
use crate::session::Session;
use crate::win::Ask;
use pn_base::*;
use pn_model::{JobState, Unsaved};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

pub const STRINGS: &[Entry] = &[
    ("leave.saved", "{name} saved", "{name} 已存储"),
    ("leave.title", "Save “{name}”?", "存储“{name}”？"),
    ("leave.body", "{n} changes have no file yet", "{n} 个更改还没有文件"),
    ("leave.body_some", "Its contents have no file yet", "内容还没有文件"),
    ("leave.body_failed", "It cannot be written to {path}: {reason}", "无法写入 {path}：{reason}"),
    ("leave.body_older", "It was opened from an older version; the file is unchanged", "从更早的版本打开，文件没有更改"),
    ("leave.save", "Save", "存储"),
    ("leave.save_as", "Save as …", "存储为…"),
    ("leave.dont", "Don't save", "不存储"),
    ("leave.quit_title", "Quit while {name} is being written?", "正在写入 {name}，仍要退出？"),
    ("leave.quit_body", "{n} unfinished file(s) will be lost: {list}", "{n} 个未完成的文件会丢失：{list}"),
    ("leave.keep", "Keep rendering", "继续渲染"),
    ("leave.archive_title", "Quit while the project is being archived?", "项目正在归档，仍要退出？"),
    ("leave.archive_body", "The archive is not finished, and nothing of it is kept: {list}", "归档尚未完成，退出后不会保留：{list}"),
    ("leave.archive_keep", "Keep archiving", "继续归档"),
    ("leave.quit", "Quit", "退出"),
    ("leave.closing", "Finishing …", "正在收尾 …"),
    ("leave.writing", "Writing the project", "正在写入项目"),
    ("leave.encoder", "Ending the render", "正在结束渲染"),
    ("leave.camera", "Fetching the last photos from the camera", "正在从相机取回最后几张照片"),
    ("leave.elsewhere", "In use on {host}, opened read-only", "项目正被 {host} 使用，只读打开"),
    ("leave.cannot", "Cannot save to {path}: {reason}", "无法存储到 {path}：{reason}"),
    ("leave.copy", "Save a copy", "存储副本"),
    ("leave.retry", "Retry", "重试"),
    ("leave.over", "Save anyway", "仍然存储"),
    ("leave.take_over", "Take over", "接管"),
];
/// Where one is going.
#[derive(Clone, Debug, PartialEq)]
pub enum To {
    New,
    Close,
    Open(PathBuf),
    /// Although a newer version made it.
    OpenAnyway(PathBuf),
    /// A locked project whose key is not in this keychain, with the recovery code that the person typed.
    Locked {
        path: PathBuf,
        code: String,
    },
    /// An older state of a file, in its place.
    Version {
        path: PathBuf,
        version: PathBuf,
    },
    /// Work without a file, from its journal.
    Journal(PathBuf),
    /// Beside the one that is open, which stays open.
    Beside(PathBuf),
    /// To be looked at.
    ReadOnly(PathBuf),
    /// Another one of those that are open.
    Activate(u64),
    Quit,
}
#[derive(Default)]
enum State {
    #[default]
    Idle,
    /// Quitting: what a camera on a cable took comes first, as when it is disconnected.
    Camera(Receiver<()>),
    /// What is recorded comes to its end (`recorded`).
    Recorded,
    /// A question is on screen.
    Asked,
    /// The system asks for a place.
    Place(Ticket<Option<PathBuf>>),
    /// Being saved there.
    Saving,
    /// On the way: the worker leaves.
    Going(Receiver<()>),
    /// Quitting: the project is being written.
    Writing(Receiver<()>),
    /// Quitting: renders end, the last files are written.
    Ending(Arc<AtomicBool>, Receiver<()>),
}
#[derive(Default)]
pub struct Leaving {
    queue: VecDeque<To>,
    state: State,
    /// What was answered about the first in the queue: leave without saving; let renders be lost.
    drop: bool,
    renders: bool,
    archives: bool,
    /// What is recorded does not come to its end, and is not waited for any more.
    records: bool,
    /// The camera was let go.
    camera: bool,
    /// Quitting since.
    since: Option<Instant>,
    /// How long quitting waits for a disk (tests: not at all); None = `QUIT`.
    pub limit: Option<Duration>,
    /// Quitting was asked for while something was being typed: it settles first.
    typed: Option<bool>,
}
/// Longer than the save of a large project to a slow volume takes. A disk that does not answer holds up no longer: what is not in its file
/// is in the journal, and the next start offers it, because the session has not ended in order.
const QUIT: Duration = Duration::from_secs(30);
impl Leaving {
    fn late(&self) -> bool {
        self.since.is_some_and(|t| t.elapsed() >= self.limit.unwrap_or(QUIT))
    }
    pub fn closing(&self) -> bool {
        self.since.is_some()
    }
}
/// Go somewhere else; at once when nothing has to be asked or written.
pub fn go(s: &mut Session, ui: &mut Ui, to: To) {
    // quitting is the person's, always; the rest is not reached by an agent that may not open or close projects
    let what = match &to {
        To::New => "project.new",
        To::Close => "project.close",
        To::Open(_) | To::Locked { .. } => "project.open",
        _ => "another project",
    };
    if s.win.leave.queue.contains(&to) || to != To::Quit && !crate::agent::reach(s, ui, crate::agent::Class::Project, what) {
        return;
    }
    s.win.leave.queue.push_back(to);
    step(s, ui);
}
/// Quit or close was asked for. True: there is nothing to wait for.
pub fn may_quit(s: &mut Session, ui: &mut Ui) -> bool {
    if ui.typing() && s.win.leave.typed.is_none() {
        s.win.leave.typed = Some(false);
        ui.settle_soon();
        ui.waker().wake();
        return false;
    }
    let idle = s.win.leave.queue.is_empty() && s.win.ask.is_empty();
    let rendering = s.app.engine.exporter.list().iter().any(|j| j.state == JobState::Running);
    let camera = s.app.engine.tether.status().is_some();
    let archiving = !s.tasks.of(crate::along::ICON).is_empty();
    if idle && !rendering && !archiving && !camera && !s.app.engine.recording() && !s.files.busy() && (s.files.read_only || !s.open || !s.app.engine.doc.dirty()) {
        return true;
    }
    go(s, ui, To::Quit);
    false
}
/// Quitting that waited for what was being typed goes on. (A text that is refused is no part of the project and holds up nothing.)
pub fn settled(s: &mut Session, ui: &mut Ui) {
    if s.win.leave.typed != Some(false) || ui.settle_first().is_none() {
        return;
    }
    s.win.leave.typed = Some(true);
    if may_quit(s, ui) {
        ui.plat.quit();
    }
    s.win.leave.typed = None;
}
/// A save that leaving waits for has ended.
pub fn saved(s: &mut Session, ui: &mut Ui) {
    if matches!(s.win.leave.state, State::Saving) {
        s.win.leave.state = State::Idle;
        step(s, ui);
    }
}
/// What cannot be written is not left.
pub fn failed(s: &mut Session, ui: &mut Ui) {
    if matches!(s.win.leave.state, State::Writing(_)) && s.app.engine.doc.untouched() == Some(Unsaved::Repaired) {
        // nothing but repairs, and those are made again at the next opening
        return;
    }
    if matches!(s.win.leave.state, State::Saving | State::Going(_) | State::Writing(_)) {
        cancel(s, ui);
    }
}
fn cancel(s: &mut Session, ui: &mut Ui) {
    s.win.leave = Leaving::default();
    ui.relayout();
}
fn done(s: &mut Session) {
    let l = &mut s.win.leave;
    l.queue.pop_front();
    (l.state, l.drop, l.renders, l.archives, l.records, l.camera) = (State::Idle, false, false, false, false, false);
}
/// Once per pass.
pub fn step(s: &mut Session, ui: &mut Ui) {
    match std::mem::take(&mut s.win.leave.state) {
        State::Idle => {
            if let Some(to) = s.win.leave.queue.front().cloned() {
                begin(s, ui, to);
            }
        }
        State::Camera(rx) => {
            // (it ends by itself: `Tether::end`. The window goes on meanwhile, so that what comes is in its album before the project is saved)
            if let Err(std::sync::mpsc::TryRecvError::Empty) = rx.try_recv() {
                s.win.leave.state = State::Camera(rx);
                return ui.repaint_after(0.05);
            }
            (s.win.leave.since, s.win.leave.camera) = (None, true);
            step(s, ui)
        }
        State::Recorded => {
            let on = s.win.leave.queue.front().is_some_and(|to| recorded(s, to));
            if on && !s.win.leave.late() {
                s.win.leave.state = State::Recorded;
                return ui.repaint_after(0.02);
            }
            if on {
                logw!("leave", "what is recorded does not end; what is on the disk stays there")
            }
            (s.win.leave.since, s.win.leave.records) = (None, on);
            step(s, ui)
        }
        State::Asked => {
            if s.win.ask.iter().any(|a| a.key == "leave") {
                s.win.leave.state = State::Asked;
            }
        }
        State::Place(t) => match t.poll() {
            Some(Some(p)) => {
                s.files.save(Some(super::verbs::document::project_file(p)));
                s.win.leave.state = State::Saving;
            }
            Some(None) => cancel(s, ui),
            None => s.win.leave.state = State::Place(t),
        },
        State::Going(rx) => {
            if rx.try_recv().is_ok() {
                done(s);
                ui.repaint();
            } else {
                s.win.leave.state = State::Going(rx);
                ui.repaint_after(0.02);
            }
        }
        State::Writing(rx) => {
            if rx.try_recv().is_ok() {
                end(s, ui);
            } else if s.win.leave.late() {
                logw!("leave", "the disk does not answer; the journal has what is not in the file");
                end(s, ui);
            } else {
                s.win.leave.state = State::Writing(rx);
                ui.repaint_after(0.05);
            }
        }
        State::Ending(gone, rx) => {
            let archiving = !s.tasks.of(crate::along::ICON).is_empty() && !s.win.leave.late();
            if gone.load(Ordering::Acquire) && !archiving && (rx.try_recv().is_ok() || s.win.leave.late()) {
                ui.plat.quit();
                // the process ends now; the overlay stays until then
                s.win.leave.state = State::Going(rx);
            } else {
                s.win.leave.state = State::Ending(gone, rx);
                ui.repaint_after(0.05);
            }
        }
        st @ State::Saving => s.win.leave.state = st,
    }
}
/// Something is recorded that ends when one goes there: a voice, which is spoken over the project that is left; a screen or a camera only when the program ends.
fn recorded(s: &Session, to: &To) -> bool {
    if *to == To::Quit { s.app.engine.recording() } else { s.app.engine.voice.busy() }
}
fn begin(s: &mut Session, ui: &mut Ui, to: To) {
    if to == To::Quit && !s.win.leave.camera && s.app.engine.tether.status().is_some() {
        let (tx, rx) = std::sync::mpsc::channel();
        let (app, here, wake) = (s.app.clone(), s.app.here(), ui.waker());
        sys::spawn("pounce.camera", sys::Qos::UserInitiated, move || {
            let c = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
            if let Err(e) = app.for_project(&here, || app.call(&c, "capture", serde_json::json!({"op": "tether", "action": "stop"}))) {
                logw!("leave", "{e:#}")
            }
            app.engine.tether.end();
            let _ = tx.send(());
            wake.wake()
        });
        (s.win.leave.state, s.win.leave.since) = (State::Camera(rx), Some(Instant::now()));
        return ui.repaint_after(0.05);
    }
    // (before it is known what there is to save)
    if recorded(s, &to) && !s.win.leave.records {
        match to {
            To::Quit => s.app.engine.end_recording(),
            _ => s.app.engine.voice.let_go(),
        }
        (s.win.leave.state, s.win.leave.since) = (State::Recorded, Some(Instant::now()));
        return ui.repaint_after(0.02);
    }
    let doc = s.app.engine.doc.clone();
    let p = doc.snapshot();
    let refused = s.files.error().filter(|e| e.0 == Path::new(&p.path));
    let older = doc.untouched() == Some(Unsaved::Older);
    let homeless = p.path.is_empty() || refused.is_some() || older;
    // (one that stays open is not left)
    let stays = matches!(to, To::Beside(_) | To::Activate(_));
    if s.open && !s.files.read_only && doc.dirty() && homeless && !s.win.leave.drop && !stays {
        let body = match (&refused, doc.position().0) {
            _ if older => tr("leave.body_older").text.into(),
            (Some((path, why)), _) => trf("leave.body_failed", &[("path", &path.to_string_lossy()), ("reason", &crate::said::why(why))]),
            (_, 0) => tr("leave.body_some").text.into(),
            (_, n) => trf("leave.body", &[("n", &n.to_string())]),
        };
        s.win.ask.push_back(Ask {
            key: "leave",
            secret: String::new(),
            title: trf("leave.title", &[("name", &Obj::Project.name(&p, None))]),
            body,
            safe: tr(if older || refused.is_some() { "leave.save_as" } else { "leave.save" }).text.into(),
            proceed: tr("leave.dont").text.into(),
            then: Box::new(|s, ui| {
                (s.win.leave.state, s.win.leave.drop) = (State::Idle, true);
                step(s, ui);
            }),
            otherwise: Some(Box::new(|s, ui| {
                let name = format!("{}.pounce", s.name(&Obj::Project));
                let t = ui.plat.save_panel(SavePanel { name, extensions: vec!["pounce".into()], ..Default::default() });
                s.win.leave.state = State::Place(t);
            })),
            cancel: Some(Box::new(cancel)),
        });
        s.win.leave.state = State::Asked;
        return;
    }
    if to == To::Quit && !s.win.leave.archives {
        let busy = s.tasks.of(crate::along::ICON);
        if !busy.is_empty() {
            let list = busy.iter().map(|t| format!("{} ({:.0} %)", t.name(), t.fraction().unwrap_or(0.0) * 100.0)).collect::<Vec<_>>().join(", ");
            s.win.ask.push_back(Ask {
                key: "leave",
                secret: String::new(),
                title: tr("leave.archive_title").text.into(),
                body: trf("leave.archive_body", &[("list", &list)]),
                safe: tr("leave.archive_keep").text.into(),
                proceed: tr("leave.quit").text.into(),
                then: Box::new(|s, ui| {
                    // (what was copied is taken away again)
                    s.tasks.of(crate::along::ICON).iter().for_each(|t| t.cancel());
                    (s.win.leave.state, s.win.leave.archives) = (State::Idle, true);
                    step(s, ui);
                }),
                otherwise: Some(Box::new(cancel)),
                cancel: None,
            });
            s.win.leave.state = State::Asked;
            return;
        }
    }
    if to == To::Quit && !s.win.leave.renders {
        let busy: Vec<_> = s.app.engine.exporter.list().into_iter().filter(|j| j.state == JobState::Running).collect();
        if let Some(first) = busy.first() {
            let short = |p: &str| file_name(p).to_string();
            let list = busy.iter().map(|j| format!("{} ({:.0} %)", short(&j.path), j.progress * 100.0)).collect::<Vec<_>>().join(", ");
            s.win.ask.push_back(Ask {
                key: "leave",
                secret: String::new(),
                title: trf("leave.quit_title", &[("name", &short(&first.path))]),
                body: trf("leave.quit_body", &[("n", &busy.len().to_string()), ("list", &list)]),
                safe: tr("leave.keep").text.into(),
                proceed: tr("leave.quit").text.into(),
                then: Box::new(|s, ui| {
                    (s.win.leave.state, s.win.leave.renders) = (State::Idle, true);
                    step(s, ui);
                }),
                otherwise: Some(Box::new(cancel)),
                cancel: None,
            });
            s.win.leave.state = State::Asked;
            return;
        }
    }
    s.keep_view();
    let (write, drop) = (!s.files.read_only && !s.win.leave.drop && (!stays || s.prefs.autosave), s.win.leave.drop);
    let then = match to {
        To::Quit => {
            s.win.leave.since = Some(Instant::now());
            if write && s.open && doc.dirty() && !p.path.is_empty() {
                s.files.save_quietly();
            } else if drop {
                s.files.forget();
            }
            s.win.leave.state = State::Writing(s.files.done());
            ui.repaint_after(0.02);
            return;
        }
        To::New => Then::New(tr("doc.untitled").text.into()),
        To::Close => Then::Close,
        To::Open(path) => Then::Open { path, any_version: false, recovery: None },
        To::OpenAnyway(path) => Then::Open { path, any_version: true, recovery: None },
        To::Locked { path, code } => Then::Open { path, any_version: false, recovery: Some(code) },
        To::Version { path, version } => Then::Version { path, version },
        To::Journal(path) => Then::Journal(path),
        To::Beside(path) => Then::Beside { path, readonly: false },
        To::ReadOnly(path) => Then::Beside { path, readonly: true },
        To::Activate(id) => Then::Activate(id),
    };
    s.files.leave(then, write, drop);
    s.win.leave.state = State::Going(s.files.done());
    ui.repaint_after(0.02);
}
/// The project is on disk: renders let go of the encoder, the session ends in order.
fn end(s: &mut Session, ui: &mut Ui) {
    // told first, so that renders end while the last files are written
    s.app.engine.exporter.close();
    s.app.engine.playback.pause();
    s.app.engine.source.pause();
    if s.real {
        s.files.write(crate::shell::layout_file(), ui.persist.save().into_bytes());
        s.files.clean();
    }
    let gone = Arc::new(AtomicBool::new(false));
    let (ex, g, wake) = (s.app.engine.exporter.clone(), gone.clone(), ui.waker());
    sys::spawn("pounce.closing", sys::Qos::UserInitiated, move || {
        ex.shutdown(pn_engine::LET_GO);
        g.store(true, Ordering::Release);
        wake.wake();
    });
    s.win.leave.state = State::Ending(gone, s.files.done());
    ui.repaint_after(0.02);
}
/// What the window shows while it is about to close; not for what is over in a moment.
pub fn overlay(s: &Session, ui: &mut Ui) {
    let Some(since) = s.win.leave.since else { return };
    let age = since.elapsed().as_secs_f32();
    if age < 0.25 {
        ui.repaint_after(0.26 - age);
        return;
    }
    let what = tr(match s.win.leave.state {
        State::Camera(_) => "leave.camera",
        State::Recorded => "open.rec",
        State::Ending(..) => "leave.encoder",
        _ => "leave.writing",
    })
    .text;
    let line = format!("{what} · {:02}:{:02}", age as u32 / 60, age as u32 % 60);
    Finishing { title: tr("leave.closing").text, line: &line }.show(ui);
    ui.repaint_after(0.25);
}
/// Conditions of the project on disk (C-16): it cannot be written, it is open somewhere else. Returns what is left of the window.
pub fn banner(s: &mut Session, ui: &mut Ui, r: &mut Rect) {
    let path = s.f.p.path.clone();
    // what is as it is on disk needs no writing
    let failed = s.files.error().filter(|e| !path.is_empty() && e.0 == Path::new(&path) && s.files.unsaved());
    // what else there is to do: another process has the file, or wrote it
    #[derive(PartialEq)]
    enum Way {
        Retry,
        Over,
        /// Moved away or deleted.
        Gone,
        /// Another project is there: it is never written over.
        Other,
        TakeOver,
    }
    let (kind, text, way) = if let Some((p, why)) = failed {
        let way = if why.contains("is not there any more") || why.contains("is in the Trash") || why.contains("which is not followed") {
            Way::Gone
        } else if why.contains("is another project now") {
            Way::Other
        } else if why.contains("changed on disk") || why.contains("names (hard links)") {
            Way::Over
        } else if why.contains("is open in") {
            Way::TakeOver
        } else {
            Way::Retry
        };
        let why = crate::said::why(&why);
        (ToastKind::Error, trf("leave.cannot", &[("path", &p.to_string_lossy()), ("reason", &why)]), way)
    } else if let Some(host) = s.win.elsewhere.as_ref().filter(|_| s.files.read_only) {
        (ToastKind::Warn, trf("leave.elsewhere", &[("host", &crate::said::holder(host))]), Way::TakeOver)
    } else {
        return;
    };
    let b = r.cut_t(28.0);
    let second = match way {
        Way::Retry => "leave.retry",
        Way::Over | Way::Gone | Way::Other => "leave.over",
        Way::TakeOver => "leave.take_over",
    };
    // a copy would leave the project without its file
    let away = matches!(way, Way::Gone | Way::Other);
    let actions = [tr(if away { "leave.save_as" } else { "leave.copy" }).text, tr(second).text];
    let actions = &actions[..if way == Way::Other { 1 } else { 2 }];
    match ui.scope("project", |ui| Banner { kind, text: &text, actions, dismiss: false }.show(ui, b)) {
        Some(0) if away => {
            let t = ui.plat.save_panel(SavePanel { name: format!("{}.pounce", s.name(&Obj::Project)), extensions: vec!["pounce".into()], ..Default::default() });
            s.win.panels.push(crate::win::Panel::SaveProject(t, s.app.here()));
        }
        Some(0) => ui.run("project.saveCopy"),
        Some(1) => match way {
            Way::Retry => s.files.save(None),
            Way::Over | Way::Gone | Way::Other => s.files.save_over(),
            Way::TakeOver if !crate::agent::reach(s, ui, crate::agent::Class::Project, "take over") => {}
            Way::TakeOver => s.files.take_over(),
        },
        _ => {}
    }
}
