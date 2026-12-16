//! Top bar (what is open) and bottom bar (where you are, what is on, what is running): identical on every page (G-90, ui-spec 4.2, 4.3).
use crate::layout;
use crate::objects::{Kind, Obj};
use crate::session::{PAGES, Session};
use crate::status::{Status, bytes, percent, span};
use crate::tasks::TaskState;
use crate::verbs::view::{CLUSTER, PHOTO_CLUSTER};
use crate::win::Pop;
use crate::{agent, files, menus, pipeline};
use pn_base::{Rect, rect, vec2};
use pn_color::Transfer;
use pn_engine::export::JobStatus;
use pn_model::JobState;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("bar.top", "Top bar", "顶栏"),
    ("bar.bottom", "Bottom bar", "底栏"),
    ("bar.unsaved", "Unsaved changes", "未存储的更改"),
    ("bar.saved_at", "Saved at {t}", "已于 {t} 存储"),
    ("bar.changed_at", "Last change at {t}", "最后更改于 {t}"),
    ("bar.never_saved", "Never saved", "从未存储"),
    ("bar.writing", "Saving", "正在存储"),
    ("bar.read_only", "Opened read-only", "以只读方式打开"),
    ("bar.read_only_chip", "Read-only", "只读"),
    ("bar.read_only_why", "Edits are refused and nothing is written. Save a copy to change it", "无法编辑，也不会写入；如需修改请存储副本"),
    ("bar.shared", "Open on several computers", "多台电脑同时打开"),
    ("bar.shared_with", "Open here as well", "同时打开者"),
    ("bar.shared_alone", "Nobody else has it open", "没有其他人打开"),
    ("bar.shared_locks", "Kept from others", "已锁定"),
    ("bar.shared_news", "Others have saved changes", "他人已存储更改"),
    ("bar.shared_live", "What others save comes in by itself", "他人存储的更改会自动合入"),
    ("bar.projects", "Open projects", "打开的项目"),
    ("bar.autosave", "Saved by itself {n} s after the last change", "最后一次更改 {n} 秒后自动存储"),
    ("bar.journaled", "Every change is in the journal", "每次更改都已写入日志"),
    ("bar.auto", "Auto", "自动"),
    ("bar.hdr_on", "HDR output · the display shows HDR", "HDR 输出 · 显示器正在显示 HDR"),
    ("bar.hdr_peak", "Peak of the display", "显示器峰值"),
    ("bar.hdr_peak_is", "×{m} · {n} nits", "×{m} · {n} nits"),
    ("bar.reference", "Reference mode", "参考模式"),
    ("bar.reference_on", "On · exact up to ×{m}", "已开启 · ×{m} 以内准确"),
    ("bar.reference_off", "Off", "未开启"),
    ("bar.reference_why", "Without a reference mode the display's brightness decides how bright white is.", "不在参考模式时，白色的亮度由显示器亮度决定。"),
    ("bar.hdr_off", "HDR output · the display is not in HDR mode", "HDR 输出 · 显示器未处于 HDR 模式"),
    ("bar.rate", "Frame rate", "帧率"),
    ("bar.resolution", "Playback resolution", "播放分辨率"),
    ("bar.res_now", "Now {n}", "当前 {n}"),
    ("bar.no_timeline", "No timeline", "没有时间线"),
    ("bar.timelines", "Timelines", "时间线"),
    ("bar.cache", "Cache", "缓存"),
    ("bar.dropped", "Dropped", "掉帧"),
    ("bar.disk", "Free space", "可用空间"),
    ("bar.jobs", "Background work", "后台任务"),
    ("bar.no_notices", "Nothing to report", "没有通知"),
    ("bar.no_jobs", "Nothing is running", "没有后台任务"),
    ("bar.go_on", "Resume background work", "继续后台任务"),
    ("bar.memory", "Memory", "内存"),
    ("bar.on_disk", "On disk", "磁盘"),
    ("bar.hits", "Found in cache", "命中"),
    ("bar.limit", "Limit", "上限"),
    ("bar.five", "Highest in 5 s", "5 秒最高"),
    ("bar.picture_ms", "Picture", "画面"),
    ("bar.interface_ms", "Interface", "界面"),
    ("bar.gpu_now", "Now", "当前"),
    ("bar.shown", "Shown", "已显示"),
    ("bar.fps", "Rate", "帧率"),
    ("bar.drop_advice", "Proxies or a lower playback resolution make playback lighter", "使用代理或降低播放分辨率可减轻负担"),
    ("bar.drop_none", "No frame was dropped since playback started", "开始播放以来没有掉帧"),
    ("bar.volume", "Volume of the renders", "渲染所在的卷"),
    ("bar.done", "Done", "完成"),
    ("bar.failed", "Failed", "失败"),
    ("bar.cancelled", "Cancelled", "已取消"),
    ("bar.queued", "Queued", "等待"),
    ("bar.left", "{t} left", "剩余 {t}"),
    ("bar.status", "Status", "状态"),
    ("bar.second", "Second display", "第二显示器"),
    ("bar.pages", "Pages in this bar", "此栏中的页面"),
    ("bar.panels", "Panels", "面板"),
    ("bar.app", "Pounce", "Pounce"),
    ("bar.project", "Project", "项目"),
    ("bar.timeline", "Timeline", "时间线"),
    ("bar.reading", "Reading {name}", "正在读取 {name}"),
    ("second.title", "Second display", "第二显示器"),
    ("second.reference", "Reference", "参考"),
    ("second.grade", "Grade", "调色"),
];

#[derive(Default)]
pub struct Bars {
    pub status: Status,
    /// Name being edited in place.
    edit: Option<(Obj, String)>,
    find: String,
    run: Option<(u64, f64)>,
}
/// Name (or its picture) and value of a thing of the status cluster: values never move their neighbours, there is room for the longest.
fn item_widths(ui: &mut Ui, p: Pop, name: &str, val: &str, wide: bool) -> (f32, f32) {
    let room = match p {
        Pop::Disk => "888.8 GB",
        Pop::Dropped => "888",
        _ => "100 %",
    };
    let value = ui.draw.text.width(room, N11).ceil().max(ui.draw.text.width(val, N11).ceil());
    (if wide { ui.draw.text.width(name, T11).ceil() } else { 14.0 }, value)
}
/// Short name of a colour space: "S-Log3", "DI", "709 2.4".
pub fn short_space(id: &str) -> String {
    if let Some(u) = pn_color::closed(id) {
        return u.name.into();
    }
    match pn_color::find_space(id).map(|s| s.id) {
        Some("davinci-intermediate") => "DI".into(),
        Some("rec709") => "709 2.4".into(),
        Some("rec709-g22") => "709 2.2".into(),
        Some("rec709-scene") => "709".into(),
        Some("display-p3") => "P3".into(),
        Some("p3d65-g26") => "P3 2.6".into(),
        Some("p3d65-g24") => "P3 2.4".into(),
        Some("rec2020") => "2020 2.4".into(),
        Some("pq") => "PQ".into(),
        Some("p3d65-pq") => "P3 PQ".into(),
        Some("hlg") => "HLG".into(),
        Some("logc3-awg3") => "LogC3".into(),
        Some(x) => {
            let d = pn_color::find_space(x).map_or(x, |s| s.name);
            let v = pn_color::find_space(x).map_or("", |s| s.vendor);
            let n = d.split(" / ").next().unwrap_or(d);
            let n = n.split(" (").next().unwrap_or(n);
            n.strip_prefix(v).map(str::trim).filter(|s| s.len() > 3).unwrap_or(n).into()
        }
        None => id.into(),
    }
}
/// Resolved pipeline of the target as the chip shows it.
pub struct PipeText {
    pub full: String,
    /// Output space only.
    pub short: String,
    pub auto: bool,
    /// Detected with little confidence.
    pub unsure: bool,
}
pub fn pipeline_text(s: &Session) -> Option<PipeText> {
    use pn_model::PipelineMode as M;
    let out = short_space(&s.f.p.color_shown().output);
    let work = short_space(&s.f.p.color.working);
    let Some(c) = s.target_clip().filter(|c| c.media != 0) else {
        return s.seq().map(|_| PipeText { full: format!("{work} → {out}"), short: out, auto: false, unsure: false });
    };
    let m = s.f.p.read_by(&c);
    let pl = s.f.p.resolve_pipeline(c.grade.as_deref(), m.as_deref());
    let src = m.as_ref().map(|m| short_space(m.color_space())).unwrap_or_default();
    let auto = m.as_ref().is_some_and(|m| m.color_space_override.is_empty() && !m.info.color_space.is_empty());
    let unsure = auto && m.as_ref().is_some_and(|m| m.info.color_confidence < 0.6);
    let full = match pl.mode {
        M::Lut => format!("LUT · {src} → {out}"),
        M::Bypass => format!("{} · {out}", tr("shell.bypassed")),
        _ => format!("{src} → {work} → {out}"),
    };
    Some(PipeText { full, short: out, auto, unsure })
}
/// The frame as it is stored, and the shape of its pixels where they are not square: "1440 × 1080 · 4:3".
pub fn frame_text((w, h): (u32, u32), pixels: Option<pn_model::pixels::Pixels>) -> String {
    let aspect = pixels.map_or(String::new(), |p| format!(" · {}", p.name()));
    format!("{w} × {h}{aspect}")
}
pub fn rate_text(q: &pn_model::Sequence) -> String {
    let f = q.rate.fps();
    let t = if (f - f.round()).abs() < 1e-3 { format!("{}", f.round()) } else { format!("{f:.3}").trim_end_matches('0').to_string() };
    num!("{t}{}", if q.drop_frame { " DF" } else { "" })
}
fn is_hdr(s: &Session) -> bool {
    matches!(pn_color::space(&s.f.p.color_shown().output).tf, Transfer::Pq | Transfer::Hlg)
}
struct ChipLook<'a> {
    icon: &'a str,
    text: &'a str,
    ink: Color,
    icon_ink: Color,
    warn: bool,
    open: bool,
}
fn chip_w(ui: &mut Ui, icon: bool, text: &str, warn: bool) -> f32 {
    let tw = if text.is_empty() { 0.0 } else { ui.draw.text.width(text, T11.weight(500)).ceil() };
    let iw = if icon { 14.0 } else { 0.0 };
    let gap = if icon && !text.is_empty() { 4.0 } else { 0.0 };
    16.0 + iw + gap + tw + if warn { 18.0 } else { 0.0 }
}
/// Ghost control of the bars: 8 pt padding, icon 14, gap 4 (4.2).
fn chip(ui: &mut Ui, key: &str, name: &str, r: Rect, l: &ChipLook) -> Response {
    let t = ui.theme;
    let id = ui.make_id(key);
    let o = ui.interact(r, id, Sense::PART);
    let hv = if o.unavailable { 0.0 } else { ui.hover(id, o.hovered) };
    if l.open {
        ui.draw.rrect(r, R3, t.bg_on);
    } else if o.held && o.hovered {
        ui.draw.rrect(r, R3, t.bg_pressed);
    } else if hv > 0.0 {
        ui.draw.rrect(r, R3, t.bg_hover.fade(hv));
    }
    let ink = |c: Color| if hv > 0.5 || l.open { t.promote(c) } else { c };
    let mut c = r.inset2(8.0, 0.0);
    if !l.icon.is_empty() {
        let i = c.cut_l(14.0);
        ui.draw.icon(i, l.icon, 14.0, ink(l.icon_ink));
        c.cut_l(4.0);
    }
    if l.warn {
        let i = c.cut_r(14.0);
        ui.draw.icon(i, "warning", 14.0, t.warn);
        c.cut_r(4.0);
    }
    ui.draw.text_elided(c, l.text, T11.weight(500), ink(l.ink), Align::Left, Elide::End);
    let text = l.text.to_string();
    ui.node(id, key, r, Role::Button, name, |n| {
        n.value(text).flag(Flags::EXPANDED, l.open);
    });
    if o.hovered {
        ui.set_hint(name);
    }
    o
}
impl Bars {
    pub fn top(&mut self, s: &mut Session, ui: &mut Ui, r: Rect) {
        let t = ui.theme;
        ui.draw.rect(r, t.bg_header);
        let hair = ui.draw.hair();
        ui.draw.rect(rect(r.x, r.b() - hair, r.w, hair), t.bg_app);
        ui.push_scope_id(Id::new("top"), "top");
        ui.title_bar(r);
        self.status.tick(s, ui);
        let inset = ui.plat.titlebar_inset();
        let x0 = r.x
            + if ui.plat.fullscreen() {
                12.0
            } else if inset > 0.0 {
                inset
            } else {
                84.0
            };
        let cy = r.cy();
        // ---------------------------------------------------------------- what there is to show
        let project = s.name(&Obj::Project);
        let seq = s.seq().cloned();
        let none = if s.page == crate::session::Page::Photo { "photo.no_album" } else { "bar.no_timeline" };
        let timeline = seq.as_ref().map_or(tr(none).text.to_string(), |q| q.name.clone());
        let pipe = pipeline_text(s);
        let hdr = is_hdr(s);
        // (photos stand still)
        let rate = seq.as_ref().filter(|q| !q.album).map(|q| rate_text(q));
        let res = resolution_text(s);
        let ag = agent::chip(s, t);
        let several = s.app.engine.doc.several();
        let pw = (ui.draw.text.width(&project, T12.weight(600)).ceil() + 2.0).clamp(16.0, 240.0);
        let tw = (ui.draw.text.width(&timeline, T12).ceil() + 24.0).clamp(60.0, 240.0);
        let pipe_full = pipe.as_ref().map(|p| if p.auto { format!("{} {}", p.full, tr("bar.auto")) } else { p.full.clone() });
        let warn = pipe.as_ref().is_some_and(|p| p.unsure);
        // ---------------------------------------------------------------- what fits (4.2, collapse order)
        let w = |ui: &mut Ui, step: u32| -> ([f32; 7], f32) {
            let p = if step >= 6 { pw.min(120.0) } else { pw };
            let q = if step >= 5 { tw.min(120.0) } else { tw };
            let pc = match (&pipe_full, &pipe) {
                (Some(_), Some(_)) if step >= 7 => 0.0,
                (Some(_), Some(p)) if step >= 4 => chip_w(ui, true, &p.short, warn),
                (Some(f), _) => chip_w(ui, true, f, warn).min(260.0),
                _ => 0.0,
            };
            let hc = if hdr { 40.0 } else { 0.0 };
            let rc = match &rate {
                Some(r) if step < 2 => chip_w(ui, false, r, false),
                _ => 0.0,
            };
            let sc = chip_w(ui, true, if step >= 3 { "" } else { &res }, false);
            let ac = chip_w(ui, true, if step >= 1 { "" } else { &ag.text }, false);
            let right: f32 =
                [pc, hc, rc, sc, ac].iter().filter(|x| **x > 0.0).map(|x| x + 4.0).sum::<f32>() + 4.0 * 28.0 + 3.0 * 4.0 + 12.0;
            let left = x0 - r.x + 28.0 + 4.0 + p + if several { 18.0 } else { 0.0 } + 10.0 + 4.0 + q + 8.0 + 10.0;
            ([p, q, pc, hc, rc, sc, ac], left + 24.0 + right)
        };
        let mut step = 0;
        let mut size = w(ui, 0);
        while size.1 > r.w && step < 7 {
            step += 1;
            size = w(ui, step);
        }
        let [pw, tw, pc, hc, rc, sc, ac] = size.0;
        // ---------------------------------------------------------------- left
        let mut x = x0;
        let b = rect(x, cy - 14.0, 28.0, 28.0);
        let o = IconButton::new("pounce", Caption::keyed("app", tr("bar.app").text)).large().at(b).show(ui);
        menus::app_menu(s, ui, &o);
        x += 32.0;
        self.name(s, ui, rect(x, cy - 11.0, pw, 22.0), Obj::Project, &project, T12.weight(600), "project", tr("bar.project").text);
        x += pw;
        if several {
            self.projects(s, ui, rect(x, cy - 11.0, 16.0, 22.0));
            x += 18.0;
        }
        ui.draw.icon(rect(x, cy - 5.0, 10.0, 10.0), "chevron_right", 10.0, t.text_4);
        x += 14.0;
        let nr = rect(x, cy - 11.0, tw - 22.0, 22.0);
        match &seq {
            Some(q) => self.name(s, ui, nr, Obj::Timeline(q.id), &timeline, T12, "timeline", tr("bar.timeline").text),
            None => _ = ui.draw.text_elided(nr, &timeline, T12, t.text_3, Align::Left, Elide::Middle),
        }
        self.timelines(s, ui, rect(x + tw - 18.0, cy - 11.0, 20.0, 22.0));
        x += tw + 8.0;
        self.unsaved(s, ui, rect(x - 2.0, cy - 10.0, 14.0, 20.0));
        x += 16.0;
        // (said in words: nothing that is done here is kept)
        if s.app.engine.doc.reading() {
            let text = tr("bar.read_only_chip").text;
            let w = ui.draw.text.width(text, T11.weight(600)).ceil() + 14.0;
            let r = rect(x, cy - 9.0, w, 18.0);
            ui.draw.rrect(r, R3, t.warn.alpha(0.18));
            ui.draw.text_in(r, text, T11.weight(600), t.warn, Align::Center);
            let id = ui.make_id("readonly");
            let o = ui.interact(r, id, Sense::HOVER);
            ui.node(id, "readonly", r, Role::Badge, text, |_| {});
            ui.tooltip(&o, tr("bar.read_only").text, None, Some(tr("bar.read_only_why").text));
        }
        // ---------------------------------------------------------------- right
        let mut x = r.r() - 12.0;
        let mut put = |w: f32, h: f32| {
            x -= w;
            let b = rect(x, cy - h * 0.5, w, h);
            x -= 4.0;
            b
        };
        let (bp, bl, bc) = (put(28.0, 28.0), put(28.0, 28.0), put(28.0, 28.0));
        // no place for what cannot be used
        let bs = ui.cmds.reason("window.second").is_none().then(|| put(28.0, 28.0));
        let ab = put(ac, 22.0);
        let sb = put(sc, 22.0);
        let rb = (rc > 0.0).then(|| put(rc, 22.0));
        let hb = (hc > 0.0).then(|| put(hc, 18.0));
        // (how footage becomes a picture is of film: a photo has its profile)
        let pb = (pc > 0.0 && s.page != crate::session::Page::Photo).then(|| put(pc, 22.0));
        // in reading order, for the keyboard and agents
        if let (Some(b), Some(p)) = (pb, &pipe) {
            let text = if step >= 4 { p.short.clone() } else { pipe_full.clone().unwrap_or_default() };
            let id = ui.id_of("pipeline").child("pop");
            let l = ChipLook { icon: "color_pipeline", text: &text, ink: t.text_2, icon_ink: t.text_2, warn, open: ui.popup_open(id) };
            let name = ui.cmds.label("pipeline.show");
            let o = chip(ui, "pipeline", &name, b, &l);
            ui.tooltip(&o, &p.full, None, warn.then(|| tr("pipe.unsure").text));
            self.pop(s, ui, Pop::Pipeline, &o, 360.0, 0.0, |_, s, ui| pipeline::popover(s, ui));
        } else {
            // the command still needs a place to open at
            let o = Response::new(ui.id_of("pipeline"), rect(sb.x, cy - 11.0, 22.0, 22.0));
            self.pop(s, ui, Pop::Pipeline, &o, 360.0, 0.0, |_, s, ui| pipeline::popover(s, ui));
        }
        if let Some(b) = hb {
            let edr = ui.plat.headroom() > 1.05;
            let c = if edr { t.accent } else { t.warn };
            let id = ui.make_id("hdr");
            let o = ui.interact(b, id, Sense::PART);
            if o.hovered {
                ui.draw.rrect(b, R3, t.bg_hover);
            }
            ui.draw.icon(rect(b.cx() - 7.0, b.y, 14.0, b.h), "hdr", 14.0, c);
            let name = tr(if edr { "bar.hdr_on" } else { "bar.hdr_off" });
            ui.node(id, "hdr", b, Role::Button, "HDR", |n| {
                n.value(name.text);
            });
            ui.tooltip(&o, name.text, None, None);
            self.pop(s, ui, Pop::Hdr, &o, 280.0, 0.0, |_, s, ui| hdr_pop(s, ui));
        }
        if let (Some(b), Some(text), Some(q)) = (rb, &rate, &seq) {
            let l = ChipLook { icon: "", text, ink: t.text_2, icon_ink: t.text_2, warn: false, open: false };
            let o = chip(ui, "rate", tr("bar.rate").text, b, &l);
            ui.tooltip(&o, tr("bar.rate").text, None, None);
            if o.clicked {
                s.click(Obj::Timeline(q.id), None);
                s.set_sub(Obj::Param(format!("timeline:{}.rate", q.id).into()));
                layout::show(ui, s.page, layout::PanelId::Inspector);
            }
        }
        let auto_low = s.viewer.resolution.divisor().is_none() && s.viewer.divisor > 1;
        let id = ui.id_of("resolution").child("pop");
        let l = ChipLook {
            icon: "cache",
            text: if step >= 3 { "" } else { &res },
            ink: if auto_low { t.warn } else { t.text_2 },
            icon_ink: t.text_2,
            warn: false,
            open: ui.popup_open(id),
        };
        // (photos do not play: its place stays free)
        let o = if s.page == crate::session::Page::Photo {
            Response::new(ui.id_of("resolution"), sb)
        } else {
            let o = chip(ui, "resolution", tr("bar.resolution").text, sb, &l);
            ui.tooltip(&o, tr("bar.resolution").text, None, Some(&res));
            o
        };
        self.pop(s, ui, Pop::Resolution, &o, 180.0, 1.0, |_, s, ui| resolution_pop(s, ui));
        let id = ui.id_of("agent").child("pop");
        let l = ChipLook {
            icon: "agent",
            text: if step >= 1 { "" } else { &ag.text },
            ink: ag.ink,
            icon_ink: ag.ink,
            warn: false,
            open: ui.popup_open(id),
        };
        let name = ui.cmds.label("agent.panel");
        let o = chip(ui, "agent", &name, ab, &l);
        ui.tooltip(&o, &name, ui.cmds.shortcut("agent.panel"), Some(&ag.tip));
        self.pop(s, ui, Pop::Agent, &o, 420.0, 1.0, |_, s, ui| agent::popover(s, ui));
        if let Some(b) = bs {
            let o = IconButton::cmd("window.second").large().at(b).show(ui);
            crate::displays::menu(ui, s, &o);
        }
        IconButton::cmd("panel.assistant").large().at(bc).show(ui);
        let o = IconButton::new("layout", Caption::keyed("panels", tr("bar.panels").text)).large().at(bl).show(ui);
        menus::panels_menu(s, ui, &o);
        IconButton::cmd("app.palette").large().at(bp).show(ui);
        ui.pop_scope();
    }
    /// Name of an object in the bar: click selects it, Return renames it, right press its menu.
    fn name(&mut self, s: &mut Session, ui: &mut Ui, r: Rect, o: Obj, name: &str, font: Font, key: &str, kind: &str) {
        let t = ui.theme;
        let on = s.sel.contains(&o);
        if on && s.sub.is_empty() && !crate::photo_albums::names(ui, &o) && ui.command("object.edit") {
            self.edit = Some((o.clone(), name.to_string()));
        }
        // the edit of another name in the bar is left alone
        if let Some((e, mut text)) = self.edit.take_if(|e| e.0 == o) {
            let id = ui.id_of((key, "field"));
            let f = TextField::new(Caption::keyed(key, kind)).at(rect(r.x - 6.0, r.y, r.w.max(120.0) + 12.0, 22.0)).font(font).held();
            let fresh = !ui.state_ref::<bool>(id).is_some_and(|b| *b);
            let out = f.show(ui, &mut text);
            if fresh {
                *ui.state::<bool>(id) = true;
                ui.set_focus(out.id, false);
            }
            if out.ended || out.cancelled || (!fresh && !ui.has_focus(out.id)) {
                let typed = text.trim();
                if !out.cancelled {
                    crate::said::needs_name(s, ui, typed, &name);
                }
                if !out.cancelled && !typed.is_empty() && typed != name {
                    let label = format!("{} · {name}", ui.cmds.label("object.edit"));
                    let done = match e {
                        Obj::Timeline(i) => s.run(
                            ui,
                            "timeline",
                            json!({"op": "rename", "timeline": format!("timeline:{i}"), "name": typed, "label": label}),
                        ),
                        _ => s.run(ui, "project_settings", json!({"op": "set", "values": {"name": typed}, "label": label})),
                    };
                    if done.is_none() {
                        // refused: the field has the text again and says why
                        self.edit = Some((e, text));
                        return;
                    }
                }
                *ui.state::<bool>(id) = false;
            } else {
                self.edit = Some((e, text));
            }
            return;
        }
        let id = ui.make_id(key);
        let resp = ui.interact(r, id, Sense::PART);
        if on {
            ui.draw.rrect(rect(r.x - 4.0, r.y, r.w + 8.0, r.h), R3, t.bg_sel);
        } else if resp.hovered {
            ui.draw.rrect(rect(r.x - 4.0, r.y, r.w + 8.0, r.h), R3, t.bg_hover);
        }
        let d = ui.draw.text_elided(r, name, font, t.text_1, Align::Left, Elide::Middle);
        let addr = s.addr(&o);
        ui.node(id, key, r, Role::Button, name, |n| {
            n.flag(Flags::SELECTED, on).addr = addr.clone();
        });
        if d.w + 0.5 < ui.draw.text.width(name, font) {
            ui.tooltip(&resp, name, None, Some(kind));
        } else {
            ui.tooltip(&resp, kind, None, None);
        }
        if resp.clicked {
            s.click(o.clone(), None);
        }
        if resp.double_clicked {
            // opens: its settings (GT-1)
            layout::show(ui, s.page, layout::PanelId::Inspector);
        }
        if resp.right_clicked && !on {
            s.click(o.clone(), None);
        }
        // (the menu is made only while it is open: the timeline's has some 350 allocations and asks what each command can do)
        if !resp.right_clicked && !ui.popup_open(resp.id.child("menu")) {
            return;
        }
        let extra = match o {
            Obj::Project => {
                Menu::new()
                    .cmds(&["project.settings", "project.save", "project.saveCopy", "project.revert", "project.versions", "project.archive", "project.along", "project.seal", "audio.consents"])
                    .cmds(&["ocio.config", "ocio.cg", "ocio.studio", "ocio.none"])
                    .sub(format!("{}##menu.shared", tr("menu.shared").text), Menu::new().cmds(&["project.merge", "project.share", "project.refresh", "project.cloud"]))
                    .sep()
                    .cmds(&["project.new", "project.open", "project.openBeside", "project.openReadOnly", "project.next", "project.close"])
            }
            Obj::Timeline(i) => menus::timeline_items(s, i),
            _ => Menu::new(),
        };
        menus::object_menu(s, ui, &resp, &o, extra);
    }
    /// Control that lists timelines with search.
    /// Those that are open: pressed, another one is worked in.
    fn projects(&mut self, s: &mut Session, ui: &mut Ui, r: Rect) {
        let t = ui.theme;
        let id = ui.make_id("projects");
        let o = ui.interact(r, id, Sense::PART);
        if o.hovered {
            ui.draw.rrect(r, R3, t.bg_hover);
        }
        ui.draw.icon(r, "chevron_down", 10.0, if o.hovered { t.text_1 } else { t.text_3 });
        let name = tr("bar.projects").text;
        ui.node(id, "projects", r, Role::Button, name, |_| {});
        ui.tooltip(&o, name, None, None);
        let menu = || {
            let m = Menu::new();
            s.app.engine.doc.open_projects().iter().fold(m, |m, x| {
                let said = if x.unsaved { format!("{} ·", x.name) } else { x.name.clone() };
                m.item(&format!("project.{}", x.id), &said).checked(x.active)
            })
        };
        if let Some(v) = ui.menu_button(&o, menu)
            && let Some(id) = v.strip_prefix("project.").and_then(|v| v.parse::<u64>().ok())
        {
            crate::leave::go(s, ui, crate::leave::To::Activate(id))
        }
    }
    fn timelines(&mut self, s: &mut Session, ui: &mut Ui, r: Rect) {
        let t = ui.theme;
        let id = ui.make_id("timelines");
        let o = ui.interact(r, id, Sense::PART);
        if o.hovered {
            ui.draw.rrect(r, R3, t.bg_hover);
        }
        ui.draw.icon(r, "chevron_down", 10.0, if o.hovered { t.text_1 } else { t.text_3 });
        let name = if s.page == crate::session::Page::Photo { tr("photo.albums").to_string() } else { ui.cmds.label("timeline.open") };
        ui.node(id, "timelines", r, Role::Button, &name, |n| {
            n.command = "timeline.open".into();
        });
        ui.tooltip(&o, &name, None, None);
        if o.clicked {
            self.find.clear();
        }
        self.pop(s, ui, Pop::Timelines, &o, 300.0, 0.0, |b, s, ui| b.timeline_list(s, ui));
    }
    fn timeline_list(&mut self, s: &mut Session, ui: &mut Ui) {
        let t = ui.theme;
        ui.row(22.0, |ui| {
            let o = SearchField::new(Caption::keyed("find", tr("bar.timelines").text)).fill().show(ui, &mut self.find);
            if ui.state_ref::<bool>(o.id.child("fresh")).is_none() {
                *ui.state::<bool>(o.id.child("fresh")) = true;
                ui.set_focus(o.id, false);
            }
        });
        ui.space(4.0);
        let p = s.f.p.clone();
        let gone = p.trashed_bins();
        // (the Photo page opens albums alone)
        let photo = s.page == crate::session::Page::Photo;
        // (at a glance: timelines that are not read stay so)
        let mut v: Vec<_> = p.sequences.glances().filter(|q| !gone.contains(&q.bin) && (q.album || !photo) && fuzzy(&self.find, &q.name).is_some()).collect();
        v.sort_by(|a, b| a.name.cmp(&b.name));
        if v.is_empty() {
            let r = ui.alloc_fill(32.0);
            ui.draw.text_in(
                r,
                tr(match () {
                    _ if photo && !p.sequences.glances().any(|q| q.album) => "photo.no_album",
                    _ if p.sequences.is_empty() => "bar.no_timeline",
                    _ => "ui.no_results",
                })
                .text,
                T11,
                t.text_3,
                Align::Center,
            );
        }
        let enter = ui.input.peek_key().is_some_and(|k| k.key == Key::Enter) && ui.key(Key::Enter);
        let mut go = None;
        let area = ui.alloc_fill((v.len() as f32 * 24.0).min(288.0));
        VirtualList::new("list", v.len(), 24.0).show(ui, area, |ui, i, r| {
            let q = &v[i];
            let id = ui.make_id("row");
            let o = ui.press_row("timelines", r, id);
            let on = q.id == p.active_sequence;
            if o.hovered || (i == 0 && !self.find.is_empty()) {
                ui.draw.rrect(r, R3, t.bg_sel);
            }
            let mut c = r.inset2(6.0, 0.0);
            let ic = c.cut_l(16.0);
            ui.draw.icon(ic, if on { "check" } else if q.album { "gallery" } else { "timeline" }, 12.0, if on { t.accent } else { t.text_3 });
            c.cut_l(4.0);
            // (an album has photos, no length)
            let frames = if q.duration.0 <= 0 { 0 } else { q.rate.to_frame(q.duration - pn_base::Time(1)) + 1 };
            let len = if q.album { q.pictures.to_string() } else { q.rate.timecode(frames, q.drop_frame) };
            let lw = ui.draw.text.width(&len, N10).ceil();
            let lr = c.cut_r(lw);
            ui.draw.text_in(lr, &len, N10, t.text_3, Align::Right);
            c.cut_r(8.0);
            ui.draw.text_elided(c, &q.name, T11, t.text_1, Align::Left, Elide::Middle);
            ui.node(id, "row", r, Role::Row, &q.name, |n| {
                n.flag(Flags::CHECKED, on).addr = format!("timeline:{}", q.id);
            });
            if o.clicked || (enter && i == 0) {
                go = Some(q.id);
            }
        });
        if !photo {
            ui.separator();
            ui.row(24.0, |ui| {
                Button::cmd("timeline.new").ghost().show(ui);
            });
        }
        if let Some(i) = go {
            s.run(ui, "timeline", json!({"op": "activate", "timeline": format!("timeline:{i}")}));
            ui.close_popups();
        }
    }
    fn unsaved(&mut self, s: &mut Session, ui: &mut Ui, r: Rect) {
        let t = ui.theme;
        s.win.notes.at = Some(r);
        let writing = s.files.busy();
        let bad = s.files.error().is_some();
        let untouched = crate::notes::unsaved(s);
        let shared = s.app.engine.doc.shared().is_some();
        if !(s.files.unsaved() || writing || s.files.read_only || shared) {
            // its place stays reserved; nothing to press
            self.run = None;
            return;
        }
        let id = ui.make_id("unsaved");
        let o = ui.interact(r, id, Sense::PART);
        if o.hovered {
            ui.draw.rrect(r, R3, t.bg_hover);
        }
        let c = vec2(r.cx(), r.cy());
        if writing {
            ui.draw.ring(c, 4.0, 2.0, t.accent);
        } else if s.files.read_only {
            ui.draw.icon(rect(c.x - 5.0, c.y - 5.0, 10.0, 10.0), "lock", 10.0, t.warn);
        } else if shared && !s.files.unsaved() {
            ui.draw.icon(rect(c.x - 5.0, c.y - 5.0, 10.0, 10.0), "server", 10.0, t.text_2);
        } else {
            ui.draw.circle(c, 3.0, if bad { t.err } else { t.text_2 });
        }
        let name = if writing {
            tr("bar.writing")
        } else if s.files.read_only {
            tr("bar.read_only")
        } else if let Some(u) = &untouched {
            u.0
        } else if shared && !s.files.unsaved() {
            tr("bar.shared")
        } else {
            tr("bar.unsaved")
        };
        let saved = untouched.map_or_else(|| saved_text(s), |u| u.1);
        ui.node(id, "unsaved", r, Role::Badge, name.text, |n| {
            n.value(saved.clone());
        });
        ui.tooltip(&o, name.text, ui.cmds.shortcut("project.save"), Some(&saved));
        self.pop(s, ui, Pop::Unsaved, &o, 280.0, 0.0, |_, s, ui| unsaved_pop(s, ui));
    }
    /// Popover of a control of the bars: pressed, or asked for by a command.
    fn pop(
        &mut self,
        s: &mut Session,
        ui: &mut Ui,
        p: Pop,
        o: &Response,
        w: f32,
        align: f32,
        f: impl FnOnce(&mut Bars, &mut Session, &mut Ui),
    ) {
        let id = o.id.child("pop");
        if o.clicked {
            ui.toggle_popup(id, o.id);
        }
        if s.win.pop == Some(p) {
            s.win.pop = None;
            ui.close_popups();
            ui.open_popup(id, o.id);
        }
        let side = if o.rect.y > ui.size().y * 0.5 { Side::Above } else { Side::Below };
        ui.popup(id, &PopupOpts::new(o.rect, w).side(side).align(align), |ui| f(self, s, ui));
    }
    // ================================================================ bottom bar
    pub fn bottom(&mut self, s: &mut Session, ui: &mut Ui, r: Rect) {
        let t = ui.theme;
        ui.draw.rect(r, t.bg_header);
        let hair = ui.draw.hair();
        ui.draw.rect(rect(r.x, r.y, r.w, hair), t.bg_app);
        let compact = r.w < 1440.0;
        ui.push_scope_id(Id::new("bottom"), "bottom");
        self.pages(s, ui, r, compact);
        // (where the pages end that most people see; more of them take their room)
        let shown = crate::layout::pages_shown(ui, s.page).len().max(PAGES.iter().filter(|p| !p.for_some()).count());
        let first = r.x + shown as f32 * if compact { 72.0 } else { 100.0 } + 12.0;
        let photo = s.page == crate::session::Page::Photo;
        let all: Vec<(&str, usize)> = if photo { PHOTO_CLUSTER.to_vec() } else { CLUSTER.iter().enumerate().map(|(i, id)| (*id, i)).collect() };
        for (id, i) in all {
            let b = rect(first + i as f32 * 24.0, r.cy() - 11.0, 22.0, 22.0);
            let n = if id == "object.solo" { solo_count(s) } else { 0 };
            if n > 0 {
                // the count stands in place of the glyph (4.3)
                let label = if n > 99 { "99+".to_string() } else { n.to_string() };
                let name = ui.cmds.label(id);
                let rid = ui.make_id(id);
                let o = ui.interact(b, rid, Sense::PART);
                ui.draw.rrect(b, R3, t.bg_on);
                ui.draw.text_in(b, &label, N10, if o.hovered { t.accent_hi } else { t.accent }, Align::Center);
                ui.tooltip(&o, &name, ui.cmds.shortcut(id), Some(&label));
                ui.node(rid, id, b, Role::Toggle, &name, |nd| {
                    nd.value(label.clone()).flag(Flags::CHECKED, true).command = id.into();
                    nd.icon_only = true;
                });
                if o.clicked {
                    s.end_solo(ui);
                }
            } else {
                IconButton::cmd(id).at(b).show(ui);
            }
        }
        let left = self.cluster(s, ui, r);
        // behind the toggles, where they end on every page
        let hx = first + CLUSTER.len() as f32 * 24.0 + 12.0;
        self.hint(s, ui, rect(hx, r.y, 0.0, r.h), left - 16.0);
        let o = Response::new(ui.id_of("notices"), rect(hx, r.y + 4.0, 1.0, r.h - 8.0));
        self.pop(s, ui, Pop::Notices, &o, 400.0, 0.0, |_, s, ui| notices_pop(s, ui));
        ui.pop_scope();
    }
    fn pages(&mut self, s: &mut Session, ui: &mut Ui, r: Rect, compact: bool) {
        let t = ui.theme;
        let hair = ui.draw.hair();
        let pw = if compact { 72.0 } else { 100.0 };
        let mut x = r.x;
        for p in crate::layout::pages_shown(ui, s.page) {
            let b = rect(x, r.y + hair, pw, r.h - hair);
            x += pw;
            let cid = p.command();
            let name = tr(cid);
            let id = ui.make_id(cid);
            let o = ui.interact(b, id, Sense::PART);
            ui.accept_first_click(b);
            let on = s.page == p;
            if on {
                ui.draw.rect(b, t.bg_panel);
                ui.draw.slit(vec2(b.x + 13.0, b.cy()), 2.5, 12.0, t.accent, None);
            } else if o.hovered {
                ui.draw.rect(b, t.bg_hover);
            }
            let c = if on || o.hovered { t.text_1 } else { t.text_3 };
            let font = if on { T12.weight(600) } else { T12 };
            let mut tx = b.x + 20.0;
            if !compact {
                ui.draw.icon(
                    rect(tx, b.cy() - 8.0, 16.0, 16.0),
                    p.icon(),
                    16.0,
                    c,
                );
                tx += 22.0;
            }
            ui.draw.text_in(rect(tx, b.y, b.r() - tx, b.h), name.text, font, c, Align::Left);
            if cid == "page.deliver" {
                if let Some(bad) = s.win.deliver_dot {
                    ui.draw.circle(vec2(b.r() - 8.0, b.y + 8.0), 3.0, if bad { t.err } else { t.ok });
                }
            }
            let cmd = ui.cmds.label(cid);
            ui.tooltip(&o, &cmd, ui.cmds.shortcut(cid), None);
            if o.hovered {
                ui.set_hint(&cmd);
            }
            ui.node(id, cid, b, Role::Tab, name.text, |n| {
                n.flag(Flags::SELECTED, on).command = cid.into();
            });
            if o.clicked {
                ui.run(cid);
            }
            let there = ui.make_id(("page-menu", cid));
            if o.right_clicked {
                ui.open_context_menu(there);
            }
            if !ui.popup_open(there) {
                continue;
            }
            let last = PAGES.iter().filter(|q| !crate::layout::page_hidden(ui, **q)).count() == 1;
            let shown: Vec<bool> = PAGES.iter().map(|q| !crate::layout::page_hidden(ui, *q)).collect();
            let pick = ui.context_menu_at(there, || {
                let m = PAGES.iter().zip(&shown).fold(Menu::new().section(tr("bar.pages").text), |m, (q, on)| {
                    let on = *on;
                    m.item(q.id(), tr(q.command()).text).checked(on).unavailable((on && last).then(|| tr("layout.last_page").text))
                });
                m.sep().cmds(&["page.hide", "page.showAll"])
            });
            if let Some(q) = pick.as_deref().and_then(crate::session::Page::parse) {
                let on = !crate::layout::page_hidden(ui, q);
                let _ = crate::layout::hide_page(ui, q, on);
            }
        }
    }
    fn hint(&mut self, s: &mut Session, ui: &mut Ui, at: Rect, right: f32) {
        let t = ui.theme;
        let mut hr = rect(at.x, at.y, (right - at.x).max(0.0), at.h);
        // (a node of a photo is the whole photo or a mask, and a piece of a mask that has no other is the mask)
        let photo = s.page == crate::session::Page::Photo;
        let named = |o: &Obj| match o {
            Obj::Node(k, n) if photo => crate::photo_parts::chip_name(s, *k, *n).or_else(|| s.node(*k, *n).map(crate::photo_parts::node_name)).unwrap_or_default(),
            Obj::Window(k, n, w) if photo => s.node(*k, *n).filter(|x| x.windows.len() > 1).map_or(String::new(), |x| crate::photo_parts::piece_name(x, *w)),
            o => crate::inspector::header::element(s, o),
        };
        let mut path: Vec<String> = s.path().iter().map(named).collect();
        // several targets are counted here as in the Inspector
        if let (Some(p), Some(k)) = (path.first_mut(), s.path().first().map(|o| o.kind())) {
            let n = s.sel.iter().filter(|o| o.kind() == k).count();
            if n > 1 {
                *p = if k == Kind::Clip { s.clips_said(n) } else { crate::inspector::header::title_of(k, n) };
            } else if let Some(of) = crate::photo_desk::whose(s) {
                *p = of
            }
        }
        path.retain(|n| !n.is_empty());
        path.reverse();
        // (how a brush is used needs all of the room)
        let left = if crate::photo_brush::armed(ui).is_some() { String::new() } else { path.join(" · ") };
        let whole = hr;
        if !left.is_empty() && hr.w > 40.0 {
            // (what nothing else is said beside has all of the room; what is said beside it has the room that it needs, and the subject what is left of
            // 45 %, cut at its end: none where that would show nothing)
            let said = ui.hint().to_string();
            // (with the button behind an answer)
            let need = ui.draw.text.width(&said, T11).ceil() + if ui.said().is_some() { 26.0 } else { 0.0 };
            let most = if said.is_empty() { hr.w } else { (hr.w - need).min(hr.w * 0.45) };
            let w = (ui.draw.text.width(&left, T11).ceil() + 16.0).min(most);
            if w >= 40.0 {
                let mut c = hr.cut_l(w);
                c.w -= 12.0;
                ui.draw.text_elided(c, &left, T11, t.text_2, Align::Left, Elide::End);
            }
        }
        let mut hint = ui.hint().to_string();
        // (a hint of what the pointer is on says as much as there is room for, whole: "Exposure · Drag · ⇧ careful")
        while ui.said().is_none() && ui.draw.text.width(&hint, T11).ceil() > hr.w {
            let Some(i) = hint.rfind(" · ").filter(|i| hint[..*i].contains(" · ")) else { break };
            hint.truncate(i)
        }
        // what answered a command (why nothing was done) can be asked about (C-59)
        // (where what is said leaves room for it)
        let w = ui.draw.text.width(&hint, T11).ceil();
        if ui.said().is_some() && w + 26.0 <= hr.w && !s.app.is_copy() {
            let name = ui.cmds.label("assistant.ask");
            let b = rect(hr.x + w + 2.0, hr.cy() - 11.0, 22.0, 22.0);
            IconButton::new("comment", Caption::keyed("hint.ask", name.as_str())).small().at(b).show(ui);
            // (a press ends the answer before anything is drawn: `point::frame`)
            s.win.point.said = Some((b, hint.clone()))
        } else if ui.input.pressed.is_none() {
            s.win.point.said = None
        }
        ui.draw.text_elided(hr, &hint, T11, t.text_3, Align::Left, Elide::End);
        ui.node(Id::new("hint"), "hint", whole, Role::Text, &left, |n| {
            n.value(hint.clone());
        });
    }
    /// Status cluster; returns its left edge.
    fn cluster(&mut self, s: &mut Session, ui: &mut Ui, r: Rect) -> f32 {
        let t = ui.theme;
        let wide = r.w >= 1728.0;
        let mut x = r.r() - 12.0;
        // right to left: disk, GPU, cache, dropped, background work
        let free = self.status.free();
        let disk = free.map_or("—".into(), bytes);
        let dc = match free {
            Some(n) if n < 10_000_000_000 => t.err,
            Some(n) if n < 50_000_000_000 => t.warn,
            _ => t.text_2,
        };
        self.item(s, ui, &mut x, r, Pop::Disk, "disk", "drive", tr("bar.disk").text, &disk, dc, wide, |b, s, ui| b.disk_pop(s, ui));
        let (g, m) = (self.status.gpu, self.status.gpu_max);
        let c = if m > 0.95 { t.warn } else { t.text_2 };
        self.item(s, ui, &mut x, r, Pop::Gpu, "gpu", "gpu", "GPU", &percent(g), c, wide, |b, s, ui| b.gpu_pop(s, ui));
        let st = pn_media::cache::stats();
        let k = st.bytes as f32 / st.budget.max(1) as f32;
        self.item(
            s,
            ui,
            &mut x,
            r,
            Pop::Cache,
            "cache",
            "cache",
            tr("bar.cache").text,
            &percent(k.min(1.0)),
            t.text_2,
            wide,
            |b, s, ui| b.cache_pop(s, ui),
        );
        // photos drop no frames; what comes and goes before it stays where it is on every page
        let n = self.status.dropped.to_string();
        if s.page == crate::session::Page::Photo {
            let (name, value) = item_widths(ui, Pop::Dropped, tr("bar.dropped").text, &n, wide);
            x -= name + 6.0 + value + 16.0
        } else {
            let c = if self.status.growing() { t.warn } else { t.text_2 };
            self.item(s, ui, &mut x, r, Pop::Dropped, "dropped", "film", tr("bar.dropped").text, &n, c, wide, |b, s, ui| b.dropped_pop(s, ui));
        }
        self.jobs(s, ui, &mut x, r);
        self.open(s, ui, &mut x, r);
        self.health(s, ui, &mut x, r);
        // time code that is chased or sent, and its popover while it is open
        let id = ui.id_of("timecode").child("pop");
        if crate::timecode::running(s) || s.win.pop == Some(Pop::Timecode) || ui.popup_open(id) {
            let (word, how) = crate::timecode::light(s);
            // (code that stops coming stops the transport too: nothing else would draw what became of it)
            ui.repaint_after(0.1);
            let c = [t.accent, t.warn, t.err][how.min(2) as usize];
            self.item(s, ui, &mut x, r, Pop::Timecode, "timecode", "clock", tr("tc.title").text, &word, c, wide, |_, s, ui| crate::timecode::popover(s, ui));
        }
        x + 16.0
    }
    /// What is open to devices, ports and scripts; nothing is shown while nothing is.
    fn open(&mut self, s: &mut Session, ui: &mut Ui, x: &mut f32, r: Rect) {
        let t = ui.theme;
        let open = crate::surfaces::open_words(s);
        let id = ui.make_id("open");
        if open.is_empty() && s.win.pop != Some(Pop::Open) && !ui.popup_open(id.child("pop")) {
            return;
        }
        // a camera or a screen in use is red; "Recording" is said of a recording alone
        let eye = open.iter().any(|o| o.0 == pn_commands::doors::Door::Capture && !o.1.is_empty());
        let rec = open.iter().any(|o| o.0 == pn_commands::doors::Door::Capture && o.1.contains(tr("open.recording").text));
        let n = open.len().to_string();
        let nw = ui.draw.text.width("8", N11).ceil();
        let w = 14.0 + 6.0 + nw;
        *x -= w;
        let b = rect(*x, r.y, w, r.h);
        *x -= 16.0;
        let hit = b.inset2(-6.0, 4.0);
        let o = ui.interact(hit, id, Sense::PART);
        let shown = ui.popup_open(id.child("pop"));
        if o.hovered || shown {
            ui.draw.rrect(hit, R3, if shown { t.bg_on } else { t.bg_hover });
        }
        let c = if eye { t.err } else { t.accent };
        ui.draw.icon(rect(b.x, b.cy() - 7.0, 14.0, 14.0), if eye { "record" } else { "link" }, 14.0, c);
        ui.draw.text_in(rect(b.x + 20.0, b.y, nw, b.h), &n, N11, t.promote_if(t.text_2, o.hovered || shown), Align::Left);
        let name = tr(if rec { "open.rec" } else { "open.title" }).text;
        let all = open.iter().map(|(d, w)| if w.is_empty() { crate::surfaces::name(*d).to_string() } else { format!("{} · {w}", crate::surfaces::name(*d)) }).collect::<Vec<_>>().join(", ");
        ui.node(id, "open", hit, Role::Button, name, |nd| {
            nd.value(all.clone());
        });
        ui.tooltip(&o, name, None, Some(&all));
        let mut o = o;
        o.rect = hit;
        self.pop(s, ui, Pop::Open, &o, 320.0, 1.0, |_, s, ui| crate::surfaces::popover(s, ui));
    }
    /// What is wrong with this Mac; nothing is shown while nothing is.
    fn health(&mut self, s: &mut Session, ui: &mut Ui, x: &mut f32, r: Rect) {
        let n = s.app.engine.health.count();
        let id = ui.make_id("health");
        if n == 0 && s.win.pop != Some(Pop::Health) && !ui.popup_open(id.child("pop")) {
            return;
        }
        let t = ui.theme;
        *x -= 14.0;
        let b = rect(*x, r.y, 14.0, r.h);
        *x -= 16.0;
        let hit = b.inset2(-6.0, 4.0);
        let mut o = ui.interact(hit, id, Sense::PART);
        let shown = ui.popup_open(id.child("pop"));
        if o.hovered || shown {
            ui.draw.rrect(hit, R3, if shown { t.bg_on } else { t.bg_hover });
        }
        ui.draw.icon(rect(b.x, b.cy() - 7.0, 14.0, 14.0), "warning", 14.0, if n > 0 { t.err } else { t.text_3 });
        let (name, all) = (tr("health.title").text, s.app.engine.health.list().iter().map(crate::health::text).collect::<Vec<_>>().join(", "));
        ui.node(id, "health", hit, Role::Button, name, |nd| {
            nd.value(all.clone());
            nd.icon_only = true;
        });
        ui.tooltip(&o, name, None, Some(&all));
        if n > 0 {
            // (room on a disk, a volume that is back: seen when it is looked at)
            ui.repaint_after(1.0)
        }
        o.rect = hit;
        self.pop(s, ui, Pop::Health, &o, 320.0, 1.0, |_, s, ui| crate::health::popover(s, ui));
    }
    #[allow(clippy::too_many_arguments)]
    fn item(
        &mut self,
        s: &mut Session,
        ui: &mut Ui,
        x: &mut f32,
        r: Rect,
        p: Pop,
        key: &str,
        icon: &str,
        name: &str,
        val: &str,
        c: Color,
        wide: bool,
        f: impl FnOnce(&mut Bars, &mut Session, &mut Ui),
    ) {
        let t = ui.theme;
        let (lw, vw) = item_widths(ui, p, name, val, wide);
        let w = lw + 6.0 + vw;
        *x -= w;
        let b = rect(*x, r.y, w, r.h);
        *x -= 16.0;
        let hit = b.inset2(-6.0, 4.0);
        let id = ui.make_id(key);
        let o = ui.interact(hit, id, Sense::PART);
        let open = ui.popup_open(id.child("pop"));
        if o.hovered || open {
            ui.draw.rrect(hit, R3, if open { t.bg_on } else { t.bg_hover });
        }
        let lit = o.hovered || open;
        if wide {
            ui.draw.text_in(rect(b.x, b.y, lw, b.h), name, T11, t.promote_if(t.text_3, lit), Align::Left);
        } else {
            ui.draw.icon(rect(b.x, b.cy() - 7.0, 14.0, 14.0), icon, 14.0, t.promote_if(t.text_3, lit));
        }
        ui.draw.text_in(rect(b.x + lw + 6.0, b.y, vw, b.h), val, N11, t.promote_if(c, lit), Align::Left);
        let v = val.to_string();
        ui.node(id, key, hit, Role::Button, name, |n| {
            n.value(v);
        });
        ui.tooltip(&o, name, None, None);
        let mut o = o;
        o.rect = hit;
        self.pop(s, ui, p, &o, 300.0, 1.0, f);
    }
    fn jobs(&mut self, s: &mut Session, ui: &mut Ui, x: &mut f32, r: Rect) {
        let t = ui.theme;
        let tasks = s.tasks.list();
        let renders: Vec<JobStatus> = s.app.engine.exporter.list();
        let live: Vec<&JobStatus> = renders.iter().filter(|j| matches!(j.state, JobState::Queued | JobState::Running)).collect();
        let work = crate::kept::work(s);
        let running = tasks.iter().filter(|k| k.state() == TaskState::Running).count() + live.len() + work.iter().filter(|i| i.state.live()).count();
        let failed = work.iter().any(|i| i.state == pn_engine::background::State::Failed) || tasks.iter().any(|k| matches!(k.state(), TaskState::Failed(_))) || (s.win.deliver_dot == Some(true));
        if running == 0 && !failed && s.win.pop != Some(Pop::Jobs) && !ui.popup_open(ui.id_of("jobs").child("pop")) {
            self.run = None;
            return;
        }
        let parts: Vec<f32> = tasks
            .iter()
            .filter(|k| k.state() == TaskState::Running)
            .filter_map(|k| k.fraction())
            .chain(live.iter().map(|j| j.progress))
            .chain(work.iter().filter(|i| i.state.live()).filter_map(|i| i.progress))
            .collect();
        let p = if parts.is_empty() { None } else { Some(parts.iter().sum::<f32>() / parts.len() as f32) };
        // (what failed is said with a word, not with how many run)
        let over = failed && running == 0;
        let n = if over { tr("bar.failed").text.to_string() } else { running.to_string() };
        let nw = ui.draw.text.width(&n, N11).ceil().max(8.0);
        let bw = if over { 0.0 } else { 64.0 + 6.0 };
        let w = 14.0 + 6.0 + bw + nw;
        *x -= w;
        let b = rect(*x, r.y, w, r.h);
        *x -= 16.0;
        let hit = b.inset2(-6.0, 4.0);
        let id = ui.make_id("jobs");
        let o = ui.interact(hit, id, Sense::PART);
        let open = ui.popup_open(id.child("pop"));
        if o.hovered || open {
            ui.draw.rrect(hit, R3, if open { t.bg_on } else { t.bg_hover });
        }
        ui.draw.icon(rect(b.x, b.cy() - 7.0, 14.0, 14.0), "render", 14.0, if failed { t.err } else { t.text_2 });
        let bar = rect(b.x + 20.0, b.cy() - 2.0, 64.0, 4.0);
        if !over {
            ui.draw.rrect(bar, 2.0, t.bg_well)
        }
        if let Some(p) = p {
            ui.draw.rrect(rect(bar.x, bar.y, (64.0 * p.clamp(0.0, 1.0)).max(2.0), 4.0), 2.0, t.accent);
        }
        ui.draw.text_in(rect(bar.x + bw, b.y, nw, b.h), &n, N11, if failed { t.err } else { t.text_2 }, Align::Left);
        let name = tr("bar.jobs").text;
        ui.node(id, "jobs", hit, Role::Progress, name, |nd| {
            nd.value(format!("{running}, {}", percent(p.unwrap_or(0.0))));
        });
        ui.tooltip(&o, name, None, None);
        if !live.is_empty() || !work.is_empty() {
            ui.repaint_after(0.25);
        }
        let mut o = o;
        o.rect = hit;
        self.pop(s, ui, Pop::Jobs, &o, 380.0, 1.0, |_, s, ui| jobs_pop(s, ui));
    }
    // ---------------------------------------------------------------- popovers of the status cluster
    fn cache_pop(&mut self, s: &mut Session, ui: &mut Ui) {
        let st = pn_media::cache::stats();
        title(ui, tr("bar.cache").text);
        pair(ui, tr("bar.memory").text, &format!("{} / {}", bytes(st.bytes), bytes(st.budget)));
        let all = (st.hits + st.misses).max(1);
        pair(ui, tr("bar.hits").text, &percent(st.hits as f32 / all as f32));
        let disk = if s.real { self.status.cache_on_disk(ui) } else { None };
        pair(
            ui,
            tr("bar.on_disk").text,
            &format!("{} / {}", disk.map_or("—".into(), bytes), bytes((s.prefs.cache_gb as f64 * 1e9) as u64)),
        );
        ui.space(4.0);
        ui.row(22.0, |ui| {
            Button::cmd("cache.clear").show(ui);
            if Button::new(tr("bar.limit")).ghost().show(ui).clicked {
                show_setting(s, ui, "cache_gb");
            }
        });
        crate::kept::popover(s, ui);
    }
    fn gpu_pop(&mut self, s: &mut Session, ui: &mut Ui) {
        title(ui, &pn_gpu::gpu().name());
        pair(ui, tr("bar.gpu_now").text, &percent(self.status.gpu));
        pair(ui, tr("bar.five").text, &percent(self.status.gpu_max));
        let st = s.app.engine.playback.stats();
        pair(ui, tr("bar.picture_ms").text, &num!("{:.1} ms", st.gpu_ms));
        pair(ui, tr("bar.interface_ms").text, &num!("{:.1} ms + {:.1} ms", ui.stats.cpu_ms, ui.stats.gpu_ms));
        pair(ui, tr("bar.memory").text, &format!("{} / {}", bytes(pn_gpu::gpu().allocated()), bytes(pn_gpu::gpu().recommended_memory())));
    }
    fn dropped_pop(&mut self, s: &mut Session, ui: &mut Ui) {
        let st = s.app.engine.playback.stats();
        title(ui, tr("bar.dropped").text);
        pair(ui, tr("bar.dropped").text, &st.dropped.to_string());
        pair(ui, tr("bar.shown").text, &st.shown.to_string());
        pair(ui, tr("bar.fps").text, &num!("{:.1}", st.fps));
        note(ui, tr(if st.dropped > 0 { "bar.drop_advice" } else { "bar.drop_none" }).text);
        ui.row(22.0, |ui| {
            Button::cmd("toggle.proxy").show(ui);
            Button::cmd("play.resolution").show(ui);
        });
    }
    fn disk_pop(&mut self, s: &mut Session, ui: &mut Ui) {
        title(ui, tr("bar.disk").text);
        let p = crate::status::render_volume(s);
        pair(ui, tr("bar.volume").text, &self.status.free().map_or("—".into(), bytes));
        note(ui, &p.to_string_lossy());
        ui.row(22.0, |ui| {
            let name = ui.cmds.label("media.show");
            if Button::new(Caption::keyed("show", &name)).icon("external").show(ui).clicked {
                ui.plat.reveal(&p);
            }
        });
    }
}
// -------------------------------------------------------------------- parts of popovers
pub fn title(ui: &mut Ui, s: &str) {
    let t = ui.theme;
    let r = ui.alloc_fill(20.0);
    ui.draw.text_elided(r, s, T11.weight(600), t.text_1, Align::Left, Elide::Middle);
}
pub fn pair(ui: &mut Ui, name: &str, val: &str) {
    secret_pair(ui, name, val, "")
}
/// A pair of which a part of the value is for the eyes of the person alone (a code, a passphrase): drawn, and masked wherever the window is read from
/// outside of it (`Node::secret`).
pub fn secret_pair(ui: &mut Ui, name: &str, val: &str, secret: &str) {
    let t = ui.theme;
    let r = ui.alloc_fill(20.0);
    ui.draw.text_in(r, name, T11, t.text_3, Align::Left);
    ui.draw.text_in(r, val, N11, t.text_1, Align::Right);
    ui.node(Id::NONE, name, r, Role::Text, name, |n| {
        n.value(val).secret(secret);
    });
}
pub fn note(ui: &mut Ui, s: &str) {
    let t = ui.theme;
    Label::new(s).wrap(0).color(t.text_3).show(ui);
    ui.space(6.0);
}
/// Select the application and make one of its parameters the subject.
pub fn show_setting(s: &mut Session, ui: &mut Ui, id: &str) {
    ui.close_popups();
    s.click(Obj::App, None);
    s.set_sub(Obj::Param(format!("app.{id}").into()));
    layout::show(ui, s.page, layout::PanelId::Inspector);
}
fn saved_text(s: &Session) -> String {
    match s.files.saved_at() {
        Some(t) => trf("bar.saved_at", &[("t", &files::clock(t))]),
        None if s.f.p.path.is_empty() => tr("bar.never_saved").text.into(),
        None => s.f.p.path.clone(),
    }
}
/// Who else has the film open, what is locked, whether they have saved.
fn shared_pop(s: &mut Session, ui: &mut Ui) {
    let Some(x) = s.app.engine.doc.shared() else { return };
    title(ui, tr("bar.shared_with").text);
    let (present, locks) = x.lately(&s.f.p);
    let others: Vec<_> = present.into_iter().filter(|p| !p.me).collect();
    if others.is_empty() {
        note(ui, tr("bar.shared_alone").text);
    }
    for p in others.iter().take(8) {
        pair(ui, &p.who.to_string(), &p.at);
    }
    if !locks.is_empty() {
        title(ui, tr("bar.shared_locks").text);
        for l in locks.iter().take(8) {
            pair(ui, &l.name, &l.by.to_string());
        }
    }
    if s.app.engine.doc.changed_on_disk().is_some() {
        note(ui, tr("bar.shared_news").text);
    } else if s.app.along.on() {
        note(ui, tr("bar.shared_live").text);
    }
    ui.row(22.0, |ui| {
        Button::cmd("project.refresh").show(ui);
    });
    ui.row(22.0, |ui| {
        Button::cmd("project.share").show(ui);
    });
}
fn unsaved_pop(s: &mut Session, ui: &mut Ui) {
    shared_pop(s, ui);
    if s.app.engine.doc.reading() {
        title(ui, tr("bar.read_only").text);
        note(ui, tr("bar.read_only_why").text);
        ui.row(22.0, |ui| {
            Button::cmd("project.saveCopy").show(ui);
        });
        return;
    }
    crate::notes::state(s, ui);
    if s.files.untouched().is_none() || s.files.read_only {
        title(ui, tr(if s.files.read_only { "bar.read_only" } else { "bar.unsaved" }).text);
        note(ui, &trf("bar.changed_at", &[("t", &files::clock(s.files.changed_at()))]));
        note(ui, &saved_text(s));
    }
    if let Some((p, why)) = s.files.error() {
        let t = ui.theme;
        Label::new(&trf("doc.cannot_save", &[("path", &p.to_string_lossy()), ("reason", &crate::said::why(&why))])).wrap(4).color(t.err).show(ui);
    } else if s.files.untouched().is_some() {
        // nothing is written before somebody asks or changes something
    } else if s.prefs.autosave && !s.f.p.path.is_empty() && !s.files.read_only {
        note(ui, &trf("bar.autosave", &[("n", &format!("{}", s.prefs.autosave_secs))]));
    } else if s.real {
        note(ui, tr("bar.journaled").text);
    }
    ui.row(22.0, |ui| {
        crate::notes::button(s, ui);
        Button::cmd("project.save").show(ui);
        Button::cmd("project.saveCopy").show(ui);
    });
}
fn hdr_pop(s: &mut Session, ui: &mut Ui) {
    let edr = ui.plat.headroom() > 1.05;
    title(ui, "HDR");
    note(ui, tr(if edr { "bar.hdr_on" } else { "bar.hdr_off" }).text);
    pair(ui, tr("pipe.output").text, &short_space(&s.f.p.color_shown().output));
    pair(ui, tr("pipe.peak").text, &format!("{:.0} nits", s.f.p.color_shown().peak_nits));
    pair(ui, "EDR", &num!("×{:.1}", ui.plat.headroom()));
    // the display that the window is on, as it is now: its preset may have been changed
    let Some(d) = ui.plat.displays().into_iter().find(|d| d.main) else { return };
    let peak = trf("bar.hdr_peak_is", &[("m", &num!("{:.1}", d.headroom)), ("n", &format!("{:.0}", d.headroom as f64 * pn_color::HDR_WHITE_NITS))]);
    pair(ui, tr("bar.hdr_peak").text, &peak);
    let on = d.reference > 1.0;
    let said = if on { trf("bar.reference_on", &[("m", &num!("{:.1}", d.reference))]) } else { tr("bar.reference_off").text.to_string() };
    pair(ui, tr("bar.reference").text, &said);
    if !on && d.headroom > 1.02 {
        note(ui, tr("bar.reference_why").text);
    }
}
pub fn resolution_text(s: &Session) -> String {
    match s.viewer.resolution.divisor() {
        Some(d) => format!("1/{d}"),
        None => format!("1/{} {}", s.viewer.divisor.max(1), tr("bar.auto")),
    }
}
fn resolution_pop(s: &mut Session, ui: &mut Ui) {
    use crate::viewer::state::Resolution;
    title(ui, tr("bar.resolution").text);
    let names = [tr("bar.auto").text, "1/1", "1/2", "1/4"];
    let items: Vec<Choice> = ["auto", "full", "half", "quarter"].iter().zip(names).map(|(k, n)| Choice::new(k, n)).collect();
    let mut i = Resolution::ALL.iter().position(|r| *r == s.viewer.resolution).unwrap_or(0);
    if Radio::new(tr("bar.resolution"), &items).show(ui, &mut i).changed {
        let mut p = s.prefs.clone();
        p.resolution = i as u8;
        s.set_prefs(p);
        ui.relayout();
    }
    if s.viewer.resolution == Resolution::Auto {
        note(ui, &trf("bar.res_now", &[("n", &format!("1/{}", s.viewer.divisor.max(1)))]));
        if let Some(r) = s.viewer.reached {
            note(ui, &trf("kept.reached", &[("n", &format!("{:.0}", r.fps)), ("of", &format!("{:.0}", r.wanted))]));
        }
    }
    crate::kept::decode(s, ui);
}
fn jobs_pop(s: &mut Session, ui: &mut Ui) {
    let t = ui.theme;
    title(ui, tr("bar.jobs").text);
    // everything was paused: what it waits for is this
    let all = s.app.engine.background.all_paused();
    if all {
        ui.row(22.0, |ui| {
            if Button::new(Caption::keyed("go_on", tr("bar.go_on").text)).show(ui).clicked {
                s.run(ui, "tasks", json!({"op": "resume", "all": true}));
            }
        });
    }
    let tasks = s.tasks.list();
    let renders = s.app.engine.exporter.list();
    let work = crate::kept::work(s);
    if tasks.is_empty() && renders.is_empty() && work.is_empty() {
        note(ui, tr("bar.no_jobs").text);
        return;
    }
    // why something failed, to its end
    let width = ui.avail().w;
    let why = |e: &str| crate::said::why(e);
    let more = |ui: &mut Ui, e: &str| if e.is_empty() { 0.0 } else { (ui.draw.text.wrap(&why(e), T10, width - JOB_SIDES).height - T10.lh).max(0.0).ceil() };
    let failed = |k: &crate::tasks::Task| if let TaskState::Failed(e) = k.state() { e } else { String::new() };
    let reasons: Vec<String> = tasks.iter().map(failed).chain(renders.iter().map(|j| j.error.clone())).collect();
    let higher: f32 = reasons.iter().map(|e| more(ui, e)).sum();
    let h = ((tasks.len() + renders.len() + work.len()) as f32 * 40.0 + higher).min(320.0);
    let area = ui.alloc_fill(h);
    let mut go = None;
    ScrollArea::vertical("list").gap(0.0).show(ui, area, |ui| {
        for k in &tasks {
            let room = more(ui, &failed(k));
            let r = ui.alloc_fill(40.0 + room);
            let st = k.state();
            let (word, c) = match &st {
                TaskState::Running => (k.fraction().map_or_else(|| span(k.elapsed().as_secs_f64()), percent), t.text_1),
                TaskState::Done => (tr("bar.done").text.into(), t.ok),
                TaskState::Failed(_) => (tr("bar.failed").text.into(), t.err),
                TaskState::Cancelled => (tr("bar.cancelled").text.into(), t.text_3),
            };
            let sub = if let TaskState::Failed(e) = &st { why(e) } else { k.note() };
            let close = job_row(
                ui,
                r,
                &format!("task{}", k.id()),
                k.icon(),
                k.name(),
                &word,
                c,
                &sub,
                k.fraction().filter(|_| st == TaskState::Running),
            );
            if close.1 {
                if st == TaskState::Running { k.cancel() } else { s.tasks.dismiss(k.id()) }
            }
        }
        for i in &work {
            use pn_engine::background::State;
            let r = ui.alloc_fill(40.0);
            let (name, word, sub) = crate::kept::texts(i);
            let c = match i.state {
                State::Failed => t.err,
                State::Done => t.ok,
                State::Running => t.text_1,
                _ => t.text_3,
            };
            let o = job_row(ui, r, &i.id, crate::kept::icon(i), &name, &word, c, &sub, i.progress.filter(|_| i.state.live()));
            // pressing the line pauses it or lets it go on
            if o.0 && i.can_pause {
                let op = if i.why == Some(pn_engine::background::Why::Paused) { "resume" } else { "pause" };
                s.run(ui, "tasks", if all { json!({"op": "resume", "all": true}) } else { json!({"op": op, "id": i.id}) });
            }
            if o.1 {
                if i.state.live() && i.can_cancel {
                    s.run(ui, "tasks", json!({"op": "cancel", "id": i.id}));
                } else {
                    s.app.engine.background.dismiss(&i.id);
                }
            }
        }
        for j in renders.iter().rev() {
            let room = more(ui, &j.error);
            let r = ui.alloc_fill(40.0 + room);
            let (word, c) = match j.state {
                JobState::Queued => (tr("bar.queued").text.to_string(), t.text_3),
                JobState::Running => (percent(j.progress), t.text_1),
                JobState::Done => (tr("bar.done").text.into(), t.ok),
                JobState::Failed => (tr("bar.failed").text.into(), t.err),
                JobState::Cancelled => (tr("bar.cancelled").text.into(), t.text_3),
            };
            let sub = if !j.error.is_empty() {
                why(&j.error)
            } else if let Some(w) = j.held {
                crate::kept::why(w).to_string()
            } else if j.state == JobState::Running {
                num!("{:.1} fps · {}", j.fps, trf("bar.left", &[("t", &span(j.eta))]))
            } else {
                j.path.clone()
            };
            let running = j.state == JobState::Running;
            let o = job_row(ui, r, &format!("job{}", j.id), "render", &j.name, &word, c, &sub, running.then_some(j.progress));
            if o.0 {
                go = Some(j.id);
            }
            if o.1 {
                s.app.engine.exporter.cancel(j.id);
            }
        }
    });
    if let Some(i) = go {
        ui.close_popups();
        crate::verbs::view::go_page(s, ui, crate::session::Page::Deliver);
        s.click(Obj::Job(i), None);
    }
}
/// What a row of them has beside its words.
const JOB_SIDES: f32 = 6.0 + 16.0 + 6.0 + 6.0 + 18.0 + 6.0;
/// (row pressed, close pressed)
#[allow(clippy::too_many_arguments)]
fn job_row(ui: &mut Ui, r: Rect, key: &str, icon: &str, name: &str, word: &str, c: Color, sub: &str, p: Option<f32>) -> (bool, bool) {
    let t = ui.theme;
    let id = ui.make_id(key);
    let o = ui.press_row("jobs", r, id);
    if o.hovered {
        ui.draw.rrect(r, R3, t.bg_sel);
    }
    let mut b = r.inset2(6.0, 4.0);
    let i = b.cut_l(16.0);
    ui.draw.icon(i, icon, 14.0, t.text_2);
    b.cut_l(6.0);
    let x = b.cut_r(18.0);
    ui.push_scope(key);
    let close = IconButton::new("close", Caption::keyed("close", tr("ui.close").text))
        .small()
        .at(rect(x.x, x.cy() - 9.0, 18.0, 18.0))
        .show(ui)
        .clicked;
    ui.pop_scope();
    b.cut_r(6.0);
    let ww = ui.draw.text.width(word, N11).ceil();
    let l1 = b.cut_t(16.0);
    ui.draw.text_in(l1, word, N11, c, Align::Right);
    ui.draw.text_elided(rect(l1.x, l1.y, (l1.w - ww - 8.0).max(0.0), l1.h), name, T11.weight(600), t.text_1, Align::Left, Elide::Middle);
    if let Some(p) = p {
        let l = b.cut_b(4.0);
        ui.draw.rrect(l, 2.0, t.bg_well);
        ui.draw.rrect(rect(l.x, l.y, (l.w * p.clamp(0.0, 1.0)).max(2.0), 4.0), 2.0, t.accent);
    }
    if r.h > 40.0 {
        ui.draw.text_wrapped(b, sub, T10, t.text_3, Align::Left, 0);
    } else {
        ui.draw.text_elided(b, sub, T10, t.text_3, Align::Left, Elide::Middle);
    }
    ui.node(id, key, r, Role::Row, name, |n| {
        n.value(word);
    });
    (o.clicked && !close, close)
}
fn notices_pop(s: &mut Session, ui: &mut Ui) {
    let t = ui.theme;
    let name = ui.cmds.label("app.notices");
    title(ui, &name);
    if s.notices.is_empty() {
        note(ui, tr("bar.no_notices").text);
        return;
    }
    let area = ui.alloc_fill((s.notices.len() as f32 * 24.0).min(288.0));
    let n = s.notices.len();
    VirtualList::new("list", n, 24.0).show(ui, area, |ui, i, r| {
        let x = &s.notices[n - 1 - i];
        let id = ui.make_id("notice");
        let o = ui.press_row("notices", r, id);
        if o.hovered {
            ui.draw.rrect(r, R3, t.bg_sel);
        }
        ui.draw.icon(rect(r.x + 4.0, r.y, 14.0, r.h), x.kind.icon(), 14.0, x.kind.color(t));
        let at = files::clock(x.at);
        let w = ui.draw.text.width(&at, N10).ceil();
        ui.draw.text_in(rect(r.r() - w - 4.0, r.y, w, r.h), &at, N10, t.text_3, Align::Right);
        ui.draw.text_elided(rect(r.x + 24.0, r.y, r.w - 36.0 - w, r.h), &x.text, T11, t.text_1, Align::Left, Elide::End);
        ui.tooltip(&o, &x.text, None, None);
        ui.node(id, "notice", r, Role::Row, &x.text, |_| {});
        if o.clicked {
            ui.plat.set_clipboard_text(&x.text);
        }
    });
}
fn solo_count(s: &Session) -> usize {
    s.solo.len() + s.seq().map_or(0, |q| q.tracks().filter(|t| t.solo).count())
}
// -------------------------------------------------------------------- cinema and second window
/// Timecode and transport in a band over the picture (4.10).
pub fn transport(s: &mut Session, ui: &mut Ui, r: Rect) {
    let t = ui.theme;
    let pb = s.player();
    if let Some(q) = pb.sequence() {
        let tc = q.rate.timecode(q.rate.to_frame(pb.position() + q.start_tc), q.drop_frame);
        ui.draw.text_in(rect(r.x + 16.0, r.y, 200.0, r.h), &tc, N28, t.text_1, Align::Left);
        ui.node(Id::new("cinema-tc"), "timecode", r, Role::Timecode, &tc, |_| {});
    }
    let ids = ["go.start", "selection.prev", "step.back", "play.reverse", "play.toggle", "step.forward", "selection.next", "go.end"];
    let w = ids.len() as f32 * 30.0 - 2.0;
    let mut x = (r.cx() - w * 0.5).round();
    for id in ids {
        let b = rect(x, r.cy() - 14.0, 28.0, 28.0);
        if id == "play.toggle" {
            let on = pb.is_playing();
            IconButton::cmd(id).large().on(on).at(b).show(ui);
        } else {
            IconButton::cmd(id).large().at(b).show(ui);
        }
        x += 30.0;
    }
    let l = rect(x + 12.0, r.cy() - 14.0, 28.0, 28.0);
    IconButton::cmd("play.loop").large().at(l).show(ui);
    let e = rect(r.r() - 44.0, r.cy() - 14.0, 28.0, 28.0);
    IconButton::cmd("viewer.cinema").large().at(e).show(ui);
}
/// "01:00:12:08   709 2.4   3840 × 2160   24" under the picture of the second window.
pub fn info(s: &mut Session, ui: &mut Ui, r: Rect) {
    let t = ui.theme;
    ui.draw.rect(r, t.bg_header);
    let Some(q) = s.seq().cloned() else { return };
    let tc = q.rate.timecode(q.rate.to_frame(s.f.t + q.start_tc), q.drop_frame);
    let mut x = r.x + 10.0;
    for (text, font, c) in [
        (tc, N13, t.text_1),
        (short_space(&s.f.p.color_shown().output), T11, t.text_2),
        (frame_text(q.stored(), q.pixels), N11, t.text_2),
        (rate_text(&q), N11, t.text_2),
    ] {
        let w = ui.draw.text.width(&text, font).ceil();
        ui.draw.text_in(rect(x, r.y, w, r.h), &text, font, c, Align::Left);
        x += w + 16.0;
    }
}
#[allow(unused)]
fn _keep(_: Kind) {}
