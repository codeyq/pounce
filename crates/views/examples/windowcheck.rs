//! Real windows on the displays that are there: the second window, its picture and extended range, closing, the cinema viewer.
//! `cargo run -p pn-views --example windowcheck [-- --display]`; `--display` covers the display of the main window for half a second.
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::core::WindowId;
use pn_ui::prelude::*;
use pn_ui::shell::{App as Host, AppEvent, RunOpts, probe, run};
use pn_views::{Page, Shell};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

struct Check {
    sh: Shell,
    todo: Rc<RefCell<Vec<&'static str>>>,
    seen: Rc<RefCell<State>>,
}
#[derive(Default, Debug, Clone)]
struct State {
    second: bool,
    cinema: bool,
    windows: usize,
    last: Option<WindowId>,
    playing: bool,
    frame: i64,
}
impl Host for Check {
    fn ui(&mut self, ui: &mut Ui) {
        for id in self.todo.borrow_mut().drain(..) {
            match id {
                "hdr" => self.edit(|p| (p.color.output, p.color.peak_nits) = ("pq".into(), 1000.0)),
                "sdr" => self.edit(|p| (p.color.output, p.color.peak_nits) = ("rec709-g24".into(), 100.0)),
                id => ui.run(id),
            }
        }
        Shell::ui(&mut self.sh, ui);
        let pb = &self.sh.s.app.engine.playback;
        *self.seen.borrow_mut() = State {
            second: self.sh.s.win.second.is_some(),
            cinema: self.sh.s.win.cinema,
            windows: ui.windows().len(),
            last: ui.windows().last().copied(),
            playing: pb.is_playing(),
            frame: pb.current().map_or(-1, |f| f.frame),
        };
    }
    fn menus(&mut self) -> Vec<Menu> {
        vec![Menu::new().role(pn_ui::widgets::MenuRole::Quit, "Quit")]
    }
    fn event(&mut self, _: AppEvent, ui: &mut Ui) {
        ui.repaint()
    }
}
impl Check {
    fn edit(&self, f: impl FnOnce(&mut Project)) {
        let _ = self.sh.s.app.engine.doc.edit("check", "", |p| {
            f(p);
            Ok(())
        });
    }
}
fn project() -> Project {
    let r = FrameRate::new(25, 1);
    let mut p = Project::default();
    let c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "smpte_bars".into(), dur: r.from_frame(5000), ..Default::default() };
    let t = pn_model::Track { id: p.new_id(), target: true, clips: vec![Arc::new(c)], ..Default::default() };
    p.add_sequence(Sequence { name: "EP01".into(), rate: r, width: 1920, height: 1080, video: vec![Arc::new(t)], ..Default::default() });
    p
}
fn main() -> Result<()> {
    let cover = std::env::args().any(|a| a == "--display");
    let (todo, seen) = (Rc::new(RefCell::new(vec![])), Rc::new(RefCell::new(State::default())));
    let (todo2, seen2) = (todo.clone(), seen.clone());
    let o = RunOpts {
        title: "Window check".into(),
        app_id: "app.pounce.windowcheck".into(),
        single_instance: false,
        size: Some((1280.0, 800.0)),
        ..Default::default()
    };
    run(o, move |c: &mut pn_ui::shell::Ctx| {
        let app = App::new(Engine::with(Document::new(project())));
        app.engine.sound.set_silent();
        let mut sh = Shell::new(app);
        sh.s.page = Page::Edit;
        let w = c.waker.clone();
        let say = {
            let seen = seen2.clone();
            move |what: &str| println!("{what}: {:?}", seen.borrow())
        };
        let ok = |name: &str, yes: bool| {
            println!("{} {name}", if yes { "ok  " } else { "FAIL" });
            if !yes {
                std::process::exit(1)
            }
        };
        type Step = Box<dyn FnOnce()>;
        let mut v: Vec<(f32, Step)> = vec![];
        let run_cmd = |id: &'static str| {
            let t = todo2.clone();
            Box::new(move || t.borrow_mut().push(id)) as Step
        };
        let check = |f: Box<dyn Fn(&State) -> Vec<(&'static str, bool)>>| {
            let (seen, say) = (seen2.clone(), say.clone());
            Box::new(move || {
                say("state");
                for (n, yes) in f(&seen.borrow()) {
                    ok(n, yes)
                }
            }) as Step
        };
        v.push((0.8, Box::new(|| println!("displays {:?}", probe::displays()))));
        v.push((0.0, run_cmd("play.toggle")));
        v.push((0.2, run_cmd("window.second")));
        v.push((0.8, check(Box::new(|s| vec![("the second window is open", s.second && s.windows == 1), ("it plays on", s.playing && s.frame > 5)]))));
        v.push((0.0, Box::new(|| println!("second {}", probe::window_info(WindowId(1))))));
        v.push((0.0, run_cmd("hdr")));
        v.push((0.8, Box::new(|| println!("second, PQ {}", probe::window_info(WindowId(1))))));
        v.push((0.0, run_cmd("sdr")));
        v.push((0.4, Box::new(|| println!("second, Rec.709 {}", probe::window_info(WindowId(1))))));
        v.push((0.0, Box::new(|| probe::close(WindowId(1)))));
        v.push((0.5, check(Box::new(|s| vec![("closed by its button", !s.second && s.windows == 0), ("it still plays", s.playing)]))));
        if cover {
            v.push((0.0, run_cmd("viewer.cinema")));
            v.push((0.6, check(Box::new(|s| vec![("cinema covers the display", s.cinema && s.windows == 1), ("it plays on", s.playing)]))));
            let seen = seen2.clone();
            v.push((0.0, Box::new(move || println!("cinema {}", seen.borrow().last.map_or("none".into(), probe::window_info)))));
            v.push((0.0, Box::new(|| probe::key("escape", ""))));
            v.push((0.5, check(Box::new(|s| vec![("Escape goes to the main window and leaves", !s.cinema && s.windows == 0), ("it still plays", s.playing)]))));
        }
        v.push((0.0, run_cmd("play.toggle")));
        v.push((0.5, check(Box::new(|s| vec![("stopped", !s.playing)]))));
        next(v.into_iter(), w);
        Box::new(Check { sh, todo, seen })
    })
}
fn next(mut it: std::vec::IntoIter<(f32, Box<dyn FnOnce()>)>, w: Waker) {
    let Some((d, f)) = it.next() else {
        println!("done");
        std::process::exit(0)
    };
    probe::after(Duration::from_secs_f32(d.max(0.02)), move || {
        f();
        w.wake();
        next(it, w);
    });
}
