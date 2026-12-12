//! Pages, panels, toggles, overlays, interface (ui-spec 7.2 View). None of it is in the history (7.6).
use super::acts;
use crate::keyboard::Overlay;
use crate::layout::{self, COMMANDS, PanelId};
use crate::prefs::{SCALES, max_scale};
use crate::session::{Follow, Page, Session};
use crate::viewer::header::{CHANNEL_IDS, CHANNELS};
use crate::displays;
use crate::win::{Ask, Panel, Pop};
use pn_base::Time;
use pn_base::{cache, logw, sys};
use std::path::{Path, PathBuf};
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("view.largest", "The window allows no larger size", "窗口不允许更大的界面"),
    ("view.smallest", "Already the smallest size", "已是最小界面"),
    ("view.follow", "Follow: {v}", "跟随：{v}"),
    ("view.by_page", "By page", "按页"),
    ("view.continuous", "Continuous", "连续"),
    ("view.off", "Off", "关"),
    ("view.cleared", "Cache cleared, {n} freed", "已清除缓存，释放 {n}"),
    ("view.clearing", "Clear cache", "清除缓存"),
    ("view.clear_title", "Clear the cache in “{folder}”?", "清除“{folder}”中的缓存？"),
    (
        "view.clear_body",
        "{n} that Pounce made and can make again are deleted, not moved to the Trash. Proxies, masks and measurements stay ({kept}), and so does everything that Pounce did not make.",
        "将删除 Pounce 生成且可重新生成的 {n} 文件，不经过废纸篓。代理、遮罩和测量结果保留（{kept}），不是 Pounce 生成的文件也都保留。",
    ),
    ("view.clear_do", "Clear", "清除"),
    ("view.cli", "The command line cannot clear the cache: it is the person's to decide, in the window", "命令行不能清除缓存，须由用户在窗口中决定"),
    ("view.left", "; {n} things there that Pounce did not make were left alone", "；该处 {n} 项不是 Pounce 生成的内容未动"),
    ("view.not_cleared", "The cache in “{folder}” was not cleared: {why}", "未清除“{folder}”中的缓存：{why}"),
    ("view.own_missing", "the folder cannot be read", "无法读取该文件夹"),
    ("view.own_link", "it is a link, not a folder of Pounce", "它是链接，不是 Pounce 的文件夹"),
    ("view.own_mount", "a volume is mounted there", "那里挂载了一个宗卷"),
    ("view.own_none", "nothing says that the folder is Pounce's own", "没有标记表明该文件夹属于 Pounce"),
    ("view.own_other", "its marker is not one of Pounce", "其中的标记不是 Pounce 的"),
    ("view.own_copied", "its marker belongs to another folder", "其中的标记属于另一个文件夹"),
    ("view.cache_beside", "The cache is in “{what}” now. Files of the cache that earlier versions made may lie in “{chosen}”: Pounce does not touch them any more", "缓存现在位于“{what}”。早期版本的缓存文件可能仍在“{chosen}”，Pounce 不再改动它们"),
    ("view.cache_unusable", "The cache cannot be in “{chosen}” ({what}); the usual place is used", "缓存不能放在“{chosen}”（{what}），改用默认位置"),
    ("view.no_project", "No project is open", "没有打开的项目"),
    ("view.size", "Interface size {v}", "界面大小 {v}"),
];
/// Commands that only the interface itself posts (actions of messages).
pub const HIDDEN: &[CmdDef] = &[cmd("undo.goToIt", "Go to it", "转到").hidden(), cmd("result.show", "Show", "显示").hidden(), cmd("gpu.show", "Graphics", "显卡").hidden(), cmd("health.show", "This Mac", "本机状态").hidden(), cmd("library.undo", "Undo", "撤销").hidden(), cmd("job.show", "Show in Finder", "在访达中显示").hidden(), cmd("notes.show", "Repairs", "修复").hidden(), cmd("notes.refused", "Refused file", "无法打开的文件").hidden(), cmd("notes.read", "Differences from a file", "与文件的不同").hidden(), cmd("suggestion.take", "Apply", "应用").hidden(), cmd("settings.back", "Undo", "撤销").hidden(), cmd("ingest.back", "Undo", "撤销").hidden(), cmd("workspace.back", "Undo", "撤销").hidden(), cmd("media.showCard", "Show files", "显示文件").hidden(), cmd("unsaved.show", "Work that is in no file", "未存储的改动").hidden()];

/// The persistent states of GT-6 by command id.
pub fn toggle<'a>(s: &'a mut Session, id: &str) -> Option<&'a mut bool> {
    let axis = s.viewer_axis();
    let (t, o) = (&mut s.toggles, &mut s.overlays);
    Some(match id {
        "toggle.snap" => &mut t.snap,
        "toggle.linked" => &mut t.linked,
        "toggle.keepSync" => &mut t.keep_sync,
        "toggle.skim" => &mut t.skim,
        "toggle.gang" => &mut t.gang,
        "viewer.timecode" => &mut o.timecode,
        "toggle.proxy" => &mut t.proxy,
        "toggle.automation" => &mut t.automation,
        "viewer.beside" => &mut t.beside,
        "viewer.compare" => &mut t.compare,
        "viewer.bypass" => &mut t.bypass,
        "viewer.key" => &mut t.key,
        "viewer.node" => &mut s.viewer.node,
        // of the viewer that is driven
        "viewer.annotations" => &mut o.annotations,
        "viewer.seen" => &mut o.seen,
        "viewer.safe" => o.safe_of(axis),
        "viewer.guides" => o.guides_of(axis),
        "viewer.rulers" => o.rulers_of(axis),
        "viewer.ownGuides" => o.own_guides_of(axis),
        "viewer.rulerPercent" => &mut s.viewer.ruler_percent,
        "viewer.synced" => &mut s.viewer.synced,
        "viewer.falseColor" => &mut o.false_color,
        "viewer.peaking" => &mut o.peaking,
        "viewer.zebra" => &mut o.zebra,
        "viewer.gamut" => &mut o.gamut,
        "viewer.proof" => &mut s.viewer.proofed,
        "viewer.limits" => &mut o.limits,
        "viewer.controls" => &mut o.controls,
        "viewer.data" => &mut o.data,
        _ => return None,
    })
}
/// In the order of the state cluster.
pub const CLUSTER: [&str; 12] = [
    "toggle.snap",
    "toggle.linked",
    "toggle.keepSync",
    "toggle.skim",
    "play.loop",
    "toggle.proxy",
    "viewer.beside",
    "viewer.compare",
    "viewer.bypass",
    "viewer.key",
    "toggle.automation",
    "object.solo",
];
/// The same on the Photo page: ways to look at photos. What is on the other pages too is at its place there, the others are beside it.
pub const PHOTO_CLUSTER: [(&str, usize); 6] = [("viewer.lightbox", 5), ("viewer.tiles", 6), ("viewer.compare", 7), ("viewer.bypass", 8), ("viewer.key", 9), ("viewer.limits", 10)];
pub const OVERLAYS: [&str; 18] = [
    "viewer.synced",
    "toggle.gang",
    "viewer.timecode",
    "viewer.annotations",
    "viewer.seen",
    "viewer.safe",
    "viewer.guides",
    "viewer.rulers",
    "viewer.ownGuides",
    "viewer.rulerPercent",
    "viewer.falseColor",
    "viewer.peaking",
    "viewer.zebra",
    "viewer.gamut",
    "viewer.proof",
    "viewer.limits",
    "viewer.controls",
    "viewer.data",
];
const PAGE_IDS: [&str; 9] = ["page.media", "page.cut", "page.edit", "page.compose", "page.color", "page.audio", "page.deliver", "page.photo", "page.last"];

/// The other playhead goes as far as the one that went (`toggle.gang`): as far apart as they were when they were put together.
fn gang(s: &mut Session) {
    let source = s.app.engine.source.clone();
    if !s.toggles.gang || s.source_item().is_none() {
        s.ganged = None;
        return;
    }
    let (a, b) = (s.playback().position(), source.position());
    let (was, apart) = *s.ganged.get_or_insert(((a, b), b - a));
    if was.0 != a && was.1 == b {
        source.seek((a + apart).max(Time::ZERO), s.f.playing);
    } else if was.1 != b && was.0 == a {
        s.playback().seek((b - apart).max(Time::ZERO), source.is_playing());
        s.f.t = s.playback().position();
    } else if was != (a, b) {
        // both were put somewhere: so far apart they are now
        s.ganged = Some(((a, b), b - a));
        return;
    }
    s.ganged = Some(((s.playback().position(), source.position()), apart));
}
pub fn update(s: &mut Session, ui: &mut Ui) {
    gang(s);
    for id in CLUSTER.iter().chain(&OVERLAYS) {
        if let Some(v) = toggle(s, id) {
            let v = *v;
            ui.cmds.set_on(id, v);
        }
    }
    for (id, c) in CHANNEL_IDS.into_iter().zip(CHANNELS) {
        ui.cmds.set_on(id, s.viewer.channel == c);
    }
    ui.cmds.enable("viewer.proof", if s.seq().is_some_and(|q| q.album) { Ok(()) } else { Err(tr("day.not_album").text) });
    let node = crate::viewer::shown_node(s).is_some();
    ui.cmds.set_on("viewer.node", s.viewer.node && node);
    ui.cmds.enable("viewer.node", if node { Ok(()) } else { Err(tr("grade.choose_nodes").text) });
    let soloed = !s.solo.is_empty() || s.seq().is_some_and(|q| q.tracks().any(|t| t.solo));
    ui.cmds.set_on("object.solo", soloed);
    ui.cmds.set_on("toggle.autoKey", s.app.auto_key());
    crate::awake::way::update(s, ui);
    ui.cmds.enable("solo.end", if soloed { Ok(()) } else { Err(tr("awake.no_solo").text) });
    ui.cmds.set_on("viewer.cinema", s.win.cinema);
    ui.cmds.set_on("app.shortcuts", s.win.keys != Overlay::Off);
    let open = if s.open { Ok(()) } else { Err(tr("view.no_project").text) };
    for id in PAGE_IDS {
        ui.cmds.enable(id, open);
    }
    let portrait = ui.size().x < ui.size().y;
    for p in COMMANDS {
        let id = p.command();
        let drawer = portrait && matches!(p, PanelId::Browser | PanelId::Inspector);
        let on = if drawer { s.win.drawer[(p == PanelId::Inspector) as usize] } else { layout::shown(ui, s.page, p) };
        ui.cmds.set_on(id, on);
        let why = if drawer { None } else { layout::reason(s.page, p) };
        ui.cmds.enable(id, if !s.open { open } else { why.map_or(Ok(()), Err) });
    }
    for id in ["layout.reset", "view.maximize", "viewer.cinema", "pipeline.show", "timeline.open"] {
        ui.cmds.enable(id, open);
    }
    let hidden = crate::session::PAGES.into_iter().filter(|p| layout::page_hidden(ui, *p)).count();
    ui.cmds.enable("page.hide", if hidden + 1 < crate::session::PAGES.len() { open } else { Err(tr("layout.last_page").text) });
    ui.cmds.enable("page.showAll", if hidden > 0 { Ok(()) } else { Err(tr("layout.all_pages").text) });
    ui.cmds.enable("layout.fastCut", open);
    crate::extensions::update(s, ui);
    crate::chat::update(s, ui);
    crate::point::update(s, ui);
    ui.cmds.set_on("view.verticalLayout", layout::wants_vertical(ui));
    ui.cmds.set_on("view.quickStrip", crate::quick_strip::shown(ui));
    ui.cmds.set_label("view.maximize", s.win.max.map(|_| tr("ui.restore").text));
    displays::update(ui, s);
    crate::kept::update(s, ui);
    let i = SCALES.iter().position(|k| (*k - s.prefs.ui_scale).abs() < 0.01).unwrap_or(1);
    let fits = SCALES.get(i + 1).is_some_and(|k| *k <= max_scale(ui) + 1e-3);
    ui.cmds.enable("ui.larger", if fits { Ok(()) } else { Err(tr("view.largest").text) });
    ui.cmds.enable("ui.smaller", if i > 0 { Ok(()) } else { Err(tr("view.smallest").text) });
}
pub fn go_page(s: &mut Session, ui: &mut Ui, p: Page) {
    if p != s.page {
        s.last_page = s.page;
        s.page = p;
        // what fills the page belongs to the page it was maximised on
        s.win.max = None;
        s.keep_view();
    }
    crate::photo_desk::turn(s, ui);
    if p == Page::Deliver {
        s.win.deliver_dot = None;
    }
    // what somebody opened stays where they find it again, and the bar does not move under them
    if p.for_some() {
        let _ = layout::hide_page(ui, p, false);
    }
    ui.relayout();
}
/// Picture on the whole display (4.10).
pub fn set_cinema(s: &mut Session, ui: &mut Ui, on: bool) {
    if s.win.cinema == on {
        return;
    }
    s.win.cinema = on;
    if on {
        let id = ui.focus();
        s.win.keys_back = (!id.is_none()).then(|| (id, ui.focus_ring(id), 4));
    }
    // a window over the display is there and gone at once; a host that has none of them goes full screen
    if displays::home(s).is_some() {
        s.win.cinema_full = false;
    } else if on && !ui.plat.fullscreen() {
        s.win.cinema_full = true;
        ui.plat.toggle_fullscreen();
    } else if !on && std::mem::take(&mut s.win.cinema_full) && ui.plat.fullscreen() {
        ui.plat.toggle_fullscreen();
    }
    ui.relayout();
}
fn scale(s: &mut Session, ui: &mut Ui, d: i32) {
    let i = SCALES.iter().position(|k| (*k - s.prefs.ui_scale).abs() < 0.01).unwrap_or(1) as i32;
    let j = (i + d).clamp(0, SCALES.len() as i32 - 1) as usize;
    let mut p = s.prefs.clone();
    p.ui_scale = SCALES[j];
    s.set_prefs(p);
    let h = trf("view.size", &[("v", &format!("{:.0} %", SCALES[j] * 100.0))]);
    ui.set_hint(&h);
    ui.relayout();
}
pub fn run(s: &mut Session, ui: &mut Ui, id: &str, phase: CmdPhase) -> bool {
    // compare, bypass and key act while held and toggle when tapped
    if ["viewer.compare", "viewer.bypass", "viewer.key"].contains(&id)
        && matches!(phase, CmdPhase::Begin | CmdPhase::Press | CmdPhase::Revert)
    {
        if let Some(v) = toggle(s, id) {
            *v = !*v;
        }
        // (the key that hid them brings them back)
        if id == "viewer.bypass" && s.page == Page::Photo {
            let key = ui.cmds.shortcut(id).map_or_else(|| ui.cmds.label(id), |k| k.label());
            let text = if s.toggles.bypass { trf("here.hidden", &[("key", &key)]) } else { tr("here.shown").to_string() };
            ui.say(&text)
        }
        if id == "viewer.compare" && s.toggles.compare {
            s.viewer.tiles = Default::default();
            // (a comparison has no handles: the crop by hand of a photo ends, its crop stays)
            crate::photo_crop::end(ui, s);
        }
        ui.repaint();
        return true;
    }
    if let Some(i) = CHANNEL_IDS.iter().position(|x| *x == id) {
        // the one that is shown goes back to the picture
        s.viewer.channel = if s.viewer.channel == CHANNELS[i] { CHANNELS[0] } else { CHANNELS[i] };
        ui.repaint();
        return true;
    }
    if id == "app.shortcuts" {
        s.win.keys = match (phase, s.win.keys) {
            (CmdPhase::Begin, Overlay::Off) => Overlay::Peek,
            (CmdPhase::Tap, Overlay::Peek) => Overlay::Kept,
            (CmdPhase::Press, Overlay::Off) => Overlay::Kept,
            (CmdPhase::End, Overlay::Kept) | (CmdPhase::Begin, Overlay::Kept) => Overlay::Kept,
            (CmdPhase::End | CmdPhase::Tap | CmdPhase::Press, _) => Overlay::Off,
            (_, k) => k,
        };
        ui.relayout();
        return true;
    }
    if !acts(phase) {
        return false;
    }
    if id == "page.hide" {
        let p = s.page;
        if layout::hide_page(ui, p, true).is_ok() {
            // the one that was open before, else the first that is there
            let next = [s.last_page].into_iter().chain(crate::session::PAGES).find(|q| *q != p && !layout::page_hidden(ui, *q));
            if let Some(q) = next {
                go_page(s, ui, q)
            }
        }
        return true;
    }
    if id == "page.showAll" {
        for p in crate::session::PAGES {
            let _ = layout::hide_page(ui, p, false);
        }
        return true;
    }
    if let Some(p) = id.strip_prefix("page.") {
        let next = if p == "last" { s.last_page } else { Page::parse(p).unwrap_or(s.page) };
        if p == "last" && next == s.page {
            // no other page was open yet
            let what = ui.cmds.label(id);
            s.say(ui, trf("said.nothing", &[("what", &what)]));
        }
        go_page(s, ui, next);
        return true;
    }
    if crate::chat::run(s, ui, id) || crate::point::run(s, ui, id) {
        ui.relayout();
        return true;
    }
    if let Some(p) = COMMANDS.into_iter().find(|p| p.command() == id) {
        let portrait = ui.size().x < ui.size().y;
        match p {
            PanelId::Browser if portrait => s.win.drawer[0] ^= true,
            PanelId::Inspector if portrait => s.win.drawer[1] ^= true,
            _ => layout::toggle(ui, s.page, p),
        }
        ui.relayout();
        return true;
    }
    if let Some(v) = toggle(s, id) {
        *v = !*v;
        ui.repaint();
        return true;
    }
    match id {
        "extensions.install" => crate::extensions::install(s, ui),
        "notes.show" | "notes.refused" | "notes.read" => crate::notes::open(s, ui, id),
        "unsaved.show" => crate::unsaved::open(s, ui),
        "solo.end" => s.end_solo(ui),
        "toggle.autoKey" => {
            let on = !s.app.auto_key();
            s.run(ui, "keyframe", json!({"op": "auto", "on": on}));
            ui.repaint();
        }
        "way.clear" => crate::awake::way::clear(s, ui),
        "gpu.show" => s.win.pop = Some(crate::win::Pop::Gpu),
        "health.show" => s.win.pop = Some(crate::win::Pop::Health),
        "library.undo" => _ = super::taken::restore(s, ui),
        "result.show" => super::answer::show(s, ui),
        "view.verticalLayout" => {
            let on = !layout::wants_vertical(ui);
            ui.persist.set_bool("layout/vertical", on);
            ui.relayout()
        }
        "view.quickStrip" => crate::quick_strip::toggle(ui),
        "layout.fastCut" => _ = crate::workspaces::load(s, ui, crate::workspaces::FAST_CUT),
        "layout.reset" => {
            let before = (ui.persist.save(), s.win.max);
            layout::reset(ui, s.page);
            s.win.max = None;
            if before == (ui.persist.save(), None) {
                let what = ui.cmds.label(id);
                s.say(ui, trf("said.nothing", &[("what", &what)]));
            }
        }
        "viewer.cinema" => {
            let on = !s.win.cinema;
            set_cinema(s, ui, on)
        }
        "window.fullscreen" => ui.plat.toggle_fullscreen(),
        "window.second" => {
            let on = s.win.second.is_none();
            displays::set_second(ui, s, on)
        }
        "viewer.feed" => displays::toggle_feed(ui, s),
        "pipeline.show" => s.win.pop = Some(Pop::Pipeline),
        "agent.panel" => s.win.pop = Some(Pop::Agent),
        "agent.replay" if s.driven => ui.held_back("the person at this Mac opens a replay: it stands over their work"),
        "agent.replay" => crate::replay::show(s, "", None),
        "agent.watch" => {
            let on = crate::replay::live::on(ui);
            crate::replay::live::set(ui, !on);
            ui.say(tr(if on { "agent.off" } else { "replay.live_on" }).text)
        }
        "play.resolution" => s.win.pop = Some(Pop::Resolution),
        "play.check" => crate::play_check::start(s, ui),
        "play.follow" => {
            s.tl.follow = match s.tl.follow {
                Follow::Page => Follow::Continuous,
                Follow::Continuous => Follow::Off,
                Follow::Off => Follow::Page,
            };
            let v = match s.tl.follow {
                Follow::Page => tr("view.by_page"),
                Follow::Continuous => tr("view.continuous"),
                Follow::Off => tr("view.off"),
            };
            let h = trf("view.follow", &[("v", v.text)]);
            ui.set_hint(&h);
        }
        "ui.larger" => scale(s, ui, 1),
        "ui.smaller" => scale(s, ui, -1),
        "cache.clear" => clear_cache(s, ui),
        "cache.mark" | "cache.unmark" | "cache.keep" | "cache.letGo" | "clip.renderInPlace" | "clip.revertInPlace" => crate::kept::run(s, ui, id),
        _ => return false,
    }
    ui.relayout();
    ui.repaint();
    true
}
/// Files are removed by the person, or by an agent that holds the right.
fn may_clear(s: &mut Session, ui: &mut Ui) -> bool {
    if s.driven && s.app.activity.operated_by() == "cli" {
        let text = tr("view.cli");
        ui.held_back(text.text);
        s.toast(ui, Toast::new(ToastKind::Warn, text.text));
        return false;
    }
    crate::agent::reach(s, ui, crate::agent::Class::Files, "cache.clear")
}
/// What goes and where is found out first, then it is asked (C-15).
fn clear_cache(s: &mut Session, ui: &mut Ui) {
    if !may_clear(s, ui) || s.win.panels.iter().any(|p| matches!(p, Panel::Cache { .. })) {
        return;
    }
    // an agent that holds the right was asked about by its call
    let agreed = s.driven && s.app.activity.driver().is_some();
    let t = Ticket::new();
    let (t2, w) = (t.clone(), ui.waker());
    sys::spawn("pounce.disk", sys::Qos::UserInitiated, move || {
        t2.set((pn_base::cache_dir(), cache::look()));
        w.wake();
    });
    s.win.panels.push(Panel::Cache { agreed, found: t });
}
/// What was found in the cache: the question, or why there is none.
pub fn cache_found(s: &mut Session, ui: &mut Ui, agreed: bool, dir: PathBuf, found: std::result::Result<cache::Size, cache::NotOwn>) {
    let n = match found {
        Ok(n) => n,
        Err(e) => return not_own(s, ui, &dir, &e),
    };
    if agreed {
        return clear_now(s, ui);
    }
    let folder = dir.to_string_lossy();
    s.win.ask.push_back(Ask {
        key: "cache",
        secret: String::new(),
        title: trf("view.clear_title", &[("folder", &folder)]),
        body: trf("view.clear_body", &[("n", &crate::status::bytes(n.bytes)), ("kept", &crate::status::bytes(n.kept))]),
        safe: tr("ui.cancel").text.into(),
        proceed: tr("view.clear_do").text.into(),
        then: Box::new(|s, ui| {
            if may_clear(s, ui) {
                clear_now(s, ui)
            }
        }),
        otherwise: None,
        cancel: None,
    });
    ui.relayout();
}
fn not_own(s: &mut Session, ui: &mut Ui, dir: &Path, e: &cache::NotOwn) {
    logw!("cache", "not cleared: {}: {e}", dir.display());
    let why = tr(match e {
        cache::NotOwn::Missing(_) => "view.own_missing",
        cache::NotOwn::Link => "view.own_link",
        cache::NotOwn::Mount => "view.own_mount",
        cache::NotOwn::NoMarker => "view.own_none",
        cache::NotOwn::Other => "view.own_other",
        cache::NotOwn::Copied => "view.own_copied",
    });
    let text = trf("view.not_cleared", &[("folder", &dir.to_string_lossy()), ("why", why.text)]);
    ui.held_back(text.as_str());
    s.toast(ui, Toast::new(ToastKind::Warn, text));
}
fn clear_now(s: &mut Session, ui: &mut Ui) {
    let memory = pn_media::cache::stats().bytes;
    pn_media::cache::clear();
    s.app.engine.thumbs.clear();
    s.app.engine.cache.ram.clear();
    let t = Ticket::new();
    s.win.panels.push(Panel::Cleared { memory, done: t.clone() });
    // (without a window nothing of the person's own folders is touched)
    let sandboxed = std::env::var_os("POUNCE_HOME").is_some_and(|h| !h.is_empty());
    if !s.real && !sandboxed {
        return t.set((PathBuf::new(), Ok(Default::default())));
    }
    // files that are in use stay readable for who has them open
    s.tasks.spawn(tr("view.clearing").text, "cache", ui.waker(), move |task| {
        let dir = pn_base::cache_dir();
        let all = cache::size().files.max(1);
        let r = cache::clear(&|n| {
            task.progress(n as f32 / all as f32, "");
            !task.cancelled()
        });
        t.set((dir, r));
        Ok(())
    });
}
pub fn cache_cleared(s: &mut Session, ui: &mut Ui, memory: u64, dir: PathBuf, r: std::result::Result<cache::Cleared, cache::NotOwn>) {
    let c = match r {
        Ok(c) => c,
        Err(e) => return not_own(s, ui, &dir, &e),
    };
    for (n, e) in &c.failed {
        logw!("cache", "{n} stays: {e}")
    }
    let mut text = trf("view.cleared", &[("n", &crate::status::bytes(memory + c.bytes))]);
    if c.left > 0 {
        text += &trf("view.left", &[("n", &c.left.to_string())])
    }
    s.toast(ui, Toast::new(ToastKind::Ok, text));
}
/// What a person should know of the place they chose for the cache, once.
pub fn cache_note(s: &mut Session, ui: &mut Ui) {
    let n = cache::note();
    if n == s.win.cache_note {
        return;
    }
    let (key, at, what) = match &n {
        None => {
            s.win.cache_note = None;
            return;
        }
        Some(cache::Note::Beside { chosen, own }) => ("view.cache_beside", chosen, own.to_string_lossy().into_owned()),
        Some(cache::Note::Unusable { chosen, why }) => ("view.cache_unusable", chosen, why.clone()),
    };
    let text = trf(key, &[("chosen", &at.to_string_lossy()), ("what", &what)]);
    s.win.cache_note = n;
    s.toast(ui, Toast::new(ToastKind::Warn, text));
}
impl Session {
    /// Ends every solo: of the project (tracks, one step) and of the view (nodes, windows, clips).
    pub fn end_solo(&mut self, ui: &mut Ui) {
        self.solo.clear();
        let t: Vec<String> =
            self.seq().map(|q| q.tracks().filter(|t| t.solo).map(|t| format!("track:{}", t.id)).collect()).unwrap_or_default();
        if !t.is_empty() {
            let ops: Vec<_> = t
                .iter()
                .map(
                    |t| json!({"tool": "track", "args": {"op": "set", "track": t.trim_start_matches("track:"), "values": {"solo": false}}}),
                )
                .collect();
            let label = ui.cmds.label("object.solo");
            self.run(ui, "batch", json!({"ops": ops, "label": label}));
        }
        ui.repaint();
    }
}
