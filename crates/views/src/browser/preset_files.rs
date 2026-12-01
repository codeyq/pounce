//! Presets of one's own as files: the panels, and what they answer.
use crate::session::Session;
use pn_ui::i18n::trf;
use pn_ui::prelude::*;
use serde_json::json;
use std::path::PathBuf;

const EXT: &str = "pouncepresets";
#[derive(Default)]
pub struct Panels {
    open: Option<Ticket<Vec<PathBuf>>>,
    save: Option<(Vec<String>, Ticket<Option<PathBuf>>)>,
}
pub fn import(s: &mut Session, ui: &mut Ui) {
    let panel = OpenPanel { multiple: true, ..OpenPanel::file().types(&[EXT]).title(tr("browser.presets_import").text) };
    s.win.own_presets.open = Some(ui.plat.open_panel(panel));
}
pub fn export(s: &mut Session, ui: &mut Ui, keys: Vec<String>) {
    let Some(first) = keys.first() else { return };
    let name = format!("{}.{EXT}", crate::objects::preset_name(first).replace(['/', ':'], "-"));
    let panel = SavePanel { title: tr("browser.presets_export").text.into(), name, extensions: vec![EXT.into()], ..Default::default() };
    s.win.own_presets.save = Some((keys, ui.plat.save_panel(panel)));
}
/// Once per pass: answers of system panels.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    if let Some(v) = s.win.own_presets.open.as_ref().and_then(|t| t.poll()) {
        s.win.own_presets.open = None;
        for f in v {
            if let Some(o) = crate::verbs::media::library(s, ui, json!({"op": "import", "path": f})) {
                let n = o["made"].as_array().map_or(0, Vec::len);
                s.toast(ui, Toast::new(ToastKind::Ok, trf("browser.presets_imported", &[("n", &n.to_string())])));
            }
        }
        ui.relayout();
    }
    if let Some(v) = s.win.own_presets.save.as_ref().and_then(|t| t.1.poll()) {
        let Some((keys, _)) = s.win.own_presets.save.take() else { return };
        if let Some(f) = v {
            // the panel asked whether an existing file is replaced
            if crate::verbs::media::library(s, ui, json!({"op": "export", "keys": keys, "path": f, "overwrite": true})).is_some() {
                let n = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                s.toast(ui, Toast::new(ToastKind::Ok, trf("browser.presets_exported", &[("name", &n)])));
            }
        }
    }
}
