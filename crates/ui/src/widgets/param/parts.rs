//! Parts of the parameter component for layouts of their own (mixer strips, graph readouts): call them inside `Ui::param_frame`, which gives
//! them the behaviour every parameter shares (subject, ⌥-drag, menu, verbs). They report through the context like the built-in looks.
use super::super::*;
use super::desc::*;
use super::number::NumCfg;
use super::row::emit;
use crate::core::value::{FADER_MIN, Scale};
use crate::render::Align;
use crate::text::Font;
use pn_base::Rect;

impl Ui {
    /// Fader (C-37): slot, ticks, cap. The bottom of the fader law is silence, stored as the lowest allowed value. It has no name beside it: a double-click puts
    /// it back, its number is typed (`ParamCtx::take_part`).
    pub fn param_fader(&mut self, r: Rect, d: &ParamDesc, v: &ParamVal, c: &mut ParamCtx) -> Response {
        let id = self.id_of("slider");
        let mut e = self.fader(id, r, v.v[0], &NumCfg::of(d, v));
        if d.scale == Scale::Fader && e.phase.is_some() && e.v <= FADER_MIN + 0.05 {
            e.v = d.min;
        }
        c.take_part(self, &e.resp);
        self.editor_node(id, d, v, &e, Role::Fader);
        emit(&mut c.acts, d, v, &e, 0);
        e.resp
    }
    /// Knob without label and number: as the fader, a double-click puts it back.
    pub fn param_knob(&mut self, r: Rect, d: &ParamDesc, v: &ParamVal, c: &mut ParamCtx) -> Response {
        let id = self.id_of("slider");
        let e = self.knob(id, r, v.v[0], &NumCfg::of(d, v));
        c.take_part(self, &e.resp);
        self.editor_node(id, d, v, &e, Role::Knob);
        emit(&mut c.acts, d, v, &e, 0);
        e.resp
    }
    /// The number of a scalar parameter: scrub, a click or Enter types.
    pub fn param_number(&mut self, r: Rect, d: &ParamDesc, v: &ParamVal, c: &mut ParamCtx, font: Font, align: Align) -> Response {
        let id = self.id_of("value");
        let n = self.number(id, r, v.v[0], &NumCfg { font, align, ..NumCfg::of(d, v) });
        c.take_number(self, &n, id, 0);
        self.number_node(id, d, v, &n, 0);
        self.emit_number(&mut c.acts, d, v, &n, id, 0);
        n.resp
    }
    /// Keyframe diamond alone.
    pub fn param_key(&mut self, r: Rect, v: &ParamVal, c: &mut ParamCtx) {
        self.key_cluster(r, v, true, &mut c.acts);
    }
    /// Dot that says the value differs from its default; a click resets.
    pub fn param_modified(&mut self, r: Rect, d: &ParamDesc, v: &ParamVal, c: &mut ParamCtx) {
        self.modified_dot(r, d, v, &mut c.acts);
    }
}
