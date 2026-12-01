//! V-6, R4: what stays of the states of a project file. The newest, one of a day, one of a week; what a person saved and what was there before agents
//! is turned out by no agent; a save that changes nothing makes none.
use pn_base::*;
use pn_model::backups::{self, DAYS, NEWEST, WEEKS};
use pn_model::serialize::{load_project, saves_of};
use pn_model::*;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const DAY: u64 = 86_400;
/// Noon, 2026-11-27.
const NOW: u64 = 1_795_780_800;
struct Rig {
    dir: PathBuf,
    f: PathBuf,
    doc: Document,
    /// Simulated seconds since 1970.
    now: u64,
    n: usize,
    _home: Home,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Rig {
    fn new(name: &str) -> Rig {
        let _home = Home::new();
        let dir = std::env::temp_dir().join(format!("pn-backups-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let mut p = Project { name: "film".into(), ..Default::default() };
        p.add_sequence(Sequence::default());
        let doc = Document::new(p);
        Rig { f: dir.join("film.pounce"), dir, doc, now: NOW, n: 0, _home }
    }
    /// Another process opens it.
    fn session(&mut self) {
        self.doc.unlock();
        self.doc = Document::new(Project::default());
        self.doc.open(&self.f).unwrap();
    }
    fn edit(&mut self, who: &str) -> String {
        self.n += 1;
        let t = format!("{} {}", who.trim_start_matches("agent:"), self.n);
        acting_as(who, || self.doc.edit("note", "", |p| { p.notes = t.clone(); p.lut_dirs = vec![format!("/{t}")]; Ok(()) })).unwrap();
        t
    }
    /// As the one who acts, or by itself; the file has the simulated time.
    fn save(&mut self, who: &str) {
        if who == "itself" {
            self.doc.save_by_itself().unwrap();
        } else {
            let to = self.doc.path().is_none().then(|| self.f.clone());
            acting_as(who, || self.doc.save(to.as_deref())).unwrap();
        }
        let t = UNIX_EPOCH + Duration::from_secs(self.now);
        std::fs::File::options().write(true).open(&self.f).unwrap().set_modified(t).unwrap();
    }
    fn change(&mut self, who: &str) -> String {
        let t = self.edit(who);
        self.save(who);
        t
    }
    /// (file, what it holds)
    fn kept(&self) -> BTreeMap<String, String> {
        let d = saves_of(&self.f);
        std::fs::read_dir(&d).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "pounce")).map(|e| (e.file_name().to_string_lossy().into_owned(), note(&e.path()))).collect()
    }
    fn has(&self, what: &str) -> bool {
        self.kept().values().any(|v| v == what)
    }
}
fn note(p: &Path) -> String {
    load_project(p).unwrap_or_else(|e| panic!("{}: {e:#}", p.display())).notes.to_string()
}
/// Whoever sees that a project is saved finds what was there before in its place: a person who quits or copies the folder at once, and the window.
#[test]
fn what_was_replaced_is_in_its_place_before_a_save_is_told() {
    let mut r = Rig::new("order");
    r.change("person");
    let one = saves_of(&r.f).join("1.pounce");
    for who in ["person", "agent:a", "itself"].into_iter().cycle().take(90) {
        let old = std::fs::read(&r.f).unwrap();
        r.edit(if who == "itself" { "person" } else { who });
        let doc = &r.doc;
        let found = std::thread::scope(|t| {
            let seen = t.spawn(|| {
                let t = std::time::Instant::now();
                while doc.dirty() && t.elapsed() < Duration::from_secs(30) {
                    std::thread::yield_now()
                }
                std::fs::read(&one).unwrap_or_default()
            });
            if who == "itself" { doc.save_by_itself() } else { acting_as(who, || doc.save(None)) }.unwrap();
            seen.join().unwrap()
        });
        assert!(found == old, "{who}");
    }
}
#[test]
fn a_save_that_changes_nothing_makes_none() {
    let mut r = Rig::new("same");
    r.change("person");
    r.change("person");
    let before = r.kept();
    assert_eq!(before.len(), 1);
    for who in ["person", "agent:a", "itself", "person"] {
        for _ in 0..10 {
            r.save(who);
        }
        assert_eq!(r.kept(), before, "{who}");
    }
    r.change("person");
    assert_eq!(r.kept().len(), 2);
}
/// Nine days, a save every hour; a pause of two months; and a year in between.
#[test]
fn one_of_a_day_and_one_of_a_week() {
    // (these times are written in UTC: in another zone it is run again in that one, in a process of its own)
    if std::env::var("TZ").is_ok_and(|z| z == "UTC") {
        // here
    } else {
        let o = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "one_of_a_day_and_one_of_a_week", "--quiet"]).env("TZ", "UTC").output().unwrap();
        assert!(o.status.success() && String::from_utf8_lossy(&o.stdout).contains("1 passed"), "{}", String::from_utf8_lossy(&o.stdout));
        return;
    }
    let mut r = Rig::new("days");
    let mut last: BTreeMap<u64, String> = BTreeMap::new();
    for d in 0..30 {
        for h in 0..9 {
            r.now = NOW + d * DAY + h * 1200;
            last.insert(d, r.change("person"));
        }
    }
    let k = r.kept();
    let newest: Vec<&String> = (1..=NEWEST).map(|n| &k[&format!("{n}.pounce")]).collect();
    assert_eq!(newest, (1..=NEWEST).map(|n| format!("person {}", r.n - n)).collect::<Vec<_>>().iter().collect::<Vec<_>>());
    // the last one of every day of the week before today
    for d in 24..29 {
        assert!(r.has(&last[&d]), "day {d}: {k:?}");
    }
    // and of every week before (the first day is a Friday: Sundays are 2, 9, 16)
    for d in [2, 9, 16] {
        assert!(r.has(&last[&d]), "day {d}: {k:?}");
    }
    assert!(k.len() <= NEWEST + DAYS + WEEKS && !r.has(&last[&12]), "{k:?}");
    // several in one second: the later one counts
    let mut q = Rig::new("second");
    for _ in 0..NEWEST + 8 {
        q.change("person");
    }
    let dated: Vec<String> = q.kept().into_iter().filter(|x| backups::named(Path::new(&x.0)).is_some()).map(|x| x.1).collect();
    assert_eq!(dated, [format!("person {}", q.n - NEWEST - 1)]);
    // the times are those of the states
    let dated: Vec<u64> = k.keys().filter_map(|n| backups::named(Path::new(n))).collect();
    assert!(dated.iter().all(|t| (*t - NOW) % DAY <= 8 * 1200), "{dated:?}");
    // two months later nothing of it is gone after a few saves
    r.now += 60 * DAY;
    for _ in 0..4 {
        r.now += 60;
        r.change("person");
    }
    assert!((25..30).all(|d| r.has(&last[&d])) && [2, 9, 16].iter().all(|d| r.has(&last[d])), "{:?}", r.kept());
}
/// R4 as it was found: what a person saved hours ago, and what was there before the first agent, stay, however many agents save however often.
#[test]
fn agents_turn_out_nothing_of_a_person() {
    let mut r = Rig::new("agents");
    r.change("person");
    r.now += 3600;
    let film = r.change("person");
    // unsaved, when the first agent begins
    r.session();
    let unsaved = r.edit("person");
    for s in 0..4 {
        if s > 0 {
            r.session();
        }
        for _ in 0..30 {
            r.now += 60;
            r.change(&format!("agent:{s}"));
        }
        let k = r.kept();
        assert!(k["person.pounce"] == film && r.has(&unsaved) && k.len() <= NEWEST + DAYS + WEEKS + 3, "session {s}: {k:?}");
        // the latest beginning, and the first since the person saved
        assert_eq!(k.get("before-agents.pounce").map(|x| x == &unsaved), (s > 0).then_some(true), "{k:?}");
        assert_eq!(k["before-agent.pounce"] == unsaved, s == 0);
    }
    // a person goes on: their save keeps what was kept because of agents as one of many, and by itself nothing is settled
    r.session();
    r.edit("person");
    r.save("itself");
    assert!(r.kept().contains_key("before-agents.pounce"));
    let last = r.change("person");
    let k = r.kept();
    assert!(!k.contains_key("before-agent.pounce") && !k.contains_key("before-agents.pounce") && r.has(&unsaved), "{k:?}");
    // and now this is what agents do not turn out
    r.session();
    for _ in 0..20 {
        r.change("agent:z");
    }
    assert!(r.kept()["person.pounce"] == last && r.has(&last), "{:?}", r.kept());
}
/// The window saves by itself, a while after an edit, while an agent works in it too.
#[test]
fn what_is_saved_by_itself_is_saved_by_those_who_edited() {
    let mut r = Rig::new("itself");
    r.change("person");
    r.edit("person");
    r.save("itself");
    let mine = note(&r.f);
    r.edit("agent:a");
    r.save("itself");
    assert_eq!(r.kept()["person.pounce"], mine);
    for _ in 0..12 {
        r.edit("agent:a");
        r.save("itself");
    }
    assert_eq!(r.kept()["person.pounce"], mine);
    // an undo by the agent, and a step of the person between two of the agent
    acting_as("agent:a", || (0..5).for_each(|_| drop(r.doc.undo())));
    r.save("itself");
    r.edit("agent:a");
    r.save("itself");
    assert_eq!(r.kept()["person.pounce"], mine);
    r.edit("person");
    r.save("itself");
    let mixed = note(&r.f);
    r.edit("agent:a");
    r.save("itself");
    assert_eq!(r.kept()["person.pounce"], mixed, "what the person left");
    assert!(r.has(&mine), "before the agent: {:?}", r.kept());
    // a person who saves what an agent has saved, says yes to it
    r.change("agent:a");
    let yes = note(&r.f);
    r.save("person");
    for _ in 0..20 {
        r.change("agent:a");
    }
    assert_eq!(r.kept()["person.pounce"], yes);
    // a save by itself that fails: it is still an agent's when it works
    let mine = r.change("person");
    r.edit("agent:a");
    pn_base::fault::arm(&format!("named {}", r.f.display()), 1);
    assert!(r.doc.save_by_itself().is_err());
    r.edit("person");
    r.save("itself");
    r.change("agent:a");
    assert_eq!(r.kept()["person.pounce"], mine);
    // a person saves first after an agent began: what was there before, unsaved, is one of the newest
    r.change("person");
    let before = r.edit("person");
    r.edit("agent:a");
    r.save("person");
    let k = r.kept();
    assert!(!k.contains_key("before-agent.pounce") && (1..=NEWEST).any(|n| k[&format!("{n}.pounce")] == before), "{k:?}");
}
/// A save that fails changes no backup, whoever saves; afterwards it is known whose the file is.
#[test]
fn a_save_that_fails_changes_none() {
    use std::os::unix::fs::PermissionsExt;
    let mut r = Rig::new("fails");
    for _ in 0..7 {
        r.change("person");
    }
    let film = note(&r.f);
    r.change("agent:a");
    r.edit("agent:a");
    let inside = |r: &Rig| -> BTreeMap<String, Vec<u8>> { std::fs::read_dir(saves_of(&r.f)).unwrap().flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).unwrap())).collect() };
    let before: BTreeMap<_, _> = inside(&r).into_iter().filter(|x| x.0.ends_with("pounce")).collect();
    std::fs::set_permissions(&r.dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let e = acting_as("agent:a", || r.doc.save(None).map(drop));
    std::fs::set_permissions(&r.dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(e.is_err());
    assert_eq!(inside(&r).into_iter().filter(|x| x.0.ends_with("pounce")).collect::<BTreeMap<_, _>>(), before);
    // it is still an agent's file, and what the person saved is still kept
    r.save("agent:a");
    r.change("agent:a");
    assert_eq!(r.kept()["person.pounce"], film);
    // somebody put another file there by hand: nobody knows whose it is, so it is a person's
    let mut p = load_project(&r.f).unwrap();
    p.notes = "by hand".into();
    let text = serialize::project_bytes(&p, r.f.parent()).unwrap();
    r.doc.unlock();
    std::fs::write(&r.f, text).unwrap();
    r.session();
    r.change("agent:b");
    assert_eq!(r.kept()["person.pounce"], "by hand");
}
/// S6 of V-6, round 8: what cannot be read is nobody's last state. What the person saved before it stays, and it goes the way of the others.
#[test]
fn a_damaged_file_is_not_what_a_person_saved() {
    let parsed = |b: &[u8]| serde_json::from_slice::<serde_json::Value>(b).unwrap();
    type Harm = fn(&[u8]) -> Vec<u8>;
    // (how, what is there then, 0 = never a person's, 1 = only when nothing better is known, 2 = always)
    let harms: [(&str, Harm, u8); 9] = [
        ("cut", |b| b[..b.len() * 2 / 3].to_vec(), 0),
        ("cut at its beginning", |b| b[..40].to_vec(), 0),
        ("empty", |_| vec![], 0),
        ("zeros", |b| vec![0; b.len()], 0),
        ("text", |_| b"not a project".to_vec(), 0),
        ("another document", |_| b"{\"format\": \"other\", \"uuid\": \"0123456789ab\"}".to_vec(), 0),
        ("a byte of it", |b| { let mut v = b.to_vec(); let i = v.iter().position(|c| *c == b'[' || *c == b',').unwrap(); v[i] = b'\x01'; v }, 0),
        ("repaired", |b| { let mut v: serde_json::Value = serde_json::from_slice(b).unwrap(); v["default_w"] = 5.into(); v["default_sample_rate"] = 7.into(); serde_json::to_vec_pretty(&v).unwrap() }, 1),
        ("of a newer version", |b| { let mut v: serde_json::Value = serde_json::from_slice(b).unwrap(); v["version"] = 99.into(); v["media"] = "what nobody knows yet".into(); serde_json::to_vec_pretty(&v).unwrap() }, 2),
    ];
    let mut bad = vec![];
    for (how, harm, whose) in harms {
        for earlier in [false, true] {
            let mut r = Rig::new("damaged");
            r.change("person");
            let mut first = None;
            if earlier {
                first = Some(r.change("person"));
                r.session();
                r.change("agent:a");
            }
            let film = r.change("person");
            let whole = std::fs::read(&r.f).unwrap();
            let harmed = harm(&whole);
            assert!(parsed(&whole)["notes"] == film.as_str() && harmed != whole);
            std::fs::write(&r.f, &harmed).unwrap();
            assert_eq!(load_project(&r.f).is_ok(), whose == 1, "{how}");
            // an agent opens the newest version of it and goes on
            let one = saves_of(&r.f).join("1.pounce");
            r.doc.unlock();
            r.doc = Document::new(Project::default());
            r.doc.switch(Ready::older(&r.f, &one).unwrap());
            r.change("agent:a");
            let kept = saves_of(&r.f);
            let person = kept.join("person.pounce");
            let is = |f: &Path| std::fs::read(f).ok();
            let what = format!("{how}, earlier {earlier}");
            assert_eq!(is(&kept.join("1.pounce")).as_ref(), Some(&harmed), "{what}: what was there is kept");
            let same = |b: Option<Vec<u8>>, want: &Option<String>| match (b, want) {
                (None, None) => true,
                (Some(b), Some(t)) => serde_json::from_slice::<serde_json::Value>(&b).is_ok_and(|v| v["notes"] == t.as_str()),
                _ => false,
            };
            let theirs = whose == 2 || whose == 1 && first.is_none();
            // through more saves and sessions of agents
            for turn in 0..9 {
                if theirs && is(&person).as_ref() != Some(&harmed) || !theirs && !same(is(&person), &first) {
                    bad.push(format!("{what}, after {turn} more: person is {:?}", is(&person).map(|b| String::from_utf8_lossy(&b[..b.len().min(60)]).into_owned())));
                    break;
                }
                if turn % 4 == 3 {
                    r.session()
                }
                r.change("agent:b");
            }
            // and a person who goes on is a person
            let next = r.change("person");
            r.session();
            r.change("agent:c");
            if note(&person) != next {
                bad.push(format!("{what}: the next state of a person is not kept"))
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// Persons, agents, sessions, days, by itself: at random, against a list of everything that was ever saved.
#[test]
fn random_saves() {
    struct Rng(u64);
    impl Rng {
        fn n(&mut self, n: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) % n
        }
    }
    let mut most = 0;
    for seed in 0..4u64 {
        let mut g = Rng(seed * 31 + 7);
        let mut prev: BTreeMap<String, String> = BTreeMap::new();
        let mut r = Rig::new(&format!("random{seed}"));
        // what was replaced, with its time: newest last
        let mut gone: Vec<(u64, String)> = vec![];
        let mut now = (r.now, r.change("person"));
        let (mut person, mut theirs, mut before) = (now.1.clone(), false, None::<String>);
        for _ in 0..160 {
            r.now += [30, 600, 7200, DAY, 3 * DAY, 20 * DAY][[0, 0, 0, 0, 1, 1, 2, 2, 3, 4, 5][g.n(11) as usize] as usize];
            if g.n(6) == 0 {
                r.session();
                theirs = false;
            }
            let who = ["person", "agent:a", "agent:a", "agent:b"][g.n(4) as usize];
            let edits = g.n(3);
            for _ in 0..edits {
                if who != "person" && !theirs && before.is_none() {
                    before = Some(r.doc.snapshot().notes.to_string());
                }
                theirs |= who != "person";
                r.edit(who);
            }
            let saver = if g.n(4) == 0 { "itself" } else { who };
            let text = r.doc.snapshot().notes.to_string();
            let mine = if saver == "itself" { who == "person" } else { who == "person" };
            r.save(saver);
            if text != now.1 {
                gone.push(now.clone());
                now = (r.now, text.clone());
                if mine {
                    person = text.clone();
                }
            } else {
                now.0 = r.now;
                if mine && saver == "person" {
                    person = text.clone();
                }
            }
            if saver == "person" {
                (before, theirs) = (None, false);
            }
            let k = r.kept();
            let was = std::mem::replace(&mut prev, k.clone());
            most = most.max(k.len());
            assert!(k.len() <= NEWEST + DAYS + WEEKS + 3, "seed {seed}: {k:?}");
            // (two of the five may be what was kept because of agents, when a person has saved)
            let five: Vec<&String> = (1..=NEWEST).filter_map(|n| k.get(&format!("{n}.pounce"))).collect();
            assert!(gone.iter().rev().take(NEWEST - 2).all(|(_, t)| five.contains(&t)), "seed {seed}: {k:?}");
            assert!(now.1 == person || r.has(&person), "seed {seed}: {person} of the person is gone, the file is {}: {k:?}", now.1);
            if let Some(b) = before.as_ref().filter(|b| **b != now.1) {
                assert!(r.has(b), "seed {seed}: {b} before the agent is gone: {k:?}");
            }
            // the last state of each of the last seven days
            let day = |t: u64| sys::local_time(t as i64)[..10].to_string();
            let mut days: Vec<String> = vec![];
            for (t, text) in gone.iter().rev() {
                let d = day(*t);
                if days.contains(&d) || days.len() == DAYS {
                    continue;
                }
                days.push(d.clone());
                assert!(r.has(text), "seed {seed}: the last state of {d} ({t} {text}) is gone: {k:?}; {saver} before: {was:?}");
            }
        }
    }
    assert!(most > NEWEST + DAYS, "{most}");
}
/// A process died between the name and the copy: what the person saved is marked and not kept apart yet. A file that opens with repairs does not
/// take its place.
#[test]
fn what_is_marked_is_not_turned_out_by_what_is_repaired() {
    let mut r = Rig::new("marked");
    let film = r.change("person");
    r.change("agent:a");
    let dir = saves_of(&r.f);
    std::fs::remove_file(dir.join("person.pounce")).unwrap();
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&r.f).unwrap()).unwrap();
    v["default_w"] = 5.into();
    std::fs::write(&r.f, v.to_string()).unwrap();
    r.session();
    assert!(!r.doc.snapshot().foreign.repairs().is_empty());
    r.change("agent:b");
    assert_eq!(note(&dir.join("person.pounce")), film);
}
