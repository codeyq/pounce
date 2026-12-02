//! Presets of an ingest (media-ingest): one call copies, verifies, renames, brings into a bin, sets metadata and colour by rule, and starts proxies; the cards
//! that are connected are found.
mod common;
use common::*;
use pn_engine::files::{Card, Volume, VolumeKind};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

const CUBE: &str = "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
struct Cards(Vec<Volume>);
impl pn_engine::disks::Disks for Cards {
    fn volumes(&self) -> Vec<Volume> {
        self.0.clone()
    }
    fn unmount(&self, _: &Volume) -> pn_base::Result<(bool, String)> {
        unreachable!("nothing is ejected here")
    }
}
fn at(f: &Path, s: u64) {
    std::fs::File::options().append(true).open(f).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(1_790_000_000 + s)).unwrap()
}
/// Sony's recording of which the camera is known, with its companion; a sound; in this order of time: the second file first.
fn card(k: &Kit) -> Option<PathBuf> {
    let cam = fixture("sony.mov", &["-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25,trim=end_frame=50", "-c:v", "prores_ks", "-profile:v", "1", "-movflags", "use_metadata_tags", "-metadata", "com.apple.quicktime.make=SONY", "-metadata", "com.apple.quicktime.model=ILCE-7RM5"])?;
    let d = k.dir.join("CARD A");
    std::fs::create_dir_all(d.join("CLIP")).unwrap();
    for (from, n, t) in [(Some(cam), "C0002.MOV", 10), (movie(), "C0001.MOV", 20), (None, "C0002M01.XML", 10), (None, "TONE.WAV", 30)] {
        let f = d.join("CLIP").join(n);
        match from {
            Some(x) => drop(std::fs::copy(x, &f).unwrap()),
            None if n.ends_with("XML") => std::fs::write(&f, b"<a/>").unwrap(),
            None => pn_audio::offline::write_wav(&f, 48_000, 2, 24, &vec![0.1; 48_000]).map(drop).unwrap(),
        }
        at(&f, t)
    }
    Some(d)
}
fn files(d: &Path) -> Vec<String> {
    let mut v: Vec<String> = pn_engine::walk::walk(d, Default::default(), &|_| true, &|| false).found.into_iter().map(|f| f.rel.to_string_lossy().into_owned()).filter(|n| !n.ends_with(".mhl")).collect();
    v.sort();
    v
}
/// Everything that the preset says is there afterwards: files under their names in both places, proven; the bin inside of the bin; metadata and colour of those
/// that the rules find and of no other; one step takes the import and all of it back. What a preset cannot hold is refused when it is kept.
#[test]
fn a_preset_does_all_of_it() {
    let _home = pn_base::Home::new();
    let k = empty("b-ingest");
    let Some(c) = card(&k) else { return };
    let (one, two) = (k.dir.join("Disk 1"), k.dir.join("Disk 2"));
    [&one, &two].into_iter().for_each(|d| std::fs::create_dir_all(d).unwrap());
    let lut = k.dir.join("show.cube");
    std::fs::write(&lut, CUBE).unwrap();
    let values = json!({
        "to": one, "also": [two], "name": "{card} day", "verify": "md5", "rename": "SHOW_{counter:4}_{name}", "bin": "Rushes/{card}",
        "values": {"keywords": ["first day"], "meta": {"scene": "12A"}},
        "rules": [
            {"text": "cam:7RM5", "values": {"color_space": "slog3-sgamut3cine", "rating": 4}, "transform": {"mode": "lut", "lut": lut, "look": "builtin:print_warm", "look_mix": 0.5}},
            {"text": "kind:audio", "values": {"notes": "wild track"}},
        ],
    });
    k.ok("media_manage", json!({"op": "ingest_save", "name": "Documentary", "values": values}));
    let e = k.no("media_manage", json!({"op": "ingest_save", "name": "Documentary", "values": {}}));
    assert!(e.contains("overwrite=true"), "{e}");
    let l = k.ok("media_manage", json!({"op": "ingest_presets"}));
    assert_eq!((l["presets"][0]["name"].as_str(), &l["presets"][0]["values"]), (Some("Documentary"), &values), "{l}");
    // rehearsed: the names, and nothing else
    let dry = k.ok("media_manage", json!({"op": "ingest", "preset": "Documentary", "paths": [c], "dry_run": true}));
    let to = |n: &str| dry["names"].as_array().unwrap().iter().find(|x| x["from"].as_str().unwrap().ends_with(n)).map(|x| file_name_of(&x["to"])).unwrap();
    assert_eq!((to("C0002.MOV"), to("C0002M01.XML"), to("C0001.MOV"), to("TONE.WAV")), ("SHOW_0001_C0002.MOV".into(), "SHOW_0001_C0002M01.XML".into(), "SHOW_0002_C0001.MOV".into(), "SHOW_0003_TONE.WAV".into()), "{dry}");
    assert!(files(&one).is_empty() && k.p().media.is_empty());
    let r = k.ok("media_manage", json!({"op": "ingest", "preset": "Documentary", "paths": [c]}));
    assert_eq!((r["proven"].as_bool(), r["imported"].as_array().map(Vec::len), r["preset"].as_str(), r["bin"].as_str()), (Some(true), Some(3), Some("Documentary"), Some("Rushes/CARD A")), "{r}");
    let want: Vec<String> = ["SHOW_0001_C0002.MOV", "SHOW_0001_C0002M01.XML", "SHOW_0002_C0001.MOV", "SHOW_0003_TONE.WAV"].iter().map(|n| format!("CARD A day/CARD A/CLIP/{n}")).collect();
    for d in [&one, &two] {
        assert_eq!(files(d), want, "{}", d.display());
    }
    let list = pn_engine::clones::lists(&one.join("CARD A day"));
    assert!(std::fs::read_to_string(&list[0]).unwrap().contains("<md5>"));
    assert_eq!(k.ok("media_manage", json!({"op": "verify", "path": two.join("CARD A day")}))["ok"], true);
    // the project
    let p = k.p();
    let of = |n: &str| p.media.values().find(|m| m.path.ends_with(n)).unwrap_or_else(|| panic!("{n}")).clone();
    let (sony, other, tone) = (of("SHOW_0001_C0002.MOV"), of("SHOW_0002_C0001.MOV"), of("SHOW_0003_TONE.WAV"));
    let inside = p.bins.iter().find(|b| b.name == "CARD A").unwrap();
    assert_eq!(p.bins.iter().find(|b| b.id == inside.parent).map(|b| &*b.name), Some("Rushes"));
    for m in [&sony, &other, &tone] {
        assert_eq!((m.bin, m.keywords.clone(), m.field("scene")), (inside.id, vec!["first day".to_string()], "12A"), "{}", m.name);
        assert!(m.path.starts_with(&*one.to_string_lossy()));
    }
    assert_eq!((sony.color_space(), sony.rating, sony.pipeline.lut.ends_with("show.cube"), &*sony.pipeline.look, sony.pipeline.look_mix), ("slog3-sgamut3cine", 4, true, "builtin:print_warm", 0.5), "{:?}", sony.pipeline);
    assert_eq!((other.rating, other.pipeline == Default::default(), &*tone.notes, &*sony.notes), (0, true, "wild track", ""));
    assert_ne!(other.color_space(), "slog3-sgamut3cine");
    // one step
    k.ok("history", json!({"op": "undo"}));
    assert!(k.p().media.is_empty() && k.p().bins.is_empty());
    k.ok("history", json!({"op": "redo"}));
    // again: nothing is copied twice, and what a person changed since stays
    k.ok("media_set", json!({"op": "set", "ids": [format!("media:{}", sony.id)], "values": {"rating": 1}}));
    let r = k.ok("media_manage", json!({"op": "ingest", "preset": "Documentary", "paths": [c]}));
    assert_eq!((r["copied"].as_u64(), r["already_there"].as_u64(), r["imported"].as_array().map(Vec::len)), (Some(0), Some(4), Some(0)), "{r}");
    assert_eq!((k.p().media.len(), k.p().media[&sony.id].rating), (3, 1));
    // what is said in the call goes before the preset
    let three = k.dir.join("Disk 3");
    let r = k.ok("media_manage", json!({"op": "ingest", "preset": "Documentary", "paths": [c.join("CLIP/TONE.WAV")], "to": three, "name": "T", "bin": "Sound"}));
    assert_eq!((files(&three), r["bin"].as_str()), (vec!["T/SHOW_0001_TONE.WAV".to_string()], Some("Sound")), "{r}");
    // kept off the list, and back
    k.ok("media_manage", json!({"op": "ingest_remove", "name": "Documentary"}));
    let e = k.no("media_manage", json!({"op": "ingest", "preset": "Documentary", "paths": [c]}));
    assert!(e.contains("ingest_save"), "{e}");
    assert_eq!(k.ok("media_manage", json!({"op": "ingest_restore", "name": "Documentary"}))["values"], values);
    // what it cannot hold
    for (bad, word) in [
        (json!({"form": 1}), "to, also, name"), (json!({"rename": "{what}"}), "{counter}"), (json!({"rename": "a/b"}), "no / in them"), (json!({"to": "Disk"}), "whole path"),
        (json!({"values": {"color_space": "nope"}}), "nope"), (json!({"verify": "crc"}), "xxh64"), (json!({"rules": [{"values": {}}]}), "search of the pool"), (json!({"rules": [{"text": "cam:", "values": {}}]}), "not finished"),
        (json!({"proxy": {"codec": "dv"}}), "codec"), (json!({"proxy": {"size": 2}}), "only_hard"), (json!({"transform": {"mode": "lut", "lut": "/no/such.cube"}}), "such.cube"), (json!({"values": {"nothing": 1}}), "nothing"),
    ] {
        let e = k.no("media_manage", json!({"op": "ingest_save", "name": "bad", "values": bad}));
        assert!(e.contains(word), "{bad}: {e}");
    }
    assert_eq!(k.ok("media_manage", json!({"op": "ingest_presets"}))["presets"].as_array().map(Vec::len), Some(1));
    let e = k.no("media_manage", json!({"op": "ingest", "preset": "Documentary"}));
    assert!(e.contains("no camera card is connected"), "{e}");
}
fn file_name_of(v: &serde_json::Value) -> String {
    pn_base::file_name(v.as_str().unwrap()).to_string()
}
/// A card that is connected is found without its path; proxies are asked for what came and moves, and the media is there when they cannot be made.
#[test]
fn cards_are_found_and_proxies_begin() {
    let _home = pn_base::Home::new();
    let k = empty("b-ingest-card");
    let Some(c) = card(&k) else { return };
    let disk = |p: &Path, name: &str, card: Option<Card>| Volume { path: p.to_string_lossy().into_owned(), name: name.into(), kind: VolumeKind::External, total: 1 << 30, free: 1 << 29, read_only: false, fs: "exfat".into(), card };
    let work = k.dir.join("Disk 1");
    std::fs::create_dir_all(&work).unwrap();
    let sony = Card { system: "Sony XAVC", clips: vec!["CLIP".into()] };
    k.app.engine.files.set_disks(Arc::new(Cards(vec![disk(&work, "Work", None), disk(&c, "SONY 1", Some(sony))])));
    k.ok("media_manage", json!({"op": "ingest_save", "name": "Card", "values": {"to": work, "rename": "{card}_{date}_{counter}", "proxy": {"codec": "h264", "height": 180}}}));
    let l = k.ok("media_manage", json!({"op": "ingest_presets"}));
    assert_eq!((l["cards"].as_array().map(Vec::len), l["cards"][0]["system"].as_str(), l["cards"][0]["name"].as_str()), (Some(1), Some("Sony XAVC"), Some("SONY 1")), "{l}");
    let r = k.ok("media_manage", json!({"op": "ingest", "preset": "Card"}));
    assert_eq!((r["imported"].as_array().map(Vec::len), r["proven"].as_bool()), (Some(3), Some(true)), "{r}");
    let day = pn_base::sys::local_time(1_790_000_010)[..10].replace('-', "");
    assert!(files(&work).iter().any(|n| n.ends_with(&format!("SONY 1_{day}_001.MOV"))), "{:?}", files(&work));
    // (both movies; the sound has no pictures. Nothing is encoded here: the encoder has no turn)
    let jobs = r["proxies"].as_array().unwrap_or_else(|| panic!("{r}"));
    let ids: Vec<&str> = jobs.iter().map(|j| j["media"].as_str().unwrap()).collect();
    let moving: Vec<String> = k.p().media.values().filter(|m| m.info.has_video()).map(|m| format!("media:{}", m.id)).collect();
    assert_eq!((ids.len(), moving.len(), moving.iter().all(|m| ids.contains(&m.as_str()))), (2, 2, true), "{r}");
    assert!(jobs.iter().all(|j| j["path"].as_str().is_some_and(|p| !p.is_empty())), "{r}");
}
/// What a preset names is named by whoever runs it: a program that is held to folders does not copy elsewhere, nor use a LUT from elsewhere, through a preset
/// of the person.
#[test]
fn a_preset_is_no_way_round() {
    let _home = pn_base::Home::new();
    let k = empty("b-ingest-held");
    let Some(c) = card(&k) else { return };
    let (mine, far) = (k.dir.join("mine"), k.dir.join("far"));
    [&mine, &far].into_iter().for_each(|d| std::fs::create_dir_all(d).unwrap());
    let lut = far.join("look.cube");
    std::fs::write(&lut, CUBE).unwrap();
    k.ok("media_manage", json!({"op": "ingest_save", "name": "Far", "values": {"to": far}}));
    k.ok("media_manage", json!({"op": "ingest_save", "name": "Lut", "values": {"to": mine, "transform": {"mode": "lut", "lut": lut}}}));
    k.ok("media_manage", json!({"op": "ingest_save", "name": "Mine", "values": {"to": mine}}));
    k.app.limit_session("", &format!("{}\n{}", mine.display(), c.display())).unwrap();
    let agent = pn_commands::Ctx { actor: "agent:other", ..pn_commands::Ctx::none() };
    for n in ["Far", "Lut"] {
        let e = format!("{:#}", k.run_as(&agent, "media_manage", json!({"op": "ingest", "preset": n, "paths": [c]})).unwrap_err());
        assert!(e.contains("not allowed"), "{n}: {e}");
    }
    assert!(files(&far).len() == 1 && files(&mine).is_empty() && k.p().media.is_empty());
    k.run_as(&agent, "media_manage", json!({"op": "ingest", "preset": "Mine", "paths": [c]})).unwrap();
    assert_eq!(k.p().media.len(), 3);
}
