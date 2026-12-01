//! Interface toolkit: CPU and GPU cost of a frame of typical panels, headless, at 2560×1440 points-at-2x.
use crate::harness::*;
use crate::result::Kind;
use crate::stats::Rng;
use pn_base::*;
use pn_ui::core::Headless;
use pn_ui::prelude::*;

const W: f32 = 1728.0;
const H: f32 = 1080.0;
/// Builds `f` repeatedly: CPU of the pass, allocations, GPU of the render.
fn page(c: &mut Cx, mut f: impl FnMut(&mut Ui)) -> Result<()> {
    let mut h = Headless::new(W, H, 2.0);
    for _ in 0..4 {
        h.step(1.0 / 60.0, &mut f);
    }
    h.pixels()?;
    c.cpu(|| h.step(1.0 / 60.0, &mut f));
    let mut gpu = vec![];
    for _ in 0..c.scaled(24) {
        h.step(1.0 / 60.0, &mut f);
        h.pixels()?;
        gpu.push(h.gpu_ms * 1e6);
    }
    c.gpu_spread(&gpu);
    c.metric("gpu", Kind::Gpu, &gpu);
    let (a, b, d) = h.ui.draw.stats();
    c.param("draw_stats", format!("{a}/{b}/{d}"));
    Ok(())
}
pub fn add(s: &mut Suite) {
    s.add(Weight::Gpu, "ui.empty", "an empty window", |c| {
        page(c, |ui| {
            let (r, col) = (ui.screen(), ui.theme.bg_panel);
            ui.draw.rect(r, col)
        })
    });
    s.add(Weight::Gpu, "ui.inspector", "60 labelled rows of controls", |c| {
        let mut on = [false; 60];
        page(c, move |ui| {
            let s = ui.screen();
            ui.draw.rect(s, ui.theme.bg_panel);
            ui.column(s.inset(12.0), |ui| {
                for (i, v) in on.iter_mut().enumerate() {
                    ui.row(22.0, |ui| {
                        ui.scope(i, |ui| {
                            ui.label(["Exposure 曝光", "Contrast 对比度", "Saturation 饱和度", "Position 位置"][i % 4]);
                            Toggle::new("Enabled").show(ui, v);
                            Button::new("Reset").ghost().show(ui);
                            Button::new("Keyframe").icon("snap").show(ui);
                        })
                    });
                }
            });
        })
    });
    s.add(Weight::Gpu, "ui.list.5000", "virtual list of 5,000 media items, scrolled to the middle", |c| {
        let names: Vec<String> = (0..5000).map(|i| format!("A{:03}_C{:03}_0427_R2X8 4K 59.94 S-Log3.mov", i / 100, i % 100)).collect();
        let mut y = 0.0f64;
        page(c, move |ui| {
            let s = ui.screen();
            ui.draw.rect(s, ui.theme.bg_panel);
            y += 7.0;
            let id = ui.make_id("list");
            let _ = id;
            VirtualList::new("list", names.len(), 24.0).reveal(Some(2000 + (y as usize / 24) % 100)).show(ui, s, |ui, i, r| {
                let t = ui.theme;
                if i % 2 == 0 {
                    ui.draw.rect(r, t.bg_header)
                }
                ui.draw.text_in(r, &names[i], T11, t.text_1, Align::Left);
            });
        })
    });
    s.add(Weight::Gpu, "ui.timeline.2000", "2,000 visible clips on 16 tracks: bodies, names, edges, waveforms", |c| {
        let mut r = Rng::new(5);
        let clips: Vec<(usize, f32, f32, String)> = (0..2000)
            .map(|i| (i % 16, (i / 16) as f32 * 14.0 + r.f64() as f32 * 3.0, 8.0 + r.f64() as f32 * 6.0, format!("A{i:04}")))
            .collect();
        let wave: Vec<(f32, f32)> =
            (0..200).map(|i| (4.0 - (i as f32 * 0.3).sin().abs() * 4.0, 4.0 + (i as f32 * 0.3).sin().abs() * 4.0)).collect();
        // (kept from frame to frame, as a view does: the row counts what the interface allocates, not its own lists)
        let mut pts: Vec<(f32, f32)> = vec![];
        page(c, move |ui| {
            let (s, t) = (ui.screen(), ui.theme);
            ui.draw.rect(s, t.bg_well);
            for (track, x, w, name) in &clips {
                let b = rect(*x, *track as f32 * 60.0 + 40.0, *w, 56.0);
                ui.draw.boxed(b, &BoxStyle::new(t.bg_raised).radius(2.0).border(1.0, t.line_firm));
                ui.draw.text_elided(rect(b.x + 2.0, b.y, b.w - 4.0, 14.0), name, T10, t.text_1, Align::Left, Elide::End);
                pts.clear();
                pts.extend(wave.iter().take(b.w as usize).map(|p| (b.cy() + p.0 - 4.0, b.cy() + p.1 - 4.0)));
                if pts.len() > 2 {
                    ui.draw.area(b.x, 1.0, &pts, t.text_3)
                }
            }
        })
    });
    s.key();
    s.add(Weight::Gpu, "ui.text.2000", "2,000 short strings, two scripts, all visible", |c| {
        let v: Vec<String> = (0..2000).map(|i| format!("{:02}:{:02} 片段 {}", i / 60, i % 60, i * 7919 % 1000)).collect();
        page(c, move |ui| {
            let (s, t) = (ui.screen(), ui.theme);
            ui.draw.rect(s, t.bg_panel);
            for (i, x) in v.iter().enumerate() {
                ui.draw.text((i % 20) as f32 * 86.0 + 4.0, (i / 20) as f32 * 10.5 + 10.0, x, T10, t.text_1);
            }
        })
    });
    s.add(Weight::Gpu, "ui.text.changing", "200 numbers that change every frame (meters, timecode)", |c| {
        let mut k = 0u32;
        page(c, move |ui| {
            let (s, t) = (ui.screen(), ui.theme);
            ui.draw.rect(s, t.bg_panel);
            k += 1;
            for i in 0..200u32 {
                let x = format!("{:02}:{:02}:{:02}", k / 60, k % 60, (k * (i + 1)) % 60);
                ui.draw.text((i % 10) as f32 * 160.0 + 8.0, (i / 10) as f32 * 40.0 + 20.0, &x, N13, t.text_1);
            }
        })
    });
    #[cfg(not(feature = "views"))]
    for p in ["media", "edit", "color", "audio", "deliver"] {
        s.pending(
            format!("ui.page.{p}"),
            format!("the {p} page with a 2,000-clip project: CPU, GPU, allocations per frame"),
            "built without the feature views",
        );
    }
    s.pending(
        "ui.idle",
        "an open window without activity: no frames, CPU, GPU and energy about 0",
        "the window shell does not exist yet; needs POUNCE_BENCH=idle:SECONDS printing frames drawn and its own usage",
    );
    s.pending(
        "ui.input_latency",
        "pointer event to the next presented frame",
        "the window shell does not exist yet; needs signposts around event receipt and present",
    );
}
