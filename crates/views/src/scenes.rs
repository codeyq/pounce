//! The review list of scenes (media-scene-detect): where the scenes of a recording change, looked through in the Inspector of the recording. A press shows the
//! place in the viewer of sources, the box decides whether the recording is divided there, and the threshold looks again. What is chosen becomes subclips, or
//! a timeline that is cut there.
use crate::inspector::grid::Grid;
use crate::inspector::grid::Head;
use crate::objects::Obj;
use crate::session::Session;
use crate::tasks::{Task, TaskState};
use parking_lot::Mutex;
use pn_base::*;
use pn_commands::Ctx;
use pn_commands::bound::Here;
use pn_model::*;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::sync::Arc;

type Id = pn_base::Id;
pub const STRINGS: &[Entry] = &[
    ("scenes.title", "Scenes", "镜头切点"),
    ("scenes.sensitivity", "Sensitivity", "灵敏度"),
    ("scenes.looking", "Looking for cuts", "正在查找切点"),
    ("scenes.none", "One scene, no cuts", "只有一个镜头，没有切点"),
    ("scenes.n", "{n} of {all} chosen", "已选 {n} / {all}"),
    ("scenes.cut", "Cut", "硬切"),
    ("scenes.dissolve", "Dissolve, {n} frames", "叠化，{n} 帧"),
    ("scenes.use", "Divide here", "在此分割"),
    ("scenes.made", "{n} subclips", "{n} 个子片段"),
    ("reason.no_scenes", "Detect scenes first", "请先检测镜头"),
];
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Seconds of the source, and its frame.
    pub t: f64,
    pub frame: i64,
    /// Frames of a dissolve, 0 = a cut.
    pub mixed: i64,
    pub on: bool,
}
type Answer = (Id, Here, std::result::Result<Value, String>);
#[derive(Default)]
pub struct Scenes {
    pub media: Id,
    here: Option<Here>,
    pub sensitivity: f32,
    /// What the slider says.
    pub wanted: f32,
    pub rows: Vec<Row>,
    task: Option<Task>,
    done: Arc<Mutex<Vec<Answer>>>,
    /// Somebody looked.
    pub looked: bool,
}
impl Scenes {
    pub fn chosen(&self) -> Vec<f64> {
        self.rows.iter().filter(|r| r.on).map(|r| r.t).collect()
    }
    fn of(&self, s: &Session) -> bool {
        self.looked && self.here.as_ref().is_some_and(|h| h.is(&s.app.engine.doc))
    }
}
/// Looks for the scenes of a recording; what was chosen of the list before goes.
pub fn look(s: &mut Session, ui: &mut Ui, media: Id, sensitivity: f32) {
    if let Some(t) = s.win.scenes.task.take() {
        t.cancel()
    }
    let (app, here, done, wake) = (s.app.clone(), s.app.here(), s.win.scenes.done.clone(), ui.waker());
    let x = &mut s.win.scenes;
    (x.media, x.here, x.sensitivity, x.wanted, x.looked) = (media, Some(here.clone()), sensitivity, sensitivity, false);
    x.rows.clear();
    let label = format!("{} · {}", ui.cmds.label("media.scenes"), s.name(&Obj::Media(media)));
    let task = s.tasks.spawn(&label, "film", ui.waker(), move |t| {
        let progress = |p: f64, note: &str| t.progress(p as f32, note);
        let cancelled = || t.cancelled();
        let a = json!({"op": "scene_cuts", "ids": [format!("media:{media}")], "sensitivity": sensitivity});
        let r = app.for_project(&here, || app.call(&Ctx { progress: &progress, cancelled: &cancelled, actor: "person" }, "media_analyze", a));
        if !t.cancelled() {
            done.lock().push((media, here.clone(), r.as_ref().map(|o| o.json.clone()).map_err(|e| format!("{e:#}"))));
            wake.wake()
        }
        r.map(drop)
    });
    s.win.scenes.task = Some(task)
}
/// Once per pass.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    let v = std::mem::take(&mut *s.win.scenes.done.lock());
    for (media, here, r) in v {
        if media != s.win.scenes.media || !here.is(&s.app.engine.doc) {
            continue;
        }
        let Ok(o) = r else { continue };
        let int = |v: &Value| v.as_i64().unwrap_or(0);
        s.win.scenes.rows = o["results"][0]["cuts"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|c| Row { t: c["t"].as_f64().unwrap_or(0.0), frame: int(&c["frame"]), mixed: int(&c["frames"]), on: true })
            .collect();
        s.win.scenes.looked = true;
        ui.relayout()
    }
}
pub fn update(s: &Session, ui: &mut Ui) {
    let some = s.win.scenes.of(s) && s.win.scenes.rows.iter().any(|r| r.on);
    for id in ["media.sceneSubclips", "media.sceneTimeline"] {
        ui.cmds.enable(id, if some { Ok(()) } else { Err(tr("reason.no_scenes").text) })
    }
}
/// The section of the Inspector of a recording.
pub fn section(g: &mut Grid, ui: &mut Ui, s: &mut Session, m: &MediaItem) {
    let x = &s.win.scenes;
    let running = x.task.as_ref().is_some_and(|t| t.state() == TaskState::Running);
    if x.media != m.id || !(x.of(s) || running && x.here.as_ref().is_some_and(|h| h.is(&s.app.engine.doc))) {
        return;
    }
    if !g.head(ui, &Head { title: tr("scenes.title").text, ..Head::new("media/scenes") }, false).open {
        return;
    }
    let t = ui.theme;
    let r = ui.alloc_fill(26.0);
    let v = crate::inspector::grid::labelled(ui, r, tr("scenes.sensitivity").text);
    let d = ParamDesc::float("sensitivity", tr("scenes.sensitivity").text).range(0.0, 100.0).def(50.0).unit("%").decimals(0);
    let mut k = s.win.scenes.wanted * 100.0;
    let o = ui.param_look(Place::At(v.mid_strip(22.0)), ParamLook::Inline, &d, &mut k);
    s.win.scenes.wanted = k / 100.0;
    // (looking takes a while: once the hand has let go)
    if (s.win.scenes.wanted - s.win.scenes.sensitivity).abs() > 1e-3 && !o.dragging {
        return look(s, ui, m.id, k / 100.0);
    }
    if running {
        return g.hint(ui, tr("scenes.looking").text, t.text_2);
    }
    let rows = s.win.scenes.rows.clone();
    if rows.is_empty() {
        return g.hint(ui, tr("scenes.none").text, t.text_2);
    }
    let n = rows.iter().filter(|r| r.on).count();
    g.hint(ui, &trf("scenes.n", &[("n", &n.to_string()), ("all", &rows.len().to_string())]), t.text_2);
    let rate = m.info.tc_rate.or(m.info.video.first().map(|v| v.rate)).unwrap_or_default();
    let area = ui.alloc_fill(22.0 * rows.len() as f32);
    for (i, c) in rows.iter().enumerate() {
        let r = rect(area.x, area.y + 22.0 * i as f32, area.w, 22.0);
        if !ui.builds(r) {
            continue;
        }
        let mut b = r.inset2(10.0, 0.0);
        let x = b.cut_l(22.0);
        let mut on = c.on;
        let tc = rate.timecode(c.frame + m.info.start_tc.unwrap_or(0), m.info.drop_frame);
        if Checkbox::new(Caption::keyed(&format!("use.{i}"), tr("scenes.use").text)).at(x).show(ui, &mut on).changed {
            s.win.scenes.rows[i].on = on;
        }
        let id = ui.make_id(("scene", i));
        let o = ui.press_row("scenes", b, id);
        let lit = ui.row_fill(b, false, o.hovered, false);
        let what = if c.mixed > 0 { trf("scenes.dissolve", &[("n", &c.mixed.to_string())]) } else { tr("scenes.cut").text.to_string() };
        ui.draw.text_in(b.cut_l(92.0), &tc, N11, t.promote_if(if c.on { t.text_1 } else { t.text_3 }, lit), Align::Left);
        ui.draw.text_elided(b, &what, T11, t.promote_if(t.text_2, lit), Align::Left, Elide::End);
        ui.node(id, ("scene", i), r, Role::Row, &format!("{tc} {what}"), |n| {
            n.flag(Flags::CHECKED, c.on);
        });
        if o.clicked {
            s.show_source(m.id);
            s.app.engine.source.seek(Time::from_secs(c.t), false)
        }
    }
    g.buttons(ui, &["media.sceneSubclips", "media.sceneTimeline"]);
}
/// The commands; false when it is none of them.
pub fn run(s: &mut Session, ui: &mut Ui, id: &str) -> bool {
    let (media, cuts) = (s.win.scenes.media, s.win.scenes.chosen());
    let name = s.name(&Obj::Media(media));
    let label = format!("{} · {name}", ui.cmds.label(id));
    match id {
        "media.sceneSubclips" => {
            let a = json!({"op": "subclips", "ids": [format!("media:{media}")], "cuts": cuts, "label": label});
            if let Some(o) = s.run(ui, "media_analyze", a) {
                let n = o.json["subclips"].as_array().map_or(0, Vec::len);
                s.toast(ui, Toast::new(ToastKind::Ok, trf("scenes.made", &[("n", &n.to_string())])));
                if let Some(b) = o.json["bin"].as_str().and_then(|b| b.strip_prefix("bin:")).and_then(|b| b.parse().ok()) {
                    crate::verbs::media::reveal(s, ui, Obj::Bin(b))
                }
            }
        }
        "media.sceneTimeline" => {
            let ops = json!([
                {"tool": "timeline", "args": {"op": "from_media", "media": [format!("media:{media}")], "name": name}},
                {"tool": "media_analyze", "args": {"op": "split_at_cuts", "clips": ["all"], "cuts": cuts}},
            ]);
            crate::verbs::media::scenes_timeline(s, ui, &label, ops)
        }
        _ => return false,
    }
    true
}
