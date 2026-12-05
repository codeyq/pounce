//! The overlay of an OpenFX plug-in when its effect is the subject: what the plug-in draws (`openfx op=overlay`) over the picture, and the pen
//! in the picture given to it (`openfx op=pen`): what it sets is set in the project, one step of undo for a stroke. The window asks on other threads and goes
//! on: a plug-in may take seconds for a picture, or hang.
use super::{Controls, layer_at};
use crate::bg::Bg;
use crate::session::Session;
use parking_lot::Mutex;
use pn_base::{Id, Result, sys};
use pn_model::Sequence;
use pn_model::plug::Kind;
use pn_ui::prelude::*;
use pn_ui::widgets::osc::Gizmos;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::sync::Arc;

/// Who has the pen that is down.
#[derive(Copy, Clone, Default, PartialEq)]
enum Pen {
    #[default]
    Nobody,
    /// The plug-in was asked whether it wants it; the press was here, and may be over.
    Asked(Vec2, bool),
    Plugin,
}
/// What the pen did and the plug-in has not heard of yet, and what it answered last.
#[derive(Default)]
struct Told {
    queue: VecDeque<Value>,
    runs: bool,
    /// The press was the plug-in's.
    taken: Option<bool>,
    prims: Option<Vec<Value>>,
}
#[derive(Default)]
pub(super) struct Drawn {
    /// What was drawn, for an effect at a revision and a moment.
    made: Option<Bg<Id, Arc<Vec<Value>>>>,
    /// What it drew in answer to the pen: shown until what is drawn for that revision is there.
    own: Option<Vec<Value>>,
    pen: Pen,
    /// Where the plug-in was told last that it is.
    at: Vec2,
    told: Arc<Mutex<Told>>,
}
type Ask = Arc<dyn Fn(Value) -> Result<Value> + Send + Sync>;
/// Asks the command, on any thread, for the project that the window shows.
fn asking(s: &Session) -> Ask {
    let (app, here) = (s.app.clone(), s.app.here());
    Arc::new(move |a| {
        let c = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
        app.for_project(&here, || app.call(&c, "openfx", a)).map(|o| o.json)
    })
}
/// What the plug-in draws now. One that is making a picture is asked again.
fn drawn(ask: &Ask, a: &Value) -> Result<Arc<Vec<Value>>> {
    loop {
        let o = ask(a.clone())?;
        if o["busy"] != true {
            return Ok(Arc::new(o["prims"].as_array().cloned().unwrap_or_default()));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}
impl Told {
    /// Tells the plug-in, in order, away from the window. Of several moves the last one counts.
    fn say(me: &Arc<Mutex<Told>>, a: Value, ask: Ask, wake: Waker) {
        let mut t = me.lock();
        if a["phase"] == "move" && t.queue.back().is_some_and(|l| l["phase"] == "move") {
            t.queue.pop_back();
        }
        if a["phase"] == "down" {
            (t.taken, t.prims) = (None, None)
        }
        t.queue.push_back(a);
        if std::mem::replace(&mut t.runs, true) {
            return;
        }
        let me = me.clone();
        sys::spawn("pounce.ofx-pen", sys::Qos::UserInteractive, move || {
            loop {
                let (next, taken) = {
                    let mut t = me.lock();
                    let next = t.queue.pop_front();
                    t.runs = next.is_some();
                    (next, t.taken)
                };
                let Some(a) = next else { break };
                let down = a["phase"] == "down";
                // (a press that it did not take is none of its strokes)
                if !down && taken != Some(true) {
                    continue;
                }
                let r = ask(a);
                let mut t = me.lock();
                match r {
                    Ok(o) => {
                        if down {
                            t.taken = Some(o["taken"] == true)
                        }
                        t.prims = o["prims"].as_array().cloned()
                    }
                    Err(e) => {
                        pn_base::logw!("openfx", "the pen: {e:#}");
                        t.taken = Some(false)
                    }
                }
                drop(t);
                wake.wake()
            }
        });
    }
}
fn points(p: &Value) -> Vec<Vec2> {
    p["points"].as_array().map(|l| l.iter().filter_map(|q| Some(vec2(q[0].as_f64()? as f32, q[1].as_f64()? as f32))).collect()).unwrap_or_default()
}
/// Draws what the plug-in drew, in its colours and widths, over the picture. Each is a node of the tree where it lies (`ofx.<n>`).
fn draw(ui: &mut Ui, g: &Gizmos, prims: &[Value]) {
    for (n, p) in prims.iter().enumerate() {
        let c = p["colour"].as_array().map(|c| [0, 1, 2, 3].map(|i| c.get(i).and_then(Value::as_f64).unwrap_or(1.0) as f32)).unwrap_or([1.0; 4]);
        let colour = Color::new(c[0], c[1], c[2], c[3]);
        let w = p["width"].as_f64().unwrap_or(1.0).clamp(0.5, 8.0) as f32;
        let pts: Vec<Vec2> = points(p).into_iter().map(|q| g.map.to_screen(q)).collect();
        if let Some(first) = pts.first() {
            let (lo, hi) = pts.iter().fold((*first, *first), |(a, b), q| (vec2(a.x.min(q.x), a.y.min(q.y)), vec2(b.x.max(q.x), b.y.max(q.y))));
            let what = p["text"].as_str().filter(|t| !t.is_empty()).or(p["kind"].as_str()).unwrap_or("").to_string();
            ui.node(pn_ui::core::Id::NONE, &format!("ofx.{n}"), Rect::from_points(lo, hi), Role::Group, &what, |_| {});
        }
        match p["kind"].as_str().unwrap_or("") {
            "lines" => pts.chunks_exact(2).for_each(|l| ui.draw.line(l[0], l[1], w, colour)),
            "strip" => ui.draw.polyline(&pts, w, colour, false),
            "loop" | "polygon" => ui.draw.polyline(&pts, w, colour, true),
            "rectangle" if pts.len() == 2 => {
                let (a, b) = (pts[0], pts[1]);
                ui.draw.polyline(&[a, vec2(b.x, a.y), b, vec2(a.x, b.y)], w, colour, true)
            }
            "ellipse" if pts.len() == 2 => {
                let (m, r) = ((pts[0] + pts[1]) * 0.5, (pts[1] - pts[0]) * 0.5);
                let ring: Vec<Vec2> = (0..48).map(|i| i as f32 * std::f32::consts::TAU / 48.0).map(|a| vec2(m.x + r.x * a.cos(), m.y + r.y * a.sin())).collect();
                ui.draw.polyline(&ring, w, colour, true)
            }
            "text" if !pts.is_empty() => {
                ui.draw.text(pts[0].x, pts[0].y, p["text"].as_str().unwrap_or(""), T10, colour);
            }
            _ => {}
        }
    }
}
impl Controls {
    /// The overlay of effect `id` when it is of an OpenFX plug-in that draws one. True while the pen is the plug-in's.
    pub(super) fn ofx(&mut self, ui: &mut Ui, s: &mut Session, q: &Sequence, g: &Gizmos, id: Id) -> bool {
        use pn_media::ofx::Overlay;
        let Some(e) = crate::objects::find_fx(q, id) else { return false };
        if !e.kind.starts_with(pn_model::plugins::OFX) || !e.enabled {
            return false;
        }
        let seen = pn_media::ofx::seen(&e.kind, Kind::Effect);
        if seen.not.is_some() || seen.plugin.is_none_or(|p| p.overlay != Overlay::Draws) {
            return false;
        }
        let (addr, ask) = (format!("fx:{id}"), asking(s));
        let pixel = 1.0 / g.map.scale().x.max(1e-3) as f64;
        let stamp = [s.app.engine.doc.revision(), s.f.t.0 as u64].iter().fold(pixel.to_bits(), |h, x| pn_base::hash64(&x.to_le_bytes(), h));
        let a = json!({"op": "overlay", "fx": addr, "pixel": pixel});
        let made = self.ofx.made.get_or_insert_with(|| Bg::new("pounce.ofx-overlay", 1, 4));
        let (prims, now) = made.get(&id, stamp, &ui.waker(), {
            let ask = ask.clone();
            move || drawn(&ask, &a)
        });
        let answer = {
            let mut t = self.ofx.told.lock();
            (t.taken, t.prims.take())
        };
        if answer.1.is_some() {
            self.ofx.own = answer.1
        } else if now && self.ofx.pen == Pen::Nobody {
            self.ofx.own = None
        }
        match &self.ofx.own {
            Some(own) => draw(ui, g, own),
            None => draw(ui, g, prims.as_deref().map_or(&[], |p| p)),
        }
        let m = ui.input.mouse;
        let at = g.map.to_picture(m);
        let say = |phase: &str| Told::say(&self.ofx.told, json!({"op": "pen", "fx": addr, "phase": phase, "xy": [at.x, at.y], "pixel": pixel}), ask.clone(), ui.waker());
        let down = ui.input.any_down();
        match self.ofx.pen {
            Pen::Nobody => {
                let pressed = g.map.rect.contains(m) && ui.input.pressed.is_some_and(|b| b.0 == MouseButton::Left);
                if pressed {
                    say("down");
                    (self.ofx.pen, self.ofx.at) = (Pen::Asked(at, false), at)
                }
                pressed
            }
            // a press that it does not want is one in the picture, like any other
            Pen::Asked(from, over) if answer.0 == Some(false) => {
                self.ofx.pen = Pen::Nobody;
                if over {
                    self.pressed = layer_at(s, q, from)
                }
                false
            }
            held => {
                let over = matches!(held, Pen::Asked(_, true));
                if !over && (!down || at != self.ofx.at) {
                    say(if down { "move" } else { "up" });
                    self.ofx.at = at
                }
                let over = over || !down;
                self.ofx.pen = match held {
                    // (let go before it answered: the answer says what the press was)
                    Pen::Asked(from, _) if answer.0.is_none() => Pen::Asked(from, over),
                    _ if over => Pen::Nobody,
                    _ => Pen::Plugin,
                };
                true
            }
        }
    }
}
