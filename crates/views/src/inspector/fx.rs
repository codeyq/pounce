//! Effects as objects (G-12): their order is the order of processing; each can be switched, moved, copied to other clips and removed.
use super::grid::{Grid, Head};
use crate::objects::*;
use crate::params::{Params, Table};
use crate::session::Session;
use pn_base::Id as ObjId;
use pn_model::*;
use pn_ui::i18n::{Entry, pick, trf};
use pn_ui::prelude::*;
use serde_json::json;

pub const STRINGS: &[Entry] = &[
    ("fx.title", "Effects", "特效"),
    ("fx.sound", "Sound effects", "音频特效"),
    ("fx.add", "Add effect", "添加特效"),
    ("fx.move", "Move", "移动"),
    ("fx.drop", "Drop effects here", "把特效拖到这里"),
    ("fx.keep", "Save as preset", "存储为预设"),
    ("fx.keep_all", "Save all as preset", "全部存储为预设"),
    ("fx.kept", "{name} is in the browser's effects", "{name} 已加入浏览器的特效"),
    ("fx.measure", "Measure the light", "测量亮度"),
    ("fx.sample", "Sample the screen", "取样幕布"),
    ("fx.depth", "Guess the depth", "估算深度"),
    ("fx.depth.hint", "How near things are, guessed from how they move, where they stand and the haze between: it orders them and measures no distances", "根据运动、位置与雾气估算远近：只排出先后，不是实际距离"),
    ("fx.cat.art", "Artistic", "艺术"),
    ("fx.cat.time", "Time", "时间"),
    ("fx.unknown", "This effect is not available in this version", "此版本没有这个特效"),
    ("fx.cat.blur", "Blur", "模糊"),
    ("fx.cat.sharpen", "Sharpen", "锐化"),
    ("fx.cat.stylize", "Stylize", "风格化"),
    ("fx.cat.light", "Light", "光"),
    ("fx.cat.film", "Film", "胶片"),
    ("fx.cat.distort", "Distort", "变形"),
    ("fx.cat.color", "Colour", "颜色"),
    ("fx.cat.matte", "Matte", "遮罩"),
    ("fx.cat.restore", "Restore", "修复"),
    ("fx.cat.eq", "Equaliser", "均衡"),
    ("fx.cat.dynamics", "Dynamics", "动态"),
    ("fx.cat.space", "Space", "空间"),
    ("fx.cat.pitch", "Pitch", "音高"),
    ("fx.cat.modulation", "Modulation", "调制"),
    ("fx.cat.voice", "Voice", "人声"),
    ("fx.cat.utility", "Utility", "工具"),
    ("fx.face_age_notice", "This changes how old real people look. Use it only with their consent, and do not pass the picture off as unchanged: the content credentials of a film say that a model changed the apparent age of faces.", "这会改变真实人物看上去的年龄。请只在本人同意时使用，也不要把画面当作未经改动的样子示人：影片的内容凭证会写明面部的表观年龄是由模型改动的。"),
];
/// Notices of answers that the window says in its own words: the English of the command, and its key.
const NOTICES: [(&str, &str); 1] = [(pn_commands::tools::FACE_AGE_NOTICE, "fx.face_age_notice")];
/// What an answer says that a person has to know before going on (where the age of faces is first changed in a clip), as a notice of the window.
pub(crate) fn noticed(s: &mut Session, ui: &mut Ui, tool: &str, o: &serde_json::Value) {
    let parts: Vec<&serde_json::Value> = match tool {
        "fx" => vec![o],
        "batch" => o["results"].as_array().into_iter().flatten().collect(),
        _ => return,
    };
    for n in parts.into_iter().filter_map(|r| r["notice"].as_str()) {
        let text = NOTICES.iter().find(|x| x.0 == n).map_or(n.to_string(), |x| tr(x.1).text.to_string());
        s.toast(ui, Toast::new(ToastKind::Warn, text));
    }
}
/// Where a list of effects is.
#[derive(Clone, Debug)]
struct List {
    /// Address for `fx add`: "clip:12", "track:A1", "master".
    target: String,
    /// Owner in addresses: the clip, 0 = track or master.
    owner: ObjId,
    sound: bool,
    fx: Vec<Effect>,
}
pub fn category(c: &str) -> String {
    match STRINGS.iter().find(|e| e.0.strip_prefix("fx.cat.") == Some(c)) {
        Some(e) => pick(e.1, e.2).into(),
        // transitions, titles, generators have the names of the library
        None => match crate::browser::library::cat_key(c) {
            "cat.other" => crate::params::group_name(c).into(),
            k => tr(k).text.into(),
        },
    }
}
fn name_of(kind: &str) -> String {
    fx_schema(kind).map_or_else(|| kind.to_string(), |s| pick(s.en, s.zh).to_string())
}
/// Effects on the picture of the target clips.
pub fn video(g: &mut Grid, ui: &mut Ui, s: &mut Session, clips: &[Obj]) {
    let Some(Obj::Clip(i)) = clips.first() else { return };
    let Some(c) = s.seq().and_then(|q| q.clip(*i)).cloned() else { return };
    let list = List { target: format!("clip:{i}"), owner: *i, sound: false, fx: c.fx.clone() };
    show(g, ui, s, "clip/fx", tr("fx.title").text, &list, clips);
}
/// Effects on the sound of the target clips.
pub fn audio(g: &mut Grid, ui: &mut Ui, s: &mut Session, clips: &[Obj]) {
    let Some(Obj::Clip(i)) = clips.first() else { return };
    let Some(c) = s.seq().and_then(|q| q.clip(*i)).cloned() else { return };
    let list = List { target: format!("clip:{i}"), owner: *i, sound: true, fx: c.afx.clone() };
    show(g, ui, s, "clip/afx", tr("fx.sound").text, &list, clips);
}
/// Effects of the picture of a video track, or of all of it.
pub fn picture(g: &mut Grid, ui: &mut Ui, s: &mut Session, o: &Obj) {
    let Some(q) = s.seq() else { return };
    let (target, fx) = match o {
        Obj::Track(i) => match q.track(*i) {
            Some(t) if t.kind == TrackKind::Video => (s.addr(o), t.fx.clone()),
            _ => return,
        },
        Obj::Timeline(i) if *i == q.id => ("timeline".into(), q.fx.clone()),
        _ => return,
    };
    let list = List { target, owner: 0, sound: false, fx };
    show(g, ui, s, "picture/fx", tr("fx.title").text, &list, std::slice::from_ref(o));
}
/// Effects of a track or of the main bus.
pub fn strip(g: &mut Grid, ui: &mut Ui, s: &mut Session, o: &Obj) {
    let Some(q) = s.seq() else { return };
    let (target, fx) = match o {
        Obj::Track(i) => match q.track(*i) {
            Some(t) if t.kind == TrackKind::Audio => (s.addr(o), t.afx.clone()),
            _ => return,
        },
        Obj::Bus(0) | Obj::Timeline(_) => ("master".into(), q.master_fx.clone()),
        Obj::Bus(i) => match q.bus(*i) {
            Some(b) => (s.addr(o), b.afx.clone()),
            None => return,
        },
        _ => return,
    };
    let list = List { target, owner: 0, sound: true, fx };
    show(g, ui, s, "strip/fx", tr("fx.sound").text, &list, std::slice::from_ref(o));
}
/// The n-th effect of a kind on the picture or the sound of these clips, as the Inspector has it: of the first, and the same one of the others.
pub(crate) fn of_kind(s: &Session, clips: &[Obj], sound: bool, kind: &str, n: usize) -> Option<Vec<Obj>> {
    let Some(Obj::Clip(i)) = clips.first() else { return None };
    let c = s.clip_ref(*i)?;
    let list = List { target: String::new(), owner: *i, sound, fx: if sound { c.afx.clone() } else { c.fx.clone() } };
    let at = list.fx.iter().enumerate().filter(|(_, e)| e.kind == kind).nth(n.checked_sub(1)?)?.0;
    Some(same(s, &list, at, clips))
}
/// The same effect in every target clip: same kind, same turn.
fn same(s: &Session, list: &List, n: usize, clips: &[Obj]) -> Vec<Obj> {
    let e = &list.fx[n];
    let turn = list.fx[..n].iter().filter(|x| x.kind == e.kind).count();
    let mut v = vec![Obj::Fx(list.owner, e.id)];
    for o in clips.iter().skip(1) {
        let Obj::Clip(i) = o else { continue };
        let Some(c) = s.seq().and_then(|q| q.clip(*i)) else { continue };
        let l = if list.sound { &c.afx } else { &c.fx };
        if let Some(x) = l.iter().filter(|x| x.kind == e.kind).nth(turn) {
            v.push(Obj::Fx(*i, x.id));
        }
    }
    v
}
fn show(g: &mut Grid, ui: &mut Ui, s: &mut Session, key: &str, title: &str, list: &List, clips: &[Obj]) {
    if !list.fx.is_empty() {
        // every effect is an object of its own
        let head = g.plain(title);
        if head {
            bar(g, ui, s, key, title, list, clips);
        }
        for n in 0..list.fx.len() {
            one(g, ui, s, list, n, clips);
        }
        if head {
            add_row(g, ui, s, list, clips);
        }
        return;
    }
    if !g.plain(title) {
        return;
    }
    if bar(g, ui, s, key, title, list, clips) {
        add_row(g, ui, s, list, clips);
    }
}
/// Header of the list: a place to drop effects.
fn bar(g: &mut Grid, ui: &mut Ui, s: &mut Session, key: &str, title: &str, list: &List, clips: &[Obj]) -> bool {
    let count = if list.fx.is_empty() { String::new() } else { list.fx.len().to_string() };
    let o = g.head(ui, &Head { key, title, note: &count, ..Default::default() }, false);
    g.shown += 1;
    drop_at(g, ui, s, o.resp.rect, list, clips, 0, None);
    o.open
}
/// One effect: header, parameters.
fn one(g: &mut Grid, ui: &mut Ui, s: &mut Session, list: &List, n: usize, clips: &[Obj]) {
    let e = list.fx[n].clone();
    let obj = Obj::Fx(list.owner, e.id);
    let addr = format!("fx:{}", e.id);
    let name = effect_name(&s.f.p, &e);
    let mut p = Params::table(s, &same(s, list, n, clips), Table::Main, |_| true);
    // an effect is listed when its name or one of its parameters is what is looked for
    let named = g.hit(&name);
    let rows: Vec<(String, Vec<usize>)> = match &p {
        // (what was stamped, found or followed is told in a line, not as its numbers)
        Some(p) => p.groups().into_iter().map(|x| (x.to_string(), if named && !g.modified { p.of_group(x) } else { g.rows(p, x, &[]) })).map(|(x, v)| (x, v.into_iter().filter(|i| !crate::verbs::mend::numbers(&e.kind, p.def(*i).id)).collect::<Vec<_>>())).filter(|x| !x.1.is_empty()).collect(),
        None => vec![],
    };
    if rows.is_empty() && !(named && !g.modified) {
        return;
    }
    let modified = p.as_ref().is_some_and(|p| p.modified(None));
    let key = format!("fx/{}", e.kind);
    ui.push_scope(("fx", e.id));
    let h = Head { key: &key, title: &name, icon: "fx", addr: &addr, kind: Kind::Fx.name(), depth: 1, enable: Some(e.enabled), modified, ..Default::default() };
    let o = g.head(ui, &h, false);
    drag(ui, &o.resp, &obj, &name);
    drop_at(g, ui, s, o.resp.rect, list, clips, n, Some(e.id));
    if o.toggled {
        let all: Vec<String> = same(s, list, n, clips).iter().map(|o| s.addr(o)).collect();
        let label = switch_word(e.enabled, &name);
        s.run(ui, "fx", json!({"op": if e.enabled { "disable" } else { "enable" }, "fxs": all, "label": label}));
    }
    if o.reset {
        let all: Vec<String> = same(s, list, n, clips).iter().map(|o| s.addr(o)).collect();
        let label = format!("{} · {name}", ui.cmds.label("object.reset"));
        s.run(ui, "fx", json!({"op": "reset", "fxs": all, "label": label}));
    }
    g.shown += 1 + rows.iter().map(|r| r.1.len()).sum::<usize>();
    if o.open {
        g.undrawn(ui, &e.kind);
        match &mut p {
            None if e.kind.starts_with(pn_model::plug::PLUG) || e.kind.starts_with(pn_model::plugins::OFX) => {}
            None => g.hint(ui, tr("fx.unknown").text, ui.theme.err),
            Some(p) if e.kind == "eq" && g.find.is_empty() && !g.modified => {
                // the curve is the editor of its bands (C-48)
                ui.push_scope("params");
                ui.space(6.0);
                let h = ((ui.avail().w - 20.0) * 0.62).clamp(150.0, 260.0).round();
                let r = ui.alloc_fill(h).inset2(dim::PAD, 0.0);
                crate::audio::eq::canvas(ui, s, r, &addr, p, e.enabled, None);
                ui.space(4.0);
                crate::audio::section::band_rows(ui, s, p, &addr, !e.enabled);
                if let Some(i) = p.index("output") {
                    g.row(ui, s, p, i, None);
                }
                ui.pop_scope();
                ui.space(6.0);
            }
            Some(p) => {
                ui.push_scope("params");
                let several = rows.len() > 1;
                for (group, rows) in rows {
                    let off = p.group_enable(&group).is_some_and(|i| p.value(i).v[0] < 0.5);
                    if several && !group.is_empty() {
                        caption(ui, crate::params::group_name(&group));
                    }
                    for i in rows {
                        let off = off && !crate::params::is_group_switch(p.def(i));
                        crate::audio::section::dimmed(ui, off, |ui| g.row(ui, s, p, i, None));
                    }
                }
                ui.pop_scope();
                if let Some(t) = crate::verbs::mend::told(&e) {
                    g.hint(ui, &t, ui.theme.text_2)
                }
                found(g, ui, s, list, n, clips, &name);
                let of: Vec<String> = same(s, list, n, clips).iter().map(|o| s.addr(o)).collect();
                presses(g, ui, s, (&e.kind, pn_model::plug::Kind::Effect), &of, &name);
                limited(g, ui, s, &e);
                super::outline::rows(g, ui, s, &e, list.owner);
                ui.space(6.0);
            }
        }
    }
    ui.pop_scope();
    if let Some(p) = p {
        p.apply(ui, s);
    }
}
/// The buttons of an OpenFX plug-in: what it sets when one is pressed is one step, of everything that is chosen (`of`: addresses).
pub(super) fn presses(g: &Grid, ui: &mut Ui, s: &mut Session, (kind, what): (&str, pn_model::plug::Kind), of: &[String], name: &str) {
    if !kind.starts_with(pn_model::plugins::OFX) || g.modified {
        return;
    }
    let seen = pn_media::ofx::seen(kind, what);
    let Some(plugin) = seen.plugin.filter(|_| seen.not.is_none()) else { return };
    for b in plugin.buttons() {
        let words = if b.label.is_empty() { &b.name } else { &b.label };
        if !g.find.is_empty() && !g.hit(words) && !g.hit(name) {
            continue;
        }
        ui.push_scope(b.pid.as_str());
        let r = ui.alloc_fill(28.0).inset2(dim::PAD, 2.0);
        let w = (ui.draw.text.width(words, T11.weight(500)).ceil() + 24.0).clamp(96.0, r.w.max(96.0));
        let x = Button::new(words.as_str()).at(r.left_strip(w)).show(ui);
        if !b.hint.is_empty() {
            ui.tooltip(&x, &b.hint, None, None)
        }
        if x.clicked {
            let label = format!("{words} · {name}");
            let ops: Vec<serde_json::Value> = of.iter().map(|o| json!({"tool": "openfx", "args": {"op": "press", "fx": o, "param": b.pid}})).collect();
            let (tool, args) = match &ops[..] {
                [one] => ("openfx", one["args"].clone()),
                _ => ("batch", json!({"ops": ops})),
            };
            let mut args = args;
            args["label"] = json!(label);
            // (it may work for a while)
            crate::verbs::media::background(s, ui, &label, "fx", tool, args);
        }
        ui.pop_scope()
    }
}
/// What is found in the clip where the effect stands: what is bright there (glow, halation, light rays), the colour of the screen (chroma key).
fn found(g: &Grid, ui: &mut Ui, s: &mut Session, list: &List, n: usize, clips: &[Obj], name: &str) {
    let e = &list.fx[n].clone();
    let of_a_clip = s.seq().and_then(|q| q.clip(list.owner)).is_some_and(|c| c.kind != pn_model::ClipKind::Adjustment);
    let on = |id: &str| schemas::video_fx(&e.kind).map_or(0, |d| e.params.float(d, id, pn_base::Time::ZERO).round() as i32);
    let (op, icon, words) = match &e.kind[..] {
        "chroma_key" => ("sample", "eyedropper", "fx.sample"),
        "depth" | "focus" | "haze" => ("depth", "matte", "fx.depth"),
        "lens_blur" if on("focus") == 3 => ("depth", "matte", "fx.depth"),
        "sky" => ("sky", "matte", "mend.sky"),
        "face" | "face_age" => ("faces", "user", "mend.faces"),
        "relight" => ("make", "matte", "mend.form"),
        "remove" if on("what") > 0 => ("make", "matte", "mend.subjects"),
        "dead_pixels" => ("dead_pixels", "eyedropper", "mend.dead"),
        "dust" => ("stamp", "eyedropper", "mend.stamp"),
        "surface" => ("corners", "eyedropper", "mend.corners"),
        "repair_frame" => ("repair", "eyedropper", "mend.frame"),
        k if pn_model::found_light::MEASURED.contains(&k) => ("measure", "scope_waveform", "fx.measure"),
        _ => return,
    };
    if !of_a_clip || !g.find.is_empty() || g.modified {
        return;
    }
    let r = ui.alloc_fill(30.0).inset2(dim::PAD, 3.0);
    let b = Button::new(tr(words)).icon(icon).at(r.left_strip(148.0)).show(ui);
    let label = format!("{} · {name}", tr(words).text);
    if matches!(op, "depth" | "sky" | "faces" | "make") {
        let hint = match op {
            "depth" => "fx.depth.hint",
            "sky" => "mend.sky.hint",
            "faces" => "mend.faces.hint",
            _ if e.kind == "remove" => "mend.subjects.hint",
            _ => "mend.form.hint",
        };
        ui.tooltip(&b, tr(hint).text, None, None);
        if b.clicked {
            for o in clips {
                let mut a = json!({"op": "make", "clip": s.addr(o), "label": label});
                if op != "make" {
                    a["subject"] = json!(op)
                }
                // (what is found already is found again)
                let again = matches!(o, Obj::Clip(c) if crate::verbs::vision::found_there(s, *c));
                if again {
                    a["again"] = json!(true)
                }
                crate::verbs::grade::background(s, ui, &label, icon, "mask", a, move |o| crate::verbs::vision::made_again(o, again).filter(|_| again).map(String::from))
            }
        }
        if e.kind == "sky" && on("from") == 1 {
            crate::verbs::mend::graphic(ui, s, e)
        }
        return;
    }
    if matches!(op, "stamp" | "corners" | "dead_pixels" | "repair") {
        let hint = match op {
            "stamp" => "mend.stamp.hint",
            "corners" => "mend.corners.hint",
            "repair" => "mend.frame.hint",
            _ => "mend.dead.hint",
        };
        ui.tooltip(&b, tr(hint).text, None, None);
        if b.clicked {
            use crate::desk::pick::Aim;
            match op {
                "stamp" => s.pick.toggle(Aim::Stamp(e.id)),
                "corners" => {
                    s.pick.stroke.clear();
                    s.pick.toggle(Aim::Corner(e.id))
                }
                "repair" => {
                    s.run(ui, "fx", json!({"op": "repair", "target": format!("fx:{}", e.id), "label": label}));
                }
                _ => crate::verbs::grade::background(s, ui, &label, icon, "fx", json!({"op": op, "fx": format!("fx:{}", e.id), "label": label}), |_| None),
            }
        }
        if e.kind == "surface" {
            crate::verbs::mend::graphic(ui, s, e)
        }
        return;
    }
    if b.clicked {
        let all: Vec<String> = same(s, list, n, clips).iter().map(|o| s.addr(o)).collect();
        let label = format!("{} · {name}", tr(words).text);
        crate::verbs::grade::background(s, ui, &label, icon, "fx", json!({"op": op, "fxs": all, "label": label}), |_| None);
    }
}
/// An effect that works in outlines says so, and lets go of them.
fn limited(g: &Grid, ui: &mut Ui, s: &mut Session, e: &Effect) {
    if e.masks.is_empty() || !g.find.is_empty() || g.modified {
        return;
    }
    let t = ui.theme;
    let mut r = ui.alloc_fill(26.0).inset2(dim::PAD, 2.0);
    let b = Button::new(tr("desk.remove")).small().at(r.cut_r(64.0)).show(ui);
    ui.draw.text_elided(r, tr("outline.in").text, T11, t.text_2, Align::Left, Elide::End);
    if b.clicked {
        let label = ui.cmds.label("outline.remove").to_string();
        let ops: Vec<_> = e.masks.iter().map(|m| json!({"tool": "mask", "args": {"op": "delete", "target": format!("fx:{}", e.id), "shape": m.id.to_string()}})).collect();
        s.run(ui, "batch", json!({"label": label, "ops": ops}));
    }
}
/// Small heading inside a section.
pub fn caption(ui: &mut Ui, text: &str) {
    let t = ui.theme;
    let r = ui.alloc_fill(20.0);
    ui.draw.text_elided(r.inset2(dim::PAD, 0.0), text, T10, t.text_3, Align::Left, Elide::End);
}
/// Dragging the header moves the effect; with ⌥ it makes a copy (GT-2).
fn drag(ui: &mut Ui, r: &Response, o: &Obj, name: &str) {
    let (o, n) = (o.clone(), name.to_string());
    ui.drag_source(r, || ObjDrag(vec![o]), move |ui, p| ui.drag_ghost(p, "fx", &n, 1));
}
/// Effects that are dropped on a header go before or after it.
#[allow(clippy::too_many_arguments)]
fn drop_at(g: &mut Grid, ui: &mut Ui, s: &mut Session, r: Rect, list: &List, clips: &[Obj], n: usize, me: Option<ObjId>) {
    let sound = list.sound;
    let fits = move |o: &Obj| fits(o, sound);
    let Some(d) = ui.drop_target::<ObjDrag>(r, |d| !d.0.is_empty() && d.0.iter().all(fits)) else { return };
    let after = me.is_some() && ui.input.mouse.y > r.cy();
    // the header of the list is its head, the row below it its end
    let at = n + after as usize;
    if d.over {
        g.over_fx = true;
        let y = if after { r.b() } else { r.y };
        ui.drop_line(r.x, y, r.w);
    }
    if !d.dropped {
        return;
    }
    let Some(v) = ui.dragged::<ObjDrag>().map(|d| d.0.clone()) else { return };
    let copy = ui.input.mods.alt();
    place(ui, s, list, clips, &v, at, copy);
}
fn fits(o: &Obj, sound: bool) -> bool {
    match o {
        Obj::Preset(p) => crate::browser::apply::effect_id(p).is_some_and(|k| if sound { schemas::audio_fx(&k).is_some() } else { picture_fx(&k) }),
        Obj::Fx(..) => true,
        _ => false,
    }
}
/// Effects dropped anywhere else on the Inspector go to the end of the list they belong to.
pub fn drop_anywhere(g: &Grid, ui: &mut Ui, s: &mut Session, r: Rect, clips: &[Obj]) {
    let parts = super::clip::parts(s, clips);
    let (video, audio) = (&parts.video, &parts.audio);
    let (v, a) = (!video.is_empty(), !audio.is_empty());
    let Some(d) = ui.drop_target::<ObjDrag>(r, |d| !d.0.is_empty() && d.0.iter().all(|o| matches!(o, Obj::Preset(_)) && (v && fits(o, false) || a && fits(o, true)))) else { return };
    if g.over_fx {
        return;
    }
    if d.over {
        ui.drop_mark(r);
    }
    let Some(v) = d.dropped.then(|| ui.dragged::<ObjDrag>().map(|d| d.0.clone())).flatten() else { return };
    for o in &v {
        let Obj::Preset(k) = o else { continue };
        let sound = !fits(o, false) || video.is_empty();
        let on = if sound { audio } else { video };
        let Some(Obj::Clip(i)) = on.first() else { continue };
        let list = List { target: format!("clip:{i}"), owner: *i, sound, fx: vec![] };
        add(ui, s, &list, on, k.trim_start_matches("fx:"), None);
    }
}
#[allow(clippy::too_many_arguments)]
fn place(ui: &mut Ui, s: &mut Session, list: &List, clips: &[Obj], v: &[Obj], at: usize, copy: bool) {
    for (at, o) in (at..).zip(v) {
        match o {
            Obj::Preset(k) => add(ui, s, list, clips, k.trim_start_matches("fx:"), Some(at)),
            Obj::Fx(_, f) => {
                let here = list.fx.iter().position(|e| e.id == *f);
                let name = s.name(o);
                match here {
                    Some(i) if !copy => {
                        // its own place does not count
                        let to = if i < at { at - 1 } else { at };
                        if to != i {
                            let label = format!("{} · {name}", tr("fx.move"));
                            s.run(ui, "fx", json!({"op": "reorder", "fx": s.addr(o), "index": to, "label": label}));
                        } else {
                            ui.held_back("the effect was dropped where it is");
                        }
                    }
                    _ => {
                        let label = format!("{} · {name}", if copy { ui.cmds.label("object.duplicate") } else { tr("fx.move").to_string() });
                        s.run(ui, "fx", json!({"op": if copy { "copy" } else { "move" }, "fx": s.addr(o), "target": list.target, "index": at, "label": label}));
                    }
                }
            }
            _ => {}
        }
    }
}
/// Add an effect to every target; the first new one becomes the subject.
fn add(ui: &mut Ui, s: &mut Session, list: &List, clips: &[Obj], kind: &str, at: Option<usize>) {
    let label = format!("{} · {}", tr("fx.add"), name_of(kind));
    let mut a = json!({"op": "add", "type": kind, "label": label});
    if matches!(clips.first(), Some(Obj::Clip(_))) {
        a["clips"] = json!(clips.iter().map(|o| s.addr(o)).collect::<Vec<_>>());
    } else {
        a["target"] = json!(list.target);
    }
    if let Some(i) = at {
        a["index"] = json!(i);
    }
    let out = s.run(ui, "fx", a);
    let id = out.and_then(|o| o.json["fx"][0].as_str().and_then(|f| f.trim_start_matches("fx:").parse::<ObjId>().ok()));
    if let Some(id) = id {
        let o = Obj::Fx(list.owner, id);
        let a = s.addr(&o);
        s.set_sub(o);
        ui.set_subject(&a);
        ui.persist.set_bool(&format!("section/fx/{kind}"), true);
    }
    ui.relayout();
}
/// The button that adds, also a place to drop.
fn add_row(g: &mut Grid, ui: &mut Ui, s: &mut Session, list: &List, clips: &[Obj]) {
    let r = ui.alloc_fill(30.0);
    let mut b = r.inset2(dim::PAD, 4.0);
    let key = if list.sound { "add_sound_fx" } else { "add_fx" };
    let button = Button::new(Caption::keyed(key, tr("fx.add").text)).icon("plus");
    let w = button.wide(ui).max(104.0);
    let o = button.at(b.cut_l(w)).show(ui);
    let dragging = ui.dragging_any();
    b.cut_l(8.0);
    // what is there as one preset of one's own
    if !list.fx.is_empty() {
        let name = if list.fx.len() > 1 { tr("fx.keep_all").text } else { tr("fx.keep").text };
        let keep = Button::new(Caption::keyed("keep_fx", name)).icon("save");
        let w = keep.wide(ui).max(132.0).min(b.w);
        if keep.at(b.cut_l(w)).show(ui).clicked {
            let kind = if list.sound { "afx" } else { "fx" };
            let from = if list.target.starts_with("clip:") { json!({"op": "save", "from": list.target, "kind": kind}) } else { json!({"op": "save", "from": list.target}) };
            if let Some(o) = crate::verbs::media::library(s, ui, from) {
                let name = o["name"].as_str().unwrap_or("").to_string();
                s.toast(ui, Toast::new(ToastKind::Ok, trf("fx.kept", &[("name", &name)])));
            }
        }
        b.cut_l(8.0);
    }
    let t = ui.theme;
    if dragging || list.fx.is_empty() {
        ui.draw.text_elided(b, tr("fx.drop").text, T10, t.text_3, Align::Left, Elide::End);
    }
    drop_at(g, ui, s, r, list, clips, list.fx.len(), None);
    let menu = || {
        let l: Vec<&'static ParamSchema> = if list.sound { schemas::AUDIO_FX.iter().collect() } else { schemas::all_video_fx().collect() };
        let mut cats: Vec<&str> = vec![];
        for x in &l {
            if !cats.contains(&x.category) {
                cats.push(x.category);
            }
        }
        let mut m = Menu::new();
        for c in cats {
            let mut sub = Menu::new();
            for x in l.iter().filter(|x| x.category == c) {
                sub = sub.item(x.id, pick(x.en, x.zh)).unavailable(crate::plugs::why_not(x.id).as_deref());
            }
            m = m.sub(category(c), sub);
        }
        m
    };
    if let Some(k) = ui.menu_button(&o, menu) {
        add(ui, s, list, clips, &k, None);
    } else if let Some(k) = ui.menu_lit().filter(|k| !list.sound && ui.popup_open(o.id.child("menu")) && schemas::video_fx(k).is_some()).map(str::to_string) {
        s.hover_preset(ui, None, &Obj::Preset(format!("fx:{k}").into()), crate::moving::By::List);
    }
    g.shown += 1;
}
