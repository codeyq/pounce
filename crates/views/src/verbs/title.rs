//! `title.add`: a basic title on top at the playhead, ready to be typed into. The same command as opening the basic title of the library. Pictures between its
//! letters, the picture that it goes with, the watermark of the timeline, templates of titles and compositions.
use super::{acts, grade};
use crate::browser::apply;
use crate::objects::Obj;
use crate::session::Session;
use pn_base::{Id, Time};
use pn_model::{ClipKind, ClipRef, Sequence};
use pn_ui::prelude::*;
use serde_json::{Value, json};

pub const STRINGS: &[pn_ui::i18n::Entry] = &[
    ("title.no_still", "Choose a picture in the pool", "请在素材池中选择一张图片"),
    ("title.none_here", "No title is under the playhead", "播放头下没有标题"),
    ("title.no_graphic", "Select a title or a graphic", "请选择标题或图形"),
    ("title.one_graphic", "One title at a time", "每次只能处理一个标题"),
    ("title.no_footage", "No footage is under it at the playhead", "播放头处其下没有视频画面"),
    ("title.not_attached", "It follows nothing: its place has no keyframes", "它没有跟随任何画面：位置没有关键帧"),
    ("title.no_mark", "There is no watermark on this timeline", "此时间线没有水印"),
    ("title.empty", "The timeline is empty", "时间线是空的"),
    ("title.no_picture", "There is no picture at the playhead", "播放头处没有画面"),
    ("title.mark_text", "Watermark", "水印"),
    ("template.no_param", "Choose a parameter of a node of a composition", "请选择合成节点的一个参数"),
    ("template.published", "{name} is offered to who uses the composition", "已将 {name} 公开给合成的使用者"),
    ("template.unpublished", "{name} is not offered any more", "已不再公开 {name}"),
    ("template.no_clip", "Select a title or a composition", "请选择标题或合成"),
    ("template.none", "It was not made of a template", "它不是由模板制作的"),
    ("template.newest", "It is of the newest version already", "已是最新版本"),
    ("template.gone", "Its template is not in the library", "资料库中没有它的模板"),
    ("menu.titles", "Titles and templates", "标题与模板"),
    ("template.saved", "Saved as template {name}, version {n}", "已存为模板 {name}，版本 {n}"),
    ("template.imported", "Template {name}, version {n}", "模板 {name}，版本 {n}"),
    ("template.without", "Saved as template {name}, version {n}, without {what}", "已存为模板 {name}，版本 {n}，其中没有：{what}"),
    ("template.without.effect", "effect {name}", "特效“{name}”"),
    ("template.without.matte", "external matte", "外部遮罩"),
    ("template.without.group", "grade of group {name}", "调色组“{name}”的调色"),
    ("template.without.transition", "transitions with other clips", "与其他片段之间的转场"),
    ("template.without.expression", "expression of {name}", "{name} 的表达式"),
];
const BASIC: &str = "title:basic";
/// What is followed where the thing has no size of its own: share of the height of the frame.
const LOOK: f32 = 0.12;
const IDS: [&str; 12] = [
    "title.attach",
    "title.attachUpright",
    "title.attachHidden",
    "title.detach",
    "title.watermark",
    "title.removeWatermark",
    "title.palette",
    "template.publish",
    "template.save",
    "template.update",
    "template.export",
    "template.import",
];

// ------------------------------------------------------------------ pictures between letters
/// Where the caret stood last in the text of a title (characters that were selected then, or none); it counts as long as the text is that one.
#[derive(Clone, Debug, PartialEq)]
pub struct Caret {
    pub clip: Id,
    pub from: u32,
    pub to: u32,
    pub text: String,
}
/// The picture that is chosen in the pool: its path.
fn still_of(s: &Session) -> Option<(Id, String)> {
    s.ids(crate::Kind::Media).into_iter().find_map(|i| s.f.p.media.get(&i).filter(|m| m.info.is_still() && !m.offline).map(|m| (i, m.path.clone())))
}
/// The title that is under the playhead (the one that was typed into before the others), and the picture that is chosen in the pool.
fn picture_of(s: &Session) -> Result<(ClipRef, String), &'static str> {
    let path = still_of(s).ok_or(tr("title.no_still").text)?.1;
    let at = s.f.t;
    let here: Vec<ClipRef> = s.seq().map(|q| q.video.iter().rev().filter(|t| !t.muted && !t.locked).filter_map(|t| t.at(at)).map(|x| x.1).filter(|c| c.kind == ClipKind::Title && c.enabled && c.contains(at)).cloned().collect()).unwrap_or_default();
    let typed = s.viewer.caret.as_ref().and_then(|k| here.iter().find(|c| c.id == k.clip));
    Ok((typed.or(here.first()).cloned().ok_or(tr("title.none_here").text)?, path))
}
/// The chosen picture as a character of the title, where the caret is or was last (of the selected ones the first stands for all), else behind the last one:
/// one step, as `title` does it.
pub fn picture(s: &mut Session, ui: &mut Ui) {
    let (c, path) = match picture_of(s) {
        Ok(x) => x,
        Err(why) => return ui.set_hint(why),
    };
    let text = c.gen_params.text("text").to_string();
    let n = text.chars().count() as u32;
    let (from, to) = s.viewer.caret.as_ref().filter(|k| k.clip == c.id && k.text == text).map_or((n, n), |k| (k.from.min(n), k.to.min(n)));
    let with: String = text.chars().take(from as usize).chain(['\u{25a0}']).chain(text.chars().skip(to as usize)).collect();
    let addr = format!("clip:{}", c.id);
    let ops = json!([
        {"tool": "param_set", "args": {"target": format!("title:{}", c.id), "values": {"text": with}}},
        {"tool": "title", "args": {"op": "style", "clips": [addr], "chars": [from, from + 1], "values": {"image": path}}},
    ]);
    let label = format!("{} · {}", ui.cmds.label("title.picture"), crate::objects::clip_name(&c));
    if s.run(ui, "batch", json!({"ops": ops, "label": label})).is_some() {
        // the next one stands behind it
        s.viewer.caret = Some(Caret { clip: c.id, from: from + 1, to: from + 1, text: with })
    }
}

// ------------------------------------------------------------------ what is chosen
/// Titles and graphics that are chosen (or under the playhead), on tracks of pictures.
fn graphics(s: &Session) -> Vec<ClipRef> {
    s.target_clips().into_iter().filter(|c| s.is_video(c.id) && matches!(c.kind, ClipKind::Title | ClipKind::Comp | ClipKind::Generator)).collect()
}
/// The footage that a clip lies over at the playhead.
fn under(q: &Sequence, c: &ClipRef, at: Time) -> Option<ClipRef> {
    let i = q.video.iter().position(|t| t.index_of(c.id).is_some())?;
    q.video[..i].iter().rev().filter(|t| !t.muted).find_map(|t| t.at(at).map(|x| x.1).filter(|x| x.enabled && x.kind == ClipKind::Media).cloned())
}
/// The one that is meant and what lies under it.
fn pair(s: &Session, v: &[ClipRef]) -> Result<(ClipRef, ClipRef), &'static str> {
    let c = match v {
        [] => return Err(tr("title.no_graphic").text),
        [c] => c.clone(),
        _ => return Err(tr("title.one_graphic").text),
    };
    if crate::viewer::text::locked(s, c.id).is_some() {
        return Err(tr("viewer.locked").text);
    }
    let q = s.seq().ok_or(tr("title.no_graphic").text)?;
    let film = under(q, &c, s.f.t).filter(|_| c.contains(s.f.t)).ok_or(tr("title.no_footage").text)?;
    Ok((c, film))
}
/// Parameters of a clip that following writes.
fn followed(c: &ClipRef) -> Vec<&'static str> {
    ["position", "zoom", "rotation"].into_iter().filter(|k| c.video.animated(k)).collect()
}
/// Whether the timeline has a watermark: looked for once in a state of the project.
fn mark(s: &Session, ui: &mut Ui) -> bool {
    let Some(q) = s.seq() else { return false };
    let now = (s.f.rev, q.id);
    let memo = ui.state::<Option<((u64, Id), bool)>>(pn_ui::prelude::Id::new("title.mark"));
    if memo.as_ref().is_none_or(|m| m.0 != now) {
        *memo = Some((now, q.video.iter().flat_map(|t| &t.clips).any(|c| c.generator == pn_engine::burnin::WATERMARK)));
    }
    memo.as_ref().is_some_and(|m| m.1)
}
fn templated(v: &[ClipRef]) -> Vec<ClipRef> {
    v.iter().filter(|c| matches!(c.kind, ClipKind::Title | ClipKind::Comp)).cloned().collect()
}
fn template_of(s: &Session, c: &ClipRef) -> Option<std::sync::Arc<pn_model::comp::FromTemplate>> {
    s.f.p.comp(c.comp).filter(|_| c.kind == ClipKind::Comp)?.template.clone()
}
/// Why a command has nothing to do; `v`: the titles and graphics that are meant.
fn no(s: &Session, v: &[ClipRef], (marked, subject): (bool, &str), id: &str) -> Option<&'static str> {
    match id {
        "template.publish" => node_param(s, subject).is_none().then(|| tr("template.no_param").text),
        "title.attach" | "title.attachUpright" | "title.attachHidden" => pair(s, v).err(),
        "title.detach" => match v {
            [] => Some(tr("title.no_graphic").text),
            v if v.iter().all(|c| followed(c).is_empty()) => Some(tr("title.not_attached").text),
            v => v.iter().find_map(|c| crate::viewer::text::locked(s, c.id)),
        },
        "title.watermark" => s.seq().is_none_or(|q| q.duration().0 == 0).then(|| tr("title.empty").text),
        "title.palette" => s.seq().is_none_or(|q| s.f.t >= q.duration()).then(|| tr("title.no_picture").text),
        "title.removeWatermark" => (!marked).then(|| tr("title.no_mark").text),
        "template.save" | "template.export" => {
            let n = templated(v).len();
            (n != 1).then(|| tr(if n == 0 { "template.no_clip" } else { "title.one_graphic" }).text)
        }
        "template.update" => {
            let of: Vec<_> = v.iter().filter_map(|c| template_of(s, c)).collect();
            if of.is_empty() {
                return Some(tr("template.none").text);
            }
            let shelf = pn_commands::tools::templates();
            let newest = |t: &pn_model::comp::FromTemplate| shelf.iter().find(|x| x.id == t.id).map(|x| x.version);
            if of.iter().all(|t| newest(t).is_none()) {
                return Some(tr("template.gone").text);
            }
            of.iter().all(|t| newest(t).is_none_or(|n| n == t.version)).then(|| tr("template.newest").text)
        }
        _ => None,
    }
}
pub fn update(s: &Session, ui: &mut Ui) {
    ui.cmds.enable("title.picture", picture_of(s).map(drop));
    let (v, marked, subject) = (graphics(s), mark(s, ui), ui.subject().to_string());
    for id in crate::writing::IDS {
        ui.cmds.enable(id, crate::writing::why(s, id).map_or(Ok(()), Err));
    }
    for id in IDS {
        ui.cmds.enable(id, no(s, &v, (marked, &subject), id).map_or(Ok(()), Err));
    }
}
/// The parameter of a node of a composition that an address names: the composition, the node, the parameter; and as what it is published, if it is.
fn node_param(s: &Session, addr: &str) -> Option<(Id, Id, String, Option<String>)> {
    if !addr.starts_with("comp:") {
        return None;
    }
    let (Obj::CompNode(c, n), _, param) = s.param_at(addr)? else { return None };
    let g = s.f.p.comp(c)?;
    let here = g.graph_of(n)?;
    let known = here.published.iter().find(|x| x.node == n && x.param == param).map(|x| x.id.clone());
    Some((c, n, param, known))
}
/// What of the picture is followed: what lies under the words of a title, under the place of a graphic.
fn region(s: &Session, c: &ClipRef) -> Value {
    let Some(q) = s.seq() else { return json!([]) };
    let place = crate::viewer::controls::Placed::of(&s.f.p, q, c, s.f.t);
    let (w, h) = (q.width as f32, q.height as f32);
    let (mid, half) = if c.kind == ClipKind::Title {
        let b = crate::viewer::controls::measured(q, c, s.f.t).text;
        (vec2(b.cx(), b.cy()), vec2(b.w * 0.5, b.h * 0.5))
    } else {
        // a graphic lies where its centre is
        let at = pn_model::links::own_schema(&s.f.p, c).and_then(|sc| sc.def("center").map(|_| c.gen_params.value(sc, "center", c.local_time(s.f.t)))).unwrap_or([0.5, 0.5, 0.0, 0.0]);
        (vec2(at[0] * w, at[1] * h), vec2(0.0, 0.0))
    };
    let least = LOOK * 0.5 * h;
    let half = vec2(half.x.clamp(least, 0.25 * w), half.y.clamp(least, 0.25 * h));
    let corner = |x: f32, y: f32| {
        let p = place.to_frame(vec2(mid.x + x * half.x, mid.y + y * half.y) - place.frame * 0.5);
        json!([(p.x / w).clamp(0.0, 1.0), (p.y / h).clamp(0.0, 1.0)])
    };
    json!([corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)])
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    if crate::writing::IDS.contains(&id) {
        if acts(phase) {
            match crate::writing::why(s, id) {
                Some(why) => ui.set_hint(why),
                None => crate::writing::run(s, ui, id),
            }
        }
        return true;
    }
    if !IDS.contains(&id) {
        return false;
    }
    if !acts(phase) {
        return true;
    }
    let (v, marked, subject) = (graphics(s), mark(s, ui), ui.subject().to_string());
    if let Some(why) = no(s, &v, (marked, &subject), id) {
        ui.set_hint(why);
        return true;
    }
    let name = ui.cmds.label(id).to_string();
    match id {
        "title.attach" | "title.attachUpright" | "title.attachHidden" => {
            let Ok((c, film)) = pair(s, &v) else { return true };
            let label = format!("{name} · {}", crate::objects::clip_name(&c));
            let keep = id == "title.attachUpright";
            let args = json!({"op": "attach", "clip": format!("clip:{}", film.id), "follower": format!("clip:{}", c.id), "at": "playhead", "points": region(s, &c), "scale": !keep, "rotate": !keep, "occlude": id == "title.attachHidden", "label": label});
            grade::background(s, ui, &name, "loop", "motion_track", args, |_| None);
        }
        "title.detach" => {
            let mut ops = vec![];
            for c in &v {
                let target = format!("clip:{}", c.id);
                // (what stays is what it has at the playhead)
                ops.extend(followed(c).into_iter().map(|k| json!({"tool": "keyframe", "args": {"op": "clear", "target": target, "param": k, "at": "playhead"}})));
                // hidden while the thing was covered: shown again, as it was
                if let Some(k) = c.video.keys("opacity").filter(|k| k.iter().any(|k| k.v[0] == 0.0) && k.iter().all(|k| k.interp == pn_model::Interp::Hold)) {
                    let most = k.iter().map(|k| k.v[0]).fold(0.0, f32::max);
                    ops.push(json!({"tool": "keyframe", "args": {"op": "clear", "target": target, "param": "opacity", "at": "playhead"}}));
                    ops.push(json!({"tool": "param_set", "args": {"target": target, "values": {"opacity": most}}}));
                }
            }
            s.run(ui, "batch", json!({"ops": ops, "label": name}));
        }
        "title.watermark" => {
            let still = still_of(s);
            let mut a = json!({"op": "watermark", "label": name});
            match &still {
                Some((m, _)) => a["media"] = json!(format!("media:{m}")),
                None => a["text"] = json!(s.f.p.name.trim().is_empty().then(|| tr("title.mark_text").text.to_string()).unwrap_or_else(|| s.f.p.name.clone())),
            }
            // over what is marked, else over all of it
            if let Some((from, to)) = s.seq().and_then(|q| q.mark_in.zip(q.mark_out)) {
                let r = s.rate();
                (a["from"], a["to"]) = (json!(format!("{}f", r.to_frame_round(from))), json!(format!("{}f", r.to_frame_round(to))));
            }
            if let Some(o) = s.run(ui, "title", a) {
                if let Some(c) = pn_commands::id_of(&o.json["clip"]) {
                    crate::timeline::take_clips(s, &[c]);
                    // (its words are typed in the picture, like those of a title that was added)
                    if still.is_none() {
                        crate::viewer::text::edit(ui, s, c, None);
                    }
                }
            }
        }
        "title.removeWatermark" => drop(s.run(ui, "title", json!({"op": "watermark", "remove": true, "label": name}))),
        // (the colours of the picture as a generator over it: they can be changed there)
        "title.palette" => grade::background(s, ui, &name, "eyedropper", "media_analyze", json!({"op": "palette", "at": "playhead", "add": true, "label": name}), |_| None),
        "template.publish" => {
            let Some((c, n, param, known)) = node_param(s, &subject) else { return true };
            let node = s.f.p.comp(c).and_then(|g| g.find(n)).map(crate::comp::node_name).unwrap_or_default();
            let what = format!("{node} {}", crate::params::title_of(&subject, s.seq().map(|q| &**q)));
            let label = format!("{name} · {what}");
            let (key, done) = match known {
                // again takes it away
                Some(id) => {
                    let group = s.f.p.comp(c).and_then(|g| g.path_to(n)).and_then(|p| p.last().copied());
                    let mut a = json!({"op": "unpublish", "comp": format!("comp:{c}"), "id": id, "label": label});
                    if let Some(g) = group {
                        a["group"] = json!(g);
                    }
                    ("template.unpublished", s.run(ui, "comp", a))
                }
                None => ("template.published", s.run(ui, "comp", json!({"op": "publish", "comp": format!("comp:{c}"), "node": format!("comp:{c}/{n}"), "param": param, "name": what, "label": label}))),
            };
            if done.is_some() {
                let t = pn_ui::i18n::trf(key, &[("name", &what)]);
                s.say(ui, &t);
                ui.relayout();
            }
        }
        "template.save" => {
            let Some(c) = templated(&v).into_iter().next() else { return true };
            let shelf = pn_commands::tools::templates();
            // of one that was made of a template the next version of that, else a new one, under a name that is free
            let own = template_of(s, &c).and_then(|t| shelf.iter().find(|x| x.id == t.id).map(|x| x.name.clone()));
            let base: String = c.name.chars().map(|c| if matches!(c, '/' | ':') { ' ' } else { c }).take(60).collect();
            let base = base.trim().trim_start_matches('.').to_string();
            let base = if base.is_empty() { tr("cat.template").text.to_string() } else { base };
            let free = std::iter::once(base.clone()).chain((2..).map(|n| format!("{base} {n}"))).find(|n| shelf.iter().all(|x| x.name != *n)).unwrap_or(base);
            let over = own.is_some();
            let a = json!({"op": "template_save", "clip": format!("clip:{}", c.id), "name": own.unwrap_or(free), "overwrite": over, "label": name});
            if let Some(o) = s.run(ui, "title", a) {
                said(s, ui, "template.saved", &o.json);
            }
        }
        "template.update" => {
            let v: Vec<String> = v.iter().filter(|c| template_of(s, c).is_some_and(|t| pn_commands::tools::templates().iter().any(|x| x.id == t.id))).map(|c| format!("clip:{}", c.id)).collect();
            s.run(ui, "title", json!({"op": "template_update", "clips": v, "label": name}));
        }
        "template.export" => {
            let Some(c) = templated(&v).into_iter().next() else { return true };
            let file = format!("{}.pouncetemplate", c.name.replace(['/', ':'], " "));
            let t = ui.plat.save_panel(SavePanel { title: ui.cmds.label(id), name: file, extensions: vec!["pouncetemplate".into()], ..Default::default() });
            s.media.save_as("template.export", c.id, t, s.app.here());
        }
        _ => {
            let t = ui.plat.open_panel(OpenPanel::file().types(&["pouncetemplate"]).title(ui.cmds.label(id)));
            s.media.ask_template(t, s.app.here());
        }
    }
    true
}
/// What was kept, in words.
pub fn said(s: &mut Session, ui: &mut Ui, key: &'static str, o: &Value) {
    let n = o["version"].to_string();
    let name = o["name"].as_str().unwrap_or("");
    // what could not come along stands in front of a person until it is read
    let mut left: Vec<String> = vec![];
    for x in o["left_out"].as_array().into_iter().flatten() {
        let key = match x["what"].as_str().unwrap_or("") {
            "effect" => "template.without.effect",
            "matte" => "template.without.matte",
            "group" => "template.without.group",
            "transition" => "template.without.transition",
            _ => "template.without.expression",
        };
        let id = x["name"].as_str().unwrap_or("");
        // (a parameter by its name)
        let def = [pn_model::schemas::clip_video(), pn_model::schemas::title(), pn_model::schemas::node()].iter().find_map(|s| s.def(id)).filter(|_| x["what"] == "expression");
        let t = pn_ui::i18n::trf(key, &[("name", def.map_or(id, |d| crate::params::param_name(d)))]);
        if !left.contains(&t) {
            left.push(t)
        }
    }
    if !left.is_empty() {
        let what = left.join(pn_ui::i18n::pick(", ", "、"));
        s.toast(ui, pn_ui::prelude::Toast::new(pn_ui::prelude::ToastKind::Warn, pn_ui::i18n::trf("template.without", &[("name", name), ("n", &n), ("what", &what)])));
        return ui.relayout();
    }
    let t = pn_ui::i18n::trf(key, &[("name", name), ("n", &n)]);
    s.say(ui, &t);
    ui.relayout();
}
/// Templates that came as files.
pub fn import(s: &mut Session, ui: &mut Ui, path: &str) {
    let label = format!("{} · {}", ui.cmds.label("template.import"), pn_base::file_name(path));
    if let Some(o) = s.run(ui, "title", json!({"op": "template_import", "path": path, "label": label})) {
        said(s, ui, "template.imported", &o.json);
    }
}
pub fn export(s: &mut Session, ui: &mut Ui, clip: Id, path: &str) {
    let label = format!("{} · {}", ui.cmds.label("template.export"), pn_base::file_name(path));
    if let Some(o) = s.run(ui, "title", json!({"op": "template_save", "clip": format!("clip:{clip}"), "path": path, "overwrite": true, "label": label})) {
        said(s, ui, "template.saved", &o.json);
    }
}

/// With words (from the palette) they are its text, and nothing is left to type.
pub fn add(s: &mut Session, ui: &mut Ui, text: Option<&str>) -> Result<(), String> {
    let Some(clip) = apply::title(s, ui, BASIC, text)? else { return Ok(()) };
    if text.is_none() {
        // it is typed in the picture, where the words of a preset go with the first key (C-11, G-18)
        crate::viewer::text::edit(ui, s, clip, None);
    }
    Ok(())
}
