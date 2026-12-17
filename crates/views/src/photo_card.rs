//! A card of a camera is an album that is not here yet: its photos are looked at, starred and left out by what the camera stored of them, before anything is copied. Those
//! that are here already are grey. At the right is where they go, and the button that copies them.
use crate::bg::Bg;
use crate::photo_grid::{self, LINE};
use crate::session::{Page, Session};
use pn_engine::thumbs::Prio;
use pn_model::{MediaInfo, MediaItem, VideoStream};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

pub const STRINGS: &[Entry] = &[
    ("card.reading", "Looking for photos…", "正在查找照片…"),
    ("card.none", "There are no photos on it", "这里没有照片"),
    ("card.gone", "It is not there any more", "存储卡已不在"),
    ("card.title", "{name} · {n} photos, {new} of them new", "{name} · {n} 张照片，{new} 张还没有拷入"),
    ("card.close", "Back to the album", "返回相册"),
    ("card.here", "Here already", "已经拷入"),
    ("card.out", "Left out", "不拷入"),
    ("card.settings", "Copy photos", "拷入照片"),
    ("card.to", "Copy to", "拷到"),
    ("card.choose", "Choose a folder…", "选择文件夹…"),
    ("card.also", "Second copy", "第二份"),
    ("card.album", "Album", "相册"),
    ("card.go", "Copy {n}", "拷入 {n}"),
    ("card.no_folder", "Choose where the photos go first", "请先选择拷到哪里"),
    ("card.nothing", "All photos are here already or left out", "照片都已拷入或被排除"),
    ("card.left", "{n} left out", "排除了 {n} 张"),
    ("card.were", "{n} here already", "{n} 张已经拷入"),
    ("card.said", "The photos stay on the card. Each copy is read back and compared.", "照片会留在存储卡上；每一份拷贝都会回读比对。"),
];
/// A photo: a file, or camera RAW with the picture that its camera wrote beside it.
struct File {
    /// What its picture is asked by.
    photo: Arc<MediaItem>,
    /// What is not here yet of it.
    new: Vec<String>,
    here: bool,
    out: bool,
}
#[derive(Default)]
struct Card {
    dir: PathBuf,
    name: String,
    bg: Option<Bg<PathBuf, Arc<Value>>>,
    files: Option<Vec<File>>,
    sel: Selection<usize>,
    /// One photo fills the viewer.
    one: bool,
    album: String,
    /// The album that a copy came into, when it is done.
    done: Arc<parking_lot::Mutex<Option<String>>>,
    copying: Arc<AtomicBool>,
}
fn id() -> Id {
    Id::new("photo.card")
}
fn state(ui: &mut Ui) -> &mut Card {
    ui.state::<Card>(id())
}
/// The folder of the card that is looked at.
pub fn looked_at(ui: &mut Ui) -> Option<PathBuf> {
    Some(state(ui).dir.clone()).filter(|d| !d.as_os_str().is_empty())
}
/// A card is looked at instead of an album.
pub fn on(ui: &mut Ui, s: &Session) -> bool {
    s.page == Page::Photo && !state(ui).dir.as_os_str().is_empty()
}
pub fn open(ui: &mut Ui, s: &Session, dir: PathBuf) {
    let name = s.app.engine.files.volumes().iter().flat_map(|v| v.iter()).find(|v| Path::new(&*v.path) == dir).map_or_else(|| pn_base::file_name(&dir.to_string_lossy()).to_string(), |v| v.name.to_string());
    let c = state(ui);
    if c.dir != dir {
        *c = Card { album: name.clone(), dir, name, ..Default::default() }
    }
    ui.relayout()
}
pub fn close(ui: &mut Ui) {
    *state(ui) = Card::default();
    ui.relayout()
}
fn file(path: &str, here: bool) -> File {
    let info = MediaInfo { container: "image".into(), video: vec![VideoStream { width: 3, height: 2, ..Default::default() }], ..Default::default() };
    File { new: if here { vec![] } else { vec![path.into()] }, photo: Arc::new(MediaItem { name: pn_base::file_name(path).into(), path: path.into(), info, ..Default::default() }), here, out: false }
}
/// The picture that a camera writes beside its RAW: of that name, and no RAW itself.
fn of_one(a: &str, b: &str) -> bool {
    let (stem, end) = (|p: &str| p.rsplit_once('.').map_or(p.to_string(), |x| x.0.into()), |p: &str| ["jpg", "jpeg", "heic", "heif", "hif"].contains(&pn_base::file_ext(p).as_str()));
    let raw = |p: &str| pn_media::is_raw_photo(Path::new(p));
    stem(a) == stem(b) && (raw(a) && end(b) || raw(b) && end(a))
}
/// What was found on the card, in the order in which it was taken (as far as its names say that). `apart`: a RAW and the picture beside it are two.
fn files(v: &Value, apart: bool) -> Vec<File> {
    let new = v["new"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|p| file(p, false));
    let here = v["here_already"].as_array().into_iter().flatten().filter_map(|x| x["path"].as_str()).map(|p| file(p, true));
    let mut all: Vec<File> = new.chain(here).collect();
    all.sort_by(|a, b| pn_engine::files::natural_cmp(&a.photo.path, &b.photo.path));
    let mut out: Vec<File> = vec![];
    for f in all {
        match out.last_mut().filter(|o| !apart && of_one(&o.photo.path, &f.photo.path)) {
            // (the RAW stands for both)
            Some(o) => {
                o.new.extend(f.new);
                o.here &= f.here;
                if pn_media::is_raw_photo(Path::new(&f.photo.path)) {
                    o.photo = f.photo
                }
            }
            None => out.push(f),
        }
    }
    out
}
impl Card {
    fn read(&mut self, ui: &Ui, s: &Session) -> Option<String> {
        if self.files.is_some() {
            return None;
        }
        let (app, dir) = (s.app.clone(), self.dir.clone());
        let bg = self.bg.get_or_insert_with(|| Bg::new("pounce.card", 1, 2));
        let (found, _) = bg.get(&self.dir, 0, &ui.waker(), move || Ok(Arc::new(app.call(&pn_commands::Ctx::none(), "photo", json!({"op": "incoming", "folder": dir, "limit": 100_000}))?.json)));
        if let Some(e) = bg.error(&self.dir) {
            return Some(if self.dir.is_dir() { crate::said::why(&e) } else { tr("card.gone").text.into() });
        }
        match found {
            None => Some(tr("card.reading").text.into()),
            Some(v) => {
                self.files = Some(files(&v, s.prefs.photo_apart));
                // (the first new one is looked at)
                let first = self.files.iter().flatten().position(|f| !f.here);
                self.sel.set(first);
                None
            }
        }
    }
    fn all(&self) -> &[File] {
        self.files.as_deref().unwrap_or_default()
    }
    /// What is copied.
    fn meant(&self) -> impl Iterator<Item = &File> {
        self.all().iter().filter(|f| !f.here && !f.out)
    }
    fn at(&self) -> usize {
        self.sel.lead.or(self.sel.iter().next().copied()).unwrap_or(0)
    }
    fn step(&mut self, to: i64) {
        let n = self.all().len() as i64;
        if n > 0 {
            self.sel.replace((self.at() as i64 + to).clamp(0, n - 1) as usize)
        }
    }
    /// Stars and labels of the chosen ones; the same again takes them away.
    fn number(&mut self, n: usize) {
        let v: Vec<usize> = self.sel.iter().copied().collect();
        let Some(all) = self.files.as_mut() else { return };
        let of = |f: &File| f.photo.rating == n as i8;
        let to = if v.iter().all(|i| all.get(*i).is_none_or(of)) { 0 } else { n as i8 };
        v.iter().for_each(|i| if let Some(f) = all.get_mut(*i) { Arc::make_mut(&mut f.photo).rating = to })
    }
    fn leave_out(&mut self) {
        let v: Vec<usize> = self.sel.iter().copied().collect();
        let Some(all) = self.files.as_mut() else { return };
        let out = v.iter().any(|i| all.get(*i).is_some_and(|f| !f.here && !f.out));
        v.iter().for_each(|i| if let Some(f) = all.get_mut(*i).filter(|f| !f.here) { f.out = out })
    }
}
/// The keys that choose photos mean those of the card while it is looked at.
pub fn go(ui: &mut Ui, s: &Session, dir: i32) -> bool {
    let yes = on(ui, s);
    if yes {
        state(ui).step(dir as i64);
        ui.relayout()
    }
    yes
}
pub fn number(ui: &mut Ui, s: &Session, n: usize) -> bool {
    let yes = on(ui, s);
    if yes && n <= 5 {
        state(ui).number(n);
        ui.relayout()
    }
    yes
}
const GAP: f32 = 8.0;
/// Columns of cells that are as large as they are asked to be or a little more, and how large they are.
fn columns(w: f32, size: f32) -> (usize, f32) {
    let n = (((w - GAP) / (size * 1.5 + GAP)).floor() as usize).max(1);
    (n, ((w - GAP) / n as f32 - GAP).floor())
}
fn picture(ui: &mut Ui, s: &Session, f: &File, r: Rect, dim: bool) -> bool {
    let k = ui.draw.scale;
    let px = ((r.h * k) as u32).next_multiple_of(128).clamp(128, 3200);
    let Some(t) = s.app.engine.thumbs.camera(&f.photo, px, Prio::Visible) else {
        ui.draw.rect(r, ui.theme.bg_well);
        ui.draw.icon(r, "image", 20.0, ui.theme.text_4);
        return false;
    };
    let z = (r.w / t.width() as f32).min(r.h / t.height() as f32);
    let p = ui.draw.snap_rect(r.centered(t.width() as f32 * z, t.height() as f32 * z));
    ui.draw.image(p, &t, &ImageOpts { opaque: true, grey: dim, tint: strength(if dim { 0.4 } else { 1.0 }), ..Default::default() });
    true
}
/// In place of the viewer.
pub fn ui(ui: &mut Ui, s: &mut Session, area: Rect) {
    let mut c = std::mem::take(state(ui));
    let why = c.read(ui, s);
    // what was copied is an album now (gone to when nobody is in the middle of something)
    if c.done.lock().is_some() && !s.hands_free() {
        ui.repaint_after(MOMENT as f32)
    } else if let Some(a) = c.done.lock().take() {
        s.run(ui, "timeline", json!({"op": "activate", "timeline": a}));
        s.viewer.tiles = crate::viewer::state::Tiles::Lightbox;
        ui.relayout();
        return;
    }
    let (n, new) = (c.all().len(), c.all().iter().filter(|f| !f.here).count());
    let title = trf("card.title", &[("name", &c.name), ("n", &n.to_string()), ("new", &new.to_string())]);
    let mut shut = false;
    let out = Panel::new("viewer", Caption::keyed("viewer", &title)).tools(|ui| shut = IconButton::new("close", tr("card.close")).show(ui).clicked).show(ui, area, |_| {});
    ui.scope("card", |ui| {
        let body = out.body;
        ui.draw.rect(body, ui.theme.bg_panel);
        if let Some(text) = why.as_deref().or((n == 0).then_some(tr("card.none").text)) {
            ui.draw.text_wrapped(body.centered((body.w - 32.0).max(40.0), 40.0), text, T11, ui.theme.text_3, Align::Center, 3);
            ui.node(Id::NONE, "card.why", body, Role::Text, text, |_| {});
        } else if c.one {
            let i = c.at().min(n - 1);
            let f = &c.all()[i];
            picture(ui, s, f, rect(body.x + GAP, body.y + GAP, body.w - 2.0 * GAP, body.h - 2.0 * GAP - LINE), f.here || f.out);
            let line = rect(body.x + GAP, body.b() - GAP - LINE + 4.0, body.w - 2.0 * GAP, LINE - 4.0);
            let photo = f.photo.clone();
            let p = photo_grid::said(ui, &photo, line, true, true);
            let o = { let id = ui.make_id("one"); ui.interact(rect(body.x, body.y, body.w, body.h - LINE - GAP), id, Sense::CLICK) };
            c.one = !o.double_clicked;
            if let Some(photo_grid::Press::Number(k)) = p {
                c.number(k.min(5))
            }
        } else {
            grid(ui, s, &mut c, body)
        }
        // up one level: one photo, all of them, the album
        if ui.esc_of_tool() {
            if c.one { c.one = false } else { shut = true }
            ui.relayout()
        }
        // (nothing of the project has to be chosen for it)
        ui.cmds.enable("object.enable", Ok(()));
        if ui.command("object.enable") {
            c.leave_out();
            ui.relayout()
        }
    });
    *state(ui) = if shut { Card::default() } else { c };
    if shut {
        ui.relayout()
    }
}
fn grid(ui: &mut Ui, s: &mut Session, c: &mut Card, body: Rect) {
    let n = c.all().len();
    let (cols, w) = columns(body.w - 8.0, 124.0);
    let h = (w / 1.5).floor() + LINE;
    let place = |i: usize| rect(GAP + (i % cols) as f32 * (w + GAP), GAP + (i / cols) as f32 * (h + GAP), w, h);
    let mut sel = c.sel.clone();
    let range = |a: &usize, b: &usize| (*a.min(b)..=*a.max(b)).collect::<Vec<_>>();
    let vid = ui.id_of("rows");
    let scroll = vec2(0.0, ui.scroll_state(vid).y as f32);
    let mut items = Items::begin(ui, "items", body, &mut sel, &range, ItemsOpts { scroll, ..Default::default() });
    let mut number = None;
    ScrollArea::vertical("rows").show(ui, body, |ui| {
        let all = ui.alloc(body.w - 8.0, n.div_ceil(cols) as f32 * (h + GAP) + GAP);
        for i in 0..n {
            let r = place(i);
            let r = rect(all.x + r.x, all.y + r.y, r.w, r.h);
            if r.b() < body.y || r.y > body.b() {
                continue;
            }
            ui.push_scope(i);
            let it = items.item(ui, i, &i, r);
            let f = &c.files.as_ref().expect("read")[i];
            let t = ui.theme;
            let p = rect(r.x, r.y, r.w, r.h - LINE);
            picture(ui, s, f, p, f.here || f.out);
            if f.here || f.out {
                let b = rect(p.x + 4.0, p.b() - 20.0, 16.0, 16.0);
                ui.draw.rrect(b, R2, veil(0.6));
                ui.draw.icon(b, if f.here { "check" } else { "reject" }, 10.0, if f.here { t.text_1 } else { t.warn })
            }
            if it.lit {
                ui.draw.stroke(p.inset(-1.0), 0.0, 1.5, t.sel_edge)
            } else if it.resp.hovered {
                ui.draw.stroke(p, 0.0, ui.draw.hair(), t.line_strong)
            }
            let said = if f.here { tr("card.here").text } else if f.out { tr("card.out").text } else { "" };
            ui.tooltip(&it.resp, &if said.is_empty() { f.photo.name.clone() } else { format!("{} · {said}", f.photo.name) }, None, None);
            ui.node(it.resp.id, ("file", i), r, Role::GridItem, &f.photo.name, |n| {
                n.value(said.to_string());
                n.flag(Flags::SELECTED, it.lit);
            });
            let free = !f.here && ui.over_free(r);
            if let Some(photo_grid::Press::Number(k)) = photo_grid::said(ui, &f.photo, rect(p.x, p.b() + 4.0, p.w, LINE - 4.0), free, it.lit) {
                number = Some((i, k))
            }
            ui.pop_scope()
        }
    });
    let step = |l: Option<&usize>, dx: i32, dy: i32| -> Option<usize> {
        let i = *l.unwrap_or(&0) as i64;
        let d = match dy {
            i32::MIN => return Some(0),
            i32::MAX => return Some(n - 1),
            _ => dx as i64 + dy as i64 * cols as i64,
        };
        Some((i + d).clamp(0, n as i64 - 1) as usize)
    };
    let (events, _) = items.end(ui, &|| (0..n).collect(), &step);
    c.sel = sel;
    for e in events {
        if let ItemEvent::Open(i) = e {
            c.sel.replace(i);
            c.one = true;
            ui.relayout()
        }
    }
    if let Some((i, k)) = number.filter(|x| x.1 <= 5) {
        if !c.sel.contains(&i) {
            c.sel.replace(i)
        }
        c.number(k)
    }
}
/// In place of what develops photos: where they go.
pub fn side(ui: &mut Ui, s: &mut Session, area: Rect) {
    let mut c = std::mem::take(state(ui));
    let mut go = false;
    Panel::new("inspector", tr("card.settings")).show(ui, area, |ui| {
        let mut r = ui.avail().inset2(12.0, 10.0);
        let row = |r: &mut Rect| { let x = r.cut_t(22.0); r.cut_t(8.0); x };
        let name = |ui: &mut Ui, mut x: Rect, k: &'static str| {
            let l = x.cut_l(84.0);
            ui.draw.text_elided(l, tr(k).text, T11, ui.theme.text_2, Align::Left, Elide::End);
            x
        };
        let to = s.media.copy_to.to_string_lossy().into_owned();
        let x = row(&mut r);
        let x = name(ui, x, "card.to");
        let shown = if to.is_empty() { tr("card.choose").text.to_string() } else { pn_base::file_name(&to).to_string() };
        let o = Button::new(Caption::keyed("to", &shown)).icon("folder").at(x).show(ui);
        if !to.is_empty() {
            ui.tooltip(&o, &to, None, None)
        }
        if o.clicked {
            crate::verbs::media::ask_copy_to(s, ui)
        }
        if !s.media.copy_also.is_empty() {
            let x = row(&mut r);
            let x = name(ui, x, "card.also");
            let t = s.media.copy_also.iter().map(|p| pn_base::file_name(&p.to_string_lossy()).to_string()).collect::<Vec<_>>().join(", ");
            ui.draw.text_elided(x, &t, T11, ui.theme.text_1, Align::Left, Elide::Middle);
        }
        let x = row(&mut r);
        let x = name(ui, x, "card.album");
        TextField::new(Caption::keyed("album", tr("card.album").text)).at(x).show(ui, &mut c.album);
        let n = c.meant().count();
        let (here, left) = (c.all().iter().filter(|f| f.here).count(), c.all().iter().filter(|f| f.out).count());
        let mut said: Vec<String> = vec![];
        if here > 0 {
            said.push(trf("card.were", &[("n", &here.to_string())]))
        }
        if left > 0 {
            said.push(trf("card.left", &[("n", &left.to_string())]))
        }
        if !said.is_empty() {
            let x = row(&mut r);
            let t = said.join(" · ");
            ui.draw.text_elided(x, &t, T11, ui.theme.text_3, Align::Left, Elide::End);
            ui.node(Id::NONE, "said", x, Role::Text, &t, |_| {})
        }
        let none = if to.is_empty() { Some(tr("card.no_folder").text) } else if n == 0 { Some(tr("card.nothing").text) } else { None };
        let mut b = r.cut_t(28.0);
        b.w = b.w.max(80.0);
        go = Button::new(Caption::keyed("go", &trf("card.go", &[("n", &crate::photo_grid::photos_of(n))]))).primary().unavailable(none.filter(|_| !c.copying.load(Relaxed))).at(b).show(ui).clicked && !c.copying.load(Relaxed);
        r.cut_t(8.0);
        let t = r.cut_t(48.0);
        ui.draw.text_wrapped(t, tr("card.said").text, T10, ui.theme.text_3, Align::Left, 4)
    });
    if go {
        copy(ui, s, &mut c)
    }
    *state(ui) = c
}
/// The call that copies what is meant.
fn call(c: &Card, to: &str, also: &[PathBuf], label: &str) -> Value {
    let paths: Vec<&str> = c.meant().flat_map(|f| f.new.iter().map(String::as_str)).collect();
    let stars: Map<String, Value> = c.meant().filter(|f| f.photo.rating > 0).flat_map(|f| f.new.iter().map(|p| (p.clone(), json!(f.photo.rating)))).collect();
    let mut a = json!({"op": "ingest", "paths": paths, "to": to, "name": c.name, "new_album": c.album.trim(), "label": label});
    if !stars.is_empty() {
        a["ratings"] = json!(stars)
    }
    if !also.is_empty() {
        a["also"] = json!(also)
    }
    a
}
/// Copies in the background; camera RAW begins as its camera showed it, and bursts become sets, as with every import.
fn copy(ui: &mut Ui, s: &mut Session, c: &mut Card) {
    let name = trf("card.go", &[("n", &crate::photo_grid::photos_of(c.meant().count()))]);
    let mut a = call(c, &s.media.copy_to.to_string_lossy(), &s.media.copy_also, &name);
    a["apart"] = json!(s.prefs.photo_apart);
    let (app, here, done, copying) = (s.app.clone(), s.app.here(), c.done.clone(), c.copying.clone());
    copying.store(true, Relaxed);
    s.tasks.spawn_told(&name, "memory_card", ui.waker(), move |t| {
        let told = |f: f64, what: &str| t.progress(f as f32, what);
        let ctx = pn_commands::Ctx { progress: &told, cancelled: &|| t.cancelled(), actor: "person" };
        let made = app.for_project(&here, || {
            let o = app.call(&ctx, "photo", a)?.json;
            let album = o["album"].clone();
            // (a few photos may be no set)
            if album.is_string() {
                let _ = app.call(&ctx, "photo", json!({"op": "group", "album": album}));
                *done.lock() = album.as_str().map(str::to_string)
            }
            Ok(())
        });
        // (what failed can be tried again)
        copying.store(false, Relaxed);
        made
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    fn card() -> Card {
        let v = json!({"new": ["/c/DSC_10.JPG", "/c/DSC_9.JPG", "/c/DSC_11.JPG"], "here_already": [{"path": "/c/DSC_8.JPG", "media": "media:3"}]});
        Card { name: "Z".into(), album: "Day".into(), files: Some(files(&v, false)), ..Default::default() }
    }
    #[test]
    fn photos_are_chosen_before_they_are_copied() {
        let mut c = card();
        assert_eq!(c.all().iter().map(|f| f.photo.name.as_str()).collect::<Vec<_>>(), ["DSC_8.JPG", "DSC_9.JPG", "DSC_10.JPG", "DSC_11.JPG"]);
        // one that is here already is not left out: it is not copied
        c.sel.set([0, 1]);
        c.leave_out();
        assert_eq!(c.all().iter().map(|f| f.out).collect::<Vec<_>>(), [false, true, false, false]);
        c.sel.replace(3);
        c.number(4);
        let a = call(&c, "/to", &[], "x");
        assert_eq!((&a["paths"], &a["ratings"]), (&json!(["/c/DSC_10.JPG", "/c/DSC_11.JPG"]), &json!({"/c/DSC_11.JPG": 4})));
        c.number(4);
        assert!(call(&c, "/to", &[], "x").get("ratings").is_none());
        c.step(-1);
        assert_eq!(c.at(), 2);
        c.step(9);
        assert_eq!(c.at(), 3);
        c.leave_out();
        assert!(call(&c, "/to", &[], "x")["paths"].as_array().unwrap().len() == 1);
    }
    /// Camera RAW and the picture beside it are one photo, and both are copied; what of it is here is not.
    #[test]
    fn a_raw_and_its_picture_are_one() {
        let v = json!({"new": ["/c/D1.NEF", "/c/D1.JPG", "/c/D2.NEF", "/c/D3.JPG"], "here_already": [{"path": "/c/D2.JPG", "media": "media:3"}]});
        let all = files(&v, false);
        assert_eq!(all.iter().map(|f| (f.photo.name.as_str(), f.new.len(), f.here)).collect::<Vec<_>>(), [("D1.NEF", 2, false), ("D2.NEF", 1, false), ("D3.JPG", 1, false)]);
        assert_eq!(files(&v, true).len(), 5);
        let mut c = Card { files: Some(all), ..Default::default() };
        c.sel.replace(0);
        c.number(5);
        assert_eq!(call(&c, "/to", &[], "x")["ratings"], json!({"/c/D1.NEF": 5, "/c/D1.JPG": 5}));
    }
    #[test]
    fn cells_fill_the_width() {
        for w in [400.0, 758.0, 1139.0, 1818.0] {
            let (n, c) = columns(w, 124.0);
            assert!(n as f32 * (c + GAP) + GAP <= w && (n + 1) as f32 * (124.0 * 1.5 + GAP) + GAP > w - c, "{w}: {n} x {c}");
        }
    }
}
