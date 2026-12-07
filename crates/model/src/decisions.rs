//! Decisions of the person that a project holds: the word of real people that their voice may be used (`Project::consents`, aud-voice-tools). Only the
//! person at this Mac writes them down and takes them back (`audio_process op=consent`, `consent_remove`), and so no step of anybody else brings one back,
//! takes one back or changes one: not an edit, not undo, redo or a jump in the history, not a version or a state brought back, not a revert, not a merge of
//! another state into this one. Only work that comes home brings what the person wrote down on the copy that went away (`from_elsewhere`).
//!
//! The person's last word about a voice is kept on this Mac besides, outside of every film, and stands before what a film says (`voice_words`): so a film that
//! is opened, closed, reverted or brought back by whomever is as it is, and the voice does not speak in it.
//!
//! Decisions of the person that are not in a project are kept on this Mac outside of the history (the settings: agents' scopes and folders, doors, pairings
//! of devices; the lists of reviews of scripts, plug-ins, programs, hooks and recipes; the allowances of render nodes in their folder); no history move
//! reaches them. What a render job says that is the person's word (that it replaces files, which hooks run around it) is in the project, and whoever brings
//! it back by a step becomes one of its makers (`pn_commands` render `written`), so that its hooks do not run for an agent.
use crate::model::*;
use pn_base::*;
use std::cell::Cell;

thread_local! { static ELSEWHERE: Cell<bool> = const { Cell::new(false) } }
/// Records that were written down on a copy that went away come home in `f` (`merge::come_home`): they are the person's word there, merged with the
/// three states of the work, not a choice of whoever brings the work home.
pub fn from_elsewhere<R>(f: impl FnOnce() -> R) -> R {
    struct Back(bool);
    impl Drop for Back {
        fn drop(&mut self) {
            ELSEWHERE.set(self.0)
        }
    }
    let _back = Back(ELSEWHERE.replace(true));
    f()
}
/// The steps that write a record down and take one back: of these the person's own undo and redo are their word again (`voice_words::moved`).
pub const ACTS: [&str; 2] = ["Write Down Consent", "Take Back Consent"];
/// Two names of one person: whatever their capitals and spaces, and however their accents are written.
pub fn same_person(a: &str, b: &str) -> bool {
    let plain = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    sys::same_name(&plain(a), &plain(b))
}
/// When a record is written down, at `now` by this Mac's clock: after every record that the film has, whatever the clocks said that those were written by.
pub fn after_all(p: &Project, now: i64) -> i64 {
    p.consents.iter().map(|c| c.written.saturating_add(1)).max().unwrap_or(now).max(now)
}
/// What is done on this thread is done by the person's own hand: no agent, no program of the command line, nobody behind it.
pub fn by_hand() -> bool {
    let a = crate::actor();
    (a == "person" || a.is_empty()) && !crate::by_ai::behind_some()
}
fn record(c: &Consent) -> String {
    format!("{} {} ({})", c.who, if c.agreed { "agreed" } else { "did not agree" }, c.when)
}
/// What a step from `a` to `b` would do to the person's decisions, in words; None: nothing.
pub fn change(a: &Project, b: &Project) -> Option<String> {
    if a.consents == b.consents {
        return None;
    }
    let mut said = vec![];
    for c in &a.consents {
        match b.consents.iter().find(|x| x.id == c.id) {
            None => said.push(format!("take back the record that {}", record(c))),
            Some(x) if x != c => said.push(format!("change the record that {}", record(c))),
            _ => {}
        }
    }
    said.extend(b.consents.iter().filter(|x| !a.consents.iter().any(|c| c.id == x.id)).map(|x| format!("bring back the record that {}", record(x))));
    if said.is_empty() {
        said.push("change the order of the records of consent".into())
    }
    let more = if said.len() > 1 { format!(" and {} more", said.len() - 1) } else { String::new() };
    Some(format!("{}{more}", said[0]))
}
/// Refused where somebody else than the person would change the person's decisions with this step, whatever the step is.
pub fn check(before: &Project, after: &Project) -> Result<()> {
    if by_hand() || ELSEWHERE.get() || before.uuid != after.uuid && !before.uuid.is_empty() {
        return Ok(());
    }
    match change(before, after) {
        Some(w) => bail!("this would {w}: the word of a person whose voice is used is the decision of the person at this Mac, and no step of an agent or a program brings it back, takes it back or changes it. Nothing was changed"),
        None => Ok(()),
    }
}
/// The record that decides whether the voice `voice` of `who` may be used: the one written down last (`written`), not the last one in the list (work that
/// came home lists what was written on the copy after what was written here). Of two written at the same second, a no. A yes counts only where the person
/// at this Mac wrote it down; a no, whoever did.
pub fn deciding<'a>(all: &'a [Consent], of: impl Fn(&Consent) -> bool) -> Option<&'a Consent> {
    all.iter().enumerate().filter(|(_, c)| of(c) && (!c.agreed || written_by_the_person(c))).max_by_key(|(i, c)| (c.written, !c.agreed, *i)).map(|(_, c)| c)
}
/// Written down by the person at this Mac (or by them in a version that did not say who wrote it).
pub fn written_by_the_person(c: &Consent) -> bool {
    c.written_by.is_empty() || c.written_by == "person"
}
/// The records in the order in which they were written down, as a project lists them; of the same second, as they stood.
pub fn in_order(p: &mut Project) {
    if p.consents.windows(2).any(|w| w[0].written > w[1].written) {
        p.consents.sort_by_key(|c| c.written)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn rec(id: Id, agreed: bool, written: i64) -> Consent {
        Consent { id, who: "Ann".into(), agreed, when: "2026-12-01".into(), purpose: "x".into(), written_by: "person".into(), written, ..Default::default() }
    }
    #[test]
    fn the_last_written_decides() {
        let all = [rec(2, false, 200), rec(1, true, 100)];
        assert_eq!(deciding(&all, |_| true).map(|c| c.id), Some(2));
        // the same second: a no
        let all = [rec(1, false, 100), rec(2, true, 100)];
        assert_eq!(deciding(&all, |_| true).map(|c| c.id), Some(1));
        // a yes that the person did not write down is no word
        let all = [rec(1, false, 100), Consent { written_by: "agent:x".into(), ..rec(2, true, 300) }];
        assert_eq!(deciding(&all, |_| true).map(|c| c.id), Some(1));
        let mut p = Project { consents: vec![rec(3, true, 300), rec(2, false, 200)], ..Default::default() };
        in_order(&mut p);
        assert_eq!(p.consents.iter().map(|c| c.id).collect::<Vec<_>>(), [2, 3]);
    }
    /// The history of the document itself: whatever calls it (a key of the window that an agent drives, a step of a macro), an agent does not go where the
    /// person's word is another one.
    #[test]
    fn the_document_holds_them_in_its_history() {
        let doc = crate::Document::new(Project { uuid: "u".into(), ..Default::default() });
        crate::acting_as("person", || doc.edit("Yes", "", |p| { let id = p.new_id(); Ok(p.consents.push(rec(id, true, 100))) })).unwrap();
        crate::acting_as("person", || doc.edit("No", "", |p| { let id = p.new_id(); Ok(p.consents.push(rec(id, false, 200))) })).unwrap();
        let e = crate::acting_as("agent:x", || doc.jump_if(None, 1)).unwrap_err().to_string();
        assert!(e.contains("take back the record that Ann did not agree"), "{e}");
        assert!(!crate::acting_as("agent:x", || doc.undo()) && doc.snapshot().consents.len() == 2);
        assert!(crate::acting_as("agent:x", || crate::by_ai::behind(&[], || doc.step_if(None, -2))).is_err());
        assert!(crate::acting_as("person", || doc.undo()) && doc.snapshot().consents.len() == 1);
        assert!(!crate::acting_as("agent:x", || doc.redo()) && doc.snapshot().consents.len() == 1);
    }
    #[test]
    fn a_step_of_an_agent_does_not_change_them() {
        let a = Project { consents: vec![rec(1, true, 100), rec(2, false, 200)], ..Default::default() };
        let b = Project { consents: vec![rec(1, true, 100)], ..Default::default() };
        let e = crate::acting_as("agent:x", || check(&a, &b)).unwrap_err().to_string();
        assert!(e.contains("take back the record that Ann did not agree") && !e.contains("history(") && !e.contains("op="), "{e}");
        assert!(crate::acting_as("agent:x", || check(&b, &a)).unwrap_err().to_string().contains("bring back"));
        assert!(crate::acting_as("cli", || check(&a, &b)).is_err());
        assert!(crate::acting_as("person", || check(&a, &b)).is_ok());
        assert!(crate::acting_as("agent:x", || from_elsewhere(|| check(&a, &b))).is_ok());
        assert!(crate::acting_as("person", || crate::by_ai::behind(&["x".into()], || check(&a, &b))).is_err());
    }
}
