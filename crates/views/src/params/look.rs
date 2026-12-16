//! How parameters are presented (Appendix B, GT-7): units, factors, ranges that follow the timeline, steps, component and choice names. What
//! a parameter *is* comes from its schema and from nowhere else (G-52).
use crate::session::Session;
use pn_base::FrameRate;
use pn_model::*;
use pn_ui::core::grammar::Steps;
use pn_ui::i18n::{Lang, lang, pick, tr};
use pn_ui::prelude::{Choice, ParamDesc, ParamKind, Scale};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Mutex, OnceLock};

/// What presentations depend on: size and rate of the timeline.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct LookCtx {
    pub size: (u32, u32),
    pub rate: FrameRate,
    /// Length of the timeline in seconds.
    pub secs: f32,
}
thread_local! {
    static CTX: Cell<LookCtx> = const { Cell::new(LookCtx { size: (3840, 2160), rate: FrameRate { num: 24, den: 1 }, secs: 3600.0 }) };
    static CACHE: RefCell<HashMap<(usize, Lang), Rc<Vec<Look>>>> = RefCell::default();
}
impl LookCtx {
    pub fn of(s: &Session) -> LookCtx {
        s.seq().map_or(CTX.get(), |q| LookCtx { size: (q.width.max(16), q.height.max(16)), rate: q.rate, secs: q.duration().secs().max(1.0) as f32 })
    }
    /// The presentations made next follow this timeline.
    pub fn set(self) {
        CTX.set(self)
    }
    pub fn get() -> LookCtx {
        CTX.get()
    }
}
/// Texts that are chosen from a list.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Pick {
    None,
    /// Input colour spaces, with Auto.
    Input,
    /// What a LUT expects or emits.
    LutSpace,
    Working,
    Output,
    AnySpace,
    /// Names in the OpenColorIO configuration of the project.
    OcioSpace,
    OcioDisplay,
    OcioView,
    OcioLook,
    /// What a node works on: a space, or L*a*b*; the working space where none is chosen.
    NodeSpace,
    Fonts,
    Luts,
    Rates,
    /// Tracks of the timeline by their ids (ducking source).
    Tracks,
    /// Its own sound or a track by its id (gate, compressor).
    Keys,
    /// The main output, a track or a bus (sound of a render).
    SoundOf,
    /// The subtitles that show, or one track of them (pictures of a render).
    BurnOf,
    MatteOf,
    /// The choices that its table names (plug-ins).
    Named,
    /// Media of the project that have a picture (image wipes).
    Pictures,
    /// Sounds of the pool that an impulse response can be.
    Responses,
    /// What a render is written in: the project's output or another space.
    JobOutput,
    /// Deliverables of the project: of a timeline none or one, of a render what the timeline is seen for or one.
    Target,
    /// Colour tags of a render by their number (ITU-T H.273).
    TagPrimaries,
    TagTransfer,
    TagMatrix,
}
/// Presentation of one parameter.
#[derive(Clone, Debug)]
pub struct Look {
    pub desc: ParamDesc<'static>,
    /// Shown value = spoken value × k (percent, frames): the unit says it.
    pub k: f32,
    /// The number of commands of a kept one (G-52a): what the file keeps may be another.
    pub said: pn_model::spoken::Spoken,
    pub pick: Pick,
}
impl Look {
    pub fn factor(&self) -> Factor {
        Factor { k: self.k, said: self.said }
    }
}
/// How a kept number is shown: as it is spoken (`pn_model::spoken`, the number of commands and MCP), times a factor that its unit says (percent,
/// frames). One number for a person and an agent (G-52a): what a row shows, divided by `k`, is what a command takes.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Factor {
    pub k: f32,
    pub said: pn_model::spoken::Spoken,
}
impl Factor {
    pub const ONE: Factor = Factor { k: 1.0, said: pn_model::spoken::Spoken::SAME };
    pub fn of(k: f32) -> Factor {
        Factor { k, said: pn_model::spoken::Spoken::SAME }
    }
    /// The shown number of a kept one.
    pub fn show(self, x: f32) -> f32 {
        self.said.show32(x) * self.k
    }
    /// The number that commands take, of a shown one.
    pub fn spoken(self, x: f32) -> f32 {
        x / self.k
    }
    /// The kept number of a shown one.
    pub fn kept(self, x: f32) -> f32 {
        self.said.keep32(x / self.k)
    }
    /// A step of a kept number (a handle of a key), shown.
    pub fn step(self, d: f32) -> f32 {
        self.said.step_shown(d as f64) as f32 * self.k
    }
}
/// Presentations of all parameters of a schema, in schema order.
pub fn looks(schema: &'static ParamSchema) -> Rc<Vec<Look>> {
    let key = (schema as *const _ as usize, zh());
    if let Some(l) = CACHE.with_borrow(|c| c.get(&key).cloned()) {
        return l;
    }
    let l = Rc::new(schema.defs.iter().map(|d| make(schema, d)).collect::<Vec<_>>());
    CACHE.with_borrow_mut(|c| c.insert(key, l.clone()));
    l
}
/// Presentation of parameter `i` for the current timeline.
pub fn look(l: &Look, schema: &ParamSchema, d: &ParamDef) -> Look {
    let mut o = l.clone();
    let c = CTX.get();
    let (w, h) = (c.size.0 as f32, c.size.1 as f32);
    match (schema.id, d.id) {
        // pixels of the timeline: ranges follow its size
        ("clip_video", "position") => o.desc = o.desc.soft(-w.max(h), w.max(h)),
        ("clip_video", "anchor") => o.desc = o.desc.soft(-w.max(h) * 0.5, w.max(h) * 0.5),
        ("clip_video", "crop") => o.desc = o.desc.soft(0.0, w.max(h) * 0.5),
        ("clip_video", "crop_soft") => o.desc = o.desc.soft(0.0, (w.min(h) / 10.0).round()),
        // times of clips and transitions are counted in frames
        ("marker", "time") => o.desc = o.desc.soft(0.0, c.secs),
        ("clip", "fade_in" | "fade_out") | ("transition" | "marker", "duration") => {
            let fps = c.rate.fps() as f32;
            o.k = fps;
            // whole frames inside the range of the command
            let (lo, hi) = ((d.min * fps).ceil(), (d.max * fps).floor());
            o.desc = o.desc.soft(0.0, (fps * 5.0).round()).hard(lo, hi).decimals(0);
            o.desc.def = d.def.map(|x| (x * fps).round());
            o.desc.unit = unit("f");
        }
        _ => {}
    }
    o
}
fn make(schema: &'static ParamSchema, d: &'static ParamDef) -> Look {
    let pick = pick_of(schema.id, d);
    let kind = match d.ty {
        ParamType::Float => ParamKind::Float,
        ParamType::Int if pick != Pick::None => ParamKind::Choice,
        ParamType::Int => ParamKind::Int,
        ParamType::Bool => ParamKind::Bool,
        ParamType::Choice => ParamKind::Choice,
        ParamType::Angle => ParamKind::Angle,
        ParamType::Color => ParamKind::Color,
        ParamType::Vec2 => ParamKind::Vec2,
        ParamType::Vec3 => ParamKind::Vec3,
        ParamType::Vec4 => ParamKind::Vec4,
        ParamType::Str if pick != Pick::None => ParamKind::Choice,
        ParamType::Str => ParamKind::Text,
    };
    let own = schema.category == "object";
    // the size of a window is stored as half of what it covers
    let k = if (schema.id, d.id) == ("window", "size") { 200.0 } else { factor(schema.id, d) };
    // (its range and default as they are spoken)
    let said = pn_model::spoken::of(schema.id, d.id);
    let r = pn_model::spoken::def(schema.id, d);
    let mut p = ParamDesc::new(d.id, param_name(d), kind);
    p.def = r.def.map(|x| x * k);
    p.min = r.min * k;
    p.max = r.max * k;
    p.smin = r.smin * k;
    p.smax = r.smax * k;
    p.unit = if k >= 100.0 { "%" } else { unit(d.unit) };
    p.auto = match (schema.id, d.id) {
        ("track", "height") | ("node", "pivot") => Some(0.0),
        _ => None,
    };
    p.stars = (schema.id, d.id) == ("media", "rating");
    p.left = matches!((schema.id, d.id), ("clip_audio", "field_yaw" | "field_azimuth"));
    p.group = d.group;
    p.choices = choices(d);
    p.preview = true;
    p.animatable = !own && !matches!(d.ty, ParamType::Str) && schema.id != "transform_node";
    p.multiline = matches!((schema.id, d.id), ("title" | "shape.text", "text") | (_, "matrix") | ("job", "metadata") | (_, "note") | ("project", "lut_dirs"));
    p.help = help(schema.id, d);
    p.ratio = d.id == "zoom" && d.ty == ParamType::Vec2;
    p.comp_names = comps(schema.id, d);
    p.scale = scale(d, k, &p);
    p.steps = steps(d, &p);
    p.decimals = match (schema.id, d.id) {
        ("clip", "speed") => Some(1),
        (_, "size") if own => Some(0),
        ("marker", "time") => Some(3),
        _ if d.ty == ParamType::Vec4 && matches!(d.group, "wheels" | "log" | "hdr" | "qualifier") => Some(3),
        _ => None,
    };
    Look { desc: p, k, said, pick }
}
/// Fractions of one are shown in percent.
fn factor(schema: &str, d: &ParamDef) -> f32 {
    let pct = match (schema, d.id) {
        (_, "zoom") if d.ty == ParamType::Vec2 => true,
        ("clip", "speed") => true,
        ("node", "mix" | "key_gain") | ("window", "opacity" | "softness" | "center" | "size" | "track_scale" | "track_pos") | ("mixer", "opacity") => true,
        ("title", "position" | "max_width" | "line_spacing") => true,
        // levels of a key stand as its clean levels do
        ("node", "qual_clip") | ("window", "matte_clip") => false,
        ("clip_video", "motion_blur" | "stab_zoom") => true,
        // choices and counts are not parts of one, whatever they are called
        _ if d.ty.discrete() => false,
        (_, "lut_mix" | "look_mix") | ("transition", "align") => true,
        // places and sizes in the frame, 0..1
        _ => d.ty == ParamType::Vec2 && d.unit.is_empty() && d.smin == 0.0 && d.smax == 1.0,
    };
    if pct { 100.0 } else { 1.0 }
}
/// Unit as shown; units are not translated, words are.
pub fn unit(u: &'static str) -> &'static str {
    match u.split('@').next().unwrap_or("") {
        "stops" => pick("stops", "档"),
        "st" => pick("st", "半音"),
        "oct" => pick("oct", "倍频程"),
        "f" => pick("f", "帧"),
        "min" => pick("min", "分钟"),
        _ if u.starts_with("px") && u.ends_with("/s") => "px/s",
        u => u,
    }
}
fn help(schema: &str, d: &ParamDef) -> &'static str {
    if d.unit.contains("@1080") {
        return tr("param.at1080").text;
    }
    match (schema, d.id) {
        ("node", "pivot") => tr("param.pivot").text,
        ("clip_video", "motion_blur") => tr("param.motion_blur").text,
        ("clip_video", "distort_edge") => tr("param.distort_edge").text,
        ("media", "exposure") => tr("param.media_exposure").text,
        ("media", "channel_mode") => tr("param.media_channels").text,
        ("clip", "channel_mode") => tr("param.clip_channels").text,
        ("clip_audio", "field_azimuth") => tr("param.field_azimuth").text,
        ("clip_audio", "field_spread") => tr("param.field_spread").text,
        _ => "",
    }
}
/// What caches of names are kept by: the language.
fn zh() -> Lang {
    lang()
}
fn names(en: &'static [&'static str], zh_: &'static [&'static str]) -> &'static [&'static str] {
    match lang() {
        Lang::En => en,
        Lang::Zh => zh_,
        l => in_lang_all(l, en, zh_),
    }
}
/// A list of names in a language that finds them by their English, made once per list and language.
fn in_lang_all(l: Lang, en: &'static [&'static str], zh: &'static [&'static str]) -> &'static [&'static str] {
    thread_local! { static MADE: std::cell::RefCell<HashMap<(usize, Lang), &'static [&'static str]>> = std::cell::RefCell::new(HashMap::new()); }
    MADE.with_borrow_mut(|m| {
        *m.entry((en.as_ptr() as usize, l)).or_insert_with(|| {
            let v: Vec<&'static str> = en.iter().enumerate().map(|(i, e)| pn_ui::i18n::in_lang(l, e, zh.get(i).copied().unwrap_or(e))).collect();
            Box::leak(v.into_boxed_slice())
        })
    })
}
fn comps(schema: &str, d: &ParamDef) -> &'static [&'static str] {
    match (schema, d.id) {
        (_, "crop") => &["L", "R", "T", "B"],
        (_, "size") if d.unit == "px" => &["W", "H"],
        ("window" | "shape_mask", "size") | (_, "region_size") => &["W", "H"],
        ("window", "softness") => &["L", "R", "T", "B"],
        ("node", "qual_hue") | ("beauty", "hue") => names(&["C", "W", "S"], &["中", "宽", "柔"]),
        ("node", id) if id.starts_with("slice_") && !id.ends_with("_soft") => names(&["D", "S", "H", "C"], &["密", "饱", "相", "心"]),
        ("node", "qual_clean") | ("window", "matte_clean") => names(&["N", "B", "W", "~"], &["噪", "黑", "白", "糊"]),
        ("node", "curve_mix") => &["Y", "R", "G", "B"],
        ("window", "matte_clip") => names(&["L", "H"], &["低", "高"]),
        ("node", i) if i.starts_with("qual_") => names(&["L", "H", "l", "h"], &["低", "高", "柔", "柔"]),
        ("node", "hdr_ranges") => names(&["B", "D", "S", "F"], &["黑", "暗", "影", "衰"]),
        ("node", "hdr_ranges2") => names(&["L", "H", "S", "–"], &["亮", "高", "镜", "–"]),
        ("node", i) if i.starts_with("hdr_") => &["X", "Y", "E", "S"],
        ("node", i) if i.starts_with("mix_") || i.ends_with("_rgb") => &["R", "G", "B"],
        ("gamut_compress", _) => &["C", "M", "Y"],
        _ if d.ty == ParamType::Vec4 => &["R", "G", "B", "Y"],
        _ => &["X", "Y", "Z", "W"],
    }
}
fn scale(d: &ParamDef, k: f32, p: &ParamDesc) -> Scale {
    let wide = p.smin > 0.0 && p.smax / p.smin >= 20.0;
    match d.unit {
        "dB" if d.smin >= -70.0 && d.smin <= -40.0 && d.smax <= 12.0 => Scale::Fader,
        "Hz" | "kHz" | "ms" | "s" if wide && k == 1.0 => Scale::Log,
        _ => Scale::Linear,
    }
}
fn steps(d: &ParamDef, p: &ParamDesc) -> Option<Steps> {
    match d.unit {
        _ if p.unit == "%" => Some(Steps::Quarter),
        "°" => Some(Steps::Angle),
        "dBTP" | "LUFS" => Some(Steps::Decibel),
        _ if matches!(d.id, "pan" | "balance") => Some(Steps::Quarter),
        _ => None,
    }
}
fn pick_of(schema: &str, d: &ParamDef) -> Pick {
    match (schema, d.id) {
        ("media" | "clip", "color_space") => Pick::Input,
        (_, "lut_input" | "lut_output") => Pick::LutSpace,
        ("project", "working") => Pick::Working,
        ("project" | "timeline", "output") => Pick::Output,
        (_, "in_space" | "out_space") => Pick::AnySpace,
        ("ocio", "from" | "to") => Pick::OcioSpace,
        ("ocio", "display") => Pick::OcioDisplay,
        ("ocio", "view") => Pick::OcioView,
        ("ocio", "looks") => Pick::OcioLook,
        ("node", "node_space") => Pick::NodeSpace,
        ("title", "font") => Pick::Fonts,
        ("media" | "project" | "node_object", "lut" | "look") | ("project", "viewer_lut" | "feed_lut" | "scopes_lut" | "output_lut") | ("lut", "path") => Pick::Luts,
        ("project" | "timeline", "rate") => Pick::Rates,
        ("track_audio", "duck_source") => Pick::Tracks,
        ("track_audio", "gate_key" | "comp_key") => Pick::Keys,
        (k, pn_model::duck::FX_KEY) if pn_model::plugins::hosted(k) => Pick::Keys,
        ("matte_wipe", "media") | ("node", "matte") => Pick::Pictures,
        (k, pn_model::plugins::SECOND) if k.starts_with(pn_model::plugins::OFX) => Pick::Pictures,
        ("convolution", "ir") => Pick::Responses,
        _ if d.ty == ParamType::Str && !d.choices.is_empty() => Pick::Named,
        ("job", "audio_of") => Pick::SoundOf,
        ("job", "burn_track") => Pick::BurnOf,
        ("job", "matte_of") => Pick::MatteOf,
        ("job", "color_space") => Pick::JobOutput,
        ("job" | "timeline", "target") => Pick::Target,
        ("job", "tag_primaries") => Pick::TagPrimaries,
        ("job", "tag_transfer") => Pick::TagTransfer,
        ("job", "tag_matrix") => Pick::TagMatrix,
        _ => Pick::None,
    }
}

// ------------------------------------------------------------------ names
/// Texts that live as long as the program, made once per distinct text.
pub fn intern(s: &str) -> &'static str {
    static T: OnceLock<Mutex<HashMap<String, &'static str>>> = OnceLock::new();
    let mut t = T.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    if let Some(x) = t.get(s) {
        return x;
    }
    let l: &'static str = Box::leak(s.to_string().into_boxed_str());
    t.insert(s.to_string(), l);
    l
}
thread_local! { static PHOTOS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// The Photo page is shown: some parameters have the names that photographers have for them (one name everywhere on the page).
pub fn of_photos(on: bool) {
    PHOTOS.set(on)
}
pub fn in_photos() -> bool {
    PHOTOS.get()
}
/// Name of a parameter in the language of the interface, without the list of its components (which have names of their own) and what stands behind
/// it in brackets. English titles are put into sentence case; the words of every other language stay as its list has them.
pub fn param_name(d: &ParamDef) -> &'static str {
    if let Some(name) = PHOTOS.get().then(|| crate::photo_desk::own_name(d)).flatten() {
        return name;
    }
    thread_local! { static C: RefCell<HashMap<(usize, usize), &'static str>> = RefCell::default(); }
    if matches!(d.id, "qual_clean" | "matte_clean") {
        return pick("Clean-up", "清理");
    }
    let own = pick(d.en, d.zh);
    let (en, at) = (d.en.as_ptr() as usize, own.as_ptr() as usize);
    // (the table's own words: a list may have the same, with the capitals of its language)
    let title = at == en || at == d.zh.as_ptr() as usize;
    C.with_borrow_mut(|c| *c.entry((en, at)).or_insert_with(|| intern(&plain_name(d.en, own, title))))
}
/// `own` is the name in some language, `en` its English: what that has of components and brackets goes, a colon or a slash of the word itself stays.
fn plain_name(en: &str, own: &str, title: bool) -> String {
    let mut s = own;
    for (has, ends) in [(en.contains(" ("), &[" (", "（"]), (en.contains(':'), &[":", "："])] {
        if has {
            s = ends.iter().filter_map(|e| s.find(e)).min().map_or(s, |i| &s[..i]).trim_end();
        }
    }
    // "Crop L/R/T/B"
    let parts = |(i, w): &(usize, &str)| *i > 0 && w.len() > 1 && w.contains('/');
    let components = en.split_whitespace().enumerate().any(|x| parts(&x));
    let word = |(i, w): (usize, &str)| {
        let title = title && i > 0 && w.chars().next().is_some_and(char::is_uppercase) && w.chars().count() > 1 && w.chars().skip(1).all(char::is_lowercase);
        if title { w.to_lowercase() } else { w.to_string() }
    };
    s.split_whitespace().enumerate().filter(|x| !components || !parts(x)).map(word).collect::<Vec<_>>().join(" ")
}
/// "soft_light" → "Soft light".
fn words(id: &str) -> String {
    let mut s = id.replace('_', " ");
    if let Some(c) = s.get(..1) {
        s = c.to_uppercase() + &s[1..];
    }
    s
}
fn table(t: &'static [(&'static str, &'static str, &'static str)], id: &str) -> Option<&'static str> {
    t.iter().find(|e| e.0 == id).map(|e| pick(e.1, e.2))
}
pub fn choice_name(id: &str) -> &'static str {
    table(crate::strings::CHOICES, id).unwrap_or_else(|| intern(&words(id)))
}
/// Name of a choice of one parameter: some words mean different things in different parameters.
pub fn choice_of(d: &ParamDef, id: &str) -> &'static str {
    // (choices with names: what people read is the plug-in's)
    if d.ty == ParamType::Str {
        return d.choices.iter().position(|c| *c == id).and_then(|i| pn_model::plugins::called(d).get(i).copied()).unwrap_or_else(|| intern(id));
    }
    if std::ptr::eq(d.choices.as_ptr(), schemas::BLEND_MODES.as_ptr()) {
        return choice_name(id);
    }
    if d.id == "label" || d.id == "label_color" {
        return label_name(id);
    }
    if d.id == "generator" {
        return schemas::generator(id).map_or_else(|| choice_name(id), |s| pick(s.en, s.zh));
    }
    if d.id == "type" && d.choices.contains(&"cross_dissolve") {
        return schemas::transition(id).map_or_else(|| choice_name(id), |s| pick(s.en, s.zh));
    }
    // a plug-in has words of its own
    if let Some(w) = pn_model::plug::choice_words(d, id) {
        return intern(pick(&w.en, &w.zh));
    }
    // "rate.24" wins over "24" where words mean different things
    if let Some(t) = table(crate::strings::CHOICES, &format!("{}.{id}", d.id)) {
        return t;
    }
    OF_PARAM.iter().find(|e| e.0 == d.id && e.1 == id).map_or_else(|| choice_name(id), |e| pick(e.2, e.3))
}
pub fn label_name(id: &str) -> &'static str {
    pn_ui::theme::LABELS.iter().find(|l| l.id == id).map_or_else(|| tr("ui.none").text, |l| pick(l.en, l.zh))
}
/// Name of a section, if there is one with this id.
pub fn group_title(id: &str) -> Option<&'static str> {
    table(crate::strings::GROUPS, id)
}
pub fn group_name(id: &str) -> &'static str {
    if let Some(w) = pn_model::plug::group_words(id) {
        return intern(pick(&w.en, &w.zh));
    }
    table(crate::strings::GROUPS, id).unwrap_or_else(|| intern(&words(id)))
}
/// (parameter, choice, English, 中文)
const OF_PARAM: &[(&str, &str, &str, &str)] = &[
    ("j2k_bits", "8", "8 bit", "8 位"),
    ("j2k_bits", "10", "10 bit", "10 位"),
    ("j2k_bits", "12", "12 bit", "12 位"),
    ("j2k_bits", "16", "16 bit", "16 位"),
    ("hdr_space", "light", "Light", "光"),
    ("hdr_space", "perceptual", "Perceptual", "感知均匀"),
    ("qual_mode", "volume", "3D", "三维"),
    ("qual_space", "rgb", "RGB", "RGB"),
    ("qual_space", "yuv", "YUV", "YUV"),
    ("qual_space", "lab", "Lab", "Lab"),
    ("qual_space", "hsl", "HSL", "HSL"),
    ("join", "average", "Average", "取平均"),
    ("join", "sum", "Sum of changes", "改动相加"),
    ("matte_channel", "alpha", "Alpha", "Alpha 通道"),
    ("key_combine", "multiply", "Both", "两者相交"),
    ("key_combine", "add", "Add", "相加"),
    ("key_combine", "subtract", "Own minus connected", "自身减去连接的"),
    ("key_combine", "max", "Larger", "取大"),
    ("key_combine", "min", "Smaller", "取小"),
    ("master_display", "p3_d65", "P3-D65", "P3-D65"),
    ("master_display", "bt2020", "BT.2020", "BT.2020"),
    ("master_display", "bt709", "BT.709", "BT.709"),
    ("retime", "nearest", "Nearest frame", "最近帧"),
    ("retime", "blend", "Frame blend", "帧混合"),
    ("retime", "optical_flow", "Optical flow", "光流"),
    ("retime", "ml", "Machine learning", "机器学习"),
    ("upscale", "2x", "2x", "2x"),
    ("upscale", "3x", "3x", "3x"),
    ("upscale", "4x", "4x", "4x"),
    ("type1", "point", "Point", "点光源"),
    ("type2", "point", "Point", "点光源"),
    ("type3", "point", "Point", "点光源"),
    ("flow_range", "small", "Small", "小"),
    ("flow_range", "medium", "Medium", "中"),
    ("flow_range", "large", "Large", "大"),
    ("flow_quality", "faster", "Faster", "更快"),
    ("flow_quality", "better", "Better", "更好"),
    ("flow_quality", "best", "Best", "最好"),
    ("range", "auto", "Auto", "自动"),
    ("stab_mode", "translation", "Position", "位置"),
    ("stab_mode", "similarity", "Position, rotation, size", "位置、旋转和大小"),
    ("stab_mode", "perspective", "Perspective", "透视"),
    ("sphere", "off", "Picture", "画面"),
    ("sphere", "view", "Flat view", "平面视角"),
    ("sphere", "turn", "Turned", "转向"),
    ("sphere", "place", "Placed in 360", "放入 360"),
    ("projection", "auto", "Auto", "自动"),
    ("projection", "flat", "Picture", "画面"),
    ("projection", "equirect", "360 (equirectangular)", "360（等距柱状）"),
    ("projection", "half_equirect", "180 (equirectangular)", "180（等距柱状）"),
    ("sound_field", "auto", "As the file says", "按文件"),
    ("sound_field", "ambix", "AmbiX (ACN, SN3D)", "AmbiX（ACN、SN3D）"),
    ("sound_field", "fuma", "FuMa (B-format)", "FuMa（B 格式）"),
    ("sound_field", "n3d", "N3D (ACN)", "N3D（ACN）"),
    ("stab_mode", "gyro", "Recorded motion", "录制的运动数据"),
    ("stab_mode", "perforations", "Perforations of the film", "胶片的齿孔"),
    ("range", "video", "Video", "视频"),
    ("range", "full", "Full", "全"),
    ("mode", "inherit", "Inherit", "继承"),
    ("mode", "managed", "Managed", "托管"),
    ("mode", "lut", "LUT", "LUT"),
    ("mode", "bypass", "Bypass", "旁路"),
    ("mode", "space", "Colour space", "色彩空间"),
    ("mode", "display", "Display and view", "显示设备与视图"),
    ("mode", "look", "Look", "风格"),
    ("mode", "file", "File", "文件"),
    ("mode", "cdl", "CDL", "CDL"),
    ("interpolation", "default", "As the file says", "按文件设置"),
    ("drt", "pounce2", "Pounce 2", "Pounce 2"),
    ("drt", "pounce", "Pounce", "Pounce"),
    ("drt", "filmic", "Filmic", "Filmic"),
    ("drt", "aces", "ACES tone", "ACES 影调"),
    ("drt", "aces2", "ACES 2.0", "ACES 2.0"),
    ("drt", "ocio", "OpenColorIO", "OpenColorIO 配置"),
    ("drt", "hue", "True hue", "保色相"),
    ("sdr_to_hdr", "direct", "As it is", "原样"),
    ("sdr_to_hdr", "expand", "Expanded", "扩展"),
    ("hdr_to_sdr", "render", "Rendered", "渲染"),
    ("hdr_to_sdr", "bt2408", "BT.2408", "BT.2408"),
    ("gamut_limit", "none", "None", "无"),
    ("gamut_limit", "p3", "P3", "P3"),
    ("gamut_limit", "rec709", "Rec.709", "Rec.709"),
    ("dynamic_hdr", "file", "Of a file", "来自文件"),
    ("dynamic_hdr", "dv84", "Dolby Vision 8.4", "杜比视界 8.4"),
    ("broadcast_safe", "none", "Off", "关"),
    ("broadcast_safe", "nominal", "Nominal (0 to 100 %)", "标称（0 至 100%）"),
    ("broadcast_safe", "preferred", "Preferred (-5 to 105 %)", "建议（-5% 至 105%）"),
    ("white", "own", "Output's own", "输出自带"),
    ("white", "d60", "D60", "D60"),
    ("white", "dci", "DCI", "DCI"),
    ("sample_rate", "22050", "22.05 kHz", "22.05 kHz"),
    ("sample_rate", "32000", "32 kHz", "32 kHz"),
    ("sample_rate", "44100", "44.1 kHz", "44.1 kHz"),
    ("sample_rate", "48000", "48 kHz", "48 kHz"),
    ("sample_rate", "88200", "88.2 kHz", "88.2 kHz"),
    ("sample_rate", "96000", "96 kHz", "96 kHz"),
    ("sample_rate", "176400", "176.4 kHz", "176.4 kHz"),
    ("sample_rate", "192000", "192 kHz", "192 kHz"),
    ("channel_mode", "left", "Left to both", "左声道到两侧"),
    ("channel_mode", "right", "Right to both", "右声道到两侧"),
    ("channel_mode", "mono", "Mono mix", "单声道混合"),
    ("channel_mode", "channel_1", "Channel 1", "声道 1"),
    ("channel_mode", "channel_2", "Channel 2", "声道 2"),
    ("channel_mode", "channel_3", "Channel 3", "声道 3"),
    ("channel_mode", "channel_4", "Channel 4", "声道 4"),
    ("channel_mode", "channel_5", "Channel 5", "声道 5"),
    ("channel_mode", "channel_6", "Channel 6", "声道 6"),
    ("channel_mode", "channel_7", "Channel 7", "声道 7"),
    ("channel_mode", "channel_8", "Channel 8", "声道 8"),
    ("operation", "add", "Add", "添加"),
    ("operation", "subtract", "Subtract", "减去"),
    ("operation", "intersect", "Intersect", "相交"),
    ("slope", "12", "12 dB/oct", "12 dB/倍频程"),
    ("slope", "24", "24 dB/oct", "24 dB/倍频程"),
    ("slope", "48", "48 dB/oct", "48 dB/倍频程"),
    ("base", "50", "50 Hz", "50 Hz"),
    ("base", "60", "60 Hz", "60 Hz"),
    ("fit", "none", "Original size", "原始大小"),
    ("align", "center", "Centre", "居中"),
    ("shape", "sine", "Sine", "正弦"),
    ("shape", "triangle", "Triangle", "三角"),
    ("shape", "square", "Square", "方波"),
    ("detect", "absolute", "Absolute level", "绝对电平"),
    ("detect", "relative", "Relative to the voice", "相对人声"),
    ("method", "classic", "Classic", "经典"),
    ("method", "precise", "Precise", "精确"),
    ("method", "auto", "Automatic", "自动"),
    ("method", "apple", "Apple sound isolation", "Apple 声音隔离"),
    ("method", "spectral", "Spectral", "频谱"),
    ("automation", "read", "Read", "读"),
    ("automation", "touch", "Touch", "触"),
    ("automation", "latch", "Latch", "锁"),
    ("automation", "write", "Write", "写"),
    ("automation", "trim", "Trim", "微调"),
    ("format", "stereo", "Stereo", "立体声"),
    ("format", "mono", "Mono", "单声道"),
    ("format", "5.1", "5.1", "5.1"),
    ("format", "7.1", "7.1", "7.1"),
    ("format", "adaptive", "Adaptive", "自适应"),
    ("format", "ambisonic", "Sound field", "声场"),
    ("audio_channels", "5.1", "5.1", "5.1"),
    ("audio_channels", "7.1", "7.1", "7.1"),
    ("audio_channels", "timeline", "As the timeline", "同时间线"),
    ("rate_change", "time", "Same length", "保持时长"),
    ("rate_change", "frames", "Every frame once", "逐帧对应"),
    ("sync", "off", "By time", "按时间"),
    ("sync", "1/1", "Whole note", "全音符"),
    ("sync", "1/2", "1/2", "1/2"),
    ("sync", "1/2d", "1/2 dotted", "1/2 附点"),
    ("sync", "1/2t", "1/2 triplet", "1/2 三连"),
    ("sync", "1/4", "1/4", "1/4"),
    ("sync", "1/4d", "1/4 dotted", "1/4 附点"),
    ("sync", "1/4t", "1/4 triplet", "1/4 三连"),
    ("sync", "1/8", "1/8", "1/8"),
    ("sync", "1/8d", "1/8 dotted", "1/8 附点"),
    ("sync", "1/8t", "1/8 triplet", "1/8 三连"),
    ("sync", "1/16", "1/16", "1/16"),
    ("sync", "1/16d", "1/16 dotted", "1/16 附点"),
    ("sync", "1/16t", "1/16 triplet", "1/16 三连"),
];
/// Choice list of a parameter, made once per language.
pub fn choices(d: &'static ParamDef) -> &'static [Choice<'static>] {
    type Map = HashMap<(usize, usize, Lang), &'static [Choice<'static>]>;
    thread_local! { static C: RefCell<Map> = RefCell::default(); }
    if d.choices.is_empty() {
        return &[];
    }
    let key = (d.choices.as_ptr() as usize, d.id.as_ptr() as usize, zh());
    let one = |(i, x): (usize, &&'static str)| Choice::new(x, choice_of(d, x)).curve(curve_of(d, i).map_or(&[], |v| Box::leak(v.into_boxed_slice())));
    C.with_borrow_mut(|c| *c.entry(key).or_insert_with(|| Box::leak(d.choices.iter().enumerate().map(one).collect::<Vec<_>>().into_boxed_slice())))
}
/// The choices of a text that is one of several, and the place of what it is now: the default where nothing was chosen, behind the others what is none of them any more.
pub fn named(d: &'static ParamDef, now: &str) -> (&'static [Choice<'static>], usize) {
    let all = choices(d);
    let at = if now.is_empty() { Some(d.def[0] as usize) } else { d.choices.iter().position(|c| *c == now) };
    if let Some(at) = at {
        return (all, at.min(all.len().saturating_sub(1)));
    }
    thread_local! { static C: RefCell<HashMap<(usize, &'static str), &'static [Choice<'static>]>> = RefCell::default(); }
    let now = intern(now);
    let more = || -> &'static [Choice<'static>] { Box::leak(all.iter().cloned().chain(Some(Choice::new(now, now))).collect::<Vec<_>>().into_boxed_slice()) };
    (C.with_borrow_mut(|c| *c.entry((all.as_ptr() as usize, now)).or_insert_with(more)), all.len())
}
/// A kind that is none of the choices of its definition: a place after them.
pub fn beyond(d: &ParamDef, v: &serde_json::Value) -> [f32; 4] {
    match v.as_str() {
        Some(k) if d.ty == ParamType::Choice => [(d.choices.len() as u32 + (pn_base::hash64(k.as_bytes(), 0) % 4096) as u32) as f32, 0.0, 0.0, 0.0],
        _ => d.def,
    }
}
/// The kinds that a row offers: those of its definition, the plug-ins that run, and what it is now when it is none of them (with its place). None: those of its
/// definition are all there are.
pub fn kinds(d: &'static ParamDef, now: &str, name: impl FnOnce() -> String) -> Option<(&'static [Choice<'static>], Option<usize>)> {
    use pn_model::plug;
    let known = d.choices.iter().position(|c| *c == now);
    let kind = match d.id {
        "generator" => plug::Kind::Generator,
        "type" if d.choices.contains(&"cross_dissolve") => plug::Kind::Transition,
        _ => return None,
    };
    if known.is_some() && !plug::any() && !pn_model::plugins::any_openfx() {
        return None;
    }
    let mut more: Vec<(String, String)> = plug::all().iter().filter(|p| p.runs() && p.schema.id == p.key && plug::schema(&p.key, kind).is_some()).map(|p| (p.key.clone(), pick(p.schema.en, p.schema.zh).to_string())).collect();
    more.extend(pn_model::plugins::openfx(kind).into_iter().filter(|s| pn_media::ofx::seen(s.id, kind).not.is_none()).map(|s| (s.id.to_string(), s.en.to_string())));
    if known.is_none() && !more.iter().any(|m| m.0 == now) {
        more.push((now.into(), name()))
    }
    if more.is_empty() {
        return None;
    }
    type Made = (Lang, usize, Vec<(String, String)>, &'static [Choice<'static>]);
    thread_local! { static C: RefCell<Vec<Made>> = RefCell::default(); }
    let list = C.with_borrow_mut(|v| {
        let key = (zh(), d.choices.as_ptr() as usize);
        if let Some(x) = v.iter().find(|x| (x.0, x.1) == key && x.2 == more) {
            return x.3;
        }
        let mut l = choices(d).to_vec();
        l.extend(more.iter().map(|(k, n)| Choice::new(intern(k), intern(n))));
        let l: &'static [Choice<'static>] = Box::leak(l.into_boxed_slice());
        v.push((key.0, key.1, more, l));
        l
    });
    Some((list, known.or_else(|| list.iter().position(|c| c.key == now))))
}
/// A course over time at even steps, for rows that show it.
pub fn sampled(f: impl Fn(f32) -> f32) -> Vec<f32> {
    (0..=32).map(|i| f(i as f32 / 32.0)).collect()
}
/// What a choice does over time when it is a course: easings of transitions and titles, fades of pictures and sounds.
pub fn curve_of(d: &'static ParamDef, i: usize) -> Option<Vec<f32>> {
    use pn_audio::FadeCurve as F;
    let sound = |f: F| Some(sampled(|x| f.gain(x as f64)));
    match (d.group, d.id) {
        ("ease", "ease") => {
            // (the kind's own and one's own are not the same everywhere)
            let sc = schemas::transition("push")?;
            let mut t = Transition { kind: sc.id.into(), ..Default::default() };
            t.params.set_json(sc, "ease", &serde_json::json!(i), None).ok()?;
            let e = pn_model::transition::Ease::of(&t);
            (!matches!(e, pn_model::transition::Ease::Auto | pn_model::transition::Ease::Custom(_))).then(|| sampled(|x| e.at(x)))
        }
        (_, "anim_ease") => {
            pn_render::titles::ease_curve(i as i32, 0.0)?;
            Some(sampled(|x| pn_render::titles::ease_curve(i as i32, x).unwrap_or(x)))
        }
        (_, "fade_curve") => Some(sampled(|x| pn_render::plan::fade_shape(i as i32, x))),
        (_, "fade_in_curve" | "fade_out_curve" | "curve") if d.choices.contains(&"equal_power") => match d.choices[i] {
            "linear" => sound(F::Linear),
            "equal_power" => sound(F::EqualPower),
            "s_curve" => sound(F::SCurve),
            "exponential" => sound(F::Exponential),
            "logarithmic" => sound(F::Logarithmic),
            _ => None,
        },
        _ => None,
    }
}

// ------------------------------------------------------------------ lists
/// Frame rates of docs/FORMATS.md.
pub const RATES: &[&str] = &["23.976", "24", "25", "29.97", "30", "47.952", "48", "50", "59.94", "60", "100", "119.88", "120", "12", "15", "18"];
/// Entries of a list and the index of the current text; a text that is not in the list becomes an entry of its own.
pub fn list(p: Pick, cur: &str, auto: &str, s: Option<&Session>) -> (&'static [Choice<'static>], usize) {
    type Map = HashMap<(Pick, Lang, String), (&'static [Choice<'static>], usize)>;
    thread_local! { static C: RefCell<Map> = RefCell::default(); }
    let fonts = if p == Pick::Fonts { fonts_ready() } else { 0 };
    // (of a job: the timeline it renders, by its id)
    let of_job = || s.and_then(|s| s.f.p.seq(auto.parse().ok()?)).cloned();
    let tracks = if p == Pick::SoundOf {
        of_job().map_or(String::new(), |q| q.audio.iter().map(|t| (t.id, &t.name)).chain(q.buses.iter().map(|b| (b.id, &b.name))).map(|(i, n)| format!("{i} {n}\u{1}")).collect())
    } else if p == Pick::BurnOf {
        of_job().map_or(String::new(), |q| q.subs.iter().map(|t| format!("{} {}\u{1}", t.id, t.name)).collect())
    } else if p == Pick::MatteOf {
        of_job().map_or(String::new(), |q| keyed_nodes(&q).into_iter().map(|(k, n)| format!("{k} {n}\u{1}")).collect())
    } else if matches!(p, Pick::Tracks | Pick::Keys) { s.and_then(|s| s.seq()).map_or(String::new(), |q| q.audio.iter().map(|t| format!("{} {}\u{1}", t.id, t.name)).collect()) } else { String::new() };
    let tracks = if matches!(p, Pick::OcioSpace | Pick::OcioDisplay | Pick::OcioView | Pick::OcioLook) { s.map_or(String::new(), |s| s.f.p.color.ocio.clone()) } else { tracks };
    let pics: String = if matches!(p, Pick::Pictures | Pick::Responses) { of_pool(p, s).into_iter().map(|(k, n)| format!("{k}\u{1}{n}\u{1}")).collect() } else { String::new() };
    let key = (p, zh(), format!("{cur}\u{0}{auto}\u{0}{fonts}{tracks}{pics}"));
    if let Some(x) = C.with_borrow(|c| c.get(&key).copied()) {
        return x;
    }
    use pn_color::Category as Cat;
    let spaces = |f: &dyn Fn(&pn_color::SpaceDef) -> bool| pn_color::spaces().into_iter().filter(|s| f(s)).map(|s| Choice::new(s.id, crate::said::space(s)).sub(s.vendor)).collect::<Vec<_>>();
    let auto_text = if auto.is_empty() { tr("ui.auto").text.to_string() } else { format!("{} · {auto}", tr("ui.auto").text) };
    let mut v: Vec<Choice<'static>> = match p {
        // (those of its table: `named`)
        Pick::None | Pick::Named => vec![],
        Pick::Input => {
            let mut v = vec![Choice::new("", intern(&auto_text))];
            v.extend(spaces(&|s| s.cat == Cat::Camera));
            v.extend(crate::pipeline::closed_choices());
            v.extend(spaces(&|s| s.cat == Cat::Display));
            v.extend(spaces(&|s| matches!(s.cat, Cat::Working | Cat::Linear)));
            v
        }
        Pick::LutSpace => {
            let mut v = vec![Choice::new("", tr("ui.auto").text), Choice::new("native", tr("param.native").text)];
            v.extend(spaces(&|_| true));
            v
        }
        Pick::Working => spaces(&|s| s.cat == Cat::Working),
        Pick::Output => spaces(&|s| s.cat == Cat::Display || s.id == "hlg"),
        Pick::NodeSpace => {
            let mut v = vec![Choice::new("", pick("Working space", "工作空间")), Choice::new("lab", "CIE L*a*b*")];
            v.extend(spaces(&|_| true));
            v
        }
        Pick::AnySpace => {
            let mut v = vec![Choice::new("", tr("ui.auto").text)];
            v.extend(spaces(&|_| true));
            v
        }
        Pick::OcioSpace | Pick::OcioDisplay | Pick::OcioView | Pick::OcioLook => {
            let mut v = vec![Choice::new("", tr(if p == Pick::OcioSpace { "ui.auto" } else { "ui.none" }).text)];
            if let Some(c) = s.and_then(|s| pn_render::ocio::config(&s.f.p.color.ocio).ok()) {
                let mut add = |n: &str, sub: &str| v.push(Choice::new(intern(n), intern(n)).sub(intern(sub)));
                match p {
                    Pick::OcioSpace => c.spaces.iter().filter(|x| !c.inactive.contains(&x.name)).for_each(|x| add(&x.name, &x.family)),
                    Pick::OcioDisplay => c.shown_displays().iter().for_each(|d| add(&d.name, "")),
                    Pick::OcioLook => c.looks.iter().for_each(|l| add(&l.name, &l.space)),
                    _ => {
                        let mut seen: Vec<&str> = vec![];
                        for x in c.shown_displays().iter().flat_map(|d| c.shown_views(d)) {
                            if !seen.contains(&x.name.as_str()) {
                                seen.push(&x.name);
                                add(&x.name, "")
                            }
                        }
                    }
                }
            }
            v
        }
        Pick::Fonts => {
            font_choices(fonts_list())
        }
        Pick::Luts => {
            let mut v = vec![Choice::new("", tr("ui.none").text)];
            v.extend(pn_color::looks::LOOKS.iter().map(|l| Choice::new(intern(&format!("builtin:{}", l.id)), pick(l.en, l.zh))));
            v
        }
        Pick::JobOutput => {
            let mut v = vec![Choice::new("", intern(&auto_text))];
            v.extend(spaces(&|s| s.cat == Cat::Display));
            v.extend(spaces(&|s| matches!(s.cat, Cat::Working | Cat::Linear)));
            v
        }
        Pick::Target => {
            let mut v = vec![Choice::new("", tr("trims.own").text)];
            v.extend(s.into_iter().flat_map(|s| &s.f.p.targets).map(|t| Choice::new(intern(&t.name), intern(&t.name)).sub(intern(pn_color::find_space(&t.output).map_or("", crate::said::space)))));
            v
        }
        Pick::TagPrimaries | Pick::TagTransfer | Pick::TagMatrix => {
            let mut v = vec![Choice::new("0", intern(&auto_text))];
            v.extend(tags(p).into_iter().map(|(k, n)| Choice::new(k, n)));
            v
        }
        Pick::Rates => RATES.iter().map(|r| Choice::new(r, intern(&pn_ui::num!("{r}")))).collect(),
        Pick::Pictures | Pick::Responses => {
            let mut v = vec![Choice::new("", tr("ui.none").text)];
            v.extend(of_pool(p, s).into_iter().map(|(k, n)| Choice::new(intern(&k), intern(&n))));
            v
        }
        Pick::SoundOf => {
            let mut v = vec![Choice::new("", tr("audio.main").text)];
            if let Some(q) = of_job() {
                let name = |l: String, n: &str| if n.is_empty() || n == l { l } else { format!("{l} {n}") };
                v.extend(q.audio.iter().map(|t| Choice::new(intern(&format!("track:{}", t.id)), intern(&name(q.track_label(t.id), &t.name)))));
                v.extend(q.buses.iter().map(|b| Choice::new(intern(&format!("bus:{}", b.id)), intern(&name(q.bus_label(b.id), &b.name)))));
            }
            v
        }
        Pick::MatteOf => {
            let mut v = vec![Choice::new("", tr("queue.the_picture").text)];
            if let Some(q) = of_job() {
                v.extend(keyed_nodes(&q).into_iter().map(|(k, n)| Choice::new(intern(&k), intern(&n))));
            }
            v
        }
        Pick::BurnOf => {
            let mut v = vec![Choice::new("", tr("queue.burn_shown").text)];
            if let Some(q) = of_job() {
                v.extend(q.subs.iter().map(|t| (q.track_label(t.id), t)).map(|(l, t)| Choice::new(intern(&format!("track:{}", t.id)), intern(format!("{l} {}", if t.name.is_empty() || t.name == l { &t.language } else { &t.name }).trim()))));
            }
            v
        }
        Pick::Tracks | Pick::Keys => {
            let mut v = vec![Choice::new("", tr(if p == Pick::Keys { "sound.own" } else { "ui.none" }).text)];
            if let Some(q) = s.and_then(|s| s.seq()) {
                v.extend(q.audio.iter().enumerate().map(|(i, t)| Choice::new(intern(&format!("track:{}", t.id)), intern(format!("A{} {}", i + 1, t.name).trim()))));
            }
            v
        }
    };
    let same = |a: &str| a == cur || (p == Pick::Rates && FrameRate::parse(a).is_some_and(|x| FrameRate::parse(cur) == Some(x)));
    let i = v.iter().position(|c| same(c.key)).unwrap_or_else(|| {
        let name = match p {
            Pick::Luts | Pick::Responses => file_name_of(cur),
            // a track that is not there any more
            Pick::MatteOf => tr("queue.node_gone").to_string(),
            Pick::Tracks | Pick::Keys | Pick::SoundOf | Pick::BurnOf => tr("sound.source_gone").to_string(),
            _ => cur.to_string(),
        };
        v.push(Choice::new(intern(cur), intern(&name)));
        v.len() - 1
    });
    let out: (&'static [Choice<'static>], usize) = (Box::leak(v.into_boxed_slice()), i);
    C.with_borrow_mut(|c| c.insert(key, out));
    out
}
/// The nodes of a timeline that have a key to render, with the clip they are of.
fn keyed_nodes(q: &pn_model::Sequence) -> Vec<(String, String)> {
    use pn_model::schemas::{self, np};
    let keyed = |n: &pn_model::Node| !n.windows.is_empty() || n.key_in != 0 || n.kind == NodeType::Corrector && (n.params.get(schemas::node(), np::QUAL_ON, pn_base::Time::ZERO)[0] > 0.0 || pn_model::mattes::matte(n).is_some());
    let of = |k: pn_base::Id, what: String, g: &pn_model::Grade| -> Vec<(String, String)> {
        let name = |i: usize, n: &pn_model::Node| if n.label.is_empty() { format!("{what} · {:02}", i + 1) } else { format!("{what} · {:02} {}", i + 1, n.label) };
        g.nodes.iter().enumerate().filter(|x| keyed(x.1)).map(|(i, n)| (format!("node:{k}/{}", n.id), name(i, n))).collect()
    };
    let clips = q.video.iter().enumerate().flat_map(|(i, t)| t.clips.iter().map(move |c| (i, c)));
    let mut v: Vec<_> = clips.flat_map(|(i, c)| c.grade.iter().flat_map(move |g| of(c.id, if c.name.is_empty() { format!("V{}", i + 1) } else { format!("V{} {}", i + 1, c.name) }, g)).collect::<Vec<_>>()).collect();
    v.extend(q.grade.iter().flat_map(|g| of(q.id, q.name.clone(), g)));
    v.truncate(400);
    v
}
/// What can drive an image wipe: everything with a picture in the project, stills first.
fn of_pool(p: Pick, s: Option<&Session>) -> Vec<(String, String)> {
    let Some(s) = s else { return vec![] };
    let trash: Vec<pn_base::Id> = s.f.p.bins.iter().filter(|b| b.trash).map(|b| b.id).collect();
    if p == Pick::Responses {
        let fits = |m: &pn_model::MediaItem| !m.info.has_video() && !m.offline && m.info.duration.secs() <= pn_audio::ir::LONGEST && m.info.audio.first().is_some_and(|a| matches!(a.channels, 1 | 2 | 4));
        let mut v: Vec<_> = s.f.p.media.values().filter(|m| fits(m) && !trash.contains(&m.bin)).collect();
        v.sort_by_key(|m| (m.name.to_lowercase(), m.id));
        return v.into_iter().take(400).map(|m| (m.path.clone(), m.name.clone())).collect();
    }
    pictures_of(&s.f.p)
}
/// Pictures and clips of the pool by their addresses, stills first.
pub fn pictures_of(p: &pn_model::Project) -> Vec<(String, String)> {
    let trash: Vec<pn_base::Id> = p.bins.iter().filter(|b| b.trash).map(|b| b.id).collect();
    let mut v: Vec<_> = p.media.values().filter(|m| m.info.has_video() && !trash.contains(&m.bin)).collect();
    v.sort_by_key(|m| (!m.info.is_still(), m.name.to_lowercase(), m.id));
    v.into_iter().take(400).map(|m| (format!("media:{}", m.id), m.name.clone())).collect()
}
/// Numbers and names of H.273 that players know.
pub fn tags(p: Pick) -> Vec<(&'static str, &'static str)> {
    let mut v = match p {
        Pick::TagPrimaries => vec![("1", "BT.709"), ("5", "BT.601 625"), ("6", "BT.601 525"), ("9", "BT.2020"), ("11", "DCI-P3"), ("12", "Display P3")],
        Pick::TagTransfer => vec![("1", "BT.709"), ("4", "Gamma 2.2"), ("5", "Gamma 2.8"), ("8", "Linear"), ("13", "sRGB"), ("14", "BT.2020"), ("16", "PQ"), ("17", "Gamma 2.6"), ("18", "HLG")],
        _ => return vec![("1", "BT.709"), ("6", "BT.601"), ("9", "BT.2020")],
    };
    // of a space that has no number; of a transfer, what some programs want of a Rec.709 file
    v.insert(1, ("2", tr("param.tag_open").text));
    v
}
/// Presentation of a parameter as a list.
pub fn pick_at(schema: &'static ParamSchema, id: &str) -> Pick {
    schema.find(id).map_or(Pick::None, |i| looks(schema)[i].pick)
}
fn file_name_of(p: &str) -> String {
    match p.strip_prefix("builtin:") {
        Some(b) if pn_color::looks::is_chart(b) => tr("colour.chart").text.into(),
        Some(b) => b.replace('_', " "),
        None => pn_base::file_stem(p).to_string(),
    }
}
type FontList = Vec<(String, String)>;
static FONTS: OnceLock<FontList> = OnceLock::new();
/// How many fonts their list shows; 0 until they have been read, which asking begins.
pub fn fonts_ready() -> usize {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        // enumerating the fonts of the system takes a moment
        pn_base::sys::spawn("pounce.fonts", pn_base::sys::Qos::Utility, || {
            FONTS.get_or_init(|| pn_render::titles::fonts().iter().map(|f| (f.name.clone(), f.local.clone())).collect());
        });
    });
    FONTS.get().map_or(0, Vec::len)
}
/// Installed families; none until they have been read, which asking begins.
pub fn families() -> std::sync::Arc<Vec<pn_render::titles::FontFamily>> {
    if fonts_ready() == 0 { Default::default() } else { pn_render::titles::fonts() }
}
/// Until the fonts have been read the list says so.
fn font_choices(fonts: &'static [(String, String)]) -> Vec<Choice<'static>> {
    let mut v = vec![Choice::new("", tr("ui.auto").text)];
    v.extend(fonts.iter().map(|f| Choice::new(intern(&f.0), intern(&f.1))));
    if fonts.is_empty() {
        let t = tr("param.reading_fonts").text;
        v.push(Choice::new("\u{0}", t).reason(Some(t)));
    }
    v
}
fn fonts_list() -> &'static [(String, String)] {
    FONTS.get().map_or(&[], Vec::as_slice)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A list of one entry is a button that does nothing (S3 of the fourth review).
    #[test]
    fn fonts_that_are_not_read_yet_say_so() {
        crate::strings::register();
        let v = font_choices(&[]);
        assert!(v.len() == 2 && v[1].reason == Some(tr("param.reading_fonts").text), "{}", v.len());
        static F: std::sync::OnceLock<FontList> = std::sync::OnceLock::new();
        let v = font_choices(F.get_or_init(|| vec![("Menlo".into(), "Menlo".into())]));
        assert!(v.len() == 2 && v[1].reason.is_none() && v[1].key == "Menlo");
    }
    fn of(schema: &'static ParamSchema, id: &str) -> Look {
        let i = schema.find(id).unwrap();
        look(&looks(schema)[i], schema, &schema.defs[i])
    }
    #[test]
    fn units_and_ranges() {
        LookCtx { size: (1080, 1920), rate: FrameRate::parse("25").unwrap(), secs: 60.0 }.set();
        let z = of(schemas::clip_video(), "zoom");
        assert_eq!((z.k, z.desc.unit, z.desc.def[0], z.desc.smax, z.desc.ratio), (100.0, "%", 100.0, 400.0, true));
        let p = of(schemas::clip_video(), "position");
        assert_eq!((p.desc.smin, p.desc.smax, p.desc.unit, p.desc.fmt().decimals), (-1920.0, 1920.0, "px", 0));
        assert_eq!(of(schemas::clip_video(), "opacity").desc.fmt().full(50.0), "50.0 %");
        assert_eq!(of(schemas::track_audio(), "volume").desc.scale, Scale::Fader);
        assert_eq!(of(schemas::track_audio(), "eq3_gain").desc.scale, Scale::Linear);
        assert_eq!(of(schemas::track_audio(), "eq3_freq").desc.scale, Scale::Log);
        assert_eq!(of(schemas::node(), "lift").desc.comp_names, ["R", "G", "B", "Y"]);
        let f = of(pn_commands::tools::objects::clip(), "fade_in");
        assert_eq!((f.k, f.desc.fmt().decimals, f.desc.smax), (25.0, 0, 125.0));
        assert!(f.desc.fmt().full(12.0).starts_with("12 "));
        assert_eq!(of(schemas::video_fx("gaussian_blur").unwrap(), "radius").desc.unit, "px");
    }
    /// (ui-l10n: every unit in both languages.) What stands behind a number, in every schema and in the settings: a sign that is the same in both, or a word
    /// that is Chinese in Chinese and English in English.
    #[test]
    fn every_unit_is_a_sign_or_a_word_of_the_language() {
        use pn_model::schemas as sc;
        // signs of measures: nobody translates them
        const SIGNS: &[&str] = &["", "%", "°", "px", "px/s", "dB", "Hz", "s", "ms", "K", "×", "LUFS", "dBTP", "nits", "fps", "GB", "kb/s", "Mb/s", ":1", "BPM", "pt", "em", "¢", "dBFS"];
        LookCtx { size: (1920, 1080), rate: FrameRate::parse("25").unwrap(), secs: 60.0 }.set();
        let own = [pn_commands::tools::objects::clip(), pn_commands::tools::objects::media(), pn_commands::tools::objects::project(), pn_commands::tools::objects::timeline()];
        let all = [sc::clip_video(), sc::clip_audio(), sc::track_audio(), sc::node(), sc::window(), sc::layer(), sc::transform_node(), sc::title(), sc::job()];
        let lists = sc::VIDEO_FX.iter().chain(sc::AUDIO_FX).chain(sc::TRANSITIONS).chain(sc::GENERATORS);
        let schemas: Vec<&'static ParamSchema> = own.into_iter().chain(all).chain(lists).collect();
        let mut by: std::collections::BTreeMap<&str, Vec<&str>> = Default::default();
        let mut bad = std::collections::BTreeSet::new();
        use pn_ui::i18n::Lang;
        // of the language: Chinese characters in Chinese and none in English; in the others not the English word, and in Japanese and
        // Korean their own letters
        let mut english: std::collections::BTreeMap<String, String> = Default::default();
        for l in Lang::ALL {
            pn_ui::i18n::set_thread_lang(Some(l));
            let han = |s: &str| s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
            let own = |s: &str| s.chars().any(|c| ('\u{3040}'..='\u{30ff}').contains(&c) || ('\u{4e00}'..='\u{9fff}').contains(&c) || ('\u{ac00}'..='\u{d7af}').contains(&c));
            let mut of = |shown: &'static str, at: String| {
                let wrong = match l {
                    Lang::En | Lang::Zh => han(shown) != (l == Lang::Zh),
                    Lang::Ja => !own(shown) || shown.chars().any(|c| ('\u{ac00}'..='\u{d7af}').contains(&c)),
                    Lang::Ko => !own(shown) || shown.chars().any(|c| ('\u{3040}'..='\u{30ff}').contains(&c)),
                    // (an abbreviation may be the same: "f", "min", "oct"; a word may not)
                    _ => english.get(&at).is_some_and(|e| e == shown && shown.chars().count() > 3) || han(shown),
                };
                if l == Lang::En {
                    english.insert(at.clone(), shown.to_string());
                }
                if wrong {
                    bad.insert(format!("{l:?}: {at} is in '{shown}'"));
                }
            };
            for s in &schemas {
                for (i, d) in s.defs.iter().enumerate() {
                    let shown = look(&looks(s)[i], s, d).desc.unit;
                    by.entry(shown).or_default().push(d.id);
                    if !SIGNS.contains(&shown) {
                        of(shown, format!("{}.{}", s.id, d.id));
                    }
                }
            }
            for d in crate::prefs::DEFS {
                let shown = unit(d.unit);
                if !SIGNS.contains(&shown) {
                    of(shown, format!("settings {}", d.id));
                }
            }
        }
        pn_ui::i18n::set_thread_lang(None);
        assert!(bad.is_empty(), "{bad:#?}");
        // words there are, in each language its own
        for w in ["stops", "档", "st", "半音", "f", "帧"] {
            assert!(by.contains_key(w), "{w}: {:?}", by.keys());
        }
    }
    #[test]
    fn every_group_and_choice_has_a_name_in_both_languages() {
        use pn_model::schemas as sc;
        let own = [pn_commands::tools::objects::clip(), pn_commands::tools::objects::media(), pn_commands::tools::objects::project(), pn_commands::tools::objects::timeline(), pn_commands::tools::objects::track(), pn_commands::tools::objects::marker(), pn_commands::tools::objects::transition(), pn_commands::tools::objects::node(), pn_commands::tools::objects::window()];
        let all = [sc::clip_video(), sc::clip_audio(), sc::track_audio(), sc::node(), sc::window(), sc::layer(), sc::transform_node(), sc::title(), sc::job()];
        let lists = sc::VIDEO_FX.iter().chain(sc::AUDIO_FX).chain(sc::TRANSITIONS).chain(sc::GENERATORS);
        let mut missing = std::collections::BTreeSet::new();
        // (nodes of compositions)
        let kinds = pn_model::comp_kinds::all().into_iter().filter_map(|k| Some(pn_model::comp_kinds::kind(&k)?.schema));
        for s in own.into_iter().chain(all).chain(lists).chain(kinds) {
            for d in s.defs {
                if !crate::strings::GROUPS.iter().any(|e| e.0 == d.group) {
                    missing.insert(format!("group {}", d.group));
                }
                for c in d.choices {
                    let own = d.id == "label" || d.id == "label_color" || d.id == "generator" || d.choices.contains(&"cross_dissolve");
                    let known = crate::strings::CHOICES.iter().any(|e| e.0 == *c || e.0 == format!("{}.{c}", d.id)) || OF_PARAM.iter().any(|e| e.0 == d.id && e.1 == *c);
                    if !own && !known {
                        missing.insert(format!("choice {}.{c}", d.id));
                    }
                }
            }
        }
        assert!(missing.is_empty(), "{missing:#?}");
    }
    #[test]
    fn choices_are_not_scaled() {
        use pn_model::schemas as sc;
        let all = [sc::clip_video(), sc::clip_audio(), sc::track_audio(), sc::node(), sc::window(), sc::layer(), sc::transform_node(), sc::title(), sc::job()];
        for s in all.into_iter().chain(sc::VIDEO_FX.iter().chain(sc::AUDIO_FX).chain(sc::TRANSITIONS).chain(sc::GENERATORS)) {
            for (d, l) in s.defs.iter().zip(looks(s).iter()) {
                assert!(!d.ty.discrete() || l.k == 1.0, "{} {}", s.id, d.id);
            }
        }
        let t = pn_commands::tools::objects::transition();
        assert_eq!(looks(t)[t.find("align").unwrap()].k, 100.0);
    }
    #[test]
    fn names_are_plain() {
        let n = |x: &str| plain_name(x, x, true);
        let own = |en: &str, x: &str| plain_name(en, x, false);
        assert_eq!((n("Crop L/R/T/B"), own("Crop L/R/T/B", "裁切 左/右/上/下")), ("Crop".into(), "裁切".into()));
        assert_eq!((n("Blend Mode"), n("LUT Mix"), n("Flip H"), n("Roll / Crawl")), ("Blend mode".into(), "LUT mix".into(), "Flip H".into(), "Roll / crawl".into()));
        assert_eq!((n("Pivot (0 = mid grey)"), n("Upper limits: black, dark")), ("Pivot".into(), "Upper limits".into()));
        // another language keeps its capitals, colons and slashes
        assert_eq!((own("Orient to Path", "Am Pfad ausrichten"), own("Write-on End", "Schreiben: Ende")), ("Am Pfad ausrichten".into(), "Schreiben: Ende".into()));
        assert_eq!((own("Reach (0 = all)", "影響範囲（0 = 全体）"), own("Metal: Front, Sides", "Métal : avant, côtés")), ("影響範囲".into(), "Métal".into()));
        assert_eq!((own("Feather", "Innen/Außen weich"), own("Timeline Name", "Timeline Name")), ("Innen/Außen weich".into(), "Timeline Name".into()));
    }
    #[test]
    fn lists_hold_what_is_set() {
        let (l, i) = list(Pick::Rates, "30000/1001", "", None);
        assert_eq!(l[i].key, "29.97");
        let (l, i) = list(Pick::Input, "", "S-Log3", None);
        assert!(i == 0 && l[0].text.ends_with("S-Log3"));
        let (l, i) = list(Pick::Luts, "/x/My look.cube", "", None);
        assert_eq!((l[i].key, l[i].text), ("/x/My look.cube", "My look"));
    }
}
