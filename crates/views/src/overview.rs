//! Overview strip (6.9): the whole timeline as an axis; its visible range is a handle.
use crate::session::{Session, TimelineView};
use crate::verbs::time::marks;
use crate::viewer::transport::base;
use pn_base::*;
use pn_model::LabelColor;
use pn_model::*;
use pn_ui::core::Id as Wid;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use crate::objects::{Obj, ObjDrag};
use crate::timeline::drop;
use crate::verbs::cut::{Part, import_then_place, placed};
use pn_ui::i18n::trf;
use serde_json::{Value, json};
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("overview.insert", "Insert at {t}", "在 {t} 插入"),
    ("overview.nearest", "Insert at the nearest cut, {t}", "在最近的剪辑点 {t} 插入"),
];
pub const HEIGHT: f32 = 18.0;
/// Rows that fit.
const ROWS: usize = 6;

#[derive(Default)]
pub struct Overview {
    /// What the rows were made from.
    made: Option<SequenceRef>,
    rows: Vec<OverviewRow>,
    markers: Vec<(i64, Color)>,
    len: i64,
}
/// What is dragged onto the overview lands at the cut that is nearest to the pointer, and what follows makes room (⇧: at that very frame): `place` with
/// nearest_insert. Files come into the project first.
pub fn drops(ui: &mut Ui, s: &mut Session, q: &SequenceRef, r: Rect, len: i64) {
    let mut objs: Vec<Obj> = vec![];
    let mut dropped = false;
    let becomes = |s: &Session, o: &Obj| matches!(o, Obj::File(_)) || drop::arg_of(s, o).is_some();
    if let Some(x) = ui.drop_target::<ObjDrag>(r, |o| o.0.iter().any(|o| matches!(o, Obj::Media(_) | Obj::File(_) | Obj::Timeline(_) | Obj::Preset(_)))) {
        if x.over {
            (objs, dropped) = (x.payload.0.clone(), x.dropped)
        }
    } else if let Some(f) = ui.files_over(r) {
        crate::browser::take_files(ui);
        dropped = f.dropped;
        objs = f.paths.iter().map(|p| Obj::File(p.to_string_lossy().as_ref().into())).collect();
    }
    objs.retain(|o| becomes(s, o));
    if objs.is_empty() || len <= 0 || r.w < 1.0 {
        return;
    }
    let x = ui.input.mouse.x.clamp(r.x, r.r());
    let frame = (((x - r.x) / r.w) as f64 * len as f64).round().clamp(0.0, len as f64) as i64;
    let exact = pn_ui::prelude::grammar::careful(ui.input.mods);
    let at = if exact { frame } else { nearest(q, frame) };
    let tc = q.rate.timecode(at + q.rate.to_frame(q.start_tc), q.drop_frame);
    let t = ui.theme;
    ui.draw.rect(rect(r.x + (at as f64 / len as f64 * r.w as f64) as f32 - 1.0, r.y, 2.0, r.h), t.text_1);
    ui.drag_plate(&trf(if exact { "overview.insert" } else { "overview.nearest" }, &[("t", &tc)]), false);
    if !dropped {
        return;
    }
    let (mode, label) = (if exact { "insert" } else { "nearest_insert" }, format!("{} · {}", tr("tl.insert"), objs.iter().map(|o| s.name(o)).next().unwrap_or_default()));
    let args: Vec<Value> = objs.iter().map(|o| drop::arg_of(s, o).unwrap_or(Value::Null)).collect();
    let mut a = json!({"sources": args, "mode": mode, "at": format!("{frame}f"), "label": label});
    if args.iter().any(Value::is_null) {
        let parts = objs.iter().zip(args).map(|(o, v)| if let Obj::File(f) = o { Part::File(std::path::PathBuf::from(&**f)) } else { Part::Arg(v) }).collect();
        a["sources"] = json!([{}]);
        let name = objs.iter().map(|o| s.name(o)).next().unwrap_or_default();
        import_then_place(s, ui, name, parts, a, None);
    } else if let Some(o) = s.run(ui, "place", a) {
        drop::take_clips(s, &placed(&o.json))
    }
}
/// The beginning or end of a clip on an open target track that is nearest to a frame, as `place` finds it.
fn nearest(q: &Sequence, frame: i64) -> i64 {
    let open = |l: &[TrackRef]| l.iter().find(|t| t.target && !t.locked).map(|t| t.id);
    let own: Vec<pn_base::Id> = [open(&q.video), open(&q.audio)].into_iter().flatten().collect();
    q.rate.to_frame_round(pn_commands::nearest::cut(q, q.rate.from_frame(frame), &own))
}
/// Colour of a kind of clip.
pub(crate) fn head(c: &Clip, audio: bool) -> Color {
    if c.label != LabelColor::None {
        if let Some(l) = serde_json::to_value(c.label).ok().and_then(|v| LABELS.iter().find(|l| v == l.id)) {
            return l.head;
        }
    }
    let k = match c.kind {
        _ if audio => CLIP_AUDIO,
        ClipKind::Title => CLIP_TITLE,
        ClipKind::Generator => CLIP_GENERATOR,
        ClipKind::Adjustment => CLIP_ADJUSTMENT,
        ClipKind::Compound | ClipKind::Comp => CLIP_COMPOUND,
        ClipKind::Multicam => CLIP_MULTICAM,
        ClipKind::Media => CLIP_VIDEO,
    };
    k.head
}
impl Overview {
    /// Under the viewer (Color page): the strip alone.
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        self.strip(ui, s, area, 0.0);
    }
    /// Under the tracks: `corner` is the width of the track headers, where the duration stands.
    pub fn strip(&mut self, ui: &mut Ui, s: &mut Session, area: Rect, corner: f32) {
        let t = ui.theme;
        let mut r = ui.draw.snap_rect(rect(area.x, area.y, area.w, area.h.min(HEIGHT)));
        ui.draw.rect(r, t.bg_well);
        let Some(q) = s.seq().cloned() else { return };
        if corner > 0.0 {
            let c = r.cut_l(corner.min(r.w));
            ui.draw.rect(c, t.bg_panel);
            let d = q.rate.timecode(q.rate.to_frame_round(q.duration()), q.drop_frame);
            ui.draw.text_in(c.inset2(8.0, 0.0), &d, N10, t.text_3, Align::Right);
            ui.node(Wid::NONE, "overview.duration", c, Role::Text, tr("viewer.timeline_duration").text, |n| {
                n.value(d.clone());
            });
        }
        if r.w < 24.0 {
            return;
        }
        self.refresh(t, &q);
        let fps = q.rate.fps().max(1e-6);
        let width = if s.tl.width > 1.0 { s.tl.width } else { r.w };
        let view = View { x: s.tl.origin.secs() * fps, y: 0.0, zx: (s.tl.scale / fps).max(1e-9), zy: 1.0 };
        let (i, o) = marks(s, crate::session::Axis::Timeline);
        let f = |t: Time| q.rate.to_frame(t);
        let m = (i.is_some() || o.is_some()).then(|| (i.map_or(0, f), o.map_or(self.len, f)));
        let head = f(s.playback().position());
        let w = pn_ui::prelude::Overview { base: base(&q), len: self.len, rows: &self.rows, markers: &self.markers, marks: m, head, view, width };
        let out = w.show(ui, "overview", r);
        drops(ui, s, &q, r, self.len);
        if let Some(k) = out.seek {
            if k.phase.starts() {
                s.push_back();
            }
            let last = (q.frame_count() - 1).max(0);
            s.place_playhead(q.rate.from_frame((k.frame.floor() as i64).clamp(0, last)), k.phase != EditPhase::Once);
        }
        if let Some((x, ppf)) = out.view {
            s.tl.origin = Time::from_secs(x.max(0.0) / fps);
            s.tl.scale = ppf * fps;
            ui.repaint();
        }
        if ui.over(r) && ui.command("view.fit") {
            fit(&mut s.tl, &q, width);
            ui.relayout();
        }
    }
    fn refresh(&mut self, t: &Theme, q: &SequenceRef) {
        if self.made.as_ref().is_some_and(|m| Arc::ptr_eq(m, q)) {
            return;
        }
        self.made = Some(q.clone());
        self.len = q.frame_count().max(1);
        // video above audio; the lowest of each kind when there are more than fit
        let audio = q.audio.len().min(ROWS.saturating_sub(q.video.len().min(ROWS / 2)));
        let video = q.video.len().min(ROWS - audio);
        let row = |k: &TrackRef, audio: bool| {
            let mut blocks: Vec<(i64, i64, Color)> = vec![];
            for c in &k.clips {
                let (a, b, ink) = (q.rate.to_frame(c.start), q.rate.to_frame(c.end()), head(c, audio));
                // neighbours of one colour are one block
                match blocks.last_mut() {
                    Some(l) if l.1 == a && l.2 == ink && k.clips.len() > 400 => l.1 = b,
                    _ => blocks.push((a, b, ink)),
                }
            }
            OverviewRow { blocks }
        };
        self.rows = q.video[..video].iter().rev().map(|k| row(k, false)).chain(q.audio[..audio].iter().map(|k| row(k, true))).collect();
        self.markers = q
            .markers
            .iter()
            .filter(|m| !m.off)
            .map(|m| {
                let c = serde_json::to_value(m.color).ok().and_then(|v| LABELS.iter().find(|l| v == l.id)).map_or(t.text_2, |l| l.chip(t));
                (q.rate.to_frame(m.t), c)
            })
            .collect();
    }
}
/// The whole timeline in `width` points.
pub fn fit(v: &mut TimelineView, q: &Sequence, width: f32) {
    let d = q.duration().secs().max(q.rate.frame_dur().secs() * 8.0);
    v.origin = Time::ZERO;
    v.scale = (width as f64 - 16.0).max(40.0) / d;
}
