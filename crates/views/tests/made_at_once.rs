//! From the window: several timelines are queued at once, a bar with the chapters, a text that becomes a film.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Lang, Ui};
use pn_views::{Obj, Page, Shell};
use std::sync::Arc;

struct Rig {
    app: Arc<App>,
    sh: Shell,
    h: Headless,
    _home: Home,
}
impl Rig {
    /// Three timelines of ten seconds; a photo is there.
    fn new() -> Rig {
        pn_views::strings::register();
        pn_ui::i18n::set_thread_lang(Some(Lang::Zh));
        let _home = Home::new();
        let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
        let rate = FrameRate::new(25, 1);
        for i in 0..3 {
            let clips = vec![Arc::new(Clip { id: 50 + i, kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND * 10, ..Default::default() })];
            let (w, h) = if i == 0 { (640, 360) } else { (360, 640) };
            p.add_sequence(Sequence { id: 40 + i, name: format!("T{i}"), width: w, height: h, rate, video: vec![Arc::new(Track { id: 5 + i, clips, ..Default::default() })], ..Default::default() });
        }
        p.active_sequence = 40;
        let app = App::new(Engine::with(Document::new(p)));
        app.engine.sound.set_silent();
        let mut h = Headless::new(1728.0, 1117.0, 1.0);
        h.platform().inset = 84.0;
        let mut sh = Shell::new(app.clone());
        sh.s.page = Page::Edit;
        let mut r = Rig { app, sh, h, _home };
        r.steps();
        r
    }
    fn steps(&mut self) {
        (0..8).for_each(|_| self.h.step(1.0 / 60.0, &mut |ui: &mut Ui| self.sh.ui(ui)))
    }
    fn run(&mut self, id: &str) {
        self.h.ui.run(id);
        self.steps();
        self.steps()
    }
}
#[test]
fn several_timelines_are_queued_at_once() {
    let mut r = Rig::new();
    r.run("job.add");
    assert_eq!(r.app.project().queue.iter().map(|j| j.sequence).collect::<Vec<_>>(), [40]);
    r.run("edit.undo");
    r.sh.s.click(Obj::Timeline(41), None);
    r.sh.s.sel.add(Obj::Timeline(42));
    r.steps();
    r.run("job.add");
    let p = r.app.project();
    let mut of: Vec<(Id, [u32; 2])> = p.queue.iter().map(|j| (j.sequence, { let q = p.seq(j.sequence).unwrap(); [q.width, q.height] })).collect();
    of.sort();
    assert_eq!(of, [(41, [360, 640]), (42, [360, 640])]);
    // one step of undo takes all away
    r.run("edit.undo");
    assert!(r.app.project().queue.is_empty());
}
#[test]
fn a_bar_and_a_film_from_the_menu() {
    let mut r = Rig::new();
    r.run("chapter.bar");
    let bars = |r: &Rig| r.app.project().active().unwrap().video.iter().flat_map(|t| &t.clips).filter(|c| c.name == "Chapter bar").count();
    assert_eq!(bars(&r), 1);
    r.run("chapter.bar");
    assert_eq!(bars(&r), 1);
    // the section of voices opens, with a button that says what is missing
    r.run("script.film");
    let film = r.h.tree().nodes.iter().find(|n| n.label == "做成影片").cloned();
    assert!(film.is_some(), "{}", r.h.dump());
    // what is asked for is seen, wherever it stands among the settings
    for (id, title) in [("script.film", "声音"), ("plugin.show", "插件"), ("display.calibrate", "显示器校准"), ("capture.record", "录屏与摄像头录制"), ("connections.show", "控制设备"), ("app.manual", "手册"), ("app.about", "关于 Pounce"), ("audio.speak", "声音"), ("workspace.save", "工作区")] {
        r.run(id);
        let n = r.h.tree().nodes.iter().find(|n| n.path.contains("inspector") && n.label == title).cloned();
        let n = n.unwrap_or_else(|| panic!("{id}: there is no section {title}"));
        assert!(n.visible.w == n.rect.w && n.visible.h > 10.0, "{id}: {title} is at {:?}, seen {:?}", n.rect, n.visible);
    }
    // photos and people are what some commands need
    assert!(r.h.ui.cmds.reason("clip.depth").is_some() && r.h.ui.cmds.reason("clip.cutOut").is_some());
}
