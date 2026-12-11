//! Music that Pounce makes, as files to listen to and pictures of their spectrum: `cargo run -p pn-audio --example score -- FOLDER [seconds] [seed]`.
use pn_audio::score;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let dir = std::path::PathBuf::from(a.first().expect("a folder"));
    let secs: f32 = a.get(1).and_then(|v| v.parse().ok()).unwrap_or(45.0);
    let seed: u32 = a.get(2).and_then(|v| v.parse().ok()).unwrap_or(1);
    std::fs::create_dir_all(&dir).unwrap();
    for st in score::STYLES {
        let t = std::time::Instant::now();
        let p = score::compose(st, secs, seed, None);
        let took = t.elapsed().as_secs_f32();
        pn_audio::offline::write_wav(&dir.join(format!("{}.wav", st.id)), score::RATE, 2, 24, p.x.as_flattened()).unwrap();
        // how much lies in each octave from 31 Hz on, dB
        let n = 8192usize;
        let mono: Vec<f32> = p.x.iter().map(|v| (v[0] + v[1]) * 0.5).collect();
        let mut bands = [0f64; 10];
        for at in (0..mono.len().saturating_sub(n)).step_by(n * 4) {
            // (the power of a band by a sum of Goertzel filters, 8 to an octave)
            for (b, v) in bands.iter_mut().enumerate() {
                for k in 0..8 {
                    let hz = 31.25 * 2f64.powf(b as f64 + k as f64 / 8.0);
                    let w = std::f64::consts::TAU * hz / score::RATE as f64;
                    let (mut s1, mut s2) = (0f64, 0f64);
                    for (i, x) in mono[at..at + n].iter().enumerate() {
                        let win = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos();
                        let s = *x as f64 * win + 2.0 * w.cos() * s1 - s2;
                        (s2, s1) = (s1, s)
                    }
                    *v += (s1 * s1 + s2 * s2 - 2.0 * w.cos() * s1 * s2) * hz
                }
            }
        }
        let top = bands.iter().cloned().fold(0.0, f64::max);
        let octaves: Vec<String> = bands.iter().enumerate().map(|(b, v)| format!("{:.0}:{:.0}", 31.25 * 2f64.powi(b as i32), 10.0 * (v / top).log10())).collect();
        println!("{:9} {:.1} bpm, {} bars, {}, made in {took:.2} s\n   octaves {}\n   {}", st.id, p.bpm, p.bars, p.key, octaves.join(" "), score::balance(st, secs, seed).iter().map(|(k, v)| format!("{k} {v:.0}")).collect::<Vec<_>>().join(", "));
    }
}
