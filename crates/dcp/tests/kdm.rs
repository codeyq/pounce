//! Encrypted packages and key delivery messages (out-dcp-kdm): written here, opened with a key that the test makes, by Pounce and by programs of others run from outside
//! (asdcplib's `asdcp-unwrap`, libdcp's verifier and `dcpomatic2_kdm_inspect`; each skipped, and said, where it is not set up: target/scratch/dcp/dl).
mod common;
use pn_base::sys::keys::{self, Certificate, Key, Kind, Wanted};
use pn_dcp::dcp::{Package, Settings, Standard, Written};
use pn_dcp::kdm::{self, Message};
use pn_dcp::sign::{self, Signer};
use pn_dcp::subtitle::Cue;
use std::path::Path;
use std::process::Command;

const DAY: i64 = 86400;
const NOW: i64 = 1_800_000_000;
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn missing(what: &str) {
    println!("SKIPPED: {what} is not set up")
}
/// A device of a cinema: its key, its certificate.
fn device(name: &str, valid: (i64, i64)) -> (Key, Certificate) {
    let (k, top) = (Key::make(Kind::Rsa).unwrap(), Key::make(Kind::Rsa).unwrap());
    let n = |cn: &str| vec![("O".to_string(), "Cinema & Söhne".to_string()), ("CN".to_string(), cn.to_string()), ("dnQualifier".to_string(), "ab+/=".to_string())];
    let c = keys::certificate(&k.public(), &Wanted { of: &n(name), from: &n(".maker"), valid, authority: None, purposes: &[] }, &top).unwrap();
    (k, Certificate::read(&c).unwrap())
}
fn package(dir: &Path, by: &Signer, frames: &[Vec<u8>]) -> Written {
    let s = Settings {
        standard: Standard::Smpte,
        title: "Pounce_TST_F_EN-XX_51_2K_20261205_POU_SMPTE_OV".into(),
        kind: "test".into(),
        rate: 24,
        size: (1998, 1080),
        channels: 6,
        sample_rate: 48000,
        language: "en".into(),
        reels: vec![30, 24],
        subtitles: vec![Cue::plain(4, 28, "Locked"), Cue::plain(32, 52, "Locked too")],
        font: common::font(),
        markers: vec![],
        base: None,
        seed: [12; 16],
        issued: (2026, 12, 5, 12, 0, 0),
    };
    let mut p = Package::create(dir, s).unwrap();
    p.encrypt(by.clone());
    (0..54).for_each(|n| p.picture(&frames[n % frames.len()]).unwrap());
    p.sound(&common::sound(2000 * 54, 6)).unwrap();
    p.finish().unwrap()
}
#[test]
fn a_package_opens_with_its_keys_alone() {
    let dir = common::scratch("kdm-package");
    let (by, frames) = (Signer::make().unwrap(), common::frames(1998, 1080, 2));
    let w = package(&dir, &by, &frames);
    let (cpl, keys) = w.keys.clone().unwrap();
    // a key for every file of essence, and the playlist says which
    let kinds = |k: &str| keys.iter().filter(|x| x.kind == k).count();
    assert_eq!((kinds("MDIK"), kinds("MDAK"), kinds("MDSK")), (2, 2, 2 * common::font().is_some() as usize));
    let doc = std::fs::read_to_string(dir.join(format!("cpl_{cpl}.xml"))).unwrap();
    assert!(keys.iter().all(|k| doc.contains(&format!("<KeyId>{}</KeyId>", k.id.urn()))));
    // the lists are signed, and not by somebody else
    for a in w.files.iter().filter(|a| a.name.ends_with(".xml")) {
        let t = std::fs::read_to_string(dir.join(&a.name)).unwrap();
        assert_eq!(sign::check(&t).unwrap(), by.chain[0], "{}", a.name);
        assert!(sign::check(&t.replace("Pounce_TST", "Pounce_TSX")).is_err());
        let xsd = if a.name.starts_with("cpl") { "SMPTE-429-16-2014-CPL-Metadata.xsd" } else { "SMPTE-429-8-2006-PKL.xsd" };
        match common::schema_valid(&dir.join(&a.name), xsd) {
            None => missing("the schemas of ClairMeta"),
            Some(r) => r.unwrap_or_else(|e| panic!("{}: {e}", a.name)),
        }
    }
    let found = pn_dcp::check::package(&dir, false);
    assert!(found.is_empty(), "{found:#?}");
    // no key is in the package, as it is or in words; nor is anything of what it keeps
    for a in &w.files {
        let b = std::fs::read(dir.join(&a.name)).unwrap();
        for k in &keys {
            assert!(!b.windows(16).any(|w| w == k.secret()) && !b.windows(32).any(|w| w == hex(k.secret()).as_bytes()), "{}", a.name);
        }
        for f in [&frames[0][2000..2032], &b"Locked"[..]] {
            assert!(!b.windows(f.len()).any(|w| w == f), "{} can be read", a.name);
        }
    }
    // by a program of others: every frame opens with the key, and has its mark; with another key none
    match common::clairmeta() {
        None => missing("asdcplib"),
        Some((_, asdcp)) => {
            let of = |id: pn_dcp::Id| {
                let t = doc.split(&id.urn()).nth(1).unwrap();
                let k = t.split("<KeyId>").nth(1).unwrap().split("</KeyId>").next().unwrap();
                keys.iter().find(|x| x.id.urn() == k).unwrap()
            };
            for (i, a) in w.files.iter().filter(|a| a.name.ends_with(".mxf")).enumerate() {
                let to = dir.join(format!("out{i}"));
                std::fs::create_dir(&to).unwrap();
                let unwrap = |k: &str| common::run(Command::new(asdcp.join("asdcp-unwrap")).args(["-m", "-k", k]).arg(dir.join(&a.name)).arg(to.join("f")), 120).unwrap();
                let (ok, said) = unwrap(&hex(of(a.id).secret()));
                assert!(ok, "{}: {said}", a.name);
                let mut out: Vec<_> = std::fs::read_dir(&to).unwrap().flatten().map(|e| e.path()).collect();
                out.sort();
                match a.name.split('_').next().unwrap() {
                    "j2c" => {
                        assert_eq!(out.len() as i64, a.duration);
                        assert!((0..out.len()).all(|n| std::fs::read(&out[n]).unwrap() == frames[(n + if a.duration == 24 { 30 } else { 0 }) % 2]), "the pictures are those that went in");
                    }
                    "pcm" => {
                        let (b, all) = (std::fs::read(&out[0]).unwrap(), common::sound(2000 * 54, 6));
                        let n = a.duration as usize * 2000 * 18;
                        let from = if a.duration == 24 { 30 * 2000 * 18 } else { 0 };
                        assert!(b[b.len() - n..] == all[from..from + n], "the sound is that which went in");
                    }
                    _ => assert!(out.iter().any(|f| String::from_utf8_lossy(&std::fs::read(f).unwrap()).contains("Locked"))),
                }
                let (ok, said) = unwrap(&hex(&[3; 16]));
                assert!(!ok || said.to_lowercase().contains("fail"), "another key opens {}: {said}", a.name);
                std::fs::remove_dir_all(&to).unwrap()
            }
        }
    }
    match common::verify(&dir, &[]) {
        None => missing("libdcp's verifier"),
        Some((errors, _, out)) => assert!(errors.is_empty(), "libdcp's verifier:\n{out}"),
    }
    common::clean(&dir)
}
#[test]
fn a_message_opens_for_its_device_in_its_time() {
    let dir = common::scratch("kdm-message");
    let by = Signer::make().unwrap();
    let (key, cinema) = device("SM.LE.Server 1", (NOW - 100 * DAY, NOW + 100 * DAY));
    let keys: Vec<_> = ["MDIK", "MDAK", "MDSK"].into_iter().map(pn_dcp::crypt::ContentKey::fresh).collect();
    let cpl = pn_dcp::Id([5; 16]);
    let m = Message { cpl, title: "A film & more", keys: &keys, window: (NOW, NOW + 7 * DAY), to: &cinema, by: &by, issued: NOW };
    let doc = m.write().unwrap();
    let o = kdm::open(&doc, &key, NOW).unwrap();
    assert_eq!((o.cpl, o.title.as_str(), o.keys == keys, o.window), (cpl, "A film & more", true, (NOW, NOW + 7 * DAY)));
    // the signer is named by the part of the certificate that is signed (ST 430-2, 5.4), the kind of message as ST 430-1 (6.2) has it
    let (c, print) = (&by.chain[0], |b: &[u8]| pn_dcp::sha1::sha1(b).to_vec());
    let n = u16::from_be_bytes([c.der[6], c.der[7]]) as usize;
    assert!(c.der[..2] == [0x30, 0x82] && c.der[4..6] == [0x30, 0x82] && c.thumbprint() == print(&c.der[4..8 + n]) && c.thumbprint() != print(&c.der));
    assert!(doc.contains("<MessageType>http://www.smpte-ra.org/430-1/2006/KDM#kdm-key-type</MessageType>"), "{doc}");
    // before, after, for another device, with a longer time written into it, with another title
    let why = |d: &str, k: &Key, t: i64| kdm::open(d, k, t).unwrap_err();
    assert!(why(&doc, &key, NOW - 1).contains("are good from") && why(&doc, &key, NOW + 7 * DAY).contains("were good until"));
    assert!(kdm::open(&doc, &key, NOW + 7 * DAY - 1).is_ok());
    let (other, _) = device("SM.LE.Server 2", (NOW - DAY, NOW + 100 * DAY));
    assert!(why(&doc, &other, NOW).contains("another device"));
    let longer = doc.replace(&pn_dcp::date(pn_dcp::utc(NOW + 7 * DAY)), &pn_dcp::date(pn_dcp::utc(NOW + 70 * DAY)));
    assert!(longer != doc && why(&longer, &key, NOW).contains("changed since it was signed"));
    for k in &keys {
        assert!(!doc.contains(&hex(k.secret())) && !doc.contains(&pn_dcp::base64(k.secret())));
    }
    // what cannot be made is said
    for (x, want) in [
        (Message { window: (NOW, NOW), ..m }, "the end comes after"),
        (Message { window: (NOW, NOW + 101 * DAY), ..m }, "cannot be good for longer"),
        (Message { keys: &[], ..m }, "not encrypted"),
        (Message { to: &by.chain[1], ..m }, "belongs to no device"),
    ] {
        assert!(x.write().unwrap_err().to_string().contains(want), "{want}");
    }
    let f = dir.join("k.xml");
    std::fs::write(&f, &doc).unwrap();
    // (a pattern of the published schema has a line break in it, with which no reader takes it: a copy without)
    match common::schemas() {
        None => missing("the schemas of ClairMeta"),
        Some(s) => {
            for e in std::fs::read_dir(&s).unwrap().flatten().filter(|e| e.path().is_file()) {
                let b = String::from_utf8_lossy(&std::fs::read(e.path()).unwrap()).replace("A-\r\nF]", "A-F]").replace("A-\nF]", "A-F]");
                let b = b.replace("http://www.w3.org/TR/2002/REC-xmldsig-core- 20020212/xmldsig-core-schema.xsd", "xmldsig-core-schema.xsd").replace("http://www.w3.org/TR/2002/REC-xmldsig-core-20020212/xmldsig-core-schema.xsd", "xmldsig-core-schema.xsd");
                let b = b.replace("http://www.w3.org/TR/2002/REC-xmlenc-core-20021210/xenc-schema.xsd", "xenc-schema.xsd");
                std::fs::write(dir.join(e.file_name()), b).unwrap()
            }
            // (what the message holds of its own is checked as well: both schemas in one)
            let both = "<xs:schema xmlns:xs=\"http://www.w3.org/2001/XMLSchema\"><xs:import namespace=\"http://www.smpte-ra.org/schemas/430-3/2006/ETM\" schemaLocation=\"SMPTE-430-3-2006-ETM.xsd\"/>\
                        <xs:import namespace=\"http://www.smpte-ra.org/schemas/430-1/2006/KDM\" schemaLocation=\"SMPTE-430-1-2006-KDM.xsd\"/></xs:schema>";
            std::fs::write(dir.join("both.xsd"), both).unwrap();
            let (ok, said) = common::run(Command::new("xmllint").args(["--noout", "--nonet", "--schema"]).arg(dir.join("both.xsd")).arg(&f).env("XML_CATALOG_FILES", dir.join("catalog.xml")), 60).unwrap();
            assert!(ok, "{said}")
        }
    }
    // the cinema's side of libdcp opens it with the private key
    match common::dcpverify() {
        None => missing("libdcp's programs"),
        Some(v) => {
            std::fs::write(dir.join("key.pem"), keys::to_pem(&key.secret(), "RSA PRIVATE KEY")).unwrap();
            let (ok, said) = common::run(Command::new(v.with_file_name("dcpomatic2_kdm_inspect")).arg("-p").arg(dir.join("key.pem")).arg(&f), 60).unwrap();
            assert!(ok, "{said}");
            for k in &keys {
                assert!(said.to_lowercase().replace([' ', '-'], "").contains(&hex(k.secret())), "{said}");
            }
        }
    }
    common::clean(&dir)
}
