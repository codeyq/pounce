//! Accessibility / automation tree: every widget reports itself with a stable path.
use super::Id;
use pn_base::{Rect, Vec2, vec2};
use std::fmt::Write;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Role {
    Window,
    Group,
    Panel,
    Dialog,
    Text,
    Image,
    Button,
    Toggle,
    Checkbox,
    Radio,
    Switch,
    Slider,
    Knob,
    Fader,
    Meter,
    Progress,
    Field,
    TextArea,
    Number,
    Timecode,
    Dropdown,
    Menu,
    MenuItem,
    Tab,
    List,
    Row,
    Tree,
    TreeItem,
    Table,
    Header,
    Cell,
    Grid,
    GridItem,
    Scroll,
    Splitter,
    Color,
    Wheel,
    Curve,
    Canvas,
    Node,
    Key,
    Ruler,
    Tooltip,
    Toast,
    Badge,
    Link,
    Custom,
}
impl Role {
    pub fn name(self) -> String {
        format!("{self:?}").to_lowercase()
    }
}
/// State flags, shown in dumps.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Flags(pub u16);
impl Flags {
    pub const UNAVAILABLE: Flags = Flags(1);
    pub const FOCUSED: Flags = Flags(2);
    pub const SELECTED: Flags = Flags(4);
    pub const CHECKED: Flags = Flags(8);
    pub const EXPANDED: Flags = Flags(16);
    pub const HOVERED: Flags = Flags(32);
    pub const PRESSED: Flags = Flags(64);
    pub const MIXED: Flags = Flags(128);
    pub const MODAL: Flags = Flags(256);
    pub const READONLY: Flags = Flags(512);
    /// Disabled by `D`: out of the result.
    pub const OFF: Flags = Flags(1024);
    /// The one primary button.
    pub const PRIMARY: Flags = Flags(2048);
    /// The head of a section: what is drawn below it beside it, up to the next head, stands in that section. (Not in dumps.)
    pub const HEAD: Flags = Flags(4096);
    /// … of one inside another section.
    pub const INNER: Flags = Flags(8192);
    pub fn has(self, f: Flags) -> bool {
        self.0 & f.0 != 0
    }
    pub fn set(&mut self, f: Flags, on: bool) {
        if on { self.0 |= f.0 } else { self.0 &= !f.0 }
    }
    fn names(self) -> Vec<&'static str> {
        ["unavailable", "focused", "selected", "checked", "expanded", "hovered", "pressed", "mixed", "modal", "readonly", "off", "primary"]
            .iter()
            .enumerate()
            .filter(|(i, _)| self.0 & 1 << i != 0)
            .map(|(_, n)| *n)
            .collect()
    }
}
#[derive(Clone, Debug)]
pub struct Node {
    pub id: Id,
    /// "page/panel/widget"; unique within a frame ("name", "name~2", ...).
    pub path: String,
    pub role: Role,
    pub label: String,
    pub rect: Rect,
    /// Part of the rect that is not clipped away.
    pub visible: Rect,
    pub value: String,
    pub flags: Flags,
    /// What the tooltip explains.
    pub desc: String,
    /// Why it is disabled.
    pub reason: String,
    /// Command it runs.
    pub command: String,
    /// Address of the parameter for agents ("clip[3].opacity").
    pub addr: String,
    /// Keyboard shortcut shown with it.
    pub shortcut: String,
    /// Parameters: can be reset to a default.
    pub reset: bool,
    /// Shows no text.
    pub icon_only: bool,
    /// Area that reacts to the pointer (defaults to the rect).
    pub hit: Rect,
    /// Smallest allowed hit size when the component is exempt from the general rule (keyframes, ports, clip edges).
    pub min_hit: f32,
    /// Window it is in; its rects are in points of that window.
    pub win: super::WindowId,
    /// What is for the eyes of the person alone (a code, a passphrase, a password): it is drawn, and masked wherever the window is read from outside of
    /// it (by agents, accessibility, a dump, a picture for others), as macOS masks a password. It stands in the value; the label, the help and the rest are
    /// words of the interface and are never masked: a mask over them tells the secret where it is a part of a word ("Pass••••").
    pub secret: String,
    pub(crate) layer: u16,
}
impl Node {
    pub fn new(id: Id, path: String, role: Role, label: &str, rect: Rect, visible: Rect) -> Node {
        Node {
            id,
            path,
            role,
            label: label.into(),
            rect,
            visible,
            value: String::new(),
            flags: Flags::default(),
            desc: String::new(),
            reason: String::new(),
            command: String::new(),
            addr: String::new(),
            shortcut: String::new(),
            reset: false,
            icon_only: false,
            hit: rect,
            min_hit: super::grammar::HIT_DENSE,
            win: super::WindowId::MAIN,
            secret: String::new(),
            layer: 0,
        }
    }
    /// The part of its texts that only the person reads (`secret`).
    pub fn secret(&mut self, s: impl Into<String>) -> &mut Self {
        self.secret = s.into();
        self
    }
    /// Its value as it may be read from outside of the window: what is secret in it masked, a letter by a dot (a passphrase in an address leaves the
    /// address).
    pub fn value_shown(&self) -> std::borrow::Cow<'_, str> {
        let (k, s) = (self.secret.trim(), self.value.as_str());
        if k.is_empty() || !s.contains(k) {
            return s.into();
        }
        s.replace(k, &"•".repeat(k.chars().count())).into()
    }
    pub fn desc(&mut self, d: impl Into<String>) -> &mut Self {
        self.desc = d.into();
        self
    }
    pub fn hit(&mut self, r: Rect) -> &mut Self {
        self.hit = r;
        self
    }
    pub fn value(&mut self, v: impl Into<String>) -> &mut Self {
        self.value = v.into();
        self
    }
    pub fn flag(&mut self, f: Flags, on: bool) -> &mut Self {
        self.flags.set(f, on);
        self
    }
    pub fn label(&mut self, l: impl Into<String>) -> &mut Self {
        self.label = l.into();
        self
    }
    /// Point automation clicks.
    pub fn center(&self) -> Vec2 {
        if self.visible.is_empty() { self.rect.center() } else { vec2(self.visible.cx(), self.visible.cy()) }
    }
}
/// Snapshot of one frame's widgets in drawing order.
#[derive(Clone, Debug, Default)]
pub struct Tree {
    pub nodes: Vec<Node>,
}
impl Tree {
    /// Exact path, then unique or first match of a trailing part ("Inspector/Zoom", "Zoom"), then label (case-insensitive).
    /// `#hex` addresses an id.
    pub fn find(&self, q: &str) -> Option<&Node> {
        if let Some(h) = q.strip_prefix('#') {
            let id = u64::from_str_radix(h, 16).ok()?;
            return self.nodes.iter().find(|n| n.id.0 == id);
        }
        let last = |pred: &dyn Fn(&&Node) -> bool| {
            self.nodes.iter().rev().filter(pred).find(|n| !n.visible.is_empty()).or_else(|| self.nodes.iter().rev().find(pred))
        };
        if let Some(n) = last(&|n| n.path == q) {
            return Some(n);
        }
        let first = |pred: &dyn Fn(&&Node) -> bool| {
            self.nodes.iter().filter(pred).find(|n| !n.visible.is_empty()).or_else(|| self.nodes.iter().find(pred))
        };
        if let Some(n) = first(&|n| n.path.len() > q.len() && n.path.ends_with(q) && n.path.as_bytes()[n.path.len() - q.len() - 1] == b'/')
        {
            return Some(n);
        }
        // (what a menu is called is no entry of it)
        let called = |n: &&Node| n.label.eq_ignore_ascii_case(q);
        let entry = |n: &&Node| called(n) && n.role != Role::Menu && !(n.role == Role::Text && n.path.contains("popup/") && (n.path.ends_with("/whose") || n.path.contains("/title.")));
        first(&entry).or_else(|| first(&called))
    }
    /// A list is called what its panel is called.
    pub(crate) fn name_lists(&mut self) {
        for i in 0..self.nodes.len() {
            if self.nodes[i].role != Role::List || !self.nodes[i].label.is_empty() {
                continue;
            }
            let path = &self.nodes[i].path;
            let root = |n: &Node| n.role == Role::Panel && path.strip_prefix(n.path.trim_end_matches("/panel")).is_some_and(|x| x.starts_with('/'));
            let name = self.nodes.iter().filter(|n| root(n)).max_by_key(|n| n.path.len()).map(|n| n.label.clone()).unwrap_or_default();
            self.nodes[i].label = name;
        }
    }
    pub fn by_id(&self, id: Id) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }
    /// One line per widget: `path  role "label" = value [flags] x,y w×h`.
    pub fn dump(&self) -> String {
        let mut o = String::new();
        for n in &self.nodes {
            let _ = write!(o, "{}  {}", n.path, n.role.name());
            if !n.label.is_empty() {
                let _ = write!(o, " {:?}", n.label);
            }
            if !n.value.is_empty() {
                let _ = write!(o, " = {}", n.value_shown());
            }
            if !n.addr.is_empty() {
                let _ = write!(o, " @{}", n.addr);
            }
            if !n.command.is_empty() {
                let _ = write!(o, " !{}", n.command);
            }
            let f = n.flags.names();
            if !f.is_empty() {
                let _ = write!(o, " [{}]", f.join(" "));
            }
            if !n.reason.is_empty() {
                let _ = write!(o, " ({})", n.reason);
            }
            let r = n.rect;
            let _ = writeln!(
                o,
                " {},{} {}x{}{}",
                r.x.round(),
                r.y.round(),
                r.w.round(),
                r.h.round(),
                if n.visible.is_empty() { " offscreen" } else { "" }
            );
        }
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pn_base::rect;
    fn n(id: u64, path: &str, label: &str) -> Node {
        Node::new(Id(id), path.into(), Role::Button, label, rect(0., 0., 10., 10.), rect(0., 0., 10., 10.))
    }
    #[test]
    fn lookup() {
        let t = Tree {
            nodes: vec![n(1, "edit/inspector/Zoom", "Zoom"), n(2, "edit/viewer/Zoom", "Zoom"), n(255, "deliver/Export", "Start Export")],
        };
        assert_eq!(t.find("edit/viewer/Zoom").unwrap().id, Id(2));
        assert_eq!(t.find("viewer/Zoom").unwrap().id, Id(2));
        assert_eq!(t.find("Zoom").unwrap().id, Id(1));
        assert_eq!(t.find("start export").unwrap().id, Id(255));
        assert_eq!(t.find("#ff").unwrap().id, Id(255));
        assert!(t.find("oom").is_none());
        assert!(t.dump().contains("deliver/Export  button \"Start Export\" 0,0 10x10"));
    }
}
