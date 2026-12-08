//! Geometry of the timeline (ui-spec 6.1): the time axis, the lanes and their parts.
use super::tracks::{Display, TrackViews};
use super::prelude::*;

/// Separator between lanes.
pub const GAP: f32 = 1.0;
pub const DIVIDER: f32 = 5.0;
/// Automation lane of one parameter under a track.
pub const AUTO_H: f32 = 48.0;
pub const H_MIN: f32 = 24.0;
pub const H_MAX: f32 = 240.0;
pub const HEIGHTS: [f32; 5] = [24.0, 36.0, 56.0, 84.0, 128.0];
/// Lane that a drop outside of the tracks would make.
pub const NEW_H: f32 = 36.0;
/// Most points a frame can be wide.
pub const PPF_MAX: f64 = 64.0;

/// Time to points: `x = round_device((frame − origin) · ppf)`.
#[derive(Copy, Clone, Debug)]
pub struct TimeAxis {
    pub rate: FrameRate,
    /// Flicks per frame.
    pub fd: f64,
    /// Frame at the left edge.
    pub origin: f64,
    /// Points per frame.
    pub ppf: f64,
    pub x0: f32,
    pub w: f32,
    /// Device pixels per point.
    pub px: f32,
}
impl TimeAxis {
    pub fn new(rate: FrameRate, v: &TimelineView, r: Rect, px: f32) -> TimeAxis {
        let fd = FLICKS as f64 * rate.den as f64 / rate.num as f64;
        TimeAxis { rate, fd, origin: v.origin.0 as f64 / fd, ppf: v.scale / rate.fps(), x0: r.x, w: r.w, px }
    }
    /// Fractional frame number of a time.
    pub fn frames(&self, t: Time) -> f64 {
        t.0 as f64 / self.fd
    }
    /// Unsnapped position.
    pub fn xf(&self, frame: f64) -> f32 {
        self.x0 + ((frame - self.origin) * self.ppf).clamp(-1e7, 1e7) as f32
    }
    pub fn x(&self, t: Time) -> f32 {
        let x = self.xf(self.frames(t));
        (x * self.px).round() / self.px
    }
    pub fn frame_at(&self, x: f32) -> f64 {
        (x - self.x0) as f64 / self.ppf + self.origin
    }
    /// The frame under a position.
    pub fn time_at(&self, x: f32) -> Time {
        self.rate.from_frame(self.frame_at(x).floor().max(0.0) as i64)
    }
    /// Nearest frame boundary.
    pub fn edge_at(&self, x: f32) -> Time {
        self.rate.from_frame(self.frame_at(x).round().max(0.0) as i64)
    }
    /// Visible time range, one frame wider on both sides.
    pub fn visible(&self) -> (Time, Time) {
        let a = (self.origin - 1.0) * self.fd;
        let b = (self.origin + self.w as f64 / self.ppf + 1.0) * self.fd;
        (Time(a as i64), Time(b as i64))
    }
    /// Frames in a distance.
    pub fn df(&self, dx: f32) -> f64 {
        dx as f64 / self.ppf
    }
    pub fn hair(&self) -> f32 {
        1.0 / self.px
    }
    pub fn base(&self, s: &Sequence) -> TimeBase {
        TimeBase { rate: s.rate, drop: s.drop_frame, start: s.rate.to_frame_round(s.start_tc) }
    }
}
/// One visible track.
#[derive(Clone)]
pub struct Lane {
    pub track: TrackRef,
    pub id: Id,
    pub kind: TrackKind,
    /// Index in its list.
    pub index: usize,
    /// Strip of the clips.
    pub r: Rect,
    /// Header, as high as the strip.
    pub head: Rect,
    pub display: Display,
    /// Hidden, muted, or silenced by a solo.
    pub dim: bool,
    /// Automation lanes under the strip: parameter of the track's table and its strip.
    pub auto: Vec<(usize, Rect)>,
    /// Keyframe rows under them (6.14); no height when none are open.
    pub drawer: Rect,
    /// How far its rows are scrolled, where they do not all fit.
    pub shift: f32,
}
impl Lane {
    pub fn label(&self) -> String {
        format!("{}{}", letter(self.kind), self.index + 1)
    }
    /// The upper third inserts, the rest overwrites (G-37).
    pub fn insert_band(&self, y: f32) -> bool {
        y < self.r.y + self.r.h / 3.0
    }
}
pub fn letter(k: TrackKind) -> &'static str {
    match k {
        TrackKind::Video => "V",
        TrackKind::Audio => "A",
        TrackKind::Subtitle => "S",
    }
}
/// Everything the passes of a frame agree on.
#[derive(Clone)]
pub struct Geom {
    pub panel: Rect,
    pub corner: Rect,
    pub ruler: Rect,
    /// Tracks above and below the divider.
    pub video: Rect,
    pub audio: Rect,
    pub video_head: Rect,
    pub audio_head: Rect,
    pub divider: Rect,
    pub overview: Rect,
    pub overview_corner: Rect,
    pub ax: TimeAxis,
    /// Visible lanes, top to bottom.
    pub lanes: Vec<Lane>,
    /// Every track: kind, index, upper edge, height.
    pub rows: Vec<(TrackKind, usize, f32, f32)>,
    /// Upper edge of the top track and lower edge of the last one.
    pub top: f32,
    pub bottom: f32,
    /// Heights of the contents of the two parts.
    pub video_h: f32,
    pub audio_h: f32,
}
impl Geom {
    /// Header column width (6.1).
    pub fn header_width(ui: &Ui) -> f32 {
        let auto = (0.10 * ui.size().x).round().clamp(152.0, 224.0);
        ui.persist.f32("timeline/headers").unwrap_or(auto).clamp(120.0, 320.0)
    }
    /// Rects of the panel; `lanes` come later, when the scroll positions are known.
    pub fn frame(ui: &Ui, area: Rect, seq: &Sequence, v: &TimelineView, tv: &TrackViews) -> Geom {
        let mut r = area;
        let hc = Geom::header_width(ui).min(r.w * 0.5);
        let mut top = r.cut_t(dim::RULER);
        let corner = top.cut_l(hc);
        let mut low = r.cut_b(dim::OVERVIEW);
        let overview_corner = low.cut_l(hc);
        let (video_h, audio_h) = (Self::content(seq, tv, true), Self::content(seq, tv, false));
        let room = (r.h - DIVIDER).max(0.0);
        let frac = ui.persist.f32("timeline/split").unwrap_or_else(|| (video_h + NEW_H) / (video_h + audio_h + 2.0 * NEW_H));
        let mut vh = (room * frac).round().clamp(room.min(24.0), (room - 24.0).max(room.min(24.0)));
        if video_h > vh && ui.persist.f32("timeline/split").is_none() {
            // not all video tracks fit: those that are seen are whole
            vh = Self::whole(seq, tv, vh);
        }
        if ui.persist.f32("timeline/split").is_none() {
            // with keyframe rows open both strip and rows of the clip are seen, and a lane of the other half
            let lane = super::tracks::default_height(TrackKind::Video) + GAP;
            let most = (room - lane).max(0.0);
            let need = |list: &[TrackRef]| -> f32 {
                let top = list.iter().rposition(|t| tv.drawer(t) > 0.0).map_or(0, |i| i + 1);
                list[..top].iter().map(|t| tv.pitch(t)).sum::<f32>().min(most)
            };
            let (v, a) = (need(&seq.video), need(&seq.audio));
            vh = vh.max(v).min(room - a).clamp(room.min(24.0), (room - 24.0).max(room.min(24.0)));
        }
        let mut video_head = r.cut_t(vh);
        let divider = r.cut_t(DIVIDER);
        let mut audio_head = r;
        let video = video_head.cut_r(video_head.w - hc);
        let audio = audio_head.cut_r(audio_head.w - hc);
        let ax = TimeAxis::new(seq.rate, v, video, ui.draw.scale);
        Geom { panel: area, corner, ruler: top, video, audio, video_head, audio_head, divider, overview: low, overview_corner, ax, lanes: vec![], rows: vec![], top: 0.0, bottom: 0.0, video_h, audio_h }
    }
    /// Height of as many video tracks, from the lowest, as fit whole.
    fn whole(seq: &Sequence, tv: &TrackViews, room: f32) -> f32 {
        let mut h = 0.0;
        for p in seq.video.iter().chain(&seq.subs).map(|t| tv.pitch(t)) {
            if h + p > room {
                break;
            }
            h += p;
        }
        if h > 0.0 { h } else { room }
    }
    /// How far a part scrolls.
    pub fn scroll_room(&self, video: bool) -> f32 {
        let (h, r) = if video { (self.video_h, &self.video) } else { (self.audio_h, &self.audio) };
        if h > r.h { h + NEW_H + GAP - r.h } else { 0.0 }
    }
    /// Height of all tracks of one part including separators.
    fn content(seq: &Sequence, tv: &TrackViews, video: bool) -> f32 {
        let h = |t: &TrackRef| tv.pitch(t);
        if video { seq.video.iter().chain(&seq.subs).map(h).sum() } else { seq.audio.iter().map(h).sum() }
    }
    /// Places the visible lanes. Video stands on the divider, audio hangs from it.
    pub fn place(&mut self, seq: &Sequence, v: &TimelineView, tv: &TrackViews) {
        let solo = [TrackKind::Video, TrackKind::Audio, TrackKind::Subtitle].map(|k| seq.list(k).iter().any(|t| t.solo));
        let mut lanes = vec![];
        let mut rows = std::mem::take(&mut self.rows);
        rows.clear();
        let mut add = |lanes: &mut Vec<Lane>, t: &TrackRef, kind: TrackKind, index: usize, y: f32, part: &Rect, head: &Rect| {
            let (h, pitch) = (tv.height(t), tv.pitch(t));
            rows.push((kind, index, y, h));
            if y + pitch < part.y || y > part.b() {
                return;
            }
            let mut auto = vec![];
            let mut ay = y + h + GAP;
            for p in tv.auto(t) {
                auto.push((p, rect(part.x, ay, part.w, AUTO_H)));
                ay += AUTO_H + GAP;
            }
            let drawer = rect(part.x, ay, part.w, tv.drawer(t));
            let dim = t.muted || solo[kind as usize] && !t.solo;
            lanes.push(Lane { drawer, shift: tv.row_scroll.get(&t.id).copied().unwrap_or(0.0), track: t.clone(), id: t.id, kind, index, r: rect(part.x, y, part.w, h), head: rect(head.x, y, head.w, h), display: tv.display(t), dim, auto });
        };
        // video: the lowest track ends at the divider
        let mut y = self.video.b() + v.scroll_video;
        for (i, t) in seq.video.iter().enumerate() {
            y -= tv.pitch(t);
            add(&mut lanes, t, TrackKind::Video, i, y, &self.video, &self.video_head);
        }
        for (i, t) in seq.subs.iter().enumerate() {
            y -= tv.pitch(t);
            add(&mut lanes, t, TrackKind::Subtitle, i, y, &self.video, &self.video_head);
        }
        self.top = y;
        lanes.reverse();
        let mut y = self.audio.y - v.scroll_audio;
        for (i, t) in seq.audio.iter().enumerate() {
            add(&mut lanes, t, TrackKind::Audio, i, y, &self.audio, &self.audio_head);
            y += tv.pitch(t);
        }
        self.bottom = y;
        self.lanes = lanes;
        self.rows = rows;
    }
    /// The part a lane lives in.
    pub fn part(&self, k: TrackKind) -> Rect {
        if k == TrackKind::Audio { self.audio } else { self.video }
    }
    pub fn lane_at(&self, p: Vec2) -> Option<usize> {
        self.lanes.iter().position(|l| {
            let part = self.part(l.kind);
            p.y >= l.r.y && p.y < l.r.b() && p.y >= part.y && p.y < part.b()
        })
    }
    /// From where to where a track is seen, with what lies below its clips.
    pub fn seen_row(&self, k: TrackKind, index: usize) -> Option<(f32, f32)> {
        let l = self.lanes.iter().find(|l| l.kind == k && l.index == index)?;
        let low = if l.drawer.h > 0.0 { l.drawer.b() } else { l.auto.last().map_or(l.r.b(), |a| a.1.b()) };
        let part = self.part(k);
        Some((l.r.y.max(part.y), low.min(part.b())))
    }
    /// The lane at a height, its automation lanes and keyframe rows included: where something from outside lands.
    pub fn lane_with(&self, p: Vec2) -> Option<usize> {
        self.lane_at(p).or_else(|| {
            self.lanes.iter().position(|l| {
                let part = self.part(l.kind);
                let low = if l.drawer.h > 0.0 { l.drawer.b() } else { l.auto.last().map_or(l.r.b(), |a| a.1.b()) };
                p.y >= l.r.y && p.y < low && p.y >= part.y && p.y < part.b()
            })
        })
    }
    pub fn lane_of(&self, track: Id) -> Option<&Lane> {
        self.lanes.iter().find(|l| l.id == track)
    }
    /// Both parts and the divider: everything right of the headers.
    pub fn tracks(&self) -> Rect {
        rect(self.video.x, self.video.y, self.video.w, self.audio.b() - self.video.y)
    }
    /// Rect of a time range on a lane, one device pixel short so that touching clips stay apart.
    pub fn span(&self, r: Rect, a: Time, b: Time) -> Rect {
        let (x0, x1) = (self.ax.x(a), self.ax.x(b));
        rect(x0, r.y, (x1 - x0 - self.ax.hair()).max(self.ax.hair()), r.h)
    }
}
/// Parts of a clip from the top (6.5).
#[derive(Copy, Clone, Debug)]
pub struct Parts {
    /// Name strip; empty on low tracks.
    pub strip: Rect,
    pub body: Rect,
    /// Speed lane between them when it is shown.
    pub speed: Rect,
}
pub const SPEED_H: f32 = 18.0;
impl Parts {
    pub fn of(r: Rect, speed: bool) -> Parts {
        let h = if r.h >= 44.0 { 15.0 } else if r.h >= 30.0 { 13.0 } else { 0.0 };
        let mut body = r;
        let strip = body.cut_t(h);
        let speed = body.cut_t(if speed && body.h >= SPEED_H + 12.0 { SPEED_H } else { 0.0 });
        Parts { strip, body, speed }
    }
}
