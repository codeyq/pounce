//! Parameters of model objects as the toolkit's parameter component (G-41, E-1): one adapter for the Inspector, the desk, strips, nodes and
//! the keyframe editor. Everything a parameter can do is turned into `param_set` and `keyframe`, the commands agents use (G-16).
pub mod look;
pub mod pins;

pub use look::{Factor, Look, LookCtx, choice_name, choice_of, group_name, group_title, of_photos, param_name};

use crate::objects::*;
use crate::session::Session;
use pn_base::*;
use pn_commands::control::aim::{Kind as Moved, Spot};
use pn_commands::tools::objects as own;
use pn_commands::tools::params::{Target, split_param};
use pn_model::params::{num, value_json};
use pn_model::*;
use pn_ui::i18n::{Entry, Lang, trf};
use pn_ui::prelude::{Choice, EditPhase, Id as WidgetId, KeyState, PARAM_TYPE, ParamAct, ParamDesc, ParamKind, ParamSource, ParamVal, Source, Toast, ToastKind, Ui, tr};
use serde_json::{Map, Value, json};
use std::cell::OnceCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};

pub const STRINGS: &[Entry] = &[
    ("param.tag_open", "Unspecified", "未指定"),
    ("param.at1080", "Pixels of a picture of 1080 lines", "以 1080 线画面计的像素"),
    ("param.pivot", "0 is mid grey of the working space", "0 表示工作空间的中灰"),
    ("param.motion_blur", "Shutter of animated movement: 100 % is 360°", "运动的快门：100 % 为 360°"),
    ("param.distort_edge", "Bends the corners more than the middle; against Lens Distortion it straightens a wave", "弯曲四角多于中间；与镜头畸变方向相反时可拉直波形畸变"),
    ("param.media_exposure", "Stops, in linear light before anything else", "线性光下、一切处理之前的档数"),
    ("param.media_channels", "For every clip of this media item that does not choose for itself", "用于此媒体中未自行选择的所有片段"),
    ("param.field_azimuth", "0° is ahead, 90° to the left, 180° behind", "0° 为正前方，90° 为左侧，180° 为后方"),
    ("param.field_pan", "In a sound field its direction says where it is", "在声场中由方向决定位置"),
    ("param.fx_key", "Only plug-ins of tracks and buses can listen to another track", "只有轨道和总线上的插件可以听另一条轨道"),
    ("param.field_spread", "0° is a point; for a stereo clip it is the angle between left and right", "0° 为一个点；立体声片段为左右声道之间的夹角"),
    ("param.clip_channels", "Stereo follows the media item", "立体声时跟随媒体的设置"),
    ("param.native", "Native", "原样"),
    ("param.reading_fonts", "Reading the fonts of this Mac…", "正在读取本机字体…"),
    ("param.outside", "Animated, and the playhead is outside of it", "已设关键帧，播放头不在其范围内"),
    ("param.outside_n", "Animated, and the playhead is outside of {n} of them", "已设关键帧，播放头不在其中 {n} 个的范围内"),
    ("param.part_of", "Part of a fade of {t} that was cut; a number makes it a whole one", "{t} 淡变被切开后的一部分；填数值则成为完整淡变"),
    ("param.before_cut", "Begins before the cut; another one would begin here", "从切点之前开始；换一种则从这里开始"),
    ("param.after_cut", "Ends behind the cut; another one would end here", "在切点之后结束；换一种则在这里结束"),
    ("param.locked", "Track {t} is locked", "轨道 {t} 已锁定"),
    ("param.no_expressions", "Evaluated once: it refers to nothing that changes", "已计算为数值：其中没有会变化的内容"),
    ("param.no_links", "Parameters of this object cannot be linked", "此对象的参数不能链接"),
    ("param.link", "Link", "链接"),
    ("param.unlink", "Remove link", "移除链接"),
    ("param.follows", "Follows {what}", "跟随 {what}"),
    ("param.broken", "The link does not work: {why}. The own value is used", "链接无效：{why}。使用自身的值"),
    ("param.clear_of_subtitles", "clear of subtitles", "避让字幕"),
    ("param.in_safe_area", "in the safe area", "安全区内"),
    ("param.of_light_before", "measured before the last edits ({n} × white): measure the light again", "在最近的修改之前测量（白的 {n} 倍）：请重新测量亮度"),
    ("param.of_light", "measured: what is bright in the clip here is {n} × white, 0.75 of it; what is darker than 0.2 × white counts less", "已测量：片段此处的亮部为白的 {n} 倍，取其 0.75；低于白的 0.2 倍的光按暗度减弱"),
    ("param.of_headroom", "the clip holds light up to {n} × white: {d} of what is bright in it", "片段最亮到 {n} 倍白：其中亮的部分的 {d}"),
    ("param.to_left", "{n} left", "左移 {n}"),
    ("param.to_right", "{n} right", "右移 {n}"),
    ("param.to_top", "{n} up", "上移 {n}"),
    ("param.to_bottom", "{n} down", "下移 {n}"),
    ("param.no_keys", "Keyframes do not fit this parameter", "关键帧不适用于此参数"),
];

/// What the expression of a parameter makes at some moments of the timeline (stored values). None: there is none.
pub fn made(s: &Session, o: &Obj, table: Table, id: &str, times: &[Time]) -> Option<Vec<[f32; 4]>> {
    let q = s.seq()?;
    let r = s.table_ref(o, table)?;
    let d = r.schema.def(id).filter(|_| r.set.link(id).is_some())?;
    let owner = link_owner(o, table)?;
    let n = d.ty.comps();
    let user = if let Obj::CompNode(c, _) = o { s.comp_clip(*c).map(|k| (k, *c)) } else { None };
    Some(
        times
            .iter()
            .map(|t| {
                let eval = match &user {
                    Some((k, c)) => links::Eval::of_comp(&s.f.p, q, links::User::new(&s.f.p, k, comp_fx(k, *c), *c, *t)),
                    None => links::Eval::new(&s.f.p, q),
                };
                match eval.value(owner, id, *t) {
                    Ok(expr::Val::Num(v, m)) => std::array::from_fn(|c| if c < n { (v[if m == 1 { 0 } else { c }] as f32).clamp(d.min, d.max) } else { 0.0 }),
                    _ => d.def,
                }
            })
            .collect(),
    )
}
/// The effect by which a clip uses a composition; None: it is its picture.
fn comp_fx(k: &Clip, c: pn_base::Id) -> Option<pn_base::Id> {
    k.fx.iter().find(|f| f.comp == c).map(|f| f.id).filter(|_| k.kind != ClipKind::Comp || k.comp != c)
}
fn link_owner(o: &Obj, table: Table) -> Option<links::Owner> {
    Some(match (o, table) {
        (Obj::Clip(i), Table::Main) => links::Owner::Clip(*i),
        (Obj::Clip(i), Table::Content) => links::Owner::Own(*i),
        (Obj::Node(c, n), _) => links::Owner::Node(*c, *n),
        (Obj::Fx(_, f), _) => links::Owner::Fx(*f),
        (Obj::CompNode(c, n), _) => links::Owner::Comp(*c, *n),
        _ => return None,
    })
}

/// What lies under the values of a caption, or under the style of a track of them. None: their defaults.
pub fn under(q: &Sequence, o: &Obj, t: Table) -> Option<ParamSet> {
    match (o, t) {
        (Obj::Clip(i), Table::Content) => pn_render::titles::under(q, q.find(*i).filter(|f| f.0.kind == TrackKind::Subtitle)?.2),
        (Obj::Track(i), Table::Main) => q.track(*i).filter(|t| t.kind == TrackKind::Subtitle).map(|_| pn_render::titles::under_style(q)),
        _ => None,
    }
}

/// Parameter table and values behind one address.
pub struct ParamRef<'a> {
    pub schema: &'static ParamSchema,
    pub set: &'a ParamSet,
    /// Time of the playhead in the object's own time.
    pub t: Time,
}
/// Which parameters of an object: a clip has several tables.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Table {
    /// The main one: transform of a clip, parameters of a node, effect, window or transition, strip of a track.
    Main,
    /// Audio of a clip.
    Audio,
    /// Title text or generator settings.
    Content,
    /// Name, label, speed, settings: what the object itself has.
    Own,
    /// Output sizing of a timeline, reference sizing of a still.
    Sizing,
    /// What a clip or a timeline has for the target that the timeline is seen for.
    Trim,
}
pub(crate) fn empty() -> &'static ParamSet {
    static E: OnceLock<ParamSet> = OnceLock::new();
    E.get_or_init(ParamSet::default)
}
/// Finds the parameters of an object. `table` chooses between several tables of one object ("audio" of a clip).
pub fn lookup<'a>(s: &'a Sequence, o: &Obj, t: Time, audio: bool) -> Option<ParamRef<'a>> {
    let local = |c: &Clip| c.local_time(t);
    Some(match o {
        Obj::Clip(i) | Obj::Node(i, _) | Obj::Transition(i, _) => return of_clip(s.clip(*i)?, o, t, audio),
        Obj::Window(_, _, w) => {
            let (c, x) = s.tracks().flat_map(|t| t.clips.iter()).find_map(|c| {
                let g = c.grade.as_ref()?;
                g.nodes.iter().flat_map(|n| n.windows.iter()).find(|x| x.id == *w).map(|x| (c, x))
            })?;
            ParamRef { schema: schemas::window(), set: &x.params, t: local(c) }
        }
        Obj::Fx(_, f) => {
            let e = find_fx(s, *f)?;
            let at = s.tracks().flat_map(|t| t.clips.iter()).find(|c| c.fx.iter().chain(&c.afx).any(|x| x.id == *f)).map_or(t, |c| local(c));
            ParamRef { schema: effect_schema(s, *f)?, set: &e.params, t: at }
        }
        // (nothing is heard of subtitles: what their track has is their style)
        Obj::Track(i) => match s.track(*i)? {
            x if x.kind == TrackKind::Subtitle => ParamRef { schema: schemas::title(), set: &x.style, t: Time::ZERO },
            x => ParamRef { schema: schemas::track_audio(), set: &x.audio, t },
        },
        Obj::Timeline(_) | Obj::Bus(0) => ParamRef { schema: schemas::track_audio(), set: &s.master, t },
        Obj::Bus(i) => ParamRef { schema: schemas::track_audio(), set: &s.bus(*i)?.audio, t },
        Obj::Send(i) => ParamRef { schema: schemas::send(), set: &s.feeds().flat_map(|f| &f.1.sends).find(|x| x.id == *i)?.params, t },
        Obj::Group(i) => ParamRef { schema: schemas::vca(), set: &s.vca(*i)?.params, t },
        _ => return None,
    })
}
/// Parameters of a clip, or of a node or transition of it.
pub fn of_clip<'a>(c: &'a Clip, o: &Obj, t: Time, audio: bool) -> Option<ParamRef<'a>> {
    let t = c.local_time(t);
    Some(match o {
        Obj::Clip(_) if audio => ParamRef { schema: schemas::clip_audio(), set: &c.audio, t },
        Obj::Clip(_) => ParamRef { schema: schemas::clip_video(), set: &c.video, t },
        Obj::Node(_, n) => match c.grade.as_ref().and_then(|g| g.node(*n)) {
            Some(n) => ParamRef { schema: n.schema(), set: &n.params, t },
            None => ParamRef { schema: schemas::node(), set: empty(), t },
        },
        Obj::Transition(_, e) => {
            let x = if *e == Edge::Head { c.head.as_ref() } else { c.tail.as_ref() }?;
            ParamRef { schema: schemas::transition(&x.kind)?, set: &x.params, t }
        }
        _ => return None,
    })
}
/// Title text or generator settings of a clip.
pub fn lookup_content(c: &Clip, t: Time) -> Option<ParamRef<'_>> {
    let schema = match c.kind {
        ClipKind::Title => schemas::title(),
        ClipKind::Generator => schemas::generator(&c.generator)?,
        _ => return None,
    };
    Some(ParamRef { schema, set: &c.gen_params, t: c.local_time(t) })
}
/// What the commands call this object; None for objects without parameters of their own.
pub fn target_of(o: &Obj) -> Option<Target> {
    Some(match o {
        Obj::Clip(i) => Target::Clip(*i),
        Obj::Node(c, n) => Target::Node(*c, *n),
        Obj::CompNode(c, n) => Target::CompNode(*c, *n),
        Obj::Fx(_, f) => Target::Fx(*f),
        Obj::Transition(c, e) => Target::Transition(*c, *e == Edge::Head),
        Obj::Window(_, _, w) => Target::Window(*w),
        Obj::Track(i) => Target::Track(*i),
        Obj::Bus(i) if *i != 0 => Target::Bus(*i),
        Obj::Send(i) => Target::Send(*i),
        Obj::Group(i) => Target::Vca(*i),
        Obj::Media(i) => Target::Media(*i),
        Obj::Project => Target::Project,
        Obj::Timeline(i) => Target::Timeline(*i),
        Obj::Marker(i) => Target::Marker(*i),
        Obj::Bin(i) => Target::Bin(*i),
        Obj::Still(i) => Target::Still(*i),
        Obj::Job(i) => Target::Job(*i),
        _ => return None,
    })
}
impl Session {
    /// Address of a table of an object as the commands accept it.
    pub fn table_addr(&self, o: &Obj, t: Table) -> String {
        match (o, t) {
            (Obj::Clip(i), Table::Content) => match self.clip_ref(*i).map(|c| c.kind) {
                Some(ClipKind::Generator | ClipKind::Comp) => format!("generator:{i}"),
                _ => format!("title:{i}"),
            },
            (Obj::Clip(i) | Obj::Timeline(i), Table::Trim) => format!("trim:{i}"),
            (Obj::Timeline(_), Table::Main) | (Obj::Bus(0), _) => "master".into(),
            (o, _) => self.addr(o),
        }
    }
    /// Values of a table of an object at the playhead.
    pub fn table_ref(&self, o: &Obj, t: Table) -> Option<ParamRef<'_>> {
        match t {
            Table::Own => None,
            Table::Trim => {
                let q = self.seq()?;
                let target = self.f.p.target_of(q)?.name.clone();
                let list = match o {
                    Obj::Clip(i) => &self.clip_ref(*i)?.trims,
                    Obj::Timeline(i) if *i == q.id => &q.trims,
                    _ => return None,
                };
                Some(ParamRef { schema: schemas::node(), set: pn_model::trims::of(list, &target).map_or(empty(), |t| &t.params), t: Time::ZERO })
            }
            Table::Sizing => match o {
                Obj::Timeline(i) => self.f.p.seq(*i).map(|q| ParamRef { schema: schemas::output_sizing(), set: &q.sizing, t: self.f.t }),
                Obj::Still(i) => self.f.p.stills.iter().find(|x| x.id == *i).map(|x| ParamRef { schema: schemas::reference_sizing(), set: &x.sizing, t: Time::ZERO }),
                _ => None,
            },
            Table::Content => {
                let Obj::Clip(i) = o else { return None };
                let c = self.clip_ref(*i)?;
                if c.kind == ClipKind::Comp {
                    // what its composition offers
                    return links::own_schema(&self.f.p, c).filter(|s| !s.defs.is_empty()).map(|schema| ParamRef { schema, set: &c.gen_params, t: c.local_time(self.f.t) });
                }
                lookup_content(c, self.f.t)
            }
            t => self.param_ref(o, t == Table::Audio),
        }
    }
    /// What lies under values of captions (`under`), and both together, which is what is seen.
    fn under(&self, o: &Obj, t: Table) -> Option<(ParamSet, ParamSet)> {
        // (asked of everything that is shown: most is no caption)
        let words = match o {
            Obj::Clip(i) if t == Table::Content => self.track_of(*i)?.0.kind == TrackKind::Subtitle,
            _ => matches!(o, Obj::Track(_)),
        };
        let u = under(self.seq().filter(|_| words)?, o, t)?;
        let mut seen = u.clone();
        seen.merge(self.table_ref(o, t)?.set);
        Some((u, seen))
    }
    /// The clip whose time an object lives in.
    pub fn clip_of(&self, o: &Obj) -> Option<&ClipRef> {
        let s = self.seq()?;
        match o {
            Obj::Clip(i) | Obj::Node(i, _) | Obj::Transition(i, _) | Obj::Cut(i, _) | Obj::Version(i, _) => self.clip_ref(*i),
            Obj::Fx(_, f) => s.tracks().flat_map(|t| t.clips.iter()).find(|c| c.fx.iter().chain(&c.afx).any(|x| x.id == *f)),
            Obj::Window(..) => match self.settle(o.clone()) {
                Obj::Window(i, ..) => self.clip_ref(i),
                _ => None,
            },
            Obj::CompNode(c, _) => self.comp_clip(*c).and_then(|c| self.clip_ref(c.id)),
            _ => None,
        }
    }
    /// Object and table behind the address of a parameter: "clip:12.opacity", "title:12.size", "node:12/3.gain[0]", "project.working".
    pub fn param_at(&self, addr: &str) -> Option<(Obj, Table, String)> {
        let (head, param, _) = split_param(addr.split('@').next().unwrap_or(addr));
        let param = param?;
        let o = self.object_at(&head)?;
        // (an axis is there as long as the axes have keyframes of their own)
        let axis = |r: &ParamRef| pn_model::params::axis_of(r.schema, &param).is_some_and(|(i, _)| r.set.split(r.schema.defs[i].id));
        let has = |t: Table| self.table_ref(&o, t).is_some_and(|r| r.schema.find(&param).is_some() || axis(&r));
        let t = match &o {
            Obj::Job(_) => schemas::job().find(&param).map(|_| Table::Main),
            Obj::Clip(i) => {
                let sound = self.track_of(*i).is_some_and(|f| f.0.kind == TrackKind::Audio);
                let order = if head.starts_with("clip:") { [if sound { Table::Audio } else { Table::Main }, if sound { Table::Main } else { Table::Audio }] } else { [Table::Content; 2] };
                order.into_iter().find(|t| has(*t))
            }
            _ => [Table::Main, Table::Sizing].into_iter().find(|t| has(*t)),
        };
        let t = t.or_else(|| target_of(&o).and_then(|t| own::table(&t)).filter(|s| s.find(&param).is_some()).map(|_| Table::Own))?;
        Some((o, t, param))
    }
    /// Object behind an address: "clip:12", "track:A1", "transition:12.head", "master".
    pub fn object_at(&self, addr: &str) -> Option<Obj> {
        let (k, v) = addr.split_once(':').unwrap_or((addr, ""));
        let id = |s: &str| s.parse::<Id>().ok();
        Some(match k {
            "project" => Obj::Project,
            "app" => Obj::App,
            "master" => Obj::Bus(0),
            "bus" => Obj::Bus(id(v)?),
            "send" => Obj::Send(id(v)?),
            "group" => Obj::Group(id(v)?),
            "track" => {
                let s = self.seq()?;
                let l = match v.chars().next()? {
                    'V' => &s.video,
                    'A' => &s.audio,
                    'S' => &s.subs,
                    _ => return id(v).map(Obj::Track),
                };
                Obj::Track(l.get(v[1..].parse::<usize>().ok()?.checked_sub(1)?)?.id)
            }
            "transition" => {
                let (c, e) = v.split_once('.').unwrap_or((v, "head"));
                Obj::Transition(id(c)?, if e == "tail" { Edge::Tail } else { Edge::Head })
            }
            "marker" => Obj::Marker(id(v)?),
            "gap" => crate::host::gap(self, v)?,
            "bin" => Obj::Bin(id(v)?),
            "still" => Obj::Still(id(v)?),
            "job" => Obj::Job(id(v)?),
            "fx" => {
                let f = id(v)?;
                let c = self.seq()?.tracks().flat_map(|t| t.clips.iter()).find(|c| c.fx.iter().chain(&c.afx).any(|x| x.id == f)).map_or(0, |c| c.id);
                Obj::Fx(c, f)
            }
            "window" | "mask" => {
                self.settle(Obj::Window(0, 0, id(v)?))
            }
            _ => owner_of(addr)?,
        })
    }
    /// What an address means to the selection: an object for the address of an object or of its section, else the parameter (G-07).
    pub fn subject_at(&self, addr: &str) -> Obj {
        let (_, param, _) = split_param(addr);
        match param {
            None if !addr.starts_with("ui:") => self.object_at(addr).filter(|o| o.kind().is_part()).unwrap_or_else(|| Obj::Param(addr.into())),
            _ => Obj::Param(addr.into()),
        }
    }
    /// Keep the toolkit's subject and the session's the same: call once per pass before the panels.
    pub fn sync_subject(&self, ui: &mut Ui) {
        let o = self.sub.lead.clone().or_else(|| self.sub.iter().last().cloned());
        let a = match &o {
            // a keyframe is not its parameter: verbs of the row must not take what is meant for the key
            Some(o) => self.addr(o),
            None => String::new(),
        };
        if ui.subject() != a && !ui.subject().starts_with("ui:") || !a.is_empty() && ui.subject() != a {
            ui.set_subject(&a);
        }
    }
}
/// Name of a parameter or section from its address, for paths, hints and menus.
pub fn title_of(addr: &str, seq: Option<&Sequence>) -> String {
    if let Some(name) = addr.strip_prefix(crate::photo_desk::ROWS).and_then(crate::photo_desk::title) {
        return name.into();
    }
    let (head, param, comp) = split_param(addr);
    let Some(p) = param else { return addr.to_string() };
    // a curve is called as its tab is, and by what it is of
    if let Some(k) = p.strip_prefix("curves.") {
        return match crate::desk::curves::HUE.iter().find(|h| h.1 == k) {
            Some(h) => tr(h.2).text.into(),
            None => format!("{} {}", tr("desk.curve").text, k.to_uppercase()),
        };
    }
    let kind = head.split(':').next().unwrap_or("");
    let all: Vec<&'static ParamSchema> = match kind {
        "clip" => vec![schemas::clip_video(), schemas::clip_audio(), own::clip()],
        "title" => vec![schemas::title()],
        "generator" => seq.and_then(|s| s.clip(head[10..].parse().ok()?)).and_then(|c| schemas::generator(&c.generator)).into_iter().collect(),
        "node" => {
            let fx = || {
                let (c, n) = head[5..].split_once('/')?;
                Some(seq?.clip(c.parse().ok()?)?.grade.as_ref()?.node(n.parse().ok()?)?.schema())
            };
            fx().into_iter().chain([schemas::node(), own::node()]).collect()
        }
        "fx" => seq.and_then(|s| find_fx(s, head[3..].parse().ok()?)).and_then(|e| fx_schema(&e.kind)).into_iter().chain([own::fx()]).collect(),
        "transition" => {
            let t = || {
                let (c, e) = head[11..].split_once('.')?;
                let c = seq?.clip(c.parse().ok()?)?;
                schemas::transition(&if e == "tail" { c.tail.as_ref() } else { c.head.as_ref() }?.kind)
            };
            t().into_iter().chain([own::transition()]).collect()
        }
        "comp" => {
            // the kind is not known here: parameters of the same name have the same name for people in nearly all of them
            let of = |k: &String| pn_model::comp_kinds::kind(k).map(|k| k.schema).filter(|s| s.find(&p).is_some());
            pn_model::comp_kinds::all().iter().find_map(of).into_iter().chain([own::node()]).collect()
        }
        "window" => vec![schemas::window(), own::window()],
        "track" | "master" => vec![schemas::track_audio(), own::track(), schemas::title()],
        "media" => vec![own::media()],
        "project" => vec![own::project()],
        "timeline" => vec![own::timeline()],
        "marker" => vec![own::marker()],
        "bin" => vec![own::bin()],
        "job" => vec![schemas::job()],
        "still" => vec![own::still()],
        "app" => {
            if let Some(d) = crate::prefs::find(&p) {
                return d.name().into();
            }
            vec![]
        }
        _ => vec![],
    };
    let def = all.iter().find_map(|s| s.def(&p)).or_else(|| all.iter().find_map(|s| pn_model::params::axis_of(s, &p).map(|(i, c)| &pn_model::params::axis_schema(s, i, c).defs[0])));
    match (def, comp) {
        (Some(d), Some(c)) => {
            let names = look::looks(all.iter().find(|s| s.def(&p).is_some()).copied().unwrap_or(schemas::node()));
            let c = names.iter().find(|l| l.desc.id == d.id).and_then(|l| l.desc.comp_names.get(c).copied()).unwrap_or("");
            format!("{} {c}", param_name(d))
        }
        (Some(d), None) => param_name(d).into(),
        (None, _) => group_name(&p).into(),
    }
}

/// The clip and place of the effect of an object, if it is one.
fn effect_place(q: &Sequence, o: Option<&Obj>) -> Option<(Id, pn_render::automatic::At)> {
    use pn_render::automatic::At;
    match o? {
        Obj::Fx(_, f) => Some((q.tracks().flat_map(|t| t.clips.iter()).find(|c| c.fx.iter().any(|x| x.id == *f))?.id, At::Effect(*f))),
        Obj::Node(c, n) => Some((*c, At::Node(*n))),
        _ => None,
    }
}
/// A parameter of the object has a value or keys of its own.
fn place_is_set(q: &Sequence, o: Option<&Obj>, id: &str) -> bool {
    let set = |p: &ParamSet| !p.is_default(id);
    match o {
        Some(Obj::Fx(_, f)) => {
            q.tracks().flat_map(|t| t.clips.iter()).flat_map(|c| &c.fx).find(|x| x.id == *f).is_some_and(|x| set(&x.params))
        }
        Some(Obj::Node(c, n)) => q.clip(*c).and_then(|c| c.grade.as_ref()?.node(*n).map(|n| set(&n.params))).unwrap_or(false),
        _ => false,
    }
}
/// One object whose parameters are shown.
#[derive(Clone, Debug)]
struct Owner {
    obj: Option<Obj>,
    /// Address for commands; of a clip only made when somebody asks.
    addr: OnceCell<String>,
    /// The playhead is inside the time of the object.
    inside: bool,
    /// Where the object starts in its own time (pasted keyframes keep their distance to it).
    origin: Time,
}
impl Owner {
    fn addr(&self) -> &str {
        self.addr.get_or_init(|| if let Some(Obj::Clip(i)) = &self.obj { format!("clip:{i}") } else { String::new() })
    }
}
#[derive(Clone)]
struct Row {
    def: &'static ParamDef,
    desc: ParamDesc<'static>,
    /// Shown value of a kept one (G-52a).
    k: Factor,
    pick: bool,
    /// Shown values.
    v: [f32; 4],
    exact: Option<f64>,
    text: Option<Arc<str>>,
    mixed: bool,
    lo: f32,
    hi: f32,
    key: KeyState,
    prev: bool,
    next: bool,
    off: bool,
    auto: bool,
    /// Differs from what it would be if nothing was set.
    modified: bool,
    outside: usize,
    /// Text that counts as not modified.
    def_text: Option<Arc<str>>,
    reason: Option<&'static str>,
    /// What stands under the row: why an automatic value is what it is.
    note: Option<String>,
    /// Follows other parameters: the address of the one it copies, or the expression; and what is wrong with it.
    link: Option<(bool, Arc<str>)>,
    broken: Option<String>,
    addr: OnceCell<String>,
    why: OnceCell<String>,
}
/// Parameters of one or several objects of one kind, ready for `PropertyGrid` or single controls. Build it every frame, show it, then
/// `apply` what the user did.
#[derive(Clone)]
pub struct Params {
    schema: &'static ParamSchema,
    owners: Rc<Vec<Owner>>,
    table: Table,
    name: String,
    rows: Vec<Row>,
    acts: Vec<(usize, ParamAct)>,
    reason: Option<String>,
    enables: Vec<(&'static str, usize)>,
    ratio: bool,
    /// Some value changes with the playhead.
    moving: bool,
    /// Captions: what is not set is what lies under it, the style of their track and the look that all have.
    over: bool,
    /// Where an animated value is changed, in time of the timeline: where it is seen (a line double-clicked away from the playhead), else at the playhead.
    at: Option<Time>,
}
/// Which parameter switches a whole group on ("qual_on" for the qualifier).
pub fn is_group_switch(d: &ParamDef) -> bool {
    d.ty == ParamType::Bool && (d.id.ends_with("_on") || (d.id, d.group) == ("enabled", "transition") || matches!((d.id, d.group), ("shadow", "shadow") | ("box", "box") | ("line", "line") | ("d3", "d3")))
}
/// Evaluated value of one object.
struct Eval {
    v: [f32; 4],
    /// The number, where `v` holds too little of it (`pn_model::exact`).
    exact: Option<f64>,
    text: Option<Arc<str>>,
    off: bool,
    auto: bool,
    /// Keyframes: (animated, at the playhead, before, after).
    key: (bool, bool, bool, bool),
}
impl Eval {
    fn unset(d: &ParamDef) -> Eval {
        Eval { v: d.def, exact: None, text: None, off: false, auto: false, key: Default::default() }
    }
    fn of(p: &ParamValue, r: &ParamRef, i: usize, tol: Time) -> Eval {
        let d = &r.schema.defs[i];
        let off = r.set.is_off(d.id);
        let key = match p.keys.as_ref().filter(|k| !k.is_empty()) {
            Some(k) => {
                // sorted: look around the playhead only
                let n = k.partition_point(|k| k.t < r.t - tol);
                let m = k.partition_point(|k| k.t <= r.t + tol);
                (true, m > n, n > 0, m < k.len())
            }
            None => Default::default(),
        };
        let v = match off {
            true => p.at(r.t, d.ty.discrete()),
            false => r.set.get(r.schema, i, r.t),
        };
        Eval { v, exact: pn_model::exact::number(r.set, d), text: p.text.clone(), off, auto: false, key }
    }
}
/// The values of all objects of a row in one: what they share and how far they spread.
struct Fold {
    first: Eval,
    /// Objects that are counted in.
    seen: usize,
    mixed: bool,
    lo: f32,
    hi: f32,
    some: bool,
    all: bool,
    some_on: bool,
    all_on: bool,
    prev: bool,
    next: bool,
    off: bool,
    outside: usize,
}
impl Fold {
    fn new(first: Eval, inside: bool) -> Fold {
        let (v, k, off) = (first.v[0], first.key, first.off);
        Fold { first, seen: 1, mixed: false, lo: v, hi: v, some: k.0, all: k.0, some_on: k.1, all_on: k.1, prev: k.2, next: k.3, off, outside: (k.0 && !inside) as usize }
    }
    fn add(&mut self, d: &ParamDef, e: &Eval, inside: bool) {
        let n = d.ty.comps();
        self.seen += 1;
        self.mixed |= e.v[..n] != self.first.v[..n] || e.exact != self.first.exact || (d.ty == ParamType::Str && e.text != self.first.text);
        self.lo = self.lo.min(e.v[0]);
        self.hi = self.hi.max(e.v[0]);
        self.some |= e.key.0;
        self.all &= e.key.0;
        self.some_on |= e.key.1;
        self.all_on &= e.key.1;
        self.prev |= e.key.2;
        self.next |= e.key.3;
        self.off &= e.off;
        self.outside += (e.key.0 && !inside) as usize;
    }
}
/// Tables of large selections, kept while nothing they show changes.
#[derive(Default)]
pub struct Cache(Vec<Cached>);
struct Cached {
    p: ProjectRef,
    seq: Option<SequenceRef>,
    lang: Lang,
    t: Time,
    table: Table,
    objs: Vec<Obj>,
    params: Option<Params>,
}
impl Cache {
    /// More objects than this are worth comparing.
    const MANY: usize = 8;
    const KEPT: usize = 16;
    fn find(&mut self, s: &Session, objs: &[Obj], table: Table) -> Option<Option<Params>> {
        let same = |c: &Cached| {
            Arc::ptr_eq(&c.p, &s.f.p)
                && c.seq.as_ref().map(Arc::as_ptr) == s.f.seq.as_ref().map(Arc::as_ptr)
                && c.lang == pn_ui::i18n::lang()
                && c.table == table
                && (c.t == s.f.t || c.params.as_ref().is_none_or(|p| !p.moving))
                && c.objs == objs
        };
        let i = self.0.iter().position(same)?;
        let c = self.0.remove(i);
        let p = c.params.clone();
        self.0.push(c);
        Some(p)
    }
    fn keep(&mut self, s: &Session, objs: &[Obj], table: Table, params: &Option<Params>) {
        if self.0.len() >= Cache::KEPT {
            self.0.remove(0);
        }
        self.0.push(Cached { p: s.f.p.clone(), seq: s.f.seq.clone(), lang: pn_ui::i18n::lang(), t: s.f.t, table, objs: objs.to_vec(), params: params.clone() });
    }
}
/// Groups of parameters of pictures that show everything around, of both eyes, with depth.
const KINDS: [&str; 3] = ["sphere", "eyes", "cinematic"];
/// Whether all of the clips are such pictures (`pn_commands::applies` says why the others have none of it).
fn kinds_of_picture(s: &Session, objs: &[Obj]) -> [bool; 3] {
    let around = s.seq().is_some_and(|q| q.sphere);
    objs.iter().filter_map(|o| if let Obj::Clip(i) = o { s.clip_ref(*i) } else { None }).fold([true; 3], |k, c| {
        let m = s.f.p.media.get(&c.media).filter(|_| c.kind == ClipKind::Media);
        let nested = || s.f.p.seq(c.sequence).is_some_and(|q| q.sphere);
        let round = around || c.video.i(schemas::clip_video(), schemas::cv::SPHERE, c.key_origin) != 0 || m.map_or_else(nested, |m| m.around(c.stream) > 0.0);
        [k[0] && round, k[1] && m.is_some_and(|m| m.both_eyes(c.stream)), k[2] && m.is_some_and(|m| m.depth_track().is_some())]
    })
}
/// The object behind a target, found once: thousands of objects are asked for many properties.
enum Found<'a> {
    Clip(&'a ClipRef),
    Node(Option<&'a Node>),
    Transition(&'a Transition),
    /// Asked by name.
    Other,
}
impl<'a> Found<'a> {
    fn of(s: &'a Session, t: &Target) -> Found<'a> {
        match t {
            Target::Clip(i) => s.clip_ref(*i).map_or(Found::Other, Found::Clip),
            Target::Node(c, n) => match s.clip_ref(*c) {
                Some(c) => Found::Node(c.grade.as_ref().and_then(|g| if *n == 0 { g.nodes.first() } else { g.node(*n) })),
                None => Found::Other,
            },
            Target::Transition(c, head) => {
                let x = s.clip_ref(*c).and_then(|c| if *head { c.head.as_ref() } else { c.tail.as_ref() });
                x.map_or(Found::Other, Found::Transition)
            }
            _ => Found::Other,
        }
    }
}
impl Params {
    pub fn def_of(&self, row: usize) -> Option<&'static ParamDef> {
        self.rows.get(row).map(|r| r.def)
    }
    /// `objs`: (address for commands, values). All share the schema of the first. `keep` filters parameters.
    pub fn new(name: &str, objs: Vec<(String, ParamRef)>, frame: Time, keep: impl Fn(&ParamDef) -> bool) -> Option<Params> {
        let owners = objs.iter().map(|o| Owner { obj: None, addr: OnceCell::from(o.0.clone()), inside: true, origin: Time::ZERO }).collect();
        Params::build(name, owners, objs.into_iter().map(|o| o.1).collect(), Table::Main, frame, &keep)
    }
    fn build(name: &str, owners: Vec<Owner>, refs: Vec<ParamRef>, table: Table, frame: Time, keep: &dyn Fn(&ParamDef) -> bool) -> Option<Params> {
        let schema = refs.first()?.schema;
        let same: Vec<usize> = (0..refs.len()).filter(|i| std::ptr::eq(refs[*i].schema, schema)).collect();
        let tol = Time(frame.0 / 2);
        let owners: Vec<Owner> = same.iter().map(|i| owners[*i].clone()).collect();
        let head = &refs[same[0]];
        let first = |d: &ParamDef, i: usize| head.set.find(d.id).map_or_else(|| Eval::unset(d), |p| Eval::of(p, head, i, tol));
        let mut folds: Vec<Fold> = schema.defs.iter().enumerate().map(|(i, d)| Fold::new(first(d, i), owners[0].inside)).collect();
        if same.len() > 1 {
            // most objects have set little of what they could: only that is looked at
            let index: HashMap<&str, usize> = schema.defs.iter().enumerate().map(|(i, d)| (d.id, i)).collect();
            for (r, o) in same.iter().map(|i| &refs[*i]).zip(&owners).skip(1) {
                for p in r.set.iter() {
                    if let Some(&i) = index.get(&*p.id) {
                        folds[i].add(&schema.defs[i], &Eval::of(p, r, i, tol), o.inside);
                    }
                }
            }
            // all others have the default
            for (f, d) in folds.iter_mut().zip(schema.defs).filter(|(f, _)| f.seen < same.len()) {
                f.add(d, &Eval::unset(d), true);
            }
        }
        let moving = same.iter().any(|i| refs[*i].set.any_animated());
        Some(Params { moving, ..Params::rows(name, owners, schema, table, keep, folds) })
    }
    fn rows(name: &str, owners: Vec<Owner>, schema: &'static ParamSchema, table: Table, keep: &dyn Fn(&ParamDef) -> bool, folds: Vec<Fold>) -> Params {
        let looks = look::looks(schema);
        let mut rows = Vec::with_capacity(schema.defs.len());
        for (i, (d, fold)) in schema.defs.iter().zip(folds).enumerate().filter(|(_, (d, _))| d.group != pn_model::plugins::SECRET && keep(d)) {
            let l = look::look(&looks[i], schema, d);
            let Fold { first, mixed, lo, hi, some, all, some_on, all_on, prev, next, off, outside, .. } = fold;
            let n = d.ty.comps();
            let key = match (some, all, some_on, all_on) {
                (false, ..) => KeyState::None,
                (_, true, _, true) => KeyState::On,
                (_, true, false, _) => KeyState::Between,
                _ => KeyState::Mixed,
            };
            let mut desc = l.desc;
            let f = l.factor();
            let mut v = first.v.map(|x| f.show(x));
            let pick = l.pick != look::Pick::None;
            if l.pick == look::Pick::Named {
                let (c, at) = look::named(d, first.text.as_deref().unwrap_or(""));
                (desc.choices, desc.def, v) = (c, [d.def[0]; 4], [at as f32, 0.0, 0.0, 0.0]);
            } else if pick {
                let num = if d.ty == ParamType::Int { (first.v[0] as i64).to_string() } else { String::new() };
                let cur = if d.ty == ParamType::Int { num.as_str() } else { first.text.as_deref().unwrap_or("") };
                let (c, at) = look::list(l.pick, cur, "", None);
                desc.choices = c;
                v = [at as f32, 0.0, 0.0, 0.0];
                // the first entry is what is used when nothing was chosen
                desc.def = [0.0; 4];
            }
            // a text that nobody gave is what the plug-in says (the fields of an HTML graphic), and shown so
            let said = pn_model::plugins::text_default(d);
            let modified = match d.ty {
                ParamType::Str => first.text.as_deref().is_some_and(|t| !t.is_empty() && t != said),
                _ => first.v[..n] != d.def[..n],
            };
            let (text, def_text) = match first.text {
                t if said.is_empty() || pick => (t, None),
                Some(t) if !t.is_empty() => (Some(t), Some(said.into())),
                _ => (Some(said.into()), Some(said.into())),
            };
            rows.push(Row { def: d, desc, k: f, pick, v, exact: first.exact.map(|x| f.said.show(x) * f.k as f64), text, mixed, lo: f.show(lo), hi: f.show(hi), key, prev, next, off, auto: first.auto, modified, outside, def_text, reason: None, note: None, link: None, broken: None, addr: OnceCell::new(), why: OnceCell::new() });
        }
        let mut p = Params { schema, owners: Rc::new(owners), table, name: name.into(), rows, acts: vec![], reason: None, enables: vec![], ratio: true, moving: false, over: false, at: None };
        p.find_enables();
        p
    }
    fn find_enables(&mut self) {
        self.enables = self.rows.iter().enumerate().filter(|(_, r)| is_group_switch(r.def) && !r.def.group.is_empty()).map(|(i, r)| (r.def.group, i)).collect();
    }
    /// The table as it was, if nothing it shows has changed since, with the wanted parameters only.
    fn cached(s: &Session, objs: &[Obj], table: Table, keep: impl Fn(&ParamDef) -> bool, make: impl FnOnce() -> Option<Params>) -> Option<Params> {
        let old = s.params.borrow_mut().find(s, objs, table);
        let p = match old {
            Some(p) => p,
            None => {
                let p = make();
                s.params.borrow_mut().keep(s, objs, table, &p);
                p
            }
        };
        let mut p = p?;
        p.rows.retain(|r| keep(r.def));
        p.find_enables();
        Some(p)
    }
    /// Parameters of the given objects (video table of clips unless `audio`).
    pub fn of(s: &Session, objs: &[Obj], audio: bool, keep: impl Fn(&ParamDef) -> bool) -> Option<Params> {
        Params::table(s, objs, if audio { Table::Audio } else { Table::Main }, keep)
    }
    /// One table of the given objects.
    pub fn table(s: &Session, objs: &[Obj], table: Table, keep: impl Fn(&ParamDef) -> bool) -> Option<Params> {
        LookCtx::of(s).set();
        if table == Table::Own {
            return Params::own(s, objs, keep);
        }
        if objs.len() > Cache::MANY {
            return Params::cached(s, objs, table, keep, || Params::read(s, objs, table, |_| true));
        }
        Params::read(s, objs, table, keep)
    }
    fn read(s: &Session, objs: &[Obj], table: Table, keep: impl Fn(&ParamDef) -> bool) -> Option<Params> {
        // a render job is what its preset says where nothing was chosen
        let jobs: Vec<Option<RenderJob>> = objs.iter().map(|o| if let (Obj::Job(i), Table::Main) = (o, table) { pn_engine::job::job(&s.f.p, *i) } else { None }).collect();
        // captions are seen with what lies under their own values
        let under: Vec<Option<(ParamSet, ParamSet)>> = objs.iter().map(|o| s.under(o, table)).collect();
        let (mut owners, mut refs) = (vec![], vec![]);
        for ((o, j), u) in objs.iter().zip(&jobs).zip(&under) {
            let r = match (j, u) {
                (Some(j), _) => Some(ParamRef { schema: schemas::job(), set: &j.params, t: Time::ZERO }),
                (_, Some((_, seen))) => s.table_ref(o, table).map(|r| ParamRef { set: seen, ..r }),
                _ => s.table_ref(o, table),
            };
            if let Some(r) = r {
                owners.push(owner(s, o, table));
                refs.push(r);
            }
        }
        // (of photos: which of them, and the mask)
        let name = crate::photo_desk::of_step(s, objs).unwrap_or_else(|| {
            let name = objs.first().map(|o| s.name(o)).unwrap_or_default();
            if owners.len() > 1 { format!("{name} + {}", owners.len() - 1) } else { name }
        });
        let frame = s.rate().frame_dur();
        // (the number of a kept shape is shown where it has keys alone)
        let shaped: Vec<&'static str> = [pn_model::shapes::CURVES, pn_model::shapes::POINTS].into_iter().filter(|i| refs.iter().any(|r| r.set.animated(i))).collect();
        let kinds = if table == Table::Main { kinds_of_picture(s, objs) } else { [true; 3] };
        // a recording of a sound field is turned, any other sound is put into one
        let fields = objs.iter().filter(|_| table == Table::Audio).filter_map(|o| s.clip_of(o)).fold([true; 2], |[a, b], c| {
            let f = pn_audio::recorded_field(&s.f.p, c);
            [a && f, b && !f]
        });
        let keep = |d: &ParamDef| {
            (d.group != "shapes" || shaped.contains(&d.id)) && KINDS.iter().zip(kinds).all(|(g, there)| there || d.group != *g) && (d.group != "field" || table != Table::Audio || fields[!matches!(d.id, "field_yaw" | "field_pitch" | "field_roll") as usize]) && keep(d)
        };
        let mut p = Params::build(&name, owners, refs, table, frame, &keep)?;
        if let Some(j) = jobs.iter().flatten().next() {
            let of_job = Automatic::of(s, j);
            for r in &mut p.rows {
                let d = pn_engine::job::preset_value(j, r.def.id);
                if r.def.ty == ParamType::Str {
                    r.modified = r.text.as_deref().unwrap_or("") != d.text(r.def.id);
                } else {
                    r.desc.def = d.value(schemas::job(), r.def.id, Time::ZERO).map(|x| r.k.show(x));
                    r.modified = r.v[..r.def.ty.comps()] != r.desc.def[..r.def.ty.comps()];
                }
                of_job.show(r, &d, s);
            }
        }
        if let Some((u, _)) = under.iter().flatten().next() {
            let own: Vec<&ParamSet> = objs.iter().filter_map(|o| s.table_ref(o, table)).map(|r| r.set).collect();
            p.lies_over(u, &own)
        }
        if table == Table::Content {
            p.title_place(s);
            p.title_part(s);
        }
        p.links(s, objs, table);
        p.levels(s);
        p.finish(s);
        p.pictures(s);
        Some(p)
    }
    /// Values that are not set are those of `under`: that is what they go back to, and only what they have of their own is a change.
    fn lies_over(&mut self, under: &ParamSet, own: &[&ParamSet]) {
        self.over = true;
        let track = matches!(self.owners.first(), Some(Owner { obj: Some(Obj::Track(_)), .. }));
        for r in &mut self.rows {
            let id = r.def.id;
            r.modified = own.iter().any(|p| !p.is_default(id));
            // (all captions of a track at once have no moment)
            r.desc.animatable &= !track;
            match r.def.ty {
                ParamType::Str if r.pick => r.desc.def = [r.desc.choices.iter().position(|c| c.key == under.text(id)).unwrap_or(0) as f32; 4],
                ParamType::Str => r.def_text = Some(under.text(id).into()),
                _ => r.desc.def = under.value(self.schema, id, Time::ZERO).map(|x| r.k.show(x)),
            }
        }
    }
    /// A value nobody set that the application finds for the clip: the one in use, and what it was found from (G-89). Several objects show it when
    /// they agree. A value that was set is a value, also when it equals what would be found.
    fn levels(&mut self, s: &Session) {
        let Some(q) = s.seq() else { return };
        // how a picture is scaled where its clip does not say it: as the timeline does
        if let Some(i) = self.rows.iter().position(|r| r.def.id == "fit" && r.def.auto && !r.off) {
            let ids: std::collections::HashSet<Id> = self.owners.iter().filter_map(|o| if let Some(Obj::Clip(c)) = &o.obj { Some(*c) } else { None }).collect();
            // (many: once through the timeline, not once for each)
            let said = |c: &Clip| c.video.find("fit").is_some();
            let set: Vec<bool> = match ids.len() {
                0..=8 => ids.iter().filter_map(|c| q.clip(*c)).map(|c| said(c)).collect(),
                _ => q.video.iter().flat_map(|t| &t.clips).filter(|c| ids.contains(&c.id)).map(|c| said(c)).collect(),
            };
            let (r, usual) = (&mut self.rows[i], q.scaling as f32);
            r.desc.def[0] = usual;
            r.modified = set.contains(&true);
            if !set.contains(&true) {
                r.auto = true;
                (r.v[0], r.lo, r.hi) = (usual, usual, usual)
            } else if set.contains(&false) {
                r.mixed = true
            }
        }
        for r in self.rows.iter_mut().filter(|r| r.def.auto && !r.off) {
            let mut found: Vec<pn_render::automatic::Automatic> = vec![];
            let mut set = 0;
            for o in self.owners.iter() {
                let Some((clip, at)) = effect_place(q, o.obj.as_ref()) else { break };
                let Some(a) = pn_render::automatic::automatic(&s.f.p, q, clip, at, r.def, s.f.t) else { break };
                found.push(a);
                set += place_is_set(q, o.obj.as_ref(), r.def.id) as usize
            }
            if found.len() != self.owners.len() || found.is_empty() {
                continue;
            }
            let a = found[0];
            let same = found.iter().all(|b| (a.value - b.value).abs() < 1e-3 * a.value.max(1e-3));
            // reset goes back to what is found
            r.desc.def[0] = r.k.show(a.value);
            r.modified = set > 0;
            if set == 0 {
                r.auto = true;
                r.mixed |= !same;
                (r.v[0], r.lo, r.hi) = (r.k.show(a.value), r.k.show(a.value), r.k.show(a.value));
                r.note = (same && a.measured).then(|| trf(if a.stale { "param.of_light_before" } else { "param.of_light" }, &[("n", &pn_ui::num!("{:.2}", a.value / pn_model::found_light::SHARE))])).or_else(|| (same && a.headroom > 1.0).then(|| {
                    let one = |x: f32| pn_ui::prelude::NumFmt { decimals: 1, unit: "", signed: false }.full(x);
                    trf("param.of_headroom", &[("n", &one(a.headroom)), ("d", &pn_ui::num!("{:.2}", r.def.def[0]))])
                }))
            } else if set < self.owners.len() {
                r.mixed = true
            }
        }
    }
    /// What can drive an image wipe, or be a room, is what the project has.
    fn pictures(&mut self, s: &Session) {
        let schema = self.schema;
        for r in self.rows.iter_mut().filter(|r| r.pick && r.def.ty == ParamType::Str) {
            let p = look::pick_at(schema, r.def.id);
            if !matches!(p, look::Pick::Pictures | look::Pick::Responses) {
                continue;
            }
            let (c, at) = look::list(p, r.text.as_deref().unwrap_or(""), "", Some(s));
            r.desc.choices = c;
            r.v = [at as f32, 0.0, 0.0, 0.0];
        }
    }
    /// Of a part of a title: an animation that is in another part.
    fn title_part(&mut self, s: &Session) {
        let [Owner { obj: Some(Obj::Clip(i)), .. }] = &self.owners[..] else { return };
        let Some(c) = s.seq().and_then(|q| q.clip(*i)).filter(|c| c.kind == pn_model::ClipKind::Title) else { return };
        let (life, set) = (c.life, |id: &str| c.gen_params.float(pn_model::schemas::title(), id, c.key_origin) > 0.5);
        for (id, gone, key) in [("anim_in", life.before.0 > 0, "param.before_cut"), ("anim_out", life.after.0 > 0, "param.after_cut")] {
            if gone && set(id) {
                if let Some(r) = self.rows.iter_mut().find(|r| r.def.id == id) {
                    r.note = Some(tr(key).text.into())
                }
            }
        }
    }
    /// A title nobody placed stands in the safe area and clear of subtitles (C-46b): the place it has, and why.
    fn title_place(&mut self, s: &Session) {
        let [Owner { obj: Some(Obj::Clip(i)), .. }] = &self.owners[..] else { return };
        let Some(r) = self.rows.iter_mut().find(|r| r.def.id == "position" && r.key == KeyState::None && !r.off) else { return };
        let Some((q, c)) = s.seq().and_then(|q| Some((q, q.clip(*i)?))).filter(|x| x.1.kind == pn_model::ClipKind::Title) else { return };
        let m = crate::viewer::controls::measured(q, c, s.f.t).moved;
        let by = [r.k.show(m.x / q.width.max(1) as f32), r.k.show(m.y / q.height.max(1) as f32)];
        if by.iter().all(|x| x.abs() < 0.05) {
            return;
        }
        for (v, d) in r.v.iter_mut().zip(by) {
            *v += d;
        }
        r.auto = true;
        let subs = by[1] < 0.0 && q.subs.iter().filter(|t| !t.muted).any(|t| t.clips.iter().any(|x| x.enabled && x.start < c.end() && x.end() > c.start));
        let f = pn_ui::prelude::NumFmt { decimals: 1, unit: "%", signed: false };
        let side = |x: f32, less: &'static str, more: &'static str| (x.abs() >= 0.05).then(|| trf(if x < 0.0 { less } else { more }, &[("n", &f.full(x.abs()))]));
        let amount: Vec<String> = [side(by[0], "param.to_left", "param.to_right"), side(by[1], "param.to_top", "param.to_bottom")].into_iter().flatten().collect();
        let why = tr(if subs { "param.clear_of_subtitles" } else { "param.in_safe_area" }).text;
        r.note = Some(format!("{} · {why} · {}", tr("ui.auto").text, amount.join(" ")));
    }
    /// What follows other parameters: its value now, and what makes it.
    fn links(&mut self, s: &Session, objs: &[Obj], table: Table) {
        let (Some(o), Some(q)) = (objs.first(), s.seq()) else { return };
        let Some(r) = s.table_ref(o, table).filter(|r| r.set.has_links()) else { return };
        let Some(owner) = link_owner(o, table) else { return };
        let user = if let Obj::CompNode(c, _) = o { s.comp_clip(*c).map(|k| (k, *c)) } else { None };
        let eval = match &user {
            Some((k, c)) => {
                links::Eval::of_comp(&s.f.p, q, links::User::new(&s.f.p, k, comp_fx(k, *c), *c, s.f.t))
            }
            None => links::Eval::new(&s.f.p, q),
        };
        for x in &mut self.rows {
            let Some(e) = r.set.link(x.def.id) else { continue };
            let plain = e.refs().len() == 1 && e.text.starts_with('@') && !e.text.contains([' ', '+', '-', '*', '(']);
            x.link = Some((plain, if plain { e.text[1..].into() } else { e.text.clone() }));
            let made = eval.value(owner, x.def.id, s.f.t);
            // (what cannot be made is said, and the own value is there)
            if let Some(why) = e.error().map(String::from).or(eval.problems().into_iter().next()) {
                // (said of the parameter itself, where it is)
                let why = why.split_once(": link: ").map_or(&*why, |x| x.1).split("; its ").next().unwrap_or("").to_string();
                let why = crate::said::told(&why);
                x.broken = Some(trf("param.broken", &[("why", &why)]))
            }
            match made {
                Ok(expr::Val::Num(v, n)) => {
                    let m = x.def.ty.comps();
                    x.v = std::array::from_fn(|c| if c < m { x.k.show(v[if n == 1 { 0 } else { c }] as f32) } else { x.v[c] });
                    (x.lo, x.hi, x.modified) = (x.v[0], x.v[0], true)
                }
                Ok(expr::Val::Text(t)) => (x.text, x.modified) = (Some(t.as_str().into()), true),
                Err(why) => x.broken = Some(trf("param.broken", &[("why", &why)])),
            }
        }
        self.moving = true
    }
    /// Why its expression makes nothing.
    pub fn broken(&self, i: usize) -> Option<&str> {
        self.rows[i].broken.as_deref()
    }
    /// What stands under a row.
    pub fn note(&self, i: usize) -> Option<&str> {
        self.rows[i].broken.as_deref().or(self.rows[i].note.as_deref())
    }
    /// The shown value of this row is a place the application found: whoever touches it takes over all of it.
    fn placed(&self, i: usize) -> bool {
        self.rows[i].note.is_some() && self.rows[i].auto
    }
    /// Own properties of the given objects: name, label, speed, settings.
    pub fn own(s: &Session, objs: &[Obj], keep: impl Fn(&ParamDef) -> bool) -> Option<Params> {
        LookCtx::of(s).set();
        if objs.len() > Cache::MANY {
            return Params::cached(s, objs, Table::Own, keep, || Params::read_own(s, objs, |_| true));
        }
        Params::read_own(s, objs, keep)
    }
    fn read_own(s: &Session, objs: &[Obj], keep: impl Fn(&ParamDef) -> bool) -> Option<Params> {
        let t: Vec<(Obj, Target)> = objs.iter().filter_map(|o| Some((o.clone(), target_of(o)?))).collect();
        let schema = own::table(&t.first()?.1)?;
        let t: Vec<(Obj, Target)> = t.into_iter().filter(|x| own::table(&x.1).is_some_and(|s| std::ptr::eq(s, schema))).collect();
        let seq = s.seq().map(|s| &**s);
        // looked up once, not for every property of every object
        let found: Vec<Found> = t.iter().map(|x| Found::of(s, &x.1)).collect();
        let get = |n: usize, id: &str| match &found[n] {
            Found::Clip(c) => own::clip_value(&s.f.p, c, id),
            Found::Node(node) => own::node_value(*node, id),
            Found::Transition(x) => own::transition_value(x, id),
            Found::Other => own::get(&s.f.p, seq, &t[n].1, id),
        };
        let index = |d: &ParamDef| schema.find(d.id).unwrap_or(0);
        let eval = |n: usize, d: &ParamDef, val: Value| -> Eval {
            let mut e = Eval::unset(d);
            if d.ty == ParamType::Str {
                let x = val.as_str().unwrap_or("");
                e.text = Some(if x.is_empty() { own::default_of(&s.f.p, &t[n].1, d).as_str().unwrap_or("").into() } else { x.into() });
            } else {
                e.v = pn_model::params::parse_value(d, &val).unwrap_or_else(|_| look::beyond(d, &val));
            }
            e
        };
        // only what every object has
        let mut there = vec![true; schema.defs.len()];
        let folds = schema.defs.iter().enumerate().map(|(i, d)| {
            let Some(val) = get(0, d.id) else {
                there[i] = false;
                return Fold::new(Eval::unset(d), true);
            };
            // an empty text means the default, which is the same for all clips
            let alike = matches!(found[0], Found::Clip(_) | Found::Node(_));
            let mut f = Fold::new(eval(0, d, val.clone()), true);
            let mut last = val;
            for n in 1..t.len() {
                let same = match (&found[n - 1], &found[n]) {
                    (Found::Clip(x), Found::Clip(y)) => own::clip_same(x, y, d.id),
                    (Found::Node(x), Found::Node(y)) => own::node_same(*x, *y, d.id),
                    _ => false,
                };
                if same {
                    continue;
                }
                let Some(val) = get(n, d.id) else {
                    there[i] = false;
                    break;
                };
                // two different texts say all there is to say, and the same value again says nothing
                if f.mixed && d.ty == ParamType::Str || alike && val == last {
                    continue;
                }
                f.add(d, &eval(n, d, val.clone()), true);
                last = val;
            }
            f
        });
        let folds: Vec<Fold> = folds.collect();
        let name = s.name(&t[0].0);
        let name = if t.len() > 1 { format!("{name} + {}", t.len() - 1) } else { name };
        let owners = t.iter().map(|x| owner(s, &x.0, Table::Own)).collect();
        let mut p = Params::rows(&name, owners, schema, Table::Own, &|d| there[index(d)] && keep(d), folds);
        // a fade is no longer than what the other one leaves of the shortest of the clips
        for r in p.rows.iter_mut().filter(|r| matches!(r.def.id, "fade_in" | "fade_out")) {
            let room = |c: &pn_model::Clip| c.dur - if r.def.id == "fade_in" { c.fade_out } else { c.fade_in };
            let len = found.iter().filter_map(|f| if let Found::Clip(c) = f { Some(room(c)) } else { None }).min();
            let frames = len.map_or(f32::MAX, |d| (d.secs() as f32 * s.rate().fps() as f32 + 1e-3).floor());
            r.desc = r.desc.hard(0.0, frames.min(r.desc.max));
            // of a fade that a cut fell into: how long all of it is
            if let [Found::Clip(c)] = &found[..] {
                let (part, all) = if r.def.id == "fade_in" { (c.fade_in_part, c.fade_in_run().1) } else { (c.fade_out_part, c.fade_out_run().1) };
                r.note = (part != Default::default()).then(|| trf("param.part_of", &[("t", &r.desc.fmt().full(r.k.show(all.secs() as f32)))]));
            }
        }
        for r in &mut p.rows {
            let def = own::default_of(&s.f.p, &t[0].1, r.def);
            r.modified = get(0, r.def.id).is_some_and(|v| v != def);
            match r.def.ty {
                // kinds: plug-ins are in the list, and what it is when it is no kind of Pounce's
                ParamType::Choice if matches!(r.def.id, "type" | "generator") => {
                    let cur = get(0, r.def.id).and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
                    let name = || match (&t[0].0, &found[0]) {
                        (o @ Obj::Transition(..), _) => s.name(o),
                        _ => pn_model::schemas::generator(&cur).map_or_else(|| cur.clone(), |x| pn_ui::i18n::pick(x.en, x.zh).to_string()),
                    };
                    if let Some((c, at)) = look::kinds(r.def, &cur, name) {
                        (r.desc.choices, r.pick) = (c, true);
                        if let Some(at) = at.filter(|_| !r.mixed) {
                            r.v = [at as f32, 0.0, 0.0, 0.0]
                        }
                    }
                    if let Ok(x) = pn_model::params::parse_value(r.def, &def) {
                        r.desc.def = x;
                    }
                    // (a generator is what it is, also one that no list of Pounce's has: its kind is no change, G-31)
                    if r.def.id == "generator" && !r.mixed {
                        r.desc.def = r.v;
                    }
                }
                ParamType::Str if !r.pick => {
                    // a name is what it is; other texts have a default
                    let own = matches!(r.def.id, "name" | "path");
                    // (what nobody named yet has a name in the language that is shown; left as it is, nothing is written)
                    if r.def.id == "name" && !r.mixed {
                        match (&t[0].0, &found[0]) {
                            (_, Found::Clip(c)) => r.text = Some(crate::objects::clip_name(c).into()),
                            (o @ Obj::Project, _) => r.text = Some(s.name(o).into()),
                            _ => {}
                        }
                    }
                    r.def_text = if own { r.text.clone() } else { def.as_str().map(Into::into) };
                    r.modified &= !own;
                }
                ParamType::Str => {
                    // the list position of the default is the neutral one
                    let auto = match (&t[0].1, r.def.id) {
                        (Target::Media(m), "color_space") => s.f.p.media.get(m).map(|m| if m.info.color_space.is_empty() { "rec709" } else { &m.info.color_space }).unwrap_or(""),
                        _ => "",
                    };
                    let auto = pn_color::input_space(auto).map_or("", crate::said::space);
                    let pick = look::looks(schema)[schema.find(r.def.id).unwrap_or(0)].pick;
                    let cur = r.text.as_deref().unwrap_or("").to_string();
                    let (c, at) = look::list(pick, &cur, auto, Some(s));
                    r.desc.choices = c;
                    r.v = [at as f32, 0.0, 0.0, 0.0];
                    let d = def.as_str().unwrap_or("").to_string();
                    r.desc.def = [c.iter().position(|x| x.key == d).map_or(0.0, |i| i as f32); 4];
                    r.auto = r.def.id == "color_space" && cur.is_empty();
                }
                _ => {
                    if let Ok(x) = pn_model::params::parse_value(r.def, &def) {
                        r.desc.def = x.map(|x| r.k.show(x));
                    }
                }
            }
        }
        p.finish(s);
        Some(p)
    }
    /// What depends on the session: locked tracks, the list of tracks.
    fn finish(&mut self, s: &Session) {
        let schema = self.schema;
        for r in self.rows.iter_mut().filter(|r| r.pick && matches!(look::pick_at(schema, r.def.id), look::Pick::Tracks | look::Pick::Keys)) {
            let (c, at) = look::list(look::pick_at(schema, r.def.id), r.text.as_deref().unwrap_or(""), "", Some(s));
            r.desc.choices = c;
            r.v = [at as f32, 0.0, 0.0, 0.0];
        }
        let job = self.owners.iter().find_map(|o| if let Some(Obj::Job(id)) = o.obj.as_ref() { s.job(*id) } else { None });
        for r in self.rows.iter_mut().filter(|r| r.pick && matches!(look::pick_at(schema, r.def.id), look::Pick::SoundOf | look::Pick::BurnOf | look::Pick::MatteOf)) {
            let of = job.map(|j| j.sequence).filter(|i| *i != 0).or(s.seq().map(|q| q.id)).unwrap_or(0);
            let (c, at) = look::list(look::pick_at(schema, r.def.id), r.text.as_deref().unwrap_or(""), &of.to_string(), Some(s));
            r.desc.choices = c;
            r.v = [at as f32, 0.0, 0.0, 0.0];
        }
        let seq = s.seq();
        let lock = self.owners.iter().filter_map(|o| s.clip_of(o.obj.as_ref()?)).find_map(|c| s.track_of(c.id).filter(|f| f.0.locked).map(|f| f.0.id));
        if let (Some(t), Some(q)) = (lock, seq) {
            self.reason = Some(trf("param.locked", &[("t", &q.track_label(t))]));
        }
        // a parallel mixer makes the mean of its inputs: none of them lies over another
        let parallel = |o: &Owner| matches!(&o.obj, Some(Obj::Node(k, n)) if s.node(*k, *n).is_some_and(|x| x.kind == NodeType::Parallel));
        if self.owners.iter().any(parallel) {
            self.without_effect(&["blend"], tr("nodes.no_blend").text);
        }
        let shape = |o: &Owner| matches!(&o.obj, Some(Obj::Window(k, n, w)) if s.node(*k, *n).and_then(|x| x.windows.iter().find(|x| x.id == *w)).is_some_and(|x| x.kind != pn_model::WindowType::Matte));
        if self.schema.id == "window" && self.owners.iter().any(shape) {
            self.without_effect(&["matte_clean", "matte_grow", "matte_inout", "matte_clip"], tr("desk.of_outlines").text);
        }
        let layer = |o: &Owner| matches!(&o.obj, Some(Obj::Node(k, n)) if s.node(*k, *n).is_some_and(|x| x.kind == NodeType::Layer));
        if self.owners.iter().any(layer) {
            self.without_effect(&["join"], tr("nodes.no_join").text);
        }
        let placed = |o: &Owner| o.obj.as_ref().and_then(|o| s.clip_of(o)).is_some_and(|c| pn_audio::put_into_field(&s.f.p, c));
        if self.schema.id == "clip_audio" && self.owners.iter().any(placed) {
            self.without_effect(&["pan"], tr("param.field_pan").text);
        }
        // (what listens to another track has to be there behind that one)
        let on_strip = |o: &Owner| match (&o.obj, seq) {
            (Some(Obj::Fx(_, id)), Some(q)) => q.audio.iter().map(|t| &t.afx).chain(q.buses.iter().map(|b| &b.afx)).flatten().any(|e| e.id == *id),
            _ => true,
        };
        if pn_model::plugins::hosted(self.schema.id) && !self.owners.iter().all(on_strip) {
            self.without_effect(&[pn_model::duck::FX_KEY], tr("param.fx_key").text);
        }
        let keyless = |o: &Owner| matches!(&o.obj, Some(Obj::Node(k, n)) if s.node(*k, *n).is_some_and(|x| x.kind == NodeType::Corrector && x.key_in == 0));
        if self.owners.iter().any(keyless) {
            self.without_effect(&["key_combine"], tr("nodes.no_key_in").text);
        }
    }
    /// Why some parameters have no effect now.
    pub fn without_effect(&mut self, ids: &[&str], why: &'static str) {
        for r in self.rows.iter_mut().filter(|r| ids.contains(&r.def.id)) {
            r.reason = Some(why);
        }
    }
    /// Why nothing can be edited (locked track, offline).
    pub fn locked(mut self, reason: Option<String>) -> Params {
        self.reason = reason.or(self.reason);
        self
    }
    pub fn schema(&self) -> &'static ParamSchema {
        self.schema
    }
    /// Number of objects.
    pub fn objects(&self) -> usize {
        self.owners.len()
    }
    /// Shown value of a stored one (G-52a).
    pub fn factor(&self, i: usize) -> Factor {
        self.rows[i].k
    }
    /// Parameters can be taken out of the result with `D` (G-47); names and settings cannot.
    pub fn can_disable(&self) -> bool {
        self.table != Table::Own && self.schema.category != "render" && !(self.over && self.table == Table::Main)
    }
    /// Address of one of the objects.
    pub fn address(&self, i: usize) -> &str {
        self.owners.get(i).map_or("", Owner::addr)
    }
    pub fn index(&self, id: &str) -> Option<usize> {
        self.rows.iter().position(|r| r.def.id == id)
    }
    /// A value as commands speak it (`pn_model::spoken`) in the words of the interface.
    pub fn text_value(&self, i: usize, v: &Value) -> String {
        let r = &self.rows[i];
        let key = match (r.pick, v) {
            (true, Value::String(s)) => Some(s.clone()),
            (true, Value::Number(n)) => Some(n.to_string()),
            _ => None,
        };
        if let Some(k) = key {
            return r.desc.choices.iter().find(|c| c.key == k).map_or(k, |c| c.text.to_string());
        }
        match (r.def.ty, v) {
            (ParamType::Str, v) => v.as_str().unwrap_or("").to_string(),
            (_, Value::Null) => String::new(),
            _ => match pn_model::params::parse_value(r.def, v) {
                Ok(x) => r.desc.text_of(&ParamVal::new(x.map(|x| x * r.k.k))),
                Err(_) => v.to_string(),
            },
        }
    }
    pub fn def(&self, i: usize) -> &'static ParamDef {
        self.rows[i].def
    }
    /// Value as the model stores it.
    pub fn v(&self, id: &str) -> [f32; 4] {
        self.index(id).map(|i| self.stored(i)).unwrap_or_default()
    }
    fn stored(&self, i: usize) -> [f32; 4] {
        let r = &self.rows[i];
        r.v.map(|x| r.k.kept(x))
    }
    /// Text of a text parameter ("" = nothing).
    pub fn text(&self, id: &str) -> &str {
        self.index(id).and_then(|i| self.rows[i].text.as_deref()).unwrap_or("")
    }
    pub fn mixed(&self, id: &str) -> bool {
        self.index(id).is_some_and(|i| self.rows[i].mixed)
    }
    /// Something in this group (or in all of them) is set.
    pub fn modified(&self, group: Option<&str>) -> bool {
        self.rows.iter().any(|r| group.is_none_or(|g| r.def.group == g) && !is_group_switch(r.def) && r.touched())
    }
    pub fn is_modified(&self, i: usize) -> bool {
        self.rows[i].touched()
    }
    /// Every parameter of the group that is set is disabled.
    pub fn group_off(&self, group: &str) -> bool {
        let mut set = self.rows.iter().filter(|r| r.def.group == group && r.touched()).peekable();
        set.peek().is_some() && set.all(|r| r.off)
    }
    /// Groups in schema order.
    pub fn groups(&self) -> Vec<&'static str> {
        let mut v: Vec<&'static str> = vec![];
        for r in &self.rows {
            if v.last() != Some(&r.def.group) && !v.contains(&r.def.group) {
                v.push(r.def.group);
            }
        }
        v
    }
    /// Rows of a group.
    pub fn of_group(&self, g: &str) -> Vec<usize> {
        (0..self.rows.len()).filter(|i| self.rows[*i].def.group == g).collect()
    }
    pub fn desc_of(&self, id: &str) -> Option<ParamDesc<'_>> {
        self.index(id).map(|i| self.desc(i))
    }
    pub fn val_of(&self, id: &str) -> Option<ParamVal<'_>> {
        self.index(id).map(|i| self.value(i))
    }
    /// The chain of Why in one line, for the tooltip of the modified dot (G-48).
    pub fn why_text(&self, i: usize, s: &Session) -> &str {
        self.rows[i].why.get_or_init(|| crate::inspector::why::line(s, self.addr(i)))
    }
    /// The addresses of all that it is of, the one that is looked at first.
    pub(crate) fn addresses(&self) -> Vec<String> {
        self.owners.iter().map(|o| o.addr().to_string()).collect()
    }
    /// Why a row cannot be changed now, as its slider says it.
    pub(crate) fn reason_of(&self, i: usize) -> Option<&str> {
        self.value(i).reason
    }
    /// What a step that changes a row is called.
    pub(crate) fn step_of(&self, i: usize) -> String {
        format!("{} · {}", param_name(self.rows[i].def), self.name)
    }
    /// A row as a control of a device moves it (`knob`): along the way of its slider, in the numbers that commands take.
    pub(crate) fn spot(&self, i: usize, comp: Option<usize>) -> Spot {
        let r = &self.rows[i];
        let entry = |(at, c): (usize, &Choice)| match (r.pick, r.def.ty) {
            (true, ParamType::Int) => json!(c.key.parse::<i64>().unwrap_or(0)),
            (true, _) => json!(c.key),
            _ => value_json(r.def, &[at as f32, 0.0, 0.0, 0.0]),
        };
        let kind = match r.desc.kind {
            ParamKind::Bool => Moved::Switch,
            ParamKind::Choice => Moved::List(r.desc.choices.iter().enumerate().map(entry).collect()),
            ParamKind::Int => Moved::Whole,
            _ => Moved::Number,
        };
        let n = |x: f32| r.k.spoken(x) as f64;
        let all = if matches!(kind, Moved::Switch | Moved::List(_)) { r.v.map(f64::from) } else { r.v.map(n) };
        Spot { kind, value: all[comp.unwrap_or(0).min(3)], all, comps: r.def.ty.comps(), lo: n(r.desc.smin), hi: n(r.desc.smax), min: n(r.desc.min), max: n(r.desc.max), unit: r.def.unit, id: r.def.id.into(), called: param_name(r.def).into(), whole: self.placed(i), ..Default::default() }.ended()
    }
    pub fn addr(&self, i: usize) -> &str {
        let r = &self.rows[i];
        r.addr.get_or_init(|| format!("{}.{}", self.owners[0].addr(), r.def.id))
    }
    /// One parameter drawn by a special editor (wheel, curve, fader): report what the user did, in shown values.
    pub fn edit(&mut self, id: &str, v: [f32; 4], phase: EditPhase) {
        if let Some(i) = self.index(id) {
            self.acts.push((i, ParamAct::Set { v, comps: 15, delta: None, phase }));
        }
    }
    /// The same with a value as the model keeps it.
    pub fn edit_stored(&mut self, id: &str, v: [f32; 4], phase: EditPhase) {
        if let Some(i) = self.index(id) {
            let k = self.rows[i].k;
            self.edit(id, v.map(|x| k.show(x)), phase)
        }
    }
    pub fn push(&mut self, id: &str, act: ParamAct) {
        if let Some(i) = self.index(id) {
            self.acts.push((i, act));
        }
    }
    /// Reset every parameter of a group.
    pub fn reset_group(&mut self, g: &str) {
        for i in self.of_group(g) {
            if self.rows[i].touched() && !is_group_switch(self.rows[i].def) {
                self.acts.push((i, ParamAct::Reset));
            }
        }
    }
    /// Take every set parameter of a group out of the result, or back.
    pub fn enable_group(&mut self, g: &str, on: bool) {
        for i in self.of_group(g) {
            if self.rows[i].touched() {
                self.acts.push((i, ParamAct::Enable(on)));
            }
        }
    }
    /// Something is to be done when they are applied.
    pub fn acting(&self) -> bool {
        !self.acts.is_empty()
    }
    /// Read what the toolkit keeps for the interface only (linked zoom).
    pub fn with_ui(&mut self, ui: &Ui) {
        self.ratio = ui.persist.bool("param/ratio").unwrap_or(true);
    }
    /// Turn what the user did into commands.
    pub fn apply(mut self, ui: &mut Ui, s: &mut Session) {
        self.flush(ui, s);
    }
    pub fn flush(&mut self, ui: &mut Ui, s: &mut Session) {
        renew_preview(ui, s);
        let acts = std::mem::take(&mut self.acts);
        // several parameters at once are one step
        let many = acts.len() > 1 && acts.iter().all(|(_, a)| matches!(a, ParamAct::Reset | ParamAct::Enable(_)));
        if many {
            let ops: Vec<Value> = acts.iter().map(|(i, a)| json!({"tool": "param_set", "args": self.set_args(*i, if let ParamAct::Enable(on) = a { json!({"enabled": on}) } else { self.reset_value(*i) })})).collect();
            let cmd = if matches!(acts[0].1, ParamAct::Reset) { "object.reset" } else { "object.enable" };
            let group = group_name(self.rows[acts[0].0].def.group);
            let label = format!("{} · {group} · {}", ui.cmds.label(cmd), self.name);
            s.run(ui, "batch", json!({"ops": ops, "label": label}));
            return;
        }
        for (i, a) in acts {
            self.act_on(ui, s, i, a);
        }
    }
    fn act_on(&self, ui: &mut Ui, s: &mut Session, i: usize, act: ParamAct) {
        let r = &self.rows[i];
        let d = r.def;
        let label = format!("{} · {}", param_name(d), self.name);
        let verb = |ui: &Ui, id: &str| format!("{} · {label}", ui.cmds.label(id));
        match act {
            ParamAct::Set { v, comps, delta, phase } => {
                let comps = if self.placed(i) { 0xf } else { comps };
                if r.desc.kind == ParamKind::Choice {
                    return self.choose(ui, s, i, v[0], phase, &label);
                }
                let n = d.ty.comps();
                let val = match delta {
                    Some(step) => {
                        // an amount for every object, counted from the beginning of the gesture
                        let st = ui.state::<[f32; 4]>(WidgetId::new(("param.start", self.addr(i))));
                        if phase == EditPhase::Begin {
                            *st = r.v;
                        }
                        let from = *st;
                        let total: Vec<Value> = (0..n)
                            .map(|c| match (comps & (1 << c) != 0, phase) {
                                (false, _) => json!(0),
                                (_, EditPhase::Once) => num(r.k.spoken(step[c])),
                                _ => num(r.k.spoken(v[c] - from[c])),
                            })
                            .collect();
                        json!({"add": if n == 1 { total[0].clone() } else { Value::Array(total) }})
                    }
                    None => self.value_args(i, &v, comps),
                };
                self.commit(ui, s, phase, &label, i, val);
            }
            ParamAct::Text { s: text, phase } => {
                // what has nothing else to be called by keeps its name
                let kept = d.id == "name" && text.trim().is_empty() && self.owners.iter().any(|o| matches!(o.obj, Some(Obj::Clip(_) | Obj::Media(_) | Obj::Bin(_) | Obj::Timeline(_) | Obj::Still(_))));
                // (in the middle it may be empty: something else is about to be typed, and nothing is asked for yet, because an empty name is refused)
                if kept && !phase.finishes() {
                    return;
                }
                if !kept {
                    // what was empty before begins now
                    let phase = match phase {
                        EditPhase::Change if !s.dragging() => EditPhase::Begin,
                        EditPhase::End if !s.dragging() => EditPhase::Once,
                        x => x,
                    };
                    return self.commit(ui, s, phase, &label, i, json!(text));
                }
                if s.dragging() {
                    let _ = s.drag(EditPhase::Cancel, &label, "param_set", Value::Null);
                }
                s.toast(ui, Toast::new(ToastKind::Warn, tr("said.needs_name").text));
            }
            ParamAct::Exact(x) => self.commit(ui, s, EditPhase::Once, &label, i, json!(x / r.k.k as f64)),
            ParamAct::Reset => {
                let l = verb(ui, "object.reset");
                // an animated automatic value goes back to what is found, at the playhead
                let found = (d.auto && r.key != KeyState::None).then(|| {
                    let (clip, at) = effect_place(s.seq()?, self.owners.first()?.obj.as_ref())?;
                    pn_render::automatic::automatic(&s.f.p, s.seq()?, clip, at, d, self.at.unwrap_or(s.f.t))
                });
                let v = found.flatten().map_or_else(|| self.reset_value(i), |a| json!(a.value));
                self.commit(ui, s, EditPhase::Once, &l, i, v)
            }
            ParamAct::Enable(on) => {
                let l = verb(ui, "object.enable");
                self.commit(ui, s, EditPhase::Once, &l, i, json!({"enabled": on}))
            }
            ParamAct::Key => {
                let op = if r.key == KeyState::On { "remove" } else { "add" };
                let l = verb(ui, "keyframe.set");
                self.each(ui, s, &l, |a| ("keyframe", {
                    let mut k = json!({"op": op, "target": a, "param": d.id, "at": "playhead"});
                    // the first keyframe holds the place the title has
                    if self.placed(i) {
                        k["vec"] = self.value_args(i, &r.v, 0xf);
                    }
                    k
                }));
            }
            ParamAct::ClearDrivers if r.link.is_some() => {
                let l = format!("{} · {}", tr("param.unlink"), r.desc.name);
                self.each(ui, s, &l, |a| ("link", json!({"op": "remove", "target": format!("{a}.{}", d.id)})));
            }
            ParamAct::ClearDrivers => {
                let l = verb(ui, "object.remove");
                self.each(ui, s, &l, |a| ("keyframe", json!({"op": "clear", "target": a, "param": d.id, "at": "playhead"})));
            }
            ParamAct::KeyPrev | ParamAct::KeyNext => {
                let a: Vec<&str> = self.owners.iter().map(Owner::addr).collect();
                s.go_keys(&a, d.id, act == ParamAct::KeyNext)
            }
            ParamAct::Ratio(on) => {
                ui.persist.set_bool("param/ratio", on);
                ui.relayout();
            }
            ParamAct::Expr(text) => {
                let cur = r.v[0] as f64;
                if let Some(x) = pn_ui::core::value::parse_number(&text, cur, r.desc.unit) {
                    let x = x as f32;
                    if x < r.desc.min || x > r.desc.max {
                        let allowed = pn_ui::widgets::allowed(&r.desc.range_text().unwrap_or_default());
                        ui.toast(Toast::new(ToastKind::Warn, allowed));
                        return;
                    }
                    let mut v = r.v;
                    v[0] = x;
                    self.commit(ui, s, EditPhase::Once, &label, i, self.value_args(i, &v, 1));
                    ui.toast(Toast::new(ToastKind::Info, tr("param.no_expressions").text));
                } else {
                    // it refers to something: it stays an expression
                    let text = text.trim().trim_start_matches('=').trim().to_string();
                    let l = format!("{} · {}", tr("formula.text").text, r.desc.name);
                    // of one object: what cannot be read stays in the field of its expression, with why
                    if let [one] = &self.owners[..] {
                        let addr = format!("{}.{}", one.addr(), d.id);
                        crate::inspector::formulas::typed(s, ui, &addr, &text, &l);
                    } else {
                        self.each(ui, s, &l, |a| ("link", json!({"op": "set", "target": format!("{a}.{}", d.id), "expression": text})));
                    }
                }
            }
            ParamAct::Copied => self.copy_keys(ui, s, i),
            ParamAct::PasteKeys(text) => self.paste_keys(ui, s, i, &text, &label),
            ParamAct::Pin => {
                pins::toggle(ui, self.schema.id, d.id);
            }
            ParamAct::LinkTo(_) | ParamAct::GoToSource | ParamAct::Formula | ParamAct::Why => {
                let addr = self.addr(i).to_string();
                ui.post(ParamRequest { addr, act });
            }
        }
    }
    /// A choice: hovering previews without a step in the history, choosing is one complete edit (G-81).
    fn choose(&self, ui: &mut Ui, s: &mut Session, i: usize, index: f32, phase: EditPhase, label: &str) {
        let r = &self.rows[i];
        let at = index.round().max(0.0) as usize;
        let val = match (r.pick, r.def.ty) {
            (true, ParamType::Int) => json!(r.desc.choices.get(at).and_then(|c| c.key.parse::<i64>().ok()).unwrap_or(0)),
            (true, _) => json!(r.desc.choices.get(at).map_or("", |c| c.key)),
            _ => value_json(r.def, &[at as f32, 0.0, 0.0, 0.0]),
        };
        let slot = WidgetId::new("param.preview");
        match phase {
            EditPhase::Begin | EditPhase::Change => {
                let name = format!("{} · {}", r.desc.name, r.desc.choices.get(at).map_or("", |c| c.text));
                let args = self.set_args(i, val);
                *ui.state::<Option<Preview>>(slot) = Some(Preview { name, args });
                renew_preview(ui, s);
            }
            EditPhase::Cancel => *ui.state::<Option<Preview>>(slot) = None,
            EditPhase::End | EditPhase::Once => {
                *ui.state::<Option<Preview>>(slot) = None;
                self.commit(ui, s, EditPhase::Once, label, i, val)
            }
        }
    }
    /// Value for `param_set` from shown values; components that were not touched stay as they are in every object.
    fn value_args(&self, i: usize, v: &[f32; 4], comps: u8) -> Value {
        let r = &self.rows[i];
        let n = r.def.ty.comps();
        let x = v.map(|x| r.k.spoken(x));
        if n > 1 && r.def.ty != ParamType::Color && comps & ((1 << n) - 1) != (1 << n) - 1 {
            return Value::Array((0..n).map(|c| if comps & (1 << c) != 0 { num(x[c]) } else { Value::Null }).collect());
        }
        value_json(r.def, &x)
    }
    /// Default as a value: an animated parameter gets it at the playhead (G-31).
    fn reset_value(&self, i: usize) -> Value {
        let r = &self.rows[i];
        if r.key == KeyState::None || r.def.ty == ParamType::Str {
            Value::Null
        } else if self.over {
            self.value_args(i, &r.desc.def, 0xf)
        } else { value_json(r.def, &r.def.def.map(|x| r.k.said.show32(x))) }
    }
    fn set_args(&self, i: usize, v: Value) -> Value {
        let mut vals = Map::new();
        vals.insert(self.rows[i].def.id.into(), v);
        let addrs: Vec<&str> = self.owners.iter().map(Owner::addr).collect();
        json!({"targets": addrs, "values": vals, "at": self.at.map_or(json!("playhead"), |t| json!(t.secs()))})
    }
    fn commit(&self, ui: &mut Ui, s: &mut Session, phase: EditPhase, label: &str, i: usize, v: Value) {
        let mut a = self.set_args(i, v);
        if ui.nudging() {
            a["merge"] = json!(true);
        }
        s.set(ui, phase, label, "param_set", a);
    }
    /// The same command for every object, as one step.
    fn each(&self, ui: &mut Ui, s: &mut Session, label: &str, f: impl Fn(&str) -> (&'static str, Value)) {
        let mut ops: Vec<(&'static str, Value)> = self.owners.iter().map(|o| f(o.addr())).collect();
        if ops.len() == 1 {
            let (t, mut a) = ops.remove(0);
            a["label"] = json!(label);
            s.run(ui, t, a);
        } else {
            let ops: Vec<Value> = ops.into_iter().map(|(t, a)| json!({"tool": t, "args": a})).collect();
            s.run(ui, "batch", json!({"ops": ops, "label": label}));
        }
    }
    /// `⌘C` on an animated parameter also copies its keyframes, relative to the head of the object (G-45).
    fn copy_keys(&self, ui: &mut Ui, s: &Session, i: usize) {
        let r = &self.rows[i];
        let Some(o) = self.owners.first() else { return };
        let Some(k) = o.obj.as_ref().and_then(|x| s.table_ref(x, self.table)).and_then(|t| t.set.keys(r.def.id).cloned()).filter(|k| !k.is_empty()) else { return };
        // (0.4.x reads the numbers as it showed them, the kept ones times the factor of their unit; the numbers of now are beside them, in `now`)
        let then = !r.k.said.same();
        let show = |x: f32, old: bool| if old { x * r.k.k } else { r.k.show(x) };
        let list = |k: &[Keyframe], n: usize, old: bool| key_list(k, n, r.k, o.origin, old);
        let mut all = json!({"pounce": "keyframes", "minor": pn_model::FORMAT_MINOR, "param": self.addr(i), "unit": r.desc.unit, "keys": list(&k, r.def.ty.comps(), then)});
        // axes that have keyframes of their own, each with its own, or the number at which it stands
        let p = o.obj.as_ref().and_then(|x| s.table_ref(x, self.table)).and_then(|t| t.set.find(r.def.id).cloned());
        let axes = |old: bool| p.as_ref().and_then(|p| Some(p.axes.as_ref()?.iter().enumerate().map(|(c, l)| if l.is_empty() { num(show(p.v[c], old)) } else { json!(list(l, 1, old)) }).collect::<Value>()));
        if let Some(a) = axes(then) {
            all["axes"] = a
        }
        if then {
            all["now"] = json!({"keys": list(&k, r.def.ty.comps(), false)});
            if let Some(a) = axes(false) {
                all["now"]["axes"] = a
            }
        }
        let text = all.to_string();
        let raw = r.v[..r.def.ty.comps().max(1)].iter().map(f32::to_string).collect::<Vec<_>>().join(" ");
        ui.plat.set_clipboard(&[(PARAM_TYPE, raw.into_bytes()), (pn_ui::prelude::PARAM_KEYS_TYPE, text.clone().into_bytes())], Some(&text));
    }
    fn paste_keys(&self, ui: &mut Ui, s: &mut Session, i: usize, text: &str, label: &str) {
        let r = &self.rows[i];
        let n = r.def.ty.comps();
        let v: Value = serde_json::from_str(text).unwrap_or_default();
        let v = keys_to_paste(v, r.k);
        let keys = v["keys"].as_array().cloned().unwrap_or_default();
        let fits = !keys.is_empty() && keys.iter().all(|k| k["v"].as_array().is_some_and(|c| c.len() == n && c.iter().all(|x| x.as_f64().is_some_and(|x| x as f32 >= r.desc.min && x as f32 <= r.desc.max))));
        if !fits || !r.desc.animatable {
            ui.toast(Toast::new(ToastKind::Info, tr("param.no_keys").text));
            return;
        }
        let ops: Vec<Value> = self
            .owners
            .iter()
            .map(|o| {
                let of = |v: &Value| -> Vec<Value> { v.as_array().into_iter().flatten().map(|x| num(r.k.spoken(x.as_f64().unwrap_or(0.0) as f32))).collect() };
                let list = |keys: &[Value], n: usize| -> Vec<Value> {
                    let one = |k: &Value| {
                        let x = of(&k["v"]);
                        let mut o = json!({"t": o.origin.secs() + k["t"].as_f64().unwrap_or(0.0), "v": if n == 1 { x[0].clone() } else { Value::Array(x) }, "interp": k["interp"], "enabled": k["enabled"]});
                        match k["interp"].as_str() {
                            Some("bezier") => o["ease"] = k["ease"].clone(),
                            Some("spline" | "path") if k["handles"].is_array() => {
                                (o["ease"], o["handles"]) = (k["ease"].clone(), k["handles"].as_array().into_iter().flatten().map(|h| Value::Array(of(h))).collect())
                            }
                            // (the side of a course is its first handle)
                            Some(i @ ("bounce" | "elastic" | "spring")) => {
                                let side = ["out", "in", "in_out"][(k["ease"][0].as_f64().unwrap_or(0.0).round() as usize).min(2)];
                                o["preset"] = json!(format!("{i}_{side}"))
                            }
                            _ => {}
                        }
                        o
                    };
                    keys.iter().map(one).collect()
                };
                let axes = v["axes"].as_array().filter(|a| n > 1 && a.len() == n).map(|a| a.iter().map(|x| match x.as_array() {
                    Some(l) => json!({"keys": list(l, 1)}),
                    None => num(r.k.spoken(x.as_f64().unwrap_or(0.0) as f32)),
                }).collect::<Vec<Value>>());
                let value = match axes {
                    Some(a) => json!({"axes": a}),
                    None => json!({"keys": list(&keys, n)}),
                };
                json!({"tool": "param_set", "args": {"target": o.addr(), "values": {r.def.id: value}}})
            })
            .collect();
        let label = format!("{} · {label}", ui.cmds.label("object.paste"));
        // (they are also of whoever made them where they were copied)
        let by = v["param"].as_str().map(|a| pn_commands::makers::who_made(&s.app, a)).unwrap_or_default();
        pn_model::by_ai::behind(&by, || s.run(ui, "batch", json!({"ops": ops, "label": label})));
    }
}
/// Keyframes as they are copied, from `origin` on: shown as now, or (`old`) as 0.4.x showed them, the kept numbers times the factor of their unit.
fn key_list(k: &[Keyframe], n: usize, f: Factor, origin: Time, old: bool) -> Vec<Value> {
    let show = |x: f32| if old { x * f.k } else { f.show(x) };
    let shift = |d: f32| if old { d * f.k } else { f.step(d) };
    let one = |k: &Keyframe| {
        let of = |v: &[f32; 4]| v[..n].iter().map(|x| num(show(*x))).collect::<Vec<Value>>();
        let step = |v: &[f32; 4]| v[..n].iter().map(|x| num(shift(*x))).collect::<Vec<Value>>();
        let mut x = json!({"t": (k.t - origin).secs(), "v": of(&k.v), "interp": k.interp, "ease": k.ease, "enabled": !k.off});
        if k.interp.is_free() {
            x["handles"] = json!(k.h.each_ref().map(step))
        }
        x
    };
    k.iter().map(one).collect()
}
/// What is pasted of copied keyframes: with the numbers of now beside those of 0.4 (`now`), those; without a version, those of 0.4.x.
fn keys_to_paste(v: Value, k: Factor) -> Value {
    match v["now"].as_object() {
        Some(now) => {
            let mut w = v.clone();
            w["keys"] = now.get("keys").cloned().unwrap_or_default();
            w.as_object_mut().map(|o| o.shift_remove("axes"));
            if let Some(a) = now.get("axes") {
                w["axes"] = a.clone()
            }
            w
        }
        None if v["minor"].is_null() && !k.said.same() => keys_of_04(v, k),
        None => v,
    }
}
/// Keyframes that 0.4.x copied (they have no `minor`) show the number that the file keeps (G-52a): as they are shown now.
fn keys_of_04(mut v: Value, k: Factor) -> Value {
    let now = |x: &Value, f: &dyn Fn(f32) -> f32| x.as_f64().map_or(x.clone(), |x| num(f(x as f32 / k.k)));
    let all = |x: &Value, f: &dyn Fn(f32) -> f32| match x.as_array() {
        Some(a) => Value::Array(a.iter().map(|x| now(x, f)).collect()),
        None => now(x, f),
    };
    let keys = |l: &mut Value| {
        for key in l.as_array_mut().into_iter().flatten() {
            key["v"] = all(&key["v"], &|x| k.show(x));
            if let Some(h) = key.get_mut("handles").and_then(Value::as_array_mut) {
                h.iter_mut().for_each(|h| *h = all(h, &|d| k.step(d)))
            }
        }
    };
    keys(&mut v["keys"]);
    for a in v["axes"].as_array_mut().into_iter().flatten() {
        if a.is_array() { keys(a) } else { *a = now(a, &|x| k.show(x)) }
    }
    v
}
impl Row {
    fn touched(&self) -> bool {
        self.modified || self.mixed || self.key != KeyState::None || self.off
    }
}
fn owner(s: &Session, o: &Obj, t: Table) -> Owner {
    let clip = s.clip_of(o);
    // the usual address is made when it is needed
    let addr = if matches!(o, Obj::Clip(_)) && t != Table::Content { OnceCell::new() } else { OnceCell::from(s.table_addr(o, t)) };
    Owner { addr, inside: clip.is_none_or(|c| c.contains(s.f.t)), origin: clip.map_or(Time::ZERO, |c| c.key_origin), obj: Some(o.clone()) }
}
/// A choice under the pointer, shown in the viewer while it is there.
struct Preview {
    name: String,
    args: Value,
}
/// Hover previews are renewed in every pass while the list is open (G-81).
fn renew_preview(ui: &mut Ui, s: &mut Session) {
    let slot = WidgetId::new("param.preview");
    let open = ui.any_popup();
    let st = ui.state::<Option<Preview>>(slot);
    if !open {
        *st = None;
    }
    if let Some((name, args)) = st.as_ref().map(|p| (p.name.clone(), p.args.clone())) {
        // what happens in time is seen while it happens
        let about = crate::moving::About::param(s, &args);
        s.hover_choice(ui, &name, "param", "param_set", args, about);
    }
}
/// What the parameter component asked for and the panels answer (Why, links).
#[derive(Clone, Debug)]
pub struct ParamRequest {
    pub addr: String,
    pub act: ParamAct,
}
impl ParamSource for Params {
    fn count(&self) -> usize {
        self.rows.len()
    }
    fn desc(&self, i: usize) -> ParamDesc<'_> {
        let r = &self.rows[i];
        ParamDesc { def_text: r.def_text.as_deref().unwrap_or(""), ..r.desc }
    }
    fn value(&self, i: usize) -> ParamVal<'_> {
        let r = &self.rows[i];
        let out = match (r.outside, self.owners.len()) {
            (0, _) => None,
            (_, 1) => Some(tr("param.outside").text),
            (n, _) => Some(look::intern(&trf("param.outside_n", &[("n", &n.to_string())]))),
        };
        ParamVal {
            v: r.v,
            text: r.text.as_deref().unwrap_or(""),
            mixed: r.mixed,
            lo: r.lo,
            hi: r.hi,
            key: r.key,
            prev: r.prev,
            next: r.next,
            source: match &r.link {
                Some((true, a)) => Source::Link(a),
                Some((false, x)) => Source::Expr(x),
                None if r.auto => Source::Auto,
                None => Source::Own,
            },
            result: None,
            exact: r.exact.filter(|_| !r.mixed && !r.off),
            off: r.off,
            reason: self.reason.as_deref().or(out).or(r.reason),
            addr: self.addr(i),
            why: "",
            ratio: self.ratio,
        }
    }
    fn act(&mut self, i: usize, act: ParamAct) {
        self.acts.push((i, act));
    }
    fn group_name(&self, g: &str) -> String {
        group_name(g).into()
    }
    fn group_addr(&self, g: &str) -> String {
        format!("{}.{g}", self.owners[0].addr())
    }
    fn group_enable(&self, g: &str) -> Option<usize> {
        self.enables.iter().find(|e| e.0 == g).map(|e| e.1)
    }
}
/// What the automatic values of a render job come to (G-89).
#[derive(Default)]
struct Automatic {
    size: [f32; 4],
    peak: f32,
    output: &'static str,
    tags: [u16; 3],
    /// No in and out points: the range is the whole timeline.
    whole: bool,
}
impl Automatic {
    fn of(s: &Session, j: &RenderJob) -> Automatic {
        let set = pn_engine::export::ExportSettings::from_params(&j.params).unwrap_or_default();
        let of = pn_engine::job::sequence(&s.f.p, j).map_or(std::borrow::Cow::Borrowed(&s.f.p.color), |q| s.f.p.color_of(q));
        let own = &of.output;
        let out = if set.color_space.is_empty() { own } else { &set.color_space };
        let (a, b, c) = pn_engine::export::tags_for(pn_color::space(out));
        let q = pn_engine::job::sequence(&s.f.p, j);
        let (w, h) = q.map_or((0, 0), |q| set.frame_size(q));
        Automatic {
            size: [w as f32, h as f32, 0.0, 0.0],
            peak: pn_render::display_peak(&of, pn_color::space(out), (set.peak_nits > 0.0).then_some(set.peak_nits)),
            output: pn_color::find_space(own).map_or("", crate::said::space),
            tags: [a, b, c],
            whole: j.mark_in.is_none() && j.mark_out.is_none() && q.is_some_and(|q| q.mark_in.is_none() && q.mark_out.is_none()),
        }
    }
    /// `preset`: the values that count as not modified.
    fn show(&self, r: &mut Row, preset: &ParamSet, s: &Session) {
        let pick = look::pick_at(schemas::job(), r.def.id);
        match r.def.id {
            "color_space" | "tag_primaries" | "tag_transfer" | "tag_matrix" => {
                let (cur, def) = if r.def.ty == ParamType::Str {
                    (r.text.as_deref().unwrap_or("").to_string(), preset.text(r.def.id).to_string())
                } else {
                    let i = (r.v[0] as usize).min(r.desc.choices.len().saturating_sub(1));
                    (r.desc.choices.get(i).map_or("0", |c| c.key).to_string(), (preset.value(schemas::job(), r.def.id, Time::ZERO)[0] as i64).to_string())
                };
                let auto = match pick {
                    look::Pick::JobOutput => self.output,
                    look::Pick::TagPrimaries => tag_name(pick, self.tags[0]),
                    look::Pick::TagTransfer => tag_name(pick, self.tags[1]),
                    _ => tag_name(pick, self.tags[2]),
                };
                let (c, at) = look::list(pick, &cur, auto, Some(s));
                r.desc.choices = c;
                r.v = [at as f32, 0.0, 0.0, 0.0];
                r.desc.def = [c.iter().position(|x| x.key == def).unwrap_or(0) as f32, 0.0, 0.0, 0.0];
                r.modified = cur != def;
                r.auto = matches!(cur.as_str(), "" | "0");
            }
            "size" | "peak_nits" if r.v == [0.0; 4] && !r.mixed => {
                let v = if r.def.id == "size" { self.size } else { [self.peak, 0.0, 0.0, 0.0] };
                (r.v, r.auto) = (v, true);
                if r.desc.def == [0.0; 4] {
                    r.desc.def = v;
                }
            }
            // what is rendered without marks
            "range" if self.whole && !r.mixed => {
                r.v[0] = r.def.choices.iter().position(|c| *c == "all").unwrap_or(0) as f32;
                r.desc.def = r.v;
                r.auto = true;
            }
            _ => {}
        }
    }
}
fn tag_name(p: look::Pick, n: u16) -> &'static str {
    let k = n.to_string();
    look::tags(p).iter().find(|x| x.0 == k).map_or("", |x| x.1)
}
/// The clips that a change of values is about.
fn clips_of(args: &Value) -> Vec<pn_base::Id> {
    args["targets"].as_array().into_iter().flatten().chain([&args["target"]]).filter_map(|t| t.as_str()?.strip_prefix("clip:")?.parse().ok()).collect()
}
/// Others moved with them, or had to stay.
fn ripples(o: &Value) -> bool {
    let some = |k: &str| o["ripple"][k].as_array().is_some_and(|v| !v.is_empty());
    some("moved") || some("stayed")
}
impl Session {
    /// A step of a gesture of a device, as the slider of the same values makes it; an error says why it could not be. True: it is written while it plays, as automation or keyframes.
    pub(crate) fn turned(&mut self, ui: &mut Ui, phase: EditPhase, label: &str, tool: &str, args: Value) -> Result<bool, String> {
        if tool == "param_set" && (self.ride(ui, phase, label, &args) || self.record(ui, phase, label, &args)) {
            return Ok(true);
        }
        let own = clips_of(&args);
        let o = self.drag_out(phase, label, tool, args)?;
        // (what else moves with a clip that is made faster is said here, as beside the pointer: G-97 f)
        if ripples(&o.json) && !phase.finishes() {
            let base = self.app.engine.doc.gesture_base().and_then(|p| p.active().cloned());
            let text = crate::verbs::cut::rippled(self, base.as_ref(), &own, &o.json);
            if !text.is_empty() {
                self.say(ui, format!("{label} · {text}"))
            }
        }
        Ok(false)
    }
    /// A change of values: a step of a drag or a complete edit. While it plays, controls of the mixer may be written as automation.
    pub fn set(&mut self, ui: &mut Ui, phase: EditPhase, label: &str, tool: &str, args: Value) {
        if tool == "param_set" && (self.ride(ui, phase, label, &args) || self.record(ui, phase, label, &args)) {
            return;
        }
        self.set_now(ui, phase, label, tool, args)
    }
    /// A hand on a control while it plays, in the mode for automatic keyframes: what was seen becomes keyframes (key-auto).
    fn record(&mut self, ui: &mut Ui, phase: EditPhase, label: &str, args: &Value) -> bool {
        let begins = phase.starts() && phase != EditPhase::Once;
        if begins {
            self.trace.clear();
        }
        if begins && !(self.app.auto_key() && self.f.playing && args["at"] == "playhead") || !begins && self.trace.is_empty() {
            return false;
        }
        if phase == EditPhase::Cancel {
            self.trace.clear();
            return false;
        }
        let targets: Vec<&str> = args["target"].as_str().into_iter().chain(args["targets"].as_array().into_iter().flatten().filter_map(Value::as_str)).collect();
        let Some(values) = args["values"].as_object().filter(|v| !v.is_empty() && !targets.is_empty() && !v.values().any(|v| v.is_object() || v.is_null() || v.is_string())) else {
            self.trace.clear();
            return false;
        };
        let t = self.f.t;
        match self.trace.last().cloned() {
            // playing around, or a jump back: what is seen last counts
            Some(l) if t < l.0 => self.trace.retain(|x| x.0 < t),
            // a hand that held still: it did until now
            Some(l) if t > l.0 + self.rate().frame_dur() => self.trace.push((t - self.rate().frame_dur(), l.1)),
            _ => (),
        }
        self.trace.push((t, values.clone()));
        let ops: Vec<Value> = targets
            .iter()
            .flat_map(|a| values.keys().map(move |k| (a, k)))
            .map(|(a, k)| {
                let points: Vec<Value> = self.trace.iter().filter_map(|(t, v)| Some(json!([t.secs(), v.get(k)?]))).collect();
                json!({"tool": "keyframe", "args": {"op": "record", "target": a, "param": k, "points": points}})
            })
            .collect();
        self.set_now(ui, phase, label, "batch", json!({"ops": ops}));
        if phase.finishes() {
            self.trace.clear()
        }
        true
    }
    pub(crate) fn set_now(&mut self, ui: &mut Ui, phase: EditPhase, label: &str, tool: &str, mut args: Value) {
        // the clips it is about; what else moves with them is said (G-97 f)
        let own = clips_of(&args);
        if phase == EditPhase::Once {
            args["label"] = json!(label);
            let base = self.seq().cloned();
            if let Some(o) = self.run(ui, tool, args).filter(|o| ripples(&o.json)) {
                let text = crate::verbs::cut::rippled(self, base.as_ref(), &own, &o.json);
                if !text.is_empty() {
                    self.toast(ui, Toast::new(ToastKind::Info, format!("{label} · {text}")));
                }
            }
            return;
        }
        match self.drag_out(phase, label, tool, args) {
            // (what is off says so as long as the hand holds: `told`)
            Err(_) if self.drag_refused() => {}
            Err(e) => ui.drag_plate(&e, true),
            Ok(o) if ripples(&o.json) => {
                let base = self.app.engine.doc.gesture_base().and_then(|p| p.active().cloned());
                let text = crate::verbs::cut::rippled(self, base.as_ref(), &own, &o.json);
                if !text.is_empty() {
                    ui.drag_plate(&text, false);
                }
            }
            Ok(_) => {}
        }
    }
    /// Previous or next keyframe of a parameter: the playhead goes there.
    pub fn go_key(&mut self, addr: &str, param: &str, next: bool) {
        self.go_keys(&[addr], param, next)
    }
    /// The nearest keyframe of the parameter in any of these objects.
    pub fn go_keys(&mut self, addrs: &[&str], param: &str, next: bool) {
        let tol = Time(self.rate().frame_dur().0 / 2);
        let mut best: Option<Time> = None;
        for a in addrs {
            let Some((o, t, p)) = self.param_at(&format!("{a}.{param}")) else { continue };
            let Some(r) = self.table_ref(&o, t) else { continue };
            let Some(k) = r.set.keys_of(r.schema, &p) else { continue };
            let hit = if next { k.iter().find(|k| k.t > r.t + tol) } else { k.iter().rev().find(|k| k.t < r.t - tol) };
            if let Some(d) = hit.map(|k| k.t - r.t) {
                best = Some(best.map_or(d, |b| if next { b.min(d) } else { b.max(d) }));
            }
        }
        if let Some(d) = best {
            self.push_back();
            let t = self.f.t + d;
            self.place_playhead(t, false);
        }
    }
    /// A parameter put back where it is seen: of an animated one the default is written at `at` of the timeline, which may lie away from the playhead
    /// (a line of a clip double-clicked, G-31). What says why it cannot be changed says it on the line at the bottom.
    pub fn reset_at(&mut self, ui: &mut Ui, addr: &str, at: Time) {
        let Some((mut p, i)) = self.param(addr) else { return };
        // (where the playhead stands is no reason here: it is put back where it is seen, not at the playhead)
        if let Some(why) = p.rows[i].reason.map(str::to_string).or(p.reason.clone()) {
            let h = format!("{} · {why}", ui.cmds.label("object.reset"));
            return ui.set_hint(&h);
        }
        let id = p.def(i).id;
        p.at = Some(at);
        p.push(id, ParamAct::Reset);
        p.apply(ui, self);
    }
    /// The parameter behind an address, ready to be shown or changed.
    pub fn param(&self, addr: &str) -> Option<(Params, usize)> {
        let (o, t, id) = self.param_at(addr)?;
        // ("node:12/1" is the first node, whatever its number is)
        let o = if matches!(o, Obj::Node(..)) { self.settle(o) } else { o };
        // every object of the target that has it
        let mut objs = vec![o.clone()];
        if let Obj::Clip(i) = &o {
            let v = self.target_clips();
            if v.iter().any(|c| c.id == *i) {
                objs.extend(v.iter().filter(|c| c.id != *i).map(|c| Obj::Clip(c.id)));
            }
        }
        let p = Params::table(self, &objs, t, |d| d.id == id)?;
        let i = p.index(&id)?;
        Some((p, i))
    }
}
/// Choices with owned texts are made once per distinct text.
pub fn choice_list(v: impl IntoIterator<Item = (String, String)>) -> Vec<Choice<'static>> {
    v.into_iter().map(|(k, t)| Choice::new(look::intern(&k), look::intern(&t))).collect()
}

#[cfg(test)]
pub(crate) mod tests;
