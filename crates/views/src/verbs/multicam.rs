//! Multicam clips, recordings on one clock, takes, and trimming while playing: registry commands of these, through pn-commands.
use super::acts;
use super::cut::label;
use super::sync::{self, What};
use crate::objects::{Edge, Kind};
use crate::session::Session;
use parking_lot::Mutex;
use pn_base::*;
use pn_commands::Ctx;
use pn_model::edit as ed;
use pn_model::*;
use pn_model::timelines::Glance;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::{CmdPhase, Key, Toast, ToastKind, Ui, tr};
use serde_json::{Value, json};
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("mc.need_clips", "Select two or more clips", "请选择两个或更多片段"),
    ("mc.need_sound", "Select pictures and sound files", "请选择视频和录音文件"),
    ("mc.need_take", "Select media, and a clip in the timeline", "请选择素材，并选中时间线上的片段"),
    ("mc.no_takes", "This clip has no takes", "此片段没有备选条次"),
    ("mc.made", "{name}: {n} angles", "{name}：{n} 个机位"),
    ("mc.left_out", "{n} left out: {why}", "{n} 个未加入：{why}"),
    ("mc.groups", "{n} multicam clips made, {m} items by themselves", "已建 {n} 个多机位片段，{m} 个素材单独留下"),
    ("mc.attached", "Sound kept with {n} items", "已为 {n} 个素材保存外录声音"),
    ("mc.aligned", "{n} clips in sync, {m} left in place", "{n} 个片段已对齐，{m} 个保持原位"),
    ("mc.live", "Live switching", "实时切换"),
    ("mc.no_page", "No more angles", "没有更多机位"),
    ("mc.dynamic", "Dynamic trim", "动态修剪"),
    ("mc.dynamic_hint", "{n} frames · K or release T: trim here · Esc: leave as it was", "{n} 帧 · K 或松开 T：修剪到此 · Esc：保持原样"),
    ("mc.dynamic_start", "Hold T and press J or L: the edit moves while it plays", "按住 T 并按 J 或 L：边播放边移动剪辑点"),
    ("mc.no_cameras", "There is no multicam clip in this project", "项目中没有多机位片段"),
    ("mc.no_marks", "Mark a moment for replay first", "请先标记要回放的时刻"),
    ("mc.marked", "{name} is marked", "已标记 {name}"),
    ("mc.replays", "Replays at the end of the timeline {name}: {n}", "{n} 段回放已加到时间线“{name}”末尾"),
    ("mc.voice_found", "{n} cuts found: see the Inspector", "找到 {n} 个切点：见检查器"),
];
type Why = Result<(), &'static str>;
fn when(ok: bool, key: &'static str) -> Why {
    if ok { Ok(()) } else { Err(tr(key).text) }
}
fn addr(id: Id) -> String {
    format!("clip:{id}")
}
/// What lives between frames: the live pass, cuts found by voice, the trim that plays.
#[derive(Default)]
pub struct State {
    pass: u64,
    was_playing: bool,
    pub voice: Option<Voice>,
    found: Arc<Mutex<Option<(Id, Id, Value)>>>,
    looking: Option<crate::tasks::Task>,
    dynamic: Option<Dynamic>,
}
/// Cuts that were found and are not made yet.
#[derive(Clone)]
pub struct Voice {
    pub seq: Id,
    pub clip: Id,
    pub cuts: Vec<VoiceCut>,
}
#[derive(Clone)]
pub struct VoiceCut {
    pub frame: i64,
    pub seconds: f64,
    pub angle: usize,
    pub name: String,
    pub why: String,
}
impl Voice {
    /// The call that makes them.
    pub fn call(&self, label: &str) -> Value {
        let cuts: Vec<Value> = self.cuts.iter().map(|c| json!({"at": format!("{}f", c.frame), "angle": c.angle})).collect();
        json!({"op": "switch", "clip": addr(self.clip), "cuts": cuts, "timeline": format!("timeline:{}", self.seq), "label": label})
    }
}
fn state(ui: &mut Ui) -> &mut State {
    ui.state::<State>(pn_ui::core::Id::new("verbs.multicam"))
}
pub fn voice(ui: &mut Ui) -> Option<Voice> {
    state(ui).voice.clone()
}
pub fn drop_voice(ui: &mut Ui) {
    state(ui).voice = None;
}
/// Looking for voices right now.
pub fn listening(ui: &mut Ui) -> Option<crate::tasks::Task> {
    state(ui).looking.clone().filter(|t| t.state() == crate::tasks::TaskState::Running)
}
/// The multicam clip that the keys and the grid act on.
pub fn target(s: &Session) -> Option<ClipRef> {
    crate::viewer::angles::target(s).or_else(|| s.target_clip().filter(|c| c.kind == ClipKind::Multicam))
}
/// Shows an angle from the playhead on: a cut while it is inside the clip, else the whole clip. Cuts that are made while playing are one step
/// until playing stops.
pub fn cut_to(s: &mut Session, ui: &mut Ui, c: &Clip, angle: usize, name: &str) {
    let Some(q) = s.seq().cloned() else { return };
    // the press, not the last picture that was drawn
    let t = if s.f.playing { s.playback().position() } else { s.f.t };
    let t = q.rate.snap_down(t);
    // a cut that came late belongs to the clip that plays by now
    let c = match q.find(c.id) {
        Some((k, _, x)) if !(x.start <= t && t < x.end()) && s.f.playing => k.at(t).map(|x| x.1.clone()).filter(|x| x.sequence == c.sequence && x.kind == ClipKind::Multicam),
        Some((_, _, x)) => Some(x.clone()),
        None => None,
    };
    let Some(c) = c else {
        ui.set_hint(tr("cut.not_multicam").text);
        return;
    };
    let cut = t > c.start && t < c.end();
    let mut a = json!({"op": "switch", "clip": addr(c.id), "angle": angle, "at": format!("{}f", q.rate.to_frame(t)), "cut": cut, "label": format!("{name} · {}", c.name)});
    if s.f.playing {
        a["pass"] = json!(state(ui).pass.to_string());
        a["label"] = json!(format!("{} · {}", tr("mc.live").text, c.name));
    }
    s.run(ui, "multicam", a);
}
/// A number key.
pub fn press(s: &mut Session, ui: &mut Ui, n: usize) {
    let Some(c) = target(s) else {
        ui.set_hint(tr("cut.not_multicam").text);
        return;
    };
    let angle = n.saturating_sub(1);
    let name = s.f.p.seq(c.sequence).map(|q| ed::angle_name(q, angle).to_string()).unwrap_or_default();
    let name = if name.is_empty() { format!("{} {n}", tr("viewer.angle").text) } else { name };
    cut_to(s, ui, &c, angle, &name);
}
fn media(s: &Session) -> Vec<Arc<MediaItem>> {
    s.ids(Kind::Media).into_iter().filter_map(|i| s.f.p.media.get(&i).cloned()).collect()
}
/// Clips that are selected by hand, their linked sound left out.
fn pictures(s: &Session) -> Vec<ClipRef> {
    let mut seen = std::collections::HashSet::<Id, crate::session::IdBuild>::default();
    s.target_clips().into_iter().filter(|c| c.link == 0 || seen.insert(c.link)).collect()
}
/// The cameras that replays are made of: the multicam timeline that is open, that of the multicam clip under the hand or the playhead, or the only one.
/// At a glance: the only one is not read for it.
fn cameras_seen(s: &Session) -> Option<Glance> {
    if let Some(q) = s.seq().filter(|q| q.multicam) {
        return Some(Glance::of(q));
    }
    if let Some(q) = target(s).and_then(|c| s.f.p.seq(c.sequence)).filter(|q| q.multicam) {
        return Some(Glance::of(q));
    }
    let mut all = s.f.p.sequences.glances().filter(|q| q.multicam);
    all.next().filter(|_| all.next().is_none())
}
fn cameras(s: &Session) -> Option<SequenceRef> {
    cameras_seen(s).and_then(|g| s.f.p.seq(g.id).cloned())
}
/// A moment is marked where the playhead is on the clock of the cameras (without one there: where their files have come to); or what is marked becomes replays.
fn replay(s: &mut Session, ui: &mut Ui, build: bool) {
    let Some(q) = cameras(s) else { return ui.set_hint(tr("mc.no_cameras").text) };
    let mut a = json!({"op": if build { "replay" } else { "mark" }, "multicam": format!("timeline:{}", q.id)});
    if build {
        // (a movie that can be seen through, chosen in the pool)
        if let [m] = &media(s)[..]
            && m.info.video.first().is_some_and(|v| v.alpha)
            && !m.info.is_still()
        {
            a["stinger"] = json!(format!("media:{}", m.id))
        }
        if let Some(o) = s.run(ui, "capture", a) {
            let n = o.json["replays"].as_array().map_or(0, Vec::len).to_string();
            s.toast(ui, Toast::new(ToastKind::Ok, trf("mc.replays", &[("n", &n), ("name", o.json["name"].as_str().unwrap_or(""))])))
        }
        return;
    }
    if s.seq().is_some_and(|x| x.id == q.id) {
        a["at"] = json!(format!("{}f", q.rate.to_frame(s.f.t)))
    } else if let Some(c) = target(s).filter(|c| c.sequence == q.id && s.f.t >= c.start && s.f.t < c.end()) {
        a["at"] = json!(format!("{}f", q.rate.to_frame(c.source_time(s.f.t))))
    }
    if let Some(o) = s.run(ui, "capture", a) {
        s.toast(ui, Toast::new(ToastKind::Ok, trf("mc.marked", &[("name", o.json["name"].as_str().unwrap_or(""))])))
    }
}
/// Commands that say how many angles the grid has.
const GRID: [(&str, u8); 6] = [("multicam.gridAll", 0), ("multicam.grid2", 2), ("multicam.grid4", 4), ("multicam.grid9", 9), ("multicam.grid16", 16), ("multicam.grid25", 25)];
pub fn update(s: &mut Session, ui: &mut Ui) {
    let m = media(s);
    let (pictured, sounds) = (m.iter().filter(|m| m.info.has_video()).count(), m.iter().filter(|m| !m.info.has_video() && m.info.has_audio()).count());
    let mc = target(s);
    let clip = s.target_clip();
    let takes = clip.as_ref().map_or(0, |c| c.takes.len());
    ui.cmds.enable("multicam.group", when(s.f.p.media.len() > 1, "cut.need_media"));
    if !s.win.cinema {
        s.viewer.grid_full = false;
    }
    ui.cmds.enable("multicam.fullScreen", when(mc.is_some() || s.viewer.grid_full, "cut.not_multicam"));
    ui.cmds.set_on("multicam.fullScreen", s.viewer.grid_full);
    let pages = mc.as_ref().and_then(|c| s.f.p.seq(c.sequence)).map_or(0, |q| crate::viewer::angles::Grid::of(s.viewer.grid, q.video.len().max(q.audio.len()), 0).pages);
    let page = s.viewer.grid_page as usize;
    for (id, there) in [("multicam.previousPage", page > 0), ("multicam.nextPage", page + 1 < pages)] {
        ui.cmds.enable(id, if pages == 0 { when(false, "cut.not_multicam") } else { when(there, "mc.no_page") });
    }
    for (id, n) in GRID {
        ui.cmds.set_on(id, s.viewer.grid == n);
    }
    for id in ["multicam.voice", "multicam.flatten", "multicam.resync"] {
        ui.cmds.enable(id, when(mc.is_some(), "cut.not_multicam"));
    }
    let cams = cameras_seen(s);
    ui.cmds.enable("multicam.markReplay", when(cams.is_some(), "mc.no_cameras"));
    ui.cmds.enable("multicam.replays", cams.map_or(when(false, "mc.no_cameras"), |q| when(q.marks > 0, "mc.no_marks")));
    ui.cmds.enable("multicam.follow", when(mc.is_some(), "cut.not_multicam"));
    ui.cmds.enable("multicam.ownGrade", when(mc.is_some(), "cut.not_multicam"));
    let inner = mc.as_ref().and_then(|c| s.f.p.seq(c.sequence)).cloned();
    ui.cmds.set_on("multicam.follow", inner.as_ref().is_some_and(|q| q.angle_sound == AngleSound::Follow));
    ui.cmds.set_on("multicam.ownGrade", mc.as_ref().is_some_and(|c| ed::Graded::of(c) == ed::Graded::Replace));
    ui.cmds.enable("media.syncSound", when(pictured > 0 && sounds > 0, "mc.need_sound"));
    ui.cmds.enable("media.detachSound", when(m.iter().any(|m| !m.synced.is_empty()), "mc.need_sound"));
    ui.cmds.enable("clip.align", when(s.sel.len() > 1 && pictures(s).len() > 1, "mc.need_clips"));
    ui.cmds.enable("take.add", when(!m.is_empty() && s.clip_under_playhead().is_some(), "mc.need_take"));
    for id in ["take.next", "take.prev", "take.finalise"] {
        ui.cmds.enable(id, when(takes > 1, "mc.no_takes"));
    }
    // a pass ends with the playing
    let playing = s.f.playing;
    let st = state(ui);
    if st.was_playing && !playing {
        st.pass += 1;
    }
    st.was_playing = playing;
    // what was found meanwhile
    let found = st.found.lock().take();
    if let Some((seq, clip, v)) = found {
        let cuts: Vec<VoiceCut> = v["cuts"]
            .as_array()
            .map(|l| {
                l.iter()
                    .map(|c| VoiceCut {
                        frame: c["at"]["f"].as_i64().unwrap_or(0),
                        seconds: c["seconds"].as_f64().unwrap_or(0.0),
                        angle: c["angle"].as_u64().unwrap_or(0) as usize,
                        name: c["name"].as_str().unwrap_or("").into(),
                        why: c["why"].as_str().unwrap_or("").into(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let text = trf("mc.voice_found", &[("n", &cuts.len().to_string())]);
        state(ui).voice = Some(Voice { seq, clip, cuts });
        s.toast(ui, Toast::new(ToastKind::Info, text));
    }
    // cuts for a clip that is gone are gone
    let gone = state(ui).voice.as_ref().is_some_and(|v| s.f.p.seq(v.seq).and_then(|q| q.clip(v.clip)).is_none());
    if gone {
        state(ui).voice = None;
    }
    follow_trim(s, ui);
}
/// Runs a slow command in the background and says how it went.
fn later(s: &mut Session, ui: &mut Ui, id: &str, what: &str, tool: &'static str, mut args: Value, say: impl Fn(&Value) -> Option<Toast> + Send + 'static) {
    let name = ui.cmds.label(id);
    args["label"] = json!(if what.is_empty() { name.clone() } else { format!("{name} · {what}") });
    super::grade::background(s, ui, &name, "sync", tool, args, move |v| say(v).map(|t| t.text));
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    if !acts(phase) {
        return false;
    }
    if let Some(n) = id.strip_prefix("angle.").and_then(|n| n.parse::<usize>().ok()) {
        press(s, ui, n);
        return true;
    }
    // what carries the number: an angle, a photo, an item of the pool
    if let Some(n) = id.strip_prefix("number.").and_then(|n| n.parse::<usize>().ok()) {
        if target(s).is_some() || !crate::photo_grid::number(s, ui, n) && !super::media::number(s, ui, n) {
            press(s, ui, n)
        }
        return true;
    }
    if let Some((_, n)) = GRID.iter().find(|x| x.0 == id) {
        crate::viewer::angles::set_grid(s, *n);
        let name = ui.cmds.label(id);
        ui.set_hint(&name);
        ui.relayout();
        return true;
    }
    match id {
        "multicam.previousPage" => s.viewer.grid_page = s.viewer.grid_page.saturating_sub(1),
        // (the grid keeps to the pages that there are)
        "multicam.nextPage" => s.viewer.grid_page += 1,
        "multicam.fullScreen" => {
            let on = !(s.viewer.grid_full && s.win.cinema);
            super::view::set_cinema(s, ui, on);
            s.viewer.grid_full = on;
        }
        "clip.multicam" => {
            let m = media(s);
            if m.len() < 2 {
                ui.set_hint(tr("cut.need_media").text);
                return true;
            }
            let name = file_stem(&m[0].name).to_string();
            sync::open(s, ui, "clip.multicam", name.clone(), What::Angles { media: m.iter().map(|x| x.id).collect(), name });
        }
        "multicam.group" => {
            let ids: Vec<String> = media(s).iter().map(|x| format!("media:{}", x.id)).collect();
            let mut a = json!({"op": "auto_group"});
            if ids.len() > 1 {
                a["media"] = json!(ids);
            }
            later(s, ui, id, "", "multicam", a, |v| {
                let n = |k: &str| v[k].as_array().map_or(0, |a| a.len()).to_string();
                Some(Toast::new(ToastKind::Ok, trf("mc.groups", &[("n", &n("groups")), ("m", &n("ungrouped"))])))
            });
        }
        "multicam.voice" => {
            if let Some(c) = target(s) {
                listen(s, ui, &c, &json!({}));
            }
        }
        "multicam.flatten" => {
            let v: Vec<ClipRef> = s.target_clips().into_iter().filter(|c| c.kind == ClipKind::Multicam).collect();
            if v.is_empty() {
                ui.set_hint(tr("cut.not_multicam").text);
                return true;
            }
            let l = label(ui, id, &v);
            s.run(ui, "multicam", json!({"op": "flatten", "clips": v.iter().map(|c| addr(c.id)).collect::<Vec<_>>(), "label": l}));
        }
        "multicam.markReplay" | "multicam.replays" => replay(s, ui, id == "multicam.replays"),
        "multicam.resync" => {
            if let Some(c) = target(s) {
                sync::open(s, ui, "multicam.resync", c.name.clone(), What::Again { clip: c.id });
            }
        }
        "multicam.follow" => {
            if let Some(c) = target(s) {
                let follow = s.f.p.seq(c.sequence).is_some_and(|q| q.angle_sound == AngleSound::Follow);
                sound(s, ui, &c, if follow { "locked" } else { "follow" }, None);
            }
        }
        "multicam.ownGrade" => {
            if let Some(c) = target(s) {
                let on = ed::Graded::of(&c) == ed::Graded::Replace;
                grade(s, ui, &c, if on { ed::Graded::Over } else { ed::Graded::Replace });
            }
        }
        "media.syncSound" => {
            let (pictures, sounds): (Vec<_>, Vec<_>) = media(s).into_iter().partition(|x| x.info.has_video());
            let Some(first) = pictures.first().map(|x| x.name.clone()) else { return true };
            let ids = |v: Vec<Arc<MediaItem>>| v.iter().map(|x| x.id).collect();
            sync::open(s, ui, "media.syncSound", first, What::Sound { pictures: ids(pictures), sounds: ids(sounds) });
        }
        "media.detachSound" => {
            let ids: Vec<String> = media(s).iter().filter(|m| !m.synced.is_empty()).map(|x| format!("media:{}", x.id)).collect();
            let l = ui.cmds.label(id);
            s.run(ui, "media_sync", json!({"op": "detach", "ids": ids, "label": l}));
        }
        "clip.align" => {
            let v = pictures(s);
            let ids: Vec<String> = v.iter().map(|c| addr(c.id)).collect();
            let lead = s.target_clip().map(|c| addr(c.id)).filter(|a| ids.contains(a)).unwrap_or_else(|| ids[0].clone());
            let what = v.first().map(|c| c.name.clone()).unwrap_or_default();
            sync::open(s, ui, "clip.align", what, What::Clips { all: ids, lead });
        }
        "take.add" => {
            let (m, c) = (media(s), s.clip_under_playhead());
            if let (false, Some(c)) = (m.is_empty(), c) {
                let l = label(ui, id, std::slice::from_ref(&c));
                let ids: Vec<String> = m.iter().map(|x| format!("media:{}", x.id)).collect();
                s.run(ui, "take", json!({"op": "add", "clip": addr(c.id), "media": ids, "label": l}));
            }
        }
        "take.next" | "take.prev" | "take.finalise" => {
            let Some(c) = s.target_clip() else { return true };
            let op = match id {
                "take.next" => "next",
                "take.prev" => "previous",
                _ => "finalise",
            };
            let l = label(ui, id, std::slice::from_ref(&c));
            s.run(ui, "take", json!({"op": op, "clip": addr(c.id), "label": l}));
        }
        _ => return false,
    }
    ui.repaint();
    true
}
/// Looks for cuts by voice; nothing changes until they are applied.
pub fn listen(s: &mut Session, ui: &mut Ui, c: &Clip, rules: &Value) {
    let Some(q) = s.seq() else { return };
    let (seq, clip) = (q.id, c.id);
    let args = json!({"op": "auto_switch", "clip": addr(clip), "timeline": format!("timeline:{seq}"), "rules": rules, "dry_run": true});
    let (app, here) = (s.app.clone(), s.app.here());
    let found = state(ui).found.clone();
    let name = ui.cmds.label("multicam.voice");
    state(ui).voice = None;
    let t = s.tasks.spawn(name, "multicam", ui.waker(), move |task| {
        let ctx = Ctx { actor: "person", progress: &|f, n| task.progress(f as f32, n), cancelled: &|| task.cancelled() };
        let o = app.for_project(&here, || app.call(&ctx, "multicam", args))?;
        *found.lock() = Some((seq, clip, o.json));
        Ok(())
    });
    state(ui).looking = Some(t);
}
pub fn sound(s: &mut Session, ui: &mut Ui, c: &Clip, mode: &str, angle: Option<usize>) {
    let Some(q) = s.seq().cloned() else { return };
    // every clip of this multicam timeline follows the same rule
    let mut ids: Vec<String> = q.video.iter().flat_map(|t| &t.clips).filter(|x| x.kind == ClipKind::Multicam && x.sequence == c.sequence).map(|x| addr(x.id)).collect();
    if ids.is_empty() {
        ids.push(addr(c.id));
    }
    let name = ui.cmds.label("multicam.follow");
    let mut a = json!({"op": "audio", "clips": ids, "mode": mode, "label": format!("{name} · {}", c.name)});
    if let Some(i) = angle {
        a["angle"] = json!(i);
    }
    s.run(ui, "multicam", a);
}
pub fn grade(s: &mut Session, ui: &mut Ui, c: &Clip, how: ed::Graded) {
    let per = ["angle", "over", "replace"][how as usize];
    let name = ui.cmds.label("multicam.ownGrade");
    s.run(ui, "multicam", json!({"op": "grade", "clip": addr(c.id), "per": per, "label": format!("{name} · {}", c.name)}));
}

// ------------------------------------------------------------------ trimming while playing
/// An edge that ripples while it plays (T held with J or L): a clip that gets longer is shown up to the end of its media; where playing stops is
/// where the edge goes.
struct Dynamic {
    seq: Id,
    clip: Id,
    edge: Edge,
    /// All the chosen edges, the one that is shown first.
    all: Vec<(Id, Edge)>,
    at: Time,
    /// What was looping when it began, and goes on when it ends.
    again: Option<(Time, Time)>,
    /// What is shown meanwhile, and for which direction; None: the timeline as it is.
    shown: Option<(bool, Option<ProjectRef>)>,
    began: std::time::Instant,
    /// It has moved.
    ran: bool,
}
/// An edge moves while it plays.
pub fn trims(ui: &mut Ui) -> bool {
    state(ui).dynamic.is_some()
}
/// J or L while T is held: true when that begins (or turns) a trim.
pub fn shuttle(s: &mut Session, ui: &mut Ui, dir: f64) -> bool {
    if !ui.quasimode("trim.ripple") {
        return false;
    }
    let pb = s.app.engine.playback.clone();
    if state(ui).dynamic.is_none() {
        let Some(q) = s.seq().cloned() else { return false };
        let all = super::cut::chosen_edges(s);
        let Some((clip, edge)) = all.first().copied() else {
            ui.set_hint(tr("mc.dynamic_start").text);
            return true;
        };
        let was = pb.state();
        let again = pb.range().filter(|_| was.playing && was.looping);
        let Some(c) = q.clip(clip) else { return true };
        let at = if edge == Edge::Head { c.start } else { c.end() };
        pb.pause();
        state(ui).dynamic = Some(Dynamic { seq: q.id, clip, edge, all, at, again, shown: None, began: std::time::Instant::now(), ran: false });
        uncover(s, ui, dir > 0.0);
        pb.seek(at, false);
        pb.play(dir);
        return true;
    }
    let st = pb.state();
    let faster = st.playing && st.speed * dir > 0.0;
    if !faster {
        uncover(s, ui, dir > 0.0);
    }
    pb.play(if faster { (st.speed * 2.0).clamp(-8.0, 8.0) } else { dir });
    true
}
/// Shows the clip of the edge as far as its media goes when it is being made longer; shorter, the timeline as it is.
fn uncover(s: &mut Session, ui: &mut Ui, forwards: bool) {
    let Some(d) = &state(ui).dynamic else { return };
    if d.shown.as_ref().is_some_and(|x| x.0 == forwards) {
        return;
    }
    let (seq, id, head) = (d.seq, d.clip, d.edge == Edge::Head);
    if head == forwards {
        if let Some(d) = &mut state(ui).dynamic {
            d.shown = Some((forwards, None));
        }
        let pb = s.app.engine.playback.clone();
        pb.set_program(None);
        s.preview = None;
        return;
    }
    let mut p = (*s.f.p).clone();
    let Some(q) = p.seq(seq).cloned() else { return };
    let Some((t, _, c)) = q.find(id) else { return };
    let room = if head { ed::handle_head(&p, c).min(c.start) } else { ed::handle_tail(&p, c).min(Time::SECOND * 600) };
    let room = q.rate.snap_down(room);
    // over the neighbours: only for looking
    let track = t.id;
    let far = if head { c.start - room } else { c.end() + room };
    if let Ok(s) = p.seq_mut(seq) {
        if let Some(k) = s.track_mut(track) {
            let (a, b) = if head { (far, c.start) } else { (c.end(), far) };
            k.clips.retain(|x| x.id == id || x.end() <= a || x.start >= b);
            for x in &mut k.clips {
                if x.id != id && x.start < a && x.end() > a {
                    Arc::make_mut(x).dur = a - x.start;
                }
            }
        }
    }
    if room.0 > 0 {
        let _ = ed::trim(&mut p, seq, id, head, if head { -room } else { room }, false, false);
    }
    if let Some(d) = &mut state(ui).dynamic {
        d.shown = Some((forwards, Some(Arc::new(p))));
    }
}
/// Every frame: shows what is uncovered and how far the edit has come; ends with the key.
fn follow_trim(s: &mut Session, ui: &mut Ui) {
    let held = ui.quasimode("trim.ripple");
    let Some(d) = &state(ui).dynamic else { return };
    let (at, began, shown) = (d.at, d.began, d.shown.clone());
    let pb = s.app.engine.playback.clone();
    let st = pb.state();
    if ui.key(Key::Escape) {
        stop_trim(s, ui, false);
        return;
    }
    // playing takes a moment to begin
    if let Some(d) = &mut state(ui).dynamic {
        d.ran |= st.playing && st.t != at;
    }
    let ran = state(ui).dynamic.as_ref().is_some_and(|d| d.ran);
    let stopped = !st.playing && (ran || began.elapsed().as_secs() >= 2);
    if !held || stopped {
        stop_trim(s, ui, true);
        return;
    }
    if let Some((_, Some(p))) = shown {
        let name = tr("mc.dynamic").text;
        s.preview_state(ui, name, p);
    }
    let n = s.rate().to_frame_round(s.rate().snap_down(st.t) - at);
    let text = trf("mc.dynamic_hint", &[("n", &format!("{n:+}"))]);
    ui.set_hint(&text);
    ui.repaint();
}
fn stop_trim(s: &mut Session, ui: &mut Ui, apply: bool) {
    let Some(d) = state(ui).dynamic.take() else { return };
    let pb = s.app.engine.playback.clone();
    pb.pause();
    let to = s.rate().snap_down(pb.position());
    if pb.program().is_some() {
        pb.set_program(None);
        s.preview = None;
    }
    if apply && to != d.at {
        let edge = if d.edge == Edge::Head { "head" } else { "tail" };
        let name = s.clip_ref(d.clip).map(|c| c.name.clone()).unwrap_or_default();
        let mut a = json!({"op": "dynamic", "mode": "ripple", "to": format!("{}f", s.rate().to_frame(to)), "label": format!("{} · {name}", tr("mc.dynamic").text)});
        if d.all.len() > 1 {
            a["edits"] = super::object::edges_json(&d.all);
            a["label"] = json!(format!("{} · {} {}", tr("mc.dynamic").text, d.all.len(), Kind::Cut.name()));
        } else {
            (a["clip"], a["edge"]) = (json!(addr(d.clip)), json!(edge));
        }
        let a = crate::timeline::in_sync(s, a, true);
        s.run(ui, "trim", a);
        if let Some(c) = s.clip_ref(d.clip) {
            let t = if d.edge == Edge::Head { c.start } else { c.end() };
            pb.seek(t, false);
        }
    } else {
        pb.seek(d.at, false);
    }
    // what was looped is looped on, around where the edge is now
    if let Some((from, to)) = d.again {
        let now = s.clip_ref(d.clip).map_or(d.at, |c| if d.edge == Edge::Head { c.start } else { c.end() });
        let end = s.seq().map_or(Time::ZERO, |q| q.duration());
        let (a, b) = ((from + now - d.at).max(Time::ZERO), (to + now - d.at).min(end));
        let last = b - s.rate().frame_dur();
        pb.play_range(a, b, 1.0);
        if let Some(x) = &mut s.viewer.around {
            (x.0, x.2) = (x.0 + now - d.at, last);
        }
    }
    ui.repaint();
}
