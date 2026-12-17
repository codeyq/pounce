//! Commands that assemble, judge and cover: the palette's way to what the panels Assemble and Inspector show.
use super::acts;
use crate::session::Session;
use crate::tasks::TaskState;
use pn_commands::Ctx;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("story.no_timeline", "No timeline is open", "没有打开的时间线"),
    ("story.no_clips", "Select clips with camera footage first", "先选中带拍摄画面的片段"),
    ("story.variants", "{n} versions follow the master as it is now", "{n} 个版本已与母版同步"),
    ("story.no_variants", "Nothing follows this timeline", "没有版本跟随这条时间线"),
    ("story.bins", "{n} smart bins", "{n} 个智能素材箱"),
    ("story.variant", "Version made", "已生成版本"),
    ("story.shorts", "{n} short films are among the timelines, the best first", "切出 {n} 条短视频，在时间线列表里"),
    ("talk.done", "Finished. One undo takes all of it back", "口播成片做好了，撤销一步即可全部还原"),
    ("punch.done", "{n} shots came closer", "{n} 个镜头已推近"),
    ("punch.none", "Nothing came closer: the shots of one recording come closer in turn", "没有可推近的镜头：同一段素材连续的镜头才会隔段推近"),
    ("sound.accented", "{n} sounds added", "已加 {n} 个音效"),
    ("sound.quiet", "No transition or title that moves lacks a sound", "没有需要加音效的转场或标题"),
    ("music.done", "{name} is under the film. Choose it again for another piece", "已配上{name}，再选一次换一首"),
    ("cover.marked", "{n} good covers are marked", "已标出 {n} 个适合做封面的画面"),
    ("dolly.done", "Dolly zoom made", "希区柯克变焦做好了"),
    ("cutout.done", "Cut out. What lies below is seen around it", "已抠出，周围露出下面的画面"),
    ("privacy.nobody", "No faces and no number plates were found", "没有找到人脸或车牌"),
    ("privacy.covered", "{n} faces and plates are covered. Look at the photos before you share them", "已打码 {n} 处，分享前请看一遍照片"),
    ("privacy.away", "Not looked at, as it cannot be read: {names}", "无法读取，未查看：{names}"),
    ("privacy.still", "Still seen: {names}", "仍可见：{names}"),
    ("privacy.no_face", "Somebody, and no face was found: {names}", "有人，但未找到面部：{names}"),
    ("privacy.small", "Faces below {n} % of the height may be missed", "小于画面高度 {n}% 的人脸可能漏检"),
    ("sticker.done", "Made a sticker. Edge and shadow are in the Inspector", "贴纸做好了，白边和投影在检查器里调"),
    ("depth.none", "Select photos on the timeline first", "先在时间线上选中照片"),
    ("depth.done", "The photos have depth. Both layers can be changed", "照片有了立体感，两层都可以再调"),
    ("behind.word", "TITLE", "标题"),
    ("behind.made", "The words are behind. Change them", "文字已放到后面，改一下内容"),
    ("screen.done", "The picture comes closer where something happens", "已加上推近，画面会跟着操作走"),
    ("chapters.none", "The film has no chapters yet: name markers, then add the bar again", "影片还没有章节：给标记起名后再加一次"),
    ("spectrum.done", "The spectrum lies over the picture. Style and colours are in the Inspector.", "频谱已加到画面上，样式和颜色在检查器里调。"),
    ("live.done", "The photo is saved, its movie is being rendered. Send both files to the iPhone together", "照片已存好，视频正在渲染。两个文件要一起传到 iPhone"),
    ("beat.done", "{n} clips go with the music", "{n} 个片段已跟着音乐变速"),
    ("pulse.done", "{n} clips move on the beats of the music", "{n} 个片段已在音乐拍点上加了特效"),
    ("intro.none", "Put the playhead on a picture of somebody first", "先把播放头停在人物的画面上"),
    ("intro.name", "Name", "名字"),
    ("intro.what", "What they do", "一句话介绍"),
    ("intro.made", "Introduction made. Change the words", "定格介绍做好了，改一下文字"),
    ("flight.none", "Select a recording of a drone first", "先选中无人机拍的片段"),
    ("flight.height", "Height", "高度"),
    ("flight.speed", "Speed", "速度"),
    ("flight.distance", "Distance", "距离"),
    ("before.word", "Before", "原片"),
    ("after.word", "After", "调色后"),
    ("cover.words", "Title", "标题"),
    ("cover.name", "{film} cover", "{film} 封面"),
    ("cover.made", "Cover made. Change the words, then choose Save frame", "封面已生成。改好文字后选“存储当前帧”"),
];
#[derive(Default)]
struct State {
    said: std::sync::Arc<parking_lot::Mutex<Vec<(ToastKind, String)>>>,
    /// A clip that was made, and what was chosen when it was begun: it is chosen as soon as it is there, unless something else is by then.
    made: std::sync::Arc<parking_lot::Mutex<Option<(pn_base::Id, Vec<crate::objects::Obj>)>>>,
    /// A photo that moves: where it goes is being said, and what it is of.
    live: Option<(Ticket<Option<std::path::PathBuf>>, serde_json::Value)>,
}
fn state_id() -> Id {
    Id::new("story.work")
}
pub fn update(s: &mut Session, ui: &mut Ui) {
    let said: Vec<(ToastKind, String)> = std::mem::take(&mut *ui.state::<State>(state_id()).said.lock());
    for (k, t) in said {
        s.renew();
        s.toast(ui, Toast::new(k, t));
        ui.repaint();
    }
    if let Some((t, mut a)) = ui.state::<State>(state_id()).live.take() {
        match t.poll() {
            Some(None) => {}
            Some(Some(to)) => {
                // (the panel asked whether the photo is replaced; its movie goes with it)
                a["overwrite"] = json!(to.is_file());
                a["path"] = json!(to);
                let (label, done) = (ui.cmds.label("frame.live").trim_end_matches('…').to_string(), tr("live.done").text);
                spawn(s, ui, label, "camera", move |call| {
                    call("render", a)?;
                    Ok((ToastKind::Ok, done.into()))
                });
            }
            None => {
                ui.state::<State>(state_id()).live = Some((t, a));
                ui.repaint_after(0.1)
            }
        }
    }
    // (it waits until its timeline is the one that is shown)
    let made = ui.state::<State>(state_id()).made.clone();
    let made = made.lock().take_if(|c| s.f.seq.as_ref().is_some_and(|q| q.clip(c.0).is_some()));
    if let Some((c, was)) = made {
        s.when_free(ui, move |s, _| {
            let same = s.sel.is_empty() || s.sel.to_vec() == was || s.clip_follows();
            if same && s.clip_ref(c).is_some() {
                s.click(crate::objects::Obj::Clip(c), None);
                s.hold();
            }
        })
    }
    let timeline = if s.seq().is_some() { Ok(()) } else { Err(tr("story.no_timeline").text) };
    for c in ["frame.live", "variant.vertical", "variant.square", "variant.shorts", "variant.update", "assemble.judge", "cover.mark", "cover.best", "cover.here", "cover.upright", "accents.add", "spectrum.add", "chapter.bar", "punch.in", "talk.finish", "music.lofi", "music.piano", "music.upbeat", "music.travel", "music.cinematic", "music.ambient", "music.tech"] {
        ui.cmds.enable(c, timeline);
    }
    let clips = s.target_clips().into_iter().any(|c| s.is_video(c.id) && c.kind == pn_model::ClipKind::Media);
    for c in ["clip.privacy", "grade.beforeAfter", "beat.ramp", "beat.pulse", "beat.shake", "clip.dolly", "clip.screen", "clip.cutOut", "clip.sticker"] {
        ui.cmds.enable(c, if clips { Ok(()) } else { Err(tr("story.no_clips").text) });
    }
    ui.cmds.enable("clip.textBehind", if shown(s).is_some() { Ok(()) } else { Err(tr("intro.none").text) });
    let photos = s.target_clips().into_iter().any(|c| s.is_video(c.id) && still(s, &c));
    ui.cmds.enable("clip.depth", if photos { Ok(()) } else { Err(tr("depth.none").text) });
    ui.cmds.enable("clip.introduce", if shown(s).is_some() { Ok(()) } else { Err(tr("intro.none").text) });
    let flown = s.target_clips().into_iter().any(|c| s.is_video(c.id) && flew(s, &c));
    ui.cmds.enable("clip.flight", if flown { Ok(()) } else { Err(tr("flight.none").text) });
}
/// The chosen recording that is seen at the playhead.
fn shown(s: &Session) -> Option<pn_model::ClipRef> {
    s.target_clips().into_iter().find(|c| s.is_video(c.id) && c.kind == pn_model::ClipKind::Media && c.contains(s.f.t))
}
/// It is a photo.
pub fn still(s: &Session, c: &pn_model::Clip) -> bool {
    c.kind == pn_model::ClipKind::Media && s.f.p.media.get(&c.media).is_some_and(|m| m.info.is_still())
}
/// A drone recorded it: one that knows where it was.
pub fn flew(s: &Session, c: &pn_model::Clip) -> bool {
    let of = |k: &str, m: &pn_model::MediaItem| m.info.meta.get(k).cloned().unwrap_or_default();
    c.kind == pn_model::ClipKind::Media && s.f.p.media.get(&c.media).is_some_and(|m| !of("gps", m).is_empty() && (of("camera.make", m) + &of("camera", m)).contains("DJI"))
}
/// Runs commands in the background and says what came of them.
fn spawn(s: &mut Session, ui: &mut Ui, name: String, icon: &'static str, f: impl FnOnce(&dyn Fn(&str, serde_json::Value) -> pn_base::Result<serde_json::Value>) -> pn_base::Result<(ToastKind, String)> + Send + 'static) {
    if s.tasks.list().iter().any(|t| t.name() == name && t.state() == TaskState::Running) {
        return;
    }
    let (app, here, said) = (s.app.clone(), s.app.here(), ui.state::<State>(state_id()).said.clone());
    s.tasks.spawn(name, icon, ui.waker(), move |t| {
        let c = Ctx { actor: "person", progress: &|p, n| t.progress(p as f32, n), cancelled: &|| t.cancelled() };
        match f(&|tool, a| Ok(app.for_project(&here, || app.call(&c, tool, a))?.json)) {
            Ok(x) => said.lock().push(x),
            Err(_) if t.cancelled() => {}
            Err(e) => said.lock().push((ToastKind::Error, format!("{e:#}"))),
        }
        Ok(())
    });
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    let shape = match id {
        "variant.vertical" => Some("9:16"),
        "variant.square" => Some("1:1"),
        _ => None,
    };
    let music = id.strip_prefix("music.").and_then(pn_audio::score::style);
    if music.is_none() && !matches!(id, "photo.privacy" | "variant.shorts" | "clip.cutOut" | "clip.sticker" | "clip.textBehind" | "clip.depth" | "clip.dolly" | "clip.screen" | "frame.live" | "beat.ramp" | "beat.pulse" | "beat.shake" | "clip.flight" | "clip.introduce" | "grade.beforeAfter" | "talk.finish" | "cover.mark" | "punch.in" | "accents.add" | "spectrum.add" | "chapter.bar" | "cover.best" | "cover.here" | "cover.upright" | "variant.vertical" | "variant.square" | "variant.update" | "assemble.judge" | "media.autoBins" | "clip.privacy") {
        return false;
    }
    if !acts(phase) {
        return true;
    }
    let label = ui.cmds.label(id).to_string();
    if let Some(st) = music {
        let done = trf("music.done", &[("name", &label)]);
        spawn(s, ui, label.clone(), "music", move |call| {
            call("sound_library", json!({"op": "compose", "style": st.id, "label": label}))?;
            Ok((ToastKind::Ok, done))
        });
        return true;
    }
    match id {
        "variant.shorts" => {
            let Some(q) = s.seq().cloned() else { return true };
            // (what was transcribed is not listened to again: it may have been corrected)
            let known = q.audio.iter().flat_map(|t| &t.clips).any(|c| s.f.p.media.get(&c.media).is_some_and(|m| !m.transcripts.is_empty()));
            let of = format!("timeline:{}", q.id);
            let mut voice: Vec<String> = q.audio.iter().find(|t| !t.clips.is_empty()).into_iter().flat_map(|t| &t.clips).filter(|c| c.media != 0).map(|c| format!("media:{}", c.media)).collect();
            voice.sort();
            voice.dedup();
            spawn(s, ui, label.clone(), "cut", move |call| {
                if !known && !voice.is_empty() {
                    call("transcribe", json!({"op": "create", "ids": voice}))?;
                }
                let n = call("variant", json!({"op": "shorts", "timeline": of, "label": label}))?["shorts"].as_array().map_or(0, Vec::len);
                Ok((ToastKind::Ok, trf("story.shorts", &[("n", &n.to_string())])))
            });
        }
        "variant.update" => spawn(s, ui, label.clone(), "duplicate", move |call| {
            let o = call("variant", json!({"op": "update", "label": label}))?;
            let n = o["updated"].as_array().map_or(0, Vec::len);
            Ok((ToastKind::Ok, trf("story.variants", &[("n", &n.to_string())])))
        }),
        "media.autoBins" => spawn(s, ui, label.clone(), "smart_bin", move |call| {
            call("assemble", json!({"op": "shots"}))?;
            let o = call("media_set", json!({"op": "bin_auto", "label": label}))?;
            let n = o["bins"].as_array().map_or(0, Vec::len);
            Ok((ToastKind::Ok, trf("story.bins", &[("n", &n.to_string())])))
        }),
        "grade.beforeAfter" => {
            let clips: Vec<String> = s.target_clips().into_iter().filter(|c| s.is_video(c.id)).map(|c| format!("clip:{}", c.id)).collect();
            s.run(ui, "grade", json!({"op": "before_after", "clips": clips, "words": [tr("before.word").text, tr("after.word").text], "label": label}));
        }
        "clip.dolly" | "clip.screen" => {
            let clips: Vec<String> = s.target_clips().into_iter().filter(|c| s.is_video(c.id) && c.kind == pn_model::ClipKind::Media).map(|c| format!("clip:{}", c.id)).collect();
            let (op, done) = if id == "clip.dolly" { ("dolly", tr("dolly.done").text) } else { ("screen", tr("screen.done").text) };
            spawn(s, ui, label.clone(), "zoom", move |call| {
                call("stabilize", json!({"op": op, "clips": clips, "label": label}))?;
                Ok((ToastKind::Ok, done.into()))
            });
        }
        "frame.live" => {
            let Some(q) = s.seq().cloned() else { return true };
            let t = ui.plat.save_panel(SavePanel { title: label.trim_end_matches('…').into(), name: format!("{}.jpg", q.name.replace(['/', ':'], "-")), extensions: vec!["jpg".into()], ..Default::default() });
            let a = json!({"op": "live", "at": format!("{}f", q.rate.to_frame(s.f.t)), "timeline": format!("timeline:{}", q.id)});
            ui.state::<State>(state_id()).live = Some((t, a));
            ui.repaint_after(0.1)
        }
        "beat.pulse" | "beat.shake" => {
            let clips: Vec<String> = s.target_clips().into_iter().filter(|c| s.is_video(c.id) && c.has_source()).map(|c| format!("clip:{}", c.id)).collect();
            let kind = if id == "beat.shake" { "shake" } else { "zoom" };
            spawn(s, ui, label.clone(), "music", move |call| {
                let n = call("pan_zoom", json!({"op": "beats", "clips": clips, "kind": kind, "label": label}))?["clips"].as_array().map_or(0, Vec::len);
                Ok((ToastKind::Ok, trf("pulse.done", &[("n", &n.to_string())])))
            });
        }
        "beat.ramp" => {
            let clips: Vec<String> = s.target_clips().into_iter().filter(|c| s.is_video(c.id) && c.has_source()).map(|c| format!("clip:{}", c.id)).collect();
            spawn(s, ui, label.clone(), "music", move |call| {
                let n = call("speed", json!({"op": "beats", "clips": clips, "label": label}))?["clips"].as_array().map_or(0, Vec::len);
                Ok((ToastKind::Ok, trf("beat.done", &[("n", &n.to_string())])))
            });
        }
        "clip.cutOut" | "clip.sticker" => {
            let Some(q) = s.seq().cloned() else { return true };
            let clips: Vec<String> = s.target_clips().into_iter().filter(|c| s.is_video(c.id) && c.kind == pn_model::ClipKind::Media).map(|c| format!("clip:{}", c.id)).collect();
            let (of, done) = (format!("timeline:{}", q.id), tr(if id == "clip.cutOut" { "cutout.done" } else { "sticker.done" }).text);
            let edge = if id == "clip.sticker" { 12 } else { 0 };
            spawn(s, ui, label.clone(), "matte", move |call| {
                for c in clips {
                    call("mask", json!({"op": "cut_out", "clip": c, "edge": edge, "timeline": of, "label": label}))?;
                }
                Ok((ToastKind::Ok, done.into()))
            });
        }
        "clip.depth" => {
            let Some(q) = s.seq().cloned() else { return true };
            let clips: Vec<String> = s.target_clips().into_iter().filter(|c| s.is_video(c.id) && still(s, c)).map(|c| format!("clip:{}", c.id)).collect();
            let a = json!({"op": "depth", "clips": clips, "label": label, "timeline": format!("timeline:{}", q.id)});
            let done = tr("depth.done").text;
            spawn(s, ui, label, "image", move |call| {
                call("pan_zoom", a)?;
                Ok((ToastKind::Ok, done.into()))
            });
        }
        "clip.textBehind" => {
            let (Some(q), Some(c)) = (s.seq().cloned(), shown(s)) else { return true };
            let mut a = json!({"op": "behind", "clip": format!("clip:{}", c.id), "text": tr("behind.word").text, "label": label, "timeline": format!("timeline:{}", q.id)});
            if c.dur.secs() > 10.0 {
                a["at"] = json!(format!("{}f", q.rate.to_frame(s.f.t)))
            }
            let (made, was, done) = (ui.state::<State>(state_id()).made.clone(), s.sel.to_vec(), tr("behind.made").text);
            spawn(s, ui, label, "title", move |call| {
                let o = call("title", a)?;
                *made.lock() = o["title"].as_str().and_then(|c| c.strip_prefix("clip:")?.parse().ok()).map(|c| (c, was));
                Ok((ToastKind::Ok, done.into()))
            });
        }
        "clip.introduce" => {
            let (Some(q), Some(c)) = (s.seq().cloned(), shown(s)) else { return true };
            let text = format!("{}\n{}", tr("intro.name").text, tr("intro.what").text);
            let a = json!({"op": "introduce", "clip": format!("clip:{}", c.id), "at": format!("{}f", q.rate.to_frame(s.f.t)), "text": text, "label": label, "timeline": format!("timeline:{}", q.id)});
            let (made, was, done) = (ui.state::<State>(state_id()).made.clone(), s.sel.to_vec(), tr("intro.made").text);
            spawn(s, ui, label, "freeze_frame", move |call| {
                let o = call("title", a)?;
                *made.lock() = o["title"].as_str().and_then(|c| c.strip_prefix("clip:")?.parse().ok()).map(|c| (c, was));
                Ok((ToastKind::Ok, done.into()))
            });
        }
        "clip.flight" => {
            let clips: Vec<String> = s.target_clips().into_iter().filter(|c| s.is_video(c.id) && flew(s, c)).map(|c| format!("clip:{}", c.id)).collect();
            let words = ["flight.height", "flight.speed", "flight.distance"].map(|k| tr(k).text);
            s.run(ui, "generator", json!({"op": "flight", "clips": clips, "words": words, "label": label}));
        }
        "talk.finish" => {
            let Some(q) = s.seq().cloned() else { return true };
            // (what was transcribed is not listened to again: it may have been corrected)
            let said = |c: &pn_model::ClipRef| s.f.p.media.get(&c.media).is_none_or(|m| !m.transcripts.is_empty());
            let heard = q.audio.first().is_some_and(|t| t.clips.iter().all(said));
            let a = json!({"op": "run", "id": "talking_head", "params": {"listen": !heard}, "label": label});
            spawn(s, ui, label, "film", move |call| {
                call("recipe", a)?;
                Ok((ToastKind::Ok, tr("talk.done").text.into()))
            });
        }
        "cover.mark" => {
            // (what a cover is called in the name of one)
            let name = trf("cover.name", &[("film", "")]).trim().to_string();
            spawn(s, ui, label.clone(), "marker", move |call| {
                let n = call("cover", json!({"op": "find", "mark": true, "name": name, "label": label}))?["moments"].as_array().map_or(0, Vec::len);
                Ok((ToastKind::Ok, trf("cover.marked", &[("n", &n.to_string())])))
            });
        }
        "punch.in" => {
            let clips: Vec<String> = s.target_clips().into_iter().filter(|c| s.is_video(c.id)).map(|c| format!("clip:{}", c.id)).collect();
            let mut a = json!({"op": "punch", "label": label});
            // (one clip is where one is, several are those that are meant)
            if clips.len() > 1 {
                a["clips"] = json!(clips)
            }
            spawn(s, ui, label, "crop", move |call| {
                let n = call("pan_zoom", a)?["closer"].as_array().map_or(0, Vec::len);
                Ok(if n > 0 { (ToastKind::Ok, trf("punch.done", &[("n", &n.to_string())])) } else { (ToastKind::Info, tr("punch.none").text.into()) })
            });
        }
        "chapter.bar" => {
            let o = s.run(ui, "generator", json!({"op": "chapters", "label": label}));
            if o.is_some_and(|o| o.json["chapters"] == 0) {
                s.toast(ui, Toast::new(ToastKind::Info, tr("chapters.none").text))
            }
        }
        "spectrum.add" => {
            let chosen = s.target_clips();
            // one that is there hears again; else whose sound is chosen, else that of the film
            let old = chosen.iter().find(|c| c.generator == pn_model::spectrum::ID).map(|c| format!("clip:{}", c.id));
            let heard = |c: &&pn_model::ClipRef| s.seq().is_some_and(|q| q.audio.iter().any(|t| t.clips.iter().any(|x| x.id == c.id || c.link != 0 && x.link == c.link)));
            let of = chosen.iter().find(heard).map(|c| format!("clip:{}", c.id));
            let mut a = json!({"op": "spectrum", "label": label});
            match (old, of) {
                (Some(c), _) => a["clip"] = json!(c),
                (None, Some(c)) => a["target"] = json!(c),
                _ => {}
            }
            let done = tr("spectrum.done").text;
            spawn(s, ui, label, "waveform", move |call| {
                call("generator", a)?;
                Ok((ToastKind::Ok, done.into()))
            });
        }
        "accents.add" => spawn(s, ui, label.clone(), "music", move |call| {
            let n = call("sound_library", json!({"op": "accent", "label": label}))?["placed"].as_array().map_or(0, Vec::len);
            Ok(if n > 0 { (ToastKind::Ok, trf("sound.accented", &[("n", &n.to_string())])) } else { (ToastKind::Info, tr("sound.quiet").text.into()) })
        }),
        "cover.best" | "cover.here" | "cover.upright" => {
            let Some(q) = s.seq().cloned() else { return true };
            let mut a = json!({"op": "make", "text": tr("cover.words").text, "name": trf("cover.name", &[("film", &q.name)]), "open": true, "label": label, "timeline": format!("timeline:{}", q.id)});
            match id {
                "cover.here" => a["at"] = json!(format!("{}f", q.rate.to_frame(s.f.t))),
                "cover.upright" => {
                    a["shape"] = json!("3:4");
                    a["name"] = json!(format!("{} 3:4", trf("cover.name", &[("film", &q.name)])));
                }
                _ => {}
            }
            let (made, was) = (ui.state::<State>(state_id()).made.clone(), s.sel.to_vec());
            spawn(s, ui, label, "still_grab", move |call| {
                let o = call("cover", a)?;
                *made.lock() = o["covers"][0]["titles"][0].as_str().and_then(|c| c.strip_prefix("clip:")?.parse().ok()).map(|c| (c, was));
                Ok((ToastKind::Ok, tr("cover.made").text.into()))
            });
        }
        // found, shown and decided upon in the panel: nothing is covered that nobody looked at
        "photo.privacy" => {
            let Some(q) = s.seq().cloned() else { return true };
            // (a photo by its own name, or that of its file)
            let photo: Vec<(String, String)> = crate::photo_grid::meant(s).iter().map(|c| (format!("clip:{}", c.id), if c.name.is_empty() { s.f.p.media.get(&c.media).map_or(String::new(), |m| m.name.clone()) } else { c.name.clone() })).collect();
            let clips: Vec<String> = photo.iter().map(|p| p.0.clone()).collect();
            let of = format!("timeline:{}", q.id);
            spawn(s, ui, label.clone(), "blur", move |call| {
                let o = call("privacy", json!({"op": "find", "clips": clips, "kinds": ["faces", "plates"], "images": false, "timeline": of}))?;
                let n = o["covers"].as_array().map_or(0, Vec::len);
                let of_clip = |x: &serde_json::Value| photo.iter().find(|p| x["clip"] == p.0.as_str()).map(|p| p.1.clone());
                // photos by name, each once, and no more than a message holds
                let named = |v: Vec<String>| -> Option<String> {
                    const MOST: usize = 6;
                    let mut l: Vec<String> = vec![];
                    v.into_iter().for_each(|n| if !l.contains(&n) { l.push(n) });
                    let more = l.len().saturating_sub(MOST);
                    l.truncate(MOST);
                    (!l.is_empty()).then(|| l.join(", ") + &if more > 0 { format!(" {}", trf("assemble.more_lines", &[("n", &more.to_string())])) } else { String::new() })
                };
                let names = |o: &serde_json::Value, keys: &[&str]| named(keys.iter().flat_map(|k| o[*k].as_array().into_iter().flatten()).filter_map(of_clip).collect());
                let mut said = vec![if n == 0 { tr("privacy.nobody").text.to_string() } else { trf("privacy.covered", &[("n", &n.to_string())]) }];
                // the finished photos are looked at as films are
                let still = if n > 0 {
                    call("privacy", json!({"op": "apply", "review": o["review"], "timeline": of, "label": label}))?;
                    let c = call("privacy", json!({"op": "check", "clips": clips, "kinds": ["faces", "plates"], "images": false, "timeline": of}))?;
                    names(&c, &["visible", "faces", "plates"])
                } else {
                    None
                };
                let say = |key: &'static str, v: Option<String>| v.map(|n| trf(key, &[("names", &n)]));
                let open: Vec<String> = [say("privacy.still", still), say("privacy.no_face", names(&o, &["no_face_found"])), say("privacy.away", names(&o, &["not_looked_at"]))].into_iter().flatten().collect();
                let warn = !open.is_empty();
                said.extend(open);
                said.extend(o["faces_from"]["share_of_the_height"].as_f64().map(|x| trf("privacy.small", &[("n", &format!("{:.0}", x * 100.0))])));
                Ok((if warn { ToastKind::Warn } else if n == 0 { ToastKind::Info } else { ToastKind::Ok }, said.join(" · ")))
            });
        }
        "clip.privacy" => {
            s.win.assemble = Some("faces");
            crate::layout::show(ui, s.page, crate::layout::PanelId::Assemble);
        }
        "assemble.judge" => {
            s.win.assemble = Some("judge");
            crate::layout::show(ui, s.page, crate::layout::PanelId::Assemble);
        }
        _ => {
            let shape = shape.unwrap_or("9:16");
            spawn(s, ui, label.clone(), "duplicate", move |call| {
                call("variant", json!({"op": "create", "shape": shape, "label": label}))?;
                Ok((ToastKind::Ok, tr("story.variant").text.into()))
            });
        }
    }
    true
}
