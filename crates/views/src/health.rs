//! What is wrong with this Mac (ui-spec 7.9): the window reads the same list as agents do (`pn_engine::health`). Each fault is said once, stands in the bottom bar as
//! long as it is there, and has one click that helps. Playback goes on.
use crate::session::Session;
use crate::viewer::state::Resolution;
use pn_engine::health::{Fault, Line};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use std::time::{Duration, Instant};

pub const STRINGS: &[Entry] = &[
    ("health.audio", "Audio device lost, using {device}", "音频设备已断开，已切换到 {device}"),
    ("health.no_audio", "{device} is disconnected, there is no sound", "{device} 已断开，没有声音输出"),
    ("health.memory", "Out of graphics memory, playback resolution lowered", "显存不足，已降低播放分辨率"),
    ("health.memory_only", "Out of graphics memory", "显存不足"),
    ("health.why", "Why", "为什么"),
    ("health.title", "This Mac", "本机状态"),
    ("health.none", "Everything works", "一切正常"),
    ("health.gpu", "The graphics processor draws nothing any more. Your work is kept", "显卡不再绘制画面，你的工作已保留"),
    ("health.ram", "Little memory is left, fewer pictures are kept", "内存不足，保留的画面变少"),
    ("health.disk", "{what} is full", "{what} 已满"),
    ("health.volume", "{what} is disconnected", "{what} 已断开"),
    ("health.sound", "{what} does not answer, playing without sound", "{what} 没有响应，播放时没有声音"),
    ("health.decoder", "{what} waits for a decoder", "{what} 正在等待解码器"),
    ("health.unkept", "Unsaved changes cannot be kept: {why}", "无法保留未存储的更改：{why}"),
    ("health.output", "The output device", "输出设备"),
    ("health.again", "Try again", "重试"),
    ("health.less", "Pause background work", "暂停后台任务"),
    ("health.room", "Clear unused cache", "清除未使用的缓存"),
    ("health.system_output", "Use the system's output", "使用系统输出设备"),
];
/// Share of the memory meant for the GPU above which it counts as used up, and for how many looks in a row.
const FULL: f64 = 0.96;
const LOOKS: u32 = 3;
/// What is over by itself sooner is no message.
const LASTS: Duration = Duration::from_secs(2);
#[derive(Default)]
pub struct Health {
    at: Option<Instant>,
    /// Device that sounded when last looked: name and id.
    device: Option<(String, String)>,
    full: u32,
    told: Option<Instant>,
    /// Of the list: what was looked at, and the last line that was said.
    seen: u64,
    said: u64,
}
/// Once per pass. Nothing is asked of the list while it is as it was.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    lines(s, ui);
    if !s.real || s.win.health.at.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
        return;
    }
    s.win.health.at = Some(Instant::now());
    let now = s.app.engine.sound.opened().and_then(|p| p.device_now());
    // whose offset the settings show
    let uid = match &now {
        Some(Some(d)) => d.1.clone(),
        _ => crate::prefs::would_sound(&s.prefs),
    };
    if s.prefs.sounding != uid {
        s.prefs.sounding = uid;
    }
    if let Some(now) = now {
        device(s, ui, now, |uid| pn_audio::Player::devices().iter().any(|d| d.uid == uid));
    }
    if s.f.playing {
        let g = pn_gpu::gpu();
        memory(s, ui, g.allocated(), g.recommended_memory());
    }
}
/// What is new in the list is said once.
fn lines(s: &mut Session, ui: &mut Ui) {
    if s.app.engine.health.rev() == s.win.health.seen {
        return;
    }
    let h = s.app.engine.health.clone();
    let (seen, mut later) = (h.rev(), false);
    for l in h.list() {
        if l.no <= s.win.health.said {
            continue;
        }
        let passing = matches!(l.fault, Fault::Decoder | Fault::Memory | Fault::Sound);
        if let Some(left) = LASTS.checked_sub(l.since.elapsed().unwrap_or(LASTS)).filter(|d| passing && !d.is_zero()) {
            ui.repaint_after(left.as_secs_f32() + 0.05);
            later = true;
            break;
        }
        s.win.health.said = l.no;
        // (the window has lowered the resolution, and said so)
        if l.fault == Fault::GpuMemory && s.win.health.told.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
            continue;
        }
        let kind = if matches!(l.fault, Fault::Gpu | Fault::Disk | Fault::Unkept) { ToastKind::Error } else { ToastKind::Warn };
        s.toast(ui, Toast::new(kind, text(&l)).action(tr("health.why").text, "health.show"));
    }
    if !later {
        s.win.health.seen = seen
    }
    ui.repaint()
}
/// A line in the words of the interface.
pub fn text(l: &Line) -> String {
    let of = || match l.what.strip_prefix("/Volumes/") {
        Some(v) => v.to_string(),
        None if l.what == "/" => boot(),
        None if l.what.is_empty() && l.fault == Fault::Sound => tr("health.output").text.to_string(),
        None => l.what.clone(),
    };
    match l.fault {
        Fault::Gpu => tr("health.gpu").text.into(),
        Fault::GpuMemory => tr("health.memory_only").text.into(),
        Fault::Memory => tr("health.ram").text.into(),
        Fault::Disk => trf("health.disk", &[("what", &of())]),
        Fault::Volume => trf("health.volume", &[("what", &of())]),
        Fault::Sound => trf("health.sound", &[("what", &of())]),
        Fault::Decoder => trf("health.decoder", &[("what", &of())]),
        Fault::Unkept => trf("health.unkept", &[("why", &crate::said::why(&l.why))]),
    }
}
/// The name of the disk that the system is on.
fn boot() -> String {
    let dir = std::fs::read_dir("/Volumes").into_iter().flatten().flatten();
    dir.filter(|e| std::fs::read_link(e.path()).is_ok_and(|l| l == std::path::Path::new("/"))).map(|e| e.file_name().to_string_lossy().into_owned()).next().unwrap_or_else(|| "/".into())
}
/// Of the bottom bar: every fault with what helps.
pub fn popover(s: &mut Session, ui: &mut Ui) {
    crate::bars::title(ui, tr("health.title").text);
    let list = s.app.engine.health.list();
    if list.is_empty() {
        crate::bars::note(ui, tr("health.none").text);
    }
    for l in list {
        let said = text(&l);
        crate::bars::note(ui, &said);
        let (tool, args, _) = pn_commands::tools::machine::helps(l.fault);
        ui.push_scope_id(Id::new(("health", l.no)), l.fault.id());
        ui.row(22.0, |ui| {
            let name = match l.fault {
                Fault::Volume if pn_commands::tools::machine::holds(&s.app, &l) => return drop(Button::cmd("project.saveCopy").show(ui)),
                Fault::Volume => return drop(Button::cmd("media.relink").show(ui)),
                Fault::Unkept => return drop(Button::cmd("project.save").show(ui)),
                Fault::Gpu => "health.again",
                Fault::GpuMemory | Fault::Memory | Fault::Decoder => "health.less",
                Fault::Disk => "health.room",
                Fault::Sound => "health.system_output",
            };
            if Button::new(Caption::keyed(name, tr(name).text)).show(ui).clicked {
                if l.fault == Fault::Gpu {
                    // (asking it takes as long as it takes)
                    pn_gpu::lost::again()
                } else {
                    s.run(ui, tool, args.clone());
                }
            }
        });
        ui.pop_scope();
        ui.space(4.0);
    }
}
/// The sound comes from `now`. A device that was chosen away is no news; one that is gone is.
pub fn device(s: &mut Session, ui: &mut Ui, now: Option<(String, String)>, there: impl Fn(&str) -> bool) {
    let was = std::mem::replace(&mut s.win.health.device, now.clone());
    let Some((name, uid)) = was else { return };
    if now.as_ref().is_some_and(|n| n.1 == uid) || there(&uid) {
        return;
    }
    let text = match &now {
        Some(n) => trf("health.audio", &[("device", &n.0)]),
        None => trf("health.no_audio", &[("device", &name)]),
    };
    s.toast(ui, Toast::new(ToastKind::Warn, text));
}
/// Graphics memory in use and what the system means it to be.
pub fn memory(s: &mut Session, ui: &mut Ui, used: u64, most: u64) {
    let h = &mut s.win.health;
    h.full = if most > 0 && used as f64 > most as f64 * FULL { h.full + 1 } else { 0 };
    if h.full == 0 {
        // (told by this window, or by somebody who got none: there is some again)
        s.app.engine.health.over(Fault::GpuMemory, None)
    }
    let h = &mut s.win.health;
    if h.full < LOOKS || h.told.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
        return;
    }
    (h.full, h.told) = (0, Some(Instant::now()));
    pn_gpu::gpu().trim(0.0);
    s.app.engine.health.tell(Fault::GpuMemory, "", "the memory that the system means for the GPU is used up");
    let lower = match s.viewer.resolution {
        Resolution::Auto | Resolution::Full => Some(Resolution::Half),
        Resolution::Half => Some(Resolution::Quarter),
        Resolution::Quarter => None,
    };
    let key = if lower.is_some() { "health.memory" } else { "health.memory_only" };
    if let Some(r) = lower {
        s.viewer.resolution = r;
        ui.relayout();
    }
    s.toast(ui, Toast::new(ToastKind::Error, tr(key).text).action(tr("health.why").text, "gpu.show"));
}
