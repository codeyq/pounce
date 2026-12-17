//! State of the window that belongs neither to the project nor to a panel: what is maximised, open, asked. None of it is undoable (7.6).
use crate::layout::PanelId;
use crate::session::Session;
use pn_base::Time;
use pn_commands::bound::Here;
use pn_model::JobState;
use pn_ui::core::Display;
use pn_ui::prelude::*;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;

/// Popovers of the bars.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Pop {
    Open,
    Health,
    App,
    Timelines,
    Unsaved,
    Pipeline,
    Hdr,
    Resolution,
    Agent,
    Panels,
    Jobs,
    Cache,
    Gpu,
    Dropped,
    Disk,
    Notices,
    Timecode,
}
/// A blocking question (G-58).
pub struct Ask {
    pub key: &'static str,
    /// The part of the body that is for the eyes of the person alone (`Question::secret`), or nothing.
    pub secret: String,
    /// The question as a sentence with the object's name.
    pub title: String,
    /// What will be lost.
    pub body: String,
    pub safe: String,
    pub proceed: String,
    pub then: Box<dyn FnOnce(&mut Session, &mut Ui)>,
    /// Runs when the safe choice is taken.
    pub otherwise: Option<Box<dyn FnOnce(&mut Session, &mut Ui)>>,
    /// A third choice, 取消: neither of both.
    pub cancel: Option<Box<dyn FnOnce(&mut Session, &mut Ui)>>,
}
/// A system panel that is open, and what its answer is for.
pub enum Panel {
    OpenProject(Ticket<Vec<PathBuf>>),
    /// Beside the open one; or to be looked at.
    OpenBeside(Ticket<Vec<PathBuf>>),
    OpenReadOnly(Ticket<Vec<PathBuf>>),
    /// What is merged with this project; then the state that both come from.
    MergeOther(Ticket<Vec<PathBuf>>, Here),
    MergeBase(Ticket<Vec<PathBuf>>, Here, PathBuf),
    SaveProject(Ticket<Option<PathBuf>>, Here),
    SaveCopy(Ticket<Option<PathBuf>>, Here),
    Archive(Ticket<Option<PathBuf>>, Here),
    CacheDir(Ticket<Vec<PathBuf>>),
    /// What lies in the cache, before it is asked whether it goes. `agreed`: it was already.
    Cache { agreed: bool, found: Ticket<(PathBuf, std::result::Result<pn_base::cache::Size, pn_base::cache::NotOwn>)> },
    /// The cache is being cleared; `memory`: what the frames in memory were.
    Cleared { memory: u64, done: Ticket<(PathBuf, std::result::Result<pn_base::cache::Cleared, pn_base::cache::NotOwn>)> },
    KeysLoad(Ticket<Vec<PathBuf>>),
    KeysSave(Ticket<Option<PathBuf>>),
    /// The folder of a panel of others that is installed (`extensions.install`).
    Extension(Ticket<Vec<PathBuf>>),
}
/// Something worth remembering that was said in a toast (通知 / Notices).
#[derive(Clone, Debug)]
pub struct Notice {
    pub kind: ToastKind,
    pub text: String,
    /// Seconds since 1970.
    pub at: u64,
    /// Whose doing it speaks of (`Ui::done_for`).
    pub by: u32,
}
/// Layouts of the second window (4.11).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Second {
    #[default]
    Reference,
    Scopes,
    Grade,
    Media,
    Mixer,
}
#[derive(Default)]
pub struct Win {
    /// The sides of a soft edge have a slider each on the desk, and not one for all.
    pub soft_apart: bool,
    /// The curves of red, green and blue are moved as one on the desk.
    pub curves_together: bool,
    /// Bins in windows of their own.
    pub bins: Vec<pn_base::Id>,
    /// Panel that fills the page.
    pub max: Option<PanelId>,
    /// Picture on the whole display (4.10).
    pub cinema: bool,
    /// Full screen was entered for the cinema viewer.
    pub cinema_full: bool,
    /// What had the keyboard before the picture took the display: it has it again when the window is back.
    pub keys_back: Option<(pn_ui::core::Id, bool, u8)>,
    pub palette: Option<crate::palette::Scope>,
    pub keys: crate::keyboard::Overlay,
    /// Open this popover in the next pass.
    pub pop: Option<Pop>,
    /// The timeline that is shown above the one that is edited.
    pub stack: Option<pn_base::Id>,
    pub ask: VecDeque<Ask>,
    /// The assistant's column.
    pub chat: crate::chat::Seat,
    /// What the person points at.
    pub point: crate::point::Point,
    /// Questions of agents were shown in this pass.
    pub asked: bool,
    /// Questions for something of macOS that were shown as cards in this pass (`permit`).
    pub permits: Vec<u64>,
    /// The project whose media were looked at for what macOS keeps from Pounce (`Document::opened`).
    pub media_seen: u64,
    pub panels: Vec<Panel>,
    /// What was last said about the place of the cache.
    pub cache_note: Option<pn_base::cache::Note>,
    /// Where every panel was drawn in this pass, back to front.
    pub rects: Vec<(PanelId, Rect)>,
    /// The Inspector's search while the application is selected, and whether About should be in view.
    pub prefs_find: String,
    pub show_about: bool,
    /// Recording a shortcut for this command.
    pub record: Option<String>,
    /// Overlays of a portrait window: browser, inspector.
    pub drawer: [bool; 2],
    /// Where the last undone or redone change is, for "Go to it" (G-10).
    pub change: Option<Time>,
    /// Second window wanted.
    pub second: Option<Second>,
    /// The displays that are connected.
    pub displays: Vec<Display>,
    /// Those that go at a multiple of the timeline's rate now, and which that is.
    pub rates: Vec<(u32, pn_base::FrameRate)>,
    /// Finished renders since the Deliver page was last seen: Some(true) = one failed.
    pub deliver_dot: Option<bool>,
    /// States of render jobs as last seen, and the progress shown in the Dock.
    pub jobs: HashMap<pn_engine::export::JobKey, JobState>,
    /// A copy being written, so that its message is the right one.
    pub copy: Option<PathBuf>,
    /// The project being opened may not be written.
    pub read_only_next: bool,
    /// The computer on which the project is open, too.
    pub elsewhere: Option<String>,
    /// On the way out of the project.
    pub leave: crate::leave::Leaving,
    pub health: crate::health::Health,
    /// Presets of the settings.
    pub presets: crate::settings_presets::Presets,
    /// The review list of scenes.
    pub scenes: crate::scenes::Scenes,
    /// The takes that were compared.
    pub takes: crate::best_takes::Takes,
    /// The lists of a timeline that are looked through.
    pub settle: crate::settle::Settle,
    /// Layouts of the panels by name.
    pub workspaces: crate::workspaces::Workspaces,
    pub manual: crate::manual::Manual,
    pub updates: crate::updates::Updates,
    pub tour: crate::guide::Tour,
    /// Macros that were recorded.
    pub macros: crate::macros::Macros,
    pub surfaces: crate::surfaces::Surfaces,
    pub timecode: crate::timecode::Timecode,
    pub outside: crate::outside::Outside,
    /// Outputs of video cards, as the section of the settings knows them.
    pub cards: crate::video_out::Cards,
    /// Presets of an ingest.
    pub ingest: crate::ingest_presets::Ingest,
    /// The list of recipes in the application's Inspector.
    pub recipes: crate::recipes::Recipes,
    /// The list of plug-ins in the application's Inspector.
    pub plugs: crate::plugs::Plugs,
    pub nets: crate::nets::Nets,
    pub voices: crate::voices::Voices,
    pub providers: crate::providers::Providers,
    pub cloud: crate::cloud::Cloud,
    pub stay: crate::along::Along,
    /// The shared film that goes along with the others by itself (`App::along`).
    pub along: Option<std::path::PathBuf>,
    /// Panels for the render presets.
    pub job_presets: crate::render_presets::Panels,
    pub hand_over: crate::hand_over::Panels,
    /// Fonts, spelling, titles from tables.
    pub writing: crate::writing::Writing,
    /// The expression that is written.
    pub formula: crate::inspector::formulas::Asked,
    /// Panels for presets of one's own.
    pub own_presets: crate::browser::preset_files::Panels,
    /// Pictures for the list of recent projects.
    pub posters: crate::posters::Posters,
    /// Open the last project again, unless something else is asked for first (7.8).
    pub reopen: bool,
    /// The changes of the document up to which replaced files were told of.
    pub replaced: u64,
    /// What was repaired, or refused.
    pub notes: crate::notes::Notes,
    pub diagnostics: crate::diagnostics::Diagnostics,
    pub play_check: crate::play_check::PlayCheck,
    pub unsaved: crate::unsaved::Unsaved,
    /// Position and serial of the history as last seen.
    pub step: (usize, u64),
    /// Where the last result is that the page does not show.
    pub result: Option<crate::verbs::answer::Place>,
    /// Tab that the History panel should show.
    pub history_tab: Option<usize>,
    /// What the Assemble panel should do when it is shown next.
    pub assemble: Option<&'static str>,
    /// Clips whose covers are to be looked at again.
    pub covers: crate::covers::Covers,
    /// The panel of others that the Extensions panel shows when it is drawn next: one that was just installed.
    pub extension: Option<String>,
    /// The last session was recovered: seconds since 1970 of its last change (a message is due).
    pub restored: Option<u64>,
}
impl Win {
    /// Panel under a point of the window.
    pub fn panel_at(&self, p: Vec2) -> Option<PanelId> {
        self.rects.iter().rev().find(|r| r.1.contains(p)).map(|r| r.0)
    }
    pub fn rect_of(&self, p: PanelId) -> Option<Rect> {
        self.rects.iter().find(|r| r.0 == p).map(|r| r.1)
    }
}
