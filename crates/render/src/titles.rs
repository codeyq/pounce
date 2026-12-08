//! Titles and subtitles: CoreText layout and glyph masks on the CPU (cached), animated and composited on the GPU.
//!
//! * `render` is the renderer's entry point for Title layers, `render_title` does the same for any parameter set (preset previews, tests).
//! * `measure` / `measure_params` return laid-out bounds in frame pixels for on-screen controls, `fonts` the installed families.
//!
//! Sizes are points of a frame whose shorter side is 1080 lines, so a title looks the same at every output resolution. Text is drawn from
//! ≥ 2× supersampled coverage masks with an exact area filter; fill and stroke are composited as disjoint areas, so edges never fringe.
use crate::*;
use pn_model::schemas::tt;
use std::borrow::Cow;

#[path = "titles_anim.rs"]
mod anim;
#[path = "titles_body.rs"]
pub(crate) mod body;
#[path = "titles_draw.rs"]
mod draw;
#[path = "titles_glyphs.rs"]
mod glyphs;
#[path = "titles_layout.rs"]
mod layout;
#[path = "titles_break.rs"]
mod linebreak;
#[path = "titles_optical.rs"]
mod optical;
#[path = "titles_path.rs"]
mod path;
#[path = "titles_pictures.rs"]
mod pictures;
#[path = "titles_place.rs"]
mod place;
#[path = "titles_ramp.rs"]
mod ramp;
#[path = "titles_raster.rs"]
mod raster;
#[path = "titles_readings.rs"]
mod readings;
#[path = "titles_runs.rs"]
mod runs;
#[path = "titles_shape.rs"]
mod shape;
#[path = "titles_vertical.rs"]
mod vertical;
#[path = "titles_words.rs"]
pub mod words;
/// How an easing of titles runs (choice of `anim_ease`), 0..1; None: the animation's own.
pub fn ease_curve(choice: i32, x: f32) -> Option<f32> {
    anim::Ease::from_index(choice).map(|e| e.at(x))
}
pub use draw::{render_framed, render_part, render_title, render_words, warm};
pub use path::points as path_points;
pub use pictures::aspect_of as picture_aspect;
pub(crate) use pictures::{Picture, hold};
pub use place::{subtitle_base, title_safe};
pub use raster::purge;
pub use readings::{readings, words_of};

use anim::{Anim, Ease, Hold, Order, Tune, Unit};
pub use layout::Fallback;
use layout::{Line, Spec, TextLayout};
use raster::{Raster, raster_of};

pub use crate::text_ffi::{Axis as FontAxis, FaceInfo as FontFace, Family as FontFamily};

/// Design axes of a font (empty: it is not variable).
pub fn font_axes(font: &str) -> Vec<FontAxis> {
    crate::text_ffi::Face::resolve(font, 400, false, 72.0).0.axes()
}

/// Installed font families (system designs first). The list is built once per process; the first call takes ~100 ms, so call it off the main thread.
pub fn fonts() -> Arc<Vec<FontFamily>> {
    crate::text_ffi::families()
}

// ------------------------------------------------------------------ parameters
/// Parameters of a title clip. On subtitle tracks the built-in subtitle look, the track style and the clip's own values are layered; elsewhere
/// titles that nobody placed find their place (titles_place.rs). Characters that look different travel with them.
pub fn params<'a>(seq: &Sequence, c: &'a Clip) -> Cow<'a, ParamSet> {
    let p = placed(seq, c);
    if c.runs.is_empty() { p } else { Cow::Owned(with_runs(&p, c).into_owned()) }
}
/// Parameters with the runs of a clip.
pub fn with_runs<'a>(p: &'a ParamSet, c: &Clip) -> Cow<'a, ParamSet> {
    if c.runs.is_empty() {
        return Cow::Borrowed(p);
    }
    Cow::Owned(rich_params(p, &c.runs))
}
/// Parameters with characters that look different.
pub fn rich_params(p: &ParamSet, runs: &[TextRun]) -> ParamSet {
    let mut p = p.clone();
    if let Ok(t) = serde_json::to_string(runs) {
        p.set_text(RUNS, &t)
    }
    p
}
/// Not a parameter anybody sets: `Clip::runs` on its way to the layout.
const RUNS: &str = "runs#";
fn placed<'a>(seq: &Sequence, c: &'a Clip) -> Cow<'a, ParamSet> {
    match subtitle_track(seq, c) {
        None => match place::position(seq, c) {
            None => Cow::Borrowed(&c.gen_params),
            Some(at) => {
                let mut p = c.gen_params.clone();
                let _ = p.set(schemas::title(), "position", [at[0], at[1], 0.0, 0.0], None);
                Cow::Owned(p)
            }
        },
        Some(t) => {
            let mut p = subtitle_base(place::aspect(seq));
            p.merge(&t.style);
            p.merge(&c.gen_params);
            Cow::Owned(p)
        }
    }
}
/// What the style of a subtitle track lies over: the look that all captions have.
pub fn under_style(seq: &Sequence) -> ParamSet {
    subtitle_base(place::aspect(seq))
}
/// What the own values of a caption lie over: that look, and the style of its track. None: it is none.
pub fn under(seq: &Sequence, c: &Clip) -> Option<ParamSet> {
    let t = subtitle_track(seq, c)?;
    let mut p = under_style(seq);
    p.merge(&t.style);
    Some(p)
}
fn subtitle_track<'a>(seq: &'a Sequence, c: &Clip) -> Option<&'a TrackRef> {
    seq.subs.iter().find(|t| t.clips.get(t.clips.partition_point(|x| x.start < c.start)).is_some_and(|x| x.id == c.id))
}
/// A preset from `schemas::TITLE_PRESETS` as parameters, in a wide frame.
pub fn preset(id: &str) -> Option<ParamSet> {
    preset_for(id, 16, 9)
}
/// A preset as it is in frames of this shape.
pub fn preset_for(id: &str, w: u32, h: u32) -> Option<ParamSet> {
    schemas::TITLE_PRESETS.iter().find(|p| p.id == id)?.params(w, h).ok()
}

/// How letters are filled.
#[derive(Clone, Debug)]
struct Fill {
    /// 0 solid, 1 linear, 2 radial.
    kind: u8,
    stroke: bool,
    stops: String,
    colors: [[f32; 4]; 2],
    stroke_colors: [[f32; 4]; 2],
    angle: f32,
    /// What it runs over.
    over: Unit,
    range: [f32; 2],
}
#[derive(Copy, Clone, Debug)]
struct Inner {
    offset: [f32; 2],
    blur: f32,
    color: [f32; 4],
}
#[derive(Copy, Clone, Debug)]
struct Glow {
    color: [f32; 4],
    radius: f32,
    strength: f32,
}
#[derive(Copy, Clone, Debug)]
struct Bevel {
    size: f32,
    angle: f32,
    strength: f32,
}
/// Evaluated parameters.
#[derive(Clone, Debug)]
struct Style {
    spec: Spec,
    /// Current size / layout size, at most 1: keyframed sizes scale one layout (stroke included) that is made for the largest key.
    zoom: f32,
    /// Smallest `zoom` of the whole title.
    least: f32,
    /// Sizes of the keys, when there are different ones.
    sizes: Vec<f32>,
    /// No parameter moves anything: it may be drawn with masks made for its place.
    stands: bool,
    color: [f32; 4],
    fill: Fill,
    /// Horizontal place of the block relative to its position: 0, 0.5, 1; and the vertical one.
    anchor: [f32; 2],
    pos: [f32; 2],
    /// Strokes from the inside out, those with a width; points and colours.
    strokes: [(f32, [f32; 4]); 3],
    /// Offset, blur, colour, strength.
    shadow: Option<([f32; 2], f32, [f32; 4], f32)>,
    inner: Option<Inner>,
    glow: Option<Glow>,
    bevel: Option<Bevel>,
    boxed: Option<([f32; 4], [f32; 2], f32)>,
    /// A box for every line.
    box_lines: bool,
    box_stroke: Option<(f32, [f32; 4])>,
    line: Option<([f32; 4], f32)>,
    a_in: Anim,
    d_in: f32,
    a_out: Anim,
    d_out: f32,
    tune: Tune,
    hold: Hold,
    hold_period: f32,
    hold_amount: f32,
    /// Keyframes or values for the letters one by one.
    letters: bool,
    roll: i32,
    roll_hold: [f32; 2],
    roll_snap: bool,
    /// The frame that the text stands in, pixels.
    frame: Option<[f32; 2]>,
    /// What does not fit into it becomes smaller.
    shrink: bool,
    word_anim: Option<words::Mode>,
    word_color: [f32; 4],
    key: u64,
}
/// Pixels per point.
fn px_per_pt(w: u32, h: u32) -> f32 {
    w.min(h) as f32 / 1080.0
}
/// Parameters that change how a title is painted, not where anything is.
const PAINT: [&str; 19] = [
    "color", "color2", "fill_angle", "fill_range", "stroke_color", "stroke_color_b", "stroke2_color", "stroke3_color", "shadow_color", "shadow_offset",
    "shadow_blur", "shadow_strength", "inner_color", "glow_color", "glow_strength", "bevel_angle", "bevel_strength", "box_color", "word_color",
];
/// Parameters of the letters one by one.
const LETTERS: [(usize, &str); 9] = [
    (tt::WRITE_ON, "write_on"),
    (tt::UNIT_OFFSET, "unit_offset"),
    (tt::UNIT_SCALE, "unit_scale"),
    (tt::UNIT_ROTATION, "unit_rotation"),
    (tt::UNIT_OPACITY, "unit_opacity"),
    (tt::UNIT_BLUR, "unit_blur"),
    (tt::UNIT_DELAY, "unit_delay"),
    (tt::UNIT_TURN, "unit_turn"),
    (tt::UNIT_AWAY, "unit_away"),
];
impl Style {
    /// `draw`: for a picture, not just for its bounds.
    fn laid_out(p: &ParamSet, t: Time, w: u32, h: u32, draw: bool) -> (Style, Arc<TextLayout>) {
        let mut st = Style::eval(p, t, w, h);
        if st.shrink {
            optical::shrink(&mut st, w, h)
        }
        let lay = optical::layout(&mut st, draw.then_some((w, h)));
        (st, lay)
    }
    /// How far the strokes reach outside of the letters, points.
    fn reach(&self) -> f32 {
        self.strokes.iter().map(|s| s.0).sum()
    }
    /// Reach of every stroke.
    fn reaches(&self) -> [f32; 3] {
        let mut sum = 0.0;
        self.strokes.map(|s| {
            sum += s.0;
            if s.0 > 0.0 { sum } else { 0.0 }
        })
    }
    fn eval(p: &ParamSet, t: Time, w: u32, h: u32) -> Style {
        let s = schemas::title();
        let f = |i| p.f(s, i, t);
        let c = |i| p.get(s, i, t);
        let size = f(tt::SIZE);
        let mut sizes: Vec<f32> = p.keys("size").map_or(vec![], |k| k.iter().map(|k| k.v[0].max(1.0)).collect());
        let (base, smallest) = match &sizes[..] {
            [] => (size, size),
            v => v.iter().fold((1.0, f32::INFINITY), |a: (f32, f32), v| (a.0.max(*v), a.1.min(*v))),
        };
        if base == smallest {
            sizes.clear()
        }
        let zoom = size / base.max(1e-3);
        let roll = p.i(s, tt::ROLL, t);
        let line = p.b(s, tt::LINE, t).then(|| (c(tt::LINE_COLOR), f(tt::LINE_WIDTH)));
        let vertical = p.i(s, tt::DIRECTION, t) == 1 && roll != 2;
        let room = if vertical { h } else { w } as f32;
        let max_width = f(tt::MAX_WIDTH) * room / px_per_pt(w, h).max(1e-6) / zoom.max(1e-3);
        let (align, valign) = (p.i(s, tt::ALIGN, t).clamp(0, 3) as u8, p.i(s, tt::VALIGN, t).clamp(0, 2) as u8);
        // along the line: the columns of vertical text are aligned at their tops, middles or ends
        let along = if vertical && align != 3 { valign } else { align };
        let mut strokes = [(0.0, [0.0; 4]); 3];
        let wide = [(tt::STROKE_WIDTH, tt::STROKE_COLOR), (tt::STROKE2_WIDTH, tt::STROKE2_COLOR), (tt::STROKE3_WIDTH, tt::STROKE3_COLOR)];
        let mut n = 0;
        for (wi, ci) in wide {
            if f(wi) > 0.0 {
                strokes[n] = (f(wi), c(ci));
                n += 1
            }
        }
        let color = c(tt::COLOR);
        let fill = Fill {
            kind: p.i(s, tt::FILL, t).clamp(0, 2) as u8,
            stroke: p.i(s, tt::STROKE_FILL, t) == 1 && strokes[0].0 > 0.0,
            stops: p.text("fill_stops").to_string(),
            colors: [color, c(tt::COLOR2)],
            stroke_colors: [strokes[0].1, c(tt::STROKE_COLOR_B)],
            angle: f(tt::FILL_ANGLE),
            over: [Unit::Block, Unit::Line, Unit::Word, Unit::Char][p.i(s, tt::FILL_SCOPE, t).clamp(0, 3) as usize],
            range: [c(tt::FILL_RANGE)[0], c(tt::FILL_RANGE)[1]],
        };
        // rolls are as long as they are, and a path has its own place
        let frame = f(tt::FRAME_HEIGHT);
        let frame = (frame > 0.0 && roll == 0 && p.i(s, tt::PATH, t) == 0).then(|| if vertical { [frame * w as f32, f(tt::MAX_WIDTH) * h as f32] } else { [f(tt::MAX_WIDTH) * w as f32, frame * h as f32] });
        let letters = LETTERS.iter().any(|(i, id)| p.animated(id) || c(*i) != s.defs[*i].def);
        let word_anim = words::Mode::from_index(p.i(s, tt::WORD_ANIM, t));
        let hold = Hold::from_index(p.i(s, tt::ANIM_HOLD, t));
        let moves = p.iter().any(|v| v.keys.as_ref().is_some_and(|k| !k.is_empty()) && !PAINT.contains(&&*v.id));
        let mut key = 5u64;
        for (i, d) in s.defs.iter().enumerate() {
            key = match d.ty {
                ParamType::Str => hash64(p.text(d.id).as_bytes(), key ^ i as u64),
                _ => hash64(bytemuck::cast_slice(&c(i)), key),
            }
        }
        key = hash64(p.text(RUNS).as_bytes(), key);
        Style {
            spec: Spec {
                text: p.text("text").to_string(),
                font: p.text("font").to_string(),
                weight: p.i(s, tt::WEIGHT, t) as u16,
                italic: p.b(s, tt::ITALIC, t),
                size: base,
                align: along,
                max_width,
                tracking: f(tt::TRACKING),
                spacing: f(tt::LINE_SPACING),
                uppercase: p.b(s, tt::UPPERCASE, t),
                hierarchy: line.is_some() && roll == 0,
                second: (
                    p.i(s, tt::SECOND_WEIGHT, t).clamp(0, 900) as u16,
                    (f(tt::SECOND_SIZE) * 0.01).max(0.1),
                    (f(tt::SECOND_OPACITY) * 0.01).clamp(0.0, 1.0),
                ),
                single: roll == 2,
                vertical,
                breaking: p.i(s, tt::LINE_BREAKING, t).clamp(0, 3) as u8,
                balance: p.i(s, tt::LINE_BALANCE, t).clamp(0, 2) as u8,
                cjk_spacing: f(tt::CJK_SPACING),
                para_spacing: f(tt::PARA_SPACING),
                features: p.text("features").to_string(),
                axes: p.text("axes").to_string(),
                runs: raster::runs_of(p.text("text"), p.text(RUNS)),
            },
            zoom,
            least: smallest.min(size) / base.max(1e-3),
            sizes,
            stands: !moves && !letters && hold == Hold::None && roll == 0,
            color,
            fill,
            anchor: [[0.0, 0.5, 1.0, 0.5][align as usize], [0.0, 0.5, 1.0][valign as usize]],
            pos: [c(tt::POSITION)[0], c(tt::POSITION)[1]],
            strokes,
            shadow: p
                .b(s, tt::SHADOW, t)
                .then(|| ([c(tt::SHADOW_OFFSET)[0], c(tt::SHADOW_OFFSET)[1]], f(tt::SHADOW_BLUR), c(tt::SHADOW_COLOR), f(tt::SHADOW_STRENGTH) * 0.01)),
            inner: p.b(s, tt::INNER, t).then(|| Inner {
                offset: [c(tt::INNER_OFFSET)[0], c(tt::INNER_OFFSET)[1]],
                blur: f(tt::INNER_BLUR),
                color: c(tt::INNER_COLOR),
            }),
            glow: p
                .b(s, tt::GLOW, t)
                .then(|| Glow { color: c(tt::GLOW_COLOR), radius: f(tt::GLOW_RADIUS), strength: f(tt::GLOW_STRENGTH) / 100.0 })
                .filter(|g| g.color[3] > 0.0 && g.strength > 0.0),
            bevel: p
                .b(s, tt::BEVEL, t)
                .then(|| Bevel { size: f(tt::BEVEL_SIZE), angle: f(tt::BEVEL_ANGLE), strength: f(tt::BEVEL_STRENGTH) / 100.0 })
                .filter(|b| b.strength > 0.0),
            boxed: p.b(s, tt::BOX, t).then(|| (c(tt::BOX_COLOR), [c(tt::BOX_PAD)[0], c(tt::BOX_PAD)[1]], f(tt::BOX_RADIUS))),
            box_lines: p.i(s, tt::BOX_SCOPE, t) == 1,
            box_stroke: (f(tt::BOX_STROKE) > 0.0).then(|| (f(tt::BOX_STROKE), c(tt::BOX_STROKE_COLOR))),
            line,
            a_in: Anim::from_index(p.i(s, tt::ANIM_IN, t)),
            d_in: f(tt::ANIM_IN_DUR),
            a_out: Anim::from_index(p.i(s, tt::ANIM_OUT, t)),
            d_out: f(tt::ANIM_OUT_DUR),
            tune: Tune {
                unit: Unit::from_index(p.i(s, tt::ANIM_UNIT, t)),
                order: Order::from_index(p.i(s, tt::ANIM_ORDER, t)),
                spread: f(tt::ANIM_SPREAD) / 100.0,
                ease: Ease::from_index(p.i(s, tt::ANIM_EASE, t)),
                amount: f(tt::ANIM_AMOUNT) / 100.0,
            },
            hold,
            hold_period: f(tt::HOLD_PERIOD),
            hold_amount: f(tt::HOLD_AMOUNT) / 100.0,
            letters,
            roll,
            roll_hold: [c(tt::ROLL_HOLD)[0], c(tt::ROLL_HOLD)[1]],
            roll_snap: p.b(s, tt::ROLL_SNAP, t),
            frame,
            shrink: frame.is_some() && p.i(s, tt::FRAME_FIT, t) == 1,
            word_anim,
            word_color: c(tt::WORD_COLOR),
            key,
        }
    }
    fn blurs(&self) -> bool {
        self.a_in.blurs() || self.a_out.blurs() || self.letters
    }
}

// ------------------------------------------------------------------ placement
/// Glyph masks of a title at an output size.
fn masks(st: &Style, lay: &TextLayout, w: u32, h: u32) -> Arc<Raster> {
    let least = st.least * st.a_in.smallest().min(st.a_out.smallest());
    raster_of(lay, px_per_pt(w, h), st.spec.size, st.reaches(), st.blurs() || least < draw::DETAIL)
}
/// Masks for exactly the place where a title stands.
fn still_masks(st: &Style, lay: &TextLayout, pl: &Placed) -> Arc<Raster> {
    let at: Vec<[f32; 2]> = lay.glyphs.iter().map(|g| pl.glyph(lay, g)).collect();
    raster::exact_of(lay, &at, pl.kk, st.reaches())
}
/// Everything in frame pixels.
struct Placed {
    /// Pixels per layout unit, pixels per point.
    kk: f32,
    k: f32,
    ox: f32,
    oy: f32,
    tw: f32,
    th: f32,
    /// Extra space between the first paragraph and the rest (horizontal accent line).
    gap: f32,
    boxr: Option<[f32; 4]>,
    line: Option<[f32; 4]>,
    /// The accent line stands.
    upright: bool,
}
/// Where a roll or crawl is.
#[derive(Copy, Clone, Debug)]
struct Roll {
    tau: f64,
    dur: f64,
    /// Seconds per frame; 0: not known.
    frame: f64,
}
impl Placed {
    fn new(st: &Style, lay: &TextLayout, w: u32, h: u32, roll: Option<Roll>) -> Placed {
        let k = px_per_pt(w, h);
        let kk = k * st.zoom;
        let first = &lay.lines[0];
        let last = &lay.lines[lay.lines.len() - 1];
        let em = first.size * kk;
        let centered = st.anchor[0] == 0.5;
        let split = st.line.is_some() && centered && st.spec.hierarchy && last.para > first.para && !lay.vertical;
        let lw = st.line.map(|l| l.1 * k).unwrap_or(0.0);
        let gap = if split { lw + 0.42 * em } else { 0.0 };
        let (tw, th) = (lay.w * kk, lay.h * kk + gap);
        // in a frame the position is its middle, and the text lies at its sides
        let [fw, fh] = st.frame.unwrap_or_default();
        let ax = st.pos[0] * w as f32 - 0.5 * fw + (fw - tw) * st.anchor[0];
        let ay = st.pos[1] * h as f32 - 0.5 * fh + (fh - th) * st.anchor[1];
        let (ox, oy) = match (st.roll, roll) {
            (1, Some(r)) => {
                let middle = |l: &Line| l.middle() * kk + if l.para > first.para { gap } else { 0.0 };
                // holding: what is shorter than the frame stands where it was put, else its first or last line in the middle
                let (a, b) = match th < h as f32 {
                    true => (ay, ay),
                    false => (0.5 * h as f32 - middle(first), 0.5 * h as f32 - middle(last)),
                };
                let from = if st.roll_hold[0] > 0.0 { a } else { h as f32 + 0.1 * em };
                let to = if st.roll_hold[1] > 0.0 { b } else { -th - 0.1 * em };
                (ax, r.at(from, to, st))
            }
            (2, Some(r)) => {
                let from = if st.roll_hold[0] > 0.0 { ax.max(0.05 * w as f32) } else { w as f32 + 0.1 * em };
                let to = if st.roll_hold[1] > 0.0 { (0.95 * w as f32 - tw).min(ax) } else { -tw - 0.1 * em };
                (r.at(from, to, st), ay)
            }
            _ => (ax, ay),
        };
        let mut line = None;
        let boxr = st.boxed.map(|(_, p, _)| [ox - p[0] * k, oy - p[1] * k, ox + tw + p[0] * k, oy + th + p[1] * k]);
        let mut boxr = boxr.filter(|_| !st.box_lines);
        let mut upright = false;
        if st.line.is_some() && lay.vertical {
            // a rule at the right of the first column
            upright = true;
            let g = (0.22 * em).max(8.0 * k);
            line = Some([ox + tw + g, oy + first.x0 * kk, ox + tw + g + lw, oy + first.x1 * kk]);
        } else if st.line.is_some() {
            if centered {
                let len = (2.4 * em).max(0.42 * tw).min(tw.max(1.2 * em));
                let cx = ox + tw * 0.5;
                let y = if split {
                    // midway between the last line of the first paragraph and the next one
                    let a = lay.lines.iter().rev().find(|l| l.para == first.para).unwrap_or(first);
                    oy + a.bottom() * kk + 0.5 * gap - 0.5 * lw - 0.06 * em
                } else {
                    oy + th + 0.16 * em
                };
                line = Some([cx - len * 0.5, y, cx + len * 0.5, y + lw]);
                if let (Some(b), false) = (&mut boxr, split) {
                    b[3] += 0.16 * em + lw;
                }
            } else {
                upright = true;
                let right = st.anchor[0] == 1.0;
                if let Some(b) = &mut boxr {
                    if right {
                        b[2] += lw
                    } else {
                        b[0] -= lw
                    }
                    line = Some(if right { [b[2] - lw, b[1], b[2], b[3]] } else { [b[0], b[1], b[0] + lw, b[3]] });
                } else {
                    let g = (0.3 * em).max(10.0 * k);
                    let (y0, y1) = (
                        oy + (first.baseline - first.mid - 0.43 * first.size) * kk,
                        oy + gap + (last.baseline - last.mid + 0.43 * last.size) * kk,
                    );
                    line = Some(if right { [ox + tw + g, y0, ox + tw + g + lw, y1] } else { [ox - g - lw, y0, ox - g, y1] });
                }
            }
        }
        Placed { kk, k, ox, oy, tw, th, gap, boxr, line, upright }
    }
    fn line_y(&self, lay: &TextLayout, para: u32, y: f32) -> f32 {
        self.oy + y * self.kk + if para > lay.lines[0].para { self.gap } else { 0.0 }
    }
    /// A place along the lines in pixels: x of rows, y of columns.
    fn along(&self, lay: &TextLayout, v: f32) -> f32 {
        if lay.vertical { self.oy + v * self.kk } else { self.ox + v * self.kk }
    }
    /// Middle of a line in pixels: y of rows, x of columns.
    fn middle(&self, lay: &TextLayout, l: &Line) -> f32 {
        if lay.vertical { self.ox + l.baseline * self.kk } else { self.line_y(lay, l.para, l.middle()) }
    }
    /// Origin of a glyph.
    fn glyph(&self, lay: &TextLayout, g: &layout::Glyph) -> [f32; 2] {
        if lay.vertical {
            return [self.ox + g.x * self.kk, self.oy + g.y * self.kk];
        }
        [self.ox + g.x * self.kk, self.line_y(lay, lay.lines[lay.chars[g.ch as usize].line as usize].para, g.y)]
    }
    /// Part of a line: from and to along it (layout units), before and behind its middle (pixels).
    fn part(&self, lay: &TextLayout, l: &Line, x: [f32; 2], c: [f32; 2]) -> [f32; 4] {
        let (a, b, m) = (self.along(lay, x[0]), self.along(lay, x[1]), self.middle(lay, l));
        if lay.vertical { [m + c[0], a, m + c[1], b] } else { [a, m + c[0], b, m + c[1]] }
    }
    /// The box of one line.
    fn line_box(&self, lay: &TextLayout, l: &Line, pad: [f32; 2]) -> [f32; 4] {
        let half = 0.6 * l.size * self.kk;
        let r = self.part(lay, l, [l.x0, l.x1], [-half, half]);
        let p = pad.map(|v| v * self.k);
        [r[0] - p[0], r[1] - p[1], r[2] + p[0], r[3] + p[1]]
    }
    /// The letters of all lines without the space around them: what a gradient over the title runs over.
    fn letters(&self, lay: &TextLayout) -> [f32; 4] {
        lay.lines.iter().map(|l| self.part(lay, l, [l.x0, l.x1], [-0.44 * l.size * self.kk, 0.44 * l.size * self.kk])).fold(NOTHING, union)
    }
}
impl Roll {
    /// Frames and whole pixels per frame of a way: (pixels per frame, frames it takes).
    fn pace(&self, way: f32, st: &Style) -> (f32, f64) {
        let (a, b) = (st.roll_hold[0] as f64, st.roll_hold[1] as f64);
        let moving = (self.dur - a - b).max(self.dur * 0.05);
        if !st.roll_snap || self.frame <= 0.0 {
            return (way * self.frame.max(0.0) as f32 / moving as f32, moving);
        }
        let frames = (moving / self.frame).round().max(1.0) as f32;
        let step = (way.abs() / frames).ceil().max(1.0) * way.signum();
        (step, ((way / step).ceil() as f64) * self.frame)
    }
    fn at(&self, from: f32, to: f32, st: &Style) -> f32 {
        let a = st.roll_hold[0] as f64;
        let moving = (self.dur - a - st.roll_hold[1] as f64).max(self.dur * 0.05);
        if st.roll_snap && self.frame > 0.0 {
            let (step, _) = self.pace(to - from, st);
            let n = (((self.tau - a) / self.frame).floor()).max(0.0) as f32;
            let v = from.round() + step * n;
            // it stops where it would have passed its end
            return if step < 0.0 { v.max(to.round()) } else { v.min(to.round()) };
        }
        lerp(from, to, ((self.tau - a) / moving).clamp(0.0, 1.0) as f32)
    }
}

// ------------------------------------------------------------------ public measuring
#[derive(Clone, Debug, Default)]
pub struct LineBounds {
    pub rect: Rect,
    /// y of the baseline; middle of a column.
    pub baseline: f32,
    /// Byte range in the text parameter.
    pub start: usize,
    pub end: usize,
    /// (byte offset, x; y in columns) of every caret position in logical order.
    pub carets: Vec<(usize, f32)>,
}
impl LineBounds {
    /// The caret in front of a byte: from one side of the line to the other.
    pub fn caret(&self, byte: usize, vertical: bool) -> (Vec2, Vec2) {
        let r = &self.rect;
        let v = self.carets.iter().min_by_key(|c| c.0.abs_diff(byte)).map_or(if vertical { r.y } else { r.x }, |c| c.1);
        if vertical { (vec2(r.x, v), vec2(r.r(), v)) } else { (vec2(v, r.y), vec2(v, r.b())) }
    }
}
/// Frame-pixel bounds of a title before the clip transform.
#[derive(Clone, Debug, Default)]
pub struct TitleBounds {
    /// Text block (line boxes): what alignment and position refer to.
    pub text: Rect,
    /// Tight union of glyph outlines.
    pub ink: Rect,
    /// Everything drawn: text, stroke, box, accent line, shadow.
    pub outer: Rect,
    pub background: Option<Rect>,
    /// The box whose corners are round (of boxes of lines: the one of the first line), and how many pixels a point of its roundness is.
    pub round: Option<(Rect, f32)>,
    pub accent: Option<Rect>,
    /// The place the text is aligned to: its position parameter in pixels, plus `moved`.
    pub anchor: Vec2,
    /// The frame that the text stands in.
    pub frame: Option<Rect>,
    /// How far it stands from its position parameter because nobody placed it: into the safe area, clear of subtitles.
    pub moved: Vec2,
    pub lines: Vec<LineBounds>,
    /// Lines are columns, from right to left.
    pub vertical: bool,
    /// The font parameter is not installed; the system font stands in.
    pub missing_font: bool,
    /// Characters that the font does not have.
    pub fallback: Vec<Fallback>,
    /// Roll or crawl: how fast it is.
    pub roll: Option<RollSpeed>,
}
/// How fast a roll or crawl moves.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct RollSpeed {
    pub pixels_per_frame: f32,
    /// How long a line needs to cross the frame.
    pub seconds_on_screen: f32,
    /// Pixels it has to go in all.
    pub way: f32,
}
/// How fast a roll or crawl is in a clip of this length; None: it stands.
pub fn roll_speed(p: &ParamSet, dur: Time, frame: Time, w: u32, h: u32) -> Option<RollSpeed> {
    let (st, lay) = Style::laid_out(p, Time::ZERO, w, h, false);
    if st.roll == 0 || lay.lines.is_empty() || dur.0 <= 0 {
        return None;
    }
    let at = |tau: f64| {
        let pl = Placed::new(&st, &lay, w, h, Some(Roll { tau, dur: dur.secs(), frame: 0.0 }));
        if st.roll == 1 { pl.oy } else { pl.ox }
    };
    let way = at(dur.secs()) - at(0.0);
    let r = Roll { tau: 0.0, dur: dur.secs(), frame: frame.secs() };
    let (step, _) = r.pace(way, &st);
    let across = if st.roll == 1 { h } else { w } as f32;
    let v = step.abs().max(1e-6);
    Some(RollSpeed { pixels_per_frame: step.abs(), seconds_on_screen: across / v * frame.secs() as f32, way: way.abs() })
}
fn to_rect(r: [f32; 4]) -> Rect {
    rect(r[0], r[1], r[2] - r[0], r[3] - r[1])
}
fn union(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}
const NOTHING: [f32; 4] = [f32::INFINITY, f32::INFINITY, f32::NEG_INFINITY, f32::NEG_INFINITY];
/// Bounds of a title clip at sequence time `t`, for a w×h frame, at rest (animation and roll excluded).
pub fn measure(seq: &Sequence, clip: &Clip, t: Time, w: u32, h: u32) -> TitleBounds {
    let moved = (subtitle_track(seq, clip).is_none().then(|| place::position(seq, clip)).flatten()).map_or(Vec2::default(), |at| {
        let own = clip.gen_params.get(schemas::title(), tt::POSITION, Time::ZERO);
        vec2((at[0] - own[0]) * w as f32, (at[1] - own[1]) * h as f32)
    });
    TitleBounds { moved, ..measure_params(&params(seq, clip), clip.local_time(t), w, h) }
}
/// Bounds of any title parameter set (`t` = local time for keyframes).
pub fn measure_params(p: &ParamSet, t: Time, w: u32, h: u32) -> TitleBounds {
    let (st, lay) = Style::laid_out(p, t, w, h, false);
    let anchor = vec2(st.pos[0] * w as f32, st.pos[1] * h as f32);
    let frame = st.frame.map(|f| rect(anchor.x - 0.5 * f[0], anchor.y - 0.5 * f[1], f[0], f[1]));
    if lay.lines.is_empty() {
        return TitleBounds { text: rect(anchor.x, anchor.y, 0.0, 0.0), anchor, frame, ..Default::default() };
    }
    let pl = Placed::new(&st, &lay, w, h, None);
    let mut ink = NOTHING;
    for (f, u) in lay.faces.iter().enumerate() {
        let ids: Vec<u16> = lay.cells.iter().filter(|c| c.face == f as u16).map(|c| c.gid).collect();
        let boxes: HashMap<u16, [f32; 4]> = ids.iter().copied().zip(u.ink(&ids)).collect();
        for g in &lay.glyphs {
            let id = lay.cells[g.cell as usize];
            if id.face != f as u16 {
                continue;
            }
            let b = boxes[&id.gid];
            if b[2] <= b[0] {
                continue;
            }
            // as it is drawn: grown where the program makes it bold
            let g0 = u.bold;
            let b = [b[0] - g0, b[1] - g0, b[2] + g0, b[3] + g0];
            // y up; on its side: (x, y) → (y, -x)
            let b = if id.turn { [b[1], -b[2], b[3], -b[0]] } else { b };
            let at = pl.glyph(&lay, g);
            ink = union(ink, [at[0] + b[0] * pl.kk, at[1] - b[3] * pl.kk, at[0] + b[2] * pl.kk, at[1] - b[1] * pl.kk]);
        }
    }
    if ink[0] > ink[2] {
        ink = [pl.ox, pl.oy, pl.ox + pl.tw, pl.oy + pl.th];
    }
    let s = st.reach() * pl.kk;
    // letters with their strokes: what shadow and glow are made from
    let letters = [ink[0] - s, ink[1] - s, ink[2] + s, ink[3] + s];
    let mut outer = letters;
    if let Some((o, b, _, _)) = st.shadow {
        // (it is sampled between pixels, so that it ends one behind its last one)
        let (dx, dy, r) = (o[0] * pl.k, o[1] * pl.k, 1.5 * b * pl.k + 1.0);
        outer = union(outer, [outer[0] + dx - r, outer[1] + dy - r, outer[2] + dx + r, outer[3] + dy + r]);
    }
    if let Some(g) = st.glow {
        let r = 1.5 * g.radius * pl.k;
        outer = union(outer, [letters[0] - r, letters[1] - r, letters[2] + r, letters[3] + r]);
    }
    for r in pl.boxr.iter().chain(&pl.line) {
        outer = union(outer, *r);
    }
    if let (Some((_, pad, _)), true) = (st.boxed, st.box_lines) {
        outer = lay.lines.iter().map(|l| pl.line_box(&lay, l, pad)).fold(outer, union);
    }
    let lines = lay
        .lines
        .iter()
        .map(|l| {
            let cs = &lay.chars[l.chars.start as usize..l.chars.end as usize];
            let mut carets: Vec<(usize, f32)> = vec![];
            for c in cs {
                let (a, b) = if l.rtl { (c.x1, c.x0) } else { (c.x0, c.x1) };
                carets.push((c.src[0] as usize, pl.along(&lay, a)));
                if c.src[1] == l.src[1] {
                    carets.push((c.src[1] as usize, pl.along(&lay, b)));
                }
            }
            carets.dedup_by_key(|c| c.0);
            let half = 0.6 * l.size * pl.kk;
            LineBounds {
                rect: to_rect(pl.part(&lay, l, [l.x0, l.x1], [-half, half])),
                baseline: if lay.vertical { pl.middle(&lay, l) } else { pl.line_y(&lay, l.para, l.baseline) },
                start: l.src[0] as usize,
                end: l.src[1] as usize,
                carets,
            }
        })
        .collect();
    TitleBounds {
        text: rect(pl.ox, pl.oy, pl.tw, pl.th),
        ink: to_rect(ink),
        outer: to_rect(outer),
        background: pl.boxr.map(to_rect),
        round: match (st.boxed, st.box_lines) {
            (Some((_, pad, _)), true) => lay.lines.first().map(|l| (to_rect(pl.line_box(&lay, l, pad)), pl.k)),
            _ => pl.boxr.map(|b| (to_rect(b), pl.k)),
        },
        accent: pl.line.map(to_rect),
        anchor,
        frame,
        moved: Vec2::default(),
        lines,
        vertical: lay.vertical,
        missing_font: lay.missing_font,
        fallback: lay.fallback.clone(),
        roll: None,
    }
}

// ------------------------------------------------------------------ rendering
/// How swatch colors become code values.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Encoding {
    pub space: ColorSpace,
    /// SDR white in HDR encodings, nits.
    pub paper: f32,
    /// Peak of HDR displays, nits (HLG system gamma).
    pub peak: f32,
    /// How SDR becomes HDR where it is not shown as it is.
    pub expands: Option<Expansion>,
}
impl Encoding {
    pub fn new(space: ColorSpace, paper: f32, peak: f32) -> Encoding {
        Encoding { space, paper, peak, expands: None }
    }
    /// Of the output of a plan.
    pub fn of(plan: &Plan) -> Encoding {
        Encoding { expands: plan.expands(space("srgb")), ..Encoding::new(plan.out, plan.project.color.paper_white, plan.peak) }
    }
    /// sRGB swatch → code values (alpha untouched).
    pub fn swatch(&self, c: [f32; 4]) -> [f32; 4] {
        let l = Gamut::Rec709.to(self.space.gamut).apply([c[0], c[1], c[2]].map(|v| Transfer::Srgb.decode(v as f64)));
        let top = l[0].max(l[1]).max(l[2]);
        let l = match self.expands {
            Some(x) if top > 0.0 => l.map(|v| v * x.at(top) / top),
            _ => l,
        };
        let o = match self.space.tf {
            Transfer::Pq => l.map(|x| nits_to_pq(x.max(0.0) * self.paper as f64)),
            Transfer::Hlg => {
                let peak = self.hlg_peak();
                hlg_scene(l.map(|x| x * self.paper.min(peak) as f64), peak as f64, self.space.gamut.luma()).map(hlg_oetf)
            }
            t => l.map(|x| t.encode(x)),
        };
        [o[0] as f32, o[1] as f32, o[2] as f32, c[3]]
    }
    /// Linear scale for shader encoding of sRGB pixels (emoji); for HLG relative to the peak, before the inverse of its system gamma.
    fn pixel_scale(&self) -> f32 {
        match self.space.tf {
            Transfer::Pq => self.paper / HDR_WHITE_NITS as f32,
            Transfer::Hlg => self.paper.min(self.hlg_peak()) / self.hlg_peak(),
            _ => 1.0,
        }
    }
    fn hlg_peak(&self) -> f32 {
        self.peak.clamp(100.0, 10000.0)
    }
    /// Luminance weights and 1 / system gamma - 1.
    fn hlg(&self) -> [f32; 4] {
        let l = self.space.gamut.luma();
        [l[0] as f32, l[1] as f32, l[2] as f32, (1.0 / hlg_gamma(self.hlg_peak() as f64) - 1.0) as f32]
    }
}
/// One title frame to draw.
pub struct Request<'a> {
    pub params: &'a ParamSet,
    /// Local time (keyframes).
    pub t: Time,
    /// Seconds since the clip head (sampled at the frame centre) and clip length; animation and roll depend only on these.
    pub tau: f64,
    pub dur: f64,
    pub w: u32,
    pub h: u32,
    pub enc: Encoding,
}

// ------------------------------------------------------------------ through the renderer
/// Encoding that makes a title come out right after the color stages the plan runs on its layer.
fn plan_encoding(l: &Layer, plan: &Plan) -> Encoding {
    let st = plan.stages(l);
    let paper = plan.project.color.paper_white;
    if !st.convert && st.out == OutStage::None {
        return Encoding::of(plan);
    }
    // the conversion to HDR puts SDR white at reference white
    Encoding::new(l.src_space, paper, plan.peak)
}
fn request<'a>(l: &Layer, plan: &Plan, p: &'a ParamSet) -> Request<'a> {
    let half = plan.seq.rate.frame_dur().secs() * 0.5;
    // (its animations run over what it is a part of)
    let (from, long) = l.clip.life_run();
    Request {
        params: p,
        t: l.local_t,
        tau: (l.seq_t - from).secs() + half,
        dur: long.secs(),
        w: plan.opts.w,
        h: plan.opts.h,
        enc: plan_encoding(l, plan),
    }
}
/// Premultiplied RGBA16F title layer at plan size, in the encoding the layer's color stages expect (the plan's output space unless the layer
/// is converted or graded later); `part`: of the part of the frame that it is in, as a source that lies in the frame as it is.
pub(crate) fn render(cmd: &mut Cmd, q: &Queue, l: &Layer, plan: &Plan, part: bool) -> Result<layer::Prepared> {
    let _p = perf::scope("titles.render");
    let p = params(&plan.seq, &l.clip);
    let frame = plan.seq.rate.frame_dur();
    let (t, f) = draw::drawn(q, &request(l, plan, &p), &l.clip.words, l.local_t + frame / 2, frame.secs(), part)?;
    if let Some(f) = f {
        cmd.after(&f)
    }
    Ok(match t.at {
        None => layer::Prepared::picture(plan, t.tex),
        Some(at) => layer::Prepared::part(plan, t.tex, at),
    })
}
/// The titles of a plan that will be drawn soon, laid out and rasterized on another thread: their first frames cost what the others do.
pub fn prewarm(plan: &Plan) {
    plan.visit(&mut |plan, l| {
        if !matches!(l.content, Content::Title) {
            return;
        }
        let (w, h) = (plan.opts.w, plan.opts.h);
        let p = params(&plan.seq, &l.clip);
        let mut st = Style::eval(&p, l.local_t, w, h);
        let of = [w as f32, h as f32, st.reach(), st.least, st.zoom, st.blurs() as u32 as f32, st.pos[0], st.pos[1]];
        if !raster::first_time(hash64(bytemuck::cast_slice(&of), st.spec.key())) {
            return;
        }
        sys::spawn("titles.prewarm", sys::Qos::UserInitiated, move || {
            autorelease(|| {
                let _p = perf::scope("titles.prewarm");
                if st.shrink {
                    optical::shrink(&mut st, w, h)
                }
                let lay = optical::layout(&mut st, Some((w, h)));
                if lay.lines.is_empty() {
                    return;
                }
                if st.stands {
                    still_masks(&st, &lay, &Placed::new(&st, &lay, w, h, None));
                }
                if !st.stands || st.a_in != Anim::None || st.a_out != Anim::None {
                    masks(&st, &lay, w, h);
                }
            })
        });
    });
}
