//! Export of photos: settings by presets behind one button, made in the background. ⌘E writes the photos of an album again as they were written last.
use crate::session::Session;
use pn_base::{Id as Num, abs_path};
use pn_commands::tools::photo_out as presets;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use crate::number_field::Number;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

pub const STRINGS: &[Entry] = &[
    ("out.preset", "Preset", "预设"),
    ("out.own", "Own settings", "自定设置"),
    ("out.format", "Format", "格式"),
    ("out.size", "Size", "尺寸"),
    ("out.s.full", "As it is", "原尺寸"),
    ("out.s.long", "Long side {n}", "长边 {n}"),
    ("out.s.px", "Long side in pixels", "长边像素数"),
    ("out.quality", "Quality", "质量"),
    ("out.space", "Colour space", "色彩空间"),
    ("out.sp.own", "That of the project", "与项目相同"),
    ("out.sharpen", "Sharpen for", "锐化用于"),
    ("out.sh.off", "Nothing", "不锐化"),
    ("out.sh.screen", "Screens", "屏幕"),
    ("out.sh.paper", "Paper", "打印"),
    ("out.mark", "Watermark", "水印"),
    ("out.border", "Border", "边框"),
    ("out.b.none", "None", "无"),
    ("out.b.strip", "White strip", "白色参数条"),
    ("out.b.strip_dark", "Black strip", "黑色参数条"),
    ("out.b.white", "White", "白边"),
    ("out.b.black", "Black", "黑边"),
    ("out.b.blur", "Blurred photo", "模糊背景"),
    ("out.b.instant", "Instant film", "拍立得"),
    ("out.shape", "Aspect", "比例"),
    ("out.sh.own", "As the photo", "随照片"),
    ("out.words", "Text", "文字"),
    ("out.words_own", "Camera and settings", "相机和拍摄参数"),
    ("out.look", "How it will look", "效果预览"),
    ("out.names", "Names", "文件名"),
    ("out.says", "Metadata", "元数据"),
    ("out.m.all", "All", "全部"),
    ("out.m.camera", "Camera only", "仅相机信息"),
    ("out.m.none", "None", "不写入"),
    ("out.save", "Save as preset", "存为预设"),
    ("out.name", "Name of the preset", "预设名称"),
    ("out.go", "Render {n} photos…", "渲染 {n} 张照片…"),
    ("out.go_one", "Render this photo…", "渲染这张照片…"),
    ("out.which", "Which photos", "渲染哪些"),
    ("out.chosen", "{n} chosen", "选中的 {n} 张"),
    ("out.every", "All {n}", "全部 {n} 张"),
    ("out.shown", "{n} shown", "筛选出的 {n} 张"),
    ("out.same_name", "As the photo", "与照片同名"),
    ("out.no_mark", "None", "无"),
    ("out.queued", "{n} photos are in the render queue", "{n} 张照片已加入渲染队列"),
    ("out.queued_one", "1 photo is in the render queue", "1 张照片已加入渲染队列"),
    ("out.queued_but", "{n} photos are in the render queue. Missing: {names}", "{n} 张照片已加入渲染队列。找不到：{names}"),
    ("out.queued_one_but", "1 photo is in the render queue. Missing: {names}", "1 张照片已加入渲染队列。找不到：{names}"),
];
const KEPT: &str = "photo.out";
const SIZES: [u32; 5] = [0, 4096, 2560, 2048, 1200];
/// The long side that can be asked for.
const LEAST: u32 = 16;
const MOST: u32 = 16_384;
const FORMATS: [(&str, &str); 7] = [("jpeg", "JPEG"), ("heic", "HEIC"), ("avif", "AVIF"), ("png", "PNG"), ("tiff", "TIFF 16"), ("tiff8", "TIFF 8"), ("exr", "OpenEXR")];
/// The last two are HDR: a file of eight bits has no room for them.
const SPACES: [(&str, &str); 6] = [("", "out.sp.own"), ("srgb", "sRGB"), ("display-p3", "Display P3"), ("adobe-rgb", "Adobe RGB"), ("pq", "HDR PQ"), ("hlg", "HDR HLG")];
const SHARPEN: [(&str, &str); 3] = [("off", "out.sh.off"), ("screen", "out.sh.screen"), ("paper", "out.sh.paper")];
const BORDERS: [(&str, &str); 7] = [("none", "out.b.none"), ("strip", "out.b.strip"), ("strip_dark", "out.b.strip_dark"), ("white", "out.b.white"), ("black", "out.b.black"), ("blur", "out.b.blur"), ("instant", "out.b.instant")];
const SHAPES: [(&str, &str); 8] = [("", "out.sh.own"), ("1:1", "1:1"), ("4:5", "4:5"), ("3:4", "3:4"), ("9:16", "9:16"), ("4:3", "4:3"), ("3:2", "3:2"), ("16:9", "16:9")];
const SAYS: [(&str, &str); 3] = [("all", "out.m.all"), ("camera", "out.m.camera"), ("none", "out.m.none")];

/// What the next export is made with.
#[derive(Clone, Debug, Default, PartialEq)]
struct Settings {
    /// "" = none of them.
    preset: String,
    /// The one that the values were changed from.
    from: String,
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
/// Photos that an export can take: the ones that are chosen, or the one that is looked at; and all that the search shows and nobody rejected. Both
/// in the order in which they are shown.
pub(crate) fn meant(ui: &mut Ui, s: &Session, album: Num) -> [Vec<String>; 2] {
    let Some(q) = s.f.p.seq(album) else { return Default::default() };
    let still = |c: &pn_model::Clip| s.f.p.media.get(&c.media).is_some_and(|m| m.info.is_still());
    let v = crate::photo_grid::View { folded: Default::default(), ..crate::photo_grid::view(ui).clone() };
    let shown = crate::photo_grid::list(&s.f.p, q, &v).0;
    let at: std::collections::HashMap<Num, usize> = shown.iter().enumerate().filter_map(|(i, f)| Some((f.clip.as_ref()?.id, i))).collect();
    let mut chosen: Vec<_> = crate::photo_grid::meant(s).into_iter().filter(|c| still(c)).collect();
    chosen.sort_by_key(|c| at.get(&c.id).copied().unwrap_or(usize::MAX));
    let chosen = chosen.iter().map(|c| format!("clip:{}", c.id)).collect();
    let all = shown.into_iter().filter_map(|f| f.clip).filter(|c| c.enabled && still(c)).map(|c| format!("clip:{}", c.id)).collect();
    [chosen, all]
}
/// The button of the strip, with the settings behind it.
pub fn button(ui: &mut Ui, s: &mut Session, album: Num) {
    let o = IconButton::new("export_frame", Caption::keyed("export", ui.cmds.label("photo.export").as_str())).show(ui);
    let id = o.id.child("pop");
    if std::mem::take(ui.state::<bool>(asked())) {
        ui.open_popup(id, o.id)
    }
    if o.clicked {
        // (what is looked at is what is meant, until it is said otherwise)
        let x = take(ui);
        put(ui, Settings { all: false, ..x });
        ui.toggle_popup(id, o.id)
    }
    if ui.popup_open(id) {
        ui.popup(id, &PopupOpts::new(o.rect, 320.0).side(Side::Above).align(1.0).pad(12.0), |ui| body(ui, s, album));
    }
    crate::photo_print::ui(ui, s, album, o.id, o.rect);
    crate::photo_collage::ui(ui, s, album, o.id, o.rect);
    crate::photo_document::ui(ui, s, album, o.id, o.rect)
}
pub(crate) fn line(ui: &mut Ui, name: &str) -> Rect {
    let mut r = ui.alloc_fill(26.0);
    let l = r.cut_l(96.0);
    ui.draw.text_in(l.inset2(0.0, 0.0), name, T11, ui.theme.text_2, Align::Left);
    r.mid_strip(22.0)
}
pub(crate) fn choice(ui: &mut Ui, key: &str, name: &'static str, all: &[(&str, &str)], now: &str) -> Option<String> {
    let r = line(ui, tr(name).text);
    let names: Vec<String> = all.iter().map(|x| if x.1.starts_with("out.") { tr(STRINGS.iter().find(|s| s.0 == x.1).map_or("", |s| s.0)).to_string() } else { x.1.to_string() }).collect();
    let items: Vec<Choice> = all.iter().zip(&names).map(|(x, n)| Choice::new(x.0, n)).collect();
    let mut i = all.iter().position(|x| x.0 == now).unwrap_or(0);
    let was = i;
    Dropdown::new(Caption::keyed(key, tr(name).text), &items).at(r).show(ui, &mut i);
    (i != was).then(|| all[i].0.to_string())
}
fn count(k: &'static str, n: usize) -> String {
    trf(k, &[("n", &n.to_string())])
}
/// Which photos are meant: so many that are chosen, or all that are shown. Returns their number.
pub(crate) fn which(ui: &mut Ui, all: &mut bool, chosen: usize, every: usize) -> usize {
    let searched = !crate::photo_grid::view(ui).ask.text.trim().is_empty();
    let these = if chosen == 1 { tr("part.alone").to_string() } else { count("out.chosen", chosen) };
    let all_of = count(if searched { "out.shown" } else { "out.every" }, every);
    let mut at = (*all || chosen == 0) as usize;
    let r = ui.alloc_fill(26.0);
    Segmented::new(crate::desk::cap("out.which"), &[Choice::new("chosen", &these), Choice::new("all", &all_of)]).at(r.mid_strip(22.0)).show(ui, &mut at);
    *all = at == 1 || chosen == 0;
    if *all { every } else { chosen }
}
fn body(ui: &mut Ui, s: &mut Session, album: Num) {
    let mut x = take(ui);
    let before = x.clone();
    let [chosen, every] = meant(ui, s, album);
    let n = which(ui, &mut x.all, chosen.len(), every.len());
    ui.space(6.0);
    let all = presets::presets();
    let mut named: Vec<(&str, &str)> = all.iter().map(|p| (p.id.as_str(), p.names.map_or(p.name.as_str(), |n| pick(n.0, n.1)))).collect();
    named.push(("", "out.own"));
    if let Some(p) = choice(ui, "preset", "out.preset", &named, &x.preset) {
        if !p.is_empty() {
            x.values = values_of(&p)
        }
        (x.preset, x.from) = (p.clone(), p)
    }
    ui.space(6.0);
    let mut own = x.values.clone();
    rows(ui, &mut own, &x.preset);
    if own != x.values {
        // (values that are those of the preset again are the preset: a text that Esc takes back)
        let was = if x.preset.is_empty() { std::mem::take(&mut x.from) } else { std::mem::take(&mut x.preset) };
        let same = !was.is_empty() && own == values_of(&was);
        (x.values, x.preset, x.from) = (own, if same { was.clone() } else { String::new() }, was)
    }
    ui.space(6.0);
    seen(ui, s, &x.values, if x.all { every.first() } else { chosen.first().or(every.first()) });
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
    let r = ui.alloc_fill(28.0);
    let text = if n != 1 { count("out.go", n) } else { tr("out.go_one").to_string() };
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
/// How the first photo would be written: made beside the window, again whenever something of it changes.
#[derive(Default)]
struct Seen {
    /// What is being made, and what is shown.
    making: String,
    shown: Option<(String, pn_gpu::Tex)>,
    /// What could not be made, and why.
    failed: (String, String),
    came: std::sync::Arc<parking_lot::Mutex<Option<(String, Result<pn_media::Image, String>)>>>,
}
fn seen(ui: &mut Ui, s: &Session, values: &Map<String, Value>, photo: Option<&String>) {
    let framed = ["border", "border_shape"].iter().any(|k| values.contains_key(*k));
    let Some(clip) = photo.and_then(|p| p.strip_prefix("clip:")?.parse::<Num>().ok()).filter(|_| framed) else { return };
    let of: Map<String, Value> = values.iter().filter(|v| ["border", "border_shape", "border_words", "watermark", "watermark_position", "watermark_size", "watermark_opacity"].contains(&v.0.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect();
    // (the settings have room in every window)
    let r = ui.alloc_fill((ui.screen().h - 560.0).clamp(96.0, 190.0));
    let long = (r.w.max(r.h) * ui.draw.scale).round().max(64.0) as u32;
    let key = format!("{clip} {} {long} {}", s.f.rev, Value::Object(of.clone()));
    let (app, here) = (s.app.clone(), s.app.here());
    // (why not is said where it is rendered)
    preview(ui, Id::new("photo.out.seen"), r, key, move || app.for_project(&here, || pn_gpu::autorelease(|| pn_commands::tools::photo_look(&app, clip, of, long))));
    ui.space(8.0)
}
/// A picture that is made in the background. `key`: what it is of. Why there is none, if that is so.
pub(crate) fn preview(ui: &mut Ui, id: Id, r: Rect, key: String, make: impl FnOnce() -> pn_base::Result<pn_media::Image> + Send + 'static) -> Option<String> {
    let mut x = ui.remove_state::<Seen>(id).unwrap_or_default();
    if let Some((k, i)) = x.came.lock().take() {
        x.making.clear();
        match i {
            Ok(i) => {
                let px: Vec<u8> = i.px.iter().flat_map(|p| [p[0], p[1], p[2], 1.0].map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
                x.shown = Some((k, pn_gpu::gpu().main.texture_from(i.w, i.h, pn_gpu::fmt::RGBA8, &px)))
            }
            Err(e) => x.failed = (k, e),
        }
    }
    let failed = (x.failed.0 == key).then(|| x.failed.1.clone());
    let now = x.shown.as_ref().is_some_and(|v| v.0 == key) || failed.is_some();
    if !now && x.making.is_empty() {
        x.making = key.clone();
        let (wake, came) = (ui.waker(), x.came.clone());
        pn_base::sys::spawn("pounce.photo.look", pn_base::sys::Qos::UserInitiated, move || {
            *came.lock() = Some((key, make().map_err(|e| format!("{e:#}"))));
            wake.wake()
        });
    }
    let node = ui.make_id("look");
    ui.draw.rrect(r, R4, ui.theme.bg_well);
    if let (Some((_, t)), None) = (&x.shown, &failed) {
        ui.draw.image(crate::desk::fit_picture(r.inset(8.0), t), t, &ImageOpts { opaque: true, ..Default::default() })
    }
    ui.node(node, "look", r, Role::Image, tr("out.look").text, |_| {});
    *ui.state::<Seen>(id) = x;
    failed
}
/// What photos are written as: format, colour space, sharpening, metadata, size, quality, watermark, names. Of the popover, and of a job in the Inspector.
pub(crate) fn rows(ui: &mut Ui, out: &mut Map<String, Value>, preset: &str) {
    let text = |v: &Map<String, Value>, k: &str, d: &str| v.get(k).and_then(Value::as_str).unwrap_or(d).to_string();
    let mut own = out.clone();
    let deep = |v: &Map<String, Value>| !matches!(text(v, "format", "jpeg").as_str(), "jpeg" | "png8" | "tiff8");
    let spaces = if deep(&own) { &SPACES[..] } else { &SPACES[..4] };
    for (key, name, of, d) in [("format", "out.format", &FORMATS[..], "jpeg"), ("space", "out.space", spaces, ""), ("sharpen", "out.sharpen", &SHARPEN[..], "off"), ("metadata", "out.says", &SAYS[..], "all")] {
        if let Some(v) = choice(ui, key, name, of, &text(&own, key, d)) {
            if v.is_empty() { drop(own.remove(key)) } else { drop(own.insert(key.into(), json!(v))) }
            if key == "format" && !matches!(text(&own, "format", "jpeg").as_str(), "jpeg" | "heic" | "avif") {
                own.remove("quality");
            }
            if !deep(&own) && matches!(text(&own, "space", "").as_str(), "pq" | "hlg") {
                own.remove("space");
            }
        }
    }
    let long = own.get("within").and_then(|w| w["long"].as_f64()).unwrap_or(0.0) as u32;
    let sizes: Vec<(String, String)> = SIZES.iter().copied().chain((!SIZES.contains(&long)).then_some(long)).map(|n| (n.to_string(), if n == 0 { tr("out.s.full").to_string() } else { trf("out.s.long", &[("n", &n.to_string())]) })).collect();
    let sizes: Vec<(&str, &str)> = sizes.iter().map(|x| (x.0.as_str(), x.1.as_str())).collect();
    let mut r = line(ui, tr("out.size").text);
    let field = r.cut_r(76.0);
    r.cut_r(4.0);
    let items: Vec<Choice> = sizes.iter().map(|x| Choice::new(x.0, x.1)).collect();
    let now = sizes.iter().position(|x| x.0 == long.to_string()).unwrap_or(0);
    let mut at = now;
    Dropdown::new(Caption::keyed("within", tr("out.size").text), &items).at(r).show(ui, &mut at);
    let mut to = (at != now).then(|| sizes[at].0.parse::<u32>().unwrap_or(0));
    // (a size of one's own is typed; `—`, and put back: as it is)
    let own_size = Number::new("within-px", tr("out.s.px").text, (LEAST as f64, MOST as f64)).soft(256.0, 8192.0);
    if let Some(x) = own_size.show(ui, field, (long != 0).then_some(long as f64)) {
        to = Some(x.v.unwrap_or(0.0) as u32)
    }
    match to.filter(|n| *n != long) {
        Some(0) => drop(own.remove("within")),
        Some(n) => drop(own.insert("within".into(), json!({"long": n}))),
        None => {}
    }
    if matches!(text(&own, "format", "jpeg").as_str(), "jpeg" | "heic" | "avif") {
        let r = line(ui, tr("out.quality").text);
        let now = own.get("quality").and_then(Value::as_f64).unwrap_or(0.92) as f32 * 100.0;
        let usual = values_of(preset).get("quality").and_then(Value::as_f64).map_or(92.0, |q| (q * 100.0).round() as f32);
        let quality = Number::new("quality", tr("out.quality").text, (10.0, 100.0)).usual(usual as f64).slider();
        if let Some(v) = quality.show(ui, r, Some(now as f64)).and_then(|x| x.v) {
            own.insert("quality".into(), json!(v.round() / 100.0));
        }
    }
    for (key, name, of, d) in [("border", "out.border", &BORDERS[..], "none"), ("border_shape", "out.shape", &SHAPES[..], "")] {
        if let Some(v) = choice(ui, key, name, of, &text(&own, key, d)) {
            if v == d { drop(own.remove(key)) } else { drop(own.insert(key.into(), json!(v))) }
        }
    }
    let framed = own.contains_key("border");
    for (key, name, hint) in [("border_words", "out.words", tr("out.words_own").text), ("watermark", "out.mark", tr("out.no_mark").text), ("name", "out.names", tr("out.same_name").text)] {
        if key == "border_words" && !framed {
            continue;
        }
        let r = line(ui, tr(name).text);
        let mut t = text(&own, key, "");
        if TextField::new(Caption::keyed(key, tr(name).text)).placeholder(hint).at(r).show(ui, &mut t).changed {
            if t.trim().is_empty() { drop(own.remove(key)) } else { drop(own.insert(key.into(), json!(t))) }
        }
    }
    *out = own
}
fn asked() -> Id {
    Id::new("photo.out.asked")
}
/// `photo.export`, from wherever it comes: how they are written is seen first. True: that was seen, and the folder is what is asked for.
pub fn begin(ui: &mut Ui) -> bool {
    let x = take(ui);
    let go = x.here;
    // (from a menu or a key the photos that are chosen are meant)
    put(ui, Settings { all: x.all && x.here, here: false, ..x });
    if !go {
        *ui.state::<bool>(asked()) = true;
        ui.relayout()
    }
    go
}
/// Puts a job of these photos into the render queue, which renders it in its turn; a toast says so, with the way to the Deliver page.
pub fn to(s: &mut Session, ui: &mut Ui, dir: &Path, album: Num, again: bool) {
    let mut x = take(ui);
    x.folder = dir.to_string_lossy().into_owned();
    x.last = if again { x.last } else { x.all };
    store(ui, &x);
    let [chosen, every] = meant(ui, s, album);
    let mut values = x.values.clone();
    let ids = if x.last || chosen.is_empty() { every } else { chosen };
    let preset = x.preset.clone();
    put(ui, x);
    values.remove("folder");
    if again {
        // (what was made of these photos the last time, and nothing else)
        values.insert("again".into(), json!(true));
    }
    let mut a = json!({"op": "add", "photos": ids, "values": values, "path": dir, "label": ui.cmds.label("photo.export").trim_end_matches('…')});
    if !preset.is_empty() {
        a["preset"] = json!(preset)
    }
    if let Some(o) = s.run(ui, "render", a) {
        let n = o.json["photos"].as_u64().unwrap_or(0).to_string();
        // (those whose files are gone are named)
        let gone: Vec<&str> = o.json["missing"].as_array().into_iter().flatten().filter_map(|m| m["name"].as_str()).collect();
        let t = match &gone[..] {
            [] => Toast::new(ToastKind::Ok, trf(if n == "1" { "out.queued_one" } else { "out.queued" }, &[("n", &n)])),
            v => {
                let names = format!("{}{}", v[..v.len().min(3)].join(", "), if v.len() > 3 { " …" } else { "" });
                Toast::new(ToastKind::Warn, trf(if n == "1" { "out.queued_one_but" } else { "out.queued_but" }, &[("n", &n), ("names", &names)]))
            }
        };
        let t = t.action(ui.cmds.label("page.deliver"), "page.deliver");
        s.toast(ui, t)
    }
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
        // (how they are written is asked the first time)
        ui.run("photo.export")
    }
    true
}
