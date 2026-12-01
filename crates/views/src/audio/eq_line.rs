//! The response of an equaliser is pulled by its line (C-48, G-20): a free band comes out of it where it is pressed and is carried; with all six
//! in use the nearest one moves. A click is no edit, ⌥-click sets a band without a pull.
use super::eq::{Band, BandKind, RATE, SPAN, band_name, f_of, has_gain, ids, plate, select_owner, third, y_of};
use super::*;
use crate::params::Params;
use pn_audio::dsp::eq::response_db;
use pn_ui::i18n::trf;
use pn_ui::prelude::*;
use serde_json::{Map, json};

pub const STRINGS: &[Entry] = &[
    ("eq.pull", "Drag the line to pull band {n} out of it, ⌥-click sets it", "拖动线条拉出频段 {n}，⌥ 点按设定"),
    ("eq.pull_near", "Drag the line to move band {n}: all six are in use", "拖动线条移动频段 {n}：六个频段都已使用"),
    ("eq.full", "All six bands are in use", "六个频段都已使用"),
];
/// How far from the line a press still takes it.
pub(super) const REACH: f32 = 6.0;

/// Nearest place of a line to a point.
pub(super) fn nearest(line: &[Vec2], p: Vec2) -> Option<(f32, Vec2)> {
    line.windows(2)
        .map(|w| {
            let d = w[1] - w[0];
            let l = d.x * d.x + d.y * d.y;
            let k = if l > 0.0 { (((p.x - w[0].x) * d.x + (p.y - w[0].y) * d.y) / l).clamp(0.0, 1.0) } else { 0.0 };
            let q = vec2(w[0].x + d.x * k, w[0].y + d.y * k);
            ((q - p).len(), q)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
}
/// What a pull of the line takes.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Takes {
    /// A band that does nothing and that nobody has put anywhere.
    Free(usize),
    /// All are in use: the nearest one.
    Near(usize),
}
/// A band that does nothing and that nobody has put anywhere: bands that are off and bells come first, then shelves.
fn idle(p: &Params, b: &[Band; 6], i: usize) -> Option<u8> {
    let d = |k: usize| schemas::track_audio().def(&ids(i)[k]).map_or(0.0, |d| d.def[0]);
    let moves = ids(i).iter().any(|k| p.index(k).is_some_and(|n| p.value(n).key != KeyState::None));
    let untouched = !moves && b[i].freq == d(1) && b[i].gain == 0.0 && b[i].q == d(3);
    match b[i].kind {
        BandKind::Off if !moves => Some(0),
        BandKind::Bell if untouched => Some(0),
        BandKind::LowShelf | BandKind::HighShelf if untouched => Some(1),
        _ => None,
    }
}
fn octaves_off(b: &Band, f: f32) -> f32 {
    (b.freq.max(1.0) / f.max(1.0)).log2().abs()
}
/// The free band nearest to `f` that is not among `but`.
fn free(p: &Params, b: &[Band; 6], f: f32, but: &[usize]) -> Option<usize> {
    let all = (0..6).filter(|i| !but.contains(i)).filter_map(|i| idle(p, b, i).map(|r| (r, octaves_off(&b[i], f), i)));
    all.min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))).map(|x| x.2)
}
/// Free bands for copies of `picked`, one each; None: there are too few.
pub fn copies(p: &Params, b: &[Band; 6], picked: &[usize]) -> Option<Vec<usize>> {
    let (mut but, mut to) = (picked.to_vec(), vec![]);
    for i in picked {
        let k = free(p, b, b[*i].freq, &but)?;
        but.push(k);
        to.push(k);
    }
    Some(to)
}
/// The band that a pull at `f` takes.
pub fn takes(p: &Params, b: &[Band; 6], f: f32) -> Takes {
    let far = |i: &usize| octaves_off(&b[*i], f);
    if let Some(i) = free(p, b, f, &[]) {
        return Takes::Free(i);
    }
    let level: Vec<usize> = (0..6).filter(|i| has_gain(b[*i].kind)).collect();
    let all = if level.is_empty() { (0..6).collect() } else { level };
    Takes::Near(all.into_iter().min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(0))
}
#[derive(Clone)]
struct Held {
    band: usize,
    free: bool,
    f0: f32,
    g0: f32,
    kind: BandKind,
    q: Option<f32>,
    travel: grammar::Travel,
    began: bool,
    /// What was chosen before, for `Esc`.
    was: (Vec<Obj>, Option<Obj>),
}
#[derive(Clone, Default)]
struct State {
    /// The press in progress is on the line.
    on: bool,
    held: Option<Held>,
}
/// The line of one canvas.
pub struct Line<'a> {
    pub id: pn_ui::prelude::Id,
    pub r: Rect,
    pub pts: &'a [Vec2],
    pub b: [Band; 6],
    pub addr: &'a str,
    /// Name of what the equaliser belongs to.
    pub of: &'a str,
    pub strip: Option<pn_base::Id>,
    /// Why nothing can be edited here.
    pub why: Option<String>,
}
impl Line<'_> {
    fn place(&self, p: Vec2) -> Option<Vec2> {
        if !self.r.contains(p) {
            return None;
        }
        nearest(self.pts, p).filter(|x| x.0 <= REACH).map(|x| x.1)
    }
    /// The press in progress is on the line: it is no rubber band.
    pub fn pressed(&self, ui: &mut Ui) -> bool {
        ui.state::<State>(self.id).on
    }
    /// The pointer over the line and the press on it.
    pub fn look(&self, ui: &mut Ui, bg: &Response, p: &Params) {
        let at = self.place(ui.input.mouse);
        if bg.pressed {
            let m = ui.input.mods;
            let on = at.is_some() && bg.button == MouseButton::Left && !m.cmd() && !m.shift();
            ui.state::<State>(self.id).on = on;
        } else if !bg.held && !bg.dragging && !bg.clicked && !bg.drag_ended {
            let st = ui.state::<State>(self.id);
            st.on &= st.held.is_some();
        }
        let Some(q) = at.filter(|_| bg.hovered && ui.state::<State>(self.id).held.is_none()) else { return };
        if let Some(why) = &self.why {
            ui.cursor(Cursor::NotAllowed);
            ui.set_hint(why);
            return;
        }
        ui.cursor(Cursor::Crosshair);
        if !bg.held {
            ui.draw.circle_bordered(q, 3.5, Color::CLEAR, 1.0, ui.theme.text_1);
        }
        let (key, n) = match takes(p, &self.b, f_of(self.r, q.x)) {
            Takes::Free(i) => ("eq.pull", i),
            Takes::Near(i) => ("eq.pull_near", i),
        };
        let hint = format!("{} · {}", tr("audio.eq").text, trf(key, &[("n", &(n + 1).to_string())]));
        ui.set_hint(&hint);
    }
    /// The pull itself. Afterwards what was chosen before it is chosen again when it was given up.
    pub fn pull(&self, ui: &mut Ui, s: &mut Session, bg: &Response, p: &Params) {
        let mut st = ui.state::<State>(self.id).clone();
        let start = st.on && bg.drag_started && bg.button == MouseButton::Left && st.held.is_none() && self.why.is_none();
        let f = f_of(self.r, bg.origin.x).clamp(20.0, 20000.0);
        let take = takes(p, &self.b, f);
        if st.on && bg.dragging && st.held.is_none() && grammar::makes_copy(ui.input.mods) && matches!(take, Takes::Near(_)) {
            // ⌥ makes a new one and moves none
            ui.drag_plate(tr("eq.full").text, true);
        } else if start {
            let (i, free) = match take {
                Takes::Free(i) => (i, true),
                Takes::Near(i) => (i, false),
            };
            let x = self.b[i];
            let was = (s.sub.to_vec(), s.sub.lead.clone());
            self.choose(s, i);
            st.held = Some(Held {
                band: i,
                free,
                f0: if free { f } else { x.freq },
                g0: if free { 0.0 } else { x.gain },
                kind: if free { BandKind::Bell } else { x.kind },
                q: (free && x.kind != BandKind::Bell).then_some(1.0),
                travel: grammar::Travel::default(),
                began: false,
                was,
            });
        }
        if let (Some(why), true) = (&self.why, st.on && (bg.held || bg.dragging || bg.pressed)) {
            ui.drag_plate(why, true);
            ui.set_hint(why);
        }
        if let Some(mut h) = st.held.take() {
            if ui.input.take(Mods::NONE, Key::Escape) {
                ui.release();
                if h.began {
                    self.set(ui, s, h.band, EditPhase::Cancel, Map::new());
                }
                s.sub.set(std::mem::take(&mut h.was.0));
                s.sub.lead = h.was.1.take();
                st.on = false;
            } else {
                let m = ui.input.mods;
                h.travel.add(if bg.drag_started { bg.total } else { bg.delta }, m);
                let d = h.travel.total;
                let mut f = h.f0 * 1000f32.powf(d.x / self.r.w);
                let mut g = h.g0 - d.y / self.r.h * 2.0 * SPAN;
                if grammar::stepped(m) {
                    f = third(f);
                    g = (g / 3.0).round() * 3.0;
                }
                let end = bg.drag_ended || (!bg.held && !bg.dragging);
                let phase = if !h.began { EditPhase::Begin } else if end { EditPhase::End } else { EditPhase::Change };
                h.began = true;
                let v = values(h.band, h.free, h.kind, f, g, h.q);
                let shown = Band { kind: h.kind, freq: f.clamp(20.0, 20000.0), gain: g.clamp(-24.0, 24.0), q: h.q.unwrap_or(self.b[h.band].q) };
                ui.drag_plate(&format!("{}  {}", band_name(h.band), plate(&shown)), false);
                self.set(ui, s, h.band, phase, v);
                if end {
                    st.on = false;
                } else {
                    st.held = Some(h);
                }
            }
            ui.relayout();
        }
        // a click on the line is no edit: the equaliser is the subject
        if bg.clicked && st.on && !grammar::makes_copy(ui.input.mods) {
            match self.strip {
                Some(id) => {
                    let a = format!("{}.eq", self.addr);
                    select_owner(s, id);
                    s.set_sub(Obj::Param(a.as_str().into()));
                    ui.choose_subject(&a);
                }
                // the effect of a clip is the equaliser
                None => {
                    if let Some(o) = s.object_at(self.addr) {
                        s.set_sub(o);
                    }
                    ui.choose_subject(self.addr);
                }
            }
            st.on = false;
        }
        *ui.state::<State>(self.id) = st;
    }
    /// ⌥-click: a band on the line, without a change of it, or one that brings the line to the pointer.
    pub fn create(&self, ui: &mut Ui, s: &mut Session, p: &Params, at: Vec2) {
        if let Some(why) = &self.why {
            ui.say(why);
            return;
        }
        let f = f_of(self.r, at.x).clamp(20.0, 20000.0);
        let Takes::Free(i) = takes(p, &self.b, f) else {
            let full = tr("eq.full").text;
            ui.say(full);
            return;
        };
        let g = if self.place(at).is_some() { 0.0 } else { (y_of(self.r, 0.0) - at.y) / (self.r.h * 0.5) * SPAN - response_db(&self.b, f as f64, RATE) as f32 };
        self.choose(s, i);
        self.set(ui, s, i, EditPhase::Once, values(i, true, BandKind::Bell, f, g, (self.b[i].kind != BandKind::Bell).then_some(1.0)));
    }
    fn choose(&self, s: &mut Session, i: usize) {
        s.sub.replace(Obj::Point(format!("{}.eq", self.addr).as_str().into(), i as u32));
        if let Some(id) = self.strip {
            select_owner(s, id);
        }
    }
    fn set(&self, ui: &mut Ui, s: &mut Session, band: usize, phase: EditPhase, v: Map<String, serde_json::Value>) {
        let label = format!("{} · {}", band_name(band), self.of);
        s.set(ui, phase, &label, "param_set", json!({"target": self.addr, "values": v, "at": "playhead"}));
    }
}
fn values(i: usize, free: bool, kind: BandKind, f: f32, g: f32, q: Option<f32>) -> Map<String, serde_json::Value> {
    let [t, fr, ga, qq] = ids(i);
    let mut m = Map::new();
    if free {
        m.insert(t, json!(kind as u8 as f32));
    }
    m.insert(fr, json!((f.clamp(20.0, 20000.0) * 10.0).round() / 10.0));
    if has_gain(kind) {
        m.insert(ga, json!((g.clamp(-24.0, 24.0) * 100.0).round() / 100.0));
    }
    if let Some(q) = q {
        m.insert(qq, json!(q));
    }
    m
}
