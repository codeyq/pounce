//! `ui-perf`: what is made ahead at the start is not made by the thread of the window as well, however fast the window is. (A process of its own: shaders that
//! another test made are there.)
use pn_base::*;
use pn_commands::App;
use pn_engine::Engine;
use pn_model::*;
use pn_ui::prelude::{Headless, Ui, vec2};
use pn_views::{Page, Shell};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[test]
fn a_window_does_not_wait_for_what_is_made_ahead() {
    let film = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/kit/Patterns/counter-25.mp4");
    if !film.exists() {
        pn_base::skips::missing("media/kit");
        return;
    }
    let _home = pn_base::Home::new();
    let r = FrameRate::new(25, 1);
    let mut p = Project { uuid: new_uuid(), next_id: 1, ..Default::default() };
    let mut m = pn_engine::import::item(&film.canonicalize().unwrap()).unwrap();
    m.id = p.new_id();
    let media = m.id;
    p.media.insert(media, Arc::new(m));
    let c = Clip { id: p.new_id(), media, name: "counter".into(), dur: r.from_frame(50), ..Default::default() };
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence { rate: r, width: 1920, height: 1080, video: vec![Arc::new(t)], ..Default::default() });
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    let pb = e.playback.clone();
    let mut sh = Shell::new(App::new(e));
    // (a page without scopes: what comes back to the viewer is the viewer's own doing)
    sh.s.page = Page::Edit;
    let mut h = Headless::new(1728.0, 1117.0, 2.0);
    h.platform().inset = 84.0;
    // as the application does, with a window that is faster than anything: it has a picture, and the preparation begins
    let end = Instant::now() + Duration::from_secs(120);
    let mut frame = |h: &mut Headless, page: Page| {
        assert!(Instant::now() < end, "it never came so far");
        sh.s.page = page;
        h.step(1.0 / 120.0, &mut |ui: &mut Ui| sh.ui(ui));
    };
    while !pb.current().is_some_and(|f| f.complete) {
        frame(&mut h, Page::Edit);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!pn_render::preparing(pn_render::Made::Viewer), "nobody prepares anything yet");
    let before = pn_gpu::made_here();
    pn_render::SLOWER.store(150, std::sync::atomic::Ordering::Release);
    pn_views::app::prepare();
    assert!(pn_render::preparing(pn_render::Made::Viewer) && pn_render::preparing(pn_render::Made::Scopes));
    let mut early = 0;
    while pn_render::preparing(pn_render::Made::Viewer) {
        frame(&mut h, Page::Edit);
        h.render_timed(pn_gpu::fmt::BGR10A2).unwrap();
        early += 1;
        assert!(h.ui.out.repaint || !pn_render::preparing(pn_render::Made::Viewer), "nobody comes back to the viewer");
        std::thread::sleep(Duration::from_millis(4));
    }
    while pn_render::preparing(pn_render::Made::Scopes) {
        frame(&mut h, Page::Color);
        h.render_timed(pn_gpu::fmt::BGR10A2).unwrap();
        early += 1;
        assert!(h.ui.out.repaint || !pn_render::preparing(pn_render::Made::Scopes), "nobody comes back to the scopes");
        std::thread::sleep(Duration::from_millis(4));
    }
    for _ in 0..40 {
        frame(&mut h, Page::Color);
        h.render_timed(pn_gpu::fmt::BGR10A2).unwrap();
        std::thread::sleep(Duration::from_millis(4));
    }
    // (what the window draws itself with is another matter, and not prepared here)
    let made: Vec<String> = pn_gpu::made_here_since(before).into_iter().filter(|n| n.starts_with("viewer") || n.starts_with("vw_") || n.starts_with("scopes") || n.starts_with("sc_")).collect();
    assert!(made.is_empty() && early > 0, "made by the thread of the window, {early} frames early: {made:?}");
    // and the picture is seen: what lies in the middle of the viewer is not one grey
    let v = ["viewer/program", "viewer/canvas", "viewer"].iter().find_map(|x| h.tree().find(x)).map(|n| n.rect).unwrap_or_else(|| panic!("no viewer:\n{}", h.dump()));
    let (w, px) = (h.pixel_size().0 as usize, h.pixels().unwrap());
    let at = |x: f32, y: f32| px[((y * 2.0) as usize * w + (x * 2.0) as usize) * 4..][..3].to_vec();
    let some: std::collections::BTreeSet<Vec<u8>> = (0..60).flat_map(|i| (0..20).map(move |k| vec2(0.2 + i as f32 * 0.01, 0.3 + k as f32 * 0.02))).map(|f| at(v.x + v.w * f.x, v.y + v.h * f.y)).collect();
    assert!(some.len() > 8, "the viewer is empty: {} colours", some.len());
}
