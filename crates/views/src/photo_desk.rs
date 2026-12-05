//! The Photo page: its docks, the column of what changes a photo, and the rows that its tabs share (docs/design/photo-page.md).
use crate::layout::{Dock, PanelId};
use crate::params::Params;
use crate::session::{Page, Session};
use pn_model::schemas;
use pn_ui::i18n::{Entry, tr};
use pn_ui::prelude::*;

pub const STRINGS: &[Entry] = &[
    ("photo.light", "Light", "光线"),
    ("photo.colour", "Colour", "颜色"),
    ("photo.detail", "Detail", "细节"),
    ("photo.none", "Choose a photo to develop it", "选择一张照片开始调整"),
    ("photo.no_album", "These photos are in no album yet", "这些照片还不在相册里"),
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
    let Some((open, album)) = s.seq().map(|q| (q.id, q.album)) else { return };
    let photo = s.page == Page::Photo;
    if photo == album {
        return;
    }
    let right = |id: pn_base::Id| s.f.p.seq(id).is_some_and(|q| q.album == photo);
    let was = s.aside.clone().filter(|a| right(a.seq));
    // the one that was open there, else the one that was made last
    let to = was.as_ref().map(|a| a.seq).or_else(|| s.f.p.sequences.values().filter(|q| q.album == photo && !q.multicam).map(|q| q.id).max());
    let Some(to) = to.filter(|t| *t != open) else { return };
    let now = s.put_aside();
    match s.take_up(to, was) {
        Ok(()) => s.aside = now,
        Err(e) => ui.set_hint(&e.to_string()),
    }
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
    Panel::new("inspector", tr("panel.inspector")).show(ui, area, |ui| {
        let mut r = ui.avail();
        let photo = s.target_clip().filter(|_| s.seq().is_some_and(|q| q.album));
        let Some(c) = photo else {
            let (text, cmds): (_, &[&str]) = if s.seq().is_some_and(|q| q.album) { ("photo.none", &[]) } else { ("photo.no_album", &["media.album"]) };
            EmptyState { icon: "gallery", text: tr(text).text, hint: "", cmds }.show(ui, r);
            return;
        };
        crate::photo_scope::ui(ui, s, &c, scopes, &mut r);
        crate::photo_parts::ui(ui, s, &c, &mut r);
        crate::photo_merge::foot(ui, s, &mut r);
        let tab = tab(ui, s, &c, &mut r);
        if tab != Tab::Frame && crate::photo_crop::editing(s).is_some() {
            s.sub.clear()
        }
        match tab {
            Tab::Light => crate::photo_light::ui(ui, s, &c, r),
            Tab::Colour => crate::photo_colour::ui(ui, s, &c, r),
            Tab::Detail => crate::photo_detail::ui(ui, s, &c, r),
            Tab::Frame => crate::photo_frame::ui(ui, s, &c, r),
            Tab::Repair => crate::photo_repair::ui(ui, s, &c, r),
            Tab::Info => crate::photo_info::ui(ui, s, &c, r),
        }
    });
}
/// What photographers call a parameter of a node.
pub(crate) fn own_name(d: &pn_model::ParamDef) -> Option<&'static str> {
    const NAMES: [(&str, &str); 11] = [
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
    ];
    let own = matches!(d.group, "primary" | "wheels" | "log" | "nr" | "raw");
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
    let part = node.is_some_and(|n| !n.windows.is_empty());
    let white = m.is_some_and(|m| m.decode.raw.kelvin != 0 && !pn_commands::tools::photo_white::as_shot(&s.f.p, c));
    TABS.iter().enumerate().filter(|(_, t)| match t.0 {
        Tab::Light => of(&crate::photo_light::LIGHT) || group(&["softclip"]) || node.is_some_and(|n| n.curves != pn_model::Curves::default()),
        Tab::Colour => of(&["temp", "tint", "saturation", "color_boost", "offset"]) || group(&["slice", "log"]) || !part && (white || !pn_commands::tools::photo_looks::now(c).0.is_empty()) || fx(&["black_and_white"]),
        Tab::Detail => of(&crate::photo_detail::NOISE) || fx(&["sharpening", "texture", "clarity", "dehaze", "vignette", "grain"]),
        Tab::Frame => lies(&["crop", "rotation", "pitch", "yaw", "distort", "flip_h", "flip_v"]) || m.is_some_and(|m| m.decode.raw.lens == Some(false)) || fx(&["purple_fringe", "green_fringe"]) || fx(&["aberration_red", "aberration_blue"]) && !pn_engine::photos::likeness(c),
        // (its list says it)
        Tab::Repair | Tab::Info => false,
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
    let all = [crate::photo_colour::STRINGS, crate::photo_detail::STRINGS, crate::photo_frame::STRINGS];
    let name = all.iter().flat_map(|s| s.iter()).find(|e| e.0.strip_prefix("photo.") == Some(k)).map(|e| tr(e.0).text);
    name.or_else(|| pn_commands::tools::RAW_WHITE.iter().find(|d| d.id == k).map(|d| crate::params::param_name(d)))
}
// ------------------------------------------------------------------ rows of the tabs: their columns are those of C-25, one for the whole column
/// A section; whether it is open.
pub(crate) fn head(ui: &mut Ui, title: &'static str) -> bool {
    Section::new(crate::desk::cap(title)).persist(title).show(ui).open
}
/// The same of what is of one photo, whatever is lit above: it says so where the photo is in a set. `addr`: a press on its title makes this the subject.
pub(crate) fn head_own(ui: &mut Ui, s: &Session, title: &'static str, c: &pn_model::Clip, addr: &str) -> bool {
    let note = if c.group != 0 { crate::photo_parts::these(s) } else { String::new() };
    Section::new(crate::desk::cap(title)).persist(title).addr(addr).note(&note).show(ui).open
}
/// The same of a tab that has no sections.
pub(crate) fn own(ui: &mut Ui, s: &Session, c: &pn_model::Clip) {
    if c.group != 0 {
        let r = ui.alloc_fill(18.0);
        ui.draw.text_in(r.inset2(dim::PAD, 0.0), &crate::photo_parts::these(s), T10, ui.theme.text_3, Align::Right);
    }
}
/// What is changed now is of the chosen photos alone, whatever is lit: a crop, a repair, what is said of a photo.
pub(crate) fn single(ui: &Ui, s: &Session) -> bool {
    s.page == Page::Photo && (crate::photo_crop::editing(s).is_some() || matches!(ui.persist.get(KEPT), Some("photo.repair" | "photo.info")))
}
const KEPT: &str = "photo.tab";
/// The photos that a row changes: those that are chosen, each with its set where that is lit.
fn ids(s: &Session, c: &pn_model::Clip) -> Vec<String> {
    let v = crate::photo_grid::meant(s);
    if v.iter().any(|x| x.id == c.id) { v.iter().map(|x| format!("clip:{}", x.id)).collect() } else { vec![format!("clip:{}", c.id)] }
}
/// A parameter of the node that is changed. A photo has no time: there are no keyframes.
pub(crate) fn row(ui: &mut Ui, p: &mut Params, id: &str) {
    let Some(i) = p.index(id) else { return };
    // a factor about 1 is said as how much more or less of it there is
    let factor = matches!(id, "contrast" | "saturation");
    let acts = {
        let (mut d, mut v) = (p.desc(i), p.value(i));
        if let Some(def) = schemas::node().def(id) {
            d.name = crate::params::param_name(def)
        }
        // as many decimals as a photo shows: stops two, what goes to 100 none
        d.decimals = Some(if d.smax - d.smin > 20.0 { 0 } else { 2 });
        if factor {
            let k = |x: f32| ((x - 1.0) * 1e4).round() / 100.0;
            d = ParamDesc::float(d.id, d.name).soft(-100.0, 100.0).hard(k(d.min), k(d.max)).def(0.0).decimals(0);
            (v.v[0], v.lo, v.hi) = (k(v.v[0]), k(v.lo), k(v.hi))
        }
        d.animatable = false;
        let r = ui.alloc_fill(dim::ROW);
        ui.param_at(r, &d, &v, ParamLook::Row)
    };
    let back = |a: ParamAct| match a {
        ParamAct::Set { v, comps, delta, phase } if factor => ParamAct::Set { v: v.map(|x| 1.0 + x / 100.0), comps, delta: delta.map(|d| d.map(|x| x / 100.0)), phase },
        ParamAct::Exact(x) if factor => ParamAct::Exact(1.0 + x / 100.0),
        a => a,
    };
    acts.into_iter().for_each(|a| p.act(i, back(a)))
}
/// A switch of `photo op=edit`.
pub(crate) fn switch(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, name: &'static str, k: &str, on: bool, yes: serde_json::Value, no: serde_json::Value) {
    let r = ui.alloc_fill(dim::ROW);
    let d = ParamDesc { animatable: false, ..ParamDesc::bool(k, tr(name).text) };
    let addr = format!("{ROWS}{k}");
    for a in ui.param_at(r, &d, &ParamVal::scalar(on as u8 as f32).addr(&addr), ParamLook::Row) {
        match a {
            ParamAct::Set { v, .. } => act(ui, s, c, serde_json::json!({k: if v[0] > 0.5 { &yes } else { &no }}), tr(name).text),
            ParamAct::Reset => act(ui, s, c, serde_json::json!({k: no}), tr(name).text),
            _ => (),
        }
    }
}
/// A value of `photo op=edit`: `d.id` is its name there. `alone`: of this photo, whatever its set is.
pub(crate) fn number(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, d: &ParamDesc, now: f32, alone: bool, addr: &str) {
    let r = ui.alloc_fill(dim::ROW);
    let d = ParamDesc { animatable: false, ..*d };
    let k = 10f32.powi(d.decimals.unwrap_or(2) as i32);
    let own = format!("{ROWS}{}", d.id);
    let addr = if addr.is_empty() { &own } else { addr };
    for a in ui.param_at(r, &d, &ParamVal::scalar(now).addr(addr), ParamLook::Row) {
        let (v, phase) = match a {
            ParamAct::Set { v, phase, .. } => (v[0], phase),
            ParamAct::Exact(x) => (x as f32, EditPhase::Once),
            ParamAct::Reset => (d.def[0], EditPhase::Once),
            _ => continue,
        };
        let a = serde_json::json!({"op": "edit", "ids": ids(s, c), "alone": alone, "values": {d.id: (v * k).round() / k}});
        if let Err(e) = s.drag(phase, &step(s, c, alone, d.name), "photo", a) {
            ui.set_hint(&e)
        }
    }
}
/// A list in a row: what is lit or chosen of it, and how far that is (`try_out`).
pub(crate) fn choice(ui: &mut Ui, id: &str, name: &str, items: &[Choice], at: usize) -> Option<(usize, EditPhase)> {
    let d = ParamDesc { preview: true, ..ParamDesc::choice(id, name, items) };
    let r = ui.alloc_fill(dim::ROW);
    let addr = format!("{ROWS}{id}");
    let acts = ui.param_at(r, &d, &ParamVal::scalar(at as f32).addr(&addr), ParamLook::Row);
    acts.into_iter().find_map(|a| match a {
        ParamAct::Set { v, phase, .. } => Some((v[0] as usize, phase)),
        ParamAct::Reset => Some((0, EditPhase::Once)),
        _ => None,
    })
}
/// What is lit is seen on the photo, what is chosen stays: one step (G-81).
pub(crate) fn try_out(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, phase: EditPhase, values: serde_json::Value, name: &str) {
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
    s.target_node().is_some_and(|t| crate::photo_parts::by_itself(s, t.0))
}
/// The group whose look is changed. None: the photo alone.
pub(crate) fn set(s: &Session, c: &pn_model::Clip) -> Option<pn_base::Id> {
    s.set_node(c).filter(|n| s.target_node().is_some_and(|t| t.0 == n.0)).map(|n| n.0)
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
/// How much there is of an effect, of the photo or of its set.
pub(crate) fn now(s: &Session, c: &pn_model::Clip, k: &str) -> f32 {
    match set(s, c).and_then(|g| s.f.p.groups.iter().find(|x| x.id == g)) {
        Some(g) => pn_commands::tools::photo_effects::value(&g.fx, k),
        None => pn_commands::tools::photo_effects::value(&c.fx, k),
    }
}
/// One effect of the photo, or of its set, by one number: "photo.grain" is the value `grain` of `photo op=edit`.
pub(crate) fn effect(ui: &mut Ui, s: &mut Session, c: &pn_model::Clip, name: &'static str, least: f32) {
    let k = name.trim_start_matches("photo.");
    let (alone, now) = (alone(s), now(s, c, k));
    let d = ParamDesc::float(k, tr(name).text).range(least, 100.0).def(0.0).decimals(0);
    number(ui, s, c, &d, now, alone, "")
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
    if crate::photo_crop::editing(s) == Some(c.id) {
        c = std::sync::Arc::new(crate::photo_crop::whole(&c))
    }
    let [x, y, w, h] = pn_commands::tools::photo_part(q, &c, s.f.p.media.get(&c.media)?);
    let k = (area.w / (w * size.x).max(1.0)).min(area.h / (h * size.y).max(1.0));
    let (fw, fh) = (size.x * k, size.y * k);
    Some((rect(area.cx() - (x + w * 0.5) * fw, area.cy() - (y + h * 0.5) * fh, fw, fh), [x, y, w, h]))
}
/// The pixels of the screen (`k` a point) that a photo covers whole: where it begins inside of one, that one is mixed with the black beside it and is not shown.
pub fn covered(r: Rect, k: f32) -> Rect {
    // (what is a hundredth of a pixel off is not)
    let (a, b) = (|v: f32| (v * k - 0.02).ceil() / k, |v: f32| (v * k + 0.02).floor() / k);
    let (x, y) = (a(r.x), a(r.y));
    rect(x, y, (b(r.r()) - x).max(0.0), (b(r.b()) - y).max(0.0))
}
/// A part of a frame that lies there.
pub fn on(r: Rect, [x, y, w, h]: [f32; 4]) -> Rect {
    rect(r.x + x * r.w, r.y + y * r.h, w * r.w, h * r.h)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_photo_has_no_row_that_is_half_its_own() {
        let r = covered(rect(10.0, 20.3, 600.0, 399.8), 2.0);
        assert_eq!((r.x, r.y, r.r(), r.b()), (10.0, 20.5, 610.0, 420.0));
        assert_eq!(covered(rect(3.5, 7.0, 10.0, 10.001), 2.0), rect(3.5, 7.0, 10.0, 10.0));
    }
}
