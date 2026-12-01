//! Fixture generation with ffmpeg and comparison against ffprobe.
#![allow(dead_code)]
use pn_base::*;
use pn_demux::*;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

/// $POUNCE_DEMUX_FIXTURES or a directory below the system temp dir; generated files are kept between runs.
pub fn dir() -> PathBuf {
    let d = std::env::var_os("POUNCE_DEMUX_FIXTURES").map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("pounce-demux-fixtures"));
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// Worker threads for generated fixtures and fuzzing; RUST_TEST_THREADS limits them like the test runner.
pub fn workers() -> usize { std::env::var("RUST_TEST_THREADS").ok().and_then(|v| v.parse().ok()).unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| n.get())).clamp(1, 8) }
/// CPU seconds of this thread: hangs show up, a busy machine does not.
pub fn cpu() -> f64 {
    #[repr(C)]
    struct Ts(i64, i64);
    unsafe extern "C" { fn clock_gettime(id: u32, t: *mut Ts) -> i32; }
    let mut t = Ts(0, 0);
    // CLOCK_THREAD_CPUTIME_ID; the struct is what the call fills in
    unsafe { clock_gettime(16, &mut t) };
    t.0 as f64 + t.1 as f64 * 1e-9
}
pub fn have_ffmpeg() -> bool { Command::new("ffmpeg").arg("-version").output().is_ok_and(|o| o.status.success()) && Command::new("ffprobe").arg("-version").output().is_ok_and(|o| o.status.success()) }
/// Runs ffmpeg unless the output exists. Arguments are whitespace separated; `@name` expands to a fixture path, '%20' to a space.
pub fn make(name: &str, args: &str) -> Result<PathBuf> {
    let out = dir().join(name);
    if out.exists() && std::fs::metadata(&out)?.len() > 0 {
        return Ok(out);
    }
    let tmp = dir().join(format!("tmp-{}-{name}", std::process::id()));
    let a: Vec<String> = args.split_whitespace().map(|a| match a.strip_prefix('@') { Some(f) => dir().join(f).to_string_lossy().into_owned(), None => a.replace("%20", " ") }).collect();
    let o = Command::new("ffmpeg").args(["-y", "-hide_banner", "-loglevel", "error", "-nostdin"]).args(&a).args(["-threads", "2"]).arg(&tmp).output()?;
    ensure!(o.status.success(), "ffmpeg failed for {name}: {}", String::from_utf8_lossy(&o.stderr));
    std::fs::rename(&tmp, &out)?;
    Ok(out)
}
pub fn ffprobe(p: &Path) -> Result<Value> {
    let o = Command::new("ffprobe").args(["-v", "error", "-show_packets", "-show_streams", "-show_format", "-of", "json"]).arg(p).output()?;
    ensure!(o.status.success(), "ffprobe failed for {}: {}", p.display(), String::from_utf8_lossy(&o.stderr));
    Ok(serde_json::from_slice(&o.stdout)?)
}
pub fn int(v: &Value) -> Option<i64> { v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok())) }
pub fn s<'a>(v: &'a Value, k: &str) -> &'a str { v[k].as_str().unwrap_or("") }
fn ratio(v: &str) -> Option<(i64, i64)> { let (a, b) = v.split_once(['/', ':'])?; Some((a.parse().ok()?, b.parse().ok()?)) }

#[derive(Clone, Debug)]
pub struct Pkt { pub pos: u64, pub size: u32, pub pts: Option<i64>, pub dts: Option<i64>, pub dur: i64, pub key: bool, pub discard: bool }
pub fn packets(j: &Value, stream: i64) -> Vec<Pkt> {
    j["packets"].as_array().map(|a| a.iter().filter(|p| int(&p["stream_index"]) == Some(stream)).map(|p| Pkt { pos: int(&p["pos"]).unwrap_or(-1) as u64, size: int(&p["size"]).unwrap_or(0) as u32, pts: int(&p["pts"]), dts: int(&p["dts"]), dur: int(&p["duration"]).unwrap_or(0), key: s(p, "flags").starts_with('K'), discard: s(p, "flags").contains('D') }).collect()).unwrap_or_default()
}
fn tags_of(st: &Value) -> (u16, u16, u16, Option<bool>) {
    let prim = match s(st, "color_primaries") { "bt709" => 1, "bt470m" => 4, "bt470bg" => 5, "smpte170m" => 6, "smpte240m" => 7, "bt2020" => 9, "smpte431" => 11, "smpte432" => 12, _ => 2 };
    let trc = match s(st, "color_transfer") { "bt709" => 1, "bt470m" | "gamma22" => 4, "smpte170m" => 6, "linear" => 8, "iec61966-2-4" => 11, "iec61966-2-1" => 13, "bt2020-10" => 14, "bt2020-12" => 15, "smpte2084" => 16, "arib-std-b67" => 18, _ => 2 };
    let mtx = match s(st, "color_space") { "gbr" => 0, "bt709" => 1, "bt470bg" => 5, "smpte170m" => 6, "bt2020nc" => 9, "bt2020c" => 10, "ictcp" => 14, _ => 2 };
    (prim, trc, mtx, match s(st, "color_range") { "pc" => Some(true), "tv" => Some(false), _ => None })
}
fn pix(f: &str) -> (u8, u16, bool) {
    let bits = if f.contains("p16") || f.contains("48") || f.contains("64") { 16 } else if f.contains("p14") { 14 } else if f.contains("p12") { 12 } else if f.contains("p10") || f.contains("x2rgb10") || f.contains("30") || f.contains("210") { 10 } else { 8 };
    let chroma = if f.contains("gbr") || f.contains("rgb") || f.contains("bgr") || f.starts_with("bayer") { 0 } else if f.contains("gray") { 400 } else if f.contains("444") { 444 } else if f.contains("422") { 422 } else { 420 };
    (bits, chroma, f.contains("yuva") || f.contains("rgba") || f.contains("argb") || f.contains("gbrap"))
}
#[derive(Default)]
pub struct Opts {
    /// Fields to leave unchecked, e.g. "pos rate tags".
    pub skip: &'static str,
}
/// Compares everything we know about a file with ffprobe; returns the list of differences.
pub fn compare(p: &Path, skip: &str) -> Vec<String> {
    let mut e: Vec<String> = vec![];
    let on = |k: &str| !skip.split_whitespace().any(|s| s == k);
    // ffprobe reports the start of the KLV / block element, we report the payload
    let lead = if on("klv") { if on("block") { 0 } else { 12 } } else { 25 };
    let same = |ours: u64, theirs: u64| ours >= theirs && ours - theirs <= lead;
    let (j, c, info) = match (ffprobe(p), open(p), probe(p)) {
        (Ok(j), Ok(c), Ok(i)) => (j, c, i),
        (a, b, c) => return vec![format!("{:?} {:?} {:?}", a.err(), b.err(), c.err())],
    };
    let streams = j["streams"].as_array().cloned().unwrap_or_default();
    let of = |k: &str| -> Vec<Value> { streams.iter().filter(|s| s["codec_type"] == k && int(&s["disposition"]["attached_pic"]) != Some(1)).cloned().collect() };
    let (vs, aus) = (of("video"), of("audio"));
    if info.video.len() != vs.len() || info.audio.len() != aus.len() {
        e.push(format!("streams: {} video {} audio, ffprobe {} {}", info.video.len(), info.audio.len(), vs.len(), aus.len()));
        return e;
    }
    // media clock origin: first presented video frame
    let tb = |s: &Value| ratio(s["time_base"].as_str().unwrap_or("1/1")).unwrap_or((1, 1));
    let sec = |v: i64, t: (i64, i64)| v as f64 * t.0 as f64 / t.1 as f64;
    let first_pts = |st: &Value| packets(&j, int(&st["index"]).unwrap_or(0)).iter().filter(|p| !p.discard).filter_map(|p| p.pts).min();
    let origin = vs.first().and_then(|v| Some(sec(first_pts(v)?, tb(v))));
    for (i, st) in vs.iter().enumerate() {
        let (Some(t), v) = (c.nth(Kind::Video, i as u32), &info.video[i]) else { continue };
        let ix = frame_index(t);
        let pk = packets(&j, int(&st["index"]).unwrap_or(0));
        let tb = tb(st);
        let mut bad = 0;
        let mut err = |e: &mut Vec<String>, m: String| {
            bad += 1;
            if bad <= 6 {
                e.push(format!("v{i}: {m}"));
            }
        };
        // presentation order
        let mut shown: Vec<&Pkt> = pk.iter().filter(|p| !p.discard && p.pts.is_some()).collect();
        shown.sort_by_key(|p| p.pts);
        if on("frames") && shown.len() != ix.frames.len() {
            err(&mut e, format!("{} frames, ffprobe {}", ix.frames.len(), shown.len()));
        }
        let p0 = shown.first().and_then(|p| p.pts).unwrap_or(0);
        let f0 = ix.frames.first().map_or(Time::ZERO, |f| f.1);
        if on("frames") {
            for (k, (f, q)) in ix.frames.iter().zip(&shown).enumerate() {
                let smp = &t.samples[f.0 as usize];
                let want = Time(mul_div((q.pts.unwrap_or(0) - p0) * tb.0, FLICKS, tb.1));
                if on("pos") && !same(smp.offset, q.pos) || on("size") && smp.size != q.size {
                    err(&mut e, format!("frame {k}: sample {}+{} ffprobe {}+{}", smp.offset, smp.size, q.pos, q.size));
                }
                if on("pts") && ((f.1 - f0) - want).0.abs() > if on("pts_round") { 1 } else { FLICKS / 900 } {
                    err(&mut e, format!("frame {k}: pts {:.6} ffprobe {:.6}", (f.1 - f0).secs(), want.secs()));
                }
                if smp.sync != q.key && on("sync") {
                    err(&mut e, format!("frame {k}: sync {} ffprobe {}", smp.sync, q.key));
                }
                if on("dur") && q.dur > 0 && (f.2 - Time(mul_div(q.dur * tb.0, FLICKS, tb.1))).0.abs() > if on("pts_round") { 1 } else { FLICKS / 400 } {
                    err(&mut e, format!("frame {k}: dur {:.6} ffprobe {:.6}", f.2.secs(), sec(q.dur, tb)));
                }
            }
        }
        // decode order
        let by_pos: std::collections::HashMap<u64, usize> = t.samples.iter().enumerate().map(|(i, s)| (s.offset, i)).collect();
        if on("order") && on("pos") {
            let ord: Vec<usize> = pk.iter().filter_map(|p| (p.pos..=p.pos + lead).find_map(|o| by_pos.get(&o).copied())).collect();
            if ord.windows(2).any(|w| w[0] >= w[1]) || ord.len() != pk.len() {
                err(&mut e, "decode order differs".to_string());
            }
        }
        if on("dts") && t.samples.windows(2).any(|w| w[1].dts < w[0].dts) {
            err(&mut e, "dts not monotonic".into());
        }
        if on("dts") && t.samples.iter().any(|s| s.dts > s.pts && s.pts >= 0) {
            err(&mut e, "dts after pts".into());
        }
        // stream parameters
        let chk = |e: &mut Vec<String>, name: &str, a: String, b: String| if a != b && on(name) { e.push(format!("v{i}: {name} {a}, ffprobe {b}")) };
        let codec = match s(st, "codec_name") { "prores" => "prores_4xx", "prores_raw" => "prores_raw", "mpeg2video" => "mpeg2", "dnxhd" => "dnxhd", "rawvideo" => "raw_video", "dvvideo" => "dv", "cfhd" => "cineform", x => x }.to_string();
        let mine = if v.codec.starts_with("prores_4") { "prores_4xx".into() } else if v.codec.starts_with("prores_raw") { "prores_raw".into() } else { v.codec.clone() };
        chk(&mut e, "codec", mine, codec);
        chk(&mut e, "size", format!("{}x{}", v.coded_w, v.coded_h), format!("{}x{}", int(&st["width"]).unwrap_or(0), int(&st["height"]).unwrap_or(0)));
        if let Some(sar) = ratio(s(st, "sample_aspect_ratio")).filter(|r| r.0 > 0 && r.1 > 0) {
            if on("sar") && (v.par - sar.0 as f64 / sar.1 as f64).abs() > 1e-3 {
                e.push(format!("v{i}: par {} ffprobe {}", v.par, s(st, "sample_aspect_ratio")));
            }
        }
        let rot = st["side_data_list"].as_array().and_then(|l| l.iter().find_map(|d| int(&d["rotation"]))).unwrap_or(0);
        chk(&mut e, "rotation", v.rotation.to_string(), (-rot).rem_euclid(360).to_string());
        if let Some((a, b)) = ratio(s(st, "r_frame_rate")).filter(|r| r.0 > 0 && r.1 > 0) {
            let (rf, av) = (a as f64 / b as f64, ratio(s(st, "avg_frame_rate")).map_or(0., |r| r.0 as f64 / r.1 as f64));
            let f = v.rate.fps();
            if on("rate") && (f - rf).abs() / rf > 2e-4 && (f - av).abs() / av.max(1e-9) > 2e-4 {
                e.push(format!("v{i}: rate {} ffprobe {} avg {}", v.rate, s(st, "r_frame_rate"), s(st, "avg_frame_rate")));
            }
        }
        let (bits, chroma, alpha) = pix(s(st, "pix_fmt"));
        chk(&mut e, "pix", format!("{}/{}{}", v.bit_depth, v.chroma, if v.alpha { "a" } else { "" }), format!("{bits}/{chroma}{}", if alpha { "a" } else { "" }));
        let (pr, tr, mx, range) = tags_of(st);
        chk(&mut e, "tags", format!("{}/{}/{}", v.tags.primaries, v.tags.transfer, v.tags.matrix), format!("{pr}/{tr}/{mx}"));
        if let Some(r) = range {
            chk(&mut e, "range", v.tags.full_range.to_string(), r.to_string());
        }
        let fo = s(st, "field_order");
        if !fo.is_empty() && fo != "unknown" {
            chk(&mut e, "field", (if !v.interlaced { "progressive" } else if v.top_field_first { "tff" } else { "bff" }).to_string(), match fo { "progressive" => "progressive", "tt" | "bt" | "tb" if fo != "bt" => "tff", "bt" => "bff", "bb" => "bff", x => x }.to_string());
        }
        let prof = s(st, "profile").replace("Rext", "").replace("HiRes", "");
        if on("profile") && matches!(s(st, "codec_name"), "h264" | "av1" | "vp9") && !prof.is_empty() && prof != v.profile {
            e.push(format!("v{i}: profile '{}' ffprobe '{prof}'", v.profile));
        }
        let want = shown.last().map_or(0., |l| sec(l.pts.unwrap_or(0) - p0 + l.dur, tb));
        if on("dur") && on("frames") && (v.duration.secs() - want).abs() > 0.002 {
            e.push(format!("v{i}: duration {:.6} ffprobe {:.6}", v.duration.secs(), want));
        }
    }
    for (i, st) in aus.iter().enumerate() {
        let (Some(t), a) = (c.nth(Kind::Audio, i as u32), &info.audio[i]) else { continue };
        let pk = packets(&j, int(&st["index"]).unwrap_or(0));
        let tb = tb(st);
        let name = s(st, "codec_name");
        let codec = if name.starts_with("pcm_mulaw") { "mulaw" } else if name.starts_with("pcm_alaw") { "alaw" } else if name.starts_with("pcm") { "pcm" } else { name };
        let chk = |e: &mut Vec<String>, name: &str, a: String, b: String| if a != b && on(name) { e.push(format!("a{i}: {name} {a}, ffprobe {b}")) };
        chk(&mut e, "acodec", a.codec.clone(), codec.into());
        chk(&mut e, "arate", a.sample_rate.to_string(), s(st, "sample_rate").into());
        chk(&mut e, "ach", a.channels.to_string(), int(&st["channels"]).unwrap_or(0).to_string());
        if matches!(codec, "pcm" | "mulaw" | "alaw") {
            let d = t.audio.clone().unwrap_or_default();
            let want = format!("{}{}", if name.contains("_f") { "f" } else if name.contains("_u") { "u" } else { "s" }, name[5..].trim_start_matches(|c: char| !c.is_ascii_digit()));
            let mine = format!("{}{}{}", if d.float { "f" } else if d.signed { "s" } else { "u" }, d.bits, if d.bits == 8 { "" } else if d.big_endian { "be" } else { "le" });
            if codec == "pcm" {
                chk(&mut e, "pcm", mine, want.replace("_planar", ""));
            }
            // coalesced runs must cover the same bytes
            let merge = |it: Vec<(u64, u64)>| {
                let mut o: Vec<(u64, u64)> = vec![];
                for (p, n) in it {
                    match o.last_mut() {
                        Some(l) if l.0 + l.1 == p => l.1 += n,
                        _ => o.push((p, n)),
                    }
                }
                o
            };
            let (x, y) = (merge(t.samples.iter().map(|s| (s.offset, s.size as u64)).collect()), merge(pk.iter().map(|p| (p.pos, p.size as u64)).collect()));
            if on("pos") && (x.len() != y.len() || x.iter().zip(&y).any(|(a, b)| !same(a.0, b.0) || a.1 != b.1)) {
                e.push(format!("a{i}: pcm runs {:?}.. ({}), ffprobe {:?}.. ({})", x.iter().take(3).collect::<Vec<_>>(), x.len(), y.iter().take(3).collect::<Vec<_>>(), y.len()));
            }
            let (x, y) = (t.samples.iter().map(|s| s.dur as i64).sum::<i64>() as f64 / t.timescale as f64, pk.iter().map(|p| p.dur).sum::<i64>() as f64 * tb.0 as f64 / tb.1 as f64);
            if on("adur") && (x - y).abs() > 0.002 {
                e.push(format!("a{i}: pcm duration {x:.6} ffprobe {y:.6}"));
            }
        } else if on("apkt") {
            let mut bad = 0;
            let by_pos: std::collections::HashMap<u64, usize> = t.samples.iter().enumerate().map(|(i, s)| (s.offset, i)).collect();
            for (k, q) in pk.iter().enumerate() {
                let Some(smp) = (if on("pos") { (q.pos..=q.pos + lead).find_map(|o| by_pos.get(&o)).map(|i| t.samples[*i]) } else { t.samples.get(k).copied() }) else {
                    bad += 1;
                    if bad < 4 {
                        e.push(format!("a{i}: packet {k} at {} missing", q.pos));
                    }
                    continue;
                };
                let mine = smp.pts as f64 / t.timescale as f64 + t.start.secs();
                let theirs = sec(q.pts.unwrap_or(0), tb) - origin.unwrap_or(if on("pts") { mine - sec(q.pts.unwrap_or(0), tb) } else { 0. }).mul_add(if origin.is_some() { 1. } else { -1. }, 0.);
                if on("size") && smp.size != q.size || on("apts") && (mine - theirs).abs() > if on("pts_round") { 2.5e-5 } else { 2e-3 } {
                    bad += 1;
                    if bad < 4 {
                        e.push(format!("a{i}: packet {k}: size {} pts {mine:.6}, ffprobe {} {theirs:.6}", smp.size, q.size));
                    }
                }
            }
            if on("acount") && pk.len() != t.samples.len() {
                e.push(format!("a{i}: {} packets, ffprobe {}", t.samples.len(), pk.len()));
            }
        }
        let want = int(&st["duration_ts"]).map(|d| sec(d, tb));
        if let Some(w) = want {
            if on("adur") && (a.duration.secs() - w).abs() > 0.05 {
                e.push(format!("a{i}: duration {:.6} ffprobe {w:.6}", a.duration.secs()));
            }
        }
        if let Some(l) = st["tags"]["language"].as_str() {
            chk(&mut e, "lang", a.language.clone(), l.into());
        }
    }
    // timecode
    let tc = streams.iter().find_map(|s| s["tags"]["timecode"].as_str()).or(j["format"]["tags"]["timecode"].as_str());
    if let (Some(tc), true) = (tc, on("tc")) {
        let mine = info.start_tc.zip(info.tc_rate).map(|(n, r)| r.timecode(n, info.drop_frame)).unwrap_or_default();
        if mine != tc {
            e.push(format!("timecode {mine}, ffprobe {tc}"));
        }
    }
    e
}
/// Runs all fixtures (name, ffmpeg arguments, skipped checks) in parallel and panics with every difference.
pub fn run_all(list: &[(&str, &str, &str)]) {
    if !have_ffmpeg() {
        pn_base::skips::missing("ffmpeg");
        return;
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let errors = std::sync::Mutex::new(vec![]);
    std::thread::scope(|sc| {
        for _ in 0..workers() {
            sc.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some((name, args, skip)) = list.get(i) else { break };
                    let e = match make(name, args) {
                        Ok(p) => compare(&p, skip),
                        Err(x) => vec![format!("{x:#}")],
                    };
                    if !e.is_empty() {
                        errors.lock().unwrap().push(format!("{name}:\n    {}", e.join("\n    ")));
                    }
                }
            });
        }
    });
    let mut e = errors.into_inner().unwrap();
    e.sort();
    assert!(e.is_empty(), "{} of {} fixtures differ:\n{}", e.len(), list.len(), e.join("\n"));
    eprintln!("{} fixtures match ffprobe", list.len());
}
