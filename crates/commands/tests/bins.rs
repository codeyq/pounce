//! Bins: whatever is done to them, every way leads to the root, nothing lies in a bin that is not there, nothing that a search shows holds
//! anything; and a bin goes to a file and into another project with all it needs.
use pn_base::*;
use pn_commands::{App, Ctx, id_of};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
fn f(n: i64) -> Time {
    R.from_frame(n)
}
fn item(p: &mut Project, name: &str) -> Id {
    let d = f(500);
    let info = MediaInfo { duration: d, video: vec![VideoStream { codec: "h264".into(), rate: R, duration: d, width: 1920, height: 1080, frames: 500, par: 1.0, ..Default::default() }], ..Default::default() };
    p.add_media(MediaItem { name: name.into(), path: format!("/nowhere/{name}"), info, offline: true, ..Default::default() })
}
fn timeline(p: &mut Project, name: &str, clips: &[(ClipKind, Id)]) -> Id {
    let clips = clips
        .iter()
        .enumerate()
        .map(|(i, (kind, id))| {
            let mut c = Clip { id: p.new_id(), kind: *kind, name: format!("{name}{i}"), start: f(i as i64 * 50), dur: f(50), ..Default::default() };
            match kind {
                ClipKind::Media => c.media = *id,
                ClipKind::Comp => c.comp = *id,
                _ => c.sequence = *id,
            }
            Arc::new(c)
        })
        .collect();
    let t = Arc::new(Track { id: p.new_id(), clips, ..Default::default() });
    p.add_sequence(Sequence { name: name.into(), rate: R, width: 1920, height: 1080, video: vec![t], ..Default::default() })
}
struct Kit {
    app: Arc<App>,
    dir: PathBuf,
}
impl Kit {
    fn new(p: Project) -> Kit {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("pn-bins-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // a second of sound each
        let mut w: Vec<u8> = b"RIFF\x24\x7d\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00\x80\x3e\x00\x00\x00\x7d\x00\x00\x02\x00\x10\x00data\x00\x7d\x00\x00".to_vec();
        w.extend(std::iter::repeat_n(0u8, 32000));
        (0..4).for_each(|i| std::fs::write(dir.join(format!("{i}.wav")), &w).unwrap());
        let app = App::new(Engine::new());
        app.engine.doc.reset(p);
        Kit { app, dir }
    }
    fn p(&self) -> ProjectRef {
        self.app.project()
    }
    fn try_call(&self, tool: &str, a: Value) -> Result<Value> {
        self.app.call(&Ctx::none(), tool, a).map(|o| o.json)
    }
    #[track_caller]
    fn call(&self, tool: &str, a: Value) -> Value {
        self.try_call(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
    fn edit(&self, f: impl FnOnce(&mut Project) -> Result<()>) {
        self.app.mutate(&pn_commands::Args::new(json!({})).unwrap(), "Edit", f).unwrap();
    }
    /// A composition that lies in a bin.
    fn comp(&self, name: &str, bin: Id) -> Id {
        self.call("comp", json!({"op": "create", "name": name}));
        let id = self.p().comps.values().find(|c| c.name == name).unwrap_or_else(|| panic!("{name}")).id;
        self.edit(|p| {
            Arc::make_mut(p.comps.get_mut(&id).unwrap()).bin = bin;
            Ok(())
        });
        id
    }
    #[track_caller]
    fn bin(&self, name: &str, parent: Id) -> Id {
        id_of(&self.call("media_set", json!({"op": "bin_create", "name": name, "parent": format!("bin:{parent}")}))["bin"]).unwrap()
    }
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
/// What must hold of the bins of every project.
fn wrong(p: &Project) -> Vec<String> {
    let mut v = pn_model::validate::validate(p);
    let there: HashSet<Id> = p.bins.iter().map(|b| b.id).chain([0]).collect();
    if there.len() != p.bins.len() + 1 {
        v.push("two bins of one number".into())
    }
    for b in &p.bins {
        let (mut at, mut n) = (b.id, 0);
        while at != 0 && n <= p.bins.len() {
            match p.bins.iter().find(|x| x.id == at) {
                Some(x) => at = x.parent,
                None => {
                    v.push(format!("bin:{} '{}' lies in bin:{at}, which is not there", b.id, b.name));
                    break;
                }
            }
            n += 1;
        }
        if n > p.bins.len() {
            v.push(format!("bin:{} '{}' lies inside itself", b.id, b.name))
        }
    }
    let smart: HashSet<Id> = p.bins.iter().filter(|b| !b.query.is_empty()).map(|b| b.id).collect();
    let mut lies = |what: String, bin: Id| {
        if !there.contains(&bin) {
            v.push(format!("{what} lies in bin:{bin}, which is not there"))
        }
        if smart.contains(&bin) {
            v.push(format!("{what} lies in bin:{bin}, which shows a search and holds nothing"))
        }
    };
    p.bins.iter().for_each(|b| lies(format!("bin:{}", b.id), b.parent));
    p.media.values().for_each(|m| lies(format!("media:{}", m.id), m.bin));
    p.sequences.values().for_each(|s| lies(format!("timeline:{}", s.id), s.bin));
    p.comps.values().for_each(|c| lies(format!("comp:{}", c.id), c.bin));
    if p.bins.iter().filter(|b| b.trash).count() > 1 {
        v.push("two Trash bins".into())
    }
    v
}
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 33) as usize % n.max(1)
    }
    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}
fn world() -> Project {
    let mut p = Project { name: "W".into(), uuid: "w".into(), ..Default::default() };
    let m: Vec<Id> = (0..6).map(|i| item(&mut p, &format!("m{i}.mov"))).collect();
    let inner = timeline(&mut p, "inner", &[(ClipKind::Media, m[0]), (ClipKind::Media, m[1])]);
    timeline(&mut p, "outer", &[(ClipKind::Compound, inner), (ClipKind::Media, m[2])]);
    p
}
/// PT of the item: random moves of bins never create cycles or orphans. With everything else that moves or removes them, and files of bins.
#[test]
fn random_moves_create_no_cycles_and_no_orphans() {
    let ops: usize = std::env::var("POUNCE_FUZZ_OPS").ok().and_then(|s| s.parse().ok()).unwrap_or(if cfg!(debug_assertions) { 1500 } else { 20_000 });
    let mut tally = std::collections::BTreeMap::<&str, (usize, usize)>::new();
    let mut bad: std::collections::BTreeMap<String, String> = Default::default();
    let mut k = Kit::new(world());
    let mut g = Rng(0x9e37_79b9_7f4a_7c15);
    for n in 0..ops {
        if n % 250 == 0 {
            k = Kit::new(world());
            // compositions, each in a bin of its own; one is made into a clip
            for c in 0..4 {
                let b = k.bin("compositions", 0);
                let id = k.comp(&format!("comp{c}"), b);
                if c == 0 {
                    let (p, mut q) = (k.p(), None);
                    p.sequences.values().for_each(|s| q = Some(s.id));
                    k.edit(|p| {
                        let clip = Clip { id: p.new_id(), kind: ClipKind::Comp, comp: id, start: f(500), dur: f(50), name: "made".into(), ..Default::default() };
                        Arc::make_mut(&mut p.seq_mut(q.unwrap())?.video[0]).clips.push(Arc::new(clip));
                        Ok(())
                    });
                }
            }
        }
        let p = k.p();
        let bins: Vec<Id> = p.bins.iter().map(|b| b.id).chain([0, 0, 987_654]).collect();
        let things: Vec<String> = p.media.keys().map(|i| format!("media:{i}")).chain(p.sequences.keys().map(|i| format!("timeline:{i}"))).chain(p.bins.iter().map(|b| format!("bin:{}", b.id))).collect();
        let bin = |g: &mut Rng| format!("bin:{}", bins[g.below(bins.len())]);
        let held: HashSet<Id> = p.bins.iter().map(|b| b.parent).chain(p.media.values().map(|m| m.bin)).chain(p.sequences.values().map(|s| s.bin)).chain(p.comps.values().map(|c| c.bin)).collect();
        let hollow: Vec<Id> = p.bins.iter().filter(|b| !b.trash && !held.contains(&b.id)).map(|b| b.id).chain([987_654]).collect();
        // what holds nothing can be a search
        let empty = |g: &mut Rng| format!("bin:{}", hollow[g.below(hollow.len())]);
        let ids = |g: &mut Rng| (0..1 + g.below(3)).map(|_| things[g.below(things.len())].clone()).collect::<Vec<_>>();
        // what lies in the Trash is restored; now and then something else, which is refused
        let gone = p.trashed_bins();
        let m = p.media.values().filter(|m| gone.contains(&m.bin)).map(|m| format!("media:{}", m.id));
        let trashed: Vec<String> = m.chain(p.sequences.values().filter(|s| gone.contains(&s.bin)).map(|s| format!("timeline:{}", s.id))).chain(p.bins.iter().filter(|b| gone.contains(&b.parent)).map(|b| format!("bin:{}", b.id))).collect();
        let back = |g: &mut Rng| if trashed.is_empty() || g.chance(15) { ids(g) } else { (0..1 + g.below(3)).map(|_| trashed[g.below(trashed.len())].clone()).collect() };
        let crowded = p.bins.len() > 40;
        let file = k.dir.join(format!("{}.pouncebin", g.below(3)));
        let (op, tool, a) = match if crowded && g.chance(50) { 4 } else { g.below(17) } {
            0 => ("create", "media_set", json!({"op": "bin_create", "name": format!("b{}", g.below(9)), "parent": bin(&mut g), "query": if g.chance(25) { "cam:zf" } else { "" }})),
            1..=3 => ("into", "media_set", json!({"op": "bin_set", "bin": bin(&mut g), "parent": bin(&mut g)})),
            4 => ("remove", "media_set", json!({"op": "bin_remove", "bin": bin(&mut g)})),
            5 | 6 => ("move", "media_set", json!({"op": "bin_move", "ids": ids(&mut g), "bin": bin(&mut g)})),
            7 => ("trash", "media_set", json!({"op": "trash", "ids": ids(&mut g)})),
            8 => ("restore", "media_set", json!({"op": "restore", "ids": back(&mut g), "bin": bin(&mut g)})),
            9 => ("empty", "media_set", json!({"op": "trash_empty"})),
            10 => ("duplicate", "media_set", json!({"op": "duplicate", "ids": ids(&mut g), "bin": bin(&mut g)})),
            11 => ("search", "media_set", json!({"op": "bin_set", "bin": if g.chance(60) { empty(&mut g) } else { bin(&mut g) }, "query": if g.chance(60) { "rating:>=4" } else { "" }})),
            12 => ("export", "bin_file", json!({"op": "export", "bin": bin(&mut g), "path": file, "overwrite": true})),
            13 if file.exists() => ("import", "bin_file", json!({"op": "import", "path": file, "parent": bin(&mut g)})),
            15 => ("bring", "media_import", json!({"paths": [k.dir.join(format!("{}.wav", g.below(4)))], "bin": bin(&mut g)})),
            16 => ("part", "media_subclip", json!({"op": "create", "id": ids(&mut g)[0], "in": "1s", "out": "2s", "bin": bin(&mut g)})),
            _ => ("order", "media_set", json!({"op": "order", "ids": ids(&mut g), "by": 1})),
        };
        let before = k.p();
        let r = k.try_call(tool, a.clone());
        let after = k.p();
        let t = tally.entry(op).or_default();
        t.0 += 1;
        t.1 += (r.is_ok() && (op == "export" || *after != *before)) as usize;
        if r.is_err() {
            assert!(*after == *before, "a refusal changed the project: {a} {r:?}");
            continue;
        }
        let w = wrong(&after);
        if !w.is_empty() {
            // every kind of fault once, with the call that made it
            for x in w {
                let kind: String = x.chars().filter(|c| !c.is_ascii_digit()).collect::<String>().split('\'').next().unwrap_or("").to_string();
                bad.entry(format!("{op}: {kind}")).or_insert(format!("op {n} {tool} {a}: {x}"));
            }
            assert!(k.app.engine.doc.undo() || op == "export");
            continue;
        }
        if *after != *before {
            assert!(k.app.engine.doc.undo() && *k.p() == *before, "undo of {a}");
            assert!(k.app.engine.doc.redo() && *k.p() == *after, "redo of {a}");
        }
    }
    println!("{tally:?}");
    assert!(bad.is_empty(), "{} kinds of fault:\n{}", bad.len(), bad.iter().map(|(k, v)| format!("{k}\n    {v}")).collect::<Vec<_>>().join("\n"));
    // all of them were done, and often
    assert!(tally.values().all(|t| t.1 * 12 > t.0), "{tally:?}");
}
/// A bin copied into itself, or into one that lies inside of it, is refused with the words of a move.
#[test]
fn a_bin_is_copied_into_itself() {
    let k = Kit::new(world());
    let a = k.bin("A", 0);
    let b = k.bin("B", a);
    let before = k.p();
    for to in [a, b] {
        for op in ["duplicate", "bin_move"] {
            let e = k.try_call("media_set", json!({"op": op, "ids": [format!("bin:{a}")], "bin": format!("bin:{to}")})).unwrap_err();
            assert!(format!("{e:#}").contains("a bin cannot be inside itself") && *k.p() == *before, "{op} {to}: {e:#}");
        }
    }
    // beside itself, with what it holds
    k.call("media_set", json!({"op": "duplicate", "ids": [format!("bin:{a}")]}));
    assert!(wrong(&k.p()).is_empty() && k.p().bins.len() == 4, "{:?}", wrong(&k.p()));
}
/// What a removed bin held is one level up, compositions too.
#[test]
fn a_removed_bin_leaves_what_it_held_one_level_up() {
    let k = Kit::new(world());
    let a = k.bin("A", 0);
    let b = k.bin("B", a);
    let c = k.comp("c", b);
    k.call("media_set", json!({"op": "bin_remove", "bin": format!("bin:{b}")}));
    assert_eq!(k.p().comps[&c].bin, a);
    assert!(wrong(&k.p()).is_empty(), "{:?}", wrong(&k.p()));
    // the Trash is none of them
    k.call("media_set", json!({"op": "trash", "ids": [format!("bin:{a}")]}));
    let trash = k.p().bins.iter().find(|b| b.trash).unwrap().id;
    for x in [json!({"op": "bin_remove", "bin": format!("bin:{trash}")}), json!({"op": "bin_set", "bin": format!("bin:{trash}"), "query": "cam:zf"}), json!({"op": "bin_set", "bin": format!("bin:{trash}"), "parent": 0})] {
        assert!(k.try_call("media_set", x.clone()).is_err(), "{x}");
    }
    // compositions go when nothing is made with them
    k.call("media_set", json!({"op": "trash_empty"}));
    assert!(k.p().comps.is_empty() && k.p().bins.len() == 1, "{:?} {:?}", k.p().comps.keys(), k.p().bins);
}
/// A composition that a clip is made with stays, in the bin it was in.
#[test]
fn an_emptied_trash_keeps_the_compositions_of_clips() {
    let k = Kit::new(world());
    let a = k.bin("A", 0);
    let (used, left) = (k.comp("used", a), k.comp("left", a));
    let q = k.p().sequences.values().find(|s| s.name == "outer").unwrap().id;
    k.edit(|p| {
        let clip = Clip { id: p.new_id(), kind: ClipKind::Comp, comp: used, start: f(500), dur: f(50), name: "made".into(), ..Default::default() };
        Arc::make_mut(&mut p.seq_mut(q)?.video[0]).clips.push(Arc::new(clip));
        Ok(())
    });
    k.call("media_set", json!({"op": "trash", "ids": [format!("bin:{a}")]}));
    let o = k.call("media_set", json!({"op": "trash_empty"}));
    assert_eq!(o["removed"]["compositions"], 1, "{o}");
    let p = k.p();
    assert!(p.comps.contains_key(&used) && !p.comps.contains_key(&left) && p.comps[&used].bin == a && p.bins.iter().any(|b| b.id == a));
    assert!(wrong(&p).is_empty(), "{:?}", wrong(&p));
}
// ------------------------------------------------------------------ files
/// A bin with a bin in it, media with marks, a timeline that needs one from elsewhere, a composition, a smart bin.
fn shelf() -> (Kit, Id) {
    let k = Kit::new(world());
    let a = k.bin("Shelf", 0);
    let b = k.bin("Inner", a);
    let smart = id_of(&k.call("media_set", json!({"op": "bin_create", "name": "Best", "parent": format!("bin:{a}"), "query": "rating:>=4"}))["bin"]).unwrap();
    assert!(smart != 0);
    k.call("media_set", json!({"op": "bin_set", "bin": format!("bin:{b}"), "color": "blue"}));
    let title = k.comp("title", b);
    let id = |n: &str| k.p().media.values().find(|m| m.name == n).map(|m| m.id).or_else(|| k.p().sequences.values().find(|s| s.name == n).map(|s| s.id)).unwrap();
    k.call("media_set", json!({"op": "bin_move", "ids": [format!("media:{}", id("m3.mov"))], "bin": format!("bin:{b}")}));
    k.call("media_set", json!({"op": "bin_move", "ids": [format!("timeline:{}", id("outer")), format!("media:{}", id("m4.mov"))], "bin": format!("bin:{a}")}));
    // a timeline that is needed from elsewhere is made with a composition and shows a group; a recording has a sound, which has one
    let far = k.comp("far", 0);
    k.edit(|p| {
        let g = p.new_id();
        p.groups.push(GradeGroup { id: g, name: "Group".into(), ..Default::default() });
        let clip = Clip { id: p.new_id(), kind: ClipKind::Comp, comp: far, start: f(500), dur: f(50), name: "made".into(), ..Default::default() };
        let q = p.sequences.values().find(|s| s.name == "inner").unwrap().id;
        let t = Arc::make_mut(&mut p.seq_mut(q)?.video[0]);
        Arc::make_mut(&mut t.clips[0]).group = g;
        t.clips.push(Arc::new(clip));
        let (one, two) = (item(p, "sound1.mov"), item(p, "sound2.mov"));
        let m = p.media.values().find(|m| m.name == "m4.mov").unwrap().id;
        for (m, s) in [(m, one), (one, two)] {
            p.media_mut(m)?.synced.push(SyncedSound { media: s, at: f(3), speed: 1.0, replace: true, method: "timecode".into(), ..Default::default() });
        }
        Ok(())
    });
    // it shows a recording that lies elsewhere
    k.edit(|p| {
        let m = p.media.values().find(|m| m.name == "m5.mov").unwrap().id;
        let mut n = CompNode::new(p.new_id(), "media");
        n.media = m;
        Arc::make_mut(p.comps.get_mut(&title).unwrap()).nodes.push(n);
        Ok(())
    });
    k.call("media_set", json!({"op": "mark", "ids": [format!("media:{}", id("m3.mov"))], "in": "1s", "out": "2s"}));
    k.call("media_set", json!({"op": "set", "ids": [format!("media:{}", id("m4.mov"))], "values": {"rating": 5, "notes": "the good one", "keywords": ["sea"]}}));
    (k, a)
}
/// What the bins of a project are, without numbers: path of the bin, then what lies in it.
fn told(p: &Project, under: Id) -> Vec<String> {
    let mut out = vec![];
    let mut todo = vec![(under, String::new())];
    while let Some((bin, path)) = todo.pop() {
        for b in p.bins.iter().filter(|b| b.parent == bin) {
            let at = format!("{path}/{}", b.name);
            out.push(format!("{at} {:?} '{}' {}", b.label, b.query, b.off));
            todo.push((b.id, at));
        }
        for m in p.media.values().filter(|m| m.bin == bin) {
            let with: Vec<_> = m.synced.iter().map(|s| (p.media.get(&s.media).map(|m| m.name.clone()), s.at)).collect();
            out.push(format!("{path} {} {} {:?} {:?} {} {} {:?} {with:?}", m.name, m.path, m.mark_in, m.mark_out, m.rating, m.notes, m.keywords));
        }
        for s in p.sequences.values().filter(|s| s.bin == bin) {
            let name = |c: &Clip| (c.name.clone(), c.start, c.dur, p.media.get(&c.media).map(|m| m.name.clone()), p.seq(c.sequence).map(|s| s.name.clone()), p.comp(c.comp).map(|c| c.name.clone()), p.groups.iter().find(|g| g.id == c.group).map(|g| g.name.clone()));
            out.push(format!("{path} {} {:?}", s.name, s.tracks().map(|t| t.clips.iter().map(|c| name(c)).collect::<Vec<_>>()).collect::<Vec<_>>()));
        }
        for c in p.comps.values().filter(|c| c.bin == bin) {
            out.push(format!("{path} {} {} nodes", c.name, c.nodes.len()));
        }
    }
    out.sort();
    out
}
#[test]
fn a_bin_goes_into_another_project() {
    let (k, a) = shelf();
    let before = k.p();
    let file = k.dir.join("Shelf.pouncebin");
    let o = k.call("bin_file", json!({"op": "export", "bin": "Shelf", "path": file}));
    assert!(*k.p() == *before, "an export changes nothing");
    // two in the bin, two that "inner" shows, one that "outer" shows, one that the composition shows, two that are sounds; inner is there because outer shows it
    assert_eq!((o["bins"].as_u64(), o["media"].as_u64(), o["timelines"].as_u64(), o["compositions"].as_u64()), (Some(3), Some(8), Some(2), Some(2)), "{o}");
    // written again only when it may be replaced
    assert!(k.try_call("bin_file", json!({"op": "export", "bin": "Shelf", "path": file})).is_err());
    let c = k.call("bin_file", json!({"op": "contents", "path": file}));
    assert_eq!((c["bins"].as_u64(), c["list"].as_array().map(Vec::len)), (Some(3), Some(3)), "{c}");
    // what is needed from elsewhere lies in the bin itself
    let top = c["list"].as_array().unwrap().iter().find(|b| b["parent"] == 0).unwrap();
    assert_eq!((top["media"].as_u64(), top["timelines"].as_u64()), (Some(7), Some(2)), "{c}");
    // another project, whose numbers are others
    let there = Kit::new({
        let mut p = Project { name: "There".into(), uuid: "t".into(), next_id: 500, ..Default::default() };
        item(&mut p, "own.mov");
        p
    });
    let goal = there.bin("Goal", 0);
    let n = there.p();
    let o = there.call("bin_file", json!({"op": "import", "path": file, "parent": format!("bin:{goal}")}));
    let p = there.p();
    assert!(wrong(&p).is_empty(), "{:?}", wrong(&p));
    // all of it lies in the bin, also what it needed from elsewhere; what it was is what it is
    let mut want = told(&before, a);
    let elsewhere: Vec<String> = told(&before, 0).into_iter().filter(|l| l.starts_with(" inner ") || l.starts_with(" far ") || ["m0", "m1", "m2", "m5", "sound1", "sound2"].iter().any(|m| l.starts_with(&format!(" {m}.mov")))).collect();
    assert_eq!(elsewhere.len(), 8, "{elsewhere:?}");
    want.extend(elsewhere);
    want.sort();
    let top = id_of(&o["bins"][0]).unwrap();
    assert_eq!(told(&p, top), want);
    assert_eq!(o["offline"].as_array().unwrap().len(), 8, "nothing is where it was: {o}");
    assert!(p.bins.iter().any(|b| b.id == top && b.parent == goal && b.name == "Shelf"));
    // one step
    assert!(there.app.engine.doc.undo() && *there.p() == *n && there.app.engine.doc.redo());
    // a second time: media are used again, the bin has another name, and what is in one is not changed by the other
    let o = there.call("bin_file", json!({"op": "import", "path": file, "parent": format!("bin:{goal}")}));
    assert_eq!((o["media_shared"].as_u64(), o["media_added"].as_array().map(Vec::len)), (Some(8), Some(0)), "{o}");
    let p = there.p();
    let names: Vec<&str> = p.bins.iter().filter(|b| b.parent == goal).map(|b| b.name.as_str()).collect();
    assert!(wrong(&p).is_empty() && names == ["Shelf", "Shelf 2"], "{names:?}");
    assert_eq!(p.sequences.len(), 4);
}
/// Back into the project that it came from.
#[test]
fn a_bin_comes_back_into_its_own_project() {
    let (k, a) = shelf();
    let file = k.dir.join("Shelf.pouncebin");
    k.call("bin_file", json!({"op": "export", "bin": format!("bin:{a}"), "path": file}));
    let before = k.p();
    let o = k.call("bin_file", json!({"op": "import", "path": file}));
    assert_eq!(o["media_shared"], 8, "{o}");
    let p = k.p();
    assert!(wrong(&p).is_empty(), "{:?}", wrong(&p));
    assert_eq!((p.media.len(), p.sequences.len(), p.comps.len()), (before.media.len(), before.sequences.len() + 2, before.comps.len() + 2));
    // the timelines of the two are apart
    let ids: HashSet<Id> = p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| t.clips.iter().map(|c| c.id)).collect();
    assert_eq!(ids.len(), p.sequences.values().flat_map(|s| s.tracks()).map(|t| t.clips.len()).sum::<usize>());
}
/// What is refused, and that nothing changes then.
#[test]
fn what_is_no_bin_is_refused() {
    let (k, a) = shelf();
    let before = k.p();
    let d = &k.dir;
    let file = d.join("ok.pouncebin");
    k.call("bin_file", json!({"op": "export", "bin": format!("bin:{a}"), "path": file}));
    std::fs::write(d.join("text.pouncebin"), "no project").unwrap();
    std::fs::write(d.join("empty.pouncebin"), pn_model::serialize::project_bytes(&Project { name: "E".into(), ..Default::default() }, None).unwrap()).unwrap();
    std::fs::copy(&file, d.join("ok.pounce")).unwrap();
    let smart = k.p().bins.iter().find(|b| !b.query.is_empty()).unwrap().id;
    for x in [
        json!({"op": "import", "path": d.join("text.pouncebin")}),
        json!({"op": "import", "path": d.join("empty.pouncebin")}),
        json!({"op": "import", "path": d.join("ok.pounce")}),
        json!({"op": "import", "path": d.join("none.pouncebin")}),
        json!({"op": "import", "path": file, "parent": "bin:99999"}),
        json!({"op": "import", "path": file, "parent": format!("bin:{smart}")}),
        json!({"op": "export", "bin": "bin:99999", "path": d.join("x.pouncebin")}),
        json!({"op": "export", "bin": format!("bin:{a}"), "path": d.join("x.pounce")}),
    ] {
        assert!(k.try_call("bin_file", x.clone()).is_err(), "{x}");
        assert!(*k.p() == *before && !d.join("x.pounce").exists() && !d.join("x.pouncebin").exists(), "{x}");
    }
    // a damaged file says what was put right, as a project does, or is refused: never a project that is broken
    let text = std::fs::read_to_string(&file).unwrap();
    let mut g = Rng(7);
    for n in 0..60 {
        let mut b = text.clone().into_bytes();
        let at = g.below(b.len());
        if n % 2 == 0 { b.truncate(at) } else { b[at] = b"0123456789{}[],:\""[g.below(17)] }
        std::fs::write(d.join("bad.pouncebin"), &b).unwrap();
        let r = k.try_call("bin_file", json!({"op": "import", "path": d.join("bad.pouncebin")}));
        assert!(wrong(&k.p()).is_empty(), "{n} {at}: {:?}", wrong(&k.p()));
        if r.is_ok() {
            assert!(k.app.engine.doc.undo());
        }
        assert!(*k.p() == *before, "{n}");
    }
}
