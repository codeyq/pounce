//! Opus, Vorbis, AC-3, E-AC-3, USAC and u-law in every container that has them: an impulse lies on the sample where it was, every channel sounds in its place,
//! and what a file says of its ends is heard so.
mod common;
use common::*;
use pn_media::*;
use std::path::PathBuf;

const RATE: usize = 48000;
/// Where the impulses are.
const CLICKS: [usize; 3] = [9600, 33333, 60001];
const FRAMES: usize = 72000;
/// What each channel hums, in the order of a file of so many channels (ffmpeg's default layouts): the deep one is for the subwoofer.
fn tones(layout: &str) -> Vec<f64> {
    let names: &[&str] = match layout {
        "mono" => &["FC"],
        "stereo" => &["FL", "FR"],
        "3.0" => &["FL", "FR", "FC"],
        "quad" => &["FL", "FR", "BL", "BR"],
        "5.0" => &["FL", "FR", "FC", "BL", "BR"],
        "5.0(side)" => &["FL", "FR", "FC", "SL", "SR"],
        "5.1" => &["FL", "FR", "FC", "LFE", "BL", "BR"],
        "5.1(side)" => &["FL", "FR", "FC", "LFE", "SL", "SR"],
        "6.1" => &["FL", "FR", "FC", "LFE", "BC", "SL", "SR"],
        "7.1" => &["FL", "FR", "FC", "LFE", "BL", "BR", "SL", "SR"],
        l => panic!("{l}"),
    };
    names.iter().map(|n| tone(n)).collect()
}
fn tone(name: &str) -> f64 {
    match name {
        "FL" => 400.0,
        "FR" => 600.0,
        "FC" => 800.0,
        "LFE" => 60.0,
        "BL" => 1000.0,
        "BR" => 1200.0,
        "SL" => 1400.0,
        "SR" => 1600.0,
        _ => 1800.0,
    }
}
fn wav(name: &str, layout: &str, rate: usize, f: impl Fn(usize, usize) -> f32) -> Option<PathBuf> {
    let ch = tones(layout).len();
    let frames = FRAMES * rate / RATE;
    let raw = make(&format!("{name}.f32"), |o| {
        let x: Vec<f32> = (0..frames * ch).map(|i| f(i / ch, i % ch)).collect();
        std::fs::write(o, bytemuck::cast_slice::<f32, u8>(&x)).unwrap();
    })?;
    make(&format!("{name}.wav"), |o| {
        drop(run("ffmpeg", &["-v", "error", "-y", "-f", "f32le", "-ar", &rate.to_string(), "-ch_layout", layout, "-i", raw.to_str().unwrap(), "-c:a", "pcm_f32le", o]));
    })
}
fn encoded(name: &str, from: &PathBuf, how: &[&str]) -> Option<PathBuf> {
    make(name, |o| {
        let mut a = vec!["-v", "error", "-y", "-i", from.to_str().unwrap()];
        a.extend(how);
        a.push(o);
        drop(run("ffmpeg", &a));
    })
}
fn heard(p: &std::path::Path, rate: u32) -> (usize, Vec<f32>) {
    let a = open_audio(p, 0, rate).unwrap_or_else(|e| panic!("{}: {e:#}", p.display()));
    a.wait_ready(a.frames()).unwrap_or_else(|e| panic!("{}: {e:#}", p.display()));
    let mut v = vec![0.; a.frames() as usize * a.channels() as usize];
    a.read(0, &mut v);
    (a.channels() as usize, v)
}
/// How much of a frequency is in a channel.
fn level(x: &[f32], ch: usize, c: usize, f: f64, rate: f64) -> f64 {
    let (mut re, mut im, mut n) = (0.0, 0.0, 0.0);
    for (i, v) in x.iter().skip(c).step_by(ch).enumerate().skip(12000).take(36000) {
        let a = i as f64 * f * std::f64::consts::TAU / rate;
        re += *v as f64 * a.cos();
        im += *v as f64 * a.sin();
        n += 1.0;
    }
    2.0 * (re * re + im * im).sqrt() / n
}
/// (container, how it is made)
const OPUS: &[(&str, &[&str])] = &[("opus", &["-c:a", "libopus"]), ("ogg", &["-c:a", "libopus"]), ("webm", &["-c:a", "libopus"]), ("mkv", &["-c:a", "libopus"]), ("mp4", &["-c:a", "libopus"])];
const VORBIS: &[(&str, &[&str])] = &[("ogg", &["-c:a", "libvorbis", "-q:a", "7"]), ("webm", &["-c:a", "libvorbis", "-q:a", "7"]), ("mkv", &["-c:a", "libvorbis", "-q:a", "7"])];
const AAC: &[(&str, &[&str])] = &[("mp4", &["-c:a", "aac", "-b:a", "512k"]), ("mkv", &["-c:a", "aac", "-b:a", "512k"])];
const AC3: &[(&str, &[&str])] = &[("mp4", &["-c:a", "ac3", "-b:a", "640k"]), ("mov", &["-c:a", "ac3", "-b:a", "640k"]), ("mkv", &["-c:a", "ac3", "-b:a", "640k"]), ("ts", &["-c:a", "ac3", "-b:a", "640k", "-f", "mpegts"]), ("ac3", &["-c:a", "ac3", "-b:a", "640k"])];
const EAC3: &[(&str, &[&str])] = &[("mp4", &["-c:a", "eac3", "-b:a", "640k"]), ("mkv", &["-c:a", "eac3", "-b:a", "640k"]), ("ts", &["-c:a", "eac3", "-b:a", "640k", "-f", "mpegts"]), ("eac3", &["-c:a", "eac3", "-b:a", "640k"])];
const MULAW: &[(&str, &[&str])] = &[("wav", &["-c:a", "pcm_mulaw"]), ("au", &["-c:a", "pcm_mulaw"]), ("mov", &["-c:a", "pcm_mulaw"]), ("caf", &["-c:a", "pcm_mulaw"]), ("aifc", &["-c:a", "pcm_mulaw", "-f", "aiff"])];

#[test]
fn an_impulse_is_where_it_was() {
    home();
    let mut wrong = vec![];
    for layout in ["mono", "stereo", "5.1"] {
        let Some(w) = wav(&format!("b_click_{}", layout.replace('.', "")), layout, RATE, |t, _| if CLICKS.contains(&t) { 0.9 } else { ((t * 7919 % 1001) as f32 / 1000.0 - 0.5) * 1e-4 }) else { return pn_base::skips::missing("ffmpeg") };
        for (codec, kinds) in [("opus", OPUS), ("vorbis", VORBIS), ("ac3", AC3), ("eac3", EAC3), ("mulaw", MULAW)] {
            for (ext, how) in kinds {
                let name = format!("b_click_{codec}_{}.{ext}", layout.replace('.', ""));
                let Some(p) = encoded(&name, &w, how) else { return };
                let r = std::panic::catch_unwind(|| heard(&p, RATE as u32));
                let Ok((ch, x)) = r else {
                    wrong.push(format!("{name}: not heard"));
                    continue;
                };
                // (what an AC-3 file says of its end is whole frames)
                let frames = x.len() / ch;
                let most = match codec {
                    "ac3" | "eac3" => 1536,
                    // (ffmpeg's Matroska says nothing of the end of Vorbis)
                    "vorbis" if *ext != "ogg" => 1024,
                    _ => 0,
                };
                if frames.abs_diff(FRAMES) > most {
                    wrong.push(format!("{name}: {frames} frames"));
                }
                for c in (0..ch).filter(|c| !(ch == 6 && *c == 3)) {
                    for at in CLICKS {
                        let (lo, hi) = (at - 4000, (at + 4000).min(frames));
                        let best = (lo..hi).max_by(|a, b| x[a * ch + c].abs().total_cmp(&x[b * ch + c].abs())).unwrap();
                        if best != at || x[best * ch + c].abs() < 0.3 {
                            wrong.push(format!("{name}: channel {c}: the click of {at} is at {best} ({:.2})", x[best * ch + c]));
                        }
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
#[test]
fn every_channel_is_in_its_place() {
    home();
    let mut wrong = vec![];
    for layout in ["mono", "stereo", "3.0", "quad", "5.0", "5.1", "6.1", "7.1"] {
        let hum = tones(layout);
        // as film has them: left, right, centre, deep, beside, behind, in the middle behind
        let mut t = hum.clone();
        t.sort_by_key(|f| [tone("FL"), tone("FR"), tone("FC"), tone("LFE"), tone("SL"), tone("SR"), tone("BL"), tone("BR"), tone("BC")].iter().position(|x| x == f));
        let Some(w) = wav(&format!("b_tones_{}", layout.replace('.', "")), layout, RATE, move |i, c| ((i as f64 * hum[c] * std::f64::consts::TAU / RATE as f64).sin() * 0.25) as f32) else { return pn_base::skips::missing("ffmpeg") };
        for (codec, kinds, most) in [("opus", OPUS, 8), ("vorbis", VORBIS, 8), ("ac3", AC3, 6), ("eac3", EAC3, 6), ("aac", AAC, 6)] {
            // (AC-3 has no 6.1 and 7.1 here; the encoder of Opus of this ffmpeg mixes up 5.0 and 6.1, as its decoder shows)
            if t.len() > most || codec == "opus" && matches!(t.len(), 5 | 7) {
                continue;
            }
            for (ext, how) in kinds {
                let name = format!("b_tones_{codec}_{}.{ext}", layout.replace('.', ""));
                let Some(p) = encoded(&name, &w, how) else { return };
                let Ok((ch, x)) = std::panic::catch_unwind(|| heard(&p, RATE as u32)) else {
                    wrong.push(format!("{name}: not heard"));
                    continue;
                };
                if ch != t.len() {
                    wrong.push(format!("{name}: {ch} channels"));
                    continue;
                }
                for c in 0..ch {
                    let all: Vec<f64> = t.iter().map(|f| level(&x, ch, c, *f, RATE as f64)).collect();
                    let best = (0..ch).max_by(|a, b| all[*a].total_cmp(&all[*b])).unwrap();
                    let others = all.iter().enumerate().filter(|a| a.0 != c).map(|a| *a.1).fold(0.0, f64::max);
                    if best != c || all[c] < 0.15 || others > all[c] / 30.0 {
                        wrong.push(format!("{name}: channel {c} hums {:?}", all.iter().map(|v| (v * 1000.0).round() / 1000.0).collect::<Vec<_>>()));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
/// Vorbis of every quality, rate and number of channels that an encoder here writes: the samples of another decoder.
#[test]
fn vorbis_samples() {
    home();
    for (layout, rate, how) in [("mono", 8000, "-1"), ("stereo", 48000, "-1"), ("stereo", 44100, "3"), ("stereo", 48000, "10"), ("3.0", 32000, "4"), ("5.1", 48000, "5"), ("7.1", 96000, "6")] {
        let name = format!("b_vorbis_{}_{rate}_{how}", layout.replace('.', ""));
        // (tones that swell, clicks and noise: long and short blocks)
        let f = move |t: usize, c: usize| {
            let x = t as f64 / rate as f64;
            let tone = (x * 220.0 * (c + 1) as f64 * std::f64::consts::TAU).sin() * 0.3 * (x * 3.0).sin().abs();
            let noise = ((t * 7919 + c * 31) % 2003) as f64 / 1001.5 - 1.0;
            (tone + noise * 0.1 * (x * 1.7).cos().abs() + if t % 9001 == 77 { 0.5 } else { 0.0 }) as f32
        };
        let Some(w) = wav(&name, layout, rate, f) else { return pn_base::skips::missing("ffmpeg") };
        let Some(p) = encoded(&format!("{name}.ogg"), &w, &["-c:a", "libvorbis", "-q:a", how]) else { return };
        let (ch, got) = heard(&p, rate as u32);
        let want: Vec<f32> = run("ffmpeg", &["-v", "error", "-i", p.to_str().unwrap(), "-f", "f32le", "-"]).as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect();
        // (ffmpeg has the places behind before those beside)
        let order: Vec<usize> = match layout { "7.1" => vec![0, 1, 2, 3, 6, 7, 4, 5], _ => (0..ch).collect() };
        assert_eq!(got.len(), FRAMES * rate / RATE * ch, "{name}");
        assert_eq!(got.len(), want.len(), "{name}");
        let worst = (0..got.len()).map(|i| (got[i] - want[i / ch * ch + order[i % ch]]).abs()).fold(0.0, f32::max);
        println!("{name}: {worst:e}");
        if worst > 1e-5 {
            let off: Vec<usize> = (0..got.len()).filter(|i| (got[*i] - want[i / ch * ch + order[i % ch]]).abs() > 1e-5).collect();
            println!("{} of {} differ, {:?}", off.len(), got.len(), off.iter().take(8).map(|i| (i / ch, i % ch, got[*i], want[*i])).collect::<Vec<_>>());
            let runs: Vec<usize> = off.iter().map(|i| i / ch / 64).collect::<std::collections::BTreeSet<_>>().into_iter().take(60).collect();
            println!("{runs:?}");
        }
        assert!(worst < 1e-5, "{name}: {worst}");
    }
}
/// Extended HE AAC (USAC) as MP4 has it: as long as the file says, and the samples that Apple's whole-file decoder makes, in their places. The files are those of
/// Android's compatibility tests (Apache-2.0: platform/cts, tests/tests/media/res/raw, `*_aot42_*`), in `target/scratch/usac` (`POUNCE_USAC` says where else).
#[test]
fn usac() {
    home();
    let root = std::env::var_os("POUNCE_USAC").map(PathBuf::from).unwrap_or_else(|| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/usac"));
    let mut n = 0;
    for p in std::fs::read_dir(&root).into_iter().flatten().flatten().map(|e| e.path()) {
        // (those whose configuration changes on the way are refused by Apple's whole-file decoder too)
        if p.extension().is_none_or(|e| e != "m4a") || p.to_string_lossy().contains("config_change") {
            continue;
        }
        let name = p.file_name().unwrap().to_string_lossy().to_string();
        let i = probe(&p).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        assert_eq!((i.audio[0].codec.as_str(), i.video.len()), ("usac", 0), "{name}");
        let w = make(&format!("b_usac_{name}.wav"), |o| drop(run("afconvert", &["-f", "WAVE", "-d", "LEF32", p.to_str().unwrap(), o]))).unwrap();
        let judge = open_audio(&w, 0, 48000).unwrap();
        let rate = probe(&w).unwrap().audio[0].sample_rate;
        assert_eq!((i.audio[0].sample_rate, i.audio[0].channels), (rate, judge.channels()), "{name}");
        let (ch, want) = heard(&w, rate);
        let (mine, got) = heard(&p, rate);
        assert_eq!(mine, ch, "{name}");
        let (a, b) = (got.len() / ch, want.len() / ch);
        assert!(a.abs_diff(b) <= 4096, "{name}: {a} frames, {b} of the judge");
        // at which place it is the same
        let score = |d: i64| -> f64 { (8000..16000).map(|i| (got[i * ch] as f64 - want[((i as i64 + d) as usize) * ch] as f64).powi(2)).sum() };
        let best = (-2200..=2200).min_by(|x, y| score(*x).total_cmp(&score(*y))).unwrap();
        let power: f64 = (8000..16000).map(|i| (got[i * ch] as f64).powi(2)).sum();
        println!("{name}: {a} frames, {b} of the judge, {best} beside it, {:.0} dB", 10.0 * (power / score(best).max(1e-30)).log10());
        assert_eq!(best, 0, "{name}");
        assert!(score(0) < power / 1000.0, "{name}");
        n += 1;
    }
    if n == 0 {
        pn_base::skips::missing("files of USAC");
    }
}
/// Damage in Ogg and in packets of Vorbis and Opus: no panic, an end, silence where nothing can be heard, and it is told.
#[test]
fn hurt_sounds() {
    home();
    let Some(w) = wav("b_click_51", "5.1", RATE, |t, _| if CLICKS.contains(&t) { 0.9 } else { ((t * 7919 % 1001) as f32 / 1000.0 - 0.5) * 1e-4 }) else { return pn_base::skips::missing("ffmpeg") };
    let mut r = Rng(5);
    let (mut told, mut refused) = (0, 0);
    for (name, how) in [("b_hurt_v.ogg", &["-c:a", "libvorbis", "-q:a", "7"][..]), ("b_hurt_o.opus", &["-c:a", "libopus"]), ("b_hurt_v.mkv", &["-c:a", "libvorbis", "-q:a", "7"]), ("b_hurt_o.webm", &["-c:a", "libopus"]), ("b_hurt.eac3", &["-c:a", "eac3"])] {
        let Some(p) = encoded(name, &w, how) else { return };
        let good = std::fs::read(&p).unwrap();
        for k in 0..60 {
            let mut d = good.clone();
            match k % 4 {
                0 => d.truncate(r.below(good.len())),
                1 => (0..1 + r.below(8)).for_each(|_| { let i = r.below(d.len()); d[i] ^= 1 << r.below(8); }),
                2 => { let (i, n) = (r.below(d.len()), r.below(4000)); let e = (i + n).min(d.len()); d[i..e].iter_mut().for_each(|b| *b = r.below(256) as u8) }
                _ => { let (i, n) = (r.below(d.len()), r.below(9000)); let e = (i + n).min(d.len()); d.drain(i..e); }
            }
            let q = p.with_file_name(format!("{k}-{name}"));
            std::fs::write(&q, &d).unwrap();
            match open_audio(&q, 0, RATE as u32) {
                Ok(a) => {
                    let _ = a.wait_ready(a.frames());
                    let mut v = vec![0.0; 4096 * a.channels() as usize];
                    let mut at = 0;
                    while at < a.frames().min(1 << 20) {
                        a.read(at, &mut v);
                        assert!(v.iter().all(|x| x.is_finite() && x.abs() < 1e6), "{name} {k} at {at}");
                        at += 4096;
                    }
                    told += a.damage().len();
                }
                Err(_) => refused += 1,
            }
            std::fs::remove_file(&q).unwrap();
        }
    }
    println!("{told} places told, {refused} files refused");
    assert!(told > 10, "{told}");
}
