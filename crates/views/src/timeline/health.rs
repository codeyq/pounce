//! What is known about the media of the visible clips: cannot be read, damaged in places. Asked once per clip and state (the engine opens nothing
//! for it); the sound is asked again now and then, because its damage is found while it is read.
use super::prelude::*;
use pn_engine::Engine;
use pn_engine::damage::{ClipHealth, ClipState};
use std::rc::Rc;

#[derive(Default)]
pub struct Health {
    rev: u64,
    project: usize,
    made: f64,
    map: HashMap<Id, (usize, Option<Rc<ClipHealth>>)>,
}
impl Health {
    /// Once per painting.
    pub fn begin(&mut self, e: &Engine, p: &ProjectRef, now: f64) {
        let key = (e.health_rev(), Arc::as_ptr(p) as usize);
        if (self.rev, self.project) != key || now - self.made > 2.0 {
            self.map.clear();
            (self.rev, self.project, self.made) = (key.0, key.1, now);
        }
    }
    /// None: nothing is wrong as far as is known. What is offline is drawn without asking.
    pub fn of(&mut self, e: &Engine, p: &Project, c: &ClipRef, k: TrackKind) -> Option<Rc<ClipHealth>> {
        if c.kind != ClipKind::Media {
            return None;
        }
        let key = Arc::as_ptr(c) as usize;
        match self.map.get(&c.id) {
            Some((at, h)) if *at == key => h.clone(),
            _ => {
                let h = e.clip_health(p, c, k == TrackKind::Video).filter(|h| h.state != ClipState::Offline).map(Rc::new);
                self.map.insert(c.id, (key, h.clone()));
                h
            }
        }
    }
}
/// In words, for the tooltip.
pub fn words(h: &ClipHealth) -> String {
    match h.state {
        ClipState::Offline => tr("tl.offline").text.into(),
        ClipState::Unreadable => tr("tl.unreadable").text.into(),
        ClipState::Behind => trf("tl.behind", &[("s", &format!("{:.2}", h.by.secs()))]),
        ClipState::Damaged => trf("tl.damaged", &[("n", &h.ranges.len().to_string())]),
    }
}
/// Damaged stretches at the bottom edge of the clips.
pub fn paint(ui: &mut Ui, g: &super::geom::Geom, list: &[super::clip::Vis]) {
    if !ui.draw.enabled {
        return;
    }
    let t = ui.theme;
    for v in list.iter().filter(|v| v.r.w >= 4.0) {
        let Some(h) = v.health.as_ref().filter(|h| matches!(h.state, ClipState::Damaged | ClipState::Behind)) else { continue };
        for (a, b) in &h.ranges {
            let (x0, x1) = (g.ax.x((*a).max(v.c.start)), g.ax.x((*b).min(v.c.end())));
            let x1 = x1.max(x0 + 3.0).min(v.r.r());
            let x0 = x0.min(x1 - 3.0).max(v.r.x);
            ui.draw.rect(rect(x0, v.r.b() - 3.0, x1 - x0, 3.0), t.err);
        }
    }
}
