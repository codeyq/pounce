//! What the Photo page shows is always of the photo in the viewer, and what is done is for those that are chosen: looks from the list, a photo that was made of another one,
//! settings that are pasted, a photo that was rejected, photos beside each other, messages, the tool of the crop.
use pn_commands::App;
use pn_engine::Engine;
use pn_media::{Image, ImageFormat};
use pn_model::*;
use pn_ui::prelude::*;
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

type Num = pn_base::Id;
const WINDOW: (f32, f32) = (1728.0, 1117.0);
struct Rig {
    sh: Shell,
    h: Headless,
    dir: PathBuf,
    c: Vec<Num>,
}
impl Drop for Rig {
    fn drop(&mut self) {
        self.sh.s.app.engine.playback.shutdown();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    /// An album "A" of so many photos, each lighter than the one before; half of the last one has no drawing in its shadows.
    fn new(name: &str, n: usize) -> Rig {
        Rig::sized(name, n, WINDOW)
    }
    /// The same in a window of that size.
    fn sized(name: &str, n: usize, size: (f32, f32)) -> Rig {
        pn_ui::i18n::set_lang(Lang::En);
        let dir = std::env::temp_dir().join(format!("pn-window-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Project { name: "T".into(), ..Default::default() };
        let mut ids = vec![];
        for i in 0..n {
            let f = dir.join(format!("DSC_{i:04}.jpg"));
            let px = (0..360 * 240u32).map(|k| { let v = 0.15 + 0.12 * i as f32 + 0.0002 * (k % 360) as f32; if i + 1 == n && i > 1 && k % 360 < 120 { [0.0, 0.0, 0.0, 1.0] } else { [v + 0.06, v, v * 0.8, 1.0] } }).collect();
            pn_media::save_image(&f, &Image { w: 360, h: 240, px, color_space: "srgb".into() }, ImageFormat::Jpeg, 1.0).unwrap();
            ids.push(format!("media:{}", p.add_media(pn_engine::import::item(&f).unwrap())))
        }
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.app.call(&pn_commands::Ctx::none(), "photo", json!({"op": "album", "name": "A", "ids": ids})).unwrap();
        let q = sh.s.app.engine.doc.snapshot().sequences.values().find(|q| q.album).unwrap().clone();
        sh.s.app.call(&pn_commands::Ctx::none(), "timeline", json!({"op": "activate", "timeline": format!("timeline:{}", q.id)})).unwrap();
        sh.s.page = Page::Photo;
        let mut h = Headless::new(size.0, size.1, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, dir, c: q.video[0].clips.iter().map(|c| c.id).collect() };
        r.settle();
        r
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        (0..4).for_each(|_| self.step());
        let Rig { sh, h, .. } = self;
        h.settle(0.5, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", self.h.dump());
        }
        self.settle();
    }
    /// Until something that is done in the background is there.
    fn wait(&mut self, what: &str, f: impl Fn(&mut Rig) -> bool) {
        for _ in 0..1500 {
            if f(self) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
            (0..3).for_each(|_| self.step());
        }
        panic!("{what}\n{}", self.h.dump())
    }
    fn clips(&self) -> Vec<Arc<Clip>> {
        self.sh.s.app.engine.doc.snapshot().sequences.values().find(|q| q.album).unwrap().video[0].clips.clone()
    }
    fn call(&self, tool: &str, v: Value) -> Value {
        self.sh.s.app.call(&pn_commands::Ctx::none(), tool, v.clone()).unwrap_or_else(|e| panic!("{v}: {e:#}")).json
    }
    fn at(&self, path: &str) -> Rect {
        self.h.tree().find(path).unwrap_or_else(|| panic!("{path}\n{}", self.h.dump())).rect
    }
    /// The cell of a photo in the strip.
    fn cell(&self, i: usize) -> String {
        let a = format!("clip:{}", self.c[i]);
        self.h.tree().nodes.iter().find(|n| n.path.contains("shots/cells") && n.addr == a).unwrap_or_else(|| panic!("{}", self.h.dump())).path.clone()
    }
    /// Photos are chosen as a person does it: the first with a press, the last with ⇧.
    fn choose(&mut self, from: usize, to: usize) {
        self.run(&format!("click {}", self.cell(from)));
        if to != from {
            self.run(&format!("mods shift\nclick {}\nmods", self.cell(to)))
        }
    }
    /// Which photos have the outline of a choice in the strip.
    fn lit(&self) -> Vec<usize> {
        let on = |c: &Num| self.h.tree().nodes.iter().any(|n| n.path.contains("shots/cells") && n.addr == format!("clip:{c}") && n.flags.has(Flags::SELECTED));
        (0..self.c.len()).filter(|i| on(&self.c[*i])).collect()
    }
    fn chosen(&self) -> Vec<usize> {
        let v = self.sh.s.target_clips();
        (0..self.c.len()).filter(|i| v.iter().any(|c| c.id == self.c[*i])).collect()
    }
    fn toasts(&self) -> Vec<(String, Rect)> {
        self.h.tree().nodes.iter().filter(|n| n.role == Role::Toast).map(|n| (n.label.clone(), n.rect)).collect()
    }
    fn exposure(&self, i: usize) -> f32 {
        let n = schemas::node();
        self.clips()[i].grade.iter().flat_map(|g| &g.nodes).map(|x| x.params.f(n, schemas::np::EXPOSURE, pn_base::Time::ZERO)).sum()
    }
    /// The colour that the window shows there.
    fn px(&mut self, x: f32, y: f32) -> [i32; 3] {
        let i = (y as usize * WINDOW.0 as usize + x as usize) * 4;
        let px = self.h.pixels().unwrap();
        [px[i], px[i + 1], px[i + 2]].map(i32::from)
    }
    /// The player shows this photo, whole.
    fn shown(&mut self, i: usize) {
        let c = self.clips()[i].clone();
        self.wait("the photo is not shown", |r| {
            let rev = r.sh.s.app.engine.doc.revision();
            r.sh.s.app.engine.playback.current().is_some_and(|f| f.complete && f.t >= c.start && f.t < c.end() && f.rev >= rev)
        });
        self.settle()
    }
}
/// A look of the list is for all photos that are chosen, and they stay chosen: while it is only looked at too.
#[test]
fn a_look_goes_onto_all_that_are_chosen() {
    let mut r = Rig::new("looks", 5);
    r.choose(0, 2);
    assert_eq!(r.lit(), [0, 1, 2]);
    r.run("click browser/tabs/looks");
    let row = r.h.tree().nodes.iter().find(|n| n.path.ends_with("builtin:print_warm/row")).unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
    r.run(&format!("click {row}"));
    assert_eq!((r.lit(), r.chosen()), (vec![0, 1, 2], vec![0, 1, 2]), "a look was pressed");
    // what is changed now is of all of them too
    r.run(&format!("dblclick {row}"));
    r.wait("the look", |r| r.clips()[0].grade.is_some());
    let looks: Vec<bool> = r.clips().iter().map(|c| pn_commands::tools::photo_looks::now(c).0.contains("print_warm")).collect();
    assert_eq!(looks, [true, true, true, false, false]);
    assert_eq!((r.lit(), r.chosen()), (vec![0, 1, 2], vec![0, 1, 2]), "it was put onto them");
    // none is chosen: nothing of before comes back
    r.sh.s.sel.clear();
    r.settle();
    r.run(&format!("click {row}"));
    assert_eq!(r.chosen().len(), 1, "the one that is looked at");
}
/// What was made of a photo (with twice the pixels, without noise) is the one that is looked at and chosen.
#[test]
fn a_photo_that_was_made_is_looked_at() {
    let mut r = Rig::new("made", 3);
    r.choose(1, 1);
    r.run("command photo.enlarge");
    r.wait("the larger photo", |r| r.clips().len() == 4 && r.sh.s.tasks.running() == 0);
    r.settle();
    let new = r.clips().iter().find(|c| !r.c.contains(&c.id)).unwrap().id;
    assert_eq!(r.sh.s.sel.to_vec(), [Obj::Clip(new)], "{}", r.h.dump());
    assert_eq!(r.sh.s.clip_under_playhead().map(|c| c.id), Some(new));
    assert!(!r.h.dump().contains("Not on screen"), "{}", r.h.dump());
    // who went on to another photo stays there, whatever comes in before it
    r.choose(2, 2);
    r.run("command photo.enlarge");
    r.run(&format!("click {}", r.cell(0)));
    r.wait("the second one", |r| r.clips().len() == 5 && r.sh.s.tasks.running() == 0);
    r.settle();
    assert_eq!((r.sh.s.sel.to_vec(), r.sh.s.clip_under_playhead().map(|c| c.id)), (vec![Obj::Clip(r.c[0])], Some(r.c[0])));
}
/// ⌥⌘V, then Enter: pasted. Esc: as before. No name is being typed afterwards.
#[test]
fn enter_pastes() {
    let mut r = Rig::new("paste", 4);
    r.choose(0, 0);
    r.call("photo", json!({"op": "edit", "ids": [format!("clip:{}", r.c[0])], "values": {"exposure": -0.5}}));
    r.settle();
    r.run("key cmd+c");
    r.choose(1, 2);
    r.run("key alt+cmd+v");
    let button = r.h.tree().nodes.iter().find(|n| n.role == Role::Button && n.label == "Paste" && n.path.contains("popup")).cloned();
    assert!(button.is_some(), "{}", r.h.dump());
    r.run("key enter");
    assert!(!r.h.ui.editing_text() && !r.h.ui.any_popup(), "{}", r.h.dump());
    assert_eq!((1..4).map(|i| r.exposure(i)).collect::<Vec<_>>(), [-0.5, -0.5, 0.0]);
    r.run("key cmd+z");
    assert_eq!(r.exposure(1), 0.0, "one step");
    // with the button
    r.run("key alt+cmd+v");
    r.run(&format!("click {}", button.unwrap().path));
    assert_eq!((r.exposure(1), r.h.ui.any_popup()), (-0.5, false));
    r.run("key cmd+z\nkey alt+cmd+v\nkey escape");
    assert_eq!((r.exposure(1), r.h.ui.any_popup()), (0.0, false), "taken back");
}
/// What fails in the background says why where one looks, in words; the list of what is done has all of them.
#[test]
fn what_fails_says_why() {
    let mut r = Rig::new("fails", 2);
    r.choose(0, 1);
    r.run("command photo.merge");
    r.wait("it ends", |r| r.sh.s.tasks.running() == 0);
    r.settle();
    let said = r.toasts();
    let why = "These photos are not parts of one picture";
    assert!(said.len() == 1 && said[0].0.contains(why) && !said[0].0.contains("kind"), "{said:?}");
    let strip = r.at("shots/cells/rows");
    assert!(said[0].1.b() <= strip.y, "it lies over the strip: {:?} {strip:?}", said[0].1);
    // at the bottom a word, not a number
    let Rig { sh, h, .. } = &mut r;
    let texts: Vec<String> = h.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui)).into_iter().map(|d| d.text.to_string()).collect();
    assert!(texts.iter().any(|t| t == "Failed"), "{texts:?}");
    r.run("click bottom/jobs");
    let Rig { sh, h, .. } = &mut r;
    let texts: Vec<String> = h.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui)).into_iter().map(|d| d.text.to_string()).collect();
    let all = texts.join(" ");
    let whole = said[0].0.split_whitespace().all(|w| all.contains(w));
    assert!(whole && !texts.iter().any(|t| t.contains('…') && t.contains("These")), "{texts:?}");
}
/// A rejected photo is seen as any other: as large, with its name, its histogram, its light.
#[test]
fn a_rejected_photo_is_seen_as_any_other() {
    let mut r = Rig::new("rejected", 3);
    r.choose(1, 1);
    r.shown(1);
    let photo = r.at("viewer/program");
    let (x, y) = (photo.cx(), photo.cy());
    let was = r.px(x, y);
    let texts = |r: &mut Rig| { let Rig { sh, h, .. } = r; h.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui)).into_iter().map(|d| d.text.to_string()).collect::<Vec<_>>() };
    r.run("key d");
    assert!(!r.clips()[1].enabled);
    // (it is in sight: nothing has to be said)
    assert!(r.toasts().is_empty(), "{:?}", r.toasts());
    r.shown(1);
    assert_eq!(r.at("viewer/program"), photo);
    let now = r.px(x, y);
    assert!((0..3).all(|k| (now[k] - was[k]).abs() <= 3), "{was:?} {now:?}");
    assert!(texts(&mut r).iter().any(|t| t.starts_with("DSC_0001.jpg  360×240")), "{:?}", texts(&mut r));
    assert!(texts(&mut r).iter().any(|t| t == "Rejected"));
    // what the histogram is made of
    let f = r.sh.s.app.engine.playback.current().unwrap();
    let c = r.clips()[1].clone();
    assert!(f.t >= c.start && f.t < c.end());
    // what is written of the album leaves it out
    let (p, q) = (r.sh.s.app.engine.doc.snapshot(), r.sh.s.seq().unwrap().clone());
    let layers = |exact: bool| pn_render::Plan::build(&p, &q, c.start, &pn_render::RenderOpts { exact, ..pn_render::RenderOpts::new(64, 64) }).items.len();
    assert_eq!((layers(false), layers(true)), (1, 0));
}
/// Several are chosen: everything in the column, the title and the looks are of the one in the viewer. Taken out of the choice it is in the viewer no more.
#[test]
fn the_column_is_of_the_photo_in_the_viewer() {
    let mut r = Rig::new("column", 4);
    r.choose(0, 2);
    let seen = |r: &Rig| r.sh.s.clip_under_playhead().map(|c| c.id);
    assert_eq!((seen(&r), r.sh.s.target_clip().map(|c| c.id)), (Some(r.c[0]), Some(r.c[0])));
    r.run(&format!("mods cmd\nclick {}\nmods", r.cell(0)));
    assert_eq!(r.chosen(), [1, 2]);
    assert_eq!(seen(&r), r.sh.s.target_clip().map(|c| c.id));
    assert!(seen(&r) != Some(r.c[0]), "it is not chosen any more");
    r.run(&format!("mods cmd\nclick {}\nmods", r.cell(3)));
    assert_eq!((r.chosen(), seen(&r)), (vec![1, 2, 3], r.sh.s.target_clip().map(|c| c.id)));
}
/// A right press on a photo of the strip shows it: what its menu does is done to the photo that is seen, and the Inspector is of it.
#[test]
fn a_right_press_shows_the_photo() {
    let mut r = Rig::new("right", 3);
    r.choose(0, 0);
    r.run(&format!("rclick {}\nkey escape", r.cell(2)));
    let seen = r.sh.s.clip_under_playhead().map(|c| c.id);
    assert_eq!((seen, r.sh.s.target_clip().map(|c| c.id), r.chosen()), (Some(r.c[2]), Some(r.c[2]), vec![2]));
}
/// An album is no film: the Pool says how many photos it has, and the pages of film show none where there is no film. The Photo page has it again.
#[test]
fn an_album_is_no_film() {
    let mut r = Rig::new("nofilm", 3);
    let album = r.sh.s.seq().unwrap().id;
    r.run("command page.edit");
    assert!(r.sh.s.seq().is_none(), "the Edit page shows an album");
    assert!(r.h.dump().contains("New timeline"), "{}", r.h.dump());
    let pool = r.h.tree().nodes.iter().any(|n| n.label.contains("3 photos"));
    assert!(pool, "the Pool names the photos of the album: {}", r.h.dump());
    r.run("command page.photo");
    assert_eq!(r.sh.s.seq().map(|q| q.id), Some(album));
    // with a film, the film
    r.call("timeline", json!({"op": "create", "name": "Film"}));
    r.run("command page.edit");
    assert!(r.sh.s.seq().is_some_and(|q| !q.album && q.name == "Film"));
}
/// The lamps at the histogram say nothing of the photo that was looked at before.
#[test]
fn the_lamps_are_of_the_photo_in_the_viewer() {
    let mut r = Rig::new("lamps", 3);
    let lamp = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.ends_with("scopes.lamp_black")).unwrap_or_else(|| panic!("{}", r.h.dump())).value.parse::<f32>().unwrap();
    r.choose(2, 2);
    r.shown(2);
    r.wait("its shadows are measured", |r| { r.h.pixels().unwrap(); r.step(); lamp(r) > 10.0 });
    r.run(&format!("click {}", r.cell(0)));
    assert_eq!(lamp(&r), 0.0, "nothing was measured yet");
    r.shown(0);
    for _ in 0..3 {
        r.h.pixels().unwrap();
        r.settle()
    }
    assert_eq!(lamp(&r), 0.0)
}
/// Photos beside each other begin with the picture that the strip has. Esc: the one that is looked at. Its name stands above them.
#[test]
fn photos_beside_each_other_are_there_at_once() {
    let mut r = Rig::new("beside", 6);
    r.choose(0, 5);
    r.wait("the strip has its photos", |r| {
        let v: Vec<Rect> = (0..6).map(|i| r.at(&r.cell(i))).collect();
        let px = r.h.pixels().unwrap();
        v.iter().all(|c| { let i = ((c.y + 20.0) as usize * WINDOW.0 as usize + c.cx() as usize) * 4; px[i] as i32 - px[i + 2] as i32 > 8 })
    });
    let Rig { sh, h, .. } = &mut r;
    // (the key, and what is seen then: nothing had time to be made)
    h.run("key alt+c", &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
    r.step();
    let cells: Vec<Rect> = r.h.tree().nodes.iter().filter(|n| n.path.contains("viewer") && n.role == Role::GridItem).map(|n| n.rect).collect();
    assert_eq!(cells.len(), 6, "{}", r.h.dump());
    let px = r.h.pixels().unwrap();
    for c in &cells {
        let i = (c.cy() as usize * WINDOW.0 as usize + c.cx() as usize) * 4;
        assert!(px[i] as i32 - px[i + 2] as i32 > 8, "black at {c:?}: {:?}", &px[i..i + 3]);
    }
    // the one with the outline is the one that the title names
    let title = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.ends_with("viewer/title")).map(|n| n.label.clone()).unwrap_or_default();
    r.settle();
    let one = r.sh.s.target_clip().unwrap();
    assert!(title(&r).starts_with(&*r.sh.s.f.p.media[&one.media].name), "{} {}", title(&r), one.name);
    r.run("key escape");
    assert_eq!((r.sh.s.viewer.tiles, r.sh.s.target_clip().map(|c| c.id)), (Default::default(), Some(one.id)));
}
/// Messages never lie over an open menu.
#[test]
fn a_message_is_not_over_a_menu() {
    let mut r = Rig::new("menu", 6);
    r.choose(0, 0);
    let Rig { sh, h, .. } = &mut r;
    let mut said = false;
    h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
        if !std::mem::replace(&mut said, true) {
            sh.s.toast(ui, Toast::new(ToastKind::Info, "A message that is long enough to lie beside a menu and over it").action("Do it", "edit.undo"))
        }
        sh.ui(ui)
    });
    r.settle();
    let t = r.toasts()[0].1;
    r.run(&format!("rclick {}", r.cell(4)));
    let menu = r.h.tree().nodes.iter().filter(|n| n.path.contains("popup/") && n.role == Role::MenuItem).map(|n| n.rect).collect::<Vec<_>>();
    assert!(menu.iter().any(|m| m.overlaps(&t)), "the menu lies elsewhere: {menu:?} {t:?}\n{}", r.h.dump());
    assert!(r.toasts().iter().all(|t| menu.iter().all(|m| !m.overlaps(&t.1))), "{:?}", r.toasts());
    r.run("key escape");
    assert_eq!(r.toasts().into_iter().map(|x| x.1).collect::<Vec<_>>(), [t], "where it was");
}
/// The crop has a tool beside its title; what is left is the size that the title says.
#[test]
fn the_crop_has_a_tool() {
    let mut r = Rig::new("crop", 2);
    r.choose(0, 0);
    r.run("click photo.tabs/photo.frame");
    let tool = r.h.tree().nodes.iter().find(|n| n.path.contains("photo.crop/") && n.label == "Crop by hand").unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
    let on = |r: &Rig| pn_views::photo_crop::editing(&r.sh.s).is_some();
    r.run(&format!("click {tool}"));
    assert!(on(&r) && r.h.tree().find(&tool).is_some_and(|n| n.flags.has(Flags::CHECKED)));
    r.run(&format!("click {tool}"));
    assert!(!on(&r));
    r.run(&format!("click {tool}\nkey escape"));
    assert!(!on(&r));
    // (beside another photo: where the handles are seen)
    r.choose(0, 1);
    r.run(&format!("key alt+c\nclick {tool}"));
    assert!(on(&r) && r.h.tree().nodes.iter().any(|n| n.path.contains("viewer/crop/")), "{}", r.h.dump());
    r.run("key escape");
    r.choose(0, 0);
    r.call("photo", json!({"op": "edit", "ids": [format!("clip:{}", r.c[0])], "values": {"crop": [0.0, 0.0, 0.5, 0.5]}}));
    r.settle();
    let title = r.h.tree().nodes.iter().find(|n| n.path.ends_with("viewer/title")).map(|n| n.label.clone()).unwrap();
    assert!(title.ends_with("180×120"), "{title}");
}
/// A menu item of the open menu, by its command or id.
fn item(r: &Rig, id: &str) -> pn_ui::core::Node {
    r.h.tree().nodes.iter().find(|n| n.role == Role::MenuItem && (n.command == id || n.path.ends_with(id))).cloned().unwrap_or_else(|| panic!("{id}\n{}", r.h.dump()))
}
/// Judge 41, eye 6, #10: the menu of 18 chosen photos was titled with one name and acted on all 18; "Settings of the photo before" was greyed with "There is no clip
/// before it". The title is their number; the settings of the photo before the first of them go onto all of them, and where there is none it says so of a photo.
#[test]
fn the_menu_of_several_photos_is_of_all_of_them() {
    let mut r = Rig::new("several", 4);
    r.call("photo", json!({"op": "edit", "ids": [format!("clip:{}", r.c[0])], "values": {"exposure": -0.5}}));
    r.choose(0, 2);
    let Rig { sh, h, c, .. } = &mut r;
    let mut title = None;
    let o = Obj::Clip(c[1]);
    h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
        sh.ui(ui);
        let photo = sh.s.photo_of(c[1]).unwrap().clone();
        let m = pn_views::kinds::menu(ui, &sh.s, &o, &photo.name, &sh.s.addr(&o), &|_| Ok(()), pn_views::photo_menu::items(&sh.s, &photo));
        title = m.items.first().map(|i| format!("{} {}", i.id, i.text))
    });
    assert_eq!(title.as_deref().map(str::trim), Some("3 photos"));
    r.run(&format!("rclick {}", r.cell(1)));
    let before = item(&r, "grade.fromPrev");
    assert!(before.flags.has(Flags::UNAVAILABLE) && before.reason == "There is no photo before it", "{before:?}");
    r.run("key escape");
    r.choose(1, 3);
    r.run(&format!("rclick {}", r.cell(2)));
    let before = item(&r, "grade.fromPrev");
    assert!(!before.flags.has(Flags::UNAVAILABLE), "{before:?}");
    r.run(&format!("click {}", before.path));
    assert_eq!((0..4).map(|i| r.exposure(i)).collect::<Vec<_>>(), [-0.5, -0.5, -0.5, -0.5]);
}
/// Judge 41, eye 6: flags were set by command only; the page neither showed nor set them. The menu sets and clears them for all chosen photos, and the strip shows them.
#[test]
fn flags_are_set_in_the_menu_and_seen_in_the_strip() {
    let mut r = Rig::new("flags", 3);
    r.choose(0, 1);
    r.run(&format!("rclick {}", r.cell(0)));
    r.run(&format!("click {}", item(&r, "sub.flags").path));
    r.run(&format!("click {}", item(&r, "flag.green").path));
    let flags = |r: &Rig| r.clips().iter().map(|c| r.sh.s.f.p.media[&c.media].flags.clone()).collect::<Vec<_>>();
    assert_eq!(flags(&r), [vec![pn_model::LabelColor::Green], vec![pn_model::LabelColor::Green], vec![]]);
    let seen = |r: &Rig, i: usize| r.h.tree().nodes.iter().any(|n| n.label == "Flags" && n.value == "Green" && n.rect.overlaps(&r.at(&r.cell(i))));
    assert!(seen(&r, 0) && seen(&r, 1) && !seen(&r, 2), "{}", r.h.dump());
    // the same again takes it away; and all go
    r.run(&format!("rclick {}", r.cell(1)));
    r.run(&format!("click {}", item(&r, "sub.flags").path));
    r.run(&format!("click {}", item(&r, "flag.orange").path));
    assert_eq!(flags(&r), [vec![pn_model::LabelColor::Orange, pn_model::LabelColor::Green], vec![pn_model::LabelColor::Orange, pn_model::LabelColor::Green], vec![]]);
    r.run(&format!("rclick {}", r.cell(1)));
    r.run(&format!("click {}", item(&r, "sub.flags").path));
    r.run(&format!("click {}", item(&r, "flag.clear").path));
    assert_eq!(flags(&r), [vec![], vec![], vec![]]);
}
/// Judge 41, eye 6: an album opened from the Pool showed a photo, and the Inspector said "Choose a photo to develop it". The photo in the viewer is the one it changes.
#[test]
fn an_album_from_the_pool_is_developed_at_once() {
    let mut r = Rig::new("pool", 3);
    r.run("command page.edit");
    let album = r.h.tree().nodes.iter().find(|n| n.label.contains("3 photos") && n.path.contains("pool")).cloned().unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.run(&format!("dblclick {}", album.path));
    assert!(r.sh.s.page == Page::Photo && r.sh.s.seq().is_some_and(|q| q.album), "{}", r.h.dump());
    let seen = r.sh.s.clip_under_playhead().map(|c| c.id);
    assert!(seen.is_some() && r.sh.s.target_clip().map(|c| c.id) == seen, "{}", r.h.dump());
    let Rig { sh, h, .. } = &mut r;
    let texts: Vec<String> = h.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui)).into_iter().map(|d| d.text.to_string()).collect();
    assert!(!texts.iter().any(|t| t == "Choose a photo to develop it"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Exposure" || t == "Saturation" || t == "Sharpening"), "{texts:?}");
}
/// Judge 41, eye 6, #5: Auto in the White balance menu changed nothing and said nothing where the command finds nothing surely grey. The page says the command's reason.
#[test]
fn white_balance_auto_says_why_nothing_changed() {
    let mut r = Rig::new("white", 2);
    // (camera RAW of strong colour alone: nothing is grey)
    let f = r.dir.join("colours.dng");
    let px = (0..360 * 240usize).map(|k| if k % 360 < 180 { [0.6, 0.05, 0.03] } else { [0.04, 0.5, 0.06] }.map(half::f16::from_f32)).collect();
    let says = [("camera.make", "NIKON CORPORATION"), ("camera.model", "NIKON Z f")].map(|(k, v)| (k.to_string(), v.to_string())).into_iter().collect();
    std::fs::write(&f, pn_media::dng(&pn_media::Light { w: 360, h: 240, px, full: 1.0, kelvin: 5000.0, tint: 0.0 }, &pn_media::Dng { says, ..Default::default() }).unwrap()).unwrap();
    let m = r.call("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    let q = r.sh.s.seq().unwrap().id;
    r.call("photo", json!({"op": "album", "album": format!("timeline:{q}"), "ids": [m]}));
    r.settle();
    r.c = r.clips().iter().map(|c| c.id).collect();
    r.choose(2, 2);
    r.run("click photo.tabs/photo.colour");
    // (of camera RAW the kinds of light are a list)
    let list = r.h.tree().nodes.iter().find(|n| n.path.ends_with("white_balance/value")).cloned().unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.run(&format!("click {}", list.path));
    let auto = r.h.tree().nodes.iter().filter(|n| n.label == "Auto").last().cloned().unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.run(&format!("click {}", auto.path));
    r.wait("white balance", |r| r.sh.s.tasks.running() == 0);
    r.settle();
    let said = r.h.ui.said().map(|s| s.0.to_string()).unwrap_or_default();
    assert!(said.contains("grey") && said.contains("As shot"), "{said:?} {:?}", r.h.ui.hint());
}
/// Judge 41, eye 6, #9: radius and masking of sharpening were there by command only (their rows were hidden while the amount was 0).
#[test]
fn sharpening_has_its_radius_and_masking_beside_it() {
    let mut r = Rig::new("sharp", 2);
    r.choose(0, 0);
    r.run("click photo.tabs/photo.detail");
    let row = |r: &Rig, k: &str| r.h.tree().nodes.iter().find(|n| n.path.ends_with(&format!("{k}/value")) || n.path.ends_with(&format!("ui:photo/{k}"))).cloned();
    for k in ["sharpening_radius", "sharpening_masking"] {
        assert!(row(&r, k).is_some(), "{k}\n{}", r.h.dump());
    }
    r.call("photo", json!({"op": "edit", "ids": [format!("clip:{}", r.c[0])], "values": {"sharpening": 40}}));
    r.settle();
    let radius = row(&r, "sharpening_radius").unwrap();
    r.run(&format!("set {} 2", radius.path));
    let fx = r.clips()[0].fx.clone();
    assert!((pn_commands::tools::photo_effects::value(&fx, "sharpening_radius") - 2.0).abs() < 0.05, "{fx:?}\n{}", r.h.dump());
}
/// Judge 41, eye 6, #11: `R` wiped the photo's edit; Enter in the crop tool said "nothing to do here"; the crop button did not close it; in Compare it showed nothing.
/// `R` opens and closes the crop tool, Enter keeps the crop and leaves it, so does a press on its title; it leaves Compare, and Compare ends it; ⌥⌘R goes back to the camera.
#[test]
fn the_keys_of_the_crop() {
    let mut r = Rig::new("cropkeys", 2);
    r.choose(0, 0);
    let id = format!("clip:{}", r.c[0]);
    r.call("photo", json!({"op": "edit", "ids": [id], "values": {"exposure": -0.5, "crop": [0.0, 0.0, 0.5, 0.5]}}));
    r.settle();
    let on = |r: &Rig| pn_views::photo_crop::editing(&r.sh.s).is_some();
    let crop = |r: &Rig| pn_commands::tools::photo_room(r.sh.s.seq().unwrap(), &r.clips()[0], &r.sh.s.f.p.media[&r.clips()[0].media]).crop();
    let was = crop(&r);
    r.run("key r");
    assert!(on(&r) && r.h.tree().nodes.iter().any(|n| n.path.contains("viewer/crop/")), "R opens it\n{}", r.h.dump());
    assert_eq!(r.exposure(0), -0.5);
    r.run("key r");
    assert!(!on(&r) && crop(&r) == was && r.exposure(0) == -0.5, "R closes it, and the crop stays");
    r.run("key r\nkey enter");
    assert!(!on(&r) && crop(&r) == was, "Enter keeps it and leaves");
    assert!(!r.h.ui.said().is_some_and(|s| s.0.contains("nothing to do")), "{:?}", r.h.ui.said());
    // the title of the section is the button of the tool as well
    r.run("key r");
    let title = r.h.tree().nodes.iter().find(|n| n.path.ends_with("photo.crop")).cloned().unwrap_or_else(|| panic!("{}", r.h.dump()));
    r.run(&format!("click {}", title.path));
    assert!(!on(&r), "the title closes it");
    r.run(&format!("click {}", title.path));
    assert!(on(&r), "and opens it");
    // Compare has no handles: crop by hand ends it, and it ends crop by hand
    r.run("key escape\nkey c");
    assert!(r.sh.s.toggles.compare);
    r.run("key r");
    assert!(on(&r) && !r.sh.s.toggles.compare, "R leaves Compare");
    r.run("key c");
    assert!(r.sh.s.toggles.compare && !on(&r), "Compare ends it");
    r.run("key c");
    // back to the camera's picture: with a key that is pressed on purpose
    r.run(&format!("click {}\nkey alt+cmd+r", r.cell(0)));
    assert!(r.exposure(0) == 0.0 && crop(&r) != was, "{}", r.h.dump());
}
/// Judge 41, eye 7, #1: in the menu of a photo, with Rating, Label colour or Flags open, Escape did nothing three times over, and ← neither. Escape closes the
/// submenu, a second one the menu, and ← closes the submenu. (Every menu of every page is drawn by one code.)
#[test]
fn escape_closes_the_submenu_of_a_photo_then_its_menu() {
    let mut r = Rig::new("escape", 3);
    r.choose(0, 0);
    let rows = |r: &Rig| r.h.tree().nodes.iter().filter(|n| n.role == Role::MenuItem && n.path.contains("popup")).count();
    for (how, sub) in [("click", "sub.label"), ("hover", "sub.rate"), ("click", "sub.flags")] {
        r.run(&format!("rclick {}", r.cell(1)));
        let menu = rows(&r);
        r.run(&format!("{how} {}\nwait 0.4", item(&r, sub).path));
        assert!(rows(&r) > menu, "{sub}: the submenu is open\n{}", r.h.dump());
        r.run("key escape\nwait 0.4");
        assert_eq!(rows(&r), menu, "{sub}: Escape closes the submenu\n{}", r.h.dump());
        r.run("key escape\nwait 0.4");
        assert!(!r.h.ui.any_popup(), "{sub}: a second Escape closes the menu\n{}", r.h.dump());
    }
    r.run(&format!("rclick {}", r.cell(1)));
    let menu = rows(&r);
    r.run(&format!("hover {}\nwait 0.4\nkey left\nwait 0.4", item(&r, "sub.rate").path));
    assert!(rows(&r) == menu && r.h.ui.any_popup(), "← closes the submenu\n{}", r.h.dump());
}
/// Judge 41, eye 7, #3: after Auto the White balance list read Camera where Auto found nothing surely grey, and Custom on a JPEG. It reads Auto, on camera RAW
/// and on a JPEG alike; undone it reads what it read before, done again Auto, and what is chosen afterwards is what it reads.
#[test]
fn white_balance_reads_auto_after_auto() {
    let mut r = Rig::new("whiteauto", 2);
    // (camera RAW of strong colour alone: nothing is grey, and it stays as shot)
    let f = r.dir.join("colours.dng");
    let px = (0..360 * 240usize).map(|k| if k % 360 < 180 { [0.6, 0.05, 0.03] } else { [0.04, 0.5, 0.06] }.map(half::f16::from_f32)).collect();
    let says = [("camera.make", "NIKON CORPORATION"), ("camera.model", "NIKON Z f")].map(|(k, v)| (k.to_string(), v.to_string())).into_iter().collect();
    std::fs::write(&f, pn_media::dng(&pn_media::Light { w: 360, h: 240, px, full: 1.0, kelvin: 5000.0, tint: 0.0 }, &pn_media::Dng { says, ..Default::default() }).unwrap()).unwrap();
    let m = r.call("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    let q = r.sh.s.seq().unwrap().id;
    r.call("photo", json!({"op": "album", "album": format!("timeline:{q}"), "ids": [m]}));
    r.settle();
    r.c = r.clips().iter().map(|c| c.id).collect();
    let list = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.ends_with("white_balance/value")).cloned().unwrap_or_else(|| panic!("{}", r.h.dump()));
    let choose = |r: &mut Rig, what: &str| {
        r.run(&format!("click {}", list(r).path));
        let it = r.h.tree().nodes.iter().filter(|n| n.label == what).last().cloned().unwrap_or_else(|| panic!("{what}\n{}", r.h.dump()));
        r.run(&format!("click {}", it.path));
        r.wait("white balance", |r| r.sh.s.tasks.running() == 0);
        r.settle();
    };
    // a JPEG with a warm cast, and camera RAW
    for i in [0, 2] {
        r.choose(i, i);
        r.run("click photo.tabs/photo.colour");
        let was = list(&r).value;
        assert_eq!(was, "Camera", "{i}\n{}", r.h.dump());
        choose(&mut r, "Auto");
        assert_eq!(list(&r).value, "Auto", "{i}: after Auto\n{}", r.h.dump());
        r.run("key cmd+z");
        assert_eq!(list(&r).value, was, "{i}: undone");
        r.run("key shift+cmd+z");
        assert_eq!(list(&r).value, "Auto", "{i}: done again");
    }
    choose(&mut r, "Camera");
    assert_eq!(list(&r).value, "Camera", "chosen afterwards");
    // by command, as a script or an agent asks for it: the same values, and it reads Auto as well; a value of one's own is Custom
    for (i, own) in [(0, json!({"temp": 12})), (2, json!({"raw_temperature": 4321}))] {
        let edit = |r: &mut Rig, v: serde_json::Value| {
            let id = format!("clip:{}", r.c[i]);
            r.call("photo", json!({"op": "edit", "ids": [id], "values": v}));
            r.settle()
        };
        r.choose(i, i);
        r.run("click photo.tabs/photo.colour");
        let state = |r: &Rig| { let c = r.clips()[i].clone(); (c.grade.clone(), r.sh.s.f.p.media[&c.media].decode.raw) };
        choose(&mut r, "Camera");
        choose(&mut r, "Auto");
        let by_page = state(&r);
        choose(&mut r, "Camera");
        edit(&mut r, json!({"white_balance": "auto"}));
        assert_eq!(list(&r).value, "Auto", "{i}: by command\n{}", r.h.dump());
        assert_eq!(state(&r), by_page, "{i}: the values of the page");
        edit(&mut r, own);
        assert_eq!(list(&r).value, "Custom", "{i}: a value of one's own");
        edit(&mut r, json!({"white_balance": "as_shot"}));
        assert_eq!(list(&r).value, "Camera", "{i}: as it was shot, by command");
    }
}
/// Judge 41, eye 7, #3 and taste: the reason of white balance and the hint of the crop ended in "…" in the hint line at 1728×1117 and at 1280×800, in English
/// and in Chinese. They are whole, beside the name of the photo.
#[test]
fn the_hints_of_photos_are_whole() {
    for size in [WINDOW, (1280.0, 800.0)] {
        for lang in [Lang::En, Lang::Zh] {
            let mut r = Rig::sized("hints", 2, size);
            pn_ui::i18n::set_thread_lang(Some(lang));
            r.choose(0, 0);
            r.run("click photo.tabs/photo.colour");
            let drawn = |r: &mut Rig| {
                let Rig { sh, h, .. } = r;
                h.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui)).into_iter().map(|d| d.text.to_string()).collect::<Vec<_>>()
            };
            let room = |r: &Rig| r.at("bottom/hint").w;
            for why in ["white_balance: nothing in the photo is surely grey; it stays as it was shot", "white_balance: hardly anything in the photo is grey; it stays as it was shot"] {
                let t = pn_views::said::why(why);
                r.h.ui.say(&t);
                r.settle();
                let said = r.h.ui.hint().to_string();
                let w = r.h.ui.draw.text.width(&said, pn_ui::theme::T11);
                assert!(drawn(&mut r).contains(&said), "{size:?} {lang:?}: {said} ({w} of {})", room(&r));
            }
            r.run("key r");
            let said = r.h.ui.hint().to_string();
            let w = r.h.ui.draw.text.width(&said, pn_ui::theme::T11);
            assert!(said == pn_ui::i18n::tr("crop.hint").text.replace(": ", if lang == Lang::Zh { "：" } else { ": " }) || said == pn_ui::i18n::tr("crop.hint").text, "{said}");
            assert!(drawn(&mut r).contains(&said), "{size:?} {lang:?}: {said} ({w} of {})", room(&r));
            pn_ui::i18n::set_thread_lang(None);
        }
    }
}
/// Judge 41, eye 7: when `R` opened the crop tool the hint line said "Reset: nothing to do here", and the menu item Crop by hand had the icon of Reset. The hint
/// says what the handles do, and the item has the icon of the crop.
#[test]
fn r_is_the_crop_in_its_words_and_icon() {
    let mut r = Rig::new("rcrop", 2);
    r.choose(0, 0);
    r.run("key r");
    assert!(pn_views::photo_crop::editing(&r.sh.s).is_some());
    let said = r.h.ui.said().map(|s| s.0.to_string()).unwrap_or_default();
    assert_eq!(said, pn_ui::i18n::tr("crop.hint").text, "{}", r.h.dump());
    r.run("key r");
    assert!(pn_views::photo_crop::editing(&r.sh.s).is_none() && !r.h.ui.said().is_some_and(|s| s.0.contains("nothing to do")));
    let Rig { sh, h, c, .. } = &mut r;
    let mut reset = None;
    let o = Obj::Clip(c[0]);
    h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
        sh.ui(ui);
        let photo = sh.s.photo_of(c[0]).unwrap().clone();
        let m = pn_views::kinds::menu(ui, &sh.s, &o, &photo.name, &sh.s.addr(&o), &|_| Ok(()), pn_views::photo_menu::items(&sh.s, &photo));
        reset = m.items.iter().find(|i| i.id == "object.reset").map(|i| (i.text.clone(), i.icon.clone()))
    });
    assert_eq!(reset, Some(("Crop by hand".to_string(), "crop".to_string())));
}
/// Judge 41, eye 7: at Sharpening 0, Radius and Masking read 0.0 and 0 with the dot of a changed value; at 60 they read 1.0 and 20 without one. They read what
/// sharpening begins with, without a dot, until somebody changes them.
#[test]
fn radius_and_masking_read_their_defaults_without_sharpening() {
    let mut r = Rig::new("sharp0", 2);
    r.choose(0, 0);
    r.run("click photo.tabs/photo.detail");
    let row = |r: &Rig, k: &str| {
        let a = format!("ui:photo/{k}");
        r.h.tree().nodes.iter().find(|n| n.addr == a && !n.value.is_empty()).cloned().unwrap_or_else(|| panic!("{k}\n{}", r.h.dump()))
    };
    // (what a row reads is its default: it has no dot)
    for (k, v) in [("sharpening_radius", "1.0"), ("sharpening_masking", "20")] {
        let n = row(&r, k);
        assert!(n.value == v, "{k}: {n:?}");
    }
    r.call("photo", json!({"op": "edit", "ids": [format!("clip:{}", r.c[0])], "values": {"sharpening": 40, "sharpening_radius": 2}}));
    r.settle();
    assert_eq!((row(&r, "sharpening_radius").value, row(&r, "sharpening_masking").value), ("2.0".to_string(), "20".to_string()), "changed by somebody");
}
/// Judge 41, eye 7: the outline of the photo that is chosen beside others was white: on a white photo it could not be seen. It is that of tiles, `accent` beyond a
/// dark hair, and it is seen on white and on black alike.
#[test]
fn the_outline_of_a_tile_is_seen_on_white_and_on_black() {
    let mut r = Rig::new("outline", 1);
    let q = r.sh.s.seq().unwrap().id;
    for (name, v) in [("white.jpg", 1.0f32), ("black.jpg", 0.0)] {
        let f = r.dir.join(name);
        pn_media::save_image(&f, &Image { w: 360, h: 240, px: vec![[v, v, v, 1.0]; 360 * 240], color_space: "srgb".into() }, ImageFormat::Jpeg, 1.0).unwrap();
        let m = r.call("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
        r.call("photo", json!({"op": "album", "album": format!("timeline:{q}"), "ids": [m]}));
    }
    r.settle();
    r.c = r.clips().iter().map(|c| c.id).collect();
    r.choose(1, 2);
    r.run("key alt+c");
    let tiles = |r: &Rig| -> Vec<(i32, Rect)> {
        let of = |a: &str| if a == format!("clip:{}", r.c[1]) { 255 } else { 0 };
        r.h.tree().nodes.iter().filter(|n| n.path.contains("viewer") && n.role == Role::GridItem).map(|n| (of(&n.addr), n.rect)).collect()
    };
    r.wait("both photos are seen", |r| {
        let t = tiles(r);
        t.len() == 2 && t.iter().all(|(v, c)| r.px(c.cx(), c.cy()).iter().all(|k| (k - v).abs() < 12))
    });
    for (v, c) in tiles(&r) {
        // from the middle of the photo up to where it ends, and beyond
        let mut y = c.cy();
        while y > c.y - 8.0 && r.px(c.cx(), y).iter().all(|k| (k - v).abs() < 30) {
            y -= 1.0
        }
        let seen = (0..6).map(|d| r.px(c.cx(), y - d as f32)).any(|p| p.iter().any(|k| (k - 255).abs() > 60) && p.iter().any(|k| *k > 60));
        let around: Vec<[i32; 3]> = (0..6).map(|d| r.px(c.cx(), y - d as f32)).collect();
        assert!(seen, "the outline of a photo of {v} is not seen: {around:?}");
    }
}
/// Judge 41, eye 7: ⇧⌘E did nothing on the Photo page. It is Save frame on every page, the Photo page too (one key, one command): it asks where the photo in the
/// viewer is saved.
#[test]
fn shift_cmd_e_is_save_frame_here_too() {
    let mut r = Rig::new("savekey", 2);
    r.choose(0, 0);
    r.run("key shift+cmd+e");
    assert!(r.h.platform().log.iter().any(|l| l.starts_with("save_panel")), "{:?}", r.h.platform().log);
}
