//! Commands that look at what the footage shows: stabilisation, outline windows, picture quality. They measure in the background: the bottom bar
//! and the place where they were started show how far they are, and cancel them.
use super::acts;
use crate::desk::pick::Aim;
use crate::desk::target::node_address;
use crate::desk::tracker::{no_footage, without_footage};
use crate::objects::*;
use crate::session::Session;
use crate::tasks::{Task, TaskState};
use parking_lot::Mutex;
use pn_base::Id;
use pn_commands::{Ctx, bound::Here};
use pn_model::*;
use pn_ui::i18n::Entry;
use pn_ui::prelude::{Button, CmdPhase, Progress, Rect, Toast, ToastKind, Ui, tr, trf};
use serde_json::{Value, json};
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("vision.no_footage", "No clip with camera footage here", "此处没有带拍摄画面的片段"),
    ("vision.busy", "Being analysed", "正在分析"),
    ("vision.steady", "Stabilised already: its settings are in the Inspector", "已经稳定:设置在检查器中"),
    ("vision.not_steady", "Not stabilised", "未稳定"),
    ("vision.nobody", "Nobody was recognised in this clip", "此片段中没有识别到人物"),
    ("vision.nothing", "Nothing stands out from the background in this clip", "此片段中没有从背景中突出的物体"),
    ("vision.nothing_there", "Nothing was recognised there", "此处没有识别到主体"),
    ("vision.by_name", "Outline by name", "按名称查找轮廓"),
    ("vision.name_hint", "Outline by name: person, dog, car", "按名称查找轮廓：人、狗、汽车"),
    ("vision.paint_here", "Drag over what belongs to the mask · Esc ends", "拖过应属于蒙版的部分 · Esc 结束"),
    ("vision.erase_here", "Drag over what does not belong to the mask · Esc ends", "拖过不属于蒙版的部分 · Esc 结束"),
    ("vision.no_outline_chosen", "Choose an outline window", "请选择轮廓窗口"),
    ("vision.no_strokes", "Nothing was painted over this mask", "此蒙版没有笔触"),
    ("vision.brush", "Brush", "笔刷"),
    ("vision.brush_for", "A stroke is for", "笔触用于"),
    ("vision.click_subject", "Click the person or thing · Esc cancels", "点按画面中的人或物 · Esc 取消"),
    ("vision.one_clip", "A place belongs to the picture of one clip", "点选只适用于单个片段的画面"),
    ("vision.not_shown", "The playhead is not in this clip", "播放头不在此片段中"),
    ("vision.typing", "A title is being typed", "正在输入字幕"),
    ("vision.found_again", "Found again as this version finds it. Undo brings back what was there.", "已按当前版本重新识别，撤销可恢复原来的结果"),
    ("vision.as_today", "It is as this version finds it already", "已是当前版本识别的结果"),
    ("vision.outlines_made", "The outlines were made again. Where an earlier version had made them they may lie otherwise: look at them.", "轮廓已重新制作。若原先由旧版本制作，位置可能与之前不同，请查看。"),
    ("vision.no_outline", "No outline window here", "此处没有轮廓窗口"),
    ("vision.missing_mask", "The mask is not on this Mac", "遮罩不在本机"),
    ("vision.missing_motion", "The camera motion is not on this Mac: measure it again", "本机没有运动数据:请重新分析"),
    ("vision.shake", "Shake {a} → {b} px", "抖动 {a} → {b} 像素"),
    ("vision.same_shape", "The picture has the shape of the timeline: nothing to choose", "画面与时间线的比例相同，无需重构图"),
    ("vision.reframed", "Reframed · subject in the safe area {n} % of the time", "已重构图 · 主体在安全区内的时间占 {n} %"),
    ("vision.straight", "Edges bend {a} % of the height → {b} %", "线条弯曲 {a} % → {b} %（画面高度）"),
    ("vision.profile", "Lens profile: {name}", "镜头配置：{name}"),
    ("vision.profile_kept", "Kept for {name}", "已保存，用于 {name}"),
    ("vision.sensor_fitted", "The profile is of another part of the sensor, and was fitted to the one that this recording uses", "配置来自传感器的另一范围，已按此素材所用的范围换算"),
    ("vision.sensor_unknown", "The profile may be of another part of the sensor: look whether lines are straight", "配置可能来自传感器的另一范围：请查看直线是否笔直"),
    ("vision.zoom_unknown", "The file names a zoom and not its focal length: look whether lines are straight", "文件写了变焦镜头，但没有写焦距：请查看直线是否笔直"),
    ("vision.no_picture", "No picture under the playhead", "播放头下没有画面"),
    ("vision.judged", "{name}: {n} of 100", "{name}:{n} 分(满分 100)"),
    ("vision.judged_n", "{n} items judged", "已评估 {n} 项"),
    ("vision.best", "{n} best frames found", "找到 {n} 个最佳帧"),
    ("vision.looked", "{n} texts and things found", "找到 {n} 处文字和物体"),
    ("vision.outline_by_itself", "An outline follows its subject by itself", "轮廓会自动跟随主体"),
];
/// What a piece of work is about.
#[derive(Clone, PartialEq)]
enum About {
    Clips(Vec<Id>),
    /// Grade owner.
    Outline(Id),
    Media(Vec<Id>),
}
struct Work {
    task: Task,
    about: About,
}
struct Said {
    toast: Option<Toast>,
    /// Window that becomes the subject: owner, node, window.
    window: Option<(Id, Id, Id)>,
}
#[derive(Default)]
struct State {
    work: Vec<Work>,
    said: Arc<Mutex<Vec<(Here, Said)>>>,
}
fn state_id() -> pn_ui::prelude::Id {
    pn_ui::prelude::Id::new("vision.work")
}
fn running(ui: &mut Ui, f: impl Fn(&About) -> bool) -> Option<Task> {
    let s = ui.state::<State>(state_id());
    s.work.iter().find(|w| f(&w.about) && w.task.state() == TaskState::Running).map(|w| w.task.clone())
}
/// Some work of any kind is under way.
fn works(ui: &mut Ui) -> bool {
    let s = ui.state::<State>(state_id());
    s.work.iter().any(|w| w.task.state() == TaskState::Running)
}
/// Measuring of a clip that is under way.
pub fn measuring(ui: &mut Ui, clip: Id) -> Option<Task> {
    running(ui, |a| matches!(a, About::Clips(v) if v.contains(&clip)))
}
/// Segmentation for a grade that is under way.
pub fn segmenting(ui: &mut Ui, owner: Id) -> Option<Task> {
    running(ui, |a| *a == About::Outline(owner))
}
/// Judging of media that is under way.
pub fn judging(ui: &mut Ui, media: Id) -> Option<Task> {
    running(ui, |a| matches!(a, About::Media(v) if v.contains(&media)))
}
/// Progress of a piece of work with its cancel button, in a row.
pub fn progress(ui: &mut Ui, t: &Task, r: Rect) {
    let mut r = r;
    let label = tr("ui.cancel");
    let w = (ui.draw.text.width(label.text, pn_ui::prelude::T11.weight(500)).ceil() + 20.0).max(56.0);
    let b = r.cut_r(w);
    r.cut_r(8.0);
    let p = t.fraction().unwrap_or(0.0);
    Progress::new(t.name(), p).text(&format!("{:.0} %", p * 100.0)).at(r).show(ui);
    if Button::new(label).small().at(b).show(ui).clicked {
        t.cancel();
    }
}
/// The stabilisation of a clip, as far as this Mac has it. None: not stabilised; Some(false): the measurement is missing.
pub fn steady(s: &Session, c: &Clip) -> Option<bool> {
    let set = c.stabilization.as_ref()?;
    let m = s.f.p.media.get(&c.media)?;
    let f = pn_render::steady::place(set, m, c.stream);
    Some(s.app.engine.files.exists(&f.to_string_lossy()) != Some(false))
}
/// Clips that go through the grade of a group; None: it is no group.
fn of_group(s: &Session, owner: Id) -> Option<Vec<ClipRef>> {
    s.f.p.groups.iter().find(|g| g.id == owner)?;
    let all = s.seq().into_iter().flat_map(|q| &q.video).flat_map(|t| &t.clips);
    Some(all.filter(|c| c.group == owner && c.kind == ClipKind::Media && no_picture(s, c.id).is_none()).cloned().collect())
}
/// Whether the mask of an outline window is on this Mac: for a group, what the clip under the playhead shows.
pub fn mask_there(s: &Session, owner: Id, w: &Window) -> bool {
    let of = match of_group(s, owner) {
        Some(v) => v.into_iter().find(|c| c.contains(s.f.t)),
        None => s.seq().and_then(|q| q.clip(owner)).cloned(),
    };
    let Some(c) = of else { return true };
    let (Some(o), Some(m)) = (&w.outline, s.f.p.media.get(&c.media)) else { return true };
    let Some(o) = o.in_photo(m.id) else { return true };
    let frame = m.info.video.get(c.stream as usize).map_or(0, |v| v.rate.to_frame(c.source_time(s.f.t)));
    let f = pn_render::mattes::place(&pn_render::mattes::piece(&o, frame), m, c.stream);
    s.app.engine.files.exists(&f.to_string_lossy()) != Some(false)
}
fn footage(s: &Session) -> Vec<ClipRef> {
    s.target_video().into_iter().filter(|c| c.kind == ClipKind::Media && no_footage(s, c).is_none()).collect()
}
/// Outline windows of the target's grade whose masks are missing, and whether its node has any that can be found again.
fn lost(s: &Session) -> (bool, bool) {
    let Some((owner, node)) = s.target_node() else { return (false, false) };
    let Some(g) = s.grade_with(owner, node) else { return (false, false) };
    let missing = g.nodes.iter().flat_map(|n| &n.windows).filter(|w| w.kind == WindowType::Matte).any(|w| !mask_there(s, owner, w));
    (missing || g.node(node).is_some_and(|n| n.windows.iter().any(|w| w.outline.is_some())), missing)
}
pub fn update(s: &mut Session, ui: &mut Ui) {
    crate::desk::tracker::live(ui, s);
    let st = ui.state::<State>(state_id());
    st.work.retain(|w| w.task.state() == TaskState::Running);
    let said: Vec<(Here, Said)> = std::mem::take(&mut *st.said.lock());
    for (here, x) in said {
        // what it wrote is shown at once
        s.renew();
        // ids of what it made mean something else in another project
        // (who went on to another clip stays with it)
        if let Some((k, n, w)) = x.window {
            s.when_let_go(ui, move |s, _| {
                let there = here.is(&s.app.engine.doc) && s.node(k, n).is_some_and(|x| x.windows.iter().any(|y| y.id == w));
                if there && (s.clip_ref(k).is_none() || s.target_clip().is_some_and(|c| c.id == k)) {
                    s.set_sub(Obj::Window(k, n, w))
                }
            })
        }
        if let Some(t) = x.toast {
            s.toast(ui, t);
        }
        ui.repaint();
    }
    let v = footage(s);
    let why = || s.target_video().iter().find_map(|c| no_footage(s, c)).unwrap_or(tr("vision.no_footage").text);
    let why = if v.is_empty() { why() } else { "" };
    let working = works(ui);
    let busy = working && v.iter().any(|c| measuring(ui, c.id).is_some());
    let lock = crate::desk::locked(s);
    let can = |e: Result<(), &'static str>| -> Result<(), String> {
        match &lock {
            Some(l) if e.is_ok() => Err(l.clone()),
            _ => e.map_err(str::to_string),
        }
    };
    let e = if v.is_empty() {
        Err(why)
    } else if busy {
        Err(tr("vision.busy").text)
    } else if v.iter().all(|c| steady(s, c) == Some(true)) {
        Err(tr("vision.steady").text)
    } else {
        Ok(())
    };
    for id in ["clip.stabilize", "clip.stabilizeRecorded", "clip.stabilizeFilm"] {
        ui.cmds.enable(id, can(e).as_ref().map(|_| ()).map_err(|e| e.as_str()));
    }
    let on = v.iter().any(|c| c.stabilization.is_some());
    let e = if v.is_empty() {
        Err(why)
    } else if busy {
        Err(tr("vision.busy").text)
    } else if on {
        Ok(())
    } else {
        Err(tr("vision.not_steady").text)
    };
    ui.cmds.enable("clip.unstabilize", can(e).as_ref().map(|_| ()).map_err(|e| e.as_str()));
    let e = if v.is_empty() { Err(why) } else { Ok(()) };
    for id in ["lens.straighten", "lens.profile"] {
        ui.cmds.enable(id, can(e).as_ref().map(|_| ()).map_err(|e| e.as_str()));
    }
    ui.cmds.enable("lens.save", e);
    // a picture of the shape of the timeline has nothing to choose from
    let shape = s.seq().map(|q| q.width.max(1) as f64 / q.height.max(1) as f64);
    let same = |c: &ClipRef| s.f.p.media.get(&c.media).and_then(|m| m.info.video.get(c.stream as usize)).is_some_and(|v| shape.is_some_and(|a| (v.width.max(1) as f64 * v.par.max(0.01) as f64 / v.height.max(1) as f64 / a - 1.0).abs() <= 0.02));
    let r = match e {
        Ok(()) if busy => Err(tr("vision.busy").text),
        Ok(()) if v.iter().all(same) => Err(tr("vision.same_shape").text),
        e => e,
    };
    ui.cmds.enable("clip.reframe", can(r).as_ref().map(|_| ()).map_err(|e| e.as_str()));
    let e = if masked(s).is_some() { Ok(()) } else { Err(tr("vision.no_picture").text) };
    for id in ["mask.ellipse", "mask.rectangle", "mask.pen"] {
        ui.cmds.enable(id, can(e).as_ref().map(|_| ()).map_err(|e| e.as_str()));
    }
    ui.cmds.set_on("mask.pen", s.viewer.pen.is_some());
    let target = s.target_node();
    let e = match target {
        None => Err(tr("vision.no_footage").text),
        Some((k, _)) if segmenting(ui, k).is_some() => Err(tr("vision.busy").text),
        Some((k, n)) => match (nothing_to_outline(s, k), s.node(k, n).map(|n| n.kind)) {
            (Some(w), _) => Err(w),
            (None, None | Some(NodeType::Corrector | NodeType::Fx)) => Ok(()),
            (None, _) => Err(tr("grade.no_windows_here").text),
        },
    };
    let e = can(e);
    for id in ["window.person", "window.object", "window.depth", "window.sky"] {
        ui.cmds.enable(id, e.as_ref().map(|_| ()).map_err(|e| e.as_str()));
    }
    // a place belongs to the picture of one clip, and to the moment that is shown
    let e = e.and_then(|_| match target {
        Some((k, _)) if s.clip_ref(k).is_none() => Err(tr("vision.one_clip").text.to_string()),
        Some((k, _)) if !s.clip_ref(k).is_some_and(|c| c.contains(s.f.t)) => Err(tr("vision.not_shown").text.to_string()),
        _ if s.viewer.text.is_some() => Err(tr("vision.typing").text.to_string()),
        _ => Ok(()),
    });
    if e.is_err() {
        s.pick.no(Aim::Subject);
    }
    ui.cmds.enable("window.pick", e.as_ref().map(|_| ()).map_err(|e| e.as_str()));
    if let Some(p) = s.pick.take(&[Aim::Subject]).filter(|_| e.is_ok()) {
        outline_of(s, ui, &ui.cmds.label("window.pick"), "matte", json!({"point": [p.at.x, p.at.y]}), "vision.nothing_there");
    }
    paint(ui, s);
    let again = match lost(s) {
        (false, _) => Err(tr("vision.no_outline").text),
        (true, _) if target.is_some_and(|t| segmenting(ui, t.0).is_some()) => Err(tr("vision.busy").text),
        _ => Ok(()),
    };
    ui.cmds.enable("window.remake", again);
    let ids = s.ids(Kind::Media);
    let film = ids.iter().any(|i| s.f.p.media.get(i).is_some_and(|m| m.info.has_video() && !m.info.is_still() && !m.offline));
    let busy = ids.iter().any(|i| judging(ui, *i).is_some());
    let e = if ids.is_empty() {
        Err(tr("reason.no_source").text)
    } else if !film {
        Err(tr("vision.no_footage").text)
    } else if busy {
        Err(tr("vision.busy").text)
    } else {
        Ok(())
    };
    ui.cmds.enable("media.quality", e);
    ui.cmds.enable("media.bestFrames", e);
    ui.cmds.enable("media.look", e);
}
/// Why the subjects of what a grade belongs to cannot be outlined.
fn nothing_to_outline(s: &Session, owner: Id) -> Option<&'static str> {
    match of_group(s, owner) {
        Some(v) => v.is_empty().then(|| tr("vision.no_footage").text),
        None => no_picture(s, owner),
    }
}
/// Why nothing can be found in the picture of a clip. (A photo does not move, so nothing is followed in it; it shows things all the same.)
fn no_picture(s: &Session, clip: Id) -> Option<&'static str> {
    let photo = s.clip_ref(clip).and_then(|c| s.f.p.media.get(&c.media)).is_some_and(|m| m.info.is_still() && !m.offline);
    if photo { None } else { without_footage(s, clip) }
}
/// Node 0 is the first one, made when there is none.
fn target_address(s: &Session, owner: Id, node: Id) -> String {
    match (node, s.clip_ref(owner)) {
        (0, None) => format!("group:{owner}"),
        _ => node_address(owner, node),
    }
}
/// Outline windows in the node of the target; `none`: what is said when there is nothing to outline.
fn outline_of(s: &mut Session, ui: &mut Ui, name: &str, icon: &'static str, how: Value, none: &'static str) {
    let Some((owner, node)) = s.target_node() else { return };
    let target = target_address(s, owner, node);
    if !crate::awake::may_start(s, ui, &target) {
        return;
    }
    let mut a = json!({"op": "object", "target": target, "label": format!("{name} · {}", super::grade::subject_name(s))});
    if let Some(c) = s.clip_ref(owner) {
        a["clip"] = json!(format!("clip:{owner}"));
        a["at"] = if c.contains(s.f.t) { json!("playhead") } else { json!(format!("clip:{owner}.start")) };
    }
    if let (Some(a), Some(how)) = (a.as_object_mut(), how.as_object()) {
        a.extend(how.clone())
    }
    work(s, ui, name, icon, About::Outline(owner), "mask", a, move |o| {
        let w = o["window"].as_str().and_then(|w| w.strip_prefix("window:")).and_then(|w| w.parse().ok());
        let n = o["node"].as_u64().unwrap_or(node);
        match w {
            Some(w) => Said { toast: None, window: Some((owner, n, w)) },
            None => Said { toast: Some(Toast::new(ToastKind::Info, tr(none).text)), window: None },
        }
    });
}
/// Outlines of what is called so (the field of the window panel).
pub fn outline_named(s: &mut Session, ui: &mut Ui, text: &str) {
    outline_of(s, ui, &tr("vision.by_name").text.to_string(), "matte", json!({"text": text}), "vision.nothing");
}
/// Why the mask of the subject window cannot be painted over, and what was painted.
fn paint(ui: &mut Ui, s: &mut Session) {
    let w = crate::desk::tracker::window(s);
    let e: Result<(), &'static str> = match &w {
        Some((k, _, w)) if w.kind == WindowType::Matte => match s.clip_ref(*k) {
            // (over the mask of a set of photos a stroke is in the one that is shown)
            None if s.seq().is_some_and(|q| q.album) && s.viewer.text.is_none() => Ok(()),
            None => Err(tr("vision.one_clip").text),
            Some(c) if !c.contains(s.f.t) => Err(tr("vision.not_shown").text),
            Some(_) if s.viewer.text.is_some() => Err(tr("vision.typing").text),
            Some(_) => Ok(()),
        },
        _ => Err(tr("vision.no_outline_chosen").text),
    };
    if e.is_err() {
        s.pick.no(Aim::Paint);
        s.pick.no(Aim::Erase);
    }
    ui.cmds.enable("window.paint", e);
    ui.cmds.enable("window.erase", e);
    let none = w.as_ref().is_none_or(|w| w.2.paint.is_empty());
    ui.cmds.enable("window.clearPaint", e.and(if none { Err(tr("vision.no_strokes").text) } else { Ok(()) }));
    let (Some((aim, pts)), Some((k, _, w)), Ok(())) = (s.pick.painted.take(), w, e) else { return };
    let (radius, soft, all) = crate::desk::pick::brush_of(ui);
    let points: Vec<Value> = pts.iter().map(|p| json!([p.x, p.y])).collect();
    let name = ui.cmds.label(if aim == Aim::Erase { "window.erase" } else { "window.paint" });
    let mut a = json!({"op": "paint", "target": format!("window:{}", w.id), "points": points, "radius": radius, "soft": soft, "erase": aim == Aim::Erase, "at": "playhead", "label": name});
    if let Some(p) = crate::desk::pick::pressure(&std::mem::take(&mut s.pick.press)) {
        a["pressure"] = p
    }
    if s.page == crate::session::Page::Photo && crate::photo_brush::to_edges(ui) {
        a["to_edges"] = json!(true)
    }
    if s.page == crate::session::Page::Photo {
        crate::photo_brush::with_flow(ui, &mut a)
    }
    if all {
        a["from"] = json!(format!("clip:{k}.start"));
        a["to"] = json!(format!("clip:{k}.end"));
    }
    s.run(ui, "mask", a);
}
/// Runs a command in the background; `say` makes a message of what it answers.
#[allow(clippy::too_many_arguments)]
fn work(
    s: &mut Session,
    ui: &mut Ui,
    name: &str,
    icon: &'static str,
    about: About,
    tool: &'static str,
    args: Value,
    say: impl Fn(&Value) -> Said + Send + 'static,
) {
    let (app, here) = (s.app.clone(), s.app.here());
    let st = ui.state::<State>(state_id());
    let said = st.said.clone();
    let waker = ui.waker();
    let task = s.tasks.spawn(name, icon, waker, move |t| {
        let c = Ctx { actor: "person", progress: &|p, n| t.progress(p as f32, n), cancelled: &|| t.cancelled() };
        match app.for_project(&here, || app.call(&c, tool, args)) {
            Ok(o) => {
                said.lock().push((here, say(&o.json)));
                Ok(())
            }
            // cancelling is not a failure
            Err(_) if t.cancelled() => Ok(()),
            Err(e) if e.to_string().starts_with("nothing was recognised") => {
                said.lock().push((here, Said { toast: Some(Toast::new(ToastKind::Info, tr("vision.nothing_there").text)), window: None }));
                Ok(())
            }
            Err(e) => {
                said.lock().push((here, Said { toast: Some(Toast::new(ToastKind::Error, format!("{e:#}"))), window: None }));
                Err(e)
            }
        }
    });
    ui.state::<State>(state_id()).work.push(Work { task, about });
}
fn ok(text: String) -> Said {
    Said { toast: Some(Toast::new(ToastKind::Ok, text)), window: None }
}
/// What an outline is put on: the effect that is chosen, else the picture of the target.
fn masked(s: &Session) -> Option<String> {
    if let Some(Obj::Fx(c, f)) = s.sub.lead.clone().or_else(|| s.sub.iter().last().cloned()) {
        // (an effect of sound has no outlines)
        if s.f.seq.as_ref().is_some_and(|q| q.picture_fx().any(|e| e.id == f) || q.video.iter().flat_map(|t| &t.clips).any(|x| (c == 0 || x.id == c) && x.fx.iter().any(|e| e.id == f))) {
            return Some(format!("fx:{f}"));
        }
    }
    s.target_video().first().map(|c| format!("clip:{}", c.id))
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    if !matches!(
        id,
        "clip.stabilize"
            | "clip.stabilizeRecorded"
            | "clip.stabilizeFilm"
            | "clip.unstabilize"
            | "clip.reframe"
            | "lens.straighten"
            | "lens.profile"
            | "lens.save"
            | "mask.ellipse"
            | "mask.rectangle"
            | "mask.pen"
            | "window.person"
            | "window.object"
            | "window.depth"
            | "window.sky"
            | "window.pick"
            | "window.remake"
            | "window.paint"
            | "window.erase"
            | "window.clearPaint"
            | "media.quality"
            | "media.bestFrames"
            | "media.look"
    ) {
        return false;
    }
    if !acts(phase) {
        return true;
    }
    let name = ui.cmds.label(id);
    match id {
        "clip.stabilize" | "clip.stabilizeRecorded" | "clip.stabilizeFilm" => {
            let v: Vec<Id> = footage(s).iter().filter(|c| steady(s, c) != Some(true)).map(|c| c.id).collect();
            let mut a = json!({"op": "analyze", "clips": addresses(&v), "label": format!("{name} · {}", super::grade::subject_name(s))});
            if id == "clip.stabilizeRecorded" {
                a["mode"] = json!("gyro")
            }
            if id == "clip.stabilizeFilm" {
                a["mode"] = json!("perforations")
            }
            work(s, ui, &name, "stabilize", About::Clips(v), "stabilize", a, |o| {
                let c = &o["clips"];
                match c.as_array().map(Vec::as_slice) {
                    Some([one]) => {
                        let f = |k: &str| pn_ui::num!("{:.1}", one["shake_px"][k].as_f64().unwrap_or(0.0));
                        ok(trf("vision.shake", &[("a", &f("before")), ("b", &f("after"))]))
                    }
                    _ => Said { toast: None, window: None },
                }
            });
        }
        "clip.unstabilize" => {
            let v: Vec<Id> = footage(s).iter().filter(|c| c.stabilization.is_some()).map(|c| c.id).collect();
            let label = format!("{name} · {}", super::grade::subject_name(s));
            s.run(ui, "stabilize", json!({"op": "remove", "clips": addresses(&v), "label": label}));
        }
        "clip.reframe" => {
            let v: Vec<Id> = footage(s).iter().map(|c| c.id).collect();
            let a = json!({"op": "reframe", "clips": addresses(&v), "label": format!("{name} · {}", super::grade::subject_name(s))});
            work(s, ui, &name, "crop", About::Clips(v), "stabilize", a, |o| {
                let f = |k: &str| format!("{:.0}", o["clips"][0][k].as_f64().unwrap_or(0.0) * 100.0);
                ok(trf("vision.reframed", &[("n", &f("subject_in_safe_area"))]))
            });
        }
        "lens.straighten" => {
            let v: Vec<Id> = footage(s).iter().map(|c| c.id).collect();
            let a = json!({"op": "analyze", "clips": addresses(&v), "label": format!("{name} · {}", super::grade::subject_name(s))});
            work(s, ui, &name, "guides", About::Clips(v), "lens", a, |o| {
                let f = |k: &str| pn_ui::num!("{:.2}", o["clips"][0][k].as_f64().unwrap_or(0.0) * 100.0);
                ok(trf("vision.straight", &[("a", &f("bend_before")), ("b", &f("bend_after"))]))
            });
        }
        "lens.profile" | "lens.save" => {
            let v: Vec<Id> = footage(s).iter().map(|c| c.id).collect();
            let label = format!("{name} · {}", super::grade::subject_name(s));
            let a = match id {
                "lens.profile" => json!({"op": "apply", "clips": addresses(&v), "label": label}),
                _ => json!({"op": "save", "clip": addresses(&v[..v.len().min(1)]).first()}),
            };
            if let Some(o) = s.run(ui, "lens", a).map(|o| o.json) {
                let text = match id {
                    "lens.profile" => trf("vision.profile", &[("name", o["applied"][0]["name"].as_str().unwrap_or(""))]),
                    _ => trf("vision.profile_kept", &[("name", o["name"].as_str().unwrap_or(""))]),
                };
                let any = |k: &str, v: &str| o["applied"].as_array().is_some_and(|a| a.iter().any(|a| a[k] == v));
                let mut text = text;
                for (on, key) in [(any("sensor", "fitted"), "vision.sensor_fitted"), (any("sensor", "unknown"), "vision.sensor_unknown"), (o["note"].is_string() || any("zoom", "unknown"), "vision.zoom_unknown")] {
                    if on {
                        text = format!("{text} · {}", tr(key).text)
                    }
                }
                s.say(ui, text);
            }
        }
        "mask.pen" => {
            if s.viewer.pen.take().is_some() {
                return true;
            }
            let Some(target) = masked(s) else { return true };
            let fx = target.strip_prefix("fx:").and_then(|f| f.parse::<Id>().ok());
            let clip = match fx {
                Some(f) => s.seq().and_then(|q| q.video.iter().flat_map(|t| &t.clips).find(|c| c.fx.iter().any(|e| e.id == f)).map(|c| c.id)).unwrap_or(0),
                None => target[5..].parse().unwrap_or(0),
            };
            // it is drawn on the picture that is shown
            if let Some(c) = s.clip_ref(clip).filter(|c| !c.contains(s.f.t)).cloned() {
                s.place_playhead(c.start, false);
            }
            s.playback().pause();
            s.viewer.pen = Some(crate::viewer::controls::pen::Drawing { target, clip, name: super::grade::subject_name(s), ..Default::default() });
        }
        "mask.ellipse" | "mask.rectangle" => {
            let Some(target) = masked(s) else { return true };
            let shape = if id == "mask.ellipse" { "ellipse" } else { "rectangle" };
            if let Some(o) = s.run(ui, "mask", json!({"op": "add", "target": target, "shape": shape, "label": format!("{name} · {}", super::grade::subject_name(s))})).map(|o| o.json) {
                if let Some(f) = o["fx"].as_str().and_then(|f| f.strip_prefix("fx:")?.parse::<Id>().ok()) {
                    let clip = s.seq().and_then(|q| q.video.iter().flat_map(|t| &t.clips).find(|c| c.fx.iter().any(|e| e.id == f)).map(|c| c.id)).unwrap_or(0);
                    s.set_sub(Obj::Fx(clip, f));
                }
            }
        }
        "window.person" | "window.object" => {
            let person = id == "window.person";
            let (icon, of, none) = if person { ("user", "people", "vision.nobody") } else { ("matte", "objects", "vision.nothing") };
            outline_of(s, ui, &name, icon, json!({"subject": of}), none);
        }
        "window.depth" => outline_of(s, ui, &name, "matte", json!({"subject": "depth"}), "vision.nothing"),
        "window.sky" => outline_of(s, ui, &name, "matte", json!({"subject": "sky"}), "vision.nothing"),
        "window.pick" => {
            s.pick.toggle(Aim::Subject);
        }
        "window.paint" => s.pick.toggle(Aim::Paint),
        "window.erase" => s.pick.toggle(Aim::Erase),
        "window.clearPaint" => {
            if let Some((_, _, w)) = crate::desk::tracker::window(s) {
                s.run(ui, "mask", json!({"op": "paint_clear", "target": format!("window:{}", w.id), "label": name}));
            }
        }
        "window.remake" => {
            let Some((owner, node)) = s.target_node() else { return true };
            let mut a = match s.clip_ref(owner) {
                Some(_) => json!({"op": "make", "clip": format!("clip:{owner}")}),
                None => json!({"op": "make", "target": format!("group:{owner}")}),
            };
            // (what is not on this Mac is made as it was; what is there as this version finds it, in a step that can be undone)
            let again = !lost(s).1;
            if again {
                a["target"] = json!(target_address(s, owner, node));
                (a["again"], a["label"]) = (json!(true), json!(format!("{name} · {}", super::grade::subject_name(s))))
            }
            work(s, ui, &name, "refresh", About::Outline(owner), "mask", a, move |o| Said { toast: made_again(o, again).map(|t| Toast::new(ToastKind::Info, t)), window: None });
        }
        _ => {
            let ids: Vec<Id> = s
                .ids(Kind::Media)
                .into_iter()
                .filter(|i| s.f.p.media.get(i).is_some_and(|m| m.info.has_video() && !m.info.is_still() && !m.offline))
                .collect();
            let best = id == "media.bestFrames";
            let what = match ids[..] {
                [one] => s.name(&Obj::Media(one)),
                _ => trf("browser.n_items", &[("n", &ids.len().to_string())]),
            };
            let addr: Vec<String> = ids.iter().map(|i| format!("media:{i}")).collect();
            if id == "media.look" {
                let label = format!("{name} · {what}");
                let a = json!({"op": "look", "ids": addr, "write": true, "label": label});
                work(s, ui, &name, "text", About::Media(ids), "media_analyze", a, |o| ok(trf("vision.looked", &[("n", &o["kept"].to_string())])));
                return true;
            }
            let a = json!({"op": if best { "best_frames" } else { "quality" }, "ids": addr, "write": true, "label": format!("{name} · {what}")});
            work(s, ui, &name, if best { "star" } else { "focus_peaking" }, About::Media(ids), "media_analyze", a, move |o| {
                let r = o["results"].as_array().cloned().unwrap_or_default();
                if best {
                    let n: usize = r.iter().map(|x| x["frames"].as_array().map_or(0, Vec::len)).sum();
                    return ok(trf("vision.best", &[("n", &n.to_string())]));
                }
                match r.as_slice() {
                    [one] => ok(trf(
                        "vision.judged",
                        &[
                            ("name", one["name"].as_str().unwrap_or("")),
                            ("n", &format!("{:.0}", one["score"].as_f64().unwrap_or(0.0) * 100.0)),
                        ],
                    )),
                    v => ok(trf("vision.judged_n", &[("n", &v.len().to_string())])),
                }
            });
        }
    }
    true
}
/// What is said when masks were made again: of those that were there (`again`) that undo has the old ones, or that they are of this version already.
pub fn made_again(o: &Value, again: bool) -> Option<&'static str> {
    let any = o["made"].as_array().is_some_and(|m| !m.is_empty());
    match (any, again) {
        (true, true) => Some(tr("vision.found_again").text),
        (true, false) => Some(tr("vision.outlines_made").text),
        (false, true) => Some(tr("vision.as_today").text),
        (false, false) => None,
    }
}
/// Everything that the effects of a clip go by is on this Mac.
pub fn found_there(s: &Session, clip: Id) -> bool {
    let Some((c, m)) = s.clip_ref(clip).and_then(|c| Some((c, s.f.p.media.get(&c.media)?))) else { return false };
    let all = pn_render::mattes::wanted(&s.f.p, c);
    !all.is_empty() && all.iter().all(|o| pn_render::mattes::place(o, m, c.stream).is_file())
}
fn addresses(v: &[Id]) -> Vec<String> {
    v.iter().map(|i| format!("clip:{i}")).collect()
}
