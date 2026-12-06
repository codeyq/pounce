//! Main outputs of more than two channels in the window: what the main output is, where a strip is in the room, what every loudspeaker plays.
use super::*;
use pn_base::Id;
use pn_ui::core::grammar;
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("surround.title", "Surround", "环绕声"),
    ("surround.format", "Channel format", "声道格式"),
    ("surround.channels", "Channels", "输出声道"),
    ("surround.panned", "Panned", "按声像"),
    ("surround.front", "L R", "左右"),
    ("surround.center", "Centre", "中置"),
    ("surround.lfe", "LFE", "低频"),
    ("surround.surround", "Surrounds", "环绕"),
    ("surround.rear", "Rear surrounds", "后环绕"),
    ("surround.room", "Place in the room", "声场位置"),
    ("surround.hint", "drag: left to right and front to rear", "拖动：左右与前后"),
    ("surround.scope", "Surround scope", "环绕声示波器"),
    ("surround.stereo", "Stereo", "立体声"),
    ("surround.mono", "Mono", "单声道"),
    ("surround.lost", "lost: {n}", "丢失：{n}"),
];
/// What a main output can be.
pub const MAIN: [ChannelFormat; 4] = [ChannelFormat::Mono, ChannelFormat::Stereo, ChannelFormat::Surround51, ChannelFormat::Surround71];
fn name(f: ChannelFormat) -> &'static str {
    match f {
        ChannelFormat::Mono => tr("surround.mono").text,
        ChannelFormat::Surround51 => "5.1",
        ChannelFormat::Surround71 => "7.1",
        _ => tr("surround.stereo").text,
    }
}
/// Levels of all channels of the main output, where it has more than two.
#[derive(Clone, Debug, Default)]
pub struct Bed {
    pub format: ChannelFormat,
    pub ch: [Ballistics; pn_audio::bed::CHANNELS],
}
impl Bed {
    pub fn count(&self) -> usize {
        if self.format.pairs() > 1 { self.format.channels() } else { 0 }
    }
    pub(super) fn feed(&mut self, f: ChannelFormat, m: &pn_audio::meter::BedMeter, limit: f32, dt: f32) -> bool {
        if f != self.format {
            *self = Bed { format: f, ..Default::default() };
        }
        let mut moving = false;
        for k in 0..self.count() {
            let has = k < m.channels as usize;
            let of = |v: f32| if has { db(v) } else { -120.0 };
            let (p, t) = (of(m.peak[k]), of(m.true_peak[k]));
            moving |= self.ch[k].feed(p, of(m.rms[k]), Some(t), p >= 0.0 || t > limit, dt);
        }
        moving
    }
    pub fn levels(&self) -> Vec<Level> {
        self.ch[..self.count()].iter().map(|c| c.level).collect()
    }
}
impl State {
    /// Bars of the main output: of all its channels, else of two.
    pub fn bars(&self) -> Vec<Level> {
        if self.bed.count() > 0 { self.bed.levels() } else { self.main.levels().to_vec() }
    }
    pub fn clear_main(&mut self) {
        self.main.clear();
        self.bed.ch.iter_mut().for_each(Ballistics::clear);
    }
}
/// Where the loudspeakers of a format are: −1 left to 1 right, −1 front to 1 rear (the LFE is nowhere). As the law of the panner has them.
pub fn speakers(f: ChannelFormat) -> Vec<Option<Vec2>> {
    let at = |x: f32, y: f32| Some(vec2(x, y));
    let mut v = vec![at(-1.0, -1.0), at(1.0, -1.0), at(0.0, -1.0), None];
    match f {
        ChannelFormat::Surround51 => v.extend([at(-1.0, 1.0), at(1.0, 1.0)]),
        ChannelFormat::Surround71 => v.extend([at(-1.0, 0.0), at(1.0, 0.0), at(-1.0, 1.0), at(1.0, 1.0)]),
        _ => v.truncate(2),
    }
    v
}
/// Where the sound comes from, as a whole: the middle of the loudspeakers, each by its power. None: nothing is heard.
pub fn from_where(f: ChannelFormat, rms_db: &[f32]) -> Option<Vec2> {
    let (mut sum, mut all) = (vec2(0.0, 0.0), 0.0f32);
    for (at, l) in speakers(f).into_iter().zip(rms_db) {
        let Some(at) = at.filter(|_| *l > -70.0) else { continue };
        let w = 10f32.powf(l / 10.0);
        (sum.x, sum.y, all) = (sum.x + at.x * w, sum.y + at.y * w, all + w);
    }
    (all > 0.0).then(|| vec2(sum.x / all, sum.y / all))
}
fn point(r: Rect, at: Vec2) -> Vec2 {
    vec2(r.cx() + at.x * r.w * 0.5, r.cy() + at.y * r.h * 0.5)
}
/// From the edge of a room to its loudspeakers: their names stand there.
const EDGE: f32 = 24.0;
/// The room from above, with its loudspeakers; what each of them is filled with is how loud it is (0 to 1).
fn room(ui: &mut Ui, r: Rect, f: ChannelFormat, fill: &dyn Fn(usize) -> f32) {
    // (signals are judged here)
    ui.picture_well(r, |ui| room_drawn(ui, r, f, fill))
}
fn room_drawn(ui: &mut Ui, r: Rect, f: ChannelFormat, fill: &dyn Fn(usize) -> f32) {
    let t = ui.theme;
    ui.draw.rect(r, t.bg_well);
    let g = r.inset2(EDGE, EDGE);
    ui.draw.hline(g.x, ui.draw.snap(g.cy()), g.w, t.grat_2);
    ui.draw.vline(ui.draw.snap(g.cx()), g.y, g.h, t.grat_2);
    for (k, (at, n)) in speakers(f).into_iter().zip(pn_audio::bed::names(f)).enumerate() {
        // (the LFE is nowhere: a box below, where no loudspeaker is)
        let c = point(g, at.unwrap_or(vec2(0.0, 1.0)));
        let x = fill(k).clamp(0.0, 1.0);
        let (wide, ink) = (4.0 + 7.0 * x, t.meter_lo.alpha(0.25 + 0.5 * x));
        if at.is_none() {
            let b = |w: f32| rect(c.x - w, c.y - w, 2.0 * w, 2.0 * w);
            if x > 0.0 {
                ui.draw.rect(b(wide), ink);
            }
            ui.draw.boxed(b(3.5), &BoxStyle::new(t.bg_raised).border(1.0, t.line_strong));
        } else {
            if x > 0.0 {
                ui.draw.circle(c, wide, ink);
            }
            ui.draw.circle_bordered(c, 4.0, t.bg_raised, 1.0, t.line_strong);
        }
        let y = if c.y < r.cy() { c.y - 24.0 } else { c.y + 12.0 };
        ui.draw.text_in(rect(c.x - 16.0, y, 32.0, 12.0), n, N10, t.grat_text, Align::Center);
    }
}
/// The room with what the panner sends to each loudspeaker.
fn loudspeakers(ui: &mut Ui, r: Rect, f: ChannelFormat, p: &crate::params::Params, [pan, depth]: [f32; 2]) {
    let place = pn_audio::bed::Place { pan, depth, divergence: p.v("divergence")[0] / 100.0, lfe: pn_audio::bed::lfe(p.v("lfe")[0]), ..Default::default() };
    let gains = pn_audio::bed::matrix(f, &place).map(|g| 0.5 * (g[0] + g[1]).abs() * std::f32::consts::SQRT_2);
    room(ui, r, f, &|k| gains[k]);
}
#[derive(Clone)]
struct Live {
    from: [f32; 2],
    travel: grammar::Travel,
    last: Option<[f32; 2]>,
}
/// The panner of a strip: a point in the room, drag it. A small one is in the mixer, in the place of the knob.
pub(super) fn pad(ui: &mut Ui, s: &mut Session, r: Rect, f: ChannelFormat, addr: &str, strip: &str, p: &crate::params::Params, small: bool) {
    let now = [p.v("pan")[0], p.v("pan_depth")[0]];
    let t = ui.theme;
    let edge = if small { 4.0 } else { EDGE };
    let g = r.inset2(edge, edge);
    if small {
        ui.draw.rrect(r, R2, t.bg_well);
        ui.draw.hline(g.x, ui.draw.snap(g.cy()), g.w, t.grat_2);
        ui.draw.vline(ui.draw.snap(g.cx()), g.y, g.h, t.grat_2);
    } else {
        loudspeakers(ui, r, f, p, now);
    }
    let id = ui.make_id("room");
    let o = ui.interact(r, id, Sense::CLICK | Sense::DRAG);
    let key = id.child("live");
    let label = format!("{} · {strip}", tr("surround.room").text);
    let set = |s: &mut Session, ui: &mut Ui, v: [f32; 2], phase: EditPhase| {
        s.set(ui, phase, &label, "param_set", json!({"targets": [addr], "values": {"pan": v[0], "pan_depth": v[1]}, "at": "playhead"}));
    };
    let mut live = ui.state::<Option<Live>>(key).clone();
    if o.pressed && o.button == MouseButton::Left {
        live = Some(Live { from: now, travel: Default::default(), last: None });
    }
    if let Some(mut l) = live {
        let mut keep = true;
        if (o.held || o.dragging || o.released) && ui.input.take(Mods::NONE, Key::Escape) {
            ui.release();
            ui.relayout();
            if l.last.is_some() {
                set(s, ui, l.from, EditPhase::Cancel);
            }
            keep = false;
        } else if o.drag_ended || (!o.held && !o.dragging && !o.pressed) {
            if let Some(v) = l.last {
                set(s, ui, v, EditPhase::End);
            }
            keep = false;
        } else if o.dragging && o.button == MouseButton::Left {
            let m = ui.input.mods;
            l.travel.add(if o.drag_started { o.total } else { o.delta }, m);
            let to = |from: f32, d: f32, size: f32| {
                let x = (from + d / size * 200.0).clamp(-100.0, 100.0);
                if grammar::stepped(m) { grammar::Steps::Quarter.land(x).clamp(-100.0, 100.0) } else { x.round() }
            };
            let v = [to(l.from[0], l.travel.total.x, g.w), to(l.from[1], l.travel.total.y, g.h)];
            if l.last != Some(v) {
                let phase = if l.last.is_none() { EditPhase::Begin } else { EditPhase::Change };
                set(s, ui, v, phase);
                l.last = Some(v);
            }
        }
        *ui.state::<Option<Live>>(key) = keep.then_some(l);
    }
    if o.hovered {
        ui.set_hint(tr("surround.hint").text);
    }
    let c = point(g, vec2(now[0] / 100.0, now[1] / 100.0));
    ui.draw.circle_bordered(c, if small { 3.5 } else { 6.0 }, if o.held { t.accent } else { t.bg_raised }, 1.5, if o.hovered || o.held { t.text_1 } else { t.text_2 });
    let o = o.cursor(ui, Cursor::Crosshair);
    let val = format!("{} {}", super::strip::pan_text(now[0]), now[1].round()).replace('-', "−");
    ui.node(o.id, "room", r, Role::Custom, tr("surround.room").text, |n| {
        n.value(val);
        n.addr = addr.to_string();
    });
}
/// The surround scope: the loudspeakers as loud as they are, and where the whole comes from.
pub fn scope(ui: &mut Ui, s: &Session, r: Rect) {
    let b = &s.audio.bed;
    let f = b.format;
    let rms: Vec<f32> = b.ch[..b.count()].iter().map(|c| c.level.rms).collect();
    room(ui, r, f, &|k| pn_ui::core::value::meter_pos(rms[k]));
    let t = ui.theme;
    if let Some(at) = from_where(f, &rms) {
        ui.draw.circle(point(r.inset2(EDGE, EDGE), at), 4.0, t.accent);
    }
    let say: Vec<String> = pn_audio::bed::names(f).iter().zip(&b.ch).map(|(n, c)| format!("{n} {}", db_text(c.level.rms, 1))).collect();
    ui.node(pn_ui::prelude::Id::NONE, "surround", r, Role::Meter, tr("surround.scope").text, |n| {
        n.value(say.join(", "));
    });
}
/// What the main output is.
pub(super) fn format_row(ui: &mut Ui, s: &mut Session, q: &Sequence) {
    let r = super::routing::row(ui, tr("surround.format").text);
    let items: Vec<Choice> = MAIN.iter().map(|f| Choice::new(f.id(), name(*f))).collect();
    let mut i = MAIN.iter().position(|f| *f == q.main_format).unwrap_or(1);
    let was = i;
    Dropdown::new(Caption::keyed("main_format", tr("surround.format").text), &items).at(r).show(ui, &mut i);
    if i != was {
        s.run(ui, "track", json!({"op": "set", "track": "master", "values": {"format": MAIN[i].id()}, "label": tr("surround.format").text}));
    }
}
/// Which channels of a main output or bus of more than two a strip goes to.
pub(super) fn channels_row(ui: &mut Ui, s: &mut Session, q: &Sequence, id: Id, addr: &str) {
    let Some(f) = q.feed(id).filter(|f| f.channels != BedChannels::Panned || q.goes_into(id).pairs() > 1) else { return };
    let r = super::routing::row(ui, tr("surround.channels").text);
    let names = ["surround.panned", "surround.front", "surround.center", "surround.lfe", "surround.surround", "surround.rear"];
    let items: Vec<Choice> = BED_CHANNELS.iter().zip(names).map(|(c, n)| Choice::new(c.id(), tr(n).text)).collect();
    let mut i = BED_CHANNELS.iter().position(|c| *c == f.channels).unwrap_or(0);
    let was = i;
    Dropdown::new(Caption::keyed("channels", tr("surround.channels").text), &items).at(r).show(ui, &mut i);
    if i != was {
        s.run(ui, "audio_bus", json!({"op": "route", "source": addr, "channels": BED_CHANNELS[i].id(), "label": tr("surround.channels").text}));
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_scope_points_to_where_it_comes_from() {
        let f = ChannelFormat::Surround51;
        let mut l = [-120.0f32; 6];
        assert!(from_where(f, &l).is_none());
        (l[2], l[3]) = (-20.0, -3.0);
        assert_eq!(from_where(f, &l).map(|v| (v.x, v.y)), Some((0.0, -1.0)), "the LFE is nowhere");
        (l[2], l[4], l[5]) = (-120.0, -20.0, -20.0);
        let v = from_where(f, &l).unwrap();
        assert!(v.x.abs() < 1e-5 && (v.y - 1.0).abs() < 1e-5);
        l[0] = -20.0;
        let v = from_where(f, &l).unwrap();
        assert!((v.x + 1.0 / 3.0).abs() < 1e-4 && (v.y - 1.0 / 3.0).abs() < 1e-4, "{v:?}");
        // the corners of the panner's law are the loudspeakers
        for f in [ChannelFormat::Surround51, ChannelFormat::Surround71] {
            for (k, at) in speakers(f).into_iter().enumerate() {
                let Some(at) = at else { continue };
                let m = pn_audio::bed::matrix(f, &pn_audio::bed::Place { pan: at.x * 100.0, depth: at.y * 100.0, divergence: if k == 2 { 0.0 } else { 1.0 }, width: 0.0, ..Default::default() });
                let g = m.map(|g| g[0] + g[1]);
                assert!((g[k] - std::f32::consts::SQRT_2).abs() < 1e-5, "{f:?} {k}: {g:?}");
            }
        }
    }
}
