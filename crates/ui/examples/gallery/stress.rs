//! A window as full as a real one: about 4,000 primitives and 3,000 glyphs, rebuilt every frame.
use crate::data::{noise, smooth};
use pn_ui::core::Headless;
use pn_ui::prelude::*;

#[derive(Default)]
pub struct Page {
    scroll: f32,
}
impl Page {
    pub fn show(&mut self, ui: &mut Ui, r: Rect) {
        let t = ui.theme;
        let mut a = r;
        let side = a.cut_r(360.0);
        a.cut_r(1.0);
        ui.draw.rect(a, t.bg_lane);
        ui.draw.rect(side, t.bg_panel);
        // Timeline: tracks with clips, names, waveforms, handles.
        ui.draw.push_scroll_clip(a);
        let rows = 14;
        let h = ((a.h - 28.0) / rows as f32).floor();
        let ruler = a.cut_t(28.0);
        ui.draw.rect(ruler, t.bg_header);
        for i in 0..(ruler.w / 12.0) as i32 {
            let x = ruler.x + i as f32 * 12.0;
            let big = i % 10 == 0;
            ui.draw.rect(
                rect(x, ruler.b() - if big { 14.0 } else { 5.0 }, ui.draw.hair(), if big { 14.0 } else { 5.0 }),
                if big { t.line_strong } else { t.line_firm },
            );
            if big {
                ui.draw.text(x + 4.0, ruler.y + 10.0, &format!("01:00:{:02}:00", i / 10), N10, t.text_3);
            }
        }
        for row in 0..rows {
            let y = a.y + row as f32 * h;
            let video = row < 7;
            let mut x = a.x - 40.0 * noise(row) - self.scroll;
            let mut k = 0;
            while x < a.r() {
                let w = 34.0 + 90.0 * noise(row * 97 + k);
                let c = rect(x, y + 1.0, w - 1.0, h - 2.0);
                if c.r() > a.x {
                    let col = if video { CLIP_VIDEO } else { CLIP_AUDIO };
                    ui.draw.rrect(c, R3, col.body);
                    ui.draw.rrect(c.top_strip(14.0), Radii::top(R3), col.head);
                    ui.draw.text_elided(rect(c.x + 4.0, c.y, c.w - 8.0, 14.0), "A001_C003", T10, t.text_1, Align::Left, Elide::End);
                    ui.draw.rect(rect(c.x, c.y + 14.0, ui.draw.hair(), c.h - 14.0), col.edge);
                    ui.draw.rect(rect(c.r() - 1.0, c.y + 14.0, ui.draw.hair(), c.h - 14.0), col.edge);
                    if video {
                        for q in 0..(c.w / 30.0) as u32 {
                            ui.draw.rect(
                                rect(c.x + q as f32 * 30.0 + 1.0, c.y + 15.0, 28.0, c.h - 17.0),
                                Color::from_hsv(noise(k * 3 + q), 0.3, 0.35),
                            );
                        }
                    } else {
                        let pts: Vec<(f32, f32)> = (0..(c.w / 2.0) as usize + 2)
                            .map(|i| {
                                let e = (c.h - 18.0) * 0.5 * smooth(i as f32 * 0.3, k);
                                (c.y + 14.0 + (c.h - 14.0) * 0.5 - e, c.y + 14.0 + (c.h - 14.0) * 0.5 + e)
                            })
                            .collect();
                        ui.draw.area(c.x, 2.0, &pts, col.ink);
                    }
                }
                x += w;
                k += 1;
            }
        }
        ui.draw.pop_clip();
        // Inspector.
        const D: ParamDesc = ParamDesc::float("p", "Parameter").range(0.0, 100.0).unit("%").animatable();
        ui.scope("inspector", |ui| {
            let n = (side.h / 24.0) as usize;
            for i in 0..n {
                let row = rect(side.x, side.y + i as f32 * 24.0, side.w, 24.0);
                let v = ParamVal {
                    v: [(noise(i as u32) * 100.0).round(), 0.0, 0.0, 0.0],
                    key: if i % 3 == 0 { KeyState::On } else { KeyState::None },
                    prev: true,
                    next: true,
                    addr: "clip:1.p",
                    ..Default::default()
                };
                ui.scope(i, |ui| ui.param_at(row, &D, &v, ParamLook::Row));
            }
        });
        self.scroll = (self.scroll + 0.5) % 400.0;
    }
}
/// Time building (CPU) and drawing (GPU) of full frames.
pub fn bench(w: f32, h: f32, scale: f32) -> pn_base::Result<()> {
    let mut hl = Headless::new(w, h, scale);
    hl.ui.set_recording(false);
    let mut p = Page::default();
    let mut f = |ui: &mut Ui| {
        let s = ui.screen();
        p.show(ui, s)
    };
    for _ in 0..30 {
        hl.step(1.0 / 120.0, &mut f);
    }
    let mut cpu: Vec<f64> = vec![];
    for i in 0..400 {
        // The pointer moves: hover, hit testing and hints are part of it.
        hl.mouse_move(300.0 + (i % 200) as f32 * 4.0, 200.0 + (i % 90) as f32 * 3.0);
        hl.step(1.0 / 120.0, &mut f);
        cpu.push(hl.cpu_ms);
    }
    let (inst, glyphs, ops) = hl.ui.draw.stats();
    let (pw, ph) = hl.pixel_size();
    let mut enc: Vec<f64> = vec![];
    let mut gpu: Vec<f64> = vec![];
    for _ in 0..60 {
        let (e, g) = hl.render_timed(pn_gpu::fmt::BGR10A2)?;
        enc.push(e);
        gpu.push(g);
    }
    let q = |v: &mut Vec<f64>, k: f64| {
        v.sort_by(f64::total_cmp);
        v[((v.len() - 1) as f64 * k) as usize]
    };
    println!("{pw}x{ph} px: {inst} primitives, {glyphs} glyphs, {ops} draws");
    println!("build  median {:.2} ms, p95 {:.2} ms", q(&mut cpu, 0.5), q(&mut cpu, 0.95));
    println!("encode median {:.2} ms, p95 {:.2} ms", q(&mut enc, 0.5), q(&mut enc, 0.95));
    println!("gpu    median {:.2} ms, p95 {:.2} ms", q(&mut gpu, 0.5), q(&mut gpu, 0.95));
    Ok(())
}
