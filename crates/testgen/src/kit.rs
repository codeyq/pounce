//! The demo kit: a small travel film shot on the owner's cameras, one clip per format that matters, with slightly mismatched exposure and white
//! balance, plus music, narration and effects. Generation is resumable: finished items are skipped while their recipe is unchanged.
use crate::clip::*;
use crate::engine::*;
use crate::profile::profile;
use pn_base::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub struct Item { pub id: &'static str, pub file: &'static str, pub scene: &'static str, pub camera: &'static str, pub secs: f32, pub rate: &'static str, pub capture: Option<&'static str>, pub size: (u32, u32), pub ev: f32, pub wb: f32, pub tint: f32, pub seed: u32, pub start: f32, pub spp: u32, pub flags: u32 }
pub const PROXY: u32 = 1;
pub const VFR: u32 = 2;
pub const ROTATE: u32 = 4;
pub const INTERLACED: u32 = 8;
const UHD: (u32, u32) = (3840, 2160);
const fn it(id: &'static str, file: &'static str, scene: &'static str, camera: &'static str, secs: f32, rate: &'static str, size: (u32, u32), ev: f32, wb: f32, tint: f32, spp: u32) -> Item { Item { id, file, scene, camera, secs, rate, capture: None, size, ev, wb, tint, seed: 1, start: 0.0, spp, flags: 0 } }
/// Clips in shooting order. Camera-to-camera differences (exposure, white balance, tint) are deliberate and recorded in the manifest.
pub const ITEMS: &[Item] = &[
    it("zf-4k60-nlog", "NIKON Z f/DSC_2101.MOV", "forest_path", "zf_nlog", 6.0, "59.94", UHD, 0.0, 0.0, 0.0, 6),
    it("zf-4k24-nlog", "NIKON Z f/DSC_2102.MOV", "portrait", "zf_nlog", 6.0, "23.976", UHD, 0.0, 0.0, 0.0, 10),
    it("zf-fhd120-nlog", "NIKON Z f/DSC_2103.MOV", "ocean_golden", "zf_nlog", 5.0, "119.88", (1920, 1080), 0.15, 4.0, 0.0, 8),
    it("zf-4k25-hlg", "NIKON Z f/DSC_2104.MOV", "city_neon", "zf_hlg", 5.0, "25", UHD, -0.6, 0.0, 0.0, 14),
    it("a7rv-4k60-slog3", "SONY ILCE-7RM5/C0011.MP4", "alpine_lake", "a7rv_slog3", 6.0, "59.94", UHD, 0.55, -6.0, 0.6, 7),
    it("a7rv-8k24-slog3", "SONY ILCE-7RM5/C0012.MP4", "dunes", "a7rv_slog3_8k", 5.0, "23.976", (7680, 4320), 0.35, -8.0, 0.4, 5),
    it("a7rv-4k24-si", "SONY ILCE-7RM5/C0013.MP4", "cloud_ridge", "a7rv_slog3_i", 6.0, "23.976", UHD, 0.30, -6.0, 0.4, 7),
    it("a7rv-4k24-slog3", "SONY ILCE-7RM5/C0014.MP4", "milky_way", "a7rv_slog3", 6.0, "23.976", UHD, 0.0, -10.0, 0.2, 12),
    Item { flags: PROXY, ..it("pocket4-4k60-dlog", "DJI Osmo Pocket 4/DJI_20260903064512_0001_D.MP4", "desert_road", "pocket4_dlog", 6.0, "59.94", UHD, -0.30, 9.0, -0.4, 6) },
    Item { flags: PROXY, capture: Some("119.88"), ..it("pocket4-4k120-slow", "DJI Osmo Pocket 4/DJI_20260903065230_0002_D.MP4", "ocean_golden", "pocket4_dlog", 7.0, "29.97", UHD, -0.20, 8.0, -0.3, 7) },
    Item { flags: PROXY, ..it("pocket4-vertical", "DJI Osmo Pocket 4/DJI_20260903111740_0003_D.MP4", "waterfall", "pocket4_dlog", 5.0, "29.97", (2160, 3840), -0.10, 6.0, -0.4, 8) },
    Item { flags: PROXY, ..it("mini4-4k30-dlogm", "DJI Mini 4 Pro/DJI_20260903070301_0004_D.MP4", "rice_terraces", "mini4pro_dlogm", 6.0, "29.97", UHD, -0.40, 10.0, 0.8, 7) },
    Item { flags: PROXY, capture: Some("100"), start: 1.0, ..it("mini4-4k100-slow", "DJI Mini 4 Pro/DJI_20260903071544_0005_D.MP4", "alpine_lake", "mini4pro_dlogm", 6.0, "29.97", UHD, -0.45, 11.0, 0.7, 7) },
    Item { flags: PROXY, ..it("mini4-vertical", "DJI Mini 4 Pro/DJI_20260903072010_0006_D.MP4", "cloud_ridge", "mini4pro_dlogm", 5.0, "29.97", (1512, 2688), -0.40, 10.0, 0.8, 8) },
    it("iphone-4k24-prores", "iPhone 17 Pro/IMG_4101.MOV", "still_life", "iphone_applelog", 6.0, "23.976", UHD, 0.0, 3.0, -0.2, 9),
    it("iphone-4k60-prores", "iPhone 17 Pro/IMG_4102.MOV", "highway_dusk", "iphone_applelog", 5.0, "59.94", UHD, 0.05, 3.0, -0.2, 10),
    Item { flags: VFR | ROTATE, ..it("iphone-vfr-portrait", "iPhone 17 Pro/IMG_4103.MOV", "aurora", "iphone_hevc", 6.0, "29.97", (1080, 1920), 0.1, 2.0, 0.0, 14) },
    it("hd-1080p25-709", "HD/CLIP0001.MP4", "waterfall", "rec709_h264", 5.0, "25", (1920, 1080), 0.1, 0.0, 0.0, 10),
    Item { flags: INTERLACED, ..it("hd-1080i50-709", "HD/CLIP0002.MP4", "highway_dusk", "hd_1080i", 5.0, "25", (1920, 1080), 0.2, 0.0, 0.0, 10) },
    it("mini4-hd-709", "DJI Mini 4 Pro/DJI_20260903080000_0007_D.MP4", "dunes", "mini4pro_709", 5.0, "29.97", (1920, 1080), 0.0, 0.0, 0.0, 12),
    it("zf-chart", "NIKON Z f/DSC_2105.MOV", "chart", "zf_nlog", 4.0, "29.97", UHD, 0.0, 0.0, 0.0, 24),
    it("a7rv-chart", "SONY ILCE-7RM5/C0015.MP4", "chart", "a7rv_slog3", 4.0, "29.97", UHD, 0.55, -6.0, 0.6, 24),
    it("pocket4-chart", "DJI Osmo Pocket 4/DJI_20260903093000_0008_D.MP4", "chart", "pocket4_dlog", 4.0, "29.97", UHD, -0.30, 9.0, -0.4, 24),
    it("mini4-chart", "DJI Mini 4 Pro/DJI_20260903093500_0009_D.MP4", "chart", "mini4pro_dlogm", 4.0, "29.97", UHD, -0.45, 10.0, 0.8, 24),
    it("iphone-chart", "iPhone 17 Pro/IMG_4104.MOV", "chart", "iphone_applelog", 3.0, "29.97", UHD, 0.0, 3.0, -0.2, 24),
];
pub fn job(out: &Path, x: &Item, n: usize) -> Result<Job> {
    let rate = FrameRate::parse(x.rate).context("bad rate")?;
    let mut j = Job::new(x.scene, x.camera, out.join(x.file));
    j.seconds = x.secs;
    j.rate = rate;
    j.capture = x.capture.and_then(FrameRate::parse);
    j.size = x.size;
    (j.exposure, j.wb_mired, j.tint, j.seed, j.start, j.spp) = (x.ev, x.wb, x.tint, x.seed, x.start, Some(x.spp));
    (j.proxy, j.vfr, j.rotate, j.interlaced) = (x.flags & PROXY != 0, x.flags & VFR != 0, x.flags & ROTATE != 0, x.flags & INTERLACED != 0);
    j.unix = 1_788_386_400 + n as u64 * 840;
    Ok(j)
}
fn recipe(x: &Item) -> String { format!("{} {} {} {} {} {:?} {:?} {} {} {} {} {} {} {} r5", x.file, x.scene, x.camera, x.secs, x.rate, x.capture, x.size, x.ev, x.wb, x.tint, x.seed, x.start, x.spp, x.flags) }
/// Generate the clips (all, or the ids in `only`) and refresh manifest.json.
pub fn clips(g: &Gfx, out: &Path, only: &[String], force: bool) -> Result<()> {
    let meta = out.join(".meta");
    std::fs::create_dir_all(&meta)?;
    for (n, x) in ITEMS.iter().enumerate() {
        if !only.is_empty() && !only.iter().any(|o| o == x.id) { continue }
        let mp = meta.join(format!("{}.json", x.id));
        let done = std::fs::read(&mp).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).is_some_and(|v| v["recipe"] == json!(recipe(x)) && out.join(x.file).exists());
        if done && !force { continue }
        let j = job(out, x, n)?;
        let t = std::time::Instant::now();
        let mut m = generate(g, &j, &mut |k, of, s| if k % 20 == 0 || k == of { eprintln!("{} {k}/{of} {:.2} fps", x.id, k as f64 / s) })?;
        m["id"] = json!(x.id);
        m["recipe"] = json!(recipe(x));
        m["wall_seconds"] = json!(t.elapsed().as_secs_f64());
        m["file"] = json!(x.file);
        if let Some(s) = m["sidecars"].as_array() { let v: Vec<Value> = s.iter().map(|p| json!(PathBuf::from(p.as_str().unwrap_or("")).strip_prefix(out).map(|q| q.to_string_lossy().into_owned()).unwrap_or_default())).collect(); m["sidecars"] = json!(v) }
        write_atomic(&mp, serde_json::to_string_pretty(&m)?.as_bytes())?;
        eprintln!("{} done: {:.1} MB in {:.0} s", x.id, m["bytes"].as_f64().unwrap_or(0.0) / 1e6, t.elapsed().as_secs_f64());
        manifest(out)?;
    }
    manifest(out)
}
/// Complete the metadata of clips that lack a camera path or chart ground truth, then refresh the manifest. A clip whose framing has changed since it was
/// rendered is left alone (the path would be wrong).
pub fn annotate(g: &Gfx, out: &Path) -> Result<()> {
    for (n, x) in ITEMS.iter().enumerate() {
        let mp = out.join(".meta").join(format!("{}.json", x.id));
        let Some(mut m) = std::fs::read(&mp).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { continue };
        let empty = |k: &str| m[k].as_array().is_none_or(Vec::is_empty);
        if !empty("camera_path") && (x.scene != "chart" || !empty("chart")) { continue }
        let (path, chart) = crate::clip::annotate(g, &job(out, x, n)?)?;
        let (f, stop) = (path[0]["focal_mm"].as_f64().unwrap_or(0.0), path[0]["fstop"].as_f64().unwrap_or(0.0));
        let same = |k: &str, v: f64| (m[k].as_f64().unwrap_or(-1.0) - v).abs() < 1e-3;
        if !same("focal_mm", f) || !same("fstop", if stop > 0.0 { stop } else { 4.0 }) { eprintln!("{}: framing changed since it was rendered, no camera path", x.id); continue }
        (m["camera_path"], m["chart"]) = (json!(path), json!(chart));
        write_atomic(&mp, serde_json::to_string_pretty(&m)?.as_bytes())?;
    }
    manifest(out)
}
/// Re-render one frame of finished clips and compare the decoded code values with the ones handed to the encoder.
pub fn check(g: &Gfx, out: &Path, only: &[String], index: i64) -> Result<Vec<Value>> {
    let mut v = vec![];
    for (n, x) in ITEMS.iter().enumerate() {
        if (!only.is_empty() && !only.iter().any(|o| o == x.id)) || x.flags & (VFR | ROTATE | INTERLACED) != 0 || !out.join(x.file).exists() { continue }
        let j = job(out, x, n)?;
        let r = verify(g, &j, &j.out, index)?;
        eprintln!("{:<20} y {:.1} dB {:+.3}  cb {:.1} dB {:+.3}  cr {:.1} dB {:+.3}", x.id, r["y"]["psnr_db"].as_f64().unwrap_or(0.0), r["y"]["mean_error_codes"].as_f64().unwrap_or(0.0), r["cb"]["psnr_db"].as_f64().unwrap_or(0.0), r["cb"]["mean_error_codes"].as_f64().unwrap_or(0.0), r["cr"]["psnr_db"].as_f64().unwrap_or(0.0), r["cr"]["mean_error_codes"].as_f64().unwrap_or(0.0));
        v.push(json!({ "id": x.id, "frame": index, "codes": r }));
    }
    Ok(v)
}
/// Contact sheet of every finished clip (decoded from the files), `cols` x n cells of 480x270.
pub fn sheet(out: &Path, only: &[String], png: &Path, frames_per_clip: usize, pw: u32) -> Result<()> {
    // the manifest, not ITEMS: an older kit has other files
    let m: Value = serde_json::from_slice(&std::fs::read(out.join("manifest.json"))?)?;
    let mut cells: Vec<(u32, u32, Vec<[u8; 3]>)> = vec![];
    for c in m["clips"].as_array().into_iter().flatten() {
        let (id, file, camera) = (c["id"].as_str().unwrap_or(""), c["file"].as_str().unwrap_or(""), c["camera"].as_str().unwrap_or(""));
        if !only.is_empty() && !only.iter().any(|o| o == id) { continue }
        let dur = c["duration"].as_f64().unwrap_or(1.0);
        let (w, h) = (c["width"].as_u64().unwrap_or(1) as u32, c["height"].as_u64().unwrap_or(1) as u32);
        let (w, h) = if c["rotation"] == json!(90) { (h, w) } else { (w, h) };
        for k in 0..frames_per_clip { let t = dur * (2 * k + 1) as f64 / (2 * frames_per_clip) as f64; match preview(&out.join(file), camera, w, h, t, pw, -c["exposure_offset_ev"].as_f64().unwrap_or(0.0) as f32) { Ok(p) => cells.push(p), Err(e) => eprintln!("{id}: {e:#}") } }
    }
    ensure!(!cells.is_empty(), "nothing to show");
    let ch = pw * 9 / 16;
    let cols = if frames_per_clip > 1 { frames_per_clip as u32 } else { 4.min(cells.len() as u32) };
    let mut s = crate::png::Sheet::new(cols * pw, (cells.len() as u32).div_ceil(cols) * ch);
    for (i, (w, h, px)) in cells.iter().enumerate() {
        // fit tall frames into the cell
        let (w, h) = (*w, *h);
        let k = (h as f32 / ch as f32).max(w as f32 / pw as f32).max(1.0);
        let (dw, dh) = ((w as f32 / k) as u32, (h as f32 / k) as u32);
        let d: Vec<[u8; 3]> = (0..dw * dh).map(|q| px[((q / dw) as f32 * k) as usize * w as usize + ((q % dw) as f32 * k) as usize]).collect();
        s.blit(i as u32 % cols * pw + (pw - dw) / 2, i as u32 / cols * ch, dw, dh, &d);
    }
    s.save(png)
}
/// Frame counters, sync, bars, resolution and gradient clips.
pub fn patterns(out: &Path, only: &[String]) -> Result<()> {
    use rayon::prelude::*;
    std::fs::create_dir_all(out.join(".meta"))?;
    let dir = out.join("Patterns");
    std::fs::create_dir_all(&dir)?;
    let mut v: Vec<Value> = std::fs::read(out.join(".meta/patterns.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let todo: Vec<&crate::patterns::Spec> = crate::patterns::SET.iter().filter(|s| if only.is_empty() { !v.iter().any(|x| x["id"] == json!(s.id)) } else { only.iter().any(|o| o == s.id) }).collect();
    let pool = rayon::ThreadPoolBuilder::new().num_threads(2).build()?;
    let made: Vec<Result<Value>> = pool.install(|| todo.par_iter().map(|s| crate::patterns::write(s, &dir)).collect());
    for m in made { let m = m?; v.retain(|x| x["id"] != m["id"]); v.push(m) }
    write_atomic(&out.join(".meta/patterns.json"), serde_json::to_string_pretty(&v)?.as_bytes())?;
    manifest(out)
}
/// Music, narration, effects and ambiences.
pub fn sound(out: &Path) -> Result<()> {
    std::fs::create_dir_all(out.join(".meta"))?;
    let v = crate::audio::write_kit(&out.join("Audio"))?;
    write_atomic(&out.join(".meta/audio.json"), serde_json::to_string_pretty(&v)?.as_bytes())?;
    manifest(out)
}
/// Collect every finished item into manifest.json.
pub fn manifest(out: &Path) -> Result<()> {
    let read = |id: &str| std::fs::read(out.join(".meta").join(format!("{id}.json"))).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    let clips: Vec<Value> = ITEMS.iter().filter_map(|x| read(x.id)).collect();
    let (audio, patterns) = (read("audio").unwrap_or(json!([])), read("patterns").unwrap_or(json!([])));
    let total: u64 = clips.iter().filter_map(|c| c["bytes"].as_u64()).sum();
    let m = json!({ "kit": "Pounce travel film", "generator": "pn-testgen", "reference_camera": "zf_nlog", "note": "exposure_offset_ev / wb_offset_mired / tint_offset are the true deviations of each clip from a correct exposure under D65", "clip_bytes": total, "clips": clips, "patterns": patterns, "audio": audio });
    write_atomic(&out.join("manifest.json"), serde_json::to_string_pretty(&m)?.as_bytes())?;
    write_atomic(&out.join("README.md"), readme(&m).as_bytes())
}
/// Rewrite README.md from manifest.json as it is.
pub fn write_readme(out: &Path) -> Result<()> {
    let m: Value = serde_json::from_slice(&std::fs::read(out.join("manifest.json"))?)?;
    write_atomic(&out.join("README.md"), readme(&m).as_bytes())
}
/// Human-readable index of the kit.
fn readme(m: &Value) -> String {
    let s = |v: &Value| v.as_str().unwrap_or("").to_string();
    let f = |v: &Value| v.as_f64().unwrap_or(0.0);
    let any = |k: &str| m["clips"].as_array().into_iter().flatten().any(|c| c[k].as_array().is_some_and(|v| !v.is_empty()));
    let truth = match (any("camera_path"), any("chart")) { (false, _) => "", (_, false) => ", and the camera path of most clips (empty: the framing in the generator has changed since the clip was rendered)", _ => ", the camera path of most clips (empty: the framing in the generator has changed since the clip was rendered) and, for charts, patch positions with the scene light that reached the sensor" };
    let mut o = "# Pounce travel film kit\n\nGenerated by `pn-testgen` (procedural footage, original sound). Regenerate with `cargo run -p pn-testgen --release --example gen -- kit|patterns|sound --out DIR`; finished items are skipped, `--only id,id --force` redoes some. `manifest.json` has everything below plus shutter, focal length and sidecars@TRUTH@.\n\nOffsets are the true deviation from a correct exposure under D65 (EV, mired: positive = warmer, tint: positive = greener). `zf_nlog` is the reference camera.\n\n## Clips\n\n| id | file | scene | camera | format | EV | mired | tint | MB |\n|---|---|---|---|---|---|---|---|---|\n".replace("@TRUTH@", truth);
    for c in m["clips"].as_array().into_iter().flatten() {
        let r: Vec<f64> = s(&c["fps"]).split('/').filter_map(|x| x.parse().ok()).collect();
        let fps = if r.len() == 2 { r[0] / r[1] } else { 0.0 };
        let mut fm = format!("{}x{} {:.3} {} {}b", c["width"], c["height"], fps, s(&c["codec"]), c["bit_depth"]);
        if f(&c["capture_fps"]) > fps + 1.0 { fm += &format!(", {:.2} fps conformed", f(&c["capture_fps"])) }
        if c["variable_frame_rate"] == json!(true) { fm += ", VFR" }
        if c["rotation"] == json!(90) { fm += ", rotation 90" }
        if !s(&c["interlaced"]).is_empty() { fm += ", interlaced TFF" }
        o += &format!("| {} | {} | {} | {} ({}, {} range) | {fm} | {:+.2} | {:+.0} | {:+.1} | {:.0} |\n", s(&c["id"]), s(&c["file"]), s(&c["scene"]), s(&c["camera"]), s(&c["color_space"]), s(&c["data_level"]), f(&c["exposure_offset_ev"]), f(&c["wb_offset_mired"]), f(&c["tint_offset"]), f(&c["bytes"]) / 1e6);
    }
    o += "\n## Patterns\n\nCounter strip: 34 cells along the top edge (white, black, 24-bit frame number MSB first, 8-bit checksum); read with `pn_testgen::patterns::read_counter`. A/V sync: one white frame and a 40 ms 1 kHz burst on the frame nearest to every whole second, from 1 s.\n\n| id | file | fps | frames |\n|---|---|---|---|\n";
    for p in m["patterns"].as_array().into_iter().flatten() { o += &format!("| {} | {} | {} | {} |\n", s(&p["id"]), s(&p["file"]), s(&p["fps"]), p["frames"]) }
    o += "\n## Sound\n\n| id | file | notes |\n|---|---|---|\n";
    for a in m["audio"].as_array().into_iter().flatten() {
        let n = match s(&a["kind"]).as_str() { "music" => format!("{} BPM, {}, {} beats from t = 0, {:.1} LUFS, {:.1} dBTP", a["info"]["bpm"], s(&a["info"]["key"]), a["info"]["beats"], f(&a["info"]["lufs"]), f(&a["info"]["true_peak_db"])), "narration" => format!("{}, {} lines with exact timings in the manifest, {:.1} LUFS", s(&a["language"]), a["lines"].as_array().map_or(0, Vec::len), f(&a["lufs"])), _ => s(&a["kind"]) };
        o += &format!("| {} | {} | {n} |\n", s(&a["id"]), s(&a["file"]));
    }
    o
}

/// Small named fixtures: "<curve>_<size><fps>_<codec words>" (slog3_4k60_hevc422_10bit, nlog_4k60_hevc_10bit, dlogm_4k60_hevc_10bit, dlog_..., applelog_4k60_prores422hq,
/// hlg_4k25_hevc_10bit, rec709_hd25_h264) become short camera clips; "counter_29.97", "avsync_25", "bars_25", "gradient_25" become patterns; "tone_<level>dbfs.wav",
/// "music_<mood>.wav" and "ambience_<kind>.wav" become sound files. Returns manifest entries.
pub fn make(dir: &Path, names: &[&str], secs: f32) -> Result<Vec<Value>> {
    std::fs::create_dir_all(dir)?;
    let mut g: Option<Gfx> = None;
    let mut out = vec![];
    for name in names {
        let w: Vec<&str> = name.trim_end_matches(".wav").split('_').collect();
        let head = w.first().copied().unwrap_or("");
        let entry = match head {
            "tone" => {
                let db: f32 = w.get(1).map(|s| s.trim_end_matches("dbfs")).and_then(|s| s.parse().ok()).unwrap_or(0.0);
                let a = crate::audio::dsp::db(-db.abs());
                let v: Vec<f32> = (0..(secs * 48000.0) as usize).flat_map(|i| { let s = (std::f32::consts::TAU * 1000.0 * i as f32 / 48000.0).sin() * a; [s, s] }).collect();
                let p = dir.join(format!("{}.wav", name.trim_end_matches(".wav")));
                crate::audio::write_wav(&p, 48000, 2, &v)?;
                json!({ "id": name, "kind": "tone", "file": p })
            }
            "music" => { let (b, i) = crate::audio::music::render(&crate::audio::music::Spec { mood: w.get(1).unwrap_or(&"cinematic").to_string(), bpm: 100.0, secs: secs.max(20.0), seed: 1 }); let p = dir.join(format!("{name}.wav").replace(".wav.wav", ".wav")); crate::audio::write_wav(&p, 48000, 2, &b.interleaved())?; json!({ "id": name, "kind": "music", "file": p, "info": i }) }
            "ambience" => { let p = dir.join(format!("{name}.wav").replace(".wav.wav", ".wav")); crate::audio::write_ambience(&p, w.get(1).copied().unwrap_or("wind"), secs as f64, 1)?; json!({ "id": name, "kind": "ambience", "file": p }) }
            "counter" | "avsync" | "bars" | "gradient" | "resolution" | "ramp" => {
                let rate = w.get(1).copied().unwrap_or("25");
                let s = crate::patterns::SET.iter().find(|s| s.kind == head && s.rate == rate).or_else(|| crate::patterns::SET.iter().find(|s| s.kind == head)).context("no such pattern")?;
                crate::patterns::write(s, dir)?
            }
            _ => {
                let cam = match (head, name.contains("h264")) { ("slog3", true) => "a7rv_slog3_i", ("slog3", _) => "a7rv_slog3", ("nlog", _) => "zf_nlog", ("dlogm", _) => "mini4pro_dlogm", ("dlog", _) => "pocket4_dlog", ("applelog", _) => "iphone_applelog", ("hlg", _) => "zf_hlg", ("rec709", _) => "rec709_h264", _ => bail!("unknown fixture '{name}'") };
                let sz = w.get(1).copied().unwrap_or("4k60");
                let (size, fps) = if let Some(f) = sz.strip_prefix("8k") { ((7680, 4320), f) } else if let Some(f) = sz.strip_prefix("4k") { (UHD, f) } else if let Some(f) = sz.strip_prefix("hd") { ((1920, 1080), f) } else { bail!("unknown size in '{name}'") };
                let p = profile(cam)?;
                let mut j = Job::new("dunes", cam, dir.join(format!("{name}.{}", p.ext)));
                (j.seconds, j.size, j.spp) = (secs, size, Some(2));
                j.rate = FrameRate::parse(if fps.is_empty() { "60" } else { fps }).with_context(|| format!("bad rate in '{name}'"))?;
                if g.is_none() { g = Some(Gfx::new(1.0)?) }
                generate(g.as_ref().unwrap(), &j, &mut |_, _, _| {})?
            }
        };
        out.push(entry);
    }
    Ok(out)
}
