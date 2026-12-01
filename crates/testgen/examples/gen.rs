use pn_base::*;
use pn_testgen::{engine::*, scenes};
use std::path::PathBuf;

/// A path inside the repository; its folder exists afterwards.
fn repo(p: &str) -> String {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join(p);
    if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
    p.to_string_lossy().into_owned()
}
struct Args { pos: Vec<String>, opt: std::collections::BTreeMap<String, String> }
fn args() -> Args {
    let (mut pos, mut opt) = (vec![], std::collections::BTreeMap::new());
    let mut it = std::env::args().skip(1).peekable();
    while let Some(a) = it.next() {
        if let Some(k) = a.strip_prefix("--") {
            let v = if it.peek().is_some_and(|n| !n.starts_with("--")) { it.next().unwrap() } else { "1".into() };
            opt.insert(k.to_string(), v);
        } else { pos.push(a) }
    }
    Args { pos, opt }
}
impl Args {
    fn f(&self, k: &str, d: f32) -> f32 { self.opt.get(k).and_then(|v| v.parse().ok()).unwrap_or(d) }
    fn u(&self, k: &str, d: u32) -> u32 { self.f(k, d as f32) as u32 }
    fn s(&self, k: &str, d: &str) -> String { self.opt.get(k).cloned().unwrap_or(d.into()) }
    fn size(&self, d: (u32, u32)) -> (u32, u32) { self.opt.get("size").and_then(|s| s.split_once('x')).and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))).unwrap_or(d) }
}
fn main() -> Result<()> {
    log_stderr_level(1);
    let a = args();
    match a.pos.first().map(String::as_str) {
        Some("still") => {
            let ids: Vec<&str> = a.pos[1..].iter().map(String::as_str).collect();
            let (w, h) = a.size((1280, 720));
            let g = Gfx::new(a.f("duty", 1.0))?;
            for id in ids {
                let info = scenes::find(id)?;
                let mut sc = scenes::make(id, a.u("seed", 1))?;
                let t0 = std::time::Instant::now();
                sc.prepare(&g)?;
                let prep = t0.elapsed().as_secs_f32();
                let times: Vec<f32> = a.s("t", "2").split(',').filter_map(|v| v.parse().ok()).collect();
                let cols = a.u("cols", 1).max(1).min(times.len() as u32);
                let pw = a.u("pw", if times.len() > 1 { 640 } else { w });
                let mut sheet: Option<pn_testgen::png::Sheet> = None;
                for (i, t) in times.iter().enumerate() {
                    let o = RenderOpts { w, h, spp: a.u("spp", info.spp), dur: a.f("dur", 8.0), shutter: a.f("shutter", 1.0 / 120.0), seed: a.u("seed", 1), ..Default::default() };
                    let (tex, ms) = g.render(sc.as_mut(), *t, &o)?;
                    let tex = g.lens(&tex, &LensOpts { gain: 2f32.powf(info.gain_ev), vignette: info.vignette, bloom: info.bloom, wb: info.wb, ca: 0.6 * w as f32 / 3840.0 })?;
                    let px = g.read(&tex)?;
                    let (tw, th, rgb) = tonemap(&px, w, h, pw, a.f("ev", 0.0));
                    let rows = (times.len() as u32).div_ceil(cols);
                    let s = sheet.get_or_insert_with(|| pn_testgen::png::Sheet::new(tw * cols, th * rows));
                    s.blit(i as u32 % cols * tw, i as u32 / cols * th, tw, th, &rgb);
                    let mut lum: Vec<f32> = px.iter().map(|p| p[0] * 0.2627 + p[1] * 0.678 + p[2] * 0.0593).collect();
                    lum.sort_by(f32::total_cmp);
                    let q = |f: f32| lum[((lum.len() - 1) as f32 * f) as usize];
                    eprintln!("{id} t={t} gpu {ms:.0} ms  prep {prep:.1} s  lum p1 {:.4} p25 {:.4} p50 {:.4} p75 {:.4} p99 {:.3} max {:.1}", q(0.01), q(0.25), q(0.5), q(0.75), q(0.99), q(1.0));
                }
                let out = PathBuf::from(a.s("out", &repo("target/scratch/testgen"))).join(format!("{id}{}.png", a.s("suffix", "")));
                if let Some(d) = out.parent() { std::fs::create_dir_all(d)? }
                sheet.unwrap().save(&out)?;
                println!("{}", out.display());
            }
        }
        Some("clip") => {
            let (scene, cam) = (a.pos.get(1).context("clip <scene> <camera>")?, a.pos.get(2).context("clip <scene> <camera>")?);
            let g = Gfx::new(a.f("duty", 0.8))?;
            let mut j = pn_testgen::clip::Job::new(scene, cam, a.s("out", &repo("target/scratch/testgen/test.mov")));
            j.seconds = a.f("secs", 2.0);
            j.rate = FrameRate::parse(&a.s("fps", "59.94")).context("bad --fps")?;
            j.capture = a.opt.get("capture").and_then(|s| FrameRate::parse(s));
            j.size = a.size((3840, 2160));
            (j.exposure, j.wb_mired, j.tint, j.seed, j.start) = (a.f("exp", 0.0), a.f("wb", 0.0), a.f("tint", 0.0), a.u("seed", 1), a.f("start", 0.0));
            j.spp = a.opt.get("spp").and_then(|v| v.parse().ok());
            j.proxy = a.opt.contains_key("proxy");
            j.media = a.opt.contains_key("media");
            let m = pn_testgen::clip::generate(&g, &j, &mut |n, of, s| if n % 30 == 0 || n == of { eprintln!("{n}/{of}  {:.2} fps", n as f64 / s) })?;
            println!("{}", serde_json::to_string_pretty(&m)?);
            if a.opt.contains_key("verify") { println!("{}", serde_json::to_string_pretty(&pn_testgen::clip::verify(&g, &j, &j.out, a.u("verify", 5) as i64)?)?) }
        }
        Some("patterns") => pn_testgen::kit::patterns(&PathBuf::from(a.s("out", &repo("media/kit"))), &a.opt.get("only").map(|s| s.split(',').map(String::from).collect::<Vec<_>>()).unwrap_or_default())?,
        Some("make") => {
            let names: Vec<&str> = a.pos[1..].iter().map(String::as_str).collect();
            println!("{}", serde_json::to_string_pretty(&pn_testgen::kit::make(&PathBuf::from(a.s("out", ".")), &names, a.f("secs", 2.0))?)?);
        }
        Some("manifest") => pn_testgen::kit::annotate(&Gfx::new(a.f("duty", 1.0))?, &PathBuf::from(a.s("out", &repo("media/kit"))))?,
        Some("readme") => pn_testgen::kit::write_readme(&PathBuf::from(a.s("out", &repo("media/kit"))))?,
        Some("check") => {
            let only: Vec<String> = a.opt.get("only").map(|s| s.split(',').map(String::from).collect()).unwrap_or_default();
            let v = pn_testgen::kit::check(&Gfx::new(a.f("duty", 1.0))?, &PathBuf::from(a.s("out", &repo("media/kit"))), &only, a.u("frame", 5) as i64)?;
            println!("{}", serde_json::to_string_pretty(&v)?);
        }
        Some("sheet") => pn_testgen::kit::sheet(&PathBuf::from(a.s("out", &repo("media/kit"))), &a.opt.get("only").map(|s| s.split(',').map(String::from).collect::<Vec<_>>()).unwrap_or_default(), &PathBuf::from(a.s("png", &repo("target/scratch/testgen/sheet.png"))), a.u("frames", 1) as usize, a.u("pw", 480))?,
        Some("sound") => pn_testgen::kit::sound(&PathBuf::from(a.s("out", &repo("media/kit"))))?,
        Some("kit") => {
            let out = PathBuf::from(a.s("out", &repo("media/kit")));
            let only: Vec<String> = a.opt.get("only").map(|s| s.split(',').map(String::from).collect()).unwrap_or_default();
            let g = Gfx::new(a.f("duty", 1.0))?;
            pn_testgen::kit::clips(&g, &out, &only, a.opt.contains_key("force"))?;
        }
        #[cfg(feature = "verify")]
        Some("verify") => {
            let out = PathBuf::from(a.s("out", &repo("media/kit")));
            let m: serde_json::Value = serde_json::from_slice(&std::fs::read(out.join("manifest.json"))?)?;
            let (mut ok, mut bad) = (0, 0);
            for c in m["clips"].as_array().context("clips")? {
                let p = out.join(c["file"].as_str().unwrap_or(""));
                let i = match pn_demux::probe(&p) { Ok(i) => i, Err(e) => { println!("FAIL {} {e:#}", p.display()); bad += 1; continue } };
                let v = i.video.first().cloned().unwrap_or_default();
                let want = c["color_space"].as_str().unwrap_or("");
                let good = i.color_space == want && v.frames == c["frames"].as_i64().unwrap_or(0);
                if good { ok += 1 } else { bad += 1 }
                println!("{} {:<20} want {:<18} got {:<18} conf {:.2} range {:>2} | {}x{} rot {} {} {} {}b {} frames {}/{} vfr {} int {} {:.1} Mb/s | {} {} | audio {} tc {:?} | {}", if good { "ok  " } else { "FAIL" }, c["id"].as_str().unwrap_or(""), want, i.color_space, i.color_confidence, i.range_hint, v.width, v.height, v.rotation, v.codec, v.profile, v.bit_depth, v.chroma, v.frames, c["frames"], v.vfr, v.interlaced, v.bitrate / 1e6, i.meta.get("camera.make").cloned().unwrap_or_default(), i.meta.get("camera.model").cloned().unwrap_or_default(), i.audio.first().map(|a| format!("{} {}ch", a.codec, a.channels)).unwrap_or_default(), i.start_tc, i.color_reason);
            }
            println!("{ok} ok, {bad} wrong");
        }
        Some("noise") => {
            let g = Gfx::new(1.0)?;
            let t = g.noise2()?;
            let px = g.read(&t)?;
            for k in 0..4 { let v: Vec<f32> = px.iter().map(|p| p[k]).collect(); let m = v.iter().sum::<f32>() / v.len() as f32; let sd = (v.iter().map(|x| (x - m).powi(2)).sum::<f32>() / v.len() as f32).sqrt(); println!("noise2[{k}] mean {m:.3} sd {sd:.3} min {:.3} max {:.3}", v.iter().copied().fold(9.0, f32::min), v.iter().copied().fold(-9.0, f32::max)) }
            let v3 = g.noise3_raw()?;
            for k in 0..4 { let mut v: Vec<f32> = v3.iter().map(|p| p[k]).collect(); v.sort_by(f32::total_cmp); let q = |f: f32| v[((v.len() - 1) as f32 * f) as usize]; println!("noise3[{k}] min {:.3} p5 {:.3} p25 {:.3} p50 {:.3} p75 {:.3} p95 {:.3} max {:.3}", q(0.), q(0.05), q(0.25), q(0.5), q(0.75), q(0.95), q(1.)) }
            let mut s = pn_testgen::png::Sheet::new(512, 256);
            for (k, (cx, cy)) in [(0, 0), (1, 0), (2, 0), (3, 0)].iter().enumerate() { let _ = cy; let rgb: Vec<[u8; 3]> = (0..128 * 128).map(|i| { let v = v3[128 * 128 * 40 + i][k]; let v = if k == 3 { v * 0.5 + 0.5 } else { v }; [(v.clamp(0.0, 1.0) * 255.0) as u8; 3] }).collect(); s.blit(k as u32 * 128 + cx, 0, 128, 128, &rgb) }
            s.save(std::path::Path::new(&a.s("out", &repo("target/scratch/testgen/noise.png"))))?;
        }
        Some("music") => {
            let sp = pn_testgen::audio::music::Spec { mood: a.s("mood", "cinematic"), bpm: a.f("bpm", 90.0), secs: a.f("secs", 60.0), seed: a.u("seed", 1) as u64 };
            let (b, i) = pn_testgen::audio::music::render(&sp);
            pn_testgen::audio::write_wav(&PathBuf::from(a.s("out", "music.wav")), 48000, 2, &b.interleaved())?;
            println!("{}", serde_json::to_string_pretty(&i)?);
        }
        Some("ambience") => pn_testgen::audio::write_ambience(&PathBuf::from(a.s("out", "ambience.wav")), a.pos.get(1).map(String::as_str).unwrap_or("wind"), a.f("secs", 10.0) as f64, a.u("seed", 1))?,
        Some("narrate") => {
            let lines: Vec<&str> = a.pos[1..].iter().map(String::as_str).collect();
            let (b, i) = pn_testgen::audio::voice::narration(&a.s("lang", "en"), &lines, a.f("gap", 1.0));
            pn_testgen::audio::write_wav(&PathBuf::from(a.s("out", "narration.wav")), 48000, 2, &b.interleaved())?;
            println!("{}", serde_json::to_string_pretty(&i)?);
        }
        _ => {
            eprintln!("gen still <scene>... [--t 2,4] [--size WxH] [--spp n] [--ev e] [--out dir]\ngen clip <scene> <camera> --out file [--secs s] [--fps r] [--size WxH] [--capture fps] [--exp ev] [--wb mired] [--tint t] [--seed n] [--proxy] [--media] [--verify frame]\ngen kit|patterns|sound|sheet [--out dir] [--only a,b]\ngen music --mood cinematic|travel|electronic|calm --bpm n --secs s --out f.wav\ngen ambience <kind> --secs s --out f.wav\ngen narrate <text>... --lang en|zh|babble --out f.wav\nscenes:");
            for s in scenes::SCENES { eprintln!("  {:<16} {}", s.id, s.title) }
            eprintln!("cameras:");
            for p in pn_testgen::profile::profiles() { eprintln!("  {:<16} {}", p.id, p.name) }
        }
    }
    Ok(())
}
