//! What a person is in the middle of stays theirs, whatever comes meanwhile (G-05): a photo from the camera, photos that are merged, what was looked for and is found, what an agent or another
//! computer changes. Whoever goes to something by itself asks here (`Session::when_free`), and goes when the person is done.
use crate::objects::Obj;
use crate::session::Session;
use pn_base::Id as Num;
use pn_model::{ProjectRef, SequenceRef};
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;

pub const STRINGS: &[Entry] = &[("hands.gone", "{n} is not there any more", "{n} 已不在了")];
type Later = Box<dyn FnOnce(&mut Session, &mut Ui)>;
#[derive(Default)]
pub struct Hands {
    busy: bool,
    /// They write, hold something, have a menu or a popover open, or gave a command that is still to be carried out. (Else a tool is on, or they did something a moment ago.)
    full: bool,
    /// So it is, or a tool is on: what they are at stays, whatever others do with it.
    holds: bool,
    /// The timeline that it is about: it stays in the window, also when somebody else opens another one.
    on: Num,
    /// What was chosen when they began is called so.
    name: String,
    /// The person took something away themselves: what they were at is another thing now.
    own: bool,
    /// What waits: until they are free, or (true) until they have let go.
    later: Vec<(bool, Later)>,
    /// Photos that a wheel went on by while something was typed: gone to when that is taken over.
    steps: Vec<(i32, bool)>,
}
/// A tool is on: the next press in the picture is for this clip.
fn tool(s: &Session, ui: &mut Ui) -> bool {
    let v = &s.viewer;
    s.pick.aim.is_some() || s.pick.armed.is_some() || v.annotate.is_some() || v.pen.is_some() || v.text.is_some() || v.guide.is_some() || crate::photo_crop::cropping(s).is_some() || crate::photo_brush::armed(ui).is_some()
}
/// Once per pass, before the window looks at the world.
pub fn begin(s: &mut Session, ui: &mut Ui) {
    let at = ui.at_hand();
    let tool = tool(s, ui);
    let full = at.is_some_and(|a| a != AtHand::Acted);
    if (full || tool) && !s.hands.holds {
        s.hands.on = s.f.seq.as_ref().map_or(0, |q| q.id);
        s.hands.name = s.sel.lead.as_ref().or(s.sel.iter().last()).map(|o| s.name(o)).unwrap_or_default()
    }
    (s.hands.busy, s.hands.full, s.hands.holds) = (at.is_some() || tool, full, full || tool);
    s.app.at_hand.store(full || tool, std::sync::atomic::Ordering::Relaxed)
}
/// Once per pass, before the panels: what has come, when the hands are free.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    // (somebody took away what a menu was opened for: it closes, and says why)
    if ui.person_menu() && s.gone_from_hand() {
        ui.close_menus();
        ui.say(&trf("hands.gone", &[("n", &s.hands.name)]))
    }
    if !s.hands.steps.is_empty() && !ui.typing() {
        for (dir, sets) in std::mem::take(&mut s.hands.steps) {
            crate::photo_grid::go(s, ui, dir, sets);
        }
    }
    if s.hands.later.is_empty() {
        return;
    }
    let (busy, full) = (s.hands.busy, s.hands.full);
    let (now, wait): (Vec<_>, Vec<_>) = std::mem::take(&mut s.hands.later).into_iter().partition(|x| !if x.0 { full } else { busy });
    s.hands.later = wait;
    if !s.hands.later.is_empty() {
        ui.repaint_after(MOMENT as f32)
    }
    if !now.is_empty() {
        ui.relayout()
    }
    now.into_iter().for_each(|x| x.1(s, ui))
}
impl Session {
    /// The person is in the middle of nothing: what comes by itself may be gone to.
    pub fn hands_free(&self) -> bool {
        !self.hands.busy
    }
    /// What changes by itself what is looked at or chosen: now, or when the person is done. It looks then whether it is still meant (they may have gone on to something else).
    pub fn when_free(&mut self, ui: &mut Ui, f: impl FnOnce(&mut Session, &mut Ui) + 'static) {
        if self.hands_free() {
            return f(self, ui);
        }
        self.hands.later.push((false, Box::new(f)));
        ui.repaint_after(MOMENT as f32)
    }
    /// The same for what the tool in their hand has made, which the next stroke goes on with: as soon as they write nothing, hold nothing and nothing stands open.
    pub fn when_let_go(&mut self, ui: &mut Ui, f: impl FnOnce(&mut Session, &mut Ui) + 'static) {
        if !self.hands.full {
            return f(self, ui);
        }
        self.hands.later.push((true, Box::new(f)));
        ui.repaint_after(MOMENT as f32)
    }
    /// Goes on by a photo when what is typed for this one is taken over.
    pub(crate) fn after_text(&mut self, dir: i32, sets: bool) {
        self.hands.steps.push((dir, sets))
    }
    /// The timeline that is shown of this state of the project: the open one, but as long as the person is in the middle of something the one that it is in.
    pub(crate) fn shown_of(&self, p: &ProjectRef) -> Option<SequenceRef> {
        let held = Some(self.hands.on).filter(|i| self.hands.holds && *i != 0 && *i != p.active_sequence).and_then(|i| p.seq(i));
        // (the page shows albums, or film)
        let photo = self.page == crate::session::Page::Photo;
        held.filter(|q| q.album == photo).or_else(|| p.active()).cloned()
    }
    /// What was changed meanwhile is seen in this pass.
    pub(crate) fn renew(&mut self) {
        let p = self.app.engine.doc.snapshot();
        self.f.seq = self.shown_of(&p);
        self.f.p = p
    }
    /// The person opened this timeline (0: another project): what they are at is in it now.
    pub(crate) fn own_timeline(&mut self, seq: Num) {
        self.hands.on = seq
    }
    /// The person changed something: what is not there any more, they took away.
    pub(crate) fn own_change(&mut self) {
        self.hands.own = true
    }
    /// A command of the person is for the timeline that they see.
    pub(crate) fn there<R>(&self, f: impl FnOnce() -> R) -> R {
        let seen = self.f.seq.as_ref().map(|q| q.id).filter(|i| self.hands.holds && *i == self.hands.on);
        pn_commands::on_timeline(seen, f)
    }
    /// What is chosen may go when it is not there any more: not under a hand that is in the middle of something with it. (Then a command for it says that it is gone, and takes nothing else.)
    pub(crate) fn may_prune(&mut self) -> bool {
        std::mem::take(&mut self.hands.own) || !self.hands.holds
    }
    /// What was chosen has gone under the person's hand: nothing else is meant in its place.
    pub fn gone_from_hand(&self) -> bool {
        self.hands.holds && !self.sel.is_empty() && self.sel.iter().all(|o| matches!(o, Obj::Clip(i) if self.clip_ref(*i).is_none()))
    }
}
/// A question that comes by itself, or the first of its kind that is seen: not into what a person writes or holds. True: it waits.
pub fn asks_later(ui: &mut Ui) -> bool {
    let wait = ui.pointer_busy() || ui.person_writes();
    if wait {
        ui.repaint_after(0.2)
    }
    wait
}
