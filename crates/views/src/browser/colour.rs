//! Colour and camera clarity: the input colour space of media with its evidence, and how it reaches the screen (managed transform, a LUT, nothing,
//! with or without a look) for one item or for every clip of that camera space. Values are parameters of the media item or of the camera rule and
//! take effect at once; choices preview on hover (G-60, G-81, G-89). Used by the browser and by anything else that shows media.
use super::card;
use crate::session::Session;
use pn_base::*;
use pn_color::Category;
use pn_engine::looks::{self, CameraKey, Library, LutFile, Origin, Suggestion, short_space};
use pn_engine::thumbs::Prio;
use pn_model::*;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("colour.input", "Input colour space", "输入色彩空间"),
    ("colour.transform", "Transform", "变换"),
    ("colour.lut", "LUT", "LUT"),
    ("colour.look", "Look", "风格"),
    ("colour.managed", "Managed", "托管"),
    ("colour.bypass", "Bypass", "旁路"),
    ("colour.evidence", "Evidence", "证据"),
    ("colour.sure", "Confidence {v}", "可信度 {v}"),
    ("colour.unsure", "Input colour space uncertain", "输入色彩空间不确定"),
    ("colour.chosen", "Chosen by hand", "手动选择"),
    ("colour.no_evidence", "The file does not say how it was recorded", "文件没有记录拍摄时的色彩设置"),
    ("colour.items_1", "This item", "此项"),
    ("colour.items_n", "{n} items", "{n} 项"),
    ("colour.all", "All {space} · {n}", "全部 {space} · {n}"),
    ("colour.applies", "Applies to", "作用于"),
    ("colour.official", "official", "官方"),
    ("colour.official_name", "official name", "名称与官方一致"),
    ("colour.why_content", "Byte for byte the file that {vendor} published: {name}", "与 {vendor} 发布的文件逐字节一致：{name}"),
    ("colour.why_fake", "Named like a LUT of {vendor}, but its content is none of the files known from {vendor}: it may be anything", "名称与 {vendor} 的官方 LUT 一致，但内容不是已知的 {vendor} 官方文件，可能是任何内容"),
    ("colour.why_name", "Named like a LUT of {vendor}; there is no checksum of the original to compare its content with", "名称与 {vendor} 的官方 LUT 一致；没有原文件的校验值可供核对内容"),
    ("colour.why_other", "Nothing says where this LUT comes from", "没有此 LUT 的来源信息"),
    ("colour.why_builtin", "Computed by Pounce", "由 Pounce 计算"),
    ("colour.why_input", "Expects {space}", "输入为 {space}"),
    ("colour.why_by_content", "known from the content", "由内容得知"),
    ("colour.why_by_name", "judged by the name", "由名称判断"),
    ("colour.why_look", "A look for finished pictures", "用于成片画面的风格"),
    ("colour.origin", "Origin", "来源"),
    ("colour.builtin", "built in", "内置"),
    ("colour.chart", "Colour chart", "色卡"),
    ("colour.none", "None", "无"),
    ("colour.missing", "The official {vendor} LUT is not in the library", "风格库中没有 {vendor} 官方 LUT"),
    ("colour.there", "{vendor} LUT in the library: {file} · {origin}", "风格库中的 {vendor} LUT：{file} · {origin}"),
    ("colour.put", "Put {file} into", "把 {file} 放入"),
    ("colour.folder", "Show folder", "显示文件夹"),
    ("colour.page", "Where to get it", "获取途径"),
    ("colour.from_rule", "Camera rule", "摄影机规则"),
    ("colour.from_media", "Media", "媒体"),
    ("colour.from_project", "Project", "项目"),
    ("colour.same_for", "Set for all {space} clips", "已设为全部 {space} 片段"),
    ("colour.loading", "Reading LUT folders", "正在读取 LUT 文件夹"),
    ("colour.no_lut", "No LUT fits this colour space", "没有适合此色彩空间的 LUT"),
];
type Id = pn_base::Id;
type WidgetId = pn_ui::prelude::Id;
/// Whose values are shown and changed.
#[derive(Clone, Debug, PartialEq)]
pub enum Subject {
    Items(Vec<Id>),
    Camera(CameraKey),
}
/// Where the transform that is in use was set.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Level {
    Project,
    Rule,
    Media,
}
/// Everything the component shows, read from the project.
pub struct Model {
    pub items: Vec<Arc<MediaItem>>,
    /// The camera and space they share.
    pub key: Option<CameraKey>,
    /// Media of the project in that space.
    pub peers: Vec<Id>,
    pub pipe: ColorPipeline,
    pub mixed: bool,
    pub level: Level,
}
/// Media in one input space: what a camera rule for that space applies to.
fn peers(p: &Project, space: &str) -> Vec<Id> {
    p.media.values().filter(|m| m.info.has_video() && m.color_space() == space).map(|m| m.id).collect()
}
impl Model {
    pub fn of(p: &Project, sub: &Subject) -> Option<Model> {
        let items: Vec<Arc<MediaItem>> = match sub {
            Subject::Items(v) => v.iter().filter_map(|i| p.media.get(i)).filter(|m| m.info.has_video()).cloned().collect(),
            Subject::Camera(k) => p.media.values().filter(|m| CameraKey::of(m).as_ref() == Some(k)).cloned().collect(),
        };
        let first = items.first()?.clone();
        let key = CameraKey::of(&first).filter(|k| items.iter().all(|m| m.color_space() == k.space));
        let pipe = p.resolve_pipeline(None, Some(&first));
        let mixed = items.iter().any(|m| p.resolve_pipeline(None, Some(m)) != pipe);
        let level = level_of(p, &first);
        let peers = key.as_ref().map(|k| peers(p, &k.space)).unwrap_or_default();
        Some(Model { items, key, peers, pipe, mixed, level })
    }
}
pub fn level_of(p: &Project, m: &MediaItem) -> Level {
    if m.pipeline.mode != PipelineMode::Inherit {
        Level::Media
    } else if p.camera_rules.iter().any(|r| r.matches == m.color_space() && r.pipeline.mode != PipelineMode::Inherit) {
        Level::Rule
    } else {
        Level::Project
    }
}
/// A change of the transform: which command makes it.
pub fn transform(p: &Project, items: &[Arc<MediaItem>], camera: Option<&CameraKey>, values: &Value, label: &str) -> (&'static str, Value) {
    match camera {
        None => {
            let mut a = values.clone();
            a["op"] = json!("transform");
            a["ids"] = json!(items.iter().map(|m| format!("media:{}", m.id)).collect::<Vec<_>>());
            a["label"] = json!(label);
            ("media_set", a)
        }
        Some(k) => {
            let mut a = values.clone();
            a["op"] = json!("rule_set");
            a["match"] = json!(k.space);
            // a rule does not reach items that decide for themselves
            let own: Vec<String> =
                p.media.values().filter(|m| m.color_space() == k.space && (m.pipeline.mode != PipelineMode::Inherit || !m.pipeline.look.is_empty())).map(|m| format!("media:{}", m.id)).collect();
            if own.is_empty() {
                a["label"] = json!(label);
                return ("color_manage", a);
            }
            let ops = json!([{"tool": "media_set", "args": {"op": "transform", "ids": own, "mode": "inherit"}}, {"tool": "color_manage", "args": a}]);
            ("batch", json!({"ops": ops, "label": label}))
        }
    }
}
fn builtin_name(id: &str) -> String {
    if let Some(d) = pn_color::looks::LOOKS.iter().find(|l| l.id == id) {
        return pick(d.en, d.zh).into();
    }
    if pn_color::looks::is_chart(id) {
        return tr("colour.chart").text.into();
    }
    match id.strip_suffix("_to_rec709") {
        Some(sp) => format!("{} → Rec.709", short_space(sp)),
        None => id.into(),
    }
}
/// Name of a LUT or look for people.
pub fn lut_name(lut: &str) -> String {
    if let Some(n) = pn_engine::library::shelf().name(&format!("lut:{lut}")) {
        return n.to_string();
    }
    match lut.strip_prefix("builtin:") {
        Some(b) => builtin_name(b),
        None => file_stem(lut).into(),
    }
}
/// One or two words for where a LUT comes from. Only a known content makes a LUT official; a name alone is said to be a name.
pub fn origin_word(o: Origin) -> &'static str {
    match o {
        Origin::Content => tr("colour.official").text,
        Origin::Name => tr("colour.official_name").text,
        Origin::Unknown => "",
    }
}
/// Why a LUT is called what it is called (G-48).
pub fn origin_text(f: Option<&LutFile>) -> String {
    let Some(f) = f else { return tr("colour.why_builtin").text.into() };
    match (f.origin, f.known) {
        (Origin::Content, Some(k)) => format!("{} · SHA-256 {}", trf("colour.why_content", &[("vendor", k.vendor), ("name", k.name)]), &k.sha256[..16]),
        (Origin::Name, _) => {
            let checked = looks::KNOWN.iter().any(|k| k.vendor == f.vendor);
            trf(if checked { "colour.why_fake" } else { "colour.why_name" }, &[("vendor", f.vendor)])
        }
        _ => tr("colour.why_other").text.into(),
    }
}
/// What a LUT expects, and how that is known.
pub fn input_text(path: &str, f: Option<&LutFile>) -> String {
    let camera = path.strip_prefix("builtin:").and_then(|b| pn_color::looks::input(b)).filter(|i| *i != "rec709");
    let input = f.map(|f| f.input).filter(|i| !i.is_empty()).or(camera);
    match input {
        None => tr("colour.why_look").text.into(),
        Some(i) => {
            let how = match f {
                Some(f) if f.known.is_some() => format!(" ({})", tr("colour.why_by_content")),
                Some(_) => format!(" ({})", tr("colour.why_by_name")),
                None => String::new(),
            };
            trf("colour.why_input", &[("space", &pn_color::input_space(i).map_or(i.to_string(), |d| crate::said::space(d).to_string()))]) + &how
        }
    }
}
/// Why of a LUT, opened with `object.why`.
pub fn why_popover(ui: &mut Ui, s: &mut Session, id: WidgetId, path: &str) {
    if !ui.popup_open(id) {
        return;
    }
    let lib = s.app.engine.looks.library_seen(&s.f.p);
    let f = lib.as_deref().and_then(|l| l.files.iter().find(|f| *f.path == *path));
    let p = ui.input.mouse;
    let anchor = *ui.state::<Option<Rect>>(id).get_or_insert(rect(p.x, p.y, 1.0, 1.0));
    let name = lut_name(path);
    let mut lines = vec![origin_text(f), input_text(path, f)];
    if let Some(f) = f {
        lines.push(format!("{} · {}", f.size_text(), f.path));
    }
    ui.popup(id, &PopupOpts::new(anchor, 340.0).side(Side::Right).gap(6.0).pad(12.0), |ui| {
        let t = ui.theme;
        ui.gap(6.0);
        ui.push_scope("lut-why");
        let h = ui.alloc_fill(20.0);
        let mut c = h;
        let i = c.cut_l(20.0);
        ui.draw.icon(i, "info", 14.0, t.text_3);
        ui.draw.text_elided(c, &name, T11.weight(600), t.text_1, Align::Left, Elide::Middle);
        for (k, l) in lines.iter().enumerate() {
            let r = ui.alloc_fill(44.0);
            ui.draw.text_wrapped(r, l, T11, if k == 0 { t.text_1 } else { t.text_2 }, Align::Left, 3);
            ui.node(WidgetId::NONE, ("line", k), r, Role::Text, l, |_| {});
        }
        ui.pop_scope();
    });
}
/// Widths for the label column of a panel this wide.
fn label_w(w: f32) -> f32 {
    (w * 0.34).clamp(72.0, 128.0)
}
fn row<R>(ui: &mut Ui, r: &mut Rect, name: &str, f: impl FnOnce(&mut Ui, Rect) -> R) -> R {
    let t = ui.theme;
    let mut c = r.cut_t(dim::ROW);
    let l = c.cut_l(label_w(c.w));
    ui.draw.text_elided(l, name, T11, t.text_2, Align::Left, Elide::End);
    ui.name_of_list(l, c);
    f(ui, rect(c.x, c.y + 1.0, c.w, dim::CTL))
}
/// Height `panel` needs.
pub fn height(s: &Session, sub: &Subject, lib: Option<&Library>, w: f32) -> f32 {
    let Some(m) = Model::of(&s.f.p, sub) else { return 0.0 };
    let official = status_of(&m, lib).is_some();
    let scope = matches!(sub, Subject::Items(_)) && m.peers.len() > m.items.len();
    let lines = if w < 300.0 { 4.0 } else { 3.0 };
    4.0 + dim::ROW + lines * 14.0 + 6.0 + if scope { dim::ROW } else { 0.0 } + dim::ROW * 3.0 + if official { 48.0 } else { 0.0 }
}
/// What is known about the official LUT of a camera space. Its row is there from the beginning and has one height, so that the end of the
/// search in the background moves nothing (I-10). Spaces without an official LUT have no row.
pub enum LutStatus<'a> {
    Searching,
    There(&'static str, &'a LutFile),
    Missing(looks::Hint),
}
pub fn lut_status<'a>(lib: Option<&'a Library>, space: &str) -> Option<LutStatus<'a>> {
    let x = looks::official(space)?;
    let Some(lib) = lib else { return Some(LutStatus::Searching) };
    Some(match looks::official_file(lib, space) {
        Some(f) => LutStatus::There(x.vendor, f),
        None => LutStatus::Missing(looks::hint(lib, space)?),
    })
}
fn status_of<'a>(m: &Model, lib: Option<&'a Library>) -> Option<LutStatus<'a>> {
    lut_status(lib, &m.key.as_ref()?.space)
}
impl LutStatus<'_> {
    /// Icon, its colour, the text.
    pub fn says(&self, t: &Theme) -> (&'static str, Color, String) {
        match self {
            LutStatus::Searching => ("search", t.text_3, tr("colour.loading").text.into()),
            LutStatus::There(vendor, f) => ("check", t.ok, trf("colour.there", &[("vendor", vendor), ("file", &f.name), ("origin", origin_word(f.origin))])),
            LutStatus::Missing(h) => ("info", t.info, trf("colour.missing", &[("vendor", h.vendor)])),
        }
    }
    /// The file, or the folder it belongs into.
    pub fn show_folder(&self, ui: &mut Ui) {
        match self {
            LutStatus::Searching => {}
            LutStatus::There(_, f) => ui.plat.reveal(std::path::Path::new(&*f.path)),
            LutStatus::Missing(h) => show_folder(ui, &h.folder),
        }
    }
}
/// The component: input space with evidence, scope, transform, LUT, look, and what is missing. `id` keeps its own small state.
pub fn panel(ui: &mut Ui, s: &mut Session, area: Rect, sub: &Subject) {
    let p = s.f.p.clone();
    let Some(m) = Model::of(&p, sub) else { return };
    let lib = s.app.engine.looks.library(&p);
    let t = ui.theme;
    let mut r = area;
    r.cut_t(4.0);
    input_row(ui, s, &mut r, &m);
    evidence(ui, &mut r, &m, area.w);
    let h = doubt_height(ui, s, &m, area.w);
    if h > 0.0 {
        let mut d = r.cut_t(h);
        d.cut_l(label_w(d.w));
        crate::doubt::show(ui, s, d, &m.items[0]);
    }
    r.cut_t(6.0);
    // for whom
    let sid = ui.id_of("scope");
    let mut whole = matches!(sub, Subject::Camera(_));
    if let (Subject::Items(_), Some(k), true) = (sub, &m.key, m.peers.len() > m.items.len()) {
        let one = if m.items.len() == 1 { tr("colour.items_1").text.to_string() } else { trf("colour.items_n", &[("n", &m.items.len().to_string())]) };
        let all = trf("colour.all", &[("space", &short_space(&k.space)), ("n", &m.peers.len().to_string())]);
        let mut i = ui.state::<Scope>(sid).0.unwrap_or(if m.level == Level::Media { 0 } else { 1 });
        row(ui, &mut r, tr("colour.applies").text, |ui, b| Segmented::new(Caption::keyed("scope", tr("colour.applies").text), &[Choice::new("items", &one), Choice::new("camera", &all)]).at(b).show(ui, &mut i));
        ui.state::<Scope>(sid).0 = Some(i);
        whole = i == 1;
    }
    let camera = m.key.clone().filter(|_| whole);
    let key = key_of(&m);
    let sug = lib.as_deref().map(|l| looks::suggest(l, &key.space, &key.model)).unwrap_or_default();
    let label = |what: &str| {
        let who = match (&camera, m.items.len()) {
            (Some(k), _) => short_space(&k.space),
            (None, 1) => m.items[0].name.clone(),
            (None, n) => trf("colour.items_n", &[("n", &n.to_string())]),
        };
        format!("{what} · {who}")
    };
    let mut edit: Option<(Value, String)> = None;
    let mut look_at: Option<(Value, String)> = None;
    // transform
    let mut mode = mode_index(&m);
    let best = sug.first().map(|x| x.lut.clone()).or_else(|| builtin_for(&key.space));
    let log = pn_color::space(&key.space).scene_referred();
    let why = if best.is_none() && m.pipe.lut.is_empty() { Some(tr("colour.no_lut").text) } else { None };
    let names = [Choice::new("managed", tr("colour.managed").text), Choice::new("lut", tr("colour.lut").text).reason(why), Choice::new("bypass", tr("colour.bypass").text)];
    let o = row(ui, &mut r, tr("colour.transform").text, |ui, mut b| {
        let chip = level_text(m.level);
        let w = ui.draw.text.width(chip, T10).ceil() + 8.0;
        let c = b.cut_r(w.min(b.w * 0.4));
        ui.draw.text_in(c, chip, T10, t.text_3, Align::Right);
        Segmented::new(Caption::keyed("transform", tr("browser.col.transform").text), &names).mixed(m.mixed).at(b).show(ui, &mut mode)
    });
    if o.changed {
        let v = match mode {
            1 => json!({"mode": "lut", "lut": if m.pipe.lut.is_empty() { best.clone().unwrap_or_default() } else { m.pipe.lut.clone() }, "lut_input": "auto"}),
            2 => json!({"mode": "bypass"}),
            _ => json!({"mode": "managed"}),
        };
        edit = Some((v, label(&format!("{} {}", tr("colour.transform"), names[mode].text))));
    }
    // LUT
    let luts = lut_choices(&sug, &m.pipe, lib.as_deref());
    let subs: Vec<Choice> = luts.iter().map(|x| Choice::new(&x.lut, &x.name).sub(x.note)).collect();
    let cur = lut_index(&luts, &m);
    let mut at = cur;
    let mut over = None;
    let none = if luts.len() == 1 { Some(tr(if log { "colour.loading" } else { "colour.no_lut" }).text) } else { None };
    let o = row(ui, &mut r, tr("colour.lut").text, |ui, b| Dropdown::new("lut", &subs).searchable().mixed(m.mixed).unavailable(none).at(b).show_preview(ui, &mut at, &mut over));
    let lut_values = |i: usize| lut_json(&luts[i].lut);
    if at < luts.len() && o.changed {
        edit = Some((lut_values(at), label(&format!("LUT {}", luts[at].name))));
    } else if let Some(i) = over.filter(|i| *i < luts.len() && *i != cur) {
        look_at = Some((lut_values(i), luts[i].name.clone()));
    }
    // look
    let looks = look_choices(&m.pipe, lib.as_deref());
    let subs: Vec<Choice> = looks.iter().map(|x| Choice::new(&x.lut, &x.name).sub(x.note)).collect();
    let cur = looks.iter().position(|x| x.lut == m.pipe.look).unwrap_or(0);
    let mut at = cur;
    let mut over = None;
    let o = row(ui, &mut r, tr("colour.look").text, |ui, b| Dropdown::new("look", &subs).searchable().at(b).show_preview(ui, &mut at, &mut over));
    let look_values = |i: usize| json!({"look": looks[i].lut});
    if o.changed && at < looks.len() {
        edit = Some((look_values(at), label(&format!("{} {}", tr("colour.look"), looks[at].name))));
    } else if let Some(i) = over.filter(|i| *i < looks.len() && *i != cur) {
        look_at = Some((look_values(i), looks[i].name.clone()));
    }
    if let Some((v, label)) = edit {
        let (tool, args) = transform(&p, &m.items, camera.as_ref(), &v, &label);
        if s.run(ui, tool, args).is_some() {
            if let Some(k) = &camera {
                let text = trf("colour.same_for", &[("space", &short_space(&k.space))]);
                ui.set_hint(&text);
            }
        }
    } else if let Some((v, name)) = look_at {
        // a file that is still being read is not previewed yet: the interface does not wait for a disk
        let id = v.get("lut").or(v.get("look")).and_then(Value::as_str).unwrap_or("").to_string();
        if id.is_empty() || s.app.engine.looks.ready(&id) == Some(true) {
            let (tool, args) = transform(&p, &m.items, camera.as_ref(), &v, "");
            s.hover_preview(ui, &name, &format!("colour/{id}"), tool, args);
        } else {
            ui.repaint_after(0.05);
        }
    }
    // the official LUT
    if let Some(o) = status_of(&m, lib.as_deref()) {
        status_row(ui, &mut r, &o);
    }
}
#[derive(Default)]
struct Scope(Option<usize>);
/// Segment of the transform in use; none when items differ.
fn mode_index(m: &Model) -> usize {
    match m.pipe.mode {
        _ if m.mixed => usize::MAX,
        PipelineMode::Lut => 1,
        PipelineMode::Bypass => 2,
        _ => 0,
    }
}
fn key_of(m: &Model) -> CameraKey {
    m.key.clone().or_else(|| m.items.first().and_then(|i| CameraKey::of(i))).unwrap_or(CameraKey { model: String::new(), space: "rec709".into() })
}
fn builtin_for(space: &str) -> Option<String> {
    pn_color::find_space(space).filter(|d| d.space.scene_referred()).map(|d| format!("builtin:{}_to_rec709", d.id))
}
pub fn level_text(l: Level) -> &'static str {
    tr(match l {
        Level::Project => "colour.from_project",
        Level::Rule => "colour.from_rule",
        Level::Media => "colour.from_media",
    })
    .text
}
struct Pick {
    lut: String,
    name: String,
    note: &'static str,
}
fn lut_choices(sug: &[Suggestion], pipe: &ColorPipeline, lib: Option<&Library>) -> Vec<Pick> {
    let mut v = vec![Pick { lut: String::new(), name: tr("colour.none").text.into(), note: "" }];
    v.extend(sug
        .iter()
        .map(|x| Pick {
            lut: x.lut.clone(),
            name: if x.builtin { lut_name(&x.lut) } else { x.name.clone() },
            note: if x.builtin { tr("colour.builtin").text } else { origin_word(x.origin) },
        }));
    if !pipe.lut.is_empty() && !v.iter().any(|x| x.lut == pipe.lut) {
        v.push(Pick { lut: pipe.lut.clone(), name: lut_name(&pipe.lut), note: "" });
    }
    // everything else, for LUTs whose names say nothing
    for f in lib.into_iter().flat_map(|l| l.files.iter()).filter(|f| f.input.is_empty()) {
        if !v.iter().any(|x| *x.lut == *f.path) {
            v.push(Pick { lut: f.path.to_string(), name: f.name.to_string(), note: "" });
        }
    }
    v
}
fn look_choices(pipe: &ColorPipeline, lib: Option<&Library>) -> Vec<Pick> {
    let mut v = vec![Pick { lut: String::new(), name: tr("colour.none").text.into(), note: "" }];
    v.extend(pn_color::looks::LOOKS.iter().map(|l| Pick { lut: format!("builtin:{}", l.id), name: pick(l.en, l.zh).into(), note: tr("colour.builtin").text }));
    v.extend(lib.into_iter().flat_map(|l| l.files.iter()).filter(|f| !f.camera()).map(|f| Pick { lut: f.path.to_string(), name: f.name.to_string(), note: "" }));
    if !pipe.look.is_empty() && !v.iter().any(|x| x.lut == pipe.look) {
        v.push(Pick { lut: pipe.look.clone(), name: lut_name(&pipe.look), note: "" });
    }
    v
}
/// Entry of the LUT in use; the first one is none.
fn lut_index(v: &[Pick], m: &Model) -> usize {
    if m.pipe.mode != PipelineMode::Lut {
        return 0;
    }
    v.iter().position(|x| x.lut == m.pipe.lut).unwrap_or(0)
}
fn lut_json(lut: &str) -> Value {
    if lut.is_empty() { json!({"mode": "managed"}) } else { json!({"mode": "lut", "lut": lut, "lut_input": "auto"}) }
}
/// Input colour space: detected or chosen.
fn input_row(ui: &mut Ui, s: &mut Session, r: &mut Rect, m: &Model) {
    let t = ui.theme;
    let first = &m.items[0];
    let auto = m.items.iter().all(|x| x.color_space_override.is_empty());
    let same = m.items.iter().all(|x| x.color_space() == first.color_space());
    let detected = short_space(if first.info.color_space.is_empty() { "rec709" } else { &first.info.color_space });
    let auto_name = format!("{detected} · {}", tr("shell.auto"));
    let mut items: Vec<Choice> = vec![Choice::new("auto", &auto_name)];
    let all = pn_color::spaces();
    let defs: Vec<&pn_color::SpaceDef> = all.iter().copied().filter(|d| d.cat == Category::Camera).chain(all.iter().copied().filter(|d| d.cat == Category::Display)).collect();
    items.extend(defs.iter().map(|d| Choice::new(d.id, d.name)));
    items.extend(crate::pipeline::closed_choices());
    let cur = if auto { 0 } else { items.iter().position(|d| d.key == first.color_space()).unwrap_or(0) };
    let mut at = cur;
    let mut over = None;
    let ids: Vec<String> = m.items.iter().map(|x| format!("media:{}", x.id)).collect();
    let sure = card_unsure(m);
    let o = row(ui, r, tr("colour.input").text, |ui, mut b| {
        if sure {
            let i = b.cut_r(18.0);
            ui.draw.icon(i, "warning", 14.0, t.warn);
        }
        Dropdown::new("input", &items).searchable().mixed(!same).at(b).show_preview(ui, &mut at, &mut over)
    });
    let args = |i: usize| json!({"op": "set", "ids": ids, "values": {"color_space": items[i].key}});
    if o.changed {
        let mut a = args(at);
        a["label"] = json!(format!("{} · {}", tr("colour.input"), if m.items.len() == 1 { first.name.clone() } else { trf("colour.items_n", &[("n", &ids.len().to_string())]) }));
        s.run(ui, "media_set", a);
    } else if let Some(i) = over.filter(|i| *i != cur) {
        s.hover_preview(ui, items[i].text, &format!("space/{}", items[i].key), "media_set", args(i));
    }
}
/// What else one recording may be in, where that is uncertain.
fn doubt_height(ui: &mut Ui, s: &Session, m: &Model, w: f32) -> f32 {
    if m.items.len() == 1 { crate::doubt::height(ui, s, &m.items[0], w - label_w(w)) } else { 0.0 }
}
fn card_unsure(m: &Model) -> bool {
    m.items.iter().any(|x| super::catalog::unsure(x))
}
/// Why the space is what it is.
fn evidence(ui: &mut Ui, r: &mut Rect, m: &Model, w: f32) {
    let t = ui.theme;
    let first = &m.items[0];
    let lines = if w < 300.0 { 4 } else { 3 };
    let mut c = r.cut_t(lines as f32 * 14.0);
    c.cut_l(label_w(c.w));
    if !first.color_space_override.is_empty() {
        ui.draw.text_in(c.cut_t(14.0), tr("colour.chosen").text, T10, t.text_3, Align::Left);
        return;
    }
    let conf = first.info.color_confidence;
    let ink = if conf < 0.6 { t.warn } else if conf < 0.8 { t.text_2 } else { t.ok };
    let icon = if conf < 0.6 { "warning" } else if conf < 0.8 { "info" } else { "check" };
    let mut h = c.cut_t(14.0);
    let i = h.cut_l(14.0);
    ui.draw.icon(i, icon, 12.0, ink);
    let text = trf("colour.sure", &[("v", &num!("{conf:.2}"))]);
    ui.draw.text_in(h, &text, N10, ink, Align::Left);
    let reason = if first.info.color_reason.is_empty() { tr("colour.no_evidence").text.to_string() } else { crate::said::evidence(&first.info.color_reason) };
    ui.draw.text_wrapped(c, &reason, T10, t.text_3, Align::Left, lines - 1);
    let id = ui.make_id("evidence");
    let full = rect(c.x, h.y, c.w, c.h + 14.0);
    let o = ui.interact(full, id, Sense::HOVER);
    ui.tooltip(&o, tr("colour.evidence").text, None, Some(&reason));
    ui.node(id, "evidence", full, Role::Text, &reason, |n| {
        n.value(num!("{conf:.2}"));
    });
}
/// The only place that opens pages of the web: those of the one list that Settings shows (`looks::hosts`).
pub fn open_page(ui: &mut Ui, p: looks::WebPage) {
    ui.plat.open_url(p.url())
}
/// The official LUT: searched for, there, or what it is called, where it goes and where it comes from.
fn status_row(ui: &mut Ui, r: &mut Rect, o: &LutStatus) {
    let t = ui.theme;
    let mut c = r.cut_t(48.0);
    c.cut_t(4.0);
    let (icon, ink, text) = o.says(t);
    let mut l = c.cut_t(16.0);
    let i = l.cut_l(16.0);
    ui.draw.icon(i, icon, 12.0, ink);
    ui.draw.text_elided(l, &text, T10, t.text_2, Align::Left, Elide::Middle);
    let id = ui.make_id("official");
    ui.node(id, "official", l, Role::Text, &text, |_| {});
    let mut b = c.cut_t(22.0);
    b.cut_l(16.0);
    ui.row_in(b, |ui| {
        ui.gap(4.0);
        let tip = match o {
            LutStatus::Searching => return,
            LutStatus::There(_, f) => f.path.to_string(),
            LutStatus::Missing(h) => trf("colour.put", &[("file", h.example)]) + " " + &h.folder,
        };
        if Button::new(tr("colour.folder")).small().tip(&tip).show(ui).clicked {
            o.show_folder(ui);
        }
        if let LutStatus::Missing(h) = o {
            Button::cmd("lut.import").small().show(ui);
            if let Some(page) = h.page && Button::new(tr("colour.page")).small().ghost().tip(page.url()).show(ui).clicked {
                open_page(ui, page);
            }
        }
    });
}
/// One camera as a strip: picture, name, values. For the list of cameras and above the clips of one camera.
pub fn strip(ui: &mut Ui, s: &mut Session, r: Rect, key: &CameraKey, count: usize) {
    let t = ui.theme;
    let sub = Subject::Camera(key.clone());
    let Some(m) = Model::of(&s.f.p, &sub) else { return };
    let lib = s.app.engine.looks.library(&s.f.p);
    let mut c = r.inset2(10.0, 6.0);
    // narrow: the values have a line of their own
    let narrow = r.w < NARROW;
    let values = if narrow { Some(c.cut_b(28.0)) } else { None };
    let pic = c.cut_l((c.h * 16.0 / 9.0).min(96.0));
    let first = m.items[0].clone();
    let tex = s.app.engine.thumbs.media(&s.f.p, &first, None, card::poster(&first), card::px(ui, pic.h), Prio::Visible);
    ui.draw.push_clip_rounded(pic, R2);
    card::picture(ui, pic, tex.as_ref());
    ui.draw.pop_clip();
    c.cut_l(10.0);
    let mut name = if narrow { c } else { c.cut_l((c.w * 0.28).clamp(120.0, 240.0)) };
    let model = if key.model.is_empty() { tr("browser.no_camera").text } else { &key.model };
    ui.draw.text_elided(name.cut_t(16.0), model, T11.weight(600), t.text_1, Align::Left, Elide::End);
    let facts = format!("{} · {}", short_space(&key.space), trf("browser.n_clips", &[("n", &count.to_string())]));
    ui.draw.text_elided(name.cut_t(15.0), &facts, T11, t.text_2, Align::Left, Elide::End);
    let conf = first.info.color_confidence;
    let (icon, ink) = if conf < 0.6 { ("warning", t.warn) } else { ("check", t.text_3) };
    let mut e = name.cut_t(14.0);
    let i = e.cut_l(13.0);
    ui.draw.icon(i, icon, 10.0, ink);
    let reason = if first.info.color_reason.is_empty() { tr("colour.no_evidence").text.to_string() } else { crate::said::evidence(&first.info.color_reason) };
    let line = format!("{} · {reason}", num!("{conf:.2}"));
    ui.draw.text_elided(e, &line, T10, ink, Align::Left, Elide::End);
    let eid = ui.make_id("evidence");
    let o = ui.interact(rect(name.x, r.y + 6.0 + 31.0, name.w, 14.0), eid, Sense::HOVER);
    ui.tooltip(&o, tr("colour.evidence").text, None, Some(&reason));
    c.cut_l(12.0);
    // values in one line
    let log = pn_color::space(&key.space).scene_referred();
    let sug = lib.as_deref().map(|l| looks::suggest(l, &key.space, &key.model)).unwrap_or_default();
    let best = sug.first().map(|x| x.lut.clone()).or_else(|| builtin_for(&key.space));
    let mut b = values.map_or(rect(c.x, r.cy() - 11.0, c.w, 22.0), |l| rect(l.x, l.b() - 22.0, l.w, 22.0));
    let names = [
        Choice::new("managed", tr("colour.managed").text),
        Choice::new("lut", tr("colour.lut").text).reason(if best.is_none() && m.pipe.lut.is_empty() { Some(tr("colour.no_lut").text) } else { None }),
        Choice::new("bypass", tr("colour.bypass").text),
    ];
    let mut mode = mode_index(&m);
    let w = Segmented::width(ui, &names);
    // segments that are cut are no choice: a menu then
    let o = if w <= b.w * 0.45 {
        Segmented::new(Caption::keyed("transform", tr("browser.col.transform").text), &names).mixed(m.mixed).at(b.cut_l(w)).show(ui, &mut mode)
    } else {
        Dropdown::new(Caption::keyed("transform", tr("browser.col.transform").text), &names).mixed(m.mixed).at(b.cut_l((b.w * 0.3).floor())).show(ui, &mut mode)
    };
    b.cut_l(8.0);
    let mut edit: Option<(Value, String)> = None;
    let mut over_at: Option<(Value, String)> = None;
    if o.changed {
        let v = match mode {
            1 => json!({"mode": "lut", "lut": if m.pipe.lut.is_empty() { best.clone().unwrap_or_default() } else { m.pipe.lut.clone() }, "lut_input": "auto"}),
            2 => json!({"mode": "bypass"}),
            _ => json!({"mode": "managed"}),
        };
        edit = Some((v, names[mode].text.to_string()));
    }
    let word = |ui: &mut Ui, b: &mut Rect, k: &str| {
        let text = tr(if k == "colour.lut" { "colour.lut" } else { "colour.look" }).text;
        let w = ui.draw.text.width(text, T11).ceil() + 6.0;
        let l = b.cut_l(w);
        ui.draw.text_in(l, text, T11, t.text_2, Align::Left);
    };
    let wide = b.w > 360.0;
    let half = ((b.w - 8.0) * 0.5).max(0.0);
    let mut left = b.cut_l(half);
    b.cut_l(8.0);
    if wide {
        word(ui, &mut left, "colour.lut");
        word(ui, &mut b, "colour.look");
    }
    let luts = lut_choices(&sug, &m.pipe, lib.as_deref());
    let subs: Vec<Choice> = luts.iter().map(|x| Choice::new(&x.lut, &x.name).sub(x.note)).collect();
    let cur = lut_index(&luts, &m);
    let mut at = cur;
    let mut over = None;
    let none = if luts.len() == 1 { Some(tr(if log { "colour.loading" } else { "colour.no_lut" }).text) } else { None };
    let o = Dropdown::new("lut", &subs).searchable().unavailable(none).at(left).show_preview(ui, &mut at, &mut over);
    let lv = |i: usize| lut_json(&luts[i].lut);
    if at < luts.len() && o.changed {
        edit = Some((lv(at), luts[at].name.clone()));
    } else if let Some(i) = over.filter(|i| *i < luts.len() && *i != cur) {
        over_at = Some((lv(i), luts[i].name.clone()));
    }
    let looks = look_choices(&m.pipe, lib.as_deref());
    let subs: Vec<Choice> = looks.iter().map(|x| Choice::new(&x.lut, &x.name).sub(x.note)).collect();
    let cur = looks.iter().position(|x| x.lut == m.pipe.look).unwrap_or(0);
    let mut at = cur;
    let mut over = None;
    let o = Dropdown::new("look", &subs).searchable().at(b).show_preview(ui, &mut at, &mut over);
    if o.changed && at < looks.len() {
        edit = Some((json!({"look": looks[at].lut}), looks[at].name.clone()));
    } else if let Some(i) = over.filter(|i| *i < looks.len() && *i != cur) {
        over_at = Some((json!({"look": looks[i].lut}), looks[i].name.clone()));
    }
    let p = s.f.p.clone();
    if let Some((v, what)) = edit {
        let label = format!("{} {what} · {}", tr("colour.transform"), short_space(&key.space));
        let (tool, args) = transform(&p, &m.items, Some(key), &v, &label);
        s.run(ui, tool, args);
    } else if let Some((v, name)) = over_at {
        let id = v.get("lut").or(v.get("look")).and_then(Value::as_str).unwrap_or("").to_string();
        if id.is_empty() || s.app.engine.looks.ready(&id) == Some(true) {
            let (tool, args) = transform(&p, &m.items, Some(key), &v, "");
            s.hover_preview(ui, &name, &format!("strip/{}/{id}", key.space), tool, args);
        } else {
            ui.repaint_after(0.05);
        }
    }
}
/// The folder in which an official LUT is expected, made when it is not there.
pub fn show_folder(ui: &mut Ui, folder: &str) {
    let f = std::path::PathBuf::from(folder);
    let made = f.clone();
    // made on a thread: the disk may be slow
    sys::spawn("pounce.folder", sys::Qos::UserInitiated, move || {
        let _ = std::fs::create_dir_all(made);
    });
    ui.plat.reveal(&f);
}
pub const STRIP_H: f32 = 66.0;
/// Below this width a strip has two lines.
pub const NARROW: f32 = 640.0;
pub fn strip_h(w: f32) -> f32 {
    if w < NARROW { STRIP_H + 28.0 } else { STRIP_H }
}
/// Popover with `panel`, opened with `ui.toggle_popup(id, owner)`.
pub fn popover(ui: &mut Ui, s: &mut Session, id: WidgetId, anchor: Rect, sub: &Subject) {
    if !ui.popup_open(id) {
        return;
    }
    let lib = s.app.engine.looks.library(&s.f.p);
    let Some(m) = Model::of(&s.f.p, sub) else { return ui.close_popup(id) };
    let h = height(s, sub, lib.as_deref(), 340.0) + doubt_height(ui, s, &m, 340.0) + 24.0 + 16.0;
    let title = match (&m.key, m.items.len()) {
        (_, 1) => m.items[0].name.clone(),
        (Some(k), n) => format!("{} · {n}", super::catalog::camera_name(k)),
        (None, n) => trf("colour.items_n", &[("n", &n.to_string())]),
    };
    ui.popup(id, &PopupOpts::new(anchor, 360.0).side(Side::Right).gap(6.0).pad(10.0).height(h), |ui| {
        let t = ui.theme;
        let mut a = ui.area();
        let head = a.cut_t(20.0);
        ui.draw.text_elided(head, &title, T11.weight(600), t.text_1, Align::Left, Elide::Middle);
        panel(ui, s, a, sub);
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    fn project() -> Project {
        let mut p = Project::default();
        for (n, space) in [("a", "nlog"), ("b", "nlog"), ("c", "dlogm")] {
            let mut m = MediaItem { name: n.into(), path: format!("/{n}.mov"), ..Default::default() };
            m.info.video.push(VideoStream::default());
            m.info.color_space = space.into();
            p.add_media(m);
        }
        p
    }
    #[test]
    fn levels_and_commands() {
        let mut p = project();
        let ids: Vec<Id> = p.media.keys().copied().collect();
        let m = Model::of(&p, &Subject::Items(vec![ids[0]])).unwrap();
        assert_eq!((m.peers.len(), m.level, m.mixed), (2, Level::Project, false));
        // different spaces have no common camera rule
        assert!(Model::of(&p, &Subject::Items(ids.clone())).unwrap().key.is_none());
        let (tool, a) = transform(&p, &m.items, m.key.as_ref(), &json!({"mode": "bypass"}), "x");
        assert_eq!((tool, a["op"].as_str(), a["match"].as_str()), ("color_manage", Some("rule_set"), Some("nlog")));
        let (tool, a) = transform(&p, &m.items, None, &json!({"mode": "bypass"}), "x");
        assert_eq!((tool, a["op"].as_str(), a["ids"][0].as_str()), ("media_set", Some("transform"), Some(format!("media:{}", ids[0]).as_str())));
        // a rule clears what items decide for themselves
        p.media_mut(ids[0]).unwrap().pipeline.mode = PipelineMode::Bypass;
        let m = Model::of(&p, &Subject::Items(vec![ids[0], ids[1]])).unwrap();
        assert!(m.mixed && m.level == Level::Media);
        assert_eq!(transform(&p, &m.items, m.key.as_ref(), &json!({"mode": "managed"}), "x").0, "batch");
        p.camera_rules.push(CameraRule { matches: "dlogm".into(), pipeline: ColorPipeline { mode: PipelineMode::Bypass, ..Default::default() } });
        assert_eq!(Model::of(&p, &Subject::Items(vec![ids[2]])).unwrap().level, Level::Rule);
    }
}
