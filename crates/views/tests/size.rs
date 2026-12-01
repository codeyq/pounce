//! T1 of V-6, round 9, in the window: the size of a timeline changes and what is in it follows; that is said once, with what could not.
use pn_base::Id;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::schemas;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{EditPhase, Headless, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Duration;

struct Rig {
    sh: Shell,
    h: Headless,
    dir: PathBuf,
    _home: pn_base::Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn call(app: &App, tool: &str, a: Value) -> Value {
    app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
impl Rig {
    /// A timeline of 3840 x 2160 with a picture that fills it and one in a corner.
    fn new(name: &str, lang: Lang) -> (Rig, Id, [Id; 2]) {
        set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let dir = std::env::temp_dir().join(format!("pounce-size-{name}-{lang:?}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let app = App::new(Engine::new());
        call(&app, "project", json!({"op": "new", "name": "x", "discard": true}));
        let i = pn_media::Image { w: 64, h: 36, px: vec![[0.2, 0.4, 0.6, 1.0]; 64 * 36], color_space: "srgb".into() };
        std::fs::write(dir.join("pic.png"), pn_media::encode_image(&i, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
        call(&app, "media_import", json!({"paths": [dir.join("pic.png")]}));
        let m = *app.project().media.keys().next().unwrap();
        call(&app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [3840, 2160]}));
        let place = |track: &str| -> Id {
            let o = call(&app, "place", json!({"source": {"media": format!("media:{m}"), "duration": "2s"}, "track": track, "at": "0s", "mode": "overwrite"}));
            o["video"][0].as_str().unwrap().trim_start_matches("clip:").parse().unwrap()
        };
        let clips = [place("V1"), place("V2")];
        call(&app, "param_set", json!({"target": format!("clip:{}", clips[0]), "values": {"fit": "fill"}}));
        call(&app, "param_set", json!({"target": format!("clip:{}", clips[1]), "values": {"zoom": [0.3, 0.3], "position": [1200, -600]}}));
        let seq = app.project().active_sequence;
        let mut sh = Shell::new(app);
        sh.s.page = Page::Edit;
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut r = Rig { sh, h, dir, _home };
        r.settle();
        (r, seq, clips)
    }
    fn settle(&mut self) {
        let Rig { sh, h, .. } = self;
        for _ in 0..4 {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
            std::thread::sleep(Duration::from_millis(2));
        }
        h.settle(1.0, &mut |ui: &mut Ui| sh.ui(ui));
    }
    fn run(&mut self, tool: &str, a: Value) {
        let Rig { sh, h, .. } = self;
        if let Err(e) = sh.s.try_run(&mut h.ui, tool, a.clone()) { panic!("{tool} {a}: {e:#}") }
        self.settle();
    }
    fn said(&self) -> Vec<String> {
        self.sh.s.notices.iter().map(|n| n.text.clone()).collect()
    }
    fn position(&self, c: Id) -> [f32; 2] {
        let p = self.sh.s.app.project();
        let v = p.sequences.values().find_map(|s| s.clip(c)).unwrap().video.value(schemas::clip_video(), "position", pn_base::Time::ZERO);
        [v[0], v[1]]
    }
}
#[test]
fn the_size_of_a_timeline_is_said_once() {
    for (lang, one, two, out) in [
        (Lang::En, "One clip follows the new frame size and looks the same", "Not the same in the new frame size: pic.png (partly out of the frame)", "and 1 more"),
        (Lang::Zh, "1 个片段已随新画幅调整，画面保持不变", "新画幅下与原来不同：pic.png（部分画面超出画幅）", "另有 1 个"),
    ] {
        let (mut r, seq, clips) = Rig::new("said", lang);
        let target = format!("timeline:{seq}");
        // the panel of the timeline
        let n = r.said().len();
        r.run("param_set", json!({"target": target, "values": {"size": [1920, 1080]}, "label": "x"}));
        assert_eq!(r.said()[n..], [one.to_string()]);
        assert_eq!(r.position(clips[1]), [600.0, -300.0]);
        // another shape: the one that fills it is cut
        let n = r.said().len();
        r.run("project_settings", json!({"op": "set", "values": {"timeline_size": [1080, 1920]}}));
        let t = r.said()[n..].to_vec();
        assert!(t.len() == 1 && t[0].ends_with(two) && t[0].contains(one), "{t:?}");
        // two of them
        assert!(r.sh.s.app.engine.doc.undo());
        r.settle();
        call(&r.sh.s.app.clone(), "param_set", json!({"target": format!("clip:{}", clips[1]), "values": {"fit": "fill", "zoom": [1, 1], "position": [0, 0]}}));
        r.settle();
        let n = r.said().len();
        r.run("param_set", json!({"target": target, "values": {"size": [1080, 1920]}}));
        let t = r.said()[n..].to_vec();
        assert!(t.len() == 1 && t[0].contains(two) && t[0].contains(out), "{t:?}");
        assert!(r.sh.s.app.engine.doc.undo() && r.sh.s.app.engine.doc.undo());
        r.settle();
        r.run("project_settings", json!({"op": "set", "values": {"timeline_size": [1080, 1920]}}));
        // what changes nothing says nothing
        let n = r.said().len();
        r.run("param_set", json!({"target": target, "values": {"size": [1080, 1920]}}));
        r.run("param_set", json!({"target": target, "values": {"rate": "30"}}));
        assert!(r.said()[n..].iter().all(|t| !t.contains(one)), "{:?}", &r.said()[n..]);
        // one step each
        assert!(r.sh.s.app.engine.doc.undo() && r.sh.s.app.engine.doc.undo());
        assert_eq!(r.position(clips[1]), [600.0, -300.0]);
        assert!(r.sh.s.app.engine.doc.undo());
        assert_eq!(r.position(clips[1]), [1200.0, -600.0]);
        r.settle();
        // dragged: at the end, once
        let n = r.said().len();
        for (phase, w) in [(EditPhase::Begin, 3000), (EditPhase::Change, 2400), (EditPhase::End, 1920)] {
            r.sh.s.drag(phase, "Size", "param_set", json!({"target": target, "values": {"size": [w, w * 9 / 16]}})).unwrap();
        }
        r.settle();
        assert_eq!(r.position(clips[1]), [600.0, -300.0]);
        let t = r.said()[n..].to_vec();
        assert_eq!(t.iter().filter(|t| t.contains(one)).count(), 1, "{t:?}");
        // pasted into another timeline
        r.run("edit", json!({"op": "copy", "clips": clips.map(|c| format!("clip:{c}"))}));
        r.run("timeline", json!({"op": "create", "name": "small", "rate": "25", "size": [960, 540]}));
        let n = r.said().len();
        r.run("edit", json!({"op": "paste", "at": "0s"}));
        assert_eq!(r.said()[n..], [one.to_string()]);
        // a timeline that shows it is not told to be black
        let inner = r.sh.s.app.project().active_sequence;
        r.run("timeline", json!({"op": "create", "name": "outer", "rate": "25", "size": [960, 540]}));
        r.run("place", json!({"source": {"kind": "timeline", "timeline": format!("timeline:{inner}")}}));
        let n = r.said().len();
        r.run("param_set", json!({"target": format!("timeline:{inner}"), "values": {"size": [480, 270]}}));
        assert!(r.said()[n..].iter().all(|t| !t.contains("black") && !t.contains("黑场")), "{:?}", &r.said()[n..]);
        let _ = Obj::Timeline(seq);
    }
}
