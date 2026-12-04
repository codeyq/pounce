//! What is mended after judge sixteen for turnovers and AAF : what the turnover and the AAF say of transitions is what the mixer plays
//! (`pn_model::crossfade`), and what a document has no place for is said, or turned over as it is heard.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;

const RATE: u32 = 48_000;
fn wave(path: &Path, secs: u32, seed: u32) {
    let mut x = seed | 1;
    let mut low = [0f32; 2];
    let mut v = Vec::with_capacity((RATE * secs * 2) as usize);
    for _ in 0..RATE * secs {
        for l in low.iter_mut() {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            *l += ((x as f32 / u32::MAX as f32) * 2.0 - 1.0 - *l) * 0.1;
            v.push(*l * 0.8);
        }
    }
    pn_audio::offline::write_wav(path, RATE, 2, 24, &v).unwrap();
}
fn mix(k: &Kit, p: &ProjectRef, seq: Id, secs: f64) -> Vec<f32> {
    let s = p.seq(seq).unwrap().clone();
    let mut m = pn_audio::OfflineMix::new(p, &s, RATE, k.app.engine.sound.assets.clone());
    let mut out = vec![0f32; (secs * RATE as f64) as usize * 2];
    for (i, b) in out.chunks_mut(8192 * 2).enumerate() {
        m.render(i as i64 * 8192, b).unwrap();
    }
    out
}
/// The loudest of what is left against the loudest of what is heard (dB).
fn left(want: &[f32], got: &[f32]) -> f64 {
    let d = want.iter().zip(got).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
    let l = want.iter().fold(0f32, |m, v| m.max(v.abs()));
    20.0 * (d as f64 / l.max(1e-4) as f64).max(1e-12).log10()
}
struct Trip {
    a: Kit,
    seq: Id,
    b: Kit,
    id: Id,
    out: Value,
}
/// One stereo recording, clips of it on one track, turned over (or written as AAF) and imported into another project.
fn trip(name: &str, rate: FrameRate, clips: Vec<Clip>, opts: Value) -> Trip {
    let a = empty(name);
    let src = a.dir.join("src/rec.wav");
    std::fs::create_dir_all(src.parent().unwrap()).unwrap();
    wave(&src, 20, 7);
    let m: Id = a.ok("media_import", json!({"paths": [src]}))["imported"][0]["id"].as_str().unwrap().split(':').nth(1).unwrap().parse().unwrap();
    let mut p = Project::clone(&a.p());
    let clips = clips.into_iter().enumerate().map(|(i, c)| Arc::new(Clip { id: p.new_id(), media: m, name: format!("c{i}"), ..c })).collect();
    let t = Arc::new(Track { id: p.new_id(), name: "Dialogue".into(), kind: TrackKind::Audio, clips, ..Default::default() });
    let seq = p.add_sequence(Sequence { name: "Reel".into(), rate, width: 320, height: 180, sample_rate: RATE, audio: vec![t], ..Default::default() });
    p.active_sequence = seq;
    a.app.engine.doc.reset(p);
    assert!(pn_model::validate::validate(&a.p()).is_empty());
    let path = a.dir.join("out/Reel.aaf");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut x = if opts["format"] == "aaf" { json!({"op": "export", "path": path}) } else { json!({"op": "export", "format": "daw", "path": path}) };
    x.as_object_mut().unwrap().extend(opts.as_object().unwrap().clone());
    let out = a.ok("interchange", x);
    let b = empty(&format!("{name}-back"));
    let o = b.ok("interchange", json!({"op": "import", "path": path, "extract": b.dir.join("x")}));
    let id = o["timelines"][0].as_str().unwrap().split(':').nth(1).unwrap().parse::<Id>().unwrap();
    Trip { a, seq, b, id, out }
}
fn at(rate: FrameRate, start: i64, len: i64, src: i64) -> Clip {
    Clip { start: rate.from_frame(start), dur: rate.from_frame(start + len) - rate.from_frame(start), src_in: rate.from_frame(src), ..Default::default() }
}
fn dissolve(rate: FrameRate, n: i64, off: bool) -> Option<Transition> {
    Some(Transition { kind: "audio_fade".into(), dur: rate.from_frame(n), align: 0.5, off, ..Default::default() })
}

/// A dissolve that is off plays nothing under it: without handles the sound of each clip is as long as the clip, and what comes back sounds as the timeline.
#[test]
fn an_off_transition_plays_nothing_under_it() {
    let rate = FrameRate::new(25, 1);
    let mut v = vec![at(rate, 10, 40, 100), at(rate, 50, 40, 300)];
    v[1].head = dissolve(rate, 20, true);
    let t = trip("m21-off", rate, v, json!({"handles": "0s", "embed": false}));
    let media = t.a.dir.join("out/Reel Media");
    let mut lens: Vec<u64> = std::fs::read_dir(&media).unwrap().flatten().map(|e| std::fs::metadata(e.path()).unwrap().len()).collect();
    lens.sort();
    // (40 frames of 1920 samples of two channels of three bytes, the frame that a turnover keeps on either side so that every end sounds as in the timeline, and
    // the one sample more behind)
    let want = (42 * 1920 + 1) * 6;
    assert!(lens.iter().all(|n| *n >= want && *n < want + 4096), "{lens:?}, about {want} each");
    let (a, b) = (mix(&t.a, &t.a.p(), t.seq, 4.0), mix(&t.b, &t.b.p(), t.id, 4.0));
    let x = left(&a, &b);
    assert!(x < -50.0, "{x:.1} dB");
}
/// A part that begins inside a fade-in and ends inside a fade-out: what is imported, and the mix that goes with it, sound as the timeline does there.
#[test]
fn parts_that_begin_and_end_in_fades() {
    for rate in [FrameRate::new(25, 1), FrameRate::new(30000, 1001)] {
        let mut v = vec![at(rate, 10, 60, 100), at(rate, 70, 60, 400)];
        (v[0].fade_in, v[1].fade_out) = (rate.from_frame(20), rate.from_frame(24));
        let (from, to) = (20i64, 120i64);
        let t = trip(&format!("m21-fades-{}", rate.num), rate, v, json!({"from": format!("{from}f"), "to": format!("{to}f"), "reference": "sound"}));
        let all = mix(&t.a, &t.a.p(), t.seq, 6.0);
        let shift = rate.from_frame(from).to_scale(RATE as i64) as usize * 2;
        let n = (rate.from_frame(to) - rate.from_frame(from)).to_scale(RATE as i64) as usize * 2;
        let want = &all[shift..shift + n];
        let got = mix(&t.b, &t.b.p(), t.id, 6.0);
        let x = left(want, &got[..n]);
        let b = std::fs::read(t.a.dir.join("out/Reel Reference.wav")).unwrap();
        let k = b.windows(4).position(|w| w == b"data").unwrap() + 8;
        let told: Vec<f32> = b[k..].chunks_exact(3).map(|c| (i32::from_le_bytes([0, c[0], c[1], c[2]]) >> 8) as f32 / 8_388_608.0).collect();
        let y = left(want, &told[..n.min(told.len())]);
        assert!(x < -50.0 && y < -50.0, "{}: imported {x:.1} dB, reference {y:.1} dB; {}", rate.num, t.out["warnings"]);
        assert!(t.out["warnings"].to_string().contains("as they are heard"), "{}", t.out["warnings"]);
    }
}
/// Two dissolves that meet inside a short clip: an AAF has no place for three sounds at once and says so; a turnover gives them as they are heard and says so.
#[test]
fn what_a_document_has_no_place_for_is_said() {
    let rate = FrameRate::new(25, 1);
    let mut v = vec![at(rate, 10, 40, 100), at(rate, 50, 12, 200), at(rate, 62, 40, 300)];
    v[1].head = dissolve(rate, 16, false);
    v[2].head = dissolve(rate, 16, false);
    let aaf = trip("m21-said-aaf", rate, v.clone(), json!({"format": "aaf"}));
    assert!(aaf.out["warnings"].to_string().contains("transitions that meet inside a clip shorter than both"), "{}", aaf.out["warnings"]);
    let daw = trip("m21-said-daw", rate, v, json!({}));
    assert!(daw.out["warnings"].to_string().contains("as they are heard"), "{}", daw.out["warnings"]);
    let (a, b) = (mix(&daw.a, &daw.a.p(), daw.seq, 5.0), mix(&daw.b, &daw.b.p(), daw.id, 5.0));
    let x = left(&a, &b);
    assert!(x < -50.0, "{x:.1} dB");
    // (the clips that are not under it are clips of their own still)
    let names: Vec<String> = daw.b.p().seq(daw.id).unwrap().audio[0].clips.iter().map(|c| c.name.clone()).collect();
    assert_eq!(names.len(), 3, "{names:?}");
}
/// A dissolve over a cut where one sound goes on, of clips that are made as they are played (one channel, faster): it is turned over straight, as the mixer
/// plays it, though each side is a sound of its own in the turnover.
#[test]
fn made_sounds_that_go_on_through_a_dissolve() {
    let rate = FrameRate::new(25, 1);
    for (what, make) in [("its left channel", Clip { channel_mode: 1, ..Default::default() }), ("faster", Clip { speed: 1.5, ..Default::default() })] {
        let l = Clip { start: rate.from_frame(10), dur: rate.from_frame(40), src_in: rate.from_frame(100), ..make.clone() };
        let r = Clip { start: l.end(), dur: rate.from_frame(40), src_in: l.source_range().1, key_origin: l.key_origin + l.dur, head: dissolve(rate, 12, false), ..l.clone() };
        let t = trip(&format!("m21-on-{}", what.len()), rate, vec![l, r], json!({}));
        let (a, b) = (mix(&t.a, &t.a.p(), t.seq, 4.0), mix(&t.b, &t.b.p(), t.id, 4.0));
        let x = left(&a, &b);
        assert!(x < -50.0, "{what}: {x:.1} dB; {}", t.out["warnings"]);
    }
}
