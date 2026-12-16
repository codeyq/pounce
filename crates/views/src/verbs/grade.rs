//! Grading commands (ui-spec 7.2 Grade): stills, versions, nodes, windows, looks, tracking, favourites; and the object verbs (GT-3) of nodes,
//! windows, curve points, versions and stills.
use crate::notes::read::Against;
use super::{acts, suggest};
use crate::desk::target::{node_address, owner_address};
use crate::desk::{pick::{Aim, Taker}, tracker, windows};
use crate::favourites;
use crate::objects::*;
use crate::session::{Page, Session};
use crate::viewer::state::Reference;
use parking_lot::Mutex;
use pn_base::*;
use pn_commands::tools::color::{group_state, version_count, versions_of};
use pn_commands::{Ctx, Out, bound::Here};
use pn_engine::playback::Program;
use pn_engine::thumbs::Prio;
use pn_model::*;
use pn_ui::prelude::{CmdPhase, GRAPH_GRID, OpenPanel, SavePanel, Ticket, Toast, ToastKind, Ui, tr, trf};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

/// What a file panel was opened for.
#[derive(Copy, Clone, PartialEq)]
enum For {
    /// A LUT of a clip, for a monitor that is fed log as well.
    Lut(Id, bool),
    Cdl,
    Amf,
    /// The frame that the viewer shows; a picture of every clip that the filter of Shots keeps.
    Frame,
    Sheet,
}
const FRAME_FILES: [&str; 5] = ["png", "jpg", "tif", "exr", "dpx"];
/// What runs in the background and what it said.
#[derive(Default)]
struct Pending {
    save: Option<(For, Ticket<Option<PathBuf>>, Here)>,
    /// What is put on the clips: the operation and the command it is of.
    open: Option<(Ticket<Vec<PathBuf>>, Here, [&'static str; 2])>,
    space: Option<Ticket<Vec<PathBuf>>>,
    /// An OpenColorIO configuration.
    config: Option<(Ticket<Vec<PathBuf>>, Here)>,
    said: Arc<Mutex<Vec<(Here, Said)>>>,
    /// Where the toast of the still that is being grabbed finds its picture.
    grabbed: Arc<Mutex<Option<String>>>,
    solo: Option<(ProjectRef, Vec<Obj>)>,
}
enum Said {
    Toast(Toast),
    /// Why it did nothing, where a person looks after a press: the hint line (`Ui::say`).
    Answer(String),
    /// A still that was grabbed becomes the reference.
    Still(Id),
    /// A grade that was stored in a memory is the favourite of that number.
    Kept(usize, String),
    /// The result of automatic grading, and the step of the history it made.
    Auto(Value, u64),
    /// What an edit in the background switched on (P8).
    Woke(Vec<crate::awake::Switch>),
    /// A command that did not run: tool, name, why.
    Refused(&'static str, String, String),
}
fn pending_id() -> pn_ui::prelude::Id {
    pn_ui::prelude::Id::new("grade.pending")
}
/// Video clips that commands act on.
pub(super) fn clips(s: &Session) -> Vec<ClipRef> {
    let p = s.picked();
    if p.clips.is_empty() { s.target_clips().into_iter().filter(|c| s.is_video(c.id)).collect() } else { p.video().cloned().collect() }
}
pub(crate) fn clip_args(s: &Session) -> Vec<String> {
    clips(s).iter().map(|c| format!("clip:{}", c.id)).collect()
}
/// The clip `n` places before another on its track.
fn before(s: &Session, c: &Clip, n: usize) -> Option<ClipRef> {
    let (t, i, _) = s.seq()?.find(c.id)?;
    t.clips.get(i.checked_sub(n)?).cloned()
}
/// Earliest target clip.
fn first(s: &Session) -> Option<ClipRef> {
    clips(s).into_iter().min_by_key(|c| c.start)
}
/// Clip that a still gives as the reference of a match.
fn reference(s: &Session) -> Option<(Id, Time)> {
    let Reference::Still(id) = s.viewer.reference else { return None };
    let x = s.f.p.stills.iter().find(|x| x.id == id)?;
    s.seq()?.clip(x.source_clip).map(|c| (c.id, x.time.clamp(c.start, c.end() - Time(1))))
}
/// The clips of which one's change goes to the others: the chosen ones, with one of them its group; first the one that is shown.
fn followers(s: &Session) -> Result<(ClipRef, Vec<Id>), &'static str> {
    let none = || tr("grade.no_followers").text;
    let lead = s.target_node().and_then(|(k, _)| s.clip_ref(k)).filter(|c| s.is_video(c.id)).cloned().ok_or_else(none)?;
    let mut all: Vec<Id> = clips(s).iter().map(|c| c.id).collect();
    if all.len() < 2 && lead.group != 0 {
        all = s.seq().map_or(vec![], |q| q.video.iter().flat_map(|t| &t.clips).filter(|c| c.group == lead.group).map(|c| c.id).collect());
    }
    if all.iter().any(|c| *c != lead.id) { Ok((lead, all)) } else { Err(none()) }
}
fn graded_lead(s: &Session) -> Result<(), &'static str> {
    if followers(s).is_ok_and(|f| f.0.grade.is_some()) { Ok(()) } else { Err(tr("grade.no_grade").text) }
}
fn ripple(s: &mut Session, ui: &mut Ui, id: &str, label: &str) {
    let (Ok((lead, all)), Some(q)) = (followers(s), s.seq().map(|q| q.id)) else { return };
    let mode = match id {
        "grade.ripple" => "exact",
        "grade.rippleOffset" => "offset",
        "grade.ripplePercent" => "percentage",
        _ => "append",
    };
    let mut a = json!({"op": "ripple", "clips": all.iter().map(|c| format!("clip:{c}")).collect::<Vec<_>>(), "mode": mode, "label": label});
    match s.target_node().filter(|_| mode == "append") {
        // the node that is shown
        Some((k, n)) => a["node"] = json!(s.node_addr(k, n)),
        // the clip that was changed last: of several that were changed at once the one that is shown
        None => {
            let v = pn_commands::tools::grade_ripple::changed_last(&s.app.engine.doc, q, &all);
            let from = v.iter().find(|c| **c == lead.id).or(v.first()).copied().unwrap_or(lead.id);
            a["from"] = json!(format!("clip:{from}"))
        }
    }
    let Some(o) = s.run(ui, "grade", a) else { return };
    let many = |k: &str| o.json[k].as_array().map_or(0, |v| v.len()) as u64 + o.json[format!("{k}_more")].as_u64().unwrap_or(0);
    let (n, left, held) = (many("clips") + many("made"), many("skipped"), many("at_limit"));
    let (kind, text, m) = match (left, held) {
        (0, 0) => (ToastKind::Ok, "grade.rippled", 0),
        (0, m) => (ToastKind::Info, "grade.ripple_limit", m),
        (m, _) => (ToastKind::Info, "grade.ripple_skipped", m),
    };
    s.toast(ui, Toast::new(kind, trf(text, &[("n", &n.to_string()), ("m", &m.to_string())])));
}
fn album_of(s: &Session) -> bool {
    s.seq().is_some_and(|q| q.album)
}
pub fn update(s: &mut Session, ui: &mut Ui) {
    finish(s, ui);
    crate::lut_files::update(s, ui);
    solo(s, ui);
    let no_clip = s.no_target();
    let v = clips(s);
    let lock = crate::desk::locked(s);
    let clip: Result<(), &str> = if v.is_empty() {
        Err(no_clip)
    } else if let Some(l) = &lock {
        Err(l)
    } else {
        Ok(())
    };
    for id in ["version.new", "grade.auto", "grade.importCdl", "grade.importAmf", "grade.group"] {
        ui.cmds.enable(id, clip);
    }
    suggest::update(s, ui, clip);
    let many = s.group_shown().map_or_else(|| v.iter().any(|c| version_count(&s.f.p, c) > 1), |g| g.versions.len() > 1);
    let versions = clip.and(if many { Ok(()) } else { Err(tr("grade.one_version").text) });
    ui.cmds.enable("version.next", versions);
    ui.cmds.enable("version.prev", versions);
    // versions of the recording
    let recorded = |c: &ClipRef| c.kind == ClipKind::Media && s.f.p.media.contains_key(&c.media);
    let some = |ok: bool, why: &'static str| if ok { Ok(()) } else { Err(tr(why).text) };
    ui.cmds.enable("version.share", clip.and(some(v.iter().any(|c| recorded(c) && c.shared.is_empty()), if v.iter().any(recorded) { "grade.is_shared" } else { "grade.no_recording" })));
    ui.cmds.enable("version.unshare", clip.and(some(v.iter().any(|c| !c.shared.is_empty()), "grade.not_shared")));
    ui.cmds.enable("version.default", clip.and(some(v.iter().any(recorded), "grade.no_recording")));
    let carried = pn_engine::spaces::not_in_library(&s.f.p);
    ui.cmds.enable("space.adopt", some(carried.iter().any(|x| x.1), "grade.no_other_space"));
    ui.cmds.enable("space.keep", some(!carried.is_empty(), "grade.spaces_kept"));
    ui.cmds.enable("ocio.none", some(!s.f.p.color.ocio.is_empty(), "grade.no_ocio"));
    let sheet = s.seq().is_some_and(|q| q.video.iter().filter(|t| !t.muted).flat_map(|t| &t.clips).any(|c| s.strip.keeps(&s.f.p, c)));
    ui.cmds.enable("frame.saveSheet", some(sheet, "shots.none_left"));
    ui.cmds.enable("frame.save", some(s.seq().is_some() || s.source_item().is_some(), "reason.no_clip"));
    ui.cmds.enable("still.grab", if s.seq().is_some() && s.clip_under_playhead().is_some() { Ok(()) } else { Err(no_clip) });
    let graded: Result<(), &str> = match v.first() {
        None => Err(no_clip),
        Some(c) if c.grade.is_none() => Err(tr("grade.no_grade").text),
        _ => Ok(()),
    };
    ui.cmds.enable("grade.saveCdl", graded);
    // (of a photo what its group does is kept too)
    ui.cmds.enable("grade.save", if v.first().is_some_and(|c| album_of(s) && s.set_node(c).is_some()) { Ok(()) } else { graded });
    // (a clip without a grade is seen through transforms too)
    ui.cmds.enable("grade.saveAmf", if v.is_empty() { Err(no_clip) } else { some(v.iter().any(recorded), "grade.no_recording") });
    ui.cmds.enable("grade.saveLut", if v.is_empty() { Err(no_clip) } else { Ok(()) });
    let log = v.first().is_some_and(|c| s.f.p.read_by(c).and_then(|m| pn_color::find_space(m.color_space())).is_some_and(|d| d.space.scene_referred()));
    ui.cmds.enable("grade.saveLutLog", if v.is_empty() { Err(no_clip) } else if log { Ok(()) } else { Err(tr("grade.no_log").text) });
    // (of photos: the photo before the first of the chosen ones, as they are shown)
    let album = s.seq().is_some_and(|q| q.album);
    let prev = |ui: &mut Ui, n| if album { crate::photo_copy::has_before(s, ui, n) } else { first(s).and_then(|c| before(s, &c, n)).is_some() };
    let none = tr(if album { "copy.none_before" } else { "grade.no_prev" }).text;
    for (id, n) in [("grade.fromPrev", 1), ("grade.fromPrev2", 2)] {
        let has = prev(ui, n);
        ui.cmds.enable(id, clip.and(if has { Ok(()) } else { Err(none) }));
    }
    ui.cmds.enable("grade.match", clip.and(if reference(s).is_some() { Ok(()) } else { Err(tr("grade.no_reference").text) }));
    ui.cmds.enable("grade.chart", clip);
    ui.cmds.enable("grade.chartShown", clip);
    let follow = clip.and(followers(s).map(|_| ()));
    for id in ["grade.ripple", "grade.rippleOffset", "grade.ripplePercent"] {
        ui.cmds.enable(id, follow);
    }
    ui.cmds.enable("grade.appendNode", follow.and(graded_lead(s)));
    ui.cmds.enable("grade.collapse", clip.and(if v.iter().any(|c| c.group != 0) { Ok(()) } else { Err(tr("grade.no_group").text) }));
    ui.cmds.enable("grade.ungroup", clip.and(if v.iter().any(|c| c.group != 0) { Ok(()) } else { Err(tr("grade.no_group").text) }));
    // nodes
    let target = s.target_node();
    let graph: Result<(), &str> = match target {
        None => Err(no_clip),
        Some((k, _)) if s.seq().is_some_and(|q| q.clip(k).is_some()) && !s.is_video(k) => Err(no_clip),
        Some(_) => lock.as_deref().map_or(Ok(()), Err),
    };
    for id in ["node.add", "node.addBefore", "node.addParallel", "node.addLayer", "node.addOutside"] {
        ui.cmds.enable(id, graph);
    }
    // (the lights are of the target nodes)
    let lights = graph.and(if s.target_nodes().iter().any(|o| s.node_of(o).is_some()) { Ok(()) } else { Err(no_clip) });
    for l in LIGHTS {
        ui.cmds.enable(&format!("printer.{l}Up"), lights);
        ui.cmds.enable(&format!("printer.{l}Down"), lights);
    }
    // (clips by their place: thousands may be chosen)
    let of = |k: Id, n: Id| match s.clip_ref(k) {
        Some(c) => c.grade.as_ref().and_then(|g| g.node(n)),
        None => s.node(k, n),
    };
    let mono = |o: &Obj| s.node_of(o).and_then(|(k, n)| of(k, n)).is_some_and(|n| n.kind != NodeType::Corrector || n.params.value(schemas::node(), "mix_mono", s.f.t)[0] > 0.5);
    let rows = lights.and(if s.target_nodes().iter().any(mono) { Err(tr("grade.one_row").text) } else { Ok(()) });
    for (id, ..) in crate::desk::primary::SWAPS {
        ui.cmds.enable(id, rows);
    }
    let some = target.is_some_and(|(k, n)| s.grade_with(k, n).is_some());
    let chosen = chosen_nodes(s).map_or(0, |v| v.1.len());
    let on_wires = |n: usize| graph.and(if some && chosen >= n { Ok(()) } else { Err(tr("grade.choose_nodes").text) });
    ui.cmds.enable("node.extract", on_wires(1));
    ui.cmds.enable("node.compound", on_wires(1));
    let compound = target.and_then(|(k, n)| s.grade_with(k, n).filter(|g| g.node(n).is_some_and(|x| x.kind == NodeType::Compound) && !g.layers.contains(&n)));
    ui.cmds.enable("node.decompose", graph.and(if compound.is_some() { Ok(()) } else { Err(tr("grade.no_compound").text) }));
    let graphs = target.and_then(|(k, n)| s.grade_with(k, n)).map_or(1, |g| g.layers.len() + 1);
    ui.cmds.enable("node.layerAdd", graph.and(if graphs < pn_model::edit::compound::MAX_GRAPHS { Ok(()) } else { Err(tr("grade.graphs_full").text) }));
    ui.cmds.enable("node.swap", graph.and(if some && chosen == 2 { Ok(()) } else { Err(tr("grade.choose_two").text) }));
    // a node that clips share
    let one = target.filter(|t| s.clip_ref(t.0).is_some()).and_then(|(k, n)| of(k, n));
    let is = |want: bool, why: &'static str| match one {
        None if target.is_some_and(|t| t.1 != 0) => Err(tr("grade.node_of_clip").text),
        None => Err(tr("grade.choose_nodes").text),
        Some(n) if n.shared.is_empty() == want => Err(tr(why).text),
        Some(_) => Ok(()),
    };
    let more = clips(s).iter().any(|c| one.is_some_and(|n| !c.grade.as_ref().is_some_and(|g| g.nodes.iter().any(|m| m.id == n.id || !n.shared.is_empty() && m.shared == n.shared))));
    ui.cmds.enable("node.share", graph.and(if more && one.is_some() { Ok(()) } else { is(false, "grade.node_shared") }));
    for id in ["node.unlink", "node.lock"] {
        ui.cmds.enable(id, graph.and(is(true, "grade.node_own")));
    }
    ui.cmds.enable("node.uses", is(true, "grade.node_own"));
    let locked = one.is_some_and(|n| n.locked);
    ui.cmds.set_label("node.lock", Some(tr(if locked { "nodes.unlock" } else { "nodes.lock" }).text));
    ui.cmds.set_on("node.lock", locked);
    // (a key holds what is there at the playhead)
    let correct = graph.and(if target.and_then(|(k, n)| of(k, n)).is_some_and(|n| n.kind == NodeType::Corrector) { Ok(()) } else { Err(tr("grade.choose_nodes").text) });
    ui.cmds.enable("curve.key", correct);
    ui.cmds.enable("node.key", graph.and(if target.and_then(|(k, n)| of(k, n)).is_some_and(|n| !n.params.is_empty() || n.bends() || n.windows.iter().any(|w| !w.params.is_empty())) { Ok(()) } else { Err(tr("grade.nothing_set").text) }));
    ui.cmds.enable("node.compare", if some && chosen >= 1 { Ok(()) } else { Err(tr("grade.choose_nodes").text) });
    ui.cmds.enable("node.arrange", graph.and(if some { Ok(()) } else { Err(tr("grade.no_grade").text) }));
    let takes = match target.and_then(|(k, n)| s.node(k, n)).map(|n| n.kind) {
        None | Some(NodeType::Corrector | NodeType::Fx) => graph,
        Some(_) => Err(tr("grade.no_windows_here").text),
    };
    for id in ["window.add", "window.circle", "window.rectangle", "window.polygon", "window.curve", "window.gradient"] {
        ui.cmds.enable(id, takes);
    }
    let curve = match tracker::window(s).map(|w| w.2.kind) {
        Some(WindowType::Circle | WindowType::Linear | WindowType::Polygon) => graph,
        _ => Err(tr("grade.no_shape").text),
    };
    ui.cmds.enable("window.convert", curve);
    ui.cmds.enable("window.key", match tracker::window(s).map(|w| w.2.kind) {
        Some(WindowType::Polygon | WindowType::Bezier) => graph,
        _ => Err(tr("grade.no_outline").text),
    });
    let colour = graph.and(if !matches!(s.page, Page::Color | Page::Photo) { Err(tr("grade.takes_no_color").text) } else { Ok(()) });
    ui.cmds.enable("pick.color", colour);
    pickers(s, ui, colour.map_err(str::to_string));
    let busy = tracker::running(ui);
    let track = if busy { Some(tr("grade.tracking").text) } else { tracker::reason(s) };
    for id in ["track.forward", "track.backward", "track.both"] {
        ui.cmds.enable(id, track.map_or(Ok(()), Err));
    }
    tracker::pick(ui, s, track);
    ui.cmds.enable("track.stop", if busy { Ok(()) } else { Err(tr("grade.not_tracking").text) });
    let tracked = tracker::window(s).is_some_and(|w| windows::tracked(&w.2));
    ui.cmds.enable("track.clear", graph.and(if tracked { Ok(()) } else { Err(tr("desk.not_tracked").text) }));
    let stills = if s.f.p.stills.is_empty() { Err(tr("grade.no_stills").text) } else { Ok(()) };
    ui.cmds.enable("still.next", stills);
    ui.cmds.enable("still.prev", stills);
    // copying without a selection is the grade of what is under the playhead, on the page for it
    if s.page == Page::Color && s.sel.is_empty() && s.sub.is_empty() && !v.is_empty() {
        ui.cmds.enable("object.copy", Ok(()));
    }
    // points of curves travel as text
    if matches!(s.sub.iter().next(), Some(Obj::Point(..))) {
        let points = ui.plat.clipboard_text().is_some_and(|t| t.lines().next().is_some_and(|l| l.split_whitespace().filter(|x| x.parse::<f32>().is_ok()).count() == 2));
        if points {
            ui.cmds.enable("object.paste", Ok(()));
            ui.cmds.enable("object.pasteOnto", Ok(()));
        }
    }
    for n in 1..=9 {
        let o = favourites::get(ui, s, n);
        let id = format!("favourite.{n}");
        let e = if o.is_some() { clip } else { Err(tr("grade.no_favourite").text) };
        ui.cmds.enable(&id, e);
        ui.cmds.enable(&format!("memory.{n}"), graded);
    }
}
/// Answers of file panels and of background work.
fn finish(s: &mut Session, ui: &mut Ui) {
    let st = ui.state::<Pending>(pending_id());
    let said: Vec<(Here, Said)> = std::mem::take(&mut *st.said.lock());
    let save = st.save.as_ref().and_then(|(w, t, h)| t.poll().map(|p| (*w, p, h.clone())));
    if save.is_some() {
        st.save = None;
    }
    let space = st.space.as_ref().and_then(|t| t.poll());
    if space.is_some() {
        st.space = None;
    }
    let config = st.config.as_ref().and_then(|(t, h)| t.poll().map(|v| (v, h.clone())));
    if config.is_some() {
        st.config = None;
    }
    let open = st.open.as_ref().and_then(|(t, h, o)| t.poll().map(|v| (v, h.clone(), *o)));
    if open.is_some() {
        st.open = None;
    }
    if let Some((v, here)) = config
        && let Some(f) = v.first()
        && s.meant(ui, &here)
    {
        let label = format!("{} · {}", ui.cmds.label("ocio.config"), pn_base::file_name(&f.to_string_lossy()));
        s.run(ui, "color_manage", json!({"op": "ocio", "config": f, "label": label}));
    }
    for (here, x) in said {
        match x {
            Said::Toast(t) => s.toast(ui, t),
            Said::Answer(t) => ui.say(&crate::said::why(&t)),
            Said::Kept(n, path) => favourites::set(ui, s, n, Some(&Obj::Preset(format!("{}{path}", favourites::GRADE).into()))),
            // another project is open by now: what was made there has nothing to offer here
            _ if !here.is(&s.app.engine.doc) => {}
            Said::Auto(v, step) => {
                if let Some(t) = evidence(&v) {
                    suggest::told(s, ui, Toast::new(ToastKind::Ok, t), &v, step);
                }
            }
            Said::Woke(v) => s.woke_by(v),
            Said::Refused(tool, name, e) => s.refused(ui, tool, Some(&name), &e),
            Said::Still(i) => {
                if let Some(x) = s.f.p.stills.iter().find(|x| x.id == i) {
                    s.viewer.reference = Reference::Still(i);
                    let slot = ui.state::<Pending>(pending_id()).grabbed.clone();
                    *slot.lock() = Some(x.image_path.to_string());
                }
            }
        }
    }
    if let Some((w, Some(p), here)) = save && s.meant(ui, &here) {
        let path = p.to_string_lossy().into_owned();
        match w {
            For::Lut(clip, log) => {
                let name = ui.cmds.label(if log { "grade.saveLutLog" } else { "grade.saveLut" });
                let a = json!({"op": "export", "clip": format!("clip:{clip}"), "path": path, "space": if log { "log" } else { "display" }, "overwrite": true});
                super::media::background_then(s, ui, &name, "lut", "lut", a, super::media::After::Written(file_name(&path).to_string(), Against::Grade));
            }
            For::Frame | For::Sheet => {
                let sheet = matches!(w, For::Sheet);
                let a = if sheet {
                    let order = if crate::shots::order(ui) == pn_commands::strip::Order::Source { "source" } else { "record" };
                    json!({"op": "lightbox", "filter": s.strip.text(), "order": order, "frame": crate::viewer::tiles::FRAMES[s.viewer.lightbox_at.min(2) as usize], "width": 3840})
                } else {
                    match s.source_item().filter(|_| s.viewer_axis() == crate::session::Axis::Source).map(|m| m.id) {
                        Some(m) => json!({"op": "media", "ids": [format!("media:{m}")], "at": [crate::viewer::transport::player(s, crate::session::Axis::Source).position().secs().to_string()]}),
                        None => json!({"op": "frame", "at": ["playhead"]}),
                    }
                };
                let mut a = a;
                (a["path"], a["overwrite"]) = (json!(path), json!(true));
                // (a sheet as PDF: Han characters of names in the forms of the language of the window)
                if a["op"] != "frame" {
                    a["language"] = json!(pn_ui::i18n::lang().code())
                }
                let name = ui.cmds.label(if sheet { "frame.saveSheet" } else { "frame.save" });
                let file = file_name(&path).to_string();
                background(s, ui, &name, "export_frame", "frame_save", a, move |o| {
                    let (n, all) = (o["frames"].as_array().map_or(0, Vec::len), o["kept"].as_u64().unwrap_or(0) as usize);
                    Some(match n < all {
                        true => trf("grade.sheet_part", &[("path", &file), ("n", &n.to_string()), ("all", &all.to_string())]),
                        false => trf("grade.saved_to", &[("path", &file)]),
                    })
                });
            }
            For::Cdl | For::Amf => {
                let c = clip_args(s);
                let a = if w == For::Amf { json!({"op": "amf_export", "clip": c[0], "path": path, "overwrite": true}) } else { json!({"op": "cdl_export", "clips": c, "path": path, "overwrite": true}) };
                if let Some(o) = s.run(ui, "grade", a)
                    && !super::media::differs(s, ui, file_name(&path), &o.json, Against::Grade)
                {
                    s.toast(ui, Toast::new(ToastKind::Ok, trf("grade.saved_to", &[("path", file_name(&path))])));
                }
            }
        }
    }
    if let Some(p) = space.and_then(|v| v.into_iter().next()) {
        let t = match s.try_run(ui, "color_manage", json!({"op": "register", "def": {"file": p.to_string_lossy()}})) {
            Ok(o) => Toast::new(ToastKind::Ok, trf("grade.space_kept", &[("name", o.json["name"].as_str().unwrap_or(""))])),
            Err(e) => Toast::new(ToastKind::Error, trf("grade.space_refused", &[("file", file_name(&p.to_string_lossy())), ("why", &format!("{e:#}"))])),
        };
        s.toast(ui, t);
    }
    if let Some((p, here, [op, cmd])) = open.and_then(|(v, h, o)| v.into_iter().next().map(|p| (p, h, o))) && s.meant(ui, &here) {
        let label = format!("{} · {}", ui.cmds.label(cmd), subject_name(s));
        let c = clip_args(s);
        s.run(ui, "grade", json!({"op": op, "path": p.to_string_lossy(), "clips": c, "label": label}));
    }
}
/// Runs a command off the interface thread: the bottom bar shows it, the result is said when it is there.
pub fn background(s: &mut Session, ui: &mut Ui, name: &str, icon: &'static str, tool: &'static str, args: Value, say: impl Fn(&Value) -> Option<String> + Send + 'static) {
    in_background(s, ui, name, icon, tool, args, say, true, false)
}
/// The same, for work that nobody waits for: it goes at the pace of background work (`App::nobody_waits`).
pub fn behind(s: &mut Session, ui: &mut Ui, name: &str, icon: &'static str, tool: &'static str, args: Value, say: impl Fn(&Value) -> Option<String> + Send + 'static) {
    in_background(s, ui, name, icon, tool, args, say, false, false)
}
/// The same, where what `say` takes of the answer is why nothing was done (as the command says it): it stays in the hint line, in the words of the window, until
/// something else is pressed.
pub fn background_answer(s: &mut Session, ui: &mut Ui, name: &str, icon: &'static str, tool: &'static str, args: Value, say: impl Fn(&Value) -> Option<String> + Send + 'static) {
    in_background(s, ui, name, icon, tool, args, say, true, true)
}
#[allow(clippy::too_many_arguments)]
fn in_background(s: &mut Session, ui: &mut Ui, name: &str, icon: &'static str, tool: &'static str, mut args: Value, say: impl Fn(&Value) -> Option<String> + Send + 'static, waited: bool, answer: bool) {
    // (an automatic grade of a clip that is off is refused as one by hand is, G-98)
    if let Err(w) = crate::awake::switches(s, tool, &args) {
        s.in_way(ui, w);
        return;
    }
    let said = ui.state::<Pending>(pending_id()).said.clone();
    let (app, here) = (s.app.clone(), s.app.here());
    let auto = tool == "grade" && args["op"] == "auto";
    if args.get("label").is_none() {
        args["label"] = json!(format!("{name} · {}", subject_name(s)));
    }
    let (a, h) = (app.clone(), here.clone());
    let call = move || a.for_project(&h, || a.call(&Ctx { actor: "person", ..Ctx::none() }, tool, args));
    s.tasks.spawn(name, icon, ui.waker(), move |_| match if waited { call() } else { pn_commands::App::nobody_waits(call) } {
        Ok(o) => {
            if let Some(t) = say(&o.json) {
                said.lock().push((here.clone(), if answer { Said::Answer(t) } else { Said::Toast(Toast::new(ToastKind::Ok, t)) }));
            }
            if o.json.get("clips").is_some_and(|c| c.is_array()) && auto {
                said.lock().push((here, Said::Auto(o.json, app.engine.doc.position().1)));
                return Ok(());
            }
            if let (Some(n), Some(path)) = (o.json["memory"].as_u64(), o.json["path"].as_str()) {
                said.lock().push((here.clone(), Said::Kept(n as usize, path.into())));
            }
            if let (Some(id), "still") = (o.json.get("id").and_then(|v| v.as_u64()), tool) {
                said.lock().push((here, Said::Still(id)));
            }
            Ok(())
        }
        Err(e) => {
            said.lock().push((here, Said::Toast(Toast::new(ToastKind::Error, crate::said::why(&format!("{e:#}"))))));
            Err(e)
        }
    });
}
/// White, grey and black: a place of the frame that is shown, for the node of the target.
fn pickers(s: &mut Session, ui: &mut Ui, can: Result<(), String>) {
    let target = s.target_node();
    let can = can.and_then(|_| match target {
        Some((k, _)) if s.clip_ref(k).is_some_and(|c| !c.contains(s.f.t)) => Err(tr("vision.not_shown").text.to_string()),
        Some((k, n)) if s.node(k, n).is_some_and(|n| n.kind != NodeType::Corrector) => Err(tr("grade.pick_corrector").text.to_string()),
        _ if s.viewer.text.is_some() => Err(tr("vision.typing").text.to_string()),
        _ => Ok(()),
    });
    for (aim, id) in Aim::PICKERS {
        ui.cmds.enable(id, can.as_ref().map(|_| ()).map_err(|e| e.as_str()));
        if can.is_err() {
            s.pick.no(aim);
        }
    }
    let Some(p) = s.pick.take(&Aim::PICKERS.map(|x| x.0)).filter(|_| can.is_ok()) else { return };
    let Some((owner, node)) = target else { return };
    // the white balance of a photo: camera RAW is developed for the light of that place, and a set has one
    let part = s.node(owner, node).is_some_and(pn_commands::tools::photo_parts::is_mask);
    if let (Aim::Grey, false, Some(q), Some(c)) = (p.aim, part, s.seq().filter(|q| q.album).cloned(), s.target_clip()) {
        let Some(m) = s.f.p.media.get(&c.media) else { return };
        let [x, y, w, h] = pn_commands::tools::photo_part(&q, &c, m);
        let at = [(p.at.x - x) / w, (p.at.y - y) / h].map(|v| v.clamp(0.0, 1.0));
        let name = ui.cmds.label("pick.grey").to_string();
        let alone = crate::photo_desk::alone(s);
        let a = json!({"op": "edit", "ids": crate::photo_desk::ids(s, &c), "alone": alone, "values": {"white_balance": at}, "label": crate::photo_desk::step(s, &c, alone, &name)});
        return background(s, ui, &name, "eyedropper", "photo", a, |_| None);
    }
    let id = Aim::PICKERS.iter().find(|x| x.0 == p.aim).map_or("", |x| x.1);
    let (name, who) = (ui.cmds.label(id), subject_name(s));
    let t = s.seq().map_or(s.f.t, |q| q.rate.snap_down(s.f.t));
    let mut a = json!({"op": id.replace('.', "_"), "xy": [p.at.x, p.at.y], "at": t.secs().to_string(), "label": format!("{name} · {who}")});
    match node {
        0 => a["clip"] = json!(owner_address(s, owner)),
        n => a["node"] = json!(node_address(owner, n)),
    }
    if p.shift && p.aim != Aim::Grey {
        a["keep"] = json!(true);
    }
    // an edit of a node that is off switches it on, and a bypass that hides it ends
    let on = match s.edit_later("grade", &a) {
        Ok(on) => on,
        Err(w) => return s.in_way(ui, w),
    };
    let said = ui.state::<Pending>(pending_id()).said.clone();
    let (app, here) = (s.app.clone(), s.app.here());
    let (tool, a) = crate::awake::with(&on, "grade", a);
    s.tasks.spawn(&name.clone(), "eyedropper", ui.waker(), move |_| match app.for_project(&here, || app.call(&Ctx { actor: "person", ..Ctx::none() }, tool, a)) {
        Ok(o) => {
            let o = crate::awake::result(&on, "grade", o);
            said.lock().push((here.clone(), Said::Toast(Toast::new(ToastKind::Ok, picked(&o.json)))));
            if !on.is_empty() {
                said.lock().push((here, Said::Woke(on)));
            }
            Ok(())
        }
        Err(e) => {
            said.lock().push((here, Said::Refused("grade", name, format!("{e:#}"))));
            Err(e)
        }
    });
}
/// What a picker set, in words.
fn picked(v: &Value) -> String {
    let set = &v["set"];
    let name = |id: &str| schemas::node().def(id).map(crate::params::param_name).unwrap_or("");
    let mut out = vec![];
    for id in ["temp", "tint"] {
        if let Some(x) = set[id].as_f64() {
            out.push(format!("{} {}", name(id), pn_ui::num!("{x:+.1}")).replace('-', "\u{2212}"));
        }
    }
    for id in ["gain", "lift"] {
        if let Some(x) = set[id].as_array() {
            let x: Vec<String> = x.iter().filter_map(|x| x.as_f64()).map(|x| pn_ui::num!("{x:.3}").replace('-', "\u{2212}")).collect();
            out.push(format!("{} {}", name(id), x.join("  ")));
        }
    }
    if v["warnings"].as_array().is_some_and(|w| !w.is_empty()) {
        out.push(tr("grade.pick_far").text.into());
    }
    out.join(" · ")
}
/// The object part of undo labels: the clip, or how many there are.
pub fn subject_name(s: &Session) -> String {
    let v = clips(s);
    if let (true, Some((k, _))) = (s.seq().is_some_and(|q| q.album), s.target_node())
        && s.f.p.groups.iter().any(|g| g.id == k)
    {
        return crate::photo_parts::set_name(&s.f.p, k);
    }
    match v.len() {
        0 => String::new(),
        n if n > 1 && s.seq().is_some_and(|q| q.album) => crate::photo_parts::photos(n),
        1 => v[0].name.clone(),
        n => format!("{n} {}", Kind::Clip.name()),
    }
}
/// Soloed nodes and clips (G-30): the viewer shows the graph without the others, and only these clips; the project does not change.
fn solo(s: &mut Session, ui: &mut Ui) {
    if s.solo.iter().any(|o| matches!(o, Obj::Clip(_))) {
        // clips that are gone are soloed no more
        let q = s.seq().cloned();
        s.solo.retain(|o| if let Obj::Clip(i) = o { q.as_ref().is_some_and(|q| q.clip(*i).is_some()) } else { true });
    }
    let nodes: Vec<Obj> = s.solo.iter().filter(|o| matches!(o, Obj::Node(..) | Obj::Clip(_))).cloned().collect();
    let st = ui.state::<Pending>(pending_id());
    if nodes.is_empty() {
        if st.solo.take().is_some() && s.preview.is_none() {
            s.playback().set_program(None);
        }
        return;
    }
    if s.preview.is_some() {
        st.solo = None;
        return;
    }
    if st.solo.as_ref().is_some_and(|(p, n)| Arc::ptr_eq(p, &s.f.p) && *n == nodes) && s.playback().program().is_some() {
        return;
    }
    st.solo = Some((s.f.p.clone(), nodes.clone()));
    let mut q = Project::clone(&s.f.p);
    let clips: Vec<Id> = nodes.iter().filter_map(|o| if let Obj::Clip(i) = o { Some(*i) } else { None }).collect();
    if let (Some(seq), false) = (s.seq(), clips.is_empty()) {
        let id = seq.id;
        let only = crate::timeline::Soloed::new(seq, &clips);
        if let Ok(seq) = q.seq_mut(id) {
            for t in seq.tracks_mut().filter(|t| t.clips.iter().any(|c| c.enabled && only.silences(t.kind, c.id))) {
                let kind = t.kind;
                for c in &mut Arc::make_mut(t).clips {
                    if c.enabled && only.silences(kind, c.id) {
                        Arc::make_mut(c).enabled = false;
                    }
                }
            }
        }
    }
    for o in &nodes {
        let Obj::Node(owner, _) = *o else { continue };
        let keep: Vec<Id> = nodes.iter().filter_map(|x| if let Obj::Node(k, n) = x { (*k == owner).then_some(*n) } else { None }).collect();
        let off = |g: &mut Option<Arc<Grade>>| {
            if let Some(g) = g.as_mut().filter(|g| keep.iter().any(|n| g.node(*n).is_some())) {
                for n in &mut Arc::make_mut(g).nodes {
                    n.enabled &= keep.contains(&n.id) || matches!(n.kind, NodeType::Parallel | NodeType::Layer | NodeType::Splitter | NodeType::Combiner);
                }
            }
        };
        let id = q.active_sequence;
        if let Ok(seq) = q.seq_mut(id) {
            if seq.id == owner {
                off(&mut seq.grade);
            } else if let Some(c) = seq.clip_mut(owner) {
                off(&mut c.grade);
            }
        }
        for g in q.groups.iter_mut().filter(|g| g.id == owner) {
            off(&mut g.pre);
            off(&mut g.post);
        }
    }
    let seq = q.active_sequence;
    s.playback().set_program(Some(Program { project: Arc::new(q), seq }));
    ui.repaint();
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    if id == "pick.color" {
        // the viewer picks while it is held; without an editor that takes a colour the qualifier comes up
        if matches!(phase, CmdPhase::Begin | CmdPhase::Press) && s.pick.taker == Taker::None {
            s.pick.open_qualifier = true;
        }
        // from a menu or the palette nothing is held: the next click picks, as with the button
        if phase == CmdPhase::Press {
            s.pick.armed = if s.pick.armed.is_some() { None } else { Some(crate::desk::pick::Mode::Replace) };
        }
        return true;
    }
    if !handles(id) {
        return false;
    }
    if !acts(phase) {
        return true;
    }
    let name = ui.cmds.label(id);
    let label = format!("{name} · {}", subject_name(s));
    match id {
        "still.grab" => {
            let Some(q) = s.seq().cloned() else { return true };
            // the frame that is on screen now, also when the playhead has moved on before the picture is made
            let t = q.rate.snap_down(s.f.t);
            let mut a = json!({"op": "grab", "at": format!("{}f", q.rate.to_frame_round(t))});
            if let Some(c) = s.target_clip().filter(|c| c.contains(s.f.t) && s.is_video(c.id)) {
                a["clip"] = json!(format!("clip:{}", c.id));
            }
            let of = s.target_clip().filter(|c| c.contains(s.f.t)).or_else(|| s.clip_under_playhead()).map(|c| crate::objects::clip_name(&c).to_string()).unwrap_or_default();
            a["label"] = json!(format!("{name} · {of}"));
            // the answer comes at once: the card in the gallery, or a toast that gets the picture
            if !crate::gallery::stills_on_screen(ui) {
                let slot: Arc<Mutex<Option<String>>> = Arc::default();
                ui.state::<Pending>(pending_id()).grabbed = slot.clone();
                let (app, px) = (s.app.clone(), ((36.0 * ui.draw.scale) as u32).next_multiple_of(18));
                let (p, key) = (s.f.p.clone(), hash64(&t.0.to_le_bytes(), s.f.rev ^ q.id));
                let quick = move || -> Option<pn_gpu::Tex> {
                    if let Some(f) = slot.lock().as_ref() {
                        if let Some(x) = app.engine.thumbs.file(f, px, Prio::Visible) {
                            return Some(x);
                        }
                    }
                    let (p, q) = (p.clone(), q.clone());
                    app.engine.thumbs.draft(key, px, Prio::Visible, move || Ok((p, q, t, None)))
                };
                let t = Toast::new(ToastKind::Ok, trf("grade.grabbed", &[("name", &of)])).action(tr("grade.show_still").text, "still.show");
                s.toast(ui, t.picture(quick));
            }
            background(s, ui, &name, "still_grab", "still", a, |_| None);
        }
        "still.show" => {
            match s.page {
                Page::Color => {}
                Page::Media | Page::Edit | Page::Cut => {
                    ui.post(crate::browser::ShowTab("looks"));
                    if !ui.cmds.is_on("panel.browser") {
                        ui.run("panel.browser");
                    }
                }
                _ => ui.run("page.color"),
            }
            ui.post(crate::gallery::ShowStills);
        }
        "version.new" => {
            // of the group, when its graph is the one that is shown
            let c = s.group_shown().map_or_else(|| clip_args(s), |g| vec![format!("group:{}", g.id)]);
            s.run(ui, "grade_version", json!({"op": "add", "clips": c, "label": label}));
        }
        "version.next" | "version.prev" => {
            let step = if id == "version.next" { 1 } else { -1 };
            if let Some(g) = s.group_shown() {
                let a = json!({"op": "select", "clips": [format!("group:{}", g.id)], "step": step, "label": label});
                s.run(ui, "grade_version", a);
                return true;
            }
            // around those of its own and those that its recording shares
            let mut calls: Vec<Value> = vec![];
            for c in clips(s) {
                let v = versions_of(&s.f.p, &c);
                if let Some(i) = v.iter().position(|v| v.current).filter(|_| v.len() > 1) {
                    let to = (i as i64 + step).rem_euclid(v.len() as i64) as u32;
                    calls.push(crate::gallery::version_call(s, c.id, to, json!({"op": "select", "clips": [format!("clip:{}", c.id)]})));
                }
            }
            match calls.len() {
                0 => {}
                1 => {
                    let mut a = calls.remove(0);
                    a["label"] = json!(label);
                    s.run(ui, "grade_version", a);
                }
                _ => {
                    let ops: Vec<Value> = calls.into_iter().map(|a| json!({"tool": "grade_version", "args": a})).collect();
                    s.run(ui, "batch", json!({"ops": ops, "label": label}));
                }
            }
        }
        "version.share" => {
            // one of each recording: the others of it that are chosen come to use it
            let v: Vec<ClipRef> = clips(s).into_iter().filter(|c| c.kind == ClipKind::Media).collect();
            let mut ops: Vec<Value> = vec![];
            let mut first: std::collections::BTreeMap<Id, (usize, Vec<Id>)> = Default::default();
            for c in v.iter().filter(|c| c.shared.is_empty()) {
                match first.get_mut(&c.media) {
                    Some(x) => x.1.push(c.id),
                    None => {
                        first.insert(c.media, (ops.len(), vec![]));
                        ops.push(json!({"tool": "grade_version", "args": {"op": "share", "clips": [format!("clip:{}", c.id)]}}));
                    }
                }
            }
            for (i, rest) in first.into_values().filter(|x| !x.1.is_empty()) {
                let rest: Vec<String> = rest.iter().map(|c| format!("clip:{c}")).collect();
                ops.push(json!({"tool": "grade_version", "args": {"op": "select", "clips": rest, "shared": format!("${i}.shared.0.shared")}}));
            }
            match ops.len() {
                0 => {}
                1 => {
                    let mut a = ops.remove(0)["args"].take();
                    a["label"] = json!(label);
                    s.run(ui, "grade_version", a);
                }
                _ => {
                    s.run(ui, "batch", json!({"ops": ops, "label": label}));
                }
            }
        }
        "version.unshare" => {
            let c: Vec<String> = clips(s).iter().filter(|c| !c.shared.is_empty()).map(|c| format!("clip:{}", c.id)).collect();
            s.run(ui, "grade_version", json!({"op": "unshare", "clips": c, "label": label}));
        }
        "version.default" => {
            let Some(c) = clips(s).into_iter().find(|c| c.kind == ClipKind::Media) else { return true };
            let mut a = json!({"op": "default", "clip": format!("clip:{}", c.id), "label": label});
            if !c.shared.is_empty() {
                a["shared"] = json!(c.shared)
            }
            s.run(ui, "grade_version", a);
        }
        "frame.save" => {
            let n = if s.viewer_axis() == crate::session::Axis::Source { s.source_item().map(|m| m.name.clone()) } else { s.seq().map(|q| q.name.clone()) };
            let t = ui.plat.save_panel(SavePanel { title: name, name: format!("{}.png", n.unwrap_or_default()), extensions: FRAME_FILES.map(String::from).to_vec(), ..Default::default() });
            ui.state::<Pending>(pending_id()).save = Some((For::Frame, t, s.app.here()));
        }
        "frame.saveSheet" => {
            let n = s.seq().map(|q| q.name.clone()).unwrap_or_default();
            let mut files = FRAME_FILES.map(String::from).to_vec();
            files.insert(1, "pdf".into());
            let t = ui.plat.save_panel(SavePanel { title: name, name: format!("{n}.png"), extensions: files, ..Default::default() });
            ui.state::<Pending>(pending_id()).save = Some((For::Sheet, t, s.app.here()));
        }
        "node.add" | "node.addParallel" | "node.addLayer" | "node.addOutside" => {
            let how = match id {
                "node.add" => "serial",
                "node.addParallel" => "parallel",
                "node.addOutside" => "outside",
                _ => "layer",
            };
            add_node(s, ui, &name, how, "corrector");
        }
        "node.addBefore" => {
            add_before(s, ui, &name);
        }
        _ if id.starts_with("printer.") => printer(s, ui, &name, id),
        _ if id.starts_with("channels.") => {
            let Some((.., c, _)) = crate::desk::primary::SWAPS.iter().find(|x| x.0 == id) else { return true };
            let targets: Vec<String> = s.target_nodes().iter().filter_map(|o| s.node_of(o)).map(|(k, n)| node_address(k, n)).collect();
            s.run(ui, "grade_node", json!({"op": "swap_channels", "targets": targets, "channels": c, "label": label}));
        }
        "node.arrange" => arrange(s, ui, &name),
        "node.compound" | "node.decompose" => {
            let Some((owner, v)) = chosen_nodes(s) else { return true };
            let label = format!("{name} · {}", s.name(&s.settle(Obj::Clip(owner))));
            let args = if id == "node.compound" {
                json!({"op": "compound", "clip": owner_address(s, owner), "nodes": v})
            } else {
                json!({"op": "decompose", "clip": owner_address(s, owner), "node": v[0]})
            };
            if let Some(o) = run_step(s, ui, "grade_node", args, &label) {
                // what was made is chosen; of what was put back the one that came out of it
                let pick = o.json.get("node").and_then(|v| v.as_u64()).or_else(|| o.json.get("nodes").and_then(|v| v.as_array()).and_then(|v| v.last()).and_then(|v| v.as_u64()));
                if let Some(n) = pick {
                    s.set_sub(Obj::Node(owner, n));
                }
            }
        }
        "node.layerAdd" => {
            let Some((owner, n)) = s.target_node() else { return true };
            let label = format!("{name} · {}", s.name(&s.settle(Obj::Clip(owner))));
            let mut args = json!({"op": "layer", "clip": owner_address(s, owner)});
            if n != 0 {
                args["graph"] = json!(n);
            }
            if let Some(o) = run_step(s, ui, "grade_node", args, &label) {
                if let Some(l) = o.json.get("node").and_then(|v| v.as_u64()) {
                    s.set_sub(Obj::Node(owner, l));
                }
            }
        }
        "node.extract" | "node.swap" => {
            let Some((owner, v)) = chosen_nodes(s) else { return true };
            let op = if id == "node.extract" { "extract" } else { "swap" };
            let label = format!("{name} · {}", s.name(&s.settle(Obj::Clip(owner))));
            s.run(ui, "grade_node", json!({"op": op, "clip": owner_address(s, owner), "nodes": v, "label": label}));
        }
        "node.share" | "node.unlink" | "node.lock" | "node.uses" => shared_node(s, ui, id, &name),
        "node.key" | "curve.key" => {
            let to: Vec<(Id, Id)> = s.target_nodes().iter().filter_map(|o| s.node_of(o)).filter(|n| n.1 != 0).collect();
            let label = format!("{name} · {}", to.first().map(|(k, n)| s.name(&Obj::Node(*k, *n))).unwrap_or_default());
            let ops: Vec<Value> = to
                .iter()
                .map(|(k, n)| {
                    let mut a = json!({"op": "add", "target": s.node_addr(*k, *n), "at": "playhead"});
                    if id == "curve.key" {
                        a["param"] = json!(pn_model::shapes::CURVES)
                    }
                    json!({"tool": "keyframe", "args": a})
                })
                .collect();
            s.run(ui, "batch", json!({"ops": ops, "label": label}));
        }
        "window.key" => {
            if let Some((_, _, w)) = tracker::window(s) {
                s.run(ui, "keyframe", json!({"op": "add", "target": format!("window:{}", w.id), "param": pn_model::shapes::POINTS, "at": "playhead", "label": format!("{name} · {}", windows::kind_name(w.kind))}));
            }
        }
        "node.compare" => {
            s.viewer.reference = Reference::Node;
            s.toggles.compare = true;
        }
        "grade.fromPrev" | "grade.fromPrev2" => {
            let n = if id == "grade.fromPrev" { 1 } else { 2 };
            if crate::photo_copy::from_before(s, ui, n) {
                return true;
            }
            let Some(from) = first(s).and_then(|c| before(s, &c, n)) else { return true };
            let c = clip_args(s);
            s.run(ui, "grade", json!({"op": "apply", "from": format!("clip:{}", from.id), "clips": c, "label": label}));
        }
        "grade.auto" => {
            let c = clip_args(s);
            // photos have a light of their own kind, and a set has one
            if s.seq().is_some_and(|q| q.album) {
                let alone = crate::photo_desk::alone(s);
                background(s, ui, &name, "wheel", "photo", json!({"op": "tone", "ids": c, "alone": alone, "label": label}), |_| None);
                return true;
            }
            background(s, ui, &name, "wheel", "grade", json!({"op": "auto", "clips": c, "label": label}), |_| None);
        }
        "grade.suggested" | "suggestion.take" => suggest::run(s, ui, id),
        "lut.relink" => crate::lut_files::run(s, ui),
        "lut.convert" => crate::lut_files::convert(s, ui),
        "pick.white" | "pick.grey" | "pick.black" => {
            if let Some((aim, _)) = Aim::PICKERS.iter().find(|x| x.1 == id) {
                s.pick.toggle(*aim);
            }
        }
        "grade.match" => {
            let Some((from, t)) = reference(s) else { return true };
            let c: Vec<String> = clips(s).iter().filter(|c| c.id != from).map(|c| format!("clip:{}", c.id)).collect();
            let a = json!({"op": "match", "clips": c, "reference": format!("clip:{from}"), "at": t.secs().to_string(), "label": label});
            background(s, ui, &name, "difference", "grade", a, evidence);
        }
        "grade.chart" | "grade.chartShown" => {
            let Some(c) = clips(s).first().cloned() else { return true };
            let mut a = json!({"op": "chart", "clip": format!("clip:{}", c.id), "label": label});
            // as it is seen now, where the playhead is on it
            if (c.start..c.end()).contains(&s.f.t) {
                a["at"] = json!("playhead")
            }
            if id == "grade.chartShown" {
                a["display"] = json!(s.seq().map_or_else(|| s.f.p.color.output.clone(), |q| s.f.p.color_of(&q).output.clone()))
            }
            background(s, ui, &name, "wheel", "grade", a, |o| Some(trf("grade.chart_done", &[("d", &pn_ui::num!("{:.1}", o["delta_e"]["mean"].as_f64().unwrap_or(0.0)))])));
        }
        "grade.ripple" | "grade.rippleOffset" | "grade.ripplePercent" | "grade.appendNode" => ripple(s, ui, id, &label),
        "grade.save" => {
            let Some(c) = clips(s).first().map(|c| c.id) else { return true };
            let n = subject_name(s);
            let a = json!({"op": "save", "clip": format!("clip:{c}"), "at": "playhead"});
            background(s, ui, &name, "gallery", "grade", a, move |o| Some(trf("grade.look_saved", &[("name", o["name"].as_str().unwrap_or(&n))])));
        }
        "grade.saveLut" | "grade.saveLutLog" => {
            let Some(c) = clips(s).first().cloned() else { return true };
            let t = ui.plat.save_panel(SavePanel { title: name, name: format!("{}.cube", c.name), extensions: vec!["cube".into()], ..Default::default() });
            ui.state::<Pending>(pending_id()).save = Some((For::Lut(c.id, id == "grade.saveLutLog"), t, s.app.here()));
        }
        "grade.saveCdl" => {
            let t = ui.plat.save_panel(SavePanel { title: name, name: format!("{}.cdl", subject_name(s)), extensions: vec!["cdl".into(), "cc".into(), "ccc".into()], ..Default::default() });
            ui.state::<Pending>(pending_id()).save = Some((For::Cdl, t, s.app.here()));
        }
        "grade.saveAmf" => {
            let t = ui.plat.save_panel(SavePanel { title: name, name: format!("{}.amf", subject_name(s)), extensions: vec!["amf".into()], ..Default::default() });
            ui.state::<Pending>(pending_id()).save = Some((For::Amf, t, s.app.here()));
        }
        "grade.importCdl" => {
            let t = ui.plat.open_panel(OpenPanel::file().types(&["cdl", "cc", "ccc", "edl"]).title(name));
            ui.state::<Pending>(pending_id()).open = Some((t, s.app.here(), ["cdl_import", "grade.importCdl"]));
        }
        "grade.importAmf" => {
            let t = ui.plat.open_panel(OpenPanel::file().types(&["amf"]).title(name));
            ui.state::<Pending>(pending_id()).open = Some((t, s.app.here(), ["amf_import", "grade.importAmf"]));
        }
        "space.import" => {
            let t = ui.plat.open_panel(OpenPanel::file().types(&[pn_engine::spaces::EXT, "json"]).title(name));
            ui.state::<Pending>(pending_id()).space = Some(t);
        }
        "ocio.config" => {
            let t = ui.plat.open_panel(OpenPanel::file().types(&["ocio", "ocioz"]).title(name));
            ui.state::<Pending>(pending_id()).config = Some((t, s.app.here()));
        }
        "ocio.none" => {
            s.run(ui, "color_manage", json!({"op": "ocio", "config": "", "label": label}));
        }
        // (the latest of those that OpenColorIO has built in; others by name through the command)
        "ocio.cg" | "ocio.studio" => {
            let name = if id == "ocio.cg" { "ocio://cg-config-latest" } else { "ocio://studio-config-latest" };
            s.run(ui, "color_manage", json!({"op": "ocio", "config": name, "label": label}));
        }
        "space.adopt" => {
            let v: Vec<Value> = pn_engine::spaces::not_in_library(&s.f.p).into_iter().filter(|x| x.1).map(|x| json!({"tool": "color_manage", "args": {"op": "adopt", "space": x.0}})).collect();
            s.run(ui, "batch", json!({"ops": v, "label": label}));
        }
        "space.keep" => {
            for (n, _) in pn_engine::spaces::not_in_library(&s.f.p) {
                if s.run(ui, "color_manage", json!({"op": "keep", "space": n})).is_some() {
                    s.toast(ui, Toast::new(ToastKind::Ok, trf("grade.space_kept", &[("name", &n)])));
                }
            }
        }
        "grade.group" => {
            let c = clip_args(s);
            let mut a = json!({"op": "add", "clips": c, "label": label});
            // clips join the group that one of them is in
            if let Some(g) = clips(s).iter().map(|c| c.group).find(|g| *g != 0) {
                a["group"] = json!(format!("group:{g}"));
            }
            s.run(ui, "grade_group", a);
        }
        "grade.collapse" => {
            let c: Vec<String> = clips(s).iter().filter(|c| c.group != 0).map(|c| format!("clip:{}", c.id)).collect();
            s.run(ui, "grade_group", json!({"op": "collapse", "clips": c, "label": label}));
        }
        "grade.ungroup" => {
            let c: Vec<String> = clips(s).iter().filter(|c| c.group != 0).map(|c| format!("clip:{}", c.id)).collect();
            s.run(ui, "grade_group", json!({"op": "remove", "clips": c, "label": label}));
        }
        "window.circle" | "window.rectangle" | "window.polygon" | "window.curve" | "window.gradient" => add_window(s, ui, id, &name),
        // the menu of the five kinds opens at the button; by key or palette the first kind is added
        "window.add" => add_window(s, ui, "window.circle", &name),
        "track.forward" | "track.backward" | "track.both" => tracker::start(ui, s, &name, &id[6..]),
        "track.stop" => tracker::stop(ui, s),
        "track.clear" => tracker::clear(ui, s),
        "track.features" => s.pick.toggle(Aim::Feature),
        "window.convert" => {
            if let Some((_, _, w)) = tracker::window(s) {
                s.run(ui, "grade_node", json!({"op": "window_convert", "window": format!("window:{}", w.id), "at": "playhead", "label": format!("{name} · {}", windows::kind_name(w.kind))}));
            }
        }
        "scope.window" => crate::scopes::toggle_window(ui, s),
        x if x.starts_with("scope.") => crate::scopes::toggle(ui, &x[6..]),
        x if x.starts_with("memory.") => {
            let Some(c) = clips(s).first().map(|c| c.id) else { return true };
            let n: u32 = x[7..].parse().unwrap_or(0);
            let a = json!({"op": "save", "clip": format!("clip:{c}"), "memory": n, "at": "playhead"});
            let text = trf("grade.stored", &[("n", &n.to_string()), ("clip", &subject_name(s))]);
            background(s, ui, &name, "gallery", "grade", a, move |_| Some(text.clone()));
        }
        x if x.starts_with("favourite.") => {
            let n = x[10..].parse().unwrap_or(0);
            let Some(o) = favourites::get(ui, s, n) else { return true };
            apply_look(s, ui, &o);
        }
        _ => return false,
    }
    true
}
fn handles(id: &str) -> bool {
    matches!(
        id,
        "frame.save" | "frame.saveSheet" | "space.import" | "space.adopt" | "space.keep" | "ocio.config" | "ocio.none" | "ocio.cg" | "ocio.studio" | "lut.relink" | "lut.convert" | "pick.white" | "pick.grey" | "pick.black" | "suggestion.take" | "still.grab" | "still.show" | "track.forward" | "track.backward" | "track.both" | "track.stop" | "track.features" | "track.clear" | "curve.key" | "window.key" | "window.convert" | "window.add" | "window.circle" | "window.rectangle" | "window.polygon" | "window.curve" | "window.gradient"
    ) || ["version.", "node.", "grade.", "favourite.", "memory.", "scope.", "printer.", "channels."].iter().any(|p| id.starts_with(p))
}
/// What an automatic correction did and why, in words (G-60).
fn evidence(v: &Value) -> Option<String> {
    let list = v.get("clips").or(v.get("matched"))?.as_array()?;
    let r = list.first()?;
    let num = |k: &str| r.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0);
    let more = suggest::why_of(list);
    let mut out = vec![];
    for (id, dec, least) in [("exposure", 2, 0.005), ("temp", 0, 0.5), ("tint", 0, 0.5)] {
        let x = num(id);
        if x.abs() > least {
            let name = schemas::node().def(id).map(crate::params::param_name).unwrap_or(id);
            out.push(format!("{name} {}", pn_ui::num!("{x:+.dec$}")));
        }
        // beside the number it is about: the end of a long message is cut
        if let ("exposure", Some(w)) = (id, &more) {
            out.push(w.clone());
        }
    }
    // (as the row shows it, G-52a: 0 = as it is)
    if let Some(x) = r.get("contrast").and_then(|x| x.as_f64()).filter(|x| x.abs() >= 0.5) {
        out.push(format!("{} {}", schemas::node().def("contrast").map(crate::params::param_name).unwrap_or(""), pn_ui::num!("{x:+.0}")));
    }
    let says = |k: &str| r.get("evidence").and_then(|e| e.get(k)).and_then(|x| x.as_bool()) == Some(true);
    if out.is_empty() {
        out.push(tr("grade.nothing").text.into());
    }
    if let Some(e) = r.get("evidence") {
        let share = e.get("neutral_share").and_then(|x| x.as_f64()).unwrap_or(0.0);
        if e.get("confidence").and_then(|x| x.as_f64()).unwrap_or(0.0) > 0.05 {
            out.push(trf("grade.neutral", &[("n", &format!("{:.0}", share * 100.0))]));
        }
        if says("low_key") {
            out.push(tr("grade.low_key").text.into());
        }
    }
    // (the reason says itself of how many clips it speaks)
    if list.len() > 1 && more.is_none() {
        out.push(trf("desk.n_clips", &[("n", &list.len().to_string())]));
    }
    Some(out.join(" · "))
}
/// Puts a still, look or saved grade onto the target clips.
pub fn apply_look(s: &mut Session, ui: &mut Ui, o: &Obj) {
    let ids: Vec<Id> = clips(s).iter().map(|c| c.id).collect();
    match favourites::apply(s, o, &ids) {
        Ok((tool, mut a)) => {
            let look = favourites::name(s, o);
            a["label"] = json!(trf("grade.apply", &[("look", &look), ("name", &subject_name(s))]));
            if let Some(o) = s.run(ui, tool, a) {
                // what a grade from a file names and is not here
                super::media::differs(s, ui, &look, &o.json, crate::notes::read::Against::File);
            }
        }
        Err(e) => ui.set_hint(e),
    }
}
/// Adds a node beside the target node and makes it the subject.
pub fn add_node(s: &mut Session, ui: &mut Ui, name: &str, how: &str, kind: &str) -> Option<Obj> {
    let (owner, n) = s.target_node()?;
    let mut a = json!({"op": "add", "clip": owner_address(s, owner), "kind": kind, "connect": how});
    if n != 0 {
        a["after"] = json!(n);
    }
    let o = run_step(s, ui, "grade_node", a, &format!("{name} · {}", s.name(&s.settle(Obj::Clip(owner)))))?;
    let id = o.json.get("node").and_then(|v| v.as_u64())?;
    s.set_sub(Obj::Node(owner, id));
    Some(Obj::Node(owner, id))
}
/// Steps of the printer's lights: red, green, blue, all; more and less of it.
pub const LIGHTS: [&str; 4] = ["red", "green", "blue", "all"];
fn printer(s: &mut Session, ui: &mut Ui, name: &str, id: &str) {
    let Some((light, up)) = id.strip_prefix("printer.").and_then(|x| x.strip_suffix("Up").map(|l| (l, true)).or_else(|| x.strip_suffix("Down").map(|l| (l, false)))) else { return };
    let Some(i) = LIGHTS.iter().position(|l| *l == light) else { return };
    let mut n = [0.0f64; 4];
    n[i] = if up { 1.0 } else { -1.0 };
    let nodes: Vec<(Id, Id)> = s.target_nodes().iter().filter_map(|o| s.node_of(o)).collect();
    let targets: Vec<String> = nodes.iter().map(|(k, n)| node_address(*k, *n)).collect();
    if targets.is_empty() {
        return;
    }
    let label = format!("{name} · {}", subject_name(s));
    s.run(ui, "param_set", json!({"targets": targets, "values": {"offset": {"points": n}}, "at": "playhead", "merge": true, "label": label}));
    // where the lights stand now
    if let (Some((k, n)), Some(q)) = (nodes.first(), s.seq().cloned()) {
        let p = s.app.engine.doc.snapshot();
        let q = p.seq(q.id).cloned().unwrap_or(q);
        let one = pn_commands::printer::step(pn_commands::printer::space_of(&p, &q, *k, *n, s.f.t));
        let v = s.node(*k, *n).map_or([0.0; 4], |n| n.params.value(schemas::node(), "offset", s.f.t));
        let text = ["R", "G", "B", "\u{2211}"].iter().zip(v).map(|(l, v)| format!("{l} {:+.0}", v as f64 / one).replace('-', "\u{2212}")).collect::<Vec<_>>().join("  ");
        s.say(ui, trf("grade.points", &[("n", &text)]));
    }
}
/// Adds a node in front of the target node and makes it the subject.
fn add_before(s: &mut Session, ui: &mut Ui, name: &str) -> Option<()> {
    let (owner, n) = s.target_node()?;
    let Obj::Node(owner, n) = s.settle(Obj::Node(owner, n)) else { return None };
    if n == 0 {
        // there is none yet: the first one is the one
        add_node(s, ui, name, "serial", "corrector")?;
        return Some(());
    }
    let a = json!({"op": "add", "clip": owner_address(s, owner), "kind": "corrector", "before": n});
    let o = run_step(s, ui, "grade_node", a, &format!("{name} · {}", s.name(&s.settle(Obj::Clip(owner)))))?;
    let id = o.json.get("node").and_then(|v| v.as_u64())?;
    s.set_sub(Obj::Node(owner, id));
    Some(())
}
/// A command whose own argument `label` means something else (the label of a node): the undo label goes another way.
pub fn run_step(s: &mut Session, ui: &mut Ui, tool: &str, args: Value, label: &str) -> Option<Out> {
    let o = s.run(ui, "batch", json!({"ops": [{"tool": tool, "args": args}], "label": label}))?;
    Some(Out { json: o.json["results"][0].clone(), ..o })
}
/// The chosen nodes of one graph, else the one that is the subject.
fn chosen_nodes(s: &Session) -> Option<(Id, Vec<Id>)> {
    let mut v: Vec<(Id, Id)> = s.sub.iter().filter_map(|o| if let Obj::Node(k, n) = o { Some((*k, *n)) } else { None }).collect();
    if v.is_empty() {
        v.extend(s.target_node())
    }
    let owner = v.first()?.0;
    v.retain(|x| x.0 == owner && x.1 != 0);
    Some((owner, v.into_iter().map(|x| x.1).collect::<Vec<_>>())).filter(|v| !v.1.is_empty())
}
/// A node that clips share: made one, the clip's own again, locked, and the clips that have it.
fn shared_node(s: &mut Session, ui: &mut Ui, id: &str, name: &str) {
    let Some((owner, n)) = s.target_node().filter(|t| t.1 != 0) else { return };
    let Some(node) = s.node(owner, n).cloned() else { return };
    let addr = s.node_addr(owner, n);
    let label = format!("{name} · {}", crate::desk::header::node_label(s, owner, n));
    match id {
        "node.share" => {
            let to: Vec<String> = clips(s).iter().filter(|c| c.id != owner).map(|c| format!("clip:{}", c.id)).collect();
            let mut a = json!({"op": "share", "node": addr, "label": label});
            if !to.is_empty() {
                a["clips"] = json!(to)
            }
            s.run(ui, "grade_node", a);
        }
        "node.unlink" => drop(s.run(ui, "grade_node", json!({"op": "unlink", "node": addr, "label": label}))),
        "node.lock" => drop(s.run(ui, "grade_node", json!({"op": "lock", "node": addr, "on": !node.locked, "label": label}))),
        _ => {
            let Some((_, u)) = pn_model::edit::shared_nodes(&s.f.p).into_iter().find(|x| x.0.shared == node.shared) else { return };
            let now = s.seq().map_or(0, |q| q.id);
            let all: std::collections::BTreeSet<Id> = u.iter().map(|u| u.clip).collect();
            let lines: std::collections::BTreeSet<Id> = u.iter().map(|u| u.timeline).collect();
            let here: std::collections::BTreeSet<Id> = u.iter().filter(|u| u.timeline == now).map(|u| u.clip).collect();
            s.sel.set(here.into_iter().map(Obj::Clip));
            ui.set_hint(&trf("nodes.in_clips", &[("name", &node.label), ("n", &all.len().to_string()), ("t", &lines.len().to_string())]));
        }
    }
}
/// Tidy positions of every node of the target's graph.
fn arrange(s: &mut Session, ui: &mut Ui, name: &str) {
    let Some((owner, n)) = s.target_node() else { return };
    let Some(g) = s.grade_with(owner, n).cloned() else { return };
    // on the grid of the model: the panel lays such a graph out for its own width
    let pos: serde_json::Map<String, Value> =
        crate::nodes::tidy(&g).into_iter().map(|(id, p)| (id.to_string(), json!([p.x / GRAPH_GRID.x * 160.0, (p.y / GRAPH_GRID.y).round() * 110.0]))).collect();
    let label = format!("{name} · {}", s.name(&s.settle(Obj::Clip(owner))));
    s.run(ui, "grade_node", json!({"op": "move", "clip": owner_address(s, owner), "positions": pos, "label": label}));
}
/// A window of a kind in the target node; it becomes the subject, its handles are in the viewer.
pub fn add_window(s: &mut Session, ui: &mut Ui, id: &str, name: &str) {
    let Some((owner, n)) = s.target_node() else { return };
    let Some(k) = windows::KINDS.iter().find(|k| k.0 == id) else { return };
    let mut a = json!({"op": "window_add", "clip": owner_address(s, owner), "shape": k.1, "label": format!("{} · {name}", ui.cmds.label("window.add"))});
    if n != 0 {
        a["node"] = json!(n);
    }
    let Some(o) = s.run(ui, "grade_node", a) else { return };
    let w = o.json.get("window").and_then(|v| v.as_str()).and_then(|v| v.strip_prefix("window:")).and_then(|v| v.parse::<Id>().ok());
    let n = o.json.get("node").and_then(|v| v.as_u64()).unwrap_or(n);
    if let Some(w) = w {
        s.set_sub(Obj::Window(owner, n, w));
    }
}

// ------------------------------------------------------------------ object verbs
/// An object verb that a list or a context menu took.
pub fn part_verb(s: &mut Session, ui: &mut Ui, id: &str) {
    super::answered(s, ui, id, |s, ui| _ = super::object::run(s, ui, id, CmdPhase::Press))
}
/// Verbs that parts of a grade have.
pub fn part_available(id: &str) -> Result<(), String> {
    match id {
        "object.label" | "object.note" | "object.open" => Err(tr("reason.not_for").text.into()),
        _ => Ok(()),
    }
}
fn go(s: &mut Session, ui: &mut Ui, id: &str, v: &[Obj], calls: Vec<(&'static str, Value)>) {
    let n = calls.len();
    let what = match v {
        [o] => part_name(s, &s.settle(o.clone())),
        _ => format!("{} {}", v.len(), v[0].kind().name()),
    };
    let label = format!("{} · {what}", ui.cmds.label(id));
    if n > 1 {
        let ops: Vec<Value> = calls.into_iter().map(|(t, x)| json!({"tool": t, "args": x})).collect();
        s.run(ui, "batch", json!({"ops": ops, "label": label}));
    } else if let Some((t, mut x)) = calls.into_iter().next() {
        x["label"] = json!(label);
        s.run(ui, t, x);
    }
}
/// Names for labels: windows and nodes of any graph too.
fn part_name(s: &Session, o: &Obj) -> String {
    crate::desk::header::label(s, o)
}
/// Grades by keys (the most repeated action of a colourist): `⌘C` on a clip or a node, `⌥⌘V` on any other, graded or not. A clip pasted onto
/// another one on this page gives its grade at once; `⌘V` of nodes puts them after the target node. False: not a matter of grades.
pub fn clipboard(s: &mut Session, ui: &mut Ui, id: &str, v: &[Obj]) -> bool {
    let name = ui.cmds.label(id);
    if follow_rule(s, ui, id, v) {
        return true;
    }
    match id {
        "object.paste" | "object.pasteInsert" | "object.pasteOnto" => {
            if s.app.clipboard().is_null() {
                let t = ui.plat.clipboard_text().and_then(|t| serde_json::from_str::<Value>(&t).ok());
                if let Some(j) = t.filter(|j| j["pounce"].is_string()) {
                    s.app.set_clipboard(j);
                }
            }
            let parts = v.iter().all(|o| matches!(o.kind(), Kind::Clip | Kind::Node | Kind::Window | Kind::Param | Kind::Key | Kind::Point));
            let kind = s.app.clipboard_kind();
            match kind.as_deref() {
                Some("nodes") if parts => paste_nodes(s, ui, id, v, &name),
                Some("clips") if parts && s.page == Page::Color && id == "object.pasteOnto" => paste_grade(s, ui, &name),
                _ => return false,
            }
            true
        }
        _ => false,
    }
}
fn keep_text(s: &Session, ui: &mut Ui) {
    let t = s.app.clipboard().to_string();
    ui.plat.set_clipboard_text(&t);
}
/// What only came along with the playhead is not taken away by a key that may be meant for something else; its clip is copied, not itself. On
/// Color the clip under the playhead is the target without a selection.
fn follow_rule(s: &mut Session, ui: &mut Ui, id: &str, v: &[Obj]) -> bool {
    let follows = s.follows();
    match id {
        "object.remove" | "object.removeClose" | "object.cut" if follows => {
            let n = v.first().map(|o| part_name(s, o)).unwrap_or_default();
            ui.set_hint(&trf("grade.follows", &[("name", &n)]));
            true
        }
        "object.copy" if follows && !s.sub.is_empty() || s.page == Page::Color && v.is_empty() => {
            let (parts, sel) = (s.sub.clone(), s.sel.clone());
            s.sub.clear();
            if s.sel.is_empty() {
                let Some(c) = clips(s).first().map(|c| c.id) else {
                    s.sub = parts;
                    return false;
                };
                s.sel.replace(Obj::Clip(c));
            }
            super::object::run(s, ui, id, CmdPhase::Press);
            (s.sub, s.sel) = (parts, sel);
            true
        }
        _ => false,
    }
}
fn paste_grade(s: &mut Session, ui: &mut Ui, name: &str) {
    let c = s.app.clipboard();
    let graded = c["clips"].as_array().into_iter().flatten().any(|x| x["track"] == "video" && !x["clip"]["grade"].is_null());
    let to = clip_args(s);
    if to.is_empty() {
        return ui.set_hint(tr("reason.no_clip").text);
    }
    if !graded {
        return ui.set_hint(&format!("{name}: {}", tr("grade.copied_none")));
    }
    let label = format!("{name} · {} · {}", tr("obj.grade"), subject_name(s));
    s.run(ui, "edit", json!({"op": "paste_attributes", "clips": to, "what": ["grade"], "label": label}));
}
fn paste_nodes(s: &mut Session, ui: &mut Ui, id: &str, v: &[Obj], name: &str) {
    let chosen: Vec<Obj> = v.iter().filter(|o| matches!(o, Obj::Node(..))).cloned().collect();
    let nodes = if chosen.is_empty() { s.target_nodes() } else { chosen };
    let list: Vec<(Id, Id)> = nodes.iter().filter_map(|o| if let Obj::Node(k, n) = o { Some((*k, *n)) } else { None }).collect();
    let list: Vec<(Id, Id)> = list.into_iter().filter(|(k, _)| s.seq().is_none_or(|q| q.clip(*k).is_none()) || s.is_video(*k)).collect();
    if list.is_empty() {
        return ui.set_hint(&format!("{name}: {}", tr("reason.no_clip")));
    }
    let one = s.app.clipboard()["nodes"].as_array().map_or(0, Vec::len) == 1;
    let what = match list[..] {
        [(k, n)] => part_name(s, &Obj::Node(k, n)),
        _ => format!("{} {}", list.len(), Kind::Clip.name()),
    };
    let label = format!("{name} · {what}");
    if id == "object.pasteOnto" && one {
        let to: Vec<String> = list.iter().map(|(k, n)| s.node_addr(*k, *n)).collect();
        s.run(ui, "grade_node", json!({"op": "copy_to", "targets": to, "label": label}));
        return;
    }
    let mut owners: Vec<(Id, Id)> = vec![];
    for x in list {
        // several nodes of one graph: after the last of them
        match owners.iter_mut().find(|o| o.0 == x.0) {
            Some(o) => *o = x,
            None => owners.push(x),
        }
    }
    let ops: Vec<Value> = owners
        .iter()
        .map(|(k, n)| {
            let mut a = json!({"op": "paste", "clip": owner_address(s, *k)});
            if *n != 0 {
                a["after"] = json!(n);
            }
            json!({"tool": "grade_node", "args": a})
        })
        .collect();
    let lead = owners[0].0;
    if let Some(o) = s.run(ui, "batch", json!({"ops": ops, "label": label})) {
        select_new(s, lead, &o.json["results"][0]);
    }
}
/// Verbs (GT-3) of the parts of a grade, of versions and stills. False: not one of them.
pub fn object(s: &mut Session, ui: &mut Ui, id: &str, v: &[Obj]) -> bool {
    let v: Vec<Obj> = v.iter().map(|o| s.settle(o.clone())).collect();
    if follow_rule(s, ui, id, &v) {
        return true;
    }
    match v.first().map(Obj::kind) {
        Some(Kind::Node) => node_verb(s, ui, id, &v),
        Some(Kind::Window) => window_verb(s, ui, id, &v),
        Some(Kind::Point) => point_verb(s, ui, id, &v),
        Some(Kind::Version) => version_verb(s, ui, id, &v),
        Some(Kind::Still) => still_verb(s, ui, id, &v),
        _ => false,
    }
}
fn node_verb(s: &mut Session, ui: &mut Ui, id: &str, v: &[Obj]) -> bool {
    let list: Vec<(Id, Id)> = v.iter().filter_map(|o| if let Obj::Node(k, n) = o { Some((*k, *n)) } else { None }).collect();
    if crate::photo_point::verb(s, ui, id, &list) {
        return true;
    }
    if let Some((all, calls)) = crate::photo_parts::verb(s, id, &list) {
        go(s, ui, id, &all, calls);
        return true;
    }
    let Some((owner, first)) = list.first().copied() else { return false };
    if first == 0 {
        // the clip has no grade yet: there is a place for a node, but no node
        ui.set_hint(&format!("{}: {}", ui.cmds.label(id), tr("grade.no_grade")));
        return true;
    }
    let addr: Vec<String> = list.iter().map(|(k, n)| s.node_addr(*k, *n)).collect();
    let mine: Vec<Id> = list.iter().filter(|x| x.0 == owner).map(|x| x.1).collect();
    let clip = owner_address(s, owner);
    match id {
        "object.remove" | "object.removeClose" => go(s, ui, id, v, vec![("grade_node", json!({"op": "remove", "clip": clip, "nodes": mine}))]),
        "object.enable" => {
            let on = list.iter().any(|(k, n)| s.node(*k, *n).is_some_and(|n| n.enabled));
            go(s, ui, id, v, vec![("param_set", json!({"targets": addr, "values": {"enabled": !on}}))]);
        }
        "object.solo" => {
            let all = v.iter().all(|o| s.solo.contains(o));
            s.solo.retain(|o| !v.contains(o));
            if !all {
                s.solo.extend(v.iter().cloned());
            }
        }
        "object.reset" => {
            let calls = addr.iter().map(|a| ("grade", json!({"op": "reset", "node": a}))).collect();
            go(s, ui, id, v, calls);
        }
        "object.copy" | "object.cut" => {
            if s.run(ui, "grade_node", json!({"op": "copy", "clip": clip, "nodes": mine})).is_some() {
                keep_text(s, ui);
                ui.set_hint(&trf("grade.copied", &[("name", &part_name(s, &v[0]))]));
            }
            if id == "object.cut" {
                go(s, ui, id, v, vec![("grade_node", json!({"op": "remove", "clip": clip, "nodes": mine}))]);
            }
        }
        "object.paste" | "object.pasteInsert" if s.app.clipboard()["pounce"] == "windows" => {
            let label = format!("{} · {}", ui.cmds.label(id), s.name(&v[0]));
            s.run(ui, "grade_node", json!({"op": "paste", "node": addr[0], "label": label}));
        }
        "object.paste" | "object.pasteInsert" | "object.pasteOnto" => {
            let why = if s.app.clipboard().is_null() { "obj.empty_clipboard" } else { "obj.other_clipboard" };
            ui.set_hint(&format!("{}: {}", ui.cmds.label(id), tr(why)));
        }
        "object.duplicate" => {
            let label = format!("{} · {}", ui.cmds.label(id), s.name(&v[0]));
            if let Some(o) = s.run(ui, "grade_node", json!({"op": "duplicate", "clip": clip, "nodes": mine, "label": label})) {
                select_new(s, owner, &o.json);
            }
        }
        "object.nudgeBack" | "object.nudgeForward" => return shift(s, ui, id, owner, mine[0]),
        _ => return false,
    }
    true
}
fn select_new(s: &mut Session, owner: Id, v: &Value) {
    let ids: Vec<Id> = v.get("nodes").and_then(|n| n.as_array()).into_iter().flatten().filter_map(|x| x.as_u64()).collect();
    if !ids.is_empty() {
        s.sub.set(ids.into_iter().map(|n| Obj::Node(owner, n)));
    }
}
/// One place back or on in a chain of nodes.
fn shift(s: &mut Session, ui: &mut Ui, id: &str, owner: Id, n: Id) -> bool {
    let Some(g) = s.grade_with(owner, n).cloned() else { return false };
    let readers = |n: Id| -> Vec<(Id, usize)> {
        let mut v: Vec<(Id, usize)> = g.nodes.iter().flat_map(|x| x.inputs.iter().enumerate().filter(move |(_, i)| **i == n).map(move |(k, _)| (x.id, k))).collect();
        if g.output == n {
            v.push((0, 0));
        }
        v
    };
    let Some(x) = g.node(n) else { return false };
    let wire = if id == "object.nudgeForward" {
        match readers(n)[..] {
            [(r, _)] if r != 0 => readers(r).first().map(|(to, k)| (r, *to, *k)),
            _ => None,
        }
    } else {
        match x.inputs[..] {
            [i] if i != 0 && readers(i).len() == 1 => g.node(i).and_then(|y| y.inputs.first().map(|from| (*from, i, 0))),
            _ => None,
        }
    };
    match wire {
        Some((from, to, input)) => {
            let a = json!({"op": "insert", "clip": owner_address(s, owner), "node": n, "from": from, "to": to, "input": input});
            go(s, ui, id, &[Obj::Node(owner, n)], vec![("grade_node", a)]);
        }
        None => ui.set_hint(tr("grade.no_place").text),
    }
    true
}
fn window_verb(s: &mut Session, ui: &mut Ui, id: &str, v: &[Obj]) -> bool {
    let list: Vec<(Id, Id, Id)> = v.iter().filter_map(|o| if let Obj::Window(k, n, w) = o { Some((*k, *n, *w)) } else { None }).collect();
    let Some((owner, node, _)) = list.first().copied() else { return false };
    let get = |s: &Session, x: &(Id, Id, Id)| s.node(x.0, x.1).and_then(|n| n.windows.iter().find(|w| w.id == x.2)).cloned();
    let addr = |x: &(Id, Id, Id)| format!("window:{}", x.2);
    // all pieces of a photo's mask are the mask: without them its settings would be of the whole photo
    if crate::photo_parts::is_all(s, owner, node, &list.iter().map(|x| x.2).collect::<Vec<_>>()) && !id.starts_with("object.paste") {
        return node_verb(s, ui, id, &[Obj::Node(owner, node)]);
    }
    match id {
        "object.remove" | "object.removeClose" => {
            let calls = list.iter().map(|x| ("grade_node", json!({"op": "window_remove", "window": addr(x)}))).collect();
            go(s, ui, id, v, calls);
            s.set_sub(Obj::Node(owner, node));
        }
        "object.enable" => {
            let on = list.iter().any(|x| get(s, x).is_some_and(|w| !w.disabled));
            let calls = list.iter().map(|x| ("grade_node", json!({"op": "window_set", "window": addr(x), "enabled": !on}))).collect();
            go(s, ui, id, v, calls);
        }
        "object.reset" => {
            let vals: serde_json::Map<String, Value> = schemas::window().defs.iter().map(|d| (d.id.to_string(), Value::Null)).collect();
            let t: Vec<String> = list.iter().map(addr).collect();
            go(s, ui, id, v, vec![("param_set", json!({"targets": t, "values": vals}))]);
        }
        "object.copy" | "object.cut" => {
            let t: Vec<String> = list.iter().map(addr).collect();
            s.run(ui, "grade_node", json!({"op": "copy", "windows": t}));
            if id == "object.cut" {
                let calls = list.iter().map(|x| ("grade_node", json!({"op": "window_remove", "window": addr(x)}))).collect();
                go(s, ui, id, v, calls);
            }
        }
        "object.paste" | "object.pasteInsert" => {
            if s.app.clipboard()["pounce"] == "windows" {
                go(s, ui, id, v, vec![("grade_node", json!({"op": "paste", "node": s.node_addr(owner, node)}))]);
            } else {
                return node_verb(s, ui, id, &[Obj::Node(owner, node)]);
            }
        }
        "object.duplicate" => {
            let calls = list.iter().map(|x| ("grade_node", json!({"op": "window_duplicate", "window": addr(x)}))).collect();
            go(s, ui, id, v, calls);
        }
        x if x.starts_with("object.nudge") => {
            let w = s.seq().map_or(1920, |q| q.width).max(1) as f32;
            let k = step_size(x) / w;
            let t: Vec<String> = list.iter().map(addr).collect();
            go(s, ui, id, v, vec![("param_set", json!({"targets": t, "values": {"center": {"add": [k, 0.0]}}}))]);
        }
        _ => return false,
    }
    true
}
/// Signed size of a nudge in steps: 1, careful 0.1, stepped 10.
fn step_size(id: &str) -> f32 {
    let k = if id.ends_with("Fine") {
        0.1
    } else if id.ends_with("Stepped") {
        10.0
    } else {
        1.0
    };
    if id.starts_with("object.nudgeBack") { -k } else { k }
}
/// Points of the curves of a node: "node:12/3.curves.hue_sat".
fn point_verb(s: &mut Session, ui: &mut Ui, id: &str, v: &[Obj]) -> bool {
    let Some(Obj::Point(addr, _)) = v.first() else { return false };
    let Some((node, kind)) = addr.split_once(".curves.") else { return false };
    let Some(Obj::Node(k, n)) = owner_of(node).map(|o| s.settle(o)) else { return false };
    let Some(x) = s.node(k, n) else { return false };
    let Ok(ck) = serde_json::from_value::<CurveKind>(json!(kind)) else { return false };
    let mut pts: Curve = x.curves.get(ck).clone();
    let mut picked: Vec<usize> = v.iter().filter_map(|o| if let Obj::Point(a, i) = o { (a == addr).then_some(*i as usize) } else { None }).filter(|i| *i < pts.len()).collect();
    picked.sort_unstable();
    let hue = crate::desk::curves::HUE.iter().any(|h| h.1 == kind);
    let neutral = |x: f32| if hue { 0.5 } else { x };
    match id {
        "object.remove" | "object.removeClose" => {
            for i in picked.iter().rev() {
                pts.remove(*i);
            }
            s.set_sub(Obj::Param(addr.clone()));
        }
        "object.reset" => picked.iter().for_each(|i| pts[*i][1] = neutral(pts[*i][0])),
        x if x.starts_with("object.nudge") => {
            let d = step_size(x) * 0.001;
            picked.iter().for_each(|i| pts[*i][1] = (pts[*i][1] + d).clamp(0.0, 1.0));
        }
        _ => return false,
    }
    let label = format!("{} · {}", ui.cmds.label(id), crate::desk::header::curve_name(kind));
    s.run(ui, "grade", json!({"op": "set_curve", "targets": [s.node_addr(k, n)], "curve": kind, "points": pts, "label": label}));
    true
}
fn version_verb(s: &mut Session, ui: &mut Ui, id: &str, v: &[Obj]) -> bool {
    let Some(Obj::Version(clip, i)) = v.first().cloned() else { return false };
    let c = owner_address(s, clip);
    let of_group = s.f.p.groups.iter().find(|g| g.id == clip).map(|g| group_state(g).1.len());
    let own = || s.seq().and_then(|q| q.clip(clip)).map(|c| versions_of(&s.f.p, c).iter().filter(|v| !v.shared).count());
    let n = of_group.or_else(own).unwrap_or(1) as i64;
    match id {
        "object.remove" | "object.removeClose" => {
            let a = crate::gallery::version_call(s, clip, i, json!({"op": "remove", "clip": c}));
            go(s, ui, id, v, vec![("grade_version", a)]);
        }
        "object.duplicate" => {
            let a = crate::gallery::version_call(s, clip, i, json!({"op": "select", "clip": c}));
            go(s, ui, id, v, vec![("grade_version", a), ("grade_version", json!({"op": "add", "clip": c}))]);
        }
        // (those that the recording shares stand in their own order)
        "object.nudgeBack" | "object.nudgeForward" if (i as i64) < n => {
            let to = (i as i64 + if id == "object.nudgeBack" { -1 } else { 1 }).clamp(0, n - 1);
            go(s, ui, id, v, vec![("grade_version", json!({"op": "move", "clip": c, "index": i, "to": to}))]);
        }
        _ => return false,
    }
    true
}
fn still_verb(s: &mut Session, ui: &mut Ui, id: &str, v: &[Obj]) -> bool {
    match id {
        "object.remove" | "object.removeClose" => {
            let calls = v.iter().map(|o| ("still", json!({"op": "remove", "id": s.addr(o)}))).collect();
            go(s, ui, id, v, calls);
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_grade_command_is_handled() {
        let grade: Vec<&str> = crate::registry::CMDS
            .iter()
            .map(|c| c.id)
            .filter(|i| {
                ["still.grab", "version.", "node.", "grade.", "pick.", "favourite."].iter().any(|p| i.starts_with(p))
                    || matches!(*i, "track.forward" | "track.backward" | "track.both" | "track.stop" | "track.features" | "track.clear" | "curve.key" | "window.key" | "window.add")
                    || windows::KINDS.iter().any(|k| k.0 == *i)
            })
            .collect();
        assert!(grade.len() > 35);
        for id in grade {
            assert!(id == "pick.color" || handles(id), "{id}");
        }
    }
}
