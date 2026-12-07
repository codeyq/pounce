//! The application behind the window: menu bar, files from the Finder, quitting, recovery.
use crate::shell::Shell;
use crate::verbs::document;
use crate::{files, menus};
use pn_ui::prelude::*;
use pn_ui::render::Renderer;
use pn_ui::shell::{App, AppEvent};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

impl App for Shell {
    fn ui(&mut self, ui: &mut Ui) {
        Shell::ui(self, ui)
    }
    fn menus(&mut self) -> Vec<Menu> {
        menus::bar(&menus::recent(&self.s))
    }
    fn event(&mut self, e: AppEvent, ui: &mut Ui) {
        // (what is opened from outside is the person's own window's)
        if matches!(e, AppEvent::OpenFiles(_) | AppEvent::OpenLinks(_)) {
            crate::replay::leave_now(self, ui)
        }
        match e {
            AppEvent::OpenFiles(v) => document::open_files(&mut self.s, ui, v),
            AppEvent::OpenLinks(v) => v.iter().take(4).for_each(|l| crate::outside::link(&mut self.s, ui, l)),
            AppEvent::WillQuit => self.quit(ui),
            AppEvent::WillUnmount(v) if !pn_commands::tools::release::in_use(&self.s.app, std::slice::from_ref(&v)).is_empty() => {
                // its files stay open: the system refuses, instead of the volume going away in the middle of it
                let name = v.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.s.toast(ui, Toast::new(ToastKind::Info, trf("app.volume_in_use", &[("name", &name)])));
                ui.repaint();
            }
            AppEvent::Unmounted(v) => {
                let e = self.s.app.engine.clone();
                std::thread::spawn(move || {
                    e.health.film(&e.doc);
                    e.frames.release(&v)
                });
                look(&self.s, ui);
                ui.repaint();
            }
            AppEvent::WillUnmount(v) => {
                // not by this thread: closing the files of a server that does not answer takes as long as it takes
                let (tx, rx) = std::sync::mpsc::channel();
                let (frames, at) = (self.s.app.engine.frames.clone(), v.clone());
                std::thread::spawn(move || tx.send(frames.release_within(&at, std::time::Duration::from_millis(400))));
                match rx.recv_timeout(std::time::Duration::from_millis(500)) {
                    Ok(left) if left.is_empty() => {}
                    _ => pn_base::logw!("files", "{} is being unmounted while files of it are read", v.display()),
                }
                ui.repaint();
            }
            AppEvent::WillSleep => self.s.app.engine.before_sleep(),
            AppEvent::Woke => {
                self.s.app.engine.after_sleep();
                // (volumes that did not come back)
                look(&self.s, ui);
                ui.repaint();
            }
            AppEvent::Active(on) => {
                let e = &self.s.app.engine;
                e.frames.set_away(!on);
                if on {
                    look(&self.s, ui);
                    // the playhead still rests where it did
                    e.playback.invalidate();
                    e.source.invalidate();
                }
                ui.repaint();
            }
            e => {
                if e == AppEvent::FullScreen(false) && self.s.win.cinema_full {
                    // left with the system's own gesture
                    self.s.win.cinema = false;
                    self.s.win.cinema_full = false;
                }
                ui.repaint();
            }
        }
    }
    fn may_quit(&mut self, ui: &mut Ui) -> bool {
        crate::replay::leave_now(self, ui);
        crate::leave::may_quit(&mut self.s, ui)
    }
    fn menu_key(&self) -> u64 {
        let r = &self.s.app.recent;
        r.list().iter().take(8).fold(1, |h, x| pn_base::hash64(x.name.as_bytes(), h) ^ r.gone(&x.path) as u64)
            ^ pn_base::hash64(format!("{:?}", self.s.prefs.keys).as_bytes(), 7)
    }
    fn replay(&mut self, ui: &mut Ui) -> Vec<Event> {
        self.host.replay(ui)
    }
    fn after_frame(&mut self, ui: &mut Ui, r: &mut Renderer) {
        if !std::mem::replace(&mut self.seen, true) {
            first_frame();
        }
        if self.host.busy() {
            self.host.after(ui, r)
        }
    }
}
/// Which of the recent projects are there, read beside the interface (their volumes may sleep).
fn look(s: &crate::Session, ui: &Ui) {
    let (app, wake) = (s.app.clone(), ui.waker());
    pn_base::sys::spawn("pounce.recent", pn_base::sys::Qos::Utility, move || {
        if app.recent.refresh() {
            wake.wake()
        }
    });
}
static START: OnceLock<Instant> = OnceLock::new();
/// The process starts now (first thing in `main`).
pub fn mark_start() {
    START.get_or_init(Instant::now);
}
/// How long ago it started.
pub fn since_start() -> std::time::Duration {
    START.get().map_or_else(Default::default, Instant::elapsed)
}
/// The first frame is on screen: what the next clicks need is prepared meanwhile.
fn first_frame() {
    if let Some(t) = START.get() {
        pn_base::logi!("start", "first frame after {:.0} ms", t.elapsed().as_secs_f64() * 1e3);
    }
    prepare();
}
/// What the first clicks need, made beside them.
pub fn prepare() {
    pn_base::sys::spawn("pounce.shapes", pn_base::sys::Qos::UserInitiated, shapes);
    pn_render::warm();
    pn_media::warm_up();
}
/// The shaders of it, on this thread (tests).
#[doc(hidden)]
pub fn prepare_here() {
    shapes();
    pn_render::warm_here();
}
/// What the interface itself draws with, for both formats of windows.
fn shapes() {
    for f in [pn_gpu::fmt::BGR10A2, pn_gpu::fmt::RGBA16F] {
        if let Err(e) = crate::timeline::warm(f).and_then(|()| pn_ui::widgets::warm(f)) {
            pn_base::loge!("ui", "shaders of panels ahead: {e:#}")
        }
    }
}
/// The interface of a new session: what a crash left is back, else the start panel (or what is already open) is shown.
pub fn launch(app: Arc<pn_commands::App>) -> Shell {
    // (the first frame has a timeline, and the thread that draws it has other things to do until then)
    pn_base::sys::spawn("pounce.timeline", pn_base::sys::Qos::UserInteractive, || {
        drop(crate::timeline::warm(pn_gpu::fmt::BGR10A2));
        pn_render::warm_shown()
    });
    let orderly = files::ended_well();
    let restored = files::crashed().and_then(|c| match files::recover(&app, &c) {
        Ok(at) => Some(at),
        Err(e) => {
            pn_base::loge!("start", "cannot recover: {e:#}");
            None
        }
    });
    app.engine.doc.watch_media();
    app.engine.know_volumes();
    let mut sh = Shell::real(app);
    sh.s.files.mark_running();
    // not after a crash: the project may be what it died of
    sh.s.win.reopen = orderly && restored.is_none() && sh.s.prefs.reopen_last;
    sh.s.win.restored = restored;
    sh
}
