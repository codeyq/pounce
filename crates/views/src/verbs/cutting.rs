//! The cutting room's own commands: tracks put in order, and what else is done to a timeline as a whole.
use super::acts;
use crate::objects::{Kind, Obj};
use crate::session::{Axis, Session};
use pn_base::{Id, Time};
use pn_model::*;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::{CmdPhase, Toast, ToastKind, Ui, tr};
use serde_json::{Value, json};

pub const STRINGS: &[Entry] = &[
    ("cutting.no_pictures", "There are no clips on tracks of pictures", "画面轨道上没有片段"),
    ("cutting.moved", "On other tracks: {n}", "{n} 个片段换了轨道"),
    ("cutting.removed", "{t} removed", "已移除 {t}"),
    ("cutting.kept", "{t} kept: something is set on it", "保留 {t}：上面有设置"),
    ("cutting.in_order", "The tracks are in order already", "轨道已经整理好"),
    ("cutting.no_empty", "There are no empty tracks", "没有空轨道"),
    ("menu.roles", "Roles", "角色"),
    ("menu.flags_roles", "Flags and roles", "旗标与角色"),
    ("menu.annotate", "Annotate", "画面批注"),
    ("cutting.no_shot", "Select a clip with a picture", "请选择有画面的片段"),
    ("cutting.not_here", "The playhead is not in this clip", "播放头不在该片段中"),
    ("cutting.limited", "The face is so near to the edge of the picture that it stays beside its place", "人脸太靠近画面边缘，无法移到预定位置"),
    ("cutting.no_code", "The source has no timecode", "源素材没有时间码"),
    ("cutting.painting", "Drag in the source: what is passed over is placed at its timecode", "在源素材中拖动：经过的部分按时间码叠入"),
    ("draft.outside", "{name} uses media in other folders: link them?", "“{name}”用到了其他文件夹里的媒体，要链接吗？"),
    ("draft.outside_body", "The draft names files in these folders:", "草稿提到了这些文件夹中的文件："),
    ("draft.link", "Link media", "链接媒体"),
    ("draft.leave", "Leave offline", "保持离线"),
    ("media.watched", "{name} is watched: what is written into it is imported when it is whole", "正在监视 {name}：写入完成的文件会自动导入"),
    ("cutting.no_role", "The clip has no role", "该片段没有角色"),
    ("cutting.role", "Role {role} · {n}", "角色 {role} · {n}"),
];
const ROLES: [&str; 9] = ["role.dialogue", "role.music", "role.sfx", "role.ambience", "role.broll", "role.titles", "role.none", "role.select", "role.solo"];
/// What a role is called in the interface.
pub fn role_name(id: &str) -> String {
    roles::built_in(id).map_or_else(|| id.to_string(), |r| pn_ui::i18n::pick(r.en, r.zh).to_string())
}
/// The clips that are meant, with their roles.
fn with_roles(s: &Session) -> Vec<(Id, String)> {
    s.target_clips().iter().filter_map(|c| s.track_of(c.id).map(|(t, c)| (c.id, roles::of(t, c).to_string()))).collect()
}
/// All clips of the timeline that have one of the roles of those that are meant.
fn of_same_role(s: &Session) -> Vec<Id> {
    let Some(q) = s.seq() else { return vec![] };
    let mine: Vec<String> = with_roles(s).into_iter().map(|x| x.1).filter(|r| !r.is_empty()).collect();
    q.tracks().flat_map(|t| t.clips.iter().filter(|c| mine.iter().any(|r| roles::same(r, roles::of(t, c)))).map(|c| c.id)).collect()
}
const DRAW: [&str; 6] = ["annotate.arrow", "annotate.line", "annotate.ellipse", "annotate.rectangle", "annotate.stroke", "annotate.clear"];
const TRACKS: [&str; 4] = ["tracks.lowest", "tracks.compact", "tracks.byKind", "tracks.removeEmpty"];

pub fn update(s: &mut Session, ui: &mut Ui) {
    let q = s.seq().cloned();
    let some = match &q {
        None => Err(tr("reason.no_timeline").text),
        Some(q) if q.video.iter().all(|t| t.clips.is_empty()) => Err(tr("cutting.no_pictures").text),
        _ => Ok(()),
    };
    for id in &TRACKS[..3] {
        ui.cmds.enable(id, some);
    }
    let shot = s.target_clips().into_iter().find(|c| s.track_of(c.id).is_some_and(|f| f.0.kind == TrackKind::Video));
    let closer = match &shot {
        None => Err(tr("cutting.no_shot").text),
        Some(c) if !c.contains(s.f.t) => Err(tr("cutting.not_here").text),
        _ => Ok(()),
    };
    ui.cmds.enable("clip.closeUp", closer);
    let drawn = crate::viewer::annotate::marker(s).filter(|i| q.as_ref().and_then(|q| pn_model::edit::marker(q, *i)).is_some_and(|m| !m.marker.shapes.is_empty()));
    for id in DRAW {
        let tl = if q.is_none() { Err(tr("reason.no_timeline").text) } else { Ok(()) };
        ui.cmds.enable(id, if id == "annotate.clear" && drawn.is_none() { Err(tr("annotate.none").text) } else { tl });
        ui.cmds.set_on(id, s.viewer.annotate.as_ref().is_some_and(|m| id["annotate.".len()..] == *m.kind.id()));
    }
    let code = match coded(s) {
        None => Err(tr("cutting.no_code").text),
        Some(_) if q.is_none() => Err(tr("reason.no_timeline").text),
        _ => Ok(()),
    };
    ui.cmds.enable("place.timecode", code);
    ui.cmds.enable("toggle.paintOverlay", if s.painting.is_some() { Ok(()) } else { code });
    ui.cmds.set_on("toggle.paintOverlay", s.painting.is_some());
    paint(s, ui);
    let none = q.as_ref().is_none_or(|q| q.guides.is_empty());
    ui.cmds.enable("guides.clear", if none { Err(tr("ruler.none").text) } else { Ok(()) });
    ui.cmds.enable("annotate.stop", if s.viewer.annotate.is_some() { Ok(()) } else { Err(tr("annotate.none").text) });
    let v = with_roles(s);
    let any = v.iter().any(|x| !x.1.is_empty());
    for id in ROLES {
        let some = if v.is_empty() { Err(tr("reason.nothing_selected").text) } else { Ok(()) };
        ui.cmds.enable(id, if matches!(id, "role.select" | "role.solo") && !v.is_empty() && !any { Err(tr("cutting.no_role").text) } else { some });
        let on = match id {
            "role.select" => false,
            // (looked for only where something is heard alone)
            "role.solo" if s.solo.is_empty() => false,
            "role.solo" => {
                let all = of_same_role(s);
                !all.is_empty() && all.iter().all(|c| s.solo.contains(&Obj::Clip(*c)))
            }
            "role.none" => !v.is_empty() && !any,
            x => !v.is_empty() && v.iter().all(|r| r.1 == x["role.".len()..]),
        };
        ui.cmds.set_on(id, on);
    }
    let empty = q.as_ref().is_some_and(|q| q.tracks().any(|t| t.clips.is_empty()));
    ui.cmds.enable(TRACKS[3], if q.is_none() { Err(tr("reason.no_timeline").text) } else if empty { Ok(()) } else { Err(tr("cutting.no_empty").text) });
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    if TRACKS.contains(&id) {
        if acts(phase) {
            tidy(s, ui, id)
        }
        return true;
    }
    if DRAW.contains(&id) || id == "annotate.stop" {
        if acts(phase) {
            annotate(s, ui, id)
        }
        return true;
    }
    if id == "place.timecode" {
        if let Some((m, i, o)) = coded(s).filter(|_| acts(phase)) {
            over(s, ui, id, m, i, o);
        }
        return true;
    }
    if id == "toggle.paintOverlay" {
        if acts(phase) {
            s.painting = match s.painting {
                Some(_) => None,
                None => Some(Painting::default()),
            };
            if s.painting.is_some() {
                ui.set_hint(tr("cutting.painting").text);
            }
        }
        return true;
    }
    if id == "guides.clear" {
        if acts(phase) {
            let label = ui.cmds.label(id).to_string();
            s.run(ui, "timeline", json!({"op": "guides", "guides": [], "label": label}));
            ui.relayout();
        }
        return true;
    }
    if id == "clip.closeUp" {
        let shot = s.target_clips().into_iter().find(|c| c.contains(s.f.t));
        if let Some(c) = shot.filter(|_| acts(phase)) {
            let label = super::cut::label(ui, id, std::slice::from_ref(&c));
            if let Some(o) = s.run(ui, "place", json!({"mode": "close_up", "clip": format!("clip:{}", c.id), "at": "playhead", "label": label})) {
                let made: Vec<Id> = o.json["video"].as_array().into_iter().flatten().filter_map(pn_commands::id_of).collect();
                crate::timeline::take_clips(s, &made);
                if !o.json["limited"].is_null() {
                    ui.set_hint(tr("cutting.limited").text);
                }
            }
        }
        return true;
    }
    if ROLES.contains(&id) {
        if acts(phase) {
            role(s, ui, id)
        }
        return true;
    }
    false
}
/// Drawing on the picture of a marker: one drag, one shape.
fn annotate(s: &mut Session, ui: &mut Ui, id: &str) {
    if id == "annotate.clear" {
        if let Some(m) = crate::viewer::annotate::marker(s) {
            let label = ui.cmds.label(id).to_string();
            s.run(ui, "marker", json!({"op": "annotate", "id": format!("marker:{m}"), "shapes": [], "label": label}));
        }
        return;
    }
    let kind = DrawingKind::ALL.into_iter().find(|k| id.ends_with(k.id()));
    let same = s.viewer.annotate.as_ref().map(|m| m.kind) == kind;
    s.viewer.annotate = kind.filter(|_| !same).map(|kind| crate::viewer::annotate::Making { kind, ..Default::default() });
    if s.viewer.annotate.is_some() {
        // it is drawn on the picture that is shown: that of the marker
        let at = crate::viewer::annotate::marker(s).and_then(|i| s.seq().and_then(|q| pn_model::edit::marker(q, i).map(|m| (q.rate.snap_down(m.t), m.t + m.marker.dur))));
        if let Some((from, to)) = at.filter(|x| s.f.t < x.0 || s.f.t >= x.1.max(x.0 + s.rate().frame_dur())) {
            let _ = to;
            s.place_playhead(from, false);
        }
        s.playback().pause();
    }
    ui.relayout();
}
fn role(s: &mut Session, ui: &mut Ui, id: &str) {
    match id {
        "role.select" | "role.solo" => {
            let all: Vec<Obj> = of_same_role(s).into_iter().map(Obj::Clip).collect();
            if all.is_empty() {
                return;
            }
            let mut names: Vec<String> = with_roles(s).into_iter().map(|x| role_name(&x.1)).filter(|r| !r.is_empty()).collect();
            names.sort();
            names.dedup();
            let say = trf("cutting.role", &[("role", &names.join(" ")), ("n", &all.len().to_string())]);
            if id == "role.select" {
                s.sel.set(all);
                s.hold();
                s.sub.clear();
            } else {
                let on = all.iter().all(|o| s.solo.contains(o));
                s.solo.retain(|o| !matches!(o, Obj::Clip(_)));
                if !on {
                    s.solo.extend(all);
                }
            }
            ui.set_hint(&say);
            ui.relayout();
        }
        _ => {
            let clips: Vec<String> = with_roles(s).into_iter().map(|x| format!("clip:{}", x.0)).collect();
            let label = super::cut::label(ui, id, &s.target_clips());
            s.run(ui, "edit", json!({"op": "set", "clips": clips, "role": &id["role.".len()..], "label": label}));
        }
    }
}
/// Of several chosen clips only these go to other tracks.
fn tidy(s: &mut Session, ui: &mut Ui, id: &str) {
    let Some(q) = s.seq().cloned() else { return };
    let name = ui.cmds.label(id).to_string();
    let mut a = json!({"op": "cleanup", "label": format!("{name} · {}", q.name)});
    match id {
        "tracks.lowest" => a["arrange"] = json!("lowest"),
        "tracks.compact" => a["arrange"] = json!("compact"),
        "tracks.byKind" => a["arrange"] = json!("by_type"),
        _ => {}
    }
    let chosen: Vec<String> = s.ids(Kind::Clip).into_iter().filter(|c| q.find(*c).is_some_and(|f| f.0.kind == TrackKind::Video)).map(|c| format!("clip:{c}")).collect();
    if id != "tracks.removeEmpty" {
        a["remove_empty"] = json!(false);
        if s.held && chosen.len() > 1 {
            a["clips"] = json!(chosen);
        }
    }
    let Some(o) = s.run(ui, "timeline", a) else { return };
    let words = |k: &str| o.json[k].as_array().into_iter().flatten().filter_map(Value::as_str).collect::<Vec<_>>().join(" ");
    let moved = o.json["moved"].as_array().map_or(0, Vec::len);
    let mut say = vec![];
    if moved > 0 {
        say.push(trf("cutting.moved", &[("n", &moved.to_string())]));
    }
    for (k, w) in [("removed", "cutting.removed"), ("kept_empty", "cutting.kept")] {
        if !words(k).is_empty() && id == "tracks.removeEmpty" {
            say.push(trf(w, &[("t", &words(k))]));
        }
    }
    let text = if say.is_empty() { tr("cutting.in_order").text.to_string() } else { say.join(" · ") };
    s.toast(ui, Toast::new(ToastKind::Info, format!("{name} · {text}")));
}

/// What a drag in the source passes over (`toggle.paintOverlay`): it is placed at its timecode when it is let go.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Painting {
    /// Where the source was when nothing was dragged.
    rest: Option<Time>,
    /// The recording, and from where to where.
    pub range: Option<(Id, Time, Time)>,
    /// Where that comes to lie: track (none: a new one above), from, to.
    pub shown: Vec<(Option<Id>, Time, Time)>,
}
/// The source if it has a timecode, and its marks.
fn coded(s: &Session) -> Option<(Id, Time, Time)> {
    let m = s.source_item()?;
    let has = m.info.start_tc.is_some() && m.info.has_video();
    has.then(|| (m.id, m.mark_in.unwrap_or_default(), m.mark_out.unwrap_or(m.info.duration)))
}
fn over(s: &mut Session, ui: &mut Ui, id: &str, media: Id, from: Time, to: Time) {
    let label = super::cut::named(ui, id, &s.name(&Obj::Media(media)));
    let source = json!({"media": format!("media:{media}"), "in": from.secs(), "out": to.secs()});
    super::cut::put(s, ui, id, json!({"mode": "timecode_overlay", "source": source, "label": label}), 1);
}
/// Once per pass while it is on.
fn paint(s: &mut Session, ui: &mut Ui) {
    let Some(mut p) = s.painting.clone() else { return };
    let (Some((media, ..)), Some(q)) = (coded(s), s.seq().cloned()) else {
        s.painting = None;
        return;
    };
    let at = s.app.engine.source.position();
    if ui.input.down[0] && s.axis() == Axis::Source && !s.app.engine.source.is_playing() {
        let (from, to) = match p.range {
            Some((m, a, b)) if m == media => (a.min(at), b.max(at)),
            _ => match p.rest {
                Some(r) if r != at => (r.min(at), r.max(at)),
                _ => return,
            },
        };
        if p.range != Some((media, from, to)) {
            p.range = Some((media, from, to));
            // what it will be, worked out as the command does
            let list = pn_commands::tools::by_code::pieces(&s.f.p, &q, media, from, to);
            let mut draft = Project::clone(&s.f.p);
            let made = pn_commands::tools::by_code::put(&mut draft, q.id, media, &list, false).unwrap_or_default();
            let now = draft.sequences.get(&q.id).cloned();
            p.shown = made.iter().filter_map(|c| now.as_ref()?.find(*c)).map(|(t, _, c)| (q.tracks().any(|x| x.id == t.id).then_some(t.id), c.start, c.end())).collect();
            ui.repaint();
        }
    } else if !ui.input.down[0] {
        p.rest = Some(at);
        if let Some((m, a, b)) = p.range.take() {
            p.shown.clear();
            s.painting = Some(p);
            if b > a {
                over(s, ui, "place.timecode", m, a, b);
            }
            return;
        }
    }
    s.painting = Some(p);
}
