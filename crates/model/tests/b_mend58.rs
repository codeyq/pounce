//! b-mend58 : what is written beside versions of a grade and strokes for versions before 8 (`by_place`) is no damage to a film.
mod common;
#[path = "common/every_field.rs"]
mod every_field;
use pn_model::serialize::{project_bytes, project_from_str};

/// A clip with a version that has an HDR light and one that has none, in a film with a field that nobody knows (so that it is looked at closely, where a
/// null in a list is a number that was lost and counts as 0): nothing is repaired, and the version without a light has none.
#[test]
fn a_version_without_a_light_is_no_damage_in_a_film_that_is_looked_at_closely() {
    let (p, _) = every_field::rich();
    let lights = |p: &pn_model::Project| -> Vec<Vec<Option<f32>>> { p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).map(|c| c.grade.iter().chain(&c.versions).map(|g| g.pipeline.hdr).collect()).collect() };
    assert!(lights(&p).iter().any(|l| l.contains(&None) && l.iter().any(Option::is_some)), "a clip with a version with a light and one without: {:?}", lights(&p));
    let mut v: serde_json::Value = serde_json::from_str(&project_bytes(&p, None).unwrap()).unwrap();
    v["nobody_knows_this"] = serde_json::json!(7);
    let q = project_from_str(&v.to_string(), None).unwrap();
    assert!(q.foreign.notes.iter().any(|n| n.contains("nobody_knows_this")), "it is looked at closely: {:?}", q.foreign.notes);
    assert!(q.foreign.repairs().is_empty(), "{:?}", q.foreign.repairs());
    assert_eq!(lights(&q), lights(&p));
}
