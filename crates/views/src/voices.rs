//! Voices in the application's Inspector (aud-voice-tools): a text said at the playhead by a voice of the system or one that was given, the voice of the chosen
//! clips turned into another one, and the word of the people whose voices they are. Everything calls `audio_process` (tts, convert, voices, consent,
//! consent_remove), on another thread; the menus of Audio open the section.
use crate::objects::Kind;
use crate::session::Session;
use parking_lot::Mutex;
use pn_base::*;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Instant;

pub const STRINGS: &[Entry] = &[
    ("voices.title", "Voices", "声音"),
    ("voices.text", "Text to say", "要说的文字"),
    ("voices.voice", "Voice", "声音"),
    ("voices.speed", "Speed", "语速"),
    ("voices.pitch", "Pitch", "音高"),
    ("voices.say", "Say at playhead", "在播放头处说出"),
    ("voices.film", "Make a film", "做成影片"),
    ("voices.no_pictures", "Import recordings or photos first", "先导入素材或照片"),
    ("voices.said", "Said: {name}", "已说出：{name}"),
    ("voices.again", "Say again in its place", "在原处重新说出"),
    ("voices.change", "Change the Voice of the Chosen Clips", "变换所选片段的声音"),
    ("voices.into", "Into", "变为"),
    ("voices.changed", "The voice of {n} clips was changed", "已变换 {n} 个片段的声音"),
    ("voices.none", "No voice that another one is turned into is on this Mac: Networks › Install a network…", "本机没有可变换成的声音：模型 › 安装模型…"),
    ("voices.no_clips", "Choose clips of sound on the timeline first", "请先在时间线上选择声音片段"),
    ("voices.no_text", "Write what is said first", "请先写下要说的内容"),
    ("voices.consents", "Consents", "声音授权"),
    ("voices.who", "Whose voice", "谁的声音"),
    ("voices.when", "Day they agreed", "同意的日期"),
    ("voices.for", "What for", "用途"),
    ("voices.agreed", "They agreed", "本人已同意"),
    ("voices.write", "Write Down", "记下"),
    ("voices.fill", "Write whose voice it is, the day they agreed and what for first", "请先写下是谁的声音、同意的日期和用途"),
    ("voices.yes", "{who} agreed on {when}: {what}", "{who} 于 {when} 同意：{what}"),
    ("voices.no", "{who} did not agree ({when}): {what}", "{who} 未同意（{when}）：{what}"),
    ("voices.mac_no", "{who} did not agree ({when}): not used in any project on this Mac", "{who} 未同意（{when}）：本机所有项目均不使用"),
    ("voices.mac_back", "{who}: agreement taken back, not used in any project on this Mac", "{who}：同意已撤回，本机所有项目均不使用"),
    ("voices.take_back", "Take back the record of {who}", "撤回 {who} 的记录"),
    ("voices.real", "A voice that is a real person's speaks only with their word, written down here by you", "真人的声音只有在其同意并由你在此记下后才会使用"),
    ("voices.made", "The credentials of a movie say that a model made or changed the voice", "影片的内容凭证会注明声音由模型生成或变换"),
    ("voices.of", "{name} (voice of {who})", "{name}（{who} 的声音）"),
];
type Answer = (Value, std::result::Result<Value, String>);
#[derive(Default)]
pub struct Voices {
    /// Of op=voices: (id, name, language or whose), those that say text and those that a voice becomes.
    says: Vec<(String, String)>,
    becomes: Vec<(String, String)>,
    consents: Vec<Value>,
    /// What the person said on this Mac that holds in every project.
    everywhere: Vec<Value>,
    asked: Option<(u64, Instant)>,
    done: Arc<Mutex<Vec<Answer>>>,
    pub text: String,
    voice: usize,
    speed: usize,
    pitch: usize,
    into: usize,
    who: String,
    when: String,
    what: String,
    agreed: bool,
    pub focus: bool,
    /// A clip that was said, whose text, voice and settings are in the section: the button says it again, in its place.
    again: Option<pn_base::Id>,
}
/// Percent of the voice's own speed, semitones: the choices of the window (commands take every value between).
const SPEEDS: [(&str, f64); 5] = [("75 %", 75.0), ("90 %", 90.0), ("100 %", 100.0), ("115 %", 115.0), ("130 %", 130.0)];
const PITCHES: [(&str, f64); 5] = [("-4", -4.0), ("-2", -2.0), ("0", 0.0), ("+2", 2.0), ("+4", 4.0)];
fn ask(s: &Session, ui: &Ui, args: Value) {
    let (app, here, wake, done) = (s.app.clone(), s.app.here(), ui.waker(), s.win.voices.done.clone());
    let who = app.activity.operated_by();
    sys::spawn("pounce.voices.ask", sys::Qos::UserInitiated, move || {
        let c = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
        let r = app.activity.for_driver(who, || app.for_project(&here, || app.call(&c, "audio_process", args.clone()))).map(|o| o.json).map_err(|e| format!("{e:#}"));
        done.lock().push((args, r));
        wake.wake()
    });
}
/// The menus of Audio: the section is opened.
pub fn run(s: &mut Session, ui: &mut Ui, id: &str) -> bool {
    if !matches!(id, "audio.speak" | "audio.changeVoice" | "audio.consents" | "script.film") {
        return false;
    }
    s.click(crate::Obj::App, None);
    crate::layout::show(ui, s.page, crate::layout::PanelId::Inspector);
    ui.bring_section("app/voices");
    s.win.voices.focus = true;
    true
}
/// Say again: what the chosen clip was said with comes into the section, and the button says it again in its place.
pub fn again(s: &mut Session, ui: &mut Ui, clip: pn_base::Id) {
    let Some(m) = s.clip_ref(clip).and_then(|c| s.f.p.media_item(c.media)).cloned() else { return };
    let f = |k: &str| m.fields.get(k).cloned().unwrap_or_default();
    let v = &mut s.win.voices;
    v.text = f("speech_text");
    if let Some(i) = v.says.iter().position(|x| x.0 == f("speech_voice")) {
        v.voice = i
    }
    let near = |list: &[(&str, f64)], x: f64| list.iter().enumerate().min_by(|a, b| (a.1.1 - x).abs().total_cmp(&(b.1.1 - x).abs())).map_or(2, |x| x.0);
    (v.speed, v.pitch) = (near(&SPEEDS, f("speech_speed").parse().unwrap_or(100.0)), near(&PITCHES, f("speech_pitch").parse().unwrap_or(0.0)));
    v.again = Some(clip);
    run(s, ui, "audio.speak");
}
/// Once per pass: what the command answered.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    let done = std::mem::take(&mut *s.win.voices.done.lock());
    for (a, r) in done {
        let op = a["op"].as_str().unwrap_or("");
        match r {
            Ok(o) if op == "voices" => {
                let name = |x: &Value| {
                    let n = x["name"].as_str().unwrap_or("").to_string();
                    match x["voice_of"].as_str().filter(|w| !w.starts_with("nobody")) {
                        Some(who) => trf("voices.of", &[("name", &n), ("who", who)]),
                        None => format!("{n} · {}", x["language"].as_str().unwrap_or("")),
                    }
                };
                let pair = |x: &Value| (x["id"].as_str().unwrap_or("").to_string(), name(x));
                let v = &s.win.voices;
                let says: Vec<(String, String)> = o["given"].as_array().into_iter().flatten().filter(|x| x["kind"] == "speech").chain(o["system"].as_array().into_iter().flatten()).map(pair).collect();
                let becomes: Vec<(String, String)> = o["given"].as_array().into_iter().flatten().filter(|x| x["kind"] == "voice").map(pair).collect();
                let consents = o["consents"].as_array().cloned().unwrap_or_default();
                let everywhere = o["on_this_mac"].as_array().cloned().unwrap_or_default();
                if everywhere != v.everywhere {
                    s.win.voices.everywhere = everywhere;
                    ui.relayout()
                }
                let v = &s.win.voices;
                if (says != v.says || becomes != v.becomes || consents != v.consents) && !(says.is_empty() && becomes.is_empty() && consents.is_empty() && !v.says.is_empty()) {
                    let w = &mut s.win.voices;
                    (w.says, w.becomes, w.consents) = (says, becomes, consents);
                    ui.relayout()
                }
                continue;
            }
            Err(e) if op == "voices" => logw!("voices", "{e}"),
            Err(e) => s.refused(ui, "audio_process", None, &e),
            Ok(o) => {
                let said = match op {
                    "tts" => {
                        s.win.voices.again = None;
                        Some(trf("voices.said", &[("name", &s.win.voices.text.chars().take(40).collect::<String>())]))
                    }
                    "convert" => Some(trf("voices.changed", &[("n", &o["changed"].as_array().map_or(0, Vec::len).to_string())])),
                    "consent" => {
                        let w = &mut s.win.voices;
                        (w.who, w.when, w.what, w.agreed) = Default::default();
                        None
                    }
                    _ => None,
                };
                if let Some(t) = said {
                    s.toast(ui, Toast::new(ToastKind::Ok, t))
                }
            }
        }
        s.win.voices.asked = None;
        ui.relayout()
    }
}
fn note(ui: &mut Ui, text: &str) {
    let t = ui.theme;
    let w = ui.avail().w - 20.0;
    let h = ui.draw.text.wrap(text, T11, w).height;
    let a = ui.alloc_fill(h + 8.0);
    Label::new(text).wrap(0).color(t.text_3).at(rect(a.x + 10.0, a.y + 4.0, w, h)).show(ui);
}
/// The section of the application's Inspector.
pub fn section(ui: &mut Ui, s: &mut Session) {
    if !Section::new(tr("voices.title")).addr("app/voices").persist("app/voices").closed(true).show(ui).open {
        s.win.voices.asked = None;
        return;
    }
    let rev = s.app.engine.doc.revision();
    if s.win.voices.asked.is_none_or(|a| a.0 != rev || a.1.elapsed().as_secs() >= 3) {
        s.win.voices.asked = Some((rev, Instant::now()));
        ask(s, ui, json!({"op": "voices"}))
    }
    ui.scope("voices", |ui| body(ui, s));
}
fn body(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    // what is said
    let mut text = std::mem::take(&mut s.win.voices.text);
    let f = TextField::new(Caption::keyed("text", tr("voices.text").text)).multiline(3.0, 10.0).placeholder(tr("voices.text").text).show(ui, &mut text);
    if std::mem::take(&mut s.win.voices.focus) {
        ui.set_focus(f.id, true);
    }
    s.win.voices.text = text;
    let says: Vec<Choice> = s.win.voices.says.iter().map(|(k, n)| Choice::new(k, n)).collect();
    let mut voice = s.win.voices.voice.min(says.len().saturating_sub(1));
    let r = ui.alloc_fill(28.0).inset2(10.0, 3.0);
    Dropdown::new(Caption::keyed("voice", tr("voices.voice").text), &says).at(r).show(ui, &mut voice);
    s.win.voices.voice = voice;
    let speeds: Vec<Choice> = SPEEDS.iter().map(|(n, _)| Choice::new(n, n)).collect();
    let pitches: Vec<Choice> = PITCHES.iter().map(|(n, _)| Choice::new(n, n)).collect();
    let (mut speed, mut pitch) = (if s.win.voices.speed == 0 && s.win.voices.pitch == 0 { 2 } else { s.win.voices.speed }, if s.win.voices.pitch == 0 && s.win.voices.speed == 0 { 2 } else { s.win.voices.pitch });
    let r = ui.alloc_fill(28.0).inset2(10.0, 3.0);
    let (a, b) = (rect(r.x, r.y, r.w / 2.0 - 4.0, r.h), rect(r.x + r.w / 2.0 + 4.0, r.y, r.w / 2.0 - 4.0, r.h));
    Dropdown::new(Caption::keyed("speed", tr("voices.speed").text), &speeds).at(a).show(ui, &mut speed);
    Dropdown::new(Caption::keyed("pitch", tr("voices.pitch").text), &pitches).at(b).show(ui, &mut pitch);
    (s.win.voices.speed, s.win.voices.pitch) = (speed, pitch);
    let why = if s.win.voices.text.trim().is_empty() { Some(tr("voices.no_text").text) } else { None };
    // (the clip that is said again is still there)
    let again = s.win.voices.again.filter(|c| s.clip_ref(*c).is_some());
    s.win.voices.again = again;
    let label = tr(if again.is_some() { "voices.again" } else { "voices.say" }).text;
    ui.row(28.0, |ui| {
        ui.space(10.0);
        if Button::new(label).unavailable(why).show(ui).clicked && !s.driven && why.is_none() {
            let mut a = json!({"op": "tts", "text": s.win.voices.text, "speed": SPEEDS[speed.min(4)].1, "pitch": PITCHES[pitch.min(4)].1});
            if let Some((id, _)) = s.win.voices.says.get(voice) {
                a["voice"] = json!(id)
            }
            if let Some(c) = again {
                a["clip"] = json!(format!("clip:{c}"))
            }
            crate::verbs::media::background(s, ui, label, "waveform", "audio_process", a);
        }
        // all of a film: pictures over what is said
        let seen = s.f.p.media.values().any(|m| m.info.has_video() || m.info.is_still());
        let why = why.or((!seen).then(|| tr("voices.no_pictures").text));
        let label = tr("voices.film").text;
        if Button::new(label).unavailable(why).show(ui).clicked && !s.driven && why.is_none() {
            let mut a = json!({"op": "script", "text": s.win.voices.text, "speed": SPEEDS[speed.min(4)].1});
            // (the first one is what stands there when nobody has chosen: the language of the text chooses better)
            if let Some((id, _)) = s.win.voices.says.get(voice).filter(|_| voice > 0) {
                a["voice"] = json!(id)
            }
            crate::verbs::media::background(s, ui, label, "film", "assemble", a);
        }
    });
    // another voice for the chosen clips
    let becomes: Vec<Choice> = s.win.voices.becomes.iter().map(|(k, n)| Choice::new(k, n)).collect();
    let mut into = s.win.voices.into.min(becomes.len().saturating_sub(1));
    // (the button says that there is none)
    if !becomes.is_empty() {
        let r = ui.alloc_fill(28.0).inset2(10.0, 3.0);
        Dropdown::new(Caption::keyed("into", tr("voices.into").text), &becomes).at(r).show(ui, &mut into);
    }
    s.win.voices.into = into;
    let clips: Vec<String> = s.ids(Kind::Clip).iter().filter_map(|i| s.clip_ref(*i)).filter(|c| c.kind == pn_model::ClipKind::Media && s.seq().is_some_and(|q| q.find(c.id).is_some_and(|x| x.0.kind == pn_model::TrackKind::Audio))).map(|c| format!("clip:{}", c.id)).collect();
    let why = if becomes.is_empty() { Some(tr("voices.none").text) } else if clips.is_empty() { Some(tr("voices.no_clips").text) } else { None };
    ui.row(28.0, |ui| {
        ui.space(10.0);
        if Button::new(tr("voices.change")).unavailable(why).show(ui).clicked && !s.driven && why.is_none() {
            let a = json!({"op": "convert", "clips": clips, "voice": s.win.voices.becomes[into].0});
            crate::verbs::media::background(s, ui, tr("voices.change").text, "waveform", "audio_process", a);
        }
    });
    note(ui, tr("voices.made").text);
    // the word of people
    if !Section::new(tr("voices.consents")).addr("app/voices/consents").persist("app/voices/consents").depth(1).show(ui).open {
        return;
    }
    note(ui, tr("voices.real").text);
    let list = s.win.voices.consents.clone();
    let mut gone = None;
    for (i, c) in list.iter().enumerate() {
        let (who, when, what) = (c["who"].as_str().unwrap_or(""), c["when"].as_str().unwrap_or(""), c["for"].as_str().unwrap_or(""));
        let line = trf(if c["agreed"] == true { "voices.yes" } else { "voices.no" }, &[("who", who), ("when", when), ("what", what)]);
        ui.scope(("consent", i), |ui| {
            let r = ui.alloc_fill(24.0);
            let mut b = rect(r.x + 10.0, r.y, r.w - 16.0, r.h);
            let x = b.cut_r(22.0);
            let label = trf("voices.take_back", &[("who", who)]);
            if IconButton::new("trash", Caption::keyed("remove", &label)).at(x).show(ui).clicked && !s.driven {
                gone = c["id"].as_u64()
            }
            ui.draw.text_elided(b, &line, T11, if c["agreed"] == true { t.text_1 } else { t.warn }, Align::Left, Elide::End);
            let id = ui.make_id("row");
            ui.node(id, "row", r, Role::Row, &line, |_| {});
        });
    }
    for (i, c) in s.win.voices.everywhere.clone().iter().enumerate() {
        let line = trf(if c["said"] == "no" { "voices.mac_no" } else { "voices.mac_back" }, &[("who", c["who"].as_str().unwrap_or("")), ("when", c["when"].as_str().unwrap_or(""))]);
        ui.scope(("everywhere", i), |ui| {
            let r = ui.alloc_fill(24.0);
            ui.draw.text_elided(rect(r.x + 10.0, r.y, r.w - 16.0, r.h), &line, T11, t.warn, Align::Left, Elide::End);
            let id = ui.make_id("row");
            ui.node(id, "row", r, Role::Row, &line, |_| {});
        });
    }
    if let Some(id) = gone {
        ask(s, ui, json!({"op": "consent_remove", "id": id}))
    }
    let v = &mut s.win.voices;
    let (mut who, mut when, mut what, mut agreed) = (std::mem::take(&mut v.who), std::mem::take(&mut v.when), std::mem::take(&mut v.what), v.agreed);
    for (key, label, text) in [("who", "voices.who", &mut who), ("when", "voices.when", &mut when), ("for", "voices.for", &mut what)] {
        let r = ui.alloc_fill(28.0).inset2(10.0, 3.0);
        TextField::new(Caption::keyed(key, tr(label).text)).placeholder(if key == "when" { "2026-12-06" } else { tr(label).text }).at(r).show(ui, text);
    }
    let r = ui.alloc_fill(26.0).inset2(10.0, 3.0);
    Checkbox::new(Caption::keyed("agreed", tr("voices.agreed").text)).at(r).show(ui, &mut agreed);
    let ready = !who.trim().is_empty() && !when.trim().is_empty() && !what.trim().is_empty();
    ui.row(28.0, |ui| {
        ui.space(10.0);
        if Button::new(tr("voices.write")).unavailable((!ready).then_some(tr("voices.fill").text)).show(ui).clicked && ready && !s.driven {
            ask(s, ui, json!({"op": "consent", "who": who.trim(), "agreed": agreed, "when": when.trim(), "for": what.trim()}))
        }
    });
    let v = &mut s.win.voices;
    (v.who, v.when, v.what, v.agreed) = (who, when, what, agreed);
    ui.space(6.0);
}
