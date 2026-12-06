//! Photos on paper: one on a page, or a contact sheet, as a PDF or to the printer. The panel of the system comes when a person pressed Print, and for nobody else.
use crate::photo_out::{choice, line, meant};
use crate::session::Session;
use pn_base::Id as Num;
use pn_commands::tools::photo_print::{PAPERS, placed};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const STRINGS: &[Entry] = &[
    ("print.on", "On a page", "每页"),
    ("print.one", "One photo", "一张照片"),
    ("print.sheet", "Contact sheet", "联系表"),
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
];
const KEPT: &str = "photo.print";

#[derive(Clone, Debug, PartialEq)]
struct Settings {
    sheet: bool,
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
        Settings { sheet: v["sheet"] == true, columns: n("columns", 4).clamp(1, 20), rows: n("rows", 5).clamp(1, 30), names: v["names"] != false, paper: t("paper", "a4"), margin: v["margin"].as_f64().unwrap_or(10.0) as f32, profile: t("profile", ""), all: false }
    }
    fn kept(&self) -> String {
        json!({"sheet": self.sheet, "columns": self.columns, "rows": self.rows, "names": self.names, "paper": self.paper, "margin": self.margin, "profile": self.profile}).to_string()
    }
    /// Photos beside and below each other.
    fn grid(&self) -> (u32, u32) {
        if self.sheet { (self.columns, self.rows) } else { (1, 1) }
    }
    fn call(&self, ids: &[String], path: &Path) -> Map<String, Value> {
        let (c, r) = self.grid();
        let mut a = json!({"op": "print", "ids": ids, "path": path, "paper": self.paper, "margin": self.margin, "columns": c, "rows": r, "names": self.sheet && self.names, "overwrite": true});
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
            Some(v) => if let (Some(p), Some(x)) = (v, st.set.clone()) { write(ui, s, q, &x, &p, None) },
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
fn body(ui: &mut Ui, s: &mut Session, album: Num, x: &mut Settings, st: &mut State) {
    let [chosen, every] = meant(ui, s, album);
    let n = crate::photo_out::which(ui, &mut x.all, chosen.len(), every.len());
    ui.space(6.0);
    let r = line(ui, tr("print.on").text);
    let mut i = x.sheet as usize;
    Segmented::new(crate::desk::cap("print.on"), &[Choice::new("one", tr("print.one").text), Choice::new("sheet", tr("print.sheet").text)]).at(r).show(ui, &mut i);
    x.sheet = i == 1;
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
    let pages = n.div_ceil((c * r).max(1) as usize);
    picture(ui, s, x, if x.all { &every } else { &chosen });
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
        write(ui, s, album, x, &to, Some(st.done.clone()))
    }
}
fn number(ui: &mut Ui, key: &str, name: &'static str, now: f32, usual: f32, (a, b): (f32, f32)) -> f32 {
    let r = line(ui, tr(name).text);
    let d = ParamDesc::float(key, "").range(a, b).hard(a, b).def(usual).decimals(0).unit(if key == "margin" { "mm" } else { "" });
    ui.param_at(r, &d, &ParamVal::scalar(now), ParamLook::Inline).into_iter().fold(now, |v, a| match a {
        ParamAct::Set { v, .. } => v[0].round(),
        ParamAct::Exact(v) => v as f32,
        ParamAct::Reset => usual,
        _ => v,
    }).clamp(a, b)
}
fn paper(p: &str) -> String {
    match p.split_once('x') {
        Some((a, b)) => format!("{a} × {b} cm"),
        None if p == "letter" => "Letter".into(),
        None => p.to_uppercase(),
    }
}
/// The first page as it will be: where its photos are and how much stays white.
fn picture(ui: &mut Ui, s: &Session, x: &Settings, ids: &[String]) {
    let area = ui.alloc_fill(132.0).inset2(0.0, 6.0);
    let of = |id: &String| {
        let c = s.f.p.sequences.values().filter(|q| q.album).find_map(|q| Some((q, q.clip(pn_commands::parse_id(id)?)?)))?;
        let m = s.f.p.media.get(&c.1.media)?;
        Some((c.0, c.1, m, pn_commands::tools::photo_part(c.0, c.1, m)))
    };
    let (c, r) = x.grid();
    let all: Vec<_> = ids.iter().take(400).filter_map(of).collect();
    let aspects: Vec<f32> = all.iter().map(|(q, _, _, p)| p[2] * q.width as f32 / (p[3] * q.height as f32).max(1.0)).collect();
    let Some((page, photos)) = placed(&x.paper, x.margin as f64, (c as usize, r as usize), x.sheet && x.names, &aspects) else { return };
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
/// The PDF is made in the background; `then`: it goes to the printer.
fn write(ui: &mut Ui, s: &mut Session, album: Num, x: &Settings, to: &Path, then: Option<Arc<Mutex<Option<PathBuf>>>>) {
    let [chosen, every] = meant(ui, s, album);
    let ids = if x.all || chosen.is_empty() { every } else { chosen };
    let (a, to) = (x.call(&ids, to), to.to_path_buf());
    let name = ui.cmds.label("photo.print").trim_end_matches('…').to_string();
    let (app, here) = (s.app.clone(), s.app.here());
    s.tasks.spawn_told(&name, "export", ui.waker(), move |t| {
        let told = |f: f64, what: &str| t.progress(f as f32, what);
        let ctx = pn_commands::Ctx { progress: &told, cancelled: &|| t.cancelled(), actor: "person" };
        app.for_project(&here, || app.call(&ctx, "photo", Value::Object(a)))?;
        match then {
            Some(d) => if let Ok(mut d) = d.lock() { *d = Some(to) },
            None => t.progress(1.0, pn_base::file_name(&to.to_string_lossy())),
        }
        Ok(())
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_kept_comes_back() {
        let x = Settings { sheet: true, columns: 3, rows: 4, names: false, paper: "a3".into(), margin: 12.0, profile: "/p.icc".into(), all: false };
        assert_eq!(Settings::of(&serde_json::from_str(&x.kept()).unwrap()), x);
        let a = x.call(&["clip:1".into()], Path::new("/x.pdf"));
        assert_eq!((&a["columns"], &a["paper"], &a["names"], &a["profile"]), (&json!(3), &json!("a3"), &json!(false), &json!("/p.icc")));
        let one = Settings::of(&json!({}));
        let a = one.call(&[], Path::new("/x.pdf"));
        assert_eq!((&a["columns"], &a["rows"], a.get("profile")), (&json!(1), &json!(1), None));
        assert!(PAPERS.iter().all(|p| !paper(p.0).is_empty()));
    }
}
