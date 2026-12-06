//! Spectrum, goniometer and phase correlation of what is heard (Loudness panel, when they are switched on there): made of the last frames that the output took, once per
//! frame of the interface while it is in view.
use super::*;
use pn_audio::analysis::spectrum::{Analyzer, PhaseSum, goniometer};
use pn_ui::prelude::*;

pub const STRINGS: &[Entry] = &[
    ("field.title", "Spectrum and sound field", "频谱与声场"),
    ("field.spectrum", "Spectrum", "频谱"),
    ("field.goniometer", "Goniometer", "声场图"),
    ("field.correlation", "Phase correlation {v}", "相位相关 {v}"),
];
/// Frames that are looked at: for the spectrum, and of those for the sound field.
const N: usize = 8192;
const FIELD: usize = 1200;
const BANDS: usize = 60;
/// Lowest level shown, dB.
const LOW: f32 = -90.0;
#[derive(Default)]
pub struct Field {
    an: Option<Analyzer>,
    frames: Vec<[f32; 2]>,
    /// Levels as they fall.
    shown: Vec<f32>,
    /// Instead of what the player gives out (tests, pictures).
    pub inject: Option<Vec<[f32; 2]>>,
}
/// Last frames that were heard; empty: nothing plays.
fn heard(s: &Session, out: &mut Vec<[f32; 2]>) {
    out.clear();
    if let Some(x) = &s.audio.field.inject {
        out.extend_from_slice(&x[x.len().saturating_sub(N)..]);
        return;
    }
    if let Some(p) = s.app.engine.sound.opened().filter(|p| p.is_playing()) {
        p.recent(N, out);
    }
}
pub fn draw(ui: &mut Ui, s: &mut Session, r: Rect) {
    // (signals are judged here)
    ui.picture_well(r, |ui| draw_in(ui, s, r))
}
fn draw_in(ui: &mut Ui, s: &mut Session, r: Rect) {
    let mut f = std::mem::take(&mut s.audio.field);
    let mut frames = std::mem::take(&mut f.frames);
    s.audio.field.inject = f.inject.take();
    heard(s, &mut frames);
    f.inject = s.audio.field.inject.take();
    let t = ui.theme;
    let side = r.h.min(r.w * 0.45);
    let g = rect(r.x, r.y, side, side);
    let sp = rect(g.r() + 8.0, r.y, (r.r() - g.r() - 8.0).max(0.0), r.h);
    let hair = ui.draw.hair();
    // the sound field: straight up is what both sides have
    ui.draw.rrect(g, R2, t.bg_scope);
    ui.draw.push_clip(g);
    let c = vec2(g.cx(), g.cy());
    let k = side * 0.5 - 4.0;
    for (a, b) in [((-1.0, -1.0), (1.0, 1.0)), ((-1.0, 1.0), (1.0, -1.0))] {
        ui.draw.line(vec2(c.x + a.0 * k * 0.707, c.y + a.1 * k * 0.707), vec2(c.x + b.0 * k * 0.707, c.y + b.1 * k * 0.707), hair, t.grat_2);
    }
    ui.draw.vline(ui.draw.snap(c.x), g.y + 4.0, 2.0 * k, t.grat_1);
    ui.draw.hline(g.x + 4.0, ui.draw.snap(c.y), 2.0 * k, t.grat_2);
    let mut sum = PhaseSum::default();
    for x in &frames {
        sum.push(*x);
    }
    let last = &frames[frames.len().saturating_sub(FIELD)..];
    // a quiet sound is drawn as large as a loud one
    let most = last.iter().flatten().fold(0.0f32, |m, v| m.max(v.abs())).max(1e-4);
    for x in last {
        let [gx, gy] = goniometer(*x);
        let (gx, gy) = (gx / (most * 1.42), gy / (most * 1.42));
        ui.draw.rect(rect(c.x + gx * k - 0.5, c.y - gy * k - 0.5, 1.0, 1.0), t.meter_lo.alpha(0.7));
    }
    ui.draw.pop_clip();
    let p = sum.phase();
    let words = trf("field.correlation", &[("v", &if frames.is_empty() { "—".to_string() } else { num!("{:+.2}", p.correlation).replace('-', "−") })]);
    let id = ui.make_id("goniometer");
    let o = ui.interact(g, id, Sense::HOVER);
    ui.tooltip(&o, tr("field.goniometer").text, None, Some(&words));
    let value = if frames.is_empty() { "—".to_string() } else { num!("{:.2}", p.correlation) };
    ui.node(id, "goniometer", g, Role::Meter, tr("field.goniometer").text, |n| {
        n.value(value);
    });
    // the spectrum
    ui.draw.rrect(sp, R2, t.bg_scope);
    ui.draw.push_clip(sp);
    for hz in [100.0f32, 1000.0, 10000.0] {
        let x = sp.x + sp.w * (hz / 20.0).ln() / 1000f32.ln();
        ui.draw.vline(ui.draw.snap(x), sp.y, sp.h, t.grat_2);
        let name = if hz < 1000.0 { format!("{hz:.0}") } else { format!("{:.0}k", hz / 1000.0) };
        ui.draw.text_in(rect(x + 2.0, sp.b() - 11.0, 24.0, 10.0), &name, N10, t.text_3, Align::Left);
    }
    for db in [-20.0f32, -40.0, -60.0] {
        ui.draw.hline(sp.x, ui.draw.snap(sp.y + sp.h * db / LOW), sp.w, t.grat_2);
    }
    let bands = if frames.len() >= N {
        let an = f.an.get_or_insert_with(|| Analyzer::new(N, 48000));
        let mono: Vec<f32> = frames.iter().map(|x| 0.5 * (x[0] + x[1])).collect();
        an.log_bands(&mono, BANDS, 20.0, 20000.0)
    } else {
        vec![-120.0; BANDS]
    };
    f.shown.resize(BANDS, -120.0);
    // it goes up at once and falls 40 dB a second
    let fall = 40.0 * ui.dt().clamp(0.0, 0.1);
    let mut moving = false;
    for (v, b) in f.shown.iter_mut().zip(&bands) {
        *v = if f.inject.is_some() { *b } else { b.max(*v - fall).max(-120.0) };
        moving |= *v > LOW;
    }
    let w = sp.w / BANDS as f32;
    for (i, v) in f.shown.iter().enumerate().filter(|x| *x.1 > LOW) {
        let h = sp.h * (1.0 - v / LOW).clamp(0.0, 1.0);
        ui.draw.rect(rect(sp.x + i as f32 * w, sp.b() - h, (w - 1.0).max(0.5), h), t.meter_lo);
    }
    ui.draw.pop_clip();
    let top = f.shown.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).filter(|x| *x.1 > LOW).map(|x| 20.0 * 1000f64.powf((x.0 as f64 + 0.5) / BANDS as f64));
    let value = top.map_or("—".to_string(), |hz| format!("{hz:.0} Hz"));
    let id = ui.make_id("spectrum");
    let o = ui.interact(sp, id, Sense::HOVER);
    ui.tooltip(&o, tr("field.spectrum").text, None, Some(&value));
    ui.node(id, "spectrum", sp, Role::Meter, tr("field.spectrum").text, |n| {
        n.value(value.clone());
    });
    if moving && f.inject.is_none() {
        ui.repaint();
    }
    f.frames = frames;
    s.audio.field = f;
}
