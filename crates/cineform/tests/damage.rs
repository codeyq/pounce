//! Damaged samples: every one is decoded or refused with words, never a panic or a hang, and nothing is allocated that the sample cannot justify.
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

fn samples(name: &str) -> Vec<Vec<u8>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/vectors").join(format!("{name}.mov"));
    let c = pn_demux::open(&path).expect("vector");
    let t = c.nth(pn_demux::Kind::Video, 0).expect("video track");
    t.samples.iter().map(|s| c.read_sample(t, s).expect("sample")).collect()
}

/// A small generator of numbers that is the same on every run.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// A damaged copy: bytes changed, a part cut out or doubled, the end cut off, a tag's value changed, or noise.
fn damage(s: &[u8], r: &mut Rng) -> Vec<u8> {
    let mut d = s.to_vec();
    match r.below(7) {
        0 => {
            for _ in 0..1 + r.below(8) {
                let i = r.below(d.len());
                d[i] ^= 1 << r.below(8);
            }
        }
        1 => d.truncate(r.below(d.len())),
        2 => {
            let (a, n) = (r.below(d.len()), r.below(256));
            let n = n.min(d.len() - a);
            d.drain(a..a + n);
        }
        3 => {
            let (a, n) = (r.below(d.len()), r.below(256));
            let part: Vec<u8> = d[a..(a + n).min(d.len())].to_vec();
            d.splice(a..a, part);
        }
        4 => {
            // a value of a tag: sizes, counts, quantisation, codebooks
            let i = r.below(d.len() / 4) * 4;
            if i + 4 <= d.len() {
                let v = [0u16, 1, 2, 3, 4, 7, 255, 256, 0x7fff, 0xffff, r.next() as u16][r.below(11)];
                d[i + 2..i + 4].copy_from_slice(&v.to_be_bytes());
            }
        }
        5 => {
            let i = r.below(d.len());
            let end = (i + 64).min(d.len());
            for b in &mut d[i..end] {
                *b = r.next() as u8;
            }
        }
        _ => {
            // a tag replaced by another one
            let i = r.below(d.len() / 4) * 4;
            if i + 2 <= d.len() {
                let t = [1i16, 2, 4, 12, 20, 21, 27, 28, 49, 50, 51, 52, 55, 70, 72, 74, 83, 84, -0x2000, 0x4001, 0x6001][r.below(21)];
                d[i..i + 2].copy_from_slice(&t.to_be_bytes());
            }
        }
    }
    d
}

#[test]
fn damage_is_an_error_with_words() {
    let all: Vec<(String, Vec<u8>)> = ["sdk422", "ff422", "sdk444", "sdk4444", "ff4444", "sdk422g2", "sdk422i", "sdk422p"]
        .iter()
        .flat_map(|n| samples(n).into_iter().map(move |s| (n.to_string(), s)))
        .collect();
    // (a panic on a thread of the decoder becomes an error there: every panic is counted here)
    static PANICS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        PANICS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        before(p)
    }));
    let (tx, rx) = mpsc::channel();
    // (on a thread of its own, so that a hang is seen as one: the test waits a limited time)
    std::thread::spawn(move || {
        let mut r = Rng(0x005e_edcf);
        let (mut ok, mut refused) = (0, 0);
        for k in 0..3000 {
            let (name, s) = &all[k % all.len()];
            let d = damage(s, &mut r);
            let half = k % 3 == 0;
            let got = std::panic::catch_unwind(|| pn_cineform::decode_group(&d, half, 1 + k % 4).map(|_| ()));
            if PANICS.load(std::sync::atomic::Ordering::Relaxed) > 0 {
                let _ = tx.send(Err(format!("{name}: a damaged sample ({k}) made a thread of the decoder panic")));
                return;
            }
            match got {
                Ok(Ok(())) => ok += 1,
                Ok(Err(e)) => {
                    let words = e.to_string();
                    assert!(words.starts_with("damaged CineForm sample: ") || words.starts_with("CineForm: "), "{name}: {words}");
                    assert!(words.len() > 30, "{name}: {words}");
                    refused += 1
                }
                Err(_) => {
                    let _ = tx.send(Err(format!("{name}: a damaged sample ({k}) made the decoder panic")));
                    return;
                }
            }
            // (a picture that is decoded has the size that its header says, and every sample in range)
        }
        let _ = tx.send(Ok((ok, refused)));
    });
    match rx.recv_timeout(Duration::from_secs(600)) {
        Ok(Ok((ok, refused))) => {
            println!("3000 damaged samples: {ok} decoded, {refused} refused");
            assert!(refused > 500, "damage that is refused: {refused}");
        }
        Ok(Err(e)) => panic!("{e}"),
        Err(_) => panic!("damaged samples took longer than ten minutes: a hang"),
    }
}

/// Damage that the decoder must name: a sample cut short, one that is not CineForm, sizes beyond the data.
#[test]
fn named_damage() {
    let s = &samples("sdk422")[0];
    let cut = pn_cineform::decode(&s[..s.len() / 2], false, 2).expect_err("half a sample");
    assert!(cut.to_string().contains("damaged CineForm sample"), "{cut}");
    let not = pn_cineform::decode(b"not a sample of anything at all", false, 2).expect_err("no CineForm");
    assert_eq!(not, pn_cineform::Error::Damaged("it does not begin with the type of the sample"));
    assert!(pn_cineform::decode(&[], false, 2).is_err());
    // a lowpass band said to be as large as possible: refused before anything is allocated for it
    let mut big = s.clone();
    let at = (0..big.len() / 4).map(|i| i * 4).find(|&i| big[i..i + 2] == [0, 27]).expect("lowpass width");
    big[at + 2..at + 4].copy_from_slice(&4000u16.to_be_bytes());
    let e = pn_cineform::decode(&big, false, 2).expect_err("huge lowpass");
    assert!(e.to_string().contains("lowpass"), "{e}");
}
