//! The Inspector (C-25): everything there is to know and to set about the target, as sections and parameter rows. One panel at two widths
//! (G-11): a column here, the desk of the Color page in `desk.rs`.
pub mod clip;
pub mod custom;
pub mod formulas;
pub mod fx;
pub mod gap;
pub mod grid;
pub mod header;
pub mod item;
pub mod multicam;
pub mod length;
pub mod nodes;
pub mod outline;
pub mod rules;
pub mod slots;
pub mod title;
pub mod transition;
pub mod why;
pub mod zones;

use crate::objects::*;
use crate::params::{Params, pins};
use crate::session::Session;
use grid::{Grid, TABS, Tab};
use pn_base::perf;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;

pub use why::requests;

pub const STRINGS: &[Entry] = &[
    ("inspector.all", "All", "全部"),
    ("inspector.video", "Video", "视频"),
    ("inspector.audio", "Audio", "音频"),
    ("inspector.nodes", "Nodes", "节点"),
    ("inspector.metadata", "Metadata", "元数据"),
    ("inspector.modified", "Modified only", "仅已修改"),
    ("inspector.find", "Find a parameter", "查找参数"),
    ("inspector.find_hint", "Parameter", "参数"),
    ("inspector.no_match", "No matches", "没有匹配项"),
    ("inspector.no_modified", "Nothing is modified", "没有已修改的参数"),
    ("inspector.clear", "Clear", "清除"),
    ("inspector.show_all", "Show all", "显示全部"),
    ("inspector.nothing", "No clip under the playhead", "播放头下没有片段"),
    ("inspector.no_common", "The selection has no common parameters", "所选对象没有共同参数"),
    ("inspector.no_tab", "The selection has none of these", "所选对象没有这些参数"),
    ("inspector.pinned", "Pinned", "固定"),
    ("inspector.presets", "Presets", "预设"),
    ("inspector.section", "Section", "段落"),
    ("inspector.nothing_off", "{n}: everything is at its default, there is nothing to disable", "{n}：全是默认值，没有可以停用的"),
    ("inspector.gone", "{n} is not there any more: there is nothing to type it for", "{n} 已不在，没有可以重新输入的地方"),
    ("inspector.no_enable", "This section cannot be disabled", "此段落不能停用"),
    ("inspector.offline", "The media file is missing", "媒体文件缺失"),
    ("inspector.open_all", "Open all sections", "展开全部段落"),
    ("inspector.close_all", "Close all sections", "收起全部段落"),
    ("inspector.default_open", "Sections as delivered", "恢复段落默认状态"),
    ("inspector.unpin_all", "Remove all pins", "移除全部固定项"),
];

/// The one Inspector at two widths (G-11): a column, or the desk of the Color page.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Width {
    Narrow,
    Wide,
}
#[derive(Default)]
pub struct Inspector {
    desk: crate::desk::Desk,
    find: String,
    finding: bool,
    modified: bool,
    /// The last press was in the pinned section: there Remove takes away the pin, not the keyframes.
    in_pins: bool,
    /// Subject that was brought into view last.
    shown: String,
    /// What the panel showed last, to keep the place of each target.
    target: String,
}
/// What something is being typed for, and what was chosen when that was seen last.
pub struct TypedOn {
    what: What,
    /// What it is called.
    name: String,
    chosen: (Option<Obj>, usize),
}
/// Once per pass, before the panels: an object that something is typed for stays in its panel until the field has settled; a choice that
/// somebody else made (no press: an agent, an undo) lets it settle. The playhead that goes on does not.
pub fn keep_typed(ui: &mut Ui, s: &mut Session) {
    use crate::layout::PanelId;
    let mine = [PanelId::Inspector, PanelId::Keyframes].iter().any(|p| s.win.rect_of(*p).is_some_and(|r| ui.typing_in(r)));
    if !mine {
        s.typed_on = None;
        return;
    }
    let chosen = (s.sel.lead.clone(), s.sel.len());
    // somebody else took it away: what was typed for it is for nothing, and is said
    let gone = s.typed_on.as_ref().is_some_and(|t| t.what != What::None && !t.what.is_there(s));
    if let Some(t) = s.typed_on.take_if(|_| gone) {
        let text = ui.edited_text().unwrap_or("").trim().to_string();
        if !text.is_empty() {
            let why = trf("inspector.gone", &[("n", &t.name)]);
            s.toast(ui, Toast::new(ToastKind::Warn, trf("ui.not_taken", &[("name", &ui.typing_name().to_string()), ("text", &text), ("why", &why)])));
        }
        // (the next object has a field in its place, with what is its own)
        ui.close_field(ui.typing_id());
        return;
    }
    match &mut s.typed_on {
        None => {
            let what = What::of(s);
            let name = if let What::Objects(_, v) = &what { v.first().map(|o| s.name(o)).unwrap_or_default() } else { String::new() };
            s.typed_on = Some(TypedOn { what, name, chosen })
        }
        Some(t) if t.chosen != chosen => {
            t.chosen = chosen;
            if !s.clip_follows() {
                ui.settle_soon();
            }
        }
        _ => {}
    }
}
/// Where a field was left with a refused text, to go back to it (G-43).
pub struct Left {
    no: u64,
    opened: u64,
    page: crate::session::Page,
    panel: Option<crate::layout::PanelId>,
    sel: Selection<Obj>,
    sub: Selection<Obj>,
    held: bool,
    /// What it was typed for, by name.
    name: String,
}
/// Once per pass, before the panels: a field was left; the press that left it has not acted yet.
pub fn remember_left(ui: &mut Ui, s: &mut Session) {
    if s.left.as_ref().is_some_and(|l| l.opened != s.f.opened) {
        s.left = None;
        ui.forget_left();
    }
    let Some((no, _, says)) = ui.refused_left() else { return };
    if s.left.as_ref().is_some_and(|l| l.no == no) {
        return;
    }
    s.notices.push(crate::win::Notice { kind: ToastKind::Warn, text: says.into(), at: pn_commands::versions::unix_now(), by: ui.done_for() });
    let mut sel = s.sel.clone();
    // what it was typed for, whatever was chosen meanwhile
    if let Some(What::Objects(_, v)) = s.typed_on.as_ref().map(|t| &t.what) {
        if sel.lead.as_ref() != v.first() {
            sel.set(v.iter().cloned());
            sel.lead = v.first().cloned();
            sel.anchor = v.first().cloned();
        }
    }
    let panel = ui.refused_at().and_then(|r| s.win.panel_at(r.center()));
    let name = sel.lead.as_ref().or(sel.iter().last()).map(|o| s.name(o)).unwrap_or_default();
    s.left = Some(Left { no, opened: s.f.opened, page: s.page, panel, sel, sub: s.sub.clone(), held: s.held, name });
}
/// The field that was left is opened again, with what was typed.
pub fn type_again(ui: &mut Ui, s: &mut Session) {
    let addr = ui.refused_left().map(|x| x.1.to_string()).unwrap_or_default();
    if let Some(l) = s.left.take() {
        use crate::layout::{self, PanelId};
        // what it was typed for may be gone by now
        let mut v: Vec<Obj> = l.sel.iter().cloned().collect();
        if v.is_empty() {
            v.extend(s.target_clip().map(|c| Obj::Clip(c.id)));
        }
        if !What::Objects(Kind::Clip, v).is_there(s) {
            ui.forget_left();
            let t = trf("inspector.gone", &[("n", &l.name)]);
            s.toast(ui, Toast::new(ToastKind::Warn, t));
            return;
        }
        crate::verbs::view::go_page(s, ui, l.page);
        s.win.max = None;
        (s.sel, s.sub, s.held) = (l.sel, l.sub, l.held);
        s.held |= !s.sel.is_empty();
        if let Some(p) = l.panel.filter(|p| !layout::shown(ui, l.page, *p)) {
            layout::show(ui, l.page, p);
        }
        if l.panel == Some(PanelId::Inspector) && l.page != crate::session::Page::Color {
            ui.persist.set(tab_of_page(s).0, "all");
            ui.post(ShowAll);
        }
    }
    if !addr.is_empty() && !addr.starts_with("ui:") {
        s.choose(&addr);
        ui.choose_subject(&addr);
    }
    ui.type_again();
}
/// What the Inspector shows.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    None,
    /// Objects of one kind, the lead first.
    Objects(Kind, Vec<Obj>),
}
impl What {
    /// What the panels of one object show: while something is typed into one of them, the object it is typed for.
    pub fn shown(s: &Session) -> What {
        s.typed_on.as_ref().map(|t| &t.what).filter(|w| w.is_there(s)).cloned().unwrap_or_else(|| What::of(s))
    }
    fn is_there(&self, s: &Session) -> bool {
        let What::Objects(_, v) = self else { return false };
        v.iter().all(|o| match o {
            Obj::Clip(i) | Obj::Cut(i, _) | Obj::Transition(i, _) => s.clip_ref(*i).is_some(),
            Obj::Track(i) => s.seq().is_some_and(|q| q.track(*i).is_some()),
            Obj::Media(i) => s.f.p.media.contains_key(i),
            Obj::Timeline(i) => s.f.p.sequences.contains_key(i),
            Obj::Marker(i) => s.seq().is_some_and(|q| q.markers.iter().any(|m| m.id == *i)),
            Obj::Job(i) => *i == 0 || s.job(*i).is_some(),
            _ => true,
        })
    }
    pub fn of(s: &Session) -> What {
        let Some(lead) = What::lead(s) else { return What::None };
        let k = lead.kind();
        let mut v = vec![lead.clone()];
        if s.sel.lead.as_ref().or(s.sel.iter().last()) == Some(&lead) {
            v.extend(s.sel.iter().filter(|o| o.kind() == k && **o != lead).cloned());
        }
        What::Objects(k, v)
    }
    /// The object it is about, the first of several: what the header and the hint line name (G-05).
    pub fn lead(s: &Session) -> Option<Obj> {
        let lead = s.sel.lead.clone().or_else(|| s.sel.iter().last().cloned());
        let kind = lead.as_ref().map(Obj::kind);
        // a part of a strip is the subject: the strip is what is worked on
        if !matches!(kind, Some(Kind::Track | Kind::Bus | Kind::Job)) {
            // (a timeline shows its main output itself: what is worked on in there leaves the panel as it is)
            let own = lead.as_ref().is_some_and(|l| s.shows(l, &Obj::Bus(0)));
            if let Some(id) = crate::audio::target_strip(s).filter(|id| !(own && *id == 0)) {
                return Some(s.seq().map_or(Obj::Bus(0), |q| crate::audio::strip_obj(q, id)));
            }
        }
        lead.or_else(|| s.clip_under_playhead().map(|c| Obj::Clip(c.id)))
    }
    pub fn key(&self) -> String {
        match self {
            What::None => String::new(),
            What::Objects(k, v) => format!("{k:?} {:?}", v.first()),
        }
    }
}
impl Inspector {
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect, width: Width) {
        if width == Width::Wide && s.sub.iter().last().is_none_or(|o| s.comp_of(o).is_none()) {
            return self.desk.ui(ui, s, area);
        }
        let _p = perf::scope("ui.inspector");
        if !ui.drain::<ShowAll>().is_empty() {
            (self.finding, self.modified) = (false, false);
            self.find.clear();
            // its section opens, also when it was the subject before
            self.shown.clear();
        }
        let what = What::shown(s);
        let has = tabs_of(s, &what);
        let items: Vec<Choice> = TABS
            .iter()
            .map(|t| {
                let (icon, name) = match t {
                    Tab::All => ("menu", tr("inspector.all")),
                    Tab::Video => ("film", tr("inspector.video")),
                    Tab::Audio => ("waveform", tr("inspector.audio")),
                    Tab::Nodes => ("node_layer", tr("inspector.nodes")),
                    Tab::Metadata => ("metadata", tr("inspector.metadata")),
                };
                let reason = (!has.contains(t)).then(|| tr("inspector.no_tab").text);
                Choice::new(["all", "video", "audio", "nodes", "metadata"][*t as usize], name.text).icon(icon).reason(reason)
            })
            .collect();
        let (key, first) = tab_of_page(s);
        let mut tab = TABS.iter().position(|t| ui.persist.get(key) == Some(items[*t as usize].key)).unwrap_or(first as usize);
        // a tab that this target does not have shows everything, and comes back with the next target that has it
        let mut shown = if has.contains(&TABS[tab]) { tab } else { 0 };
        let before = shown;
        let mut find = None;
        let (finding, modified) = (self.finding || !self.find.is_empty(), self.modified);
        let mut tools = (false, false);
        let out = Panel::new("inspector", tr("panel.inspector"))
            .tabs(&items, &mut shown)
            .tools(|ui| {
                let b = IconButton::new("search", tr("inspector.find")).small().on(finding).show(ui);
                tools.0 = b.clicked;
                let b = IconButton::new("filter", tr("inspector.modified")).small().on(modified).show(ui);
                tools.1 = b.clicked;
            })
            .show(ui, area, |ui| {
                ui.gap(0.0);
                // the same place on every page: scroll, open sections and the subject carry over (G-13)
                ui.push_scope_id(Id::new("inspector.body"), "body");
                find = self.body(ui, s, &what, Tab::All);
                ui.pop_scope();
            });
        let _ = find.take();
        if shown != before {
            tab = shown;
            ui.persist.set(key, items[tab].key);
            ui.relayout();
        }
        if tools.0 || (ui.over(area) && ui.command("find.open")) {
            self.finding = !(tools.0 && finding);
            if !self.finding {
                self.find.clear();
            }
            ui.relayout();
        }
        if tools.1 {
            self.modified = !self.modified;
            ui.relayout();
        }
        if out.header_resp.right_clicked {
            ui.open_context_menu(out.header_resp.id.child("ctx"));
        }
        self.menu(ui, out.header_resp.id.child("ctx"));
    }
    /// Nothing hides a row, and the subject is brought into view (a replay).
    pub(crate) fn show_row(&mut self) {
        (self.finding, self.modified) = (false, false);
        self.find.clear();
        self.shown.clear();
    }
    /// The tab of the desk in which a parameter of a node is.
    pub(crate) fn open_for(&mut self, id: &str) {
        self.desk.open_for(id)
    }
    pub(crate) fn set_tabs(&mut self, t: (usize, usize)) {
        self.desk.set_tabs(t)
    }
    /// The sides of a soft mask are set each by itself.
    pub(crate) fn sides_apart(&mut self, on: bool) {
        self.desk.sides_apart(on)
    }
    /// The curve that is edited.
    pub(crate) fn show_curve(&mut self, key: &str) {
        self.desk.show_curve(key)
    }
    /// One of its tabs after the other.
    pub(crate) fn try_tab(&mut self, n: usize) {
        self.desk.try_tab(n)
    }
    fn menu(&mut self, ui: &mut Ui, id: Id) {
        let pinned = !pins::all(ui).is_empty();
        let m = || {
            Menu::new()
                .cmd("find.open")
                .item("modified", tr("inspector.modified").text)
                .checked(self.modified)
                .sep()
                .item("open", tr("inspector.open_all").text)
                .item("close", tr("inspector.close_all").text)
                .item("default", tr("inspector.default_open").text)
                .sep()
                .item("unpin", tr("inspector.unpin_all").text)
                .unavailable((!pinned).then(|| tr("inspector.no_match").text))
                .sep()
                .cmd("panel.keyframes")
        };
        let Some(v) = ui.context_menu_at(id, m) else { return };
        match v.as_str() {
            "modified" => self.modified = !self.modified,
            "open" | "close" => {
                let keys: Vec<String> = grid::known(ui);
                for k in keys {
                    ui.persist.set_bool(&format!("section/{k}"), v == "open");
                }
            }
            "default" => {
                for k in grid::known(ui) {
                    ui.persist.remove(&format!("section/{k}"));
                }
            }
            "unpin" => pins::clear(ui),
            _ => {}
        }
        ui.relayout();
    }
    fn body(&mut self, ui: &mut Ui, s: &mut Session, what: &What, _tab: Tab) -> Option<()> {
        let mut area = ui.avail();
        // where the target was left is where it is found again
        let key = what.key();
        if self.target != key {
            self.target = key;
            self.shown.clear();
            item::forget(ui);
            crate::queue::forget(ui);
        }
        let What::Objects(kind, objs) = what else {
            EmptyState { icon: "sliders", text: tr("inspector.nothing").text, hint: "", cmds: &[] }.show(ui, area);
            return None;
        };
        let head = area.cut_t(header::HEIGHT);
        header::show(ui, s, head, *kind, objs);
        if let Some(track) = header::locked(s, objs) {
            let r = area.cut_t(header::LOCKED);
            header::locked_row(ui, s, r, track);
        }
        if self.finding || !self.find.is_empty() {
            let r = area.cut_t(32.0);
            self.search(ui, r);
        }
        if *kind == Kind::App {
            s.win.prefs_find = self.find.clone();
        }
        let (key, first) = tab_of_page(s);
        let tab = TABS.into_iter().find(|t| ui.persist.get(key) == Some(["all", "video", "audio", "nodes", "metadata"][*t as usize])).unwrap_or(first);
        let tab = if tabs_of(s, what).contains(&tab) { tab } else { Tab::All };
        // the subject comes into view when it was chosen elsewhere
        let subject = ui.subject().to_string();
        // (a press in here never moves what is under the pointer)
        let here = area.contains(ui.input.mouse) && (ui.input.any_down() || ui.input.released.is_some());
        let reveal = (subject != self.shown && !subject.is_empty() && !here).then(|| subject.clone());
        // and so does a field that opens over it
        let reveal = ui.asked_param().map(str::to_string).or(reveal);
        self.shown = subject;
        let mut g = Grid::new(tab, self.find.trim(), self.modified, reveal);
        let pins_before = ui.over(area) && ui.input.pressed.is_some();
        let first = ui.param_count();
        ScrollArea::vertical("scroll").show(ui, area, |ui| {
            ui.gap(0.0);
            self.sections(ui, s, &mut g, *kind, objs);
            if g.shown == 0 {
                let r = ui.alloc_fill(160.0);
                let modified = self.modified && self.find.is_empty();
                let text = if modified { tr("inspector.no_modified") } else { tr("inspector.no_match") };
                EmptyState { icon: if modified { "filter" } else { "search" }, text: text.text, hint: "", cmds: &[] }.show(ui, r);
                let b = ui.alloc_fill(28.0);
                let name = if modified { tr("inspector.show_all") } else { tr("inspector.clear") };
                if Button::new(name).at(b.centered(96.0, 22.0)).show(ui).clicked {
                    self.find.clear();
                    self.modified = false;
                    ui.relayout();
                }
            }
            ui.space(24.0);
        });
        // what Tab walks through
        let mut list: Vec<String> = vec![];
        for a in ui.param_order().into_iter().skip(first) {
            if !list.contains(&a) {
                list.push(a);
            }
        }
        *ui.state::<Vec<String>>(rows_id()) = list;
        if *kind == Kind::Clip {
            fx::drop_anywhere(&g, ui, s, area, objs);
        }
        if pins_before {
            self.in_pins = g.pins_rect.contains(ui.input.mouse);
        }
        grid::remember(ui, &g);
        None
    }
    fn search(&mut self, ui: &mut Ui, r: Rect) {
        let t = ui.theme;
        ui.draw.rect(r, t.bg_panel);
        let f = r.inset2(8.0, 5.0);
        let first = !std::mem::replace(ui.state::<bool>(Id::new("inspector.search")), true);
        let o = SearchField::new(Caption::keyed("find", tr("inspector.find").text)).placeholder(tr("inspector.find_hint").text).at(f).show(ui, &mut self.find);
        if first {
            ui.set_focus(o.id, false);
        }
        if o.focused && self.find.is_empty() && ui.key(Key::Escape) {
            self.finding = false;
        }
        if !self.finding && self.find.is_empty() {
            ui.remove_state::<bool>(Id::new("inspector.search"));
        }
        if o.changed {
            ui.relayout();
        }
    }
    /// Sections of the target. Rows are second controls of nothing: what is pinned is drawn first.
    fn sections(&mut self, ui: &mut Ui, s: &mut Session, g: &mut Grid, kind: Kind, objs: &[Obj]) {
        // Remove on a pinned row takes away the pin
        if self.in_pins && !ui.subject().is_empty() && ui.peek_command().is_some_and(|c| c.0 == "object.remove") {
            if let Some((schema, id)) = s.param_at(ui.subject()).and_then(|(o, t, id)| Params::table(s, &[o], t, |_| true).map(|p| (p.schema().id, id))) {
                if pins::is_pinned(ui, schema, &id) && ui.command("object.remove") {
                    pins::toggle(ui, schema, &id);
                }
            }
        }
        match kind {
            Kind::Clip => clip::show(g, ui, s, objs),
            Kind::App => {
                g.shown += 1;
                crate::prefs::body(ui, s);
            }
            _ => item::show(g, ui, s, kind, objs),
        }
    }
}
/// Nothing hides a row: every tab, no search.
struct ShowAll;
/// A key asks for a value (⌘R): the Inspector shows it, whatever tab or search is open, and it takes what is typed (G-14). The field is open
/// over the object, which stays the subject (G-07).
pub fn type_into(s: &mut Session, ui: &mut Ui, addr: &str) {
    if s.page != crate::session::Page::Audio && s.page != crate::session::Page::Edit {
        crate::verbs::view::go_page(s, ui, crate::session::Page::Edit);
    }
    crate::layout::show(ui, s.page, crate::layout::PanelId::Inspector);
    ui.persist.set(tab_of_page(s).0, "all");
    ui.post(ShowAll);
    ui.type_over(addr);
}
/// Where the addresses of the rows are kept, in their order.
pub fn rows_id() -> Id {
    Id::new("inspector.rows")
}
/// Where the tab is remembered, and the one a page opens with: on Audio the sound of the target (4.8).
fn tab_of_page(s: &Session) -> (&'static str, Tab) {
    if s.page == crate::session::Page::Audio { ("inspector/tab.audio", Tab::Audio) } else { ("inspector/tab", Tab::All) }
}
/// Tabs that have something to show for this target.
pub fn tabs_of(s: &Session, what: &What) -> Vec<Tab> {
    let What::Objects(kind, objs) = what else { return vec![Tab::All] };
    match kind {
        Kind::Clip => {
            let ids = || objs.iter().filter_map(|o| if let Obj::Clip(i) = o { Some(*i) } else { None });
            let parts = clip::parts(s, objs);
            let (video, audio) = (!parts.video.is_empty(), !parts.audio.is_empty());
            let media = ids().filter_map(|i| s.clip_ref(i)).any(|c| c.media != 0);
            let mut v = vec![Tab::All];
            if video {
                v.push(Tab::Video);
            }
            if audio {
                v.push(Tab::Audio);
            }
            if video {
                v.push(Tab::Nodes);
            }
            if media || video || audio {
                v.push(Tab::Metadata);
            }
            v
        }
        Kind::Media | Kind::File => vec![Tab::All, Tab::Video, Tab::Audio, Tab::Metadata],
        Kind::Track => {
            let audio = objs.iter().any(|o| matches!(o, Obj::Track(i) if s.seq().and_then(|q| q.track(*i)).is_some_and(|t| t.kind == pn_model::TrackKind::Audio)));
            if audio { vec![Tab::All, Tab::Audio] } else { vec![Tab::All] }
        }
        Kind::Timeline => vec![Tab::All, Tab::Video, Tab::Audio, Tab::Nodes],
        Kind::Bus => vec![Tab::All, Tab::Audio],
        Kind::Project => vec![Tab::All, Tab::Video],
        Kind::Job => vec![Tab::All, Tab::Video, Tab::Audio],
        Kind::Transition => vec![Tab::All],
        _ => vec![Tab::All],
    }
}
