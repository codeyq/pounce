//! Evaluates a sequence at a time into an ordered list of layers plus the source frames they need.
use crate::uniforms::*;
use pn_base::*;
use pn_color::*;
use pn_model::schemas::{self, cv};
use pn_model::transition::{Hole, Missing, frame_from, picture};
use pn_model::through;
use pn_model::*;
use std::sync::Arc;

/// How a picture comes over a fade: opacity over time, both 0..1 (choice of `fade_curve`).
pub fn fade_shape(curve: i32, x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    match curve {
        1 => x * x * (3.0 - 2.0 * x),
        2 => x * x,
        3 => x.sqrt(),
        _ => x,
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Quality {
    Draft,
    #[default]
    Normal,
    High,
}
#[derive(Clone, Debug)]
pub struct RenderOpts {
    pub w: u32,
    pub h: u32,
    pub quality: Quality,
    /// Wait for the specialised shader of every node program instead of interpreting it meanwhile (exports: all frames made by the same code).
    pub exact: bool,
    /// For somebody who watches: what is not ready yet (a stabilisation being solved) is drawn as it was before, and `steady::when_ready` says when
    /// it can be drawn again. Otherwise rendering waits for it.
    pub live: bool,
    /// It is for somebody who watches, though it is drawn ahead: what they asked to be shown is in it (`broadcast_show`). Such a picture is never delivered.
    pub marks: bool,
    /// Skip node graphs (transforms/LUT pipeline still apply).
    pub bypass_grades: bool,
    /// Skip color management entirely: show raw code values.
    pub raw: bool,
    /// Use proxy media when available.
    pub proxy: bool,
    /// Use optimised media when available: the same pictures in a codec that is quick to decode (playback).
    pub optimised: bool,
    /// Decode smaller pictures where the codec can: 1, 2, 4 (playback).
    pub decode: u8,
    pub transparent: bool,
    /// Solo one clip (color page "clip only" renders, match, thumbnails).
    pub only: Option<Id>,
    /// Without the effects of clips.
    pub bypass_fx: bool,
    /// Without the compositions that clips have as effects. (A clip that is a composition has no other picture.)
    pub bypass_comps: bool,
    /// Show the key of a node (clip, node; clip 0 = the timeline's grade) as grey instead of the picture.
    pub key: Option<(Id, Id)>,
    /// Of compositions only this part is made (x, y, width, height, 0..1 of the frame); beside it there is nothing.
    pub roi: Option<[f32; 4]>,
    /// Only this part of the frame is drawn (left, top, width, height in its pixels), into a picture of that size (`Renderer::part_of`).
    pub cut: Option<[u32; 4]>,
    pub hide_subtitles: bool,
    /// This subtitle track and no other one, hidden or not (0 = none).
    pub subtitles_of: Option<Id>,
    /// Without clips that are watermarks of their timeline (`WATERMARK`).
    pub hide_watermark: bool,
    /// Render with another output space than the project's.
    pub output: Option<String>,
    pub peak_nits: Option<f32>,
    /// Without what a finished picture ends with (`ends`): it goes into one that does.
    pub unfinished: bool,
    /// Of an output that is a camera's log (`Transfer::signal`): codes beyond its ends stay (`ends`). A job that keeps super-white and a file of floating numbers hold them.
    pub beyond: bool,
    /// Who keeps pictures inside of this one (`parts`); None: nobody is asked.
    pub parts: Option<Arc<dyn crate::parts::Parts>>,
    /// Of a timeline that shows everything around: a flat view of it, to the right, up and how wide, in degrees.
    pub look: Option<[f32; 3]>,
    /// Which eye of spatial recordings: 0 = the one that a flat picture shows, 1 the left, 2 the right one; of a timeline of both eyes both in one
    /// picture (`EYES`): 3 side by side, 4 above each other, 5 anaglyph (red of the left, green and blue of the right one), 6 their difference.
    pub eye: u8,
    /// What clips have for this target is with their grades ("" = nothing). Of a plan that is built it is that of its timeline (`trims`).
    pub target: String,
}
impl RenderOpts {
    pub fn new(w: u32, h: u32) -> Self {
        RenderOpts {
            w,
            h,
            quality: Quality::Normal,
            exact: false,
            live: false,
            marks: false,
            bypass_grades: false,
            raw: false,
            proxy: false,
            optimised: false,
            decode: 1,
            transparent: false,
            only: None,
            bypass_fx: false,
            bypass_comps: false,
            key: None,
            roi: None,
            cut: None,
            hide_subtitles: false,
            subtitles_of: None,
            hide_watermark: false,
            output: None,
            peak_nits: None,
            unfinished: false,
            beyond: false,
            parts: None,
            look: None,
            eye: 0,
            target: String::new(),
        }
    }
}
/// A source frame required by the plan.
#[derive(Clone, Debug, PartialEq)]
pub struct Need {
    pub clip: Id,
    pub media: Id,
    pub path: String,
    pub stream: u32,
    /// Media time.
    pub t: Time,
    /// The frame so many frames after the one shown at `t` (clamped to the media). Counted by the media: frames need not be equally long.
    pub step: i32,
    /// Average duration of a frame; zero for stills.
    pub frame: Time,
    pub speed: f64,
    pub still: bool,
    /// Where the pictures of the media ended when it was imported; zero when that says nothing about this file.
    pub end: Time,
    /// How the file is read.
    pub decode: Decode,
    /// The levels that a person says it has (true: full range): for who makes RGB of it before it is drawn.
    pub levels: Option<bool>,
    /// Decoded smaller by this much.
    pub scale: u8,
    /// Vector graphics: what is drawn of it, and how large.
    pub view: pn_media::View,
}
/// What a vector graphic is drawn anew for: as large as it is seen, and as much of it.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Sharp {
    /// Index into Plan.wishes.
    pub wish: usize,
    /// It is seen larger than it can be drawn.
    pub short: bool,
}
impl Need {
    /// About when the frame is shown, for those who only know media by time.
    pub fn about(&self) -> Time {
        self.t + self.frame * self.step as i64
    }
}
/// A frame of interlaced material: two fields woven together, the later one half a frame after the other.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Woven {
    /// Index into Plan.needs.
    pub need: usize,
    /// The moment shown is that of the later field.
    pub later: bool,
    pub top_first: bool,
    pub how: Weave,
    /// The frames before and after it (motion detection); of two that are put together the other one, twice.
    pub near: Option<(usize, usize)>,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Weave {
    Adaptive,
    Linear,
    Blend,
    /// The first field of one frame and the second of another: one picture of film.
    Pair,
}
#[derive(Clone, Debug)]
pub enum Content {
    /// Index into Plan.needs; second = the frame after it to blend with (index, mix) for frame-blended retiming. The mix of media whose frames
    /// tell when they are shown follows from that.
    Frame {
        need: usize,
        blend: Option<(usize, f32)>,
    },
    Title,
    Generator,
    Nested(Box<Plan>),
    Adjustment,
    Offline,
    /// The picture of a composition.
    Comp(Box<crate::comp::CompPlan>),
    /// A picture that is kept.
    Kept(crate::parts::Held),
}
#[derive(Clone, Debug)]
pub struct Layer {
    pub clip: ClipRef,
    pub media: Option<Arc<MediaItem>>,
    /// The file that stands in for that of the media (a proxy, optimised media).
    pub stand_in: Option<Arc<str>>,
    pub content: Content,
    pub seq_t: Time,
    pub local_t: Time,
    pub opacity: f32,
    pub blend: u32,
    pub grade: Option<Arc<Grade>>,
    /// The clip the grade belongs to and its time there: a multicam clip is graded in place of the recording it shows.
    pub graded: (Id, Time),
    pub pipeline: ColorPipeline,
    pub src_space: ColorSpace,
    /// Neighbouring source frames for temporal noise reduction: (offset in source frames, index into Plan.needs).
    pub near: Vec<(i32, usize)>,
    /// Those of its frames that are interlaced.
    pub woven: Vec<Woven>,
    /// The same clip at other timeline frames, for temporal effects: (offset in timeline frames, layer).
    pub echoes: Vec<(i32, Arc<Layer>)>,
    /// The colour stages still to come for a picture that has been through the others. None: all.
    pub stages: Option<Stages>,
    /// Compositions that are effects of it, by effect.
    pub comps: Vec<(Id, Arc<crate::comp::CompPlan>)>,
    /// What its parameter links could not do.
    pub notes: Vec<String>,
    /// A vector graphic that is larger than it is by itself.
    pub sharp: Option<Sharp>,
    /// External mattes of its nodes, by node: their picture as it lies over this one.
    pub mattes: Vec<(Id, Arc<Layer>)>,
    /// The picture of a node that is kept: the grade goes on from there.
    pub kept_node: Option<(Id, crate::parts::Held)>,
    /// How near everything is, as it was recorded: index into Plan.needs, and whether more is farther away.
    pub deep: Option<(usize, bool)>,
}
impl Layer {
    /// Nits that its recording in PQ was made for: the brightest there is in it (MaxCLL), but no more than the peak of the display that it was mastered on; what one of
    /// them says where the other is missing. `HLG_PEAK` where its file says neither, as for everything that is no recording.
    fn made_for(&self) -> f32 {
        let tags = self.media.as_ref().and_then(|m| m.info.video.first()).map(|v| (v.tags.max_cll, v.tags.master_max));
        let said = tags.map_or(f32::MAX, |(cll, master)| [cll, master].into_iter().filter(|n| *n > 0.0).fold(f32::MAX, f32::min));
        if said < f32::MAX { said.clamp(100.0, 10_000.0) } else { HLG_PEAK as f32 }
    }
}
impl Plan {
    /// The same moment without layers, at a reduced size (`w` px wide) and draft quality: measuring neighbouring frames.
    pub(crate) fn resized(p: &Plan, w: u32) -> Plan {
        let w = w.min(p.opts.w);
        let h = ((w as f32 * p.opts.h as f32 / p.opts.w.max(1) as f32).round() as u32).max(1);
        Plan {
            project: p.project.clone(),
            seq: p.seq.clone(),
            opts: RenderOpts { w, h, quality: Quality::Draft, ..p.opts.clone() },
            items: vec![],
            needs: p.needs.clone(),
            wishes: p.wishes.clone(),
            over: p.over.clone(),
            pair: None,
            ..*p
        }
    }
}
impl Layer {
    /// Of this layer what frames of its recording (`needs`) are read by: the recording, how fields of them are put together, how motion in it is found; nothing of what
    /// is done to the picture then, nor of when that is. What is made of frames alone and kept is drawn by this, and found by what this is (`identity::of_frames`).
    pub(crate) fn read(&self, plan: &Plan, needs: &[usize]) -> Layer {
        let c = &*self.clip;
        let clip = Arc::new(Clip { kind: c.kind, media: c.media, stream: c.stream, retime: c.retime, flow: c.flow, ..Clip::default() });
        let woven = self.woven.iter().filter(|w| needs.contains(&w.need)).copied().collect();
        Layer { clip, media: self.media.clone(), src_space: self.src_space, woven, seq_t: Time::ZERO, local_t: Time::ZERO, graded: (0, Time::ZERO), ..Layer::flat(plan) }
    }
    /// A whole-frame layer in the plan's output space without any clip properties.
    pub(crate) fn flat(plan: &Plan) -> Layer {
        Layer {
            clip: Arc::new(Clip::default()),
            media: None,
            stand_in: None,
            content: Content::Adjustment,
            seq_t: plan.t,
            local_t: plan.t,
            opacity: 1.0,
            blend: 0,
            grade: None,
            graded: (0, plan.t),
            pipeline: ColorPipeline::default(),
            src_space: plan.out,
            near: vec![],
            woven: vec![],
            echoes: vec![],
            stages: None,
            comps: vec![],
            notes: vec![],
            sharp: None,
            mattes: vec![],
            kept_node: None,
            deep: None,
        }
    }
    /// What is left to do with a picture of `l` that lies in the frame and in node space: its output stage.
    pub(crate) fn unshown(plan: &Plan, l: &Layer) -> Layer {
        Layer {
            media: l.media.clone(),
            pipeline: l.pipeline.clone(),
            src_space: l.src_space,
            stages: Some(Stages { convert: false, ..plan.stages(l) }),
            ..Layer::flat(plan)
        }
    }
}
#[derive(Clone, Debug)]
#[allow(clippy::large_enum_variant)] // a handful per frame
pub enum Item {
    Layer(Layer),
    /// `matte`: the picture whose brightness drives it, in its own code values.
    Transition {
        tr: Transition,
        progress: f32,
        a: Option<Layer>,
        b: Option<Layer>,
        matte: Option<Box<Layer>>,
        /// Of what it draws by chance: the clip it comes into, or goes out of, as it was before anything was cut off it.
        seed: Id,
    },
}
/// No effect but one that is locked to a frame looks further than so many frames of the timeline (`temporal_offsets`).
const FURTHEST: i64 = 480;
/// Effects of several moments show a clip before it begins and behind its end (echo, time displacement; its own and those of its group): which moments of its recording are asked for beyond those that it
/// shows from `from` to `to` on its timeline, the first one and the last one. None: none.
pub fn looks_at(p: &Project, s: &Sequence, kind: TrackKind, c: &Clip, (from, to): (Time, Time)) -> Option<(Time, Time)> {
    let temporal = |f: &&Effect| schemas::video_fx(&f.kind).is_some_and(|x| x.flags & schemas::fx_flags::TEMPORAL != 0);
    // (one that is off can be turned on)
    let on = |f: Effect| Effect { enabled: true, ..f };
    let mut fx: Vec<Effect> = c.fx.iter().filter(temporal).cloned().map(on).collect();
    let own = fx.len();
    let of_group: Vec<&Effect> = p.groups.iter().filter(|g| c.group != 0 && g.id == c.group && kind != TrackKind::Subtitle).flat_map(|g| &g.fx).filter(temporal).collect();
    if fx.is_empty() && of_group.is_empty() || s.rate.num <= 0 || from >= to {
        return None;
    }
    let locked = fx.iter().chain(of_group.iter().copied()).any(|f| f.kind == "flicker_removal");
    let (one, first, last) = (s.rate.frame_dur(), s.rate.to_frame(from), s.rate.to_frame(to - Time(1)));
    let mut out: Option<(Time, Time)> = None;
    for n in (first..=last).filter(|n| locked || n - first <= FURTHEST || last - n <= FURTHEST) {
        let t = s.rate.from_frame(n);
        fx.truncate(own);
        fx.extend(of_group.iter().map(|f| on(still(f, t))));
        let shows = |k: i32| crate::fx::repair::source_frame(p, s, c, t + one * k as i64);
        let v = crate::fx::temporal_offsets(&fx, c.local_time(t), s.rate, &shows, false);
        for at in [v.iter().min(), v.iter().max()].into_iter().flatten().map(|k| t + one * *k as i64).filter(|at| !(from..to).contains(at)) {
            let x = p.shown(c, kind, at).t;
            out = Some(out.map_or((x, x), |o| (o.0.min(x), o.1.max(x))))
        }
    }
    out
}
/// Frames of its recording on each side of those that a clip shows that drawing it reads as well: the next one for blending, optical flow and film taken out of fields, and those
/// that noise reduction of its grade compares with, at its most (effects of several moments: `looks_at`).
pub fn neighbours(p: &Project, c: &Clip) -> i64 {
    let m = p.media.get(&c.media);
    let fields = m.and_then(|m| m.info.video.first().map(|v| m.fields(v).is_some() || m.film(v).is_some())).unwrap_or(false);
    let between = (c.retime != RetimeMode::Nearest || fields) as i64;
    // (the grade of every target that it has; what is keyframed is at its most at a key)
    let targets = std::iter::once("").chain(c.trims.iter().map(|t| t.target.as_str()));
    let graded = targets.filter_map(|x| crate::groups::grade_of(p, c, x)).map(|g| {
        let mut at = vec![Time::ZERO];
        pn_model::edit::compound::flat(&g).nodes.iter().for_each(|n| n.params.each_key_time(&mut |t| at.push(t)));
        at.into_iter().map(|t| crate::grade::temporal_frames(&g, t) as i64).max().unwrap_or(0)
    });
    graded.fold(between, i64::max)
}
/// An effect as it is at a moment, without keyframes.
fn still(f: &Effect, t: Time) -> Effect {
    let mut e = f.clone();
    let freeze = |set: &mut ParamSet, s: &'static ParamSchema| {
        for d in s.defs {
            if set.animated(d.id) && !set.is_off(d.id) {
                let v = set.value(s, d.id, t);
                set.reset(d.id);
                if let Err(x) = set.set(s, d.id, v, None) {
                    logw!("plan", "{}: {x:#}", d.id)
                }
            }
        }
    };
    if let Some(s) = schemas::video_fx(&e.kind) {
        freeze(&mut e.params, s)
    }
    freeze(&mut e.mask_params, schemas::window());
    for m in e.masks.iter_mut().filter(|m| m.animated()) {
        let points = m.at(t);
        let m = Arc::make_mut(m);
        m.states = vec![pn_model::vector::VState { points, ..Default::default() }]
    }
    e
}
/// Display peak that pictures in `out` are made for, nits: the one asked for, the project's when its output has the same range, else the display
/// SDR is defined for (BT.1886) or HDR is mastered for (PQ: HDR10, HLG: BT.2100).
pub fn display_peak(c: &ColorSettings, out: ColorSpace, asked: Option<f32>) -> f32 {
    match (asked, is_hdr(out), is_hdr(space(&c.output))) {
        (Some(p), ..) => p,
        (_, a, b) if a == b => c.peak_nits,
        (_, true, _) => HLG_PEAK as f32,
        _ => 100.0,
    }
}
/// Pictures in `out` are scene light (log, linear). HLG and the camera curve of Rec.709 are ways to show pictures.
fn holds_scene(out: ColorSpace) -> bool {
    out.scene_referred() && !matches!(out.tf, Transfer::Hlg | Transfer::Rec709Oetf)
}
/// The rendering that pictures in `out` have been through in a project that uses `drt`.
pub fn shown_by(drt: Drt, out: ColorSpace) -> Drt {
    if holds_scene(out) { Drt::None } else { drt }
}
/// How scene light becomes pictures: the project's rendering, the display it is made for, and where reference white is in HDR.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Rendering {
    pub drt: Drt,
    pub peak: f32,
    pub white: f32,
    /// Of the rendering, against that of its look.
    pub contrast: f32,
    /// Colours stay in this part of the gamut of the output.
    pub limit: Option<Gamut>,
}
impl Default for Rendering {
    fn default() -> Rendering {
        Rendering { drt: Drt::Pounce, peak: 100.0, white: HDR_WHITE_NITS as f32, contrast: 1.0, limit: None }
    }
}
impl Rendering {
    pub fn params(&self, from: Gamut, out: ColorSpace) -> DrtParams {
        DrtParams::new(self.drt, from, out, self.peak as f64).contrast(self.contrast as f64).white(self.white as f64).limited(self.limit)
    }
}
#[derive(Clone, Debug)]
pub struct Plan {
    pub project: ProjectRef,
    pub seq: SequenceRef,
    pub t: Time,
    pub opts: RenderOpts,
    pub out: ColorSpace,
    pub working: ColorSpace,
    pub drt: Drt,
    pub peak: f32,
    /// Over the whole picture at the end; a picture that is a part of another has none.
    pub ends: Option<crate::ends::Ends>,
    pub items: Vec<Item>,
    /// Items from here on are subtitles: they lie on the sized picture (`sizing::output_of`).
    pub(crate) texts: usize,
    pub needs: Vec<Need>,
    /// Parts of vector graphics at the size they are seen at (`Layer::sharp`); until they are there, what is needed stands in.
    pub wishes: Vec<Need>,
    /// The multicam clip this timeline is shown by, when its grade stands in place of that of the recordings, and its time.
    pub(crate) over: Option<(ClipRef, Time)>,
    /// Both eyes in one picture (`RenderOpts::eye` 3 and more): the plans of the left and of the right one, drawn and put together.
    pub pair: Option<Box<[Plan; 2]>>,
    /// A floating window of an eye: shares of the width that are black at its border (of the left eye the left one, of the right eye the right one), at
    /// the top and at the bottom of the frame.
    pub window: Option<[f32; 2]>,
}
/// What `RenderOpts::eye` says, by its number.
pub const EYES: [&str; 7] = ["", "left", "right", "side_by_side", "top_bottom", "anaglyph", "difference"];
/// The small copy has what is shown: of a recording that grows (media-growing) it has what there was when it was made, and what came since is that of the recording.
fn reaches(m: &MediaItem, t: Time) -> bool {
    let grows = m.growing || m.replaced.as_ref().is_some_and(|r| r.grew().is_some());
    !grows || m.offline || pn_media::lasts(std::path::Path::new(m.proxy())).is_none_or(|d| t < d)
}
impl Plan {
    /// Its legal range reaches beyond black and white: what lies there is in the codes that are written.
    pub fn reaches_beyond(&self) -> bool {
        self.ends.as_ref().and_then(|e| e.legal).is_some_and(|l| l.range[1] > 1.0)
    }
    /// What it is drawn into. Where no kernel ends in it (`Renderer::render`: the effects or the transition of the only thing there is) the GPU keeps it
    /// compressed.
    pub fn target(&self, q: &pn_gpu::Queue, f: pn_gpu::Fmt) -> pn_gpu::Tex {
        let ends = match &self.items[..] {
            [Item::Layer(l)] => l.clip.fx.iter().any(|f| f.enabled) || matches!(l.content, Content::Comp(_)),
            [Item::Transition { .. }] => true,
            _ => false,
        };
        let (w, h) = self.size();
        if ends && f == pn_gpu::fmt::RGBA16F { q.texture(w, h, f) } else { q.drawn(w, h, f) }
    }
    pub fn build(p: &ProjectRef, seq: &SequenceRef, t: Time, o: &RenderOpts) -> Plan {
        // (an eye is of a timeline of both)
        if o.eye > 0 && !seq.stereo {
            return Plan::build(p, seq, t, &RenderOpts { eye: 0, ..o.clone() });
        }
        if o.eye > 2 {
            return Plan::paired(p, seq, t, o);
        }
        if let Some(look) = o.look.filter(|_| seq.sphere) {
            let (p, s) = looked(p, seq, look, o);
            return Plan::build(&p, &s, t, &RenderOpts { look: None, ..o.clone() });
        }
        // for a target it is another project and another timeline
        if let Some((p, s, o)) = crate::trims::seen(p, seq, o) {
            return Plan::build_depth(&p, &s, t, &o, 0, None, None);
        }
        Plan::build_depth(p, seq, t, o, 0, None, None)
    }
    fn build_depth(p: &ProjectRef, seq: &SequenceRef, t: Time, o: &RenderOpts, depth: u32, angle: Option<u32>, over: Option<(ClipRef, Time)>) -> Plan {
        // what a timeline has of its own is that of the pictures of those inside it
        let own = if depth == 0 { p.color_of(seq) } else { std::borrow::Cow::Borrowed(&p.color) };
        let mut opts = o.clone();
        if let std::borrow::Cow::Owned(c) = &own {
            if opts.output.is_none() {
                opts.output = Some(c.output.clone());
                opts.peak_nits = opts.peak_nits.or(Some(display_peak(c, space(&c.output), None)));
            }
        }
        let o = &opts;
        let out = space(o.output.as_deref().unwrap_or(&own.output));
        let mut pl = Plan {
            project: p.clone(),
            seq: seq.clone(),
            t,
            opts: o.clone(),
            out,
            // a space that is not known has the stand-in that the notes name (`pn_model::colour_ids`)
            working: find_space(&p.color.working).map_or(DAVINCI, |d| d.space),
            drt: Drt::parse(&p.color.drt),
            peak: display_peak(&own, out, o.peak_nits),
            ends: match depth == 0 && !o.raw && !o.unfinished && o.key.is_none() {
                true if holds_scene(out) => crate::ends::Ends::log(out, o.beyond),
                true => crate::ends::Ends::of(&p.color, out).map(|e| e.marked((o.live || o.marks) && p.color.broadcast_show)),
                false => None,
            },
            items: vec![],
            texts: 0,
            needs: vec![],
            wishes: vec![],
            over,
            pair: None,
            window: None,
        };
        if depth == 0 && matches!(o.eye, 1 | 2) {
            pl.window = window(seq, t, o.eye)
        }
        let any_solo = seq.video.iter().any(|t| t.solo);
        for (i, tr) in seq.video.iter().enumerate() {
            if let Some(a) = angle {
                if i as u32 != a {
                    continue;
                }
            } else if tr.muted || (any_solo && !tr.solo) {
                continue;
            }
            pl.track(tr, t, depth);
        }
        pl.whole(t, depth);
        pl.texts = pl.items.len();
        if !o.hide_subtitles {
            for tr in &seq.subs {
                if o.subtitles_of.map_or(!tr.muted, |x| x == tr.id) {
                    pl.track(tr, t, depth)
                }
            }
        }
        pl
    }
    /// Effects of tracks and timelines are there, and shown.
    fn shows_fx(&self, fx: &[Effect]) -> bool {
        fx.iter().any(|f| f.enabled) && !self.opts.bypass_fx && self.opts.only.is_none() && self.opts.key.is_none()
    }
    /// The effects of the timeline: those of an adjustment clip over everything on its video tracks, as long as it is.
    fn whole(&mut self, t: Time, depth: u32) {
        if !self.shows_fx(&self.seq.fx) {
            return;
        }
        let c = Clip { id: self.seq.id, kind: ClipKind::Adjustment, dur: self.reach(t), fx: self.seq.fx.clone(), ..Default::default() };
        if let Some(l) = self.layer(&Arc::new(Track::default()), &Arc::new(c), t, depth, None) {
            self.items.push(Item::Layer(l))
        }
    }
    /// A length from the beginning of the timeline that ends behind `t`, whatever the timeline does.
    fn reach(&self, t: Time) -> Time {
        self.seq.duration().max(t) + Time::SECOND
    }
    pub(crate) fn track(&mut self, tr: &TrackRef, t: Time, depth: u32) {
        if depth == 0 && self.opts.parts.is_some() && tr.kind == TrackKind::Video && let Some(l) = self.kept_track(tr, t) {
            self.items.push(Item::Layer(l));
            return;
        }
        if tr.kind != TrackKind::Video || !self.shows_fx(&tr.fx) {
            return self.shown_on(tr, t, depth);
        }
        // A track with effects is a picture of its own, like a compound clip; they work on that, in the time of the timeline.
        let own = |pl: &Plan, t: Time| {
            let mut p = Plan { seq: Arc::new(Sequence { grade: None, sizing: ParamSet::default(), ..(*pl.seq).clone() }), t, ends: None, items: vec![], needs: vec![], wishes: vec![], ..pl.clone() };
            p.opts.transparent = true;
            p.shown_on(tr, t, depth);
            p
        };
        let mut p = own(self, t);
        let of = |i: &Item| -> Vec<u32> {
            match i {
                Item::Layer(l) => vec![l.blend],
                Item::Transition { a, b, .. } => a.iter().chain(b).map(|l| l.blend).collect(),
            }
        };
        let adjusts = |i: &Item| match i {
            Item::Layer(l) => matches!(l.content, Content::Adjustment),
            Item::Transition { a, b, .. } => a.iter().chain(b).any(|l| matches!(l.content, Content::Adjustment)),
        };
        // what changes the picture below it has none here: it stays what it is
        if p.items.is_empty() || p.items.iter().any(adjusts) {
            return self.shown_on(tr, t, depth);
        }
        // how what is on it is mixed with what is below is how the track is
        let blend = p.items.iter().flat_map(of).last().unwrap_or(0);
        let bare = |p: &mut Plan| {
            for i in &mut p.items {
                match i {
                    Item::Layer(l) => l.blend = 0,
                    Item::Transition { a, b, .. } => a.iter_mut().chain(b).for_each(|l| l.blend = 0),
                }
            }
        };
        bare(&mut p);
        let clip = Arc::new(Clip { id: tr.id, kind: ClipKind::Compound, dur: self.reach(t), fx: tr.fx.clone(), ..Default::default() });
        let layer = |pl: &Plan, p: Plan, t: Time| Layer { clip: clip.clone(), content: Content::Nested(Box::new(p)), seq_t: t, local_t: t, graded: (0, t), src_space: space("rec709"), blend, ..Layer::flat(pl) };
        let mut l = layer(self, p, t);
        for k in crate::fx::temporal_offsets(&tr.fx, t, self.seq.rate, &|k| Some(k as i64), false) {
            let et = t + self.seq.rate.frame_dur() * k as i64;
            let mut p = own(self, et);
            if !p.items.is_empty() {
                bare(&mut p);
                l.echoes.push((k, Arc::new(layer(self, p, et))))
            }
        }
        self.items.push(Item::Layer(l))
    }
    /// What a track shows.
    fn shown_on(&mut self, tr: &TrackRef, t: Time, depth: u32) {
        let hit = tr.at(t);
        // transitions around t
        let idx = match hit {
            Some((i, _)) => i,
            None => return,
        };
        let c = &tr.clips[idx];
        if self.opts.hide_watermark && c.generator == crate::WATERMARK {
            return;
        }
        if let Some(o) = self.opts.only {
            if c.id != o {
                return;
            }
        }
        // a transition reaches over the parts that a cut divided a clip into: the last and the first of those that go on with this one
        let (first, last) = (through::first_part(tr, idx), through::last_part(tr, idx));
        let window = |j: usize| -> Option<(Time, Time)> {
            // head transition window of clip j
            let h = tr.clips[j].head.as_ref().filter(|h| !h.off)?;
            let cut = tr.clips[j].start;
            if tr.adjacent_prev(j).is_some() {
                let a = h.dur.mul_f64(h.align as f64);
                Some((cut - a, cut - a + h.dur))
            } else {
                Some((cut, cut + h.dur))
            }
        };
        if self.opts.only.is_none() {
            // into the next clip
            if tr.adjacent_next(last).is_some() {
                if let Some((a, b)) = window(last + 1) {
                    if t >= a && t < b {
                        return self.push_transition(
                            tr,
                            Some(idx),
                            Some(last + 1),
                            tr.clips[last + 1].head.clone().unwrap(),
                            a,
                            b,
                            t,
                            depth,
                            c,
                        );
                    }
                }
            } else if let Some(h) = tr.clips[last].tail.as_ref().filter(|h| !h.off) {
                let end = tr.clips[last].end();
                let a = end - h.dur;
                if t >= a {
                    return self.push_transition(tr, Some(idx), None, h.clone(), a, end, t, depth, c);
                }
            }
            if let Some((a, b)) = window(first) {
                if t >= a && t < b {
                    let prev = tr.adjacent_prev(first).map(|_| first - 1);
                    return self.push_transition(tr, prev, Some(idx), tr.clips[first].head.clone().unwrap(), a, b, t, depth, c);
                }
            }
        }
        if let Some(l) = self.layer(tr, c, t, depth, None) {
            self.items.push(Item::Layer(l))
        }
    }
    fn push_transition(
        &mut self,
        tr: &TrackRef,
        a: Option<usize>,
        b: Option<usize>,
        x: Transition,
        t0: Time,
        t1: Time,
        t: Time,
        depth: u32,
        _c: &ClipRef,
    ) {
        // progress at the centre of the frame so that a transition of n frames shows n distinct steps and is symmetric; of an odd number of frames
        // around a cut the first one lies behind the middle of a frame
        let half = self.seq.rate.frame_dur().0 as f64 * 0.5;
        let first = frame_from(self.seq.rate, t0);
        let prog = (((t - first).0 as f64 + half) / ((t1 - t0).0 as f64).max(1.0)) as f32;
        let how = Missing::of(&x);
        let hole = |pl: &Plan, i: usize, after: bool| {
            let (p, c) = (&pl.project, &tr.clips[i]);
            let h = if after { Hole::outgoing(p, &pl.seq, c, t1) } else { Hole::incoming(p, &pl.seq, c, t0) }.filter(|_| how != Missing::Freeze)?;
            Some(h.within(tr.clips[through::first_part(tr, i)].start, tr.clips[through::last_part(tr, i)].end() - pl.seq.rate.frame_dur()))
        };
        let (ha, hb) = (a.and_then(|i| hole(self, i, true)), b.and_then(|i| hole(self, i, false)));
        let la = a.and_then(|i| self.layer(tr, &tr.clips[i].clone(), t, depth, ha.map(|h| (h, how))));
        let mut la = la;
        let mut lb = b.and_then(|i| self.layer(tr, &tr.clips[i].clone(), t, depth, hb.map(|h| (h, how))));
        if la.is_none() && lb.is_none() {
            return;
        }
        // one that is a composition: its own time runs over the transition, at the middle of each frame
        if x.comp != 0 {
            let c = Arc::new(Clip { kind: ClipKind::Comp, comp: x.comp, start: first - Time(half as i64), dur: t1 - t0, gen_params: x.params.clone(), ..Default::default() });
            let space = crate::comp::Light::new(self.out, false, None);
            let of = crate::comp::For { clip: &c, fx: None, seq_t: t, depth, space, echo: false, sides: true };
            if let Some(g) = self.comp(tr, x.comp, &of)
                && let Some(l) = lb.as_mut().or(la.as_mut())
            {
                // (no effect has the number 0)
                l.comps.push((0, Arc::new(g)))
            }
        }
        let matte = self.matte(tr, &x, first, t, depth).map(Box::new);
        let seed = b.filter(|_| lb.is_some()).or(a).map_or(0, |i| tr.clips[through::first_part(tr, i)].id);
        self.items.push(Item::Transition { tr: x, progress: prog.clamp(0.0, 1.0), a: la, b: lb, matte, seed })
    }
    /// The frame of the picture that drives a transition, from its beginning on, or as long as the transition.
    fn matte(&mut self, tr: &TrackRef, x: &Transition, first: Time, t: Time, depth: u32) -> Option<Layer> {
        let m = self.project.media.get(&picture(x)?).filter(|m| m.info.has_video() && !m.offline)?.clone();
        let s = schemas::transition(&x.kind)?;
        let of = |id: &str| s.find(id).map_or(0.0, |i| x.params.get(s, i, Time::ZERO)[0]);
        let long = if m.info.is_still() { Time::ZERO } else { m.info.video.first().map_or(Time::ZERO, |v| v.duration) };
        let speed = if of("stretch") > 0.5 && long.0 > 0 { (long.0 as f64 / x.dur.0.max(1) as f64).clamp(0.01, 100.0) } else { 1.0 };
        let mut c = Clip { media: m.id, start: first, dur: x.dur, speed, ..Default::default() };
        // fills the frame, or is stretched to it; never with empty sides
        c.video.set(schemas::clip_video(), "fit", [if of("fit") > 0.5 { 2.0 } else { 1.0 }, 0.0, 0.0, 0.0], None).ok()?;
        let mut l = self.layer_at(tr, &Arc::new(c), t, depth, true, None)?;
        // as it is in the file: what a picture is worth does not depend on the output
        l.pipeline = ColorPipeline { mode: PipelineMode::Bypass, ..Default::default() };
        l.grade = None;
        Some(l)
    }
    /// `hole`: media that a transition lacks, and what is shown instead.
    fn layer(&mut self, tr: &TrackRef, c: &ClipRef, t: Time, depth: u32, hole: Option<(Hole, Missing)>) -> Option<Layer> {
        if depth == 0 && self.opts.parts.is_some() && hole.is_none() && tr.kind == TrackKind::Video && c.enabled && let Some(l) = self.kept_layer(tr, c, t) {
            return Some(l);
        }
        self.layer_whole(tr, c, t, depth, hole)
    }
    pub(crate) fn layer_whole(&mut self, tr: &TrackRef, c: &ClipRef, t: Time, depth: u32, hole: Option<(Hole, Missing)>) -> Option<Layer> {
        let mut l = self.layer_at(tr, c, t, depth, false, hole)?;
        // temporal effects look at the same clip a few frames away
        let one = self.seq.rate.frame_dur();
        let offsets = {
            let shows = |k: i32| crate::fx::repair::source_frame(&self.project, &self.seq, &l.clip, t + one * k as i64);
            crate::fx::temporal_offsets(&l.clip.fx, l.local_t, self.seq.rate, &shows, !l.echoes.is_empty())
        };
        for k in offsets {
            // (also before the timeline begins: it may be one that begins in the middle of another)
            let et = t + one * k as i64;
            if let Some(e) = self.layer_at(tr, c, et, depth, true, hole) {
                l.echoes.push((k, Arc::new(e)))
            }
        }
        Some(l)
    }
    /// `echo`: a secondary evaluation for temporal effects (no neighbours of its own, opacity ignored).
    pub(crate) fn layer_at(&mut self, tr: &TrackRef, c: &ClipRef, t: Time, depth: u32, echo: bool, hole: Option<(Hole, Missing)>) -> Option<Layer> {
        // (a photo that was rejected is looked at too: at its place in the album there is nothing else. What is written leaves it out)
        if !c.enabled && !(depth == 0 && self.seq.album && !self.opts.exact) {
            return None;
        }
        // linked parameters have their values from here on
        let mut notes = vec![];
        let plain;
        let c = match pn_model::links::resolved(&self.project, &self.seq, c, t) {
            Some((r, n)) => {
                notes = n;
                plain = Arc::new(r);
                &plain
            }
            None => c,
        };
        // a multicam clip that shows one recording as it is: that recording (`alone`)
        let alone;
        let c = match crate::alone::of(&self.project, c, t).filter(|_| self.over.is_none() && hole.is_none() && tr.kind == TrackKind::Video) {
            Some(x) => {
                alone = Arc::new(x);
                &alone
            }
            None => c,
        };
        let s = schemas::clip_video();
        let lt = c.local_time(t);
        // both eyes: what is shifted inwards is nearer; the right one is brought to the left one first
        let shifted;
        let c = match eyed(c, lt, self.opts.eye, (self.seq.width, self.seq.height)) {
            Some(x) => {
                shifted = Arc::new(x);
                &shifted
            }
            None => c,
        };
        let mut opacity = c.video.f(s, cv::OPACITY, lt) / 100.0;
        let curve = c.video.i(s, cv::FADE_CURVE, lt);
        let shape = |x: f32| fade_shape(curve, x);
        let half = Time(self.seq.rate.frame_dur().0 / 2);
        // (counted over the whole of a fade, also where a cut fell into it)
        if c.fade_in.0 > 0 {
            let (from, long) = c.fade_in_run();
            opacity *= shape(((t + half - from).0 as f32) / long.0 as f32)
        }
        if c.fade_out.0 > 0 {
            let (to, long) = c.fade_out_run();
            opacity *= shape(((to - t - half).0 as f32) / long.0 as f32)
        }
        let keyed = self.opts.key.is_some_and(|k| k.0 == c.id);
        if keyed {
            opacity = 1.0
        }
        if opacity <= 0.0 && !echo {
            return None;
        }
        // effects of its grade group come after its own; what they are at this moment of the timeline
        let grouped;
        let of_group = self.project.groups.iter().find(|g| c.group != 0 && g.id == c.group).filter(|g| g.fx.iter().any(|f| f.enabled) && tr.kind != TrackKind::Subtitle);
        let c = match of_group {
            None => c,
            Some(g) => {
                grouped = Arc::new(Clip { fx: c.fx.iter().cloned().chain(g.fx.iter().filter(|f| f.enabled).map(|f| still(f, t))).collect(), ..(**c).clone() });
                &grouped
            }
        };
        let bare;
        let gone = |f: &Effect| keyed || self.opts.bypass_fx || self.opts.bypass_comps && f.comp != 0;
        let c = if c.fx.iter().any(gone) {
            bare = Arc::new(Clip { fx: c.fx.iter().filter(|f| !gone(f)).cloned().collect(), ..(**c).clone() });
            &bare
        } else {
            c
        };
        let media = if c.kind == ClipKind::Media { self.project.read_by(c) } else { None };
        // the right eye of a recording that has its own recording of the right eye is that one, at its moment (`immersive op=pair`), read as
        // the left one is read, by its recording and by the clip (colour space, range, development, decoding, texts of an animation)
        let right = media.as_ref().and_then(|m| m.decode.right_eye).filter(|_| self.opts.eye > 0 && (self.opts.eye == 2) != c.video.b(s, cv::SWAP_EYES, lt));
        let media = match (right, self.project.media.get(&c.media)) {
            (Some(r), Some(left)) => self.project.media.get(&r.media).map(|m| self.project.read_right(left, m, &c.input)),
            _ => media,
        };
        // what is no picture of everything around, in a timeline that is none either, has no view of it (`pn_commands::applies` says so)
        let flat;
        let round = |c: &Clip| self.seq.sphere || if c.kind == ClipKind::Media { media.as_ref().is_some_and(|m| m.around(c.stream) > 0.0) } else { self.project.seq(c.sequence).is_some_and(|s| s.sphere) };
        let c = if c.video.find("sphere").is_some() && !round(c) {
            let mut x = Clip::clone(c);
            x.video.reset("sphere");
            flat = Arc::new(x);
            &flat
        } else {
            c
        };
        // the aperture of footage with depth, before its other effects
        let opened;
        let open = !keyed && !self.opts.bypass_fx && media.as_ref().is_some_and(|m| m.depth_track().is_some()) && c.video.f(s, cv::APERTURE, lt) > 0.0;
        let c = if open {
            let mut e = Effect::new(c.id ^ (1 << 62), "focus");
            for id in ["aperture", "point"] {
                e.params.take(id, &c.video)
            }
            let mut v = vec![e];
            v.extend(c.fx.iter().cloned());
            opened = Arc::new(Clip { fx: v, ..(**c).clone() });
            &opened
        } else {
            c
        };
        // the grade of a multicam clip that replaces its angle's is made where the recording is
        let (own, own_t) = self.over.clone().filter(|_| c.kind == ClipKind::Media).unwrap_or_else(|| (c.clone(), lt));
        // in a group but without one of its own: the group's, around that of the recording
        let own = if own.own_grade().is_none() && c.grade.is_some() { Arc::new(Clip { grade: c.grade.clone(), ..(*own).clone() }) } else { own };
        let mut src_space = match &c.generator[..] {
            "bt2111_bars" if c.kind == ClipKind::Generator => crate::fx::bars_space(&c.gen_params),
            _ => space("rec709"),
        };
        let (mut near, mut woven, mut beside) = (vec![], vec![], vec![]);
        let mut stand_in = None;
        let content = match c.kind {
            ClipKind::Media => match &media {
                // (of a recording that is away the proxy is shown, where proxies are)
                Some(m) if m.info.has_video() && (!m.offline || self.opts.proxy && !m.proxy().is_empty() && !(c.input.raw.is_some() && m.is_raw())) => {
                    src_space = space(m.color_space());
                    let still = m.info.is_still();
                    // (what was made of it is developed as the medium is)
                    let otherwise = c.input.raw.is_some() && m.is_raw();
                    // one eye of a recording of both: what was made of it has one picture
                    let eye = match self.opts.eye {
                        0 => 0,
                        e if m.spatial(c.stream) => if c.video.b(s, cv::SWAP_EYES, lt) { 3 - e.min(2) } else { e },
                        _ => 0,
                    };
                    let otherwise = otherwise || eye > 0;
                    let mut shown =
                        hole.map_or_else(|| self.project.shown(c, tr.kind, t), |(h, how)| h.shown(&self.project, c, tr.kind, t, how));
                    if let Some(r) = right {
                        shown.t = shown.t + r.offset
                    }
                    let proxy = self.opts.proxy && !otherwise && !m.proxy().is_empty() && reaches(m, shown.t);
                    let light = if self.opts.optimised && !otherwise && !proxy && c.stream == 0 { crate::optimised::of(m.info.fingerprint) } else { None };
                    let (path, proxy) = match light {
                        Some(f) => (f, true),
                        None => (if proxy { m.proxy().into() } else { m.path.clone() }, proxy),
                    };
                    stand_in = proxy.then(|| path.as_str().into());
                    let v = m.info.video.get(c.stream as usize).or(m.info.video.first());
                    let timed = v.filter(|v| !still && v.rate.fps() > 0.0);
                    let wanted = Need {
                        clip: c.id,
                        media: m.id,
                        path,
                        stream: c.stream,
                        t: shown.t,
                        step: 0,
                        frame: timed.map_or(Time::ZERO, |v| v.rate.frame_dur()),
                        speed: shown.speed,
                        still,
                        // what was imported counts: where a shorter recording has taken its place it ends too early
                        end: timed.filter(|_| !proxy).map_or(Time::ZERO, |v| m.imported().video.get(c.stream as usize).map_or(v.duration, |o| o.duration.max(v.duration))),
                        // (a movie of a sensor is developed by the renderer: its decoder is the same one whatever is set, unless the system's RAW processor
                        // develops it)
                        decode: Decode { eye, ..if proxy { Decode::default() } else if m.is_raw_movie() { Decode { raw: pn_model::Develop { processor: m.decode.raw.processor, ..Default::default() }, ..m.source() } } else { m.source() } },
                        levels: m.range_override,
                        view: Default::default(),
                        scale: if timed.is_some_and(|v| !v.raw && !v.interlaced && m.fields(v).is_none() && m.decode.pulldown == 0 && (v.codec.starts_with("prores") || v.codec == "cineform")) { self.opts.decode.max(1) } else { 1 },
                    };
                    let mut wanted = wanted;
                    if let Some(v) = v.filter(|v| self.seq.album && still && v.raw && !proxy) {
                        wanted.decode.raw.reduce = wanted.decode.raw.reduce.max(self.enough(c, lt, v))
                    }
                    if self.seq.album && self.out.tf == Transfer::Pq && still && !proxy && m.info.meta.contains_key(decode::GAIN_MAP) {
                        wanted.decode.gain = m.above_white(c.grade.as_deref()) > 0.0
                    }
                    // proxies are rendered, so they are progressive
                    let film = timed.filter(|_| !proxy).and_then(|v| Some((v, m.film(v)?)));
                    let fields = timed.filter(|_| !proxy && film.is_none()).and_then(|v| Some((v, m.fields(v)?)));
                    let mut other = None;
                    if let Some((v, (p, _))) = film {
                        let (a, b) = p.at(shown.t, v.rate);
                        wanted.t = v.rate.from_frame(a);
                        other = (a != b).then(|| Need { t: v.rate.from_frame(b), ..wanted.clone() });
                    }
                    let need = self.need(wanted.clone());
                    woven.extend(fields.map(|(v, f)| self.woven(v, f, need)));
                    if let (Some(o), Some((_, (_, top_first)))) = (other, film) {
                        let o = self.need(o);
                        woven.push(Woven { need, later: false, top_first, how: Weave::Pair, near: Some((o, o)) });
                    }
                    let blend = match (c.retime, timed) {
                        (RetimeMode::Blend | RetimeMode::OpticalFlow | RetimeMode::Ml, Some(v)) if film.is_none() => {
                            // moments of interlaced material are its fields
                            let per = if fields.is_some_and(|f| f.1.1 != pn_model::decode::Deinterlace::Blend) { 2 } else { 1 };
                            let mix = shown.mix(&even(v, per));
                            // where the frames of variable rate media lie is known when they are there
                            let between = mix.other != mix.frame && mix.weight > 0.01;
                            let possible = v.vfr && shown.held == Held::No && shown.speed != 0.0;
                            (between || possible).then(|| {
                                let step = if shown.speed < 0.0 { -1 } else { 1 };
                                let n = match fields {
                                    Some(_) => Need { t: wanted.t + Time(wanted.frame.0 / per as i64) * step as i64, ..wanted.clone() },
                                    None => Need { step, ..wanted.clone() },
                                };
                                let n = self.need(n);
                                woven.extend(fields.map(|(v, f)| self.woven(v, f, n)));
                                (n, mix.weight as f32)
                            })
                        }
                        _ => None,
                    };
                    let n = if timed.is_none() || film.is_some() || self.opts.bypass_grades || self.opts.raw || echo {
                        0
                    } else {
                        crate::groups::grade_of(&self.project, &own, &self.opts.target).map(|g| crate::grade::temporal_frames(&g, own_t)).unwrap_or(0)
                    };
                    for k in (1..=n).flat_map(|k| [-k, k]) {
                        if timed.is_some_and(|v| !v.vfr && shown.near(&even(v, 1), k as i64).is_none()) {
                            continue;
                        }
                        let n = self.need(Need { step: k, ..wanted.clone() });
                        woven.extend(fields.map(|(v, f)| self.woven(v, f, n)));
                        near.push((k, n));
                    }
                    // the frames of the recording beside it, for what compares with them
                    if let Some(v) = timed.filter(|_| film.is_none() && !echo && crate::fx::repair::compares(&c.fx, lt)) {
                        let there = |k: i32| v.vfr || shown.near(&even(v, 1), k as i64).is_some();
                        for (at, k) in [crate::fx::repair::BEFORE, crate::fx::repair::BEHIND].into_iter().zip(crate::fx::repair::beside(shown.speed < 0.0, blend.is_some(), there)) {
                            let Some(k) = k else { continue };
                            let n = self.need(Need { step: k, ..wanted.clone() });
                            woven.extend(fields.map(|(v, f)| self.woven(v, f, n)));
                            beside.push((at, n));
                        }
                    }
                    Content::Frame { need, blend }
                }
                _ => Content::Offline,
            },
            ClipKind::Comp => {
                let project = self.project.clone();
                let space = self.comp_light(project.comps.get(&c.comp)?);
                src_space = space.code;
                let of = crate::comp::For { clip: c, fx: None, seq_t: t, depth, space, echo, sides: false };
                match self.comp(tr, c.comp, &of) {
                    Some(p) => Content::Comp(Box::new(p)),
                    None => Content::Offline,
                }
            }
            ClipKind::Title if crate::titles::body::is_body(&c.gen_params) => {
                let space = crate::comp::Light::new(self.out, false, None);
                src_space = space.code;
                let of = crate::comp::For { clip: c, fx: None, seq_t: t, depth, space, echo, sides: false };
                let seq = self.seq.clone();
                let p = crate::titles::params(&seq, c).into_owned();
                Content::Comp(Box::new(self.title_body(tr, &of, &p)))
            }
            ClipKind::Title => Content::Title,
            ClipKind::Generator => Content::Generator,
            ClipKind::Adjustment => Content::Adjustment,
            ClipKind::Compound | ClipKind::Multicam => {
                if depth as usize >= MAX_NESTING {
                    return None;
                }
                let seq = self.project.seq(c.sequence)?.clone();
                let mut o = self.opts.clone();
                o.transparent = true;
                o.only = None;
                let k = self.opts.h as f32 / self.seq.height.max(1) as f32;
                o.w = ((seq.width as f32 * k).round() as u32).max(16);
                o.h = ((seq.height as f32 * k).round() as u32).max(16);
                let shown = hole.map_or_else(|| self.project.shown(c, tr.kind, t), |(h, how)| h.shown(&self.project, c, tr.kind, t, how));
                let nt = seq.rate.from_frame(shown.frame(&seq.frames()));
                let multicam = c.kind == ClipKind::Multicam;
                let replaces = multicam && c.angle_grade == AngleGrade::Replace && (c.own_grade().is_some() || c.group != 0);
                let over = replaces.then(|| (c.clone(), lt));
                let pl = Plan::build_depth(&self.project, &seq, nt, &o, depth + 1, multicam.then_some(c.angle), over);
                Content::Nested(Box::new(pl))
            }
        };
        let pipeline = self.project.resolve_pipeline(own.grade.as_deref(), media.as_deref());
        let mut l = Layer {
            clip: c.clone(),
            media,
            stand_in,
            content,
            seq_t: t,
            local_t: lt,
            opacity,
            blend: if keyed { 0 } else { c.video.i(s, cv::BLEND, lt).max(0) as u32 },
            grade: if c.kind == ClipKind::Multicam && c.angle_grade == AngleGrade::Replace { None } else { crate::groups::grade_of(&self.project, &own, &self.opts.target) },
            graded: (own.id, own_t),
            pipeline,
            src_space,
            near,
            woven,
            echoes: vec![],
            stages: None,
            comps: vec![],
            notes,
            sharp: None,
            mattes: vec![],
            kept_node: None,
            deep: None,
        };
        l.deep = self.deep(&l);
        l.sharp = self.sharp(&l, c);
        if !echo {
            self.external(tr, c, &mut l, t, depth)
        }
        for f in c.fx.iter().filter(|f| f.enabled && f.composed()) {
            let space = self.fx_light(&l, f);
            let of = crate::comp::For { clip: c, fx: Some(f), seq_t: t, depth, space, echo, sides: false };
            if let Some(p) = self.comp(tr, f.comp, &of) {
                l.comps.push((f.id, Arc::new(p)))
            }
        }
        l.echoes = beside.into_iter().map(|(k, need)| (k, Arc::new(Layer { content: Content::Frame { need, blend: None }, opacity: 1.0, near: vec![], ..l.clone() }))).collect();
        Some(l)
    }
    /// The recorded depth of the picture of a layer, where something of it goes by that.
    fn deep(&mut self, l: &Layer) -> Option<(usize, bool)> {
        let Content::Frame { need, blend } = l.content else { return None };
        let m = l.media.as_ref().filter(|m| !m.offline)?;
        let (track, far) = m.depth_track()?;
        let wants = |f: &Effect| crate::fx::goes_by(f, l.local_t).iter().any(|o| o.of == OutlineOf::Depth);
        let node = |n: &pn_model::Node| n.enabled && n.kind == NodeType::Fx && wants(&Effect { params: n.params.clone(), ..Effect::new(0, &n.fx) });
        if !l.clip.fx.iter().any(wants) && !l.grade.as_ref().is_some_and(|g| g.nodes.iter().any(node)) {
            return None;
        }
        // (of two that are mixed the one that is more to be seen)
        let n = self.needs[blend.filter(|b| b.1 > 0.5).map_or(need, |b| b.0)].clone();
        Some((self.need(Need { path: m.path.clone(), stream: pn_model::around::DEPTH | track, decode: Decode::default(), levels: None, view: Default::default(), scale: 1, ..n }), far))
    }
    /// The external mattes of the nodes of a layer and the second pictures of its effects: frame by frame beside its own picture, and where that lies.
    fn external(&mut self, tr: &TrackRef, c: &ClipRef, l: &mut Layer, t: Time, depth: u32) {
        let seconds = c.fx.iter().filter(|f| f.enabled).filter_map(|f| Some((f.id, pn_model::mattes::second(f)?, 0, crate::fx::second_is_data(&f.kind))));
        let mut list: Vec<_> = seconds.collect();
        if let Some(g) = l.grade.as_ref().filter(|_| !self.opts.bypass_grades && !self.opts.raw) {
            let offset = |n: &pn_model::Node| n.params.i(schemas::node(), schemas::np::MATTE_OFFSET, l.graded.1) as i64;
            list.extend(g.nodes.iter().filter(|n| n.enabled).filter_map(|n| Some((n.id, pn_model::mattes::matte(n)?, offset(n), true))))
        }
        for (of, media, offset, data) in list {
            let Some(m) = self.project.media.get(&media).filter(|m| m.info.has_video() && !m.offline).cloned() else { continue };
            let timed = pn_model::mattes::beside(&self.project, c, &m, offset);
            let kept = ["position", "zoom", "rotation", "orient", "anchor", "pitch", "yaw", "flip_h", "flip_v", "fit", "filter", "distort", "distort_edge", "stab_strength", "stab_zoom"];
            let mut video = c.video.clone();
            let gone: Vec<String> = video.iter().map(|p| p.id.to_string()).filter(|i| !kept.contains(&i.as_str()) && !i.starts_with("input_")).collect();
            gone.iter().for_each(|i| video.reset(i));
            let mut k = Clip { input: Default::default(), video, ..timed };
            (k.fade_in, k.fade_out, k.retime) = (Time::ZERO, Time::ZERO, RetimeMode::Nearest);
            // beyond the ends of a matte there is none
            if !m.info.is_still() && self.project.shown(&k, tr.kind, t).held != pn_model::shown::Held::No {
                if !l.notes.iter().any(|n| n == pn_model::mattes::BEYOND) {
                    l.notes.push(pn_model::mattes::BEYOND.into())
                }
                continue;
            }
            if let Some(mut x) = self.layer_at(tr, &Arc::new(k), t, depth, true, None) {
                // as it is in the file: a key does not depend on the output
                if data {
                    x.pipeline = ColorPipeline { mode: PipelineMode::Bypass, ..Default::default() }
                }
                (x.grade, x.opacity, x.blend) = (None, 1.0, 0);
                l.mattes.push((of, Arc::new(x)))
            }
        }
    }
    /// How the interlaced frame `need` is shown; asks for the frames around it unless a draft will do.
    fn woven(&mut self, v: &VideoStream, (top_first, how): (bool, pn_model::decode::Deinterlace), need: usize) -> Woven {
        use pn_model::decode::Deinterlace;
        let n = self.needs[need].clone();
        let fd = v.rate.frame_dur();
        let into = Time(n.t.0.rem_euclid(fd.0.max(1)));
        let how = match how {
            Deinterlace::Linear => Weave::Linear,
            Deinterlace::Blend => Weave::Blend,
            Deinterlace::Adaptive | Deinterlace::Off => Weave::Adaptive,
        };
        let around = how == Weave::Adaptive && self.opts.quality > Quality::Draft && n.about() >= fd;
        let near = around.then(|| {
            let mut at = |k: i32| self.need(Need { step: n.step + k, ..n.clone() });
            (at(-1), at(1))
        });
        Woven { need, later: into + into >= fd, top_first, how, near }
    }
    /// What a vector graphic is drawn anew for where it is seen larger than it is by itself: the part of it that is in the frame, as large as it is
    /// seen there (in steps of the root of two, in parts of it that are halves of halves: what moves is not drawn anew with every frame).
    /// By how much smaller camera RAW of an album can be developed where it is looked at, without being enlarged: it takes a fraction of the time and of the memory.
    /// What is written is made of all its pixels.
    fn enough(&self, c: &Clip, lt: Time, v: &VideoStream) -> u8 {
        // a viewer in a window; not smaller, or every other size of it would be developed anew
        const LEAST: f64 = 2560.0;
        if self.opts.exact || self.opts.quality == Quality::High {
            return 1;
        }
        let (w, h) = (v.width as f64, v.height as f64);
        let g = geometry(c, lt, w, h, &self.seq, self.opts.w, self.opts.h);
        let zoom = crate::sizing::Sizing::input(c, lt).map_or(1.0, |x| x.zoom[0].abs().max(x.zoom[1].abs()).max(1.0));
        let seen = g.size.0.max(g.size.1) * zoom;
        if g.persp || !seen.is_finite() { 1 } else { (w.max(h) / seen.max(LEAST)).clamp(1.0, 16.0) as u8 }
    }
    pub(crate) fn sharp(&mut self, l: &Layer, c: &Clip) -> Option<Sharp> {
        let Content::Frame { need, blend: None } = l.content else { return None };
        let (m, n) = (l.media.as_ref()?, self.needs.get(need)?);
        let film = m.info.video.first().is_some_and(|v| v.fourcc == "Lottie");
        let drawn = (n.still || film) && n.decode.long_side == 0 && n.decode.turn == 0 && l.stand_in.is_none() && (film || pn_media::is_vector(std::path::Path::new(&n.path)));
        let v = m.info.video.first().filter(|v| drawn && v.width > 0 && v.height > 0 && v.rotation % 360 == 0)?;
        let (own, shape) = (v.width.max(v.height) as f64, [v.width as f64, v.height as f64]);
        let (s, lt, ow, oh) = (schemas::clip_video(), l.local_t, self.opts.w, self.opts.h);
        let mut geo = geometry(c, lt, shape[0], shape[1], &self.seq, ow, oh);
        if let Some(m) = crate::sizing::to_picture(c, lt, &self.seq, shape[0], shape[1]) {
            geo.inv = m.mul(&geo.inv);
            if let Some(x) = crate::sizing::Sizing::input(c, lt) {
                geo.size = (geo.size.0 * x.zoom[0].abs(), geo.size.1 * x.zoom[1].abs())
            }
        }
        let seen = geo.size.0.max(geo.size.1);
        if !(seen > own * 1.001 && seen.is_finite()) {
            return None;
        }
        // the part of it that the frame shows, and some pixels around it
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        let mut whole = !pn_vision::lens::Model::of_clip(c, lt).is_none();
        for (x, y) in [(0.0, 0.0), (ow as f64, 0.0), (0.0, oh as f64), (ow as f64, oh as f64)] {
            let q = geo.inv.apply([x, y, 1.0]);
            whole |= q[2] < 1e-9;
            for i in 0..2 {
                (lo[i], hi[i]) = (lo[i].min(q[i] / q[2]), hi[i].max(q[i] / q[2]))
            }
        }
        let around = if c.video.f(s, cv::MOTION_BLUR, lt) > 0.0 { 0.25 } else { 0.0 };
        for i in 0..2 {
            let pad = 8.0 / [geo.size.0, geo.size.1][i] + (hi[i] - lo[i]) * around;
            (lo[i], hi[i]) = ((lo[i] - pad).clamp(0.0, 1.0), (hi[i] + pad).clamp(0.0, 1.0))
        }
        if whole {
            (lo, hi) = ([0.0; 2], [1.0; 2])
        }
        if hi[0] <= lo[0] || hi[1] <= lo[1] {
            return None;
        }
        let most = (hi[0] - lo[0]).max(hi[1] - lo[1]);
        let level = ((1.0 / most).log2().floor() as i32 + 2).clamp(0, 14) as u8;
        let parts = (1u32 << level) as f64;
        let at = [0, 1].map(|i| (lo[i] * parts).floor() as u16);
        let n_of = [0, 1].map(|i| ((hi[i] * parts).ceil() as u16 - at[i]).max(1));
        // no larger than a texture can be, nor than half a gigabyte
        let mut steps = (2.0 * (seen / own).log2()).ceil() as i32;
        let mut short = false;
        let view = loop {
            let view = pn_media::View { long: (own * 2f64.powf(steps as f64 / 2.0)).round() as u32, level, at, n: n_of };
            let [_, _, w, h] = view.pixels(shape[0], shape[1]).1;
            if w.max(h) <= pn_media::View::MOST && w as u64 * h as u64 <= 64 << 20 {
                break view;
            }
            steps -= 1;
            short = true;
            if steps <= 0 {
                return Some(Sharp { wish: usize::MAX, short });
            }
        };
        let wish = Need { view, ..n.clone() };
        let wish = self.wishes.iter().position(|w| w.path == wish.path && w.decode == wish.decode && w.view == wish.view).unwrap_or_else(|| {
            self.wishes.push(wish);
            self.wishes.len() - 1
        });
        Some(Sharp { wish, short })
    }
    fn need(&mut self, n: Need) -> usize {
        if let Some(i) = self.needs.iter().position(|x| x.path == n.path && x.decode == n.decode && (x.stream, x.t, x.step, x.levels) == (n.stream, n.t, n.step, n.levels)) {
            return i;
        }
        self.needs.push(n);
        self.needs.len() - 1
    }
    /// Every layer that takes part in this picture with the plan it belongs to: items, both sides of transitions, what temporal effects compare
    /// with, and all of those in nested timelines.
    pub fn visit<'a>(&'a self, f: &mut dyn FnMut(&'a Plan, &'a Layer)) {
        for i in &self.items {
            match i {
                Item::Layer(l) => self.visit_layer(l, f),
                Item::Transition { a, b, matte, .. } => a.iter().chain(b).chain(matte.as_deref()).for_each(|l| self.visit_layer(l, f)),
            }
        }
    }
    fn visit_layer<'a>(&'a self, l: &'a Layer, f: &mut dyn FnMut(&'a Plan, &'a Layer)) {
        f(self, l);
        if let Content::Nested(p) = &l.content {
            p.visit(f)
        }
        l.echoes.iter().for_each(|e| self.visit_layer(&e.1, f));
        if let Content::Comp(p) = &l.content {
            p.layers().for_each(|l| self.visit_layer(l, f))
        }
        l.comps.iter().flat_map(|c| c.1.layers()).for_each(|l| self.visit_layer(l, f));
        l.mattes.iter().for_each(|m| self.visit_layer(&m.1, f));
    }
    /// Every part of a vector graphic that is wished for (`wishes`), including nested sequences.
    pub fn all_wishes(&self) -> Vec<&Need> {
        let mut v: Vec<&Need> = self.wishes.iter().collect();
        self.visit(&mut |_, l| {
            if let Content::Nested(p) = &l.content {
                v.extend(&p.wishes)
            }
        });
        v
    }
    /// The player draws it: what is not there yet is stood in for, and does not hold it up.
    pub fn hurried(&self) -> bool {
        self.opts.live && self.opts.quality == Quality::Draft
    }
    /// Every frame needed including nested sequences.
    pub fn all_needs(&self) -> Vec<&Need> {
        let mut v: Vec<&Need> = self.needs.iter().collect();
        self.visit(&mut |_, l| {
            if let Content::Nested(p) = &l.content {
                v.extend(&p.needs)
            }
        });
        let mut seen = std::collections::HashSet::new();
        v.retain(|n| seen.insert((&n.path, n.decode, n.stream, n.t, n.step, n.levels)));
        v
    }
    /// Node space and output stage for a layer.
    pub fn stages(&self, l: &Layer) -> Stages {
        if let Some(s) = l.stages {
            return s;
        }
        let st = self.stages_of(l);
        // a key is shown as it is
        if self.opts.key.is_some_and(|k| k.0 == l.clip.id || k.0 == l.graded.0) { Stages { out: OutStage::None, ..st } } else { st }
    }
    fn stages_of(&self, l: &Layer) -> Stages {
        if self.opts.raw {
            return Stages { node: l.src_space, convert: false, out: OutStage::None };
        }
        let nested = matches!(l.content, Content::Nested(_) | Content::Kept(_));
        if nested || matches!(l.content, Content::Adjustment) {
            return Stages { node: self.out, convert: false, out: OutStage::None };
        }
        let src = l.src_space;
        match l.pipeline.mode {
            PipelineMode::Bypass => Stages { node: src, convert: false, out: OutStage::None },
            PipelineMode::Lut if !l.pipeline.lut.is_empty() && l.media.is_some() => {
                let node = lut_input_space(&l.pipeline, src).0;
                let lo = if l.pipeline.lut_output.is_empty() { space(if pn_color::dcp::is(&l.pipeline.lut) { pn_color::dcp::OUTPUT } else { "rec709" }) } else { space(&l.pipeline.lut_output) };
                Stages { node, convert: node != src, out: OutStage::Lut { out: lo } }
            }
            _ => {
                let drt = self.rendered(src);
                // display-referred material without a grade needs no round trip through the working space
                let graded = l.grade.as_ref().is_some_and(|g| g.output != 0) && !self.opts.bypass_grades;
                if !drt && !graded {
                    return Stages { node: src, convert: false, out: if src == self.out { OutStage::None } else { OutStage::Convert } };
                }
                Stages {
                    node: self.working,
                    convert: src != self.working,
                    out: if drt && self.drt != Drt::None { OutStage::Drt } else { OutStage::Convert },
                }
            }
        }
    }
}
impl Plan {
    /// The output holds scene light: nothing is rendered for a display.
    pub fn scene_out(&self) -> bool {
        holds_scene(self.out)
    }
    /// Whether the light of `src` is rendered for the display (with the project's rendering, if it has one).
    pub(crate) fn rendered(&self, src: ColorSpace) -> bool {
        // HDR video says itself how many nits it means: it is converted to the other HDR encoding, and rendered only for SDR
        !self.scene_out() && if is_hdr(src) { !is_hdr(self.out) && self.project.color.hdr_to_sdr != "bt2408" } else { src.scene_referred() }
    }
    /// What reaches the nodes of a layer was made for a display of SDR, and is no light of a scene.
    pub fn made(&self, l: &Layer) -> bool {
        !(l.src_space.scene_referred() || is_hdr(l.src_space))
    }
    /// Where what reaches the nodes of a layer is white, in stops above middle grey.
    pub(crate) fn white_of(&self, l: &Layer) -> f32 {
        if self.made(l) { crate::grade::DISPLAY_WHITE } else { crate::grade::SCENE_WHITE }
    }
    /// Where the file of a layer ends, in stops above middle grey: what is as bright was more than its sensor holds. Camera RAW: where that was full, and what is rebuilt of the channels that were
    /// not (the engine makes that about 1.7 times as much).
    pub(crate) fn full_of(&self, l: &Layer) -> f32 {
        match &l.media {
            // (the picture of its camera stands in, as light)
            Some(m) if m.is_raw_photo() && !self.made(l) && m.decode.raw.reduce >= pn_media::STANDS_IN => (pn_color::shown::WHITE / 0.18).log2() as f32,
            Some(m) if m.is_raw_photo() && !self.made(l) => (m.raw_full() * 1.7 / 0.18).log2() + m.exposure,
            _ => self.white_of(l),
        }
    }
    /// The light of the recording is compressed into AP1 as it comes: that of a camera, where it is colour managed.
    pub(crate) fn compresses(&self, l: &Layer) -> bool {
        self.project.color.gamut_compress && l.media.is_some() && matches!(l.pipeline.mode, PipelineMode::Managed | PipelineMode::Inherit) && l.stages.is_none() && l.src_space.scene_referred() && !is_hdr(l.src_space) && !self.opts.raw
    }
    /// The view of an OpenColorIO configuration that renders light of `node`, where one does. The error: why Pounce renders it all the same.
    pub(crate) fn ocio(&self, node: Gamut) -> Option<Result<Arc<crate::ocio::Program>, String>> {
        (self.project.color.drt == "ocio" && !self.scene_out()).then(|| crate::ocio::view(&self.project.color, node, self.out).map_err(|e| format!("{e:#}")))
    }
    pub fn rendering(&self) -> Rendering {
        Rendering { drt: self.drt, peak: self.peak, white: self.project.color.paper_white, contrast: self.project.color.contrast, limit: crate::ends::limit_of(&self.project.color, self.out) }
    }
    /// The rendering of a layer's light. SDR white is where its camera clips (`Transfer::sensor_clip`, moved by the exposure of the media).
    pub fn rendering_of(&self, l: &Layer, from: Gamut) -> DrtParams {
        let gain = l.media.as_ref().map_or(1.0, |m| (m.exposure as f64).exp2());
        let clip = match &l.content {
            Content::Comp(c) => c.space.clip,
            _ => l.src_space.tf.sensor_clip().filter(|_| l.media.is_some()).map(|c| c * gain),
        };
        let p = match self.above(l) {
            Some(a) => self.rendering().params(from, ColorSpace { tf: Transfer::Gamma24, ..self.out }).clip(clip).above(self.out, self.project.color.paper_white as f64, a as f64),
            None => self.rendering().params(from, self.out).clip(clip),
        };
        p.late_blue(self.late_blue(l))
    }
    /// A node that is on was made for a rendering in which blue goes to white later (`Node::late_blue`).
    pub(crate) fn late_blue(&self, l: &Layer) -> bool {
        l.pipeline.late_blue && !self.opts.bypass_grades && !self.opts.raw
    }
    /// A photograph on an HDR display: how much of its light above white that gets (`ColorPipeline::hdr`).
    pub(crate) fn above(&self, l: &Layer) -> Option<f32> {
        let own = self.project.color.drt != "ocio" && !matches!(self.drt, Drt::None | Drt::Aces | Drt::Aces2);
        let m = l.media.as_ref().filter(|_| self.seq.album && self.out.tf == Transfer::Pq && own)?;
        Some(l.pipeline.hdr.map_or_else(|| m.above_white(None), |h| h.clamp(0.0, 2.0)))
    }
    /// Light of `src` in `node` -> output without a rendering (BT.2408): SDR white at the project's reference white, PQ as it is, HLG as on its
    /// nominal display.
    pub(crate) fn converted(&self, l: &Layer, node: Gamut) -> DrtU {
        let src = l.src_space;
        let mut u = DrtU::new(&Rendering { drt: Drt::None, ..self.rendering() }.params(node, self.out));
        // The white of a recording is adapted to that of the output once, the way it goes without nodes (`Gamut::to`: a camera to ACES by CAT02, as
        // its maker's transform does), also when its nodes lie in a working space between whose own way is another: a node that changes nothing
        // changes nothing. (Ways that are the same compose to the same matrix.)
        if node != src.gamut {
            u.to_display = src.gamut.to(self.out.gamut).mul(&node.to(src.gamut)).msl()
        }
        let c = &self.project.color;
        u.light = match src.tf {
            t @ (Transfer::Hlg | Transfer::Pq) if !is_hdr(self.out) && !self.scene_out() && c.hdr_to_sdr == "bt2408" => {
                // (BT.2408 annex 5: what the recording was made for -> SDR, its reference white where that of SDR is)
                let k = 100.0 / c.paper_white;
                let made = if t == Transfer::Pq { l.made_for() } else { HLG_PEAK as f32 };
                u.ts = [made * k, k * HDR_WHITE_NITS as f32, (t == Transfer::Hlg) as u8 as f32, 0.0];
                light::TO_SDR
            }
            Transfer::Hlg if self.out.tf == Transfer::Hlg || !is_hdr(self.out) => light::CODED,
            Transfer::Hlg => light::HLG,
            t if t.scene_referred() => light::CODED,
            _ => light::DISPLAY,
        };
        if u.light == light::DISPLAY {
            let k = self.white_gain(src);
            u.to_display = node.to(self.out.gamut).mul(&Mat3::diag(k, k, k)).msl();
            if let Some(x) = self.expands(src) {
                u.light = light::EXPANDED;
                u.ts = [x.sdr as f32, x.hdr as f32, k as f32, 0.0]
            }
        }
        u
    }
    /// How light of `from` that the nodes of a clip give comes onto the display. None: a LUT shows it, a view of OpenColorIO, nothing does (it is not seen, or its codes are
    /// shown as they are), or the project has no rendering for light of cameras.
    pub fn way(&self, clip: Id, from: Gamut) -> Option<pn_color::chart_shown::Way> {
        let l = self.items.iter().find_map(|i| if let Item::Layer(l) = i { Some(l).filter(|l| l.clip.id == clip) } else { None })?;
        if l.pipeline.mode == PipelineMode::Bypass || l.pipeline.mode == PipelineMode::Lut && !l.pipeline.lut.is_empty() || self.scene_out() {
            return None;
        }
        let src = l.src_space;
        if self.rendered(src) {
            return (self.drt != Drt::None && self.project.color.drt != "ocio").then(|| self.rendering_of(l, from).into());
        }
        // (as `converted` says it to the GPU)
        let hdr = is_hdr(self.out);
        let light = match src.tf {
            t @ (Transfer::Hlg | Transfer::Pq) if !hdr => Meant::InSdr { made: if t == Transfer::Pq { l.made_for() as f64 } else { HLG_PEAK }, white: self.project.color.paper_white as f64, hlg: t == Transfer::Hlg },
            Transfer::Hlg => Meant::Hlg,
            _ => match self.expands(src) {
                Some(x) => Meant::Stretched(x),
                None if hdr => Meant::Nits(HDR_WHITE_NITS * self.white_gain(src)),
                None => Meant::Nits(100.0),
            },
        };
        Some(pn_color::chart_shown::Way::Converted(Converted { to_display: from.to(self.out.gamut), out: self.out, peak: if hdr { self.peak as f64 } else { 100.0 }, light }))
    }
    /// How SDR becomes HDR where it is not shown as it is.
    pub(crate) fn expands(&self, src: ColorSpace) -> Option<Expansion> {
        let white = self.project.color.paper_white.min(self.peak) as f64;
        let on = self.project.color.sdr_to_hdr == "expand" && is_hdr(self.out) && !src.scene_referred() && !is_hdr(src);
        on.then(|| Expansion::new(white)).filter(|x| x.white > 100.0)
    }
    /// Display light of `src` in units of the output's: reference white moves everything that has no nits of its own.
    pub(crate) fn white_gain(&self, src: ColorSpace) -> f64 {
        let moves = is_hdr(self.out) && !src.scene_referred() && src.tf != Transfer::Pq;
        if moves { self.project.color.paper_white.min(self.peak) as f64 / HDR_WHITE_NITS } else { 1.0 }
    }
    /// Pictures made for a display go into a scene-referred output through the inverse of the rendering, so that rendering it shows them again.
    /// The rendering of `from` (of a log output: as footage of cameras that record it), and what light 1.0 of it is in it.
    pub(crate) fn inverse(&self, from: ColorSpace) -> Option<(DrtParams, f64)> {
        if !self.scene_out() || from.scene_referred() || self.drt == Drt::None {
            return None;
        }
        let (display, peak, white) = match from.tf {
            Transfer::Pq => (from, (self.peak as f64).max(1000.0), HDR_WHITE_NITS),
            _ => (ColorSpace { tf: Transfer::Gamma24, ..from }, 100.0, 100.0),
        };
        Some((
            Rendering { peak: peak as f32, ..self.rendering() }.params(self.out.gamut, display).clip(self.out.tf.sensor_clip()),
            white / peak,
        ))
    }
}
/// Frames of a stream by its rate, `per` moments each.
pub(crate) fn even(v: &VideoStream, per: i32) -> Even {
    let count = if v.frames > 0 { v.frames * per as i64 } else { i64::MAX / 2 };
    Even { rate: FrameRate::new(v.rate.num * per, v.rate.den), count }
}
const DAVINCI: ColorSpace = ColorSpace { gamut: Gamut::DavinciWide, tf: Transfer::DavinciIntermediate };
/// Space a camera LUT is fed with, and whether it was guessed from the LUT name. "native" = the clip's own code values.
pub fn lut_input_space(p: &ColorPipeline, src: ColorSpace) -> (ColorSpace, bool) {
    match p.lut_input.as_str() {
        "native" => (src, false),
        "" if p.lut.strip_prefix("builtin:").is_some_and(|b| pn_color::film::Film::of(b).is_some()) => (space(pn_color::film::INPUT), false),
        "" if pn_color::dcp::is(&p.lut) => (space(pn_color::dcp::INPUT), false),
        "" => match guess_input(file_name(p.lut.strip_prefix("builtin:").unwrap_or(&p.lut))) {
            Some(id) => (space(id), true),
            None => (src, false),
        },
        id => (space(id), false),
    }
}
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum OutStage {
    None,
    Drt,
    Lut { out: ColorSpace },
    Convert,
}
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Stages {
    pub node: ColorSpace,
    pub convert: bool,
    pub out: OutStage,
}

/// Layer geometry.
#[derive(Copy, Clone, Debug)]
pub struct Geometry {
    /// output pixel -> layer uv homography (row-major)
    pub inv: Mat3,
    /// layer size in output pixels
    pub size: (f64, f64),
    pub bounds: [f64; 4],
    pub identity: bool,
    /// Pitch or yaw: the sampling rate varies across the layer.
    pub persp: bool,
}
/// The size of a picture in the frame, before its transform.
pub fn fitted(c: &Clip, lt: Time, sw: f64, sh: f64, seq: &Sequence) -> (f64, f64) {
    let (w, h) = (seq.width as f64, seq.height as f64);
    // what has to do with everything around fills the frame, whatever shape its picture has
    if c.video.i(schemas::clip_video(), cv::SPHERE, lt) != 0 {
        return (w, h);
    }
    let (kx, ky) = match seq.scaling_of(c, lt) {
        1 => {
            let k = (w / sw).max(h / sh);
            (k, k)
        }
        2 => (w / sw, h / sh),
        3 => (1.0, 1.0),
        _ => {
            let k = (w / sw).min(h / sh);
            (k, k)
        }
    };
    (sw * kx, sh * ky)
}
/// A clip as an eye sees it: of the right eye turned, sized and moved up about the middle of the frame, after everything else of the clip, so that it lies
/// on the left one; then both shifted against each other by the convergence. None: as it is.
fn eyed(c: &Clip, lt: Time, eye: u8, (w, h): (u32, u32)) -> Option<Clip> {
    if !matches!(eye, 1 | 2) {
        return None;
    }
    let s = schemas::clip_video();
    let f = |i: usize| c.video.f(s, i, lt);
    let right = eye == 2;
    let by = f(cv::CONVERGENCE) / 200.0 * w as f32 * if right { -1.0 } else { 1.0 };
    let [up, roll, size] = if right { [f(cv::ALIGN_VERTICAL), f(cv::ALIGN_ROLL), f(cv::ALIGN_ZOOM)] } else { [0.0; 3] };
    if by == 0.0 && up == 0.0 && roll == 0.0 && size == 0.0 {
        return None;
    }
    let mut x = c.clone();
    let k = 1.0 + size as f64 / 100.0;
    let (sn, cs) = (roll as f64).to_radians().sin_cos();
    let up = up as f64 / 100.0 * h as f64;
    // (positions are pixels of the timeline from its middle, down; turns are clockwise)
    x.video.map_values(s, "position", lt, &|_, v| {
        let (px, py) = (v[0] as f64, v[1] as f64);
        [(k * (cs * px - sn * py)) as f32 + by, (k * (sn * px + cs * py) - up) as f32, v[2], v[3]]
    });
    if roll != 0.0 {
        x.video.map_values(s, "rotation", lt, &|_, v| [v[0] + roll, v[1], v[2], v[3]]);
    }
    if size != 0.0 {
        x.video.map_values(s, "zoom", lt, &|_, v| [v[0] * k as f32, v[1] * k as f32, v[2], v[3]]);
    }
    Some(x)
}
/// The floating window of an eye at a moment: that of the topmost clip that is seen there.
fn window(seq: &Sequence, t: Time, eye: u8) -> Option<[f32; 2]> {
    let s = schemas::clip_video();
    let c = seq.video.iter().rev().filter(|tr| !tr.muted).find_map(|tr| tr.clips.iter().find(|c| c.enabled && c.contains(t)))?;
    let v = c.video.v2(s, if eye == 1 { cv::WINDOW_LEFT } else { cv::WINDOW_RIGHT }, c.local_time(t));
    (v.x > 0.0 || v.y > 0.0).then(|| [v.x / 100.0, v.y / 100.0])
}
impl Plan {
    /// Both eyes of a timeline in one picture: each drawn as it is shown alone, in halves of the frame beside or above each other, or both in all of it.
    fn paired(p: &ProjectRef, seq: &SequenceRef, t: Time, o: &RenderOpts) -> Plan {
        let (w, h) = match o.eye {
            3 => ((o.w / 2).max(1), o.h),
            4 => (o.w, (o.h / 2).max(1)),
            _ => (o.w, o.h),
        };
        let one = |eye: u8| Plan::build(p, seq, t, &RenderOpts { eye, w, h, cut: None, roi: None, ..o.clone() });
        let (l, r) = (one(1), one(2));
        let mut seen = std::collections::HashSet::new();
        let needs: Vec<Need> = l.all_needs().into_iter().chain(r.all_needs()).filter(|n| seen.insert((&n.path, n.decode, n.stream, n.t, n.step, n.levels))).cloned().collect();
        let wishes = l.wishes.iter().chain(&r.wishes).cloned().collect();
        Plan {
            project: p.clone(),
            seq: seq.clone(),
            t,
            opts: o.clone(),
            out: l.out,
            working: l.working,
            drt: l.drt,
            peak: l.peak,
            ends: None,
            items: vec![],
            texts: 0,
            needs,
            wishes,
            over: None,
            pair: Some(Box::new([l, r])),
            window: None,
        }
    }
}
/// A view into a timeline that shows everything around, as a timeline: the size and the rate of the first, its picture as one clip.
fn looked(p: &ProjectRef, seq: &SequenceRef, look: [f32; 3], o: &RenderOpts) -> (ProjectRef, SequenceRef) {
    let mut q = Project::clone(p);
    let (clip, track, id) = (q.new_id(), q.new_id(), q.new_id());
    let dur = seq.duration().max(seq.rate.frame_dur());
    let mut c = Clip { id: clip, kind: ClipKind::Compound, sequence: seq.id, dur, ..Default::default() };
    let s = schemas::clip_video();
    let shape = o.w.max(1) as f32 / o.h.max(1) as f32;
    for (k, v) in [("sphere", 1.0), ("look_yaw", look[0]), ("look_pitch", look[1]), ("look_fov", look[2])] {
        let _ = c.video.set_f(s, k, v);
    }
    let track = Track { id: track, kind: TrackKind::Video, clips: vec![Arc::new(c)], ..Default::default() };
    let height = seq.height.max(2);
    let view = Sequence { id, name: seq.name.clone(), rate: seq.rate, width: ((height as f32 * shape).round() as u32).max(2), height, output: seq.output.clone(), peak_nits: seq.peak_nits, stereo: seq.stereo, video: vec![Arc::new(track)], ..Default::default() };
    let view = Arc::new(view);
    q.sequences.insert(id, view.clone());
    // (what is seen may be a state that the project does not have)
    q.sequences.insert(seq.id, seq.clone());
    (Arc::new(q), view)
}
/// `sw, sh`: source display size (pixels). Output is seq size scaled to opts.w × opts.h.
pub fn geometry(c: &Clip, lt: Time, sw: f64, sh: f64, seq: &Sequence, ow: u32, oh: u32) -> Geometry {
    let s = schemas::clip_video();
    let (w, h) = (seq.width as f64, seq.height as f64);
    let (lw, lh) = fitted(c, lt, sw, sh, seq);
    let (pos, zoom, anchor) = (c.video.v2(s, cv::POSITION, lt), c.video.v2(s, cv::ZOOM, lt), c.video.v2(s, cv::ANCHOR, lt));
    let rot = (c.video.f(s, cv::ROTATION, lt) + pn_model::curves::turn_along(&c.video, lt)) as f64;
    let (pitch, yaw) = (c.video.f(s, cv::PITCH, lt) as f64, c.video.f(s, cv::YAW, lt) as f64);
    let (fx, fy) = (if c.video.b(s, cv::FLIP_H, lt) { -1.0 } else { 1.0 }, if c.video.b(s, cv::FLIP_V, lt) { -1.0 } else { 1.0 });
    let tr = |x: f64, y: f64| Mat3([1., 0., x, 0., 1., y, 0., 0., 1.]);
    // 3D rotation (z, then x, then y) projected with the camera two frame heights away (of a photo: two heights of it, whatever the shape of its album is, but
    // where it keeps the frame as it had it in 0.4)
    let persp = crate::sizing::turned(rot, pitch, yaw, if seq.album && !c.by_frame { lh } else { h });
    let m = Mat3::diag(ow as f64 / w, oh as f64 / h, 1.0)
        .mul(&tr(w * 0.5 + pos.x as f64, h * 0.5 + pos.y as f64))
        .mul(&persp)
        .mul(&Mat3::diag(zoom.x as f64 * fx, zoom.y as f64 * fy, 1.0))
        .mul(&tr(-anchor.x as f64, -anchor.y as f64))
        .mul(&Mat3::diag(lw, lh, 1.0))
        .mul(&tr(-0.5, -0.5));
    // the part of the quad in front of the camera (clipped against a near plane) bounds the layer on screen
    let quad: Vec<[f64; 3]> = [(0., 0.), (1., 0.), (1., 1.), (0., 1.)].iter().map(|(u, v)| m.apply([*u, *v, 1.0])).collect();
    const NEAR: f64 = 0.02;
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    let mut add = |p: [f64; 3]| {
        let (x, y) = (p[0] / p[2], p[1] / p[2]);
        b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)]
    };
    for i in 0..4 {
        let (p, q) = (quad[i], quad[(i + 1) % 4]);
        if p[2] >= NEAR {
            add(p)
        }
        if (p[2] >= NEAR) != (q[2] >= NEAR) {
            let k = (NEAR - p[2]) / (q[2] - p[2]);
            add([p[0] + (q[0] - p[0]) * k, p[1] + (q[1] - p[1]) * k, NEAR])
        }
    }
    let inv = m.inverse();
    let (dw, dh) = (lw * zoom.x.abs() as f64 * ow as f64 / w, lh * zoom.y.abs() as f64 * oh as f64 / h);
    let full = b[0].abs() < 1e-6 && b[1].abs() < 1e-6 && (b[2] - ow as f64).abs() < 1e-6 && (b[3] - oh as f64).abs() < 1e-6;
    let plain = rot == 0.0 && pitch == 0.0 && yaw == 0.0;
    Geometry { inv, size: (dw, dh), bounds: b, identity: full && plain, persp: pitch != 0.0 || yaw != 0.0 }
}
#[cfg(test)]
mod looks {
    use super::*;
    /// However they are set, effects of several moments look no further than is said.
    #[test]
    fn no_effect_looks_further() {
        let mut most = 0;
        for s in schemas::all_video_fx().filter(|s| s.flags & schemas::fx_flags::TEMPORAL != 0) {
            for (numbers, others) in [(1, 0), (1, 1), (0, 1)] {
                let mut f = Effect::new(1, s.id);
                for d in s.defs.iter().filter(|d| d.id != "lock") {
                    let of = if matches!(d.ty, ParamType::Bool | ParamType::Choice) { others } else { numbers };
                    let _ = f.params.set(s, d.id, [if of == 1 { d.max } else { d.min }; 4], None);
                }
                let _ = f.params.set(s, "mix", [100.0; 4], None);
                for n in 0..121 {
                    let r = FrameRate::new(25, 1);
                    let v = crate::fx::temporal_offsets(std::slice::from_ref(&f), r.from_frame(n), r, &|_| None, false);
                    most = most.max(v.iter().map(|k| k.abs() as i64).max().unwrap_or(0))
                }
            }
        }
        assert_eq!(most, FURTHEST);
    }
}
