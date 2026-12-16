//! Objects of the interface (GT-1): what can be selected, its kind, its address and its name.
use pn_base::*;
use pn_model::*;
use std::sync::Arc;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Edge {
    Head,
    Tail,
}
impl Edge {
    pub fn id(self) -> &'static str {
        if self == Edge::Head { "head" } else { "tail" }
    }
}
/// Anything that can be selected.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Obj {
    App,
    Project,
    /// File or folder in the Media page's file view (absolute path).
    File(Arc<str>),
    Bin(Id),
    Media(Id),
    Lut(Arc<str>),
    Still(Id),
    /// Effect, transition, title or generator in the browser: "fx:film_grain", "transition:cross_dissolve", "title:lower_third", "generator:bars".
    Preset(Arc<str>),
    Timeline(Id),
    Track(Id),
    Clip(Id),
    /// One side of a cut.
    Cut(Id, Edge),
    Transition(Id, Edge),
    Marker(Id),
    /// Empty time in front of a clip: track and where it begins.
    Gap(Id, Time),
    /// Keyframe: parameter address and clip-local time.
    Key(Arc<str>, Time),
    /// (clip, node)
    Node(Id, Id),
    /// (composition, node)
    CompNode(Id, Id),
    /// (owner clip, 0 = track or master; effect)
    Fx(Id, Id),
    /// (clip, node, window)
    Window(Id, Id, Id),
    /// Point of a curve or window: owner address and index.
    Point(Arc<str>, u32),
    /// A place of a photo that was repaired: the photo and its number there.
    Spot(Id, u32),
    /// Parameter address.
    Param(Arc<str>),
    /// (clip, version index)
    Version(Id, u32),
    Bus(Id),
    Send(Id),
    /// A fader group.
    Group(Id),
    Job(Id),
    /// Step of the history list.
    Step(u32),
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(u8)]
pub enum Kind {
    App,
    Project,
    File,
    Bin,
    Media,
    Lut,
    Still,
    Preset,
    Timeline,
    Track,
    Clip,
    Cut,
    Transition,
    Marker,
    Gap,
    Key,
    Node,
    Fx,
    Window,
    Point,
    Param,
    Version,
    Bus,
    Job,
    Step,
}
impl Kind {
    pub const ALL: [Kind; 25] = [
        Kind::App,
        Kind::Project,
        Kind::File,
        Kind::Bin,
        Kind::Media,
        Kind::Lut,
        Kind::Still,
        Kind::Preset,
        Kind::Timeline,
        Kind::Track,
        Kind::Clip,
        Kind::Cut,
        Kind::Transition,
        Kind::Marker,
        Kind::Gap,
        Kind::Key,
        Kind::Node,
        Kind::Fx,
        Kind::Window,
        Kind::Point,
        Kind::Param,
        Kind::Version,
        Kind::Bus,
        Kind::Job,
        Kind::Step,
    ];
    /// (English, Chinese) as in the glossary.
    pub fn names(self) -> (&'static str, &'static str) {
        match self {
            Kind::App => ("Application", "应用"),
            Kind::Project => ("Project", "项目"),
            Kind::File => ("File", "文件"),
            Kind::Bin => ("Bin", "素材箱"),
            Kind::Media => ("Media item", "媒体"),
            Kind::Lut => ("LUT", "LUT"),
            Kind::Still => ("Still", "静帧"),
            Kind::Preset => ("Preset", "预设"),
            Kind::Timeline => ("Timeline", "时间线"),
            Kind::Track => ("Track", "轨道"),
            Kind::Clip => ("Clip", "片段"),
            Kind::Cut => ("Edit point", "剪辑点"),
            Kind::Transition => ("Transition", "转场"),
            Kind::Marker => ("Marker", "标记"),
            Kind::Gap => ("Gap", "空隙"),
            Kind::Key => ("Keyframe", "关键帧"),
            Kind::Node => ("Node", "节点"),
            Kind::Fx => ("Effect", "特效"),
            Kind::Window => ("Window", "窗口"),
            Kind::Point => ("Point", "点"),
            Kind::Param => ("Parameter", "参数"),
            Kind::Version => ("Version", "版本"),
            Kind::Bus => ("Bus", "总线"),
            Kind::Job => ("Job", "任务"),
            Kind::Step => ("Step", "步骤"),
        }
    }
    pub fn name(self) -> &'static str {
        let n = self.names();
        pn_ui::i18n::pick(n.0, n.1)
    }
    /// Objects that live in time: a plain click brings the playhead (G-03).
    pub fn in_time(self) -> bool {
        matches!(self, Kind::Clip | Kind::Cut | Kind::Transition | Kind::Marker | Kind::Gap | Kind::Key)
    }
    /// Parts of a target rather than targets (G-07).
    pub fn is_part(self) -> bool {
        matches!(self, Kind::Key | Kind::Node | Kind::Fx | Kind::Window | Kind::Point | Kind::Param | Kind::Version)
    }
}
/// What a clip is called in the window: a generator that nobody named (the project has its English name) by its name in the language that is shown.
pub fn clip_name(c: &pn_model::Clip) -> &str {
    if c.generator.is_empty() || pn_ui::i18n::lang() == pn_ui::i18n::Lang::En {
        return &c.name;
    }
    // (older projects have "Solid Color")
    pn_model::schemas::generator(&c.generator).filter(|s| s.en == c.name || s.en.replace("Colour", "Color") == c.name).map_or(&c.name, |s| pn_ui::i18n::pick(s.en, s.zh))
}
impl Obj {
    pub fn kind(&self) -> Kind {
        match self {
            Obj::App => Kind::App,
            Obj::Project => Kind::Project,
            Obj::File(_) => Kind::File,
            Obj::Bin(_) => Kind::Bin,
            Obj::Media(_) => Kind::Media,
            Obj::Lut(_) => Kind::Lut,
            Obj::Still(_) => Kind::Still,
            Obj::Preset(_) => Kind::Preset,
            Obj::Timeline(_) => Kind::Timeline,
            Obj::Track(_) => Kind::Track,
            Obj::Clip(_) => Kind::Clip,
            Obj::Cut(..) => Kind::Cut,
            Obj::Transition(..) => Kind::Transition,
            Obj::Marker(_) => Kind::Marker,
            Obj::Gap(..) => Kind::Gap,
            Obj::Key(..) => Kind::Key,
            Obj::Node(..) | Obj::CompNode(..) => Kind::Node,
            Obj::Fx(..) => Kind::Fx,
            Obj::Window(..) => Kind::Window,
            Obj::Point(..) | Obj::Spot(..) => Kind::Point,
            Obj::Param(_) => Kind::Param,
            Obj::Version(..) => Kind::Version,
            Obj::Bus(_) | Obj::Group(_) => Kind::Bus,
            Obj::Send(_) => Kind::Param,
            Obj::Job(_) => Kind::Job,
            Obj::Step(_) => Kind::Step,
        }
    }
    /// For `Selection::with_kind`.
    pub fn kind_key(o: &Obj) -> u64 {
        o.kind() as u64
    }
    /// Address for agents, as the commands accept it.
    pub fn addr(&self, seq: Option<&Sequence>) -> String {
        match self {
            Obj::App => "app".into(),
            Obj::Project => "project".into(),
            Obj::File(p) => p.to_string(),
            Obj::Bin(i) if crate::browser::catalog::smart::is(*i) => format!("bin:{}", crate::browser::catalog::smart::word(*i)),
            Obj::Bin(i) => format!("bin:{i}"),
            Obj::Media(i) => format!("media:{i}"),
            Obj::Lut(p) => format!("lut:{p}"),
            Obj::Still(i) => format!("still:{i}"),
            Obj::Preset(p) => p.to_string(),
            Obj::Timeline(i) => format!("timeline:{i}"),
            Obj::Track(i) => match seq.and_then(|s| track_label(s, *i)) {
                Some(l) => format!("track:{l}"),
                None => format!("track:{i}"),
            },
            Obj::Clip(i) => format!("clip:{i}"),
            Obj::Cut(i, e) => format!("clip:{i}.{}", e.id()),
            Obj::Transition(i, e) => format!("transition:{i}.{}", e.id()),
            Obj::Marker(i) => format!("marker:{i}"),
            Obj::Gap(k, t) => seq.map_or_else(|| format!("gap:{k}"), |s| format!("gap:{}@{}f", s.track_label(*k), s.rate.to_frame_round(*t))),
            Obj::Key(a, t) => format!("{a}@{:.4}", t.secs()),
            Obj::Node(c, n) => format!("node:{c}/{n}"),
            Obj::CompNode(c, n) => format!("comp:{c}/{n}"),
            Obj::Fx(_, f) => format!("fx:{f}"),
            Obj::Window(_, _, w) => format!("window:{w}"),
            Obj::Point(a, i) => format!("{a}[{i}]"),
            Obj::Spot(c, i) => format!("clip:{c}.repair[{i}]"),
            Obj::Param(a) => a.to_string(),
            Obj::Version(c, v) => format!("clip:{c}/v{}", v + 1),
            Obj::Bus(0) => "master".into(),
            Obj::Bus(i) => format!("bus:{i}"),
            Obj::Send(i) => format!("send:{i}"),
            Obj::Group(i) => format!("group:{i}"),
            Obj::Job(i) => format!("job:{i}"),
            Obj::Step(i) => format!("step:{i}"),
        }
    }
    /// The object a part belongs to (one level up, G-07).
    pub fn parent(&self) -> Option<Obj> {
        Some(match self {
            Obj::Node(c, _) | Obj::Version(c, _) | Obj::Spot(c, _) => Obj::Clip(*c),
            Obj::Fx(c, _) if *c != 0 => Obj::Clip(*c),
            Obj::Window(c, n, _) => Obj::Node(*c, *n),
            Obj::Key(a, _) => Obj::Param(a.clone()),
            Obj::Point(a, _) | Obj::Param(a) => return owner_of(a),
            _ => return None,
        })
    }
    /// Name shown to people.
    pub fn name(&self, p: &Project, seq: Option<&Sequence>) -> String {
        // (what has a grade for several clips is their group)
        let group = |i: &Id| p.groups.iter().find(|g| g.id == *i).map(|g| seq.filter(|s| s.album).map_or_else(|| g.name.clone(), |_| crate::photo_parts::set_name(p, *i)));
        let clip = |i: &Id| seq.and_then(|s| s.clip(*i)).map(|c| clip_name(c).to_string()).or_else(|| group(i)).unwrap_or_else(|| format!("{} {i}", Kind::Clip.name()));
        let photo_node = |c: &Id, n: &Id| {
            let s = seq.filter(|s| s.album)?;
            let own = s.clip(*c).and_then(|c| c.grade.as_ref());
            let g = own.into_iter().chain(p.groups.iter().filter(|g| g.id == *c).flat_map(|g| g.pre.iter().chain(&g.post)));
            g.flat_map(|g| &g.nodes).find(|x| x.id == *n)
        };
        let of_photo = |c: &Id, n: &Id| {
            photo_node(c, n).map(|n| if pn_commands::tools::photo_point::is_point(n) { pn_ui::i18n::tr("photo.point").text.to_string() } else { crate::photo_parts::node_name(n) })
        };
        match self {
            Obj::App => "Pounce".into(),
            // (nobody named it yet)
            Obj::Project if p.name == "Untitled" && p.path.is_empty() => pn_ui::i18n::pick("Untitled", "未命名").into(),
            Obj::Project => p.name.clone(),
            Obj::File(f) => crate::browser::locations::place_name(f),
            Obj::Bin(i) => crate::browser::catalog::bin_name(p, None, *i),
            Obj::Media(i) => p.media.get(i).map(|m| m.name.clone()).unwrap_or_default(),
            Obj::Lut(f) => crate::browser::colour::lut_name(f),
            Obj::Still(i) => p.stills.iter().find(|s| s.id == *i).map(|s| s.name.clone()).unwrap_or_default(),
            Obj::Preset(x) => preset_name(x),
            Obj::Timeline(i) => p.sequences.glance(i).map(|s| s.name).unwrap_or_default(),
            Obj::Track(i) => seq.and_then(|s| track_label(s, *i)).unwrap_or_default(),
            Obj::Clip(i) | Obj::Cut(i, _) => clip(i),
            Obj::Transition(i, e) => seq
                .and_then(|s| s.clip(*i))
                .and_then(|c| if *e == Edge::Head { c.head.as_ref() } else { c.tail.as_ref() })
                .map(|t| transition_name(p, t))
                .unwrap_or_default(),
            Obj::Marker(i) => seq
                .and_then(|s| crate::marks::find(s, *i))
                .map(|m| if m.name.is_empty() { Kind::Marker.name().to_string() } else { m.name.clone() })
                .unwrap_or_default(),
            Obj::Node(c, n) if of_photo(c, n).is_some() => of_photo(c, n).unwrap_or_default(),
            Obj::Node(c, n) => seq
                .and_then(|s| s.clip(*c))
                .and_then(|c| c.grade.as_ref())
                .and_then(|g| g.nodes.iter().position(|x| x.id == *n).map(|i| (i, g.nodes[i].label.clone())))
                .map(|(i, l)| if l.is_empty() { format!("{:02}", i + 1) } else { format!("{:02} {l}", i + 1) })
                .unwrap_or_else(|| "01".into()),
            Obj::CompNode(c, n) => p.comp(*c).and_then(|c| c.find(*n)).map(crate::comp::node_name).unwrap_or_default(),
            Obj::Fx(_, f) => match seq.and_then(|s| find_fx(s, *f)) {
                Some(e) if e.kind == "comp" => effect_name(p, e),
                _ => seq.and_then(|s| effect_schema(s, *f)).map(schema_name).unwrap_or_default().into(),
            },
            // (a piece of the mask of a photo: the only one is the mask, of several each is called by what it is of)
            Obj::Window(c, n, w) if photo_node(c, n).is_some_and(pn_commands::tools::photo_parts::is_mask) => photo_node(c, n).map_or(String::new(), |x| crate::photo_parts::piece_name(x, *w)),
            Obj::Window(c, n, w) => seq
                .and_then(|s| s.clip(*c))
                .and_then(|c| c.grade.as_ref())
                .and_then(|g| g.node(*n))
                .and_then(|n| n.windows.iter().position(|x| x.id == *w).map(|i| (i, &n.windows[i])))
                .map(|(i, w)| if w.name.is_empty() { format!("{} {}", Kind::Window.name(), i + 1) } else { w.name.clone() })
                .unwrap_or_default(),
            Obj::Param(a) => crate::params::title_of(a, seq),
            Obj::Spot(c, i) => seq.and_then(|s| s.clip(*c)).map_or(String::new(), |c| crate::photo_repair::name(c, *i)),
            Obj::Point(a, i) if a.ends_with(".eq") => crate::audio::eq::band_name(*i as usize),
            Obj::Bus(0) => pn_ui::i18n::tr("audio.main").to_string(),
            Obj::Bus(i) => seq.map(|s| crate::audio::routing::bus_name(s, *i)).unwrap_or_default(),
            Obj::Group(i) => seq.and_then(|s| s.vca(*i)).map(|v| v.name.clone()).unwrap_or_default(),
            Obj::Send(i) => seq.and_then(|s| s.feeds().flat_map(|f| &f.1.sends).find(|x| x.id == *i).map(|x| crate::audio::routing::bus_name(s, x.bus))).unwrap_or_default(),
            Obj::Job(0) => pn_ui::i18n::tr("queue.draft").to_string(),
            Obj::Job(i) => pn_engine::job::job(p, *i).and_then(|j| if j.photos.is_some() { Some(pn_commands::tools::photo_job_name(&j, p)) } else { pn_engine::job::sequence(p, &j).map(|s| if j.name.is_empty() { pn_engine::job::file_stem_of(&j, p, s) } else { j.name.clone() }) }).unwrap_or_default(),
            Obj::Version(_, v) => format!("V{}", v + 1),
            _ => self.kind().name().to_string(),
        }
    }
}
/// Payload of every drag of objects between panels: objects of one kind in selection order (media, bins, looks, stills, presets, files, clips …).
/// Sources: `ui.drag_source(&resp, || ObjDrag(v), …)`; targets: `ui.drop_target::<ObjDrag>(rect, |d| …)`.
#[derive(Clone, Debug, PartialEq)]
pub struct ObjDrag(pub Vec<Obj>);
impl ObjDrag {
    pub fn kind(&self) -> Option<Kind> {
        self.0.first().map(Obj::kind)
    }
    /// Media items among the dragged objects.
    pub fn media(&self) -> Vec<Id> {
        self.0.iter().filter_map(|o| if let Obj::Media(i) = o { Some(*i) } else { None }).collect()
    }
}
/// "node:12/3.gain" → Node(12, 3); "clip:4.opacity" → Clip(4).
pub fn owner_of(addr: &str) -> Option<Obj> {
    let head = addr.split(['.', '@', '[']).next().unwrap_or(addr);
    if head == "master" {
        return Some(Obj::Bus(0));
    }
    let (k, v) = head.split_once(':')?;
    let id = |s: &str| s.parse::<Id>().ok();
    Some(match k {
        "clip" | "title" | "generator" => Obj::Clip(id(v)?),
        "node" => {
            let (c, n) = v.split_once('/')?;
            Obj::Node(id(c)?, id(n)?)
        }
        "comp" => {
            let (c, n) = v.split_once('/')?;
            Obj::CompNode(id(c)?, id(n)?)
        }
        "fx" => Obj::Fx(0, id(v)?),
        "bus" => Obj::Bus(id(v)?),
        "send" => Obj::Send(id(v)?),
        "group" => Obj::Group(id(v)?),
        "window" => Obj::Window(0, 0, id(v)?),
        "media" => Obj::Media(id(v)?),
        "timeline" => Obj::Timeline(id(v)?),
        "job" => Obj::Job(id(v)?),
        _ => return None,
    })
}
pub fn schema_name(s: &ParamSchema) -> &'static str {
    pn_ui::i18n::pick(s.en, s.zh)
}
/// A kind that nothing is known of: of a plug-in that is not here, what that is called.
fn plain_kind(k: &str) -> String {
    k.strip_prefix(pn_model::plug::PLUG).unwrap_or(k).to_string()
}
/// What a transition is called: one that is a composition has the name of that.
pub fn transition_name(p: &Project, t: &Transition) -> String {
    match p.comp(t.comp).filter(|_| t.comp != 0) {
        Some(g) => g.name.to_string(),
        None => schemas::transition(&t.kind).map_or_else(|| plain_kind(&t.kind), |s| schema_name(s).to_string()),
    }
}
/// What it is and what it is set to, as arguments that make it again.
pub fn transition_again(p: &Project, t: &Transition) -> serde_json::Value {
    let mut a = serde_json::json!({"type": t.kind, "align": t.align});
    if t.comp != 0 {
        (a["type"], a["template"]) = ("custom".into(), format!("comp:{}", t.comp).into())
    }
    if let Some(sc) = pn_model::transition::schema(p, t) {
        let v = t.params.to_view(sc, None);
        if v.as_object().is_some_and(|o| !o.is_empty()) {
            a["values"] = v;
        }
    }
    a
}
pub fn fx_schema(kind: &str) -> Option<&'static ParamSchema> {
    let kind = schemas::fx_preset(kind).map_or(kind, |p| p.fx());
    schemas::video_fx(kind).or_else(|| schemas::audio_fx(kind))
}
/// Parameters of an effect. Some ids name a video and an audio effect: where it is says which one it is.
pub fn effect_schema(s: &Sequence, id: Id) -> Option<&'static ParamSchema> {
    let e = find_fx(s, id)?;
    let video = s.picture_fx().chain(s.tracks().flat_map(|t| t.clips.iter()).flat_map(|c| &c.fx)).any(|x| x.id == id);
    if video { schemas::video_fx(&e.kind) } else { schemas::audio_fx(&e.kind) }.or_else(|| fx_schema(&e.kind))
}
/// What an effect is called: a composition has a name of its own (one of those that come with Pounce in the language that is spoken).
pub fn effect_name(p: &Project, e: &Effect) -> String {
    if e.kind != "comp" {
        return fx_schema(&e.kind).map_or_else(|| plain_kind(&e.kind), |s| schema_name(s).to_string());
    }
    let name = p.comp(e.comp).map_or("", |g| g.name.as_str());
    match pn_model::graphics::GRAPHICS.iter().find(|g| g.en == name) {
        Some(g) => pn_ui::i18n::pick(g.en, g.zh).to_string(),
        None => name.to_string(),
    }
}
pub fn preset_name(x: &str) -> String {
    // a name that was given, or the name of a preset of one's own
    if let Some(n) = pn_engine::library::shelf().name(x) {
        return n.to_string();
    }
    let (k, id) = x.split_once(':').unwrap_or(("", x));
    if let Some(p) = schemas::fx_preset(id).filter(|_| k == "fx") {
        return pn_ui::i18n::pick(p.en, p.zh).to_string();
    }
    let s = match k {
        "generator" | "fx" | "transition" if id.starts_with(TEMPLATE) => return id[TEMPLATE.len()..].to_string(),
        "fx" | "generator" if pn_model::graphics::graphic(id).is_some() => return pn_model::graphics::graphic(id).map_or(id.into(), |g| pn_ui::i18n::pick(g.en, g.zh).to_string()),
        "fx" => fx_schema(id),
        "afx" => schemas::audio_fx(id),
        "title" => return schemas::TITLE_PRESETS.iter().find(|t| t.id == id).map_or(id.into(), |t| pn_ui::i18n::pick(t.en, t.zh).to_string()),
        "transition" => schemas::transition(id),
        "generator" if id == "adjustment" => return pn_ui::i18n::tr("browser.adjustment").to_string(),
        "generator" => schemas::generator(id),
        "grade" => return file_stem(id).to_string(),
        _ => None,
    };
    s.map(|s| schema_name(s).to_string()).unwrap_or_else(|| id.to_string())
}
/// A template of the library, as a generator ("generator:template:Name").
pub const TEMPLATE: &str = "template:";
/// An effect of pictures: one of the table, or a graphic that is an effect of a clip.
pub fn picture_fx(id: &str) -> bool {
    schemas::video_fx(id).is_some() || id == pn_model::graphics::MAGNIFIER || id.starts_with(TEMPLATE)
}
pub fn find_fx(s: &Sequence, id: Id) -> Option<&Effect> {
    s.mix_fx()
        .chain(s.picture_fx())
        .chain(s.tracks().flat_map(|t| t.afx.iter().chain(t.clips.iter().flat_map(|c| c.fx.iter().chain(&c.afx)))))
        .find(|e| e.id == id)
}
/// "V1", "A2", "S1".
pub fn track_label(s: &Sequence, id: Id) -> Option<String> {
    let find = |l: &Vec<TrackRef>, k: char| l.iter().position(|t| t.id == id).map(|i| format!("{k}{}", i + 1));
    find(&s.video, 'V').or_else(|| find(&s.audio, 'A')).or_else(|| find(&s.subs, 'S'))
}
