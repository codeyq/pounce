//! Pictures of projects for the list of recent ones (7.8): the frame at the playhead, made in the background when the project was opened or
//! written and nobody is working at that moment, at most once a minute.
use crate::session::Session;
use pn_base::*;
use pn_engine::thumbs::Prio;
use pn_media::ImageFormat;
use pn_ui::prelude::Ui;
use std::time::{Duration, Instant};

/// Rows of the picture that is kept.
const H: u32 = 180;
/// The window has settled before it is made.
const SETTLE: Duration = Duration::from_millis(1500);
const PAUSE: Duration = Duration::from_secs(60);
/// After this long there is no picture (its media are missing).
const PATIENCE: Duration = Duration::from_secs(20);

#[derive(Default)]
pub struct Posters {
    /// Wanted since, and the opening of the document it is wanted of.
    due: Option<(Instant, u64)>,
    /// Asked for since.
    asked: Option<Instant>,
    /// Made last, of which opening.
    made: Option<(Instant, u64)>,
}
/// The open project got a file, or its file another state.
pub fn want(s: &mut Session) {
    let opened = s.app.engine.doc.opened();
    let w = &mut s.win.posters;
    if w.due.is_none_or(|d| d.1 != opened) {
        (w.due, w.asked) = (Some((Instant::now(), opened)), None)
    }
}
/// Once per pass.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    let Some((at, of)) = s.win.posters.due else { return };
    let doc = &s.app.engine.doc;
    let p = s.f.p.clone();
    let q = s.seq().filter(|q| q.duration() > Time::ZERO).cloned();
    let (Some(q), true) = (q, s.open && of == doc.opened() && !p.path.is_empty() && p.sealed.is_none()) else {
        (s.win.posters.due, s.win.posters.asked) = (None, None);
        return;
    };
    let w = &s.win.posters;
    let pause = w.made.filter(|m| m.1 == of).map_or(Duration::ZERO, |m| PAUSE.saturating_sub(m.0.elapsed()));
    let wait = SETTLE.saturating_sub(at.elapsed()).max(pause);
    if !wait.is_zero() || s.f.playing || s.dragging() {
        ui.repaint_after(wait.as_secs_f32().max(0.5));
        return;
    }
    let asked = *s.win.posters.asked.get_or_insert_with(Instant::now);
    let t = q.rate.snap_down(s.f.t.clamp(Time::ZERO, q.duration() - q.rate.frame_dur()));
    let key = hash64(format!("poster/{of}/{}/{}", s.f.rev, q.id).as_bytes(), 0);
    let Some(tex) = s.app.engine.thumbs.timeline(key, &p, &q, t, None, H, Prio::Ahead) else {
        if asked.elapsed() > PATIENCE {
            (s.win.posters.due, s.win.posters.asked) = (None, None)
        } else {
            ui.repaint_after(0.25)
        }
        return;
    };
    s.win.posters = Posters { made: Some((Instant::now(), of)), ..Default::default() };
    let (app, wake, path) = (s.app.clone(), ui.waker(), p.path.clone());
    sys::spawn("pounce.poster", sys::Qos::Utility, move || {
        let kept = pn_gpu::autorelease(|| -> Result<()> {
            let i = pn_render::output::read_image(&pn_gpu::gpu().background, &tex, "srgb")?;
            app.recent.picture(&path, &pn_media::encode_image(&i, ImageFormat::Jpeg, 0.85)?)
        });
        if let Err(e) = kept {
            logd!("recent", "no picture of {path}: {e:#}")
        }
        wake.wake()
    });
}
