use pn_adm::*;
use std::time::Instant;
fn main() {
    let rate = 48000;
    let frames = 3 * 3600 * rate as u64;
    let n = 10_000;
    let items = (0..100)
        .map(|t| Item {
            name: format!("o{t}"),
            start: 0,
            end: frames,
            gain: 1.0,
            importance: 10,
            content: Content::Unsaid,
            tracks: vec![t],
            kind: Kind::Object {
                blocks: (0..n).map(|k| Block { at: k * 1001, dur: 1001, azimuth: k as f64 * 0.013 - 60.0, ..Default::default() }).collect(),
            },
        })
        .collect();
    let s = Scene { name: "x".into(), rate, frames, loudness: None, items };
    let t = Instant::now();
    let (x, c) = write(&s).unwrap();
    println!("write {:?}, {} MB", t.elapsed(), x.len() >> 20);
    let t = Instant::now();
    let (r, notes) = read(&x, &c, rate, 100, frames).unwrap();
    println!("read {:?}, same {}, {notes:?}", t.elapsed(), r == s);
}
