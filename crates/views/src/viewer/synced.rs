//! Every recording of the moment, beside each other (fast-synced-angles): what was recorded at the time of the clip under the playhead, by timecode. They play with the
//! programme, as the angles of a multicam clip do (`AngleFeed`); a press on one lays it over the timeline from the playhead on.
use super::angles::{badge, columns};
use super::picture::Painter;
use super::renders::{Renders, Want};
use crate::session::Session;
use pn_base::*;
use pn_commands::tools::by_code::{Angle, Moment, moment};
use pn_engine::angles::{AngleFeed, AngleStats, AngleView, Beside};
use pn_model::{ProjectRef, SequenceRef};
use pn_render::viewer::ViewerParams;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("synced.title", "Synced angles", "同步角度"),
    ("synced.none", "Nothing else was recorded at this time", "没有同时录制的其他素材"),
    ("synced.hint", "Press: lay it over the timeline from the playhead", "按下：从播放头起叠加到时间线"),
    ("synced.here", "shown here", "当前画面"),
    ("synced.label", "Synced angle · {name}", "同步角度 · {name}"),
];
const SLOT: u32 = 60;
/// Cells at most: there is room for no more of them.
const MOST: usize = 25;
/// What there is at a moment, worked out once for as long as it stays so.
#[derive(Default)]
pub struct Synced {
    /// The timeline and the project are held: others never have their place.
    of: Option<(SequenceRef, ProjectRef, Time)>,
    now: Option<(Moment, Arc<Beside>)>,
    painters: Vec<Painter>,
    used: usize,
    feed: Option<Arc<AngleFeed>>,
}
impl Synced {
    fn look(&mut self, s: &Session, q: &SequenceRef, t: Time) {
        let same = |k: &(SequenceRef, ProjectRef, Time)| Arc::ptr_eq(&k.0, q) && Arc::ptr_eq(&k.1, &s.f.p);
        if let Some(k) = self.of.as_ref().filter(|k| same(k)) {
            let on = match &self.now {
                Some((m, _)) => m.from <= t && t < m.to,
                None => k.2 == t,
            };
            if on {
                return;
            }
        }
        self.of = Some((q.clone(), s.f.p.clone(), t));
        let was = self.now.take();
        self.now = moment(&s.f.p, q, t).and_then(|mut m| {
            m.angles.truncate(MOST);
            let c = q.clip(m.clip)?;
            let list: Vec<(pn_base::Id, Time)> = m.angles.iter().map(|a| (a.media, a.source)).collect();
            // (what plays on is the same thing for the feed: its pictures are kept)
            let plays = |w: &(Moment, Arc<Beside>)| w.0.clip == m.clip && w.0.angles.iter().map(|a| a.media).eq(list.iter().map(|l| l.0)) && s.f.playing;
            let b = match was.filter(plays) {
                Some(w) => w.1,
                None => Arc::new(Beside::of(&s.f.p, c, c.source_time(t), &list)),
            };
            Some((m, b))
        });
    }
    pub fn show(&mut self, ui: &mut Ui, s: &mut Session, r: &Renders, q: &SequenceRef, area: Rect, base: &ViewerParams) {
        let t = q.rate.snap_down(s.f.t);
        self.look(s, q, t);
        let th = ui.theme;
        let Some((m, beside)) = self.now.clone().filter(|n| !n.0.angles.is_empty()) else {
            return EmptyState { icon: "multicam", text: tr("synced.none").text, hint: "", cmds: &[] }.show(ui, area);
        };
        let (Some(c), Some(inner)) = (q.clip(m.clip).cloned(), beside.project.seq(beside.seq).cloned()) else { return };
        let n = m.angles.len();
        self.used = self.used.max(n);
        self.painters.resize_with(n.max(self.painters.len()), Painter::default);
        let k = ui.draw.scale;
        let aspect = q.width.max(1) as f32 / q.height.max(1) as f32;
        let cols = columns(n);
        let rows = n.div_ceil(cols);
        let (gx, gy) = (cols as f32 - 1.0, rows as f32 - 1.0);
        let w = ((area.w - 16.0 - gx) / cols as f32).min((area.h - 16.0 - gy) / rows as f32 * aspect).max(8.0).floor();
        let h = (w / aspect).floor();
        let (x0, y0) = ((area.cx() - (w * cols as f32 + gx) * 0.5).round(), (area.cy() - (h * rows as f32 + gy) * 0.5).round());
        // playing: what the feed has for this frame; standing still: exact pictures
        let playing = s.f.playing && s.preview.is_none();
        let at = inner.rate.snap_down(c.source_time(t).max(Time::ZERO));
        let (px, py) = ((w * k) as u32, (h * k) as u32);
        let (mut live, mut stats) = (None, None);
        if playing {
            let feed = self.feed.get_or_insert_with(|| {
                let e = &s.app.engine;
                let f = AngleFeed::new(e.playback.clone(), e.frames.clone(), e.sound.assets.clone());
                let w = ui.waker();
                f.on_frame(move || w.wake());
                f
            });
            feed.show(AngleView { multicam: c.id, track: m.track, first: 0, count: n, w: px, h: py, ungraded: s.toggles.bypass, proxy: s.toggles.proxy, beside: Some(beside.clone()) });
            live = feed.current(q.rate.to_frame(s.f.t), s.playback().state().speed);
            stats = Some(feed.stats());
        }
        let mut press = None;
        for (i, x) in m.angles.iter().enumerate() {
            let b = rect(x0 + (i % cols) as f32 * (w + 1.0), y0 + (i / cols) as f32 * (h + 1.0), w, h);
            let Some(item) = s.f.p.media.get(&x.media).cloned() else { continue };
            ui.draw.rect(b, th.bg_black);
            let shot = live.as_ref().and_then(|f| f.shots.get(i)?.clone());
            if let Some(shot) = &shot {
                self.painters[i].draw(ui, shot, None, base, b, b);
            } else if let (false, Some(clip)) = (playing, inner.video.get(i).and_then(|k| k.at(at)).map(|x| x.1.id)) {
                let want = Want::Frame { project: beside.project.clone(), seq: beside.seq, t: at, w: px, h: py, only: Some(clip), ungraded: s.toggles.bypass, key: None, draft: true };
                if let Some(d) = r.get(SLOT + i as u32, want).0
                    && let Some(shot) = &d.shot
                {
                    self.painters[i].draw(ui, shot, None, base, b, b);
                }
            }
            let source = self.source(&c, t, x);
            let id = ui.make_id(("synced", i));
            let o = ui.interact(b, id, Sense::CLICK);
            if o.hovered {
                ui.set_hint(tr("synced.hint").text);
                ui.cursor(Cursor::Pointer);
            }
            if o.hovered || x.here {
                ui.draw.stroke(b, 0.0, 2.0, if x.here { th.accent } else { th.line_strong });
            }
            let name = if x.here { format!("{} · {}", item.name, tr("synced.here").text) } else { item.name.clone() };
            ui.plate(b.x + 6.0, b.y + 6.0, &name, T11);
            ui.node(id, ("synced", i), b, Role::GridItem, &item.name, |n| {
                n.value(num!("{:.3}", source.secs())).flag(Flags::CHECKED, x.here);
            });
            if o.clicked && !x.here {
                press = Some((x.media, item.name.clone()));
            }
        }
        if let Some(text) = stats.as_ref().and_then(badge) {
            let r = ui.plate(x0 + 4.0, y0 + h - 22.0, &text, T10);
            ui.node(pn_ui::core::Id::NONE, "synced.rate", r, Role::Text, &text, |n| {
                n.value(&text);
            });
        }
        if let Some((media, name)) = press {
            let label = trf("synced.label", &[("name", &name)]);
            s.run(ui, "place", json!({"mode": "synced_angle", "angle": format!("media:{media}"), "at": "playhead", "label": label}));
            ui.relayout();
        }
    }
    /// The time of a recording when the timeline is at `t`: as far on as the clip is since the moment was looked at.
    fn source(&self, c: &pn_model::Clip, t: Time, x: &Angle) -> Time {
        let from = self.of.as_ref().map_or(t, |o| o.2);
        x.source + (c.source_time(t) - c.source_time(from))
    }
    /// It is not seen any more: what it holds goes.
    pub fn forget(&mut self, r: &Renders) {
        for i in 0..std::mem::take(&mut self.used) {
            r.clear(SLOT + i as u32);
        }
        if let Some(f) = &self.feed {
            f.rest();
        }
    }
    /// What the grid does right now (agents, tests).
    pub fn stats(&self) -> Option<AngleStats> {
        self.feed.as_ref().map(|f| f.stats())
    }
}
