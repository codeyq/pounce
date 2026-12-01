//! Render presets of one's own, by hand: the settings of the selected job (none: of the new one) are kept under a name with an icon, changed, taken away
//! and brought back, saved to a file and read from one. They stand in the list of presets of a job and in File, Quick render as. Everything goes through
//! the command `render_preset`.
use crate::queue::{differs, start};
use crate::session::Session;
use pn_base::*;
use pn_engine::export::PRESETS;
use pn_engine::job as jobs;
use pn_engine::render_presets::{self as own, UserPreset};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;
use std::path::PathBuf;

pub const STRINGS: &[Entry] = &[
    ("jobpreset.name", "Name", "名称"),
    ("jobpreset.icon", "Icon", "图标"),
    ("jobpreset.save", "Save", "存储"),
    ("jobpreset.replace", "Replace", "替换"),
    ("jobpreset.saved", "Render preset {name} saved", "已存储渲染预设 {name}"),
    ("jobpreset.updated", "Render preset {name} has these settings now", "渲染预设 {name} 已改用这些设置"),
    ("jobpreset.removed", "Render preset {name} removed", "已移除渲染预设 {name}"),
    ("jobpreset.imported", "Render preset {name} imported", "已导入渲染预设 {name}"),
    ("jobpreset.exported", "Render preset saved to {name}", "渲染预设已存储到 {name}"),
    ("jobpreset.none", "The job has no render preset of yours", "该任务没有使用我的渲染预设"),
    ("jobpreset.same", "The job is as its preset says", "该任务与预设一致"),
    ("jobpreset.not_removed", "No render preset was removed", "没有移除过渲染预设"),
];
/// Icons that a preset may have by hand; one of another name is shown as the first.
pub const ICONS: [&str; 12] = ["export", "film", "camera", "music", "image", "title", "star", "flag", "archive", "drive", "server", "loudness"];
pub fn icon(p: &UserPreset) -> &'static str {
    ICONS.iter().find(|i| **i == p.icon).unwrap_or(&ICONS[0])
}
#[derive(Default)]
pub struct Panels {
    open: Option<Ticket<Vec<PathBuf>>>,
    save: Option<(String, Ticket<Option<PathBuf>>)>,
    /// What was removed last, to be brought back.
    removed: Option<String>,
}
/// The job whose settings are meant: the one that is selected, else the new one.
fn job(s: &Session) -> pn_base::Id {
    s.selected_jobs().first().copied().unwrap_or(0)
}
fn mine(s: &Session) -> Option<UserPreset> {
    own::get(jobs::preset_of(&s.f.p, job(s))?)
}
pub fn update(s: &Session, ui: &mut Ui) {
    let timeline = if s.seq().is_some() { Ok(()) } else { Err(tr("reason.no_timeline").text) };
    let have = mine(s);
    let of_mine = if have.is_some() { Ok(()) } else { Err(tr("jobpreset.none").text) };
    // (asked of a preset of one's own only)
    let changed = have.is_some() && jobs::job(&s.f.p, job(s)).is_some_and(|j| differs(&j));
    ui.cmds.enable("job.savePreset", timeline);
    ui.cmds.enable("job.importPresets", Ok(()));
    for id in ["job.editPreset", "job.removePreset", "job.exportPreset"] {
        ui.cmds.enable(id, of_mine);
    }
    ui.cmds.enable("job.updatePreset", of_mine.and(if changed { Ok(()) } else { Err(tr("jobpreset.same").text) }));
    ui.cmds.enable("job.restorePreset", if s.win.job_presets.removed.is_some() { Ok(()) } else { Err(tr("jobpreset.not_removed").text) });
}
/// The commands; false when it is none of them.
pub fn run(s: &mut Session, ui: &mut Ui, id: &str) -> bool {
    if let Some(preset) = id.strip_prefix("quick.") {
        let label = format!("{} · {}", ui.cmds.label("job.add"), name_of(preset));
        if let Some(o) = s.run(ui, "render", json!({"op": "add", "start": false, "preset": preset, "label": label})) {
            s.f.p = s.app.engine.doc.snapshot();
            start(s, ui, pn_commands::id_of(&o.json["job"]).into_iter().collect());
        }
        return true;
    }
    let have = mine(s);
    match (id, have) {
        ("job.savePreset", _) => crate::verbs::object::open_preset(ui, None, String::new(), String::new()),
        ("job.editPreset", Some(p)) => crate::verbs::object::open_preset(ui, Some(p.id.clone()), p.name.clone(), p.icon.clone()),
        ("job.updatePreset", Some(p)) => {
            let a = json!({"op": "update", "id": p.id, "job": format!("job:{}", job(s))});
            if s.run(ui, "render_preset", a).is_some() {
                s.toast(ui, Toast::new(ToastKind::Ok, trf("jobpreset.updated", &[("name", &p.name)])));
            }
        }
        ("job.removePreset", Some(p)) => {
            if s.run(ui, "render_preset", json!({"op": "remove", "id": p.id})).is_some() {
                let undo = ui.cmds.label("job.restorePreset");
                s.win.job_presets.removed = Some(p.id.clone());
                s.toast(ui, Toast::new(ToastKind::Ok, trf("jobpreset.removed", &[("name", &p.name)])).action(&undo, "job.restorePreset"));
            }
        }
        ("job.restorePreset", _) => {
            if let Some(i) = s.win.job_presets.removed.take() {
                s.run(ui, "render_preset", json!({"op": "restore", "id": i}));
            }
        }
        ("job.importPresets", _) => {
            let title = ui.cmds.label(id);
            let panel = OpenPanel { multiple: true, ..OpenPanel::file().types(&[own::EXT]).title(title) };
            s.win.job_presets.open = Some(ui.plat.open_panel(panel));
        }
        ("job.exportPreset", Some(p)) => {
            let name = own::text(&p.id).map_or_else(|_| format!("preset.{}", own::EXT), |t| t.0);
            let panel = SavePanel { title: ui.cmds.label(id), name, extensions: vec![own::EXT.into()], ..Default::default() };
            s.win.job_presets.save = Some((p.id, ui.plat.save_panel(panel)));
        }
        ("job.editPreset" | "job.updatePreset" | "job.removePreset" | "job.exportPreset", None) => ui.set_hint(tr("jobpreset.none").text),
        _ => return false,
    }
    ui.relayout();
    true
}
/// Once per pass: answers of system panels.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    if let Some(v) = s.win.job_presets.open.as_ref().and_then(|t| t.poll()) {
        s.win.job_presets.open = None;
        for f in v {
            if let Some(o) = s.run(ui, "render_preset", json!({"op": "import", "path": f})) {
                s.toast(ui, Toast::new(ToastKind::Ok, trf("jobpreset.imported", &[("name", o.json["name"].as_str().unwrap_or(""))])));
            }
        }
        ui.relayout();
    }
    if let Some(v) = s.win.job_presets.save.as_ref().and_then(|t| t.1.poll()) {
        let Some((id, _)) = s.win.job_presets.save.take() else { return };
        if let Some(f) = v {
            // the panel asked whether an existing file is replaced
            if s.run(ui, "render_preset", json!({"op": "export", "id": id, "path": f, "overwrite": true})).is_some() {
                let n = file_name(&f.to_string_lossy()).to_string();
                s.toast(ui, Toast::new(ToastKind::Ok, trf("jobpreset.exported", &[("name", &n)])));
            }
        }
    }
}
fn name_of(id: &str) -> String {
    own::get(id).map(|p| p.name).or_else(|| PRESETS.iter().find(|p| p.id == id).map(|p| pick(p.en, p.zh).to_string())).unwrap_or_default()
}
/// File, Quick render as: one's own presets, then those of Pounce in their groups.
pub fn quick_items() -> Menu {
    let mut m = Menu::new();
    let shelf = own::shelf();
    for p in &shelf.presets {
        m = m.item(&format!("quick.{}", p.id), p.name.as_str()).icon(icon(p));
    }
    if !shelf.presets.is_empty() {
        m = m.sep();
    }
    let mut groups: Vec<&str> = vec![];
    for p in PRESETS {
        if !groups.contains(&p.group) {
            groups.push(p.group);
        }
    }
    for g in groups {
        let all = PRESETS.iter().filter(|p| p.group == g).fold(Menu::new(), |m, p| m.item(&format!("quick.{}", p.id), pick(p.en, p.zh)));
        m = m.sub(tr(crate::queue::group_key(g)).text, all);
    }
    m
}
/// Name and icon of a preset. `id` None: the settings become a new one. True: it is done.
pub fn pop(s: &mut Session, ui: &mut Ui, id: &Option<String>, name: &mut String, icon: &mut String, fresh: bool) -> bool {
    let t = ui.theme;
    let title = ui.cmds.label(if id.is_some() { "job.editPreset" } else { "job.savePreset" });
    let r = ui.alloc_fill(16.0);
    ui.draw.text_elided(r, &title, T11.weight(600), t.text_2, Align::Left, Elide::Middle);
    let fid = ui.id_of("name");
    if fresh {
        ui.set_focus(fid, true);
    }
    let enter = ui.input.peek_key().is_some_and(|k| k.key == Key::Enter);
    let f = TextField::new(Caption::keyed("name", tr("jobpreset.name").text)).placeholder(tr("jobpreset.name").text).fill().held().show(ui, name);
    if f.cancelled {
        return true;
    }
    ui.space(6.0);
    let row = ui.alloc_fill(22.0);
    let w = row.w / ICONS.len() as f32;
    for (i, k) in ICONS.iter().enumerate() {
        let r = rect(row.x + i as f32 * w, row.y, w, row.h);
        let wid = ui.make_id(("icon", i));
        let o = ui.interact(r, wid, Sense::CLICK);
        let on = icon == k;
        if on || o.hovered {
            let h = if on { 1.5 } else { ui.draw.hair() };
            ui.draw.stroke(r.centered(20.0, 20.0), R3, h, t.sel_edge);
        }
        ui.draw.icon(r, k, 14.0, if on { t.text_1 } else { t.text_2 });
        let label = format!("{} {k}", tr("jobpreset.icon"));
        ui.tooltip(&o, &label, None, None);
        ui.node(wid, ("icon", i), r, Role::Radio, &label, |n| {
            n.flag(Flags::CHECKED, on);
            n.min_hit = 14.0;
        });
        if o.clicked {
            // chosen again: none
            *icon = if on { String::new() } else { k.to_string() };
        }
    }
    ui.space(6.0);
    // a name that is taken: what the button does to it stands on it
    let taken = id.is_none() && own::shelf().presets.iter().any(|p| p.name.eq_ignore_ascii_case(name.trim()));
    let key = if taken { "jobpreset.replace" } else { "jobpreset.save" };
    let b = Button::new(tr(key)).fill().show(ui);
    if !(b.clicked || f.ended && enter) {
        return false;
    }
    let a = match id {
        Some(i) => json!({"op": "update", "id": i, "name": name.trim(), "icon": icon.as_str()}),
        None => json!({"op": "save", "name": name.trim(), "icon": icon.as_str(), "job": format!("job:{}", job(s)), "replace": taken}),
    };
    let Some(o) = s.run(ui, "render_preset", a) else { return false };
    if id.is_none() {
        // the job is of this preset now
        let j = job(s);
        s.run(ui, "render", json!({"op": "set", "job": format!("job:{j}"), "preset": o.json["id"], "label": title}));
    }
    s.toast(ui, Toast::new(ToastKind::Ok, trf("jobpreset.saved", &[("name", name.trim())])));
    true
}
