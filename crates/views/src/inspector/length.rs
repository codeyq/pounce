//! The length of clips as a number: typed ("48f", "+12f", "2s", a timecode), dragged, the same for all that are selected; the speed stays, or
//! the source range does.
use super::grid::{Grid, columns};
use crate::objects::*;
use crate::session::Session;
use pn_base::*;
use pn_model::ClipRef;
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[pn_ui::i18n::Entry] = &[
    ("length.keep_speed", "Keep the speed", "保持速度"),
    ("length.keep_source", "Keep the source range", "保持源范围"),
    ("length.mixed", "Different", "不同"),
];
/// Number while it is dragged.
#[derive(Default)]
struct Held(Option<i64>);
const KEEP: &str = "inspector/length/source";

pub fn row(g: &mut Grid, ui: &mut Ui, s: &mut Session, objs: &[Obj]) {
    let name = tr("clip.duration").text;
    let v: Vec<ClipRef> = objs.iter().filter_map(|o| if let Obj::Clip(i) = o { s.clip_ref(*i).cloned() } else { None }).collect();
    let Some(first) = v.first().cloned() else { return };
    if !g.plain(name) {
        return;
    }
    g.shown += 1;
    let r = ui.alloc_fill(dim::ROW);
    if !ui.builds(r) {
        return;
    }
    let t = ui.theme;
    let rate = s.rate();
    let (lr, vr) = columns(r);
    ui.draw.text_elided(lr, name, T11, t.text_3, Align::Left, Elide::End);
    let same = v.iter().all(|c| c.dur == first.dur);
    let source = ui.persist.bool(KEEP).unwrap_or(false);
    let hid = ui.make_id("length-held");
    let now = rate.to_frame_round(first.dur);
    let mut f = ui.state::<Held>(hid).0.unwrap_or(now);
    let mut box_ = vr;
    let icon = box_.cut_r(18.0);
    let o = Timecode::new(Caption::keyed("length", name), TimeBase { rate, drop: false, start: 0 }).font(N11).range(1, 1 << 40).at(rect(box_.x - 4.0, box_.y, 96.0, box_.h)).show(ui, &mut f);
    if !same && !o.held {
        ui.draw.text_in(rect(box_.x + 92.0, box_.y, (box_.w - 92.0).max(0.0), box_.h), tr("length.mixed").text, T11, t.text_3, Align::Left);
    }
    let b = IconButton::new(if source { "speed" } else { "trim_tail" }, if source { tr("length.keep_source") } else { tr("length.keep_speed") }).menu().at(icon).show(ui);
    let pick = ui.menu_button(&b, || {
        Menu::new().item("speed", tr("length.keep_speed").text).checked(!source).item("source", tr("length.keep_source").text).checked(source)
    });
    if let Some(p) = pick {
        ui.persist.set_bool(KEEP, p == "source");
        ui.relayout();
    }
    ui.state::<Held>(hid).0 = if o.cancelled || o.ended { None } else if o.held { Some(f) } else { None };
    if o.changed && o.ended && !o.cancelled && (f != now || !same) {
        let l = match &v[..] {
            [c] => format!("{name} · {}", crate::objects::clip_name(c)),
            _ => format!("{name} · {}", trf("desk.n_clips", &[("n", &v.len().to_string())])),
        };
        let a = json!({"op": "set", "clips": v.iter().map(|c| format!("clip:{}", c.id)).collect::<Vec<_>>(), "length": format!("{f}f"), "keep": if source { "source" } else { "speed" }, "label": l});
        s.run(ui, "duration", a);
        ui.relayout();
    }
}
