//! Where the keyboard goes (7.1, 8.4): Tab from stop to stop, the arrows inside a group, both the way the eye reads.
use super::input::{Key, Mods};
use super::layout::RectExt;
use super::{Id, Ui};
use pn_base::Rect;

/// What holds together: the way goes through one before it goes on to the next.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum AreaKind {
    /// A panel or a bar.
    Place,
    /// What scrolls: it stands where it is seen, wherever its content is.
    Scroll,
    /// One stop of Tab; the arrows go through what is in it.
    Group,
}
#[derive(Copy, Clone, Debug)]
pub(crate) struct Area {
    parent: Option<u16>,
    rect: Rect,
    layer: u16,
    kind: AreaKind,
    id: Id,
}
#[derive(Copy, Clone, Debug)]
pub(crate) struct Focusable {
    pub id: Id,
    pub layer: u16,
    pub field: bool,
    /// The arrows are its own: a stop of its own in a group too.
    pub alone: bool,
    pub rect: Rect,
    pub area: Option<u16>,
}
#[derive(Debug, PartialEq)]
pub(crate) struct Stop {
    /// The group whose things these are.
    pub group: Id,
    pub items: Vec<Id>,
}
/// Lines from the top, in a line from the left. What begins above the middle of the first of a line is in it.
fn reading<T>(mut v: Vec<(Rect, T)>) -> Vec<(Rect, T)> {
    v.sort_by(|a, b| a.0.y.total_cmp(&b.0.y).then(a.0.x.total_cmp(&b.0.x)));
    let mut out = Vec::with_capacity(v.len());
    let mut rest = v.into_iter().peekable();
    while let Some(head) = rest.next() {
        let mid = head.0.y + head.0.h * 0.5;
        let mut line = vec![head];
        while let Some(x) = rest.next_if(|x| x.0.y < mid) {
            line.push(x);
        }
        line.sort_by(|a, b| a.0.x.total_cmp(&b.0.x).then(a.0.y.total_cmp(&b.0.y)));
        out.append(&mut line);
    }
    out
}
#[derive(Copy, Clone)]
enum Child {
    Item(usize),
    Area(u16),
}
struct Way<'a> {
    areas: &'a [Area],
    list: &'a [Focusable],
    /// Children of the root, then of every area.
    of: Vec<Vec<Child>>,
}
impl Way<'_> {
    fn new<'a>(areas: &'a [Area], list: &'a [Focusable]) -> Way<'a> {
        let mut of: Vec<Vec<Child>> = vec![vec![]; areas.len() + 1];
        let at = |a: Option<u16>| a.map_or(0, |a| a as usize + 1);
        let mut known = vec![false; areas.len()];
        for (i, f) in list.iter().enumerate() {
            of[at(f.area)].push(Child::Item(i));
            let mut a = f.area;
            while let Some(k) = a.filter(|k| !std::mem::replace(&mut known[*k as usize], true)) {
                a = areas[k as usize].parent;
                of[at(a)].push(Child::Area(k));
            }
        }
        Way { areas, list, of }
    }
    fn rect(&self, c: Child) -> Rect {
        match c {
            Child::Item(i) => self.list[i].rect,
            // a group is as large as what is in it
            Child::Area(a) if self.areas[a as usize].kind == AreaKind::Group => {
                let mut r = self.of[a as usize + 1].iter().map(|c| self.rect(*c));
                let first = r.next().unwrap_or_default();
                r.fold(first, |a, b| Rect::from_points(pn_base::vec2(a.x.min(b.x), a.y.min(b.y)), pn_base::vec2(a.r().max(b.r()), a.b().max(b.b()))))
            }
            Child::Area(a) => self.areas[a as usize].rect,
        }
    }
    fn walk(&self, at: usize, group: Option<Id>, out: &mut Vec<Stop>) {
        for (_, c) in reading(self.of[at].iter().map(|c| (self.rect(*c), *c)).collect()) {
            match c {
                Child::Item(i) => {
                    let f = &self.list[i];
                    match group.filter(|_| !f.alone) {
                        Some(g) => match out.iter_mut().rev().find(|s| s.group == g) {
                            Some(s) => s.items.push(f.id),
                            None => out.push(Stop { group: g, items: vec![f.id] }),
                        },
                        None => out.push(Stop { group: Id::NONE, items: vec![f.id] }),
                    }
                }
                Child::Area(a) => {
                    let of = &self.areas[a as usize];
                    let group = group.or((of.kind == AreaKind::Group).then_some(of.id));
                    self.walk(a as usize + 1, group, out);
                }
            }
        }
    }
}
/// The edges of panels.
const EDGES: &str = "edges";
/// The stops of Tab in their order.
pub(crate) fn stops(areas: &[Area], list: &[Focusable]) -> Vec<Stop> {
    let mut out = vec![];
    Way::new(areas, list).walk(0, None, &mut out);
    if let Some(i) = out.iter().position(|s| s.group == Id::new(EDGES)) {
        let edges = out.remove(i);
        out.push(edges);
    }
    out
}
impl Ui {
    fn begin_area(&mut self, kind: AreaKind, id: Id, rect: Rect) {
        let layer = self.cur_layer();
        let parent = self.cur_area();
        self.areas.push(self.m.areas.len() as u16);
        self.m.areas.push(Area { parent, rect, layer, kind, id });
    }
    /// The innermost area of this layer: what lies over an area is not in it.
    fn cur_area(&self) -> Option<u16> {
        let layer = self.cur_layer();
        self.areas.iter().rev().copied().find(|a| self.m.areas[*a as usize].layer == layer)
    }
    /// A bar or another place of its own: the keyboard goes through it before it goes on.
    pub fn focus_place<R>(&mut self, r: Rect, f: impl FnOnce(&mut Ui) -> R) -> R {
        self.begin_area(AreaKind::Place, Id::NONE, r);
        let out = f(self);
        self.areas.pop();
        out
    }
    /// The same, for what is not built in one piece.
    pub fn place_begin(&mut self, r: Rect) {
        self.begin_area(AreaKind::Place, Id::NONE, r);
    }
    pub fn place_end(&mut self) {
        self.areas.pop();
    }
    /// Controls that stand together: Tab stops once, the arrows go from one to the next. (Fields, and what uses the arrows itself, stay stops.)
    pub fn focus_group<R>(&mut self, id: Id, f: impl FnOnce(&mut Ui) -> R) -> R {
        self.begin_area(AreaKind::Group, id, Rect::default());
        let out = f(self);
        self.areas.pop();
        out
    }
    /// A line of a list that is pressed (and is no object): one stop with the others of its list, the arrows go from one to the next.
    pub fn press_row(&mut self, list: &'static str, r: Rect, id: Id) -> super::Response {
        self.focus_group(Id::new(list), |ui| ui.interact(r, id, super::Sense::PART))
    }
    /// A stop for what the pointer gets hold of in another way (the end of a wire): true when Space or Return pressed it.
    pub fn key_stop(&mut self, list: Id, r: Rect, id: Id) -> bool {
        if !self.focus_walks() && !self.record || self.out_of_reach(r) {
            return false;
        }
        // (it is read where it begins)
        self.focus_group(list, |ui| ui.focusable(id, Rect { h: r.h.min(1.0), ..r }, false, false));
        self.come_to(id, r);
        if self.focus_ring(id) {
            self.ring(r, crate::theme::R3);
        }
        let hit = self.has_focus(id)
            && self.m.popups.last().is_none_or(|p| !p.menu)
            && (self.input.take(Mods::NONE, Key::Space) || self.input.take(Mods::NONE, Key::Enter));
        if hit {
            self.m.pressed_by_key = id;
        }
        hit
    }
    /// Was it pressed by a key in this pass? (Where a press chooses and a second one opens, a key does both.)
    pub fn pressed_by_key(&self, id: Id) -> bool {
        self.m.pressed_by_key == id && !id.is_none()
    }
    /// `focus_group` for what is not built in one piece.
    pub fn group_begin(&mut self, id: Id) {
        self.begin_area(AreaKind::Group, id, Rect::default());
    }
    /// Was something in it pressed by key in this pass?
    pub fn group_end(&mut self) -> bool {
        let Some(g) = self.areas.pop() else { return false };
        let Some(f) = self.m.focusables.iter().find(|f| f.id == self.m.pressed_by_key) else { return false };
        let mut a = f.area;
        while let Some(k) = a.filter(|k| *k != g) {
            a = self.m.areas[k as usize].parent;
        }
        a.is_some()
    }
    /// `[` and `]` on a slider that is no parameter (G-34): how many units it goes; with `⇧` a tenth of one, with `⌘` ten.
    pub fn nudged(&mut self, id: Id) -> f32 {
        if !self.has_focus(id) || !self.m.focus_visible {
            return 0.0;
        }
        use crate::core::grammar::{FINE, STEPPED};
        for (c, k) in [("Back", -1.0), ("Forward", 1.0), ("BackFine", -FINE), ("ForwardFine", FINE), ("BackStepped", -STEPPED), ("ForwardStepped", STEPPED)] {
            if self.command(&format!("object.nudge{c}")) {
                self.m.nudged = self.pass_no();
                return k;
            }
        }
        0.0
    }
    pub(crate) fn focus_scroll_begin(&mut self, r: Rect) {
        self.begin_area(AreaKind::Scroll, Id::NONE, r);
    }
    pub(crate) fn focus_scroll_end(&mut self) {
        self.areas.pop();
    }
    /// Is what is being built in something that scrolls?
    pub(crate) fn scrolls(&self) -> bool {
        let mut a = self.cur_area();
        while let Some(k) = a.map(|a| &self.m.areas[a as usize]) {
            if k.kind == AreaKind::Scroll {
                return true;
            }
            a = k.parent;
        }
        false
    }
    /// Register a widget in the focus order.
    pub(crate) fn focusable(&mut self, id: Id, rect: Rect, field: bool, alone: bool) {
        if !self.is_enabled() {
            return;
        }
        let layer = self.cur_layer();
        let area = self.cur_area();
        self.m.focusables.push(Focusable { id, layer, field, alone: alone || field, rect, area });
        if self.m.focus == id {
            self.m.focus_seen = true;
        }
    }
    /// A collection (a list, a tree, a grid, a graph, the points of a curve): one stop of Tab, whose arrows go through what stands in it.
    pub fn list_stop(&mut self, id: Id, area: Rect) {
        if area.is_empty() || !(self.record || self.m.asked || self.focus_walks()) {
            return;
        }
        // (it is read where it begins: what stands in it comes after it)
        self.focusable(id, Rect { h: 1.0, ..area }, false, true);
        self.come_to(id, area);
        let clip = self.draw.clip_rect();
        let r = if area.overlaps(&clip) { area.intersect(&clip) } else { area };
        self.node(id, "list", r, super::Role::List, "", |_| {});
        if self.has_focus(id) {
            self.m.list_keys = id;
            if self.focus_ring(id) {
                let w = if self.increased_contrast() { 2.5 } else { 1.5 };
                self.ring(r.inset(1.0 + w + 0.5), crate::theme::R3);
            }
        }
    }
    /// One unit up or down of a value or an edge, as an assistive technology asks for it: it has the keyboard and `]` or `[` is pressed.
    pub fn step_value(&mut self, id: Id, up: bool) {
        self.set_focus(id, true);
        self.m.value_keys = id;
        self.m.ask.step = Some(up);
        self.repaint();
    }
    /// An edge that is pulled (between panels, under a track): a stop among the other edges, which come last; how far `[` and `]` pull it, in points.
    pub fn edge(&mut self, id: Id, r: Rect) -> f32 {
        if !self.focus_walks() && !self.record || self.out_of_reach(r) {
            return 0.0;
        }
        self.focus_group(Id::new(EDGES), |ui| ui.focusable(id, r, false, false));
        self.come_to(id, r);
        if self.focus_ring(id) {
            self.m.value_keys = id;
            self.ring(r, crate::theme::R2);
        }
        (self.nudged(id) * 10.0).round()
    }
    /// Steps that `[` and `]` ask for while the list has the keyboard and what is chosen in it can be carried.
    pub fn list_nudged(&mut self, list: Id) -> f32 {
        if self.list_with_keys() != Some(list) {
            return 0.0;
        }
        self.m.value_keys = list;
        self.nudged(list)
    }
    /// What has the keyboard is changed by `[` and `]`: a value, an edge.
    pub fn value_has_keys(&self) -> bool {
        self.keyed() && self.m.focus == self.m.value_keys
    }
    /// What has the keyboard takes the verbs itself (a wire that is removed).
    pub fn claim_verbs(&mut self, id: Id) {
        if self.focus_ring(id) && self.has_focus(id) {
            self.m.verb_keys = id;
        }
    }
    pub fn verbs_claimed(&self) -> bool {
        self.keyed() && self.m.focus == self.m.verb_keys
    }
    /// What has the keyboard is a part of a parameter, or takes the verbs itself: they are its.
    pub fn part_has_keys(&self) -> bool {
        self.verbs_claimed() || self.keyed() && self.m.part.as_ref().or(self.m.part_was.as_ref()).is_some()
    }
    /// The collection that has the keyboard.
    pub fn list_with_keys(&self) -> Option<Id> {
        let f = self.m.focus;
        (self.m.focus_visible && !f.is_none() && f == self.m.list_keys).then_some(f)
    }
    /// Out of view where nothing scrolls to it.
    fn out_of_reach(&self, r: Rect) -> bool {
        let v = r.intersect(&self.draw.clip_rect());
        (v.w < 0.5 || v.h < 0.5) && !self.scrolls()
    }
    /// The keyboard has just come to it: it comes into view.
    pub(crate) fn come_to(&mut self, id: Id, r: Rect) {
        if self.m.moved_to == id && !id.is_none() {
            self.m.moved_to = Id::NONE;
            if self.scrolls() {
                self.reveal(r);
            }
        }
    }
    /// Is this built although it may be out of view? The whole tree is recorded, or the keyboard walks and may come to it next.
    pub fn builds(&self, r: Rect) -> bool {
        if self.recording() || self.draw.visible(r) {
            return true;
        }
        let c = self.draw.clip_rect();
        self.walks() && r.y < c.b() + c.h && r.b() > c.y - c.h
    }
    /// A control has the keyboard by a key.
    pub fn walks(&self) -> bool {
        self.m.focus_visible && !self.m.focus.is_none() && self.focus_walks()
    }
    /// Tab goes through controls here.
    pub fn tab_walks(&self) -> bool {
        self.focus_walks()
    }
    /// A control has the keyboard by a key, or by whoever asks for the tree of the window (an assistive technology).
    fn keyed(&self) -> bool {
        self.m.focus_visible && !self.m.focus.is_none() && (self.record || self.focus_walks())
    }
    /// The stops of the topmost layer, or of the layer that has the keyboard.
    fn focus_stops(&self) -> Vec<Stop> {
        let z = self.focus_layer().map_or(i32::MIN, |l| l.z);
        // Popovers and questions are small: every control in them is reached.
        let all = z > i32::MIN || self.opts.full_keyboard.unwrap_or_else(|| self.plat.full_keyboard());
        let cur_layer = self.m.focusables.iter().find(|f| f.id == self.m.focus).map(|f| f.layer);
        let cur_layer = cur_layer.filter(|l| self.m.layers[*l as usize].z >= z);
        let list: Vec<Focusable> = self
            .m
            .focusables
            .iter()
            .filter(|f| (f.field || all) && self.m.layers[f.layer as usize].z >= z && cur_layer.is_none_or(|l| l == f.layer))
            .copied()
            .collect();
        stops(&self.m.areas, &list)
    }
    /// Keyboard focus to the next or previous stop of the topmost layer; into a group where it was left.
    pub(crate) fn move_focus(&mut self, back: bool) -> bool {
        let stops = self.focus_stops();
        if stops.is_empty() {
            return false;
        }
        let n = stops.len();
        let i = stops.iter().position(|s| s.items.contains(&self.m.focus));
        // where what had the keyboard went away it goes on from there
        let on = |was: &Vec<Id>| stops.iter().position(|s| s.items.iter().any(|x| was.contains(x)));
        let went = self.m.went.as_ref().filter(|_| i.is_none()).and_then(|(order, at)| {
            let (before, behind) = (order[..*at].iter(), order[at + 1..].iter());
            if back { before.rev().chain(behind.rev()).find_map(on) } else { behind.chain(before).find_map(on) }
        });
        let s = &stops[went.unwrap_or(match (i, back) {
            (Some(i), false) => (i + 1) % n,
            (Some(i), true) => (i + n - 1) % n,
            (None, false) => 0,
            (None, true) => n - 1,
        })];
        let to = self.m.roved.get(&s.group).copied().filter(|r| s.items.contains(r)).unwrap_or(s.items[0]);
        self.focus_by_key(to);
        true
    }
    /// The arrows inside a group. Where they end they end: they do nothing else as long as the keyboard is in a group.
    pub(crate) fn rove(&mut self) {
        let Some(k) = self.input.peek_key() else { return };
        let back = match k.key {
            Key::Right | Key::Down => false,
            Key::Left | Key::Up => true,
            _ => return,
        };
        let held = !k.mods.is_empty() || self.m.focus.is_none() || !self.m.focus_visible || self.m.text_focus;
        if held || self.m.popups.last().is_some_and(|p| p.menu) {
            return;
        }
        let key = k.key;
        let Some(s) = self.focus_stops().into_iter().find(|s| s.items.contains(&self.m.focus)).filter(|s| s.items.len() > 1) else { return };
        self.input.take(Mods::NONE, key);
        let i = s.items.iter().position(|x| *x == self.m.focus).unwrap_or(0);
        if let Some(to) = if back { i.checked_sub(1) } else { Some(i + 1) }.and_then(|i| s.items.get(i)).copied() {
            self.m.roved.insert(s.group, to);
            self.focus_by_key(to);
        }
    }
    /// A verb while the keyboard is on a part of a parameter is for that parameter: it becomes the subject when something is done, not when it is passed.
    pub(crate) fn part_is_subject(&mut self, cmd: &str) -> bool {
        if !self.keyed() || !(cmd.starts_with("object.") || cmd.starts_with("keyframe.")) {
            return false;
        }
        let Some(a) = self.m.part.clone().filter(|a| *a != self.subject()) else { return false };
        self.choose_subject(&a);
        self.relayout();
        true
    }
    /// What has the keyboard is not there any more: where Tab stopped a moment ago, and at which of the stops that was.
    pub(crate) fn went(&self, id: Id) -> Option<(Vec<Vec<Id>>, usize)> {
        let f = self.m.focusables_prev.iter().find(|f| f.id == id)?;
        let all = self.focus_layer().is_some() || self.opts.full_keyboard.unwrap_or_else(|| self.plat.full_keyboard());
        let list: Vec<Focusable> = self.m.focusables_prev.iter().filter(|x| x.layer == f.layer && (x.field || all)).copied().collect();
        let order: Vec<Vec<Id>> = stops(&self.m.areas_prev, &list).into_iter().map(|s| s.items).collect();
        let at = order.iter().position(|s| s.contains(&id))?;
        Some((order, at))
    }
    fn focus_by_key(&mut self, to: Id) {
        self.set_focus(to, true);
        self.m.moved_to = to;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use pn_base::rect;

    fn item(n: u64, x: f32, y: f32, area: Option<u16>) -> Focusable {
        Focusable { id: Id(n), layer: 0, field: false, alone: false, rect: rect(x, y, 20.0, 20.0), area }
    }
    fn area(parent: Option<u16>, kind: AreaKind, r: Rect, id: u64) -> Area {
        Area { parent, rect: r, layer: 0, kind, id: Id(id) }
    }
    fn order(a: &[Area], l: &[Focusable]) -> Vec<Vec<u64>> {
        stops(a, l).iter().map(|s| s.items.iter().map(|i| i.0).collect()).collect()
    }
    #[test]
    fn the_way_is_the_way_of_the_eye() {
        // lines from the top, in a line from the left, however they were built
        let l = [item(4, 0.0, 40.0, None), item(2, 30.0, 3.0, None), item(1, 0.0, 0.0, None), item(3, 60.0, 5.0, None)];
        assert_eq!(order(&[], &l), [[1], [2], [3], [4]]);
        // one place after the other, though they stand side by side
        let a = [area(None, AreaKind::Place, rect(100.0, 0.0, 100.0, 200.0), 0), area(None, AreaKind::Place, rect(0.0, 0.0, 100.0, 200.0), 0)];
        let l = [item(3, 100.0, 0.0, Some(0)), item(4, 100.0, 50.0, Some(0)), item(1, 0.0, 0.0, Some(1)), item(2, 0.0, 50.0, Some(1))];
        assert_eq!(order(&a, &l), [[1], [2], [3], [4]]);
        // what has been scrolled out above its place comes after the header all the same
        let a = [area(None, AreaKind::Place, rect(0.0, 0.0, 100.0, 200.0), 0), area(Some(0), AreaKind::Scroll, rect(0.0, 30.0, 100.0, 170.0), 0)];
        let l = [item(2, 0.0, -300.0, Some(1)), item(3, 0.0, 60.0, Some(1)), item(1, 0.0, 5.0, Some(0))];
        assert_eq!(order(&a, &l), [[1], [2], [3]]);
    }
    #[test]
    fn a_group_is_one_stop_and_a_field_in_it_another() {
        let a = [area(None, AreaKind::Group, Rect::default(), 9), area(Some(0), AreaKind::Group, Rect::default(), 8)];
        let mut l = vec![item(3, 80.0, 0.0, Some(1)), item(1, 0.0, 0.0, Some(0)), item(2, 40.0, 0.0, Some(0)), item(5, 0.0, 30.0, None)];
        l[2].alone = true;
        assert_eq!(order(&a, &l), [vec![1, 3], vec![2], vec![5]]);
        assert_eq!(stops(&a, &l)[0].group, Id(9));
    }
}
