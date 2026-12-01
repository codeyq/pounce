//! Tracker (C-32): follows what is under the subject window. The graph shows what was written; the analysis itself comes from the engine.
use super::windows::tracked;
use crate::objects::Obj;
use crate::session::Session;
use crate::viewer::state::TrackDots;
use pn_base::*;
use pn_commands::bound::Here;
use pn_model::{Clip, ClipKind, Window, WindowType, schemas};
use pn_ui::prelude::*;
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// How to track; kept for the next window.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Settings {
    /// Index into `MODES`.
    pub mode: usize,
    /// Position, scale, rotation, perspective.
    pub write: [bool; 4],
    /// 0 whole clip, 1 this frame.
    pub frame: usize,
}
pub const MODES: [(&str, &str); 3] = [("region", "desk.region"), ("planar", "desk.planar"), ("point", "desk.point")];
const KEY: &str = "tracker";
pub fn settings(ui: &Ui) -> Settings {
    let v = ui.persist.floats(KEY).unwrap_or_default();
    let g = |i: usize, d: f32| v.get(i).copied().unwrap_or(d);
    Settings { mode: (g(0, 0.0) as usize).min(2), write: [g(1, 1.0) > 0.0, g(2, 1.0) > 0.0, g(3, 1.0) > 0.0, g(5, 1.0) > 0.0], frame: (g(4, 0.0) as usize).min(1) }
}
fn set_settings(ui: &mut Ui, x: Settings) {
    if settings(ui) != x {
        let b = |x: bool| x as u32 as f32;
        ui.persist.set_floats(KEY, &[x.mode as f32, b(x.write[0]), b(x.write[1]), b(x.write[2]), x.frame as f32, b(x.write[3])]);
    }
}
/// The command that analyses motion.
const TOOL: &str = "motion_track";
/// Analysis that is running.
#[derive(Default)]
struct Run {
    task: Option<crate::tasks::Task>,
    /// What the last one found: the window and the report of the command.
    found: Arc<Mutex<Option<(Here, Id, Value)>>>,
    /// The one that runs is to be taken back (G-61).
    back: Arc<AtomicBool>,
    /// Project and window of it, until it has left the viewer.
    at: Option<(Here, String, Id)>,
    follow: Follow,
}
/// The playhead goes along with the frame that is being tracked, until somebody moves it.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
enum Follow {
    #[default]
    No,
    /// Where the playhead was, and where it was put last.
    Yes { home: Time, put: Time },
}
fn run_id() -> pn_ui::prelude::Id {
    pn_ui::prelude::Id::new("tracker.run")
}
type Id = pn_base::Id;
pub fn running(ui: &mut Ui) -> bool {
    ui.state::<Run>(run_id()).task.as_ref().is_some_and(|t| t.state() == crate::tasks::TaskState::Running)
}
/// Follows what is under the subject window; what was written before stays until frames are written over.
pub fn start(ui: &mut Ui, s: &mut Session, name: &str, dir: &str) {
    let Some((_, _, w)) = window(s) else { return };
    if !crate::awake::may_start(s, ui, &format!("window:{}", w.id)) {
        return;
    }
    let x = settings(ui);
    let planar = MODES[x.mode].0 == "planar";
    let write: Vec<&str> = ["position", "scale", "rotation", "perspective"].into_iter().zip(x.write).filter(|p| p.1 && (p.0 != "perspective" || planar || tilted(&w))).map(|p| p.0).collect();
    let label = format!("{name} · {}", super::windows::kind_name(w.kind));
    let args = json!({"op": "run", "target": format!("window:{}", w.id), "direction": dir, "model": MODES[x.mode].0, "write": write, "range": if x.frame == 1 { "frame" } else { "clip" }, "at": "playhead", "label": label});
    let (app, here) = (s.app.clone(), s.app.here());
    let t = app.engine.playback.position();
    let run = ui.state::<Run>(run_id());
    run.at = Some((here.clone(), s.f.p.uuid.clone(), w.id));
    run.follow = Follow::Yes { home: t, put: t };
    run.back = Arc::default();
    let (found, back) = (run.found.clone(), run.back.clone());
    *found.lock() = None;
    let t = s.tasks.spawn(name, "tracker", ui.waker(), move |t| {
        let c = pn_commands::Ctx { actor: "person", progress: &|p, n| t.progress(p as f32, n), cancelled: &|| t.cancelled() };
        let o = app.for_project(&here, || app.call(&c, TOOL, args))?;
        if back.load(Ordering::SeqCst) {
            // only the step it made: what somebody did since stays
            let doc = &app.engine.doc;
            if o.json["rev"].as_u64() == Some(doc.revision()) {
                doc.undo();
            }
            return Ok(());
        }
        *found.lock() = Some((here, w.id, o.json));
        Ok(())
    });
    ui.state::<Run>(run_id()).task = Some(t);
}
/// What the running track has found so far goes to the viewer, whatever page is shown. Once per pass, before the panels.
pub fn live(ui: &mut Ui, s: &mut Session) {
    let runs = running(ui);
    let run = ui.state::<Run>(run_id());
    let Some((begun, project, window)) = run.at.clone() else { return };
    let play = s.app.engine.playback.clone();
    let here = begun.is(&s.app.engine.doc);
    let found = if runs && here { pn_commands::tools::tracking(&project, window) } else { None };
    if let Follow::Yes { put, .. } = &mut run.follow {
        if play.position() != *put || play.state().playing {
            // somebody looks at something else
            run.follow = Follow::No
        } else if let Some(l) = found.as_ref().filter(|l| s.seq().is_some_and(|q| q.id == l.seq)) {
            play.seek(l.t, false);
            *put = play.position();
            s.f.t = *put
        }
    }
    s.viewer.track = match found {
        Some(l) => {
            let v = |p: &[f32; 2]| vec2(p[0], p[1]);
            TrackDots { window, outline: l.outline.iter().map(v).collect(), points: l.points.iter().map(|p| (v(&p.0), p.1)).collect(), boxes: vec![] }
        }
        // the first frame is still being read
        None if runs && here => TrackDots { window, ..Default::default() },
        None => TrackDots::default(),
    };
    if !runs {
        run.at = None;
        if let (Follow::Yes { home, .. }, true) = (std::mem::take(&mut run.follow), here) {
            play.seek(home, false);
            s.f.t = play.position()
        }
    }
}
/// Keeps what exists.
pub fn stop(ui: &mut Ui, _s: &mut Session) {
    if let Some(t) = &ui.state::<Run>(run_id()).task {
        t.cancel();
    }
}
/// Esc: stops and restores what was there before (G-61). False: nothing is running.
pub fn take_back(ui: &mut Ui) -> bool {
    if !running(ui) {
        return false;
    }
    let run = ui.state::<Run>(run_id());
    run.back.store(true, Ordering::SeqCst);
    if let Some(t) = &run.task {
        t.cancel();
    }
    true
}
/// Why tracking cannot start, None = it can.
pub fn reason(s: &Session) -> Option<&'static str> {
    let w = s.sub.iter().any(|o| matches!(s.settle(o.clone()), Obj::Window(..)) || matches!(s.node_of(o), Some((k, n)) if s.node(k, n).is_some_and(|n| !n.windows.is_empty())));
    if !w {
        return Some(tr("desk.no_window_subject").text);
    }
    if pn_commands::find(TOOL).is_none() {
        return Some(tr("reason.not_built").text);
    }
    let (owner, _, w) = window(s)?;
    without_footage(s, owner).or_else(|| matches!(w.kind, WindowType::Matte | WindowType::Unknown).then(|| tr("vision.outline_by_itself").text))
}
/// Why the owner of a grade has no footage that could be followed (G-73).
pub fn without_footage(s: &Session, owner: Id) -> Option<&'static str> {
    let Some(c) = s.clip_ref(owner) else {
        let line = s.seq().is_some_and(|q| q.id == owner);
        return Some(tr(if line { "track.timeline" } else { "track.group" }).text);
    };
    no_footage(s, c)
}
/// Why a clip has no footage that could be followed.
pub fn no_footage(s: &Session, c: &Clip) -> Option<&'static str> {
    let k = match c.kind {
        ClipKind::Media => {
            let m = s.f.p.media.get(&c.media);
            return match m {
                Some(m) if m.offline => Some(tr("track.offline").text),
                Some(m) if m.info.is_still() => Some(tr("track.still").text),
                _ => None,
            };
        }
        ClipKind::Compound => "track.compound",
        ClipKind::Multicam => "track.multicam",
        ClipKind::Adjustment => "track.adjustment",
        _ => "track.generated",
    };
    Some(tr(k).text)
}
/// The subject window, else the first one of the target node.
pub fn window(s: &Session) -> Option<(Id, Id, Window)> {
    let find = |k: Id, n: Id, w: Id| s.node(k, n).and_then(|x| x.windows.iter().find(|x| x.id == w)).map(|x| (k, n, x.clone()));
    for o in s.pinned_windows().iter().chain(s.sub.iter()) {
        let mut cur = Some(s.settle(o.clone()));
        while let Some(o) = cur {
            if let Obj::Window(k, n, w) = o {
                return find(k, n, w);
            }
            cur = o.parent().map(|p| s.settle(p)).filter(|p| p.kind().is_part());
        }
    }
    let (k, n) = s.target_node()?;
    let w = s.node(k, n)?.windows.first()?.id;
    find(k, n, w)
}
pub fn body(ui: &mut Ui, s: &mut Session, area: Rect) {
    let mut d = settings(ui);
    let mut r = area.inset2(dim::PAD, dim::PAD_V);
    let row = r.cut_t(22.0);
    let names = r.w >= 520.0;
    ui.row_in(row, |ui| {
        ui.gap(4.0);
        for c in ["track.backward", "track.forward", "track.both", "track.stop", "track.clear"] {
            if names {
                Button::cmd(c).small().show(ui);
            } else {
                IconButton::cmd(c).show(ui);
            }
        }
    });
    if let Some(t) = ui.state::<Run>(run_id()).task.clone().filter(|t| t.state() == crate::tasks::TaskState::Running) {
        r.cut_t(4.0);
        let p = t.fraction().unwrap_or(0.0);
        let at = r.cut_t(16.0);
        Progress::new(tr("grade.tracking"), p).text(&format!("{:.0} %", p * 100.0)).at(at).show(ui);
    }
    r.cut_t(6.0);
    let mut line = r.cut_t(22.0);
    r.cut_t(6.0);
    let modes: Vec<Choice> = MODES.iter().map(|m| Choice::new(m.0, tr(m.1).text)).collect();
    Dropdown::new(super::cap("desk.track_mode"), &modes).at(line.cut_l(84.0)).show(ui, &mut d.mode);
    line.cut_l(8.0);
    let planar = MODES[d.mode.min(2)].0 == "planar";
    for (i, k) in ["desk.track_pos", "desk.track_scale", "desk.track_rot", "desk.track_persp"].into_iter().enumerate().filter(|x| x.0 < 3 || planar) {
        let w = (ui.draw.text.width(tr(k).text, T11) + 26.0).min(line.w);
        Checkbox::new(tr(k)).at(line.cut_l(w)).show(ui, &mut d.write[i]);
        line.cut_l(4.0);
    }
    let range = [Choice::new("clip", tr("desk.whole_clip").text), Choice::new("frame", tr("desk.this_frame").text)];
    if line.w >= 60.0 {
        Dropdown::new(super::cap("desk.track_range"), &range).at(line.cut_r(line.w.min(96.0))).show(ui, &mut d.frame);
    }
    set_settings(ui, d);
    graph(ui, s, r);
}
/// Tracking has turned it away from the picture somewhere.
fn tilted(w: &Window) -> bool {
    ["track_shear", "track_persp"].iter().any(|p| w.params.animated(p) || !w.params.is_default(p))
}
/// What was written, over the clip's time; an axis (GT-8).
fn graph(ui: &mut Ui, s: &mut Session, r: Rect) {
    let th = ui.theme;
    let r = ui.draw.snap_rect(r);
    ui.draw.rect(r, th.bg_well);
    let Some((owner, _, w)) = window(s) else {
        ui.draw.text_in(r, tr("desk.no_window_subject").text, T11, th.text_3, Align::Center);
        return;
    };
    if let Some(why) = without_footage(s, owner) {
        EmptyState { icon: "tracker", text: why, hint: "", cmds: &[] }.show(ui, r);
        return;
    }
    let Some(c) = s.seq().and_then(|q| q.clip(owner)).cloned() else { return };
    let hair = ui.draw.hair();
    for i in 1..4 {
        ui.draw.rect(rect(r.x, ui.draw.snap(r.y + r.h * i as f32 / 4.0), r.w, hair), if i == 2 { th.grat_1 } else { th.grat_2 });
    }
    let id = ui.make_id("axis");
    let o = ui.interact(r, id, Sense::CLICK | Sense::DRAG);
    if o.pressed || o.held && o.delta != vec2(0.0, 0.0) {
        let k = ((ui.input.mouse.x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0);
        let t = (c.start + c.dur.mul_f64(k as f64)).min(c.end() - s.rate().frame_dur());
        s.place_playhead(t, true);
    }
    ui.node(id, "axis", r, Role::Canvas, tr("desk.tracker").text, |_| {});
    let local = |k: f32| c.key_origin + c.dur.mul_f64(k as f64);
    let sch = schemas::window();
    if tracked(&w) {
        let n = (r.w / 2.0).ceil() as usize;
        let value = |line: usize, k: f32| -> f32 {
            let t = local(k);
            match line {
                0 => w.params.value(sch, "track_pos", t)[0] * 2.0,
                1 => w.params.value(sch, "track_pos", t)[1] * 2.0,
                2 => w.params.value(sch, "track_scale", t)[0].max(0.01).log2(),
                3 => w.params.value(sch, "track_rotation", t)[0] / 90.0,
                // how far it is turned away
                _ => {
                    let v = w.params.value(sch, "track_persp", t);
                    v[0].hypot(v[1])
                }
            }
        };
        let count = if tilted(&w) { 5 } else { 4 };
        let lines: Vec<Vec<f32>> = (0..count).map(|l| (0..=n).map(|i| value(l, i as f32 / n as f32)).collect()).collect();
        // the largest motion fills the height: how it moves matters, the numbers stand with the keyframes
        let most = lines.iter().flatten().fold(0.005f32, |m, v| m.max(v.abs()));
        let y = |v: f32| r.cy() - (v / most * 0.42).clamp(-0.5, 0.5) * r.h;
        ui.draw.push_clip(r);
        let names = ["X", "Y", tr("desk.scale").text, tr("desk.rotation").text, tr("desk.track_persp").text];
        let mut right = r.r() - 6.0;
        for (line, col) in [th.ch_r, th.ch_g, th.ch_b, th.ch_y, th.info].into_iter().enumerate().take(count).rev() {
            let pts: Vec<Vec2> = lines[line].iter().enumerate().map(|(i, v)| vec2(r.x + i as f32 / n as f32 * r.w, y(*v))).collect();
            ui.draw.polyline(&pts, 1.0, col, false);
            let w = ui.draw.text.width(names[line], N10).ceil();
            ui.draw.text_in(rect(right - w, r.y + 3.0, w + 1.0, 14.0), names[line], N10, col, Align::Left);
            right -= w + 8.0;
        }
        for p in ["track_pos", "track_scale", "track_rotation", "track_persp"] {
            for k in w.params.keys(p).into_iter().flat_map(|k| k.iter()).take(2000) {
                let x = (k.t - c.key_origin).secs() / c.dur.secs().max(1e-9);
                let line = match p { "track_pos" => 0, "track_scale" => 2, "track_rotation" => 3, _ => 4 };
                ui.draw.circle(vec2(r.x + x as f32 * r.w, y(value(line, x as f32))), 1.5, th.text_2);
            }
        }
        ui.draw.pop_clip();
    }
    // where the analysis was unsure
    let found = ui.state::<Run>(run_id()).found.clone();
    if let Some((_, _, v)) = found.lock().as_ref().filter(|f| f.1 == w.id && f.0.is(&s.app.engine.doc)) {
        let secs = |x: &Value| x.get("s").unwrap_or(x).as_f64();
        for (key, col) in [("weak", th.warn), ("lost", th.err)] {
            for run in v.get(key).and_then(|x| x.as_array()).into_iter().flatten() {
                let (Some(a), Some(b)) = (secs(&run["from"]), secs(&run["to"])) else { continue };
                let x = |t: f64| r.x + ((t - c.start.secs()) / c.dur.secs().max(1e-9)).clamp(0.0, 1.0) as f32 * r.w;
                ui.draw.rect(rect(x(a), r.b() - 3.0, (x(b) - x(a)).max(2.0), 3.0), col);
            }
        }
        let num = |k: &str| v.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0);
        let text = trf("desk.track_found", &[("n", &format!("{:.0}", num("frames"))), ("c", &format!("{:.0}", num("confidence") * 100.0)), ("e", &format!("{:.2}", num("error_px")))]);
        ui.draw.text_in(rect(r.x + 6.0, r.y + 3.0, r.w - 12.0, 14.0), &text, T10, th.text_3, Align::Left);
    }
    if c.contains(s.f.t) {
        let x = r.x + ((s.f.t - c.start).secs() / c.dur.secs().max(1e-9)) as f32 * r.w;
        ui.draw.rect(rect(ui.draw.snap(x), r.y, 1.0, r.h), th.accent);
    }
    if !tracked(&w) {
        // on a plate, so that no line runs through it
        let text = tr("desk.not_tracked").text;
        let plate = r.centered((ui.draw.text.width(text, T11).ceil() + 16.0).min(r.w), 18.0f32.min(r.h));
        ui.draw.rect(plate, th.bg_well);
        ui.draw.text_in(plate, text, T11, th.text_3, Align::Center);
    }
}
/// Removes what tracking wrote.
pub fn clear(ui: &mut Ui, s: &mut Session) {
    let Some((_, _, w)) = window(s) else { return };
    let label = ui.cmds.label("track.clear");
    s.run(ui, "param_set", json!({"target": format!("window:{}", w.id), "values": {"track_pos": null, "track_scale": null, "track_rotation": null, "track_shear": null, "track_persp": null}, "label": label}));
}
