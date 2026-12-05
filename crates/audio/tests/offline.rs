//! Offline rendering: bounce, stems, missing media.
mod common;
use common::*;
use pn_audio::{Mixer, RenderOpts, offline};
use pn_base::{Taken, Time};
use pn_model::{AudioStream, MediaInfo, MediaItem, VideoStream};
use std::sync::Arc;

#[test]
fn stems_sum_to_the_mix_and_bounce_matches() {
    let mut r = Rig::new(3);
    let (a, b) = (r.media(2, music(1, 48000 * 3)), r.mono(noise(2, 0.05, 48000 * 3)));
    r.clip(0, a, 0.2, 2.0, 0.1);
    r.clip(1, b, 0.0, 2.5, 0.0);
    r.strip(1, &[("pan", 40.0), ("volume", -6.0), ("duck_on", 1.0)]);
    r.track_mut(2).muted = true;
    let (p, s) = r.snap();
    let mix = offline::render_range(&p, &s, SR, (0, 96000), &r.assets, &Rig::opts(), &mut |_| true).unwrap();
    let stems = offline::render_stems(&p, &s, SR, (0, 96000), &r.assets, &mut |_| true).unwrap();
    assert_eq!(stems.len(), 3);
    let sum: Vec<f32> = (0..mix.len()).map(|i| stems.iter().map(|x| x.1[i]).sum()).collect();
    assert!(max_diff(&mix, &sum) < 1e-6);
    assert!(peak(&stems[2].1) == 0.0);
    let f = std::env::temp_dir().join(format!("pn-audio-bounce-{}.wav", std::process::id()));
    let rep = offline::bounce_wav((&f, Taken::Replace), &p, &s, SR, (0, 96000), 32, &r.assets, &mut |_| true).unwrap();
    let bytes = std::fs::read(&f).unwrap();
    std::fs::remove_file(&f).unwrap();
    let d = bytes.windows(4).position(|w| w == b"data").unwrap() + 8;
    let y: Vec<f32> = bytes[d..].as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect();
    assert_eq!(y, mix);
    assert!((rep.peak - 20.0 * peak(&mix).log10()).abs() < 1e-3 && rep.true_peak >= rep.peak - 0.01 && rep.clipped == 0);
    let mut m = pn_audio::OfflineMix::new(&p, &s, SR, Arc::new(TestAssets(r.assets.0.clone())));
    let mut z = vec![0.0; 96000 * 2];
    for (k, c) in z.chunks_mut(1111 * 2).enumerate() {
        m.render(k as i64 * 1111, c).unwrap();
    }
    assert_eq!(max_diff(&z, &mix), 0.0);
}

/// Conforms half way, then fails.
struct Broken;
impl pn_media::AudioAsset for Broken {
    fn sample_rate(&self) -> u32 {
        SR
    }
    fn channels(&self) -> u32 {
        1
    }
    fn frames(&self) -> i64 {
        96000
    }
    fn ready(&self) -> i64 {
        48000
    }
    fn read(&self, _: i64, out: &mut [f32]) {
        out.fill(0.0)
    }
    fn wait_ready(&self, up_to: i64) -> pn_base::Result<()> {
        pn_base::ensure!(up_to <= 48000, "packet 99 is damaged");
        Ok(())
    }
    fn peaks(&self, _: u32, _: u32, _: i64, _: i64, _: &mut Vec<[f32; 2]>) {}
    fn peak_levels(&self) -> u32 {
        1
    }
}
#[test]
fn exports_with_unreadable_media_fail_loudly() {
    let mut r = Rig::new(1);
    let a = r.mono(noise(1, 0.1, 96000));
    r.clip(0, a, 0.0, 2.0, 0.0);
    r.assets.0.insert(a, Arc::new(Broken));
    let (p, s) = r.snap();
    let name = format!("m{a}");
    let mut m = pn_audio::OfflineMix::new(&p, &s, SR, Arc::new(TestAssets(r.assets.0.clone())));
    let mut x = vec![0.0; 9600];
    m.render(0, &mut x).unwrap();
    let e = m.render(62000, &mut x).unwrap_err().to_string();
    assert!(e.contains(&name) && e.contains("packet 99"), "{e}");
    let f = std::env::temp_dir().join(format!("pn-audio-broken-{}.wav", std::process::id()));
    assert!(offline::bounce_wav((&f, Taken::Replace), &p, &s, SR, (0, 96000), 24, &r.assets, &mut |_| true).is_err());
    assert!(!f.exists(), "no half file stays behind");
    assert!(offline::render_range(&p, &s, SR, (0, 96000), &r.assets, &Rig::opts(), &mut |_| true).is_err());
    assert!(offline::render_stems(&p, &s, SR, (0, 96000), &r.assets, &mut |_| true).is_err());
    // realtime playback goes on with what there is
    let mut live = pn_audio::Mixer::new(SR);
    live.render(&p, &s, 62000, &mut x, &r.assets, &Default::default());
    assert!(live.take_fault().is_none());
}

#[test]
fn cancel_and_missing_media() {
    let mut r = Rig::new(1);
    let a = r.mono(noise(1, 0.1, 48000));
    r.clip(0, a, 0.0, 1.0, 0.0);
    let gone = r.p.new_id();
    r.p.add_media(pn_model::MediaItem { id: gone, path: "/nope.wav".into(), ..Default::default() });
    r.clip(0, gone, 1.0, 1.0, 0.0);
    let (p, s) = r.snap();
    assert_eq!(offline::missing_media(&p, &s, SR, (0, 96000), &r.assets), vec![gone]);
    // the cut at the out point: what comes behind it need not be there, and its neighbour in the limiter's look-ahead is no fault
    assert!(offline::missing_media(&p, &s, SR, (0, 48000), &r.assets).is_empty());
    let e = offline::render_range(&p, &s, SR, (0, 48000), &r.assets, &Rig::opts(), &mut |x| x < 0.3).unwrap_err();
    assert!(e.to_string().contains("cancelled"));
    let e = offline::render_range(&p, &s, SR, (0, 480000), &r.assets, &Rig::opts(), &mut |_| true).unwrap_err();
    assert!(e.to_string().contains("nope.wav"), "{e}");
}

/// B-37: a render asks for what the mixer reads and for nothing else.
#[test]
fn sound_that_is_not_heard_need_not_be_there() {
    use pn_base::Time;
    use pn_model::*;
    use std::sync::Arc;
    let mut r = Rig::new(2);
    let a = r.mono(noise(1, 0.1, 96000));
    r.clip(0, a, 0.0, 2.0, 0.0);
    let gone = r.p.new_id();
    r.p.add_media(MediaItem { id: gone, path: "/nope.wav".into(), ..Default::default() });
    r.clip(1, gone, 0.0, 1.0, 0.0);
    let all = (0, 96000);
    let (p, s) = r.snap();
    let missing = |p: &Arc<Project>, s: &Sequence, range: (i64, i64)| offline::missing_media(p, &Arc::new(s.clone()), SR, range, &r.assets);
    assert_eq!(missing(&p, &s, all), vec![gone]);
    let set = |f: &dyn Fn(&mut Vec<Track>)| {
        let mut q = (*s).clone();
        let mut t: Vec<Track> = q.audio.iter().map(|t| (**t).clone()).collect();
        f(&mut t);
        q.audio = t.into_iter().map(Arc::new).collect();
        q
    };
    // outside the range, muted, soloed away
    assert!(missing(&p, &s, (48000, 96000)).is_empty());
    assert!(missing(&p, &set(&|t| t[1].muted = true), all).is_empty());
    let solo = set(&|t| t[0].solo = true);
    assert!(missing(&p, &solo, all).is_empty());
    // what another track ducks to is read although it is not heard
    let ducked = set(&|t| {
        t[0].solo = true;
        t[0].audio.set_f(schemas::track_audio(), "duck_on", 1.0).unwrap();
        let of = t[1].id;
        pn_model::duck::set_source(&mut t[0].audio, Some(of));
    });
    assert_eq!(missing(&p, &ducked, all), vec![gone]);
    // the other angle of a multicam clip
    let mut p2 = (*p).clone();
    let inner = Sequence { id: 900, ..(*s).clone() };
    p2.add_sequence(inner);
    let clip = |angle: u32| Clip { id: 901, kind: ClipKind::Multicam, sequence: 900, angle, dur: Time::SECOND * 2, ..Default::default() };
    let cam = |angle: u32| Sequence { id: 902, audio: vec![Arc::new(Track { id: 903, kind: TrackKind::Audio, clips: vec![Arc::new(clip(angle))], ..Default::default() })], ..(*s).clone() };
    let p2 = Arc::new(p2);
    assert!(missing(&p2, &cam(0), all).is_empty());
    assert_eq!(missing(&p2, &cam(1), all), vec![gone]);
    // and the render itself goes through where the check lets it
    assert!(offline::render_range(&p, &Arc::new(solo), SR, all, &r.assets, &Rig::opts(), &mut |_| true).is_ok());
    let reads = offline::reads(&p2, &cam(0), SR, (4800, 9600));
    assert_eq!(reads.len(), 1);
    assert_eq!((reads[0].media, reads[0].at), (a, (4800, 9600)));
    assert!(reads[0].from <= 4800 && reads[0].to >= 9600 && reads[0].to < 9700, "{reads:?}");
}

/// Tones of generators: frequency, level and phase are exact wherever they are read from; bars have the level of their standard.
#[test]
fn tones_are_exact() {
    let tone = |generator: &str, set: &[(&str, f32)]| {
        let mut r = Rig::new(1);
        let m = r.mono(vec![0.0; 480]);
        let c = r.clip(0, m, 0.5, 3.0, 0.0);
        r.edit(c, |c| {
            (c.kind, c.media, c.generator) = (pn_model::ClipKind::Generator, 0, generator.into());
            for (id, v) in set {
                c.gen_params.set_f(pn_model::schemas::generator(generator).unwrap(), id, *v).unwrap()
            }
        });
        r
    };
    for (generator, set, hz, level) in [
        ("tone", vec![], 1000.0, -18.0),
        ("tone", vec![("hz", 440.0), ("level", -6.0)], 440.0, -6.0),
        ("smpte_bars", vec![], 1000.0, -20.0),
        ("ebu_bars", vec![], 1000.0, -18.0),
        ("bt2111_bars", vec![], 1000.0, -18.0),
    ] {
        let r = tone(generator, &set);
        let (from, n) = (48000i64, 48000usize);
        let x = r.render(from, n);
        assert!((db(peak(&x) as f64) - level).abs() < 0.01, "{generator}: {} dBFS", db(peak(&x) as f64));
        assert_eq!(left(&x), right(&x));
        let (f, _) = dominant(&left(&x));
        assert!((f - hz).abs() < 0.6, "{generator}: {f} Hz");
        // a second of it from the sine itself; the clip begins at half a second
        let amp = 10f64.powf(level / 20.0);
        for (i, v) in left(&x).iter().enumerate() {
            let t = (from as f64 + i as f64 - 24000.0) / 48000.0;
            assert!((*v as f64 - amp * (std::f64::consts::TAU * hz * t).sin()).abs() < 2e-5, "{generator} at {i}: {v}");
        }
        // pieces of any size are the same sound; before and after it there is silence
        assert_eq!(max_diff(&r.render_blocks(from, n, &[64, 333, 1024]), &x), 0.0);
        assert!(peak(&r.render(0, 23900)) == 0.0 && peak(&r.render(24000 + 3 * 48000 + 100, 4800)) == 0.0, "{generator}");
    }
}

/// A mix that misses sound is no mix: whatever reads it faster than real time is told what cannot be heard, and why, also when the file failed to
/// open a moment ago, when nothing is tried again. Playing goes on in silence.
#[test]
fn a_mix_that_misses_sound_is_refused() {
    use pn_audio::analysis::measure::measure_sequence;
    use pn_audio::{MediaAssets, OfflineMix};
    fn how(p: &std::path::Path, _: u32, rate: u32) -> pn_base::Result<std::sync::Arc<dyn pn_media::AudioAsset>> {
        match p.to_str() {
            Some("/good") => Ok(std::sync::Arc::new(pn_audio::MemAsset::new(rate, 2, vec![0.5; rate as usize * 2 * 4]))),
            _ => pn_base::bail!("the header of it makes no sense"),
        }
    }
    let streams = vec![AudioStream { channels: 2, sample_rate: SR, duration: Time::from_secs(4.0), ..Default::default() }];
    let video = vec![VideoStream::default()];
    let item = |name: &str, path: &str, offline: bool, audio: Vec<AudioStream>, video: Vec<VideoStream>| MediaItem { name: name.into(), path: path.into(), offline, info: MediaInfo { audio, video, duration: Time::from_secs(4.0), ..Default::default() }, ..Default::default() };
    for (bad, why) in [
        (item("broken.wav", "/broken", false, streams.clone(), vec![]), "the header of it makes no sense"),
        (item("away.wav", "/away", true, streams.clone(), vec![]), "it is offline; relink it"),
        (item("mute.mov", "/good", false, vec![], video.clone()), "it has no sound stream 1"),
    ] {
        let name = bad.name.clone();
        let mut r = Rig::new(2);
        let (good, b) = (r.p.new_id(), r.p.new_id());
        r.p.add_media(MediaItem { id: good, ..item("good.wav", "/good", false, streams.clone(), vec![]) });
        r.p.add_media(MediaItem { id: b, ..bad });
        r.clip(0, good, 0.0, 4.0, 0.0);
        r.clip(1, b, 2.0, 2.0, 0.0);
        let (p, s) = r.snap();
        let assets = std::sync::Arc::new(MediaAssets::opening_with(how));
        // twice: the second time nothing is opened again
        for again in [false, true] {
            let mut m = OfflineMix::new(&p, &s, SR, assets.clone());
            let mut x = vec![0f32; SR as usize * 2 * 4];
            let e = m.render(0, &mut x).unwrap_err().to_string();
            assert!(e.contains(&name) && e.contains(why), "{name} {again}: {e}");
            let e = measure_sequence(&p, &s, SR, (SR as i64, SR as i64 * 3), &*assets, &mut |_| true).unwrap_err().to_string();
            assert!(e.contains(&name) && e.contains(why), "{name} {again}: {e}");
            // where it is not heard, it is not missed
            let q = measure_sequence(&p, &s, SR, (0, SR as i64), &*assets, &mut |_| true).unwrap();
            assert!((q.peak - 20.0 * 0.5f32.log10()).abs() < 0.01, "{}", q.peak);
        }
        // playing goes on
        let mut live = Mixer::new(SR);
        let mut x = vec![0f32; 9600];
        live.render(&p, &s, SR as i64 * 5 / 2, &mut x, &*assets, &RenderOpts::default());
        assert!(live.take_fault().is_none(), "{name}");
    }
}
