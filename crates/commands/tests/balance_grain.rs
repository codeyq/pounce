//! color-balance-grain: the neutral search of automatic white balance on path-traced camera footage whose true deviations are known (manifest.json of
//! media/kit and media/kit.new), with grain that is as strong in every channel added at the size it is looked at (320 x 180).
use pn_commands::balance::{Balance, judge};
use pn_commands::part::{fit, graph_input, part};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::path::PathBuf;

struct Shot {
    name: String,
    chart: bool,
    /// How far the camera was off: what is taken out is at most that.
    mired: f64,
    w: usize,
    px: Vec<[f32; 3]>,
    gamut: pn_color::Gamut,
}
impl Shot {
    fn judge(&self, px: &[[f32; 3]]) -> Balance {
        judge(px, self.w, self.gamut)
    }
    fn grain(&self, share: f64, seed: u64) -> Vec<[f32; 3]> {
        let mut s = seed * 7919 + 13;
        let mut u = move || {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((s >> 33) as f64 + 0.5) / (1u64 << 31) as f64
        };
        let mut n = move || (-2.0 * u().ln()).sqrt() * (std::f64::consts::TAU * u()).cos();
        self.px.iter().map(|c| c.map(|v| (v as f64 * (1.0 + share * n())) as f32)).collect()
    }
}
fn kit(name: &str) -> Vec<Shot> {
    let Ok(dir) = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../media").join(name).canonicalize() else {
        pn_base::skips::missing(&format!("media/{name}"));
        return vec![];
    };
    let m: Value = serde_json::from_str(&std::fs::read_to_string(dir.join("manifest.json")).unwrap()).unwrap();
    let clips = m["clips"].as_array().unwrap();
    let app = App::new(Engine::new());
    let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json;
    let files: Vec<String> = clips.iter().map(|c| dir.join(c["file"].as_str().unwrap()).to_string_lossy().into_owned()).collect();
    call("media_import", json!({"paths": files}));
    let p = app.engine.doc.snapshot();
    let media: Vec<String> = files.iter().map(|f| format!("media:{}", p.media.iter().find(|m| m.1.path == *f).unwrap().0)).collect();
    call("timeline", json!({"op": "from_media", "name": "T", "media": media}));
    let p = app.engine.doc.snapshot();
    let seq = p.active().unwrap().clone();
    let (w, h) = fit(&seq, 320, 320);
    seq.video[0]
        .clips
        .iter()
        .zip(clips)
        .enumerate()
        .map(|(i, (c, k))| {
            let t = seq.rate.snap_down(c.start + c.dur / 2);
            let q = part(&p, &seq, c.id, t, 0, true, |g| graph_input(g, 0)).unwrap();
            let px = pn_gpu::autorelease(|| q.pixels(&app.engine, w, h).unwrap());
            let px = px.iter().map(|c| c.map(|v| q.space.tf.decode(v as f64) as f32)).collect();
            let name = format!("{name} {i} {} {}", k["scene"].as_str().unwrap(), k["color_space"].as_str().unwrap());
            Shot { name, chart: k["scene"] == "chart", mired: k["wb_offset_mired"].as_f64().unwrap(), w: w as usize, px, gamut: q.space.gamut }
        })
        .collect()
}
/// Looks at every shot on a thread of its own.
fn each(list: &[Shot], f: impl Fn(&Shot) -> Vec<String> + Sync) -> Vec<String> {
    std::thread::scope(|s| {
        let all: Vec<_> = list.iter().map(|x| s.spawn(|| f(x))).collect();
        all.into_iter().flat_map(|t| t.join().unwrap()).collect()
    })
}
/// Temperature and tint of every clip before grain was looked at.
const BEFORE: [(&str, &[[f32; 2]]); 2] = [
    (
        "kit",
        &[
            [0.0, 0.0], [0.0, 0.0], [0.47, -3.27], [1.31, -2.3], [0.0, 0.0], [0.0, 0.0], [2.2, -1.95], [0.0, 0.0], [0.0, 0.0], [0.0, -1.54], [0.0, 0.0], [0.0, 0.0], [0.0, 0.0],
            [0.0, 0.0], [0.1, 0.29], [0.0, 0.0], [0.05, 0.36], [0.75, -1.59], [0.57, -0.1], [-8.35, -2.97], [-9.07, -0.41],
        ],
    ),
    (
        "kit.new",
        &[
            [-0.01, 0.0], [0.0, 0.0], [0.0, 0.0], [0.0, 0.0], [0.03, -0.77], [0.0, 0.0], [0.0, 0.0], [0.0, 0.0], [-5.55, -7.05], [0.0, 0.0], [0.0, 0.0], [-0.53, 1.81],
            [0.57, -1.05], [0.0, 0.0], [0.0, 0.0], [0.62, -0.59], [0.0, 0.0], [0.0, 0.0], [0.0, 1.26], [0.0, 0.0], [0.39, -0.43], [6.31, 0.67], [-8.02, -0.89], [-8.77, 0.89],
            [-2.73, -0.67],
        ],
    ),
];
#[test]
fn without_grain_everything_is_as_it_was() {
    for (name, before) in BEFORE {
        let shots = kit(name);
        assert!(shots.is_empty() || shots.len() == before.len());
        for (s, b) in shots.iter().zip(before) {
            let c = s.judge(&s.px);
            assert!((c.temp - b[0]).abs() <= 0.5 && (c.tint - b[1]).abs() <= 0.5, "{}: {:+.2} {:+.2} after {:+.2} {:+.2}, grain {:.2} %", s.name, c.temp, c.tint, b[0], b[1], c.grain);
        }
    }
}
#[test]
fn charts_are_balanced_under_grain() {
    let shots: Vec<Shot> = ["kit", "kit.new"].into_iter().flat_map(kit).filter(|s| s.chart).collect();
    let bad = each(&shots, |s| {
        let mut bad = vec![];
        let clean = s.judge(&s.px);
        let far = |c: &Balance| (c.temp - clean.temp).abs().max((c.tint - clean.tint).abs());
        for seed in [1, 2] {
            for g in [0.005, 0.01, 0.02, 0.03, 0.05] {
                let c = s.judge(&s.grain(g, seed));
                // the grain that is there is measured
                if g >= 0.02 && !(0.7..1.35).contains(&(c.grain as f64 / (g * 100.0))) {
                    bad.push(format!("{} seed {seed}: grain of {:.1} % is measured as {:.2}", s.name, g * 100.0, c.grain));
                }
                // (beyond that they stay near: what is left of the grain is looked for that much wider)
                if far(&c) > if g < 0.04 { 1.5 } else { 1.75 } {
                    bad.push(format!("{} seed {seed} at {:.1} %: {:+.2} {:+.2}, without grain {:+.2} {:+.2}", s.name, g * 100.0, c.temp, c.tint, clean.temp, clean.tint));
                }
                // towards the truth and never past it (a chart that the camera saw as it is has none)
                let (took, truth) = (-c.temp as f64 * 0.75, s.mired);
                if truth.abs() >= 3.0 && (took * truth < 0.0 && took.abs() > 0.8 || took.abs() > truth.abs()) {
                    bad.push(format!("{} seed {seed} at {:.1} %: {took:+.1} mired for a cast of {truth:+.1}", s.name, g * 100.0));
                }
            }
            // a tenth more grain moves the result by a unit at most
            let mut last = None::<Balance>;
            let mut g = 0.0025;
            while g < 0.0301 {
                let c = s.judge(&s.grain(g, seed));
                if let Some(l) = last.filter(|l| (l.temp - c.temp).abs().max((l.tint - c.tint).abs()) > 1.0) {
                    bad.push(format!("{} seed {seed} at {:.2} %: {:+.2} {:+.2} after {:+.2} {:+.2}", s.name, g * 100.0, c.temp, c.tint, l.temp, l.tint));
                }
                last = Some(c);
                g *= 1.1;
            }
        }
        bad
    });
    assert!(bad.is_empty(), "{}", bad.join("\n"));
    assert!(shots.is_empty() || shots.len() == 9);
}
/// Scenes without anything that proves a cast keep what they have: up to 1 % of grain within what the charts may move, beyond that no more than a quarter of
/// the largest correction.
#[test]
fn scenes_keep_what_they_have() {
    let shots: Vec<Shot> = ["kit", "kit.new"].into_iter().flat_map(kit).filter(|s| !s.chart).collect();
    let bad = each(&shots, |s| {
        let clean = s.judge(&s.px);
        let mut bad = vec![];
        for (g, most) in [(0.0025, 1.5), (0.005, 2.0), (0.01, 4.0), (0.03, 6.0)] {
            let c = s.judge(&s.grain(g, 1));
            let far = (c.temp - clean.temp).abs().max((c.tint - clean.tint).abs());
            if far > most {
                bad.push(format!("{} at {:.2} %: {:+.2} {:+.2}, without grain {:+.2} {:+.2}", s.name, g * 100.0, c.temp, c.tint, clean.temp, clean.tint));
            }
        }
        bad
    });
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// The whole way, from a file to the answer of the command: a wedge of greys in a warm light, as it is and with 2 % of grain
/// (in the channels of sRGB: in those of the wide gamut that it is judged in, it is half as much).
#[test]
fn the_command_sees_grain() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/balance_grain");
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let (w, h) = (320usize, 180usize);
    let app = App::new(Engine::new());
    let call = |tool: &str, a: Value| app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
    let mut s = 5u64;
    let mut u = move || {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((s >> 33) as f64 + 0.5) / (1u64 << 31) as f64
    };
    let mut got = vec![];
    for share in [0.0, 0.02] {
        let px = (0..w * h)
            .map(|i| {
                // six greys above, six colours below
                let (x, y) = (i % w * 6 / w, i / w);
                let c = match (y < 110, x) {
                    (true, x) => [0.03 * 2f64.powf(x as f64 * 0.8); 3],
                    (_, 0) => [0.3, 0.17, 0.13],
                    (_, 1) => [0.15, 0.24, 0.13],
                    (_, 2) => [0.13, 0.17, 0.28],
                    (_, 3) => [0.4, 0.32, 0.17],
                    (_, 4) => [0.3, 0.17, 0.25],
                    _ => [0.14, 0.25, 0.28],
                };
                let mut n = || (-2.0 * u().ln()).sqrt() * (std::f64::consts::TAU * u()).cos();
                let c = [0, 1, 2].map(|k| c[k] * [1.04, 1.0, 0.94][k] * (1.0 + share * n())).map(|v: f64| pn_color::Transfer::Srgb.encode(v) as f32);
                [c[0], c[1], c[2], 1.0]
            })
            .collect();
        let path = dir.join(format!("wedge{share}.png"));
        let image = pn_media::Image { w: w as u32, h: h as u32, px, color_space: "srgb".into() };
        pn_media::save_image(&path, &image, pn_media::ImageFormat::Png16, 1.0).unwrap();
        call("media_import", json!({"paths": [path]}));
        let p = app.engine.doc.snapshot();
        let media = p.media.iter().find(|m| m.1.path == path.to_string_lossy()).unwrap().0;
        call("timeline", json!({"op": "create", "name": format!("T{share}"), "rate": "25", "size": [w, h]}));
        call("place", json!({"source": {"media": format!("media:{media}"), "in": "0", "out": "2"}}));
        let clip = app.engine.doc.snapshot().active().unwrap().video[0].clips[0].id;
        let r = call("grade", json!({"op": "auto", "clips": [format!("clip:{clip}")]}))["clips"][0].clone();
        got.push(["temp", "tint"].map(|k| r[k].as_f64().unwrap()));
        got.push([r["evidence"]["grain_percent"].as_f64().unwrap(), 0.0]);
    }
    let [clean, none, noisy, grain] = got[..] else { panic!() };
    assert!(clean[0] < -5.0 && none[0] < 0.2 && (0.7..1.3).contains(&grain[0]), "{got:?}");
    assert!((clean[0] - noisy[0]).abs() <= 1.5 && (clean[1] - noisy[1]).abs() <= 1.5, "{got:?}");
}
