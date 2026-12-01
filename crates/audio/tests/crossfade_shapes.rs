//! Every shape of a crossfade is its formula to the sample, as long and where it was asked for, with every alignment (trans-audio-crossfade; by QA).
mod common;
use common::*;
use pn_base::*;
use pn_model::*;

/// The very beginning and the very end are kept from clicking.
const EDGE: i64 = 2400;
/// What goes out and what comes in (constant signals, one of them silent at a time): the gains of both sides over time.
fn gains(curve: f32, dur: i64, align: f32) -> (Vec<f64>, Vec<f64>) {
    let side = |out: bool| -> Vec<f64> {
        let mut r = Rig::new(1);
        let a = r.mono(vec![if out { 0.5 } else { 0.0 }; SR as usize * 6]);
        let b = r.mono(vec![if out { 0.0 } else { 0.5 }; SR as usize * 6]);
        r.clip(0, a, 0.0, 2.0, 1.0);
        let c = r.clip(0, b, 2.0, 2.0, 2.0);
        r.edit(c, |c| {
            let mut t = Transition { kind: "audio_fade".into(), dur: FrameRate::new(25, 1).from_frame(dur), align, ..Default::default() };
            t.params.set_f(schemas::transition("audio_fade").unwrap(), "curve", curve).unwrap();
            c.head = Some(t)
        });
        left(&r.render(0, SR as usize * 4)).iter().map(|v| *v as f64 / 0.5).collect()
    };
    (side(true), side(false))
}
#[test]
fn every_shape_is_its_formula_and_as_long_as_asked() {
    use std::f64::consts::FRAC_PI_2;
    let s = |x: f64| x * x * (3.0 - 2.0 * x);
    // (shape, gain of what comes in, what stays the same: the sum of the gains or of their squares)
    type F = fn(f64) -> f64;
    let shapes: [(&str, f32, F, Option<bool>); 2] = [("linear", 0.0, |x| x, Some(false)), ("equal_power", 1.0, |x| (x * FRAC_PI_2).sin(), Some(true))];
    let mut said = vec![];
    for (dur, align) in [(10i64, 0.5f32), (10, 0.0), (10, 1.0), (25, 0.5), (1, 0.0), (7, 0.5)] {
        let n = dur * SR as i64 / 25;
        let first = 2 * SR as i64 - (n as f64 * align as f64).round() as i64;
        for (what, curve, f, kept) in shapes {
            let (o, i) = gains(curve, dur, align);
            // nothing before, nothing behind
            for k in EDGE..o.len() as i64 - EDGE {
                let x = (k - first) as f64 / n as f64;
                let (want_i, want_o) = if x <= 0.0 { (0.0, 1.0) } else if x >= 1.0 { (1.0, 0.0) } else { (f(x), f(1.0 - x)) };
                if (o[k as usize] - want_o).abs() > 0.004 || (i[k as usize] - want_i).abs() > 0.004 {
                    said.push(format!("{what} {dur}f align {align}: sample {k} (x {x:.4}): {:.4} {:.4}, not {want_o:.4} {want_i:.4}", o[k as usize], i[k as usize]));
                    break;
                }
                let sum = if kept == Some(true) { o[k as usize].powi(2) + i[k as usize].powi(2) } else { o[k as usize] + i[k as usize] };
                if (sum - 1.0).abs() > 0.006 {
                    said.push(format!("{what} {dur}f align {align}: at {x:.4} the whole is {sum}"));
                    break;
                }
            }
        }
        // the S: even about its middle, slow at its ends, one whole, where it was asked for
        let (o, i) = gains(2.0, dur, align);
        for k in EDGE..o.len() as i64 - EDGE {
            let x = (k - first) as f64 / n as f64;
            let want = if x <= 0.0 { 0.0 } else if x >= 1.0 { 1.0 } else { s(x) };
            if (o[k as usize] + i[k as usize] - 1.0).abs() > 0.006 {
                said.push(format!("s_curve {dur}f align {align}: at {x:.4} the whole is {}", o[k as usize] + i[k as usize]));
                break;
            }
            if (i[k as usize] - want).abs() > 0.02 {
                said.push(format!("s_curve {dur}f align {align}: at {x:.4} {} and the smoothstep {want}", i[k as usize]));
                break;
            }
        }
        // the first and the last sample that differ are those of the length
        for curve in 0..5 {
            let (o, _) = gains(curve as f32, dur, align);
            let a = o.iter().skip(EDGE as usize).position(|v| *v < 0.9999).unwrap() as i64 + EDGE;
            let b = o.iter().rposition(|v| *v > 0.0).unwrap() as i64;
            if a < first || b >= first + n {
                said.push(format!("curve {curve}, {dur}f align {align}: from {a} to {b}, and it lies from {first} to {}", first + n));
            }
        }
    }
    assert!(said.is_empty(), "{}", said.join("\n"));
}
