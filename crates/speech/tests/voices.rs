//! Telling real (synthesised) voices apart: the voices of the system read a conversation. `cargo test -p pn-speech --test voices -- --ignored`.
use pn_base::*;
use pn_model::Word;
use pn_speech::{Ctl, speakers};
use std::path::PathBuf;
use std::process::Command;

const RATE: u32 = 22050;
const LINES: [&str; 14] = [
    "Before sunrise the valley was completely silent.",
    "We had driven all night to see this.",
    "What did you think when the first light touched the summit?",
    "I thought everything turned to gold, and I could not say a word.",
    "Out on the open sea the wind never really stops.",
    "And somewhere between the desert and the city we forgot what day it was.",
    "Did you bring the long lens, or was it still in the car?",
    "It was in the bag with the batteries, under the blue jacket.",
    "Tomorrow we want to leave before four in the morning.",
    "Nobody told me that we would have to walk that far.",
    "The road was closed because of the snow last week.",
    "Then we will take the train and rent bicycles there.",
    "I would rather wait until the weather gets better.",
    "Let us ask the people in the village what they would do.",
];
fn read_wav(p: &PathBuf) -> Vec<f32> {
    let b = std::fs::read(p).unwrap();
    let at = b.windows(4).position(|w| w == b"data").unwrap() + 8;
    b[at..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect()
}
fn say(voice: &str, text: &str) -> Vec<f32> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/say");
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(format!("{:016x}.wav", hash64(format!("{voice}|{text}").as_bytes(), 1)));
    if !p.exists() {
        let s = Command::new("say")
            .args(["-v", voice, "-o"])
            .arg(&p)
            .args(["--file-format=WAVE", "--data-format=LEI16@22050", text])
            .status()
            .unwrap();
        assert!(s.success(), "{voice}");
    }
    read_wav(&p)
}
fn talk(voices: &[&str], turns: &[usize]) -> (Vec<f32>, Vec<Word>, Vec<u32>) {
    let (mut x, mut words, mut truth) = (vec![], vec![], vec![]);
    for (i, v) in turns.iter().enumerate() {
        let line = LINES[i % LINES.len()];
        let s = say(voices[*v], line);
        // without the silence around it
        let loud = |v: &f32| v.abs() > 0.01;
        let (a, b) = (s.iter().position(loud).unwrap_or(0), s.iter().rposition(loud).unwrap_or(s.len()));
        let at = x.len() as f64 / RATE as f64;
        x.extend(&s[a..b]);
        let d = (b - a) as f64 / RATE as f64;
        let w: Vec<&str> = line.split(' ').collect();
        let total: usize = w.iter().map(|w| w.len()).sum();
        let mut n = 0;
        for t in w {
            let s = at + d * n as f64 / total as f64;
            n += t.len();
            words.push(Word::new(Time::from_secs(s), Time::from_secs(at + d * n as f64 / total as f64), t));
            truth.push(*v as u32 + 1)
        }
        x.extend(std::iter::repeat_n(0.0, RATE as usize / 4));
    }
    (x, words, truth)
}
fn der(voices: &[&str], turns: &[usize], count: Option<usize>) -> (f64, usize) {
    let (x, w, truth) = talk(voices, turns);
    let read = |a: i64, n: usize| Ok(x[(a as usize).min(x.len())..(a as usize + n).min(x.len())].to_vec());
    let f = speakers::find(&w, &read, RATE, count, &Ctl::NONE).unwrap();
    let dur: Vec<f64> = w.iter().map(|w| w.dur().secs()).collect();
    (speakers::error(&truth, &f, &dur), f.iter().max().copied().unwrap_or(0) as usize)
}
#[test]
#[ignore = "reads with the voices of this system (say)"]
fn system_voices() {
    let two = [0, 1, 0, 1, 1, 0, 1, 0, 0, 1, 0, 1];
    let four = [0, 1, 2, 3, 1, 0, 3, 2, 2, 1, 0, 3, 1, 2];
    let one = [0usize; 8];
    let sets: [(&[&str], &[usize]); 8] = [
        (&["Daniel", "Kathy"], &two),
        (&["Daniel", "Fred"], &two),
        (&["Samantha", "Kathy"], &two),
        (&["Samantha", "Daniel", "Kathy", "Fred"], &four),
        (&["Eddy (English (US))", "Flo (English (US))", "Daniel", "Samantha"], &four),
        (&["Samantha"], &one),
        (&["Daniel"], &one),
        (&["Kathy"], &one),
    ];
    let mut bad = vec![];
    for (v, turns) in sets {
        let (e, n) = der(v, turns, None);
        let (k, _) = der(v, turns, Some(v.len()));
        println!("{v:?}: error {e:.3} with {n} voices found, {k:.3} when the number is known");
        if e > 0.12 || k > 0.12 {
            bad.push(format!("{v:?} {e:.3} ({n}) {k:.3}"))
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
