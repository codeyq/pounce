//! Clips: which are visible, their parts and colours, and how every state looks (6.5).
use super::film::{Film, step_for};
use super::geom::{Geom, Lane, Parts};
use super::gfx::Batch;
use super::health::Health;
use super::links::Links;
use super::prelude::*;
use super::text;
use super::tracks::{Pictures, Wave};
use super::wave::{Piece, Waves};
use pn_model::schemas::ca;

/// What every painting function of a frame reads.
pub struct Cx<'a> {
    pub s: &'a Session,
    pub p: &'a ProjectRef,
    pub seq: &'a SequenceRef,
    pub g: &'a Geom,
    pub links: &'a Links,
    /// Links of the selected clips.
    pub picked: std::rc::Rc<crate::session::Picked>,
    /// Clip that contains the subject without being selected.
    pub owner: Option<Id>,
    /// Clip under the pointer.
    pub hover: Option<Id>,
    /// Clips whose speed lane is shown.
    pub speed: &'a HashSet<Id>,
    /// The clip being edited by an agent.
    pub busy: Option<Id>,
    /// Timelines that are open as tabs.
    pub opened: &'a [Id],
    pub soloed: &'a super::solo::Soloed,
    /// Keyframe rows; some of their keyframes are being dragged.
    pub keys: &'a super::keyrows::KeyRows,
    pub keys_live: bool,
}
impl Cx<'_> {
    pub fn selected(&self, id: Id) -> bool {
        self.s.sel.contains(&Obj::Clip(id))
    }
}
/// A visible clip, at least two device pixels wide.
pub struct Vis {
    pub lane: usize,
    pub c: ClipRef,
    pub r: Rect,
    pub parts: Parts,
    pub look: ClipColors,
    pub selected: bool,
    /// What is wrong with its media, beside being offline.
    pub health: Option<std::rc::Rc<pn_engine::damage::ClipHealth>>,
}
impl Vis {
    /// Its media cannot be had at all.
    pub fn gone(&self, p: &Project) -> bool {
        offline(p, &self.c) || self.health.as_ref().is_some_and(|h| h.state == pn_engine::damage::ClipState::Unreadable)
    }
}
pub fn colors(c: &Clip, k: TrackKind) -> ClipColors {
    match (c.kind, k) {
        (ClipKind::Title, TrackKind::Subtitle) => CLIP_SUBTITLE,
        (ClipKind::Title, _) => CLIP_TITLE,
        (ClipKind::Generator, _) => CLIP_GENERATOR,
        (ClipKind::Adjustment, _) => CLIP_ADJUSTMENT,
        (ClipKind::Compound | ClipKind::Comp, _) => CLIP_COMPOUND,
        (ClipKind::Multicam, _) => CLIP_MULTICAM,
        (ClipKind::Media, TrackKind::Audio) => CLIP_AUDIO,
        (ClipKind::Media, _) => CLIP_VIDEO,
    }
}
pub fn glyph(c: &Clip, k: TrackKind) -> &'static str {
    match (c.kind, k) {
        (ClipKind::Title, TrackKind::Subtitle) => "subtitle",
        (ClipKind::Title, _) => "title",
        (ClipKind::Generator, _) => "generator",
        (ClipKind::Adjustment, _) => "adjustment",
        (ClipKind::Compound, _) => "compound",
        (ClipKind::Multicam, _) => "multicam",
        (ClipKind::Comp, _) => "node_layer",
        (ClipKind::Media, _) => "",
    }
}
pub fn label(l: LabelColor) -> Option<&'static pn_ui::theme::LabelColor> {
    (l != LabelColor::None).then(|| &LABELS[l as usize - 1])
}
fn dim(c: Color, bg: Color) -> Color {
    c.alpha(0.45).over(bg)
}
fn grey(c: Color) -> Color {
    Color::gray(c.lum())
}
/// The file of its media is another one than the one that was imported.
fn replaced(p: &Project, c: &Clip) -> bool {
    c.kind == ClipKind::Media && p.media.get(&c.media).is_some_and(|m| crate::replaced::marked(m))
}
pub fn offline(p: &Project, c: &Clip) -> bool {
    c.kind == ClipKind::Media && p.media.get(&c.media).is_none_or(|m| m.offline)
}
/// Collects the visible clips; runs of clips too narrow to see one by one become blocks.
pub fn collect(cx: &Cx, skip: &dyn Fn(Id) -> bool, faded: &dyn Fn(&Clip) -> bool, health: &mut Health, out: &mut Vec<Vis>, blocks: &mut Vec<(Rect, Color)>) {
    let g = cx.g;
    let engine = &cx.s.app.engine;
    let (t0, t1) = g.ax.visible();
    let thin = 2.0 * g.ax.hair();
    for (li, l) in g.lanes.iter().enumerate() {
        let mut run: Option<(f32, f32, Color)> = None;
        let i0 = l.track.lower_bound(t0);
        for c in l.track.clips[i0..].iter().take_while(|c| c.start < t1) {
            let (x0, x1) = (g.ax.x(c.start), g.ax.x(c.end()));
            if x1 - x0 < thin + 1e-4 {
                let head = tinted(cx, c, &l.track).head;
                let end = x0 + g.ax.hair();
                match &mut run {
                    Some(r) if x0 <= r.1 + 1e-4 && r.2 == head => r.1 = end.max(r.1),
                    _ => {
                        blocks.extend(run.take().map(|r| (rect(r.0, l.r.y, r.1 - r.0, l.r.h), r.2)));
                        run = Some((x0, end, head));
                    }
                }
                continue;
            }
            if skip(c.id) {
                continue;
            }
            let r = rect(x0, l.r.y, x1 - x0 - g.ax.hair(), l.r.h);
            let selected = cx.selected(c.id);
            let mut look = look(cx, l, c);
            if faded(c) {
                let bg = Theme::get(Default::default()).bg_lane;
                let f = |c: Color| c.alpha(0.6).over(bg);
                look = ClipColors { head: f(look.head), body: f(look.body), edge: f(look.edge), ink: look.ink.fade(0.6) };
            }
            let health = if r.w >= 10.0 { health.of(engine, cx.p, c, l.kind) } else { None };
            out.push(Vis { lane: li, c: c.clone(), r, parts: Parts::of(r, cx.speed.contains(&c.id)), look, selected, health });
        }
        blocks.extend(run.take().map(|r| (rect(r.0, l.r.y, r.1 - r.0, l.r.h), r.2)));
    }
}
/// Colours of a clip: those of its kind, with the head of its label where clips are coloured by labels (2.6).
fn tinted(cx: &Cx, c: &Clip, on: &Track) -> ClipColors {
    let k = colors(c, on.kind);
    if cx.s.prefs.clip_roles {
        if let Some(l) = label(pn_model::roles::color(pn_model::roles::of(on, c))) {
            return ClipColors { head: l.head, ..k };
        }
    }
    match label(c.label).filter(|_| cx.s.prefs.clip_labels) {
        Some(l) => ClipColors { head: l.head, ..k },
        None => k,
    }
}
/// Colours of a clip with the states of its track and its own applied.
pub fn look(cx: &Cx, l: &Lane, c: &Clip) -> ClipColors {
    let t = Theme::get(Default::default());
    let mut k = shade(t, tinted(cx, c, &l.track), !c.enabled, l.dim || cx.soloed.silences(l.kind, c.id), false);
    if offline(cx.p, c) {
        k.body = t.bg_stripe;
    }
    shade(t, k, false, false, l.track.locked)
}
/// Colours of a clip that is off, dimmed or locked.
pub(super) fn shade(t: &Theme, mut k: ClipColors, off: bool, dimmed: bool, locked: bool) -> ClipColors {
    if off {
        k = ClipColors { head: dim(grey(k.head), t.bg_lane), body: dim(grey(k.body), t.bg_lane), edge: dim(grey(k.edge), t.bg_lane), ink: grey(k.ink).alpha(0.45) };
    } else if dimmed {
        k = ClipColors { head: dim(k.head, t.bg_lane), body: dim(k.body, t.bg_lane), edge: dim(k.edge, t.bg_lane), ink: k.ink.alpha(0.45) };
    }
    if locked {
        let f = |c: Color| Color { a: c.a, ..veil(1.0).mix(c, 0.6) };
        k = ClipColors { head: f(k.head), body: f(k.body), edge: f(k.edge), ink: k.ink.fade(0.6) };
    }
    k
}
/// Opacity of pictures and waveforms.
fn strength(cx: &Cx, l: &Lane, c: &Clip) -> f32 {
    (if !c.enabled || l.dim || cx.soloed.silences(l.kind, c.id) { 0.45 } else { 1.0 }) * if l.track.locked { 0.6 } else { 1.0 }
}
fn round(r: &Rect) -> f32 {
    if r.w >= 10.0 { R2 } else { 0.0 }
}
/// Bodies with their textures.
pub fn bodies(ui: &mut Ui, cx: &Cx, vis: &[Vis], blocks: &[(Rect, Color)], b: &mut Batch) {
    let t = ui.theme;
    for (r, c) in blocks {
        ui.draw.rect(*r, *c);
    }
    let hair = ui.draw.hair();
    for v in vis {
        let k = round(&v.r);
        let body = if v.parts.strip.h > 0.0 { Radii::bottom(k) } else { Radii::from(k) };
        let full = rect(v.r.x, v.parts.body.y.min(v.parts.speed.y), v.r.w, v.r.b() - v.parts.body.y.min(v.parts.speed.y));
        ui.draw.rrect(full, body, v.look.body);
        if v.r.w < 10.0 {
            continue;
        }
        let shown = v.parts.body.intersect(&cx.g.part(cx.g.lanes[v.lane].kind));
        match v.c.kind {
            _ if v.gone(cx.p) => b.hatch(&ui.draw, shown, v.r.x, t.err.alpha(0.35), 8.0, 1.0),
            ClipKind::Generator => b.dots(&ui.draw, shown, v.r.x, v.look.edge, 4.0, 0.5),
            ClipKind::Adjustment => b.hatch(&ui.draw, shown, v.r.x, v.look.edge, 6.0, hair),
            _ => {}
        }
    }
}
/// Pictures of video clips.
/// The body of this clip shows pictures.
fn pictured(v: &Vis, l: &Lane) -> bool {
    v.c.kind == ClipKind::Media && l.kind == TrackKind::Video && l.display.pictures != Pictures::Off && v.parts.body.h >= 18.0 && v.r.w >= 10.0 && v.c.media != 0
}
/// What a name in the body of a clip without a name strip stands on, and its ink: text over pictures is on a plate (8.1), that of a held clip
/// is as its name strip would be (6.5).
fn plate(t: &Theme, held: bool, pictured: bool, ink: Color) -> (Option<Color>, Color) {
    match (held, pictured) {
        (true, _) => (Some(t.sel_fill), t.text_inv),
        (_, true) => (Some(t.plate), ink),
        _ => (None, ink),
    }
}
pub fn pictures(ui: &mut Ui, cx: &Cx, vis: &[Vis], film: &mut Film) {
    if !ui.draw.enabled || cx.g.ax.ppf < 0.02 {
        return;
    }
    let (px, ppf) = (ui.draw.scale, cx.g.ax.ppf);
    for v in vis {
        let l = &cx.g.lanes[v.lane];
        let body = v.parts.body;
        if !pictured(v, l) {
            continue;
        }
        let Some(aspect) = film.aspect(cx.p, v.c.media) else { continue };
        let tw = (body.h * aspect).max(8.0);
        let frame = cx.p.media.get(&v.c.media).and_then(|m| m.info.video.get(v.c.stream as usize).or(m.info.video.first())).map_or(Time(1), |s| s.rate.frame_dur());
        let speed = v.c.speed_at(v.c.start + v.c.dur / 2).abs().max(0.01);
        let step = if v.c.freeze { 1 } else { step_for(tw as f64 / ppf * cx.g.ax.fd * speed, frame) };
        let view = cx.g.part(l.kind);
        let draw = |ui: &mut Ui, film: &mut Film, x: f32, w: f32, at: Time| {
            if x + w <= view.x || x >= view.r() || w <= 0.0 {
                return;
            }
            let t = v.c.source_time(at.clamp(v.c.start, v.c.end() - Time(1)));
            if let Some(tex) = film.tile(cx.p, (v.c.media, &v.c.input), v.c.stream, t, step, body.h * px) {
                let k = (w / tw).min(1.0);
                let o = ImageOpts { uv: [0.0, 0.0, k, 1.0], tint: pn_ui::theme::strength(strength(cx, l, &v.c)), opaque: true, grey: !v.c.enabled, ..Default::default() };
                ui.draw.image(rect(x, body.y, w, body.h), &tex, &o);
            }
        };
        ui.draw.push_clip_rounded(body, Radii::bottom(R2));
        match l.display.pictures {
            Pictures::Head => draw(ui, film, v.r.x, tw.min(v.r.w), v.c.start),
            Pictures::HeadTail => {
                draw(ui, film, v.r.x, tw.min(v.r.w), v.c.start);
                if v.r.w >= 2.5 * tw {
                    draw(ui, film, v.r.r() - tw, tw, v.c.end() - Time(1));
                }
            }
            _ => {
                let first = ((view.x - v.r.x) / tw).floor().max(0.0) as i64;
                let mut i = first;
                loop {
                    let x = v.r.x + i as f32 * tw;
                    if x >= v.r.r() || x >= view.r() {
                        break;
                    }
                    let at = v.c.start + Time((i as f64 * tw as f64 / ppf * cx.g.ax.fd) as i64);
                    draw(ui, film, x, tw.min(v.r.r() - x), at);
                    if i > 0 {
                        let h = ui.draw.hair();
                        ui.draw.rect(rect(ui.draw.snap(x), body.y, h, body.h), veil(0.4));
                    }
                    i += 1;
                }
            }
        }
        ui.draw.pop_clip();
    }
}
/// Waveforms of audio clips.
pub fn waves(ui: &mut Ui, cx: &Cx, vis: &[Vis], w: &mut Waves, b: &mut Batch) {
    if !ui.draw.enabled || cx.g.ax.ppf < 0.02 {
        return;
    }
    let t = ui.theme;
    let px = ui.draw.scale as f64;
    let ax = &cx.g.ax;
    let mut pieces: Vec<Piece> = vec![];
    for v in vis {
        let l = &cx.g.lanes[v.lane];
        if v.c.kind != ClipKind::Media || l.kind != TrackKind::Audio || l.display.wave == Wave::Off || v.parts.body.h < 8.0 || v.r.w < 2.0 {
            continue;
        }
        let Some(m) = cx.p.media.get(&v.c.media).filter(|m| !m.offline && m.info.has_audio()) else { continue };
        let Some((asset, channels, rate, _)) = w.sound(m, v.c.stream) else { continue };
        let view = cx.g.part(l.kind);
        let mut body = v.parts.body;
        if l.display.wave == Wave::Small {
            body = rect(body.x, body.b() - body.h * 0.5, body.w, body.h * 0.5);
        }
        let halves = if channels > 1 && l.r.h >= 56.0 && matches!(v.c.channel_mode, 0) { 2 } else { 1 };
        let x0 = v.r.x.max(view.x);
        let x1 = v.r.r().min(view.r());
        if x1 <= x0 {
            continue;
        }
        let ink = v.look.ink;
        let over = t.meter_clip.alpha(ink.a);
        for s in segments(&v.c, v.r.x as f64, ax) {
            // visible part of the segment in device pixels
            let (sx0, sx1) = ((s.x0.max(x0 as f64) * px).round(), (s.x1.min(x1 as f64) * px).round());
            if sx1 <= sx0 {
                continue;
            }
            let at = s.src + (sx0 / px - s.x0) * s.per_pt;
            let (s0, spp) = (at * rate as f64, s.per_pt * rate as f64 / px);
            for h in 0..halves {
                let hh = body.h / halves as f32;
                let r = rect((sx0 / px) as f32, body.y + h as f32 * hh, ((sx1 - sx0) / px) as f32, hh);
                let ch = match v.c.channel_mode {
                    2 => 1.min(channels - 1),
                    n if n >= 4 => (n as u32 - 4).min(channels - 1),
                    _ => (h as u32).min(channels - 1),
                };
                if l.display.wave == Wave::Spectrum {
                    if let Some(a) = w.asset(asset) {
                        // (both channels as one where there is one lane for them)
                        let of = if halves == 1 && v.c.channel_mode == 0 { 0 } else { ch + 1 };
                        w.spectra.draw(ui, r, (asset, of), &a, s0, spp, strength(cx, l, &v.c));
                    }
                    continue;
                }
                pieces.clear();
                w.pieces(asset, ch, s0, spp, sx1 - sx0, &mut pieces);
                for (g0, g1, gx0, gx1) in gains(&v.c, v.r.x, r, ax) {
                    let gr = rect(gx0, r.y, gx1 - gx0, r.h);
                    for p in &pieces {
                        // the gain piece cuts the peak piece: shift its origin
                        let off = ((gx0 - r.x) as f64 * px).round();
                        let q = Piece { px: ((p.px.0 - off).max(0.0), p.px.1 - off), bin: p.bin + (off - p.px.0).max(0.0) * p.step, ..*p };
                        if q.px.1 > q.px.0 && q.px.0 < gr.w as f64 * px {
                            b.wave(&ui.draw, gr, &q, (g0, g1), ink, over, l.display.mirrored);
                        }
                    }
                }
            }
        }
        if halves == 2 {
            let h = ui.draw.hair();
            let y = ui.draw.snap(body.y + body.h * 0.5);
            ui.draw.rect(rect(x0, y, x1 - x0, h), veil(0.4));
        }
        if let Some(p) = w.progress(asset) {
            ui.draw.rect(rect(x0, v.r.b() - 2.0, (x1 - x0) * p, 2.0), t.accent);
        }
    }
}
struct Segment {
    x0: f64,
    x1: f64,
    /// Media time at x0, seconds, and seconds per point (negative: backwards).
    src: f64,
    per_pt: f64,
}
/// Stretches of constant speed of a clip whose left edge lies at `left`, in points.
fn segments(c: &Clip, left: f64, ax: &super::geom::TimeAxis) -> Vec<Segment> {
    let x = |t: Time| left + ax.frames(t - c.start) * ax.ppf;
    let per = ax.fd / FLICKS as f64 / ax.ppf;
    if c.freeze {
        return vec![];
    }
    if c.remap.len() < 2 {
        let (lo, hi) = c.source_range();
        let k = c.speed.abs() * per;
        return vec![if c.reverse { Segment { x0: left, x1: x(c.end()), src: hi.secs(), per_pt: -k } } else { Segment { x0: left, x1: x(c.end()), src: lo.secs(), per_pt: k } }];
    }
    let mut cuts: Vec<Time> = vec![c.start, c.end()];
    for w in c.remap.windows(2) {
        let n = if w[0].interp == Interp::Bezier { 12 } else { 1 };
        cuts.extend((0..=n).map(|i| w[0].t + Time(mul_div((w[1].t - w[0].t).0, i, n)) - c.key_origin + c.start));
    }
    cuts.sort();
    cuts.dedup();
    cuts.retain(|t| *t >= c.start && *t <= c.end());
    cuts.windows(2)
        .filter_map(|w| {
            let (a, b) = (c.source_time(w[0]), c.source_time(w[1] - Time(1)));
            let (x0, x1) = (x(w[0]), x(w[1]));
            (x1 > x0 && a != b).then(|| Segment { x0, x1, src: a.secs(), per_pt: (b - a).secs() / (x1 - x0) })
        })
        .collect()
}
/// Pieces of linear gain across a rect: (gain, gain, x, x).
fn gains(c: &Clip, left: f32, r: Rect, ax: &super::geom::TimeAxis) -> Vec<(f32, f32, f32, f32)> {
    let s = schemas::clip_audio();
    let lin = |db: f32| if db <= -99.0 { 0.0 } else { 10f32.powf(db / 20.0) };
    if !c.audio.animated("volume") {
        let g = lin(c.audio.f(s, ca::VOLUME, Time::ZERO));
        return vec![(g, g, r.x, r.r())];
    }
    let at = |x: f32| lin(c.audio.f(s, ca::VOLUME, c.key_origin + Time(((x - left) as f64 / ax.ppf * ax.fd) as i64)));
    let n = (r.w / 16.0).ceil().max(1.0) as usize;
    let px = ax.px;
    let x = |i: usize| ((r.x + r.w * i as f32 / n as f32) * px).round() / px;
    (0..n).map(|i| (at(x(i)), at(x(i + 1)), x(i), x(i + 1))).filter(|g| g.3 > g.2).collect()
}
/// Name strips, names, badges, edges and label stripes.
pub fn strips(ui: &mut Ui, cx: &Cx, vis: &[Vis]) {
    if !ui.draw.enabled {
        return;
    }
    let t = ui.theme;
    let hair = ui.draw.hair();
    // where transitions lie on the lanes that have no strip for names
    let mut ties: (usize, Vec<Rect>) = (usize::MAX, vec![]);
    for v in vis {
        let l = &cx.g.lanes[v.lane];
        let held = v.selected && cx.s.held;
        let k = round(&v.r);
        let strip = v.parts.strip;
        if strip.h > 0.0 {
            ui.draw.rrect(strip, Radii::top(k), if held { t.sel_fill } else { v.look.head });
        }
        // top highlight
        if !held {
            ui.draw.rect(rect(v.r.x + k, v.r.y, v.r.w - 2.0 * k, hair), v.look.edge);
            if v.c.is_nested() && v.r.w >= 10.0 && cx.opened.contains(&v.c.sequence) {
                // open in another tab
                ui.draw.dashed(vec2(v.r.x + k, v.r.y + 0.5), vec2(v.r.r() - k, v.r.y + 0.5), 1.0, t.text_1, 2.0, 2.0, 0.0);
            }
            if v.c.kind == ClipKind::Compound && v.r.w >= 10.0 {
                ui.draw.rect(rect(v.r.x + k, v.r.y + 2.0, v.r.w - 2.0 * k, hair), v.look.edge);
            }
        }
        if v.r.w < 10.0 {
            continue;
        }
        if let Some(c) = label(v.c.label) {
            ui.draw.rrect(rect(v.r.x, v.r.y, 3.0, v.r.h), Radii::left(k), c.chip(t));
        }
        if v.r.w < 24.0 {
            continue;
        }
        let view = cx.g.part(l.kind);
        let (x0, x1) = (v.r.x.max(view.x), v.r.r().min(view.r()));
        let line = if strip.h > 0.0 { strip } else { v.r };
        let bare = strip.h <= 0.0;
        let ink = if held && !bare {
            t.text_inv
        } else if !v.c.enabled {
            t.text_3
        } else {
            t.text_1
        };
        let (mut x, mut x1) = (x0 + 6.0, x1);
        // without a strip it stands in what transitions and the ears of fades leave free
        if bare {
            if ties.0 != v.lane {
                let mut list = vec![];
                super::trans::visible(cx.p, cx.g, l, &mut list);
                ties = (v.lane, list.iter().map(|x| x.rect(cx.g, l)).collect());
            }
            let mut taken: Vec<(f32, f32)> = ties.1.iter().filter(|r| r.r() > v.r.x && r.x < v.r.r()).map(|r| (r.x - TIE_ROOM, r.r() + TIE_ROOM)).collect();
            let span = (x0 + 4.0, x1 - 4.0);
            let mut free = None;
            if l.kind != TrackKind::Subtitle && super::lines::pulls(v.r, v.parts.body) {
                let ear = |out| super::lines::ear(cx.g, &v.c, v.parts.body, out);
                let ears = [false, true].map(|out| (ear(out).x - EAR_ROOM, ear(out).r() + EAR_ROOM));
                // those that come with the pointer have their place where there is enough of it: no name moves away from the hand
                let mut all = [&taken[..], &ears].concat();
                free = widest(span, &mut all).filter(|f| f.1 - f.0 >= AMPLE || super::ghost::invites(cx, v));
                taken.extend([(v.c.fade_in, ears[0]), (v.c.fade_out, ears[1])].into_iter().filter(|e| e.0 > Time::ZERO).map(|e| e.1));
                if free.is_none() && super::ghost::invites(cx, v) {
                    continue;
                }
            }
            let Some(free) = free.or_else(|| widest(span, &mut taken)).filter(|f| f.1 - f.0 >= ICON) else { continue };
            if free.0 > x0 + 4.0 {
                x = free.0 + 2.0;
            }
            x1 = free.1 + 4.0;
        }
        let (x0, x1) = (x - 6.0, x1);
        let g = glyph(&v.c, l.kind);
        if offline(cx.p, &v.c) || v.health.is_some() {
            let name = if offline(cx.p, &v.c) { "offline" } else { "warning" };
            if bare && pictured(v, l) {
                ui.draw.rrect(rect(x - 4.0, line.cy() - 8.0, 16.0, 16.0), R2, t.plate);
            }
            ui.draw.icon(rect(x - 2.0, line.cy() - 6.0, 12.0, 12.0), name, 12.0, if held && !bare { t.text_inv } else { t.err });
            x += 14.0;
        } else if !g.is_empty() {
            ui.draw.icon(rect(x - 2.0, line.cy() - 6.0, 12.0, 12.0), g, 12.0, ink);
            x += 14.0;
        }
        // one flag wherever it fits, more where name and badges keep their room
        let (flags, free) = (cx.p.flags_seen(&v.c), x1 - 4.0 - x);
        if !flags.is_empty() && free >= 9.0 {
            let room = (((free - 62.0) / 7.0).max(0.0) as usize).clamp(1, flags.len());
            let ground = if strip.h > 0.0 && held { t.sel_fill } else if strip.h > 0.0 { v.look.head } else { v.look.body };
            x += super::flag::draw(ui, x, line.cy(), &flags[..room], ground, ink) + 2.0;
        }
        let f = T10.weight(500);
        let right = if strip.h > 0.0 { badges(ui, cx, v, l, x, x1 - 4.0, held) } else { x1 - 4.0 };
        let max = right - 4.0 - x;
        if max < ICON {
            continue;
        }
        let (name, long) = written(cx, l, &v.c);
        let name = &*name;
        // (how long it is gives way to the name, as badges do)
        let mut right = right;
        if let Some(d) = long.filter(|_| strip.h > 0.0) {
            let w = ui.draw.text.width(&d, N10).ceil();
            if max - w - 6.0 >= 40.0 {
                right -= w + 6.0;
                let base = ui.draw.baseline(line.cy(), N10);
                ui.draw.text(right + 2.0, base, &d, N10, ink);
            }
        }
        let max = right - 4.0 - x;
        let base = ui.draw.baseline(line.cy(), f);
        let w = text::width(ui, name, f, max);
        let x = if strip.h > 0.0 { x } else { x.max(x0 + ((x1 - x0) - w) * 0.5).min(x + (max - w).max(0.0)) };
        let (under, ink) = if bare { plate(t, held, pictured(v, l) && cx.g.ax.ppf >= 0.02, ink) } else { (None, ink) };
        if let Some(c) = under {
            let w = text::width(ui, name, f, max);
            if w > 0.0 {
                ui.draw.rrect(rect(x - 4.0, line.cy() - 8.0, w + 8.0, 16.0), R2, c);
            }
        }
        let w = text::name(ui, x, base, name, f, ink, max);
        if !v.c.enabled && w > 0.0 {
            ui.draw.rect(rect(x, ui.draw.snap(line.cy()), w, hair), ink);
        }
    }
}
/// What stands on a clip: its name, that of its file, or nothing; and how long it is where that is shown, in place of a name that is not.
fn written<'a>(cx: &Cx, l: &Lane, c: &'a Clip) -> (std::borrow::Cow<'a, str>, Option<String>) {
    use std::borrow::Cow;
    if l.kind == TrackKind::Subtitle {
        return (Cow::Borrowed(c.gen_params.text("text")), None);
    }
    let p = &cx.s.prefs;
    let name = match p.clip_names {
        0 => Cow::Borrowed(crate::objects::clip_name(c)),
        1 => cx.p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media).map_or(Cow::Borrowed(crate::objects::clip_name(c)), |m| Cow::Owned(pn_base::file_name(&m.path).to_string())),
        _ => Cow::Borrowed(""),
    };
    if !p.clip_durations {
        return (name, None);
    }
    let t = super::drag::dur_text(cx.seq, c.dur);
    // "04:12", "03:20:05": hours and minutes where there are some
    let t = t.strip_prefix("00:").map_or(&*t, |t| t.strip_prefix("00:").unwrap_or(t)).to_string();
    if name.is_empty() { (Cow::Owned(t), None) } else { (name, Some(t)) }
}
/// From a name to a transition beside it: the side of its plate (4) and a little more.
const TIE_ROOM: f32 = 6.0;
/// From a name to the ear of a fade.
const EAR_ROOM: f32 = 4.0;
/// Room in which a name is no worse off for ears that are not drawn yet.
const AMPLE: f32 = 72.0;
/// Width of the icon of a clip: where less is free nothing is written.
const ICON: f32 = 12.0;
/// The widest part of a span that is not taken; of two that are as wide the first.
fn widest(span: (f32, f32), taken: &mut [(f32, f32)]) -> Option<(f32, f32)> {
    taken.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut from, mut best) = (span.0, None::<(f32, f32)>);
    for t in taken.iter().chain([&(span.1, span.1)]) {
        let to = t.0.min(span.1);
        if to > from && best.is_none_or(|b| to - from > b.1 - b.0) {
            best = Some((from, to));
        }
        from = from.max(t.1);
    }
    best
}
/// Badges from the right end of the strip in their priority (6.5); returns the left end of what was drawn.
fn badges(ui: &mut Ui, cx: &Cx, v: &Vis, l: &Lane, name_x: f32, right: f32, held: bool) -> f32 {
    enum B {
        Text(String, bool),
        Icon(&'static str, Color),
        /// Opens the keyframe rows; they are open.
        Keys(bool),
    }
    let t = ui.theme;
    let c = &v.c;
    let ink = if held { t.text_inv } else { t.text_1.alpha(0.8) };
    let mut list: Vec<B> = vec![];
    let off = cx.links.offset(c, l.kind, cx.seq.rate);
    if off != 0 {
        list.push(B::Text(format!("{}{}", if off > 0 { "+" } else { "−" }, off.abs()), true));
    }
    if cx.s.win.covers.marks.contains_key(&c.id) {
        list.push(B::Icon("warning", if held { t.text_inv } else { t.warn }));
    }
    if cx.soloed.has(c.id) {
        list.push(B::Icon("solo", if held { t.text_inv } else { t.accent }));
    }
    if cx.busy == Some(c.id) {
        list.push(B::Icon("agent", t.info));
    }
    let nodes_off = c.grade.as_ref().is_some_and(|g| g.is_off());
    let fx_off = !c.fx.is_empty() && c.fx.iter().chain(&c.afx).all(|e| !e.enabled);
    if nodes_off || fx_off {
        list.push(B::Icon("bypass", ink));
    }
    if c.freeze {
        list.push(B::Icon("freeze_frame", ink));
    } else if c.remap.len() > 1 {
        list.push(B::Icon("speed", ink));
    } else if c.speed != 1.0 || c.reverse {
        let p = (c.speed * 1000.0).round() / 10.0;
        let p = if p.fract() == 0.0 { format!("{p:.0}") } else { num!("{p:.1}") };
        list.push(B::Text(format!("{}{p}%", if c.reverse { "−" } else { "" }), false));
    }
    if c.kind == ClipKind::Multicam {
        list.push(B::Text((c.angle + 1).to_string(), false));
    }
    if let Some(open) = cx.keys.badge(c, l.id) {
        list.push(B::Keys(open));
    }
    if !c.fx.is_empty() || !c.afx.is_empty() {
        list.push(B::Icon("fx", ink));
    }
    if c.grade.as_ref().is_some_and(|g| !g.nodes.is_empty()) {
        list.push(B::Icon("wheel", ink));
    }
    if c.stabilization.is_some() {
        list.push(B::Icon("stabilize", ink));
    }
    // one that is missing is marked: the recording is shown
    if let Some(m) = cx.p.media.get(&c.media).filter(|m| cx.s.toggles.proxy && (m.proxy_gone || !m.proxy().is_empty())) {
        list.push(B::Icon("proxy", if m.proxy_gone { t.warn } else { ink }));
    }
    if replaced(cx.p, c) {
        list.push(B::Icon("warning", ink));
    }
    if c.markers.iter().any(|m| !m.note.is_empty() && m.note != "beat") {
        list.push(B::Icon("comment", ink));
    }
    if cx.links.twin(c, l.kind) {
        list.push(B::Icon("unlink", ink));
    }
    let mut x = right;
    let cy = v.parts.strip.cy();
    for b in list {
        let w = match &b {
            B::Text(s, e) => ui.draw.text.width(s, if *e { N10 } else { T10.weight(500) }).ceil() + if *e { 6.0 } else { 0.0 },
            B::Icon(..) | B::Keys(_) => 10.0,
        };
        if x - w - 4.0 - name_x < 40.0 {
            break;
        }
        x -= w;
        match b {
            B::Text(s, true) => {
                ui.draw.rrect(rect(x, cy - 6.0, w, 12.0), R2, t.err_wash);
                ui.draw.text_in(rect(x, cy - 7.0, w, 14.0), &s, N10, t.err, Align::Center);
            }
            B::Text(s, false) => {
                ui.draw.text_in(rect(x, cy - 7.0, w, 14.0), &s, T10.weight(500), ink, Align::Left);
            }
            B::Icon(n, c) => ui.draw.icon(rect(x, cy - 5.0, 10.0, 10.0), n, 10.0, c),
            B::Keys(open) => {
                let hit = super::badge::area(x, v.parts.strip, v.r);
                let lit = hit.contains(ui.input.mouse) && cx.hover == Some(v.c.id);
                let (icon, ink, wash) = super::badge::look(t, if held { t.sel_fill } else { v.look.head }, open, held, lit);
                if let Some(w) = wash {
                    ui.draw.rrect(rect(x - 3.0, cy - 8.0, 16.0, 16.0), R3, w);
                }
                ui.draw.icon(rect(x, cy - 5.0, 10.0, 10.0), icon, 10.0, ink);
                cx.keys.badges.borrow_mut().push((v.c.id, hit.intersect(&cx.g.part(l.kind))));
            }
        }
        x -= 4.0;
    }
    x + 4.0
}
/// Selection, hover and partner outlines, over everything else of the clips.
pub fn outlines(ui: &mut Ui, cx: &Cx, vis: &[Vis], b: &mut Batch) {
    if !ui.draw.enabled {
        return;
    }
    let t = ui.theme;
    let hair = ui.draw.hair();
    let linked = super::drag::linked(ui, cx.s);
    // (what the effect that is chosen in the browser is for)
    let meant: Vec<Obj> = cx.s.chosen_for().cloned().collect();
    for v in vis {
        let k = round(&v.r);
        let l = &cx.g.lanes[v.lane];
        if !v.c.enabled && v.r.w >= 10.0 {
            b.hatch(&ui.draw, v.r.intersect(&cx.g.part(l.kind)), v.r.x, v.look.edge.alpha(0.6), 10.0, hair);
        }
        if v.selected {
            let body = rect(v.r.x, v.parts.strip.b().max(v.r.y), v.r.w, v.r.b() - v.parts.strip.b().max(v.r.y));
            // what only follows the playhead is outlined thinly: keys that take away leave it alone (G-04)
            let follows = cx.s.clip_follows();
            ui.draw.rrect(body, Radii::bottom(k), t.lift(if follows { 0.04 } else { 0.08 }));
            let (w, c) = if follows { (hair, t.sel_edge.alpha(0.7)) } else { (1.5, t.sel_edge) };
            ui.draw.stroke(v.r, k, w, c);
        } else if v.c.link != 0 && cx.picked.links.contains(&v.c.link) {
            if linked {
                ui.draw.stroke(v.r, k, if cx.s.clip_follows() { hair } else { 1.5 }, t.sel_edge);
            } else {
                ui.draw.dashed_rect(v.r, hair, t.sel_edge, 4.0, 3.0, 0.0);
            }
        } else if cx.owner == Some(v.c.id) || meant.contains(&Obj::Clip(v.c.id)) {
            ui.draw.stroke(v.r, k, hair, t.sel_edge);
        }
        if cx.hover == Some(v.c.id) && v.r.w >= 10.0 {
            let d = if v.selected { 1.5 } else { 0.0 };
            ui.draw.stroke(v.r.inset(d), (k - d).max(0.0), hair, t.sel_edge.alpha(0.5));
        }
    }
}
/// Lines where the same media simply goes on (6.6).
pub fn through_edits(ui: &mut Ui, cx: &Cx, vis: &[Vis]) {
    if !ui.draw.enabled {
        return;
    }
    let t = ui.theme;
    for w in vis.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        if a.lane != b.lane || a.c.end() != b.c.start || a.r.w < 10.0 || b.r.w < 10.0 || !continuous(&a.c, &b.c) {
            continue;
        }
        let x = ui.draw.snap(b.r.x);
        let (y0, y1) = (b.parts.body.y, b.parts.body.b());
        let h = ui.draw.hair();
        ui.draw.dashed(vec2(x, y0), vec2(x, y1), h, t.text_3, 3.0, 3.0, 0.0);
        let m = (y0 + y1) * 0.5;
        ui.draw.triangle(vec2(x - 5.0, m - 2.0), vec2(x - 1.0, m), vec2(x - 5.0, m + 2.0), t.text_3);
        ui.draw.triangle(vec2(x + 5.0, m - 2.0), vec2(x + 1.0, m), vec2(x + 5.0, m + 2.0), t.text_3);
        let _ = cx;
    }
}
/// Split edits (6.6): how far a clip reaches over the edge of what it is linked to.
pub fn split_edits(ui: &mut Ui, cx: &Cx, vis: &[Vis]) {
    if !ui.draw.enabled {
        return;
    }
    let t = ui.theme;
    for v in vis.iter().filter(|v| v.r.w >= 10.0 && v.parts.body.h >= 10.0) {
        let l = &cx.g.lanes[v.lane];
        for (behind, part) in cx.links.split(&v.c, l.kind, cx.seq.rate).into_iter().enumerate() {
            let Some((a, b)) = part else { continue };
            let (x0, x1) = (ui.draw.snap(cx.g.ax.x(a)).max(v.r.x), ui.draw.snap(cx.g.ax.x(b)).min(v.r.r()));
            if x1 - x0 < 3.0 {
                continue;
            }
            // where its partner begins or ends, and from there to its own edge
            let x = if behind == 1 { x0 } else { x1 - 1.0 };
            let (top, low) = (v.parts.body.y + 1.0, ui.draw.snap(v.parts.body.b() - 5.0));
            ui.draw.push_clip(v.r.intersect(&cx.g.part(l.kind)));
            for (r, c) in [(rect(x0, low - 1.0, x1 - x0, 3.0), t.bg_app.alpha(0.6)), (rect(x - 1.0, top, 3.0, low - top), t.bg_app.alpha(0.6)), (rect(x0, low, x1 - x0, 1.0), t.text_1)] {
                ui.draw.rect(r, c);
            }
            ui.draw.dashed(vec2(x + 0.5, top), vec2(x + 0.5, low), 1.0, t.text_1, 3.0, 2.0, 0.0);
            ui.draw.pop_clip();
        }
    }
}
/// The right clip shows what the left one would show next: the two can be joined, where they are set alike.
pub fn continuous(a: &Clip, b: &Clip) -> bool {
    pn_model::edit::goes_on(a, b)
}
/// Lane under the name strip: stretches of constant speed and their boundaries (6.5).
/// `lit`: the boundary under the pointer or in the hand.
pub fn speed_lanes(ui: &mut Ui, cx: &Cx, vis: &[Vis], b: &mut Batch, lit: Option<(Id, usize)>) {
    let t = ui.theme;
    let hair = ui.draw.hair();
    for v in vis {
        let r = v.parts.speed;
        if r.h <= 0.0 || v.r.w < 24.0 {
            continue;
        }
        let part = cx.g.part(cx.g.lanes[v.lane].kind);
        ui.draw.push_clip(part);
        ui.draw.rect(r, t.bg_scope.alpha(0.5));
        let mut x0 = r.x;
        for (n, x, k) in super::hit::speed_marks(cx, &v.c) {
            let seg = rect(x0, r.y, (x - x0).max(0.0), r.h);
            if k < 0.0 {
                b.chevrons(&ui.draw, seg.intersect(&part), x0, v.look.edge, 8.0);
            }
            let label = format!("{:.0} %", k * 100.0);
            let c = if k.abs() < 0.999 { t.info } else if k.abs() > 1.001 { t.warn } else { t.text_2 };
            let shown = seg.intersect(&part);
            if shown.w >= ui.draw.text.width(&label, N10) + 8.0 {
                ui.draw.text_in(shown, &label, N10, c, Align::Center);
            }
            let over = lit == Some((v.c.id, n));
            ui.draw.rect(rect(x - 3.0, r.y, 3.0, r.h), if over { t.text_1 } else { t.text_2 });
            x0 = x;
        }
        ui.draw.rect(rect(r.x, r.b() - hair, r.w, hair), veil(0.4));
        ui.draw.pop_clip();
    }
}
/// The markers of a clip that are drawn and can be taken, in order of time: none that is off; of the beats of a song those that stand 16 pt and more apart,
/// else the bars, else none (6.7: they are what an edit lands on).
pub fn marks<'a>(ax: &super::geom::TimeAxis, c: &'a Clip) -> Vec<&'a Marker> {
    let there = |t: Time| t >= c.start && t < c.end();
    let mut v: Vec<&Marker> = c.markers.iter().filter(|m| !m.off && there(pn_model::edit::at(c, m))).collect();
    v.sort_by_key(|m| m.t);
    let apart = Time((super::snap::APART * ax.fd / ax.ppf) as i64);
    let is = |m: &Marker| m.note == "beat";
    let bar = |m: &Marker| !m.name.is_empty();
    let crowd = |m: &&&Marker| is(m) && {
        let i = v.partition_point(|n| n.t <= m.t - apart);
        v[i..].iter().take_while(|n| n.t < m.t + apart).any(|n| n.id != m.id && is(n) && (bar(n) || !bar(m)))
    };
    v.iter().filter(|m| !crowd(m)).copied().collect()
}
/// How high the foot of a warp marker is.
pub const WARP: f32 = 9.0;
/// Warp markers of clips of sound: a line through the clip, its foot at the bottom, where it is taken.
pub fn warps(ui: &mut Ui, cx: &Cx, vis: &[Vis]) {
    let t = ui.theme;
    let hair = ui.draw.hair();
    for v in vis.iter().filter(|v| v.c.remap.len() > 2 && v.r.w >= 10.0 && v.parts.body.h >= 14.0) {
        let l = &cx.g.lanes[v.lane];
        if l.kind != TrackKind::Audio {
            continue;
        }
        ui.draw.push_clip(v.r.intersect(&cx.g.part(l.kind)));
        for (at, _) in pn_model::edit::warp::markers(&v.c) {
            let x = ui.draw.snap(cx.g.ax.x(at));
            let b = v.parts.body;
            ui.draw.rect(rect(x - hair * 0.5, b.y, hair, b.h), t.accent.alpha(0.7));
            let pts: Vec<Vec2> = [(-4.0, 0.0), (4.0, 0.0), (0.0, -WARP)].iter().map(|p| vec2(x + p.0, b.b() + p.1)).collect();
            ui.draw.poly(&pts, t.accent, Some((hair, t.bg_app)));
        }
        ui.draw.pop_clip();
    }
}
/// Houses hanging from the top of the body; at the beats of a song a line through it, stronger at the bars.
pub fn markers(ui: &mut Ui, cx: &Cx, vis: &[Vis]) {
    let t = ui.theme;
    let hair = ui.draw.hair();
    for v in vis.iter().filter(|v| !v.c.markers.is_empty() && v.r.w >= 10.0) {
        let part = cx.g.part(cx.g.lanes[v.lane].kind);
        ui.draw.push_clip(v.r.intersect(&part));
        for m in marks(&cx.g.ax, &v.c) {
            let x = ui.draw.snap(cx.g.ax.xf(cx.g.ax.frames(v.c.start + m.t - v.c.key_origin)));
            let y = v.parts.body.y;
            if m.note == "beat" {
                let line = if m.name.is_empty() { 0.16 } else { 0.4 };
                ui.draw.rect(rect(x - hair * 0.5, y, hair, v.parts.body.h), t.text_1.alpha(line));
            }
            let c = label(m.color).map_or(t.text_3, |l| l.chip(t));
            let selected = cx.s.sel.contains(&Obj::Marker(m.id));
            // how long it is
            if m.dur.0 > 0 && !m.off {
                let end = cx.g.ax.xf(cx.g.ax.frames(v.c.start + m.t + m.dur - v.c.key_origin));
                ui.draw.rect(rect(x, y, (end - x).max(0.0), 2.0), c.alpha(0.7));
            }
            let pts: Vec<Vec2> = [(-4.0, 0.0), (4.0, 0.0), (4.0, 5.0), (0.0, 9.0), (-4.0, 5.0)].iter().map(|p| vec2(x + p.0, y + p.1)).collect();
            let edge = if selected { (1.5, t.sel_edge) } else { (hair, t.bg_app) };
            // hidden: an outline
            ui.draw.poly(&pts, if m.off { t.bg_app.alpha(0.4) } else { c }, Some(if m.off && !selected { (1.0, c) } else { edge }));
        }
        ui.draw.pop_clip();
    }
}
/// Automation nodes: every visible clip is an object of the tree.
pub fn nodes(ui: &mut Ui, cx: &Cx, vis: &[Vis], id: pn_ui::prelude::Id) {
    // the texts are the most expensive part of the timeline, and usually nobody reads them
    if !ui.recording() {
        return;
    }
    for v in vis {
        let l = &cx.g.lanes[v.lane];
        let part = cx.g.part(l.kind);
        for m in &v.c.markers {
            let x = cx.g.ax.x(pn_model::edit::at(&v.c, m));
            let r = rect(x - 6.0, v.parts.body.y - 1.0, 12.0, 12.0);
            if r.overlaps(&part) && v.r.w >= 10.0 {
                let name = super::snap::marker_name(cx.seq, m);
                ui.node(id.child(("marker", m.id)), ("marker", m.id), r, Role::Key, &name, |n| {
                    n.flag(Flags::SELECTED, cx.s.sel.contains(&Obj::Marker(m.id)));
                    n.addr = format!("marker:{}", m.id);
                    n.min_hit = 12.0;
                });
            }
        }
        if l.kind == TrackKind::Audio {
            for (k, (at, _)) in pn_model::edit::warp::markers(&v.c).into_iter().enumerate() {
                let r = rect(cx.g.ax.x(at) - 5.0, v.parts.body.b() - WARP, 10.0, WARP);
                if r.overlaps(&part) && v.r.w >= 10.0 {
                    let key = format!("warp.{}.{k}", v.c.id);
                    ui.node(id.child(&key), &key, r, Role::Key, tr("produce.warp").text, |n| n.min_hit = 9.0);
                }
            }
        }
        let base = cx.g.ax.base(cx.seq);
        let f = |t: Time| base.timecode(cx.seq.rate.to_frame_round(t));
        let mut states: Vec<&str> = vec![];
        for (on, s) in [(!v.c.enabled, "tl.is_disabled"), (offline(cx.p, &v.c), "tl.is_offline"), (replaced(cx.p, &v.c), "tl.is_replaced"), (cx.s.win.covers.marks.contains_key(&v.c.id), "tl.is_still_seen"), (v.health.as_ref().is_some_and(|h| h.state != pn_engine::damage::ClipState::Behind), "tl.is_damaged"), (v.health.as_ref().is_some_and(|h| h.state == pn_engine::damage::ClipState::Behind), "tl.is_behind"), (l.track.locked, "tl.is_locked"), (l.dim || cx.soloed.silences(l.kind, v.c.id), "tl.is_silenced"), (cx.soloed.has(v.c.id), "tl.is_soloed"), (v.selected && cx.s.held, "tl.is_held"), (v.selected && cx.s.clip_follows(), "tl.is_following")] {
            if on {
                states.push(tr(s).text)
            }
        }
        let val = format!("{} {} – {}{}{}", l.label(), f(v.c.start), f(v.c.end()), if states.is_empty() { "" } else { ", " }, states.join(", "));
        let shown = v.r.intersect(&cx.g.part(l.kind));
        ui.node(id.child(v.c.id), ("clip", v.c.id), shown, Role::GridItem, crate::objects::clip_name(&v.c), |n| {
            n.value(val).flag(Flags::SELECTED, v.selected).flag(Flags::OFF, !v.c.enabled);
            n.addr = format!("clip:{}", v.c.id);
            n.min_hit = 1.0;
            // where a click means the clip and none of its handles
            let strip = v.parts.strip.intersect(&shown);
            if strip.h >= 6.0 && strip.w >= 24.0 {
                n.visible = strip;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::widest;
    #[test]
    fn the_widest_free_part() {
        for (taken, want) in [
            (vec![], Some((0.0, 100.0))),
            (vec![(-5.0, 20.0)], Some((20.0, 100.0))),
            (vec![(80.0, 120.0), (-5.0, 10.0)], Some((10.0, 80.0))),
            (vec![(40.0, 50.0)], Some((50.0, 100.0))),
            (vec![(45.0, 55.0)], Some((0.0, 45.0))),
            (vec![(10.0, 60.0), (40.0, 95.0)], Some((0.0, 10.0))),
            (vec![(-5.0, 60.0), (40.0, 200.0)], None),
        ] {
            assert_eq!(widest((0.0, 100.0), &mut taken.clone()), want, "{taken:?}");
        }
    }
}
