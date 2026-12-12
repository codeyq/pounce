//! Panels, docks and guests (4.4): a page is a fixed tree of docks; a panel that has no dock on a page opens there as a guest on its own side
//! (G-94) and leaves without a trace. Only view state lives here, in `ui.persist`; nothing changes what is selected or played (G-13).
use crate::session::{PAGES, Page, Session};
use pn_ui::i18n::{Entry, Tr, tr};
use pn_ui::prelude::*;

pub const STRINGS: &[Entry] = &[
    ("layout.page_needs", "The page needs this panel", "此页面需要这个面板"),
    (
        "layout.no_timeline_here",
        "Level meters stand beside the timeline, which this page does not show",
        "电平显示在时间线旁，此页面没有时间线",
    ),
    ("layout.no_time_here", "Photos have no timeline and no sound", "照片没有时间线和声音"),
    ("layout.only_color", "Only on the Colour page", "仅在调色页"),
    ("layout.last_page", "One page stays", "至少保留一个页面"),
    ("layout.all_pages", "Every page is shown", "所有页面都已显示"),
];

/// One of each (4.4).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum PanelId {
    Browser,
    Viewer,
    Inspector,
    Timeline,
    Shots,
    Nodes,
    Scopes,
    Keyframes,
    Mixer,
    Loudness,
    Meters,
    Queue,
    History,
    Assemble,
    /// Panels of others (script-panels): pages that the helper draws, held back with scripts (`offered`).
    Extensions,
}
use PanelId::*;
pub const ALL: [PanelId; 15] =
    [Browser, Viewer, Inspector, Timeline, Shots, Nodes, Scopes, Keyframes, Mixer, Loudness, Meters, Queue, History, Assemble, Extensions];
/// Panels that commands show and hide, in the order of ⌥⌘1 to ⌥⌘9 and the panel menu. (Those after the ninth have no key.)
pub const COMMANDS: [PanelId; 13] = [Browser, Inspector, Timeline, Nodes, Scopes, Keyframes, Mixer, Queue, History, Loudness, Meters, Assemble, Extensions];
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Where {
    Left,
    Right,
    Bottom,
    Middle,
}
impl PanelId {
    pub fn id(self) -> &'static str {
        [
            "browser",
            "viewer",
            "inspector",
            "timeline",
            "shots",
            "nodes",
            "scopes",
            "keyframes",
            "mixer",
            "loudness",
            "meters",
            "queue",
            "history",
            "assemble",
            "extensions",
        ][self as usize]
    }
    pub fn parse(s: &str) -> Option<PanelId> {
        ALL.into_iter().find(|p| p.id() == s)
    }
    pub fn name(self) -> Tr {
        tr(match self {
            Browser => "panel.browser",
            Viewer => "panel.viewer",
            Inspector => "panel.inspector",
            Timeline => "panel.timeline",
            Shots => "panel.shots",
            Nodes => "panel.nodes",
            Scopes => "panel.scopes",
            Keyframes => "panel.keyframes",
            Mixer => "panel.mixer",
            Loudness => "panel.loudness",
            Meters => "panel.meters",
            Queue => "panel.queue",
            History => "panel.history",
            Assemble => "panel.assemble",
            Extensions => "panel.extensions",
        })
    }
    pub fn icon(self) -> &'static str {
        match self {
            Browser => "panel_left",
            Viewer => "viewer_single",
            Inspector => "sliders",
            Timeline => "timeline",
            Shots => "filmstrip",
            Nodes => "node_layer",
            Scopes => "scope_waveform",
            Keyframes => "keyframe",
            Mixer => "mixer",
            Loudness => "loudness",
            Meters => "meters",
            Queue => "queue",
            History => "history",
            Assemble => "film",
            Extensions => "plugin",
        }
    }
    /// Command that shows and hides it.
    pub fn command(self) -> &'static str {
        match self {
            Browser => "panel.browser",
            Inspector => "panel.inspector",
            Timeline | Shots => "panel.timeline",
            Nodes => "panel.nodes",
            Scopes => "panel.scopes",
            Keyframes => "panel.keyframes",
            Mixer => "panel.mixer",
            Loudness => "panel.loudness",
            Meters => "panel.meters",
            Queue => "panel.queue",
            History => "panel.history",
            Assemble => "panel.assemble",
            Extensions => "panel.extensions",
            Viewer => "viewer.cinema",
        }
    }
    /// This version has it (`pn_commands::doors::HELD`): while panels of others are held back the panel and its
    /// command are not offered anywhere, as the sections of the application's Inspector are not (outside.rs).
    pub fn offered(self) -> bool {
        self != Extensions || !pn_commands::doors::held(pn_commands::doors::Door::Panels)
    }
    /// Its side on every page (G-94).
    pub fn side(self) -> Where {
        match self {
            Browser | Queue | History | Assemble | Shots => Where::Left,
            Nodes | Scopes | Keyframes | Loudness | Inspector | Meters | Extensions => Where::Right,
            Timeline | Mixer => Where::Bottom,
            Viewer => Where::Middle,
        }
    }
}
/// A dock: its name in 4.5 to 4.9.
pub type Dock = &'static str;
thread_local! {
    static BESIDE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// Loudness stands beside the mixer of the Audio page: its strips leave the room. A matter of the window now, not of what is kept.
pub fn set_beside(on: bool) {
    BESIDE.set(on)
}
pub fn beside() -> bool {
    BESIDE.get()
}
thread_local! {
    static TALL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// The panels are laid out for a picture that is higher than wide (`vertical`): other splits hold them. A matter of the window now.
pub fn set_tall(on: bool) {
    TALL.set(on)
}
pub fn tall() -> bool {
    TALL.get()
}
/// What the strips have to leave free.
pub const BESIDE_W: f32 = 420.0;
/// Panels at home in a dock, in tab order.
pub fn home(d: Dock) -> &'static [PanelId] {
    match d {
        "ME1" | "ME2" | "ME4" | "ED1" | "PH1" | "CU1" => &[Browser],
        "ME3" | "ED2" | "CO2" | "AU2" | "DE2" | "PH2" | "CU2" | "CM2" => &[Viewer],
        "ME5" | "ED4" | "CO5" | "DE3" | "PH3" | "CM4" => &[Inspector],
        "ED6" | "AU1" | "DE4" | "CU6" => &[Timeline],
        "ED7" => &[Meters],
        "CO1" | "PH4" => &[Shots],
        "CO3" | "CM3" => &[Nodes],
        "CO4" => &[Scopes],
        "CO7" | "CM7" => &[Keyframes],
        "AU3" if beside() => &[Inspector],
        "AU3" => &[Inspector, Loudness],
        "AU5" if beside() => &[Loudness],
        "AU4" => &[Mixer],
        "DE1" => &[Queue],
        _ => &[],
    }
}
/// Dock of a panel that belongs to the page.
pub fn home_dock(page: Page, p: PanelId) -> Option<Dock> {
    let docks: &[Dock] = match page {
        Page::Media => &["ME1", "ME3", "ME5"],
        Page::Edit => &["ED1", "ED2", "ED4", "ED6", "ED7"],
        Page::Color => &["CO1", "CO2", "CO3", "CO4", "CO5", "CO7"],
        Page::Audio => &["AU1", "AU2", "AU3", "AU4", "AU5"],
        Page::Deliver => &["DE1", "DE2", "DE3", "DE4"],
        Page::Photo => &["PH1", "PH2", "PH3", "PH4"],
        Page::Cut => &["CU1", "CU2", "CU6"],
        Page::Compose => &["CM2", "CM3", "CM4", "CM7"],
    };
    docks.iter().copied().find(|d| home(d).contains(&p))
}
/// Dock where a panel opens as a guest (table of 4.4).
pub fn guest_dock(page: Page, p: PanelId) -> Option<Dock> {
    let row = match (p.side(), p) {
        (_, Shots | Viewer) => return None,
        // (photos have no time)
        (_, Timeline | Mixer | Keyframes | Loudness) if page == Page::Photo => return None,
        (_, Meters) => return matches!(page, Page::Audio | Page::Deliver).then_some("MG"),
        (Where::Left, _) => ["ME1", "ED1", "CG1", "AG1", "DE1", "PH1", "CU1", "CM1"],
        (Where::Right, _) => ["ME5", "ED4", "CO3", "AU3", "DE3", "PH3", "CU4", "CM4"],
        _ => ["ME4", "ED6", "CG2", "AU4", "DE4", "PH4", "CU6", "CM6"],
    };
    Some(row[page as usize])
}
/// Split and pane whose collapse hides a dock.
fn pane(d: Dock) -> Option<(&'static str, usize)> {
    Some(match d {
        "ME1" if tall() => ("media.v.main", 0),
        "ME3" if tall() => ("media.v", 1),
        "ME5" if tall() => ("media.v.main", 2),
        "ED1" if tall() => ("edit.v.main", 0),
        "ED4" if tall() => ("edit.v.main", 1),
        "ED7" if tall() => ("edit.v.time", 1),
        "DE1" if tall() => ("deliver.v.main", 0),
        "DE3" if tall() => ("deliver.v.main", 1),
        "DE4" if tall() => ("deliver.v.rows", 1),
        "ME1" => ("media.main", 0),
        "ME3" => ("media.main", 2),
        "ME5" => ("media.main", 3),
        "ED1" => ("edit.main", 0),
        "ED4" => ("edit.main", 2),
        "ED7" => ("edit.time", 1),
        "CO1" => ("color.stage", 0),
        "CO5" => ("color.rows", 1),
        "CO7" => ("color.desk", 1),
        "AU4" => ("audio.rows", 1),
        "AU5" => ("audio.mix", 1),
        "DE1" => ("deliver.main", 0),
        "DE3" => ("deliver.main", 2),
        "DE4" => ("deliver.rows", 1),
        "PH1" => ("photo.main", 0),
        "PH3" => ("photo.main", 2),
        "PH4" => ("photo.rows", 1),
        "CU1" => ("cut.main", 0),
        "CM4" => ("compose.main", 1),
        "CM7" => ("compose.low", 1),
        _ => return None,
    })
}
fn key(page: Page, d: Dock, what: &str) -> String {
    format!("dock/{}/{d}/{what}", page.id())
}
/// Guests of a dock, in the order they came.
pub fn guests(ui: &Ui, page: Page, d: Dock) -> Vec<PanelId> {
    let h = home(d);
    // (one that this version holds back stays out, also where a layout of another version put it)
    ui.persist.get(&key(page, d, "guests")).unwrap_or("").split(',').filter_map(PanelId::parse).filter(|p| !h.contains(p) && p.offered()).collect()
}
fn set_guests(ui: &mut Ui, page: Page, d: Dock, v: &[PanelId]) {
    let k = key(page, d, "guests");
    if v.is_empty() {
        ui.persist.remove(&k);
        ui.persist.remove(&key(page, d, "active"));
    } else {
        ui.persist.set(&k, v.iter().map(|p| p.id()).collect::<Vec<_>>().join(","));
    }
    ui.relayout();
}
/// A panel at home on the page that was dragged to another dock of its side.
fn away(ui: &Ui, page: Page, p: PanelId) -> bool {
    home_dock(page, p).is_some_and(|d| ui.persist.bool(&key(page, d, &format!("away.{}", p.id()))).unwrap_or(false))
}
/// All panels of a dock as tabs.
pub fn tabs(ui: &Ui, page: Page, d: Dock) -> Vec<PanelId> {
    let mut v: Vec<PanelId> = home(d).iter().copied().filter(|p| !away(ui, page, *p)).collect();
    v.extend(guests(ui, page, d));
    v
}
/// Nothing is left in a dock: its neighbours get the space.
pub fn empty(ui: &Ui, page: Page, d: Dock) -> bool {
    tabs(ui, page, d).is_empty()
}
/// Docks of its side that a panel can be dragged to on a page.
pub fn docks_for(page: Page, p: PanelId) -> &'static [Dock] {
    match (page, p) {
        (Page::Color, Nodes | Scopes | Keyframes | Loudness | Extensions) => &["CO3", "CO4", "CO7"],
        (Page::Audio, Mixer) => &["AU1", "AU4"],
        _ => &[],
    }
}
/// Drags a panel to another dock of its side, for this page (4.4). False when it may not go there.
pub fn move_to(ui: &mut Ui, page: Page, p: PanelId, d: Dock) -> bool {
    let Some(from) = dock_of(ui, page, p) else { return false };
    if from == d || !docks_for(page, p).contains(&d) {
        return false;
    }
    if !home(from).contains(&p) {
        let g: Vec<PanelId> = guests(ui, page, from).into_iter().filter(|x| *x != p).collect();
        set_guests(ui, page, from, &g);
    }
    let home_key = home_dock(page, p).map(|h| key(page, h, &format!("away.{}", p.id())));
    if home_dock(page, p) == Some(d) {
        // back where it came from
        if let Some(k) = home_key {
            ui.persist.remove(&k);
        }
    } else {
        if let Some(k) = home_key {
            ui.persist.set_bool(&k, true);
        }
        let mut g = guests(ui, page, d);
        g.push(p);
        set_guests(ui, page, d, &g);
    }
    set_active(ui, page, d, p);
    set_collapsed(ui, page, d, false);
    true
}
/// The tab that is shown.
pub fn active(ui: &Ui, page: Page, d: Dock) -> Option<PanelId> {
    let t = tabs(ui, page, d);
    let a = ui.persist.get(&key(page, d, "active")).and_then(PanelId::parse);
    a.filter(|a| t.contains(a)).or(t.first().copied())
}
pub fn set_active(ui: &mut Ui, page: Page, d: Dock, p: PanelId) {
    let k = key(page, d, "active");
    ui.persist.set(&k, p.id());
    ui.relayout();
}
/// Docks that share a side: hidden, they leave a rail and give their space to the neighbour.
const SHARED: [(Page, Dock); 3] = [(Page::Color, "CO3"), (Page::Color, "CO4"), (Page::Audio, "AU3")];
pub fn collapsed(ui: &Ui, page: Page, d: Dock) -> bool {
    match pane(d) {
        Some((k, i)) => Split::is_collapsed(ui, k, i),
        None => ui.persist.bool(&key(page, d, "hidden")).unwrap_or(false),
    }
}
pub fn set_collapsed(ui: &mut Ui, page: Page, d: Dock, on: bool) {
    match pane(d) {
        Some((k, i)) => Split::set_collapsed(ui, k, i, on),
        None if !SHARED.contains(&(page, d)) => return,
        None if on => ui.persist.set_bool(&key(page, d, "hidden"), true),
        None => ui.persist.remove(&key(page, d, "hidden")),
    }
    ui.relayout();
}
/// Dock that holds a panel on a page now: where it is at home or a guest.
pub fn dock_of(ui: &Ui, page: Page, p: PanelId) -> Option<Dock> {
    if let Some(h) = home_dock(page, p).filter(|_| !away(ui, page, p)) {
        return Some(h);
    }
    let near = guest_dock(page, p);
    docks_for(page, p).iter().copied().chain(near).find(|d| guests(ui, page, d).contains(&p))
}
/// The panel can be seen on the page.
pub fn shown(ui: &Ui, page: Page, p: PanelId) -> bool {
    dock_of(ui, page, p).is_some_and(|d| active(ui, page, d) == Some(p) && !collapsed(ui, page, d))
}
/// Why a panel cannot be shown or hidden on a page.
pub fn reason(page: Page, p: PanelId) -> Option<&'static str> {
    match (home_dock(page, p), p) {
        _ if !p.offered() => Some(tr("held.title").text),
        (Some(d), _) if pane(d).is_none() && !SHARED.contains(&(page, d)) => Some(tr("layout.page_needs").text),
        (None, Meters) if guest_dock(page, Meters).is_none() => Some(tr("layout.no_timeline_here").text),
        (None, Timeline | Mixer | Keyframes | Loudness) if page == Page::Photo => Some(tr("layout.no_time_here").text),
        (None, Shots) => Some(tr("layout.only_color").text),
        _ => None,
    }
}
/// Show a panel on a page, opening it as a guest if it has no dock there.
pub fn show(ui: &mut Ui, page: Page, p: PanelId) {
    if !p.offered() {
        return;
    }
    let Some(d) = dock_of(ui, page, p).or(home_dock(page, p)).or(guest_dock(page, p)) else { return };
    if !home(d).contains(&p) {
        let mut g = guests(ui, page, d);
        if !g.contains(&p) {
            g.push(p);
            set_guests(ui, page, d, &g);
        }
    }
    set_active(ui, page, d, p);
    if collapsed(ui, page, d) {
        set_collapsed(ui, page, d, false);
    }
    // one of each: what is shown here has no window of its own
    if floating(ui, p) {
        ui.persist.remove(&float_key(p));
    }
}
pub fn hide(ui: &mut Ui, page: Page, p: PanelId) {
    let Some(d) = dock_of(ui, page, p) else { return };
    if !home(d).contains(&p) {
        let g: Vec<PanelId> = guests(ui, page, d).into_iter().filter(|x| *x != p).collect();
        set_guests(ui, page, d, &g);
        if let Some(h) = home_dock(page, p) {
            // it goes home and is hidden there
            ui.persist.remove(&key(page, h, &format!("away.{}", p.id())));
            set_collapsed(ui, page, h, true);
        }
    } else if tabs(ui, page, d).len() > 1 && active(ui, page, d) == Some(p) {
        // another tab of the dock stays
        if let Some(o) = tabs(ui, page, d).into_iter().find(|x| *x != p) {
            set_active(ui, page, d, o);
        }
    } else {
        set_collapsed(ui, page, d, true);
    }
}
/// The panel command: hidden or behind another tab → shown, shown → hidden.
pub fn toggle(ui: &mut Ui, page: Page, p: PanelId) {
    if floating(ui, p) {
        float(ui, p, false)
    } else if shown(ui, page, p) {
        hide(ui, page, p)
    } else {
        show(ui, page, p)
    }
}
/// ⌥⌘0: sizes, guests and tabs of a page as delivered; what has a window of its own comes back.
pub fn reset(ui: &mut Ui, page: Page) {
    for p in FLOATS.into_iter().filter(|p| floating(ui, *p)).collect::<Vec<_>>() {
        float(ui, p, false)
    }
    ui.persist.remove_prefix(&format!("dock/{}/", page.id()));
    ui.persist.remove_prefix(&format!("split/{}.", page.id()));
    ui.relayout();
}
// ------------------------------------------------------------------ panels in windows of their own (ui-workspaces)
pub const FLOATS: [PanelId; 11] = [Browser, Inspector, Nodes, Scopes, Keyframes, Mixer, Loudness, Meters, Queue, History, Assemble];
const FLOAT: &str = "layout/float/";
fn float_key(p: PanelId) -> String {
    format!("{FLOAT}{}", p.id())
}
pub fn floating(ui: &Ui, p: PanelId) -> bool {
    any_floating(ui) && ui.persist.get(&float_key(p)).is_some()
}
/// Has any panel a window of its own? Asked on every frame: one look into the map.
pub fn any_floating(ui: &Ui) -> bool {
    ui.persist.has_prefix(FLOAT)
}
/// A panel gets a window of its own and leaves the pages that showed it, those that need it but these; or it goes back to them.
pub fn float(ui: &mut Ui, p: PanelId, on: bool) {
    if on == floating(ui, p) || on && !FLOATS.contains(&p) {
        return;
    }
    if on {
        let from: Vec<Page> = PAGES.into_iter().filter(|g| reason(*g, p).is_none() && shown(ui, *g, p)).collect();
        for g in &from {
            hide(ui, *g, p)
        }
        ui.persist.set(&float_key(p), from.iter().map(|g| g.id()).collect::<Vec<_>>().join(","));
    } else {
        let from: Vec<Page> = ui.persist.get(&float_key(p)).unwrap_or("").split(',').filter_map(Page::parse).collect();
        ui.persist.remove(&float_key(p));
        for g in from {
            show(ui, g, p)
        }
    }
    ui.relayout();
}
// ------------------------------------------------------------------ pages that are not shown (ui-workspaces)
const HIDDEN_PAGES: &str = "layout/hidden_pages";
pub fn page_hidden(ui: &Ui, p: Page) -> bool {
    ui.persist.get(HIDDEN_PAGES).map_or(p.for_some(), |v| v.split(',').any(|x| x == p.id()))
}
/// Pages in the page bar: those that are not hidden, and the one that is open.
pub fn pages_shown(ui: &Ui, open: Page) -> Vec<Page> {
    PAGES.into_iter().filter(|p| *p == open || !page_hidden(ui, *p)).collect()
}
/// Takes a page out of the page bar, or puts it back. One stays.
pub fn hide_page(ui: &mut Ui, p: Page, on: bool) -> Result<(), &'static str> {
    let mut v: Vec<Page> = PAGES.into_iter().filter(|x| page_hidden(ui, *x)).collect();
    if on == v.contains(&p) {
        return Ok(());
    }
    if on && v.len() + 1 == PAGES.len() {
        return Err(tr("layout.last_page").text);
    }
    if on { v.push(p) } else { v.retain(|x| *x != p) }
    // (as they come: nothing is kept)
    if PAGES.into_iter().all(|x| v.contains(&x) == x.for_some()) {
        ui.persist.remove(HIDDEN_PAGES)
    } else {
        ui.persist.set(HIDDEN_PAGES, v.iter().map(|x| x.id()).collect::<Vec<_>>().join(","))
    }
    ui.relayout();
    Ok(())
}
/// Page whose guests a page shows: for tests.
pub fn pages() -> [Page; 8] {
    PAGES
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_panel_has_a_place_on_every_page() {
        for page in PAGES {
            for p in COMMANDS {
                let placed = home_dock(page, p).is_some() || guest_dock(page, p).is_some();
                assert!(placed || reason(page, p).is_some(), "{page:?} {p:?}");
            }
        }
        assert_eq!(guest_dock(Page::Color, History), Some("CG1"));
        assert_eq!(guest_dock(Page::Audio, Queue), Some("AG1"));
        assert_eq!(guest_dock(Page::Edit, Nodes), Some("ED4"));
        assert_eq!(home_dock(Page::Audio, Loudness), Some("AU3"));
    }
    #[test]
    fn panels_move_between_docks_of_their_side() {
        let mut ui = Ui::new(Box::<HeadlessPlatform>::default());
        let (ui, c) = (&mut ui, Page::Color);
        let before = ui.persist.clone();
        assert!(move_to(ui, c, Scopes, "CO3"));
        assert_eq!(tabs(ui, c, "CO3"), [Nodes, Scopes]);
        assert!(empty(ui, c, "CO4") && shown(ui, c, Scopes) && !shown(ui, c, Nodes));
        // the command works where the panel is
        toggle(ui, c, Nodes);
        assert!(shown(ui, c, Nodes));
        assert!(!move_to(ui, c, Scopes, "CO3"), "already there");
        assert!(!move_to(ui, c, Scopes, "ED1"), "not its side");
        assert!(move_to(ui, c, Scopes, "CO7") && tabs(ui, c, "CO7") == [Keyframes, Scopes]);
        assert!(move_to(ui, c, Scopes, "CO4"));
        assert_eq!(tabs(ui, c, "CO4"), [Scopes]);
        reset(ui, c);
        assert_eq!(ui.persist.save(), before.save());
        move_to(ui, c, Scopes, "CO3");
        toggle(ui, c, Scopes);
        assert!(!shown(ui, c, Scopes));
        toggle(ui, c, Scopes);
        assert!(shown(ui, c, Scopes) && tabs(ui, c, "CO4") == [Scopes]);
        assert!(move_to(ui, Page::Audio, Mixer, "AU1") && empty(ui, Page::Audio, "AU4"));
    }
    #[test]
    fn guests_come_and_go_without_a_trace() {
        let mut ui = Ui::new(Box::<HeadlessPlatform>::default());
        let before = ui.persist.clone();
        toggle(&mut ui, Page::Edit, History);
        assert!(shown(&ui, Page::Edit, History) && !shown(&ui, Page::Edit, Browser));
        assert_eq!(tabs(&ui, Page::Edit, "ED1"), [Browser, History]);
        toggle(&mut ui, Page::Edit, Browser);
        assert!(shown(&ui, Page::Edit, Browser));
        toggle(&mut ui, Page::Edit, History);
        toggle(&mut ui, Page::Edit, History);
        assert_eq!(ui.persist.save(), before.save(), "without a trace");
        // a panel at home collapses to its rail and comes back
        toggle(&mut ui, Page::Edit, Inspector);
        assert!(!shown(&ui, Page::Edit, Inspector));
        toggle(&mut ui, Page::Edit, Inspector);
        assert!(shown(&ui, Page::Edit, Inspector));
        // tabs of one dock, or beside the mixer
        set_beside(true);
        assert!(home_dock(Page::Audio, Loudness) == Some("AU5") && tabs(&ui, Page::Audio, "AU3") == [Inspector]);
        assert!(shown(&ui, Page::Audio, Loudness) && shown(&ui, Page::Audio, Inspector));
        toggle(&mut ui, Page::Audio, Loudness);
        assert!(!shown(&ui, Page::Audio, Loudness) && shown(&ui, Page::Audio, Inspector));
        toggle(&mut ui, Page::Audio, Loudness);
        assert!(shown(&ui, Page::Audio, Loudness));
        set_beside(false);
        assert!(empty(&ui, Page::Audio, "AU5") && tabs(&ui, Page::Audio, "AU3") == [Inspector, Loudness]);
        assert!(!shown(&ui, Page::Audio, Loudness));
        toggle(&mut ui, Page::Audio, Loudness);
        assert!(shown(&ui, Page::Audio, Loudness) && !shown(&ui, Page::Audio, Inspector));
        reset(&mut ui, Page::Audio);
        assert!(shown(&ui, Page::Audio, Inspector));
    }
}

/// Whether the panels are laid out for a picture that is higher than wide: that of the open timeline, without one that of the source that is shown. It is
/// switched off for this Mac by `view.verticalLayout`.
pub fn vertical(ui: &Ui, s: &Session) -> bool {
    wants_vertical(ui) && shape(s) < 1.0
}
pub fn wants_vertical(ui: &Ui) -> bool {
    ui.persist.bool("layout/vertical").unwrap_or(true)
}
/// Width of the picture over its height.
pub fn shape(s: &Session) -> f64 {
    if let Some(q) = s.seq() {
        return q.width as f64 / q.height.max(1) as f64;
    }
    let v = s.f.p.media.get(&s.source.media).and_then(|m| m.info.video.first());
    v.filter(|v| v.width > 0 && v.height > 0).map_or(16.0 / 9.0, |v| v.width as f64 * v.par.max(0.01) as f64 / v.height as f64)
}
