//! Sound in the interface: what every audio panel shares (levels of this frame, loudness, automation, monitoring) and the editors of strips,
//! equaliser and dynamics.
pub mod dynamics;
pub mod eq;
pub mod field;
pub mod foley;
pub mod eq_line;
pub mod lanes;
pub mod loud;
pub mod produce;
pub mod pull;
pub mod routing;
pub mod section;
pub mod strip;
pub mod surround;
pub mod units;
pub mod voice;
pub mod switch;

use crate::objects::*;
use crate::session::Session;
use pn_audio::{BusMeter, MeterFrame, loudness::LoudnessStats};
use pn_base::*;
use pn_model::*;
use pn_ui::i18n::Entry;
use pn_ui::prelude::{Ballistics, Choice, Level, Menu, Ui, tr};
use std::collections::{HashMap, VecDeque};

pub const STRINGS: &[Entry] = &[
    ("audio.main", "Main", "主输出"),
    ("audio.mute", "Mute", "静音"),
    ("audio.solo", "Solo", "独奏"),
    ("audio.arm", "Arm", "录音准备"),
    ("audio.read", "Read", "读"),
    ("audio.touch", "Touch", "触"),
    ("audio.latch", "Latch", "锁"),
    ("audio.write", "Write", "写"),
    ("audio.trim", "Trim", "微调"),
    ("audio.repeats", "Its keyframes repeat: a move cannot be written over what they repeat", "关键帧设了循环，不能在循环的部分上写入"),
    ("audio.listen", "Listen", "监听方式"),
    ("audio.source", "Listen to", "监听来源"),
    ("audio.speakers", "Speakers", "音箱"),
    ("audio.speakers_settings", "As in the settings", "按设置"),
    ("audio.reference", "Reference level", "参考电平"),
    ("audio.binaural", "Sound fields binaural", "声场双耳监听"),
    ("audio.follow_head", "Turn with the head", "随头部转动"),
    ("audio.head", "Head", "头部方向"),
    ("audio.head_front", "To the front", "朝前"),
    ("audio.head_left", "Turned 90° left", "向左转 90°"),
    ("audio.head_right", "Turned 90° right", "向右转 90°"),
    ("audio.head_back", "Turned around", "向后"),
    ("audio.binaural_first", "Only while sound fields are heard binaurally", "仅在声场双耳监听时可用"),
    ("audio.head_not_app", "Only the application may ask for the motion of headphones", "只有应用程序可以获取耳机的运动"),
    ("audio.head_denied", "macOS refuses motion data: System Settings › Privacy & Security", "macOS 拒绝提供运动数据：系统设置 › 隐私与安全性"),
    ("audio.head_none", "No headphones that report their motion are connected", "未连接能报告运动的耳机"),
    ("audio.signal", "Test signal", "测试信号"),
    ("audio.signal_off", "Off", "关"),
    ("audio.signal_tone", "Tone", "正弦音"),
    ("audio.signal_pink", "Pink noise", "粉噪"),
    ("audio.signal_white", "White noise", "白噪"),
    ("audio.signal_beep", "Beeps", "嘀声"),
    ("audio.linked", "Linked controls", "联动控件"),
    ("audio.side", "Side", "侧"),
    ("audio.swap", "Sides exchanged", "左右交换"),
    ("audio.units", "Audio Units", "音频单元"),
    ("audio.units_say", "Programs of other makers: may connect to the network", "其他厂商的程序：可能自行联网"),
    ("audio.missing_unit", "Plug-in is not here", "插件不可用"),
    ("audio.vst3", "VST3 plug-ins", "VST3 插件"),
    ("audio.vst3_instruments", "Instruments", "乐器"),
    ("audio.vst3_empty", "No VST3 plug-ins", "没有 VST3 插件"),
    ("audio.vst3_none", "None found: Look for plug-ins searches the VST3 folders", "未找到：“查找插件”会搜索 VST3 文件夹"),
    ("audio.vst3_scan", "Look for plug-ins", "查找插件"),
    ("audio.blocked_unit", "Blocked: it crashed or failed", "已屏蔽：曾崩溃或出错"),
    ("audio.mode", "Automation", "自动化"),
    ("audio.stereo", "Stereo", "立体声"),
    ("audio.left", "Left", "左"),
    ("audio.right", "Right", "右"),
    ("audio.mono", "Mono", "单声道"),
    ("audio.channel", "Channel {n}", "声道 {n}"),
    ("audio.channels", "Channels", "声道"),
    ("audio.no_clips", "The track has no clips yet", "轨道上还没有片段"),
    ("audio.no_record", "Recording is not available: the audio engine has no input yet", "无法录音：音频引擎还没有输入"),
    ("audio.no_bus", "Buses are not available: the project has tracks and one main output", "无法添加总线：项目只有轨道和一个主输出"),
    ("audio.no_audio_track", "There is no audio track", "没有音频轨道"),
    ("audio.no_field", "No recording of a sound field is on the timeline; the Inspector of a medium says what it is (Audio › Sound field)", "时间线上没有声场录音；可在素材检查器中说明它是什么（音频 › 声场）"),
    ("audio.no_timeline", "Open a timeline first", "先打开一条时间线"),
    ("audio.not_said", "Choose one clip that was said from a text", "请选择一个由文字说出的片段"),
    ("audio.eq", "Equaliser", "均衡器"),
    ("audio.compressor", "Compressor", "压缩器"),
    ("audio.gate", "Gate", "噪声门"),
    ("audio.limiter", "Limiter", "限幅器"),
    ("audio.ducking", "Ducking", "闪避"),
    ("audio.fader", "Fader", "推子"),
    ("audio.inserts", "Inserts", "插入效果"),
    ("audio.add_insert", "Add effect", "添加特效"),
    ("audio.gr", "Gain reduction", "增益衰减"),
    ("audio.phase", "Phase correlation", "相位相关"),
];
/// Automation of a track: what happens when its fader or pan is moved during playback (C-37).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Read,
    Touch,
    Latch,
    Write,
    Trim,
}
impl Mode {
    pub const ALL: [Mode; 5] = [Mode::Read, Mode::Touch, Mode::Latch, Mode::Write, Mode::Trim];
    fn of(m: AutoMode) -> Mode {
        Mode::ALL[m as usize]
    }
    pub fn id(self) -> &'static str {
        ["read", "touch", "latch", "write", "trim"][self as usize]
    }
    pub fn name(self) -> &'static str {
        tr(["audio.read", "audio.touch", "audio.latch", "audio.write", "audio.trim"][self as usize]).text
    }
}
/// Levels of one strip as they are shown.
#[derive(Clone, Debug, Default)]
pub struct Levels {
    pub ch: [Ballistics; 2],
    /// Gain reductions in dB ≥ 0, with the fall of a meter.
    pub gate: f32,
    pub comp: f32,
    pub limit: f32,
    pub duck: f32,
    /// Highest reduction of the last 1.5 s.
    pub held: f32,
    held_at: f64,
    /// Output peak of the last frames: (time, dB).
    pub trail: VecDeque<(f64, f32)>,
    /// Ducking of the last 5 s: (time, dB).
    pub ducks: VecDeque<(f64, f32)>,
}
impl Levels {
    /// Total gain reduction of the strip's dynamics.
    pub fn reduction(&self) -> f32 {
        self.gate + self.comp + self.limit + self.duck
    }
    pub fn peak(&self) -> f32 {
        self.ch[0].level.peak.max(self.ch[1].level.peak)
    }
    pub fn hold(&self) -> f32 {
        self.ch[0].level.hold.max(self.ch[1].level.hold)
    }
    pub fn over(&self) -> bool {
        self.ch.iter().any(|c| c.level.over)
    }
    pub fn clear(&mut self) {
        self.ch.iter_mut().for_each(Ballistics::clear)
    }
    pub fn levels(&self) -> [Level; 2] {
        [self.ch[0].level, self.ch[1].level]
    }
    /// True while something still moves.
    fn feed(&mut self, b: &BusMeter, tp: Option<[f32; 2]>, limit: f32, now: f64, dt: f32) -> bool {
        let mut moving = false;
        for (i, c) in self.ch.iter_mut().enumerate() {
            let p = db(b.peak[i]);
            let t = tp.map(|t| db(t[i]));
            moving |= c.feed(p, db(b.rms[i]), t, p >= 0.0 || t.is_some_and(|t| t > limit), dt);
        }
        let fall = |v: &mut f32, x: f32| {
            *v = if x >= *v { x } else { (*v - 24.0 * dt).max(x) };
            *v
        };
        let (g, c, l, d) = (fall(&mut self.gate, b.gate), fall(&mut self.comp, b.comp), fall(&mut self.limit, b.limit), fall(&mut self.duck, b.duck));
        let sum = g + c + l + d;
        if sum >= self.held || now - self.held_at > 1.5 {
            self.held = sum;
            self.held_at = now;
        }
        let p = db(b.peak[0].max(b.peak[1]));
        if p > -70.0 || !self.trail.is_empty() {
            self.trail.push_back((now, p));
            while self.trail.front().is_some_and(|x| now - x.0 > 0.3) {
                self.trail.pop_front();
            }
        }
        if b.duck > 0.01 || !self.ducks.is_empty() {
            self.ducks.push_back((now, b.duck));
            while self.ducks.front().is_some_and(|x| now - x.0 > 5.0) {
                self.ducks.pop_front();
            }
        }
        moving || sum > 0.05
    }
}
pub fn db(x: f32) -> f32 {
    if x <= 1e-6 { -120.0 } else { 20.0 * x.log10() }
}
/// "−12.4"; "−∞" for silence.
pub fn db_text(v: f32, digits: usize) -> String {
    if v <= -70.0 {
        return "−∞".into();
    }
    pn_ui::num!("{v:.digits$}").replace('-', "−")
}
/// Shared by the mixer, the loudness panel, the meters and the sections of the Inspector.
#[derive(Default)]
pub struct State {
    frame: u64,
    /// Levels instead of the player's (tests, pictures).
    pub inject: Option<MeterFrame>,
    pub tracks: HashMap<Id, Levels>,
    pub main: Levels,
    /// All channels of a main output of more than two (`main` is the stereo that is made of them).
    pub bed: surround::Bed,
    pub loudness: LoudnessStats,
    pub correlation: f32,
    /// Loudness of what was played and of the last offline measurement.
    pub loud: loud::Loud,
    modes: HashMap<Id, Mode>,
    pub writer: lanes::Writer,
    pub units: units::State,
    /// Extra automation lanes shown under tracks, by parameter id.
    pub shown: HashMap<Id, Vec<&'static str>>,
    /// Monitoring (never part of the mix), as the player has it.
    pub monitor: Monitor,
    pub voice: voice::Voice,
    pub foley: foley::Foley,
    pub spectrum: eq::Spectrum,
    pub field: field::Field,
    /// A field mix that waits for the file it is written into: as what (ambix, 5.1.4, 7.1.4), and the answer of the save panel.
    pub field_mix: Option<(&'static str, pn_ui::prelude::Ticket<Option<std::path::PathBuf>>)>,
    /// Whether the open timeline has a recording of a sound field, of the project that it was looked for in.
    pub field_seen: Option<(std::sync::Weak<pn_model::Project>, pn_base::Id, bool)>,
    /// Band that is auditioned: (strip address, band).
    pub audition: Option<(String, usize)>,
}
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Monitor {
    pub mute: bool,
    pub dim: bool,
}
impl Monitor {
    /// dimming is by so much, dB
    pub const DIM: f32 = -20.0;
}
impl State {
    /// Automation mode of a track or bus (a part of the project), 0 = main (of this session).
    pub fn mode(&self, id: Id) -> Mode {
        self.modes.get(&id).copied().unwrap_or_default()
    }
    pub fn set_main_mode(&mut self, m: Mode) {
        self.modes.insert(0, m);
    }
    pub fn levels(&self, id: Id) -> Option<&Levels> {
        if id == 0 { Some(&self.main) } else { self.tracks.get(&id) }
    }
    pub fn levels_mut(&mut self, id: Id) -> &mut Levels {
        if id == 0 { &mut self.main } else { self.tracks.entry(id).or_default() }
    }
}
/// Once per frame, before the panels.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    if s.audio.frame == ui.frame_no() {
        return;
    }
    let mut st = std::mem::take(&mut s.audio);
    st.frame = ui.frame_no();
    if let Some(p) = s.app.engine.sound.opened() {
        let l = p.listen();
        st.monitor = Monitor { mute: l.mute(), dim: l.dim() < 1.0 };
    }
    let playing = s.f.playing || s.app.engine.source.is_playing();
    let live = playing || s.app.engine.sound.opened().is_some_and(|p| p.is_playing());
    let m = match &st.inject {
        Some(m) => m.clone(),
        None if live => s.app.engine.sound.meters(),
        None => MeterFrame { correlation: 0.0, loudness: st.loudness, ..Default::default() },
    };
    let (now, dt) = (ui.time(), ui.dt());
    let limit = s.seq().map_or(-1.0, |q| q.master.float(schemas::track_audio(), "lim_ceiling", s.f.t));
    let mut moving = st.main.feed(&m.master, Some(m.true_peak), limit.max(-1.0), now, dt);
    let main_format = s.seq().map(|q| q.main_format).unwrap_or_default();
    moving |= st.bed.feed(main_format, &m.bed, limit.max(-1.0), dt);
    let ids: Vec<Id> = s.seq().map(|q| q.audio.iter().map(|t| t.id).chain(q.buses.iter().map(|b| b.id)).collect()).unwrap_or_default();
    for (id, mode) in s.seq().into_iter().flat_map(|q| q.feeds().map(|(i, f)| (i, Mode::of(f.auto))).collect::<Vec<_>>()) {
        st.modes.insert(id, mode);
    }
    st.modes.retain(|i, _| *i == 0 || ids.contains(i));
    for id in &ids {
        let b = m.tracks.iter().chain(&m.buses).find(|t| t.track == *id).map(|t| t.bus).unwrap_or_default();
        moving |= st.tracks.entry(*id).or_default().feed(&b, None, 0.0, now, dt);
    }
    st.tracks.retain(|i, _| ids.contains(i));
    if live || st.inject.is_some() {
        st.loudness = m.loudness;
        st.correlation = m.correlation;
        if s.f.playing || st.inject.is_some() {
            st.loud.heard(s.f.t.secs(), &m);
        }
    }
    s.audio = st;
    voice::frame(s, ui);
    lanes::frame(s, ui);
    units::frame(s, ui);
    loud::frame(s, ui);
    if moving {
        ui.repaint();
    }
}
/// What only the listener hears of the output.
pub fn listening(s: &Session) -> pn_audio::listen::ListenMode {
    s.app.engine.sound.opened().map(|p| p.listen().mode()).unwrap_or_default()
}
pub fn listen_name(m: pn_audio::listen::ListenMode) -> &'static str {
    tr(["audio.stereo", "audio.mono", "audio.left", "audio.right", "audio.side", "audio.swap"][m as usize]).text
}
/// What is not as usual in what only the listener hears, in words: nobody forgets that it is so.
pub fn listening_words(s: &Session) -> Option<String> {
    let p = s.app.engine.sound.opened()?;
    let l = p.listen();
    let g = l.generator();
    if g.signal != pn_audio::listen::Signal::Off {
        return Some(signal_name(g.signal).into());
    }
    if let Some(b) = s.seq().and_then(|q| q.bus(p.listens_at())) {
        return Some(if b.name.is_empty() { s.seq().map(|q| q.bus_label(b.id)).unwrap_or_default() } else { b.name.clone() });
    }
    if l.mode() != Default::default() {
        return Some(listen_name(l.mode()).into());
    }
    (l.at_reference() || l.level() != 0.0).then(|| format!("{} dB", db_text(if l.at_reference() { l.reference() } else { l.level() }, 1)))
}
pub fn signal_name(m: pn_audio::listen::Signal) -> &'static str {
    tr(["audio.signal_off", "audio.signal_tone", "audio.signal_pink", "audio.signal_white", "audio.signal_beep"][m as usize]).text
}
/// The control room as a menu: what is heard, on which loudspeakers, the reference level, test signals.
pub fn room_menu(s: &Session, m: Menu) -> Menu {
    let p = s.app.engine.sound.opened();
    let l = p.map(|p| p.listen());
    let q = s.seq();
    let mut items = vec![("source:main".to_string(), tr("audio.main").text.to_string())];
    items.extend(q.into_iter().flat_map(|q| q.buses.iter().map(|b| (format!("source:bus:{}", b.id), routing::bus_name(q, b.id)))));
    let at = p.map_or(0, |p| p.listens_at());
    let cur = q.and_then(|q| q.buses.iter().position(|b| b.id == at)).map_or(0, |i| i + 1);
    let choices = |v: &[(String, String)], cur: usize| Menu::choices(&v.iter().map(|x| Choice::new(&x.0, &x.1)).collect::<Vec<_>>(), Some(cur));
    let mut m = m.sub(format!("{}##room.source", tr("audio.source").text), choices(&items, cur));
    let room = pn_engine::speakers::room();
    if !room.sets.is_empty() {
        let mut v = vec![("speakers:".to_string(), tr("audio.speakers_settings").text.to_string())];
        v.extend(room.sets.iter().map(|x| (format!("speakers:{}", x.name), x.name.clone())));
        m = m.sub(format!("{}##room.speakers", tr("audio.speakers").text), choices(&v, room.sets.iter().position(|x| x.name == room.used).map_or(0, |i| i + 1)));
    }
    m = m.item("reference", tr("audio.reference").text).checked(l.is_some_and(|l| l.at_reference()));
    // sound fields on headphones, turned with the head where headphones say where it is
    let f = pn_audio::sound_field::monitor();
    m = m.item("binaural", tr("audio.binaural").text).checked(f.binaural);
    m = m.item("follow_head", tr("audio.follow_head").text).checked(f.follow).unavailable((!f.binaural).then(|| tr("audio.binaural_first").text));
    // where the head points when it is not followed
    if f.binaural {
        let turns: Vec<(String, String)> = [(0, "audio.head_front"), (90, "audio.head_left"), (-90, "audio.head_right"), (180, "audio.head_back")].iter().map(|(d, k)| (format!("head:{d}"), tr(k).text.to_string())).collect();
        let cur = [0.0, 90.0, -90.0, 180.0].iter().position(|d: &f64| (d - f.turn[0]).abs() < 0.5 || (d.abs() == 180.0 && f.turn[0].abs() > 179.5));
        m = m.sub(format!("{}##room.head", tr("audio.head").text), Menu::choices(&turns.iter().map(|x| Choice::new(&x.0, &x.1)).collect::<Vec<_>>(), cur));
    }
    let signals: Vec<(String, String)> = pn_audio::listen::SIGNALS.map(|x| (format!("signal:{}", x.id()), signal_name(x).to_string())).into();
    m.sub(format!("{}##room.signal", tr("audio.signal").text), choices(&signals, l.map_or(0, |l| l.generator().signal as usize)))
}
/// One of these was chosen. False: it is none of them.
pub fn room_run(s: &mut Session, ui: &mut Ui, x: &str) -> bool {
    use serde_json::json;
    let args = if let Some(v) = x.strip_prefix("source:") {
        json!({"op": "set", "source": v})
    } else if let Some(v) = x.strip_prefix("speakers:") {
        json!({"op": "speakers_use", "name": v})
    } else if x == "reference" {
        let on = s.app.engine.sound.opened().is_some_and(|p| p.listen().at_reference());
        json!({"op": "set", "at_reference": !on})
    } else if let Some(v) = x.strip_prefix("signal:") {
        json!({"op": "signal", "signal": v})
    } else if let Some(d) = x.strip_prefix("head:").and_then(|d| d.parse::<f64>().ok()) {
        json!({"op": "set", "head": [d, 0.0, 0.0]})
    } else if x == "binaural" {
        json!({"op": "set", "binaural": !pn_audio::sound_field::monitor().binaural})
    } else if x == "follow_head" {
        let on = !pn_audio::sound_field::monitor().follow;
        s.run(ui, "audio_monitor", json!({"op": "set", "follow_head": on}));
        // where the head cannot be followed, why; the turn that is set stays
        use pn_audio::device::head::Tracking::*;
        let why = match pn_audio::sound_field::monitor().tracking {
            NotTheApp => Some("audio.head_not_app"),
            Denied => Some("audio.head_denied"),
            NoHeadphones => Some("audio.head_none"),
            _ => None,
        };
        if let Some(w) = why.filter(|_| on) {
            s.toast(ui, pn_ui::prelude::Toast::new(pn_ui::prelude::ToastKind::Warn, tr(w).text));
        }
        return true;
    } else {
        return false;
    };
    s.run(ui, "audio_monitor", args);
    true
}
/// The audio tracks or the main output that the selection means, in order; strips of the mixer are these objects.
pub fn strips(s: &Session) -> Vec<Obj> {
    let Some(q) = s.seq() else { return vec![] };
    q.audio.iter().map(|t| Obj::Track(t.id)).chain(q.buses.iter().map(|b| Obj::Bus(b.id))).chain([MAIN]).collect()
}
pub const MAIN: Obj = Obj::Bus(0);
/// Id of a strip: the track, 0 = main.
pub fn strip_id(o: &Obj) -> Option<Id> {
    match o {
        Obj::Track(i) => Some(*i),
        Obj::Bus(i) => Some(*i),
        _ => None,
    }
}
/// The object of a strip.
pub fn strip_obj(q: &Sequence, id: Id) -> Obj {
    if id == 0 {
        MAIN
    } else if q.bus(id).is_some() {
        Obj::Bus(id)
    } else {
        Obj::Track(id)
    }
}
/// Parameters, effects and label of a strip.
pub struct Strip<'a> {
    pub id: Id,
    pub set: &'a ParamSet,
    pub fx: &'a [Effect],
    pub track: Option<&'a Track>,
}
pub fn strip<'a>(q: &'a Sequence, id: Id) -> Option<Strip<'a>> {
    if id == 0 {
        return Some(Strip { id, set: &q.master, fx: &q.master_fx, track: None });
    }
    if let Some(b) = q.bus(id) {
        return Some(Strip { id, set: &b.audio, fx: &b.afx, track: None });
    }
    let t = q.audio.iter().find(|t| t.id == id)?;
    Some(Strip { id, set: &t.audio, fx: &t.afx, track: Some(t) })
}
/// A track that is not heard because of its own or another track's state.
pub fn silenced(q: &Sequence, t: &Track) -> Option<bool> {
    if t.muted {
        return Some(true);
    }
    if q.buses.is_empty() && q.vcas.is_empty() {
        return (!t.solo && q.audio.iter().any(|x| x.solo)).then_some(false);
    }
    silenced_in(&Heard::of(q), t)
}
/// The same with what is heard known already.
pub fn silenced_in(h: &Heard, t: &Track) -> Option<bool> {
    if t.muted {
        return Some(true);
    }
    (!h.sounds(t.id)).then_some(false)
}
/// Choices of the channel mode of clips.
pub fn channel_choices() -> [Choice<'static>; 4] {
    [
        Choice::new("stereo", tr("audio.stereo").text).icon("stereo"),
        Choice::new("left", tr("audio.left").text),
        Choice::new("right", tr("audio.right").text),
        Choice::new("mono", tr("audio.mono").text).icon("mono"),
    ]
}
/// The strip that the panels of the selection are about: the selected track or main, else the track of the selected clip's sound.
pub fn target_strip(s: &Session) -> Option<Id> {
    if let Some(id) = s.sel.iter().last().and_then(strip_id) {
        return Some(id);
    }
    if let Some(a) = s.sub.iter().last().and_then(|o| strip_of_addr(s, &s.addr(o))) {
        return Some(a);
    }
    None
}
/// "track:A1.eq" or "track:A1.eq[2]" → id of the strip, 0 for "master.…".
pub fn strip_of_addr(s: &Session, addr: &str) -> Option<Id> {
    let head = addr.split(['.', '[', '@']).next()?;
    if head == "master" {
        return Some(0);
    }
    let q = s.seq()?;
    if let Some(b) = head.strip_prefix("bus:") {
        return b.parse().ok().filter(|i| q.bus(*i).is_some());
    }
    let l = head.strip_prefix("track:")?;
    q.audio.iter().position(|t| l.parse() == Ok(t.id)).map(|i| q.audio[i].id).or_else(|| {
        let n: usize = l.strip_prefix('A')?.parse().ok()?;
        q.audio.get(n.checked_sub(1)?).map(|t| t.id)
    })
}
/// Address of a strip for commands.
pub fn strip_addr(s: &Session, id: Id) -> String {
    s.seq().map_or_else(|| s.addr(&MAIN), |q| s.addr(&strip_obj(q, id)))
}
/// The main meter (C-39): two bars with scale, loudness bar, correlation. Used beside the timeline.
pub fn main_meter(ui: &mut Ui, s: &mut Session, r: pn_base::Rect) {
    use pn_ui::prelude::{Caption, Loudness, Meter};
    frame(s, ui);
    let t = ui.theme;
    let mut b = r.inset2(2.0, 4.0);
    let c = b.cut_b(4.0);
    b.cut_b(3.0);
    let l = s.audio.bars();
    let wide = if l.len() > 2 { ((b.w - 18.0 - 14.0) / l.len() as f32 - 1.0).floor().clamp(3.0, 14.0) } else { 14.0 };
    let lufs = Loudness { momentary: s.audio.loudness.momentary, short: s.audio.loudness.short_term, target: Some(loud::target(s).0) };
    let o = Meter::new(Caption::keyed("main", tr("audio.main").text), &l).bar(wide, if l.len() > 2 { 1.0 } else { 2.0 }).scale().lufs(lufs).show(ui, b);
    if o.clicked {
        s.audio.clear_main();
    }
    // phase correlation, −1 to +1
    let x = s.audio.correlation.clamp(-1.0, 1.0);
    ui.draw.rect(c, t.bg_scope);
    let mid = c.cx();
    let w = x.abs() * c.w * 0.5;
    ui.draw.rect(rect(if x < 0.0 { mid - w } else { mid }, c.y, w, c.h), if x < 0.0 { t.err } else { t.meter_lo });
    ui.draw.vline(mid, c.y, c.h, t.grat_1);
    let cid = ui.make_id("correlation");
    ui.node(cid, "correlation", c, pn_ui::prelude::Role::Meter, tr("audio.phase").text, |n| {
        n.value(pn_ui::num!("{x:.2}"));
        n.min_hit = 4.0;
    });
}
