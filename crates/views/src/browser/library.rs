//! Effects, transitions, titles and generators (4.6 ED1): categories, rows of 32 with a live preview, favourites, recents, search in any spelling.
use super::lines::{Closed, Line, lines};
use super::previews::Previews;
use super::{apply, find, menus};
use crate::moving::By;
use crate::objects::*;
use crate::session::Session;
use pn_engine::thumbs::Prio;
use pn_model::graphics::MAGNIFIER;
use pn_model::{ParamSchema, plug, schemas};
use pn_ui::prelude::*;
use std::collections::HashMap;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum What {
    Effects,
    Transitions,
    Titles,
    Generators,
}
pub const ALL: [What; 4] = [What::Effects, What::Transitions, What::Titles, What::Generators];
pub struct Entry {
    pub obj: Obj,
    pub cat: &'static str,
    /// What it can be found by.
    pub words: String,
}
impl What {
    pub fn key(self) -> &'static str {
        ["effects", "transitions", "titles", "generators"][self as usize]
    }
    fn prefixes(self) -> &'static [&'static str] {
        [&["fx:", "afx:"][..], &["transition:"], &["title:"], &["generator:"]][self as usize]
    }
    fn entries(self) -> Vec<Entry> {
        pn_ui::text::latin::together(|| self.made())
    }
    fn made(self) -> Vec<Entry> {
        let of = |p: &str, v: &'static [ParamSchema], sound: bool| {
            v.iter()
                .map(|f| {
                    let cat = if sound { "audio" } else { f.category };
                    let c = tr(cat_key(cat)).text;
                    Entry { obj: Obj::Preset(format!("{p}:{}", f.id).into()), cat, words: find::words_of(&[f.zh, f.en, pick(f.en, f.zh), f.id, c]) }
                })
                .collect::<Vec<_>>()
        };
        match self {
            What::Effects => {
                let mut v = vec![];
                for (f, e) in schemas::VIDEO_FX.iter().zip(of("fx", schemas::VIDEO_FX, false)) {
                    let cat = e.cat;
                    v.push(e);
                    // its delivered presets follow it
                    let c = tr(cat_key(cat)).text;
                    v.extend(schemas::FX_PRESETS.iter().filter(|p| p.fx() == f.id).map(|p| Entry { obj: Obj::Preset(format!("fx:{}", p.id).into()), cat, words: find::words_of(&[p.zh, p.en, pick(p.en, p.zh), f.zh, f.en, pick(f.en, f.zh), p.id, c]) }));
                }
                v.extend(plugs("fx", plug::Kind::Effect));
                v.extend(graphics("fx").filter(|g| g.0 == MAGNIFIER).map(|g| g.1));
                v.extend(of("afx", schemas::AUDIO_FX, true));
                v
            }
            What::Transitions => of("transition", schemas::TRANSITIONS, false).into_iter().filter(|e| e.cat != "audio").chain(plugs("transition", plug::Kind::Transition)).collect(),
            What::Titles => schemas::TITLE_PRESETS
                .iter()
                .map(|t| Entry { obj: Obj::Preset(format!("title:{}", t.id).into()), cat: t.cat, words: find::words_of(&[t.zh, t.en, pick(t.en, t.zh), t.id, tr(cat_key(t.cat)).text]) })
                .collect(),
            What::Generators => {
                let mut v = of("generator", schemas::GENERATORS, false);
                let name = tr("browser.adjustment").text;
                v.extend(plugs("generator", plug::Kind::Generator));
                v.extend(graphics("generator").filter(|g| g.0 != MAGNIFIER).map(|g| g.1));
                v.push(Entry { obj: Obj::Preset("generator:adjustment".into()), cat: "utility", words: find::words_of(&["调整片段", "Adjustment clip", name]) });
                v
            }
        }
    }
}
/// Those of plug-ins, of OpenFX ones too.
fn plugs(kind: &'static str, of: plug::Kind) -> Vec<Entry> {
    plug::schemas(of).into_iter().chain(pn_model::plugins::openfx(of)).map(|f| Entry { obj: Obj::Preset(format!("{kind}:{}", f.id).into()), cat: f.category, words: find::words_of(&[f.zh, f.en, pick(f.en, f.zh), f.id, tr(cat_key(f.category)).text, tr("plugs.title").text]) }).collect()
}
/// Shapes and callouts, by their ids.
fn graphics(kind: &'static str) -> impl Iterator<Item = (&'static str, Entry)> {
    pn_model::graphics::GRAPHICS.iter().map(move |g| {
        let words = find::words_of(&[g.zh, g.en, pick(g.en, g.zh), g.id, tr(cat_key(g.cat)).text]);
        (g.id, Entry { obj: Obj::Preset(format!("{kind}:{}", g.id).into()), cat: g.cat, words })
    })
}
/// How long a generator is that is placed without another length (`SourceSpec`).
pub const LENGTH: pn_base::Time = pn_base::Time(5 * pn_base::FLICKS);
/// Every generator with the words it is found by: those of one's own first, as in the library.
pub fn generators() -> Vec<(Obj, String)> {
    let shelf = pn_engine::library::shelf();
    let own = shelf.own.iter().filter(|o| o.kind == "generator").map(|o| (Obj::Preset(o.key().into()), find::words_of(&[&o.name, &o.base])));
    own.chain(What::Generators.entries().into_iter().map(|e| (e.obj, e.words))).collect()
}
/// Asked for each frame: the words that they are found by are not made for it.
pub fn how_many() -> usize {
    // (with the adjustment clip; the magnifier is an effect)
    schemas::GENERATORS.len() + plug::schemas(plug::Kind::Generator).len() + pn_model::plugins::openfx(plug::Kind::Generator).len() + pn_model::graphics::GRAPHICS.len() - 1 + 1 + pn_engine::library::shelf().own.iter().filter(|o| o.kind == "generator").count()
}
/// Another number when they may be others, or are called otherwise.
pub fn stamp() -> u64 {
    let lang = pn_ui::i18n::lang() as u64;
    pn_base::hash64(&(crate::number::number(&pn_engine::library::shelf()) as u64).to_le_bytes(), lang + 1 + 2 * (pn_engine::plug::told() + pn_media::ofx::changes()))
}
pub(crate) fn cat_key(c: &str) -> &'static str {
    match c {
        "blur" => "cat.blur",
        "sharpen" => "cat.sharpen",
        "stylize" => "cat.stylize",
        "light" => "cat.light",
        "film" => "cat.film",
        "distort" => "cat.distort",
        "color" => "cat.color",
        "matte" => "cat.matte",
        "restore" => "cat.restore",
        "art" => "cat.art",
        "time" => "cat.time",
        "dissolve" => "cat.dissolve",
        "wipe" => "cat.wipe",
        "motion" => "cat.motion",
        "test" => "cat.test",
        "texture" => "cat.texture",
        "utility" => "cat.utility",
        "audio" => "cat.audio",
        "title" => "cat.title",
        "lower" => "cat.lower",
        "chapter" => "cat.chapter",
        "caption" => "cat.caption",
        "social" => "cat.social",
        "credits" => "cat.credits",
        "info" => "cat.info",
        "shape" => "cat.shape",
        "callout" => "cat.callout",
        _ => "cat.other",
    }
}
pub const STRINGS: &[pn_ui::i18n::Entry] = &[
    ("cat.blur", "Blur", "模糊"),
    ("cat.sharpen", "Sharpen", "锐化"),
    ("cat.stylize", "Stylize", "风格化"),
    ("cat.light", "Light", "光"),
    ("cat.film", "Film", "胶片"),
    ("cat.distort", "Distort", "变形"),
    ("cat.color", "Colour", "色彩"),
    ("cat.matte", "Matte and shape", "遮罩与形状"),
    ("cat.restore", "Restore", "修复"),
    ("cat.art", "Artistic", "艺术"),
    ("cat.time", "Time", "时间"),
    ("cat.dissolve", "Dissolve", "溶解"),
    ("cat.wipe", "Wipe", "划像"),
    ("cat.motion", "Motion", "运动"),
    ("cat.template", "Templates", "模板"),
    ("cat.shape", "Shapes", "形状"),
    ("cat.callout", "Callouts", "标注"),
    ("cat.test", "Test patterns", "测试图"),
    ("cat.texture", "Texture", "纹理"),
    ("cat.utility", "Utility", "实用"),
    ("cat.audio", "Sound", "声音"),
    ("cat.title", "Titles", "标题"),
    ("cat.lower", "Lower thirds", "人名条"),
    ("cat.chapter", "Chapters", "章节"),
    ("cat.caption", "Captions", "字幕"),
    ("cat.social", "Social", "竖屏与社交"),
    ("cat.credits", "Credits", "片尾"),
    ("cat.info", "Information", "信息标注"),
    ("cat.other", "Other", "其他"),
    ("library.favourites", "Favourites", "收藏"),
    ("library.own", "My presets", "我的预设"),
    ("library.recent", "Recent", "最近使用"),
];
#[derive(Default)]
pub struct Library {
    search: HashMap<What, String>,
    closed: Closed,
    entries: HashMap<(What, pn_ui::i18n::Lang), Vec<Entry>>,
    menu: Option<Obj>,
    /// What is previewed because it is selected, until something changes; chosen by the keys it moves too.
    kept: Option<(Obj, u64)>,
    by_keys: bool,
    field: Option<WidgetId>,
    recent: HashMap<What, apply::Recent>,
    /// Item whose name is being typed.
    rename: Option<(Obj, String)>,
}
type WidgetId = pn_ui::prelude::Id;
pub const ROW: f32 = 40.0;
/// Picture of a row: the smallest at which a blur is told from another (A11 of the appearance review).
pub const PICTURE: (f32, f32) = (64.0, 36.0);
impl Library {
    /// What is looked for in one of the lists, as if it were typed.
    pub fn find(&mut self, tab: &str, text: String) {
        if let Some(w) = ALL.into_iter().find(|w| w.key() == tab) {
            self.search.insert(w, text);
        }
    }
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, pv: &mut Previews, area: Rect, what: What) {
        let mut r = area;
        self.closed.load(ui, "browser/closed");
        pv.update(ui, s);
        if what == What::Transitions {
            pv.update_cut(s);
        }
        let q = self.search.entry(what).or_default();
        search_row(ui, &mut r, q, &mut self.field, area);
        let q = q.clone();
        let zh = pn_ui::i18n::lang();
        let entries = self.entries.entry((what, zh)).or_insert_with(|| what.entries());
        let mut list: Vec<Line> = vec![];
        let key = |k: &str| format!("{}/{k}", what.key());
        let section = |list: &mut Vec<Line>, closed: &Closed, k: String, name: &str, v: Vec<Obj>| {
            if !v.is_empty() {
                let open = closed.open(&k) || !q.is_empty();
                list.push(Line::head(k, name, v.len(), open));
                if open {
                    list.extend(v.into_iter().map(Line::Item));
                }
            }
        };
        // presets of one's own come first
        let shelf = pn_engine::library::shelf();
        let placed = |mut v: Vec<Obj>| {
            v.sort_by_key(|o| apply::key_of(o).map_or(u32::MAX, |k| shelf.place(&k)));
            v
        };
        let own: Vec<Obj> = shelf.own.iter().filter(|o| what.prefixes().iter().any(|p| p.strip_suffix(':') == Some(o.kind.as_str())) && (q.is_empty() || find::matches(&q, &find::words_of(&[&o.name, &o.base])))).map(|o| Obj::Preset(o.key().into())).collect();
        let templates: Vec<Obj> = match what {
            What::Generators => vec![],
            _ => {
                use pn_commands::tools::TemplateUse as Use;
                let (used, kind) = match what {
                    What::Effects => (Use::Effect, "fx"),
                    What::Transitions => (Use::Transition, "transition"),
                    _ => (Use::Picture, "generator"),
                };
                pn_commands::tools::templates().iter().filter(|t| t.used == used && (q.is_empty() || find::matches(&q, &find::words_of(&[&t.name, tr("cat.template").text])))).map(|t| Obj::Preset(format!("{kind}:{TEMPLATE}{}", t.name).into())).collect()
            }
        };
        let known = |o: &Obj| entries.iter().any(|e| e.obj == *o);
        let mine = |v: Vec<String>| -> Vec<Obj> { v.into_iter().map(|k| apply::from_key(&k)).filter(|o| own.contains(o) || templates.contains(o) || known(o)).filter(|o| q.is_empty() || own.contains(o) || templates.contains(o) || entries.iter().any(|e| e.obj == *o && find::matches(&q, &e.words))).collect() };
        section(&mut list, &self.closed, key("favourites"), tr("library.favourites").text, mine(apply::starred(ui)));
        let recent = self.recent.entry(what).or_default().get(ui);
        if q.is_empty() {
            let mut v = mine(recent);
            v.truncate(5);
            section(&mut list, &self.closed, key("recent"), tr("library.recent").text, v);
        }
        section(&mut list, &self.closed, key("own"), tr("library.own").text, placed(own.clone()));
        section(&mut list, &self.closed, key("template"), tr("cat.template").text, templates);
        let mut cats: Vec<&'static str> = vec![];
        for e in entries.iter() {
            if !cats.contains(&e.cat) {
                cats.push(e.cat);
            }
        }
        for c in cats {
            let v = entries.iter().filter(|e| e.cat == c && find::matches(&q, &e.words)).map(|e| e.obj.clone()).collect();
            section(&mut list, &self.closed, key(c), tr(cat_key(c)).text, placed(v));
        }
        s.media.sections = std::sync::Arc::new(sections(&list));
        if list.is_empty() {
            return super::no_match(ui, r, self.search.entry(what).or_default());
        }
        let mut sel = std::mem::replace(&mut s.sel, Selection::with_kind(Obj::kind_key));
        let starred = apply::starred(ui);
        let mut drag = None;
        let off = apply::all_off(ui);
        let skip = |o: &Obj| apply::key_of(o).is_some_and(|k| off.contains(&k));
        let mut rename = self.rename.take();
        let mut typed = None;
        let out = lines(ui, what.key(), r, &list, ROW, &mut sel, &skip, |ui, o, c, it| {
            let on = apply::key_of(o).is_some_and(|k| starred.contains(&k));
            let name = rename.as_mut().filter(|x| x.0 == *o && it.lit).map(|x| &mut x.1);
            let moved = s.moving.picture(s, o, it.resp.hovered);
            if let Some(f) = row(ui, s, pv, o, c, it, on, moved, skip(o), name) {
                typed = Some(f);
            }
            if it.resp.drag_started && it.resp.button == MouseButton::Left {
                drag = Some((it.resp, o.clone()));
            }
        });
        s.sel = sel;
        if let Some((resp, o)) = drag {
            let name = apply::name(s, &o);
            let v = if s.sel.contains(&o) { s.sel.to_vec() } else { vec![o] };
            let n = v.len();
            let icon = icon_of(&v[0]);
            ui.drag_source(&resp, || ObjDrag(v), move |ui, p| ui.drag_ghost(p, icon, &name, n));
        }
        if let Some(k) = out.toggled {
            self.closed.toggle(ui, "browser/closed", &k);
        }
        let hovered = out.hovered.clone();
        if out.events.iter().any(|e| matches!(e, ItemEvent::Selected(_))) {
            self.by_keys = !ui.input.any_down() && ui.input.released.is_none() && ui.input.pressed.is_none();
        }
        self.rename = rename;
        self.named(ui, s, typed);
        self.events(ui, s, out.events);
        self.viewer(ui, s, pv, hovered);
    }
    /// Takes the item whose name is being typed, for lists that are not drawn here.
    pub fn renaming(&mut self) -> Option<(Obj, String)> {
        self.rename.take()
    }
    /// Gives it back after the rows were drawn; `typed` = the field was left.
    pub fn renamed(&mut self, ui: &mut Ui, s: &mut Session, r: Option<(Obj, String)>, typed: Option<Response>) {
        self.rename = r;
        self.named(ui, s, typed);
    }
    fn named(&mut self, ui: &mut Ui, s: &mut Session, typed: Option<Response>) {
        let Some(f) = typed else { return };
        let Some((o, name)) = self.rename.take() else { return };
        ui.relayout();
        let was = apply::name(s, &o);
        if !f.cancelled && !crate::said::needs_name(s, ui, &name, &was) && name.trim() != was {
            crate::verbs::media::name_item(s, ui, &o, name.trim());
        }
    }
    pub fn events(&mut self, ui: &mut Ui, s: &mut Session, events: Vec<ItemEvent<Obj>>) {
        let mid = ui.id_of("menu");
        for e in events {
            match e {
                ItemEvent::Selected(_) => {
                    s.hold();
                    s.sub.clear();
                    self.kept = s.sel.lead.clone().map(|o| (o, s.f.rev));
                }
                ItemEvent::Open(o) => apply::open(s, ui, &o),
                ItemEvent::Rename(o) => {
                    self.rename = Some((o.clone(), apply::name(s, &o)));
                    ui.relayout();
                }
                ItemEvent::Verb(v) => crate::verbs::media::object(s, ui, &v),
                ItemEvent::Menu(o, _) => {
                    self.menu = o;
                    ui.open_context_menu(mid);
                }
                _ => {}
            }
        }
        let m = self.menu.clone();
        if ui.popup_open(mid) {
            let menu = menus::menu(ui, s, m.as_ref());
            if let Some(v) = ui.context_menu_at(mid, || menu) {
                menus::run(ui, s, m.as_ref(), &v);
            }
        }
    }
    /// The choice under the pointer, or the selected one until something is changed (G-81).
    pub fn viewer(&mut self, ui: &mut Ui, s: &mut Session, pv: &Previews, hovered: Option<Obj>) {
        let by = match (&hovered, self.by_keys) {
            (Some(_), _) => By::Pointer,
            (None, true) => By::Keys,
            (None, false) => By::Choice,
        };
        let shown = hovered.or_else(|| self.kept.as_ref().filter(|k| k.1 == s.f.rev && s.sel.contains(&k.0)).map(|k| k.0.clone()));
        if let Some(o) = shown {
            s.hover_preset(ui, Some(pv), &o, by);
        }
    }
}
/// Where a transition stands in its row: past its half, or at a quarter when its middle is one colour.
fn still(o: &Obj) -> f32 {
    let Obj::Preset(k) = o else { return 0.45 };
    let base = apply::resolve(k).0;
    crate::moving::resting(base.strip_prefix("transition:").unwrap_or("")).min(0.45) as f32
}
/// The sections of a list, in order.
pub fn sections(list: &[Line]) -> Vec<Vec<Obj>> {
    let mut out: Vec<Vec<Obj>> = vec![];
    for l in list {
        match l {
            Line::Head { .. } => out.push(vec![]),
            Line::Item(o) => {
                if let Some(v) = out.last_mut() {
                    v.push(o.clone());
                }
            }
            Line::Note { .. } => {}
        }
    }
    out
}
pub fn icon_of(o: &Obj) -> &'static str {
    match o {
        Obj::Lut(_) => "lut",
        Obj::Still(_) => "gallery",
        Obj::Preset(p) => match apply::resolve(p).0.split_once(':').map_or("", |x| x.0) {
            "transition" => "transition",
            "title" => "title",
            "generator" => "generator",
            "afx" => "waveform",
            "grade" => "gallery",
            _ => "fx",
        },
        _ => "fx",
    }
}
/// Search field in a row of 28; `find.open` over the panel brings the caret here (G-15).
pub fn search_row(ui: &mut Ui, r: &mut Rect, q: &mut String, field: &mut Option<WidgetId>, area: Rect) {
    let t = ui.theme;
    let bar = r.cut_t(dim::HEADER);
    let hair = ui.draw.hair();
    ui.draw.rect(rect(bar.x, bar.b() - hair, bar.w, hair), t.line_soft);
    find_command(ui, area, *field);
    let o = SearchField::new("search").at(bar.inset2(6.0, 3.0)).placeholder(tr("ui.search").text).show(ui, q);
    *field = Some(o.id);
}
pub fn find_command(ui: &mut Ui, area: Rect, field: Option<WidgetId>) {
    if let Some(f) = field {
        if ui.over(area) && ui.command("find.open") {
            ui.set_focus(f, true);
        }
    }
}
/// Row of a preset or look: preview 48 × 27, name, star.
#[allow(clippy::too_many_arguments)]
fn row(ui: &mut Ui, s: &mut Session, pv: &Previews, o: &Obj, r: Rect, it: &ItemOut, starred: bool, moved: Option<pn_gpu::Tex>, off: bool, rename: Option<&mut String>) -> Option<Response> {
    let mut c = r.inset2(8.0, 0.0);
    preview(ui, s, pv, o, c.cut_l(PICTURE.0).mid_strip(PICTURE.1), moved, off);
    c.cut_l(8.0);
    star(ui, &mut c, o, it, starred);
    let t = ui.theme;
    if let Some(n) = rename {
        return name_field(ui, c, n);
    }
    let name = apply::name(s, o);
    ui.draw.text_elided(c, &name, T11, if off { t.text_4 } else { t.promote_if(t.text_1, it.lit) }, Align::Left, Elide::End);
    describe(ui, o, r, it, &name);
    None
}
/// The name of a row while it is typed; Some when the field is left.
pub fn name_field(ui: &mut Ui, r: Rect, n: &mut String) -> Option<Response> {
    let f = TextField::new(Caption::keyed("name", tr("browser.col.name").text)).at(r.mid_strip(22.0)).show(ui, n);
    if !ui.has_focus(f.id) && !f.ended && !f.cancelled {
        ui.set_focus(f.id, true);
    }
    (f.ended || f.cancelled).then_some(f)
}
pub fn describe(ui: &mut Ui, o: &Obj, r: Rect, it: &ItemOut, name: &str) {
    let addr = apply::key_of(o).unwrap_or_default();
    ui.node(it.resp.id, "row", r, Role::Row, name, |n| {
        n.flag(Flags::SELECTED, it.lit);
        n.addr = addr.clone();
    });
}
/// The picture of a row: the one that moves, else as it is at rest.
pub fn preview(ui: &mut Ui, s: &mut Session, pv: &Previews, o: &Obj, r: Rect, moved: Option<pn_gpu::Tex>, off: bool) {
    let t = ui.theme;
    // (of a photo what is seen is only a part of the album's frame)
    let whole = matches!(o, Obj::Preset(p) if !p.starts_with("fx:") && !p.starts_with("own:"));
    let inner = if whole { None } else { crate::photo_desk::inner(s, r.w / r.h.max(1.0)) };
    let h = (r.h * ui.draw.scale / inner.map_or(1.0, |v| (v[3] - v[1]).max(0.2))).ceil() as u32;
    let prio = if ui.over_free(r) { Prio::Pointer } else { Prio::Visible };
    let moved_none = moved.is_none();
    let tex = moved.or_else(|| pv.picture(s, o, h, still(o), prio));
    // an effect that stands: what it was before, at the left
    let fx = |p: &str| p.starts_with("fx:") || p.starts_with("own:") && apply::resolve(p).0.starts_with("fx:");
    let stands = moved_none && matches!(o, Obj::Preset(p) if fx(p)) && crate::moving::course(s, o).is_none();
    let before = if stands { pv.before(s, h, prio) } else { None };
    ui.draw.push_clip_rounded(r, R2);
    match &tex {
        Some(x) => {
            let sid = pn_ui::prelude::Id::new("title-crop");
            let uv = match o {
                Obj::Preset(p) if p.starts_with("title:") => *ui.state::<HashMap<Obj, Option<[f32; 4]>>>(sid).entry(o.clone()).or_insert_with(|| super::previews::closer(o)),
                _ => inner,
            };
            match uv {
                Some(uv) => ui.draw.image(r, x, &ImageOpts { opaque: true, uv, ..Default::default() }),
                None => {
                    super::card::picture(ui, r, Some(x));
                }
            }
        }
        None => {
            ui.draw.rect(r, t.bg_well);
            ui.draw.icon(r, icon_of(o), 14.0, t.text_4);
        }
    }
    if let (Some(b), Some(_)) = (&before, &tex) {
        let left = rect(r.x, r.y, (r.w * 0.5).round(), r.h);
        ui.draw.push_clip(left);
        match inner {
            Some(uv) => ui.draw.image(r, b, &ImageOpts { opaque: true, uv, ..Default::default() }),
            None => _ = super::card::picture(ui, r, Some(b)),
        }
        ui.draw.pop_clip();
        let hair = ui.draw.hair();
        ui.draw.rect(rect(left.r() - hair * 0.5, r.y, hair, r.h), t.text_1);
    }
    if off {
        ui.draw.rect(r, t.bg_panel.alpha(0.7));
    }
    ui.draw.pop_clip();
}
pub fn star(ui: &mut Ui, c: &mut Rect, o: &Obj, it: &ItemOut, on: bool) {
    let t = ui.theme;
    let b = c.cut_r(20.0);
    c.cut_r(4.0);
    let id = it.resp.id.child("star");
    // (of the row that is chosen it is a stop of the keyboard)
    let so = ui.interact(b, id, if it.lit { Sense::PART } else { Sense::CLICK });
    let ink = if so.hovered { t.text_1 } else if on { t.text_2 } else if it.resp.hovered || it.lit { t.text_3 } else { t.text_4 };
    ui.draw.icon(b, if on { "star_filled" } else { "star" }, 12.0, ink);
    let text = tr(if on { "browser.unstar" } else { "browser.star" }).text;
    ui.tooltip(&so, text, None, None);
    ui.node(id, "star", b, Role::Toggle, text, |n| {
        n.flag(Flags::CHECKED, on);
    });
    if so.clicked {
        apply::star(ui, o);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_preset_has_a_category_name_and_is_found() {
        for w in ALL {
            let v = w.entries();
            assert!(v.len() > 8, "{w:?}");
            for e in &v {
                assert_ne!(cat_key(e.cat), "cat.other", "{:?}", e.obj);
                assert!(w.prefixes().iter().any(|p| matches!(&e.obj, Obj::Preset(x) if x.starts_with(p))));
            }
        }
        let v = What::Effects.entries();
        for (q, id) in [("高斯", "fx:gaussian_blur"), ("gsmh", "fx:gaussian_blur"), ("gaussian", "fx:gaussian_blur"), ("keli", "fx:film_grain"), ("压缩", "afx:compressor")] {
            assert!(v.iter().any(|e| e.obj == Obj::Preset(id.into()) && find::matches(q, &e.words)), "{q}");
        }
    }
}
