//! clip-speed-ramp, clip-speed-curve by command: what a ramp uses of its source is the integral of its speed, every preset and every segment has the
//! speed it says, what follows ripples, the linked sound goes along, and one step takes it back.
mod cutting;
use cutting::*;
use pn_base::*;
use pn_model::*;
use serde_json::json;

/// The frame of the source at every frame of a clip.
fn shown(k: &Kit, id: Id) -> Vec<i64> {
    let x = k.clip(id);
    let n = R.to_frame_round(x.dur);
    (0..n).map(|i| R.to_frame(x.source_time(x.start + f(i)))).collect()
}
/// The speed between two frames, in frames of the source per frame.
fn speed(k: &Kit, id: Id, at: i64) -> f64 {
    let x = k.clip(id);
    (x.source_time(x.start + f(at + 1)) - x.source_time(x.start + f(at))).0 as f64 / f(1).0 as f64
}
#[test]
fn the_integral_of_the_speed_is_what_is_used() {
    for preset in pn_commands::tools::RAMPS.iter().map(|p| p.0) {
        let k = kit();
        let was = k.clip(k.v[0]);
        let o = k.once("speed", json!({"op": "ramp", "clip": c(k.v[0]), "preset": preset}));
        let x = k.clip(k.v[0]);
        let (lo, hi) = x.source_range();
        // the integral by the speeds that the clip itself says, in steps of a hundredth of a frame
        let n = R.to_frame_round(x.dur) * 100;
        let at = |i: i64| x.start + Time(x.dur.0 * i / n);
        // (the speed at a moment looks ten milliseconds ahead: not over a jump, and not over the end)
        let jumps: Vec<Time> = x.remap.iter().filter(|p| p.interp == Interp::Hold).map(|p| x.start + (p.t - x.key_origin)).collect();
        let ahead = Time(8_000_000);
        let look = |t: Time| jumps.iter().chain([&x.end()]).find(|j| t < **j && **j <= t + ahead).map_or(t, |j| *j - ahead);
        let sum: f64 = (0..n).map(|i| x.speed_at(look(at(i))) * (at(i + 1) - at(i)).secs()).sum();
        let left_out: f64 = x.remap.windows(2).filter(|w| w[0].interp == Interp::Hold).map(|w| (w[1].src - w[0].src).secs()).sum();
        let used = (x.source_time(x.end() - Time(1)) - x.source_time(x.start)).secs();
        assert!((sum + left_out - used).abs() < 0.05, "{preset}: {sum} and {left_out} left out, {used} used ({o})");
        // the whole source, but for what the last frame of the timeline would have shown in part
        let last = pn_commands::tools::RAMPS.iter().find(|p| p.0 == preset).unwrap().1.last().unwrap().1.abs();
        assert!(used <= 2.0 + 1e-6 && used > 2.0 - 0.04 * last - 1e-6, "{preset}: the whole source and no more: {used}");
        assert!((lo - was.src_in).abs() <= f(1) && hi <= was.src_in + f(50) + Time(8) && hi > was.src_in + f(50) - f(5), "{preset}: {lo:?} {hi:?}");
        assert_eq!(x.source_time(x.start), was.src_in, "{preset}: its first frame stays");
        // it ripples, and the sound goes along
        let end = R.to_frame_round(x.dur);
        assert_eq!((k.at(k.v[1]), k.at(k.a[1]), k.at(k.v[2]).0), ((end, end + 50), (end, end + 50), end + 75), "{preset}");
        assert_eq!((k.at(k.a[0]), k.clip(k.a[0]).remap), (k.at(k.v[0]), x.remap.clone()), "{preset}");
        k.undo();
        assert_eq!(k.clip(k.v[0]), was);
    }
}
/// What each ready-made ramp does, frame by frame.
#[test]
fn presets_do_what_they_are_called() {
    let of = |name: &str| {
        let k = kit();
        k.once("speed", json!({"op": "ramp", "clip": c(k.v[0]), "preset": name, "smooth": 0}));
        (shown(&k, k.v[0]).iter().map(|x| x - 100).collect::<Vec<_>>(), k)
    };
    // plays once, runs back four times as fast, plays again
    let (v, _) = of("rewind");
    assert!((112..=113).contains(&v.len()), "{}", v.len());
    assert_eq!(v[..50], (0..50).collect::<Vec<_>>()[..]);
    assert!(v[51..62].windows(2).all(|w| w[1] - w[0] == -4) && v[50] >= 48 && v[61] <= 5, "{:?}", &v[48..64]);
    let last: Vec<i64> = v[63..].to_vec();
    assert!(last.windows(2).all(|w| w[1] - w[0] == 1) && last[0] <= 2 && last[last.len() - 1] >= 48, "{last:?}");
    // a jump is between two frames: nothing of what is left out is seen
    let (v, _) = of("jump_cut");
    let steps: Vec<i64> = v.windows(2).map(|w| w[1] - w[0]).collect();
    assert_eq!((v.len(), steps.iter().filter(|s| **s == 1).count(), steps.iter().filter(|s| (3..=4).contains(*s)).count()), (45, 42, 2), "{steps:?}");
    // a slow stretch in the middle
    let (v, k) = of("bullet");
    assert_eq!(v.len(), 80);
    assert!((speed(&k, k.v[0], 5) - 1.0).abs() < 1e-3 && (speed(&k, k.v[0], 40) - 0.25).abs() < 1e-3 && (speed(&k, k.v[0], 70) - 1.0).abs() < 1e-3);
    let (_, k) = of("hero");
    assert!((speed(&k, k.v[0], 3) - 2.0).abs() < 1e-3 && (speed(&k, k.v[0], 20) - 0.4).abs() < 1e-3 && (speed(&k, k.v[0], 42) - 2.0).abs() < 1e-3);
    let (_, k) = of("montage");
    let at: Vec<f64> = [2, 12, 33, 50].map(|i| speed(&k, k.v[0], i)).to_vec();
    assert!(at.iter().zip([2.0, 0.5, 2.0, 0.5]).all(|(a, b)| (a - b).abs() < 1e-3), "{at:?}");
    // smooth: the speed has no step, with 0 it has
    let k = kit();
    k.once("speed", json!({"op": "ramp", "clip": c(k.v[0]), "preset": "hero", "smooth": 0.4}));
    let n = R.to_frame_round(k.clip(k.v[0]).dur);
    let v: Vec<f64> = (0..n - 1).map(|i| speed(&k, k.v[0], i)).collect();
    let most = v.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f64::max);
    // (a transition takes no more than a third of the shorter stretch: 20 thirds of a frame here, from 200 % to 40 %)
    assert!(most < 1.6 / (20.0 / 3.0) * 1.01, "the steepest change per frame: {most}");
}
/// At the markers of the clip, as many frames as are asked for.
#[test]
fn a_jump_cut_jumps_at_the_markers() {
    let k = kit();
    for at in [10, 30] {
        k.call("marker", json!({"op": "add", "clip": c(k.v[0]), "at": format!("{at}f"), "name": "j"}));
    }
    k.once("speed", json!({"op": "ramp", "clip": c(k.v[0]), "preset": "jump_cut", "jump": "5f"}));
    let want: Vec<i64> = (0..10).chain(15..30).chain(35..50).map(|x| x + 100).collect();
    assert_eq!(shown(&k, k.v[0]), want);
    assert_eq!((k.at(k.v[0]), k.at(k.v[1])), ((0, 40), (40, 90)));
    // where the next marker is nearer than the jump is long it is met all the same
    let k = kit();
    for at in [10, 14] {
        k.call("marker", json!({"op": "add", "clip": c(k.v[0]), "at": format!("{at}f"), "name": "j"}));
    }
    k.once("speed", json!({"op": "ramp", "clip": c(k.v[0]), "preset": "jump_cut", "jump": "10f"}));
    let v: Vec<i64> = shown(&k, k.v[0]).iter().map(|x| x - 100).collect();
    assert!(v.windows(2).filter(|w| w[1] - w[0] > 1).count() == 2 && v[v.len() - 1] == 49, "{v:?}");
    // a marker at its first frame is no place to jump from
    let k = kit();
    k.call("marker", json!({"op": "add", "clip": c(k.v[0]), "at": "0f", "name": "j"}));
    assert!(k.no("speed", json!({"op": "ramp", "clip": c(k.v[0]), "preset": "jump_cut"})).contains("lies no marker"));
}
#[test]
fn every_segment_has_its_percent() {
    let k = kit();
    k.once("speed", json!({"op": "ramp", "clip": c(k.v[0]), "smooth": 0, "segments": [{"part": 0.4, "percent": 100}, {"part": 0.2, "percent": 400}, {"part": 0.2, "percent": 25}, {"part": 0.2, "percent": 200}]}));
    let at: Vec<f64> = [5, 21, 40, 64].map(|i| speed(&k, k.v[0], i)).to_vec();
    assert!(at.iter().zip([1.0, 4.0, 0.25, 2.0]).all(|(a, b)| (a / b - 1.0).abs() < 0.03), "{at:?}");
    // one that runs back
    let k = kit();
    k.once("speed", json!({"op": "ramp", "clip": c(k.v[0]), "smooth": 0, "segments": [{"part": 0.8, "percent": 100}, {"part": 0.4, "percent": -200}, {"part": 0.6, "percent": 100}]}));
    let at: Vec<f64> = [5, 44, 60].map(|i| speed(&k, k.v[0], i)).to_vec();
    assert!(at.iter().zip([1.0, -2.0, 1.0]).all(|(a, b)| (a - b).abs() < 0.02), "{at:?}");
    for (seg, why) in [
        (json!([{"part": 0.8, "percent": 100}, {"part": 0.4, "percent": 200}]), "add up to 1.200"),
        (json!([{"part": 0.2, "percent": 100}, {"part": 0.4, "percent": -200}, {"part": 1.0, "percent": 100}, {"part": 0.2, "percent": 100}]), "lead to -0.200"),
        (json!([{"part": 0.8, "percent": 100}, {"part": 0.2, "percent": 0.5}]), "percent 0.5 is out of range"),
    ] {
        let e = k.no("speed", json!({"op": "ramp", "clip": c(k.v[1]), "segments": seg}));
        assert!(e.contains(why), "{e}");
    }
    // one stretch at another percent: it shows what it shows, the others keep theirs, what follows moves
    let k = kit();
    k.once("speed", json!({"op": "ramp", "clip": c(k.v[0]), "smooth": 0, "preset": "bullet"}));
    let (n, end) = (k.clip(k.v[0]).remap.clone(), k.at(k.v[0]).1);
    let o = k.once("speed", json!({"op": "stretch", "clip": c(k.v[0]), "at": "40f", "percent": 50}));
    let m = k.clip(k.v[0]).remap;
    assert_eq!((k.at(k.v[0]).1, k.at(k.v[1]).0, k.at(k.a[0]).1, o["length_f"].as_i64()), (end - 20, end - 20, end - 20, Some(60)));
    assert!(m.iter().zip(&n).all(|(a, b)| a.src == b.src), "{m:?}");
    let at: Vec<f64> = [5, 30, 50].map(|i| speed(&k, k.v[0], i)).to_vec();
    assert!(at.iter().zip([1.0, 0.5, 1.0]).all(|(a, b)| (a - b).abs() < 1e-2), "{at:?}");
    // without a ripple what follows stays and there has to be room
    let k = kit();
    k.once("speed", json!({"op": "ramp", "clip": c(k.v[0]), "smooth": 0, "preset": "bullet"}));
    assert!(k.no("speed", json!({"op": "stretch", "clip": c(k.v[0]), "at": "40f", "percent": 10, "ripple": false})).contains("free"));
    for (a, why) in [
        (json!({"op": "stretch", "clip": c(k.v[1]), "at": "90f", "percent": 50}), "has no speed ramp"),
        (json!({"op": "stretch", "clip": c(k.v[0]), "at": "40f", "percent": -50}), "keeps its direction"),
        (json!({"op": "stretch", "clip": c(k.v[0]), "at": "40f"}), "needs percent"),
        (json!({"op": "stretch", "clip": c(k.v[0]), "at": "400f", "percent": 50}), "no stretch of the ramp"),
    ] {
        let e = k.no("speed", a);
        assert!(e.contains(why), "{e}");
    }
}
#[test]
fn a_curve_of_speeds_and_of_frames() {
    // speed as a curve: evenly from 100 % to 300 %
    let k = kit();
    let o = k.once("speed", json!({"op": "curve", "clip": c(k.v[0]), "keys": [{"t": 0, "percent": 100}, {"t": 2, "percent": 300}]}));
    assert_eq!(o["length_f"], 50);
    let x = k.clip(k.v[0]);
    for i in 0..=1000 {
        let t = 2.0 * i as f64 / 1000.0;
        let want = 4.0 + t + t * t / 2.0;
        let got = x.source_time(Time::from_secs(t).min(x.dur - Time(1))).secs();
        assert!((got - want).abs() < 2e-6, "at {t}: {got} instead of {want}");
    }
    // ripple to fit: its last key is its end
    let k = kit();
    k.once("speed", json!({"op": "curve", "clip": c(k.v[0]), "keys": [{"t": 0, "percent": 50}, {"t": 4, "percent": 50}]}));
    assert_eq!((k.at(k.v[0]), k.at(k.v[1]), k.at(k.a[0])), ((0, 100), (100, 150), (0, 100)));
    k.undo();
    k.once("speed", json!({"op": "curve", "clip": c(k.v[0]), "keys": [{"t": 0, "percent": 100}, {"t": 1, "percent": 0}, {"t": 2, "percent": 100}], "ripple": false}));
    assert_eq!((k.at(k.v[0]), k.at(k.v[1])), ((0, 50), (50, 100)), "what follows stays");
    // frame mapping: four points of a Bezier, at a thousand places
    let k = kit();
    let ease = [0.8, 0.2, 0.6, 0.9];
    k.once("speed", json!({"op": "points", "clip": c(k.v[0]), "points": [{"t": 0, "src": 4, "interp": "bezier", "ease": ease}, {"t": 3, "src": 8}]}));
    let x = k.clip(k.v[0]);
    let of = |a: f64, b: f64, u: f64| 3.0 * (1.0 - u).powi(2) * u * a + 3.0 * (1.0 - u) * u * u * b + u.powi(3);
    for i in 0..1000 {
        let t = i as f64 / 1000.0;
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..100 {
            let m = (lo + hi) / 2.0;
            if of(ease[0], ease[2], m) < t { lo = m } else { hi = m }
        }
        let want = 4.0 + 4.0 * of(ease[1], ease[3], lo);
        let got = x.source_time(Time::from_secs(3.0 * t)).secs();
        assert!((got - want).abs() < 2e-6, "{t}: {got} instead of {want}");
    }
    // a point that is added leaves the rest; smoothed it has no corner
    let k = kit();
    k.once("speed", json!({"op": "ramp", "clip": c(k.v[0]), "smooth": 0, "preset": "hero"}));
    let before = k.clip(k.v[0]);
    k.once("speed", json!({"op": "smooth", "clip": c(k.v[0])}));
    let x = k.clip(k.v[0]);
    assert_eq!((x.dur, x.remap.len()), (before.dur, before.remap.len()));
    assert!(x.remap.iter().zip(&before.remap).all(|(a, b)| (a.t, a.src) == (b.t, b.src)));
    let h = Time::from_secs(1e-4);
    for p in &x.remap[1..x.remap.len() - 1] {
        let t = x.start + p.t - x.key_origin;
        let (a, b) = ((x.source_time(t) - x.source_time(t - h)).0 as f64 / h.0 as f64, (x.source_time(t + h) - x.source_time(t)).0 as f64 / h.0 as f64);
        assert!((a - b).abs() < 0.01, "{a} and {b}");
    }
    for (a, why) in [
        (json!({"op": "curve", "clip": c(k.v[1])}), "needs keys"),
        (json!({"op": "curve", "clip": c(k.v[1]), "keys": [{"t": 0, "percent": 100}]}), "2 to 256 keys"),
        (json!({"op": "curve", "clip": c(k.v[1]), "keys": [{"t": 1, "percent": 100}, {"t": 0, "percent": 50}]}), "not in order"),
        (json!({"op": "curve", "clip": c(k.v[1]), "keys": [{"t": 0, "percent": 100}, {"t": 2, "percent": -5000}]}), "outside the media"),
        (json!({"op": "smooth", "clip": c(k.v[1])}), "has no speed ramp"),
        (json!({"op": "points", "clip": c(k.v[1]), "points": [{"t": 0, "src": 4, "interp": "bezier", "ease": [0, 1.5, 1, 1]}, {"t": 3, "src": 8}]}), "ease"),
    ] {
        let e = k.no("speed", a);
        assert!(e.contains(why), "{e}");
    }
}
/// Of a ramp whose ends were trimmed what is seen stays what is seen: its speeds given back change nothing, a stretch at another speed shows what it showed of it, at
/// the head and at the tail, the others keep their speed.
#[test]
fn what_is_seen_of_a_trimmed_ramp() {
    use pn_model::edit::ramps;
    for (preset, smooth) in [("hero", 0.4), ("bullet", 0.0), ("montage", 0.2), ("rewind", 0.0)] {
        for (head, tail) in [(0, 0), (7, 0), (0, 9), (13, 4), (31, 0), (2, 33)] {
            let k = kit();
            k.call("speed", json!({"op": "ramp", "clip": c(k.v[0]), "preset": preset, "smooth": smooth}));
            for (edge, n) in [("head", head), ("tail", -tail)].into_iter().filter(|x| x.1 != 0) {
                k.call("trim", json!({"op": "ripple", "clip": c(k.v[0]), "edge": edge, "delta": format!("{n}f")}));
            }
            let what = format!("{preset}, {head} and {tail} trimmed");
            let was = k.clip(k.v[0]);
            let frames = shown(&k, k.v[0]);
            let keys: Vec<serde_json::Value> = ramps::keys(&ramps::speeds(&was.remap).unwrap()).into_iter().map(|(t, x)| json!({"t": t.secs(), "percent": x * 100.0})).collect();
            let o = k.call("speed", json!({"op": "curve", "clip": c(k.v[0]), "keys": keys, "ripple": false}));
            let now = shown(&k, k.v[0]);
            assert!(now.len() == frames.len() && now.iter().zip(&frames).all(|(a, b)| (a - b).abs() <= 1), "{what}: {frames:?} then {now:?} ({o})");
            if k.clip(k.v[0]) != was {
                k.undo();
            }
            let (from, to) = (was.key_origin, was.key_origin + was.dur);
            for (i, w) in was.remap.windows(2).enumerate().filter(|(_, w)| w[0].src != w[1].src) {
                let (a, b) = (w[0].t.max(from), w[1].t.min(to));
                let at = was.start + ((a + b) / 2 - was.key_origin);
                for percent in [35.0, 260.0] {
                    let t = if b > a { at } else { was.start + ((w[0].t + w[1].t) / 2 - was.key_origin) };
                    if t.0 < 0 {
                        continue;
                    }
                    let o = k.call("speed", json!({"op": "stretch", "clip": c(k.v[0]), "at": t.secs(), "percent": percent}));
                    let x = k.clip(k.v[0]);
                    let mean = (w[1].src - w[0].src).0.abs() as f64 / (w[1].t - w[0].t).0 as f64;
                    let more = mean * 100.0 / percent;
                    let seen = (b - a).max(Time::ZERO);
                    // where what was shown at a time is shown now
                    let place = |t: Time| if t <= a || seen.0 == 0 { t } else if t < b { a + (t - a).mul_f64(more) } else { t + seen.mul_f64(more) - seen };
                    for n in 0..200 {
                        let t = from + (to - from - Time(1)).mul_f64(n as f64 / 199.0);
                        let (u, v) = (was.source_time(was.start + (t - from)), x.source_time(x.start + (place(t) - from)));
                        assert!((u - v).abs() < Time::from_secs(1e-4), "{what}, stretch {i} at {percent}: {} for {} at {} ({o})", v.secs(), u.secs(), t.secs());
                    }
                    assert!((x.dur - (place(to) - from)).abs() <= f(1), "{what}, stretch {i} at {percent}: {} long", R.to_frame_round(x.dur));
                    assert_eq!((k.at(k.v[1]).0, k.at(k.a[0])), (k.at(k.v[0]).1, k.at(k.v[0])), "{what}: it ripples, the sound goes along");
                    k.undo();
                    assert_eq!(k.clip(k.v[0]), was, "{what}");
                }
            }
        }
    }
}
/// Keys before the head of a trimmed clip are keys of the same curve: its first frame stays, and what of them would need media that is not there is left out.
#[test]
fn keys_before_the_head_of_a_trimmed_clip() {
    let k = kit();
    k.call("trim", json!({"op": "ripple", "clip": c(k.v[0]), "edge": "head", "delta": "10f"}));
    let was = k.clip(k.v[0]);
    let first = R.to_frame(was.source_time(was.start));
    assert_eq!((first, was.key_origin), (110, f(10)));
    // (from 100 % at 0 to 300 % at 2 s: 140 % at the head)
    k.once("speed", json!({"op": "curve", "clip": c(k.v[0]), "keys": [{"t": 0, "percent": 100}, {"t": 2, "percent": 300}]}));
    assert_eq!(shown(&k, k.v[0])[0], first);
    assert!((speed(&k, k.v[0], 0) - 1.42).abs() < 1e-3, "{}", speed(&k, k.v[0], 0));
    assert_eq!(k.at(k.v[0]), (0, 40), "its last key is its end");
    k.undo();
    // 4.4 s of media lie before the head, the curve would need more
    k.once("speed", json!({"op": "curve", "clip": c(k.v[0]), "keys": [{"t": -2, "percent": 1000}, {"t": 1, "percent": 100}, {"t": 2, "percent": 100}]}));
    let x = k.clip(k.v[0]);
    assert_eq!((shown(&k, k.v[0])[0], x.remap[0].t), (first, x.key_origin));
    let (a, _) = pn_model::edit::ramps::speeds_at(&x.remap, 0);
    assert!((a.unwrap() - 2.8).abs() < 1e-3 && (speed(&k, k.v[0], 30) - 1.0).abs() < 1e-3, "{a:?}");
    k.undo();
    // and behind the end of one that keeps its length
    k.call("trim", json!({"op": "ripple", "clip": c(k.v[0]), "edge": "tail", "delta": "-10f"}));
    let n = k.at(k.v[0]).1;
    k.once("speed", json!({"op": "curve", "clip": c(k.v[0]), "ripple": false, "keys": [{"t": 0, "percent": 100}, {"t": 2, "percent": 100}, {"t": 30, "percent": 9000}]}));
    assert_eq!((k.at(k.v[0]).1, shown(&k, k.v[0])[0]), (n, first));
}
/// What follows the ripple of a stretch: the tracks that are asked for.
#[test]
fn a_stretch_ripples_the_tracks_that_are_asked_for() {
    let at = |k: &Kit| {
        let q = k.seq();
        let t = q.audio.iter().find(|t| t.clips.len() == 1).unwrap().clips[0].clone();
        R.to_frame_round(t.start)
    };
    for (tracks, moves) in [("same", false), ("all", true)] {
        let k = kit();
        k.call("track", json!({"op": "add", "kind": "audio", "name": "Music"}));
        k.call("edit", json!({"op": "duplicate", "clips": [c(k.a[2])], "dt": "0f", "dtrack": 1, "linked": false}));
        k.call("speed", json!({"op": "ramp", "clip": c(k.v[0]), "preset": "bullet", "smooth": 0, "ripple_tracks": "all"}));
        let before = at(&k);
        k.call("speed", json!({"op": "stretch", "clip": c(k.v[0]), "at": "40f", "percent": 50, "ripple_tracks": tracks}));
        assert_eq!(at(&k), before - if moves { 20 } else { 0 }, "{tracks}");
    }
}
/// clip-retime-process: the choices of optical flow by their command and as parameters of the clip; of what has no frames they are refused.
#[test]
fn the_choices_of_optical_flow() {
    let k = kit();
    k.once("speed", json!({"op": "quality", "clips": [c(k.v[0])], "mode": "optical_flow", "flow_range": "large", "flow_quality": "best"}));
    let x = k.clip(k.v[0]);
    assert_eq!((x.retime, x.flow), (RetimeMode::OpticalFlow, Flow { range: FlowRange::Large, quality: FlowQuality::Best }));
    k.once("param_set", json!({"target": c(k.v[0]), "values": {"flow_range": "small", "flow_quality": "faster", "retime": "blend"}}));
    let x = k.clip(k.v[0]);
    assert_eq!((x.retime, x.flow), (RetimeMode::Blend, Flow { range: FlowRange::Small, quality: FlowQuality::Faster }));
    let o = k.call("param_get", json!({"target": c(k.v[0]), "params": ["retime", "flow_range", "flow_quality"]}));
    let of = |id: &str| o["params"].as_array().unwrap().iter().find(|p| p["id"] == id).unwrap()["value"].clone();
    assert_eq!((of("retime"), of("flow_range"), of("flow_quality")), (json!("blend"), json!("small"), json!("faster")), "{o}");
    assert!(k.no("speed", json!({"op": "quality", "clips": [c(k.v[0])]})).contains("needs mode"));
    assert!(k.no("param_set", json!({"target": c(k.a[0]), "values": {"flow_range": "large"}})).contains("flow_range is of"));
}
