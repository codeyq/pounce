//! aud-objects: a timeline as a bed and objects in a file of the Audio Definition Model, and back: what is said of every object is where it is, and what is heard
//! of the file is what was heard of the timeline.
mod common;
use common::*;
use pn_adm::Kind;
use pn_audio::{OfflineMix, objects};
use pn_base::{Taken, Time};
use pn_model::*;
use std::sync::Arc;

const N: usize = 3 * SR as usize;
fn put(r: &mut Rig, clip: pn_base::Id, at: [f32; 3]) {
    r.clip_audio(clip, &[("field_on", 1.0), ("field_azimuth", at[0]), ("field_elevation", at[1]), ("field_spread", at[2])]);
}
fn assets(r: &Rig) -> Arc<dyn pn_audio::Assets> {
    Arc::new(TestAssets(r.assets.0.clone()))
}
/// All channels of the main output.
fn bed(r: &Rig, n: usize) -> Vec<f32> {
    let (p, s) = r.snap();
    let mut out = vec![0.0; n * s.main_format.channels()];
    OfflineMix::new(&p, &s, SR, assets(r)).render_bed(0, &mut out).unwrap();
    out
}
fn written(r: &Rig, name: &str) -> std::path::PathBuf {
    let f = std::env::temp_dir().join(format!("pn-objects-{name}-{}.wav", std::process::id()));
    let (p, s) = r.snap();
    objects::write(&f, &p, &s, SR, (0, N as i64), 24, None, assets(r), Taken::Replace, &mut |_| true).unwrap().0
}
/// A timeline made of such a file.
fn opened(f: &std::path::Path) -> (Rig, pn_adm::Scene) {
    let found = pn_adm::file::read_file(f).unwrap();
    assert!(found.notes.is_empty(), "{:?}", found.notes);
    let (b, x) = (std::fs::read(f).unwrap(), found.format);
    let data: Vec<f32> = b[x.offset as usize..(x.offset + x.len) as usize].as_chunks::<3>().0.iter().map(|c| i32::from_le_bytes([0, c[0], c[1], c[2]]) as f32 / 2147483648.0).collect();
    let scene = found.scene.unwrap();
    let mut r = Rig::new(0);
    let m = r.media(x.channels as u32, data);
    let mut n = 5000;
    let (main, tracks) = objects::tracks(&scene, x.channels, m, &mut || {
        n += 1;
        n
    });
    let s = r.seq_mut();
    s.main_format = main;
    for (i, (name, format, clip)) in tracks.into_iter().enumerate() {
        s.audio.push(Arc::new(Track { id: 10 + i as pn_base::Id, kind: TrackKind::Audio, name, clips: vec![Arc::new(clip)], feed: Feed { format, ..Default::default() }, ..Default::default() }));
    }
    (r, scene)
}
/// A bed, a point that stands still, one that moves, and two channels side by side.
fn scene(main: ChannelFormat) -> Rig {
    let mut r = Rig::new(4);
    r.seq_mut().main_format = main;
    // (objects are heard on the loudspeakers of their track)
    (1..4).for_each(|i| r.track_mut(i).feed.format = main);
    let m = r.media(2, stereo_noise(1, 0.05, N));
    r.clip(0, m, 0.0, 3.0, 0.0);
    let m = r.mono(noise(2, 0.1, N));
    let still = r.clip(1, m, 0.5, 2.0, 0.5);
    put(&mut r, still, [40.0, 25.0, 30.0]);
    r.clip_audio(still, &[("volume", -6.0)]);
    let m = r.mono(noise(3, 0.1, N));
    let moves = r.clip(2, m, 0.0, 3.0, 0.0);
    put(&mut r, moves, [0.0, 10.0, 0.0]);
    r.edit(moves, |c| {
        let k = |t: f64, v: f32| Keyframe::new(Time::from_secs(t), v);
        c.audio.set_keys(schemas::clip_audio(), "field_azimuth", vec![k(0.5, -60.0), k(2.0, 90.0)]).unwrap();
    });
    let m = r.media(2, stereo_noise(4, 0.1, N));
    let wide = r.clip(3, m, 1.0, 2.0, 0.0);
    put(&mut r, wide, [-90.0, 0.0, 60.0]);
    r
}

#[test]
fn what_is_heard_of_the_file_is_what_was_heard() {
    let null = |main: ChannelFormat, of: &[usize], items: usize| {
        let mut r = scene(main);
        (0..4).filter(|i| !of.contains(i)).for_each(|i| r.track_mut(i).muted = true);
        let f = written(&r, &format!("{}-{of:?}", main.id()));
        let (back, s) = opened(&f);
        std::fs::remove_file(&f).unwrap();
        assert_eq!((s.items.len(), back.p.seq(back.seq).unwrap().main_format), (items, main), "{:?}", s.items.iter().map(|i| &i.name).collect::<Vec<_>>());
        let null = null_db(&bed(&r, N), &bed(&back, N));
        println!("{} {of:?}: {null:.1} dB", main.id());
        null
    };
    let (two, five, seven) = (ChannelFormat::Stereo, ChannelFormat::Surround51, ChannelFormat::Surround71);
    // the bed to the steps of 24 bits, an object too, also one that moves; where a clip begins and ends in the middle its edge is in the sound, and made again
    assert!(null(two, &[0], 1) < -110.0 && null(five, &[0], 1) < -110.0 && null(seven, &[0], 1) < -110.0);
    assert!(null(seven, &[2], 1) < -110.0 && null(seven, &[1], 1) < -45.0);
    // two channels are two objects beside each other: nearly the same (on two loudspeakers such a sound at the side is another one)
    assert!(null(seven, &[3], 2) < -33.0);
    assert!(null(seven, &[0, 1, 2, 3], 5) < -38.0 && null(five, &[0, 1, 2, 3], 5) < -35.0 && null(two, &[0, 1, 2], 3) < -45.0);
}
#[test]
fn every_object_says_where_it_is_and_when() {
    let mut r = scene(ChannelFormat::Surround71);
    for (i, role) in ["dialogue", "music", "ambience"].into_iter().enumerate() {
        let id = r.p.seq(r.seq).unwrap().audio[i + 1].clips[0].id;
        r.edit(id, |c| c.role = role.into());
    }
    let f = written(&r, "where");
    let (back, s) = opened(&f);
    std::fs::remove_file(&f).unwrap();
    let Kind::Bed { speakers } = &s.items[0].kind else { panic!("{:?}", s.items[0]) };
    assert_eq!(speakers.iter().map(|s| s.label()).collect::<Vec<_>>(), ["M+030", "M-030", "M+000", "LFE", "M+090", "M-090", "M+135", "M-135"]);
    let of = |i: usize| {
        let Kind::Object { blocks } = &s.items[i].kind else { panic!("{:?}", s.items[i]) };
        blocks
    };
    // (its clip is 2 s long, half a second in)
    let still = of(1);
    assert_eq!((s.items[1].start, s.items[1].end, still.len()), (24000, 120000, 1));
    assert!((still[0].azimuth, still[0].elevation, still[0].width) == (40.0, 25.0, 30.0), "{still:?}");
    let moves = of(2);
    let at = |n: u64| {
        // where it is at a sample: the place of the block before, on its way to that of this one
        let i = moves.iter().position(|b| n < b.at + b.dur).unwrap();
        let b = moves[i];
        let from = if i == 0 || b.jump.is_some() { b.azimuth } else { moves[i - 1].azimuth };
        from + (b.azimuth - from) * (n - b.at) as f64 / b.dur as f64
    };
    for (n, want) in [(0, -60.0), (20000, -60.0), (60000, 15.0), (84000, 65.0), (97000, 90.0), (143999, 90.0)] {
        assert!((at(n) - want).abs() < 2.6, "{n}: {} of {want}", at(n));
    }
    // what they are is said too: the roles of their clips
    assert_eq!(s.items.iter().map(|i| i.content).collect::<Vec<_>>(), [pn_adm::Content::Unsaid, pn_adm::Content::Dialogue, pn_adm::Content::Music, pn_adm::Content::Effect, pn_adm::Content::Effect]);
    assert_eq!(back.p.seq(back.seq).unwrap().audio.iter().map(|t| t.clips[0].role.as_str()).collect::<Vec<_>>(), ["", "dialogue", "music", "sfx", "sfx"]);
    // left and right of what is wide: 30 degrees on either side of what is to the right
    for (i, want) in [(3, -60.0), (4, -120.0)] {
        assert!((of(i)[0].azimuth - want).abs() < 0.01 && of(i)[0].width == 0.0, "{:?}", of(i));
    }
}
/// What is above the loudspeakers of a main output here comes as objects that stay where those are.
#[test]
fn a_bed_with_height_is_heard() {
    let speakers = pn_adm::Speaker::layout("4+7+0").unwrap();
    let item = pn_adm::Item { name: "Bed".into(), start: 0, end: 48000, gain: 1.0, importance: 10, content: Default::default(), tracks: (0..12).collect(), kind: Kind::Bed { speakers: speakers.clone() } };
    let s = pn_adm::Scene { name: "S".into(), rate: SR, frames: 48000, loudness: None, items: vec![item] };
    let mut r = Rig::new(0);
    let x = noise(9, 0.1, 48000);
    // sound in the one that is up on the left in front alone
    let k = speakers.iter().position(|s| s.label() == "U+045").or(speakers.iter().position(|s| s.label() == "U+030")).unwrap();
    let m = r.media(12, x.iter().flat_map(|v| (0..12).map(move |c| if c == k { *v } else { 0.0 })).collect());
    let mut n = 5000;
    let (main, tracks) = objects::tracks(&s, 12, m, &mut || {
        n += 1;
        n
    });
    assert_eq!((main, tracks.len()), (ChannelFormat::Surround71, 5));
    for (i, (name, format, clip)) in tracks.into_iter().enumerate() {
        r.seq_mut().audio.push(Arc::new(Track { id: 10 + i as pn_base::Id, kind: TrackKind::Audio, name, clips: vec![Arc::new(clip)], feed: Feed { format, ..Default::default() }, ..Default::default() }));
    }
    r.seq_mut().main_format = main;
    let y = bed(&r, 48000);
    let level: Vec<f64> = (0..8).map(|c| rms(&y.iter().skip(c).step_by(8).copied().collect::<Vec<_>>())).collect();
    let all = level.iter().map(|v| v * v).sum::<f64>().sqrt();
    assert!((db(all) - db(rms(&x))).abs() < 1.0, "{} of {}", db(all), db(rms(&x)));
    assert!(level[0] > 2.0 * level[1] && level[0] > 2.0 * level[7], "{level:?}");
}
/// Beside a renderer of others (EBU ADM Renderer, ITU-R BS.2127; crates/adm/tests/data/ear.json says how the numbers were made): an object is as loud here, and
/// comes from where it comes from there. (That one pans between two or three loudspeakers; here a field is decoded, so more of them have a part.)
#[test]
fn objects_come_from_where_others_hear_them() {
    let f = concat!(env!("CARGO_MANIFEST_DIR"), "/../adm/tests/data/ear.json");
    let d: serde_json::Value = serde_json::from_slice(&std::fs::read(f).unwrap()).unwrap();
    let az = [30.0f64, -30.0, 0.0, 0.0, 110.0, -110.0];
    let (mut most, mut loud, mut seen) = (0.0f64, 0.0f64, 0);
    for p in d["places"].as_array().unwrap() {
        let v = |k: &str| p[k].as_f64().unwrap();
        let want: Vec<f64> = p["0+5+0"].as_array().unwrap().iter().map(|g| g.as_f64().unwrap()).collect();
        // (what is above or wide comes from there in other ways on a ring of loudspeakers)
        if v("distance") != 1.0 || v("elevation").abs() > 1.0 || v("width") > 0.0 {
            continue;
        }
        seen += 1;
        let mut r = Rig::new(1);
        r.seq_mut().main_format = ChannelFormat::Surround51;
        r.track_mut(0).feed.format = ChannelFormat::Surround51;
        let m = r.mono(vec![0.25; 9600]);
        let c = r.clip(0, m, 0.0, 0.2, 0.0);
        put(&mut r, c, [v("azimuth") as f32, v("elevation") as f32, 0.0]);
        let y = bed(&r, 9600);
        let got: Vec<f64> = (0..6).map(|k| y[6 * 4800 + k] as f64 / 0.25 / std::f64::consts::SQRT_2 * v("gain")).collect();
        let power = |g: &[f64]| g.iter().map(|g| g * g).sum::<f64>();
        let to = |g: &[f64]| {
            let s = |f: fn(f64) -> f64| g.iter().zip(&az).enumerate().filter(|(k, _)| *k != 3).map(|(_, (g, a))| g * g * f(a.to_radians())).sum::<f64>();
            s(f64::sin).atan2(s(f64::cos)).to_degrees()
        };
        let off = (to(&got) - to(&want) + 180.0).rem_euclid(360.0) - 180.0;
        let level = 10.0 * (power(&got) / power(&want)).log10();
        println!("{:6.1}: {:6.1} there {:6.1}, {level:+.2} dB", v("azimuth"), to(&got), to(&want));
        (most, loud) = (most.max(off.abs()), loud.max(level.abs()));
    }
    assert!(seen >= 5 && loud < 0.5 && most < 15.0, "{seen}: {loud:.2} dB, {most:.1} degrees");
}
