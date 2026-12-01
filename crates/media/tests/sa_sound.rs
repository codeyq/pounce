//! The length of ALAC in a Core Audio file (fmt-audio-basic): what its table of packets says (valid frames, priming, remainder), and where that counts
//! whole packets only, what the last packet says itself.
mod common;
use common::*;
use pn_media::*;
use std::path::{Path, PathBuf};

const RATE: usize = 48000;
/// An impulse every 1000 samples, each of a height of its own, over a quiet ramp.
fn sound(n: usize) -> Vec<f32> {
    (0..n).flat_map(|i| {
        let v = if i % 1000 == 500 { 0.2 + 0.005 * (i / 1000) as f32 } else { ((i * 7) % 97) as f32 / 97.0 * 0.01 };
        [v, -v]
    })
    .map(|v| (v * 32767.0).round() / 32768.0)
    .collect()
}
fn heard(p: &Path) -> Vec<f32> {
    let a = open_audio(p, 0, RATE as u32).unwrap();
    a.wait_ready(a.frames()).unwrap();
    let mut v = vec![0.0; a.frames() as usize * 2];
    a.read(0, &mut v);
    v
}
#[track_caller]
fn same(got: &[f32], want: &[f32], what: &str) {
    assert_eq!(got.len(), want.len(), "{what}: {} frames instead of {}", got.len() / 2, want.len() / 2);
    let off = got.iter().zip(want).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    assert!(off <= 1.0 / 32768.0, "{what}: off by {off}");
}
/// The chunk of packets: where its content begins.
fn table(b: &[u8]) -> usize {
    let mut at = 8;
    loop {
        let n = u64::from_be_bytes(b[at + 4..at + 12].try_into().unwrap());
        if &b[at..at + 4] == b"pakt" {
            return at + 12;
        }
        assert!(n != u64::MAX, "no table");
        at += 12 + n as usize;
    }
}
fn put(b: &mut [u8], at: usize, valid: i64, priming: i32, rest: i32) {
    b[at + 8..at + 16].copy_from_slice(&valid.to_be_bytes());
    b[at + 16..at + 20].copy_from_slice(&priming.to_be_bytes());
    b[at + 20..at + 24].copy_from_slice(&rest.to_be_bytes());
}
fn of(b: &[u8], at: usize) -> (i64, i32, i32) {
    (i64::from_be_bytes(b[at + 8..at + 16].try_into().unwrap()), i32::from_be_bytes(b[at + 16..at + 20].try_into().unwrap()), i32::from_be_bytes(b[at + 20..at + 24].try_into().unwrap()))
}
#[test]
fn alac_in_a_core_audio_file_has_its_own_length() {
    home();
    let d = dir().join("out").join(format!("{}-sa-sound", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    for n in [96_000usize, 100_001, 4096 * 5, 3000, 4097] {
        let want = sound(n);
        let wav = d.join("a.wav");
        write_wav(&wav, RATE as u32, 2, 16, &want).unwrap();
        // as macOS writes it (in software)
        let apple = d.join("apple.caf");
        run("afconvert", &["-f", "caff", "-d", "alac", wav.to_str().unwrap(), apple.to_str().unwrap()]);
        let b = std::fs::read(&apple).unwrap();
        let t = table(&b);
        let (valid, priming, rest) = of(&b, t);
        assert_eq!(valid as usize, n, "of Apple: the table says it");
        same(&heard(&apple), &want, &format!("{n} of Apple"));
        assert!((probe(&apple).unwrap().duration.secs() - n as f64 / RATE as f64).abs() < 1e-9, "{n}");
        // the table says that less of it is sound: it ends there
        if n > 8000 {
            let mut c = b.clone();
            put(&mut c, t, valid - 1500, priming, rest + 1500);
            let f = d.join("shorter.caf");
            std::fs::write(&f, &c).unwrap();
            same(&heard(&f), &want[..(n - 1500) * 2], &format!("{n}, 1500 of them behind the end"));
            // (the number of valid ones by itself)
            put(&mut c, t, valid - 1500, priming, rest);
            std::fs::write(&f, &c).unwrap();
            same(&heard(&f), &want[..(n - 1500) * 2], &format!("{n}, 1500 fewer are valid"));
            // and that it begins later: that is not heard
            put(&mut c, t, valid - 700, 700, rest);
            std::fs::write(&f, &c).unwrap();
            same(&heard(&f), &want[700 * 2..], &format!("{n}, 700 of priming"));
            // only the remainder is said
            put(&mut c, t, 0, priming, rest);
            std::fs::write(&f, &c).unwrap();
            same(&heard(&f), &want, &format!("{n}, a remainder of {rest}"));
            put(&mut c, t, 0, priming, rest + 300);
            std::fs::write(&f, &c).unwrap();
            same(&heard(&f), &want[..(n - 300) * 2], &format!("{n}, 300 more of a remainder"));
            // more than there is (where the last packet says how much that is)
            if n % 4096 != 0 {
                put(&mut c, t, n.next_multiple_of(4096) as i64 + 4096, priming, 0);
                std::fs::write(&f, &c).unwrap();
                same(&heard(&f), &want, &format!("{n}, a table that says more"));
            }
        }
        // of a writer whose table counts whole packets
        if have_ffmpeg() {
            for ext in ["caf", "mkv"] {
                let f = d.join(format!("ff.{ext}"));
                run("ffmpeg", &["-v", "error", "-y", "-i", wav.to_str().unwrap(), "-c:a", "alac", "-sample_fmt", "s16p", f.to_str().unwrap()]);
                same(&heard(&f), &want, &format!("{n} of ffmpeg in {ext}"));
            }
            let f: PathBuf = d.join("ff.flac.mkv");
            run("ffmpeg", &["-v", "error", "-y", "-i", wav.to_str().unwrap(), "-c:a", "flac", "-sample_fmt", "s16", f.to_str().unwrap()]);
            same(&heard(&f), &want, &format!("{n} of FLAC in mkv"));
        }
    }
    std::fs::remove_dir_all(&d).unwrap();
}
