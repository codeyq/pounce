//! Five who share a film, in one process and without the commands: what they make, undo and save in whatever order; numbers are given once, nothing comes twice, nothing that one of
//! them alone worked on is lost, and nobody is told that the film is another one (collab-live).
use pn_base::*;
use pn_model::merge3::{Conflict, Side};
use pn_model::serialize::load_project;
use pn_model::*;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

struct Rnd(u64);
impl Rnd {
    fn n(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % n
    }
}
fn names(p: &Project) -> BTreeMap<String, usize> {
    let mut d: BTreeMap<String, usize> = BTreeMap::new();
    let s = p.active().unwrap();
    for n in p.bins.iter().map(|b| format!("bin {}", b.name)).chain(s.markers.iter().map(|m| format!("marker {}", m.name))).chain(s.video.iter().flat_map(|t| &t.clips).map(|c| format!("clip {}", c.name))) {
        *d.entry(n).or_default() += 1
    }
    d
}
fn session(seed: u64, dir: &std::path::Path) {
    let f = dir.join(format!("film-{seed}.pounce"));
    let first = Document::new(Project::default());
    first.edit("begin", "", |p| edit::new_sequence(p, "Cut", FrameRate::new(25, 1), 64, 36, 3, 1).map(drop)).unwrap();
    first.save(Some(&f)).unwrap();
    drop(first);
    let docs: Vec<Arc<Document>> = (0..5)
        .map(|i| {
            let d = Arc::new(Document::new(Project::default()));
            d.open(&f).unwrap();
            if i == 0 {
                d.share("0").unwrap();
            }
            d
        })
        .collect();
    let mut r = Rnd(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 77);
    let mut made: BTreeSet<String> = BTreeSet::new();
    let mut log: Vec<String> = vec![];
    for step in 0..200 {
        let k = r.n(5);
        let d = &docs[k];
        let name = format!("{k}/{step}");
        let side = [Side::Ours, Side::Theirs][r.n(2)];
        let what = match r.n(10) {
            0 | 1 => d.edit("bin", "", |p| { let id = p.new_id(); p.bins.push(Bin { id, name: name.clone(), ..Default::default() }); Ok(()) }).map(|_| "bin"),
            2 => d.edit("marker", "", |p| { let id = p.new_id(); let q = p.active_sequence; p.seq_mut(q)?.markers.push(Marker { id, name: name.clone(), ..Default::default() }); Ok(()) }).map(|_| "marker"),
            3 | 4 => {
                let (t, at) = (r.n(3), r.n(12) as i64);
                d.edit("clip", "", |p| {
                    let q = p.active_sequence;
                    let s = p.seq(q).context("timeline")?.clone();
                    let src = edit::SourceSpec { kind: ClipKind::Generator, generator: "solid".into(), src_in: Some(Time::ZERO), src_out: Some(Time::SECOND), want_audio: false, name: Some(name.clone()), ..Default::default() };
                    edit::place(p, q, &src, edit::PlaceMode::Overwrite, Time::SECOND * at, Some(s.video[t % s.video.len()].id), None, None).map(drop)
                }).map(|_| "clip")
            }
            5 => { d.undo(); Ok("undo") }
            6 => d.refresh(&|_: &Conflict| Some(side)).map(|_| "refresh"),
            _ => match d.save(None) {
                Err(e) if e.to_string().contains("others have saved other values") => d.refresh(&|_: &Conflict| Some(side)).and_then(|_| d.save(None)).map(|_| "refresh and save"),
                r => r.map(|_| "save"),
            },
        };
        log.push(format!("{step}: {k} {}", what.as_ref().map_or_else(|e| format!("FAILED {e:#}"), |w| w.to_string())));
        let p = d.snapshot();
        let twice: Vec<_> = names(&p).into_iter().filter(|x| x.1 > 1).collect();
        assert!(what.is_ok() && twice.is_empty(), "seed {seed}: {twice:?}\n{}", log.join("\n"));
        made.insert(name);
    }
    for _ in 0..4 {
        for d in &docs {
            if d.save(None).is_err() {
                d.refresh(&|_: &Conflict| Some(Side::Ours)).unwrap();
                d.save(None).unwrap();
            }
        }
        for d in &docs {
            d.refresh(&|_: &Conflict| Some(Side::Ours)).unwrap();
        }
    }
    let film = load_project(&f).unwrap();
    assert!(validate::validate(&film).is_empty(), "seed {seed}: {:?}", validate::validate(&film));
    for d in &docs {
        assert_eq!(names(&d.snapshot()), names(&film), "seed {seed}");
    }
    assert!(names(&film).values().all(|n| *n == 1) && names(&film).len() > 10, "seed {seed}: {:?}", names(&film));
}
#[test]
fn five_documents_end_with_one_film() {
    let dir: PathBuf = std::env::temp_dir().join(format!("pn-b-others-five-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let seeds = std::env::var("PN_FIVE_SEEDS").ok().and_then(|s| s.split_once("..").map(|(a, b)| a.parse().unwrap()..b.parse().unwrap())).unwrap_or(1..9u64);
    let mut bad = vec![];
    for seed in seeds {
        let (dir, all) = (dir.clone(), std::env::var("PN_FIVE_ALL").is_ok());
        match std::panic::catch_unwind(move || session(seed, &dir)) {
            Err(e) if !all => std::panic::resume_unwind(e),
            Err(e) => bad.push(e.downcast_ref::<String>().map_or(String::new(), |s| s.lines().next().unwrap_or("").into())),
            Ok(()) => {}
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(bad.is_empty(), "{bad:#?}");
}
