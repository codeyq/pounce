//! b-replay5: lessons in a window of a laptop (1440 x 900) and in a large one (1920 x 1200), in a film of six tracks, done by a hand that knows the card alone : what is lit is
//! pressed where it is lit, keys are those that the card names, arrows are dragged along, numbers typed. `B5_PICTURES=folder` saves a picture of every card, `B5=name,name` takes some.
use pn_base::{Rect, Vec2, vec2};
use pn_commands::{App, Ctx};
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::*;
use pn_views::replay::changes::What;
use pn_views::replay::lesson::{Act, Move, alike};
use pn_views::replay::{self, Card, Phase, Replay};
use pn_views::{Page, Shell};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub struct Rig {
    pub app: Arc<App>,
    pub sh: Shell,
    pub h: Headless,
    files: Vec<PathBuf>,
    /// It drags slowly, and rests before it lets go.
    slow: bool,
    _home: pn_base::Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        for f in &self.files {
            let _ = std::fs::remove_file(f);
        }
    }
}
impl Rig {
    fn bare((w, high): (f32, f32)) -> Rig {
        set_thread_lang(Some(Lang::Zh));
        let _home = pn_base::Home::new();
        let app = App::new(pn_engine::Engine::new());
        let mut r = Rig { sh: Shell::new(app.clone()), h: Headless::new(w, high, 1.0), app, files: vec![], slow: false, _home };
        r.h.platform().inset = 84.0;
        r
    }
    /// Five shots of three seconds with their sound, two pictures over them, music, a voice; four tracks of sound.
    fn film(name: &str, size: (f32, f32)) -> Rig {
        let mut r = Rig::bare(size);
        r.person("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [640, 360], "discard": true}));
        r.person("timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [640, 360], "video_tracks": 2, "audio_tracks": 4}));
        let f = std::env::temp_dir().join(format!("pn-b-replay5-{name}-{}.wav", std::process::id()));
        pn_audio::offline::write_wav(&f, 48000, 1, 16, &(0..48000 * 20).map(|i| (i as f32 * 0.03).sin() * 0.2).collect::<Vec<f32>>()).unwrap();
        let o = r.person("media_import", json!({"paths": [f]}));
        r.files.push(f);
        let m = o["imported"][0]["id"].clone();
        for (i, n) in ["Alpha", "Bravo", "Charlie", "Delta", "Echo"].iter().enumerate() {
            let g = ["smpte_bars", "gradient", "solid"][i % 3];
            let v = r.person("place", json!({"source": {"kind": "generator", "generator": g, "duration": "3"}, "mode": "overwrite", "at": 3 * i, "track": "V1"}))["video"][0].clone();
            let a = r.person("place", json!({"source": {"media": m, "in": i, "duration": 3}, "mode": "overwrite", "at": 3 * i, "audio_track": "A1"}))["audio"][0].clone();
            r.person("edit", json!({"op": "link", "clips": [v, a]}));
            r.person("edit", json!({"op": "rename", "clips": [v], "name": n}));
        }
        for (at, n) in [(3.6, "Over one"), (9.6, "Over two")] {
            let v = r.person("place", json!({"source": {"kind": "generator", "generator": "gradient", "duration": "1.8"}, "mode": "overwrite", "at": at, "track": "V2"}))["video"][0].clone();
            r.person("edit", json!({"op": "rename", "clips": [v], "name": n}));
        }
        for (t, at, long) in [("A2", 0, 15), ("A3", 4, 9)] {
            r.person("place", json!({"source": {"media": m, "in": 0, "duration": long}, "mode": "overwrite", "at": at, "audio_track": t}));
        }
        r.sh.s.page = Page::Edit;
        r.settle();
        r
    }
    /// An album with four photos of a meadow.
    fn album(name: &str, size: (f32, f32)) -> Rig {
        let mut r = Rig::bare(size);
        r.person("project", json!({"op": "new", "name": "Photos", "discard": true}));
        let (w, h) = (900usize, 600usize);
        let px: Vec<[f32; 4]> = (0..w * h).map(|i| (i % w, i / w)).map(|(x, y)| if y < 260 { [0.35, 0.55, 0.85 - y as f32 / 900.0, 1.0] } else { [0.2, 0.42 + (x % 60) as f32 / 900.0, 0.18, 1.0] }).collect();
        let i = pn_media::Image { w: w as u32, h: h as u32, px, color_space: "srgb".into() };
        let mut ids = vec![];
        for k in 0..4 {
            let f = std::env::temp_dir().join(format!("pn-b-replay5-{name}-{k}-{}-{}.png", w as u32, std::process::id()));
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
    fn seq(&self) -> pn_model::SequenceRef {
        self.app.project().active().unwrap().clone()
    }
    fn clip(&self, i: usize) -> u64 {
        self.seq().video[0].clips[i].id
    }
    fn at(&self, i: usize) -> String {
        format!("clip:{}", self.clip(i))
    }
    fn over(&self, i: usize) -> String {
        format!("clip:{}", self.seq().video[1].clips[i].id)
    }
    fn start(&self, i: usize) -> f64 {
        self.seq().video[0].clips[i].start.secs()
    }
    fn node(&self, i: usize) -> String {
        format!("node:{}/1", self.clip(i))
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
        let n = if self.slow { 120 } else { 12 };
        for w in way.windows(2) {
            l.extend((1..=n).map(|i| w[0] + (w[1] - w[0]) * (i as f32 / n as f32)).map(|p| format!("mouse {} {}", p.x, p.y)));
        }
        if self.slow {
            l.push("wait 0.8".into())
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
        let Some(d) = std::env::var_os("B5_PICTURES").map(PathBuf::from) else { return };
        std::fs::create_dir_all(&d).unwrap();
        self.pause(0.5);
        self.h.save_png(d.join(format!("{name}.png"))).unwrap();
    }
    /// Every card, as it is watched.
    pub fn cards(&mut self, name: &str) -> Vec<Seen> {
        self.open();
        let mut v = vec![];
        let mut m = 0;
        while m < self.re().moves.len() {
            // (by Next, as somebody does who watches it)
            if m == 0 { self.sh.replay.as_mut().unwrap().turn(0) } else { self.sh.replay.as_mut().unwrap().next() }
            self.until(&format!("{name}: card {}", m + 1), |r| r.re().m == m && r.re().phase == Phase::Stand);
            self.settle();
            let lit = self.re().pointer().1;
            let at = lit.and_then(|l| self.h.tree().nodes.iter().rev().find(|n| n.visible.w > 0.0 && n.visible.contains(l.center()) && n.role != Role::Panel && !n.path.starts_with("replay/"))).map(|n| format!("{:?} {} [{}]", n.role, n.path, n.label)).unwrap_or_default();
            v.push(Seen { m: self.re().now().unwrap().clone(), card: self.re().card.clone().unwrap_or_default(), lit, at, placed: self.re().placed() });
            self.picture(&format!("{name}-{:02}", m + 1));
            m += 1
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
            Act::Pick { item, .. } => {
                let Some(l) = lit else { return "nothing lit".into() };
                self.click(l.center());
                (0..3).for_each(|_| self.settle());
                let at = self.h.tree().nodes.iter().find(|n| matches!(n.role, Role::MenuItem | Role::Row) && n.label == *item && n.visible.w > 0.0).map(|n| n.visible);
                let Some(i) = at else { return format!("the list has no “{item}”") };
                self.click(i.center());
                format!("list: {item}")
            }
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
        // (the rows below the wheel of a photo)
        let rows: Vec<Rect> = parts.iter().filter_map(|p| {
            let k = [("色相", "hue"), ("饱和度", "saturation"), ("亮度", "luminance")].iter().find(|k| p.0.starts_with(k.0))?.1;
            tree.iter().find(|n| n.path.ends_with(&format!("grading_{k}/value")) && n.visible.w > 0.0).map(|n| n.visible)
        }).collect();
        if addr.contains(".log_") && !parts.is_empty() && rows.len() == parts.len() {
            nums = rows
        } else if !wheel.is_empty() {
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
            if std::env::var_os("B5_TRACE").is_some() {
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


fn words(v: &[Seen]) -> String {
    v.iter().map(|s| format!("{} {} {} {}\n", s.card.order, s.card.how, s.card.or, s.card.why)).collect()
}
fn only_shown(v: &[Seen]) -> bool {
    v.iter().any(|s| s.m.told || s.m.act == Act::Whole)
}
const LAPTOP: (f32, f32) = (1440.0, 900.0);
const LARGE: (f32, f32) = (1920.0, 1200.0);
type Deed = (&'static str, fn(&Rig));
fn wanted(name: &str) -> bool {
    std::env::var("B5").map_or(true, |o| o.split(',').any(|o| name.starts_with(o)))
}
/// Each is taught in both windows, and comes to what the agent left: by a quick hand, and by one that is slow and rests before it lets go. `album`: of photos.
#[track_caller]
fn taught(deeds: &[Deed], album: bool) {
    let mut bad = vec![];
    for (name, f) in deeds.iter().filter(|d| wanted(d.0)) {
        for (size, slow) in [(LAPTOP, false), (LAPTOP, true), (LARGE, false)] {
            let what = format!("{name}-{}{}", size.0, if slow { "-slow" } else { "" });
            let mut r = if album { Rig::album(name, size) } else { Rig::film(name, size) };
            r.slow = slow;
            f(&r);
            if !slow {
                let v = r.cards(&what);
                if std::env::var_os("B5_TRACE").is_some() {
                    println!("{what}{}", told(&v))
                }
                if only_shown(&v) {
                    bad.push(format!("{what} is only shown:{}", told(&v)))
                }
                if v.iter().any(|s| s.m.rough) {
                    bad.push(format!("{what} was not tried out:{}", told(&v)))
                }
                if v.iter().any(|s| s.lit.is_none() && !matches!(s.m.act, Act::Others(_) | Act::Whole | Act::Press(_))) {
                    bad.push(format!("{what}: nothing is lit:{}", told(&v)))
                }
            }
            bad.extend(r.by_hand(&what).into_iter().map(|s| format!("{what}: {s}")))
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
const DRAGS: &[Deed] = &[
    ("fifth_before_fourth", |r| drop(r.did("edit", json!({"op": "move", "clips": [r.at(4)], "to": r.start(3), "mode": "insert"})))),
    ("last_second", |r| drop(r.did("edit", json!({"op": "move", "clips": [r.at(4)], "to": r.start(1), "mode": "insert"})))),
    ("over_later", |r| drop(r.did("edit", json!({"op": "move", "clips": [r.over(0)], "to": r.start(4) + 0.4})))),
    ("onto_v2", |r| drop(r.did("edit", json!({"op": "move", "clips": [r.at(4)], "dt": 0, "dtrack": 1, "linked": false})))),
    ("last_later", |r| drop(r.did("edit", json!({"op": "move", "clips": [r.at(4)], "dt": 1})))),
    ("voice_to_a4", |r| drop(r.did("edit", json!({"op": "move", "clips": [format!("clip:{}", r.seq().audio[2].clips[0].id)], "dt": 0, "dtrack": 1})))),
    ("voice_later", |r| drop(r.did("edit", json!({"op": "move", "clips": [format!("clip:{}", r.seq().audio[2].clips[0].id)], "dt": 1.2})))),
    ("voice_shorter", |r| drop(r.did("trim", json!({"op": "resize", "clip": format!("clip:{}", r.seq().audio[2].clips[0].id), "edge": "tail", "delta": "-25f"})))),
    ("over_shorter", |r| drop(r.did("trim", json!({"op": "resize", "clip": r.over(1), "edge": "head", "delta": "10f"})))),
    ("shot_shorter", |r| drop(r.did("trim", json!({"op": "ripple", "clip": r.at(1), "edge": "tail", "delta": "-12f"})))),
];
/// What is dragged comes right in a window of a laptop too, by a quick hand and by a slow one.
#[test]
fn drags_in_every_window() {
    taught(DRAGS, false)
}
fn captions(r: &Rig, all: &[(f64, &str)]) {
    for (at, t) in all {
        r.person("subtitle", json!({"op": "add", "text": t, "at": at, "dur": 1.6}));
    }
}
/// The person has a circle in the second node of the second shot.
fn circled(r: &Rig) -> (u64, u64) {
    r.person("grade_node", json!({"op": "add", "clip": r.at(1), "kind": "corrector"}));
    let n = r.seq().clip(r.clip(1)).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().id;
    r.person("grade_node", json!({"op": "window_add", "clip": r.at(1), "node": n, "shape": "circle"}));
    (n, r.seq().clip(r.clip(1)).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().windows[0].id)
}
const VALUES: &[Deed] = &[
    ("grade4", |r| drop(r.did("param_set", json!({"target": r.node(3), "values": {"exposure": -0.4, "contrast": 0.2, "saturation": 60, "highlights": -20}})))),
    ("grade7", |r| drop(r.did("param_set", json!({"target": r.node(0), "values": {"exposure": -0.4, "contrast": 0.2, "saturation": 60, "tint": 8, "temp": -12, "highlights": -20, "shadows": 12}})))),
    ("clip4", |r| drop(r.did("param_set", json!({"target": r.at(3), "values": {"opacity": 80, "rotation": 2, "zoom": [1.2, 1.2], "position": [20, 0]}})))),
    ("of_v2", |r| drop(r.did("param_set", json!({"target": r.over(0), "values": {"opacity": 50}})))),
    ("marks", |r| {
        for (t, n) in [(0.4, "出发"), (6.4, "山里"), (12.4, "海边")] {
            r.did("marker", json!({"op": "add", "at": t, "name": n}));
        }
    }),
];
/// Grades of as many values as assistants set at once; what lies on a track that is out of sight.
#[test]
fn values_are_taught_however_many() {
    taught(VALUES, false)
}
const MASKS: &[Deed] = &[
    ("turned_round", |r| {
        r.did("grade_node", json!({"op": "add", "clip": r.at(0), "kind": "corrector", "label": "暗角"}));
        let n = r.seq().clip(r.clip(0)).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().id;
        r.did("grade_node", json!({"op": "window_add", "clip": r.at(0), "node": n, "shape": "circle", "values": {"size": [0.42, 0.42]}, "invert": true}));
        r.did("param_set", json!({"target": format!("node:{}/{n}", r.clip(0)), "values": {"exposure": -0.8}}));
    }),
    ("turned_later", |r| {
        let (_, w) = circled(r);
        r.did("param_set", json!({"target": format!("window:{w}"), "values": {"invert": true}}));
    }),
    ("moves", |r| {
        r.did("grade_node", json!({"op": "window_add", "clip": r.at(1), "node": 1, "shape": "circle", "values": {"center": [0.2, 0.5]}}));
        let w = r.seq().clip(r.clip(1)).unwrap().grade.as_ref().unwrap().nodes[0].windows[0].id;
        for (d, x) in [(0.0, 0.2), (2.0, 0.8)] {
            r.did("keyframe", json!({"op": "add", "target": format!("window:{w}"), "param": "center", "at": r.start(1) + d, "value": [x, 0.5]}));
        }
    }),
    ("removed", |r| {
        let (_, w) = circled(r);
        r.did("grade_node", json!({"op": "window_remove", "window": format!("window:{w}")}));
    }),
];
/// Masks of a film: turned round, that move, removed.
#[test]
fn masks_are_taught() {
    taught(MASKS, false)
}
const OFTEN: &[Deed] = &[
    ("caption_corrected", |r| {
        captions(r, &[(0.4, "出发")]);
        let c = r.seq().subs[0].clips[0].id;
        r.did("subtitle", json!({"op": "set", "clip": format!("clip:{c}"), "text": "上路"}));
    }),
    ("captions_look", |r| {
        captions(r, &[(0.4, "出发"), (4.4, "山里"), (8.4, "海边"), (12.0, "回家")]);
        r.did("subtitle", json!({"op": "style", "track": "S1", "values": {"color": [1.0, 0.9, 0.2, 1.0], "size": 64}}));
    }),
    ("two_captions_look", |r| {
        captions(r, &[(0.4, "出发"), (4.4, "山里")]);
        r.did("subtitle", json!({"op": "style", "track": "S1", "values": {"size": 70}}));
    }),
    ("captions_boxed", |r| {
        captions(r, &[(0.4, "出发"), (4.4, "山里"), (8.4, "海边")]);
        r.did("subtitle", json!({"op": "style", "track": "S1", "preset": "boxed"}));
    }),
    ("compound_apart", |r| {
        let c = r.person("compound", json!({"op": "create", "clips": [r.at(1), r.at(2)], "name": "山"}));
        let _ = c;
        r.did("compound", json!({"op": "decompose", "clip": r.at(1)}));
    }),
    ("track_named", |r| drop(r.did("track", json!({"op": "set", "track": "A3", "values": {"name": "旁白"}})))),
];
/// What is asked for often: captions, a compound, the name of a track.
#[test]
fn what_is_asked_for_often() {
    taught(OFTEN, false)
}
const PHOTOS: &[Deed] = &[
    ("photo_turned_round", |r| drop(r.did("photo", json!({"op": "mask", "ids": [r.at(0)], "part": "radial", "points": [[0.5, 0.4], [0.75, 0.7]], "invert": true, "values": {"exposure": -0.7}})))),
    ("photo_less", |r| {
        r.did("photo", json!({"op": "mask", "ids": [r.at(0)], "part": "linear", "points": [[0.5, 0.02], [0.5, 0.6]], "values": {"exposure": -0.8}}));
        let n = r.seq().clip(r.clip(0)).unwrap().grade.as_ref().unwrap().nodes.last().unwrap().id;
        r.did("photo", json!({"op": "mask", "ids": [r.at(0)], "mask": format!("node:{}/{n}", r.clip(0)), "join": "subtract", "part": "radial", "points": [[0.5, 0.35], [0.66, 0.56]]}));
    }),
    ("photo_three", |r| drop(r.did("photo", json!({"op": "edit", "ids": [r.at(0), r.at(1), r.at(3)], "values": {"grain": 30, "vignette": -25}})))),
    ("photo_wheels", |r| drop(r.did("photo", json!({"op": "edit", "ids": [r.at(1)], "values": {"log_shadow": [-0.03, 0.0, 0.03, 0.0], "log_high": [0.04, 0.0, -0.04, 0.0]}})))),
];
/// Masks and wheels of photos.
#[test]
fn photos_are_taught() {
    taught(PHOTOS, true)
}
/// What an assistant does in one call of many parts is told part by part, or as the first of them and how many more; never as a call.
#[test]
fn calls_of_many_parts() {
    let end = |r: &Rig| r.seq().video[0].end().secs();
    let deeds: [(&str, Box<dyn Fn(&Rig) -> Vec<Value>>); 4] = [
        // (in turn: the first three are told, and that there are four more)
        ("in_turn", Box::new(|r| (0..5).flat_map(|i| [json!({"tool": "param_set", "args": {"target": r.node(i), "values": {"exposure": 0.1 * i as f64 + 0.1}}}), json!({"tool": "param_set", "args": {"target": r.at(i), "values": {"opacity": 90 - 5 * i}}}), json!({"tool": "fade", "args": {"op": "set", "clips": [r.at(i)], "in": format!("{}f", 4 + i)}})]).collect())),
        ("all_different", Box::new(move |r| {
            json!([
                {"tool": "param_set", "args": {"target": r.node(0), "values": {"exposure": 0.2}}},
                {"tool": "fade", "args": {"op": "set", "clips": [r.at(0)], "in": "12f"}},
                {"tool": "param_set", "args": {"target": r.node(1), "values": {"contrast": 0.2}}},
                {"tool": "transition", "args": {"op": "set", "edits": [format!("{}.head", r.at(1))], "type": "cross_dissolve", "dur": "8f"}},
                {"tool": "param_set", "args": {"target": r.at(2), "values": {"opacity": 80}}},
                {"tool": "marker", "args": {"op": "add", "at": 4.0, "name": "一"}},
                {"tool": "param_set", "args": {"target": r.node(2), "values": {"saturation": 60}}},
                {"tool": "fx", "args": {"op": "add", "target": r.at(3), "type": "vignette"}},
                {"tool": "param_set", "args": {"target": r.node(3), "values": {"tint": 6}}},
                {"tool": "title", "args": {"op": "add", "text": "海", "at": 6.2, "dur": 1.6}},
                {"tool": "param_set", "args": {"target": r.node(4), "values": {"exposure": -0.2}}},
                {"tool": "param_set", "args": {"target": r.at(4), "values": {"rotation": 2}}},
                {"tool": "fade", "args": {"op": "set", "clips": [r.at(4)], "out": "12f"}},
                {"tool": "marker", "args": {"op": "add", "at": end(r) - 1.0, "name": "尾"}},
            ])
            .as_array()
            .unwrap()
            .clone()
        })),
        // (each names what another one made)
        ("naming", Box::new(|_| {
            (0..7).flat_map(|i| [json!({"tool": "title", "args": {"op": "add", "text": format!("第 {i} 段"), "at": 0.2 + 2.0 * i as f64, "dur": 1.2}}), json!({"tool": "param_set", "args": {"target": format!("${}.clip", 2 * i), "values": {"opacity": 60 + i}}})]).collect()
        })),
        ("pair", Box::new(|_| [1.0, 7.0].iter().map(|t| json!({"tool": "place", "args": {"source": {"kind": "generator", "generator": "solid", "duration": "1"}, "mode": "overwrite", "at": t, "track": "V2"}})).collect())),
    ];
    let mut bad = vec![];
    for (name, f) in deeds.iter().filter(|d| wanted(d.0)) {
        let mut r = Rig::film(name, LAPTOP);
        let ops = f(&r);
        let n = ops.len();
        r.did("batch", json!({"ops": ops, "label": "Finish"}));
        let v = r.cards(name);
        let steps = v.iter().map(|s| s.m.step).max().unwrap() + 1;
        println!("{name}: {n} parts, {steps} steps{}", told(&v));
        if words(&v).contains("批处理") || words(&v).contains("供程序使用") || words(&v).contains("Finish") {
            bad.push(format!("{name} is told as a call:{}", told(&v)))
        }
        if steps < 2 {
            bad.push(format!("{name}: {n} parts are one step:{}", told(&v)))
        }
        bad.extend(r.by_hand(name).into_iter().filter(|s| !s.starts_with("(rough)")).map(|s| format!("{name}: {s}")))
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// What only a program can do is shown, and nobody waits for it in Try it yourself.
#[test]
fn nobody_waits_for_what_no_hand_does() {
    let mut r = Rig::film("only", LAPTOP);
    captions(&r, &[(0.4, "出发")]);
    r.did("subtitle", json!({"op": "language", "track": "S1", "language": "zh"}));
    r.did("param_set", json!({"target": r.at(1), "values": {"opacity": 50}}));
    let stuck = r.by_hand("only");
    assert!(stuck.is_empty(), "{}", stuck.join("\n"));
}
/// Cards of calls that were refused have no words of another language.
#[test]
fn refusals_in_words_of_people() {
    let mut r = Rig::film("refused", LAPTOP);
    let (_, w) = circled(&r);
    let fails = [("keyframe", json!({"op": "add", "target": format!("window:{w}"), "param": "radius", "at": r.start(1), "value": 3})), ("grade_node", json!({"op": "window_add", "clip": r.at(0), "node": 1, "shape": "circle", "values": {"radius": 3}})), ("grade_node", json!({"op": "window_set", "window": format!("window:{w}"), "values": {"radius": 3}})), ("timeline", json!({"op": "settings", "values": {"colour": 3}})), ("param_set", json!({"target": format!("window:{w}"), "values": {"radius": 3}})), ("param_set", json!({"target": r.at(1), "values": {"brightness": 3}})), ("fx", json!({"op": "add", "target": r.at(1), "type": "no_such_effect"})), ("trim", json!({"op": "ripple", "clip": "clip:99999", "edge": "tail", "delta": "5f"}))];
    r.did("param_set", json!({"target": r.at(1), "values": {"opacity": 50}}));
    for (tool, a) in fails {
        assert!(r.app.call(&Ctx { actor: "agent:claude", ..Ctx::none() }, tool, a).is_err());
    }
    let v = r.cards("refused");
    println!("{}", told(&v));
    let english = |s: &str| s.split(|c: char| !c.is_ascii_alphabetic()).filter(|w| w.len() > 2).count() > 1;
    let bad: Vec<&Seen> = v.iter().filter(|s| english(&s.card.why) || english(&s.card.order)).collect();
    assert!(bad.is_empty(), "{}", told(&bad.into_iter().cloned().collect::<Vec<_>>()));
}
/// Photos that are to be clicked stay free of the card.
#[test]
fn the_card_covers_nothing_that_is_clicked() {
    for size in [LAPTOP, LARGE] {
        let mut r = Rig::album("free", size);
        r.did("photo", json!({"op": "edit", "ids": [r.at(0), r.at(1), r.at(3)], "values": {"grain": 30}}));
        r.open();
        let k = r.re().moves.iter().position(|m| matches!(m.act, Act::Also(_))).expect("others are clicked too");
        r.sh.replay.as_mut().unwrap().turn(k);
        r.until("the card", |r| r.re().phase == Phase::Stand);
        r.settle();
        r.picture(&format!("free-{}", size.0));
        let others = r.re().others(&r.h.ui);
        let card = r.h.tree().nodes.iter().find(|n| n.path.ends_with("replay/line")).map(|n| n.rect).expect("the card");
        assert_eq!(others.len(), 2);
        assert!(others.iter().all(|o| { let i = o.intersect(&card); i.w <= 0.0 || i.h <= 0.0 }), "{others:?} {card:?}");
        r.leave()
    }
}
/// The clip that the agent was told to move is the one that is dragged, and not all those that made room for it.
#[test]
fn what_was_named_is_dragged() {
    for (name, to) in [("fifth", 3), ("second", 1), ("first", 0)] {
        let mut r = Rig::film(name, LAPTOP);
        let id = r.clip(4);
        r.did("edit", json!({"op": "move", "clips": [r.at(4)], "to": r.start(to), "mode": "insert"}));
        let v = r.cards(name);
        assert!(v.iter().any(|s| s.m.act == Act::Insert(id)), "{}", told(&v));
    }
}
/// A shot far down the list of them on the Colour page is brought into sight, also where another picture lies over it.
#[test]
fn a_shot_that_is_out_of_sight_among_the_others() {
    let mut r = Rig::film("far", LAPTOP);
    for i in 5..30 {
        r.person("place", json!({"source": {"kind": "generator", "generator": "gradient", "duration": "3"}, "mode": "overwrite", "at": 3 * i, "track": "V1"}));
    }
    // (it begins before the shot, and lies over all of it: what is current is the one above it in the list)
    r.person("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "4"}, "mode": "overwrite", "at": 65.4, "track": "V2"}));
    r.did("param_set", json!({"target": r.node(22), "values": {"exposure": -0.4}}));
    let v = r.cards("far");
    assert!(v.iter().filter(|s| matches!(s.m.act, Act::Choose(_))).all(|s| s.lit.is_some() && s.at.contains("/shots/")), "{}", told(&v));
    let stuck = r.by_hand("far");
    assert!(stuck.is_empty(), "{}", stuck.join("\n"));
}
/// The style of captions is set where it belongs: the track is pressed, on the page where films are cut, and each value is set once (b-face7).
#[test]
fn captions_are_styled_on_their_track() {
    let mut r = Rig::film("styled", LAPTOP);
    captions(&r, &[(0.4, "出发"), (4.4, "山里"), (8.4, "海边"), (12.0, "回家")]);
    r.did("subtitle", json!({"op": "style", "track": "S1", "values": {"color": [1.0, 0.9, 0.2, 1.0], "size": 64}}));
    let t = pn_views::Obj::Track(r.seq().subs[0].id);
    let v = r.cards("styled");
    let of = |s: &Seen| match &s.m.act {
        Act::Choose(o) => format!("choose {}", *o == t),
        Act::Set(c) => format!("set {} {:?}", c.obj == t, c.what),
        a => format!("{a:?}"),
    };
    let acts: Vec<String> = v.iter().map(of).collect();
    assert_eq!(acts, ["choose true", "set true Value(\"color\")", "set true Value(\"size\")"], "{}", told(&v));
    assert!(v.iter().all(|s| s.m.scene.page == Page::Edit), "{}", told(&v));
}
/// Only the picture, or only the sound, of a recording: one command with its key, where the tracks of the other half had to be switched off and on again (b-face7).
#[test]
fn one_half_of_a_recording() {
    let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/kit/HD/CLIP0001.MP4");
    if !f.is_file() {
        return;
    }
    let mut bad = vec![];
    for (name, a) in [
        ("picture_behind", json!({"source": {"audio": false}, "mode": "append"})),
        ("picture_over", json!({"source": {"audio": false}, "mode": "on_top", "at": 6})),
        ("picture_in", json!({"source": {"audio": false}, "mode": "insert", "at": 6})),
        ("sound_behind", json!({"source": {"video": false}, "mode": "append"})),
        ("sound_over", json!({"source": {"video": false}, "mode": "overwrite", "at": 3})),
    ] {
        for size in [LAPTOP, LARGE].into_iter().filter(|_| wanted(name)) {
            let what = format!("{name}-{}", size.0);
            let mut r = Rig::film(name, size);
            let mut a = a.clone();
            a["source"]["media"] = r.person("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
            r.did("place", a);
            let v = r.cards(&what);
            if only_shown(&v) || v.len() > 4 || v.iter().any(|s| matches!(s.m.act, Act::Press(Some(id)) if id.starts_with("target."))) {
                bad.push(format!("{what}: {}", told(&v)))
            }
            bad.extend(r.by_hand(&what).into_iter().map(|s| format!("{what}: {s}")))
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
