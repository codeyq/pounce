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
    ("doc.archived_without", "Not in it: {names}", "未包含：{names}"),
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
    ("doc.one_project", "Only one project is open", "只打开了一个项目"),
    ("doc.no_file", "It was never saved", "尚未存储"),
    ("doc.not_shared", "The project is not shared", "项目未共享"),
    ("doc.nothing_to_lock", "Select bins, timelines, media or clips", "请选择素材箱、时间线、媒体或片段"),
    ("doc.pick_timeline", "Select another timeline in the pool", "请在媒体池中选择另一条时间线"),
    ("doc.locked_for_others", "Others cannot change {n}", "他人无法修改 {n} 项"),
    ("doc.locked_behind", "Others cannot change {n}. They have saved since: bring in their changes", "他人无法修改 {n} 项。他人之后又存储过，请合入他人的更改"),
    ("doc.lock_lost", "Others can change {names} again: this computer was not heard of for a while", "本机一段时间没有响应，他人又可以修改 {names}"),
    ("doc.unlocked", "Others can change {n} again", "他人又可以修改 {n} 项"),
    ("seal.title", "{name} is locked", "{name} 已加锁"),
    ("seal.body", "The key is in your keychain. Keep this code: it opens the project on another Mac", "密钥已存入钥匙串。请保管此恢复码，在其他 Mac 上凭它打开项目"),
    ("seal.plain", "{n} older states were kept before and are not encrypted", "之前保留的 {n} 个旧状态未加密"),
    ("seal.copy", "Copy code", "拷贝恢复码"),
    ("seal.done", "Done", "完成"),
    ("seal.off", "The project is not locked any more", "项目已解除加锁"),
    ("merge.base", "The state that both come from", "两者共同的来源状态"),
    ("merge.both", "Both changed the same things. Which hold?", "双方修改了相同内容，保留哪一方？"),
    ("merge.mine", "Keep mine", "保留我的"),
    ("merge.theirs", "Take theirs", "采用对方的"),
    ("merge.more", "and {n} more", "另有 {n} 项"),
    ("merge.came", "The changes of others are here", "已合入他人的更改"),
    ("merge.kept", "The changes of others are here. What was given up is in History, Restore points", "已合入他人的更改。未保留的内容存于“历史记录”的“还原点”中"),
    ("merge.done_kept", "Merged with {name}. What was given up is in History, Restore points", "已与 {name} 合并。未保留的内容存于“历史记录”的“还原点”中"),
    ("merge.nothing", "Nobody has saved since", "没有新的更改"),
    ("merge.done", "Merged with {name}", "已与 {name} 合并"),
    ("doc.open", "Open", "打开"),
    ("doc.no_timeline", "There is no timeline", "没有时间线"),
    ("doc.no_change", "Nothing was changed on the timeline", "时间线上没有更改"),
];

pub fn update(s: &mut Session, ui: &mut Ui) {
    let doc = s.app.engine.doc.clone();
    // (what was lost while this computer slept)
    for n in doc.shared().map_or(vec![], |x| x.news()) {
        let names = n.rsplit_once(": ").map_or(n.as_str(), |x| x.1).to_string();
        s.toast(ui, Toast::new(ToastKind::Warn, trf("doc.lock_lost", &[("names", &names)])))
    }
    // a removal from the library stands between the steps of the project
    let (last, next) = (super::taken::last(s, ui), super::taken::next(s, ui));
    ui.cmds.enable("edit.undo", if doc.can_undo() || doc.undo_stops() || last.is_some() { Ok(()) } else { Err(tr("reason.no_undo").text) });
    // (from under what others have saved, where they have: `pn_commands::undo`)
    let (undo, redo) = pn_commands::undo::labels(&doc, "person");
    ui.cmds.enable("edit.redo", if redo.is_some() || next.is_some() { Ok(()) } else { Err(tr("reason.no_redo").text) });
    let l = last.or(undo.map(|l| history::localise(&l))).map(|l| trf("doc.undo_of", &[("label", &l)]));
    ui.cmds.set_label("edit.undo", l.as_deref());
    let l = next.or(redo.map(|l| history::localise(&l))).map(|l| trf("doc.redo_of", &[("label", &l)]));
    ui.cmds.set_label("edit.redo", l.as_deref());
    let open = if s.open { Ok(()) } else { Err(tr("doc.no_project").text) };
    for id in [
        "project.saveCopy",
        "project.settings",
        "project.close",
        "project.versions",
        "project.archive",
        crate::along::CMD,
        "timeline.new",
        "media.import",
        "media.importSequence",
        "bin.new",
        "bin.import",
        "media.watch",
    ] {
        ui.cmds.enable(id, open);
    }
    let doc = &s.app.engine.doc;
    let filed = |r: &'static str| if s.f.p.path.is_empty() { Err(tr(r).text) } else { open };
    ui.cmds.enable("project.openBeside", open);
    ui.cmds.enable("project.next", if doc.several() { Ok(()) } else { Err(tr("doc.one_project").text) });
    ui.cmds.enable("project.revert", if s.files.read_only || doc.reading() { Err(tr("doc.read_only").text) } else { filed("doc.no_file") });
    ui.cmds.enable("project.seal", if doc.reading() { Err(tr("doc.read_only").text) } else { filed("doc.no_file") });
    ui.cmds.set_on("project.seal", s.f.p.sealed.is_some());
    ui.cmds.enable("project.cloud", filed("doc.no_file"));
    ui.cmds.enable("project.merge", if doc.reading() { Err(tr("doc.read_only").text) } else { open });
    let shared = doc.shared().is_some();
    ui.cmds.enable("project.share", if doc.reading() { Err(tr("doc.read_only").text) } else { filed("doc.no_file") });
    ui.cmds.set_on("project.share", shared);
    let ours = if shared { Ok(()) } else { Err(tr("doc.not_shared").text) };
    ui.cmds.enable("project.refresh", ours);
    ui.cmds.enable("project.keepFromOthers", if shared && lockable(s).is_empty() { Err(tr("doc.nothing_to_lock").text) } else { ours });
    let other = if crate::stack::others(s).is_empty() { Err(tr("stack.none").text) } else { Ok(()) };
    ui.cmds.enable("timeline.stack", other);
    ui.cmds.set_on("timeline.stack", crate::stack::shown(s).is_some());
    let picked = s.ids(crate::objects::Kind::Timeline).iter().any(|i| s.seq().is_none_or(|q| q.id != *i));
    ui.cmds.enable("timeline.toSource", if picked { Ok(()) } else { Err(tr("doc.pick_timeline").text) });
    ui.cmds.enable("project.save", if s.files.read_only { Err(tr("doc.read_only").text) } else { open });
    let tl = if s.seq().is_some() { Ok(()) } else { Err(tr("doc.no_timeline").text) };
    ui.cmds.enable("timeline.settings", tl);
    ui.cmds.enable("history.goTo", if doc.can_undo() || doc.can_redo() { Ok(()) } else { Err(tr("reason.no_undo").text) });
}
/// Once per pass: what happened on disk, with the project and with renders.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    agent::frame(s);
    // a film that is shared goes along with the others from when it is opened or shared: who lets Pounce save by itself has what others save by itself as well
    let shared = s.app.engine.doc.shared().map(|x| x.film().to_path_buf());
    if shared != s.win.along {
        s.app.along(if shared.is_some() && s.prefs.autosave { pn_commands::sharing::COMES } else { 0 });
        s.win.along = shared
    }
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
        s.app.project_event("project.opened");
        s.tl = Default::default();
        s.restore_view();
        // (the page that was open may be another one than the timeline of the file is for)
        crate::photo_desk::turn(s, ui);
        if !p.path.is_empty() && s.real {
            remember(s, &p);
        }
        ui.relayout();
    }
    reopen(s, ui);
    for (what, why) in s.tasks.untold() {
        s.refused(ui, "photo", Some(&what), &why)
    }
    crate::settings_presets::frame(s, ui);
    crate::recipes::frame(s, ui);
    crate::plugs::frame(s, ui);
    crate::nets::frame(s, ui);
    crate::voices::frame(s, ui);
    crate::providers::frame(s, ui);
    crate::cloud::frame(s, ui);
    crate::along::frame(s, ui);
    crate::macros::frame(s, ui);
    crate::surfaces::frame(s, ui);
    crate::outside::frame(s, ui);
    crate::render_presets::frame(s, ui);
    crate::hand_over::frame(s, ui);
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
    let e = &s.app.engine;
    ui.plat.stay_lit(e.playback.is_playing() || e.source.is_playing(), e.capture.busy());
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
            win::Panel::OpenBeside(t) => match t.poll() {
                Some(v) => {
                    if let Some(p) = v.into_iter().next() {
                        leave::go(s, ui, To::Beside(p))
                    }
                }
                None => keep.push(win::Panel::OpenBeside(t)),
            },
            win::Panel::OpenReadOnly(t) => match t.poll() {
                Some(v) => {
                    if let Some(p) = v.into_iter().next() {
                        leave::go(s, ui, To::ReadOnly(p))
                    }
                }
                None => keep.push(win::Panel::OpenReadOnly(t)),
            },
            win::Panel::MergeOther(t, here) => match t.poll() {
                Some(v) if s.meant(ui, &here) => {
                    if let Some(p) = v.into_iter().next() {
                        let dir = Path::new(&s.f.p.path).parent().map(Path::to_path_buf);
                        let t = ui.plat.open_panel(OpenPanel { title: tr("merge.base").text.into(), dir, ..OpenPanel::file().types(&["pounce"]) });
                        keep.push(win::Panel::MergeBase(t, here, p))
                    }
                }
                Some(_) => {}
                None => keep.push(win::Panel::MergeOther(t, here)),
            },
            win::Panel::MergeBase(t, here, other) => match t.poll() {
                Some(v) if s.meant(ui, &here) => {
                    if let Some(base) = v.into_iter().next() {
                        merge(s, ui, &base, &other, None)
                    }
                }
                Some(_) => {}
                None => keep.push(win::Panel::MergeBase(t, here, other)),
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
                Some(Some(p)) if s.meant(ui, &here) => crate::along::look(s, ui, Some(p)),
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
            win::Panel::Extension(t) => match t.poll() {
                Some(v) => {
                    if let Some(d) = v.first() {
                        crate::extensions::chosen(s, ui, d)
                    }
                }
                None => keep.push(win::Panel::Extension(t)),
            },
        }
    }
    // (an answer may have begun something else)
    keep.append(&mut s.win.panels);
    s.win.panels = keep;
}
/// What is chosen that can be kept from others: bins, timelines, media, clips.
fn lockable(s: &Session) -> Vec<String> {
    let v = s.subjects();
    v.iter().filter(|o| matches!(o, Obj::Bin(_) | Obj::Timeline(_) | Obj::Media(_) | Obj::Clip(_))).map(|o| s.addr(o)).collect()
}
/// Locked for the others, or free again when all of it was.
fn keep_from_others(s: &mut Session, ui: &mut Ui) {
    let v = lockable(s);
    let Some(x) = s.app.engine.doc.shared() else { return };
    let mine: Vec<String> = x.locks(&s.f.p).iter().filter(|h| h.mine).map(|h| format!("{}:{}", h.thing.kind, h.thing.id)).collect();
    let free = v.iter().all(|a| mine.contains(a));
    let todo: Vec<String> = v.into_iter().filter(|a| free || !mine.contains(a)).collect();
    if let Some(o) = s.run(ui, "collab", json!({"op": if free { "unlock" } else { "lock" }, "objects": todo})) {
        let behind = o.json["saved_by_others"].is_string();
        let t = trf(if free { "doc.unlocked" } else if behind { "doc.locked_behind" } else { "doc.locked_for_others" }, &[("n", &todo.len().to_string())]);
        s.toast(ui, Toast::new(if behind { ToastKind::Warn } else { ToastKind::Ok }, t))
    }
}
/// Locked with a key of the keychain: the code that opens it elsewhere is shown, and can be copied.
fn seal(s: &mut Session, ui: &mut Ui) {
    let on = s.f.p.sealed.is_none();
    let Some(o) = s.run(ui, "project", json!({"op": "seal", "on": on})) else { return };
    let Some(code) = o.json["recovery"].as_str().filter(|_| on).map(str::to_string) else {
        return s.toast(ui, Toast::new(ToastKind::Ok, tr("seal.off").text.to_string()));
    };
    let plain = o.json["plain_states"].as_u64().filter(|n| *n > 0).map_or(String::new(), |n| format!("\n{}", trf("seal.plain", &[("n", &n.to_string())])));
    s.win.ask.push_back(Ask {
        key: "seal",
        // (the code opens the project anywhere: the person's alone, as `project op=seal` gives it)
        secret: code.clone(),
        title: trf("seal.title", &[("name", &s.f.p.name)]),
        body: format!("{}\n{code}{plain}", tr("seal.body").text),
        safe: tr("seal.copy").text.into(),
        proceed: tr("seal.done").text.into(),
        then: Box::new(|_, _| {}),
        otherwise: Some(Box::new(move |_, ui| ui.plat.set_clipboard_text(&code))),
        cancel: None,
    });
}
/// The changes of others come in; where both changed a thing somebody says whose holds.
fn refresh(s: &mut Session, ui: &mut Ui, prefer: Option<&str>) {
    let mut a = json!({"op": "refresh"});
    if let Some(p) = prefer {
        a["prefer"] = json!(p)
    }
    let Some(o) = s.run(ui, "collab", a) else { return };
    if o.json["done"] == false {
        s.win.ask.push_back(Ask {
            key: "merge",
            secret: String::new(),
            title: tr("merge.both").text.into(),
            body: crate::both::changed(&s.f.p, &o.json["conflicts"]),
            safe: tr("merge.mine").text.into(),
            proceed: tr("merge.theirs").text.into(),
            then: Box::new(|s, ui| refresh(s, ui, Some("theirs"))),
            otherwise: Some(Box::new(|s, ui| refresh(s, ui, Some("mine")))),
            cancel: Some(Box::new(|_, _| {})),
        });
        return;
    }
    let t = tr(if o.json["kept"].is_array() { "merge.kept" } else if o.json["changed"] == true { "merge.came" } else { "merge.nothing" }).text;
    s.toast(ui, Toast::new(ToastKind::Ok, t.to_string()));
}
fn merge(s: &mut Session, ui: &mut Ui, base: &Path, other: &Path, prefer: Option<&'static str>) {
    let mut a = json!({"op": "merge", "base": base, "b": other, "label": format!("{} · {}", ui.cmds.label("project.merge"), short(other))});
    if let Some(p) = prefer {
        a["prefer"] = json!(p)
    }
    let Some(o) = s.run(ui, "project", a) else { return };
    if o.json["merged"] == false {
        let (b1, o1, b2, o2) = (base.to_path_buf(), other.to_path_buf(), base.to_path_buf(), other.to_path_buf());
        s.win.ask.push_back(Ask {
            key: "merge",
            secret: String::new(),
            title: tr("merge.both").text.into(),
            body: crate::both::changed(&s.f.p, &o.json["conflicts"]),
            safe: tr("merge.mine").text.into(),
            proceed: tr("merge.theirs").text.into(),
            then: Box::new(move |s, ui| merge(s, ui, &b1, &o1, Some("b"))),
            otherwise: Some(Box::new(move |s, ui| merge(s, ui, &b2, &o2, Some("a")))),
            cancel: Some(Box::new(|_, _| {})),
        });
        return;
    }
    s.toast(ui, Toast::new(ToastKind::Ok, trf(if o.json["kept"].is_array() { "merge.done_kept" } else { "merge.done" }, &[("name", &short(other))])));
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
        FileEvent::Opened(path) => {
            crate::notes::opened(s, &path);
            s.open = true;
            s.files.read_only = std::mem::take(&mut s.win.read_only_next) || s.app.engine.doc.reading();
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
                secret: String::new(),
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
            // (locked, and its key is not in this keychain: the person types its recovery code)
            if crate::notes::locked(s, &path, &reason) {
                return ui.repaint();
            }
            if let Some(t) = crate::notes::refused(s, &path, &reason, older) {
                return s.toast(ui, t);
            }
            let reason = crate::said::told(&reason);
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
pub fn archive(s: &mut Session, ui: &mut Ui, dir: PathBuf) {
    let (app, here) = (s.app.clone(), s.app.here());
    let name = trf("doc.archive", &[("name", &s.f.p.name)]);
    let (lacks, failed, known) = (s.win.stay.lacks.clone(), s.win.stay.failed.clone(), crate::along::known(s));
    s.tasks.spawn(name, crate::along::ICON, ui.waker(), move |t| {
        let (to, of) = (dir.clone(), here.clone());
        let r = made(t, app, here, dir, lacks, known);
        // (a row in the list of tasks, which is closed, is not enough)
        if let Err(e) = r.as_ref()
            && !t.cancelled()
        {
            *failed.lock() = Some((of, to, format!("{e:#}")))
        }
        r
    });
}
type Lacks = std::sync::Arc<parking_lot::Mutex<Option<(PathBuf, Vec<(String, String)>)>>>;
fn made(t: &crate::tasks::Task, app: std::sync::Arc<pn_commands::App>, here: pn_commands::bound::Here, dir: PathBuf, lacks: Lacks, known: impl Fn(&(String, String)) -> bool) -> Result<()> {
    let progress = |f: f64, m: &str| t.progress(f as f32, m);
    let cancelled = || t.cancelled();
    let c = pn_commands::Ctx { progress: &progress, cancelled: &cancelled, actor: "person" };
    let o = app.for_project(&here, || app.call(&c, "project", json!({"op": "archive", "path": dir.to_string_lossy()})))?;
    // it stays in the list of tasks with the names of what is not in it; files are told in a question of their own
    let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let left: Vec<(String, String)> = o.json["left_out"].as_array().into_iter().flatten().map(|l| (text(&l["what"]), text(&l["why"]))).collect();
    let names: Vec<String> = left.iter().map(|l| l.0.clone()).chain(o.json["fonts"].as_array().into_iter().flatten().map(text)).collect();
    if !names.is_empty() {
        t.progress(1.0, &trf("doc.archived_without", &[("names", &crate::along::some(&names))]))
    }
    let left: Vec<(String, String)> = left.into_iter().filter(|l| !known(l)).collect();
    if !left.is_empty() {
        *lacks.lock() = Some((dir, left))
    }
    Ok(())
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
    let all: Vec<String> = paths.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    let (docs, list): (Vec<String>, Vec<String>) = all.into_iter().partition(|p| super::media::document(p));
    if !docs.is_empty() {
        super::media::import(s, ui, docs, 0);
    }
    if list.is_empty() {
        return;
    }
    // (what comes is told and chosen as after a drop into the pool: a file that did not come, sound that nothing here decodes)
    let label = trf("doc.importing", &[("n", &list.len().to_string())]);
    let after = super::media::After::Imported(s.sel.to_vec());
    super::media::background_then(s, ui, &label, "import", "media_import", json!({"paths": list}), after);
}
// ------------------------------------------------------------------ questions
/// The blocking question that is first in line (C-15).
pub fn questions(s: &mut Session, ui: &mut Ui) {
    let seen = pn_ui::prelude::Id::new("questions.seen");
    let Some(a) = s.win.ask.front() else {
        *ui.state::<bool>(seen) = false;
        return;
    };
    // (one that comes by itself does not come into what they write or hold)
    if !*ui.state::<bool>(seen) && crate::hands::asks_later(ui) {
        return;
    }
    *ui.state::<bool>(seen) = true;
    let q = Question::new(a.key, &a.title, &a.body, a.safe.as_str(), a.proceed.as_str()).secret(&a.secret);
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
                name: format!("{}.pounce", s.name(&Obj::Project)),
                extensions: vec!["pounce".into()],
                ..Default::default()
            });
            s.win.panels.push(win::Panel::SaveProject(t, s.app.here()));
        }
        "project.save" => s.files.save(None),
        "project.openBeside" => {
            let t = ui.plat.open_panel(OpenPanel::file().types(&["pounce"]));
            s.win.panels.push(win::Panel::OpenBeside(t));
        }
        "project.openReadOnly" => {
            let t = ui.plat.open_panel(OpenPanel::file().types(&["pounce"]));
            s.win.panels.push(win::Panel::OpenReadOnly(t));
        }
        // (the one that was worked in before comes first in the list: pressed again and again it goes through all of them)
        "project.next" => {
            if let Some(x) = s.app.engine.doc.open_projects().last() {
                leave::go(s, ui, To::Activate(x.id))
            }
        }
        "project.revert" => {
            let label = ui.cmds.label(id);
            if s.run(ui, "project", json!({"op": "revert"})).is_some() {
                s.toast(ui, Toast::new(ToastKind::Ok, label))
            }
        }
        "project.seal" => seal(s, ui),
        "project.merge" => {
            let t = ui.plat.open_panel(OpenPanel::file().types(&["pounce"]));
            s.win.panels.push(win::Panel::MergeOther(t, s.app.here()));
        }
        "project.share" => {
            let on = s.app.engine.doc.shared().is_some();
            s.run(ui, "collab", json!({"op": if on { "unshare" } else { "share" }}));
        }
        "project.refresh" => refresh(s, ui, None),
        "project.keepFromOthers" => keep_from_others(s, ui),
        "timeline.stack" => {
            let next = match s.win.stack {
                Some(_) => None,
                None => s.ids(crate::objects::Kind::Timeline).into_iter().find(|i| s.seq().is_none_or(|q| q.id != *i)).or_else(|| crate::stack::others(s).first().map(|q| q.0)),
            };
            crate::stack::set(s, ui, next)
        }
        "timeline.toSource" => {
            if let Some(i) = s.ids(crate::objects::Kind::Timeline).into_iter().find(|i| s.seq().is_none_or(|q| q.id != *i))
                && s.show_timeline(i)
            {
                crate::stack::picked(s, i)
            }
        }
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
        "app.updates" | "app.releasePage" | "app.skipRelease" => return crate::updates::run(s, ui, id),
        id if id.starts_with("workspace.") => return crate::workspaces::run(s, ui, id),
        id if id.starts_with("macro.") => return crate::macros::run(s, ui, id),
        "capture.record" | crate::outside::LIVE => return crate::outside::run(s, ui, id),
        id if id.starts_with("surface.") || id == "connections.show" => return crate::surfaces::run(s, ui, id),
        crate::calibrate::SHOW => crate::calibrate::show(s, ui),
        "timecode.show" => {
            s.win.pop = Some(crate::win::Pop::Timecode);
            ui.repaint();
        }
        id if id.starts_with("plugin.") => return crate::plugs::run(s, ui, id),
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
            // between English and the system's language (Chinese where the system speaks English)
            use pn_ui::prelude::Lang;
            let back = Some(crate::prefs::system_language()).filter(|l| *l != Lang::En).unwrap_or(Lang::Zh);
            p.language = crate::prefs::language_value(if pn_ui::i18n::lang() == Lang::En { back } else { Lang::En });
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
        let (back, forward) = pn_commands::undo::labels(&doc, "person");
        let label = if redo { forward } else { back }.map(|l| history::localise(&l)).unwrap_or_default();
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
