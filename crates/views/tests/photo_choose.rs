//! Choosing among many photos on the Photo page: beside each other, sets by dragging, smart albums, a card before it is copied, how a photo looks elsewhere, paper.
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
struct Rig {
    sh: Shell,
    h: Headless,
    dir: PathBuf,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn jpeg(f: &std::path::Path, i: usize) {
    let px = (0..120 * 80u32).map(|k| [0.2 + 0.005 * (k % 120) as f32, 0.3 + 0.005 * (k / 120) as f32, 0.1 + 0.05 * i as f32, 1.0]).collect();
    pn_media::save_image(f, &Image { w: 120, h: 80, px, color_space: "srgb".into() }, ImageFormat::Jpeg, 1.0).unwrap();
}
impl Rig {
    /// An album "A" of so many photos.
    fn new(name: &str, n: usize) -> Rig {
        pn_ui::i18n::set_lang(pn_ui::prelude::Lang::En);
        let dir = std::env::temp_dir().join(format!("pn-choose-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Project { name: "T".into(), ..Default::default() };
        let mut ids = vec![];
        for i in 0..n {
            let f = dir.join(format!("DSC_{i:04}.jpg"));
            jpeg(&f, i);
            ids.push(format!("media:{}", p.add_media(pn_engine::import::item(&f).unwrap())))
        }
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.app.call(&pn_commands::Ctx::none(), "photo", json!({"op": "album", "name": "A", "ids": ids})).unwrap();
        let q = sh.s.app.engine.doc.snapshot().sequences.values().find(|q| q.album).unwrap().id;
        sh.s.app.call(&pn_commands::Ctx::none(), "timeline", json!({"op": "activate", "timeline": format!("timeline:{q}")})).unwrap();
        sh.s.page = Page::Photo;
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, dir };
        r.settle();
        r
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
    /// Until something that is done in the background is there.
    fn wait(&mut self, what: &str, f: impl Fn(&mut Rig) -> bool) {
        for _ in 0..600 {
            if f(self) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
            self.settle()
        }
        panic!("{what}\n{}", self.h.dump())
    }
    fn p(&self) -> ProjectRef {
        self.sh.s.app.engine.doc.snapshot()
    }
    fn clips(&self, album: &str) -> Vec<Arc<Clip>> {
        self.p().sequences.values().find(|q| q.album && q.name == album).map(|q| q.video[0].clips.clone()).unwrap_or_default()
    }
    fn call(&self, tool: &str, v: Value) -> Value {
        self.sh.s.app.call(&pn_commands::Ctx::none(), tool, v.clone()).unwrap_or_else(|e| panic!("{v}: {e:#}")).json
    }
    fn select(&mut self, v: &[Num]) {
        self.sh.s.sel.set(v.iter().map(|c| Obj::Clip(*c)));
        self.sh.s.sel.lead = v.last().map(|c| Obj::Clip(*c));
        self.sh.s.sub.clear();
        self.sh.s.hold();
        self.settle();
    }
    fn texts(&mut self) -> Vec<String> {
        let Rig { sh, h, .. } = self;
        h.texts_drawn(&mut |ui: &mut Ui| sh.ui(ui)).into_iter().map(|d| d.text.to_string()).collect()
    }
    fn one(&self) -> Num {
        self.sh.s.target_clip().map_or(0, |c| c.id)
    }
    fn path(&self, what: &str) -> String {
        self.h.dump().lines().find(|l| l.contains(what)).unwrap_or_else(|| panic!("{what}\n{}", self.h.dump())).split_whitespace().next().unwrap().to_string()
    }
    /// What an agent does with the interface, and what it is told.
    fn agent(&mut self, script: &str) -> Result<Value, String> {
        let app = self.sh.s.app.clone();
        *app.ui.write() = Some(self.sh.host.clone());
        pn_views::prefs::install(&app);
        let mut p = self.sh.s.prefs.clone();
        p.agent_rights = 1;
        self.sh.s.set_prefs(p);
        let desk = self.sh.s.agent.clone();
        desk.set_rights(1);
        pn_views::agent::install(&app, &desk);
        let mut paint = pn_ui::render::Renderer::new().unwrap();
        let (a, v) = (app.clone(), json!({"op": "script", "value": format!("{script}\nwait 0.2")}));
        let call = std::thread::spawn(move || a.call(&pn_commands::Ctx { actor: "agent:test", ..pn_commands::Ctx::none() }, "ui_control", v).map(|o| o.json).map_err(|e| format!("{e:#}")));
        let t0 = std::time::Instant::now();
        while !call.is_finished() {
            assert!(t0.elapsed() < std::time::Duration::from_secs(60), "no answer");
            let host = self.sh.host.clone();
            for e in host.replay(&mut self.h.ui) {
                self.h.event(e);
            }
            let Rig { sh, h, .. } = self;
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            host.after(&mut self.h.ui, &mut paint);
            std::thread::sleep(std::time::Duration::from_millis(2))
        }
        // (what an agent did counts as its own for a moment)
        std::thread::sleep(std::time::Duration::from_millis(450));
        self.settle();
        *app.ui.write() = None;
        call.join().unwrap()
    }
    fn group(&self, c: &[Num]) {
        self.call("grade_group", json!({"op": "add", "clips": c.iter().map(|c| format!("clip:{c}")).collect::<Vec<_>>(), "timeline": "A"}));
    }
}
#[test]
fn photos_beside_each_other() {
    let mut r = Rig::new("beside", 8);
    let c: Vec<Num> = r.clips("A").iter().map(|c| c.id).collect();
    r.group(&c[2..7]);
    r.settle();
    r.select(&[c[3]]);
    r.run("key alt+c");
    assert_eq!(r.sh.s.viewer.beside, c[2..7], "the set of the one that is looked at");
    // a star goes on to the next, and taking it away does not
    r.run("key 4");
    assert_eq!((r.one(), r.p().media[&r.clips("A")[3].media].rating), (c[4], 4));
    r.run("key left\nkey 4");
    assert_eq!((r.one(), r.p().media[&r.clips("A")[3].media].rating), (c[3], 0));
    // rejected it is none of them any more
    r.run("key d");
    assert_eq!((r.one(), r.sh.s.viewer.beside.len(), r.clips("A")[3].enabled), (c[4], 4, false));
    r.run("key right\nkey right\nkey right");
    assert_eq!(r.one(), c[6], "the arrows stay among them");
    // the last one that is rejected: the one before it
    r.run("key d");
    assert_eq!((r.one(), r.sh.s.viewer.beside.len()), (c[5], 3));
    // those that are chosen, in their order
    r.run("key alt+c");
    r.select(&[c[7], c[0]]);
    r.run("key alt+c");
    assert_eq!(r.sh.s.viewer.beside, [c[0], c[7]]);
    r.run(&format!("dblclick {}", r.path(&format!("clip:{}", c[7]))));
    assert_eq!((r.one(), r.sh.s.viewer.tiles), (c[7], Default::default()), "one by itself");
}
/// Three chosen beside each other (eye 6, 2): → goes from the one that is looked at to the next of them, and what is pressed then is for that one.
#[test]
fn the_arrow_goes_on_from_the_one_that_is_looked_at() {
    let mut r = Rig::new("beside-three", 6);
    let c: Vec<Num> = r.clips("A").iter().map(|c| c.id).collect();
    r.settle();
    // (the first is pressed, the third with shift: the first is looked at)
    r.select(&[c[1]]);
    r.sh.s.look_at(c[1]);
    r.select(&[c[1], c[2], c[3]]);
    r.run("key alt+c");
    assert_eq!(r.sh.s.viewer.beside, c[1..4]);
    let seen = r.sh.s.target_clip().unwrap().id;
    let at = c.iter().position(|x| *x == seen).unwrap();
    assert_eq!(at, 1, "looked at");
    r.run("key right");
    assert_eq!((r.one(), r.sh.s.viewer.beside.len()), (c[at + 1], 3), "the next one, and the three stay");
    r.run("key d");
    let off: Vec<bool> = r.clips("A").iter().map(|x| !x.enabled).collect();
    assert_eq!((off[at], off[at + 1]), (false, true), "D is for the one that is looked at now");
}
#[test]
fn photos_are_dragged_into_a_set() {
    let mut r = Rig::new("drag", 6);
    let c: Vec<Num> = r.clips("A").iter().map(|c| c.id).collect();
    r.group(&c[..2]);
    r.settle();
    let at = |r: &Rig, i: usize| r.h.tree().nodes.iter().find(|n| n.path.contains("shots") && n.addr == format!("clip:{}", c[i])).unwrap_or_else(|| panic!("{}", r.h.dump())).path.clone();
    let groups = |r: &Rig| r.clips("A").iter().map(|c| c.group).collect::<Vec<_>>();
    let (a, b) = (at(&r, 4), at(&r, 1));
    // what will happen is said before it does
    r.run(&format!("press {a}\nhover {b}"));
    assert!(r.texts().iter().any(|t| t.contains("Into the group of 2")), "{:?}", r.texts());
    assert_eq!(groups(&r)[4], 0);
    r.run("release");
    let g = groups(&r);
    assert!(g[4] == g[0] && g[0] != 0 && g[2] == 0, "{g:?}");
    r.run("key cmd+z");
    assert_eq!(groups(&r)[4], 0, "one step");
    // two that are in none become one
    let (a, b) = (at(&r, 2), at(&r, 3));
    r.run(&format!("dragto {a} -> {b}"));
    let g = groups(&r);
    assert!(g[2] == g[3] && g[2] != 0 && g[2] != g[0], "{g:?}");
    // into the photo in the viewer: out of it
    r.run(&format!("dragto {} -> viewer/program", at(&r, 0)));
    assert_eq!(groups(&r)[0], 0);
}
#[test]
fn smart_albums_look_in_all_albums() {
    let mut r = Rig::new("smart", 5);
    let m: Vec<String> = r.clips("A").iter().map(|c| format!("media:{}", c.media)).collect();
    r.call("photo", json!({"op": "album", "name": "B", "ids": m[3..]}));
    r.call("photo", json!({"op": "album", "album": "A", "ids": m[4..], "take_out": true}));
    r.call("photo", json!({"op": "tag", "ids": [m[0], m[3], m[4]], "rating": 5}));
    r.call("media_set", json!({"op": "bin_create", "name": "Best", "query": "kind:still rating:>=4"}));
    r.settle();
    let row = r.path("\"Best\"");
    assert!(r.texts().iter().any(|t| t == "3"), "its number: {:?}", r.texts());
    r.run(&format!("click {row}"));
    let seen = |r: &Rig| r.h.tree().nodes.iter().filter(|n| n.addr.starts_with("clip:") && n.role == Role::GridItem).count();
    assert_eq!(seen(&r), 3, "{}", r.h.dump());
    // one of another album is looked at in its album
    let b = r.clips("B")[1].id;
    r.run(&format!("dblclick {}", r.path(&format!("clip:{b}"))));
    assert_eq!((r.one(), r.sh.s.seq().unwrap().name.as_str()), (b, "B"));
    r.run(&format!("click {}", r.path("treeitem \"B\"")));
    assert_eq!(seen(&r), 2, "{}", r.h.dump());
}
#[test]
fn a_card_is_seen_before_it_is_copied() {
    let mut r = Rig::new("card", 2);
    let card = r.dir.join("CARD/DCIM/100NIKON");
    std::fs::create_dir_all(&card).unwrap();
    (10..14).for_each(|i| jpeg(&card.join(format!("DSC_{i:04}.jpg")), i));
    std::fs::copy(r.dir.join("DSC_0000.jpg"), card.join("DSC_0009.jpg")).unwrap();
    let dir = r.dir.join("CARD");
    let Rig { sh, h, .. } = &mut r;
    let mut first = true;
    h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
        if std::mem::take(&mut first) {
            pn_views::photo_card::open(ui, &sh.s, dir.clone())
        }
        sh.ui(ui)
    });
    r.sh.s.media.copy_to = r.dir.join("copies");
    r.wait("its photos", |r| r.h.dump().contains("\"Copy 4 photos\""));
    assert!(r.texts().iter().any(|t| t.contains("5 photos, 4 of them new")), "{:?}", r.texts());
    // the first new one is looked at: stars, the next one, left out
    r.run("key 5\nkey right\nkey d");
    assert!(r.h.dump().contains("\"Copy 3 photos\""), "{}", r.h.dump());
    let before = r.p().media.len();
    r.run(&format!("click {}", r.path("\"Copy 3 photos\"")));
    r.wait("they are an album", |r| r.clips("CARD").len() == 3);
    assert_eq!((r.p().media.len(), r.p().media[&r.clips("CARD")[0].media].rating), (before + 3, 5));
    r.wait("it is open", |r| r.sh.s.seq().is_some_and(|q| q.name == "CARD"));
}
#[test]
fn a_photo_as_it_will_be_elsewhere() {
    let mut r = Rig::new("proof", 2);
    let c = r.clips("A")[0].id;
    r.select(&[c]);
    let out = |r: &Rig| r.sh.s.app.engine.playback.view().output.clone();
    assert_eq!(out(&r), None);
    r.run("command viewer.proof");
    assert!(r.sh.s.viewer.proofed, "{:?}", r.sh.s.viewer.tiles);
    assert_eq!(out(&r).as_deref(), Some("srgb"), "{:?} {}", r.sh.s.viewer.tiles, r.h.dump());
    assert!(r.h.dump().contains("Soft proof · sRGB"));
    // what is lost is looked for where it is
    r.run("key alt+6");
    assert_eq!(out(&r).as_deref(), Some("rec2020"));
    r.run("key alt+6");
    // beside others there is none, and the badge says none
    r.run("key alt+c");
    assert!(out(&r).is_none() && !r.h.dump().contains("Soft proof · "));
    r.run("key alt+c");
    r.run(&format!("click {}", r.path("Soft proof · sRGB")));
    assert_eq!(out(&r), None);
}
/// The panel of the system comes when a person pressed Print, once, and never for an agent.
#[test]
fn photos_are_printed_by_a_person() {
    let _home = pn_base::Home::new();
    let mut r = Rig::new("print", 3);
    let c = r.clips("A")[0].id;
    r.select(&[c]);
    let asked = |r: &mut Rig| r.h.platform().log.iter().filter(|l| l.starts_with("print ")).count();
    r.run("key cmd+p");
    assert!(r.texts().iter().any(|t| t == "1 photo · one page"), "{:?}", r.texts());
    let go = r.path("\"Print…\"");
    // an agent that may operate the interface presses it: it is told, nothing is made that would come to the printer later, and the settings stay open
    let said = r.agent(&format!("click {go}"));
    assert!(said.as_ref().is_err_and(|e| e.contains("the person at this Mac prints")), "{said:?}");
    let made: Vec<String> = r.sh.s.tasks.list().iter().map(|t| t.name().to_string()).collect();
    assert!(made.is_empty() && r.h.dump().contains("\"Print…\""), "{made:?}");
    assert_eq!(asked(&mut r), 0);
    r.run(&format!("click {}", r.path("\"All 3\"")));
    r.run(&format!("click {go}"));
    r.wait("the printer is asked", |r| r.h.platform().log.iter().any(|l| l.starts_with("print ")));
    r.settle();
    assert_eq!(asked(&mut r), 1);
}
/// The first page is seen with its photos on it, as they are developed. (Seen by somebody: grey boxes.)
#[test]
fn the_first_page_shows_its_photos() {
    let mut r = Rig::new("page", 2);
    let c = r.clips("A")[0].id;
    r.select(&[c]);
    r.run("key cmd+p");
    let middle = |r: &mut Rig| {
        let page = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/page")).unwrap_or_else(|| panic!("{}", r.h.dump())).rect;
        let i = (page.cy() as usize * 1728 + page.cx() as usize) * 4;
        let px = r.h.pixels().unwrap();
        [px[i], px[i + 1], px[i + 2]].map(i32::from)
    };
    r.wait("the photo is on the page", |r| { let [a, _, b] = middle(r); (a - b).abs() > 40 });
    // in black and white it is so here too
    r.call("photo", json!({"op": "edit", "ids": [format!("clip:{c}")], "values": {"black_and_white": 100}}));
    r.settle();
    r.wait("what was done to it is seen there", |r| { let [a, _, b] = middle(r); (a - b).abs() < 12 });
}
/// Held while it is painted, D takes away, also when it is let go before the stroke ends; tapped it is the key that it always is.
#[test]
fn d_held_takes_away() {
    let mut r = Rig::new("brush", 2);
    let c = r.clips("A")[0].id;
    r.select(&[c]);
    let at = r.h.tree().find("viewer/program").unwrap_or_else(|| panic!("{}", r.h.dump())).rect;
    let place = move |x: f32, y: f32| format!("{} {}", at.x + at.w * x, at.y + at.h * y);
    r.run("click inspector/parts/part.new");
    r.run("click inspector/parts/popup/brush");
    r.run(&format!("down {}\nmouse {}\nup {}", place(0.4, 0.4), place(0.5, 0.4), place(0.5, 0.4)));
    let n = r.sh.s.target_node().unwrap();
    let strokes = |r: &Rig| r.sh.s.node(n.0, n.1).unwrap().windows[0].paint.iter().map(|p| p.erase).collect::<Vec<_>>();
    assert_eq!(strokes(&r), [false]);
    r.run(&format!("keydown d\ndown {}\nmouse {}\nkeyup d\nmouse {}\nup {}", place(0.4, 0.5), place(0.5, 0.5), place(0.55, 0.5), place(0.55, 0.5)));
    assert_eq!(strokes(&r), [false, true]);
    let on = |r: &Rig| (r.sh.s.node(n.0, n.1).unwrap().enabled, r.clips("A")[0].enabled);
    assert_eq!(on(&r), (true, true), "the key was held, not tapped");
    r.sh.s.set_sub(Obj::Node(n.0, n.1));
    r.settle();
    r.run("key d");
    assert_eq!(on(&r), (false, true), "the part, off and on: {:?} {:?}", r.sh.s.subjects(), r.texts());
}
/// A pen paints a part as hard as it is pressed (ui-touch); a mouse and a finger paint with all of the brush.
#[test]
fn a_pen_paints_as_hard_as_it_is_pressed() {
    let mut r = Rig::new("pen", 2);
    let c = r.clips("A")[0].id;
    r.select(&[c]);
    r.run("click inspector/parts/part.new");
    r.run("click inspector/parts/popup/brush");
    r.run("touch viewer/program pen 120 0 0.2 1");
    let n = r.sh.s.target_node().unwrap();
    let last = |r: &Rig| r.sh.s.node(n.0, n.1).unwrap().windows[0].paint.last().cloned().unwrap();
    let p = last(&r);
    assert!(p.press.len() == p.points.len() && p.points.len() > 5, "{p:?}");
    assert!(p.press[0] < 0.4 && *p.press.last().unwrap() > 0.9 && p.press.windows(2).all(|w| w[1] >= w[0]), "{:?}", p.press);
    r.run("touch viewer/program drag 100 30");
    assert!(last(&r).press.is_empty() && last(&r).points != p.points, "{:?}", last(&r));
}
/// A photo that differs from its set has a dot, and a press on it gives it back; its versions stand in Info and are taken with a press; dust stands out when it is asked for.
#[test]
fn what_was_done_to_a_photo_is_seen() {
    let mut r = Rig::new("seen", 3);
    let c: Vec<Num> = r.clips("A").iter().map(|c| c.id).collect();
    r.group(&c[..2]);
    r.settle();
    r.select(&[c[0]]);
    assert!(!r.h.dump().contains("It differs from its group"));
    r.call("photo", json!({"op": "edit", "ids": [format!("clip:{}", c[0])], "alone": true, "values": {"exposure": 1.5}}));
    r.settle();
    assert!(pn_commands::tools::photo_copy::differs(&r.p(), &r.clips("A")[0]));
    r.run(&format!("click {}", r.path("It differs from its group")));
    assert!(!pn_commands::tools::photo_copy::differs(&r.p(), &r.clips("A")[0]) && r.clips("A")[0].group != 0);
    // versions, of a photo in no set
    r.select(&[c[2]]);
    r.run("click photo.tabs/photo.info");
    r.run("command version.new");
    let versions = |r: &Rig| pn_commands::tools::color::versions_of(&r.p(), &r.clips("A")[2]).iter().map(|v| v.current).collect::<Vec<_>>();
    assert_eq!(versions(&r), [false, true]);
    r.run("hover inspector/info/version.0");
    assert!(r.sh.s.preview.is_some() && versions(&r) == [false, true], "it is seen while the pointer is on it");
    r.run("click inspector/info/version.0");
    assert_eq!(versions(&r), [true, false], "{}", r.h.dump());
    r.run("click photo.tabs/photo.repair");
    assert!(r.sh.s.preview.is_none());
    r.run(&format!("click {}", r.path("\"Show spots\"")));
    assert_eq!(r.sh.s.preview.as_deref(), Some("Show spots"));
    assert!(r.clips("A")[2].fx.is_empty(), "the photo stays as it is");
}
