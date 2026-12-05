//! The palette finds everything by its name (ui-command-palette): every command, effect, transition, generator, title and setting, every clip, item, bin,
//! timeline and marker, in Chinese, in English, by pinyin and by initials; what is typed as a name has that thing on top.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Role, Ui};
use pn_views::{Obj, Page, Shell, registry};
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
struct Rig {
    sh: Shell,
    h: Headless,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
/// A film with names in both languages.
fn film() -> Project {
    let mut p = Project { name: "Trip".into(), ..Default::default() };
    let d = R.from_frame(500);
    let item = |p: &mut Project, n: &str| {
        let info = MediaInfo { duration: d, video: vec![VideoStream { codec: "h264".into(), rate: R, duration: d, width: 1920, height: 1080, frames: 500, par: 1.0, ..Default::default() }], ..Default::default() };
        p.add_media(MediaItem { name: n.into(), path: format!("/m/{n}.mov"), info, offline: true, ..Default::default() })
    };
    let (a, b) = (item(&mut p, "海边日出"), item(&mut p, "Harbour wide"));
    for n in ["第一天", "Pickups"] {
        let id = p.new_id();
        p.bins.push(Bin { id, name: n.into(), ..Default::default() });
    }
    let mut clips = vec![];
    for (i, (m, n)) in [(a, "奔跑的孩子"), (b, "Crane shot")].into_iter().enumerate() {
        clips.push(Arc::new(Clip { id: p.new_id(), media: m, name: n.into(), start: R.from_frame(i as i64 * 50), dur: R.from_frame(50), ..Default::default() }));
    }
    let t = Track { id: p.new_id(), clips, target: true, ..Default::default() };
    let marks = [("灯塔", 10), ("Fix flare", 60)].map(|(n, at)| Marker { id: p.new_id(), t: R.from_frame(at), name: n.into(), ..Default::default() });
    let q = Sequence { name: "成片".into(), rate: R, width: 1920, height: 1080, video: vec![Arc::new(t)], markers: marks.to_vec(), ..Default::default() };
    p.active_sequence = p.add_sequence(q);
    p.add_sequence(Sequence { name: "Rough cut".into(), rate: R, width: 1920, height: 1080, ..Default::default() });
    p
}
impl Rig {
    fn new(lang: Lang) -> Rig {
        set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::with(Document::new(film())));
        pn_views::prefs::install(&app);
        let mut sh = Shell::new(app);
        sh.s.page = Page::Edit;
        let mut r = Rig { sh, h: Headless::new(1728.0, 1117.0, 1.0), _home };
        r.steps(10);
        let c = r.sh.s.seq().unwrap().video[0].clips[0].id;
        r.sh.s.click(Obj::Clip(c), None);
        r.steps(4);
        r
    }
    fn steps(&mut self, n: usize) {
        let Rig { sh, h, .. } = self;
        for _ in 0..n {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}"));
    }
    /// Keys and names of the rows, from the top.
    fn rows(&mut self, q: &str) -> Vec<(String, String)> {
        if !self.sh.s.win.palette.is_some() {
            self.run("key cmd+k");
            self.steps(2);
        }
        self.run("key cmd+a");
        self.run(&format!("type {q}"));
        self.steps(2);
        self.h
            .tree()
            .nodes
            .iter()
            .filter(|n| n.path.contains("palette") && n.role == Role::MenuItem)
            .map(|n| (n.path.rsplit('/').next().unwrap().to_string(), n.label.clone()))
            .collect()
    }
}
/// What is looked for, the query, and where it should stand.
struct Ask {
    key: String,
    name: String,
    query: String,
    way: &'static str,
}
fn asks(r: &Rig) -> Vec<Ask> {
    let mut v = vec![];
    let mut add = |key: String, shown: &str, en: &str, zh: &str| {
        for (way, q) in [("English", en), ("Chinese", zh)] {
            if !q.is_empty() {
                v.push(Ask { key: key.clone(), name: shown.into(), query: q.to_lowercase(), way });
            }
        }
        if !zh.is_ascii() {
            let latin: String = pn_ui::text::ct::to_latin(zh).to_lowercase().split_whitespace().collect();
            // (a name with Latin letters in it is found by its words)
            if latin.bytes().all(|b| b.is_ascii_lowercase()) {
                v.push(Ask { key: key.clone(), name: shown.into(), query: latin, way: "pinyin" });
            }
        }
    };
    let pick = |en: &'static str, zh: &'static str| if pn_ui::i18n::lang() == Lang::Zh { zh } else { en };
    for d in registry::CMDS.iter().filter(|d| r.h.ui.cmds.reason(d.id).is_none() && !d.hidden) {
        add(d.id.into(), pick(d.en, d.zh), d.en, d.zh);
    }
    for x in schemas::VIDEO_FX.iter().chain(schemas::AUDIO_FX) {
        add(format!("fx:{}", x.id), pick(x.en, x.zh), x.en, x.zh);
    }
    for x in schemas::TRANSITIONS {
        add(format!("transition:{}", x.id), pick(x.en, x.zh), x.en, x.zh);
    }
    for x in schemas::GENERATORS {
        add(format!("generator:{}", x.id), pick(x.en, x.zh), x.en, x.zh);
    }
    for x in schemas::TITLE_PRESETS {
        add(format!("title:{}", x.id), pick(x.en, x.zh), x.en, x.zh);
    }
    // (what this version does not have is not to be found)
    for d in pn_views::prefs::DEFS.iter().filter(|d| !pn_commands::doors::held_setting(d.id)) {
        add(format!("app.{}", d.id), d.name(), d.en, d.zh);
    }
    let p = r.sh.s.app.project();
    let own = |key: String, name: &str, v: &mut dyn FnMut(String, &str, &str, &str)| if name.is_ascii() { v(key, name, name, "") } else { v(key, name, "", name) };
    for c in p.active().unwrap().video[0].clips.iter() {
        own(format!("clip:{}", c.id), &c.name, &mut add);
    }
    p.media.values().for_each(|m| own(format!("media:{}", m.id), &m.name, &mut add));
    p.bins.iter().for_each(|b| own(format!("bin:{}", b.id), &b.name, &mut add));
    p.sequences.values().for_each(|s| own(format!("timeline:{}", s.id), &s.name, &mut add));
    p.active().unwrap().markers.iter().for_each(|m| own(format!("marker:{}", m.id), &m.name, &mut add));
    v
}
#[test]
fn everything_is_on_top_by_its_name() {
    for lang in [Lang::En, Lang::Zh] {
        let mut r = Rig::new(lang);
        let all = asks(&r);
        // parameters of the clip are found by the same names
        let latin = |zh: &str| pn_ui::text::ct::to_latin(zh).to_lowercase().split_whitespace().collect::<String>();
        let params: std::collections::BTreeSet<String> = [schemas::clip_video(), schemas::clip_audio(), schemas::node()].iter().flat_map(|s| &s.defs[..]).flat_map(|d| [d.en.to_lowercase(), d.zh.to_string(), latin(d.zh)]).collect();
        assert!(all.len() > 1300, "{}", all.len());
        let (mut bad, mut missing) = (vec![], vec![]);
        for a in &all {
            let rows = r.rows(&a.query);
            let here = |x: &(String, String)| x.0 == a.key || x.0.ends_with(&a.key);
            // another thing of the same name is as good: the palette says what it is
            let same = |x: &(String, String)| x.1.eq_ignore_ascii_case(&a.name) || all.iter().any(|b| b.query == a.query && b.key == x.0) || x.0.contains('.') && params.contains(&a.query);
            match rows.first() {
                Some(x) if here(x) || same(x) => {}
                Some(x) if rows.iter().any(here) => bad.push(format!("{} '{}' finds {} '{}' before {}", a.way, a.query, x.0, x.1, a.key)),
                _ => missing.push(format!("{} '{}' does not find {}: {:?}", a.way, a.query, a.key, rows.first())),
            }
        }
        println!("{lang:?}: {} queries, {} not on top, {} not found", all.len(), bad.len(), missing.len());
        assert!(missing.is_empty() && bad.is_empty(), "{} of {} not found:\n{}\n{} not on top:\n{}", missing.len(), all.len(), missing[..missing.len().min(40)].join("\n"), bad.len(), bad[..bad.len().min(60)].join("\n"));
    }
    set_thread_lang(None);
}
/// What is found is run, or gone to.
#[test]
fn what_is_found_is_done() {
    let mut r = Rig::new(Lang::En);
    let p = r.sh.s.app.project();
    let clip = p.active().unwrap().video[0].clips[1].clone();
    r.rows("crane shot");
    r.run("key enter");
    r.steps(6);
    assert_eq!(r.sh.s.sel.to_vec(), [Obj::Clip(clip.id)], "a clip is gone to");
    let first = p.active().unwrap().video[0].clips[0].id;
    r.sh.s.click(Obj::Clip(first), None);
    r.steps(3);
    r.rows("gaussian blur");
    r.run("key enter");
    r.steps(6);
    let fx = |r: &Rig| r.sh.s.app.project().active().unwrap().clip(first).unwrap().fx.iter().map(|x| x.kind.clone()).collect::<Vec<_>>();
    assert_eq!(fx(&r), ["gaussian_blur"], "an effect is put on the clip");
    let m = p.media.values().find(|m| m.name == "海边日出").unwrap().id;
    r.rows("haibianrichu");
    r.run("key enter");
    r.steps(6);
    assert_eq!(r.sh.s.sel.to_vec(), [Obj::Media(m)], "an item by its pinyin");
}
