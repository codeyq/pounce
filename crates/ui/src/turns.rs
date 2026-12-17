//! Whose turn it is at a refresh: which window sets the pace of the frames, and when each of the others shows what was built. (Nothing of the system is in here: the shell tells what its
//! windows and display links do, and does what is answered; a test does the same with displays in its hand.)
use crate::core::WindowId;

#[derive(Debug)]
struct One {
    id: WindowId,
    /// Some of it can be seen.
    seen: bool,
    /// Its display refreshed since its last frame went out; a frame was built in between.
    due: bool,
    pending: bool,
    /// What it shows is chosen when it is drawn, for the refresh at which it is seen (`presented::follows`).
    film: bool,
    /// How long a refresh of its display lasts (s; 0: not known yet).
    lasts: f64,
}
/// The windows of the application, the main one first.
#[derive(Debug, Default)]
pub struct Turns(Vec<One>);
/// What the refresh of the display of a window asks for.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Turn {
    /// This window sets the pace: if anything is to be drawn, a frame is built now.
    pub paces: bool,
    /// The frame that was built last is shown in it now.
    pub show: bool,
    /// The same, if something else would be seen (`presented::news`).
    pub news: bool,
}
impl Turns {
    fn one(&mut self, id: WindowId) -> Option<&mut One> {
        self.0.iter_mut().find(|w| w.id == id)
    }
    pub fn open(&mut self, id: WindowId) {
        self.close(id);
        self.0.push(One { id, seen: true, due: true, pending: false, film: false, lasts: 0.0 });
        self.0.sort_by_key(|w| !w.id.is_main())
    }
    pub fn close(&mut self, id: WindowId) {
        self.0.retain(|w| w.id != id)
    }
    /// It can be seen, or not any more.
    pub fn see(&mut self, id: WindowId, on: bool) {
        if let Some(w) = self.one(id) {
            (w.seen, w.due) = (on, w.due || on)
        }
    }
    pub fn seen(&self, id: WindowId) -> bool {
        self.0.iter().any(|w| w.id == id && w.seen)
    }
    /// The next frame is shown in it at once (it has another size).
    pub fn at_once(&mut self, id: WindowId) {
        if let Some(w) = self.one(id) {
            w.due = true
        }
    }
    /// It still has to show the frame that was built last: nothing was free to draw into.
    pub fn again(&mut self, id: WindowId) {
        if let Some(w) = self.one(id) {
            w.pending = true
        }
    }
    pub fn pending(&self, id: WindowId) -> bool {
        self.0.iter().any(|w| w.id == id && w.pending)
    }
    /// The window that sets the pace: the main one while it can be seen; else one in which a film is looked at, and of several the one whose display is quickest.
    pub fn paces(&self) -> WindowId {
        let mut best: Option<&One> = None;
        for w in self.0.iter().filter(|w| w.seen) {
            if w.id.is_main() {
                return w.id;
            }
            // (two displays of about the same rate do not take turns)
            let quick = |b: &One| w.lasts > 0.0 && b.lasts > 0.0 && w.lasts < b.lasts * 0.95;
            if best.is_none_or(|b| (w.film && !b.film) || w.film == b.film && quick(b)) {
                best = Some(w)
            }
        }
        best.map_or(WindowId::MAIN, |w| w.id)
    }
    /// The display of a window refreshes; a refresh `lasts` so long (s). `soon`: a frame is being built, or will be at the next refresh.
    pub fn tick(&mut self, id: WindowId, lasts: f64, soon: bool) -> Turn {
        let paces = self.paces() == id;
        let Some(w) = self.one(id) else { return Turn::default() };
        (w.due, w.lasts) = (true, lasts);
        if paces {
            return Turn { paces, show: std::mem::take(&mut w.pending) && !soon, news: false };
        }
        let late = std::mem::take(&mut w.pending);
        // (the frame that comes is shown at once; but a film that is seen goes by the refreshes of this display, not by those for which the frames are built)
        let show = late && (w.film || !soon);
        Turn { paces, show, news: w.film && !show }
    }
    /// A frame was built: the windows beside the main one that show it now. The others do as soon as their display is ready. `at_once`: it must not wait (it is being resized).
    pub fn built(&mut self, at_once: impl Fn(WindowId) -> bool) -> Vec<WindowId> {
        let paces = self.paces();
        let mut now = vec![];
        for w in self.0.iter_mut().filter(|w| w.seen && !w.id.is_main()) {
            let film = w.film && w.id != paces;
            if at_once(w.id) || w.due && !film {
                now.push(w.id)
            } else {
                w.pending = true
            }
        }
        now
    }
    /// The frame goes out in this window. `film`: what it shows was chosen now.
    pub fn shown(&mut self, id: WindowId, film: bool) {
        if let Some(w) = self.one(id) {
            (w.due, w.pending, w.film) = (false, false, film)
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const A: WindowId = WindowId::MAIN;
    const B: WindowId = WindowId(1);
    const C: WindowId = WindowId(2);
    fn three() -> Turns {
        let mut t = Turns::default();
        [B, A, C].into_iter().for_each(|w| t.open(w));
        t
    }
    /// The main window sets the pace while it can be seen; then one with a film, then the quickest.
    #[test]
    fn one_window_sets_the_pace() {
        let mut t = three();
        assert_eq!(t.paces(), A);
        t.see(A, false);
        assert_eq!(t.paces(), B);
        t.tick(B, 1.0 / 60.0, false);
        t.tick(C, 1.0 / 120.0, false);
        assert_eq!(t.paces(), C, "the quicker one");
        t.tick(C, 1.0 / 60.5, false);
        assert_eq!(t.paces(), B, "about the same: the first one, and they do not take turns");
        t.tick(C, 1.0 / 30.0, false);
        t.shown(C, true);
        assert_eq!(t.paces(), C, "the one with the film");
        t.see(C, false);
        assert_eq!(t.paces(), B);
        t.close(B);
        assert_eq!(t.paces(), A, "nothing can be seen");
        t.see(A, true);
        assert_eq!(t.paces(), A);
    }
    /// What is no film is shown with the frame that is built when its display has refreshed since, else when it does.
    #[test]
    fn a_window_shows_a_frame_when_its_display_is_ready() {
        let mut t = three();
        assert_eq!(t.built(|_| false), vec![B, C], "new windows show the first one");
        t.shown(B, false);
        t.shown(C, false);
        assert!(t.built(|_| false).is_empty() && t.pending(B) && t.pending(C));
        assert_eq!(t.tick(B, 0.02, false), Turn { show: true, ..Turn::default() }, "nothing else comes: it is shown");
        t.shown(B, false);
        assert_eq!(t.tick(C, 0.02, true), Turn::default(), "a frame comes soon");
        assert_eq!(t.built(|_| false), vec![C]);
        assert_eq!(t.built(|w| w == B), vec![B, C], "one that is being resized does not wait");
        assert_eq!(t.tick(A, 0.01, true), Turn { paces: true, ..Turn::default() });
        // nothing was free to draw into
        t.shown(C, false);
        t.again(C);
        assert!(t.tick(C, 0.02, false).show);
    }
    /// A film is shown at each refresh of its own display, whatever the pace is.
    #[test]
    fn a_film_goes_by_its_own_display() {
        let mut t = three();
        t.close(C);
        t.shown(B, true);
        t.tick(B, 0.02, true);
        assert!(t.built(|_| false).is_empty(), "not with the frame");
        assert_eq!(t.tick(B, 0.02, true), Turn { show: true, ..Turn::default() });
        t.shown(B, true);
        assert_eq!(t.tick(B, 0.02, true), Turn { news: true, ..Turn::default() }, "no frame since: only if another picture is due");
        // it sets the pace: what is built is for it
        t.see(A, false);
        assert!(t.tick(B, 0.02, true).paces);
        assert_eq!(t.built(|_| false), vec![B]);
        // it stands: a window like any other
        t.see(A, true);
        t.shown(B, false);
        t.tick(B, 0.02, true);
        assert_eq!(t.built(|_| false), vec![B]);
    }
}
