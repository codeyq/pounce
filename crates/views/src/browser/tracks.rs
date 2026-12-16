//! Index, tracks: every track of the timeline as a row, in the order of the timeline. It is shown or hidden (heard or muted), and moved up or down; a click
//! chooses it, so that every verb of a track is there, a double-click opens it: its lanes.
use crate::objects::*;
use crate::session::Session;
use pn_model::*;
use pn_ui::i18n::trf;
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[pn_ui::i18n::Entry] = &[
    ("tracklist.title", "Tracks", "轨道"),
    ("tracklist.none", "No track has this name", "没有此名称的轨道"),
    ("tracklist.clips", "{n} clips", "{n} 个片段"),
    ("tracklist.hide", "Hide", "隐藏"),
    ("tracklist.show", "Show", "显示"),
    ("tracklist.mute", "Mute", "静音"),
    ("tracklist.unmute", "Unmute", "取消静音"),
    ("tracklist.up", "Move up", "上移"),
    ("tracklist.down", "Move down", "下移"),
    ("tracklist.end", "It is at the end of its kind", "已在同类轨道的末端"),
];

/// The tracks as the timeline shows them: pictures from the top one down, sound, subtitles.
pub fn order(q: &Sequence) -> Vec<TrackRef> {
    q.video.iter().rev().chain(&q.audio).chain(&q.subs).cloned().collect()
}
pub fn ui(ui: &mut Ui, s: &mut Session, area: Rect, q: &Sequence, search: &str) {
    let t = ui.theme;
    let find = search.trim().to_lowercase();
    let list: Vec<TrackRef> = order(q).into_iter().filter(|k| find.is_empty() || k.name.to_lowercase().contains(&find) || q.track_label(k.id).to_lowercase().contains(&find)).collect();
    if list.is_empty() {
        return EmptyState { icon: "filter", text: tr("tracklist.none").text, hint: "", cmds: &[] }.show(ui, area);
    }
    let (mut calls, mut opened) = (vec![], None);
    ui.push_scope("tracklist");
    VirtualList::new("tracklist", list.len(), dim::ROW).show(ui, area, |ui, n, r| {
        {
            let (k, mut r) = (&list[n], r);
            let label = q.track_label(k.id);
            let addr = format!("track:{label}");
            ui.push_scope(("row", k.id));
            let chosen = s.sub.contains(&Obj::Track(k.id)) || s.sel.contains(&Obj::Track(k.id));
            let id = ui.make_id("row");
            let o = ui.press_row("tracklist", r, id);
            let lit = ui.row_fill(r, chosen, o.hovered, false);
            ui.node(id, "row", r, Role::Row, &label, |nd| {
                nd.value(if k.muted { "off" } else { "on" }).flag(Flags::SELECTED, chosen);
            });
            if o.clicked {
                s.click(Obj::Track(k.id), None);
            }
            // its lanes, as by a double-click on its header (GT-1)
            if o.double_clicked {
                opened = Some(Obj::Track(k.id));
            }
            let ink = t.promote_if(if k.muted { t.text_3 } else { t.text_1 }, lit);
            r = r.inset2(6.0, 1.0);
            let (icon, name) = match (k.kind, k.muted) {
                (TrackKind::Audio, false) => ("volume", "tracklist.mute"),
                (TrackKind::Audio, true) => ("mute", "tracklist.unmute"),
                (_, false) => ("eye", "tracklist.hide"),
                (_, true) => ("eye_off", "tracklist.show"),
            };
            if IconButton::new(icon, Caption::keyed("shown", tr(name).text)).small().on(!k.muted).at(r.cut_l(22.0)).show(ui).clicked {
                calls.push(json!({"op": "set", "track": addr, "values": {"muted": !k.muted}, "label": format!("{} · {label}", tr(name).text)}));
            }
            r.cut_l(4.0);
            // up on the screen: a picture above, a sound or a subtitle before
            let own = q.list(k.kind);
            let i = own.iter().position(|x| x.id == k.id).unwrap_or(0);
            let picture = k.kind == TrackKind::Video;
            for (key, icon, up) in [("down", "chevron_down", false), ("up", "chevron_up", true)] {
                let to = if up == picture { (i + 1 < own.len()).then_some(i + 1) } else { i.checked_sub(1) };
                let name = if up { "tracklist.up" } else { "tracklist.down" };
                let why = if to.is_none() { Some(tr("tracklist.end").text) } else if k.locked { Some(tr("tl.locked").text) } else { None };
                let b = IconButton::new(icon, Caption::keyed(key, tr(name).text)).small().unavailable(why).at(r.cut_r(20.0)).show(ui);
                if let (true, Some(to)) = (b.clicked, to) {
                    calls.push(json!({"op": "move", "track": addr, "index": to, "label": format!("{} · {label}", tr(name).text)}));
                }
            }
            r.cut_r(6.0);
            let n = trf("tracklist.clips", &[("n", &k.clips.len().to_string())]);
            let w = ui.draw.text.width(&n, N10).ceil() + 4.0;
            if r.w > w + 90.0 {
                ui.draw.text_elided(r.cut_r(w), &n, N10, t.promote_if(t.text_3, lit), Align::Right, Elide::End);
            }
            ui.draw.text_elided(r.cut_l(30.0), &label, T11.weight(600), ink, Align::Left, Elide::End);
            if !k.name.is_empty() && k.name != label {
                ui.draw.text_elided(r, &k.name, T11, ink, Align::Left, Elide::End);
            }
            ui.pop_scope();
        }
    });
    ui.pop_scope();
    if let Some(o) = opened {
        crate::verbs::object::open_object(s, ui, &o)
    }
    for a in calls {
        s.run(ui, "track", a);
    }
}
