//! What happens to the machine while one works (ui-spec 7.9): the audio device goes away, graphics memory runs out. Said once, and playback goes on.
use crate::session::Session;
use crate::viewer::state::Resolution;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::{Toast, ToastKind, Ui, tr};
use std::time::{Duration, Instant};

pub const STRINGS: &[Entry] = &[
    ("health.audio", "Audio device lost, using {device}", "音频设备已断开，已切换到 {device}"),
    ("health.no_audio", "{device} is disconnected, there is no sound", "{device} 已断开，没有声音输出"),
    ("health.memory", "Out of graphics memory, playback resolution lowered", "显存不足，已降低播放分辨率"),
    ("health.memory_only", "Out of graphics memory", "显存不足"),
    ("health.why", "Why", "为什么"),
];
/// Share of the memory meant for the GPU above which it counts as used up, and for how many looks in a row.
const FULL: f64 = 0.96;
const LOOKS: u32 = 3;
#[derive(Default)]
pub struct Health {
    at: Option<Instant>,
    /// Device that sounded when last looked: name and id.
    device: Option<(String, String)>,
    full: u32,
    told: Option<Instant>,
}
/// Once per pass; looks once a second.
pub fn frame(s: &mut Session, ui: &mut Ui) {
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
    if h.full < LOOKS || h.told.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) {
        return;
    }
    (h.full, h.told) = (0, Some(Instant::now()));
    pn_gpu::gpu().trim(0.0);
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
