//! Commands that assemble, judge and cover: the palette's way to what the panels Assemble and Inspector show.
use super::acts;
use crate::session::Session;
use crate::tasks::TaskState;
use pn_commands::Ctx;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("story.no_timeline", "No timeline is open", "没有打开的时间线"),
    ("story.no_clips", "Select clips with camera footage first", "先选中带拍摄画面的片段"),
    ("story.variants", "{n} versions follow the master as it is now", "{n} 个版本已与母版同步"),
    ("story.no_variants", "Nothing follows this timeline", "没有版本跟随这条时间线"),
    ("story.bins", "{n} smart bins", "{n} 个智能素材箱"),
    ("story.variant", "Version made", "已生成版本"),
];
#[derive(Default)]
struct State {
    said: std::sync::Arc<parking_lot::Mutex<Vec<(ToastKind, String)>>>,
}
fn state_id() -> Id {
    Id::new("story.work")
}
pub fn update(s: &mut Session, ui: &mut Ui) {
    let said: Vec<(ToastKind, String)> = std::mem::take(&mut *ui.state::<State>(state_id()).said.lock());
    for (k, t) in said {
        let p = s.app.engine.doc.snapshot();
        s.f.seq = p.active().cloned();
        s.f.p = p;
        s.toast(ui, Toast::new(k, t));
        ui.repaint();
    }
    let timeline = if s.seq().is_some() { Ok(()) } else { Err(tr("story.no_timeline").text) };
    for c in ["variant.vertical", "variant.square", "variant.update", "assemble.judge"] {
        ui.cmds.enable(c, timeline);
    }
    let clips = s.target_clips().into_iter().any(|c| s.is_video(c.id) && c.kind == pn_model::ClipKind::Media);
    ui.cmds.enable("clip.privacy", if clips { Ok(()) } else { Err(tr("story.no_clips").text) });
}
/// Runs commands in the background and says what came of them.
fn spawn(s: &mut Session, ui: &mut Ui, name: String, icon: &'static str, f: impl FnOnce(&dyn Fn(&str, serde_json::Value) -> pn_base::Result<serde_json::Value>) -> pn_base::Result<(ToastKind, String)> + Send + 'static) {
    if s.tasks.list().iter().any(|t| t.name() == name && t.state() == TaskState::Running) {
        return;
    }
    let (app, here, said) = (s.app.clone(), s.app.here(), ui.state::<State>(state_id()).said.clone());
    s.tasks.spawn(name, icon, ui.waker(), move |t| {
        let c = Ctx { actor: "person", progress: &|p, n| t.progress(p as f32, n), cancelled: &|| t.cancelled() };
        match f(&|tool, a| Ok(app.for_project(&here, || app.call(&c, tool, a))?.json)) {
            Ok(x) => said.lock().push(x),
            Err(_) if t.cancelled() => {}
            Err(e) => said.lock().push((ToastKind::Error, format!("{e:#}"))),
        }
        Ok(())
    });
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    let shape = match id {
        "variant.vertical" => Some("9:16"),
        "variant.square" => Some("1:1"),
        _ => None,
    };
    if !matches!(id, "variant.vertical" | "variant.square" | "variant.update" | "assemble.judge" | "media.autoBins" | "clip.privacy") {
        return false;
    }
    if !acts(phase) {
        return true;
    }
    let label = ui.cmds.label(id).to_string();
    match id {
        "variant.update" => spawn(s, ui, label.clone(), "duplicate", move |call| {
            let o = call("variant", json!({"op": "update", "label": label}))?;
            let n = o["updated"].as_array().map_or(0, Vec::len);
            Ok((ToastKind::Ok, trf("story.variants", &[("n", &n.to_string())])))
        }),
        "media.autoBins" => spawn(s, ui, label.clone(), "smart_bin", move |call| {
            call("assemble", json!({"op": "shots"}))?;
            let o = call("media_set", json!({"op": "bin_auto", "label": label}))?;
            let n = o["bins"].as_array().map_or(0, Vec::len);
            Ok((ToastKind::Ok, trf("story.bins", &[("n", &n.to_string())])))
        }),
        // found, shown and decided upon in the panel: nothing is covered that nobody looked at
        "clip.privacy" => {
            s.win.assemble = Some("faces");
            crate::layout::show(ui, s.page, crate::layout::PanelId::Assemble);
        }
        "assemble.judge" => {
            s.win.assemble = Some("judge");
            crate::layout::show(ui, s.page, crate::layout::PanelId::Assemble);
        }
        _ => {
            let shape = shape.unwrap_or("9:16");
            spawn(s, ui, label.clone(), "duplicate", move |call| {
                call("variant", json!({"op": "create", "shape": shape, "label": label}))?;
                Ok((ToastKind::Ok, tr("story.variant").text.into()))
            });
        }
    }
    true
}
