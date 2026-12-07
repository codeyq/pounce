//! The log of a job in the Inspector: what happened, newest first, in the language of the interface; copied as text.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use pn_ui::i18n::{Lang, set_thread_lang};
use pn_ui::prelude::{Headless, Platform, Ui};
use pn_views::{Obj, Page, Shell};
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};

struct T {
    sh: Shell,
    h: Headless,
    _home: pn_base::Home,
}
impl T {
    fn new(lang: Lang) -> T {
        set_thread_lang(Some(lang));
        let _home = pn_base::Home::new();
        let mut p = Project { next_id: 1000, ..Default::default() };
        let c = Clip { id: 51, kind: ClipKind::Generator, generator: "smpte_bars".into(), dur: Time::SECOND, ..Default::default() };
        let v = Track { id: 5, clips: vec![Arc::new(c)], ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { name: "Trip".into(), width: 320, height: 180, rate: FrameRate::new(25, 1), video: vec![Arc::new(v)], ..Default::default() });
        let mut sh = Shell::new(App::new(Engine::with(Document::new(p))));
        sh.s.page = Page::Deliver;
        let mut t = T { sh, h: Headless::new(1728.0, 1117.0, 1.0), _home };
        t.step(6);
        t
    }
    fn step(&mut self, n: usize) {
        let T { sh, h, .. } = self;
        for _ in 0..n {
            h.step(1.0 / 60.0, &mut |ui: &mut Ui| sh.ui(ui));
        }
    }
    #[track_caller]
    fn run(&mut self, script: &str) {
        let T { sh, h, .. } = self;
        h.run(script, &mut |ui: &mut Ui| sh.ui(ui)).unwrap_or_else(|e| panic!("{script}: {e:#}\n{}", h.dump()));
        self.step(4);
    }
    fn why(&mut self, id: &str) -> Option<String> {
        let mut w = None;
        let T { sh, h, .. } = self;
        h.step(1.0 / 60.0, &mut |ui: &mut Ui| {
            sh.ui(ui);
            w = ui.cmds.reason(id).map(str::to_string);
        });
        w
    }
    /// The lines of the log, as they stand below each other: (word, text).
    fn lines(&self) -> Vec<(String, String)> {
        let mut v: Vec<_> = self.h.tree().nodes.iter().filter(|n| n.path.contains("/log.")).map(|n| (n.rect.y, n.label.clone(), n.value.clone())).collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v.into_iter().map(|x| (x.1, x.2)).collect()
    }
}
#[test]
fn a_job_says_what_happened_to_it() {
    for (lang, words, none, frames) in [
        (Lang::En, ["Done", "Rendering", "Started", "Queued"], "Nothing has happened to this job yet", "25 frames"),
        (Lang::Zh, ["完成", "渲染中", "开始", "已加入"], "此任务还没有日志", "25 帧"),
    ] {
        let mut t = T::new(lang);
        let dir = std::env::temp_dir().join(format!("pounce-joblog-view-{}-{lang:?}", std::process::id()));
        let path = dir.join("a.png");
        let a = json!({"op": "add", "path": path, "start": false, "settings": {"kind": "image_sequence", "image_format": "png8", "width": 320, "height": 180}});
        let o = t.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, "render", a).unwrap_or_else(|e| panic!("{e:#}")).json;
        let job: Id = o["job"].as_str().unwrap()[4..].parse().unwrap();
        t.sh.s.sel.set(vec![Obj::Job(job)]);
        t.step(4);
        // nothing has happened: no section, and the command says why it is off
        assert!(t.h.tree().find("job/log").is_none(), "{}", t.h.dump());
        assert_eq!(t.why("job.copyLog").as_deref(), Some(none));
        t.sh.s.app.call(&Ctx { actor: "person", ..Ctx::none() }, "render", json!({"op": "start", "job": o["job"]})).unwrap_or_else(|e| panic!("{e:#}"));
        let end = Instant::now() + Duration::from_secs(60);
        while t.sh.s.app.engine.exporter.status(job).is_none_or(|s| s.live()) {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(2));
        }
        t.step(8);
        // closed until it is opened; then newest first
        assert!(t.lines().is_empty());
        let open = t.h.tree().nodes.iter().find(|n| n.path.ends_with("log/open")).map(|n| n.path.clone()).unwrap_or_else(|| panic!("{}", t.h.dump()));
        let body = "deliver/inspector/body/scroll";
        t.run(&format!("scroll {body} 0 -4000\nwait 0.5\nclick {open}\nwait 0.3\nscroll {body} 0 -4000\nwait 0.5"));
        let v = t.lines();
        assert_eq!(v.iter().map(|l| l.0.as_str()).collect::<Vec<_>>(), words, "{v:?}\n{}", t.h.dump());
        assert!(v[0].1.contains(frames) && v[3].1.contains("frames 0 to 25 of 'Trip'") && !v[3].1.contains("person"), "{v:?}");
        // as text: its name, then oldest first
        assert_eq!(t.why("job.copyLog"), None);
        t.h.ui.run("job.copyLog");
        t.step(4);
        let text = t.h.ui.plat.clipboard_text().unwrap_or_default();
        let l: Vec<&str> = text.lines().collect();
        assert_eq!(l.len(), 5, "{text}");
        assert!(words.iter().rev().zip(&l[1..]).all(|(w, l)| l.contains(w) && l.starts_with("20")), "{text}");
        assert!(text.contains(&*path.to_string_lossy()), "{text}");
        t.sh.s.app.engine.exporter.shutdown(Duration::from_secs(30));
        let _ = std::fs::remove_dir_all(dir);
    }
}
