//! What reading the lens of a clip costs a layer in every frame: the one parameter that it was against the two that it is (`Model::of_clip`), by turns.
//! The renderer reads it where it places a layer and where it chooses how to sample it; a clip without lens correction has no other cost of it (its GPU
//! program leaves the lens out by a function constant, and the uniforms are as long as they were).
use pn_base::Time;
use pn_model::schemas::{self, cv};
use pn_model::*;

#[test]
#[ignore = "a measurement: cargo test -p pn-vision --test lens_read_cost -- --ignored --nocapture"]
fn reading_the_lens() {
    let s = schemas::clip_video();
    let mut clips = vec![Clip::default()];
    let mut c = Clip::default();
    for (k, v) in [("opacity", 80.0), ("rotation", 3.0), ("crop_soft", 2.0), ("filter", 2.0)] {
        c.video.set_f(s, k, v).unwrap();
    }
    clips.push(c);
    let n = 2_000_000;
    for c in &clips {
        let (mut one, mut two) = (vec![], vec![]);
        for _ in 0..7 {
            let t = std::time::Instant::now();
            let mut x = 0.0f32;
            for i in 0..n {
                x += std::hint::black_box(c).video.f(s, cv::DISTORT, Time(i));
            }
            std::hint::black_box(x);
            one.push(t.elapsed().as_nanos() as f64 / n as f64);
            let t = std::time::Instant::now();
            let mut y = false;
            for i in 0..n {
                y |= !pn_vision::lens::Model::of_clip(std::hint::black_box(c), Time(i)).is_none();
            }
            std::hint::black_box(y);
            two.push(t.elapsed().as_nanos() as f64 / n as f64);
        }
        one.sort_by(f64::total_cmp);
        two.sort_by(f64::total_cmp);
        println!("NUM clip with {} parameters: one term {:.1} ns, both {:.1} ns (medians of 7)", c.video.iter().count(), one[3], two[3]);
    }
}
