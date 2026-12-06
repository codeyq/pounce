//! LUT files that the project names and that are not there (G-60): known without waiting for the disk, named in the looks of the browser and on the
//! nodes, and pointed to another file (`lut.relink`).
use crate::objects::Obj;
use crate::session::Session;
use parking_lot::Mutex;
use pn_base::*;
use pn_commands::tools::luts::{Named, missing};
use pn_model::ProjectRef;
use pn_ui::i18n::Entry;
use pn_ui::prelude::{OpenPanel, SavePanel, Ticket, Toast, ToastKind, Ui, tr, trf};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::*};

pub const STRINGS: &[Entry] = &[
    ("luts.missing", "Missing LUTs", "缺失的 LUT"),
    ("luts.one", "{file} · used {n} ×", "{file} · 使用 {n} 处"),
    ("luts.relink_one", "Relink LUT {file}", "重新链接 LUT {file}"),
    ("luts.choose", "Choose file", "选择文件"),
    ("luts.done", "Relinked: {file} → {to}", "已重新链接：{file} → {to}"),
    ("luts.done_n", "{n} LUTs relinked", "已重新链接 {n} 个 LUT"),
    ("luts.left", "{n} still missing", "仍缺失 {n} 个"),
    ("luts.none", "No LUT file is missing", "没有缺失的 LUT 文件"),
    ("luts.choose_one", "Choose a LUT", "请选择一个 LUT"),
    ("luts.converted", "Written: {file}", "已写出：{file}"),
    ("luts.converted_baked", "Written: {file}. Its processes were made a table", "已写出：{file}，其运算已烘焙为表"),
];
/// LUT files as the panels take them.
const TYPES: [&str; 11] = pn_color::lut_text::FILES;
type Found = Arc<Mutex<Option<(ProjectRef, Arc<Vec<Named>>)>>>;
#[derive(Default)]
pub struct State {
    found: Found,
    busy: Arc<AtomicBool>,
    asked: Option<(ProjectRef, f64)>,
    /// The panel that asks where a LUT is to be written.
    saving: Option<(String, Ticket<Option<PathBuf>>)>,
    /// The panel that is open, and for which LUT; None: for all that are missing.
    panel: Option<(Option<String>, Ticket<Vec<PathBuf>>)>,
}
/// Seconds between two looks at the disk while the project changes.
const REST: f64 = 1.0;
/// What is missing, as far as it is known.
pub fn list(s: &Session) -> Arc<Vec<Named>> {
    s.lut_files.found.lock().as_ref().map(|f| f.1.clone()).unwrap_or_default()
}
/// Once per pass.
pub fn update(s: &mut Session, ui: &mut Ui) {
    look(s, ui);
    if let Some((lut, paths)) = s.lut_files.panel.as_ref().and_then(|(l, t)| Some((l.clone(), t.poll()?))) {
        s.lut_files.panel = None;
        if let Some(p) = paths.into_iter().next() {
            take(s, ui, lut, &p.to_string_lossy());
        }
    }
    if let Some((lut, to)) = s.lut_files.saving.as_ref().and_then(|(l, t)| Some((l.clone(), t.poll()?))) {
        s.lut_files.saving = None;
        if let Some(p) = to {
            let label = ui.cmds.label("lut.convert");
            // (the panel has asked whether a file may be replaced)
            let a = json!({"op": "convert", "lut": lut, "path": p, "overwrite": true, "label": label});
            if let Some(o) = s.run(ui, "lut", a) {
                let name = file_name(o.json["path"].as_str().unwrap_or("")).to_string();
                let text = trf(if o.json["note"].is_null() { "luts.converted" } else { "luts.converted_baked" }, &[("file", &name)]);
                s.toast(ui, Toast::new(ToastKind::Ok, text));
            }
        }
    }
    ui.cmds.enable("lut.convert", if chosen(s).is_some() { Ok(()) } else { Err(tr("luts.choose_one").text) });
    let any = !list(s).is_empty();
    ui.cmds.enable("lut.relink", if any { Ok(()) } else { Err(tr("luts.none").text) });
}
fn look(s: &mut Session, ui: &mut Ui) {
    let p = &s.f.p;
    if s.lut_files.asked.as_ref().is_some_and(|(q, _)| Arc::ptr_eq(q, p)) || s.dragging() || s.f.playing {
        return;
    }
    let now = ui.time();
    let wait = s.lut_files.asked.as_ref().map_or(0.0, |(_, at)| REST - (now - at));
    if wait > 0.0 {
        return ui.repaint_after(wait as f32 + 0.01);
    }
    if s.lut_files.busy.swap(true, AcqRel) {
        return;
    }
    s.lut_files.asked = Some((p.clone(), now));
    let (found, busy, wake, p) = (s.lut_files.found.clone(), s.lut_files.busy.clone(), ui.waker(), p.clone());
    sys::spawn("luts.missing", sys::Qos::Utility, move || {
        let v = missing(&p);
        *found.lock() = Some((p, Arc::new(v)));
        busy.store(false, Release);
        wake.wake();
    });
}
/// The missing LUT of the target: of its nodes, else the only one there is.
fn meant(s: &Session) -> Option<String> {
    let gone = list(s);
    let is = |l: &str| gone.iter().any(|n| n.lut == l);
    let node = s.target_node().and_then(|(k, n)| s.node(k, n)).map(|n| n.lut.clone()).filter(|l| is(l));
    let clip = || s.target_clip().and_then(|c| c.grade.as_ref()?.nodes.iter().map(|n| n.lut.clone()).find(|l| is(l)));
    node.or_else(clip).or_else(|| (gone.len() == 1).then(|| gone[0].lut.clone()))
}
/// The LUT that is chosen in the library.
fn chosen(s: &Session) -> Option<String> {
    s.sel.lead.as_ref().or_else(|| s.sel.iter().last()).and_then(|o| if let Obj::Lut(p) = o { Some(p.to_string()) } else { None })
}
/// `lut.convert`: asks where to.
pub fn convert(s: &mut Session, ui: &mut Ui) {
    let Some(l) = chosen(s) else { return };
    let stem = file_stem(l.strip_prefix("builtin:").unwrap_or(&l)).to_string();
    let t = ui.plat.save_panel(SavePanel { title: ui.cmds.label("lut.convert"), name: format!("{stem}.clf"), extensions: pn_color::lut_text::WRITTEN.map(String::from).to_vec(), ..Default::default() });
    s.lut_files.saving = Some((l, t));
}
/// `lut.relink`: asks for the file of the LUT that is meant, else for the folder that holds those that are missing.
pub fn run(s: &mut Session, ui: &mut Ui) {
    let lut = meant(s);
    ask(s, ui, lut);
}
/// Asks for the file of a LUT, or for the folder that holds it.
pub fn ask(s: &mut Session, ui: &mut Ui, lut: Option<String>) {
    let title = match &lut {
        Some(l) => trf("luts.relink_one", &[("file", file_name(l))]),
        None => ui.cmds.label("lut.relink"),
    };
    let mut o = OpenPanel::file().types(&TYPES).title(title);
    o.directories = true;
    let t = ui.plat.open_panel(o);
    s.lut_files.panel = Some((lut, t));
}
fn take(s: &mut Session, ui: &mut Ui, lut: Option<String>, path: &str) {
    let what = match &lut {
        Some(l) => trf("luts.relink_one", &[("file", file_name(l))]),
        None => ui.cmds.label("lut.relink"),
    };
    let mut a = json!({"op": "relink", "path": path, "label": what});
    if let Some(l) = &lut {
        a["lut"] = json!(l);
    }
    let Some(o) = s.run(ui, "lut", a) else { return };
    let done: Vec<(String, String)> =
        o.json["relinked"].as_array().into_iter().flatten().filter_map(|x| Some((x["from"].as_str()?.to_string(), x["to"].as_str()?.to_string()))).collect();
    let left = o.json["still_missing"].as_array().map_or(0, Vec::len);
    let mut text = match &done[..] {
        [(f, t)] => trf("luts.done", &[("file", file_name(f)), ("to", file_name(t))]),
        v => trf("luts.done_n", &[("n", &v.len().to_string())]),
    };
    if left > 0 {
        text += &format!(" · {}", trf("luts.left", &[("n", &left.to_string())]));
    }
    // it is known at once
    s.lut_files.asked = None;
    s.toast(ui, Toast::new(ToastKind::Ok, text));
}
/// The LUT of a node is missing.
pub fn of_node(s: &Session, o: &Obj) -> Option<String> {
    let (k, n) = s.node_of(o)?;
    let l = s.node(k, n)?.lut.clone();
    list(s).iter().any(|x| x.lut == l).then_some(l)
}
