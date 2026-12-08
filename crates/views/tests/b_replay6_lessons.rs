//! b-replay6: whoever does exactly what is lit changes what the agent changed, and nothing else . A hand that knows the card alone: it clicks where it is lit, types into the very number that is lit, presses
//! the key that the card names. What it left is looked at before the lesson puts it right. `B6_PICTURES=folder` saves a picture of every card that is stood at, `B6=name,name` takes some, `B6_TRACE` says what the hand did.
use pn_base::{Rect, Vec2, vec2};
use pn_commands::{App, Ctx};
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::*;
use pn_views::replay::changes::{self, What};
use pn_views::replay::lesson::{Act, Move, alike};
use pn_views::replay::{self, Card, Phase, Replay};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

type Trace = Rc<RefCell<Vec<pn_model::ProjectRef>>>;
struct Rig {
    app: Arc<App>,
    sh: Shell,
    h: Headless,
    files: Vec<PathBuf>,
    /// What the copy was like, one after the other.
    trace: Trace,
    _home: pn_base::Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        for f in &self.files {
            let _ = std::fs::remove_file(f);
        }
    }
}
fn drawn(sh: &mut Shell, ui: &mut Ui, trace: &Trace) {
    sh.ui(ui);
    if let Some(a) = sh.replay.as_ref().and_then(|r| r.copy()) {
        let p = a.engine.doc.snapshot();
        let mut t = trace.borrow_mut();
        if t.last().is_none_or(|x| !Arc::ptr_eq(x, &p)) {
            t.push(p)
        }
    }
}
const SMALL: (f32, f32) = (1280.0, 800.0);
const LAPTOP: (f32, f32) = (1440.0, 900.0);
const LARGE: (f32, f32) = (1920.0, 1200.0);
impl Rig {
    fn bare((w, high): (f32, f32)) -> Rig {
        set_thread_lang(Some(Lang::Zh));
        let _home = pn_base::Home::new();
        let app = App::new(pn_engine::Engine::new());
        let mut r = Rig { sh: Shell::new(app.clone()), h: Headless::new(w, high, 1.0), app, files: vec![], trace: Default::default(), _home };
        r.h.platform().inset = 84.0;
        r
    }
    /// Nine shots with their sound, pictures over them, sounds, captions: four tracks of pictures, seven of sound.
    fn film(name: &str, size: (f32, f32)) -> Rig {
        let mut r = Rig::bare(size);
        r.person("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [640, 360], "discard": true}));
        r.person("timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [640, 360], "video_tracks": 4, "audio_tracks": 7}));
        let f = std::env::temp_dir().join(format!("pn-b-replay6-{name}-{}.wav", std::process::id()));
        pn_audio::offline::write_wav(&f, 48000, 1, 16, &(0..48000 * 40).map(|i| (i as f32 * 0.03).sin() * 0.2).collect::<Vec<f32>>()).unwrap();
        let o = r.person("media_import", json!({"paths": [f]}));
        r.files.push(f);
        let m = o["imported"][0]["id"].clone();
        for (i, n) in ["Alpha", "Bravo", "Charlie", "Delta", "Echo", "Foxtrot", "Golf", "Hotel", "India"].iter().enumerate() {
            let g = ["smpte_bars", "gradient", "solid"][i % 3];
            let v = r.person("place", json!({"source": {"kind": "generator", "generator": g, "duration": "3"}, "mode": "overwrite", "at": 3 * i, "track": "V1"}))["video"][0].clone();
            let a = r.person("place", json!({"source": {"media": m, "in": i, "duration": 3}, "mode": "overwrite", "at": 3 * i, "audio_track": "A1"}))["audio"][0].clone();
            r.person("edit", json!({"op": "link", "clips": [v, a]}));
            r.person("edit", json!({"op": "rename", "clips": [v], "name": n}));
        }
        for (t, at, n) in [("V2", 3.6, "Over one"), ("V2", 9.6, "Over two"), ("V3", 16.0, "High"), ("V4", 20.0, "Top")] {
            let v = r.person("place", json!({"source": {"kind": "generator", "generator": "gradient", "duration": "1.8"}, "mode": "overwrite", "at": at, "track": t}))["video"][0].clone();
            r.person("edit", json!({"op": "rename", "clips": [v], "name": n}));
        }
        for (t, at, long) in [("A2", 0.0, 27.0), ("A3", 4.0, 9.0), ("A4", 2.0, 1.0), ("A5", 8.0, 1.5), ("A6", 14.0, 2.0), ("A7", 19.0, 2.4)] {
            r.person("place", json!({"source": {"media": m, "in": 0, "duration": long}, "mode": "overwrite", "at": at, "audio_track": t}));
        }
        for (at, t) in [(0.4, "出发"), (6.4, "山里"), (12.4, "海边")] {
            r.person("subtitle", json!({"op": "add", "text": t, "at": at, "dur": 1.6}));
        }
        r.sh.s.page = Page::Edit;
        r.settle();
        r
    }
    /// An album of so many photos of a meadow.
    fn album(name: &str, size: (f32, f32), many: usize) -> Rig {
        let mut r = Rig::bare(size);
        r.person("project", json!({"op": "new", "name": "Photos", "discard": true}));
        let (w, h) = (600usize, 400usize);
        let mut ids = vec![];
        for k in 0..many {
            let px: Vec<[f32; 4]> = (0..w * h).map(|i| (i % w, i / w)).map(|(x, y)| if y < 170 { [0.35, 0.55, 0.85 - y as f32 / 900.0, 1.0] } else { [0.2, 0.42 + ((x + 7 * k) % 60) as f32 / 900.0, 0.18, 1.0] }).collect();
            let i = pn_media::Image { w: w as u32, h: h as u32, px, color_space: "srgb".into() };
            let f = std::env::temp_dir().join(format!("pn-b-replay6-{name}-{k}-w-{}.png", std::process::id()));
            std::fs::write(&f, pn_media::encode_image(&i, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
            ids.push(r.person("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone());
            r.files.push(f)
        }
        r.person("photo", json!({"op": "album", "name": "草地", "ids": ids}));
        r.sh.s.page = Page::Photo;
        r.settle();
        r
    }
    fn person(&self, tool: &str, a: Value) -> Value {
        self.app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn did(&self, tool: &str, a: Value) -> Value {
        self.app.call(&Ctx { actor: "agent:claude", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn tries(&self, tool: &str, a: Value) -> bool {
        match self.app.call(&Ctx { actor: "agent:claude", ..Ctx::none() }, tool, a.clone()) {
            Ok(_) => true,
            Err(e) => {
                println!("   ?? {tool} {a}: {}", format!("{e:#}").chars().take(200).collect::<String>());
                false
            }
        }
    }
    fn seq(&self) -> pn_model::SequenceRef {
        self.app.project().active().unwrap().clone()
    }
    /// A clip of a track of pictures, of sound, of captions.
    fn v(&self, t: usize, i: usize) -> String {
        format!("clip:{}", self.seq().video[t].clips[i].id)
    }
    fn a(&self, t: usize, i: usize) -> String {
        format!("clip:{}", self.seq().audio[t].clips[i].id)
    }
    fn sub(&self, i: usize) -> String {
        format!("clip:{}", self.seq().subs[0].clips[i].id)
    }
    fn id(&self, i: usize) -> u64 {
        self.seq().video[0].clips[i].id
    }
    fn grade(&self, i: usize) -> Arc<pn_model::Grade> {
        self.seq().clip(self.id(i)).unwrap().grade.clone().unwrap()
    }
    fn step(&mut self) {
        let Rig { sh, h, trace, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| drawn(sh, ui, trace));
    }
    fn settle(&mut self) {
        (0..8).for_each(|_| {
            self.step();
            std::thread::sleep(Duration::from_millis(1))
        });
    }
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let t = Instant::now();
        while !f(self) {
            let at = self.sh.replay.as_ref().map(|r| (r.m, r.phase, r.now().map(|m| m.act.clone())));
            assert!(t.elapsed() < Duration::from_secs(90), "{what} did not come ({at:?})");
            self.step();
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    fn re(&self) -> &Replay {
        self.sh.replay.as_ref().expect("a replay is open")
    }
    fn re_mut(&mut self) -> &mut Replay {
        self.sh.replay.as_mut().expect("a replay is open")
    }
    fn card(&self) -> Card {
        self.re().card.clone().unwrap_or_default()
    }
    fn copy(&self) -> pn_model::ProjectRef {
        self.re().copy().unwrap().engine.doc.snapshot()
    }
    fn run(&mut self, script: &str) -> bool {
        let Rig { sh, h, trace, .. } = self;
        script.lines().all(|l| h.run(l, &mut |ui: &mut Ui| drawn(sh, ui, trace)).is_ok())
    }
    fn click(&mut self, p: Vec2) {
        self.run(&format!("mouse {x} {y}\nwait 0.1\ndown {x} {y}\nup {x} {y}\nwait 0.1", x = p.x, y = p.y));
    }
    fn double(&mut self, p: Vec2) {
        self.run(&format!("mouse {} {}", p.x, p.y));
        for clicks in 1..=2 {
            self.h.event(Event::MouseDown { pos: p, button: MouseButton::Left, clicks });
            self.step();
            self.h.event(Event::MouseUp { pos: p, button: MouseButton::Left });
            self.step();
        }
        (0..2).for_each(|_| self.settle());
    }
    fn key(&mut self, k: Shortcut) {
        self.h.event(Event::Key { key: k.key, mods: k.mods, repeat: false });
        self.step();
        self.h.event(Event::KeyUp { key: k.key, mods: Mods::NONE });
        self.h.event(Event::Mods(Mods::NONE));
        self.settle()
    }
    fn drag(&mut self, way: &[Vec2], hold: &str) {
        let a = way[0];
        let mut l = vec![format!("mouse {} {}", a.x, a.y), "wait 0.1".into()];
        if !hold.is_empty() {
            l.extend([format!("keydown {hold}"), "wait 0.4".into()])
        }
        l.push(format!("down {} {}", a.x, a.y));
        for w in way.windows(2) {
            l.extend((1..=5).map(|i| w[0] + (w[1] - w[0]) * (i as f32 / 5.0)).map(|p| format!("mouse {} {}", p.x, p.y)));
        }
        let b = way[way.len() - 1];
        l.push(format!("up {} {}", b.x, b.y));
        if !hold.is_empty() {
            l.push(format!("keyup {hold}"))
        }
        l.push("wait 0.2".into());
        self.run(&l.join("\n"));
    }
    fn open(&mut self) {
        replay::show(&self.sh.s, "", None);
        self.until("the replay", |r| r.sh.replay.as_ref().is_some_and(|x| x.inner.is_some()) && r.h.ui.in_world());
    }
    fn leave(&mut self) {
        self.re_mut().follow = false;
        self.settle();
        self.h.key("escape");
        self.until("the person's window", |r| r.sh.replay.is_none() && !r.h.ui.in_world());
    }
    fn picture(&mut self, name: &str) {
        let Some(d) = std::env::var_os("B6_PICTURES").map(PathBuf::from) else { return };
        std::fs::create_dir_all(&d).unwrap();
        let t = Instant::now();
        while t.elapsed().as_secs_f32() < 0.4 {
            let Rig { sh, h, trace, .. } = self;
            h.step(0.0, &mut |ui: &mut Ui| drawn(sh, ui, trace));
            std::thread::sleep(Duration::from_millis(8));
        }
        self.h.save_png(d.join(format!("{name}.png"))).unwrap();
    }
    /// To a card: as somebody who watches, or whose turn it is. False: it is only shown.
    fn to(&mut self, m: usize, turn: bool) -> bool {
        self.re_mut().follow = turn;
        self.re_mut().turn(m);
        self.until("the card", |r| r.re().m == m && matches!(r.re().phase, Phase::Stand | Phase::Wait | Phase::End));
        self.settle();
        !self.re().now().is_some_and(|m| m.told || m.act == Act::Whole)
    }
    /// What somebody types into the number that is lit. None: there is none.
    fn types(&mut self, value: &str) -> Option<()> {
        let l = self.re().pointer().1?;
        let at = self.h.tree().nodes.iter().filter(|n| n.role == Role::Number && n.visible.w > 0.0 && !n.path.starts_with("replay/")).filter(|n| l.contains(n.visible.center()) || n.visible.contains(l.center())).map(|n| n.visible).min_by(|a, b| (a.center() - l.center()).len().total_cmp(&(b.center() - l.center()).len()));
        // (a slider has its number in its row)
        let row = || self.h.tree().nodes.iter().filter(|n| n.role == Role::Number && n.visible.w > 0.0 && (n.visible.cy() - l.cy()).abs() < 4.0 && n.visible.x >= l.x && n.visible.x < l.r() + 90.0).map(|n| n.visible).min_by(|a, b| a.x.total_cmp(&b.x));
        // (a fader has it below)
        let own = || {
            let addr = self.h.tree().nodes.iter().find(|n| n.role == Role::Fader && n.visible.contains(l.center())).map(|n| n.addr.clone())?;
            self.h.tree().nodes.iter().find(|n| n.role == Role::Number && n.addr == addr && n.visible.w > 0.0).map(|n| n.visible)
        };
        let at = at.or_else(own).or_else(row)?;
        self.double(at.center());
        if !self.h.ui.editing_text() {
            return None;
        }
        self.h.event(Event::Edit(pn_ui::text::edit::EditCmd::SelectAll));
        self.h.text(value);
        self.settle();
        self.h.key("enter");
        self.settle();
        Some(())
    }
    /// The last state of the copy that is none of the lesson's: what the hand left.
    fn left(&self, from: &pn_model::ProjectRef) -> Option<pn_model::ProjectRef> {
        let shown: Vec<pn_model::ProjectRef> = self.re().moves.iter().filter_map(|m| m.states.clone()).flat_map(|s| [s.0, s.1]).collect();
        self.trace.borrow().iter().rev().find(|p| !shown.iter().any(|s| Arc::ptr_eq(s, p)) && !Arc::ptr_eq(p, from)).cloned()
    }
    /// What the card says is done. Gives how.
    fn does(&mut self) -> String {
        let (m, card, lit) = (self.re().now().unwrap().clone(), self.card(), self.re().pointer().1);
        match &m.act {
            Act::Carry(_) | Act::Insert(_) | Act::Edge(_) | Act::Ripple(_) | Act::Roll(_) | Act::Drag(_) | Act::Draw(_) | Act::Stroke(_) | Act::Drop(..) | Act::Crop(..) | Act::Slip(_) | Act::Slide(_) | Act::Range(_) => {
                let way = self.re().way(&self.h.ui);
                if way.len() < 2 {
                    return "no arrow".into();
                }
                let hold = match m.act {
                    Act::Slip(_) => "y",
                    Act::Slide(_) => "u",
                    Act::Range(_) => "shift+x",
                    _ => "",
                };
                self.drag(&way, hold);
                "dragged".into()
            }
            Act::Also(_) => {
                for at in self.re().others(&self.h.ui) {
                    let p = at.center();
                    self.h.event(Event::Mods(Mods::CMD));
                    self.run(&format!("mouse {} {}", p.x, p.y));
                    self.h.event(Event::MouseDown { pos: p, button: MouseButton::Left, clicks: 1 });
                    self.step();
                    self.h.event(Event::MouseUp { pos: p, button: MouseButton::Left });
                    self.step();
                    self.h.event(Event::Mods(Mods::NONE));
                    self.settle()
                }
                "clicked with ⌘".into()
            }
            Act::Press(Some(id)) => {
                if let Some(k) = self.h.ui.cmds.shortcut(id).filter(|k| card.order.contains(&format!("按 {}（", k.label()))) {
                    self.key(k);
                    return format!("key {}", k.label());
                }
                if let Some(l) = lit.filter(|_| card.order.starts_with("点")) {
                    self.click(l.center());
                    return "clicked".into();
                }
                if card.order.contains("菜单") {
                    self.h.event(Event::Command(id.to_string()));
                    self.settle();
                    return format!("menu {id}");
                }
                "NOTHING SAYS HOW".into()
            }
            Act::Take(..) | Act::Look(_) => {
                let Some(l) = lit else { return "nothing lit".into() };
                self.double(vec2(l.x + l.w.min(120.0) * 0.5, l.cy()));
                "double-clicked".into()
            }
            Act::Set(c) if matches!(&c.what, What::Value(id) if id.starts_with("curves.")) => {
                let Some(l) = lit else { return "nothing lit".into() };
                let n = self.re().rings(&self.h.ui).len();
                if n == 0 {
                    return "no points".into();
                }
                // (the line lies otherwise after each of them)
                for k in 0..n {
                    let Some((from, to)) = self.re().rings(&self.h.ui).get(k).copied() else { break };
                    assert!(grown(l, 1.0).contains(to), "a ring outside of what is lit: {to:?} {l:?}");
                    self.drag(&[from, to], "")
                }
                "drawn".into()
            }
            Act::Set(_) | Act::Develop(_) => {
                let digits = |s: &str| s.replace('−', "-").chars().filter(|c| c.is_ascii_digit() || "+-.:".contains(*c)).collect::<String>();
                let l: Vec<String> = card.numbers.split('，').filter_map(|p| p.rsplit_once('→')).map(|x| digits(x.1)).collect();
                let m = self.re().m;
                for v in &l {
                    if self.types(v).is_none() {
                        return format!("{v} cannot be typed");
                    }
                    // (the next of several is lit then)
                    let t = Instant::now();
                    while self.re().m == m && self.re().phase == Phase::Wait && t.elapsed() < Duration::from_millis(150) {
                        self.step();
                    }
                }
                if l.is_empty() {
                    let Some(l) = lit else { return "nothing lit".into() };
                    self.click(l.center());
                    return "pressed".into();
                }
                format!("typed {l:?}")
            }
            Act::Outline(_) | Act::Whole | Act::Others(_) => "(nothing a hand does)".into(),
            _ => {
                let Some(l) = lit else { return "nothing lit".into() };
                self.click(l.center());
                // (what there is no room for is in a menu)
                if card.order.contains("•••") {
                    (0..3).for_each(|_| self.settle());
                    let want = card.order.split(['“', '”']).rfind(|s| !s.is_empty()).unwrap_or("").to_string();
                    let Some(i) = self.h.tree().nodes.iter().find(|n| n.role == Role::MenuItem && n.label == want && n.visible.w > 0.0).map(|n| n.visible) else { return format!("••• has no “{want}”") };
                    self.click(i.center())
                }
                "clicked".into()
            }
        }
    }
    /// The whole lesson by hand, from its first card. Gives what did not come right.
    fn by_hand(&mut self, name: &str) -> Vec<String> {
        self.open();
        self.re_mut().follow = true;
        self.re_mut().turn(0);
        let mut bad = vec![];
        for _ in 0..8 * self.re().moves.len() + 10 {
            self.until(&format!("{name}: their turn"), |r| matches!(r.re().phase, Phase::Wait | Phase::End | Phase::Stand));
            (0..4).for_each(|_| self.settle());
            match self.re().phase {
                Phase::End => break,
                Phase::Wait => {}
                Phase::Stand => {
                    self.re_mut().next();
                    self.settle();
                    continue;
                }
                _ => continue,
            }
            let at = self.re().m;
            let (m, card) = (self.re().now().unwrap().clone(), self.card());
            self.picture(&format!("{name}-{:02}", at + 1));
            self.trace.borrow_mut().clear();
            let from = self.copy();
            let how = self.does();
            if std::env::var_os("B6_TRACE").is_some() {
                println!("      {} «{}» {}: {how}", at + 1, card.order, card.numbers)
            }
            let t = Instant::now();
            while self.re().m == at && self.re().phase == Phase::Wait && t.elapsed() < Duration::from_secs(2) {
                self.step();
                std::thread::sleep(Duration::from_millis(2));
            }
            if let (Some((_, goal)), false, false) = (m.goal(), m.leads, m.rough) {
                let goals: Vec<pn_model::ProjectRef> = self.re().moves[at..].iter().take_while(|x| x.step == m.step).filter_map(|m| m.goal()).map(|g| g.1).collect();
                if let Some(p) = self.left(&from).filter(|p| !goals.iter().any(|g| close(p, g))) {
                    bad.push(format!("{name}, card {} «{}» {how}: left {:?}", at + 1, card.order, changes::between(&p, &goal).iter().take(4).map(|c| (&c.obj, &c.what)).collect::<Vec<_>>()))
                }
            }
            if self.re().m == at && self.re().phase == Phase::Wait {
                let says = self.card();
                let curves = |p: &pn_model::Project| p.active().unwrap().video.iter().flat_map(|t| &t.clips).filter_map(|c| c.grade.as_ref()).flat_map(|g| &g.nodes).map(|n| serde_json::to_string(&n.curves).unwrap()).filter(|s| s.len() > 2).collect::<Vec<_>>().join(" ");
                let drawn = if how == "drawn" { format!(" {} for {}", curves(&self.copy()), m.goal().map(|g| curves(&g.1)).unwrap_or_default()) } else { String::new() };
                bad.push(format!("{name}, card {} «{}» {how}: it waits ({} {}){drawn}", at + 1, card.order, says.order, says.why));
                if self.h.ui.editing_text() || self.h.ui.any_popup() {
                    self.h.key("escape");
                    self.settle()
                }
                self.run("click replay/replay.skip");
                self.settle()
            }
        }
        if self.re().phase != Phase::End {
            bad.push(format!("{name}: it does not end ({:?})", self.re().phase))
        } else if !alike(&self.copy(), &self.app.project()) {
            bad.push(format!("{name}: it ends elsewhere"))
        }
        self.leave();
        bad
    }
    /// How many of its cards are taught, and what is only shown.
    fn shown(&mut self) -> bool {
        self.open();
        let v = self.re().moves.iter().any(|m| m.told || m.act == Act::Whole);
        self.leave();
        v
    }
}
/// The same but for what a hand does not hit: numbers to the last digit.
fn close(a: &pn_model::Project, b: &pn_model::Project) -> bool {
    alike(a, b) || changes::between(a, b).iter().all(|c| matches!((&c.what, changes::value(a, c, pn_base::Time::ZERO), changes::value(b, c, pn_base::Time::ZERO)), (What::Value(id), x, y) if id.starts_with("curves.") || x.zip(y).is_some_and(|(x, y)| (0..4).all(|k| (x[k] - y[k]).abs() <= 1e-3 * y[k].abs().max(1.0)))))
}
fn grown(r: Rect, n: f32) -> Rect {
    pn_base::rect(r.x - n, r.y - n, r.w + 2.0 * n, r.h + 2.0 * n)
}
fn wanted(name: &str) -> bool {
    std::env::var("B6").map_or(true, |o| o.split(',').any(|o| name.starts_with(o)))
}
#[track_caller]
fn none(bad: Vec<String>) {
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.join("\n"));
}

// ------------------------------------------------------------------ what is removed
type Deed = (&'static str, fn(&Rig));
fn blurred(r: &Rig, clip: String) -> u64 {
    r.person("fx", json!({"op": "add", "target": clip, "type": "gaussian_blur"}));
    let id: u64 = clip[5..].parse().unwrap();
    r.seq().clip(id).unwrap().fx.last().unwrap().id
}
fn masked(r: &Rig, i: usize, many: usize) -> Vec<u64> {
    for k in 0..many {
        r.person("grade_node", json!({"op": "window_add", "clip": r.v(0, i), "node": 1, "shape": if k % 2 == 0 { "circle" } else { "linear" }, "values": {"center": [0.2 + 0.1 * k as f64, 0.5]}}));
    }
    r.grade(i).nodes[0].windows.iter().map(|w| w.id).collect()
}
/// Everything that an agent takes away from a film, as far as a key does it.
const GONE: &[Deed] = &[
    ("a clip", |r| drop(r.did("edit", json!({"op": "delete", "clips": [r.v(3, 0)]})))),
    ("a shot with its sound, closed", |r| drop(r.did("edit", json!({"op": "ripple_delete", "clips": [r.v(0, 4)]})))),
    ("two clips", |r| drop(r.did("edit", json!({"op": "delete", "clips": [r.v(1, 0), r.v(1, 1)]})))),
    ("a sound far below", |r| drop(r.did("edit", json!({"op": "delete", "clips": [r.a(6, 0)]})))),
    ("the sound of a shot", |r| drop(r.did("edit", json!({"op": "delete", "clips": [r.a(0, 2)], "linked": false})))),
    ("a caption", |r| drop(r.did("edit", json!({"op": "delete", "clips": [r.sub(2)]})))),
    ("all captions", |r| drop(r.did("subtitle", json!({"op": "clear", "track": "S1"})))),
    ("an effect", |r| {
        let f = blurred(r, r.v(0, 3));
        r.did("fx", json!({"op": "remove", "fx": format!("fx:{f}")}));
    }),
    ("an effect of a clip above", |r| {
        let f = blurred(r, r.v(1, 1));
        r.did("fx", json!({"op": "remove", "fx": format!("fx:{f}")}));
    }),
    ("the second of three effects", |r| {
        let l: Vec<u64> = (0..3).map(|_| blurred(r, r.v(0, 3))).collect();
        r.did("fx", json!({"op": "remove", "fx": format!("fx:{}", l[1])}));
    }),
    ("two effects", |r| {
        let l: Vec<u64> = (0..3).map(|_| blurred(r, r.v(0, 3))).collect();
        r.did("fx", json!({"op": "remove", "fxs": [format!("fx:{}", l[0]), format!("fx:{}", l[2])]}));
    }),
    ("an effect, and then the clip", |r| {
        let f = blurred(r, r.v(0, 3));
        r.did("fx", json!({"op": "remove", "fx": format!("fx:{f}")}));
        r.did("edit", json!({"op": "delete", "clips": [r.v(0, 3)]}));
    }),
    ("an effect of a sound", |r| {
        r.person("fx", json!({"op": "add", "target": r.a(2, 0), "type": "compressor"}));
        let f = r.seq().audio[2].clips[0].afx[0].id;
        r.did("fx", json!({"op": "remove", "fx": format!("fx:{f}")}));
    }),
    ("an effect of a track", |r| {
        r.person("fx", json!({"op": "add", "target": "track:A2", "type": "compressor"}));
        let f = r.seq().audio[1].afx[0].id;
        r.did("fx", json!({"op": "remove", "fx": format!("fx:{f}")}));
    }),
    ("a transition", |r| {
        r.person("transition", json!({"op": "set", "edits": [format!("{}.head", r.v(0, 4))], "type": "cross_dissolve", "dur": "12f"}));
        r.did("transition", json!({"op": "remove", "edits": [format!("{}.head", r.v(0, 4))]}));
    }),
    ("a mask", |r| {
        let w = masked(r, 3, 3);
        r.did("grade_node", json!({"op": "window_remove", "window": format!("window:{}", w[1])}));
    }),
    ("a node", |r| {
        (0..2).for_each(|_| drop(r.person("grade_node", json!({"op": "add", "clip": r.v(0, 3), "kind": "corrector"}))));
        let n = r.grade(3).nodes[1].id;
        r.did("grade_node", json!({"op": "remove", "clip": r.v(0, 3), "nodes": [n]}));
    }),
    ("a grade", |r| {
        r.person("param_set", json!({"target": format!("node:{}/1", r.id(3)), "values": {"exposure": -0.6}}));
        r.did("grade", json!({"op": "reset", "clips": [r.v(0, 3)]}));
    }),
    ("a track", |r| drop(r.did("track", json!({"op": "remove", "track": "V4"})))),
    ("a mark", |r| {
        r.person("marker", json!({"op": "add", "at": 14, "name": "Here"}));
        r.did("marker", json!({"op": "remove", "id": format!("marker:{}", r.seq().markers[0].id)}));
    }),
    ("a keyframe", |r| {
        for (t, v) in [(9.8, 100.0), (10.6, 40.0)] {
            r.person("keyframe", json!({"op": "add", "target": r.v(1, 1), "param": "opacity", "at": t, "value": v}));
        }
        r.tries("keyframe", json!({"op": "remove", "target": r.v(1, 1), "param": "opacity", "at": 10.6}));
    }),
    ("a part of the film", |r| drop(r.did("edit", json!({"op": "extract", "from": 10, "to": 11.2})))),
    ("a part of two tracks", |r| drop(r.did("edit", json!({"op": "lift", "from": 10, "to": 11.2, "tracks": ["V1", "A1"]})))),
    ("a gap", |r| {
        r.person("edit", json!({"op": "delete", "clips": [r.v(0, 4)], "linked": true}));
        r.did("edit", json!({"op": "close_gap", "track": "V1", "at": 13}));
    }),
    ("a clip that was set before", |r| {
        r.did("param_set", json!({"target": r.v(1, 1), "values": {"opacity": 60, "position": [40, 20]}}));
        r.did("edit", json!({"op": "delete", "clips": [r.v(1, 1)]}));
    }),
    ("a node that was set before", |r| {
        r.person("grade_node", json!({"op": "add", "clip": r.v(0, 3), "kind": "corrector"}));
        let n = r.grade(3).nodes[1].id;
        r.did("param_set", json!({"target": format!("node:{}/{n}", r.id(3)), "values": {"exposure": 0.5}}));
        r.did("grade_node", json!({"op": "remove", "clip": r.v(0, 3), "nodes": [n]}));
    }),
    ("a mask that was set before", |r| {
        let w = masked(r, 3, 2);
        r.did("param_set", json!({"target": format!("window:{}", w[0]), "values": {"rotation": 30}}));
        r.did("grade_node", json!({"op": "window_remove", "window": format!("window:{}", w[0])}));
    }),
    ("an effect that was set before", |r| {
        let f = blurred(r, r.v(0, 3));
        let id = pn_views::effect_schema(&r.seq(), f).unwrap().defs.iter().find(|d| d.ty == pn_model::params::ParamType::Float).unwrap().id;
        r.did("param_set", json!({"target": format!("fx:{f}"), "values": {id: 7}}));
        r.did("fx", json!({"op": "remove", "fx": format!("fx:{f}")}));
    }),
    ("something is cut out to be put in elsewhere", |r| drop(r.did("edit", json!({"op": "cut", "clips": [r.v(3, 0)]})))),
    ("a bin", |r| {
        r.person("media_set", json!({"op": "bin_create", "name": "Old"}));
        let id = r.app.project().bins.last().unwrap().id;
        r.tries("media_set", json!({"op": "bin_remove", "bin": format!("bin:{id}")}));
    }),
    ("a timeline", |r| {
        let main = r.seq().id;
        r.person("timeline", json!({"op": "duplicate", "name": "Two"}));
        let p = r.app.project();
        let two = p.sequences.values().find(|q| q.id != main).unwrap().id;
        r.person("timeline", json!({"op": "activate", "name": "Main"}));
        r.tries("timeline", json!({"op": "delete", "timeline": format!("timeline:{two}")}));
    }),
    ("a bus", |r| {
        r.person("audio_bus", json!({"op": "add", "name": "Voices"}));
        r.tries("audio_bus", json!({"op": "remove", "bus": "Voices"}));
    }),
    ("a version of a grade", |r| {
        r.person("param_set", json!({"target": format!("node:{}/1", r.id(3)), "values": {"exposure": -0.6}}));
        r.person("grade_version", json!({"op": "add", "clip": r.v(0, 3), "name": "Second"}));
        r.tries("grade_version", json!({"op": "remove", "clip": r.v(0, 3), "index": 1}));
    }),
    ("all effects of a clip", |r| {
        (0..2).for_each(|_| drop(blurred(r, r.v(0, 3))));
        r.tries("fx", json!({"op": "clear", "target": r.v(0, 3)}));
    }),
    ("flags", |r| {
        r.person("flag", json!({"op": "add", "clips": [r.v(0, 3)], "colors": ["blue"]}));
        r.tries("flag", json!({"op": "clear", "clips": [r.v(0, 3)]}));
    }),
    ("captions, one by one", |r| [0, 0].into_iter().for_each(|i| drop(r.did("edit", json!({"op": "delete", "clips": [r.sub(i)]}))))),
    ("two transitions", |r| {
        let l = [format!("{}.head", r.v(0, 4)), format!("{}.head", r.v(0, 6))];
        r.person("transition", json!({"op": "set", "edits": l, "type": "cross_dissolve", "dur": "12f"}));
        r.did("transition", json!({"op": "remove", "edits": l}));
    }),
];
/// The same of an album of photos.
const GONE_PHOTOS: &[Deed] = &[
    ("a photo", |r| drop(r.did("edit", json!({"op": "delete", "clips": [r.v(0, 1)]})))),
    ("two photos", |r| drop(r.did("edit", json!({"op": "delete", "clips": [r.v(0, 1), r.v(0, 3)]})))),
    ("a mask of a photo", |r| {
        for k in 0..3 {
            r.person("photo", json!({"op": "mask", "ids": [r.v(0, 2)], "part": "radial", "points": [[0.3 + 0.2 * k as f64, 0.5], [0.4 + 0.2 * k as f64, 0.7]], "values": {"exposure": 0.3}}));
        }
        let n = r.seq().video[0].clips[2].grade.as_ref().unwrap().nodes.iter().filter(|n| !n.windows.is_empty()).nth(1).unwrap().id;
        r.did("grade_node", json!({"op": "remove", "clip": r.v(0, 2), "nodes": [n]}));
    }),
    ("what was done to a photo", |r| {
        r.person("photo", json!({"op": "edit", "ids": [r.v(0, 2)], "values": {"exposure": 0.4, "saturation": 70}}));
        r.did("photo", json!({"op": "reset", "ids": [r.v(0, 2)]}));
    }),
];
/// The keys that take something away, or put it back to nothing.
fn takes(m: &Move) -> bool {
    matches!(m.act, Act::Press(Some("object.remove" | "object.removeClose" | "object.cut" | "object.reset" | "range.remove" | "range.removeClose" | "gap.close" | "track.remove" | "clip.removeAttributes")))
}
/// The key that a card names, if it is one that takes something away.
fn named(r: &Rig) -> Option<Shortcut> {
    let (m, card) = (r.re().now()?.clone(), r.card());
    let Act::Press(Some(id)) = m.act else { return None };
    r.h.ui.cmds.shortcut(id).filter(|k| takes(&m) && card.order.contains(&k.label()))
}
/// **No card says ⌫ while something else is chosen than what is meant**: whoever presses the key at once has done what the agent did; and whoever chooses something else before is not told the key any more.
#[test]
fn no_key_while_something_else_is_chosen() {
    let (mut bad, mut taught, mut shown) = (vec![], vec![], vec![]);
    for size in [LAPTOP, SMALL] {
        for (album, (name, deed)) in GONE.iter().map(|d| (false, d)).chain(GONE_PHOTOS.iter().map(|d| (true, d))).filter(|d| wanted(d.1.0)) {
            let mut r = if album { Rig::album("gone", size, 6) } else { Rig::film("gone", size) };
            deed(&r);
            if !r.app.activity.log().iter().any(|o| o.changed()) {
                println!("{name}: nothing was done");
                continue;
            }
            r.open();
            let what = format!("{name} {}", size.0);
            let keys: Vec<usize> = (0..r.re().moves.len()).filter(|m| takes(&r.re().moves[*m]) && !r.re().moves[*m].told).collect();
            if keys.is_empty() {
                shown.push(what.clone())
            }
            for m in keys {
                // the key, as soon as the card is there
                if !r.to(m, true) || r.re().phase != Phase::Wait {
                    shown.push(what.clone());
                    continue;
                }
                let Some(key) = named(&r) else {
                    println!("{what}: «{}» names no key", r.card().order);
                    continue;
                };
                r.picture(&format!("gone-{}-{m}", what.replace(' ', "-")));
                let goal = r.re().now().unwrap().goal().unwrap();
                // whatever else is chosen meanwhile
                for other in ["a click on another clip", "Esc", "everything"] {
                    if !r.to(m, true) {
                        continue;
                    }
                    let chosen = r.re().now().unwrap().scene.select.clone();
                    let inner = r.re_mut().inner.as_mut().unwrap();
                    match other {
                        "Esc" => {
                            r.h.key("escape");
                        }
                        "everything" => {
                            r.h.event(Event::Command("selection.all".into()));
                        }
                        _ => {
                            let o = inner.s.seq().unwrap().video[0].clips.iter().map(|c| Obj::Clip(c.id)).find(|o| !chosen.contains(o)).unwrap();
                            inner.s.click(o, None)
                        }
                    }
                    (0..2).for_each(|_| r.settle());
                    if !r.re().follow {
                        continue;
                    }
                    // (the card may have come again that has it chosen; where it says the key, the right thing is chosen)
                    if let Some(k) = named(&r).filter(|_| r.re().phase == Phase::Wait && r.re().m == m) {
                        r.trace.borrow_mut().clear();
                        let from = r.copy();
                        r.key(k);
                        (0..2).for_each(|_| r.settle());
                        if let Some(p) = r.left(&from).filter(|p| !alike(p, &goal.1)) {
                            bad.push(format!("{what}: {other}, and the card says {} all the same: {:?}", k.label(), changes::between(&p, &goal.1).iter().take(3).map(|c| (&c.obj, &c.what)).collect::<Vec<_>>()))
                        }
                    }
                }
                r.to(m, true);
                r.trace.borrow_mut().clear();
                let from = r.copy();
                if !alike(&from, &goal.0) {
                    bad.push(format!("{what}: it does not stand where it begins"))
                }
                r.key(key);
                (0..2).for_each(|_| r.settle());
                match r.left(&from) {
                    Some(p) if alike(&p, &goal.1) => taught.push(what.clone()),
                    Some(p) => bad.push(format!("{what}: {} takes something else: {:?}", key.label(), changes::between(&p, &goal.1).iter().take(3).map(|c| (&c.obj, &c.what)).collect::<Vec<_>>())),
                    None => bad.push(format!("{what}: {} does nothing ({:?} {:?})", key.label(), r.re().phase, r.re().now().map(|m| m.scene.select.clone()))),
                }
            }
            r.leave()
        }
    }
    println!("taught: {taught:?}\nwithout a key: {shown:?}");
    assert!(std::env::var_os("B6").is_some() || taught.len() >= 40, "{}", taught.len());
    none(bad)
}
/// The same from the first card on, by hand: what is clicked is lit, and what the hand leaves is what the agent left.
#[test]
fn what_is_removed_by_hand() {
    let mut bad = vec![];
    for (album, (name, deed)) in GONE.iter().map(|d| (false, d)).chain(GONE_PHOTOS.iter().map(|d| (true, d))).filter(|d| wanted(d.1.0)) {
        for size in [LAPTOP, LARGE] {
            let mut r = if album { Rig::album("gone-by-hand", size, 6) } else { Rig::film("gone-by-hand", size) };
            deed(&r);
            if !r.app.activity.log().iter().any(|o| o.changed()) {
                println!("{name}: nothing was done");
                break;
            }
            if r.shown() {
                println!("{name}: only shown");
                break;
            }
            bad.extend(r.by_hand(&format!("{} {}", name, size.0)))
        }
    }
    none(bad)
}

// ------------------------------------------------------------------ numbers
use pn_commands::replay::{Fate, Step};
use pn_model::params::{ParamDef, ParamSchema, ParamType};
fn step(tool: &str, args: Value, before: &pn_model::ProjectRef, after: &pn_model::ProjectRef) -> Step {
    Step { calls: vec![0], tool: tool.into(), op: args["op"].as_str().unwrap_or("").into(), args, fate: Fate::Done, error: None, label: String::new(), more: 0, alike: false, turns: 0, part: None, states: Ok((before.clone(), after.clone())), pressed: false }
}
/// Values of several numbers.
fn several(d: &ParamDef) -> bool {
    matches!(d.ty, ParamType::Vec2 | ParamType::Vec3 | ParamType::Vec4)
}
/// What an agent set: the address, the value, which of its numbers.
type Asked = (String, &'static str, usize, Step);
/// Every number of the values of something that has several, each by itself.
fn asks(r: &Rig, target: &str, s: &'static ParamSchema, out: &mut Vec<Asked>) {
    for d in s.defs.iter().filter(|d| several(d)) {
        let mut v: Vec<f64> = d.def[..d.ty.comps()].iter().map(|x| *x as f64).collect();
        let _ = r.app.call(&Ctx { actor: "person", ..Ctx::none() }, "param_set", json!({"target": target, "values": {d.id: v}}));
        // (a round part of what its control goes through)
        let by = 10f64.powf(((d.smax - d.smin) as f64 / 4.0).log10().floor());
        for k in 0..v.len() {
            let before = r.app.project();
            v[k] = if v[k] + by <= d.smax as f64 { v[k] + by } else { v[k] - by };
            let a = json!({"target": target, "values": {d.id: v}});
            if r.app.call(&Ctx { actor: "person", ..Ctx::none() }, "param_set", a.clone()).is_ok() {
                out.push((target.into(), d.id, k, step("param_set", a, &before, &r.app.project())))
            }
        }
    }
}
/// The very number that a card is about is lit: whoever types there what the card says has set it and no other. Gives what is not right, what is only shown, how many are right.
fn numbers(r: &mut Rig, asked: Vec<Asked>) -> (Vec<String>, Vec<String>, usize) {
    let (mut bad, mut shown, mut good) = (vec![], vec![], 0);
    r.open();
    for part in asked.chunks(24) {
        r.re_mut().retell(part.iter().map(|a| a.3.clone()).collect());
        r.until("the lesson", |r| r.re().retold());
        r.settle();
        for (n, (target, id, k, _)) in part.iter().enumerate() {
            let what = format!("{target}.{id}[{k}]");
            if !wanted(&what) {
                continue;
            }
            let Some(m) = r.re().moves.iter().position(|x| x.step == n && !x.leads) else { continue };
            if matches!(r.re().moves[m].act, Act::Drag(_)) {
                continue;
            }
            // (what cannot be done by hand at all, and what is not on the screen)
            let never = r.re().moves[m].told;
            if !r.to(m, true) || r.re().phase != Phase::Wait {
                r.picture(&format!("shown-{}", what.replace([':', '/', '.'], "-")));
                shown.push(format!("{what}{}", if never { "" } else { " (is not there)" }));
                continue;
            }
            let (mv, card) = (r.re().now().unwrap().clone(), r.card());
            let Act::Set(c) = &mv.act else {
                bad.push(format!("{what}: {:?}", mv.act));
                continue;
            };
            let What::Value(p) = &c.what else { continue };
            let whole = changes::Change { what: What::Value(changes::part_of(p).0.into()), ..c.clone() };
            let t = r.re().inner.as_ref().unwrap().s.f.t;
            let goal = mv.goal().unwrap();
            let of = |p: &pn_model::Project| changes::value(p, &whole, t);
            let (Some(a), Some(b)) = (of(&goal.0), of(&goal.1)) else {
                bad.push(format!("{what}: it has no value"));
                continue;
            };
            r.picture(&format!("number-{}", what.replace([':', '/', '.'], "-")));
            let v = card.numbers.rsplit_once('→').map(|x| x.1.replace('−', "-").chars().filter(|c| c.is_ascii_digit() || "+-.".contains(*c)).collect::<String>()).unwrap_or_default();
            if card.numbers.matches('→').count() != 1 {
                bad.push(format!("{what}: «{}» {}", card.order, card.numbers));
                continue;
            }
            // (what is drawn as lit has the one number in it)
            let here = r.h.tree().nodes.iter().find(|n| n.path.ends_with("replay/here")).map(|n| n.rect);
            let own = whole.addr(goal.1.active().map(|q| &**q));
            let others: Vec<String> = r.h.tree().nodes.iter().filter(|n| n.role == Role::Number && n.visible.h > 8.0 && n.addr.starts_with(&own) && !n.path.contains("/timeline/")).filter(|n| here.is_some_and(|h| h.contains(n.visible.center()))).map(|n| n.path.clone()).collect();
            if others.len() > 1 {
                bad.push(format!("{what}: {} numbers are lit: {others:?}", others.len()))
            }
            r.trace.borrow_mut().clear();
            let from = r.copy();
            let lit = r.re().pointer().1.map(|l| r.h.tree().nodes.iter().rev().filter(|n| n.visible.contains(l.center()) && !n.path.starts_with("replay/") && n.role != Role::Scroll && n.role != Role::Panel).take(2).map(|n| format!("{:?} {} {}", n.role, n.path, n.addr)).collect::<Vec<_>>());
            if r.types(&v).is_none() {
                bad.push(format!("{what}: «{}» {v}: no number is lit ({lit:?})", card.order));
            } else {
                (0..2).for_each(|_| r.settle());
                match r.left(&from).and_then(|p| of(&p)) {
                    Some(x) if (0..4).all(|i| (x[i] - b[i]).abs() <= (0.02 * (a[i] - b[i]).abs()).max(1e-4 * b[i].abs()).max(1e-5)) => good += 1,
                    x => bad.push(format!("{what}: «{}» {v}: {x:?} for {b:?} from {a:?} ({lit:?})", card.order)),
                }
            }
            if r.h.ui.editing_text() || r.h.ui.any_popup() {
                r.h.key("escape");
                r.settle()
            }
        }
    }
    r.leave();
    (bad, shown, good)
}
/// A film in which an agent has done something, so that there is a replay.
fn begun(name: &str, size: (f32, f32)) -> Rig {
    let r = Rig::film(name, size);
    r.did("edit", json!({"op": "rename", "clips": [r.v(0, 0)], "name": "First"}));
    r
}
#[track_caller]
fn all_right((bad, shown, good): (Vec<String>, Vec<String>, usize), least: usize) {
    println!("{good} right; only shown: {shown:?}");
    none(bad);
    assert!(std::env::var_os("B6").is_some() || good >= least, "{good} of at least {least}")
}
/// **The very number is lit**, of every value of a clip, a title and a timeline that has several: the four sides of a crop, X and Y of a position, width and height.
#[test]
fn the_very_number_of_a_clip() {
    use pn_model::schemas as sc;
    let mut r = begun("numbers-clip", LAPTOP);
    let mut l = vec![];
    asks(&r, &r.v(1, 1), sc::clip_video(), &mut l);
    r.person("title", json!({"op": "add", "text": "北方", "at": 13, "dur": 2}));
    let t = r.seq().video.iter().flat_map(|t| &t.clips).find(|c| c.kind == pn_model::ClipKind::Title).unwrap().id;
    asks(&r, &format!("title:{t}"), sc::title(), &mut l);
    let x = numbers(&mut r, l);
    all_right(x, 20)
}
/// The same of effects, generators and transitions.
#[test]
fn the_very_number_of_an_effect() {
    use pn_model::schemas as sc;
    let mut r = begun("numbers-fx", LAPTOP);
    let mut l = vec![];
    for (n, s) in sc::VIDEO_FX.iter().filter(|s| s.defs.iter().any(several)).enumerate() {
        // (few to a clip, so that others of the same name are there too)
        let clip = r.v(0, n % 9);
        if r.app.call(&Ctx { actor: "person", ..Ctx::none() }, "fx", json!({"op": "add", "target": clip, "type": s.id})).is_err() {
            continue;
        }
        let f = r.seq().clip(clip[5..].parse().unwrap()).unwrap().fx.last().unwrap().id;
        asks(&r, &format!("fx:{f}"), s, &mut l)
    }
    let x = numbers(&mut r, l);
    all_right(x, 40)
}
/// The same on the Colour page: wheels, ranges of a key, what is cleaned up, masks.
#[test]
fn the_very_number_of_a_grade() {
    use pn_model::schemas as sc;
    let mut r = begun("numbers-grade", LAPTOP);
    let mut l = vec![];
    // (a key that is on: whoever changes one that is off switches it on)
    r.person("param_set", json!({"target": format!("node:{}/1", r.id(3)), "values": {"qual_on": true}}));
    asks(&r, &format!("node:{}/1", r.id(3)), sc::node(), &mut l);
    for (i, shape) in ["circle", "linear", "gradient"].iter().enumerate() {
        r.person("grade_node", json!({"op": "window_add", "clip": r.v(0, 4 + i), "node": 1, "shape": shape}));
        let w = r.grade(4 + i).nodes[0].windows[0].id;
        asks(&r, &format!("window:{w}"), sc::window(), &mut l)
    }
    let x = numbers(&mut r, l);
    all_right(x, 40)
}

/// Of a row with several values one is lit: what is drawn as lit holds the number of no other value. (An equaliser, volume and pan, fades.)
#[test]
fn one_value_of_a_row() {
    use pn_model::schemas as sc;
    let mut r = begun("rows", LAPTOP);
    for fx in ["eq", "compressor"] {
        r.person("fx", json!({"op": "add", "target": r.a(2, 0), "type": fx}));
    }
    let l: Vec<(u64, String)> = r.seq().audio[2].clips[0].afx.iter().map(|f| (f.id, f.kind.to_string())).collect();
    let mut of: Vec<(String, &'static ParamSchema)> = l.iter().map(|(id, k)| (format!("fx:{id}"), sc::audio_fx(k).unwrap())).collect();
    of.extend([(r.a(2, 0), sc::clip_audio()), (r.v(1, 1), sc::clip_video()), (format!("node:{}/1", r.id(3)), sc::node())]);
    let mut steps = vec![];
    for (target, s) in of {
        for d in s.defs.iter().filter(|d| matches!(d.ty, ParamType::Float | ParamType::Int | ParamType::Angle)) {
            let (before, v) = (r.app.project(), if d.def[0] < d.smax { d.def[0] + (d.smax - d.def[0]) * 0.25 } else { d.smin });
            let a = json!({"target": target, "values": {d.id: if d.ty == ParamType::Int { json!(v.round() as i64) } else { json!(v) }}});
            if r.app.call(&Ctx { actor: "person", ..Ctx::none() }, "param_set", a.clone()).is_ok() {
                steps.push((format!("{target}.{}", d.id), step("param_set", a, &before, &r.app.project())))
            }
        }
    }
    let (mut bad, mut good) = (vec![], 0);
    r.open();
    for part in steps.chunks(24) {
        r.re_mut().retell(part.iter().map(|a| a.1.clone()).collect());
        r.until("the lesson", |r| r.re().retold());
        r.settle();
        for (n, (what, _)) in part.iter().enumerate() {
            let Some(m) = r.re().moves.iter().position(|x| x.step == n && !x.leads && matches!(x.act, Act::Set(_)) && !x.told) else { continue };
            if !wanted(what) || !r.to(m, false) {
                continue;
            }
            let Some(here) = r.h.tree().nodes.iter().find(|n| n.path.ends_with("replay/here")).map(|n| n.rect) else {
                bad.push(format!("{what}: nothing is lit"));
                continue;
            };
            r.picture(&format!("row-{}", what.replace([':', '/', '.'], "-")));
            let Act::Set(c) = r.re().now().unwrap().act.clone() else { continue };
            let own = c.addr(r.re().now().unwrap().goal().unwrap().1.active().map(|q| &**q));
            let others: Vec<&str> = r.h.tree().nodes.iter().filter(|n| matches!(n.role, Role::Number | Role::Slider | Role::Knob) && n.visible.h > 8.0 && !n.addr.is_empty() && n.addr != own && here.contains(n.visible.center())).map(|n| n.addr.as_str()).collect();
            if others.is_empty() { good += 1 } else { bad.push(format!("{what}: lit with it: {others:?}")) }
        }
    }
    r.leave();
    println!("{good} alone");
    none(bad);
    assert!(std::env::var_os("B6").is_some() || good >= 60, "{good}")
}
/// Several numbers of one value: when one is right the next one is lit, in every window; one that was changed by mistake is lit at the end.
#[test]
fn several_numbers_one_after_the_other() {
    let mut bad = vec![];
    for size in [SMALL, LAPTOP, LARGE] {
        for (name, node, values) in [
            ("left and right", false, json!({"crop": [20, 10, 0, 0]})),
            ("left and below", false, json!({"crop": [20, 0, 0, 10]})),
            ("all four", false, json!({"crop": [20, 10, 8, 4]})),
            ("X and Y", false, json!({"position": [40, 25]})),
            ("both alike", false, json!({"anchor": [12, 12]})),
            ("red and blue", true, json!({"lift": [0.04, 0.0, 0.02, 0.0]})),
            ("all of a wheel", true, json!({"gain": [1.1, 1.1, 1.1, 1.2]})),
        ] {
            let mut r = Rig::film("numbers", size);
            let target = if node { format!("node:{}/1", r.id(3)) } else { r.v(1, 1) };
            r.did("param_set", json!({"target": target, "values": values}));
            bad.extend(r.by_hand(&format!("{name} {}", size.0)))
        }
    }
    // Y by mistake: X is still lit, and then Y
    let mut r = Rig::film("numbers", LAPTOP);
    r.did("param_set", json!({"target": r.v(1, 1), "values": {"position": [40, 0]}}));
    r.open();
    let m = r.re().moves.iter().position(|m| matches!(m.act, Act::Set(_))).unwrap();
    r.to(m, true);
    let lit = |r: &Rig| { let l = r.re().pointer().1.unwrap(); r.h.tree().nodes.iter().find(|n| n.role == Role::Number && l.contains(n.visible.center()) && n.addr.ends_with(".position")).map(|n| n.path.rsplit('/').next().unwrap().to_string()) };
    let y = r.h.tree().nodes.iter().find(|n| n.path.ends_with("/position/Y") && n.visible.h > 8.0).unwrap().visible.center();
    for (what, at, want) in [("at first", None, "X"), ("Y by mistake", Some((y, "30")), "X"), ("then X", Some((y, "")), "Y")] {
        match at {
            Some((p, "30")) => {
                r.double(p);
                r.h.event(Event::Edit(pn_ui::text::edit::EditCmd::SelectAll));
                r.h.text("30");
                r.settle();
                r.h.key("enter");
                (0..3).for_each(|_| r.settle())
            }
            Some(_) => {
                r.types("40");
                (0..3).for_each(|_| r.settle())
            }
            None => {}
        }
        if lit(&r).as_deref() != Some(want) {
            bad.push(format!("{what}: {:?} is lit for {want}", lit(&r)))
        }
    }
    r.types("0");
    (0..3).for_each(|_| r.settle());
    if r.re().phase == Phase::Wait {
        bad.push("both are right, and it waits".into())
    }
    r.leave();
    none(bad)
}
/// Several clips that get the same at once: three of them one after the other; seven, with more values than somebody sets one by one, are chosen together, and the number is that of the one that the inspector shows.
#[test]
fn a_number_of_several_clips() {
    let mut bad = vec![];
    for (name, values) in [("X", json!({"position": [40, 0]})), ("top", json!({"crop": [0, 0, 20, 0]}))] {
        let mut r = Rig::film("several", LAPTOP);
        r.did("param_set", json!({"targets": [r.v(1, 0), r.v(1, 1), r.v(2, 0)], "values": values}));
        bad.extend(r.by_hand(name))
    }
    let mut r = Rig::film("several", LAPTOP);
    let all: Vec<String> = (0..7).map(|i| r.v(0, i)).collect();
    r.did("param_set", json!({"targets": all, "values": {"position": [40, 0], "crop": [0, 0, 20, 0], "anchor": [0, 10], "rotation": 5}}));
    r.open();
    let together = r.re().moves.iter().filter(|m| matches!(m.act, Act::Set(_)) && m.scene.select.len() == 7).count();
    r.leave();
    assert_eq!(together, 4, "they are chosen together");
    bad.extend(r.by_hand("seven"));
    none(bad)
}

// ------------------------------------------------------------------ lists that scroll
fn lit_by(r: &Rig, i: usize, v: f64) {
    r.did("param_set", json!({"target": format!("node:{}/1", r.id(i)), "values": {"exposure": v}}));
}
/// Things in lists that do not fit into the window of a laptop: each can be pressed where it is lit, wherever the list was before.
const LISTS: &[Deed] = &[
    ("shots", |r| [8, 0, 7, 3, 6, 4].into_iter().for_each(|i| lit_by(r, i, 0.1 * (i + 1) as f64))),
    ("shots, one below the other", |r| (2..8).for_each(|i| lit_by(r, i, 0.1 * (i + 1) as f64))),
    ("masks", |r| {
        let w = masked(r, 3, 14);
        for (k, i) in [13, 0, 7, 3].into_iter().enumerate() {
            r.did("param_set", json!({"target": format!("window:{}", w[i]), "values": {"rotation": 10 * (k + 1)}}));
        }
    }),
    ("what is below in the values of a mask", |r| {
        let w = masked(r, 3, 2);
        r.did("param_set", json!({"target": format!("window:{}", w[1]), "values": {"opacity": 0.5, "softness": [0.1, 0.1, 0.1, 0.4]}}));
    }),
    ("nodes", |r| {
        (0..7).for_each(|_| drop(r.person("grade_node", json!({"op": "add", "clip": r.v(0, 3), "kind": "corrector"}))));
        let l: Vec<u64> = r.grade(3).nodes.iter().map(|n| n.id).collect();
        for (k, i) in [7, 0, 4].into_iter().enumerate() {
            r.did("param_set", json!({"target": format!("node:{}/{}", r.id(3), l[i]), "values": {"exposure": 0.2 * (k + 1) as f64}}));
        }
    }),
    ("effects of a clip", |r| {
        let l: Vec<u64> = (0..5).map(|_| blurred(r, r.v(0, 3))).collect();
        let id = pn_views::effect_schema(&r.seq(), l[0]).unwrap().defs.iter().find(|d| d.ty == ParamType::Float).unwrap().id;
        r.did("param_set", json!({"target": format!("fx:{}", l[4]), "values": {id: 7}}));
        r.did("param_set", json!({"target": r.v(0, 3), "values": {"opacity": 70}}));
        r.did("param_set", json!({"target": format!("fx:{}", l[2]), "values": {id: 9}}));
    }),
    ("what is cleaned up in a key", |r| {
        r.person("param_set", json!({"target": format!("node:{}/1", r.id(3)), "values": {"qual_on": true}}));
        r.did("param_set", json!({"target": format!("node:{}/1", r.id(3)), "values": {"qual_clean": [5.0, 0.0, 1.0, 12.0], "qual_hue": [0.3, 0.2, 0.1]}}));
    }),
    ("tabs behind the others", |r| {
        r.did("param_set", json!({"target": format!("node:{}/1", r.id(3)), "values": {"slice_blue": [10, 0, 0, 20]}}));
        r.did("param_set", json!({"target": format!("node:{}/1", r.id(3)), "values": {"blur": 4}}));
    }),
    ("an effect on the last track", |r| drop(r.did("fx", json!({"op": "add", "target": "track:A7", "type": "compressor"})))),
];
/// The same on the Photo page, in an album of eighteen.
const PHOTOS: &[Deed] = &[
    ("photos", |r| {
        for (k, i) in [17, 0, 9].into_iter().enumerate() {
            r.did("photo", json!({"op": "edit", "ids": [r.v(0, i)], "values": {"exposure": 0.2 * (k + 1) as f64}}));
        }
    }),
    ("what is below in a tab", |r| drop(r.did("photo", json!({"op": "edit", "ids": [r.v(0, 2)], "values": {"grain": 30, "vignette": -20, "blacks": -12}})))),
    ("masks of a photo", |r| {
        for k in 0..6 {
            r.person("photo", json!({"op": "mask", "ids": [r.v(0, 2)], "part": "radial", "points": [[0.2 + 0.1 * k as f64, 0.5], [0.3 + 0.1 * k as f64, 0.7]], "values": {"exposure": 0.1}}));
        }
        let l: Vec<u64> = r.seq().video[0].clips[2].grade.as_ref().unwrap().nodes.iter().filter(|n| !n.windows.is_empty()).map(|n| n.id).collect();
        assert_eq!(l.len(), 6);
        for (k, i) in [5, 0, 3].into_iter().enumerate() {
            r.did("param_set", json!({"target": format!("node:{}/{}", r.id(2), l[i]), "values": {"exposure": 0.2 * (k + 2) as f64}}));
        }
    }),
];
/// The fader that is lit is that of the track, wherever its strip is.
#[test]
fn the_fader_of_the_right_track() {
    let mut bad = vec![];
    for size in [SMALL, LAPTOP] {
        let mut r = Rig::film("faders", size);
        (0..4).for_each(|_| drop(r.person("track", json!({"op": "add", "kind": "audio"}))));
        for (t, v) in [(10, -4.0), (0, -3.0), (9, -2.0)] {
            r.did("param_set", json!({"target": format!("track:{}", r.seq().audio[t].id), "values": {"volume": v}}));
        }
        r.open();
        let sets: Vec<usize> = (0..r.re().moves.len()).filter(|m| matches!(r.re().moves[*m].act, Act::Set(_))).collect();
        assert_eq!(sets.len(), 3);
        for (m, t) in sets.into_iter().zip(["A11", "A1", "A10"]) {
            if !r.to(m, true) {
                bad.push(format!("{t} {}: only shown", size.0));
                continue;
            }
            r.picture(&format!("fader-{t}-{}", size.0));
            let l = r.re().pointer().1.unwrap_or_default();
            let on = r.h.tree().nodes.iter().find(|n| n.role == Role::Fader && n.visible.contains(l.center())).map(|n| (n.path.clone(), n.visible.w >= 0.8 * n.rect.w));
            if on.as_ref().is_none_or(|(p, whole)| !p.contains(&format!("strip.{t}/")) || !whole) {
                bad.push(format!("{t} {}: {on:?}", size.0))
            }
        }
        r.leave()
    }
    none(bad)
}
#[test]
fn lists_that_scroll() {
    let mut bad = vec![];
    for size in [SMALL, LAPTOP] {
        for (album, l) in [(false, LISTS), (true, PHOTOS)] {
            for (name, deed) in l.iter().filter(|d| wanted(d.0)) {
                let mut r = if album { Rig::album("lists", size, 18) } else { Rig::film("lists", size) };
                deed(&r);
                let what = format!("{name} {}", size.0);
                let t = Instant::now();
                let x = r.by_hand(&what);
                println!("{what}: {} ({:.0} s)", x.len(), t.elapsed().as_secs_f32());
                bad.extend(x);
                // (a mask is lit in the list of them, and not only in the picture)
                r.open();
                for m in (0..r.re().moves.len()).filter(|m| matches!(r.re().moves[*m].act, Act::Choose(Obj::Window(..)))).collect::<Vec<_>>() {
                    r.to(m, false);
                    if !r.re().placed() {
                        bad.push(format!("{what}, card {}: the mask is not lit in its list", m + 1))
                    }
                }
                r.leave()
            }
        }
    }
    none(bad)
}

// ------------------------------------------------------------------ sides of a mask, tracks, curves
/// One side of a mask that is soft by itself, two of them, the inside of a circle; and sides that are soft together again.
#[test]
fn sides_of_a_soft_mask() {
    let mut bad = vec![];
    let soft = |r: &Rig, shape: &str, had: [f64; 4], to: [f64; 4]| {
        r.person("grade_node", json!({"op": "window_add", "clip": r.v(0, 4), "node": 1, "shape": shape, "values": {"softness": had}}));
        let w = r.grade(4).nodes[0].windows[0].id;
        r.did("param_set", json!({"target": format!("window:{w}"), "values": {"softness": to}}));
    };
    let one = [0.1; 4];
    for (name, shape, had, to) in [
        ("left", "linear", one, [0.5, 0.1, 0.1, 0.1]),
        ("below", "linear", one, [0.1, 0.1, 0.1, 0.35]),
        ("left and above", "linear", one, [0.5, 0.1, 0.3, 0.1]),
        ("apart already", "linear", [0.2, 0.1, 0.1, 0.1], [0.2, 0.6, 0.1, 0.1]),
        ("together again", "linear", [0.2, 0.1, 0.3, 0.1], [0.4; 4]),
        ("all alike", "linear", one, [0.4; 4]),
        ("outside of a circle", "circle", one, [0.1, 0.5, 0.1, 0.1]),
    ] {
        for size in [SMALL, LARGE] {
            let mut r = Rig::film("soft", size);
            soft(&r, shape, had, to);
            bad.extend(r.by_hand(&format!("{name} {}", size.0)))
        }
    }
    none(bad)
}
/// In Try it yourself a clip on another track than the agent's is not right, at whatever time; on the agent's it is, also one that the hand made.
#[test]
fn a_track_is_hit_or_it_is_another() {
    let mut bad = vec![];
    for (what, sound, i, dtrack, hits) in [("V2 up by two", false, (1, 1), 2, [(1, false), (2, true)]), ("V4 onto a new one", false, (3, 0), 1, [(-1, false), (1, true)]), ("A4 down by one", true, (3, 0), 1, [(2, false), (1, true)]), ("A7 onto a new one", true, (6, 0), 1, [(-3, false), (1, true)])] {
        let mut r = Rig::film("track", LARGE);
        let id = if sound { r.a(i.0, i.1) } else { r.v(i.0, i.1) };
        r.did("edit", json!({"op": "move", "clips": [id], "dt": 3, "dtrack": dtrack}));
        for (by, right) in hits {
            r.open();
            let Some(m) = r.re().moves.iter().position(|m| matches!(m.act, Act::Carry(_))) else {
                bad.push(format!("{what}: it is not taught"));
                r.leave();
                continue;
            };
            if !r.to(m, true) {
                bad.push(format!("{what}: it is only shown"));
                r.leave();
                continue;
            }
            let copy = r.re().copy().unwrap().clone();
            copy.call(&Ctx { actor: "person", ..Ctx::none() }, "edit", json!({"op": "move", "clips": [id], "dt": 3, "dtrack": by})).unwrap_or_else(|e| panic!("{what}: {e:#}"));
            (0..4).for_each(|_| r.settle());
            let taken = r.re().phase != Phase::Wait;
            if taken != right {
                bad.push(format!("{what}, moved by {by}: {}", if taken { "taken for right" } else { "not taken for right" }))
            }
            r.leave()
        }
    }
    none(bad)
}
/// A curve of a photo, whichever call drew it: its points stand on the card and in the picture of the curve, and whoever drags them has it.
#[test]
fn a_curve_of_a_photo() {
    let mut bad = vec![];
    for size in [SMALL, LAPTOP] {
        for (name, curve, points) in [("all", "y", json!([[0, 0], [0.25, 0.32], [1, 1]])), ("red", "r", json!([[0, 0], [0.18, 0.12], [0.36, 0.42], [1, 1]]))] {
            let mut r = Rig::album("curve", size, 4);
            r.did("grade", json!({"op": "set_curve", "clips": [r.v(0, 1)], "curve": curve, "points": points}));
            r.open();
            let cards = r.re().moves.len();
            let mut words = vec![];
            for m in 0..cards {
                r.to(m, false);
                r.picture(&format!("curve-{name}-{}-{m}", size.0));
                let c = r.card();
                words.push(format!("{} {}", c.order, c.how))
            }
            r.leave();
            if !words.iter().any(|w| w.contains('→')) {
                bad.push(format!("{name} {}: no points: {words:?}", size.0))
            }
            bad.extend(r.by_hand(&format!("{name} {}", size.0)))
        }
    }
    none(bad)
}
/// The diamond beside a value of a clip is that of the clip, where an effect of it has a value of the same name.
#[test]
fn the_diamond_of_the_right_row() {
    use pn_model::schemas as sc;
    let mut bad = vec![];
    // effects that have what a clip has
    let twins: Vec<(&str, &str)> = ["opacity", "position", "rotation", "zoom"].into_iter().filter_map(|id| sc::VIDEO_FX.iter().find(|s| s.defs.iter().any(|d| d.id == id && !matches!(d.ty, ParamType::Choice | ParamType::Bool))).map(|s| (id, s.id))).collect();
    assert!(!twins.is_empty());
    for (id, fx) in twins {
        let mut r = Rig::film("diamond", LARGE);
        for _ in 0..2 {
            r.person("fx", json!({"op": "add", "target": r.v(1, 1), "type": fx}));
        }
        let d = sc::clip_video().def(id).unwrap();
        for (k, t) in [9.8, 10.8].into_iter().enumerate() {
            let v: Vec<f64> = d.def[..d.ty.comps()].iter().map(|x| *x as f64 * if k == 0 { 1.0 } else { 0.5 } + if d.def[0] == 0.0 { 20.0 * k as f64 } else { 0.0 }).collect();
            r.did("keyframe", json!({"op": "add", "target": r.v(1, 1), "param": id, "at": t, "value": if v.len() == 1 { json!(v[0]) } else { json!(v) }}));
        }
        if r.shown() {
            println!("{id} beside {fx}: only shown");
            continue;
        }
        bad.extend(r.by_hand(&format!("{id} beside {fx}")))
    }
    none(bad)
}
/// The same where the rows of both are seen: each has its own.
#[test]
fn two_rows_of_one_name() {
    use pn_model::schemas as sc;
    let mut r = Rig::film("rows-of-one-name", LARGE);
    let fx = sc::VIDEO_FX.iter().find(|s| s.defs.iter().any(|d| d.id == "opacity" && d.ty == ParamType::Float)).unwrap().id;
    (0..2).for_each(|_| drop(r.person("fx", json!({"op": "add", "target": r.v(1, 1), "type": fx}))));
    let clip = r.seq().video[1].clips[1].clone();
    r.sh.s.click(Obj::Clip(clip.id), None);
    (0..3).for_each(|_| r.settle());
    let rows = [format!("clip:{}.opacity", clip.id), format!("fx:{}.opacity", clip.fx[0].id), format!("fx:{}.opacity", clip.fx[1].id)];
    let dir = |n: &Node| n.path.rsplit_once('/').unwrap().0.to_string();
    let mut most = 0;
    for a in &rows {
        r.sh.s.choose(a);
        r.h.ui.set_subject(a);
        (0..6).for_each(|_| r.settle());
        let seen: Vec<(&String, String)> = rows.iter().filter_map(|a| r.h.tree().nodes.iter().find(|n| n.addr == *a && matches!(n.role, Role::Number | Role::Slider) && n.visible.h > 8.0 && n.path.contains("/inspector/")).map(|n| (a, dir(n)))).collect();
        most = most.max(seen.len());
        for (a, d) in seen {
            let found = replay::plan::find(r.h.tree(), &replay::plan::To::Diamond(a.clone()), Some(pn_views::layout::PanelId::Inspector)).map(dir);
            assert_eq!(found.as_ref(), Some(&d), "{a}")
        }
    }
    assert!(most > 1, "two of them are seen at once")
}
