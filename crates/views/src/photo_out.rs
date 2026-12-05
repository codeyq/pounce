//! Export of photos: settings by presets behind one button, made in the background. ⌘E writes the photos of an album again as they were written last.
use crate::session::Session;
use pn_base::{Id as Num, abs_path};
use pn_commands::tools::photo_out as presets;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

pub const STRINGS: &[Entry] = &[
    ("out.preset", "Preset", "预设"),
    ("out.own", "Own settings", "自定设置"),
    ("out.format", "Format", "格式"),
    ("out.size", "Size", "尺寸"),
    ("out.s.full", "As it is", "原尺寸"),
    ("out.s.long", "Long side {n}", "长边 {n}"),
    ("out.quality", "Quality", "质量"),
    ("out.space", "Colour space", "色彩空间"),
    ("out.sp.own", "That of the project", "与项目相同"),
    ("out.sharpen", "Sharpen for", "锐化用于"),
    ("out.sh.off", "Nothing", "不锐化"),
    ("out.sh.screen", "Screens", "屏幕"),
    ("out.sh.paper", "Paper", "打印"),
    ("out.mark", "Watermark", "水印"),
    ("out.names", "Names", "文件名"),
    ("out.says", "Metadata", "元数据"),
    ("out.m.all", "All", "全部"),
    ("out.m.camera", "Camera only", "仅相机信息"),
    ("out.m.none", "None", "不写入"),
    ("out.save", "Save as preset", "存为预设"),
    ("out.name", "Name of the preset", "预设名称"),
    ("out.go", "Export {n} photos…", "导出 {n} 张照片…"),
    ("out.go_one", "Export this photo…", "导出这张照片…"),
    ("out.which", "Which photos", "导出哪些"),
    ("out.chosen", "{n} chosen", "选中的 {n} 张"),
    ("out.every", "All {n}", "全部 {n} 张"),
    ("out.shown", "{n} shown", "筛选出的 {n} 张"),
    ("out.same_name", "As the photo", "与照片同名"),
    ("out.no_mark", "None", "无"),
    ("out.done", "{n} photos in {folder}", "已导出 {n} 张到 {folder}"),
    ("out.first", "Export photos once: then this writes them again", "先导出一次照片，之后可用此命令再次导出"),
];
const KEPT: &str = "photo.out";
const SIZES: [u32; 5] = [0, 4096, 2560, 2048, 1200];
const FORMATS: [(&str, &str); 6] = [("jpeg", "JPEG"), ("heic", "HEIC"), ("png", "PNG"), ("tiff", "TIFF 16"), ("tiff8", "TIFF 8"), ("exr", "OpenEXR")];
const SPACES: [(&str, &str); 4] = [("", "out.sp.own"), ("srgb", "sRGB"), ("display-p3", "Display P3"), ("adobe-rgb", "Adobe RGB")];
const SHARPEN: [(&str, &str); 3] = [("off", "out.sh.off"), ("screen", "out.sh.screen"), ("paper", "out.sh.paper")];
const SAYS: [(&str, &str); 3] = [("all", "out.m.all"), ("camera", "out.m.camera"), ("none", "out.m.none")];

/// What the next export is made with.
#[derive(Clone, Debug, Default, PartialEq)]
struct Settings {
    /// "" = none of them.
    preset: String,
    values: Map<String, Value>,
    /// Where the last one went, and whether it was of the whole album.
    folder: String,
    last: bool,
    name: String,
    /// All photos that are shown are meant, not only those that are chosen.
    all: bool,
    /// It was begun at the button below the settings.
    here: bool,
}
fn load(ui: &Ui) -> Settings {
    let v: Value = ui.persist.get(KEPT).and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default();
    let text = |k: &str| v[k].as_str().unwrap_or("").to_string();
    match v["values"].as_object() {
        Some(x) => Settings { preset: text("preset"), values: x.clone(), folder: text("folder"), last: v["all"].as_bool() == Some(true), ..Default::default() },
        None => Settings { preset: "full".into(), values: values_of("full"), ..Default::default() },
    }
}
fn values_of(preset: &str) -> Map<String, Value> {
    presets::presets().into_iter().find(|p| p.id == preset).map(|p| p.values).unwrap_or_default()
}
fn store(ui: &mut Ui, s: &Settings) {
    let t = json!({"preset": s.preset, "values": s.values, "folder": s.folder, "all": s.last}).to_string();
    ui.persist.set(KEPT, &t)
}
/// The settings as they stand; `put` gives them back.
fn take(ui: &mut Ui) -> Settings {
    ui.remove_state::<Settings>(Id::new("photo.out")).unwrap_or_else(|| load(ui))
}
fn put(ui: &mut Ui, x: Settings) {
    *ui.state::<Settings>(Id::new("photo.out")) = x
}
/// Photos that an export can take: the ones that are chosen, or the one that is looked at; and all that the search shows and nobody rejected.
fn meant(ui: &mut Ui, s: &Session, album: Num) -> [Vec<String>; 2] {
    let Some(q) = s.f.p.seq(album) else { return Default::default() };
    let still = |c: &pn_model::Clip| s.f.p.media.get(&c.media).is_some_and(|m| m.info.is_still());
    let chosen = crate::photo_grid::meant(s).iter().filter(|c| q.clip(c.id).is_some() && still(c)).map(|c| format!("clip:{}", c.id)).collect();
    let v = crate::photo_grid::View { folded: Default::default(), ..crate::photo_grid::view(ui).clone() };
    let all = crate::photo_grid::list(&s.f.p, q, &v).0.into_iter().filter_map(|f| f.clip).filter(|c| c.enabled && still(c)).map(|c| format!("clip:{}", c.id)).collect();
    [chosen, all]
}
/// The button of the strip, with the settings behind it.
pub fn button(ui: &mut Ui, s: &mut Session, album: Num) {
    let o = IconButton::new("export_frame", Caption::keyed("export", ui.cmds.label("photo.export").as_str())).show(ui);
    let id = o.id.child("pop");
    if o.clicked {
        // (what is looked at is what is meant, until it is said otherwise)
        let x = take(ui);
        put(ui, Settings { all: false, ..x });
        ui.toggle_popup(id, o.id)
    }
    if ui.popup_open(id) {
        ui.popup(id, &PopupOpts::new(o.rect, 320.0).side(Side::Above).align(1.0).pad(12.0), |ui| body(ui, s, album));
    }
}
fn line(ui: &mut Ui, name: &str) -> Rect {
    let mut r = ui.alloc_fill(26.0);
    let l = r.cut_l(96.0);
    ui.draw.text_in(l.inset2(0.0, 0.0), name, T11, ui.theme.text_2, Align::Left);
    r.mid_strip(22.0)
}
fn choice(ui: &mut Ui, key: &str, name: &'static str, all: &[(&str, &str)], now: &str) -> Option<String> {
    let r = line(ui, tr(name).text);
    let names: Vec<String> = all.iter().map(|x| if x.1.starts_with("out.") { tr(STRINGS.iter().find(|s| s.0 == x.1).map_or("", |s| s.0)).to_string() } else { x.1.to_string() }).collect();
    let items: Vec<Choice> = all.iter().zip(&names).map(|(x, n)| Choice::new(x.0, n)).collect();
    let mut i = all.iter().position(|x| x.0 == now).unwrap_or(0);
    let was = i;
    Dropdown::new(Caption::keyed(key, tr(name).text), &items).at(r).show(ui, &mut i);
    (i != was).then(|| all[i].0.to_string())
}
fn body(ui: &mut Ui, s: &mut Session, album: Num) {
    let mut x = take(ui);
    let before = x.clone();
    let [chosen, every] = meant(ui, s, album);
    x.all |= chosen.is_empty();
    let count = |k: &'static str, n: usize| trf(k, &[("n", &n.to_string())]);
    let searched = !crate::photo_grid::view(ui).ask.text.trim().is_empty();
    let these = if chosen.len() == 1 { tr("part.alone").to_string() } else { count("out.chosen", chosen.len()) };
    let all_of = count(if searched { "out.shown" } else { "out.every" }, every.len());
    let mut at = x.all as usize;
    let r = ui.alloc_fill(26.0);
    Segmented::new(crate::desk::cap("out.which"), &[Choice::new("chosen", &these), Choice::new("all", &all_of)]).at(r.mid_strip(22.0)).show(ui, &mut at);
    x.all = at == 1 || chosen.is_empty();
    ui.space(6.0);
    let all = presets::presets();
    let mut named: Vec<(&str, &str)> = all.iter().map(|p| (p.id.as_str(), p.names.map_or(p.name.as_str(), |n| pick(n.0, n.1)))).collect();
    named.push(("", "out.own"));
    if let Some(p) = choice(ui, "preset", "out.preset", &named, &x.preset) {
        if !p.is_empty() {
            x.values = values_of(&p)
        }
        x.preset = p
    }
    ui.space(6.0);
    let text = |v: &Map<String, Value>, k: &str, d: &str| v.get(k).and_then(Value::as_str).unwrap_or(d).to_string();
    let mut own = x.values.clone();
    for (key, name, of, d) in [("format", "out.format", &FORMATS[..], "jpeg"), ("space", "out.space", &SPACES[..], ""), ("sharpen", "out.sharpen", &SHARPEN[..], "off"), ("metadata", "out.says", &SAYS[..], "all")] {
        if let Some(v) = choice(ui, key, name, of, &text(&own, key, d)) {
            if v.is_empty() { drop(own.remove(key)) } else { drop(own.insert(key.into(), json!(v))) }
            if key == "format" && !matches!(text(&own, "format", "jpeg").as_str(), "jpeg" | "heic") {
                own.remove("quality");
            }
        }
    }
    let long = own.get("within").and_then(|w| w["long"].as_u64()).unwrap_or(0) as u32;
    let sizes: Vec<(String, String)> = SIZES.iter().copied().chain((!SIZES.contains(&long)).then_some(long)).map(|n| (n.to_string(), if n == 0 { tr("out.s.full").to_string() } else { trf("out.s.long", &[("n", &n.to_string())]) })).collect();
    let sizes: Vec<(&str, &str)> = sizes.iter().map(|x| (x.0.as_str(), x.1.as_str())).collect();
    if let Some(v) = choice(ui, "within", "out.size", &sizes, &long.to_string()) {
        match v.parse::<u32>() {
            Ok(n) if n > 0 => drop(own.insert("within".into(), json!({"long": n}))),
            _ => drop(own.remove("within")),
        }
    }
    if matches!(text(&own, "format", "jpeg").as_str(), "jpeg" | "heic") {
        let r = line(ui, tr("out.quality").text);
        let now = own.get("quality").and_then(Value::as_f64).unwrap_or(0.92) as f32 * 100.0;
        let usual = values_of(&x.preset).get("quality").and_then(Value::as_f64).map_or(92.0, |q| (q * 100.0).round() as f32);
        let d = ParamDesc::float("quality", "").range(10.0, 100.0).def(usual).decimals(0);
        for a in ui.param_at(r, &d, &ParamVal::scalar(now), ParamLook::Inline) {
            let v = match a {
                ParamAct::Set { v, .. } => v[0],
                ParamAct::Exact(v) => v as f32,
                ParamAct::Reset => usual,
                _ => continue,
            };
            own.insert("quality".into(), json!((v.round() as f64) / 100.0));
        }
    }
    for (key, name, hint) in [("watermark", "out.mark", tr("out.no_mark").text), ("name", "out.names", tr("out.same_name").text)] {
        let r = line(ui, tr(name).text);
        let mut t = text(&own, key, "");
        if TextField::new(Caption::keyed(key, tr(name).text)).placeholder(hint).at(r).show(ui, &mut t).changed {
            if t.trim().is_empty() { drop(own.remove(key)) } else { drop(own.insert(key.into(), json!(t))) }
        }
    }
    if own != x.values {
        (x.values, x.preset) = (own, String::new())
    }
    ui.space(6.0);
    if x.preset.is_empty() {
        let mut r = ui.alloc_fill(26.0);
        let b = r.cut_r(120.0);
        TextField::new(Caption::keyed("save-name", tr("out.name").text)).placeholder(tr("out.name").text).at(r.inset2(0.0, 2.0)).show(ui, &mut x.name);
        let none = x.name.trim().is_empty().then(|| tr("out.name").text);
        if Button::new(Caption::keyed("save", tr("out.save").text)).unavailable(none).at(b.inset2(4.0, 2.0)).show(ui).clicked && s.run(ui, "photo", json!({"op": "export_save", "preset": x.name.trim(), "values": x.values})).is_some() {
            x.preset = x.name.trim().to_string()
        }
        ui.space(6.0)
    }
    let n = if x.all { every.len() } else { chosen.len() };
    let r = ui.alloc_fill(28.0);
    let text = if x.all || n != 1 { count("out.go", n) } else { tr("out.go_one").to_string() };
    let go = Button::new(Caption::keyed("go", &text)).primary().at(r).show(ui).clicked;
    x.here |= go;
    if x != before {
        store(ui, &x);
        ui.relayout()
    }
    put(ui, x);
    if go {
        ui.close_popups();
        ui.run("photo.export")
    }
}
/// The folder is asked for. From a menu or a key the photos that are chosen are meant.
pub fn begin(ui: &mut Ui) {
    let x = take(ui);
    put(ui, Settings { all: x.all && x.here, here: false, ..x })
}
/// Writes the photos into a folder, in the background.
pub fn to(s: &mut Session, ui: &mut Ui, dir: &Path, album: Num, again: bool) {
    let mut x = take(ui);
    x.folder = dir.to_string_lossy().into_owned();
    x.last = if again { x.last } else { x.all };
    store(ui, &x);
    let [chosen, every] = meant(ui, s, album);
    let mut a = x.values.clone();
    let ids = if x.last || chosen.is_empty() { every } else { chosen };
    put(ui, x);
    a.insert("op".into(), json!("export"));
    a.insert("folder".into(), json!(dir));
    a.insert("ids".into(), json!(ids));
    if again {
        // (what was made of these photos the last time, and nothing else)
        a.insert("again".into(), json!(true));
    }
    let name = ui.cmds.label("photo.export").trim_end_matches('…').to_string();
    let (app, here, folder) = (s.app.clone(), s.app.here(), pn_base::file_name(&dir.to_string_lossy()).to_string());
    s.tasks.spawn(&name, "export_frame", ui.waker(), move |t| {
        let told = |f: f64, what: &str| t.progress(f as f32, what);
        let ctx = pn_commands::Ctx { progress: &told, cancelled: &|| t.cancelled(), actor: "person" };
        let o = app.for_project(&here, || app.call(&ctx, "photo", Value::Object(a)))?;
        let n = o.json["photos"].as_array().map_or(0, Vec::len);
        t.progress(1.0, &trf("out.done", &[("n", &n.to_string()), ("folder", &folder)]));
        Ok(())
    });
}
/// The same export once more.
pub fn again(s: &mut Session, ui: &mut Ui) -> bool {
    let Some(q) = s.seq().filter(|q| q.album).map(|q| q.id) else { return false };
    let x = take(ui);
    let dir: PathBuf = abs_path(&x.folder);
    let known = !x.folder.is_empty() && dir.is_dir();
    put(ui, x);
    if known {
        to(s, ui, &dir, q, true)
    } else {
        ui.set_hint(tr("out.first").text);
        ui.run("photo.export")
    }
    true
}
