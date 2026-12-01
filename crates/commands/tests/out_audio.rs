//! `out-audio` as far as it needs no encoder: sound alone at 96 kHz, whole, to the sample, with its low bits .
use pn_base::*;
use pn_model::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_engine::export::*;
use pn_media::{AudioAsset, AudioCodec};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const RATE: u32 = 96_000;
const SECS: usize = 3;
fn noise() -> Vec<f32> {
    let mut x = 0x1234_5678_9abcu64;
    (0..RATE as usize * SECS * 2)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            // 24 bits, well below full scale
            ((x >> 42) as i32 - (1 << 21)) as f32 / (1 << 23) as f32
        })
        .collect()
}
fn whole(p: &Path) -> (u32, Vec<f32>) {
    let a: Arc<dyn AudioAsset> = pn_media::open_audio(p, 0, RATE).unwrap();
    a.wait_ready(a.frames()).unwrap();
    let mut v = vec![0.0; a.frames() as usize * a.channels() as usize];
    a.read(0, &mut v);
    (pn_media::probe(p).unwrap().audio[0].sample_rate, v)
}
#[test]
fn sound_alone_at_96_khz() {
    let d: PathBuf =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/media/fixtures/out").join(format!("{}-out96", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let d = d.canonicalize().unwrap();
    set_cache_dir(Some(d.join("cache")));
    let src = d.join("noise.wav");
    pn_media::write_wav(&src, RATE, 2, 24, &noise()).unwrap();
    let app = App::new(Engine::new());
    let call = |tool: &str, a| app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
    call("media_import", json!({"paths": [src.to_string_lossy()]}));
    let m = *app.engine.doc.snapshot().media.keys().next().unwrap();
    call("timeline", json!({"op": "from_media", "name": "T", "media": [format!("media:{m}")]}));
    let s = app.engine.doc.snapshot().active().unwrap().clone();
    let want = noise();
    for (codec, bits, off) in [(AudioCodec::Pcm32f, 32, 0.0f32), (AudioCodec::Pcm24, 24, 1.01 / 8388608.0)] {
        let out = d.join(format!("o{bits}.wav"));
        let set = ExportSettings { kind: Kind::AudioOnly, audio: codec, sample_rate: RATE, audio_channels: 2, ..Default::default() };
        let id = app.engine.exporter.add(s.id, &out.to_string_lossy(), set, None).unwrap();
        let st = app.engine.exporter.wait(id, Duration::from_secs(900)).unwrap();
        assert_eq!(st.state, JobState::Done, "{}", st.error);
        let (rate, got) = whole(&out);
        assert_eq!((rate, got.len()), (RATE, want.len()), "{bits} bits");
        let worst = want.iter().zip(&got).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(worst <= off, "{bits} bits: off by {worst}");
        // not a file that was made at 48 kHz: neighbours of noise have nothing in common
        let even: f64 = got.chunks_exact(4).map(|c| ((c[0] - c[2]) as f64).powi(2)).sum();
        let power: f64 = got.iter().map(|v| (*v as f64).powi(2)).sum();
        assert!(even > power * 0.5, "the upper octave is gone");
    }
    drop(app);
    std::fs::remove_dir_all(&d).unwrap();
}
