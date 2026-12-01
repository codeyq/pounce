//! Picture analysis: shot boundaries, per-shot statistics, sharpness/exposure quality, motion estimate.
use crate::frames::{FrameFault, FrameServer};
use pn_base::*;
use pn_gpu::*;
use pn_model::*;
use pn_render::*;
use std::sync::Arc;

const GW: u32 = 64;
const GH: u32 = 36;
#[derive(Clone, Debug, serde::Serialize)]
pub struct Cut {
    pub frame: i64,
    pub t: f64,
    pub score: f32,
}
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Shot {
    pub start: f64,
    pub end: f64,
    pub luma: f32,
    pub sharpness: f32,
    pub motion: f32,
    pub saturation: f32,
    pub clipped: f32,
    pub keeper: f32,
}
/// One tiny RGBA frame per source frame (camera code values, no transforms).
struct Tiny {
    frames: Vec<Vec<[f32; 4]>>,
    rate: FrameRate,
    step: i64,
}

/// A throwaway single-clip timeline over a media item.
pub fn media_timeline(p: &Project, m: &MediaItem, stream: u32) -> (ProjectRef, SequenceRef) {
    let mut proj = Project { next_id: p.next_id, color: p.color.clone(), camera_rules: p.camera_rules.clone(), ..Default::default() };
    let mut m2 = m.clone();
    m2.offline = false;
    proj.media.insert(m.id, Arc::new(m2));
    let v = m.info.video.get(stream as usize).or(m.info.video.first()).cloned().unwrap_or_default();
    let rate = if v.rate.num > 0 { v.rate } else { FrameRate::new(30, 1) };
    let (cid, tid) = (proj.new_id(), proj.new_id());
    let dur = rate.from_frame(v.frames.max(1));
    let c = Clip { id: cid, media: m.id, stream, dur, name: m.name.clone(), ..Default::default() };
    let s = Sequence {
        rate,
        width: v.width.max(16) & !1,
        height: v.height.max(16) & !1,
        video: vec![Arc::new(Track { id: tid, clips: vec![Arc::new(c)], ..Default::default() })],
        ..Default::default()
    };
    let sid = proj.add_sequence(s);
    let proj = Arc::new(proj);
    let s = proj.seq(sid).unwrap().clone();
    (proj, s)
}
/// A media item as a timeline of its own, for the source side of the viewer: picture, every audio stream, its timecode and its marks.
pub fn source_timeline(p: &Project, m: &MediaItem) -> (ProjectRef, SequenceRef) {
    let mut proj = Project {
        next_id: p.next_id,
        color: p.color.clone(),
        camera_rules: p.camera_rules.clone(),
        default_rate: p.default_rate,
        ..Default::default()
    };
    proj.media.insert(m.id, Arc::new(MediaItem { offline: false, ..m.clone() }));
    let still = m.info.is_still();
    let v = m.info.video.first();
    let rate = match v {
        Some(v) if !still && v.rate.num > 0 => v.rate,
        _ => p.default_rate,
    };
    let film = v.filter(|_| !still).map(|v| rate.from_frame(v.frames.max(1))).unwrap_or_default();
    let sound = m.info.audio.iter().map(|a| a.duration).max().unwrap_or_default();
    let dur = match film.max(sound).max(if film.0 == 0 && sound.0 == 0 { m.info.duration } else { Time::ZERO }) {
        Time(0) => Time::SECOND * 5,
        d => d,
    };
    let dur = rate.from_frame(rate.to_frame(dur - Time(1)) + 1);
    let mut track = |kind, stream: u32| {
        let c = Clip { id: proj.new_id(), media: m.id, stream, dur, name: m.name.clone(), ..Default::default() };
        Arc::new(Track { id: proj.new_id(), kind, clips: vec![Arc::new(c)], ..Default::default() })
    };
    let video = if v.is_some() { vec![track(TrackKind::Video, 0)] } else { vec![] };
    let audio = (0..m.info.audio.len().min(16) as u32).map(|i| track(TrackKind::Audio, i)).collect();
    let (w, h) = v.map_or((p.default_w, p.default_h), |v| (v.width, v.height));
    let start_tc = match (m.info.start_tc, m.info.tc_rate) {
        (Some(f), Some(r)) => r.from_frame(f),
        (Some(f), None) => rate.from_frame(f),
        _ => Time::ZERO,
    };
    let s = Sequence {
        name: m.name.clone(),
        rate,
        width: w.max(16) & !1,
        height: h.max(16) & !1,
        start_tc,
        drop_frame: m.info.drop_frame,
        video,
        audio,
        mark_in: m.mark_in,
        mark_out: m.mark_out,
        ..Default::default()
    };
    let sid = proj.add_sequence(s);
    let proj = Arc::new(proj);
    let s = proj.seq(sid).unwrap().clone();
    (proj, s)
}
/// A temporary timeline with items one behind the other, each from its beginning: (media, where it begins, how long it is). Places between two pictures
/// of the timeline stay as they are.
pub fn reel_timeline(p: &Project, name: &str, pieces: &[(Id, Time, Time)]) -> (ProjectRef, SequenceRef) {
    let mut proj = Project { next_id: p.next_id, color: p.color.clone(), camera_rules: p.camera_rules.clone(), default_rate: p.default_rate, ..Default::default() };
    let list: Vec<(&Arc<MediaItem>, Time, Time)> = pieces.iter().filter_map(|x| Some((p.media.get(&x.0)?, x.1, x.2))).collect();
    // the rate and the size that most of it has
    let mut kinds: Vec<(FrameRate, (u32, u32), Time)> = vec![];
    for (m, _, len) in &list {
        let Some(v) = m.info.video.first().filter(|v| v.rate.num > 0) else { continue };
        match kinds.iter_mut().find(|k| (k.0, k.1) == (v.rate, (v.width, v.height))) {
            Some(k) => k.2 += *len,
            None => kinds.push((v.rate, (v.width, v.height), *len)),
        }
        proj.media.insert(m.id, Arc::new(MediaItem { offline: false, ..(***m).clone() }));
    }
    let (rate, (w, h), _) = kinds.into_iter().max_by_key(|k| k.2).unwrap_or((p.default_rate, (p.default_w, p.default_h), Time::ZERO));
    let streams = list.iter().map(|x| x.0.info.audio.len()).max().unwrap_or(0).min(16) as u32;
    let mut track = |kind, stream: u32| {
        let has = |m: &MediaItem| kind == TrackKind::Video || (stream as usize) < m.info.audio.len();
        let clips = list.iter().filter(|x| has(x.0)).map(|(m, start, dur)| Arc::new(Clip { id: proj.new_id(), media: m.id, stream, start: *start, dur: *dur, name: m.name.clone(), ..Default::default() })).collect();
        Arc::new(Track { id: proj.new_id(), kind, clips, ..Default::default() })
    };
    let video = vec![track(TrackKind::Video, 0)];
    let audio = (0..streams).map(|i| track(TrackKind::Audio, i)).collect();
    let s = Sequence { name: name.into(), rate, width: w.max(16) & !1, height: h.max(16) & !1, video, audio, ..Default::default() };
    let sid = proj.add_sequence(s);
    let proj = Arc::new(proj);
    let s = proj.seq(sid).unwrap().clone();
    (proj, s)
}
fn sample(
    fs: &Arc<FrameServer>,
    p: &Project,
    m: &MediaItem,
    from: i64,
    to: i64,
    step: i64,
    progress: &dyn Fn(f64),
    cancelled: &dyn Fn() -> bool,
) -> Result<Tiny> {
    let (proj, seq) = media_timeline(p, m, 0);
    let n = seq.frame_count();
    let (a, b) = (from.clamp(0, n), to.clamp(0, n));
    ensure!(b > a, "nothing to analyse");
    let o = RenderOpts { raw: true, quality: Quality::Draft, ..RenderOpts::new(GW, GH) };
    let q = &gpu().background;
    let mut out: Vec<Vec<[f32; 4]>> = vec![];
    let (mut seen, mut none) = (0, None);
    let frames = fs.reader(pn_media::Priority::Background);
    let idx: Vec<i64> = (a..b).step_by(step.max(1) as usize).collect();
    for (k, chunk) in idx.chunks(12).enumerate() {
        if cancelled() {
            bail!("cancelled")
        }
        progress(k as f64 * 12.0 / idx.len() as f64);
        autorelease(|| -> Result<()> {
            let mut cmd = q.cmd("analyse");
            let mut bufs = vec![];
            for f in chunk {
                let plan = Plan::build(&proj, &seq, seq.rate.from_frame(*f), &o);
                frames.hint(&plan, 1, 16, seq.rate);
                let set = frames.collect_until(&plan, Some(cancelled));
                ensure!(!cancelled(), "cancelled");
                // what is only late would be a hole that is kept
                // and of a file that cannot be opened there is nothing to say
                let no = |f: &FrameFault| format!("no picture: '{}' is {}: {}", m.name, f.fault.word(), f.text);
                if let Some(f) = set.faults.iter().find(|f| f.late() || f.frame < 0) {
                    bail!("{}", no(f))
                }
                if let Some(f) = set.faults.first() {
                    none.get_or_insert_with(|| no(f));
                }
                let look = frames.lookup(&set);
                let t = q.texture(GW, GH, fmt::RGBA16F);
                let info = Renderer::global().render(&mut cmd, &plan, &look, &t, q)?;
                // the place in the list is the frame number: what is missing repeats the frame before it
                seen += info.complete as usize;
                bufs.push(info.complete.then(|| {
                    let b = q.buffer((GW * GH * 8) as usize);
                    cmd.copy_to_buffer(&t, &b);
                    b
                }));
            }
            cmd.commit().wait()?;
            for b in bufs {
                let same = out.last().cloned().unwrap_or_else(|| vec![[0.0; 4]; (GW * GH) as usize]);
                out.push(b.map_or(same, |b| b.read::<[half::f16; 4]>(0, (GW * GH) as usize).into_iter().map(|p| p.map(|x| x.to_f32())).collect()))
            }
            Ok(())
        })?;
    }
    // a picture that is missing repeats the one before it: there has to be one
    ensure!(seen > 0, "{}", none.unwrap_or_else(|| format!("no picture: none of {} frames of '{}' could be had", idx.len(), m.name)));
    Ok(Tiny { frames: out, rate: seq.rate, step })
}
fn luma(p: &[f32; 4]) -> f32 {
    0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
}
fn hist(f: &[[f32; 4]]) -> [f32; 48] {
    let mut h = [0f32; 48];
    for p in f {
        for c in 0..3 {
            h[c * 16 + ((p[c] * 16.0) as i32).clamp(0, 15) as usize] += 1.0
        }
    }
    for x in &mut h {
        *x /= f.len() as f32
    }
    h
}
fn difference(a: &[[f32; 4]], b: &[[f32; 4]]) -> f32 {
    let (mut dy, mut dc) = (0f32, 0f32);
    for (p, q) in a.iter().zip(b) {
        let (l, m) = (luma(p), luma(q));
        dy += (l - m).abs();
        dc += ((p[0] - l) - (q[0] - m)).abs() + ((p[2] - l) - (q[2] - m)).abs()
    }
    let n = a.len() as f32;
    let (ha, hb) = (hist(a), hist(b));
    let dh: f32 = ha.iter().zip(&hb).map(|(x, y)| (x - y).abs()).sum::<f32>() / 6.0;
    dy / n + 0.5 * dc / n + 0.35 * dh
}
/// Hard cuts with an adaptive threshold. sensitivity 0..1 (0.5 default).
pub fn scene_cuts(
    fs: &Arc<FrameServer>,
    p: &Project,
    m: &MediaItem,
    sensitivity: f32,
    progress: &dyn Fn(f64),
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<Cut>> {
    let t = sample(fs, p, m, 0, i64::MAX, 1, progress, cancelled)?;
    Ok(find_cuts(&t, sensitivity))
}
fn find_cuts(t: &Tiny, sensitivity: f32) -> Vec<Cut> {
    let d: Vec<f32> = t.frames.windows(2).map(|w| difference(&w[0], &w[1])).collect();
    let k = 6.0 - 4.0 * sensitivity.clamp(0.0, 1.0);
    let floor = 0.11 - 0.08 * sensitivity.clamp(0.0, 1.0);
    let mut out: Vec<Cut> = vec![];
    for i in 0..d.len() {
        let (a, b) = (i.saturating_sub(8), (i + 9).min(d.len()));
        let near: Vec<f32> = (a..b).filter(|j| *j != i).map(|j| d[j]).collect();
        let mean = if near.is_empty() { 0.0 } else { near.iter().sum::<f32>() / near.len() as f32 };
        let is_max = (i.saturating_sub(3)..(i + 4).min(d.len())).all(|j| d[j] <= d[i]);
        if is_max && d[i] > floor && d[i] > k * mean.max(0.004) {
            // a flash returns to the same picture two or three frames later
            let flash = (2..=4).any(|s| i + s < t.frames.len() && difference(&t.frames[i], &t.frames[i + s]) < d[i] * 0.25);
            if !flash {
                let f = (i as i64 + 1) * t.step;
                out.push(Cut { frame: f, t: t.rate.from_frame(f).secs(), score: d[i] / (k * mean.max(0.004)) })
            }
        }
    }
    out
}
/// Split a source into shots and rate them (exposure, sharpness, stability) — rough-cut material for agents.
pub fn shots(
    fs: &Arc<FrameServer>,
    p: &Project,
    m: &MediaItem,
    sensitivity: f32,
    progress: &dyn Fn(f64),
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<Shot>> {
    let t = sample(fs, p, m, 0, i64::MAX, 1, progress, cancelled)?;
    let cuts = find_cuts(&t, sensitivity);
    let mut edges: Vec<usize> = vec![0];
    edges.extend(cuts.iter().map(|c| c.frame as usize));
    edges.push(t.frames.len());
    let mut out = vec![];
    for w in edges.windows(2) {
        let fr = &t.frames[w[0]..w[1]];
        if fr.is_empty() {
            continue;
        }
        let mut s = Shot { start: t.rate.from_frame(w[0] as i64).secs(), end: t.rate.from_frame(w[1] as i64).secs(), ..Default::default() };
        let n = fr.len() as f32;
        for f in fr {
            let px = f.len() as f32;
            s.luma += f.iter().map(luma).sum::<f32>() / px / n;
            s.saturation += f
                .iter()
                .map(|p| {
                    let (a, b) = (p[0].max(p[1]).max(p[2]), p[0].min(p[1]).min(p[2]));
                    if a > 0.01 { (a - b) / a } else { 0.0 }
                })
                .sum::<f32>()
                / px
                / n;
            s.clipped += f.iter().filter(|p| luma(p) > 0.97 || luma(p) < 0.01).count() as f32 / px / n;
            let mut e = 0.0;
            for y in 1..GH as usize - 1 {
                for x in 1..GW as usize - 1 {
                    let i = y * GW as usize + x;
                    e += (4.0 * luma(&f[i]) - luma(&f[i - 1]) - luma(&f[i + 1]) - luma(&f[i - GW as usize]) - luma(&f[i + GW as usize]))
                        .abs()
                }
            }
            s.sharpness += e / px / n;
        }
        s.motion = fr.windows(2).map(|w| difference(&w[0], &w[1])).sum::<f32>() / (n - 1.0).max(1.0);
        // heuristics: mid exposure, little clipping, some detail, calm motion, at least a second long
        let dur = (s.end - s.start) as f32;
        s.keeper = ((1.0 - (s.luma - 0.45).abs() * 1.6).clamp(0.0, 1.0) * 0.3
            + (1.0 - s.clipped * 4.0).clamp(0.0, 1.0) * 0.2
            + (s.sharpness * 14.0).clamp(0.0, 1.0) * 0.25
            + (1.0 - s.motion * 10.0).clamp(0.0, 1.0) * 0.15
            + (dur / 2.0).clamp(0.0, 1.0) * 0.1)
            .clamp(0.0, 1.0);
        out.push(s);
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn flat(v: f32, n: usize) -> Vec<Vec<[f32; 4]>> {
        (0..n)
            .map(|i| {
                (0..(GW * GH) as usize)
                    .map(|k| {
                        let x = v + (k % 7) as f32 * 0.01 + i as f32 * 0.0005;
                        [x, x * 0.9, x * 0.8, 1.0]
                    })
                    .collect()
            })
            .collect()
    }
    #[test]
    fn finds_hard_cuts_not_flashes() {
        let mut f = flat(0.2, 30);
        f.extend(flat(0.6, 30));
        f.extend(flat(0.3, 20));
        let t = Tiny { frames: f, rate: FrameRate::new(30, 1), step: 1 };
        let c: Vec<i64> = find_cuts(&t, 0.5).iter().map(|c| c.frame).collect();
        assert_eq!(c, vec![30, 60]);
        let mut f = flat(0.2, 40);
        f[20] = flat(0.95, 1).remove(0);
        let t = Tiny { frames: f, rate: FrameRate::new(30, 1), step: 1 };
        assert!(find_cuts(&t, 0.5).is_empty());
    }
}
