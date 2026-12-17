//! The slider that a learnt control is (`pn_commands::control::aim` has the rule, ui-spec G-05a): found in what the Inspector shows, or the column of the Photo page, by the same
//! functions that draw it; with the same things behind it, the same way, and the same reason where it cannot be pulled.
use crate::inspector::{What, clip, fx};
use crate::objects::{Edge, Kind, Obj};
use crate::params::{Params, Table};
use crate::photo_rows;
use crate::session::{Axis, Page, Session};
use pn_base::{AnyError, Context, Result, anyhow, bail};
use pn_commands::control::Words;
use pn_commands::control::aim::{self, Aim, Chosen, Kind as Moved, Spot, To};
use pn_ui::i18n::trf;
use pn_ui::prelude::*;
use serde_json::json;

/// A row, and which of its numbers.
struct Row {
    p: Params,
    i: usize,
    comp: Option<usize>,
    /// Numbers that its slider sets together with that one.
    together: Vec<usize>,
    /// The way of its slider, where the page has another one than the parameter: from where to where.
    way: Option<(f64, f64)>,
    /// What the page calls its step, where that is another name than that of the parameter.
    label: Option<String>,
}
pub(crate) fn words(t: impl Into<String>) -> AnyError {
    Words(t.into()).into()
}
/// On the Photo page the column of the photo, elsewhere the Inspector.
fn photos(s: &Session) -> bool {
    s.page == Page::Photo
}
/// The slider that a name means now. `linked`: two numbers that can keep their ratio do (`param/ratio`).
pub(crate) fn find(s: &Session, linked: bool, name: &str, bank: usize) -> Result<(Aim, Spot)> {
    let film = || words(tr("here.film").text);
    if aim::is_strip(name) {
        // (photos have no tracks and no sound)
        if photos(s) {
            return Err(film());
        }
        let q = s.seq().context("no active timeline")?;
        let a = aim::addresses(q, &Chosen { bank, ..Default::default() }, name).map_err(|e| match name.split_once(".fx:") {
            // (by the name that the strip has here)
            Some((strip, _)) => words(trf("surface.no_effect", &[("name", &s.object_at(strip).map_or_else(|| strip.into(), |o| s.name(&o)))])),
            None => e,
        })?;
        return of_address(s, linked, &a[0]);
    }
    if !aim::is_looked(name) {
        return of_address(s, linked, name);
    }
    if photos(s) {
        return of_photo(s, linked, name);
    }
    if name.starts_with("photo.") {
        bail!("{name} is a value of the Photo page, which is not open")
    }
    let row = of_film(s, name)?.ok_or_else(|| none(s, name))?;
    finish(linked, row)
}
/// The same slider a moment later.
pub(crate) fn again(s: &Session, a: &Aim) -> Result<Spot> {
    match a.to {
        To::Balance => Ok(balance(s, a.of.first().and_then(|o| s.object_at(o))).0),
        To::Photo { .. } => {
            let id = a.of.first().and_then(|x| x.strip_prefix("clip:")?.parse().ok());
            let c = id.and_then(|i| s.clip_ref(i)).cloned().context("no such clip")?;
            let r = photo_rows::find(s, &c, &a.id).with_context(|| format!("'{}' is no parameter", a.id))?;
            Ok(of_row(&r))
        }
        To::Param => {
            let r = row_at(s, &a.key())?;
            let spot = r.p.spot(r.i, a.comp);
            Ok(a.way.map_or(spot.clone(), |(lo, hi)| Spot { lo, hi, ..spot }))
        }
    }
}
/// Where the shadows of these nodes end and their highlights begin, as one number; and whether they differ.
fn balance(s: &Session, nodes: impl IntoIterator<Item = Obj>) -> (Spot, bool) {
    let of = |o: Obj| if let Obj::Node(k, n) = s.settle(o) { s.node(k, n).and_then(|n| pn_commands::tools::photo_values::now(n, "grading_balance")) } else { None };
    let v: Vec<f64> = nodes.into_iter().map(|o| of(o).unwrap_or(0.0)).collect();
    let now = v.first().copied().unwrap_or(0.0);
    let spot = Spot { value: now, all: [now, 0.0, 0.0, 0.0], lo: -100.0, hi: 100.0, min: -100.0, max: 100.0, digits: Some(0), id: "grading_balance".into(), called: tr("photo.grading_balance").text.into(), ..Default::default() };
    (spot, v.iter().any(|x| *x != now))
}
/// The row of one address, for that thing alone.
fn row_at(s: &Session, address: &str) -> Result<Row> {
    let (o, t, id) = s.param_at(address).with_context(|| format!("'{address}' is no parameter"))?;
    // ("node:12/1" is the first node, whatever its number is)
    let o = if matches!(o, Obj::Node(..)) { s.settle(o) } else { o };
    let p = Params::table(s, std::slice::from_ref(&o), t, |d| d.id == id).with_context(|| format!("'{address}' is no parameter"))?;
    let i = p.index(&id).with_context(|| format!("'{address}' is no parameter"))?;
    Ok(Row { p, i, comp: pn_commands::tools::params::split_param(address).2, together: vec![], way: None, label: None })
}
/// A bus and a fader group by their numbers, which the window knows them by.
fn numbered(s: &Session, address: &str) -> String {
    use pn_commands::tools::params::{Target, resolve, split_param};
    let (t, ..) = split_param(address);
    let of = s.seq().filter(|_| t.starts_with("bus:") || t.starts_with("group:")).and_then(|q| resolve(&s.app, q, &t).ok());
    let id = match of {
        Some(Target::Bus(i)) => format!("bus:{i}"),
        Some(Target::Vca(i)) => format!("group:{i}"),
        _ => return address.into(),
    };
    format!("{id}{}", &address[t.len()..])
}
fn of_address(s: &Session, linked: bool, address: &str) -> Result<(Aim, Spot)> {
    let address = &*numbered(s, address);
    match row_at(s, address) {
        Ok(r) => finish(linked, r),
        // (what the window has no row for is what the command says of it)
        Err(_) => {
            let q = s.seq().context("no active timeline")?;
            Ok((Aim::one(address)?, aim::spot(&s.app, q, address, s.f.t)?))
        }
    }
}
fn finish(linked: bool, r: Row) -> Result<(Aim, Spot)> {
    if let Some(why) = r.p.reason_of(r.i) {
        return Err(words(format!("{} · {why}", r.p.step_of(r.i))));
    }
    let (d, comp) = (r.p.desc(r.i), r.comp.filter(|_| r.p.def(r.i).ty.comps() > 1));
    let mut spot = r.p.spot(r.i, comp);
    if let Some((lo, hi)) = r.way {
        (spot.lo, spot.hi) = (lo, hi)
    }
    let label = r.label.unwrap_or_else(|| r.p.step_of(r.i));
    let a = Aim { of: r.p.addresses(), id: r.p.def(r.i).id.into(), comp, to: To::Param, linked: linked && d.ratio && d.kind.comps() >= 2, sent: String::new(), together: r.together, apart: r.p.value(r.i).mixed, way: r.way, label };
    Ok((a, spot))
}
/// Why a value is not there, by the name of what is looked at (G-05).
fn none(s: &Session, name: &str) -> AnyError {
    let what = crate::surfaces::value_of_this(name).unwrap_or_else(|| name.to_string());
    match What::shown(s) {
        What::Objects(_, v) => words(trf("surface.has_none", &[("name", &s.name(&v[0])), ("what", &what)])),
        What::None => anyhow!("no clip is chosen, and none lies under the playhead"),
    }
}
/// What the Inspector shows on the pages of film, under this name. None: nothing.
fn of_film(s: &Session, name: &str) -> Result<Option<Row>> {
    let (word, rest) = name.split_once(['.', ':']).unwrap_or((name, ""));
    let (id, comp) = aim::part(name.rsplit_once('.').map_or("", |x| x.1));
    let nothing = || anyhow!("no clip is chosen, and none lies under the playhead");
    // (a medium in the viewer is what is looked at, and not the timeline behind it)
    let what = if s.axis() == Axis::Source { What::None } else { What::shown(s) };
    let row = |p: Option<Params>| p.and_then(|p| p.index(id).map(|i| Row { i, p, comp, together: vec![], way: None, label: None }));
    let (kind, objs) = match &what {
        What::Objects(k, v) => (*k, &v[..]),
        What::None => (Kind::Clip, &[][..]),
    };
    let clips = if kind == Kind::Clip { objs } else { &[] };
    let parts = clip::parts(s, clips);
    let (video, audio) = (&parts.video[..], &parts.audio[..]);
    Ok(match word {
        "node" | "window" => {
            // (the desk of the Color page is for the clip of a cut or a transition too)
            let some = if s.page == Page::Color { s.target_node().is_some() && s.axis() != Axis::Source } else { !video.is_empty() };
            if !some {
                bail!("{}", if word == "node" { "no node is chosen, and no clip with a grade lies under the playhead" } else { "no window is chosen, and the chosen node has none" })
            }
            if word == "node" {
                let of = s.target_nodes();
                let mut r = row(Params::of(s, &of, false, |d| d.id == id)).or_else(|| row(Params::own(s, &of, |d| d.id == id)));
                // (how much there is of the curves of red, green and blue, where the desk moves them as one)
                if let Some(r) = r.as_mut().filter(|r| id == "curve_mix" && r.comp.is_some_and(|c| c > 0) && s.page == Page::Color && s.win.curves_together) {
                    r.together = vec![1, 2, 3]
                }
                r
            } else {
                let of = windows(s).context("no window is chosen, and the chosen node has none")?;
                let mut r = row(Params::of(s, &of, false, |d| d.id == id)).or_else(|| row(Params::own(s, &of, |d| d.id == id)));
                // (on the desk a soft edge has one slider, as long as its sides are not set apart)
                if let Some(r) = r.as_mut().filter(|_| id == "softness" && s.page == Page::Color && !s.win.soft_apart) {
                    r.together = vec![0, 1, 2, 3]
                }
                r
            }
        }
        "comp" => {
            let node = s.sub.lead.iter().chain(s.sub.iter()).find_map(|o| if let Obj::CompNode(c, n) = o { Some((*c, *n)) } else if let Some(Obj::CompNode(c, n)) = o.parent() { Some((c, n)) } else { None });
            let node = node.or_else(|| s.target_comp().filter(|c| c.comp.output != 0).map(|c| (c.comp.id, c.comp.output)));
            let (c, n) = node.context("no node of a composition is chosen")?;
            row(Params::table(s, &[Obj::CompNode(c, n)], Table::Main, |d| d.id == id))
        }
        "transition" => {
            let end = rest.split_once('.').and_then(|(e, _)| match e { "head" => Some(Edge::Head), "tail" => Some(Edge::Tail), _ => None });
            let at = |e: Edge| -> Vec<Obj> { clips.iter().filter_map(|o| if let Obj::Clip(i) = o { s.clip_ref(*i) } else { None }).filter(|c| if e == Edge::Head { c.head.is_some() } else { c.tail.is_some() }).map(|c| Obj::Transition(c.id, e)).collect() };
            let of = match (kind, end) {
                (Kind::Transition, _) => objs.to_vec(),
                (_, Some(e)) => at(e),
                // (both ends have one: which is meant is not said)
                _ => { let (a, b) = (at(Edge::Head), at(Edge::Tail)); if a.is_empty() { b } else if b.is_empty() { a } else { vec![] } }
            };
            if of.is_empty() {
                bail!("no transition is chosen")
            }
            row(Params::table(s, &of, Table::Main, |d| d.id == id)).or_else(|| row(Params::own(s, &of, |d| d.id == id)))
        }
        _ if what == What::None => return Err(nothing()),
        "title" | "generator" => row(Params::table(s, clips, Table::Content, |d| d.id == id).filter(|p| (p.schema().id == "title") == (word == "title"))),
        "selected" => picture(s, clips, video, audio, id).or_else(|| sound(s, audio, id)).and_then(|p| row(Some(p))),
        "sound" => row(sound(s, audio, id)),
        "fx" => {
            let (kind, n) = rest.rsplit_once('.').map_or(("", 1), |(k, _)| k.split_once('#').map_or((k, 1), |(k, n)| (k, n.parse().unwrap_or(1))));
            let of = fx::of_kind(s, video, false, kind, n).or_else(|| fx::of_kind(s, audio, true, kind, n));
            let of = of.with_context(|| format!("what is chosen has no effect of the kind {kind}{}", if n > 1 { format!(" #{n}") } else { String::new() }))?;
            row(Params::table(s, &of, Table::Main, |d| d.id == id))
        }
        _ => None,
    })
}
/// The windows whose values are shown: those that are chosen of the node, else its first one.
fn windows(s: &Session) -> Option<Vec<Obj>> {
    let (k, n) = s.target_node()?;
    let v = s.window_subjects(k, n);
    if !v.is_empty() {
        return Some(v);
    }
    s.node(k, n)?.windows.first().map(|w| vec![Obj::Window(k, n, w.id)])
}
/// The rows of the picture of clips, and of what they have as clips.
fn picture(s: &Session, clips: &[Obj], video: &[Obj], audio: &[Obj], id: &str) -> Option<Params> {
    let only = video.is_empty() && clips.len() == audio.len();
    let has = |p: &Params| p.index(id).is_some();
    let own = || {
        let off = clip::without(s, clips);
        let shown = |g: &str| match g {
            "volume" => only,
            "generator" | "stabilization" => !only,
            g => matches!(g, "general" | "notes" | "retime" | "fades"),
        };
        Params::own(s, clips, |d| d.id == id && shown(d.group) && !off.contains(&d.id))
    };
    Params::table(s, video, Table::Main, |d| d.id == id).filter(has).or_else(|| own().filter(has)).or_else(|| clip::input(s, video, |d| d.id == id).filter(has))
}
/// Those of their sound.
fn sound(s: &Session, audio: &[Obj], id: &str) -> Option<Params> {
    let has = |p: &Params| p.index(id).is_some();
    Params::table(s, audio, Table::Audio, |d| d.id == id).filter(has).or_else(|| Params::own(s, audio, |d| d.id == id && matches!(d.group, "volume" | "fades")).filter(has))
}
/// What the column of the Photo page shows under this name.
fn of_photo(s: &Session, linked: bool, name: &str) -> Result<(Aim, Spot)> {
    let film = || words(tr("here.film").text);
    let photo = s.target_clip().filter(|_| s.seq().is_some_and(|q| q.album));
    let Some(c) = photo else { return Err(if name.starts_with("photo.") || name.starts_with("node.") { words(tr("photo.none").text) } else { film() }) };
    let name = &*photo_rows::same(s, &c, name);
    let (word, p) = name.split_once(['.', ':']).unwrap_or((name, ""));
    let (id, comp) = aim::part(p);
    let part = photo_rows::part(s);
    match word {
        "photo" => {
            // (the mixer is of the node: what is denser there is darker)
            if let Some((param, place)) = pn_commands::tools::photo_values::place(id) {
                let p = Params::of(s, &s.target_nodes(), false, |d| d.id == param).ok_or_else(film)?;
                let i = p.index(param).ok_or_else(film)?;
                let down = id.ends_with("_luminance");
                return finish(linked, Row { p, i, comp: Some(place), together: vec![], way: Some(if down { (100.0, -100.0) } else { (-100.0, 100.0) }), label: None });
            }
            if id == "grading_balance" {
                let nodes = s.target_nodes();
                let (spot, apart) = balance(s, nodes.clone());
                let label = crate::photo_desk::step(s, &c, crate::photo_desk::alone(s), tr("photo.grading_balance").text);
                return Ok((Aim { of: nodes.iter().map(|o| s.addr(o)).collect(), id: id.into(), to: To::Balance, apart, label, ..Default::default() }, spot));
            }
            let Some(r) = photo_rows::find(s, &c, id) else { return Err(words(trf("surface.has_none", &[("name", &c.name), ("what", &crate::surfaces::value_of_this(name).unwrap_or_default())]))) };
            let label = crate::photo_desk::step(s, &c, r.alone, r.d.name);
            if let Some(why) = r.why {
                return Err(words(format!("{label} · {why}")));
            }
            let a = Aim { of: photo_rows::ids(s, &c), id: id.into(), sent: r.edits.into(), comp: None, to: To::Photo { alone: r.alone }, apart: r.has.mixed(), label, ..Default::default() };
            Ok((a, of_row(&r)))
        }
        "node" if photo_rows::shows(id, comp, part) => {
            let way = match id {
                "mix" => Some((0.0, 2.0)),
                // (how light a wheel makes it: the number below it)
                "log_shadow" | "log_mid" | "log_high" | "offset" => Some((-crate::photo_colour::LUMINANCE as f64, crate::photo_colour::LUMINANCE as f64)),
                "qual_size" | "qual_soft" => Some((0.0, pn_commands::tools::photo_parts::WIDEST as f64)),
                _ => None,
            };
            let p = Params::of(s, &s.target_nodes(), false, |d| d.id == id).ok_or_else(film)?;
            let i = p.index(id).ok_or_else(film)?;
            // (the names that a part of a photo has for them)
            let of = s.target_node().and_then(|(k, n)| s.node(k, n)).map(crate::photo_parts::name).unwrap_or_default();
            let label = match id {
                "mix" => Some(tr("part.amount").text.to_string()),
                "qual_size" => Some(format!("{} · {of}", tr("part.width").text)),
                "qual_soft" => Some(format!("{} · {of}", tr("part.soft").text)),
                _ => None,
            };
            finish(linked, Row { p, i, comp, together: vec![], way, label })
        }
        // what a part of a photo has of a piece by one number: how soft its edge is, or how far it grows; and the same piece of the other photos
        "window" if part && (id == "matte_grow" || id == "softness") => {
            let of = windows(s).ok_or_else(film)?;
            let Some(Obj::Window(k, n, w)) = of.first() else { return Err(film()) };
            let piece = s.node(*k, *n).and_then(|x| x.windows.iter().find(|x| x.id == *w).map(|w| w.kind)).ok_or_else(film)?;
            let matte = piece == pn_model::WindowType::Matte;
            let of: Vec<Obj> = crate::photo_parts::pieces(s, *k, *n, *w).iter().filter_map(|a| s.object_at(a)).collect();
            let p = Params::of(s, &of, false, |d| d.id == id).filter(|_| matte == (id == "matte_grow")).ok_or_else(film)?;
            let i = p.index(id).ok_or_else(film)?;
            // (both halves of a gradient, the inner sides of an ellipse)
            let together = match piece {
                _ if matte => vec![],
                pn_model::WindowType::Gradient => vec![0, 1, 2, 3],
                _ => vec![0, 2],
            };
            finish(linked, Row { p, i, comp: (!matte).then_some(0), together, way: Some(if matte { (-20.0, 20.0) } else { (0.0, 1.0) }), label: Some(tr("part.edge").text.into()) })
        }
        _ => Err(film()),
    }
}
fn of_row(r: &photo_rows::Row) -> Spot {
    let (d, now) = (&r.d, r.has.now as f64);
    if let Some(l) = &r.list {
        return Spot { kind: Moved::List(l.clone()), value: now, all: [now, 0.0, 0.0, 0.0], id: r.edits.into(), called: d.name.into(), ..Default::default() }.ended();
    }
    if d.kind == ParamKind::Bool {
        let at = (now > 0.0) as u8 as f64;
        return Spot { kind: Moved::List(vec![json!(0), json!(100)]), value: at, all: [at, 0.0, 0.0, 0.0], id: r.edits.into(), called: d.name.into(), ..Default::default() }.ended();
    }
    let n = f64::from;
    Spot { digits: d.decimals, value: now, all: [now, 0.0, 0.0, 0.0], lo: n(d.smin), hi: n(d.smax), min: n(d.min), max: n(d.max), id: r.edits.into(), called: d.name.into(), ..Default::default() }
}
/// The name that a control is taught for what was pressed: the subject, and which of its numbers. An error says why none can have it.
pub(crate) fn taught(s: &Session, subject: &str, number: Option<usize>) -> std::result::Result<String, String> {
    let none = || tr("surface.no_param").text.to_string();
    let a = subject.split('@').next().unwrap_or("");
    // (a value of the photo that is no parameter of one thing has an address of the page)
    let a = if a.starts_with(crate::photo_desk::ROWS) { aim::looked_at(None, a) } else { a.to_string() };
    if a.is_empty() || a.starts_with("ui:") || !a.contains('.') || s.subject_at(&a) != Obj::Param((*a).into()) && !a.starts_with("photo.") {
        return Err(none());
    }
    let row = s.param(&a);
    let kind = row.as_ref().map(|(p, i)| p.desc(*i).kind);
    // (of several numbers the one that was pressed)
    let a = if !a.contains('[') && kind.is_some_and(|k| k.comps() > 1 && k != ParamKind::Color) { format!("{a}[{}]", number.unwrap_or(0)) } else { a };
    let mut name = aim::looked_at(s.seq().map(|q| &**q), &a);
    // (a clip is looked at, and the values of both of its transitions are there: the one at that end)
    if let (Some(("transition", r)), What::Objects(Kind::Clip, _)) = (a.split_once(':'), What::shown(s)) && let Some((e, p)) = r.split_once('.').and_then(|x| x.1.split_once('.')) {
        name = format!("transition.{e}.{p}")
    }
    aim::teachable_there(&s.app, &a).map_err(|e| {
        let e = format!("{e:#}");
        // (what is chosen from a list by its name, a font or a file, is a text to the commands)
        if kind == Some(ParamKind::Choice) && e.contains("is a text") { tr("surface.no_slider").text.to_string() } else { crate::said::told(&e) }
    })?;
    if photos(s) && let Some((word, p)) = name.split_once('.').filter(|x| x.0 != "photo") {
        let (id, comp) = aim::part(p);
        let shown = word == "node" && photo_rows::shows(id, comp, photo_rows::part(s)) || word == "window" && matches!(id, "softness" | "matte_grow");
        if !shown {
            return Err(tr("surface.no_slider").text.into());
        }
    }
    Ok(name)
}
/// The thing whose value it is stands somewhere in the window with that value: nothing has to be said of it.
pub(crate) fn seen(ui: &Ui, s: &Session, a: &Aim) -> bool {
    let Some(first) = a.of.first() else { return false };
    if a.to != To::Param || a.id == "grading_balance" {
        let own = format!("{}{}", crate::photo_desk::ROWS, a.id);
        let clip = first.strip_prefix("clip:").and_then(|i| i.parse().ok()).and_then(|i| s.clip_ref(i)).map_or(String::new(), |c| photo_rows::addr(c, &a.id));
        return ui.tree().nodes.iter().any(|n| (n.addr == own || !clip.is_empty() && n.addr == clip) && !n.visible.is_empty());
    }
    let want = format!("{first}.{}", a.id);
    let is = |addr: &str| {
        let addr = addr.split('[').next().unwrap_or("");
        addr == want || addr.ends_with(&format!(".{}", a.id)) && s.param_at(addr).zip(s.param_at(&want)).is_some_and(|(x, y)| x.0 == y.0 && x.2 == y.2)
    };
    ui.tree().nodes.iter().any(|n| !n.addr.is_empty() && !n.visible.is_empty() && is(&n.addr))
}
