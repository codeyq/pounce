//! A test of playback (`play.check`): a minute of the timeline is played, and a card says which frames did not come to the screen and how far they were from their sound. What is
//! measured is what the display says (`pn_ui::presented`), and what the sound device says.
use crate::session::Session;
use pn_base::rect;
use pn_engine::playback::Checked;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("ptest.title", "Playback test", "播放测试"),
    ("ptest.runs", "Testing playback. Space stops it", "正在测试播放，按空格停止"),
    ("ptest.all", "All {n} frames were shown in time", "{n} 帧全部按时显示"),
    ("ptest.missed", "{m} of {n} frames were not shown", "{n} 帧中有 {m} 帧没有显示"),
    ("ptest.slower", "The display shows {hz} frames a second, the timeline has {fps}", "显示器每秒显示 {hz} 帧，时间线每秒有 {fps} 帧"),
    ("ptest.between", "Between two frames", "两帧的间隔"),
    ("ptest.apart", "Picture behind sound", "画面落后于声音"),
    ("ptest.ms", "{a} ms, at most {b} ms", "{a} 毫秒，最多 {b} 毫秒"),
    ("ptest.silent", "No sound was played", "没有播放声音"),
    ("ptest.time", "Tested", "测试内容"),
    ("ptest.of", "{s} s, {w} × {h}, {fps} fps", "{s} 秒，{w} × {h}，{fps} fps"),
    ("ptest.display", "Display", "显示器"),
    ("ptest.hz", "{hz} Hz", "{hz} Hz"),
    ("ptest.short", "Too little was played to say how well it plays", "播放得太短，看不出结果"),
    ("ptest.help", "A lower playback resolution or a cached range plays more smoothly", "降低播放分辨率或缓存范围，播放会更流畅"),
    ("ptest.again", "Test again", "再测一次"),
    ("ptest.copy", "Copy result", "拷贝结果"),
    ("ptest.copied", "The result was copied", "结果已拷贝"),
];
#[derive(Default)]
pub struct PlayCheck {
    ask: bool,
    /// What was seen, and of what: width, height, frames a second. `None` in it: too little was.
    seen: Option<(Option<Checked>, (u32, u32, f64))>,
}
fn popup() -> Id {
    Id::new("playback-test")
}
pub fn start(s: &mut Session, ui: &mut Ui) {
    ui.close_popups();
    if s.run(ui, "playback", json!({"op": "check"})).is_some() {
        ui.say(tr("ptest.runs").text)
    }
}
/// Once per pass: when it is over the card comes.
pub fn frame(s: &mut Session, ui: &mut Ui) {
    let pb = s.app.engine.playback.clone();
    if !pb.checks() {
        return;
    }
    ui.repaint_after(0.1);
    if let Some(r) = pb.check_over(pn_ui::presented::refresh()) {
        pb.pause();
        let of = pb.sequence().map_or((0, 0, 0.0), |q| (q.width, q.height, q.rate.fps()));
        s.win.play_check = PlayCheck { ask: true, seen: Some((r, of)) };
        ui.relayout()
    }
}
/// What stands in the card, a name and a value in each line; the first one is all of it.
fn lines((r, (w, h, fps)): &(Option<Checked>, (u32, u32, f64))) -> (String, Vec<(&'static str, String)>) {
    let n = |x: f64| if (x - x.round()).abs() < 0.05 { format!("{x:.0}") } else { num!("{x:.1}") };
    // (23.976 has three places that mean something)
    let rate = |x: f64| pn_ui::i18n::digits(((x * 1000.0).round() / 1000.0).to_string());
    let Some(r) = r else { return (tr("ptest.short").text.to_string(), vec![]) };
    let hz = r.refresh.map(n).unwrap_or_default();
    let due = r.due.to_string();
    let head = match (r.display_slower, r.missed) {
        (true, _) => trf("ptest.slower", &[("hz", &hz), ("fps", &rate(*fps))]),
        (_, 0) => trf("ptest.all", &[("n", &due)]),
        (_, m) => trf("ptest.missed", &[("m", &m.to_string()), ("n", &due)]),
    };
    let ms = |a: f64, b: f64| trf("ptest.ms", &[("a", &n(a)), ("b", &n(b))]);
    let mut v = vec![("ptest.between", ms(r.between_ms, r.longest_ms))];
    v.push(("ptest.apart", match (r.behind_ms, r.apart_ms) {
        (Some(a), Some(b)) => ms(a, b),
        _ => tr("ptest.silent").text.to_string(),
    }));
    v.push(("ptest.time", trf("ptest.of", &[("s", &n(r.seconds)), ("w", &w.to_string()), ("h", &h.to_string()), ("fps", &rate(*fps))])));
    if r.refresh.is_some() {
        v.push(("ptest.display", trf("ptest.hz", &[("hz", &hz)])))
    }
    (head, v)
}
/// Over everything, wherever the window is.
pub fn popups(s: &mut Session, ui: &mut Ui) {
    if std::mem::take(&mut s.win.play_check.ask) {
        ui.close_popups();
        ui.open_popup(popup(), Id::NONE)
    }
    if !ui.popup_open(popup()) {
        return;
    }
    let Some(seen) = s.win.play_check.seen.clone() else { return };
    let full = ui.screen();
    let o = PopupOpts::new(rect(full.cx(), dim::TOP, 1.0, 1.0), 380f32.min(full.w - 32.0)).align(0.5);
    let (head, rows) = lines(&seen);
    let bad = seen.0.as_ref().is_some_and(|r| r.missed > 0);
    let (mut again, mut copy, mut less) = (false, false, false);
    ui.popup(popup(), &o, |ui| {
        crate::bars::title(ui, tr("ptest.title").text);
        let t = ui.theme;
        Label::new(&head).wrap(0).color(t.text_1).show(ui);
        ui.space(6.0);
        for (k, v) in &rows {
            crate::bars::pair(ui, tr(k).text, v)
        }
        ui.space(6.0);
        if bad {
            crate::bars::note(ui, tr("ptest.help").text)
        }
        ui.row(24.0, |ui| {
            again = Button::new(tr("ptest.again")).icon("play").show(ui).clicked;
            if bad {
                less = Button::cmd("play.resolution").show(ui).clicked
            }
            copy = !rows.is_empty() && Button::new(tr("ptest.copy")).icon("copy").ghost().show(ui).clicked
        })
    });
    if copy {
        let text = std::iter::once(head).chain(rows.iter().map(|(k, v)| format!("{}: {v}", tr(k).text))).collect::<Vec<_>>().join("\n");
        ui.plat.set_clipboard_text(&text);
        ui.say(tr("ptest.copied").text)
    }
    if less {
        ui.close_popups()
    }
    if again {
        start(s, ui)
    }
}
