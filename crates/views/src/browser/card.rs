//! Pictures and cards of the browser (C-22): posters through the display pipeline, skimming, sound, badges.
use super::catalog::{Catalog, codec_of, unsure};
use crate::session::Session;
use pn_base::*;
use pn_engine::looks::short_space;
use pn_engine::thumbs::Prio;
use pn_gpu::Tex;
use pn_model::{LabelColor, *};
use pn_ui::prelude::*;
use std::sync::Arc;

type WidgetId = pn_ui::prelude::Id;

/// Card widths S, M, L.
pub const SIZES: [f32; 3] = [112.0, 160.0, 224.0];
pub fn footer_h(w: f32) -> f32 {
    if w < 136.0 { 20.0 } else { 34.0 }
}
/// Height in device pixels, from a short list so that resizing does not remake every picture.
pub fn px(ui: &Ui, h: f32) -> u32 {
    let want = (h * ui.draw.scale).ceil() as u32;
    [54, 72, 108, 144, 180, 252, 360].into_iter().find(|x| *x >= want).unwrap_or(540)
}
/// The frame that stands for an item: its in point, else a little after the start.
pub fn poster(m: &MediaItem) -> Time {
    m.mark_in.unwrap_or_else(|| (m.info.duration / 8).min(Time::SECOND))
}
/// Picture fitted into a 16:9 field.
pub fn picture(ui: &mut Ui, r: Rect, tex: Option<&Tex>) -> Rect {
    let t = ui.theme;
    ui.draw.rect(r, t.bg_surround);
    let Some(x) = tex else { return r };
    let k = (r.w / x.width() as f32).min(r.h / x.height() as f32);
    let (w, h) = (x.width() as f32 * k, x.height() as f32 * k);
    let f = rect(r.x + (r.w - w) * 0.5, r.y + (r.h - h) * 0.5, w, h);
    // less than a device pixel of surround is rounding, not letterboxing
    let f = if r.w - w < 1.5 && r.h - h < 1.5 { r } else { f };
    ui.draw.image(f, x, &ImageOpts { opaque: true, ..Default::default() });
    f
}
/// 45° lines for what is not there.
pub fn hatch(ui: &mut Ui, r: Rect, c: Color) {
    ui.draw.push_clip(r);
    let mut x = r.x - r.h;
    while x < r.r() {
        ui.draw.line_butt(vec2(x, r.b()), vec2(x + r.h, r.y), 1.0, c);
        x += 8.0;
    }
    ui.draw.pop_clip();
}
/// Envelope of a sound, centred.
pub fn wave(ui: &mut Ui, r: Rect, w: &[[f32; 3]]) {
    let c = CLIP_AUDIO;
    let n = w.len().max(1);
    let col = r.w / n as f32;
    let mid = r.cy();
    let peak: Vec<(f32, f32)> = w.iter().map(|p| (mid - p[1].clamp(0.0, 1.0) * r.h * 0.5, mid - p[0].clamp(-1.0, 0.0) * r.h * 0.5)).collect();
    ui.draw.area(r.x, col, &peak, c.ink.alpha(0.55));
    let body: Vec<(f32, f32)> = w.iter().map(|p| (mid - p[2].min(p[1].max(-p[0])) * r.h * 0.5, mid + p[2].min(p[1].max(-p[0])) * r.h * 0.5)).collect();
    ui.draw.area(r.x, col, &body, c.ink);
}
/// Whole facts only: what does not fit is left out, the first ones stay.
pub fn facts_that_fit(ui: &mut Ui, v: &[String], w: f32, f: Font) -> String {
    let mut out = String::new();
    for x in v.iter().filter(|x| !x.is_empty()) {
        let t = if out.is_empty() { x.clone() } else { format!("{out} · {x}") };
        if !out.is_empty() && ui.draw.text.width(&t, f) > w {
            break;
        }
        out = t;
    }
    out
}
pub fn type_icon(m: &MediaItem) -> &'static str {
    if m.info.is_still() {
        "image"
    } else if m.info.video.first().is_some_and(|v| v.codec == "image") {
        "image_sequence"
    } else if m.info.has_video() {
        "film"
    } else if m.keywords.iter().any(|k| k.eq_ignore_ascii_case("music") || k == "音乐") {
        "music"
    } else {
        "waveform"
    }
}
fn rate_of(m: &MediaItem) -> FrameRate {
    m.info.video.first().map(|v| v.rate).filter(|r| r.num > 0).unwrap_or(FrameRate::new(25, 1))
}
/// Length as timecode at the item's own rate.
pub fn length(m: &MediaItem) -> String {
    if m.info.is_still() {
        return String::new();
    }
    let r = rate_of(m);
    r.timecode(r.to_frame_round(m.info.duration), m.info.drop_frame)
}
/// "23.976"
pub fn rate_text(m: &MediaItem) -> String {
    m.info.video.first().filter(|v| v.codec != "image").map_or(String::new(), |v| pn_ui::i18n::digits(v.rate.to_string()))
}
/// "00:00:12:08 · 23.976 · 4444"
pub fn meta_line(m: &MediaItem) -> String {
    meta(m).join(" · ")
}
pub fn meta(m: &MediaItem) -> Vec<String> {
    let size = if m.info.is_still() { m.info.video.first().map_or(String::new(), |v| format!("{} × {}", v.width, v.height)) } else { String::new() };
    [length(m), rate_text(m), codec_of(m), size].into_iter().filter(|s| !s.is_empty()).collect()
}
/// How the picture reaches the screen, in one word: the log space, the LUT, or that nothing is done.
pub fn state_of(p: &Project, m: &MediaItem) -> Option<State> {
    let v = m.info.video.first()?;
    if v.codec == "image" {
        return None;
    }
    let log = pn_color::space(m.color_space()).scene_referred();
    let pl = p.resolve_pipeline(None, Some(m));
    let mode = pl.mode;
    if !log && mode == PipelineMode::Managed && pl.look.is_empty() && !unsure(m) {
        return None;
    }
    let space = short_space(m.color_space());
    let icon = match mode {
        PipelineMode::Lut => "lut",
        PipelineMode::Bypass => "bypass",
        _ if !pl.look.is_empty() => "gallery",
        _ => "",
    };
    Some(State { text: space, icon, unsure: unsure(m), of: m.name.to_string() })
}
pub struct State {
    pub text: String,
    pub icon: &'static str,
    pub unsure: bool,
    /// The medium that it is of.
    pub of: String,
}
/// 16 pt plate with an icon or a few letters; returns its right edge.
pub fn mark(ui: &mut Ui, x: f32, y: f32, icon: &str, text: &str, ink: Color) -> f32 {
    let t = ui.theme;
    let tw = if text.is_empty() { 0.0 } else { ui.draw.text.width(text, T10.weight(600)).ceil() };
    let r = rect(x, y, plate_w(icon, tw), 16.0);
    ui.draw.rrect(r, R2, t.plate);
    let mut c = r.inset2(if tw > 0.0 { 4.0 } else { 2.0 }, 0.0);
    if !icon.is_empty() {
        let i = c.cut_l(12.0);
        ui.draw.icon(i, icon, 12.0, ink);
        if tw > 0.0 {
            c.cut_l(2.0);
        }
    }
    if tw > 0.0 {
        ui.draw.text_in(c, text, T10.weight(600), ink, Align::Left);
    }
    r.r()
}
/// An icon alone stands in the middle of a square.
fn plate_w(icon: &str, tw: f32) -> f32 {
    match (icon.is_empty(), tw > 0.0) {
        (false, false) => 16.0,
        (false, true) => 22.0 + tw,
        (true, _) => (8.0 + tw).max(16.0),
    }
}
/// Width of such a plate.
fn mark_w(ui: &mut Ui, icon: &str, text: &str) -> f32 {
    let tw = if text.is_empty() { 0.0 } else { ui.draw.text.width(text, T10.weight(600)).ceil() };
    plate_w(icon, tw)
}
/// Skimming is on, or its key is held.
pub fn skims(ui: &Ui, s: &Session) -> bool {
    s.toggles.skim || ui.quasimode("toggle.skim")
}
/// Frame under the pointer of a hovered picture while skimming is on.
pub fn skim_time(ui: &Ui, s: &Session, r: Rect, m: &MediaItem) -> Option<Time> {
    let moving = m.info.has_video() && !m.info.is_still() && m.info.duration > Time::ZERO;
    if !skims(ui, s) || s.f.playing || !moving || !ui.over_free(r) {
        return None;
    }
    let f = ((ui.input.mouse.x - r.x) / r.w).clamp(0.0, 1.0) as f64;
    let rate = rate_of(m);
    Some(rate.snap_down(m.info.duration.mul_f64(f)).min(m.info.duration - rate.frame_dur()).max(Time::ZERO))
}
/// How long the pointer is on a frame before that frame is decoded, not only the key frame next to it.
const REST: f64 = 0.05;
/// The picture of an item: the frame under the pointer (the key frame next to it until the pointer rests), else the frame at its in point, which a person
/// chose, else one near its beginning.
pub fn of_item(ui: &mut Ui, s: &Session, m: &Arc<MediaItem>, skim: Option<Time>, h: u32, prio: Prio) -> Option<Tex> {
    let th = &s.app.engine.thumbs;
    let Some(t) = skim else {
        return if m.mark_in.is_some() { th.media_exactly(&s.f.p, m, None, poster(m), h, prio) } else { th.media(&s.f.p, m, None, poster(m), h, prio) };
    };
    let now = ui.time();
    let on = hash64(m.path.as_bytes(), t.0 as u64);
    let rest = ui.state::<(u64, f64)>(WidgetId::new("thumb-rests"));
    if rest.0 != on {
        *rest = (on, now);
    }
    let left = REST - (now - rest.1);
    let quick = th.media(&s.f.p, m, None, t, h, prio);
    if left > 0.0 {
        ui.repaint_after(left as f32 + 0.005);
        return quick;
    }
    th.media_exactly(&s.f.p, m, None, t, h, prio).or(quick)
}
/// Poster, skimmed frame or sound of an item. Skimming shows the frame in the viewer too.
pub fn face(ui: &mut Ui, s: &mut Session, r: Rect, m: &Arc<MediaItem>, offline: bool) {
    let t = ui.theme;
    if offline {
        ui.draw.rect(r, t.bg_stripe);
        hatch(ui, r, t.err.alpha(0.35));
        ui.draw.icon(r, "offline", 24.0_f32.min(r.h), t.err);
        return;
    }
    if !m.info.has_video() {
        ui.draw.rect(r, CLIP_AUDIO.body);
        // a column for every device pixel, in steps, so that resizing does not read every sound again
        let cols = (((r.w - 8.0) * ui.draw.scale / 64.0).ceil() as usize).clamp(1, 16) * 64;
        match s.app.engine.thumbs.wave(m, cols, Prio::Visible) {
            Some(w) => wave(ui, r.inset2(4.0, r.h * 0.12), &w),
            None => ui.draw.icon(r, "waveform", 16.0, CLIP_AUDIO.ink),
        }
        return;
    }
    let skim = skim_time(ui, s, r, m);
    let h = px(ui, r.h);
    let prio = if skim.is_some() { Prio::Pointer } else { Prio::Visible };
    let tex = of_item(ui, s, m, skim, h, prio);
    picture(ui, r, tex.as_ref());
    if let Some(at) = skim {
        s.skim_media(m, at);
        let x = ui.draw.snap(ui.input.mouse.x);
        ui.draw.vline(x, r.y, r.h, t.text_2);
        if r.w > 96.0 {
            let rate = rate_of(m);
            let text = rate.timecode(rate.to_frame_round(at), false);
            ui.plate(r.x + 4.0, r.b() - 22.0, &text, N10);
        }
    }
}
/// What a click on a card did besides selecting it.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum CardHit {
    None,
    /// The colour mark was pressed: show what it stands for.
    Colour(Rect),
    /// The strip for listening was pressed, or dragged along: from here. None: it stops, or goes on.
    Listen(Option<Time>),
}
/// Card of a media item. `rename`: the name is being typed.
pub fn media(ui: &mut Ui, s: &mut Session, cat: &Catalog, r: Rect, m: &Arc<MediaItem>, it: &ItemOut, rename: Option<&mut String>) -> (CardHit, Option<Response>) {
    let t = ui.theme;
    let foot = footer_h(r.w);
    let mut b = r;
    let f = b.cut_b(foot);
    let offline = cat.is_offline(m);
    let rejected = m.rating < 0;
    ui.draw.push_clip_rounded(r, R4);
    ui.draw.rect(r, t.bg_raised);
    face(ui, s, b, m, offline);
    if rejected {
        ui.draw.rect(b, t.bg_raised.alpha(0.6));
    }
    // marks over the picture
    let on = t.picture();
    let (x0, y0, x1, y1) = (b.x + 4.0, b.y + 4.0, b.r() - 4.0, b.b() - 20.0);
    let label = label_color(ui.theme, m.label);
    if let Some(c) = label {
        ui.draw.rect(rect(b.x, r.y, 3.0, r.h), c);
    }
    let mut x = x0 + if label.is_some() { 2.0 } else { 0.0 };
    if !m.flags.is_empty() {
        x += crate::timeline::flag::plated(ui, x, y0, &m.flags) + 2.0;
    }
    let icon = type_icon(m);
    if icon != "film" && !offline {
        x = mark(ui, x, y0, icon, "", on.text_1) + 2.0;
    }
    if s.source.media == m.id {
        let text = tr("browser.source").text;
        x = mark(ui, x, y0, "", text, on.text_1) + 2.0;
    }
    if m.proxy_gone || !m.proxy().is_empty() {
        x = mark(ui, x, y0, "proxy", "", if m.proxy_gone { on.warn } else if s.toggles.proxy { on.accent } else { on.text_1 }) + 2.0;
    }
    if crate::replaced::marked(m) || crate::replaced::grew(m) {
        mark(ui, x, y0, "warning", "", on.warn);
    }
    if m.rating != 0 {
        let (icon, text) = if rejected { ("reject", String::new()) } else { ("star_filled", m.rating.to_string()) };
        let w = mark_w(ui, icon, &text);
        mark(ui, x1 - w, y0, icon, &text, if rejected { on.warn } else { on.text_1 });
    }
    let used = cat.used(m.id);
    let skimming = skim_time(ui, s, b, m).is_some();
    if used > 0 && !skimming {
        mark(ui, x0, y1, "", &format!("×{used}"), on.text_1);
    }
    if foot < 30.0 && b.w > 90.0 && !skimming {
        let text = length(m);
        if !text.is_empty() {
            let w = mark_w(ui, "", &text);
            mark(ui, x1 - w, y1, "", &text, on.text_1);
        }
    }
    let strip = strip_on(ui, s, b, m, offline, it);
    let heard = if strip { listen_strip(ui, s, b, m, it) } else { None };
    if !offline {
        ears(ui, b, m, if strip { LISTEN } else { 0.0 });
    }
    // name and facts
    let pro = it.lit || ui.over_free(r);
    let mut c = f.inset2(6.0, 0.0);
    if foot >= 30.0 {
        c.cut_t(1.0);
    }
    let line = if foot >= 30.0 { c.cut_t(17.0) } else { c };
    let ink = |c: Color| if rejected { t.text_4 } else { t.promote_if(c, pro) };
    let typed = name_line(ui, line, &m.name, rename, ink(t.text_1), T11);
    let mut hit = heard.unwrap_or(CardHit::None);
    if foot >= 30.0 {
        let mut l = c.cut_t(14.0);
        if let Some(st) = state_of(&s.f.p, m) {
            let h = state_mark(ui, &mut l, &st, it, ink(t.text_2), T10, false);
            if h.clicked {
                hit = CardHit::Colour(h.rect);
            }
        }
        let text = facts_that_fit(ui, &meta(m), l.w, N10);
        ui.draw.text_elided(l, &text, N10, ink(t.text_3), Align::Left, Elide::End);
        ui.node(it.resp.id.child("facts"), "facts", l, Role::Text, &text, |_| {});
    }
    ui.draw.pop_clip();
    (hit, typed)
}
/// The marked range: two ears at the bottom of the picture, on what lies there.
fn ears(ui: &mut Ui, r: Rect, m: &MediaItem, lift: f32) {
    let t = ui.theme;
    let d = m.info.duration.0.max(1) as f32;
    if !m.info.has_video() || r.h <= 40.0 {
        return;
    }
    for (at, flip) in [(m.mark_in, false), (m.mark_out, true)] {
        if let Some(at) = at {
            let (x, y) = (r.x + r.w * (at.0 as f32 / d), r.b() - lift);
            let w = if flip { -8.0 } else { 8.0 };
            ui.draw.triangle(vec2(x, y - 10.0), vec2(x, y), vec2(x + w, y), t.text_1);
        }
    }
}
fn heard_now(s: &Session, m: &MediaItem) -> bool {
    s.source.media == m.id && s.source.file.is_none() && s.app.engine.source.is_playing()
}
/// Is the strip for listening there?
fn strip_on(ui: &Ui, s: &Session, b: Rect, m: &MediaItem, offline: bool, it: &ItemOut) -> bool {
    let shown = ui.over_free(b) || ui.active() == it.resp.id.child("listen") || heard_now(s, m) || it.lit && ui.walks();
    shown && !offline && m.info.has_audio() && m.info.duration > Time::ZERO && b.w >= 72.0 && b.h >= 44.0
}
/// Height of the strip for listening.
const LISTEN: f32 = 16.0;
/// The one way to hear an item in the browser (nothing sounds by itself): a strip along the bottom of the picture under the pointer. A press plays
/// from there, a drag along it scrubs, the mark at its left end stops.
fn listen_strip(ui: &mut Ui, s: &Session, b: Rect, m: &Arc<MediaItem>, it: &ItemOut) -> Option<CardHit> {
    let id = it.resp.id.child("listen");
    let plays = heard_now(s, m);
    let t = ui.theme;
    let r = rect(b.x, b.b() - LISTEN, b.w, LISTEN);
    let mut body = r;
    let stop = body.cut_l(20.0);
    ui.draw.rect(r, t.bg_raised.alpha(0.85));
    let word = tr(if plays { "browser.listen_stop" } else { "browser.listen" }).text;
    let so = ui.interact(stop, id.child("stop"), if it.lit { Sense::PART } else { Sense::CLICK });
    ui.draw.icon(stop, if plays { "pause" } else { "volume" }, 12.0, if so.hovered { t.text_1 } else { t.text_2 });
    so.tip(ui, word);
    ui.node(so.id, "listen", stop, Role::Button, word, |_| {});
    let o = ui.interact(body, id, Sense::CLICK | Sense::DRAG);
    let line = rect(body.x, body.cy() - 1.0, body.w - 6.0, 2.0);
    ui.draw.rect(line, t.line_strong);
    let d = m.info.duration.0 as f32;
    if plays {
        let x = line.x + line.w * (s.app.engine.source.position().0 as f32 / d).clamp(0.0, 1.0);
        ui.draw.rect(rect(line.x, line.y, x - line.x, line.h), t.accent);
    }
    o.tip(ui, tr("browser.listen_from").text);
    ui.node(o.id, "listen_from", body, Role::Slider, tr("browser.listen_from").text, |_| {});
    if so.clicked {
        return Some(CardHit::Listen(if plays { None } else { Some(m.mark_in.unwrap_or_default()) }));
    }
    if o.pressed || o.held && ui.input.delta.x != 0.0 {
        let f = ((ui.input.mouse.x - line.x) / line.w).clamp(0.0, 1.0) as f64;
        let rate = rate_of(m);
        return Some(CardHit::Listen(Some(rate.snap_down(m.info.duration.mul_f64(f)).min(m.info.duration - rate.frame_dur()).max(Time::ZERO))));
    }
    None
}
/// The colour state at the right end of a line; a control that opens what it stands for (G-87).
pub fn state_mark(ui: &mut Ui, l: &mut Rect, st: &State, it: &ItemOut, ink: Color, font: Font, left: bool) -> Response {
    let t = ui.theme;
    let tw = ui.draw.text.width(&st.text, font).ceil();
    let icons = [if st.unsure { "warning" } else { "" }, st.icon];
    let n = icons.iter().filter(|i| !i.is_empty()).count() as f32;
    let w = tw + n * 12.0;
    let r = if left { l.cut_l(w.min(l.w)) } else { l.cut_r(w.min(l.w * 0.6)) };
    if !left {
        l.cut_r(4.0);
    }
    let o = ui.interact(r.inset2(-2.0, -3.0), it.resp.id.child("colour"), if it.lit { Sense::PART } else { Sense::CLICK });
    let ink = if o.hovered { t.text_1 } else { ink };
    let mut c = r;
    for i in icons.iter().filter(|i| !i.is_empty()) {
        let b = c.cut_l(12.0);
        ui.draw.icon(b, i, 10.0, if *i == "warning" { t.warn } else { ink });
    }
    ui.draw.text_elided(c, &st.text, font, ink, if left { Align::Left } else { Align::Right }, Elide::End);
    let text = st.text.clone();
    ui.tooltip(&o, tr(if st.unsure { "browser.unsure" } else { "browser.colour_of" }).text, None, None);
    let of = st.of.clone();
    ui.node(o.id, "colour", r, Role::Button, &text, |n| {
        n.hit(r.inset2(-2.0, -3.0)).desc(of);
    });
    o
}
/// A name, or the field in which it is typed.
pub fn name_line(ui: &mut Ui, r: Rect, name: &str, rename: Option<&mut String>, ink: Color, font: Font) -> Option<Response> {
    match rename {
        Some(text) => {
            let f = TextField::new(Caption::keyed("rename", tr("browser.col.name").text)).at(rect(r.x - 4.0, r.y, r.w + 8.0, r.h.max(16.0))).show(ui, text);
            if !ui.has_focus(f.id) && !f.ended && !f.cancelled {
                ui.set_focus(f.id, false);
            }
            Some(f)
        }
        None => {
            ui.draw.text_elided(r, name, font, ink, Align::Left, Elide::Middle);
            None
        }
    }
}
/// Card of something that is not media: a bin, a timeline, a folder.
pub fn plain(ui: &mut Ui, r: Rect, icon: &str, name: &str, meta: &str, tex: Option<&Tex>, it: &ItemOut, rename: Option<&mut String>) -> Option<Response> {
    let t = ui.theme;
    let foot = footer_h(r.w);
    let mut b = r;
    let f = b.cut_b(foot);
    ui.draw.push_clip_rounded(r, R4);
    ui.draw.rect(r, t.bg_raised);
    match tex {
        Some(x) => {
            picture(ui, b, Some(x));
            mark(ui, b.x + 4.0, b.y + 4.0, icon, "", t.picture().text_1);
        }
        None => {
            ui.draw.rect(b, t.bg_well);
            ui.draw.icon(b, icon, if b.h > 70.0 { 48.0 } else { 24.0 }, t.text_4);
        }
    }
    let pro = it.lit || ui.over_free(r);
    let mut c = f.inset2(6.0, 0.0);
    if foot >= 30.0 {
        c.cut_t(1.0);
    }
    let line = if foot >= 30.0 { c.cut_t(17.0) } else { c };
    let typed = name_line(ui, line, name, rename, t.promote_if(t.text_1, pro), T11);
    if foot >= 30.0 {
        let l = c.cut_t(14.0);
        ui.draw.text_elided(l, meta, N10, t.promote_if(t.text_3, pro), Align::Left, Elide::End);
        if !meta.is_empty() {
            ui.node(it.resp.id.child("facts"), "facts", l, Role::Text, meta, |_| {});
        }
    }
    ui.draw.pop_clip();
    typed
}
pub fn label_color(t: &Theme, l: LabelColor) -> Option<Color> {
    let id = label_id(l);
    LABELS.iter().find(|x| x.id == id).map(|x| x.chip(t))
}
pub fn label_id(l: LabelColor) -> &'static str {
    use LabelColor::*;
    match l {
        None => "none",
        Orange => "orange",
        Apricot => "apricot",
        Yellow => "yellow",
        Lime => "lime",
        Olive => "olive",
        Green => "green",
        Teal => "teal",
        Navy => "navy",
        Blue => "blue",
        Purple => "purple",
        Violet => "violet",
        Pink => "pink",
        Tan => "tan",
        Beige => "beige",
        Brown => "brown",
        Chocolate => "chocolate",
    }
}
pub fn label_name(l: LabelColor) -> &'static str {
    let id = label_id(l);
    LABELS.iter().find(|x| x.id == id).map_or("", |x| pick(x.en, x.zh))
}
/// Stack of up to three pictures with a count, at the pointer (C-22).
pub fn drag_stack(pics: Vec<Tex>, icon: &'static str, name: String, count: usize) -> impl Fn(&mut Ui, Vec2) + 'static {
    move |ui, p| {
        if pics.is_empty() {
            return ui.drag_ghost(p, icon, &name, count);
        }
        let (w, h) = (112.0, 63.0);
        for (i, x) in pics.iter().enumerate().rev() {
            let r = rect(p.x + 12.0 + i as f32 * 4.0, p.y + 12.0 + i as f32 * 4.0, w, h);
            ui.draw.shadow(r, R4, &E3, false);
            ui.draw.push_clip_rounded(r, R4);
            picture(ui, r, Some(x));
            ui.draw.pop_clip();
            let hair = ui.draw.hair();
            let c = ui.theme.sel_edge;
            ui.draw.stroke(r, R4, hair, c);
        }
        if count > 1 {
            ui.count_badge(p.x + 12.0 + w - 22.0, p.y + 12.0 + h - 12.0, count);
        }
        if let Some((x, warn)) = ui.take_drag_words() {
            ui.words_plate(vec2(p.x + 12.0, p.y + 12.0 + h + (pics.len() as f32 - 1.0) * 4.0 + 4.0), &x, warn);
        }
    }
}
