//! A second world over the first one (a replay): the same window, with everything that survives between passes of its own. What lies below is put aside whole and comes
//! back as it was: scrolling, open lists and sections, the keyboard, what is half typed, the sizes of panels. Nothing of one is seen by the other.
use super::{Id, Mem, Persist, Ui};
use pn_base::Rect;

#[derive(Default)]
pub(crate) struct Below {
    under: Option<Box<(Mem, Persist)>>,
    /// Asked for in the last frame: true to go up, false to come back.
    to: Option<bool>,
}
impl Ui {
    /// The next frame is built in a world of its own. It begins with the panels as they are sized and arranged here.
    pub fn enter_world(&mut self) {
        self.world.to = Some(true);
        self.repaint();
    }
    /// The next frame is the world below again.
    pub fn leave_world(&mut self) {
        self.world.to = Some(false);
        self.repaint();
    }
    /// Above everything of a world but what is at the pointer: the strip of a replay, its pointer. `all`: nothing below is reached by the pointer or the keys.
    pub fn above_world<R>(&mut self, block: Rect, all: bool, f: impl FnOnce(&mut Ui) -> R) -> R {
        self.layer(super::Z_TOAST + 200, if all { self.screen() } else { block }, all, Id::NONE, f)
    }
    /// What is built in `f` has the window without its lowest `strip` points.
    pub fn above_strip<R>(&mut self, strip: f32, f: impl FnOnce(&mut Ui) -> R) -> R {
        let whole = self.size;
        self.size.y = (whole.y - strip).max(1.0);
        let full = self.screen();
        let gap = self.default_gap;
        self.regions.push(super::layout::Region::new(full, super::layout::Dir::Col, gap));
        let r = f(self);
        self.regions.pop();
        self.size = whole;
        r
    }
    /// This pass is built over another world.
    pub fn in_world(&self) -> bool {
        self.world.under.is_some()
    }
    /// Between two frames, never inside of one.
    pub(crate) fn change_world(&mut self) {
        match self.world.to.take() {
            Some(true) if self.world.under.is_none() => {
                let mut m = Mem::new();
                // (further windows are the display's: those that nobody builds are closed, and opened again when somebody does)
                std::mem::swap(&mut m.windows, &mut self.m.windows);
                let was = std::mem::replace(&mut self.m, m);
                let mut sizes = self.persist.clone();
                sizes.dirty = false;
                let was_sizes = std::mem::replace(&mut self.persist, sizes);
                self.world.under = Some(Box::new((was, was_sizes)));
            }
            Some(false) => {
                let Some(b) = self.world.under.take() else { return };
                let (mut m, sizes) = *b;
                std::mem::swap(&mut m.windows, &mut self.m.windows);
                (self.m, self.persist) = (m, sizes);
                // (a button that was down when it was left has come up since)
                self.m.active = None;
                self.m.dnd = None;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::prelude::*;
    /// What lies below comes back as it was, and nothing of the upper world is in it.
    #[test]
    fn the_world_below_comes_back_as_it_was() {
        let mut h = Headless::new(400.0, 300.0, 1.0);
        let id = Id::new("kept");
        h.step(0.01, &mut |ui: &mut Ui| {
            *ui.state::<u32>(id) = 7;
            ui.persist.set("size", "120");
            ui.set_focus(Id::new("field"), true);
            ui.enter_world();
            assert!(!ui.in_world(), "not in the middle of a frame");
        });
        let mut passes = 0;
        h.step(0.01, &mut |ui: &mut Ui| {
            passes += 1;
            assert!(ui.in_world());
            if passes == 1 {
                assert_eq!(*ui.state::<u32>(id), 0);
            }
            assert_eq!(ui.persist.get("size").filter(|_| passes == 1), (passes == 1).then_some("120"));
            *ui.state::<u32>(id) = 9;
            ui.persist.set("size", "300");
            ui.persist.set("other", "1");
        });
        h.step(0.01, &mut |ui: &mut Ui| ui.leave_world());
        h.step(0.01, &mut |ui: &mut Ui| {
            assert!(!ui.in_world());
            assert_eq!(*ui.state::<u32>(id), 7);
            assert_eq!((ui.persist.get("size"), ui.persist.get("other")), (Some("120"), None));
        });
        // twice up is once up, and down from the ground is nothing
        h.step(0.01, &mut |ui: &mut Ui| ui.leave_world());
        h.step(0.01, &mut |ui: &mut Ui| assert!(!ui.in_world()));
    }
}
