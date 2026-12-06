//! What is seen in pictures, as a part of a project: it is saved, comes along where projects come together, and is nothing where nobody looked.
use pn_base::*;
use pn_model::seen::{Place, Seen, Sight, What};
use pn_model::*;
use std::sync::Arc;

fn sign(text: &str) -> Sight {
    Sight { from: Time::ZERO, to: Time::SECOND, text: text.into(), sure: 0.5, places: vec![Place { t: Time::ZERO, at: [0.1, 0.2, 0.3, 0.05] }] }
}
fn project(seen: Vec<Seen>) -> (Project, Id) {
    let mut p = Project::default();
    let m = MediaItem { name: "a.mov".into(), path: "/Volumes/CARD/a.mov".into(), offline: true, seen: seen.into_iter().map(Arc::new).collect(), ..Default::default() };
    let id = p.add_media(m);
    (p, id)
}
#[test]
fn it_is_saved_and_nothing_is_nothing() {
    let (p, id) = project(vec![Seen { source: "apple".into(), fingerprint: 5, sights: vec![sign("赛里木湖")], ..Default::default() }]);
    let s = serialize::project_bytes(&p, None).unwrap();
    let back = serialize::project_from_str(&s, None).unwrap();
    assert!(back.foreign.notes.is_empty(), "{:?}", back.foreign.notes);
    assert_eq!(back.media[&id].seen, p.media[&id].seen);
    let (p, _) = project(vec![]);
    assert!(!serialize::project_bytes(&p, None).unwrap().contains("seen"));
}
#[test]
fn merged_projects_keep_what_was_seen() {
    let text = |t: &str| Seen { sights: vec![sign(t)], ..Default::default() };
    let things = Seen { kind: What::Things, ..text("dog") };
    let (mut here, id) = project(vec![things.clone()]);
    let (there, _) = project(vec![text("EXIT"), Seen { kind: What::Things, ..text("cat") }]);
    assert_eq!(merge::absorb(&mut here, there, "x").media_shared, 1);
    // what nobody looked for here comes, in its order; what was looked for stays
    assert_eq!(here.media[&id].seen, [Arc::new(text("EXIT")), Arc::new(things)]);
    assert_eq!(validate::validate(&here), Vec::<String>::new());
}
