//! Services the host (window shell or headless harness) provides to the UI.
use crate::color::Color;
use parking_lot::Mutex;
use pn_base::{Rect, Vec2};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Wakes the UI from any thread: schedules a frame.
#[derive(Clone)]
pub struct Waker(Arc<dyn Fn() + Send + Sync>);
impl Waker {
    pub fn new(f: impl Fn() + Send + Sync + 'static) -> Waker {
        Waker(Arc::new(f))
    }
    pub fn wake(&self) {
        (self.0)()
    }
}
impl Default for Waker {
    fn default() -> Self {
        Waker::new(|| {})
    }
}
/// Result of an asynchronous platform request; poll it every frame.
#[derive(Clone)]
pub struct Ticket<T>(Arc<Mutex<Option<T>>>);
impl<T> Ticket<T> {
    pub fn new() -> Ticket<T> {
        Ticket(Arc::new(Mutex::new(None)))
    }
    pub fn ready(v: T) -> Ticket<T> {
        Ticket(Arc::new(Mutex::new(Some(v))))
    }
    pub fn set(&self, v: T) {
        *self.0.lock() = Some(v)
    }
    /// The result, once.
    pub fn poll(&self) -> Option<T> {
        self.0.lock().take()
    }
}
impl<T> Default for Ticket<T> {
    fn default() -> Self {
        Self::new()
    }
}

/// Mouse cursor shape.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub enum Cursor {
    #[default]
    Arrow,
    Text,
    Pointer,
    Grab,
    Grabbing,
    ResizeH,
    ResizeV,
    ResizeNwse,
    ResizeNesw,
    Crosshair,
    NotAllowed,
    Copy,
    Hidden,
    /// Icon of the icon set (24×24 grid) with its hot spot in grid units.
    Icon(&'static str, f32, f32),
}

#[derive(Clone, Debug, Default)]
pub struct OpenPanel {
    pub title: String,
    pub prompt: String,
    /// File name extensions, empty = any.
    pub extensions: Vec<String>,
    pub directories: bool,
    pub files: bool,
    pub multiple: bool,
    pub dir: Option<PathBuf>,
    pub choice: Option<PanelChoice>,
}
/// A check box below the files of a panel: its label, and whether it is on, which is known when the panel was answered.
#[derive(Clone, Debug, Default)]
pub struct PanelChoice {
    pub label: String,
    pub on: std::sync::Arc<std::sync::atomic::AtomicBool>,
}
impl OpenPanel {
    pub fn files() -> OpenPanel {
        OpenPanel { files: true, multiple: true, ..Default::default() }
    }
    pub fn file() -> OpenPanel {
        OpenPanel { files: true, ..Default::default() }
    }
    pub fn folder() -> OpenPanel {
        OpenPanel { directories: true, ..Default::default() }
    }
    pub fn types(mut self, ext: &[&str]) -> OpenPanel {
        self.extensions = ext.iter().map(|s| s.to_string()).collect();
        self
    }
    pub fn title(mut self, t: impl Into<String>) -> OpenPanel {
        self.title = t.into();
        self
    }
}
#[derive(Clone, Debug, Default)]
pub struct SavePanel {
    pub title: String,
    pub prompt: String,
    pub name: String,
    pub extensions: Vec<String>,
    pub dir: Option<PathBuf>,
}
#[derive(Clone, Debug, Default)]
pub struct Alert {
    pub title: String,
    pub message: String,
    /// First button is the default one.
    pub buttons: Vec<String>,
    pub critical: bool,
    /// Index of a destructive button.
    pub destructive: Option<usize>,
}
/// State of the focused text editor, for the input method.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImeState {
    /// Caret rect in window points.
    pub caret: Rect,
    pub text: String,
    /// Byte ranges.
    pub sel: Range<usize>,
    pub marked: Option<Range<usize>>,
}

/// Everything a frame asks of its host.
#[derive(Clone, Debug, Default)]
pub struct FrameOut {
    pub cursor: Cursor,
    pub ime: Option<ImeState>,
    /// Draw another frame as soon as possible (animation, playback).
    pub repaint: bool,
    /// Draw another frame after this many seconds.
    pub repaint_after: Option<f32>,
    /// Hide the cursor and keep it in place while deltas keep flowing.
    pub capture: bool,
    /// The press of this frame landed on an empty window-drag area (title bar).
    pub drag_window: bool,
    /// Double click on the title bar.
    pub title_action: bool,
    /// Something under the pointer takes files dragged from other applications.
    pub accept_files: bool,
    /// Something is being dragged from widget to widget: the pointer is followed into other windows.
    pub dragging: bool,
    /// Window of the text being edited.
    pub ime_window: super::WindowId,
}
/// How long frames take, measured by the host.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct FrameStats {
    /// Building and encoding the interface, GPU time of the pass, waiting for a drawable (ms).
    pub cpu_ms: f32,
    pub gpu_ms: f32,
    pub wait_ms: f32,
    /// Refresh rate of the display.
    pub hz: f32,
    pub frames: u64,
}

pub trait Platform {
    fn clipboard_text(&mut self) -> Option<String>;
    fn set_clipboard_text(&mut self, s: &str);
    /// Custom pasteboard type, e.g. "app.pounce.clips".
    fn clipboard_data(&mut self, ty: &str) -> Option<Vec<u8>>;
    /// Replace the clipboard with several representations.
    fn set_clipboard(&mut self, items: &[(&str, Vec<u8>)], text: Option<&str>);
    fn clipboard_files(&mut self) -> Vec<PathBuf> {
        vec![]
    }
    fn open_panel(&mut self, o: OpenPanel) -> Ticket<Vec<PathBuf>>;
    fn save_panel(&mut self, o: SavePanel) -> Ticket<Option<PathBuf>>;
    /// Index of the chosen button.
    fn alert(&mut self, a: Alert) -> Ticket<usize>;
    /// Eyedropper anywhere on screen (sRGB).
    fn pick_color(&mut self) -> Ticket<Option<Color>> {
        Ticket::ready(None)
    }
    fn notify(&mut self, _title: &str, _body: &str) {}
    /// None removes the bar.
    fn dock_progress(&mut self, _p: Option<f32>) {}
    fn dock_badge(&mut self, _s: &str) {}
    fn open_url(&mut self, _url: &str) {}
    fn reveal(&mut self, _p: &Path) {}
    fn beep(&mut self) {}
    /// Start dragging files out of the app (during a mouse drag).
    fn drag_files(&mut self, _paths: &[PathBuf]) {}
    fn waker(&self) -> Waker {
        Waker::default()
    }
    fn reduced_motion(&self) -> bool {
        false
    }
    /// Tab reaches every control, not only text fields.
    fn full_keyboard(&self) -> bool {
        false
    }
    /// Refresh cached system options; called once per frame.
    fn poll(&mut self) {}
    /// The system asks for increased contrast.
    fn increased_contrast(&self) -> bool {
        false
    }
    fn set_title(&mut self, _t: &str, _edited: bool) {}
    fn set_edr(&mut self, _on: bool) {}
    /// Current EDR headroom of the display (1 = SDR).
    fn headroom(&self) -> f32 {
        1.0
    }
    fn toggle_fullscreen(&mut self) {}
    fn fullscreen(&self) -> bool {
        false
    }
    /// Points at the left of the title bar covered by the traffic lights.
    fn titlebar_inset(&self) -> f32 {
        0.0
    }
    /// Height of the top bar.
    fn titlebar_height(&self) -> f32 {
        40.0
    }
    fn close_window(&mut self) {}
    /// Open a further window, or change the one with this key. MAIN when the host has no others. `Ui::window` builds its contents.
    fn open_window(&mut self, _key: &str, _o: &super::WindowOpts) -> super::WindowId {
        super::WindowId::MAIN
    }
    fn close_window_of(&mut self, _id: super::WindowId) {}
    /// A window as it is now; None until it exists.
    fn window_view(&self, _id: super::WindowId) -> Option<super::WindowView> {
        None
    }
    /// Window that `set_title`, `set_edr`, `headroom`, `fullscreen`, `titlebar_inset` and the like mean from now on.
    fn select_window(&mut self, _id: super::WindowId) {}
    fn displays(&self) -> Vec<super::Display> {
        vec![]
    }
    /// What a display makes of its codes, by its profile. None: it is not known.
    fn display_codes(&self, _id: u32) -> Option<std::sync::Arc<pn_gpu::DisplayCodes>> {
        None
    }
    fn quit(&mut self) {}
    /// Work goes on although nothing is being shown: the system keeps the process (and with `awake` the Mac) going.
    fn busy(&mut self, _on: bool, _awake: bool) {}
    fn as_any(&mut self) -> &mut dyn std::any::Any;
}

/// In-memory host for tests and offscreen rendering. Panels answer from queues.
#[derive(Default)]
pub struct HeadlessPlatform {
    pub text: Option<String>,
    pub data: BTreeMap<String, Vec<u8>>,
    pub open_answers: VecDeque<Vec<PathBuf>>,
    /// The check boxes of open panels; where there is no answer they stay as they were.
    pub choice_answers: VecDeque<bool>,
    pub save_answers: VecDeque<Option<PathBuf>>,
    pub alert_answers: VecDeque<usize>,
    pub color_answers: VecDeque<Option<Color>>,
    /// Log of everything requested.
    pub log: Vec<String>,
    pub full_keyboard: bool,
    pub reduced_motion: bool,
    pub contrast: bool,
    pub inset: f32,
    pub displays: Vec<super::Display>,
    /// Displays whose profile is known, by their number.
    pub codes: BTreeMap<u32, std::sync::Arc<pn_gpu::DisplayCodes>>,
    /// Further windows, in the order they were opened.
    pub windows: Vec<HeadlessWindow>,
    /// Windows that asked for extended range.
    pub edr: BTreeSet<super::WindowId>,
    current: super::WindowId,
    opened: u8,
}
/// Window of the headless host.
#[derive(Clone, Debug)]
pub struct HeadlessWindow {
    pub id: super::WindowId,
    pub key: String,
    pub opts: super::WindowOpts,
    pub size: Vec2,
    pub scale: f32,
    /// What its close button does.
    pub close: bool,
}
impl Platform for HeadlessPlatform {
    fn clipboard_text(&mut self) -> Option<String> {
        self.text.clone()
    }
    fn set_clipboard_text(&mut self, s: &str) {
        self.data.clear();
        self.text = Some(s.into());
    }
    fn clipboard_data(&mut self, ty: &str) -> Option<Vec<u8>> {
        self.data.get(ty).cloned()
    }
    fn set_clipboard(&mut self, items: &[(&str, Vec<u8>)], text: Option<&str>) {
        self.data = items.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
        self.text = text.map(str::to_string);
    }
    fn open_panel(&mut self, o: OpenPanel) -> Ticket<Vec<PathBuf>> {
        self.log.push(format!("open_panel {:?}", o.extensions));
        if let Some(c) = &o.choice {
            self.log.push(format!("choice {} {}", c.label, c.on.load(std::sync::atomic::Ordering::Relaxed)));
            if let Some(on) = self.choice_answers.pop_front() {
                c.on.store(on, std::sync::atomic::Ordering::Relaxed)
            }
        }
        Ticket::ready(self.open_answers.pop_front().unwrap_or_default())
    }
    fn save_panel(&mut self, o: SavePanel) -> Ticket<Option<PathBuf>> {
        self.log.push(format!("save_panel {}", o.name));
        Ticket::ready(self.save_answers.pop_front().flatten())
    }
    fn alert(&mut self, a: Alert) -> Ticket<usize> {
        self.log.push(format!("alert {}", a.title));
        Ticket::ready(self.alert_answers.pop_front().unwrap_or(0))
    }
    fn pick_color(&mut self) -> Ticket<Option<Color>> {
        Ticket::ready(self.color_answers.pop_front().flatten())
    }
    fn notify(&mut self, t: &str, b: &str) {
        self.log.push(format!("notify {t}: {b}"))
    }
    fn dock_progress(&mut self, p: Option<f32>) {
        self.log.push(format!("dock_progress {p:?}"))
    }
    fn open_url(&mut self, u: &str) {
        self.log.push(format!("open_url {u}"))
    }
    fn reveal(&mut self, p: &Path) {
        self.log.push(format!("reveal {}", p.display()))
    }
    fn drag_files(&mut self, p: &[PathBuf]) {
        self.log.push(format!("drag_files {}", p.len()))
    }
    fn set_title(&mut self, t: &str, _e: bool) {
        self.log.push(format!("title {t}"))
    }
    fn full_keyboard(&self) -> bool {
        self.full_keyboard
    }
    fn reduced_motion(&self) -> bool {
        self.reduced_motion
    }
    fn increased_contrast(&self) -> bool {
        self.contrast
    }
    fn titlebar_inset(&self) -> f32 {
        self.inset
    }
    fn close_window(&mut self) {
        self.log.push("close".into())
    }
    fn open_window(&mut self, key: &str, o: &super::WindowOpts) -> super::WindowId {
        if let Some(w) = self.windows.iter_mut().find(|w| w.key == key) {
            w.opts = o.clone();
            return w.id;
        }
        self.opened += 1;
        let id = super::WindowId(self.opened);
        let display = match o.kind {
            super::WindowKind::Display(d) => self.displays.iter().find(|x| x.id == d),
            super::WindowKind::Window => self.displays.iter().find(|x| !x.main),
        };
        let size = match (&o.kind, display) {
            (super::WindowKind::Display(_), Some(d)) => d.size,
            _ if o.size.x > 0.0 => o.size,
            _ => pn_base::vec2(960.0, 600.0),
        };
        let scale = display.map_or(1.0, |d| d.scale);
        self.log.push(format!("open {key}"));
        self.windows.push(HeadlessWindow { id, key: key.into(), opts: o.clone(), size, scale, close: false });
        id
    }
    fn close_window_of(&mut self, id: super::WindowId) {
        if let Some(k) = self.windows.iter().position(|w| w.id == id) {
            let w = self.windows.remove(k);
            self.log.push(format!("close {}", w.key));
        }
    }
    fn window_view(&self, id: super::WindowId) -> Option<super::WindowView> {
        let w = self.windows.iter().find(|w| w.id == id)?;
        Some(super::WindowView { size: w.size, scale: w.scale, p3: false, close: w.close })
    }
    fn select_window(&mut self, id: super::WindowId) {
        self.current = id;
    }
    fn displays(&self) -> Vec<super::Display> {
        self.displays.clone()
    }
    fn display_codes(&self, id: u32) -> Option<std::sync::Arc<pn_gpu::DisplayCodes>> {
        self.codes.get(&id).cloned()
    }
    fn set_edr(&mut self, on: bool) {
        if on {
            self.edr.insert(self.current);
        } else {
            self.edr.remove(&self.current);
        }
    }
    fn headroom(&self) -> f32 {
        let on = self.edr.contains(&self.current);
        let main = self.current.is_main();
        let d = match self.windows.iter().find(|w| w.id == self.current).map(|w| &w.opts.kind) {
            Some(super::WindowKind::Display(id)) => self.displays.iter().find(|d| d.id == *id),
            _ => self.displays.iter().find(|d| d.main == main),
        };
        if on { d.map_or(1.0, |d| super::Display::most(d.now, d.reference)) } else { 1.0 }
    }
    fn quit(&mut self) {
        self.log.push("quit".into())
    }
    fn as_any(&mut self) -> &mut dyn std::any::Any {
        self
    }
}
/// Where a point is relative to the window (used for drags leaving the window).
pub fn outside(size: Vec2, p: Vec2) -> bool {
    p.x < 0.0 || p.y < 0.0 || p.x >= size.x || p.y >= size.y
}
