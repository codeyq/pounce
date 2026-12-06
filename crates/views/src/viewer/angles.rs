//! Angles of a multicam clip (6.11): the source half of Beside shows them all. They play with the programme, a click or a number cuts to one,
//! hovering previews it, plates name them, bars show what they hear. While they play, the grid says how many pictures a second it really shows.
use crate::session::Session;
use crate::viewer::picture::Painter;
use crate::viewer::renders::{Renders, Want};
use pn_base::*;
use pn_engine::angles::{AngleFeed, AngleStats, AngleView};
use pn_model::*;
use pn_render::viewer::ViewerParams;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("angles.page", "Angles {a} to {b} of {n}", "机位 {a}–{b}，共 {n}"),
    ("angles.rate", "Grid {fps} of {rate} fps", "网格 {fps} / {rate} fps"),
    ("angles.rate_tip", "The programme comes first: the grid shows every {n}. picture, as many as the decoders have left. Proxies make it faster.", "节目画面优先：网格每 {n} 帧更新一次，用解码器剩余的能力。使用代理会更快。"),
    ("angles.nothing", "Nothing recorded here", "此处没有录制"),
    ("angles.sound", "Sound", "仅声音"),
    ("angles.disabled", "Disabled", "已停用"),
    ("angles.cut_hint", "{key}: cut to this angle", "{key}：切到此机位"),
    ("angles.grid", "Angles at a time", "同时显示的机位"),
    ("angles.auto", "All", "全部"),
];
const SLOT: u32 = 32;
/// Cells of one page at most: the keys 1 to 9 reach the first nine, the grid may be as fine as 5 x 5.
const PAGE: usize = 25;
/// What a page can have; 0: as many as there are.
pub const GRIDS: [u8; 6] = [0, 2, 4, 9, 16, 25];
const BAR: f32 = 4.0;

#[derive(Default)]
pub struct Angles {
    painters: Vec<Painter>,
    used: usize,
    feed: Option<Arc<AngleFeed>>,
}
/// The multicam clip whose angles are shown: the target, while the playhead is in it, else what is seen at the playhead.
pub fn target(s: &Session) -> Option<ClipRef> {
    let here = |c: &ClipRef| c.kind == ClipKind::Multicam && c.start <= s.f.t && s.f.t < c.end();
    s.target_clip().filter(|c| here(c)).or_else(|| {
        // live cuts make new clips under the playhead while the one that was chosen ends
        let t = s.target_clip().filter(|c| c.kind == ClipKind::Multicam && s.f.playing)?;
        let (track, _) = s.track_of(t.id)?;
        track.at(s.f.t).map(|x| x.1.clone()).filter(|c| here(c) && c.sequence == t.sequence)
    })
}
/// Columns for `n` angles.
pub(super) fn columns(n: usize) -> usize {
    match n {
        0..=1 => 1,
        2..=4 => 2,
        5..=9 => 3,
        10..=16 => 4,
        _ => 5,
    }
}
/// One page of the grid.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Grid {
    pub pages: usize,
    pub first: usize,
    /// Angles on it.
    pub n: usize,
    pub cols: usize,
    /// Rows that there is room for.
    pub rows: usize,
}
impl Grid {
    /// `cells`: one of `GRIDS`; `all`: angles.
    pub fn of(cells: u8, all: usize, page: usize) -> Grid {
        let per = if cells == 0 { PAGE } else { cells as usize };
        let pages = all.div_ceil(per).max(1);
        let first = page.min(pages - 1) * per;
        let n = (all - first.min(all)).min(per);
        let cols = if cells == 0 { columns(n) } else { columns(per) };
        Grid { pages, first, n, cols, rows: if cells == 0 { n.div_ceil(cols).max(cols) } else { per.div_ceil(cols) } }
    }
}
/// What the grid says about itself while it plays; nothing when it shows every picture.
pub(super) fn badge(x: &AngleStats) -> Option<String> {
    let slow = x.angles > 0 && x.fps > 0.5 && (x.step > 1 || x.fps < x.rate * 0.9);
    slow.then(|| trf("angles.rate", &[("fps", &format!("{:.0}", x.fps)), ("rate", &format!("{:.0}", x.rate))]))
}
/// How many angles a page has. The page that shows the first one that was seen stays.
pub fn set_grid(s: &mut Session, cells: u8) {
    let at = |cells: u8, page: u32| page as usize * if cells == 0 { PAGE } else { cells as usize };
    let first = at(s.viewer.grid, s.viewer.grid_page);
    s.viewer.grid = cells;
    s.viewer.grid_page = (first / at(cells, 1).max(1)) as u32;
}
impl Angles {
    /// `cap`: the row above it, for what chooses the page and how many angles are on it.
    pub fn show(&mut self, ui: &mut Ui, s: &mut Session, r: &Renders, c: &Clip, cap: Rect, area: Rect, base: &ViewerParams) {
        let Some(q) = s.f.p.seq(c.sequence).cloned() else { return };
        let t = ui.theme;
        let k = ui.draw.scale;
        let all = q.video.len().max(q.audio.len());
        let grid = Grid::of(s.viewer.grid, all, s.viewer.grid_page as usize);
        s.viewer.grid_page = s.viewer.grid_page.min(grid.pages as u32 - 1);
        let Grid { first, n, cols, rows, .. } = grid;
        self.used = self.used.max(n);
        self.painters.resize_with(n.max(self.painters.len()), Painter::default);
        self.controls(ui, s, c, cap, &grid, all);
        let a = q.width.max(1) as f32 / q.height.max(1) as f32;
        // the largest cells that fit, one point apart
        let (gx, gy) = (cols as f32 - 1.0, rows as f32 - 1.0);
        let w = ((area.w - 16.0 - gx) / cols as f32).min((area.h - 16.0 - gy) / rows as f32 * a).max(8.0).floor();
        let h = (w / a).floor();
        let used_rows = n.div_ceil(cols) as f32;
        let (x0, y0) = ((area.cx() - (w * cols as f32 + gx) * 0.5).round(), (area.cy() - (h * used_rows + used_rows - 1.0) * 0.5).round());
        let at = q.rate.snap_down(c.source_time(s.f.t).max(Time::ZERO));
        // playing: what the feed has for this frame; standing still: exact pictures
        let playing = s.f.playing && s.preview.is_none();
        let track = s.track_of(c.id).map(|x| x.0.id);
        let mut live = None;
        if let (true, Some(track), Some(tl)) = (playing, track, s.seq().cloned()) {
            let feed = self.feed.get_or_insert_with(|| {
                let e = &s.app.engine;
                let f = AngleFeed::new(e.playback.clone(), e.frames.clone(), e.sound.assets.clone());
                let w = ui.waker();
                f.on_frame(move || w.wake());
                f
            });
            feed.show(AngleView {
                multicam: q.id,
                track,
                first,
                count: n,
                w: (w * k) as u32,
                h: (h * k) as u32,
                ungraded: s.toggles.bypass,
                proxy: s.toggles.proxy,
                beside: None,
            });
            live = feed.current(tl.rate.to_frame(s.f.t), s.playback().state().speed);
        }
        let levels = if playing { self.feed.as_ref().map(|f| f.levels()).unwrap_or_default() } else { vec![] };
        let stats = if playing { self.feed.as_ref().map(|f| f.stats()) } else { None };
        for i in 0..n {
            let angle = first + i;
            let b = rect(x0 + (i % cols) as f32 * (w + 1.0), y0 + (i / cols) as f32 * (h + 1.0), w, h);
            ui.draw.rect(b, t.bg_black);
            let name = pn_model::edit::angle_name(&q, angle);
            let name = if name.is_empty() { format!("{} {}", tr("viewer.angle").text, angle + 1) } else { format!("{}  {name}", angle + 1) };
            let here = q.video.get(angle).and_then(|k| k.at(at)).map(|x| x.1.clone());
            let off = q.video.get(angle).or(q.audio.get(angle)).is_some_and(|k| k.muted);
            let mut drawn = false;
            if let Some(f) = &live {
                if let Some(shot) = f.shots.get(i).and_then(|x| x.as_ref()) {
                    self.painters[i].draw(ui, shot, None, base, b, b);
                    drawn = true;
                }
            }
            if let (false, Some(x)) = (drawn, &here) {
                let want = Want::Frame {
                    project: s.f.p.clone(),
                    seq: q.id,
                    t: at,
                    w: (w * k) as u32,
                    h: (h * k) as u32,
                    only: Some(x.id),
                    ungraded: s.toggles.bypass,
                    key: None,
                    draft: true,
                };
                // a disabled angle is looked at only when it stands still
                if !playing && !off || !playing && c.angle as usize == angle {
                    if let Some(d) = r.get(SLOT + i as u32, want).0 {
                        if let Some(shot) = &d.shot {
                            self.painters[i].draw(ui, shot, None, base, b, b);
                        }
                    }
                }
            }
            if here.is_none() {
                let sound = q.audio.get(angle).and_then(|k| k.at(at)).is_some();
                let text = if sound { tr("angles.sound").text } else { tr("angles.nothing").text };
                if sound {
                    ui.draw.icon(rect(b.cx() - 10.0, b.cy() - 18.0, 20.0, 20.0), "waveform", 20.0, t.text_3);
                }
                ui.draw.text_in(rect(b.x, b.cy() + 4.0, b.w, 14.0), text, T10, t.text_3, Align::Center);
            } else if off {
                ui.draw.text_in(rect(b.x, b.cy() - 7.0, b.w, 14.0), tr("angles.disabled").text, T10, t.text_3, Align::Center);
            }
            // what it hears: -60 to 0 dB from the bottom up
            if let Some(l) = levels.get(i).filter(|l| **l > -60.0) {
                let x = ((l + 60.0) / 60.0).clamp(0.0, 1.0);
                let bar = rect(b.r() - BAR - 2.0, b.y + 2.0, BAR, b.h - 4.0);
                ui.draw.rect(bar, t.bg_well);
                let hh = (bar.h * x).round();
                ui.draw.rect(rect(bar.x, bar.b() - hh, bar.w, hh), if *l > -1.0 { t.err } else { t.ok });
            }
            ui.plate(b.x + 4.0, b.b() - 22.0, &name, T10);
            let id = ui.make_id(("angle", angle));
            let o = ui.press_row("angles", b, id);
            let on = c.angle as usize == angle;
            if on {
                ui.draw.stroke(b, 0.0, 2.0, t.accent);
            } else if o.hovered {
                ui.draw.stroke(b, 0.0, 1.0, t.sel_edge);
            }
            if angle < 9 {
                ui.tooltip(&o, &trf("angles.cut_hint", &[("key", &(angle + 1).to_string())]), None, None);
            }
            let picture = q.video.get(angle).is_some_and(|k| !k.clips.is_empty());
            // playing, one click is a cut: there is no time for two
            if (o.double_clicked || o.clicked && s.f.playing) && !on && picture {
                crate::verbs::multicam::cut_to(s, ui, c, angle, &name);
            } else if o.hovered && !on && picture && !s.f.playing {
                let a = json!({"op": "switch", "clip": format!("clip:{}", c.id), "at": "playhead", "angle": angle, "cut": false, "av": "video"});
                s.hover_preview(ui, &name, &format!("angle.{angle}"), "multicam", a);
            }
            ui.node(id, ("angle", angle), b, Role::Button, &name, |x| {
                x.flag(Flags::SELECTED, on);
            });
        }
        if let Some(x) = stats {
            if let Some(text) = badge(&x) {
                let b = rect(x0, y0, w * cols as f32 + gx, 20.0);
                let r = ui.plate(b.x + 4.0, b.y + 4.0, &text, T10);
                let id = ui.make_id("angles.rate");
                let o = ui.interact(r, id, Sense::HOVER);
                ui.tooltip(&o, &trf("angles.rate_tip", &[("n", &x.step.max(1).to_string())]), None, None);
                ui.node(id, "angles.rate", r, Role::Text, &text, |n| {
                    n.value(&text);
                });
            }
        }
    }
    /// The name of the clip; the pages, how many angles a page has, and the whole display.
    fn controls(&self, ui: &mut Ui, s: &mut Session, c: &Clip, cap: Rect, g: &Grid, all: usize) {
        let t = ui.theme;
        let mut row = cap.inset2(8.0, 0.0);
        IconButton::cmd("multicam.fullScreen").small().at(row.cut_r(22.0).mid_strip(dim::CTL_S)).show(ui);
        row.cut_r(6.0);
        let names = GRIDS.map(|n| if n == 0 { tr("angles.auto").text.to_string() } else { n.to_string() });
        let items: Vec<Choice> = names.iter().map(|n| Choice::new("", n)).collect();
        let mut i = GRIDS.iter().position(|x| *x == s.viewer.grid).unwrap_or(0);
        let d = row.cut_r(64.0).mid_strip(dim::CTL_S);
        if Dropdown::new(Caption::keyed("angles.grid", tr("angles.grid").text), &items).at(d).show(ui, &mut i).changed {
            set_grid(s, GRIDS[i.min(GRIDS.len() - 1)]);
            ui.relayout();
        }
        row.cut_r(6.0);
        if g.pages > 1 {
            IconButton::cmd("multicam.nextPage").small().at(row.cut_r(22.0).mid_strip(dim::CTL_S)).show(ui);
            let text = trf("angles.page", &[("a", &(g.first + 1).to_string()), ("b", &(g.first + g.n).to_string()), ("n", &all.to_string())]);
            let w = ui.draw.text.width(&text, T10).ceil() + 8.0;
            let b = row.cut_r(w);
            ui.draw.text_in(b, &text, T10, t.text_2, Align::Center);
            ui.node(pn_ui::core::Id::NONE, "angles.page", b, Role::Text, &text, |n| {
                n.value(&text);
            });
            IconButton::cmd("multicam.previousPage").small().at(row.cut_r(22.0).mid_strip(dim::CTL_S)).show(ui);
            row.cut_r(6.0);
        }
        ui.draw.text_elided(row, crate::objects::clip_name(c), T11, t.text_2, Align::Left, Elide::Middle);
    }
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grids_are_square() {
        assert_eq!([1, 2, 4, 5, 9, 10, 16, 25].map(columns), [1, 2, 2, 3, 3, 4, 4, 5]);
    }
    #[test]
    fn pages_have_what_was_chosen() {
        let of = |cells, all, page| {
            let g = Grid::of(cells, all, page);
            (g.pages, g.first, g.n, g.cols, g.rows)
        };
        assert_eq!(of(0, 3, 0), (1, 0, 3, 2, 2));
        assert_eq!(of(0, 30, 1), (2, 25, 5, 3, 3));
        assert_eq!(of(2, 5, 1), (3, 2, 2, 2, 1));
        assert_eq!(of(2, 5, 2), (3, 4, 1, 2, 1));
        assert_eq!((of(4, 4, 0), of(9, 30, 3)), ((1, 0, 4, 2, 2), (4, 27, 3, 3, 3)));
        assert_eq!((of(16, 30, 1), of(25, 30, 9)), ((2, 16, 14, 4, 4), (2, 25, 5, 5, 5)));
        assert_eq!(of(9, 0, 0), (1, 0, 0, 3, 3));
    }
    #[test]
    fn the_badge_tells_what_is_shown() {
        let x = AngleStats { angles: 4, rate: 60.0, fps: 59.6, step: 1, ..Default::default() };
        assert!(badge(&x).is_none(), "every picture: nothing to tell");
        assert!(badge(&AngleStats { fps: 29.8, step: 2, ..x.clone() }).unwrap().contains("30"));
        assert!(badge(&AngleStats { fps: 50.0, ..x.clone() }).is_some(), "late pictures count");
        assert!(badge(&AngleStats { fps: 0.0, step: 4, ..x }).is_none());
    }
}
