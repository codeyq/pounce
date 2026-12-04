//! Speed, ramps and frame rates of clips.
use super::CONFORM;
use crate::exact::secs;
use crate::notes::Notes;
use crate::xml::Element;
use pn_base::*;
use pn_model::*;

/// Media of another rate plays in real time; without this the rate would be conformed.
pub(super) fn conform(media: Option<FrameRate>, seq: FrameRate, mode: RetimeMode, mapped: bool) -> Option<Element> {
    let differs = media.is_some_and(|r| r != seq);
    if !differs && (mode == RetimeMode::Nearest || mapped) {
        return None;
    }
    let mut e = Element::new("conform-rate").attr("scaleEnabled", 0);
    if let Some((name, _)) = media.and_then(|r| CONFORM.iter().find(|c| c.1 == r)) {
        e.set("srcFrameRate", name);
    }
    if mode != RetimeMode::Nearest && !mapped {
        e.set("frameSampling", sampling(mode));
    }
    Some(e)
}
pub(super) fn sampling(m: RetimeMode) -> &'static str {
    match m {
        RetimeMode::Nearest => "floor",
        RetimeMode::Blend => "frame-blending",
        // (a file has no word for the frame processor of macOS: what stands in its place where there is none)
        RetimeMode::OpticalFlow | RetimeMode::Ml => "optical-flow",
    }
}
pub(super) struct Timing {
    /// Element time of the first frame.
    pub start: Time,
    pub map: Option<Element>,
}
/// `origin`: element time of the first source frame. A time map covers the whole source, so that trimming stays possible.
pub(super) fn retime(c: &Clip, origin: Time, length: Time, pitch: bool, at: &str, notes: &mut Notes) -> Timing {
    let point = |t: Time, v: Time| Element::new("timept").attr("time", secs(t)).attr("value", secs(v)).attr("interp", "linear");
    let map = |points: Vec<(Time, Time)>| {
        let e = Element::new("timeMap").attr_if(c.retime != RetimeMode::Nearest, "frameSampling", sampling(c.retime)).attr_if(
            !pitch,
            "preservesPitch",
            0,
        );
        e.with_all(points.into_iter().map(|(t, v)| point(t, origin + v)))
    };
    if c.freeze {
        return Timing { start: Time::ZERO, map: Some(map(vec![(Time::ZERO, c.src_in), (c.dur, c.src_in)])) };
    }
    if c.remap.len() > 1 {
        let zero = c.remap[0].t.min(c.key_origin);
        let last = (c.key_origin + c.dur).max(c.remap[c.remap.len() - 1].t);
        let src = |t: Time| c.source_time(c.start + (t - c.key_origin));
        let mut times: Vec<Time> = c.remap.iter().map(|p| p.t).chain([zero, last]).collect();
        for (a, b) in c.remap.iter().zip(&c.remap[1..]) {
            match a.interp {
                Interp::Linear => continue,
                Interp::Hold => times.push(b.t - Time(1)),
                _ => {
                    notes.approximated("curved speed ramps: written as straight pieces", at);
                    times.extend((1..16).map(|i| a.t + Time(mul_div((b.t - a.t).0, i, 16))));
                }
            }
        }
        times.sort();
        times.dedup();
        return Timing { start: c.key_origin - zero, map: Some(map(times.into_iter().map(|t| (t - zero, src(t))).collect())) };
    }
    if c.speed == 1.0 && !c.reverse {
        let map = (!pitch).then(|| map(vec![(Time::ZERO, Time::ZERO), (length.max(c.src_in + c.dur), length.max(c.src_in + c.dur))]));
        let start = if map.is_some() { c.src_in } else { origin + c.src_in };
        return Timing { start, map };
    }
    let end = c.src_in + c.source_span();
    let length = length.max(end);
    // both ends of the map on whole flicks, so that the slope is the speed
    let whole = small_ratio(c.speed).filter(|r| r.0 > 0).and_then(|(n, d)| {
        let k = if length.0 / n * n >= end.0 { length.0 / n } else { length.0.div_euclid(n) + 1 };
        Some((Time(k.checked_mul(n)?), Time(k.checked_mul(d)?)))
    });
    let (long, slow) = whole.unwrap_or_else(|| (length, length.mul_f64(1.0 / c.speed)));
    let from = if c.reverse { long - end } else { c.src_in };
    let points = if c.reverse { vec![(Time::ZERO, long), (slow, Time::ZERO)] } else { vec![(Time::ZERO, Time::ZERO), (slow, long)] };
    let start = match small_ratio(c.speed) {
        Some((n, d)) if n > 0 => Time(mul_div(from.0, d, n)),
        _ => from.mul_f64(1.0 / c.speed),
    };
    Timing { start, map: Some(map(points)) }
}
