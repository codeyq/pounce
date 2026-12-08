//! The question for what macOS has to give (`pn_commands::permit`): speech recognition and a language of it, the microphone, cameras, the screen, files in folders that it
//! asks about. It stands in the middle of the window, whoever began what needs it; what the assistant began is asked in its column, like everything else that it asks for.
//! The person alone answers it.
use crate::agent;
use crate::session::Session;
use parking_lot::{Condvar, Mutex};
use pn_base::{Result, bail, rect};
use pn_commands::permit::{Lack, OWN_NO, Place, Thing, Want};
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
    ("permit.unlike", "{what} does not sound like {u}. It is probably in {l}, which is not installed on this Mac.", "{what}听起来不是{u}，可能是{l}，这台 Mac 还没有安装这种语言。"),
    ("permit.get", "Open System Settings › Keyboard › Dictation, switch Dictation on, click Edit beside Languages and choose {l}. macOS then downloads it.", "打开系统设置 › 键盘 › 听写，开启听写，点按“语言”旁的“编辑”，选择{l}，macOS 会随后下载。"),
    ("permit.goes_on", "Pounce goes on by itself when it is there.", "装好后，Pounce 会自动继续。"),
    ("permit.goes_on_p", "Pounce goes on by itself as soon as it may.", "打开后，Pounce 会自动继续。"),
    ("permit.instead", "Installed, and could be used instead: {list}.", "已安装、可以改用的语言：{list}。"),
    ("permit.one", "“{name}”", "“{name}”"),
    ("permit.many", "{n} recordings", "这 {n} 段素材"),
    ("permit.settings", "Open System Settings", "打开系统设置"),
    ("permit.allow", "Allow", "允许"),
    ("permit.not_now", "Not now", "暂不"),
    // the microphone
    ("permit.mic_ask", "Allow the microphone?", "允许使用麦克风？"),
    ("permit.mic_off", "The microphone is off for Pounce", "Pounce 的麦克风权限未开启"),
    ("permit.mic_wants", "{who} wants to record, which needs the microphone.", "{who} 想录音，需要使用麦克风。"),
    ("permit.mic_you", "Recording needs the microphone.", "录音需要使用麦克风。"),
    ("permit.mic_go", "It was refused before. Switch Pounce on in System Settings › Privacy & Security › Microphone, then record again.", "之前已被拒绝。请在系统设置 › 隐私与安全性 › 麦克风中打开 Pounce，然后重新录音。"),
    // cameras
    ("permit.cam_ask", "Allow the camera?", "允许使用摄像头？"),
    ("permit.cam_off", "The camera is off for Pounce", "Pounce 的摄像头权限未开启"),
    ("permit.cam_you", "This needs the camera.", "此操作需要使用摄像头。"),
    ("permit.cam_go", "It was refused before. Switch Pounce on in System Settings › Privacy & Security › Camera, then begin again.", "之前已被拒绝。请在系统设置 › 隐私与安全性 › 摄像头中打开 Pounce，然后重新开始。"),
    // the screen
    ("permit.scr_ask", "Allow recording of the screen?", "允许录屏？"),
    ("permit.scr_you", "Recording the screen or the sound of the Mac needs a permission of macOS.", "录制屏幕或电脑声音需要 macOS 授权。"),
    ("permit.scr_go", "Switch Pounce on in System Settings › Privacy & Security › Screen & System Audio Recording, then open Pounce again.", "请在系统设置 › 隐私与安全性 › 录屏与系统录音中打开 Pounce，然后重新打开 Pounce。"),
    ("permit.denied", "Whoever manages this Mac, or Screen Time, does not allow it.", "此 Mac 的管理员或“屏幕使用时间”不允许使用。"),
    // files
    ("permit.files_t", "macOS does not let Pounce into {place}", "macOS 不允许 Pounce 访问{place}"),
    ("permit.files_wants", "{who} wants to use {what} there.", "{who} 想使用其中的{what}。"),
    ("permit.files_you", "{what} is there.", "{what}在那里。"),
    ("permit.files_media", "{n} media of this project are there.", "此项目有 {n} 个素材在那里。"),
    ("permit.files_go", "Switch it on for Pounce in System Settings › Privacy & Security › Files & Folders.", "请在系统设置 › 隐私与安全性 › 文件与文件夹中为 Pounce 打开。"),
    ("permit.desktop", "the Desktop", "“桌面”"),
    ("permit.documents", "Documents", "“文稿”"),
    ("permit.downloads", "Downloads", "“下载”"),
    ("permit.cloud", "iCloud", "iCloud 云盘"),
    ("permit.disk", "the disk “{name}”", "磁盘“{name}”"),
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
    /// Tests wait no longer than this.
    hurry: Mutex<Option<Duration>>,
}
/// Numbers of these questions: none of an agent's (`agent::Request`).
const IDS: u64 = 1 << 40;
/// How long a call of an agent waits before it is told to come back (one that is a job, and one that is none), and how long the question stands after that.
const PATIENCE: Duration = Duration::from_secs(120);
const BRIEF: Duration = Duration::from_secs(25);
const STANDS: Duration = Duration::from_secs(300);
/// How long what the person began waits for them to come back from System Settings (a language is downloaded meanwhile), and how often it is looked whether it is there.
const AWAY: Duration = Duration::from_secs(900);
const LOOK: Duration = Duration::from_secs(1);
/// A question that has just come is not answered by what was meant for something else.
const FRESH: f64 = 0.6;
fn refusal(said: Said, w: &Want) -> String {
    let what = w.lack.en();
    let again = "They are not asked again until Pounce is opened again";
    match said {
        Said::Settings => format!("the person at this Mac was asked for {what} and has opened System Settings to see to it; it is not there yet. Call again when they say that it is"),
        _ if matches!(w.lack, Lack::Refused(_)) => format!("the person at this Mac was asked for {what} and macOS does not allow it ({}). {again}; do not try again unless they ask for it", w.lack.page()),
        _ => {
            let own = match w.lack {
                Lack::NotAsked(Thing::Speech) | Lack::Restricted(Thing::Speech) | Lack::Language { .. } => "they can still transcribe or allow it themselves (Browser, Transcript)",
                _ => "they can still begin it themselves, which asks them once more",
            };
            format!("the person at this Mac was asked for {what} and said not now. {again}; {own}. Do not try again unless they ask for it")
        }
    }
}
/// An error that the person has caused by what they said to their own question, or who looks at it: nobody has to tell them.
pub fn is_own(e: &str) -> bool {
    e.contains(OWN_NO)
}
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
    /// Nobody waits longer than this (tests).
    #[doc(hidden)]
    pub fn hurry(&self, most: Duration) {
        *self.hurry.lock() = Some(most)
    }
    /// Asks, unless it was asked already, and waits for the answer. Ok: macOS has decided, or what was missing is there. `asks`: macOS has not been answered yet.
    pub fn ask(&self, w: &Want, wait: bool, asks: &dyn Fn() -> bool, wake: &dyn Fn(), cancelled: &(dyn Fn() -> bool + Sync)) -> Result<()> {
        let (key, own) = (w.lack.key(), w.who.is_empty());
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
        let began = Instant::now();
        // (since when they are in System Settings, and when it was last looked whether it is there)
        let (mut gone, mut looked): (Option<Instant>, Instant) = (None, Instant::now());
        let r = loop {
            let said = m[i].said;
            match said {
                Some(Said::Yes) if !asks() => break Ok(()),
                // what was begun goes on when it is there
                Some(Said::Settings) if wait && w.there.is_some() => _ = gone.get_or_insert_with(Instant::now),
                Some(Said::NotNow | Said::Settings) if own => break Err(OWN_NO.to_string()),
                Some(said @ (Said::NotNow | Said::Settings)) => break Err(refusal(said, w)),
                _ => {}
            }
            let hurry = self.hurry.lock().unwrap_or(Duration::MAX);
            let patience = if w.job { PATIENCE } else { BRIEF }.min(hurry);
            let over = if own { gone.is_some_and(|g| g.elapsed() >= AWAY.min(hurry)) } else { began.elapsed() >= patience };
            if !wait || over {
                let what = w.lack.en();
                break Err(match said {
                    _ if own => OWN_NO.to_string(),
                    Some(Said::Settings) => refusal(Said::Settings, w),
                    _ => format!("the person at this Mac is being asked for {what}, in the window of Pounce. Tell them what it is for, then repeat the same call"),
                });
            }
            self.cv.wait_for(&mut m, Duration::from_millis(200));
            // (it may rest there, and the window must not)
            drop(m);
            let stop = cancelled();
            let look = gone.is_some() && looked.elapsed() >= LOOK.min(hurry / 4);
            if look {
                looked = Instant::now()
            }
            let there = look && w.there.as_ref().is_some_and(|t| t.now());
            m = self.m.lock();
            if stop {
                break Err("cancelled while the person was asked".into());
            }
            if there {
                break Ok(());
            }
        };
        m[i].waiting -= 1;
        if r.as_ref().is_err_and(|e| e.starts_with("cancelled")) && wait && m[i].waiting == 0 && m[i].said.is_none() {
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
/// A folder or a disk.
fn place(p: &Place) -> String {
    match p {
        Place::Desktop => tr("permit.desktop").text.into(),
        Place::Documents => tr("permit.documents").text.into(),
        Place::Downloads => tr("permit.downloads").text.into(),
        Place::Cloud => tr("permit.cloud").text.into(),
        Place::Disk(n) => trf("permit.disk", &[("name", &pn_base::plain::shown(n))]),
    }
}
pub fn words(w: &Want) -> Words {
    let what = recordings(&w.what);
    let who = agent::who(&w.who);
    let name = |l: &pn_speech::Language| pick(&l.en, &l.zh).to_string();
    let (mut l, mut u, mut there) = Default::default();
    match &w.lack {
        Lack::Language { missing, unlike, .. } => (l, u) = (name(missing), unlike.as_ref().map(name).unwrap_or_default()),
        Lack::Files(p) => there = place(p),
        _ => {}
    }
    let of = |key: &'static str| trf(key, &[("who", &who), ("what", &what), ("l", &l), ("u", &u), ("place", &there), ("n", &w.what.len().to_string())]);
    let by = |you, them| of(if w.who.is_empty() { you } else { them });
    let settings = tr("permit.settings").text;
    let allow = tr("permit.allow").text;
    let say = |title: &'static str, body: &[String], yes: &'static str| Words { title: of(title), body: body.join("\n"), yes };
    let goes_on = |key: &'static str| w.there.is_some().then(|| of(key));
    use Lack::*;
    match &w.lack {
        NotAsked(Thing::Speech) => say("permit.t_ask", &[by("permit.you", "permit.wants"), of("permit.then")], allow),
        Refused(Thing::Speech) => say("permit.t_off", &[vec![by("permit.you", "permit.wants"), of("permit.off")], goes_on("permit.goes_on_p").into_iter().collect()].concat(), settings),
        Restricted(Thing::Speech) => say("permit.t_off", &[by("permit.you", "permit.wants"), of("permit.forbidden")], settings),
        NotAsked(Thing::Microphone) => say("permit.mic_ask", &[by("permit.mic_you", "permit.mic_wants"), of("permit.then")], allow),
        Refused(Thing::Microphone) => say("permit.mic_off", &[by("permit.mic_you", "permit.mic_wants"), of("permit.mic_go")], settings),
        Restricted(Thing::Microphone) => say("permit.mic_off", &[by("permit.mic_you", "permit.mic_wants"), of("permit.denied")], settings),
        NotAsked(Thing::Camera) => say("permit.cam_ask", &[of("permit.cam_you"), of("permit.then")], allow),
        Refused(Thing::Camera) => say("permit.cam_off", &[of("permit.cam_you"), of("permit.cam_go")], settings),
        Restricted(Thing::Camera) => say("permit.cam_off", &[of("permit.cam_you"), of("permit.denied")], settings),
        NotAsked(Thing::Screen) | Refused(Thing::Screen) => say("permit.scr_ask", &[of("permit.scr_you"), of("permit.scr_go")], settings),
        Restricted(Thing::Screen) => say("permit.scr_ask", &[of("permit.scr_you"), of("permit.denied")], settings),
        Language { instead, unlike, .. } => {
            let mut body = vec![if unlike.is_some() { of("permit.unlike") } else { by("permit.you_l", "permit.wants_l") }, of("permit.get")];
            body.extend(goes_on("permit.goes_on"));
            if !instead.is_empty() {
                let list = instead.iter().map(name).collect::<Vec<_>>().join(pick(", ", "、"));
                body.push(trf("permit.instead", &[("list", &list)]))
            }
            say("permit.t_language", &body, settings)
        }
        Files(_) => {
            let many = w.what.len() > 1;
            let mut body = vec![if many { of("permit.files_media") } else { by("permit.files_you", "permit.files_wants") }, of("permit.files_go")];
            body.extend(goes_on("permit.goes_on_p"));
            say("permit.files_t", &body, settings)
        }
    }
}
/// The person goes on: macOS asks, or System Settings opens where it is seen to.
fn go_on(s: &mut Session, ui: &mut Ui, id: u64, w: &Want) {
    match &w.lack {
        Lack::NotAsked(t) if *t != Thing::Screen => {
            s.agent.permits.say(id, Said::Yes);
            let desk = s.agent.clone();
            let asked = match t {
                Thing::Speech => crate::verbs::speech::ask_system(ui, move || desk.permits.look()),
                t => {
                    let mac = s.app.mac.read().clone();
                    let waker = ui.waker();
                    mac.ask(*t, Box::new(move || {
                        desk.permits.look();
                        waker.wake()
                    }));
                    Ok(())
                }
            };
            if let Err(e) = asked {
                s.agent.permits.say(id, Said::NotNow);
                s.toast(ui, Toast::new(ToastKind::Error, format!("{e:#}")))
            }
        }
        l => {
            // (macOS lists only those who have asked)
            if matches!(l, Lack::NotAsked(Thing::Screen) | Lack::Refused(Thing::Screen)) {
                let mac = s.app.mac.read().clone();
                mac.ask(Thing::Screen, Box::new(|| {}))
            }
            ui.plat.open_url(&format!("x-apple.systempreferences:{}", l.pane()));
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
/// Once per pass: the media of a project that has been opened and that macOS keeps from Pounce are asked for.
pub fn opened(s: &mut Session) {
    let n = s.app.engine.doc.opened();
    // (what this pass shows may still be the project before)
    if std::mem::replace(&mut s.win.media_seen, n) != n {
        let app = s.app.clone();
        pn_base::sys::spawn("permit.media", pn_base::sys::Qos::Utility, move || pn_commands::permit::media(&app));
    }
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
