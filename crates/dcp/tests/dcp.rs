//! Packages for cinemas, written here and read back: by Pounce's own check, by the schemas of SMPTE and Interop (xmllint), by libdcp's
//! verifier (DCP-o-matic's, run as a program) and by ClairMeta (with asdcplib's programs). Each validator of others is skipped, and said,
//! where it is not set up (see target/scratch/dcp/dl).
mod common;
use pn_dcp::dcp::{Package, Settings, Standard};
use pn_dcp::subtitle::Cue;
use std::path::Path;

fn settings(standard: Standard, size: (u32, u32), reels: Vec<i64>, font: Option<Vec<u8>>) -> Settings {
    Settings {
        standard,
        title: "Pounce_TST_F_EN-XX_51_2K_20261203_POU_SMPTE_OV".into(),
        kind: "test".into(),
        rate: 24,
        size,
        channels: 6,
        sample_rate: 48000,
        language: "en".into(),
        reels,
        subtitles: if font.is_some() {
            vec![
                Cue::plain(4 * 24 + 2, 4 * 24 + 20, "The first line\nand its second"),
                Cue::plain(4 * 24 + 24, 5 * 24 + 18, "Across two reels"),
            ]
        } else {
            vec![]
        },
        font,
        markers: vec![],
        base: None,
        seed: [11; 16],
        issued: (2026, 12, 3, 12, 0, 0),
    }
}
/// Writes a package of `frames` (cycled) and the sound of its length.
fn write(dir: &Path, s: Settings, frames: &[Vec<u8>]) -> Vec<pn_dcp::track::Asset> {
    let mut p = Package::create(dir, s.clone()).unwrap();
    let total = p.total();
    let per = (s.sample_rate / s.rate) as usize;
    let pcm = common::sound(per * total as usize, s.channels as usize);
    // (sound in pieces that are not frames, a little ahead of the pictures)
    let mut at = 0;
    for n in 0..total as usize {
        p.picture(&frames[n % frames.len()]).unwrap();
        let want = ((n + 2) * per * 3 * s.channels as usize).min(pcm.len());
        if want > at {
            p.sound(&pcm[at..want]).unwrap();
            at = want;
        }
    }
    p.sound(&pcm[at..]).unwrap();
    let w = p.finish().unwrap();
    assert!(w.notes.is_empty(), "{:?}", w.notes);
    w.files
}
fn own_check(dir: &Path, elsewhere: bool) {
    let found = pn_dcp::check::package(dir, elsewhere);
    assert!(found.is_empty(), "Pounce's check: {found:#?}");
}
fn schemas(dir: &Path, smpte: bool) {
    let docs: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).collect();
    let pick =
        |prefix: &str| docs.iter().filter(|p| p.file_name().unwrap().to_string_lossy().starts_with(prefix)).cloned().collect::<Vec<_>>();
    let set: [(&str, &str); 3] = if smpte {
        [("cpl_", "SMPTE-429-16-2014-CPL-Metadata.xsd"), ("pkl_", "SMPTE-429-8-2006-PKL.xsd"), ("ASSETMAP", "SMPTE-429-9-2007-AM.xsd")]
    } else {
        [("cpl_", "PROTO-ASDCP-CPL-20040511.xsd"), ("pkl_", "PROTO-ASDCP-PKL-20040311.xsd"), ("ASSETMAP", "PROTO-ASDCP-AM-20040311.xsd")]
    };
    for (prefix, xsd) in set {
        for d in pick(prefix) {
            match common::schema_valid(&d, xsd) {
                None => return pn_base_missing("the schemas of ClairMeta (target/scratch/dcp/dl)"),
                Some(r) => r.unwrap_or_else(|e| panic!("{} against {xsd}: {e}", d.display())),
            }
        }
    }
    if !smpte {
        for d in pick("sub_") {
            common::schema_valid(&d, "DCSubtitle.xsd").unwrap().unwrap_or_else(|e| panic!("{}: {e}", d.display()));
        }
    }
}
fn pn_base_missing(what: &str) {
    eprintln!("SKIPPED: {what} is not set up");
}
/// The XML of the timed text track files (ST 429-5: clip wrapped in the body) against ST 428-7:2014's schema.
fn subtitles_valid(dir: &Path) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if !p.file_name().unwrap().to_string_lossy().starts_with("sub_") || p.extension().is_some_and(|x| x != "mxf") {
            continue;
        }
        let b = std::fs::read(&p).unwrap();
        let at = b.windows(16).position(|w| w == pn_dcp::track::TIMED_TEXT_ELEMENT).expect("the element of the XML");
        assert_eq!(b[at + 16], 0x87, "a length of eight bytes");
        let len = u64::from_be_bytes([0, b[at + 17], b[at + 18], b[at + 19], b[at + 20], b[at + 21], b[at + 22], b[at + 23]]) as usize;
        let xml = &b[at + 24..at + 24 + len];
        let x = p.with_extension("xml.check");
        std::fs::write(&x, xml).unwrap();
        match common::schema_valid(&x, "DCDMSubtitle-2014.xsd") {
            None => pn_base_missing("the schemas of ClairMeta"),
            Some(r) => r.unwrap_or_else(|e| panic!("{}: {e}", p.display())),
        }
        std::fs::remove_file(&x).unwrap();
        // the font follows in a generic stream partition of its own
        let font = common::font().unwrap();
        assert!(b.windows(64).any(|w| w == &font[..64]), "the font is in the file");
    }
}

/// The labels that ST 429-4 asks of a picture track file: the coding of the profile (Table 3), X'Y'Z' laid out as D8h, D9h, DAh of 12 bits
/// (7.5.1), the frame-wrapped container (Table 2); OP-Atom (ST 429-3 7).
fn labels_of_cinema(p: &Path, coding: [u8; 16]) {
    let b = std::fs::read(p).unwrap();
    let has = |x: &[u8]| b.windows(x.len()).any(|w| w == x);
    assert!(has(&coding), "{}: the coding label of the profile", p.display());
    assert!(has(&[0xd8, 12, 0xd9, 12, 0xda, 12]), "{}: the layout of X'Y'Z'", p.display());
    assert!(has(&pn_mxf::j2k::CONTAINER_FRAME) && has(&pn_mxf::labels::OP_ATOM), "{}: frame wrapped, OP-Atom", p.display());
}
/// A SMPTE DCP of 2K flat in two reels, 5.1 sound and subtitles with their font: every validator at hand passes it.
#[test]
fn a_smpte_dcp_passes_the_validators() {
    let dir = common::scratch("smpte-2k");
    let frames = common::frames(1998, 1080, 3);
    let font = common::font();
    if font.is_none() {
        pn_base_missing("the font STIXTwoText.ttf of macOS (subtitles are left out)");
    }
    let mut s = settings(Standard::Smpte, (1998, 1080), vec![120, 48], font.clone());
    // a feature (RDD 52 asks for the markers of its end credits): each in its reel, in frames of that
    (s.kind, s.markers) = ("feature".into(), vec![("FFEC".into(), 96), ("FFMC".into(), 130)]);
    assert!(Settings { markers: vec![], ..s.clone() }.notes()[0].contains("FFEC and FFMC"));
    let assets = write(&dir, s, &frames);
    let cpl = std::fs::read_dir(&dir).unwrap().flatten().find(|e| e.file_name().to_string_lossy().starts_with("cpl_")).unwrap();
    let text = std::fs::read_to_string(cpl.path()).unwrap();
    let marks: Vec<&str> = text.lines().map(str::trim).filter(|l| l.starts_with("<Label>") || l.starts_with("<Offset>")).collect();
    assert_eq!(
        marks.join(""),
        "<Label>FFOC</Label><Offset>1</Offset><Label>FFEC</Label><Offset>96</Offset><Label>FFMC</Label><Offset>10</Offset><Label>LFOC</Label><Offset>47</Offset>"
    );
    assert_eq!(assets.iter().filter(|a| a.kind == pn_dcp::track::Kind::Picture).count(), 2, "a file of pictures a reel");
    own_check(&dir, false);
    schemas(&dir, true);
    if font.is_some() {
        subtitles_valid(&dir);
    }
    // the pictures and sound as Pounce's reader has them
    for a in &assets {
        let p = dir.join(&a.name);
        match a.kind {
            pn_dcp::track::Kind::Picture => {
                let c = pn_demux::open(&p).unwrap();
                let t = c.nth(pn_demux::Kind::Video, 0).unwrap();
                assert_eq!((t.codec.as_str(), t.samples.len() as i64), ("jpeg2000", a.duration));
                assert_eq!(&c.read_sample(t, &t.samples[0]).unwrap(), &frames[0]);
                labels_of_cinema(&p, pn_mxf::j2k::CODING_CINEMA_2K);
            }
            pn_dcp::track::Kind::Sound => {
                let c = pn_demux::open(&p).unwrap();
                let t = c.nth(pn_demux::Kind::Audio, 0).unwrap();
                let au = t.audio.as_ref().unwrap();
                assert_eq!((au.channels, au.sample_rate), (6, 48000.0), "{}", a.name);
            }
            _ => {}
        }
    }
    match common::verify(&dir, &[]) {
        None => pn_base_missing("libdcp's verifier"),
        Some((errors, _warnings, out)) => assert!(errors.is_empty(), "libdcp's verifier:\n{out}"),
    }
    match common::clair(&dir, None) {
        None => pn_base_missing("ClairMeta"),
        Some((ok, out)) => assert!(ok, "ClairMeta:\n{out}"),
    }
    common::clean(&dir);
}

/// 7.1 (ST 428-12 "7.1DS"): the rear surrounds are channels 11 and 12 of the file, as cinemas are wired, the four before them silent and
/// without labels; every validator at hand passes it. Interop: the same channels, no labels.
#[test]
fn a_7_1_dcp_passes_the_validators() {
    for (standard, ignore) in [(Standard::Smpte, &[][..]), (Standard::Interop, &["--ignore-bv21-smpte"][..])] {
        let smpte = standard == Standard::Smpte;
        let dir = common::scratch(if smpte { "smpte-71" } else { "interop-71" });
        let frames = common::frames(1998, 1080, 1);
        let mut s = settings(standard, (1998, 1080), vec![24], None);
        s.title = format!("Pounce_TST_F_EN-XX_71_2K_20261203_POU_{}_OV", if smpte { "SMPTE" } else { "IOP" });
        s.channels = 12;
        let assets = write(&dir, s, &frames);
        own_check(&dir, false);
        schemas(&dir, smpte);
        let sound = dir.join(&assets.iter().find(|a| a.kind == pn_dcp::track::Kind::Sound).unwrap().name);
        let c = pn_demux::open(&sound).unwrap();
        assert_eq!(c.nth(pn_demux::Kind::Audio, 0).unwrap().audio.as_ref().unwrap().channels, 12);
        let b = std::fs::read(&sound).unwrap();
        let said = |t: &str| {
            let w: Vec<u8> = t.encode_utf16().flat_map(u16::to_be_bytes).collect();
            b.windows(w.len()).any(|x| x == w)
        };
        for t in ["sg71", "chLss", "chRss", "chLrs", "chRrs"] {
            assert_eq!(said(t), smpte, "{t}");
        }
        if smpte {
            let cpl = std::fs::read_dir(&dir).unwrap().flatten().find(|e| e.file_name().to_string_lossy().starts_with("cpl_")).unwrap();
            let text = std::fs::read_to_string(cpl.path()).unwrap();
            assert!(text.contains(">71/L,R,C,LFE,Lss,Rss,-,-,-,-,Lrs,Rrs<"), "{text}");
        }
        match common::verify(&dir, ignore) {
            None => pn_base_missing("libdcp's verifier"),
            Some((errors, _, out)) => assert!(errors.is_empty(), "libdcp's verifier:\n{out}"),
        }
        match common::clair(&dir, None) {
            None => pn_base_missing("ClairMeta"),
            Some((ok, out)) => assert!(ok, "ClairMeta:\n{out}"),
        }
        common::clean(&dir);
    }
}

/// An Interop DCP of 2K scope: the documents of Interop (their schemas), MXF of the labels of MXF Interop, subtitles as a file beside their
/// font; libdcp's verifier (without its rule that a DCP be SMPTE, Bv2.1) and ClairMeta pass it.
#[test]
fn an_interop_dcp_passes_the_validators() {
    let dir = common::scratch("interop-2k");
    let frames = common::frames(2048, 858, 2);
    let mut s = settings(Standard::Interop, (2048, 858), vec![144], common::font());
    s.title = "Pounce_TST_F_EN-XX_51_2K_20261203_POU_IOP_OV".into();
    let assets = write(&dir, s, &frames);
    own_check(&dir, false);
    schemas(&dir, false);
    for a in assets.iter().filter(|a| a.name.ends_with(".mxf")) {
        let b = std::fs::read(dir.join(&a.name)).unwrap();
        assert!(b.windows(16).any(|w| w == pn_mxf::labels::OP_ATOM_INTEROP), "{}: OP-Atom of MXF Interop", a.name);
        assert!(!b.windows(16).any(|w| w == pn_mxf::labels::OP_ATOM), "{}: no OP-Atom of SMPTE", a.name);
    }
    assert!(dir.join("ASSETMAP").is_file() && dir.join("VOLINDEX").is_file());
    match common::verify(&dir, &["--ignore-bv21-smpte"]) {
        None => pn_base_missing("libdcp's verifier"),
        Some((errors, _, out)) => assert!(errors.is_empty(), "libdcp's verifier:\n{out}"),
    }
    match common::clair(&dir, None) {
        None => pn_base_missing("ClairMeta"),
        Some((ok, out)) => assert!(ok, "ClairMeta:\n{out}"),
    }
    common::clean(&dir);
}

/// A SMPTE DCP of 4K flat (the 4K profile: six levels, its POC, at most 24 frames of 1,302,083 bytes a second).
#[test]
fn a_4k_dcp_passes_the_validators() {
    let dir = common::scratch("smpte-4k");
    let frames = common::frames(3996, 2160, 1);
    let s = Settings {
        title: "Pounce_TST_F_EN-XX_51_4K_20261203_POU_SMPTE_OV".into(),
        ..settings(Standard::Smpte, (3996, 2160), vec![24], None)
    };
    let assets = write(&dir, s, &frames);
    for a in assets.iter().filter(|a| a.kind == pn_dcp::track::Kind::Picture) {
        labels_of_cinema(&dir.join(&a.name), pn_mxf::j2k::CODING_CINEMA_4K);
    }
    own_check(&dir, false);
    schemas(&dir, true);
    match common::verify(&dir, &[]) {
        None => pn_base_missing("libdcp's verifier"),
        Some((errors, _, out)) => assert!(errors.is_empty(), "libdcp's verifier:\n{out}"),
    }
    match common::clair(&dir, None) {
        None => pn_base_missing("ClairMeta"),
        Some((ok, out)) => assert!(ok, "ClairMeta:\n{out}"),
    }
    common::clean(&dir);
}

/// A supplemental package (a version file): its own sound and subtitles in another language, the reels and pictures of the package it
/// supplements by reference. ClairMeta checks it with its base (-ov); libdcp's verifier alone, the pictures being elsewhere.
#[test]
fn a_supplemental_package_refers_to_its_base() {
    let ov = common::scratch("ov");
    let vf = common::scratch("vf");
    let frames = common::frames(1998, 1080, 2);
    write(&ov, settings(Standard::Smpte, (1998, 1080), vec![120, 48], None), &frames);
    let mut s = settings(Standard::Smpte, (1998, 1080), vec![1], common::font());
    s.title = "Pounce_TST_F_FR-XX_51_2K_20261203_POU_SMPTE_VF".into();
    s.language = "fr".into();
    s.base = Some(ov.clone());
    s.seed = [12; 16];
    let assets = write(&vf, s, &frames);
    assert!(assets.iter().all(|a| a.kind != pn_dcp::track::Kind::Picture), "no pictures of its own");
    assert_eq!(assets.iter().filter(|a| a.kind == pn_dcp::track::Kind::Sound).count(), 2, "the reels of the base: two");
    let base = pn_dcp::dcp::read(&ov).unwrap();
    let cpl = std::fs::read_dir(&vf).unwrap().flatten().find(|e| e.file_name().to_string_lossy().starts_with("cpl_")).unwrap().path();
    let text = std::fs::read_to_string(&cpl).unwrap();
    for r in &base {
        assert!(text.contains(&r.picture.0.urn()), "the pictures of the base by their id");
    }
    own_check(&vf, true);
    assert!(!pn_dcp::check::package(&vf, false).is_empty(), "without its base, the pictures are missing");
    schemas(&vf, true);
    match common::verify(&vf, &["--ignore-missing-assets"]) {
        None => pn_base_missing("libdcp's verifier"),
        Some((errors, _, out)) => assert!(errors.is_empty(), "libdcp's verifier:\n{out}"),
    }
    match common::clair(&vf, Some(&ov)) {
        None => pn_base_missing("ClairMeta"),
        Some((ok, out)) => assert!(ok, "ClairMeta:\n{out}"),
    }
    common::clean(&ov);
    common::clean(&vf);
}

/// What a DCP cannot be is said before anything is written.
#[test]
fn what_cannot_be_is_said() {
    let s = settings(Standard::Smpte, (1998, 1080), vec![24], None);
    let said = |s: Settings| s.problem().unwrap_or_default();
    assert!(said(Settings { size: (1920, 1080), ..s.clone() }).contains("1998 × 1080"));
    assert!(said(Settings { rate: 23, ..s.clone() }).contains("24, 25, 30, 48, 50 or 60"));
    assert!(said(Settings { size: (4096, 2160), rate: 48, ..s.clone() }).contains("4K plays 24, 25 or 30"));
    assert!(said(Settings { standard: Standard::Interop, rate: 60, ..s.clone() }).contains("Interop"));
    assert!(said(Settings { channels: 2, ..s.clone() }).contains("5.1"));
    assert!(said(Settings { channels: 0, ..s.clone() }).contains("sound in every reel"));
    assert!(said(Settings { subtitles: vec![Cue::plain(0, 30, "a")], ..s.clone() }).contains("font"));
    assert!(said(Settings { reels: vec![24, 0], ..s.clone() }).contains("every reel"));
    assert!(s.problem().is_none());
    let dir = common::scratch("refused");
    std::fs::write(dir.join("x"), b"x").unwrap();
    assert!(Package::create(&dir, s).err().unwrap().to_string().contains("not empty"));
    common::clean(&dir);
}

/// Subtitles of one reel of two: the other reel has no subtitle asset (ST 429-2 9.8), and the package says that RDD 52 asks for one.
#[test]
fn a_reel_without_subtitles_is_said() {
    let Some(font) = common::font() else { return pn_base_missing("the font STIXTwoText.ttf of macOS") };
    let dir = common::scratch("one-reel-of-subtitles");
    let frames = common::frames(1998, 1080, 1);
    let s = Settings { reels: vec![144, 24], ..settings(Standard::Smpte, (1998, 1080), vec![1], Some(font)) };
    let mut p = Package::create(&dir, s).unwrap();
    for _ in 0..168 {
        p.picture(&frames[0]).unwrap();
    }
    let w = p.finish().unwrap();
    assert_eq!(w.files.iter().filter(|a| a.kind == pn_dcp::track::Kind::Subtitle).count(), 1);
    assert!(w.notes.iter().any(|n| n.contains("reel 2 has no subtitles") && n.contains("RDD 52")), "{:?}", w.notes);
    own_check(&dir, false);
    common::clean(&dir);
}

/// Pounce's own check finds what is wrong in a package: a byte of a track file changed (its SHA-1), the id in an MXF's file package that is
/// not the asset map's, a file that is not there, an id of a playlist that is there twice. The sound of SMPTE says its channel assignment
/// (ST 429-2 A.3.2), that of Interop none.
#[test]
fn pounces_check_finds_what_is_wrong() {
    let dir = common::scratch("broken");
    let frames = common::frames(1998, 1080, 1);
    let assets = write(&dir, settings(Standard::Smpte, (1998, 1080), vec![24], None), &frames);
    let file = |k: pn_dcp::track::Kind| dir.join(&assets.iter().find(|a| a.kind == k).unwrap().name);
    let (pic, snd) = (file(pn_dcp::track::Kind::Picture), file(pn_dcp::track::Kind::Sound));
    let sound = std::fs::read(&snd).unwrap();
    assert!(sound.windows(16).any(|w| w == pn_dcp::track::MCA_ASSIGNMENT), "the channel assignment of the labels of channels");
    let found = |what: &str| pn_dcp::check::package(&dir, false).iter().any(|f| f.contains(what));
    assert!(pn_dcp::check::package(&dir, false).is_empty());
    let keep = std::fs::read(&pic).unwrap();
    // a byte of the essence
    let mut b = keep.clone();
    let n = b.len() - 100;
    b[n] ^= 1;
    std::fs::write(&pic, &b).unwrap();
    assert!(found("its SHA-1 is"), "{:?}", pn_dcp::check::package(&dir, false));
    // the material number of the file package
    let mut b = keep.clone();
    let at = b.windows(4).position(|w| w == [0x27, 0x01, 0x00, 0x20]).unwrap() + 4 + 20;
    b[at] ^= 0x55;
    std::fs::write(&pic, &b).unwrap();
    assert!(found("its file package says"), "{:?}", pn_dcp::check::package(&dir, false));
    std::fs::write(&pic, &keep).unwrap();
    // a file that is not there
    std::fs::rename(&snd, dir.join("aside")).unwrap();
    assert!(found("is not there"), "{:?}", pn_dcp::check::package(&dir, false));
    std::fs::rename(dir.join("aside"), &snd).unwrap();
    // the id of a reel as that of its markers
    let cpl = std::fs::read_dir(&dir).unwrap().flatten().find(|e| e.file_name().to_string_lossy().starts_with("cpl_")).unwrap().path();
    let text = std::fs::read_to_string(&cpl).unwrap();
    let doc = pn_dcp::xml::parse(&text).unwrap();
    let mut all = vec![];
    doc.walk(&mut all);
    let reel = all.iter().find(|e| e.name == "Reel").unwrap().text_of("Id");
    let markers = all.iter().find(|e| e.name == "MainMarkers").unwrap().text_of("Id");
    std::fs::write(&cpl, text.replace(&markers, &reel)).unwrap();
    assert!(found("twice"), "{:?}", pn_dcp::check::package(&dir, false));
    common::clean(&dir);
    // Interop: no channel assignment
    let dir = common::scratch("interop-sound");
    let assets = write(&dir, settings(Standard::Interop, (1998, 1080), vec![24], None), &frames);
    let b = std::fs::read(dir.join(&assets.iter().find(|a| a.kind == pn_dcp::track::Kind::Sound).unwrap().name)).unwrap();
    assert!(!b.windows(16).any(|w| w == pn_dcp::track::MCA_ASSIGNMENT));
    common::clean(&dir);
}

/// A package that is given up leaves nothing of its own, and everything that was not its own: a folder that it made goes; a folder with a
/// file that somebody put there meanwhile stays, with that file.
#[test]
fn an_abandoned_package_takes_only_its_own() {
    let frames = common::frames(1998, 1080, 1);
    let root = common::scratch("abandoned");
    for (name, standard) in [("smpte", Standard::Smpte), ("interop", Standard::Interop)] {
        for other in [false, true] {
            let dir = root.join(format!("{name}-{other}.dcp"));
            let mut p = Package::create(&dir, settings(standard, (1998, 1080), vec![144, 24], common::font())).unwrap();
            for _ in 0..150 {
                p.picture(&frames[0]).unwrap();
            }
            p.sound(&common::sound(2000 * 150, 6)).unwrap();
            assert!(std::fs::read_dir(&dir).unwrap().count() >= 3, "files of the package");
            if other {
                std::fs::write(dir.join("a letter.txt"), b"of somebody").unwrap();
            }
            // (it fails where frames are missing: the subtitles and documents are not written; then it is given up)
            assert!(p.finish().is_err());
            p.abandon();
            if other {
                let left: Vec<String> =
                    std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
                assert_eq!(left, ["a letter.txt"], "{name}: what somebody else put there stays, alone");
            } else {
                assert!(!dir.exists(), "{name}: nothing is left");
            }
        }
    }
    // a whole one, given up all the same
    let dir = root.join("whole.dcp");
    let mut p = Package::create(&dir, settings(Standard::Interop, (1998, 1080), vec![144], common::font())).unwrap();
    for _ in 0..144 {
        p.picture(&frames[0]).unwrap();
    }
    p.finish().unwrap();
    p.abandon();
    assert!(!dir.exists(), "nothing is left");
    common::clean(&root);
}

/// A check of a film takes as long as its digests do: it says how far it is, up to all of it, and ends when it is told to.
#[test]
fn a_check_says_how_far_it_is_and_can_be_stopped() {
    let dir = common::scratch("watched");
    write(&dir, settings(Standard::Smpte, (1998, 1080), vec![24], None), &common::frames(1998, 1080, 1));
    let mut seen = vec![];
    let said = pn_dcp::check::watched(&dir, false, &mut |done, all| {
        seen.push((done, all));
        true
    });
    let bytes: u64 = std::fs::read_dir(&dir).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|x| x == "mxf")).map(|f| f.metadata().unwrap().len()).sum();
    assert!(said.is_empty() && seen.len() > 1 && seen.windows(2).all(|w| w[0].0 <= w[1].0), "{said:?} {seen:?}");
    let (done, all) = *seen.last().unwrap();
    assert!(done >= bytes && done <= all && all < bytes * 2, "{done} of {all}, the track files have {bytes}");
    let mut n = 0;
    let said = pn_dcp::check::watched(&dir, false, &mut |_, _| {
        n += 1;
        false
    });
    assert!(said.iter().any(|s| s.contains("cancelled")), "{said:?}");
    assert!(n <= 4, "one look for each file at the most: {n}");
    common::clean(&dir);
}

/// A package whose subtitles are in a font of CFF outlines (ST 428-7: OpenType, of TrueType or CFF outlines) of more than 10 MB: the font in the
/// timed text track file is the part that the DCP made of it, byte for byte, an OpenType font of CFF outlines that has every letter of the
/// subtitles and is not larger than 10 MB; Pounce's own check and the validators at hand pass the package.
#[test]
fn a_package_carries_a_font_of_cff_outlines() {
    let Ok(big) = std::fs::read("/System/Library/Fonts/Hiragino Sans GB.ttc") else { return pn_base_missing("the font Hiragino Sans GB of macOS") };
    let words = ["字幕的第一行\nand its second", "跨越两卷"];
    let used: std::collections::BTreeSet<char> = words.concat().chars().collect();
    let font = pn_dcp::font::file(&pn_dcp::font::read(&big).unwrap(), &used).unwrap();
    assert!(&font[..4] == b"OTTO" && font.len() <= pn_dcp::font::LARGEST, "{}", font.len());
    let dir = common::scratch("cff-font");
    let frames = common::frames(1998, 1080, 1);
    let mut s = settings(Standard::Smpte, (1998, 1080), vec![120, 48], Some(font.clone()));
    s.subtitles = vec![Cue::plain(4 * 24 + 2, 4 * 24 + 20, words[0]), Cue::plain(4 * 24 + 24, 5 * 24 + 18, words[1])];
    write(&dir, s, &frames);
    own_check(&dir, false);
    schemas(&dir, true);
    let mut found = 0;
    for e in std::fs::read_dir(&dir).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("sub_")) {
        let b = std::fs::read(e.path()).unwrap();
        let at = b.windows(64).position(|w| w == &font[..64]).expect("the font is in the file");
        let inside = &b[at..at + font.len()];
        assert!(inside == &font[..], "the font as it was made");
        let t = pn_dcp::font::read(inside).unwrap();
        assert!(pn_dcp::font::missing(&t, &used).is_empty() && pn_dcp::font::refused(&t).is_none());
        if let Some(d) = std::env::var_os("DCP_FONT_KEEP") {
            std::fs::write(std::path::Path::new(&d).join("cff-font.otf"), inside).unwrap();
        }
        found += 1
    }
    assert_eq!(found, 2, "a timed text track file a reel");
    match common::verify(&dir, &[]) {
        None => pn_base_missing("libdcp's verifier"),
        Some((errors, _, out)) => assert!(errors.is_empty(), "libdcp's verifier:\n{out}"),
    }
    common::clean(&dir);
}
