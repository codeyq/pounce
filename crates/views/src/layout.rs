//! Panels, docks and guests (4.4): a page is a fixed tree of docks; a panel that has no dock on a page opens there as a guest on its own side
//! (G-94) and leaves without a trace. Only view state lives here, in `ui.persist`; nothing changes what is selected or played (G-13).
use crate::session::{PAGES, Page};
use pn_ui::i18n::{Entry, Tr, tr};
use pn_ui::prelude::*;

pub const STRINGS: &[Entry] = &[
    ("layout.page_needs", "The page needs this panel", "此页面需要这个面板"),
    (
        "layout.no_timeline_here",
        "Level meters stand beside the timeline, which this page does not show",
        "电平显示在时间线旁，此页面没有时间线",
    ),
    ("layout.only_color", "Only on the Color page", "仅在调色页"),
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
}
use PanelId::*;
pub const ALL: [PanelId; 14] =
    [Browser, Viewer, Inspector, Timeline, Shots, Nodes, Scopes, Keyframes, Mixer, Loudness, Meters, Queue, History, Assemble];
/// Panels that commands show and hide, in the order of ⌥⌘1 to ⌥⌘9 and the panel menu.
pub const COMMANDS: [PanelId; 12] = [Browser, Inspector, Timeline, Nodes, Scopes, Keyframes, Mixer, Queue, History, Loudness, Meters, Assemble];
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
            Viewer => "viewer.cinema",
        }
    }
    /// Its side on every page (G-94).
    pub fn side(self) -> Where {
        match self {
            Browser | Queue | History | Assemble | Shots => Where::Left,
            Nodes | Scopes | Keyframes | Loudness | Inspector | Meters => Where::Right,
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
/// What the strips have to leave free.
pub const BESIDE_W: f32 = 420.0;
/// Panels at home in a dock, in tab order.
pub fn home(d: Dock) -> &'static [PanelId] {
    match d {
        "ME1" | "ME2" | "ME4" | "ED1" => &[Browser],
        "ME3" | "ED2" | "CO2" | "AU2" | "DE2" => &[Viewer],
        "ME5" | "ED4" | "CO5" | "DE3" => &[Inspector],
        "ED6" | "AU1" | "DE4" => &[Timeline],
        "ED7" => &[Meters],
        "CO1" => &[Shots],
        "CO3" => &[Nodes],
        "CO4" => &[Scopes],
        "CO7" => &[Keyframes],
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
    };
    docks.iter().copied().find(|d| home(d).contains(&p))
}
/// Dock where a panel opens as a guest (table of 4.4).
pub fn guest_dock(page: Page, p: PanelId) -> Option<Dock> {
    let row = match (p.side(), p) {
        (_, Shots | Viewer) => return None,
        (_, Meters) => return matches!(page, Page::Audio | Page::Deliver).then_some("MG"),
        (Where::Left, _) => ["ME1", "ED1", "CG1", "AG1", "DE1"],
        (Where::Right, _) => ["ME5", "ED4", "CO3", "AU3", "DE3"],
        _ => ["ME4", "ED6", "CG2", "AU4", "DE4"],
    };
    Some(row[page as usize])
}
/// Split and pane whose collapse hides a dock.
fn pane(d: Dock) -> Option<(&'static str, usize)> {
    Some(match d {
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
        _ => return None,
    })
}
fn key(page: Page, d: Dock, what: &str) -> String {
    format!("dock/{}/{d}/{what}", page.id())
}
/// Guests of a dock, in the order they came.
pub fn guests(ui: &Ui, page: Page, d: Dock) -> Vec<PanelId> {
    let h = home(d);
    ui.persist.get(&key(page, d, "guests")).unwrap_or("").split(',').filter_map(PanelId::parse).filter(|p| !h.contains(p)).collect()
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
        (Page::Color, Nodes | Scopes | Keyframes | Loudness) => &["CO3", "CO4", "CO7"],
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
        (Some(d), _) if pane(d).is_none() && !SHARED.contains(&(page, d)) => Some(tr("layout.page_needs").text),
        (None, Meters) if guest_dock(page, Meters).is_none() => Some(tr("layout.no_timeline_here").text),
        (None, Shots) => Some(tr("layout.only_color").text),
        _ => None,
    }
}
/// Show a panel on a page, opening it as a guest if it has no dock there.
pub fn show(ui: &mut Ui, page: Page, p: PanelId) {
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
    if shown(ui, page, p) { hide(ui, page, p) } else { show(ui, page, p) }
}
/// ⌥⌘0: sizes, guests and tabs of a page as delivered.
pub fn reset(ui: &mut Ui, page: Page) {
    ui.persist.remove_prefix(&format!("dock/{}/", page.id()));
    ui.persist.remove_prefix(&format!("split/{}.", page.id()));
    ui.relayout();
}
/// Page whose guests a page shows: for tests.
pub fn pages() -> [Page; 5] {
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
