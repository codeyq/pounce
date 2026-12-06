//! Content credentials of movies (ai-provenance), whichever way a file is laid out.
use super::super::mux::{Brand, Media, Muxer, Track, bx};
use pn_base::output::Taken;
use pn_demux::credentials::{Did, Maker, SIGNER, Wanted, read};
use std::path::{Path, PathBuf};
use std::process::Command;

fn wanted() -> Wanted {
    let did = vec![
        Did { action: "c2pa.adjustedColor".into(), by: "an agent".into(), source: "algorithmicallyEnhanced".into(), what: "colour".into(), spans: vec![(0.5, 2.0), (3.25, 4.0)] },
        Did { action: "c2pa.edited".into(), by: "水".into(), ..Default::default() },
    ];
    Wanted { version: "9.9".into(), name: "A name, 名".into(), did }
}
fn movie(p: &Path, brand: Brand, fast: bool, reserve: u64, n: usize, w: Option<Wanted>) -> u64 {
    let mut m = Muxer::create(p, brand, fast, reserve, Taken::Fail).unwrap();
    let mut t = Track::new(Media::Video { w: 16, h: 16 }, 600, 10);
    t.entry = bx(b"jpeg", [0; 78]);
    m.tracks.push(t);
    m.credentials = w.map(|w| Maker::new(w).unwrap());
    for i in 0..n {
        m.sample(0, &vec![(i % 251) as u8; 8000 + i % 7], i as i64 * 10, true).unwrap()
    }
    m.finish().unwrap().0
}
fn folder(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-signed-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// (name, place, size) of every box of a file, by itself.
fn boxes(d: &[u8]) -> Vec<([u8; 4], usize, usize)> {
    let (mut p, mut o) = (0, vec![]);
    while p < d.len() {
        let n = u32::from_be_bytes(d[p..p + 4].try_into().unwrap()) as usize;
        let n = if n == 1 { u64::from_be_bytes(d[p + 8..p + 16].try_into().unwrap()) as usize } else { n };
        o.push((d[p + 4..p + 8].try_into().unwrap(), p, n));
        p += n
    }
    assert_eq!(p, d.len(), "boxes tile the file");
    o
}
#[test]
fn every_layout_has_them_where_the_standard_says_and_they_hold() {
    let dir = folder("layouts");
    for (name, n, reserve, fast) in [("mem", 60usize, 0u64, true), ("tail", 60, 0, false), ("bigfast", 5000, 1 << 20, true), ("shift", 5000, 64, true), ("noroom", 5000, 0, true), ("bigtail", 5000, 0, false)] {
        for brand in [Brand::Mp4, Brand::Mov] {
            let p = dir.join(format!("{name}.{}", if brand == Brand::Mp4 { "mp4" } else { "mov" }));
            let size = movie(&p, brand, fast, reserve, n, Some(wanted()));
            let d = std::fs::read(&p).unwrap();
            assert_eq!(d.len() as u64, size);
            // behind the header, which is in front of the media data or at the end (A.5.2)
            let all = boxes(&d);
            let k = all.iter().position(|b| b.0 == *b"uuid").unwrap();
            assert_eq!((all[0].0, all[k - 1].0, all.iter().filter(|b| b.0 == *b"uuid").count()), (*b"ftyp", *b"moov", 1), "{name}");
            let f = read(&p).unwrap().unwrap();
            assert_eq!((f.whole, f.signed, f.made_with.as_str(), f.signer.as_str(), f.name.as_str()), (Some(true), Some(true), "Pounce 9.9", SIGNER, "A name, 名"), "{name}");
            assert_eq!((f.did[0].action.as_str(), f.did[0].source.as_str(), &f.did[1..]), ("c2pa.created", "empty", &wanted().did[..]), "{name}");
            // the pictures are where the header says
            let c = pn_demux::open(&p).unwrap();
            let t = &c.tracks[0];
            let last = t.samples.iter().last().unwrap();
            assert!(t.samples.iter().count() == n && c.read_sample(t, last).unwrap().iter().all(|b| *b == ((n - 1) % 251) as u8), "{name}");
            std::fs::remove_file(&p).unwrap()
        }
    }
    std::fs::remove_dir(&dir).unwrap()
}
/// What somebody else makes of it: the hash of the file as 16.3.2.2 says it, and the signature by OpenSSL.
#[test]
fn others_come_to_the_same() {
    let dir = folder("others");
    let p = dir.join("a.mp4");
    movie(&p, Brand::Mp4, true, 0, 30, Some(wanted()));
    let d = std::fs::read(&p).unwrap();
    let mut all = vec![];
    for (_, at, n) in boxes(&d).into_iter().filter(|b| b.0 != *b"uuid") {
        all.extend((at as u64).to_be_bytes());
        all.extend(&d[at..at + n])
    }
    let h = pn_base::sys::tls::sha256(&all);
    assert!(d.windows(34).any(|w| w[..2] == [0x58, 32] && w[2..] == h), "the hash stands in the file as a string of 32 bytes");
    // COSE: 18([protected, {}, null, signature]); the certificate is the only value of DER in the protected part
    let find = |b: &[u8], from: usize| from + d[from..].windows(b.len()).position(|w| w == b).unwrap();
    let cose = find(&[0xd2, 0x84, 0x59], 0) + 3;
    let n = u16::from_be_bytes([d[cose], d[cose + 1]]) as usize;
    let protected = &d[cose + 2..cose + 2 + n];
    let sig = &d[cose + 2 + n + 4..][..64];
    assert_eq!(d[cose + 2 + n..cose + 2 + n + 4], [0xa0, 0xf6, 0x58, 64]);
    let at = protected.windows(2).position(|w| w == [0x30, 0x82]).unwrap();
    std::fs::write(dir.join("c.der"), &protected[at..]).unwrap();
    // the claim is the CBOR box of its part
    let k = find(b"c2pa.claim.v2\0", 0) + 14;
    let size = u32::from_be_bytes(d[k..k + 4].try_into().unwrap()) as usize;
    let claim = &d[k + 8..k + size];
    let text = |b: &[u8]| [&[0x59][..], &(b.len() as u16).to_be_bytes(), b].concat();
    let signed = [&[0x84, 0x6a][..], b"Signature1", &text(protected), &[0x40], &text(claim)].concat();
    std::fs::write(dir.join("d.bin"), signed).unwrap();
    let int = |b: &[u8]| {
        let b: Vec<u8> = b.iter().copied().skip_while(|x| *x == 0).collect();
        let b = if b[0] > 127 { [vec![0], b].concat() } else { b };
        [vec![2, b.len() as u8], b].concat()
    };
    let two = [int(&sig[..32]), int(&sig[32..])].concat();
    std::fs::write(dir.join("s.der"), [vec![0x30, two.len() as u8], two].concat()).unwrap();
    let run = |a: &[&str]| Command::new("/usr/bin/openssl").args(a).current_dir(&dir).output().unwrap();
    let key = run(&["x509", "-inform", "DER", "-in", "c.der", "-pubkey", "-noout"]);
    assert!(key.status.success(), "{key:?}");
    std::fs::write(dir.join("k.pem"), key.stdout).unwrap();
    let o = run(&["dgst", "-sha256", "-verify", "k.pem", "-signature", "s.der", "d.bin"]);
    assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), "Verified OK");
    // a certificate that may sign claims (13.5.1.1): the end of a chain, for signatures, for C2PA and for older checkers; not signed by itself
    let said = String::from_utf8_lossy(&run(&["x509", "-inform", "DER", "-in", "c.der", "-text", "-noout"]).stdout).into_owned();
    for w in ["Version: 3", "ecdsa-with-SHA256", "CN=For one certificate", "CN=For one film", "Digital Signature", "1.3.6.1.4.1.62558.2.1", "E-mail Protection", "X509v3 Authority Key Identifier", "X509v3 Subject Key Identifier", "X509v3 Key Usage: critical"] {
        assert!(said.replace(" = ", "=").contains(w), "{w}: {said}");
    }
    assert!(!said.contains("CA:TRUE") && !said.contains("Certificate Sign"));
    for f in ["a.mp4", "c.der", "d.bin", "k.pem", "s.der"] {
        std::fs::remove_file(dir.join(f)).unwrap()
    }
    std::fs::remove_dir(&dir).unwrap()
}
#[test]
fn what_was_changed_since_is_seen() {
    let dir = folder("changed");
    let p = dir.join("a.mov");
    movie(&p, Brand::Mov, true, 0, 30, Some(wanted()));
    let good = std::fs::read(&p).unwrap();
    let at = |b: &[u8]| good.windows(b.len()).position(|w| w == b).unwrap();
    let (claim, media, said) = (at(b"Pounce\x67version"), at(b"mdat") + 5000, at("水".as_bytes()));
    for (at, whole, signed) in [(media, false, true), (at(b"mvhd") + 20, false, true), (said, true, false), (claim, true, false)] {
        let mut d = good.clone();
        d[at] ^= 1;
        std::fs::write(&p, &d).unwrap();
        match read(&p) {
            Ok(f) => assert_eq!(f.map(|f| (f.whole, f.signed)), Some((Some(whole), Some(signed))), "byte {at}"),
            // (a text that is none any more)
            Err(_) => assert!(!signed),
        }
    }
    // without them there are none, and nobody is in them who was not named
    std::fs::remove_file(&p).unwrap();
    movie(&p, Brand::Mov, true, 0, 30, None);
    assert_eq!((read(&p).unwrap(), boxes(&std::fs::read(&p).unwrap()).iter().any(|b| b.0 == *b"uuid")), (None, false));
    std::fs::remove_file(&p).unwrap();
    movie(&p, Brand::Mov, true, 0, 30, Some(Wanted { name: String::new(), ..wanted() }));
    let d = std::fs::read(&p).unwrap();
    let text = String::from_utf8_lossy(&d);
    let me = [std::env::var("USER").unwrap_or_default(), pn_base::sys::host_name(), std::env::var("HOME").unwrap_or_default(), dir.display().to_string()];
    for w in me.iter().filter(|w| w.len() > 2).map(String::as_str).chain(["creator", "cawg"]) {
        assert!(!text.contains(w), "{w}");
    }
    // every film has a signer of its own: nothing ties one to the other
    let q = dir.join("b.mov");
    movie(&q, Brand::Mov, true, 0, 30, Some(Wanted { name: String::new(), ..wanted() }));
    let key = |d: &[u8]| { let k = d.windows(4).position(|w| w == [3, 0x42, 0, 4]).unwrap(); d[k..k + 68].to_vec() };
    assert_ne!(key(&d), key(&std::fs::read(&q).unwrap()));
    for f in [p, q] {
        std::fs::remove_file(f).unwrap()
    }
    std::fs::remove_dir(&dir).unwrap()
}
