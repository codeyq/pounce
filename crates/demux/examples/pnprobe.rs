//! pnprobe [--json] [--boxes] [--samples N] [--frames N] FILE...
//! Probe JSON plus a track summary; `--boxes` prints the container structure, `--samples` the first samples of every track in decode order,
//! `--frames` the presentation order, `--json` only the JSON.
use pn_demux::*;
use std::path::Path;
use std::time::Instant;

fn cc(b: &[u8]) -> String { b.iter().map(|&c| if (32..127).contains(&c) { c as char } else { '.' }).collect() }
fn be(b: &[u8]) -> u64 { b.iter().fold(0, |a, x| a << 8 | *x as u64) }
/// ISO-BMFF / QuickTime box tree.
fn boxes(r: &Reader, mut at: u64, end: u64, depth: usize) {
    const INSIDE: [&str; 22] = ["moov", "trak", "mdia", "minf", "stbl", "edts", "dinf", "udta", "mvex", "moof", "traf", "gmhd", "tapt", "tref", "ipro", "sinf", "wave", "NCDT", "CNOP", "meta", "ilst", "stsd"];
    for _ in 0..2000 {
        let h = r.read_some(at, 24);
        if at + 8 > end || h.len() < 8 {
            break;
        }
        let (hdr, size) = match be(&h[..4]) { 1 => (16, be(h.get(8..16).unwrap_or(&[0]))), 0 => (8, end - at), s => (8, s) };
        let t = cc(&h[4..8]);
        println!("{}{t} @{at} +{size}", "  ".repeat(depth + 1));
        if size < hdr {
            break;
        }
        let (body, stop) = (at + hdr, at.saturating_add(size).min(end));
        if INSIDE.contains(&t.as_str()) && depth < 12 {
            let k = r.read_some(body, 8);
            let skip = match t.as_str() { "stsd" => 8, "meta" if k.get(4..8) != Some(b"hdlr") => 4, _ => 0 };
            boxes(r, body + skip, stop, depth + 1);
        }
        at = stop.max(at + 8);
    }
}
/// KLV (MXF), EBML (Matroska) and RIFF/AIFF top levels.
fn structure(r: &Reader, format: &str) {
    match format {
        "mov" | "mp4" | "m4a" | "3gp" => boxes(r, 0, r.len, 0),
        "mxf" => {
            let mut at = 0;
            for _ in 0..400 {
                let h = r.read_some(at, 26);
                if h.len() < 17 || h[..4] != [6, 14, 0x2b, 0x34] {
                    break;
                }
                let (n, k) = if h[16] < 128 { (h[16] as u64, 17) } else { let k = (h[16] & 127) as usize; (be(h.get(17..17 + k).unwrap_or(&[])), 17 + k as u64) };
                println!("  {} @{at} +{n}", h[4..16].iter().map(|b| format!("{b:02x}")).collect::<String>());
                at = at.saturating_add(k).saturating_add(n);
            }
        }
        "wav" | "aiff" => {
            let mut at = 12;
            for _ in 0..200 {
                let h = r.read_some(at, 8);
                if h.len() < 8 {
                    break;
                }
                let n = if format == "wav" { u32::from_le_bytes([h[4], h[5], h[6], h[7]]) as u64 } else { be(&h[4..8]) };
                println!("  {} @{at} +{n}", cc(&h[..4]));
                at += 8 + n + n % 2;
            }
        }
        _ => println!("  (no box view for {format})"),
    }
}
fn main() {
    let (mut files, mut samples, mut frames, mut json, mut tree) = (vec![], 0usize, 0usize, false, false);
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut n = || args.next().and_then(|n| n.parse().ok()).unwrap_or(10);
        match a.as_str() {
            "--samples" => samples = n(),
            "--frames" => frames = n(),
            "--json" => json = true,
            "--boxes" => tree = true,
            _ => files.push(a),
        }
    }
    let mut failed = files.is_empty();
    if failed {
        eprintln!("usage: pnprobe [--json] [--boxes] [--samples N] [--frames N] FILE...");
    }
    for f in &files {
        if let Err(e) = show(f, samples, frames, json, tree) {
            eprintln!("{f}: {e:#}");
            failed = true;
        }
    }
    if failed {
        std::process::exit(1);
    }
}
fn show(f: &str, samples: usize, frames: usize, json: bool, tree: bool) -> pn_base::Result<()> {
    let p = Path::new(f);
    let t0 = Instant::now();
    let c = open(p)?;
    let open_ms = t0.elapsed().as_secs_f64() * 1e3;
    let info = serde_json::to_string_pretty(&probe(p)?)?;
    if json {
        println!("{info}");
        return Ok(());
    }
    println!("== {f}: {} {} in {open_ms:.2} ms", c.format, c.duration.clock());
    if tree {
        structure(&c.reader, &c.format);
    }
    for t in &c.tracks {
        println!("  track {} {:?} '{}' {} ts={} samples={} syncs={} start={:.6} dur={:.6} {:?}{} lang={}", t.id, t.kind, cc(&t.fourcc), t.codec, t.timescale, t.samples.len(), t.samples.iter().filter(|s| s.sync).count(), t.start.secs(), t.duration.secs(), t.framing, if t.open_gop.is_some() { " open-gop" } else { "" }, t.language);
        if let Some(v) = &t.video {
            let ix = frame_index(t);
            println!("    {}x{} {}-bit {} {} par {:?} rot {}{} clap {:?} {} fps{} frames={} leading={} dur={:.6} intra={} {:?}", v.coded_w, v.coded_h, v.bit_depth, v.chroma, v.profile, v.par, v.rotation, if v.mirrored { " mirrored" } else { "" }, v.clap, ix.rate, if ix.vfr { " vfr" } else { "" }, ix.frames.len(), ix.leading.len(), ix.duration.secs(), ix.intra_only, v.tags);
            for (i, f) in ix.frames.iter().take(frames).enumerate() {
                println!("    frame {i}: sample {} pts {:.6} dur {:.6}", f.0, f.1.secs(), f.2.secs());
            }
        }
        if let Some(a) = &t.audio {
            println!("    {} Hz {} ch {} bit{}{}{} bpf={} fpp={} layout={:#x} cookie={}", a.sample_rate, a.channels, a.bits, if a.float { " float" } else { "" }, if a.big_endian { " be" } else { "" }, if a.signed { "" } else { " unsigned" }, a.bytes_per_frame, a.frames_per_packet, a.layout_tag, a.cookie.len());
        }
        if let Some((n, r, d)) = t.timecode {
            println!("    timecode {} ({n} @ {r}{})", r.timecode(n, d), if d { " drop" } else { "" });
        }
        if !t.atoms.is_empty() {
            println!("    atoms: {}", t.atoms.iter().map(|a| format!("{}({})", a.0, a.1.len())).collect::<Vec<_>>().join(" "));
        }
        for d in &t.desc_runs {
            println!("    from sample {}: '{}' {}", d.first, cc(&d.fourcc), d.codec);
        }
        if !t.meta_head.is_empty() {
            println!("    meta: {} bytes", t.meta_head.len());
        }
        t.samples.iter().take(samples).for_each(|s| println!("    {s:?}"));
    }
    c.blobs.iter().for_each(|b| println!("  blob {} ({} bytes)", b.0, b.1.len()));
    println!("{info}");
    Ok(())
}
