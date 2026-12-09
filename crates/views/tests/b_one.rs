//! One way of doing things (judge 39, "a person's first hour"): one name for one thing on every page, one gesture for `D`, and the words people bring
//! from other programs find the commands.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Role, Ui};
use pn_views::{Obj, Page, Shell};
use std::sync::Arc;

type Id = pn_base::Id;
struct Rig {
    sh: Shell,
    h: Headless,
    c: Vec<Id>,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl Rig {
    /// An album of six photos: the first three are a group.
    fn album(lang: Lang) -> Rig {
        set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let mut p = Project { name: "T".into(), ..Default::default() };
        let group = p.new_id();
        p.groups.push(GradeGroup { id: group, name: "G".into(), ..Default::default() });
        let mut c = vec![];
        let clips: Vec<Arc<Clip>> = (0..6)
            .map(|i| {
                let info = MediaInfo { container: "image".into(), video: vec![VideoStream { codec: "image".into(), width: 600, height: 400, frames: 1, par: 1.0, ..Default::default() }], ..Default::default() };
                let m = p.add_media(MediaItem { name: format!("DSC_{i:04}.jpg"), path: format!("/nowhere/{i}.jpg"), info, offline: true, ..Default::default() });
                c.push(p.new_id());
                Arc::new(Clip { id: c[i], media: m, name: format!("DSC_{i:04}"), group: if i < 3 { group } else { 0 }, start: Time::SECOND * i as i64, dur: Time::SECOND, ..Default::default() })
            })
            .collect();
        let t = Arc::new(Track { id: p.new_id(), kind: TrackKind::Video, clips, ..Default::default() });
        p.active_sequence = p.add_sequence(Sequence { name: "A".into(), width: 2160, height: 2160, album: true, video: vec![t], ..Default::default() });
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = Page::Photo;
        let mut r = Rig { sh, h: Headless::new(1728.0, 1117.0, 1.0), c, _home };
        r.settle();
        r
    }
    /// A timeline of two clips on the Colour page, the first one chosen.
    fn film(lang: Lang) -> Rig {
        set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let mut p = Project { next_id: 1000, ..Default::default() };
        let clips = (0..2)
            .map(|i| {
                let mut c = Clip { id: 51 + i, name: format!("Shot {i}"), kind: ClipKind::Generator, generator: "solid".into(), start: Time::SECOND * 2 * i as i64, dur: Time::SECOND * 2, ..Default::default() };
                let s = schemas::generator("solid").unwrap();
                c.gen_params.set(s, s.defs[0].id, [0.4, 0.4, 0.4, 1.0], None).unwrap();
                Arc::new(c)
            })
            .collect();
        p.active_sequence = p.add_sequence(Sequence { name: "EP01".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), video: vec![Arc::new(Track { id: 5, clips, ..Default::default() })], ..Default::default() });
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = Page::Color;
        let mut r = Rig { sh, h: Headless::new(1728.0, 1117.0, 1.0), c: vec![51, 52], _home };
        r.settle();
        r.sh.s.click(Obj::Clip(51), None);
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
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        if let Err(e) = h.run(script, &mut |ui: &mut Ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", self.h.dump());
        }
        self.settle();
    }
    fn label(&self, path: &str) -> Option<String> {
        self.h.tree().nodes.iter().find(|n| n.path == path).map(|n| n.label.clone())
    }
    fn labels(&self) -> Vec<String> {
        self.h.tree().nodes.iter().map(|n| n.label.clone()).filter(|l| !l.is_empty()).collect()
    }
    fn cell(&self, i: usize) -> String {
        let a = format!("clip:{}", self.c[i]);
        self.h.tree().nodes.iter().find(|n| n.path.contains("shots/") && n.addr == a).unwrap_or_else(|| panic!("{a}\n{}", self.h.dump())).path.clone()
    }
    fn menu(&self) -> Vec<String> {
        self.h.tree().nodes.iter().filter(|n| n.role == Role::MenuItem).map(|n| n.label.clone()).collect()
    }
    fn enabled(&self, i: usize) -> bool {
        self.sh.s.app.project().active().unwrap().clip(self.c[i]).unwrap().enabled
    }
}
/// HDR is light above white; the tab of the Colour page that grades by zones of brightness is called Zones, and so are its parameters.
#[test]
fn the_grade_by_zones_is_called_zones() {
    for (lang, zones) in [(Lang::En, "Zones"), (Lang::Zh, "分区")] {
        let r = Rig::film(lang);
        assert_eq!(r.label("color/inspector/tabs/hdr").as_deref(), Some(zones), "{}", r.h.dump());
        assert!(!r.labels().iter().any(|l| l == "HDR"), "{lang:?}: {:?}", r.labels());
        assert_eq!(pn_views::params::group_name("hdr"), zones);
    }
}
/// `D` on a photo of an album is what it is on a clip; its word is Reject, as what it leaves is called rejected, and again Undo reject.
#[test]
fn d_disables_a_photo_as_it_disables_a_clip() {
    let mut r = Rig::album(Lang::En);
    let cell = r.cell(4);
    r.run(&format!("rclick {cell}"));
    let menu = r.menu();
    assert!(menu.iter().any(|l| l.starts_with("Reject")) && !menu.iter().any(|l| l.starts_with("Disable")), "{menu:?}");
    r.run("key escape");
    r.run(&format!("click {cell}"));
    r.run("key d");
    assert!(!r.enabled(4), "D");
    r.run(&format!("rclick {cell}"));
    let menu = r.menu();
    assert!(menu.iter().any(|l| l.starts_with("Undo reject")), "{menu:?}");
    r.run("key escape");
    r.run("key d");
    assert!(r.enabled(4), "D again");
    // the same key as on a clip of a film
    let mut f = Rig::film(Lang::Zh);
    f.run("command object.enable");
    assert!(!f.sh.s.app.project().active().unwrap().clip(51).unwrap().enabled);
    let mut z = Rig::album(Lang::Zh);
    let cell = z.cell(4);
    z.run(&format!("rclick {cell}"));
    assert!(z.menu().iter().any(|l| l.starts_with("弃用")) && !z.menu().iter().any(|l| l.contains("拒绝")), "{:?}", z.menu());
}
/// A group of photos is called a group, as a group of clips is: on the Photo page, in its menus, in both languages.
#[test]
fn a_group_of_photos_is_a_group() {
    for (lang, group, set) in [(Lang::En, "Group", &["set", "sets"][..]), (Lang::Zh, "分组", &["整组", "一组", "这一组"][..])] {
        let mut r = Rig::album(lang);
        // (a group has a look of its own once it was changed)
        r.sh.s.app.call(&pn_commands::Ctx::none(), "photo", serde_json::json!({"op": "edit", "ids": [format!("clip:{}", r.c[0])], "values": {"exposure": 0.5}})).unwrap();
        r.sh.s.sel.set([Obj::Clip(r.c[0])]);
        r.sh.s.sel.lead = Some(Obj::Clip(r.c[0]));
        r.sh.s.hold();
        r.settle();
        // what the Inspector changes: the group, or this photo
        let chip = if lang == Lang::En { "Group of 3" } else { "分组 3 张" };
        assert!(r.labels().iter().any(|l| l == chip), "{lang:?}: {:?}", r.labels());
        let mut all = r.labels();
        let cell = r.cell(1);
        r.run(&format!("rclick {cell}"));
        all.extend(r.labels());
        assert!(all.iter().any(|l| l.contains(group)), "{lang:?}: {all:?}");
        // (a word of its own: "settings" is no set)
        let said = |l: &str, s: &str| if s.is_ascii() { l.split(|c: char| !c.is_alphabetic()).any(|w| w.eq_ignore_ascii_case(s)) } else { l.contains(s) };
        let bad: Vec<&String> = all.iter().filter(|l| set.iter().any(|s| said(l, s))).collect();
        assert!(bad.is_empty(), "{lang:?}: {bad:?}");
    }
}
impl Rig {
    /// The rows of the palette for what is typed, by their keys, from the top.
    fn look_for(&mut self, q: &str) -> Vec<String> {
        if self.sh.s.win.palette.is_none() {
            self.run("key cmd+k");
        }
        self.run("key cmd+a");
        self.run(&format!("type {q}"));
        let t = self.h.tree();
        t.nodes.iter().filter(|n| n.path.contains("palette") && n.role == Role::MenuItem).map(|n| n.path.rsplit('/').next().unwrap().to_string()).collect()
    }
}
/// What people call a thing in the programs they come from, and what the glossary rules out as its name, find it in ⌘K (among the first three).
const FOUND: &[(&str, &str)] = &[
    ("export", "job.quick"),
    ("export film", "job.quick"),
    ("导出", "job.quick"),
    ("ripple delete", "object.removeClose"),
    ("extract", "object.removeClose"),
    ("lift", "object.remove"),
    ("adjustment layer", "generator:adjustment"),
    ("sequence settings", "timeline.settings"),
    ("new sequence", "timeline.new"),
    ("auto captions", "subtitle.fromSpeech"),
    ("speech-to-text", "transcript.create"),
    ("virtual copy", "object.duplicate"),
    ("preferences", "app.settings"),
    ("偏好设置", "app.settings"),
    ("audio mixer", "panel.mixer"),
    ("markers", "marker.add"),
    ("blade", "cut.split"),
    ("razor", "cut.split"),
    ("nest", "clip.compound"),
    ("retime", "clip.speed"),
    ("dissolve", "transition.add"),
    ("power window", "window.circle"),
    ("colour management", "pipeline.show"),
    ("optimised media", "media.proxies"),
    ("dual system", "media.syncSound"),
    ("snapshot", "still.grab"),
    ("connect", "place.onTop"),
    ("footage", "media.import"),
    ("media pool", "panel.browser"),
    ("reject", "object.enable"),
];
#[test]
fn words_of_other_programs_find_their_commands() {
    let mut r = Rig::film(Lang::En);
    r.sh.s.page = Page::Edit;
    r.settle();
    let mut bad = vec![];
    for (q, key) in FOUND {
        let v = r.look_for(q);
        if !v.iter().take(3).any(|k| k == key) {
            bad.push(format!("'{q}' finds {:?}, not {key}", v.iter().take(4).collect::<Vec<_>>()));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// Every word of the column "Never" of the glossary finds the thing that it names, where that is something the palette has; the others are named here
/// with the reason.
#[test]
fn the_words_that_are_never_names_are_search_words() {
    // (no command, or the word is the name of something else of Pounce)
    const NOT: &[&str] = &[
        "folder (only on disk)", "record", "录像", "filter", "滤镜", "template", "layer", "auto select", "shot (except the Shots view)", "in and out of a clip", "cut (noun)",
        "handle (that is on-screen)", "flag", "旗标", "dissolve (is one kind)", "push", "shift", "delete (only for files on disk)", "caption", "captions", "cursor", "CTI", "active clip", "focus",
        "bypass (objects)", "mute (except the letter M)", "greyed out", "property", "control", "key", "keyframe lanes", "drawer", "group", "help", "info", "path", "layer (a node kind)",
        "mixer (nodes)", "plug-in (except third-party)", "shape", "keyer", "matte", "shadows", "mids", "highlights", "take", "编组 (of grades)", "HDR (that is light above white)", "zones (that is 分区)",
        "gamma", "IDT", "ODT", "tone mapping", "split", "wipe (a style of it)", "monitor", "item", "保留", "已保留", "暂停 (that is Pause)", "暂停", "paused", "focused", "deliver (verb)", "workspace", "room",
        "window", "mode", "option", "missing", "export",
    ];
    let spec = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/design/ui-spec.md")).unwrap();
    let table = &spec[spec.find("### 9.1 Glossary").unwrap()..spec.find("### 9.1a").unwrap()];
    let known = |w: &str| pn_views::palette::known::KNOWN.iter().any(|k| k.1.split(',').any(|x| x.trim().eq_ignore_ascii_case(w)));
    let mut bad = vec![];
    for line in table.lines().filter(|l| l.starts_with("| ") && !l.starts_with("| 中文")) {
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        for w in cells.get(4).map_or("", |c| c).split(", ").filter(|w| !w.is_empty()) {
            if !known(w) && !NOT.contains(&w) {
                bad.push(format!("{}: {w}", cells[1]))
            }
        }
    }
    assert!(bad.is_empty(), "words of Never that find nothing:\n{}", bad.join("\n"));
}
/// One verb for writing files of the work: pictures and sound are rendered, everything else is saved (ui-spec 9.1). No command, and no word of the photo
/// output, is called export.
#[test]
fn nothing_is_called_export() {
    let bad: Vec<String> = pn_views::registry::CMDS
        .iter()
        .filter(|d| d.en.to_lowercase().contains("export") || d.zh.contains("导出"))
        .map(|d| format!("{}: {} / {}", d.id, d.en, d.zh))
        .collect();
    assert!(bad.is_empty(), "{bad:?}");
    // (the texts are read as the window has them, not as keys that nobody registered yet)
    pn_views::strings::register();
    for lang in [Lang::En, Lang::Zh] {
        set_thread_lang(Some(lang));
        for k in ["out.go", "out.go_one", "out.which", "out.queued", "out.first", "presets.export", "browser.presets_export", "space.export"] {
            let t = pn_ui::i18n::tr(k).text;
            assert!(!t.to_lowercase().contains("export") && !t.contains("导出"), "{k}: {t}");
        }
    }
    let photo = pn_views::registry::CMDS.iter().find(|d| d.id == "photo.export").unwrap();
    assert_eq!((photo.en, photo.zh), ("Render photos…", "渲染照片…"));
}
