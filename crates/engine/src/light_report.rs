//! Light levels of a timeline shot by shot, for HDR10 delivery: measured on the pictures that a render writes.
use crate::light::{Light, Meter};
use crate::{Engine, export::ExportSettings};
use pn_base::*;
use pn_gpu::{fmt, gpu};
use pn_media::Priority;
use pn_model::*;
use pn_render::{Plan, RenderOpts, Renderer};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct Shot {
    /// Frames of the timeline.
    pub from: i64,
    pub to: i64,
    pub timecode: String,
    /// Name of the uppermost clip.
    pub name: String,
    pub light: Light,
    /// The brightest frame.
    pub brightest: i64,
}
#[derive(Clone, Debug, Default, Serialize)]
pub struct LightReport {
    pub shots: Vec<Shot>,
    pub all: Light,
    /// Frames that were measured of those there are.
    pub measured: i64,
    pub frames: i64,
}
/// Parts of [a, b) between edits.
fn shots(s: &Sequence, a: i64, b: i64) -> Vec<(i64, i64)> {
    let mut cuts: Vec<i64> = vec![a, b];
    for t in s.video.iter().filter(|t| !t.muted) {
        for c in t.clips.iter().filter(|c| c.enabled) {
            cuts.extend([s.rate.to_frame_round(c.start), s.rate.to_frame_round(c.end())]);
        }
    }
    cuts.retain(|f| (a..=b).contains(f));
    cuts.sort_unstable();
    cuts.dedup();
    cuts.windows(2).map(|w| (w[0], w[1])).collect()
}
/// Measures a timeline in PQ. `step`: every so many frames; the first, middle and last of a shot always.
pub fn measure(e: &Engine, p: &ProjectRef, s: &SequenceRef, range: (i64, i64), step: i64, progress: &dyn Fn(f64), stop: &dyn Fn() -> bool) -> Result<LightReport> {
    let (a, b) = range;
    ensure!(b > a, "the range is empty");
    let set = ExportSettings { color_space: "pq".into(), ..Default::default() };
    let peak = set.peak(p, s);
    // light is a matter of area: half a frame's size changes peaks, so the size of the timeline is measured
    let o = RenderOpts { output: Some("pq".into()), peak_nits: Some(peak), ..RenderOpts::new(s.width, s.height) };
    let meter = Meter::new()?;
    let q = &gpu().background;
    let frames = e.frames.reader(Priority::Background);
    let mut r = LightReport { frames: b - a, ..Default::default() };
    let parts = shots(s, a, b);
    let all = (b - a) as f64;
    for (from, to) in parts {
        let mut at: Vec<i64> = (from..to).step_by(step.max(1) as usize).chain([from + (to - from) / 2, to - 1]).collect();
        at.sort_unstable();
        at.dedup();
        let mid = s.rate.from_frame(from);
        let top = s.video.iter().rev().filter(|t| !t.muted).flat_map(|t| t.clips.iter()).find(|c| c.enabled && c.contains(mid));
        let name = top.map_or(String::new(), |c| if c.name.is_empty() { p.media.get(&c.media).map_or(String::new(), |m| m.name.clone()) } else { c.name.clone() });
        let mut shot = Shot { from, to, timecode: s.rate.timecode(from + s.rate.to_frame(s.start_tc), s.drop_frame), name, light: Light::default(), brightest: from };
        for f in at {
            ensure!(!stop(), "cancelled");
            pn_gpu::autorelease(|| -> Result<()> {
                let t = s.rate.from_frame(f);
                let plan = Plan::build(p, s, t, &o);
                frames.hint(&plan, 1, 6, s.rate);
                let set = frames.collect_until(&plan, Some(stop));
                let lookup = frames.lookup(&set);
                let tex = q.texture(o.w, o.h, fmt::RGBA16F);
                let mut cmd = q.cmd("light.report");
                let info = Renderer::global().render(&mut cmd, &plan, &lookup, &tex, q)?;
                ensure!(!stop(), "cancelled");
                crate::whole(p, &e.frames.lacking(&plan, &set), info.complete).with_context(|| format!("frame {f}"))?;
                let m = meter.record(&mut cmd, q, &tex);
                cmd.commit().wait()?;
                let l = m.read();
                if l.max_cll > shot.light.max_cll {
                    shot.brightest = f
                }
                shot.light.join(l);
                r.measured += 1;
                Ok(())
            })?;
            progress((f - a) as f64 / all);
        }
        r.all.join(shot.light);
        r.shots.push(shot);
    }
    Ok(r)
}
/// As a table: one line a shot, the whole at the end.
pub fn csv(r: &LightReport, s: &Sequence) -> String {
    let quote = |t: &str| if t.contains([',', '"', '\n']) { format!("\"{}\"", t.replace('"', "\"\"")) } else { t.to_string() };
    let tc = |f: i64| s.rate.timecode(f + s.rate.to_frame(s.start_tc), s.drop_frame);
    let mut o = "shot,in,out,frames,name,MaxCLL,MaxFALL,brightest frame\n".to_string();
    for (i, x) in r.shots.iter().enumerate() {
        o += &format!("{},{},{},{},{},{:.0},{:.0},{}\n", i + 1, tc(x.from), tc(x.to), x.to - x.from, quote(&x.name), x.light.max_cll, x.light.max_fall, tc(x.brightest));
    }
    let (a, b) = (r.shots.first().map_or(0, |x| x.from), r.shots.last().map_or(0, |x| x.to));
    o + &format!("all,{},{},{},{},{:.0},{:.0},\n", tc(a), tc(b), b - a, quote(&s.name), r.all.max_cll, r.all.max_fall)
}
