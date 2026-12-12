//! Header of the viewer (C-33): what is shown, a badge for everything that changes the picture (G-86, G-87), overlays, version, zoom.
use crate::objects::Obj;
use crate::session::{Axis, Session};
use crate::viewer::picture::ZOOMS;
use crate::viewer::state::*;
use pn_commands::tools::color::versions_of;
use pn_render::viewer::{ASPECTS, Channel, FalseColor, Peaking};
use pn_ui::prelude::*;
use serde_json::json;

/// What the header has to know about the picture below it.
#[derive(Clone, Default)]
pub struct Info {
    pub axis: Axis,
    /// Device pixels per picture pixel.
    pub zoom: f32,
    pub fit: bool,
    pub divisor: u32,
    /// The clip that is the target is not in the picture.
    pub away: bool,
    pub playing: bool,
    pub dropped: u64,
    /// Of what is shown; (0, 0): nothing.
    pub size: (u32, u32),
    /// Width of its pixels over their height.
    pub pixels: (u32, u32),
    pub rate: Option<String>,
    /// Pictures per second: that it should show, and that were shown in the last second, while it plays.
    pub wanted: f32,
    pub fps: Option<f32>,
    /// Faster than its own speed: not every picture is shown.
    pub faster: bool,
}
/// What the header asks of the viewer.
#[derive(Clone, Copy, PartialEq)]
pub enum Ask {
    Fit,
    Zoom(f32),
    /// 100 %.
    Actual,
    Subject,
    /// Larger or smaller by a factor.
    Step(f32),
    GoToTarget,
}
#[derive(Default)]
pub struct Head {
    lost: u64,
    lost_at: f64,
    was_playing: bool,
    began: u64,
}
struct Badge {
    key: &'static str,
    text: String,
    icon: &'static str,
    warn: bool,
    act: Act,
}
#[derive(Clone, Copy, PartialEq)]
enum Act {
    None,
    Run(&'static str),
    Compare,
    Tiles,
    Channel,
    Proof,
    GoTo,
    /// All of it is decoded again.
    Decode,
}
const BADGE: Font = T10;

pub fn channel_name(c: Channel) -> &'static str {
    match c {
        Channel::Color => "RGB",
        Channel::Red => "R",
        Channel::Green => "G",
        Channel::Blue => "B",
        Channel::Luma => "Y",
        Channel::Alpha => "A",
        Channel::Saturation => "S",
    }
}
/// The verb of each (`CHANNELS`).
pub const CHANNEL_IDS: [&str; 7] = ["channel.rgb", "channel.red", "channel.green", "channel.blue", "channel.luma", "channel.alpha", "channel.saturation"];
pub const CHANNELS: [Channel; 7] = [Channel::Color, Channel::Red, Channel::Green, Channel::Blue, Channel::Luma, Channel::Alpha, Channel::Saturation];
/// "65 %"
pub fn percent(z: f32) -> String {
    let p = z * 100.0;
    if p < 9.95 { num!("{p:.1} %") } else { format!("{p:.0} %") }
}
fn divisor_text(d: u32) -> &'static str {
    match d {
        2 => "1/2",
        4 => "1/4",
        _ => "1/1",
    }
}
impl Head {
    pub fn show(&mut self, ui: &mut Ui, s: &mut Session, h: Rect, marked: bool, info: &Info) -> Option<Ask> {
        let t = ui.theme;
        let mut ask = None;
        let hair = ui.draw.hair();
        // the panel has drawn its name; the header says what is shown and leaves room for the badges
        ui.draw.rect(rect(h.x + 12.0, h.y, (h.w - 12.0).max(0.0), h.h - hair), t.bg_header);
        if info.axis == Axis::Timeline && crate::photo_grid::shown(s) {
            crate::photo_grid::head(ui, s, h);
            return None;
        }
        let mut right = h.r() - 6.0;
        // ---------------------------------------------------------------- zoom
        let wide = h.w >= 420.0;
        let z = percent(info.zoom);
        let label = if info.fit && wide { format!("{} {z}", tr("viewer.fit").text) } else { z };
        let w = text_width(ui, &label) + 22.0;
        let r = rect(right - w, h.y, w, h.h);
        right -= w + 2.0;
        let o = drop_button(ui, "zoom", &label, "", r, tr("viewer.zoom").text);
        let picked = ui.menu_button(&o, || {
            let mut m = Menu::new().item("fit", tr("viewer.fit").text).checked(info.fit).icon("zoom_fit").sep();
            for z in ZOOMS {
                m = m.item(&format!("{}", (z * 100.0) as u32), percent(z)).checked(!info.fit && (info.zoom - z).abs() < 0.005);
            }
            m.sep().local("view.actual").local("view.subject").local("view.zoomIn").local("view.zoomOut")
        });
        match picked.as_deref() {
            Some("fit") => ask = Some(Ask::Fit),
            Some("view.actual") => ask = Some(Ask::Actual),
            Some("view.subject") => ask = Some(Ask::Subject),
            Some("view.zoomIn") => ask = Some(Ask::Step(grammar::KEY_ZOOM)),
            Some("view.zoomOut") => ask = Some(Ask::Step(1.0 / grammar::KEY_ZOOM)),
            Some(x) => ask = x.parse::<f32>().ok().map(|p| Ask::Zoom(p / 100.0)).or(ask),
            None => {}
        }
        // ---------------------------------------------------------------- version
        // (those of a photo, or of its set, stand in Info)
        let film = s.page != crate::session::Page::Photo;
        if let Some(c) = s.target_clip().filter(|c| film && c.grade.is_some() && info.axis == Axis::Timeline && h.w >= 360.0 && s.is_video(c.id)) {
            let v = versions_of(&s.f.p, &c);
            let cur = v.iter().position(|v| v.current).unwrap_or(0);
            let names: Vec<String> = v.iter().enumerate().map(|(i, v)| if v.name.is_empty() { format!("V{}", i + 1) } else { v.name.clone() }).collect();
            let w = (text_width(ui, &names[cur.min(names.len() - 1)]) + 22.0).min(110.0);
            let r = rect(right - w, h.y, w, h.h);
            right -= w + 2.0;
            let name = tr("viewer.version");
            let o = drop_button(ui, "version", &names[cur.min(names.len() - 1)], "", r, name.text);
            let picked = ui.menu_button(&o, || {
                let mut m = Menu::new().section(name.text);
                for (i, n) in names.iter().enumerate() {
                    m = m.item(&i.to_string(), n.clone()).checked(i == cur);
                    if v[i].shared {
                        m = m.icon("link");
                    }
                }
                m.sep().cmds(&["version.new", "version.next", "version.prev", "version.share", "version.unshare"])
            });
            if let Some(i) = picked.and_then(|x| x.parse::<usize>().ok()).filter(|i| *i != cur) {
                let a = json!({"op": "select", "clips": [format!("clip:{}", c.id)], "label": format!("{} · {}", name.text, crate::objects::clip_name(&c))});
                let a = crate::gallery::version_call(s, c.id, i as u32, a);
                s.run(ui, "grade_version", a);
            }
        }
        // ---------------------------------------------------------------- overlays
        let name = tr("viewer.overlays");
        let w = if wide { text_width(ui, name.text) + 22.0 } else { 36.0 };
        let r = rect(right - w, h.y, w, h.h);
        right -= w + 2.0;
        let o = drop_button(ui, "overlays", if wide { name.text } else { "" }, "eye", r, name.text);
        let pid = ui.id_of("overlays.popover");
        if o.clicked {
            ui.toggle_popup(pid, o.id);
        }
        if ui.popup_open(pid) {
            ui.popup(pid, &PopupOpts::new(o.rect, 316.0).align(1.0), |ui| overlays(ui, s));
        }
        // ---------------------------------------------------------------- dropped frames
        if info.playing != self.was_playing {
            self.was_playing = info.playing;
            (self.began, self.lost, self.lost_at) = (info.dropped, info.dropped, f64::NEG_INFINITY);
        }
        let now = ui.time();
        if info.dropped > self.lost {
            (self.lost, self.lost_at) = (info.dropped, now);
            // (a setting: it is looked at where it happened)
            if stops(s.prefs.viewer_stop_on_drop, info.playing, self.began, info.dropped) {
                s.player().pause();
                ui.set_hint(tr("viewer.stopped_on_drop").text);
            }
        }
        if info.playing {
            let bad = now - self.lost_at < 2.0;
            let r = rect(right - 20.0, h.y, 20.0, h.h);
            right -= 22.0;
            let id = ui.make_id("dropped");
            let o = ui.interact(r, id, Sense::PART);
            ui.draw.circle(r.center(), 4.0, if bad { t.warn } else { t.ok });
            let n = info.dropped.saturating_sub(self.began);
            let text = trf("viewer.dropped", &[("n", &n.to_string())]);
            ui.tooltip(&o, &text, None, None);
            ui.node(id, "dropped", r, Role::Button, &text, |x| {
                x.value(n.to_string());
            });
            ui.menu_button(&o, || Menu::new().section(text.clone()).cmds(&["toggle.proxy", "play.resolution"]));
        }
        // ---------------------------------------------------------------- size and frame rate
        if let Some(rate) = info.rate.as_ref().filter(|_| wide && info.size.0 > 0) {
            let aspect = if info.pixels.0 == info.pixels.1 { String::new() } else { format!(" · {}", pn_model::pixels::said(info.pixels)) };
            let size = format!("{}×{}{aspect}", info.size.0, info.size.1);
            let fps = match info.fps {
                Some(n) => trf("viewer.fps_of", &[("n", &format!("{n:.0}")), ("of", rate)]),
                None => trf("viewer.fps", &[("n", rate)]),
            };
            let slow = !info.faster && info.fps.is_some_and(|n| n < info.wanted * 0.9);
            let (sw, fw) = (ui.draw.text.width(&size, N10).ceil(), ui.draw.text.width(&fps, N10).ceil());
            let w = sw + 8.0 + fw;
            // the name and the badges come first
            if right - w - 8.0 - (h.x + 14.0) >= 160.0 {
                let r = rect(right - w - 4.0, h.y, w, h.h);
                right -= w + 8.0;
                ui.draw.text_in(rect(r.x, r.y, sw, r.h), &size, N10, t.text_3, Align::Left);
                ui.draw.text_in(rect(r.r() - fw, r.y, fw, r.h), &fps, N10, if slow { t.warn } else { t.text_3 }, Align::Left);
                let id = ui.make_id("format");
                let o = ui.interact(r, id, Sense::HOVER);
                let name = tr("viewer.format").text;
                ui.tooltip(&o, name, None, None);
                ui.node(id, "format", r, Role::Text, name, |n| {
                    n.value(format!("{size} {fps}"));
                });
            }
        }
        // ---------------------------------------------------------------- title and badges
        let title = title(s, info.axis);
        let left = h.x + 14.0;
        let room = (right - 6.0 - left).max(0.0);
        let badges = badges(s, info);
        let widths: Vec<f32> = badges.iter().map(|b| if b.key == "agent" { 18.0 } else { ui.draw.text.width(&b.text, BADGE.weight(500)).ceil() + 8.0 }).collect();
        let bw: f32 = widths.iter().sum::<f32>() + 4.0 * badges.len() as f32;
        let tw = ui.draw.text.width(&title, T11.weight(600)).ceil();
        let words = bw + 8.0 + tw.min(120.0) <= room;
        let small = 22.0 * badges.len() as f32;
        let used = if badges.is_empty() {
            0.0
        } else if words {
            bw + 8.0
        } else {
            small + 8.0
        };
        let tr_ = rect(left, h.y, tw.min((room - used).max(0.0)), h.h);
        if tr_.w > 8.0 {
            let ink = if marked { t.text_1 } else { t.text_2 };
            ui.draw.text_elided(tr_, &title, T11.weight(600), ink, Align::Left, Elide::Middle);
        }
        ui.node(Id::NONE, "title", rect(tr_.x, tr_.y, tr_.w.max(1.0), tr_.h), Role::Text, &title, |_| {});
        let mut x = tr_.r() + 8.0;
        for (b, w) in badges.iter().zip(widths) {
            let w = if words { w } else { 22.0 };
            if x + w > right {
                break;
            }
            let r = rect(x, h.y + 3.0, w, h.h - 6.0);
            x += w + if words { 4.0 } else { 0.0 };
            if let Some(a) = badge(ui, s, b, r, words) {
                ask = Some(a)
            }
        }
        ask
    }
}
/// What the viewer shows.
pub fn title(s: &Session, axis: Axis) -> String {
    match axis {
        Axis::Timeline => {
            // of an album the photo is what is shown: its name and the size of what is left of it
            if let Some((q, c)) = s.seq().filter(|q| q.album).zip(s.clip_under_playhead())
                && let Some(m) = s.f.p.media.get(&c.media)
            {
                let ([_, _, w, h], (fw, fh)) = (pn_commands::tools::photo_part(q, &c, m), pn_commands::tools::photo_whole(q, &c, m));
                let size = if m.info.video.is_empty() { String::new() } else { format!("  {:.0}×{:.0}", w * fw as f32, h * fh as f32) };
                return format!("{}{size}", m.name);
            }
            // (a page that has nothing open yet)
            let q = s.seq().map_or_else(|| tr("panel.viewer").to_string(), |q| q.name.clone());
            match crate::viewer::output_job(s) {
                Some(j) => format!("{q}  {}", s.name(&Obj::Job(j.id))),
                None => q,
            }
        }
        Axis::Source => {
            let name = s.skimmed().map_or_else(|| s.source_name(), |m| m.name.clone());
            format!("{}  {name}", tr("viewer.source").text)
        }
    }
}
/// Playing ends where a frame was dropped since it began, if that is set.
pub fn stops(set: bool, playing: bool, began: u64, dropped: u64) -> bool {
    set && playing && dropped > began
}
fn badges(s: &Session, info: &Info) -> Vec<Badge> {
    let mut v = vec![];
    let mut add = |on: bool, key: &'static str, text: String, icon: &'static str, warn: bool, act: Act| {
        if on {
            v.push(Badge { key, text, icon, warn, act })
        }
    };
    let name = |k: &'static str| tr(k).text.to_string();
    let (g, o, w) = (&s.toggles, &s.overlays, &s.viewer);
    add(s.trim.is_some(), "trim", name("viewer.trim"), "trim", false, Act::None);
    add(s.viewer.annotate.is_some(), "annotate", name("annotate.drawing"), "pen", false, Act::Run("annotate.stop"));
    add(s.viewer.pen.is_some(), "pen", name("pen.drawing"), "pen", false, Act::Run("mask.pen"));
    add(s.skim.is_some() || s.skimmed().is_some(), "skim", name("viewer.skim"), "skim", false, Act::None);
    let agents = s.app.activity.running() > 0;
    add(agents, "agent", name("viewer.agent"), "agent", false, Act::None);
    add(s.app.engine.sound.stalled(), "noSound", name("viewer.no_sound"), "mute", true, Act::Run("app.settings"));
    let preview = s.preview.clone().unwrap_or_default();
    add(s.preview.is_some(), "preview", format!("{} {preview}", tr("viewer.preview").text), "eye", false, Act::None);
    let how = if s.seq().is_some_and(|q| q.album) && w.wipe == super::state::Wipe::Vertical { String::new() } else { format!(" · {}", tr(w.wipe.key()).text) };
    add(g.compare, "compare", format!("{}{how}", tr("viewer.compare_on").text), w.wipe.icon(), false, Act::Compare);
    let tiles = w.tiles != Tiles::Off && !g.compare;
    add(tiles, "tiles", if w.tiles == Tiles::Map { name("map.badge") } else if w.tiles == Tiles::Lightbox { name(if s.seq().is_some_and(|q| q.album) { "tiles.grid" } else { "tiles.lightbox" }) } else if s.seq().is_some_and(|q| q.album) { name("tiles.on") } else { format!("{} · {}", tr("tiles.on").text, tr(super::tiles::WITH[w.with as usize]).text) }, "grid_view", false, Act::Tiles);
    let film = s.page != crate::session::Page::Photo;
    add(g.bypass, "bypass", name(if film { "viewer.bypassed" } else { "here.hidden_badge" }), "bypass", true, Act::Run("viewer.bypass"));
    let without = s.playback().view();
    let named = |id: &str| crate::registry::CMDS.iter().find(|d| d.id == id).map_or(String::new(), |d| d.name().to_string());
    add(without.no_grades, "noGrades", named("viewer.bypassGrades"), "bypass", true, Act::Run("viewer.bypassGrades"));
    add(without.no_fx, "noEffects", named("viewer.bypassEffects"), "fx", true, Act::Run("viewer.bypassEffects"));
    add(without.no_comps, "noComps", named("viewer.bypassComps"), "node_layer", true, Act::Run("viewer.bypassComps"));
    let (round, eyes) = s.seq().map_or((false, false), |q| (q.sphere, q.stereo));
    add(without.look.is_some() && round, "look", named("viewer.look"), "eye", true, Act::Run("viewer.look"));
    add(without.eye == 1 && eyes, "leftEye", named("viewer.leftEye"), "eye", true, Act::Run("viewer.leftEye"));
    add(without.eye == 2 && eyes, "rightEye", named("viewer.rightEye"), "eye", true, Act::Run("viewer.rightEye"));
    add(without.eye == 3 && eyes, "sideBySide", named("viewer.sideBySide"), "side_by_side", true, Act::Run("viewer.sideBySide"));
    add(without.eye == 4 && eyes, "topBottom", named("viewer.topBottom"), "eye", true, Act::Run("viewer.topBottom"));
    add(without.eye == 5 && eyes, "anaglyph", named("viewer.anaglyph"), "eye", true, Act::Run("viewer.anaglyph"));
    add(without.whole.is_some() && !s.seq().is_some_and(|q| q.album), "pan", named("pan.rects"), "transform", false, Act::Run("pan.rects"));
    add(g.key, "key", name(if film { "viewer.key_on" } else { "part.new" }), "matte", false, Act::Run("viewer.key"));
    let out = crate::viewer::shown_node(s).filter(|_| w.node && !g.key);
    let of = out.map_or(String::new(), |(o, n)| trf("viewer.node_on", &[("name", &crate::desk::header::node_label(s, o, n))]));
    add(out.is_some(), "node", of, "node_serial", true, Act::Run("viewer.node"));
    add(w.channel != Channel::Color, "channel", channel_name(w.channel).to_string(), "rgb_mixer", false, Act::Channel);
    add(!s.solo.is_empty(), "solo", format!("{} {}", tr("viewer.solo").text, s.solo.len()), "solo", true, Act::Run("solo.end"));
    add(s.app.auto_key(), "autoKey", named("toggle.autoKey"), "keyframe_add", true, Act::Run("toggle.autoKey"));
    add(o.false_color, "falseColor", name("viewer.false_color"), "false_color", false, Act::Run("viewer.falseColor"));
    add(o.peaking, "peaking", name("viewer.peaking"), "focus_peaking", false, Act::Run("viewer.peaking"));
    add(o.zebra, "zebra", name("viewer.zebra"), "zebra", false, Act::Run("viewer.zebra"));
    add(o.gamut, "gamut", name("viewer.gamut"), "gamut", false, Act::Run("viewer.gamut"));
    let proof = crate::photo_proof::shown(s);
    add(proof, "proof", if proof { format!("{} · {}", tr("proof.name").text, crate::photo_proof::name(s)) } else { String::new() }, "color_pipeline", true, Act::Proof);
    add(o.limits, "limits", name(if film { "viewer.limits" } else { "here.clipping" }), "warning", false, Act::Run("viewer.limits"));
    add(o.safe_on(s.viewer_axis()), "safe", name("viewer.safe"), "safe_area", false, Act::Run("viewer.safe"));
    add(o.guides_on(s.viewer_axis()), "guides", name("viewer.guides"), "guides", false, Act::Run("viewer.guides"));
    add(o.data, "data", name("viewer.data"), "metadata", false, Act::Run("viewer.data"));
    add(!o.controls, "controls", name("viewer.controls_off"), "transform", false, Act::Run("viewer.controls"));
    add(g.proxy, "proxy", name("viewer.proxy"), "proxy", false, Act::Run("toggle.proxy"));
    let small = info.divisor > 1 && info.playing;
    let d = if small { format!("{} {}", tr("viewer.draft").text, divisor_text(info.divisor)) } else { name("viewer.draft") };
    // fewer pixels: how many, and what playing with all of them came to
    let d = match w.reached.filter(|_| small) {
        Some(r) => format!("{d} · {:.0}/{:.0}", r.fps, r.wanted),
        None => d,
    };
    add((w.draft || small) && !w.kept, "draft", d, "cache", false, Act::Run("play.resolution"));
    add(w.kept, "kept", name("kept.badge"), "cache_filled", false, Act::None);
    // (asked only while it plays and less is decoded)
    let less = if info.playing && !w.kept { s.app.engine.playback.view().decode } else { 1 };
    if less > 1 && s.f.p.media.values().any(|m| crate::kept::smaller(m)) {
        add(true, "decode", trf("kept.decode_badge", &[("n", &less.to_string())]), "cache", false, Act::Decode);
    }
    // what the viewer shows is not what is rendered
    let lut = &s.f.p.color.viewer_lut;
    if !lut.is_empty() {
        let gone = matches!(pn_render::luts::LutStore::global().soon(lut, || ()), Some(Err(_)));
        let text = trf(if gone { "viewer.lut_gone" } else { "viewer.lut" }, &[("name", &crate::browser::colour::lut_name(lut))]);
        add(true, "viewerLut", text, "lut", gone, Act::Run("project.settings"));
    }
    // (the pictures of what asks for it are Pounce's own network's)
    if let Some(name) = missing_network(s) {
        add(true, "network", trf("viewer.network", &[("name", &name)]), "warning", true, Act::Run("app.settings"));
    }
    if let Some((id, shown)) = unknown_colour(s) {
        let shown = if shown == pn_model::colour_ids::OWN { tr("viewer.colour_own").text } else { shown };
        add(true, "colour", trf("viewer.colour_unknown", &[("id", &id), ("shown", shown)]), "color_pipeline", true, Act::Run("pipeline.show"));
    }
    add(info.away, "away", name("viewer.away"), "eye_off", true, Act::GoTo);
    v
}
/// A network that the clip asks for and that is not on this Mac.
fn missing_network(s: &Session) -> Option<String> {
    use pn_render::networks::{by_effect, by_node, instead};
    let p = &s.f.p;
    if p.networks.is_empty() {
        return None;
    }
    let c = s.target_clip()?;
    let fx = c.fx.iter().filter(|e| e.enabled).map(|e| by_effect(&e.kind, &e.params));
    let nodes = c.grade.iter().flat_map(|g| g.nodes.iter().filter(|n| n.enabled).map(by_node));
    let f = fx.chain(nodes).flatten().find(|f| instead(p, *f).is_some())?;
    p.networks.get(f.id()).map(|n| n.name.clone())
}
/// A name of a colour space that the picture has and this version does not know, and what stands in for it.
fn unknown_colour(s: &Session) -> Option<(String, &'static str)> {
    use pn_model::colour_ids as ids;
    let mut found = None;
    let mut say = |_: &'static str, id: &str, shown: &'static str| {
        if found.is_none() && !shown.is_empty() {
            found = Some((id.to_string(), shown))
        }
    };
    ids::settings(&s.f.p.color, &mut say);
    if let Some(c) = s.target_clip() {
        let m = s.f.p.read_by(&c).filter(|_| c.media != 0);
        m.iter().for_each(|m| ids::media(m, &mut say));
        ids::pipeline(&s.f.p.resolve_pipeline(c.grade.as_deref(), m.as_deref()), &mut say);
        c.grade.iter().for_each(|g| ids::grade(g, &mut say));
    }
    found
}
fn badge(ui: &mut Ui, s: &mut Session, b: &Badge, r: Rect, words: bool) -> Option<Ask> {
    let t = ui.theme;
    let id = ui.make_id(b.key);
    let o = ui.interact(r, id, if b.act == Act::None { Sense::HOVER } else { Sense::PART });
    let hv = if b.act == Act::None { 0.0 } else { ui.hover(id, o.hovered) };
    let plate = ui.draw.snap_rect(if words { rect(r.x, r.cy() - 7.0, r.w, 14.0) } else { rect(r.x + 2.0, r.cy() - 7.0, r.w - 4.0, 14.0) });
    let (bg, ink) = match b.key {
        "agent" => (t.wash(t.info), t.info),
        _ if b.warn => (t.wash(t.warn), t.warn),
        _ => (t.bg_on, t.text_1),
    };
    let bg = if o.held && o.hovered { t.bg_pressed } else { bg.mix(t.bg_hover, hv * 0.8) };
    ui.draw.rrect(plate, R2, bg);
    if words && b.key != "agent" {
        ui.draw.text_in(plate, &b.text, BADGE.weight(500), ink, Align::Center);
    } else {
        ui.draw.icon(plate, b.icon, 12.0, ink);
    }
    let (sc, what) = match b.act {
        Act::Run(c) => (ui.cmds.shortcut(c), ui.cmds.label(c)),
        Act::Compare => (ui.cmds.shortcut("viewer.compare"), ui.cmds.label("viewer.compare")),
        Act::Proof => (ui.cmds.shortcut("viewer.proof"), b.text.clone()),
        Act::Tiles => (ui.cmds.shortcut("viewer.tiles"), b.text.clone()),
        _ => (None, b.text.clone()),
    };
    ui.tooltip(&o, if words { &what } else { &b.text }, sc, None);
    ui.node(id, b.key, r, if b.act == Act::None { Role::Badge } else { Role::Toggle }, &b.text, |n| {
        n.flag(Flags::CHECKED, true);
        if let Act::Run(c) = b.act {
            n.command = c.into();
        }
        n.icon_only = !words;
    });
    let mut ask = None;
    match b.act {
        Act::Run(c) if o.clicked => ui.run(c),
        Act::Compare => {
            if o.clicked {
                ui.run("viewer.compare")
            }
            let id = ui.context_menu(&o, || compare_menu(s));
            if let Some(x) = id {
                compare_choose(s, &x)
            }
        }
        Act::Tiles => {
            if o.clicked {
                ui.run(match s.viewer.tiles { Tiles::Lightbox => "viewer.lightbox", Tiles::Map => "viewer.map", _ => "viewer.tiles" })
            }
            let id = ui.context_menu(&o, || super::tiles::menu(s));
            if let Some(x) = id {
                super::tiles::choose(s, &x)
            }
        }
        Act::Proof => {
            if o.clicked {
                ui.run("viewer.proof")
            }
            let id = ui.context_menu(&o, || crate::photo_proof::menu(s));
            if let Some(x) = id {
                crate::photo_proof::choose(s, ui, &x);
            }
        }
        Act::Channel if o.clicked => s.viewer.channel = Channel::Color,
        Act::GoTo if o.clicked => ask = Some(Ask::GoToTarget),
        Act::Decode if o.clicked => _ = s.run(ui, "playback", json!({"op": "set", "decode": "full"})),
        _ => {}
    }
    ask
}
/// Styles and references of the comparison.
pub fn compare_menu(s: &Session) -> Menu {
    let mut m = Menu::new().section(tr("viewer.wipe_style").text);
    for w in Wipe::ALL {
        m = m.item(&format!("wipe.{}", w as usize), tr(w.key()).text).icon(w.icon()).checked(s.viewer.wipe == w);
    }
    m = m.sep().section(tr("viewer.reference").text);
    m = m.item("ref.ungraded", tr("viewer.ungraded").text).checked(s.viewer.reference == Reference::Ungraded);
    if s.target_node().is_some_and(|n| n.1 != 0) {
        m = m.item("ref.node", tr("viewer.without_node").text).icon("node_serial").checked(s.viewer.reference == Reference::Node);
    }
    if let Some(c) = s.target_clip() {
        for (i, g) in versions_of(&s.f.p, &c).iter().enumerate().filter(|(_, v)| !v.current) {
            let name = if g.name.is_empty() { format!("V{}", i + 1) } else { g.name.clone() };
            m = m.item(&format!("ref.version.{i}"), name).icon("versions").checked(s.viewer.reference == Reference::Version(i as u32));
        }
    }
    for x in s.f.p.stills.iter().rev().take(24) {
        m = m.item(&format!("ref.still.{}", x.id), x.name.clone()).icon("gallery").checked(s.viewer.reference == Reference::Still(x.id));
    }
    m.sep().cmds(&["viewer.compare", "viewer.wipe", "still.next", "still.prev", "still.grab"])
}
pub fn compare_choose(s: &mut Session, id: &str) {
    if let Some(i) = id.strip_prefix("wipe.").and_then(|x| x.parse::<usize>().ok()) {
        s.viewer.set_wipe(Wipe::ALL[i.min(6)]);
    } else if id == "ref.ungraded" {
        s.viewer.reference = Reference::Ungraded
    } else if id == "ref.node" {
        s.viewer.reference = Reference::Node
    } else if let Some(i) = id.strip_prefix("ref.version.").and_then(|x| x.parse().ok()) {
        s.viewer.reference = Reference::Version(i)
    } else if let Some(i) = id.strip_prefix("ref.still.").and_then(|x| x.parse().ok()) {
        s.viewer.reference = Reference::Still(i)
    } else {
        return;
    }
    s.toggles.compare = true;
}
/// Menu of the picture: what can be done with what is shown.
pub fn picture_menu(s: &Session) -> Menu {
    let ch = Menu::new().cmds(&CHANNEL_IDS);
    let mut res = Menu::new();
    for r in Resolution::ALL {
        res = res.item(&format!("resolution.{}", r as usize), tr(resolution_key(r)).text).checked(s.viewer.resolution == r);
    }
    let over = Menu::new().cmds(&["viewer.safe", "viewer.guides", "viewer.rulers", "viewer.ownGuides", "viewer.rulerPercent", "viewer.annotations", "viewer.seen", "viewer.falseColor", "viewer.peaking", "viewer.zebra", "viewer.gamut", "viewer.limits", "viewer.controls", "viewer.data"]);
    Menu::new()
        .cmds(&["still.grab", "viewer.compare", "viewer.bypass", "viewer.key"])
        .sep()
        .sub(tr("viewer.compare_with").text, compare_menu(s))
        .sub(tr("viewer.overlays").text, over)
        .sub(tr("viewer.channel").text, ch)
        .sub(tr("viewer.resolution").text, res)
        .sep()
        .cmds(&["view.fit", "view.actual", "view.subject"])
        .sep()
        .cmds(&["viewer.beside", "viewer.cinema"])
}
pub fn picture_choose(s: &mut Session, id: &str) {
    if let Some(i) = id.strip_prefix("resolution.").and_then(|x| x.parse::<usize>().ok()) {
        s.viewer.resolution = Resolution::ALL[i.min(3)];
    } else {
        compare_choose(s, id)
    }
}
fn channel_key(c: Channel) -> &'static str {
    ["viewer.ch_rgb", "viewer.ch_r", "viewer.ch_g", "viewer.ch_b", "viewer.ch_y", "viewer.ch_a", "viewer.ch_s"][c as usize]
}
pub fn resolution_key(r: Resolution) -> &'static str {
    ["viewer.res_auto", "viewer.res_full", "viewer.res_half", "viewer.res_quarter"][r as usize]
}
fn text_width(ui: &mut Ui, s: &str) -> f32 {
    ui.draw.text.width(s, T11).ceil()
}
/// Ghost button with a chevron, 22 pt high, for things that open.
fn drop_button(ui: &mut Ui, key: &str, text: &str, icon: &str, r: Rect, name: &str) -> Response {
    let t = ui.theme;
    let id = ui.make_id(key);
    let r = ui.draw.snap_rect(rect(r.x, r.cy() - 11.0, r.w, 22.0));
    let o = ui.interact(r, id, Sense::PART);
    let hv = ui.hover(id, o.hovered);
    let down = o.held && o.hovered;
    let open = ui.popup_open(id.child("menu")) || ui.popup_open(ui.id_of(format!("{key}.popover")));
    let fill = if open {
        t.bg_on
    } else if down {
        t.bg_pressed
    } else {
        t.bg_hover.alpha(hv)
    };
    if fill.a > 0.0 {
        ui.draw.rrect(r, R3, fill);
    }
    let ink = if open || hv > 0.5 { t.text_1 } else { t.text_2 };
    let mut c = r.inset2(4.0, 0.0);
    let chev = rect(c.r() - 10.0, c.y, 10.0, c.h);
    ui.draw.icon(chev, "chevron_down", 10.0, ink);
    c.w -= 12.0;
    if text.is_empty() {
        ui.draw.icon(c, icon, 14.0, ink);
    } else {
        ui.draw.text_elided(c, text, T11, ink, Align::Left, Elide::Middle);
    }
    ui.tooltip(&o, name, None, None);
    ui.node(id, key, r, Role::Button, name, |n| {
        n.value(text.to_string());
        n.icon_only = text.is_empty();
    });
    o
}
// ------------------------------------------------------------------ overlays popover
/// The options of everything that is drawn over the picture. Each takes effect at once (G-82).
fn overlays(ui: &mut Ui, s: &mut Session) {
    let t = ui.theme;
    ui.gap(0.0);
    let check = |ui: &mut Ui, r: Rect, cmd: &'static str, on: bool| {
        let name = ui.cmds.label(cmd);
        let mut v = on;
        let sc = ui.cmds.shortcut(cmd);
        let mut c = r;
        if let Some(k) = sc {
            let kr = c.cut_r(34.0);
            ui.draw.text_in(kr, &k.label(), T10, t.text_3, Align::Right);
        }
        if Checkbox::new(Caption::keyed(cmd, &name)).at(c).show(ui, &mut v).changed {
            ui.run(cmd)
        }
    };
    let row = |ui: &mut Ui| {
        let r = ui.alloc_fill(24.0);
        let mut l = r;
        l.w = 148.0;
        let mut o = r;
        o.x += 156.0;
        o.w -= 156.0;
        (l, o.centered(o.w, 22.0))
    };
    let o = s.overlays.clone();
    let axis = s.viewer_axis();
    let (safe, guided) = (o.safe_on(axis), o.guides_on(axis));
    // safe areas, of what is broadcast
    let film = s.page != crate::session::Page::Photo;
    if film {
        let (l, r) = row(ui);
        check(ui, l, "viewer.safe", safe);
        let names = ["viewer.safe_broadcast", "viewer.safe_legacy", "viewer.safe_social", "viewer.safe_43"].map(tr);
        let items = names.map(Choice::from);
        let mut i = s.viewer.safe as usize;
        if Dropdown::new(tr("viewer.safe"), &items).at(r).show(ui, &mut i).changed {
            s.viewer.safe = [Safe::Broadcast, Safe::Legacy, Safe::Social, Safe::CenterCut][i.min(3)];
            *s.overlays.safe_of(axis) = true;
        }
    }
    // guides
    let (l, r) = row(ui);
    check(ui, l, "viewer.guides", guided);
    let mut items = vec![Choice::new("off", tr("viewer.no_aspect").text)];
    items.extend(ASPECTS.iter().map(|a| Choice::new(a.0, a.0)));
    let mut i = s.viewer.guides.aspect.and_then(|a| ASPECTS.iter().position(|x| (x.1 - a).abs() < 0.004)).map_or(0, |i| i + 1);
    if Dropdown::new(tr("viewer.aspect"), &items).at(r).show(ui, &mut i).changed {
        s.viewer.guides.aspect = (i > 0).then(|| ASPECTS[i - 1].1);
        *s.overlays.guides_of(axis) = true;
    }
    let (l, r) = row(ui);
    ui.draw.text_in(rect(l.x + 20.0, l.y, l.w - 20.0, l.h), tr("viewer.mask").text, T11, t.text_2, Align::Left);
    let items = [Choice::new("0", "0"), Choice::new("50", "50"), Choice::new("75", "75"), Choice::new("100", "100 %")];
    let mut i = [0.0, 0.5, 0.75, 1.0].iter().position(|m| (m - s.viewer.guides.mask).abs() < 0.01).unwrap_or(1);
    if Segmented::new(tr("viewer.mask"), &items).at(r).show(ui, &mut i).changed {
        s.viewer.guides.mask = [0.0, 0.5, 0.75, 1.0][i.min(3)];
    }
    let r = ui.alloc_fill(24.0);
    let w = ((r.w - 20.0) / 4.0).floor();
    let g = &mut s.viewer.guides;
    for (n, (k, v)) in [("viewer.thirds", &mut g.thirds), ("viewer.grid", &mut g.grid), ("viewer.diagonals", &mut g.diagonals), ("viewer.center", &mut g.center)].into_iter().enumerate() {
        Checkbox::new(tr(k)).at(rect(r.x + 20.0 + n as f32 * w, r.y + 1.0, w, 22.0)).show(ui, v);
    }
    // false colour
    let (l, r) = row(ui);
    check(ui, l, "viewer.falseColor", o.false_color);
    const WAYS: [FalseColor; 3] = [FalseColor::Display, FalseColor::Stops, FalseColor::Camera];
    let names = ["viewer.fc_display", "viewer.fc_stops", "viewer.fc_camera"].map(tr);
    let items = names.map(Choice::from);
    let mut i = WAYS.iter().position(|w| *w == s.viewer.false_color).unwrap_or(0);
    if Segmented::new(tr("viewer.false_color"), &items).at(rect(r.x - 7.0, r.y, r.w + 7.0, r.h)).show(ui, &mut i).changed {
        s.viewer.false_color = WAYS[i.min(2)];
        s.overlays.false_color = true;
    }
    // peaking
    let (l, r) = row(ui);
    check(ui, l, "viewer.peaking", o.peaking);
    const INK: [[f32; 3]; 4] = [[1.0, 1.0, 1.0], [1.0, 0.15, 0.1], [0.2, 1.0, 0.25], [0.2, 0.45, 1.0]];
    let names = ["viewer.white", "viewer.red", "viewer.green", "viewer.blue"].map(tr);
    let items = names.map(Choice::from);
    let mut i = INK.iter().position(|c| c.iter().zip(&s.viewer.peaking.color).all(|(a, b)| (a - b).abs() < 0.02)).unwrap_or(0);
    if Dropdown::new(tr("viewer.peaking_color"), &items).at(r).show(ui, &mut i).changed {
        s.viewer.peaking = Peaking { color: INK[i.min(3)], ..s.viewer.peaking };
        s.overlays.peaking = true;
    }
    let r = ui.alloc_fill(24.0);
    let d = ParamDesc::float("sensitivity", tr("viewer.sensitivity").text).range(0.0, 1.0).def(0.5).decimals(2);
    let mut v = s.viewer.peaking.sensitivity;
    if ui.param_look(Place::At(rect(r.x + 20.0, r.y + 1.0, r.w - 116.0, 22.0)), ParamLook::Inline, &d, &mut v).changed {
        s.viewer.peaking.sensitivity = v;
    }
    Checkbox::new(tr("viewer.desaturate")).at(rect(r.r() - 88.0, r.y + 1.0, 88.0, 22.0)).show(ui, &mut s.viewer.peaking.desaturate);
    // zebra
    let (l, r) = row(ui);
    check(ui, l, "viewer.zebra", o.zebra);
    // values above a level, a range of them, or both
    let (mut above, mut range) = (s.viewer.zebra_high.is_some(), s.viewer.zebra_mid.is_some());
    let half = (r.w * 0.5).floor();
    let a = Checkbox::new(tr("viewer.zebra_above")).at(rect(r.x, r.y, half, r.h)).show(ui, &mut above).changed;
    let b = Checkbox::new(tr("viewer.zebra_range")).at(rect(r.x + half, r.y, r.w - half, r.h)).show(ui, &mut range).changed;
    if a || b {
        s.overlays.zebra = above || range;
        // (the last one goes with the overlay, and is there when that comes back)
        if above || range {
            s.viewer.zebra_high = above.then(|| s.viewer.zebra_high.unwrap_or(0.95));
            s.viewer.zebra_mid = range.then(|| s.viewer.zebra_mid.unwrap_or([0.70, 0.05]));
        }
    }
    let line = |ui: &mut Ui| {
        let r = ui.alloc_fill(24.0);
        rect(r.x + 20.0, r.y + 1.0, r.w - 20.0, 22.0)
    };
    if let Some(m) = s.viewer.zebra_mid {
        let at = line(ui);
        let d = ParamDesc::float("level", tr("viewer.level_mid").text).range(0.0, 100.0).def(70.0).unit("%").decimals(0);
        let mut v = m[0] * 100.0;
        let half = rect(at.x, at.y, at.w * 0.5 - 4.0, at.h);
        if ui.param_look(Place::At(half), ParamLook::Inline, &d, &mut v).changed {
            s.viewer.zebra_mid = Some([v / 100.0, m[1]]);
        }
        let d = ParamDesc::float("width", tr("viewer.level_width").text).range(1.0, 30.0).def(5.0).unit("%").decimals(0);
        let mut v = m[1] * 100.0;
        if ui.param_look(Place::At(rect(at.x + at.w * 0.5 + 4.0, at.y, at.w * 0.5 - 4.0, at.h)), ParamLook::Inline, &d, &mut v).changed {
            s.viewer.zebra_mid = Some([m[0], v / 100.0]);
        }
    }
    if let Some(high) = s.viewer.zebra_high {
        let at = line(ui);
        let d = ParamDesc::float("above", tr("viewer.level_high").text).range(50.0, 109.0).def(95.0).unit("%").decimals(0);
        let mut v = high * 100.0;
        if ui.param_look(Place::At(at), ParamLook::Inline, &d, &mut v).changed {
            s.viewer.zebra_high = Some(v / 100.0);
        }
    }
    // gamut
    let (l, r) = row(ui);
    check(ui, l, "viewer.gamut", o.gamut);
    let items = [Choice::new("output", tr("viewer.gamut_output").text), Choice::new("rec709", "Rec.709"), Choice::new("p3", "P3")];
    let mut i = s.viewer.gamut as usize;
    if Segmented::new(tr("viewer.gamut"), &items).at(r).show(ui, &mut i).changed {
        s.viewer.gamut = [GamutLimit::Output, GamutLimit::Rec709, GamutLimit::P3][i.min(2)];
        s.overlays.gamut = true;
    }
    // limits: what is illegal, crushed, clipped (their names need a line of their own)
    let (l, _) = row(ui);
    check(ui, l, "viewer.limits", o.limits);
    let r = line(ui);
    let third = (r.w / 3.0).floor();
    let mut of = s.viewer.limits;
    for (n, (k, v)) in [("viewer.illegal", &mut of.illegal), ("viewer.crushed", &mut of.crushed), ("viewer.clipped", &mut of.clipped)].into_iter().enumerate() {
        Checkbox::new(tr(k)).at(rect(r.x + n as f32 * third, r.y, third, r.h)).show(ui, v);
    }
    if of != s.viewer.limits {
        s.overlays.limits = of.illegal || of.crushed || of.clipped;
        // (the last one goes with the overlay, and is there when that comes back)
        if s.overlays.limits {
            s.viewer.limits = of;
        }
    }
    for (cmd, on) in [("viewer.controls", o.controls), ("viewer.data", o.data)] {
        let r = ui.alloc_fill(24.0);
        check(ui, rect(r.x, r.y + 1.0, r.w, 22.0), cmd, on);
    }
    let r = ui.alloc_fill(24.0);
    Checkbox::new(tr("viewer.probe")).at(rect(r.x, r.y + 1.0, r.w, 22.0)).show(ui, &mut s.viewer.probe);
    super::readout::choices(ui, s);
    ui.separator();
    // what is seen of the picture itself
    let label = |ui: &mut Ui, r: Rect, k: &'static str| {
        ui.draw.text_in(r, tr(k).text, T11, t.text_2, Align::Left);
        ui.name_of_list(r, rect(r.r(), r.y, 400.0, r.h));
    };
    let (l, r) = row(ui);
    label(ui, l, "viewer.channel");
    let items = CHANNELS.map(|c| Choice::new(channel_key(c), channel_name(c)));
    let mut i = s.viewer.channel as usize;
    if Segmented::new(tr("viewer.channel"), &items).at(rect(r.x - 60.0, r.y, r.w + 60.0, r.h)).show(ui, &mut i).changed {
        s.viewer.channel = CHANNELS[i.min(6)];
    }
    let (l, r) = row(ui);
    label(ui, l, "viewer.key_style");
    let names = ["viewer.key_highlight", "viewer.key_bw", "viewer.key_split"].map(tr);
    let items = names.map(Choice::from);
    let mut i = s.viewer.key as usize;
    if Dropdown::new(tr("viewer.key_style"), &items).at(r).show(ui, &mut i).changed {
        s.viewer.key = [KeyStyle::Highlight, KeyStyle::BlackWhite, KeyStyle::Split][i.min(2)];
    }
    // (photos do not play)
    if film {
        let (l, r) = row(ui);
        label(ui, l, "viewer.resolution");
        let names = Resolution::ALL.map(|r| tr(resolution_key(r)));
        let items = names.map(Choice::from);
        let mut i = s.viewer.resolution as usize;
        if Dropdown::new(tr("viewer.resolution"), &items).at(r).show(ui, &mut i).changed {
            s.viewer.resolution = Resolution::ALL[i.min(3)];
        }
    }
    let (l, r) = row(ui);
    label(ui, l, "viewer.surround");
    let names = ["viewer.sur_black", "viewer.sur_dim"].map(tr);
    let items = [Choice::from(names[0]), Choice::from(names[1]), Choice::new("10", "10 %"), Choice::new("18", "18 %"), Choice::from(tr("viewer.sur_checker"))];
    let mut i = s.viewer.surround as usize;
    if Segmented::new(tr("viewer.surround"), &items).at(rect(r.x - 60.0, r.y, r.w + 60.0, r.h)).show(ui, &mut i).changed {
        s.viewer.surround = [Surround::Black, Surround::Dim, Surround::Grey10, Surround::Grey18, Surround::Checker][i.min(4)];
    }
}
