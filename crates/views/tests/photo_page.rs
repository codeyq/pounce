//! The Photo page as somebody sees it: rows of a mask on the edges of all others, a gradient with ends to take hold of, menus that say what stays, nothing of film.
use pn_base::*;
use pn_commands::{App, Ctx, id_of};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::path::PathBuf;

type Id = pn_base::Id;
struct Rig {
    sh: Shell,
    h: Headless,
    c: Vec<Id>,
    dir: PathBuf,
}
impl Drop for Rig {
    fn drop(&mut self) {
        for i in 0..self.c.len() {
            let _ = std::fs::remove_file(self.dir.join(format!("{i}.png")));
        }
        let _ = std::fs::remove_dir(&self.dir);
    }
}
impl Rig {
    /// An album of three photos, the second one upright; the first is looked at.
    fn new(name: &str, w: f32, h: f32) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(pn_ui::prelude::Lang::En));
        let dir = std::env::temp_dir().join(format!("pn-photo-page-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let files: Vec<PathBuf> = [(240u32, 160u32), (160, 240), (240, 160)].iter().enumerate().map(|(i, (w, h))| {
            let f = dir.join(format!("{i}.png"));
            let px = (0..w * h).map(|k| { let v = 0.4 + 0.1 * (k % w) as f32 / *w as f32; [v, v, v, 1.0] }).collect();
            pn_media::save_image(&f, &pn_media::Image { w: *w, h: *h, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
            f
        }).collect();
        let mut sh = Shell::new(App::new(Engine::with(Document::new(Project { name: "T".into(), ..Default::default() }))));
        sh.s.page = Page::Photo;
        let mut h = Headless::new(w, h, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, c: vec![], dir };
        r.settle();
        let ids: Vec<Value> = r.call("media_import", json!({"paths": files}))["imported"].as_array().unwrap().iter().map(|m| m["id"].clone()).collect();
        let o = r.call("photo", json!({"op": "album", "name": "Real", "ids": ids}));
        r.c = o["added"].as_array().unwrap().iter().map(|c| id_of(&c["clip"]).unwrap()).collect();
        r.call("timeline", json!({"op": "activate", "timeline": o["album"]}));
        r.settle();
        r.look(0);
        r
    }
    fn call(&self, tool: &str, a: Value) -> Value {
        self.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..4 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
        h.settle(0.5, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", self.h.dump());
        }
        self.settle();
    }
    /// A photo is pressed in the strip.
    fn look(&mut self, i: usize) {
        self.sh.s.reach(self.c[i]);
        self.settle();
    }
    /// A mask of the first photo, chosen by its chip.
    fn mask(&mut self, part: &str, points: Value) -> Id {
        let o = self.call("photo", json!({"op": "mask", "ids": [format!("clip:{}", self.c[0])], "part": part, "points": points, "soft": 0.1, "values": {"exposure": -1}}));
        let n: Id = o["mask"].as_str().unwrap().rsplit('/').next().unwrap().parse().unwrap();
        self.settle();
        self.run(&format!("click inspector/parts/part.{n}"));
        n
    }
    fn rect(&self, ends: &str) -> Option<Rect> {
        self.h.tree().nodes.iter().find(|n| n.path.ends_with(ends)).map(|n| n.rect)
    }
    fn at(&self, ends: &str) -> Rect {
        self.rect(ends).unwrap_or_else(|| panic!("{ends}\n{}", self.h.dump()))
    }
    fn node(&self, n: Id) -> Option<Node> {
        self.sh.s.node(self.c[0], n).cloned()
    }
    fn exposure(&self, n: Id) -> f32 {
        self.node(n).unwrap().params.f(schemas::node(), schemas::np::EXPOSURE, Time::ZERO)
    }
}
/// The sliders of a mask stand under each other and over those of the tab; every mask is seen as long as there is room for it; and the curve is seen whole.
#[test]
fn a_mask_stands_on_the_edges_of_the_column() {
    for (w, h) in [(1728.0, 1117.0), (1280.0, 800.0)] {
        let mut r = Rig::new(&format!("edges{w}"), w, h);
        r.mask("radial", json!([[0.3, 0.3], [0.5, 0.5]]));
        r.mask("linear", json!([[0.5, 0.3], [0.5, 0.6]]));
        let d = r.h.dump();
        let sliders: Vec<(String, Rect)> = r.h.tree().nodes.iter().filter(|n| n.path.contains("inspector") && n.path.ends_with("slider")).map(|n| (n.path.clone(), n.rect)).collect();
        assert!(sliders.iter().filter(|s| s.0.contains("parts/")).count() == 2 && sliders.len() > 6, "{w}: {sliders:?}\n{d}");
        let (x, e) = (sliders[0].1.x, sliders[0].1.r());
        assert!(sliders.iter().all(|s| (s.1.x - x).abs() < 1.5 && (s.1.r() - e).abs() < 1.5), "{w}: {sliders:#?}");
        assert!(r.rect("parts/part.more").is_none(), "{w}: a mask is hidden where there is room for it\n{d}");
        let (curve, column) = (r.h.tree().nodes.iter().filter(|n| n.path.contains("inspector/") && n.path.contains("curves/")).map(|n| n.rect.b()).fold(0.0, f32::max), r.at("inspector/panel"));
        assert!(curve > 0.0 && curve <= column.b() + 0.5, "{w}: the curve ends at {curve}, the column at {}\n{d}", column.b());
    }
}
/// A chosen gradient has handles at both ends and at its middle. Its only piece is the mask: what takes that away takes the mask, never its place alone.
#[test]
fn a_gradient_is_taken_hold_of() {
    let mut r = Rig::new("hold", 1728.0, 1117.0);
    let n = r.mask("linear", json!([[0.5, 0.3], [0.5, 0.6]]));
    let soft = |r: &Rig| r.node(n).unwrap().windows[0].params.get(schemas::window(), schemas::window().find("softness").unwrap(), Time::ZERO);
    let was = soft(&r);
    for k in ["softA", "softB", "center"] {
        r.at(&format!("/{k}"));
    }
    let b = r.at("/softB");
    r.run(&format!("mouse {} {}\ndown {} {}\nmouse {} {}\nmouse {} {}\nup {} {}", b.cx(), b.cy(), b.cx(), b.cy(), b.cx(), b.cy() + 10.0, b.cx(), b.cy() + 60.0, b.cx(), b.cy() + 60.0));
    assert!(soft(&r)[0] > was[0] + 0.01, "{was:?} {:?}", soft(&r));
    let id = r.node(n).unwrap().windows[0].id;
    r.sh.s.set_sub(Obj::Window(r.c[0], n, id));
    r.settle();
    r.run("key d");
    assert!(r.node(n).is_some_and(|n| !n.enabled && !n.windows[0].disabled), "D is of the mask");
    r.run("key d");
    r.run("key backspace");
    assert!(r.node(n).is_none(), "its settings are on the whole photo: {:?}", r.node(n));
}
/// The menu of a photo says what stays, once, and has no number for a name. No single key takes the edit away: `R` is the crop tool (judge 41, eye 6), ⌥⌘R goes
/// back to the camera's picture.
#[test]
fn the_menu_of_a_photo_says_what_it_takes_back() {
    let mut r = Rig::new("menu", 1728.0, 1117.0);
    let cell = r.h.tree().nodes.iter().find(|n| n.path.contains("shots/") && n.addr == format!("clip:{}", r.c[0])).unwrap().path.clone();
    r.run(&format!("rclick {cell}"));
    let menu: Vec<String> = r.h.tree().nodes.iter().filter(|n| n.path.contains("popup") || n.path.contains("menu")).map(|n| format!("{} {}", n.label, n.value)).collect();
    let at = |t: &str| menu.iter().position(|l| l.trim().starts_with(t));
    let (all, some) = (at("Back to the camera's picture"), at("Reset some settings"));
    assert!(all.is_some() && some.is_some_and(|s| s == all.unwrap() + 1), "{menu:#?}");
    assert!(menu.iter().all(|l| l.trim() != "Reset" && !l.contains("clip:")), "{menu:#?}");
    r.run("key escape");
    // its title is its name, without the number that agents have for it
    let Rig { sh, h, c, .. } = &mut r;
    let mut title = None;
    let o = Obj::Clip(c[0]);
    h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
        sh.ui(ui);
        let photo = sh.s.photo_of(c[0]).unwrap().clone();
        let m = pn_views::kinds::menu(ui, &sh.s, &o, &photo.name, &sh.s.addr(&o), &|_| Ok(()), pn_views::photo_menu::items(&sh.s, &photo));
        title = m.items.first().map(|i| format!("{} {} {}", i.id, i.text, i.note))
    });
    assert_eq!(title.as_deref().map(str::trim), Some("Photo 0.png"));
    r.run("click photo.tabs/photo.light");
    r.run("dblclick inspector/photo/exposure/value\nkey cmd+a\ntype 1\nkey enter");
    let first = r.sh.s.target_node().unwrap().1;
    assert_eq!(r.exposure(first), 1.0);
    r.look(0);
    r.run(&format!("click {cell}\nkey r"));
    assert_eq!(r.exposure(first), 1.0, "R took the edit away");
    assert!(pn_views::photo_crop::editing(&r.sh.s).is_some(), "R is the crop tool\n{}", r.h.dump());
    r.run("key r");
    assert!(pn_views::photo_crop::editing(&r.sh.s).is_none());
    r.run(&format!("click {cell}\nkey alt+cmd+r"));
    assert!(r.sh.s.node(r.c[0], first).is_none_or(|n| n.params.f(schemas::node(), schemas::np::EXPOSURE, Time::ZERO) == 0.0));
    let said = r.sh.s.app.engine.doc.history().last().map(|h| h.label.clone()).unwrap_or_default();
    assert!(said.starts_with("Back to the camera's picture"), "{said}");
}
/// What is of film is not there: no playhead beside a photo, no dropped frames, no way from footage to a picture, no name of a track.
#[test]
fn nothing_of_film_is_on_the_photo_page() {
    let mut r = Rig::new("film", 1728.0, 1117.0);
    let d = r.h.dump();
    for film in ["bottom/dropped", "top/pipeline", "top/resolution"] {
        assert!(r.rect(film).is_none(), "{film}\n{d}");
    }
    assert!(!r.h.tree().nodes.iter().any(|n| n.path.contains("viewer") && n.path.ends_with("/version")), "{d}");
    // the photo that is looked at follows no playhead: nothing yellow stands beside it
    assert!(!r.sh.s.held && !r.sh.s.sel.is_empty());
    let cell = r.h.tree().nodes.iter().find(|n| n.path.contains("shots/") && n.addr == format!("clip:{}", r.c[0])).unwrap().rect;
    let px = r.h.pixels().unwrap();
    let at = |x: i32, y: i32| { let i = (y as usize * 1728 + x as usize) * 4; [px[i] as i32, px[i + 1] as i32, px[i + 2] as i32] };
    let y = (cell.y + (cell.h - 16.0) * 0.5) as i32;
    for x in cell.x as i32 - 7..cell.x as i32 - 2 {
        let [a, b, c] = at(x, y);
        assert!((a - c).abs() < 24 && (b - c).abs() < 24, "{x} {y}: {a} {b} {c}");
    }
}
/// With less room than for all of its stars a photo says how many it has.
#[test]
fn an_upright_photo_says_how_many_stars_it_has() {
    let mut r = Rig::new("stars", 1280.0, 800.0);
    let clip = format!("clip:{}", r.c[1]);
    let mut seen = vec![];
    for n in [3, 4, 5] {
        r.call("photo", json!({"op": "tag", "ids": [clip], "rating": n, "color": "green"}));
        r.settle();
        let b = r.h.tree().nodes.iter().find(|n| n.path.contains("shots/") && n.addr == clip).unwrap().rect;
        let px = r.h.pixels().unwrap();
        let line: Vec<u8> = (b.b() as usize - 14..b.b() as usize).flat_map(|y| px[(y * 1280 + b.x as usize) * 4..(y * 1280 + b.r() as usize) * 4].to_vec()).collect();
        seen.push((n, line))
    }
    for (i, a) in seen.iter().enumerate() {
        for b in &seen[i + 1..] {
            assert!(a.1 != b.1, "{} stars look as {} do", a.0, b.0)
        }
    }
}
/// Sharpening is what was changed: how it works is as it always begins.
#[test]
fn only_what_was_moved_is_marked() {
    let mut r = Rig::new("sharp", 1728.0, 1117.0);
    r.run("click photo.tabs/photo.detail");
    r.run("dblclick inspector/photo/sharpening/value\nkey cmd+a\ntype 56\nkey enter");
    let marked = |r: &Rig, k: &str| r.rect(&format!("inspector/photo/{k}/modified")).is_some();
    r.at("inspector/photo/sharpening_radius/value");
    assert!(marked(&r, "sharpening"), "{}", r.h.dump());
    assert!(!marked(&r, "sharpening_radius") && !marked(&r, "sharpening_masking"), "{}", r.h.dump());
    r.run("dblclick inspector/photo/sharpening_masking/value\nkey cmd+a\ntype 50\nkey enter");
    assert!(marked(&r, "sharpening_masking"), "{}", r.h.dump());
    // what is found is said as what is done
    r.run("click photo.tabs/photo.repair");
    let found: Vec<String> = r.h.tree().nodes.iter().filter(|n| ["repair.find_dust", "repair.find_eyes", "repair.people"].iter().any(|k| n.path.ends_with(k))).map(|n| n.label.clone()).collect();
    assert!(found.len() == 3 && found.iter().all(|f| f.starts_with("Find ")), "{found:?}");
}
/// Looks for photos are looks: what makes a picture of footage is none.
#[test]
fn looks_of_photos_begin_with_looks() {
    let mut r = Rig::new("looks", 1728.0, 1117.0);
    let m = r.sh.s.target_clip().unwrap().media;
    r.sh.s.app.engine.doc.edit("log", "", |p| {
        p.media_mut(m)?.color_space_override = "slog3-sgamut3cine".into();
        Ok(())
    }).unwrap();
    r.settle();
    let tab = r.h.tree().nodes.iter().find(|n| n.label == "Looks").unwrap().path.clone();
    r.run(&format!("click {tab}"));
    let luts = |r: &Rig| -> Vec<String> { r.h.tree().nodes.iter().filter(|n| n.addr.starts_with("lut:")).map(|n| n.addr.to_string()).collect() };
    let v = luts(&r);
    assert!(v.len() > 5, "{v:?}\n{}", r.h.dump());
    assert!(!v[0].contains("_to_rec709") && v[0].contains("clean_cinema"), "{v:?}");
}
/// What is done to a photo by its menu and by keys is done to the photo, whichever part of it was changed last. Settings that go back or come from another photo are of this
/// photo alone where that is lit.
#[test]
fn keys_and_menus_mean_the_photo() {
    let mut r = Rig::new("means", 1728.0, 1117.0);
    let n = r.mask("linear", json!([[0.5, 0.3], [0.5, 0.6]]));
    let cell = r.h.tree().nodes.iter().find(|x| x.path.contains("shots/") && x.addr == format!("clip:{}", r.c[0])).unwrap().path.clone();
    let has = |r: &Rig, t: &str| r.h.tree().nodes.iter().any(|n| n.label == t);
    r.run(&format!("rclick {cell}"));
    assert!(has(&r, "Reject") && !has(&r, "Disable"), "{}", r.h.dump());
    r.run("key escape");
    r.run("click inspector/parts/part.whole");
    r.run("key d");
    let on = |r: &Rig| r.sh.s.app.project().active().unwrap().clip(r.c[0]).unwrap().enabled;
    assert!(!on(&r) && r.node(n).is_some_and(|n| n.enabled), "D rejects the photo");
    r.run("key d");
    assert!(on(&r));
    // a set of two, the first one by itself
    r.call("grade_group", json!({"op": "add", "clips": [format!("clip:{}", r.c[0]), format!("clip:{}", r.c[2])], "name": "G", "timeline": "Real"}));
    r.call("photo", json!({"op": "edit", "ids": [format!("clip:{}", r.c[0])], "values": {"clarity": 40}}));
    r.call("photo", json!({"op": "edit", "ids": [format!("clip:{}", r.c[1])], "alone": true, "values": {"clarity": 70}}));
    r.settle();
    r.look(2);
    r.run("click parts/part.who/alone");
    r.run("key ;");
    let of = |r: &Rig| {
        let p = r.sh.s.app.project();
        let c = p.active().unwrap().clip(r.c[2]).unwrap().clone();
        let set = p.groups.iter().find(|g| g.id == c.group).map_or(0.0, |g| pn_commands::tools::photo_effects::value(&g.fx, "clarity"));
        (pn_commands::tools::photo_effects::value(&c.fx, "clarity"), set)
    };
    assert_eq!(of(&r), (70.0, 40.0), "its set is as it was");
}
/// Wherever photos are exported from, how they are written is seen first, and what takes some settings back says so.
#[test]
fn sheets_say_what_they_do() {
    let mut r = Rig::new("sheets", 1728.0, 1117.0);
    let has = |r: &Rig, t: &str| r.h.tree().nodes.iter().any(|n| n.label == t);
    r.run("command photo.export");
    assert!(has(&r, "Render this photo…") && has(&r, "Preset"), "{}", r.h.dump());
    r.run("key escape");
    r.run("command clip.removeAttributes");
    assert!(has(&r, "Reset some settings") && !has(&r, "Remove attributes"), "{}", r.h.dump());
}
/// Photos beside each other that are dragged at 100 % stay at 100 %: a press alone goes back to all of them.
#[test]
fn photos_beside_each_other_are_dragged() {
    let mut r = Rig::new("beside", 1728.0, 1117.0);
    r.sh.s.sel.set([0, 2].map(|i| Obj::Clip(r.c[i])));
    r.sh.s.hold();
    r.settle();
    r.run("command viewer.tiles");
    r.sh.s.reach(r.c[0]);
    r.settle();
    let tile = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.contains("viewer/") && n.addr == format!("clip:{}", r.c[0])).unwrap_or_else(|| panic!("{}", r.h.dump())).rect;
    let zoom = |r: &Rig| r.h.tree().nodes.iter().find(|n| n.path.ends_with("viewer/zoom")).unwrap_or_else(|| panic!("{}", r.h.dump())).value.clone();
    let (b, fits) = (tile(&r), zoom(&r));
    let (x, y) = (b.cx(), b.cy());
    r.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}"));
    let near = zoom(&r);
    assert_ne!(near, fits);
    r.run(&format!("mouse {x} {y}\ndown {x} {y}\nmouse {} {y}\nmouse {} {y}\nup {} {y}", x - 20.0, x - 60.0, x - 60.0));
    assert_eq!(zoom(&r), near, "a drag moves them");
    r.run(&format!("mouse {x} {y}\ndown {x} {y}\nup {x} {y}"));
    assert_eq!(zoom(&r), fits);
}
/// Beside each other a photo has its name right below itself, also where it is smaller than its cell.
#[test]
fn a_name_stands_below_its_photo() {
    let mut r = Rig::new("names", 1280.0, 800.0);
    r.sh.s.sel.set(r.c.iter().map(|c| Obj::Clip(*c)));
    r.sh.s.hold();
    r.settle();
    r.run("command viewer.tiles");
    let cells: Vec<Rect> = r.c.iter().map(|c| r.h.tree().nodes.iter().find(|n| n.path.contains("viewer/") && n.addr == format!("clip:{c}")).unwrap_or_else(|| panic!("{}", r.h.dump())).rect).collect();
    let Rig { sh, h, .. } = &mut r;
    let texts = h.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui));
    for (i, cell) in cells.iter().enumerate() {
        let k = if i == 1 { 1.0 / 1.5 } else { 1.5f32 };
        let (w, high) = (cell.w.min(cell.h * k), cell.h.min(cell.w / k));
        let (x, y) = (cell.cx() - w * 0.5, cell.cy() + high * 0.5);
        let name = texts.iter().find(|t| t.text.starts_with(&format!("{i}")) && cell.y < t.rect.y && t.rect.x >= cell.x - 2.0 && t.rect.x < cell.r() && t.rect.y < cell.b() + 24.0).unwrap_or_else(|| panic!("{i}: {:?}", texts.iter().map(|t| (&t.text, t.rect)).collect::<Vec<_>>()));
        assert!((name.rect.x - x).abs() < 3.0 && name.rect.y > y && name.rect.y < y + 18.0, "{i}: {:?} below a photo that begins at {x} and ends at {y}", name.rect);
    }
}
/// A clip that nobody named is called what it is, also in a project that has the older spelling.
#[test]
fn an_older_name_is_known() {
    let c = Clip { generator: "solid".into(), name: "Solid Color".into(), ..Default::default() };
    pn_ui::i18n::set_thread_lang(Some(pn_ui::prelude::Lang::Zh));
    assert_eq!(pn_views::objects::clip_name(&c), "纯色");
    pn_ui::i18n::set_thread_lang(None);
}
/// English has one spelling on the page, and what begins a row begins where all rows do.
#[test]
fn it_is_colour_everywhere() {
    let mut r = Rig::new("colour", 1728.0, 1117.0);
    r.call("photo", json!({"op": "repair", "ids": [format!("clip:{}", r.c[0])], "how": "clone", "points": [[0.4, 0.5]], "source": [0.8, 0.2], "radius": 0.1}));
    let mut bad = vec![];
    for t in ["light", "colour", "detail", "frame", "repair", "info"] {
        r.run(&format!("click photo.tabs/photo.{t}"));
        bad.extend(r.h.tree().nodes.iter().flat_map(|n| [n.label.clone(), n.value.clone()]).filter(|x| x.contains("Color") || x.contains("color ")));
        if t == "repair" {
            assert_eq!(r.at("spot.1").x, r.at("inspector/parts/part.whole").x, "{}", r.h.dump())
        }
    }
    // and so have the names of everything that has settings
    let all = schemas::VIDEO_FX.iter().chain(schemas::GENERATORS.iter()).chain(schemas::TRANSITIONS.iter());
    bad.extend(all.flat_map(|s| std::iter::once(s.en).chain(s.defs.iter().map(|d| d.en))).chain(schemas::node().defs.iter().map(|d| d.en)).filter(|n| n.contains("Color") && *n != "OpenColorIO").map(str::to_string));
    let kinds: Vec<_> = pn_model::comp_kinds::all().iter().filter_map(|k| pn_model::comp_kinds::kind(k)).collect();
    bad.extend(kinds.iter().flat_map(|k| std::iter::once(k.en).chain(k.schema.defs.iter().map(|d| d.en))).filter(|n| n.contains("Color") && *n != "OpenColorIO").map(str::to_string));
    assert!(bad.is_empty(), "{bad:?}");
}
