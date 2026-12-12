//! macOS window shell: one main window hosting a CAMetalLayer, event-driven frames paced by the display.
//!
//! Everything runs on the main thread. AppKit callbacks only queue events; a frame takes the queue, runs the passes and presents. Nothing
//! is drawn while nothing changes: the display link is paused and the process sleeps in the run loop.
mod app;
mod apple;
mod ax;
mod cursor;
mod frame;
mod input;
mod language;
mod map;
/// A part of the map as the system draws it (see `Platform::map`), on the main thread; the waker is woken when it has come.
pub fn map_picture(a: crate::core::MapAsk, waker: crate::core::Waker) -> crate::core::Ticket<Result<crate::core::MapPicture, String>> {
    map::picture(a, waker)
}
mod menu;
mod photos;
mod plat;
#[doc(hidden)]
pub mod probe;
mod rates;
mod view;
mod window;

pub use apple::answer_apple_events;
pub use language::{languages, speak};
use crate::core::{Event, Ui, Waker};
use crate::render::Renderer;
use crate::widgets::Menu;
use pn_base::Result;
use std::path::PathBuf;

/// How the application starts.
#[derive(Clone, Debug)]
pub struct RunOpts {
    pub title: String,
    /// Reverse-DNS id; names the single-instance lock and saved window frames.
    pub app_id: String,
    /// Only one process; later starts hand their files to it.
    pub single_instance: bool,
    /// Bring the window to the front.
    pub activate: bool,
    /// Icon of the icon set shown in the Dock when the process has no bundle.
    pub icon: &'static str,
    /// Quit by itself after this many seconds (windowed checks).
    pub auto_close: Option<f32>,
    /// First window size in points; None = 90 % of the screen.
    pub size: Option<(f32, f32)>,
    /// Files given on the command line.
    pub files: Vec<PathBuf>,
}
impl Default for RunOpts {
    fn default() -> Self {
        RunOpts {
            title: "Pounce".into(),
            app_id: "app.pounce".into(),
            single_instance: true,
            activate: true,
            icon: "pounce",
            auto_close: None,
            size: None,
            files: vec![],
        }
    }
}
/// Something the system told the application.
#[derive(Clone, Debug, PartialEq)]
pub enum AppEvent {
    /// Finder, Dock or a second start asks to open files.
    OpenFiles(Vec<PathBuf>),
    /// Another program opened links of the application (pounce://…).
    OpenLinks(Vec<String>),
    /// The application became active or inactive.
    Active(bool),
    /// The window became visible or is completely covered.
    Visible(bool),
    /// Displays, color profiles or the backing scale changed.
    ScreenChanged,
    FullScreen(bool),
    /// Somebody asks for a volume to go away: whoever only holds its files up closes them now. What is in use stays open, and the system says so.
    WillUnmount(PathBuf),
    /// A volume is gone.
    Unmounted(PathBuf),
    /// The Mac is about to sleep, which waits until this was handled.
    WillSleep,
    /// It is awake again.
    Woke,
    /// Dock icon clicked without a visible window.
    Reopen,
    /// Last call before the process ends: save.
    WillQuit,
}
/// The application behind a window.
pub trait App {
    /// Build the interface. Called once per frame plus extra passes.
    fn ui(&mut self, ui: &mut Ui);
    /// Menu bar, rebuilt when the language changes.
    fn menus(&mut self) -> Vec<Menu> {
        vec![]
    }
    fn event(&mut self, _e: AppEvent, _ui: &mut Ui) {}
    /// Quit or close was requested. Return false to stay open (and ask); `ui.plat.quit()` then quits without asking again.
    fn may_quit(&mut self, _ui: &mut Ui) -> bool {
        true
    }
    /// The menu bar is rebuilt when this number changes (recent projects, shortcuts).
    fn menu_key(&self) -> u64 {
        0
    }
    /// Scripted input that goes into the next frame after the real one (automation).
    fn replay(&mut self, _ui: &mut Ui) -> Vec<Event> {
        vec![]
    }
    /// After a frame was built and shown: pictures of the interface for agents.
    fn after_frame(&mut self, _ui: &mut Ui, _r: &mut Renderer) {}
}
/// What the application gets to create itself.
pub struct Ctx<'a> {
    pub ui: &'a mut Ui,
    /// Schedules a frame from any thread.
    pub waker: Waker,
}
/// Run the application. Returns when it quits.
pub fn run(opts: RunOpts, make: impl FnOnce(&mut Ctx) -> Box<dyn App> + 'static) -> Result<()> {
    app::run(opts, Box::new(make))
}
