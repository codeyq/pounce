//! Packages that somebody else made say what they like: sizes, counts, links and repetitions are not believed. And what a version of a film has to have of the
//! film itself.
mod common;
use pn_dcp::dcp::{self, Package, Standard};
use pn_dcp::imf::{self, Coding, Colour};
use pn_dcp::{check, xml};
use std::path::{Path, PathBuf};
use std::time::Instant;

fn cinema(size: (u32, u32), rate: u32, standard: Standard) -> dcp::Settings {
    dcp::Settings {
        standard,
        title: "Film".into(),
        kind: "test".into(),
        rate,
        size,
        channels: 6,
        sample_rate: 48000,
        language: "en".into(),
        reels: vec![rate as i64],
        subtitles: vec![],
        font: None,
        markers: vec![],
        base: None,
        seed: [3; 16],
        issued: (2026, 12, 4, 6, 0, 0),
    }
}
fn master(rate: (u32, u32), frames: i64) -> imf::Settings {
    imf::Settings {
        coding: Coding::Jpeg2000,
        colour: Colour::Bt709,
        title: "Film".into(),
        kind: "test".into(),
        rate,
        size: (64, 48),
        frames,
        sample_rate: 48000,
        channels: 2,
        language: "en".into(),
        subtitles: vec![],
        base: None,
        timecode: 0,
        seed: [7; 16],
        issued: (2026, 12, 4, 6, 0, 0),
    }
}
fn small() -> Vec<u8> {
    let d = vec![2000i32; 64 * 48];
    let planes = (0..3).map(|_| pn_j2k::Plane { data: &d, dx: 1, dy: 1, bits: 12, signed: false }).collect();
    let s = pn_j2k::profile::imf((64, 48), 24.0, None).settings(64, 48, 24.0, None).unwrap();
    pn_j2k::encode(&pn_j2k::Picture { width: 64, height: 48, planes }, &s).unwrap()
}
fn write(dir: &Path, s: imf::Settings, drop: bool) {
    let mut p = imf::Package::create(dir, s.clone()).unwrap();
    p.drop_frame(drop);
    (0..s.frames).for_each(|_| p.picture(&small()).unwrap());
    p.sound(&common::sound(2000, 2)).unwrap();
    p.finish().unwrap();
}
fn named(dir: &Path, begins: &str) -> PathBuf {
    std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).find(|p| p.file_name().unwrap().to_string_lossy().starts_with(begins)).unwrap()
}
/// A link in the package that leads out of it, also by a folder, is a path that leaves it.
#[test]
fn links_do_not_lead_out() {
    let dir = common::scratch("m29-links");
    let (p, secret) = (dir.join("p"), dir.join("secret"));
    std::fs::create_dir_all(p.join("in")).unwrap();
    std::fs::create_dir_all(&secret).unwrap();
    std::fs::write(secret.join("a.xml"), "abc").unwrap();
    std::fs::write(p.join("in/b.xml"), "abc").unwrap();
    std::os::unix::fs::symlink(secret.join("a.xml"), p.join("a.xml")).unwrap();
    std::os::unix::fs::symlink(&secret, p.join("folder")).unwrap();
    for (path, says) in [("a.xml", "leaves"), ("folder/a.xml", "leaves"), ("in/../../secret/a.xml", "leaves"), ("/etc/hosts", "leaves"), ("", "leaves"), ("c.xml", "not there"), ("in", "not there")] {
        let e = check::inside(&p, path).unwrap_err();
        assert!(e.contains(says) && check::document(&p, path).is_err(), "{path}: {e}");
    }
    assert!(check::inside(&p, "in/b.xml").is_ok() && check::inside(&p, "./in/b.xml").is_ok());
    common::clean(&dir);
}
/// A document of millions of elements, and a packing list that names one file again and again.
#[test]
fn documents_have_an_end() {
    let e = xml::parse(&format!("<a>{}</a>", "<b/>".repeat(1 << 21))).unwrap_err();
    assert!(e.contains("more than"), "{e}");
    let dir = common::scratch("m29-again");
    let id = |n: u32| format!("urn:uuid:11111111-1111-4111-8111-{n:012x}");
    std::fs::write(dir.join("large.bin"), vec![7u8; 20 << 20]).unwrap();
    let asset = |id: String, path: &str| format!("<Asset><Id>{id}</Id><ChunkList><Chunk><Path>{path}</Path></Chunk></ChunkList></Asset>");
    let all: String = (1..3000).map(|n| asset(id(n), "large.bin")).collect();
    std::fs::write(dir.join("ASSETMAP.xml"), format!("<AssetMap><AssetList>{}{all}</AssetList></AssetMap>", asset(id(0), "pkl.xml"))).unwrap();
    let all: String = (1..3000).map(|n| format!("<Asset><Id>{}</Id><Hash>AAAAAAAAAAAAAAAAAAAAAAAAAAA=</Hash><Size>{}</Size></Asset>", id(n), 20 << 20)).collect();
    std::fs::write(dir.join("pkl.xml"), format!("<PackingList><Id>{}</Id><AssetList>{all}</AssetList></PackingList>", id(0))).unwrap();
    let t = Instant::now();
    let v = check::package(&dir, false);
    // (60 GB to read, were it read every time)
    assert!(v.len() == 2999 && t.elapsed().as_secs() < 10, "{} findings in {:?}", v.len(), t.elapsed());
    common::clean(&dir);
}
/// A composition that repeats a frame for ever is not one that a film is made of.
#[test]
fn nothing_is_repeated_for_ever() {
    let dir = common::scratch("m29-repeats");
    let m = dir.join("m.imf");
    write(&m, master((24, 1), 2), false);
    assert_eq!(imf::contents(&m).unwrap().pictures.len(), 1);
    let f = named(&m, "CPL_");
    let text = std::fs::read_to_string(&f).unwrap();
    for many in ["4000000000", "9223372036854775807"] {
        std::fs::write(&f, text.replace("<RepeatCount>1<", &format!("<RepeatCount>{many}<"))).unwrap();
        let e = imf::contents(&m).unwrap_err().to_string();
        assert!(e.contains("times") && imf::frames(&m).unwrap() > 1 << 30, "{e}");
    }
    common::clean(&dir);
}
/// Drop frame: the composition and its track files begin where they were told, and what is made of the master begins there too.
#[test]
fn a_master_counts_in_drop_frame() {
    let dir = common::scratch("m29-drop");
    for (rate, n, drop, want) in [((30000u32, 1001u32), 107_892i64, true, "01:00:00;00"), ((30000, 1001), 107_892, false, "00:59:56:12"), ((24, 1), 86_400, true, "01:00:00:00")] {
        let m = dir.join(format!("{n}-{drop}.imf"));
        write(&m, imf::Settings { timecode: n, ..master(rate, 5) }, drop);
        let cpl = std::fs::read_to_string(named(&m, "CPL_")).unwrap();
        assert!(cpl.contains(&format!("<TimecodeStartAddress>{want}<")), "{want}: {cpl}");
        let c = imf::contents(&m).unwrap();
        assert_eq!((c.timecode, c.drop_frame), (n, want.contains(';')));
    }
    common::clean(&dir);
}
/// What keeps a package from being a version of another one is said: the rate, the standard and the container of a DCP; the rate, the coding and the size of a
/// master. One that is like its base is made.
#[test]
fn a_version_is_like_its_base() {
    let dir = common::scratch("m29-base");
    let flat = common::frames(1998, 1080, 1);
    let base = dir.join("base.dcp");
    let mut p = Package::create(&base, cinema((1998, 1080), 24, Standard::Smpte)).unwrap();
    (0..24).for_each(|_| p.picture(&flat[0]).unwrap());
    p.finish().unwrap();
    let mut k = 0;
    let mut no = |s: dcp::Settings, words: &str| {
        k += 1;
        match Package::create(&dir.join(format!("{k}.dcp")), dcp::Settings { base: Some(base.clone()), ..s }) {
            Ok(p) => {
                p.abandon();
                assert!(words.is_empty(), "made, and not: {words}");
            }
            Err(e) => assert!(!words.is_empty() && e.to_string().contains(words), "{words}: {e}"),
        }
    };
    no(cinema((1998, 1080), 24, Standard::Smpte), "");
    no(cinema((1998, 1080), 25, Standard::Smpte), "24 frames a second, this one 25");
    no(cinema((2048, 858), 24, Standard::Smpte), "1998 × 1080");
    no(cinema((1998, 1080), 24, Standard::Interop), "is of SMPTE");
    let base = dir.join("base.imf");
    write(&base, master((24, 1), 2), false);
    let mut no = |s: imf::Settings, words: &str| {
        let s = imf::Settings { base: Some(base.clone()), ..s };
        assert_eq!(s.of_base().unwrap().is_none(), words.is_empty(), "{words}");
        k += 1;
        match imf::Package::create(&dir.join(format!("{k}.imf")), s) {
            Ok(p) => p.abandon(),
            Err(e) => assert!(!words.is_empty() && e.to_string().contains(words), "{words}: {e}"),
        }
    };
    no(master((24, 1), 2), "");
    no(master((25, 1), 2), "25: a supplemental");
    no(imf::Settings { size: (128, 96), ..master((24, 1), 2) }, "64 × 48");
    no(imf::Settings { coding: Coding::ProRes(*b"apch"), ..master((24, 1), 2) }, "JPEG 2000");
    common::clean(&dir);
}
/// What a process left that ended in the middle: said to be unfinished, and cleared away by the next package of that name; what somebody else put there stays, and
/// so does what is being written.
#[test]
fn what_ended_in_the_middle_is_cleared_away() {
    let dir = common::scratch("m29-middle");
    let m = dir.join("m.imf");
    let mut p = imf::Package::create(&m, master((24, 1), 2)).unwrap();
    p.picture(&small()).unwrap();
    assert!(check::package(&m, false).join(" ").contains("not finished"));
    // (by the same process: it is being written)
    let e = imf::Package::create(&m, master((24, 1), 2)).map(|_| ()).unwrap_err().to_string();
    assert!(e.contains("is not empty"), "{e}");
    std::mem::forget(p);
    // (its process is gone: one that has ended)
    let mut gone = std::process::Command::new("true").spawn().unwrap();
    gone.wait().unwrap();
    // (of another Mac, whose processes have other numbers: it may be writing)
    let me = std::fs::read_to_string(m.join(".unfinished")).unwrap();
    let (mac, rest) = me.split_once('-').unwrap();
    let ended = format!("{}-{}", rest.split_once('-').unwrap().0, gone.id());
    for other in [format!("{:08x}-{ended}", !u32::from_str_radix(mac, 16).unwrap()), gone.id().to_string()] {
        std::fs::write(m.join(".unfinished"), other).unwrap();
        assert!(imf::Package::create(&m, master((24, 1), 2)).map(|_| ()).unwrap_err().to_string().contains("is not empty"));
        assert!(std::fs::read_dir(&m).unwrap().count() > 1);
    }
    std::fs::write(m.join(".unfinished"), format!("{mac}-{ended}")).unwrap();
    std::fs::write(m.join("letter.txt"), "of somebody").unwrap();
    assert!(imf::Package::create(&m, master((24, 1), 2)).map(|_| ()).unwrap_err().to_string().contains("is not empty"));
    let left: Vec<_> = std::fs::read_dir(&m).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(left, ["letter.txt"]);
    std::fs::remove_file(m.join("letter.txt")).unwrap();
    write(&m, imf::Settings { seed: [8; 16], ..master((24, 1), 2) }, false);
    assert_eq!(check::package(&m, false), Vec::<String>::new());
    common::clean(&dir);
}
