//! Who gave which number: an opening gives its numbers under a name of its own, and takes another one whenever it goes back behind some that it gave.
use pn_base::*;
use pn_model::origins::Here;
use pn_model::serialize::{load_project, project_bytes, project_from_str, save_project};
use pn_model::*;
use std::path::PathBuf;

fn dir(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-origins-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn bin(d: &Document, name: &str) -> Id {
    d.edit("bin", "", |p| {
        let id = p.new_id();
        p.bins.push(Bin { id, name: name.into(), ..Default::default() });
        Ok(id)
    })
    .unwrap()
}
fn read(p: &Project) -> Project {
    project_from_str(&project_bytes(p, None).unwrap(), None).unwrap()
}
/// A number of `there` in `here`.
fn reads(here: &Project, there: &Project, n: Id) -> Here {
    here.reads(there).number(n)
}

#[test]
fn what_is_made_after_an_undo_is_another_thing() {
    let d = Document::new(Project::default());
    let a = bin(&d, "a");
    let first = d.snapshot();
    let b = bin(&d, "b");
    let with_b = d.snapshot();
    assert_eq!(first.origins.of(a).unwrap().0, with_b.origins.of(b).unwrap().0, "one opening gives them all");
    d.undo();
    assert_eq!(*d.snapshot(), *first);
    let c = bin(&d, "c");
    let with_c = d.snapshot();
    assert!(c > b && with_c.next_id > c, "no number is given again");
    assert_eq!((reads(&with_c, &with_b, b), reads(&with_c, &with_b, a), reads(&with_b, &with_c, c)), (Here::Is(b), Here::Is(a), Here::Other));
    assert!(with_c.bins.iter().all(|x| x.id != b), "it is that thing, which is not here");
    // an edit that gives none leaves nothing of it
    d.undo();
    d.edit("note", "", |p| Ok(p.notes = "x".into())).unwrap();
    assert_eq!(d.snapshot().next_id, first.next_id);
    let e = bin(&d, "e");
    assert!(e > c);
    while d.undo() {}
    let g = bin(&d, "g");
    assert!(g > e);
    assert_eq!(d.snapshot().origins.of(g).unwrap().0, with_c.origins.of(c).unwrap().0, "under one name");
    let text = project_bytes(&d.snapshot(), None).unwrap();
    let v: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["origins"].as_array().unwrap().len(), 2, "one run, and where it ends: {}", v["origins"]);
}
/// A draft that was made elsewhere and takes the place of the state: made for it, its numbers are new; made of a copy of it, they may have been given before, and are
/// of another giver then.
#[test]
fn drafts_that_were_made_elsewhere() {
    let d = Document::new(Project::default());
    let a = bin(&d, "a");
    let b = bin(&d, "b");
    let with_b = d.snapshot();
    d.undo();
    let add = |p: &mut Project, n: &str| { let id = p.new_id(); p.bins.push(Bin { id, name: n.into(), ..Default::default() }); id };
    let mut draft = d.draft_of(&d.snapshot());
    let c = add(&mut draft, "c");
    assert!(validate::validate(&draft).is_empty());
    d.edit("draft", "", |p| Ok(*p = draft)).unwrap();
    let with_c = d.snapshot();
    assert!(c > b && with_c.lane == Default::default() && with_c.next_id == c + 1);
    assert_eq!(reads(&with_c, &with_b, b), Here::Is(b));
    d.undo();
    let mut copy = Project::clone(&d.snapshot());
    let e = add(&mut copy, "e");
    assert_eq!(e, b, "given again");
    d.edit("copy", "", |p| Ok(*p = copy)).unwrap();
    let with_e = d.snapshot();
    assert_eq!((reads(&with_e, &with_b, b), reads(&with_e, &with_b, a)), (Here::Other, Here::Is(a)));
    let f = bin(&d, "f");
    assert_eq!(reads(&with_c, &d.snapshot(), f), Here::Other);
    // begun, and meanwhile somebody else's edit came and was undone
    d.undo();
    let mut draft = d.draft_of(&d.snapshot());
    let x = bin(&d, "x");
    let with_x = d.snapshot();
    d.undo();
    let y = add(&mut draft, "y");
    assert_eq!(x, y, "the same number");
    d.edit("draft", "", |p| Ok(*p = draft)).unwrap();
    let with_y = d.snapshot();
    assert!(validate::validate(&with_y).is_empty() && with_y.next_id == y + 1);
    assert_eq!((reads(&with_y, &with_x, x), reads(&with_x, &with_y, y), reads(&with_x, &with_y, a)), (Here::Other, Here::Other, Here::Is(a)));
}
#[test]
fn gestures_and_steps_that_go_on() {
    let d = Document::new(Project::default());
    bin(&d, "a");
    let draw = |name: &str| d.gesture(|p| { let id = p.new_id(); p.bins.push(Bin { id, name: name.into(), ..Default::default() }); Ok(id) }).unwrap();
    d.gesture_begin("drag");
    let x = draw("x");
    let y = draw("y");
    d.gesture_commit();
    assert_eq!(x, y, "one gesture gives one thing one number as long as it goes on");
    // the same after an undo
    let a = bin(&d, "undone");
    d.undo();
    d.gesture_begin("drag");
    let (u, v) = (draw("u"), draw("v"));
    d.gesture_commit();
    assert!(u == v && u > a);
    // a refused edit gives nothing
    let p = d.snapshot();
    assert!(d.edit("no", "", |p| { p.new_id(); bail!("no") as Result<()> }).is_err());
    let z = bin(&d, "z");
    assert_eq!(d.snapshot().origins.of(z).unwrap().0, p.origins.of(y).unwrap().0);
    // put into the step itself
    d.amend(d.revision(), |p| { let id = p.new_id(); p.bins.push(Bin { id, name: "w".into(), ..Default::default() }); Ok(()) }).unwrap();
    let w = d.snapshot().bins.last().unwrap().id;
    assert_eq!(d.snapshot().origins.of(w).unwrap().0, p.origins.of(y).unwrap().0);
}
#[test]
fn every_copy_gives_its_own() {
    let dir = dir("copy");
    let (one, two) = (dir.join("one.pounce"), dir.join("two.pounce"));
    let d = Document::new(Project::default());
    let a = bin(&d, "a");
    d.save(Some(&one)).unwrap();
    // (it goes on without being opened again)
    std::fs::copy(&one, &two).unwrap();
    let x = bin(&d, "x");
    let e = Document::new(Project::default());
    e.open(&two).unwrap();
    let y = bin(&e, "y");
    assert_eq!(x, y);
    d.save(None).unwrap();
    e.save(None).unwrap();
    let (p, q) = (load_project(&one).unwrap(), load_project(&two).unwrap());
    assert_eq!((reads(&p, &q, a), reads(&p, &q, y), reads(&q, &p, x)), (Here::Is(a), Here::Other, Here::Other));
    assert!(p.reads(&q).related());
    // opened again: another opening
    let f = Document::new(Project::default());
    f.open(&one).unwrap();
    let z = bin(&f, "z");
    assert_ne!(f.snapshot().origins.of(z).unwrap().0, p.origins.of(x).unwrap().0);
    assert_eq!(reads(&f.snapshot(), &p, x), Here::Is(x));
    assert_eq!(reads(&p, &f.snapshot(), z), Here::Other, "made since");
    // two that were begun alike
    let g = Document::new(Project::default());
    let h = bin(&g, "a");
    assert_eq!((h, reads(&p, &g.snapshot(), h)), (a, Here::Other));
    assert!(!p.reads(&g.snapshot()).related());
}
#[test]
fn files_of_versions_before_are_as_they_were() {
    let dir = dir("old");
    let f = dir.join("old.pounce");
    let mut p = Project { name: "Old".into(), uuid: "0123456789abcdef0123456789abcdef".into(), ..Default::default() };
    for n in ["a", "b"] {
        let id = p.new_id();
        p.bins.push(Bin { id, name: n.into(), ..Default::default() })
    }
    save_project(&p, &f).unwrap();
    let was = std::fs::read_to_string(&f).unwrap();
    assert!(!was.contains("origins"));
    let d = Document::new(Project::default());
    d.open(&f).unwrap();
    d.edit("note", "", |p| { p.notes = "x".into(); Ok(()) }).unwrap();
    d.undo();
    d.edit("note", "", |p| { p.bins[0].name = "c".into(); Ok(()) }).unwrap();
    d.save(None).unwrap();
    assert_eq!(std::fs::read_to_string(&f).unwrap(), was.replace("\"a\"", "\"c\""), "nothing was made");
    // what is made from now on has an origin, what was there has none
    let n = bin(&d, "new");
    d.save(None).unwrap();
    let q = load_project(&f).unwrap();
    assert_eq!((q.origins.of(1), q.origins.of(2)), (None, None));
    assert!(q.origins.of(n).is_some());
    assert_eq!((reads(&q, &p, 1), reads(&p, &q, n)), (Here::Unknown, Here::Other));
    // a version before gives numbers and notes none of it: nobody knows whose they are, and what comes then is known again
    let mut o = q.clone();
    let m = o.new_id();
    o.bins.push(Bin { id: m, name: "of a version before".into(), ..Default::default() });
    let o = read(&o);
    assert_eq!((o.origins.of(n), o.origins.of(m)), (q.origins.of(n), None));
    let e = Document::new(o.clone());
    let k = bin(&e, "k");
    let s = e.snapshot();
    assert!(s.origins.of(m).is_none() && s.origins.of(k).is_some() && s.origins.of(n) == q.origins.of(n));
    assert_eq!(read(&s).origins.of(k), s.origins.of(k));
    assert_eq!((reads(&s, &q, n), reads(&s, &o, m)), (Here::Is(n), Here::Unknown));
    // and d, which went on, gave the number itself
    assert_eq!(bin(&d, "here"), m);
    assert_eq!(reads(&d.snapshot(), &o, m), Here::Unknown);
    assert_eq!(reads(&d.snapshot(), &s, k), Here::Other);
}
#[test]
fn what_is_written_of_it_is_read_as_it_was() {
    let d = Document::new(Project::default());
    for _ in 0..3 {
        bin(&d, "x");
    }
    let d = Document::new(Project::clone(&d.snapshot()));
    bin(&d, "y");
    let p = d.snapshot();
    let text = project_bytes(&p, None).unwrap();
    let q = project_from_str(&text, None).unwrap();
    assert!((0..40).all(|n| p.origins.of(n) == q.origins.of(n)));
    assert_eq!(project_bytes(&q, None).unwrap(), text);
    // what cannot be read: nothing was noted, and the project opens without a word
    for bad in ["[]", "7", "\"x\"", "[\"1 zz\",\"9\"]", "[\"5 1a\",\"2 1b\",\"9\"]", "[\"1 1a\",\"1\"]", "[\"1 1a\",7]", "[\"1 1a 99999999999999999999\",\"9\"]", "{}", "null"] {
        let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
        v["origins"] = serde_json::from_str(bad).unwrap();
        let r = project_from_str(&v.to_string(), None).unwrap_or_else(|e| panic!("{bad}: {e:#}"));
        assert!(r.origins.is_empty() && r.bins == q.bins && r.foreign.repairs().is_empty(), "{bad}");
        let d = Document::new(r);
        let n = bin(&d, "n");
        assert!(d.snapshot().origins.of(n).is_some(), "{bad}");
    }
}
/// What is noted stays short, whatever somebody does.
#[test]
fn the_list_stays_short() {
    let d = Document::new(Project::default());
    let first = bin(&d, "first");
    let mut between = vec![];
    for i in 0..1500 {
        bin(&d, "x");
        d.undo();
        bin(&d, "y");
        if i % 150 == 149 {
            between.push(d.snapshot())
        }
    }
    let runs = |p: &Project| serde_json::from_str::<serde_json::Value>(&project_bytes(p, None).unwrap()).unwrap()["origins"].as_array().unwrap().len();
    let p = d.snapshot();
    assert_eq!(runs(&p), 2);
    for a in &between {
        for b in &between {
            for n in (1..b.next_id).step_by(7) {
                let want = if n < a.next_id { Here::Is(n) } else { Here::Other };
                assert_eq!(a.reads(b).number(n), want);
            }
        }
    }
    // many openings: of the oldest nobody knows any more, and none is said to be another thing that is not
    let dir = dir("many");
    let f = dir.join("a.pounce");
    save_project(&p, &f).unwrap();
    let mut q = p.clone();
    let mut all = vec![];
    for i in 0..5000 {
        let d = Document::new(Project::clone(&q));
        let n = bin(&d, "o");
        q = d.snapshot();
        if i % 500 == 0 {
            all.push((n, q.clone()))
        }
    }
    assert!(runs(&q) <= 4098, "{}", runs(&q));
    assert!(q.origins.of(first).is_some() && q.origins.of(q.next_id - 1).is_some());
    for (n, a) in &all {
        assert_ne!(reads(&q, a, *n), Here::Other);
    }
    let mut seen = std::collections::HashSet::new();
    assert!((1..q.next_id).filter_map(|n| q.origins.of(n)).all(|o| seen.insert(o)), "no two of one origin");
}
/// Projects that go their ways at random, with undo, saving, opening, copies: two numbers of one origin are one thing, two of two are two; and what nobody noted is never
/// said to be another thing.
#[test]
fn ways_at_random() {
    let mut seed = 11u64;
    let mut next = |n: u64| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) % n
    };
    let dir = dir("ways");
    for round in 0..20 {
        // every thing has a name of its own
        let mut made = 0;
        let mut docs = vec![Document::new(Project::default())];
        let mut states: Vec<ProjectRef> = vec![];
        for _ in 0..80 {
            let k = next(docs.len() as u64) as usize;
            match next(8) {
                0..=3 => {
                    made += 1;
                    bin(&docs[k], &format!("{made}"));
                }
                4 => drop(docs[k].undo()),
                5 => drop(docs[k].redo()),
                6 if docs.len() < 4 => {
                    let f = dir.join(format!("{round}-{}.pounce", docs.len()));
                    save_project(&docs[k].snapshot(), &f).unwrap();
                    let d = Document::new(Project::default());
                    d.open(&f).unwrap();
                    docs.push(d)
                }
                _ => drop(docs[k].edit("remove", "", |p| { if !p.bins.is_empty() { p.bins.remove(0); } Ok(()) })),
            }
            states.push(docs[k].snapshot())
        }
        for a in &states {
            for b in &states {
                let r = a.reads(b);
                for x in &b.bins {
                    match r.number(x.id) {
                        Here::Is(n) => assert!(a.bins.iter().all(|y| y.id != n || y.name == x.name), "{round}: {x:?}"),
                        Here::Other => assert!(a.bins.iter().all(|y| y.name != x.name), "{round}: {x:?} is there"),
                        Here::Unknown => panic!("{round}: {x:?} {:?} {} {:?} {}", a.origins, a.next_id, b.origins, b.next_id),
                    }
                }
            }
        }
    }
}
