//! aud-immersive-other: beds of PCM on layouts with heights, up to 22.2, in a file that says which channel is which loudspeaker: out and back, channel by channel.
mod common;
use common::*;
use pn_adm::{Item, Kind, Scene, Speaker};
use pn_audio::{objects, wide};
use pn_base::{Id, Taken};
use pn_model::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const N: usize = SR as usize;
fn assets(r: &Rig) -> Arc<dyn pn_audio::Assets> {
    Arc::new(TestAssets(r.assets.0.clone()))
}
fn written(r: &Rig, layout: &str, name: &str) -> (PathBuf, Scene) {
    let f = std::env::temp_dir().join(format!("pn-wide-{name}-{}.wav", std::process::id()));
    let (p, s) = r.snap();
    wide::write(&f, &p, &s, SR, (0, N as i64), 24, layout, None, assets(r), Taken::Replace, &mut |_| true).unwrap()
}
/// What a file says, and its channels.
fn read(f: &Path) -> (Scene, Vec<Vec<f32>>) {
    let found = pn_adm::file::read_file(f).unwrap();
    assert!(found.notes.is_empty(), "{:?}", found.notes);
    let (b, x) = (std::fs::read(f).unwrap(), found.format);
    let all: Vec<f32> = b[x.offset as usize..(x.offset + x.len) as usize].as_chunks::<3>().0.iter().map(|c| i32::from_le_bytes([0, c[0], c[1], c[2]]) as f32 / 2147483648.0).collect();
    (found.scene.unwrap(), (0..x.channels).map(|c| all.iter().skip(c).step_by(x.channels).copied().collect()).collect())
}
/// The timeline that a programme is here (as `audio_bus op=objects media=` makes it).
fn timeline(s: &Scene, channels: &[Vec<f32>]) -> Rig {
    let mut r = Rig::new(0);
    let m = r.media(channels.len() as u32, (0..N).flat_map(|i| channels.iter().map(move |c| c[i])).collect());
    let mut n = 5000;
    let (main, tracks) = objects::tracks(s, channels.len(), m, &mut || {
        n += 1;
        n
    });
    let q = r.seq_mut();
    q.main_format = main;
    for (i, (name, format, clip)) in tracks.into_iter().enumerate() {
        q.audio.push(Arc::new(Track { id: 10 + i as Id, kind: TrackKind::Audio, name, clips: vec![Arc::new(clip)], feed: Feed { format, ..Default::default() }, ..Default::default() }));
    }
    r
}
fn bed(of: Vec<Speaker>) -> Scene {
    let item = Item { name: "Bed".into(), start: 0, end: N as u64, gain: 1.0, importance: 10, content: Default::default(), tracks: (0..of.len()).collect(), kind: Kind::Bed { speakers: of } };
    Scene { name: "S".into(), rate: SR, frames: N as u64, loudness: None, items: vec![item] }
}
/// Every layout: what is in each channel is in the channel of the same loudspeaker when it has been a timeline and is written again.
#[test]
fn every_layout_goes_out_and_comes_back() {
    for (layout, ..) in wide::LAYOUTS {
        let of = wide::speakers(layout).unwrap();
        let x: Vec<Vec<f32>> = (0..of.len()).map(|i| noise(100 + i as u64, 0.02 + 0.002 * i as f32, N)).collect();
        let r = timeline(&bed(of.clone()), &x);
        let (f, said) = written(&r, layout, layout);
        let (s, y) = read(&f);
        std::fs::remove_file(&f).unwrap();
        assert_eq!((s.items.len(), y.len(), said.items.len()), (1, of.len(), 1), "{layout}");
        let Kind::Bed { speakers } = &s.items[0].kind else { panic!("{layout}: no bed") };
        assert_eq!((speakers, &s.items[0].tracks), (&of, &(0..of.len()).collect::<Vec<_>>()), "{layout}");
        // (two effect channels are one main output's: the second is heard with the first)
        let lfe: Vec<usize> = of.iter().enumerate().filter(|s| s.1.lfe()).map(|s| s.0).collect();
        for (c, s) in of.iter().enumerate() {
            let want: Vec<f32> = match lfe.iter().position(|l| *l == c) {
                Some(0) if lfe.len() == 2 => x[lfe[0]].iter().zip(&x[lfe[1]]).map(|(a, b)| a + b).collect(),
                Some(1) => vec![0.0; N],
                _ => x[c].clone(),
            };
            let off = (1000..N - 1000).map(|i| (y[c][i] - want[i]).abs()).fold(0.0, f32::max);
            assert!(off < 2e-4, "{layout} {s:?}: {off}");
        }
    }
}
/// A timeline in stereo with objects: its left and right are the loudspeakers at 30 degrees, what is overhead is overhead, what moves goes from one to the next.
#[test]
fn a_timeline_on_22_2() {
    let mut r = Rig::new(3);
    let of = wide::speakers("22.2").unwrap();
    let at = |l: &str| of.iter().position(|s| s.label() == l).unwrap();
    let (a, b) = (noise(1, 0.05, N), noise(2, 0.05, N));
    let m = r.media(2, a.iter().zip(&b).flat_map(|(a, b)| [*a, *b]).collect());
    r.clip(0, m, 0.0, 1.0, 0.0);
    let t = noise(3, 0.1, N);
    let m = r.mono(t.clone());
    let c = r.clip(1, m, 0.0, 1.0, 0.0);
    r.clip_audio(c, &[("field_on", 1.0), ("field_azimuth", 0.0), ("field_elevation", 90.0), ("field_spread", 0.0)]);
    let m = r.mono(noise(4, 0.1, N));
    let c = r.clip(2, m, 0.0, 1.0, 0.0);
    r.clip_audio(c, &[("field_on", 1.0), ("field_azimuth", 135.0), ("field_elevation", 0.0), ("field_spread", 0.0)]);
    let (f, _) = written(&r, "22.2", "stereo");
    let (_, y) = read(&f);
    std::fs::remove_file(&f).unwrap();
    let level = |l: &str| db(rms(&y[at(l)][1000..N - 1000]));
    let same = |l: &str, x: &[f32], g: f32| (1000..N - 1000).map(|i| (y[at(l)][i] - g * x[i]).abs()).fold(0.0, f32::max);
    assert!(same("M+030", &a, 1.0) < 2e-4 && same("M-030", &b, 1.0) < 2e-4, "{} {}", same("M+030", &a, 1.0), same("M-030", &b, 1.0));
    // (one sound is as loud as it is in two loudspeakers)
    assert!(same("T+000", &t, 2f32.sqrt()) < 3e-4, "{}", same("T+000", &t, 2f32.sqrt()));
    assert!((level("M+135") - db(rms(&noise(4, 0.1, N))) - 3.01).abs() < 0.1, "{}", level("M+135"));
    let used = ["M+030", "M-030", "T+000", "M+135"];
    for s in of.iter().filter(|s| !used.contains(&s.label())) {
        assert!(level(s.label()) < -90.0, "{s:?} {}", level(s.label()));
    }
    // it moves from the front to the left: the one in the middle of the way is loudest in the middle of the time
    let sch = schemas::clip_audio();
    let k = [pn_model::Keyframe::new(pn_base::Time::ZERO, 0.0), pn_model::Keyframe::new(pn_base::Time::from_secs(1.0), 90.0)].to_vec();
    let q = r.seq_mut();
    let cl = Arc::make_mut(&mut Arc::make_mut(&mut q.audio[2]).clips[0]);
    cl.audio.set_keys(sch, "field_azimuth", k).unwrap();
    let (f, _) = written(&r, "22.2", "moves");
    let (_, y) = read(&f);
    std::fs::remove_file(&f).unwrap();
    let when = |l: &str| (0..10).max_by(|i, j| rms(&y[at(l)][i * N / 10..(i + 1) * N / 10]).total_cmp(&rms(&y[at(l)][j * N / 10..(j + 1) * N / 10]))).unwrap();
    assert!(when("M+000") == 0 && (5..=7).contains(&when("M+060")) && when("M+090") == 9, "{} {} {}", when("M+000"), when("M+060"), when("M+090"));
}
#[test]
fn a_layout_that_is_none() {
    let r = Rig::new(1);
    let (p, s) = r.snap();
    let e = wide::Wide::new(&p, &s, SR, (0, 4800), assets(&r), "30.2").err().unwrap();
    assert!(format!("{e:#}").contains("22.2"), "{e:#}");
}
/// Beside a renderer of others (EBU ADM Renderer, ITU-R BS.2127; crates/adm/tests/data/ear.json says how the numbers were made): a sound is as loud, and comes from
/// where it comes from there.
#[test]
fn panned_as_others_do() {
    let f = concat!(env!("CARGO_MANIFEST_DIR"), "/../adm/tests/data/ear.json");
    let d: serde_json::Value = serde_json::from_slice(&std::fs::read(f).unwrap()).unwrap();
    let mut seen = 0;
    for (layout, theirs) in [("5.1.4", "4+5+0"), ("7.1.4", "4+7+0")] {
        let of = wide::speakers(layout).unwrap();
        let p = wide::Panner::new(&of).unwrap();
        for x in d["places"].as_array().unwrap() {
            let v = |k: &str| x[k].as_f64().unwrap();
            // (how wide and how near a sound is, is a matter of taste)
            if v("distance") != 1.0 || v("width") > 0.0 {
                continue;
            }
            seen += 1;
            let want: Vec<f64> = x[theirs].as_array().unwrap().iter().map(|g| g.as_f64().unwrap() / v("gain")).collect();
            let got = p.gains(v("azimuth"), v("elevation"));
            let power = |g: &[f64]| g.iter().map(|g| g * g).sum::<f64>();
            let to = |g: &[f64]| {
                let mut s = [0.0f64; 3];
                for (g, l) in g.iter().zip(&of).filter(|x| !x.1.lfe()) {
                    let (a, e) = (l.place().0.to_radians(), l.place().1.to_radians());
                    let u = [e.cos() * a.cos(), e.cos() * a.sin(), e.sin()];
                    (0..3).for_each(|i| s[i] += g * g * u[i]);
                }
                let n = s.iter().map(|v| v * v).sum::<f64>().sqrt();
                s.map(|v| v / n)
            };
            let (a, b) = (to(&got), to(&want));
            let off = (0..3).map(|i| a[i] * b[i]).sum::<f64>().clamp(-1.0, 1.0).acos().to_degrees();
            let level = 10.0 * (power(&got) / power(&want)).log10();
            println!("{layout} {:6.1} {:6.1}: {off:.1} degrees, {level:+.2} dB", v("azimuth"), v("elevation"));
            assert!(level.abs() < 0.2 && off < 12.0, "{layout} {} {}: {off:.1} degrees, {level:.2} dB: {got:.2?} {want:.2?}", v("azimuth"), v("elevation"));
        }
    }
    assert!(seen >= 12, "{seen}");
    // what is below a loudspeaker of the middle comes from that one
    let of = wide::speakers("7.1.4").unwrap();
    let g = wide::Panner::new(&of).unwrap().gains(-135.0, -20.0);
    assert!(g[of.iter().position(|s| s.label() == "M-135").unwrap()] > 0.99, "{g:.2?}");
}
