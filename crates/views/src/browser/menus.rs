//! Context menus of the browser (G-24): verbs with reasons, then what the kind can do.
use super::catalog::{bin_name, smart};
use super::{apply, colour};
use crate::favourites;
use crate::objects::*;
use crate::session::Session;
use crate::verbs::media;
use pn_model::*;
use pn_ui::prelude::*;
use serde_json::json;

/// Menu of an object of the browser; of the selection when the object is part of it.
pub fn menu(ui: &Ui, s: &Session, o: Option<&Obj>) -> Menu {
    let Some(o) = o else {
        if matches!(kind_shown(ui), Some("effects" | "transitions" | "titles" | "generators")) {
            return Menu::new().cmd("object.paste").item("luts.restore", tr("browser.restore_presets").text).item("preset.import", tr("browser.presets_import").text).icon("import");
        }
        if s.sel.iter().next().is_some_and(|o| matches!(o, Obj::Lut(_))) || matches!(kind_shown(ui), Some("looks")) {
            // (colour spaces are of footage)
            let m = Menu::new().cmd("lut.import");
            let m = if s.page == crate::session::Page::Photo { m } else { m.cmd("space.import") };
            return m.item("luts.restore", tr("browser.restore_luts").text).cmd("media.refresh");
        }
        return Menu::new().cmd("media.import").cmd("bin.import").cmd("bin.new").cmd("timeline.new").sep().cmd("object.paste").cmd("media.refresh");
    };
    let v: Vec<Obj> = if s.sel.contains(o) { s.sel.to_vec() } else { vec![o.clone()] };
    let name = match v.as_slice() {
        [x] => match x {
            Obj::Bin(i) => bin_name(&s.f.p, None, *i),
            x => apply::name(s, x),
        },
        v => trf("browser.n_items", &[("n", &v.len().to_string())]),
    };
    let addr = if v.len() == 1 { s.addr(o) } else { String::new() };
    let avail = |id: &str| media::available(s, id, &v);
    crate::kinds::menu(ui, s, o, &name, &addr, &avail, extra(ui, s, o, &v))
}
/// Tab of the browser that is shown.
fn kind_shown(ui: &Ui) -> Option<&str> {
    ui.persist.get("browser/tab")
}
fn rating() -> Menu {
    let mut m = Menu::new();
    for n in (1..=5).rev() {
        m = m.item(&format!("rate.{n}"), "★".repeat(n));
    }
    m.item("rate.0", tr("browser.unrated").text).sep().item("rate.-1", tr("browser.reject").text).icon("reject")
}
fn bins(s: &Session) -> Menu {
    // a list, not calls inside of calls: bins may lie inside each other as deep as they like; what is deeper than a menu is wide is not set in further
    let mut inside: std::collections::HashMap<pn_base::Id, Vec<&Bin>> = Default::default();
    s.f.p.bins.iter().filter(|b| b.query.is_empty() && !b.trash).for_each(|b| inside.entry(b.parent).or_default().push(b));
    inside.values_mut().for_each(|v| v.sort_by(|a, b| pn_engine::files::natural_cmp(&b.name, &a.name)));
    let mut m = Menu::new().item("bin.0", tr("browser.main_bin").text).icon("project");
    let of = |parent: pn_base::Id, depth: usize| inside.get(&parent).into_iter().flatten().map(move |b| (*b, depth)).collect::<Vec<_>>();
    let mut todo = of(0, 1);
    while let Some((b, depth)) = todo.pop() {
        m = m.item(&format!("bin.{}", b.id), format!("{}{}", "\u{2003}".repeat(depth.min(16)), b.name)).icon("bin");
        todo.extend(of(b.id, depth + 1));
    }
    m
}
fn extra(ui: &Ui, s: &Session, o: &Obj, v: &[Obj]) -> Menu {
    match o {
        Obj::Media(i) => {
            let m = s.f.p.media.get(i);
            let video = m.is_some_and(|m| m.info.has_video());
            let cur = m.map_or(0, |m| m.rating);
            let mut r = rating();
            for x in &mut r.items {
                if x.id == format!("rate.{cur}") {
                    x.checked = Some(true);
                }
            }
            let e = crate::menus::media_items(ui, s, *i, r, bins(s));
            let e = if video { e.item("colour", tr("browser.colour_of").text).icon("color_pipeline") } else { e };
            if media::trashed(&s.f.p, o) { e.sep().item("restore", tr("browser.restore").text).icon("undo") } else { e }
        }
        Obj::Bin(i) => {
            let p = &s.f.p;
            let own = p.bins.iter().find(|b| b.id == *i);
            if own.is_some_and(|b| b.trash) {
                return Menu::new().item("trash.empty", tr("browser.empty_trash").text).destructive();
            }
            let has = crate::kinds::offered(s, o);
            let e = Menu::new().cmds(&["media.import", "media.photos", "bin.import", "bin.new", "timeline.new", "timeline.byName", "timeline.byTimecode"]).sep().cmd("media.refresh");
            let e = if has.contains(&"media.autoBins") { e.cmd("media.autoBins") } else { e };
            let e = if smart::is(*i) && *i != smart::ROOT { e } else { e.item("smart.new", tr("browser.new_smart").text).icon("smart_bin") };
            let e = if media::trashed(p, o) { e.item("restore", tr("browser.restore").text).icon("undo") } else { e };
            let e = if has.contains(&"bin.save") { e.cmd("bin.save") } else { e };
            let e = if has.contains(&"bin.window") { e.cmd("bin.window") } else { e };
            let e = e.sub(tr("menu.reel").text, crate::menus::reel_items());
            if own.is_some() { e.sub(format!("{}##label", ui.cmds.label("object.label")), Menu::new().labels()) } else { e }
        }
        Obj::Timeline(_) if media::trashed(&s.f.p, o) => Menu::new().item("restore", tr("browser.restore").text).icon("undo"),
        Obj::Timeline(i) => crate::menus::timeline_items(s, *i).sub(format!("{}##move", tr("browser.move")), bins(s)),
        Obj::File(f) => {
            let fav = media::favourites(ui).iter().any(|x| *x == **f);
            // (of pictures, and of the folders they lie in)
            let pictures = v.iter().any(|o| matches!(o, Obj::File(f) if std::path::Path::new(&**f).is_dir() || pn_engine::import::IMAGE_EXT.contains(&pn_base::file_ext(f).as_str())));
            let e = Menu::new().cmd("media.import");
            let e = if pictures { e.cmd("media.importSequence") } else { e };
            let e = e.cmds(&["media.ingest", "media.ingestCard", "media.verifyCopies"]).sep();
            // of a volume
            let e = match crate::verbs::eject::volume(s, f) {
                Some(v) => e.item("eject", tr("eject").text).icon("eject").unavailable(crate::verbs::eject::reason(s, &v)),
                None => e,
            };
            let e = if fav { e.item("place.remove", tr("browser.place_remove").text) } else { e.item("place.add", tr("browser.place_add").text).icon("star") };
            let e = if super::files::imported(s, f).is_some() { e.item("in_pool", ui.cmds.label("go.reveal")).icon("reveal") } else { e };
            e.cmd("media.show").cmd("media.refresh")
        }
        Obj::Lut(p) => {
            let n = favourites::number(ui, s, o);
            let mut f = Menu::new();
            for k in 1..=9 {
                f = f.item(&format!("number.{k}"), format!("⇧{k}")).checked(n == Some(k));
            }
            let f = f.sep().item("number.0", tr("colour.none").text).checked(n.is_none());
            let e = Menu::new().item("apply", tr("browser.apply").text);
            // (for photos it is a look: what is done with files of LUTs and with colour spaces is for film)
            if s.page == crate::session::Page::Photo {
                return e.sub(format!("{}##fav", tr("browser.number")), f).item("star", star_text(ui, v)).icon("star").cmd("media.show");
            }
            let e = if apply::camera_lut(s, p).is_some() { e.item("rule", tr("browser.for_camera").text).icon("camera") } else { e };
            e.sub(format!("{}##fav", tr("browser.number")), f).item("star", star_text(ui, v)).icon("star").cmd("media.show").cmds(&["lut.convert", "lut.import", "space.import", "space.adopt", "space.keep"])
        }
        Obj::Preset(p) => {
            let e = Menu::new().item("apply", tr("browser.apply").text).item("star", star_text(ui, v)).icon("star");
            let shelf = pn_engine::library::shelf();
            match shelf.own(p) {
                Some(o) if o.delivered.is_some() => e,
                Some(o) => {
                    let on = shelf.default_of(&o.base_key()).is_some_and(|d| d.id == o.id);
                    // an effect can start with it; a stack is no beginning of one
                    let e = match matches!(o.kind.as_str(), "fx" | "afx") && o.parts.is_empty() {
                        true => e.item("preset.default", tr("browser.preset_default").text).checked(on),
                        false => e,
                    };
                    e.item("preset.export", tr("browser.presets_export").text).icon("export")
                }
                None => match shelf.default_of(p) {
                    Some(_) => e.item("preset.delivered", tr("browser.preset_delivered").text),
                    None => e,
                },
            }
        }
        // the same as on the timeline
        Obj::Clip(i) => crate::menus::clip_items(ui, s, *i),
        Obj::Marker(_) => crate::menus::marker_items(ui),
        Obj::Still(_) => Menu::new().item("apply", tr("browser.apply").text).item("star", star_text(ui, v)).icon("star").cmds(&["still.show", "grade.match"]),
        _ => Menu::new(),
    }
}
fn star_text(ui: &Ui, v: &[Obj]) -> &'static str {
    let all = apply::starred(ui);
    let on = v.iter().filter_map(apply::key_of).any(|k| all.contains(&k));
    tr(if on { "browser.unstar" } else { "browser.star" }).text
}
/// What was chosen in such a menu.
pub fn run(ui: &mut Ui, s: &mut Session, o: Option<&Obj>, id: &str) {
    let v: Vec<Obj> = match o {
        Some(o) if !s.sel.contains(o) => vec![o.clone()],
        _ => s.sel.to_vec(),
    };
    if let Some(Obj::Clip(c)) = o {
        if crate::menus::clip_choice(s, ui, *c, id) {
            return;
        }
    }
    if id.starts_with("object.") {
        return media::object(s, ui, id);
    }
    if let Some(l) = id.strip_prefix("label.") {
        return media::label(s, ui, l);
    }
    if let Some(n) = id.strip_prefix("rate.").and_then(|n| n.parse().ok()) {
        return media::rate(s, ui, n);
    }
    if let Some(b) = id.strip_prefix("bin.").and_then(|n| n.parse().ok()) {
        return super::pool::move_to(s, ui, &v, b);
    }
    if let Some(n) = id.strip_prefix("number.").and_then(|n| n.parse::<usize>().ok()) {
        if let Some(o) = v.first() {
            match n {
                0 => {
                    if let Some(k) = favourites::number(ui, s, o) {
                        favourites::set(ui, s, k, None);
                    }
                }
                n => favourites::set(ui, s, n, Some(o)),
            }
        }
        return;
    }
    match (id, v.first()) {
        ("colour", _) => ui.post(super::pool::ShowColour(s.ids(Kind::Media))),
        ("restore", Some(_)) => {
            let a: Vec<String> = v.iter().map(|o| s.addr(o)).collect();
            s.run(ui, "media_set", json!({"op": "restore", "ids": a, "label": tr("browser.restore").text}));
        }
        ("luts.restore", _) => {
            media::background(s, ui, tr("browser.restore_luts").text, "lut", "library", json!({"op": "restore"}));
        }
        ("trash.empty", _) => media::empty_trash(s, ui),
        ("smart.new", _) => {
            let label = tr("browser.new_smart").text;
            let q = ui.persist.get("browser/pool/last_search").filter(|x| !x.is_empty()).unwrap_or("rating:>3").to_string();
            let name = q.clone();
            if let Some(b) = s.run(ui, "media_set", json!({"op": "bin_create", "name": name, "query": q, "label": label})).and_then(|o| o.json["bin"].as_u64()) {
                media::name_it(s, ui, Obj::Bin(b));
            }
        }
        ("eject", Some(Obj::File(f))) => {
            if let Some(v) = crate::verbs::eject::volume(s, f) {
                crate::verbs::eject::eject(s, ui, &v);
            }
        }
        ("place.add", Some(Obj::File(f))) => media::add_favourite(ui, f),
        ("place.remove", Some(Obj::File(f))) => media::remove_favourite(ui, f),
        ("in_pool", Some(Obj::File(f))) => {
            if let Some(m) = super::files::imported(s, f) {
                media::reveal(s, ui, Obj::Media(m));
            }
        }
        ("preset.default" | "preset.delivered", Some(Obj::Preset(p))) => {
            // the one that is the default already: as delivered again
            let shelf = pn_engine::library::shelf();
            let key = match shelf.own(p) {
                Some(o) if shelf.default_of(&o.base_key()).is_some_and(|d| d.id == o.id) => o.base_key(),
                _ => p.to_string(),
            };
            media::library(s, ui, json!({"op": "default", "keys": [key]}));
        }
        ("preset.export", _) => {
            let keys: Vec<String> = v.iter().filter_map(|o| if let Obj::Preset(p) = o { p.starts_with("own:").then(|| p.to_string()) } else { None }).collect();
            super::preset_files::export(s, ui, keys);
        }
        ("preset.import", _) => super::preset_files::import(s, ui),
        ("apply", Some(o)) => apply::open(s, ui, &o.clone()),
        ("star", _) => {
            for o in &v {
                apply::star(ui, o);
            }
        }
        ("rule", Some(Obj::Lut(p))) => {
            if let Some(space) = apply::camera_lut(s, p) {
                let label = format!("{} · {}", colour::lut_name(p), pn_engine::looks::short_space(&space));
                s.run(ui, "color_manage", json!({"op": "rule_set", "match": space, "mode": "lut", "lut": &**p, "lut_input": "auto", "label": label}));
            }
        }
        _ => {}
    }
}
