//! b-point2 (C-59): what the card says is about the very thing that is pointed at. Over every control of every page, with every sort of thing in the Inspector, all tabs, in both languages:
//! each has a sentence, and none has one that is about something else (a panel for a button, "choose from the list" for a list, a sentence that several things share). And every value of every
//! effect, transition and generator has its own.
//! `BP2_OUT=file BP2_LANG=zh cargo test … all_that_it_says -- --ignored` writes all of it down, to be read.
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::{ParamSchema, schemas};
use pn_ui::core::control::is_control;
use pn_ui::prelude::*;
use pn_views::point::what::{self, Sort, Thing, Told};
use pn_views::{Obj, PAGES, Page, Shell};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

struct Rig {
    app: Arc<App>,
    sh: Shell,
    h: Headless,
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
impl Rig {
    fn bare(lang: Lang) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        let mut h = Headless::new(1920.0, 1200.0, 1.0);
        h.platform().inset = 84.0;
        Rig { sh: Shell::new(app.clone()), app, h, files: vec![], _home }
    }
    fn call(&self, tool: &str, a: Value) -> Value {
        self.app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn file(&mut self, name: &str) -> PathBuf {
        let f = std::env::temp_dir().join(format!("pn-bpoint2-{}-{:?}-{name}", std::process::id(), std::thread::current().id()).replace(['(', ')'], ""));
        self.files.push(f.clone());
        f
    }
    /// Shots, sound with an effect, a title, captions, a blur, a dissolve, a grade with a mask, a marker, a job.
    fn film(lang: Lang) -> Rig {
        let mut r = Rig::bare(lang);
        r.call("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [640, 360], "discard": true}));
        r.call("timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [640, 360], "video_tracks": 2, "audio_tracks": 2}));
        let f = r.file("sound.wav");
        pn_audio::offline::write_wav(&f, 48000, 2, 16, &(0..48000 * 2 * 12).map(|i| (i as f32 * 0.03).sin() * 0.2).collect::<Vec<f32>>()).unwrap();
        let m = r.call("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
        for (i, g) in ["smpte_bars", "gradient", "solid"].iter().enumerate() {
            r.call("place", json!({"source": {"kind": "generator", "generator": g, "duration": "3"}, "mode": "overwrite", "at": 3 * i, "track": "V1"}));
        }
        r.call("place", json!({"source": {"media": m, "in": 0, "duration": 9}, "mode": "overwrite", "at": 0, "audio_track": "A1"}));
        r.call("title", json!({"op": "add", "text": "Hello", "at": 3.5, "dur": "2"}));
        r.call("subtitle", json!({"op": "add", "text": "Words", "at": 0.4, "dur": 1.6}));
        let (c, s) = (r.clip(0), format!("clip:{}", r.seq().audio[0].clips[0].id));
        r.call("fx", json!({"op": "add", "clips": [c], "type": "gaussian_blur"}));
        r.call("fx", json!({"op": "add", "clips": [s], "type": "compressor", "domain": "audio"}));
        r.call("grade_node", json!({"op": "add", "clip": c, "kind": "corrector"}));
        r.call("grade_node", json!({"op": "window_add", "clip": c, "node": 1, "shape": "circle"}));
        r.call("transition", json!({"op": "add", "clips": [r.clip(1)], "type": "cross_dissolve", "dur": 0.4}));
        r.call("marker", json!({"op": "add", "at": "1s", "name": "m"}));
        r.call("render", json!({"op": "add", "start": false}));
        r.sh.s.page = Page::Edit;
        r.settle();
        r
    }
    fn album(lang: Lang) -> Rig {
        let mut r = Rig::bare(lang);
        r.call("project", json!({"op": "new", "name": "Photos", "discard": true}));
        let mut ids = vec![];
        for k in 0..2 {
            let px: Vec<[f32; 4]> = (0..300 * 200).map(|i| [0.3, (i % 300) as f32 / 300.0, 0.2 + k as f32 * 0.3, 1.0]).collect();
            let i = pn_media::Image { w: 300, h: 200, px, color_space: "srgb".into() };
            let f = r.file(&format!("{k}.png"));
            std::fs::write(&f, pn_media::encode_image(&i, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
            ids.push(r.call("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone())
        }
        r.call("photo", json!({"op": "album", "name": "Meadow", "ids": ids}));
        r.sh.s.page = Page::Photo;
        r.settle();
        r
    }
    fn seq(&self) -> pn_model::SequenceRef {
        self.app.project().active().unwrap().clone()
    }
    fn clip(&self, i: usize) -> String {
        format!("clip:{}", self.seq().video[0].clips[i].id)
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..8 {
            self.step();
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    fn click(&mut self, p: Vec2) {
        self.h.mouse_move(p.x, p.y);
        self.step();
        self.h.mouse_down(p.x, p.y);
        self.step();
        self.h.mouse_up(p.x, p.y);
        self.settle()
    }
    fn subjects(&self) -> Vec<Option<Obj>> {
        let q = self.seq();
        let title = q.video.iter().flat_map(|t| t.clips.iter()).find(|c| c.kind == pn_model::ClipKind::Title).map(|c| Obj::Clip(c.id));
        let cut = Obj::Transition(q.video[0].clips[1].id, pn_views::objects::Edge::Head);
        vec![
            None,
            Some(Obj::Clip(q.video[0].clips[0].id)),
            title,
            Some(Obj::Clip(q.audio[0].clips[0].id)),
            Some(Obj::Clip(q.subs[0].clips[0].id)),
            Some(Obj::Track(q.video[0].id)),
            Some(Obj::Track(q.audio[0].id)),
            Some(Obj::Track(q.subs[0].id)),
            Some(Obj::Marker(q.markers[0].id)),
            Some(cut),
            Some(Obj::Timeline(q.id)),
            self.app.project().media.keys().next().map(|m| Obj::Media(*m)),
            Some(Obj::Project),
            Some(Obj::App),
        ]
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
    /// Everything that is drawn and what the card would say of it: the widget, the thing, what is told.
    fn look(&mut self, out: &mut BTreeMap<String, (Node, Thing, Told)>) {
        let nodes: Vec<Node> = self.h.tree().nodes.iter().filter(|n| n.visible.w > 4.0 && n.visible.h > 4.0 && n.win == WindowId::MAIN).cloned().collect();
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
            sh.ui(ui);
            for n in &nodes {
                let key: String = n.path.chars().map(|c| if c.is_ascii_digit() { '#' } else { c }).collect();
                if out.contains_key(&key) {
                    continue;
                }
                let all = what::at(&sh.s, ui, n.center(), None);
                if let Some(t) = all.iter().find(|t| t.path == n.path) {
                    out.insert(key, (n.clone(), t.clone(), what::tell(&sh.s, ui, t)));
                }
            }
        });
    }
    /// The whole Inspector, down to its end.
    fn down(&mut self, out: &mut BTreeMap<String, (Node, Thing, Told)>) {
        for _ in 0..7 {
            self.look(out);
            let Some(p) = self.h.tree().nodes.iter().find(|n| n.path.ends_with("inspector/body/scroll")).map(|n| n.rect.center()) else { break };
            self.h.mouse_move(p.x, p.y);
            self.h.event(Event::Scroll { pos: p, delta: vec2(0.0, -600.0), precise: true, phase: Phase::None });
            self.settle()
        }
    }
    fn tabs(&mut self, out: &mut BTreeMap<String, (Node, Thing, Told)>) {
        let all: Vec<String> = self.h.tree().nodes.iter().filter(|n| n.role == Role::Tab && n.visible.w > 4.0 && n.reason.is_empty()).map(|n| n.path.clone()).collect();
        for t in all {
            let Some(p) = self.h.tree().nodes.iter().find(|n| n.path == t).map(|n| n.center()) else { continue };
            self.click(p);
            self.down(out)
        }
    }
}
fn everything(lang: Lang) -> BTreeMap<String, (Node, Thing, Told)> {
    let mut out = BTreeMap::new();
    let mut r = Rig::film(lang);
    for page in PAGES {
        r.h.ui.run(&format!("page.{}", page.id()));
        r.settle();
        r.settle();
        for o in if page == Page::Edit { r.subjects() } else { r.subjects().into_iter().take(2).collect() } {
            r.choose(&o);
            r.down(&mut out)
        }
        let o = r.subjects().swap_remove(1);
        r.choose(&o);
        r.tabs(&mut out)
    }
    drop(r);
    let mut r = Rig::album(lang);
    let c = r.seq().video[0].clips[0].id;
    r.choose(&Some(Obj::Clip(c)));
    r.look(&mut out);
    r.tabs(&mut out);
    pn_ui::i18n::set_thread_lang(None);
    out
}
/// A tool: all that the card says, to be read.
#[test]
#[ignore = "a tool"]
fn all_that_it_says() {
    let lang = if std::env::var("BP2_LANG").is_ok_and(|l| l == "zh") { Lang::Zh } else { Lang::En };
    let mut s = String::new();
    for (k, (n, t, d)) in everything(lang) {
        s += &format!("{k} | {:?} | {} | {} | {} · {} | {} | {} | {}\n", n.role, t.addr, t.command, t.kind, t.name, d.does, d.value, d.how)
    }
    std::fs::write(std::env::var("BP2_OUT").unwrap(), s).unwrap()
}
/// The sentences that are about any such thing, and so about none.
fn says_nothing(lang: Lang, does: &str) -> bool {
    let all: &[&str] = match lang {
        Lang::Zh => &["点开，从列表里选", "打开或关闭此项。", "在这里输入。", "切换到面板的另一部分。", "一组设置，点箭头展开或收起。"],
        _ => &["Open it and choose from the list", "Switches this on or off.", "Something can be typed here.", "Shows another part of the panel.", "A group of settings. The arrow opens and closes it."],
    };
    let of_panel = if lang == Lang::Zh { does.starts_with("位于") || does.contains("的一项设置。") } else { does.starts_with("In ") && does.contains(": ") || does.starts_with("A setting of ") };
    does.trim().is_empty() || all.contains(&does) || of_panel
}
/// Every control says what it does, in both languages.
#[test]
fn every_control_has_its_sentence() {
    for lang in [Lang::En, Lang::Zh] {
        let all = everything(lang);
        let (mut bad, mut n) = (vec![], 0);
        for (k, (node, t, d)) in &all {
            if !is_control(node.role) {
                continue;
            }
            n += 1;
            if says_nothing(lang, &d.does) {
                bad.push(format!("{k} ({:?}) {} · {}: “{}”", node.role, t.kind, t.name, d.does))
            }
        }
        println!("{lang:?}: {n} controls");
        assert!(n > 900, "{n}");
        assert!(bad.is_empty(), "{lang:?}: {} of {n}:\n{}", bad.len(), bad.join("\n"))
    }
}
/// What is beside a value is not that value: a button, a graph or a meter says what it does itself. And in Chinese a value has a Chinese name.
#[test]
fn what_is_beside_a_value_is_not_it() {
    let han = |s: &str| s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
    let mut bad = vec![];
    for (k, (node, t, d)) in everything(Lang::Zh) {
        let sets = node.path.ends_with("/value") || !matches!(node.role, Role::Button | Role::Meter | Role::Canvas | Role::Checkbox | Role::Tab | Role::Row);
        if t.sort == Sort::Value && node.addr.is_empty() && !sets {
            bad.push(format!("{k} ({:?}): {} · {}", node.role, t.kind, d.does))
        }
        if t.sort == Sort::Value && !han(&t.name) && t.name.chars().filter(|c| c.is_ascii_lowercase()).count() > 1 && node.role != Role::Radio && node.role != Role::MenuItem {
            bad.push(format!("{k}: it is called {}", t.name))
        }
        if node.role == Role::Group && !t.name.is_empty() && t.name.chars().all(|c| c.is_ascii_lowercase() || c == '_') {
            bad.push(format!("{k}: a group that is called {}", t.name))
        }
    }
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.join("\n"))
}
/// A sentence is about one thing: what is neither a value, a command nor something of the film shares none with things that are called otherwise.
#[test]
fn no_sentence_is_about_something_else() {
    // (what is the same in several places)
    const SAME: &[&str] = &["open", "split.", "height", "star", "link", "ratio", "hex", "insert.", "meter", "row", "in#", "out#", "ink", "outk", "facts", "path/", "rows/", "start", "end", "dial", "transform/", "title/", "swatch", "search", "tools/next", "tools/prev", "rating/", "#:#", "reduction", "transfer", "look", "duration", "pipe.", "V#", "A#", "S#", "desk.pick", "dock/", "tabs/", "view/", "slider", "soft", "size", "mute", "solo", "app/settings/"];
    let mut of: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (k, (node, t, d)) in everything(Lang::En) {
        let own = t.sort == Sort::Value || !t.command.is_empty() || !t.addr.is_empty() && !t.addr.starts_with("ui:");
        if own || d.does.is_empty() || !is_control(node.role) || SAME.iter().any(|x| k.contains(x)) {
            continue;
        }
        of.entry(d.does.clone()).or_default().insert(t.name.clone());
    }
    let bad: Vec<String> = of.iter().filter(|x| x.1.len() > 1).map(|x| format!("“{}”: {:?}", x.0, x.1)).collect();
    assert!(bad.is_empty(), "{}:\n{}", bad.len(), bad.join("\n"))
}
/// Every value of every effect, transition and generator has a sentence of its own; and no sentence is for a value that there is not.
#[test]
fn every_value_of_an_effect_has_its_sentence() {
    let tables: [(&str, &[ParamSchema]); 4] = [("fx", schemas::VIDEO_FX), ("afx", schemas::AUDIO_FX), ("transition", schemas::TRANSITIONS), ("generator", schemas::GENERATORS)];
    let mut bad = vec![];
    let mut n = 0;
    for (of, list) in tables {
        for s in list {
            for d in s.defs {
                n += 1;
                if what::sentence(&format!("param.{of}.{}.{}", s.id, d.id)).or_else(|| what::sentence(&format!("param.{of}.{}", d.id))).is_none() {
                    bad.push(format!("{of} {}: {}", s.id, d.id))
                }
            }
        }
        for k in what::keys().into_iter().filter_map(|k| k.strip_prefix(&format!("param.{of}.")[..])) {
            if let Some((s, id)) = k.rsplit_once('.').filter(|x| !x.0.starts_with("callout"))
                && !list.iter().any(|x| x.id == s && x.defs.iter().any(|d| d.id == id))
            {
                bad.push(format!("for nothing: {of} {k}"))
            }
        }
    }
    for s in schemas::VIDEO_FX.iter().chain(schemas::AUDIO_FX) {
        if what::sentence(&format!("fx.{}", s.id)).or_else(|| what::sentence(&format!("afx.{}", s.id))).is_none() {
            bad.push(format!("no sentence for the effect {}", s.id))
        }
    }
    println!("{n} values");
    assert!(n > 900 && bad.is_empty(), "{n}; {}:\n{}", bad.len(), bad.join("\n"))
}
