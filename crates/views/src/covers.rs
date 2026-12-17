//! Covered clips, wherever the person is: that somebody is still seen in the finished pictures, and that an edit moved a picture away from under its covers or brought pictures that nobody looked at, comes up
//! over the window and leaves a mark on the clip until it was looked at.
use crate::objects::Obj;
use crate::session::Session;
use pn_base::Id;
use pn_commands::covers::{What, changed};
use pn_model::{Project, ProjectRef};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::{Toast, ToastKind, Ui, tr};
use std::collections::BTreeMap;
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("covers.stayed", "{name} was moved, and its covers stayed where they were", "{name} 已移动，打码仍在原处"),
    ("covers.more", "{name} shows pictures that nobody looked at", "{name} 显示了未查看过的画面"),
    ("covers.gone", "{name} has lost covers", "{name} 的打码已丢失"),
    ("covers.many", "{n} covered clips were changed: look at them again", "{n} 个已打码片段有改动，请重新查看"),
    ("covers.show", "Show", "查看"),
    ("tl.is_still_seen", "somebody may be seen", "可能有人可见"),
];
/// Why a clip has its mark.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    /// Somebody is still seen, from one second to another: until the playhead stood there.
    Seen(Vec<(f64, f64)>),
    /// It was changed, as the so-manieth change that was seen: until a look at it that began later.
    Changed(u64),
}
#[derive(Default)]
pub struct Covers {
    pub marks: BTreeMap<Id, Mark>,
    /// The project as it was when it was compared last, and the newest step there was then.
    was: Option<(ProjectRef, u64)>,
    /// How many changes of the film were seen so far. (Steps of the history do not say what was later: one that is taken back has the number of an older one.)
    pub changes: u64,
    /// Of those that were changed: the film in which they were as they had been looked at, and what was said of them in it. Who is so again, because it was taken back or set back, has that again.
    since: BTreeMap<Id, (ProjectRef, Option<Mark>)>,
}
impl Covers {
    /// What a look at finished pictures found, in place of what was said of those clips before it began. What was changed while it went on it has not seen, and its mark stays. `began`: `changes` then, and `of` the film.
    pub fn looked_at(&mut self, clips: &[Id], mut seen: BTreeMap<Id, Vec<(f64, f64)>>, began: u64, of: &ProjectRef) {
        for c in clips {
            let found = seen.remove(c).map(Mark::Seen);
            if matches!(self.marks.get(c), Some(Mark::Changed(n)) if *n > began) {
                self.since.insert(*c, (of.clone(), found));
                continue;
            }
            self.since.remove(c);
            match found {
                Some(m) => _ = self.marks.insert(*c, m),
                None => _ = self.marks.remove(c),
            }
        }
        for (c, v) in seen {
            self.marks.entry(c).or_insert(Mark::Seen(v));
        }
    }
    /// Takes the mark of a change from those that are again as they were looked at. (One that is not there now may come back as it was: it keeps its own.) Which ones.
    fn set_back(&mut self, p: &Project) -> Vec<Id> {
        let there = |c: &Id| p.sequences.values().any(|q| q.clip(*c).is_some());
        let back: Vec<Id> = self.since.iter().filter(|(c, (of, _))| there(c) && !changed(of, p).iter().any(|x| x.clip == **c)).map(|x| *x.0).collect();
        for c in &back {
            match self.since.remove(c).and_then(|x| x.1) {
                Some(m) => _ = self.marks.insert(*c, m),
                None => _ = self.marks.remove(c),
            }
        }
        back
    }
}
/// Once per pass.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    if ui.command("covers.show") {
        show(s, ui)
    }
    if ui.command("covers.again") {
        let clips: Vec<_> = s.win.covers.marks.iter().filter(|m| matches!(m.1, Mark::Changed(_))).map(|m| Obj::Clip(*m.0)).collect();
        if !clips.is_empty() {
            s.sel.set(clips)
        }
        ui.run("clip.privacy")
    }
    if !s.open {
        return;
    }
    // where somebody was seen, and the person is now
    if !s.f.playing && !s.win.covers.marks.is_empty() {
        let t = s.f.t.secs();
        for m in s.win.covers.marks.values_mut() {
            if let Mark::Seen(v) = m {
                v.retain(|(a, b)| !(*a - 1e-3..=*b + 1e-3).contains(&t))
            }
        }
        s.win.covers.marks.retain(|_, m| *m != Mark::Seen(vec![]))
    }
    // (what is being dragged is compared when it is let go)
    if ui.input.any_down() {
        return;
    }
    let p = s.f.p.clone();
    let (_, step) = s.app.engine.doc.position();
    let Some((was, last)) = s.win.covers.was.replace((p.clone(), step)) else { return };
    if Arc::ptr_eq(&was, &p) || was.uuid != p.uuid {
        return;
    }
    s.win.covers.was = Some((p.clone(), step.max(last)));
    s.win.covers.changes += 1;
    let n = s.win.covers.changes;
    let back = s.win.covers.set_back(&p);
    // (a step that is taken back brings what was there)
    if step <= last {
        return;
    }
    let l: Vec<_> = changed(&was, &p).into_iter().filter(|c| c.seq == p.active_sequence && !back.contains(&c.clip)).collect();
    if l.is_empty() {
        return;
    }
    let clips: Vec<Id> = l.iter().map(|c| c.clip).collect();
    // (covering anew decides what becomes of covers that were there, and taking them away says so itself)
    let by = s.app.engine.doc.undo_label().unwrap_or_default();
    if by == tr("assemble.faces").text || ["Cover for privacy", "Uncover"].contains(&by.as_str()) {
        return;
    }
    for c in clips {
        let old = s.win.covers.marks.insert(c, Mark::Changed(n));
        if !matches!(old, Some(Mark::Changed(_))) {
            s.win.covers.since.insert(c, (was.clone(), old));
        }
    }
    let text = match &l[..] {
        [c] => trf(match c.what { What::Stayed => "covers.stayed", What::More => "covers.more", What::Gone => "covers.gone" }, &[("name", &crate::objects::clip_name(p.active().and_then(|q| q.clip(c.clip)).map_or(&Default::default(), |c| c)))]),
        _ => trf("covers.many", &[("n", &l.len().to_string())]),
    };
    s.toast(ui, Toast::new(ToastKind::Warn, text).action(tr("assemble.find_again").text, "covers.again").step(step));
}
/// To the list of what the finished pictures show, wherever the person is.
fn show(s: &mut Session, ui: &mut Ui) {
    crate::layout::show(ui, crate::session::Page::Edit, crate::layout::PanelId::Assemble);
    s.page = crate::session::Page::Edit
}
