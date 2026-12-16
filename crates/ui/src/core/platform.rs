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

/// What somebody picked of the photo library of the system: copies of it in a folder of their own, gone with the last of these.
#[derive(Clone, Debug, Default)]
pub struct Picked {
    pub files: Vec<PathBuf>,
    /// What could not be read, and why.
    pub failed: Vec<String>,
    folder: Option<std::sync::Arc<Folder>>,
}
#[derive(Debug)]
struct Folder {
    path: PathBuf,
    inside: PathBuf,
    files: parking_lot::Mutex<Vec<PathBuf>>,
}
impl Drop for Folder {
    /// What was copied into it, and the folders when there is nothing else in them.
    fn drop(&mut self) {
        self.files.get_mut().iter().for_each(|f| drop(std::fs::remove_file(f)));
        for d in [&self.inside, &self.path] {
            let _ = std::fs::remove_dir(d);
        }
    }
}
impl Picked {
    /// With a new folder for what comes.
    pub fn new() -> pn_base::Result<Picked> {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let path = std::env::temp_dir().join(format!("pounce-photos-{}-{t:x}-{n}", std::process::id()));
        std::fs::create_dir(&path)?;
        // (copies lie in a folder that is called as this one is, and whoever looks for them reads its name)
        let inside = path.join(crate::i18n::pick("Photo library", "照片图库"));
        pn_base::ground::folder(&inside)?;
        Ok(Picked { folder: Some(std::sync::Arc::new(Folder { path, inside, files: Default::default() })), ..Default::default() })
    }
    /// Takes a file along under a name of its own: the one that it is called by, with a number where there is one already.
    pub fn take(&mut self, from: &Path, name: &str) -> pn_base::Result<()> {
        let f = self.folder.clone().ok_or_else(|| pn_base::anyhow!("no folder"))?;
        let name: String = name.chars().map(|c| if matches!(c, '/' | ':' | '\0') { '-' } else { c }).collect();
        let (stem, ext) = name.rsplit_once('.').unwrap_or((&name, ""));
        let dot = if ext.is_empty() { "" } else { "." };
        let to = (1..).map(|i| f.inside.join(if i == 1 { format!("{stem}{dot}{ext}") } else { format!("{stem} {i}{dot}{ext}") })).find(|p| !p.exists()).unwrap_or_default();
        // (what the system gives is gone when it is not taken now; on the same disk that is a rename)
        if std::fs::rename(from, &to).is_err() {
            std::fs::copy(from, &to)?;
        }
        f.files.lock().push(to.clone());
        self.files.push(to);
        Ok(())
    }
}
/// A part of the map of the world that is asked for: `of` its square (Web Mercator), [west, north, east, south] from 0 to 1, as `w` by `h` pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct MapAsk {
    pub of: [f64; 4],
    pub w: u32,
    pub h: u32,
    pub dark: bool,
}
/// That part of the map: RGBA of 8 bits, sRGB, row after row.
#[derive(Clone, Debug)]
pub struct MapPicture {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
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
    /// The picker of the photo library of the system: the person sees it, and Pounce only what they choose.
    fn pick_photos(&mut self) -> Ticket<Picked> {
        Ticket::ready(Picked::default())
    }
    /// A part of the map as the system draws it, fetched over the network. Err: why there is none (empty: there is no map where there is no window).
    fn map(&mut self, _a: MapAsk) -> Ticket<Result<MapPicture, String>> {
        Ticket::ready(Err(String::new()))
    }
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
    /// Files of text, in the editor of text of this Mac, whatever their names end with.
    fn open_text(&mut self, _files: &[PathBuf]) {}
    fn reveal(&mut self, _p: &Path) {}
    /// The system's print panel for a PDF. (Only a person's press opens it.)
    fn print(&mut self, _pdf: &Path) {}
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
    /// The system is dark on light.
    fn light(&self) -> bool {
        false
    }
    /// What the system draws itself (menus, questions, the buttons of the window) is dark on light.
    fn set_light(&mut self, _on: bool) {}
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
    /// A display goes at a multiple of this rate for as long as this program runs; None: as it was before.
    fn match_rate(&mut self, _id: u32, _rate: Option<f64>) {}
    /// What a display makes of its codes, by its profile. None: it is not known.
    fn display_codes(&self, _id: u32) -> Option<std::sync::Arc<pn_gpu::DisplayCodes>> {
        None
    }
    fn quit(&mut self) {}
    /// Work goes on although nothing is being shown: the system keeps the process (and with `awake` the Mac) going.
    fn busy(&mut self, _on: bool, _awake: bool) {}
    /// Displays stay on although nobody touches the Mac: for a `film` that is watched (while a window can be seen), and for a screen that is recorded.
    fn stay_lit(&mut self, _film: bool, _recorded: bool) {}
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
    /// Stand-ins for what is picked of the photo library.
    pub photo_answers: VecDeque<Picked>,
    pub alert_answers: VecDeque<usize>,
    pub color_answers: VecDeque<Option<Color>>,
    /// Log of everything requested.
    pub log: Vec<String>,
    pub full_keyboard: bool,
    pub reduced_motion: bool,
    pub contrast: bool,
    /// The system is dark on light; what it draws itself is.
    pub light: bool,
    pub drawn_light: bool,
    pub inset: f32,
    pub displays: Vec<super::Display>,
    /// Displays whose profile is known, by their number.
    pub codes: BTreeMap<u32, std::sync::Arc<pn_gpu::DisplayCodes>>,
    /// Further windows, in the order they were opened.
    pub windows: Vec<HeadlessWindow>,
    /// Windows that asked for extended range.
    pub edr: BTreeSet<super::WindowId>,
    /// What displays stay on for: a film that is watched, a screen that is recorded.
    pub lit: (bool, bool),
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
    /// No network in a test: none comes, and that it was asked is logged.
    fn map(&mut self, a: MapAsk) -> Ticket<Result<MapPicture, String>> {
        self.log.push(format!("map {:?}", a.of));
        Ticket::ready(Err(String::new()))
    }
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
    fn print(&mut self, pdf: &Path) {
        self.log.push(format!("print {}", pn_base::file_name(&pdf.to_string_lossy())))
    }
    fn save_panel(&mut self, o: SavePanel) -> Ticket<Option<PathBuf>> {
        self.log.push(format!("save_panel {}", o.name));
        Ticket::ready(self.save_answers.pop_front().flatten())
    }
    fn pick_photos(&mut self) -> Ticket<Picked> {
        self.log.push("pick_photos".into());
        Ticket::ready(self.photo_answers.pop_front().unwrap_or_default())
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
    fn open_text(&mut self, files: &[PathBuf]) {
        self.log.push(format!("open_text {}", files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join(" ")))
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
    fn light(&self) -> bool {
        self.light
    }
    fn set_light(&mut self, on: bool) {
        self.drawn_light = on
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
    fn match_rate(&mut self, id: u32, rate: Option<f64>) {
        self.log.push(match rate {
            Some(r) => format!("rate {id} {}", (r * 1000.0).round() as i64),
            None => format!("rate {id} as it was"),
        })
    }
    fn display_codes(&self, id: u32) -> Option<std::sync::Arc<pn_gpu::DisplayCodes>> {
        self.codes.get(&id).cloned()
    }
    fn stay_lit(&mut self, film: bool, recorded: bool) {
        self.lit = (film, recorded)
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
