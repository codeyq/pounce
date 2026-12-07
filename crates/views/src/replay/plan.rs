//! One step of a run as somebody does it by hand: the page and the panel, what is chosen, where the pointer goes, and the words for it. It is made of what differs between the two
//! states (`changes`), of how the command is done by hand (`hands`), and of what the interface has on the screen.
use super::changes::{self, Change, What};
use super::hands::{self, Hand, Why};
use crate::layout::PanelId;
use crate::objects::*;
use crate::params::Table;
use crate::session::Page;
use pn_base::Time;
use pn_commands::replay::{Fate, Step};
use pn_model::{Project, Sequence};
use pn_ui::i18n::{pick, tr, trf};
use pn_ui::prelude::{Flags, Node, Rect, Role, Shortcut, Tree, Ui, WindowId};

/// What the pointer goes to.
#[derive(Clone, Debug, PartialEq)]
pub enum To {
    /// What has this address: a control of a parameter, a clip, a node.
    Addr(String),
    /// What runs this command; its menu and its key, where nothing on the screen does.
    Command(&'static str),
    /// A control by the end of its path.
    Path(String),
    Panel(PanelId),
    /// An item of an open menu, by its command or its word.
    Item(&'static str),
    /// A moment on the ruler.
    Time(Time),
    /// A place of the picture, 0..1 of it.
    Spot([f32; 2]),
}
/// One thing that is done in a step.
#[derive(Clone, Debug)]
pub struct Aim {
    /// The best first.
    pub to: Vec<To>,
    /// The value that runs to its new number.
    pub value: Option<Change>,
}
#[derive(Clone, Debug)]
pub struct Plan {
    pub page: Page,
    pub panel: Option<PanelId>,
    pub select: Vec<Obj>,
    /// Where the playhead is put.
    pub at: Option<Time>,
    pub aims: Vec<Aim>,
    pub changes: Vec<Change>,
    pub cmd: Option<&'static str>,
    /// What was done, in a person's words (`deeds`); empty where values are told by their numbers.
    pub done: String,
    /// The menu in which one of several like it is chosen, where it cannot be told which.
    pub menu: Vec<String>,
    pub only: Option<Why>,
}
/// So many values of one step are set one after the other; the rest comes with the last.
const VALUES: usize = 3;

/// Where something is at home.
pub(super) fn home(c: &Change, q: Option<&Sequence>) -> (Page, PanelId) {
    if q.is_some_and(|q| q.album) && !matches!(c.obj, Obj::Media(_) | Obj::Bin(_) | Obj::Job(_)) {
        return (Page::Photo, PanelId::Inspector);
    }
    let value = matches!(c.what, What::Value(_));
    match &c.obj {
        Obj::Node(..) | Obj::Window(..) if value => (Page::Color, PanelId::Inspector),
        Obj::Node(..) => (Page::Color, PanelId::Nodes),
        Obj::Window(..) | Obj::Still(_) => (Page::Color, PanelId::Inspector),
        Obj::Clip(_) if value && c.table == Table::Audio => (Page::Audio, PanelId::Inspector),
        Obj::Clip(_) | Obj::Transition(..) | Obj::Fx(..) if value && !c.sound => (Page::Edit, PanelId::Inspector),
        Obj::Fx(..) if c.sound => (Page::Audio, PanelId::Inspector),
        Obj::Fx(..) => (Page::Edit, PanelId::Inspector),
        Obj::Track(_) if value => (Page::Audio, PanelId::Mixer),
        Obj::Bus(_) | Obj::Send(_) | Obj::Group(_) => (Page::Audio, PanelId::Mixer),
        Obj::Media(_) | Obj::Bin(_) => (Page::Media, PanelId::Browser),
        Obj::Job(_) => (Page::Deliver, PanelId::Queue),
        Obj::Project => (Page::Edit, PanelId::Inspector),
        Obj::Timeline(_) if value => (Page::Edit, PanelId::Inspector),
        _ => (Page::Edit, PanelId::Timeline),
    }
}
pub(super) fn home_page(c: &Change, q: Option<&Sequence>) -> Page {
    home(c, q).0
}
/// The object that is chosen so that what it has is shown.
pub(super) fn shown_by(o: &Obj) -> Vec<Obj> {
    match o {
        Obj::Node(c, _) | Obj::Window(c, ..) => vec![Obj::Clip(*c), o.clone()],
        Obj::Fx(c, _) if *c != 0 => vec![Obj::Clip(*c), o.clone()],
        o => vec![o.clone()],
    }
}
pub(super) fn there(p: &Project, o: &Obj) -> bool {
    let q = p.active();
    match o {
        Obj::Clip(i) | Obj::Transition(i, _) | Obj::Cut(i, _) => q.is_some_and(|q| q.clip(*i).is_some()),
        Obj::Node(c, n) => q.and_then(|q| q.clip(*c)).and_then(|c| c.grade.as_ref()).is_some_and(|g| g.nodes.iter().any(|x| x.id == *n)),
        Obj::Fx(_, f) => q.is_some_and(|q| find_fx(q, *f).is_some()),
        Obj::Track(i) => q.is_some_and(|q| q.track(*i).is_some()),
        Obj::Media(i) => p.media.contains_key(i),
        Obj::Marker(i) => q.is_some_and(|q| q.markers.iter().any(|m| m.id == *i)),
        Obj::Bin(i) => p.bins.iter().any(|b| b.id == *i),
        Obj::Bus(i) => *i == 0 || q.is_some_and(|q| q.buses.iter().any(|b| b.id == *i)),
        Obj::Job(i) => p.queue.iter().any(|j| j.id == *i),
        Obj::Project => true,
        Obj::Timeline(i) => p.sequences.contains_key(i),
        _ => false,
    }
}
/// The moment at which a change is seen.
fn moment(before: &Project, after: &Project, l: &[Change]) -> Option<Time> {
    let (a, b) = (after.active()?, before.active());
    // what came in begins there: that is where somebody puts the playhead first
    if let Some(Change { obj: Obj::Clip(i), .. }) = l.iter().find(|c| matches!(c.obj, Obj::Clip(_)) && c.what == What::Added) {
        return a.clip(*i).map(|c| c.start);
    }
    l.iter().find_map(|c| match &c.obj {
        Obj::Clip(i) | Obj::Node(i, _) | Obj::Window(i, ..) | Obj::Fx(i, _) | Obj::Transition(i, _) => {
            let k = a.clip(*i).or_else(|| b.and_then(|b| b.clip(*i)))?;
            Some(match c.obj {
                Obj::Transition(_, Edge::Head) => k.start,
                Obj::Transition(_, Edge::Tail) => k.end(),
                _ => k.start + Time(k.dur.0 / 2),
            })
        }
        Obj::Marker(i) => a.markers.iter().find(|m| m.id == *i).map(|m| m.t),
        _ => None,
    })
}
/// The gesture of an agent in the window: what it was done to.
fn pressed(a: &serde_json::Value) -> Vec<Aim> {
    let one = |to: To| vec![Aim { to: vec![to], value: None }];
    match a["op"].as_str() {
        Some("command") => a["id"].as_str().and_then(|id| crate::registry::CMDS.iter().find(|c| c.id == id)).map_or(vec![], |c| one(To::Command(c.id))),
        Some("script") => {
            let path = |l: &str| {
                let (verb, rest) = l.trim().split_once(' ')?;
                matches!(verb, "click" | "dblclick" | "rclick" | "drag" | "dragto" | "press" | "set" | "hover").then(|| {
                    let words: Vec<&str> = rest.split(" -> ").next().unwrap_or(rest).split_whitespace().collect();
                    // (numbers behind a path are how far)
                    let n = words.iter().rposition(|w| w.parse::<f32>().is_err()).map_or(0, |i| i + 1);
                    words[..n].join(" ")
                })
            };
            a["value"].as_str().unwrap_or("").lines().filter_map(path).take(VALUES).map(|p| Aim { to: vec![To::Path(p)], value: None }).collect()
        }
        _ => a["path"].as_str().map_or(vec![], |p| one(To::Path(p.into()))),
    }
}
impl Plan {
    pub fn of(step: &Step) -> Plan {
        let none = Plan { page: Page::Edit, panel: None, select: vec![], at: None, aims: vec![], changes: vec![], cmd: None, done: String::new(), menu: vec![], only: None };
        let ways = hands::of(&step.tool, &step.op);
        let Ok((before, after)) = &step.states else {
            let cmd = meant(ways, &step.args);
            return Plan { cmd, ..none };
        };
        let l = changes::between(before, after);
        let q = after.active().or(before.active()).map(|q| &**q);
        let values: Vec<&Change> = l.iter().filter(|c| matches!(c.what, What::Value(_))).collect();
        let (mut page, mut panel) = match values.first().copied().or(l.first()) {
            Some(c) => home(c, q),
            None => (if q.is_some_and(|q| q.album) { Page::Photo } else { Page::Edit }, PanelId::Timeline),
        };
        // a value that has a control is set there, whatever else could do it
        let hand = match ways.iter().find(|h| **h == Hand::Value).filter(|_| !values.is_empty()) {
            Some(h) => Some(*h),
            None => ways.iter().copied().find(|h| h.by_hand()),
        };
        let only = match (hand, ways.first()) {
            (None, Some(Hand::Only(w))) => Some(*w),
            (None, None) => Some(Why::None),
            _ => None,
        };
        let first = l.iter().find(|c| !matches!(c.what, What::Added)).or(l.first());
        let object = first.map(|c| To::Addr(changes::object(q, &c.obj)));
        let mut cmd = None;
        let mut menu = vec![];
        let mut aims: Vec<Aim> = vec![];
        if step.pressed {
            aims = pressed(&step.args);
            if let (Some(a), Some(c)) = (aims.last_mut(), values.first()) {
                a.value = Some((*c).clone())
            }
            cmd = aims.first().and_then(|a| if let Some(To::Command(id)) = a.to.first() { Some(*id) } else { None });
        }
        let of_values = |n: usize| values.iter().take(n).map(|c| Aim { to: vec![To::Addr(c.addr(q)), To::Addr(changes::object(q, &c.obj))], value: Some((*c).clone()) }).collect::<Vec<_>>();
        match hand {
            _ if !aims.is_empty() => {}
            Some(Hand::Cmd(id)) => {
                cmd = meant(ways, &step.args);
                if cmd.is_none() {
                    menu = hands::menu_of(id)
                }
                // (a button that opens the menu it is in)
                let opens = cmd.filter(|c| c.starts_with("node.add")).map(|_| To::Path("nodes/tools/nodes.add".into()));
                aims = vec![Aim { to: [cmd.map(To::Command), opens, object.clone()].into_iter().flatten().collect(), value: None }];
                // (what only is on one page is shown there)
                if l.is_empty() {
                    (page, panel) = page_of(id).unwrap_or((page, panel))
                }
            }
            Some(Hand::At(p, d, path)) => {
                (page, panel) = (p, d);
                aims = vec![Aim { to: [Some(To::Path(path.into())), object.clone(), Some(To::Panel(d))].into_iter().flatten().collect(), value: None }]
            }
            Some(Hand::In(p, d)) => {
                (page, panel) = (p, d);
                aims = vec![Aim { to: [object.clone(), Some(To::Panel(d))].into_iter().flatten().collect(), value: None }]
            }
            // (undo of what was set, a batch of values: the controls all the same)
            _ if !values.is_empty() => aims = of_values(VALUES),
            _ if only.is_none() => aims = object.iter().map(|o| Aim { to: vec![o.clone()], value: None }).collect(),
            _ => {}
        }
        if step.more > 0 {
            // (they were shown: the rest comes at once)
            aims.clear()
        }
        // the objects of the first kind that there are before it
        let lead = values.first().copied().or(first);
        let select = match lead {
            Some(c) if matches!(c.what, What::Value(_)) => shown_by(&c.obj).into_iter().filter(|o| there(before, o)).collect(),
            Some(c) => {
                let kind = c.obj.kind();
                l.iter().filter(|x| x.obj.kind() == kind && x.what != What::Added && there(before, &x.obj)).map(|x| x.obj.clone()).take(60).collect()
            }
            None => vec![],
        };
        let at = moment(before, after, &l);
        aims.retain(|a| !a.to.is_empty());
        let done = if values.is_empty() && step.more == 0 { crate::deeds::line(&crate::deeds::of(before, after, &l, crate::deeds::Why::None)) } else { String::new() };
        // (what was pressed in the window can be pressed)
        let only = only.filter(|_| !step.pressed || aims.is_empty());
        Plan { page, panel: Some(panel), select, at, aims, changes: l, cmd, done, menu, only }
    }
    /// The page and the panel that it is done in, as long as it is not known where the pointer goes (`under`).
    pub fn place(&self) -> Vec<String> {
        // (the desk is called by the tab that is open)
        let panel = self.panel.filter(|p| !(self.page == Page::Color && *p == PanelId::Inspector));
        std::iter::once(page_name(self.page)).chain(panel.map(|p| p.name().text.to_string())).collect()
    }
}
/// The command of the interface that does it. Of a family (a flag of each colour, a frame of each shape) it is the one that the arguments name; None: they name none of them.
fn meant(ways: &[Hand], args: &serde_json::Value) -> Option<&'static str> {
    let ids: Vec<&'static str> = ways.iter().filter_map(|h| if let Hand::Cmd(id) = h { Some(*id) } else { None }).collect();
    let of = |id: &'static str| id.rsplit_once('.').map_or("", |x| x.0);
    let family = of(ids.first()?);
    const FAMILIES: [&str; 12] = ["flag", "angle", "crop", "role", "layer", "fade", "pip", "collage", "window", "mask", "ramp", "pan"];
    if !FAMILIES.contains(&family) || ids.iter().filter(|i| of(i) == family).count() < 2 && !matches!(family, "flag" | "angle") {
        return ids.first().copied();
    }
    let plain = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    fn said(v: &serde_json::Value, out: &mut Vec<String>) {
        match v {
            serde_json::Value::Array(l) => l.iter().for_each(|x| said(x, out)),
            serde_json::Value::Object(o) => o.iter().filter(|(k, _)| *k != "op").for_each(|(_, x)| said(x, out)),
            serde_json::Value::String(s) => out.push(s.clone()),
            serde_json::Value::Number(n) => out.push(n.to_string()),
            _ => {}
        }
    }
    let mut words = vec![];
    said(args, &mut words);
    let words: Vec<String> = words.iter().map(|w| plain(w)).collect();
    let name = |id: &'static str| plain(id.rsplit_once('.').map_or(id, |x| x.1));
    crate::registry::CMDS.iter().map(|c| c.id).filter(|id| of(id) == family).find(|id| words.iter().any(|w| *w == name(id) || name(id).strip_prefix('r') == Some(w.as_str()) && !w.is_empty()))
}
/// The page that a command belongs to by its name.
fn page_of(id: &str) -> Option<(Page, PanelId)> {
    Some(match id.split('.').next()? {
        "media" | "bin" => (Page::Media, PanelId::Browser),
        "job" => (Page::Deliver, PanelId::Queue),
        "node" | "grade" | "window" | "still" | "lut" | "version" => (Page::Color, PanelId::Nodes),
        "photo" => (Page::Photo, PanelId::Inspector),
        "bus" | "audio" | "automation" => (Page::Audio, PanelId::Mixer),
        _ => return None,
    })
}
// ------------------------------------------------------------------ what is on the screen
/// How good a node is as the control of something: more is better.
fn rank(n: &Node) -> u8 {
    use Role::*;
    match n.role {
        Wheel | Slider | Fader | Knob | Curve => 6,
        Number | Timecode | Dropdown | Toggle | Switch | Checkbox | Radio | Color | TextArea | Field => 5,
        Button | Tab | MenuItem | Link => 4,
        Node | GridItem | Cell | Key | Custom => 3,
        Row | TreeItem => 2,
        _ => 1,
    }
}
/// Where something is seen. (A clip of the timeline is told while its first line is drawn: it is as large as its rect.)
pub(super) fn spot(n: &Node) -> Rect {
    if n.role == Role::GridItem && n.path.contains("/timeline/") { n.rect } else { n.visible }
}
fn seen(n: &Node) -> bool {
    n.win == WindowId::MAIN && n.visible.w >= 4.0 && n.visible.h >= 4.0
}
/// Where it is on the screen: of several, the one in the panel that is meant (the desk has two).
pub fn find<'a>(tree: &'a Tree, to: &To, panel: Option<PanelId>) -> Option<&'a Node> {
    let within = |n: &Node| panel.is_some_and(|p| n.path.contains(&format!("/{}/", p.id())) || p == PanelId::Inspector && n.path.contains("/secondary"));
    let best = |f: &dyn Fn(&Node) -> bool| tree.nodes.iter().filter(|n| seen(n) && f(n)).max_by_key(|n| (within(n), rank(n), (n.visible.w * n.visible.h) as u32 / 64));
    match to {
        // (an editor of several parts, a curve or a wheel, has their addresses below that of the whole)
        To::Addr(a) => best(&|n| n.addr == *a).or_else(|| a.contains('.').then(|| best(&|n| n.addr.strip_prefix(a.as_str()).is_some_and(|r| r.starts_with(['.', '['])))).flatten()),
        To::Command(id) => best(&|n| n.command == *id && n.reason.is_empty() && !matches!(n.role, Role::Menu)),
        To::Path(p) => {
            let end = format!("/{}", p.trim_start_matches('/'));
            best(&|n| n.path == *p || n.path.ends_with(&end))
        }
        To::Item(id) => best(&|n| n.role == Role::MenuItem && (n.command == *id || n.path.rsplit('/').next() == Some(*id))),
        To::Panel(_) | To::Time(_) | To::Spot(_) => None,
    }
}
fn page_name(p: Page) -> String {
    crate::registry::CMDS.iter().find(|c| c.id == format!("page.{}", p.id())).map(|c| c.name().to_string()).unwrap_or_default()
}
/// The page and the panel that a control is in, by what stands over it on the screen: the name of the panel; of the desk of the Colour page and of the browser, which are several
/// things in one place, the tab that is open.
pub fn under(tree: &Tree, at: Rect, node: Option<&Node>) -> Vec<String> {
    // (a place that is no control is in the panel that it lies in)
    let Some(node) = node.or_else(|| tree.nodes.iter().rev().find(|n| n.role == Role::Panel && n.path.ends_with("/panel") && n.rect.contains(at.center()))) else { return vec![] };
    let mut parts = node.path.split('/');
    let (first, second) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let Some(page) = Page::parse(first) else {
        return match first {
            "top" => vec![tr("bar.top").text.into()],
            "bottom" => vec![tr("bar.bottom").text.into()],
            _ => vec![],
        };
    };
    let head = format!("{first}/{second}/");
    let label = |f: &dyn Fn(&Node) -> bool| tree.nodes.iter().find(|n| f(n)).map(|n| n.label.clone());
    let tabs = format!("{head}tabs/");
    let by_tab = page == Page::Color && (second == "inspector" || second.starts_with("secondary")) || second == "browser" && page != Page::Photo;
    let panel = match second {
        _ if by_tab => label(&|n| n.role == Role::Tab && n.flags.has(Flags::SELECTED) && n.path.starts_with(&tabs)),
        // (it is called by what it shows)
        "viewer" => Some(PanelId::Viewer.name().text.into()),
        "editbar" => Some(PanelId::Timeline.name().text.into()),
        _ => None,
    };
    let own = format!("{head}panel");
    let panel = panel.or_else(|| label(&|n| n.role == Role::Panel && n.path == own)).or_else(|| PanelId::parse(second).map(|p| p.name().text.to_string()));
    std::iter::once(page_name(page)).chain(panel).collect()
}
/// The best of an aim that is there, with its place. `panels`: where the panels are.
pub fn aim<'a>(tree: &'a Tree, a: &Aim, panel: Option<PanelId>, panels: &[(PanelId, Rect)]) -> Option<(Rect, Option<&'a Node>)> {
    a.to.iter().find_map(|t| match t {
        To::Panel(p) => panels.iter().find(|x| x.0 == *p).map(|x| (Rect { h: x.1.h.min(60.0), ..x.1 }, None)),
        t => find(tree, t, panel).map(|n| (spot(n), Some(n))),
    })
}
// ------------------------------------------------------------------ words
/// What stands in the line of a step.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Words {
    /// What somebody does, in the names of the interface.
    pub what: String,
    /// What was done by it, where that says more: as it is told everywhere (`deeds`).
    pub done: Option<String>,
    /// Page and panel: where the pointer is.
    pub place: Vec<String>,
    /// The key of the page.
    pub page_key: Option<Shortcut>,
    pub menu: Option<String>,
    /// What several values belong to.
    pub of: String,
    /// The key that does it.
    pub key: Option<Shortcut>,
    /// What else is to be said of it: that it failed, was undone, can only be done by command.
    pub note: Option<String>,
}
fn object_name(p: &Project, o: &Obj) -> String {
    o.name(p, p.active().map(|q| &**q))
}
fn title(step: &Step) -> String {
    // (text from a file or an agent is drawn as it is and no longer than a line)
    let own = pn_commands::find(&step.tool).map_or_else(|| step.tool.clone(), |t| pick(t.title, t.title_zh).to_string());
    if step.op.is_empty() || step.label.is_empty() { own } else { crate::history::localise(&step.label) }
}
pub fn words(ui: &Ui, step: &Step, plan: &Plan) -> Words {
    let mut w = Words { place: plan.place(), page_key: ui.cmds.shortcut(&format!("page.{}", plan.page.id())), ..Default::default() };
    let p = step.states.as_ref().ok().map(|s| s.1.clone());
    let before = step.states.as_ref().ok().map(|s| s.0.clone());
    let q = p.as_ref().and_then(|p| p.active().cloned());
    let values: Vec<&Change> = plan.changes.iter().filter(|c| matches!(c.what, What::Value(_))).collect();
    let name = |c: &Change| {
        let of = if matches!(c.what, What::Removed) { &before } else { &p };
        of.as_ref().map(|p| object_name(p, &c.obj)).unwrap_or_default()
    };
    let objects = || {
        let mut v: Vec<String> = vec![];
        let kind = plan.changes.first().map(|c| c.obj.kind());
        for c in plan.changes.iter().filter(|c| Some(c.obj.kind()) == kind) {
            let n = name(c);
            if !n.is_empty() && !v.contains(&n) {
                v.push(n)
            }
        }
        match v.len() {
            0 => String::new(),
            1 => v.remove(0),
            n => format!("{} +{}", v[0], n - 1),
        }
    };
    let with = |what: String, of: String| if of.is_empty() { what } else { format!("{what} · {of}") };
    w.what = match plan.cmd {
        Some(id) => with(ui.cmds.label(id), objects()),
        None if !values.is_empty() && plan.only.is_none() => {
            let mut names: Vec<String> = values.iter().map(|c| crate::params::title_of(&c.addr(q.as_deref()), q.as_deref())).collect();
            names.dedup();
            let more = names.len().saturating_sub(VALUES);
            names.truncate(VALUES);
            let sep = if matches!(pn_ui::i18n::lang(), pn_ui::i18n::Lang::Zh | pn_ui::i18n::Lang::Ja) { "\u{3001}" } else { ", " };
            let list = names.join(sep) + &if more > 0 { format!(" +{more}") } else { String::new() };
            // (a node is called by its number)
            w.of = name(values[0]);
            if matches!(values[0].obj, Obj::Node(..)) && !w.of.is_empty() {
                w.of = format!("{} {}", crate::objects::Kind::Node.name(), w.of)
            }
            with(list, w.of.clone())
        }
        None => with(title(step), objects()),
    };
    if step.more > 0 {
        let n = step.more.to_string();
        w.what = match (step.turns, step.alike) {
            (0, _) => trf("replay.and_more", &[("n", &n)]),
            (_, true) => trf("replay.same", &[("n", &n)]),
            _ => trf("replay.same_way", &[("n", &n)]),
        };
    }
    if let Some(id) = plan.cmd.filter(|_| step.more == 0) {
        let mut menu = hands::menu_of(id);
        if !menu.is_empty() {
            menu.push(ui.cmds.label(id));
            w.menu = Some(trf("replay.menu", &[("menu", &menu.join(" › "))]))
        }
        w.key = hands::key_of(ui, id);
    }
    if !plan.menu.is_empty() && step.more == 0 {
        w.menu = Some(trf("replay.menu", &[("menu", &plan.menu.join(" › "))]))
    }
    w.note = match (step.fate, &step.states) {
        // (in words for a person; those that a refusal has for programs teach nobody anything)
        (Fate::Failed, _) => Some(step.error.as_deref().map(|e| (crate::said::why(e), e)).filter(|(w, e)| w != e).map_or(tr("replay.refused").text.into(), |w| w.0)),
        (_, Err(g)) => Some(tr(["replay.gone_old", "replay.gone_replaced", "replay.gone_other"][*g as usize]).text.into()),
        (Fate::Undone, _) => Some(tr("replay.undone").text.into()),
        _ if plan.only.is_some() => {
            let t = pn_commands::find(&step.tool).map_or(step.tool.as_str(), |t| pick(t.title, t.title_zh));
            Some(format!("{} {}", tr(plan.only.unwrap_or(Why::None).words()), trf("replay.palette", &[("name", t)])))
        }
        (Fate::Outside, _) => Some(tr("replay.outside").text.into()),
        _ => None,
    };
    w.done = Some(plan.done.clone()).filter(|d| !d.is_empty() && step.more == 0 && step.fate != Fate::Failed);
    if step.fate == Fate::Failed {
        w.what = trf("replay.failed", &[("what", &w.what)]);
    }
    if step.states.is_err() || step.fate == Fate::Failed || plan.only.is_some() {
        w.place.clear();
        (w.key, w.page_key, w.menu) = (None, None, None);
    }
    w
}
