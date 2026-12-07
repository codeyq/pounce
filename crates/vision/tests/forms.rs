//! ai-models: packages of purposes that Pounce has nothing of its own for (face_age, speech, voice) say how their numbers are laid out; what does not add up is
//! refused, with what is wrong.
use pn_vision::forms::{Form, halves};
use pn_vision::nets::{self, For, Manifest, Package, Words};

fn package(f: For, form: Form, numbers: Vec<u8>) -> Package {
    let licence = "Anybody may use it for anything.".to_string();
    let manifest = Manifest {
        pounce_network: 1,
        id: format!("somebody.{}", f.id()),
        name: Words { en: "Somebody's".into(), zh: String::new() },
        version: "1".into(),
        is_for: f.id().into(),
        by: "Somebody".into(),
        made_of: String::new(),
        licence: "Free".into(),
        licence_sha256: nets::sha256(licence.as_bytes()),
        bytes: numbers.len() as u64,
        sha256: nets::sha256(&numbers),
        needs: Default::default(),
        form,
    };
    Package { manifest, is_for: f, numbers, licence }
}
fn age() -> Form {
    Form { side: 32, steps: vec![[4, 8], [8, 4]], ..Default::default() }
}
fn speech() -> Form {
    Form { rate: 16000, units: vec!["a".into(), "th".into()], lengths: vec![10, 20], person: Some(String::new()), language: "en".into(), ..Default::default() }
}
fn voice() -> Form {
    Form { rate: 24000, bands: 4, semitones: 12.0, person: Some("Somebody".into()), ..Default::default() }
}
fn numbers(n: usize) -> Vec<u8> {
    halves(&vec![0.25; n])
}
/// Each one is taken as it is, and comes back the same from its file.
#[test]
fn a_package_of_each_form_is_taken() {
    for (f, form, n) in [(For::FaceAge, age(), (4 * 8 * 9 + 8) + (8 * 4 * 9 + 4)), (For::Speech, speech(), 30), (For::Voice, voice(), 4 * 4 + 4)] {
        let p = package(f, form, numbers(n));
        assert_eq!(Package::read(&p.write().unwrap()).unwrap(), p, "{}", f.id());
        assert!(!f.has_own() && nets::own_id(f).is_empty());
    }
}
/// One thing wrong at a time.
#[test]
fn a_form_that_does_not_add_up_is_refused() {
    type Case = (&'static str, For, Form, usize, &'static str);
    let cases: Vec<Case> = vec![
        ("steps that do not follow each other", For::FaceAge, Form { steps: vec![[4, 8], [12, 4]], ..age() }, 0, "the one before it"),
        ("a first step of 3 channels", For::FaceAge, Form { steps: vec![[3, 4]], ..age() }, 0, "takes 4 channels"),
        ("channels that are no multiple of 4", For::FaceAge, Form { steps: vec![[4, 6], [6, 4]], ..age() }, 0, "multiple of 4"),
        ("a face of 4 pixels", For::FaceAge, Form { side: 4, ..age() }, 0, "form.side"),
        ("no steps", For::FaceAge, Form { steps: vec![], ..age() }, 0, "form.steps"),
        ("numbers of another form", For::FaceAge, age(), 10, "bytes of numbers"),
        ("a voice that does not say whose it is", For::Speech, Form { person: None, ..speech() }, 0, "whose voice"),
        ("more sounds than lengths", For::Speech, Form { lengths: vec![10], ..speech() }, 0, "as many sounds as lengths"),
        ("a sound said by capitals", For::Speech, Form { units: vec!["A".into(), "th".into()], ..speech() }, 0, "small letters"),
        ("a sound twice", For::Speech, Form { units: vec!["a".into(), "a".into()], ..speech() }, 0, "twice"),
        ("a rate of 100", For::Speech, Form { rate: 100, ..speech() }, 0, "form.rate"),
        ("two bands", For::Voice, Form { bands: 2, ..voice() }, 0, "form.bands"),
        ("five octaves", For::Voice, Form { semitones: 60.0, ..voice() }, 0, "form.semitones"),
        ("a voice of nobody that does not say so", For::Voice, Form { person: None, ..voice() }, 0, "whose voice"),
        ("a film network with a form", For::FilmNoise, age(), 0, "no form of its own"),
    ];
    let mut taken = vec![];
    for (what, f, form, n, says) in cases {
        let n = if n > 0 { n } else { form.bytes(f).unwrap_or(16) / 2 };
        let p = package(f, form, numbers(n));
        match Package::read(&p.write().unwrap()) {
            Ok(_) => taken.push(what.to_string()),
            Err(e) if format!("{e:#}").contains(says) => {}
            Err(e) => taken.push(format!("{what}: {e:#}")),
        }
    }
    assert!(taken.is_empty(), "taken, or refused for another reason: {taken:#?}");
}
/// What is not given is said with what helps, and the networks of Pounce's own are not asked for these.
#[test]
fn what_is_not_there_is_said() {
    let _home = pn_base::Home::new();
    let e = format!("{:#}", nets::given_for(For::FaceAge, "x").unwrap_err());
    assert!(e.contains("none of its own") && e.contains("model(op=install"), "{e}");
    assert!(nets::get(For::Voice, None).is_err());
}
