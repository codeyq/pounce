//! b-mend22: speed maps whose source jumps (a point that holds, then the next one far on or back), their pitch kept (as clips have it), are played:
//! the stretcher looks for onsets anew where the source jumps (it read before what it had looked at and fell, found by the random turnovers of
//! commands b_mend22_turnover).
use pn_audio::{Assets, MemAsset, OfflineMix};
use pn_base::*;
use pn_media::AudioAsset;
use pn_model::*;
use std::sync::Arc;

struct Noise;
impl Assets for Noise {
    fn get(&self, m: &MediaItem, stream: u32, rate: u32) -> Option<Arc<dyn AudioAsset>> {
        let a = m.info.audio.get(stream as usize)?;
        let n = (a.duration.secs() * rate as f64) as usize;
        let mut x = 0x9E37_79B9u32;
        let mut low = [0f32; 2];
        let mut v = Vec::with_capacity(n * 2);
        for i in 0..n {
            for l in low.iter_mut() {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                *l += ((x as f32 / u32::MAX as f32) * 2.0 - 1.0 - *l) * 0.1;
                // (beats: onsets to be found)
                v.push(*l * if i % (rate as usize / 4) < 400 { 1.0 } else { 0.3 })
            }
        }
        Some(Arc::new(MemAsset::new(rate, 2, v)))
    }
}
#[test]
fn speed_maps_that_jump_with_their_pitch_kept() {
    let mut bad = vec![];
    for (fr, sr) in [(FrameRate::new(25, 1), 48_000u32), (FrameRate::new(30000, 1001), 44_100), (FrameRate::new(24, 1), 96_000)] {
        for (what, pts) in [
            ("holds, then on", vec![(0, 100, Interp::Hold), (12, 400, Interp::Linear), (40, 450, Interp::Linear)]),
            ("holds, then back", vec![(0, 400, Interp::Hold), (12, 100, Interp::Linear), (40, 150, Interp::Linear)]),
            ("on, holds, on", vec![(0, 100, Interp::Linear), (10, 120, Interp::Hold), (20, 300, Interp::Bezier), (40, 330, Interp::Linear)]),
            ("eased far", vec![(0, 50, Interp::Bezier), (20, 450, Interp::Linear)]),
        ] {
            let mut p = Project::default();
            let dur = Time::SECOND * 20;
            let info = MediaInfo { duration: dur, audio: vec![AudioStream { codec: "pcm".into(), sample_rate: 48_000, channels: 2, duration: dur, ..Default::default() }], ..Default::default() };
            let m = p.add_media(MediaItem { name: "a".into(), path: "/mem/a.wav".into(), info, ..Default::default() });
            let remap = pts.iter().map(|(t, s, i)| RemapPoint { t: fr.from_frame(*t), src: fr.from_frame(*s), interp: *i, ..Default::default() }).collect();
            let c = Clip { id: p.new_id(), media: m, start: fr.from_frame(5), dur: fr.from_frame(40), remap, ..Default::default() };
            assert!(c.preserve_pitch);
            let t = Track { id: p.new_id(), kind: TrackKind::Audio, clips: vec![Arc::new(c)], ..Default::default() };
            let id = p.add_sequence(Sequence { rate: fr, sample_rate: sr, audio: vec![Arc::new(t)], ..Default::default() });
            let p = Arc::new(p);
            let s = p.seq(id).unwrap().clone();
            let got = std::panic::catch_unwind(|| {
                let mut x = OfflineMix::new(&p, &s, sr, Arc::new(Noise));
                let mut out = vec![0f32; sr as usize * 3 * 2];
                for (i, b) in out.chunks_mut(1024 * 2).enumerate() {
                    x.render(i as i64 * 1024, b).unwrap();
                }
                out
            });
            match got {
                Err(_) => bad.push(format!("{}/{} {sr}: {what}: the mixer fell", fr.num, fr.den)),
                Ok(v) => {
                    // (it sounds after the jump, and nothing is not a number)
                    let after = fr.from_frame(5 + 25).to_scale(sr as i64) as usize * 2;
                    let loud = v[after..after + sr as usize / 10].iter().fold(0f32, |m, x| m.max(x.abs()));
                    if v.iter().any(|x| !x.is_finite()) || loud < 0.01 {
                        bad.push(format!("{}/{} {sr}: {what}: loudest {loud} behind the jump", fr.num, fr.den))
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
