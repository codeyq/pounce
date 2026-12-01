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
    ("vision.click_subject", "Click the person or thing · Esc cancels", "点按画面中的人或物 · Esc 取消"),
    ("vision.one_clip", "A place belongs to the picture of one clip", "点选只适用于单个片段的画面"),
    ("vision.not_shown", "The playhead is not in this clip", "播放头不在此片段中"),
    ("vision.typing", "A title is being typed", "正在输入字幕"),
    ("vision.outline_here", "The mask is on this Mac", "遮罩已在本机"),
    ("vision.no_outline", "No outline window here", "此处没有轮廓窗口"),
    ("vision.missing_mask", "The mask is not on this Mac", "遮罩不在本机"),
    ("vision.missing_motion", "The camera motion is not on this Mac: measure it again", "本机没有运动数据:请重新分析"),
    ("vision.shake", "Shake {a} → {b} px", "抖动 {a} → {b} 像素"),
    ("vision.judged", "{name}: {n} of 100", "{name}:{n} 分(满分 100)"),
    ("vision.judged_n", "{n} items judged", "已评估 {n} 项"),
    ("vision.best", "{n} best frames found", "找到 {n} 个最佳帧"),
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
    Some(all.filter(|c| c.group == owner && c.kind == ClipKind::Media && without_footage(s, c.id).is_none()).cloned().collect())
}
/// Whether the mask of an outline window is on this Mac: for a group, what the clip under the playhead shows.
pub fn mask_there(s: &Session, owner: Id, w: &Window) -> bool {
    let of = match of_group(s, owner) {
        Some(v) => v.into_iter().find(|c| c.contains(s.f.t)),
        None => s.seq().and_then(|q| q.clip(owner)).cloned(),
    };
    let Some(c) = of else { return true };
    let (Some(o), Some(m)) = (&w.outline, s.f.p.media.get(&c.media)) else { return true };
    let frame = m.info.video.get(c.stream as usize).map_or(0, |v| v.rate.to_frame(c.source_time(s.f.t)));
    let f = pn_render::mattes::place(&pn_render::mattes::piece(o, frame), m, c.stream);
    s.app.engine.files.exists(&f.to_string_lossy()) != Some(false)
}
fn footage(s: &Session) -> Vec<ClipRef> {
    s.target_video().into_iter().filter(|c| c.kind == ClipKind::Media && no_footage(s, c).is_none()).collect()
}
/// Outline windows of the target's grade whose masks are missing.
fn lost(s: &Session) -> (bool, bool) {
    let Some((owner, node)) = s.target_node() else { return (false, false) };
    let Some(g) = s.grade_with(owner, node) else { return (false, false) };
    let v: Vec<&Window> = g.nodes.iter().flat_map(|n| &n.windows).filter(|w| w.kind == WindowType::Matte).collect();
    (!v.is_empty(), v.iter().any(|w| !mask_there(s, owner, w)))
}
pub fn update(s: &mut Session, ui: &mut Ui) {
    crate::desk::tracker::live(ui, s);
    let st = ui.state::<State>(state_id());
    st.work.retain(|w| w.task.state() == TaskState::Running);
    let said: Vec<(Here, Said)> = std::mem::take(&mut *st.said.lock());
    for (here, x) in said {
        // what it wrote is shown at once
        let p = s.app.engine.doc.snapshot();
        s.f.seq = p.active().cloned();
        s.f.p = p;
        // ids of what it made mean something else in another project
        if let Some((k, n, w)) = x.window.filter(|(k, n, w)| here.is(&s.app.engine.doc) && s.node(*k, *n).is_some_and(|x| x.windows.iter().any(|y| y.id == *w))) {
            s.set_sub(Obj::Window(k, n, w));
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
    ui.cmds.enable("clip.stabilize", can(e).as_ref().map(|_| ()).map_err(|e| e.as_str()));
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
    for id in ["window.person", "window.object"] {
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
    let again = match lost(s) {
        (false, _) => Err(tr("vision.no_outline").text),
        (true, false) => Err(tr("vision.outline_here").text),
        (true, true) if target.is_some_and(|t| segmenting(ui, t.0).is_some()) => Err(tr("vision.busy").text),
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
}
/// Why the subjects of what a grade belongs to cannot be outlined.
fn nothing_to_outline(s: &Session, owner: Id) -> Option<&'static str> {
    match of_group(s, owner) {
        Some(v) => v.is_empty().then(|| tr("vision.no_footage").text),
        None => without_footage(s, owner),
    }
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
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    if !matches!(
        id,
        "clip.stabilize"
            | "clip.unstabilize"
            | "window.person"
            | "window.object"
            | "window.pick"
            | "window.remake"
            | "media.quality"
            | "media.bestFrames"
    ) {
        return false;
    }
    if !acts(phase) {
        return true;
    }
    let name = ui.cmds.label(id);
    match id {
        "clip.stabilize" => {
            let v: Vec<Id> = footage(s).iter().filter(|c| steady(s, c) != Some(true)).map(|c| c.id).collect();
            let a = json!({"op": "analyze", "clips": addresses(&v), "label": format!("{name} · {}", super::grade::subject_name(s))});
            work(s, ui, &name, "stabilize", About::Clips(v), "stabilize", a, |o| {
                let c = &o["clips"];
                match c.as_array().map(Vec::as_slice) {
                    Some([one]) => {
                        let f = |k: &str| format!("{:.1}", one["shake_px"][k].as_f64().unwrap_or(0.0));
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
        "window.person" | "window.object" => {
            let person = id == "window.person";
            let (icon, of, none) = if person { ("user", "people", "vision.nobody") } else { ("matte", "objects", "vision.nothing") };
            outline_of(s, ui, &name, icon, json!({"subject": of}), none);
        }
        "window.pick" => {
            s.pick.toggle(Aim::Subject);
        }
        "window.remake" => {
            let Some((owner, node)) = s.target_node() else { return true };
            let a = match s.clip_ref(owner) {
                Some(_) => json!({"op": "make", "clip": format!("clip:{owner}")}),
                None => json!({"op": "make", "target": target_address(s, owner, node)}),
            };
            work(s, ui, &name, "refresh", About::Outline(owner), "mask", a, |_| Said { toast: None, window: None });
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
fn addresses(v: &[Id]) -> Vec<String> {
    v.iter().map(|i| format!("clip:{i}")).collect()
}
