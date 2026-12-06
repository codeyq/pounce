//! The handles of curves in rows of 40 points and more (6.14, G-12): a selected keyframe whose segment is a curve shows both arms of it, as in the graph of
//! the Keyframes panel, and they are pulled here as there, with the same command.
use super::Timeline;
use super::geom::Geom;
use super::keyrows::{KeyRows, Row, TALL, comps_of, segs_in};
use super::keyrows_input::{hit, row_rect, value_y};
use super::keyrows_value::{one_line, range};
use super::prelude::*;
use serde_json::{Value, json};

/// Both arms of a segment: time (as parts of it) and value (as parts of it, or in the unit of the parameter).
#[derive(Copy, Clone, Default, PartialEq)]
struct Arms {
    ease: [f32; 4],
    h: [f32; 2],
}
struct Segment {
    target: String,
    param: &'static str,
    at: Time,
    free: bool,
    name: String,
    /// Where its keyframes stand on the screen, and points of height for one of the unit.
    from: Vec2,
    to: Vec2,
    per: f32,
    arms: Arms,
    node: String,
    /// Handles are steps of the number that commands speak (G-52a).
    said: pn_model::spoken::Spoken,
}
impl Segment {
    fn place(&self, s: usize) -> Vec2 {
        let x = self.from.x + (self.to.x - self.from.x) * self.arms.ease[s * 2];
        let y = if self.free {
            let base = if s == 0 { self.from.y } else { self.to.y };
            base - self.arms.h[s] * self.per
        } else {
            self.from.y + (self.to.y - self.from.y) * self.arms.ease[s * 2 + 1]
        };
        vec2(x, y)
    }
    fn args(&self, a: Arms) -> Value {
        let num = pn_model::params::num;
        let mut e = json!({"target": self.target, "param": self.param, "at": self.at.secs(), "ease": a.ease.map(num)});
        if self.free {
            let step = |h: f32| num(self.said.step_shown(h as f64) as f32);
            e["handles"] = json!({"out": step(a.h[0]), "in": step(a.h[1])})
        }
        json!({"op": "edit", "edits": [e]})
    }
    fn moved(&self, a: Arms, s: usize, d: Vec2) -> Arms {
        let mut n = a;
        n.ease[s * 2] = (n.ease[s * 2] + d.x / (self.to.x - self.from.x).max(1.0)).clamp(0.0, 1.0);
        if self.free {
            n.h[s] -= d.y / self.per.max(1e-6);
        } else if (self.to.y - self.from.y).abs() > 1.0 {
            n.ease[s * 2 + 1] = (n.ease[s * 2 + 1] + d.y / (self.to.y - self.from.y)).clamp(-2.0, 3.0);
        }
        n
    }
}
impl Timeline {
    pub(super) fn key_arms(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, keys: &mut KeyRows) {
        if s.sub.lead.as_ref().or(s.sub.iter().last()).is_none_or(|o| o.kind() != Kind::Key) {
            return;
        }
        let (t0, t1) = g.ax.visible();
        for l in g.lanes.iter().filter(|l| l.drawer.h >= TALL && !l.track.locked) {
            let area = l.drawer.intersect(&g.part(l.kind));
            let Some(tr) = keys.rows(l.id).filter(|_| area.h > 8.0) else { continue };
            let mut list: Vec<Segment> = vec![];
            for row in &tr.rows {
                let (Row::Param { id, segs, .. }, r) = (&row.2, row_rect(l, row)) else { continue };
                let d = keys.info(*id).def();
                if r.h < TALL || r.b() < area.y || r.y > area.b() || d.ty.discrete() {
                    continue;
                }
                for sg in segs_in(segs, t0, t1) {
                    let a = sg.anim();
                    let rg = range(keys, sg, d, r);
                    for (i, k) in a.keys.iter().enumerate() {
                        let Some(n) = a.keys.get(i + 1) else { break };
                        let free = k.interp == Interp::Spline;
                        // (values of several components that go together have one curve in time, and arms of their own in value)
                        let drawn = matches!(k.interp, Interp::Bezier) && one_line(sg, d) || free && comps_of(d) == 1;
                        if !drawn || !sg.at(k).1 || !s.sub.contains(&sg.obj(k.t)) {
                            continue;
                        }
                        let at = |k: &Keyframe| vec2(g.ax.xf(g.ax.frames(sg.zero() + k.t)), value_y(r, rg, k.v[0]));
                        let per = (r.h - 16.0) / (rg.1 - rg.0).max(1e-9);
                        list.push(Segment {
                            target: a.target.clone(),
                            param: d.id,
                            at: sg.zero() + k.t,
                            free,
                            name: crate::params::title_of(&a.addr, s.seq().map(|q| &**q)),
                            from: at(k),
                            to: at(n),
                            per,
                            arms: Arms { ease: k.ease, h: [k.h[0][0], k.h[1][0]] },
                            node: format!("keyrows.{}@{}", a.addr, g.ax.rate.to_frame_round(sg.zero() + k.t)),
                            said: pn_model::spoken::of_def(d),
                        })
                    }
                }
            }
            ui.draw.push_clip(area);
            for x in &list {
                for side in 0..2usize {
                    self.arm(ui, s, g, keys, l, x, side)
                }
            }
            ui.draw.pop_clip();
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn arm(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, keys: &KeyRows, l: &super::geom::Lane, x: &Segment, side: usize) {
        type Start = (Arms, bool);
        let t = ui.theme;
        let hair = ui.draw.hair();
        let p = x.place(side);
        ui.draw.line_butt(if side == 0 { x.from } else { x.to }, p, hair, t.text_3);
        let id = ui.make_id((&x.node, side));
        let area = rect(p.x - 8.0, p.y - 8.0, 16.0, 16.0);
        ui.node(id, format!("{}.{}{side}", x.node, if x.free { "handle" } else { "ease" }), area, Role::Key, tr("ui.arm").text, |n| {
            n.min_hit = 14.0;
        });
        // a keyframe beside it goes before it
        if ui.active() != id && hit(keys, g, l, ui.input.mouse).is_some() {
            ui.draw.circle(p, 3.0, t.text_2);
            return;
        }
        let o = ui.interact(area, id, Sense::CLICK | Sense::DRAG);
        if o.drag_started && o.button == MouseButton::Left {
            *ui.state::<Start>(id) = (x.arms, false);
        }
        if o.dragging || o.drag_ended {
            let (start, began) = *ui.state::<Start>(id);
            let fine = if grammar::careful(ui.input.mods) { grammar::FINE } else { 1.0 };
            let n = x.moved(x.arms, side, vec2(o.delta.x * fine, o.delta.y * fine));
            let label = format!("{} · {}", tr("keys.ease"), x.name);
            if ui.input.take(Mods::NONE, Key::Escape) {
                ui.release();
                if began {
                    let _ = s.drag(EditPhase::Cancel, &label, "keyframe", x.args(start));
                }
            } else if o.drag_ended {
                if began {
                    let _ = s.drag(EditPhase::End, &label, "keyframe", x.args(x.arms));
                }
            } else if n != x.arms {
                let phase = if began { EditPhase::Change } else { EditPhase::Begin };
                if s.drag(phase, &label, "keyframe", x.args(n)).is_ok() {
                    ui.state::<Start>(id).1 = true;
                }
            }
            ui.cursor(Cursor::Grabbing);
        } else if o.hovered {
            ui.set_hint(tr("ui.arm").text);
        }
        ui.draw.circle(p, if o.hovered { 4.0 } else { 3.0 }, if o.dragging { t.accent } else { t.text_2 });
    }
}
