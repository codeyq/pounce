//! b-mend23: films that are shared and merged, and files of before, after the judgement of 784b2270 (its weak tests: strangetext, comp, rippleall, notsaved).
//! Tests that remove folders remove them in target/scratch/b-mend23 alone.
use pn_base::*;
use pn_model::doc::shared::{self, Thing};
use pn_model::edit as ed;
use pn_model::merge3::{Conflict, Side};
use pn_model::serialize::load_project;
use pn_model::ways::join;
use pn_model::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
/// One test at a time: faults are armed and steps are counted for the whole process.
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn one() -> std::sync::MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}
fn dir(n: &str) -> PathBuf {
    // (in the scratch folder of this mend: nothing is removed elsewhere)
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/b-mend23/t").join(format!("{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn none(_: &Conflict) -> Option<Side> {
    None
}
fn open(f: &Path) -> Arc<Document> {
    let d = Arc::new(Document::new(Project::default()));
    d.open(f).unwrap();
    d
}
fn note(d: &Document, m: Id, text: &str) {
    d.edit("note", "", |p| Ok(p.media_mut(m)?.notes = text.into())).unwrap()
}
fn solid(p: &mut Project, s: Id, track: &str, at: i64, n: i64) -> Id {
    let spec = ed::SourceSpec {
        kind: ClipKind::Generator,
        generator: "solid".into(),
        src_out: Some(R.from_frame(n)),
        src_in: Some(Time::ZERO),
        ..Default::default()
    };
    let q = p.seq(s).unwrap();
    let t = q.tracks().find(|t| q.track_label(t.id) == track).unwrap().id;
    ed::place(p, s, &spec, ed::PlaceMode::Overwrite, R.from_frame(at), Some(t), None, None).unwrap().video[0]
}
/// A shared film: a timeline of two tracks, two media, a composition in a bin; Ann shares it, Bo has it open.
struct Film {
    f: PathBuf,
    m: Vec<Id>,
    comp: Id,
    bin: Id,
    a: Arc<Document>,
    b: Arc<Document>,
}
fn shared_film(n: &str) -> Film {
    let f = dir(n).join("film.pounce");
    let doc = Document::new(Project::default());
    let (m, comp, bin) = doc
        .edit("begin", "", |p| {
            let s = ed::new_sequence(p, "Cut", R, 64, 64, 2, 1)?;
            solid(p, s, "V1", 0, 50);
            let bin = p.new_id();
            p.bins.push(Bin { id: bin, name: "comps".into(), ..Default::default() });
            let comp = ed::new_comp(p, "Comp");
            let mut c = (*p.comps[&comp]).clone();
            c.bin = bin;
            p.comps.insert(comp, Arc::new(c));
            let m = (0..2)
                .map(|i| {
                    p.add_media(MediaItem {
                        name: format!("m{i}"),
                        path: format!("/nowhere/m{i}.mov"),
                        offline: true,
                        ..Default::default()
                    })
                })
                .collect();
            Ok((m, comp, bin))
        })
        .unwrap();
    doc.save(Some(&f)).unwrap();
    drop(doc);
    let a = open(&f);
    a.share("Ann").unwrap();
    let b = open(&f);
    b.shared().unwrap().call("Bo");
    Film { f, m, comp, bin, a, b }
}
fn saved_file(f: &Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(shared::folder(f).join("saved")).unwrap_or_default()).unwrap_or_default()
}
fn hex(b: &[u8]) -> String {
    format!("{:016x}", hash64(b, 0))
}
// ------------------------------------------------------------------ a stranger's write, locks, a save that does not end
/// Conflicts of what something that does not share the film wrote over it say so in their text (b-mend19: "say so in their text").
#[test]
fn what_a_stranger_wrote_says_so() {
    let _one = one();
    let x = shared_film("strangetext");
    let before = std::fs::read(&x.f).unwrap();
    note(&x.a, x.m[0], "Ann's");
    x.a.save(None).unwrap();
    std::fs::write(x.f.with_extension("tmp"), &before).unwrap();
    std::fs::rename(x.f.with_extension("tmp"), &x.f).unwrap();
    let r = x.b.refresh(&none).unwrap();
    let texts: Vec<&str> = r.open.iter().map(|c| c.text.as_str()).collect();
    eprintln!("{texts:?}");
    assert!(r.strange && !texts.is_empty(), "{r:?}");
    assert!(texts.iter().all(|t| t.contains("written by something that does not share it")), "{texts:?}");
}
/// A lock of a bin holds a composition in it: Bo, who changed it before the lock, cannot decide for his own against it (b-mend19: "media, timelines, compositions,
/// bins").
#[test]
fn a_lock_of_a_bin_holds_a_composition_in_it() {
    let _one = one();
    let x = shared_film("comp");
    let rename = |d: &Document, to: &str| {
        d.edit("name", "", |p| {
            let mut c = (*p.comps[&x.comp]).clone();
            c.name = to.into();
            p.comps.insert(x.comp, Arc::new(c));
            Ok(())
        })
        .unwrap()
    };
    rename(&x.b, "Bo's, before the lock");
    let p = x.a.snapshot();
    x.a.shared().unwrap().lock(&p, &Thing::of(&p, "bin", x.bin), "comps").unwrap();
    rename(&x.a, "Ann's, under her lock");
    x.a.save(None).unwrap();
    let r = x.b.refresh(&|_| Some(Side::Ours)).map(|r| r.settled.len()).map_err(|e| format!("{e:#}"));
    eprintln!("{r:?}");
    assert!(
        r.as_ref().is_err_and(|e| e.contains("locked by Ann")),
        "Bo decided for his own against Ann's lock of the bin around the composition: {r:?}"
    );
    assert_eq!(x.b.snapshot().comps[&x.comp].name, "Bo's, before the lock", "nothing was changed");
}
/// A save of those who share it that does not take the place of the film (its last step fails) says so: the word that the film is going to be it goes, and
/// so does its copy; Bo, who refreshes, finds the film as it was and nothing strange (b-mend19: what the last save wrote lies beside the film).
#[test]
fn a_save_that_does_not_take_the_place_of_the_film_says_so() {
    let _one = one();
    let x = shared_film("notsaved");
    let film = std::fs::read(&x.f).unwrap();
    note(&x.a, x.m[1], "Ann's");
    fault::arm(&format!("named {}", x.f.display()), 1);
    let e = x.a.save(None).map_err(|e| format!("{e:#}"));
    fault::arm(&format!("named {}", x.f.display()), 0);
    assert!(e.is_err(), "{e:?}");
    assert_eq!(std::fs::read(&x.f).unwrap(), film, "the film is as it was");
    let said = saved_file(&x.f);
    let copies: Vec<String> = std::fs::read_dir(shared::folder(&x.f))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("saved-"))
        .collect();
    eprintln!("{said}; {copies:?}");
    assert_eq!(
        (said["hash"].as_str(), said["was"].as_str()),
        (Some(hex(&film).as_str()), None),
        "it still says that the film is going to be what was not saved"
    );
    assert_eq!(copies, [format!("saved-{}.pounce", hex(&film))], "what was not saved lies beside the film");
    let r = x.b.refresh(&none).unwrap();
    assert!(!r.strange && r.open.is_empty(), "{r:?}");
    // (and the next save goes through)
    x.a.save(None).unwrap();
    assert_eq!(load_project(&x.f).unwrap().media[&x.m[1]].notes.to_string(), "Ann's");
}
/// Cy, who shares the film, dies in the middle of a save: its copy lies beside the film and it has said that the film is going to be that, and the film is as
/// it was. Ann's next save under the turn tells by what the film holds that this save did not end; when her own does not take the place of the film either,
/// what is said is what the film holds, and Bo, who refreshes, finds nothing strange (b-mend19: "a save that died in the middle is settled").
#[test]
fn a_save_that_died_in_the_middle_is_settled() {
    let _one = one();
    let x = shared_film("settle");
    // (the steps of such a save, counted in Bo's)
    note(&x.b, x.m[0], "Bo's");
    fault::listen(true);
    x.b.save(None).unwrap();
    let steps = fault::listen(false);
    // (the turn is taken, the copy is put beside the film and it is said that the film is going to be that: then the step before it takes its place)
    let said = steps.iter().position(|s| *s == "saved").expect("its copy");
    let at = steps[said..].iter().position(|s| *s == "turn").expect("the step before the film takes its place") + said + 1;
    let at = at as u64;
    let film = std::fs::read(&x.f).unwrap();
    x.a.refresh(&none).unwrap();
    let st = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "the_child_of_settle", "--quiet", "--nocapture", "--include-ignored"])
        .env("PN_M23_FILM", &x.f)
        .env("PN_M23_AT", at.to_string())
        .env("PN_M23_MEDIUM", x.m[1].to_string())
        .env("POUNCE_HOME", x.f.with_file_name("home-cy"))
        .status()
        .unwrap();
    assert!(!st.success(), "Cy's save ended: {steps:?}");
    let said = saved_file(&x.f);
    assert_eq!(std::fs::read(&x.f).unwrap(), film, "Cy's save took the place of the film: {steps:?}");
    assert_eq!(
        said["was"].as_str(),
        Some(hex(&film).as_str()),
        "Cy did not die where it says that the film is going to be its own: {said}"
    );
    note(&x.a, x.m[1], "Ann's");
    fault::arm(&format!("named {}", x.f.display()), 1);
    let e = x.a.save(None).map_err(|e| format!("{e:#}"));
    fault::arm(&format!("named {}", x.f.display()), 0);
    assert!(e.is_err(), "{e:?}");
    let said = saved_file(&x.f);
    eprintln!("{said}");
    assert_eq!((said["hash"].as_str(), said["was"].as_str()), (Some(hex(&film).as_str()), None), "what is said is not what the film holds");
    let r = x.b.refresh(&none).unwrap();
    assert!(!r.strange && r.open.is_empty(), "{r:?}");
    x.a.save(None).unwrap();
}
/// Cy's save, which dies at its step `PN_M23_AT`.
#[test]
#[ignore = "a child of a_save_that_died_in_the_middle_is_settled"]
fn the_child_of_settle() {
    let (Some(f), Ok(at), Ok(m)) = (std::env::var_os("PN_M23_FILM"), std::env::var("PN_M23_AT"), std::env::var("PN_M23_MEDIUM")) else {
        return;
    };
    let d = open(Path::new(&f));
    d.shared().unwrap().call("Cy");
    note(&d, m.parse().unwrap(), "Cy's");
    fault::die_at(at.parse().unwrap());
    let r = d.save(None);
    fault::die_at(0);
    eprintln!("Cy's save ended: {r:?}");
}
// ------------------------------------------------------------------ merging
fn base() -> (Project, Id, Vec<Id>, Id) {
    let doc = Document::new(Project::default());
    let (s, clips, v2) = doc
        .edit("begin", "", |p| {
            let s = ed::new_sequence(p, "Cut", R, 64, 64, 3, 1)?;
            let clips = (0..4).map(|i| solid(p, s, "V1", i * 50, 50)).collect::<Vec<_>>();
            // (V2 has clips behind the place, V3 nothing)
            let v2 = (0..4).map(|i| solid(p, s, "V2", i * 50, 50)).collect::<Vec<_>>();
            Ok((s, clips, v2[3]))
        })
        .unwrap();
    ((*doc.snapshot()).clone(), s, clips, v2)
}
/// A ripple of all tracks that have something behind the place (V1 and V2: the first clip of each 10 frames shorter, all behind it 10 earlier).
fn ripple_all(p: &mut Project, s: Id) {
    let q = Arc::make_mut(p.sequences.get_mut(&s).unwrap());
    for t in q.video.iter_mut().take(2) {
        let t = Arc::make_mut(t);
        let end = t.clips[0].end();
        for (i, c) in t.clips.iter_mut().enumerate() {
            if i == 0 {
                Arc::make_mut(c).dur = c.dur - R.from_frame(10);
            } else if c.start >= end {
                Arc::make_mut(c).start = c.start - R.from_frame(10);
            }
        }
    }
}
/// One ripples all tracks that have something behind the place; the other puts a clip behind it on V3, which had nothing there, and one on V2, which moved:
/// the one on V2 moves along unasked; whether the one on V3 moves along cannot be told where a version before has saved the ripple, and it is asked, in either order, and it lies as is decided.
#[test]
fn a_clip_on_a_track_with_nothing_behind_a_ripple_is_asked() {
    let _one = one();
    let (b, s, _, _) = base();
    let mut x = {
        let mut p = b.clone();
        ripple_all(&mut p, s);
        p
    };
    let (y, on2, on3) = {
        let mut p = b.clone();
        let on2 = solid(&mut p, s, "V2", 210, 10);
        let on3 = solid(&mut p, s, "V3", 300, 10);
        (p, on2, on3)
    };
    // (by an edit of this version it is written down: b_steps8 `what_lies_over_an_empty_track`)
    went::forget(&mut x);
    let at = |p: &Project, c: Id| R.to_frame(p.seq(s).unwrap().clip(c).map(|c| c.start).unwrap_or(Time(-1)));
    for (order, ours, theirs) in [("ripple first", &x, &y), ("clips first", &y, &x)] {
        let j = join(&b, ours, theirs, &none).unwrap();
        let asked: Vec<String> = j.open.iter().map(|c| c.object.clone()).collect();
        eprintln!("{order}: asked {asked:?}: {:?}", j.open.iter().map(|c| &c.text).collect::<Vec<_>>());
        assert!(asked.contains(&format!("clip:{on3}")), "{order}: the clip on V3 is not asked: {asked:?}");
        assert!(!asked.contains(&format!("clip:{on2}")), "{order}: the clip on V2 is asked: {asked:?}");
        // decided: with the ripple, or where it was put
        let maker = if std::ptr::eq(ours, &y) { Side::Ours } else { Side::Theirs };
        let other = if maker == Side::Ours { Side::Theirs } else { Side::Ours };
        for (side, want) in [(maker, 300), (other, 290)] {
            let j = join(&b, ours, theirs, &|c| (c.object == format!("clip:{on3}")).then_some(side)).unwrap();
            assert!(j.open.is_empty(), "{order}: {:?}", j.open);
            assert_eq!((at(&j.p, on3), at(&j.p, on2)), (want, 200), "{order}, {side:?}");
        }
    }
}
// ------------------------------------------------------------------ files of before
/// Files before minor version 6 that use documents in grey with a colour profile say once, when they are opened, that these look otherwise now; files of 6,
/// and files without such documents, say nothing.
#[test]
fn documents_in_grey_of_before_are_named() {
    let _one = one();
    // (what the media layer says of a file, here by its name)
    pn_model::older::on_grey(|p| p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with("grey")));
    let d = dir("grey");
    let mut p = Project::default();
    let ids: Vec<Id> = ["grey.psd", "rgb.psd", "grey.mov", "GREY two.PSB"]
        .iter()
        .map(|n| {
            p.add_media(MediaItem { name: (*n).into(), path: d.join(n).to_string_lossy().into(), offline: true, ..Default::default() })
        })
        .collect();
    let f = d.join("before.pounce");
    pn_model::serialize::save_project(&p, &f).unwrap();
    let text = std::fs::read_to_string(&f).unwrap();
    let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
    let said = |v: &serde_json::Value| {
        std::fs::write(&f, serde_json::to_vec_pretty(v).unwrap()).unwrap();
        load_project(&f).unwrap().foreign.notes.iter().filter(|n| n.contains("document(s) in grey")).cloned().collect::<Vec<_>>()
    };
    assert!(said(&v).is_empty(), "a file of now");
    v["minor"] = serde_json::json!(5);
    let n = said(&v);
    eprintln!("{n:?}");
    assert_eq!(n.len(), 1, "{n:?}");
    assert!(
        n[0].starts_with("2 document(s)") && n[0].contains(&format!("media:{}", ids[0])) && n[0].contains(&format!("media:{}", ids[3])),
        "{n:?}"
    );
    // (saved, it is of now)
    let p = load_project(&f).unwrap();
    pn_model::serialize::save_project(&p, &f).unwrap();
    assert!(load_project(&f).unwrap().foreign.notes.iter().all(|n| !n.contains("in grey")));
}
