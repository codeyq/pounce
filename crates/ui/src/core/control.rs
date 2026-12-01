//! The control under a right press that nothing has a menu for (G-24): which one it is, a menu beside it that leaves the popover it lies in open, and pressing
//! it or typing into it from that menu.
use super::input::KeyEvent;
use super::{Id, Key, Mods, MouseButton, Node, Role, Ui};
use pn_base::{Rect, rect};

/// What a menu does to a control in the next pass.
#[derive(Clone, Debug, Default)]
pub(crate) struct Ask {
    /// It is pressed.
    pub press: Option<(Id, u64)>,
    /// A key that goes to whatever has the focus.
    pub key: Option<(Mods, Key)>,
}
impl Ui {
    /// A right press in this pass: what is drawn says what it is.
    pub(super) fn listen(&mut self) {
        self.m.asked = self.input.pressed.is_some_and(|p| p.0 == MouseButton::Right || p.0 == MouseButton::Left && self.input.mods.ctrl());
        if let (Some((mods, key)), None) = (self.m.ask.key.take(), &self.input.key) {
            self.input.key = Some(KeyEvent { key, mods, repeat: false });
        }
        if self.m.ask.press.is_some_and(|p| p.1 + 4 < self.pass_no) {
            self.m.ask.press = None;
        }
    }
    /// The control under a right press of this pass, when no menu was opened for it. To be asked when everything is drawn.
    pub fn control_asked(&self) -> Option<Node> {
        if !self.m.asked || self.input.pressed.is_none() || self.m.opened_in == self.pass_no {
            return None;
        }
        let p = self.input.mouse;
        let here = |n: &&Node| n.win == self.input.win && (n.visible.contains(p) || n.hit.contains(p)) && n.layer == self.m.hot_layer;
        let meant = |n: &&Node| is_control(n.role) || n.role == Role::Group && !n.addr.is_empty();
        let hot = self.m.nodes.iter().find(|n| n.id == self.m.hot && !n.id.is_none() && here(n) && is_control(n.role));
        // (something without a node of its own: what lies about it, the smallest)
        let about = || self.m.nodes.iter().filter(here).filter(meant).min_by(|a, b| (a.rect.w * a.rect.h).total_cmp(&(b.rect.w * b.rect.h)));
        hot.or_else(about).filter(|n| n.role != Role::MenuItem).cloned()
    }
    /// Opens the menu `id` at the pointer, over the popover that the control lies in.
    pub fn open_control_menu(&mut self, id: Id, n: &Node) {
        let of = self.m.layers.get(n.layer as usize).map_or(Id::NONE, |l| l.popup);
        let p = self.input.mouse;
        let at: Rect = rect(p.x + 2.0, p.y + 2.0, 0.0, 0.0);
        self.open_menu_above(id, of, at);
    }
    /// The control is pressed in the next pass, as a click would.
    pub fn press_next(&mut self, id: Id) {
        self.m.ask.press = Some((id, self.pass_no));
        self.repaint();
    }
    /// A key goes to what has the focus, in the next pass.
    pub fn type_next(&mut self, mods: Mods, key: Key) {
        self.m.ask.key = Some((mods, key));
        self.repaint();
    }
}
/// What a hand or a key acts on, and what shows something that can be asked about.
pub fn is_control(r: Role) -> bool {
    use Role::*;
    matches!(
        r,
        Button | Toggle | Checkbox | Radio | Switch | Slider | Knob | Fader | Meter | Field | TextArea | Number | Timecode | Dropdown | MenuItem | Tab | Row | TreeItem | Header | GridItem | Splitter | Color | Wheel | Curve | Canvas | Node | Key | Ruler | Link
    )
}
