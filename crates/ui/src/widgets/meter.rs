//! Level meters (C-39): continuous bars with the zones of 2.12. Ballistics are the caller's or `Ballistics`.
use super::*;
use crate::core::value::meter_pos;
use crate::core::{RectExt, Sense};
use crate::render::Align;
use crate::theme::*;
use pn_base::{Rect, rect};

/// Levels of one channel in dBFS.
#[derive(Copy, Clone, Debug)]
pub struct Level {
    pub peak: f32,
    pub rms: f32,
    pub hold: f32,
    /// Held true peak, main meter only.
    pub true_peak: Option<f32>,
    pub over: bool,
}
impl Default for Level {
    fn default() -> Self {
        Level { peak: -100.0, rms: -100.0, hold: -100.0, true_peak: None, over: false }
    }
}
/// Meter dynamics of one channel: instant attack, fall of 20 dB in 1.7 s, hold 1.5 s.
#[derive(Copy, Clone, Debug)]
pub struct Ballistics {
    pub level: Level,
    held: f32,
    tp_held: f32,
    /// Keep the hold line until cleared.
    pub infinite: bool,
}
impl Default for Ballistics {
    fn default() -> Self {
        Ballistics { level: Level::default(), held: 0.0, tp_held: 0.0, infinite: false }
    }
}
impl Ballistics {
    const FALL: f32 = 20.0 / 1.7;
    /// Feed the block peak, the 300 ms RMS and optionally the true peak. Returns true while something still moves.
    pub fn feed(&mut self, peak: f32, rms: f32, true_peak: Option<f32>, over: bool, dt: f32) -> bool {
        let l = &mut self.level;
        l.peak = peak.max(l.peak - Self::FALL * dt);
        l.rms = rms;
        l.over |= over;
        if l.peak >= l.hold {
            l.hold = l.peak;
            self.held = 0.0;
        } else {
            self.held += dt;
            if self.held > 1.5 && !self.infinite {
                l.hold = l.peak.max(l.hold - Self::FALL * dt);
            }
        }
        if let Some(t) = true_peak {
            self.tp_held += dt;
            if t >= l.true_peak.unwrap_or(-100.0) || self.tp_held > 3.0 {
                l.true_peak = Some(t);
                self.tp_held = 0.0;
            }
        }
        l.peak > -70.0 || l.hold > -70.0
    }
    pub fn clear(&mut self) {
        self.level.over = false;
        self.level.hold = self.level.peak;
        self.level.true_peak = self.level.true_peak.map(|_| -100.0);
    }
}
/// Loudness bar beside the main meter.
#[derive(Copy, Clone, Debug)]
pub struct Loudness {
    pub momentary: f32,
    pub short: f32,
    pub target: Option<f32>,
}
/// Group of vertical bars.
pub struct Meter<'a> {
    cap: Caption<'a>,
    levels: &'a [Level],
    bar: f32,
    gap: f32,
    scale: bool,
    over_boxes: bool,
    lufs: Option<Loudness>,
}
impl<'a> Meter<'a> {
    pub fn new(cap: impl Into<Caption<'a>>, levels: &'a [Level]) -> Self {
        Meter { cap: cap.into(), levels, bar: 8.0, gap: 1.0, scale: false, over_boxes: true, lufs: None }
    }
    pub fn bar(mut self, w: f32, gap: f32) -> Self {
        self.bar = w;
        self.gap = gap;
        self
    }
    /// Scale numbers at the left (18 pt).
    pub fn scale(mut self) -> Self {
        self.scale = true;
        self
    }
    /// Without over boxes (track headers).
    pub fn plain(mut self) -> Self {
        self.over_boxes = false;
        self
    }
    /// Loudness bar at the right (12 pt).
    pub fn lufs(mut self, l: Loudness) -> Self {
        self.lufs = Some(l);
        self
    }
    /// Natural width.
    pub fn width(&self) -> f32 {
        let n = self.levels.len() as f32;
        n * self.bar + (n - 1.0).max(0.0) * self.gap + if self.scale { 18.0 } else { 0.0 } + if self.lufs.is_some() { 14.0 } else { 0.0 }
    }
    /// `clicked` on the over boxes: clear all.
    pub fn show(self, ui: &mut Ui, r: Rect) -> Response {
        let t = ui.theme;
        let r = ui.draw.snap_rect(r);
        let id = ui.make_id(self.cap.key);
        let o = ui.interact(r, id, Sense::CLICK);
        // Parts keep their widths; what is left over stays empty.
        let mut b = r.left_strip(self.width().min(r.w));
        let top = if self.over_boxes { b.cut_t(8.0) } else { b.cut_t(0.0) };
        if self.over_boxes {
            b.cut_t(1.0);
        }
        let (bottom, height) = (b.b(), b.h);
        let y = |db: f32| bottom - meter_pos(db) * height;
        if self.scale {
            let s = b.cut_l(18.0);
            let mut last = -100.0;
            for db in [0.0, -6.0, -12.0, -18.0, -24.0, -30.0, -40.0, -50.0, -60.0] {
                let ly = y(db);
                if ly - last < 13.0 {
                    continue;
                }
                last = ly;
                let n = if db == 0.0 { "0".into() } else { format!("{}", -db as i32) };
                ui.draw.text_in(rect(s.x - 2.0, (ly - 7.0).max(r.y - 2.0), 15.0, 14.0), &n, N10, t.text_3, Align::Right);
                ui.draw.rect(rect(s.r() - 2.0, ui.draw.snap(ly), 2.0, ui.draw.hair()), t.line_strong);
            }
        }
        let lufs = self.lufs.map(|l| (l, b.cut_r(12.0)));
        if lufs.is_some() {
            b.cut_r(2.0);
        }
        let mut x = b.x;
        for l in self.levels {
            let c = rect(x, b.y, self.bar, b.h);
            self.channel(ui, c, l);
            if self.over_boxes {
                ui.draw.rect(rect(x, top.y, self.bar, 8.0), if l.over { t.meter_clip } else { t.bg_scope });
            }
            x += self.bar + self.gap;
        }
        if let Some((l, c)) = lufs {
            let ly = |v: f32| c.b() - ((v + 59.0) / 54.0).clamp(0.0, 1.0) * c.h;
            ui.draw.rect(c, t.bg_scope);
            ui.draw.rect(rect(c.x, ly(l.momentary), c.w, c.b() - ly(l.momentary)), t.text_3);
            if l.short > -59.0 {
                ui.draw.rect(rect(c.x, ly(l.short) - 1.0, c.w, 2.0), t.text_1);
            }
            if let Some(g) = l.target {
                ui.draw.rect(rect(c.x, ui.draw.snap(ly(g)), 3.0, 1.0), t.ok);
                ui.draw.rect(rect(c.r() - 3.0, ui.draw.snap(ly(g)), 3.0, 1.0), t.ok);
            }
        }
        let val: Vec<String> = self
            .levels
            .iter()
            .map(|l| if l.peak <= -70.0 { "−∞".into() } else { crate::num!("{:.1}", l.peak).replace('-', "−") })
            .collect();
        let over = self.levels.iter().any(|l| l.over);
        ui.tooltip(&o, self.cap.text, None, Some(&val.join("  ")));
        ui.node(id, self.cap.key, r, Role::Meter, self.cap.text, |n| {
            n.value(format!("{} dBFS{}", val.join(" "), if over { " over" } else { "" }));
            n.min_hit = 4.0;
        });
        o
    }
    fn channel(&self, ui: &mut Ui, c: Rect, l: &Level) {
        let t = ui.theme;
        ui.draw.rect(c, t.bg_scope);
        let y = |db: f32| c.b() - meter_pos(db) * c.h;
        let zones = [
            (-100.0, -18.0, t.meter_lo, t.meter_lo_dim),
            (-18.0, -6.0, t.meter_mid, t.meter_mid_dim),
            (-6.0, -1.0, t.meter_hi, t.meter_hi_dim),
            (-1.0, 6.0, t.meter_clip, t.meter_clip_dim),
        ];
        // Peak part dim over the trough, RMS part at full color over it.
        for (level, full) in [(l.peak, false), (l.rms.min(l.peak), true)] {
            for (lo, hi, col, dim) in zones {
                if level > lo {
                    let (a, b) = (y(level.min(hi)), y(lo));
                    if b > a {
                        ui.draw.rect(rect(c.x, a, c.w, b - a), if full { col } else { dim });
                    }
                }
            }
        }
        if l.hold > -70.0 {
            ui.draw.rect(rect(c.x, ui.draw.snap(y(l.hold)), c.w, 2.0), t.meter_hold);
        }
        if let Some(tp) = l.true_peak.filter(|x| *x > -70.0) {
            ui.draw.rect(rect(c.cx(), ui.draw.snap(y(tp)), c.w * 0.5, 1.0), t.text_1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ballistics_fall_and_hold() {
        let mut b = Ballistics::default();
        b.feed(-6.0, -12.0, Some(-5.5), false, 0.01);
        assert_eq!(b.level.peak, -6.0);
        for _ in 0..170 {
            b.feed(-100.0, -100.0, None, false, 0.01);
        }
        // 20 dB in 1.7 s; the hold line started to fall after 1.5 s.
        assert!((b.level.peak + 26.0).abs() < 0.2, "{}", b.level.peak);
        assert!(b.level.hold < -6.0 && b.level.hold > -10.0);
        b.feed(0.5, -1.0, None, true, 0.01);
        assert!(b.level.over);
        b.clear();
        assert!(!b.level.over);
    }
}
