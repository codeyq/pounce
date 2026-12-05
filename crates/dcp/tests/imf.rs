//! Interoperable master packages, read and validated by programs of others where they are set up (each said when it is not): asdcplib's
//! `as-02-info` (track files), ffmpeg's reader of IMF (the composition, its pictures sample by sample), xmllint with the schemas of SMPTE.
mod common;
use pn_dcp::imf::{Coding, Colour, Package, Settings};
use pn_dcp::regxml::Descriptor;
use pn_dcp::subtitle::Cue;
use pn_dcp::xml::{self, Element};
use pn_dcp::{check, imf_check};
use std::path::{Path, PathBuf};
use std::process::Command;

const W: u32 = 640;
const H: u32 = 360;

fn settings(coding: Coding, rate: (u32, u32), frames: i64) -> Settings {
    Settings {
        coding,
        colour: Colour::Bt709,
        title: "A master & its title".into(),
        kind: "feature".into(),
        rate,
        size: (W, H),
        frames,
        sample_rate: 48000,
        channels: 2,
        language: "en".into(),
        subtitles: vec![Cue::plain(2, 12, "First line\nSecond <line>"), Cue::plain(14, 20, "Zweite")],
        base: None,
        timecode: 86400,
        seed: [5; 16],
        issued: (2026, 12, 3, 10, 0, 0),
    }
}
/// R'G'B' of 12 bits: frame k.
fn planes(k: usize) -> [Vec<i32>; 3] {
    [0, 1, 2].map(|c| {
        (0..(W * H) as usize)
            .map(|i| {
                let (x, y) = ((i % W as usize) as i32, (i / W as usize) as i32);
                (x * 6 + y * 3 + c * 700 + k as i32 * 131) % 4096
            })
            .collect()
    })
}
fn code(p: &[Vec<i32>; 3], fps: f64, rate: Option<f64>) -> Vec<u8> {
    let s = pn_j2k::profile::imf((W, H), fps, rate).settings(W, H, fps, rate).unwrap();
    let pic = pn_j2k::Picture {
        width: W,
        height: H,
        planes: p.iter().map(|d| pn_j2k::Plane { data: d, dx: 1, dy: 1, bits: 12, signed: false }).collect(),
    };
    pn_j2k::encode(&pic, &s).unwrap()
}
fn docs() -> Option<PathBuf> {
    let d = common::root().join("dcp/docs");
    d.join("st2067-3").is_dir().then_some(d)
}
/// The packages that other programs made: the test resources of Photon (Apache 2.0), not in this repository.
fn samples() -> Option<PathBuf> {
    let d = common::root().join("dcp/dl/photon-src/src/test/resources/TestIMP");
    d.is_dir().then_some(d)
}
fn as02() -> Option<PathBuf> {
    let p = common::clairmeta()?.1.join("as-02-unwrap");
    p.is_file().then_some(p)
}
fn ffmpeg() -> bool {
    Command::new("ffmpeg").arg("-version").output().is_ok_and(|o| o.status.success())
}
fn file(dir: &Path, begins: &str) -> PathBuf {
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.file_name().unwrap().to_string_lossy().starts_with(begins))
        .unwrap()
}
fn document(p: &Path) -> Element {
    xml::parse(&std::fs::read_to_string(p).unwrap()).unwrap()
}
/// xmllint with the schemas of ST 2067-2, -3, -21 and -100 and of ST 429-9, which import each other by their names.
fn schema_valid(doc: &Path, scratch: &Path) -> Option<Result<(), String>> {
    let (docs, x) = (docs()?, common::schemas()?);
    let of = |d: &str, n: &str| -> PathBuf {
        let mut v = vec![docs.join(d)];
        while let Some(p) = v.pop() {
            for e in std::fs::read_dir(&p).unwrap().flatten() {
                if e.path().is_dir() {
                    v.push(e.path());
                } else if e.file_name() == n {
                    return e.path();
                }
            }
        }
        panic!("no {n}")
    };
    // (the schema of the packing list that ST 2067-2 comes with has a space in its pattern of ids, which no id keeps to: Photon's copy has none)
    let photon = samples()?.join("../../../main/resources/org/smpte_ra/schemas");
    let all = [
        ("http://www.w3.org/2000/09/xmldsig#", x.join("xmldsig-core-schema.xsd")),
        ("http://www.smpte-ra.org/schemas/433/2008/dcmlTypes/", photon.join("st0433_2008/dcmlTypes/dcmlTypes.xsd")),
        ("http://www.smpte-ra.org/schemas/2067-3/2016", of("st2067-3", "st2067-3a-2020.xsd")),
        ("http://www.smpte-ra.org/ns/2067-2/2020", of("st2067-2", "st2067-2a-2020.xsd")),
        ("http://www.smpte-ra.org/schemas/2067-2/2016/PKL", photon.join("st2067_2_2016/PKL/packingList_schema.xsd")),
        ("http://www.smpte-ra.org/schemas/2067-100/2014", of("st2067-100", "st2067-100a-2014.xsd")),
        ("http://www.smpte-ra.org/schemas/429-9/2007/AM", x.join("SMPTE-429-9-2007-AM.xsd")),
    ];
    let mut s = String::from("<xs:schema xmlns:xs=\"http://www.w3.org/2001/XMLSchema\">\n");
    for (ns, p) in &all {
        s += &format!("<xs:import namespace=\"{ns}\" schemaLocation=\"{}\"/>\n", p.display());
    }
    let driver = scratch.join("all.xsd");
    std::fs::write(&driver, s + "</xs:schema>\n").unwrap();
    let (ok, out) = common::run(
        Command::new("xmllint")
            .args(["--noout", "--nonet", "--schema"])
            .arg(&driver)
            .arg(doc)
            .env("XML_CATALOG_FILES", x.join("catalog.xml")),
        120,
    )?;
    Some(if ok { Ok(()) } else { Err(out) })
}
fn make(dir: &Path, s: Settings, frames: &[Vec<u8>]) -> pn_dcp::dcp::Written {
    let (n, channels) = (s.frames as usize, s.channels as usize);
    let mut p = Package::create(dir, s).unwrap();
    for k in 0..n {
        if p.wants_pictures() {
            p.picture(&frames[k % frames.len()]).unwrap();
        }
        p.sound(&common::sound(1920, channels)).unwrap();
    }
    p.finish().unwrap()
}
/// Two elements, names without prefixes, texts without the space around; where they differ.
fn differ(at: &str, a: &Element, b: &Element, v: &mut Vec<String>) {
    let here = format!("{at}/{}", a.name);
    if a.name != b.name {
        v.push(format!("{here}: {}", b.name));
        return;
    }
    if a.text.trim() != b.text.trim() {
        v.push(format!("{here}: '{}' '{}'", a.text.trim(), b.text.trim()));
    }
    for x in &a.children {
        match b
            .children
            .iter()
            .filter(|y| y.name == x.name)
            .nth(a.children.iter().take_while(|y| !std::ptr::eq(*y, x)).filter(|y| y.name == x.name).count())
        {
            Some(y) => differ(&here, x, y, v),
            None => v.push(format!("{here}: no {} = {}", x.name, x.text.trim())),
        }
    }
    for y in &b.children {
        if a.children.iter().filter(|x| x.name == y.name).count() < b.children.iter().filter(|x| x.name == y.name).count() {
            v.push(format!("{here}: {} too many", y.name));
        }
    }
}
/// Playlists that another program wrote carry the descriptors of their files: the same as Pounce reads out of those files.
#[test]
fn descriptors_are_those_that_others_write() {
    let Some(dir) = samples() else { return eprintln!("SKIPPED: no packages of others") };
    let dir = dir.join("HT/IMP");
    let cpl = document(&file(&dir, "CPL_"));
    let mut all = vec![];
    cpl.walk(&mut all);
    let mut seen = 0;
    for r in all.iter().filter(|e| e.name == "Resource") {
        let (id, encoding) = (r.text_of("TrackFileId"), r.text_of("SourceEncoding"));
        let theirs = all.iter().find(|e| e.name == "EssenceDescriptor" && e.text_of("Id") == encoding).unwrap();
        let theirs = theirs.children.iter().find(|c| c.name != "Id").unwrap();
        for f in std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "mxf")) {
            let d = Descriptor::of(&f).unwrap();
            if d.id.urn() != id {
                continue;
            }
            let mut w = xml::Writer::default();
            let unknown = d.write(&mut w);
            let ours = xml::parse(&w.finish()).unwrap();
            let mut v = vec![];
            differ("", theirs, &ours, &mut v);
            assert!(v.is_empty() && unknown.is_empty(), "{}: {v:#?} {unknown:?}", f.display());
            seen += 1;
        }
    }
    assert_eq!(seen, 2);
}
/// Application #2E: 24 frames without loss, stereo, subtitles.
#[test]
fn a_master_of_jpeg_2000_is_read_by_others() {
    let root = common::scratch("imf-j2k");
    let dir = root.join("master.imf");
    let pictures: Vec<[Vec<i32>; 3]> = (0..3).map(planes).collect();
    let frames: Vec<Vec<u8>> = pictures.iter().map(|p| code(p, 24.0, None)).collect();
    let w = make(&dir, settings(Coding::Jpeg2000, (24, 1), 24), &frames);
    assert!(w.notes.is_empty(), "{:?}", w.notes);
    readers(&dir, &root, 24, &frames, Some(&pictures));
    common::clean(&root);
}
/// The main output's 5.1 and 7.1: one soundfield group with the labels of its channels (ST 377-4, ST 2067-8), which ffmpeg reads as the layout
/// of loudspeakers it is, every sample in its channel; asdcplib's reader takes the same samples out.
#[test]
fn masters_of_5_1_and_7_1_say_their_channels() {
    let root = common::scratch("imf-sound");
    let frames: Vec<Vec<u8>> = vec![code(&planes(0), 24.0, None)];
    for (channels, layout, symbols) in [
        (2u32, "stereo", "sgST chL chR"),
        (6, "5.1(side)", "sg51 chL chR chC chLFE chLs chRs"),
        (8, "8 channels (FL+FR+FC+LFE+SSL+SSR+BL+BR)", "sg71 chL chR chC chLFE chLss chRss chLrs chRrs"),
    ] {
        let dir = root.join(format!("{channels}.imf"));
        let mut s = settings(Coding::Jpeg2000, (24, 1), 24);
        s.channels = channels;
        make(&dir, s, &frames);
        whole(&dir, &[]);
        let d = Descriptor::of(&file(&dir, "audio_")).unwrap();
        assert_eq!(d.number("ChannelCount"), Some(channels as u64));
        // (the labels are in the playlist too, read out of the file: their symbols in the order of the channels)
        let mut all = vec![];
        let cpl = document(&file(&dir, "CPL_"));
        cpl.walk(&mut all);
        let said: Vec<&str> = all.iter().filter(|e| e.name == "MCATagSymbol").map(|e| e.text.as_str()).collect();
        assert_eq!(said.join(" "), symbols, "{channels} channels");
        let want = common::sound(1920, channels as usize);
        if let Some(a) = as02() {
            let wav = root.join(format!("{channels}.wav"));
            let (ok, out) = common::run(Command::new(a).arg(file(&dir, "audio_")).arg(&wav), 60).unwrap();
            assert!(ok, "{out}");
            let b = std::fs::read(&wav).unwrap();
            let at = b.windows(4).position(|w| w == b"data").unwrap() + 8;
            assert!(b[at..].starts_with(&want), "the sound that as-02-unwrap reads");
        } else {
            eprintln!("SKIPPED: no as-02-unwrap");
        }
        if !ffmpeg() {
            eprintln!("SKIPPED: no ffmpeg");
            continue;
        }
        let mut c = Command::new("ffprobe");
        c.args(["-v", "error", "-show_entries", "stream=channels,channel_layout", "-of", "csv=p=0"]).arg(file(&dir, "audio_"));
        let (ok, out) = common::run(&mut c, 60).unwrap();
        assert!(ok && out.trim() == format!("{channels},{layout}"), "{out}");
        let pcm = root.join("out.pcm");
        let mut c = Command::new("ffmpeg");
        c.args(["-hide_banner", "-v", "warning", "-f", "imf", "-assetmaps"]).arg(dir.join("ASSETMAP.xml")).arg("-i").arg(file(&dir, "CPL_"));
        c.args(["-map", "0:a", "-f", "s24le", "-y"]).arg(&pcm);
        let (ok, out) = common::run(&mut c, 60).unwrap();
        assert!(ok && out.trim().is_empty(), "{out}");
        assert!(std::fs::read(&pcm).unwrap().starts_with(&want), "the sound that ffmpeg reads");
    }
    common::clean(&root);
}
/// What programs of others say of a package of `n` frames; the first frames of its pictures, when they are without loss.
fn readers(dir: &Path, root: &Path, n: i64, frames: &[Vec<u8>], pictures: Option<&[[Vec<i32>; 3]]>) {
    for d in ["CPL_", "PKL_", "OPL_", "ASSETMAP"] {
        match schema_valid(&file(dir, d), root) {
            Some(r) => assert_eq!(r, Ok(()), "{d}"),
            None => eprintln!("SKIPPED: no schemas"),
        }
    }
    unwrap(dir, root, frames);
    whole(dir, &[]);
    if !ffmpeg() {
        return eprintln!("SKIPPED: no ffmpeg");
    }
    let mut c = Command::new("ffmpeg");
    c.args(["-hide_banner", "-v", "warning", "-f", "imf", "-assetmaps"]).arg(dir.join("ASSETMAP.xml")).arg("-i").arg(file(dir, "CPL_"));
    let raw = root.join("out.rgb");
    c.args(["-map", "0:v", "-pix_fmt", "rgb48le", "-f", "rawvideo", "-y"]).arg(&raw);
    c.args(["-map", "0:a", "-f", "s24le", "-y"]).arg(root.join("out.pcm"));
    let (ok, out) = common::run(&mut c, 120).unwrap();
    assert!(ok && out.trim().is_empty(), "{out}");
    let got = std::fs::read(&raw).unwrap();
    assert_eq!(got.len() as i64, n * (W * H) as i64 * 6, "frames that ffmpeg reads");
    if let Some(p) = pictures {
        for (k, f) in got.chunks((W * H) as usize * 6).enumerate().take(p.len()) {
            for (i, c) in f.chunks(6).enumerate() {
                for j in 0..3 {
                    // (12 bits in the high bits of 16)
                    let v = u16::from_le_bytes([c[2 * j], c[2 * j + 1]]) >> 4;
                    assert_eq!(v as i32, p[k][j][i], "frame {k}, sample {i}, component {j}");
                }
            }
        }
    }
    let pcm = std::fs::read(root.join("out.pcm")).unwrap();
    assert!(pcm.starts_with(&common::sound(1920, 2)), "the sound that ffmpeg reads");
}
/// asdcplib's reader of ST 2067-5 takes out of the track files what was put into them.
fn unwrap(dir: &Path, root: &Path, frames: &[Vec<u8>]) {
    let Some(a) = as02() else { return eprintln!("SKIPPED: no as-02-unwrap") };
    let out = root.join("unwrapped");
    std::fs::create_dir_all(&out).unwrap();
    let un = |f: &str, to: &str| {
        let (ok, said) = common::run(Command::new(&a).arg(file(dir, f)).arg(out.join(to)), 60).unwrap();
        assert!(ok, "{f}: {said}");
    };
    if !frames.is_empty() {
        un("video_", "v");
        for (k, f) in frames.iter().enumerate() {
            assert_eq!(&std::fs::read(out.join(format!("v{k:06}.j2c"))).unwrap(), f, "frame {k}");
        }
    }
    un("audio_", "a.wav");
    let wav = std::fs::read(out.join("a.wav")).unwrap();
    let at = wav.windows(4).position(|w| w == b"data").unwrap() + 8;
    assert!(wav[at..].starts_with(&common::sound(1920, 2)), "the sound that as-02-unwrap reads");
    un("text_", "t.xml");
    let t = document(&out.join("t.xml"));
    let mut all = vec![];
    t.walk(&mut all);
    let spans: Vec<&str> = all.iter().filter(|e| e.name == "span").map(|e| e.text.as_str()).collect();
    assert_eq!(spans, ["First line", "Second <line>", "Zweite"]);
    let p: Vec<_> = all.iter().filter(|e| e.name == "p").map(|e| (e.attr("begin").unwrap(), e.attr("end").unwrap())).collect();
    assert_eq!(p, [("2f", "12f"), ("14f", "20f")]);
}
/// Pounce's own check finds nothing.
fn whole(dir: &Path, others: &[PathBuf]) {
    assert_eq!(check::package(dir, !others.is_empty()), Vec::<String>::new());
    assert_eq!(imf_check::compositions(dir, others), Vec::<String>::new());
}
/// The packages of other makers are whole too, as far as theirs are: what is said of them is so.
#[test]
fn packages_of_others_are_checked() {
    let Some(dir) = samples() else { return eprintln!("SKIPPED: no packages of others") };
    assert_eq!(imf_check::compositions(&dir.join("HT/IMP"), &[]), Vec::<String>::new());
}
/// More than 60 seconds: body partitions with their indexes; a rate at which a frame has no whole number of samples: the last frame again.
#[test]
fn long_masters_have_partitions() {
    let root = common::scratch("imf-long");
    let dir = root.join("long.imf");
    let (w, h) = (64u32, 32u32);
    let frames: Vec<Vec<u8>> = (0..7)
        .map(|k| {
            let p: Vec<i32> = (0..(w * h) as i32).map(|i| (i * 17 + k * 300) % 4096).collect();
            let s = pn_j2k::profile::imf((w, h), 29.97, None).settings(w, h, 29.97, None).unwrap();
            let plane = || pn_j2k::Plane { data: &p, dx: 1, dy: 1, bits: 12, signed: false };
            pn_j2k::encode(&pn_j2k::Picture { width: w, height: h, planes: vec![plane(), plane(), plane()] }, &s).unwrap()
        })
        .collect();
    let mut s = settings(Coding::Jpeg2000, (30000, 1001), 3701);
    s.size = (w, h);
    s.subtitles.clear();
    let written = make(&dir, s, &frames);
    assert_eq!(written.notes.len(), 1, "{:?}", written.notes);
    assert!(written.notes[0].contains("4 times more"), "{:?}", written.notes);
    whole(&dir, &[]);
    // 60 seconds at 29.97: 1798 frames; every body partition has its index after it, in a partition of its own; 8 KB of fill after the header
    let b = std::fs::read(file(&dir, "video_")).unwrap();
    let (e, i) = ((3, false, true), (3, true, false));
    assert_eq!(partitions(&b), [(2, false, false), e, i, e, i, e, i, (4, false, false)], "kind, index, essence");
    assert_eq!(indexes(&b), [(0, 1798), (1798, 1798), (3596, 105)], "each index is of its own partition");
    let first = b.windows(13).position(|w| w == [0x06, 0x0e, 0x2b, 0x34, 0x02, 0x05, 0x01, 0x01, 0x0d, 0x01, 0x02, 0x01, 0x01]).unwrap();
    let body = (first + 16..b.len())
        .find(|k| b[*k..].starts_with(&[0x06, 0x0e, 0x2b, 0x34, 0x02, 0x05, 0x01, 0x01, 0x0d, 0x01, 0x02, 0x01, 0x01, 0x03]))
        .unwrap();
    assert!(b[body - 8192..body].iter().all(|x| *x == 0), "fill before the first body partition");
    if let Some(a) = as02() {
        let out = root.join("v");
        let (ok, said) = common::run(Command::new(a).arg(file(&dir, "video_")).arg(&out), 120).unwrap();
        assert!(ok, "{said}");
        for k in [0usize, 1797, 1798, 1799, 3599, 3700] {
            assert_eq!(std::fs::read(root.join(format!("v{k:06}.j2c"))).unwrap(), frames[k % 7], "frame {k}");
        }
    }
    if ffmpeg() {
        let mut c = Command::new("ffmpeg");
        c.args(["-hide_banner", "-v", "warning", "-f", "imf", "-assetmaps"])
            .arg(dir.join("ASSETMAP.xml"))
            .arg("-i")
            .arg(file(&dir, "CPL_"));
        c.args(["-map", "0:v", "-f", "framemd5", "-y"]).arg(root.join("md5"));
        let (ok, said) = common::run(&mut c, 120).unwrap();
        assert!(ok && said.trim().is_empty(), "{said}");
        let md5 = std::fs::read_to_string(root.join("md5")).unwrap();
        let sums: Vec<&str> = md5.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.rsplit(", ").next()).collect();
        assert_eq!(sums.len(), 3705);
        assert!((0..3701).all(|k| sums[k] == sums[k % 7]), "every frame in its place");
        assert!((3700..3705).all(|k| sums[k] == sums[3700 % 7]), "the last one again");
    }
    common::clean(&root);
}
/// Frames of ProRes of a movie that ffmpeg's own coder (`prores_ks`, on the processor) made of its test picture.
fn prores(root: &Path, n: usize, profile: &str) -> Option<(PathBuf, Vec<Vec<u8>>)> {
    if !ffmpeg() {
        return None;
    }
    let mov = root.join(format!("prores{profile}.mov"));
    let mut c = Command::new("ffmpeg");
    c.args(["-hide_banner", "-v", "error", "-f", "lavfi", "-i", &format!("testsrc2=size={W}x{H}:rate=24"), "-frames:v", &n.to_string()]);
    c.args(["-c:v", "prores_ks", "-profile:v", profile, "-pix_fmt", if profile == "4" { "yuv444p10le" } else { "yuv422p10le" }, "-y"])
        .arg(&mov);
    let (ok, out) = common::run(&mut c, 120).unwrap();
    assert!(ok, "{out}");
    let m = pn_demux::open(&mov).unwrap();
    let t = m.tracks.iter().find(|t| t.kind == pn_demux::Kind::Video).unwrap();
    Some((mov, t.samples.iter().map(|s| m.read_sample(t, s).unwrap()).collect()))
}
fn sums(root: &Path, input: &[&std::ffi::OsStr]) -> Vec<String> {
    let mut c = Command::new("ffmpeg");
    c.args(["-hide_banner", "-v", "warning"]).args(input).args(["-map", "0:v", "-f", "framemd5", "-y"]).arg(root.join("md5"));
    let (ok, said) = common::run(&mut c, 120).unwrap();
    assert!(ok && said.trim().is_empty(), "{said}");
    let md5 = std::fs::read_to_string(root.join("md5")).unwrap();
    md5.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.rsplit(", ").next()).map(str::to_string).collect()
}
fn imf_sums(root: &Path, dir: &Path, base: Option<&Path>) -> Vec<String> {
    let mut maps = dir.join("ASSETMAP.xml").into_os_string();
    if let Some(b) = base {
        maps.push(",");
        maps.push(b.join("ASSETMAP.xml"));
    }
    let cpl = file(dir, "CPL_");
    sums(root, &["-f".as_ref(), "imf".as_ref(), "-assetmaps".as_ref(), &maps, "-i".as_ref(), cpl.as_os_str()])
}
/// RDD 45: the frames of a movie, as they are, in partitions of ten seconds (RDD 44 5.3.3).
#[test]
fn a_master_of_prores_is_read_by_others() {
    let root = common::scratch("imf-prores");
    for (profile, fourcc, n) in [("3", b"apch", 500), ("4", b"ap4h", 24)] {
        let Some((mov, frames)) = prores(&root, n, profile) else { return eprintln!("SKIPPED: no ffmpeg") };
        assert_eq!(frames.len(), n);
        let dir = root.join(format!("{profile}.imf"));
        let w = make(&dir, settings(Coding::ProRes(*fourcc), (24, 1), n as i64), &frames);
        assert!(w.notes.is_empty(), "{:?}", w.notes);
        for d in ["CPL_", "PKL_", "OPL_", "ASSETMAP"] {
            match schema_valid(&file(&dir, d), &root) {
                Some(r) => assert_eq!(r, Ok(()), "{d}"),
                None => eprintln!("SKIPPED: no schemas"),
            }
        }
        unwrap(&dir, &root, &[]);
        whole(&dir, &[]);
        assert_eq!(imf_sums(&root, &dir, None), sums(&root, &["-i".as_ref(), mov.as_os_str()]), "the frames of the movie");
        // RDD 44 Tables 3 and 5: the element of ProRes, the label of the profile; ST 377-1 G.2: colours sited with the luma
        let b = std::fs::read(file(&dir, "video_")).unwrap();
        let key = [0x06, 0x0e, 0x2b, 0x34, 0x01, 0x02, 0x01, 0x01, 0x0d, 0x01, 0x03, 0x01, 0x15, 0x01, 0x17, 0x01];
        assert!(b.windows(16).any(|w| w == key), "the element of ProRes");
        let d = Descriptor::of(&file(&dir, "video_")).unwrap();
        let label = if n == 500 { "03060400" } else { "03060500" };
        assert_eq!(d.text("PictureCompression"), Some(format!("urn:smpte:ul:060e2b34.0401010d.04010202.{label}")));
        assert_eq!(d.text("ColorSiting").as_deref(), (n == 500).then_some("CoSiting"));
        // the index of a body partition is in the one after it, all of it in the footer
        let parts = partitions(&b);
        let want: &[(u8, bool, bool)] = if n == 500 {
            &[(2, false, false), (3, false, true), (3, true, true), (3, true, true), (4, true, false)]
        } else {
            &[(2, false, false), (3, false, true), (4, true, false)]
        };
        assert_eq!(parts, want, "kind, index, essence");
    }
    common::clean(&root);
}
/// Partitions of a file as its random index pack has them: kind, whether an index and whether essence is in each.
fn partitions(b: &[u8]) -> Vec<(u8, bool, bool)> {
    let be = |at: usize, n: usize| b[at..at + n].iter().fold(0u64, |x, y| x << 8 | *y as u64);
    let len = be(b.len() - 4, 4) as usize;
    let rip = b.len() - len + 20;
    (0..(len - 24) / 12)
        .map(|k| {
            let (sid, at) = (be(rip + 12 * k, 4), be(rip + 12 * k + 4, 8) as usize);
            assert_eq!(be(at + 20 + 8, 8), at as u64, "ThisPartition");
            assert_eq!(be(at + 20 + 24, 8), be(rip + 12 * ((len - 24) / 12 - 1) + 4, 8), "FooterPartition");
            (b[at + 13], be(at + 20 + 40, 8) > 0, sid == 1)
        })
        .collect()
}
/// Index segments of a file (ST 377-1 Table 25): the edit unit that each begins with (3F0Ch) and how many it has (3F0Dh).
fn indexes(b: &[u8]) -> Vec<(u64, u64)> {
    let key = [0x06, 0x0e, 0x2b, 0x34, 0x02, 0x53, 0x01, 0x01, 0x0d, 0x01, 0x02, 0x01, 0x01, 0x10, 0x01, 0x00];
    let tag = |at: usize, t: [u8; 4]| {
        let k = at + b[at..at + 200].windows(4).position(|w| w == t).unwrap() + 4;
        b[k..k + 8].iter().fold(0u64, |x, y| x << 8 | *y as u64)
    };
    b.windows(16).enumerate().filter(|(_, w)| *w == key).map(|(at, _)| (tag(at, [0x3f, 0x0c, 0, 8]), tag(at, [0x3f, 0x0d, 0, 8]))).collect()
}
/// A supplemental package plays the pictures of its base with sound and subtitles of its own.
#[test]
fn a_supplemental_package_plays_its_base() {
    let root = common::scratch("imf-supplemental");
    let (base, dir) = (root.join("base.imf"), root.join("french.imf"));
    let frames: Vec<Vec<u8>> = (0..3).map(|k| code(&planes(k), 24.0, None)).collect();
    make(&base, settings(Coding::Jpeg2000, (24, 1), 24), &frames);
    let mut s = settings(Coding::Jpeg2000, (24, 1), 24);
    (s.language, s.base, s.seed) = ("fr".into(), Some(base.clone()), [9; 16]);
    let w = make(&dir, s.clone(), &frames);
    let kinds: Vec<_> = w.files.iter().map(|a| a.name[..4].to_string()).collect();
    assert_eq!(kinds, ["PKL_", "CPL_", "OPL_", "audi", "text"], "no pictures of its own");
    if let Some(r) = schema_valid(&file(&dir, "CPL_"), &root) {
        assert_eq!(r, Ok(()));
    }
    whole(&dir, &[base.clone()]);
    let alone = imf_check::compositions(&dir, &[]);
    assert!(alone.iter().any(|x| x.contains("is not in the package")), "{alone:?}");
    if ffmpeg() {
        assert_eq!(imf_sums(&root, &dir, Some(&base)), imf_sums(&root, &base, None));
    }
    s.frames = 25;
    let e = Package::create(&root.join("longer.imf"), s).map(|_| ()).unwrap_err().to_string();
    assert!(e.contains("has 24 frames, this composition 25"), "{e}");
    common::clean(&root);
}
/// The light of pictures of PQ (MaxCLL, MaxFALL) is that of the base that plays them: nobody measures it again.
#[test]
fn a_supplemental_package_says_the_light_of_its_base() {
    let root = common::scratch("imf-light");
    let (base, dir) = (root.join("base.imf"), root.join("french.imf"));
    let frame = code(&planes(0), 24.0, None);
    let mut s = settings(Coding::Jpeg2000, (24, 1), 1);
    s.colour = Colour::Bt2100Pq;
    s.subtitles.clear();
    let mut p = Package::create(&base, s.clone()).unwrap();
    p.picture(&frame).unwrap();
    p.light(987, 123);
    p.finish().unwrap();
    s.base = Some(base.clone());
    Package::create(&dir, s).unwrap().finish().unwrap();
    for d in [&base, &dir] {
        let text = std::fs::read_to_string(file(d, "CPL_")).unwrap();
        assert!(text.contains(">987</app:MaxCLL>") && text.contains(">123</app:MaxFALL>"), "{}: {text}", d.display());
    }
    common::clean(&root);
}
/// What cannot be written is said; what is given up goes, and nothing else.
#[test]
fn what_cannot_be_is_said() {
    let root = common::scratch("imf-said");
    let ok = settings(Coding::Jpeg2000, (24, 1), 24);
    assert_eq!(ok.problem(), None);
    let say = |f: &dyn Fn(&mut Settings), want: &str| {
        let mut s = ok.clone();
        f(&mut s);
        let p = s.problem().unwrap_or_default();
        assert!(p.contains(want), "{want}: '{p}'");
    };
    say(&|s| s.rate = (48, 1), "not 48.000");
    say(&|s| s.size = (9000, 100), "up to 8192 × 6224, not 9000 × 100");
    say(&|s| (s.size, s.coding) = ((4097, 100), Coding::ProRes(*b"apch")), "up to 4096 × 3112");
    say(&|s| s.frames = 0, "without a frame");
    say(&|s| s.sample_rate = 44100, "not 44100 Hz");
    say(&|s| s.channels = 4, "not of 4 channels");
    say(&|s| s.title = " ".into(), "has a title");
    say(&|s| s.kind = "film".into(), "no kind of content 'film'");
    say(&|s| s.coding = Coding::ProRes(*b"apco"), "422 LT, 422, 422 HQ, 4444 or 4444 XQ");
    // a folder with something in it
    let full = root.join("full.imf");
    std::fs::create_dir_all(&full).unwrap();
    std::fs::write(full.join("a letter.txt"), b"of somebody").unwrap();
    assert!(Package::create(&full, ok.clone()).map(|_| ()).unwrap_err().to_string().contains("is not empty"));
    // too few frames, and given up
    let dir = root.join("part.imf");
    let mut p = Package::create(&dir, ok.clone()).unwrap();
    p.picture(&code(&planes(0), 24.0, None)).unwrap();
    p.sound(&common::sound(2000, 2)).unwrap();
    assert!(p.finish().map(|_| ()).unwrap_err().to_string().contains("1 frames of 24 came"));
    std::fs::write(dir.join("a letter.txt"), b"of somebody").unwrap();
    p.abandon();
    let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(left, ["a letter.txt"]);
    let mut p = Package::create(&root.join("other.imf"), ok).unwrap();
    assert!(p.picture(b"nothing").map(|_| ()).unwrap_err().to_string().contains("not a codestream"));
    p.abandon();
    assert!(!root.join("other.imf").exists());
    common::clean(&root);
}
/// Pounce's check finds what is wrong with a package.
#[test]
fn the_check_finds_what_is_wrong() {
    let root = common::scratch("imf-broken");
    let dir = root.join("m.imf");
    let frames: Vec<Vec<u8>> = (0..2).map(|k| code(&planes(k), 24.0, None)).collect();
    make(&dir, settings(Coding::Jpeg2000, (24, 1), 24), &frames);
    let cpl = file(&dir, "CPL_");
    let text = std::fs::read_to_string(&cpl).unwrap();
    let with = |old: &str, new: &str, want: &str| {
        assert!(text.contains(old), "{old}");
        std::fs::write(&cpl, text.replacen(old, new, 1)).unwrap();
        let v = imf_check::compositions(&dir, &[]);
        assert!(v.iter().any(|x| x.contains(want)), "{want}: {v:?}");
    };
    with("ns/2067-21/5ED", "ns/2067-40/2016", "is neither #2E (ST 2067-21) nor ProRes (RDD 45)");
    with("<SourceDuration>24<", "<SourceDuration>25<", "plays 25 from 0 of 24");
    with("<SourceDuration>24<", "<SourceDuration>23<", "lasts another time than the first sequence");
    with("<IntrinsicDuration>24<", "<IntrinsicDuration>240<", "has 24 edit units, the playlist says 240");
    with("<r1:StoredWidth>640<", "<r1:StoredWidth>641<", "StoredWidth is 641, not 640");
    with("<r1:StoredWidth>640</r1:StoredWidth>", "", "has other elements");
    with(
        "<EditRate>24 1</EditRate>\n              <IntrinsicDuration>24<",
        "<EditRate>25 1</EditRate>\n              <IntrinsicDuration>24<",
        "is edited at 24/1, the playlist says 25/1",
    );
    with("<SourceEncoding>urn:uuid:", "<SourceEncoding>urn:uuid:0", "has no descriptor in the playlist");
    std::fs::write(&cpl, text.replace("cc:MainImageSequence", "cc:MainMovieSequence")).unwrap();
    let v = imf_check::compositions(&dir, &[]);
    assert!(v.iter().any(|x| x.contains("has not one sequence of pictures")), "{v:?}");
    common::clean(&root);
}
