//! Several photos in one picture (`photo op=collage`): how they lie is seen before it is saved.
use crate::photo_out::{choice, line, meant};
use crate::session::Session;
use pn_base::Id as Num;
use pn_commands::tools::photo_collage::{MOST, arrange, cut, shape};
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};

pub const STRINGS: &[Entry] = &[
    ("collage.shape", "Aspect", "比例"),
    ("collage.free", "As the photos make it", "随照片排列"),
    ("collage.long", "Long picture", "长图"),
    ("collage.gap", "Gap", "间距"),
    ("collage.round", "Round corners", "圆角"),
    ("collage.back", "Background", "背景"),
    ("collage.white", "White", "白色"),
    ("collage.black", "Black", "黑色"),
    ("collage.save", "Save collage…", "存储拼图…"),
    ("collage.file", "Collage", "拼图"),
    ("collage.two", "Choose two photos or more", "请选择两张或更多照片"),
    ("nine.none", "Choose a photo first", "请先选择照片"),
    ("nine.choose", "Save here", "存到这里"),
    ("collage.most", "A collage takes 30 photos at most", "一张拼图最多 30 张照片"),
];
const KEPT: &str = "photo.collage";
const SHAPES: [&str; 8] = ["3:4", "1:1", "4:5", "9:16", "4:3", "16:9", "long", "free"];

#[derive(Clone, Debug, PartialEq)]
struct Settings {
    shape: String,
    gap: f32,
    round: f32,
    black: bool,
    all: bool,
}
impl Settings {
    fn of(v: &Value) -> Settings {
        let n = |k: &str, d: f64| v[k].as_f64().unwrap_or(d) as f32;
        let shape = v["shape"].as_str().filter(|s| SHAPES.contains(s)).unwrap_or(SHAPES[0]).to_string();
        Settings { shape, gap: n("gap", 1.2).clamp(0.0, 10.0), round: n("round", 0.0).clamp(0.0, 10.0), black: v["black"] == true, all: false }
    }
    fn kept(&self) -> String {
        json!({"shape": self.shape, "gap": self.gap, "round": self.round, "black": self.black}).to_string()
    }
    fn call(&self, ids: &[String], path: &Path) -> Map<String, Value> {
        let tenths = |v: f32| (v as f64 * 10.0).round() / 10.0;
        let a = json!({"op": "collage", "ids": ids, "path": path, "shape": self.shape, "gap": tenths(self.gap), "round": tenths(self.round), "background": if self.black { "black" } else { "white" }, "overwrite": true});
        a.as_object().cloned().unwrap_or_default()
    }
}
#[derive(Default)]
struct State {
    /// Asked for by its command.
    open: bool,
    set: Option<Settings>,
    save: Option<(Ticket<Option<PathBuf>>, Num)>,
    /// Photos are cut into pieces or cut out: asked for by its command; which, where that goes is being said.
    folder: Option<&'static str>,
    into: Option<(Ticket<Vec<PathBuf>>, &'static str, Vec<String>)>,
}
fn id() -> Id {
    Id::new(KEPT)
}
/// `photo.collage`.
pub fn ask(ui: &mut Ui) {
    ui.state::<State>(id()).open = true;
    ui.relayout()
}
/// `photo.tiles`, `photo.cutout`: a command that needs nothing but a folder.
pub fn ask_folder(ui: &mut Ui, op: &'static str) {
    ui.state::<State>(id()).folder = Some(op);
    ui.relayout()
}
/// The folder is asked for; then they are made.
fn folder(ui: &mut Ui, s: &mut Session, album: Num, st: &mut State) {
    let label = |ui: &Ui, op: &str| ui.cmds.label(&format!("photo.{op}")).trim_end_matches('…').to_string();
    if let Some(op) = st.folder.take() {
        let [chosen, _] = meant(ui, s, album);
        if chosen.is_empty() {
            ui.set_hint(tr("nine.none").text)
        } else {
            let mut o = OpenPanel::folder().title(&label(ui, op));
            o.prompt = tr("nine.choose").text.into();
            st.into = Some((ui.plat.open_panel(o), op, chosen));
            ui.repaint_after(0.1)
        }
    }
    let Some((t, op, ids)) = st.into.take() else { return };
    let Some(v) = t.poll() else {
        st.into = Some((t, op, ids));
        return ui.repaint_after(0.1);
    };
    if let Some(to) = v.first().cloned() {
        let a = json!({"op": op, "ids": ids, "folder": to});
        let name = label(ui, op);
        in_background(ui, s, &name, a, to)
    }
}
/// Beside the button of the exports. `at`: what the settings stand at.
pub fn ui(ui: &mut Ui, s: &mut Session, album: Num, owner: Id, at: Rect) {
    let mut st = std::mem::take(ui.state::<State>(id()));
    let pop = id().child("pop");
    if std::mem::take(&mut st.open) {
        let mut x = st.set.take().unwrap_or_else(|| Settings::of(&ui.persist.get(KEPT).and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default()));
        // (one photo is none: all of them are meant)
        x.all = meant(ui, s, album)[0].len() < 2;
        st.set = Some(x);
        ui.open_popup(pop, owner)
    }
    if let (true, Some(mut x)) = (ui.popup_open(pop), st.set.take()) {
        let before = x.clone();
        ui.popup(pop, &PopupOpts::new(at, 320.0).side(Side::Above).align(1.0).pad(12.0), |ui| body(ui, s, album, &mut x, &mut st));
        if x != before {
            ui.persist.set(KEPT, &x.kept());
            ui.relayout()
        }
        st.set = Some(x)
    }
    folder(ui, s, album, &mut st);
    // where it goes was said
    if let Some((t, q)) = st.save.take() {
        match t.poll() {
            Some(v) => if let (Some(p), Some(x)) = (v, st.set.clone()) { write(ui, s, q, &x, &p) },
            None => {
                st.save = Some((t, q));
                ui.repaint_after(0.1)
            }
        }
    }
    *ui.state::<State>(id()) = st
}
fn body(ui: &mut Ui, s: &mut Session, album: Num, x: &mut Settings, st: &mut State) {
    let [chosen, every] = meant(ui, s, album);
    let n = crate::photo_out::which(ui, &mut x.all, chosen.len(), every.len());
    ui.space(6.0);
    let name = |t: &'static str| match t { "long" => tr("collage.long").text, "free" => tr("collage.free").text, t => t };
    let all: Vec<(&str, &str)> = SHAPES.iter().map(|t| (*t, name(t))).collect();
    if let Some(v) = choice(ui, "shape", "collage.shape", &all, &x.shape) {
        x.shape = v
    }
    x.gap = number(ui, "gap", "collage.gap", x.gap, 1.2);
    x.round = number(ui, "round", "collage.round", x.round, 0.0);
    let r = line(ui, tr("collage.back").text);
    let mut i = x.black as usize;
    Segmented::new(crate::desk::cap("collage.back"), &[Choice::new("white", tr("collage.white").text), Choice::new("black", tr("collage.black").text)]).at(r).show(ui, &mut i);
    x.black = i == 1;
    ui.space(6.0);
    picture(ui, s, x, if x.all { &every } else { &chosen });
    let r = ui.alloc_fill(28.0);
    let none = if n < 2 { Some(tr("collage.two").text) } else { (n > MOST).then(|| tr("collage.most").text) };
    if Button::new(Caption::keyed("save", tr("collage.save").text)).primary().unavailable(none).at(r).show(ui).clicked {
        let of = s.f.p.seq(album).map_or("", |q| q.name.as_str()).replace(['/', ':'], "-");
        let name = format!("{of} {}.jpg", tr("collage.file").text);
        let t = ui.plat.save_panel(SavePanel { title: tr("collage.save").text.trim_end_matches('…').into(), name: name.trim().into(), extensions: vec!["jpg".into(), "png".into(), "tif".into()], ..Default::default() });
        st.save = Some((t, album));
        ui.close_popups();
        ui.repaint_after(0.1)
    }
}
fn number(ui: &mut Ui, key: &str, name: &'static str, now: f32, usual: f32) -> f32 {
    let r = line(ui, tr(name).text);
    let d = ParamDesc::float(key, "").range(0.0, 10.0).hard(0.0, 10.0).def(usual).decimals(1).unit("%");
    ui.param_at(r, &d, &ParamVal::scalar(now), ParamLook::Inline).into_iter().fold(now, |v, a| match a {
        ParamAct::Set { v, .. } => (v[0] * 10.0).round() / 10.0,
        ParamAct::Exact(v) => v as f32,
        ParamAct::Reset => usual,
        _ => v,
    }).clamp(0.0, 10.0)
}
/// The picture as it will be.
fn picture(ui: &mut Ui, s: &Session, x: &Settings, ids: &[String]) {
    let area = ui.alloc_fill((ui.screen().h - 420.0).clamp(120.0, 260.0)).inset2(0.0, 6.0);
    let of = |id: &String| {
        let c = s.f.p.sequences.values().filter(|q| q.album).find_map(|q| Some((q, q.clip(pn_commands::parse_id(id)?)?)))?;
        let m = s.f.p.media.get(&c.1.media)?;
        Some((c.0, c.1, m, pn_commands::tools::photo_part(c.0, c.1, m)))
    };
    let all: Vec<_> = ids.iter().take(MOST).filter_map(of).collect();
    let shapes: Vec<f64> = all.iter().map(|(q, _, _, p)| (p[2] as f64 * q.width as f64) / (p[3] as f64 * q.height as f64).max(1.0)).collect();
    let Some(want) = shape(&x.shape).filter(|_| !all.is_empty()) else { return };
    let page = arrange(&shapes, want, x.gap as f64 / 100.0, None);
    let w = area.w.min(area.h * page.shape as f32);
    let p = ui.draw.snap_rect(area.centered(w, w / page.shape as f32));
    ui.draw.rect(p, if x.black { pn_ui::theme::veil(1.0) } else { pn_ui::theme::PAPER });
    let radius = x.round / 100.0 * p.w.min(p.h);
    for ((cell, a), (q, c, m, part)) in page.cells.iter().zip(&shapes).zip(&all) {
        let [cx, cy, cw, ch] = cell.map(|v| v as f32 * p.w);
        let at = rect(p.x + cx, p.y + cy, cw, ch);
        match crate::shots::Shots::small(ui, s, q, c, m, ch.max(cw / *a as f32)) {
            Some((t, whole)) => {
                let [x, y, w, h] = if whole { [0.0, 0.0, 1.0, 1.0] } else { *part };
                // what does not fit is cut off on both sides
                let k = 1.0 - cut(*a, *cell) as f32;
                let (kw, kh) = if *a > cell[2] / cell[3] { (k, 1.0) } else { (1.0, k) };
                let (x, y, w, h) = (x + w * (1.0 - kw) / 2.0, y + h * (1.0 - kh) / 2.0, w * kw, h * kh);
                ui.draw.image(at, &t, &ImageOpts { uv: [x, y, x + w, y + h], radius, opaque: true, ..Default::default() })
            }
            // (until it is there)
            None => {
                ui.draw.rect(at, veil(0.35));
                ui.repaint_after(0.1)
            }
        }
    }
    ui.node(Id::NONE, "page", p, Role::Image, tr("collage.file").text, |_| {});
}
/// It is made in the background.
fn write(ui: &mut Ui, s: &mut Session, album: Num, x: &Settings, to: &Path) {
    let [chosen, every] = meant(ui, s, album);
    let ids = if x.all || chosen.is_empty() { every } else { chosen };
    let name = ui.cmds.label("photo.collage").trim_end_matches('…').to_string();
    in_background(ui, s, &name, Value::Object(x.call(&ids, to)), to.to_path_buf())
}
/// `to`: what is said when it is done.
pub(crate) fn in_background(ui: &mut Ui, s: &mut Session, name: &str, a: Value, to: PathBuf) {
    let (app, here) = (s.app.clone(), s.app.here());
    s.tasks.spawn_told(name, "grid_view", ui.waker(), move |t| {
        let told = |f: f64, what: &str| t.progress(f as f32, what);
        let ctx = pn_commands::Ctx { progress: &told, cancelled: &|| t.cancelled(), actor: "person" };
        app.for_project(&here, || app.call(&ctx, "photo", a))?;
        t.progress(1.0, pn_base::file_name(&to.to_string_lossy()));
        Ok(())
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_kept_comes_back() {
        let x = Settings { shape: "9:16".into(), gap: 2.5, round: 1.0, black: true, all: false };
        assert_eq!(Settings::of(&serde_json::from_str(&x.kept()).unwrap()), x);
        let a = x.call(&["clip:1".into()], Path::new("/x.jpg"));
        assert_eq!((&a["shape"], &a["gap"], &a["background"]), (&json!("9:16"), &json!(2.5), &json!("black")));
        assert!(SHAPES.iter().all(|t| shape(t).is_some()));
        assert_eq!(Settings::of(&json!({"shape": "nonsense", "gap": 99})).shape, "3:4");
    }
}
