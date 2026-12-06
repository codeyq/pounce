//! From Lightroom: a catalogue or presets that are chosen in a panel come in while one goes on, and the chosen photos get what stands beside them. What came is told, and
//! what could not come with it.
use crate::photo_grid;
use crate::session::Session;
use pn_commands::tools::photo_moved::said::NOT;
use pn_ui::i18n::{Entry, pick, tr, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const STRINGS: &[Entry] = &[
    ("moved.came", "Photos from Lightroom: {n}, with edits: {m}", "已从 Lightroom 导入照片：{n} 张，带有调整：{m} 张"),
    ("moved.edits", "Photos with their edits from Lightroom: {n}", "已采用 Lightroom 调整的照片：{n} 张"),
    ("moved.presets", "Presets among the saved looks: {n}", "已加入已存储外观的预设：{n} 个"),
    ("moved.not", "Not taken over: {what}", "未能导入：{what}"),
    ("moved.photos", "{what} ({n})", "{what}（{n} 张）"),
    ("moved.missing", "Photos that are not where the catalog says: {n}", "不在目录记录位置的照片：{n} 张"),
    ("moved.none", "No catalog is open whose photos are elsewhere", "没有照片不在原处的目录"),
    ("moved.where", "Choose their folder…", "选择所在文件夹…"),
    ("moved.smart", "Smart collections come without their rules: {what}", "智能收藏夹的规则未能导入：{what}"),
];
/// What is opened (a catalogue or presets), where its photos lie now, and what stands beside photos.
pub const ALL: [&str; 3] = ["photo.fromLightroom", "photo.lightroomFolder", "photo.takeOver"];
#[derive(Default)]
struct Kept {
    told: Arc<Mutex<Vec<(PathBuf, Value)>>>,
    /// The catalogue whose photos were not all found.
    last: Option<PathBuf>,
}
fn kept(ui: &mut Ui) -> &mut Kept {
    ui.state::<Kept>(Id::new("photo.moved"))
}
pub fn enable(s: &mut Session, ui: &mut Ui) {
    let all: Vec<(PathBuf, Value)> = kept(ui).told.lock().map(|mut m| m.drain(..).collect()).unwrap_or_default();
    for (f, v) in all {
        tell(s, ui, &f, &v)
    }
    let last = kept(ui).last.is_some();
    ui.cmds.enable(ALL[0], Ok(()));
    ui.cmds.enable(ALL[1], if last { Ok(()) } else { Err(tr("moved.none").text) });
    let why = if !s.seq().is_some_and(|q| q.album) { Some("day.not_album") } else if photo_grid::meant(s).is_empty() { Some("photo.none") } else { None };
    ui.cmds.enable(ALL[2], why.map_or(Ok(()), |w| Err(tr(w).text)));
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str) {
    match id {
        "photo.takeOver" => {
            let ids: Vec<String> = photo_grid::meant(s).iter().map(|c| format!("clip:{}", c.id)).collect();
            start(s, ui, ui.cmds.label(id).to_string(), PathBuf::new(), json!({"op": "take_over", "ids": ids}))
        }
        "photo.lightroomFolder" => {
            if let Some(f) = kept(ui).last.clone() {
                crate::verbs::media::ask_moved(s, ui, Some(f))
            }
        }
        _ => crate::verbs::media::ask_moved(s, ui, None),
    }
}
/// Chosen in the panel: a catalogue or presets; or (`of`) the folder where the photos of that catalogue lie now.
pub fn chosen(s: &mut Session, ui: &mut Ui, of: Option<PathBuf>, path: &str) {
    let name = |f: &Path| format!("{} · {}", ui.cmds.label(ALL[0]), pn_base::file_name(&f.to_string_lossy()));
    let (label, f, a) = match of {
        Some(f) => (name(&f), f.clone(), json!({"op": "take_over", "path": f, "folder": path})),
        None => (name(Path::new(path)), PathBuf::from(path), json!({"op": "take_over", "path": path})),
    };
    start(s, ui, label, f, a)
}
/// In the background: it takes minutes where there are many photos, and one can go on.
fn start(s: &mut Session, ui: &mut Ui, label: String, f: PathBuf, mut a: Value) {
    a["label"] = json!(label);
    let (app, here, told) = (s.app.clone(), s.app.here(), kept(ui).told.clone());
    s.tasks.spawn_told(&label, "import", ui.waker(), move |t| {
        let progress = |x: f64, what: &str| t.progress(x as f32, what);
        let ctx = pn_commands::Ctx { progress: &progress, cancelled: &|| t.cancelled(), actor: "person" };
        let mut call = |a: Value| app.for_project(&here, || app.call(&ctx, "photo", a)).map(|o| o.json);
        // (when none of its photos is where it was, a person is asked where they are)
        let mut o = Value::Null;
        if f.extension().is_some_and(|e| e == "lrcat") && a.get("folder").is_none() {
            let mut look = a.clone();
            look["dry_run"] = json!(true);
            let v = call(look)?;
            if v["there"] == 0 {
                o = v
            }
        }
        if o.is_null() {
            o = call(a)?
        }
        if let Ok(mut m) = told.lock() {
            m.push((f, o))
        }
        Ok(())
    });
}
fn tell(s: &mut Session, ui: &mut Ui, f: &Path, v: &Value) {
    let n = |k: &str| v[k].as_u64().unwrap_or(0).to_string();
    let seen = v["dry_run"] != true;
    if seen {
        let text = if v.get("presets").is_some() { trf("moved.presets", &[("n", &n("presets"))]) } else if v.get("came").is_some() { trf("moved.came", &[("n", &n("came")), ("m", &n("edits"))]) } else { trf("moved.edits", &[("n", &n("edits"))]) };
        s.toast(ui, Toast::new(ToastKind::Ok, text))
    }
    let and = pick(", ", "、");
    let not: Vec<String> = NOT.iter().filter_map(|(_, en, zh)| Some(trf("moved.photos", &[("what", pick(en, zh)), ("n", &v["not_taken_over"][*en].as_u64()?.to_string())]))).collect();
    if !not.is_empty() {
        s.toast(ui, Toast::new(ToastKind::Warn, trf("moved.not", &[("what", &not.join(and))])))
    }
    let names = |k: &str| v[k].as_array().into_iter().flatten().filter_map(Value::as_str).take(5).collect::<Vec<_>>().join(and);
    let smart = names("smart_albums_not_taken_over");
    if seen && !smart.is_empty() {
        s.toast(ui, Toast::new(ToastKind::Info, trf("moved.smart", &[("what", &smart)])))
    }
    let missing = v["missing"]["files"].as_u64();
    if v.get("catalogue").is_some() {
        kept(ui).last = missing.map(|_| f.into())
    }
    if let Some(n) = missing {
        s.toast(ui, Toast::new(ToastKind::Warn, trf("moved.missing", &[("n", &n.to_string())])).action(tr("moved.where").text, ALL[1]))
    }
}
