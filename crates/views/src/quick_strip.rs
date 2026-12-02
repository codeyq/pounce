//! The quick strip above the tracks (fast-overview): what is changed most of a clip, without the Inspector: transform, crop, speed, stabilisation, colour and
//! sound of the clips that are chosen, else of those under the playhead. The same parameters as everywhere else, in one line.
use crate::objects::Obj;
use crate::params::{Params, Table};
use crate::session::Session;
use pn_base::*;
use pn_model::*;
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("quick.group", "Quick strip", "快捷调整条"),
    ("quick.transform", "Transform", "变换"),
    ("quick.crop", "Crop", "裁切"),
    ("quick.speed", "Speed", "速度"),
    ("quick.stabilise", "Stabilise", "稳定"),
    ("quick.colour", "Colour", "颜色"),
    ("quick.sound", "Sound", "声音"),
    ("quick.no_clip", "Select a clip, or put the playhead on one", "请选择片段，或把播放头放在片段上"),
    ("quick.no_picture", "It has no picture", "它没有画面"),
    ("quick.no_sound", "It has no sound", "它没有声音"),
];
pub const H: f32 = 32.0;
const GROUPS: [(&str, &str, &str); 6] =
    [("transform", "quick.transform", "position"), ("crop", "quick.crop", "crop"), ("speed", "quick.speed", "speed"), ("stabilise", "quick.stabilise", "stabilize"), ("colour", "quick.colour", "wheel"), ("sound", "quick.sound", "volume")];
/// The parameters of each group, by the table that has them. (A name that its table does not have would be a field that nobody sees: the test below.)
const FIELDS: [(&str, Table, &[&str]); 6] = [
    ("transform", Table::Main, &["position", "zoom", "rotation", "opacity"]),
    ("crop", Table::Main, &["crop"]),
    ("speed", Table::Own, &["speed", "reverse"]),
    ("colour", Table::Main, &["exposure", "contrast", "saturation", "temp"]),
    ("sound", Table::Audio, &["volume", "pan"]),
    ("sound", Table::Own, &["fade_in", "fade_out"]),
];
pub fn shown(ui: &Ui) -> bool {
    ui.persist.bool("timeline/quick").unwrap_or(false)
}
pub fn toggle(ui: &mut Ui) {
    let on = !shown(ui);
    ui.persist.set_bool("timeline/quick", on);
    ui.relayout()
}
/// What it is about: the clips that are chosen, else the uppermost under the playhead and the sound linked to it.
fn clips(s: &Session) -> (Vec<ClipRef>, Vec<ClipRef>) {
    let Some(q) = s.seq() else { return Default::default() };
    let mut v: Vec<Id> = s.target_clips().iter().map(|c| c.id).collect();
    if v.is_empty() {
        let at = |t: &TrackRef| t.at(s.f.t).map(|x| x.1.clone());
        v.extend(q.video.iter().rev().filter(|t| !t.muted).find_map(at).or_else(|| q.audio.iter().find_map(at)).map(|c| c.id));
    }
    let links: Vec<Id> = v.iter().filter_map(|i| q.clip(*i)).map(|c| c.link).filter(|l| *l != 0).collect();
    let of = |list: &[TrackRef]| -> Vec<ClipRef> { list.iter().flat_map(|t| t.clips.iter()).filter(|c| v.contains(&c.id) || links.contains(&c.link)).cloned().collect() };
    (of(&q.video), of(&q.audio))
}
type Id = pn_base::Id;
pub fn show(ui: &mut Ui, s: &mut Session, r: Rect) {
    let t = ui.theme;
    ui.draw.rect(r, t.bg_panel);
    let hair = ui.draw.hair();
    ui.draw.rect(rect(r.x, r.b() - hair, r.w, hair), t.bg_app);
    ui.push_scope("quick");
    let mut c = r.inset2(8.0, 4.0);
    let items: Vec<Choice> = GROUPS.iter().map(|g| Choice::new(g.0, tr(g.1).text)).collect();
    let now = ui.persist.get("timeline/quick_group").unwrap_or("transform").to_string();
    let mut i = GROUPS.iter().position(|g| g.0 == now).unwrap_or(0);
    let w: f32 = items.iter().map(|x| ui.draw.text.width(x.text, T11.weight(500)) + 20.0).sum();
    let seg = c.cut_l(w.min(c.w * 0.5));
    if Segmented::new(Caption::keyed("group", tr("quick.group").text), &items).fill().at(seg).show(ui, &mut i).changed {
        ui.persist.set("timeline/quick_group", GROUPS[i].0)
    }
    c.cut_l(12.0);
    let (video, audio) = clips(s);
    let (pictures, sounds): (Vec<Obj>, Vec<Obj>) = (video.iter().map(|c| Obj::Clip(c.id)).collect(), audio.iter().map(|c| Obj::Clip(c.id)).collect());
    let empty = |ui: &mut Ui, c: Rect, key: &'static str| {
        ui.draw.text_elided(c, tr(key).text, T11, t.text_3, Align::Left, Elide::End);
        ui.node(pn_ui::prelude::Id::NONE, "why", c, Role::Text, tr(key).text, |_| {});
    };
    let key = match GROUPS[i].0 {
        _ if pictures.is_empty() && sounds.is_empty() => "quick.no_clip",
        "sound" if sounds.is_empty() && !pictures.is_empty() => "quick.no_sound",
        "sound" | "speed" => "",
        _ if pictures.is_empty() => "quick.no_picture",
        _ => "",
    };
    if !key.is_empty() {
        empty(ui, c, key);
        return ui.pop_scope();
    }
    match GROUPS[i].0 {
        g @ ("transform" | "crop") => _ = cells(ui, s, c, &pictures, g),
        "colour" => {
            let nodes: Vec<Obj> = video.iter().filter_map(|c| c.grade.as_ref().and_then(|g| g.nodes.first()).map(|n| Obj::Node(c.id, n.id))).collect();
            match nodes.is_empty() {
                // the first node is made by the command that grades
                true => {
                    let b = c.cut_l(140.0);
                    Button::cmd("grade.auto").at(b).show(ui);
                }
                false => _ = cells(ui, s, c, &nodes, "colour"),
            }
        }
        "sound" => _ = cells(ui, s, c, &sounds, "sound"),
        "stabilise" => {
            for id in ["clip.stabilize", "clip.unstabilize"] {
                let w = ui.draw.text.width(&ui.cmds.label(id), T11.weight(500)) + 44.0;
                let b = c.cut_l(w.min(c.w));
                Button::cmd(id).at(b).show(ui);
                c.cut_l(6.0);
            }
        }
        _ => {
            let w = cells(ui, s, c, if pictures.is_empty() { &sounds } else { &pictures }, "speed");
            c.cut_l(w);
            let b = c.cut_l(32.0f32.min(c.w));
            IconButton::cmd("clip.speed").at(b).show(ui);
        }
    }
    ui.pop_scope();
}
/// The parameters of a group in one line, as many as there is room for. The answer: how much room they take.
fn cells(ui: &mut Ui, s: &mut Session, mut c: Rect, objs: &[Obj], group: &str) -> f32 {
    let from = c.x;
    for (_, table, ids) in FIELDS.iter().filter(|f| f.0 == group) {
        let keep = |d: &ParamDef| ids.contains(&d.id);
        let p = if *table == Table::Own { Params::own(s, objs, keep) } else { Params::table(s, objs, *table, keep) };
        let Some(mut p) = p else { continue };
        for id in *ids {
            // (what these clips do not have: a still has no speed)
            let Some(i) = p.index(id) else { continue };
            let n = p.def(i).ty.comps() as f32;
            let w = (ui.draw.text.width(p.desc(i).name, T11) + 20.0 + n * 62.0).max(96.0);
            if c.w < w {
                break;
            }
            let r = c.cut_l(w);
            c.cut_l(10.0);
            let (d, v) = (p.desc(i), p.value(i));
            for a in ui.param_at(r, &d, &v, ParamLook::Strip) {
                p.act(i, a)
            }
        }
        p.apply(ui, s);
    }
    c.x - from
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Every parameter that a group names is in the table that it names, and every group that shows parameters names some.
    #[test]
    fn the_tables_have_what_the_groups_name() {
        for (group, table, ids) in FIELDS {
            assert!(GROUPS.iter().any(|g| g.0 == group), "{group}");
            let schema = match (group, table) {
                ("colour", Table::Main) => schemas::node(),
                (_, Table::Main) => schemas::clip_video(),
                (_, Table::Audio) => schemas::clip_audio(),
                _ => pn_commands::tools::objects::clip(),
            };
            let not: Vec<&&str> = ids.iter().filter(|id| schema.find(id).is_none()).collect();
            assert!(not.is_empty(), "{group}: its table has no {not:?}");
        }
        let without: Vec<&str> = GROUPS.iter().map(|g| g.0).filter(|g| FIELDS.iter().all(|f| f.0 != *g)).collect();
        assert_eq!(without, ["stabilise"], "(two commands)");
    }
}
