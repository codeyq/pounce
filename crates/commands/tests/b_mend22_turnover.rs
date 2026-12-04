//! b-mend22: a turnover (xchg-daw) plays what the mixer plays. Random timelines of every frame rate, two sample rates, cuts and blade cuts, dissolves of
//! every length, place and curve, transitions from and to nothing, fades of every curve (also over blade cuts), clips that stand still, speeds, speed maps,
//! backwards, levels and pans with their keys, routed channels, compound clips, gaps, muted tracks, and parts that begin and end anywhere: turned over
//! inside and beside (in turn), imported into another project, and played track by track against the timeline sample by sample: nothing is left above the
//! noise floor of the 24 bits of the pieces, and no valid timeline is refused. What is given as it is heard is said where it is.
//!
//! `POUNCE_TURNOVERS` (default 1000) timelines in eight programs side by side, from `POUNCE_TURNOVER_SEED` (default 1) on; a seed that fails is printed and
//! can be run alone with `POUNCE_TURNOVERS=1 POUNCE_TURNOVER_SEED=n`.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

/// What is left of a turnover that plays what the timeline plays: a few steps of 24 bits (2^-23 each), as gains and sums carry them.
const FLOOR: f32 = 1.0 / 1_048_576.0;
const RATES: [FrameRate; 9] = [
    FrameRate::new(24000, 1001),
    FrameRate::new(24, 1),
    FrameRate::new(25, 1),
    FrameRate::new(30000, 1001),
    FrameRate::new(30, 1),
    FrameRate::new(48, 1),
    FrameRate::new(50, 1),
    FrameRate::new(60000, 1001),
    FrameRate::new(60, 1),
];
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        // (xorshift64*)
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> i64 {
        (self.next() % n.max(1)) as i64
    }
    fn one_in(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }
    fn pick<T: Copy>(&mut self, v: &[T]) -> T {
        v[self.below(v.len() as u64) as usize]
    }
}
fn wave(path: &std::path::Path, rate: u32, channels: u32, secs: u32, seed: u32) {
    let mut x = seed | 1;
    let mut low = vec![0f32; channels as usize];
    let mut v = Vec::with_capacity((rate * secs * channels) as usize);
    for _ in 0..rate * secs {
        for l in low.iter_mut() {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            *l += ((x as f32 / u32::MAX as f32) * 2.0 - 1.0 - *l) * 0.1;
            v.push(*l * 0.8);
        }
    }
    pn_audio::offline::write_wav(path, rate, channels, 24, &v).unwrap();
}
/// Recordings of 10 s: mono, stereo, stereo of 44.1 kHz, six channels, stereo of 96 kHz, mono of 44.1 kHz.
fn sources(name: &str) -> (Kit, Vec<Id>) {
    let k = empty(name);
    let src = k.dir.join("src");
    std::fs::create_dir_all(&src).unwrap();
    let files = [("mono.wav", 48_000, 1, 1u32), ("stereo.wav", 48_000, 2, 2), ("old.wav", 44_100, 2, 3), ("six.wav", 48_000, 6, 4), ("hi.wav", 96_000, 2, 5), ("old mono.wav", 44_100, 1, 6)];
    let ids = files
        .iter()
        .map(|(n, rate, ch, seed)| {
            let p = src.join(n);
            wave(&p, *rate, *ch, 10, *seed);
            k.ok("media_import", json!({"paths": [p]}))["imported"][0]["id"].as_str().and_then(|s| s.split(':').nth(1)).and_then(|s| s.parse().ok()).unwrap()
        })
        .collect();
    (k, ids)
}
const SOURCE: Time = Time(FLICKS * 10);
fn set(c: &mut Clip, id: &str, v: f32) {
    c.audio.set_f(schemas::clip_audio(), id, v).unwrap()
}
fn keys(r: &mut Rng, c: &mut Clip, id: &str, lo: f32, hi: f32) {
    let n = 2 + r.below(3);
    let k: Vec<Keyframe> = (0..n)
        .map(|i| {
            let mut k = Keyframe::new(c.key_origin + c.dur.mul_f64(i as f64 / (n - 1) as f64 * (0.5 + r.below(100) as f64 / 100.0)).min(c.dur), lo + (hi - lo) * r.below(1000) as f32 / 1000.0);
            k.interp = r.pick(&[Interp::Linear, Interp::Linear, Interp::Hold, Interp::Bezier]);
            k
        })
        .collect();
    let mut k = k;
    k.sort_by_key(|x| x.t);
    k.dedup_by_key(|x| x.t);
    c.audio.set_keys(schemas::clip_audio(), id, k).unwrap()
}
fn curved(r: &mut Rng, fr: FrameRate, n: i64, align: f32) -> Transition {
    let mut t = Transition { kind: "audio_fade".into(), dur: fr.from_frame(n.max(1)), align, ..Default::default() };
    if r.one_in(3) {
        t.params.set_f(schemas::transition("audio_fade").unwrap(), "curve", r.below(5) as f32).unwrap();
    }
    t
}
/// Where a clip of `src` reads, so that `dur` of it at its speed lies in the recording.
fn source_at(r: &mut Rng, dur: Time, speed: f64) -> Time {
    let need = dur.mul_f64(speed.abs());
    let room = (SOURCE - need - Time::SECOND / 2).max(Time::ZERO);
    Time(room.0 / 1000 * r.below(1000) as i64).max(Time::SECOND / 10)
}
/// A compound clip of one or two sounds that lie inside of it.
fn compound(r: &mut Rng, p: &mut Project, ids: &[Id], fr: FrameRate, sr: u32) -> Id {
    let mut clips = vec![];
    let mut at = 0;
    for _ in 0..1 + r.below(2) {
        let len = 20 + r.below(40);
        let dur = fr.from_frame(at + len) - fr.from_frame(at);
        clips.push(Arc::new(Clip { id: p.new_id(), name: "in".into(), media: ids[r.below(6) as usize], start: fr.from_frame(at), dur, src_in: source_at(r, dur, 1.0), ..Default::default() }));
        at += len + r.below(5);
    }
    let t = Track { id: p.new_id(), kind: TrackKind::Audio, clips, ..Default::default() };
    p.add_sequence(Sequence { name: "nest".into(), rate: fr, width: 320, height: 180, sample_rate: sr, audio: vec![Arc::new(t)], ..Default::default() })
}
/// A random track (lengths in frames).
fn track(r: &mut Rng, p: &mut Project, ids: &[Id], fr: FrameRate, sr: u32) -> Vec<Clip> {
    let mut v: Vec<Clip> = vec![];
    let mut at = r.below(12);
    let n = 2 + r.below(9);
    while v.len() < n as usize {
        let most = r.pick(&[8u64, 20, 45]);
        let len = 2 + r.below(most);
        let mut k = Clip { name: format!("c{}", v.len()), start: fr.from_frame(at), dur: fr.from_frame(at + len) - fr.from_frame(at), ..Default::default() };
        if r.one_in(14) {
            k.kind = ClipKind::Compound;
            k.sequence = compound(r, p, ids, fr, sr);
            k.src_in = fr.from_frame(r.below(10));
        } else {
            k.media = ids[r.below(6) as usize];
        }
        match r.below(14) {
            0 => k.speed = r.pick(&[1.5, 0.75, 2.0, 0.5, 1.25]),
            1 => k.reverse = true,
            2 => (k.speed, k.reverse) = (r.pick(&[1.5, 0.5]), true),
            3 => k.freeze = true,
            4 if k.kind == ClipKind::Media => {
                // a speed map: from where it reads, faster or slower, held, eased
                let base = Time::SECOND + Time(FLICKS / 100 * r.below(300));
                let mut pts = vec![];
                let m = 2 + r.below(3);
                let mut src = base;
                for i in 0..m {
                    let t = k.dur.mul_f64(i as f64 / (m - 1) as f64);
                    let mut pt = RemapPoint { t, src, ..Default::default() };
                    pt.interp = r.pick(&[Interp::Linear, Interp::Linear, Interp::Bezier, Interp::Hold]);
                    pts.push(pt);
                    src += k.dur.mul_f64(r.pick(&[0.5, 1.0, 1.5, 2.0]) / (m - 1) as f64);
                }
                k.remap = pts;
            }
            _ => {}
        }
        if k.kind == ClipKind::Media && k.remap.is_empty() {
            k.src_in = source_at(r, k.dur, if k.freeze { 0.0 } else { k.speed });
        }
        match r.below(10) {
            0 => k.channel_mode = r.pick(&[1, 2, 3]),
            1 => k.channel_order = [vec![2, 1], vec![1, 1], vec![0, 2], vec![3, 1, 2, 6, 5, 4]][r.below(4) as usize].clone(),
            _ => {}
        }
        match r.below(7) {
            0 => set(&mut k, "volume", -(r.below(24) as f32) + 6.0),
            1 => keys(r, &mut k, "volume", -30.0, 6.0),
            2 => set(&mut k, "pan", r.below(200) as f32 - 100.0),
            3 => keys(r, &mut k, "pan", -100.0, 100.0),
            _ => {}
        }
        let s = schemas::clip_audio();
        if r.one_in(4) {
            k.fade_in = fr.from_frame(1 + r.below(len as u64 / 2 + 1));
            k.audio.set_f(s, "fade_in_curve", r.below(5) as f32).unwrap();
        }
        if r.one_in(4) {
            k.fade_out = fr.from_frame(1 + r.below(len as u64 / 2 + 1)).min(k.dur - k.fade_in);
            k.audio.set_f(s, "fade_out_curve", r.below(5) as f32).unwrap();
        }
        if r.below(3) > 0 {
            let most = r.pick(&[4u64, 12, 30]);
            let n = 1 + r.below(most);
            let any = r.below(100) as f32 / 100.0;
            let align = r.pick(&[0.0, 0.25, 0.5, 0.5, 0.75, 1.0, any]);
            k.head = Some(curved(r, fr, n, align));
        }
        if r.one_in(7) {
            let n = 1 + r.below(12);
            k.tail = Some(curved(r, fr, n, 0.5));
        }
        let gap = if r.one_in(4) { 1 + r.below(10) } else { 0 };
        at += len + gap;
        let blade = r.one_in(6) && !k.freeze && k.remap.is_empty() && k.kind == ClipKind::Media && gap == 0;
        v.push(k);
        if blade {
            // the same sound goes on behind a cut: as it was, with another level, or with a fade over the cut
            let l = v.last().unwrap().clone();
            let len2 = 3 + r.below(30);
            let dur = fr.from_frame(at + len2) - fr.from_frame(at);
            let mut b = Clip { name: format!("c{}", v.len()), start: l.end(), dur, src_in: l.source_range().1, key_origin: l.key_origin + l.dur, head: None, tail: None, fade_in: Time::ZERO, fade_out: Time::ZERO, fade_in_part: Default::default(), fade_out_part: Default::default(), ..l.clone() };
            if l.reverse {
                b.src_in = l.src_in - dur.mul_f64(l.speed)
            }
            match r.below(4) {
                0 => set(&mut b, "volume", -6.0),
                1 if l.fade_out.0 == 0 => {
                    // a fade over the cut
                    let (x, y) = (fr.from_frame(1 + r.below(3)).min(l.dur), fr.from_frame(1 + r.below(3)).min(dur));
                    let lv = v.last_mut().unwrap();
                    (lv.fade_out, lv.fade_out_part) = (x, Beyond { before: Time::ZERO, after: y });
                    (b.fade_out, b.fade_out_part) = (y, Beyond { before: x, after: Time::ZERO });
                    b.audio = lv.audio.clone();
                }
                _ => {}
            }
            if b.reverse && b.src_in < Time::ZERO {
                continue;
            }
            at += len2;
            v.push(b);
        }
    }
    // transitions that fit: of each the part before its cut within the clip before, the part behind within its own; none to nothing before a clip that
    // touches
    for i in 0..v.len() {
        if i + 1 < v.len() && v[i].end() == v[i + 1].start {
            v[i].tail = None
        }
        let len = fr.to_frame_round(v[i].dur) as f32;
        let prev = (i > 0 && v[i - 1].end() == v[i].start).then(|| fr.to_frame_round(v[i - 1].dur) as f32);
        if let Some(h) = v[i].head.as_mut() {
            let a = h.align;
            let mut n = fr.to_frame_round(h.dur) as f32;
            n = n.min(if a < 1.0 { (len / (1.0 - a)).floor() } else { f32::MAX });
            n = n.min(match prev {
                Some(l) if a > 0.0 => (l / a).floor(),
                Some(_) => f32::MAX,
                None => len,
            });
            if n < 1.0 {
                v[i].head = None
            } else {
                h.dur = fr.from_frame(n as i64);
            }
        }
        let d = v[i].dur;
        if let Some(t) = v[i].tail.as_mut() {
            t.dur = t.dur.min(d)
        }
        if v[i].fade_in + v[i].fade_out > v[i].dur {
            v[i].fade_out = v[i].dur - v[i].fade_in
        }
        if v[i].fade_out.0 == 0 {
            v[i].fade_out_part = Default::default()
        }
    }
    v
}
/// A random timeline in the project of the recordings; its id.
fn timeline(r: &mut Rng, p: &mut Project, ids: &[Id], fr: FrameRate, sr: u32) -> Id {
    let n = 1 + r.below(3);
    let mut tracks = vec![];
    for i in 0..n {
        let clips = track(r, p, ids, fr, sr).into_iter().map(|c| Arc::new(Clip { id: p.new_id(), ..c })).collect();
        tracks.push(Arc::new(Track { id: p.new_id(), name: format!("T{i}"), kind: TrackKind::Audio, clips, muted: r.one_in(12), ..Default::default() }))
    }
    if tracks.iter().all(|t| t.muted) {
        Arc::make_mut(&mut tracks[0]).muted = false
    }
    p.add_sequence(Sequence { name: "Reel".into(), rate: fr, width: 320, height: 180, sample_rate: sr, audio: tracks, ..Default::default() })
}
fn mix(k: &Kit, p: &ProjectRef, s: &Sequence, name: &str, from: i64, len: usize, sr: u32) -> Vec<f32> {
    let mut s = s.clone();
    s.audio.retain(|t| t.name == name);
    let mut m = pn_audio::OfflineMix::new(p, &Arc::new(s), sr, k.app.engine.sound.assets.clone());
    let mut out = vec![0f32; len * 2];
    for (i, b) in out.chunks_mut(8192 * 2).enumerate() {
        m.render(from + i as i64 * 8192, b).unwrap();
    }
    out
}
/// Every place that a turnover says it gave as it is heard: "T0 00:00:01:02–00:00:01:20".
fn said_places(o: &Value) -> Vec<String> {
    o["warnings"].as_array().into_iter().flatten().filter_map(|w| w.as_str()).filter(|w| w.contains("as they are heard")).map(str::to_string).collect()
}
/// Timelines `from..from + n`, in a program of their own.
fn turnovers(part: u64) {
    let count: u64 = std::env::var("POUNCE_TURNOVERS").ok().and_then(|x| x.parse().ok()).unwrap_or(1000);
    let first: u64 = std::env::var("POUNCE_TURNOVER_SEED").ok().and_then(|x| x.parse().ok()).unwrap_or(1);
    let seeds: Vec<u64> = (first..first + count).filter(|s| s % 8 == part).collect();
    if seeds.is_empty() {
        return;
    }
    let (a, ids) = sources(&format!("m22-turn-{part}"));
    let b = empty(&format!("m22-turn-{part}-back"));
    let base = Project::clone(&a.p());
    let mut bad: Vec<String> = vec![];
    let (mut worst, mut heard, mut said, mut invalid) = (0f32, 0usize, 0usize, 0usize);
    for &seed in &seeds {
        let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut r = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            let fr = r.pick(&RATES);
            let sr = r.pick(&[48_000u32, 48_000, 44_100]);
            let mut p = base.clone();
            let id = timeline(&mut r, &mut p, &ids, fr, sr);
            p.active_sequence = id;
            let v = pn_model::validate::validate(&p);
            if !v.is_empty() {
                invalid += 1;
                return;
            }
            let embed = seed % 2 == 0;
            let s = p.seq(id).unwrap().clone();
            let end = s.duration();
            // a part, now and then, that begins and ends anywhere
            let part = r.one_in(4).then(|| {
                let x = Time(end.0 / 1000 * r.below(600));
                let y = x + Time((end - x).0 / 1000 * (100 + r.below(900)));
                (x, y.max(x + Time::SECOND / 10).min(end))
            });
            a.app.engine.doc.reset(p);
            let path = a.dir.join(format!("out/{seed}/Reel.aaf"));
            let mut x = json!({"op": "export", "format": "daw", "path": path, "handles": "0.5s", "embed": embed});
            if let Some((f, t)) = part {
                (x["from"], x["to"]) = (json!(format!("{}s", f.secs())), json!(format!("{}s", t.secs())));
            }
            let what = format!("seed {seed} ({}/{} fps, {sr} Hz, {}{})", fr.num, fr.den, if embed { "inside" } else { "beside" }, part.map_or(String::new(), |(f, t)| format!(", part {:.4} s..{:.4} s", f.secs(), t.secs())));
            let o = match a.run("interchange", x) {
                Ok(o) => o,
                Err(e) => {
                    bad.push(format!("{what}: refused: {e:#}"));
                    return;
                }
            };
            let places = said_places(&o);
            if std::env::var_os("POUNCE_TURNOVER_SAY").is_some() {
                println!("{what}: {}", o["warnings"]);
                for t in &s.audio {
                    for c in t.clips.iter() {
                        let f = |x: Time| format!("{:.3}", x.secs());
                        println!("  {} {}: {}..{} {:?} m{} src {} x{} rev {} freeze {} remap {:?} ch {} {:?} head {:?} tail {:?} fades {} {} parts {:?} {:?} audio {:?}", t.name, c.name, f(c.start), f(c.end()), c.kind, c.media, f(c.src_in), c.speed, c.reverse, c.freeze, c.remap.iter().map(|r| (f(r.t), f(r.src), r.interp)).collect::<Vec<_>>(), c.channel_mode, c.channel_order, c.head.as_ref().map(|h| (f(h.dur), h.align)), c.tail.as_ref().map(|h| f(h.dur)), f(c.fade_in), f(c.fade_out), c.fade_in_part, c.fade_out_part, serde_json::to_string(&c.audio).unwrap_or_default());
                    }
                }
            }
            said += places.len();
            if places.iter().any(|w| !w.contains("(A") || !w.contains('–')) {
                bad.push(format!("{what}: said without its place: {places:?}"))
            }
            let back = match b.run("interchange", json!({"op": "import", "path": path, "extract": b.dir.join(format!("x{seed}"))})) {
                Ok(o) => o,
                Err(e) => {
                    bad.push(format!("{what}: cannot be read: {e:#}"));
                    return;
                }
            };
            let bid: Id = back["timelines"][0].as_str().unwrap().split(':').nth(1).unwrap().parse().unwrap();
            let (f0, t0) = part.map_or((Time::ZERO, end), |(f, t)| (f, t));
            let on = |t: Time| mul_div_ceil(t.0, sr as i64, FLICKS);
            let (lo, n) = (on(f0), (on(t0) - on(f0)) as usize);
            let bp = b.p();
            let bs = bp.seq(bid).unwrap().clone();
            let ap = a.p();
            for t in s.audio.iter().filter(|t| !t.muted) {
                let want = mix(&a, &ap, &s, &t.name, lo, n, sr);
                if !bs.audio.iter().any(|x| x.name == t.name) {
                    if want.iter().any(|x| x.abs() > FLOOR) {
                        bad.push(format!("{what}: {} did not come back", t.name));
                    }
                    return;
                }
                let got = mix(&b, &bp, &bs, &t.name, 0, n, sr);
                let mut off: Option<(usize, f32)> = None;
                for (i, (p, q)) in want.iter().zip(&got).enumerate() {
                    let d = (p - q).abs();
                    worst = worst.max(d);
                    if d > FLOOR && off.is_none_or(|o| d > o.1) {
                        off = Some((i / 2, d))
                    }
                }
                heard += 1;
                if let Some((i, d)) = off {
                    let at = Time::from_scale(lo + i as i64, sr as i64);
                    bad.push(format!("{what} {}: {:.1} dBFS left, worst at {:.5} s (frame {}); said {places:?}", t.name, 20.0 * (d as f64).log10(), at.secs(), fr.to_frame(at)));
                }
            }
            // (what was imported goes: the next one comes into an empty project)
            b.app.engine.doc.reset(Project::clone(&base_of(&b)));
            let _ = std::fs::remove_dir_all(a.dir.join(format!("out/{seed}")));
            let _ = std::fs::remove_dir_all(b.dir.join(format!("x{seed}")));
        }));
        if done.is_err() {
            bad.push(format!("seed {seed}: broke (above)"));
            a.app.engine.doc.reset(base.clone());
            b.app.engine.doc.reset(Project::clone(&base_of(&b)));
        }
    }
    println!("part {part}: {} timelines, {invalid} not valid (left out), {heard} tracks played, {said} stretches said as heard; the most that is left {:.1} dBFS", seeds.len(), 20.0 * (worst.max(1e-12) as f64).log10());
    assert!(bad.is_empty(), "{} of {}: {bad:#?}", bad.len(), seeds.len());
    assert!(invalid * 10 < seeds.len(), "{invalid} of {} random timelines were not valid: the generator is to be mended", seeds.len());
}
/// An empty project of the same settings.
fn base_of(k: &Kit) -> Project {
    let p = k.p();
    Project { media: Default::default(), sequences: Default::default(), active_sequence: 0, ..Project::clone(&p) }
}
#[test]
fn turnovers_0() {
    turnovers(0)
}
#[test]
fn turnovers_1() {
    turnovers(1)
}
#[test]
fn turnovers_2() {
    turnovers(2)
}
#[test]
fn turnovers_3() {
    turnovers(3)
}
#[test]
fn turnovers_4() {
    turnovers(4)
}
#[test]
fn turnovers_5() {
    turnovers(5)
}
#[test]
fn turnovers_6() {
    turnovers(6)
}
#[test]
fn turnovers_7() {
    turnovers(7)
}
/// What an AAF has a place for is carried as it is, not given as it is heard: plain clips of every recording under dissolves of equal power of every
/// length and place, at five rates, inside and beside: no stretch, and the dissolves come back as dissolves (judge19's weak test: a handle a frame short
/// where a dissolve lies was seen by nothing).
#[test]
fn what_an_aaf_carries_is_carried() {
    let (a, ids) = sources("m22-carried");
    let b = empty("m22-carried-back");
    let base = Project::clone(&a.p());
    let mut bad = vec![];
    for (k, fr) in [FrameRate::new(24, 1), FrameRate::new(25, 1), FrameRate::new(30000, 1001), FrameRate::new(24000, 1001), FrameRate::new(50, 1)].into_iter().enumerate() {
        for embed in [true, false] {
            let mut p = base.clone();
            let lens = [1i64, 2, 5, 9, 12, 17, 24];
            let al = [0.5f32, 0.0, 1.0, 0.25, 0.75, 0.5, 0.33];
            let mut clips = vec![];
            let mut at = 3;
            for i in 0..7 {
                let len = 30 + 5 * i as i64;
                let dur = fr.from_frame(at + len) - fr.from_frame(at);
                let head = (i > 0).then(|| Transition { kind: "audio_fade".into(), dur: fr.from_frame(lens[i]), align: al[i], ..Default::default() });
                clips.push(Arc::new(Clip { id: p.new_id(), name: format!("c{i}"), media: ids[[1, 2, 0, 4, 5, 1, 2][i]], start: fr.from_frame(at), dur, src_in: Time::SECOND + Time::SECOND / 3 * i as i64, head, ..Default::default() }));
                at += len;
            }
            let t = Track { id: p.new_id(), name: "T0".into(), kind: TrackKind::Audio, clips, ..Default::default() };
            let id = p.add_sequence(Sequence { name: "Reel".into(), rate: fr, width: 320, height: 180, sample_rate: 48_000, audio: vec![Arc::new(t)], ..Default::default() });
            p.active_sequence = id;
            assert!(pn_model::validate::validate(&p).is_empty());
            a.app.engine.doc.reset(p);
            let path = a.dir.join(format!("out/{k}{embed}/Reel.aaf"));
            let o = a.ok("interchange", json!({"op": "export", "format": "daw", "path": path, "handles": "0.5s", "embed": embed}));
            let said = said_places(&o);
            if !said.is_empty() {
                bad.push(format!("{}/{} embed {embed}: given as heard: {said:?}", fr.num, fr.den));
            }
            let back = b.ok("interchange", json!({"op": "import", "path": path, "extract": b.dir.join(format!("x{k}{embed}"))}));
            let bid: Id = back["timelines"][0].as_str().unwrap().split(':').nth(1).unwrap().parse().unwrap();
            let n = b.p().seq(bid).unwrap().audio.iter().flat_map(|t| t.clips.iter()).filter(|c| c.head.is_some()).count();
            if n != 6 {
                bad.push(format!("{}/{} embed {embed}: {n} dissolves came back of 6", fr.num, fr.den));
            }
            // without handles asked for, what lies under a dissolve before its cut is there, and a frame more (judge19's weak test: a handle a frame
            // short where a dissolve lies was seen by nothing)
            let path = a.dir.join(format!("out/{k}{embed}-0/Reel.aaf"));
            a.ok("interchange", json!({"op": "export", "format": "daw", "path": path, "handles": "0s", "embed": embed}));
            let back = b.ok("interchange", json!({"op": "import", "path": path, "extract": b.dir.join(format!("x{k}{embed}-0"))}));
            let bid: Id = back["timelines"][0].as_str().unwrap().split(':').nth(1).unwrap().parse().unwrap();
            for c in b.p().seq(bid).unwrap().audio.iter().flat_map(|t| t.clips.iter()) {
                let Some(h) = c.head.as_ref() else { continue };
                let need = h.dur.mul_f64(h.align as f64) + fr.frame_dur();
                if c.src_in + Time::from_scale(1, 48_000) < need {
                    bad.push(format!("{}/{} embed {embed}: {} has {:.4} s of sound before its cut under a dissolve that begins {:.4} s before it", fr.num, fr.den, c.name, c.src_in.secs(), h.dur.mul_f64(h.align as f64).secs()));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
