//! Cases of  as scripts, by their numbers. Keys are held where a hand holds them.
use pn_base::{Id, Time};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Ui};
use pn_views::desk::target::Why;
use pn_views::{Kind, Obj, Page, Shell};
use serde_json::{Value, json};
use std::time::Duration;

struct Rig {
    sh: Shell,
    h: Headless,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
fn call(app: &App, tool: &str, a: Value) -> Value {
    app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
fn generator() -> Value {
    json!({"kind": "generator", "generator": pn_model::schemas::GENERATORS[0].id, "duration": "2"})
}
impl Rig {
    /// Three generated clips of 2 s on a 25 fps timeline, Chinese.
    fn new() -> Rig {
        set_thread_lang(Some(Lang::Zh));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        call(&app, "timeline", json!({"op": "create", "name": "Main", "rate": "25"}));
        for _ in 0..3 {
            call(&app, "place", json!({"source": generator(), "mode": "append"}));
        }
        let mut sh = Shell::new(app);
        sh.s.page = Page::Edit;
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, _home };
        r.settle();
        r.sh.s.sel.clear();
        r.sh.s.sub.clear();
        r.settle();
        r
    }
    fn step(&mut self) {
        let Rig { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn settle(&mut self) {
        for _ in 0..5 {
            self.step();
            std::thread::sleep(Duration::from_millis(3));
        }
        let Rig { sh, h, .. } = self;
        h.settle(1.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let Rig { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap();
        self.settle();
    }
    /// A press of a key, as it comes from the keyboard.
    fn key(&mut self, k: &str) {
        self.run(&format!("key {k}"));
    }
    fn cmd(&mut self, id: &str) {
        self.h.ui.run(id);
        self.settle();
    }
    fn page(&mut self, p: Page) {
        self.cmd(&format!("page.{}", p.id()));
        assert_eq!(self.sh.s.page, p);
    }
    fn clips(&self) -> Vec<Id> {
        self.sh.s.seq().unwrap().video[0].clips.iter().map(|c| c.id).collect()
    }
    fn steps(&self) -> usize {
        self.sh.s.app.engine.doc.history().len()
    }
    fn last(&self) -> String {
        pn_views::history::step_name(self.sh.s.app.engine.doc.history().last().unwrap())
    }
    /// What the hint line says.
    fn said(&self) -> String {
        self.h.ui.said().map(|s| s.0.to_string()).unwrap_or_default()
    }
    fn toast(&self) -> String {
        self.sh.s.notices.last().map(|n| n.text.clone()).unwrap_or_default()
    }
    /// A press on a clip, wherever the page shows it.
    fn click_first(&mut self, id: Id) {
        self.sh.s.click(Obj::Clip(id), None);
        self.settle();
    }
    fn click_clip(&mut self, id: Id) {
        self.run(&format!("click edit/timeline/tracks/clip.{id}"));
    }
}
/// A key that is held for a while, as a hand does it.
impl Rig {
    fn hold(&mut self, k: &str, secs: f32) {
        self.run(&format!("keydown {k}\nwait {secs}\nkeyup {k}"));
    }
    fn t(&self) -> Time {
        self.sh.s.playback().position()
    }
    fn clip(&self, id: Id) -> std::sync::Arc<pn_model::Clip> {
        self.sh.s.seq().unwrap().clip(id).unwrap().clone()
    }
    /// The clip whose picture is shown.
    fn shown(&self) -> Option<Id> {
        self.sh.s.clip_under_playhead().map(|c| c.id)
    }
    fn target(&self) -> Option<Id> {
        self.sh.s.target_clip().map(|c| c.id)
    }
    fn cell(&self, id: Id) -> String {
        let a = format!("clip:{id}");
        self.h.tree().nodes.iter().find(|n| n.path.contains("shots") && n.addr == a).map(|n| n.path.clone()).unwrap()
    }
    /// What is said about a clip in the timeline.
    fn states(&self, id: Id) -> String {
        self.h.tree().find(&format!("edit/timeline/tracks/clip.{id}")).unwrap().value.clone()
    }
    fn until(&mut self, what: &str, f: impl Fn(&mut Rig) -> bool) {
        for _ in 0..600 {
            if f(self) {
                return;
            }
            self.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("{what}");
    }
}
/// A second of silence.
fn wav(seconds: usize) -> Vec<u8> {
    let data = vec![0u8; 96_000 * seconds];
    let mut w = b"RIFF".to_vec();
    w.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    for x in [1u16, 1] {
        w.extend_from_slice(&x.to_le_bytes());
    }
    w.extend_from_slice(&48000u32.to_le_bytes());
    w.extend_from_slice(&96000u32.to_le_bytes());
    for x in [2u16, 16] {
        w.extend_from_slice(&x.to_le_bytes());
    }
    w.extend_from_slice(b"data");
    w.extend_from_slice(&(data.len() as u32).to_le_bytes());
    w.extend(data);
    w
}
fn secs(n: i64) -> Time {
    Time::SECOND * n
}

// ------------------------------------------------------------------ N4: ↑ ↓ in Shots
#[test]
fn n4_arrows_in_shots_bring_the_playhead() {
    let mut r = Rig::new();
    let v = r.clips();
    r.page(Page::Color);
    let c = r.cell(v[0]);
    r.run(&format!("click {c}"));
    for i in [1, 2, 2] {
        r.hold("down", 0.05);
        assert_eq!((r.target(), r.shown()), (Some(v[i]), Some(v[i])), "the target is what is shown");
        assert!(!r.sh.s.held && !r.sh.s.follows() && !r.sh.s.off_screen());
        assert_eq!(r.sh.s.target_why(), Why::Current);
    }
    r.hold("up", 0.05);
    assert_eq!((r.target(), r.shown()), (Some(v[1]), Some(v[1])));
    // the wheels grade what is seen; from the wheel ↓ goes on to the next shot with the same wheel
    r.run("drag color/inspector/gain/puck 30 0");
    assert!(r.clip(v[1]).grade.is_some() && r.clip(v[0]).grade.is_none() && r.clip(v[2]).grade.is_none());
    r.hold("down", 0.05);
    assert_eq!((r.target(), r.shown()), (Some(v[2]), Some(v[2])));
    r.run("drag color/inspector/gain/puck 30 0");
    assert!(r.clip(v[2]).grade.is_some());
    // several are held, as before
    r.run(&format!("click {}", r.cell(v[0])));
    r.run("key shift+down");
    assert!(r.sh.s.held && r.sh.s.sel.len() == 2);
}
#[test]
fn n4_a_covered_shot_is_gone_to_where_it_is_seen() {
    let mut r = Rig::new();
    let v = r.clips();
    // a clip on V2 over the first second of the second clip, and to the end of the first
    call(
        &r.sh.s.app,
        "place",
        json!({"source": {"kind": "generator", "generator": pn_model::schemas::GENERATORS[0].id, "duration": "2"}, "mode": "overwrite", "at": "1s", "track": "V2"}),
    );
    r.settle();
    r.page(Page::Color);
    r.run(&format!("click {}", r.cell(v[1])));
    assert_eq!((r.target(), r.shown()), (Some(v[1]), Some(v[1])), "pressed");
    assert_eq!(r.t(), secs(3));
    let over = r.sh.s.seq().unwrap().video[1].clips[0].id;
    r.run(&format!("click {}", r.cell(over)));
    assert_eq!((r.target(), r.shown()), (Some(over), Some(over)));
    r.sh.s.place_playhead(secs(2), false);
    r.settle();
    r.hold("down", 0.05);
    assert_eq!(r.target(), r.shown());
}
#[test]
fn n4_one_rule_on_three_pages() {
    // the same presses choose the same clips and bring the same picture on Edit and Color
    let mut seen: Vec<Vec<(Option<Id>, bool, bool)>> = vec![];
    for page in [Page::Edit, Page::Color] {
        let mut r = Rig::new();
        r.page(page);
        let first = r.clips()[0];
        let mut v = vec![];
        r.key("home");
        for k in ["down", "down", "up", "down", "up", "up"] {
            r.hold(k, 0.04);
            assert_eq!(r.target(), r.shown(), "{page:?} {k}");
            v.push((r.target().map(|c| c - first), r.sh.s.held, r.sh.s.follows()));
        }
        seen.push(v);
    }
    assert_eq!(seen[0], seen[1]);
    assert!(seen[0].iter().all(|x| !x.1 && !x.2), "{seen:?}");
}
// ------------------------------------------------------------------ N1: chosen and following
#[test]
fn n1_arrows_choose() {
    let mut r = Rig::new();
    let v = r.clips();
    r.click_clip(v[0]);
    r.hold("down", 0.05);
    assert_eq!(r.sh.s.ids(Kind::Clip), [v[1]]);
    r.hold("backspace", 0.05);
    assert_eq!(r.last(), format!("移除 · {}", pn_model::schemas::GENERATORS[0].en));
    assert!(r.sh.s.seq().unwrap().clip(v[1]).is_none());
    // the plainest pass over a rough cut
    let mut r = Rig::new();
    let v = r.clips();
    for k in ["home", "down", "down", "shift+backspace"] {
        r.key(k);
    }
    assert_eq!(r.clips(), [v[0], v[1]]);
}
#[test]
fn n1_chosen_and_following_look_different() {
    let mut r = Rig::new();
    let v = r.clips();
    r.click_clip(v[0]);
    assert_eq!(r.sh.s.target_why(), Why::Current);
    assert!(!r.states(v[0]).contains("following"));
    let header =
        |r: &Rig| r.h.tree().nodes.iter().filter(|n| n.path.contains("inspector")).any(|n| n.label == "跟随" || n.value.contains("跟随"));
    let d = std::env::var_os("I2_PNG").map_or_else(|| std::env::temp_dir().join(format!("pounce-i2-look-{}", std::process::id())), std::path::PathBuf::from);
    std::fs::create_dir_all(&d).unwrap();
    let mut picture = |r: &mut Rig, n: &str| {
        r.h.save_png(d.join(n)).unwrap();
        std::fs::read(d.join(n)).unwrap()
    };
    let chosen = picture(&mut r, "chosen.png");
    assert!(!header(&r));
    // the playhead goes to another clip, and back
    r.sh.s.place_playhead(secs(3), false);
    r.settle();
    assert_eq!((r.sh.s.ids(Kind::Clip), r.sh.s.target_why()), (vec![v[1]], Why::Following));
    assert!(r.states(v[1]).contains("following"), "{}", r.states(v[1]));
    r.sh.s.place_playhead(secs(1), false);
    r.settle();
    assert_eq!((r.sh.s.ids(Kind::Clip), r.sh.s.target_why()), (vec![v[0]], Why::Following));
    let following = picture(&mut r, "following.png");
    assert!(chosen != following, "the outline is another one");
    r.key("backspace");
    assert!(r.said().contains("先点按"), "{}", r.said());
    // a press chooses what followed
    r.click_clip(v[0]);
    assert_eq!(r.sh.s.target_why(), Why::Current);
}
// ------------------------------------------------------------------ N2: one place for everything that places
/// A clip of the sound file was placed with `,`: the playhead rests on its last picture.
fn placed(name: &str) -> (Rig, std::path::PathBuf, Id) {
    let d = std::env::temp_dir().join(format!("pounce-i2-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("a.wav"), wav(2)).unwrap();
    let mut r = Rig::new();
    let o = call(&r.sh.s.app, "media_import", json!({"paths": [d.join("a.wav")]}));
    let m: Id = o["imported"][0]["id"].as_str().unwrap().trim_start_matches("media:").parse().unwrap();
    r.settle();
    r.key("end");
    r.sh.s.click(Obj::Media(m), None);
    r.sh.s.show_source(m);
    r.settle();
    r.key(",");
    let c = r.sh.s.seq().unwrap().audio[0].clips.last().unwrap().clone();
    assert_eq!(r.t() + r.sh.s.rate().frame_dur(), c.end(), "the last picture: {}", r.said());
    (r, d, c.id)
}
#[test]
fn n2_everything_is_placed_behind_the_last_one() {
    for what in ["key", "title", "marker", "paste", "plate", "generator"] {
        let (mut r, d, c) = placed(what);
        let end = r.clip(c).end();
        if let Some(d) = std::env::var_os("I2_PNG").filter(|_| what == "key") {
            r.h.save_png(std::path::PathBuf::from(d).join("insertion.png")).unwrap();
        }
        assert!(r.h.tree().find("insertion").is_some(), "the place is shown");
        match what {
            "key" => r.key("."),
            "marker" => r.key("m"),
            "paste" => {
                r.sh.s.click(Obj::Clip(r.clips()[0]), None);
                r.key("cmd+c");
                r.sh.s.sel.clear();
                r.sh.s.place_playhead(end - r.sh.s.rate().frame_dur(), false);
                r.settle();
                r.key("cmd+v");
            }
            "plate" => {
                let a = pn_views::verbs::cut::aim(&r.sh.s, "overwrite", vec![json!({"kind": "adjustment"})]).unwrap();
                call(&r.sh.s.app, "place", a);
            }
            _ => {
                let o = Obj::Preset(if what == "title" {
                    "title:basic".into()
                } else {
                    format!("generator:{}", pn_model::schemas::GENERATORS[0].id).into()
                });
                let (tool, a) = pn_views::browser::apply::command(&r.sh.s, &o, &[]).unwrap();
                call(&r.sh.s.app, tool, a);
            }
        }
        r.settle();
        let q = r.sh.s.seq().unwrap().clone();
        assert_eq!(q.clip(c).map(|x| x.end()), Some(end), "{what}: nothing of the last one is lost");
        let starts: Vec<Time> = q.tracks().flat_map(|t| &t.clips).map(|x| x.start).chain(q.markers.iter().map(|m| m.t)).collect();
        assert!(starts.contains(&end), "{what}: {starts:?}, not at {end:?}");
        let _ = std::fs::remove_dir_all(d);
    }
}
#[test]
fn n2_elsewhere_the_playhead_is_the_place() {
    let (mut r, d, _) = placed("else");
    let t = r.t() - r.sh.s.rate().frame_dur();
    r.sh.s.place_playhead(t, false);
    r.settle();
    assert!(r.h.tree().find("insertion").is_none());
    r.key("m");
    assert_eq!(r.sh.s.seq().unwrap().markers[0].t, t);
    assert!(r.last().starts_with("添加标记 · 00:"), "{}", r.last());
    let _ = std::fs::remove_dir_all(d);
}
// ------------------------------------------------------------------ N3: the looks list
#[test]
fn n3_arrows_belong_to_the_looks_list() {
    for page in [Page::Color, Page::Edit] {
        let mut r = Rig::new();
        let v = r.clips();
        r.page(page);
        r.click_first(v[0]);
        let (tab, list) = if page == Page::Color {
            ("color/secondary/tabs/looks", "color/secondary/looks/looks/rows")
        } else {
            ("edit/browser/tabs/looks", "edit/browser/looks/looks/rows")
        };
        r.run(&format!("click {tab}"));
        r.until("the list", |r| r.h.tree().find(&format!("{list}/builtin:print_cool/row")).is_some());
        r.run(&format!("click {list}/builtin:print_cool/row"));
        let row = |r: &Rig| r.sh.s.sel.lead.clone();
        let first = row(&r).unwrap();
        assert_eq!(first.kind(), Kind::Lut);
        let mut was = first.clone();
        for _ in 0..3 {
            // the pointer rests on the first row all the time
            r.hold("down", 0.04);
            let now = row(&r).unwrap();
            assert!(now != was && now.kind() == Kind::Lut, "{page:?}: {now:?}");
            assert_eq!(r.sh.s.ids(Kind::Clip), [0; 0], "no shot was taken");
            assert_eq!(r.target(), Some(v[0]), "and the target is what it was");
            r.until("the preview follows the keys", |r| {
                r.sh.s.preview.as_deref() == Some(pn_views::browser::apply::name(&r.sh.s, &now).as_str())
            });
            was = now;
        }
        // the pointer moves: the row under it is previewed again
        let (x, y) = {
            let n = r.h.tree().find(&format!("{list}/builtin:print_cool/row")).unwrap();
            (n.rect.cx(), n.rect.cy() + 5.0)
        };
        r.h.mouse_move(x, y);
        r.settle();
        let name = pn_views::browser::apply::name(&r.sh.s, &first);
        r.until("the preview under the pointer", |r| r.sh.s.preview.as_deref() == Some(name.as_str()));
    }
}
// ------------------------------------------------------------------ N5: removing a look
#[test]
fn n5_a_removed_look_comes_back() {
    let mut r = Rig::new();
    r.run("click edit/browser/tabs/looks");
    let row = "edit/browser/looks/looks/rows/builtin:teal_orange/row";
    r.until("the list", |r| r.h.tree().find(row).is_some());
    r.run(&format!("click {row}"));
    r.key("backspace");
    r.until("gone", |r| r.h.tree().find(row).is_none());
    r.until("said", |r| r.toast().contains("已移出风格库"));
    r.run("click 撤销");
    r.until("back", |r| r.h.tree().find(row).is_some());
    assert!(r.toast().contains("已恢复"), "{}", r.toast());
}
// ------------------------------------------------------------------ N7: Space
#[test]
fn n7_space_plays_however_long_it_is_pressed() {
    for secs in [0.05, 0.28, 0.6] {
        let mut r = Rig::new();
        r.key("home");
        r.hold("space", secs);
        assert!(r.sh.s.playback().is_playing(), "{secs}");
        r.hold("space", secs);
        assert!(!r.sh.s.playback().is_playing(), "{secs}");
    }
    // the momentary keys stay momentary
    let mut r = Rig::new();
    r.hold("c", 0.5);
    assert!(!r.h.ui.cmds.is_on("viewer.compare"));
}
// ------------------------------------------------------------------ N8
#[test]
fn n8_reasons_are_true() {
    let (mut r, d, _) = placed("why");
    let m = *r.sh.s.f.p.media.keys().next().unwrap();
    let track = r.sh.s.seq().unwrap().audio[0].id;
    r.sh.s.place_playhead(secs(1), false);
    r.settle();
    assert!(r.shown().is_some());
    for o in [Obj::Media(m), Obj::Track(track)] {
        for k in ["cmd+r", "alt+cmd+l", "alt+f", "ctrl+g", "f", "alt+n", "v", ";"] {
            r.sh.s.click(o.clone(), None);
            r.settle();
            r.key(k);
            assert!(!r.said().contains("播放头下也没有片段"), "{o:?} {k}: {}", r.said());
        }
    }
    let _ = std::fs::remove_dir_all(d);
}
#[test]
fn n8_one_action_one_toast() {
    let (mut r, d, _) = placed("toast");
    let m = *r.sh.s.f.p.media.keys().next().unwrap();
    r.page(Page::Media);
    r.sh.s.click(Obj::Media(m), None);
    r.settle();
    let n = r.sh.s.notices.len();
    r.key(".");
    assert_eq!(r.sh.s.notices.len(), n + 1, "{:?}", r.sh.s.notices.iter().map(|x| &x.text).collect::<Vec<_>>());
    assert!(r.toast().starts_with("覆盖 · "), "{}", r.toast());
    r.run("click 显示");
    assert_eq!(r.sh.s.page, Page::Edit);
    let _ = std::fs::remove_dir_all(d);
}
#[test]
fn n8_a_split_clip_is_not_covered() {
    let (mut r, d, _) = placed("split");
    let m = *r.sh.s.f.p.media.keys().next().unwrap();
    r.sh.s.place_playhead(secs(7), false);
    r.sh.s.click(Obj::Media(m), None);
    r.settle();
    r.key(",");
    assert!(!r.toast().contains("覆盖"), "{}", r.toast());
    let _ = std::fs::remove_dir_all(d);
}
#[test]
fn n8_a_keyframe_of_two_values_opens() {
    let mut r = Rig::new();
    let v = r.clips();
    r.click_clip(v[0]);
    call(&r.sh.s.app, "keyframe", json!({"op": "add", "target": format!("clip:{}", v[0]), "param": "zoom", "at": "1s"}));
    r.settle();
    r.run("key alt+cmd+6\nwait 0.4");
    let key =
        r.h.tree().nodes.iter().find(|n| n.path.contains(&format!("clip:{}.zoom@", v[0]))).map(|n| n.path.clone()).expect("the keyframe");
    r.run(&format!("click {key}"));
    r.key("enter");
    assert!(!r.said().contains("没有可做"), "{}", r.said());
    assert!(r.h.ui.editing_text(), "a number is open for typing");
    r.run("type 120");
    r.key("enter");
    assert!(r.last().contains("缩放"), "{}", r.last());
}
