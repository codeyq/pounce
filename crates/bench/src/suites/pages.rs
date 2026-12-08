//! The pages of the window: CPU of building a frame and GPU of drawing it, headless, with a working project of 6,000 clips.
use crate::harness::*;
use crate::result::Kind;
use crate::scene;
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui};
use pn_views::{Obj, Page, Shell};
use std::time::Instant;

const PAGES: [(&str, Page); 5] =
    [("media", Page::Media), ("edit", Page::Edit), ("color", Page::Color), ("audio", Page::Audio), ("deliver", Page::Deliver)];
struct Window {
    sh: Shell,
    hl: Headless,
}
impl Window {
    fn new(page: Page, scale: f32) -> Window {
        let mut sh = Shell::new(App::new(Engine::with(Document::new(scene::project(6_000)))));
        sh.s.page = page;
        let mut hl = Headless::new(1728.0, 1117.0, scale);
        hl.platform().inset = 72.0;
        let mut w = Window { sh, hl };
        for _ in 0..8 {
            w.step()
        }
        w
    }
    /// A frame as a person's window builds it: without the automation tree.
    fn step(&mut self) {
        let Window { sh, hl } = self;
        hl.step(1.0 / 60.0, &mut |ui: &mut Ui| {
            ui.set_recording(false);
            sh.ui(ui)
        });
    }
    /// Milliseconds of frames, after `change` each.
    fn frames(&mut self, n: usize, mut change: impl FnMut(&mut Window, usize)) -> Vec<f64> {
        (0..n)
            .map(|k| {
                change(self, k);
                let t = Instant::now();
                self.step();
                t.elapsed().as_nanos() as f64
            })
            .collect()
    }
}
pub fn add(s: &mut Suite) {
    s.add(Weight::Gpu, "ui.first", "the first pass over the interface of an empty project: what a launch waits for", |c| {
        let mut w: Vec<(Shell, Headless)> =
            (0..c.scaled(12)).map(|_| (Shell::new(App::new(Engine::new())), Headless::new(1728.0, 1117.0, 2.0))).collect();
        let n = w.len();
        c.events("", n, |k| {
            let (sh, hl) = &mut w[k];
            hl.step(0.0, &mut |ui: &mut Ui| {
                ui.set_recording(false);
                sh.ui(ui)
            });
            Ok(())
        })
    });
    for (id, page) in PAGES {
        s.add(
            Weight::Gpu,
            format!("ui.page.{id}"),
            format!("{id} page, 6,000 clips, 1728×1117 at 2x: at rest and playing (CPU), drawing (GPU)"),
            move |c| {
                let mut w = Window::new(page, 2.0);
                let n = c.scaled(60);
                let rest = w.frames(n, |_, _| ());
                c.metric("rest", Kind::Cpu, &rest);
                w.sh.s.playback().play(1.0);
                let play = w.frames(n, |_, _| ());
                w.sh.s.playback().pause();
                c.metric("play", Kind::Cpu, &play);
                // the same by counts
                w.sh.s.playback().pause();
                c.events("rest_frame", n, |_| {
                    w.step();
                    Ok(())
                })?;
                w.sh.s.playback().play(1.0);
                c.events("play_frame", n, |_| {
                    w.step();
                    Ok(())
                })?;
                for (name, scale) in [("gpu", 2.0), ("gpu1x", 1.0)] {
                    let mut w = Window::new(page, scale);
                    let (mut gpu, mut enc) = (vec![], vec![]);
                    for k in 0..n + 4 {
                        w.step();
                        let (cpu, g) = w.hl.render_timed(pn_gpu::fmt::RGBA16F)?;
                        if k >= 4 {
                            gpu.push(g * 1e6);
                            enc.push(cpu * 1e6);
                        }
                    }
                    c.gpu_spread(&gpu);
                    c.metric(name, Kind::Gpu, &gpu);
                    c.metric(if scale == 2.0 { "encode" } else { "encode1x" }, Kind::Cpu, &enc);
                }
                Ok(())
            },
        );
        s.add(
            Weight::Cpu,
            format!("ui.select.{id}"),
            format!("{id} page with all 6,000 clips selected: at rest, playing, project changing"),
            move |c| {
                let mut w = Window::new(page, 2.0);
                let q = w.sh.s.seq().context("timeline")?.clone();
                q.tracks().flat_map(|t| t.clips.iter()).for_each(|k| w.sh.s.sel.add(Obj::Clip(k.id)));
                w.sh.s.hold();
                for _ in 0..4 {
                    w.step()
                }
                let n = c.scaled(30);
                let rest = w.frames(n, |_, _| ());
                c.metric("rest", Kind::Cpu, &rest);
                let (seq, clip) = scene::middle(&w.sh.s.app.engine.doc.snapshot());
                let edit =
                    w.frames(n, |w, k| {
                        let r =
                            w.sh.s.app.engine.doc.edit("x", "", |p| {
                                p.clip_mut(seq, clip)?.video.set_f(schemas::clip_video(), "opacity", (k % 90) as f32 + 1.0)
                            });
                        if let Err(e) = r {
                            panic!("{e:#}")
                        }
                    });
                c.metric("edit", Kind::Cpu, &edit);
                Ok(())
            },
        );
        if id == "edit" {
            s.key()
        }
    }
}
