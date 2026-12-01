//! Sound to look at and to listen to (mcp-audio-probe): a picture of the waveform, and a short excerpt.
use super::audio::{Sound, damaged};
use super::*;
use pn_audio::dsp::resample;
use pn_media::Image as Img;

/// Seconds of an excerpt at most.
pub(super) const LONGEST: f64 = 10.0;
const RATE: i64 = 48000;
pub(super) const RATES: [i64; 3] = [16000, 24000, 48000];
impl Sound {
    fn samples(&self) -> (i64, i64) {
        match self {
            Sound::Mix(_, _, (f, t)) => (f.to_scale(RATE), t.to_scale(RATE)),
            Sound::Media(_, _, (f, t), _) => (*f, *t),
        }
    }
    /// Interleaved stereo at 48 kHz, piece by piece, with the sample that each begins with.
    fn each(&self, app: &App, c: &Ctx, (a, b): (i64, i64), f: &mut dyn FnMut(i64, &[f32])) -> Result<()> {
        const PIECE: i64 = RATE;
        let mut at = a;
        let mut buf = vec![0f32; PIECE as usize * 2];
        let mut mix = match self {
            Sound::Mix(p, s, _) => Some((pn_audio::Mixer::new(RATE as u32), p.clone(), s.clone(), pn_audio::RenderOpts { meters: false, ..pn_audio::RenderOpts::offline() })),
            Sound::Media(..) => None,
        };
        while at < b {
            ensure!(!(c.cancelled)(), "cancelled");
            let n = (b - at).min(PIECE) as usize;
            let out = &mut buf[..n * 2];
            match (self, &mut mix) {
                (_, Some((m, p, s, o))) => {
                    m.render(p, s, at, out, &*app.engine.sound.assets, o);
                    if let Some(e) = m.take_fault() {
                        bail!("cannot read the sound of {e}")
                    }
                }
                (Sound::Media(x, layout, _, item), None) => {
                    x.wait_ready(at + n as i64).map_err(|e| anyhow!("cannot read the sound of {}: {e:#}", item.name))?;
                    let ch = x.channels().max(1) as usize;
                    let map = pn_audio::source::channel_map(ch, 0, layout);
                    let (mut src, mut l, mut r) = (vec![0f32; n * ch], vec![0f32; n], vec![0f32; n]);
                    x.read(at, &mut src);
                    map.apply(&src, ch, &mut l, &mut r);
                    out.chunks_exact_mut(2).zip(l.iter().zip(&r)).for_each(|(o, (l, r))| (o[0], o[1]) = (*l, *r));
                }
                _ => bail!("nothing to read"),
            }
            f(at, out);
            at += n as i64;
            (c.progress)((at - a) as f64 / (b - a) as f64, "reading");
        }
        Ok(())
    }
}
fn secs(n: i64) -> f64 {
    (n as f64 / RATE as f64 * 1e6).round() / 1e6
}
/// Lowest, highest and mean square of a column, and whether a sample is at full scale.
#[derive(Clone, Copy)]
struct Column {
    lo: f32,
    hi: f32,
    sq: f64,
    n: u32,
    full: bool,
}
const NOTHING: Column = Column { lo: 0.0, hi: 0.0, sq: 0.0, n: 0, full: false };
/// Two lanes, left above right (one when they are the same): the extent of every column, the RMS brighter inside of it, columns at full scale red, a line
/// in the middle, at full scale and at −6 dB, ticks below.
pub(super) fn picture(app: &App, c: &Ctx, a: &Args, what: &Sound, part: Value) -> Result<Out> {
    let (w, h) = (a.u32("width").unwrap_or(1200), a.u32("height").unwrap_or(300));
    let (from, to) = what.samples();
    let n = to - from;
    let mut cols = vec![[NOTHING; 2]; w as usize];
    let mut apart = false;
    what.each(app, c, (from, to), &mut |at, x| {
        for (i, f) in x.chunks_exact(2).enumerate() {
            let k = (((at - from + i as i64) as i128 * w as i128) / n as i128) as usize;
            apart |= f[0] != f[1];
            for (c, v) in cols[k].iter_mut().zip(f) {
                (c.lo, c.hi) = if c.n == 0 { (*v, *v) } else { (c.lo.min(*v), c.hi.max(*v)) };
                c.sq += (*v as f64).powi(2);
                c.n += 1;
                c.full |= v.abs() >= 1.0;
            }
        }
    })?;
    // a column without a sample of its own (few samples over many columns) is the one before
    for k in 1..cols.len() {
        if cols[k][0].n == 0 {
            cols[k] = cols[k - 1]
        }
    }
    let lanes = if apart { 2 } else { 1 };
    const FOOT: u32 = 12;
    let (back, body, inner, red, line, dim) = ([0.06, 0.06, 0.07, 1.0], [0.18, 0.42, 0.62, 1.0], [0.45, 0.72, 0.92, 1.0], [0.95, 0.25, 0.2, 1.0], [0.32, 0.32, 0.34, 1.0], [0.16, 0.16, 0.17, 1.0]);
    let mut px = vec![back; (w * h) as usize];
    let lane = (h - FOOT) / lanes;
    for l in 0..lanes {
        // full scale is one pixel inside of the lane
        let (mid, half) = ((l * lane) as f32 + (lane as f32 - 1.0) * 0.5, (lane as f32 - 3.0) * 0.5);
        let y = |v: f32| (mid - v.clamp(-1.0, 1.0) * half).round().max(0.0) as u32;
        for (v, c) in [(0.501_187_23, dim), (-0.501_187_23, dim), (1.0, line), (-1.0, line), (0.0, line)] {
            (0..w).for_each(|x| px[(y(v) * w + x) as usize] = c)
        }
        for (x, col) in cols.iter().enumerate() {
            let c = &col[l as usize];
            if c.n == 0 {
                continue;
            }
            let rms = (c.sq / c.n as f64).sqrt() as f32;
            for row in y(c.hi)..=y(c.lo) {
                let i = (row * w) as usize + x;
                let v = (mid - row as f32) / half;
                px[i] = if c.full { red } else if v.abs() <= rms && c.hi - c.lo > 0.0 { inner } else { body };
            }
        }
    }
    // ticks: the smallest round step that leaves room for at least forty pixels
    let per = n as f64 / RATE as f64 / w as f64;
    let step = [0.001, 0.002, 0.005, 0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0, 3600.0].into_iter().find(|s| s / per >= 40.0).unwrap_or(3600.0);
    let first = (from as f64 / RATE as f64 / step).ceil() as i64;
    for k in first.. {
        let x = ((k as f64 * step - from as f64 / RATE as f64) / per).round() as i64;
        if x >= w as i64 {
            break;
        }
        let long = if k % 10 == 0 { FOOT - 1 } else { FOOT / 2 };
        (h - FOOT..h - FOOT + long).for_each(|y| px[(y * w) as usize + x.max(0) as usize] = line);
    }
    let full = cols.iter().filter(|c| c.iter().any(|c| c.full)).count();
    let img = Img { w, h, px, color_space: "srgb".into() };
    let out = Image { bytes: pn_media::encode_image(&img, pn_media::ImageFormat::Png8, 1.0)?, mime: "image/png", label: String::new() };
    let o = with(part, json!({"width": w, "height": h, "lanes": if apart { json!(["left", "right"]) } else { json!(["both"]) }, "seconds_per_px": (per * 1e6).round() / 1e6, "tick_s": step, "long_tick_s": step * 10.0,
        "lines_dbfs": [0, -6], "columns_at_full_scale": full, "shows": "extent of every column; brighter inside of it the RMS; red: samples at full scale"}));
    Ok(Out { json: damaged(o, what.holes(app)), images: vec![out] })
}
/// A WAV of 16 bit in the answer.
pub(super) fn excerpt(app: &App, c: &Ctx, a: &Args, what: &Sound, part: Value) -> Result<Out> {
    let (from, to) = what.samples();
    let long = (to - from) as f64 / RATE as f64;
    ensure!(long <= LONGEST, "an excerpt is at most {LONGEST} seconds, this is {long:.1}; give from and to (a file of any length: render with kind=audio_only)");
    let rate = a.i64("rate").unwrap_or(16000);
    ensure!(RATES.contains(&rate), "rate is 16000, 24000 or 48000");
    let stereo = a.str("channels") == Some("stereo");
    let ratio = RATE as f64 / rate as f64;
    let round = if ratio > 1.0 { resample::reach(ratio) } else { 0 };
    // what lies beside it is heard in the filter, as far as there is something
    let (lo, hi) = match what {
        Sound::Mix(..) => ((from - round).max(0), to + round),
        Sound::Media(x, ..) => ((from - round).max(0), (to + round).min(x.frames())),
    };
    let (mut l, mut r) = (vec![0f32; (lo - (from - round)) as usize], vec![0f32; (lo - (from - round)) as usize]);
    what.each(app, c, (lo, hi), &mut |_, x| {
        for f in x.chunks_exact(2) {
            let m = (f[0] + f[1]) * 0.5;
            let f = if stereo { [f[0], f[1]] } else { [m, m] };
            l.push(f[0]);
            r.push(f[1]);
        }
    })?;
    l.resize((to + round - (from - round)) as usize, 0.0);
    r.resize(l.len(), 0.0);
    let n = ((to - from) as i128 * rate as i128 / RATE as i128) as usize;
    ensure!(n > 0, "nothing to hear: the range is empty");
    let mut data = Vec::with_capacity(n * 4);
    let (mut peak, mut over) = (0f32, 0usize);
    for i in 0..n {
        let f = if ratio > 1.0 { resample::sample(&l, &r, from - round, from as f64 + i as f64 * ratio, ratio) } else { [l[i], r[i]] };
        for v in &f[..1 + stereo as usize] {
            peak = peak.max(v.abs());
            over += (v.abs() > 1.0) as usize;
            data.extend(((v.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes());
        }
    }
    let ch = 1 + stereo as u16;
    let mut b = b"RIFF".to_vec();
    b.extend((36 + data.len() as u32).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend([1u16.to_le_bytes(), ch.to_le_bytes()].concat());
    b.extend((rate as u32).to_le_bytes());
    b.extend((rate as u32 * ch as u32 * 2).to_le_bytes());
    b.extend([(ch * 2).to_le_bytes(), 16u16.to_le_bytes()].concat());
    b.extend(b"data");
    b.extend((data.len() as u32).to_le_bytes());
    b.extend(data);
    let mut o = with(part, json!({"seconds": secs(to - from), "rate": rate, "channels": ch, "bytes": b.len(), "peak_dbfs": if peak > 0.0 { json!((200.0 * (peak as f64).log10()).round() / 10.0) } else { Value::Null }}));
    if over > 0 {
        o["clipped_samples"] = json!(over)
    }
    Ok(Out { json: damaged(o, what.holes(app)), images: vec![Image { bytes: b, mime: "audio/wav", label: String::new() }] })
}
