//! Offscreen UI: the same passes as the window shell, driven by scripted events with explicit time, rendered to RGBA8 pixels.
use super::input::*;
use super::platform::HeadlessPlatform;
use super::{Id, Tree, Ui, auto};
use crate::color::Color;
use crate::render::{FrameOpts, Renderer, png};
use pn_base::{Context, Result, Vec2, vec2};

pub struct Headless {
    pub ui: Ui,
    size: Vec2,
    scale: f32,
    renderer: Option<Renderer>,
    /// Those of further windows that are shown again and again (`show_window`).
    others: Vec<(super::WindowId, Renderer)>,
    queue: Vec<Event>,
    mouse: Vec2,
    /// Fill behind everything.
    pub clear: Color,
    /// CPU time of the last frame in ms, GPU time of the last render in ms.
    pub cpu_ms: f64,
    pub gpu_ms: f64,
}
impl Headless {
    /// `w`×`h` points at `scale` device pixels per point. Reduced motion is off; tooltips and animations follow the stepped clock.
    pub fn new(w: f32, h: f32, scale: f32) -> Headless {
        let mut ui = Ui::new(Box::<HeadlessPlatform>::default());
        ui.set_recording(true);
        let clear = ui.theme.bg_app;
        Headless { ui, size: vec2(w, h), scale, renderer: None, others: vec![], queue: vec![], mouse: vec2(-1e4, -1e4), clear, cpu_ms: 0.0, gpu_ms: 0.0 }
    }
    pub fn platform(&mut self) -> &mut HeadlessPlatform {
        self.ui.plat.as_any().downcast_mut().expect("headless platform")
    }
    pub fn resize(&mut self, w: f32, h: f32, scale: f32) {
        self.size = vec2(w, h);
        self.scale = scale;
    }
    /// Queue an event for the next frame.
    pub fn event(&mut self, e: Event) -> &mut Self {
        match &e {
            Event::MouseMove { pos, .. } | Event::MouseDown { pos, .. } | Event::MouseUp { pos, .. } => self.mouse = *pos,
            _ => {}
        }
        self.queue.push(e);
        self
    }
    /// Advance the clock and build one frame from the queued events.
    pub fn step(&mut self, dt: f32, f: &mut dyn FnMut(&mut Ui)) {
        let mut ev = std::mem::take(&mut self.queue);
        // A captured cursor stands still.
        if self.ui.out.capture {
            let hold = self.ui.input.mouse;
            for e in &mut ev {
                match e {
                    Event::MouseMove { pos, .. } | Event::MouseUp { pos, .. } => *pos = hold,
                    _ => {}
                }
            }
        }
        let t = std::time::Instant::now();
        self.ui.set_viewport(self.size, self.scale, false);
        self.ui.frame(ev, dt, f);
        self.cpu_ms = t.elapsed().as_secs_f64() * 1e3;
    }
    /// Build frames until nothing animates (at most `max` seconds).
    pub fn settle(&mut self, max: f32, f: &mut dyn FnMut(&mut Ui)) {
        let mut t = 0.0;
        loop {
            self.step(1.0 / 60.0, f);
            t += 1.0 / 60.0;
            if !self.ui.out.repaint || t >= max {
                break;
            }
        }
    }
    /// Run script lines (see `core::auto`). Every line starts from a settled tree.
    pub fn run(&mut self, script: &str, f: &mut dyn FnMut(&mut Ui)) -> Result<()> {
        if self.ui.frame_no() == 0 {
            self.step(0.0, f);
        }
        for (n, line) in script.lines().enumerate() {
            let steps = auto::steps(&self.ui, line).with_context(|| format!("line {}: {}", n + 1, line.trim()))?;
            for s in steps {
                if let Some(id) = s.focus {
                    self.ui.set_focus(id, true);
                }
                for e in s.events {
                    self.event(e);
                }
                self.step(s.dt, f);
            }
        }
        Ok(())
    }
    /// Device pixel size of renders.
    pub fn pixel_size(&self) -> (u32, u32) {
        ((self.size.x * self.scale).round() as u32, (self.size.y * self.scale).round() as u32)
    }
    /// Render the last built frame: tightly packed RGBA8 rows.
    pub fn pixels(&mut self) -> Result<Vec<u8>> {
        let (w, h) = self.pixel_size();
        if self.renderer.is_none() {
            self.renderer = Some(Renderer::new()?);
        }
        let o = FrameOpts { clear: self.clear, wide: false, headroom: 1.0, time: self.ui.time() as f32 };
        let (px, ms) = self.renderer.as_mut().unwrap().render_rgba8(&mut self.ui.draw, w, h, &o)?;
        self.gpu_ms = ms;
        Ok(px)
    }
    /// Make what a window makes before its first frame: the renderer, and its pipelines for these formats.
    pub fn warm(&mut self, formats: &[pn_gpu::Fmt]) -> Result<()> {
        let r = Renderer::new()?;
        formats.iter().try_for_each(|f| r.warm(*f))?;
        self.renderer = Some(r);
        Ok(())
    }
    /// Encode and draw the last built frame without reading it back: (CPU ms to encode, GPU ms).
    pub fn render_timed(&mut self, f: pn_gpu::Fmt) -> Result<(f64, f64)> {
        let (w, h) = self.pixel_size();
        if self.renderer.is_none() {
            self.renderer = Some(Renderer::new()?);
        }
        let o = FrameOpts { clear: self.clear, wide: true, headroom: 1.0, time: 0.0 };
        self.renderer.as_mut().unwrap().render_discard(&mut self.ui.draw, w, h, f, &o)
    }
    /// Pixels of a further window: width, height, tightly packed RGBA8 rows.
    pub fn window_pixels(&mut self, key: &str) -> Result<(u32, u32, Vec<u8>)> {
        let id = self.ui.window_named(key).with_context(|| format!("no window '{key}'"))?;
        let o = FrameOpts { clear: self.clear, wide: false, headroom: 1.0, time: self.ui.time() as f32 };
        let p = self.ui.window_draw(id).with_context(|| format!("window '{key}' was not built"))?;
        let (w, h) = p.pixel_size();
        // every window has its own atlases, and so its own renderer
        let (px, ms) = Renderer::new()?.render_rgba8(p, w, h, &o)?;
        self.gpu_ms = ms;
        Ok((w, h, px))
    }
    /// Draw a further window as the shell does for its display, and read it back: width, height, tightly packed RGBA8 rows. (What is found when it is drawn is found now.)
    pub fn show_window(&mut self, id: super::WindowId) -> Result<(u32, u32, Vec<u8>)> {
        let o = FrameOpts { clear: self.clear, wide: false, headroom: 1.0, time: self.ui.time() as f32 };
        let p = self.ui.window_draw(id).context("a window that was built")?;
        let (w, h) = p.pixel_size();
        let i = match self.others.iter().position(|x| x.0 == id) {
            Some(i) => i,
            None => {
                self.others.push((id, Renderer::new()?));
                self.others.len() - 1
            }
        };
        let (px, ms) = self.others[i].1.render_rgba8(p, w, h, &o)?;
        self.gpu_ms = ms;
        Ok((w, h, px))
    }
    pub fn save_window_png(&mut self, key: &str, path: impl AsRef<std::path::Path>) -> Result<()> {
        let (w, h, px) = self.window_pixels(key)?;
        std::fs::write(path.as_ref(), png::encode_rgba(w, h, &px)).with_context(|| format!("cannot write {}", path.as_ref().display()))
    }
    pub fn png(&mut self) -> Result<Vec<u8>> {
        let (w, h) = self.pixel_size();
        let px = self.pixels()?;
        Ok(png::encode_rgba(w, h, &px))
    }
    pub fn save_png(&mut self, path: impl AsRef<std::path::Path>) -> Result<()> {
        let d = self.png()?;
        std::fs::write(path.as_ref(), d).with_context(|| format!("cannot write {}", path.as_ref().display()))
    }
    pub fn tree(&self) -> &Tree {
        self.ui.tree()
    }
    /// Text dump of the automation tree.
    pub fn dump(&self) -> String {
        self.ui.tree().dump()
    }
    pub fn focus(&self) -> Id {
        self.ui.focus()
    }

    // ---- shorthands for tests
    pub fn mouse_move(&mut self, x: f32, y: f32) -> &mut Self {
        let p = vec2(x, y);
        let d = if self.mouse.x < -1e3 { vec2(0.0, 0.0) } else { p - self.mouse };
        self.event(Event::MouseMove { pos: p, delta: d })
    }
    pub fn mouse_down(&mut self, x: f32, y: f32) -> &mut Self {
        self.event(Event::MouseDown { pos: vec2(x, y), button: MouseButton::Left, clicks: 1 })
    }
    pub fn mouse_up(&mut self, x: f32, y: f32) -> &mut Self {
        self.event(Event::MouseUp { pos: vec2(x, y), button: MouseButton::Left })
    }
    pub fn key(&mut self, s: &str) -> &mut Self {
        let k = Shortcut::parse(s).expect("shortcut");
        self.event(Event::Key { key: k.key, mods: k.mods, repeat: false });
        self.event(Event::KeyUp { key: k.key, mods: Mods::NONE });
        self.event(Event::Mods(Mods::NONE))
    }
    pub fn text(&mut self, s: &str) -> &mut Self {
        self.event(Event::Text(s.into()))
    }
}
