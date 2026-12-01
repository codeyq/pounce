//! A document may say what no project can hold: it comes in by the rules of opening, and what was put right is said (I-5).
use pn_base::*;
use pn_interchange::{ImportOptions, Outcome, import};
use pn_model::serialize::{project_bytes, project_from_str};
use pn_model::*;

fn back(p: &Project) {
    let text = project_bytes(p, None).unwrap();
    let q = project_from_str(&text, None).unwrap();
    assert_eq!((q.foreign.repairs().to_vec(), project_bytes(&q, None).unwrap() == text), (vec![], true));
}
#[test]
fn what_no_project_can_hold_is_put_right_and_said() {
    let long = "x".repeat(9000);
    let edl = |title: &str, name: &str| format!("TITLE: {title}\nFCM: NON-DROP FRAME\n\n001  AX       V     C        00:00:00:00 00:00:02:00 01:00:00:00 01:00:02:00\n* FROM CLIP NAME: {name}\n");
    for (title, name, said) in [("a", "b", false), (&long, "b", true), ("a", &long, true)] {
        let mut p = Project::default();
        let o = ImportOptions { rate: Some(FrameRate::new(25, 1)), ..Default::default() };
        let r = import(&mut p, edl(title, name).as_bytes(), "edl", &o).unwrap();
        let repaired: Vec<_> = r.warnings.iter().filter(|w| w.outcome == Outcome::Repaired && w.first.contains("9000 bytes, 4096 are left")).collect();
        assert_eq!(!repaired.is_empty(), said, "{:?}", r.warnings);
        assert_eq!(r.sequences.len(), 1);
        back(&p);
        // and the edit that brings it in is accepted
        let d = Document::new(Project::default());
        d.edit("Import", "", |x| { *x = p.clone(); Ok(()) }).unwrap();
    }
}
