//! Everyday edits (ui-spec 7.2): finding a frame and its uses, gaps, filling, ramps, moves over a picture, crops, flags, sound between frames,
//! bypass, stills of markers. Each is one command of `pn-commands` and one undo step.
use super::cut::label;
use crate::objects::*;
use crate::session::{Axis, FILE_ID, LINE_ID, REEL_ID, Session};
use pn_base::*;
use pn_model::*;
use pn_ui::i18n::Entry;
use pn_ui::prelude::{CmdPhase, OpenPanel, Ticket, Toast, ToastKind, Ui, tr, trf};
use serde_json::{Value, json};
use std::path::PathBuf;

pub const STRINGS: &[Entry] = &[
    ("day.no_use", "Not used in a timeline", "没有任何时间线使用它"),
    ("day.only_use", "Used here only", "只在这里用到"),
    ("day.n_uses", "Use {i} of {n} · {name}", "第 {i} 处，共 {n} 处 · {name}"),
    ("day.no_media", "No footage under the playhead", "播放头下没有素材片段"),
    ("day.not_round", "The timeline is no 360 video", "时间线不是 360 视频"),
    ("day.one_picture", "The timeline has one picture, not one of each eye", "时间线只有一路画面，没有双眼"),
    ("day.no_layers", "The target is no picture with layers", "目标不是带图层的图像"),
    ("day.two_recordings", "Choose two recordings with pictures: the first is the left eye", "请选择两段有画面的素材：先选的是左眼"),
    ("day.no_eyes_clip", "The target is no clip of a timeline of both eyes", "目标不是双眼时间线上的片段"),
    ("day.no_photos", "No photo is selected", "没有选中照片"),
    ("day.album", "Album {n}", "相册 {n}"),
    ("day.not_album", "The timeline is no album of photos", "时间线不是照片相册"),
    ("day.photos_to", "Save photos here", "把照片存到这里"),
    ("day.grouped", "{n} photos in {g} groups: those of a group are developed together", "{n} 张照片分成 {g} 组，同组照片一起调整"),
    ("day.none_grouped", "No photos belong together", "没有找到相近的照片"),
    ("day.not_source", "Open a source first", "先打开一个源素材"),
    ("day.no_move", "The clip does not move", "片段没有平移缩放"),
    ("day.no_items", "No media yet", "还没有素材"),
    ("day.no_sound", "Select a clip on an audio track", "先选择音频轨道上的片段"),
    ("day.on_frames", "It is on frames already", "已经对齐到帧"),
    ("day.no_picture", "Select a picture", "先选择画面片段"),
    ("day.two_pictures", "Select two pictures or more", "先选择两个或更多画面片段"),
    ("day.many_pictures", "A row has 16 pictures at most", "一排最多 16 个画面"),
    ("day.no_markers", "The timeline has no markers", "时间线没有标记"),
    ("day.stills", "{n} stills saved", "已存储 {n} 张静帧"),
    ("day.stills_to", "Save stills here", "把静帧存到这里"),
    ("day.short_handles", "{n} clips have shorter handles or were left out", "{n} 个片段余量不足或被略过"),
    ("day.sync", "Sound {ms} ms later than the picture", "声音比画面晚 {ms} 毫秒"),
    ("day.sync_early", "Sound {ms} ms earlier than the picture", "声音比画面早 {ms} 毫秒"),
    ("day.mixed_flags", "Clips and media only", "只用于片段和素材"),
    ("menu.ramps", "Speed ramps", "变速曲线"),
    ("menu.pan", "Pan and zoom", "平移缩放"),
    ("menu.crop", "Crop", "裁切"),
    ("menu.pip", "Picture in picture", "画中画"),
    ("menu.collage", "Collage", "拼贴"),
    ("menu.flags", "Flags", "旗标"),
    ("menu.sound", "Sound between frames", "帧间移动声音"),
];
const RAMPS: [&str; 11] = ["slow_in", "slow_out", "speed_up", "flash_in", "flash_out", "bullet", "hero", "montage", "jump_cut", "rewind", "boomerang"];
/// The folder that stills of markers go to, while the panel is open.
#[derive(Default)]
struct Folder(Option<(Ticket<Vec<PathBuf>>, Id, bool)>);
/// Where `go.uses` is in the list of uses.
#[derive(Default)]
struct Round {
    media: Id,
    at: usize,
}

/// Target clips on open tracks of a kind.
fn on(s: &Session, kind: TrackKind) -> Vec<ClipRef> {
    s.target_clips().into_iter().filter(|c| s.track_of(c.id).is_some_and(|f| f.0.kind == kind && !f.0.locked)).collect()
}
fn pictures(s: &Session) -> Vec<ClipRef> {
    on(s, TrackKind::Video)
}
fn sounds(s: &Session) -> Vec<ClipRef> {
    on(s, TrackKind::Audio)
}
fn addrs(v: &[ClipRef]) -> Vec<String> {
    v.iter().map(|c| format!("clip:{}", c.id)).collect()
}
/// The chosen gap, else the one under the playhead: on the track of the selection, else on the target tracks.
fn gap(s: &Session) -> Option<pn_model::edit::Gap> {
    let q = s.seq()?;
    if let Some(g) = super::gap::chosen(s).first() {
        return Some(*g);
    }
    let own = s.ids(Kind::Clip).first().and_then(|c| q.find(*c)).map(|f| f.0.id);
    let any = q.tracks().any(|t| t.target);
    q.tracks().filter(|t| own.map_or(!any || t.target, |o| t.id == o)).find_map(|t| pn_model::edit::gap_at(q, t.id, s.f.t))
}
/// Media item and time of it that the axis of the selection speaks of: the source, else what the target shows.
fn frame(s: &Session) -> Option<(Id, Time)> {
    if s.axis() == Axis::Source && s.source.reel.is_some() {
        return s.reel_at(s.app.engine.source.position()).map(|(m, t)| (m.id, t));
    }
    if s.axis() == Axis::Source && s.source.media != 0 && s.source.media != FILE_ID && s.source.media != LINE_ID {
        return Some((s.source.media, s.app.engine.source.position()));
    }
    let c = s.target_clip().filter(|c| c.kind == ClipKind::Media && c.media != 0)?;
    Some((c.media, c.source_time(s.f.t.clamp(c.start, (c.end() - Time(1)).max(c.start)))))
}
/// What a flag is put on: clips and media. Photos of an album have the flags of the photo, in all of its albums (`photo op=tag`, the search flag:).
fn flagged(s: &Session) -> (Vec<Id>, Vec<Id>) {
    if s.seq().is_some_and(|q| q.album) {
        let mut media: Vec<Id> = crate::photo_grid::meant(s).iter().map(|c| c.media).filter(|m| *m != 0).collect();
        media.dedup();
        return (vec![], media);
    }
    let media = s.ids(Kind::Media);
    if media.is_empty() { (s.target_clips().iter().map(|c| c.id).collect(), vec![]) } else { (vec![], media) }
}
/// Flags that all of them have.
fn common_flags(s: &Session) -> Vec<LabelColor> {
    let (clips, media) = flagged(s);
    let mut of = clips.iter().filter_map(|i| s.clip_ref(*i)).map(|c| &c.flags).chain(media.iter().filter_map(|i| s.f.p.media.get(i)).map(|m| &m.flags));
    let Some(mut all) = of.next().cloned() else { return vec![] };
    for f in of {
        all.retain(|c| f.contains(c));
        if all.is_empty() {
            break;
        }
    }
    all
}
fn color_of(id: &str) -> LabelColor {
    serde_json::from_value(json!(id.trim_start_matches("flag."))).unwrap_or_default()
}
/// The speed of a ramp over its time on the timeline, from its lowest (0, where none runs back) to its highest. What is left out is a notch.
fn ramp_course(parts: &[(f64, f64)]) -> Vec<f32> {
    let long = |p: &(f64, f64)| if p.1.is_infinite() { 0.04 } else { p.0 / p.1.abs() };
    let speed = |p: &(f64, f64)| if p.1.is_infinite() { 0.0 } else { p.1 };
    let total: f64 = parts.iter().map(long).sum();
    let top = parts.iter().map(speed).fold(0.0, f64::max).max(1e-6);
    let low = parts.iter().map(speed).fold(0.0, f64::min);
    crate::params::look::sampled(|x| {
        let mut t = x as f64 * total;
        let at = parts.iter().find(|p| {
            t -= long(p);
            t <= 1e-9
        });
        ((at.or(parts.last()).map_or(1.0, speed) - low) / (top - low)) as f32
    })
}
/// Both eyes in the viewer, and the number of each (`pn_render::EYES`).
const BOTH: [(&str, u8); 3] = [("viewer.sideBySide", 3), ("viewer.topBottom", 4), ("viewer.anaglyph", 5)];
pub fn update(s: &mut Session, ui: &mut Ui) {
    let view = s.playback().view();
    ui.cmds.set_on("viewer.bypassGrades", view.no_grades);
    ui.cmds.set_on("viewer.bypassEffects", view.no_fx);
    ui.cmds.set_on("viewer.bypassComps", view.no_comps);
    let (round, eyes) = s.seq().map_or((false, false), |q| (q.sphere, q.stereo));
    ui.cmds.set_on("viewer.look", round && view.look.is_some());
    ui.cmds.set_on("viewer.leftEye", eyes && view.eye == 1);
    ui.cmds.set_on("viewer.rightEye", eyes && view.eye == 2);
    for (id, e) in BOTH {
        ui.cmds.set_on(id, eyes && view.eye == e);
        ui.cmds.enable(id, if eyes { Ok(()) } else { Err(tr("day.one_picture").text) });
    }
    let two = s.ids(Kind::Media).iter().filter(|i| s.f.p.media.get(i).is_some_and(|m| m.info.has_video())).count() == 2;
    ui.cmds.enable("media.pairEyes", if two { Ok(()) } else { Err(tr("day.two_recordings").text) });
    let aligned = eyes && !s.target_video().is_empty();
    ui.cmds.enable("clip.alignEyes", if aligned { Ok(()) } else { Err(tr("day.no_eyes_clip").text) });
    ui.cmds.enable("viewer.look", if round { Ok(()) } else { Err(tr("day.not_round").text) });
    for id in ["viewer.leftEye", "viewer.rightEye"] {
        ui.cmds.enable(id, if eyes { Ok(()) } else { Err(tr("day.one_picture").text) });
    }
    let layered = s.target_video().iter().find(|c| s.f.p.media.get(&c.media).is_some_and(|m| m.info.meta.contains_key("layers") && m.decode.part == 0)).map(|c| c.id);
    ui.cmds.enable("clip.splitLayers", if layered.is_some() { Ok(()) } else { Err(tr("day.no_layers").text) });
    let chosen = s.ids(Kind::Media).iter().any(|i| s.f.p.media.get(i).is_some_and(|m| m.info.is_still()));
    ui.cmds.enable("media.album", if chosen { Ok(()) } else { Err(tr("day.no_photos").text) });
    ui.cmds.set_on("pan.rects", s.toggles.pan);
    ui.cmds.set_on("play.scrub", s.playback().scrubs());
    for (name, parts) in pn_commands::tools::RAMPS {
        let id = format!("ramp.{name}");
        if !ui.cmds.has_curve(&id) {
            ui.cmds.set_curve(&id, ramp_course(parts).into());
        }
    }
    let (pics, snd) = (pictures(s), sounds(s));
    let no_pic = if pics.is_empty() { Err(tr("day.no_picture").text) } else { Ok(()) };
    for d in crate::registry::CMDS.iter().filter(|d| d.id.starts_with("pan.") || d.id.starts_with("crop.") || d.id.starts_with("pip.")) {
        ui.cmds.enable(d.id, no_pic);
    }
    if no_pic.is_ok() && !pics.iter().any(|c| c.video.animated("zoom") || c.video.animated("position")) {
        for id in ["pan.swap", "pan.clear", "pan.linear", "pan.easeIn", "pan.easeOut", "pan.easeBoth"] {
            ui.cmds.enable(id, Err(tr("day.no_move").text));
        }
    }
    for d in crate::registry::CMDS.iter().filter(|d| d.id.starts_with("collage.")) {
        let why = match pics.len() {
            0 | 1 => Err(tr("day.two_pictures").text),
            n if n > 16 && d.id != "collage.grid" || n > 256 => Err(tr("day.many_pictures").text),
            _ => Ok(()),
        };
        ui.cmds.enable(d.id, why);
    }
    let moving = pics.iter().any(|c| c.has_source());
    for d in crate::registry::CMDS.iter().filter(|d| d.id.starts_with("ramp.") || d.id == "clip.fitFill") {
        ui.cmds.enable(d.id, if moving { Ok(()) } else { Err(tr("day.no_media").text) });
    }
    ui.cmds.set_on("crop.stays", !pics.is_empty() && pics.iter().all(|c| c.video.b(schemas::clip_video(), schemas::cv::CROP_STAYS, Time::ZERO)));
    for d in crate::registry::CMDS.iter().filter(|d| d.id.starts_with("sound.")) {
        ui.cmds.enable(d.id, if snd.is_empty() { Err(tr("day.no_sound").text) } else { Ok(()) });
    }
    let fill = super::gap::fillable(s);
    ui.cmds.enable("gap.fill", fill);
    ui.cmds.enable("gap.fillSpeed", fill);
    ui.cmds.enable("gap.mark", if gap(s).is_some() { Ok(()) } else { Err(tr("cut.no_gap").text) });
    let found = if s.target_clip().is_some_and(|c| c.media != 0) || s.axis() == Axis::Source && s.source.media != 0 { Ok(()) } else { Err(tr("day.no_media").text) };
    for id in ["go.timeline", "go.uses"] {
        ui.cmds.enable(id, found);
    }
    let some = if s.f.p.media.is_empty() { Err(tr("day.no_items").text) } else { Ok(()) };
    for id in ["timeline.byName", "timeline.byTimecode"] {
        ui.cmds.enable(id, some);
    }
    let footage = s.seq().is_some_and(|q| q.video.iter().any(|t| t.clips.iter().any(|c| c.kind == ClipKind::Media)));
    ui.cmds.enable("timeline.handles", if footage { Ok(()) } else { Err(tr("day.no_media").text) });
    let markers = s.seq().is_some_and(|q| q.markers.iter().any(|m| !m.off));
    for id in ["photo.export", "photo.print", "photo.collage", "photo.tiles", "photo.gallery", "photo.document", "photo.cutout", "photo.privacy", "photo.group", "photo.auto", "photo.camera"] {
        ui.cmds.enable(id, if s.seq().is_some_and(|q| q.album) { Ok(()) } else { Err(tr("day.not_album").text) });
    }
    crate::photo_merge::enable(s, ui);
    crate::photo_moved::enable(s, ui);
    crate::photo_follow::enable(s, ui);
    crate::photo_tether::enable(s, ui);
    ui.cmds.enable("still.markers", if markers { Ok(()) } else { Err(tr("day.no_markers").text) });
    let source = s.source.media != 0 && s.source.media != FILE_ID && s.source.media != REEL_ID && s.source.media != LINE_ID;
    ui.cmds.enable("place.replaceSync", if source { Ok(()) } else { Err(tr("day.not_source").text) });
    let flags = common_flags(s);
    for d in crate::registry::CMDS.iter().filter(|d| d.id.starts_with("flag.") && d.id != "flag.clear") {
        ui.cmds.set_on(d.id, !flags.is_empty() && flags.contains(&color_of(d.id)));
    }
    let id = pn_ui::prelude::Id::new("everyday.folder");
    if let Some((t, seq, album)) = ui.state::<Folder>(id).0.take() {
        match t.poll() {
            Some(v) => {
                if let Some(dir) = v.first() {
                    if album { crate::photo_out::to(s, ui, dir, seq, false) } else { stills(s, ui, dir, seq) }
                }
            }
            None => {
                ui.state::<Folder>(id).0 = Some((t, seq, album));
                ui.repaint_after(0.1);
            }
        }
    }
}
/// Camera RAW of an album becomes what its camera showed.
pub(crate) fn begin(s: &mut Session, ui: &mut Ui, album: &Value) {
    let name = ui.cmds.label("photo.auto").to_string();
    super::grade::background(s, ui, &name, "wheel", "photo", json!({"op": "auto", "album": album, "label": name}), |_| None);
}
fn stills(s: &mut Session, ui: &mut Ui, dir: &std::path::Path, seq: Id) {
    let args = json!({"op": "markers", "folder": dir.to_string_lossy(), "name": "{timeline}_{index:3}_{marker|or:marker}", "timeline": format!("timeline:{seq}")});
    if let Some(o) = s.run(ui, "still_export", args) {
        ui.toast(Toast::new(ToastKind::Ok, trf("day.stills", &[("n", &o.json["count"].to_string())])));
    }
}
/// Where a source frame is in the timelines; `next` goes round the uses.
fn find(s: &mut Session, ui: &mut Ui, uses: bool) {
    let Some((m, t)) = frame(s) else { return };
    let args = if uses { json!({"op": "uses", "media": format!("media:{m}")}) } else { json!({"op": "timeline", "media": format!("media:{m}"), "source_at": t.secs()}) };
    let Some(o) = s.run(ui, "match_frame", args) else { return };
    // a picture and its sound are one use
    let mut seen = std::collections::HashSet::new();
    let rows: Vec<(Id, Id, Time)> = o.json[if uses { "uses" } else { "places" }]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let q = pn_commands::id_of(&r["timeline"])?;
            let at = s.f.p.seq(q)?.rate.from_frame(r[if uses { "from" } else { "at" }]["f"].as_i64()?);
            Some((q, pn_commands::id_of(&r["clip"])?, at))
        })
        .filter(|x| seen.insert((x.0, x.2)))
        .collect();
    if rows.is_empty() {
        ui.set_hint(tr("day.no_use").text);
        return;
    }
    let here = s.seq().map_or(0, |q| q.id);
    let state = pn_ui::prelude::Id::new("everyday.round");
    let k = if uses {
        let r = ui.state::<Round>(state);
        let first = rows.iter().position(|x| x.0 == here && s.target_clip().is_some_and(|c| c.id == x.1));
        let k = if r.media == m { r.at + 1 } else { first.map_or(0, |i| i + 1) } % rows.len();
        *r = Round { media: m, at: k };
        k
    } else {
        // the place nearest to the playhead, in the timeline that is open if it is there
        (0..rows.len()).min_by_key(|i| (rows[*i].0 != here, (rows[*i].2 - s.f.t).abs())).unwrap_or(0)
    };
    let (q, c, at) = rows[k];
    if q != here {
        s.run(ui, "timeline", json!({"op": "activate", "timeline": format!("timeline:{q}")}));
    } else {
        s.push_back();
    }
    s.place_playhead(at, false);
    s.sel.replace(Obj::Clip(c));
    s.held = true;
    let name = s.f.p.seq(q).map(|x| x.name.clone()).unwrap_or_default();
    if uses && rows.len() == 1 {
        ui.set_hint(tr("day.only_use").text);
    } else if uses {
        ui.set_hint(&trf("day.n_uses", &[("i", &(k + 1).to_string()), ("n", &rows.len().to_string()), ("name", &name)]));
    }
    ui.relayout();
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    let mine = ["pan.", "crop.", "pip.", "collage.", "ramp.", "flag.", "sound.", "photo.merge"].iter().any(|p| id.starts_with(p))
        || crate::photo_moved::ALL.contains(&id)
        || id == crate::photo_follow::ID
        || id == crate::photo_tether::ID
        || matches!(id, "photo.film" | "photo.collage" | "photo.tiles" | "photo.gallery" | "photo.document" | "photo.cutout" | "photo.denoise" | "photo.enlarge" | "photo.negative" | "clip.fitFill" | "gap.mark" | "gap.fill" | "gap.fillSpeed" | "go.timeline" | "go.uses" | "play.scrub" | "viewer.bypassGrades" | "viewer.bypassEffects" | "viewer.bypassComps" | "viewer.look" | "viewer.leftEye" | "viewer.rightEye" | "viewer.sideBySide" | "viewer.topBottom" | "viewer.anaglyph" | "clip.alignEyes" | "media.pairEyes" | "clip.splitLayers" | "media.album" | "photo.export" | "photo.print" | "photo.group" | "photo.auto" | "photo.camera" | "still.markers" | "place.replaceSync" | "timeline.byName" | "timeline.byTimecode" | "timeline.handles");
    if !mine || !super::acts(phase) {
        return false;
    }
    let pics = pictures(s);
    let call = |s: &mut Session, ui: &mut Ui, tool: &'static str, mut a: Value, v: &[ClipRef]| {
        a["label"] = json!(label(ui, id, v));
        s.run(ui, tool, a).map(|o| o.json)
    };
    match id {
        "viewer.bypassGrades" | "viewer.bypassEffects" | "viewer.bypassComps" => {
            let v = s.playback().view();
            let (what, on) = match id {
                "viewer.bypassGrades" => ("grades", !v.no_grades),
                "viewer.bypassEffects" => ("effects", !v.no_fx),
                _ => ("compositions", !v.no_comps),
            };
            let a = json!({"op": "bypass", what: on});
            s.run(ui, "playback", a);
        }
        "viewer.look" => {
            let on = s.playback().view().look.is_none();
            s.run(ui, "immersive", json!({"op": "viewer", "on": on}));
        }
        "viewer.leftEye" | "viewer.rightEye" => {
            let eye = if id == "viewer.leftEye" { 1 } else { 2 };
            let to = if s.playback().view().eye == eye { "off" } else { ["left", "right"][eye as usize - 1] };
            s.run(ui, "immersive", json!({"op": "viewer", "eye": to}));
        }
        "viewer.sideBySide" | "viewer.topBottom" | "viewer.anaglyph" => {
            let e = BOTH.iter().find(|x| x.0 == id).map_or(0, |x| x.1);
            let to = if s.playback().view().eye == e { "off" } else { pn_render::EYES[e as usize] };
            s.run(ui, "immersive", json!({"op": "viewer", "eye": to}));
        }
        "media.pairEyes" => {
            let ids: Vec<String> = s.ids(Kind::Media).iter().filter(|i| s.f.p.media.get(i).is_some_and(|m| m.info.has_video())).map(|i| format!("media:{i}")).collect();
            if let [l, r] = &ids[..] {
                s.run(ui, "immersive", json!({"op": "pair", "left": l, "right": r}));
            }
        }
        "clip.alignEyes" => {
            let clips: Vec<String> = s.target_video().iter().map(|c| format!("clip:{}", c.id)).collect();
            s.run(ui, "immersive", json!({"op": "align", "clips": clips}));
        }
        "clip.splitLayers" => {
            let Some(c) = s.target_video().into_iter().find(|c| s.f.p.media.get(&c.media).is_some_and(|m| m.info.meta.contains_key("layers") && m.decode.part == 0)) else { return true };
            s.run(ui, "edit", json!({"op": "split_layers", "clip": format!("clip:{}", c.id), "label": label(ui, id, &[c])}));
        }
        "media.album" => {
            let ids: Vec<String> = s.ids(Kind::Media).iter().filter(|i| s.f.p.media.get(i).is_some_and(|m| m.info.is_still())).map(|i| format!("media:{i}")).collect();
            let n = s.f.p.sequences.glances().filter(|q| q.album).count() + 1;
            let name = trf("day.album", &[("n", &n.to_string())]);
            let l = format!("{} · {name}", ui.cmds.label(id));
            if let Some(o) = s.run(ui, "photo", json!({"op": "album", "name": name, "ids": ids, "plain": true, "label": l})) {
                s.run(ui, "timeline", json!({"op": "activate", "timeline": o.json["album"]}));
                // (without it camera RAW is as dark as footage that is graded from nothing)
                if s.ids(Kind::Media).iter().any(|i| s.f.p.media.get(i).is_some_and(|m| m.is_raw_photo())) {
                    begin(s, ui, &o.json["album"])
                }
            }
        }
        "play.scrub" => {
            let on = !s.playback().scrubs();
            s.run(ui, "playback", json!({"op": "scrub", "on": on}));
            ui.persist.set_bool("play/scrub", on);
        }
        "go.timeline" => find(s, ui, false),
        "go.uses" => find(s, ui, true),
        "gap.fill" | "gap.fillSpeed" => super::gap::fill(s, ui, id == "gap.fillSpeed"),
        "gap.mark" => {
            if let (Some(g), Some(q)) = (gap(s), s.seq().cloned()) {
                let f = |t: Time| format!("{}f", q.rate.to_frame_round(t));
                let l = format!("{} · {}", ui.cmds.label(id), q.track_label(g.track));
                s.run(ui, "timeline", json!({"op": "set_range", "in": f(g.from), "out": f(g.to), "label": l}));
            }
        }
        "timeline.byName" | "timeline.byTimecode" => {
            let ids = s.ids(Kind::Media);
            let order = if id == "timeline.byName" { "name" } else { "timecode" };
            let mut a = json!({"op": "media", "order": order, "label": ui.cmds.label(id)});
            if ids.len() > 1 || s.media.bin == 0 {
                let all: Vec<Id> = if ids.len() > 1 { ids } else { s.f.p.media.values().filter(|m| m.bin == 0).map(|m| m.id).collect() };
                a["media"] = json!(all.iter().map(|i| format!("media:{i}")).collect::<Vec<_>>());
            } else {
                a["bin"] = json!(format!("bin:{}", s.media.bin));
            }
            s.run(ui, "timeline_build", a);
        }
        "timeline.handles" => {
            if let Some(o) = s.run(ui, "timeline_build", json!({"op": "handles", "handles": "24f", "label": ui.cmds.label(id)})) {
                if let Some(n) = o.json["notes"].as_array().filter(|n| !n.is_empty()) {
                    ui.set_hint(&trf("day.short_handles", &[("n", &n.len().to_string())]));
                }
            }
        }
        "clip.fitFill" => {
            call(s, ui, "speed", json!({"op": "fit", "clips": addrs(&pics)}), &pics);
        }
        "place.replaceSync" => {
            if let Some(c) = pics.iter().find(|c| c.contains(s.f.t)).or(pics.first()).cloned() {
                let at = s.app.engine.source.position();
                let a = json!({"op": "clip", "clip": format!("clip:{}", c.id), "source": format!("media:{}", s.source.media), "align": "playhead", "at": s.f.t.secs().to_string(), "source_at": at.secs()});
                call(s, ui, "replace", a, &[c]);
            } else {
                ui.set_hint(tr("cut.no_replace").text);
            }
        }
        "photo.print" | "photo.collage" | "photo.tiles" | "photo.gallery" | "photo.document" | "photo.cutout" => {
            if s.page != crate::session::Page::Photo {
                super::view::go_page(s, ui, crate::session::Page::Photo)
            }
            match id {
                "photo.print" => crate::photo_print::ask(ui),
                "photo.tiles" => crate::photo_collage::ask_folder(ui, "tiles"),
                "photo.gallery" => crate::photo_collage::ask_folder(ui, "gallery"),
                "photo.cutout" => crate::photo_collage::ask_folder(ui, "cutout"),
                "photo.document" => crate::photo_document::ask(ui),
                _ => crate::photo_collage::ask(ui),
            }
        }
        "photo.auto" => {
            let Some(q) = s.seq().filter(|q| q.album).map(|q| q.id) else { return true };
            begin(s, ui, &json!(format!("timeline:{q}")))
        }
        "photo.camera" => {
            let (v, name) = (crate::photo_grid::meant(s), ui.cmds.label(id).to_string());
            crate::photo_menu::reset(s, ui, &v, &name)
        }
        "photo.group" => {
            let Some(q) = s.seq().filter(|q| q.album).map(|q| q.id) else { return true };
            let name = ui.cmds.label(id).to_string();
            super::grade::background(s, ui, &name, "group", "photo", json!({"op": "group", "album": format!("timeline:{q}"), "label": name}), |o| {
                let g = o["groups"].as_array()?;
                let n: usize = g.iter().filter_map(|g| g["photos"].as_array()).map(Vec::len).sum();
                Some(if g.is_empty() { tr("day.none_grouped").text.to_string() } else { trf("day.grouped", &[("n", &n.to_string()), ("g", &g.len().to_string())]) })
            });
        }
        _ if crate::photo_moved::ALL.contains(&id) => crate::photo_moved::run(s, ui, id),
        crate::photo_follow::ID => crate::photo_follow::run(s, ui),
        crate::photo_tether::ID => crate::photo_tether::run(s, ui),
        _ if id.starts_with("photo.merge") || id == "photo.negative" || crate::photo_merge::OF_ONE.iter().any(|o| o.0 == id) => crate::photo_merge::run(s, ui, id),
        "photo.film" => crate::assemble::of_photos(s, ui),
        "still.markers" | "photo.export" => {
            let Some(q) = s.seq().map(|q| q.id) else { return true };
            let album = id == "photo.export";
            if album && !crate::photo_out::begin(ui) {
                return true;
            }
            let name = tr(if album { "day.photos_to" } else { "day.stills_to" }).to_string();
            let t = ui.plat.open_panel(OpenPanel { title: name.clone(), prompt: name, extensions: vec![], directories: true, files: false, multiple: false, dir: None, choice: None });
            ui.state::<Folder>(pn_ui::prelude::Id::new("everyday.folder")).0 = Some((t, q, album));
            ui.repaint_after(0.1);
        }
        _ if id.starts_with("crop.r") && s.page == crate::session::Page::Photo => {
            let shape = match id {
                "crop.r239" => "2.39:1",
                "crop.r185" => "1.85:1",
                "crop.r43" => "4:3",
                "crop.r11" => "1:1",
                _ => "9:16",
            };
            let v = if id == "crop.reset" { json!({"crop": [0, 0, 1, 1]}) } else { json!({"aspect": shape}) };
            let name = ui.cmds.label(id);
            crate::photo_crop::set(s, ui, v, &name)
        }
        "crop.reset" => {
            call(s, ui, "crop", json!({"op": "reset", "clips": addrs(&pics)}), &pics);
        }
        "crop.stays" => {
            let on = !ui.cmds.is_on(id);
            call(s, ui, "crop", json!({"op": "set", "clips": addrs(&pics), "stays": on}), &pics);
        }
        "pan.rects" => s.toggles.pan = !s.toggles.pan,
        "pan.swap" | "pan.clear" => {
            call(s, ui, "pan_zoom", json!({"op": id.trim_start_matches("pan."), "clips": addrs(&pics)}), &pics);
        }
        "flag.clear" => {
            let (clips, media) = flagged(s);
            flag(s, ui, id, json!({"op": "clear"}), &clips, &media);
        }
        _ if id.starts_with("flag.") => {
            let c = id.trim_start_matches("flag.");
            let (clips, media) = flagged(s);
            let op = if common_flags(s).contains(&color_of(id)) { "remove" } else { "add" };
            flag(s, ui, id, json!({"op": op, "colors": [c]}), &clips, &media);
        }
        _ if id.starts_with("crop.") => {
            let ratio = match id {
                "crop.r239" => "2.39",
                "crop.r185" => "1.85",
                "crop.r43" => "4:3",
                "crop.r11" => "1:1",
                _ => "9:16",
            };
            call(s, ui, "crop", json!({"op": "aspect", "clips": addrs(&pics), "ratio": ratio}), &pics);
        }
        "pan.linear" | "pan.easeIn" | "pan.easeOut" | "pan.easeBoth" => {
            let ease = match id {
                "pan.linear" => "linear",
                "pan.easeIn" => "ease_in",
                "pan.easeOut" => "ease_out",
                _ => "ease_both",
            };
            // the move of each stays, only how it goes from part to part changes
            let Some(q) = s.seq().cloned() else { return true };
            let part = |p: [f64; 4]| json!({"x": p[0], "y": p[1], "w": p[2], "h": p[3]});
            let ops: Vec<Value> = pics
                .iter()
                .filter(|c| c.video.animated("zoom") || c.video.animated("position"))
                .map(|c| {
                    let [a, b] = pn_commands::pan_parts(&q, c);
                    json!({"tool": "pan_zoom", "args": {"op": "set", "clips": [format!("clip:{}", c.id)], "start": part(a), "end": part(b), "ease": ease, "lock": false}})
                })
                .collect();
            let l = super::cut::label(ui, id, &pics);
            s.run(ui, "batch", json!({"ops": ops, "label": l}));
        }
        _ if id.starts_with("pip.") => {
            let anchor = match id {
                "pip.topLeft" => "top_left",
                "pip.topRight" => "top_right",
                "pip.bottomLeft" => "bottom_left",
                _ => "bottom_right",
            };
            let mut v = json!({"anchor": anchor});
            if id == "pip.round" {
                // (a face beside what is shown)
                v = json!({"anchor": "bottom_right", "shape": "ellipse", "ratio": 1, "width": 18, "border": 6, "shadow": true})
            }
            call(s, ui, "fx", json!({"op": "pip", "clips": addrs(&pics), "values": v}), &pics);
        }
        _ if id.starts_with("collage.") => {
            let n = pics.len();
            let layout = match id {
                "collage.row" => format!("{n}x1"),
                "collage.column" => format!("1x{n}"),
                _ => "auto".into(),
            };
            call(s, ui, "fx", json!({"op": "collage", "clips": addrs(&pics), "values": {"layout": layout}}), &pics);
        }
        _ if id.starts_with("pan.") => {
            let preset = match id {
                "pan.pushLeft" => "push_in_left",
                "pan.pushRight" => "push_in_right",
                "pan.in" => "zoom_in",
                "pan.out" => "zoom_out",
                "pan.left" => "pan_left",
                "pan.right" => "pan_right",
                "pan.up" => "pan_up",
                _ => "pan_down",
            };
            call(s, ui, "pan_zoom", json!({"op": "set", "clips": addrs(&pics), "preset": preset}), &pics);
        }
        _ if id.starts_with("ramp.") => {
            let preset = id.trim_start_matches("ramp.");
            if let (Some(c), true) = (pics.iter().find(|c| c.has_source()).cloned(), RAMPS.contains(&preset)) {
                call(s, ui, "speed", json!({"op": "ramp", "clip": format!("clip:{}", c.id), "preset": preset}), &[c]);
            }
        }
        _ => {
            let v = sounds(s);
            if id == "sound.frames" {
                if call(s, ui, "nudge", json!({"op": "frames", "clips": addrs(&v)}), &v).is_some_and(|o| o["changed"].as_array().is_some_and(Vec::is_empty)) {
                    ui.set_hint(tr("day.on_frames").text);
                }
                ui.repaint();
                return true;
            }
            let by = if id.ends_with("Back") { "-0.1f" } else { "0.1f" };
            let how = ["slip", "head", "tail"].into_iter().find(|h| id["sound.".len()..].starts_with(h)).unwrap_or("move");
            if let Some(o) = call(s, ui, "nudge", json!({"op": "sound", "clips": addrs(&v), "by": by, "how": how, "merge": true}), &v) {
                if let Some(ms) = o["sync_changed"].as_array().and_then(|l| l.last()).and_then(|x| x["sound_late_ms"].as_f64()) {
                    let t = pn_ui::num!("{:.1}", ms.abs());
                    ui.set_hint(&trf(if ms < 0.0 { "day.sync_early" } else { "day.sync" }, &[("ms", &t)]));
                } else if let Some(x) = o["stopped_by"].as_str() {
                    ui.set_hint(x);
                }
            }
        }
    }
    ui.repaint();
    true
}
fn flag(s: &mut Session, ui: &mut Ui, id: &str, mut a: Value, clips: &[Id], media: &[Id]) {
    if clips.is_empty() && media.is_empty() {
        ui.set_hint(tr("day.mixed_flags").text);
        return;
    }
    let name = match (clips, media) {
        ([c], _) => s.name(&Obj::Clip(*c)),
        (_, [m]) => s.name(&Obj::Media(*m)),
        _ => (clips.len() + media.len()).to_string(),
    };
    a["label"] = json!(format!("{} · {name}", ui.cmds.label(id)));
    if clips.is_empty() {
        a["ids"] = json!(media.iter().map(|m| format!("media:{m}")).collect::<Vec<_>>());
    } else {
        a["clips"] = json!(clips.iter().map(|c| format!("clip:{c}")).collect::<Vec<_>>());
    }
    s.run(ui, "flag", a);
}
