//! Judge 48b: replay as a lesson, again . Wishes of this judge's own, as calls of a client of MCP, in a film that has several tracks (shots with their sound,
//! pictures over them, a title, music, somebody who speaks) and in an album. Every card is read in Chinese, its picture is saved; then it is done by a hand that knows nothing but the card: it presses
//! what is lit, where it is lit, presses the keys that the card names, drags along the arrow, types the numbers.
//!
//! `J48=name,name` takes some, `J48_PICTURES=folder` saves pictures.
#![allow(dead_code)]
use crate::mcp::server;
use pn_base::{Rect, Vec2, vec2};
use pn_commands::{App, Ctx};
use pn_mcp::TestClient;
use pn_mcp::testing::Setup;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::*;
use pn_views::replay::changes::What;
use pn_views::replay::lesson::{Act, Move, alike};
use pn_views::replay::{self, Card, Phase, Replay};
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct Rig {
    pub app: Arc<App>,
    pub sh: Shell,
    pub h: Headless,
    pub c: TestClient,
    pub wrong: std::cell::RefCell<Vec<String>>,
}
/// `J48_SIZE=1920x1080`: another window.
fn size() -> (f32, f32) {
    std::env::var("J48_SIZE").ok().and_then(|s| s.split_once('x').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?)))).unwrap_or((1440.0, 900.0))
}
fn here(p: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(p)
}
impl Rig {
    fn bare() -> Rig {
        set_thread_lang(Some(Lang::Zh));
        let app = App::new(pn_engine::Engine::new());
        let mut r = Rig { c: TestClient::with(&server(&app), Setup::modern().name("claude")), sh: Shell::new(app.clone()), h: Headless::new(size().0, size().1, 1.0), app, wrong: Default::default() };
        r.h.platform().inset = 84.0;
        r
    }
    /// Six shots with their sound, pictures over the second and the fourth, a title, music and a voice.
    pub fn film() -> Option<Rig> {
        let kit = here("media/kit");
        if !kit.join("manifest.json").exists() {
            return None;
        }
        let mut r = Rig::bare();
        r.person("project", json!({"op": "new", "name": "北方", "rate": "25", "size": [1920, 1080], "discard": true}));
        r.person("timeline", json!({"op": "create", "name": "成片", "rate": "25", "size": [1920, 1080], "video_tracks": 2, "audio_tracks": 4}));
        let files = ["HD/CLIP0002.MP4", "NIKON Z f/DSC_2102.MOV", "DJI Mini 4 Pro/DJI_20260903071544_0005_D.MP4", "SONY ILCE-7RM5/C0012.MP4", "HD/CLIP0001.MP4", "NIKON Z f/DSC_2101.MOV", "SONY ILCE-7RM5/C0014.MP4", "iPhone 17 Pro/IMG_4101.MOV", "Audio/narration-zh.wav", "Audio/music-travel-104bpm.wav", "Audio/sfx-whoosh.wav"];
        r.person("media_import", json!({"paths": files.iter().map(|f| kit.join(f)).collect::<Vec<_>>()}));
        for (f, d) in [("CLIP0002", 2.8), ("DSC_2102", 3.2), ("DJI_2026", 2.8), ("C0012", 3.0), ("CLIP0001", 3.0), ("DSC_2101", 2.4)] {
            let m = r.media(f);
            r.person("place", json!({"source": {"media": m, "in": 0.6, "duration": d}, "mode": "append"}));
        }
        for (f, at) in [("C0014", 1), ("IMG_4101", 3)] {
            let (m, t) = (r.media(f), r.start(at) + 0.6);
            r.person("place", json!({"source": {"media": m, "in": 1, "duration": 1.8, "audio": false}, "mode": "overwrite", "at": t, "track": "V2"}));
        }
        r.person("title", json!({"op": "add", "text": "北方", "at": 0.4, "dur": 2}));
        let end = r.seq().video[0].end().secs();
        let m = r.media("music");
        r.person("place", json!({"source": {"media": m, "in": 0, "duration": end}, "mode": "overwrite", "at": 0, "audio_track": "A2"}));
        let m = r.media("narration");
        r.person("place", json!({"source": {"media": m, "in": 0.5, "duration": 12}, "mode": "overwrite", "at": 4, "audio_track": "A3"}));
        r.sh.s.page = Page::Edit;
        r.settle();
        Some(r)
    }
    /// Photos of people and of cameras: two JPEG, two RAW.
    pub fn album() -> Option<Rig> {
        let files = ["crates/vision/tests/people/suit.jpg", "crates/vision/tests/people/long.jpg", "media/photos/6887.nef", "media/photos/7823.dng"].map(here);
        if !files.iter().all(|f| f.exists()) {
            return None;
        }
        let mut r = Rig::bare();
        r.person("project", json!({"op": "new", "name": "照片", "discard": true}));
        let o = r.person("media_import", json!({"paths": files}));
        let ids: Vec<String> = o["imported"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap().to_string()).collect();
        r.person("photo", json!({"op": "album", "name": "人", "ids": ids, "plain": true}));
        r.sh.s.page = Page::Photo;
        r.settle();
        Some(r)
    }
    pub fn person(&self, tool: &str, a: Value) -> Value {
        self.app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    pub fn media(&self, name: &str) -> String {
        self.app.project().media.iter().find(|m| m.1.name.starts_with(name)).map(|m| format!("media:{}", m.0)).unwrap_or_else(|| panic!("no {name}"))
    }
    pub fn seq(&self) -> pn_model::SequenceRef {
        self.app.project().active().unwrap().clone()
    }
    pub fn clip(&self, i: usize) -> u64 {
        self.seq().video[0].clips[i].id
    }
    pub fn at(&self, i: usize) -> String {
        format!("clip:{}", self.clip(i))
    }
    /// What lies over the shots.
    pub fn over(&self, i: usize) -> String {
        format!("clip:{}", self.seq().video[1].clips.iter().filter(|c| c.kind == pn_model::ClipKind::Media).nth(i).unwrap().id)
    }
    pub fn sound(&self, track: usize, i: usize) -> String {
        format!("clip:{}", self.seq().audio[track].clips[i].id)
    }
    pub fn start(&self, i: usize) -> f64 {
        self.seq().video[0].clips[i].start.secs()
    }
    pub fn node(&self, i: usize) -> String {
        format!("node:{}/1", self.clip(i))
    }
    /// A node more: its number.
    fn new_node(&self, clip: &str, label: &str) -> u64 {
        self.did("grade_node", json!({"op": "add", "clip": clip, "kind": "corrector", "label": label}));
        let id: u64 = clip[5..].parse().unwrap();
        self.seq().clip(id).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().id
    }
    /// A call of the assistant.
    pub fn did(&self, tool: &str, a: Value) -> Value {
        let r = if tool == "batch" { self.c.call(tool, a.clone()) } else { self.c.call("command_run", json!({"id": tool, "args": a.clone()})) };
        let r = r.map_err(|e| e.message).and_then(|r| if r.raw["isError"] == true { Err(r.raw.to_string()) } else { Ok(r.structured.unwrap_or_default()) });
        r.unwrap_or_else(|e| {
            self.wrong.borrow_mut().push(format!("{tool} {a}: {}", e.chars().take(700).collect::<String>()));
            Value::Null
        })
    }
    pub fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    pub fn settle(&mut self) {
        (0..8).for_each(|_| {
            self.step();
            std::thread::sleep(Duration::from_millis(1))
        });
    }
    pub fn pause(&mut self, secs: f32) {
        let t = Instant::now();
        while t.elapsed().as_secs_f32() < secs {
            let Rig { sh, h, .. } = self;
            h.step(0.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(Duration::from_millis(8));
        }
    }
    #[track_caller]
    pub fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let t = Instant::now();
        while !f(self) {
            let at = self.sh.replay.as_ref().map(|r| (r.m, r.phase, r.now().map(|m| m.act.clone())));
            assert!(t.elapsed() < Duration::from_secs(90), "{what} did not come ({at:?})");
            self.step();
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    pub fn re(&self) -> &Replay {
        self.sh.replay.as_ref().expect("a replay is open")
    }
    pub fn run(&mut self, script: &str) -> bool {
        let Rig { sh, h, .. } = self;
        script.lines().all(|l| h.run(l, &mut |ui: &mut Ui| sh.ui(ui)).is_ok())
    }
    pub fn click(&mut self, p: Vec2) {
        self.run(&format!("mouse {x} {y}\nwait 0.1\ndown {x} {y}\nup {x} {y}\nwait 0.1", x = p.x, y = p.y));
    }
    pub fn double(&mut self, p: Vec2) {
        self.run(&format!("mouse {} {}", p.x, p.y));
        for clicks in 1..=2 {
            self.h.event(Event::MouseDown { pos: p, button: MouseButton::Left, clicks });
            self.step();
            self.h.event(Event::MouseUp { pos: p, button: MouseButton::Left });
            self.step();
        }
        (0..2).for_each(|_| self.settle());
    }
    pub fn key(&mut self, k: Shortcut) {
        self.h.event(Event::Key { key: k.key, mods: k.mods, repeat: false });
        self.step();
        self.h.event(Event::KeyUp { key: k.key, mods: Mods::NONE });
        self.h.event(Event::Mods(Mods::NONE));
        self.settle()
    }
    pub fn drag(&mut self, way: &[Vec2], hold: &str) {
        let a = way[0];
        let mut l = vec![format!("mouse {} {}", a.x, a.y), "wait 0.1".into()];
        if !hold.is_empty() {
            l.extend([format!("keydown {hold}"), "wait 0.4".into()])
        }
        l.push(format!("down {} {}", a.x, a.y));
        for w in way.windows(2) {
            l.extend((1..=12).map(|i| w[0] + (w[1] - w[0]) * (i as f32 / 12.0)).map(|p| format!("mouse {} {}", p.x, p.y)));
        }
        let b = way[way.len() - 1];
        l.push(format!("up {} {}", b.x, b.y));
        if !hold.is_empty() {
            l.push(format!("keyup {hold}"))
        }
        l.push("wait 0.2".into());
        self.run(&l.join("\n"));
    }
    pub fn open(&mut self) {
        replay::show(&self.sh.s, "", None);
        self.until("the replay", |r| r.sh.replay.as_ref().is_some_and(|x| x.inner.is_some()) && r.h.ui.in_world());
    }
    pub fn leave(&mut self) {
        self.sh.replay.as_mut().unwrap().follow = false;
        self.settle();
        self.h.key("escape");
        self.until("the person's window", |r| r.sh.replay.is_none() && !r.h.ui.in_world());
    }
    fn picture(&mut self, name: &str) {
        let Some(d) = std::env::var_os("J48_PICTURES").map(PathBuf::from) else { return };
        std::fs::create_dir_all(&d).unwrap();
        self.pause(0.5);
        self.h.save_png(d.join(format!("{name}.png"))).unwrap();
    }
    /// Every card, as it is watched.
    pub fn cards(&mut self, name: &str) -> Vec<Seen> {
        self.open();
        let mut v = vec![];
        for m in 0..self.re().moves.len() {
            // (by Next, as somebody does who watches it)
            if m == 0 { self.sh.replay.as_mut().unwrap().turn(0) } else { self.sh.replay.as_mut().unwrap().next() }
            self.until(&format!("{name}: card {}", m + 1), |r| r.re().m == m && r.re().phase == Phase::Stand);
            self.settle();
            let lit = self.re().pointer().1;
            let at = lit.and_then(|l| self.h.tree().nodes.iter().rev().find(|n| n.visible.w > 0.0 && n.visible.contains(l.center()) && n.role != Role::Panel && !n.path.starts_with("replay/"))).map(|n| format!("{:?} {} [{}]", n.role, n.path, n.label)).unwrap_or_default();
            v.push(Seen { m: self.re().now().unwrap().clone(), card: self.re().card.clone().unwrap_or_default(), lit, at, placed: self.re().placed() });
            self.picture(&format!("{name}-{:02}", m + 1));
        }
        self.leave();
        v
    }
    /// What a card of their turn says, done. Gives how.
    fn does(&mut self) -> String {
        let m = self.re().now().unwrap().clone();
        let card = self.re().card.clone().unwrap_or_default();
        let lit = self.re().pointer().1;
        match &m.act {
            Act::Carry(_) | Act::Insert(_) | Act::Edge(_) | Act::Ripple(_) | Act::Roll(_) | Act::Drag(_) | Act::Draw(_) | Act::Stroke(_) | Act::Drop(..) | Act::Crop(..) | Act::Slip(_) | Act::Slide(_) | Act::Range(_) => {
                let way = self.re().way(&self.h.ui);
                if way.len() < 2 {
                    return "no arrow".into();
                }
                // (the key that the card says)
                let hold = match m.act {
                    Act::Slip(_) => "y",
                    Act::Slide(_) => "u",
                    Act::Range(_) => "shift+x",
                    _ => "",
                };
                self.drag(&way, hold);
                format!("dragged {way:?} {hold}")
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
                // what it says: press the button that is lit, the key that is named, or the menu
                if card.order.starts_with("点") && let Some(l) = lit {
                    self.click(l.center());
                    return format!("clicked what is lit for {id}");
                }
                if let Some(k) = card.key {
                    self.key(k);
                    return format!("key {}", k.label());
                }
                if [&card.order, &card.how, &card.or].iter().any(|t| t.contains("菜单")) {
                    self.h.event(Event::Command(id.to_string()));
                    self.settle();
                    return format!("menu {id}");
                }
                match (self.h.ui.cmds.shortcut(id), lit) {
                    (Some(k), _) if card.order.contains(&k.label()) || card.how.contains(&k.label()) || card.or.contains(&k.label()) => {
                        self.key(k);
                        format!("key {}", k.label())
                    }
                    (_, Some(l)) => {
                        self.click(l.center());
                        "clicked what is lit (the card says no key and no menu)".into()
                    }
                    _ => "NOTHING SAYS HOW".into(),
                }
            }
            Act::Take(..) | Act::Look(_) => {
                let Some(l) = lit else { return "nothing lit".into() };
                self.double(vec2(l.x + l.w.min(120.0) * 0.5, l.cy()));
                "double-clicked".into()
            }
            Act::Onto(_) => {
                self.h.event(Event::Command("object.pasteOnto".into()));
                (0..4).for_each(|_| self.settle());
                let done = self.h.tree().nodes.iter().find(|n| n.path.ends_with("/done")).map(|n| n.path.clone());
                format!("pasted onto: {}", done.is_some_and(|d| self.run(&format!("click {d}"))))
            }
            Act::Type(_, text, _) => {
                let Some(l) = lit else { return "nothing lit".into() };
                if !self.h.ui.editing_text() {
                    self.click(l.center());
                    self.settle()
                }
                if !self.h.ui.editing_text() {
                    self.double(l.center())
                }
                if !self.h.ui.editing_text() {
                    return "there is nothing to type into".into();
                }
                self.h.event(Event::Edit(pn_ui::text::edit::EditCmd::SelectAll));
                for (i, line) in text.split('\n').enumerate() {
                    if i > 0 {
                        self.h.text("\n");
                    }
                    self.h.text(line);
                }
                self.settle();
                let end = [&card.how, &card.or].iter().any(|t| t.contains("Esc"));
                self.h.key(if end { "escape" } else { "enter" });
                self.settle();
                format!("typed {text:?}, {}", if end { "Esc" } else { "Return" })
            }
            Act::Set(c) if matches!(&c.what, What::Value(id) if id.starts_with("curves.")) => {
                let What::Value(id) = &c.what else { unreachable!() };
                let key = id.trim_start_matches("curves.").to_string();
                let area = self.h.tree().nodes.iter().find(|n| n.role == Role::Curve && n.visible.w > 0.0 && n.addr.ends_with(&format!(".{id}"))).map(|n| n.visible);
                let Some(area) = area else { return "no such curve".into() };
                let pn_views::Obj::Node(k, node) = c.obj else { return "whose curve".into() };
                let of = |p: &pn_model::Project| -> Vec<[f32; 2]> {
                    let g = p.active().unwrap().clip(k).and_then(|c| c.grade.clone());
                    let v = g.and_then(|g| g.nodes.iter().find(|n| n.id == node).map(|n| serde_json::to_value(&n.curves).unwrap())).unwrap_or_default();
                    v[&key].as_array().into_iter().flatten().map(|p| [p[0].as_f64().unwrap() as f32, p[1].as_f64().unwrap() as f32]).collect()
                };
                let tone = matches!(key.as_str(), "y" | "r" | "g" | "b");
                let mut all = of(&m.states.as_ref().unwrap().1);
                all.sort_by_key(|p| (p[1] - if tone { p[0] } else { 0.5 }).abs() < 1e-4);
                for p in all.into_iter().filter(|p| !tone || (p[0] - p[1]).abs() > 1e-4) {
                    let now = of(&self.re().copy().unwrap().engine.doc.snapshot());
                    let y = on_line(&now, p[0], if tone { p[0] } else { 0.5 });
                    let at = |y: f32| vec2(area.x + p[0] * area.w, area.b() - y * area.h);
                    self.drag(&[at(y), at(p[1])], "")
                }
                "drawn".into()
            }
            Act::Set(_) | Act::Develop(_) => self.sets(&m, &card, lit),
            Act::Outline(_) | Act::Whole | Act::Others(_) => "(nothing a hand does)".into(),
            _ => {
                let Some(l) = lit else { return "nothing lit".into() };
                self.click(l.center());
                "clicked what is lit".into()
            }
        }
    }
    /// A value as the card has it: a list, a colour, a switch, numbers.
    fn sets(&mut self, m: &Move, card: &Card, lit: Option<Rect>) -> String {
        let Some(l) = lit else { return "nothing lit".into() };
        let digits = |s: &str| s.replace('−', "-").chars().filter(|c| c.is_ascii_digit() || "+-.:".contains(*c)).collect::<String>();
        let parts: Vec<(String, String)> = card.numbers.split(['，', '、']).filter_map(|p| p.rsplit_once('→').map(|x| (x.0.trim().to_string(), x.1.trim().to_string()))).collect();
        let tree = self.h.tree().nodes.clone();
        let inside = |n: &Node| n.visible.w > 0.0 && (l.contains(n.visible.center()) || n.visible.contains(l.center()));
        if let Some(d) = tree.iter().find(|n| n.role == Role::Dropdown && inside(n)) {
            let want = parts.first().map(|p| p.1.clone()).unwrap_or_default();
            self.click(d.visible.center());
            (0..3).for_each(|_| self.settle());
            let item = self.h.tree().nodes.iter().find(|n| matches!(n.role, Role::MenuItem | Role::Row) && n.label == want && n.visible.w > 0.0).map(|n| n.visible);
            let Some(i) = item else { return format!("the list has no “{want}”") };
            self.click(i.center());
            return format!("list: {want}");
        }
        if let Some(d) = tree.iter().find(|n| n.role == Role::Color && inside(n)) {
            let want = parts.first().map(|p| p.1.clone()).unwrap_or_default();
            self.click(d.visible.center());
            (0..4).for_each(|_| self.settle());
            let f = self.h.tree().nodes.iter().find(|n| n.path.ends_with("/hex") && n.visible.w > 0.0).map(|n| n.visible);
            let Some(f) = f else { return format!("no field for “{want}”") };
            self.double(f.center());
            self.h.event(Event::Edit(pn_ui::text::edit::EditCmd::SelectAll));
            self.h.text(&want);
            self.settle();
            self.h.key("enter");
            (0..3).for_each(|_| self.settle());
            self.h.key("escape");
            self.settle();
            return format!("colour: {want}");
        }
        let q = m.states.as_ref().and_then(|s| s.1.active().cloned());
        let addr = if let Act::Set(c) = &m.act { c.addr(q.as_deref()) } else { "-".into() };
        let mut nums: Vec<Rect> = tree.iter().filter(|n| n.role == Role::Number && n.visible.w > 0.0 && (n.addr == addr && !n.path.contains("/timeline/") || l.contains(n.visible.center()) || (n.visible.cy() - l.cy()).abs() < 4.0 && n.visible.x > l.x && n.visible.x < l.r() + 90.0)).map(|n| n.visible).collect();
        nums.sort_by(|a, b| a.x.total_cmp(&b.x));
        if nums.is_empty() && parts.is_empty() {
            self.click(l.center());
            return "pressed".into();
        }
        let wheel: Vec<(usize, Rect)> = tree.iter().filter(|n| n.role == Role::Number && n.visible.w > 0.0).filter_map(|n| Some((n.addr.strip_prefix(addr.as_str())?.strip_prefix('[')?.strip_suffix(']')?.parse().ok()?, n.visible))).collect();
        if !wheel.is_empty() {
            let names: Vec<usize> = parts.iter().map(|p| ["红", "绿", "蓝", "整体"].iter().position(|w| p.0.starts_with(w)).unwrap_or(0)).collect();
            nums = names.iter().filter_map(|k| wheel.iter().find(|w| w.0 == *k).map(|w| w.1)).collect()
        } else if parts.len() == 1 && nums.len() > 1 {
            // (one of several numbers: which, by its name)
            let k = ["X", "Y"].iter().position(|w| parts[0].0.starts_with(w)).or(["左", "右", "上", "下"].iter().position(|w| parts[0].0.starts_with(w)));
            if let Some(k) = k.filter(|k| *k < nums.len()) {
                nums = vec![nums[k]]
            }
        }
        let n = nums.len();
        for (k, (_, v)) in parts.iter().enumerate() {
            let v = digits(v);
            let Some(at) = nums.get(if parts.len() == n { k } else { 0 }) else { return format!("no number for {v}") };
            self.double(at.center());
            if !self.h.ui.editing_text() {
                return format!("{v} cannot be typed");
            }
            self.h.event(Event::Edit(pn_ui::text::edit::EditCmd::SelectAll));
            self.h.text(&v);
            self.settle();
            self.h.key("enter");
            self.settle()
        }
        format!("typed {parts:?} into {n} numbers")
    }
    /// The whole lesson by hand. Gives what did not come right.
    pub fn by_hand(&mut self, name: &str) -> Vec<String> {
        self.open();
        {
            let x = self.sh.replay.as_mut().unwrap();
            x.follow = true;
            x.turn(0)
        }
        let mut stuck = vec![];
        let all = self.re().moves.len();
        for _ in 0..6 * all + 10 {
            self.until(&format!("{name}: their turn"), |r| matches!(r.re().phase, Phase::Wait | Phase::End | Phase::Stand));
            (0..4).for_each(|_| self.settle());
            match self.re().phase {
                Phase::End => break,
                Phase::Wait => {}
                Phase::Stand => {
                    self.sh.replay.as_mut().unwrap().next();
                    self.settle();
                    continue;
                }
                _ => continue,
            }
            let at = self.re().m;
            let (m, order) = (self.re().now().unwrap().clone(), self.re().card.as_ref().map(|c| c.order.clone()).unwrap_or_default());
            let how = self.does();
            if std::env::var_os("J48_TRACE").is_some() {
                println!("      {} «{order}»: {how}", at + 1)
            }
            let t = Instant::now();
            while self.re().m == at && self.re().phase == Phase::Wait && t.elapsed() < Duration::from_secs(2) {
                self.step();
                std::thread::sleep(Duration::from_millis(2));
            }
            if self.re().m == at && self.re().phase == Phase::Wait {
                self.picture(&format!("{name}-stuck-{:02}", at + 1));
                let (now, want) = (self.re().copy().unwrap().engine.doc.snapshot(), m.states.clone().unwrap().1);
                let l = replay::changes::between(&now, &want);
                let says = self.re().card.as_ref().map(|c| [c.order.as_str(), &c.why, &c.numbers].join(" · ")).unwrap_or_default();
                stuck.push(format!("{}card {}: «{order}» {how}: {:?} | now it says {says}", if m.rough { "(rough) " } else { "" }, at + 1, l.iter().take(4).map(|c| (&c.obj, &c.what)).collect::<Vec<_>>()));
                if self.h.ui.editing_text() || self.h.ui.any_popup() {
                    self.h.key("escape");
                    self.settle()
                }
                self.run("click replay/replay.skip");
                self.settle()
            }
        }
        if self.re().phase != Phase::End {
            stuck.push(format!("it does not end ({:?})", self.re().phase))
        } else if !alike(&self.re().copy().unwrap().engine.doc.snapshot(), &self.app.project()) {
            stuck.push("it ends elsewhere".into())
        }
        self.leave();
        stuck
    }
}
#[derive(Clone, Debug)]
pub struct Seen {
    pub m: Move,
    pub card: Card,
    pub lit: Option<Rect>,
    pub at: String,
    pub placed: bool,
}
/// About where the line of a curve is.
fn on_line(v: &[[f32; 2]], x: f32, none: f32) -> f32 {
    let i = v.iter().position(|p| p[0] >= x);
    match i {
        _ if v.is_empty() => none,
        None => v[v.len() - 1][1],
        Some(0) => v[0][1],
        Some(i) => v[i - 1][1] + (v[i][1] - v[i - 1][1]) * (x - v[i - 1][0]) / (v[i][0] - v[i - 1][0]).max(1e-6),
    }
}
pub fn told(v: &[Seen]) -> String {
    let one = |s: &Seen| {
        let c = &s.card;
        let text = [&c.how, &c.or, &c.why, &c.numbers].iter().filter(|s| !s.is_empty()).map(|s| s.as_str()).collect::<Vec<_>>().join(" · ");
        let mark = format!("{}{}{}", if s.m.told { " [only shown]" } else { "" }, if s.m.rough { " [may differ]" } else { "" }, if s.lit.is_none() { " [nothing lit]" } else if !s.placed { " [lit elsewhere]" } else { "" });
        format!("{}{mark} | {text}{}   <- {}", c.order, c.key.map(|k| format!(" ⌨{}", k.label())).unwrap_or_default(), s.at)
    };
    v.iter().enumerate().map(|(i, s)| format!("\n   {:>2} (step {}) {}", i + 1, s.m.step + 1, one(s))).collect()
}
include!("judge48b_wishes.rs");
#[test]
#[ignore = "a tool: everything that is tried, to be read"]
pub fn all_of_them() {
    let only = std::env::var("J48").ok();
    let mut sum = [0usize; 4];
    for (name, asked, wish) in FILMS.iter().chain(CLOSER).chain(PHOTOS).filter(|w| only.as_ref().is_none_or(|o| o.split(',').any(|o| w.0.starts_with(o)))) {
        let t = Instant::now();
        let Some(mut r) = (if name.starts_with("p_") { Rig::album() } else { Rig::film() }) else { return println!("no media") };
        wish(&mut r);
        for w in r.wrong.borrow().iter() {
            println!("!! {name}: a call that is none: {w}")
        }
        if !r.app.activity.log().iter().any(|o| o.changed()) {
            println!("== {name} ({asked}): nothing was changed");
            continue;
        }
        let cards = r.cards(name);
        println!("== {name} ({asked}){}", told(&cards));
        let stuck = r.by_hand(name);
        println!("   by hand: {} stuck [{:.0} s]", stuck.len(), t.elapsed().as_secs_f32());
        stuck.iter().for_each(|s| println!("   !! {s}"));
        let steps: std::collections::BTreeSet<usize> = cards.iter().map(|c| c.m.step).collect();
        for k in steps {
            let l: Vec<&Seen> = cards.iter().filter(|c| c.m.step == k).collect();
            let first = cards.iter().position(|c| c.m.step == k).unwrap();
            let hit = |s: &String| s.strip_prefix("card ").and_then(|s| s.split(':').next()).and_then(|s| s.parse::<usize>().ok()).is_some_and(|i| (first + 1..=first + l.len()).contains(&i));
            sum[if l.iter().any(|c| c.m.told || c.m.act == Act::Whole) { 3 } else if l.iter().any(|c| c.m.rough) { 2 } else if stuck.iter().any(hit) { 1 } else { 0 }] += 1;
        }
    }
    println!("steps: {} taught and right by hand, {} taught and not, {} by their place, {} only shown", sum[0], sum[1], sum[2], sum[3]);
}
