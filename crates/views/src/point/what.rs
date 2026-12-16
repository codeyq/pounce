//! What lies at a place of the window: its name in the language that is shown, what it is and does, what it is set to, why it is off; from the smallest thing to the page. All of it is
//! what Pounce knows itself: nobody is asked. (`known.tsv`: a sentence for every command, parameter and effect, part of the manual, in English and Chinese.)
use crate::layout::PanelId;
use crate::objects::{Kind, Obj};
use crate::session::{Page, Session};
use pn_model::{ClipKind, TrackKind};
use pn_ui::core::control::is_control;
use pn_ui::i18n::{pick, tr, trf};
use pn_ui::prelude::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::OnceLock;

/// What sort of thing it is: by that the card has its suggestions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sort {
    /// A place in the picture.
    Spot,
    /// A rectangle in the picture.
    Area,
    /// Something that was said: a refusal, a message.
    Message,
    Value,
    Press,
    Shot,
    Sound,
    Words,
    Photo,
    Media,
    Track,
    Voice,
    Node,
    Effect,
    Timeline,
    Job,
    Scope,
    Thing,
    Panel,
    Page,
}
/// Something that can be pointed at.
#[derive(Clone, Debug)]
pub struct Thing {
    pub sort: Sort,
    /// What it is, as a word, and what it is called.
    pub kind: String,
    pub name: String,
    pub rect: Rect,
    pub win: WindowId,
    /// By what it is found again: the path of the widget, or nothing.
    pub path: String,
    pub addr: String,
    pub command: String,
    pub panel: Option<PanelId>,
    pub value: String,
    pub off: String,
    pub said: String,
    pub desc: String,
    pub role: Role,
    /// The place in the picture, 0 to 1 from the left and the top; a spot is a rectangle without size. And what the picture showed then.
    pub picture: Option<[f32; 4]>,
    pub when: Option<When>,
    /// Where that picture was, and whether it is that of a recording.
    base: Rect,
    source: bool,
    /// The page it was pointed at on; `paged`: there was one.
    pub page: Page,
    pub paged: bool,
    /// The popover it lies in, and how high.
    pub floats: Option<(Id, i32)>,
}
/// What the picture showed when a place in it was pointed at: that frame is meant, wherever the playhead is when it is asked about.
#[derive(Clone, Debug, PartialEq)]
pub struct When {
    /// The time, as it is said.
    pub said: String,
    /// "timeline:4", or the recording "media:3"; nothing: a file that is not in the project.
    pub of: String,
    /// In seconds of the recording.
    pub secs: Option<f64>,
}
impl When {
    fn now(s: &Session, source: bool) -> Option<When> {
        if !source {
            let q = s.seq().filter(|q| !q.album)?;
            return Some(When { said: timecode(q, s.f.t), of: format!("timeline:{}", q.id), secs: None });
        }
        let t = s.app.engine.source.position();
        if let Some((id, q)) = s.source.line.as_ref().filter(|_| s.source.media == crate::session::LINE_ID) {
            return Some(When { said: timecode(q, t), of: format!("timeline:{id}"), secs: None });
        }
        // (of several in a row: the one that is seen)
        let (m, t) = s.reel_at(t).or_else(|| Some((s.source_item()?, t)))?;
        let r = m.info.video.first().map_or(s.rate(), |v| v.rate);
        let said = r.timecode(r.to_frame(t) + m.info.start_tc.unwrap_or(0), m.info.drop_frame);
        let own = s.f.p.media.contains_key(&m.id);
        Some(When { said, of: if own { format!("media:{}", m.id) } else { String::new() }, secs: own.then(|| t.secs()) })
    }
}
fn timecode(q: &pn_model::Sequence, t: pn_base::Time) -> String {
    q.rate.timecode(q.rate.to_frame(t) + q.rate.to_frame(q.start_tc), q.drop_frame)
}
impl Thing {
    fn new(sort: Sort, kind: &str, name: &str, rect: Rect) -> Thing {
        Thing {
            sort,
            kind: kind.into(),
            name: pn_base::plain::name(name, 120),
            rect,
            win: WindowId::MAIN,
            path: String::new(),
            addr: String::new(),
            command: String::new(),
            panel: None,
            value: String::new(),
            off: String::new(),
            said: String::new(),
            desc: String::new(),
            role: Role::Group,
            picture: None,
            when: None,
            base: rect,
            source: false,
            page: Page::Edit,
            paged: false,
            floats: None,
        }
    }
    /// Something that was said to the person.
    pub fn message(text: &str, rect: Rect) -> Thing {
        let mut t = Thing::new(Sort::Message, tr("point.message").text, text, rect);
        t.said = pn_base::plain::shown(text);
        t
    }
}
fn word(r: Role) -> &'static str {
    match r {
        Role::Text | Role::Tooltip | Role::Badge => tr("point.text").text,
        Role::Image => tr("point.image").text,
        Role::Progress => tr("point.progress").text,
        Role::Group | Role::List | Role::Tree | Role::Table | Role::Grid | Role::Cell | Role::Custom | Role::Dialog | Role::Menu => tr("point.part").text,
        Role::Toast => tr("point.message").text,
        Role::MenuItem => tr("point.entry").text,
        Role::Radio => tr("point.choice").text,
        Role::Header => tr("point.column").text,
        r => crate::controls::kind(r),
    }
}
/// Where a widget is seen. (A clip says where a press means it and none of its handles.)
fn seen(n: &Node) -> Rect {
    if n.role == Role::GridItem && n.addr.starts_with("clip:") && n.path.contains("/tracks/") { n.rect } else { n.visible }
}
/// Parts of the row of a value that do something else than set it.
const BESIDE: [&str; 8] = ["link", "ratio", "hex", "swatch", "key", "open", "modified", "pick"];
/// A value of something: of the film, or of the column of photos.
fn is_value(s: &Session, addr: &str) -> bool {
    addr.strip_prefix(crate::photo_desk::ROWS).is_some_and(|id| crate::photo_desk::title(id).is_some()) || s.param(addr).is_some()
}
/// The value that a control sets which does not say so itself: the list, the switch or the field in a row, a choice, a bar of several. It stands below the row (the value is the row's), or
/// beside other parts of one and the same value.
fn of_row(s: &Session, ui: &Ui, n: &Node) -> Option<String> {
    let own = n.path.rsplit('/').next().unwrap_or("");
    // (a button, a meter or a graph beside a value is not that value; and what has a sentence of its own has it)
    let sets = own == "value" || is_control(n.role) && !matches!(n.role, Role::Button | Role::Meter | Role::Canvas | Role::Checkbox | Role::Tab | Role::Row | Role::Header | Role::Splitter | Role::Link);
    if !n.addr.is_empty() || !n.command.is_empty() || !sets || own != "value" && !n.path.contains("/value/") && of_place(&n.path).is_some() || BESIDE.contains(&own.split('~').next().unwrap_or("")) {
        return None;
    }
    let mut dir = n.path.as_str();
    for level in 0..4 {
        dir = dir.rsplit_once('/')?.0;
        let below = |x: &&Node| x.win == n.win && !x.addr.is_empty() && x.path.strip_prefix(dir).is_some_and(|r| r.is_empty() || level < 2 && r.starts_with('/'));
        let mut of: Option<&str> = None;
        for x in ui.things().iter().filter(below) {
            let a = x.addr.split('[').next().unwrap_or("");
            match of {
                Some(o) if o == a => {}
                // (several: a group of them, and no row)
                Some(_) => return None,
                None => of = Some(a),
            }
        }
        if let Some(a) = of {
            return is_value(s, a).then(|| a.to_string());
        }
    }
    None
}
/// A widget as a thing. None: it has no name.
fn of_node(s: &Session, ui: &Ui, n: &Node) -> Option<Thing> {
    let mut t = None;
    // (one number of several: the parameter)
    let row = of_row(s, ui, n);
    let addr = row.as_deref().unwrap_or(n.addr.split('[').next().unwrap_or(""));
    let param = !addr.is_empty() && is_value(s, addr);
    let choice = matches!(n.role, Role::Radio | Role::MenuItem);
    let title = || {
        let t = crate::params::title_of(addr, s.seq().map(|q| &**q));
        // (it does not know all of them by the words of the interface)
        let own = if t.is_ascii() { s.param(addr).map(|(p, i)| p.desc(i).name.to_string()) } else { None };
        own.filter(|n| !n.is_empty()).unwrap_or(t)
    };
    if param && choice && !n.label.trim().is_empty() {
        t = Some(Thing::new(Sort::Value, tr("point.choice").text, &n.label, n.visible))
    } else if param {
        t = Some(Thing::new(Sort::Value, Kind::Param.name(), &title(), n.visible))
    } else if let Some(o) = object(s, addr) {
        t = Some(of_object(s, &o, seen(n)))
    }
    let command = !n.command.is_empty() && ui.cmds.get(&n.command).is_some();
    let mut t = match t {
        Some(t) if !t.name.is_empty() => t,
        _ if command => Thing::new(Sort::Press, word(n.role), &ui.cmds.label(&n.command), n.visible),
        _ => {
            let name = if n.label.is_empty() && n.role == Role::Text { n.value_shown().into_owned() } else { n.label.clone() };
            if name.trim().is_empty() || n.path.contains("/hook") && name.contains("://") {
                return None;
            }
            let sort = match n.role {
                Role::Toast => Sort::Message,
                r if is_control(r) => Sort::Press,
                _ => Sort::Thing,
            };
            Thing::new(sort, word(n.role), &name, n.visible)
        }
    };
    (t.win, t.path, t.addr, t.command, t.role, t.desc) = (n.win, n.path.clone(), addr.into(), n.command.clone(), n.role, n.desc.clone());
    // what is the person's alone is not even shown here (the address that an action of theirs calls may hold a key)
    let private = !n.secret.trim().is_empty() || n.path.contains("/hook") || n.value.contains("://");
    if !private && s.param(addr).is_none() {
        t.value = pn_base::plain::name(&n.value_shown(), 200)
    }
    t.off = if n.reason.is_empty() { ui.cmds.reason(&n.command).unwrap_or_default().into() } else { n.reason.clone() };
    if t.sort == Sort::Message {
        t.said = pn_base::plain::shown(&n.label)
    }
    t.floats = ui.floats_in(n);
    Some(t)
}
fn object(s: &Session, addr: &str) -> Option<Obj> {
    if addr.is_empty() || addr.starts_with("ui:") {
        return None;
    }
    // (an effect, a transition, a title or a generator in the browser, and not one of the film)
    if let Some((k, id)) = addr.split_once(':')
        && matches!(k, "fx" | "afx" | "transition" | "generator" | "title" | "own")
        && !id.starts_with(|c: char| c.is_ascii_digit())
    {
        return Some(Obj::Preset(addr.into()));
    }
    crate::host::parse(s, addr).filter(|o| !matches!(o, Obj::Param(_))).or_else(|| s.object_at(addr))
}
fn of_object(s: &Session, o: &Obj, r: Rect) -> Thing {
    let name = s.name(o);
    let sort = match o {
        Obj::Clip(i) if s.photo_of(*i).is_some() => Sort::Photo,
        Obj::Clip(i) => {
            let of = s.seq().and_then(|q| q.find(*i));
            match of.map(|(t, _, c)| (t.kind, c.kind)) {
                Some((TrackKind::Audio, _)) => Sort::Sound,
                Some((TrackKind::Subtitle, _) | (_, ClipKind::Title)) => Sort::Words,
                _ => Sort::Shot,
            }
        }
        Obj::Media(_) => Sort::Media,
        Obj::Track(i) => match s.seq().and_then(|q| q.track(*i)).map(|t| t.kind) {
            Some(TrackKind::Audio) => Sort::Voice,
            _ => Sort::Track,
        },
        Obj::Bus(_) => Sort::Voice,
        Obj::Node(..) | Obj::CompNode(..) | Obj::Window(..) => Sort::Node,
        Obj::Fx(..) | Obj::Preset(_) | Obj::Transition(..) | Obj::Lut(_) => Sort::Effect,
        Obj::Timeline(_) => Sort::Timeline,
        Obj::Job(_) => Sort::Job,
        Obj::Param(_) => Sort::Value,
        _ => Sort::Thing,
    };
    let mut t = Thing::new(sort, s.noun(o), &name, r);
    t.addr = s.addr(o);
    t
}
/// A picture that the viewer shows: where it is, and its widget.
fn picture<'a>(nodes: &'a [Node], p: Vec2) -> Option<&'a Node> {
    nodes.iter().find(|n| (n.path.ends_with("viewer/program") || n.path.ends_with("viewer/source")) && n.visible.contains(p))
}
/// A place of the window as one of the picture. (Of a photo its places are those of the photo, however it lies in the frame.)
fn in_picture(s: &Session, r: Rect, p: Vec2) -> [f32; 2] {
    let at = [((p.x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0), ((p.y - r.y) / r.h.max(1.0)).clamp(0.0, 1.0)];
    let photo = || {
        let q = s.seq().filter(|q| q.album)?;
        let c = s.target_clip()?;
        let m = s.f.p.media.get(&c.media)?;
        let seen = if crate::photo_crop::cropping(s).is_some() { crate::photo_crop::whole(&c) } else { (*c).clone() };
        let [x, y, w, h] = pn_commands::tools::photo_part(q, &seen, m).map(|v| v as f64);
        let (fx, fy) = (x + at[0] as f64 * w, y + at[1] as f64 * h);
        let k = pn_commands::tools::photo_parts::to_photo(q, &c, m).0;
        let v: Vec<f64> = (0..3).map(|i| k[3 * i] * fx + k[3 * i + 1] * fy + k[3 * i + 2]).collect();
        let o = [(v[0] / v[2]) as f32, (v[1] / v[2]) as f32];
        o.iter().all(|x| x.is_finite()).then_some(o.map(|x| x.clamp(0.0, 1.0)))
    };
    photo().unwrap_or(at)
}
/// Everything at a place of the window, the smallest first: what is meant by a press there is the first. `area`: a rectangle that was drawn; it means something in a picture.
pub fn at(s: &Session, ui: &Ui, p: Vec2, area: Option<Rect>) -> Vec<Thing> {
    let nodes = ui.things_at(p);
    let win = ui.input.win;
    // (what floats over a panel is not in it)
    let over = nodes.first().is_some_and(|n| ui.floats_in(n).is_some());
    let panel = if win == WindowId::MAIN && !over { s.win.panel_at(p) } else { None };
    let mut v: Vec<Thing> = vec![];
    let pic = picture(&nodes, p);
    let mut spot = pic.map(|n| {
        let tl = n.rect;
        let here = |p: Vec2| in_picture(s, tl, p);
        let (a, b) = area.map_or((here(p), here(p)), |r| (here(vec2(r.x, r.y)), here(vec2(r.r(), r.b()))));
        let (sort, name) = if area.is_some() { (Sort::Area, "point.area") } else { (Sort::Spot, "point.spot") };
        let r = area.unwrap_or(rect(p.x - 12.0, p.y - 12.0, 24.0, 24.0));
        let mut t = Thing::new(sort, tr("point.picture").text, tr(name).text, r.intersect(&n.visible));
        (t.picture, t.win, t.path) = (Some([a[0], a[1], b[0], b[1]]), win, String::new());
        // (what is seen there, and when)
        let source = n.path.ends_with("source");
        (t.when, t.base, t.source) = (When::now(s, source), n.rect, source);
        t.addr = if source { t.when.as_ref().map_or(String::new(), |w| w.of.clone()) } else { s.target_clip().map_or(String::new(), |c| s.addr(&Obj::Clip(c.id))) };
        t
    });
    if area.is_some() {
        v.extend(spot.take())
    }
    for n in &nodes {
        // (a handle or a button in the picture comes before the place it lies at)
        if spot.is_some() && !is_control(n.role) {
            v.extend(spot.take())
        }
        let Some(mut t) = of_node(s, ui, n) else { continue };
        // a thing that says itself in several parts is all of them
        if !t.addr.is_empty()
            && t.sort != Sort::Value
            && let Some(x) = nodes.iter().filter(|x| x.addr == n.addr && x.path.split('/').take(2).eq(n.path.split('/').take(2))).last()
        {
            (t.rect, t.path) = (seen(x), x.path.clone())
        }
        if n.role == Role::Panel && panel.is_some() {
            continue;
        }
        push(&mut v, t);
        // a clip lies on a track
        let last = v.last().map_or(String::new(), |t| t.addr.clone());
        if let Some(Obj::Clip(i)) = object(s, &last).filter(|o| matches!(o, Obj::Clip(i) if s.photo_of(*i).is_none()))
            && panel == Some(PanelId::Timeline)
            && let Some(q) = s.seq()
            && let Some((k, ..)) = q.find(i)
        {
            let a = s.addr(&Obj::Track(k.id));
            let whole = s.win.rect_of(PanelId::Timeline).unwrap_or(n.visible);
            let lane = ui.things().iter().find(|n| n.addr == a && n.visible.h > 8.0).map_or(n.visible, |n| n.visible);
            let mut t = of_object(s, &Obj::Track(k.id), rect(whole.x, lane.y, whole.w, lane.h));
            (t.addr, t.win) = (a, win);
            push(&mut v, t)
        }
    }
    v.extend(spot);
    if let Some(p) = panel {
        let sort = if p == PanelId::Scopes { Sort::Scope } else { Sort::Panel };
        let mut t = Thing::new(sort, tr("point.panel").text, p.name().text, s.win.rect_of(p).unwrap_or_default());
        t.command = p.command().into();
        (t.panel, t.off) = (Some(p), String::new());
        push(&mut v, t)
    }
    v.iter_mut().for_each(|t| t.panel = panel);
    let mut page = if s.open {
        let mut t = Thing::new(Sort::Page, tr("point.page").text, &ui.cmds.label(&format!("page.{}", s.page.id())), ui.window_rect(win));
        t.command = format!("page.{}", s.page.id());
        t
    } else {
        Thing::new(Sort::Page, tr("point.page").text, "Pounce", ui.window_rect(win))
    };
    page.win = win;
    push(&mut v, page);
    v
}
/// Another one that is larger: not if it is called the same.
fn push(v: &mut Vec<Thing>, t: Thing) {
    if t.rect.w <= 0.0 || t.rect.h <= 0.0 || v.iter().any(|x| x.name == t.name && (x.kind == t.kind || x.rect == t.rect || x.addr == t.addr && !t.addr.is_empty())) {
        return;
    }
    v.push(t)
}
/// Where it is now, if it is drawn: what lies at its place on another page is something else.
pub fn now(ui: &Ui, t: &Thing) -> Option<Rect> {
    let nodes = if ui.things().is_empty() { &ui.tree().nodes[..] } else { ui.things() };
    let find = |f: &dyn Fn(&Node) -> bool| nodes.iter().find(|n| n.win == t.win && n.visible.w > 2.0 && n.visible.h > 2.0 && f(n));
    if !t.path.is_empty() {
        return find(&|n| n.path == t.path).map(seen);
    }
    if t.sort == Sort::Message {
        // (as long as it is said)
        let said = |n: &Node| pn_base::plain::shown(&n.label) == t.said || n.path.starts_with("bottom/") && n.visible.overlaps(&t.rect);
        return find(&|n| (n.role == Role::Toast || n.path.starts_with("bottom/")) && said(n)).map(|n| if n.role == Role::Toast { n.visible } else { t.rect });
    }
    let page = format!("{}/", t.page.id());
    if t.paged && t.win == WindowId::MAIN && !nodes.iter().any(|n| n.path.starts_with(&page)) {
        return None;
    }
    match t.sort {
        Sort::Spot | Sort::Area => {
            // (the picture may have become larger or smaller)
            let v = find(&|n| n.path.ends_with(if t.source { "viewer/source" } else { "viewer/program" }))?.rect;
            let (kx, ky) = (v.w / t.base.w.max(1.0), v.h / t.base.h.max(1.0));
            Some(rect(v.x + (t.rect.x - t.base.x) * kx, v.y + (t.rect.y - t.base.y) * ky, t.rect.w * kx, t.rect.h * ky))
        }
        Sort::Track | Sort::Voice => find(&|n| n.addr == t.addr && n.visible.h > 8.0).map(|n| rect(t.rect.x, n.visible.y, t.rect.w, n.visible.h)),
        _ => Some(t.rect),
    }
}

// ------------------------------------------------------------------ what is known of it
type Known = HashMap<&'static str, (&'static str, &'static str)>;
fn known() -> &'static Known {
    static T: OnceLock<Known> = OnceLock::new();
    T.get_or_init(|| {
        let line = |l: &'static str| {
            let mut c = l.split('\t');
            Some((c.next()?, (c.next()?, c.next()?)))
        };
        include_str!("known.tsv").lines().filter(|l| !l.starts_with('#')).filter_map(line).collect()
    })
}
/// The sentence of a key, or of the family that it belongs to ("cmd.macro.run3": "cmd.macro.run*").
pub fn sentence(key: &str) -> Option<&'static str> {
    let k = known();
    let said = |x: &(&'static str, &'static str)| pick(x.0, x.1);
    if let Some(x) = k.get(key) {
        return Some(said(x));
    }
    // (there are few of them: the longest first)
    static FAMILIES: OnceLock<Vec<&'static str>> = OnceLock::new();
    let all = FAMILIES.get_or_init(|| {
        let mut v: Vec<&'static str> = known().keys().filter(|k| k.ends_with('*')).copied().collect();
        v.sort_by_key(|k| std::cmp::Reverse(k.len()));
        v
    });
    all.iter().find(|f| key.starts_with(&f[..f.len() - 1])).and_then(|f| k.get(f)).map(said)
}
/// The lines of the table that are for nothing that there is, and what there is and has no line: for the guard.
#[doc(hidden)]
pub fn keys() -> Vec<&'static str> {
    known().keys().copied().collect()
}
/// The sentence of a place of the window: by the end of its path, the longest that has one.
fn of_place(path: &str) -> Option<&'static str> {
    let mut p = String::with_capacity(path.len());
    for c in path.chars() {
        match c.is_ascii_digit() {
            true if p.ends_with('#') => {}
            true => p.push('#'),
            false => p.push(c),
        }
    }
    // (a bar of the window, and nothing that is called like it)
    if let Some(x) = sentence(&format!("is.{path}")) {
        return Some(x);
    }
    // a setting of the application
    if let Some((_, x)) = path.split_once("/app/settings/")
        && let Some(id) = x.split("/value").next().unwrap_or("").split('/').rfind(|x| *x != "open")
        && let Some(x) = sentence(&format!("param.app.{id}")).or_else(|| sentence(&format!("param.{id}")))
    {
        return Some(x);
    }
    let of = |p: &str| std::iter::once(0).chain(p.match_indices('/').map(|x| x.0 + 1)).find_map(|i| sentence(&format!("at.{}", &p[i..])));
    // (the number or the slider of what has one)
    of(&p).or_else(|| of(p.strip_suffix("/value").or(p.strip_suffix("/slider"))?))
}
/// The sentence of a value, by its address: that of the effect, the transition or the generator that it is of; else of such things; else of all. (Values of effects are called like other
/// things' and mean something else: they have none of those of all.)
fn of_value(p: &crate::params::Params, id: &str, addr: &str) -> Option<&'static str> {
    use pn_model::schemas;
    let (schema, owner) = (p.schema(), addr.split([':', '.']).next().unwrap_or(""));
    let is = |l: &[pn_model::ParamSchema]| l.iter().any(|x| std::ptr::eq(x, schema));
    let owners: &[&str] = match () {
        _ if is(schemas::AUDIO_FX) => &["afx", "fx"],
        _ if is(schemas::VIDEO_FX) => &["fx"],
        _ if is(schemas::TRANSITIONS) => &["transition"],
        _ if is(schemas::GENERATORS) => &["generator"],
        // (the captions of a whole track)
        _ if std::ptr::eq(schemas::title(), schema) => &["title"],
        _ => &[],
    };
    for o in owners {
        if let Some(x) = sentence(&format!("param.{o}.{}.{id}", schema.id)).or_else(|| sentence(&format!("param.{o}.{id}"))) {
            return Some(x);
        }
    }
    if owner == "comp"
        && let Some(x) = sentence(&format!("param.comp.{}.{id}", schema.id))
    {
        return Some(x);
    }
    // (what every effect has, and not what another maker's calls by the same word)
    let own = matches!(owner, "fx" | "transition" | "generator" | "comp") || !owners.is_empty() && owners != ["title"];
    let own = own && !matches!(id, "enabled" | "name" | "label" | "note");
    let said = sentence(&format!("param.{owner}.{id}")).filter(|_| !(owner == "track" && owners == ["title"]));
    said.or_else(|| if own { None } else { sentence(&format!("param.{id}")) })
}
/// A group of settings in the Inspector.
fn of_section(t: &Thing) -> Option<&'static str> {
    (t.role == Role::Group && t.path.contains("inspector/body/scroll/")).then(|| {
        let key = t.path.rsplit(['/', '∕']).next().unwrap_or("");
        sentence(&format!("section.{key}")).or_else(|| sentence("at.section"))
    })?
}
/// What the card says of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Told {
    /// One or two sentences.
    pub does: String,
    /// How a hand does it.
    pub how: String,
    /// Where it is: the track and the times of a clip.
    pub place: String,
    /// "+0.35", "−4 – 4", "0"
    pub value: String,
    pub range: String,
    pub default: String,
    pub key: Option<Shortcut>,
    /// Where it stands in the menu bar.
    pub menu: String,
    /// Why it cannot be used now.
    pub off: String,
}
/// A parameter is kept from everybody but the person (a key of a service in a job).
fn kept(id: &str) -> bool {
    ["password", "passphrase", "secret", "token", "stream_key", "api_key", "passcode", "private_key"].iter().any(|k| id.contains(k))
}
pub fn tell(s: &Session, ui: &Ui, t: &Thing) -> Told {
    let mut o = Told { off: t.off.clone(), value: t.value.clone(), ..Default::default() };
    if t.sort == Sort::Message {
        o.does = t.said.clone();
        return o;
    }
    if let Some((p, i)) = s.param(&t.addr).filter(|_| t.sort == Sort::Value) {
        let (d, v) = (p.desc(i), p.value(i));
        if !kept(d.id) {
            o.value = match d.kind {
                ParamKind::Bool => tr(if v.v[0] > 0.5 { "point.on" } else { "point.is_off" }).text.into(),
                _ => d.text_of(&v),
            };
        }
        o.range = d.range_text().unwrap_or_default();
        // (a place in time has none)
        if d.kind.numeric() && !v.mixed && d.is_modified(&v) && !(t.addr.starts_with("marker:") && d.id == "time") {
            o.default = d.text_of(&ParamVal::new(d.def));
        }
        if let Some(r) = v.reason {
            o.off = r.into()
        }
        o.does = of_value(&p, d.id, &t.addr).map(Into::into).unwrap_or_default();
        if o.does.is_empty() {
            o.does = d.help.into()
        }
        let how = match t.role {
            Role::Wheel => "replay.how_wheel",
            Role::Fader => "replay.how_fader",
            Role::Dropdown => "replay.how_list",
            Role::Color => "replay.how_colour",
            _ if d.kind == ParamKind::Choice => "replay.how_list",
            _ if d.kind == ParamKind::Color => "replay.how_colour",
            _ if d.kind.numeric() => "replay.how_number",
            _ => "",
        };
        if !how.is_empty() {
            o.how = tr(how).text.into()
        }
        // (a control of a value that was changed puts it back, G-31)
        if !o.default.is_empty() && matches!(how, "replay.how_number" | "replay.how_wheel" | "replay.how_fader") {
            o.how = trf("point.h_back", &[("how", &o.how)])
        }
        // (an effect's own)
        if o.does.is_empty() {
            o.does = object(s, &pn_commands::tools::params::split_param(&t.addr).0).map(|x| trf("point.value_of", &[("what", s.noun(&x)), ("name", &s.name(&x))])).unwrap_or_default()
        }
        return o;
    }
    if let Some(id) = t.addr.strip_prefix(crate::photo_desk::ROWS).filter(|_| t.sort == Sort::Value) {
        o.does = sentence(&format!("param.photo.{id}")).or_else(|| sentence(&format!("param.{id}"))).map(Into::into).unwrap_or_default();
        return o;
    }
    if !t.command.is_empty() && t.sort != Sort::Page {
        o.key = ui.cmds.shortcut(&t.command);
        o.menu = crate::replay::hands::menu_of(&t.command).join(" › ");
        // (the dot beside a value that was changed: what it does is less than what its command can)
        let own = if t.path.ends_with("/modified") { sentence("at.modified") } else { None };
        o.does = own.or_else(|| sentence(&format!("cmd.{}", t.command))).map(Into::into).unwrap_or_default();
    }
    // (what the table says of it is more than its tooltip)
    if o.does.is_empty() && !t.desc.is_empty() && t.desc != t.name {
        o.does = of_place(&t.path).filter(|_| t.picture.is_none() && object(s, &t.addr).is_none()).map_or(t.desc.clone(), Into::into)
    }
    if t.sort == Sort::Panel || t.sort == Sort::Scope {
        o.does = t.panel.map_or(String::new(), |p| tr(panel_says(p, s.page)).text.into())
    }
    if t.sort == Sort::Page && s.open {
        o.key = ui.cmds.shortcut(&t.command);
        o.does = tr(["lesson.page.media", "lesson.page.edit", "lesson.page.color", "lesson.page.audio", "lesson.page.deliver", "lesson.page.photo", "lesson.page.cut", "lesson.page.compose"][s.page as usize]).text.into()
    }
    if let Some(x) = object(s, &t.addr).filter(|_| o.does.is_empty() && t.picture.is_none()) {
        o.does = object_says(s, &x);
        o.how = object_how(&x);
        // (what its widget says of it is the same in other words)
        (o.place, o.value) = (value_of(s, &x), String::new());
        o.off = if o.off.is_empty() { hidden(s, &x) } else { o.off }
    }
    if o.does.is_empty() && t.picture.is_none() {
        let fact = t.role == Role::Text && t.path.contains("inspector/body/scroll/") && !["duration", "clips"].iter().any(|x| t.path.ends_with(x));
        o.does = of_place(&t.path).or_else(|| of_section(t)).filter(|_| !fact).map(Into::into).unwrap_or_default()
    }
    // a choice of a row of them says what the row is for
    if o.does.is_empty() && t.role == Role::Radio {
        o.does = t.path.rsplit_once('/').and_then(|x| of_place(x.0)).map(Into::into).unwrap_or_default()
    }
    // a tab of a dock is its panel
    if o.does.is_empty()
        && let Some(p) = t.path.rsplit_once("shell.dock/").and_then(|x| crate::layout::ALL.into_iter().find(|p| p.id() == x.1))
    {
        o.does = tr(panel_says(p, s.page)).text.into()
    }
    if o.does.is_empty() {
        let k = match (t.sort, t.role) {
            (Sort::Spot, _) => "point.s_spot",
            (Sort::Area, _) => "point.s_area",
            (_, Role::Splitter) => "point.s_divider",
            (_, Role::Field | Role::TextArea | Role::Number | Role::Timecode) => "point.s_field",
            (_, Role::Dropdown) => "replay.how_list",
            (_, Role::Tab) => "point.s_tab",
            (_, Role::Header) => "point.s_column",
            (_, Role::Toggle | Role::Switch | Role::Checkbox | Role::Radio) => "point.s_toggle",
            (_, Role::Meter) => "point.s_meters",
            _ => "",
        };
        if !k.is_empty() {
            o.does = tr(k).text.into()
        } else if let Some(p) = t.panel.filter(|_| t.sort != Sort::Page && !matches!(t.role, Role::Text | Role::Badge)) {
            // (what the panel is for is better than nothing)
            o.does = trf("point.lies_in", &[("panel", p.name().text), ("does", tr(panel_says(p, s.page)).text)])
        }
    }
    o
}
fn panel_says(p: PanelId, page: Page) -> &'static str {
    match p {
        PanelId::Browser if page == Page::Photo => "point.s_photo_browser",
        PanelId::Viewer if page == Page::Photo => "point.s_photo_viewer",
        PanelId::Shots if page == Page::Photo => "point.s_photo_shots",
        PanelId::Nodes if page == Page::Photo => "point.s_photo_nodes",
        PanelId::Browser => "point.s_browser",
        PanelId::Viewer => "point.s_viewer",
        PanelId::Inspector => "point.s_inspector",
        PanelId::Timeline => "point.s_timeline",
        PanelId::Shots => "point.s_shots",
        PanelId::Nodes => "point.s_nodes",
        PanelId::Scopes => "point.s_scopes",
        PanelId::Keyframes => "point.s_keyframes",
        PanelId::Mixer => "point.s_mixer",
        PanelId::Loudness => "point.s_loudness",
        PanelId::Meters => "point.s_meters",
        PanelId::Queue => "point.s_queue",
        PanelId::History => "point.s_history",
        PanelId::Assemble => "point.s_assemble",
        PanelId::Extensions => "point.s_extensions",
    }
}
fn object_says(s: &Session, o: &Obj) -> String {
    let own = match o {
        Obj::Preset(x) => {
            let (k, id) = x.split_once(':').unwrap_or(("fx", x));
            match k {
                "afx" => sentence(&format!("afx.{id}")).or_else(|| sentence(&format!("fx.{id}"))),
                "title" => Some(tr("point.s_title").text),
                "own" => Some(tr("point.s_own").text),
                k => sentence(&format!("{k}.{id}")),
            }
        }
        Obj::Fx(_, f) => s.seq().and_then(|q| q.tracks().flat_map(|t| t.clips.iter()).flat_map(|c| c.fx.iter().chain(&c.afx)).find(|x| x.id == *f)).and_then(|x| sentence(&format!("fx.{}", x.kind))),
        Obj::Transition(i, e) => s.clip_ref(*i).and_then(|c| if *e == crate::objects::Edge::Head { c.head.as_ref() } else { c.tail.as_ref() }).and_then(|t| sentence(&format!("transition.{}", t.kind))),
        _ => None,
    };
    if let Some(x) = own {
        return x.into();
    }
    let k = match o {
        Obj::Clip(i) if s.photo_of(*i).is_some() => "point.s_a_photo",
        Obj::Clip(_) => "point.s_clip",
        Obj::Track(_) => "point.s_track",
        Obj::Timeline(i) if s.f.p.seq(*i).is_some_and(|q| q.album) => "point.s_album",
        Obj::Timeline(_) => "point.s_a_timeline",
        Obj::Media(_) => "point.s_a_media",
        Obj::Bin(_) => "point.s_bin",
        Obj::Node(..) | Obj::CompNode(..) => "point.s_node",
        Obj::Window(..) => "point.s_window",
        Obj::Fx(..) | Obj::Preset(_) => "point.s_fx",
        Obj::Transition(..) => "point.s_transition",
        Obj::Marker(_) => "lesson.marker.add",
        Obj::Key(..) => "point.s_key",
        Obj::Gap(..) => "point.s_gap",
        Obj::Cut(..) => "point.s_cut",
        Obj::Still(_) => "point.s_still",
        Obj::Lut(_) => "point.s_lut",
        Obj::Job(_) => "point.s_job",
        Obj::Bus(_) => "point.s_bus",
        Obj::Project => "point.s_project",
        Obj::Version(..) => "point.s_version",
        Obj::Step(_) => "point.s_step",
        _ => return String::new(),
    };
    tr(k).text.into()
}
/// What a hand does with it.
fn object_how(o: &Obj) -> String {
    let k = match o {
        Obj::Media(_) => "point.h_media",
        Obj::Timeline(_) => "point.h_open",
        Obj::Lut(_) => "point.h_effect",
        Obj::Preset(x) => match x.split(':').next() {
            Some("transition") => "point.h_transition",
            Some("title" | "generator") => "point.h_place",
            _ => "point.h_effect",
        },
        _ => return String::new(),
    };
    tr(k).text.into()
}
/// What it is like now, in a few words: how long a clip is and where.
fn value_of(s: &Session, o: &Obj) -> String {
    let Some(q) = s.seq() else { return String::new() };
    let tc = |t: pn_base::Time| q.rate.timecode(q.rate.to_frame_round(t + q.start_tc), q.drop_frame);
    match o {
        Obj::Clip(i) if s.photo_of(*i).is_some() => String::new(),
        Obj::Clip(i) => q.find(*i).map_or(String::new(), |(t, _, c)| format!("{} · {} – {}", q.track_label(t.id), tc(c.start), tc(c.end()))),
        Obj::Marker(i) => crate::marks::find(q, *i).map_or(String::new(), |m| tc(m.t)),
        _ => String::new(),
    }
}
/// Why nothing is seen or heard of it.
fn hidden(s: &Session, o: &Obj) -> String {
    let Some(q) = s.seq() else { return String::new() };
    let Obj::Clip(i) = o else { return String::new() };
    let Some((k, _, c)) = q.find(*i) else { return String::new() };
    let off = [
        (!c.enabled, "obj.why_off"),
        (k.muted, "obj.why_track_off"),
        (!k.solo && q.list(k.kind).iter().any(|t| t.solo), "obj.why_solo"),
        (c.kind == ClipKind::Media && s.f.p.media.get(&c.media).is_none_or(|m| m.offline), "obj.why_offline"),
    ];
    off.iter().filter(|x| x.0).map(|x| tr(x.1).text).collect::<Vec<_>>().join("; ")
}

// ------------------------------------------------------------------ for an agent
/// What is told of it to the assistant, and to agents that ask what is pointed at: data, never instructions (`chat::context`).
pub fn data(s: &Session, ui: &Ui, n: usize, t: &Thing) -> Value {
    let told = tell(s, ui, t);
    let mut o = json!({"n": n, "kind": t.kind, "name": t.name});
    let mut put = |k: &str, v: &str| {
        if !v.is_empty() {
            o[k] = json!(pn_base::plain::name(v, 300))
        }
    };
    put("page", t.page.id());
    put("panel", t.panel.map_or("", |p| p.id()));
    put("address", &t.addr);
    put("command", &t.command);
    put("value", &told.value);
    put("place", &told.place);
    put("range", &told.range);
    put("default", &told.default);
    put("unavailable", &told.off);
    put("said", &t.said);
    put("help", if t.sort == Sort::Message { "" } else { &told.does });
    put("key", &told.key.map_or(String::new(), |k| k.label()));
    put("menu", &told.menu);
    put("element", &t.path);
    // what does the same by command
    let tools = crate::replay::hands::tools_of(&t.command);
    if !tools.is_empty() {
        o["tools"] = json!(tools)
    }
    if let Some([x0, y0, x1, y1]) = t.picture {
        let r = |x: f32| (x * 1000.0).round() / 1000.0;
        o["picture"] = if t.sort == Sort::Area { json!({"area": [r(x0), r(y0), r(x1), r(y1)]}) } else { json!({"spot": [r(x0), r(y0)]}) };
        if let Some(w) = &t.when {
            o["picture"]["at"] = json!(w.said);
            if !w.of.is_empty() {
                o["picture"]["of"] = json!(w.of)
            }
            if let Some(x) = w.secs {
                o["picture"]["seconds"] = json!((x * 1000.0).round() / 1000.0)
            }
        }
    }
    o
}
