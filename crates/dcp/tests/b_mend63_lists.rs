//! b-mend63, `out-imf` ("CPL/OPL, supplemental, validation"): output profile lists as ST 2067-100:2014 has them, the ids of lists and what a packing list leaves out (ST 2067-2:2020 7.3.1,
//! 8.3). One place of a package is wrong, everything else is made to fit.
mod common;
use pn_dcp::imf::*;
use pn_dcp::subtitle::Cue;
use pn_dcp::{base64, check, sha1};
use std::path::{Path, PathBuf};

const W: u32 = 640;
const H: u32 = 360;
fn make(dir: &Path) {
    let set = Settings {
        coding: Coding::Jpeg2000,
        colour: Colour::Bt709,
        title: "A master".into(),
        kind: "feature".into(),
        rate: (24, 1),
        size: (W, H),
        frames: 24,
        sample_rate: 48000,
        channels: 2,
        language: "en".into(),
        subtitles: vec![Cue::plain(2, 12, "First line")],
        base: None,
        timecode: 86400,
        seed: [6; 16],
        issued: (2026, 12, 6, 10, 0, 0),
    };
    let s = pn_j2k::profile::imf((W, H), 24.0, None).settings(W, H, 24.0, None).unwrap();
    let d: Vec<i32> = (0..(W * H) as i32).map(|i| i % 4096).collect();
    let pic = pn_j2k::Picture { width: W, height: H, planes: (0..3).map(|_| pn_j2k::Plane { data: &d, dx: 1, dy: 1, bits: 12, signed: false }).collect() };
    let frame = pn_j2k::encode(&pic, &s).unwrap();
    let mut p = Package::create(dir, set).unwrap();
    for _ in 0..24 {
        if p.wants_pictures() {
            p.picture(&frame).unwrap();
        }
        p.sound(&common::sound(1920, 2)).unwrap();
    }
    p.finish().unwrap();
}
fn file(dir: &Path, begins: &str) -> PathBuf {
    std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).find(|p| p.file_name().unwrap().to_string_lossy().starts_with(begins)).unwrap()
}
fn text(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap()
}
fn between<'a>(s: &'a str, a: &str, b: &str) -> &'a str {
    s.split(a).nth(1).unwrap().split(b).next().unwrap()
}
fn asset<'a>(pkl: &'a str, id: &str) -> &'a str {
    let at = pkl.find(&format!("<Id>{id}</Id>")).unwrap_or_else(|| panic!("{id} in {pkl}"));
    &pkl[pkl[..at].rfind("<Asset>").unwrap()..at + pkl[at..].find("</Asset>").unwrap() + "</Asset>".len()]
}
/// The lengths that the asset map has are those of the files.
fn lengths(dir: &Path) {
    let map = dir.join("ASSETMAP.xml");
    let mut t = text(&map);
    for c in text(&map).split("<Chunk>").skip(1).filter(|c| c.contains("<Length>")) {
        let was = format!("<Chunk>{}", c.split("</Chunk>").next().unwrap());
        let n = std::fs::metadata(dir.join(between(c, "<Path>", "<"))).unwrap().len();
        t = t.replace(&was, &was.replace(&format!("<Length>{}<", between(c, "<Length>", "<")), &format!("<Length>{n}<")))
    }
    std::fs::write(map, t).unwrap()
}
/// Another text for the output profile list, and the packing list says so.
fn rewrite(dir: &Path, new: &str) {
    let p = file(dir, "OPL_");
    let was = text(&p);
    std::fs::write(&p, new).unwrap();
    let pkl = file(dir, "PKL_");
    let t = text(&pkl);
    let a = asset(&t, between(&was, "<Id>", "<"));
    let now = a.replace(between(a, "<Hash>", "<"), &base64(&sha1::sha1(new.as_bytes()))).replace(&format!("<Size>{}<", was.len()), &format!("<Size>{}<", new.len()));
    std::fs::write(&pkl, t.replace(a, &now)).unwrap();
    lengths(dir)
}
fn said(dir: &Path) -> Vec<String> {
    let mut v = check::package(dir, false);
    v.sort();
    v
}
#[test]
fn output_profiles_are_what_their_standard_says() {
    let root = common::scratch("b63-opl");
    let dir = root.join("m.imf");
    make(&dir);
    let (opl, cpl) = (text(&file(&dir, "OPL_")), text(&file(&dir, "CPL_")));
    let track = between(&cpl, "<TrackId>", "<").trim_start_matches("urn:uuid:").to_string();
    let alias = |h: &str| format!(r#"<AliasList><Alias handle="{h}">Main</Alias></AliasList>"#);
    let aliases = |now: &str| ["<AliasList></AliasList>", "<AliasList/>"].iter().fold(opl.clone(), |t, e| t.replace(e, now));
    let one = format!("<Macro {}</Macro>", between(&opl, "<Macro ", "</Macro>"));
    let macros = |add: &str| opl.replace("</MacroList>", &format!("{add}</MacroList>"));
    let mut bad = vec![];
    for (what, new, want) in [
        ("nothing", opl.clone(), &[][..]),
        ("a virtual track of the composition has a name", aliases(&alias(&format!("cpl/virtual-tracks/{track}"))), &[]),
        ("a virtual track of no composition", aliases(&alias("cpl/virtual-tracks/11111111-2222-4333-8444-555555555555")), &["is the handle of nothing that is there"]),
        ("the output of no macro", aliases(&alias("macros/none/outputs/images")), &["is the handle of nothing that is there"]),
        ("the output of a macro", aliases(&alias("macros/preset/outputs/images")), &[]),
        ("an alias twice", aliases(&format!("<AliasList>{0}{0}</AliasList>", r#"<Alias handle="cpl">Main</Alias>"#)), &["the alias 'Main' is there twice"]),
        ("no aliases", aliases(""), &["has no AliasList"]),
        ("a preset and another", macros(&one.replace(">preset<", ">other<")), &["a preset beside other macros"]),
        ("two of a name", macros(&one), &["two macros that are called 'preset'", "a preset beside other macros"]),
        ("a name that is none", opl.replace("<Name>preset<", "<Name>1 x<"), &["'1 x' is no name of a macro"]),
        ("no macro", opl.replace(&opl[opl.find("<Macro ").unwrap()..opl.find("</MacroList>").unwrap()], ""), &["has no MacroList"]),
        ("a date that is none", opl.replace(between(&opl, "<IssueDate>", "<"), "yesterday"), &["IssueDate is 'yesterday'"]),
        ("another namespace", opl.replace("schemas/2067-100/2014", "schemas/2067-100/1999"), &["its namespace is"]),
        ("no composition", opl.replace(between(&opl, "<CompositionPlaylistId>", "<"), "none"), &["is of the composition none", "CompositionPlaylistId is 'none'"]),
    ] {
        assert!(what == "nothing" || new != opl, "{what}: nothing was changed in {opl}");
        rewrite(&dir, &new);
        let v = said(&dir);
        if v.len() != want.len() || !want.iter().all(|w| v.iter().any(|s| s.contains(w) && s.contains("output profile list"))) {
            bad.push(format!("{what}: {v:?}"))
        }
        rewrite(&dir, &opl)
    }
    common::clean(&root);
    assert!(bad.is_empty(), "{bad:#?}")
}
/// What the packing list leaves out, whatever it is, or calls something else; and what may be elsewhere.
#[test]
fn what_a_packing_list_leaves_out_is_said() {
    let root = common::scratch("b63-pkl");
    let dir = root.join("m.imf");
    make(&dir);
    let (pkl, cpl) = (file(&dir, "PKL_"), text(&file(&dir, "CPL_")));
    let whole = text(&pkl);
    let mut ids: Vec<(String, String)> = cpl.split("<TrackFileId>").skip(1).map(|t| t.split('<').next().unwrap().to_string()).map(|i| (i, "is in the asset map, not in the packing list".into())).collect();
    ids.dedup();
    assert!(ids.len() >= 3, "pictures, sound and subtitles: {ids:?}");
    ids.push((between(&text(&file(&dir, "OPL_")), "<Id>", "<").into(), "the output profile list".into()));
    ids.push((between(&cpl, "<Id>", "<").into(), "the playlist".into()));
    for (id, want) in &ids {
        let now = whole.replace(asset(&whole, id), "");
        std::fs::write(&pkl, &now).unwrap();
        lengths(&dir);
        let v = said(&dir);
        assert!(v.len() == 1 && v[0].contains(want.as_str()) && v[0].contains(id.trim_start_matches("urn:uuid:")), "{id}: {v:?}");
    }
    let a = asset(&whole, &ids[ids.len() - 2].0);
    std::fs::write(&pkl, whole.replace(a, &a.replace("<Type>text/xml<", "<Type>application/xml<"))).unwrap();
    lengths(&dir);
    assert!(said(&dir).iter().any(|s| s.contains("application/xml")), "an output profile list is text/xml: {:?}", said(&dir));
    std::fs::write(&pkl, &whole).unwrap();
    lengths(&dir);
    assert_eq!(said(&dir), Vec::<String>::new());
    // a supplement: its profile may be of a composition of what it supplements
    let opl = text(&file(&dir, "OPL_"));
    rewrite(&dir, &opl.replace(between(&opl, "<CompositionPlaylistId>", "<"), "urn:uuid:11111111-2222-4333-8444-555555555555"));
    assert_eq!((check::package(&dir, true), said(&dir).len()), (vec![], 1));
    common::clean(&root)
}
/// Packages of others (of Photon's tests, Apache 2.0, not in this repository): nothing is said of their output profile lists, nor of the ids of their lists.
#[test]
fn profiles_of_others_are_right() {
    let root = common::root().join("dcp/dl/photon-src/src/test/resources/TestIMP");
    if !root.is_dir() {
        return eprintln!("SKIPPED: no packages of others");
    }
    for d in ["HT/IMP", "ISXD/CompleteIMP", "ADM/ST2067-204_audio_track_file__compliant"] {
        let v = said(&root.join(d));
        assert!(!v.iter().any(|s| s.contains("output profile") || s.contains("says it is") || s.contains("not in the packing list")), "{d}: {v:#?}");
    }
    // one with macros that take what others made, and aliases
    let dir = common::scratch("b63-others");
    let of = root.join("OPL");
    let names = ["CPL_0eb3d1b9-b77b-4d3f-bbe5-7c69b15dca85.xml", "OPL_8cf83c32-4949-4f00-b081-01e12b18932f.xml"];
    let mut assets = String::new();
    for n in names {
        std::fs::copy(of.join(n), dir.join(n)).unwrap();
        assets += &format!("<Asset><Id>urn:uuid:{}</Id><ChunkList><Chunk><Path>{n}</Path></Chunk></ChunkList></Asset>", &n[4..40]);
    }
    std::fs::write(dir.join("ASSETMAP.xml"), format!("<AssetMap><AssetList>{assets}</AssetList></AssetMap>")).unwrap();
    let v = said(&dir);
    common::clean(&dir);
    let of_it: Vec<&String> = v.iter().filter(|s| s.contains("output profile")).collect();
    assert!(of_it.len() == 1 && of_it[0].contains("is not in the packing list"), "(there is none) {v:#?}")
}
