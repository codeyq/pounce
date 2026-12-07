//! ai-models: what is taken as a package of a network, and what is refused. (Through the command, and in projects: commands b_models.rs.)
use pn_vision::nets::{self, For, Package};

fn given() -> Package {
    let mut p = nets::own(For::FilmNoise);
    p.licence = "Anybody may use it for anything.".into();
    let m = &mut p.manifest;
    (m.id, m.name.en, m.by, m.licence) = ("somebody.film".into(), "Somebody's".into(), "Somebody".into(), "Free".into());
    m.licence_sha256 = nets::sha256(p.licence.as_bytes());
    p
}
fn again(p: &mut Package) {
    (p.manifest.sha256, p.manifest.bytes) = (nets::sha256(&p.numbers), p.numbers.len() as u64)
}
/// One package after the other, each with one thing that is not right.
#[test]
fn what_is_not_what_it_says_is_refused() {
    let sound = given();
    assert_eq!(Package::read(&sound.write().unwrap()).unwrap(), sound);
    type Change = fn(&mut Package);
    let cases: [(&str, Change, &str); 9] = [
        ("one bit of its numbers", |p| p.numbers[1000] ^= 1, "changed after it was made: its numbers"),
        ("its licence", |p| p.licence.push('!'), "licence is not the one"),
        ("no licence", |p| { p.licence.clear(); p.manifest.licence_sha256 = nets::sha256(b"") }, "licence of the package is empty"),
        ("no name of a licence", |p| p.manifest.licence = " ".into(), "licence of the package is empty"),
        ("what it is for", |p| p.manifest.is_for = "weather".into(), "'weather'"),
        ("half of its numbers", |p| { p.numbers.truncate(5000); again(p) }, "bytes of numbers"),
        ("a number that is none", |p| { p.numbers[..2].copy_from_slice(&half::f16::NAN.to_le_bytes()); again(p) }, "numbers that are none"),
        ("an id that is a path", |p| p.manifest.id = "../up".into(), "no id of a package"),
        ("a form of tomorrow", |p| p.manifest.pounce_network = 2, "form of its own"),
    ];
    let mut taken = vec![];
    for (what, change, says) in cases {
        let mut p = given();
        change(&mut p);
        match Package::read(&p.write().unwrap()) {
            Ok(_) => taken.push(what.to_string()),
            Err(e) if format!("{e:#}").contains(says) => {}
            Err(e) => taken.push(format!("{what}: {e:#}")),
        }
    }
    // cut short, and one that lacks a part
    let b = sound.write().unwrap();
    for (what, b) in [("cut short", b[..b.len() / 2].to_vec()), ("no licence in it", pn_base::zip::write(&[("network.json".into(), serde_json::to_vec(&sound.manifest).unwrap()), ("network.bin".into(), sound.numbers.clone())]).unwrap())] {
        if Package::read(&b).is_ok() {
            taken.push(what.into())
        }
    }
    assert!(taken.is_empty(), "taken, or refused for another reason: {taken:#?}");
}
/// What it needs is compared as numbers, not as letters.
#[test]
fn it_is_said_what_a_mac_lacks() {
    let of = |macos: &str, gb: u32| nets::unfit(&nets::Needs { macos: macos.into(), memory_gb: gb });
    assert_eq!((of("", 0), of("9.9", 1)), (None, None));
    assert!(of("100.0", 0).unwrap().contains("macOS 100.0") && of("", 90_000).unwrap().contains("memory"));
}
/// Both networks that come with Pounce are whole, say who may use them, and make a picture another one.
#[test]
fn those_that_come_with_pounce_are_whole() {
    for f in nets::OWN {
        let p = nets::own(f);
        assert_eq!(Package::read(&p.write().unwrap()).unwrap(), p);
        assert!(p.numbers.iter().filter(|b| **b != 0).count() > p.numbers.len() / 2, "{} was never taught", f.id());
        assert!(nets::get(f, None).unwrap().instead.is_none());
        // one that is not here: Pounce's own, and why
        let c = nets::get(f, Some("00")).unwrap();
        assert!(c.version == nets::version(f) && c.instead.unwrap().contains("not on this Mac"));
    }
}
