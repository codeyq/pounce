//! Immediate-mode core: `Ui` is handed to page code once per pass and rebuilds everything from application state.
pub mod a11y;
pub mod anim;
pub mod at_hand;
pub mod audit;
pub mod auto;
pub mod canvas;
pub mod command;
pub mod control;
pub mod dnd;
pub mod doer;
pub mod focus;
pub mod grammar;
pub mod headless;
pub mod id;
pub mod input;
pub mod interact;
pub mod keypoint;
pub mod layout;
pub mod persist;
pub mod pasteboard;
pub mod platform;
pub mod point;
pub mod popup;
pub mod select;
pub mod speak;
pub mod surface;
pub mod touch;
pub mod value;
pub mod window;
pub mod world;

pub use a11y::{Flags, Node, Role, Tree};
pub use anim::{Anim, Motion};
pub use at_hand::{AtHand, MOMENT};
pub use audit::{Contrast, Violation};
pub use canvas::{Axes, Nav, NavOpts, View};
pub use command::{CmdDef, CmdKind, CmdPhase, CmdState, Commands, DeviceKey, cmd};
pub use headless::Headless;
pub use id::{Caption, Id, IdKey};
pub use input::{DragPhase, Event, ImeEvent, Input, Key, Mods, MouseButton, Phase, Shortcut, TouchPhase};
pub use interact::{Response, Sense};
pub use layout::{Place, RectExt, Track, tracks};
pub use pasteboard::Plat;
pub use persist::Persist;
pub use platform::{Alert, Cursor, FrameOut, FrameStats, HeadlessPlatform, ImeState, MapAsk, MapPicture, OpenPanel, PanelChoice, Picked, Platform, SavePanel, Ticket, Waker};
pub use popup::{Demo, DemoBox, DemoKind, DemoPicture, PopupOpts, Side, Toast, ToastKind};
pub use surface::Surface;
pub use select::{ItemEvent, ItemOut, Items, ItemsMove, ItemsOpts, Selection};
pub use window::{Display, rate_for, WindowId, WindowKind, WindowOpts, WindowOut, WindowView};
pub use value::{EditPhase, NumFmt, Scale, fader_db, fader_pos, minus};

use crate::render::Painter;
use crate::text::KeyMap;
use crate::theme::{Theme, ThemeOpts};
use layout::{Dir, Region};
use pn_base::{Rect, Vec2, rect, vec2};
use std::any::{Any, TypeId};
use std::collections::HashMap;

/// User-level interface options.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct UiOpts {
    pub theme: ThemeOpts,
    /// Interface scale, 0.9 .. 1.5.
    pub scale: f32,
    /// How large letters are beside all else: 1 as they are designed. `scale` times this is how large they stand on the display (density, 8.3).
    pub letters: f32,
    /// None = follow the system.
    pub reduced_motion: Option<bool>,
    /// Increased contrast (8.1); None: as the system says.
    pub contrast: Option<bool>,
    /// Dark on light (2.19); None: as the system says.
    pub light: Option<bool>,
    /// Tab reaches every control. None = follow the system.
    pub full_keyboard: Option<bool>,
    /// Suppress tooltips (playback).
    pub quiet: bool,
}
impl Default for UiOpts {
    fn default() -> Self {
        UiOpts { theme: ThemeOpts::default(), scale: 1.0, letters: 1.0, reduced_motion: None, contrast: None, light: Some(false), full_keyboard: None, quiet: false }
    }
}

pub(crate) struct LayerRec {
    pub z: i32,
    /// Area that stops the pointer from reaching lower layers.
    pub block: Rect,
    pub modal: bool,
    pub popup: Id,
    pub win: WindowId,
    /// The grip of a splitter: handles at the edge of a panel keep their area (`Response::at_edge`).
    pub grip: bool,
    /// The card beside what is pointed at (`Ui::card_layer`).
    pub card: bool,
}
/// Everything that survives between passes.
pub(crate) struct Mem {
    states: HashMap<(Id, TypeId), Box<dyn Any>>,
    anims: KeyMap<u64, (Anim, u64)>,
    pub hits: Vec<interact::Hit>,
    pub hits_prev: Vec<interact::Hit>,
    pub layers: Vec<LayerRec>,
    pub layers_prev: Vec<LayerRec>,
    pub hot: Id,
    pub hot_layer: u16,
    pub scroll_target: Id,
    scroll_locked: bool,
    /// Modifiers when the scroll gesture began: its momentum is the same gesture.
    scroll_mods: Mods,
    pub zoom_target: Id,
    pub active: Option<interact::Active>,
    /// What was pulled when Esc was pressed and nobody took it: it hears so in this pass (the next one).
    pub cancelled: Id,
    pub cancelled_next: Id,
    pub focus: Id,
    pub focus_prev: Id,
    pub focus_visible: bool,
    /// Move focus at the end of the pass, once all focusables are known (true = backwards).
    pub focus_pending: Option<bool>,
    /// The pass in which a key step changed a value.
    pub nudged: u64,
    /// A text editor has focus: plain keys belong to it.
    pub text_focus: bool,
    text_focus_next: bool,
    /// The focused editor has an unfinished composition.
    pub composing: bool,
    pub focusables: Vec<focus::Focusable>,
    pub areas: Vec<focus::Area>,
    /// Those of the pass before.
    pub focusables_prev: Vec<focus::Focusable>,
    pub areas_prev: Vec<focus::Area>,
    /// What had the keyboard went away: the stops of Tab that there were, with what was in each, and which of them that was in.
    pub went: Option<(Vec<Vec<Id>>, usize)>,
    /// What had the keyboard in a group when it was left.
    pub roved: KeyMap<Id, Id>,
    /// The collection that has the keyboard, as long as it has the focus.
    pub list_keys: Id,
    /// The value or edge that has the keyboard, as long as it has the focus.
    pub value_keys: Id,
    /// What takes the verbs itself, as long as it has the focus.
    pub verb_keys: Id,
    /// Where the subject was drawn in this pass.
    pub subject_at: Option<Rect>,
    /// What the keyboard has just come to by a key and has not been built since.
    pub moved_to: Id,
    /// What has the keyboard is a part of this parameter.
    pub part: Option<String>,
    /// … of the pass before.
    pub part_was: Option<String>,
    /// What Space or Return has pressed in this pass.
    pub pressed_by_key: Id,
    focus_claimed: bool,
    focus_seen: bool,
    pub popups: Vec<popup::PopupRec>,
    /// What the menu that is drawn next is called.
    pub menu_name: Option<String>,
    /// The popup that Esc closed in this pass.
    pub escaped: Id,
    pub escaped_next: Id,
    /// How many were opened; the field that Esc ends in this pass, and the opening that it closes then.
    pub popup_no: u64,
    pub esc_field: Id,
    pub esc_closes: u64,
    pub tip: popup::TipState,
    pub toasts: Vec<popup::ToastRec>,
    pub toast_anchor: Option<Rect>,
    pub dnd: Option<dnd::Dnd>,
    /// Where the dot on the curve of the row that is looked at is, 0..1.
    pub run: Option<f32>,
    /// What an open menu has lit, and the frame in which it had.
    pub lit: (u64, String),
    /// The item of an open menu that a lesson points at, and the item that it lies in.
    pub shown: Option<String>,
    pub shown_in: String,
    pub cmd: command::CmdRun,
    /// Plates drawn at the pointer in this pass: nothing else covers them.
    pub plate: Option<Rect>,
    /// The drag that is going on changes nothing, for the reason that stands at the pointer: no plate says a value.
    pub drag_refused: bool,
    pub subject: String,
    /// The subject only follows the playhead.
    pub follows: bool,
    pub verbs_go_up: bool,
    pub part_is_lit: bool,
    pub no_addresses: bool,
    /// Address of the parameter that is being drawn (hash): what is typed into its numbers is for it alone.
    pub param: u64,
    /// Field that takes only some values and is being typed into, in the last pass; what fields say below themselves in this pass.
    pub typing: Id,
    pub typing_rect: Rect,
    pub typing_name: String,
    /// The parameter it is for (hash and address) and the popovers it is in.
    pub typing_for: (u64, String, Vec<popup::PopupRec>),
    /// A field that is left with a refused text, until it is drawn; the text that can be typed again; where the caret goes to the end.
    pub leave: Option<Id>,
    pub given: Option<crate::widgets::typed::Given>,
    pub given_no: u64,
    pub caret_end: Id,
    /// A field that opened again comes into view and stays there, up to this pass.
    pub show_field: (Id, u64),
    /// What a field said below itself last.
    pub why: String,
    /// Who does what, and what came of the gestures of agents.
    pub doer: doer::Doer,
    pub touch: touch::Touch,
    pub typing_was: Id,
    /// The field is for a message and empty: nothing is being written for anything.
    pub typing_message: bool,
    pub letters: at_hand::Letters,
    /// An open field is asked to settle without an event (`Ui::settle_first`): 1 asked, 2 it settles in this pass, 3 it would not.
    pub settling: u8,
    /// The field that is typed into was refused.
    pub refused: bool,
    /// Commands that protect the person's work, and the controls of the last pass that run one of them.
    pub safe: Vec<&'static str>,
    pub safe_hits: Vec<Id>,
    pub notes: Vec<crate::widgets::typed::Note>,
    /// A right press is being carried out: widgets say what they are.
    pub asked: bool,
    /// Parameters that are drawn now go with the pointer.
    pub fleeting: bool,
    pub ask: control::Ask,
    pub point: point::Point,
    /// Pass in which a popover was opened last.
    pub opened_in: u64,
    /// What was typed and taken over last, and what a command would not take.
    pub taken: Option<crate::widgets::typed::Taken>,
    pub reopen: Option<crate::widgets::typed::Taken>,
    /// Buttons whose press was not carried out, because what is typed was refused.
    pub unpressed: [bool; 3],
    /// Parameters of this pass in reading order.
    pub params: Vec<crate::widgets::ParamReg>,
    pub cols: Vec<crate::widgets::ColsRec>,
    pub grid: Option<crate::widgets::RowGrid>,
    /// Parameter whose number opens for typing when it is built, and whether with its last component (Tab while typing).
    pub type_into: Option<(String, bool)>,
    /// Parameter whose text is chosen when its row is built, and the field that takes it.
    pub text_into: Option<String>,
    pub text_of: Id,
    /// … a choice opens its list, a switch is switched too: it was asked to open, and Tab only goes there.
    pub type_opens: bool,
    /// A list that opens when its control is drawn: its control, and where the arrow that opened it goes.
    pub open_list: Option<(Id, i32)>,
    /// The name of a list was pressed (twice): the list in this area has the keyboard (opens).
    pub named_list: Option<(Rect, bool)>,
    /// The subject is a parameter (the application says so): the verbs of objects are not for the list it is in.
    pub subject_param: bool,
    /// What kind of parameter it is, and the pass in which it was drawn.
    pub subject_kind: Option<(u64, crate::widgets::ParamKind)>,
    /// Which of the numbers of the subject was pressed, or would be stepped by `[` and `]`: (its address, the component).
    pub subject_num: Option<(String, usize)>,
    /// Passes that a value waits to come into view before it opens.
    pub type_waits: u8,
    pub marked: Vec<Id>,
    pub marked_prev: Vec<Id>,
    pub hint: String,
    pub hint_next: String,
    /// Answer to a command, until when it stays, the frame it was given in.
    pub said: Option<(String, f64, u64)>,
    pub answering: u32,
    /// A drag wants scroll areas under the pointer to scroll (this pass / previous pass).
    pub autoscroll: bool,
    /// Rect the enclosing scroll area should show.
    pub reveal: Option<Rect>,
    /// What is to come into view where it is told of; a row of a list by the end of the list's path.
    pub brought: Id,
    pub brought_row: Option<(String, usize)>,
    /// What the row or card that is being painted is, for its node.
    pub item_addr: Option<String>,
    /// Controls that act on the first click into an inactive window.
    pub first_click: Vec<(WindowId, Rect)>,
    /// Further windows.
    pub windows: Vec<window::WinRec>,
    /// The previous frame was animating.
    moving: bool,
    pub autoscroll_prev: bool,
    msgs: Vec<Box<dyn Any>>,
    /// The text being edited, for a node of its own when its widget makes none.
    pub editing: Option<Node>,
    pub nodes: Vec<Node>,
    pub node_paths: HashMap<String, u32>,
    pub tree: Tree,
    /// The pointer by keys, while it is on; a button that it held, to be let go.
    pub keypoint: Option<keypoint::KeyPointer>,
    pub keypoint_up: bool,
}

impl Mem {
    pub(crate) fn new() -> Mem {
        Mem {
            states: HashMap::new(),
            anims: Default::default(),
            hits: vec![],
            hits_prev: vec![],
            layers: vec![],
            layers_prev: vec![],
            hot: Id::NONE,
            hot_layer: 0,
            scroll_target: Id::NONE,
            scroll_locked: false,
            scroll_mods: Mods::NONE,
            zoom_target: Id::NONE,
            active: None,
            cancelled: Id::NONE,
            cancelled_next: Id::NONE,
            focus: Id::NONE,
            focus_prev: Id::NONE,
            focus_visible: false,
            focus_pending: None,
            nudged: u64::MAX,
            text_focus: false,
            text_focus_next: false,
            composing: false,
            focusables: vec![],
            focusables_prev: vec![],
            areas_prev: vec![],
            went: None,
            areas: vec![],
            roved: Default::default(),
            list_keys: Id::NONE,
            value_keys: Id::NONE,
            verb_keys: Id::NONE,
            subject_at: None,
            moved_to: Id::NONE,
            part: None,
            part_was: None,
            pressed_by_key: Id::NONE,
            focus_claimed: false,
            focus_seen: false,
            popups: vec![],
            menu_name: None,
            escaped: Id::NONE,
            escaped_next: Id::NONE,
            popup_no: 0,
            esc_field: Id::NONE,
            esc_closes: 0,
            tip: Default::default(),
            toasts: vec![],
            toast_anchor: None,
            dnd: None,
            run: None,
            lit: Default::default(),
            shown: None,
            shown_in: String::new(),
            cmd: Default::default(),
            plate: None,
            drag_refused: false,
            subject: String::new(),
            follows: false,
            verbs_go_up: false,
            part_is_lit: false,
            no_addresses: false,
            param: 0,
            typing: Id::NONE,
            typing_rect: Rect::default(),
            typing_name: String::new(),
            typing_for: Default::default(),
            leave: None,
            given: None,
            given_no: 0,
            caret_end: Id::NONE,
            show_field: (Id::NONE, 0),
            why: String::new(),
            doer: Default::default(),
            touch: Default::default(),
            typing_was: Id::NONE,
            typing_message: false,
            letters: Default::default(),
            settling: 0,
            refused: false,
            safe: vec![],
            safe_hits: vec![],
            notes: vec![],
            asked: false,
            fleeting: false,
            ask: Default::default(),
            keypoint: None,
            keypoint_up: false,
            point: Default::default(),
            opened_in: 0,
            taken: None,
            reopen: None,
            unpressed: [false; 3],
            params: vec![],
            cols: vec![],
            grid: None,
            type_into: None,
            text_into: None,
            text_of: Id::NONE,
            type_opens: false,
            open_list: None,
            named_list: None,
            subject_param: false,
            subject_kind: None,
            subject_num: None,
            type_waits: 0,
            marked: vec![],
            marked_prev: vec![],
            hint: String::new(),
            hint_next: String::new(),
            said: None,
            answering: 0,
            autoscroll: false,
            reveal: None,
            brought: Id::NONE,
            brought_row: None,
            item_addr: None,
            first_click: vec![],
            windows: vec![],
            moving: false,
            autoscroll_prev: false,
            msgs: vec![],
            editing: None,
            nodes: vec![],
            node_paths: HashMap::new(),
            tree: Tree::default(),
        }
    }
}

/// The user chose a subject: its address.
#[derive(Clone, Debug, PartialEq)]
pub struct Subject(pub String);

/// The UI context.
pub struct Ui {
    /// What commands do, shown in their tooltips.
    pub demos: Option<fn(&str) -> Option<&'static Demo>>,
    /// The command at the end of every menu that a right press opens; none: "".
    pub menu_end: &'static str,
    /// Painting. Coordinates are points.
    pub draw: Painter,
    pub input: Input,
    pub theme: &'static Theme,
    /// That of the window, whatever is being drawn: what floats wears it.
    pub(crate) look: &'static Theme,
    /// The platform; its pasteboard takes no secret of the window from any hand but the person's (`pasteboard`).
    pub plat: Plat,
    pub out: FrameOut,
    /// Saved interface state (splitters, columns, workspaces).
    pub persist: Persist,
    pub opts: UiOpts,
    /// Command registry and keymap.
    pub cmds: Commands,
    /// Timing of recent frames (0 in headless mode).
    pub stats: FrameStats,
    pub(crate) m: Mem,
    /// What lies under the world that is built (`world`).
    pub(crate) world: world::Below,
    size: Vec2,
    backing: f32,
    p3: bool,
    ids: Vec<Id>,
    path: String,
    path_lens: Vec<usize>,
    dup: KeyMap<u64, u32>,
    layer_stack: Vec<u16>,
    regions: Vec<Region>,
    reasons: Vec<String>,
    panels: Vec<Id>,
    areas: Vec<u16>,
    relayout: bool,
    /// Window being built.
    win: WindowId,
    first_pass: bool,
    frame_no: u64,
    pass_no: u64,
    pub(crate) record: bool,
    default_gap: f32,
    surface: Surface,
    surfaces: Vec<Surface>,
    /// Widgets being built are shown hovered (1), pressed (2) or focused (4).
    pub(crate) forced: u8,
}

/// Painter/hit z of the overlay of a layer (focus rings, ghosts).
pub(crate) const OVERLAY: i32 = 1;
pub(crate) const Z_POPUP: i32 = 100;
pub(crate) const Z_MODAL: i32 = 1000;
pub(crate) const Z_PALETTE: i32 = 2000;
/// The card beside what is pointed at, while it has the keyboard.
pub(crate) const Z_CARD: i32 = 3000;
pub(crate) const Z_TOAST: i32 = 5000;
pub(crate) const Z_TIP: i32 = 6000;
pub(crate) const Z_GHOST: i32 = 5500;

impl Ui {
    pub fn new(plat: Box<dyn Platform>) -> Ui {
        let mut cmds = Commands::default();
        cmds.register(grammar::CMDS);
        Ui {
            demos: None,
            menu_end: "",
            draw: Painter::new(),
            input: Input::default(),
            theme: Theme::get(ThemeOpts::default()),
            look: Theme::get(ThemeOpts::default()),
            plat: Plat::new(plat),
            out: FrameOut::default(),
            persist: Persist::default(),
            opts: UiOpts::default(),
            cmds,
            stats: FrameStats::default(),
            m: Mem::new(),
            world: Default::default(),
            size: vec2(1180.0, 720.0),
            backing: 2.0,
            p3: false,
            ids: vec![],
            path: String::new(),
            path_lens: vec![],
            dup: Default::default(),
            layer_stack: vec![],
            regions: vec![],
            reasons: vec![],
            panels: vec![],
            areas: vec![],
            relayout: false,
            win: WindowId::MAIN,
            first_pass: false,
            frame_no: 0,
            pass_no: 0,
            record: false,
            default_gap: 6.0,
            surface: Surface::new(Theme::get(ThemeOpts::default()), Theme::get(ThemeOpts::default()).bg_panel),
            surfaces: vec![],
            forced: 0,
        }
    }
    // ---------------------------------------------------------------- frame driver (called by the shell and Headless)
    /// Window size in points, backing scale and whether the target is Display P3.
    pub fn set_viewport(&mut self, size: Vec2, backing: f32, p3: bool) {
        let s = self.opts.scale.clamp(0.5, 3.0);
        self.size = vec2(size.x / s, size.y / s);
        self.backing = backing;
        self.p3 = p3;
    }
    /// Run as many passes as the events need; the painter holds the last one.
    pub fn frame(&mut self, events: Vec<Event>, dt: f32, f: &mut dyn FnMut(&mut Ui)) {
        self.frame_no += 1;
        self.change_world();
        self.input.time += dt as f64;
        // After a pause an animation starts with this frame, it has not been running since the last one.
        let dt = if self.m.moving { dt } else { dt.min(1.0 / 60.0) };
        self.plat.poll();
        let contrast = self.increased_contrast();
        let light = self.light();
        let look = Theme::get(ThemeOpts { inactive: self.opts.theme.inactive || !self.input.window_focused, contrast, light, ..self.opts.theme });
        if !std::ptr::eq(look, self.look) {
            self.surfaces.clear();
        }
        (self.look, self.theme) = (look, look);
        self.plat.set_light(light);
        self.out = FrameOut::default();
        let s = self.opts.scale.clamp(0.5, 3.0);
        if let Some(up) = self.m.ask.step.take() {
            // (once it has the keyboard: whose verb it is is known then)
            self.settle_pass(f);
            self.step_now(up);
        }
        let events = self.touched(events);
        let events = self.asked_by_key(events, s);
        let events = self.keyed_pointer(events, s);
        let events = self.one_pointer(events);
        // One discrete event per pass; continuous events are merged. Nobody's events share a pass with somebody else's.
        let mut batches: Vec<(u32, Vec<Event>)> = vec![(0, vec![])];
        let mut by = 0;
        for e in events {
            if let Event::By(n) = e {
                by = n;
                match batches.last_mut() {
                    _ if n == 0 => {}
                    Some(b) if b.1.is_empty() => b.0 = n,
                    _ => batches.push((n, vec![])),
                }
                continue;
            }
            let e = scale_event(e, 1.0 / s);
            match batches.last_mut() {
                Some((b, last)) if *b == by && !last.iter().any(Event::discrete) => last.push(e),
                _ => batches.push((by, vec![e])),
            }
        }
        let n = batches.len();
        for (i, (by, mut b)) in batches.into_iter().enumerate() {
            if by == 0 {
                self.point_events(&mut b);
                self.point_settles(f);
                self.hand_ends(&mut b, f);
                self.letters_left(&mut b)
            }
            self.done_by(by, &b, f);
            self.settle(&mut b, f);
            self.pass(b, if i == 0 { dt } else { 0.0 }, i == 0, i + 1 == n, f);
        }
        // Settle: new popups, focus moves and hover changes are visible in the frame that caused them.
        let mut k = 0;
        while self.relayout && k < 4 {
            self.pass(vec![], 0.0, false, true, f);
            k += 1;
        }
        if self.relayout {
            self.out.repaint = true;
        }
        self.touch_waits();
        self.point_waits();
        self.m.moving = self.out.repaint;
        self.close_windows();
    }
    /// A pass that only lets an open field settle.
    pub(crate) fn settle_pass(&mut self, f: &mut dyn FnMut(&mut Ui)) {
        self.pass(vec![], 0.0, false, false, f);
    }
    fn pass(&mut self, events: Vec<Event>, dt: f32, first: bool, record: bool, f: &mut dyn FnMut(&mut Ui)) {
        self.pass_no += 1;
        self.relayout = false;
        self.surface = self.surface_of(self.theme.bg_panel);
        self.input.begin_pass();
        self.input.dt = dt;
        self.first_pass = first;
        for e in events {
            self.input.apply(e);
        }
        if self.m.doer.taking && (self.m.dnd.is_some() || self.m.active.is_some_and(|a| a.dragging)) {
            self.input.key = Some(input::KeyEvent { key: Key::Escape, mods: Mods::NONE, repeat: false });
        }
        self.listen();
        self.begin_point();
        self.input.pointer = (self.input.mouse, self.input.inside);
        std::mem::swap(&mut self.m.hits, &mut self.m.hits_prev);
        std::mem::swap(&mut self.m.layers, &mut self.m.layers_prev);
        self.m.hits.clear();
        self.m.layers.clear();
        std::mem::swap(&mut self.m.focusables, &mut self.m.focusables_prev);
        std::mem::swap(&mut self.m.areas, &mut self.m.areas_prev);
        self.m.focusables.clear();
        self.m.subject_at = None;
        self.m.areas.clear();
        self.m.part_was = self.m.part.take();
        self.m.pressed_by_key = Id::NONE;
        self.areas.clear();
        self.m.nodes.clear();
        self.m.editing = None;
        self.m.params.clear();
        self.m.node_paths.clear();
        std::mem::swap(&mut self.m.marked, &mut self.m.marked_prev);
        self.m.marked.clear();
        self.m.focus_claimed = false;
        self.m.focus_seen = false;
        self.m.typing_was = std::mem::replace(&mut self.m.typing, Id::NONE);
        self.m.settling = match self.m.settling {
            _ if self.m.typing_was.is_none() => 0,
            1 => {
                self.m.focus = Id::NONE;
                2
            }
            2 => 3,
            _ => 0,
        };
        self.m.safe_hits.clear();
        self.m.notes.clear();
        self.m.autoscroll_prev = std::mem::take(&mut self.m.autoscroll);
        self.m.text_focus = std::mem::take(&mut self.m.text_focus_next);
        self.m.composing &= self.m.text_focus;
        self.out.cursor = Cursor::Arrow;
        self.out.ime = None;
        self.out.capture = false;
        self.out.accept_files = false;
        self.m.first_click.clear();
        self.out.repaint = false;
        self.out.repaint_after = None;
        let scale = self.backing * self.opts.scale.clamp(0.5, 3.0);
        self.draw.text.set_letters(self.opts.letters);
        self.draw.begin(self.size, scale, self.p3, first);
        self.draw.enabled = record;
        self.ids.clear();
        self.ids.push(Id(0x9e37_79b9));
        self.path.clear();
        self.path_lens.clear();
        self.dup.clear();
        self.layer_stack.clear();
        self.regions.clear();
        self.reasons.clear();
        self.panels.clear();
        let full = rect(0.0, 0.0, self.size.x, self.size.y);
        self.m.layers.push(LayerRec { z: 0, block: full, modal: false, popup: Id::NONE, win: WindowId::MAIN, grip: false, card: false });
        self.layer_stack.push(0);
        self.regions.push(Region::new(full, Dir::Col, self.default_gap));
        self.begin_interact();
        self.begin_card();
        self.begin_popups();
        self.begin_answers();
        self.begin_commands();
        self.point_into(WindowId::MAIN);
        f(self);
        self.end_card();
        self.end_commands();
        self.end_cols();
        self.end_overlays();
        (self.input.mouse, self.input.inside) = self.input.pointer;
        self.end_interact();
        self.end_doing();
        if self.m.hint != self.m.hint_next {
            self.m.hint = std::mem::take(&mut self.m.hint_next);
            self.relayout = true;
        }
        self.m.hint_next.clear();
        if self.m.marked != self.m.marked_prev {
            self.relayout = true;
        }
        self.draw.finish();
        self.finish_windows();
        self.end_editing();
        self.letters_end();
        self.plat.next_pass(self.record);
        self.m.tree = Tree { nodes: std::mem::take(&mut self.m.nodes) };
        self.m.tree.name_lists();
        if self.frame_no.is_multiple_of(64) && first {
            let old = self.frame_no.saturating_sub(8);
            self.m.anims.retain(|_, a| a.1 >= old);
            if self.m.states.len() > 50_000 {
                self.m.states.clear();
            }
        }
    }
    // ---------------------------------------------------------------- basics
    /// Window size in points.
    pub fn size(&self) -> Vec2 {
        self.size
    }
    pub fn screen(&self) -> Rect {
        rect(0.0, 0.0, self.size.x, self.size.y)
    }
    /// Seconds since start.
    pub fn time(&self) -> f64 {
        self.input.time
    }
    pub fn dt(&self) -> f32 {
        self.input.dt
    }
    pub fn frame_no(&self) -> u64 {
        self.frame_no
    }
    /// Draw another frame as soon as possible.
    pub fn repaint(&mut self) {
        self.out.repaint = true
    }
    pub fn repaint_after(&mut self, secs: f32) {
        self.out.repaint_after = Some(self.out.repaint_after.map_or(secs, |s| s.min(secs)))
    }
    /// Run another pass before anything is shown (after changing state that earlier widgets already used).
    pub fn relayout(&mut self) {
        self.relayout = true
    }
    /// The window is dark on light.
    pub fn light(&self) -> bool {
        self.opts.light.unwrap_or_else(|| self.plat.light())
    }
    pub fn increased_contrast(&self) -> bool {
        self.opts.theme.contrast || self.opts.contrast.unwrap_or_else(|| self.plat.increased_contrast())
    }
    pub fn reduced_motion(&self) -> bool {
        self.opts.reduced_motion.unwrap_or_else(|| self.plat.reduced_motion())
    }
    /// Show a different shape while the pointer is over the current widget.
    pub fn cursor(&mut self, c: Cursor) {
        self.out.cursor = c
    }
    pub fn waker(&self) -> Waker {
        self.plat.waker()
    }
    /// Empty part of the window's title bar: dragging moves the window, a double click performs the system action. Call it before the
    /// controls that lie on it.
    pub fn title_bar(&mut self, r: Rect) {
        let id = self.make_id("titlebar");
        let o = self.interact(r, id, Sense::CLICK);
        if o.pressed {
            if o.clicks == 2 {
                self.out.title_action = true;
            } else {
                self.out.drag_window = true;
            }
        }
    }
    /// The control in this rect acts on the first click into an inactive window (page switcher, play button).
    pub fn accept_first_click(&mut self, r: Rect) {
        self.m.first_click.push((self.win, r));
    }

    // ---------------------------------------------------------------- ids and scopes
    /// Id for a widget in the current scope. Repeated keys get distinct ids in order of appearance.
    pub fn make_id(&mut self, key: impl IdKey) -> Id {
        let id = self.id_of(key);
        let n = self.dup.entry(id.0).or_insert(0);
        *n += 1;
        if *n > 1 { id.child(*n) } else { id }
    }
    /// Id for a key without reserving it.
    pub fn id_of(&self, key: impl IdKey) -> Id {
        self.ids.last().unwrap().child(key)
    }
    /// Everything inside gets ids and automation paths below `key`.
    pub fn scope<R>(&mut self, key: impl IdKey, f: impl FnOnce(&mut Ui) -> R) -> R {
        self.push_scope(key);
        let r = f(self);
        self.pop_scope();
        r
    }
    pub fn push_scope(&mut self, key: impl IdKey) -> Id {
        let id = self.id_of_ref(&key);
        self.ids.push(id);
        self.path_lens.push(self.path.len());
        if !self.path.is_empty() {
            self.path.push('/');
        }
        key.write_seg(&mut self.path);
        id
    }
    fn id_of_ref(&self, key: &impl IdKey) -> Id {
        Id(key.id_hash(self.ids.last().unwrap().0))
    }
    /// Scope of a widget that already has an id.
    pub fn push_scope_id(&mut self, id: Id, key: impl IdKey) {
        self.ids.push(id);
        self.path_lens.push(self.path.len());
        if !self.path.is_empty() {
            self.path.push('/');
        }
        key.write_seg(&mut self.path);
    }
    pub fn pop_scope(&mut self) {
        self.ids.pop();
        if let Some(n) = self.path_lens.pop() {
            self.path.truncate(n);
        }
    }
    /// Current automation path.
    pub fn path(&self) -> &str {
        &self.path
    }
    /// With a reason, widgets inside are greyed out, do not react and explain why in their tooltips. None = enabled.
    pub fn unavailable<R>(&mut self, reason: Option<&str>, f: impl FnOnce(&mut Ui) -> R) -> R {
        if let Some(r) = reason {
            self.reasons.push(r.into());
        }
        let r = f(self);
        if reason.is_some() {
            self.reasons.pop();
        }
        r
    }
    pub fn push_reason(&mut self, r: &str) {
        self.reasons.push(r.into())
    }
    pub fn pop_reason(&mut self) {
        self.reasons.pop();
    }
    /// Show the widgets inside as hovered (1), pressed (2) and focused (4) without input: galleries, documentation, tests.
    #[doc(hidden)]
    pub fn forced<R>(&mut self, state: u8, f: impl FnOnce(&mut Ui) -> R) -> R {
        let old = std::mem::replace(&mut self.forced, state);
        let r = f(self);
        self.forced = old;
        r
    }
    pub fn is_enabled(&self) -> bool {
        self.reasons.is_empty()
    }
    /// Why the widgets being built are disabled.
    pub fn unavailable_reason(&self) -> Option<&str> {
        self.reasons.last().map(String::as_str)
    }

    // ---------------------------------------------------------------- state
    /// Per-widget state kept between frames.
    pub fn state<T: Default + 'static>(&mut self, id: Id) -> &mut T {
        self.m.states.entry((id, TypeId::of::<T>())).or_insert_with(|| Box::new(T::default())).downcast_mut().unwrap()
    }
    pub fn state_ref<T: 'static>(&self, id: Id) -> Option<&T> {
        self.m.states.get(&(id, TypeId::of::<T>()))?.downcast_ref()
    }
    /// Borrow state together with the ui.
    pub fn with_state<T: Default + 'static, R>(&mut self, id: Id, f: impl FnOnce(&mut Ui, &mut T) -> R) -> R {
        let k = (id, TypeId::of::<T>());
        let mut b = self.m.states.remove(&k).unwrap_or_else(|| Box::new(T::default()));
        let r = f(self, b.downcast_mut().unwrap());
        self.m.states.insert(k, b);
        r
    }
    pub fn remove_state<T: 'static>(&mut self, id: Id) -> Option<T> {
        self.m.states.remove(&(id, TypeId::of::<T>()))?.downcast().ok().map(|b| *b)
    }
    /// Queue a message for the application (deferred command).
    pub fn post<T: 'static>(&mut self, msg: T) {
        self.m.msgs.push(Box::new(msg));
        self.out.repaint = true;
    }
    /// Take all queued messages of a type, in order.
    pub fn drain<T: 'static>(&mut self) -> Vec<T> {
        let mut out = vec![];
        let mut rest = vec![];
        for m in std::mem::take(&mut self.m.msgs) {
            match m.downcast::<T>() {
                Ok(v) => out.push(*v),
                Err(m) => rest.push(m),
            }
        }
        self.m.msgs = rest;
        out
    }

    // ---------------------------------------------------------------- animation
    /// Animated value of `id` moving towards `target`. Starts at the target.
    pub fn animate(&mut self, id: Id, target: f32, m: Motion) -> f32 {
        self.animate_from(id, target, target, m)
    }
    /// Like `animate` with an explicit start value for the first frame.
    pub fn animate_from(&mut self, id: Id, start: f32, target: f32, m: Motion) -> f32 {
        let (dt, frame, still) = (self.input.dt, self.frame_no, self.reduced_motion());
        let e = self.m.anims.entry(id.0).or_insert_with(|| (Anim::at(start), frame));
        e.1 = frame;
        let moving = e.0.step(target, if still && m != crate::theme::M_OUT { Motion::Instant } else { m }, dt);
        let v = e.0.v;
        if moving {
            self.out.repaint = true;
        }
        v
    }
    /// 0..1 hover amount: instant in, 80 ms out.
    pub fn hover(&mut self, id: Id, on: bool) -> f32 {
        let k = id.child("hover");
        if on {
            let f = self.frame_no;
            let e = self.m.anims.entry(k.0).or_insert_with(|| (Anim::at(1.0), f));
            *e = (Anim::at(1.0), f);
            return 1.0;
        }
        if !self.m.anims.contains_key(&k.0) {
            return 0.0;
        }
        self.animate(k, 0.0, crate::theme::M_OUT)
    }

    // ---------------------------------------------------------------- layout
    /// Space left in the current flow.
    pub fn avail(&self) -> Rect {
        self.regions.last().unwrap().remaining()
    }
    /// Area of the current flow.
    pub fn area(&self) -> Rect {
        self.regions.last().unwrap().area
    }
    /// Bottom-right extent used so far in the current flow.
    pub fn used(&self) -> Vec2 {
        let u = self.regions.last().unwrap().used;
        vec2(u.0, u.1)
    }
    pub fn gap(&mut self, g: f32) {
        self.regions.last_mut().unwrap().gap = g
    }
    pub fn space(&mut self, d: f32) {
        self.regions.last_mut().unwrap().space(d)
    }
    /// Reserve a rect in the current flow.
    pub fn alloc(&mut self, w: f32, h: f32) -> Rect {
        self.regions.last_mut().unwrap().alloc(w, h)
    }
    /// Full-width strip in a column, remaining width in a row.
    pub fn alloc_fill(&mut self, h: f32) -> Rect {
        let w = self.avail().w;
        self.alloc(w, h)
    }
    /// Resolve a widget placement given its natural size.
    pub fn place(&mut self, p: Place, w: f32, h: f32) -> Rect {
        match p {
            Place::Auto => {
                let w = if self.regions.last().unwrap().dir == Dir::Col { w.min(self.avail().w.max(0.0)) } else { w };
                self.alloc(w, h)
            }
            Place::Fill => self.alloc_fill(h),
            Place::W(x) => self.alloc(x, h),
            Place::At(r) => r,
        }
    }
    fn region<R>(&mut self, area: Rect, dir: Dir, gap: f32, f: impl FnOnce(&mut Ui) -> R) -> (R, Vec2) {
        self.regions.push(Region::new(area, dir, gap));
        let r = f(self);
        let g = self.regions.pop().unwrap();
        (r, vec2(g.used.0, g.used.1))
    }
    /// Column flow inside an explicit rect. Returns the result and the bottom-right extent used.
    pub fn column<R>(&mut self, area: Rect, f: impl FnOnce(&mut Ui) -> R) -> (R, Vec2) {
        let g = self.default_gap;
        self.region(area, Dir::Col, g, f)
    }
    /// Row flow inside an explicit rect; widgets are centered vertically.
    pub fn row_in<R>(&mut self, area: Rect, f: impl FnOnce(&mut Ui) -> R) -> R {
        let g = self.default_gap;
        self.region(area, Dir::Row, g, f).0
    }
    /// Row flow from the right edge of an explicit rect.
    pub fn row_right_in<R>(&mut self, area: Rect, f: impl FnOnce(&mut Ui) -> R) -> R {
        let g = self.default_gap;
        self.region(area, Dir::RowRev, g, f).0
    }
    /// Row of height `h` in the current column.
    pub fn row<R>(&mut self, h: f32, f: impl FnOnce(&mut Ui) -> R) -> R {
        let r = self.alloc_fill(h);
        self.row_in(r, f)
    }
    /// Inside a row: lay out from the right end; what was used is no longer available to the rest of the row.
    pub fn right<R>(&mut self, f: impl FnOnce(&mut Ui) -> R) -> R {
        let a = self.avail();
        let g = self.default_gap;
        self.regions.push(Region::new(a, Dir::RowRev, g));
        let r = f(self);
        let inner = self.regions.pop().unwrap();
        let out = self.regions.last_mut().unwrap();
        if inner.count > 0 {
            out.area.w = (inner.x - out.area.x).max(0.0);
        }
        r
    }
    /// Columns of a row: `f(ui, i)` runs in column i.
    pub fn columns(&mut self, h: f32, gap: f32, t: &[Track], mut f: impl FnMut(&mut Ui, usize)) {
        let r = self.alloc_fill(h);
        for (i, c) in r.cols(gap, t).into_iter().enumerate() {
            self.column(c, |ui| f(ui, i));
        }
    }
    /// Clip drawing and interaction to a rect.
    pub fn clip<R>(&mut self, r: Rect, f: impl FnOnce(&mut Ui) -> R) -> R {
        self.draw.push_clip(r);
        let o = f(self);
        self.draw.pop_clip();
        o
    }
    pub fn clip_rounded<R>(&mut self, r: Rect, radius: f32, f: impl FnOnce(&mut Ui) -> R) -> R {
        self.draw.push_clip_rounded(r, radius);
        let o = f(self);
        self.draw.pop_clip();
        o
    }
    /// Draw above everything else in the current layer, not clipped by panels.
    pub fn overlay<R>(&mut self, f: impl FnOnce(&mut Ui) -> R) -> R {
        let z = self.layer_z() + OVERLAY;
        let old = self.draw.push_layer(z);
        let r = f(self);
        self.draw.pop_layer(old);
        r
    }
    pub(crate) fn layer_z(&self) -> i32 {
        self.m.layers[*self.layer_stack.last().unwrap() as usize].z
    }
    pub(crate) fn cur_layer(&self) -> u16 {
        *self.layer_stack.last().unwrap()
    }
    /// Run `f` in a new layer above lower z. `block` stops the pointer; `modal` blocks the whole window.
    pub(crate) fn layer<R>(&mut self, z: i32, block: Rect, modal: bool, popup: Id, f: impl FnOnce(&mut Ui) -> R) -> R {
        let idx = self.m.layers.len() as u16;
        self.m.layers.push(LayerRec { z, block, modal, popup, win: self.win, grip: false, card: false });
        self.layer_stack.push(idx);
        let old = self.draw.push_layer(z);
        let full = self.screen();
        let g = self.default_gap;
        self.regions.push(Region::new(full, Dir::Col, g));
        let dis = std::mem::take(&mut self.reasons);
        let theme = std::mem::replace(&mut self.theme, self.look);
        let r = self.on_surface(self.theme.bg_popover, f);
        self.theme = theme;
        self.reasons = dis;
        self.regions.pop();
        self.draw.pop_layer(old);
        self.layer_stack.pop();
        r
    }

    /// The grip of a splitter: it lies above the panes it separates.
    pub(crate) fn grip<R>(&mut self, hit: Rect, f: impl FnOnce(&mut Ui) -> R) -> R {
        let (z, i) = (self.layer_z() + 2, self.m.layers.len());
        let r = self.layer(z, hit, false, Id::NONE, f);
        self.m.layers[i].grip = true;
        r
    }

    // ---------------------------------------------------------------- subject (G-07)
    /// Address of the subject when it is a parameter ("clip:12.opacity"). The application sets it when its own subject changes.
    pub fn subject(&self) -> &str {
        &self.m.subject
    }
    pub fn set_subject(&mut self, addr: &str) {
        if self.m.subject != addr {
            self.m.subject = addr.into();
            self.relayout = true;
        }
    }
    /// The subject is a parameter: the verbs of objects are its, not those of the list that holds its object.
    pub fn set_subject_param(&mut self, on: bool) {
        self.m.subject_param = on;
    }
    /// The kind of the parameter that is the subject, when it is drawn somewhere.
    pub fn subject_kind(&self) -> Option<crate::widgets::ParamKind> {
        self.m.subject_kind.filter(|k| k.0 + 1 >= self.pass_no).map(|k| k.1)
    }
    /// Which number of the subject is meant, where it has several: the one that was pressed, else the one that `[` and `]` step (of a wheel its master). None: the
    /// subject was not drawn since it was chosen.
    pub fn subject_number(&self) -> Option<usize> {
        self.m.subject_num.as_ref().filter(|n| n.0 == self.m.subject).map(|n| n.1)
    }
    /// The subject came along with the playhead: its verbs that take away or copy are not the subject's (G-28, G-32).
    pub fn follows(&self) -> bool {
        self.m.follows
    }
    pub fn set_follows(&mut self, on: bool) {
        self.m.follows = on;
    }
    /// A value that is the subject leaves reset, on and off, copy, paste and duplicate to what it belongs to (its menu has them still; a value that was copied there is its to paste).
    pub fn set_verbs_go_up(&mut self, on: bool) {
        self.m.verbs_go_up = on;
    }
    /// Tooltips name no addresses: where nobody writes to an assistant about nodes and values.
    pub fn set_no_addresses(&mut self, on: bool) {
        self.m.no_addresses = on;
    }
    /// What the value that is in use is a part of is seen to be chosen (a mask of a photo): what removes and what names is for it.
    pub fn set_part_is_lit(&mut self, on: bool) {
        self.m.part_is_lit = on;
    }
    /// The user made this address the subject: also tells the application (`ui.drain::<Subject>()`).
    pub fn choose_subject(&mut self, addr: &str) {
        self.set_subject(addr);
        self.post(Subject(addr.into()));
    }
    pub(crate) fn panels_last(&self) -> Id {
        self.panels.last().copied().unwrap_or(Id::NONE)
    }
    pub(crate) fn pass_no(&self) -> u64 {
        self.pass_no
    }
    /// Run a panel's contents; remembers whether something inside is the subject.
    pub fn panel_scope<R>(&mut self, id: Id, f: impl FnOnce(&mut Ui) -> R) -> R {
        self.panels.push(id);
        let o = f(self);
        self.panels.pop();
        o
    }
    /// The panels being built show the subject (their headers get the slit).
    pub fn mark_subject(&mut self) {
        for p in &self.panels {
            if !self.m.marked.contains(p) {
                self.m.marked.push(*p);
            }
        }
    }
    /// Where the subject is drawn: its menu opens there when a key asks for it (G-24).
    pub fn subject_at(&mut self, r: Rect) {
        let v = r.intersect(&self.draw.clip_rect());
        if !v.is_empty() {
            self.m.subject_at = Some(v);
        }
    }
    /// Did this panel show the subject in the previous pass?
    pub fn shows_subject(&self, panel: Id) -> bool {
        self.m.marked_prev.contains(&panel)
    }
    /// Inside a panel: does it show the subject? False outside of panels.
    pub fn panel_marked(&self) -> bool {
        self.panels.last().is_some_and(|p| self.m.marked_prev.contains(p))
    }

    // ---------------------------------------------------------------- automation tree
    /// Report a widget. `f` fills in details and only runs when the tree is being recorded.
    pub fn node(&mut self, id: Id, key: impl IdKey, r: Rect, role: Role, label: &str, f: impl FnOnce(&mut Node)) {
        if !self.recording() {
            return;
        }
        let mut path = self.path.clone();
        if !path.is_empty() {
            path.push('/');
        }
        let n0 = path.len();
        key.write_seg(&mut path);
        if path.len() == n0 {
            path.push_str(&role.name());
        }
        let n = self.m.node_paths.entry(path.clone()).or_insert(0);
        *n += 1;
        if *n > 1 {
            path.push_str(&format!("~{n}"));
        }
        let visible = r.intersect(&self.draw.clip_rect());
        if self.m.brought == id && !id.is_none() {
            self.m.brought = Id::NONE;
            if visible != r && self.scrolls() {
                self.reveal(r)
            }
        }
        let mut node = Node::new(id, path, role, label, r, visible);
        node.layer = self.cur_layer();
        node.win = self.win;
        node.flag(Flags::UNAVAILABLE, !self.is_enabled());
        if let Some(r) = self.reasons.last() {
            node.reason = r.clone();
        }
        node.flag(Flags::FOCUSED, self.m.focus == id && !id.is_none());
        f(&mut node);
        if !node.secret.is_empty() {
            self.plat.secret(&node.secret)
        }
        self.m.nodes.push(node);
    }
    /// What has this id in the tree comes into view, in what scrolls around it. (While the tree is recorded.)
    pub fn bring(&mut self, id: Id) {
        self.m.brought = id;
        self.relayout()
    }
    /// The same of a row that is not built while it is out of sight: the end of the path of its list ("windows/list/rows"), and which it is.
    pub fn bring_row(&mut self, list: &str, row: usize) {
        self.m.brought_row = Some((list.into(), row));
        self.relayout()
    }
    /// While a row or a card of a collection is painted: the address of what it stands for.
    pub fn item_is(&mut self, addr: impl FnOnce() -> String) {
        if self.recording() {
            self.m.item_addr = Some(addr())
        }
    }
    /// The row that is to come into view, if it is of the list that is built now.
    pub(crate) fn brought_row(&mut self) -> Option<usize> {
        let own = self.m.brought_row.as_ref().is_some_and(|(p, _)| self.path.ends_with(p.as_str()));
        self.m.brought_row.take_if(|_| own).map(|x| x.1)
    }
    /// Tree of the last pass (empty unless recording).
    pub fn tree(&self) -> &Tree {
        &self.m.tree
    }
    /// The automation tree is being recorded: build what is scrolled out of view too.
    pub fn recording(&self) -> bool {
        self.record || self.m.asked || self.m.point.places || self.pointing()
    }
    /// Record the automation tree from the next pass on; what it was before.
    pub fn set_recording(&mut self, on: bool) -> bool {
        std::mem::replace(&mut self.record, on)
    }
}

pub(crate) fn scale_event(e: Event, k: f32) -> Event {
    if k == 1.0 {
        return e;
    }
    match e {
        Event::MouseMove { pos, delta } => Event::MouseMove { pos: pos * k, delta: delta * k },
        Event::MouseDown { pos, button, clicks } => Event::MouseDown { pos: pos * k, button, clicks },
        Event::MouseUp { pos, button } => Event::MouseUp { pos: pos * k, button },
        Event::Scroll { pos, delta, precise, phase } => Event::Scroll { pos: pos * k, delta: delta * k, precise, phase },
        Event::Magnify { pos, amount } => Event::Magnify { pos: pos * k, amount },
        Event::SmartZoom { pos } => Event::SmartZoom { pos: pos * k },
        Event::Swipe { pos, delta } => Event::Swipe { pos: pos * k, delta },
        Event::Files { pos, paths, phase } => Event::Files { pos: pos * k, paths, phase },
        e => e,
    }
}
