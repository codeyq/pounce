//! Color swatch and picker popover (C-26). Colors are parameters: use `ParamDesc::color`.
use super::typed::Typed;
use super::*;
use crate::color::Color;
use crate::core::value::quantize;
use crate::core::{EditPhase, Key, Mods, PopupOpts, RectExt, Sense, Side, Ticket};
use crate::i18n::{pick, tr};
use crate::render::{Align, Shader};
use crate::theme::*;
use pn_base::{Rect, Vec2, rect, vec2};
use std::sync::{Arc, OnceLock};

const FIELD: &str = r#"
struct U { float h; float mode; float2 _p; };
fragment half4 picker_fs(UiV v [[stage_in]], constant U& u [[buffer(0)]], constant UiFrame& f [[buffer(1)]]) {
    float3 c = u.mode < 0.5 ? ui_hsv(u.h, v.uv.x, 1.0 - v.uv.y) : ui_hsv(v.uv.y, 1.0, 1.0);
    return ui_out(v, ui_color(c, f), 1.0);
}"#;
pub(super) fn field_shader() -> &'static Arc<Shader> {
    static S: OnceLock<Arc<Shader>> = OnceLock::new();
    S.get_or_init(|| Shader::new("picker_fs", FIELD))
}
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct FieldU {
    h: f32,
    mode: f32,
    pad: [f32; 2],
}
#[derive(Default)]
struct PickState {
    hsv: [f32; 3],
    rgb: Color,
    ticket: Option<Ticket<Option<Color>>>,
    live: bool,
    start: Color,
}

impl Ui {
    /// Paint a swatch: color, alpha checker in the right half, hairline.
    pub fn paint_swatch(&mut self, r: Rect, c: Color, hovered: bool, open: bool) {
        let t = self.theme;
        if c.a < 1.0 {
            self.draw.push_clip_rounded(r, R3);
            self.draw.checker(rect(r.cx(), r.y, r.w * 0.5, r.h), 0.0, 4.0, t.checker_0, t.checker_1);
            self.draw.rect(rect(r.cx(), r.y, r.w * 0.5, r.h), c);
            self.draw.rect(rect(r.x, r.y, r.w * 0.5, r.h), c.alpha(1.0));
            self.draw.pop_clip();
        } else {
            self.draw.rrect(r, R3, c);
        }
        let h = self.draw.hair();
        self.draw.stroke(r, R3, h, t.swatch_edge);
        if open {
            self.draw.stroke(r.inset(-2.0), R3 + 2.0, 1.0, t.accent);
        } else if hovered {
            self.draw.stroke(r.inset(-1.0), R3 + 1.0, 1.0, t.line_strong);
        }
    }
    /// Swatch with a picker popover; `def` is the colour that its numbers go back to.
    /// The response tells the parameter row about presses; a click opens the picker, as one on a number opens it for typing.
    pub(crate) fn swatch_edit(&mut self, key: &str, name: &str, r: Rect, c: Color, def: Color, mixed: bool) -> (Response, Option<(Color, EditPhase)>) {
        let t = self.theme;
        let id = self.make_id(key);
        let hit = r.centered(r.w.max(20.0), r.h.max(20.0));
        let o = self.interact(hit, id, Sense::PART | Sense::DRAG);
        let pid = id.child("picker");
        if o.clicked && o.clicks < 2 {
            self.toggle_popup(pid, id);
        }
        let open = self.popup_open(pid);
        self.paint_swatch(r, if o.unavailable { c.mix(t.bg_panel, 0.5) } else { c }, o.hovered, open);
        if mixed {
            self.draw.line(vec2(r.x + 2.0, r.b() - 2.0), vec2(r.r() - 2.0, r.y + 2.0), 1.5, t.text_1);
        }
        let hex = c.to_hex();
        self.tooltip(&o, name, None, Some(&hex));
        self.node(id, key, r, Role::Color, name, |n| {
            n.value(hex).hit(hit).flag(Flags::EXPANDED, open).flag(Flags::MIXED, mixed);
            n.reset = true;
        });
        let mut out = None;
        let po = PopupOpts::new(r, 264.0).side(Side::Below).align(1.0);
        self.popup(pid, &po, |ui| out = ui.color_picker(c, def));
        (o, out)
    }
    /// Hex field of a color.
    pub(crate) fn hex_edit(&mut self, key: &str, name: &str, r: Rect, c: Color, mixed: bool) -> Option<Color> {
        let t = self.theme;
        let id = self.make_id(key);
        #[derive(Default)]
        struct H(Typed);
        let mut st = self.remove_state::<H>(id).unwrap_or_default().0;
        let rest = || if mixed { String::new() } else { c.to_hex() };
        let o = EditOpts {
            font: N11,
            color: if self.is_enabled() { t.text_1 } else { t.text_4 },
            align: Align::Right,
            placeholder: if mixed { "—" } else { "" },
            ..Default::default()
        };
        let inner = r.inset2(6.0, 0.0);
        let mut out = None;
        let resp = if self.typed_open(id, &mut st) {
            if !st.live {
                st.begin(rest());
            }
            let (resp, e) = self.typed_box(id, r, inner, &mut st, &o);
            let text = st.text.trim().to_string();
            if e.commit && !e.cancel && !text.is_empty() && text != rest() {
                match Color::parse_hex(&text) {
                    Some(n) => out = Some(n).filter(|n| *n != c),
                    None => self.typed_refuse(id, &mut st, &e, tr("ui.hex_form").text.into()),
                }
            }
            resp
        } else {
            if self.over_free(r) && self.is_enabled() {
                let hair = self.draw.hair();
                self.draw.boxed(r, &crate::render::BoxStyle::new(t.bg_well).radius(R3).border(hair, t.line_firm));
            }
            self.edit_box(id, inner, r, &mut rest(), &o).0
        };
        self.typed_end(id, r, name, &mut st);
        *self.state::<H>(id) = H(st);
        let hex = c.to_hex();
        self.node(id, key, resp.rect, Role::Field, name, |n| {
            n.value(if mixed { "—".into() } else { hex });
        });
        out
    }
    /// Contents of the picker. A click on one of its numbers types it, a double-click puts it back as it is in `def` (G-31).
    pub fn color_picker(&mut self, c: Color, def: Color) -> Option<(Color, EditPhase)> {
        let t = self.theme;
        let id = self.make_id("picker");
        self.push_scope("picker");
        let mut st = self.remove_state::<PickState>(id).unwrap_or_default();
        if st.rgb.alpha(1.0) != c.alpha(1.0) {
            let h = c.to_hsv();
            st.hsv = [if h[1] > 1e-4 && h[2] > 1e-4 { h[0] } else { st.hsv[0] }, if h[2] > 1e-4 { h[1] } else { st.hsv[1] }, h[2]];
            st.rgb = c;
        }
        let mut out: Option<(Color, EditPhase)> = None;
        let put = |st: &mut PickState, a: f32| {
            let k = Color::from_hsv(st.hsv[0], st.hsv[1], st.hsv[2]).alpha(a);
            st.rgb = k;
            k
        };
        self.gap(8.0);
        let top = self.alloc_fill(160.0);
        let f = rect(top.x, top.y, top.w - 20.0, top.h);
        let hs = rect(top.r() - 12.0, top.y, 12.0, top.h);
        // Saturation / brightness.
        let fid = self.make_id("field");
        let fo = self.interact(f, fid, Sense::CLICK | Sense::DRAG | Sense::VALUE);
        // by keys its brightness (its saturation is the number below)
        let up = self.nudged(fid) * 0.01;
        if up != 0.0 {
            st.hsv[2] = (st.hsv[2] + up).clamp(0.0, 1.0);
            out = Some((put(&mut st, c.a), EditPhase::Once));
        }
        if let Some((uv, ph)) = self.direct_drag(&fo, f, &mut st, c, |s| vec2(s.hsv[1], 1.0 - s.hsv[2])) {
            st.hsv[1] = uv.x;
            st.hsv[2] = 1.0 - uv.y;
            out = Some((if ph == EditPhase::Cancel { st.start } else { put(&mut st, c.a) }, ph));
        }
        self.draw.shader(f, R2, field_shader(), &FieldU { h: st.hsv[0], mode: 0.0, pad: [0.0; 2] }, &[]);
        let p = vec2(f.x + st.hsv[1] * f.w, f.y + (1.0 - st.hsv[2]) * f.h);
        self.draw.push_clip(f.inset(-6.0));
        self.draw.ring(p, 6.0, 3.5, t.osc_casing);
        self.draw.ring(p, 6.0, 1.5, t.osc_line);
        self.draw.pop_clip();
        let (sn, vn) = (format!("{:.0} %", st.hsv[1] * 100.0), format!("{:.0} %", st.hsv[2] * 100.0));
        self.node(fid, "field", f, Role::Wheel, pick("Saturation and brightness", "饱和度与明度"), |n| {
            n.value(format!("{sn}  {vn}"));
            n.reset = true;
        });
        // Hue.
        let hid = self.make_id("hue");
        let ho = self.interact(hs.inset2(-4.0, 0.0), hid, Sense::CLICK | Sense::DRAG | Sense::VALUE);
        let up = self.nudged(hid) / 360.0;
        if up != 0.0 {
            st.hsv[0] = (st.hsv[0] + up).rem_euclid(1.0).min(0.9999);
            out = Some((put(&mut st, c.a), EditPhase::Once));
        }
        if let Some((uv, ph)) = self.direct_drag(&ho, hs, &mut st, c, |s| vec2(0.5, s.hsv[0])) {
            st.hsv[0] = uv.y.min(0.9999);
            out = Some((if ph == EditPhase::Cancel { st.start } else { put(&mut st, c.a) }, ph));
        }
        self.draw.shader(hs, R2, field_shader(), &FieldU { h: 0.0, mode: 1.0, pad: [0.0; 2] }, &[]);
        self.strip_handle(hs, st.hsv[0], true);
        self.node(hid, "hue", hs, Role::Slider, tr("ui.hue").text, |n| {
            n.value(format!("{:.0}°", st.hsv[0] * 360.0)).hit(hs.inset2(-4.0, 0.0));
            n.reset = true;
        });
        // Alpha.
        let ar = self.alloc_fill(12.0);
        let aid = self.make_id("alpha");
        let ao = self.interact(ar.inset2(0.0, -4.0), aid, Sense::CLICK | Sense::DRAG | Sense::VALUE);
        let up = self.nudged(aid) * 0.01;
        if up != 0.0 {
            let n = c.alpha((c.a + up).clamp(0.0, 1.0));
            st.rgb = n;
            out = Some((n, EditPhase::Once));
        }
        if let Some((uv, ph)) = self.direct_drag(&ao, ar, &mut st, c, |s| vec2(s.rgb.a, 0.5)) {
            let n = c.alpha(uv.x);
            st.rgb = n;
            out = Some((if ph == EditPhase::Cancel { st.start } else { n }, ph));
        }
        self.draw.checker(ar, R2, 4.0, t.checker_0, t.checker_1);
        self.draw.rrect(ar, R2, crate::render::Fill::horizontal(c.alpha(0.0), c.alpha(1.0)));
        self.strip_handle(ar, c.a, false);
        self.node(aid, "alpha", ar, Role::Slider, tr("ui.alpha").text, |n| {
            n.value(format!("{:.0} %", c.a * 100.0)).hit(ar.inset2(0.0, -4.0));
            n.reset = true;
        });
        // Numbers: sRGB 0..255 and HSV.
        const BYTE: ParamDesc = ParamDesc::float("c", "").range(0.0, 255.0).decimals(0);
        const PCT: ParamDesc = ParamDesc::float("c", "").range(0.0, 100.0).decimals(0);
        const DEG: ParamDesc = ParamDesc::float("c", "").range(0.0, 360.0).decimals(0);
        self.gap(4.0);
        let row = self.alloc_fill(20.0);
        let cs = row.cols_n(4, 4.0);
        let v = [c.r * 255.0, c.g * 255.0, c.b * 255.0, c.a * 100.0];
        for (i, n) in ["R", "G", "B", "A"].iter().enumerate() {
            let nid = self.make_id(*n);
            let o = self.number(
                nid,
                cs[i],
                v[i],
                &NumCfg { prefix: n, boxed: true, def: v[i], lit: true, ..NumCfg::new(if i < 3 { &BYTE } else { &PCT }) },
            );
            self.node(nid, *n, cs[i], Role::Number, n, |x| {
                x.value(format!("{:.0}", v[i]));
                x.reset = true;
            });
            if o.back {
                let mut k = c.to_array();
                k[i] = def.to_array()[i];
                match k == c.to_array() {
                    true => self.say_at_default(),
                    false => out = Some((Color::from_array(k), EditPhase::Once)),
                }
            } else if o.resp.clicked && o.resp.clicks < 2 && !self.is_editing(nid) {
                self.open_number_clicked(nid)
            }
            if let Some(ph) = o.phase {
                let mut k = c.to_array();
                k[i] = quantize(o.v / if i < 3 { 255.0 } else { 100.0 }, 4);
                out = Some((Color::from_array(k), ph));
            }
        }
        let row = self.alloc_fill(20.0);
        let cs = row.cols_n(4, 4.0);
        let v = [st.hsv[0] * 360.0, st.hsv[1] * 100.0, st.hsv[2] * 100.0];
        for (i, n) in ["H", "S", "V"].iter().enumerate() {
            let nid = self.make_id(*n);
            let o = self.number(
                nid,
                cs[i],
                v[i],
                &NumCfg { prefix: n, boxed: true, def: v[i], lit: true, ..NumCfg::new(if i == 0 { &DEG } else { &PCT }) },
            );
            self.node(nid, *n, cs[i], Role::Number, n, |x| {
                x.value(format!("{:.0}", v[i]));
                x.reset = true;
            });
            if o.back {
                let was = st.hsv[i];
                st.hsv[i] = def.to_hsv()[i];
                match st.hsv[i] == was {
                    true => self.say_at_default(),
                    false => out = Some((put(&mut st, c.a), EditPhase::Once)),
                }
            } else if o.resp.clicked && o.resp.clicks < 2 && !self.is_editing(nid) {
                self.open_number_clicked(nid)
            }
            if let Some(ph) = o.phase {
                st.hsv[i] = o.v / if i == 0 { 360.0 } else { 100.0 };
                out = Some((put(&mut st, c.a), ph));
            }
        }
        if let Some(n) = self.hex_edit("hex", tr("ui.hex").text, cs[3], c, false) {
            out = Some((n, EditPhase::Once));
        }
        // Eyedropper and swatches.
        self.gap(8.0);
        let row = self.alloc_fill(22.0);
        let e = IconButton::new("eyedropper", Caption::keyed("eyedropper", tr("ui.eyedropper").text))
            .at(rect(row.x, row.y, 22.0, 22.0))
            .show(self);
        if e.clicked {
            st.ticket = Some(self.plat.pick_color());
        }
        if let Some(k) = st.ticket.as_ref().and_then(|t| t.poll()) {
            st.ticket = None;
            if let Some(k) = k {
                out = Some((k.alpha(c.a), EditPhase::Once));
            }
        }
        self.draw.rrect(rect(row.x + 30.0, row.y, row.w - 30.0, 22.0), R3, c);
        self.gap(4.0);
        if let Some(k) = self.swatch_rows("labels", &LABELS.map(|l| (l.chip(self.theme), pick(l.en, l.zh).to_string()))) {
            out = Some((k.alpha(c.a), EditPhase::Once));
        }
        let recent: Vec<Color> = self.persist.get("color.recent").unwrap_or("").split(' ').filter_map(Color::parse_hex).collect();
        if !recent.is_empty() {
            let items: Vec<(Color, String)> = recent.iter().map(|k| (*k, k.to_hex())).collect();
            if let Some(k) = self.swatch_rows("recent", &items) {
                out = Some((k.alpha(c.a), EditPhase::Once));
            }
        }
        if let Some((k, ph)) = out {
            if ph.finishes() && ph != EditPhase::Cancel {
                let hex = k.alpha(1.0).to_hex();
                let mut l: Vec<String> = recent.iter().map(|x| x.to_hex()).filter(|x| *x != hex).collect();
                l.insert(0, hex);
                l.truncate(16);
                self.persist.set("color.recent", l.join(" "));
            }
        }
        *self.state::<PickState>(id) = st;
        self.pop_scope();
        out
    }
    fn swatch_rows(&mut self, key: &str, items: &[(Color, String)]) -> Option<Color> {
        let mut out = None;
        self.push_scope(key);
        for (n, chunk) in items.chunks(8).enumerate() {
            let row = self.alloc_fill(20.0);
            for (i, (c, name)) in chunk.iter().enumerate() {
                let r = rect(row.x + i as f32 * ((row.w - 20.0) / 7.0), row.y, 20.0, 20.0);
                let r = self.draw.snap_rect(r);
                let id = self.make_id((n, i));
                let o = self.press_row("swatches", r, id);
                self.paint_swatch(r, *c, o.hovered, false);
                self.tooltip(&o, name, None, None);
                self.node(id, (n, i), r, Role::Button, name, |_| {});
                if o.clicked {
                    out = Some(*c);
                }
            }
        }
        self.pop_scope();
        out
    }
    fn strip_handle(&mut self, r: Rect, u: f32, vertical: bool) {
        let t = self.theme;
        let h = if vertical {
            rect(r.x - 2.0, r.y + u * r.h - 2.5, r.w + 4.0, 5.0)
        } else {
            rect(r.x + u * r.w - 2.5, r.y - 2.0, 5.0, r.h + 4.0)
        };
        self.draw.boxed(h, &crate::render::BoxStyle::new(Color::CLEAR).radius(R2).border(1.5, t.osc_line));
        let hair = self.draw.hair();
        self.draw.stroke(h.inset(-hair), R2, hair, t.osc_casing);
    }
    /// Pointer picks a position in a picture-like field (0..1). ⇧ moves finely from where it is.
    fn direct_drag(
        &mut self,
        o: &Response,
        r: Rect,
        st: &mut PickState,
        cur: Color,
        at: impl Fn(&PickState) -> Vec2,
    ) -> Option<(Vec2, EditPhase)> {
        let uv = |p: Vec2| vec2(((p.x - r.x) / r.w).clamp(0.0, 1.0), ((p.y - r.y) / r.h).clamp(0.0, 1.0));
        if o.pressed {
            st.start = cur;
            st.live = true;
            return Some((uv(self.input.mouse), EditPhase::Begin));
        }
        if !st.live || !(o.held || o.released) {
            return None;
        }
        if self.input.take(Mods::NONE, Key::Escape) {
            st.live = false;
            self.release();
            let s = st.start.to_hsv();
            st.hsv = s;
            st.rgb = st.start;
            return Some((at(st), EditPhase::Cancel));
        }
        if o.released {
            st.live = false;
            return Some((at(st), EditPhase::End));
        }
        if o.dragging && self.input.delta != vec2(0.0, 0.0) {
            let p = if self.input.mods.shift() {
                let a = at(st);
                vec2((a.x + self.input.delta.x / r.w * 0.1).clamp(0.0, 1.0), (a.y + self.input.delta.y / r.h * 0.1).clamp(0.0, 1.0))
            } else {
                uv(self.input.mouse)
            };
            return Some((p, EditPhase::Change));
        }
        None
    }
}
