//! The HDR zones as a map (C-27): what each zone reaches over the brightness of the picture, in stops around mid grey. Limits and falloff are
//! dragged where they are.
use super::primary::ZONES;
use super::source::NodeInput;
use super::{component, show_acts};
use crate::params::Params;
use pn_ui::core::value::DragSpec;
use pn_ui::prelude::*;

pub const SIZE: Vec2 = Vec2 { x: 520.0, y: 220.0 };
/// Stops at the left and right edge.
pub const SPAN: [f32; 2] = [-8.0, 8.0];
fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// Signed stops as words: a real minus, no sign on zero.
fn stops(s: f32, decimals: usize) -> String {
    let t = pn_ui::num!("{:.decimals$}", s.abs());
    if t.trim_matches(['0', '.', ',']).is_empty() {
        "0".into()
    } else if s < 0.0 {
        format!("\u{2212}{t}")
    } else {
        format!("+{t}")
    }
}
/// Weight of a zone at a brightness, as the shader computes it.
pub fn weight(zone: usize, limit: f32, falloff: f32, stops: f32) -> f32 {
    let f = falloff.max(0.05);
    let w = smooth(limit - f, limit + f, stops);
    if zone < 3 { 1.0 - w } else { w }
}
pub fn map(ui: &mut Ui, p: &mut Params, area: Rect, input: Option<&NodeInput>) {
    let t = ui.theme;
    let mut r = area;
    let foot = r.cut_b(dim::ROW);
    r.cut_b(4.0);
    let axis = r.cut_b(14.0);
    let names = r.cut_t(16.0);
    let plot = ui.draw.snap_rect(r);
    ui.draw.rect(plot, t.bg_well);
    let hair = ui.draw.hair();
    let x = |s: f32| plot.x + (s - SPAN[0]) / (SPAN[1] - SPAN[0]) * plot.w;
    for s in (SPAN[0] as i32..=SPAN[1] as i32).step_by(2) {
        let px = ui.draw.snap(x(s as f32));
        ui.draw.rect(rect(px, plot.y, hair, plot.h), if s == 0 { t.grat_1 } else { t.grat_2 });
        ui.draw.text_in(rect(px - 16.0, axis.y, 32.0, axis.h), &stops(s as f32, 0), N10, t.text_3, Align::Center);
    }
    if let Some(n) = input {
        let h = &n.hist.stops;
        let w = plot.w / h.len() as f32;
        for (i, v) in h.iter().enumerate().filter(|x| *x.1 > 0.0) {
            let k = v * (plot.h - 4.0);
            ui.draw.rect(rect(plot.x + i as f32 * w, plot.b() - k, w + 0.3, k), t.bg_on);
        }
    }
    let (r1, r2) = (p.v("hdr_ranges"), p.v("hdr_ranges2"));
    let limit = |z: usize| if z < 3 { r1[z] } else { r2[z - 3] };
    let fall = r1[3];
    // zones that share every tone between them
    let shared = (p.v("hdr_space")[0] > 0.5).then(|| pn_render::zones::Shared::new(r1, r2));
    // the zone whose limit is held or under the pointer
    let live = (0..6).find(|z| {
        let px = x(limit(*z));
        ui.over(rect(px - 6.0, plot.y, 12.0, plot.h))
    });
    ui.draw.push_clip(plot);
    for z in 0..6 {
        let ink = if live == Some(z) { t.accent } else { t.text_3 };
        let n = (plot.w / 3.0) as usize;
        let pts: Vec<Vec2> = (0..=n)
            .map(|i| {
                let k = i as f32 / n as f32;
                let s = SPAN[0] + k * (SPAN[1] - SPAN[0]);
                vec2(plot.x + k * plot.w, plot.b() - 2.0 - shared.as_ref().map_or_else(|| weight(z, limit(z), fall, s), |x| x.weights(s)[z]) * (plot.h - 6.0) * (1.0 - 0.08 * (z % 3) as f32))
            })
            .collect();
        ui.draw.polyline(&pts, 1.0, ink, false);
    }
    ui.draw.pop_clip();
    // limits: dark zones hang from the top, light ones stand on the bottom
    for (z, (zone, lim, comp, _)) in ZONES.iter().enumerate() {
        let s = limit(z);
        let px = ui.draw.snap(x(s));
        let hit = rect(px - 6.0, plot.y, 12.0, plot.h).clamp_into(&rect(area.x, plot.y, area.w, plot.h));
        let name = p.desc_of(zone).map(|d| d.name.to_string()).unwrap_or_default();
        let Some(i) = p.index(lim) else { continue };
        let full = p.value(i).v;
        let mut acts = vec![];
        ui.scope(("limit", z), |ui| {
            show_acts(ui, p, lim, Some(&name), |ui, d, v| {
                ui.param_frame(hit, d, v, |ui, c| {
                    let id = ui.id_of("handle");
                    let o = ui.interact(hit, id, Sense::CLICK | Sense::DRAG | Sense::VALUE).cursor(ui, Cursor::ResizeH);
                    c.take(ui, &o);
                    c.part_keys(ui, &o, *comp);
                    let span = SPAN[1] - SPAN[0];
                    let land = move |u: f32| ((u * span) * 2.0).round() / 2.0 / span;
                    let spec = DragSpec { per_pt: 1.0 / plot.w.max(1.0), vertical: false, lo: 0.0, hi: 1.0, capture: false, land: &land, step_speed: 1.0 };
                    if let Some((u, phase)) = ui.unit_drag(&o, (s - SPAN[0]) / span, &spec) {
                        let n = ((SPAN[0] + u * span) * 100.0).round() / 100.0;
                        acts.push((n, phase));
                    }
                    let drag = ui.value_dragging(&o);
                    let ink = if drag { t.accent } else if o.hovered { t.text_1 } else { t.text_2 };
                    ui.draw.rect(rect(px, plot.y, 1.0, plot.h), ink.fade(0.6));
                    let y = if z < 3 { plot.y + 2.0 } else { plot.b() - 2.0 };
                    ui.draw.slit(vec2(px + 0.5, if z < 3 { y + 8.0 } else { y - 8.0 }), 5.0, 16.0, ink, Some((ui.draw.hair(), t.bg_app)));
                    if drag {
                        ui.drag_plate(&format!("{name}  {}", stops(s, 2)), false);
                    }
                    ui.node(id, "handle", hit, Role::Slider, &name, |n| {
                        n.value(stops(s, 2));
                    });
                })
            });
        });
        for (n, phase) in acts {
            let mut v = full;
            v[*comp] = n;
            p.push(lim, ParamAct::Set { v, comps: 1 << comp, delta: None, phase });
        }
        let w = ui.draw.text.width(&name, T10).ceil();
        let nx = if z < 3 { px - w - 3.0 } else { px + 3.0 };
        ui.draw.text_in(rect(nx.clamp(area.x, area.r() - w), names.y, w + 1.0, names.h), &name, T10, if z < 3 { t.text_3 } else { t.text_2 }, Align::Left);
    }
    let mut foot = foot;
    let space = foot.cut_r((foot.w * 0.5).floor());
    super::show(ui, p, space, "hdr_space", ParamLook::Row, None);
    component(ui, p, foot, "hdr_ranges", &[3], tr("desk.falloff").text, Some((0.05, 3.0)), ParamLook::Row);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zones_reach_their_side() {
        assert!(weight(0, -4.0, 0.5, -6.0) > 0.99 && weight(0, -4.0, 0.5, -3.0) < 0.01);
        assert!(weight(5, 4.0, 0.5, 6.0) > 0.99 && weight(5, 4.0, 0.5, 3.0) < 0.01);
        assert!((weight(2, 1.0, 1.0, 1.0) - 0.5).abs() < 1e-6);
        assert_eq!((stops(-8.0, 0), stops(0.0, 0), stops(2.0, 0)), ("\u{2212}8".into(), "0".into(), "+2".to_string()));
    }
}
