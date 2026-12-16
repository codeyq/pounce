//! `core-scale`, "lazy timeline loading", as a person and as an agent use a film whose other timelines are read when they are used: edits of bins, media,
//! compositions and grade groups read none of them; a LUT that is named again reads only the timeline that names it; a clip or a timeline that is named
//! by its id or its name reads only its own.
mod common;
use common::*;
use pn_base::*;
use pn_commands::Ctx;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
const ACTORS: [&str; 2] = ["person", "agent:t"];
const LUT: &str = "/no/such/disk/old.cube";
/// A film: the open timeline and twelve reels of four clips; reel 5 has a node with a LUT, reel 7 a title. Media that no timeline uses as well.
fn film(dir: &Path) -> (PathBuf, Vec<Id>, Vec<Id>, Id) {
    let mut p = Project { name: "More".into(), ..Project::for_new() };
    let media: Vec<Id> = (0..60)
        .map(|i| {
            let info = MediaInfo { container: "mov".into(), duration: Time::SECOND * 60, fingerprint: i as u64 + 1, video: vec![VideoStream { width: 1920, height: 1080, rate: R, frames: 1500, ..Default::default() }], ..Default::default() };
            p.add_media(MediaItem { name: format!("C{i:04}.MOV"), path: format!("/no/such/disk/C{i:04}.MOV"), info, offline: true, ..Default::default() })
        })
        .collect();
    let (mut reels, mut nine) = (vec![], 0);
    for t in 0..13usize {
        let mut clips: Vec<Clip> = (0..4).map(|i| Clip { id: p.new_id(), media: media[(t * 4 + i) % 52], name: format!("c{t}.{i}"), start: R.from_frame(50 * i as i64), dur: R.from_frame(50), ..Default::default() }).collect();
        if t == 5 {
            let node = Node { id: p.new_id(), lut: LUT.into(), ..Default::default() };
            clips[1].grade = Some(Arc::new(Grade { nodes: vec![node], ..Default::default() }));
        }
        if t == 9 {
            nine = clips[2].id
        }
        if t == 7 {
            clips.push(Clip { id: p.new_id(), kind: ClipKind::Title, name: "title".into(), start: R.from_frame(200), dur: R.from_frame(20), ..Default::default() });
        }
        let track = Arc::new(Track { id: p.new_id(), kind: TrackKind::Video, clips: clips.into_iter().map(Arc::new).collect(), ..Default::default() });
        let name = if t == 0 { "Open".to_string() } else { format!("Reel {t}") };
        reels.push(p.add_sequence(Sequence { name, rate: R, width: 1920, height: 1080, video: vec![track], ..Default::default() }));
    }
    p.active_sequence = reels[0];
    let f = dir.join("more.pounce");
    Document::new(p).save(Some(&f)).unwrap();
    (f, reels, media, nine)
}
fn call(k: &Kit, actor: &str, tool: &str, a: Value) -> Value {
    k.run_as(&Ctx { actor: if actor == "person" { "person" } else { "agent:t" }, ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{actor}: {tool} {a}: {e:#}"))
}
/// The film opened as File > Open does: how many timelines are not read.
fn opened(k: &Kit, f: &Path) -> usize {
    call(k, "person", "project", json!({"op": "open", "path": f, "discard": true}));
    let n = k.p().sequences.unread();
    assert_eq!(n, 12, "read later");
    n
}
/// What is in the film now is sound, all of it read apart.
fn sound(k: &Kit) {
    let p = Project { sequences: k.p().sequences.detached(), ..(*k.p()).clone() };
    assert!(validate::validate(&p).is_empty(), "{:?}", validate::validate(&p));
}

/// Bins made, renamed, filled; a composition made and deleted; a grade group made and taken apart; media that no timeline uses removed. The proof that an
/// edit is sound (`validate::validate_edit`) reads no timeline that the edit did not change.
#[test]
fn edits_of_bins_media_compositions_and_groups_read_no_timeline() {
    for (n, actor) in ACTORS.into_iter().enumerate() {
        let k = empty(&format!("more-top-{n}"));
        let (f, _, media, _) = film(&k.dir);
        let unread = opened(&k, &f);
        let left = |what: &str| assert_eq!(k.p().sequences.unread(), unread, "{actor}: {what} read timelines");
        let bin = call(&k, actor, "media_set", json!({"op": "bin_create", "name": "Day 1"}))["bin"].clone();
        left("a bin that is made");
        call(&k, actor, "media_set", json!({"op": "bin_rename", "bin": bin, "name": "Day one"}));
        left("a bin that is named again");
        call(&k, actor, "media_set", json!({"op": "bin_move", "ids": [format!("media:{}", media[55])], "bin": bin}));
        left("a medium put into a bin");
        let comp = call(&k, actor, "comp", json!({"op": "create", "name": "Alone"}))["comp"].clone();
        left("a composition that is made");
        call(&k, actor, "comp", json!({"op": "delete", "comp": comp}));
        left("a composition that is deleted");
        let clip = format!("clip:{}", k.p().active().unwrap().video[0].clips[0].id);
        call(&k, actor, "grade_group", json!({"op": "add", "clips": [clip], "name": "Look"}));
        left("a grade group that is made");
        call(&k, actor, "grade_group", json!({"op": "remove", "clips": [clip]}));
        left("a clip taken out of its group");
        call(&k, actor, "media_set", json!({"op": "remove", "ids": [format!("media:{}", media[57]), format!("media:{}", media[58])]}));
        left("media that no timeline uses, removed");
        sound(&k);
    }
}

/// A LUT that a node of a timeline that is not read names is given another file: that timeline is read, the others stay unread.
#[test]
fn a_lut_named_again_reads_only_the_timeline_that_names_it() {
    for (n, actor) in ACTORS.into_iter().enumerate() {
        let k = empty(&format!("more-lut-{n}"));
        let (f, reels, _, _) = film(&k.dir);
        let unread = opened(&k, &f);
        let new = k.dir.join("new.cube");
        let lattice: String = (0..8).map(|i| format!("{} {} {}\n", i & 1, (i >> 1) & 1, (i >> 2) & 1)).collect();
        std::fs::write(&new, format!("LUT_3D_SIZE 2\n{lattice}")).unwrap();
        call(&k, actor, "lut", json!({"op": "relink", "lut": LUT, "path": new}));
        let p = k.p();
        assert_eq!(p.sequences.unread(), unread - 1, "{actor}: only reel 5 is read");
        assert!(p.sequences.is_read(&reels[5]));
        let lut = &p.seq(reels[5]).unwrap().video[0].clips[1].grade.as_ref().unwrap().nodes[0].lut;
        assert_eq!(Path::new(lut), new.canonicalize().unwrap_or(new.clone()), "{actor}");
        sound(&k);
    }
}

/// A clip of a timeline that is not read, named by its id (a parameter set on it), and a timeline named by its name (what media a plan needs): only
/// that timeline is read, not those before it.
#[test]
fn what_is_named_reads_only_its_own_timeline() {
    for (n, actor) in ACTORS.into_iter().enumerate() {
        let k = empty(&format!("more-named-{n}"));
        let (f, reels, _, id) = film(&k.dir);
        let unread = opened(&k, &f);
        let ids: Vec<Id> = k.p().sequences.all_keys().copied().collect();
        call(&k, actor, "param_set", json!({"target": format!("clip:{id}"), "timeline": format!("timeline:{}", reels[9]), "values": {"opacity": 40}}));
        assert_eq!(k.p().sequences.unread(), unread - 1, "{actor}: a clip of reel 9 by its id");
        call(&k, actor, "media_manage", json!({"op": "plan", "timelines": ["Reel 11"]}));
        assert_eq!(k.p().sequences.unread(), unread - 2, "{actor}: reel 11 by its name");
        assert!(ids.iter().filter(|i| !k.p().sequences.is_read(i)).count() == unread - 2);
        sound(&k);
    }
}
