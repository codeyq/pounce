//! Commands about what is said: listening, telling speakers apart, fillers, pauses, captions. Listening runs in the background; the state of the
//! permission and of the languages is looked up on another thread and shown in the Transcript panel; what needs them asks for them (`crate::permit`).
use super::acts;
use crate::browser::ShowTab;
use crate::objects::*;
use crate::session::Session;
use crate::tasks::{Task, TaskState};
use parking_lot::Mutex;
use pn_base::*;
use pn_commands::Ctx;
use pn_model::*;
use pn_ui::i18n::{Entry, Lang, lang, trf};
use pn_ui::prelude::{CmdPhase, Toast, ToastKind, Ui, tr};
use serde_json::{Value, json};
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("speech.no_sound", "Nothing with sound is selected", "没有选中带声音的素材"),
    ("speech.offline", "The media is offline", "媒体离线"),
    ("speech.busy", "Being transcribed", "正在转写"),
    ("speech.no_transcript", "There is no transcript yet", "还没有转写文本"),
    ("speech.not_linked", "None of these subtitles is linked", "这些字幕都没有关联"),
    ("speech.no_titles", "Select titles", "请选择标题片段"),
    ("speech.linked", "{n} subtitles linked to their clips", "已将 {n} 条字幕关联到片段"),
    ("speech.linked_alone", "{n} subtitles linked, {m} lie over no clip", "已关联 {n} 条字幕，{m} 条下方没有片段"),
    ("speech.unlinked", "{n} subtitles unlinked", "已取消 {n} 条字幕的关联"),
    ("speech.to_titles", "{n} subtitles are titles now", "已将 {n} 条字幕转为标题"),
    ("speech.cues", "{n} cues of ADR made of subtitles", "已由字幕生成 {n} 条补录提示"),
    ("speech.to_subtitles", "{n} titles are subtitles now", "已将 {n} 个标题转为字幕"),
    ("speech.one_recording", "Choose one recording that has a transcript", "请选择一个已有转写文本的素材"),
    ("transcript.corrected", "{n} of {all} words corrected", "已更正 {n} 个词，共 {all} 个"),
    ("speech.not_asked", "Speech recognition has not been allowed yet", "尚未允许语音识别"),
    (
        "speech.refused",
        "Speech recognition is off for Pounce: System Settings › Privacy & Security › Speech Recognition",
        "语音识别未对 Pounce 开启:系统设置 › 隐私与安全性 › 语音识别",
    ),
    ("speech.restricted", "Speech recognition is forbidden on this Mac", "此 Mac 禁止使用语音识别"),
    ("speech.cannot_ask", "Open Pounce from the Finder to allow speech recognition", "请从访达打开 Pounce 后允许语音识别"),
    ("speech.not_installed", "{l} is not on this Mac: System Settings › Keyboard › Dictation", "本机没有{l}:系统设置 › 键盘 › 听写"),
    ("speech.no_subtitles", "There are no subtitles", "没有字幕"),
    ("speech.allowed", "Speech recognition is allowed", "已允许语音识别"),
    ("speech.done", "{n} words transcribed", "已转写 {n} 个词"),
    ("speech.silent", "Nobody speaks in {what}", "{what}中没有人说话"),
    ("speech.foreign", "Somebody speaks in {what}, but nothing was understood in {l}: choose another language", "{what}中有人说话，但按{l}没有听懂，请换一种语言"),
    ("speech.done_in", "{n} words transcribed · {l}", "已转写 {n} 个词 · {l}"),
    ("speech.mixed", "In {what} {l} and {m} are spoken; it was written down as {l}", "{what}里有{l}和{m}，已按{l}转写"),
    ("speech.doubtful", "{what} hardly sounds like {l}: choose another language", "{what}听起来不太像{l}，请换一种语言"),
    ("speech.another", "{what} is probably in {l}, which is not on this Mac", "{what}可能是{l}，本机还没有安装"),
    ("speech.speakers", "{n} speakers", "{n} 位说话人"),
    ("speech.captions", "{n} subtitles made", "已生成 {n} 条字幕"),
    ("speech.dubbed", "{n} subtitles said, on track {track}", "已朗读 {n} 条字幕，在轨道 {track}"),
    ("speech.no_subtitles", "There are no subtitles", "没有字幕"),
    ("speech.pauses", "{n} pauses shortened", "已缩短 {n} 处停顿"),
    ("speech.one_subtitle", "Select one subtitle", "选择一条字幕"),
    ("speech.two_subtitles", "Select subtitles that follow each other", "选择相邻的多条字幕"),
    ("speech.to_speech", "{n} subtitles moved to what is said", "{n} 条字幕已对齐到语音"),
    ("speech.snapped", "{n} subtitles moved to cuts", "{n} 条字幕已对齐到剪辑点"),
    ("speech.fixed", "{n} subtitles put right, {m} left", "已修正 {n} 条字幕,剩余 {m} 处"),
];
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Permission {
    Allowed,
    NotAsked,
    CannotAsk,
    Refused,
    Restricted,
}
/// What is known about listening on this Mac.
#[derive(Clone)]
struct Known {
    permission: Permission,
    /// Languages of the person that are not on this Mac.
    missing: Vec<String>,
    /// Languages that can be listened to: id, name.
    ready: Vec<(String, String)>,
}
#[derive(Default)]
struct State {
    known: Arc<Mutex<Option<Known>>>,
    looked: bool,
    work: Vec<Task>,
    said: Arc<Mutex<Vec<Toast>>>,
}
fn state_id() -> pn_ui::prelude::Id {
    pn_ui::prelude::Id::new("speech.work")
}
fn read() -> Known {
    use pn_speech::{Access, Language, recogniser};
    let r = recogniser();
    let script = r.name().starts_with("script");
    let permission = match r.access() {
        Access::Allowed => Permission::Allowed,
        Access::Refused => Permission::Refused,
        Access::Restricted => Permission::Restricted,
        Access::NotAsked => match r.can_ask() {
            Ok(()) => Permission::NotAsked,
            Err(_) => Permission::CannotAsk,
        },
    };
    let mut missing = vec![];
    if !script {
        let wanted = match lang() {
            Lang::Zh => ["zh-Hans", "en"],
            Lang::En => ["en", "en"],
            l => [l.code(), "en"],
        };
        for l in wanted.iter().filter_map(|l| Language::find(l)) {
            let name = pn_ui::i18n::pick(&l.en, &l.zh).to_string();
            if r.installed(&l) == pn_speech::State::NotInstalled && !missing.contains(&name) {
                missing.push(name)
            }
        }
    }
    let can = |l: &Language| r.installed(l) == pn_speech::State::Ready;
    let ready = r.languages().into_iter().filter(can).map(|l| (l.id, pn_ui::i18n::pick(&l.en, &l.zh).to_string())).collect();
    Known { permission, missing, ready }
}
/// Where the language that recordings are listened to in is kept; "" = found out.
pub const LANGUAGE: &str = "transcript/language";
/// Languages that can be listened to on this Mac.
pub fn languages(ui: &mut Ui) -> Vec<(String, String)> {
    ui.state::<State>(state_id()).known.lock().as_ref().map(|k| k.ready.clone()).unwrap_or_default()
}
/// Looks the state up once, in the background.
pub fn look(ui: &mut Ui, _s: &mut Session) {
    let waker = ui.waker();
    let st = ui.state::<State>(state_id());
    if !st.looked {
        st.looked = true;
        let known = st.known.clone();
        std::thread::spawn(move || {
            *known.lock() = Some(read());
            waker.wake()
        });
    }
}
/// The system's own question: the person has pressed a button for it. `done` when they have answered it, on another thread.
pub(crate) fn ask_system(ui: &mut Ui, done: impl Fn() + Send + 'static) -> Result<()> {
    let waker = ui.waker();
    let known = ui.state::<State>(state_id()).known.clone();
    pn_speech::recogniser().ask(Box::new(move |_| {
        *known.lock() = Some(read());
        done();
        waker.wake()
    }))
}
/// What stands in the way of listening, and the command that changes it.
pub fn missing(ui: &mut Ui, _s: &Session) -> Option<(String, Option<&'static str>)> {
    let k = ui.state::<State>(state_id()).known.lock().clone()?;
    match k.permission {
        Permission::NotAsked => Some((tr("speech.not_asked").text.into(), Some("transcript.allow"))),
        Permission::CannotAsk => Some((tr("speech.cannot_ask").text.into(), None)),
        Permission::Refused => Some((tr("speech.refused").text.into(), None)),
        Permission::Restricted => Some((tr("speech.restricted").text.into(), None)),
        Permission::Allowed => k.missing.first().map(|l| (trf("speech.not_installed", &[("l", l.as_str())]), None)),
    }
}
/// Work that is under way.
pub fn listening(ui: &mut Ui) -> Option<Task> {
    ui.state::<State>(state_id()).work.iter().find(|t| t.state() == TaskState::Running).cloned()
}
/// Recordings that are meant: selected ones, else those the target plays.
fn media(s: &Session) -> Vec<Id> {
    let mut v = s.ids(Kind::Media);
    if v.is_empty() {
        // (asked in every frame, and all clips may be chosen: the sound is looked up, once for a link)
        let mut links = std::collections::HashSet::<Id, crate::session::IdBuild>::default();
        for c in s.target_clips().into_iter().filter(|c| c.kind == ClipKind::Media) {
            // a picture stands for the sound that is linked to it
            if c.link != 0 && links.insert(c.link) {
                v.extend(s.sound_of(c.link).into_iter().filter_map(|i| s.clip_ref(i)).map(|k| k.media))
            }
            v.push(c.media)
        }
    }
    let mut seen = std::collections::HashSet::new();
    v.retain(|m| seen.insert(*m) && s.f.p.media.get(m).is_some_and(|m| m.info.has_audio()));
    v
}
pub fn update(s: &mut Session, ui: &mut Ui) {
    let st = ui.state::<State>(state_id());
    st.work.retain(|t| t.state() == TaskState::Running);
    let busy = !st.work.is_empty();
    let said: Vec<Toast> = std::mem::take(&mut *st.said.lock());
    let known = st.known.lock().clone();
    for t in said {
        let p = s.app.engine.doc.snapshot();
        s.f.seq = p.active().cloned();
        s.f.p = p;
        s.toast(ui, t);
        ui.repaint()
    }
    let v = media(s);
    let p = &s.f.p;
    let off = v.iter().any(|m| p.media.get(m).is_some_and(|m| m.offline));
    let have = v.iter().any(|m| p.media.get(m).is_some_and(|m| m.heard().next().is_some()));
    let any = p.media.values().any(|m| m.heard().next().is_some());
    let err = |k: &'static str| Err(tr(k).text);
    let listen = match known.as_ref().map(|k| k.permission) {
        _ if v.is_empty() => err("speech.no_sound"),
        _ if off => err("speech.offline"),
        _ if busy => err("speech.busy"),
        Some(Permission::CannotAsk) => err("speech.cannot_ask"),
        // (what is missing is asked for)
        _ => Ok(()),
    };
    ui.cmds.enable("transcript.create", listen);
    let e = if busy {
        err("speech.busy")
    } else if have {
        Ok(())
    } else {
        err("speech.no_transcript")
    };
    ui.cmds.enable("transcript.speakers", e);
    let one = heard_among(s, v).is_some();
    ui.cmds.enable("transcript.load", if one { Ok(()) } else if any { err("speech.one_recording") } else { err("speech.no_transcript") });
    ui.cmds.enable("transcript.save", if one || any && s.seq().is_some() { Ok(()) } else { err("speech.no_transcript") });
    let e = match known.map(|k| k.permission) {
        Some(Permission::NotAsked) | None => Ok(()),
        Some(Permission::Allowed) => err("speech.allowed"),
        Some(Permission::CannotAsk) => err("speech.cannot_ask"),
        Some(Permission::Refused) => err("speech.refused"),
        Some(Permission::Restricted) => err("speech.restricted"),
    };
    ui.cmds.enable("transcript.allow", e);
    let e = if s.seq().is_none() {
        err("shell.no_timeline")
    } else if any {
        Ok(())
    } else {
        err("speech.no_transcript")
    };
    for id in ["transcript.fillers", "transcript.pauses", "subtitle.fromSpeech", "transcript.mark", "transcript.assemble"] {
        ui.cmds.enable(id, e)
    }
    let subs = s.seq().is_some_and(|q| q.subs.iter().any(|t| !t.clips.is_empty()));
    ui.cmds.enable("subtitle.fix", if subs { Ok(()) } else { err("speech.no_subtitles") });
    let n = chosen_subtitles(s).len();
    let need = |ok: bool, why| if !subs { err("speech.no_subtitles") } else if ok { Ok(()) } else { err(why) };
    ui.cmds.enable("subtitle.split", need(n == 1, "speech.one_subtitle"));
    ui.cmds.enable("subtitle.merge", need(n > 1, "speech.two_subtitles"));
    for id in ["subtitle.snap", "subtitle.pull", "subtitle.push"] {
        ui.cmds.enable(id, need(n > 0, "speech.one_subtitle"))
    }
    let linked = subs && any_linked(s);
    ui.cmds.enable("subtitle.link", need(true, ""));
    ui.cmds.enable("subtitle.unlink", need(linked, "speech.not_linked"));
    ui.cmds.enable("subtitle.toTitles", need(true, ""));
    ui.cmds.enable("subtitle.cues", need(true, ""));
    ui.cmds.enable("subtitle.dub", if subs { Ok(()) } else { err("speech.no_subtitles") });
    ui.cmds.enable("subtitle.fromTitles", if chosen_titles(s).is_empty() { err("speech.no_titles") } else { Ok(()) });
    ui.cmds.enable("subtitle.snapSpeech", if any { need(n > 0, "speech.one_subtitle") } else { err("speech.no_transcript") });
}
/// Subtitles that are meant by the commands that act on all of them where none is chosen.
fn meant_subtitles(s: &Session) -> Vec<Id> {
    let v = chosen_subtitles(s);
    if !v.is_empty() {
        return v;
    }
    s.seq().into_iter().flat_map(|q| &q.subs).filter(|t| !t.locked).flat_map(|t| &t.clips).map(|c| c.id).collect()
}
/// Some of the subtitles that are meant hang on clips. (Asked in every frame, and a film has thousands of both: they are gone through once each.)
fn any_linked(s: &Session) -> bool {
    let Some(q) = s.seq() else { return false };
    let chosen = chosen_subtitles(s);
    let mut links: std::collections::HashSet<Id, crate::session::IdBuild> = chosen.iter().filter_map(|i| s.clip_ref(*i)).map(|c| c.link).collect();
    if chosen.is_empty() {
        links.extend(q.subs.iter().filter(|t| !t.locked).flat_map(|t| &t.clips).map(|c| c.link))
    }
    links.remove(&0);
    !links.is_empty() && q.video.iter().chain(&q.audio).flat_map(|t| &t.clips).any(|c| links.contains(&c.link))
}
/// Titles on tracks of pictures that are selected.
fn chosen_titles(s: &Session) -> Vec<Id> {
    let of = |o: &Obj| match o {
        Obj::Clip(id) => s.track_of(*id).filter(|(t, c)| t.kind == TrackKind::Video && c.kind == ClipKind::Title).map(|x| x.1.id),
        _ => None,
    };
    s.sel.iter().filter_map(of).collect()
}
/// The one recording that is meant and has a transcript.
fn heard_one(s: &Session) -> Option<Id> {
    heard_among(s, media(s))
}
fn heard_among(s: &Session, of: Vec<Id>) -> Option<Id> {
    let v: Vec<Id> = of.into_iter().filter(|m| s.f.p.media.get(m).is_some_and(|m| m.heard().next().is_some())).collect();
    if let [one] = v[..] { Some(one) } else { None }
}
/// Subtitles that are selected.
fn chosen_subtitles(s: &Session) -> Vec<pn_base::Id> {
    let of = |o: &Obj| match o {
        Obj::Clip(id) => s.track_of(*id).filter(|(t, _)| t.kind == TrackKind::Subtitle).map(|x| x.1.id),
        _ => None,
    };
    s.sel.iter().filter_map(of).collect()
}
/// What came of listening: how many words, and where there are none, why.
fn heard(o: &Value) -> Toast {
    let all: Vec<&Value> = o["transcripts"].as_array().into_iter().flatten().collect();
    let n: u64 = all.iter().filter_map(|t| t["words"].as_u64()).sum();
    let name = |v: &Value| pn_speech::Language::find(v.as_str().unwrap_or("")).map(|l| pn_ui::i18n::pick(&l.en, &l.zh).to_string()).unwrap_or_default();
    // (the language that was found out, where it is one)
    let found: std::collections::BTreeSet<&str> = all.iter().filter(|t| t["auto"].is_object()).filter_map(|t| t["language"].as_str()).collect();
    let done = match found.first().filter(|_| found.len() == 1) {
        Some(l) => trf("speech.done_in", &[("n", &n.to_string()), ("l", &name(&json!(l)))]),
        None => trf("speech.done", &[("n", &n.to_string())]),
    };
    let mut why = vec![];
    type Is = fn(&Value) -> bool;
    let kinds: [(Is, &'static str); 5] = [
        (|t| t["reason"] == "not_understood", "speech.foreign"),
        (|t| t["reason"] == "no_speech", "speech.silent"),
        (|t| t["reason"] == "another_language", "speech.another"),
        (|t| t["auto"]["doubtful"] == true && t["reason"].is_null(), "speech.doubtful"),
        (|t| t["auto"]["mixed"].is_string() && t["reason"].is_null(), "speech.mixed"),
    ];
    for (is, key) in kinds {
        let of: Vec<&Value> = all.iter().copied().filter(|t| is(t)).collect();
        let Some(first) = of.first() else { continue };
        let names: Vec<String> = of.iter().map(|t| t["name"].as_str().unwrap_or("").to_string()).collect();
        why.push(trf(key, &[("what", crate::permit::recordings(&names).trim()), ("l", &name(&first["language"])), ("m", &name(&first["auto"]["mixed"]))]))
    }
    if why.is_empty() {
        return Toast::new(ToastKind::Ok, done);
    }
    if n > 0 {
        why.insert(0, done)
    }
    Toast::new(ToastKind::Warn, why.join(" · "))
}
/// Recordings are listened to again, in this language, in place of what was written down in that one.
pub fn again(s: &mut Session, ui: &mut Ui, media: &[Id], stream: u32, language: &str, instead: &str) {
    let name = ui.cmds.label("transcript.create");
    let ids: Vec<String> = media.iter().map(|m| format!("media:{m}")).collect();
    work(s, ui, &name, "subtitle", "transcribe", json!({"op": "create", "ids": ids, "stream": stream, "language": language, "instead": instead, "label": name}), heard)
}
/// Runs a command in the background; `say` makes a message of what it answers.
fn work(
    s: &mut Session,
    ui: &mut Ui,
    name: &str,
    icon: &'static str,
    tool: &'static str,
    args: Value,
    say: impl Fn(&Value) -> Toast + Send + 'static,
) {
    let (app, here) = (s.app.clone(), s.app.here());
    let said = ui.state::<State>(state_id()).said.clone();
    let waker = ui.waker();
    let task = s.tasks.spawn(name, icon, waker, move |t| {
        let c = Ctx { actor: "person", progress: &|p, n| t.progress(p as f32, n), cancelled: &|| t.cancelled() };
        match app.for_project(&here, || app.call(&c, tool, args)) {
            Ok(o) => {
                said.lock().push(say(&o.json));
                Ok(())
            }
            Err(_) if t.cancelled() => Ok(()),
            Err(e) if crate::permit::is_own(&format!("{e:#}")) => Ok(()),
            Err(e) => {
                said.lock().push(Toast::new(ToastKind::Error, format!("{e:#}")));
                Err(e)
            }
        }
    });
    ui.state::<State>(state_id()).work.push(task)
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    if !matches!(
        id,
        "transcript.create"
            | "transcript.speakers"
            | "transcript.save"
            | "transcript.load"
            | "transcript.allow"
            | "transcript.fillers"
            | "transcript.pauses"
            | "transcript.mark"
            | "transcript.assemble"
            | "subtitle.fromSpeech"
            | "subtitle.fix"
            | "subtitle.split"
            | "subtitle.merge"
            | "subtitle.snap"
            | "subtitle.snapSpeech"
            | "subtitle.pull"
            | "subtitle.push"
            | "subtitle.link"
            | "subtitle.unlink"
            | "subtitle.toTitles"
            | "subtitle.fromTitles"
            | "subtitle.cues"
            | "subtitle.dub"
    ) {
        return false;
    }
    if !acts(phase) {
        return true;
    }
    let name = ui.cmds.label(id);
    match id {
        "transcript.create" => {
            ui.post(ShowTab("transcript"));
            let ids: Vec<String> = media(s).iter().map(|m| format!("media:{m}")).collect();
            let kept = ui.persist.get(LANGUAGE).unwrap_or("").to_string();
            let language = if languages(ui).iter().any(|l| l.0 == kept) { kept } else { "auto".into() };
            work(s, ui, &name, "subtitle", "transcribe", json!({"op": "create", "ids": ids, "language": language, "label": name}), |o| {
                heard(o)
            })
        }
        // (what is selected among the recordings, else what the timeline says)
        "transcript.save" => {
            let m = heard_one(s).filter(|_| !s.ids(Kind::Media).is_empty() || s.seq().is_none());
            super::media::save_transcript(s, ui, m.unwrap_or(0))
        }
        "transcript.load" => {
            if let Some(m) = heard_one(s) {
                super::media::load_transcript(s, ui, m)
            }
        }
        "transcript.speakers" => {
            let ids: Vec<String> = media(s)
                .iter()
                .filter(|m| s.f.p.media.get(m).is_some_and(|m| m.heard().next().is_some()))
                .map(|m| format!("media:{m}"))
                .collect();
            work(s, ui, &name, "subtitle", "transcribe", json!({"op": "speakers", "ids": ids, "label": name}), |o| {
                let n: usize = o["transcripts"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|t| t["speakers"].as_array())
                    .map(|v| v.len())
                    .max()
                    .unwrap_or(0);
                Toast::new(ToastKind::Ok, trf("speech.speakers", &[("n", &n.to_string())]))
            })
        }
        "transcript.allow" => {
            let asked = if s.driven { Err(anyhow!("only the person at this Mac can allow speech recognition, not an agent's gestures: transcribe(op=create) asks them")) } else { ask_system(ui, || {}) };
            if let Err(e) = asked {
                if s.driven {
                    ui.held_back(format!("{e:#}"))
                }
                s.toast(ui, Toast::new(ToastKind::Error, format!("{e:#}")))
            }
        }
        "transcript.fillers" => {
            ui.post(ShowTab("transcript"));
            ui.post(crate::browser::transcript::ShowFillers)
        }
        "transcript.pauses" => {
            if let Some(o) = s.run(ui, "transcript", json!({"op": "pauses", "action": "delete", "label": name})) {
                let n = o.json["count"].as_u64().unwrap_or(0);
                s.toast(ui, Toast::new(ToastKind::Ok, trf("speech.pauses", &[("n", &n.to_string())])))
            }
        }
        "subtitle.fromSpeech" => {
            if let Some(o) = s.run(ui, "subtitle", json!({"op": "from_speech", "label": name})) {
                let n = o.json["count"].as_u64().unwrap_or(0);
                s.toast(ui, Toast::new(ToastKind::Ok, trf("speech.captions", &[("n", &n.to_string())])))
            }
        }
        "subtitle.dub" => {
            if let Some(o) = s.run(ui, "subtitle", json!({"op": "dub", "label": name})) {
                let (n, t) = (o.json["subtitles"].as_u64().unwrap_or(0), o.json["track"].as_str().unwrap_or("").to_string());
                s.toast(ui, Toast::new(ToastKind::Ok, trf("speech.dubbed", &[("n", &n.to_string()), ("track", &t)])))
            }
        }
        "subtitle.fix" => {
            if let Some(o) = s.run(ui, "subtitle", json!({"op": "fix", "label": name})) {
                let n = o.json["changed"].as_u64().unwrap_or(0);
                let m: u64 = o.json["left"].as_array().into_iter().flatten().filter_map(|t| t["count"].as_u64()).sum();
                s.toast(ui, Toast::new(ToastKind::Ok, trf("speech.fixed", &[("n", &n.to_string()), ("m", &m.to_string())])))
            }
        }
        "subtitle.split" | "subtitle.merge" | "subtitle.snap" => {
            let clips: Vec<String> = chosen_subtitles(s).iter().map(|c| format!("clip:{c}")).collect();
            let op = id.trim_start_matches("subtitle.");
            let mut args = json!({"op": op, "clips": clips, "label": name});
            // where the playhead is, when it is in it
            let inside = |q: &SequenceRef| chosen_subtitles(s).first().and_then(|c| q.clip(*c)).is_some_and(|c| s.f.t > c.start && s.f.t < c.end());
            if op == "split" && s.seq().is_some_and(inside) {
                args["at"] = json!("playhead")
            }
            if let Some(o) = s.run(ui, "subtitle", args) {
                // what came out of it is what is worked on
                let made: Vec<Obj> = o.json["subtitles"].as_array().into_iter().flatten().filter_map(|c| c["clip"].as_str()?.trim_start_matches("clip:").parse().ok()).map(Obj::Clip).collect();
                if op != "snap" && !made.is_empty() {
                    s.sel.set(made);
                    s.hold()
                }
                if op == "snap" {
                    let n = o.json["count"].as_u64().unwrap_or(0);
                    s.toast(ui, Toast::new(ToastKind::Ok, trf("speech.snapped", &[("n", &n.to_string())])))
                }
            }
        }
        "subtitle.cues" => {
            // the track of the chosen subtitles, else the first one that has any
            let Some(q) = s.seq().cloned() else { return true };
            let chosen = chosen_subtitles(s).first().and_then(|c| q.subs.iter().find(|t| t.clips.iter().any(|x| x.id == *c))).map(|t| t.id);
            let Some(track) = chosen.or(q.subs.iter().find(|t| !t.clips.is_empty()).map(|t| t.id)) else { return true };
            if let Some(o) = s.run(ui, "audio_record", json!({"op": "cues_from", "track": q.track_label(track), "label": name})) {
                let n = o.json["cues"].as_array().map_or(0, Vec::len);
                s.toast(ui, Toast::new(ToastKind::Ok, trf("speech.cues", &[("n", &n.to_string())])))
            }
        }
        "subtitle.link" | "subtitle.unlink" | "subtitle.toTitles" | "subtitle.fromTitles" => {
            let titles = id == "subtitle.fromTitles";
            let clips: Vec<String> = if titles { chosen_titles(s) } else { meant_subtitles(s) }.iter().map(|c| format!("clip:{c}")).collect();
            let args = match id {
                "subtitle.link" => json!({"op": "link", "clips": clips, "label": name}),
                "subtitle.unlink" => json!({"op": "unlink", "clips": clips, "label": name}),
                "subtitle.toTitles" => json!({"op": "convert", "into": "titles", "clips": clips, "label": name}),
                _ => json!({"op": "convert", "into": "captions", "clips": clips, "label": name}),
            };
            if let Some(o) = s.run(ui, "subtitle", args) {
                let n = |k: &str| o.json[k].as_u64().unwrap_or(0).to_string();
                let alone = o.json["alone"].as_array().map_or(0, Vec::len);
                let text = match id {
                    "subtitle.link" if alone > 0 => trf("speech.linked_alone", &[("n", &n("linked")), ("m", &alone.to_string())]),
                    "subtitle.link" => trf("speech.linked", &[("n", &n("linked"))]),
                    "subtitle.unlink" => trf("speech.unlinked", &[("n", &n("unlinked"))]),
                    "subtitle.toTitles" => trf("speech.to_titles", &[("n", &n("titles"))]),
                    _ => trf("speech.to_subtitles", &[("n", &n("count"))]),
                };
                s.toast(ui, Toast::new(ToastKind::Ok, text))
            }
        }
        "subtitle.snapSpeech" => {
            let clips: Vec<String> = chosen_subtitles(s).iter().map(|c| format!("clip:{c}")).collect();
            if let Some(o) = s.run(ui, "subtitle", json!({"op": "snap", "to": "speech", "clips": clips, "label": name})) {
                let n = o.json["count"].as_u64().unwrap_or(0);
                s.toast(ui, Toast::new(ToastKind::Ok, trf("speech.to_speech", &[("n", &n.to_string())])))
            }
        }
        // a track that is out of step from somewhere on: what is chosen and everything after it, a frame at a time
        "subtitle.pull" | "subtitle.push" => {
            let clips: Vec<String> = chosen_subtitles(s).iter().map(|c| format!("clip:{c}")).collect();
            let by = if id == "subtitle.pull" { "-1f" } else { "1f" };
            s.run(ui, "subtitle", json!({"op": "shift", "by": by, "ripple": true, "clips": clips, "label": name}));
        }
        // words are chosen in the panel, which takes it
        _ => {
            ui.post(ShowTab("transcript"));
            s.say(ui, tr("transcript.no_panel").text)
        }
    }
    true
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A recording without words says why, in the window too.
    #[test]
    fn no_words_says_why() {
        pn_ui::i18n::set_thread_lang(Some(Lang::En));
        crate::strings::register();
        let of = |v: Value| {
            let t = heard(&json!({"transcripts": v}));
            (t.kind == ToastKind::Ok, t.text)
        };
        assert_eq!(of(json!([{"name": "a", "words": 12, "language": "en"}])), (true, "12 words transcribed".into()));
        let deaf = json!({"name": "b", "words": 0, "language": "en", "reason": "not_understood"});
        assert_eq!(of(json!([deaf])), (false, "Somebody speaks in “b”, but nothing was understood in English: choose another language".into()));
        assert_eq!(of(json!([deaf, deaf, {"name": "c", "words": 3}])), (false, "3 words transcribed · Somebody speaks in 2 recordings, but nothing was understood in English: choose another language".into()));
        assert_eq!(of(json!([{"name": "d", "words": 0, "language": "en", "reason": "no_speech"}])), (false, "Nobody speaks in “d”".into()));
        pn_ui::i18n::set_thread_lang(Some(Lang::Zh));
        assert_eq!(of(json!([deaf])).1, "“b”中有人说话，但按英语没有听懂，请换一种语言");
        pn_ui::i18n::set_thread_lang(None)
    }
}
