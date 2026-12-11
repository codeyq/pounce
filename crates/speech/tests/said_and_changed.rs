//! aud-voice-tools: text said by a voice made of sounds and by a voice of the system (written into memory, never to a loudspeaker), said faster and higher,
//! and a voice turned into another one by a map of its spectrum and a pitch.
use pn_speech::apple::voices::{self, Way};
use pn_speech::made::{self, Units, Voice};

const RATE: u32 = 16000;
fn tone(f: f64, rate: u32, secs: f64, a: f32) -> Vec<f32> {
    (0..(secs * rate as f64) as usize).map(|i| a * (std::f64::consts::TAU * f * i as f64 / rate as f64).sin() as f32).collect()
}
/// The strongest frequency of a stretch, to a tenth of a Hz (by the phase that it turns through: a sum of the products of neighbours).
fn pitch(x: &[f32], rate: u32) -> f64 {
    // zero crossings upwards, with the place between two samples
    let mut ups = vec![];
    for i in 1..x.len() {
        if x[i - 1] < 0.0 && x[i] >= 0.0 {
            ups.push(i as f64 - 1.0 + (-x[i - 1] / (x[i] - x[i - 1])) as f64)
        }
    }
    if ups.len() < 3 {
        return 0.0;
    }
    (ups.len() - 1) as f64 * rate as f64 / (ups[ups.len() - 1] - ups[0])
}
fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len().max(1) as f64).sqrt()
}
/// A voice of four sounds: "a" a tone of 200 Hz, "b" one of 400 Hz, "t" of 600 Hz, "th" of 800 Hz, each a tenth of a second.
fn voice() -> (Vec<String>, Vec<u32>, Vec<f32>) {
    let units = vec!["a".to_string(), "b".into(), "t".into(), "th".into()];
    let mut s = vec![];
    for f in [200.0, 400.0, 600.0, 800.0] {
        s.extend(tone(f, RATE, 0.1, 0.5))
    }
    (units, vec![1600; 4], s)
}
/// Every sound is where the letters say, the longest that fits first; pauses where the text has them; what the voice cannot say is named and left out.
#[test]
fn text_is_said_by_its_sounds_in_order() {
    let (units, lengths, samples) = voice();
    let v = Units { rate: RATE, units: &units, lengths: &lengths, samples: &samples };
    let s = made::of_units("Ab th, xa", &v);
    assert_eq!(s.unsaid, vec!['x']);
    // a, b (going over into it for 4 ms), a word's pause, th, a comma's pause and a word's, a
    let (n, j, word, comma) = (1600usize, 64usize, 1440usize, 4000usize + 1440);
    assert_eq!(s.samples.len(), n + (n - j) + word + n + comma + n, "{}", s.samples.len());
    let at = |from: usize, len: usize| pitch(&s.samples[from..from + len], RATE);
    for (from, want) in [(100, 200.0), (n + 100, 400.0), (2 * n - j + word + 100, 800.0), (3 * n - j + word + comma + 100, 200.0)] {
        assert!((at(from, 1200) - want).abs() < 1.0, "at {from}: {} Hz, not {want}", at(from, 1200));
    }
    // (the pause is silence)
    assert!(s.samples[2 * n - j + 10..2 * n - j + word - 10].iter().all(|x| *x == 0.0));
}
/// Faster is shorter and keeps its pitch; higher keeps its length.
#[test]
fn faster_and_higher_are_each_what_they_say() {
    let x = tone(220.0, 48000, 1.0, 0.4);
    let f = made::faster(&x, 48000, 1.5);
    assert_eq!(f.len(), 32000);
    assert!((pitch(&f[4000..28000], 48000) - 220.0).abs() < 2.0, "{}", pitch(&f[4000..28000], 48000));
    let h = made::pitched(&x, 48000, 12.0, false).unwrap();
    assert_eq!(h.len(), x.len());
    assert!((pitch(&h[8000..40000], 48000) - 440.0).abs() < 3.0, "{}", pitch(&h[8000..40000], 48000));
}
/// A voice whose map adds the natural logarithm of 4 to the energy of every band, an octave higher: the voice is twice as loud and an octave up.
#[test]
fn a_voice_is_turned_into_what_its_map_says() {
    let x = tone(220.0, 48000, 1.0, 0.2);
    let b = 16;
    let eye: Vec<f32> = (0..b * b).map(|i| if i % (b + 1) == 0 { 1.0 } else { 0.0 }).collect();
    let up = vec![4f32.ln(); b];
    let y = made::convert(&x, 48000, &Voice { bands: b, matrix: &eye, added: &up, semitones: 12.0 }, &|| false).unwrap();
    assert_eq!(y.len(), x.len());
    let (a, z) = (rms(&x[8000..40000]), rms(&y[8000..40000]));
    assert!((z / a - 2.0).abs() < 0.1, "{} times as loud", z / a);
    assert!((pitch(&y[8000..40000], 48000) - 440.0).abs() < 3.0, "{}", pitch(&y[8000..40000], 48000));
    // and nothing is changed by a map that changes nothing
    let same = made::convert(&x, 48000, &Voice { bands: b, matrix: &eye, added: &vec![0.0; b], semitones: 0.0 }, &|| false).unwrap();
    assert!(x.iter().zip(&same).skip(1024).take(x.len() - 2048).all(|(p, q)| (p - q).abs() < 1e-4));
    // a voice that is cancelled says so and gives nothing
    assert!(made::convert(&x, 48000, &Voice { bands: b, matrix: &eye, added: &up, semitones: 0.0 }, &|| true).is_err());
}
/// A voice of the system says a text into memory, in a process of its own; nothing goes to a loudspeaker. (Intelligibility by a recogniser is not asked:
/// the recogniser of the system needs the person's permission.)
#[test]
fn a_voice_of_the_system_says_a_text_into_memory() {
    let all = voices::list();
    let Some(v) = all.iter().find(|v| v.language.starts_with("en")) else {
        pn_base::skips::missing("an English voice of the system");
        return;
    };
    assert!(all.iter().all(|v| !v.id.is_empty() && !v.language.is_empty()));
    voices::set_helper(env!("CARGO_BIN_EXE_pounce-speak-host").into(), &[]);
    let one = voices::say("Pounce speaks.", &v.id, Way { speed: 1.0, pitch: 1.0 }, &|| false).unwrap();
    let longer = voices::say("Pounce speaks, and goes on speaking for a while longer than before.", &v.id, Way { speed: 1.0, pitch: 1.0 }, &|| false).unwrap();
    let secs = |s: &voices::Said| s.samples.len() as f64 / s.rate as f64;
    assert!(one.rate >= 8000 && secs(&one) > 0.3 && secs(&one) < 5.0 && rms(&one.samples) > 0.01, "{} s at {} Hz", secs(&one), one.rate);
    assert!(secs(&longer) > 2.0 * secs(&one), "{} and {} s", secs(&longer), secs(&one));
    // faster is shorter
    let fast = voices::say("Pounce speaks, and goes on speaking for a while longer than before.", &v.id, Way { speed: 1.6, pitch: 1.0 }, &|| false).unwrap();
    assert!(secs(&fast) < 0.9 * secs(&longer), "{} and {} s", secs(&fast), secs(&longer));
    // a voice that is not there is said
    let e = voices::say("x", "no.such.voice", Way { speed: 1.0, pitch: 1.0 }, &|| false).unwrap_err();
    assert!(format!("{e:#}").contains("no voice no.such.voice"), "{e:#}");
}
/// The test of the roadmap: what a voice of the system says is understood again by speech recognition, at least 95 % of the words. The recogniser of the
/// system needs the person's permission, which no test asks for: this runs only with the word of whoever is at the Mac, `POUNCE_REAL_SPEECH=1 … --ignored`, from a
/// program that was allowed to listen. Nothing is sent anywhere (on this Mac only, as `apple` asks it).
#[test]
#[ignore = "needs the permission of speech recognition: POUNCE_REAL_SPEECH=1, with the word of whoever is at the Mac"]
fn what_is_said_is_understood_again() {
    if std::env::var("POUNCE_REAL_SPEECH").as_deref() != Ok("1") {
        eprintln!("not run: POUNCE_REAL_SPEECH=1 says that the person allowed speech recognition");
        return;
    }
    let lines = [
        "The quick brown fox jumps over the lazy dog.",
        "Please cut the second shot two frames earlier and lower the music under the dialogue.",
        "We will render the final version tonight and send it to the client in the morning.",
        "Colour grading takes longer when the footage was exposed for the highlights.",
    ];
    let lang = pn_speech::Language::find("en-US").unwrap();
    let all = voices::list();
    let v = all.iter().find(|v| v.language == "en-US").expect("an American English voice");
    voices::set_helper(env!("CARGO_BIN_EXE_pounce-speak-host").into(), &[]);
    let r = pn_speech::apple::Apple;
    use pn_speech::Recogniser;
    let words = |s: &str| s.to_lowercase().split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).map(str::to_string).collect::<Vec<_>>();
    let (mut said, mut heard) = (0usize, 0usize);
    for l in lines {
        let s = voices::say(l, &v.id, Way { speed: 1.0, pitch: 1.0 }, &|| false).unwrap();
        let got = r.recognise(&pn_speech::Request { samples: &s.samples, rate: s.rate, start: 0.0, language: &lang, hints: &[] }, &pn_speech::Ctl::NONE).unwrap();
        let got: Vec<String> = got.iter().flat_map(|h| words(&h.text)).collect();
        // words in their order, the longest common part (a word that is missed or heard wrong counts as not understood)
        let want = words(l);
        let mut d = vec![vec![0usize; got.len() + 1]; want.len() + 1];
        for i in 1..=want.len() {
            for j in 1..=got.len() {
                d[i][j] = if want[i - 1] == got[j - 1] { d[i - 1][j - 1] + 1 } else { d[i - 1][j].max(d[i][j - 1]) }
            }
        }
        (said, heard) = (said + want.len(), heard + d[want.len()][got.len()]);
        eprintln!("{l} → {}", got.join(" "));
    }
    let share = heard as f64 / said as f64;
    eprintln!("understood: {heard} of {said} words ({:.1} %)", share * 100.0);
    assert!(share >= 0.95, "{heard} of {said}");
}
