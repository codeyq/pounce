//! Every recording of the moment, beside each other (fast-synced-angles): what was recorded at the time of the clip under the playhead, by timecode; a press on one lays
//! it over the timeline from the playhead on. Each picture is looked at again when the playhead moves.
use super::trim::cells;
use crate::session::Session;
use pn_base::*;
use pn_model::{ProjectRef, SequenceRef};
use pn_engine::thumbs::Prio;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("synced.title", "Synced angles", "同步角度"),
    ("synced.none", "Nothing else was recorded at this time", "没有同时录制的其他素材"),
    ("synced.hint", "Press: lay it over the timeline from the playhead", "按下：从播放头起叠加到时间线"),
    ("synced.here", "shown here", "当前画面"),
    ("synced.label", "Synced angle · {name}", "同步角度 · {name}"),
];
/// What there is at a moment, worked out once for it.
#[derive(Default)]
pub struct Synced {
    /// The timeline and the project are held: others never have their place.
    key: Option<(SequenceRef, ProjectRef, Time)>,
    list: Vec<pn_commands::tools::by_code::Angle>,
}
impl Synced {
    pub fn show(&mut self, ui: &mut Ui, s: &mut Session, q: &SequenceRef, area: Rect) {
        let t = q.rate.snap_down(s.f.t);
        let same = self.key.as_ref().is_some_and(|k| std::sync::Arc::ptr_eq(&k.0, q) && std::sync::Arc::ptr_eq(&k.1, &s.f.p) && k.2 == t);
        if !same {
            (self.key, self.list) = (Some((q.clone(), s.f.p.clone(), t)), pn_commands::tools::by_code::angles(&s.f.p, q, t));
        }
        let th = ui.theme;
        if self.list.is_empty() {
            return EmptyState { icon: "multicam", text: tr("synced.none").text, hint: "", cmds: &[] }.show(ui, area);
        }
        let aspect = q.width.max(1) as f32 / q.height.max(1) as f32;
        let mut press = None;
        for (i, (x, b)) in self.list.iter().zip(cells(area.inset(8.0), self.list.len(), aspect)).enumerate() {
            let Some(m) = s.f.p.media.get(&x.media).cloned() else { continue };
            ui.draw.rect(b, th.bg_black);
            let px = (b.h * ui.draw.scale).ceil().clamp(64.0, 1080.0) as u32;
            if let Some(tex) = s.app.engine.thumbs.media_exactly(&s.f.p, &m, None, x.source, px, Prio::Visible) {
                let (w, h) = (tex.width() as f32, tex.height() as f32);
                let k = (b.w / w.max(1.0)).min(b.h / h.max(1.0));
                let r = rect(b.cx() - w * k * 0.5, b.cy() - h * k * 0.5, w * k, h * k);
                ui.draw.image(r, &tex, &ImageOpts { opaque: true, ..Default::default() });
            }
            let id = ui.make_id(("synced", i));
            let o = ui.interact(b, id, Sense::CLICK);
            if o.hovered {
                ui.set_hint(tr("synced.hint").text);
                ui.cursor(Cursor::Pointer);
            }
            if o.hovered || x.here {
                ui.draw.stroke(b, 0.0, 2.0, if x.here { th.accent } else { th.line_strong });
            }
            let name = if x.here { format!("{} · {}", m.name, tr("synced.here").text) } else { m.name.clone() };
            ui.plate(b.x + 6.0, b.y + 6.0, &name, T11);
            ui.node(id, ("synced", i), b, Role::GridItem, &m.name, |n| {
                n.value(format!("{:.3}", x.source.secs())).flag(Flags::CHECKED, x.here);
            });
            if o.clicked && !x.here {
                press = Some((x.media, m.name.clone()));
            }
        }
        if let Some((media, name)) = press {
            let label = trf("synced.label", &[("name", &name)]);
            s.run(ui, "place", json!({"mode": "synced_angle", "angle": format!("media:{media}"), "at": "playhead", "label": label}));
            ui.relayout();
        }
    }
}
