//! The question for what macOS has to give (`pn_commands::permit`): speech recognition, a language of it. It stands in the middle of the window, whoever began what needs
//! it; what the assistant began is asked in its column, like everything else that it asks for. The person alone answers it.
use crate::agent;
use crate::session::Session;
use parking_lot::{Condvar, Mutex};
use pn_base::{Result, bail, rect};
use pn_commands::permit::{Lack, Want};
use pn_ui::i18n::{Entry, pick, trf};
use pn_ui::prelude::*;
use std::time::{Duration, Instant};

pub const STRINGS: &[Entry] = &[
    ("permit.t_ask", "Allow speech recognition?", "允许语音识别？"),
    ("permit.t_off", "Speech recognition is off for Pounce", "Pounce 的语音识别未开启"),
    ("permit.t_language", "{l} is not on this Mac", "本机没有安装{l}"),
    ("permit.wants", "{who} wants to turn {what} into text, which needs speech recognition. The sound is processed only on this Mac.", "{who} 想把{what}转成文字，需要语音识别权限。声音只在这台 Mac 上处理。"),
    ("permit.you", "Turning {what} into text needs speech recognition. The sound is processed only on this Mac.", "把{what}转成文字需要语音识别权限。声音只在这台 Mac 上处理。"),
    ("permit.then", "After Allow, macOS asks once more.", "按“允许”后，macOS 会再确认一次。"),
    ("permit.off", "It was refused before. Switch Pounce on in System Settings › Privacy & Security › Speech Recognition.", "之前已被拒绝。请在系统设置 › 隐私与安全性 › 语音识别中打开 Pounce。"),
    ("permit.forbidden", "Whoever manages this Mac, or Screen Time, forbids it.", "此 Mac 的管理员或“屏幕使用时间”禁止使用语音识别。"),
    ("permit.wants_l", "{who} wants to turn {what} into text in {l}, which is not installed on this Mac.", "{who} 想把{what}按{l}转成文字，但这台 Mac 没有安装这种语言。"),
    ("permit.you_l", "Turning {what} into text in {l} needs that language, which is not installed on this Mac.", "把{what}按{l}转成文字需要这种语言，这台 Mac 还没有安装。"),
    ("permit.get", "Open System Settings › Keyboard › Dictation, switch Dictation on, click Edit beside Languages and choose {l}. macOS then downloads it.", "打开系统设置 › 键盘 › 听写，开启听写，点按“语言”旁的“编辑”，选择{l}，macOS 会随后下载。"),
    ("permit.instead", "Installed, and could be used instead: {list}.", "已安装、可以改用的语言：{list}。"),
    ("permit.one", "“{name}”", "“{name}”"),
    ("permit.many", "{n} recordings", "这 {n} 段素材"),
    ("permit.settings", "Open System Settings", "打开系统设置"),
    ("permit.allow", "Allow", "允许"),
    ("permit.not_now", "Not now", "暂不"),
];
/// What the person said to it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// macOS may ask.
    Yes,
    NotNow,
    /// They have opened System Settings.
    Settings,
}
struct One {
    id: u64,
    key: String,
    want: Want,
    /// Kept until Pounce quits: what was answered is not asked again, except when the person themselves begins something that needs it.
    said: Option<Said>,
    waiting: usize,
    at: Instant,
}
/// What is asked for, and what was answered.
#[derive(Default)]
pub struct Permits {
    m: Mutex<Vec<One>>,
    cv: Condvar,
}
/// Numbers of these questions: none of an agent's (`agent::Request`).
const IDS: u64 = 1 << 40;
/// How long a call of an agent waits (it is a job meanwhile) before it is told to come back, and how long the question stands after that.
const PATIENCE: Duration = Duration::from_secs(120);
const STANDS: Duration = Duration::from_secs(300);
/// A question that has just come is not answered by what was meant for something else.
const FRESH: f64 = 0.6;
fn refusal(said: Said, w: &Want) -> String {
    let what = w.lack.en();
    match said {
        Said::Settings => format!("the person at this Mac was asked for {what} and has opened System Settings to see to it; it is not there yet. Call again when they say that it is"),
        _ if w.lack == Lack::Refused => format!("the person at this Mac was asked for {what} and macOS does not allow it (System Settings › Privacy & Security › Speech Recognition). They are not asked again until Pounce is opened again; do not try again unless they ask for it"),
        _ => format!("the person at this Mac was asked for {what} and said not now. They are not asked again until Pounce is opened again; they can still transcribe or allow it themselves (Browser, Transcript). Do not try again unless they ask for it"),
    }
}
/// An error that the person has caused by saying no to their own question: nobody has to tell them.
pub const OWN_NO: &str = "cancelled: not now";
impl Permits {
    /// Questions that wait, oldest first.
    pub fn open(&self) -> Vec<(u64, Want)> {
        let m = self.m.lock();
        m.iter().filter(|o| o.said.is_none() && (o.waiting > 0 || o.at.elapsed() < STANDS)).map(|o| (o.id, o.want.clone())).collect()
    }
    pub fn say(&self, id: u64, said: Said) {
        if let Some(o) = self.m.lock().iter_mut().find(|o| o.id == id) {
            o.said = Some(said)
        }
        self.cv.notify_all();
    }
    /// macOS has its answer.
    pub fn look(&self) {
        self.cv.notify_all();
    }
    /// Asks, unless it was asked already, and waits for the answer. Ok: macOS has decided.
    pub fn ask(&self, w: &Want, wait: bool, wake: &dyn Fn(), cancelled: &(dyn Fn() -> bool + Sync)) -> Result<()> {
        let (key, own) = (w.lack.key(), w.who.is_empty());
        let asks = || pn_speech::recogniser().access() == pn_speech::Access::NotAsked;
        let mut m = self.m.lock();
        let i = m.iter().position(|o| o.key == key).unwrap_or_else(|| {
            let id = IDS + m.iter().map(|o| o.id - IDS + 1).max().unwrap_or(0);
            m.push(One { id, key: key.clone(), want: w.clone(), said: None, waiting: 0, at: Instant::now() });
            m.len() - 1
        });
        let o = &mut m[i];
        match o.said {
            // (by their own hand: as often as they like)
            Some(_) if own => (o.said, o.want) = (None, w.clone()),
            // (macOS is asking)
            Some(Said::Yes) if asks() => {}
            Some(said) => bail!("{}", refusal(said, w)),
            None if own || o.waiting == 0 => o.want = w.clone(),
            None => {}
        }
        o.waiting += 1;
        o.at = Instant::now();
        wake();
        let end = Instant::now() + PATIENCE;
        let r = loop {
            match m[i].said {
                Some(Said::Yes) if !asks() => break Ok(()),
                Some(Said::NotNow | Said::Settings) if own => break Err(OWN_NO.to_string()),
                Some(said @ (Said::NotNow | Said::Settings)) => break Err(refusal(said, w)),
                _ => {}
            }
            if !wait || !own && Instant::now() >= end {
                let what = w.lack.en();
                break Err(format!("the person at this Mac is being asked for {what}, in the window of Pounce. Tell them what it is for, then repeat the same call"));
            }
            self.cv.wait_for(&mut m, Duration::from_millis(200));
            // (it may rest there, and the window must not)
            drop(m);
            let stop = cancelled();
            m = self.m.lock();
            if stop {
                break Err("cancelled while the person was asked".into());
            }
        };
        m[i].waiting -= 1;
        if r.as_ref().is_err_and(|e| e.starts_with("cancelled")) && m[i].waiting == 0 && m[i].said.is_none() {
            // (nobody wants it any more)
            m[i].at = Instant::now().checked_sub(STANDS).unwrap_or(m[i].at)
        }
        r.map_err(|e| pn_base::anyhow!("{e}"))
    }
}
// ------------------------------------------------------------------ in words
/// The question, what it is about, and the word for going on.
pub struct Words {
    pub title: String,
    pub body: String,
    pub yes: &'static str,
}
/// One by its name, several by how many they are.
pub fn recordings(names: &[String]) -> String {
    match names {
        [one] => trf("permit.one", &[("name", &pn_base::plain::shown(one))]),
        l => trf("permit.many", &[("n", &l.len().to_string())]),
    }
}
pub fn words(w: &Want) -> Words {
    let what = recordings(&w.what);
    let who = agent::who(&w.who);
    let name = |l: &pn_speech::Language| pick(&l.en, &l.zh).to_string();
    let l = if let Lack::Language { missing, .. } = &w.lack { name(missing) } else { String::new() };
    let of = |key: &'static str| trf(key, &[("who", &who), ("what", &what), ("l", &l)]);
    let by = |you, them| of(if w.who.is_empty() { you } else { them });
    let speech = by("permit.you", "permit.wants");
    let settings = tr("permit.settings").text;
    match &w.lack {
        Lack::NotAsked => Words { title: of("permit.t_ask"), body: format!("{speech}\n{}", tr("permit.then").text), yes: tr("permit.allow").text },
        Lack::Refused => Words { title: of("permit.t_off"), body: format!("{speech}\n{}", tr("permit.off").text), yes: settings },
        Lack::Restricted => Words { title: of("permit.t_off"), body: format!("{speech}\n{}", tr("permit.forbidden").text), yes: settings },
        Lack::Language { instead, .. } => {
            let mut body = format!("{}\n{}", by("permit.you_l", "permit.wants_l"), of("permit.get"));
            if !instead.is_empty() {
                let list = instead.iter().map(name).collect::<Vec<_>>().join(pick(", ", "、"));
                body += &format!("\n{}", trf("permit.instead", &[("list", &list)]))
            }
            Words { title: of("permit.t_language"), body, yes: settings }
        }
    }
}
/// The person goes on: macOS asks, or System Settings opens where it is seen to.
fn go_on(s: &mut Session, ui: &mut Ui, id: u64, w: &Want) {
    match &w.lack {
        Lack::NotAsked => {
            s.agent.permits.say(id, Said::Yes);
            let desk = s.agent.clone();
            if let Err(e) = crate::verbs::speech::ask_system(ui, move || desk.permits.look()) {
                s.agent.permits.say(id, Said::NotNow);
                s.toast(ui, Toast::new(ToastKind::Error, format!("{e:#}")))
            }
        }
        Lack::Language { .. } => {
            ui.plat.open_url("x-apple.systempreferences:com.apple.Keyboard-Settings.extension?Dictation");
            s.agent.permits.say(id, Said::Settings)
        }
        _ => {
            ui.plat.open_url("x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_SpeechRecognition");
            s.agent.permits.say(id, Said::Settings)
        }
    }
    ui.relayout()
}
/// Nothing is answered by the hand of an agent, nor by what a control or a macro presses.
fn theirs(s: &Session, ui: &mut Ui) -> bool {
    if s.driven {
        ui.held_back("the person at this Mac says what Pounce may use, not an agent's gestures")
    }
    !s.driven
}
#[derive(Default)]
struct Seen {
    id: u64,
    since: f64,
}
/// In the middle of the window: the first that stands nowhere else there. After everything else was drawn.
pub fn question(s: &mut Session, ui: &mut Ui) {
    let first = s.agent.permits.open().into_iter().find(|q| !s.win.permits.contains(&q.0));
    let state = Id::new("permit.seen");
    let Some((id, w)) = first.filter(|_| s.win.ask.is_empty()) else {
        ui.remove_state::<Seen>(state);
        return;
    };
    let now = ui.time();
    let fresh = ui.state::<Seen>(state).id != id;
    // (not into what they hold in their hand)
    if fresh && ui.pointer_busy() {
        return ui.repaint_after(0.2);
    }
    if fresh {
        *ui.state::<Seen>(state) = Seen { id, since: now }
    }
    s.win.asked = true;
    let t = words(&w);
    let a = Question::new("permit", &t.title, &t.body, tr("permit.not_now"), Caption::keyed("permit.yes", t.yes)).gives().show(ui);
    if a == Answer::None || now - ui.state::<Seen>(state).since < FRESH || !theirs(s, ui) {
        return;
    }
    match a {
        Answer::Proceed => go_on(s, ui, id, &w),
        _ => s.agent.permits.say(id, Said::NotNow),
    }
    ui.relayout()
}
/// As one of the cards of an agent's requests: in the assistant's column, in the panel Agent.
pub fn card(s: &mut Session, ui: &mut Ui, id: u64, w: &Want) {
    s.win.asked = true;
    s.win.permits.push(id);
    let t = ui.theme;
    let x = words(w);
    let wide = ui.avail().w - 20.0;
    let (title, body) = (ui.draw.text.wrap(&x.title, T11.weight(600), wide).height, ui.draw.text.wrap(&x.body, T11, wide).height);
    let r = ui.alloc_fill(8.0 + title + 4.0 + body + 8.0 + 22.0 + 8.0);
    ui.draw.rrect(r, R4, t.bg_sel_dim);
    ui.draw.rect(rect(r.x, r.y + 4.0, 2.0, r.h - 8.0), t.warn);
    let mut b = r.inset2(10.0, 8.0);
    ui.push_scope(("permit", id));
    let l = b.cut_t(title);
    ui.draw.text_wrapped(l, &x.title, T11.weight(600), t.text_1, Align::Left, 0);
    ui.node(Id::NONE, "title", l, Role::Text, &x.title, |_| {});
    b.cut_t(4.0);
    let l = b.cut_t(body);
    ui.draw.text_wrapped(l, &x.body, T11, t.text_2, Align::Left, 0);
    ui.node(Id::NONE, "body", l, Role::Text, &x.body, |_| {});
    ui.row_in(b.bottom_strip(22.0), |ui| {
        if Button::new(Caption::keyed("permit.yes", x.yes)).show(ui).clicked && theirs(s, ui) {
            go_on(s, ui, id, w)
        }
        if Button::new(tr("permit.not_now")).ghost().show(ui).clicked && theirs(s, ui) {
            s.agent.permits.say(id, Said::NotNow);
            ui.relayout()
        }
    });
    ui.pop_scope();
    ui.space(6.0)
}
