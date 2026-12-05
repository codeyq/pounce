//! Ejecting cards and disks (G-69, E-1): the button beside a volume, its menu and the palette run `media_release eject`. What stays is said with the
//! reason; what went out leaves the places, the files and the selection.
use super::media::{After, background_then};
use crate::objects::Obj;
use crate::session::Session;
use pn_commands::tools::release::{self, Kept, Stays};
use pn_engine::files::{Volume, VolumeKind};
use pn_ui::prelude::{Toast, ToastKind, Ui, tr, trf};
use serde_json::{Value, json};
use std::path::Path;

/// Can it go at all? Internal disks never do.
pub fn spare(v: &Volume) -> bool {
    v.kind != VolumeKind::Internal && v.path != "/"
}
pub fn volume(s: &Session, path: &str) -> Option<Volume> {
    s.app.engine.files.volumes()?.iter().find(|v| v.path == path).cloned()
}
/// The volume something is on; the startup disk is under everything and counts only as itself.
fn under(s: &Session, path: &str) -> Option<Volume> {
    let all = s.app.engine.files.volumes()?;
    all.iter().filter(|v| v.path == path || v.path != "/" && Path::new(path).starts_with(&v.path)).max_by_key(|v| v.path.len()).cloned()
}
/// The volume that is selected, else the one of the folder that is shown.
fn target(s: &Session) -> Option<Volume> {
    let picked = match s.sel.iter().collect::<Vec<_>>()[..] {
        [Obj::File(f)] => Some(f.to_string()),
        [] => Some(s.media.folder.to_string_lossy().into_owned()),
        _ => None,
    };
    under(s, &picked.filter(|p| !p.is_empty())?)
}
/// Why a volume cannot be ejected now, before anything is asked.
pub fn reason(s: &Session, v: &Volume) -> Option<&'static str> {
    if !spare(v) {
        Some(tr("eject.internal").text)
    } else if s.media.ejecting.contains(&v.path) {
        Some(tr("eject.under_way").text)
    } else {
        None
    }
}
/// Once per frame: is there something to eject?
pub fn update(s: &Session, ui: &mut Ui) {
    let t = target(s);
    s.agent.set_disk(t.as_ref().map_or("", |v| &v.path));
    let r = match t {
        None => Err(tr("eject.none").text),
        Some(v) => reason(s, &v).map_or(Ok(()), Err),
    };
    ui.cmds.enable("media.eject", r);
}
pub fn run(s: &mut Session, ui: &mut Ui) {
    if let Some(v) = target(s) {
        eject(s, ui, &v);
    }
}
pub fn eject(s: &mut Session, ui: &mut Ui, v: &Volume) {
    if reason(s, v).is_some() || !crate::agent::reach(s, ui, crate::agent::Class::Files, &format!("eject {}", v.path)) {
        return;
    }
    // what never goes is said at once; what uses it is asked by the command
    if let Some(x) = release::stays(&s.app, Path::new(&v.path)) {
        return stayed(s, ui, &v.name, &stays(&x));
    }
    s.media.ejecting.push(v.path.clone());
    let label = trf("eject.of", &[("name", &v.name)]);
    background_then(s, ui, &label, "eject", "media_release", json!({"volume": v.path, "eject": true}), After::Ejected(Box::new(v.clone())));
}
fn stayed(s: &mut Session, ui: &mut Ui, name: &str, why: &str) {
    s.toast(ui, Toast::new(ToastKind::Warn, trf("eject.stayed", &[("name", name), ("why", why)])));
}
fn stays(x: &Stays) -> String {
    tr(match x {
        Stays::NoVolume(_) => "eject.none",
        Stays::Internal(_) => "eject.internal",
        Stays::Kept { what, .. } => match what {
            Kept::Project => "eject.project",
            Kept::Caches => "eject.caches",
            Kept::Settings => "eject.settings",
            Kept::Pounce => "eject.pounce",
            Kept::Job(_) => "eject.job",
        },
    })
    .text
    .into()
}
/// One of the reasons of the command, in the language that is shown.
fn busy(x: &Value) -> String {
    let t = |k: &str| x[k].as_str().unwrap_or("").to_string();
    let n = |k: &str| x[k].as_u64().unwrap_or(0).to_string();
    match x["state"].as_str().unwrap_or("") {
        "playing" => tr("eject.playing").text.into(),
        "rendering" => trf("eject.rendering", &[("name", &t("name"))]),
        "reading" => trf("eject.reading", &[("name", pn_base::file_name(&t("what")))]),
        "copying" => trf(if x["direction"] == "to" { "eject.copying_to" } else { "eject.copying_from" }, &[("n", &n("done")), ("all", &n("of"))]),
        _ => trf("eject.system", &[("why", &t("says"))]),
    }
}
/// The command is done: it went out, or why not.
pub fn done(s: &mut Session, ui: &mut Ui, v: &Volume, out: Result<&Value, &str>) {
    s.media.ejecting.retain(|p| *p != v.path);
    s.app.engine.files.refresh(&v.path);
    let o = match out {
        Ok(o) => o,
        Err(e) => return stayed(s, ui, &v.name, e),
    };
    if o["ejected"].is_null() {
        let mut why: Vec<String> = vec![];
        for x in o["busy"].as_array().into_iter().flatten().map(busy) {
            if !why.contains(&x) {
                why.push(x);
            }
        }
        let more = why.len().saturating_sub(3);
        why.truncate(3);
        let sep = pn_ui::i18n::pick("; ", "；");
        let text = why.join(sep) + &if more > 0 { format!(" (+{more})") } else { String::new() };
        return stayed(s, ui, &v.name, &text);
    }
    let key = if v.kind == VolumeKind::Network { "eject.done_server" } else { "eject.done" };
    s.toast(ui, Toast::new(ToastKind::Ok, trf(key, &[("name", &v.name)])));
    // nothing points to what is not there any more
    if s.media.folder.starts_with(&v.path) {
        s.media.folder = Default::default();
    }
    let left: Vec<Obj> = s.sel.iter().filter(|o| !matches!(o, Obj::File(f) if Path::new(&**f).starts_with(&v.path))).cloned().collect();
    if left.len() != s.sel.iter().count() {
        s.sel.set(left);
    }
    ui.relayout();
}
pub const STRINGS: &[pn_ui::i18n::Entry] = &[
    ("eject", "Eject", "推出"),
    ("eject.of", "Eject {name}", "推出 {name}"),
    ("eject.done", "{name} is ejected: it can be taken out", "{name} 已推出，可以取下"),
    ("eject.done_server", "{name} is ejected", "{name} 已推出"),
    ("eject.stayed", "{name} was not ejected: {why}", "{name} 未推出：{why}"),
    ("eject.none", "Select a card or a disk", "请选择存储卡或磁盘"),
    ("eject.internal", "Internal disks are not ejected", "内置磁盘不能推出"),
    ("eject.under_way", "It is being ejected", "正在推出"),
    ("eject.project", "the project is on it", "项目文件在上面"),
    ("eject.caches", "the caches are on it", "缓存在上面"),
    ("eject.settings", "the settings of Pounce are on it", "Pounce 的设置在上面"),
    ("eject.pounce", "Pounce itself is on it", "Pounce 本身在上面"),
    ("eject.job", "a render is written to it", "有渲染正在写入"),
    ("eject.playing", "the viewer plays it; pause it first", "正在播放其中的素材，请先暂停"),
    ("eject.rendering", "{name} is being rendered from it; wait or cancel the render", "正在渲染 {name}，请等待或取消"),
    ("eject.reading", "{name} is still being read; try again in a moment", "仍在读取 {name}，请稍后再试"),
    ("eject.copying_from", "files are being copied from it ({n} of {all} done); wait or cancel the copy", "正在从中拷贝文件（{n}/{all}），请等待或取消拷贝"),
    ("eject.copying_to", "files are being copied to it ({n} of {all} done); wait or cancel the copy", "正在向其拷贝文件（{n}/{all}），请等待或取消拷贝"),
    ("eject.system", "macOS: {why}", "macOS 拒绝：{why}"),
];
