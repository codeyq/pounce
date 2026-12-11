//! Sound library (aud-sound-library): the sounds of the indexed folders as files, found by name, tag and description in both languages.
//! A click plays one, a drag puts it on the timeline, an action lays its loudest moment on the playhead.
use super::{library, menus};
use crate::objects::*;
use crate::session::Session;
use pn_base::StableHasher;
use pn_engine::sounds::{self, Library, Query, SoundFile};
use pn_model::MediaItem;
use pn_ui::prelude::*;
use serde_json::json;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

type WidgetId = pn_ui::prelude::Id;
pub const STRINGS: &[pn_ui::i18n::Entry] = &[
    ("sounds.title", "Sounds", "音效"),
    ("sounds.empty", "Add a folder with sounds", "添加一个音效文件夹"),
    ("sounds.add", "Add folder", "添加文件夹"),
    ("sounds.again", "Look again", "重新扫描"),
    ("sounds.play", "Play on click", "单击试听"),
    ("sounds.favourites", "Favourites only", "只看收藏"),
    ("sounds.at_playhead", "Put on the timeline, loudest moment at the playhead", "放到时间线，最响处对齐播放头"),
    ("sounds.folder", "Folder", "文件夹"),
    ("sounds.about", "About", "说明"),
    ("sounds.wave", "Waveform", "波形"),
    ("sounds.wave_hint", "press plays from there", "单击从此处试听"),
];
#[derive(Default)]
pub struct Sounds {
    search: String,
    favourite: bool,
    play: Option<bool>,
    sort: Sort,
    field: Option<WidgetId>,
    menu: Option<Obj>,
    list: Option<(usize, String, bool, Sort, Arc<Vec<Obj>>, Arc<Vec<SoundFile>>)>,
    /// The chosen sound as media, read in the background.
    read: Option<crate::bg::Bg<String, Arc<MediaItem>>>,
    /// The sound that was played last, and its seconds.
    heard: Option<(String, f64)>,
}
/// Height of the waveform below the list.
const WAVE: f32 = 64.0;
/// The sounds that come with Pounce are made when somebody first looks for sounds, once.
fn fetch(waker: Waker) {
    static ASKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if ASKED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    pn_base::sys::spawn("pounce.sounds", pn_base::sys::Qos::Utility, move || {
        if let Err(e) = sounds::with_own() {
            pn_base::logw!("sounds", "the sounds that come with Pounce are not there: {e:#}")
        }
        waker.wake()
    });
}
impl Sounds {
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        let mut r = area;
        let t = ui.theme;
        let bar = r.cut_t(dim::HEADER);
        let hair = ui.draw.hair();
        ui.draw.rect(rect(bar.x, bar.b() - hair, bar.w, hair), t.line_soft);
        let mut b = bar.inset2(6.0, 3.0);
        let mut play = *self.play.get_or_insert_with(|| ui.persist.get("sounds/play") != Some("off"));
        let x = b.cut_r(24.0);
        if IconButton::new("plus", Caption::keyed("add", tr("sounds.add").text)).small().at(x).show(ui).clicked {
            crate::verbs::media::ask_sounds(s, ui);
        }
        let x = b.cut_r(24.0);
        if IconButton::new("reset", Caption::keyed("again", tr("sounds.again").text)).small().at(x).show(ui).clicked {
            crate::verbs::media::index_sounds(s, ui, vec![]);
        }
        let x = b.cut_r(24.0);
        if IconButton::new("star", Caption::keyed("favourites", tr("sounds.favourites").text)).small().on(self.favourite).at(x).show(ui).clicked {
            self.favourite = !self.favourite;
        }
        let x = b.cut_r(24.0);
        if IconButton::new("volume_low", Caption::keyed("play", tr("sounds.play").text)).small().on(play).at(x).show(ui).clicked {
            play = !play;
            self.play = Some(play);
            ui.persist.set("sounds/play", if play { "on" } else { "off" });
        }
        let one = s.sel.iter().last().cloned().filter(|o| matches!(o, Obj::File(_)));
        let x = b.cut_r(24.0);
        let why = one.is_none().then(|| tr("reason.nothing_selected").text);
        if IconButton::new("insert", Caption::keyed("lay", tr("sounds.at_playhead").text)).small().unavailable(why).at(x).show(ui).clicked
            && let Some(Obj::File(f)) = &one
        {
            s.run(ui, "sound_library", json!({"op": "add", "path": &**f, "sync": "peak"}));
        }
        b.cut_r(4.0);
        library::find_command(ui, area, self.field);
        let o = SearchField::new("search").at(b).placeholder(tr("ui.search").text).show(ui, &mut self.search);
        self.field = Some(o.id);
        let lib = sounds::library();
        if !sounds::has_own() {
            fetch(ui.waker())
        }
        if lib.roots.is_empty() {
            EmptyState { icon: "music", text: tr("sounds.empty").text, hint: "", cmds: &[] }.show(ui, r);
            let w = 160.0;
            if Button::new(Caption::keyed("add_folder", tr("sounds.add").text)).icon("plus").at(rect((r.cx() - w * 0.5).round(), (r.cy() + 26.0).round(), w, 22.0)).show(ui).clicked {
                crate::verbs::media::ask_sounds(s, ui);
            }
            return;
        }
        if self.sort.is_empty() {
            self.sort = vec![("found".into(), false)];
        }
        let (list, hits) = self.rows(&lib);
        if list.is_empty() {
            return super::no_match(ui, r, &mut self.search);
        }
        // the whole of the chosen sound below the list: a press plays it from there
        if let (Some(Obj::File(f)), true) = (one.clone(), r.h > 4.0 * WAVE) {
            if let Some(x) = hits.iter().find(|h| *h.path == *f) {
                let w = r.cut_b(WAVE);
                self.wave(ui, s, x, w)
            }
        }
        let c = |k: &'static str, key: &'static str, w: f32| Col::new(k, tr(key).text, w);
        let cols = [c("name", "browser.col.name", 190.0), c("dur", "browser.col.dur", 60.0).numeric(), c("folder", "sounds.folder", 110.0), c("about", "sounds.about", 160.0)];
        let mut sel = std::mem::replace(&mut s.sel, Selection::with_kind(Obj::kind_key));
        let chosen: Vec<Obj> = sel.iter().cloned().collect();
        let out = ui.scope("sounds", |ui| {
            Table::new("rows", &cols).verbs().show(ui, r, &*list, &mut sel, &mut self.sort, |ui, i, col, r, it| {
                let f = &hits[i];
                let (one, two) = (t.promote_if(t.text_1, it.lit), t.promote_if(t.text_2, it.lit));
                match col {
                    "name" => {
                        let mut c = r;
                        if f.favourite {
                            let x = c.cut_l(12.0);
                            ui.draw.icon(x, "star", 10.0, two);
                        }
                        ui.draw.text_elided(c, &f.name, T11, one, Align::Left, Elide::Middle);
                        let v = if chosen.contains(&list[i]) { chosen.clone() } else { vec![list[i].clone()] };
                        let (name, n) = (f.name.clone(), v.len());
                        ui.drag_source(&it.resp, || ObjDrag(v), move |ui, p| ui.drag_ghost(p, "music", &name, n));
                    }
                    "dur" => {
                        ui.draw.text_elided(r, &seconds(f.seconds), N11, two, Align::Right, Elide::End);
                    }
                    "folder" => {
                        ui.draw.text_elided(r, &f.folder, T11, two, Align::Left, Elide::Start);
                    }
                    _ => {
                        let mut x = f.tags.join(" ");
                        if !f.text.is_empty() {
                            x = if x.is_empty() { f.text.clone() } else { format!("{x} · {}", f.text) };
                        }
                        ui.draw.text_elided(r, &x, T11, two, Align::Left, Elide::End);
                    }
                }
            })
        });
        s.sel = sel;
        let mid = ui.id_of("menu");
        for e in out.events {
            match e {
                ItemEvent::Selected(plain) => {
                    s.hold();
                    if let (true, true, Some(Obj::File(f))) = (plain, play, s.sel.lead.clone()) {
                        self.hear(ui, s, &f, 0.0)
                    }
                }
                ItemEvent::Open(Obj::File(f)) => self.hear(ui, s, &f, 0.0),
                ItemEvent::Rename(_) => ui.set_hint(tr("reason.files_stay").text),
                ItemEvent::Verb(v) => crate::verbs::media::object(s, ui, &v),
                ItemEvent::Menu(o, _) => {
                    self.menu = o;
                    ui.open_context_menu(mid);
                }
                _ => {}
            }
        }
        if ui.popup_open(mid) {
            let m = self.menu.clone();
            let menu = menus::menu(ui, s, m.as_ref());
            if let Some(v) = ui.context_menu_at(mid, || menu) {
                menus::run(ui, s, m.as_ref(), &v);
            }
        }
    }
    fn hear(&mut self, ui: &mut Ui, s: &mut Session, f: &str, from: f64) {
        if let Some(o) = s.run(ui, "sound_library", json!({"op": "audition", "path": f, "from": from})) {
            self.heard = Some((f.to_string(), o.json["seconds"].as_f64().unwrap_or(0.0)))
        }
    }
    /// The waveform of a sound, where it is played, and a press that plays it from there.
    fn wave(&mut self, ui: &mut Ui, s: &mut Session, x: &SoundFile, r: Rect) {
        let t = ui.theme;
        let hair = ui.draw.hair();
        ui.draw.rect(r, CLIP_AUDIO.body);
        ui.draw.rect(rect(r.x, r.y, r.w, hair), t.line_soft);
        let inner = r.inset2(4.0, 6.0);
        let path = x.path.clone();
        let stamp = {
            let mut h = StableHasher::default();
            (x.size, x.mtime_ns).hash(&mut h);
            h.finish()
        };
        let bg = self.read.get_or_insert_with(|| crate::bg::Bg::new("sounds", 1, 8));
        let (m, _) = bg.get(&x.path, stamp, &ui.waker(), move || pn_engine::import::item(std::path::Path::new(&path)).map(Arc::new));
        let cols = (((inner.w * ui.draw.scale / 64.0).ceil() as usize).clamp(1, 24)) * 64;
        match m.and_then(|m| s.app.engine.thumbs.wave(&m, cols, pn_engine::thumbs::Prio::Visible)) {
            Some(w) => super::card::wave(ui, inner, &w),
            None => ui.draw.icon(inner, "waveform", 16.0, CLIP_AUDIO.ink),
        }
        let id = ui.id_of("wave");
        let o = ui.interact(r, id, Sense::CLICK);
        let at = |p: Vec2| (((p.x - inner.x) / inner.w.max(1.0)) as f64).clamp(0.0, 0.999) * x.seconds;
        if o.hovered {
            let p = ui.input.mouse;
            ui.draw.vline(ui.draw.snap(p.x.clamp(inner.x, inner.r())), r.y, r.h, t.text_3);
            ui.set_hint(&format!("{} · {} · {}", x.name, seconds(at(p)), tr("sounds.wave_hint").text));
        }
        if o.clicked {
            let from = at(o.origin);
            self.hear(ui, s, &x.path, from)
        }
        // where it is played
        let playing = s.app.engine.source.is_playing() && self.heard.as_ref().is_some_and(|h| h.0 == x.path);
        if playing {
            let now = s.app.engine.source.position().secs() / x.seconds.max(1e-3);
            ui.draw.vline(ui.draw.snap(inner.x + inner.w * now.clamp(0.0, 1.0) as f32), r.y, r.h, t.accent);
            ui.repaint()
        }
        ui.node(id, "wave", r, Role::Slider, tr("sounds.wave").text, |n| {
            n.value(if playing { num!("{:.2} / {:.2}", s.app.engine.source.position().secs(), x.seconds) } else { num!("{:.2}", x.seconds) });
        });
    }
    fn rows(&mut self, l: &Arc<Library>) -> (Arc<Vec<Obj>>, Arc<Vec<SoundFile>>) {
        let key = crate::number::number(l);
        if let Some((k, q, f, sort, v, h)) = &self.list
            && *k == key
            && *q == self.search
            && *f == self.favourite
            && *sort == self.sort
        {
            return (v.clone(), h.clone());
        }
        let mut h = sounds::search(l, &Query { text: self.search.clone(), favourite: self.favourite, ..Default::default() });
        if let Some((k, desc)) = self.sort.first() {
            let by = |a: &SoundFile, b: &SoundFile| match k.as_str() {
                "name" => pn_engine::files::natural_cmp(&a.name, &b.name),
                "dur" => a.seconds.total_cmp(&b.seconds),
                "folder" => a.folder.cmp(&b.folder),
                "about" => a.text.cmp(&b.text),
                _ => std::cmp::Ordering::Equal,
            };
            // stable: what was found best stays first among equals
            h.sort_by(|a, b| if *desc { by(b, a) } else { by(a, b) });
        }
        let v: Arc<Vec<Obj>> = Arc::new(h.iter().map(|x| Obj::File(x.path.as_str().into())).collect());
        let h = Arc::new(h);
        self.list = Some((key, self.search.clone(), self.favourite, self.sort.clone(), v.clone(), h.clone()));
        (v, h)
    }
}
fn seconds(s: f64) -> String {
    if s < 60.0 { num!("{s:.1}") } else { format!("{}:{:02}", (s / 60.0) as u64, s as u64 % 60) }
}
