//! b-point (C-59), complete: in both languages, over every page and every sort of thing, (a) every place of the window is something when it is pointed at, with a name for people; (b) every
//! menu that a right press opens ends with Ask the assistant…, and where there is none the card is; (c) pointing changes nothing.
mod stops;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::prelude::*;
use pn_views::point::what::{self, Thing};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

const W: f32 = 1440.0;
const H: f32 = 900.0;
struct Rig {
    sh: Shell,
    h: Headless,
    _home: pn_base::Home,
}
impl Rig {
    /// Generated clips, a title, sound with a gate and a compressor, a second track, an effect, a grade with a mask, a marker, a job, a bin, an album with photos.
    fn new(lang: Lang) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        call("timeline", json!({"op": "create", "name": "Main", "rate": "25"}));
        let mut clips = vec![];
        for _ in 0..3 {
            clips.push(call("place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": "2"}, "mode": "append"}))["video"][0].clone());
        }
        call("title", json!({"op": "add", "text": "Title", "at": 0, "dur": "2"}));
        call("track", json!({"op": "add", "kind": "audio"}));
        call("param_set", json!({"target": "track:A1", "values": {"gate_on": true, "comp_on": true}}));
        call("fx", json!({"op": "add", "clips": [clips[0]], "type": "gaussian_blur"}));
        call("grade_node", json!({"op": "add", "clip": clips[0], "kind": "corrector"}));
        call("marker", json!({"op": "add", "at": "1s", "name": "m"}));
        call("media_set", json!({"op": "bin_create", "name": "Day one"}));
        let mut h = Headless::new(W, H, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh: Shell::new(app), h, _home };
        r.sh.s.page = Page::Edit;
        let q = r.sh.s.seq().unwrap().clone();
        r.sh.s.click(Obj::Clip(q.video[0].clips[0].id), None);
        r.settle();
        r
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..6 {
            self.step();
            std::thread::sleep(Duration::from_millis(3));
        }
        let Rig { sh, h, .. } = self;
        h.settle(1.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn page(&mut self, p: Page) {
        self.stop(p, false)
    }
    /// A page, of the film or with an album of photos.
    fn stop(&mut self, p: Page, album: bool) {
        stops::open(&self.sh, &self._home, album);
        self.h.ui.run(&format!("page.{}", p.id()));
        self.settle();
    }
    fn subjects(&self) -> Vec<(&'static str, Option<Obj>)> {
        stops::subjects(&self.sh)
    }
    fn choose(&mut self, o: &Option<Obj>) {
        match o {
            Some(o) => self.sh.s.click(o.clone(), None),
            None => {
                self.sh.s.sel.clear();
                self.sh.s.sub.clear()
            }
        }
        self.settle()
    }
    /// What is at these places, all of it.
    fn all_at(&mut self, places: &[Vec2]) -> Vec<Vec<Thing>> {
        let mut out = vec![];
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
            sh.ui(ui);
            out = places.iter().map(|p| what::at(&sh.s, ui, *p, None)).collect()
        });
        out
    }
    fn close(&mut self) {
        for _ in 0..6 {
            if !self.h.ui.any_popup() && !self.sh.s.win.point.open {
                return;
            }
            self.h.key("escape");
            self.step();
            self.step()
        }
    }
    fn press(&mut self, at: Vec2, b: MouseButton) {
        self.h.mouse_move(at.x, at.y);
        self.step();
        self.h.event(Event::MouseDown { pos: at, button: b, clicks: 1 });
        self.step();
        self.h.event(Event::MouseUp { pos: at, button: b });
        self.step();
        self.step()
    }
    /// The rows of the menu that is open, as they stand.
    fn menu(&self) -> Vec<String> {
        self.h.tree().nodes.iter().filter(|n| n.role == Role::MenuItem).map(|n| n.path.rsplit('/').next().unwrap().to_string()).collect()
    }
    /// Everything that pointing must not change.
    fn state(&self) -> Value {
        let mut v = pn_views::host::state(&self.sh.s, &self.h.ui);
        for k in ["pointed", "hint", "preview"] {
            v.as_object_mut().unwrap().remove(k);
        }
        let d = &self.sh.s.app.engine.doc;
        json!({"window": v, "history": d.position().0, "rev": d.revision(), "sub": format!("{:?}", self.sh.s.sub.to_vec()), "persist": self.h.ui.persist.save()})
    }
}
/// Ids that are for programs: keys of the tables, commands.
fn ids() -> BTreeSet<String> {
    let mut s: BTreeSet<String> = pn_views::registry::CMDS.iter().map(|c| c.id.to_string()).collect();
    s.extend(pn_views::strings::tables().iter().flat_map(|t| t.iter().map(|e| e.0.to_string())));
    s
}
/// Why this is no name for people.
fn wrong(t: &Thing, ids: &BTreeSet<String>) -> Option<&'static str> {
    let n = t.name.trim();
    let id = |s: &str| !s.contains(' ') && s.is_ascii() && (s.contains('_') || s.contains('/') || s.contains("::")) && s.chars().next().is_some_and(|c| c.is_ascii_lowercase());
    match () {
        _ if n.is_empty() => Some("it has no name"),
        _ if t.kind.trim().is_empty() => Some("it has no kind"),
        _ if ids.contains(n) || ids.contains(&t.kind) => Some("its name is an id"),
        _ if id(n) && !n.contains("http") => Some("its name looks like an id"),
        // (a node is called by its number in the line of what is worked on)
        _ if t.path.contains("/path/") => None,
        _ if n.len() > 1 && n.parse::<f64>().is_ok() && t.addr.is_empty() && t.command.is_empty() && t.kind != pn_ui::i18n::tr("point.text").text => Some("its name is a number"),
        _ => None,
    }
}
fn grid(step: f32) -> Vec<Vec2> {
    let mut v = vec![];
    let mut y = 3.0;
    while y < H {
        let mut x = 3.0;
        while x < W {
            v.push(vec2(x, y));
            x += step
        }
        y += step
    }
    v
}
/// (a) Every place, on every page, with everything chosen in turn, in both languages; and where something floats over the page.
#[test]
fn every_place_is_something() {
    let ids = ids();
    let (mut bad, mut seen, mut silent): (BTreeMap<String, &str>, BTreeMap<String, usize>, BTreeSet<String>) = Default::default();
    let mut places = 0;
    let mut weak: BTreeSet<String> = BTreeSet::new();
    for lang in [Lang::En, Lang::Zh] {
        let mut r = Rig::new(lang);
        let points = grid(13.0);
        let mut look = |r: &mut Rig, of: &str| {
            // (in the middle of everything that there is, too)
            let mids: Vec<Vec2> = r.h.tree().nodes.iter().filter(|n| n.visible.w > 3.0 && n.visible.h > 3.0 && n.win == pn_ui::core::WindowId::MAIN).map(|n| n.visible.center()).filter(|p| p.x >= 0.0 && p.x < W && p.y >= 0.0 && p.y < H).collect();
            let all: Vec<Vec2> = points.iter().copied().chain(mids).collect();
            for (p, v) in all.iter().zip(r.all_at(&all)) {
                places += 1;
                if v.is_empty() {
                    bad.insert(format!("{lang:?} {of} {p:?}"), "nothing is there");
                }
                for t in &v {
                    *seen.entry(format!("{:?} {:?}", t.sort, t.role)).or_default() += 1;
                    if let Some(why) = wrong(t, &ids) {
                        bad.insert(format!("{lang:?} {of} {} '{}' ({})", t.path, t.name, t.kind), why);
                    }
                    if lang == Lang::Zh && t.kind.is_ascii() && !matches!(t.kind.as_str(), "LUT") {
                        bad.insert(format!("{of} {} '{}' ({})", t.path, t.name, t.kind), "its kind is no Chinese");
                    }
                }
                // the last is the page, and each is at least as much as the one before it
                assert!(v.last().is_none_or(|t| t.rect.w >= W - 1.0), "{of} {p:?}: {:?}", v.last());
            }
            // what the card says of the smallest
            let firsts = r.all_at(&all);
            let Rig { sh, h, .. } = r;
            let _ = h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
                sh.ui(ui);
                for t in firsts.iter().filter_map(|v| v.first()) {
                    let told = what::tell(&sh.s, ui, t);
                    if lang == Lang::En && told.does.starts_with("In ") && told.does.contains(": ") {
                        let k: String = t.path.split_once('/').map_or(t.path.as_str(), |x| x.1).chars().map(|c| if c.is_ascii_digit() { '#' } else { c }).collect();
                        weak.insert(format!("{k} '{}' {:?}", t.name, t.role));
                    }
                    if told.does.is_empty() && told.value.is_empty() && told.off.is_empty() && told.how.is_empty() {
                        silent.insert(format!("{of} {} '{}' ({})", t.path, t.name, t.kind));
                    }
                }
            });
        };
        for (page, album) in stops::stops() {
            r.stop(page, album);
            for (what, o) in r.subjects() {
                if page == Page::Edit || what == "a clip" || page == Page::Audio && what == "a sound track" || what == "nothing" {
                    r.choose(&o);
                    look(&mut r, &format!("{} {what}", stops::name(page, album)))
                }
            }
        }
        // the column, the palette, popovers, a menu, a message, a question
        r.page(Page::Edit);
        let q = r.sh.s.seq().unwrap().clone();
        r.choose(&Some(Obj::Clip(q.video[0].clips[0].id)));
        r.h.ui.run("panel.assistant");
        r.settle();
        look(&mut r, "the column");
        r.h.ui.run("panel.assistant");
        r.settle();
        for id in ["app.palette", "agent.panel", "pipeline.show"] {
            r.h.ui.run(id);
            r.settle();
            look(&mut r, id);
            r.close()
        }
        let at = r.h.tree().nodes.iter().find(|n| n.path == "top/panels").unwrap().center();
        r.press(at, MouseButton::Left);
        look(&mut r, "a menu");
        r.close();
        let Rig { sh, h, .. } = &mut r;
        sh.s.refused(&mut h.ui, "edit", None, "nothing is selected");
        r.settle();
        look(&mut r, "a message");
        r.close()
    }
    println!("{places} places, {} sorts: {seen:?}", seen.len());
    println!("{} say only what their panel is for: {weak:#?}", weak.len());
    println!("{} of them say nothing more than their name: {silent:#?}", silent.len());
    assert!(bad.is_empty(), "{} things:\n{}", bad.len(), bad.iter().take(60).map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join("\n"));
    assert!(places > 30_000 && seen.len() > 30, "{places} places, {} sorts", seen.len());
    pn_ui::i18n::set_thread_lang(None)
}
/// (b) Every menu of a right press, on whatever there is, and on empty places.
#[test]
fn every_menu_ends_with_it() {
    let mut r = Rig::new(Lang::En);
    let (mut none, mut not_last, mut twice) = (vec![], vec![], vec![]);
    let (mut menus, mut cards) = (0, 0);
    let mut tried: BTreeSet<String> = BTreeSet::new();
    for (page, album) in stops::stops() {
        r.stop(page, album);
        let of: Vec<_> = r.subjects().into_iter().filter(|x| x.0 == "a clip" || page == Page::Edit || page == Page::Audio && x.0 == "a sound track").collect();
        for (what, o) in of {
            r.choose(&o);
            let mut places: Vec<(String, Vec2)> = vec![];
            for n in r.h.tree().nodes.iter().filter(|n| n.win == pn_ui::core::WindowId::MAIN && n.visible.w > 4.0 && n.visible.h > 4.0 && n.visible.r() <= W) {
                let kind: String = format!("{} {}", stops::name(page, album), n.path.chars().map(|c| if c.is_ascii_digit() { '#' } else { c }).collect::<String>());
                places.push((kind, n.visible.center()))
            }
            // (and empty places: the same for all that is chosen)
            places.extend(grid(97.0).into_iter().map(|p| (format!("{} at {p:?}", stops::name(page, album)), p)));
            for (kind, p) in places {
                if !tried.insert(kind.clone()) {
                    continue;
                }
                let (rev, sel) = (r.sh.s.app.engine.doc.revision(), r.sh.s.sel.to_vec());
                r.press(p, MouseButton::Right);
                let m = r.menu();
                let card = r.sh.s.win.point.open;
                match m.iter().filter(|x| *x == "assistant.ask").count() {
                    0 if m.is_empty() && card => cards += 1,
                    0 => none.push(format!("{what}: {kind} {m:?}")),
                    1 if m.last().is_some_and(|x| x == "assistant.ask") && !card => menus += 1,
                    1 => not_last.push(format!("{what}: {kind} card {card} {m:?}")),
                    _ => twice.push(format!("{what}: {kind} {m:?}")),
                }
                assert_eq!(r.sh.s.app.engine.doc.revision(), rev, "{kind}");
                r.close();
                if r.sh.s.sel.to_vec() != sel || r.sh.s.page != page {
                    r.sh.s.page = page;
                    r.choose(&o)
                }
            }
        }
    }
    println!("{menus} menus end with it, {cards} places opened the card");
    assert!(none.is_empty(), "{} have neither:\n{}", none.len(), none.join("\n"));
    assert!(not_last.is_empty() && twice.is_empty(), "{not_last:#?} {twice:#?}");
    assert!(menus > 500 && cards > 10, "{menus} menus, {cards} cards");
    pn_ui::i18n::set_thread_lang(None)
}
/// (c) Pointing at one of every sort of widget on every page: the card is there, and nothing is otherwise. With the keys, and what was pressed is let go elsewhere, too.
#[test]
fn pointing_changes_nothing() {
    for lang in [Lang::En, Lang::Zh] {
        let mut r = Rig::new(lang);
        let mut roles: BTreeSet<String> = BTreeSet::new();
        for (page, album) in stops::stops() {
            r.stop(page, album);
            let mut kinds: BTreeMap<String, (String, Vec2)> = BTreeMap::new();
            for n in r.h.tree().nodes.iter().filter(|n| n.win == pn_ui::core::WindowId::MAIN && n.visible.w > 4.0 && n.visible.h > 4.0 && n.visible.r() <= W && n.visible.b() <= H) {
                let panel = n.path.split('/').nth(1).unwrap_or("").to_string();
                kinds.entry(format!("{:?} {panel}", n.role)).or_insert((n.path.clone(), n.visible.center()));
                roles.insert(format!("{:?}", n.role));
            }
            let before = r.state();
            // held, over all of them
            r.h.event(Event::Mods(Mods::ALT | Mods::CMD));
            r.step();
            for (kind, (path, p)) in &kinds {
                // (under the card of the one before nothing is pointed at)
                r.sh.s.win.point.close();
                r.h.mouse_move(p.x - 6.0, p.y);
                r.step();
                r.h.mouse_move(p.x, p.y);
                for _ in 0..3 {
                    let Rig { sh, h, .. } = &mut r;
                    h.step(0.1, &mut |ui: &mut Ui| sh.ui(ui))
                }
                r.step();
                assert!(r.h.ui.pointing(), "{lang:?} {page:?} {kind}");
                assert!(r.h.tree().nodes.iter().any(|n| n.path == "point/here"), "{lang:?} {page:?} {kind} {path}: nothing is framed");
                // (twice, quickly: no double-click either)
                for clicks in [1, 2] {
                    r.h.event(Event::MouseDown { pos: *p, button: MouseButton::Left, clicks });
                    r.step();
                    r.h.mouse_up(p.x, p.y);
                    r.step()
                }
                r.step();
                assert!(r.sh.s.win.point.open, "{lang:?} {page:?} {kind} {path}: no card");
                assert!(!r.sh.s.win.point.picks.is_empty());
                let now = r.state();
                assert_eq!(now, before, "{lang:?} {page:?} {kind} {path}");
            }
            r.h.event(Event::Mods(Mods::NONE));
            r.step();
            assert!(!r.h.ui.pointing());
            r.close();
            r.h.mouse_move(720.0, 2.0);
            r.settle();
            assert_eq!(r.state(), before, "{lang:?} {page:?}, and afterwards");
        }
        assert!(roles.len() > 20, "{roles:?}")
    }
    pn_ui::i18n::set_thread_lang(None)
}
/// Every command has its sentence, and no sentence is for something that is not there.
#[test]
fn the_table_is_whole() {
    let keys = what::keys();
    let mut missing = vec![];
    for c in pn_views::registry::CMDS {
        if what::sentence(&format!("cmd.{}", c.id)).is_none() {
            missing.push(c.id)
        }
    }
    assert!(missing.is_empty(), "no sentence for {missing:?}");
    let known: BTreeSet<&str> = pn_views::registry::CMDS.iter().map(|c| c.id).chain(pn_ui::core::grammar::CMDS.iter().map(|c| c.id)).chain(pn_views::verbs::view::HIDDEN.iter().map(|c| c.id)).collect();
    let mut gone = vec![];
    for k in &keys {
        let Some(id) = k.strip_prefix("cmd.") else { continue };
        let there = id.strip_suffix('*').map_or(known.contains(id), |p| known.iter().any(|c| c.starts_with(p)));
        if !there {
            gone.push(*k)
        }
    }
    assert!(gone.is_empty(), "for nothing: {gone:?}");
    for l in include_str!("../src/point/known.tsv").lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let c: Vec<&str> = l.split('\t').collect();
        assert!(c.len() == 3 && c.iter().all(|x| !x.trim().is_empty() && x.trim() == *x), "{l:?}");
        assert!(c[1].is_ascii() || c[1].chars().all(|x| !('\u{4e00}'..='\u{9fff}').contains(&x)), "{l}");
        assert!(c[2].chars().any(|x| ('\u{4e00}'..='\u{9fff}').contains(&x)) && c[2].ends_with('。') && c[1].ends_with('.'), "{l}");
        assert!(c[1].len() <= 180 && c[2].chars().count() <= 90, "too long: {l}");
    }
}
