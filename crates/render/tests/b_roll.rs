//! Rolls and crawls fit their clip exactly (title-scroll): what comes in comes in at the first frame, what leaves has left at the last one, in between the place is the
//! share of the time, whatever the length of the clip and of the text.
use pn_base::*;
use pn_media::Image;
use pn_model::*;
use pn_render::titles::{self, Encoding, Request};
use pn_render::*;
use serde_json::{Value, json};

const W: u32 = 640;
const H: u32 = 360;
const FRAME: f64 = 0.04;
fn params(v: &Value) -> ParamSet {
    let mut p = ParamSet::default();
    for (k, v) in v.as_object().unwrap() {
        p.set_json(schemas::title(), k, v, None).unwrap_or_else(|e| panic!("{k}: {e:#}"))
    }
    p
}
/// Frame `k` as the timeline asks for it: sampled in its middle.
fn at(p: &ParamSet, k: i64, dur: f64) -> Image {
    let tau = (k as f64 + 0.5) * FRAME;
    let r = Request { params: p, t: Time::from_secs(k as f64 * FRAME), tau, dur, w: W, h: H, enc: Encoding::new(pn_color::space("rec709"), 203.0, 100.0) };
    read_image(&pn_gpu::gpu().main, &titles::render_framed(&pn_gpu::gpu().main, &r, &[], Time::from_secs(k as f64 * FRAME), FRAME).unwrap(), "rec709").unwrap()
}
/// First and last row (column) with ink.
fn reach(i: &Image, down: bool) -> Option<(f64, f64)> {
    let (n, m) = if down { (H, W) } else { (W, H) };
    let full: Vec<u32> = (0..n).filter(|a| (0..m).any(|b| i.px[if down { a * W + b } else { b * W + a } as usize][3] > 0.5)).collect();
    Some((*full.first()? as f64, *full.last()? as f64 + 1.0))
}
#[test]
fn rolls_and_crawls_fit_their_clip() {
    let lines = |n: usize| (1..=n).map(|i| format!("Line {i}")).collect::<Vec<_>>().join("\n");
    for (roll, text) in [("roll_up", lines(3)), ("roll_up", lines(24)), ("crawl_left", "One line that goes from the right to the left".into()), ("crawl_left", "短".into())] {
        let down = roll == "roll_up";
        let v = json!({"text": text, "font": "Helvetica", "size": 48, "roll": roll});
        let p = params(&v);
        // where the ink lies in its block: from the title that stands, whole, in a frame as large as it needs
        let m = titles::measure_params(&params(&json!({"text": text, "font": "Helvetica", "size": 48, "max_width": if down { 0.9 } else { 4.0 }})), Time::ZERO, W, H);
        let (block, ink) = if down { ((m.text.y, m.text.b()), (m.ink.y, m.ink.b())) } else { ((m.text.x, m.text.r()), (m.ink.x, m.ink.r())) };
        let (before, long) = ((ink.0 - block.0) as f64, (block.1 - block.0) as f64);
        let behind = (block.1 - ink.1) as f64;
        let span = if down { H } else { W } as f64;
        let air = 0.1 * 48.0 * H as f64 / 1080.0;
        for dur in [2.0, 4.0, 10.0] {
            let n = (dur / FRAME).round() as i64;
            // in whole pixels of the way: from just below the frame to just above it
            let place = |k: i64| {
                let x = (k as f64 + 0.5) * FRAME / dur;
                span + air + x * (-long - air - span - air)
            };
            for k in [0, 1, n / 5, n / 2, 4 * n / 5, n - 2, n - 1] {
                let got = reach(&at(&p, k, dur), down);
                let (a, b) = (place(k) + before, place(k) + long - behind);
                if b <= 0.0 || a >= span {
                    assert!(got.is_none(), "{roll} {dur} s, frame {k} of {n}: {got:?}, nothing should be seen");
                    continue;
                }
                let Some((x, y)) = got else {
                    // less than a pixel of it is in the frame
                    assert!(a > span - 1.5 || b < 1.5, "{roll} {dur} s, frame {k} of {n}: nothing, not {a:.1} to {b:.1}");
                    continue;
                };
                // (its edges, where they are in the frame: in between there may be a gap at the edge)
                assert!((a <= 0.0 || (x - a).abs() < 1.6) && (b >= span || (y - b).abs() < 1.6), "{roll} {dur} s, frame {k} of {n}: {x} to {y}, not {a:.1} to {b:.1}");
            }
            // out of the frame by a tenth of an em at both ends: no more time is lost
            let (first, last) = ((0..n).find(|k| reach(&at(&p, *k, dur), down).is_some()).unwrap(), (0..n).rev().find(|k| reach(&at(&p, *k, dur), down).is_some()).unwrap());
            let step = (long + span + 2.0 * air) / n as f64;
            assert!((first as f64) < (air + before) / step + 2.0 && ((n - 1 - last) as f64) < (air + behind) / step + 2.0, "{roll} {dur} s: seen from frame {first} to {last} of {n}");
        }
    }
}
