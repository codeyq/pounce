//! The Inspector of gaps: how long they are, what closes or fills them.
use super::grid::{Grid, columns};
use crate::session::Session;
use crate::verbs::gap as verb;
use pn_ui::prelude::*;

/// Number while it is dragged.
#[derive(Default)]
struct Held(Option<i64>);

pub fn show(g: &mut Grid, ui: &mut Ui, s: &mut Session) {
    let v = verb::chosen(s);
    let (Some(first), Some(q)) = (v.first().copied(), s.seq().cloned()) else { return };
    let name = tr("gap.length").text;
    if g.plain(name) {
        g.shown += 1;
        let r = ui.alloc_fill(dim::ROW);
        let t = ui.theme;
        let (lr, vr) = columns(r);
        ui.draw.text_elided(lr, name, T11, t.text_3, Align::Left, Elide::End);
        let same = v.iter().all(|x| x.dur() == first.dur());
        let hid = ui.make_id("gap-held");
        let now = q.rate.to_frame_round(first.dur());
        let mut f = ui.state::<Held>(hid).0.unwrap_or(now);
        let o = Timecode::new(Caption::keyed("gap_length", name), TimeBase { rate: q.rate, drop: false, start: 0 }).font(N11).range(0, 1 << 40).at(rect(vr.x - 4.0, vr.y, 96.0, vr.h)).show(ui, &mut f);
        if !same && !o.held {
            ui.draw.text_in(rect(vr.x + 92.0, vr.y, (vr.w - 92.0).max(0.0), vr.h), tr("length.mixed").text, T11, t.text_3, Align::Left);
        }
        ui.state::<Held>(hid).0 = if o.cancelled || o.ended { None } else if o.held { Some(f) } else { None };
        if o.changed && o.ended && !o.cancelled && (f != now || !same) {
            verb::length(s, ui, &v, f, format!("{name} · {}", q.track_label(first.track)));
            ui.relayout();
        }
    }
    g.buttons(ui, &["gap.close", "gap.fill", "gap.fillSpeed", "gap.mark"]);
}
