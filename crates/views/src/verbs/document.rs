//! Project, undo, application (ui-spec 7.2 Document, 7.8, 7.10). Nothing here asks before something that can be undone (G-58).
use super::acts;
use crate::files::{self, FileEvent};
use crate::layout::{self, PanelId};
use crate::leave::{self, To};
use crate::objects::Obj;
use crate::palette::{self, Scope};
use crate::session::{Page, Session};
use crate::win::{self, Ask, Pop};
use crate::{agent, history, keyboard};
use pn_base::*;
use pn_model::{JobState, Project};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::{Answer, CmdPhase, OpenPanel, Question, Reply, SavePanel, Toast, ToastKind, Ui, tr};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub const STRINGS: &[Entry] = &[
    ("doc.untitled", "Untitled", "未命名"),
    ("doc.opened", "Opened {name}", "已打开 {name}"),
    ("doc.cannot_open", "{name} cannot be opened: {reason}", "无法打开 {name}：{reason}"),
    ("doc.unkept", "Unsaved changes cannot be kept in case of a crash: {reason}", "未存储的改动无法为崩溃保留：{reason}"),
    ("doc.cannot_save", "Cannot save to {path}: {reason}", "无法存储到 {path}：{reason}"),
    ("doc.copy_saved", "Copy saved: {name}", "已存储副本：{name}"),
    ("doc.restored", "Restored to {t}", "已恢复到 {t}"),
    ("doc.show_history", "Show history", "查看历史"),
    ("doc.copy_of", "A copy of what is kept of {name} is open: saving asks for a place", "已打开 {name} 的一份留存副本：存储时会询问位置"),
    ("doc.apart", "What stood in the file is kept among its versions", "文件中原有的内容已保留在版本中"),
    ("doc.moved", "The project's file was moved: {path} is the project now", "项目文件已被移动：现在的项目文件是 {path}"),
    ("doc.archived", "Archived to {name}", "已归档到 {name}"),
    ("doc.archived_without", "Without {n} kinds of things (missing media, LUT files, pictures of stills, fonts)", "有 {n} 类内容未包含（缺失的媒体、LUT 文件、静帧画面、字体）"),
    ("doc.archive", "Archive {name}", "归档 {name}"),
    ("doc.importing", "Import {n} files", "导入 {n} 个文件"),
    ("doc.no_project", "No project is open", "没有打开的项目"),
    ("doc.read_only", "Opened read-only; save a copy instead", "以只读方式打开，请存储副本"),
    ("doc.writing", "{name} is being written", "正在写入 {name}"),
    ("doc.undo_of", "Undo {label}", "撤销 {label}"),
    ("doc.redo_of", "Redo {label}", "重做 {label}"),
    ("doc.go_to_it", "Go to it", "转到"),
    ("doc.newer_title", "Open {name}?", "打开 {name}？"),
    ("doc.newer_body", "Made by a newer version; this would be lost: {list}", "由较新版本创建，以下内容会丢失：{list}"),
    ("doc.newer_unknown", "details this version cannot read", "此版本无法读取的内容"),
    ("doc.open_read_only", "Open read-only", "只读打开"),
    ("doc.open", "Open", "打开"),
    ("doc.no_timeline", "There is no timeline", "没有时间线"),
    ("doc.no_change", "Nothing was changed on the timeline", "时间线上没有更改"),
];

pub fn update(s: &mut Session, ui: &mut Ui) {
    let doc = s.app.engine.doc.clone();
    // a removal from the library stands between the steps of the project
    let (last, next) = (super::taken::last(s, ui), super::taken::next(s, ui));
    ui.cmds.enable("edit.undo", if doc.can_undo() || last.is_some() { Ok(()) } else { Err(tr("reason.no_undo").text) });
    ui.cmds.enable("edit.redo", if doc.can_redo() || next.is_some() { Ok(()) } else { Err(tr("reason.no_redo").text) });
    let l = last.or(doc.undo_label()).map(|l| trf("doc.undo_of", &[("label", &l)]));
    ui.cmds.set_label("edit.undo", l.as_deref());
    let l = next.or(doc.redo_label()).map(|l| trf("doc.redo_of", &[("label", &l)]));
    ui.cmds.set_label("edit.redo", l.as_deref());
    let open = if s.open { Ok(()) } else { Err(tr("doc.no_project").text) };
    for id in [
        "project.saveCopy",
        "project.settings",
        "project.close",
        "project.versions",
        "project.archive",
        "timeline.new",
        "media.import",
        "media.importSequence",
        "bin.new",
        "bin.import",
        "media.watch",
    ] {
        ui.cmds.enable(id, open);
    }
    ui.cmds.enable("project.save", if s.files.read_only { Err(tr("doc.read_only").text) } else { open });
    let tl = if s.seq().is_some() { Ok(()) } else { Err(tr("doc.no_timeline").text) };
    ui.cmds.enable("timeline.settings", tl);
    ui.cmds.enable("history.goTo", if doc.can_undo() || doc.can_redo() { Ok(()) } else { Err(tr("reason.no_undo").text) });
}
/// Once per pass: what happened on disk, with the project and with renders.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    agent::frame(s);
    // what is said of a step is not said any more when it was undone
    let at = s.app.engine.doc.position();
    if at != s.win.step {
        s.win.step = at;
        if ui.toasts_of_steps() {
            let done: Vec<u64> = s.app.engine.doc.history().iter().take(at.0 + 1).map(|i| i.serial).collect();
            ui.retain_toasts(|t| done.contains(&t));
        }
    }
    s.sync_prefs();
    panels(s, ui);
    if let Some(at) = s.win.restored.take() {
        event(s, ui, FileEvent::Restored(at));
    }
    for e in s.files.events() {
        event(s, ui, e);
    }
    let p = s.f.p.clone();
    if !s.open && !(p.path.is_empty() && p.media.is_empty() && p.sequences.is_empty()) {
        // an agent, the Finder or a second start opened something
        s.open = true;
    }
    if s.project_changed() {
        s.tl = Default::default();
        s.restore_view();
        if !p.path.is_empty() && s.real {
            remember(s, &p);
        }
        ui.relayout();
    }
    reopen(s, ui);
    crate::settings_presets::frame(s, ui);
    crate::recipes::frame(s, ui);
    crate::macros::frame(s, ui);
    crate::render_presets::frame(s, ui);
    crate::browser::preset_files::frame(s, ui);
    crate::posters::frame(s, ui);
    crate::leave::step(s, ui);
    let again = s.files.tick(s.dragging(), s.real && s.prefs.autosave, s.prefs.autosave_secs);
    if let Some(t) = again {
        ui.repaint_after(t);
    }
    if s.real {
        let name = if s.open { p.name.as_str() } else { "Pounce" };
        ui.plat.set_title(name, s.files.unsaved());
    }
    renders(s, ui);
}
fn remember(s: &mut Session, p: &Project) {
    // (a file is written: not by this thread)
    let (app, path, name) = (s.app.clone(), p.path.clone(), p.name.clone());
    sys::spawn("pounce.recent", sys::Qos::UserInitiated, move || app.recent.opened(&path, &name));
    crate::posters::want(s);
}
/// The project of the last session, when the person wants it and nothing else was asked for (7.8).
fn reopen(s: &mut Session, ui: &mut Ui) {
    if !s.win.reopen || ui.frame_no() < 2 {
        return;
    }
    s.win.reopen = false;
    let last = s.app.recent.list().first().map(|r| PathBuf::from(&r.path));
    // (one that is gone stays in the list, marked)
    if let Some(p) = last.filter(|p| !s.open && p.is_file()) {
        open(s, ui, p)
    }
}
/// Renders that ended since the last look: a mark on the page switcher. The words and the Dock are the queue's (`queue::frame`).
fn renders(s: &mut Session, ui: &mut Ui) {
    let jobs = s.app.engine.exporter.list();
    let mut live = 0;
    for j in &jobs {
        let was = s.win.jobs.insert(j.key(), j.state);
        if j.state == JobState::Running || j.state == JobState::Queued {
            live += 1;
        }
        let ended = matches!(was, Some(JobState::Running | JobState::Queued)) && matches!(j.state, JobState::Done | JobState::Failed);
        if !ended {
            continue;
        }
        let bad = j.state == JobState::Failed;
        if s.page != Page::Deliver {
            s.win.deliver_dot = Some(bad || s.win.deliver_dot == Some(true));
        }
    }
    // renders, background work and agents go on while the window is hidden
    let working = live > 0 || s.tasks.running() > 0;
    let agents = s.app.activity.running() > 0 || s.agent.lively();
    ui.plat.busy(working || agents, working);
}
// ------------------------------------------------------------------ system panels
fn panels(s: &mut Session, ui: &mut Ui) {
    if s.real {
        super::view::cache_note(s, ui)
    }
    let mut keep = vec![];
    for p in std::mem::take(&mut s.win.panels) {
        match p {
            win::Panel::OpenProject(t) => match t.poll() {
                Some(v) if !v.is_empty() => open_files(s, ui, v),
                Some(_) => {}
                None => keep.push(win::Panel::OpenProject(t)),
            },
            win::Panel::SaveProject(t, here) => match t.poll() {
                Some(Some(p)) if s.meant(ui, &here) => s.files.save(Some(project_file(p))),
                Some(_) => {}
                None => keep.push(win::Panel::SaveProject(t, here)),
            },
            win::Panel::SaveCopy(t, here) => match t.poll() {
                Some(Some(p)) if s.meant(ui, &here) => {
                    s.win.copy = Some(project_file(p.clone()));
                    s.files.save_copy(project_file(p))
                }
                Some(_) => {}
                None => keep.push(win::Panel::SaveCopy(t, here)),
            },
            win::Panel::Archive(t, here) => match t.poll() {
                Some(Some(p)) if s.meant(ui, &here) => archive(s, ui, p),
                Some(_) => {}
                None => keep.push(win::Panel::Archive(t, here)),
            },
            win::Panel::CacheDir(t) => match t.poll() {
                Some(v) => {
                    if let Some(d) = v.first() {
                        let mut p = s.prefs.clone();
                        p.cache_dir = d.to_string_lossy().into_owned();
                        s.set_prefs(p);
                    }
                }
                None => keep.push(win::Panel::CacheDir(t)),
            },
            win::Panel::Cache { agreed, found } => match found.poll() {
                Some((dir, r)) => super::view::cache_found(s, ui, agreed, dir, r),
                None => keep.push(win::Panel::Cache { agreed, found }),
            },
            win::Panel::Cleared { memory, done } => match done.poll() {
                Some((dir, r)) => super::view::cache_cleared(s, ui, memory, dir, r),
                None => keep.push(win::Panel::Cleared { memory, done }),
            },
            win::Panel::KeysLoad(t) => match t.poll() {
                Some(v) => {
                    if let Some(f) = v.first() {
                        crate::settings_presets::ask(s, ui, json!({"op": "keymap_import", "path": f}))
                    }
                }
                None => keep.push(win::Panel::KeysLoad(t)),
            },
            win::Panel::KeysSave(t) => match t.poll() {
                // (the panel asked whether an existing file is replaced)
                Some(Some(p)) => crate::settings_presets::ask(s, ui, json!({"op": "keymap_export", "path": p, "overwrite": true})),
                Some(None) => {}
                None => keep.push(win::Panel::KeysSave(t)),
            },
        }
    }
    // (an answer may have begun something else)
    keep.append(&mut s.win.panels);
    s.win.panels = keep;
}
pub fn project_file(p: PathBuf) -> PathBuf {
    if p.extension().is_some_and(|e| e == "pounce") { p } else { p.with_extension("pounce") }
}
fn short(p: &Path) -> String {
    file_name(&p.to_string_lossy()).to_string()
}
fn event(s: &mut Session, ui: &mut Ui, e: FileEvent) {
    let person = |t: ToastKind, text: String| Toast::new(t, text);
    match e {
        FileEvent::Opened(_) => {
            s.open = true;
            s.files.read_only = std::mem::take(&mut s.win.read_only_next);
            s.win.elsewhere = None;
        }
        FileEvent::Left { name } => {
            let t = trf("leave.saved", &[("name", &name)]);
            s.toast(ui, person(ToastKind::Ok, t));
        }
        FileEvent::Begun => {
            s.open = true;
            s.files.read_only = false;
            s.win.elsewhere = None;
        }
        FileEvent::Closed => {
            s.open = false;
            s.files.read_only = false;
            s.win.elsewhere = None;
        }
        FileEvent::Locked(host) => {
            s.files.read_only = true;
            s.win.elsewhere = Some(host);
        }
        FileEvent::TakenOver => {
            s.files.read_only = false;
            s.win.elsewhere = None;
        }
        FileEvent::Unsaved(v) => crate::unsaved::told(s, ui, v),
        FileEvent::Copied(name) => {
            let t = trf("doc.copy_of", &[("name", &name)]);
            s.toast(ui, person(ToastKind::Info, t));
        }
        FileEvent::Apart(_) => {
            s.toast(ui, person(ToastKind::Info, tr("doc.apart").text.into()).action(tr("doc.show_history").text, "project.versions"));
        }
        FileEvent::Newer { path, lost } => {
            let name = short(&path);
            let list = if lost.is_empty() { tr("doc.newer_unknown").text.to_string() } else { lost.join(", ") };
            let (a, b) = (path.clone(), path);
            s.win.ask.push_back(Ask {
                key: "newer",
                title: trf("doc.newer_title", &[("name", &name)]),
                body: trf("doc.newer_body", &[("list", &list)]),
                safe: tr("doc.open_read_only").text.into(),
                proceed: tr("doc.open").text.into(),
                then: Box::new(move |s, ui| leave::go(s, ui, To::OpenAnyway(a))),
                otherwise: Some(Box::new(move |s, ui| {
                    s.win.read_only_next = true;
                    leave::go(s, ui, To::OpenAnyway(b))
                })),
                cancel: None,
            });
        }
        FileEvent::OpenFailed { path, reason, older } => {
            s.win.read_only_next = false;
            if let Some(t) = crate::notes::refused(s, &path, &reason, older) {
                return s.toast(ui, t);
            }
            let reason = crate::said::error(&reason).unwrap_or(reason);
            let t = trf("doc.cannot_open", &[("name", &short(&path)), ("reason", &reason)]);
            s.toast(ui, person(ToastKind::Error, t));
        }
        FileEvent::Saved { path, explicit } => {
            s.keep_view();
            leave::saved(s, ui);
            if s.win.copy.as_ref() == Some(&path) {
                s.win.copy = None;
                let t = trf("doc.copy_saved", &[("name", &short(&path))]);
                s.toast(ui, person(ToastKind::Ok, t));
            } else if explicit && s.real {
                let p = s.app.engine.doc.snapshot();
                remember(s, &p);
            } else if s.real {
                crate::posters::want(s)
            }
        }
        FileEvent::Moved(path) => {
            let t = trf("doc.moved", &[("path", &path.to_string_lossy())]);
            s.toast(ui, person(ToastKind::Info, t));
            if s.real {
                let p = s.app.engine.doc.snapshot();
                remember(s, &p);
            }
        }
        FileEvent::SaveFailed { path, reason } => {
            leave::failed(s, ui);
            // the project's own file has the banner
            if s.files.error().is_none_or(|e| e.0 != path) || s.win.copy.take_if(|c| *c == path).is_some() {
                let reason = crate::said::why(&reason);
                let t = trf("doc.cannot_save", &[("path", &path.to_string_lossy()), ("reason", &reason)]);
                s.toast(ui, person(ToastKind::Error, t).action(ui.cmds.label("project.saveCopy"), "project.saveCopy"));
            }
        }
        FileEvent::Unkept(reason) => {
            let t = trf("doc.unkept", &[("reason", &crate::said::why(&reason))]);
            s.toast(ui, person(ToastKind::Error, t).action(ui.cmds.label("project.saveCopy"), "project.saveCopy"));
        }
        FileEvent::Restored(at) => {
            let t = trf("doc.restored", &[("t", &files::clock(at))]);
            s.toast(ui, person(ToastKind::Ok, t).action(tr("doc.show_history").text, "panel.history"));
        }
        FileEvent::Archived(p) => {
            let t = trf("doc.archived", &[("name", &short(&p))]);
            s.toast(ui, person(ToastKind::Ok, t));
        }
        FileEvent::Kept(Ok(())) => s.toast(ui, person(ToastKind::Ok, tr("history.kept").text.into())),
        FileEvent::Kept(Err(e)) => s.toast(ui, person(ToastKind::Error, e)),
        FileEvent::ArchiveFailed(e) => s.toast(ui, person(ToastKind::Error, e)),
    }
}
fn archive(s: &mut Session, ui: &mut Ui, dir: PathBuf) {
    let (app, here) = (s.app.clone(), s.app.here());
    let name = trf("doc.archive", &[("name", &s.f.p.name)]);
    s.tasks.spawn(name, "archive", ui.waker(), move |t| {
        let progress = |f: f64, m: &str| t.progress(f as f32, m);
        let cancelled = || t.cancelled();
        let c = pn_commands::Ctx { progress: &progress, cancelled: &cancelled, actor: "person" };
        let o = app.for_project(&here, || app.call(&c, "project", json!({"op": "archive", "path": dir.to_string_lossy()})))?;
        // it stays in the list of tasks with what is not in it
        let n = o.json["warnings"].as_array().map_or(0, Vec::len);
        if n > 0 {
            t.progress(1.0, &trf("doc.archived_without", &[("n", &n.to_string())]))
        }
        Ok(())
    });
}
// ------------------------------------------------------------------ opening
/// An empty project at once, after the open one was left.
pub fn begin(s: &mut Session, ui: &mut Ui) {
    if s.open {
        return leave::go(s, ui, To::New);
    }
    if s.run(ui, "project", json!({"op": "new", "name": tr("doc.untitled").text})).is_none() {
        return;
    }
    s.open = true;
    s.files.read_only = false;
}
pub fn open(s: &mut Session, ui: &mut Ui, path: PathBuf) {
    leave::go(s, ui, To::Open(path));
}
/// Work that was never saved: from the journal, still without a file.
pub fn open_journal(s: &mut Session, ui: &mut Ui, path: PathBuf) {
    leave::go(s, ui, To::Journal(path));
}
/// From the Finder, the command line, the Dock or a drop: projects open, media goes into the open project or a new one.
pub fn open_files(s: &mut Session, ui: &mut Ui, paths: Vec<PathBuf>) {
    s.win.reopen = false;
    if let Some(p) = paths.iter().find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pounce"))) {
        open(s, ui, p.clone());
        return;
    }
    if paths.is_empty() {
        return;
    }
    if !s.open {
        begin(s, ui);
    }
    let (app, here) = (s.app.clone(), s.app.here());
    let n = paths.len();
    let list: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    s.tasks.spawn(trf("doc.importing", &[("n", &n.to_string())]), "import", ui.waker(), move |t| {
        let progress = |f: f64, m: &str| t.progress(f as f32, m);
        let cancelled = || t.cancelled();
        let c = pn_commands::Ctx { progress: &progress, cancelled: &cancelled, actor: "person" };
        app.for_project(&here, || app.call(&c, "media_import", json!({"paths": list}))).map(drop)
    });
}
// ------------------------------------------------------------------ questions
/// The blocking question that is first in line (C-15).
pub fn questions(s: &mut Session, ui: &mut Ui) {
    let Some(a) = s.win.ask.front() else { return };
    let q = Question::new(a.key, &a.title, &a.body, a.safe.as_str(), a.proceed.as_str());
    let r = match a.cancel {
        Some(_) => q.ask(ui, tr("ui.cancel").text),
        None => match q.show(ui) {
            Answer::None => None,
            Answer::Safe => Some(Reply::Safe),
            Answer::Proceed => Some(Reply::Proceed),
        },
    };
    let Some(r) = r else { return };
    let Some(a) = s.win.ask.pop_front() else { return };
    match r {
        Reply::Proceed => (a.then)(s, ui),
        Reply::Cancel => {
            if let Some(f) = a.cancel {
                f(s, ui)
            }
        }
        Reply::Safe => {
            if let Some(f) = a.otherwise {
                f(s, ui)
            }
        }
    }
    ui.relayout();
}
// ------------------------------------------------------------------ commands
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    if !acts(phase) {
        return false;
    }
    if let Some(n) = id.strip_prefix("recent.").and_then(|n| n.parse::<usize>().ok()) {
        if let Some(r) = s.app.recent.list().get(n) {
            open(s, ui, r.path.clone().into());
        }
        return true;
    }
    let inspect = |s: &mut Session, ui: &mut Ui, o: Obj| {
        s.click(o, None);
        layout::show(ui, s.page, PanelId::Inspector);
    };
    match id {
        "edit.undo" | "edit.redo" => s.undo(ui, id == "edit.redo"),
        "undo.goToIt" => {
            if let Some(t) = s.win.change.take() {
                s.push_back();
                s.place_playhead(t, false);
            }
        }
        "history.goTo" | "project.versions" => {
            s.win.history_tab = Some((id == "project.versions") as usize);
            layout::show(ui, s.page, PanelId::History);
        }
        "project.new" => begin(s, ui),
        "project.open" => {
            let t = ui.plat.open_panel(OpenPanel::file().types(&["pounce"]));
            s.win.panels.push(win::Panel::OpenProject(t));
        }
        "project.save" if s.f.p.path.is_empty() => {
            let t = ui.plat.save_panel(SavePanel {
                name: format!("{}.pounce", s.f.p.name),
                extensions: vec!["pounce".into()],
                ..Default::default()
            });
            s.win.panels.push(win::Panel::SaveProject(t, s.app.here()));
        }
        "project.save" => s.files.save(None),
        "project.saveCopy" => {
            let dir = Path::new(&s.f.p.path).parent().filter(|d| d.is_dir()).map(Path::to_path_buf);
            let t = ui.plat.save_panel(SavePanel {
                name: format!("{} 2.pounce", s.f.p.name),
                extensions: vec!["pounce".into()],
                dir,
                ..Default::default()
            });
            s.win.panels.push(win::Panel::SaveCopy(t, s.app.here()));
        }
        "project.archive" => {
            let t = ui.plat.save_panel(SavePanel {
                name: format!("{} {}", s.f.p.name, &sys::local_time(pn_commands::versions::unix_now() as i64)[..10]),
                ..Default::default()
            });
            s.win.panels.push(win::Panel::Archive(t, s.app.here()));
        }
        "project.close" => {
            s.win.read_only_next = false;
            leave::go(s, ui, To::Close)
        }
        "project.settings" => inspect(s, ui, Obj::Project),
        "app.settings" => inspect(s, ui, Obj::App),
        "app.manual" => return crate::manual::run(s, ui, id),
        "app.guide" => return crate::guide::run(s, ui, id),
        id if id.starts_with("workspace.") => return crate::workspaces::run(s, ui, id),
        id if id.starts_with("macro.") => return crate::macros::run(s, ui, id),
        id if id.starts_with("settings.") => return crate::settings_presets::run(s, ui, id),
        "app.about" => {
            s.win.show_about = true;
            inspect(s, ui, Obj::App);
        }
        "timeline.settings" => {
            if let Some(q) = s.seq() {
                let o = Obj::Timeline(q.id);
                inspect(s, ui, o);
            }
        }
        "timeline.new" => {
            let n = s.f.p.sequences.len() + 1;
            let name = format!("{} {n}", tr("bar.timeline").text);
            let o = s.run(ui, "timeline", json!({"op": "create", "name": name, "label": format!("{} · {name}", ui.cmds.label("timeline.new"))}));
            // the popover it was pressed in has done its work; the name is offered for typing
            ui.close_popups();
            if let Some(id) = o.and_then(|o| o.json["timeline"].as_str().and_then(|t| t.strip_prefix("timeline:")).and_then(|t| t.parse().ok())) {
                s.click(Obj::Timeline(id), None);
                // judged by what was selected before this
                ui.cmds.enable("object.edit", Ok(()));
                ui.run("object.edit");
            }
        }
        "timeline.open" => s.win.pop = Some(Pop::Timelines),
        "app.palette" => palette::open(s, Scope::All),
        "fx.add" => palette::open(s, Scope::Effects),
        "app.language" => {
            let mut p = s.prefs.clone();
            p.language = if pn_ui::i18n::lang() == pn_ui::prelude::Lang::Zh { 2 } else { 1 };
            s.set_prefs(p);
            ui.relayout();
        }
        "app.help" => s.win.keys = keyboard::Overlay::Kept,
        "app.diagnostics" => crate::diagnostics::open(s, ui),
        "app.log" => ui.plat.reveal(&diag::log_dir().join("pounce.log")),
        "app.notices" => s.win.pop = Some(Pop::Notices),
        _ => return false,
    }
    ui.repaint();
    true
}
impl Session {
    /// Undo or redo one step. The selection of that moment comes back; the playhead stays and what is out of sight is offered (G-10).
    pub fn undo(&mut self, ui: &mut Ui, redo: bool) {
        if if redo { super::taken::redo(self, ui) } else { super::taken::undo(self, ui) } {
            return;
        }
        let doc = self.app.engine.doc.clone();
        let label = if redo { doc.redo_label() } else { doc.undo_label() }.unwrap_or_default();
        let (_, serial) = doc.position();
        let before = doc.snapshot();
        if self.run(ui, "history", json!({"op": if redo { "redo" } else { "undo" }})).is_none() {
            return;
        }
        let key = if redo { doc.position().1 } else { serial };
        self.select_as(key, redo);
        self.offer_change(ui, &before, &label, redo);
    }
    /// Go to a step of the history. `drawn`: the revision of what was pressed; when the project is another one by now, nothing is done, and
    /// what was pressed is drawn anew.
    pub fn go_step(&mut self, ui: &mut Ui, i: usize, drawn: u64) {
        let doc = self.app.engine.doc.clone();
        let Some(e) = doc.history().get(i).cloned() else { return };
        let (pos, _) = doc.position();
        let before = doc.snapshot();
        if self.run(ui, "history", json!({"op": "jump", "index": i, "expect_rev": drawn})).is_none() {
            return ui.relayout();
        }
        self.select_as(e.serial, true);
        self.offer_change(ui, &before, &history::step_name(&e), i > pos);
    }
    fn offer_change(&mut self, ui: &mut Ui, before: &Project, label: &str, redo: bool) {
        let after = self.app.engine.doc.snapshot();
        self.win.change = None;
        let Some((a, b)) = changed(before, &after) else { return };
        let (t, end) = (self.f.t, b.max(a + Time(1)));
        let here = t >= a && t < end;
        let seen = self.win.rect_of(PanelId::Timeline).is_some_and(|r| {
            let (x0, x1) = (self.tl.x(a), self.tl.x(end));
            x1 > 0.0 && x0 < r.w - 120.0
        });
        if here || seen {
            return;
        }
        self.win.change = Some(a);
        let text = trf(if redo { "doc.redo_of" } else { "doc.undo_of" }, &[("label", label)]);
        self.toast(ui, Toast::new(ToastKind::Info, text).action(tr("doc.go_to_it").text, "undo.goToIt"));
    }
}
/// Extent on the active timeline of what differs between two states; None when nothing there does.
pub fn changed(a: &Project, b: &Project) -> Option<(Time, Time)> {
    let q = b.active()?;
    let p = a.sequences.get(&q.id)?;
    // clips that are the same but show something else now: a composition, media, a nested timeline that was edited
    let shown = b.timeline_changes(a, q.id).shown;
    if std::sync::Arc::ptr_eq(p, q) && shown.is_empty() {
        return None;
    }
    let mut out: Option<(Time, Time)> = None;
    let mut add = |x: Time, y: Time| out = Some(out.map_or((x, y), |(c, d)| (c.min(x), d.max(y))));
    for c in q.tracks().flat_map(|t| &t.clips).filter(|c| shown.contains(&c.id)) {
        add(c.start, c.end())
    }
    let side = |x: &pn_model::Sequence, y: &pn_model::Sequence, add: &mut dyn FnMut(Time, Time)| {
        for t in x.tracks() {
            let o = y.track(t.id);
            if o.is_some_and(|o| std::sync::Arc::ptr_eq(o, t)) {
                continue;
            }
            for c in &t.clips {
                let same =
                    o.and_then(|o| o.index_of(c.id).map(|i| &o.clips[i])).is_some_and(|d| std::sync::Arc::ptr_eq(c, d) || **c == **d);
                if !same {
                    add(c.start, c.end())
                }
            }
        }
        for m in &x.markers {
            if !y.markers.contains(m) {
                add(m.t, m.t + m.dur)
            }
        }
    };
    side(p, q, &mut add);
    side(q, p, &mut add);
    out
}
#[allow(unused)]
fn _keep(_: Value) {}

#[cfg(test)]
mod tests {
    use super::*;
    use pn_commands::{App, Ctx};
    #[test]
    fn extent_of_a_change() {
        let app = App::new(pn_engine::Engine::new());
        let c = |t: &str, a: Value| app.call(&Ctx::none(), t, a).unwrap();
        c("timeline", json!({"op": "create", "name": "T", "rate": "25"}));
        for _ in 0..3 {
            c(
                "place",
                json!({"source": {"kind": "generator", "generator": pn_model::schemas::GENERATORS[0].id, "duration": "2"}, "mode": "append"}),
            );
        }
        let before = app.engine.doc.snapshot();
        c("marker", json!({"op": "add", "at": "5", "name": "x"}));
        let after = app.engine.doc.snapshot();
        let (a, b) = changed(&before, &after).unwrap();
        assert!((a.secs(), b.secs()) == (5.0, 5.0));
        assert_eq!(changed(&after, &after), None);
        let last = after.active().unwrap().video[0].clips[2].id;
        c("edit", json!({"op": "delete", "clips": [format!("clip:{last}")]}));
        let (a, b) = changed(&after, &app.engine.doc.snapshot()).unwrap();
        assert_eq!((a.secs(), b.secs()), (4.0, 6.0));
    }
}
