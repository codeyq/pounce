//! The Photo page: its docks, the column of what changes a photo, and the rows that its tabs share (docs/design/photo-page.md).
use crate::layout::{Dock, PanelId};
use crate::params::Params;
use crate::session::{Page, Session};
use pn_model::schemas;
use pn_ui::i18n::{Entry, tr, trf};
use pn_ui::prelude::*;

pub const STRINGS: &[Entry] = &[
    ("photo.light", "Light", "光线"),
    ("photo.colour", "Colour", "颜色"),
    ("photo.detail", "Detail", "细节"),
    ("photo.none", "Choose a photo to develop it", "选择一张照片开始调整"),
    ("photo.drop", "Drop photos here, or import them", "把照片拖到这里，或者导入"),
    ("photo.fill", "Drop photos here, import them, or drag them onto it from another album", "把照片拖到这里或导入，也可以从其他相册拖进来"),
    ("photo.choose_album", "Choose an album", "选择一个相册"),
    ("photo.no_album", "No album", "没有相册"),
    ("photo.of_group", "Group {v}", "分组 {v}"),
    ("photo.frame", "Frame", "构图"),
    ("photo.repair", "Repair", "修复"),
    ("photo.info", "Info", "信息"),
    ("photo.tabs", "What is changed", "调整的内容"),
];
/// Albums and the pool on the left, the photo, what changes it on the right; below them all photos of the album.
pub fn docks(ui: &mut Ui, r: Rect) -> [(Dock, Rect); 4] {
    let (w, h) = (r.w, r.h);
    let part = |k: f32, least: f32, most: f32| (k * w).round().clamp(least, most);
    // (the grid shows what the strip would show a second time: only its header stays)
    let rows = if crate::photo_grid::on(ui) {
        let mut top = r;
        let low = top.cut_b(dim::HEADER);
        vec![top, low]
    } else {
        Split::y("photo.rows")
            .pane(Pane::flex(300.0))
            .pane(Pane::fixed((0.15 * h).round().clamp(124.0, 220.0), 104.0, 320.0).rail("filmstrip", PanelId::Shots.name().text))
            .show(ui, r)
    };
    let c = Split::x("photo.main")
        .pane(Pane::fixed(part(0.15, 220.0, 340.0), 200.0, 520.0).rail("panel_left", PanelId::Browser.name().text))
        .pane(Pane::flex(420.0))
        .pane(Pane::fixed(part(0.19, 300.0, 400.0), 280.0, 520.0).rail("sliders", PanelId::Inspector.name().text))
        .show(ui, rows[0]);
    [("PH1", c[0]), ("PH2", c[1]), ("PH3", c[2]), ("PH4", rows[1])]
}
/// Only the Photo page shows an album; every other page shows film. Whoever goes from one to the other finds it as it was left.
pub fn turn(s: &mut Session, ui: &mut Ui) {
    let photo = s.page == Page::Photo;
    // (nothing is open: on the pages of film where there is no film, or no album yet)
    let (open, album) = s.seq().map_or((0, !photo), |q| (q.id, q.album));
    if photo == album {
        return;
    }
    let right = |id: pn_base::Id| s.f.p.sequences.glance(&id).is_some_and(|q| q.album == photo);
    let was = s.aside.clone().filter(|a| right(a.seq));
    // the one that was open there, else the one that was made last
    let active = Some(s.f.p.active_sequence).filter(|i| right(*i));
    let to = was.as_ref().map(|a| a.seq).or(active).or_else(|| s.f.p.sequences.glances().filter(|q| q.album == photo && !q.multicam).map(|q| q.id).max());
    // without a film the pages of film show none, and no album; without an album the Photo page shows no film
    let Some(to) = to.or_else(|| (!photo && open != 0).then_some(0)).filter(|t| *t != open) else {
        if photo {
            s.leave_film()
        }
        return;
    };
    let now = s.put_aside();
    match s.take_up(to, was) {
        Ok(()) => s.aside = now,
        Err(e) => ui.set_hint(&e.to_string()),
    }
}
/// No album is open, or there is nothing in it.
pub fn empty(s: &Session) -> bool {
    s.seq().is_none_or(|q| q.album && q.video.iter().all(|t| t.clips.is_empty()))
}
/// The viewer says how photos come.
pub fn nothing(ui: &mut Ui, s: &Session, area: Rect) {
    let p = &s.f.p;
    if s.seq().is_some() {
        return EmptyState { icon: "gallery", text: tr("grid.none").text, hint: tr("photo.fill").text, cmds: &["media.import"] }.show(ui, area);
    }
    let stills = p.media.values().filter(|m| m.info.is_still()).count();
    let text = match () {
        _ if p.sequences.glances().any(|q| q.album) => tr("photo.choose_album").to_string(),
        _ if stills > 0 => trf("photo.loose", &[("n", &stills.to_string())]),
        _ => tr("here.none").to_string(),
    };
    EmptyState { icon: "gallery", text: &text, hint: tr("photo.drop").text, cmds: &["media.import", "photo.fromLightroom"] }.show(ui, area)
}
#[derive(Copy, Clone, PartialEq, Eq)]
enum Tab {
    Light,
    Colour,
    Detail,
    Frame,
    Repair,
    Info,
}
/// In their order; a tab that has nothing yet is not shown.
const TABS: [(Tab, &str, bool); 6] = [(Tab::Light, "photo.light", true), (Tab::Colour, "photo.colour", true), (Tab::Detail, "photo.detail", true), (Tab::Frame, "photo.frame", true), (Tab::Repair, "photo.repair", true), (Tab::Info, "photo.info", true)];
pub fn ui(ui: &mut Ui, s: &mut Session, scopes: &mut crate::scopes::Scopes, area: Rect) {
    let first = ui.param_count();
    Panel::new("inspector", tr("panel.inspector")).show(ui, area, |ui| {
        let mut r = ui.avail();
        // the photo in the viewer is always what is changed (4.9a): also in an album that was just opened, before anybody pressed one. (An album or a job that is chosen stays so, a job as
        // long as its queue is seen.)
        let unseen = s.sel.iter().any(|o| matches!(o, crate::objects::Obj::Job(_))) && !crate::layout::shown(ui, s.page, PanelId::Queue);
        if s.seq().is_some_and(|q| q.album) && (unseen || s.target_clip().is_none()) && let Some(c) = s.clip_under_playhead() {
            s.sel.replace(crate::objects::Obj::Clip(c.id));
            ui.repaint()
        }
        crate::photo_tether::ui(ui, s, &mut r);
        let photo = s.target_clip().filter(|_| s.seq().is_some_and(|q| q.album));
        let Some(c) = photo else {
            // (where there are no photos the viewer says how they come)
            if s.seq().is_some_and(|q| q.video.iter().any(|t| !t.clips.is_empty())) {
                EmptyState { icon: "gallery", text: tr("photo.none").text, hint: "", cmds: &[] }.show(ui, r)
            }
            return;
        };
        crate::photo_scope::ui(ui, s, &c, scopes, &mut r);
        crate::photo_parts::ui(ui, s, &c, &mut r);
        crate::photo_merge::foot(ui, s, &mut r);
        let tab = tab(ui, s, &c, &mut r);
        if tab != Tab::Frame && crate::photo_crop::editing(s).is_some() {
            s.sub.clear()
        }
        // (a repair is seen, and can be meant, only while its tab is open)
        if tab != Tab::Repair && s.sub.iter().any(|o| matches!(o, crate::objects::Obj::Spot(..))) {
            s.sub.clear()
        }
        if tab != Tab::Frame && s.pick.aim == Some(crate::desk::pick::Aim::Guide) {
            s.pick.aim = None
        }
        let grid = columns(ui);
        *ui.state::<Theirs>(theirs_id()) = Theirs(theirs(s, &c));
        // (a mask that was asked for is not there yet: they are for it)
        let wait = crate::photo_parts::waits(ui, s).filter(|_| matches!(tab, Tab::Light | Tab::Colour | Tab::Detail));
        ui.unavailable(wait.as_deref(), |ui| {
            ui.rows_in(grid, |ui| match tab {
                Tab::Light => crate::photo_light::ui(ui, s, &c, r),
                Tab::Colour => crate::photo_colour::ui(ui, s, &c, r),
                Tab::Detail => crate::photo_detail::ui(ui, s, &c, r),
                Tab::Frame => crate::photo_frame::ui(ui, s, &c, r),
                Tab::Repair => crate::photo_repair::ui(ui, s, &c, r),
                Tab::Info => crate::photo_info::ui(ui, s, &c, r),
            })
        })
    });
    tries(ui, s);
    // (Tab walks through what is there)
    let rows = ui.param_order().split_off(first);
    *ui.state::<Vec<String>>(crate::inspector::rows_id()) = rows;
}
/// What the group of a photo does to the rows of "This photo", by their keys, as it is said beside them: the photo shows it, though its own sliders are at nothing.
#[derive(Default)]
struct Theirs(Vec<(String, String)>);
fn theirs_id() -> Id {
    Id::new("photo.theirs")
}
fn theirs(s: &Session, c: &pn_model::Clip) -> Vec<(String, String)> {
    use pn_commands::tools::{photo_effects as fx, photo_parts::is_mask};
    let Some((k, n)) = s.target_node().filter(|t| crate::photo_parts::by_itself(s, t.0)) else { return vec![] };
    // (a part of the group is a chip of its own; photos of several groups have nothing in common)
    if s.node(k, n).is_some_and(is_mask) || s.target_clips().iter().any(|x| x.group != c.group) {
        return vec![];
    }
    let Some(g) = s.f.p.groups.iter().find(|g| g.id == c.group) else { return vec![] };
    let say = |v: f32, decimals: u8, signed: bool| NumFmt { decimals, unit: "", signed }.number(v);
    let mut out = vec![];
    let node = crate::photo_parts::whole(s, c, g.id);
    let keep = |d: &pn_model::ParamDef| crate::photo_light::LIGHT.contains(&d.id) || crate::photo_detail::NOISE.contains(&d.id) || matches!(d.id, "temp" | "tint" | "saturation" | "color_boost");
    if let Some(p) = Params::of(s, &[crate::objects::Obj::Node(g.id, node)], false, keep).filter(|_| node != 0) {
        for (i, id) in schemas::node().defs.iter().filter(|d| keep(d)).filter_map(|d| Some((p.index(d.id)?, d.id))) {
            let (d, v) = (p.desc(i), p.value(i).v[0]);
            if v != d.def[0] {
                out.push((id.to_string(), say(v, decimals(&d), d.smin < 0.0)))
            }
        }
    }
    if let Some(n) = s.node(g.id, node) {
        out.extend(crate::photo_colour::mixed(n).into_iter().filter(|x| x.1 != 0.0).map(|(k, v)| (k, say(v, 0, true))))
    }
    for k in ["sharpening", "texture", "clarity", "dehaze", "vignette", "grain", "purple_fringe", "green_fringe"] {
        let v = fx::value(&g.fx, k);
        if v != fx::usual(k) && v != 0.0 {
            out.push((k.to_string(), say(v, 0, fx::range(k).0 < 0.0)))
        }
    }
    if fx::value(&g.fx, "black_and_white") > 0.0 {
        out.push(("black_and_white".into(), tr("photo.on").to_string()))
    }
    out
}
/// It stands between the name of the row and its slider, small and dim: in words, by the mark of groups, or the number alone, as there is room for it.
pub(crate) fn of_group(ui: &mut Ui, r: Rect, name: &str, key: &str) {
    let Some(v) = ui.state::<Theirs>(theirs_id()).0.iter().find(|x| x.0 == key).map(|x| x.1.clone()) else { return };
    let (t, said) = (ui.theme, trf("photo.of_group", &[("v", &v)]));
    let (names, n) = (ui.row_columns(r).0, ui.draw.text.width(&v, N10).ceil());
    let from = names.x + ui.draw.text.width(name, T11).ceil() + 4.0;
    let mut room = rect(from, r.y, (names.r() + 4.0 - from).max(0.0), r.h);
    // (a long name leaves none: then before its own number)
    if room.w < n {
        room = rect(r.r() - dim::PAD - UNIT - DIGITS - 6.0, r.y, n, r.h)
    }
    let at = room;
    if ui.draw.text.width(&said, T10).ceil() <= room.w {
        ui.draw.text_in(room, &said, T10, t.text_3, Align::Right);
    } else {
        ui.draw.text_in(room.cut_r(n), &v, N10, t.text_3, Align::Right);
        if room.w >= 12.0 {
            ui.draw.icon(room.cut_r(12.0), "group", 10.0, t.text_3)
        }
    }
    ui.node(Id::NONE, (key, "group"), at, Role::Text, &said, |_| {});
}
/// As many decimals as a photo shows: stops two, what goes to 100 none.
fn decimals(d: &ParamDesc) -> u8 {
    if d.smax - d.smin > 20.0 { 0 } else { 2 }
}
/// The columns of every row of the page: those of the tabs and those of a mask.
pub(crate) fn columns(ui: &mut Ui) -> RowGrid {
    RowGrid { names: names_end(ui), digits: DIGITS, unit: UNIT }
}
/// Room for a number: five digits.
const DIGITS: f32 = 48.0;
/// Free beside a number for its unit: "%", "°" and "K" have room in it.
const UNIT: f32 = 12.0;
/// Where the names of the rows end, the same in every tab: behind the longest of them.
pub(crate) fn names_end(ui: &mut Ui) -> f32 {
    let nodes = schemas::node().defs.iter().filter(|d| crate::photo_light::LIGHT.contains(&d.id) || crate::photo_detail::NOISE.contains(&d.id) || matches!(d.id, "color_boost" | "saturation" | "tint"));
    let names = nodes.map(|d| crate::params::param_name(d)).chain(ROW_NAMES.iter().map(|k| tr(k).text));
    let w = names.map(|n| ui.draw.text.width(n, T11).ceil()).fold(0.0, f32::max);
    // (beside a short name there is room for what its group does)
    (w + 8.0).clamp(80.0, 120.0)
}
/// Rows with the longest names that are no parameter of a node.
const ROW_NAMES: [&str; 13] = [
    "photo.black_and_white",
    "photo.white_balance",
    "photo.look_amount",
    "photo.grading_balance",
    "photo.sharpening",
    "photo.sharpening_masking",
    "photo.texture",
    "photo.straighten",
    "photo.distortion",
    "photo.edge_distortion",
    "photo.purple_fringe",
    "photo.aberration_red",
    "photo.aberration_blue",
];
/// What photographers call a parameter of a node.
pub(crate) fn own_name(d: &pn_model::ParamDef) -> Option<&'static str> {
    const NAMES: [(&str, &str); 16] = [
        ("sharpen", "photo.sharpening"),
        ("sharpen_radius", "photo.sharpening_radius"),
        ("highlights", "photo.highlights"),
        ("shadows", "photo.shadows"),
        ("color_boost", "photo.vibrance"),
        ("nr_luma", "photo.noise_luminance"),
        ("nr_chroma", "photo.noise_colour"),
        ("raw_temperature", "photo.temperature"),
        ("raw_tint", "photo.tint"),
        ("log_shadow", "photo.shadows"),
        ("log_mid", "photo.midtones"),
        ("log_high", "photo.highlights"),
        ("offset", "photo.global"),
        ("qual_lum", "part.tones"),
        ("qual_size", "part.width"),
        ("qual_soft", "part.soft"),
    ];
    let own = matches!(d.group, "primary" | "wheels" | "log" | "nr" | "detail" | "raw" | "qualifier");
    NAMES.iter().find(|n| own && n.0 == d.id).map(|n| tr(n.1).text)
}
/// Which tabs something was changed in, by a person: what import did counts as nothing.
fn changed(s: &Session, c: &pn_model::Clip) -> u32 {
    let node = s.target_node().and_then(|(k, n)| s.node(k, n));
    let of = |ids: &[&str]| node.is_some_and(|n| ids.iter().any(|id| !n.params.is_default(id)));
    let group = |g: &[&str]| node.is_some_and(|n| schemas::node().defs.iter().any(|d| g.contains(&d.group) && !n.params.is_default(d.id)));
    let fx = |ids: &[&str]| ids.iter().any(|k| now(s, c, k) != 0.0);
    let lies = |ids: &[&str]| ids.iter().any(|k| !c.video.is_default(k));
    let m = s.f.p.media.get(&c.media);
    let part = node.is_some_and(pn_commands::tools::photo_parts::is_mask);
    let white = m.is_some_and(|m| m.decode.raw.kelvin != 0 && !pn_commands::tools::photo_white::as_shot(&s.f.p, c));
    TABS.iter().enumerate().filter(|(_, t)| match t.0 {
        Tab::Light => of(&crate::photo_light::LIGHT) || group(&["softclip"]) || node.is_some_and(|n| n.curves != pn_model::Curves::default()) || !part && crate::photo_hdr::changed(c),
        Tab::Colour => of(&["temp", "tint", "saturation", "color_boost", "offset"]) || group(&["slice", "log"]) || !part && (white || !pn_commands::tools::photo_looks::now(c).0.is_empty() || !pn_commands::tools::photo_point::of_photo(&s.f.p, c).is_empty()) || !part && fx(&["black_and_white"]),
        Tab::Detail => of(&crate::photo_detail::NOISE) || part && (of(&crate::photo_detail::PART) || of(&crate::photo_detail::PART_FX)) || !part && fx(&["sharpening", "texture", "clarity", "dehaze", "vignette", "grain"]) || !part && crate::photo_blur::changed(s, c),
        Tab::Frame => lies(&["crop", "rotation", "pitch", "yaw", "distort", "distort_edge", "flip_h", "flip_v"]) || m.is_some_and(|m| m.decode.raw.lens == Some(false)) || fx(&["purple_fringe", "green_fringe"]) || fx(&["aberration_red", "aberration_blue"]) && !pn_engine::photos::likeness(c),
        Tab::Repair => !pn_commands::tools::photo_repair::of(c).is_empty(),
        Tab::Info => false,
    }).fold(0, |v, (i, _)| v | 1 << i)
}
fn tab(ui: &mut Ui, s: &Session, c: &pn_model::Clip, r: &mut Rect) -> Tab {
    let shown: Vec<&(Tab, &str, bool)> = TABS.iter().filter(|t| t.2).collect();
    let marks = changed(s, c);
    let items: Vec<Choice> = shown.iter().map(|t| Choice::new(t.1, tr(t.1).text)).collect();
    let mut at = ui.persist.get(KEPT).and_then(|k| shown.iter().position(|t| t.1 == k)).unwrap_or(0);
    let line = r.cut_t(28.0);
    ui.draw.rect(line, ui.theme.bg_header);
    if Tabs::new(crate::desk::cap("photo.tabs"), &items).modified(marks).show(ui, line, &mut at).changed {
        ui.persist.set(KEPT, shown[at].1);
        ui.relayout()
    }
    shown[at].0
}

/// Addresses of values that are no parameter of one thing begin with this: "ui:photo/clarity".
pub(crate) const ROWS: &str = "ui:photo/";
/// What such a value is called.
pub(crate) fn title(k: &str) -> Option<&'static str> {
    let all = [crate::photo_colour::STRINGS, crate::photo_point::STRINGS, crate::photo_detail::STRINGS, crate::photo_frame::STRINGS];
    let name = all.iter().flat_map(|s| s.iter()).find(|e| e.0.strip_prefix("photo.") == Some(k)).map(|e| tr(e.0).text);
    name.or_else(|| pn_commands::tools::RAW_WHITE.iter().find(|d| d.id == k).map(|d| crate::params::param_name(d)))
}
// ------------------------------------------------------------------ rows of the tabs: their columns are those of C-25, one for the whole column
/// A section; whether it is open.
pub(crate) fn head(ui: &mut Ui, title: &'static str) -> bool {
    Section::new(crate::desk::cap(title)).persist(title).show(ui).open
}
/// A section that is closed where there is no room for it, until somebody opens it.
pub(crate) fn head_low(ui: &mut Ui, title: &'static str, low: bool) -> bool {
    Section::new(crate::desk::cap(title)).persist(title).closed(low).show(ui).open
}
/// The same of what is of one photo, whatever is lit above: it says so where the photo is in a set. `addr`: a press on its title makes this the subject.
pub(crate) fn head_own(ui: &mut Ui, s: &Session, title: &'static str, c: &pn_model::Clip, addr: &str) -> bool {
    let note = if c.group != 0 { crate::photo_parts::these(s) } else { String::new() };
    Section::new(crate::desk::cap(title)).persist(title).addr(addr).note(&note).show(ui).open
}
/// The same of a tab that has no sections. `pad`: what its rows keep free at the sides.
pub(crate) fn own(ui: &mut Ui, s: &Session, c: &pn_model::Clip, pad: f32) {
    if c.group != 0 {
        let r = ui.alloc_fill(18.0);
        ui.draw.text_in(r.inset2(pad, 0.0), &crate::photo_parts::these(s), T10, ui.theme.text_3, Align::Right);
    }
}
/// What is changed now is of the chosen photos alone, whatever is lit: a crop, a repair, what is said of a photo.
pub(crate) fn single(ui: &Ui, s: &Session) -> bool {
    s.page == Page::Photo && (crate::photo_crop::editing(s).is_some() || matches!(ui.persist.get(KEPT), Some("photo.repair" | "photo.info")))
}
const KEPT: &str = "photo.tab";
/// That tab is open from now on ("photo.frame").
pub(crate) fn show_tab(ui: &mut Ui, key: &str) {
    if ui.persist.get(KEPT) != Some(key) {
        ui.persist.set(KEPT, key);
        ui.relayout()
    }
}
/// A mask is changed by sliders of light, colour and detail: one of these tabs is open.
pub(crate) fn show_sliders(ui: &mut Ui) {
    if matches!(ui.persist.get(KEPT), Some("photo.frame" | "photo.repair" | "photo.info")) {
        show_tab(ui, "photo.light")
    }
}
/// The photos that a row changes, each with its set where that is lit: the one that is looked at, then the others that are chosen.
pub(crate) fn all(s: &Session, c: &pn_model::Clip) -> Vec<pn_model::ClipRef> {
    let mut v = crate::photo_grid::meant(s);
    match v.iter().position(|x| x.id == c.id) {
        Some(i) => v[..=i].rotate_right(1),
        None => v = s.clip_ref(c.id).cloned().into_iter().collect(),
    }
    v
}
/// Their addresses.
pub(crate) fn ids(s: &Session, c: &pn_model::Clip) -> Vec<String> {
    all(s, c).iter().map(|x| format!("clip:{}", x.id)).collect()
}
/// A value of several photos: that of the one that is looked at, and how far the others are from it.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Has {
    pub now: f32,
    lo: f32,
    hi: f32,
}
impl Has {
    /// The first is the one that is looked at.
    pub fn of(v: impl Iterator<Item = f32>) -> Has {
        let all: Vec<f32> = v.collect();
        let end = |f: fn(f32, f32) -> f32| all.iter().copied().reduce(f).unwrap_or(0.0);
        Has { now: all.first().copied().unwrap_or(0.0), lo: end(f32::min), hi: end(f32::max) }
    }
    pub fn most(&self) -> f32 {
        self.hi
    }
    pub fn mixed(&self) -> bool {
        self.lo != self.hi
    }
    /// As a row shows it.
    pub fn val(&self) -> ParamVal<'static> {
        ParamVal { mixed: self.mixed(), lo: self.lo, hi: self.hi, ..ParamVal::scalar(self.now) }
    }
}
/// What the chosen photos have of something.
pub(crate) fn has(s: &Session, c: &pn_model::Clip, of: impl Fn(&pn_model::Clip) -> f32) -> Has {
    let v = all(s, c);
    if v.is_empty() { Has::of(std::iter::once(of(c))) } else { Has::of(v.iter().map(|x| of(x))) }
}
/// What a row says of a value: what it becomes, or (where the photos differ, G-50) how much more each has then. None: nothing of the value. `def`: what resetting says.
/// `round`: steps of one.
pub(crate) fn said(ui: &mut Ui, key: &str, a: ParamAct, has: &Has, def: serde_json::Value, round: f32) -> Option<(serde_json::Value, EditPhase)> {
    let r = |v: f32| (v * round).round() / round + 0.0;
    Some(match a {
        ParamAct::Set { v, delta: Some(step), phase, .. } => {
            // (counted from where the gesture began)
            let from = ui.state::<f32>(Id::new(("photo.from", key)));
            if phase == EditPhase::Begin {
                *from = has.now
            }
            (serde_json::json!({"add": r(if phase == EditPhase::Once { step[0] } else { v[0] - *from })}), phase)
        }
        ParamAct::Set { v, phase, .. } => (serde_json::json!(r(v[0])), phase),
        ParamAct::Exact(x) => (serde_json::json!(r(x as f32)), EditPhase::Once),
        ParamAct::Reset => (def, EditPhase::Once),
        _ => return None,
    })
}
/// A parameter of the node that is changed. A photo has no time: there are no keyframes.
pub(crate) fn row(ui: &mut Ui, p: &mut Params, id: &str) {
    let Some(i) = p.index(id) else { return };
    // (a factor about 1 is shown as everywhere: how much more or less of it there is, G-52a)
    let r = ui.alloc_fill(dim::ROW);
    let acts = {
        let (mut d, v) = (p.desc(i), p.value(i));
        if let Some(def) = schemas::node().def(id) {
            d.name = crate::params::param_name(def)
        }
        d.decimals = Some(decimals(&d));
        d.animatable = false;
        // (stops are what photographers count in; the word would push its number away from the others)
        if d.id == "exposure" {
            d.unit = ""
        }
        let acts = ui.param_at(r, &d, &v, ParamLook::Row);
        of_group(ui, r, d.name, id);
        acts
    };
    acts.into_iter().for_each(|a| p.act(i, a))
}
/// A switch of `photo op=edit`: on where `has` is more than nothing.
pub(crate) fn switch(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, name: &'static str, k: &str, has: Has, yes: serde_json::Value, no: serde_json::Value) {
    let r = ui.alloc_fill(dim::ROW);
    let d = ParamDesc { animatable: false, ..ParamDesc::bool(k, tr(name).text) };
    let addr = format!("{ROWS}{k}");
    let v = ParamVal { mixed: (has.lo > 0.0) != (has.hi > 0.0), ..ParamVal::scalar((has.now > 0.0) as u8 as f32) };
    let acts = ui.param_at(r, &d, &v.addr(&addr), ParamLook::Row);
    of_group(ui, r, d.name, k);
    for a in acts {
        match a {
            ParamAct::Set { v, .. } => act(ui, s, c, serde_json::json!({k: if v[0] > 0.5 { &yes } else { &no }}), tr(name).text),
            ParamAct::Reset => act(ui, s, c, serde_json::json!({k: no}), tr(name).text),
            _ => (),
        }
    }
}
/// A value of `photo op=edit`: `d.id` is its name there. `alone`: of this photo, whatever its set is.
pub(crate) fn number(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, d: &ParamDesc, has: Has, alone: bool, addr: &str) {
    number_or_why(ui, s, c, d, has, alone, addr, None)
}
/// The same, or why it cannot be changed now.
#[allow(clippy::too_many_arguments)]
fn number_or_why(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, d: &ParamDesc, has: Has, alone: bool, addr: &str, why: Option<&str>) {
    let r = ui.alloc_fill(dim::ROW);
    let d = ParamDesc { animatable: false, ..*d };
    let k = 10f32.powi(d.decimals.unwrap_or(2) as i32);
    let own = format!("{ROWS}{}", d.id);
    let addr = if addr.is_empty() { &own } else { addr };
    // (camera RAW goes back to the light of its own photo)
    let def = if d.id.starts_with("raw_") { serde_json::Value::Null } else { serde_json::json!((d.def[0] * k).round() / k) };
    let acts = ui.param_at(r, &d, &ParamVal { reason: why, ..has.val().addr(addr) }, ParamLook::Row);
    of_group(ui, r, d.name, d.id);
    for a in acts {
        let Some((v, phase)) = said(ui, &own, a, &has, def.clone(), k) else { continue };
        let a = serde_json::json!({"op": "edit", "ids": ids(s, c), "alone": alone, "values": {d.id: v}});
        if let Err(e) = s.drag(phase, &step(s, c, alone, d.name), "photo", a) {
            ui.set_hint(&e)
        }
    }
}
/// A line of a list in the column: what it says begins where the names of all rows do.
pub(crate) fn line(ui: &mut Ui, key: &str, text: &str, on: bool, r: Rect) -> Response {
    let id = ui.make_id(key);
    let (o, t) = (ui.interact(r, id, Sense::PART), ui.theme);
    if on || o.hovered {
        ui.draw.rrect(rect(r.x - 6.0, r.y, r.w + 6.0, r.h), R3, if on { t.bg_on } else { t.bg_hover })
    }
    ui.draw.text_elided(r, text, T11, if on || o.hovered { t.text_1 } else { t.text_2 }, Align::Left, Elide::End);
    ui.node(id, key, r, Role::Toggle, text, |n| {
        n.flag(Flags::CHECKED, on);
    });
    o
}
/// A list in a row: what is lit or chosen of it, and how far that is (`try_out`).
pub(crate) fn choice(ui: &mut Ui, id: &str, name: &str, items: &[Choice], at: usize, mixed: bool) -> Option<(usize, EditPhase)> {
    choice_beside(ui, id, name, items, at, mixed, 0.0)
}
/// The same with `room` free at its right for a button. `mixed`: the chosen photos have different ones.
pub(crate) fn choice_beside(ui: &mut Ui, id: &str, name: &str, items: &[Choice], at: usize, mixed: bool, room: f32) -> Option<(usize, EditPhase)> {
    let d = ParamDesc { preview: true, ..ParamDesc::choice(id, name, items) };
    let mut r = ui.alloc_fill(dim::ROW);
    r.cut_r(room);
    let addr = format!("{ROWS}{id}");
    let acts = ui.param_at(r, &d, &ParamVal { mixed, ..ParamVal::scalar(at as f32) }.addr(&addr), ParamLook::Row);
    acts.into_iter().find_map(|a| match a {
        ParamAct::Set { v, phase, .. } => Some((v[0] as usize, phase)),
        ParamAct::Reset => Some((0, EditPhase::Once)),
        _ => None,
    })
}
/// What is lit in an open list: seen in the viewer alone. The project stays as it is until it is chosen.
#[derive(Default)]
struct Tried(Option<(String, serde_json::Value)>);
fn tried() -> Id {
    Id::new("photo.tried")
}
/// What is lit in a list is seen on the photo and changes nothing (`what` is its name there); what is chosen is one step (G-81). `values` None: that line is none of
/// `photo op=edit`.
pub(crate) fn try_out(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, name: &str, what: &str, phase: EditPhase, values: Option<serde_json::Value>) {
    let looks = matches!(phase, EditPhase::Begin | EditPhase::Change);
    let args = |v: &serde_json::Value| serde_json::json!({"op": "edit", "ids": ids(s, c), "alone": alone(s), "values": v});
    let seen = values.as_ref().filter(|_| looks).map(|v| (format!("{name} · {what}"), args(v)));
    *ui.state::<Tried>(tried()) = Tried(seen);
    if looks {
        return tries(ui, s);
    }
    if let Some(v) = values.filter(|_| phase != EditPhase::Cancel) {
        dragged(ui, s, c, EditPhase::Once, v, name)
    }
}
/// It is seen as long as the list is open, however that closes.
fn tries(ui: &mut Ui, s: &mut Session) {
    let open = ui.any_popup();
    let t = ui.state::<Tried>(tried());
    if !open {
        t.0 = None
    }
    if let Some((name, args)) = t.0.clone() {
        s.hover_choice(ui, &name, "photo.list", "photo", args, None)
    }
}
/// Values of `photo op=edit` while something is dragged: one step.
pub(crate) fn dragged(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, phase: EditPhase, values: serde_json::Value, name: &str) {
    let alone = alone(s);
    let a = serde_json::json!({"op": "edit", "ids": ids(s, c), "alone": alone, "values": values});
    if let Err(e) = s.drag(phase, &step(s, c, alone, name), "photo", a) {
        ui.set_hint(&e)
    }
}
/// Values of `photo op=edit`, of the set or of the photo as it is lit, as one step.
pub(crate) fn act(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, values: serde_json::Value, name: &str) {
    let alone = alone(s);
    s.run(ui, "photo", serde_json::json!({"op": "edit", "ids": ids(s, c), "alone": alone, "values": values, "label": name}));
}
/// "This photo" is lit: what is chosen changes without its sets. (Where nothing is in a set there is nothing to choose, and it is all one.)
pub(crate) fn alone(s: &Session) -> bool {
    let Some((k, n)) = s.target_node() else { return s.any_apart() };
    // (a mask says by itself whose it is)
    crate::photo_parts::by_itself(s, k) || !s.node(k, n).is_some_and(pn_commands::tools::photo_parts::is_mask) && s.any_apart()
}
/// The group whose look is changed with this photo. None: the photo alone.
pub(crate) fn set(s: &Session, c: &pn_model::Clip) -> Option<pn_base::Id> {
    s.set_node(c).filter(|_| !alone(s)).map(|n| n.0)
}
/// The set that a row changes which is of no parameter by itself: "Set of 3". None: one photo, or the subject says it.
pub(crate) fn whose(s: &Session) -> Option<String> {
    let of = s.sub.lead.clone().or_else(|| s.sub.iter().last().cloned())?;
    let c = s.target_clip().filter(|_| s.page == Page::Photo && matches!(&of, crate::objects::Obj::Param(a) if a.starts_with(ROWS)))?;
    set(s, &c).map(|_| crate::photo_parts::sets(s))
}
/// Whose name a step has: the set that changes, or the photo.
pub(crate) fn step(s: &Session, c: &pn_model::Clip, alone: bool, name: &str) -> String {
    let n = s.target_clips().len();
    let of = if !alone && s.target_clips().iter().any(|c| s.set_node(c).is_some()) { crate::photo_parts::sets(s) } else if n > 1 { crate::photo_parts::photos(n) } else { c.name.clone() };
    format!("{name} · {of}")
}
/// Whose a step is that changes nodes of photos: the mask, and the photo, its group, or how many photos they are.
pub(crate) fn of_step(s: &Session, objs: &[crate::objects::Obj]) -> Option<String> {
    use crate::objects::Obj;
    let (Obj::Node(k, n) | Obj::Window(k, n, _)) = objs.first().filter(|_| s.page == Page::Photo && s.seq().is_some_and(|q| q.album))? else { return None };
    let set = s.f.p.groups.iter().any(|g| g.id == *k);
    let of = match s.target_clips().len() {
        _ if set => crate::photo_parts::sets(s),
        0 | 1 => s.clip_ref(*k)?.name.clone(),
        n => crate::photo_parts::photos(n),
    };
    let mask = s.node(*k, *n).filter(|n| pn_commands::tools::photo_parts::is_mask(n)).map(crate::photo_parts::name);
    Some(mask.map_or(of.clone(), |m| format!("{m} · {of}")))
}
/// What a call changes of photos by one number, of which its step says what it became.
pub(crate) fn to_say(s: &Session, tool: &str, args: &serde_json::Value) -> Option<serde_json::Value> {
    let one = args["values"].as_object().is_some_and(|v| v.len() == 1);
    (one && s.page == Page::Photo && (tool == "param_set" || tool == "photo" && args["op"] == "edit")).then(|| args.clone())
}
/// The step that was just made says what its value became: "Exposure +0.72 · 6885.nef".
pub(crate) fn say_step(s: &Session, label: &str, tool: &str, args: &serde_json::Value) {
    let Some(v) = became(s, tool, args) else { return };
    // (a shape that its step names is not said again)
    if args["values"].get("aspect").is_some() && label.contains(':') {
        return;
    }
    let said = match label.split_once(" · ") {
        Some((what, of)) => format!("{what} {v} · {of}"),
        None => format!("{label} {v}"),
    };
    s.app.engine.doc.rename_step(label, &said);
}
fn became(s: &Session, tool: &str, args: &serde_json::Value) -> Option<String> {
    let (k, v) = args["values"].as_object()?.iter().next()?;
    if tool == "param_set" {
        let at = args["target"].as_str().or_else(|| args["targets"][0].as_str())?;
        let (p, i) = s.param(&format!("{at}.{k}"))?;
        let (d, v) = (p.desc(i), p.value(i));
        let number = matches!(d.kind, ParamKind::Float | ParamKind::Int) && !v.mixed;
        return number.then(|| NumFmt { decimals: decimals(&d), unit: "", signed: d.smin < 0.0 }.number(v.v[0]));
    }
    let say = |v: f64, signed: bool| NumFmt { decimals: if v.fract().abs() < 1e-3 { 0 } else { 2 }, unit: "", signed }.number(v as f32);
    match v {
        serde_json::Value::Number(x) => Some(say(x.as_f64()?, pn_commands::tools::photo_effects::range(k).0 < 0.0)),
        serde_json::Value::String(t) if k == "aspect" => Some(t.clone()),
        v => v.get("add")?.as_f64().map(|x| say(x, true)),
    }
}
/// How much there is of an effect, of the photo or of its set.
pub(crate) fn now(s: &Session, c: &pn_model::Clip, k: &str) -> f32 {
    match set(s, c).and_then(|g| s.f.p.groups.iter().find(|x| x.id == g)) {
        Some(g) => pn_commands::tools::photo_effects::value(&g.fx, k),
        None => pn_commands::tools::photo_effects::value(&c.fx, k),
    }
}
/// One effect of the photo, or of its set, by one number: "photo.grain" is the value `grain` of `photo op=edit`, from where to where that goes.
pub(crate) fn effect(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, name: &'static str) {
    use pn_commands::tools::photo_effects::{range, usual};
    let k = name.trim_start_matches("photo.");
    // how sharpening works is what it would begin with while there is none: no value that somebody changed
    let how = matches!(k, "sharpening_radius" | "sharpening_masking");
    let (alone, has, (least, most)) = (alone(s), has(s, c, |x| if how && now(s, x, "sharpening") <= 0.0 { usual(k) } else { now(s, x, k) }), range(k));
    let d = ParamDesc::float(k, tr(name).text).range(least, most).def(usual(k)).decimals(0);
    // (edges of a photo are a pixel or two wide)
    let d = if k == "sharpening_radius" { d.soft(least, 3.0).hard(least, most).decimals(1) } else { d };
    // how sharpening works is nothing without it: the rows stand beside the amount, and say so while there is none
    let first = how && crate::photo_desk::has(s, c, |x| now(s, x, "sharpening")).most() <= 0.0;
    number_or_why(ui, s, c, &d, has, alone, "", first.then(|| tr("photo.sharpening_first").text))
}
/// The frame of an album in pixels of the photo that is open: what zoom counts, and no picture needs more of them. None: it is no photo of the Photo page.
pub fn pixels(s: &Session, q: &pn_model::Sequence) -> Option<Vec2> {
    let c = s.clip_under_playhead().filter(|_| s.page == Page::Photo && q.album)?;
    let (w, h) = pn_commands::tools::photo_whole(q, &c, s.f.p.media.get(&c.media)?);
    Some(vec2(w as f32, h as f32))
}
/// Where the frame of an album has to lie so that the photo of now fills an area, and the part of the frame that is the photo.
pub fn framed(s: &Session, q: &pn_model::Sequence, area: Rect, size: Vec2) -> Option<(Rect, [f32; 4])> {
    if s.page != Page::Photo || !q.album {
        return None;
    }
    let mut c = s.clip_under_playhead()?;
    // while it is cropped by hand all of it is seen
    if crate::photo_crop::editing(s).or_else(|| crate::photo_guides::on(s)) == Some(c.id) {
        c = std::sync::Arc::new(crate::photo_crop::whole(&c))
    }
    let [x, y, w, h] = pn_commands::tools::photo_part(q, &c, s.f.p.media.get(&c.media)?);
    let k = (area.w / (w * size.x).max(1.0)).min(area.h / (h * size.y).max(1.0));
    let (fw, fh) = (size.x * k, size.y * k);
    Some((rect(area.cx() - (x + w * 0.5) * fw, area.cy() - (y + h * 0.5) * fh, fw, fh), [x, y, w, h]))
}
/// Where in a small picture of the album's frame the photo fills a place of these proportions, as corners: the frame around it is seen nowhere.
pub fn inner(s: &Session, aspect: f32) -> Option<[f32; 4]> {
    let q = s.seq().filter(|q| q.album && s.page == Page::Photo)?;
    let c = s.clip_under_playhead()?;
    let part = pn_commands::tools::photo_part(q, &c, s.f.p.media.get(&c.media)?);
    Some(cover(part, aspect * q.height as f32 / q.width.max(1) as f32))
}
/// The middle of a part of a frame that has these proportions, in parts of the frame.
fn cover([x, y, w, h]: [f32; 4], aspect: f32) -> [f32; 4] {
    let (iw, ih) = (w.min(h * aspect), h.min(w / aspect.max(1e-3)));
    let (x, y) = (x + (w - iw) * 0.5, y + (h - ih) * 0.5);
    [x, y, x + iw, y + ih]
}
/// The pixels of the screen (`k` a point) that a photo covers whole: where it begins inside of one, that one is mixed with the black beside it and is not shown.
pub fn covered(r: Rect, k: f32) -> Rect {
    // (what is a hundredth of a pixel off is not)
    let (a, b) = (|v: f32| (v * k - 0.02).ceil() / k, |v: f32| (v * k + 0.02).floor() / k);
    let (x, y) = (a(r.x), a(r.y));
    rect(x, y, (b(r.r()) - x).max(0.0), (b(r.b()) - y).max(0.0))
}
/// A part of a frame that lies there.
/// How far a photo is moved so that it fills an area again, or lies in its middle where it is smaller.
pub fn back_over(photo: Rect, area: Rect) -> Vec2 {
    let by = |a: f32, w: f32, from: f32, room: f32| if w <= room { from + room * 0.5 - (a + w * 0.5) } else { (from - a).min(0.0) + (from + room - a - w).max(0.0) };
    vec2(by(photo.x, photo.w, area.x, area.w), by(photo.y, photo.h, area.y, area.h))
}
/// The photo that is looked at, where its file stops before the end of its picture: what is missing is grey, and nothing says so.
pub fn cut(ui: &mut Ui, s: &Session) -> Option<std::sync::Arc<pn_model::MediaItem>> {
    type Read = crate::bg::Bg<String, bool>;
    static READ: std::sync::OnceLock<Read> = std::sync::OnceLock::new();
    let c = s.clip_under_playhead().filter(|_| s.page == Page::Photo && s.seq().is_some_and(|q| q.album))?;
    let m = s.f.p.media.get(&c.media).filter(|m| !m.offline && m.info.is_still() && matches!(pn_base::file_ext(&m.path).as_str(), "jpg" | "jpeg" | "tif" | "tiff" | "png"))?;
    // (its file may be mended: it is asked now and then whether it is another one)
    let (now, st) = (ui.time(), ui.state::<(String, u64, f64)>(Id::new("photo.cut")));
    if st.0 != m.path || now > st.2 {
        let at = std::fs::metadata(&m.path).ok().map_or(0, |x| x.len() ^ x.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |t| t.as_nanos() as u64));
        *st = (m.path.to_string(), at, now + 5.0)
    }
    let (at, file) = (st.1, m.path.to_string());
    let read = READ.get_or_init(|| crate::bg::Bg::new("pounce.photo-cut", 1, 256));
    let cut = read.get(&file.clone(), at, &ui.waker(), move || Ok(pn_media::photo_cut(std::path::Path::new(&file)) == Some(true)));
    cut.0.filter(|x| *x).map(|_| m.clone())
}
pub fn on(r: Rect, [x, y, w, h]: [f32; 4]) -> Rect {
    rect(r.x + x * r.w, r.y + y * r.h, w * r.w, h * r.h)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_small_picture_has_no_frame_around_it() {
        // a photo of 3:2 in a square, seen at 16:10; one of 2:3
        for (part, want) in [([0.0, 1.0 / 6.0, 1.0, 2.0 / 3.0], [0.0, 0.1875, 1.0, 0.8125]), ([1.0 / 6.0, 0.0, 2.0 / 3.0, 1.0], [1.0 / 6.0, 0.291_67, 5.0 / 6.0, 0.708_33])] {
            let got = cover(part, 1.6);
            assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-3), "{got:?} {want:?}");
        }
    }
    #[test]
    fn a_photo_has_no_row_that_is_half_its_own() {
        let r = covered(rect(10.0, 20.3, 600.0, 399.8), 2.0);
        assert_eq!((r.x, r.y, r.r(), r.b()), (10.0, 20.5, 610.0, 420.0));
        assert_eq!(covered(rect(3.5, 7.0, 10.0, 10.001), 2.0), rect(3.5, 7.0, 10.0, 10.0));
    }
}
