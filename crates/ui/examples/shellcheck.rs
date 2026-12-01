//! Checks the window shell with real AppKit events and prints what it measured. Closes by itself after a few seconds.
use pn_ui::prelude::*;
use pn_ui::shell::{App, AppEvent, Ctx, RunOpts, probe, run};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Default)]
struct S {
    clicks: usize,
    title_clicks: usize,
    text: String,
    log: Vec<String>,
    frames: u64,
    animate: bool,
    edr: Option<bool>,
    second: Option<WindowOpts>,
    second_edr: bool,
    second_clicks: usize,
    second_frames: u64,
    closed: bool,
    scroll: f32,
    stats: pn_ui::core::FrameStats,
    button: Rect,
    title_button: Rect,
    field: Rect,
}
struct Check(Rc<RefCell<S>>);
impl App for Check {
    fn ui(&mut self, ui: &mut Ui) {
        let s = &mut *self.0.borrow_mut();
        let t = ui.theme;
        let scr = ui.screen();
        ui.draw.rect(scr, t.bg_panel);
        let mut r = scr;
        let top = r.cut_t(ui.plat.titlebar_height());
        ui.draw.rect(top, t.bg_header);
        ui.title_bar(top);
        s.title_button = rect(ui.plat.titlebar_inset(), top.cy() - 11.0, 90.0, 22.0);
        s.title_clicks += Button::new("Title").at(s.title_button).show(ui).clicked as usize;
        ui.column(r.inset(20.0), |ui| {
            let b = Button::new("Press me").show(ui);
            s.button = b.rect;
            s.clicks += b.clicked as usize;
            s.field = TextField::new("Field").w(300.0).show(ui, &mut s.text).rect;
            let a = ui.alloc_fill(100.0);
            let mut n = 0.0;
            ScrollArea::vertical("list").show(ui, a, |ui| {
                for i in 0..40 {
                    ui.label(&format!("Row {i}"));
                }
                n = ui.area().y;
            });
            s.scroll = n;
        });
        if let Some((c, p)) = ui.any_command() {
            s.log.push(format!("{c} {p:?}"));
        }
        if s.animate {
            ui.repaint();
        }
        if let Some(on) = s.edr {
            ui.plat.set_edr(on);
        }
        if let Some(o) = s.second.clone() {
            let (edr, animate) = (s.second_edr, s.animate);
            let w = ui.window("second", &o, |ui| {
                let scr = ui.screen();
                ui.draw.rect(scr, ui.theme.bg_panel);
                let mut r = scr;
                let top = r.cut_t(32.0);
                ui.title_bar(top);
                ui.plat.set_edr(edr);
                let n = Button::new("Second").at(rect(100.0, 100.0, 120.0, 22.0)).show(ui).clicked as usize;
                if animate {
                    ui.draw.text_in(r, &ui.frame_no().to_string(), T20, ui.theme.text_1, Align::Center);
                }
                n
            });
            s.second_clicks += w.inner.unwrap_or(0);
            s.second_frames += w.inner.is_some() as u64;
            if w.closed {
                s.second = None;
                s.closed = true;
            }
        }
        s.stats = ui.stats;
        s.frames = ui.frame_no();
    }
    fn menus(&mut self) -> Vec<Menu> {
        let mut m = Menu::new().cmd("edit.undo").cmd("toggle.snap");
        m.title = "Edit".into();
        vec![Menu::new().role(pn_ui::widgets::MenuRole::Quit, "Quit"), m]
    }
    fn event(&mut self, e: AppEvent, _ui: &mut Ui) {
        self.0.borrow_mut().log.push(format!("{e:?}"));
    }
}
fn cpu_seconds() -> f64 {
    let o = std::process::Command::new("ps").args(["-o", "cputime=", "-p", &std::process::id().to_string()]).output();
    let s = o.ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    s.split(':').fold(0.0, |a, p| a * 60.0 + p.parse::<f64>().unwrap_or(0.0))
}
fn main() -> pn_base::Result<()> {
    let state = Rc::new(RefCell::new(S::default()));
    let app_state = state.clone();
    let steps: Vec<(f32, Box<dyn Fn(&RefCell<S>)>)> = vec![
        (
            0.5,
            Box::new(|s| {
                println!("{}", probe::info());
                let (b, t) = (s.borrow().button.center(), s.borrow().title_button.center());
                println!("hit button {}  title button {}  empty title bar {}", probe::hit(b), probe::hit(t), probe::hit(vec2(700.0, 20.0)));
                probe::move_to(b);
                probe::press(b, 1);
                probe::release(b);
                probe::move_to(t);
                probe::press(t, 1);
                probe::release(t);
            }),
        ),
        (
            0.2,
            Box::new(|s| {
                println!("clicks {} title clicks {}", s.borrow().clicks, s.borrow().title_clicks);
                probe::key("n", "n");
                probe::key("cmd+z", "z");
            }),
        ),
        (
            0.2,
            Box::new(|s| {
                println!("commands {:?}", s.borrow().log);
                let f = s.borrow().field.center();
                probe::move_to(f);
                probe::press(f, 1);
                probe::release(f);
            }),
        ),
        (
            0.2,
            Box::new(|_| {
                probe::key("n", "n");
                probe::compose(&["n", "ni", "ni h", "ni hao"], "你好");
            }),
        ),
        (
            0.2,
            Box::new(|s| {
                println!("typed {:?}; input method sees {}", s.borrow().text, probe::ime_state());
                probe::key("cmd+a", "a");
                probe::key("backspace", "\u{7f}");
                probe::key("esc", "\u{1b}");
            }),
        ),
        (
            0.2,
            Box::new(|s| {
                println!("after escape {:?}", s.borrow().text);
                probe::accessibility();
                println!("files on a pasteboard: {}", probe::pasteboard_files(&["/tmp/a b.mov", "/tmp/中文.mov"]));
                probe::resize(1300.0, 800.0);
            }),
        ),
        (
            0.2,
            Box::new(|s| {
                println!("{}", probe::info());
                println!("{}", probe::accessibility());
                s.borrow_mut().animate = true;
            }),
        ),
        (
            1.0,
            Box::new(|s| {
                s.borrow_mut().edr = Some(true);
                let st = s.borrow().stats;
                println!("animating: cpu {:.2} ms gpu {:.2} ms wait {:.2} ms", st.cpu_ms, st.gpu_ms, st.wait_ms);
            }),
        ),
        (
            0.4,
            Box::new(|s| {
                println!("extended range: {}", probe::info());
                s.borrow_mut().edr = Some(false);
            }),
        ),
        (
            0.3,
            Box::new(|s| {
                println!("displays {:?}", probe::displays());
                s.borrow_mut().animate = false;
                s.borrow_mut().second = Some(WindowOpts { title: "Second".into(), size: vec2(500.0, 320.0), ..Default::default() });
            }),
        ),
        (
            0.5,
            Box::new(|_| {
                println!("second {}", probe::window_info(WindowId(1)));
                probe::click_in(WindowId(1), vec2(150.0, 110.0));
            }),
        ),
        (
            0.2,
            Box::new(|s| {
                println!("second clicked {} main clicked {}", s.borrow().second_clicks, s.borrow().clicks);
                s.borrow_mut().second_edr = true;
                s.borrow_mut().animate = true;
            }),
        ),
        (
            1.0,
            Box::new(|s| {
                println!("second with extended range {}", probe::window_info(WindowId(1)));
                let st = s.borrow().stats;
                println!("two windows animating: cpu {:.2} ms gpu {:.2} ms wait {:.2} ms", st.cpu_ms, st.gpu_ms, st.wait_ms);
                s.borrow_mut().animate = false;
                probe::close(WindowId(1));
            }),
        ),
        (
            0.3,
            Box::new(|s| {
                println!("closed by the person {}; {}", s.borrow().closed, probe::window_info(WindowId(1)));
                let id = probe::displays().first().map_or(0, |d| d.id);
                s.borrow_mut().second =
                    std::env::args().any(|a| a == "--display").then(|| WindowOpts { kind: WindowKind::Display(id), ..Default::default() });
            }),
        ),
        (
            0.4,
            Box::new(|s| {
                if s.borrow_mut().second.take().is_some() {
                    println!("clean picture {}", probe::window_info(WindowId(1)));
                }
            }),
        ),
        (0.3, Box::new(|_| println!("after it: {}", probe::window_info(WindowId(1))))),
    ];
    run(
        RunOpts {
            title: "Shell check".into(),
            app_id: "app.pounce.shellcheck".into(),
            single_instance: false,
            size: Some((1200.0, 760.0)),
            ..Default::default()
        },
        move |c: &mut Ctx| {
            c.ui.cmds.register(&[cmd("edit.undo", "Undo", "撤销").key("cmd+z"), cmd("toggle.snap", "Snapping", "吸附").key("n")]);
            let w = c.waker.clone();
            let st = state.clone();
            next(steps.into_iter(), st, w);
            Box::new(Check(app_state))
        },
    )
}
fn next(mut it: std::vec::IntoIter<(f32, Box<dyn Fn(&RefCell<S>)>)>, s: Rc<RefCell<S>>, w: Waker) {
    let Some((d, f)) = it.next() else {
        let (n, c, t) = (s.borrow().frames, cpu_seconds(), Instant::now());
        later(1.5, move || {
            println!(
                "idle: {} frames and {:.0} ms of CPU in {:.1} s",
                s.borrow().frames - n,
                (cpu_seconds() - c) * 1e3,
                t.elapsed().as_secs_f32()
            );
            std::process::exit(0);
        });
        return;
    };
    let n0 = Rc::new(RefCell::new((0u64, Instant::now())));
    let (s1, n1) = (s.clone(), n0.clone());
    later(0.0, move || *n1.borrow_mut() = (s1.borrow().frames, Instant::now()));
    later(d, move || {
        let (a, t) = *n0.borrow();
        let fps = (s.borrow().frames - a) as f32 / t.elapsed().as_secs_f32().max(1e-3);
        if s.borrow().animate {
            println!("{fps:.0} frames per second");
        }
        f(&s);
        w.wake();
        next(it, s, w);
    });
}
/// Run on the main thread later, through a repeating check of the frame loop's queue.
fn later(secs: f32, f: impl FnOnce() + 'static) {
    pn_ui::shell::probe::after(Duration::from_secs_f32(secs), f);
}
