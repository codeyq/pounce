//! Frames: when they happen, what they do, how they are presented.
use super::app::{self, Request, g};
use super::{App, AppEvent, menu, window};
use crate::core::{Event, FrameStats, Ui, WindowId, scale_event};
use crate::i18n::{Lang, lang};
use crate::render::{FrameOpts, Renderer};
use pn_base::{Result, Vec2, loge};
use pn_gpu::gpu;
use std::time::Instant;

/// The interface and its application.
pub(super) struct Core {
    pub ui: Ui,
    pub app: Box<dyn App>,
    renderer: Renderer,
    /// Renderers of further windows: each has the atlases of its painter.
    others: Vec<(WindowId, Renderer)>,
    last: Option<Instant>,
    lang: Lang,
    /// What the menu bar was built of: the application's own, and the keys of the commands (which a page may take for a profile of controls).
    menu_key: (u64, u64),
}
impl Core {
    pub fn new(ui: Ui, app: Box<dyn App>) -> Result<Core> {
        let renderer = Renderer::new()?;
        renderer.warm(pn_gpu::fmt::BGR10A2)?;
        renderer.warm(pn_gpu::fmt::RGBA16F)?;
        Ok(Core { ui, app, renderer, others: vec![], last: None, lang: lang(), menu_key: (0, 0) })
    }
    fn run(&mut self, visible: bool) {
        let Some(v) = window::viewport(WindowId::MAIN) else { return };
        let now = Instant::now();
        let dt = self.last.map_or(0.0, |l| (now - l).as_secs_f32()).min(3600.0);
        self.last = Some(now);
        for e in g(|s| std::mem::take(&mut *s.app_events.borrow_mut())) {
            self.app.event(e, &mut self.ui);
        }
        let mut events = g(|s| std::mem::take(&mut *s.events.borrow_mut()));
        // Scripts speak in points of the interface.
        let k = self.ui.opts.scale.clamp(0.5, 3.0);
        events.extend(self.app.replay(&mut self.ui).into_iter().map(|e| scale_event(e, k)));
        self.ui.set_viewport(v.size, v.scale, true);
        let app = &mut self.app;
        self.ui.frame(events, dt, &mut |ui| app.ui(ui));
        let key = (self.app.menu_key(), self.ui.cmds.revision());
        if lang() != self.lang || key != self.menu_key {
            self.lang = lang();
            self.menu_key = key;
            menu::invalidate();
        }
        let built = now.elapsed();
        if visible {
            self.present(WindowId::MAIN, &v, now, built);
        }
        let open = self.ui.windows();
        self.others.retain(|o| open.contains(&o.0));
        for id in g(|s| s.turns.borrow_mut().built(window::live_resize)).into_iter().filter(|id| open.contains(id)) {
            self.present_other(id);
        }
        self.app.after_frame(&mut self.ui, &mut self.renderer);
        super::ax::after(&self.ui);
        self.ui.stats.frames += 1;
        self.ui.stats.hz = v.hz;
    }
    /// Show what was built last in a further window.
    fn present_other(&mut self, id: WindowId) {
        if let Some(v) = window::viewport(id) {
            self.present(id, &v, Instant::now(), std::time::Duration::ZERO);
        }
    }
    fn present(&mut self, id: WindowId, v: &window::Viewport, t0: Instant, built: std::time::Duration) {
        let sync = window::live_resize(id);
        let t1 = Instant::now();
        let Some(d) = window::with(id, |w| w.surface.next()).flatten() else {
            // No drawable (covered, asleep): try again with the next tick.
            if id.is_main() {
                self.ui.out.repaint = true;
            } else {
                g(|s| s.turns.borrow_mut().again(id));
            }
            return;
        };
        let wait = t1.elapsed().as_secs_f32() * 1e3;
        // Two buffers give the lowest latency; three when the GPU is too busy for that.
        window::with(id, |w| {
            w.waits.set(if wait > 4.0 { w.waits.get() + 2 } else { w.waits.get().saturating_sub(1) });
            if w.waits.get() > 16 {
                w.surface.set_buffers(3);
                w.waits.set(0);
            }
        });
        let o = FrameOpts { clear: self.ui.theme.bg_app, wide: true, headroom: v.headroom, time: self.ui.time() as f32 };
        let renderer = if id.is_main() {
            &mut self.renderer
        } else {
            let k = match self.others.iter().position(|o| o.0 == id) {
                Some(k) => k,
                None => match Renderer::new() {
                    Ok(r) => {
                        self.others.push((id, r));
                        self.others.len() - 1
                    }
                    Err(e) => return loge!("ui", "no renderer for a window: {e:#}"),
                },
            };
            &mut self.others[k].1
        };
        let Some(p) = self.ui.window_draw(id) else { return };
        let mut cmd = gpu().main.cmd(if id.is_main() { "ui.frame" } else { "ui.window" });
        // (a film in a further window is chosen while that is encoded, for the refresh of its own display)
        let (r, goes) = crate::presented::showing(id, window::next_refresh(id).filter(|_| !id.is_main()), || renderer.encode(&mut cmd, d.tex(), p, &o));
        g(|s| s.turns.borrow_mut().shown(id, goes.is_some()));
        if let Err(e) = r {
            loge!("ui", "frame failed: {e:#}");
            return;
        }
        if let Some(n) = goes {
            d.on_presented(move |at| crate::presented::came(n, at))
        }
        if sync {
            cmd.commit_present_sync(d);
        } else {
            cmd.present(&d);
            cmd.commit();
        }
        if !id.is_main() {
            return;
        }
        let total = t0.elapsed().as_secs_f32() * 1e3;
        let s = &mut self.ui.stats;
        let cpu = (total - wait).max(built.as_secs_f32() * 1e3);
        *s = FrameStats {
            cpu_ms: s.cpu_ms + (cpu - s.cpu_ms) * 0.1,
            gpu_ms: self.renderer.gpu_ms() as f32,
            wait_ms: s.wait_ms + (wait - s.wait_ms) * 0.1,
            ..*s
        };
    }
}
/// Use the core between frames. None while a frame is running.
pub(super) fn with_core<R>(f: impl FnOnce(&mut Core) -> R) -> Option<R> {
    let mut c = g(|s| s.core.try_borrow_mut().ok()?.take())?;
    let r = f(&mut c);
    g(|s| *s.core.borrow_mut() = Some(c));
    Some(r)
}
/// Some window can be seen.
pub(super) fn any_visible() -> bool {
    let mut on = g(|s| s.visible.get());
    window::each(|w| on |= !w.id.is_main() && window::seen(w));
    on
}
/// Make sure a frame happens soon. After a pause it happens right away, so that the first response is in the next refresh.
pub(super) fn request() {
    let first = g(|s| !s.want.replace(true));
    let idle = window::paused();
    if !any_visible() {
        // Nothing to show: events and commands are still handled, a few times per second.
        if first {
            app::after(0.1, || {
                if g(|s| s.want.get()) && !any_visible() {
                    run();
                }
            });
        }
        return;
    }
    if idle {
        window::pause_links(false);
        g(|s| s.idle.set(0));
        if !g(|s| s.in_frame.get()) {
            // Other events of this run loop turn join the frame.
            dispatch2::DispatchQueue::main().exec_async(|| {
                if g(|s| s.want.get()) {
                    run();
                }
            });
        }
    }
}
/// Refresh of the display a window is on.
pub(super) fn tick(id: WindowId) {
    let refresh = window::refresh_of(id);
    let turn = g(|s| s.turns.borrow_mut().tick(id, refresh.map_or(0.0, |r| r.1), s.want.get() || s.in_frame.get()));
    if !g(|s| s.in_frame.get()) && (turn.show || turn.news && crate::presented::news(id, refresh)) {
        // A frame was built before this display was ready for it, or a film goes on in it.
        pn_gpu::autorelease(|| with_core(|c| c.present_other(id)));
    }
    if !turn.paces {
        return;
    }
    // What is built now is for this refresh of this window.
    crate::presented::paces(id);
    crate::presented::of(id);
    if let Some((at, lasts)) = refresh {
        crate::presented::begins(at, lasts)
    }
    pace();
    crate::presented::of(id);
    crate::presented::ends()
}
/// The window that sets the pace is ready for a frame.
fn pace() {
    if g(|s| s.want.get()) {
        g(|s| s.idle.set(0));
        run();
    } else if g(|s| s.idle.replace(s.idle.get() + 1)) > 12 {
        window::pause_links(true);
    }
}
/// Build and show a frame now.
pub(super) fn run() {
    if g(|s| s.in_frame.replace(true)) {
        g(|s| s.want.set(true));
        return;
    }
    g(|s| s.want.set(false));
    let visible = g(|s| s.visible.get());
    let out = pn_gpu::autorelease(|| {
        with_core(|c| {
            c.run(visible);
            let k = c.ui.opts.scale.clamp(0.5, 3.0);
            let scale = |r: pn_base::Rect| pn_base::rect(r.x * k, r.y * k, r.w * k, r.h * k);
            let mut ime = c.ui.out.ime.clone();
            if let Some(i) = &mut ime {
                i.caret = scale(i.caret);
            }
            let first: Vec<(WindowId, pn_base::Rect)> = c.ui.m.first_click.iter().map(|r| (r.0, scale(r.1))).collect();
            (c.ui.out.clone(), ime, first)
        })
    });
    g(|s| s.in_frame.set(false));
    let Some((out, ime, first)) = out else { return };
    g(|s| {
        s.ime_win.set(out.ime_window);
        s.dragging.set(out.dragging);
    });
    super::view::set_ime(ime);
    g(|s| {
        *s.first_click.borrow_mut() = first;
        s.accept_files.set(out.accept_files);
    });
    super::cursor::apply(out.cursor, out.capture);
    if out.drag_window {
        g(|s| s.requests.borrow_mut().push(Request::DragWindow));
    }
    if out.title_action {
        g(|s| s.requests.borrow_mut().push(Request::TitleAction));
    }
    // Pending timers of earlier frames are obsolete.
    g(|s| s.timer.set(s.timer.get() + 1));
    for r in g(|s| std::mem::take(&mut *s.requests.borrow_mut())) {
        window::perform(r);
    }
    menu::rebuild_if_needed();
    if out.repaint || g(|s| !s.events.borrow().is_empty()) {
        if any_visible() {
            g(|s| s.want.set(true));
            window::pause_links(false);
        } else {
            g(|s| s.want.set(false));
            request();
        }
    } else if let Some(t) = out.repaint_after {
        let n = g(|s| s.timer.get());
        app::after(t, move || {
            if g(|s| s.timer.get() == n) {
                app::push(Event::Tick);
            }
        });
    }
}
/// The main window became visible or covered.
pub(super) fn set_visible(on: bool) {
    if g(|s| s.visible.replace(on)) == on {
        return;
    }
    window::pause_links(true);
    app::push_app(AppEvent::Visible(on));
}
pub(super) fn pointer() -> Vec2 {
    g(|s| s.pointer.get())
}
