//! On-screen controls (G-63 to G-68, GT-9): which thing the handles belong to, where it lies in the frame, and the commands its drags run.
//! Only the subject has handles; its siblings are thin outlines.
use crate::objects::*;
use crate::params::{Params, Table, param_name};
use crate::session::{Page, Session};
use crate::viewer::picture::Pic;
use crate::viewer::text;
use pn_base::Id;
use pn_base::*;
use pn_model::*;
use pn_render::titles::{TitleBounds, measure};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::sync::Arc;

mod masks;
pub mod pen;
mod nodes;
mod ofx;

fn turn(v: Vec2, deg: f32) -> Vec2 {
    let (s, c) = deg.to_radians().sin_cos();
    vec2(v.x * c - v.y * s, v.x * s + v.y * c)
}
fn mul(a: Vec2, b: Vec2) -> Vec2 {
    vec2(a.x * b.x, a.y * b.y)
}
fn div(a: Vec2, b: Vec2) -> Vec2 {
    let d = |x: f32, y: f32| if y.abs() < 1e-6 { 0.0 } else { x / y };
    vec2(d(a.x, b.x), d(a.y, b.y))
}
/// Where the renderer places a clip's picture, in frame pixels (`pn_render::geometry`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Placed {
    pub frame: Vec2,
    /// Size at 100 %.
    pub natural: Vec2,
    /// With flips as signs.
    pub zoom: Vec2,
    pub rotation: f32,
    pub pos: Vec2,
    pub anchor: Vec2,
    /// Pitch or yaw: the outline is not exact.
    pub turned: bool,
}
impl Placed {
    pub fn of(p: &Project, q: &Sequence, c: &Clip, t: Time) -> Placed {
        let frame = vec2(q.width as f32, q.height as f32);
        let source = match c.kind {
            ClipKind::Media => {
                let m = p.media.get(&c.media).filter(|m| !m.offline);
                let v = m.and_then(|m| m.info.video.get(c.stream as usize).or(m.info.video.first()));
                v.filter(|v| v.width > 0).map_or(vec2(16.0, 9.0), |v| vec2(v.width as f32, v.height as f32))
            }
            ClipKind::Compound | ClipKind::Multicam => p.seq(c.sequence).map_or(frame, |s| vec2(s.width as f32, s.height as f32)),
            _ => frame,
        };
        let (s, lt) = (schemas::clip_video(), c.local_time(t));
        let k = vec2(frame.x / source.x, frame.y / source.y);
        let f = |id: &str| s.find(id).map_or([0.0; 4], |i| c.video.get(s, i, lt));
        let natural = match q.scaling_of(c, lt) {
            1 => source * k.x.max(k.y),
            2 => frame,
            3 => source,
            _ => source * k.x.min(k.y),
        };
        let (pos, zoom, anchor) = (f("position"), f("zoom"), f("anchor"));
        let sign = |id: &str| if f(id)[0] > 0.5 { -1.0 } else { 1.0 };
        Placed {
            frame,
            natural,
            zoom: vec2(zoom[0] * sign("flip_h"), zoom[1] * sign("flip_v")),
            rotation: f("rotation")[0] + pn_model::curves::turn_along(&c.video, lt),
            pos: vec2(pos[0], pos[1]),
            anchor: vec2(anchor[0], anchor[1]),
            turned: f("pitch")[0] != 0.0 || f("yaw")[0] != 0.0,
        }
    }
    /// The anchor on the frame.
    pub fn pivot(&self) -> Vec2 {
        self.frame * 0.5 + self.pos
    }
    /// A point of the layer, from its centre at 100 %, on the frame.
    pub fn to_frame(&self, v: Vec2) -> Vec2 {
        self.pivot() + turn(mul(v - self.anchor, self.zoom), self.rotation)
    }
    pub fn to_layer(&self, f: Vec2) -> Vec2 {
        div(turn(f - self.pivot(), -self.rotation), self.zoom) + self.anchor
    }
    pub fn center(&self) -> Vec2 {
        self.to_frame(vec2(0.0, 0.0))
    }
    pub fn scale(&self) -> Vec2 {
        vec2(self.zoom.x.abs(), self.zoom.y.abs())
    }
    pub fn geom(&self) -> BoxGeom {
        BoxGeom { center: self.center(), size: mul(self.natural, self.scale()), rotation: self.rotation, anchor: self.pivot(), ..Default::default() }
    }
    /// The point of the frame is inside the picture.
    pub fn contains(&self, f: Vec2) -> bool {
        let v = self.to_layer(f);
        v.x.abs() <= self.natural.x * 0.5 && v.y.abs() <= self.natural.y * 0.5
    }
    /// Covers exactly the frame.
    fn full(&self) -> bool {
        let g = self.geom();
        self.rotation == 0.0 && (g.center - self.frame * 0.5).len() < 0.5 && (g.size - self.frame).len() < 0.5
    }
    /// What stays visible after the crop, in layer pixels from the centre.
    fn crop(&self, c: [f32; 4]) -> Rect {
        let h = self.natural * 0.5;
        Rect::from_points(vec2(-h.x + c[0], -h.y + c[2]), vec2((h.x - c[1]).max(-h.x + c[0] + 1.0), (h.y - c[3]).max(-h.y + c[2] + 1.0)))
    }
}
/// What has the handles.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Nothing,
    Clip(Id),
    Crop(Id),
    Title(Id),
    /// Owner of the grade, node, window.
    Window(Id, Id, Id),
    /// A node is the subject: its windows are outlined.
    Node(Id, Id),
    Fx(Id),
    /// Node of a composition.
    Comp(Id, Id),
}
/// What has the handles (G-65). A clip that merely follows the playhead has none, unless somebody made a parameter of its place the subject: a
/// picture that nobody touches has no frame. On Color, where the picture is judged, a clip that was chosen elsewhere has none either.
pub fn what(s: &Session) -> What {
    let touched = |c| if s.page == Page::Color { s.pressed_in_picture(c) } else { !s.clip_follows() };
    match subject(s) {
        What::Clip(c) | What::Crop(c) | What::Title(c) if !touched(c) && !placing(s, c) => What::Nothing,
        w => w,
    }
}
/// Transform, crop or words of the clip are the subject, and did not come along with the playhead too.
fn placing(s: &Session, c: Id) -> bool {
    !s.follows() && s.sub.iter().any(|o| match s.settle(o.clone()) {
        Obj::Param(a) | Obj::Key(a, _) => a.rsplit_once('.').is_some_and(|(k, id)| {
            owner_of(k) == Some(Obj::Clip(c)) && (k.starts_with("title:") || schemas::clip_video().def(id).is_some_and(|d| matches!(d.group, "transform" | "crop")))
        }),
        _ => false,
    })
}
/// The part of a grade behind it.
fn part(w: &What) -> Option<Obj> {
    match w {
        What::Window(k, n, w) => Some(Obj::Window(*k, *n, *w)),
        What::Node(k, n) => Some(Obj::Node(*k, *n)),
        _ => None,
    }
}
/// The subject as far as it lies in the picture.
pub fn subject(s: &Session) -> What {
    let mut cur = s.sub.lead.clone().or_else(|| s.sub.iter().last().cloned()).map(|o| s.settle(o));
    while let Some(o) = cur {
        match &o {
            Obj::Window(k, n, w) => return What::Window(*k, *n, *w),
            Obj::Fx(_, f) => return What::Fx(*f),
            // (a chosen mask of a photo is taken hold of at once)
            Obj::Node(k, n) => return crate::photo_parts::handled(s, *k, *n).map_or(What::Node(*k, *n), |w| What::Window(*k, *n, w)),
            Obj::CompNode(c, n) => return What::Comp(*c, *n),
            Obj::Param(a) => {
                if let Some((Some(Obj::Clip(c)), id)) = a.rsplit_once('.').map(|x| (owner_of(x.0), x.1)) {
                    if a.starts_with("title:") {
                        return What::Title(c);
                    }
                    if a.starts_with("clip:") && id.starts_with("crop") {
                        return What::Crop(c);
                    }
                }
            }
            Obj::Clip(_) => break,
            _ => {}
        }
        cur = o.parent().map(|p| s.settle(p));
    }
    let last = s.sel.lead.clone().or_else(|| s.sel.iter().last().cloned());
    match last {
        Some(Obj::Clip(c)) if s.is_video(c) => match s.seq().and_then(|q| q.clip(c)).map(|c| c.kind) {
            Some(ClipKind::Title) => What::Title(c),
            Some(_) => What::Clip(c),
            None => What::Nothing,
        },
        _ => What::Nothing,
    }
}
/// Bounds of a title. A broken font must not take the application down: then there are none.
pub fn measured(q: &Sequence, c: &Clip, t: Time) -> TitleBounds {
    crate::viewer::guard("viewer.title", || measure(q, c, t, q.width, q.height)).unwrap_or_default()
}
/// Topmost clip whose picture is at a point of the frame.
pub fn layer_at(s: &Session, q: &Sequence, f: Vec2) -> Option<Id> {
    let hit = |c: &Clip| match c.kind {
        ClipKind::Title => {
            let p = Placed::of(&s.f.p, q, c, s.f.t);
            let b = measured(q, c, s.f.t).outer;
            b.inset(-8.0).contains(p.to_layer(f) + p.frame * 0.5)
        }
        ClipKind::Adjustment => false,
        _ => Placed::of(&s.f.p, q, c, s.f.t).contains(f),
    };
    q.video.iter().rev().filter(|t| !t.muted).filter_map(|t| t.at(s.f.t)).map(|x| x.1).find(|c| c.enabled && hit(c)).map(|c| c.id)
}
/// A clip has a picture at the playhead.
pub fn shown(s: &Session, c: &Clip) -> bool {
    let t = s.f.t;
    c.enabled && c.start <= t && t < c.end() && s.seq().is_some_and(|q| q.video.iter().any(|x| !x.muted && x.index_of(c.id).is_some()))
}
fn locked(s: &Session, c: Id) -> bool {
    s.seq().is_some_and(|q| q.find(c).is_some_and(|f| f.0.locked))
}
fn round(v: f32, d: i32) -> f32 {
    let k = 10f32.powi(d);
    (v * k).round() / k
}
fn pair(v: Vec2, d: i32) -> Value {
    json!([round(v.x, d), round(v.y, d)])
}
#[derive(Default)]
pub struct Controls {
    /// Geometry of the clip when the drag began.
    start: Option<Placed>,
    /// Its crop and its position then.
    cropped: ([f32; 4], Vec2),
    bounds: Option<TitleBounds>,
    point: Option<PointDrag>,
    /// A point of a grid: which, where it was, whether it has moved.
    grid: Option<(usize, Vec2, bool)>,
    /// A stroke that is being drawn, with its pressure.
    stroke: Option<Vec<(Vec2, f32)>>,
    /// A key of a way, or an arm of one, that is pulled.
    moved: Option<(pn_ui::core::Id, PointDrag)>,
    numbers: Option<Numbers>,
    /// What was pressed beside a path that has the handles, in this pass: the picture answers as it does beside any other shape.
    pub beside: Option<Response>,
    /// The clip whose outline was clicked in this pass.
    pressed: Option<Id>,
    pan: super::pan::Pan,
    /// What had the handles in the last pass, and the frame it was in; what had them on screen.
    drawn: (u64, Option<What>),
    shown: Option<What>,
    /// What a handle was pressed of: it has the handles until it is let go, whatever is chosen meanwhile.
    hold: Option<What>,
    /// The overlay of an OpenFX plug-in.
    ofx: ofx::Drawn,
}
/// Parameters behind a handle, shown where it is: the same numbers, units and keys as in the Inspector (G-52, G-67).
struct Numbers {
    at: Vec2,
    obj: Obj,
    /// Title text parameters instead of the clip's own.
    content: bool,
    ids: &'static [&'static str],
    /// Passes since it was asked for: the first one opens it, the next one its first number.
    age: u32,
}
/// What became of a handle that is pulled.
struct Moved {
    busy: bool,
    clicked: bool,
}
#[derive(Clone, Copy)]
struct PointDrag {
    param: usize,
    start: Vec2,
    travel: Vec2,
    began: bool,
}
impl Controls {
    /// All controls of the program picture. True while the pointer is on one of them.
    pub fn show(&mut self, ui: &mut Ui, s: &mut Session, q: &Sequence, p: &Pic) -> bool {
        let now = what(s);
        let g = match &now {
            What::Clip(c) | What::Title(c) | What::Crop(c) => Gizmos::new(p.map_of(q, *c), p.area),
            _ => Gizmos::new(p.map(), p.area),
        };
        // what is dragged snaps to the guides that are seen, too
        let mut g = g;
        let (xs, ys) = super::rulers::lines(s, crate::session::Axis::Timeline, q, p.size);
        g.targets.xs.extend(xs);
        g.targets.ys.extend(ys);
        if s.viewer.pen.is_some() {
            return self.draw_outline(ui, s, q, &g);
        }
        if self.drawn.0 != ui.frame_no() {
            self.shown = self.drawn.1.take();
        }
        // a press acts on what was shown when it was pressed
        let pressed = ui.input.pressed.is_some_and(|b| b.0 == MouseButton::Left);
        let late = self.shown.clone().filter(|w| pressed && self.hold.is_none() && *w != now && part(w).is_some_and(|o| s.holds(&o) || s.has_window(&o)));
        let of = self.hold.clone().or(late).unwrap_or_else(|| now.clone());
        let busy = match of.clone() {
            // nothing is drawn over a picture that nobody touches (G-65); a press on it finds the clip that is there
            What::Nothing => false,
            // the line of a comparison has the picture for itself
            What::Clip(_) | What::Crop(_) | What::Title(_) if s.toggles.compare => false,
            What::Clip(c) if super::pan::editing(s, ui) == Some(c) => self.pan.show(ui, s, q, &g, c),
            What::Clip(c) => self.outlines(ui, s, q, &g, c) | self.clip(ui, s, q, &g, c) | self.motion(ui, s, q, &g, c),
            What::Crop(c) if q.album => crate::photo_crop::handles(ui, s, q, &g, p, c),
            What::Crop(c) => self.crop(ui, s, q, &g, c),
            What::Title(c) => self.outlines(ui, s, q, &g, c) | self.title(ui, s, q, &g, c) | self.motion(ui, s, q, &g, c),
            What::Node(k, n) => self.windows(ui, s, q, &g, (k, n), 0),
            What::Window(k, n, w) => self.windows(ui, s, q, &g, (k, n), w),
            // (the handles of all of them lie over those of their points)
            What::Fx(f) => self.ofx(ui, s, q, &g, f) | self.fx_outlines(ui, s, q, &g, f) | self.fx(ui, s, q, &g, f),
            What::Comp(c, n) => self.comp(ui, s, q, &g, c, n),
        };
        if pressed && busy && self.hold.is_none() {
            if let Some(o) = part(&of).filter(|_| of != now) {
                s.set_sub(o);
            }
            // windows have their handles on the picture; a clip is held from the moment its geometry is pulled (a press chooses it first)
            if matches!(of, What::Window(..)) || of != now {
                self.hold = Some(of.clone());
            }
        }
        if self.hold.is_none() && ui.input.any_down() && (self.start.is_some() || self.point.is_some() || self.moved.is_some()) {
            self.hold = Some(of.clone());
        }
        if !ui.input.any_down() {
            // (the pass in which it is let go still belongs to it)
            self.hold = None;
        }
        self.drawn = (ui.frame_no(), Some(of));
        self.take_subjects(ui, s);
        self.show_numbers(ui, s);
        busy
    }
    /// What a handle changes is said on the plate and typed after a double click as the parameters that the Inspector shows (G-67).
    fn behind<T>(&mut self, ui: &mut Ui, s: &Session, o: &OscOut<T>, obj: Obj, of: impl Fn(OscPart) -> (bool, &'static [&'static str])) {
        self.behind_parts(ui, s, (o.typed, o.dragged), obj, of)
    }
    fn behind_parts(&mut self, ui: &mut Ui, s: &Session, o: (Option<OscPart>, Option<OscPart>), obj: Obj, of: impl Fn(OscPart) -> (bool, &'static [&'static str])) {
        if let Some(p) = o.0 {
            let (content, ids) = of(p);
            self.numbers = Some(Numbers { at: ui.input.mouse, obj, content, ids, age: 0 });
            ui.relayout();
        } else if let Some(p) = o.1 {
            let (content, ids) = of(p);
            let obj = s.settle(obj);
            if let Some(v) = Params::table(s, &[obj], if content { Table::Content } else { Table::Main }, |d| ids.contains(&d.id)) {
                let words = |i| {
                    let d = v.desc(i);
                    format!("{}  {}", d.name, d.text_of(&v.value(i)))
                };
                let text: Vec<String> = (0..v.count()).map(words).collect();
                let text = text.join("   ");
                ui.drag_plate(&text, false);
                let m = ui.input.mouse;
                ui.node(pn_ui::core::Id::NONE, "plate", rect(m.x, m.y, 1.0, 1.0), Role::Text, &text, |_| {});
            }
        }
    }
    fn show_numbers(&mut self, ui: &mut Ui, s: &mut Session) {
        let Some(n) = &mut self.numbers else { return };
        let pid = ui.id_of("numbers");
        if n.age == 0 {
            let own = ui.make_id("numbers.owner");
            ui.open_popup(pid, own);
        }
        n.age += 1;
        let obj = s.settle(n.obj.clone());
        let keep = |d: &ParamDef| n.ids.contains(&d.id);
        let params = if ui.popup_open(pid) { Params::table(s, std::slice::from_ref(&obj), if n.content { Table::Content } else { Table::Main }, keep) } else { None };
        let Some(mut params) = params else {
            self.numbers = None;
            return;
        };
        if n.age < 3 {
            ui.repaint();
        }
        let first = n.age == 2;
        let o = PopupOpts::new(rect(n.at.x - 8.0, n.at.y - 8.0, 16.0, 16.0), 296.0).pad(6.0);
        ui.popup(pid, &o, |ui| {
            for i in 0..params.count() {
                let d = params.desc(i);
                if first && i == 0 {
                    ui.param_type(&d);
                }
                for a in ui.param_row(&d, &params.value(i)) {
                    params.act(i, a);
                }
            }
        });
        params.apply(ui, s);
    }
    /// A click on an outline made an object the subject; other panels' messages go on to the shell.
    fn take_subjects(&mut self, ui: &mut Ui, s: &mut Session) {
        for m in ui.drain::<Subject>() {
            match owner_of(&m.0).filter(|_| !m.0.contains('.')) {
                Some(Obj::Window(_, _, w)) => {
                    let o = s.settle(Obj::Window(0, 0, w));
                    s.set_sub(o)
                }
                Some(Obj::Clip(c)) => {
                    s.sub.clear();
                    if s.ids(Kind::Clip).last() != Some(&c) {
                        s.click(Obj::Clip(c), None)
                    }
                    s.choose_clip()
                }
                Some(Obj::Fx(_, f)) => s.set_sub(Obj::Fx(0, f)),
                _ => ui.post(m),
            }
        }
        if let Some(c) = self.pressed.take() {
            s.press_in_picture(c)
        }
    }
    fn look<'a>(&self, s: &Session, name: &'a str, addr: &'a str, subject: bool) -> OscLook<'a> {
        OscLook { subject, snap: s.toggles.snap, numbers: false, ..OscLook::new(name, addr) }
    }
    /// Thin outlines of the clips in the picture beside the one that has the handles. None on Color, where the picture is judged (G-65).
    fn outlines(&mut self, ui: &mut Ui, s: &mut Session, q: &Sequence, g: &Gizmos, but: Id) -> bool {
        if s.page == Page::Color || !q.clip(but).is_some_and(|c| shown(s, c)) {
            return false;
        }
        let mut busy = false;
        let others: Vec<ClipRef> =
            q.video.iter().filter(|t| !t.muted).filter_map(|t| t.at(s.f.t)).map(|x| x.1.clone()).filter(|c| c.id != but && c.enabled && c.kind != ClipKind::Adjustment).collect();
        for c in others {
            let p = Placed::of(&s.f.p, q, &c, s.f.t);
            let geom = if c.kind == ClipKind::Title {
                let b = measured(q, &c, s.f.t);
                title_geom(&p, &b)
            } else if p.full() {
                continue;
            } else {
                p.geom()
            };
            let addr = format!("clip:{}", c.id);
            let look = self.look(s, crate::objects::clip_name(&c), &addr, false);
            let o = g.boxed(ui, &format!("outline.{}", c.id), &geom, &BoxOpts::transform(look, vec2(0.0, 0.0)));
            busy |= o.busy;
            if o.clicked {
                self.pressed = Some(c.id);
            }
            if o.open && c.kind == ClipKind::Title {
                let at = ui.input.mouse;
                text::edit(ui, s, c.id, Some(at));
            }
        }
        busy
    }
    /// A click inside of the one that has the handles finds the topmost clip there, where no outline says that there is another one.
    fn under(&mut self, ui: &Ui, s: &Session, q: &Sequence, g: &Gizmos, clicked: bool, id: Id) {
        if clicked && s.page == Page::Color {
            self.pressed = layer_at(s, q, g.map.to_picture(ui.input.mouse)).filter(|c| *c != id);
        }
    }
    /// Values of the lead clip, or the same change for every clip of the target.
    #[allow(clippy::too_many_arguments)]
    fn set_clip(&self, ui: &mut Ui, s: &mut Session, phase: EditPhase, lead: &Clip, param: &str, alone: Value, all: Value) {
        let others: Vec<Id> = s.target_clips().iter().map(|c| c.id).filter(|c| *c != lead.id && s.is_video(*c)).collect();
        let many = !others.is_empty() && s.ids(Kind::Clip).contains(&lead.id);
        let mut targets = vec![format!("clip:{}", lead.id)];
        if many {
            targets.extend(others.iter().map(|c| format!("clip:{c}")));
        }
        let what = schemas::clip_video().def(param).map_or("", param_name);
        let label = if many { trf("viewer.n_clips", &[("what", what), ("n", &targets.len().to_string())]) } else { format!("{what} · {}", lead.name) };
        s.set(ui, phase, &label, "param_set", json!({"targets": targets, "values": if many { all } else { alone }, "at": "playhead"}));
        if phase != EditPhase::Cancel && lead.video.animated(param) {
            ui.set_hint(tr("viewer.hint_key").text);
        }
    }
    /// ⌥-drag: the original stays, its copy is what moves and becomes the subject.
    fn copy(&self, ui: &mut Ui, s: &mut Session, phase: EditPhase, label: &str, make: Value, then: Value) -> Option<String> {
        if phase == EditPhase::Cancel {
            let _ = s.drag(phase, label, "batch", Value::Null);
            return None;
        }
        match s.drag_out(phase, label, "batch", json!({"ops": [make, then]})) {
            Ok(o) if phase.finishes() => {
                let r = &o.json["results"][0];
                r["window"].as_str().or(r["clips"][0].as_str()).map(str::to_string)
            }
            Ok(_) => None,
            Err(e) => {
                ui.drag_plate(&e, true);
                None
            }
        }
    }
    /// Lowest video track above a clip's own that is free for its whole length.
    fn free_above(q: &Sequence, c: &Clip) -> Option<i64> {
        let own = q.video.iter().position(|t| t.index_of(c.id).is_some())?;
        let free = |t: &TrackRef| !t.locked && !t.clips.iter().any(|x| x.start < c.end() && c.start < x.end());
        q.video.iter().enumerate().skip(own + 1).find(|(_, t)| free(t)).map(|(i, _)| (i - own) as i64)
    }
    fn clip(&mut self, ui: &mut Ui, s: &mut Session, q: &Sequence, g: &Gizmos, id: Id) -> bool {
        let Some(c) = q.clip(id).cloned().filter(|c| shown(s, c)) else { return false };
        let p = Placed::of(&s.f.p, q, &c, s.f.t);
        let addr = format!("clip:{id}");
        let name = crate::objects::clip_name(&c).to_string();
        let why = locked(s, id).then(|| tr("viewer.locked").text);
        let look = OscLook { locked: why, off: !c.enabled, ..self.look(s, &name, &addr, true) };
        let targets = self.snap_targets(s, q, g, id);
        let g = g.clone().targets(targets);
        let o = g.boxed(ui, "transform", &p.geom(), &BoxOpts::transform(look, p.natural));
        self.under(ui, s, q, &g, o.clicked, id);
        if let Some(e) = &o.edit {
            if e.phase.starts() {
                self.start = Some(p);
            }
            let st = self.start.unwrap_or(p);
            let v = &e.value;
            let mid = p.frame * 0.5;
            match e.part {
                OscPart::Body if e.copy => match Self::free_above(q, &c) {
                    Some(k) => {
                        let make = json!({"tool": "edit", "args": {"op": "duplicate", "clips": [addr], "dt": "0", "dtrack": k, "linked": false}});
                        let then = json!({"tool": "param_set", "args": {"targets": ["$0.clips.0"], "values": {"position": pair(v.anchor - mid, 2)}, "at": "playhead"}});
                        let label = format!("{} · {}", ui.cmds.label("object.duplicate"), crate::objects::clip_name(&c));
                        if let Some(Obj::Clip(n)) = self.copy(ui, s, e.phase, &label, make, then).and_then(|a| owner_of(&a)) {
                            s.click(Obj::Clip(n), None);
                        }
                    }
                    None => ui.drag_plate(tr("viewer.no_free_track").text, true),
                },
                OscPart::Body => {
                    let d = v.anchor - st.pivot();
                    self.set_clip(ui, s, e.phase, &c, "position", json!({"position": pair(v.anchor - mid, 2)}), json!({"position": {"add": pair(d, 2)}}));
                }
                OscPart::Corner(_) | OscPart::Edge(_) => {
                    let k = div(v.size, p.natural);
                    let sign = |x: f32| if x < 0.0 { -1.0 } else { 1.0 };
                    let flips = vec2(flip(&c, "flip_h", s.f.t), flip(&c, "flip_v", s.f.t));
                    // the sign of the zoom itself, without the flip
                    let z = vec2(k.x * sign(st.zoom.x * flips.x), k.y * sign(st.zoom.y * flips.y));
                    let by = div(k, st.scale());
                    self.set_clip(ui, s, e.phase, &c, "zoom", json!({"zoom": pair(z, 5)}), json!({"zoom": {"mul": pair(by, 5)}}));
                }
                OscPart::Rotate => {
                    let d = v.rotation - st.rotation;
                    let own = v.rotation - pn_model::curves::turn_along(&c.video, c.local_time(s.f.t));
                    self.set_clip(ui, s, e.phase, &c, "rotation", json!({"rotation": round(own, 2)}), json!({"rotation": {"add": round(d, 2)}}));
                }
                OscPart::Anchor => {
                    // the picture stays where it is
                    let a = st.to_layer(v.anchor);
                    let x = json!({"anchor": pair(a, 2), "position": pair(v.anchor - mid, 2)});
                    let label = format!("{} · {}", schemas::clip_video().def("anchor").map_or("", param_name), crate::objects::clip_name(&c));
                    s.set(ui, e.phase, &label, "param_set", json!({"targets": [addr], "values": x, "at": "playhead"}));
                }
                _ => {}
            }
            if e.phase.finishes() || e.phase == EditPhase::Cancel {
                self.start = None;
            }
        }
        // the cross in the middle of an untouched picture is no place to type numbers: there the picture opens
        let opens = o.open || o.typed == Some(OscPart::Anchor) && p.anchor == vec2(0.0, 0.0);
        if opens {
            ui.run("object.open");
            return o.busy;
        }
        self.behind(ui, s, &o, Obj::Clip(id), |p| {
            (
                false,
                match p {
                    OscPart::Body => &["position"],
                    OscPart::Rotate => &["rotation"],
                    OscPart::Anchor => &["anchor"],
                    _ => &["zoom"],
                },
            )
        });
        o.busy
    }
    /// Frame lines and the other clips in the picture.
    fn snap_targets(&self, s: &Session, q: &Sequence, g: &Gizmos, but: Id) -> OscTargets {
        let mut t = OscTargets::frame(g.map.size);
        let (xs, ys) = super::rulers::lines(s, crate::session::Axis::Timeline, q, g.map.size);
        t.xs.extend(xs);
        t.ys.extend(ys);
        for c in q.video.iter().filter(|t| !t.muted).filter_map(|t| t.at(s.f.t)).map(|x| x.1) {
            if c.id == but || !c.enabled || c.kind == ClipKind::Adjustment {
                continue;
            }
            let p = Placed::of(&s.f.p, q, c, s.f.t);
            let b = if c.kind == ClipKind::Title { title_geom(&p, &measured(q, c, s.f.t)) } else { p.geom() };
            if !p.full() || c.kind == ClipKind::Title {
                let r = [0, 1, 2, 3].map(|i| b.corner(i));
                let (x0, x1) = (r.iter().map(|v| v.x).fold(f32::MAX, f32::min), r.iter().map(|v| v.x).fold(f32::MIN, f32::max));
                let (y0, y1) = (r.iter().map(|v| v.y).fold(f32::MAX, f32::min), r.iter().map(|v| v.y).fold(f32::MIN, f32::max));
                t = t.object(rect(x0, y0, x1 - x0, y1 - y0));
            }
        }
        t
    }
    fn crop(&mut self, ui: &mut Ui, s: &mut Session, q: &Sequence, g: &Gizmos, id: Id) -> bool {
        let Some(c) = q.clip(id).cloned().filter(|c| shown(s, c)) else { return false };
        let moved = Placed::of(&s.f.p, q, &c, s.f.t);
        let sc = schemas::clip_video();
        let get = |id: &str| sc.find(id).map_or([0.0; 4], |i| c.video.get(sc, i, c.local_time(s.f.t)));
        let (crop, soft) = (get("crop"), get("crop_soft")[0]);
        // a crop that stays in the frame lies where the picture does before it is moved
        let stays = get("crop_stays")[0] > 0.5;
        let p = if stays { Placed { zoom: vec2(1.0, 1.0), rotation: 0.0, pos: vec2(0.0, 0.0), anchor: vec2(0.0, 0.0), ..moved } } else { moved };
        let r = p.crop(crop);
        let addr = format!("clip:{id}.crop");
        let why = locked(s, id).then(|| tr("viewer.locked").text);
        let look = OscLook { locked: why, ..self.look(s, crate::objects::clip_name(&c), &addr, true) };
        // the picture itself as a thin outline
        let whole = OscLook { addr: "", ..self.look(s, crate::objects::clip_name(&c), "", false) };
        g.boxed(ui, "picture", &moved.geom(), &BoxOpts::transform(whole, vec2(0.0, 0.0)));
        // what is soft is as wide as it is told, half of it on either side of the edge; of a picture that is turned it is measured along its rows and columns
        let wide = {
            let (sn, cs) = p.rotation.to_radians().sin_cos();
            (sn.abs() + cs.abs()) * 0.5
        };
        let shape = |p: &Placed, r: Rect| BoxGeom {
            center: p.to_frame(r.center()),
            size: mul(vec2(r.w, r.h), p.scale()),
            rotation: p.rotation,
            anchor: p.to_frame(r.center()),
            soft: [soft * wide, 0.0, 0.0, 0.0],
            ..Default::default()
        };
        let g = g.clone().targets(self.snap_targets(s, q, g, id));
        let o = g.boxed(ui, "crop", &shape(&p, r), &BoxOpts { rotate: false, anchor: false, line: true, land: true, soft: Soft::Even, ..BoxOpts::transform(look, vec2(0.0, 0.0)) });
        if let Some(e) = o.edit.as_ref().filter(|e| matches!(e.part, OscPart::Softness(_))) {
            let label = format!("{} · {}", sc.def("crop_soft").map_or("", param_name), crate::objects::clip_name(&c));
            let n = round((e.value.soft[0] / wide).clamp(0.0, 1000.0), 1);
            s.set(ui, e.phase, &label, "param_set", json!({"targets": [format!("clip:{id}")], "values": {"crop_soft": n}, "at": "playhead"}));
            if c.video.animated("crop_soft") && e.phase != EditPhase::Cancel {
                ui.set_hint(tr("viewer.hint_key").text);
            }
        } else if let Some(e) = &o.edit {
            if e.phase.starts() {
                (self.start, self.cropped) = (Some(p), (crop, moved.pos));
            }
            // what the hand has done so far is counted from there, not from what the last step made of it
            let (p, crop, from) = self.start.map_or((p, crop, moved.pos), |st| (st, self.cropped.0, self.cropped.1));
            let r = p.crop(crop);
            let geom = shape(&p, r);
            let v = &e.value;
            let label = format!("{} · {}", sc.def("crop").map_or("", param_name), crate::objects::clip_name(&c));
            let values = if e.part == OscPart::Body {
                // the picture moves inside the crop, which stays where it is
                let d = v.center - geom.center;
                let l = div(turn(d, -p.rotation), p.zoom);
                let n = if stays { crop } else { [crop[0] - l.x, crop[1] + l.x, crop[2] - l.y, crop[3] + l.y].map(|x| x.max(0.0)) };
                json!({"crop": n.map(|x| round(x, 1)), "position": pair(from + d, 2)})
            } else {
                let h = r;
                // a side moves alone, a corner with its opposite
                let grow = div(v.size - geom.size, p.scale()) * 0.5;
                let (mut x0, mut x1, mut y0, mut y1) = (h.x, h.r(), h.y, h.b());
                let side = |i: u8| match i {
                    1 if p.zoom.x < 0.0 => 3,
                    3 if p.zoom.x < 0.0 => 1,
                    0 if p.zoom.y < 0.0 => 2,
                    2 if p.zoom.y < 0.0 => 0,
                    i => i,
                };
                match e.part {
                    OscPart::Edge(i) => match side(i) {
                        0 => y0 -= grow.y,
                        1 => x1 += grow.x,
                        2 => y1 += grow.y,
                        _ => x0 -= grow.x,
                    },
                    _ => (x0, x1, y0, y1) = (x0 - grow.x, x1 + grow.x, y0 - grow.y, y1 + grow.y),
                }
                let l = p.natural * 0.5;
                let n = [x0 + l.x, l.x - x1, y0 + l.y, l.y - y1].map(|x| round(x.max(0.0), 1));
                json!({"crop": n})
            };
            s.set(ui, e.phase, &label, "param_set", json!({"targets": [format!("clip:{id}")], "values": values, "at": "playhead"}));
            if e.phase.finishes() || e.phase == EditPhase::Cancel {
                self.start = None;
            }
        }
        self.behind(ui, s, &o, Obj::Clip(id), |p| (false, if matches!(p, OscPart::Softness(_)) { &["crop_soft"] } else { &["crop"] }));
        o.busy
    }
    fn title(&mut self, ui: &mut Ui, s: &mut Session, q: &Sequence, g: &Gizmos, id: Id) -> bool {
        let Some(c) = q.clip(id).cloned().filter(|c| shown(s, c)) else { return false };
        let p = Placed::of(&s.f.p, q, &c, s.f.t);
        let b = measured(q, &c, s.f.t);
        let addr = format!("title:{id}");
        let why = locked(s, id).then(|| tr("viewer.locked").text);
        let look = OscLook { locked: why, off: !c.enabled, ..self.look(s, crate::objects::clip_name(&c), &addr, true) };
        let targets = self.snap_targets(s, q, g, id);
        let g = g.clone().targets(targets);
        let (tsc, lt) = (schemas::title(), c.local_time(s.f.t));
        let of = |id: &str| tsc.find(id).map_or([0.0; 4], |i| c.gen_params.get(tsc, i, lt));
        // the box behind the words, or that of the first line, on the frame, and how many of its pixels a point of its roundness is
        let placed = |r: Rect| BoxGeom { center: p.to_frame(r.center() - p.frame * 0.5), size: mul(vec2(r.w, r.h), p.scale()), rotation: p.rotation, ..Default::default() };
        let round_box = b.round.filter(|_| !p.turned).map(|(r, k)| (placed(r), k * p.scale().x.max(1e-4)));
        let geom = BoxGeom { radius: round_box.map_or(0.0, |x| of("box_radius")[0] * x.1), ..title_geom(&p, &b) };
        let o = g.boxed(ui, "title", &geom, &BoxOpts { round: round_box.map(|x| x.0), ..BoxOpts::transform(look, vec2(0.0, 0.0)) });
        self.under(ui, s, q, &g, o.clicked, id);
        if let Some(e) = &o.edit {
            if e.phase.starts() {
                (self.start, self.bounds) = (Some(p), Some(b.clone()));
            }
            let (st, sb) = (self.start.unwrap_or(p), self.bounds.clone().unwrap_or_else(|| b.clone()));
            let (v, g0) = (&e.value, title_geom(&st, &sb));
            let (sc, lt) = (schemas::title(), c.local_time(s.f.t));
            let param = |id: &str| sc.find(id).map_or([0.0; 4], |i| c.gen_params.get(sc, i, lt));
            let name = |id: &str| format!("{} · {}", sc.def(id).map_or("", param_name), crate::objects::clip_name(&c));
            match e.part {
                OscPart::Radius => {
                    let k = round_box.map_or(1.0, |x| x.1);
                    self.content(ui, s, e.phase, &name("box_radius"), id, json!({"box_radius": round((v.radius / k).clamp(0.0, 500.0), 2)}), c.gen_params.animated("box_radius"));
                }
                OscPart::Body | OscPart::Anchor => {
                    // the place that the text is aligned to, in the layer before the clip's own transform
                    let at = st.to_layer(g0.anchor + (v.center - g0.center) + if e.part == OscPart::Anchor { v.anchor - g0.anchor } else { vec2(0.0, 0.0) });
                    let pos = vec2(at.x / p.frame.x + 0.5, at.y / p.frame.y + 0.5);
                    self.content(ui, s, e.phase, &name("position"), id, json!({"position": pair(pos, 5)}), c.gen_params.animated("position"));
                }
                OscPart::Edge(0 | 2) if sb.frame.is_some() => {
                    let x = v.size.y / st.scale().y.max(1e-3);
                    let vertical = sb.vertical;
                    let values = if vertical { json!({"max_width": round((x / p.frame.y).clamp(0.05, 4.0), 4)}) } else { json!({"frame_height": round((x / p.frame.y).clamp(0.01, 4.0), 4)}) };
                    let id_ = if vertical { "max_width" } else { "frame_height" };
                    self.content(ui, s, e.phase, &name(id_), id, values, c.gen_params.animated(id_));
                }
                OscPart::Edge(1 | 3) if sb.frame.is_some() && sb.vertical => {
                    let x = v.size.x / st.scale().x.max(1e-3) / p.frame.x;
                    self.content(ui, s, e.phase, &name("frame_height"), id, json!({"frame_height": round(x.clamp(0.01, 4.0), 4)}), c.gen_params.animated("frame_height"));
                }
                OscPart::Corner(_) | OscPart::Edge(0 | 2) => {
                    let k = if e.part == OscPart::Edge(0) || e.part == OscPart::Edge(2) { v.size.y / g0.size.y.max(1.0) } else { v.size.x / g0.size.x.max(1.0) };
                    let base = param_at_start(s, &c, "size").unwrap_or(param("size")[0]);
                    self.content(ui, s, e.phase, &name("size"), id, json!({"size": round((base * k).clamp(1.0, 2000.0), 2)}), c.gen_params.animated("size"));
                }
                OscPart::Edge(_) => {
                    let w = v.size.x / st.scale().x.max(1e-3) / p.frame.x;
                    self.content(ui, s, e.phase, &name("max_width"), id, json!({"max_width": round(w.clamp(0.05, 4.0), 4)}), c.gen_params.animated("max_width"));
                }
                OscPart::Rotate => {
                    // about the text's own place
                    let a = st.to_layer(g0.anchor);
                    let own = v.rotation - pn_model::curves::turn_along(&c.video, lt);
                    let x = json!({"rotation": round(own, 2), "anchor": pair(a, 2), "position": pair(g0.anchor - p.frame * 0.5, 2)});
                    let label = format!("{} · {}", schemas::clip_video().def("rotation").map_or("", param_name), crate::objects::clip_name(&c));
                    s.set(ui, e.phase, &label, "param_set", json!({"targets": [format!("clip:{id}")], "values": x, "at": "playhead"}));
                }
                _ => {}
            }
            if e.phase.finishes() || e.phase == EditPhase::Cancel {
                (self.start, self.bounds) = (None, None);
            }
        }
        let framed = b.frame.is_some() && !b.vertical;
        // the cross lies on the words
        if o.open || o.typed == Some(OscPart::Anchor) {
            let at = ui.input.mouse;
            text::edit(ui, s, id, Some(at));
            return o.busy;
        }
        self.behind(ui, s, &o, Obj::Clip(id), |p| match p {
            OscPart::Rotate => (false, &["rotation"]),
            OscPart::Body | OscPart::Anchor => (true, &["position"]),
            OscPart::Edge(1 | 3) => (true, &["max_width"]),
            OscPart::Edge(0 | 2) if framed => (true, &["frame_height"]),
            OscPart::Radius => (true, &["box_radius"]),
            _ => (true, &["size"]),
        });
        o.busy
    }
    #[allow(clippy::too_many_arguments)]
    fn content(&self, ui: &mut Ui, s: &mut Session, phase: EditPhase, label: &str, id: Id, values: Value, keyed: bool) {
        s.set(ui, phase, label, "param_set", json!({"targets": [format!("title:{id}")], "values": values, "at": "playhead"}));
        if keyed && phase != EditPhase::Cancel {
            ui.set_hint(tr("viewer.hint_key").text);
        }
    }
    // ---------------------------------------------------------------- windows
    /// Windows of a node: the subject with handles, the others as outlines; `open` = 0: none is the subject.
    fn windows(&mut self, ui: &mut Ui, s: &mut Session, q: &Sequence, g: &Gizmos, (owner, node): (Id, Id), open: Id) -> bool {
        let Some(list) = s.node(owner, node).map(|n| n.windows.clone()) else { return false };
        // handles of a clip's window belong to the picture only while the clip is in it
        if let Some(c) = q.clip(owner) {
            if !shown(s, c) {
                return false;
            }
        }
        let t = q.clip(owner).or(s.target_clip().as_ref()).map_or(s.f.t, |c| c.local_time(s.f.t));
        let off = s.node(owner, node).is_some_and(|n| !n.enabled);
        let mut busy = false;
        for w in list.iter().filter(|w| w.id != open) {
            let on = Plane::of(s, q, owner, w, t, g.map.size);
            busy |= self.window(ui, s, g, w, t, on, (false, off));
        }
        if let Some(w) = list.iter().find(|w| w.id == open) {
            self.track(ui, s, g, w, t);
            // a drag and a running track must not write the same window
            let own = s.viewer.track.window != w.id;
            let on = Plane::of(s, q, owner, w, t, g.map.size);
            busy |= self.window(ui, s, g, w, t, on, (own, off));
        }
        busy
    }
    #[allow(clippy::too_many_arguments)]
    fn window(&mut self, ui: &mut Ui, s: &mut Session, g: &Gizmos, w: &Window, t: Time, on: Plane, (subject, off): (bool, bool)) -> bool {
        let sc = schemas::window();
        let f = |id: &str| sc.find(id).map_or([0.0; 4], |i| w.params.get(sc, i, t));
        // tilted by tracking, or on a photo that lies otherwise: the handles lie on the plane that the window lies on (and nothing of the frame is parallel to it)
        let size = on.size;
        let mut g = g.clone();
        if let Some(x) = on.photo {
            g = g.warped(x);
            // (moved as a whole it is moved on the photo)
            g.map.view = g.map.warp
        }
        let g = &match on.tilt {
            Some(x) => g.warped(x),
            None => g,
        };
        let (c, h, soft) = (f("center"), f("size"), f("softness"));
        let (tp, ts, tr_) = (f("track_pos"), f("track_scale")[0].max(1e-4), f("track_rotation")[0]);
        let center = mul(vec2(c[0] + tp[0], c[1] + tp[1]), size);
        let rotation = f("rotation")[0] + tr_;
        let name = if w.name.is_empty() { crate::desk::windows::kind_name(w.kind).to_string() } else { w.name.clone() };
        let addr = format!("window:{}", w.id);
        let look = OscLook { off: off || w.disabled, ..self.look(s, &name, &addr, subject) };
        let key = format!("window.{}", w.id);
        // (of a photo: the mask, and which photo)
        let whose = match s.settle(Obj::Window(0, 0, w.id)) {
            o @ Obj::Window(..) => crate::photo_desk::of_step(s, &[o]).unwrap_or_else(|| name.clone()),
            _ => name.clone(),
        };
        let label = |id: &str| format!("{} · {whose}", sc.def(id).map_or("", param_name));
        let set = |ui: &mut Ui, s: &mut Session, phase: EditPhase, param: &str, values: Value| {
            // (of a mask of several photos the same piece of each)
            let all = match s.settle(Obj::Window(0, 0, w.id)) {
                Obj::Window(k, n, _) if s.seq().is_some_and(|q| q.album) => crate::photo_parts::pieces(s, k, n, w.id),
                _ => vec![addr.clone()],
            };
            s.set(ui, phase, &label(param), "param_set", json!({"targets": all, "values": values, "at": "playhead"}));
            if w.params.animated(param) && phase != EditPhase::Cancel {
                ui.set_hint(tr("viewer.hint_key").text);
            }
        };
        let back = |p: Vec2| vec2(p.x / size.x - tp[0], p.y / size.y - tp[1]);
        // the track of this frame instead of the window (the tracker's choice)
        let frame = subject && crate::desk::tracker::settings(ui).drag == 1 && matches!(w.kind, WindowType::Circle | WindowType::Linear | WindowType::Gradient);
        let correct = |ui: &mut Ui, s: &mut Session, phase: EditPhase, what: Value| {
            let mut a = json!({"op": "frame_mode", "target": addr, "at": "playhead"});
            if let (Some(a), Value::Object(w)) = (a.as_object_mut(), what) {
                a.extend(w)
            }
            s.set(ui, phase, &format!("{} · {name}", tr("desk.drag_frame").text), "motion_track", a);
            if phase != EditPhase::Cancel {
                ui.set_hint(tr("viewer.hint_key").text);
            }
        };
        // the copy of an ⌥-drag
        let duplicate = json!({"tool": "grade_node", "args": {"op": "window_duplicate", "window": addr}});
        let copy_label = format!("{} · {name}", ui.cmds.label("object.duplicate"));
        let moved = |x: Value| json!({"tool": "param_set", "args": {"targets": ["$0.window"], "values": x, "at": "playhead"}});
        let subject_now = |s: &mut Session, a: Option<String>| {
            if let Some(o) = a.and_then(|a| owner_of(&a)) {
                let o = s.settle(o);
                s.set_sub(o);
            }
        };
        match w.kind {
            WindowType::Circle | WindowType::Linear => {
                let shape = if w.kind == WindowType::Circle { BoxShape::Ellipse } else { BoxShape::Rect };
                let geom = BoxGeom { center, size: mul(vec2(h[0], h[1]), size) * (2.0 * ts), rotation, anchor: center, soft, ..Default::default() };
                let o = g.boxed(ui, &key, &geom, &BoxOpts::window(look, shape));
                self.behind(ui, s, &o, Obj::Window(0, 0, w.id), |p| (false, window_params(p)));
                if let Some(e) = &o.edit {
                    let v = &e.value;
                    match e.part {
                        OscPart::Body | OscPart::Anchor if frame && !e.copy => {
                            let p = if matches!(e.part, OscPart::Body) { v.center } else { v.anchor };
                            correct(ui, s, e.phase, json!({"center": pair(div(p, size), 5)}))
                        }
                        OscPart::Corner(_) | OscPart::Edge(_) | OscPart::Rim if frame => {
                            let n = div(v.size * 0.5, size);
                            let k = ((n.x / h[0].max(1e-6)) * (n.y / h[1].max(1e-6))).max(0.0).sqrt();
                            correct(ui, s, e.phase, json!({"factor": round(k.clamp(0.05, 20.0), 4)}))
                        }
                        OscPart::Rotate if frame => correct(ui, s, e.phase, json!({"angle": round(v.rotation - f("rotation")[0], 2)})),
                        OscPart::Body if e.copy => {
                            let a = self.copy(ui, s, e.phase, &copy_label, duplicate, moved(json!({"center": pair(back(v.center), 5)})));
                            subject_now(s, a)
                        }
                        OscPart::Body => set(ui, s, e.phase, "center", json!({"center": pair(back(v.center), 5)})),
                        OscPart::Anchor => set(ui, s, e.phase, "center", json!({"center": pair(back(v.anchor), 5)})),
                        OscPart::Corner(_) | OscPart::Edge(_) | OscPart::Rim => {
                            let n = div(v.size * (0.5 / ts), size);
                            set(ui, s, e.phase, "size", json!({"size": pair(vec2(n.x.clamp(1e-4, 8.0), n.y.clamp(1e-4, 8.0)), 5)}))
                        }
                        OscPart::Rotate => set(ui, s, e.phase, "rotation", json!({"rotation": round(v.rotation - tr_, 2)})),
                        OscPart::Softness(_) => set(ui, s, e.phase, "softness", json!({"softness": v.soft.map(|x| round(x.clamp(0.0, 4.0), 4))})),
                        _ => {}
                    }
                }
                o.busy
            }
            WindowType::Gradient => {
                let total = (soft[0] + soft[1]).max(1e-4);
                let geom = GradientGeom { center, rotation, soft: total * size.y };
                let o = g.gradient(ui, &key, &geom, &look);
                self.behind(ui, s, &o, Obj::Window(0, 0, w.id), |p| (false, window_params(p)));
                if let Some(e) = &o.edit {
                    let v = &e.value;
                    match e.part {
                        OscPart::Rotate if frame => correct(ui, s, e.phase, json!({"angle": round(v.rotation - f("rotation")[0], 2)})),
                        p if frame && !matches!(p, OscPart::Softness(_)) => correct(ui, s, e.phase, json!({"center": pair(div(v.center, size), 5)})),
                        OscPart::Rotate => set(ui, s, e.phase, "rotation", json!({"rotation": round(v.rotation - tr_, 2)})),
                        OscPart::Softness(_) => {
                            // both halves keep their share
                            let n = (v.soft / size.y).clamp(0.0, 8.0);
                            let k = soft[0] / total;
                            let x = [n * k, n * (1.0 - k), soft[2], soft[3]].map(|x| round(x.min(4.0), 5));
                            set(ui, s, e.phase, "softness", json!({"softness": x}))
                        }
                        _ => set(ui, s, e.phase, "center", json!({"center": pair(back(v.center), 5)})),
                    }
                }
                o.busy
            }
            WindowType::Polygon | WindowType::Bezier => {
                let bezier = w.kind == WindowType::Bezier;
                let now = w.points_at(t);
                let keyed = w.params.animated(pn_model::shapes::POINTS);
                let track = PathTrack::new(&now, bezier, size, vec2(tp[0], tp[1]), ts, tr_);
                let pts = path_points(&now, bezier, |p| track.forward(p));
                let a: Arc<str> = addr.clone().into();
                let key_of = |i: usize| Obj::Point(a.clone(), i as u32);
                let before: Vec<Obj> = s.sub.to_vec();
                let mut sel = std::mem::replace(&mut s.sub, Selection::with_kind(Obj::kind_key));
                // a distance in heights of the frame, whatever tracking has made of the shape
                let opts = PathOpts { soft: Some([soft[0] * size.y, soft[1] * size.y]), turns: true };
                let o = g.path_with(ui, &key, &pts, bezier, &mut sel, &key_of, &look, &opts);
                s.sub = sel;
                self.behind_parts(ui, s, (o.typed.filter(|p| matches!(p, OscPart::Softness(_))), o.dragged), Obj::Window(0, 0, w.id), |p| (false, window_params(p)));
                self.beside = o.beside.or(self.beside);
                // without points the shape itself is the subject again
                if subject && s.sub.is_empty() && !before.is_empty() {
                    let w = s.settle(Obj::Window(0, 0, w.id));
                    s.set_sub(w);
                }
                for x in &o.acts {
                    let (pts, phase, copy) = match x {
                        PathAct::Set { pts, phase } => (pts, *phase, false),
                        PathAct::Moved { pts, phase, copy } => (pts, *phase, *copy),
                        PathAct::Soft { soft: n, part, phase } => {
                            // the one that is drawn, the others as they were
                            let k = (*part == OscPart::Softness(5)) as usize;
                            let mut v = soft;
                            v[k] = round((n[k] / size.y).clamp(0.0, 4.0), 5);
                            set(ui, s, *phase, "softness", json!({"softness": v}));
                            continue;
                        }
                    };
                    let points: Vec<Value> = track.back(pts, bezier).into_iter().map(|p| json!([round(p[0], 5), round(p[1], 5)])).collect();
                    let l = format!("{} · {name}", tr("viewer.shape").text);
                    if copy {
                        let then = json!({"tool": "grade_node", "args": {"op": "window_set", "window": "$0.window", "points": points}});
                        let a = self.copy(ui, s, phase, &copy_label, duplicate.clone(), then);
                        subject_now(s, a);
                    } else {
                        let mut a = json!({"op": "window_set", "window": addr, "points": points});
                        if keyed {
                            a["at"] = json!("playhead")
                        }
                        s.set(ui, phase, &l, "grade_node", a);
                    }
                }
                o.busy
            }
            // the picture itself says where it is
            WindowType::Matte | WindowType::Unknown => false,
        }
    }
    /// The path that tracking wrote, and the points and boxes of the tracker.
    fn track(&mut self, ui: &mut Ui, s: &mut Session, g: &Gizmos, w: &Window, _t: Time) {
        let th = ui.theme;
        let sc = schemas::window();
        let size = g.map.size;
        if let Some(keys) = w.params.keys("track_pos").filter(|k| k.len() > 1) {
            let base = sc.find("center").map_or([0.5; 4], |i| w.params.get(sc, i, Time::ZERO));
            let pts: Vec<Vec2> = keys
                .iter()
                .map(|k| {
                    let p = sc.find("track_pos").map_or([0.0; 4], |i| w.params.get(sc, i, k.t));
                    g.map.to_screen(mul(vec2(base[0] + p[0], base[1] + p[1]), size))
                })
                .collect();
            ui.draw.push_clip(g.area);
            ui.draw.polyline(&pts, 2.5, th.osc_casing, false);
            ui.draw.polyline(&pts, 1.0, th.info, false);
            let step = (pts.len() / 240).max(1);
            for p in pts.iter().step_by(step) {
                ui.draw.circle(*p, 1.5, th.info);
            }
            ui.draw.pop_clip();
        }
        let dots = s.viewer.track.clone();
        ui.draw.push_clip(g.area);
        if dots.outline.len() > 2 {
            let pts: Vec<Vec2> = dots.outline.iter().map(|p| g.map.to_screen(mul(*p, size))).collect();
            ui.draw.polyline(&pts, 2.5, th.osc_casing, true);
            ui.draw.polyline(&pts, 1.0, th.info, true);
        }
        for (p, ok) in &dots.points {
            let c = g.map.to_screen(mul(*p, size));
            ui.draw.circle(c, 2.5, th.osc_casing);
            ui.draw.circle(c, 1.5, if *ok { th.info } else { th.err });
        }
        ui.draw.pop_clip();
        for (i, (c, inner, outer)) in dots.boxes.iter().enumerate() {
            let name = format!("{} {}", tr("viewer.track_point").text, i + 1);
            let geom = TrackGeom { center: mul(*c, size), inner: mul(*inner, size), outer: mul(*outer, size) };
            let look = self.look(s, &name, "", true);
            let o = g.track_point(ui, &format!("track.{i}"), &geom, &look);
            if let (Some(e), Some(b)) = (o.edit, s.viewer.track.boxes.get_mut(i)) {
                *b = (div(e.value.center, size), div(e.value.inner, size), div(e.value.outer, size));
            }
        }
    }
    // ---------------------------------------------------------------- effects
    fn fx(&mut self, ui: &mut Ui, s: &mut Session, q: &Sequence, g: &Gizmos, id: Id) -> bool {
        let Some(e) = find_fx(q, id).cloned() else { return false };
        let Some(sc) = schemas::video_fx(&e.kind) else { return false };
        let clip = q.video.iter().flat_map(|t| t.clips.iter()).find(|c| c.fx.iter().any(|x| x.id == id)).cloned();
        // of a track or of the timeline: in its time
        let (t, shut) = match clip {
            Some(c) if shown(s, &c) => (c.local_time(s.f.t), locked(s, c.id)),
            None if q.picture_fx().any(|x| x.id == id) => (s.f.t, q.video.iter().any(|t| t.locked && t.fx.iter().any(|x| x.id == id))),
            _ => return false,
        };
        let size = g.map.size;
        let addr = format!("fx:{id}");
        let name = schema_name(sc).to_string();
        let why = shut.then(|| tr("viewer.locked").text);
        let look = OscLook { off: !e.enabled, locked: why, ..self.look(s, &name, &addr, true) };
        let get = |p: &str| sc.find(p).map(|i| e.params.get(sc, i, t));
        let label = |p: &str| format!("{} · {name}", sc.def(p).map_or("", param_name));
        // where it works: its outlines, moved, enlarged and turned as a whole
        if !e.masks.is_empty() && self.fx_outline(ui, s, q, g, &e, t, &look) {
            return true;
        }
        if e.kind == "corner_pin" {
            let ids = ["top_left", "top_right", "bottom_right", "bottom_left"];
            let v = ids.map(|p| get(p).unwrap_or_default());
            let o = g.corner_pin(ui, "pin", &v.map(|p| mul(vec2(p[0], p[1]), size)), &look);
            if let Some(x) = &o.edit {
                let mut vals = serde_json::Map::new();
                for (i, p) in ids.iter().enumerate() {
                    vals.insert((*p).into(), pair(div(x.value[i], size), 5));
                }
                s.set(ui, x.phase, &name, "param_set", json!({"targets": [addr], "values": vals, "at": "playhead"}));
            }
            return o.busy;
        }
        // a shape: centre and size (and rotation)
        let shaped = sc.def("size").is_some_and(|d| d.ty == ParamType::Vec2) && sc.def("center").is_some_and(|d| d.ty == ParamType::Vec2);
        if let (true, Some(ce), Some(sz), Some(shape)) = (shaped, get("center"), get("size"), get("shape")) {
            let round_shape = shape[0] < 0.5;
            let rot = get("rotation").map_or(0.0, |r| r[0]);
            let geom = BoxGeom { center: mul(vec2(ce[0], ce[1]), size), size: mul(vec2(sz[0], sz[1]), size) * 2.0, rotation: rot, anchor: mul(vec2(ce[0], ce[1]), size), ..Default::default() };
            let o = g.boxed(ui, "shape", &geom, &BoxOpts { soft: Soft::None, ..BoxOpts::window(look, if round_shape { BoxShape::Ellipse } else { BoxShape::Rect }) });
            self.behind(ui, s, &o, Obj::Fx(0, id), |p| {
                (
                    false,
                    match p {
                        OscPart::Rotate => &["rotation"],
                        OscPart::Anchor | OscPart::Body => &["center"],
                        _ => &["size"],
                    },
                )
            });
            if let Some(x) = &o.edit {
                let v = &x.value;
                let (p, vals) = match x.part {
                    OscPart::Body => ("center", json!({"center": pair(div(v.center, size), 5)})),
                    OscPart::Anchor => ("center", json!({"center": pair(div(v.anchor, size), 5)})),
                    OscPart::Rotate => ("rotation", json!({"rotation": round(v.rotation, 2)})),
                    _ => ("size", json!({"size": pair(div(v.size * 0.5, size), 5)})),
                };
                s.set(ui, x.phase, &label(p), "param_set", json!({"targets": [addr], "values": vals, "at": "playhead"}));
            }
            return o.busy;
        }
        // everything else that is a place in the frame: a cross each
        let mut busy = false;
        // (a light that is off has none)
        let off = |id: &str| e.kind == "relight" && id.chars().last().is_some_and(|n| get(&format!("type{n}")).is_some_and(|v| v[0] < 0.5));
        for (i, d) in sc.defs.iter().enumerate().filter(|(_, d)| d.ty == ParamType::Vec2 && is_place(d) && !off(d.id)) {
            let v = e.params.get(sc, i, t);
            busy |= self.place(ui, s, g, &look, (i, d), vec2(v[0], v[1]), &addr, &label(d.id));
        }
        busy
    }
    /// The outlines of an effect, where they lie on the picture of its clip, with handles that move them, make them larger and turn them together.
    #[allow(clippy::too_many_arguments)]
    fn fx_outline(&mut self, ui: &mut Ui, s: &mut Session, q: &Sequence, g: &Gizmos, e: &Effect, t: Time, look: &OscLook) -> bool {
        let clip = q.video.iter().flat_map(|t| t.clips.iter()).find(|c| c.fx.iter().any(|x| x.id == e.id)).cloned();
        // of a track or of the timeline: on the frame
        let placed = clip.filter(|c| c.kind != ClipKind::Adjustment).map(|c| Placed::of(&s.f.p, q, &c, s.f.t)).unwrap_or_else(|| {
            let frame = vec2(q.width as f32, q.height as f32);
            Placed { frame, natural: frame, zoom: vec2(1.0, 1.0), rotation: 0.0, pos: vec2(0.0, 0.0), anchor: vec2(0.0, 0.0), turned: false }
        });
        let sc = schemas::window();
        let (d, k, turned) = (e.mask_params.value(sc, "track_pos", t), e.mask_params.float(sc, "track_scale", t).max(0.01), e.mask_params.float(sc, "track_rotation", t));
        // picture pixels from the middle of the picture, at 100 %
        let on: Vec<_> = e.masks.iter().filter(|m| !m.off).map(|m| m.at(t)).collect();
        let own = |p: [f32; 2]| mul(vec2(p[0] - 0.5, p[1] - 0.5), placed.natural);
        let all: Vec<Vec2> = on.iter().flatten().map(|p| own(p.p)).collect();
        let Some(first) = all.first().copied() else { return false };
        let mid = e.outlines_middle(t).map_or(first, |m| own(m));
        let there = |p: Vec2| mid + mul(vec2(d[0], d[1]), placed.natural) + turn(p - mid, turned) * k;
        let map = |p: Vec2| g.map.to_screen(placed.to_frame(there(p)));
        // the curves themselves, where their points have no handles (`fx_outlines`)
        for shape in on.iter().filter(|_| placed.turned) {
            let n = shape.len();
            let pts: Vec<Vec2> = (0..n)
                .flat_map(|i| {
                    let (a, b) = (&shape[i], &shape[(i + 1) % n]);
                    (0..16).map(move |j| {
                        let (x, y) = (j as f32 / 16.0, 1.0 - j as f32 / 16.0);
                        std::array::from_fn::<f32, 2, _>(|c| a.p[c] * y * y * y + 3.0 * a.h_out[c] * y * y * x + 3.0 * b.h_in[c] * y * x * x + b.p[c] * x * x * x)
                    })
                })
                .map(|p| map(own(p)))
                .collect();
            g.line(ui, &pts, true, look, false);
        }
        let (lo, hi) = all.iter().fold((first, first), |(a, b), p| (vec2(a.x.min(p.x), a.y.min(p.y)), vec2(b.x.max(p.x), b.y.max(p.y))));
        let center = placed.to_frame(there((lo + hi) * 0.5));
        let mut size = mul((hi - lo) * k, placed.scale());
        // a corner of the box that lies on a point of an outline goes out of its way
        let corners = [lo, vec2(hi.x, lo.y), hi, vec2(lo.x, hi.y)].map(|p| map(p));
        if all.iter().any(|p| corners.iter().any(|c| (*c - map(*p)).len() < 10.0)) {
            let away = 2.0 * 14.0 / (g.map.to_screen(center + vec2(1.0, 0.0)) - g.map.to_screen(center)).len().max(1e-3);
            size = size + vec2(away, away)
        }
        let geom = BoxGeom { center, size, rotation: placed.rotation + turned, anchor: center, ..Default::default() };
        let o = g.boxed(ui, &format!("fx.outline.{}", e.id), &geom, &BoxOpts { sides: false, anchor: false, line: false, body: placed.turned, soft: Soft::None, ..BoxOpts::window(look.clone(), BoxShape::Rect) });
        if let Some(x) = &o.edit {
            let v = &x.value;
            let moved = || {
                let by = placed.to_layer(v.center) - placed.to_layer(geom.center);
                let n = div(by, placed.natural);
                ("track_pos", json!({"track_pos": pair(vec2(d[0] + n.x, d[1] + n.y), 5)}))
            };
            let (param, vals) = match x.part {
                OscPart::Body | OscPart::Anchor => moved(),
                OscPart::Rotate => ("track_rotation", json!({"track_rotation": round(turned + v.rotation - geom.rotation, 2)})),
                _ => {
                    let r = div(v.size, vec2(geom.size.x.max(1e-3), geom.size.y.max(1e-3)));
                    let r = if (r.x - 1.0).abs() > (r.y - 1.0).abs() { r.x } else { r.y };
                    ("track_scale", json!({"track_scale": round((k * r).clamp(0.01, 100.0), 4)}))
                }
            };
            let label = format!("{} · {}", sc.def(param).map_or("", param_name), look.name);
            let mut a = json!({"op": "place", "target": format!("fx:{}", e.id), "values": vals});
            // what moves is keyed where the playhead stands
            if e.mask_params.animated(param) {
                (a["key"], a["at"]) = (json!(true), json!("playhead"))
            }
            s.set(ui, x.phase, &label, "mask", a);
        }
        o.busy
    }
    /// The way of a clip whose position is keyed: a line with a dot for every frame, the keys as handles, and at the playhead the arms of a key on a curve. The
    /// key that the playhead stands on has the clip's own handles.
    fn motion(&mut self, ui: &mut Ui, s: &mut Session, q: &Sequence, g: &Gizmos, id: Id) -> bool {
        let Some(c) = q.clip(id).cloned().filter(|c| shown(s, c) && c.video.animated("position")) else { return false };
        if locked(s, id) || s.toggles.compare || !s.overlays.controls {
            return false;
        }
        let sc = schemas::clip_video();
        let Some(pi) = sc.find("position") else { return false };
        let mid = g.map.size * 0.5;
        let of = |v: [f32; 4]| mid + vec2(v[0], v[1]);
        let fd = q.rate.frame_dur();
        let frames = (q.rate.to_frame_round(c.dur)).max(1);
        let step = (frames / 600).max(1);
        let pts: Vec<Vec2> = (0..=frames).step_by(step as usize).map(|n| g.map.to_screen(of(c.video.get(sc, pi, c.local_time((c.start + fd * n).min(c.end() - fd)))))).collect();
        let off = OscLook { off: !c.enabled, ..self.look(s, crate::objects::clip_name(&c), "", true) };
        ui.draw.push_clip(g.area);
        g.line(ui, &pts, false, &off, false);
        if frames <= 300 {
            let t = ui.theme;
            for p in &pts {
                ui.draw.circle(*p, 1.5, t.osc_line);
            }
        }
        ui.draw.pop_clip();
        let keys: Vec<Keyframe> = c.video.keys("position").map(|k| k.iter().filter(|k| !k.off).cloned().collect()).unwrap_or_default();
        let when = |k: &Keyframe| c.start + (k.t - c.key_origin);
        let inside = |k: &Keyframe| when(k) >= c.start && when(k) < c.end();
        let now = q.rate.snap_down(s.f.t);
        let here = |k: &Keyframe| (when(k) - now).abs() < fd;
        ui.node(pn_ui::core::Id::NONE, "motion", g.area, Role::Group, tr("viewer.motion").text, |n| {
            n.value(keys.iter().filter(|k| inside(k)).count().to_string());
        });
        let mut busy = false;
        let name = sc.def("position").map_or("", param_name);
        let label = format!("{name} · {}", crate::objects::clip_name(&c));
        let edit = |k: &Keyframe, what: Value| {
            let mut e = json!({"target": format!("clip:{id}"), "param": "position", "at": when(k).secs()});
            for (a, b) in what.as_object().into_iter().flatten() {
                e[a] = b.clone();
            }
            json!({"op": "edit", "edits": [e]})
        };
        // where the clip is now, its own handles are
        let pivot = g.map.to_screen(of(c.video.get(sc, pi, c.local_time(s.f.t))));
        for (i, k) in keys.iter().enumerate().filter(|(_, k)| inside(k) && !here(k)) {
            let at = of(k.v);
            if (g.map.to_screen(at) - pivot).len() < 14.0 {
                continue;
            }
            let hid = ui.make_id(("motion.key", i));
            let key = format!("motion.key.{i}");
            if let Some(n) = self.pulled(ui, s, g, hid, &key, tr("viewer.motion_key").text, HandleKind::Diamond, at, &label, &|n, from| {
                // (an axis that was not pulled stays what it is, also where it has no keyframe)
                let v = pair(n - mid, 2);
                let v = [(n.x, from.x), (n.y, from.y)].iter().enumerate().map(|(c, (n, from))| if (n - from).abs() < 1e-3 { Value::Null } else { v[c].clone() }).collect::<Vec<_>>();
                ("keyframe", edit(k, json!({"v": v})))
            }) {
                busy |= n.busy;
                if n.clicked {
                    s.place_playhead(when(k), false);
                }
            }
        }
        // the arms of the key under the playhead: what goes out of it, and what comes to it (which the one before has)
        if let Some(i) = keys.iter().position(|k| inside(k) && here(k)) {
            let arms = [(i, i, 0usize, "out"), (i.wrapping_sub(1), i, 1, "in")];
            for (n, (of_key, at_key, h, word)) in arms.into_iter().enumerate() {
                let Some(k) = keys.get(of_key).filter(|k| k.interp == Interp::Path && of_key + 1 < keys.len()) else { continue };
                let base = of(keys[at_key].v);
                let p = base + vec2(k.h[h][0], k.h[h][1]);
                ui.cased_line(&[g.map.to_screen(base), g.map.to_screen(p)], false, 1.0, ui.theme.osc_line, None);
                let hid = ui.make_id(("motion.arm", n));
                let key = format!("motion.{word}");
                if let Some(x) = self.pulled(ui, s, g, hid, &key, tr("viewer.motion_arm").text, HandleKind::Arm, p, &label, &|p, _| ("keyframe", edit(k, json!({"handles": {word: pair(p - base, 2)}})))) {
                    busy |= x.busy;
                }
            }
        }
        busy
    }
    /// A handle at a place of the frame that is pulled: what it runs for the place it comes to. None: nothing to pull.
    #[allow(clippy::too_many_arguments)]
    fn pulled(&mut self, ui: &mut Ui, s: &mut Session, g: &Gizmos, id: pn_ui::core::Id, key: &str, name: &str, kind: HandleKind, at: Vec2, label: &str, call: &dyn Fn(Vec2, Vec2) -> (&'static str, Value)) -> Option<Moved> {
        let live = self.moved.as_ref().is_some_and(|m| m.0 == id);
        let r = g.handle(ui, id, key, name, kind, g.map.to_screen(at), 0.0, live);
        if r.drag_started && r.button == MouseButton::Left {
            self.moved = Some((id, PointDrag { param: 0, start: at, travel: vec2(0.0, 0.0), began: false }));
        }
        if let Some((_, mut x)) = self.moved.filter(|m| m.0 == id) {
            if ui.input.take(Mods::NONE, Key::Escape) {
                self.moved = None;
                ui.release();
                if x.began {
                    let (tool, a) = call(x.start, x.start);
                    s.set(ui, EditPhase::Cancel, label, tool, a);
                }
            } else if !r.held {
                self.moved = None;
                if x.began {
                    let (tool, a) = call(at, x.start);
                    s.set(ui, EditPhase::End, label, tool, a);
                }
            } else if r.delta != vec2(0.0, 0.0) {
                let k = if grammar::careful(ui.input.mods) { grammar::FINE } else { 1.0 };
                x.travel = x.travel + if r.drag_started { r.total } else { r.delta } * k;
                let mut n = x.start + g.map.travel_whole(g.map.to_screen(x.start), x.travel);
                let look = self.look(s, name, "", true);
                n = n + g.settle(ui, id, &[n.x], &[n.y], &look);
                let phase = if x.began { EditPhase::Change } else { EditPhase::Begin };
                x.began = true;
                let (tool, a) = call(n, x.start);
                s.set(ui, phase, label, tool, a);
                let mid = g.map.size * 0.5;
                ui.drag_plate(&format!("{name}  {:.0}, {:.0}", n.x - mid.x, n.y - mid.y).replace('-', "−"), false);
                self.moved = Some((id, x));
            }
        }
        Some(Moved { busy: r.hovered || r.held, clicked: r.clicked })
    }
    /// One point of the frame as a cross.
    #[allow(clippy::too_many_arguments)]
    fn place(&mut self, ui: &mut Ui, s: &mut Session, g: &Gizmos, look: &OscLook, (i, d): (usize, &ParamDef), v: Vec2, addr: &str, label: &str) -> bool {
        let size = g.map.size;
        let id = ui.make_id(("place", d.id));
        let p = g.map.to_screen(mul(v, size));
        let live = self.point.is_some_and(|x| x.param == i);
        if look.locked.is_some() {
            return false;
        }
        let r = g.handle(ui, id, d.id, param_name(d), HandleKind::Cross, p, 0.0, live);
        if r.drag_started && r.button == MouseButton::Left {
            self.point = Some(PointDrag { param: i, start: v, travel: vec2(0.0, 0.0), began: false });
        }
        if let Some(mut x) = self.point.filter(|x| x.param == i) {
            let args = |v: Vec2| json!({"targets": [addr], "values": {d.id: pair(v, 5)}, "at": "playhead"});
            if ui.input.take(Mods::NONE, Key::Escape) {
                self.point = None;
                ui.release();
                if x.began {
                    s.set(ui, EditPhase::Cancel, label, "param_set", args(x.start));
                }
            } else if !r.held {
                self.point = None;
                if x.began {
                    s.set(ui, EditPhase::End, label, "param_set", args(v));
                }
            } else if r.delta != vec2(0.0, 0.0) {
                let k = if grammar::careful(ui.input.mods) { grammar::FINE } else { 1.0 };
                x.travel = x.travel + if r.drag_started { r.total } else { r.delta } * k;
                let t = g.map.travel(x.travel);
                let mut n = mul(x.start, size) + t;
                if grammar::stepped(ui.input.mods) {
                    let near = |v: f32, list: &[f32]| list.iter().copied().min_by(|a, b| (a - v).abs().total_cmp(&(b - v).abs())).unwrap_or(v);
                    n = vec2(near(n.x, &g.targets.xs), near(n.y, &g.targets.ys));
                } else {
                    n = n + g.settle(ui, id, &[n.x], &[n.y], look);
                }
                let phase = if x.began { EditPhase::Change } else { EditPhase::Begin };
                x.began = true;
                s.set(ui, phase, label, "param_set", args(div(n, size)));
                ui.drag_plate(&format!("{}  {:.0}, {:.0}", param_name(d), n.x, n.y).replace('-', "−"), false);
                self.point = Some(x);
            }
        }
        r.hovered || r.held
    }
}
/// Positions in the frame are Vec2 between 0 and 1 with their default inside.
fn is_place(d: &ParamDef) -> bool {
    d.unit.is_empty() && (-0.01..=1.01).contains(&d.smin) && d.smax <= 1.01 && (0.0..=1.0).contains(&d.def[0]) && (0.0..=1.0).contains(&d.def[1]) && !matches!(d.id, "size" | "scale" | "amount")
}
/// Parameters behind a handle of a window.
fn window_params(p: OscPart) -> &'static [&'static str] {
    match p {
        OscPart::Corner(_) | OscPart::Edge(_) | OscPart::Rim => &["size"],
        OscPart::Rotate => &["rotation"],
        OscPart::Softness(_) => &["softness"],
        _ => &["center"],
    }
}
/// What a window lies on.
struct Plane {
    /// What its numbers are shares of, in pixels.
    size: Vec2,
    /// From there to the frame, where that is a photo which does not fill it.
    photo: Option<Warp>,
    /// What tracking adds.
    tilt: Option<Warp>,
}
impl Plane {
    fn of(s: &Session, q: &Sequence, owner: Id, w: &Window, t: Time, frame: Vec2) -> Plane {
        use pn_commands::tools::photo_parts::{inverse, to_photo};
        let photo = || {
            let c = q.clip(owner).cloned().or_else(|| s.target_clip())?;
            Some(inverse(&to_photo(q, &c, s.f.p.media.get(&c.media)?)))
        };
        let photo = if w.on_picture > 0.0 { photo() } else { None };
        let size = photo.map_or(frame, |_| vec2(frame.y * w.on_picture, frame.y));
        // (a photo that fills the frame is the frame: there its lines are found)
        let whole = |m: &pn_color::Mat3| (0..9).all(|i| (m.0[i] / m.0[8] - pn_color::Mat3::ID.0[i]).abs() < 1e-6) && (size.x - frame.x).abs() < 0.5;
        Plane {
            size,
            photo: photo.filter(|m| !whole(m)).and_then(|m| on_pixels(m.0, size, frame)),
            tilt: pn_render::grade::tilt(w, t, size.x / size.y.max(1.0)).and_then(|m| on_pixels(m, size, size)),
        }
    }
}
/// A homography of places (0..1) as one of pixels: of what it comes from, and of what it goes to.
fn on_pixels(m: [f64; 9], from: Vec2, to: Vec2) -> Option<Warp> {
    let (w, h, x, y) = (from.x as f64, from.y as f64, to.x as f64, to.y as f64);
    Warp::new([m[0] * x / w, m[1] * x / h, m[2] * x, m[3] * y / w, m[4] * y / h, m[5] * y, m[6] / w, m[7] / h, m[8]])
}
/// Bounds of a window in frame pixels.
pub fn window_rect(s: &Session, q: &Sequence, owner: Id, w: &Window, t: Time) -> Option<Rect> {
    let frame = vec2(q.width as f32, q.height as f32);
    let on = Plane::of(s, q, owner, w, t, frame);
    let flat = flat_rect(w, t, on.size)?;
    let Some(m) = on.tilt.map(|t| on.photo.map_or(t, |p| t.then(&p))).or(on.photo) else { return Some(flat) };
    let map = PictureMap { warp: Some(m), ..PictureMap::new(rect(0.0, 0.0, frame.x, frame.y), frame) };
    let p = [vec2(flat.x, flat.y), vec2(flat.r(), flat.y), vec2(flat.r(), flat.b()), vec2(flat.x, flat.b())].map(|p| map.to_screen(p));
    let of = |f: fn(f32, f32) -> f32, v: [f32; 4]| v.into_iter().reduce(f).unwrap_or(0.0);
    let (x, y) = (p.map(|p| p.x), p.map(|p| p.y));
    let (x0, y0) = (of(f32::min, x), of(f32::min, y));
    Some(rect(x0, y0, of(f32::max, x) - x0, of(f32::max, y) - y0))
}
/// The same without what tilts it.
fn flat_rect(w: &Window, t: Time, size: Vec2) -> Option<Rect> {
    let sc = schemas::window();
    let f = |id: &str| sc.find(id).map_or([0.0; 4], |i| w.params.get(sc, i, t));
    let (c, h, tp, ts) = (f("center"), f("size"), f("track_pos"), f("track_scale")[0]);
    let mid = mul(vec2(c[0] + tp[0], c[1] + tp[1]), size);
    match w.kind {
        WindowType::Circle | WindowType::Linear => {
            let d = mul(vec2(h[0], h[1]), size) * ts;
            let (s, k) = f("rotation")[0].to_radians().sin_cos();
            let e = vec2((d.x * k).abs() + (d.y * s).abs(), (d.x * s).abs() + (d.y * k).abs());
            Some(rect(mid.x - e.x, mid.y - e.y, e.x * 2.0, e.y * 2.0))
        }
        WindowType::Gradient | WindowType::Matte | WindowType::Unknown => None,
        _ => {
            let p: Vec<Vec2> = w.points_at(t).iter().map(|p| mul(vec2(p[0] + tp[0], p[1] + tp[1]), size)).collect();
            let (x, y) = (p.iter().map(|p| p.x), p.iter().map(|p| p.y));
            let (x0, x1) = (x.clone().fold(f32::MAX, f32::min), x.fold(f32::MIN, f32::max));
            let (y0, y1) = (y.clone().fold(f32::MAX, f32::min), y.fold(f32::MIN, f32::max));
            (p.len() > 2).then(|| rect(x0, y0, x1 - x0, y1 - y0))
        }
    }
}
fn flip(c: &Clip, id: &str, t: Time) -> f32 {
    let s = schemas::clip_video();
    let on = s.find(id).is_some_and(|i| c.video.get(s, i, c.local_time(t))[0] > 0.5);
    if on { -1.0 } else { 1.0 }
}
/// Value of a title parameter before the drag (what the project says now has been changed by it).
fn param_at_start(s: &Session, c: &Clip, id: &str) -> Option<f32> {
    let base = s.app.engine.doc.gesture_base()?;
    let b = base.active().and_then(|q| q.clip(c.id)).cloned()?;
    let sc = schemas::title();
    sc.find(id).map(|i| b.gen_params.get(sc, i, b.local_time(s.f.t))[0])
}
/// Box of a title: its background, else its glyphs; the anchor is what the text is aligned to.
pub fn title_geom(p: &Placed, b: &TitleBounds) -> BoxGeom {
    // (a frame is what the text stands in, whatever of it there is)
    let r = b.frame.or(b.background).unwrap_or(b.ink);
    let r = if r.w < 1.0 || r.h < 1.0 { b.text.inset(-4.0) } else { r };
    let half = p.frame * 0.5;
    BoxGeom { center: p.to_frame(r.center() - half), size: mul(vec2(r.w, r.h), p.scale()), rotation: p.rotation, anchor: p.to_frame(b.anchor - half), ..Default::default() }
}
// ------------------------------------------------------------------ paths
/// The tracking transform of a path: about the shape's middle, in pixels.
struct PathTrack {
    size: Vec2,
    mid: Vec2,
    pos: Vec2,
    scale: f32,
    rot: f32,
}
impl PathTrack {
    fn new(points: &[[f32; 2]], bezier: bool, size: Vec2, pos: Vec2, scale: f32, rot: f32) -> PathTrack {
        let flat = if bezier { pn_render::grade::flatten_bezier(points) } else { points.to_vec() };
        let n = flat.len().max(1) as f32;
        let mid = flat.iter().fold(vec2(0.0, 0.0), |a, p| a + vec2(p[0], p[1])) * (1.0 / n);
        PathTrack { size, mid, pos, scale, rot }
    }
    /// Model point → frame pixels.
    fn forward(&self, p: [f32; 2]) -> Vec2 {
        if self.still() {
            return mul(vec2(p[0], p[1]), self.size);
        }
        let d = mul(vec2(p[0], p[1]) - self.mid, self.size);
        mul(self.mid + self.pos, self.size) + turn(d * self.scale, self.rot)
    }
    /// The shape that lies at these places of the frame. Tracking turns and scales a shape about its own middle, so one that is pulled moves that too: it is
    /// where the middle of the places is, without the way that tracking adds.
    fn back(&self, pts: &[PathPoint], bezier: bool) -> Vec<[f32; 2]> {
        let seen = path_middle(pts, bezier);
        let mid = seen - mul(self.pos, self.size);
        model_points(pts, bezier, |f| {
            let p = if self.still() { f } else { mid + turn(f - seen, -self.rot) * (1.0 / self.scale.max(1e-4)) };
            let p = div(p, self.size);
            [p.x, p.y]
        })
    }
    fn still(&self) -> bool {
        self.pos == vec2(0.0, 0.0) && self.scale == 1.0 && self.rot == 0.0
    }
}
fn path_points(points: &[[f32; 2]], bezier: bool, f: impl Fn([f32; 2]) -> Vec2) -> Vec<PathPoint> {
    if bezier {
        points.as_chunks::<3>().0.iter().map(|c| PathPoint { hin: f(c[0]), p: f(c[1]), hout: f(c[2]) }).collect()
    } else {
        points.iter().map(|p| PathPoint::corner(f(*p))).collect()
    }
}
fn model_points(pts: &[PathPoint], bezier: bool, f: impl Fn(Vec2) -> [f32; 2]) -> Vec<[f32; 2]> {
    if bezier { pts.iter().flat_map(|p| [f(p.hin), f(p.p), f(p.hout)]).collect() } else { pts.iter().map(|p| f(p.p)).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn seq() -> Sequence {
        Sequence { width: 1920, height: 1080, ..Default::default() }
    }
    #[test]
    fn the_outline_is_where_the_renderer_draws() {
        let (p, q) = (Project::default(), seq());
        let s = schemas::clip_video();
        let mut c = Clip { kind: ClipKind::Generator, dur: Time::SECOND, ..Default::default() };
        for (id, v) in [("position", [120.0, -40.0]), ("zoom", [0.5, 0.75]), ("anchor", [30.0, 60.0])] {
            c.video.set(s, id, [v[0], v[1], 0.0, 0.0], None).unwrap();
        }
        c.video.set_f(s, "rotation", 25.0).unwrap();
        for flips in [false, true] {
            c.video.set_f(s, "flip_h", flips as u8 as f32).unwrap();
            let a = Placed::of(&p, &q, &c, Time::ZERO);
            let g = pn_render::geometry(&c, Time::ZERO, 1920.0, 1080.0, &q, 1920, 1080);
            for (u, v) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.25, 0.6)] {
                let f = a.to_frame(vec2((u - 0.5) * 1920.0, (v - 0.5) * 1080.0));
                let w = g.inv.apply([f.x as f64, f.y as f64, 1.0]);
                assert!((w[0] / w[2] - u as f64).abs() < 1e-3 && (w[1] / w[2] - v as f64).abs() < 1e-3, "{u} {v}: {w:?}");
                let b = a.to_layer(f);
                assert!((b.x - (u - 0.5) * 1920.0).abs() < 0.1 && (b.y - (v - 0.5) * 1080.0).abs() < 0.1);
            }
        }
        // turned along its path as well
        c.video.set(s, "orient", [1.0, 0.0, 0.0, 0.0], None).unwrap();
        let before = Placed::of(&p, &q, &c, Time::ZERO).rotation;
        for (t, v) in [(0, [120.0, -40.0]), (1, [320.0, 260.0])] {
            c.video.add_key(s, "position", Keyframe { v: [v[0], v[1], 0.0, 0.0], ..Keyframe::new(Time::SECOND * t, 0.0) }).unwrap();
        }
        let t = Time::SECOND / 2;
        let a = Placed::of(&p, &q, &c, t);
        assert!((before - 25.0).abs() < 1e-3 && (a.rotation - 25.0 - 300f32.atan2(200.0).to_degrees()).abs() < 0.5, "{before} {}", a.rotation);
        let g = pn_render::geometry(&c, t, 1920.0, 1080.0, &q, 1920, 1080);
        let f = a.to_frame(vec2(0.3 * 1920.0, -0.2 * 1080.0));
        let w = g.inv.apply([f.x as f64, f.y as f64, 1.0]);
        assert!((w[0] / w[2] - 0.8).abs() < 1e-3 && (w[1] / w[2] - 0.3).abs() < 1e-3, "{w:?}");
    }
    #[test]
    fn tracked_paths_go_there_and_back() {
        let corners: Vec<[f32; 2]> = vec![[0.2, 0.2], [0.6, 0.25], [0.4, 0.7]];
        let curve: Vec<[f32; 2]> = vec![[0.18, 0.5], [0.2, 0.4], [0.24, 0.3], [0.5, 0.2], [0.6, 0.24], [0.7, 0.3], [0.5, 0.7], [0.4, 0.72], [0.3, 0.7]];
        let size = vec2(1920.0, 1080.0);
        for (pts, bezier) in [(corners, false), (curve, true)] {
            let t = PathTrack::new(&pts, bezier, size, vec2(0.1, -0.05), 1.3, 20.0);
            let seen = path_points(&pts, bezier, |p| t.forward(p));
            for (a, b) in pts.iter().zip(t.back(&seen, bezier)) {
                assert!((b[0] - a[0]).abs() < 1e-4 && (b[1] - a[1]).abs() < 1e-4, "{a:?} {b:?}");
            }
            // a point that is moved, the whole, the whole turned: it is seen where it was put
            let one: Vec<PathPoint> = seen.iter().enumerate().map(|(i, p)| if i == 1 { PathPoint { p: p.p + vec2(90.0, -40.0), hin: p.hin + vec2(90.0, -40.0), hout: p.hout + vec2(90.0, -40.0) } } else { *p }).collect();
            let all: Vec<PathPoint> = seen.iter().map(|p| PathPoint { p: turn(p.p, 33.0) + vec2(50.0, 9.0), hin: turn(p.hin, 33.0) + vec2(50.0, 9.0), hout: turn(p.hout, 33.0) + vec2(50.0, 9.0) }).collect();
            for want in [one, all] {
                let m = t.back(&want, bezier);
                let t = PathTrack::new(&m, bezier, size, vec2(0.1, -0.05), 1.3, 20.0);
                let got = path_points(&m, bezier, |p| t.forward(p));
                for (a, b) in want.iter().zip(&got) {
                    assert!([a.p - b.p, a.hin - b.hin, a.hout - b.hout].iter().all(|d| d.len() < 0.3) || !bezier && (a.p - b.p).len() < 0.3, "{bezier}: {a:?} {b:?}");
                }
            }
        }
    }
    #[test]
    fn curves_keep_their_arms() {
        let m: Vec<[f32; 2]> = (0..6).map(|i| [i as f32 * 0.1, 0.5 - i as f32 * 0.05]).collect();
        let pts = path_points(&m, true, |p| vec2(p[0] * 100.0, p[1] * 100.0));
        assert_eq!(pts.len(), 2);
        let back = model_points(&pts, true, |v| [v.x / 100.0, v.y / 100.0]);
        assert!(m.iter().zip(&back).all(|(a, b)| (a[0] - b[0]).abs() < 1e-5 && (a[1] - b[1]).abs() < 1e-5));
    }
}
