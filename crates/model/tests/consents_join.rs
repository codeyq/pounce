//! aud-voice-tools: where projects are joined (two copies of a film that were worked on at once, `ways::join`; a project that is taken into another,
//! `merge::shift_ids`), each record of a person's word has a number of its own that nothing else has, and says what it said. Nothing in a project names a
//! record by its number (what is made with a voice notes the voice), so a record that moves leaves nothing that points elsewhere.
use pn_base::*;
use pn_model::*;
use std::collections::BTreeSet;

fn rec(id: Id, who: &str, agreed: bool, written: i64) -> Consent {
    Consent { id, who: who.into(), agreed, when: "2026-12-01".into(), purpose: "the film".into(), written_by: "person".into(), written, ..Default::default() }
}
fn timeline(name: &str) -> Sequence {
    Sequence { name: name.into(), rate: FrameRate::new(24, 1), width: 1920, height: 1080, ..Default::default() }
}
/// A film with a timeline and Ann's word.
fn film() -> Project {
    let mut p = Project { uuid: "0123456789abcdef".into(), name: "Film".into(), ..Default::default() };
    p.active_sequence = p.add_sequence(timeline("T"));
    let id = p.new_id();
    p.consents.push(rec(id, "Ann", true, 100));
    p.begun()
}
fn sound(p: &Project) {
    assert_eq!(validate::validate(p), Vec::<String>::new());
    let ids: BTreeSet<Id> = p.consents.iter().map(|c| c.id).collect();
    assert_eq!(ids.len(), p.consents.len(), "two records of one number: {:?}", p.consents);
}
/// Both copies made a timeline and wrote down a word since they were one: under the same numbers, which mean other things there.
#[test]
fn records_of_both_copies_are_each_their_own() {
    let base = film();
    let copy = |name: &str, who: &str, agreed: bool, written: i64| {
        let mut p = base.clone();
        p.add_sequence(timeline(name));
        let id = p.new_id();
        p.consents.push(rec(id, who, agreed, written));
        sound(&p);
        p
    };
    let (x, y) = (copy("Here", "Bo", true, 200), copy("There", "Cy", false, 150));
    assert_eq!(x.consents[1].id, y.consents[1].id, "both gave the same number");
    for (ours, theirs) in [(&x, &y), (&y, &x)] {
        let j = ways::join(&base, ours, theirs, &|_| None).unwrap();
        assert!(j.open.is_empty(), "{:?}", j.open);
        sound(&j.p);
        // who said what, in the order in which it was written down
        let said: Vec<(&str, bool, i64)> = j.p.consents.iter().map(|c| (c.who.as_str(), c.agreed, c.written)).collect();
        assert_eq!(said, [("Ann", true, 100), ("Cy", false, 150), ("Bo", true, 200)]);
        // what was here keeps its number, what came has one of its own
        assert!(j.p.consents.contains(&ours.consents[1]), "{:?}", j.p.consents);
        assert!(j.p.sequences.values().any(|s| s.name == "Here") && j.p.sequences.values().any(|s| s.name == "There"));
    }
}
/// A project that is taken into another goes under other numbers with all that it holds, its records too.
#[test]
fn records_go_with_the_numbers_of_their_project() {
    let mut p = film();
    let (was, top) = (p.consents[0].id, p.next_id);
    merge::shift_ids(&mut p, 1_000_000);
    assert_eq!((p.consents[0].id, p.next_id), (was + 1_000_000, top + 1_000_000));
    sound(&p);
}
/// A file whose record has the number of a timeline, and numbers above its counter (as a join before this wrote them): what else has the number keeps it, and
/// new numbers are above every record.
#[test]
fn a_file_with_records_under_numbers_of_others_is_mended() {
    let mut p = film();
    let seq = p.active_sequence;
    p.consents[0].id = seq;
    assert!(validate::validate(&p).iter().any(|e| e.contains("record of consent")), "{:?}", validate::validate(&p));
    p.consents.push(rec(500, "Bo", false, 200));
    let text = serialize::project_bytes(&p, None).unwrap();
    let q = serialize::project_from_str(&text, None).unwrap();
    sound(&q);
    // (and it is said what it was, and what it is)
    assert!(q.foreign.repairs().iter().any(|r| r.contains("the record of consent of 'Ann'") && r.contains(&format!("had the id {seq}"))), "{:?}", q.foreign.repairs());
    assert!(q.sequences.contains_key(&seq) && q.consents[0].id != seq, "{:?}", q.consents);
    assert!(q.next_id > 500, "{}", q.next_id);
    assert_eq!(q.consents.iter().map(|c| c.who.as_str()).collect::<Vec<_>>(), ["Ann", "Bo"]);
}
