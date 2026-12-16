//! Virtualized list, tree, table and thumbnail grid (C-21, C-22, C-23) on top of the shared selection behaviour.
use super::*;
use crate::color::Color;
use crate::core::select::ItemOut;
use crate::core::{Cursor, ItemEvent, Items, ItemsOpts, MouseButton, Selection, Sense, grammar};
use crate::i18n::tr;
use crate::render::Align;
use crate::text::{Elide, Font};
use crate::theme::*;
use pn_base::{Rect, rect, vec2};
use std::hash::Hash;

/// Ordered keys of a collection.
pub trait Keys<K> {
    fn count(&self) -> usize;
    fn key(&self, i: usize) -> K;
    fn find(&self, k: &K) -> Option<usize>;
}
impl<K: Clone + PartialEq> Keys<K> for [K] {
    fn count(&self) -> usize {
        self.len()
    }
    fn key(&self, i: usize) -> K {
        self[i].clone()
    }
    fn find(&self, k: &K) -> Option<usize> {
        self.iter().position(|x| x == k)
    }
}
impl<K: Clone + PartialEq> Keys<K> for Vec<K> {
    fn count(&self) -> usize {
        self.len()
    }
    fn key(&self, i: usize) -> K {
        self[i].clone()
    }
    fn find(&self, k: &K) -> Option<usize> {
        self.iter().position(|x| x == k)
    }
}
/// Rows identified by their index.
pub struct Rows(pub usize);
impl Keys<usize> for Rows {
    fn count(&self) -> usize {
        self.0
    }
    fn key(&self, i: usize) -> usize {
        i
    }
    fn find(&self, k: &usize) -> Option<usize> {
        (*k < self.0).then_some(*k)
    }
}
fn range_of<K: Clone>(keys: &dyn Keys<K>, a: &K, b: &K) -> Vec<K> {
    match (keys.find(a), keys.find(b)) {
        (Some(x), Some(y)) => (x.min(y)..=x.max(y)).map(|i| keys.key(i)).collect(),
        _ => vec![b.clone()],
    }
}
/// Sibling in reading order (G-35): `dy` steps, 0 = the item itself if it is here.
fn step<K>(keys: &dyn Keys<K>, lead: Option<&K>, dy: i32) -> Option<K> {
    let n = keys.count();
    if n == 0 {
        return None;
    }
    let cur = lead.and_then(|k| keys.find(k));
    if dy == 0 {
        return cur.map(|i| keys.key(i));
    }
    let i = match (cur, dy) {
        (_, i32::MIN) => 0,
        (_, i32::MAX) => n - 1,
        (None, _) => 0,
        (Some(i), _) => (i as i64 + dy as i64).clamp(0, n as i64 - 1) as usize,
    };
    Some(keys.key(i))
}

type Names<'a> = Option<&'a dyn Fn(usize) -> String>;
/// Plain list of equal rows.
pub struct ListView<'a> {
    key: &'a str,
    names: Names<'a>,
    verbs: bool,
    clears: bool,
    row_h: f32,
    stripes: bool,
    single: bool,
    pad: f32,
}
impl<'a> ListView<'a> {
    pub fn new(key: &'a str) -> Self {
        ListView { key, names: None, verbs: false, clears: false, row_h: dim::ROW, stripes: false, single: false, pad: 0.0 }
    }
    pub fn row_h(mut self, h: f32) -> Self {
        self.row_h = h;
        self
    }
    /// Names of the items, for people who listen and for automation paths: an item is found by its name instead of its place.
    pub fn names(mut self, f: &'a dyn Fn(usize) -> String) -> Self {
        self.names = Some(f);
        self
    }
    /// Object verbs (rename, remove, ...) reach this collection as events while it holds the selection.
    pub fn verbs(mut self) -> Self {
        self.verbs = true;
        self
    }
    /// A press beside the items clears the selection: for the grid that is the place of the items, not for panels that show them (G-17).
    pub fn clears(mut self) -> Self {
        self.clears = true;
        self
    }
    pub fn stripes(mut self) -> Self {
        self.stripes = true;
        self
    }
    pub fn single(mut self) -> Self {
        self.single = true;
        self
    }
    /// `paint(ui, index, rect, item)` for visible rows; the row background is already drawn. `item.lit` rows use promoted text.
    pub fn show<K: Clone + Eq + Hash + 'static>(
        self,
        ui: &mut Ui,
        r: Rect,
        keys: &dyn Keys<K>,
        sel: &mut Selection<K>,
        mut paint: impl FnMut(&mut Ui, usize, Rect, &ItemOut),
    ) -> Vec<ItemEvent<K>> {
        ui.push_scope(self.key);
        let range = |a: &K, b: &K| range_of(keys, a, b);
        let vid = ui.id_of("rows");
        let scroll = vec2(0.0, ui.scroll_state(vid).y as f32);
        let o = ItemsOpts { scroll, single: self.single, verbs: self.verbs, clears: self.clears, marquee: self.clears, ..Default::default() };
        let mut items = Items::begin(ui, "items", r, sel, &range, o);
        let rid = items.id().child("reveal");
        let reveal = std::mem::take(ui.state::<Option<usize>>(rid));
        let mut v = VirtualList::new("rows", keys.count(), self.row_h).pad(self.pad);
        v = v.reveal(reveal);
        let (stripes, names) = (self.stripes, self.names);
        v.show(ui, r, |ui, i, rr| {
            let k = keys.key(i);
            let it = items.item(ui, i, &k, rr);
            let hov = ui.over_free(rr);
            ui.row_fill(rr, it.lit, hov, stripes && i % 2 == 1);
            let said = said(ui, names, |ui| paint(ui, i, rr, &it));
            let sel = it.lit;
            let id = it.resp.id;
            named(ui, id, names, "row", i, rr, Role::Row, sel, said);
        });
        let before = items.selection().lead.clone();
        let (events, _) = items.end(ui, &|| (0..keys.count()).map(|i| keys.key(i)).collect(), &|l, _, dy| step(keys, l, dy));
        if sel.lead != before {
            *ui.state::<Option<usize>>(rid) = sel.lead.as_ref().and_then(|k| keys.find(k));
        }
        ui.pop_scope();
        events
    }
}

/// What is drawn for an item, in reading order, when the collection does not know names.
fn said(ui: &mut Ui, names: Names, f: impl FnOnce(&mut Ui)) -> String {
    if names.is_some() || !ui.record {
        f(ui);
        return String::new();
    }
    let old = ui.draw.words.replace(vec![]);
    f(ui);
    let w = std::mem::replace(&mut ui.draw.words, old).unwrap_or_default();
    w.join(", ")
}
/// Node of an item: by name when the collection knows names, else by place, read out as what it shows.
#[allow(clippy::too_many_arguments)]
fn named(ui: &mut Ui, id: Id, names: Names, kind: &str, i: usize, r: Rect, role: Role, lit: bool, said: String) {
    let addr = ui.m.item_addr.take().unwrap_or_default();
    match names {
        Some(f) => {
            let n = f(i);
            ui.node(id, n.as_str(), r, role, &n, |x| {
                x.flag(Flags::SELECTED, lit).addr = addr;
            });
        }
        None => {
            let said = if said.is_empty() { crate::i18n::trf("ui.row_n", &[("n", &(i + 1).to_string())]) } else { said };
            ui.node(id, (kind, i), r, role, &said, |x| {
                x.flag(Flags::SELECTED, lit).addr = addr;
            })
        }
    }
}
/// Thumbnail grid (C-22).
pub struct ThumbGrid<'a> {
    key: &'a str,
    reveal: Option<usize>,
    names: Names<'a>,
    verbs: bool,
    clears: bool,
    card: (f32, f32),
    gap: f32,
    pad: f32,
}
impl<'a> ThumbGrid<'a> {
    /// Card size in points.
    pub fn new(key: &'a str, w: f32, h: f32) -> Self {
        ThumbGrid { key, reveal: None, names: None, verbs: false, clears: false, card: (w, h), gap: 8.0, pad: 10.0 }
    }
    /// Names of the items, for people who listen and for automation paths: an item is found by its name instead of its place.
    pub fn names(mut self, f: &'a dyn Fn(usize) -> String) -> Self {
        self.names = Some(f);
        self
    }
    /// Scrolls to an item now; the selection stays.
    pub fn reveal(mut self, i: Option<usize>) -> Self {
        self.reveal = i;
        self
    }
    /// Object verbs (rename, remove, ...) reach this collection as events while it holds the selection.
    pub fn verbs(mut self) -> Self {
        self.verbs = true;
        self
    }
    /// A press beside the items clears the selection: for the grid that is the place of the items, not for panels that show them (G-17).
    pub fn clears(mut self) -> Self {
        self.clears = true;
        self
    }
    /// `paint(ui, index, card rect, item)` for visible cards; the selection outline is drawn afterwards.
    pub fn show<K: Clone + Eq + Hash + 'static>(
        self,
        ui: &mut Ui,
        r: Rect,
        keys: &dyn Keys<K>,
        sel: &mut Selection<K>,
        mut paint: impl FnMut(&mut Ui, usize, Rect, &ItemOut),
    ) -> Vec<ItemEvent<K>> {
        ui.push_scope(self.key);
        let n = keys.count();
        let (cw, ch) = self.card;
        let cols = (((r.w - 2.0 * self.pad + self.gap) / (cw + self.gap)).floor() as usize).max(1);
        // Cards share the leftover width so that the grid is flush on both sides.
        let cw = if n >= cols { ((r.w - 2.0 * self.pad - self.gap * (cols - 1) as f32) / cols as f32).min(cw * 1.5) } else { cw };
        let ch = ch + (cw - self.card.0) * 9.0 / 16.0;
        let rows = n.div_ceil(cols);
        let vid = ui.id_of("rows");
        let scroll = vec2(0.0, ui.scroll_state(vid).y as f32);
        let range = |a: &K, b: &K| range_of(keys, a, b);
        let mut items = Items::begin(ui, "items", r, sel, &range, ItemsOpts { scroll, verbs: self.verbs, clears: self.clears, ..Default::default() });
        let rid = items.id().child("reveal");
        let reveal = std::mem::take(ui.state::<Option<usize>>(rid)).or(self.reveal).map(|i| i / cols);
        let (pad, names) = (self.pad, self.names);
        let gap = self.gap;
        VirtualList::new("rows", rows, ch + gap).pad(pad).reveal(reveal).show(ui, r, |ui, row, rr| {
            for c in 0..cols {
                let i = row * cols + c;
                if i >= n {
                    break;
                }
                let card = ui.draw.snap_rect(rect(rr.x + pad + c as f32 * (cw + gap), rr.y, cw, ch));
                let k = keys.key(i);
                ui.push_scope(i);
                let it = items.item(ui, i, &k, card);
                let said = said(ui, names, |ui| paint(ui, i, card, &it));
                let hov = ui.over_free(card);
                ui.card_outline(card, R4, it.lit, hov);
                let (id, lit) = (it.resp.id, it.lit);
                named(ui, id, names, "card", i, card, Role::GridItem, lit, said);
                ui.pop_scope();
            }
        });
        let before = items.selection().lead.clone();
        let (events, _) = items.end(ui, &|| (0..n).map(|i| keys.key(i)).collect(), &|l, _, dy| step(keys, l, dy));
        if sel.lead != before {
            *ui.state::<Option<usize>>(rid) = sel.lead.as_ref().and_then(|k| keys.find(k));
        }
        ui.pop_scope();
        events
    }
}

/// One visible row of a tree, top to bottom.
#[derive(Clone, Debug)]
pub struct TreeRow<'a, K> {
    pub key: K,
    pub depth: u16,
    /// Has children, and whether they are shown.
    pub open: Option<bool>,
    pub icon: &'a str,
    pub text: &'a str,
    pub count: Option<usize>,
    /// Label chip before the name.
    pub chip: Option<Color>,
    /// Current bin.
    pub bold: bool,
    /// Accepts drops into it.
    pub container: bool,
    pub dim: bool,
}
impl<'a, K> TreeRow<'a, K> {
    pub fn new(key: K, depth: u16, icon: &'a str, text: &'a str) -> Self {
        TreeRow { key, depth, open: None, icon, text, count: None, chip: None, bold: false, container: false, dim: false }
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DropPos {
    Before,
    Into,
    After,
}
/// Payload of a drag that started in a tree.
pub struct TreeDrag<K>(pub Vec<K>);
#[derive(Debug)]
pub struct TreeOut<K> {
    pub events: Vec<ItemEvent<K>>,
    /// Disclosure pressed (⌥ = with all descendants).
    pub toggled: Option<(K, bool)>,
    pub renamed: Option<(K, String)>,
    /// Rows of this tree dropped on a row.
    pub moved: Option<(Vec<K>, K, DropPos, bool)>,
    /// A closed container under a drag should open.
    pub spring: Option<K>,
    /// Row under the pointer, for drops of foreign payloads, with its rect.
    pub hover: Option<(K, Rect)>,
}
/// Tree view (C-21). The application flattens its tree into visible rows.
pub struct TreeView<'a> {
    key: &'a str,
    verbs: bool,
    row_h: f32,
    single: bool,
}
struct TreeState<K> {
    rename: Option<K>,
    text: String,
    spring: Option<(usize, f64)>,
}
impl<K> Default for TreeState<K> {
    fn default() -> Self {
        TreeState { rename: None, text: String::new(), spring: None }
    }
}
impl<'a> TreeView<'a> {
    pub fn new(key: &'a str) -> Self {
        TreeView { key, verbs: false, row_h: dim::ROW_S, single: false }
    }
    pub fn row_h(mut self, h: f32) -> Self {
        self.row_h = h;
        self
    }
    /// Object verbs (rename, remove, ...) reach this collection as events while it holds the selection.
    pub fn verbs(mut self) -> Self {
        self.verbs = true;
        self
    }
    pub fn single(mut self) -> Self {
        self.single = true;
        self
    }
    pub fn show<K: Clone + Eq + Hash + 'static>(self, ui: &mut Ui, r: Rect, rows: &[TreeRow<K>], sel: &mut Selection<K>) -> TreeOut<K> {
        let t = ui.theme;
        ui.push_scope(self.key);
        let keys: Vec<K> = rows.iter().map(|x| x.key.clone()).collect();
        let range = |a: &K, b: &K| range_of(&keys, a, b);
        let vid = ui.id_of("rows");
        let sid = ui.id_of("state");
        let scroll = vec2(0.0, ui.scroll_state(vid).y as f32);
        let mut items =
            Items::begin(ui, "items", r, sel, &range, ItemsOpts { scroll, single: self.single, verbs: self.verbs, ..Default::default() });
        let rid = items.id().child("reveal");
        let reveal = std::mem::take(ui.state::<Option<usize>>(rid));
        let mut out = TreeOut { events: vec![], toggled: None, renamed: None, moved: None, spring: None, hover: None };
        let mut st = ui.remove_state::<TreeState<K>>(sid).unwrap_or_default();
        let inside = ui.over(r);
        let dragged = ui.dragged::<TreeDrag<K>>();
        let mut spring_hit = None;
        // the disclosures are one stop
        ui.group_begin(vid);
        VirtualList::new("rows", rows.len(), self.row_h).reveal(reveal).show(ui, r, |ui, i, rr| {
            let row = &rows[i];
            let it = items.item(ui, i, &row.key, rr);
            let hov = ui.over_free(rr);
            if ui.over(rr) {
                out.hover = Some((row.key.clone(), rr));
            }
            let pro = ui.row_fill(rr, it.lit, hov, false);
            let x0 = rr.x + 4.0;
            if inside {
                for d in 0..row.depth {
                    ui.draw.vline(x0 + d as f32 * 14.0 + 7.0, rr.y, rr.h, t.line_soft);
                }
            }
            let x = x0 + row.depth as f32 * 14.0;
            if let Some(open) = row.open {
                let b = rect(x, rr.y, 14.0, rr.h);
                let did = it.resp.id.child("open");
                let o = ui.interact(b.inset2(-3.0, 0.0), did, Sense::PART);
                ui.draw.icon(
                    b,
                    if open { "chevron_down" } else { "chevron_right" },
                    10.0,
                    if o.hovered { t.text_1 } else { t.promote_if(t.text_3, pro) },
                );
                if o.clicked {
                    out.toggled = Some((row.key.clone(), ui.input.mods.alt()));
                }
                ui.node(did, "open", b, Role::Button, row.text, |n| {
                    n.flag(Flags::EXPANDED, open).hit(b.inset2(-3.0, 0.0));
                });
            }
            let mut c = rect(x + 14.0, rr.y, (rr.r() - 6.0 - x - 14.0).max(0.0), rr.h);
            let ic = c.cut_l(14.0);
            let dim_ink = |c: Color| if row.dim { t.text_4 } else { t.promote_if(c, pro) };
            ui.draw.icon(ic, row.icon, 14.0, dim_ink(t.text_2));
            c.cut_l(6.0);
            if let Some(k) = row.chip {
                let b = c.cut_l(6.0);
                ui.draw.rrect(rect(b.x, b.cy() - 3.0, 6.0, 6.0), 1.0, k);
                c.cut_l(4.0);
            }
            if let Some(n) = row.count {
                let s = n.to_string();
                let w = ui.draw.text.width(&s, N10).ceil();
                // beside the scrollbar
                c.cut_r(4.0);
                let b = c.cut_r(w);
                ui.draw.text_in(b, &s, N10, dim_ink(t.text_3), Align::Right);
                c.cut_r(6.0);
            }
            if st.rename.as_ref() == Some(&row.key) {
                let f = TextField::new("rename").at(rect(c.x - 6.0, rr.y, c.w + 6.0, rr.h)).show(ui, &mut st.text);
                if !ui.has_focus(f.id) && !f.ended && !f.cancelled {
                    ui.set_focus(f.id, false);
                }
                if f.ended || f.cancelled {
                    // (an emptied one too: the application says that a name is needed)
                    if f.ended && !f.cancelled && st.text != row.text {
                        out.renamed = Some((row.key.clone(), st.text.trim().to_string()));
                    }
                    st.rename = None;
                    ui.relayout();
                }
            } else {
                let f = if row.bold { T11.weight(600) } else { T11 };
                ui.draw.text_elided(c, row.text, f, dim_ink(t.text_1), Align::Left, Elide::End);
            }
            // Drag and drop.
            if it.resp.drag_started && it.resp.button == MouseButton::Left {
                let list = items.selection().to_vec();
                let (icon, name, n) = (row.icon.to_string(), row.text.to_string(), list.len());
                ui.drag_source(&it.resp, || TreeDrag(list), move |ui, p| ui.drag_ghost(p, &icon, &name, n));
            }
            if let Some(d) = &dragged {
                if ui.over(rr) && !d.0.contains(&row.key) {
                    let f = (ui.input.mouse.y - rr.y) / rr.h;
                    let pos = if row.container {
                        if f < 0.25 {
                            DropPos::Before
                        } else if f > 0.75 {
                            DropPos::After
                        } else {
                            DropPos::Into
                        }
                    } else if f < 0.5 {
                        DropPos::Before
                    } else {
                        DropPos::After
                    };
                    match pos {
                        DropPos::Into => ui.drop_mark(rr),
                        DropPos::Before => ui.drop_line(x + 14.0, rr.y, rr.r() - x - 14.0),
                        DropPos::After => ui.drop_line(x + 14.0, rr.b(), rr.r() - x - 14.0),
                    }
                    if row.open == Some(false) && pos == DropPos::Into {
                        spring_hit = Some(i);
                    }
                    if ui.drop_target::<TreeDrag<K>>(rr, |_| true).is_some_and(|x| x.dropped) {
                        out.moved = Some((d.0.clone(), row.key.clone(), pos, grammar::makes_copy(ui.input.mods)));
                    }
                }
            }
            let (id, lit, open, count) = (it.resp.id, it.lit, row.open, row.count);
            ui.node(id, "row", rr, Role::TreeItem, row.text, |n| {
                n.flag(Flags::SELECTED, lit).flag(Flags::EXPANDED, open == Some(true));
                if let Some(c) = count {
                    n.value(c.to_string());
                }
            });
        });
        ui.group_end();
        // Spring-open.
        match (spring_hit, st.spring) {
            (Some(i), Some((j, at))) if i == j => {
                let left = grammar::SPRING_OPEN as f64 - (ui.time() - at);
                if left <= 0.0 {
                    out.spring = Some(rows[i].key.clone());
                    st.spring = None;
                } else {
                    ui.repaint_after(left as f32 + 0.01);
                }
            }
            (Some(i), _) => {
                st.spring = Some((i, ui.time()));
                ui.repaint_after(grammar::SPRING_OPEN);
            }
            (None, _) => st.spring = None,
        }
        let before = items.selection().lead.clone();
        let (events, _) = items.end(ui, &|| keys.clone(), &|l, _, dy| step(&keys, l, dy));
        if sel.lead != before {
            *ui.state::<Option<usize>>(rid) = sel.lead.as_ref().and_then(|k| keys.find(k));
        }
        for e in &events {
            if let ItemEvent::Rename(k) = e {
                if let Some(row) = rows.iter().find(|x| x.key == *k) {
                    st.text = row.text.into();
                    st.rename = Some(k.clone());
                    ui.relayout();
                }
            }
        }
        out.events = events;
        *ui.state::<TreeState<K>>(sid) = TreeState { rename: st.rename, text: st.text, spring: st.spring };
        ui.pop_scope();
        out
    }
    /// Start renaming a row (menu command).
    pub fn rename<K: Clone + Eq + Hash + Default + 'static>(ui: &mut Ui, key: &str, k: K, text: &str) {
        ui.push_scope(key);
        let sid = ui.id_of("state");
        ui.pop_scope();
        *ui.state::<TreeState<K>>(sid) = TreeState { rename: Some(k), text: text.into(), spring: None };
        ui.relayout();
    }
}
/// Column of a table.
#[derive(Clone, Debug)]
pub struct Col<'a> {
    pub key: &'a str,
    pub title: &'a str,
    pub w: f32,
    pub min: f32,
    pub numeric: bool,
    pub sortable: bool,
    /// Hidden until chosen in the header menu.
    pub hidden: bool,
}
impl<'a> Col<'a> {
    pub const fn new(key: &'a str, title: &'a str, w: f32) -> Self {
        Col { key, title, w, min: 48.0, numeric: false, sortable: true, hidden: false }
    }
    pub const fn numeric(self) -> Self {
        Col { numeric: true, ..self }
    }
    pub const fn fixed_order(self) -> Self {
        Col { sortable: false, ..self }
    }
    pub const fn hidden(self) -> Self {
        Col { hidden: true, ..self }
    }
}
/// Sort order: (column key, descending), primary first.
pub type Sort = Vec<(String, bool)>;
#[derive(Debug)]
pub struct TableOut<K> {
    pub events: Vec<ItemEvent<K>>,
    /// The sort order changed.
    pub sorted: bool,
}
/// Table with resizable, reorderable, hideable and sortable columns (C-23). Column layout is persisted under the key.
pub struct Table<'a> {
    key: &'a str,
    names: Names<'a>,
    verbs: bool,
    clears: bool,
    cols: &'a [Col<'a>],
    row_h: f32,
}
impl<'a> Table<'a> {
    pub fn new(key: &'a str, cols: &'a [Col<'a>]) -> Self {
        Table { key, names: None, verbs: false, clears: false, cols, row_h: 22.0 }
    }
    pub fn row_h(mut self, h: f32) -> Self {
        self.row_h = h;
        self
    }
    /// Names of the items, for people who listen and for automation paths: an item is found by its name instead of its place.
    pub fn names(mut self, f: &'a dyn Fn(usize) -> String) -> Self {
        self.names = Some(f);
        self
    }
    /// Object verbs (rename, remove, ...) reach this collection as events while it holds the selection.
    pub fn verbs(mut self) -> Self {
        self.verbs = true;
        self
    }
    /// A press beside the items clears the selection: for the grid that is the place of the items, not for panels that show them (G-17).
    pub fn clears(mut self) -> Self {
        self.clears = true;
        self
    }
    /// `cell(ui, row index, column key, rect, item)` paints one cell (rect has padding already).
    pub fn show<K: Clone + Eq + Hash + 'static>(
        self,
        ui: &mut Ui,
        r: Rect,
        keys: &dyn Keys<K>,
        sel: &mut Selection<K>,
        sort: &mut Sort,
        mut cell: impl FnMut(&mut Ui, usize, &str, Rect, &ItemOut),
    ) -> TableOut<K> {
        let t = ui.theme;
        ui.push_scope(self.key);
        let pk = format!("table/{}", ui.path());
        let mut out = TableOut { events: vec![], sorted: false };
        // Column layout.
        let mut order: Vec<usize> = ui
            .persist
            .get(&format!("{pk}/order"))
            .map(|s| s.split(' ').filter_map(|k| self.cols.iter().position(|c| c.key == k)).collect())
            .unwrap_or_default();
        for i in 0..self.cols.len() {
            if !order.contains(&i) {
                order.push(i);
            }
        }
        let hidden: Vec<bool> = self.cols.iter().map(|c| ui.persist.bool(&format!("{pk}/hide/{}", c.key)).unwrap_or(c.hidden)).collect();
        let vis: Vec<usize> = order.iter().copied().filter(|i| !hidden[*i]).collect();
        let widths: Vec<f32> = self.cols.iter().map(|c| ui.persist.f32(&format!("{pk}/w/{}", c.key)).unwrap_or(c.w).max(c.min)).collect();
        let total: f32 = vis.iter().map(|i| widths[*i]).sum();
        let mut body = r;
        let head = body.cut_t(24.0);
        let vid = ui.id_of("rows");
        let sx = if total > r.w { ui.scroll_state(vid).x } else { 0.0 };
        let xs: Vec<f32> = vis
            .iter()
            .scan(0.0, |x, i| {
                let o = *x;
                *x += widths[*i];
                Some(o)
            })
            .collect();
        // The first column sticks to the left edge.
        let col_x = |n: usize| if n == 0 { r.x } else { r.x + xs[n] - sx as f32 };
        let first_w = vis.first().map_or(0.0, |i| widths[*i]);

        // Header.
        ui.draw.rect(head, t.bg_header);
        ui.draw.hline(head.x, head.b() - ui.draw.hair(), head.w, t.bg_app);
        let hid = ui.make_id("header");
        let mut head_ctx = None;
        ui.draw.push_scroll_clip(head);
        let draw_order: Vec<usize> = (1..vis.len()).chain(0..vis.len().min(1)).collect();
        for n in draw_order {
            let i = vis[n];
            let c = &self.cols[i];
            let h = rect(col_x(n), head.y, widths[i], head.h);
            let id = hid.child(c.key);
            ui.draw.push_scroll_clip(if n == 0 { head } else { rect(r.x + first_w, head.y, (head.w - first_w).max(0.0), head.h) });
            if n == 0 {
                ui.draw.rect(h, t.bg_header);
                if sx > 0.5 {
                    ui.draw.vline(h.r() - ui.draw.hair(), h.y, h.h, t.line_firm);
                }
            }
            let o = ui.focus_group(hid.child("heads"), |ui| ui.interact(h, id, Sense::PART | Sense::DRAG));
            let at = sort.iter().position(|s| s.0 == c.key);
            if o.clicked && c.sortable {
                // ⇧ extends the sort.
                if ui.input.mods.shift() && !sort.is_empty() {
                    match at {
                        Some(p) => sort[p].1 = !sort[p].1,
                        None => sort.push((c.key.into(), false)),
                    }
                } else if at == Some(0) {
                    sort.truncate(1);
                    sort[0].1 = !sort[0].1;
                } else {
                    *sort = vec![(c.key.into(), false)];
                }
                out.sorted = true;
            }
            if o.right_clicked {
                head_ctx = Some(o);
            }
            let ink = if at.is_some() || o.hovered { t.text_1 } else { t.text_3 };
            if o.hovered {
                ui.draw.rect(h, t.bg_hover);
            }
            let mut tr = h.inset2(8.0, 0.0);
            if let Some(p) = at {
                let a = tr.cut_r(if sort.len() > 1 { 18.0 } else { 10.0 });
                ui.draw.icon(rect(a.x, a.y, 10.0, a.h), if sort[p].1 { "chevron_down" } else { "chevron_up" }, 10.0, t.text_1);
                if sort.len() > 1 {
                    ui.draw.text_in(rect(a.x + 10.0, a.y, 8.0, a.h), &(p + 1).to_string(), N10, t.text_1, Align::Right);
                }
                tr.cut_r(2.0);
            }
            ui.draw.text_in(tr, c.title, T11.weight(500), ink, if c.numeric { Align::Right } else { Align::Left });
            let sorted = at.map(|p| crate::i18n::tr(if sort[p].1 { "ui.descending" } else { "ui.ascending" }).text);
            ui.node(id, c.key, h, Role::Header, c.title, |nd| {
                nd.value(sorted.unwrap_or(""));
            });
            // Reorder by dragging (Esc in the middle: in the order that they had).
            let back = ui.kept_back(&o, &[&format!("{pk}/order")]);
            if o.dragging && n > 0 && !back {
                let m = ui.input.mouse.x;
                if let Some(to) = (1..vis.len()).find(|k| m >= col_x(*k) && m < col_x(*k) + widths[vis[*k]]).filter(|k| *k != n) {
                    let fits = if to > n {
                        m > col_x(to) + widths[vis[to]] - widths[i].min(widths[vis[to]])
                    } else {
                        m < col_x(to) + widths[i].min(widths[vis[to]])
                    };
                    if fits {
                        let (a, b) = (order.iter().position(|x| *x == i).unwrap(), order.iter().position(|x| *x == vis[to]).unwrap());
                        let x = order.remove(a);
                        order.insert(b, x);
                        let s: Vec<&str> = order.iter().map(|k| self.cols[*k].key).collect();
                        ui.persist.set(&format!("{pk}/order"), s.join(" "));
                        ui.relayout();
                    }
                }
            }
            // Resize grip.
            let g = rect(h.r() - 4.0, h.y, 7.0, h.h);
            let gid = id.child("size");
            let go = ui.interact(g, gid, Sense::CLICK | Sense::DRAG).cursor(ui, Cursor::ResizeH);
            ui.draw.vline(h.r() - ui.draw.hair(), h.y + 4.0, h.h - 8.0, if go.hovered || go.held { t.line_strong } else { t.line_firm });
            if go.drag_started {
                *ui.state::<f32>(gid) = widths[i];
            }
            if go.double_clicked {
                ui.persist.remove(&format!("{pk}/w/{}", c.key));
                ui.relayout();
            }
            if !ui.kept_back(&go, &[&format!("{pk}/w/{}", c.key)]) && go.dragging {
                let w = (*ui.state::<f32>(gid) + go.total.x).max(c.min);
                ui.persist.set_f32(&format!("{pk}/w/{}", c.key), w.round());
                ui.relayout();
            }
            ui.draw.pop_clip();
        }
        ui.draw.pop_clip();
        let cols = self.cols;
        let menu_id = hid.child("menu");
        if head_ctx.is_some() {
            ui.open_context_menu(menu_id);
        }
        let hid_now = hidden.clone();
        let picked = ui.context_menu_at(menu_id, || {
            let mut m = Menu::new().section(tr("ui.columns").text).item("#widths", tr("ui.reset_widths").text);
            for (i, c) in cols.iter().enumerate() {
                m = m.item(c.key, c.title).checked(!hid_now[i]);
                if i == vis[0] {
                    m = m.unavailable(Some(tr("ui.first_column").text));
                }
            }
            m
        });
        if let Some(k) = picked {
            if k == "#widths" {
                ui.persist.remove_prefix(&format!("{pk}/w/"));
                ui.relayout();
            }
            if let Some(i) = cols.iter().position(|c| c.key == k) {
                ui.persist.set_bool(&format!("{pk}/hide/{k}"), !hidden[i]);
                ui.relayout();
            }
        }

        // Rows.
        let names = self.names;
        let range = |a: &K, b: &K| range_of(keys, a, b);
        let scroll = vec2(0.0, ui.scroll_state(vid).y as f32);
        let mut items = Items::begin(ui, "items", body, sel, &range, ItemsOpts { scroll, verbs: self.verbs, clears: self.clears, ..Default::default() });
        let rid = items.id().child("reveal");
        let reveal = std::mem::take(ui.state::<Option<usize>>(rid));
        VirtualList::new("rows", keys.count(), self.row_h).reveal(reveal).width(total).show(ui, body, |ui, i, rr| {
            let k = keys.key(i);
            let it = items.item(ui, i, &k, rr);
            let hov = ui.over_free(rr);
            ui.row_fill(rr, it.lit, hov, i % 2 == 1);
            let said = said(ui, names, |ui| {
                for (n, ci) in vis.iter().enumerate().rev() {
                    let c = &cols[*ci];
                    let cr = rect(col_x(n), rr.y, widths[*ci], rr.h);
                    if cr.r() < r.x || cr.x > r.r() {
                        continue;
                    }
                    ui.draw.push_scroll_clip(if n == 0 || sx <= 0.0 {
                        cr
                    } else {
                        let x0 = cr.x.max(r.x + first_w);
                        rect(x0, cr.y, (cr.r() - x0).max(0.0), cr.h)
                    });
                    if n == 0 && sx > 0.5 {
                        ui.draw.vline(cr.r() - ui.draw.hair(), cr.y, cr.h, t.line_firm);
                    }
                    cell(ui, i, c.key, cr.inset2(8.0, 0.0), &it);
                    ui.draw.pop_clip();
                }
            });
            let (id, lit) = (it.resp.id, it.lit);
            named(ui, id, names, "row", i, rr, Role::Row, lit, said);
        });
        let before = items.selection().lead.clone();
        let (events, _) = items.end(ui, &|| (0..keys.count()).map(|i| keys.key(i)).collect(), &|l, _, dy| step(keys, l, dy));
        if sel.lead != before {
            *ui.state::<Option<usize>>(rid) = sel.lead.as_ref().and_then(|k| keys.find(k));
        }
        out.events = events;
        ui.pop_scope();
        out
    }
}
impl Ui {
    /// Text cell of a list or table row: promoted on lit rows, middle-elided for names. Reports its natural width to column fitting.
    pub fn cell(&mut self, r: Rect, s: &str, font: Font, color: Color, al: Align, lit: bool, name: bool) {
        let c = self.theme.promote_if(color, lit);
        self.draw.text_elided(r, s, font, c, al, if name { Elide::Middle } else { Elide::End });
    }
}
