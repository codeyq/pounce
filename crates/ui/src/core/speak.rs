//! What an assistive technology is told (8.5): the automation tree as elements that lie in one another, with a kind it knows, a name, a value, what can be
//! done with each, and what is announced. The shell hands it to the system; nothing here knows the system.
use super::{Flags, Id, Node, Role, Tree, WindowId};
use crate::i18n::tr;
use pn_base::Rect;

/// The kinds that assistive technologies know.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Group,
    List,
    Dialog,
    Menu,
    MenuItem,
    Button,
    Link,
    /// On or off.
    Check,
    /// One of several.
    Radio,
    Tab,
    Slider,
    Field,
    TextArea,
    PopUp,
    Row,
    Progress,
    Level,
    Splitter,
    Image,
    Text,
    Color,
    Ruler,
    /// A point that is pulled: a keyframe, a point of a curve.
    Handle,
    /// An object on a canvas: a node, a clip.
    Item,
    /// Where such objects lie.
    Area,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    None,
    Text(String),
    /// Off, on, some of several (mixed).
    State(u8),
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Acts {
    pub press: bool,
    /// One unit up or down.
    pub step: bool,
    pub menu: bool,
}
#[derive(Clone, Debug)]
pub struct Element {
    pub id: Id,
    pub path: String,
    pub kind: Kind,
    /// The element that it lies in.
    pub parent: Option<usize>,
    pub name: String,
    pub value: Value,
    pub help: String,
    pub enabled: bool,
    pub focused: bool,
    pub selected: Option<bool>,
    pub expanded: Option<bool>,
    pub acts: Acts,
    pub rect: Rect,
}
pub fn kind(n: &Node) -> Kind {
    match n.role {
        Role::Window | Role::Group | Role::Panel | Role::Scroll | Role::Table | Role::Custom => Kind::Group,
        Role::Dialog => Kind::Dialog,
        Role::List | Role::Tree | Role::Grid => Kind::List,
        Role::Menu => Kind::Menu,
        Role::MenuItem => Kind::MenuItem,
        Role::Button | Role::Badge | Role::Header => Kind::Button,
        Role::Link => Kind::Link,
        Role::Toggle | Role::Checkbox | Role::Switch => Kind::Check,
        Role::Radio => Kind::Radio,
        Role::Tab => Kind::Tab,
        Role::Slider | Role::Knob | Role::Fader | Role::Wheel => Kind::Slider,
        Role::Field | Role::Number | Role::Timecode => Kind::Field,
        Role::TextArea => Kind::TextArea,
        Role::Dropdown => Kind::PopUp,
        Role::Row | Role::TreeItem | Role::Cell => Kind::Row,
        Role::Progress => Kind::Progress,
        Role::Meter => Kind::Level,
        Role::Splitter => Kind::Splitter,
        Role::Image => Kind::Image,
        Role::Text | Role::Tooltip | Role::Toast => Kind::Text,
        Role::Color => Kind::Color,
        Role::Ruler => Kind::Ruler,
        Role::Key => Kind::Handle,
        Role::Node | Role::GridItem => Kind::Item,
        Role::Canvas | Role::Curve => Kind::Area,
    }
}
/// What lies in such a one has its path in front of its own.
fn root(n: &Node) -> Option<&str> {
    match n.role {
        Role::Panel => Some(n.path.strip_suffix("/panel").unwrap_or(&n.path)),
        Role::List => Some(n.path.strip_suffix("/list").unwrap_or(&n.path)),
        Role::Group | Role::Dialog | Role::Menu => Some(&n.path),
        _ => None,
    }
}
fn acts(k: Kind, n: &Node) -> Acts {
    let on = !n.flags.has(Flags::UNAVAILABLE);
    let press = matches!(k, Kind::Button | Kind::Link | Kind::Check | Kind::Radio | Kind::Tab | Kind::PopUp | Kind::MenuItem | Kind::Row | Kind::Item | Kind::Handle | Kind::Field | Kind::TextArea | Kind::Color);
    let step = matches!(k, Kind::Slider | Kind::Splitter);
    Acts { press: on && press, step: on && step, menu: press && !matches!(k, Kind::MenuItem) || step }
}
/// The states of an object, said after its value.
fn states(k: Kind, n: &Node) -> Vec<&'static str> {
    let words = [(Flags::OFF, "ui.off"), (Flags::MIXED, "ui.mixed")];
    let said = words.iter().filter(|w| n.flags.has(w.0) && k != Kind::Check);
    // (a clip says its states itself)
    said.filter(|_| n.role != Role::GridItem || n.value.is_empty()).map(|w| tr(w.1).text).collect()
}
/// The panels on both sides of an edge between them, by their names.
fn parted(n: &Node, shown: &[&Node]) -> String {
    let r = n.rect;
    let across = r.h > r.w;
    // how far a panel is from the edge on one side of it, and how much of the edge is beside it
    let beside = |p: &Rect, before: bool| -> Option<(f32, f32)> {
        let (gap, along) = if across { (if before { r.x - p.r() } else { p.x - r.r() }, r.b().min(p.b()) - r.y.max(p.y)) } else { (if before { r.y - p.b() } else { p.y - r.b() }, r.r().min(p.r()) - r.x.max(p.x)) };
        (gap.abs() < 8.0 && along > 8.0).then_some((gap, along))
    };
    let side = |before: bool| {
        let panels = shown.iter().filter(|p| p.role == Role::Panel && !p.label.is_empty()).filter_map(|p| Some((beside(&p.rect, before)?.1, p)));
        panels.max_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1.label.clone())
    };
    [side(true), side(false)].into_iter().flatten().collect::<Vec<_>>().join(" – ")
}
/// The path of what something lies in.
fn above(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |x| x.0)
}
/// For every node the head of the section that it stands in, where that is drawn beside it and not about it: the last head before it in the same place, of one that is open.
fn sections(all: &[&Node]) -> Vec<Option<usize>> {
    let mut open: std::collections::HashMap<&str, [Option<usize>; 2]> = Default::default();
    let mut stands = vec![None; all.len()];
    for (i, n) in all.iter().enumerate() {
        // (a bar that scrolls and an edge are of the panel)
        if matches!(n.role, Role::Scroll | Role::Splitter | Role::Panel) {
            continue;
        }
        let head = n.flags.has(Flags::HEAD);
        let inner = n.flags.has(Flags::INNER);
        let mut p = above(root(n).unwrap_or(&n.path));
        while !p.is_empty() {
            if let Some(h) = open.get(p) {
                stands[i] = if head && above(&n.path) == p { h[0].filter(|_| inner) } else { h[1].or(h[0]) };
                break;
            }
            p = above(p);
        }
        if head {
            let is = Some(i).filter(|_| n.flags.has(Flags::EXPANDED));
            let here = open.entry(above(&n.path)).or_default();
            *here = if inner { [here[0], is] } else { [is, None] };
        }
    }
    stands
}
/// The elements of a window, in the order of the tree; what has neither a name nor a value and holds nothing is none.
pub fn elements(t: &Tree, win: WindowId) -> Vec<Element> {
    let all: Vec<&Node> = t.nodes.iter().filter(|n| n.win == win).collect();
    let stands = sections(&all);
    let order: Vec<usize> = (0..all.len()).filter(|i| !all[*i].visible.is_empty()).collect();
    let shown: Vec<&Node> = order.iter().map(|i| all[*i]).collect();
    let mut roots: Vec<(&str, usize)> = shown.iter().enumerate().filter_map(|(i, n)| root(n).map(|r| (r, i))).collect();
    roots.sort_unstable();
    let nodes: std::collections::HashMap<&str, usize> = shown.iter().enumerate().filter(|(_, n)| n.role == Role::Node).map(|(i, n)| (n.path.as_str(), i)).collect();
    // the innermost that holds it: the longest root that its path begins with
    let holder = |i: usize| -> Option<usize> {
        let n = shown[i];
        // (a port of a node: "graph/node.1.in0" in "graph/node.1")
        if let Some(k) = n.path.rsplit_once('.').filter(|_| n.role == Role::Link).and_then(|x| nodes.get(x.0)) {
            return Some(*k);
        }
        let mut p = root(n).unwrap_or(&n.path);
        while let Some(k) = p.rfind('/') {
            p = &p[..k];
            // (of two with one root, a panel and the list in it, the list is inner for what is neither)
            let at = roots.partition_point(|r| r.0 < p);
            let here = roots[at..].iter().take_while(|r| r.0 == p).map(|r| r.1).filter(|r| *r != i);
            if let Some(r) = here.max_by_key(|r| shown[*r].role == Role::List && n.role != Role::Panel) {
                return Some(r);
            }
        }
        // (drawn by a panel under a name of its own: the panel about it)
        let about = |p: &&usize| **p != i && shown[**p].role == Role::Panel && shown[**p].layer == n.layer && shown[**p].rect.contains(n.rect.center());
        let panels: Vec<usize> = roots.iter().map(|r| r.1).collect();
        if matches!(n.role, Role::Panel | Role::Window | Role::Splitter | Role::Toast) {
            return None;
        }
        panels.iter().filter(about).min_by(|a, b| (shown[**a].rect.w * shown[**a].rect.h).total_cmp(&(shown[**b].rect.w * shown[**b].rect.h))).copied()
    };
    let at: std::collections::HashMap<usize, usize> = order.iter().enumerate().map(|(k, i)| (*i, k)).collect();
    // (the section comes before a panel or a group about it, and after what lies in it)
    let within = |h: Option<usize>, k: usize| {
        let sec = stands[order[k]].and_then(|i| at.get(&i).copied());
        match (h, sec) {
            (Some(h), Some(sec)) if root(shown[h]).is_some_and(|r| r.len() > above(&shown[sec].path).len()) => Some(h),
            (h, sec) => sec.or(h),
        }
    };
    let holders: Vec<Option<usize>> = (0..shown.len()).map(|k| within(holder(k), k)).collect();
    let holds: std::collections::HashSet<usize> = holders.iter().flatten().copied().collect();
    let mut place = vec![None; shown.len()];
    let mut out: Vec<Element> = vec![];
    for (i, n) in shown.iter().enumerate() {
        let k = kind(n);
        if n.label.trim().is_empty() && n.value.trim().is_empty() && !holds.contains(&i) {
            continue;
        }
        place[i] = Some(out.len());
        let value = match k {
            Kind::Check | Kind::Radio | Kind::Tab => {
                let on = n.flags.has(Flags::CHECKED) || k == Kind::Tab && n.flags.has(Flags::SELECTED);
                Value::State(if n.flags.has(Flags::MIXED) { 2 } else { on as u8 })
            }
            _ => {
                let value = n.value_shown();
                let mut v: Vec<&str> = vec![value.trim()];
                v.extend(states(k, n));
                let parts = if n.role == Role::Splitter { parted(n, &shown) } else { String::new() };
                v.push(&parts);
                v.retain(|x| !x.is_empty());
                if v.is_empty() { Value::None } else { Value::Text(v.join(", ")) }
            }
        };
        // (the head of its section may be scrolled away: then that is said with it)
        let away = stands[order[i]].map(|h| all[h]).filter(|h| h.visible.is_empty()).map_or("", |h| h.label.as_str());
        let help = [n.reason.as_str(), n.desc.as_str(), n.shortcut.as_str(), away].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(". ");
        let object = matches!(k, Kind::Row | Kind::Item | Kind::Handle);
        out.push(Element {
            id: n.id,
            path: n.path.clone(),
            kind: k,
            parent: None,
            name: n.label.trim().to_string(),
            value,
            help,
            enabled: !n.flags.has(Flags::UNAVAILABLE),
            focused: n.flags.has(Flags::FOCUSED),
            selected: object.then(|| n.flags.has(Flags::SELECTED)),
            expanded: (n.flags.has(Flags::EXPANDED) || matches!(n.role, Role::TreeItem)).then(|| n.flags.has(Flags::EXPANDED)),
            acts: acts(k, n),
            rect: n.visible,
        });
    }
    // (what holds something and is none itself is passed over)
    for (i, h) in holders.iter().enumerate() {
        let (Some(me), mut h) = (place[i], *h) else { continue };
        while let Some(k) = h {
            if let Some(p) = place[k].filter(|p| *p != me) {
                out[me].parent = Some(p);
                break;
            }
            h = holders[k];
        }
    }
    out
}
/// What has the keyboard: the innermost, a menu or what is lit in it before what lies under it.
pub fn keyboard(t: &Tree) -> Id {
    t.nodes.iter().rev().find(|n| n.flags.has(Flags::FOCUSED)).map_or(Id::NONE, |n| n.id)
}
/// What is said without being asked for: messages that have come since.
pub fn announced(was: &[String], t: &Tree) -> Vec<String> {
    messages(t).into_iter().filter(|m| !was.contains(m)).collect()
}
/// The messages that stand on the screen.
pub fn messages(t: &Tree) -> Vec<String> {
    t.nodes.iter().filter(|n| n.role == Role::Toast && !n.label.is_empty()).map(|n| n.label.clone()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::Headless;
    use crate::prelude::*;

    #[test]
    fn what_lies_in_what() {
        let mut h = Headless::new(400.0, 300.0, 2.0);
        let (mut on, mut x) = (true, 0.5);
        const D: ParamDesc = ParamDesc::float("gain", "Gain").range(0.0, 1.0);
        let list = vec![1u32, 2];
        let mut sel: Selection<u32> = Selection::of([2]);
        let mut f = |ui: &mut Ui| {
            let s = ui.screen();
            Panel::new("things", Caption::keyed("things", "Things")).show(ui, s, |ui| {
                Toggle::new("Snapping##snap").show(ui, &mut on);
                ui.param(&D, &mut x);
                let r = ui.alloc_fill(60.0);
                ListView::new("rows").names(&|i| format!("Row {i}")).show(ui, r, &list, &mut sel, |_, _, _, _| {});
            });
        };
        for _ in 0..4 {
            h.step(0.1, &mut f);
        }
        let v = elements(h.tree(), WindowId::MAIN);
        let find = |name: &str| v.iter().position(|e| e.name == name).unwrap_or_else(|| panic!("{name}: {v:#?}"));
        let above = |mut i: usize| {
            let mut out = vec![];
            while let Some(p) = v[i].parent {
                out.push((v[p].kind, v[p].name.clone()));
                i = p;
            }
            out
        };
        let things = (Kind::Group, "Things".to_string());
        assert_eq!(above(find("Snapping")), [things.clone()]);
        assert_eq!((v[find("Snapping")].kind, &v[find("Snapping")].value), (Kind::Check, &Value::State(1)));
        // a row lies in the list, the list in its panel, whose name it has
        assert_eq!(above(find("Row 1")), [(Kind::List, "Things".to_string()), things.clone()]);
        assert_eq!((v[find("Row 1")].selected, v[find("Row 0")].selected), (Some(true), Some(false)));
        // a slider lies in its parameter
        let slider = v.iter().position(|e| e.kind == Kind::Slider).unwrap();
        assert!(above(slider).contains(&(Kind::Group, "Gain".to_string())) && v[slider].acts.step && !v[slider].acts.press, "{:?}", above(slider));
        assert!(matches!(&v[slider].value, Value::Text(t) if t.contains("0.5")), "{:?}", v[slider].value);
    }
    #[test]
    fn messages_are_said_once() {
        let node = |role, label: &str| Node::new(Id(1), label.into(), role, label, Default::default(), Default::default());
        let t = Tree { nodes: vec![node(Role::Toast, "Saved"), node(Role::Text, "Text")] };
        assert_eq!(announced(&[], &t), ["Saved"]);
        assert!(announced(&messages(&t), &t).is_empty());
    }
}
