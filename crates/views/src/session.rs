//! The one session shared by every panel and page (I-1): selection, target, subject, playhead, toggles, views, live edits.
use crate::objects::*;
use pn_base::*;
use pn_commands::{App, Ctx, Out};
use pn_engine::playback::{Playback, Program};
use pn_model::*;
use pn_ui::prelude::{EditPhase, Selection, Toast, ToastKind, Ui};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Page {
    #[default]
    Media,
    Edit,
    Color,
    Audio,
    Deliver,
    Photo,
    /// The whole film and what comes into it.
    Cut,
    /// Graphs of compositions.
    Compose,
}
/// In the order of the page bar.
pub const PAGES: [Page; 8] = [Page::Media, Page::Cut, Page::Edit, Page::Compose, Page::Color, Page::Audio, Page::Deliver, Page::Photo];
/// As `Page` counts them: their ids (those that profiles of controls hold on, too), their commands, their icons.
const IDS: [&str; 8] = pn_commands::control::map::PAGES;
pub(crate) const COMMANDS: [&str; 8] = ["page.media", "page.edit", "page.color", "page.audio", "page.deliver", "page.photo", "page.cut", "page.compose"];
const ICONS: [&str; 8] = ["page_media", "page_edit", "page_color", "page_audio", "page_deliver", "gallery", "cut", "node_layer"];
impl Page {
    pub fn id(self) -> &'static str {
        IDS[self as usize]
    }
    /// The command that opens it, which is the word for it too.
    pub fn command(self) -> &'static str {
        COMMANDS[self as usize]
    }
    pub fn icon(self) -> &'static str {
        ICONS[self as usize]
    }
    /// Those that are for some: in the page bar once they were opened.
    pub fn for_some(self) -> bool {
        matches!(self, Page::Cut | Page::Compose)
    }
    /// A page by its id, or by the name that the page bar gives it in any language, whatever the case ("quick" and "快剪" are `cut`).
    pub fn parse(s: &str) -> Option<Page> {
        let named = |p: &Page| pn_ui::i18n::every(p.command()).iter().any(|w| w.to_lowercase() == s.trim().to_lowercase());
        PAGES.into_iter().find(|p| p.id() == s).or_else(|| PAGES.into_iter().find(named))
    }
    /// Every page by its id, with the name in the page bar where that is another word: "media, cut (Quick), …".
    pub fn listed() -> String {
        let name = |p: &Page| pn_ui::i18n::every(p.command()).first().copied().filter(|w| !w.eq_ignore_ascii_case(p.id()));
        PAGES.iter().map(|p| name(p).map_or(p.id().to_string(), |w| format!("{} ({w})", p.id()))).collect::<Vec<_>>().join(", ")
    }
}
/// Persistent states that change what gestures or playback do; the closed list GT-6.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Toggles {
    pub snap: bool,
    pub linked: bool,
    /// A ripple pads or trims the other tracks, so that nothing behind it goes out of sync.
    pub keep_sync: bool,
    pub skim: bool,
    /// The playheads of the source and of the timeline go together.
    pub gang: bool,
    pub looping: bool,
    pub proxy: bool,
    pub beside: bool,
    pub compare: bool,
    pub bypass: bool,
    pub key: bool,
    pub automation: bool,
    /// The rectangles of a move over the picture, instead of the transform handles.
    #[serde(skip)]
    pub pan: bool,
}
impl Default for Toggles {
    fn default() -> Self {
        Toggles { snap: true, linked: true, keep_sync: false, skim: false, gang: false, looping: false, proxy: false, beside: false, compare: false, bypass: false, key: false, automation: false, pan: false }
    }
}
/// Viewer overlays, shown as badges in its header.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Overlays {
    pub safe: bool,
    pub guides: bool,
    /// The same two over the source: safe areas and guides are of one viewer.
    pub source_safe: bool,
    pub source_guides: bool,
    pub false_color: bool,
    pub peaking: bool,
    pub zebra: bool,
    pub gamut: bool,
    pub limits: bool,
    pub controls: bool,
    pub data: bool,
    /// What is drawn on markers.
    pub annotations: bool,
    /// Boxes around what is seen in the pictures of the source.
    pub seen: bool,
    /// A window of its own with the timecode.
    pub timecode: bool,
    /// Rulers and guides of one's own, each of one viewer.
    pub rulers: bool,
    pub source_rulers: bool,
    pub own_guides: bool,
    pub source_own_guides: bool,
}
impl Default for Overlays {
    fn default() -> Self {
        Overlays { safe: false, guides: false, source_safe: false, source_guides: false, false_color: false, peaking: false, zebra: false, gamut: false, limits: false, controls: true, data: false, annotations: true, seen: true, timecode: false, rulers: false, source_rulers: false, own_guides: true, source_own_guides: false }
    }
}
impl Overlays {
    /// Safe areas of the viewer of this side.
    pub fn safe_of(&mut self, axis: Axis) -> &mut bool {
        if axis == Axis::Source { &mut self.source_safe } else { &mut self.safe }
    }
    pub fn guides_of(&mut self, axis: Axis) -> &mut bool {
        if axis == Axis::Source { &mut self.source_guides } else { &mut self.guides }
    }
    pub fn safe_on(&self, axis: Axis) -> bool {
        if axis == Axis::Source { self.source_safe } else { self.safe }
    }
    pub fn rulers_of(&mut self, axis: Axis) -> &mut bool {
        if axis == Axis::Source { &mut self.source_rulers } else { &mut self.rulers }
    }
    pub fn rulers_on(&self, axis: Axis) -> bool {
        if axis == Axis::Source { self.source_rulers } else { self.rulers }
    }
    pub fn own_guides_of(&mut self, axis: Axis) -> &mut bool {
        if axis == Axis::Source { &mut self.source_own_guides } else { &mut self.own_guides }
    }
    pub fn own_guides_on(&self, axis: Axis) -> bool {
        if axis == Axis::Source { self.source_own_guides } else { self.own_guides }
    }
    pub fn guides_on(&self, axis: Axis) -> bool {
        if axis == Axis::Source { self.source_guides } else { self.guides }
    }
}
/// A timeline that was gone away from, as it was left. (Its zoom and scroll are kept by the panel that shows it.)
#[derive(Clone)]
pub struct Aside {
    pub seq: Id,
    sel: Selection<Obj>,
    sub: Selection<Obj>,
    held: bool,
    follows: Option<Vec<Obj>>,
    t: Time,
    /// The grid, the survey or one picture.
    tiles: crate::viewer::state::Tiles,
}
/// Timeline viewport, shared by every panel that shows the timeline.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct TimelineView {
    /// Time at the left edge.
    pub origin: Time,
    /// Points per second.
    pub scale: f64,
    pub scroll_video: f32,
    pub scroll_audio: f32,
    /// Page, Continuous or Off.
    pub follow: Follow,
    /// Width of the tracks in points as last shown (what the overview's visible range means).
    #[serde(skip)]
    pub width: f32,
    /// A range of time on some tracks that is chosen (edit-range-tool).
    #[serde(skip)]
    pub range: Option<crate::verbs::range::Range>,
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Follow {
    #[default]
    Page,
    Continuous,
    Off,
}
impl Default for TimelineView {
    fn default() -> Self {
        TimelineView { origin: Time::ZERO, scale: 60.0, scroll_video: 0.0, scroll_audio: 0.0, follow: Follow::Page, width: 0.0, range: None }
    }
}
impl TimelineView {
    pub fn x(&self, t: Time) -> f32 {
        ((t - self.origin).secs() * self.scale) as f32
    }
    pub fn t(&self, x: f32) -> Time {
        self.origin + Time::from_secs(x as f64 / self.scale)
    }
}
/// One picture of the trim display (6.8): the timeline frame to show, or a source frame of a clip, with its caption.
#[derive(Clone, Debug, PartialEq)]
pub struct TrimPicture {
    pub clip: Id,
    /// Media time of the frame.
    pub src: Time,
    pub caption: String,
}
/// While an edge is dragged the viewer shows the frames on both sides of the cut (two; slip and slide: four).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrimView {
    pub pictures: Vec<TrimPicture>,
    /// Signed change in frames.
    pub delta: i64,
    /// The edit whose pictures these are: the trim editor is under them.
    pub edit: Option<TrimEdit>,
}
/// The clips on both sides of an edit of a video track.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrimEdit {
    pub left: Option<Id>,
    pub right: Option<Id>,
}
/// What drives transport and marks (G-03 d, G-08).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Axis {
    #[default]
    Timeline,
    Source,
}
/// `Source::media` while a file that is not in the project is shown (Media page).
pub const FILE_ID: Id = (1 << 53) - 1;
/// Id of a reel on the source side.
pub const REEL_ID: Id = (1 << 53) - 2;
/// A timeline on the source side.
pub const LINE_ID: Id = (1 << 53) - 3;
/// Media item in the source side of the viewer with its own marks.
#[derive(Clone, Debug, Default)]
pub struct Source {
    pub media: Id,
    /// The file shown before it is imported; `media` is `FILE_ID` then. A reel as an item; `media` is `REEL_ID` then.
    pub file: Option<Arc<MediaItem>>,
    /// A bin as one continuous clip.
    pub reel: Option<Reel>,
    /// A timeline of the project, as it was when it was looked at; `media` is `LINE_ID` then.
    pub line: Option<(Id, SequenceRef)>,
    /// In and out per media item, media time.
    pub marks: HashMap<Id, (Option<Time>, Option<Time>)>,
    /// Last position per media item.
    pub pos: HashMap<Id, Time>,
    /// What the shown timeline was made from.
    seen: Option<(Arc<MediaItem>, ColorSettings)>,
}
/// A timeline as an item.
fn line_item(q: &Sequence) -> Arc<MediaItem> {
    let total = q.duration();
    let v = VideoStream { width: q.width, height: q.height, rate: q.rate, frames: q.rate.to_frame(total), duration: total, par: 1.0, ..Default::default() };
    let audio = q.audio.iter().map(|_| AudioStream { duration: total, channels: 2, sample_rate: q.sample_rate, ..Default::default() }).collect();
    Arc::new(MediaItem { id: LINE_ID, name: q.name.clone(), info: MediaInfo { duration: total, video: vec![v], audio, ..Default::default() }, ..Default::default() })
}
/// A bin as one continuous clip on the source side (`reel.…`).
#[derive(Clone, Debug)]
pub struct Reel {
    pub bin: Id,
    pub order: &'static str,
    pub pieces: Vec<pn_commands::reel::Piece>,
    /// The state of the project that was looked at, and what it was made of.
    rev: u64,
    seen: (Vec<Arc<MediaItem>>, ColorSettings),
}
/// A media item under the pointer in the browser (skimming): the viewer shows its frame while the pointer is there.
struct Skimmed {
    item: Arc<MediaItem>,
    /// The frame that is shown.
    at: Time,
    renewed: bool,
    /// What the source side showed before.
    program: Option<Program>,
}
/// Everything a frame needs, read once so that all panels agree.
#[derive(Clone)]
pub struct Frame {
    pub p: ProjectRef,
    pub seq: Option<SequenceRef>,
    /// Timeline playhead.
    pub t: Time,
    pub playing: bool,
    pub rev: u64,
    /// Counts projects (`Document::opened`).
    pub opened: u64,
}
/// Where every clip of the timeline is; made when a large selection asks for it, so that thousands of selected clips stay cheap.
#[derive(Default)]
struct ClipIndex {
    of: Option<SequenceRef>,
    at: HashMap<Id, Place, IdBuild>,
    /// Clips on audio tracks by their link.
    sound: HashMap<Id, Vec<Id>, IdBuild>,
}
/// Kind of the track, its index in the list of that kind, index on the track.
type Place = (TrackKind, usize, usize);
pub type IdBuild = std::hash::BuildHasherDefault<IdHasher>;
/// Ids are small numbers in a row: one multiplication spreads them.
#[derive(Default)]
pub struct IdHasher(u64);
impl std::hash::Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, b: &[u8]) {
        b.iter().for_each(|b| self.write_u64(*b as u64));
    }
    fn write_u64(&mut self, n: u64) {
        let x = (self.0 ^ n).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 = x ^ (x >> 32);
    }
}
/// The selected clips, in selection order, as long as neither the selection nor the timeline changes.
#[derive(Default)]
pub struct Picked {
    of: Option<SequenceRef>,
    sel: u64,
    pub clips: Vec<(TrackKind, ClipRef)>,
    /// Where they are, for each of `clips`.
    places: Vec<Place>,
    /// Their links.
    pub links: std::collections::HashSet<Id, IdBuild>,
}
impl Picked {
    pub fn video(&self) -> impl DoubleEndedIterator<Item = &ClipRef> {
        self.clips.iter().filter(|c| c.0 == TrackKind::Video).map(|c| &c.1)
    }
    /// These are exactly the objects given, in their order.
    pub fn is(&self, objs: &[Obj]) -> bool {
        self.clips.len() == objs.len() && self.clips.iter().zip(objs).all(|(c, o)| matches!(o, Obj::Clip(i) if *i == c.1.id))
    }
    /// Their track and index on it.
    pub fn places(&self) -> impl Iterator<Item = (TrackKind, usize, usize)> + '_ {
        self.places.iter().copied()
    }
}
/// The selection as a step found or left it.
#[derive(Clone, Default)]
struct Chosen {
    sel: Vec<Obj>,
    sub: Vec<Obj>,
    held: bool,
    /// The playhead chose it.
    follows: bool,
}
impl ClipIndex {
    fn is_of(&self, s: &SequenceRef) -> bool {
        self.of.as_ref().is_some_and(|o| Arc::ptr_eq(o, s))
    }
    fn make_for(&mut self, s: &SequenceRef) {
        if !self.is_of(s) {
            self.make(s);
        }
    }
    fn make(&mut self, s: &SequenceRef) {
        self.at.clear();
        self.sound.clear();
        for k in [TrackKind::Video, TrackKind::Audio, TrackKind::Subtitle] {
            for (t, track) in s.list(k).iter().enumerate() {
                self.at.extend(track.clips.iter().enumerate().map(|(i, c)| (c.id, (k, t, i))));
            }
        }
        for c in s.audio.iter().flat_map(|t| &t.clips).filter(|c| c.link != 0) {
            self.sound.entry(c.link).or_default().push(c.id);
        }
        self.of = Some(s.clone());
    }
}
pub struct Session {
    pub app: Arc<App>,
    /// Application settings (G-59). Change them with `set_prefs`.
    pub prefs: crate::prefs::Prefs,
    /// What is open in the window: maximised panel, popovers, questions.
    pub win: crate::win::Win,
    /// The project on disk.
    pub files: crate::files::Files,
    /// Background work shown in the bottom bar: `s.tasks.spawn(name, icon, ui.waker(), |task| …)`.
    pub tasks: crate::tasks::Tasks,
    /// What was said in toasts, newest last.
    pub notices: Vec<crate::win::Notice>,
    /// Agents: permissions, requests that wait for an answer.
    pub agent: Arc<crate::agent::Desk>,
    /// A project is open (else the start panel is shown).
    pub open: bool,
    /// Running as the application: settings and journal are kept on disk.
    pub real: bool,
    /// The object that something is being typed for.
    pub typed_on: Option<crate::inspector::TypedOn>,
    /// Where a field was left with a refused text.
    pub left: Option<crate::inspector::Left>,
    /// Input of this moment was made by an agent: it cannot change what only the person decides about, nor answer its own requests.
    pub driven: bool,
    /// What the person is in the middle of, and what waits until they are done.
    pub(crate) hands: crate::hands::Hands,
    /// Why a gesture of an agent did nothing, where there is no interface at hand to say it to.
    pub undone: Option<String>,
    pub f: Frame,
    pub page: Page,
    pub last_page: Page,
    /// The timeline that was open before photos, or before film, was gone to.
    pub aside: Option<Aside>,
    /// Target level: clips, media, tracks, markers, jobs … one kind at a time.
    pub sel: Selection<Obj>,
    /// What was selected before that, where that was something; what is selected now, and by which change of it.
    pub sel_before: Vec<Obj>,
    sel_now: (u64, Vec<Obj>),
    /// What was chosen when something of the library was: that is for it (of an album, the photos, and they stay chosen). True: it only followed the playhead.
    meant: (Vec<Obj>, bool),
    /// The current clip is the playhead's choice, as of the last frame.
    following: bool,
    /// The photo in the viewer, and the choice, the project and the moment that it was looked for with.
    photo: (Id, u64, u64, Time),
    /// Parts inside the target: nodes, effects, windows, keyframes, points, parameter (G-07).
    pub sub: Selection<Obj>,
    /// False: the single selected clip is current and follows the playhead; true: held (G-03, G-04).
    pub held: bool,
    /// Deepest part per clip, restored when the target comes back.
    paths: HashMap<Id, Vec<Obj>>,
    pub source: Source,
    /// Clip that was placed or pasted last: with the playhead on its last picture the next one goes behind it.
    pub placed: Id,
    pub tl: TimelineView,
    pub toggles: Toggles,
    pub overlays: Overlays,
    /// The bypassed picture was shown again because something was edited that it does not show; since when it is shown.
    pub revealed: bool,
    /// The drag that is going on ended the bypass: said at its end.
    revealing: bool,
    bypassed: Option<(std::time::Instant, bool)>,
    /// The nodes that a gesture began with, and how many passes ago the panel it is in said so.
    pin: Vec<Obj>,
    /// The windows that had their numbers beside it.
    pin_windows: Vec<Obj>,
    pin_age: u8,
    /// Reference, wipe, guides, channel … of the one viewer (G-09).
    pub viewer: crate::viewer::State,
    /// Levels, loudness, automation and monitoring, shared by the audio panels.
    pub audio: crate::audio::State,
    /// Imports, places, copying: what the browser and its commands share.
    pub media: crate::verbs::media::State,
    /// Render jobs as they are shown.
    pub jobs: crate::queue::State,
    /// Object under the pointer, for linked highlighting across panels.
    pub hover: Option<Obj>,
    /// Solo sets that are not part of the project (nodes, windows, clips).
    pub solo: Vec<Obj>,
    /// Exposures that automatic grading did not set by itself.
    pub suggested: crate::verbs::suggest::Suggestions,
    /// LUT files that are not there.
    pub lut_files: crate::lut_files::State,
    /// The parameter whose keyframes alone are shown (`keyframe.only`), by its id.
    pub keys_only: Option<Arc<str>>,
    /// The keyframe editor is a table.
    pub keys_sheet: bool,
    /// Time under the skimmer (6.3): the viewer shows this frame with the badge; commands never use it (G-08).
    pub skim: Option<Time>,
    /// Frames of the trim display while an edge is dragged.
    pub trim: Option<TrimView>,
    /// Colour picking in the viewer (`'`).
    pub pick: crate::desk::pick::Pick,
    /// Last node that was the subject, per owner: the target when nothing in the graph is selected.
    nodes: HashMap<Id, Id>,
    /// Parts that came back by themselves with the playhead or the target; nobody chose them.
    followed: Vec<Obj>,
    /// Name of the choice being previewed (G-81).
    pub preview: Option<String>,
    preview_key: String,
    /// An animation of a title that is hovered: what it is called, the project with it, since when.
    pub moving: crate::moving::Moving,
    /// What the viewer leaves out (a node of a grade), and what it was asked to leave out in this pass.
    pub without: Option<(Id, Id)>,
    pub(crate) lacks: Option<(Id, Id)>,
    pub(crate) relook: bool,
    /// Which clips Shots and the lightbox show.
    pub strip: pn_commands::strip::Filter,
    /// The preview is of something that stands: the picture is shown with what it was before beside it; asked for in this pass.
    pub split: bool,
    pub(crate) split_asked: bool,
    /// The preview that was ended by Esc: it is not shown again until something else was looked at, or nothing; asked for in this pass.
    ended: Option<String>,
    ended_asked: bool,
    /// Calls are only written down (`Session::dry`).
    pub(crate) dry: Option<Vec<(String, Value)>>,
    /// The command that is looked at: from what state, what it would run and what that does in time.
    pub(crate) looked: Option<(String, Option<(String, Value, Option<crate::moving::About>)>)>,
    /// What the preview is of: the same name may stand for two things.
    preview_of: String,
    /// The preview changed the source side too.
    source_preview: bool,
    skimmed: Option<Skimmed>,
    /// Positions for go.back and go.forward.
    back: Vec<Time>,
    forward: Vec<Time>,
    gesture: Option<String>,
    /// A move that is being recorded: what was set, and when.
    pub(crate) trace: Vec<(Time, serde_json::Map<String, Value>)>,
    /// What the edits of the open gesture switch on, and why it was refused.
    waking: Vec<crate::awake::Switch>,
    refusal: Option<String>,
    /// The step of the history at which the open gesture began.
    drag_from: (usize, u64),
    /// The step before the edit that ended the bypass: there it is on again.
    bypass_from: Option<(usize, u64)>,
    /// That reason, as long as it has not been said.
    refused_now: Option<crate::awake::Way>,
    /// What the last notice of a refusal offers to switch on or to unlock.
    pub way: Option<crate::awake::Switch>,
    /// What could not be made a compound clip that looks and sounds the same: in this state of the project, with these clips.
    pub whole: Option<(ProjectRef, Vec<Id>)>,
    /// Passes in which nothing carried the open gesture on.
    quiet: u8,
    /// An edit that a solo hides and is not said yet; the solo it was said for, and of what.
    unseen: Option<String>,
    unseen_of: (Vec<Obj>, Vec<Obj>),
    /// What was switched on by an edit and is not said yet.
    woke: Vec<crate::awake::Switch>,
    /// What a drag of the size of a frame has to say at its end.
    sized: Option<Toast>,
    /// Selection before and after every step of the history, by serial (G-10).
    marks: HashMap<u64, [Chosen; 2]>,
    before: (u64, Chosen),
    opened: u64,
    /// Groups of photos of which "This photo" is lit: what is changed of their photos is changed of the chosen ones alone. Until one goes to a photo of another group.
    pub(crate) apart: Vec<Id>,
    /// Selection as the playhead left it.
    by_playhead: Option<Vec<Obj>>,
    /// The clip that was pressed in the picture, and on which page.
    pressed: Option<(Id, Page)>,
    last_t: Time,
    /// Where the playhead was when it was pressed on an axis.
    scrub_from: Time,
    last_skim: Option<Time>,
    /// What is painted over the timeline from the source (`toggle.paintOverlay`).
    pub painting: Option<crate::verbs::cutting::Painting>,
    /// Where the two playheads were, and how far the source is behind the timeline (`toggle.gang`).
    pub(crate) ganged: Option<((Time, Time), Time)>,
    last_sel: Vec<Obj>,
    index: std::cell::RefCell<ClipIndex>,
    picked: std::cell::RefCell<std::rc::Rc<Picked>>,
    pub(crate) params: std::cell::RefCell<crate::params::Cache>,
    pub(crate) parts: std::cell::RefCell<crate::inspector::clip::Kept>,
    /// State of the timeline that the selection was checked against.
    pruned: Option<SequenceRef>,
}
/// The clip that something is a part of.
fn clip_of(o: &Obj) -> Option<Id> {
    match o {
        Obj::Fx(c, _) | Obj::Node(c, _) | Obj::Window(c, ..) | Obj::Version(c, _) | Obj::Spot(c, _) if *c != 0 => Some(*c),
        _ => None,
    }
}
/// Clips that shared a grade (or a node) and were given each another one have it as their own now (I-5).
fn parted(o: &Value) -> Option<Toast> {
    let l = o["parted"].as_array()?;
    let (key, what) = if l.first()?["version"].is_string() { ("edit.parted", "version") } else { ("edit.parted_node", "node") };
    let name = l[0][what].as_str()?;
    let n = l.iter().filter(|x| x[what] == name).count().to_string();
    Some(Toast::new(ToastKind::Info, pn_ui::i18n::trf(key, &[("n", &n), ("name", name)])))
}
impl Session {
    pub fn new(app: Arc<App>) -> Session {
        // a field takes what can be stored
        pn_ui::text::edit::set_text_limits(pn_model::limits::NAME, pn_model::limits::TEXT);
        let p = app.engine.doc.snapshot();
        let f = Frame { seq: p.active().cloned(), t: Time::ZERO, playing: false, rev: 0, opened: app.engine.doc.opened(), p };
        Session {
            prefs: crate::prefs::Prefs::default(),
            win: crate::win::Win::default(),
            files: crate::files::Files::new(app.clone()),
            tasks: crate::tasks::Tasks::default(),
            notices: vec![],
            agent: Arc::default(),
            open: true,
            real: false,
            typed_on: None,
            hands: Default::default(),
            left: None,
            driven: false,
            undone: None,
            marks: HashMap::new(),
            before: Default::default(),
            opened: f.opened,
            app,
            f,
            page: Page::Media,
            last_page: Page::Edit,
            aside: None,
            sel: Selection::with_kind(Obj::kind_key),
            sel_before: vec![],
            meant: Default::default(),
            following: false,
            photo: Default::default(),
            sel_now: (0, vec![]),
            sub: Selection::with_kind(Obj::kind_key),
            held: false,
            paths: HashMap::new(),
            source: Source::default(),
            placed: 0,
            tl: TimelineView::default(),
            toggles: Toggles::default(),
            revealed: false,
            revealing: false,
            bypassed: None,
            pin: vec![],
            pin_windows: vec![],
            pin_age: 0,
            overlays: Overlays::default(),
            viewer: crate::viewer::State::default(),
            audio: crate::audio::State::default(),
            media: Default::default(),
            jobs: crate::queue::State::default(),
            hover: None,
            solo: vec![],
            suggested: Default::default(),
            lut_files: Default::default(),
            keys_only: None,
            keys_sheet: false,
            skim: None,
            trim: None,
            pick: Default::default(),
            nodes: HashMap::new(),
            followed: vec![],
            preview: None,
            preview_key: String::new(),
            moving: Default::default(),
            without: None,
            lacks: None,
            relook: false,
            strip: Default::default(),
            split: false,
            split_asked: false,
            ended: None,
            ended_asked: false,
            dry: None,
            looked: None,
            preview_of: String::new(),
            source_preview: false,
            skimmed: None,
            back: vec![],
            forward: vec![],
            gesture: None,
            trace: vec![],
            waking: vec![],
            refusal: None,
            drag_from: (0, 0),
            bypass_from: None,
            refused_now: None,
            way: None,
            whole: None,
            quiet: 0,
            unseen: None,
            unseen_of: (vec![], vec![]),
            woke: vec![],
            sized: None,
            apart: vec![],
            by_playhead: None,
            pressed: None,
            last_t: Time::ZERO,
            scrub_from: Time::ZERO,
            last_skim: None,
            ganged: None,
            painting: None,
            last_sel: vec![],
            index: Default::default(),
            picked: Default::default(),
            params: Default::default(),
            parts: Default::default(),
            pruned: None,
        }
    }
    // ---------------------------------------------------------------- frame
    /// Once per frame before any panel: one consistent view of the world.
    pub fn begin_frame(&mut self) {
        let pb = self.app.engine.playback.clone();
        let st = pb.state();
        // read first: when a project is opened in between, the next pass sees it
        let opened = self.app.engine.doc.opened();
        let p = self.app.engine.doc.snapshot();
        // what names of colour spaces mean in this window
        if !p.spaces.is_empty() || pn_color::own::any() {
            pn_color::own::stay(pn_engine::spaces::names(&p, false));
        }
        if opened != self.f.opened {
            // (numbers of another project mean other things)
            self.own_timeline(0);
            self.own_change()
        }
        // (only the Photo page shows albums, and it shows nothing else: no film is changed where nobody sees it)
        let seq = self.shown_of(&p).filter(|q| self.page != Page::Photo || q.album);
        if let Some(s) = &seq {
            pb.set_sequence_of(opened, s.id);
        }
        self.f = Frame { seq, t: st.t, playing: st.playing, rev: self.app.engine.doc.changes(), opened, p };
        self.pin_age = self.pin_age.saturating_add(1);
        if self.pin_age > 3 {
            self.unpin();
        }
        if self.may_prune() {
            self.prune()
        }
        self.note_selection();
        self.following = self.clip_follows();
        self.adopt_nodes();
        self.follow_playhead();
        self.photo_in_sight();
        self.keep_apart();
        self.marks_begin();
        self.refresh_source();
        if let Some((k, n)) = self.sub.lead.as_ref().or_else(|| self.sub.iter().last()).and_then(|o| self.node_of(o)) {
            self.nodes.insert(k, n);
        } else if self.sub.is_empty() && !self.nodes.is_empty() && self.seq().is_some_and(|q| q.album) {
            // (the photo is meant: a row of it that is pressed next does not light the mask again that was chosen before)
            for k in self.target_clip().map_or([0; 2], |c| [c.id, c.group]) {
                if self.nodes.get(&k).and_then(|n| self.node(k, *n)).is_some_and(pn_commands::tools::photo_parts::is_mask) {
                    self.nodes.remove(&k);
                }
            }
        }
    }
    /// The photos that were chosen before something of the library was, which is for them.
    pub fn photos_before(&self) -> Vec<Id> {
        if !self.seq().is_some_and(|q| q.album) { vec![] } else { self.meant_clips() }
    }
    /// What the thing of the library that is chosen is for: what was chosen before it. What only followed the playhead is so as long as the playhead is on it.
    pub fn chosen_for(&self) -> impl Iterator<Item = &Obj> {
        let on = !self.sel.is_empty() && self.library_only();
        let under = |i: &Id| self.clip_ref(*i).is_some_and(|c| c.contains(self.f.t));
        self.meant.0.iter().filter(move |o| on && (!self.meant.1 || matches!(o, Obj::Clip(i) if under(i))))
    }
    fn meant_clips(&self) -> Vec<Id> {
        self.chosen_for().filter_map(|o| if let Obj::Clip(i) = o { Some(*i) } else { None }).collect()
    }
    /// What is chosen of an album is in the viewer, also when photos came in before it.
    fn photo_in_sight(&mut self) {
        let key = (self.sel.rev(), self.f.rev, self.f.t);
        if self.page != Page::Photo || self.f.playing || self.dragging() || (self.photo.1, self.photo.2, self.photo.3) == key || !self.seq().is_some_and(|q| q.album) {
            return;
        }
        let now = self.clip_under_playhead().map_or(0, |c| c.id);
        let chosen = self.ids(Kind::Clip);
        let good = |c: Id| (chosen.is_empty() || chosen.contains(&c)) && self.clip_ref(c).is_some();
        let lead = if let Some(Obj::Clip(c)) = self.sel.lead { c } else { 0 };
        let last = chosen.last().copied().unwrap_or(0);
        // (neither the choice nor the playhead is another one: the photos lie elsewhere now)
        let was = self.photo.0;
        let order = if (self.photo.1, self.photo.3) == (key.0, key.2) { [was, now, lead, last] } else { [now, was, lead, last] };
        let to = order.into_iter().find(|c| good(*c)).unwrap_or(now);
        // (Esc and Deselect choose nothing: the photo in the viewer is chosen always)
        if to != 0 && self.sel.is_empty() {
            self.sel.replace(Obj::Clip(to))
        }
        self.photo = (to, self.sel.rev(), key.1, key.2);
        if to != now {
            self.look_at(to)
        }
    }
    /// A photo in a group is changed by itself, as the person said ("This photo"), whatever was pressed or changed since.
    pub fn is_apart(&self, c: &Clip) -> bool {
        c.group != 0 && self.apart.contains(&c.group)
    }
    /// One of the chosen photos is.
    pub fn any_apart(&self) -> bool {
        if self.apart.is_empty() {
            return false;
        }
        let p = self.picked();
        if p.clips.is_empty() { self.target_clips().iter().any(|c| self.is_apart(c)) } else { p.clips.iter().any(|c| self.is_apart(&c.1)) }
    }
    /// A node was chosen: the group is lit, or this photo, as it is of one or the other. (A mask says by itself whose it is.)
    fn note_apart(&mut self, owner: Id, node: Id) {
        if !self.seq().is_some_and(|q| q.album) || self.node(owner, node).is_some_and(pn_commands::tools::photo_parts::is_mask) {
            return;
        }
        match self.clip_ref(owner).map(|c| if self.set_node(c).is_some() { c.group } else { 0 }) {
            Some(g) if g != 0 && !self.apart.contains(&g) => self.apart.push(g),
            Some(_) => {}
            None => self.apart.retain(|g| *g != owner),
        }
    }
    /// Whoever goes to a photo of another group, or chooses one beside those that they have, finds the groups lit.
    fn keep_apart(&mut self) {
        if self.apart.is_empty() || !self.seq().is_some_and(|q| q.album) || self.target_clip().is_none() {
            return;
        }
        let other = self.picked().clips.iter().any(|c| c.1.group != 0 && !self.apart.contains(&c.1.group));
        if other || !self.any_apart() {
            self.apart.clear()
        }
    }
    /// Nothing is chosen that Esc could go up from: on the Photo page the photo in the viewer always is.
    pub fn nothing_chosen(&self) -> bool {
        let photo = || self.page == Page::Photo && self.clip_under_playhead().is_some_and(|c| self.sel.to_vec() == [Obj::Clip(c.id)]);
        self.sub.is_empty() && (self.sel.is_empty() || photo())
    }
    /// Keeps what was selected before.
    fn note_selection(&mut self) {
        if self.sel.rev() == self.sel_now.0 {
            return;
        }
        let was = std::mem::replace(&mut self.sel_now, (self.sel.rev(), self.sel.to_vec())).1;
        if self.sel.is_empty() || !self.library_only() {
            self.meant = Default::default()
        } else if !was.iter().any(|o| self.is_beside(o)) {
            // (with a part of a clip chosen, the effect that was put on it a moment ago, it is for that clip)
            let mut v: Vec<Obj> = vec![];
            for o in &was {
                let o = match o {
                    Obj::Clip(_) | Obj::Cut(..) | Obj::Transition(..) => o.clone(),
                    o => match clip_of(o) {
                        Some(c) => Obj::Clip(c),
                        None => continue,
                    },
                };
                if !v.contains(&o) {
                    v.push(o)
                }
            }
            self.meant = (v, self.following)
        }
        if !was.is_empty() && was != self.sel_now.1 {
            self.sel_before = was;
        }
    }
    /// The source side follows edits of its media item (colour space, marks, exposure) and of the project's colour settings.
    fn refresh_source(&mut self) {
        if self.source.reel.is_some() {
            return self.refresh_reel();
        }
        if self.source.line.is_some() {
            return self.refresh_line();
        }
        let Some(m) = self.source_item().filter(|_| self.source.media != 0 && self.skimmed.is_none()) else { return };
        match &self.source.seen {
            Some((i, c)) if (Arc::ptr_eq(i, &m) || **i == *m) && *c == self.f.p.color => {}
            Some(_) => {
                let (p, s) = pn_engine::analysis::source_timeline(&self.f.p, &m);
                self.app.engine.source.set_program(Some(Program { project: p, seq: s.id }));
                self.source.seen = Some((m, self.f.p.color.clone()));
            }
            None => self.source.seen = Some((m, self.f.p.color.clone())),
        }
    }
    /// Once per frame after all panels: the source viewer follows the selection, hover previews that were not renewed end.
    pub fn end_frame(&mut self) {
        let v: Vec<Obj> = self.sel.to_vec();
        if self.by_playhead.as_ref().is_some_and(|f| *f != v) {
            // whoever selects it again chooses it
            self.by_playhead = None;
        }
        if self.pressed.is_some_and(|(c, p)| p != self.page || v != [Obj::Clip(c)]) {
            self.pressed = None;
        }
        if v != self.last_sel {
            if let Some(Obj::Media(m)) = v.last() {
                self.show_source(*m);
            }
            self.last_sel = v;
        }
        self.marks_end();
        let mut m = std::mem::take(&mut self.moving);
        m.after(self);
        self.moving = m;
        let lacks = self.lacks.take();
        if self.without != lacks {
            self.without = lacks;
            self.relook = true;
        }
        let split = std::mem::take(&mut self.split_asked) && !self.preview_key.is_empty();
        self.relook |= self.split != split;
        self.split = split;
        if !std::mem::take(&mut self.ended_asked) {
            self.ended = None;
        }
        if self.preview_key.is_empty() && self.preview.is_some() {
            self.preview = None;
            self.playback().set_program(None);
            if std::mem::take(&mut self.source_preview) {
                if let Some(m) = self.source_item() {
                    let (p, s) = pn_engine::analysis::source_timeline(&self.f.p, &m);
                    self.app.engine.source.set_program(Some(Program { project: p, seq: s.id }));
                }
            }
        }
        self.preview_key.clear();
        if self.skim != self.last_skim {
            self.playback().peek(self.skim);
            self.last_skim = self.skim;
        }
        match &mut self.skimmed {
            Some(k) if k.renewed => k.renewed = false,
            Some(_) => self.end_skim(),
            None => {}
        }
    }
    /// Skimming a media item: show this frame in the viewer while it is renewed every frame (G-25). Pauses during playback.
    pub fn skim_media(&mut self, item: &Arc<MediaItem>, t: Time) {
        let pb = self.app.engine.source.clone();
        if self.f.playing || pb.is_playing() {
            return;
        }
        if self.skimmed.as_ref().is_none_or(|k| k.item.id != item.id || k.item.path != item.path) {
            let program = match self.skimmed.take() {
                Some(k) => k.program,
                None => pb.program(),
            };
            let (p, s) = pn_engine::analysis::media_timeline(&self.f.p, item, 0);
            pb.set_program(Some(Program { project: p, seq: s.id }));
            self.skimmed = Some(Skimmed { item: item.clone(), at: t, renewed: true, program });
        }
        if let Some(k) = &mut self.skimmed {
            (k.renewed, k.at) = (true, t);
        }
        pb.peek(Some(t));
    }
    pub fn end_skim(&mut self) {
        let Some(k) = self.skimmed.take() else { return };
        let pb = self.app.engine.source.clone();
        pb.peek(None);
        pb.set_program(k.program);
    }
    /// The media item being skimmed.
    pub fn skimmed(&self) -> Option<&Arc<MediaItem>> {
        self.skimmed.as_ref().map(|k| &k.item)
    }
    /// An item of the project whose card is under the pointer, and the frame of it that is shown: what in and out mark then (4.5).
    pub fn skimmed_at(&self) -> Option<(Arc<MediaItem>, Time)> {
        let k = self.skimmed.as_ref()?;
        self.f.p.media.get(&k.item.id).filter(|m| m.path == k.item.path).map(|m| (m.clone(), k.at))
    }
    /// The side that the viewer shows: the driven axis, or the source while it is skimmed.
    pub fn viewer_axis(&self) -> Axis {
        if self.skimmed.is_some() { Axis::Source } else { self.axis() }
    }
    /// Media item on the source side, in the project or a file that is only looked at.
    pub fn source_item(&self) -> Option<Arc<MediaItem>> {
        match &self.source.file {
            Some(f) => Some(f.clone()),
            None => self.f.p.media.get(&self.source.media).cloned(),
        }
    }
    pub fn seq(&self) -> Option<&SequenceRef> {
        self.f.seq.as_ref()
    }
    pub fn rate(&self) -> FrameRate {
        self.seq().map(|s| s.rate).unwrap_or_default()
    }
    pub fn name(&self, o: &Obj) -> String {
        o.name(&self.f.p, self.seq().map(|s| &**s))
    }
    pub fn addr(&self, o: &Obj) -> String {
        if let Obj::Node(k, n) = o {
            return self.node_addr(*k, *n);
        }
        o.addr(self.seq().map(|s| &**s))
    }

    // ---------------------------------------------------------------- selection, target, subject
    /// Press on an object (G-03 a): it is the selection and the subject and, if it lives in time, brings the playhead.
    pub fn click(&mut self, o: Obj, at: Option<Time>) {
        self.pick_up(o, at, false);
    }
    /// ↑ ↓, Shots and the playhead come back to a clip: the part that was worked on there is the subject again (G-07).
    pub fn revisit(&mut self, o: Obj, at: Option<Time>) {
        self.pick_up(o, at, true);
    }
    fn pick_up(&mut self, o: Obj, at: Option<Time>, remember: bool) {
        self.by_playhead = None;
        if o.kind().is_part() {
            self.set_sub(o);
            return;
        }
        self.pressed = None;
        self.held = o.kind() != Kind::Clip;
        self.sel.replace(o.clone());
        if remember {
            self.restore_path();
        } else {
            self.followed.clear();
            self.sub.clear();
            if let Some(c) = self.target_clip() {
                self.paths.remove(&c.id);
            }
        }
        if o.kind().in_time() && !self.f.playing {
            if let Some((a, b)) = self.extent(&o) {
                if self.f.t < a || self.f.t >= b {
                    let last = (b - self.rate().frame_dur()).max(a);
                    self.place_playhead_keep(at.unwrap_or(a).clamp(a, last));
                }
            }
        }
    }
    /// Click with ⇧ or ⌘, marquee, select all: a held selection; the playhead stays (G-03 f).
    pub fn hold(&mut self) {
        self.by_playhead = None;
        self.held = true;
        self.sub.clear();
    }
    /// Chosen by hand: false while the playhead made the choice. What only follows the playhead is never removed by a key (G-26).
    pub fn chosen_by_hand(&self) -> bool {
        !self.follows()
    }
    /// `↑` `↓` and the arrows of Shots come to a clip: chosen, as itself (G-07 a), and looked at. With the parts of another clip in use the same
    /// parts come along and only follow.
    pub fn reach(&mut self, id: Id) {
        let parts = self.sub.clone();
        (self.by_playhead, self.pressed, self.held) = (None, None, false);
        self.sel.replace(Obj::Clip(id));
        self.followed.clear();
        self.sub.clear();
        self.look_at(id);
        self.last_t = self.f.t;
        if !parts.is_empty() {
            self.follow_path(parts);
        }
    }
    /// The target is what is shown (G-03): the playhead goes to the first picture of a clip that no other clip covers. It stays where the clip is
    /// seen already, and during playback.
    pub fn look_at(&mut self, id: Id) {
        if self.f.playing || self.clip_under_playhead().is_some_and(|c| c.id == id) {
            return;
        }
        let Some(q) = self.seq().cloned() else { return };
        let Some((track, _, c)) = q.find(id) else { return };
        let mut at = None;
        if let (Some(i), true) = (q.video.iter().position(|t| t.id == track.id), c.enabled && !track.muted) {
            let above: Vec<&ClipRef> = q.video[i + 1..].iter().filter(|t| !t.muted).flat_map(|t| &t.clips).filter(|x| x.enabled && x.start < c.end() && x.end() > c.start).collect();
            // where what lies over it ends
            let mut times: Vec<Time> = std::iter::once(c.start).chain(above.iter().map(|x| x.end())).filter(|t| c.contains(*t)).collect();
            times.sort();
            at = times.into_iter().find(|t| !above.iter().any(|x| x.contains(*t)));
        }
        match at {
            Some(t) => self.place_playhead_keep(t),
            None if !c.contains(self.f.t) => self.place_playhead_keep(c.start),
            None => {}
        }
    }
    /// The current clip is the playhead's choice (G.0).
    pub fn clip_follows(&self) -> bool {
        !self.held && !self.sel.is_empty() && self.by_playhead.as_ref().is_some_and(|f| self.sel.iter().eq(f.iter()))
    }
    /// A press on a clip in the picture: chosen there, where it has its handles also on Color (G-65).
    pub fn press_in_picture(&mut self, id: Id) {
        self.click(Obj::Clip(id), None);
        self.pressed = Some((id, self.page));
    }
    /// It is still the clip that was pressed in the picture, on this page.
    pub fn pressed_in_picture(&self, id: Id) -> bool {
        self.pressed == Some((id, self.page)) && self.sel.iter().eq([&Obj::Clip(id)])
    }
    /// The selected clip was dragged or its menu opened: chosen, also when it only followed until now.
    pub fn choose_clip(&mut self) {
        self.by_playhead = None;
    }
    /// The current clip is another one now, and follows the playhead as the one before did (after a split).
    pub fn follow_clip(&mut self, id: Id) {
        self.sel.replace(Obj::Clip(id));
        self.by_playhead = Some(self.sel.to_vec());
    }
    /// Make a part of the target the subject.
    pub fn set_sub(&mut self, o: Obj) {
        // a node is worked on inside its clip (G-07): what the header names is what the desk changes
        if let Some((k, n)) = self.node_of(&o) {
            self.note_apart(k, n);
            if !self.is_level(k) && self.clip_ref(k).is_some() {
                if self.sel.contains(&Obj::Clip(k)) {
                    self.sel.lead = Some(Obj::Clip(k));
                } else {
                    (self.by_playhead, self.pressed, self.held) = (None, None, false);
                    self.sel.replace(Obj::Clip(k));
                }
            }
        }
        self.followed.clear();
        self.sub.replace(o);
        self.remember_path();
    }
    /// Time extent of an object on the timeline.
    pub fn extent(&self, o: &Obj) -> Option<(Time, Time)> {
        let s = self.seq()?;
        Some(match o {
            Obj::Clip(i) => self.clip_ref(*i).map(|c| (c.start, c.end()))?,
            Obj::Cut(i, e) | Obj::Transition(i, e) => {
                let c = self.clip_ref(*i)?;
                let t = if *e == Edge::Head { c.start } else { c.end() };
                (t, t + s.rate.frame_dur())
            }
            Obj::Marker(i) => crate::marks::find(s, *i).map(|m| (m.t, m.t + m.dur.max(s.rate.frame_dur())))?,
            o @ Obj::Gap(..) => crate::verbs::gap::of(s, o).map(|g| (g.from, g.to))?,
            _ => return None,
        })
    }
    pub fn ids(&self, k: Kind) -> Vec<Id> {
        self.sel
            .iter()
            .filter(|o| o.kind() == k)
            .filter_map(|o| match o {
                Obj::Clip(i) | Obj::Media(i) | Obj::Bin(i) | Obj::Timeline(i) | Obj::Track(i) | Obj::Marker(i) | Obj::Still(i) | Obj::Job(i) | Obj::Bus(i) | Obj::Send(i) | Obj::Group(i) => Some(*i),
                Obj::Cut(i, _) | Obj::Transition(i, _) => Some(*i),
                _ => None,
            })
            .collect()
    }
    /// Topmost enabled visible clip under the playhead.
    pub fn clip_under_playhead(&self) -> Option<ClipRef> {
        let s = self.seq()?;
        // (a photo that was rejected is looked at too)
        s.video.iter().rev().filter(|tr| !tr.muted).find_map(|tr| tr.at(self.f.t).map(|x| x.1.clone()).filter(|c| c.enabled || s.album))
    }
    /// A clip of the timeline and the kind of its track, without searching all tracks.
    pub fn find_clip(&self, id: Id) -> Option<(TrackKind, ClipRef)> {
        let (k, t, i) = self.place(id)?;
        Some((k, self.seq()?.list(k)[t].clips[i].clone()))
    }
    /// Where a clip of the timeline is, without searching all tracks.
    pub fn place(&self, id: Id) -> Option<(TrackKind, usize, usize)> {
        let s = self.seq()?;
        let mut x = self.index.borrow_mut();
        if !x.is_of(s) {
            x.make(s);
        }
        x.at.get(&id).copied()
    }
    /// A clip of the timeline. Few selected clips are searched for: an index of the whole timeline after every edit would cost more.
    pub fn clip_ref(&self, id: Id) -> Option<&ClipRef> {
        let s = self.seq()?;
        if self.sel.len() <= 8 && !self.index.borrow().is_of(s) {
            return s.clip(id);
        }
        let (k, t, i) = self.place(id)?;
        s.list(k)[t].clips.get(i)
    }
    /// Track of a clip of the timeline, and the clip.
    pub fn track_of(&self, id: Id) -> Option<(&TrackRef, &ClipRef)> {
        let s = self.seq()?;
        if self.sel.len() <= 8 && !self.index.borrow().is_of(s) {
            return s.find(id).map(|(t, _, c)| (t, c));
        }
        let (k, t, i) = self.place(id)?;
        let t = &s.list(k)[t];
        Some((t, t.clips.get(i)?))
    }
    /// The clips on audio tracks with this link.
    pub fn sound_of(&self, link: Id) -> Vec<Id> {
        let mut v = vec![];
        self.each_sound(link, |i| v.push(i));
        v
    }
    /// `sound_of` without a list.
    pub fn each_sound(&self, link: Id, mut f: impl FnMut(Id)) {
        let Some(s) = self.seq() else { return };
        if self.sel.len() <= 8 && !self.index.borrow().is_of(s) {
            return s.audio.iter().flat_map(|t| &t.clips).filter(|c| c.link == link).for_each(|c| f(c.id));
        }
        let mut x = self.index.borrow_mut();
        x.make_for(s);
        x.sound.get(&link).into_iter().flatten().for_each(|i| f(*i));
    }
    /// The selected clips of this timeline. Many ask in every frame; the list is made once per change.
    pub fn picked(&self) -> std::rc::Rc<Picked> {
        let Some(q) = self.seq() else { return Default::default() };
        {
            let p = self.picked.borrow();
            if p.sel == self.sel.rev() && p.of.as_ref().is_some_and(|o| Arc::ptr_eq(o, q)) {
                return p.clone();
            }
        }
        let few = self.sel.len() <= 8 && !self.index.borrow().is_of(q);
        let (mut clips, mut places) = (Vec::with_capacity(self.sel.len()), Vec::with_capacity(self.sel.len()));
        for o in self.sel.iter() {
            let Obj::Clip(i) = o else { continue };
            let at = if few {
                q.find(*i).map(|(t, n, _)| (t.kind, q.list(t.kind).iter().position(|x| x.id == t.id).unwrap_or(0), n))
            } else {
                self.place(*i)
            };
            if let Some(c) = at.and_then(|(k, t, n)| q.list(k).get(t)?.clips.get(n)) {
                places.extend(at);
                clips.push((at.map_or(TrackKind::Video, |x| x.0), c.clone()));
            }
        }
        let links = clips.iter().map(|c: &(TrackKind, ClipRef)| c.1.link).filter(|l| *l != 0).collect();
        let p = std::rc::Rc::new(Picked { of: Some(q.clone()), sel: self.sel.rev(), clips, places, links });
        *self.picked.borrow_mut() = p.clone();
        p
    }
    /// The one rule for what commands and parameter edits apply to (G-05), in selection order: the selected clips, or the clips of the
    /// selected edit points and transitions; nothing selected: the clip under the playhead; something else selected: nothing. Items of the
    /// library (looks, stills, presets) are put onto what is under the playhead: choosing one leaves the target alone.
    pub fn target_clips(&self) -> Vec<ClipRef> {
        let mut v: Vec<ClipRef> = self.picked().clips.iter().map(|c| c.1.clone()).collect();
        if v.len() < self.sel.len() {
            for o in self.sel.iter() {
                if let Obj::Cut(i, _) | Obj::Transition(i, _) = o {
                    v.extend(self.clip_ref(*i).filter(|c| v.iter().all(|x| x.id != c.id)).cloned());
                }
            }
        }
        if v.is_empty() && self.library_only() {
            v = self.meant_clips().iter().filter_map(|i| self.clip_ref(*i)).cloned().collect();
            if v.is_empty() {
                v.extend(self.clip_under_playhead())
            }
        }
        v
    }
    /// Those of `target_clips` that show pictures.
    pub fn target_video(&self) -> Vec<ClipRef> {
        let p = self.picked();
        if p.clips.len() == self.sel.len() && !p.clips.is_empty() {
            return p.video().cloned().collect();
        }
        self.target_clips().into_iter().filter(|c| self.is_video(c.id)).collect()
    }
    /// Nothing is selected that could be the target itself.
    pub fn library_only(&self) -> bool {
        self.sel.iter().all(|o| self.is_beside(o))
    }
    /// What is chosen without the target being another one: things of the library; on the Photo page, where the photo in the viewer is always the target, albums, their
    /// bins, jobs and the project too (4.9a).
    pub fn is_beside(&self, o: &Obj) -> bool {
        match o.kind() {
            Kind::Lut | Kind::Still | Kind::Preset => true,
            Kind::Timeline | Kind::Bin | Kind::Job | Kind::Project | Kind::App => self.page == Page::Photo && self.seq().is_some_and(|q| q.album),
            _ => false,
        }
    }
    /// The one clip that clip-level panels show: of `target_clips` the lead of the selection; of several photos the one in the viewer, whichever was pressed last.
    pub fn target_clip(&self) -> Option<ClipRef> {
        if self.sel.len() > 1
            && self.seq().is_some_and(|q| q.album)
            && let Some(c) = self.clip_under_playhead().filter(|c| self.sel.contains(&Obj::Clip(c.id)))
        {
            return Some(c);
        }
        match self.sel.lead.as_ref().filter(|o| self.sel.contains(o)).or(self.sel.iter().last()) {
            Some(Obj::Clip(i) | Obj::Transition(i, _) | Obj::Cut(i, _)) => self.clip_ref(*i).cloned(),
            _ if self.library_only() => self.meant_clips().last().and_then(|i| self.clip_ref(*i)).cloned().or_else(|| self.clip_under_playhead()),
            _ => None,
        }
    }
    /// Why there is no target, for commands that need one.
    pub fn no_target(&self) -> &'static str {
        match self.sel.iter().next().map(Obj::kind) {
            _ if self.seq().is_none() => pn_ui::i18n::tr(if self.page == Page::Photo { "here.none" } else { "reason.no_timeline" }).text,
            Some(k) if !self.library_only() => {
                let _ = k;
                pn_ui::i18n::tr("reason.other_selected").text
            }
            _ => pn_ui::i18n::tr("reason.no_clip").text,
        }
    }
    /// What object verbs act on: the deepest selected things; empty when nothing is selected (G-07).
    pub fn subjects(&self) -> Vec<Obj> {
        // (with all of a photo chosen for what is changed, keys and menus mean the photo)
        if !self.sub.is_empty() && !crate::photo_parts::is_whole(self) { self.sub.to_vec() } else { self.sel.to_vec() }
    }
    /// From the target to the subject.
    pub fn path(&self) -> Vec<Obj> {
        let mut v = vec![];
        let mut cur = self.sub.lead.clone().or_else(|| self.sub.iter().last().cloned());
        while let Some(o) = cur {
            let o = self.settle(o);
            cur = o.parent().or_else(|| match &o {
                // "track:A1.volume": only the timeline knows which one that is
                Obj::Param(a) | Obj::Point(a, _) => self.object_at(&pn_commands::tools::params::split_param(a).0).filter(|x| *x != o),
                _ => None,
            });
            v.push(o);
        }
        // the target is the first element, whoever set the subject: header and hint line name one (G-05). On Color the header is the path, and
        // a node of the timeline or of a group is no part of the clip.
        let target = crate::inspector::What::lead(self);
        let root = v.last().filter(|o| !o.kind().is_part());
        if root.is_none() || self.page != Page::Color && root != target.as_ref() {
            v.extend(target);
        }
        v.reverse();
        v
    }
    /// The panel of one object also holds the parts of the other.
    pub fn shows(&self, panel: &Obj, other: &Obj) -> bool {
        match (panel, other) {
            // the main output belongs to the timeline that is open
            (Obj::Timeline(i), Obj::Bus(0)) => self.sel.len() == 1 && self.seq().is_some_and(|q| q.id == *i),
            _ => false,
        }
    }
    /// Esc: one level up (G-26).
    pub fn up(&mut self) -> bool {
        if let Some(o) = self.sub.lead.clone().or_else(|| self.sub.iter().last().cloned()) {
            match o.parent().map(|p| self.settle(p)).filter(|p| p.kind().is_part()) {
                Some(p) => self.sub.replace(p),
                None => self.sub.clear(),
            }
            self.remember_path();
            true
        } else if !self.sel.is_empty() {
            // (from effects, as they are when they were put on a moment ago, to their clips)
            let clips = self.clips_of_effects();
            self.held = !clips.is_empty();
            self.only(clips);
            true
        } else {
            false
        }
    }
    /// These are chosen, and no others.
    fn only(&mut self, v: Vec<Obj>) {
        self.sel.clear();
        (self.sel.anchor, self.sel.lead) = (v.first().cloned(), v.last().cloned());
        self.sel.set(v)
    }
    /// What is chosen is effects of clips: those clips.
    fn clips_of_effects(&self) -> Vec<Obj> {
        let mut v: Vec<Obj> = vec![];
        for o in self.sel.iter() {
            match clip_of(o).filter(|_| matches!(o, Obj::Fx(..))).filter(|c| self.seq().is_some_and(|q| q.clip(*c).is_some())) {
                Some(c) if v.contains(&Obj::Clip(c)) => {}
                Some(c) => v.push(Obj::Clip(c)),
                None => return vec![],
            }
        }
        v
    }
    pub(crate) fn remember_path(&mut self) {
        if let Some(c) = self.target_clip() {
            self.paths.insert(c.id, self.sub.to_vec());
        }
    }
    /// The parts of the subject came back by themselves: verbs that take things away leave them alone.
    pub fn follows(&self) -> bool {
        if self.sub.is_empty() {
            return self.clip_follows();
        }
        !self.followed.is_empty() && self.sub.iter().eq(self.followed.iter()) && !self.mask_is_lit()
    }
    /// A mask of the photo is what is changed: it is seen to be, and the keys are for it, however it came to be.
    pub fn mask_is_lit(&self) -> bool {
        self.page == Page::Photo && self.seq().is_some_and(|q| q.album) && self.target_node().and_then(|(k, n)| self.node(k, n)).is_some_and(pn_commands::tools::photo_parts::is_mask)
    }
    /// The target changed without a press on an object (another cell of Shots): the same parts in it, which only follow (G-07 a).
    pub fn follow_path(&mut self, from: Selection<Obj>) {
        self.sub = from;
        self.restore_path();
    }
    /// A person pressed on a part: it is chosen, also when it was there before.
    pub fn choose_part(&mut self) {
        self.followed.clear();
    }
    /// The same path in another target: by node number (G-07).
    fn restore_path(&mut self) {
        self.restore_parts();
        self.followed = self.sub.to_vec();
    }
    fn restore_parts(&mut self) {
        let old = self.sub.to_vec();
        self.sub.clear();
        let Some(c) = self.target_clip() else { return };
        // (of photos what is lit stays lit: the group, or this photo)
        if self.seq().is_some_and(|q| q.album) {
            if let Some(o) = old.first().and_then(|o| crate::photo_parts::same(self, o, &c)) {
                self.sub.replace(o)
            }
            return;
        }
        if let Some(v) = self.paths.get(&c.id) {
            for o in v.clone() {
                self.sub.add(o);
            }
            return;
        }
        if let Some(o) = old.first().and_then(|o| self.same_part(o, &c)) {
            self.sub.replace(o);
        }
    }
    /// Until `unpin`, or until it is not said again in every pass, these nodes are the target, whatever is chosen meanwhile: a gesture changes what
    /// was shown when it began (G-05).
    pub fn pin(&mut self, nodes: Vec<Obj>, windows: Vec<Obj>) {
        (self.pin, self.pin_windows, self.pin_age) = (nodes, windows, 0);
    }
    pub fn is_pinned(&self) -> bool {
        !self.pin.is_empty()
    }
    /// It goes on.
    pub fn keep_pin(&mut self) {
        self.pin_age = 0;
    }
    pub fn unpin(&mut self) {
        self.pin.clear();
        self.pin_windows.clear();
    }
    /// Windows that the gesture is about and that are still there.
    pub fn pinned_windows(&self) -> Vec<Obj> {
        if self.pin.is_empty() { vec![] } else { self.pin_windows.iter().filter(|o| self.has_window(o)).cloned().collect() }
    }
    pub fn has_window(&self, o: &Obj) -> bool {
        matches!(o, Obj::Window(k, n, w) if self.node(*k, *n).is_some_and(|x| x.windows.iter().any(|x| x.id == *w)))
    }
    /// The windows of a node that are the subject, or whose parameter is.
    pub fn window_subjects(&self, owner: Id, node: Id) -> Vec<Obj> {
        let mut v: Vec<Obj> = vec![];
        for o in self.sub.iter() {
            let w = match self.settle(o.clone()) {
                Obj::Param(a) => owner_of(&a).map(|o| self.settle(o)),
                o => Some(o),
            };
            if let Some(w @ Obj::Window(k, n, _)) = w {
                if (k, n) == (owner, node) && !v.contains(&w) {
                    v.push(w);
                }
            }
        }
        v
    }
    /// The nodes of the gesture that are still there; the first node of a clip that had none is the one that its first change made.
    pub fn pinned(&self) -> Vec<Obj> {
        self.pin.iter().map(|o| self.settle(o.clone())).filter(|o| self.holds(o)).collect()
    }
    pub fn holds(&self, o: &Obj) -> bool {
        let Obj::Node(k, n) = o else { return false };
        self.grade_with(*k, *n).is_some() || *n == 0 && (self.clip_ref(*k).is_some_and(|c| c.grade.is_none()) || self.seq().is_some_and(|s| s.id == *k && s.grade.is_none()))
    }
    /// A node that was chosen last is so still. A mask of a photo is not where nothing but the photo is chosen: what is lit is what the keys are for.
    fn in_use(&self, n: &Node) -> bool {
        !self.sub.is_empty() || !self.seq().is_some_and(|q| q.album) || !pn_commands::tools::photo_parts::is_mask(n)
    }
    /// Of a photo that is in a set: the node after its photos that all of them share.
    pub fn set_node(&self, c: &Clip) -> Option<(Id, Id)> {
        if c.group == 0 || !self.seq().is_some_and(|q| q.album) {
            return None;
        }
        let g = self.f.p.groups.iter().find(|g| g.id == c.group)?;
        let post = g.post.as_ref()?;
        let last = self.nodes.get(&g.id).copied().filter(|n| post.node(*n).is_some_and(|n| self.in_use(n)));
        // (the whole photo, not a part of it)
        let whole = || post.nodes.iter().find(|n| !pn_commands::tools::photo_parts::is_mask(n)).or(post.nodes.last()).map(|n| n.id);
        last.or_else(whole).map(|n| (g.id, n))
    }
    /// The node that the color tools act on: (clip, node id; 0 when the clip has no grade yet).
    pub fn target_node(&self) -> Option<(Id, Id)> {
        let (k, n) = self.chosen_node()?;
        // (a colour of a photo is one of its values: what is beside it is of the whole photo)
        let n = if crate::photo_point::here(self, k, n) { crate::photo_point::beside(self, k, n).unwrap_or(0) } else { n };
        // (the second range of a mask is a part of it)
        let of = self.node(k, n).filter(|x| pn_commands::tools::photo_parts::is_second(x)).and_then(|_| self.grade_with(k, n)?.nodes.iter().find(|m| m.key_in == n).map(|m| m.id));
        Some((k, of.unwrap_or(n)))
    }
    fn chosen_node(&self) -> Option<(Id, Id)> {
        if !self.pin.is_empty() {
            return self.pinned().first().and_then(|o| if let Obj::Node(k, n) = o { Some((*k, *n)) } else { None });
        }
        // a version of a group is of its graphs
        if let Some(Obj::Version(k, _)) = self.sub.lead.as_ref().or_else(|| self.sub.iter().last())
            && let Some(g) = self.f.p.groups.iter().find(|g| g.id == *k).filter(|_| self.is_level(*k))
        {
            let has = |n: &Id| self.grade_with(*k, *n).is_some();
            let first = g.post.iter().chain(&g.pre).find_map(|x| x.nodes.first()).map(|n| n.id);
            if let Some(n) = self.nodes.get(k).copied().filter(has).or(first) {
                return Some((*k, n));
            }
        }
        // the node of the subject's path: a wheel or a point of node 02 is inside node 02
        // (all of a photo in a group is of the group, or its own, as it is lit)
        let lit = |(k, n): &(Id, Id)| {
            let c = self.target_clip().filter(|c| self.set_node(c).is_some() && (c.id == *k || c.group == *k));
            c.is_none_or(|c| self.is_apart(&c) == (c.id == *k) || self.node(*k, *n).is_some_and(pn_commands::tools::photo_parts::is_mask))
        };
        if let Some((k, n)) = self.sub.lead.as_ref().or_else(|| self.sub.iter().last()).and_then(|o| self.node_of(o)).filter(lit) {
            if self.is_level(k) && self.grade_with(k, n).is_some() {
                return Some((k, n));
            }
            if self.seq().is_some_and(|s| s.id == k && s.grade.is_none()) {
                return Some((k, 0));
            }
        }
        let c = self.target_clip()?;
        // photos of a set are developed together, unless it is this photo alone that is lit
        if !self.is_apart(&c) && let Some((g, n)) = self.set_node(&c) {
            return Some((g, n));
        }
        let Some(g) = c.grade.as_ref() else { return Some((c.id, 0)) };
        let last = self.nodes.get(&c.id).copied().filter(|n| g.node(*n).is_some_and(|n| self.in_use(n)));
        // (what a photo began with is a node of its own, made last: a person's values are beside it)
        let mask = pn_commands::tools::photo_parts::is_mask;
        let mine = || g.nodes.iter().find(|n| n.kind == NodeType::Corrector && n.label.is_empty() && n.windows.is_empty() && !mask(n)).map(|n| n.id);
        let last = if self.seq().is_some_and(|q| q.album) { last.or_else(mine) } else { last };
        Some((c.id, last.or(g.nodes.last().map(|n| n.id)).unwrap_or(0)))
    }
    /// Drop objects that no longer exist (after undo, agent edits).
    fn prune(&mut self) {
        let p = self.f.p.clone();
        let seq = self.f.seq.clone();
        let large = match &seq {
            Some(q) if self.sel.len() > 8 && self.sel.iter().next().is_some_and(|o| o.kind() == Kind::Clip) => {
                if self.pruned.as_ref().is_some_and(|p| Arc::ptr_eq(p, q)) && self.sub.is_empty() {
                    return;
                }
                self.index.borrow_mut().make_for(q);
                true
            }
            _ => false,
        };
        let index = self.index.borrow();
        self.pruned = seq.clone();
        let clip = |id: &Id| seq.as_ref().and_then(|s| s.clip(*id));
        let node = |c: &Id, n: &Id| crate::desk::target::grade_with(&p, seq.as_deref(), *c, *n).is_some();
        // (a search may find photos of several albums)
        let album = |i: &Id| seq.as_ref().is_some_and(|q| q.album) && p.sequences.albums().any(|q| q.clip(*i).is_some());
        let ok = |o: &Obj| match o {
            Obj::Media(i) => p.media.contains_key(i),
            Obj::Bin(i) => *i == 0 || crate::browser::catalog::smart::is(*i) || p.bins.iter().any(|b| b.id == *i),
            Obj::Timeline(i) => p.sequences.contains_key(i),
            Obj::Track(i) => seq.as_ref().is_some_and(|s| s.track(*i).is_some()),
            Obj::Clip(i) if large => index.at.contains_key(i) || album(i),
            Obj::Clip(i) => clip(i).is_some() || album(i),
            Obj::Cut(i, _) => clip(i).is_some(),
            Obj::Transition(i, e) => clip(i).is_some_and(|c| if *e == Edge::Head { c.head.is_some() } else { c.tail.is_some() }),
            Obj::Node(c, n) | Obj::Window(c, n, _) => *c == 0 || *n == 0 && (clip(c).is_some() || seq.as_ref().is_some_and(|s| s.id == *c)) || node(c, n),
            Obj::CompNode(c, n) => p.comp(*c).is_some_and(|c| c.find(*n).is_some()),
            Obj::Fx(_, f) => seq.as_ref().is_some_and(|s| find_fx(s, *f).is_some()),
            Obj::Marker(i) => seq.as_ref().is_some_and(|s| pn_model::edit::marker(s, *i).is_some()),
            Obj::Gap(..) => seq.as_ref().is_some_and(|s| crate::verbs::gap::of(s, o).is_some()),
            Obj::Still(i) => p.stills.iter().any(|s| s.id == *i),
            Obj::Spot(c, i) => clip(c).is_some_and(|c| pn_commands::tools::photo_repair::of(c).iter().any(|s| s.id == *i)),
            _ => true,
        };
        // (an effect that is undone: its clip is the one that is looked at, and only follows, so that no key takes it away)
        let clips = if self.sel.iter().next().is_some_and(|o| matches!(o, Obj::Fx(..)) && !ok(o)) { self.clips_of_effects() } else { vec![] };
        self.sel.retain(ok);
        self.sub.retain(ok);
        drop(index);
        if self.sel.is_empty() && !clips.is_empty() {
            self.by_playhead = Some(clips.clone());
            self.held = false;
            self.only(clips)
        }
        self.held &= !self.sel.is_empty();
    }

    // ---------------------------------------------------------------- playhead
    pub fn playback(&self) -> &Arc<Playback> {
        &self.app.engine.playback
    }
    pub fn axis(&self) -> Axis {
        let source = match self.sel.iter().last() {
            Some(Obj::Media(_)) => self.source.media != 0,
            Some(Obj::File(f)) => self.source.file.as_ref().is_some_and(|m| *m.path == **f),
            Some(Obj::Bin(b)) => self.source.reel.as_ref().is_some_and(|r| r.bin == *b),
            Some(Obj::Timeline(i)) => self.source.line.as_ref().is_some_and(|l| l.0 == *i),
            _ => false,
        };
        if source { Axis::Source } else { Axis::Timeline }
    }
    /// The player of the axis being driven.
    pub fn player(&self) -> Arc<Playback> {
        if self.axis() == Axis::Source { self.app.engine.source.clone() } else { self.playback().clone() }
    }
    /// The user put the timeline playhead somewhere: history of positions, current clip follows (G-03 b).
    pub fn place_playhead(&mut self, t: Time, scrub: bool) {
        if matches!(self.sel.iter().last(), Some(Obj::Media(_) | Obj::File(_))) || self.axis() == Axis::Source {
            self.sel.clear();
        }
        self.playback().seek(t.max(Time::ZERO), scrub);
        self.f.t = self.playback().position();
    }
    fn place_playhead_keep(&mut self, t: Time) {
        self.push_back();
        self.playback().seek(t, false);
        self.f.t = self.playback().position();
        self.last_t = self.f.t;
    }
    /// The playhead is pulled along an axis: Esc puts it back where it was when it was pressed (G-26).
    pub fn scrub(&mut self, t: Time, phase: EditPhase) {
        if phase.starts() {
            self.scrub_from = self.f.t;
            self.push_back()
        }
        match phase {
            EditPhase::Cancel => self.place_playhead(self.scrub_from, false),
            EditPhase::End => {}
            p => self.place_playhead(t, p != EditPhase::Once),
        }
    }
    /// Remember where the playhead was before a jump.
    pub fn push_back(&mut self) {
        if self.back.last() != Some(&self.f.t) {
            self.back.push(self.f.t);
        }
        self.forward.clear();
        if self.back.len() > 200 {
            self.back.remove(0);
        }
    }
    pub fn go_back(&mut self, forward: bool) -> bool {
        let t = if forward { self.forward.pop() } else { self.back.pop() };
        let Some(t) = t else { return false };
        let here = self.f.t;
        if forward { self.back.push(here) } else { self.forward.push(here) }
        self.playback().seek(t, false);
        true
    }
    fn follow_playhead(&mut self) {
        if self.f.t == self.last_t || self.f.playing {
            return;
        }
        self.last_t = self.f.t;
        let Some(s) = self.f.seq.clone() else { return };
        if s.album {
            // (the photo that is gone to is chosen, unless it is one of several that are)
            if self.clip_under_playhead().is_some_and(|c| self.sel.contains(&Obj::Clip(c.id))) {
                return;
            }
            self.held = false
        }
        if self.held || !self.prefs.timeline_selection && !s.album || self.sel.iter().next().is_some_and(|o| o.kind() != Kind::Clip) {
            return;
        }
        let first = self.sel.iter().find_map(|o| if let Obj::Clip(i) = o { Some(*i) } else { None });
        let track = first.and_then(|i| self.track_of(i)).map(|(t, c)| (t.id, c.clone()));
        if let Some((_, c)) = &track {
            if c.start <= self.f.t && self.f.t < c.end() {
                return;
            }
        }
        let same = track.as_ref().and_then(|(id, _)| s.track(*id)).and_then(|t| t.at(self.f.t)).map(|x| x.1.clone());
        match same.or_else(|| self.clip_under_playhead()) {
            Some(c) => {
                self.sel.replace(Obj::Clip(c.id));
                self.restore_path();
            }
            None => {
                // parts do not stay without what they are parts of
                self.sel.clear();
                self.sub.clear();
                self.followed.clear();
            }
        }
        self.by_playhead = Some(self.sel.to_vec());
    }
    /// Show a media item on the source side of the viewer.
    pub fn show_source(&mut self, media: Id) {
        let Some(m) = self.f.p.media.get(&media).cloned() else { return };
        if self.source.media != media || self.app.engine.source.program().is_none() {
            self.put_source(&m, media);
            self.source.file = None;
            // what is looked for in the pool is where it is seen
            if let Some(t) = self.media.sought.first(&m) {
                self.app.engine.source.seek(t, false)
            }
        }
    }
    /// Show a file that is not in the project (it is looked at before it is imported).
    pub fn show_file(&mut self, m: &Arc<MediaItem>) {
        if self.source.file.as_ref().is_none_or(|f| f.path != m.path) {
            self.source.pos.remove(&FILE_ID);
            self.put_source(m, FILE_ID);
            self.source.file = Some(m.clone());
        }
    }
    /// Show a bin as one continuous clip, in an order; false: nothing in it has moving pictures.
    pub fn show_reel(&mut self, bin: Id, order: &'static str) -> bool {
        let Some(pieces) = self.reel_of(bin, order) else { return false };
        let same = self.source.reel.as_ref().is_some_and(|r| r.bin == bin);
        // the clip that was looked at is where the playhead stays when only the order changes
        let here = if same { self.reel_at(self.app.engine.source.position()) } else { None };
        if !same {
            self.source.marks.remove(&REEL_ID);
            self.source.pos.remove(&REEL_ID);
        }
        let total = pieces.last().map_or(Time::ZERO, |p| p.start + p.len);
        let name = self.name(&Obj::Bin(bin));
        let (p, s) = self.reel_program(&name, &pieces);
        let v = VideoStream { width: s.width, height: s.height, rate: s.rate, frames: s.rate.to_frame(total), duration: total, par: 1.0, ..Default::default() };
        let audio = s.audio.iter().map(|_| AudioStream { duration: total, channels: 2, sample_rate: 48000, ..Default::default() }).collect();
        let item = Arc::new(MediaItem { id: REEL_ID, name, info: MediaInfo { duration: total, video: vec![v], audio, ..Default::default() }, ..Default::default() });
        self.end_skim();
        let pb = self.app.engine.source.clone();
        if self.source.media != 0 && self.source.media != REEL_ID {
            self.source.pos.insert(self.source.media, pb.position());
        }
        pb.pause();
        pb.set_program(Some(Program { project: p, seq: s.id }));
        let seen = self.reel_seen(&pieces);
        self.source.line = None;
        self.source.reel = Some(Reel { bin, order, pieces, rev: self.f.rev, seen });
        (self.source.media, self.source.file, self.source.seen) = (REEL_ID, Some(item), None);
        let at = match here.and_then(|(m, inside)| self.source.reel.as_ref()?.pieces.iter().find(|x| x.media == m.id).map(|x| x.start + inside)) {
            Some(t) => {
                // another order: in and out are of another stretch
                self.source.marks.remove(&REEL_ID);
                t
            }
            None => self.source.pos.get(&REEL_ID).copied().unwrap_or_default(),
        };
        pb.seek(at, false);
        true
    }
    fn reel_program(&self, name: &str, pieces: &[pn_commands::reel::Piece]) -> (ProjectRef, SequenceRef) {
        pn_engine::analysis::reel_timeline(&self.f.p, name, &pieces.iter().map(|x| (x.media, x.start, x.len)).collect::<Vec<_>>())
    }
    fn reel_seen(&self, pieces: &[pn_commands::reel::Piece]) -> (Vec<Arc<MediaItem>>, ColorSettings) {
        (pieces.iter().filter_map(|x| self.f.p.media.get(&x.media).cloned()).collect(), self.f.p.color.clone())
    }
    /// What a bin shows, as a tape.
    fn reel_of(&self, bin: Id, order: &str) -> Option<Vec<pn_commands::reel::Piece>> {
        let o = self.app.call(&Ctx { actor: "person", ..Ctx::none() }, "media_get", json!({"as": "tape", "bin": Obj::Bin(bin).addr(None), "order": order})).ok()?;
        let ids: Vec<Id> = o.json["tape"].as_array()?.iter().filter_map(|l| pn_commands::parse_id(l.as_str()?.split(' ').next()?)).collect();
        Some(pn_commands::reel::tape(&self.f.p, &ids, order)).filter(|t| !t.is_empty())
    }
    /// The item of the project that the reel shows at a time of it, and the time of the item.
    pub fn reel_at(&self, t: Time) -> Option<(Arc<MediaItem>, Time)> {
        let r = self.source.reel.as_ref()?;
        let (i, inside) = pn_commands::reel::find(&r.pieces, t)?;
        Some((self.f.p.media.get(&r.pieces[i].media)?.clone(), inside))
    }
    /// What the source side shows, by name: of a reel the bin and the clip.
    pub fn source_name(&self) -> String {
        let name = self.source_item().map(|m| m.name.clone()).unwrap_or_default();
        match self.reel_at(self.app.engine.source.position()) {
            Some((m, _)) => format!("{name} · {}", m.name),
            None => name,
        }
    }
    /// The parts of clips that the reel has between in and out; without marks the clip that is shown.
    pub fn reel_sources(&self) -> Vec<(Id, Time, Time)> {
        let Some(r) = &self.source.reel else { return vec![] };
        let total = r.pieces.last().map_or(Time::ZERO, |p| p.start + p.len);
        match self.source_marks() {
            (None, None) => pn_commands::reel::find(&r.pieces, self.app.engine.source.position()).map(|(i, _)| (r.pieces[i].media, Time::ZERO, r.pieces[i].len)).into_iter().collect(),
            (i, o) => pn_commands::reel::sources(&r.pieces, i.unwrap_or_default(), o.unwrap_or(total)),
        }
    }
    /// The reel follows the bin.
    fn refresh_reel(&mut self) {
        let Some((bin, order, rev)) = self.source.reel.as_ref().map(|r| (r.bin, r.order, r.rev)) else { return };
        if rev == self.f.rev || self.skimmed.is_some() {
            return;
        }
        let now = self.reel_of(bin, order);
        let seen = now.as_ref().map(|p| self.reel_seen(p));
        let rev = self.f.rev;
        let Some(r) = &mut self.source.reel else { return };
        r.rev = rev;
        if now.as_ref() == Some(&r.pieces) {
            // the same tape: it looks otherwise at most, and goes on
            if seen.as_ref().is_some_and(|s| *s != r.seen) {
                r.seen = seen.unwrap_or_default();
                let (p, s) = self.reel_program(&self.name(&Obj::Bin(bin)), now.as_deref().unwrap_or_default());
                self.app.engine.source.set_program(Some(Program { project: p, seq: s.id }));
            }
            return;
        }
        if now.is_none() || !self.show_reel(bin, order) {
            self.source = Source { marks: std::mem::take(&mut self.source.marks), pos: std::mem::take(&mut self.source.pos), ..Default::default() };
            self.app.engine.source.set_program(None);
        }
    }
    /// Show a timeline of the project on the source side: it is cut from as it is.
    pub fn show_timeline(&mut self, id: Id) -> bool {
        let Some(q) = self.f.p.seq(id).cloned() else { return false };
        if self.source.line.as_ref().is_some_and(|l| l.0 == id) && self.app.engine.source.program().is_some() {
            return true;
        }
        self.end_skim();
        let pb = self.app.engine.source.clone();
        if self.source.media != 0 && self.source.media != LINE_ID {
            self.source.pos.insert(self.source.media, pb.position());
        }
        pb.pause();
        pb.set_program(Some(Program { project: self.f.p.clone(), seq: id }));
        self.source.reel = None;
        (self.source.media, self.source.file, self.source.seen) = (LINE_ID, Some(line_item(&q)), None);
        self.source.line = Some((id, q));
        pb.seek(Time::ZERO, false);
        true
    }
    /// It follows what is done to the timeline, and goes with it.
    fn refresh_line(&mut self) {
        let Some((id, seen)) = self.source.line.clone().filter(|_| self.skimmed.is_none()) else { return };
        match self.f.p.seq(id).cloned() {
            Some(q) if Arc::ptr_eq(&q, &seen) => {}
            Some(q) => {
                self.source.file = Some(line_item(&q));
                self.app.engine.source.set_program(Some(Program { project: self.f.p.clone(), seq: id }));
                self.source.line = Some((id, q));
            }
            None => {
                self.source = Source { marks: std::mem::take(&mut self.source.marks), pos: std::mem::take(&mut self.source.pos), ..Default::default() };
                self.app.engine.source.set_program(None);
            }
        }
    }
    fn put_source(&mut self, m: &MediaItem, id: Id) {
        self.source.reel = None;
        self.source.line = None;
        self.end_skim();
        let pb = self.app.engine.source.clone();
        if self.source.media != 0 && self.source.media != id {
            self.source.pos.insert(self.source.media, pb.position());
        }
        pb.pause();
        let (p, s) = pn_engine::analysis::source_timeline(&self.f.p, m);
        pb.set_program(Some(Program { project: p, seq: s.id }));
        pb.seek(self.source.pos.get(&id).copied().unwrap_or_default(), false);
        self.source.seen = None;
        self.source.media = id;
    }
    /// Source in and out in media time.
    /// Those of a media item are part of the project (`media_set mark`); a file that is only looked at keeps them here.
    pub fn source_marks(&self) -> (Option<Time>, Option<Time>) {
        if let Some(q) = self.source.line.as_ref().and_then(|l| self.f.p.seq(l.0)) {
            return (q.mark_in, q.mark_out);
        }
        match self.f.p.media.get(&self.source.media) {
            Some(m) => (m.mark_in, m.mark_out),
            None => self.source.marks.get(&self.source.media).copied().unwrap_or_default(),
        }
    }

    // ---------------------------------------------------------------- changes
    /// Run a command; failures become a toast that says what to do (E-3).
    pub fn run(&mut self, ui: &mut Ui, tool: &str, args: Value) -> Option<Out> {
        if let Some(v) = &mut self.dry {
            v.push((tool.to_string(), args));
            return None;
        }
        let what = args["label"].as_str().map(str::to_string);
        let of_photos = crate::photo_desk::to_say(self, tool, &args);
        match self.call(ui, tool, args) {
            Ok(o) => {
                if let (Some(a), Some(l)) = (&of_photos, &what) {
                    crate::photo_desk::say_step(self, l, tool, a)
                }
                crate::verbs::trans::said(self, ui, tool, &o.json);
                crate::inspector::fx::noticed(self, ui, tool, &o.json);
                Some(o)
            }
            Err(No::Above(w)) => {
                self.in_way(ui, w);
                None
            }
            Err(No::Failed(e)) => {
                self.refused(ui, tool, what.as_deref(), &format!("{e:#}"));
                None
            }
        }
    }
    /// Run a command; the error is the caller's to show.
    pub fn try_run(&mut self, ui: &mut Ui, tool: &str, args: Value) -> Result<Out> {
        if let Some(v) = &mut self.dry {
            v.push((tool.to_string(), args));
            pn_base::bail!("it is only looked at");
        }
        self.call(ui, tool, args).map_err(|n| match n {
            No::Above(w) => pn_base::anyhow!("{}", w.why),
            No::Failed(e) => e,
        })
    }
    /// A command of the person, with what it edits switched on (P8) and the bypass ended.
    fn call(&mut self, ui: &mut Ui, tool: &str, args: Value) -> Result<Out, No> {
        let on = crate::awake::switches(self, tool, &args).map_err(No::Above)?;
        let (hidden, rev) = (self.toggles.bypass && hidden_by_bypass(tool, &args), self.app.engine.doc.revision());
        let from = self.app.engine.doc.position();
        let soloed = crate::awake::soloed(self, tool, &args);
        let (call, args) = crate::awake::with(&on, tool, args);
        let open = self.app.engine.doc.snapshot().active_sequence;
        let o = self.there(|| self.app.call(&Ctx { actor: "person", ..Ctx::none() }, call, args)).map_err(No::Failed)?;
        let o = crate::awake::result(&on, tool, o);
        // what others show of this timeline is out of sight (G-84)
        if let Some(x) = o.json["shown_in"].as_array().and_then(|v| v.iter().find(|x| !x["of_f"].is_null())) {
            let n = |k: &str| x[k].as_i64().unwrap_or(0).to_string();
            let key = if x["sound"] == true { "edit.left_silent" } else { "edit.left_black" };
            let t = pn_ui::i18n::trf(key, &[("name", x["name"].as_str().unwrap_or("")), ("n", &n("empty_f")), ("all", &n("of_f"))]);
            self.toast(ui, Toast::new(ToastKind::Warn, t));
        }
        // what was copied in 0.4 holds nothing of what 0.4 does not know (I-5)
        if o.json["warnings"].as_array().is_some_and(|w| w.iter().any(|x| x == pn_commands::value::OF_04)) {
            self.toast(ui, Toast::new(ToastKind::Info, pn_ui::i18n::tr("edit.of_04").text));
        }
        // what could not follow the size of a frame
        if let Some(t) = crate::size::told(&self.app.engine.doc.snapshot(), &o.json) {
            self.toast(ui, t);
        }
        if let Some(t) = parted(&o.json) {
            self.toast(ui, t)
        }
        if self.app.engine.doc.revision() != rev {
            self.woke.extend(on);
            self.not_seen(soloed);
            if hidden {
                self.reveal(from);
                self.revealed = true;
            }
        }
        let now = self.app.engine.doc.snapshot().active_sequence;
        if now != open {
            self.own_timeline(now)
        }
        self.own_change();
        self.renew();
        ui.repaint();
        Ok(o)
    }
    /// One step of a drag that runs a command: shown at once, one undo step at the end, taken back by Esc (G-61). Errors are returned as
    /// words for the plate; the last good state stays.
    pub fn drag(&mut self, phase: EditPhase, label: &str, tool: &str, args: Value) -> Result<(), String> {
        self.drag_out(phase, label, tool, args).map(drop)
    }
    /// `drag` with the result of the command (ids of what it made).
    pub fn drag_out(&mut self, phase: EditPhase, label: &str, tool: &str, args: Value) -> Result<Out, String> {
        let doc = self.app.engine.doc.clone();
        if phase.starts() && self.gesture.is_none() {
            // looked at once, before anything changes: from then on it is on
            self.refusal = None;
            self.waking = match crate::awake::switches(self, tool, &args) {
                Ok(v) => v,
                Err(w) => {
                    (self.refusal, self.refused_now) = (Some(w.why.clone()), Some(w.clone()));
                    return Err(w.why);
                }
            };
            let soloed = crate::awake::soloed(self, tool, &args);
            self.not_seen(soloed);
            self.drag_from = doc.position();
            self.begin_pull(label);
            self.gesture = Some(label.to_string());
        }
        self.quiet = 0;
        // an edit from elsewhere did not wait any longer and ended it: what is said from here on goes on over that (but for what is counted from where the pull began)
        let counted = || ["dt", "delta", "by", "frames"].iter().any(|k| !args[*k].is_null()) || args.to_string().contains("\"add\":");
        if self.gesture.is_some() && phase != EditPhase::Cancel && doc.gesture_base().is_none() && !counted() {
            self.begin_pull(label)
        }
        if self.gesture.is_none() {
            let why = self.refusal.clone().unwrap_or_else(|| crate::said::plate("no gesture"));
            if phase.finishes() || phase == EditPhase::Cancel {
                self.refusal = None;
            }
            return Err(why);
        }
        if self.toggles.bypass && phase.starts() && hidden_by_bypass(tool, &args) {
            self.reveal(self.drag_from);
            self.revealing = true;
        }
        if phase == EditPhase::Cancel {
            doc.gesture_cancel();
            self.gesture = None;
            if std::mem::take(&mut self.revealing) {
                (self.toggles.bypass, self.bypass_from) = (true, None);
            }
            self.waking.clear();
            self.renew();
            return Ok(Out::default());
        }
        let of_photos = if phase.finishes() { crate::photo_desk::to_say(self, tool, &args) } else { None };
        let (call, args) = crate::awake::with(&self.waking, tool, args);
        let r = self.there(|| self.app.gesture_call(&Ctx { actor: "person", ..Ctx::none() }, call, args)).map_err(|e| crate::said::plate(&format!("{e:#}")));
        let r = r.map(|o| crate::awake::result(&self.waking, tool, o));
        if phase.finishes() {
            if !self.app.light_follows_drag() {
                doc.gesture_commit();
            }
            self.app.raw_in_films();
            self.gesture = None;
            self.awoke();
        }
        let p = doc.snapshot();
        if let Some(o) = r.as_ref().ok().filter(|_| phase.finishes()) {
            self.sized = crate::size::told(&p, &o.json).or_else(|| parted(&o.json))
        }
        self.renew();
        if let Some(a) = &of_photos {
            crate::photo_desk::say_step(self, label, tool, a)
        }
        r
    }
    /// What is done from here on is one step (a drag, a text that is written live).
    fn begin_pull(&self, label: &str) {
        self.app.engine.doc.gesture_begin(label)
    }
    /// At the end of a drag: what it switched on is said, unless every step of it failed.
    fn awoke(&mut self) {
        self.revealed |= std::mem::take(&mut self.revealing);
        let mut on = std::mem::take(&mut self.waking);
        if self.app.engine.doc.position() != self.drag_from {
            self.woke.append(&mut on);
        }
    }
    /// Whatever was being dragged is not any more (another state was put in its place: `Document::show`).
    pub(crate) fn forget_gesture(&mut self) {
        (self.gesture, self.quiet, self.refusal) = (None, 0, None);
        self.waking.clear();
        self.revealing = false;
    }
    /// The drag that is going on is refused: something it is in is off.
    pub fn drag_refused(&self) -> bool {
        self.refusal.is_some()
    }
    pub fn dragging(&self) -> bool {
        self.gesture.is_some()
    }
    /// An edit of something that others are soloed instead of: said once for each, as long as the same are soloed.
    fn not_seen(&mut self, by: Option<(Obj, String)>) {
        if let Some((o, text)) = by.filter(|b| !self.unseen_of.1.contains(&b.0)) {
            self.unseen_of.1.push(o);
            self.unseen = Some(text);
        }
    }
    /// What carried a gesture has gone in the middle of it (its window, its clip, its panel): it ends as it stands. Otherwise it would go on for
    /// ever, and the next drag would change nothing.
    fn end_lost_gesture(&mut self, ui: &Ui) {
        // (what a device carries ends by itself, when the hand on it rests)
        if self.gesture.is_none() || self.win.surfaces.carries() || ui.input.any_down() || ui.editing_text() || !ui.input.keys_down.is_empty() {
            self.quiet = 0;
            return;
        }
        self.quiet += 1;
        if self.quiet > 4 {
            logw!("edit", "a gesture was left open: {}", self.gesture.as_deref().unwrap_or(""));
            self.app.engine.doc.gesture_commit();
            (self.gesture, self.quiet) = (None, 0);
            self.awoke();
        }
    }
    /// An edit must be seen: the bypass is over.
    fn reveal(&mut self, from: (usize, u64)) {
        (self.toggles.bypass, self.bypass_from) = (false, Some(from));
    }
    /// The edit that ended the bypass was taken back, and the bypass with it (G-98).
    fn bypass_again(&mut self) {
        if self.toggles.bypass {
            self.bypass_from = None;
        } else if self.gesture.is_none() && self.bypass_from == Some(self.app.engine.doc.position()) {
            (self.toggles.bypass, self.bypass_from) = (true, None);
        }
    }
    /// A message about the step that was made last: it goes when the step is undone.
    fn toast_of_step(&mut self, ui: &mut Ui, mut t: Toast) {
        t.step = self.app.engine.doc.position().1;
        self.toast(ui, t);
    }
    /// A command of the person that runs in the background: what it will switch on (P8), or why it has no place. The bypass that hides it is over.
    pub fn edit_later(&mut self, tool: &str, args: &Value) -> Result<Vec<crate::awake::Switch>, crate::awake::Way> {
        let on = crate::awake::switches(self, tool, args)?;
        if self.toggles.bypass && hidden_by_bypass(tool, args) {
            let from = self.app.engine.doc.position();
            self.reveal(from);
        }
        Ok(on)
    }
    /// It was done, and these were switched on.
    pub fn woke_by(&mut self, on: Vec<crate::awake::Switch>) {
        self.woke.extend(on);
    }
    /// What the state of the picture needs said: that it is not what the edits make of it (each frame).
    pub fn told(&mut self, ui: &mut Ui) {
        self.app.light_followed(false);
        self.end_lost_gesture(ui);
        self.bypass_again();
        if self.gesture.is_some() && self.quiet > 0 {
            ui.repaint();
        }
        // a drag of something in what is off: why nothing moves stands at the pointer until it is let go, and is said once
        if let Some(w) = self.refused_now.take() {
            self.in_way(ui, w);
        }
        if !ui.input.any_down() {
            self.refusal = None;
        }
        ui.refuse_drag(self.refusal.as_deref());
        if self.refusal.is_some() {
            ui.repaint();
        }
        if self.unseen_of.0 != self.solo {
            self.unseen_of = (self.solo.clone(), vec![]);
        }
        if let Some(text) = self.unseen.take() {
            let end = ui.cmds.label("solo.end");
            self.toast(ui, Toast::new(ToastKind::Info, text).action(end, "solo.end"));
        }
        if std::mem::take(&mut self.revealed) {
            ui.repaint();
            let text = pn_ui::i18n::tr(if self.page == Page::Photo { "here.shown_for" } else { "viewer.bypass_ended" }).text;
            self.toast_of_step(ui, Toast::new(ToastKind::Info, text));
        }
        if let Some(t) = self.sized.take() {
            self.toast(ui, t)
        }
        // the edit of something that was off (P8)
        let woke = std::mem::take(&mut self.woke);
        if !woke.is_empty() {
            let undo = ui.cmds.label("edit.undo");
            let text = crate::awake::said(self, &woke);
            self.toast_of_step(ui, Toast::new(ToastKind::Info, text).action(undo, "edit.undo"));
        }
        match (self.toggles.bypass, &mut self.bypassed) {
            (false, b) => *b = None,
            (true, b @ None) => *b = Some((std::time::Instant::now(), false)),
            (true, Some((at, said))) if !*said && at.elapsed().as_secs_f32() > 0.8 => {
                *said = true;
                // (on the Photo page the hint line said it when the key was pressed)
                if self.page != Page::Photo {
                    self.toast(ui, Toast::new(ToastKind::Info, pn_ui::i18n::tr("viewer.bypass_begun").text));
                }
            }
            _ => {}
        }
        if self.toggles.bypass && self.bypassed.is_some_and(|b| !b.1) {
            ui.repaint();
        }
    }
    /// Hovering a choice: show the project as it would be (G-81). Call every frame while the pointer is on it.
    pub fn hover_preview(&mut self, ui: &mut Ui, name: &str, key: &str, tool: &str, args: Value) {
        if self.over(key) {
            return;
        }
        self.preview_key = key.to_string();
        if self.preview.as_deref() == Some(name) && self.preview_of == key && self.playback().program().is_some() {
            return;
        }
        if let Ok((_, p)) = self.app.draft_call(&Ctx { actor: "person", ..Ctx::none() }, tool, args) {
            // a change of how a media item reaches the screen is seen on the source side as well
            let shown = self.source_item().filter(|_| self.source.media != 0 && self.source.file.is_none() && self.skimmed.is_none());
            if let Some(n) = shown.and_then(|m| p.media.get(&m.id).filter(|n| pn_engine::thumbs::look_hash(&p, n, None) != pn_engine::thumbs::look_hash(&self.f.p, &m, None)).cloned()) {
                let (sp, ss) = pn_engine::analysis::source_timeline(&p, &n);
                self.app.engine.source.set_program(Some(Program { project: sp, seq: ss.id }));
                self.source_preview = true;
            }
            self.preview_of = key.to_string();
            let seq = p.active_sequence;
            self.playback().set_program(Some(Program { project: p, seq }));
            self.preview = Some(name.to_string());
            ui.repaint();
        }
    }
    /// The viewer shows something else than the timeline by itself: under a name, as long as it is asked for in every pass.
    pub(crate) fn name_preview(&mut self, name: &str, key: &str) {
        (self.preview, self.preview_of, self.preview_key) = (Some(name.to_string()), key.to_string(), key.to_string());
    }
    /// Nothing is previewed while something is played, nor what was ended by Esc.
    pub(crate) fn over(&mut self, key: &str) -> bool {
        let ended = self.ended.as_deref() == Some(key);
        self.ended_asked |= ended;
        ended || self.f.playing
    }
    /// Esc: the preview that is shown is over. False = there is none.
    pub fn end_preview(&mut self) -> bool {
        let mut m = std::mem::take(&mut self.moving);
        let moved = m.stop(self);
        self.moving = m;
        if !moved && self.preview.is_some() {
            self.ended = Some(self.preview_of.clone());
            self.ended_asked = true;
        }
        moved || self.preview.is_some()
    }
    /// Does the viewer show a preview of what is looked at, which Esc ends (`end_preview`)?
    pub fn previewing(&self) -> bool {
        self.moving.shown() || self.preview.is_some()
    }
    /// Does the viewer show the preview of this?
    pub fn previews(&self, key: &str) -> bool {
        self.preview.is_some() && self.preview_of == key && self.playback().program().is_some()
    }
    /// A changed project in the viewer, under a name, as long as it is asked for in every pass (G-81). `None`: the one that is shown stays.
    pub fn hover_shown(&mut self, ui: &mut Ui, name: &str, at: &str, key: &str, p: Option<Program>) {
        self.preview_key = at.to_string();
        if let Some(p) = p {
            self.preview_of = key.to_string();
            self.playback().set_program(Some(p));
            self.preview = Some(name.to_string());
            ui.repaint();
        }
    }
    /// Addresses of clips for command arguments.
    pub fn clip_args(v: &[ClipRef]) -> Value {
        json!(v.iter().map(|c| format!("clip:{}", c.id)).collect::<Vec<_>>())
    }
}
/// Why a command of the person did not run.
enum No {
    /// What it edits is in something that is off.
    Above(crate::awake::Way),
    Failed(pn_base::AnyError),
}
/// Edits whose result the bypassed picture does not show: grades and effects of any object.
fn hidden_by_bypass(tool: &str, args: &Value) -> bool {
    match tool {
        "grade" | "grade_node" | "grade_group" | "grade_version" | "fx" | "mask" | "lut" | "still" => true,
        "photo" => matches!(args["op"].as_str(), Some("edit" | "mask" | "point" | "repair" | "tone" | "auto" | "paste" | "reset")),
        "param_set" | "keyframe" | "batch" => {
            let t = args.to_string();
            ["\"node:", "\"fx:", "\"grade", "\"group:"].iter().any(|k| t.contains(k))
        }
        _ => false,
    }
}
impl Session {
    /// Change the application settings: effective at once, kept on disk.
    pub fn set_prefs(&mut self, mut p: crate::prefs::Prefs) {
        use crate::viewer::state::{Resolution, Surround};
        // (a copy of the project that is looked at changes no setting)
        if self.app.is_copy() {
            return;
        }
        if self.driven && crate::prefs::keep_theirs(&mut p, &self.prefs) {
            logw!("settings", "an agent's gesture cannot change settings that need the person's consent");
            self.undone = Some("the person at this Mac decides about this setting: `prefs set` asks them".into());
        }
        if p.surround != self.prefs.surround {
            self.viewer.surround = [Surround::Black, Surround::Dim, Surround::Grey10, Surround::Grey18, Surround::Checker][(p.surround as usize).min(4)];
        }
        if p.resolution != self.prefs.resolution {
            self.viewer.resolution = Resolution::ALL[(p.resolution as usize).min(3)];
        }
        let engine = (p.memory_gb, &p.cache_dir) != (self.prefs.memory_gb, &self.prefs.cache_dir);
        if p.cache_gb != self.prefs.cache_gb {
            self.app.engine.cache.limits((p.cache_gb as f64 * 1e9) as u64, 0);
        }
        // (it knows when nothing changes)
        p.apply_sound(&self.app);
        p.apply_limits(&self.app);
        if p.audio_device != self.prefs.audio_device {
            // opening a device takes a moment
            let (sound, uid) = (self.app.engine.sound.clone(), p.audio_device.clone());
            sys::spawn("pounce.device", sys::Qos::UserInitiated, move || sound.set_device(&uid));
        }
        self.prefs = p;
        if self.real {
            if engine {
                self.prefs.apply_engine();
            }
            self.files.write(crate::prefs::Prefs::path(), self.prefs.bytes());
        }
    }
    /// Settings as they would look: nothing is kept, nothing but what is seen takes effect.
    pub fn show_prefs(&mut self, p: crate::prefs::Prefs) {
        use crate::viewer::state::Surround;
        self.viewer.surround = [Surround::Black, Surround::Dim, Surround::Grey10, Surround::Grey18, Surround::Checker][(p.surround as usize).min(4)];
        self.prefs = p;
    }
    /// A command did not run: why, in words for people (G-85). What cannot be said better is in the log.
    pub fn refused(&mut self, ui: &mut Ui, tool: &str, what: Option<&str>, e: &str) {
        logw!("edit", "{tool}: {e}");
        // (their own answer to a question of `permit`, or they look at it)
        if crate::permit::is_own(e) {
            return;
        }
        let said = crate::said::error(e);
        ui.held_back(format!("{tool}: {e}"));
        // what was typed goes back into its field, which says why
        if ui.typed_refused(said.as_deref().unwrap_or(e)) {
            return;
        }
        let t = match said {
            Some(t) if e.contains("as a compound clip this would look or sound different") => Toast::new(ToastKind::Error, t).action(pn_ui::i18n::tr("said.anyway").text, "clip.compoundAnyway"),
            Some(t) => self.unlocks(Toast::new(ToastKind::Error, t), e),
            None if pn_ui::i18n::lang() == pn_ui::i18n::Lang::En => self.unlocks(Toast::new(ToastKind::Error, e), e),
            None => {
                let what = what.unwrap_or(pn_ui::i18n::tr("said.this").text);
                Toast::new(ToastKind::Error, pn_ui::i18n::trf("said.not_done", &[("what", what)])).action(pn_ui::i18n::tr("said.log").text, "app.log")
            }
        };
        self.toast(ui, t);
    }
    /// What was asked for `here` is done now: false, and said, when another project is open by now.
    pub fn meant(&mut self, ui: &mut Ui, here: &pn_commands::bound::Here) -> bool {
        match here.gone(&self.app.engine.doc) {
            None => true,
            Some(e) => {
                self.refused(ui, "project", None, &format!("{e:#}"));
                false
            }
        }
    }
    /// The answer to a key or command, in the hint line for a few seconds (G-14, G-73).
    pub fn say(&mut self, ui: &mut Ui, text: impl AsRef<str>) {
        ui.say(text.as_ref());
    }
    /// A short message (C-16) that is also kept in the list of notices.
    pub fn toast(&mut self, ui: &mut Ui, mut t: Toast) {
        // said in the pass in which a step was made: it speaks of that step
        let serial = self.app.engine.doc.position().1;
        if t.step == 0 && self.before.0 != 0 && serial != self.before.0 {
            t.step = serial;
        }
        self.notices.push(crate::win::Notice { kind: t.kind, text: t.text.clone(), at: pn_commands::versions::unix_now(), by: ui.done_for() });
        if self.notices.len() > 200 {
            self.notices.remove(0);
        }
        ui.toast(t);
    }
}

// ------------------------------------------------------------------ window, history, settings
impl Session {
    fn chosen(&self) -> Chosen {
        Chosen { sel: self.sel.to_vec(), sub: self.sub.to_vec(), held: self.held, follows: self.clip_follows() }
    }
    fn marks_begin(&mut self) {
        if self.before.0 == 0 {
            self.before = (self.app.engine.doc.position().1, self.chosen());
        }
    }
    /// Remembers the selection before and after every new step (G-10).
    fn marks_end(&mut self) {
        let (_, serial) = self.app.engine.doc.position();
        let now = self.chosen();
        if serial != self.before.0 {
            let was = std::mem::replace(&mut self.before, (serial, now.clone())).1;
            self.marks.entry(serial).or_insert_with(|| [was, now]);
            if self.marks.len() > 1000 {
                let mut k: Vec<u64> = self.marks.keys().copied().collect();
                k.sort_unstable();
                for old in &k[..500] {
                    self.marks.remove(old);
                }
            }
        } else {
            self.before.1 = now;
        }
    }
    /// The selection as it was before (or after) a step.
    pub fn select_as(&mut self, serial: u64, after: bool) {
        let Some(m) = self.marks.get(&serial) else { return };
        let Chosen { sel, sub, held, follows } = m[after as usize].clone();
        self.by_playhead = follows.then(|| sel.clone());
        self.sel.set(sel.iter().cloned());
        self.sel.lead = sel.last().cloned();
        self.sel.anchor = sel.first().cloned();
        self.sub.set(sub.iter().cloned());
        self.sub.lead = sub.last().cloned();
        self.held = held;
        self.prune();
        self.before = (self.app.engine.doc.position().1, self.chosen());
    }
    /// The user made an address the subject (G-07).
    pub fn choose(&mut self, addr: &str) {
        let o = self.subject_at(addr);
        // ("node:12/1" is the first node, whatever its id is: as it was written it would be a node that is not there, and gone in the next pass)
        let o = if matches!(o, Obj::Node(..)) { self.settle(o) } else { o };
        self.set_sub(o);
    }
    /// Show another state of the project while the pointer is on what stands for it (history, G-81): not while something is played. Call every frame.
    pub fn hover_state(&mut self, ui: &mut Ui, name: &str, p: ProjectRef) {
        if !self.over(name) {
            self.preview_state(ui, name, p);
        }
    }
    /// Show another state of the project in the viewer, also while it plays (a trim by playing). Call every frame.
    pub fn preview_state(&mut self, ui: &mut Ui, name: &str, p: ProjectRef) {
        self.preview_key = name.to_string();
        let same = self.playback().program().is_some_and(|x| Arc::ptr_eq(&x.project, &p));
        if self.preview.as_deref() == Some(name) && same {
            return;
        }
        let seq = p.active_sequence;
        self.playback().set_program(Some(Program { project: p, seq }));
        self.preview = Some(name.to_string());
        self.preview_of = name.to_string();
        ui.repaint();
    }
    /// Another project took the place of the one before (once).
    pub fn project_changed(&mut self) -> bool {
        // not its id: a copy has the same one, and saving under another name is no other project
        if self.f.opened == self.opened {
            return false;
        }
        self.opened = self.f.opened;
        self.sel.clear();
        self.sub.clear();
        self.held = false;
        self.paths.clear();
        self.source = Source::default();
        self.solo.clear();
        self.suggested = Default::default();
        self.back.clear();
        self.forward.clear();
        self.marks.clear();
        self.before = Default::default();
        self.app.engine.source.set_program(None);
        true
    }
    /// What the viewer keeps of the settings, and the other way round.
    pub fn sync_prefs(&mut self) {
        let v = (self.viewer.surround as u8, self.viewer.resolution as u8);
        if v != (self.prefs.surround, self.prefs.resolution) {
            let mut p = self.prefs.clone();
            (p.surround, p.resolution) = v;
            self.set_prefs(p);
        }
    }
    fn view_file(&self) -> std::path::PathBuf {
        pn_commands::versions::home(&self.f.p).join("view.json")
    }
    /// Where one was in a project, for the next time it is opened.
    /// The open timeline, as it is.
    pub fn put_aside(&self) -> Option<Aside> {
        let Some(seq) = self.seq().map(|q| q.id) else {
            // (a film that the Photo page does not show: as it was left)
            let seq = Some(self.f.p.active_sequence).filter(|i| *i != 0)?;
            let new = || Aside { seq, sel: Default::default(), sub: Default::default(), held: false, follows: None, t: self.f.t, tiles: Default::default() };
            return Some(self.aside.clone().filter(|a| a.seq == seq).unwrap_or_else(new));
        };
        Some(Aside { seq, sel: self.sel.clone(), sub: self.sub.clone(), held: self.held, follows: self.by_playhead.clone(), t: self.f.t, tiles: self.viewer.tiles })
    }
    /// The Photo page has no album yet: nothing of the film that is open is chosen there.
    pub fn leave_film(&mut self) {
        self.aside = self.put_aside();
        self.sel.clear();
        self.sub.clear();
        (self.held, self.by_playhead) = (false, None);
        self.begin_frame()
    }
    /// Another timeline is looked at, as it was left when it was before: no step, nothing to save. What plays stops.
    pub fn take_up(&mut self, seq: Id, was: Option<Aside>) -> Result<()> {
        // (0: none)
        self.app.engine.doc.look(seq)?;
        self.own_timeline(seq);
        self.own_change();
        let was = was.filter(|a| a.seq == seq);
        let t = was.as_ref().map_or(Time::ZERO, |a| a.t);
        self.app.engine.playback.set_sequence(seq);
        self.app.engine.playback.seek(t, false);
        // (an album begins with all of its photos)
        let first = if self.app.project().seq(seq).is_some_and(|q| q.album) { crate::viewer::state::Tiles::Lightbox } else { Default::default() };
        self.viewer.tiles = was.as_ref().map_or(first, |a| a.tiles);
        match was {
            Some(a) => (self.sel, self.sub, self.held, self.by_playhead) = (a.sel, a.sub, a.held, a.follows),
            None => {
                self.sel.clear();
                self.sub.clear();
                (self.held, self.by_playhead) = (false, None);
            }
        }
        self.last_t = t;
        self.begin_frame();
        Ok(())
    }
    pub fn keep_view(&self) {
        if !self.real || !self.open {
            return;
        }
        let v = json!({"page": self.page, "playhead": self.f.t, "timeline": self.tl, "viewer": self.viewer, "toggles": self.toggles, "overlays": self.overlays});
        self.files.write(self.view_file(), v.to_string().into_bytes());
    }
    pub fn restore_view(&mut self) {
        if !self.real {
            return;
        }
        let Ok(v) = std::fs::read_to_string(self.view_file()).map_err(drop).and_then(|s| serde_json::from_str::<Value>(&s).map_err(drop)) else { return };
        if let Ok(p) = serde_json::from_value(v["page"].clone()) {
            self.page = p;
        }
        if let Ok(t) = serde_json::from_value(v["timeline"].clone()) {
            self.tl = t;
        }
        if let Ok(t) = serde_json::from_value::<Time>(v["playhead"].clone()) {
            self.playback().seek(t, false);
        }
    }
}
