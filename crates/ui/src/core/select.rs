//! The one selection / drag / marquee behaviour shared by lists, grids, timeline clips, nodes, keyframes, curve points and windows
//! (G-02, G-17 to G-22, GT-2, GT-3). The application owns one `Selection` of its object type; every panel passes the same one.
use super::grammar::{self, SelMode, Travel};
use super::input::{Key, Mods, MouseButton};
use super::layout::RectExt;
use super::value::EditPhase;
use super::{CmdPhase, Id, IdKey, Response, Sense, Ui};
use pn_base::{Rect, Vec2, vec2};
use std::collections::HashSet;
use std::hash::Hash;

/// Ordered set of selected objects of one kind, with an anchor (for ranges) and a lead (the one the cursor is on).
#[derive(Clone, Debug)]
pub struct Selection<K> {
    list: Vec<K>,
    set: HashSet<K>,
    /// Sum of the hashes of the keys: two selections with the same length and sum hold the same keys.
    sum: u64,
    /// New with every change of the keys or their order, different between selections.
    rev: u64,
    pub anchor: Option<K>,
    pub lead: Option<K>,
    /// Kind of an object: objects of another kind replace the selection instead of joining it.
    pub kind: Option<fn(&K) -> u64>,
}
impl<K> Default for Selection<K> {
    fn default() -> Self {
        Selection { list: vec![], set: HashSet::new(), sum: 0, rev: 0, anchor: None, lead: None, kind: None }
    }
}
impl<K: Clone + Eq + Hash> PartialEq for Selection<K> {
    fn eq(&self, o: &Self) -> bool {
        self.set == o.set
    }
}
impl<K: Clone + Eq + Hash> Selection<K> {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn of(keys: impl IntoIterator<Item = K>) -> Self {
        let mut s = Self::default();
        s.set(keys);
        s
    }
    pub fn with_kind(kind: fn(&K) -> u64) -> Self {
        Selection { kind: Some(kind), ..Self::default() }
    }
    pub fn contains(&self, k: &K) -> bool {
        self.set.contains(k)
    }
    /// Changes whenever the keys or their order change; for what is derived from a selection. 0 = empty from the start.
    pub fn rev(&self) -> u64 {
        self.rev
    }
    fn changed(&mut self) {
        static REV: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        self.rev = REV.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    fn drop_all(&mut self) {
        if !self.list.is_empty() {
            self.changed();
        }
        self.list.clear();
        self.set.clear();
        self.sum = 0;
    }
    /// Says whether two selections hold the same keys, without comparing them.
    fn content(&self) -> (usize, u64) {
        (self.list.len(), self.sum)
    }
    pub fn len(&self) -> usize {
        self.list.len()
    }
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
    /// In order of selection.
    pub fn iter(&self) -> impl Iterator<Item = &K> {
        self.list.iter()
    }
    pub fn to_vec(&self) -> Vec<K> {
        self.list.clone()
    }
    pub fn clear(&mut self) {
        self.drop_all();
        self.anchor = None;
        self.lead = None;
    }
    pub fn set(&mut self, keys: impl IntoIterator<Item = K>) {
        self.drop_all();
        for k in keys {
            self.add(k);
        }
    }
    pub fn add(&mut self, k: K) {
        if self.kind.is_some_and(|f| self.list.first().is_some_and(|x| f(x) != f(&k))) {
            self.drop_all();
        }
        if self.set.insert(k.clone()) {
            self.sum = self.sum.wrapping_add(sum_of(&k));
            self.list.push(k);
            self.changed();
        }
    }
    pub fn remove(&mut self, k: &K) {
        if self.set.remove(k) {
            self.sum = self.sum.wrapping_sub(sum_of(k));
            self.list.retain(|x| x != k);
            self.changed();
        }
    }
    pub fn toggle(&mut self, k: K) {
        if self.contains(&k) { self.remove(&k) } else { self.add(k) }
    }
    pub fn replace(&mut self, k: K) {
        self.drop_all();
        self.add(k.clone());
        self.anchor = Some(k.clone());
        self.lead = Some(k);
    }
    /// Keep only keys that still exist.
    pub fn retain(&mut self, f: impl Fn(&K) -> bool) {
        let n = self.list.len();
        self.list.retain(|k| f(k));
        if self.list.len() != n {
            self.set = self.list.iter().cloned().collect();
            self.sum = self.list.iter().fold(0, |s, k| s.wrapping_add(sum_of(k)));
            self.changed();
        }
        self.anchor = self.anchor.take().filter(|k| f(k));
        self.lead = self.lead.take().filter(|k| f(k));
    }
    /// Apply a click.
    pub fn click(&mut self, k: K, mode: SelMode, range: &dyn Fn(&K, &K) -> Vec<K>) {
        match mode {
            SelMode::Replace => self.replace(k),
            SelMode::Toggle => {
                self.toggle(k.clone());
                self.anchor = Some(k.clone());
                self.lead = Some(k);
            }
            SelMode::Extend => {
                let a = self.anchor.clone().unwrap_or_else(|| k.clone());
                self.set(range(&a, &k));
                self.add(k.clone());
                self.anchor = Some(a);
                self.lead = Some(k);
            }
        }
    }
}

fn sum_of<K: Hash>(k: &K) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    k.hash(&mut h);
    h.finish()
}

#[derive(Clone, Debug, PartialEq)]
pub enum ItemEvent<K> {
    /// The selection changed. `true` = by a plain click (the playhead follows, G-03).
    Selected(bool),
    /// Double click: open it (G-18).
    Open(K),
    /// Right press: show its menu (it is selected already; None = background).
    Menu(Option<K>, Vec2),
    /// Enter: edit the name in place (G-27).
    Rename(K),
    /// Another object verb (GT-3) reached this collection, only with `ItemsOpts::verbs`.
    Verb(String),
    /// ⌥-click on the background: make a new one there (G-20).
    Create(Vec2),
}
/// Direct manipulation of the selected items.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemsMove<K> {
    pub phase: EditPhase,
    /// Motion since the press; slowed and kept on one axis while ⇧ is held.
    pub total: Vec2,
    /// ⌥: the original stays, a copy moves.
    pub copy: bool,
    /// ⌘: only to targets (GT-7).
    pub stepped: bool,
    /// ⇧: no snapping.
    pub careful: bool,
    /// Item under the press.
    pub grabbed: K,
}
#[derive(Copy, Clone, Debug)]
pub struct ItemsOpts {
    /// Rubber band on the background.
    pub marquee: bool,
    /// Selected items can be moved by dragging (`ItemsMove`).
    pub movable: bool,
    /// `selection.prev/next/first/last/extend…/all` act here while the lead belongs to this collection and the application did not
    /// take the command before.
    pub nav: bool,
    /// Object verbs are reported as events while the selection belongs to this collection.
    pub verbs: bool,
    /// Scroll offset of the content, so that a marquee stays attached to it.
    pub scroll: Vec2,
    /// Only one item can be selected.
    pub single: bool,
    /// ⌥-click on the background creates (curves, node canvas).
    pub create: bool,
    /// The collection is a place (media grid, node canvas, picture): a press on its background clears what is selected in it. Everywhere else
    /// a press on nothing does nothing (G-17).
    pub clears: bool,
}
impl Default for ItemsOpts {
    fn default() -> Self {
        ItemsOpts { marquee: true, movable: false, nav: true, verbs: false, scroll: vec2(0.0, 0.0), single: false, create: false, clears: false }
    }
}
struct Band<K> {
    /// Content coordinates.
    origin: Vec2,
    base: Vec<K>,
    /// What was selected, lead last, for a band that catches nothing.
    was: (Vec<K>, Option<K>),
}
struct State<K> {
    band: Option<Band<K>>,
    pending: Option<(K, SelMode)>,
    moving: Option<K>,
    /// Widget whose press drives the move (one object may be shown twice).
    driver: Id,
    travel: Travel,
    began: bool,
}
impl<K> Default for State<K> {
    fn default() -> Self {
        State { band: None, pending: None, moving: None, driver: Id::NONE, travel: Travel::default(), began: false }
    }
}
/// What an item should look like.
#[derive(Clone, Debug)]
pub struct ItemOut {
    pub resp: Response,
    pub selected: bool,
    /// Selected or about to be selected by the rubber band.
    pub lit: bool,
    /// The item is part of the selection being dragged.
    pub dragging: bool,
}
/// One pass over a collection: `begin`, `item` for every visible item (back to front), `end`.
pub struct Items<'a, K> {
    id: Id,
    area: Rect,
    o: ItemsOpts,
    sel: &'a mut Selection<K>,
    /// What was selected before.
    before: (usize, u64),
    range: &'a dyn Fn(&K, &K) -> Vec<K>,
    band: Option<Rect>,
    band_hits: Vec<K>,
    events: Vec<ItemEvent<K>>,
    mv: Option<ItemsMove<K>>,
    driven: bool,
    clicked: bool,
    /// Something stands in it.
    any: bool,
    /// Where the lead was drawn.
    at: Option<Rect>,
    /// The background (empty space) of the collection.
    pub bg: Response,
}
impl<'a, K: Clone + Eq + Hash + 'static> Items<'a, K> {
    /// `range(a, b)` lists the keys between two items for ⇧-click.
    pub fn begin(
        ui: &mut Ui,
        key: impl IdKey,
        area: Rect,
        sel: &'a mut Selection<K>,
        range: &'a dyn Fn(&K, &K) -> Vec<K>,
        o: ItemsOpts,
    ) -> Items<'a, K> {
        let id = ui.make_id(key);
        let before = sel.content();
        let mut events = vec![];
        let mut band = None;
        let bg = ui.interact(area, id, Sense::CLICK | Sense::DRAG);
        let keep = ui.input.mods.0 & (Mods::CMD.0 | Mods::SHIFT.0 | Mods::ALT.0) != 0;
        if bg.clicked {
            if o.create && grammar::makes_copy(ui.input.mods) {
                events.push(ItemEvent::Create(ui.input.mouse));
            } else if !keep && o.clears {
                sel.clear();
            }
        }
        if bg.right_clicked {
            if !keep && o.clears {
                sel.clear();
            }
            events.push(ItemEvent::Menu(None, ui.input.mouse));
        }
        if bg.drag_started && o.marquee && bg.button == MouseButton::Left {
            let base = if ui.input.mods.0 & (Mods::CMD.0 | Mods::SHIFT.0) != 0 { sel.to_vec() } else { vec![] };
            ui.state::<State<K>>(id).band = Some(Band { origin: bg.origin + o.scroll, base, was: (sel.to_vec(), sel.lead.clone()) });
        }
        let st = ui.state::<State<K>>(id);
        if let Some(b) = &st.band {
            if !bg.dragging {
                st.band = None;
            } else {
                band = Some(b.origin - o.scroll);
            }
        }
        let mut band = band.map(|a| Rect::from_points(a, ui.input.mouse));
        if band.is_some() {
            ui.autoscroll(area);
            if ui.input.take(Mods::NONE, Key::Escape) {
                let was = ui.state::<State<K>>(id).band.take().map(|b| if o.clears { (b.base, sel.lead.clone()) } else { b.was });
                let (base, lead) = was.unwrap_or_default();
                sel.set(base);
                sel.lead = lead;
                ui.release();
                band = None;
            }
        }
        Items { id, area, o, sel, before, range, band, band_hits: vec![], events, mv: None, driven: false, clicked: false, any: false, at: None, bg }
    }
    pub fn id(&self) -> Id {
        self.id
    }
    pub fn selection(&self) -> &Selection<K> {
        self.sel
    }
    pub fn selection_mut(&mut self) -> &mut Selection<K> {
        self.sel
    }
    pub fn select_only(&mut self, k: K) {
        self.sel.replace(k);
    }
    /// Register an item. Call in painting order; later items are in front.
    pub fn item(&mut self, ui: &mut Ui, key: impl IdKey, k: &K, r: Rect) -> ItemOut {
        let id = self.id.child(key);
        let resp = ui.interact(r, id, Sense::CLICK | Sense::DRAG);
        self.item_resp(ui, k, r, resp)
    }
    /// Like `item` with an existing response (custom hit shapes).
    pub fn item_resp(&mut self, ui: &mut Ui, k: &K, r: Rect, resp: Response) -> ItemOut {
        let mode = if self.o.single { SelMode::Replace } else { grammar::select_mode(ui.input.mods) };
        let sel = self.sel.contains(k);
        self.any = true;
        if sel && self.sel.lead.as_ref() == Some(k) {
            self.at = Some(r);
        }
        if resp.pressed {
            let st = ui.state::<State<K>>(self.id);
            st.pending = None;
            match (mode, sel) {
                // Selected items wait for the release so that the whole selection can be dragged.
                (SelMode::Replace | SelMode::Toggle, true) => st.pending = Some((k.clone(), mode)),
                _ => {
                    self.sel.click(k.clone(), mode, self.range);
                    self.clicked = mode == SelMode::Replace;
                }
            }
            if self.sel.contains(k) {
                self.sel.lead = Some(k.clone());
            }
        }
        if resp.right_clicked {
            if !sel {
                self.sel.replace(k.clone());
            }
            self.sel.lead = Some(k.clone());
            self.events.push(ItemEvent::Menu(Some(k.clone()), ui.input.mouse));
        }
        if resp.drag_started && resp.button == MouseButton::Left {
            let movable = self.o.movable;
            let st = ui.state::<State<K>>(self.id);
            st.pending = None;
            if movable {
                st.moving = Some(k.clone());
                st.driver = resp.id;
                st.began = false;
                st.travel = Travel::default();
            }
        }
        if resp.clicked {
            if let Some((p, m)) = ui.state::<State<K>>(self.id).pending.take() {
                if p == *k {
                    self.sel.click(p, m, self.range);
                    self.clicked = m == SelMode::Replace;
                }
            }
            if resp.double_clicked {
                self.events.push(ItemEvent::Open(k.clone()));
            }
        }
        // pressed harder than a click: opens, as a double click does (GT-1)
        if resp.held && ui.force_press() {
            ui.state::<State<K>>(self.id).pending = None;
            ui.end_press();
            self.events.push(ItemEvent::Open(k.clone()));
        }
        if self.o.movable && ui.state::<State<K>>(self.id).moving.is_some() && ui.state::<State<K>>(self.id).driver == resp.id {
            self.drive_move(ui, k, &resp);
        }
        let mut lit = self.sel.contains(k);
        if let Some(b) = self.band {
            let hit = b.overlaps(&r);
            if hit {
                self.band_hits.push(k.clone());
            }
            lit = if ui.input.mods.cmd() { lit != hit } else { lit || hit };
        }
        let dragging =
            self.mv.as_ref().is_some_and(|m| m.phase == EditPhase::Change || m.phase == EditPhase::Begin) && self.sel.contains(k);
        ItemOut { resp, selected: self.sel.contains(k), lit, dragging }
    }
    fn drive_move(&mut self, ui: &mut Ui, k: &K, r: &Response) {
        self.driven = true;
        let m = ui.input.mods;
        let st = ui.state::<State<K>>(self.id);
        let began = st.began;
        st.travel.add(r.delta, m);
        let total = st.travel.total;
        let mut mv = ItemsMove {
            phase: EditPhase::Change,
            total,
            copy: grammar::makes_copy(m),
            stepped: grammar::stepped(m),
            careful: grammar::careful(m),
            grabbed: k.clone(),
        };
        if ui.input.take(Mods::NONE, Key::Escape) {
            ui.state::<State<K>>(self.id).moving = None;
            ui.release();
            ui.relayout();
            mv.phase = EditPhase::Cancel;
            mv.total = vec2(0.0, 0.0);
            self.mv = began.then_some(mv);
            return;
        }
        if r.drag_ended || (!r.held && !r.dragging) {
            ui.state::<State<K>>(self.id).moving = None;
            mv.phase = EditPhase::End;
            self.mv = began.then_some(mv);
            return;
        }
        mv.phase = if began { EditPhase::Change } else { EditPhase::Begin };
        ui.state::<State<K>>(self.id).began = true;
        ui.autoscroll(self.area);
        self.mv = Some(mv);
    }
    /// The current move of the selection, if the collection is movable.
    pub fn moved(&self) -> Option<&ItemsMove<K>> {
        self.mv.as_ref()
    }
    /// Finish: rubber band and keyboard. `all` lists every key in order; `nav(lead, dx, dy)` finds the sibling.
    pub fn end(
        mut self,
        ui: &mut Ui,
        all: &dyn Fn() -> Vec<K>,
        nav: &dyn Fn(Option<&K>, i32, i32) -> Option<K>,
    ) -> (Vec<ItemEvent<K>>, Option<ItemsMove<K>>) {
        // The dragged item is scrolled out of view or gone: the pointer still drives the move.
        if !self.driven {
            let (moving, driver) = {
                let st = ui.state::<State<K>>(self.id);
                (st.moving.clone(), st.driver)
            };
            if let Some(k) = moving {
                let mut r = Response::new(driver, self.area);
                r.held = ui.active() == driver && ui.input.released.is_none();
                r.dragging = r.held;
                r.delta = if r.held { ui.input.delta } else { vec2(0.0, 0.0) };
                self.drive_move(ui, &k, &r);
            }
        }
        if let Some(b) = self.band {
            let (base, was) = ui.state::<State<K>>(self.id).band.as_ref().map_or_else(Default::default, |x| (x.base.clone(), x.was.clone()));
            let hits = std::mem::take(&mut self.band_hits);
            let mut s: Vec<K> = base.clone();
            if ui.input.mods.cmd() {
                let h: HashSet<K> = hits.iter().cloned().collect();
                s.retain(|k| !h.contains(k));
                s.extend(hits.into_iter().filter(|k| !base.contains(k)));
            } else {
                s.extend(hits);
            }
            if s.is_empty() && !self.o.clears {
                // a band that catches nothing has taken nothing away
                self.sel.set(was.0);
                self.sel.lead = was.1;
            } else {
                self.sel.lead = s.last().cloned();
                self.sel.anchor = s.first().cloned();
                self.sel.set(s);
            }
            let t = ui.theme;
            let area = self.area;
            ui.overlay(|ui| {
                ui.draw.push_clip(area);
                ui.draw.rect(b, t.lift(0.06));
                let h = ui.draw.hair();
                ui.draw.dashed_rect(b, h, t.sel_edge.alpha(0.8), 4.0, 3.0, 0.0);
                ui.draw.pop_clip();
            });
        }
        // With full keyboard access a collection is a stop of Tab (8.4); what Tab comes to is not chosen by that.
        if self.any && self.o.nav {
            ui.list_stop(self.id, self.area);
        }
        if let Some(r) = self.at.filter(|_| !ui.m.subject_param) {
            ui.subject_at(r.intersect(&self.area));
        }
        self.commands(ui, all, nav);
        if self.before != self.sel.content() {
            self.events.push(ItemEvent::Selected(self.clicked));
            ui.relayout();
        }
        // The panel shows the subject when the lead lives in this collection.
        if self.sel.lead.as_ref().is_some_and(|l| self.sel.contains(l) && nav(Some(l), 0, 0).as_ref() == Some(l)) {
            ui.mark_subject();
        }
        (self.events, self.mv)
    }
    fn commands(&mut self, ui: &mut Ui, all: &dyn Fn() -> Vec<K>, nav: &dyn Fn(Option<&K>, i32, i32) -> Option<K>) {
        let Some((c, CmdPhase::Press | CmdPhase::Tap)) = ui.peek_command() else { return };
        let c = c.to_string();
        let mine = self.sel.lead.as_ref().is_some_and(|l| self.sel.contains(l) && nav(Some(l), 0, 0).as_ref() == Some(l));
        // what has the keyboard takes the verbs itself
        if c.starts_with("object.") && ui.verbs_claimed() {
            return;
        }
        // … and an edge or a slider its steps
        if c.starts_with("object.nudge") && ui.value_has_keys() && ui.m.value_keys != self.id {
            return;
        }
        // the arrows are for the collection that has the keyboard, whatever is chosen elsewhere
        let goes = matches!(c.as_str(), "selection.prev" | "selection.next" | "selection.first" | "selection.last");
        let keys = ui.list_with_keys();
        if goes && self.o.nav && keys == Some(self.id) && !mine {
            let back = matches!(c.as_str(), "selection.prev" | "selection.last");
            let mut l = all();
            // (what its arrows come to and "all" leaves out: a draft)
            let first = || nav(None, 0, 1);
            if let Some(k) = if back { l.pop().or_else(first) } else { l.into_iter().next().or_else(first) } {
                ui.command(&c);
                self.sel.replace(k);
                ui.relayout();
            }
            return;
        }
        if !mine || goes && keys.is_some_and(|k| k != self.id) {
            return;
        }
        let (dy, extend) = match c.as_str() {
            "selection.prev" => (-1, false),
            "selection.next" => (1, false),
            "selection.first" => (i32::MIN, false),
            "selection.last" => (i32::MAX, false),
            "selection.extendPrev" => (-1, true),
            "selection.extendNext" => (1, true),
            _ => (0, false),
        };
        if dy != 0 && self.o.nav {
            ui.command(&c);
            if let Some(n) = nav(self.sel.lead.as_ref(), 0, dy) {
                let mode = if extend && !self.o.single { SelMode::Extend } else { SelMode::Replace };
                self.sel.click(n, mode, self.range);
                ui.relayout();
            }
            return;
        }
        match c.as_str() {
            "selection.all" if self.o.nav && !self.o.single => {
                ui.command(&c);
                let a = all();
                self.sel.set(a);
                ui.relayout();
            }
            "selection.none" if self.o.nav => {
                ui.command(&c);
                self.sel.clear();
            }
            "object.edit" if self.o.verbs && !ui.m.subject_param => {
                ui.command(&c);
                self.events.push(ItemEvent::Rename(self.sel.lead.clone().unwrap()));
            }
            "object.open" if self.o.verbs && !ui.m.subject_param => {
                ui.command(&c);
                self.events.push(ItemEvent::Open(self.sel.lead.clone().unwrap()));
            }
            c if self.o.verbs && c.starts_with("object.") && !ui.m.subject_param => {
                ui.command(c);
                self.events.push(ItemEvent::Verb(c.to_string()));
            }
            _ => {}
        }
    }
}
impl Ui {
    /// A drag over this area should scroll it when the pointer is near its edges.
    pub fn autoscroll(&mut self, _area: Rect) {
        self.m.autoscroll = true;
        self.out.repaint = true;
    }
    /// Auto-scroll velocity (points per second) for a scrollable rect during drags.
    pub(crate) fn autoscroll_velocity(&self, r: Rect) -> Vec2 {
        if !(self.m.autoscroll_prev || self.m.dnd.is_some()) {
            return vec2(0.0, 0.0);
        }
        let p = self.input.mouse;
        let e = grammar::AUTOSCROLL_EDGE;
        let f = |a: f32, lo: f32, hi: f32| {
            let t = if a < lo + e {
                -(lo + e - a)
            } else if a > hi - e {
                a - (hi - e)
            } else {
                return 0.0;
            };
            t.signum() * (grammar::AUTOSCROLL_MIN + (grammar::AUTOSCROLL_MAX - grammar::AUTOSCROLL_MIN) * (t.abs() / (2.0 * e)).min(1.0))
        };
        let wide = r.inset(-48.0);
        if !wide.contains(p) {
            return vec2(0.0, 0.0);
        }
        vec2(if r.w > 3.0 * e { f(p.x, r.x, r.r()) } else { 0.0 }, if r.h > 3.0 * e { f(p.y, r.y, r.b()) } else { 0.0 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn range(a: &u32, b: &u32) -> Vec<u32> {
        (*a.min(b)..=*a.max(b)).collect()
    }
    #[test]
    fn clicks() {
        let mut s = Selection::new();
        s.click(3, SelMode::Replace, &range);
        s.click(6, SelMode::Extend, &range);
        assert_eq!(s.to_vec(), [3, 4, 5, 6]);
        s.click(4, SelMode::Extend, &range);
        assert_eq!(s.to_vec(), [3, 4]);
        s.click(9, SelMode::Toggle, &range);
        assert_eq!(s.len(), 3);
        s.click(3, SelMode::Toggle, &range);
        assert!(!s.contains(&3));
        s.retain(|k| *k < 5);
        assert_eq!(s.to_vec(), [4]);
        assert_eq!(s, Selection::of([4]));
    }
    #[test]
    fn one_kind_at_a_time() {
        let mut s = Selection::with_kind(|k: &u32| (*k / 100) as u64);
        s.click(1, SelMode::Replace, &range);
        s.click(2, SelMode::Toggle, &range);
        assert_eq!(s.len(), 2);
        s.click(101, SelMode::Toggle, &range);
        assert_eq!(s.to_vec(), [101]);
    }
}
