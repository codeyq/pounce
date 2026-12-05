//! Drawings over the picture (C-46): safe areas, guides, data, false colour legend, pixel readout, navigator. Never part of the result.
use crate::session::{Axis, Session};
use crate::viewer::picture::{Painter, Pic, shot_of};
use crate::viewer::state::Safe;
use parking_lot::Mutex;
use pn_base::*;
use pn_gpu::gpu;
use pn_model::Sequence;
use pn_render::viewer::{self as rv, Probe, SafeArea, ViewerParams, aspect_rect};
use pn_ui::core::Id as Wid;
use pn_ui::prelude::*;
use std::sync::Arc;

/// Rectangle given in fractions of the frame, on device pixels.
fn part(ui: &Ui, p: &Pic, r: [f32; 4]) -> Rect {
    ui.draw.snap_rect(rect(p.rect.x + r[0] * p.rect.w, p.rect.y + r[1] * p.rect.h, r[2] * p.rect.w, r[3] * p.rect.h))
}
fn frame_line(ui: &mut Ui, r: Rect, c: Color) {
    let h = ui.draw.hair();
    ui.draw.rect(rect(r.x, r.y, r.w, h), c);
    ui.draw.rect(rect(r.x, r.b() - h, r.w, h), c);
    ui.draw.rect(rect(r.x, r.y, h, r.h), c);
    ui.draw.rect(rect(r.r() - h, r.y, h, r.h), c);
}
/// The picture without its grades is not to be taken for the result: a line around it, 1 pt with 1 pt of black on both sides so that it stands
/// out from any picture and any surround. It lies in the surround, for grades are compared with it: no pixel of the picture is under it. Where
/// the surround is narrower the line has what there is of it; a picture that leaves none at all has it inside, at the edge of the area.
pub fn bypassed(ui: &mut Ui, p: &Pic) {
    let t = ui.theme;
    let (vis, area) = (ui.draw.snap_rect(p.visible()), ui.draw.snap_rect(p.area));
    if vis.is_empty() {
        return;
    }
    let w = ui.draw.grid_width(1.0);
    let room = [vis.x - area.x, vis.y - area.y, area.r() - vis.r(), area.b() - vis.b()];
    if room.iter().all(|r| *r < ui.draw.hair() * 0.5) {
        let (line, gap) = (vis.inset(w), vis.inset(2.0 * w));
        ring(ui, vis, line, t.warn);
        ring(ui, line, gap, t.bg_black);
        return;
    }
    // the line comes first when there is not enough for all three, then the black at the picture
    let out = |a: [f32; 4]| Rect::from_points(vec2(vis.x - a[0], vis.y - a[1]), vec2(vis.r() + a[2], vis.b() + a[3]));
    let (gap, line, all) = (room.map(|r| (r - w).clamp(0.0, w)), room.map(|r| r.clamp(0.0, 2.0 * w)), room.map(|r| r.clamp(0.0, 3.0 * w)));
    ring(ui, out(gap), vis, t.bg_black);
    ring(ui, out(line), out(gap), t.warn);
    ring(ui, out(all), out(line), t.bg_black);
}
/// What `outer` has around `inner`.
fn ring(ui: &mut Ui, outer: Rect, inner: Rect, c: Color) {
    let (a, b) = (outer, inner);
    ui.draw.rect(rect(a.x, a.y, a.w, b.y - a.y), c);
    ui.draw.rect(rect(a.x, b.b(), a.w, a.b() - b.b()), c);
    ui.draw.rect(rect(a.x, b.y, b.x - a.x, b.h), c);
    ui.draw.rect(rect(b.r(), b.y, a.r() - b.r(), b.h), c);
}
/// `viewer.safe`
pub fn safe_areas(ui: &mut Ui, s: &Session, p: &Pic) {
    let t = ui.theme;
    let kind = match s.viewer.safe {
        Safe::Broadcast => SafeArea::Modern,
        Safe::Legacy => SafeArea::Legacy,
        Safe::Social => SafeArea::Social,
        Safe::CenterCut => SafeArea::CenterCut,
    };
    for (i, g) in rv::guides(kind, p.size.x / p.size.y.max(1.0)).into_iter().enumerate() {
        let r = match g.shape {
            rv::Shape::Rect(r) => r,
            rv::Shape::Line(l) => {
                let h = ui.draw.hair();
                ui.draw.line_butt(p.at(l[0], l[1]), p.at(l[2], l[3]), h, t.osc_guide);
                continue;
            }
            _ => continue,
        };
        let r = part(ui, p, r);
        frame_line(ui, r, t.osc_guide);
        // corner ticks
        let w = 1.0f32.max(ui.draw.hair());
        for (x, y, dx, dy) in [(r.x, r.y, 1.0, 1.0), (r.r(), r.y, -1.0, 1.0), (r.r(), r.b(), -1.0, -1.0), (r.x, r.b(), 1.0, -1.0)] {
            let (x0, y0) = (if dx > 0.0 { x } else { x - w }, if dy > 0.0 { y } else { y - w });
            ui.draw.rect(rect(if dx > 0.0 { x } else { x - 12.0 }, y0, 12.0, w), t.osc_line);
            ui.draw.rect(rect(x0, if dy > 0.0 { y } else { y - 12.0 }, w, 12.0), t.osc_line);
        }
        // names of nested areas take turns at the top and the bottom
        let y = if i % 2 == 0 { r.b() - 4.0 } else { r.y + 12.0 };
        if r.w > 100.0 && r.h > 60.0 {
            ui.draw.text(r.x + 4.0, ui.draw.snap(y), g.name, T10, t.osc_guide);
        }
    }
    cross(ui, p, 17.0);
}
/// Centre cross of `d` points.
fn cross(ui: &mut Ui, p: &Pic, d: f32) {
    let t = ui.theme;
    let h = ui.draw.hair();
    let c = p.at(0.5, 0.5);
    let (x, y) = (ui.draw.snap(c.x), ui.draw.snap(c.y));
    ui.draw.rect(rect(x - d * 0.5, y, d, h), t.osc_line);
    ui.draw.rect(rect(x, y - d * 0.5, h, d), t.osc_line);
}
/// `viewer.guides`: aspect, thirds, grid, diagonals. The mask outside the aspect is drawn by the display shader.
pub fn guides(ui: &mut Ui, s: &Session, p: &Pic) {
    let t = ui.theme;
    let g = &s.viewer.guides;
    let h = ui.draw.hair();
    let mut inner = p.rect;
    if let Some(a) = g.aspect {
        let f = aspect_rect(p.size.x / p.size.y.max(1.0), a);
        inner = part(ui, p, f);
        frame_line(ui, inner, t.osc_guide);
        let name = rv::ASPECTS.iter().find(|x| (x.1 - a).abs() < 0.004).map(|x| x.0.to_string()).unwrap_or_else(|| num!("{a:.2}"));
        ui.draw.text(inner.x + 6.0, ui.draw.snap(inner.y + 14.0), &name, T10, t.osc_line);
    }
    let lines = |ui: &mut Ui, n: i32| {
        for i in 1..n {
            let k = i as f32 / n as f32;
            let x = ui.draw.snap(inner.x + k * inner.w);
            let y = ui.draw.snap(inner.y + k * inner.h);
            ui.draw.rect(rect(x, inner.y, h, inner.h), t.osc_guide);
            ui.draw.rect(rect(inner.x, y, inner.w, h), t.osc_guide);
        }
    };
    if g.thirds {
        lines(ui, 3);
    }
    if g.grid {
        lines(ui, 10);
    }
    if g.diagonals {
        ui.draw.line_butt(vec2(inner.x, inner.y), vec2(inner.r(), inner.b()), h, t.osc_guide);
        ui.draw.line_butt(vec2(inner.r(), inner.y), vec2(inner.x, inner.b()), h, t.osc_guide);
    }
    if g.center {
        cross(ui, p, 17.0);
    }
}
fn tc(q: &Sequence, t: Time) -> String {
    let f = q.rate.to_frame(t) + q.rate.to_frame(q.start_tc);
    q.rate.timecode(f, q.drop_frame).replace('-', "−")
}
/// The window with the timecode: of the timeline, and of what is shown there.
pub fn timecode(ui: &mut Ui, s: &Session) {
    let t = ui.theme;
    let r = ui.screen();
    ui.draw.rect(r, t.bg_black);
    let Some(q) = s.seq() else { return };
    let at = s.playback().peeked().unwrap_or(s.f.t);
    let text = tc(q, at);
    // as large as the window lets it
    let wide = ui.draw.text.width("00:00:00:00", N28).max(1.0);
    let k = ((r.w - 24.0) / wide).min(r.h * 0.6 / N28.size).clamp(0.3, 6.0);
    let font = pn_ui::text::Font::ui(N28.size * k, 500).tabular();
    ui.draw.text_in(rect(r.x, r.y, r.w, r.h * 0.74), &text, font, t.text_1, Align::Center);
    let c = q.video.iter().rev().filter(|x| !x.muted).find_map(|x| x.at(at).map(|y| y.1.clone()).filter(|c| c.enabled));
    let name = c.as_ref().map_or(String::new(), |c| crate::objects::clip_name(c).to_string());
    ui.draw.text_in(rect(r.x + 8.0, r.y + r.h * 0.74, r.w - 16.0, r.h * 0.22), &name, T11, t.text_2, Align::Center);
    ui.node(Wid::NONE, "timecode", r, Role::Text, &text, |n| {
        n.value(name);
    });
}
/// The name of the file and what it is.
pub fn file_rows(m: &pn_model::MediaItem) -> Vec<(&'static str, String)> {
    let mut v = vec![("viewer.data_file", file_name(&m.path).to_string())];
    if let Some(x) = m.info.video.first() {
        let space = if m.info.color_space.is_empty() { String::new() } else { format!(" · {}", m.info.color_space) };
        v.push(("viewer.data_info", format!("{}×{} · {} · {}{space}", x.width, x.height, x.rate, x.codec)));
    }
    v
}
/// `viewer.data`: record and source timecode, clip, reel.
pub fn data(ui: &mut Ui, s: &Session, axis: Axis, q: &Sequence, at: Time, p: &Pic) {
    let mut rows = vec![];
    if axis == Axis::Timeline {
        rows.push(("viewer.data_rec", tc(q, at)));
        let c = q.video.iter().rev().filter(|x| !x.muted).find_map(|x| x.at(at).map(|y| y.1.clone()).filter(|c| c.enabled));
        if let Some(c) = c {
            let m = s.f.p.media.get(&c.media);
            let v = m.and_then(|m| m.info.video.get(c.stream as usize).or(m.info.video.first()));
            if let (Some(m), Some(v)) = (m, v) {
                let start = m.info.start_tc.map(|f| m.info.tc_rate.unwrap_or(v.rate).from_frame(f)).unwrap_or_default();
                let f = v.rate.to_frame(c.source_time(at)) + v.rate.to_frame(start);
                rows.push(("viewer.data_src", v.rate.timecode(f, m.info.drop_frame).replace('-', "−")));
            }
            rows.push(("viewer.data_clip", crate::objects::clip_name(&c).to_string()));
            rows.extend(m.map(|m| file_rows(m)).into_iter().flatten());
            if let Some(r) = m.map(|m| m.info.reel.clone()).filter(|r| !r.is_empty()) {
                rows.push(("viewer.data_reel", r));
            }
        }
    } else {
        rows.push(("viewer.data_src", tc(q, at)));
        if let Some(m) = s.source_item() {
            rows.push(("viewer.data_clip", m.name.clone()));
            rows.extend(file_rows(&m));
            if !m.info.reel.is_empty() {
                rows.push(("viewer.data_reel", m.info.reel.clone()));
            }
        }
    }
    let t = ui.theme;
    let lw = rows.iter().map(|r| ui.draw.text.width(tr(r.0).text, T10)).fold(0.0, f32::max).ceil();
    let vw = rows.iter().map(|r| ui.draw.text.width(&r.1, N11)).fold(0.0, f32::max).ceil().min(260.0);
    let vis = p.visible();
    let b = ui.draw.snap_rect(rect(vis.x + 12.0, vis.b() - 12.0 - rows.len() as f32 * 16.0 - 8.0, lw + vw + 24.0, rows.len() as f32 * 16.0 + 8.0));
    ui.draw.rrect(b, R2, t.plate);
    let mut all = String::new();
    for (i, (k, v)) in rows.iter().enumerate() {
        let r = rect(b.x + 8.0, b.y + 4.0 + i as f32 * 16.0, b.w - 16.0, 16.0);
        ui.draw.text_in(r, tr(k).text, T10, t.text_2, Align::Left);
        ui.draw.text_elided(rect(r.x + lw + 8.0, r.y, vw, 16.0), v, N11, t.text_1, Align::Left, Elide::Middle);
        all = format!("{all}{v}\n");
    }
    ui.node(Wid::NONE, "burnin", b, Role::Text, all.trim_end(), |_| {});
}
/// C-46a. In the surround right of the picture when there is room, else on a plate over it.
pub fn legend(ui: &mut Ui, s: &Session, p: &Pic, camera: Option<pn_color::Transfer>) {
    let Some(f) = &p.frame else { return };
    let t = ui.theme;
    let shot = shot_of(f, &s.f.p.color);
    let (zones, _) = s.viewer.false_color.zones_of(shot.space, &shot.rendering, camera);
    let vis = p.visible();
    let h = (vis.h * 0.6).max(zones.len() as f32 * 14.0).min(vis.h - 8.0);
    let w = zones.iter().map(|z| ui.draw.text.width(pn_ui::i18n::pick(z.en, z.zh), T10) + ui.draw.text.width(&z.range, N10) + 8.0).fold(0.0, f32::max).ceil();
    let full = 14.0 + 6.0 + w;
    let free = p.area.r() - p.rect.r();
    let outside = free >= (full + 16.0).min(14.0 + 6.0 + 48.0);
    let names = !outside || free >= full + 16.0;
    let x = if outside { p.rect.r() + 8.0 } else { vis.r() - full - 20.0 };
    let b = ui.draw.snap_rect(rect(x, vis.cy() - h * 0.5, 14.0, h));
    if !outside {
        ui.draw.rrect(rect(b.x - 8.0, b.y - 8.0, full + 16.0, b.h + 16.0), R2, t.plate);
    }
    let n = zones.len() as f32;
    for (i, z) in zones.iter().enumerate() {
        let y = b.b() - (i as f32 + 1.0) * b.h / n;
        let r = ui.draw.snap_rect(rect(b.x, y, 14.0, b.h / n));
        let c = match z.rgb {
            Some(c) => Color::new(c[0], c[1], c[2], 1.0),
            // the picture's own luma: the grey of the middle of the zone
            None => {
                let v = ((z.lo.max(0.0) + z.hi.clamp(0.0, 1.0)) * 0.5).clamp(0.0, 1.0);
                Color::new(v, v, v, 1.0)
            }
        };
        ui.draw.rect(r, c);
        let mut tx = r.r() + 6.0;
        if names {
            tx += ui.draw.text(tx, ui.draw.snap(r.cy() + 3.5), pn_ui::i18n::pick(z.en, z.zh), T10, t.text_1) + 8.0;
        }
        ui.draw.text(tx, ui.draw.snap(r.cy() + 3.5), &z.range, N10, if names { t.text_2 } else { t.text_1 });
    }
    let name = tr("viewer.legend");
    ui.node(Wid::NONE, "legend", b, Role::Group, name.text, |_| {});
}

// ------------------------------------------------------------------ readout
/// Values of the pixel under the pointer, read back from the GPU.
#[derive(Clone, Default)]
pub struct Readout {
    last: Arc<Mutex<Option<Probe>>>,
    asked: Option<(u64, u32, u32, u32)>,
}
impl Readout {
    pub fn value(&self) -> Option<Probe> {
        self.last.lock().clone()
    }
    pub fn clear(&mut self) {
        self.asked = None;
        *self.last.lock() = None;
    }
    /// Ask for pixel (x, y) of the shown frame (fractions).
    pub fn ask(&mut self, ui: &mut Ui, s: &Session, p: &Pic, at: Vec2, radius: u32) {
        let Some(f) = &p.frame else { return };
        let (w, h) = (f.tex.width(), f.tex.height());
        let (x, y) = (((at.x * w as f32) as u32).min(w - 1), ((at.y * h as f32) as u32).min(h - 1));
        // (its shader comes with those of the picture)
        if self.asked == Some((f.serial, x, y, radius)) || !ui.draw.enabled || pn_render::preparing(pn_render::Made::Viewer) {
            return;
        }
        self.asked = Some((f.serial, x, y, radius));
        let shot = shot_of(f, &s.f.p.color);
        let (slot, wake) = (self.last.clone(), ui.waker());
        ui.draw.prepass(move |o| match crate::viewer::guard("viewer.probe", || rv::record_probe(o.cmd, &gpu().main, &shot, x, y, radius)).unwrap_or_else(|| Err(anyhow!("internal error"))) {
            Ok(r) => {
                let (slot, wake) = (slot.clone(), wake.clone());
                o.cmd.on_done(move |g| {
                    if g.ok {
                        *slot.lock() = Some(r.result());
                        wake.wake();
                    }
                });
            }
            Err(e) => logw!("viewer", "{e:#}"),
        });
    }
}
/// Crosshair and plate with the values in several scales.
pub fn readout(ui: &mut Ui, p: &Pic, v: Option<&Probe>, m: Vec2, more: &crate::viewer::readout::More) {
    let t = ui.theme;
    let (hx, hy) = (ui.draw.snap(m.x), ui.draw.snap(m.y));
    let h = ui.draw.hair();
    for (r, c) in [
        (rect(hx - 12.0, hy, 8.0, h), t.osc_line),
        (rect(hx + 5.0, hy, 8.0, h), t.osc_line),
        (rect(hx, hy - 12.0, h, 8.0), t.osc_line),
        (rect(hx, hy + 5.0, h, 8.0), t.osc_line),
    ] {
        ui.draw.rect(r.inset(-h), t.osc_casing);
        ui.draw.rect(r, c);
    }
    let n = |x: f32, d: usize| num!("{x:.d$}").replace('-', "−");
    let f = p.frac(m);
    let area = if more.radius > 0 { format!(" · {0} × {0}", 2 * more.radius + 1) } else { String::new() };
    let mut rows = vec![(tr("viewer.px").text, format!("{}, {}{area}", (f.x * p.size.x).floor(), (f.y * p.size.y).floor()), None)];
    if let Some(s) = &more.source {
        rows.push((tr("viewer.data_src").text, s.clone(), None));
    }
    if let Some(v) = v {
        rows.extend([
            ("10 bit", format!("{} {} {}", v.code10[0], v.code10[1], v.code10[2]).replace('-', "−"), Some(v.rgb)),
            ("8 bit", format!("{} {} {}", v.code8[0], v.code8[1], v.code8[2]).replace('-', "−"), None),
            ("%", format!("{} {} {}", n(v.percent[0], 1), n(v.percent[1], 1), n(v.percent[2], 1)), None),
            ("Y′CbCr", format!("{} {} {}", n(v.ycbcr[0] * 100.0, 1), n(v.ycbcr[1] * 100.0, 1), n(v.ycbcr[2] * 100.0, 1)), None),
        ]);
        if more.scene {
            let st = v.linear.map(|x| pn_commands::tools::pixel::stops(x).map_or("—".into(), |s| num!("{s:+.2}").replace('-', "−")));
            rows.push((tr("viewer.linear").text, format!("{} {} {}", n(v.linear[0], 4), n(v.linear[1], 4), n(v.linear[2], 4)), None));
            rows.push((tr("viewer.stops").text, st.join(" "), None));
        } else {
            rows.push(("nits", format!("{} · {} {} {}", n(v.luminance_nits, 1), n(v.nits[0], 1), n(v.nits[1], 1), n(v.nits[2], 1)), None));
        }
        rows.push(("HSV", format!("{}° {} {}", n(v.hue, 0), n(v.saturation * 100.0, 1), n(v.rgb[0].max(v.rgb[1]).max(v.rgb[2]) * 100.0, 1)), None));
        rows.push(("HSL", format!("{}° {} {}", n(v.hsl[0], 0), n(v.hsl[1] * 100.0, 1), n(v.hsl[2] * 100.0, 1)), None));
        if let (Some(c), false) = (v.xy, more.scene) {
            rows.push(("xy", num!("{:.4} {:.4}", c[0], c[1]), None));
        }
    }
    let lw = rows.iter().map(|r| ui.draw.text.width(r.0, T10)).fold(0.0, f32::max).ceil();
    let vw = rows.iter().map(|r| ui.draw.text.width(&r.1, N10)).fold(0.0, f32::max).ceil().max(120.0);
    let (w, hh) = (lw + vw + 24.0, rows.len() as f32 * 14.0 + 8.0);
    let mut x = m.x + 18.0;
    let mut y = m.y + 18.0;
    if x + w > p.area.r() - 4.0 {
        x = m.x - 18.0 - w;
    }
    if y + hh > p.area.b() - 4.0 {
        y = m.y - 18.0 - hh;
    }
    let b = ui.draw.snap_rect(rect(x, y, w, hh));
    ui.draw.rrect(b, R2, t.plate_drag);
    let mut all = String::new();
    for (i, (k, s, sw)) in rows.iter().enumerate() {
        let r = rect(b.x + 8.0, b.y + 4.0 + i as f32 * 14.0, b.w - 16.0, 14.0);
        ui.draw.text_in(r, k, T10, t.text_3, Align::Left);
        ui.draw.text_in(rect(r.x + lw + 8.0, r.y, vw, 14.0), s, N10, t.text_1, Align::Left);
        if let Some(c) = sw {
            ui.draw.rrect(rect(r.r() - 12.0, r.y + 1.0, 12.0, 12.0), R2, Color::new(c[0].clamp(0.0, 1.0), c[1].clamp(0.0, 1.0), c[2].clamp(0.0, 1.0), 1.0));
        }
        all = format!("{all}{k} {s}; ");
    }
    ui.node(Wid::NONE, "readout", b, Role::Text, all.trim_end_matches("; "), |_| {});
}

// ------------------------------------------------------------------ navigator and waiting
/// 96 × 54 plate with the whole picture and the visible part, while the picture is larger than its area. Returns a point of the frame to centre.
pub fn navigator(ui: &mut Ui, s: &Session, painter: &Painter, p: &Pic) -> Option<Vec2> {
    let vis = p.visible();
    if p.rect.w <= p.area.w + 0.5 && p.rect.h <= p.area.h + 0.5 {
        return None;
    }
    let t = ui.theme;
    // (of an album the photo is the picture, not the frame that it lies in)
    let part = s.seq().filter(|q| q.album && s.page == crate::session::Page::Photo).and_then(|q| {
        let c = s.clip_under_playhead()?;
        Some(pn_commands::tools::photo_part(q, &c, s.f.p.media.get(&c.media)?))
    });
    let [px, py, pw, ph] = part.unwrap_or([0.0, 0.0, 1.0, 1.0]);
    let a = p.size.x * pw / (p.size.y * ph).max(1.0);
    let (w, h) = if a >= 96.0 / 54.0 { (96.0, (96.0 / a).round()) } else { ((54.0 * a).round(), 54.0) };
    let b = ui.draw.snap_rect(rect(p.area.r() - 12.0 - w, p.area.b() - 12.0 - h, w, h));
    ui.draw.rect(b.inset(-1.0), t.osc_casing);
    ui.draw.rect(b, t.bg_black);
    // where the whole frame lies
    let frame = rect(b.x - px / pw * b.w, b.y - py / ph * b.h, b.w / pw, b.h / ph);
    if let Some(f) = &p.frame {
        let plain = ViewerParams { lut: super::monitor_lut(ui, s, "viewer"), ..ViewerParams::new([0.0; 4], [0.0; 4]) };
        painter.draw(ui, &shot_of(f, &s.f.p.color), None, &plain, frame, b);
    }
    let (f0, f1) = (p.frac(vec2(vis.x, vis.y)), p.frac(vec2(vis.r(), vis.b())));
    let r = rect(frame.x + f0.x * frame.w, frame.y + f0.y * frame.h, (f1.x - f0.x) * frame.w, (f1.y - f0.y) * frame.h).intersect(&b);
    let hair = ui.draw.hair();
    ui.draw.stroke(r.inset(-hair), 0.0, hair, t.osc_casing);
    ui.draw.stroke(r, 0.0, 1.0, t.osc_line);
    let id = ui.make_id("navigator");
    let o = ui.interact(b, id, Sense::CLICK | Sense::DRAG).cursor(ui, Cursor::Grab);
    let name = tr("viewer.navigator");
    ui.node(id, "navigator", b, Role::Custom, name.text, |_| {});
    let mut out = None;
    if o.dragging || o.pressed {
        let m = ui.input.mouse;
        out = Some(vec2(((m.x - frame.x) / frame.w).clamp(0.0, 1.0) * p.size.x, ((m.y - frame.y) / frame.h).clamp(0.0, 1.0) * p.size.y));
    }
    out
}
/// After a second without the wanted frame: ring and seconds on a plate.
pub fn waiting(ui: &mut Ui, p: &Pic) {
    if p.late < 1.0 {
        return;
    }
    let t = ui.theme;
    let s = format!("{:.0} s", p.late.floor());
    let w = ui.draw.text.width(&s, N11).ceil() + 34.0;
    let vis = p.visible();
    let b = ui.draw.snap_rect(rect(vis.r() - 12.0 - w, vis.b() - 12.0 - 22.0, w, 22.0));
    ui.draw.rrect(b, R2, t.plate);
    ui.draw.ring(vec2(b.x + 13.0, b.cy()), 6.0, 2.0, t.text_2);
    ui.draw.text_in(rect(b.x + 26.0, b.y, w - 32.0, b.h), &s, N11, t.text_1, Align::Left);
    ui.node(Wid::NONE, "waiting", b, Role::Progress, &s, |_| {});
}
