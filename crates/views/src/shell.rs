//! The window (ui-spec 4): top bar, page, bottom bar. Pages are arrangements of the same panels and nothing else (G-13).
use crate::browser::{Browser, View};
use crate::assemble::Assemble;
use crate::extensions::Extensions;
use crate::history::History;
use crate::host::Host;
use crate::inspector::{Inspector, Width};
use crate::keyframes::Keyframes;
use crate::layout::{self, Dock, PanelId};
use crate::loudness::Loudness;
use crate::meters::Meters;
use crate::mixer::Mixer;
use crate::nodes::Nodes;
use crate::overview::Overview;
use crate::queue::Queue;
use crate::scopes::Scopes;
use crate::session::{PAGES, Page, Session};
use crate::shots::Shots;
use crate::timeline::Timeline;
use crate::verbs::{self, view::CLUSTER};
use crate::viewer::Viewer;
use crate::win::Second;
use crate::{agent, bars, displays, keyboard, leave, palette, registry, start, strings, verbs::document};
use pn_commands::App as Commands;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("app.volume_in_use", "“{name}” is being played or rendered from and cannot be ejected now", "正在播放或渲染“{name}”里的素材，现在不能推出"),
    ("shell.dock", "Panels of this dock", "此区域的面板"),
    ("shell.hide_panel", "Hide panel", "隐藏面板"),
    ("shell.reset_size", "Reset size", "重置大小"),
    ("shell.float", "In a window of its own", "在独立窗口中打开"),
    ("shell.dock_back", "Back into the page", "放回页面"),
    ("shell.drawers", "The panel opens over the page in a tall window", "竖窗中，面板叠在页面上打开"),
];

/// One of each panel (4.4).
#[derive(Default)]
pub struct Panels {
    pub browser: Browser,
    pub viewer: Viewer,
    pub inspector: Inspector,
    pub timeline: Timeline,
    pub shots: Shots,
    pub overview: Overview,
    pub nodes: Nodes,
    pub scopes: Scopes,
    pub keyframes: Keyframes,
    pub mixer: Mixer,
    pub loudness: Loudness,
    pub meters: Meters,
    pub queue: Queue,
    pub history: History,
    pub assemble: Assemble,
    pub extensions: Extensions,
}
/// A panel being dragged by its title.
struct PanelDrag(PanelId);
pub struct Shell {
    pub s: Session,
    pub panels: Panels,
    pub host: Arc<Host>,
    palette: palette::Palette,
    start: start::Start,
    bars: bars::Bars,
    keys: keyboard::Keyboard,
    cinema: Cinema,
    /// The assistant, at the side of every page.
    chat: crate::chat::Column,
    /// Panels of the second window, while it is open.
    second: Option<Box<displays::Panels>>,
    /// Panels that have a window of their own.
    floats: std::collections::HashMap<PanelId, Box<Panels>>,
    ready: bool,
    applied: Option<(crate::prefs::Prefs, Page)>,
    was_playing: bool,
    /// Panel whose title is pressed, and where the press began.
    grab: Option<(PanelId, Vec2)>,
    /// A frame has been shown.
    pub seen: bool,
    /// What an agent did is shown over it.
    pub replay: Option<Box<crate::replay::Replay>>,
    /// What agents do is marked while they do it.
    live: crate::replay::live::Live,
    /// It is that around a copy of a project.
    stage: bool,
}
/// Transport of the cinema viewer (4.10).
#[derive(Default)]
struct Cinema {
    /// Time of the last pointer motion.
    moved: f64,
}
/// Panels in which pictures and signals are judged (2.19).
fn judged(p: PanelId) -> bool {
    matches!(p, PanelId::Viewer | PanelId::Scopes | PanelId::Nodes | PanelId::Shots)
}
fn clamp(v: f32, a: f32, b: f32) -> f32 {
    v.round().clamp(a, b.max(a))
}
impl Shell {
    /// Around an open project, without settings of its own (tests, screenshots). The application uses `Shell::real`.
    pub fn new(app: Arc<Commands>) -> Shell {
        strings::register();
        let host = Host::new(app.clone());
        Shell {
            s: Session::new(app),
            panels: Panels::default(),
            host,
            palette: Default::default(),
            start: Default::default(),
            bars: Default::default(),
            keys: Default::default(),
            cinema: Default::default(),
            chat: Default::default(),
            second: None,
            floats: Default::default(),
            ready: false,
            applied: None,
            was_playing: false,
            grab: None,
            seen: false,
            replay: None,
            live: Default::default(),
            stage: false,
        }
    }
    /// The window around a copy of a project (a replay): it looks after nothing but what it shows.
    pub(crate) fn stage(app: Arc<Commands>) -> Shell {
        Shell { stage: true, ..Shell::new(app) }
    }
    /// What the settings say is done again.
    pub(crate) fn unapply(&mut self) {
        self.applied = None
    }
    /// Something else is drawn in the window: the project is looked after, and agents are answered.
    pub(crate) fn behind(&mut self, ui: &mut Ui) {
        self.host.enter();
        self.s.driven = false;
        self.s.app.activity.set_driver("");
        self.s.begin_frame();
        document::frame(&mut self.s, ui);
        crate::health::frame(&mut self.s, ui);
        self.host.serve(&mut self.s, &mut self.panels, ui);
    }
    /// The application: settings from disk, journal, agents; the start panel while nothing is open.
    pub fn real(app: Arc<Commands>) -> Shell {
        let mut sh = Shell::new(app.clone());
        let s = &mut sh.s;
        s.real = true;
        s.files.journal = true;
        app.recent.list();
        let p = crate::prefs::Prefs::load();
        p.apply_engine();
        s.set_prefs(p);
        app.engine.cache.run();
        let d = app.engine.doc.snapshot();
        s.open = !(d.path.is_empty() && d.media.is_empty() && d.sequences.is_empty());
        *app.ui.write() = Some(sh.host.clone());
        agent::install(&app, &sh.s.agent);
        crate::prefs::install(&app);
        sh
    }
    /// What is selected and where the playhead is, for those who follow it: by the person, or by the agent whose hand this pass was.
    fn tell_events(&mut self) {
        let s = &self.s;
        let driver = self.host.driver();
        let actor = if s.driven && !driver.is_empty() { driver } else { "person".into() };
        let rev = s.app.engine.doc.revision();
        s.app.events.selection(&actor, rev, s.sel.iter().map(|o| s.addr(o)).collect());
        // (what is played is the program; the source viewer is the person's own)
        if let Some(q) = s.seq().filter(|_| !s.dragging()) {
            s.app.events.hand(&actor, rev, q, s.app.engine.playback.position(), s.app.engine.playback.is_playing())
        }
    }
    fn first(&mut self, ui: &mut Ui) {
        self.ready = true;
        ui.cmds.register(registry::CMDS);
        ui.demos = Some(crate::demos::of);
        ui.menu_end = "assistant.ask";
        ui.cmds.register(verbs::view::HIDDEN);
        ui.cmds.set_never(keyboard::never());
        crate::extensions::register(ui);
        // what the palette and the libraries look names up by
        static NAMES: std::sync::Once = std::sync::Once::new();
        NAMES.call_once(|| drop(pn_base::sys::spawn("pounce.names", pn_base::sys::Qos::Utility, palette::names_ahead)));
        keyboard::apply_keys(ui, &self.s.prefs);
        let e = &self.s.app.engine;
        let w = ui.waker();
        e.playback.on_frame(move || w.wake());
        let w = ui.waker();
        e.source.on_frame(move || w.wake());
        let w = ui.waker();
        e.doc.listen(move |_, _| w.wake());
        let w = ui.waker();
        e.cache.listen(move || w.wake());
        let w = ui.waker();
        e.background.listen(move || w.wake());
        let w = ui.waker();
        e.health.on_change(move || w.wake());
        let w = ui.waker();
        self.s.app.activity.listen(move || w.wake());
        let w = ui.waker();
        self.s.app.past.listen(move || w.wake());
        self.s.agent.set_waker(ui.waker());
        self.s.files.set_waker(ui.waker());
        self.host.attach(ui.waker());
        if self.s.real {
            if let Ok(t) = std::fs::read_to_string(layout_file()) {
                ui.persist = Persist::load(&t);
            }
            self.s.win.displays = ui.plat.displays();
            displays::restore(ui, &mut self.s);
        }
    }
    /// One pass of the whole window.
    pub fn ui(&mut self, ui: &mut Ui) {
        if !self.stage && crate::replay::over(self, ui) {
            return;
        }
        if !self.ready {
            self.first(ui);
        }
        self.host.enter();
        // whoever does something in the window shows that the Mac is awake, whether or not the system said so, once the clocks have seen it sleep (or no sleep
        // came): after this pass, so that what the hand does lands on what it saw (Resume on a card is no Pause that the same hand made)
        let acted = ui.input.acted();
        // what a control was set to do is not the person's hand, nor an agent's
        let by = ui.done_for();
        let control = by == crate::surfaces::BY;
        // (however long a frame takes: what is done for a request is that of its agent)
        let hand = self.host.driven() || by != 0 && !control;
        self.s.driven = hand || control;
        self.s.app.activity.set_driver(&if control { "by:control".to_string() } else if hand { self.host.last() } else { String::new() });
        self.s.win.outside.by_hand(hand, ui.hand_gone());
        if ui.hand_gone() {
            // (the person's next key is no shortcut that an agent has asked for)
            self.s.win.record = None
        }
        self.s.win.asked = false;
        self.s.win.permits.clear();
        let want = (self.s.prefs.clone(), self.s.page);
        if self.applied.as_ref() != Some(&want) {
            self.s.prefs.apply(ui, self.s.page, self.s.real);
            if self.applied.as_ref().is_some_and(|w| w.0.keys != want.0.keys) {
                keyboard::apply_keys(ui, &self.s.prefs);
                ui.relayout();
            }
            self.applied = Some(want);
        }
        crate::hands::begin(&mut self.s, ui);
        self.s.begin_frame();
        self.s.told(ui);
        crate::hands::frame(&mut self.s, ui);
        crate::point::film(&mut self.s, &mut self.chat);
        if !self.stage {
            document::frame(&mut self.s, ui);
            crate::health::frame(&mut self.s, ui);
            crate::replaced::frame(&mut self.s, ui);
            crate::covers::frame(&mut self.s, ui);
            crate::history::frame(&mut self.s, ui);
            crate::notes::frame(&mut self.s, ui);
            crate::diagnostics::frame(&mut self.s, ui);
            crate::play_check::frame(&mut self.s, ui);
            crate::updates::frame(&mut self.s, ui);
        }
        // (what its work ends with is said wherever the person is then)
        self.panels.assemble.heard(ui, &mut self.s);
        crate::inspector::formulas::frame(&mut self.s, ui);
        crate::guide::frame(&mut self.s, ui);
        self.host.serve(&mut self.s, &mut self.panels, ui);
        verbs::update(&mut self.s, ui);
        let playing = self.s.f.playing || self.s.app.engine.source.is_playing();
        if playing && !self.was_playing {
            // counting starts with playback (4.3)
            self.s.app.engine.playback.reset_stats();
        }
        self.was_playing = playing;
        ui.opts.quiet = playing;
        crate::inspector::remember_left(ui, &mut self.s);
        if ui.command(pn_ui::widgets::typed::TYPE_AGAIN) {
            crate::inspector::type_again(ui, &mut self.s);
        }
        self.choice_arrow(ui);
        crate::inspector::keep_typed(ui, &mut self.s);
        crate::leave::settled(&mut self.s, ui);
        self.s.win.rects.clear();
        let full = ui.screen();
        if !self.s.open {
            self.start.ui(&mut self.s, ui, full);
        } else if self.s.win.cinema {
            self.whole_display(ui, full);
        } else {
            // (a panel may need a pass before its controls are there)
            match self.s.win.keys_back {
                Some((id, seen, left)) if ui.focus().is_none() && left > 0 => {
                    ui.set_focus(id, seen);
                    self.s.win.keys_back = Some((id, seen, left - 1));
                    ui.repaint();
                }
                _ => self.s.win.keys_back = None,
            }
            self.window(ui, full);
        }
        if self.s.open {
            self.windows(ui);
            self.panels.viewer.drawn(ui, &self.s);
        }
        keyboard::overlay(&mut self.keys, &mut self.s, ui);
        self.palette.ui(&mut self.s, ui);
        crate::notes::popups(&mut self.s, ui);
        crate::diagnostics::popups(&mut self.s, ui);
        crate::play_check::popups(&mut self.s, ui);
        crate::gestures::frame(&mut self.s, ui);
        crate::unsaved::popups(&mut self.s, ui);
        crate::writing::frame(&mut self.s, ui);
        document::questions(&mut self.s, ui);
        if !self.stage {
            crate::permit::opened(&mut self.s);
            crate::permit::question(&mut self.s, ui);
        }
        leave::overlay(&self.s, ui);
        crate::controls::frame(&mut self.s, ui);
        self.subject(ui);
        crate::inspector::requests(ui, &mut self.s);
        self.escape(ui);
        // (what is more fleeting than learning a control takes Esc first: a preview, the keyboard overview)
        ui.set_esc_first(self.s.previewing() || self.s.win.keys != keyboard::Overlay::Off);
        if ui.command("view.maximize") {
            self.maximize(ui);
        }
        if ui.command("menu.subject") && !ui.menu_by_key() {
            ui.set_hint(tr("reason.nothing_there").text);
        }
        verbs::dispatch(&mut self.s, ui);
        crate::point::frame(&mut self.s, &mut self.chat, ui);
        if let Some(id) = ui.menu_lit().map(str::to_string) {
            self.s.hover_verb(ui, &id);
        }
        ui.set_run(self.s.moving.run());
        self.s.end_frame();
        self.host.set_asks(self.s.win.asked);
        self.tell_events();
        if std::mem::take(&mut self.s.relook) {
            ui.repaint();
        }
        if let Some(why) = self.s.undone.take() {
            ui.held_back(why);
        }
        if self.s.real && ui.persist.dirty && !ui.pointer_busy() {
            ui.persist.dirty = false;
            self.s.files.write(layout_file(), ui.persist.save().into_bytes());
        }
        if playing {
            ui.repaint();
        }
        if !self.stage {
            crate::replay::live::frame(&mut self.live, &self.s, ui);
        }
        // (whether the panels of others are seen: one look at a field while the panel was never shown)
        self.panels.extensions.after();
        if acted {
            self.s.app.engine.sign_of_life("the window was used");
        }
    }
    fn window(&mut self, ui: &mut Ui, full: Rect) {
        let mut r = full;
        let bar = ui.plat.titlebar_height();
        let top = r.cut_t(if ui.plat.fullscreen() || bar <= 0.0 { dim::TOP } else { bar.clamp(38.0, 52.0) });
        let bottom = r.cut_b(dim::BOTTOM);
        ui.focus_place(top, |ui| ui.focus_group(Id::new("top.bar"), |ui| self.bars.top(&mut self.s, ui, top)));
        ui.node(Id::new("top.bar"), "top", top, Role::Group, tr("bar.top").text, |_| {});
        leave::banner(&mut self.s, ui, &mut r);
        // (around a copy there is nobody to talk with)
        let chat = if self.stage { None } else { crate::chat::cut(ui, &mut r) };
        let page = self.s.page;
        crate::params::of_photos(page == Page::Photo);
        layout::set_tall(full.w >= full.h && r.w >= 1000.0 && layout::vertical(ui, &self.s));
        // ids do not depend on the page: a panel keeps its scroll, zoom and tabs wherever it appears (G-13); paths name the page
        ui.push_scope_id(Id::new("page"), page.id());
        match self.s.win.max {
            Some(p) => self.panel(ui, p, r, max_dock(page, p)),
            None if full.w < full.h => self.portrait(ui, r),
            None => match page {
                Page::Media => self.media(ui, r),
                Page::Edit => self.edit(ui, r),
                Page::Color => self.color(ui, r),
                Page::Audio => self.audio(ui, r),
                Page::Deliver => self.deliver(ui, r),
                Page::Photo => self.photo(ui, r),
                Page::Cut => self.cut(ui, r),
                Page::Compose => self.compose(ui, r),
            },
        }
        ui.pop_scope();
        if let Some(a) = chat {
            ui.focus_place(a, |ui| self.chat.ui(ui, &mut self.s, a));
        }
        ui.focus_place(bottom, |ui| ui.focus_group(Id::new("bottom.bar"), |ui| self.bars.bottom(&mut self.s, ui, bottom)));
        ui.node(Id::new("bottom.bar"), "bottom", bottom, Role::Group, tr("bar.bottom").text, |_| {});
        // (beside photos neither over the photo nor over the strip, which is pressed all the time: over its header)
        let strip = self.s.win.rect_of(PanelId::Shots).filter(|_| page == Page::Photo);
        let low = strip.map_or(bottom.y, |r| r.y + dim::HEADER + 12.0);
        let v = self.s.win.rect_of(PanelId::Viewer).map(|v| rect(v.x, v.y, v.w, low - v.y));
        ui.set_toast_anchor(v);
    }
    /// The subject of the session and the toolkit's are one (G-07).
    fn subject(&mut self, ui: &mut Ui) {
        for c in ui.drain::<Subject>() {
            self.s.choose(&c.0);
        }
        let a = self.s.sub.lead.clone().or_else(|| self.s.sub.iter().last().cloned()).map(|o| self.s.addr(&o)).unwrap_or_default();
        ui.set_subject(&a);
        ui.set_subject_param(self.s.sub.lead.as_ref().or(self.s.sub.iter().last()).is_some_and(|o| matches!(o, crate::objects::Obj::Param(_))));
        ui.set_follows(self.s.follows());
        ui.set_verbs_go_up(crate::photo_keys::value_in_use(&self.s));
        ui.set_no_addresses(self.s.page == Page::Photo);
        ui.set_part_is_lit(crate::photo_keys::of_mask(&self.s, "object.remove"));
    }
    /// An arrow on a choice opens its list (C-09); it does not go to the next clip.
    fn choice_arrow(&mut self, ui: &mut Ui) {
        // (the arrows of a list that has the keyboard are its own)
        if ui.list_with_keys().is_some() {
            return;
        }
        let step = match ui.peek_command() {
            Some(("selection.next", CmdPhase::Press | CmdPhase::Tap)) => 1,
            Some(("selection.prev", CmdPhase::Press | CmdPhase::Tap)) => -1,
            _ => return,
        };
        let a = ui.subject().to_string();
        if a.is_empty() {
            return;
        }
        let kind = ui.subject_kind().or_else(|| self.s.param(&a).map(|(p, i)| p.desc(i).kind));
        if kind == Some(ParamKind::Choice) {
            ui.any_command();
            ui.open_param_at(&a, step);
        }
    }
    /// The rungs of Esc that belong to the window (G-26); the toolkit took gestures, popovers and text before, the session takes the
    /// subject path and the selection after.
    fn escape(&mut self, ui: &mut Ui) {
        if !ui.peek_command().is_some_and(|c| c.0 == "selection.up") {
            return;
        }
        let seen = self.s.end_preview();
        if seen {
            // a preview is over: that is one step
        } else if self.s.win.keys != keyboard::Overlay::Off {
            self.s.win.keys = keyboard::Overlay::Off;
        } else if crate::desk::tracker::take_back(ui) {
        } else if crate::calibrate::escape(&mut self.s, ui) {
        } else if self.s.win.cinema {
            verbs::view::set_cinema(&mut self.s, ui, false);
        } else if self.s.nothing_chosen() && self.s.win.drawer != [false; 2] {
            self.s.win.drawer = [false; 2];
        } else if self.s.nothing_chosen() && self.s.win.max.is_some() {
            self.s.win.max = None;
        } else {
            return;
        }
        ui.any_command();
        ui.relayout();
    }
    fn maximize(&mut self, ui: &mut Ui) {
        let at = self.s.win.panel_at(ui.input.mouse);
        self.s.win.max = match self.s.win.max {
            Some(_) => None,
            None => at,
        };
        if at.is_none() && self.s.win.max.is_none() {
            let h = format!("{}: {}", ui.cmds.label("view.maximize"), tr("reason.no_panel"));
            ui.say(&h);
        }
        ui.relayout();
    }
    // ---------------------------------------------------------------- docks
    /// A dock: its panel, or several as tabs.
    fn dock(&mut self, ui: &mut Ui, d: Dock, mut r: Rect) {
        if r.is_empty() {
            return;
        }
        let page = self.s.page;
        let tabs = layout::tabs(ui, page, d);
        let Some(cur) = layout::active(ui, page, d) else { return };
        self.drop_panel(ui, d, r);
        let mut tools = None;
        if tabs.len() > 1 {
            let t = ui.theme;
            let strip = r.cut_t(dim::HEADER);
            ui.draw.rect(strip, t.bg_header);
            ui.push_scope_id(Id::new(("dock", d)), d);
            let items: Vec<Choice> =
                tabs.iter().map(|p| Choice { key: p.id(), text: p.name().text, icon: p.icon(), reason: None, sub: "", curve: &[] }).collect();
            let mut i = tabs.iter().position(|p| *p == cur).unwrap_or(0);
            let before = i;
            // the tools of the shown panel stand in the same bar
            let room = if cur == PanelId::Inspector { 124.0 } else { 56.0 };
            let out = Tabs::new(tr("shell.dock"), &items).show(ui, rect(strip.x, strip.y, (strip.w - room).max(72.0), strip.h), &mut i);
            tools = Some(rect(strip.x + out.width + 4.0, strip.y, (strip.w - out.width - 4.0).max(0.0), strip.h));
            let menu = ui.id_of("menu");
            if let Some(k) = out.context {
                i = k;
                ui.open_context_menu(menu);
            }
            if i != before {
                layout::set_active(ui, page, d, tabs[i]);
            }
            let hair = ui.draw.hair();
            ui.draw.rect(rect(strip.x + out.width, strip.b() - hair, strip.w - out.width, hair), t.bg_app);
            let p = tabs[i];
            let fixed = layout::home(d).contains(&p);
            let pick = ui.context_menu_at(menu, || {
                Menu::new()
                    .cmd("view.maximize")
                    .item("hide", tr("shell.hide_panel").text)
                    .unavailable(fixed.then(|| tr("layout.page_needs").text))
            });
            if pick.as_deref() == Some("hide") {
                layout::hide(ui, page, p);
            }
            ui.pop_scope();
        }
        if tools.is_some() {
            ui.dock_bar(tools);
        }
        self.panel(ui, cur, r, d);
        ui.dock_bar(None);
    }
    fn panel(&mut self, ui: &mut Ui, p: PanelId, r: Rect, d: Dock) {
        if !r.is_empty() {
            ui.focus_place(r, |ui| self.panel_in(ui, p, r, d));
        }
    }
    fn panel_in(&mut self, ui: &mut Ui, p: PanelId, r: Rect, d: Dock) {
        self.s.win.rects.push((p, r));
        let Panels {
            browser,
            viewer,
            inspector,
            timeline,
            shots,
            nodes,
            scopes,
            keyframes,
            mixer,
            loudness,
            meters,
            queue,
            history,
            assemble,
            extensions,
            overview,
        } = &mut self.panels;
        let s = &mut self.s;
        // what pictures and signals are judged beside looks the same in every theme
        let window = judged(p).then(|| ui.picture_look());
        match p {
            PanelId::Browser => {
                let v = match d {
                    "ME1" => View::Locations,
                    "ME2" => View::Files,
                    "ME4" => View::Pool,
                    "PH1" => View::Photos,
                    _ => View::All,
                };
                browser.ui(ui, s, r, v)
            }
            // a page shows one overview (6.9)
            PanelId::Viewer if d == "CO2" || d == "DE2" && !layout::shown(ui, s.page, PanelId::Timeline) => {
                let mut v = r;
                let over = v.cut_b(dim::OVERVIEW);
                viewer.ui(ui, s, v);
                overview.ui(ui, s, over);
            }
            PanelId::Viewer if d == "PH2" && crate::photo_card::on(ui, s) => crate::photo_card::ui(ui, s, r),
            PanelId::Inspector if d == "PH3" && crate::photo_card::on(ui, s) => crate::photo_card::side(ui, s, r),
            PanelId::Viewer => viewer.ui(ui, s, r),
            PanelId::Inspector if d == "PH3" => crate::photo_desk::ui(ui, s, scopes, r),
            PanelId::Inspector => inspector.ui(ui, s, r, if d == "CO5" { Width::Wide } else { Width::Narrow }),
            PanelId::Timeline => timeline.ui(ui, s, r),
            PanelId::Shots => shots.ui(ui, s, r),
            PanelId::Nodes => nodes.ui(ui, s, r),
            PanelId::Scopes => scopes.ui(ui, s, r),
            PanelId::Keyframes => keyframes.ui(ui, s, r),
            PanelId::Mixer => mixer.ui(ui, s, r),
            PanelId::Loudness => loudness.ui(ui, s, r),
            PanelId::Meters => meters.ui(ui, s, r),
            PanelId::Queue => queue.ui(ui, s, r),
            PanelId::History => history.ui(ui, s, r),
            PanelId::Assemble => assemble.ui(ui, s, r),
            PanelId::Extensions => extensions.ui(ui, s, r),
        }
        window.into_iter().for_each(|w| ui.put_look(w));
        self.panel_menu(ui, p, r, d);
    }
    /// Right press on a panel header (C-20).
    fn panel_menu(&mut self, ui: &mut Ui, p: PanelId, r: Rect, d: Dock) {
        let head = rect(r.x, r.y, r.w, dim::HEADER);
        let id = Id::new(("panel-menu", p.id())).child(d);
        let right = ui.input.pressed.is_some_and(|b| b.0 == MouseButton::Right || (b.0 == MouseButton::Left && ui.mods().ctrl()));
        // what a control or tab in the header took is not ours
        let title = ui.id_of(p.id()).child("header");
        self.drag_panel(ui, p, title, head);
        if ui.over(head) && right && ui.active() == title {
            ui.open_context_menu(id);
        }
        let page = self.s.page;
        let max = self.s.win.max.is_some();
        let why = layout::reason(page, p).map(str::to_string);
        let pick = ui.context_menu_at(id, || {
            let m = Menu::new().item("max", tr(if max { "ui.restore" } else { "ui.maximize" }).text).icon(if max {
                "fullscreen_exit"
            } else {
                "fullscreen"
            });
            let m = m.item("hide", tr("shell.hide_panel").text).unavailable(why.as_deref());
            let m = if layout::FLOATS.contains(&p) { m.item("float", tr("shell.float").text).icon("external") } else { m };
            m.sep().cmd("layout.reset")
        });
        match pick.as_deref() {
            Some("max") => self.s.win.max = if max { None } else { Some(p) },
            Some("hide") => layout::hide(ui, page, p),
            Some("float") => {
                self.s.win.max = None;
                layout::float(ui, p, true)
            }
            _ => {}
        }
        if pick.is_some() {
            ui.relayout();
        }
    }
    /// Where a panel that is being dragged may go.
    fn drop_panel(&mut self, ui: &mut Ui, d: Dock, r: Rect) {
        let page = self.s.page;
        let Some(p) = ui.dragged::<PanelDrag>().map(|p| p.0).filter(|p| layout::docks_for(page, *p).contains(&d)) else { return };
        if layout::dock_of(ui, page, p) == Some(d) {
            return;
        }
        let Some(o) = ui.drop_target::<PanelDrag>(r, |_| true) else { return };
        if o.over {
            ui.overlay(|ui| ui.drop_mark(r.inset(2.0)));
        }
        if o.dropped {
            layout::move_to(ui, page, p, d);
        }
    }
    /// Dragging the title of a panel moves it to another dock of its side (4.4).
    fn drag_panel(&mut self, ui: &mut Ui, p: PanelId, title: Id, head: Rect) {
        if ui.active() != title {
            if self.grab.is_some_and(|g| g.0 == p) {
                self.grab = None;
            }
            return;
        }
        let at = match self.grab {
            Some((q, at)) if q == p => at,
            _ => {
                self.grab = Some((p, ui.input.mouse));
                return;
            }
        };
        let far = (ui.input.mouse - at).len() > 4.0;
        if !far || ui.dragging_any() || layout::docks_for(self.s.page, p).len() < 2 || ui.input.released.is_some() {
            return;
        }
        let o = Response { drag_started: true, button: MouseButton::Left, ..Response::new(title, head) };
        let name = p.name().text;
        ui.drag_source(
            &o,
            || PanelDrag(p),
            move |ui, _| {
                ui.drag_plate(name, false);
            },
        );
        self.grab = None;
    }
    /// Rail of a dock that shares its side with another one.
    fn rail(&mut self, ui: &mut Ui, d: Dock, r: Rect) {
        let page = self.s.page;
        let Some(p) = layout::active(ui, page, d) else { return };
        ui.push_scope_id(Id::new(("rail", d)), d);
        if ui.rail(r, p.icon(), p.name().text) {
            layout::set_collapsed(ui, page, d, false);
        }
        ui.pop_scope();
    }
    // ---------------------------------------------------------------- pages
    /// How wide the viewer is that has the height of the window, for a picture that is higher than wide: with `bar` above and below it.
    fn tall_viewer(&self, r: Rect, bar: f32) -> f32 {
        clamp(((r.h - bar - 16.0) * layout::shape(&self.s) as f32).ceil() + 16.0, 320.0, (0.46 * r.w).round())
    }
    fn media_vertical(&mut self, ui: &mut Ui, r: Rect) {
        let (w, ch) = (r.w, r.h);
        let viewer = self.tall_viewer(r, 82.0);
        let c = Split::x("media.v").pane(Pane::flex(560.0)).pane(Pane::fixed(viewer, 300.0, (0.6 * w).round()).rail("viewer_single", tr("panel.viewer").text)).show(ui, r);
        let rows = Split::y("media.v.rows").pane(Pane::flex(220.0)).pane(Pane::fixed(clamp(0.42 * ch, 260.0, 640.0), 180.0, 0.7 * ch)).show(ui, c[0]);
        let top = Split::x("media.v.main")
            .pane(Pane::fixed(clamp(0.11 * w, 140.0, 240.0), 120.0, 400.0).rail("drive", tr("panel.locations").text))
            .pane(Pane::flex(200.0))
            .pane(Pane::fixed(clamp(0.18 * w, 256.0, 400.0), 240.0, 560.0).rail("sliders", tr("panel.inspector").text))
            .show(ui, rows[0]);
        for (d, r) in [("ME1", top[0]), ("ME2", top[1]), ("ME3", c[1]), ("ME5", top[2]), ("ME4", rows[1])] {
            self.dock(ui, d, r);
        }
    }
    fn media(&mut self, ui: &mut Ui, r: Rect) {
        if layout::tall() {
            return self.media_vertical(ui, r);
        }
        let (w, ch) = (r.w, r.h);
        let rows =
            Split::y("media.rows").pane(Pane::flex(220.0)).pane(Pane::fixed(clamp(0.42 * ch, 260.0, 640.0), 180.0, 0.7 * ch)).show(ui, r);
        let c = Split::x("media.main")
            .pane(Pane::fixed(clamp(0.125 * w, 160.0, 280.0), 140.0, 400.0).rail("drive", tr("panel.locations").text))
            .pane(Pane::flex(320.0))
            .pane(Pane::fixed(clamp(0.30 * w, 360.0, 760.0), 320.0, 900.0).rail("viewer_single", tr("panel.viewer").text))
            .pane(Pane::fixed(clamp(0.18 * w, 272.0, 400.0), 256.0, 560.0).rail("sliders", tr("panel.inspector").text))
            .show(ui, rows[0]);
        for (d, r) in [("ME1", c[0]), ("ME2", c[1]), ("ME3", c[2]), ("ME5", c[3]), ("ME4", rows[1])] {
            self.dock(ui, d, r);
        }
    }
    /// Pictures that are higher than wide have the height of the window; what is beside them is laid out for that (play-vertical-layout).
    fn edit_vertical(&mut self, ui: &mut Ui, r: Rect) {
        let (w, ch) = (r.w, r.h);
        let viewer = self.tall_viewer(r, 82.0);
        let c = Split::x("edit.v").pane(Pane::flex(560.0)).pane(Pane::fixed(viewer, 300.0, (0.6 * w).round())).show(ui, r);
        let (rail_l, rail_r) = (("panel_left", tr("panel.browser").text), ("sliders", tr("panel.inspector").text));
        let (one, two) = (Pane::fixed(clamp(0.2 * w, 272.0, 400.0), 256.0, 560.0), Pane::fixed(clamp(0.2 * w, 272.0, 400.0), 256.0, 560.0));
        // what is hidden leaves its rail; its neighbour, or with both hidden the timeline, has the room
        let (top, low) = match [0, 1].map(|i| Split::is_collapsed(ui, "edit.v.main", i)) {
            [true, true] => {
                let v = Split::x("edit.v.main").pane(one.rail(rail_l.0, rail_l.1)).pane(two.rail(rail_r.0, rail_r.1)).pane(Pane::flex(320.0)).show(ui, c[0]);
                ([v[0], v[1]], v[2])
            }
            [no_browser, _] => {
                let rows = Split::y("edit.v.rows").pane(Pane::fixed((0.5 * ch).round(), 240.0, 0.75 * ch)).pane(Pane::flex(200.0)).show(ui, c[0]);
                let (a, b) = if no_browser { (one, Pane::flex(256.0)) } else { (Pane::flex(220.0), two) };
                let v = Split::x("edit.v.main").pane(a.rail(rail_l.0, rail_l.1)).pane(b.rail(rail_r.0, rail_r.1)).show(ui, rows[0]);
                ([v[0], v[1]], rows[1])
            }
        };
        let mut low = low;
        self.edit_bar(ui, low.cut_t(dim::TOOL));
        let m = Split::x("edit.v.time").pane(Pane::flex(320.0)).pane(Pane::locked(64.0).rail("meters", tr("panel.meters").text)).show(ui, low);
        for (d, r) in [("ED1", top[0]), ("ED2", c[1]), ("ED4", top[1]), ("ED6", m[0]), ("ED7", m[1])] {
            self.dock(ui, d, r);
        }
    }
    fn edit(&mut self, ui: &mut Ui, r: Rect) {
        if layout::tall() {
            return self.edit_vertical(ui, r);
        }
        let (w, ch) = (r.w, r.h);
        let left = clamp(0.205 * w, 264.0, 480.0);
        let right = clamp(0.18 * w, 272.0, 400.0);
        let fit = ((w - left - right - 2.0 - 16.0) * 9.0 / 16.0).round();
        let upper = clamp(fit + 80.0, (0.40 * ch).round(), (0.54 * ch).round());
        let rows = Split::y("edit.rows").pane(Pane::fixed(upper, 260.0, 0.75 * ch)).pane(Pane::flex(200.0)).show(ui, r);
        let c = Split::x("edit.main")
            .pane(Pane::fixed(left, 220.0, 640.0).rail("panel_left", tr("panel.browser").text))
            .pane(Pane::flex(480.0))
            .pane(Pane::fixed(right, 256.0, 560.0).rail("sliders", tr("panel.inspector").text))
            .show(ui, rows[0]);
        let mut low = rows[1];
        self.edit_bar(ui, low.cut_t(dim::TOOL));
        let m =
            Split::x("edit.time").pane(Pane::flex(640.0)).pane(Pane::locked(64.0).rail("meters", tr("panel.meters").text)).show(ui, low);
        for (d, r) in [("ED1", c[0]), ("ED2", c[1]), ("ED4", c[2]), ("ED6", m[0]), ("ED7", m[1])] {
            self.dock(ui, d, r);
        }
    }
    /// The picture is large, beside it what there is, and all of the time below.
    fn cut(&mut self, ui: &mut Ui, r: Rect) {
        let (w, ch) = (r.w, r.h);
        let left = clamp(0.32 * w, 300.0, 640.0);
        let upper = clamp(((w - left - 18.0) * 9.0 / 16.0).round() + 80.0, (0.40 * ch).round(), (0.62 * ch).round());
        let rows = Split::y("cut.rows").pane(Pane::fixed(upper, 260.0, 0.8 * ch)).pane(Pane::flex(180.0)).show(ui, r);
        let guest = !layout::guests(ui, Page::Cut, "CU4").is_empty();
        let main = Split::x("cut.main").pane(Pane::fixed(left, 240.0, 900.0).rail("panel_left", tr("panel.browser").text)).pane(Pane::flex(480.0));
        let c = if guest { main.pane(Pane::fixed(clamp(0.2 * w, 272.0, 400.0), 256.0, 560.0)).show(ui, rows[0]) } else { main.show(ui, rows[0]) };
        let mut low = rows[1];
        self.edit_bar(ui, low.cut_t(dim::TOOL));
        for (d, r) in [("CU1", c[0]), ("CU2", c[1]), ("CU6", low)] {
            self.dock(ui, d, r);
        }
        if guest {
            self.dock(ui, "CU4", c[2])
        }
    }
    /// The picture over the graph that makes it; beside the graph what moves in it, at the right what a node is.
    fn compose(&mut self, ui: &mut Ui, r: Rect) {
        let (w, page) = (r.w, Page::Compose);
        let mut r = r;
        if !layout::guests(ui, page, "CM1").is_empty() {
            let g = Split::x("compose.column").pane(Pane::fixed(clamp(0.205 * w, 264.0, 480.0), 220.0, 640.0)).pane(Pane::flex(640.0)).show(ui, r);
            self.dock(ui, "CM1", g[0]);
            r = g[1]
        }
        let c = Split::x("compose.main").pane(Pane::flex(560.0)).pane(Pane::fixed(clamp(0.2 * w, 288.0, 420.0), 256.0, 560.0).rail("sliders", tr("panel.inspector").text)).show(ui, r);
        let mut stage = c[0];
        if !layout::guests(ui, page, "CM6").is_empty() {
            let g = Split::y("compose.time").pane(Pane::flex(360.0)).pane(Pane::fixed(220.0, 140.0, 600.0)).show(ui, stage);
            self.dock(ui, "CM6", g[1]);
            stage = g[0]
        }
        let rows = Split::y("compose.rows").pane(Pane::frac(0.5, 220.0, 4000.0)).pane(Pane::flex(200.0)).show(ui, stage);
        let low = Split::x("compose.low").pane(Pane::flex(380.0)).pane(Pane::fixed(clamp(0.26 * w, 280.0, 560.0), 240.0, 900.0).rail("keyframes", tr("panel.keyframes").text)).show(ui, rows[1]);
        for (d, r) in [("CM2", rows[0]), ("CM3", low[0]), ("CM7", low[1]), ("CM4", c[1])] {
            self.dock(ui, d, r);
        }
    }
    fn edit_bar(&mut self, ui: &mut Ui, r: Rect) {
        self.panels.timeline.bar(ui, &mut self.s, r);
    }
    fn color(&mut self, ui: &mut Ui, r: Rect) {
        let (w, ch) = (r.w, r.h);
        let page = Page::Color;
        let desk = clamp(0.30 * ch, 252.0, 404.0);
        let guest = !layout::guests(ui, page, "CG2").is_empty();
        let stage = ch - desk - 1.0 - if guest { 133.0 } else { 0.0 };
        let co1 = clamp(0.066 * w, 88.0, 144.0);
        let pic = stage - 82.0 - 16.0;
        // a picture that is higher than wide leaves its room to the nodes and scopes
        let tall = layout::vertical(ui, &self.s);
        let ideal = (pic * if tall { (layout::shape(&self.s) as f32).max(0.5) } else { 16.0 / 9.0 }).ceil() + 16.0;
        let side = (w - co1 - ideal - 2.0).clamp(380.0, (if tall { 0.48 } else { 0.36 } * w).round().max(380.0));
        let (no_side, no_keys) = (layout::empty(ui, page, "CO3") && layout::empty(ui, page, "CO4"), layout::empty(ui, page, "CO7"));
        let mut rows = Split::y("color.rows")
            .pane(Pane::flex(260.0))
            .pane(Pane::fixed(desk, 252.0, 0.6 * ch).rail("sliders", tr("panel.inspector").text))
            .show(ui, r);
        let mut low = rect(0.0, 0.0, 0.0, 0.0);
        if guest {
            // the stage gives the space of the row
            let g = Split::y("color.guest").pane(Pane::flex(200.0)).pane(Pane::fixed(132.0, 96.0, 400.0)).show(ui, rows[0]);
            (rows[0], low) = (g[0], g[1]);
        }
        let none = rect(0.0, 0.0, 0.0, 0.0);
        let stage =
            Split::x("color.stage").pane(Pane::fixed(co1, 72.0, 220.0).rail("filmstrip", tr("panel.shots").text)).pane(Pane::flex(480.0));
        // both docks of the side were emptied by dragging: the picture gets the space
        let mut c = if no_side { stage.show(ui, rows[0]) } else { stage.pane(Pane::fixed(side, 320.0, 0.5 * w)).show(ui, rows[0]) };
        c.resize(3, none);
        let mut mid = c[1];
        let mut column = rect(0.0, 0.0, 0.0, 0.0);
        if !layout::guests(ui, page, "CG1").is_empty() {
            let g = Split::x("color.column")
                .pane(Pane::fixed(clamp(0.17 * w, 220.0, 360.0), 180.0, 560.0))
                .pane(Pane::flex(320.0))
                .show(ui, mid);
            (column, mid) = (g[0], g[1]);
        }
        let gone = [layout::empty(ui, page, "CO3"), layout::empty(ui, page, "CO4")];
        let (no_nodes, no_scopes) = (gone[0] || layout::collapsed(ui, page, "CO3"), gone[1] || layout::collapsed(ui, page, "CO4"));
        let mut n = c[2];
        let (nodes, scopes) = match (no_nodes, no_scopes) {
            (false, false) => {
                let v = Split::y("color.side").pane(Pane::frac(0.5, 160.0, 4000.0)).pane(Pane::flex(160.0)).show(ui, n);
                (v[0], v[1])
            }
            (a, b) => {
                if a && !gone[0] {
                    let top = n.cut_t(28.0);
                    n.cut_t(1.0);
                    self.rail(ui, "CO3", top);
                }
                if b && !gone[1] {
                    let low = n.cut_b(28.0);
                    n.cut_b(1.0);
                    self.rail(ui, "CO4", low);
                }
                (if a { none } else { n }, if b { none } else { n })
            }
        };
        let desk = Split::x("color.desk").pane(Pane::flex(964.0));
        let keys = Pane::fixed(clamp(0.20 * w, 256.0, 420.0), 240.0, 560.0).rail("keyframe", tr("panel.keyframes").text);
        let mut k = if no_keys { vec![rows[1]] } else { desk.pane(keys).show(ui, rows[1]) };
        k.resize(2, none);
        for (d, r) in
            [("CO1", c[0]), ("CG1", column), ("CO2", mid), ("CO3", nodes), ("CO4", scopes), ("CG2", low), ("CO5", k[0]), ("CO7", k[1])]
        {
            self.dock(ui, d, r);
        }
    }
    fn audio(&mut self, ui: &mut Ui, r: Rect) {
        let (w, ch) = (r.w, r.h);
        let page = Page::Audio;
        let mixer = Pane::fixed(clamp(0.38 * ch, 288.0, 480.0), 288.0, 600.0).rail("mixer", tr("panel.mixer").text);
        let split = Split::y("audio.rows").pane(Pane::flex(220.0));
        let mut rows = if layout::empty(ui, page, "AU4") { vec![r] } else { split.pane(mixer).show(ui, r) };
        rows.resize(2, rect(0.0, 0.0, 0.0, 0.0));
        // what the strips leave free is for Loudness (a mixer that is hidden or elsewhere has no place, and leaves nothing)
        let free = crate::mixer::free(&self.s, ui, rows[1].w) - 1.0;
        let beside = free >= layout::BESIDE_W;
        if beside != layout::beside() {
            layout::set_beside(beside);
            ui.relayout();
        }
        let mut low = [rows[1], rect(0.0, 0.0, 0.0, 0.0)];
        if beside {
            let v = Split::x("audio.mix").pane(Pane::flex(240.0)).pane(Pane::fixed(free.min(640.0), layout::BESIDE_W, free).rail("loudness", tr("panel.loudness").text)).show(ui, rows[1]);
            low = [v[0], v[1]];
        }
        let side = clamp(0.20 * w, 272.0, 420.0);
        let c = Split::x("audio.main").pane(Pane::flex(640.0)).pane(Pane::fixed(side, 240.0, 640.0)).show(ui, rows[0]);
        let mut s = c[1];
        // a picture that is higher than wide has as much of the side as it is wide, not as a wide one is high
        let high = 28.0 + (side * 9.0 / 16.0).round();
        let high = if layout::vertical(ui, &self.s) { (28.0 + (side / layout::shape(&self.s).max(0.3) as f32).round()).min((0.62 * s.h).round()).max(high) } else { high };
        let (viewer, insp) = if layout::collapsed(ui, page, "AU3") {
            let rail = s.cut_b(28.0);
            s.cut_b(1.0);
            self.rail(ui, "AU3", rail);
            (s, rect(0.0, 0.0, 0.0, 0.0))
        } else {
            let v = Split::y(if layout::vertical(ui, &self.s) { "audio.v.side" } else { "audio.side" })
                .pane(Pane::fixed(high, 160.0, 900.0f32.min(0.8 * s.h).max(600.0)))
                .pane(Pane::flex(180.0))
                .show(ui, s);
            (v[0], v[1])
        };
        let mut tl = c[0];
        let mut column = rect(0.0, 0.0, 0.0, 0.0);
        if !layout::guests(ui, page, "AG1").is_empty() {
            let g = Split::x("audio.column")
                .pane(Pane::fixed(clamp(0.17 * w, 220.0, 360.0), 180.0, 560.0))
                .pane(Pane::flex(420.0))
                .show(ui, tl);
            (column, tl) = (g[0], g[1]);
        }
        self.edit_bar(ui, tl.cut_t(dim::TOOL));
        let tl = self.beside_meters(ui, page, tl);
        for (d, r) in [("AG1", column), ("AU1", tl), ("AU2", viewer), ("AU3", insp), ("AU4", low[0]), ("AU5", low[1])] {
            self.dock(ui, d, r);
        }
    }
    fn deliver_vertical(&mut self, ui: &mut Ui, r: Rect) {
        let (w, ch) = (r.w, r.h);
        let viewer = self.tall_viewer(r, 82.0);
        let c = Split::x("deliver.v").pane(Pane::flex(640.0)).pane(Pane::fixed(viewer, 300.0, (0.6 * w).round())).show(ui, r);
        let (one, two) = (Pane::fixed(clamp(0.235 * w, 304.0, 440.0), 280.0, 560.0), Pane::fixed(clamp(0.24 * w, 320.0, 440.0), 300.0, 520.0));
        let (rail_l, rail_r) = (("queue", tr("panel.queue").text), ("sliders", tr("panel.inspector").text));
        let (top, low) = match [0, 1].map(|i| Split::is_collapsed(ui, "deliver.v.main", i)) {
            [true, true] => {
                let v = Split::x("deliver.v.main").pane(one.rail(rail_l.0, rail_l.1)).pane(two.rail(rail_r.0, rail_r.1)).pane(Pane::flex(320.0)).show(ui, c[0]);
                ([v[0], v[1]], v[2])
            }
            [no_queue, _] => {
                let rows = Split::y("deliver.v.rows").pane(Pane::flex(260.0)).pane(Pane::fixed(clamp(0.24 * ch, 168.0, 300.0), 120.0, 400.0).rail("timeline", tr("panel.timeline").text)).show(ui, c[0]);
                let (a, b) = if no_queue { (one, Pane::flex(300.0)) } else { (Pane::flex(280.0), two) };
                let v = Split::x("deliver.v.main").pane(a.rail(rail_l.0, rail_l.1)).pane(b.rail(rail_r.0, rail_r.1)).show(ui, rows[0]);
                ([v[0], v[1]], rows[1])
            }
        };
        let tl = self.beside_meters(ui, Page::Deliver, low);
        for (d, r) in [("DE1", top[0]), ("DE2", c[1]), ("DE3", top[1]), ("DE4", tl)] {
            self.dock(ui, d, r);
        }
    }
    fn deliver(&mut self, ui: &mut Ui, r: Rect) {
        if layout::tall() {
            return self.deliver_vertical(ui, r);
        }
        let (w, ch) = (r.w, r.h);
        let rows = Split::y("deliver.rows")
            .pane(Pane::flex(260.0))
            .pane(Pane::fixed(clamp(0.24 * ch, 168.0, 300.0), 120.0, 400.0).rail("timeline", tr("panel.timeline").text))
            .show(ui, r);
        let c = Split::x("deliver.main")
            .pane(Pane::fixed(clamp(0.235 * w, 304.0, 440.0), 280.0, 560.0).rail("queue", tr("panel.queue").text))
            .pane(Pane::flex(420.0))
            .pane(Pane::fixed(clamp(0.24 * w, 320.0, 440.0), 300.0, 520.0).rail("sliders", tr("panel.inspector").text))
            .show(ui, rows[0]);
        let tl = self.beside_meters(ui, Page::Deliver, rows[1]);
        for (d, r) in [("DE1", c[0]), ("DE2", c[1]), ("DE3", c[2]), ("DE4", tl)] {
            self.dock(ui, d, r);
        }
    }
    fn photo(&mut self, ui: &mut Ui, r: Rect) {
        let d = crate::photo_desk::docks(ui, r);
        d.into_iter().for_each(|(d, r)| self.dock(ui, d, r));
    }
    /// Level meters as a guest at the right edge of a timeline.
    fn beside_meters(&mut self, ui: &mut Ui, page: Page, r: Rect) -> Rect {
        if r.is_empty() || layout::guests(ui, page, "MG").is_empty() {
            return r;
        }
        let v = Split::x("meters.guest").pane(Pane::flex(420.0)).pane(Pane::locked(64.0)).show(ui, r);
        self.dock(ui, "MG", v[1]);
        v[0]
    }
    /// A window higher than wide (4.4): the picture on top, then desk or timeline; browser and inspector open over the page.
    fn portrait(&mut self, ui: &mut Ui, r: Rect) {
        let top = (r.w * 9.0 / 16.0 + 80.0).round().min(r.h * 0.6);
        let rows = Split::y("portrait.rows").pane(Pane::fixed(top, 240.0, 0.75 * r.h)).pane(Pane::flex(240.0)).show(ui, r);
        let viewer = match self.s.page {
            Page::Color => "CO2",
            Page::Photo => "PH2",
            Page::Cut => "CU2",
            Page::Compose => "CM2",
            _ => "ED2",
        };
        self.dock(ui, viewer, rows[0]);
        let mut low = rows[1];
        match self.s.page {
            Page::Media => self.dock(ui, "ME4", low),
            Page::Edit => {
                self.edit_bar(ui, low.cut_t(dim::TOOL));
                self.dock(ui, "ED6", low);
            }
            Page::Color => {
                let desk = clamp(0.30 * r.h, 252.0, 404.0).min(low.h * 0.6);
                let v = Split::y("portrait.color").pane(Pane::flex(200.0)).pane(Pane::fixed(desk, 220.0, 600.0)).show(ui, low);
                let c = Split::x("portrait.color.side").pane(Pane::frac(0.5, 200.0, 4000.0)).pane(Pane::flex(200.0)).show(ui, v[0]);
                for (d, r) in [("CO3", c[0]), ("CO4", c[1]), ("CO5", v[1])] {
                    self.dock(ui, d, r);
                }
            }
            Page::Audio => {
                layout::set_beside(false);
                let v = Split::y("portrait.audio").pane(Pane::flex(180.0)).pane(Pane::fixed(320.0, 288.0, 600.0)).show(ui, low);
                let mut t = v[0];
                self.edit_bar(ui, t.cut_t(dim::TOOL));
                self.dock(ui, "AU1", t);
                self.dock(ui, "AU4", v[1]);
            }
            Page::Deliver => {
                let v = Split::y("portrait.deliver").pane(Pane::flex(240.0)).pane(Pane::fixed(200.0, 120.0, 400.0)).show(ui, low);
                let c = Split::x("portrait.deliver.side").pane(Pane::frac(0.5, 280.0, 4000.0)).pane(Pane::flex(280.0)).show(ui, v[0]);
                for (d, r) in [("DE1", c[0]), ("DE3", c[1]), ("DE4", v[1])] {
                    self.dock(ui, d, r);
                }
            }
            Page::Photo => {
                let v = Split::y("portrait.photo").pane(Pane::fixed(132.0, 104.0, 320.0)).pane(Pane::flex(240.0)).show(ui, low);
                self.dock(ui, "PH4", v[0]);
                self.dock(ui, "PH3", v[1]);
            }
            Page::Cut => {
                self.edit_bar(ui, low.cut_t(dim::TOOL));
                self.dock(ui, "CU6", low);
            }
            Page::Compose => {
                let v = Split::y("portrait.compose").pane(Pane::frac(0.6, 200.0, 4000.0)).pane(Pane::flex(160.0)).show(ui, low);
                self.dock(ui, "CM3", v[0]);
                self.dock(ui, "CM7", v[1]);
            }
        }
        // drawers, 320 wide, above everything
        let has_inspector = matches!(self.s.page, Page::Color | Page::Deliver | Page::Photo);
        for (i, p, d) in [(0, PanelId::Browser, "ED1"), (1, PanelId::Inspector, "ED4")] {
            if !self.s.win.drawer[i] || (i == 1 && has_inspector) {
                continue;
            }
            let w = 320f32.min(r.w);
            let d_r = if i == 0 { rect(r.x, r.y, w, r.h) } else { rect(r.r() - w, r.y, w, r.h) };
            ui.overlay(|ui| {
                let t = ui.theme;
                ui.draw.shadow(d_r, 0.0, &E1, false);
                ui.draw.rect(d_r, t.bg_panel);
                self.panel(ui, p, d_r, d);
            });
        }
    }
    // ---------------------------------------------------------------- cinema
    /// Cinema viewer: a window over the display of the main window, or the main window itself where there are no others.
    fn whole_display(&mut self, ui: &mut Ui, full: Rect) {
        let Some(d) = displays::home(&self.s).map(|d| d.id) else {
            ui.push_scope_id(Id::new("page"), "cinema");
            self.cinema(ui, full);
            ui.pop_scope();
            return;
        };
        ui.draw.rect(full, ui.theme.bg_black);
        let title = ui.cmds.label("viewer.cinema");
        let o = WindowOpts { kind: WindowKind::Display(d), title, ..Default::default() };
        let w = ui.window("cinema", &o, |ui| {
            let r = ui.screen();
            ui.beside_pictures(|ui| self.cinema(ui, r))
        });
        if w.closed {
            verbs::view::set_cinema(&mut self.s, ui, false);
        }
    }
    /// The picture on the whole display (4.10): everything else is keys; timecode and transport come with the pointer.
    fn cinema(&mut self, ui: &mut Ui, r: Rect) {
        let t = ui.theme;
        ui.draw.rect(r, t.bg_black);
        self.s.win.rects.push((PanelId::Viewer, r));
        self.panels.viewer.picture(ui, &mut self.s, r);
        let now = ui.time();
        if ui.input.delta != vec2(0.0, 0.0) || self.cinema.moved == 0.0 {
            self.cinema.moved = now;
        }
        let left = 1.5 - (now - self.cinema.moved);
        let mut band = r;
        let band = band.cut_b(48.0);
        // (photos have no time)
        let time = self.s.page != Page::Photo;
        let shown = left > 0.0 || time && ui.over(band);
        if shown {
            if left > 0.0 {
                ui.repaint_after(left as f32 + 0.01);
            }
            if time {
                ui.draw.rect(band, t.plate);
                bars::transport(&mut self.s, ui, band);
            }
        } else {
            ui.cursor(Cursor::Hidden);
        }
    }
    // ---------------------------------------------------------------- further windows
    /// The second window and the clean pictures on other displays: open as long as they are built.
    fn windows(&mut self, ui: &mut Ui) {
        if let Some(mut layout) = self.s.win.second {
            let o = WindowOpts { title: tr("second.title").text.into(), size: vec2(960.0, 600.0), min: vec2(480.0, 320.0), ..Default::default() };
            let w = ui.window("second", &o, |ui| {
                let r = ui.screen();
                // beside a picture, or signals
                if matches!(layout, Second::Media | Second::Mixer) { self.second(ui, r, &mut layout) } else { ui.beside_pictures(|ui| self.second(ui, r, &mut layout)) }
            });
            displays::set_layout(ui, &mut self.s, layout);
            if w.closed {
                displays::set_second(ui, &mut self.s, false);
            }
        } else {
            self.second = None;
        }
        if self.s.overlays.timecode {
            let o = WindowOpts { title: tr("viewer.timecode").text.into(), size: vec2(320.0, 110.0), min: vec2(180.0, 64.0), ..Default::default() };
            let w = ui.window("timecode", &o, |ui| ui.beside_pictures(|ui| crate::viewer::overlay::timecode(ui, &self.s)));
            if w.closed {
                self.s.overlays.timecode = false;
            }
        }
        // bins in windows of their own, as long as they are there
        let p = self.s.f.p.clone();
        self.s.win.bins.retain(|b| p.bins.iter().any(|x| x.id == *b));
        let bins = self.s.win.bins.clone();
        self.panels.browser.bins_of(&bins);
        for b in bins {
            let name = p.bins.iter().find(|x| x.id == b).map(|x| x.name.clone()).unwrap_or_default();
            let o = WindowOpts { title: name, size: vec2(560.0, 420.0), min: vec2(240.0, 160.0), ..Default::default() };
            let w = ui.window(&format!("bin.{b}"), &o, |ui| self.panels.browser.bin(ui, &mut self.s, b));
            if w.closed {
                self.s.win.bins.retain(|x| *x != b);
            }
        }
        let none = !layout::any_floating(ui);
        if none && !self.floats.is_empty() {
            self.floats.clear()
        }
        for p in layout::FLOATS.into_iter().filter(|_| !none) {
            if !layout::floating(ui, p) {
                self.floats.remove(&p);
                continue;
            }
            let o = WindowOpts { title: p.name().text.into(), size: vec2(420.0, 600.0), min: vec2(280.0, 220.0), ..Default::default() };
            let w = ui.window(&format!("float.{}", p.id()), &o, |ui| {
                let r = ui.screen();
                if judged(p) { ui.beside_pictures(|ui| self.float(ui, r, p)) } else { self.float(ui, r, p) }
            });
            if w.closed || w.inner == Some(true) {
                layout::float(ui, p, false);
            }
        }
        // the cinema viewer covers the main window's display only
        for d in displays::others(&self.s) {
            if displays::feed_on(ui, &d) {
                let o = WindowOpts { kind: WindowKind::Display(d.id), title: d.name.clone(), ..Default::default() };
                let video = displays::video(ui, &self.s, &d);
                ui.window(&format!("feed{}", d.id), &o, |ui| {
                    let r = ui.screen();
                    self.panels.viewer.reference(ui, &mut self.s, r, d.headroom > 1.02, video);
                    displays::hide_pointer(ui, r);
                });
            }
        }
    }
    /// A panel in a window of its own: the same session, its own places. True: it is to go back.
    fn float(&mut self, ui: &mut Ui, full: Rect, p: PanelId) -> bool {
        let t = ui.theme;
        ui.draw.rect(full, t.bg_app);
        let mut r = full;
        let head = r.cut_t(32.0);
        ui.draw.rect(head, t.bg_header);
        ui.title_bar(head);
        let inset = if ui.plat.fullscreen() { 12.0 } else { ui.plat.titlebar_inset().max(12.0) };
        ui.draw.text_elided(rect(head.x + inset, head.y, (head.w - inset - 44.0).max(0.0), head.h), p.name().text, T11.weight(600), t.text_1, Align::Left, Elide::End);
        let b = rect(head.r() - 34.0, head.cy() - 11.0, 22.0, 22.0);
        let back = IconButton::new("layout", Caption::keyed("dock", tr("shell.dock_back").text)).at(b).show(ui).clicked;
        let mut own = self.floats.remove(&p).unwrap_or_default();
        let s = &mut self.s;
        match p {
            PanelId::Browser => own.browser.ui(ui, s, r, View::All),
            PanelId::Inspector => own.inspector.ui(ui, s, r, Width::Narrow),
            PanelId::Nodes => own.nodes.ui(ui, s, r),
            PanelId::Scopes => own.scopes.ui(ui, s, r),
            PanelId::Keyframes => own.keyframes.ui(ui, s, r),
            PanelId::Mixer => own.mixer.ui(ui, s, r),
            PanelId::Loudness => own.loudness.ui(ui, s, r),
            PanelId::Meters => own.meters.ui(ui, s, r),
            PanelId::Queue => own.queue.ui(ui, s, r),
            PanelId::History => own.history.ui(ui, s, r),
            PanelId::Assemble => own.assemble.ui(ui, s, r),
            PanelId::Viewer | PanelId::Timeline | PanelId::Shots | PanelId::Extensions => {}
        }
        self.floats.insert(p, own);
        back
    }
    /// Content of the second window (4.11). Same session, other arrangement.
    fn second(&mut self, ui: &mut Ui, full: Rect, layout: &mut Second) {
        let t = ui.theme;
        let mut own = self.second.take().unwrap_or_default();
        // it can be on any of them
        let light = self.s.win.displays.iter().any(|d| d.headroom > 1.02);
        ui.draw.rect(full, t.bg_app);
        let mut r = full;
        let head = r.cut_t(32.0);
        ui.draw.rect(head, t.bg_header);
        ui.title_bar(head);
        let inset = if ui.plat.fullscreen() { 12.0 } else { ui.plat.titlebar_inset().max(12.0) };
        let title = tr("second.title");
        let w = ui.draw.text.width(title.text, T11.weight(600)).ceil();
        ui.draw.text_in(rect(head.x + inset, head.y, w, head.h), title.text, T11.weight(600), t.text_1, Align::Left);
        let names = [
            ("reference", "second.reference", "viewer_single"),
            ("scopes", "panel.scopes", "scope_waveform"),
            ("grade", "second.grade", "wheels"),
            ("media", "page.media", "grid_view"),
            ("mixer", "panel.mixer", "mixer"),
        ];
        let items: Vec<Choice> = names.iter().map(|n| Choice { key: n.0, text: tr(n.1).text, icon: n.2, reason: None, sub: "", curve: &[] }).collect();
        let tabs = rect(head.x + inset + w + 16.0, head.y + 2.0, (head.r() - head.x - inset - w - 16.0 - 40.0).max(0.0), 28.0);
        let mut i = *layout as usize;
        Tabs::new(title, &items).show(ui, tabs, &mut i);
        *layout = Second::ALL[i.min(Second::ALL.len() - 1)];
        // this window's, not the main one's
        let b = rect(head.r() - 34.0, head.cy() - 11.0, 22.0, 22.0);
        if IconButton::new("fullscreen", Caption::keyed("full_screen", tr("displays.full_screen").text)).at(b).show(ui).clicked {
            ui.plat.toggle_fullscreen();
        }
        let tall = r.h > r.w;
        match layout {
            Second::Reference => {
                self.panels.viewer.reference(ui, &mut self.s, r, light, None);
            }
            Second::Scopes | Second::Grade => {
                let pic = if tall {
                    r.cut_t((r.w * 9.0 / 16.0).round())
                } else {
                    let p = r.cut_l((r.w * 0.6).round());
                    r.cut_l(1.0);
                    p
                };
                self.panels.viewer.reference(ui, &mut self.s, pic, light, None);
                let info = r.cut_t(28.0);
                bars::info(&mut self.s, ui, info);
                if *layout == Second::Scopes {
                    own.scopes.ui(ui, &mut self.s, r);
                } else {
                    let nodes = r.cut_t((r.h * 520.0 / 1251.0).round());
                    r.cut_t(1.0);
                    let keys = r.cut_t((r.h * 340.0 / 730.0).round());
                    r.cut_t(1.0);
                    own.nodes.ui(ui, &mut self.s, nodes);
                    own.keyframes.ui(ui, &mut self.s, keys);
                    own.inspector.ui(ui, &mut self.s, r, Width::Narrow);
                }
            }
            Second::Media => own.browser.ui(ui, &mut self.s, r, View::Pool),
            Second::Mixer => {
                let l = if tall {
                    let l = r.cut_t(360.0);
                    r.cut_t(1.0);
                    l
                } else {
                    let l = r.cut_r(420.0);
                    r.cut_r(1.0);
                    l
                };
                own.loudness.ui(ui, &mut self.s, l);
                own.mixer.ui(ui, &mut self.s, r);
            }
        }
        self.second = Some(own);
    }
    /// Last call before the process ends: everything is on disk when this returns.
    pub fn quit(&mut self, ui: &mut Ui) {
        // the person has already been asked (may_quit); the window closes when the encoder has let go
        self.s.app.engine.exporter.close();
        // (a camera that is still connected, whatever way this came: what it took ends with the process)
        self.s.app.engine.tether.end();
        if self.s.real {
            let looked = self.s.app.engine.doc.untouched() == Some(pn_model::Unsaved::Older);
            if !self.s.files.read_only && !self.s.f.p.path.is_empty() && self.s.files.unsaved() && self.s.prefs.autosave && !looked {
                self.s.files.save(None);
            }
            self.s.files.last_steps();
            self.s.files.write(layout_file(), ui.persist.save().into_bytes());
            self.s.keep_view();
            self.s.files.clean();
            self.s.files.flush(std::time::Duration::from_secs(10));
        }
        self.s.app.engine.playback.pause();
        self.s.app.engine.exporter.shutdown(pn_engine::LET_GO);
    }
}
/// Where the panels of the window are remembered.
pub fn layout_file() -> std::path::PathBuf {
    pn_base::support_dir().join("layout.txt")
}
/// The dock whose form of a panel fits a whole page.
fn max_dock(page: Page, p: PanelId) -> Dock {
    match p {
        PanelId::Inspector if page == Page::Color => "CO5",
        PanelId::Viewer if page == Page::Color => "CO2",
        PanelId::Browser if page == Page::Media => "ME4",
        _ => layout::home_dock(page, p).unwrap_or("MAX"),
    }
}
/// All pages in order, for tests and screenshots.
pub fn pages() -> [Page; 8] {
    PAGES
}
/// The toggles of the state cluster.
pub fn cluster() -> &'static [&'static str] {
    &CLUSTER
}
