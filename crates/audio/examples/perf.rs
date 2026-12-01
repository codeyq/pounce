//! CPU cost of the standard load: 32 stereo clips on 16 tracks, EQ + compressor on every track, master limiter, 48 kHz / 512 frames.
//! `cargo run --release -p pn-audio --example perf`
use pn_audio::dsp::math::Rng;
use pn_audio::{Assets, MemAsset, Mixer, RenderOpts};
use pn_base::{Id, Time};
use pn_media::AudioAsset;
use pn_model::*;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

struct Map(HashMap<Id, Arc<dyn AudioAsset>>);
impl Assets for Map {
    fn get(&self, m: &MediaItem, _: u32, _: u32) -> Option<Arc<dyn AudioAsset>> {
        self.0.get(&m.id).cloned()
    }
}

fn main() {
    let secs = 30.0;
    let mut p = Project { next_id: 1000, ..Default::default() };
    let mut assets = HashMap::new();
    let mut rng = Rng(1);
    let mut ids = vec![];
    for _ in 0..8 {
        let id = p.new_id();
        let mut lp = 0.0f32;
        let d: Vec<f32> = (0..(48000.0 * secs) as usize * 2)
            .map(|_| {
                lp += (rng.gauss() * 0.3 - lp) * 0.2;
                lp
            })
            .collect();
        p.add_media(MediaItem { id, path: format!("/m/{id}"), ..Default::default() });
        assets.insert(id, Arc::new(MemAsset::new(48000, 2, d)) as Arc<dyn AudioAsset>);
        ids.push(id);
    }
    let sch = schemas::track_audio();
    let mut s = Sequence { id: 1, ..Default::default() };
    for t in 0..16u64 {
        let mut tr = Track { id: 10 + t, kind: TrackKind::Audio, ..Default::default() };
        // two overlapping clips per track through a long crossfade: 32 clips sounding
        for c in 0..2u64 {
            let id = p.new_id();
            let half = Time::from_secs(secs / 2.0);
            let mut clip = Clip {
                id,
                media: ids[((t + c) % 8) as usize],
                start: half * c as i64,
                dur: half,
                src_in: Time::from_secs(if c == 1 { 15.0 } else { 0.0 }),
                ..Default::default()
            };
            if c == 1 {
                clip.head =
                    Some(Transition { kind: "audio_fade".into(), dur: Time::from_secs(secs - 1.0), align: 0.5, ..Default::default() });
            }
            tr.clips.push(Arc::new(clip));
        }
        for (k, v) in [
            ("eq_on", 1.0),
            ("eq2_gain", 3.0),
            ("eq3_gain", -4.0),
            ("eq4_gain", 2.5),
            ("eq5_gain", 5.0),
            ("comp_on", 1.0),
            ("comp_threshold", -24.0),
            ("comp_ratio", 4.0),
            ("volume", -10.0),
        ] {
            tr.audio.set_f(sch, k, v).unwrap();
        }
        s.audio.push(Arc::new(tr));
    }
    s.master.set_f(sch, "lim_on", 1.0).unwrap();
    p.add_sequence(s);
    let p = Arc::new(p);
    let s = p.seq(1).unwrap().clone();
    let assets = Map(assets);
    for (name, o) in [("realtime", RenderOpts::default()), ("realtime, no meters", RenderOpts { meters: false, ..Default::default() })] {
        let n = (48000.0 * (secs - 2.0)) as usize / 512;
        // the same blocks several times: the fastest run of each is what it costs when nothing else interferes
        let (mut best, mut wall) = (vec![f64::MAX; n], f64::MAX);
        let mut out = vec![0.0f32; 1024];
        for _ in 0..6 {
            let mut m = Mixer::new(48000);
            m.set_project(&p, &s, &o);
            let t0 = Instant::now();
            for (k, b) in best.iter_mut().enumerate() {
                m.prefetch(&p, 96000, &assets, &o);
                let t = Instant::now();
                m.render(&p, &s, k as i64 * 512, &mut out, &assets, &o);
                // the first block includes the seek
                *b = b.min(t.elapsed().as_secs_f64());
            }
            wall = wall.min(t0.elapsed().as_secs_f64());
        }
        let audio = (n - 1) as f64 * 512.0 / 48000.0;
        let cpu: f64 = best[1..].iter().sum();
        println!(
            "{name}: {:.2} % of one core ({:.0}x realtime; wall clock {:.2} %), worst block {:.0} us of {:.0} us, seek {:.1} ms, peak {:.2}",
            100.0 * cpu / audio,
            audio / cpu,
            100.0 * wall / audio,
            best[1..].iter().fold(0.0f64, |m, v| m.max(*v)) * 1e6,
            512.0 / 48000.0 * 1e6,
            best[0] * 1e3,
            out.iter().fold(0.0f32, |m, v| m.max(v.abs()))
        );
    }
    let o = RenderOpts::offline();
    let mut m = Mixer::new(48000);
    let mut out = vec![0.0f32; 48000 * 2 * (secs as usize - 2)];
    let t = Instant::now();
    m.render(&p, &s, 0, &mut out, &assets, &o);
    println!("offline parallel: {:.0}x realtime", (secs - 2.0) / t.elapsed().as_secs_f64());
}
