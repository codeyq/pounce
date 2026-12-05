//! A gapless timeline as it is seen (edit-gapless): its first video track is the primary storyline, a band of its own whose header says so, and
//! every clip that is connected to a clip of it hangs on that clip by a line from its beginning, with a point where it hangs. In a timeline of
//! tracks nothing of it is drawn, and nothing more is looked at than `Sequence::gapless`.
use super::clip::{Cx, Vis};
use super::prelude::*;
use pn_ui::i18n::Entry;

pub const STRINGS: &[Entry] = &[
    ("tl.storyline", "Primary storyline", "主线"),
    ("tl.connected_to", "Connected to {name}", "连接到 {name}"),
];
/// The track is the primary storyline of its timeline.
pub fn is(seq: &Sequence, track: Id) -> bool {
    seq.gapless && seq.video.first().is_some_and(|t| t.id == track)
}
/// Lines from connected clips to their anchors, over the lanes and the clips between them; the line of a clip that is chosen, or whose anchor is,
/// or that is under the pointer, is as bright as a chosen clip's edge.
pub fn connections(ui: &mut Ui, cx: &Cx, vis: &[Vis]) {
    let q = cx.seq;
    if !q.gapless {
        return;
    }
    let Some(main) = q.video.first() else { return };
    let Some(l1) = cx.g.lane_of(main.id) else { return };
    let t = ui.theme;
    let w = (2.0 * ui.draw.hair()).max(1.0);
    let area = cx.g.tracks();
    ui.draw.push_clip(area);
    for v in vis.iter().filter(|v| v.c.connected.to != 0 && v.lane < cx.g.lanes.len()) {
        // (one on a locked track may have been left behind: it hangs on nothing)
        let base = |c: &Clip| c.start - c.key_origin;
        let Some(anchor) = main.clips.iter().find(|a| a.id == v.c.connected.to && base(a) + v.c.connected.at == base(&v.c)) else { continue };
        let l = &cx.g.lanes[v.lane];
        // pictures lie above the storyline, sounds below it
        let above = l.kind != TrackKind::Audio;
        let x = cx.g.ax.x(v.c.start) + w * 0.5;
        let (y0, y1) = if above { (v.r.b(), l1.r.y) } else { (v.r.y, l1.r.b()) };
        let lit = v.selected || cx.selected(anchor.id) || cx.hover == Some(v.c.id);
        let ink = if lit { t.sel_edge } else { t.text_4 };
        if ui.draw.enabled {
            ui.draw.line_butt(vec2(x, y0), vec2(x, y1), w, ink);
            ui.draw.circle(vec2(x, if above { y1 + 3.0 } else { y1 - 3.0 }), 2.5, ink);
        }
        if ui.recording() {
            let r = rect(x - 2.0, y0.min(y1), 4.0, (y1 - y0).abs()).intersect(&area);
            let name = pn_ui::prelude::trf("tl.connected_to", &[("name", crate::objects::clip_name(&anchor))]);
            ui.node(pn_ui::prelude::Id::NONE, ("connection", v.c.id), r, Role::Custom, &name, |n| {
                n.addr = format!("clip:{}", v.c.id);
                n.value(format!("clip:{}", anchor.id));
                n.min_hit = 1.0;
            });
        }
    }
    ui.draw.pop_clip();
}
