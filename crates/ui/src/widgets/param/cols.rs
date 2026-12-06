//! Columns shared by the parameter rows of one panel: numbers, units, link glyphs and keyframe diamonds stand under each other, whatever
//! the kinds and units of the rows (C-25).
use super::super::*;
use super::desc::*;
use super::row::{CLUSTER, DIAMOND, LINK, label_columns};
use crate::core::RectExt;
use crate::theme::*;
use pn_base::{Rect, hash64};

/// Widths of the columns at the right of a row.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) struct Cols {
    /// Digits with their padding, and the unit.
    pub digits: f32,
    pub unit: f32,
    /// 0 = no row can be linked.
    pub link: f32,
    /// 0 = no row can be animated.
    pub cluster: f32,
}
impl Default for Cols {
    fn default() -> Self {
        Cols { digits: 0.0, unit: 0.0, link: 0.0, cluster: 0.0 }
    }
}
impl Cols {
    pub fn num(&self) -> f32 {
        self.digits + self.unit
    }
    /// What suits both: the widest numbers, the narrowest clusters.
    fn join(self, o: Cols) -> Cols {
        // 0 = has none: then the column is as wide as the others need
        let col = |a: f32, b: f32| if a > 0.0 && b > 0.0 { a.min(b) } else { a.max(b) };
        Cols {
            digits: self.digits.max(o.digits),
            unit: self.unit.max(o.unit),
            link: col(self.link, o.link),
            cluster: col(self.cluster, o.cluster),
        }
    }
}
/// What a panel says of its columns itself, so that they are the same in all of its tabs.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct RowGrid {
    /// Where its names end.
    pub names: f32,
    /// The least room for a number with its padding.
    pub digits: f32,
    /// What is kept free for a unit.
    pub unit: f32,
}
/// Columns of the rows of one panel at one place.
#[derive(Copy, Clone, Debug)]
pub(crate) struct ColsRec {
    key: (Id, i32, i32),
    cur: Cols,
    next: Cols,
    /// What the rows are: other rows begin anew.
    rows: u64,
    seen: u64,
}
/// Numbers that need more than this keep it to themselves; longer units follow their digits.
const MAX_NUM: f32 = 72.0;
const MAX_UNIT: f32 = 28.0;

impl Ui {
    /// Widths a row needs by itself.
    fn cols_of(&mut self, d: &ParamDesc, v: &ParamVal) -> Cols {
        let mut c = Cols::default();
        if d.animatable {
            c.cluster = CLUSTER;
        }
        if self.linkable(d, v) {
            c.link = LINK;
        }
        if matches!(d.kind, ParamKind::Float | ParamKind::Int | ParamKind::Angle) {
            let f = d.fmt();
            let w = |ui: &mut Ui, x: f32| ui.draw.text.width(&f.number(x), N11);
            let digits = w(self, d.smin).max(w(self, d.smax)).max(w(self, v.v[0]));
            c.unit = if d.unit.is_empty() { 0.0 } else { (self.draw.text.width(d.unit, T10) + 3.0).ceil().min(MAX_UNIT) };
            // 56, or 72 where one row needs it (C-25)
            c.digits = [self.m.grid.map_or(56.0, |g| g.digits), 56.0, 72.0].into_iter().find(|w| digits.ceil() + 12.0 <= *w).unwrap_or(digits.ceil() + 12.0);
            c.unit = c.unit.max(self.m.grid.map_or(0.0, |g| g.unit));
        }
        c
    }
    /// A place for what it is linked to: where a panel has its own columns only of what is linked.
    fn linkable(&self, d: &ParamDesc, v: &ParamVal) -> bool {
        !d.plain && (self.m.grid.is_none() || matches!(v.source, Source::Link(_) | Source::Expr(_)))
    }
    /// The rows that are built by `f` have the columns of `g`.
    pub fn rows_in<R>(&mut self, g: RowGrid, f: impl FnOnce(&mut Ui) -> R) -> R {
        let was = self.m.grid.replace(g);
        let r = f(self);
        self.m.grid = was;
        r
    }
    /// Label and value of a row here, the value up to the right padding.
    pub fn row_columns(&self, r: Rect) -> (Rect, Rect) {
        let Some(g) = self.m.grid else { return label_columns(r) };
        let mut b = r.inset2(dim::PAD, 0.0);
        let l = b.cut_l(g.names.min(b.w * 0.5));
        b.cut_l(6.0);
        (l, b)
    }
    /// Columns for a row whose editor and numbers share `w` points.
    pub(crate) fn row_cols(&mut self, r: Rect, w: f32, d: &ParamDesc, v: &ParamVal) -> Cols {
        let own = self.cols_of(d, v);
        let key = (self.panels_last(), r.x.round() as i32, r.w.round() as i32);
        let pass = self.pass_no();
        let k = match self.m.cols.iter().position(|c| c.key == key) {
            Some(k) => k,
            None => {
                self.m.cols.push(ColsRec { key, cur: Cols::default(), next: Cols::default(), rows: 0, seen: 0 });
                self.m.cols.len() - 1
            }
        };
        if self.m.cols[k].seen != pass {
            self.m.cols[k].seen = pass;
            self.m.cols[k].next = Cols::default();
        }
        let mut c = self.m.cols[k].cur.join(own);
        if c.digits > MAX_NUM && own.digits <= MAX_NUM {
            c.digits = MAX_NUM;
        }
        // Narrowing in the order of G-41.
        let scalar = matches!(d.kind, ParamKind::Float | ParamKind::Int | ParamKind::Angle);
        let mut fit = Cols { cluster: if d.animatable { c.cluster } else { 0.0 }, ..c };
        let room = |f: &Cols| w - f.num() - 6.0 - f.link - c.cluster.min(if f.cluster > 0.0 { f.cluster } else { c.cluster });
        if scalar && room(&fit) < 48.0 {
            fit.link = fit.link.min(4.0);
        }
        if scalar && room(&fit) < 48.0 && fit.cluster > 0.0 {
            fit.cluster = DIAMOND;
        }
        // Vectors need their fields more than the link glyph and the chevrons.
        if d.kind.comps() > 1 && d.kind.numeric() {
            let cols = if d.kind == ParamKind::Vec3 { 3.0 } else { 2.0 };
            let need = cols * 52.0 + (cols - 1.0) * 4.0 + if d.ratio { 14.0 } else { 0.0 };
            if w - fit.link - fit.cluster < need {
                fit.link = fit.link.min(4.0);
            }
            if w - fit.link - fit.cluster < need && fit.cluster > 0.0 {
                fit.cluster = DIAMOND;
            }
        }
        let wish = Cols { digits: own.digits, unit: own.unit, link: if self.linkable(d, v) { fit.link } else { 0.0 }, cluster: fit.cluster };
        let rec = &mut self.m.cols[k];
        rec.next = if rec.next == Cols::default() { wish } else { rec.next.join(wish) };
        // a row without keyframes keeps the column free
        let cluster = if fit.cluster > 0.0 { fit.cluster } else { c.cluster };
        Cols { cluster, ..fit }
    }
    /// Where the values of the rows of this panel stand in a row of this rect: from the label to the end of the numbers.
    pub fn value_column(&self, r: Rect) -> Rect {
        let key = (self.panels_last(), r.x.round() as i32, r.w.round() as i32);
        let c = self.m.cols.iter().find(|c| c.key == key).map(|c| c.cur).unwrap_or_default();
        let mut b = self.row_columns(r).1;
        b.cut_r(c.link + c.cluster);
        b
    }
    /// At the end of a pass: what the rows needed becomes their columns.
    pub(crate) fn end_cols(&mut self) {
        let pass = self.pass_no();
        let mut changed = false;
        for rec in self.m.cols.iter_mut().filter(|c| c.seen == pass) {
            let mut h = 0u64;
            for p in self.m.params.iter().filter(|p| p.panel == rec.key.0) {
                h = hash64(p.addr.as_bytes(), h);
            }
            // rows that are scrolled away still have their widths
            let next = if h == rec.rows { rec.cur.join(rec.next) } else { rec.next };
            rec.rows = h;
            if next != rec.cur {
                rec.cur = next;
                changed = true;
            }
        }
        if changed {
            self.relayout();
        }
        if self.m.cols.len() > 64 {
            self.m.cols.retain(|c| c.seen + 600 > pass);
        }
    }
}
