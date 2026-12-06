//! Recording of voice in the interface: the armed track, the section of its strip (input, count-in, prompter text), the status while it
//! rolls, the prompter over the viewer.
use super::routing::row;
use super::*;
use parking_lot::Mutex;
use pn_audio::device::input::{InputInfo, Permission};
use pn_base::Id;
use pn_engine::takes::{self, Phase};
use pn_ui::prelude::*;
use serde_json::json;
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("voice.title", "Recording", "录音"),
    ("voice.input", "Input", "输入"),
    ("voice.default", "System default", "系统默认"),
    ("voice.channel", "Input channel", "输入声道"),
    ("voice.channels_all", "All of them", "全部"),
    ("voice.loop", "Loop into layers", "循环录入叠层"),
    ("voice.loop_marks", "Set in and out first: the marked range is played again and again", "先设定入点和出点：将反复播放标记范围"),
    ("voice.count", "Count-in", "倒计时"),
    ("voice.beats", "{n} beeps", "{n} 声"),
    ("voice.no_count", "None", "无"),
    ("voice.preroll", "Pre-roll", "预卷"),
    ("voice.seconds", "{n} s", "{n} 秒"),
    ("voice.monitor", "Hear the input", "监听输入"),
    ("voice.allow", "Allow the microphone", "允许使用麦克风"),
    ("voice.denied", "macOS refuses the microphone: System Settings › Privacy & Security", "macOS 拒绝使用麦克风：系统设置 › 隐私与安全性"),
    ("voice.ask", "Nobody has allowed the microphone yet", "尚未允许使用麦克风"),
    ("voice.not_app", "Only the application can record", "只有应用程序可以录音"),
    ("voice.script", "Prompter text", "提词文本"),
    ("voice.script_hint", "One line each; [00:00:05:00] in front gives its time", "每行一句；行首 [00:00:05:00] 为出现时间"),
    ("voice.start", "Record", "录音"),
    ("voice.stop", "Stop", "停止"),
    ("voice.cancel", "Discard", "放弃"),
    ("voice.arm_first", "Arm an audio track first", "先将一条音频轨道设为录音准备"),
    ("voice.phase_count_in", "Count-in", "倒计时"),
    ("voice.phase_pre_roll", "Pre-roll", "预卷"),
    ("voice.phase_recording", "Recording", "录音中"),
    ("voice.phase_finishing", "Finishing", "处理中"),
    ("voice.takes", "Takes", "条次"),
    ("voice.take", "Take {n}", "第 {n} 条"),
    ("voice.cut", "Input monitoring was cut: it fed back", "已切断输入监听：出现啸叫"),
    ("voice.streamer", "Streamer", "提示条"),
    ("voice.no_cue", "No cue of ADR at the playhead or after it", "播放头处及其后没有补录提示"),
    ("voice.running", "A recording is running", "正在录音"),
    ("voice.punch", "Now", "开始"),
];
/// What the system says about recording. Asking it takes 20 ms: that is done behind the interface, and only while a track is armed.
#[derive(Debug, Default)]
struct Seen {
    asking: bool,
    permission: Option<Permission>,
    devices: Vec<InputInfo>,
    /// Why the input cannot be heard.
    room: Option<&'static str>,
}
#[derive(Clone, Debug, Default)]
pub struct Voice {
    /// Tracks that record (those of the engine, of this frame), in order.
    pub armed: Vec<takes::Armed>,
    /// The marked range again and again, into layers.
    looped: bool,
    device: String,
    count: usize,
    preroll: usize,
    monitor: bool,
    ready: bool,
    seen: Arc<Mutex<Seen>>,
    looked: f64,
    /// Text being typed, of this timeline.
    text: Option<(Id, String)>,
    was: Phase,
    /// The person has ended it: what went wrong is the answer to that.
    ended: bool,
    level: [Ballistics; 2],
}
const COUNTS: [u32; 4] = [0, 2, 3, 4];
const PREROLLS: [f64; 4] = [0.0, 2.0, 3.0, 5.0];
pub fn busy(s: &Session) -> bool {
    s.app.engine.voice.busy()
}
/// Why recording is not possible now.
pub fn problem(s: &Session) -> Option<&'static str> {
    if s.audio.voice.armed.is_empty() {
        return Some(tr("voice.arm_first").text);
    }
    match s.audio.voice.seen.lock().permission {
        None | Some(Permission::Granted) => None,
        Some(Permission::Denied) => Some(tr("voice.denied").text),
        Some(Permission::Undetermined) => Some(tr("voice.ask").text),
        Some(Permission::NotTheApp) => Some(tr("voice.not_app").text),
    }
}
/// A track of the open timeline is one that records.
pub fn armed(s: &Session, id: Id) -> bool {
    s.audio.voice.armed.iter().any(|x| x.track == id)
}
/// What the engine has armed, of the open timeline.
fn read(s: &Session) -> Vec<takes::Armed> {
    let all = s.app.engine.voice.armed();
    if all.is_empty() {
        return all;
    }
    all.into_iter().filter(|x| s.seq().is_some_and(|q| q.audio.iter().any(|t| t.id == x.track))).collect()
}
/// Arms a track or lets it go; with several of them each gets a channel of its own.
pub fn arm(s: &mut Session, ui: &mut Ui, id: Id) {
    let mut ids: Vec<Id> = read(s).iter().map(|x| x.track).collect();
    if ids.contains(&id) { ids.retain(|i| *i != id) } else { ids.push(id) }
    if let Some(q) = s.seq() {
        ids.sort_by_key(|i| q.audio.iter().position(|t| t.id == *i));
    }
    put(s, ui, &ids, None);
}
fn put(s: &mut Session, ui: &mut Ui, ids: &[Id], inputs: Option<Vec<u32>>) {
    let tracks: Vec<String> = ids.iter().map(|i| strip_addr(s, *i).trim_start_matches("track:").to_string()).collect();
    let mut a = json!({"op": "arm", "tracks": if tracks.is_empty() { vec!["none".to_string()] } else { tracks }});
    if let Some(i) = inputs {
        a["inputs"] = json!(i)
    }
    s.run(ui, "audio_record", a);
    s.audio.voice.armed = read(s);
    ui.repaint();
}
/// The cue of ADR under the playhead, else the next one.
pub fn cue_here(s: &Session) -> Option<Id> {
    let q = s.seq()?;
    let t = s.f.t;
    let mut cues: Vec<&pn_model::Marker> = q.markers.iter().filter(|m| m.cue.is_some() && !m.off).collect();
    cues.sort_by_key(|m| m.t);
    cues.iter().find(|m| m.t <= t && t < m.t + m.dur).or(cues.iter().find(|m| m.t >= t)).map(|m| m.id)
}
/// Records the cue under the playhead, or the next one, on the armed tracks: three beeps a second apart and a streamer before its line.
pub fn record_cue(s: &mut Session, ui: &mut Ui) {
    let Some(id) = cue_here(s) else { return ui.set_hint(tr("voice.no_cue").text) };
    if s.audio.voice.armed.is_empty() {
        return ui.set_hint(tr("voice.arm_first").text);
    }
    let v = &s.audio.voice;
    let mut a = json!({"op": "start", "marker": format!("marker:{id}"), "count": 3, "beat": 1.0, "preroll": 3.0, "monitor": v.monitor});
    if !v.device.is_empty() {
        a["device"] = json!(v.device)
    }
    let label = ui.cmds.label("audio.recordCue");
    crate::verbs::media::background(s, ui, &label, "record", "audio_record", a);
}
/// The record key: starts at the in mark or the playhead, stops what is running.
pub fn toggle(s: &mut Session, ui: &mut Ui) {
    if busy(s) {
        // the take is read and laid in the background
        s.audio.voice.ended = true;
        let label = tr("voice.stop").text.to_string();
        crate::verbs::media::background(s, ui, &label, "record", "audio_record", json!({"op": "stop"}));
        return;
    }
    if !crate::agent::reach(s, ui, crate::agent::Class::Record, "record") {
        return;
    }
    if s.audio.voice.seen.lock().permission == Some(Permission::Undetermined) {
        s.run(ui, "audio_record", json!({"op": "allow"}));
        return;
    }
    if s.audio.voice.armed.is_empty() {
        ui.set_hint(tr("voice.arm_first").text);
        return;
    }
    let v = &s.audio.voice;
    let (count, preroll) = (COUNTS[v.count.min(3)], PREROLLS[v.preroll.min(3)]);
    let mut a = json!({"op": "start", "count": count, "preroll": preroll, "monitor": v.monitor});
    if v.looped && s.seq().is_some_and(|q| q.mark_in.is_some() && q.mark_out.is_some()) {
        a["loop"] = json!(true)
    }
    if !v.device.is_empty() {
        a["device"] = json!(v.device)
    }
    // opening a device may take a moment
    let label = tr("voice.start").text.to_string();
    crate::verbs::media::background(s, ui, &label, "record", "audio_record", a);
}
/// Once per frame.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    let st = s.app.engine.voice.status();
    let armed = read(s);
    let (now, dt) = (ui.time(), ui.dt());
    let v = &mut s.audio.voice;
    v.armed = armed;
    if !v.ready {
        v.ready = true;
        (v.count, v.preroll) = (2, 2);
    }
    if !v.armed.is_empty() {
        let mut x = v.seen.lock();
        if !x.asking && (x.permission.is_none() || now - v.looked > 2.0) {
            x.asking = true;
            v.looked = now;
            let (seen, app) = (v.seen.clone(), s.app.clone());
            pn_base::sys::spawn("microphones", pn_base::sys::Qos::Utility, move || {
                let ((permission, devices), room) = (app.engine.voice.inputs(), app.engine.voice.monitor_problem());
                *seen.lock() = Seen { asking: false, permission: Some(permission), devices, room };
            });
        }
        if x.permission.is_none() {
            ui.repaint();
        }
    }
    let pk = st.input.as_ref().map_or([0.0; 2], |i| i.peak);
    for (l, p) in v.level.iter_mut().zip(pk) {
        l.feed(db(p), db(p * 0.7), None, p >= 0.999, dt);
    }
    if st.phase != Phase::Idle {
        ui.repaint();
    }
    // (one that ended by itself)
    let news = v.was != Phase::Idle && st.phase == Phase::Idle && !std::mem::take(&mut v.ended) && !st.error.is_empty();
    v.was = st.phase;
    if news {
        s.refused(ui, "audio_record", None, &st.error)
    }
}
/// Section of an armed track's strip.
pub fn section(ui: &mut Ui, s: &mut Session, id: Id) {
    let Some(own) = s.audio.voice.armed.iter().find(|x| x.track == id).copied() else { return };
    let Some(q) = s.seq().cloned() else { return };
    let addr = strip_addr(s, id);
    let sec = format!("{addr}.recording");
    if !Section::new(Caption::keyed("recording", tr("voice.title").text)).addr(&sec).show(ui).open {
        return;
    }
    ui.push_scope("recording");
    let t = ui.theme;
    let st = s.app.engine.voice.status();
    let running = st.phase != Phase::Idle;
    let mut v = s.audio.voice.clone();
    // input device, count-in, pre-roll
    let names: Vec<(String, String)> = std::iter::once((String::new(), tr("voice.default").text.to_string())).chain(v.seen.lock().devices.iter().map(|d| (d.uid.clone(), d.name.clone()))).collect();
    let items: Vec<Choice> = names.iter().map(|(v, n)| Choice::new(v, n)).collect();
    let mut i = names.iter().position(|n| n.0 == v.device).unwrap_or(0);
    let r = row(ui, tr("voice.input").text);
    Dropdown::new(Caption::keyed("input", tr("voice.input").text), &items).at(r).show(ui, &mut i);
    v.device = names[i].0.clone();
    // which channel of it this track gets
    let words: Vec<String> = std::iter::once(tr("voice.channels_all").text.to_string()).chain((1..=8).map(|n| format!("{n}"))).collect();
    let items: Vec<Choice> = words.iter().map(|w| Choice::new(w, w)).collect();
    let r = row(ui, tr("voice.channel").text);
    let mut ch = own.input as usize;
    Dropdown::new(Caption::keyed("channel", tr("voice.channel").text), &items).at(r).show(ui, &mut ch);
    let words: Vec<String> = COUNTS.iter().map(|n| if *n == 0 { tr("voice.no_count").text.into() } else { trf("voice.beats", &[("n", &n.to_string())]) }).collect();
    let items: Vec<Choice> = words.iter().map(|w| Choice::new(w, w)).collect();
    let r = row(ui, tr("voice.count").text);
    Dropdown::new(Caption::keyed("count", tr("voice.count").text), &items).at(r).show(ui, &mut v.count);
    let words: Vec<String> = PREROLLS.iter().map(|n| trf("voice.seconds", &[("n", &n.to_string())])).collect();
    let items: Vec<Choice> = words.iter().map(|w| Choice::new(w, w)).collect();
    let r = row(ui, tr("voice.preroll").text);
    Dropdown::new(Caption::keyed("preroll", tr("voice.preroll").text), &items).at(r).show(ui, &mut v.preroll);
    let r = row(ui, tr("voice.loop").text);
    let marked = q.mark_in.is_some() && q.mark_out.is_some();
    Toggle::new(Caption::keyed("loop", tr("voice.loop").text)).bare().unavailable((!marked).then(|| tr("voice.loop_marks").text)).at(rect(r.x, r.y, 40.0, r.h)).show(ui, &mut v.looped);
    let (why, ask) = {
        let x = v.seen.lock();
        (x.room, x.permission == Some(Permission::Undetermined))
    };
    let r = row(ui, tr("voice.monitor").text);
    Toggle::new(Caption::keyed("monitor", tr("voice.monitor").text)).bare().unavailable(why).at(rect(r.x, r.y, 40.0, r.h)).show(ui, &mut v.monitor);
    if why.is_some() {
        v.monitor = false;
    }
    if st.feedback_cut {
        let r = row(ui, "");
        ui.draw.text_elided(r, tr("voice.cut").text, T11, t.err, Align::Left, Elide::End);
    }
    // level, state, buttons
    let mut r = ui.alloc_fill(34.0).inset2(10.0, 4.0);
    let rec = r.cut_l(96.0);
    r.cut_l(6.0);
    let hint = problem(s);
    let label = tr(if running { "voice.stop" } else { "voice.start" }).text;
    let mut go = false;
    if ask && !running {
        go |= Button::new(tr("voice.allow").text).at(rect(rec.x, rec.y, 160.0, rec.h)).show(ui).clicked;
        r.cut_l(70.0);
    } else {
        go |= Button::new(label).icon("record").unavailable(hint.filter(|_| !running)).at(rec).show(ui).clicked;
    }
    let mut drop_it = false;
    if running {
        let b = r.cut_l(70.0);
        drop_it = Button::new(tr("voice.cancel").text).at(b).show(ui).clicked;
        r.cut_l(8.0);
        let word = match st.phase {
            Phase::CountIn => "voice.phase_count_in",
            Phase::PreRoll => "voice.phase_pre_roll",
            Phase::Recording => "voice.phase_recording",
            _ => "voice.phase_finishing",
        };
        let text = if st.phase == Phase::Recording && st.passes > 0 {
            num!("{}  {:.1} s  ×{}", tr(word).text, -st.to_go, st.passes + 1)
        } else if st.phase == Phase::Recording {
            num!("{}  {:.1} s", tr(word).text, -st.to_go)
        } else { format!("{}  {:.0}", tr(word).text, st.to_go.max(0.0).ceil()) };
        ui.draw.text_elided(r, &text, T11.weight(600), if st.phase == Phase::Recording { t.err } else { t.text_1 }, Align::Left, Elide::End);
    } else if let Some(w) = hint {
        ui.draw.text_elided(r, w, T11, t.text_3, Align::Left, Elide::End);
    }
    let lv = [v.level[0].level, v.level[1].level];
    let m = ui.alloc_fill(14.0).inset2(10.0, 3.0);
    ui.draw.rect(m, t.bg_scope);
    let peak = lv[0].peak.max(lv[1].peak);
    let w = ((peak + 60.0) / 60.0).clamp(0.0, 1.0) * m.w;
    ui.draw.rect(rect(m.x, m.y, w, m.h), if peak > -1.0 { t.meter_clip } else { t.meter_lo });
    // prompter text
    let text = v.text.take().filter(|x| x.0 == q.id).map_or_else(|| q.script.clone(), |x| x.1);
    let mut edit = text.clone();
    let r = row(ui, tr("voice.script").text);
    let _ = r;
    let b = ui.alloc_fill(96.0).inset2(10.0, 2.0);
    let e = TextField::new(Caption::keyed("script", tr("voice.script").text)).multiline(80.0, 160.0).placeholder(tr("voice.script_hint").text).at(b).show(ui, &mut edit);
    let mut keep = None;
    if e.ended || e.focus_lost {
        if edit != q.script && !e.cancelled {
            keep = Some(edit.clone());
        }
    } else if edit != q.script {
        v.text = Some((q.id, edit.clone()));
    }
    // takes
    let list = takes::takes(&s.f.p, q.id, id);
    let under = q.track(id).and_then(|t| t.at(s.f.t).map(|x| x.1.clone()));
    if let (Some(c), false) = (&under, list.is_empty()) {
        let names: Vec<(String, String)> = list.iter().map(|(m, n, _)| (format!("media:{m}"), trf("voice.take", &[("n", &n.to_string())]))).collect();
        if let Some(was) = list.iter().position(|x| x.0 == c.media) {
            let items: Vec<Choice> = names.iter().map(|(v, n)| Choice::new(v, n)).collect();
            let mut i = was;
            let r = row(ui, tr("voice.takes").text);
            Dropdown::new(Caption::keyed("takes", tr("voice.takes").text), &items).at(r).show(ui, &mut i);
            if i != was {
                s.run(ui, "audio_record", json!({"op": "use", "clip": format!("clip:{}", c.id), "media": names[i].0}));
            }
        }
    }
    ui.space(4.0);
    ui.pop_scope();
    s.audio.voice = v;
    if ch != own.input as usize {
        let ids: Vec<Id> = s.audio.voice.armed.iter().map(|x| x.track).collect();
        let inputs = s.audio.voice.armed.iter().map(|x| if x.track == id { ch as u32 } else { x.input }).collect();
        put(s, ui, &ids, Some(inputs));
    }
    if let Some(x) = keep {
        s.run(ui, "audio_record", json!({"op": "script", "text": x}));
    }
    if drop_it {
        s.run(ui, "audio_record", json!({"op": "cancel"}));
    } else if go {
        toggle(s, ui);
    }
}
fn streamer(ui: &mut Ui, s: &Session, st: &takes::Status, area: Rect) {
    let flash = s.seq().map_or(0.08, |q| 2.0 * q.rate.frame_dur().secs());
    let t = ui.theme;
    if st.lead > 0.0 && st.to_go > 0.0 && st.to_go <= st.lead && matches!(st.phase, Phase::CountIn | Phase::PreRoll) {
        let w = (area.w * 0.012).clamp(4.0, 12.0);
        let x = area.x + (area.w - w) * (1.0 - st.to_go / st.lead) as f32;
        let bar = rect(x, area.y, w, area.h);
        ui.draw.rect(bar, t.warn);
        ui.node(pn_ui::prelude::Id::NONE, "streamer", bar, Role::Image, &tr("voice.streamer").text, |_| {});
    } else if st.lead > 0.0 && st.to_go <= 0.0 && st.to_go > -flash {
        let r = (area.w.min(area.h) * 0.08).max(12.0);
        let dot = rect(area.cx() - r, area.cy() - r, 2.0 * r, 2.0 * r);
        ui.draw.circle(dot.center(), r, t.text_1);
        ui.node(pn_ui::prelude::Id::NONE, "punch", dot, Role::Image, &tr("voice.punch").text, |_| {});
    }
}
/// Over the picture while it records: the line to speak, the next one, the count; over the count-in a streamer crosses the picture from the left and
/// reaches the right edge at the punch in, where a punch flashes for two frames (as ADR has them).
pub fn prompter(ui: &mut Ui, s: &Session, area: Rect) {
    let st = s.app.engine.voice.status();
    if st.phase == Phase::Idle {
        return;
    }
    streamer(ui, s, &st, area);
    let Some(q) = s.seq() else { return };
    let t = ui.theme;
    let lines = takes::script(q);
    let now = takes::current(&lines, s.f.t);
    let h = (area.h * 0.3).clamp(60.0, 220.0);
    let b = rect(area.x, area.b() - h, area.w, h);
    ui.draw.push_alpha(0.82);
    ui.draw.rect(b, t.bg_scope);
    ui.draw.pop_alpha();
    let mut r = b.inset2(16.0, 10.0);
    let head = r.cut_t(18.0);
    let text = match st.phase {
        Phase::Recording => num!("● {:.1} s", -st.to_go),
        _ => format!("{}", st.to_go.max(0.0).ceil()),
    };
    let text = if st.by.is_empty() { text } else { format!("{text}  {}", trf("agent.records", &[("who", &st.by)])) };
    ui.draw.text_in(head, &text, T11.weight(600), if st.phase == Phase::Recording { t.err } else { t.warn }, Align::Left);
    let from = now.unwrap_or(0);
    // what is to be spoken, for who cannot see it
    ui.node(pn_ui::prelude::Id::NONE, "prompter", b, Role::Text, lines.get(from).map_or("", |l| l.text.as_str()), |_| {});
    for (k, l) in lines.iter().enumerate().skip(from).take(3) {
        let on = Some(k) == now || now.is_none() && k == 0;
        let line = r.cut_t(if on { 30.0 } else { 24.0 });
        ui.draw.text_elided(line, &l.text, if on { T20 } else { T13 }, if on { t.text_1 } else { t.text_3 }, Align::Left, Elide::End);
    }
}
