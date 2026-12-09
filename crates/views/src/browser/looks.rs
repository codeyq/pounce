//! Looks (C-53): LUTs for the camera of the target, camera makers' LUTs by maker with input and output space, built-in looks, LUT folders; stills
//! and saved grades in the gallery.
use super::library::{self, ROW};
use super::lines::{Closed, Line, lines};
use super::previews::Previews;
use super::{apply, colour, find};
use crate::favourites;
use crate::gallery::Gallery;
use crate::objects::*;
use crate::session::Session;
use pn_base::file_name;
use pn_color::{Category, looks::LOOKS};
use pn_engine::looks::{self, CameraKey, Library, short_space};
use pn_ui::prelude::*;
use std::sync::Arc;

type WidgetId = pn_ui::prelude::Id;
/// Key of the line of a missing LUT: this and its path.
const GONE: &str = "gone:";
pub const STRINGS: &[pn_ui::i18n::Entry] = &[
    ("looks.view", "View", "视图"),
    ("looks.luts", "Looks and LUTs", "风格与 LUT"),
    ("looks.gallery", "Gallery", "画廊"),
    ("looks.for", "For {camera}", "适合 {camera}"),
    ("looks.cameras", "{vendor} cameras", "{vendor} 摄影机"),
    ("looks.builtin", "Built-in · {group}", "内置 · {group}"),
    ("looks.cinema", "Cinema", "电影"),
    ("looks.travel", "Travel", "旅行"),
    ("looks.soft", "Soft", "柔和"),
    ("looks.mono", "Black and white", "黑白"),
    ("looks.film", "Film", "胶片"),
    ("looks.empty", "No LUTs in {folder}", "{folder} 中没有 LUT"),
    ("looks.missing_file", "The file is missing", "文件缺失"),
];
#[derive(Default)]
pub struct Looks {
    gallery: Gallery,
    tab: usize,
    loaded: bool,
    search: String,
    closed: Closed,
    list: library::Library,
    field: Option<WidgetId>,
    built: Option<Built>,
    recent: apply::Recent,
}
/// The list as it was built, for what it was built from.
struct Built {
    lib: Option<Arc<Library>>,
    key: Option<CameraKey>,
    /// For photos: they are developed already, so what makes a picture of footage is none of their looks.
    photo: bool,
    search: String,
    zh: pn_ui::i18n::Lang,
    closed: u64,
    starred: Vec<String>,
    recent: Vec<String>,
    shelf: Arc<pn_engine::library::Shelf>,
    gone: Arc<Vec<pn_commands::tools::luts::Named>>,
    list: Vec<Line>,
}
/// Names of built-in look groups.
fn group_name(g: &str) -> String {
    match g {
        "cinema" => tr("looks.cinema").text.into(),
        "travel" => tr("looks.travel").text.into(),
        "soft" => tr("looks.soft").text.into(),
        "mono" => tr("looks.mono").text.into(),
        "film" => tr("looks.film").text.into(),
        "utility" => tr("cat.utility").text.into(),
        g => crate::params::group_name(g).into(),
    }
}
/// Vendors whose cameras come first.
const FIRST: [&str; 4] = ["Nikon", "Sony", "DJI", "Apple"];
impl Looks {
    /// The stills, for "Show" after a still was grabbed.
    pub fn show_stills(&mut self, ui: &mut Ui) {
        (self.loaded, self.tab) = (true, 1);
        ui.persist.set_f32("browser/looks/tab", 1.0);
        self.gallery.open(crate::gallery::Tab::Stills);
    }
    /// The list of LUTs and looks.
    pub fn show_luts(&mut self) {
        (self.loaded, self.tab) = (true, 0);
    }
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, pv: &mut Previews, area: Rect) {
        if !self.loaded {
            self.loaded = true;
            self.tab = ui.persist.f32("browser/looks/tab").unwrap_or(0.0) as usize;
        }
        let t = ui.theme;
        let mut r = area;
        let bar = r.cut_t(dim::HEADER);
        let hair = ui.draw.hair();
        ui.draw.rect(rect(bar.x, bar.b() - hair, bar.w, hair), t.line_soft);
        let mut b = bar.inset2(6.0, 3.0);
        // (for photos they are looks)
        let luts = if s.page == crate::session::Page::Photo { "browser.looks" } else { "looks.luts" };
        let names = [Choice::new("luts", tr(luts).text), Choice::new("gallery", tr("looks.gallery").text)];
        let w = Segmented::width(ui, &names).min(b.w);
        let mut tab = self.tab.min(1);
        Segmented::new(Caption::keyed("view", tr("index.show").text), &names).at(b.cut_l(w)).show(ui, &mut tab);
        if tab != self.tab {
            self.tab = tab;
            ui.persist.set_f32("browser/looks/tab", tab as f32);
        }
        if tab == 1 {
            return self.gallery.ui(ui, s, r);
        }
        b.cut_l(6.0);
        if b.w > 90.0 {
            library::find_command(ui, area, self.field);
            let o = SearchField::new("search").at(b).placeholder(tr("ui.search").text).show(ui, &mut self.search);
            self.field = Some(o.id);
        } else {
            library::search_row(ui, &mut r, &mut self.search, &mut self.field, area);
        }
        pv.update(ui, s);
        self.closed.load(ui, "browser/closed");
        let lib = s.app.engine.looks.library(&s.f.p);
        let photo = s.page == crate::session::Page::Photo;
        self.build(ui, lib.clone(), target_key(s).filter(|_| !photo), photo, crate::lut_files::list(s));
        let Some(built) = self.built.take() else { return };
        if built.list.is_empty() {
            super::no_match(ui, r, &mut self.search);
            self.built = Some(built);
            return;
        }
        s.media.sections = Arc::new(library::sections(&built.list));
        let mut sel = std::mem::replace(&mut s.sel, Selection::with_kind(Obj::kind_key));
        let mut rename = self.list.renaming();
        let mut typed = None;
        let mut drag = None;
        let off = apply::all_off(ui);
        let skip = |o: &Obj| apply::key_of(o).is_some_and(|k| off.contains(&k));
        let out = lines(ui, "looks", r, &built.list, ROW, &mut sel, &skip, |ui, o, c, it| {
            let on = apply::key_of(o).is_some_and(|k| built.starred.contains(&k));
            let name = rename.as_mut().filter(|x| x.0 == *o && it.lit).map(|x| &mut x.1);
            if let Some(f) = row(ui, s, pv, lib.as_deref(), o, c, it, on, skip(o), name) {
                typed = Some(f);
            }
            if it.resp.drag_started && it.resp.button == MouseButton::Left {
                drag = Some((it.resp, o.clone()));
            }
        });
        s.sel = sel;
        self.built = Some(built);
        self.list.renamed(ui, s, rename, typed);
        if let Some((resp, o)) = drag {
            let name = apply::name(s, &o);
            let v = if s.sel.contains(&o) { s.sel.to_vec() } else { vec![o] };
            let n = v.len();
            ui.drag_source(&resp, || ObjDrag(v), move |ui, p| ui.drag_ghost(p, "lut", &name, n));
        }
        if let Some(k) = out.toggled {
            self.closed.toggle(ui, "browser/closed", &k);
            self.built = None;
        }
        if let Some((k, a)) = out.action {
            if let Some(l) = k.strip_prefix(GONE) {
                crate::lut_files::ask(s, ui, Some(l.to_string()));
            } else if let Some(h) = lib.as_deref().and_then(|l| looks::hint(l, &k)) {
                match a.as_str() {
                    "page" => h.page.into_iter().for_each(|p| colour::open_page(ui, p)),
                    "import" => ui.run("lut.import"),
                    _ => colour::show_folder(ui, &h.folder),
                }
            }
        }
        let hovered = out.hovered.clone();
        self.list.events(ui, s, out.events);
        self.list.viewer(ui, s, pv, hovered);
    }
    fn build(&mut self, ui: &Ui, lib: Option<Arc<Library>>, key: Option<CameraKey>, photo: bool, gone: Arc<Vec<pn_commands::tools::luts::Named>>) {
        let zh = pn_ui::i18n::lang();
        let shelf = pn_engine::library::shelf();
        let (starred, recent) = (apply::starred(ui), self.recent.get(ui));
        if let Some(b) = &self.built {
            let same = match (&b.lib, &lib) {
                (Some(x), Some(y)) => Arc::ptr_eq(x, y),
                (None, None) => true,
                _ => false,
            };
            if same && b.key == key && b.photo == photo && b.search == self.search && b.zh == zh && b.starred == starred && b.recent == recent && Arc::ptr_eq(&b.shelf, &shelf) && b.gone == gone && b.closed == 0 {
                return;
            }
        }
        let q = self.search.trim().to_string();
        let mut list: Vec<Line> = vec![];
        let empty = Library::default();
        let l = lib.as_deref().unwrap_or(&empty);
        let closed = &self.closed;
        let key_of = |l: &Line| if let Line::Item(o) = l { apply::key_of(o) } else { None };
        let section = |list: &mut Vec<Line>, k: String, name: &str, mut v: Vec<Line>| {
            // what was removed is not listed; what was placed stands at its place
            v.retain(|l| key_of(l).is_none_or(|k| !shelf.hidden(&k)));
            v.sort_by_key(|l| key_of(l).map_or(u32::MAX, |k| shelf.place(&k)));
            let n = v.iter().filter(|x| matches!(x, Line::Item(_))).count();
            if v.is_empty() || (!q.is_empty() && n == 0) {
                return;
            }
            let open = closed.open(&k) || !q.is_empty();
            list.push(Line::head(k, name, n, open));
            if open {
                list.extend(v);
            }
        };
        let hit = |words: &[&str]| q.is_empty() || find::matches(&q, &find::words_of(words));
        let fits = |id: &str| {
            let n = colour::lut_name(id);
            hit(&[&n, id])
        };
        let footage = |id: &str| photo && id.starts_with("builtin:") && id.ends_with("_to_rec709");
        let known = |id: &str| id.starts_with("builtin:") && !footage(id) || l.files.iter().any(|f| *f.path == *id);
        let of = |v: &[String]| -> Vec<Line> {
            v.iter().filter_map(|k| k.strip_prefix("lut:")).filter(|p| known(p) && fits(p)).map(|p| Line::Item(Obj::Lut(p.into()))).collect()
        };
        // what the project needs and cannot find stands first
        let lost = gone.iter().filter(|n| hit(&[file_name(&n.lut), &n.lut])).map(|n| Line::Note {
            key: format!("{GONE}{}", n.lut),
            icon: "warning",
            text: trf("luts.one", &[("file", file_name(&n.lut)), ("n", &n.uses.to_string())]),
            tip: n.lut.clone(),
            actions: vec![("relink".into(), tr("luts.choose").text.into())],
        });
        let lost: Vec<Line> = lost.collect();
        if !lost.is_empty() {
            let open = closed.open("looks/gone") || !q.is_empty();
            list.push(Line::head("looks/gone", tr("luts.missing").text, lost.len(), open));
            if open {
                list.extend(lost);
            }
        }
        section(&mut list, "looks/favourites".into(), tr("library.favourites").text, of(&starred));
        if q.is_empty() {
            let mut v = of(&recent);
            v.truncate(5);
            section(&mut list, "looks/recent".into(), tr("library.recent").text, v);
        }
        // what suits the target
        let note = |space: &str| {
            looks::hint(l, space).map(|h| Line::Note {
                key: space.into(),
                icon: "info",
                text: trf("colour.missing", &[("vendor", h.vendor)]),
                tip: format!("{} {}", trf("colour.put", &[("file", h.example)]), h.folder),
                actions: [("folder".into(), tr("colour.folder").text.into()), ("import".into(), ui.cmds.label("lut.import"))]
                    .into_iter()
                    .chain(h.page.map(|_| ("page".into(), tr("colour.page").text.into())))
                    .collect(),
            })
        };
        if let Some(k) = key.as_ref().filter(|k| pn_color::space(&k.space).scene_referred()) {
            let name = if k.model.is_empty() { short_space(&k.space) } else { format!("{} · {}", k.model, short_space(&k.space)) };
            let mut v: Vec<Line> = looks::suggest(l, &k.space, &k.model).iter().filter(|x| fits(&x.lut)).map(|x| Line::Item(Obj::Lut(x.lut.as_str().into()))).collect();
            if q.is_empty() && lib.is_some() {
                v.extend(note(&k.space));
            }
            section(&mut list, "looks/for".into(), &trf("looks.for", &[("camera", &name)]), v);
        }
        // built-in looks by group
        let mut groups: Vec<&str> = vec![];
        for x in LOOKS {
            if !groups.contains(&x.group) {
                groups.push(x.group);
            }
        }
        for g in groups {
            let n = group_name(g);
            let v = LOOKS.iter().filter(|x| x.group == g && hit(&[x.zh, x.en, pn_ui::i18n::pick(x.en, x.zh), x.id, &n])).map(|x| Line::Item(Obj::Lut(format!("builtin:{}", x.id).into()))).collect();
            section(&mut list, format!("looks/group/{g}"), &trf("looks.builtin", &[("group", &n)]), v);
        }
        // folders of looks that are not for one camera
        for (i, root) in l.roots.iter().enumerate() {
            let mut folders: Vec<&str> = vec![];
            for f in l.files.iter().filter(|f| f.root == i && !f.camera()) {
                if !folders.contains(&&*f.folder) {
                    folders.push(&f.folder);
                }
            }
            for d in folders {
                let name = if d.is_empty() { root.name.clone() } else { format!("{} / {}", root.name, d.replace('/', " / ")) };
                let v = l
                    .files
                    .iter()
                    .filter(|f| f.root == i && *f.folder == *d && !f.camera() && hit(&[&f.name, &f.title, d]))
                    .map(|f| Line::Item(Obj::Lut(f.path.as_ref().into())))
                    .collect();
                section(&mut list, format!("looks/dir/{}/{d}", root.path), &name, v);
            }
        }
        // camera makers
        let mut vendors: Vec<&str> = FIRST.to_vec();
        for d in pn_color::SPACES.iter().filter(|d| d.cat == Category::Camera && d.space.scene_referred()) {
            if !vendors.contains(&d.vendor) {
                vendors.push(d.vendor);
            }
        }
        for vendor in vendors {
            let mut v = vec![];
            for d in pn_color::SPACES.iter().filter(|d| d.cat == Category::Camera && d.space.scene_referred() && d.vendor == vendor) {
                v.extend(l.files.iter().filter(|f| f.input == d.id && hit(&[&f.name, &f.title, d.name, vendor])).map(|f| Line::Item(Obj::Lut(f.path.as_ref().into()))));
                if !photo && hit(&[d.name, d.id, vendor]) {
                    v.push(Line::Item(Obj::Lut(format!("builtin:{}_to_rec709", d.id).into())));
                }
                if !photo && q.is_empty() && lib.is_some() {
                    v.extend(note(d.id));
                }
            }
            let name = if vendor.is_empty() { tr("cat.other").text.to_string() } else { trf("looks.cameras", &[("vendor", vendor)]) };
            section(&mut list, format!("looks/vendor/{vendor}"), &name, v);
        }
        self.built = Some(Built { lib, key, photo, search: self.search.clone(), zh, closed: 0, starred, recent, shelf: shelf.clone(), gone, list });
    }
}
/// Camera of the target: the clip, else the media item on the source side.
fn target_key(s: &Session) -> Option<CameraKey> {
    if let Some(m) = s.target_clip().and_then(|c| s.f.p.media.get(&c.media).cloned()) {
        return CameraKey::of(&m);
    }
    s.source_item().and_then(|m| CameraKey::of(&m))
}
#[allow(clippy::too_many_arguments)]
fn row(ui: &mut Ui, s: &mut Session, pv: &Previews, lib: Option<&Library>, o: &Obj, r: Rect, it: &ItemOut, starred: bool, off: bool, rename: Option<&mut String>) -> Option<Response> {
    let Obj::Lut(p) = o else { return None };
    let t = ui.theme;
    let mut c = r.inset2(8.0, 0.0);
    library::preview(ui, s, pv, o, c.cut_l(library::PICTURE.0).mid_strip(library::PICTURE.1), None, off);
    c.cut_l(8.0);
    library::star(ui, &mut c, o, it, starred);
    if let Some(n) = rename {
        return library::name_field(ui, c, n);
    }
    let file = lib.and_then(|l| l.files.iter().find(|f| *f.path == **p));
    let camera = p.strip_prefix("builtin:").and_then(|b| pn_color::looks::input(b)).filter(|i| *i != "rec709");
    let input = file.map(|f| f.input).filter(|i| !i.is_empty()).or(camera);
    let mut facts = vec![];
    if let Some(w) = file.map(|f| colour::origin_word(f.origin)).filter(|w| !w.is_empty()) {
        facts.push(w.to_string());
    }
    // (beside photos a look is its name; the rest is in the tip)
    if s.page != crate::session::Page::Photo {
        match file {
            Some(f) => facts.push(f.size_text()),
            None => facts.push("65³".into()),
        }
        facts.push(match input {
            Some(i) => format!("{} → Rec.709", short_space(i)),
            None => "Rec.709".into(),
        });
    }
    let mix = pn_engine::library::shelf().mix(p);
    if mix < 1.0 {
        facts.push(format!("{:.0} %", mix * 100.0));
    }
    let name = colour::lut_name(p);
    if let Some(n) = favourites::number(ui, s, o) {
        let b = c.cut_r(24.0);
        ui.draw.text_in(b, &format!("⇧{n}"), N10, t.promote_if(t.text_3, it.lit), Align::Right);
        c.cut_r(4.0);
    }
    let mut c = c.mid_strip(if facts.is_empty() { 17.0 } else { 31.0 });
    let top = c.cut_t(17.0);
    ui.draw.text_elided(top, &name, T11, if off { t.text_4 } else { t.promote_if(t.text_1, it.lit) }, Align::Left, Elide::Middle);
    ui.draw.text_elided(c, &facts.join(" · "), N10, t.promote_if(t.text_3, it.lit), Align::Left, Elide::End);
    library::describe(ui, o, r, it, &name);
    let why = format!("{}\n{}", colour::origin_text(file), colour::input_text(p, file));
    ui.tooltip(&it.resp, &name, None, Some(&why));
    None
}
