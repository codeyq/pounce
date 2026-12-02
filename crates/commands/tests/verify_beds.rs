//! out-verify with main outputs of mono, 5.1 and 7.1: what a render writes is compared with what a file holds, every channel by itself.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const SR: u32 = 48000;
const SECS: usize = 4;
struct Kit {
    app: Arc<App>,
    dir: PathBuf,
    f: ChannelFormat,
    /// All channels of the main output, interleaved in their order.
    bed: Vec<f32>,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Kit {
    /// A timeline whose main output is of this format, with noise of its own in every channel, louder and softer.
    fn new(name: &str, f: ChannelFormat) -> Kit {
        let dir = std::env::temp_dir().join(format!("pn-verify-beds-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let n = f.channels();
        let mut z = pn_audio::dsp::math::Rng(7);
        let mut low = vec![0f32; n];
        let x: Vec<f32> = (0..SECS * SR as usize)
            .flat_map(|i| {
                let env = 0.25 + 0.15 * (i as f32 / SR as f32 * 5.0).sin();
                low.iter_mut().for_each(|l| *l += (z.bipolar() - *l) * 0.3);
                low.iter().map(|l| l * env).collect::<Vec<_>>()
            })
            .collect();
        let src = dir.join("src.wav");
        pn_audio::offline::write_wav(&src, SR, n as u32, 32, &x).unwrap();
        let mut p = Project { next_id: 100, ..Default::default() };
        let id = p.add_sequence(Sequence { name: "V".into(), rate: FrameRate::new(25, 1), main_format: f, ..Default::default() });
        p.active_sequence = id;
        p.path = dir.join("v.pounce").to_string_lossy().into_owned();
        let e = Engine::with(Document::new(p));
        e.sound.set_silent();
        let mut k = Kit { app: App::new(e), dir, f, bed: vec![] };
        k.run("media_import", json!({"paths": [src]}));
        let m = k.app.project().media.keys().next().copied().unwrap();
        k.run("track", json!({"op": "add", "kind": "audio"}));
        k.run("track", json!({"op": "set", "track": "A1", "values": {"format": f.id()}}));
        k.run("place", json!({"source": {"media": format!("media:{m}")}, "at": 0.0, "mode": "overwrite"}));
        let s = k.app.project().active().unwrap().clone();
        assert_eq!((s.audio.iter().map(|t| t.clips.len()).sum::<usize>(), s.keeps(s.audio[0].id)), (1, f.pairs()));
        let mut bed = vec![0f32; SECS * SR as usize * n];
        let mut mix = pn_audio::OfflineMix::new(&k.app.project(), &s, SR, k.app.engine.sound.assets.clone());
        if n > 2 { mix.render_bed(0, &mut bed).unwrap() } else {
            let mut two = vec![0f32; SECS * SR as usize * 2];
            mix.render(0, &mut two).unwrap();
            bed.iter_mut().zip(two.chunks(2)).for_each(|(o, f)| *o = f[0]);
        }
        assert!((0..n).all(|c| bed.iter().skip(c).step_by(n).fold(0f32, |m, v| m.max(v.abs())) > 0.05), "every channel is heard");
        k.bed = bed;
        k
    }
    fn run(&self, tool: &str, v: Value) -> Value {
        self.app.call(&Ctx::none(), tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
    }
    /// A delivery of what is there, with these channels (of their order).
    fn file(&self, name: &str, with: impl FnOnce(&mut Vec<f32>)) -> PathBuf {
        let mut x = self.bed.clone();
        with(&mut x);
        let f = self.dir.join(name);
        let mut w = pn_audio::offline::WavWriter::laid_out(&f, SR, self.f, 24, Taken::Replace).unwrap();
        w.write(&x).unwrap();
        w.finish().unwrap();
        f
    }
    fn job(&self) -> Value {
        let o = self.run("render", json!({"op": "add", "path": self.dir.join("job.wav"), "settings": {"kind": "audio_only", "audio": "pcm24", "audio_channels": self.f.channels()}, "start": false}));
        o["job"].as_str().map(|j| json!(j)).unwrap_or_else(|| panic!("{o}"))
    }
}
fn check(o: &Value, id: &str) -> Value {
    o["checks"].as_array().unwrap().iter().find(|c| c["check"] == id).cloned().unwrap_or_else(|| panic!("no {id}: {o:#}"))
}
/// (Against a timeline a sound alone lacks the picture; a job says that there is none.)
fn passes(o: &Value, what: &str) {
    let bad: Vec<&Value> = o["checks"].as_array().unwrap().iter().filter(|c| c["ok"] != true && c["check"] != "picture").collect();
    assert!(bad.is_empty() && o["faults"] == json!([]) && check(o, "same_sound")["ok"] == true, "{what}: {:#}", json!([bad, o["faults"]]));
}
/// Places that differ: (what, channel, at, seconds).
fn places(o: &Value, what: &str) -> Vec<(String, String, f64, f64)> {
    let c = check(o, "same_sound");
    assert!(c["ok"] == false && o["pass"] == false, "{what}: {o:#}");
    c["places"].as_array().unwrap().iter().map(|p| (p["what"].as_str().unwrap().into(), p["channel"].as_str().unwrap_or("").into(), p["at"].as_f64().unwrap(), p["seconds"].as_f64().unwrap())).collect()
}
/// Every channel of 5.1 and 7.1 against the job and against the timeline: what is right passes (a little late, too), a pair in the place of another one, two
/// channels exchanged, a silent LFE, a tenth of a second gone in the centre, one that is turned, a pair that is late are told, with their channels and places.
#[test]
fn every_channel_is_compared_with_what_is_written() {
    for (f, names, far) in [(ChannelFormat::Surround51, &["L", "R", "C", "LFE", "Ls", "Rs"][..], ["Ls", "Rs"]), (ChannelFormat::Surround71, &["L", "R", "C", "LFE", "Lss", "Rss", "Lrs", "Rrs"][..], ["Lrs", "Rrs"])] {
        let k = Kit::new(f.id(), f);
        let n = f.channels();
        let job = k.job();
        let at = |s: f64| (s * SR as f64) as usize * n;
        let good = k.bed.clone();
        type With = Box<dyn FnOnce(&mut Vec<f32>)>;
        let (a, b) = (at(2.2), at(2.3));
        let late = good.clone();
        let cases: Vec<(&str, With)> = vec![
            ("good", Box::new(|_: &mut Vec<f32>| ())),
            ("late", Box::new(move |x: &mut Vec<f32>| { let k = 480 * n; x[k..].copy_from_slice(&late[..late.len() - k]); x[..k].fill(0.0) })),
            // (of 7.1 these are the two that a WAV has the other way round)
            ("pairs", Box::new(move |x: &mut Vec<f32>| x.chunks_exact_mut(n).for_each(|f| { f.swap(n - 4 * (n / 8), n - 2); f.swap(n - 4 * (n / 8) + 1, n - 1); }))),
            ("front", Box::new(move |x: &mut Vec<f32>| x.chunks_exact_mut(n).for_each(|f| { f.swap(0, 4); f.swap(1, 5); }))),
            ("exchanged", Box::new(move |x: &mut Vec<f32>| x.chunks_exact_mut(n).for_each(|f| f.swap(2, 3)))),
            ("lfe", Box::new(move |x: &mut Vec<f32>| x.chunks_exact_mut(n).for_each(|f| f[3] = 0.0))),
            ("centre", Box::new(move |x: &mut Vec<f32>| x[a..b].chunks_exact_mut(n).for_each(|f| f[2] = 0.0))),
            ("turned", Box::new(move |x: &mut Vec<f32>| x.chunks_exact_mut(n).for_each(|f| f[n - 1] = -f[n - 1]))),
            ("behind", Box::new(move |x: &mut Vec<f32>| { let y = x.clone(); for i in 240..y.len() / n { for c in [n - 2, n - 1] { x[i * n + c] = y[(i - 240) * n + c] } } })),
            ("softer", Box::new(move |x: &mut Vec<f32>| x.chunks_exact_mut(n).for_each(|f| f[2] *= 0.8))),
        ];
        for (name, with) in cases {
            // (of 5.1 the pair that is put elsewhere is the front one: there is one pair of surrounds)
            if name == "pairs" && n == 6 {
                continue;
            }
            let file = k.file(&format!("{name}.wav"), with);
            // (the timeline alone says the same as the job: some of them are asked)
            for v in [json!({"op": "verify", "path": file, "job": job}), json!({"op": "verify", "path": file, "timeline": "V"})].into_iter().take(if ["good", "front", "lfe"].contains(&name) { 2 } else { 1 }) {
                let o = k.run("qc", v);
                let what = format!("{} {name}", f.id());
                if ["good", "late"].contains(&name) {
                    passes(&o, &what);
                    let l = &o["looked_at"]["sounds"][0];
                    assert_eq!((&l["channels"], &l["each"], &l["every_sample"], &l["windows"]), (&json!(n), &json!(names), &json!(true), &json!(80)), "{what}: {l:#}");
                    assert!(!o["looked_at"]["not"].to_string().contains("channels"), "{what}: {:#}", o["looked_at"]);
                    continue;
                }
                let p = places(&o, &what);
                let only = |c: &[&str]| p.iter().all(|x| c.contains(&x.1.as_str())) && c.iter().all(|c| p.iter().any(|x| x.1 == *c));
                let is = match name {
                    "pairs" => only(&names[4..8]),
                    "front" => only(&["L", "R", names[4], names[5]]),
                    "exchanged" => p.iter().all(|x| x.0 == "exchanged") && check(&o, "same_sound")["text"].as_str().unwrap().contains("C and LFE are exchanged"),
                    "lfe" => only(&["LFE"]) && p.iter().all(|x| x.0 == "gone") && check(&o, "same_sound")["text"].as_str().unwrap().contains("LFE is silent"),
                    "centre" => p.len() == 1 && p[0].0 == "gone" && p[0].1 == "C" && (p[0].2 - 2.2).abs() < 0.06 && (p[0].3 - 0.1).abs() < 0.06,
                    "turned" => only(&[far[1]]) && p.iter().all(|x| x.0 == "turned"),
                    "behind" => only(&far),
                    _ => only(&["C"]) && p.iter().all(|x| x.0 == "level"),
                };
                assert!(is, "{what}: {p:?}");
            }
        }
        // what Pounce writes is what it should be
        let id = k.app.engine.exporter.add(k.app.project().active_sequence, &k.dir.join("own.wav").to_string_lossy(), pn_engine::export::ExportSettings { kind: pn_engine::export::Kind::AudioOnly, audio: pn_media::AudioCodec::Pcm24, sample_rate: SR, audio_channels: n as u32, ..Default::default() }, None).unwrap();
        let st = k.app.engine.exporter.wait(id, std::time::Duration::from_secs(300)).unwrap();
        assert_eq!(st.state, JobState::Done, "{}", st.error);
        passes(&k.run("qc", json!({"op": "verify", "path": k.dir.join("own.wav"), "job": job})), "own");
        // the stereo of it is compared as stereo
        let mut two = vec![0f32; SECS * SR as usize * 2];
        let s = k.app.project().active().unwrap().clone();
        pn_audio::OfflineMix::new(&k.app.project(), &s, SR, k.app.engine.sound.assets.clone()).render(0, &mut two).unwrap();
        let st = k.dir.join("stereo.wav");
        pn_audio::offline::write_wav(&st, SR, 2, 24, &two).unwrap();
        let o = k.run("qc", json!({"op": "verify", "path": st, "timeline": "V"}));
        passes(&o, "stereo");
        assert!(o["looked_at"]["sounds"][0]["each"].is_null() && !o["looked_at"]["not"].to_string().contains("channels"), "{:#}", o["looked_at"]);
        // a file of more channels than the timeline has: what was compared is said
        k.run("track", json!({"op": "set", "track": "master", "values": {"format": "stereo"}}));
        let o = k.run("qc", json!({"op": "verify", "path": k.dir.join("good.wav"), "timeline": "V"}));
        assert!(o["looked_at"]["not"].to_string().contains(&format!("its channels by themselves: it has {n}")) && o["looked_at"]["sounds"][0]["each"].is_null(), "{:#}", o["looked_at"]);
    }
}
/// A mono main output: its file has one channel.
#[test]
fn a_mono_main_output_is_compared_as_one_channel() {
    let k = Kit::new("mono", ChannelFormat::Mono);
    let job = k.job();
    let a = (2.2 * SR as f64) as usize;
    for (name, with) in [("good", None), ("hole", Some(a..a + 4800))] {
        let file = k.file(&format!("{name}.wav"), |x| if let Some(r) = with.clone() { x[r].fill(0.0) });
        for v in [json!({"op": "verify", "path": file, "job": job}), json!({"op": "verify", "path": file, "timeline": "V"})] {
            let o = k.run("qc", v);
            assert_eq!(o["looked_at"]["sounds"][0]["channels"], 1, "{:#}", o["looked_at"]);
            if with.is_none() {
                passes(&o, name);
            } else {
                let p = places(&o, name);
                assert!(p.len() == 1 && p[0].0 == "gone" && (p[0].2 - 2.2).abs() < 0.06 && check(&o, "same_sound")["text"].as_str().unwrap().contains("the sound is silent"), "{p:?}");
            }
        }
    }
}
