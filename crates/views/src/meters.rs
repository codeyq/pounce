//! Level meters beside the timeline (C-39, ED7): sample peak and RMS of the main output, true peak, loudness, phase.
use crate::audio;
use crate::session::Session;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;

pub const STRINGS: &[Entry] = &[
    ("meters.main", "Main output", "主输出"),
    ("meters.readout", "Peak readout", "峰值读数"),
    ("meters.infinite", "Keep the peak hold", "一直保持峰值"),
    ("meters.loudness", "Loudness bar", "响度条"),
    ("meters.clear", "Clear peaks and overs", "清除峰值与过载"),
    ("meters.phase", "Phase correlation", "相位相关"),
    ("meters.hint", "click shows the peaks, right-click for more", "点按显示峰值读数，右键更多"),
];
const READOUT: &str = "meters/readout";
const INFINITE: &str = "meters/infinite";
const LOUDNESS: &str = "meters/loudness";

pub struct Meters {
    /// Highest sample peak since the readout was cleared.
    max: [f32; 2],
    /// The same of all channels of a main output of more than two.
    most: f32,
    was_playing: bool,
}
impl Default for Meters {
    fn default() -> Self {
        Meters { max: [-120.0; 2], most: -120.0, was_playing: false }
    }
}
impl Meters {
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        // one set of levels for mixer, loudness and this (G-12)
        audio::frame(s, ui);
        let playing = s.f.playing || s.app.engine.source.is_playing();
        if playing && !self.was_playing {
            // a new take: the old peaks say nothing about it
            self.max = [-120.0; 2];
            self.most = -120.0;
        }
        self.was_playing = playing;
        let infinite = ui.persist.bool(INFINITE).unwrap_or(false);
        for (c, b) in s.audio.main.ch.iter_mut().enumerate() {
            b.infinite = infinite;
            self.max[c] = self.max[c].max(b.level.peak);
        }
        for b in &mut s.audio.bed.ch {
            b.infinite = infinite;
            self.most = self.most.max(b.level.peak);
        }
        let phase = s.audio.correlation;
        let lufs = Loudness { momentary: s.audio.loudness.momentary, short: s.audio.loudness.short_term, target: Some(audio::loud::target(s).0) };
        Panel::new("meters", tr("panel.meters")).show(ui, area, |ui| {
            let t = ui.theme;
            let mut r = ui.avail();
            let hair = ui.draw.hair();
            let readout = ui.persist.bool(READOUT).unwrap_or(false);
            let bar = ui.persist.bool(LOUDNESS).unwrap_or(true);
            r.cut_t(4.0);
            r.cut_b(4.0);
            if readout {
                let row = r.cut_t(14.0);
                // (two numbers have room there: of a bed it is the loudest of all)
                let bed = s.audio.bed.count() > 0;
                let n = if bed { vec![row] } else { row.cols2().to_vec() };
                for (c, cell) in n.into_iter().enumerate() {
                    let v = if bed { self.most } else { self.max[c] };
                    let col = if v >= -0.05 {
                        t.meter_clip
                    } else if v > -1.0 {
                        t.warn
                    } else {
                        t.text_2
                    };
                    ui.draw.text_in(cell, &audio::db_text(v, 1), N10, col, Align::Center);
                }
                r.cut_t(2.0);
            }
            // phase
            let mut low = r.cut_b(4.0);
            low = rect(low.x + 2.0, low.y, low.w - 4.0, low.h);
            ui.draw.rect(low, t.bg_scope);
            let mid = low.cx();
            let x = mid + phase.clamp(-1.0, 1.0) * low.w * 0.5;
            let (a, b) = (mid.min(x), mid.max(x));
            ui.draw.rect(rect(a, low.y, (b - a).max(1.0), low.h), if phase < -0.02 { t.err } else { t.text_2 });
            ui.draw.rect(rect(ui.draw.snap(mid), low.y, hair, low.h), t.line_strong);
            let phase = format!("{phase:+.2}").replace('-', "−");
            ui.node(Id::NONE, "phase", low, Role::Meter, tr("meters.phase").text, |n| {
                n.value(phase);
                n.min_hit = 4.0;
            });
            r.cut_b(4.0);
            let levels = s.audio.bars();
            let n = levels.len() as f32;
            // 6 pt stay free at the right, at the edge of the window
            let room = r.w - 6.0 - 18.0 - 2.0 - if bar { 14.0 } else { 0.0 };
            let mut m = Meter::new(Caption::keyed("main", tr("meters.main").text), &levels).bar((room / n - if n > 2.0 { 1.0 } else { 0.0 }).floor().clamp(if n > 2.0 { 3.0 } else { 6.0 }, 14.0), if n > 2.0 { 1.0 } else { 2.0 }).scale();
            if bar {
                m = m.lufs(lufs);
            }
            let w = m.width();
            let mr = rect((r.x + (r.w - w) * 0.5).min(r.r() - 6.0 - w).max(r.x).round(), r.y, w, r.h);
            let o = m.show(ui, mr);
            if o.hovered {
                ui.set_hint(tr("meters.hint").text);
            }
            if o.clicked {
                if ui.input.mouse.y < mr.y + 9.0 {
                    self.clear(s);
                } else {
                    ui.persist.set_bool(READOUT, !readout);
                    ui.relayout();
                }
            }
            let pick = ui.context_menu(&o, || {
                Menu::new()
                    .item("readout", tr("meters.readout").text)
                    .checked(readout)
                    .item("infinite", tr("meters.infinite").text)
                    .checked(infinite)
                    .item("loudness", tr("meters.loudness").text)
                    .checked(bar)
                    .sep()
                    .item("clear", tr("meters.clear").text)
                    .sep()
                    .cmds(&["audio.loudnessReset", "audio.monitorMute", "panel.loudness"])
            });
            match pick.as_deref() {
                Some("readout") => ui.persist.set_bool(READOUT, !readout),
                Some("infinite") => ui.persist.set_bool(INFINITE, !infinite),
                Some("loudness") => ui.persist.set_bool(LOUDNESS, !bar),
                Some("clear") => self.clear(s),
                _ => {}
            }
        });
    }
    fn clear(&mut self, s: &mut Session) {
        self.max = [-120.0; 2];
        self.most = -120.0;
        s.audio.clear_main();
    }
}
trait Halves {
    fn cols2(self) -> [Rect; 2];
}
impl Halves for Rect {
    fn cols2(self) -> [Rect; 2] {
        let w = (self.w * 0.5).floor();
        [rect(self.x, self.y, w, self.h), rect(self.x + w, self.y, self.w - w, self.h)]
    }
}
