//! Frames of items and transitions as the format counts them.
use super::write::upper;
use super::*;
use crate::exact::percent;
use crate::notes::Notes;
use crate::transitions::display_name;
use pn_model::*;

/// A transition in frames of the timeline and the clips it joins.
pub(super) struct Edge<'a> {
    pub cut: i64,
    pub before: i64,
    pub after: i64,
    pub tr: &'a Transition,
    pub left: Option<usize>,
    pub right: Option<usize>,
}
impl Edge<'_> {
    pub fn two_sided(&self) -> bool {
        self.left.is_some() && self.right.is_some()
    }
}
pub(super) fn transition(x: &Edge, rate: FrameRate, audio: bool) -> Element {
    let alignment = match (x.left, x.right) {
        (Some(_), None) => "end-black",
        (None, _) => "start-black",
        _ if x.before == 0 => "start",
        _ if x.after == 0 => "end",
        _ => "center",
    };
    let (name, id, category) = match (audio, &*x.tr.kind) {
        (true, _) => ("Cross Fade (+3dB)".to_string(), "KGAudioTransCrossFade3dB".to_string(), ""),
        (_, "wipe") => ("Edge Wipe".into(), "Edge Wipe".into(), "Wipe"),
        (_, "dip_to_color") => ("Dip to Color Dissolve".into(), "Dip to Color Dissolve".into(), "Dissolve"),
        (_, "push") => ("Push Slide".into(), "Push Slide".into(), "Slide"),
        (_, k) => (display_name(k), display_name(k), if k.ends_with("dissolve") { "Dissolve" } else { "" }),
    };
    let wipe = x.tr.kind == "wipe";
    let effect = Element::new("effect")
        .with(Element::leaf("name", name))
        .with(Element::leaf("effectid", id))
        .with(Element::leaf("effectcategory", category))
        .with(Element::leaf("effecttype", "transition"))
        .with(Element::leaf("mediatype", if audio { "audio" } else { "video" }))
        .with(Element::leaf("wipecode", wipe as u8))
        .with(Element::leaf("wipeaccuracy", 100))
        .with(Element::leaf("startratio", 0))
        .with(Element::leaf("endratio", 1))
        .with(Element::leaf("reverse", "FALSE"));
    let mut e = Element::new("transitionitem")
        .with(Element::leaf("start", x.cut - x.before))
        .with(Element::leaf("end", x.cut + x.after))
        .with(Element::leaf("alignment", alignment));
    // the alignments cannot say every place of the cut; Premiere's element can
    if x.two_sided() {
        e.push(Element::leaf("cutPointTicks", rate.from_frame(x.before).0 as i128 * TICKS));
    }
    e.push(effect);
    e
}

/// Timeline frames of an item as the format wants them.
pub(super) struct Shape {
    /// -1 next to a transition.
    pub start: i64,
    pub end: i64,
    /// Length including what reaches under transitions.
    pub frames: i64,
    /// Of that, before the clip's own first frame.
    pub lead: i64,
}
pub(super) struct SourceTime {
    /// Frame of `in`, in retimed frames.
    pub first: i64,
    pub duration: i64,
    /// The exact time of `in`.
    pub ticks: Option<i128>,
    pub graph: Vec<(i64, f64)>,
}
impl Shape {
    pub fn of(s: &Sequence, c: &Clip, head: Option<&Edge>, tail: Option<&Edge>) -> Shape {
        let (a, b) = (s.rate.to_frame_round(c.start), s.rate.to_frame_round(c.end()));
        let lead = head.filter(|h| h.two_sided()).map_or(0, |h| h.before);
        let trail = tail.filter(|x| x.two_sided()).map_or(0, |x| x.after);
        Shape { start: if head.is_some() { -1 } else { a }, end: if tail.is_some() { -1 } else { b }, frames: b - a + lead + trail, lead }
    }
    pub fn source(&self, s: &Sequence, c: &Clip, length: Time, at: &str, notes: &mut Notes) -> SourceTime {
        let rate = s.rate;
        let frame_dur = |t: Time| t.0 as f64 * rate.num as f64 / (FLICKS as f64 * rate.den as f64);
        if c.freeze {
            return SourceTime {
                first: 0,
                duration: self.frames,
                ticks: None,
                graph: vec![(0, frame_dur(c.src_in)), (self.frames, frame_dur(c.src_in))],
            };
        }
        if c.remap.len() > 1 {
            // the graph starts with the ramp or with the clip, whichever is first
            let zero = c.remap[0].t.min(c.key_origin - rate.from_frame(self.lead));
            let when = |t: Time| rate.to_frame_round(t - zero);
            let last = (c.key_origin + c.dur).max(c.remap[c.remap.len() - 1].t);
            let src = |t: Time| c.source_time(c.start + (t - c.key_origin));
            let mut times: Vec<Time> = c.remap.iter().map(|p| p.t).chain([zero, last]).collect();
            for (a, b) in c.remap.iter().zip(&c.remap[1..]) {
                match a.interp {
                    Interp::Linear => {}
                    Interp::Hold => times.push(b.t - rate.frame_dur()),
                    _ => times.extend((1..16).map(|i| rate.snap(a.t + Time(mul_div((b.t - a.t).0, i, 16))))),
                }
                if a.interp != Interp::Linear {
                    notes.approximated("curved or held speed ramps: written as straight pieces", at);
                }
            }
            times.sort();
            times.dedup();
            let mut graph: Vec<(i64, f64)> = times.iter().map(|t| (when(*t), frame_dur(src(*t)))).collect();
            graph.dedup_by_key(|g| g.0);
            let first = when(c.key_origin) - self.lead;
            return SourceTime { first, duration: when(last), ticks: None, graph };
        }
        let speed = c.speed;
        // reversed items count from the end of the media
        let src = if c.reverse { length - c.src_in - c.source_span() } else { c.src_in };
        let start = src.mul_f64(1.0 / speed);
        let first = rate.to_frame_round(start) - self.lead;
        let exact = match small_ratio(speed) {
            Some((n, d)) => (src.0 as i128 * TICKS * d as i128 * 2 + n as i128).div_euclid(n as i128 * 2),
            None => ((src.0 as i128 * TICKS) as f64 / speed).round() as i128,
        };
        let ticks = exact - rate.from_frame(self.lead).0 as i128 * TICKS;
        SourceTime {
            first,
            duration: rate.to_frame_round(length.mul_f64(1.0 / speed)).max(first + self.frames),
            ticks: Some(ticks),
            graph: vec![],
        }
    }
    pub fn retime(&self, c: &Clip, time: &SourceTime, audio: bool, at: &str, notes: &mut Notes) -> Option<Element> {
        let plain = c.speed == 1.0 && !c.reverse && !c.freeze && c.remap.len() < 2;
        if plain && c.retime == RetimeMode::Nearest {
            return None;
        }
        if matches!(c.retime, RetimeMode::OpticalFlow | RetimeMode::Ml) {
            notes.approximated("optical flow: written as frame blending", at);
        }
        let variable = c.freeze || c.remap.len() > 1;
        let param = |id: &str, value: String| {
            Element::new("parameter")
                .attr("authoringApp", "PremierePro")
                .with(Element::leaf("parameterid", id))
                .with(Element::leaf("name", id))
                .with(Element::leaf("value", value))
        };
        let mut effect = Element::new("effect")
            .with(Element::leaf("name", "Time Remap"))
            .with(Element::leaf("effectid", "timeremap"))
            .with(Element::leaf("effectcategory", "motion"))
            .with(Element::leaf("effecttype", "motion"))
            .with(Element::leaf("mediatype", if audio { "audio" } else { "video" }))
            .with(param("variablespeed", (variable as u8).to_string()))
            .with(param("speed", if c.freeze { "0".into() } else { percent(if variable { 1.0 } else { c.speed }) }))
            .with(param("reverse", upper(c.reverse && !variable).into()))
            .with(param("frameblending", upper(c.retime != RetimeMode::Nearest).into()));
        if variable {
            let keys = time.graph.iter().enumerate().map(|(i, (when, value))| {
                let mut k = Element::new("keyframe").with(Element::leaf("when", when)).with(Element::leaf("value", value));
                if i == 0 {
                    k.push(Element::leaf("speedkfstart", "TRUE"));
                } else if i + 1 == time.graph.len() {
                    k.push(Element::leaf("speedkfend", "TRUE"));
                }
                k
            });
            let graph = Element::new("parameter")
                .attr("authoringApp", "PremierePro")
                .with(Element::leaf("parameterid", "graphdict"))
                .with(Element::leaf("name", "graphdict"))
                .with_all(keys)
                .with(Element::new("interpolation").with(Element::leaf("name", "FCPCurve")));
            effect.push(graph);
        }
        Some(Element::new("filter").with(effect))
    }
}
