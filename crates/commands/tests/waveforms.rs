//! aud-waveform as commands give it: the waveform of media as numbers (media_get fields=peaks) is that of the file, bounded and refused as the rest is;
//! audio_process op=renew throws away what is kept of a sound and makes it again, a rehearsal does nothing.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const N: usize = 48000 * 3 + 123;
struct Kit {
    app: Arc<App>,
    d: PathBuf,
    /// Interleaved samples of media 7.
    x: Vec<f32>,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.d);
    }
}
fn kit(name: &str, n: usize) -> Kit {
    let d = std::env::temp_dir().join(format!("pn-waveforms-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let mut s = 5u32;
    let x: Vec<f32> = (0..n * 2)
        .map(|i| {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((s >> 8) as f32 / (1 << 23) as f32 - 1.0) * (0.05 + 0.9 * ((i / 9000) as f32 * 0.7).sin().abs())
        })
        .collect();
    let f = d.join("a.wav");
    pn_audio::offline::write_wav(&f, 48000, 2, 32, &x).unwrap();
    let audio = vec![AudioStream { codec: "pcm".into(), channels: 2, sample_rate: 48000, layout: "stereo".into(), duration: Time::from_scale(n as i64, 48000), ..Default::default() }];
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    let item = |id: Id, name: &str, path: String, audio: Vec<AudioStream>, offline: bool| MediaItem { id, name: name.into(), path, offline, info: MediaInfo { duration: Time::SECOND * 3, audio, ..Default::default() }, ..Default::default() };
    let path = f.to_string_lossy().to_string();
    p.add_media(item(7, "a.wav", path.clone(), audio.clone(), false));
    p.add_media(item(8, "again.wav", path, audio.clone(), false));
    p.add_media(item(9, "mute.mov", f.to_string_lossy().into(), vec![], false));
    p.add_media(item(10, "gone.wav", d.join("gone.wav").to_string_lossy().into(), audio, true));
    p.active_sequence = p.add_sequence(Sequence { name: "T".into(), rate: FrameRate::new(25, 1), ..Default::default() });
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    Kit { app: App::new(e), d, x }
}
impl Kit {
    fn call(&self, tool: &str, v: Value) -> std::result::Result<Value, String> {
        self.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, v).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn ok(&self, tool: &str, v: Value) -> Value {
        self.call(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e}"))
    }
    #[track_caller]
    fn no(&self, tool: &str, v: Value, part: &str) {
        let before = self.app.project().media.len();
        let e = self.call(tool, v.clone()).map_or_else(|e| e, |o| panic!("{tool} {v} went through: {o}"));
        assert!(e.contains(part), "{tool} {v}: {e}");
        assert_eq!(self.app.project().media.len(), before);
    }
    /// Asked again until the sound is there.
    #[track_caller]
    fn peaks(&self, mut v: Value) -> Value {
        v["fields"] = json!(["peaks"]);
        let t = Instant::now();
        loop {
            let o = self.ok("media_get", v.clone())["items"][0]["peaks"].clone();
            if o["not_yet"].is_null() {
                return o;
            }
            let ready = o["ready"].as_f64().unwrap();
            assert!((0.0..1.0).contains(&ready) && o["bins"].is_null(), "{o}");
            assert!(t.elapsed() < Duration::from_secs(60), "{o}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    /// Lowest and highest sample between two frames, all channels.
    fn scan(&self, a: usize, b: usize) -> [f64; 2] {
        self.x[a * 2..b * 2].iter().fold([f64::MAX, f64::MIN], |m, v| [m[0].min(*v as f64), m[1].max(*v as f64)])
    }
    #[track_caller]
    fn same(&self, o: &Value, from: usize, to: usize, bins: usize) {
        let v = o["bins"].as_array().unwrap_or_else(|| panic!("{o}"));
        assert_eq!(v.len(), bins, "{o}");
        for (i, b) in v.iter().enumerate() {
            let edge = |i: usize| from + (to - from) * i / bins;
            let want = self.scan(edge(i), edge(i + 1));
            for k in 0..2 {
                assert!((b[k].as_f64().unwrap() - want[k]).abs() < 6e-5, "bin {i}: {b} {want:?}");
            }
        }
    }
}
#[test]
fn a_waveform_is_numbers() {
    let k = kit("numbers", N);
    let rev = k.ok("project_get", json!({}))["revision"].clone();
    let end = N as f64 / 48000.0;
    // all of it, a hundred bins; as many as are asked for; a stretch that begins and ends anywhere; single samples
    let o = k.peaks(json!({"ids": ["media:7"]}));
    k.same(&o, 0, N, 100);
    assert!((o["to_s"].as_f64().unwrap() - end).abs() < 1e-5 && o["from_s"] == 0.0 && o["damaged"].is_null(), "{o}");
    for bins in [1, 7, 200] {
        k.same(&k.peaks(json!({"ids": ["media:7"], "bins": bins})), 0, N, bins);
    }
    let (a, b) = (30_011usize, 100_357usize);
    let at = |n: usize| n as f64 / 48000.0;
    k.same(&k.peaks(json!({"ids": ["media:7"], "bins": 33, "from": at(a), "to": at(b)})), a, b, 33);
    k.same(&k.peaks(json!({"ids": ["media:7"], "bins": 150, "from": at(1000), "to": at(1000 + 255)})), 1000, 1255, 150);
    k.same(&k.peaks(json!({"ids": ["media:7"], "bins": 100, "from": at(500), "to": at(540)})), 500, 540, 40);
    k.same(&k.peaks(json!({"ids": ["media:7"], "bins": 10, "from": at(a)})), a, N, 10);
    // with the RMS as a third value, wherever the bins lie
    for v in [json!({"bins": 100}), json!({"bins": 133}), json!({"bins": 33, "from": at(a), "to": at(b)}), json!({"bins": 100, "from": at(500), "to": at(540)})] {
        let (from, to) = (v["from"].as_f64().map_or(0, |t| (t * 48000.0).round() as usize), v["to"].as_f64().map_or(N, |t| (t * 48000.0).round() as usize));
        let mut q = v.clone();
        (q["ids"], q["fields"]) = (json!(["media:7"]), json!(["rms"]));
        let o = k.ok("media_get", q)["items"][0]["peaks"].clone();
        let bins = o["bins"].as_array().unwrap_or_else(|| panic!("{o}"));
        for (i, w) in bins.iter().enumerate() {
            let edge = |i: usize| from + (to - from) * i / bins.len();
            let x = &k.x[edge(i) * 2..edge(i + 1) * 2];
            let want = (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt();
            assert!(w.as_array().unwrap().len() == 3 && (w[2].as_f64().unwrap() - want).abs() < 6e-5, "{v}, bin {i}: {w}, not {want}");
            assert!((w[0].as_f64().unwrap() - k.scan(edge(i), edge(i + 1))[0]).abs() < 6e-5, "{v}, bin {i}");
        }
    }
    // the other fields come with it; without it there are no peaks
    let o = k.ok("media_get", json!({"ids": ["media:7"], "fields": ["peaks", "usage"], "bins": 4}));
    assert!(o["items"][0]["used_by"].is_array() && o["items"][0]["peaks"]["bins"].as_array().unwrap().len() == 4, "{o}");
    assert!(k.ok("media_get", json!({"ids": ["media:7"]}))["items"][0]["peaks"].is_null());
    assert_eq!(k.ok("project_get", json!({}))["revision"], rev);
}
#[test]
fn what_cannot_be_is_refused() {
    let k = kit("refused", N);
    let get = |mut v: Value| {
        v["fields"] = json!(["peaks"]);
        v
    };
    k.no("media_get", get(json!({})), "takes ids");
    k.no("media_get", get(json!({"text": "wav"})), "takes ids");
    k.no("media_get", get(json!({"ids": ["media:77"]})), "no media:77");
    k.no("media_get", get(json!({"ids": ["media:9"]})), "'mute.mov' has no sound");
    k.no("media_get", get(json!({"ids": ["media:10"]})), "'gone.wav' is offline");
    k.no("media_get", get(json!({"ids": ["media:7", "media:8"], "bins": 101})), "bins=100 fits");
    k.no("media_get", get(json!({"ids": ["media:7"], "bins": 201})), "200");
    k.no("media_get", json!({"ids": ["media:7"], "bins": 134, "fields": ["rms"]}), "bins=133 fits");
    k.no("media_get", json!({"fields": ["rms"]}), "takes ids");
    k.no("media_get", get(json!({"ids": ["media:7"], "bins": 0})), "bins");
    k.no("media_get", get(json!({"ids": ["media:7"], "from": 2.0, "to": 2.0})), "empty");
    k.no("media_get", get(json!({"ids": ["media:7"], "from": 2.0, "to": 1.0})), "empty");
    k.no("media_get", get(json!({"ids": ["media:7"], "to": 3.5})), "is not within 'a.wav', which has 3.003 seconds");
    k.no("media_get", get(json!({"ids": ["media:7"], "at": 1.0})), "as=tape");
    k.no("media_get", json!({"ids": ["media:7"], "bins": 10}), "fields=peaks only");
    k.no("media_get", json!({"ids": ["media:7"], "from": 1.0}), "fields=peaks only");
    k.no("media_get", json!({"ids": ["media:7"], "fields": ["waves"]}), "peaks");
    // 400 values are the most
    let o = k.ok("media_get", get(json!({"ids": ["media:7", "media:8"], "bins": 100})));
    assert_eq!(o["items"].as_array().unwrap().len(), 2);
    // the sound again
    k.no("audio_process", json!({"op": "renew"}), "ids");
    k.no("audio_process", json!({"op": "renew", "ids": ["media:77"]}), "no media:77");
    k.no("audio_process", json!({"op": "renew", "ids": ["media:7", "media:9"]}), "'mute.mov' has no sound");
    k.no("audio_process", json!({"op": "renew", "ids": ["media:7", "media:10"]}), "'gone.wav' is offline");
    k.no("audio_process", json!({"op": "renew", "ids": ["media:7"], "clips": ["all"]}), "does not take clips");
    k.no("audio_process", json!({"op": "normalize", "ids": ["media:7"]}), "does not take ids");
}
/// Entries of the cache with that many frames.
fn kept(n: usize) -> Vec<PathBuf> {
    let len = (n * 2 * 4) as u64;
    let all = std::fs::read_dir(pn_base::cache_dir().join("audio")).map(|r| r.flatten().map(|e| e.path()).collect::<Vec<_>>()).unwrap_or_default();
    all.into_iter().filter(|p| p.extension().is_some_and(|e| e == "f32") && std::fs::metadata(p).is_ok_and(|m| m.len() == len)).collect()
}
#[test]
fn a_sound_is_made_again() {
    // (a length that is nobody else's, so that its entry is known)
    let n = N + 1000 + std::process::id() as usize % 40_000;
    let k = kit("again", n);
    let before = kept(n);
    k.same(&k.peaks(json!({"ids": ["media:7"]})), 0, n, 100);
    let asset = || k.app.engine.sound.assets.opened(k.app.project().media.get(&7).unwrap(), 0).unwrap();
    asset().wait_ready(n as i64).unwrap();
    let mine: Vec<PathBuf> = kept(n).into_iter().filter(|p| !before.contains(p)).collect();
    assert!(mine.len() == 1 && mine[0].with_extension("peaks").exists(), "{mine:?}");
    let stamp = |p: &PathBuf| std::fs::metadata(p).ok().and_then(|m| m.modified().ok());
    let was: Vec<_> = mine.iter().map(stamp).collect();
    let rev = k.ok("project_get", json!({}))["revision"].clone();
    // the rehearsal says what the call does and does nothing
    let o = k.ok("audio_process", json!({"op": "renew", "ids": ["media:7", "media:8"], "dry_run": true}));
    assert_eq!(o["renew"], json!([{"media": "media:7", "name": "a.wav"}, {"media": "media:8", "name": "again.wav"}]), "{o}");
    assert_eq!(mine.iter().map(stamp).collect::<Vec<_>>(), was);
    let old = asset();
    // the call: one file, two items, thrown away once
    let o = k.ok("audio_process", json!({"op": "renew", "ids": ["media:7", "media:8"]}));
    assert_eq!(o["renewed"], json!([{"media": "media:7", "name": "a.wav", "thrown_away": 1}]), "{o}");
    assert!(!Arc::ptr_eq(&old, &asset()), "it is begun, and the next that asks gets the new one");
    k.same(&k.peaks(json!({"ids": ["media:7"]})), 0, n, 100);
    asset().wait_ready(n as i64).unwrap();
    assert!(mine.iter().zip(&was).all(|(p, w)| stamp(p).is_some() && stamp(p) != *w), "it is kept again");
    assert_eq!(k.app.engine.sound.assets.renewed_since(0).len(), 1);
    assert_eq!(k.ok("project_get", json!({}))["revision"], rev, "nothing of the project is changed");
}
