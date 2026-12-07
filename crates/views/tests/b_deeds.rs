//! What was done, in a person's words (`pn_views::deeds`): made of two states of a project, whatever command lies between them. The steps of the assistant are told so.
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_views::deeds::{self, Deed, Why};
use serde_json::{Value, json};
use std::sync::Arc;

struct Rig {
    app: Arc<App>,
    _home: pn_base::Home,
}
impl Rig {
    /// Bars, a gradient and a colour of four seconds each, at 25 frames a second.
    fn new() -> Rig {
        set_thread_lang(Some(Lang::En));
        let _home = pn_base::Home::new();
        let app = App::new(Engine::new());
        // (the words of the window)
        let _ = pn_views::Shell::new(app.clone());
        let r = Rig { app, _home };
        r.call("project", json!({"op": "new", "name": "Film", "rate": "25", "size": [320, 180], "discard": true}));
        r.call("timeline", json!({"op": "create", "name": "Main", "rate": "25", "size": [320, 180]}));
        for g in ["smpte_bars", "gradient", "solid"] {
            r.call("place", json!({"source": {"kind": "generator", "generator": g, "duration": "4"}, "mode": "append"}));
        }
        r
    }
    #[track_caller]
    fn call(&self, tool: &str, a: Value) -> Value {
        self.app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    #[track_caller]
    fn deeds(&self, tool: &str, a: Value) -> Vec<Deed> {
        let before = self.app.project();
        self.call(tool, a);
        deeds::between(&before, &self.app.project(), Why::None)
    }
    /// What a command is told as, in English and in Chinese.
    #[track_caller]
    fn told(&self, tool: &str, a: Value) -> [String; 2] {
        let before = self.app.project();
        self.call(tool, a);
        let after = self.app.project();
        [Lang::En, Lang::Zh].map(|l| {
            set_thread_lang(Some(l));
            let w = deeds::line(&deeds::between(&before, &after, Why::None));
            set_thread_lang(Some(Lang::En));
            w
        })
    }
    fn clip(&self, i: usize) -> String {
        format!("clip:{}", self.app.project().active().unwrap().video[0].clips[i].id)
    }
}
#[track_caller]
fn is(got: [String; 2], en: &str, zh: &str) {
    assert_eq!((got[0].as_str(), got[1].as_str()), (en, zh))
}

#[test]
fn cuts_are_told_by_where_they_are() {
    let r = Rig::new();
    is(r.told("edit", json!({"op": "split", "at": "1.2"})), "Split at 00:00:01:05", "在 00:00:01:05 分割");
    // what is taken out, and how much that is: a clip, a part of one
    let second = r.clip(1);
    is(r.told("edit", json!({"op": "ripple_delete", "clips": [second]})), "Removed 2.8 s · SMPTE Bars", "删除 2.8 秒 · SMPTE 彩条");
    is(r.told("edit", json!({"op": "ripple_delete", "from": "2", "to": "2.8"})), "Removed 0.8 s · Gradient", "删除 0.8 秒 · 渐变");
    let n = r.app.project().active().unwrap().video[0].clips.len();
    let first = r.clip(0);
    is(r.told("trim", json!({"op": "ripple", "clip": first, "edge": "tail", "delta": "-0.2"})), "Removed 0.2 s · SMPTE Bars", "删除 0.2 秒 · SMPTE 彩条");
    // trimmed, moved, brought in: what moves because of that is not told
    let last = r.clip(n - 1);
    is(r.told("trim", json!({"op": "resize", "clip": last, "edge": "tail", "delta": "-1"})), "Trimmed Solid Colour 4.0 s → 3.0 s", "修剪纯色 4.0 秒 → 3.0 秒");
    let at = r.app.project().active().unwrap().video[0].clips[n - 1].start.secs();
    let to = pn_base::FrameRate::new(25, 1).timecode(((at + 5.0) * 25.0).round() as i64, false);
    is(r.told("edit", json!({"op": "move", "clips": [last], "dt": "5"})), &format!("Moved Solid Colour to {to}"), &format!("将纯色移到 {to}"));
    is(r.told("place", json!({"source": {"kind": "generator", "generator": "gradient", "duration": "2"}, "mode": "insert", "at": "0"})), "Added Gradient at 00:00:00:00", "在 00:00:00:00 加入渐变");
}
#[test]
fn values_are_told_from_to() {
    let r = Rig::new();
    let (a, b) = (r.clip(0), r.clip(1));
    is(r.told("param_set", json!({"target": a, "values": {"opacity": 70}})), "Opacity · SMPTE Bars 100 → 70 %", "不透明度 · SMPTE 彩条 100 → 70 %");
    is(r.told("param_set", json!({"target": a, "values": {"opacity": 62.5}})), "Opacity · SMPTE Bars 70.0 → 62.5 %", "不透明度 · SMPTE 彩条 70.0 → 62.5 %");
    is(r.told("param_set", json!({"target": a, "values": {"opacity": 60, "rotation": 5}})), "Opacity, Rotation · SMPTE Bars", "不透明度、旋转 · SMPTE 彩条");
    // of two clips
    let both = json!({"ops": [{"tool": "param_set", "args": {"target": a, "values": {"opacity": 50}}}, {"tool": "param_set", "args": {"target": b, "values": {"opacity": 50}}}]});
    is(r.told("batch", both), "Opacity · 2 clips", "不透明度 · 2 个片段");
    let w = r.told("grade", json!({"op": "cdl_set", "clips": [a], "slope": [1.1, 1.0, 0.9]}));
    println!("{w:?}");
    assert!(w[0].contains("· SMPTE Bars") && !w[0].contains(':'), "{w:?}");
}
#[test]
fn what_comes_and_goes_is_told_by_its_name() {
    let r = Rig::new();
    is(r.told("marker", json!({"op": "add", "at": "1.2", "name": "Pause"})), "Added marker “Pause” at 00:00:01:05", "在 00:00:01:05 加入标记“Pause”");
    let both = json!({"ops": [{"tool": "marker", "args": {"op": "add", "at": "2", "name": "a"}}, {"tool": "marker", "args": {"op": "add", "at": "3", "name": "b"}}]});
    is(r.told("batch", both), "Added 2 markers", "加入 2 个标记");
    println!("{:?}", r.told("title", json!({"op": "add", "text": "By the sea", "at": 1, "dur": 2})));
    println!("{:?}", r.told("timeline", json!({"op": "create", "name": "Two", "rate": "25", "size": [320, 180]})));
}
#[test]
fn equal_ones_are_one() {
    let r = Rig::new();
    let mut v = vec![];
    for at in ["1", "2", "3"] {
        v.extend(r.deeds("edit", json!({"op": "split", "at": at})))
    }
    let l = deeds::gathered(v);
    assert_eq!(deeds::line(&l), "Split in 3 places");
    // the same value again: from where it was first
    let a = r.clip(0);
    let mut v = r.deeds("param_set", json!({"target": a, "values": {"opacity": 70}}));
    v.extend(r.deeds("param_set", json!({"target": a, "values": {"opacity": 40}})));
    assert_eq!(deeds::line(&deeds::gathered(v)), "Opacity · SMPTE Bars 100 → 40 %");
    // unlike ones stay two
    let mut v = r.deeds("edit", json!({"op": "split", "at": "5"}));
    v.extend(r.deeds("marker", json!({"op": "add", "at": "5"})));
    assert_eq!(deeds::gathered(v).len(), 2);
}
