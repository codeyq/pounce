//! What is shown besides the main window (4.10, 4.11): the second window with its layouts, a clean picture on another display, and the picture
//! on the whole display. All of it is one interface (`Ui::window`); what is open is remembered per display.
use crate::browser::Browser;
use crate::inspector::Inspector;
use crate::keyframes::Keyframes;
use crate::loudness::Loudness;
use crate::mixer::Mixer;
use crate::nodes::Nodes;
use crate::scopes::Scopes;
use crate::session::Session;
use crate::win::Second;
use pn_gpu::DisplayCodes;
use pn_ui::core::Display;
use pn_ui::i18n::{Entry, pick, trf};
use pn_ui::prelude::*;
use pn_base::FrameRate;
use std::sync::Arc;

pub const STRINGS: &[Entry] = &[
    ("displays.one", "Only one display is connected", "只连接了一台显示器"),
    ("displays.feed", "Picture on {name}", "画面显示到 {name}"),
    ("displays.gone", "{name} is no longer connected", "{name} 已断开"),
    ("displays.full_screen", "Full screen", "全屏"),
    ("displays.levels", "Levels on {name}", "{name} 的信号范围"),
    ("displays.match", "Refresh rate of {name} matches the timeline", "{name} 的刷新率匹配时间线"),
    ("displays.as_others", "Automatic ({what})", "自动（{what}）"),
];
/// Panels of the second window. The main window may show the same ones at the same time: each has its own scroll positions and painters.
#[derive(Default)]
pub struct Panels {
    pub browser: Browser,
    pub inspector: Inspector,
    pub nodes: Nodes,
    pub scopes: Scopes,
    pub keyframes: Keyframes,
    pub mixer: Mixer,
    pub loudness: Loudness,
}
/// A display as it is recognised again: its number changes when it is plugged in somewhere else.
pub fn key(d: &Display) -> String {
    format!("{} {}x{}", d.name, d.size.x, d.size.y)
}
/// The displays that are connected, whatever their order.
fn arrangement(s: &Session) -> String {
    let mut v: Vec<String> = s.win.displays.iter().map(key).collect();
    v.sort();
    v.join(" + ")
}
/// Displays that can show the picture: not the one with the main window on it.
pub fn others(s: &Session) -> Vec<Display> {
    s.win.displays.iter().filter(|d| !d.main).cloned().collect()
}
pub fn home(s: &Session) -> Option<&Display> {
    s.win.displays.iter().find(|d| d.main)
}
// -------------------------------------------------------------------- clean picture
fn feed_key(d: &Display) -> String {
    format!("feed/{}", key(d))
}
pub fn feed_on(ui: &Ui, d: &Display) -> bool {
    ui.persist.bool(&feed_key(d)) == Some(true)
}
pub fn set_feed(ui: &mut Ui, d: &Display, on: bool) {
    if on {
        ui.persist.set_bool(&feed_key(d), true);
        ui.persist.set("feed.last", key(d));
    } else {
        ui.persist.remove(&feed_key(d));
    }
    ui.relayout();
}
/// Off everywhere when it is on somewhere, else on where it was last.
pub fn toggle_feed(ui: &mut Ui, s: &Session) {
    let v = others(s);
    if v.iter().any(|d| feed_on(ui, d)) {
        for d in v.iter().filter(|d| feed_on(ui, d)).cloned().collect::<Vec<_>>() {
            set_feed(ui, &d, false);
        }
        return;
    }
    let last = ui.persist.get("feed.last").map(str::to_string);
    if let Some(d) = v.iter().find(|d| Some(key(d)) == last).or(v.first()) {
        set_feed(ui, d, true);
    }
}
/// What the picture on a display is made of when it gets video levels; None: the whole range.
pub fn video(ui: &Ui, s: &Session, d: &Display) -> Option<Arc<DisplayCodes>> {
    // (a profile that cannot be read: the codes of the window)
    (s.prefs.levels(&key(d)) == 2).then(|| ui.plat.display_codes(d.id).unwrap_or_default())
}
// -------------------------------------------------------------------- second window
impl Second {
    pub const ALL: [Second; 5] = [Second::Reference, Second::Scopes, Second::Grade, Second::Media, Second::Mixer];
    pub fn id(self) -> &'static str {
        ["reference", "scopes", "grade", "media", "mixer"][self as usize]
    }
}
fn layout_key(s: &Session) -> String {
    format!("second.layout/{}", arrangement(s))
}
/// The layout it had with these displays.
pub fn layout(ui: &Ui, s: &Session) -> Second {
    let id = ui.persist.get(&layout_key(s)).unwrap_or("");
    Second::ALL.into_iter().find(|l| l.id() == id).unwrap_or_default()
}
pub fn set_layout(ui: &mut Ui, s: &mut Session, l: Second) {
    if s.win.second != Some(l) {
        s.win.second = Some(l);
        ui.persist.set(&layout_key(s), l.id());
    }
}
pub fn set_second(ui: &mut Ui, s: &mut Session, on: bool) {
    s.win.second = on.then(|| layout(ui, s));
    ui.persist.set_bool("second.open", on);
    ui.relayout();
}
/// After the start: what was open is open again.
pub fn restore(ui: &Ui, s: &mut Session) {
    if ui.persist.bool("second.open") == Some(true) {
        s.win.second = Some(layout(ui, s));
    }
}
// -------------------------------------------------------------------- commands and menu
pub fn update(ui: &mut Ui, s: &mut Session) {
    let now = ui.plat.displays();
    // (how bright a display can be at the moment changes by itself)
    let same = now.len() == s.win.displays.len() && now.iter().zip(&s.win.displays).all(|(a, b)| Display { now: 0.0, ..a.clone() } == Display { now: 0.0, ..b.clone() });
    if !same {
        // a picture on a display that was unplugged is gone; it returns with the display
        for d in std::mem::take(&mut s.win.displays) {
            if !now.iter().any(|x| key(x) == key(&d)) && feed_on(ui, &d) {
                ui.set_hint(&trf("displays.gone", &[("name", &d.name)]));
            }
        }
        s.win.displays = now;
    }
    if s.prefs.displays.len() != s.win.displays.len() || s.prefs.displays.iter().zip(&s.win.displays).any(|(a, d)| a.0 != d.name || a.1 != key(d)) {
        s.prefs.displays = s.win.displays.iter().map(|d| (d.name.clone(), key(d))).collect();
    }
    match_rates(ui, s);
    let open = if s.open { Ok(()) } else { Err(tr("view.no_project").text) };
    ui.cmds.enable("window.second", open);
    ui.cmds.set_on("window.second", s.win.second.is_some());
    ui.cmds.enable("scope.window", open);
    ui.cmds.set_on("scope.window", s.win.second == Some(Second::Scopes));
    let v = others(s);
    ui.cmds.enable("viewer.feed", if v.is_empty() { Err(tr("displays.one").text) } else { open });
    let on = v.iter().any(|d| feed_on(ui, d));
    ui.cmds.set_on("viewer.feed", on);
}
/// Displays with the picture whose menu says so go at a multiple of the timeline's rate, and as they were when it ends.
fn match_rates(ui: &mut Ui, s: &mut Session) {
    if s.win.rates.is_empty() && s.prefs.monitor_rate == 0 && s.prefs.monitor_rate_of.is_empty() {
        return;
    }
    let rate = s.seq().filter(|_| s.open).map(|q| q.rate);
    let on = |d: &Display| feed_on(ui, d) && s.prefs.matches_rate(&key(d));
    let want: Vec<(u32, FrameRate)> = rate.map_or(vec![], |r| others(s).iter().filter(|d| on(d)).map(|d| (d.id, r)).collect());
    if want == s.win.rates {
        return;
    }
    for (id, _) in s.win.rates.iter().filter(|w| !want.iter().any(|x| x.0 == w.0)) {
        ui.plat.match_rate(*id, None)
    }
    for (id, r) in want.iter().filter(|w| !s.win.rates.contains(w)) {
        ui.plat.match_rate(*id, Some(r.fps()))
    }
    s.win.rates = want
}
/// Menu of the button in the top bar: the window, and the picture on each display.
pub fn menu(ui: &mut Ui, s: &mut Session, o: &Response) {
    let v: Vec<(Display, bool)> = others(s).into_iter().map(|d| { let on = feed_on(ui, &d); (d, on) }).collect();
    let cards = crate::video_out::menu_items(s);
    let chosen = ui.context_menu(o, || {
        let mut m = Menu::new().cmd("window.second").sep();
        for (i, (d, on)) in v.iter().enumerate() {
            m = m.item(&format!("feed.{i}"), trf("displays.feed", &[("name", &d.name)])).checked(*on);
        }
        for (i, (d, _)) in v.iter().enumerate() {
            let (own, all) = (s.prefs.monitor_levels_of.get(&key(d)).copied().unwrap_or(0), s.prefs.monitor_levels.min(2) as usize);
            // what it is without a word of its own
            let others = crate::prefs::MONITOR_LEVELS[all.max(1)];
            let mut l = Menu::new().item(&format!("levels.{i}.auto"), trf("displays.as_others", &[("what", pick(others.1, others.2))])).checked(own == 0);
            for (k, (id, en, zh)) in crate::prefs::MONITOR_LEVELS.iter().enumerate().skip(1) {
                l = l.item(&format!("levels.{i}.{id}"), pick(en, zh)).checked(own as usize == k);
            }
            m = m.sub(trf("displays.levels", &[("name", &d.name)]), l);
            m = m.item(&format!("rate.{i}"), trf("displays.match", &[("name", &d.name)])).checked(s.prefs.matches_rate(&key(d)));
        }
        for (i, (_, name, on)) in cards.iter().enumerate() {
            m = m.item(&format!("card.{i}"), trf("video_out.menu", &[("name", name)])).checked(*on);
        }
        if v.is_empty() {
            m = m.cmd("viewer.feed");
        }
        m.sep().cmds(&["viewer.cinema", "window.fullscreen", "display.calibrate"])
    });
    let Some(p) = chosen else { return };
    if let Some((id, _, on)) = p.strip_prefix("card.").and_then(|i| i.parse::<usize>().ok()).and_then(|i| cards.get(i)) {
        crate::video_out::menu_chosen(s, ui, id, *on);
    }
    if let Some((d, on)) = p.strip_prefix("feed.").and_then(|i| i.parse::<usize>().ok()).and_then(|i| v.get(i)) {
        set_feed(ui, d, !on);
    }
    if let Some((d, _)) = p.strip_prefix("rate.").and_then(|i| i.parse::<usize>().ok()).and_then(|i| v.get(i)) {
        let (mut p, to) = (s.prefs.clone(), if s.prefs.matches_rate(&key(d)) { "keep" } else { "match" });
        match p.set("monitor_rate", &serde_json::json!({key(d): to})) {
            Ok(()) => s.set_prefs(p),
            Err(e) => s.refused(ui, "prefs", None, &e),
        }
    }
    if let Some((i, l)) = p.strip_prefix("levels.").and_then(|p| p.split_once('.')) {
        let Some((d, _)) = i.parse::<usize>().ok().and_then(|i| v.get(i)) else { return };
        let mut p = s.prefs.clone();
        // the command of it (`prefs`)
        match p.set("monitor_levels", &serde_json::json!({key(d): l})) {
            Ok(()) => s.set_prefs(p),
            Err(e) => s.refused(ui, "prefs", None, &e),
        }
    }
}
/// The pointer over a picture that is only looked at goes away when it rests.
pub fn hide_pointer(ui: &mut Ui, r: Rect) {
    if !ui.over(r) {
        return;
    }
    let id = ui.id_of("rest");
    let now = ui.time();
    let moved = ui.input.delta != vec2(0.0, 0.0);
    let since = ui.state::<Option<f64>>(id);
    if moved || since.is_none() {
        *since = Some(now);
    }
    let left = 1.5 - (now - since.unwrap_or(now));
    if left > 0.0 { ui.repaint_after(left as f32 + 0.01) } else { ui.cursor(Cursor::Hidden) }
}
