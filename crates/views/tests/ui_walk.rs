//! The whole window walked through: what every control is called, whom the keyboard reaches, which panel shows what is chosen, whose menu opens (ui-shell,
//! ui-input, ui-accessibility).
mod stops;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::prelude::*;
use pn_views::layout::{self, PanelId};
use pn_views::{Obj, PAGES, Page, Shell};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

struct Rig {
    sh: Shell,
    h: Headless,
    paint: pn_ui::render::Renderer,
    _home: pn_base::Home,
}
impl Rig {
    /// Generated clips, a title, sound, a second track, an effect, a grade, markers.
    fn new(lang: Lang) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
        call("timeline", json!({"op": "create", "name": "Main", "rate": "25"}));
        let mut clips = vec![];
        for _ in 0..3 {
            clips.push(call("place", json!({"source": {"kind": "generator", "generator": pn_model::schemas::GENERATORS[0].id, "duration": "2"}, "mode": "append"}))["video"][0].clone());
        }
        call("title", json!({"op": "add", "text": "Title", "at": 0, "dur": "2"}));
        call("track", json!({"op": "add", "kind": "audio"}));
        call("fx", json!({"op": "add", "clips": [clips[0]], "type": "gaussian_blur"}));
        call("grade_node", json!({"op": "add", "clip": clips[0], "kind": "corrector"}));
        call("marker", json!({"op": "add", "at": "1s", "name": "m"}));
        let mut h = Headless::new(W as f32, H as f32, 1.0);
        h.platform().inset = 84.0;
        h.ui.opts.full_keyboard = Some(true);
        let mut r = Rig { sh: Shell::new(app), h, paint: pn_ui::render::Renderer::new().unwrap(), _home };
        r.sh.s.page = Page::Edit;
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
            std::thread::sleep(Duration::from_millis(4));
        }
        {
            let Rig { sh, h, .. } = self;
            h.settle(2.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
        // (a picture that is still a draft says so with a mark, which is a control: how fast it comes is of the machine)
        let pb = self.sh.s.app.engine.playback.clone();
        let came = || pb.settled() && pb.current().is_none_or(|x| x.complete);
        let t = std::time::Instant::now();
        if came() {
            return;
        }
        while !came() && t.elapsed().as_secs() < 20 {
            std::thread::sleep(Duration::from_millis(4));
            self.step();
        }
        let Rig { sh, h, .. } = self;
        h.settle(2.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}");
        }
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
    fn clip(&self, i: usize) -> u64 {
        stops::here(&self.sh).video[0].clips[i].id
    }
    fn subjects(&self) -> Vec<(&'static str, Option<Obj>)> {
        stops::subjects(&self.sh)
    }
    /// Every section of the inspector is open.
    fn open(&mut self) {
        for _ in 0..3 {
            for k in pn_views::inspector::grid::known(&mut self.h.ui) {
                self.h.ui.persist.set_bool(&format!("section/{k}"), true);
            }
            self.step();
        }
    }
    fn picture(&mut self) -> Picture {
        let opts = pn_ui::render::FrameOpts { clear: self.h.ui.theme.bg_app, wide: false, headroom: 1.0, time: 0.0 };
        let (px, _) = self.paint.render_rgba8(&mut self.h.ui.draw, W, H, &opts).unwrap();
        let a = self.h.ui.theme.accent;
        Picture { px, accent: [a.r, a.g, a.b] }
    }
    fn choose(&mut self, o: &Option<Obj>) {
        match o {
            Some(o) => self.sh.s.click(o.clone(), None),
            None => {
                self.sh.s.sel.clear();
                self.sh.s.sub.clear()
            }
        }
        self.settle();
    }
}
const W: u32 = 1728;
const H: u32 = 1117;
struct Picture {
    px: Vec<u8>,
    accent: [f32; 3],
}
impl Picture {
    fn is(&self, x: f32, y: f32) -> bool {
        let (x, y) = (x.clamp(0.0, W as f32 - 1.0) as usize, y.clamp(0.0, H as f32 - 1.0) as usize);
        let p = &self.px[(y * W as usize + x) * 4..][..3];
        self.accent.iter().zip(p).all(|(a, b)| (a * 255.0 - *b as f32).abs() < 40.0)
    }
    /// Is a slit (2.5 x 12) of the accent about this point?
    fn accent(&self, x: f32, y: f32) -> bool {
        (-4..=4).any(|dx| {
            let (x, y) = ((x as i32 + dx).clamp(0, W as i32 - 1) as usize, (y as i32).clamp(0, H as i32 - 1) as usize);
            let p = &self.px[(y * W as usize + x) * 4..][..3];
            self.accent.iter().zip(p).all(|(a, b)| (a * 255.0 - *b as f32).abs() < 40.0)
        })
    }
}
/// What a hand or a key acts on.
fn acts(r: Role) -> bool {
    use Role::*;
    matches!(
        r,
        Button | Toggle | Checkbox | Radio | Switch | Slider | Knob | Fader | Field | TextArea | Number | Timecode | Dropdown | MenuItem | Tab | Row | TreeItem | GridItem | Splitter | Color | Wheel | Curve
    )
}
/// (ui-accessibility) Nothing that acts is without a name, whatever page and whatever is chosen, in both languages; in Chinese it is Chinese, as far as it is
/// the program's word; a picture alone has a name all the same, and what cannot be used says why.
#[test]
fn every_control_has_a_name() {
    let mut bad: BTreeSet<String> = BTreeSet::new();
    let mut seen: BTreeMap<Role2, usize> = BTreeMap::new();
    let mut names: BTreeMap<String, [BTreeSet<String>; 7]> = BTreeMap::new();
    for lang in Lang::ALL {
        let mut r = Rig::new(lang);
        for (page, album) in stops::stops() {
            r.stop(page, album);
            for (what, o) in r.subjects() {
                r.choose(&o);
                r.open();
                for n in r.h.tree().nodes.iter().filter(|n| acts(n.role) && n.rect.w > 0.0 && n.rect.h > 0.0) {
                    *seen.entry(Role2(format!("{:?}", n.role))).or_default() += 1;
                    let at = format!("{} {:?}", n.path, n.role);
                    let name = n.label.trim();
                    if name.is_empty() && n.value.trim().is_empty() {
                        bad.insert(format!("{at}: no name ({what})"));
                    }
                    if n.icon_only && name.is_empty() {
                        bad.insert(format!("{at}: a picture without a name"));
                    }
                    names.entry(n.path.clone()).or_default()[lang as usize].insert(name.to_string());
                    // an id is no name
                    if name.contains('_') && name.chars().all(|c| c.is_ascii_lowercase() || c == '_') {
                        bad.insert(format!("{at}: '{name}' is an id"));
                    }
                    if n.flags.has(Flags::UNAVAILABLE) && n.reason.trim().is_empty() && !matches!(n.role, Role::Row | Role::GridItem) {
                        bad.insert(format!("{at}: '{name}' cannot be used and does not say why"));
                    }
                }
            }
        }
    }
    // what is said in both languages with the same words: names that somebody gave (disks and folders are the Mac's), the name of a language, its own name
    let word = |x: &str| x.split(|c: char| !c.is_ascii_alphabetic()).any(|w| w.len() > 3 && w.chars().skip(1).all(|c| c.is_ascii_lowercase()));
    // (in Spanish, French and German a word of one or two may be the same: Timeline, Clip, Audio; a sentence is not)
    let sentence = |x: &str| x.split(|c: char| !c.is_ascii_alphabetic()).filter(|w| w.len() >= 3 && w.chars().skip(1).all(|c| c.is_ascii_lowercase())).count() >= 3;
    for (path, all) in names.iter().filter(|n| !n.0.starts_with("media/locations/") && !n.0.starts_with("media/files/")) {
        let en = &all[Lang::En as usize];
        for l in Lang::ALL.into_iter().skip(1) {
            let latin = matches!(l, Lang::Es | Lang::Fr | Lang::De);
            for x in all[l as usize].iter().filter(|x| en.contains(*x) && word(x) && (!latin || sentence(x)) && !["English", "Pounce", "Main", "Title", "Untitled", "Solid Colour"].contains(&x.as_str())) {
                bad.insert(format!("{path}: '{x}' in {} too", l.code()));
            }
        }
    }
    assert!(seen.len() >= 12 && seen.values().sum::<usize>() > 5000, "{:?}", seen.iter().map(|(r, n)| format!("{} {n}", r.0)).collect::<Vec<_>>());
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.iter().take(80).cloned().collect::<Vec<_>>().join("\n"));
}
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Role2(String);
/// (ui-shell) With full keyboard access Tab goes through every panel of every page and comes back to where it began; each control is reached once on the way,
/// the one that has the keyboard shows it, and Shift-Tab is the same way back.
#[test]
fn tab_goes_through_every_panel() {
    let mut r = Rig::new(Lang::En);
    let mut bad = vec![];
    let mut panels = 0;
    for (page, album) in stops::stops() {
        r.stop(page, album);
        let o = Some(Obj::Clip(r.clip(0)));
        r.choose(&o);
        r.run("key escape");
        let focused = |r: &Rig| -> Option<String> { r.h.tree().nodes.iter().filter(|n| n.flags.has(Flags::FOCUSED)).map(|n| n.path.clone()).max_by_key(|p| p.len()) };
        let mut way: Vec<String> = vec![];
        for _ in 0..1500 {
            r.run("key tab");
            let Some(p) = focused(&r) else {
                bad.push(format!("{}: after {:?} nothing has the keyboard", page.id(), way.last()));
                break;
            };
            if way.first() == Some(&p) {
                break;
            }
            if way.contains(&p) {
                bad.push(format!("{}: {p} comes twice", page.id()));
                break;
            }
            way.push(p);
        }
        // every panel that has something to act on
        let nodes = r.h.tree().nodes.clone();
        for panel in nodes.iter().filter(|n| n.role == Role::Panel && n.visible.w > 0.0 && n.visible.h > 0.0) {
            let root = panel.path.trim_end_matches("/panel");
            let inside = |p: &str| p.strip_prefix(root).is_some_and(|x| x.starts_with('/'));
            let fields = nodes.iter().any(|n| inside(&n.path) && matches!(n.role, Role::Button | Role::Toggle | Role::Slider | Role::Dropdown | Role::Field | Role::Number) && !n.flags.has(Flags::UNAVAILABLE) && n.visible.w > 0.0);
            panels += fields as usize;
            if fields && !way.iter().any(|p| inside(p)) {
                bad.push(format!("{}: Tab never reaches the panel {} ({} stops)", page.id(), panel.path, way.len()));
            }
        }
        // the way back
        let mut back = vec![];
        for _ in 0..way.len().min(40) {
            r.run("key shift+tab");
            back.extend(focused(&r));
        }
        let want: Vec<String> = way.iter().rev().take(back.len()).cloned().collect();
        if back != want {
            bad.push(format!("{}: Shift-Tab is another way: {:?} {:?}", page.id(), back.first(), want.first()));
        }
        r.run("key escape");
    }
    assert!(panels > 12, "{panels}");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// (ui-shell) Every panel is shown and hidden from the keyboard alone: by its key, and by its name in the palette.
#[test]
fn every_panel_is_opened_from_the_keyboard() {
    let mut r = Rig::new(Lang::En);
    // (what this version holds back is offered nowhere: b_web_window.rs)
    for p in layout::COMMANDS.into_iter().filter(|p| p.offered()) {
        let mut n = 0;
        for page in PAGES {
            r.page(page);
            if layout::reason(page, p).is_some() || r.h.ui.cmds.reason(p.command()).is_some() {
                continue;
            }
            n += 1;
            let shown = |r: &Rig| layout::shown(&r.h.ui, page, p);
            let was = shown(&r);
            let name = r.h.ui.cmds.label(p.command()).to_string();
            // by its name
            r.run(&format!("key cmd+k\ntype {name}\nwait 0.2\nkey enter"));
            r.settle();
            assert_ne!(shown(&r), was, "{name} on {}: the palette", page.id());
            // and by its key, where it has one
            match r.h.ui.cmds.shortcut(p.command()) {
                Some(k) => {
                    r.run(&format!("key {}", pn_views::keyboard::key_text(&k)));
                    r.settle();
                    assert_eq!(shown(&r), was, "{name} on {}: its key", page.id());
                }
                None => {
                    assert!(matches!(p, PanelId::Loudness | PanelId::Meters | PanelId::Assemble | PanelId::Extensions), "{name} has no key");
                    r.run(&format!("key cmd+k\ntype {name}\nwait 0.2\nkey enter"));
                    r.settle();
                    assert_eq!(shown(&r), was, "{name} on {}: the palette, again", page.id());
                }
            }
        }
        assert!(n > 0, "no page opens {}", p.id());
    }
}
/// (ui-shell) Panels have no focus of their own (C-20): the slit in a header says which of them shows what is chosen, and it is drawn there and nowhere else.
#[test]
fn the_slit_is_where_the_subject_is() {
    let mut r = Rig::new(Lang::En);
    let (mut marked, mut plain) = (0, 0);
    let mut said: BTreeMap<(&str, &str), Vec<String>> = BTreeMap::new();
    for (page, album) in stops::stops() {
        r.stop(page, album);
        for (what, o) in r.subjects() {
            r.choose(&o);
            let px = r.picture();
            let panels: Vec<Node> = r.h.tree().nodes.iter().filter(|n| n.role == Role::Panel && n.visible.w > 60.0 && n.visible.h > 60.0).cloned().collect();
            for n in &panels {
                // on the tab that is open, where there are tabs (in the panel or above it), else before the name
                let tab = r.h.tree().nodes.iter().find(|t| {
                    let above = (t.rect.b() - n.rect.y).abs() < 3.0 && t.rect.x > n.rect.x - 2.0 && t.rect.x < n.rect.r();
                    t.role == Role::Tab && t.flags.has(Flags::SELECTED) && t.visible.w > 0.0 && (t.path.starts_with(&format!("{}/tabs", n.path)) || above)
                });
                let at = match tab {
                    Some(t) => (t.rect.x + 8.0, t.rect.cy()),
                    None => (n.rect.x + 7.0, n.rect.y + dim::HEADER / 2.0),
                };
                let shows = r.h.ui.shows_subject(n.id);
                let drawn = px.accent(at.0, at.1);
                // the timeline has a header from two open timelines
                let header = tab.is_some() || !n.path.ends_with("/timeline/panel");
                assert_eq!(drawn, shows && header, "{what} on {}: {} shows it: {shows}, has the slit: {drawn}", page.id(), n.path);
                if shows { marked += 1 } else { plain += 1 }
            }
            let shows: Vec<String> = panels.iter().filter(|n| r.h.ui.shows_subject(n.id)).map(|n| n.path.clone()).collect();
            said.insert((stops::name(page, album), what), shows);
        }
    }
    let of = |page: &'static str, what: &'static str| said[&(page, what)].join(" ");
    // where a clip, a track and a marker are shown, and nothing where nothing is chosen
    for what in ["a clip", "a title", "a track", "a marker"] {
        assert!(of("edit", what).contains("timeline"), "{what}: {}", of("edit", what));
    }
    assert!(of("color", "a clip").contains("shots"), "{}", of("color", "a clip"));
    for page in PAGES {
        for what in ["nothing", "the application"] {
            assert!(of(page.id(), what).is_empty(), "{what} on {}: {}", page.id(), of(page.id(), what));
        }
    }
    assert!(marked > 10 && plain > 30, "{marked} marked, {plain} not");
    // two timelines are open: the slit is on the tab of the one that is shown
    r.page(Page::Edit);
    let call = |tool: &str, a: Value| r.sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"));
    call("timeline", json!({"op": "create", "name": "Second", "rate": "25"}));
    call("marker", json!({"op": "add", "at": "0", "name": "there"}));
    r.settle();
    let m = r.sh.s.seq().unwrap().markers[0].id;
    for (o, want) in [(Some(Obj::Marker(m)), true), (None, false)] {
        r.choose(&o);
        let px = r.picture();
        let tabs: Vec<Node> = r.h.tree().nodes.iter().filter(|n| n.role == Role::Tab && n.path.starts_with("edit/timeline/")).cloned().collect();
        assert!(tabs.len() >= 2, "{:?}", tabs.iter().map(|n| &n.path).collect::<Vec<_>>());
        for n in &tabs {
            let on = n.flags.has(Flags::SELECTED);
            assert_eq!(px.accent(n.rect.x + 8.0, n.rect.cy()), on && want, "{}: {o:?}", n.path);
        }
        assert!(tabs.iter().any(|n| n.flags.has(Flags::SELECTED)));
    }
}
/// (ui-input) Right-click is the menu of the thing under the pointer, on every row of every parameter: it says the parameter, resets it and copies its
/// address; nothing is changed by opening it.
#[test]
fn every_parameter_has_its_menu() {
    let mut r = Rig::new(Lang::En);
    let mut bad = vec![];
    let mut n = 0;
    r.page(Page::Edit);
    for (what, o) in r.subjects() {
        r.choose(&o);
        let rows: Vec<(String, String)> = r.h.tree().nodes.iter().filter(|x| x.role == Role::Group && x.reset && !x.addr.is_empty() && x.visible.h > 8.0).map(|x| (x.path.clone(), x.addr.clone())).collect();
        for (path, addr) in rows {
            let before = r.sh.s.app.engine.doc.revision();
            r.run(&format!("rclick {path}"));
            r.settle();
            let items: Vec<(String, String)> = r.h.tree().nodes.iter().filter(|x| x.role == Role::MenuItem).map(|x| (x.command.clone(), x.label.clone())).collect();
            n += 1;
            if !items.iter().any(|i| i.1.contains("Copy address")) || !items.iter().any(|i| i.0.contains("reset") || i.1.contains("Reset")) {
                bad.push(format!("{what}: {addr}: {:?}", items.iter().map(|i| i.1.as_str()).take(6).collect::<Vec<_>>()));
            }
            r.run("key escape");
            r.settle();
            assert_eq!(r.sh.s.app.engine.doc.revision(), before, "{addr}: opening its menu changed something");
        }
    }
    assert!(n > 60, "{n}");
    assert!(bad.is_empty(), "{} of {n}:\n{}", bad.len(), bad.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
}

/// A control: what is pressed, set or typed into. (Rows and cells are objects, the arrows go through them (G-35); edges and scroll bars move no value.)
fn control(n: &Node) -> bool {
    use Role::*;
    matches!(n.role, Button | Toggle | Checkbox | Radio | Switch | Slider | Knob | Fader | Field | TextArea | Number | Timecode | Dropdown | Tab | Color | Wheel)
        && !n.flags.has(Flags::UNAVAILABLE)
        && n.visible.w > 0.0
        && n.visible.h > 0.0
}
impl Rig {
    fn focused(&self) -> Option<String> {
        self.h.tree().nodes.iter().filter(|n| n.flags.has(Flags::FOCUSED)).map(|n| n.path.clone()).max_by_key(|p| p.len())
    }
    /// What has the keyboard shows it (2.5), and is in view.
    #[track_caller]
    fn ring(&mut self, p: &str) {
        self.settle();
        let Some(n) = self.h.tree().find(p).cloned() else { return };
        let px = self.picture();
        let r = n.rect;
        // around it, at most six points away
        let (mut seen, step) = (0, 2);
        for d in -2..=6 {
            let mut line = 0;
            for x in (r.x as i32..r.r() as i32).step_by(step) {
                line += px.is(x as f32, r.y - d as f32) as usize;
            }
            seen = seen.max(line);
        }
        let want = (r.w / step as f32 * 0.5) as usize;
        assert!(seen >= want.max(1), "{p}: no ring at {r:?} ({seen} of {want}); in view: {:?}", n.visible);
    }
    /// Everything that Tab and the arrows come to: the stops, each with what is in it.
    fn walk(&mut self, look: bool) -> Vec<Vec<String>> {
        use Role::*;
        let mut way: Vec<Vec<String>> = vec![];
        for _ in 0..600 {
            self.run("key tab");
            let Some(p) = self.focused() else { panic!("after {:?} nothing has the keyboard", way.last()) };
            if way.iter().any(|s| s.contains(&p)) {
                break;
            }
            let mut stop = vec![p.clone()];
            if look {
                self.ring(&p);
            }
            // the arrows of a field and of what chooses with them are its own
            let own = |r: &Rig, p: &str| r.h.tree().find(p).is_none_or(|n| matches!(n.role, Field | TextArea | Number | Timecode | Group));
            // to the first, then to the last
            for key in ["left", "right"] {
                while !own(self, &p) {
                    let (at, t, rev) = (self.focused(), self.sh.s.f.t, self.sh.s.app.engine.doc.revision());
                    self.run(&format!("key {key}"));
                    let now = self.focused();
                    if now == at || now.is_none() {
                        assert_eq!(self.sh.s.app.engine.doc.revision(), rev, "{at:?}: an arrow changed something");
                        if self.sh.s.f.t != t {
                            let back = if key == "left" { "right" } else { "left" };
                            self.run(&format!("key {back}"));
                        }
                        break;
                    }
                    let now = now.unwrap();
                    if look && !stop.contains(&now) {
                        self.ring(&now);
                    }
                    match (key, stop.contains(&now)) {
                        (_, true) => {}
                        ("left", false) => stop.insert(0, now),
                        _ => stop.push(now),
                    }
                }
            }
            way.push(stop);
        }
        way
    }
}
/// `b` is read after `a`: it stands on a line below, or on the same line to the right.
fn after(a: &Node, b: &Node) -> bool {
    let (a, b) = (a.rect, b.rect);
    let same = a.y.max(b.y) + 0.5 * a.h.min(b.h) < a.b().min(b.b()) + 0.5;
    if same { b.x > a.x } else { b.y >= a.y }
}
/// (ui-shell, ui-accessibility) Every control of every page is reached by keys: Tab from stop to stop, the arrows inside a group, in the order in which the eye
/// reads, each once, and the ring is around it.
#[test]
fn every_control_is_reached_by_keys() {
    let mut r = Rig::new(Lang::En);
    let mut bad = BTreeSet::new();
    let mut n = 0;
    for (page, tab) in TABS {
        let plain = tab.is_empty();
        for (what, o) in r.subjects().into_iter().filter(|s| s.0 == "a clip" || plain && ["a title", "a sound track", "a marker"].contains(&s.0)) {
            r.page(page);
            r.h.ui.set_focus(pn_ui::core::Id::NONE, false);
            r.choose(&o);
            if !plain {
                r.run(&format!("click {tab}\nmouse 0 0"));
                r.settle();
            }
            let there: Vec<Node> = r.h.tree().nodes.iter().filter(|n| control(n)).cloned().collect();
            let now = |r: &Rig| (r.sh.s.sel.to_vec(), r.sh.s.app.engine.doc.revision(), r.h.ui.subject().to_string());
            let before = now(&r);
            let way = r.walk(plain && what == "a clip");
            assert_eq!(now(&r), before, "{what} on {}: going through it changed something", page.id());
            let all: BTreeSet<&String> = way.iter().flatten().collect();
            assert_eq!(all.len(), way.iter().map(|s| s.len()).sum::<usize>(), "{what} on {}: something comes twice", page.id());
            for n in &there {
                // what is not linked is dragged to what it is to be linked to
                if n.path.ends_with("/link") {
                    continue;
                }
                // what is chosen with the arrows of what it stands in
                let inside = n.role == Role::Radio && all.iter().any(|p| n.path.starts_with(&format!("{p}/")));
                if !all.contains(&n.path) && !inside {
                    bad.insert(format!("{} {:?}: no key comes to it", n.path, n.role));
                }
            }
            n += all.len();
            let node = |p: &str| there.iter().find(|n| n.path == p);
            for s in &way {
                for w in s.windows(2) {
                    if let (Some(a), Some(b)) = (node(&w[0]), node(&w[1])) {
                        if !after(a, b) {
                            bad.insert(format!("{} comes before {} in its group: {:?} {:?}", w[0], w[1], a.rect, b.rect));
                        }
                    }
                }
            }
            // in what scrolls from stop to stop too, and from place to place
            for w in way.windows(2) {
                let (a, b) = (&w[0][0], &w[1][0]);
                let inner = |p: &str| p.split_once("/scroll/").map(|x| x.0.to_string());
                if let (true, Some(x), Some(y)) = (inner(a).is_some() && inner(a) == inner(b), node(a), node(b)) {
                    if !after(x, y) && !a.contains("/mixer/") {
                        bad.insert(format!("{a} comes before {b}: {:?} {:?}", x.rect, y.rect));
                    }
                }
            }
            let mut places: Vec<String> = vec![];
            for s in &way {
                let mut p = s[0].split('/');
                let first = p.next().unwrap();
                let place = if first == page.id() { p.next().unwrap() } else { first };
                if places.last().is_none_or(|l| l != place) {
                    places.push(place.to_string());
                }
            }
            let want: &[&str] = match page {
                Page::Media => &["top", "locations", "files", "edit-path", "media.folder", "ingest", "viewer", "inspector", "pool", "bottom"],
                Page::Edit => &["top", "browser", "viewer", "inspector", "editbar", "timeline", "bottom"],
                Page::Color => &["top", "shots", "viewer", "nodes", "scopes", "inspector", "secondary", "keyframes", "bottom"],
                Page::Audio => &["top", "editbar", "viewer", "timeline", "inspector", "mixer", "loudness", "bottom"],
                Page::Deliver => &["top", "queue", "viewer", "inspector", "timeline", "bottom"],
                Page::Photo => &["top", "browser", "viewer", "inspector", "shots", "bottom"],
                Page::Cut => &["top", "browser", "viewer", "inspector", "editbar", "timeline", "bottom"],
                Page::Compose => &["top", "browser", "viewer", "nodes", "inspector", "keyframes", "timeline", "bottom"],
            };
            // the edges between the panels come last, one stop
            let edge = r.h.tree().find(&way.last().unwrap()[0]).is_some_and(|n| n.role == Role::Splitter);
            assert!(edge, "{what} on {}: {:?} comes last", page.id(), way.last());
            places.pop();
            // (a place that has no control now is not in it)
            let mut left = want.iter();
            assert!(places.iter().all(|p| left.any(|w| w == p)), "{what} on {}: {places:?}, not {want:?}", page.id());
        }
    }
    assert!(n > 2000, "{n}");
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.iter().take(60).cloned().collect::<Vec<_>>().join("\n"));
}
impl Rig {
    /// What is to be seen and what the project is, without where the pointer and the keyboard are and without what runs by itself.
    fn state(&self) -> Vec<String> {
        let still = |n: &Node| !matches!(n.role, Role::Meter | Role::Timecode | Role::Ruler) && !n.path.ends_with("/viewer/draft") && !n.path.ends_with("/viewer/dropped") && !n.path.ends_with("/viewer/format") && !["bottom/gpu", "bottom/cache", "bottom/disk", "bottom/jobs", "bottom/dropped", "bottom/popup/", "bottom/hint", "toast.", "media/locations/places/rows/"].iter().any(|x| n.path.starts_with(x));
        let flags = [Flags::CHECKED, Flags::SELECTED, Flags::EXPANDED, Flags::UNAVAILABLE, Flags::OFF, Flags::MIXED];
        let mut v: Vec<String> = self.h.tree().nodes.iter().filter(|n| still(n)).map(|n| format!("{} {:?} '{}' '{}' {:?}", n.path, n.role, n.label, n.value, flags.map(|f| n.flags.has(f)))).collect();
        // (where the photos of this window lie)
        let own = self._home.path();
        let own = [own.to_string_lossy().into_owned(), own.file_name().unwrap().to_string_lossy().into_owned()];
        v.iter_mut().for_each(|x| *x = x.replace(&own[0], "").replace(&own[1], ""));
        v.sort();
        v.push(format!("project {}", serde_json::to_string(&self.sh.s.seq().map(|q| (**q).clone())).unwrap()));
        v.push(format!("playing {}", self.sh.s.player().is_playing()));
        v.push(format!("page {} {:?} {:?}", self.sh.s.page.id(), self.sh.s.sel.to_vec(), self.sh.s.sub.to_vec()));
        v
    }
    /// What goes on behind it has ended (a grid of photos has them looked at): how long that takes is of the machine, and the next control would show it or not.
    fn worked(&mut self) {
        let t = std::time::Instant::now();
        while pn_views::kept::work(&self.sh.s).iter().any(|i| i.state.live()) && t.elapsed().as_secs() < 10 {
            std::thread::sleep(Duration::from_millis(4));
            self.step()
        }
        let Rig { sh, h, .. } = self;
        h.settle(2.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    /// As it was before: nothing open, nothing plays, the clip is chosen.
    fn back(&mut self, page: Page, album: bool) {
        self.h.ui.close_popups();
        self.h.ui.set_focus(pn_ui::core::Id::NONE, false);
        if self.sh.s.player().is_playing() {
            self.sh.s.player().pause();
        }
        self.run("mouse 0 0");
        if self.sh.s.page != page {
            self.stop(page, album);
        }
        self.sh.s.place_playhead(pn_base::Time::ZERO, false);
        let o = Some(Obj::Clip(self.clip(0)));
        self.choose(&o);
    }
}
/// What is not pressed here: it asks the system for a file or a window, listens to a microphone, or computes by itself.
const NOT_PRESSED: [&str; 15] = ["photo.group", "media.folder", "media.import", "copy-to", "/choose", "job.add", "window.second", "audio.analyse", "normalise", "/arm", "place_hint", "no-favourites/add", "scope.window", "preset", "top/agent"];
/// (ui-accessibility) Every control of every page works by keys: what a press does, Space does.
#[test]
fn every_control_works_by_keys() {
    let mut bad = vec![];
    let mut n = 0;
    for (page, album) in stops::stops() {
        let mut got: Vec<Vec<(String, Vec<String>)>> = vec![];
        for keys in [false, true] {
            let mut r = Rig::new(Lang::En);
            r.stop(page, album);
            r.back(page, album);
            let pressed = |n: &Node| control(n) && matches!(n.role, Role::Button | Role::Toggle | Role::Checkbox | Role::Switch | Role::Tab | Role::Dropdown);
            // (the Inspector of a clip is the same on every page)
            let here = |n: &Node| page == Page::Edit || album || !n.path.contains("/inspector/body/");
            // (the disks come when they are found)
            let list: Vec<String> = r.h.tree().nodes.iter().filter(|n| pressed(n) && here(n) && !n.path.starts_with("media/locations/places/rows/∕") && !n.path.ends_with("/link") && !NOT_PRESSED.iter().any(|x| n.path.contains(x))).map(|n| n.path.clone()).collect();
            let mut out = vec![];
            for p in list {
                let Some(node) = r.h.tree().find(&p).filter(|n| control(n)).cloned() else {
                    out.push((p, vec!["is not there".to_string()]));
                    continue;
                };
                if keys {
                    r.h.ui.set_focus(node.id, true);
                    r.step();
                    r.run("key space");
                } else {
                    r.run(&format!("click {p}"));
                }
                r.run("mouse 0 0");
                // (what the keyboard may come to next is built too)
                r.h.ui.set_focus(pn_ui::core::Id::NONE, false);
                r.settle();
                r.worked();
                out.push((p, r.state()));
                r.back(page, album);
            }
            got.push(out);
        }
        for (a, b) in got[0].iter().zip(&got[1]) {
            n += 1;
            assert_eq!(a.0, b.0);
            if a.1 != b.1 {
                let (x, y): (BTreeSet<_>, BTreeSet<_>) = (a.1.iter().collect(), b.1.iter().collect());
                let cut = |v: Vec<&&String>| v.iter().take(3).map(|s| s.chars().take(200).collect::<String>()).collect::<Vec<_>>();
                bad.push(format!("{}:\n   press {:?}\n   Space {:?}", a.0, cut(x.difference(&y).collect()), cut(y.difference(&x).collect())));
            }
        }
    }
    assert!(n > 300, "{n}");
    assert!(bad.is_empty(), "{} of {n}:\n{}", bad.len(), bad.iter().take(60).cloned().collect::<Vec<_>>().join("\n"));
}
/// The pages, and Color with every tab of its two bays.
const TABS: [(Page, &str); 15] = [
    (Page::Media, ""),
    (Page::Edit, ""),
    (Page::Audio, ""),
    (Page::Deliver, ""),
    (Page::Color, ""),
    (Page::Color, "color/inspector/tabs/log"),
    (Page::Color, "color/inspector/tabs/hdr"),
    (Page::Color, "color/inspector/tabs/bars"),
    (Page::Color, "color/inspector/tabs/mixer"),
    (Page::Color, "color/secondary/tabs/hue"),
    (Page::Color, "color/secondary/tabs/qualifier"),
    (Page::Color, "color/secondary/tabs/windows"),
    (Page::Color, "color/secondary/tabs/tracker"),
    (Page::Color, "color/secondary/tabs/detail"),
    (Page::Color, "color/secondary/tabs/key"),
];
/// (ui-accessibility) … what has a value is set by keys: `[` and `]` where the keyboard is (G-34), the subject is what it was until then; and a number or a text
/// is typed, a colour opens.
#[test]
fn every_value_is_set_by_keys() {
    let mut r = Rig::new(Lang::En);
    let mut bad = vec![];
    let (mut n, mut fields) = (0, 0);
    for (page, tab) in TABS {
        r.page(page);
        r.back(page, false);
        if !tab.is_empty() {
            r.run(&format!("click {tab}"));
            r.back(page, false);
        }
        let list: Vec<Node> = r.h.tree().nodes.iter().filter(|n| control(n) && matches!(n.role, Role::Slider | Role::Knob | Role::Fader | Role::Wheel | Role::Color | Role::Number | Role::Field)).cloned().collect();
        for x in list {
            let value = |r: &Rig| r.h.tree().find(&x.path).map(|n| n.value.clone()).unwrap_or_default();
            if r.h.tree().find(&x.path).is_none() {
                continue;
            }
            r.h.ui.set_focus(x.id, true);
            r.step();
            match x.role {
                Role::Color => {
                    r.run("key space");
                    if !r.h.ui.any_popup() {
                        bad.push(format!("{}: Space opens no colours", x.path));
                    }
                }
                Role::Number | Role::Field => {
                    let (was, rev, label) = (value(&r), r.sh.s.app.engine.doc.revision(), r.sh.s.app.engine.doc.position().0);
                    r.run(&format!("type {}\nkey enter", if was.contains("0.5") { "0.6" } else { "0.5" }));
                    r.settle();
                    fields += 1;
                    // taken, or refused with the range: then it stays open
                    if value(&r) == was && r.sh.s.app.engine.doc.revision() == rev && r.focused().as_ref() != Some(&x.path) {
                        bad.push(format!("{}: typed, it is '{}' as before", x.path, value(&r)));
                    }
                    r.run("key escape");
                    while r.sh.s.app.engine.doc.position().0 > label && r.sh.s.app.engine.doc.undo() {}
                }
                _ => {
                    // of a wheel the keys are for the master (GT-3), which the dial shows
                    let value = |r: &Rig| if x.role == Role::Wheel { r.h.tree().find(&x.path.replace("/puck", "/dial")).map(|n| n.value.clone()).unwrap_or_default() } else { value(r) };
                    let (was, label) = (value(&r), r.sh.s.app.engine.doc.position().0);
                    let mut press = |r: &mut Rig, k: &str| {
                        r.run(k);
                        for _ in 0..3 {
                            r.step();
                        }
                        value(r)
                    };
                    let up = press(&mut r, "key ]");
                    let end = r.h.tree().find("bottom/hint").is_some_and(|h| h.value.contains("Allowed"));
                    let back = press(&mut r, "key [");
                    n += 1;
                    // there and back; at the end of its range it says so, and goes the other way
                    if if end { up != was || back == was } else { up == was || back != was } {
                        bad.push(format!("{} {:?}: {was} ] {up} [ {back}", x.path, x.role));
                    }
                    while r.sh.s.app.engine.doc.position().0 > label && r.sh.s.app.engine.doc.undo() {}
                }
            }
            r.back(page, false);
        }
    }
    assert!(n > 100 && fields > 200, "{n} {fields}");
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.iter().take(60).cloned().collect::<Vec<_>>().join("\n"));
}
/// (ui-shell) What is out of view is built as the keyboard comes to it: the way is the same as if everything were there.
#[test]
fn the_way_goes_on_out_of_view() {
    let mut r = Rig::new(Lang::En);
    r.page(Page::Edit);
    let mut way = vec![];
    for recorded in [true, false] {
        r.back(Page::Edit, false);
        r.settle();
        r.h.ui.set_recording(recorded);
        for _ in 0..3 {
            r.step();
        }
        let mut ids = vec![];
        for _ in 0..400 {
            r.run("key tab");
            // it scrolls there
            for _ in 0..4 {
                r.step();
            }
            let id = r.h.focus();
            if ids.contains(&id) || id == pn_ui::core::Id::NONE {
                break;
            }
            ids.push(id);
        }
        way.push(ids);
    }
    assert!(way[0].len() > 60, "{}", way[0].len());
    assert_eq!(way[1].len(), way[0].len(), "out of view {} of {} stops", way[1].len(), way[0].len());
    assert_eq!(way[1], way[0]);
}
/// (ui-shell) Coming back to a group the keyboard is where it was left; an arrow at its end does nothing else.
#[test]
fn a_group_keeps_its_place() {
    let mut r = Rig::new(Lang::En);
    r.page(Page::Edit);
    r.back(Page::Edit, false);
    let first = |r: &mut Rig| {
        for _ in 0..200 {
            r.run("key tab");
            if r.focused().is_some_and(|p| p.starts_with("edit/viewer/transport/go.")) {
                return;
            }
        }
        panic!("no transport");
    };
    first(&mut r);
    r.run("key right\nkey right\nkey down\nkey left");
    let at = r.focused().unwrap();
    assert_eq!(at, "edit/viewer/transport/step.back");
    r.run("key tab");
    assert!(!r.focused().unwrap().contains("/transport/"), "{:?}", r.focused());
    r.run("key shift+tab");
    assert_eq!(r.focused(), Some(at));
    // to the end, and on: the playhead stays
    r.sh.s.place_playhead(pn_base::Time::ZERO, false);
    for _ in 0..20 {
        r.run("key right");
    }
    assert_eq!((r.focused().as_deref(), r.sh.s.f.t), (Some("edit/viewer/transport/mark.out"), pn_base::Time::ZERO));
    // without full keyboard access the arrows are the playhead's
    r.run("key escape");
    r.h.ui.opts.full_keyboard = Some(false);
    r.run("key right");
    r.settle();
    assert!(r.sh.s.f.t > pn_base::Time::ZERO);
}
