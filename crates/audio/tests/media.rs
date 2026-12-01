//! Real files through pn-media: opening in the background, conforming to the mix rate, sample position.
mod common;
use common::*;
use pn_audio::offline::{self, write_wav};
use pn_audio::{DeviceChoice, MediaAssets, OfflineMix, Player, PlayerConfig};
use pn_base::Time;
use pn_model::*;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[test]
fn a_file_of_another_rate_plays_in_place_and_clean() {
    let dir = std::env::temp_dir().join(format!("pn-audio-media-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    pn_base::set_cache_dir(Some(dir.join("cache")));
    // 44.1 kHz stereo: a tone on the left, an impulse at 1 s on the right
    let mut x = vec![0.0f32; 44100 * 3 * 2];
    for (i, f) in x.as_chunks_mut::<2>().0.iter_mut().enumerate() {
        f[0] = (0.5 * (std::f64::consts::TAU * 997.0 * i as f64 / 44100.0).sin()) as f32;
        f[1] = if i == 44100 { 0.9 } else { 0.0 };
    }
    let file = dir.join("tone.wav");
    write_wav(&file, 44100, 2, 32, &x).unwrap();
    let info = pn_media::probe(&file).unwrap();
    let mut r = Rig::new(1);
    let id = r.p.new_id();
    r.p.add_media(MediaItem { id, name: "tone".into(), path: file.to_string_lossy().into(), info, ..Default::default() });
    r.clip(0, id, 0.5, 2.5, 0.5);
    let (p, s) = r.snap();
    let assets = Arc::new(MediaAssets::default());
    assert!(offline::missing_media(&p, &s, SR, (0, i64::MAX / 4), &*assets).is_empty());
    let mut m = OfflineMix::new(&p, &s, SR, assets.clone());
    let mut y = vec![0.0f32; 48000 * 3 * 2];
    m.render(0, &mut y).unwrap();
    let (l, rr) = (left(&y), right(&y));
    assert!(peak(&l[..23990]) == 0.0, "nothing before the clip");
    // the tone is where it belongs: the difference to an ideal one is the error of the whole chain
    let err: Vec<f32> = (30000..140000).map(|i| l[i] - (0.5 * (std::f64::consts::TAU * 997.0 * i as f64 / 48000.0).sin()) as f32).collect();
    let snr = 20.0 * (0.5 / 2f64.sqrt() / rms(&err)).log10();
    assert!(snr > 110.0, "{snr} dB");
    let at = (0..rr.len()).max_by(|a, b| rr[*a].abs().total_cmp(&rr[*b].abs())).unwrap();
    assert_eq!(at, 48000);

    // a second cache: the first playback of a file nobody has opened yet
    pn_base::set_cache_dir(Some(dir.join("cache2")));
    let player =
        Player::new(PlayerConfig { device: DeviceChoice::Manual, ..Default::default() }, Arc::new(MediaAssets::default())).unwrap();
    player.set_project(&p, &s);
    player.play(Time::from_secs(1.0), 1.0);
    let t = Instant::now();
    while !player.is_playing() && t.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(1));
    }
    let mut z = vec![0.0f32; 1024];
    player.pump(&mut z, 1);
    assert!(rms(&left(&z)[256..]) > 0.2, "no hole at the start: {}", rms(&left(&z)[256..]));

    // a file that has gone is an error, not silence
    drop(m);
    std::fs::remove_file(&file).unwrap();
    let mut m = OfflineMix::new(&p, &s, SR, Arc::new(MediaAssets::default()));
    let e = m.render(0, &mut y).unwrap_err().to_string();
    assert!(e.contains("tone"), "{e}");
    assert_eq!(offline::missing_media(&p, &s, SR, (0, i64::MAX / 4), &MediaAssets::default()), vec![id]);
    std::fs::remove_dir_all(&dir).unwrap();
}
