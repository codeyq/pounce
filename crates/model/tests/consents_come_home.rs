//! aud-voice-tools: the word of people that a project keeps goes where the project goes. A project that comes home brings what was written down elsewhere,
//! takes back what was taken back there, keeps what was changed here, and loses no record that both sides wrote under one number.
use pn_base::Id;
use pn_model::*;

fn rec(id: Id, who: &str, agreed: bool) -> Consent {
    Consent { id, who: who.into(), agreed, when: "2026-12-01".into(), purpose: "the film".into(), ..Default::default() }
}
#[test]
fn what_was_written_down_elsewhere_comes_home() {
    let base = Project { next_id: 10, consents: vec![rec(1, "Ann", true), rec(2, "Bo", true), rec(3, "Cy", true)], ..Default::default() };
    let mut ours = base.clone();
    // here: Cy said no, and Dee was written down
    ours.consents[2].agreed = false;
    let id = ours.new_id();
    ours.consents.push(rec(id, "Dee", true));
    // there: Ann said no, Bo was taken back, Cy was taken back too, and Eve was written down under the number that Dee has here
    let mut theirs = base.clone();
    theirs.consents[0].agreed = false;
    theirs.consents.retain(|c| c.who != "Bo" && c.who != "Cy");
    theirs.next_id = 11;
    theirs.consents.push(rec(10, "Eve", true));
    let out = merge::come_home(&mut ours, &base, theirs);
    let said: Vec<(&str, bool)> = ours.consents.iter().map(|c| (c.who.as_str(), c.agreed)).collect();
    // (Cy was changed here and taken back there: what is here stays, and that is said)
    assert_eq!(said, [("Ann", false), ("Cy", false), ("Dee", true), ("Eve", true)], "{:?}", out.kept);
    assert!(out.kept.iter().any(|k| k.contains("Cy")), "{:?}", out.kept);
    let ids: std::collections::BTreeSet<Id> = ours.consents.iter().map(|c| c.id).collect();
    assert_eq!(ids.len(), 4);
}
