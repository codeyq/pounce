//! Automatic grading that has no proof for an exposure says what it would have been, and a person takes it with one press: in the message, on the
//! desk, in the information about the value. In both languages.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Role};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::sync::Arc;

const CLIPS: [Id; 4] = [51, 52, 53, 54];
/// Where the button stands.
const TOAST: &str = "toast";
const DESK: &str = "inspector/";
const WHY: &str = "why";
struct Rig {
    sh: Shell,
    h: Headless,
    /// Last: it goes after everything that writes into it.
    _home: pn_base::Home,
}
impl Rig {
    /// Dark walls 1 and 3, one that is right, and one that is light.
    fn new(lang: Lang, w: f32, h: f32) -> Rig {
        pn_ui::i18n::set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let mut p = Project { next_id: 1000, ..Default::default() };
        (p.color.working, p.color.output, p.color.drt) = ("rec709-g24".into(), "rec709-g24".into(), "none".into());
        let s = schemas::generator("solid").unwrap();
        let clips = CLIPS
            .iter()
            .zip([0.25f32, 0.45, 0.28, 0.25])
            .enumerate()
            .map(|(i, (id, v))| {
                let mut c = Clip { id: *id, name: format!("Shot {}", i + 1), kind: ClipKind::Generator, generator: "solid".into(), start: Time::SECOND * 2 * i as i64, dur: Time::SECOND * 2, ..Default::default() };
                c.gen_params.set(s, s.defs[0].id, [v, v, v, 1.0], None).unwrap();
                Arc::new(c)
            })
            .collect();
        let v = Track { id: 5, clips, ..Default::default() };
        let id = p.add_sequence(Sequence { name: "EP01".into(), width: 1920, height: 1080, rate: FrameRate::new(25, 1), video: vec![Arc::new(v)], ..Default::default() });
        p.active_sequence = id;
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = Page::Color;
        let mut r = Rig { sh, h: Headless::new(w, h, 1.0), _home };
        r.step(6);
        r.sh.s.click(Obj::Clip(CLIPS[0]), None);
        r.step(4);
        r
    }
    fn step(&mut self, n: usize) {
        for _ in 0..n {
            let sh = &mut self.sh;
            self.h.step(1.0 / 60.0, &mut |ui| sh.ui(ui));
        }
    }
    fn run(&mut self, script: &str) {
        let sh = &mut self.sh;
        if let Err(e) = self.h.run(script, &mut |ui| sh.ui(ui)) {
            panic!("{script}: {e:#}\n{}", self.h.dump());
        }
        self.step(3);
    }
    /// Automatic grading of the target, and its message.
    fn auto(&mut self) -> String {
        let n = self.sh.s.notices.len();
        self.run("command grade.auto");
        let t = std::time::Instant::now();
        while self.sh.s.notices.len() == n {
            assert!(t.elapsed().as_secs() < 60, "no answer");
            self.step(1);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        self.step(3);
        self.sh.s.notices.last().unwrap().text.clone()
    }
    fn exposure(&self, i: usize) -> f32 {
        let p = self.sh.s.app.engine.doc.snapshot();
        let c = p.active().unwrap().clip(CLIPS[i]).unwrap().clone();
        c.grade.as_ref().map_or(0.0, |g| g.nodes[0].params.float(schemas::node(), "exposure", Time::ZERO))
    }
    fn pos(&self) -> usize {
        self.sh.s.app.engine.doc.position().0
    }
    fn call(&mut self, tool: &str, a: Value) {
        self.sh.s.app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}"));
        self.step(3);
    }
    /// The button that takes the suggestion, by a part of where it is: (path, label).
    fn take(&self, at: &str) -> Option<(String, String)> {
        let of = |l: &str| (l.starts_with("Apply ") && l.contains("stops")) || (l.starts_with("应用 ") && l.contains('档'));
        let n = self.h.tree().nodes.iter().find(|n| of(&n.label) && n.role == Role::Button && n.path.contains(at))?;
        Some((n.path.clone(), n.label.clone()))
    }
    fn press_take(&mut self, at: &str) -> String {
        let (path, label) = self.take(at).unwrap_or_else(|| panic!("no button in {at}\n{}", self.h.dump()));
        self.run(&format!("click {path}"));
        label
    }
}
/// "Apply +0.8 stops" → 0.8
fn amount(label: &str) -> f32 {
    let t: String = label.chars().filter(|c| c.is_ascii_digit() || "+.\u{2212}".contains(*c)).collect();
    t.trim_start_matches('+').replace('\u{2212}', "-").parse().unwrap_or_else(|_| panic!("{label}"))
}
#[test]
fn a_suggestion_is_taken_with_one_press() {
    for (lang, w, h) in [(Lang::En, 1728.0, 1117.0), (Lang::Zh, 1280.0, 800.0)] {
        // ---- the message
        let mut r = Rig::new(lang, w, h);
        let text = r.auto();
        let words = if lang == Lang::En { ("Exposure left alone", "proves") } else { ("曝光未动", "依据") };
        assert!(text.contains(words.0) && text.contains(words.1), "{text}");
        let label = r.take(TOAST).unwrap_or_else(|| panic!("{}", r.h.dump())).1;
        let n = amount(&label);
        assert!(n > 0.4 && text.contains(&format!("+{n:.1}")), "{label}: {text}");
        let (left, pos) = (r.exposure(0), r.pos());
        assert!(left <= 0.121, "never by itself: {left}");
        // it stays so, however long one waits
        r.run("wait 3");
        assert_eq!((r.exposure(0), r.pos()), (left, pos));
        r.press_take(TOAST);
        assert_eq!((r.exposure(0), r.pos()), (n, pos + 1), "exactly that, one step");
        assert!(r.take("").is_none(), "nothing is left to take: {:?}", r.take(""));
        let last = r.sh.s.app.engine.doc.history().last().map(|x| x.label.clone()).unwrap_or_default();
        assert!(last.contains(&format!("+{n:.1}")) && last.contains("Shot 1"), "{last}");
        r.run("key cmd+z");
        assert_eq!((r.exposure(0), r.pos()), (left, pos));

        // ---- the desk: there as long as the picture is as automatic grading left it
        assert_eq!(r.press_take(DESK), label);
        assert_eq!((r.exposure(0), r.pos()), (n, pos + 1));
        assert!(r.take("").is_none());
        r.run("key cmd+z");
        assert!(r.take(DESK).is_some(), "after an undo it can be taken again");
        // somebody has an opinion: no suggestion any more
        r.run("dblclick inspector/top/exposure/value\nkey cmd+a\ntype -0.3\nkey enter");
        assert!((r.exposure(0) + 0.3).abs() < 1e-5);
        assert!(r.take("").is_none() && r.h.ui.cmds.reason("grade.suggested").is_some());
        r.run("key cmd+z");
        assert!(r.take(DESK).is_some() && r.h.ui.cmds.reason("grade.suggested").is_none());

        // ---- the information about the value
        r.run("click inspector/top/exposure\ncommand object.why");
        let d = r.h.dump();
        assert!(d.contains(words.1) && r.h.tree().find("why/0").is_some(), "{d}");
        assert_eq!(r.press_take(WHY), label);
        assert_eq!((r.exposure(0), r.pos()), (n, pos + 1));
        // by command, and the undo of the automatic grading takes the suggestion with it
        r.run("key escape\nkey cmd+z\ncommand grade.suggested");
        assert_eq!(r.exposure(0), n);
        r.run("key cmd+z\nkey cmd+z");
        assert!(r.take("").is_none() && r.exposure(0) == 0.0, "{}", r.exposure(0));

        // ---- nothing to suggest
        let mut r = Rig::new(lang, w, h);
        r.sh.s.click(Obj::Clip(CLIPS[1]), None);
        r.step(4);
        r.auto();
        assert!(r.take("").is_none() && r.h.ui.cmds.reason("grade.suggested").is_some());
    }
}
#[test]
fn several_clips_get_what_was_reported_for_them() {
    let mut r = Rig::new(Lang::En, 1728.0, 1117.0);
    r.sh.s.sel.set(CLIPS[..3].iter().map(|i| Obj::Clip(*i)));
    r.step(4);
    let text = r.auto();
    assert!(text.contains("2 of 3"), "{text}");
    let label = r.take(TOAST).unwrap_or_else(|| panic!("{}", r.h.dump())).1;
    assert!(label.contains("2 clips") && label.contains(" to "), "each its own: {label}");
    assert_eq!(r.take(DESK).map(|x| x.1), Some(label.clone()));
    let (pos, was) = (r.pos(), [0, 1, 2, 3].map(|i| r.exposure(i)));
    // another target meanwhile: the message speaks of the clips it was about, the desk of the target
    r.sh.s.click(Obj::Clip(CLIPS[3]), None);
    r.step(3);
    assert!(r.take(DESK).is_none(), "none was reported for this one");
    assert!(r.h.ui.cmds.reason("grade.suggested").is_some());
    r.press_take(TOAST);
    let now = [0, 1, 2, 3].map(|i| r.exposure(i));
    assert!(now[0] > was[0] + 0.3 && now[2] > was[2] + 0.2 && now[0] > now[2], "{was:?} {now:?}");
    assert_eq!((now[1], now[3], r.pos()), (was[1], was[3], pos + 1));
    r.run("key cmd+z");
    assert_eq!([0, 1, 2, 3].map(|i| r.exposure(i)), was);
    // the desk takes it for the target: one clip of them
    r.sh.s.click(Obj::Clip(CLIPS[2]), None);
    r.step(3);
    r.press_take(DESK);
    assert_eq!((r.exposure(2), r.exposure(0), r.pos()), (now[2], was[0], pos + 1));
    r.run("key cmd+z");
    // a clip that somebody set meanwhile is left as it is
    r.call("param_set", json!({"target": "node:51/1", "values": {"exposure": -1.0}}));
    r.sh.s.sel.set(CLIPS[..3].iter().map(|i| Obj::Clip(*i)));
    r.step(4);
    assert!(!r.take(DESK).unwrap().1.contains("clips"), "one is left: {:?}", r.take(DESK));
    r.run("command grade.suggested");
    assert_eq!((r.exposure(0), r.exposure(2)), (-1.0, now[2]));
    r.run("key cmd+z");
    // nothing on a locked track
    r.call("track", json!({"op": "set", "track": "V1", "values": {"locked": true}}));
    assert!(r.h.ui.cmds.reason("grade.suggested").is_some_and(|x| x.contains("locked")), "{:?}", r.h.ui.cmds.reason("grade.suggested"));
    r.run("command grade.suggested");
    assert_eq!(r.exposure(2), was[2]);
}
/// A picture that looks too light: the amount has a minus, and what is set is that.
#[test]
fn a_cut_is_taken_as_well() {
    let mut r = Rig::new(Lang::En, 1728.0, 1117.0);
    r.call("param_set", json!({"target": "generator:51", "values": {"color": [0.95, 0.95, 0.95, 1.0]}}));
    let text = r.auto();
    let label = r.press_take(TOAST);
    assert!(label.contains("Apply \u{2212}") && text.contains(&label[6..]), "{label}: {text}");
    assert!(amount(&label) < -0.3);
    assert_eq!(r.exposure(0), amount(&label));
    // what is set is seen (P8): a node that is off comes on with it, in the same step
    r.run("key cmd+z");
    let on = |r: &Rig| r.sh.s.f.p.active().unwrap().clip(CLIPS[0]).unwrap().grade.as_ref().unwrap().nodes[0].enabled;
    r.call("param_set", json!({"target": "node:51/1", "values": {"enabled": false}}));
    let pos = r.pos();
    r.press_take(DESK);
    assert_eq!((on(&r), r.exposure(0), r.pos()), (true, amount(&label), pos + 1));
}
/// Two results after each other: each message is about its own clips, and only the last one is still there.
#[test]
fn the_message_is_about_its_own_clips() {
    let mut r = Rig::new(Lang::En, 1728.0, 1117.0);
    r.auto();
    let first = r.take(TOAST).unwrap().1;
    r.sh.s.click(Obj::Clip(CLIPS[2]), None);
    r.step(3);
    r.auto();
    let toasts: Vec<String> = r.h.tree().nodes.iter().filter(|n| n.label.starts_with("Apply ") && n.path.contains(TOAST)).map(|n| n.label.clone()).collect();
    assert!(toasts.len() == 1 && toasts[0] != first, "{first}: {toasts:?}");
    let was = r.exposure(0);
    r.press_take(TOAST);
    assert_eq!((r.exposure(0), r.exposure(2)), (was, amount(&toasts[0])));
    // the desk still has the other one
    r.sh.s.click(Obj::Clip(CLIPS[0]), None);
    r.step(3);
    assert_eq!(r.take(DESK).map(|x| x.1), Some(first));
    // what the clip is made of is another: what was judged is gone
    r.call("color_manage", json!({"op": "set", "values": {"working": "acescct"}}));
    assert!(r.take(DESK).is_none());
}
