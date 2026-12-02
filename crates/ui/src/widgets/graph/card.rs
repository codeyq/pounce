//! Node cards.
use super::*;

impl NodeGraph<'_> {
    pub(super) fn card<K: Clone + Eq + Hash + 'static>(&self, ui: &mut Ui, area: Rect, v: &View, n: &GraphNode<K>, out: &ItemOut) {
        let t = ui.theme;
        let k = v.zx as f32;
        let s = n.size();
        let p = v.to_screen(area, (n.pos.x as f64, n.pos.y as f64));
        let r = ui.draw.snap_rect(rect(p.x, p.y, s.x * k, s.y * k));
        let dim = n.off || n.silenced;
        let pill = matches!(n.kind, CardKind::Source | CardKind::Output);
        let radius = if pill { r.h * 0.5 } else { R4 * k.max(0.75) };
        let hair = ui.draw.hair();
        let fill = if out.resp.hovered { t.bg_hover } else { t.bg_raised };
        ui.draw.boxed(r, &BoxStyle::new(fill).radius(radius).border(hair, t.line_firm));
        // Words stay readable at every zoom.
        let font = |f: Font| Font { size: (((f.size * k) * 2.0).round() * 0.5).max(10.0), ..f };
        let z = |x: f32| x * k;
        let detail = k >= 0.6;
        let name = match n.kind {
            CardKind::Source => tr("ui.source").text,
            CardKind::Output => tr("ui.graph_output").text,
            _ => n.label,
        };
        let ink = if dim { t.text_4 } else { t.text_1 };
        if pill {
            let f = font(T10);
            let room = r.w - 6.0;
            let short = if matches!(n.kind, CardKind::Source) { tr("ui.source_short").text } else { tr("ui.output_short").text };
            let text = if ui.draw.text.width(name, f) <= room { name } else { short };
            ui.draw.text_in(r, text, f, ink, Align::Center);
        } else if let (CardKind::Full { thumb: Some(tex), .. }, true) = (n.kind, (0.45..0.6).contains(&k)) {
            // Small cards are their picture, with the number as a plate and the name below.
            let p = r.inset(2.0);
            let tint = Color::white(if dim { 0.4 } else { 1.0 });
            let fit = p.centered(p.w, p.w * 9.0 / 16.0);
            ui.draw.push_clip_rounded(r, radius);
            ui.draw.rect(p, t.bg_well);
            ui.draw.image(fit, tex, &ImageOpts { opaque: true, grey: dim, tint, ..Default::default() });
            ui.draw.pop_clip();
            let plate = rect(r.x + 2.0, r.y + 2.0, 16.0, 13.0);
            ui.draw.rrect(plate, R2, if out.selected { t.sel_fill } else { Color::BLACK.fade(0.6) });
            ui.draw.text_in(plate, n.number, N10, if out.selected { t.text_inv } else { ink }, Align::Center);
            if n.off {
                ui.draw.line_butt(vec2(p.x, p.b()), vec2(p.r(), p.y), hair, t.text_4);
            }
            if !n.label.is_empty() {
                let under = rect(r.x - 8.0, r.b() + 1.0, r.w + 16.0, 13.0);
                ui.draw.text_elided(under, n.label, font(T10), if dim { t.text_4 } else { t.text_2 }, Align::Center, Elide::End);
            }
        } else if let (CardKind::Mixer { icon, .. }, false) = (n.kind, detail) {
            ui.draw.icon(r, icon, 14.0, ink);
        } else if k < 0.45 {
            ui.draw.text_in(r, n.number, N13, ink, Align::Center);
        } else {
            self.face(ui, r, n, out, dim, detail, &font, &z);
        }
        if let Some(c) = n.color {
            // along the left edge, as on clips
            let w = (3.0 * k).max(2.0);
            ui.draw.push_clip_rounded(r, radius);
            ui.draw.rect(rect(r.x, r.y, w, r.h), if dim { c.alpha(0.4) } else { c });
            ui.draw.pop_clip();
        }
        self.marks(ui, r, n, k);
        // Outline states.
        if n.error.is_some() {
            ui.draw.stroke(r, radius, 1.5, t.err);
        } else if out.lit {
            ui.draw.stroke(r.inset(-0.5), radius + 0.5, 1.5, t.sel_edge);
        } else if n.holds_subject {
            ui.draw.stroke(r, radius, hair, t.sel_edge);
        }
        if let Some(e) = n.error {
            ui.tooltip(&out.resp, name_of(n), None, Some(e));
        }
        let label = format!("{} {}", n.number, name_of(n)).trim().to_string();
        let seg = seg_of(n, 0);
        ui.node(out.resp.id, seg.as_str(), r, Role::Node, &label, |x| {
            x.addr = n.addr.into();
            x.reset = true;
            x.flag(Flags::SELECTED, out.selected).flag(Flags::OFF, n.off).flag(Flags::HOVERED, out.resp.hovered);
            if let Some(e) = n.error {
                x.value(e);
            }
        });
    }
    #[allow(clippy::too_many_arguments)]
    fn face<K>(
        &self,
        ui: &mut Ui,
        r: Rect,
        n: &GraphNode<K>,
        out: &ItemOut,
        dim: bool,
        detail: bool,
        font: &dyn Fn(Font) -> Font,
        z: &dyn Fn(f32) -> f32,
    ) {
        let t = ui.theme;
        let hair = ui.draw.hair();
        let ink = if dim { t.text_4 } else { t.text_1 };
        match n.kind {
            CardKind::Full { thumb, glyphs } => {
                let head = rect(r.x, r.y, r.w, z(18.0));
                if out.selected {
                    ui.draw.rrect(head, Radii::top(R4), t.sel_fill);
                }
                let (num, lab) = if out.selected { (t.text_inv, t.text_inv) } else { (if dim { t.text_4 } else { t.text_3 }, ink) };
                ui.draw.text_in(rect(head.x + z(6.0), head.y, z(20.0), head.h), n.number, font(N10), num, Align::Left);
                if detail && !n.label.is_empty() {
                    // centred on the card, or behind the number where that is not free
                    let nw = ui.draw.text.width(n.number, font(N10)).ceil();
                    let marks = [n.error.is_some(), n.locked, n.solo, n.off].iter().filter(|x| **x).count() as f32;
                    let from = head.x + z(6.0) + nw + 3.0;
                    let to = head.r() - z(4.0) - marks * (10.0 * (z(1.0)).max(0.7) + z(2.0));
                    let w = ui.draw.text.width(n.label, font(T10)).ceil();
                    let mut c = head.centered(w.min(head.w), head.h);
                    if c.x < from || c.r() > to {
                        c = rect(from, head.y, (to - from).max(0.0), head.h);
                    }
                    ui.draw.text_elided(c, n.label, font(T10), lab, Align::Left, Elide::End);
                    if c.w < w {
                        ui.tooltip(&out.resp, n.label, None, None);
                    }
                }
                let tr = rect(r.x + z(4.0), r.y + z(18.0), z(96.0), z(54.0));
                match thumb {
                    Some(tex) => ui.draw.image(
                        tr,
                        tex,
                        &ImageOpts {
                            radius: R2,
                            opaque: true,
                            grey: dim,
                            tint: Color::white(if dim { 0.4 } else { 1.0 }),
                            ..Default::default()
                        },
                    ),
                    None => {
                        // being made: black would read as a black picture
                        ui.draw.rrect(tr, R2, t.bg_well);
                        ui.draw.icon(tr, "node", z(20.0), t.text_4);
                    }
                }
                if n.off {
                    ui.draw.line_butt(vec2(tr.x, tr.b()), vec2(tr.r(), tr.y), hair, t.text_4);
                }
                if detail {
                    // between the two key ports
                    let mut x = r.x + z(8.5);
                    for (g, accent) in glyphs.iter().take(8) {
                        let c = if dim {
                            t.text_4
                        } else if *accent {
                            t.accent
                        } else {
                            t.text_3
                        };
                        ui.draw.icon(rect(x, r.y + z(75.0), z(10.0), z(10.0)), g, z(10.0), c);
                        x += z(11.25);
                    }
                }
            }
            CardKind::Mixer { icon, inputs, .. } => {
                ui.draw.icon(rect(r.x + z(16.0), r.y + z(4.0), z(24.0), z(16.0)), icon, z(16.0), ink);
                if detail {
                    for i in 0..inputs {
                        ui.draw.text_in(
                            rect(r.x + z(9.0), r.y + z(24.0 + 18.0 * i as f32), z(14.0), z(18.0)),
                            &(i + 1).to_string(),
                            font(N10),
                            t.text_3,
                            Align::Left,
                        );
                    }
                }
            }
            CardKind::Splitter | CardKind::Combiner => {
                let split = matches!(n.kind, CardKind::Splitter);
                let icon = rect(r.x + z(16.0), r.y + z(4.0), z(24.0), z(16.0));
                ui.draw.icon(icon, if split { "node_splitter" } else { "node_combiner" }, z(16.0), ink);
                if detail {
                    for (i, l) in ["R", "G", "B"].iter().enumerate() {
                        let y = r.y + z(24.0 + 18.0 * i as f32);
                        let lr = if split { rect(r.r() - z(20.0), y, z(12.0), z(18.0)) } else { rect(r.x + z(9.0), y, z(12.0), z(18.0)) };
                        ui.draw.text_in(
                            lr,
                            l,
                            font(N10),
                            if dim { t.text_4 } else { [t.ch_r, t.ch_g, t.ch_b][i] },
                            if split { Align::Right } else { Align::Left },
                        );
                    }
                }
            }
            CardKind::Transform { text } => {
                let mut b = r.inset2(z(8.0), 0.0);
                let i = b.cut_l(z(16.0));
                ui.draw.icon(i, "color_pipeline", z(14.0), ink);
                b.cut_l(z(6.0));
                if detail {
                    ui.draw.text_elided(b, text, font(T10), ink, Align::Left, Elide::Middle);
                }
            }
            CardKind::Source | CardKind::Output => {}
        }
    }
    /// State marks at the right of the header and the cache line.
    fn marks<K>(&self, ui: &mut Ui, r: Rect, n: &GraphNode<K>, k: f32) {
        let t = ui.theme;
        let mut x = r.r() - 4.0 * k;
        let mut put = |ui: &mut Ui, icon: &str, size: f32, c: Color| {
            let s = size * k.max(0.7);
            x -= s;
            ui.draw.icon(rect(x, r.y + (18.0 * k - s) * 0.5, s, s), icon, s, c);
            x -= 2.0 * k;
        };
        if n.error.is_some() {
            put(ui, "error", 12.0, t.err);
        }
        if n.locked {
            put(ui, "lock", 10.0, t.text_2);
        }
        if n.solo {
            put(ui, "solo", 10.0, t.accent);
        }
        if n.off {
            put(ui, "bypass", 10.0, t.text_4);
        }
        if let Some(c) = n.cache {
            let c = match c {
                CacheState::User => t.info,
                CacheState::Done => t.ok,
                CacheState::Busy => t.warn,
            };
            ui.draw.push_clip_rounded(r, R4 * k.max(0.75));
            ui.draw.rect(rect(r.x, r.b() - 2.0, r.w, 2.0), c);
            ui.draw.pop_clip();
        }
    }
}
