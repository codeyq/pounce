//! Drag-and-drop payloads between widgets of the window, with a ghost that follows the pointer.
use super::{Cursor, Id, Response, Ui, Z_GHOST};
use pn_base::{Rect, Vec2};
use std::any::Any;
use std::rc::Rc;

/// Paints the ghost; the argument is the pointer position.
pub type Ghost = Rc<dyn Fn(&mut Ui, Vec2)>;
pub(crate) struct Dnd {
    pub source: Id,
    pub payload: Rc<dyn Any>,
    pub ghost: Option<Ghost>,
    /// What a drop here would do, in words, and whether it is refused.
    pub words: Option<(String, bool)>,
    /// A target accepted the payload under the pointer (this pass / previous pass).
    pub over: bool,
    pub dropped: bool,
    pub files: Vec<std::path::PathBuf>,
}
/// State of a drop target while a matching payload is being dragged.
pub struct Drop<T> {
    pub payload: Rc<T>,
    /// The pointer is over the target.
    pub over: bool,
    /// The payload was dropped here in this pass.
    pub dropped: bool,
    pub pos: Vec2,
}
/// Files of another application over a rect.
#[derive(Clone, Debug)]
pub struct FilesOver {
    pub pos: Vec2,
    pub paths: Vec<std::path::PathBuf>,
    /// Dropped in this pass.
    pub dropped: bool,
}
impl Ui {
    /// Start a drag when the response begins dragging. `payload` is created once; `ghost` paints it near the pointer.
    pub fn drag_source<T: 'static>(&mut self, r: &Response, payload: impl FnOnce() -> T, ghost: impl Fn(&mut Ui, Vec2) + 'static) -> bool {
        if r.drag_started && r.button == super::MouseButton::Left {
            self.m.dnd = Some(Dnd {
                source: r.id,
                payload: Rc::new(payload()),
                ghost: Some(Rc::new(ghost)),
                words: None,
                over: false,
                dropped: false,
                files: vec![],
            });
            self.m.tip.hide();
        }
        self.m.dnd.as_ref().is_some_and(|d| d.source == r.id)
    }
    /// Files handed to other applications when the drag leaves the window.
    pub fn drag_source_files(&mut self, r: &Response, files: impl FnOnce() -> Vec<std::path::PathBuf>) {
        if r.drag_started {
            let f = files();
            if let Some(d) = &mut self.m.dnd {
                if d.source == r.id {
                    d.files = f;
                }
            }
        }
    }
    /// Payload currently being dragged, if it is a `T`.
    pub fn dragged<T: 'static>(&self) -> Option<Rc<T>> {
        self.m.dnd.as_ref()?.payload.clone().downcast::<T>().ok()
    }
    pub fn dragging_any(&self) -> bool {
        self.m.dnd.is_some()
    }
    /// Source widget of the current drag.
    pub fn drag_source_id(&self) -> Id {
        self.m.dnd.as_ref().map_or(Id::NONE, |d| d.source)
    }
    /// Offer a rect as a target for payloads of type `T` that `accept` likes. Nested targets: call the inner one first.
    pub fn drop_target<T: 'static>(&mut self, r: Rect, accept: impl FnOnce(&T) -> bool) -> Option<Drop<T>> {
        let p = self.dragged::<T>()?;
        let over = self.over(r) && !self.m.dnd.as_ref().unwrap().over && accept(&p);
        let released = self.input.released == Some(super::MouseButton::Left);
        let d = self.m.dnd.as_mut().unwrap();
        if over {
            d.over = true;
            d.dropped |= released;
        }
        Some(Drop { payload: p, over, dropped: over && released, pos: self.input.mouse })
    }
    /// Files dragged from other applications over this rect.
    pub fn files_over(&mut self, r: Rect) -> Option<FilesOver> {
        let f = self.input.files.clone()?;
        if f.phase == super::DragPhase::Leave || !self.over(r) {
            return None;
        }
        self.out.accept_files = true;
        Some(FilesOver { pos: f.pos, paths: f.paths, dropped: f.phase == super::DragPhase::Drop })
    }
    /// For ghosts: what a drop here would do.
    pub fn take_drag_words(&mut self) -> Option<(String, bool)> {
        self.m.dnd.as_mut()?.words.take()
    }
    /// Cancel the current drag.
    pub fn cancel_drag(&mut self) {
        self.m.dnd = None;
        self.m.active = None;
    }
    pub(crate) fn end_dnd(&mut self) {
        self.out.dragging = self.m.dnd.is_some();
        if self.m.dnd.is_some() {
            let w = self.input.win;
            self.in_window(w, Ui::end_dnd_here);
        }
    }
    fn end_dnd_here(&mut self) {
        let Some(d) = &mut self.m.dnd else { return };
        let (over, ghost) = (d.over, d.ghost.clone());
        d.over = false;
        if self.input.take(super::Mods::NONE, super::Key::Escape) {
            self.cancel_drag();
            self.relayout = true;
            return;
        }
        if self.input.released == Some(super::MouseButton::Left) || !self.input.any_down() && self.m.active.is_none() {
            self.end_drop();
            self.m.dnd = None;
            self.relayout = true;
            return;
        }
        let p = self.input.mouse;
        if super::platform::outside(self.size(), p) {
            if let Some(d) = &mut self.m.dnd {
                let files = std::mem::take(&mut d.files);
                if !files.is_empty() {
                    self.plat.drag_files(&files);
                    self.cancel_drag();
                    return;
                }
            }
        }
        self.out.cursor = if over { if self.input.mods.alt() { Cursor::Copy } else { Cursor::Grabbing } } else { Cursor::Grabbing };
        if let Some(g) = ghost {
            let old = self.draw.push_layer(Z_GHOST);
            g(self, p);
            // a ghost that does not say it itself has the words below it
            if let Some((w, warn)) = self.take_drag_words() {
                self.words_plate(pn_base::vec2(p.x + 12.0, p.y + 40.0), &w, warn);
            }
            self.draw.pop_layer(old);
        }
    }
}
