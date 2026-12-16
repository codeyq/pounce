//! Photos on paper: one on a page, or a contact sheet, as a PDF or to the printer. The panel of the system comes when a person pressed Print, and for nobody else.
use crate::photo_out::{choice, line, meant};
use crate::session::Session;
use pn_base::Id as Num;
use pn_commands::tools::photo_print::{PAPERS, book_pages, placed};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const STRINGS: &[Entry] = &[
    ("print.on", "On a page", "每页"),
    ("print.one", "One photo", "一张照片"),
    ("print.sheet", "Contact sheet", "联系表"),
    ("print.book", "Book", "画册"),
    ("print.columns", "Columns", "列"),
    ("print.rows", "Rows", "行"),
    ("print.names", "Names", "文件名"),
    ("print.paper", "Paper", "纸张"),
    ("print.margin", "Margin", "页边距"),
    ("print.profile", "Printer profile", "打印机配置文件"),
    ("print.none", "None: the printer does it", "无：由打印机处理"),
    ("print.page", "{n} · one page", "{n}，共 1 页"),
    ("print.pages", "{n} · {p} pages", "{n}，共 {p} 页"),
    ("print.pdf", "Save PDF…", "存储 PDF…"),
    ("print.go", "Print…", "打印…"),
    ("print.person", "the person at this Mac prints, not an agent's gestures: photo(op=print) writes a PDF", "打印由本机用户进行，不由智能体的操作进行：photo(op=print) 可写出 PDF"),
    ("print.title", "Title", "标题"),
    ("print.left_out", "Not on the paper, as no font of this Mac has them: {letters}", "本机没有字体含有这些字符，未印到纸上：{letters}"),
];
const KEPT: &str = "photo.print";

#[derive(Clone, Debug, PartialEq)]
struct Settings {
    sheet: bool,
    /// Pages of a book: then not a sheet.
    book: bool,
    columns: u32,
    rows: u32,
    names: bool,
    paper: String,
    margin: f32,
    profile: String,
    all: bool,
}
impl Settings {
    fn of(v: &Value) -> Settings {
        let n = |k: &str, d: u64| v[k].as_u64().unwrap_or(d) as u32;
        let t = |k: &str, d: &str| v[k].as_str().unwrap_or(d).to_string();
        Settings { sheet: v["sheet"] == true && v["book"] != true, book: v["book"] == true, columns: n("columns", 4).clamp(1, 20), rows: n("rows", 5).clamp(1, 30), names: v["names"] != false, paper: t("paper", "a4"), margin: v["margin"].as_f64().unwrap_or(10.0) as f32, profile: t("profile", ""), all: false }
    }
    fn kept(&self) -> String {
        json!({"sheet": self.sheet, "book": self.book, "columns": self.columns, "rows": self.rows, "names": self.names, "paper": self.paper, "margin": self.margin, "profile": self.profile}).to_string()
    }
    /// Photos beside and below each other.
    fn grid(&self) -> (u32, u32) {
        if self.sheet { (self.columns, self.rows) } else { (1, 1) }
    }
    /// `title`: of a book.
    fn call(&self, ids: &[String], path: &Path, title: &str) -> Map<String, Value> {
        let (c, r) = self.grid();
        // (Han characters in the forms of the language of the window)
        let language = pn_ui::i18n::lang().code();
        let mut a = json!({"op": "print", "ids": ids, "path": path, "paper": self.paper, "margin": self.margin, "columns": c, "rows": r, "names": self.sheet && self.names, "language": language, "overwrite": true});
        if self.book {
            a = json!({"op": "print", "ids": ids, "path": path, "paper": self.paper, "margin": self.margin, "book": true, "title": title, "language": language, "overwrite": true})
        }
        if !self.profile.is_empty() {
            a["profile"] = json!(self.profile)
        }
        a.as_object().cloned().unwrap_or_default()
    }
}
#[derive(Default)]
struct State {
    /// Asked for by its command.
    open: bool,
    set: Option<Settings>,
    save: Option<(Ticket<Option<PathBuf>>, Num)>,
    /// What is ready for the printer.
    done: Arc<Mutex<Option<PathBuf>>>,
    /// The title of a book that was typed, and of which album; none: the name of what is shown.
    title: (Num, String),
}
fn id() -> Id {
    Id::new(KEPT)
}
/// `photo.print`.
pub fn ask(ui: &mut Ui) {
    ui.state::<State>(id()).open = true;
    ui.relayout()
}
/// Beside the button of the exports. `at`: what the settings stand at.
pub fn ui(ui: &mut Ui, s: &mut Session, album: Num, owner: Id, at: Rect) {
    let mut st = std::mem::take(ui.state::<State>(id()));
    let pop = id().child("pop");
    if std::mem::take(&mut st.open) {
        ui.open_popup(pop, owner)
    }
    if ui.popup_open(pop) {
        let mut x = st.set.take().unwrap_or_else(|| Settings::of(&ui.persist.get(KEPT).and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default()));
        let before = x.clone();
        ui.popup(pop, &PopupOpts::new(at, 320.0).side(Side::Above).align(1.0).pad(12.0), |ui| body(ui, s, album, &mut x, &mut st));
        if x != before {
            ui.persist.set(KEPT, &x.kept());
            ui.relayout()
        }
        st.set = Some(x)
    }
    // where the PDF goes was said
    if let Some((t, q)) = st.save.take() {
        match t.poll() {
            Some(v) => if let (Some(p), Some(x)) = (v, st.set.clone()) {
                let title = title(ui, s, q, &st);
                write(ui, s, q, &x, &p, &title, None)
            },
            None => {
                st.save = Some((t, q));
                ui.repaint_after(0.1)
            }
        }
    }
    let ready = st.done.lock().ok().and_then(|mut d| d.take());
    if let Some(p) = ready {
        ui.plat.print(&p)
    }
    *ui.state::<State>(id()) = st
}
/// The title of a book: what was typed for this album, else the name of what is shown.
fn title(ui: &mut Ui, s: &Session, album: Num, st: &State) -> String {
    match &st.title {
        (a, t) if *a == album && !t.trim().is_empty() => t.trim().to_string(),
        _ => s.f.p.seq(album).map(|q| crate::photo_grid::shown_name(s, q, crate::photo_grid::view(ui))).unwrap_or_default(),
    }
}
/// Of those chosen, those that are printed: a rejected photo is not.
fn printed(s: &Session, ids: Vec<String>) -> Vec<String> {
    let on = |id: &String| s.f.p.sequences.albums().find_map(|q| q.clip(pn_commands::parse_id(id)?)).is_some_and(|c| c.enabled);
    ids.into_iter().filter(on).collect()
}
fn body(ui: &mut Ui, s: &mut Session, album: Num, x: &mut Settings, st: &mut State) {
    let [chosen, every] = meant(ui, s, album);
    let chosen = printed(s, chosen);
    let n = crate::photo_out::which(ui, &mut x.all, chosen.len(), every.len());
    ui.space(6.0);
    let r = line(ui, tr("print.on").text);
    let mut i = if x.book { 2 } else { x.sheet as usize };
    Segmented::new(crate::desk::cap("print.on"), &[Choice::new("one", tr("print.one").text), Choice::new("sheet", tr("print.sheet").text), Choice::new("book", tr("print.book").text)]).at(r).show(ui, &mut i);
    // (a book is square, as long as nobody chose otherwise for it)
    if i == 2 && !x.book && x.paper == "a4" {
        x.paper = "21x21".into()
    }
    (x.sheet, x.book) = (i == 1, i == 2);
    if x.sheet {
        x.columns = number(ui, "columns", "print.columns", x.columns as f32, 4.0, (1.0, 20.0)) as u32;
        x.rows = number(ui, "rows", "print.rows", x.rows as f32, 5.0, (1.0, 30.0)) as u32;
        let r = line(ui, "");
        Checkbox::new(crate::desk::cap("print.names")).at(r).show(ui, &mut x.names);
    }
    let names: Vec<(String, String)> = PAPERS.iter().map(|p| (p.0.to_string(), paper(p.0))).collect();
    let all: Vec<(&str, &str)> = names.iter().map(|p| (p.0.as_str(), p.1.as_str())).collect();
    if let Some(p) = choice(ui, "paper", "print.paper", &all, &x.paper) {
        x.paper = p
    }
    x.margin = number(ui, "margin", "print.margin", x.margin, 10.0, (0.0, 50.0));
    // (a book has the name of what is shown on its cover, unless another is typed)
    if x.book {
        if st.title.0 != album {
            st.title = (album, String::new())
        }
        let shown = s.f.p.seq(album).map(|q| crate::photo_grid::shown_name(s, q, crate::photo_grid::view(ui))).unwrap_or_default();
        let r = line(ui, tr("print.title").text);
        TextField::new(Caption::keyed("title", tr("print.title").text)).placeholder(&shown).at(r).show(ui, &mut st.title.1);
    }
    let printers = crate::photo_proof::printers();
    let files: Vec<String> = printers.iter().map(|p| p.1.to_string_lossy().into_owned()).collect();
    let none = tr("print.none").text;
    let mut all = vec![("", none)];
    all.extend(files.iter().zip(printers).map(|(f, p)| (f.as_str(), p.0.as_str())));
    if let Some(p) = choice(ui, "profile", "print.profile", &all, &x.profile) {
        x.profile = p
    }
    ui.space(6.0);
    let (c, r) = x.grid();
    let shown = if x.all { &every } else { &chosen };
    let pages = if x.book { book(s, shown) } else { n.div_ceil((c * r).max(1) as usize) };
    let cover = title(ui, s, album, st);
    picture(ui, s, x, shown, &cover);
    let t = ui.alloc_fill(20.0);
    let said = trf(if pages == 1 { "print.page" } else { "print.pages" }, &[("n", &crate::photo_grid::photos_of(n)), ("p", &pages.to_string())]);
    ui.draw.text_in(t, &said, T10, ui.theme.text_3, Align::Center);
    ui.node(Id::NONE, "pages", t, Role::Text, &said, |_| {});
    let mut r = ui.alloc_fill(28.0);
    let left = r.cut_l((r.w - 8.0) * 0.5);
    r.cut_l(8.0);
    let none = (n == 0).then(|| tr("grid.none_left").text);
    if Button::new(Caption::keyed("pdf", tr("print.pdf").text)).unavailable(none).at(left).show(ui).clicked {
        let name = format!("{}.pdf", s.f.p.seq(album).map_or("", |q| q.name.as_str()).replace(['/', ':'], "-"));
        let t = ui.plat.save_panel(SavePanel { title: tr("print.pdf").text.trim_end_matches('…').into(), name, extensions: vec!["pdf".into()], ..Default::default() });
        st.save = Some((t, album));
        ui.close_popups();
        ui.repaint_after(0.1)
    }
    if Button::new(Caption::keyed("print", tr("print.go").text)).primary().unavailable(none).at(r).show(ui).clicked {
        if s.driven {
            return ui.held_back(tr("print.person").text);
        }
        let dir = pn_commands::files::passing();
        let to = dir.join(format!("print-{}.pdf", s.app.engine.doc.revision()));
        if let Err(e) = std::fs::create_dir_all(&dir) {
            return s.toast(ui, Toast::new(ToastKind::Error, e.to_string()));
        }
        ui.close_popups();
        write(ui, s, album, x, &to, &cover, Some(st.done.clone()))
    }
}
fn number(ui: &mut Ui, key: &str, name: &'static str, now: f32, usual: f32, (a, b): (f32, f32)) -> f32 {
    let r = line(ui, tr(name).text);
    let n = crate::number_field::Number::new(key, tr(name).text, (a as f64, b as f64)).usual(usual as f64).unit(if key == "margin" { "mm" } else { "" }).slider();
    n.show(ui, r, Some(now as f64)).and_then(|x| x.v).map_or(now, |v| v as f32)
}
fn paper(p: &str) -> String {
    match p.split_once('x') {
        Some((a, b)) => format!("{a} × {b} cm"),
        None if p == "letter" => "Letter".into(),
        None => p.to_uppercase(),
    }
}
/// The first page as it will be: where its photos are and how much stays white.
/// How many pages a book of these photos has.
fn book(s: &Session, ids: &[String]) -> usize {
    let of = |id: &String| {
        let c = s.f.p.sequences.albums().find_map(|q| Some((q, q.clip(pn_commands::parse_id(id)?)?)))?;
        let m = s.f.p.media.get(&c.1.media)?;
        let p = pn_commands::tools::photo_part(c.0, c.1, m);
        Some((p[2] * c.0.width as f32 / (p[3] * c.0.height as f32).max(1.0), m.rating >= 4))
    };
    let (shapes, alone): (Vec<f32>, Vec<bool>) = ids.iter().filter_map(of).unzip();
    book_pages(&shapes, &alone)
}
fn picture(ui: &mut Ui, s: &Session, x: &Settings, ids: &[String], title: &str) {
    let area = ui.alloc_fill(132.0).inset2(0.0, 6.0);
    let of = |id: &String| {
        let c = s.f.p.sequences.albums().find_map(|q| Some((q, q.clip(pn_commands::parse_id(id)?)?)))?;
        let m = s.f.p.media.get(&c.1.media)?;
        Some((c.0, c.1, m, pn_commands::tools::photo_part(c.0, c.1, m)))
    };
    let (c, r) = x.grid();
    let all: Vec<_> = ids.iter().take(400).filter_map(of).collect();
    let aspects: Vec<f32> = all.iter().map(|(q, _, _, p)| p[2] * q.width as f32 / (p[3] * q.height as f32).max(1.0)).collect();
    let Some((page, photos)) = placed(&x.paper, x.margin as f64, (c as usize, r as usize), x.sheet && x.names, &aspects, x.book.then_some(title)) else { return };
    let k = area.h / page[1].max(page[0] * area.h as f64 / area.w as f64) as f32;
    let p = ui.draw.snap_rect(area.centered(page[0] as f32 * k, page[1] as f32 * k));
    ui.draw.rect(p, pn_ui::theme::PAPER);
    for (at, (q, c, m, part)) in photos.into_iter().zip(&all) {
        let [a, b, w, h] = at.map(|v| v as f32 * k);
        let at = rect(p.x + a, p.b() - b - h, w, h);
        match crate::shots::Shots::small(ui, s, q, c, m, h) {
            Some((t, whole)) => {
                let [x, y, w, h] = if whole { [0.0, 0.0, 1.0, 1.0] } else { *part };
                ui.draw.image(at, &t, &ImageOpts { uv: [x, y, x + w, y + h], opaque: true, ..Default::default() })
            }
            // (until it is there)
            None => {
                ui.draw.rect(at, veil(0.35));
                ui.repaint_after(0.1)
            }
        }
    }
    ui.node(Id::NONE, "page", p, Role::Image, tr("print.paper").text, |_| {});
}
/// The PDF is made in the background; `then`: it goes to the printer. Letters that are not on the paper are said where the work is.
fn write(ui: &mut Ui, s: &mut Session, album: Num, x: &Settings, to: &Path, title: &str, then: Option<Arc<Mutex<Option<PathBuf>>>>) {
    let [chosen, every] = meant(ui, s, album);
    let chosen = printed(s, chosen);
    let ids = if x.all || chosen.is_empty() { every } else { chosen };
    let (a, to) = (x.call(&ids, to, title), to.to_path_buf());
    let name = ui.cmds.label("photo.print").trim_end_matches('…').to_string();
    let left_words = tr("print.left_out").text.to_string();
    let (app, here) = (s.app.clone(), s.app.here());
    s.tasks.spawn_told(&name, "export", ui.waker(), move |t| {
        let told = |f: f64, what: &str| t.progress(f as f32, what);
        let ctx = pn_commands::Ctx { progress: &told, cancelled: &|| t.cancelled(), actor: "person" };
        let out = app.for_project(&here, || app.call(&ctx, "photo", Value::Object(a)))?;
        let left = out.json["left_out"].as_str().unwrap_or("").to_string();
        let file = pn_base::file_name(&to.to_string_lossy()).to_string();
        match then {
            Some(d) => if let Ok(mut d) = d.lock() { *d = Some(to) },
            None => t.progress(1.0, &file),
        }
        if !left.is_empty() {
            t.progress(1.0, &format!("{file} · {}", left_words.replace("{letters}", &left)))
        }
        Ok(())
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_kept_comes_back() {
        let x = Settings { sheet: true, book: false, columns: 3, rows: 4, names: false, paper: "a3".into(), margin: 12.0, profile: "/p.icc".into(), all: false };
        assert_eq!(Settings::of(&serde_json::from_str(&x.kept()).unwrap()), x);
        let a = x.call(&["clip:1".into()], Path::new("/x.pdf"), "");
        assert_eq!((&a["columns"], &a["paper"], &a["names"], &a["profile"]), (&json!(3), &json!("a3"), &json!(false), &json!("/p.icc")));
        let one = Settings::of(&json!({}));
        let a = one.call(&[], Path::new("/x.pdf"), "");
        assert_eq!((&a["columns"], &a["rows"], a.get("profile")), (&json!(1), &json!(1), None));
        assert!(PAPERS.iter().all(|p| !paper(p.0).is_empty()));
        // the language of the window goes along: Han characters on the paper take its forms
        pn_ui::i18n::set_thread_lang(Some(pn_ui::i18n::Lang::Ja));
        let book = Settings { book: true, ..one.clone() };
        let said = (one.call(&[], Path::new("/x.pdf"), "")["language"].clone(), book.call(&[], Path::new("/x.pdf"), "T")["language"].clone());
        pn_ui::i18n::set_thread_lang(None);
        assert_eq!(said, (json!("ja"), json!("ja")));
    }
}
