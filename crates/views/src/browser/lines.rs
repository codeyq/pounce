//! List with section titles: rows of objects under headings that open and close. Only what is visible is built.
use crate::objects::Obj;
use pn_ui::prelude::*;

pub const HEAD: f32 = 24.0;
/// A line of the list.
pub enum Line {
    Head { key: String, text: String, count: usize, open: bool },
    Item(Obj),
    /// A sentence with an action behind it.
    Note { key: String, icon: &'static str, text: String, tip: String, actions: Vec<(String, String)> },
}
impl Line {
    pub fn head(key: impl Into<String>, text: impl Into<String>, count: usize, open: bool) -> Line {
        Line::Head { key: key.into(), text: text.into(), count, open }
    }
}
#[derive(Default)]
pub struct LinesOut {
    pub events: Vec<ItemEvent<Obj>>,
    /// Heading that was pressed.
    pub toggled: Option<String>,
    /// Row under the pointer.
    pub hovered: Option<Obj>,
    /// Action of a note that was pressed: (note, action).
    pub action: Option<(String, String)>,
}
/// `paint(ui, object, rect, item)` paints a visible row; its background is already drawn.
pub fn lines(ui: &mut Ui, key: &str, r: Rect, list: &[Line], row_h: f32, sel: &mut Selection<Obj>, skip: &dyn Fn(&Obj) -> bool, mut paint: impl FnMut(&mut Ui, &Obj, Rect, &ItemOut)) -> LinesOut {
    let t = ui.theme;
    let mut out = LinesOut::default();
    ui.push_scope(key);
    let mut y = Vec::with_capacity(list.len() + 1);
    let mut at = 0.0f32;
    for l in list {
        y.push(at);
        at += if matches!(l, Line::Head { .. }) { HEAD } else { row_h };
    }
    y.push(at);
    // an object that stands in two sections is picked in one of them
    let pid = ui.id_of("pick");
    let picked: Option<(Obj, usize)> = ui.state::<Option<(Obj, usize)>>(pid).clone();
    let stands = |o: &Obj, i: usize| matches!(list.get(i), Some(Line::Item(x)) if x == o);
    let first_of = |o: &Obj| list.iter().position(|l| matches!(l, Line::Item(x) if x == o));
    let place = |o: &Obj| picked.as_ref().filter(|p| p.0 == *o && stands(o, p.1)).map(|p| p.1).or_else(|| first_of(o));
    let mut pick: Option<(Obj, usize)> = None;
    let items_of = || list.iter().filter_map(|l| if let Line::Item(o) = l { Some(o.clone()) } else { None }).collect::<Vec<Obj>>();
    let range = |a: &Obj, b: &Obj| {
        let v = items_of();
        match (v.iter().position(|x| x == a), v.iter().position(|x| x == b)) {
            (Some(i), Some(j)) => v[i.min(j)..=i.max(j)].to_vec(),
            _ => vec![b.clone()],
        }
    };
    let sid = ui.id_of("rows");
    let scroll = vec2(0.0, ui.scroll_state(sid).y as f32);
    let ui_mouse = ui.input.mouse;
    let mut items = Items::begin(ui, "items", r, sel, &range, ItemsOpts { scroll, verbs: true, marquee: false, ..Default::default() });
    // after a step by keys the pointer that rests on some row does not count until it moves (G-81)
    let still = items.id().child("still");
    let moved = ui.state::<Option<Vec2>>(still).is_some_and(|p| (p - ui_mouse).len() > 2.0);
    if moved {
        *ui.state::<Option<Vec2>>(still) = None;
    }
    let quiet = ui.state::<Option<Vec2>>(still).is_some();
    let rid = items.id().child("reveal");
    let reveal = std::mem::take(ui.state::<Option<Obj>>(rid));
    ui.group_begin(sid);
    ScrollArea::vertical("rows").gap(0.0).show(ui, r, |ui| {
        let all = ui.alloc_fill(at);
        // (and what the keyboard may come to next)
        let more = if ui.walks() { r.h } else { 0.0 };
        let (top, bottom) = (r.y - all.y - more, r.b() - all.y + more);
        let first = y.partition_point(|v| *v <= top).saturating_sub(1);
        for (i, l) in list.iter().enumerate().skip(first) {
            if y[i] >= bottom {
                break;
            }
            let c = rect(all.x, all.y + y[i], all.w, y[i + 1] - y[i]);
            match l {
                Line::Head { key, text, count, open } => {
                    let id = ui.make_id(key.as_str());
                    let o = ui.interact(c, id, Sense::PART);
                    ui.draw.rect(c, if o.hovered { t.bg_hover } else { t.bg_header });
                    let mut b = c.inset2(8.0, 0.0);
                    let ic = b.cut_l(14.0);
                    ui.draw.icon(ic, if *open { "chevron_down" } else { "chevron_right" }, 10.0, if o.hovered { t.text_1 } else { t.text_3 });
                    b.cut_l(2.0);
                    let n = count.to_string();
                    let w = ui.draw.text.width(&n, N10).ceil();
                    let nr = b.cut_r(w);
                    ui.draw.text_in(nr, &n, N10, t.promote_if(t.text_3, o.hovered), Align::Right);
                    b.cut_r(6.0);
                    ui.draw.text_elided(b, text, T11.weight(600), t.promote_if(t.text_2, o.hovered), Align::Left, Elide::End);
                    ui.node(id, key, c, Role::Button, text, |x| {
                        x.flag(Flags::EXPANDED, *open);
                    });
                    if o.clicked {
                        out.toggled = Some(key.clone());
                    }
                }
                Line::Note { key, icon, text, tip, actions } => {
                    let mut b = c.inset2(8.0, 0.0);
                    let ic = b.cut_l(18.0);
                    ui.draw.icon(ic, icon, 12.0, if *icon == "info" { t.info } else { t.text_3 });
                    ui.push_scope(key.as_str());
                    for (id, name) in actions.iter().rev() {
                        let w = (ui.draw.text.width(name, T11.weight(500)) + 16.0).ceil();
                        let br = b.cut_r(w).mid_strip(18.0);
                        if Button::new(name.as_str()).key(id).small().ghost().tip(tip).at(br).show(ui).clicked {
                            out.action = Some((key.clone(), id.clone()));
                        }
                        b.cut_r(2.0);
                    }
                    ui.draw.text_elided(b, text, T11, t.text_2, Align::Left, Elide::End);
                    let id = ui.make_id("note");
                    let o = ui.interact(b, id, Sense::HOVER);
                    ui.tooltip(&o, text, None, Some(tip));
                    ui.node(id, "note", c, Role::Text, text, |_| {});
                    ui.pop_scope();
                }
                Line::Item(o) => {
                    let k = match o {
                        Obj::Preset(k) | Obj::Lut(k) | Obj::File(k) => Some(k.clone()),
                        _ => None,
                    };
                    match &k {
                        Some(k) => ui.push_scope(&**k),
                        None => ui.push_scope(i),
                    };
                    let mut it = items.item(ui, i, o, c);
                    let hov = ui.over_free(c) && !quiet;
                    if it.resp.hovered && ui.input.any_down() || it.resp.clicked {
                        pick = Some((o.clone(), i));
                    }
                    it.lit &= place(o) == Some(i);
                    if it.resp.hovered && !quiet {
                        out.hovered = Some(o.clone());
                    }
                    ui.row_fill(c, it.lit, hov, false);
                    paint(ui, o, c, &it);
                    ui.pop_scope();
                }
            }
        }
        if let Some(i) = reveal.and_then(|o| place(&o)) {
            ui.reveal(rect(all.x, all.y + y[i], 1.0, y[i + 1] - y[i]));
        }
    });
    ui.group_end();
    let before = items.selection().lead.clone();
    let stepped = std::cell::Cell::new(None);
    let step = |l: Option<&Obj>, _: i32, dy: i32| {
        let rows: Vec<usize> = (0..list.len()).filter(|i| matches!(list[*i], Line::Item(_))).collect();
        let v = items_of();
        let cur = l.and_then(place).and_then(|i| rows.iter().position(|x| *x == i));
        if dy == 0 {
            return cur.map(|i| v[i].clone());
        }
        let last = v.len().checked_sub(1)?;
        let mut i = match (cur, dy) {
            (_, i32::MIN) => 0,
            (_, i32::MAX) => last,
            (None, _) => 0,
            (Some(i), _) => (i as i64 + dy as i64).clamp(0, last as i64) as usize,
        };
        // what is off is passed over
        let one: i64 = if dy < 0 && dy != i32::MIN || dy == i32::MAX { -1 } else { 1 };
        while skip(&v[i]) {
            match i as i64 + one {
                k if (0..=last as i64).contains(&k) => i = k as usize,
                _ => return cur.map(|i| v[i].clone()),
            }
        }
        stepped.set(Some(rows[i]));
        Some(v[i].clone())
    };
    let (events, _) = items.end(ui, &items_of, &step);
    if sel.lead != before {
        if stepped.get().is_some() {
            *ui.state::<Option<Vec2>>(still) = Some(ui_mouse);
        }
        *ui.state::<Option<Obj>>(rid) = sel.lead.clone();
        if let (Some(o), Some(i)) = (&sel.lead, stepped.get()) {
            if stands(o, i) {
                pick = Some((o.clone(), i));
            }
        }
    }
    if pick.is_some() {
        *ui.state::<Option<(Obj, usize)>>(pid) = pick;
    }
    out.events = events;
    ui.pop_scope();
    out
}
/// Which headings are closed, remembered.
#[derive(Default)]
pub struct Closed {
    loaded: bool,
    set: std::collections::HashSet<String>,
}
impl Closed {
    pub fn load(&mut self, ui: &Ui, key: &str) {
        if !self.loaded {
            self.loaded = true;
            self.set = ui.persist.get(key).map(|t| t.split('\n').filter(|x| !x.is_empty()).map(str::to_string).collect()).unwrap_or_default();
        }
    }
    pub fn open(&self, k: &str) -> bool {
        !self.set.contains(k)
    }
    pub fn toggle(&mut self, ui: &mut Ui, key: &str, k: &str) {
        if !self.set.remove(k) {
            self.set.insert(k.into());
        }
        let mut v: Vec<&str> = self.set.iter().map(String::as_str).collect();
        v.sort();
        ui.persist.set(key, v.join("\n"));
        ui.relayout();
    }
}
