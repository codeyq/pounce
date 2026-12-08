//! b-replay4: lessons as a hand does them. What an agent did is replayed in Try it yourself, and done with the mouse and the keyboard where the cards point; what comes of it must be what the agent left.
//! . `B4_PICTURES=folder` saves a picture of every card that is walked through.
use pn_base::{Rect, Vec2, vec2};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::ProjectRef;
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

struct Rig {
    sh: Shell,
    h: Headless,
    app: Arc<App>,
    /// Files of the test, for the end of it.
    files: Vec<PathBuf>,
    _home: pn_base::Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        for f in &self.files {
            let _ = std::fs::remove_file(f);
        }
    }
}
fn by(app: &App, who: &str, tool: &str, a: Value) -> Value {
    app.call(&Ctx { actor: who, ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
/// One card as it is seen.
#[derive(Clone, Debug)]
struct Seen {
    m: Move,
    card: Card,
    lit: Option<Rect>,
    /// What lies in the middle of what is lit.
    at: String,
}
impl Rig {
    fn bare() -> Rig {
        set_thread_lang(Some(Lang::Zh));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        let mut h = Headless::new(1440.0, 900.0, 1.0);
        h.platform().inset = 84.0;
        Rig { sh: Shell::new(app.clone()), h, app, files: vec![], _home }
    }
    /// Four clips of four seconds, one after the other.
    fn new() -> Rig {
        let mut r = Rig::bare();
        r.person("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [640, 360], "discard": true}));
        r.person("timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [640, 360], "audio_tracks": 2}));
        for g in ["smpte_bars", "gradient", "solid", "smpte_bars"] {
            r.person("place", json!({"source": {"kind": "generator", "generator": g, "duration": "4"}, "mode": "append"}));
        }
        for (i, n) in ["Alpha", "Bravo", "Charlie", "Delta"].iter().enumerate() {
            r.person("edit", json!({"op": "rename", "clips": [r.clip(i)], "name": n}));
        }
        r.sh.s.page = Page::Edit;
        r.settle();
        r
    }
    /// The same with a voice of ten seconds on A1, in three pieces.
    fn with_sound(name: &str) -> Rig {
        let mut r = Rig::new();
        let f = std::env::temp_dir().join(format!("pn-b-replay4-{name}-{}.wav", std::process::id()));
        pn_audio::offline::write_wav(&f, 48000, 1, 16, &(0..48000 * 14).map(|i| (i as f32 * 0.03).sin() * 0.2).collect::<Vec<f32>>()).unwrap();
        let o = r.person("media_import", json!({"paths": [f]}));
        r.files.push(f);
        let m = o["imported"][0]["id"].clone();
        for (at, from) in [(0, 1), (4, 5), (8, 9)] {
            r.person("place", json!({"source": {"media": m, "in": from, "duration": 4}, "mode": "overwrite", "at": at, "audio_track": "A1"}));
        }
        r.settle();
        r
    }
    /// An album with photos.
    fn photo(name: &str, n: usize) -> Rig {
        let mut r = Rig::bare();
        r.person("project", json!({"op": "new", "name": "Photos", "discard": true}));
        let mut ids = vec![];
        for k in 0..n {
            // (the third one stands upright)
            let (w, h) = if k == 2 { (600usize, 900usize) } else { (900, 600) };
            let px: Vec<[f32; 4]> = (0..w * h)
                .map(|i| (i % w, i / w))
                .map(|(x, y)| {
                    // (a meadow below a sky, with a round thing in it)
                    let far = ((x as f32 - 540.0).powi(2) + (y as f32 - 330.0).powi(2)).sqrt();
                    if far < 90.0 { [0.75, 0.35, 0.2 + k as f32 * 0.1, 1.0] } else if y < 260 { [0.35, 0.55, 0.85 - y as f32 / 900.0, 1.0] } else { [0.2, 0.42 + (x % 60) as f32 / 900.0, 0.18, 1.0] }
                })
                .collect();
            let i = pn_media::Image { w: w as u32, h: h as u32, px, color_space: "srgb".into() };
            let f = std::env::temp_dir().join(format!("pn-b-replay4-{name}-{k}-{}.png", std::process::id()));
            std::fs::write(&f, pn_media::encode_image(&i, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
            let o = r.person("media_import", json!({"paths": [f]}));
            r.files.push(f);
            ids.push(o["imported"][0]["id"].clone());
        }
        r.person("photo", json!({"op": "album", "name": "草地", "ids": ids}));
        r.sh.s.page = Page::Photo;
        r.settle();
        r
    }
    /// Camera RAW comes into the album.
    fn raw(&mut self) {
        // (beside the first of its own photos: tests run side by side)
        let f = self.files[0].with_extension("dng");
        let px = (0..360 * 240usize).map(|k| if k / 360 < 100 { [0.2, 0.4, 0.6] } else { [0.15, 0.3, 0.1] }.map(half::f16::from_f32)).collect();
        let says = [("camera.make", "NIKON CORPORATION"), ("camera.model", "NIKON Z f")].map(|(k, v)| (k.to_string(), v.to_string())).into_iter().collect();
        std::fs::write(&f, pn_media::dng(&pn_media::Light { w: 360, h: 240, px, full: 1.0, kelvin: 5000.0, tint: 0.0 }, &pn_media::Dng { says, ..Default::default() }).unwrap()).unwrap();
        let o = self.person("media_import", json!({"paths": [f]}));
        self.files.push(f);
        let q = self.app.project().active().unwrap().id;
        self.person("photo", json!({"op": "album", "album": format!("timeline:{q}"), "ids": [o["imported"][0]["id"]]}));
        self.settle()
    }
    fn person(&self, tool: &str, a: Value) -> Value {
        by(&self.app, "person", tool, a)
    }
    fn agent(&self, tool: &str, a: Value) -> Value {
        by(&self.app, "agent:claude", tool, a)
    }
    fn id(&self, i: usize) -> pn_base::Id {
        self.app.project().active().unwrap().video[0].clips[i].id
    }
    fn clip(&self, i: usize) -> String {
        format!("clip:{}", self.id(i))
    }
    fn sound(&self, i: usize) -> String {
        format!("clip:{}", self.app.project().active().unwrap().audio[0].clips[i].id)
    }
    fn node(&self, i: usize) -> String {
        format!("node:{}/1", self.id(i))
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..8 {
            self.step();
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}")
        }
    }
    #[track_caller]
    fn until(&mut self, what: &str, f: impl Fn(&Rig) -> bool) {
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(40) {
            self.step();
            if f(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let at = self.sh.replay.as_ref().map(|r| (r.m, r.phase, r.now().map(|m| m.act.clone())));
        panic!("{what} did not come: {at:?}");
    }
    fn re(&self) -> &Replay {
        self.sh.replay.as_ref().expect("a replay is open")
    }
    fn copy(&self) -> ProjectRef {
        self.re().copy().unwrap().engine.doc.snapshot()
    }
    fn begin(&mut self) {
        replay::show(&self.sh.s, "", None);
        self.until("the replay", |r| r.sh.replay.as_ref().is_some_and(|r| r.inner.is_some()) && r.h.ui.in_world());
    }
    fn leave(&mut self) {
        self.sh.replay.as_mut().unwrap().follow = false;
        self.settle();
        self.h.key("escape");
        self.until("the person's window", |r| r.sh.replay.is_none() && !r.h.ui.in_world());
    }
    fn picture(&mut self, name: &str) {
        let Some(d) = std::env::var_os("B4_PICTURES").map(PathBuf::from) else { return };
        std::fs::create_dir_all(&d).unwrap();
        let t = Instant::now();
        while t.elapsed().as_secs_f32() < 0.5 {
            let Rig { sh, h, .. } = self;
            h.step(0.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(Duration::from_millis(8));
        }
        self.h.save_png(d.join(format!("{name}.png"))).unwrap();
    }
    /// Every card, as it is watched.
    fn cards(&mut self, name: &str) -> Vec<Seen> {
        self.begin();
        let mut v = vec![];
        for m in 0..self.re().moves.len() {
            self.sh.replay.as_mut().unwrap().turn(m);
            self.until(&format!("{name}: card {} stands", m + 1), |r| r.re().m == m && r.re().phase == Phase::Stand);
            self.settle();
            let lit = self.re().pointer().1;
            let at = lit.and_then(|l| self.h.tree().nodes.iter().rev().find(|n| n.visible.w > 0.0 && n.visible.contains(l.center()) && !matches!(n.role, Role::Panel | Role::Scroll) && !n.path.starts_with("replay/"))).map(|n| format!("{:?} {} [{}]", n.role, n.path, n.label)).unwrap_or_default();
            v.push(Seen { m: self.re().now().unwrap().clone(), card: self.re().card.clone().unwrap_or_default(), lit, at });
            self.picture(&format!("{name}-{:02}", m + 1));
        }
        self.leave();
        v
    }
    /// What a card of their turn says, done with the mouse: what is lit is pressed, arrows are dragged along, values are typed.
    fn does(&mut self) -> String {
        let m = self.re().now().unwrap().clone();
        let lit = self.re().pointer().1;
        match &m.act {
            Act::Carry(_) | Act::Insert(_) | Act::Edge(_) | Act::Ripple(_) | Act::Roll(_) | Act::Drag(_) | Act::Draw(_) | Act::Stroke(_) | Act::Drop(..) | Act::Crop(..) => {
                let way = self.re().way(&self.h.ui);
                if way.len() < 2 {
                    return "no arrow".into();
                }
                self.drag(&way);
                format!("dragged {way:?}")
            }
            Act::Slip(_) | Act::Slide(_) => {
                let way = self.re().way(&self.h.ui);
                let key = if matches!(m.act, Act::Slip(_)) { "y" } else { "u" };
                let (a, b) = (way[0], way[1]);
                let mut l = vec![format!("mouse {} {}", a.x, a.y), format!("keydown {key}"), "wait 0.4".into(), format!("down {} {}", a.x, a.y)];
                l.extend((1..=12).map(|i| a + (b - a) * (i as f32 / 12.0)).map(|p| format!("mouse {} {}", p.x, p.y)));
                l.extend([format!("up {} {}", b.x, b.y), format!("keyup {key}"), "wait 0.2".into()]);
                self.run(&l.join("\n"));
                format!("{key} {way:?}")
            }
            Act::Also(v) => {
                let _ = v;
                for at in self.re().others(&self.h.ui) {
                    let p = if at.w > 40.0 { vec2(at.x + at.w * 0.4, at.y + 6.0) } else { at.center() };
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
            Act::Press(Some(id)) if self.h.tree().nodes.iter().all(|n| n.command != *id || lit.is_none_or(|l| !l.contains(n.visible.center()))) => {
                match self.h.ui.cmds.shortcut(id) {
                    Some(k) => {
                        self.h.event(Event::Key { key: k.key, mods: k.mods, repeat: false });
                        self.step();
                        self.h.event(Event::KeyUp { key: k.key, mods: Mods::NONE });
                        self.h.event(Event::Mods(Mods::NONE));
                        self.settle();
                        format!("key {}", k.label())
                    }
                    None => {
                        self.h.event(Event::Command(id.to_string()));
                        self.settle();
                        format!("menu {id}")
                    }
                }
            }
            Act::Playhead(t) => {
                self.sh.replay.as_mut().unwrap().inner.as_mut().unwrap().s.place_playhead(*t, false);
                "playhead".into()
            }
            Act::Choose(pn_views::Obj::Clip(i)) if self.re().inner.as_ref().unwrap().s.page == Page::Edit => {
                let at = self.h.tree().nodes.iter().find(|n| n.addr == format!("clip:{i}") && n.path.contains("/timeline/tracks/")).map(|n| n.visible).expect("the clip");
                self.click(vec2(at.x + at.w * 0.4, at.y + 6.0));
                "clicked the clip".into()
            }
            Act::Take(..) | Act::Look(_) => {
                let Some(l) = lit else { return "nothing lit".into() };
                self.double(vec2(l.x + l.w.min(120.0) * 0.5, l.cy()));
                "double-clicked".into()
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
                self.h.event(Event::Edit(pn_ui::text::edit::EditCmd::SelectAll));
                for (i, line) in text.split('\n').enumerate() {
                    if i > 0 {
                        self.h.text("\n");
                    }
                    self.h.text(line);
                }
                self.settle();
                let end = self.re().card.as_ref().is_some_and(|c| [&c.how, &c.or].iter().any(|t| t.contains("Esc")));
                self.h.key(if end { "escape" } else { "enter" });
                self.settle();
                "typed".into()
            }
            Act::Set(c) if matches!(&c.what, What::Value(id) if id.starts_with("curves.")) => {
                // a click on the line as it is there, and a drag to where the point goes
                let What::Value(id) = &c.what else { unreachable!() };
                let key = id.trim_start_matches("curves.").to_string();
                let area = self.h.tree().nodes.iter().find(|n| n.role == Role::Curve && n.visible.w > 0.0 && n.addr.ends_with(&format!(".{id}"))).map(|n| n.visible);
                let Some(area) = area else { return "no such curve".into() };
                let of = |p: &ProjectRef| -> Vec<[f32; 2]> {
                    let pn_views::Obj::Node(k, _) = c.obj else { return vec![] };
                    let g = p.active().unwrap().clip(k).and_then(|c| c.grade.clone());
                    let v = g.map(|g| serde_json::to_value(&g.nodes[0].curves).unwrap()).unwrap_or_default();
                    v[&key].as_array().into_iter().flatten().map(|p| [p[0].as_f64().unwrap() as f32, p[1].as_f64().unwrap() as f32]).collect()
                };
                let tone = matches!(key.as_str(), "y" | "r" | "g" | "b");
                let mut all = of(&m.states.as_ref().unwrap().1);
                // (in the order of the card)
                all.sort_by_key(|p| (p[1] - if tone { p[0] } else { 0.5 }).abs() < 1e-4);
                for p in all.into_iter().filter(|p| !tone || (p[0] - p[1]).abs() > 1e-4) {
                    let now = of(&self.copy());
                    let y = pn_color::curve::eval_curve(&now, p[0], key.starts_with("hue"), if tone { p[0] } else { 0.5 });
                    let at = |y: f32| vec2(area.x + p[0] * area.w, area.b() - y * area.h);
                    // (nobody hits it)
                    self.drag(&[at(y), at(p[1]) + vec2(1.0, 2.0)])
                }
                "drawn".into()
            }
            Act::Set(_) | Act::Develop(_) => {
                let card = self.re().card.clone().unwrap_or_default();
                let Some(l) = lit else { return "nothing lit".into() };
                let digits = |s: &str| s.replace('−', "-").chars().filter(|c| c.is_ascii_digit() || "+-.:".contains(*c)).collect::<String>();
                let parts: Vec<String> = card.numbers.split(['，', '、']).filter_map(|p| p.rsplit_once('→').map(|x| digits(x.1))).collect();
                let q = m.states.as_ref().and_then(|s| s.1.active().cloned());
                let addr = if let Act::Set(c) = &m.act { c.addr(q.as_deref()) } else { "-".into() };
                let mut nums: Vec<Rect> = self.h.tree().nodes.iter().filter(|n| n.role == Role::Number && n.visible.w > 0.0 && (n.addr == addr && !n.path.contains("/timeline/") || l.contains(n.visible.center()) || (n.visible.cy() - l.cy()).abs() < 4.0 && n.visible.x > l.x && n.visible.x < l.r() + 90.0)).map(|n| n.visible).collect();
                nums.sort_by(|a, b| a.x.total_cmp(&b.x));
                if nums.is_empty() && parts.is_empty() {
                    self.click(l.center());
                    return "pressed".into();
                }
                // (a wheel has its numbers below it, each with its place)
                let wheel: Vec<(usize, Rect)> = self.h.tree().nodes.iter().filter(|n| n.role == Role::Number && n.visible.w > 0.0).filter_map(|n| Some((n.addr.strip_prefix(addr.as_str())?.strip_prefix('[')?.strip_suffix(']')?.parse().ok()?, n.visible))).collect();
                if !wheel.is_empty() {
                    let names: Vec<usize> = card.numbers.split(['，', '、']).map(|p| ["红", "绿", "蓝", "整体"].iter().position(|w| p.starts_with(w)).unwrap_or(0)).collect();
                    nums = names.iter().filter_map(|k| wheel.iter().find(|w| w.0 == *k).map(|w| w.1)).collect()
                }
                let n = nums.len();
                for (k, v) in parts.iter().enumerate() {
                    let Some(at) = nums.get(if parts.len() == n { k } else { 0 }) else { return format!("no number for {v}") };
                    self.double(at.center());
                    if !self.h.ui.editing_text() {
                        return format!("{v} cannot be typed");
                    }
                    self.h.event(Event::Edit(pn_ui::text::edit::EditCmd::SelectAll));
                    self.h.text(v);
                    self.settle();
                    self.run("key enter");
                    self.settle()
                }
                format!("typed {parts:?} into {n} numbers")
            }
            _ => {
                let Some(l) = lit else { return "nothing lit".into() };
                self.click(l.center());
                "pressed what is lit".into()
            }
        }
    }
    /// The whole lesson, by hand. Gives what did not come right.
    fn by_hand(&mut self, name: &str) -> Vec<String> {
        self.begin();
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
            let (m, order) = (self.re().now().unwrap().clone(), self.says());
            let how = self.does();
            for _ in 0..90 {
                self.step();
                if self.re().m != at || self.re().phase != Phase::Wait {
                    break;
                }
            }
            if self.re().m == at && self.re().phase == Phase::Wait {
                self.picture(&format!("{name}-stuck-{:02}", at + 1));
                if !m.rough {
                    let (now, want) = (self.copy(), m.states.clone().unwrap().1);
                    let l = replay::changes::between(&now, &want);
                    if std::env::var_os("B4_DEBUG").is_some() {
                        for p in [&now, &want] {
                            let q = p.active().unwrap();
                            println!("{:?}", q.tracks().flat_map(|t| &t.clips).map(|c| (c.gen_params.text("text").to_string(), c.grade.as_ref().map(|g| g.nodes.iter().map(|n| (n.curves.clone(), n.windows.iter().map(|w| w.params.clone()).collect::<Vec<_>>())).collect::<Vec<_>>()))).collect::<Vec<_>>())
                        }
                    }
                    stuck.push(format!("{name}, card {}: «{order}» {how}: {:?}", at + 1, l.iter().take(4).map(|c| (&c.obj, &c.what)).collect::<Vec<_>>()))
                }
                if self.h.ui.editing_text() || self.h.ui.any_popup() {
                    self.h.key("escape");
                    self.settle()
                }
                self.run("click replay/replay.skip");
                self.settle()
            }
        }
        if self.re().phase != Phase::End {
            stuck.push(format!("{name}: it does not end"))
        } else if !alike(&self.copy(), &self.app.project()) {
            stuck.push(format!("{name}: it ends elsewhere"))
        }
        self.leave();
        stuck
    }
    fn click(&mut self, p: Vec2) {
        self.run(&format!("mouse {x} {y}\nwait 0.1\ndown {x} {y}\nup {x} {y}\nwait 0.1", x = p.x, y = p.y))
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
    fn drag(&mut self, way: &[Vec2]) {
        let a = way[0];
        let mut l = vec![format!("mouse {} {}", a.x, a.y), "wait 0.1".into(), format!("down {} {}", a.x, a.y)];
        for w in way.windows(2) {
            l.extend((1..=12).map(|i| w[0] + (w[1] - w[0]) * (i as f32 / 12.0)).map(|p| format!("mouse {} {}", p.x, p.y)));
        }
        let b = way[way.len() - 1];
        l.extend([format!("up {} {}", b.x, b.y), "wait 0.2".into()]);
        self.run(&l.join("\n"))
    }
    fn says(&self) -> String {
        self.re().card.as_ref().map(|c| c.order.clone()).unwrap_or_default()
    }
}
fn told(v: &[Seen]) -> String {
    let one = |s: &Seen| format!("{}{}{} · {} {} {} {}   lit: {} {:?}", s.card.order, if s.m.told { " [shown]" } else { "" }, if s.m.rough { " [may differ]" } else { "" }, s.card.how, s.card.or, s.card.why, s.card.numbers, s.at, s.lit.map(|l| [l.x as i32, l.y as i32, l.w as i32, l.h as i32]));
    v.iter().enumerate().map(|(i, s)| format!("\n  {:>2} {}", i + 1, one(s))).collect()
}
type Deed = (&'static str, fn(&mut Rig));
const PHOTOS: &[Deed] = &[
    ("photo_light", |r| {
        r.agent("photo", json!({"op": "edit", "ids": [r.clip(0)], "values": {"exposure": 0.5, "highlights": -40}}));
    }),
    ("photo_more", |r| {
        r.agent("photo", json!({"op": "edit", "ids": [r.clip(0)], "values": {"clarity": 20, "vignette": -30, "saturation": 70, "temp": 50, "black_and_white": 100}}));
    }),
    ("photo_two", |r| {
        r.agent("photo", json!({"op": "edit", "ids": [r.clip(0), r.clip(1)], "values": {"exposure": 0.3, "clarity": 15}}));
    }),
    ("photo_mask", |r| {
        r.agent("photo", json!({"op": "mask", "ids": [r.clip(0)], "part": "radial", "points": [[0.6, 0.55], [0.75, 0.75]], "values": {"exposure": 0.7}}));
    }),
    ("photo_mask_upright", |r| {
        r.agent("photo", json!({"op": "mask", "ids": [r.clip(2)], "part": "radial", "points": [[0.5, 0.5], [0.7, 0.75]], "values": {"exposure": 0.7}}));
    }),
    ("photo_sky_upright", |r| {
        r.agent("photo", json!({"op": "mask", "ids": [r.clip(2)], "part": "linear", "points": [[0.5, 0.05], [0.5, 0.5]], "values": {"exposure": -0.8}}));
    }),
    ("photo_sky", |r| {
        r.agent("photo", json!({"op": "mask", "ids": [r.clip(0)], "part": "linear", "points": [[0.5, 0.1], [0.5, 0.5]], "values": {"exposure": -0.6, "saturation": 70}}));
    }),
    ("photo_straight", |r| {
        r.agent("photo", json!({"op": "edit", "ids": [r.clip(0)], "values": {"straighten": 2.0}}));
    }),
    ("photo_crop", |r| {
        r.agent("photo", json!({"op": "edit", "ids": [r.clip(0)], "values": {"crop": [0.1, 0.15, 0.7, 0.8]}}));
    }),
    ("photo_crop_upright", |r| {
        r.agent("photo", json!({"op": "edit", "ids": [r.clip(2)], "values": {"crop": [0.1, 0.15, 0.8, 0.8]}}));
    }),
    ("photo_mask_cropped", |r| {
        r.person("photo", json!({"op": "edit", "ids": [r.clip(2)], "values": {"crop": [0.1, 0.15, 0.8, 0.6]}}));
        r.agent("photo", json!({"op": "mask", "ids": [r.clip(2)], "part": "radial", "points": [[0.5, 0.4], [0.7, 0.55]], "values": {"exposure": 0.7}}));
    }),
    ("photo_shape", |r| {
        r.agent("photo", json!({"op": "edit", "ids": [r.clip(0)], "values": {"aspect": "1:1"}}));
        r.agent("photo", json!({"op": "edit", "ids": [r.clip(0)], "values": {"flip_h": true}}));
    }),
    ("photo_all", |r| {
        r.agent("photo", json!({"op": "edit", "ids": [r.clip(1)], "values": {"exposure": 0.4, "straighten": -1.5, "crop": [0.1, 0.1, 0.8, 0.75]}}));
    }),
    ("photo_stars", |r| {
        r.agent("photo", json!({"op": "tag", "ids": [r.clip(0)], "rating": 5}));
    }),
    ("photo_blue", |r| {
        r.agent("photo", json!({"op": "edit", "ids": [r.clip(0)], "values": {"blue_saturation": -40, "blue_luminance": -15, "green_hue": 12, "saturation": 10}}));
    }),
    ("photo_blue_two", |r| {
        r.agent("photo", json!({"op": "edit", "ids": [r.clip(0), r.clip(1)], "values": {"orange_luminance": 20}}));
    }),
    ("photo_raw", |r| {
        r.raw();
        r.agent("photo", json!({"op": "edit", "ids": [r.clip(3)], "values": {"raw_temperature": 6200, "raw_tint": 8, "exposure": 0.3, "aqua_saturation": 25}}));
    }),
    ("photo_reset", |r| {
        r.person("photo", json!({"op": "edit", "ids": [r.clip(0)], "values": {"exposure": 0.5, "clarity": 30}}));
        r.agent("photo", json!({"op": "reset", "ids": [r.clip(0)]}));
    }),
    ("photo_words", |r| {
        r.agent("photo", json!({"op": "tag", "ids": [r.clip(0)], "add": ["sea"]}));
    }),
];
const FILMS: &[Deed] = &[
    ("over", |r| {
        r.agent("edit", json!({"op": "move", "clips": [r.clip(1)], "dt": -1, "mode": "overwrite"}));
    }),
    ("over_two", |r| {
        r.agent("edit", json!({"op": "move", "clips": [r.clip(1), r.clip(2)], "dt": -0.6}));
    }),
    ("over_sound", |r| {
        r.agent("edit", json!({"op": "move", "clips": [r.sound(1)], "dt": -1.0, "mode": "overwrite"}));
    }),
    ("over_title", |r| {
        r.person("title", json!({"op": "add", "text": "一", "at": 1, "dur": 2}));
        r.person("title", json!({"op": "add", "text": "二", "at": 4, "dur": 2, "track": "V2"}));
        let c = r.app.project().active().unwrap().video[1].clips[0].id;
        r.agent("edit", json!({"op": "move", "clips": [format!("clip:{c}")], "dt": 1.6}));
    }),
    ("up", |r| {
        r.agent("edit", json!({"op": "move", "clips": [r.clip(2)], "dt": 0, "dtrack": 1}));
    }),
    ("into", |r| {
        r.agent("edit", json!({"op": "move", "clips": [r.clip(3)], "to": 1.2, "mode": "insert"}));
    }),
    ("to_front", |r| {
        r.agent("edit", json!({"op": "move", "clips": [r.clip(2)], "to": 0, "mode": "insert"}));
    }),
    ("far", |r| {
        r.agent("edit", json!({"op": "move", "clips": [r.clip(3)], "dt": 6}));
    }),
    ("edge_over", |r| {
        r.agent("trim", json!({"op": "resize", "clip": r.clip(1), "edge": "tail", "delta": "12f", "overwrite": true}));
    }),
    ("edge_head", |r| {
        r.agent("trim", json!({"op": "resize", "clip": r.clip(2), "edge": "head", "delta": "10f"}));
    }),
    ("ripple_head", |r| {
        r.agent("trim", json!({"op": "ripple", "clip": r.clip(2), "edge": "head", "delta": "10f"}));
    }),
    ("ripple_dissolve", |r| {
        r.person("transition", json!({"op": "add_all", "track": "V1", "type": "cross_dissolve", "dur": "12f"}));
        r.agent("trim", json!({"op": "ripple", "clip": r.clip(1), "edge": "tail", "delta": "-10f"}));
    }),
    ("roll_dissolve", |r| {
        r.person("transition", json!({"op": "add_all", "track": "V1", "type": "cross_dissolve", "dur": "12f"}));
        r.agent("trim", json!({"op": "roll", "clip": r.clip(2), "edge": "head", "delta": "8f"}));
    }),
    ("edge_dissolve", |r| {
        r.person("transition", json!({"op": "add_all", "track": "V1", "type": "cross_dissolve", "dur": "12f"}));
        r.agent("trim", json!({"op": "resize", "clip": r.clip(3), "edge": "tail", "delta": "-15f"}));
    }),
    ("slip", |r| {
        r.agent("trim", json!({"op": "slip", "clip": r.sound(1), "delta": "8f"}));
    }),
    ("slide", |r| {
        r.agent("trim", json!({"op": "slide", "clip": r.sound(1), "delta": "8f"}));
    }),
    // ------------------------------------------------ what is asked for often
    ("sound_gone", |r| {
        r.person("edit", json!({"op": "link", "clips": [r.clip(1), r.sound(1)]}));
        r.agent("edit", json!({"op": "delete", "clips": [r.sound(1)], "linked": false}));
    }),
    ("sounds_gone", |r| {
        (0..3).for_each(|i| drop(r.person("edit", json!({"op": "link", "clips": [r.clip(i), r.sound(i)]}))));
        r.agent("edit", json!({"op": "delete", "clips": [r.sound(0), r.sound(1), r.sound(2)], "linked": false}));
    }),
    ("transition_gone", |r| {
        r.person("transition", json!({"op": "add_all", "track": "V1", "type": "cross_dissolve", "dur": "12f"}));
        r.agent("transition", json!({"op": "remove", "edits": [format!("{}.head", r.clip(2))]}));
    }),
    ("transitions_gone", |r| {
        r.person("transition", json!({"op": "add_all", "track": "V1", "type": "cross_dissolve", "dur": "12f"}));
        let e: Vec<String> = (1..4).map(|i| format!("{}.head", r.clip(i))).collect();
        r.agent("transition", json!({"op": "remove", "edits": e}));
    }),
    ("effect_gone", |r| {
        r.person("fx", json!({"op": "add", "target": r.clip(2), "type": "gaussian_blur"}));
        r.person("fx", json!({"op": "add", "target": r.clip(2), "type": "vignette"}));
        let f = r.app.project().active().unwrap().video[0].clips[2].fx[0].id;
        r.agent("fx", json!({"op": "remove", "fx": format!("fx:{f}")}));
    }),
    ("track_muted", |r| {
        r.agent("track", json!({"op": "set", "track": "A1", "values": {"muted": true}}));
    }),
    ("track_hidden", |r| {
        r.agent("track", json!({"op": "set", "track": "V1", "values": {"muted": true}}));
    }),
    ("faster", |r| {
        let c: Vec<String> = (0..3).map(|i| r.sound(i)).collect();
        r.agent("speed", json!({"op": "set", "clips": c, "speed": 1.5, "ripple": true}));
    }),
    ("grade_reset", |r| {
        r.person("param_set", json!({"target": r.node(0), "values": {"exposure": 1.0, "saturation": 80}}));
        r.agent("grade", json!({"op": "reset", "clips": [r.clip(0)]}));
    }),
    ("track_fx_two", |r| {
        r.person("fx", json!({"op": "add", "target": "track:A1", "type": "eq"}));
        r.agent("fx", json!({"op": "add", "target": "track:A1", "type": "compressor"}));
    }),
    ("track_fx", |r| {
        r.agent("fx", json!({"op": "add", "target": "track:A1", "type": "compressor"}));
    }),
    // ------------------------------------------------ values
    ("each_other", |r| {
        let ops: Vec<Value> = [(0, 30), (1, 90), (2, 60), (3, 45)].iter().map(|(i, v)| json!({"tool": "param_set", "args": {"target": r.clip(*i), "values": {"opacity": v}}})).collect();
        r.agent("batch", json!({"ops": ops}));
    }),
    ("fades", |r| {
        let a: Vec<String> = (0..3).map(|i| r.sound(i)).collect();
        r.agent("fade", json!({"op": "batch", "clips": a, "in": "6f", "out": "6f", "crossfade": "6f"}));
    }),
    ("squeezed", |r| {
        r.agent("param_set", json!({"target": r.clip(1), "values": {"zoom": [1.2, 0.9]}}));
    }),
    ("placed", |r| {
        r.agent("param_set", json!({"target": r.clip(1), "values": {"position": [-120, 60]}}));
    }),
    ("off", |r| {
        r.agent("edit", json!({"op": "disable", "clips": [r.clip(1)]}));
    }),
    ("swap", |r| {
        r.agent("edit", json!({"op": "swap", "clips": [r.clip(1), r.clip(2)]}));
    }),
    ("curve", |r| {
        r.agent("grade", json!({"op": "set_curve", "clip": r.clip(1), "curve": "y", "points": [[0, 0], [0.25, 0.18], [0.75, 0.82], [1, 1]]}));
    }),
    ("curve_red", |r| {
        r.agent("grade", json!({"op": "set_curve", "clip": r.clip(1), "curve": "r", "points": [[0, 0], [0.5, 0.42], [1, 1]]}));
    }),
    ("hue", |r| {
        r.agent("grade", json!({"op": "set_curve", "clip": r.clip(1), "curve": "hue_hue", "points": [[0.2, 0.5], [0.33, 0.45], [0.45, 0.5]]}));
    }),
    ("wheels", |r| {
        r.agent("param_set", json!({"target": r.node(0), "values": {"lift": [-0.02, 0.005, 0.03, 0.0], "gamma": [1.0, 1.0, 1.0, 1.1], "gain": [1.1, 1.1, 1.1, 1.0]}}));
    }),
    ("long", |r| {
        r.agent("title", json!({"op": "add", "text": "Four days\nto the north", "at": 1, "dur": 4}));
        r.agent("subtitle", json!({"op": "add", "text": "When we finally reached the top of the mountain, the sun had already set behind the sea.", "at": 1, "dur": 4}));
    }),
];
/// A tool: the lesson of what is done here is told.
#[test]
#[ignore = "a tool: cards to be read"]
fn look() {
    let only = std::env::var("B4").unwrap_or_default();
    let mut bad = vec![];
    for (name, f) in PHOTOS.iter().chain(FILMS) {
        if !only.is_empty() && !only.split(',').any(|o| o == *name || o == "photos" && name.starts_with("photo_")) {
            continue;
        }
        let mut r = if name.starts_with("photo_") { Rig::photo(name, 3) } else { Rig::with_sound(name) };
        let before = r.app.project();
        f(&mut r);
        let l = replay::changes::between(&before, &r.app.project());
        println!("== {name}: {:?}", l.iter().take(12).map(|c| (&c.obj, &c.what)).collect::<Vec<_>>());
        let v = r.cards(name);
        println!("{}", told(&v));
        let stuck = r.by_hand(&format!("{name}-hand"));
        println!("  by hand: {stuck:#?}");
        let shown = v.iter().filter(|s| s.m.told).count();
        if !stuck.is_empty() || shown > 0 {
            bad.push(format!("{name}: {shown} shown, {stuck:?}"))
        }
    }
    println!("\n{}", bad.join("\n"));
}
#[test]
#[ignore = "a tool"]
fn far() {
    let mut r = Rig::new();
    r.agent("edit", json!({"op": "move", "clips": [r.clip(3)], "dt": 6}));
    let v = r.cards("far");
    println!("{}", told(&v));
    r.begin();
    let m = r.re().moves.len() - 1;
    r.sh.replay.as_mut().unwrap().turn(m);
    for _ in 0..200 {
        r.step();
        let re = r.re();
        let h = &re.inner.as_ref().unwrap().panels.timeline.hand;
        println!("{:?} {:?} came {:?} shown {:?} tl {:?}", re.phase, re.time(), h.came, h.shown, re.inner.as_ref().map(|i| (i.s.tl.origin.secs(), i.s.tl.scale, i.s.tl.width)));
        if re.phase == Phase::Stand {
            break;
        }
    }
}
#[test]
#[ignore = "a tool"]
fn tree() {
    let mut r = Rig::with_sound("tree");
    let id = r.id(1);
    for page in [Page::Edit, Page::Color, Page::Audio] {
        r.sh.s.page = page;
        pn_views::host::select(&mut r.sh.s, vec![pn_views::Obj::Clip(id)]);
        (0..4).for_each(|_| r.settle());
        for n in &r.h.tree().nodes {
            println!("{page:?}\t{}\t{:?}\t{}\t{}\t{}\t{:?}", n.path, n.role, n.label, n.addr, n.command, [n.visible.x as i32, n.visible.y as i32, n.visible.w as i32, n.visible.h as i32]);
        }
    }
    let mut r = Rig::photo("tree", 2);
    for t in ["photo.light", "photo.colour", "photo.detail", "photo.frame", "photo.repair", "photo.info"] {
        r.h.ui.persist.set("photo.tab", t);
        (0..4).for_each(|_| r.settle());
        for n in &r.h.tree().nodes {
            println!("{t}\t{}\t{:?}\t{}\t{}\t{}\t{:?}", n.path, n.role, n.label, n.addr, n.command, [n.visible.x as i32, n.visible.y as i32, n.visible.w as i32, n.visible.h as i32]);
        }
    }
}
/// These are taught to their end, and a hand that follows the arrows and presses what is lit comes to what the agent left.
#[track_caller]
fn taught(names: &[&str]) {
    let mut bad = vec![];
    for (name, f) in PHOTOS.iter().chain(FILMS).filter(|d| names.contains(&d.0)) {
        let mut r = if name.starts_with("photo_") { Rig::photo(name, 3) } else { Rig::with_sound(name) };
        f(&mut r);
        let v = r.cards(name);
        if v.iter().any(|s| s.m.told || s.m.act == Act::Whole) {
            bad.push(format!("{name} is only shown:{}", told(&v)))
        }
        bad.extend(english(&r, &v).into_iter().map(|w| format!("{name}: English: {w}")));
        bad.extend(r.by_hand(name));
    }
    let all: Vec<&str> = PHOTOS.iter().chain(FILMS).map(|d| d.0).collect();
    assert!(names.iter().all(|n| all.contains(n)), "{names:?}");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// Words of another language on the cards of a Chinese window, but for names that people gave and what has no other name.
fn english(r: &Rig, v: &[Seen]) -> Vec<String> {
    let mut names: Vec<String> = vec![];
    for p in v.iter().filter_map(|s| s.m.states.as_ref()).flat_map(|s| [s.0.clone(), s.1.clone()]).chain([r.app.project()]) {
        names.extend(p.media.values().map(|m| m.name.clone()));
        for q in p.sequences.values() {
            names.push(q.name.clone());
            names.extend(q.tracks().flat_map(|t| &t.clips).flat_map(|c| [c.name.clone(), c.gen_params.text("text").to_string()]))
        }
    }
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    names.dedup();
    v.iter()
        .flat_map(|s| [&s.card.order, &s.card.how, &s.card.or, &s.card.why, &s.card.numbers].map(|t| t.clone()))
        .filter(|t| {
            let t = names.iter().filter(|n| !n.is_empty()).fold(t.clone(), |t, n| t.replace(n.as_str(), ""));
            foreign(&t)
        })
        .collect()
}
/// Words that stand as they are in every language: keys, units, formats, tracks.
const SAME: [&str; 24] = ["OpenFX", "VFX", "Esc", "Return", "LUT", "HDR", "RGB", "EQ", "dB", "px", "Hz", "kHz", "ms", "ISO", "RAW", "Pounce", "macOS", "Lightroom", "CDL", "AMF", "EDL", "XML", "VST", "Mac"];
fn foreign(t: &str) -> bool {
    t.split(|c: char| !c.is_ascii_alphabetic()).any(|w| w.len() > 1 && !SAME.contains(&w) && !w.starts_with("VST"))
}
/// **Nobody is told to spoil their film**: what is dragged on the tracks comes to what the agent left, let go where the arrow ends.
#[test]
fn what_is_dragged_comes_right() {
    taught(&["over", "over_two", "over_sound", "over_title", "up", "into", "to_front", "far", "edge_over", "edge_head", "ripple_dissolve", "roll_dissolve", "edge_dissolve", "slip", "slide"]);
}
/// What is asked for often.
#[test]
fn what_is_asked_for_often_is_taught() {
    taught(&["sound_gone", "sounds_gone", "transition_gone", "transitions_gone", "effect_gone", "track_muted", "track_hidden", "faster", "grade_reset", "track_fx"]);
}
/// Values, each with its numbers.
#[test]
fn values_are_taught_to_their_end() {
    taught(&["each_other", "squeezed", "placed", "off", "swap", "wheels", "long"]);
}
/// What Pounce finds in the picture is not looked for on a copy: who presses it goes on, and sees what the agent got. (There is no footage here: a cut stands for it, which the agent's state has
/// nothing of.)
#[test]
fn what_is_found_goes_on_when_it_is_pressed() {
    let mut r = Rig::new();
    r.agent("edit", json!({"op": "split", "at": 5}));
    r.begin();
    let m = r.re().moves.iter().position(|m| matches!(m.act, Act::Press(Some("cut.split")))).expect("it is cut");
    let mut got = (*r.app.project()).clone();
    {
        let x = r.sh.replay.as_mut().unwrap();
        x.follow = true;
        let s = x.moves[m].states.as_mut().unwrap();
        got = pn_model::Project { notes: "found".into(), ..(*s.0).clone() };
        s.1 = Arc::new(got.clone());
        x.moves[m].rough = true;
        x.turn(m)
    }
    r.until("their turn", |r| r.re().phase == Phase::Wait && r.re().m == m);
    (0..3).for_each(|_| r.settle());
    let how = r.does();
    (0..60).for_each(|_| r.step());
    assert!(r.re().phase != Phase::Wait, "{how}: it waits");
    assert_eq!(r.copy().notes, got.notes, "what the agent got is there");
    assert_eq!(r.copy().active().unwrap().video[0].clips.len(), 4, "and nothing was done on the copy");
}
/// Somebody who sets a value, looks, and sets it again: what it came to is taught, once.
#[test]
fn what_was_set_again_is_one_step() {
    let mut r = Rig::new();
    for v in [80, 30, 45] {
        r.agent("param_set", json!({"target": r.clip(0), "values": {"opacity": v}}));
    }
    // (another clip is another thing)
    r.agent("param_set", json!({"target": r.clip(1), "values": {"opacity": 60}}));
    let v = r.cards("again");
    let set: Vec<&String> = v.iter().filter(|s| matches!(s.m.act, Act::Set(_))).map(|s| &s.card.numbers).collect();
    assert!(set.len() == 2 && set[0].contains("45") && set[1].contains("60"), "{}", told(&v));
}
/// Curves, drawn by hand.
#[test]
fn curves_are_taught() {
    taught(&["curve", "curve_red", "hue"]);
}
/// Photos: brighter, masks, straightened, cropped.
#[test]
fn photos_are_taught() {
    taught(&["photo_light", "photo_more", "photo_two", "photo_mask", "photo_mask_upright", "photo_sky", "photo_sky_upright", "photo_straight", "photo_crop", "photo_crop_upright", "photo_mask_cropped", "photo_shape", "photo_all", "photo_stars", "photo_blue", "photo_blue_two", "photo_raw"]);
}
/// The hand takes hold of the thumb of a slider, wherever it stands.
#[test]
fn the_hand_takes_the_thumb() {
    let mut r = Rig::photo("thumb", 3);
    r.raw();
    r.agent("photo", json!({"op": "edit", "ids": [r.clip(3)], "values": {"raw_temperature": 9000}}));
    r.begin();
    let m = r.re().moves.iter().position(|m| matches!(m.act, Act::Develop(_))).expect("it is taught");
    r.sh.replay.as_mut().unwrap().turn(m);
    r.until("it stands", |r| r.re().phase == Phase::Stand);
    r.settle();
    let (p, lit) = r.re().pointer();
    let lit = lit.unwrap();
    let part = (p.x - lit.x) / lit.w;
    assert!((part - 0.3).abs() < 0.05, "5000 K of 2000 to 12000, not {part}");
}
/// A circle and a rectangle, from the first card to the last, along the arrows.
#[test]
fn a_mask_is_made_from_the_first_card_to_the_last() {
    for (shape, size, soft) in [("circle", [0.09, 0.2], true), ("linear", [0.12, 0.1], false), ("circle", [0.1, 0.15], false)] {
        let mut r = Rig::new();
        r.agent("grade_node", json!({"op": "add", "clip": r.clip(1), "kind": "corrector", "label": "光"}));
        let n = r.app.project().active().unwrap().video[0].clips[1].grade.as_ref().unwrap().nodes.last().unwrap().id;
        let mut values = json!({"center": [0.4, 0.45], "size": size});
        if soft {
            values["softness"] = json!([0.3, 0.3, 0.3, 0.3])
        }
        r.agent("grade_node", json!({"op": "window_add", "clip": r.clip(1), "node": n, "shape": shape, "values": values}));
        r.agent("param_set", json!({"target": format!("node:{}/{n}", r.id(1)), "values": {"exposure": 0.6}}));
        let v = r.cards(&format!("mask-{shape}"));
        assert!(!v.iter().any(|s| s.m.told || s.m.rough), "{shape}:{}", told(&v));
        let all: String = v.iter().map(|s| format!("{} {} {}\n", s.card.order, s.card.how, s.card.why)).collect();
        assert_eq!(all.contains('圆'), shape == "circle", "{all}");
        assert_eq!(all.contains("变柔和"), soft, "{all}");
        let stuck = r.by_hand(&format!("mask-{shape}-hand"));
        assert!(stuck.is_empty(), "{}", stuck.join("\n"));
    }
}
/// Somebody who lets go half way finds the place where it was; somebody who misses it by a little is not told that it is wrong.
#[test]
fn a_hand_need_not_hit_it() {
    let mut r = Rig::new();
    // (nothing pulls it to its place)
    r.sh.s.toggles.snap = false;
    r.agent("edit", json!({"op": "move", "clips": [r.clip(3)], "to": 1.2, "mode": "insert"}));
    r.begin();
    let m = r.re().moves.iter().position(|m| matches!(m.act, Act::Insert(_))).expect("it is dragged in between");
    {
        let x = r.sh.replay.as_mut().unwrap();
        x.follow = true;
        x.turn(m)
    }
    r.until("their turn", |r| r.re().phase == Phase::Wait);
    (0..3).for_each(|_| r.settle());
    let way = r.re().way(&r.h.ui);
    // (a frame or so beside it)
    let off = r.re().inner.as_ref().map(|i| i.s.tl.scale as f32 / 25.0).unwrap();
    r.drag(&[way[0], way[1] + vec2(off.max(2.0), 0.0)]);
    (0..60).for_each(|_| r.step());
    assert!(r.re().phase != Phase::Wait, "{:?}", r.copy().active().unwrap().video[0].clips.iter().map(|c| (c.start.secs(), c.dur.secs())).collect::<Vec<_>>());
}
/// Where no arrow comes right on these tracks, nothing is taught: on a track that is too low for names, the cut below a dissolve cannot be got hold of.
#[test]
fn what_cannot_be_got_hold_of_is_only_shown() {
    let mut r = Rig::new();
    r.person("transition", json!({"op": "set", "edits": [format!("{}.head", r.clip(2))], "type": "cross_dissolve", "dur": "40f"}));
    r.agent("trim", json!({"op": "roll", "clip": r.clip(2), "edge": "head", "delta": "8f"}));
    let drags = |r: &mut Rig| r.cards("low").iter().any(|s| matches!(s.m.act, Act::Roll(_)) && !s.m.told);
    assert!(drags(&mut r), "with names it can");
    let t = r.app.project().active().unwrap().video[0].id;
    pn_views::host::select(&mut r.sh.s, vec![pn_views::Obj::Track(t)]);
    for _ in 0..12 {
        r.h.event(Event::Command("track.shorter".into()));
        r.settle()
    }
    let high = r.h.tree().nodes.iter().find(|n| n.addr == r.clip(2) && n.path.contains("/timeline/tracks/")).map(|n| n.rect.h).unwrap();
    assert!(high < 30.0, "the track is {high} high");
    assert!(!drags(&mut r), "nobody is told to drag the dissolve instead");
}
/// A value whose control is not on the screen is not taught: nobody is told to set something, with something else lit.
#[test]
fn what_has_no_control_is_only_shown() {
    let mut tried = 0;
    for (id, v) in [("zoom", json!([1.2, 1.2])), ("position", json!([0.1, 0.1])), ("slice_blue", json!([10, 10, 0])), ("hdr_light", json!(1.0))] {
        let mut r = Rig::new();
        if r.app.call(&Ctx { actor: "agent:claude", ..Ctx::none() }, "param_set", json!({"target": r.node(0), "values": {id: v}})).is_err() {
            continue;
        }
        tried += 1;
        let v = r.cards(id);
        let set = v.iter().find(|s| matches!(s.m.act, Act::Set(_)) && !s.m.told);
        // (one that has got a control since is taught there)
        let own = |s: &Seen| s.lit.is_some() && s.at.contains(&format!("/{id}"));
        assert!(set.is_none_or(own), "{id}: {}", told(&v));
    }
    assert!(tried > 1);
}
/// A title lies over the shot: the clip that the playhead chooses by itself is the title, and a key would be for that alone. So the choice is taken away first.
#[test]
fn what_needs_nothing_chosen_says_so() {
    let mut r = Rig::with_sound("free");
    r.person("title", json!({"op": "add", "text": "Over it", "at": 2, "dur": 6}));
    r.agent("edit", json!({"op": "split", "at": 5}));
    let v = r.cards("free");
    let all = told(&v);
    let cut = v.iter().position(|s| matches!(s.m.act, Act::Press(Some("cut.split" | "cut.splitAll")))).unwrap_or_else(|| panic!("it is not cut:{all}"));
    let first = v.iter().position(|s| s.m.act == Act::Press(Some("selection.none")));
    let needs = v[cut].m.act == Act::Press(Some("cut.split")) && v[cut].m.scene.select.is_empty();
    assert!(!needs || first.is_some_and(|f| f < cut), "{all}");
    assert!(needs, "this is no case for it:{all}");
    let stuck = r.by_hand("free-hand");
    assert!(stuck.is_empty(), "{stuck:?}");
}
/// Nothing on the cards is in another language, whatever an agent called: the names of its steps are in words of the interface, or not used.
#[test]
fn no_card_has_words_of_another_language() {
    let r = Rig::new();
    let own: Vec<String> = replay::STRINGS.iter().chain(replay::why::STRINGS).filter(|e| foreign(&pn_ui::i18n::tr(e.0).text.replace(['{', '}'], "}").split('}').step_by(2).collect::<String>())).map(|e| e.0.to_string()).collect();
    assert!(own.is_empty(), "{own:?}");
    // every name that a command gives its step, with every command
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../commands/src");
    let mut labels = std::collections::BTreeSet::new();
    let mut dirs = vec![src];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p)
            } else if p.extension().is_some_and(|x| x == "rs") {
                let s = std::fs::read_to_string(&p).unwrap();
                for (i, _) in s.match_indices("mutate(") {
                    let rest = &s[i..(i + 120).min(s.len()).max(i)].chars().take(80).collect::<String>();
                    if let Some(l) = rest.split('"').nth(1).filter(|l| l.len() > 2 && l.len() < 50 && !l.contains('{')) {
                        labels.insert(l.to_string());
                    }
                }
            }
        }
    }
    assert!(labels.len() > 100, "{}", labels.len());
    let p = r.app.project();
    let mut bad = vec![];
    let names: std::collections::BTreeSet<&str> = replay::hands::TABLE.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split('\t').next()).filter(|t| !t.trim().is_empty()).collect();
    assert!(names.len() > 60, "{}", names.len());
    for t in names {
        for l in labels.iter().map(String::as_str).chain(["", "Balance the shots"]) {
            let step = pn_commands::replay::Step {
                calls: vec![],
                tool: t.into(),
                op: "x".into(),
                args: json!({}),
                fate: pn_commands::replay::Fate::Done,
                error: None,
                label: l.into(),
                more: 0,
                alike: false,
                turns: 1,
                part: None,
                states: Ok((p.clone(), p.clone())),
                pressed: false,
            };
            let plan = replay::plan::Plan::of(&step);
            let w = replay::plan::words(&r.h.ui, &step, &plan);
            for s in [Some(&w.what), w.done.as_ref(), w.note.as_ref()].into_iter().flatten().filter(|s| foreign(s)) {
                bad.push(format!("{t}: {s}"))
            }
        }
    }
    bad.sort();
    bad.dedup();
    assert!(bad.is_empty(), "{} of them: {}", bad.len(), bad.iter().take(20).cloned().collect::<Vec<_>>().join("\n"));
}
// ------------------------------------------------------------------ the person's own window
/// What is double-clicked in the browser goes onto what is chosen: a clip below a title, several clips, the cut that was chosen; with nothing chosen onto what is seen.
#[test]
fn things_of_the_browser_go_onto_what_is_chosen() {
    for case in ["below a title", "two clips", "held elsewhere", "nothing"] {
        let mut r = Rig::new();
        r.person("title", json!({"op": "add", "text": "Hello", "at": 4, "dur": 4}));
        (0..3).for_each(|_| r.settle());
        let spot = |r: &Rig, i: usize| {
            let id = r.id(i);
            r.h.tree().nodes.iter().find(|n| n.addr == format!("clip:{id}") && n.path.contains("/timeline/tracks/")).map(|n| vec2(n.visible.x + 60.0, n.visible.y + 6.0)).expect("it is on the timeline")
        };
        let p = spot(&r, 1);
        r.click(p);
        match case {
            "two clips" => {
                let p = spot(&r, 2);
                r.h.event(Event::Mods(Mods::CMD));
                r.run(&format!("mouse {} {}", p.x, p.y));
                r.h.event(Event::MouseDown { pos: p, button: MouseButton::Left, clicks: 1 });
                r.step();
                r.h.event(Event::MouseUp { pos: p, button: MouseButton::Left });
                r.step();
                r.h.event(Event::Mods(Mods::NONE));
            }
            // (a choice that is held stays where it is when the playhead goes)
            "held elsewhere" => {
                r.sh.s.hold();
                r.sh.s.place_playhead(pn_base::Time::from_secs(13.0), false)
            }
            "nothing" => pn_views::host::select(&mut r.sh.s, vec![]),
            _ => {}
        }
        r.settle();
        let want: Vec<String> = match case {
            "two clips" => vec!["Bravo".into(), "Charlie".into()],
            "nothing" => {
                // (what is seen at the playhead)
                let t = r.sh.s.f.t;
                let q = r.app.project().active().unwrap().clone();
                q.video.iter().rev().find_map(|k| k.at(t).map(|c| vec![c.1.name.clone()])).unwrap()
            }
            _ => vec!["Bravo".into()],
        };
        let tab = r.h.tree().nodes.iter().find(|n| n.path.ends_with("browser/tabs/effects")).map(|n| n.visible.center()).unwrap();
        r.click(tab);
        (0..3).for_each(|_| r.settle());
        let f = r.h.tree().nodes.iter().find(|n| n.path.contains("/browser/effects") && n.path.ends_with("search")).map(|n| n.visible.center()).unwrap();
        r.click(f);
        r.h.text("高斯模糊");
        (0..4).for_each(|_| r.settle());
        let e = r.h.tree().nodes.iter().find(|n| n.addr == "fx:gaussian_blur" && n.visible.w > 0.0).map(|n| vec2(n.visible.x + 60.0, n.visible.cy())).expect("the blur");
        r.double(e);
        let p = r.app.project();
        let mut has: Vec<String> = p.active().unwrap().tracks().flat_map(|t| &t.clips).filter(|c| !c.fx.is_empty()).map(|c| c.name.clone()).collect();
        has.sort();
        assert_eq!(has, want, "{case}");
        let _ = What::Added;
    }
}
