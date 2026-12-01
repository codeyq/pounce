//! `generate`: scene -> camera clip.
use crate::encode::*;
use crate::engine::*;
use crate::profile::*;
use crate::scenes;
use crate::sink::*;
use crate::vendor::*;
use pn_base::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Job { pub scene: String, pub camera: String, pub seconds: f32, pub rate: FrameRate, /* sensor frame rate for conformed slow motion */ pub capture: Option<FrameRate>, pub size: (u32, u32), pub out: PathBuf, pub exposure: f32, pub wb_mired: f32, pub tint: f32, pub seed: u32, pub spp: Option<u32>, pub start: f32, pub unix: u64, pub serial: u32, pub duty: f32, pub proxy: bool, /* phone-like variable frame durations */ pub vfr: bool, /* store turned with a rotation flag */ pub rotate: bool, /* weave 2 fields per frame (rate = frame rate) */ pub interlaced: bool, /* use the product's own writer where it can */ pub media: bool }
impl Job {
    pub fn new(scene: &str, camera: &str, out: impl Into<PathBuf>) -> Job { Job { scene: scene.into(), camera: camera.into(), seconds: 8.0, rate: FrameRate::new(60000, 1001), capture: None, size: (3840, 2160), out: out.into(), exposure: 0.0, wb_mired: 0.0, tint: 0.0, seed: 1, spp: None, start: 0.0, unix: 1_788_400_000, serial: 4_012_345, duty: 1.0, proxy: false, vfr: false, rotate: false, interlaced: false, media: false } }
}
/// Shutter time for a 180° shutter at the sensor rate.
fn shutter(rate: FrameRate) -> f32 { (0.5 / rate.fps()) as f32 }
/// Time scale of variable frame durations.
const VTS: u32 = 600;
/// (variable frame durations, frames, sensor rate, seconds of the world that were shot). Durations are constant (empty), or those of a phone that drops to
/// 24 fps in dim light, jitters and skips frames.
fn timing(j: &Job) -> (Vec<u32>, i64, FrameRate, f32) {
    let mut durs = vec![];
    if j.vfr {
        let mut rng = crate::math::Rng::new(j.seed as u64 ^ 0x7F12);
        let mut t = 0f64;
        while t < j.seconds as f64 { let base = if (0.45..0.65).contains(&(t / j.seconds as f64)) { 25 } else { 20 }; let d = match rng.below(24) { 0 => base * 2, 1 => base + 1, 2 => base - 1, _ => base }; durs.push(d); t += d as f64 / VTS as f64 }
    }
    let frames = if j.vfr { durs.len() as i64 } else { ((j.seconds as f64 * j.rate.fps()).round() as i64).max(1) };
    let cap = j.capture.unwrap_or(j.rate);
    (durs, frames, cap, (frames as f64 / cap.fps()) as f32)
}
/// Render and encode one clip. Returns its manifest entry.
pub fn generate(g: &Gfx, j: &Job, progress: &mut dyn FnMut(i64, i64, f64)) -> Result<Value> {
    let info = scenes::find(&j.scene)?;
    let p = profile(&j.camera)?;
    let mut sc = scenes::make(&j.scene, j.seed)?;
    sc.prepare(g)?;
    let (durs, frames, cap, real) = timing(j);
    let sh = if j.interlaced { shutter(FrameRate::new(cap.num * 2, cap.den)) } else { shutter(cap) };
    let time = |n: i64| if j.vfr { durs[..n as usize].iter().sum::<u32>() as f32 / VTS as f32 } else { (n as f64 / cap.fps()) as f32 };
    let (w, h) = j.size;
    let o = RenderOpts { w, h, spp: j.spp.unwrap_or(info.spp), dur: real, shutter: sh, seed: j.seed, ..Default::default() };
    let lens = LensOpts { gain: 2f32.powf(info.gain_ev), vignette: info.vignette, bloom: info.bloom, wb: info.wb, ca: 0.6 * w.max(h) as f32 / 3840.0 };
    let enc = CameraEncoder::new(g, p.clone(), Shoot { exposure: j.exposure, wb_mired: j.wb_mired, tint: j.tint, iso_gain: info.iso_gain, seed: j.seed, rotate: j.rotate, ..Default::default() })?;
    let tmp = j.out.with_extension("gen.wav");
    let has_audio = p.audio != Audio::None && j.capture.is_none();
    let secs = if j.vfr { durs.iter().sum::<u32>() as f64 / VTS as f64 } else { frames as f64 / j.rate.fps() };
    let sound = if has_audio { crate::audio::ambience::ambience(info.audio, secs, j.seed).interleaved() } else { vec![] };
    if has_audio { crate::audio::write_wav(&tmp, 48000, 2, &sound)? }
    let tc = ((j.unix + 8 * 3600) % 86400) as i64 * j.rate.nominal();
    let (cw, ch) = if j.rotate { (h, w) } else { (w, h) };
    let spec = VideoSpec { w: cw, h: ch, rate: j.rate, bitrate: p.bitrate(w, h, j.rate.fps()), timecode: matches!(p.vendor, Vendor::Nikon | Vendor::Apple | Vendor::DjiHandheld).then(|| j.rate.timecode(tc, false)), audio: has_audio.then(|| tmp.clone()), interlaced: j.interlaced, no_b: j.vfr };
    let mut pipe = Out::open(&j.out, &p, &spec, enc.pix_fmt(), j.media)?;
    let t0 = std::time::Instant::now();
    let mut gpu_ms = 0.0;
    let mut cover = None;
    let mut chart = vec![];
    for n in 0..frames {
        let t = j.start + time(n);
        let (tex, ms) = g.render(sc.as_mut(), t, &o)?;
        let tex = g.lens(&tex, &lens)?;
        gpu_ms += ms;
        if j.interlaced {
            // top field at t, bottom field half a frame later
            let (b, ms) = g.render(sc.as_mut(), t + (0.5 / cap.fps()) as f32, &o)?;
            let b = g.lens(&b, &lens)?;
            gpu_ms += ms;
            let (mut a, b) = (enc.bytes(g, &tex, n as u32 * 2)?, enc.bytes(g, &b, n as u32 * 2 + 1)?);
            let row = cw as usize * if p.codec.bits() > 8 { 2 } else { 1 };
            for y in (1..a.len() / row).step_by(2) { let luma = ch as usize; let yy = if y < luma { y } else { luma + (y - luma) }; a[yy * row..(yy + 1) * row].copy_from_slice(&b[yy * row..(yy + 1) * row]) }
            pipe.raw(a)?;
            progress(n + 1, frames, t0.elapsed().as_secs_f64());
            continue;
        }
        if j.scene == "chart" && (n == 0 || n == frames / 2) { chart.push(chart_truth(&g.read(&tex)?, &sc.pose(t, real), w, h, n)) }
        if n == frames / 3 { let px = g.read(&tex)?; let (tw, th, rgb) = tonemap(&px, w, h, 960, j.exposure); cover = Some((tw, th, rgb)) }
        pipe.frame(g, &enc, &tex, n as u32)?;
        progress(n + 1, frames, t0.elapsed().as_secs_f64());
    }
    pipe.finish(&sound)?;
    let _ = std::fs::remove_file(&tmp);
    let pose = sc.pose(j.start, real);
    let jpeg = cover.as_ref().and_then(|(tw, th, rgb)| jpeg(*tw, *th, rgb).ok());
    let facts = ClipFacts { w: cw, h: ch, rate: j.rate, capture: cap, frames, unix: j.unix, tc, focal: pose.focal, fstop: if pose.fstop > 0.0 { pose.fstop } else { 4.0 }, shutter: sh, iso: ((p.iso as f32 * info.iso_gain) as u32).max(100), cct: 5600, lat: 46.4983, lon: 11.8512, alt: 1604.0, serial: j.serial, cover: jpeg };
    let mut side = finish(&j.out, &p, &facts)?;
    if j.vfr || j.rotate {
        let mut m = crate::mp4::Movie::open(&j.out)?;
        if j.vfr { m.set_video_timing(VTS, &durs)? }
        if j.rotate { m.set_rotation_90(ch) }
        m.save()?;
    }
    if p.vendor == Vendor::DjiDrone {
        let srt = j.out.with_extension("SRT");
        let p0 = sc.pose(j.start, real).pos;
        let text = dji_srt(&p, &facts, |t| { let q = sc.pose(j.start + t as f32, real).pos; ((q[2] - p0[2]) as f64, (q[0] - p0[0]) as f64, (q[1] as f64).max(1.2)) });
        std::fs::write(&srt, text)?;
        side.push(srt);
    }
    if j.proxy && matches!(p.vendor, Vendor::DjiDrone | Vendor::DjiHandheld) {
        // low-resolution proxy next to the original
        let lrf = j.out.with_extension("LRF");
        let s = if w >= h { "scale=1280:720" } else { "scale=720:1280" };
        let mut a = vec!["-i", j.out.to_str().unwrap_or_default(), "-map", "0:v:0", "-map", "0:a?", "-vf", s, "-c:v", "libx264", "-preset", "veryfast", "-threads", "4", "-b:v", "6M", "-pix_fmt", "yuv420p", "-c:a", "copy", "-map_metadata", "-1", "-f", "mp4"];
        let l = lrf.to_string_lossy().into_owned();
        a.push(&l);
        ffmpeg(&a)?;
        side.push(lrf);
    }
    let size = std::fs::metadata(&j.out)?.len();
    let path = camera_path(sc.as_ref(), j.start, real);
    let wb = wb_matrix(j.wb_mired as f64, j.tint as f64).apply([1.0; 3]);
    Ok(json!({
        "file": j.out, "sidecars": side, "bytes": size, "scene": j.scene, "scene_title": info.title, "motion": info.motion, "camera": p.id, "camera_name": p.name, "make": p.make, "model": p.model,
        "color_space": p.space, "data_level": if p.full { "full" } else { "video" }, "tags": { "primaries": p.primaries, "transfer": p.transfer, "matrix": p.matrix_tag }, "codec": p.codec, "bit_depth": p.codec.bits(),
        "width": w, "height": h, "fps": format!("{}/{}", j.rate.num, j.rate.den), "capture_fps": cap.fps(), "variable_frame_rate": j.vfr, "interlaced": if j.interlaced { "tff" } else { "" }, "rotation": if j.rotate { 90 } else { 0 }, "frames": frames, "duration": secs, "shutter": sh, "start_timecode": spec.timecode,
        "focal_mm": facts.focal, "fstop": facts.fstop, "iso": facts.iso, "exposure_offset_ev": j.exposure, "wb_offset_mired": j.wb_mired, "tint_offset": j.tint, "wb_neutral_rgb_rec2020": wb, "seed": j.seed, "spp": o.spp,
        "chart": chart, "camera_path": path, "gpu_ms_per_frame": gpu_ms / frames as f64, "audio": if has_audio { info.audio } else { "" },
    }))
}
/// 17 camera poses over the clip.
fn camera_path(sc: &dyn Scene, start: f32, real: f32) -> Vec<Value> {
    (0..=16).map(|k| { let t = real * k as f32 / 16.0; let q = sc.pose(start + t, real); json!({ "t": t, "pos": q.pos, "fwd": q.fwd, "up": q.up, "focal_mm": q.focal, "fstop": q.fstop, "focus_m": q.focus }) }).collect()
}
/// Camera path and chart ground truth of a clip that was written without them (renders two frames of a chart, nothing otherwise).
pub fn annotate(g: &Gfx, j: &Job) -> Result<(Vec<Value>, Vec<Value>)> {
    let info = scenes::find(&j.scene)?;
    let mut sc = scenes::make(&j.scene, j.seed)?;
    sc.prepare(g)?;
    let (_, frames, cap, real) = timing(j);
    let (w, h) = j.size;
    let o = RenderOpts { w, h, spp: j.spp.unwrap_or(info.spp), dur: real, shutter: shutter(cap), seed: j.seed, ..Default::default() };
    let lens = LensOpts { gain: 2f32.powf(info.gain_ev), vignette: info.vignette, bloom: info.bloom, wb: info.wb, ca: 0.6 * w.max(h) as f32 / 3840.0 };
    let mut chart = vec![];
    if j.scene == "chart" {
        for n in [0, frames / 2] { let t = j.start + (n as f64 / cap.fps()) as f32; let (tex, _) = g.render(sc.as_mut(), t, &o)?; chart.push(chart_truth(&g.read(&g.lens(&tex, &lens)?)?, &sc.pose(t, real), w, h, n)) }
    }
    Ok((camera_path(sc.as_ref(), j.start, real), chart))
}
/// Where the chart patches are in a frame and the scene-linear Rec.2020 light that reached the sensor there (before exposure/WB offsets and noise).
fn chart_truth(px: &[[f32; 4]], pose: &Pose, w: u32, h: u32, n: i64) -> Value {
    let refl = scenes::chart::checker_rec2020();
    let r = (w as i32 / 320).max(2);
    let patches: Vec<Value> = scenes::chart::patch_points().iter().enumerate().map(|(i, p)| {
        let uv = pose.project(*p, w, h);
        let (cx, cy) = ((uv[0] * w as f32) as i32, (uv[1] * h as f32) as i32);
        let (mut s, mut k) = ([0f64; 3], 0.0);
        for dy in -r..=r { for dx in -r..=r { let (x, y) = ((cx + dx).clamp(0, w as i32 - 1), (cy + dy).clamp(0, h as i32 - 1)); let v = px[(y as u32 * w + x as u32) as usize]; for e in 0..3 { s[e] += v[e] as f64 } k += 1.0 } }
        let m = s.map(|v| v / k);
        if i < 24 { json!({ "kind": "checker", "index": i, "reflectance": refl[i], "uv": uv, "linear_rec2020": m }) } else { json!({ "kind": "wedge", "index": i - 24, "nominal": scenes::chart::wedge(i - 24), "uv": uv, "linear_rec2020": m }) }
    }).collect();
    json!({ "frame": n, "patches": patches })
}
/// 4:2:0 JPEG through ffmpeg.
pub fn jpeg(w: u32, h: u32, rgb: &[[u8; 3]]) -> Result<Vec<u8>> {
    use std::io::Write;
    let mut c = std::process::Command::new("ffmpeg").args(["-v", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &format!("{w}x{h}"), "-i", "-", "-frames:v", "1", "-pix_fmt", "yuvj420p", "-q:v", "4", "-f", "mjpeg", "-"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn()?;
    let d: Vec<u8> = bytemuck::cast_slice(rgb).to_vec();
    let mut i = c.stdin.take().context("stdin")?;
    let th = std::thread::spawn(move || { let _ = i.write_all(&d); });
    let o = c.wait_with_output()?;
    let _ = th.join();
    ensure!(o.status.success() && !o.stdout.is_empty(), "jpeg encoding failed");
    Ok(o.stdout)
}
/// Compare decoded code values of a frame with what was sent to the encoder.
pub fn verify(g: &Gfx, j: &Job, path: &Path, index: i64) -> Result<Value> {
    let info = scenes::find(&j.scene)?;
    let p = profile(&j.camera)?;
    let mut sc = scenes::make(&j.scene, j.seed)?;
    sc.prepare(g)?;
    let (_, _, cap, real) = timing(j);
    let (w, h) = j.size;
    let o = RenderOpts { w, h, spp: j.spp.unwrap_or(info.spp), dur: real, shutter: shutter(cap), seed: j.seed, ..Default::default() };
    let lens = LensOpts { gain: 2f32.powf(info.gain_ev), vignette: info.vignette, bloom: info.bloom, wb: info.wb, ca: 0.6 * w.max(h) as f32 / 3840.0 };
    let enc = CameraEncoder::new(g, p.clone(), Shoot { exposure: j.exposure, wb_mired: j.wb_mired, tint: j.tint, iso_gain: info.iso_gain, seed: j.seed, rotate: j.rotate, ..Default::default() })?;
    // stateful scenes (ocean foam) are stepped from the start
    let mut tex = None;
    for n in (index - 1).max(0)..=index { let (t, _) = g.render(sc.as_mut(), j.start + (n as f64 / cap.fps()) as f32, &o)?; tex = Some(t) }
    let tex = g.lens(&tex.unwrap(), &lens)?;
    let want = split_codes(&enc, &enc.bytes(g, &tex, index as u32)?, w, h);
    let got = decode_frame(path, &p, w, h, index)?;
    let mut r = serde_json::Map::new();
    for (k, name) in ["y", "cb", "cr"].iter().enumerate() {
        let n = want[k].len().min(got[k].len());
        let (mut se, mut bias, mut mx) = (0f64, 0f64, 0i32);
        for i in 0..n { let d = got[k][i] as i32 - want[k][i] as i32; se += (d * d) as f64; bias += d as f64; mx = mx.max(d.abs()) }
        let max = ((1u32 << p.codec.bits()) - 1) as f64;
        let mse = se / n as f64;
        r.insert(name.to_string(), json!({ "psnr_db": if mse > 0.0 { 10.0 * (max * max / mse).log10() } else { 99.0 }, "mean_error_codes": bias / n as f64, "max_error_codes": mx }));
    }
    Ok(Value::Object(r))
}
/// Decode one frame of a generated clip and render it for a Rec.709 display: code values -> scene light -> product display transform.
/// Returns (w, h, rgb) about `pw` pixels wide. `ev` compensates the clip's exposure offset for viewing.
pub fn preview(path: &Path, camera: &str, w: u32, h: u32, secs: f64, pw: u32, ev: f32) -> Result<(u32, u32, Vec<[u8; 3]>)> {
    use pn_color::*;
    let p = profile(camera)?;
    let [y, cb, cr] = decode_frame_at(path, &p, w, h, secs)?;
    let (cw, ch) = p.codec.sub();
    let max = ((1u32 << p.codec.bits()) - 1) as f64;
    let s = (1u32 << (p.codec.bits() - 8)) as f64;
    let (yo, ys, co, cs_) = if p.full { (0.0, max, (1u32 << (p.codec.bits() - 1)) as f64, max) } else { (16.0 * s, 219.0 * s, 128.0 * s, 224.0 * s) };
    let (kr, kb) = if p.matrix == 9 { (0.2627, 0.0593) } else { (0.2126, 0.0722) };
    let kg = 1.0 - kr - kb;
    let cs = p.color();
    let to = cs.gamut.to(Gamut::Rec2020);
    let step = (w.max(h) / pw.max(1)).max(1);
    let (ow, oh) = (w / step, h / step);
    let wc = w / cw;
    let display = p.display();
    let mut lin = vec![[0f32; 4]; (ow * oh) as usize];
    let mut out = vec![[0u8; 3]; (ow * oh) as usize];
    for j in 0..oh { for i in 0..ow {
        let (mut a, mut n) = ([0f64; 3], 0.0);
        for dj in (0..step).step_by((step as usize / 2).max(1)) { for di in (0..step).step_by((step as usize / 2).max(1)) {
            let (x, yy) = (i * step + di, j * step + dj);
            let l = (y[(yy * w + x) as usize] as f64 - yo) / ys;
            let k = ((yy / ch) * wc + x / cw) as usize;
            let (u, v) = ((cb[k] as f64 - co) / cs_, (cr[k] as f64 - co) / cs_);
            let r = l + 2.0 * (1.0 - kr) * v;
            let b = l + 2.0 * (1.0 - kb) * u;
            let g = (l - kr * r - kb * b) / kg;
            let c = if display { [r, g, b] } else { to.apply([r, g, b].map(|e| cs.tf.decode(e))) };
            for e in 0..3 { a[e] += c[e] }
            n += 1.0;
        } }
        let a = a.map(|v| v / n);
        lin[(j * ow + i) as usize] = [a[0] as f32, a[1] as f32, a[2] as f32, 1.0];
        if display { out[(j * ow + i) as usize] = a.map(|v| (v * 255.0 + 0.5).clamp(0.0, 255.0) as u8) }
    } }
    if display { return Ok((ow, oh, out)) }
    Ok(tonemap(&lin, ow, oh, ow, ev))
}
