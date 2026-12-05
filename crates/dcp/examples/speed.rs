//! How long a DCP takes: `cargo run --release -p pn-dcp --example speed -- 2k|4k SECONDS FOLDER`. Every frame is another picture of 12 bits
//! (gradients that move, rings, a little noise), coded with the cinema profile of its size at 24 frames a second, with 5.1 sound of 48 kHz;
//! the time of the coding and of the package (MXF, SHA-1, documents) is told apart from that of making the pictures. Pictures that the renderer
//! makes are not in it.
use pn_dcp::dcp::{Package, Settings, Standard};
use std::time::Instant;

fn picture(w: u32, h: u32, k: usize) -> [Vec<i32>; 3] {
    let mut seed = 0x9e37_79b9u32.wrapping_mul(k as u32 + 1);
    let mut planes = [vec![0i32; (w * h) as usize], vec![0i32; (w * h) as usize], vec![0i32; (w * h) as usize]];
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    for y in 0..h {
        for x in 0..w {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            let r = ((x as f32 - cx).hypot(y as f32 - cy) / 7.0 + k as f32 * 0.3).sin();
            let i = (y * w + x) as usize;
            for (c, p) in planes.iter_mut().enumerate() {
                let g = ((x + 3 * k as u32) as f32 / w as f32 * 2400.0 + (y as f32 / h as f32) * 900.0 + c as f32 * 200.0) as i32;
                p[i] = (g + (r * 300.0) as i32 + (seed >> 28) as i32 * 4).clamp(0, 4095);
            }
        }
    }
    planes
}
fn cpu() -> f64 {
    // (the processor time of this process, from outside: ps)
    let out = std::process::Command::new("ps").args(["-o", "cputime=", "-p", &std::process::id().to_string()]).output().ok();
    let t = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let parts: Vec<f64> = t.split([':', '.']).filter_map(|x| x.parse().ok()).collect();
    match parts.as_slice() {
        [m, s, cs] => m * 60.0 + s + cs / 100.0,
        [h, m, s, cs] => h * 3600.0 + m * 60.0 + s + cs / 100.0,
        _ => 0.0,
    }
}
fn load() -> String {
    std::process::Command::new("sysctl")
        .args(["-n", "vm.loadavg"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let four = a.get(1).is_some_and(|x| x == "4k");
    let secs: usize = a.get(2).and_then(|x| x.parse().ok()).unwrap_or(120);
    let dir = std::path::PathBuf::from(a.get(3).cloned().unwrap_or_else(|| "speed.dcp".into()));
    let (w, h) = if four { (3996, 2160) } else { (1998, 1080) };
    let profile = if four { pn_j2k::profile::Profile::Cinema4k } else { pn_j2k::profile::Profile::Cinema2k };
    let coding = profile.settings(w, h, 24.0, None).unwrap();
    let frames = secs * 24;
    let s = Settings {
        standard: Standard::Smpte,
        title: format!("Speed_TST_F_XX-XX_51_{}_20261203_POU_SMPTE_OV", if four { "4K" } else { "2K" }),
        kind: "test".into(),
        rate: 24,
        size: (w, h),
        channels: 6,
        sample_rate: 48000,
        language: "en".into(),
        reels: vec![frames as i64],
        subtitles: vec![],
        font: None,
        markers: vec![],
        base: None,
        seed: pn_dcp::Ids::seed_of("speed"),
        issued: pn_dcp::now(),
    };
    eprintln!("load before: {}", load());
    let mut p = Package::create(&dir, s).unwrap();
    let pcm = vec![0u8; 2000 * 6 * 3];
    let (mut making, mut coding_s, mut writing) = (0.0, 0.0, 0.0);
    let (t0, c0) = (Instant::now(), cpu());
    let mut bytes = 0usize;
    // SPEED_BATCH=n: n frames coded at once, each on a thread of its own (beside the threads that the coder of one frame has)
    let batch: usize = std::env::var("SPEED_BATCH").ok().and_then(|x| x.parse().ok()).unwrap_or(1).max(1);
    let mut k = 0;
    while k < frames {
        let n = batch.min(frames - k);
        let t = Instant::now();
        let pics: Vec<[Vec<i32>; 3]> = (k..k + n).map(|i| picture(w, h, i)).collect();
        making += t.elapsed().as_secs_f64();
        let t = Instant::now();
        let code = |planes: &[Vec<i32>; 3]| {
            let pic = pn_j2k::Picture { width: w, height: h, planes: planes.iter().map(|d| pn_j2k::Plane { data: d, dx: 1, dy: 1, bits: 12, signed: false }).collect() };
            pn_j2k::encode(&pic, &coding).unwrap()
        };
        let coded: Vec<Vec<u8>> = if n == 1 {
            vec![code(&pics[0])]
        } else {
            std::thread::scope(|s| {
                let hs: Vec<_> = pics.iter().map(|planes| s.spawn(|| code(planes))).collect();
                hs.into_iter().map(|h| h.join().unwrap()).collect()
            })
        };
        coding_s += t.elapsed().as_secs_f64();
        let t = Instant::now();
        for cs in &coded {
            bytes += cs.len();
            p.picture(cs).unwrap();
            p.sound(&pcm).unwrap();
        }
        writing += t.elapsed().as_secs_f64();
        if (k + n) / 240 != k / 240 {
            eprintln!("{} frames, {:.1} s, load {}", k + n, t0.elapsed().as_secs_f64(), load());
        }
        k += n;
    }
    let t = Instant::now();
    let w_ = p.finish().unwrap();
    writing += t.elapsed().as_secs_f64();
    let (wall, cpu_s) = (t0.elapsed().as_secs_f64(), cpu() - c0);
    let size: u64 = w_.files.iter().map(|a| a.size).sum();
    println!(
        "{} {} frames: wall {:.1} s ({:.2} frames/s; making pictures {:.1} s, coding {:.1} s = {:.2} frames/s, package {:.1} s), processor {:.0} s, {:.1} MB of codestreams ({:.0} Mbit/s), package {:.1} MB, load after {}",
        if four { "4K" } else { "2K" },
        frames,
        wall,
        frames as f64 / wall,
        making,
        coding_s,
        frames as f64 / coding_s,
        writing,
        cpu_s,
        bytes as f64 / 1e6,
        bytes as f64 * 8.0 / (frames as f64 / 24.0) / 1e6,
        size as f64 / 1e6,
        load()
    );
}
