//! Header of the Inspector (C-25): the target, why it is the target, the path to the subject, and the picture of a target that is not on
//! the screen (G-04 to G-07).
use crate::desk::target::Why;
use crate::objects::{Edge, Kind, Obj};
use crate::session::Session;
use pn_base::{Time, hash64};
use pn_model::{Clip, TrackKind};
use pn_engine::thumbs::Prio;
use pn_gpu::Tex;
use pn_ui::i18n::{Entry, trf};
use pn_ui::prelude::*;

pub const HEIGHT: f32 = 44.0;
/// Height of the row that says that the target is locked.
pub const LOCKED: f32 = 24.0;

pub const STRINGS: &[Entry] = &[
    ("inspector.n_of", "{n} {kind}", "{n} 个{kind}"),
    ("inspector.kinds.clip", "clips", "片段"),
    ("inspector.kinds.media", "media items", "媒体"),
    ("inspector.kinds.track", "tracks", "轨道"),
    ("inspector.kinds.marker", "markers", "标记"),
    ("inspector.kinds.transition", "transitions", "转场"),
    ("inspector.kinds.job", "jobs", "任务"),
    ("inspector.kinds.bin", "bins", "素材箱"),
    ("inspector.kinds.timeline", "timelines", "时间线"),
    ("inspector.kinds.gap", "gaps", "空隙"),
    ("inspector.kinds.other", "objects", "对象"),
    ("inspector.current", "Chosen", "选定"),
    ("inspector.following", "Following", "跟随"),
    ("inspector.selected", "Selected", "已选"),
    ("inspector.selected_n", "{n} selected", "已选 {n}"),
    ("inspector.under", "Under the playhead", "播放头下"),
    ("inspector.off_screen", "Not on screen", "不在画面中"),
    ("inspector.go_to", "Go to it", "转到"),
    ("inspector.unlock", "Unlock", "解锁"),
];
/// Short name of a kind in the plural.
pub fn plural(k: Kind) -> &'static str {
    match k {
        Kind::Clip => tr("inspector.kinds.clip"),
        Kind::Media | Kind::File => tr("inspector.kinds.media"),
        Kind::Track => tr("inspector.kinds.track"),
        Kind::Marker => tr("inspector.kinds.marker"),
        Kind::Transition => tr("inspector.kinds.transition"),
        Kind::Job => tr("inspector.kinds.job"),
        Kind::Bin => tr("inspector.kinds.bin"),
        Kind::Timeline => tr("inspector.kinds.timeline"),
        Kind::Gap => tr("inspector.kinds.gap"),
        _ => tr("inspector.kinds.other"),
    }
    .text
}
/// Why the target is the target (G-05).
pub fn reason(s: &Session, kind: Kind, n: usize) -> String {
    if kind != Kind::Clip {
        return if n > 1 { trf("inspector.selected_n", &[("n", &n.to_string())]) } else { tr("inspector.selected").text.into() };
    }
    match s.target_why() {
        Why::Current => tr("inspector.current").text.into(),
        Why::Following => tr("inspector.following").text.into(),
        Why::Selected(n) => trf("inspector.selected_n", &[("n", &n.to_string())]),
        Why::UnderPlayhead => tr("inspector.under").text.into(),
        Why::None => tr("inspector.selected").text.into(),
    }
}
/// What is wrong with the target and may turn up while it is shown: it stands in the header, where it moves nothing.
fn alarm(s: &Session, objs: &[Obj]) -> Option<&'static str> {
    objs.iter().take(64).find_map(|o| match o {
        Obj::Media(i) if s.f.p.media.get(i).is_some_and(|m| m.offline) => Some(tr("inspector.offline").text),
        Obj::Media(i) if s.f.p.media.get(i).is_some_and(|m| crate::replaced::marked(m)) => Some(crate::replaced::text()),
        Obj::Media(i) if s.f.p.media.get(i).is_some_and(|m| crate::replaced::grew(m)) => Some(tr("replaced.grew").text),
        Obj::Job(i) if s.job_status(*i).is_some_and(|x| !x.damage.is_empty()) => Some(tr("queue.damage").text),
        _ => None,
    })
}
/// The target in words: one by its name, several counted (G-05).
pub fn title(s: &Session, objs: &[Obj]) -> String {
    match objs {
        [] => String::new(),
        [o] => s.name(o),
        v => title_of(v[0].kind(), v.len()),
    }
}
/// Several of a kind in words.
pub fn title_of(k: Kind, n: usize) -> String {
    trf("inspector.n_of", &[("n", &n.to_string()), ("kind", plural(k))])
}
/// What an element of the path is called.
pub fn element(s: &Session, o: &Obj) -> String {
    match o {
        Obj::Param(a) => crate::params::title_of(a, s.seq().map(|q| &**q)),
        Obj::Key(_, t) => {
            let c = s.clip_of(&key_owner(s, o).unwrap_or(Obj::App)).map(|c| c.start + (*t - c.key_origin)).unwrap_or(*t);
            let r = s.rate();
            r.timecode(r.to_frame(c + s.seq().map_or(Time::ZERO, |q| q.start_tc)), s.seq().is_some_and(|q| q.drop_frame))
        }
        Obj::Point(a, i) if !a.ends_with(".eq") => format!("{} {}", Kind::Point.name(), i + 1),
        o => s.name(o),
    }
}
fn key_owner(s: &Session, o: &Obj) -> Option<Obj> {
    let Obj::Key(a, _) = o else { return None };
    s.object_at(&pn_commands::tools::params::split_param(a).0)
}
pub fn show(ui: &mut Ui, s: &mut Session, r: Rect, kind: Kind, objs: &[Obj]) {
    let t = ui.theme;
    ui.draw.rect(r, t.bg_panel);
    ui.push_scope("header");
    let mut b = r.inset2(dim::PAD, 5.0);
    let away = kind == Kind::Clip && s.off_screen();
    if away {
        off_screen(ui, s, &mut b);
    }
    let mut one = b.cut_t(17.0);
    // line 1: the target and why
    let alarm = alarm(s, objs);
    let why = match alarm {
        Some(a) => a.to_string(),
        None if away => tr("inspector.off_screen").text.to_string(),
        None => reason(s, kind, objs.len()),
    };
    let w = ui.draw.text.width(&why, T10).ceil().min(one.w * 0.5);
    ui.draw.text_elided(one.cut_r(w), &why, T10, if away || alarm.is_some() { t.warn } else { t.text_3 }, Align::Right, Elide::End);
    one.cut_r(8.0);
    let name = title(s, objs);
    let icon = icon_of(s, &objs[0]);
    let i = one.cut_l(14.0);
    ui.draw.icon(i, icon, 12.0, t.text_3);
    one.cut_l(4.0);
    let id = ui.make_id("target");
    // (where something in it is the subject it is the way up)
    let o = ui.interact(one, id, if s.sub.is_empty() { Sense::CLICK } else { Sense::PART });
    let drawn = ui.draw.text_elided(one, &name, T11.weight(600), t.text_1, Align::Left, Elide::Middle);
    // bins the application makes by itself have no address of their own
    let own = matches!(objs[0], Obj::Bin(i) if crate::browser::catalog::smart::is(i));
    let addr = if own { String::new() } else { s.addr(&objs[0]) };
    if o.clicked && !s.sub.is_empty() {
        // up to the target itself
        s.sub.clear();
        ui.set_subject("");
        ui.relayout();
    }
    if drawn.w > 0.0 {
        let tip = if addr.is_empty() { kind.name().to_string() } else { format!("{} · {addr}", kind.name()) };
        ui.tooltip(&o, &name, None, Some(&tip));
    }
    let a = addr.clone();
    // a way up where something in it is the subject
    let role = if s.sub.is_empty() { Role::Text } else { Role::Link };
    ui.node(id, "target", one, role, &name, |n| {
        n.addr = a;
        n.value(why.clone());
    });
    // line 2: the path, every element leads to itself
    b.cut_t(1.0);
    let path = s.path();
    let line = b.cut_t(16.0);
    if let Some(o) = breadcrumb(ui, s, line, &path, kind, objs) {
        if o.kind().is_part() {
            s.set_sub(o.clone());
            let a = s.addr(&o);
            ui.set_subject(&a);
        } else {
            // a part of the path that is an object of its own, shown in the panel of the target
            if !objs.contains(&o) {
                s.sel.replace(o);
                s.held = true;
            }
            s.sub.clear();
            ui.set_subject("");
        }
        ui.relayout();
    }
    let hair = ui.draw.hair();
    ui.draw.rect(rect(r.x, r.b() - hair, r.w, hair), t.line_soft);
    ui.pop_scope();
}
/// The path in one line; keeps its right end, where the subject is.
fn breadcrumb(ui: &mut Ui, s: &Session, r: Rect, path: &[Obj], kind: Kind, objs: &[Obj]) -> Option<Obj> {
    let t = ui.theme;
    if path.len() < 2 {
        let text = match path.first() {
            Some(Obj::Clip(_)) if objs.len() > 1 => span(s, objs),
            Some(o) if o.kind() == kind => where_is(s, o),
            _ => kind.name().to_string(),
        };
        ui.draw.text_elided(r, &text, T11, t.text_2, Align::Left, Elide::End);
        return None;
    }
    let names: Vec<String> = path.iter().map(|o| element(s, o)).collect();
    let widths: Vec<f32> = names.iter().map(|n| ui.draw.text.width(n, T11).ceil()).collect();
    const SEP: f32 = 14.0;
    let total: f32 = widths.iter().sum::<f32>() + SEP * (path.len() - 1) as f32;
    // what does not fit is taken from the front
    let mut over = (total - r.w).max(0.0);
    let mut x = r.x;
    let mut hit = None;
    ui.push_scope("path");
    for (i, o) in path.iter().enumerate() {
        let last = i + 1 == path.len();
        let least = if last { 40.0f32 } else { 22.0 }.min(widths[i]);
        let w = (widths[i] - over).max(least);
        over -= widths[i] - w;
        let c = rect(x, r.y, w, r.h);
        let id = ui.make_id(i);
        let resp = ui.press_row("inspector.path", c.centered(w, 20.0), id);
        ui.draw.text_elided(c, &names[i], T11, if last || resp.hovered { t.text_1 } else { t.text_2 }, Align::Left, if last { Elide::End } else { Elide::Middle });
        let addr = s.addr(o);
        ui.tooltip(&resp, &names[i], None, Some(&format!("{} · {addr}", o.kind().name())));
        ui.node(id, i, c, Role::Link, &names[i], |n| {
            n.flag(Flags::SELECTED, last);
            n.addr = addr;
            n.min_hit = 0.0;
        });
        if resp.clicked {
            hit = Some(o.clone());
        }
        x += w;
        if !last {
            ui.draw.icon(rect(x, r.cy() - 5.0, SEP, 10.0).centered(10.0, 10.0), "chevron_right", 10.0, t.text_4);
            x += SEP;
        }
    }
    ui.pop_scope();
    hit
}
/// Tracks and time of several clips.
fn span(s: &Session, objs: &[Obj]) -> String {
    let Some(q) = s.seq() else { return String::new() };
    // the tracks in the order the selection names them
    let mut ids: Vec<(TrackKind, usize)> = vec![];
    let mut t: Option<(Time, Time)> = None;
    let mut add = |at: (TrackKind, usize), c: &Clip| {
        if ids.last() != Some(&at) && !ids.contains(&at) {
            ids.push(at);
        }
        t = Some(t.map_or((c.start, c.end()), |x| (x.0.min(c.start), x.1.max(c.end()))));
    };
    let picked = s.picked();
    if picked.is(objs) {
        picked.clips.iter().zip(picked.places()).for_each(|(c, (k, t, _))| add((k, t), &c.1));
    } else {
        for o in objs {
            let Obj::Clip(i) = o else { continue };
            if let (Some((k, t, _)), Some(c)) = (s.place(*i), s.clip_ref(*i)) {
                add((k, t), c);
            }
        }
    }
    let mut tracks: Vec<String> = vec![];
    for (k, t) in ids {
        tracks.extend(q.list(k).get(t).map(|t| q.track_label(t.id)));
    }
    let Some((a, b)) = t else { return Kind::Clip.name().into() };
    let tc = |t: Time| q.rate.timecode(q.rate.to_frame(t + q.start_tc), q.drop_frame);
    if tracks.len() > 3 {
        tracks.truncate(3);
        tracks.push("…".into());
    }
    format!("{}  {} – {}", tracks.join(" "), tc(a), tc(b))
}
/// Where a target without a subject is.
fn where_is(s: &Session, o: &Obj) -> String {
    let Some(q) = s.seq() else { return o.kind().name().into() };
    let tc = |t: Time| q.rate.timecode(q.rate.to_frame(t + q.start_tc), q.drop_frame);
    match o {
        Obj::Clip(i) => match q.find(*i) {
            // sound between frames: the nearest one, and by how many samples
            Some((tr, _, c)) => {
                let at = |t: Time| match pn_model::edit::between_frames(q, t) {
                    0 => tc(t),
                    n => format!("{} {}", q.rate.timecode(q.rate.to_frame_round(t + q.start_tc), q.drop_frame), format!("{n:+}").replace('-', "−")),
                };
                format!("{}  {} – {}", q.track_label(tr.id), at(c.start), at(c.end()))
            }
            None => Kind::Clip.name().into(),
        },
        Obj::Transition(i, e) => match q.find(*i) {
            Some((tr, _, c)) => format!("{}  {}  {}", q.track_label(tr.id), crate::objects::clip_name(c), tc(if *e == Edge::Head { c.start } else { c.end() })),
            None => Kind::Transition.name().into(),
        },
        Obj::Marker(i) => crate::marks::find(q, *i).map(|m| tc(m.t)).unwrap_or_default(),
        Obj::Gap(k, _) => s.extent(o).map_or(String::new(), |(a, b)| format!("{}  {} – {}", q.track_label(*k), tc(a), tc(b))),
        Obj::Track(i) => match q.track(*i).map(|t| t.name.clone()).filter(|n| !n.is_empty() && *n != q.track_label(*i)) {
            Some(n) => format!("{}  {n}", Kind::Track.name()),
            None => Kind::Track.name().into(),
        },
        Obj::Media(i) => s.f.p.media.get(i).map(|m| pn_base::file_name(&m.path).to_string()).unwrap_or_default(),
        o => o.kind().name().into(),
    }
}
pub fn icon_of(s: &Session, o: &Obj) -> &'static str {
    use pn_model::{ClipKind, TrackKind};
    match o {
        Obj::Clip(i) => match s.seq().and_then(|q| q.find(*i)) {
            Some((t, ..)) if t.kind == TrackKind::Audio => "waveform",
            Some((t, ..)) if t.kind == TrackKind::Subtitle => "subtitle",
            Some((_, _, c)) => match c.kind {
                ClipKind::Title => "title",
                ClipKind::Generator => "generator",
                ClipKind::Adjustment => "adjustment",
                ClipKind::Compound => "compound",
                ClipKind::Multicam => "multicam",
                ClipKind::Comp => "node_layer",
                ClipKind::Media => "film",
            },
            None => "film",
        },
        Obj::Track(i) => match s.seq().and_then(|q| q.track(*i)).map(|t| t.kind) {
            Some(TrackKind::Audio) => "waveform",
            Some(TrackKind::Subtitle) => "subtitle",
            _ => "film",
        },
        Obj::Timeline(_) => "timeline",
        Obj::Project => "project",
        Obj::App => "settings",
        Obj::Bin(_) => "bin",
        Obj::Media(_) | Obj::File(_) => "film",
        Obj::Marker(_) => "marker",
        Obj::Gap(..) => "gap",
        Obj::Transition(..) | Obj::Cut(..) => "transition",
        Obj::Job(_) => "queue",
        Obj::Lut(_) => "lut",
        Obj::Still(_) => "still_grab",
        Obj::Preset(_) => "fx",
        Obj::Bus(_) => "mixer",
        _ => "sliders",
    }
}
/// The picture of a clip as it looks with every edit, wherever the playhead is.
pub fn picture(s: &Session, clip: pn_base::Id, h: u32) -> Option<Tex> {
    let seq = s.seq()?.clone();
    let c = seq.clip(clip)?;
    let last = (c.end() - seq.rate.frame_dur()).max(c.start);
    let t = s.f.t.clamp(c.start, last);
    let mut k = [0u8; 24];
    k[..8].copy_from_slice(&s.f.rev.to_le_bytes());
    k[8..16].copy_from_slice(&clip.to_le_bytes());
    k[16..].copy_from_slice(&t.0.to_le_bytes());
    s.app.engine.thumbs.timeline(hash64(&k, 0x1715), &s.f.p, &seq, t, Some(clip), h, Prio::Pointer)
}
/// A live picture of a target that is not on the screen, and the way to it (G-06), at the right of the header: nothing below it moves.
fn off_screen(ui: &mut Ui, s: &mut Session, b: &mut Rect) {
    let t = ui.theme;
    let clip = s.target_clip();
    ui.push_scope("off_screen");
    let p = ui.draw.snap_rect(b.cut_r(64.0).centered(64.0, 36.0));
    ui.draw.rect(p, t.bg_black);
    if let Some(x) = clip.as_ref().and_then(|c| picture(s, c.id, 108)) {
        let (w, h) = (x.width().max(1) as f32, x.height().max(1) as f32);
        let k = (p.w / w).min(p.h / h);
        ui.draw.image(p.centered(w * k, h * k), &x, &ImageOpts { opaque: true, ..Default::default() });
    }
    let id = ui.make_id("strip");
    ui.node(id, "strip", p, Role::Group, tr("inspector.off_screen").text, |_| {});
    b.cut_r(8.0);
    let name = tr("inspector.go_to");
    let w = (ui.draw.text.width(name.text, T11.weight(500)) + 16.0).ceil().min(80.0);
    let go = Button::new(name).at(b.cut_r(w).centered(w, 22.0)).show(ui);
    b.cut_r(8.0);
    if go.clicked {
        if let Some(c) = clip {
            s.push_back();
            let last = (c.end() - s.rate().frame_dur()).max(c.start);
            let t = s.f.t.clamp(c.start, last);
            s.place_playhead(t, false);
        }
    }
    ui.pop_scope();
}
/// Locked track of the target.
pub fn locked(s: &Session, objs: &[Obj]) -> Option<pn_base::Id> {
    let q = s.seq()?;
    objs.iter().take(64).find_map(|o| match o {
        Obj::Clip(i) | Obj::Cut(i, _) | Obj::Transition(i, _) => s.track_of(*i).filter(|f| f.0.locked).map(|f| f.0.id),
        Obj::Track(i) => q.track(*i).filter(|t| t.locked).map(|t| t.id),
        _ => None,
    })
}
/// Why nothing below can be changed, and the way to change that.
pub fn locked_row(ui: &mut Ui, s: &mut Session, r: Rect, track: pn_base::Id) {
    let t = ui.theme;
    let Some(label) = s.seq().map(|q| q.track_label(track)) else { return };
    ui.push_scope("locked");
    ui.draw.rect(r, t.bg_stripe);
    let mut b = r.inset2(dim::PAD, 0.0);
    ui.draw.icon(b.cut_l(12.0), "lock", 12.0, t.warn);
    b.cut_l(6.0);
    let name = tr("inspector.unlock");
    let w = ui.draw.text.width(name.text, T11.weight(500)).ceil() + 16.0;
    let go = b.cut_r(w);
    b.cut_r(8.0);
    let text = trf("param.locked", &[("t", &label)]);
    ui.draw.text_elided(b, &text, T11, t.text_1, Align::Left, Elide::End);
    if Button::new(name).small().ghost().at(go.mid_strip(20.0)).show(ui).clicked {
        s.run(ui, "track", serde_json::json!({"op": "set", "track": format!("track:{track}"), "values": {"locked": false}, "label": format!("{} · {label}", name.text)}));
    }
    let hair = ui.draw.hair();
    ui.draw.rect(rect(r.x, r.b() - hair, r.w, hair), t.line_soft);
    let id = ui.make_id("row");
    ui.node(id, "row", r, Role::Group, &text, |_| {});
    ui.pop_scope();
}
