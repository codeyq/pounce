//! OpenColorIO: the configuration of a project, what is in it, and a view of one of its displays as the rendering.
use super::*;
use pn_color as pc;
use pn_color::ocio::Config;
use pn_render::ocio;

/// What a configuration holds.
fn told(c: &Config, text: &str) -> Value {
    let ok = |s: &str| text.is_empty() || sys::folded(s).contains(text);
    let spaces: Vec<Value> = c
        .spaces
        .iter()
        .filter(|s| ok(&s.name) || ok(&s.family) || s.aliases.iter().any(|a| ok(a)))
        .take(400)
        .map(|s| {
            let mut o = json!({"name": s.name});
            for (k, v) in [("family", &s.family), ("encoding", &s.encoding)] {
                if !v.is_empty() {
                    o[k] = json!(v)
                }
            }
            if !s.aliases.is_empty() {
                o["aliases"] = json!(s.aliases)
            }
            if s.data {
                o["data"] = json!(true)
            }
            if s.display {
                o["display_referred"] = json!(true)
            }
            if c.inactive.contains(&s.name) {
                o["inactive"] = json!(true)
            }
            o
        })
        .collect();
    let displays: Vec<Value> = c
        .shown_displays()
        .iter()
        .map(|d| {
            let views = c.shown_views(d);
            let out = views.iter().find_map(|v| ocio::shown_in(c, &d.name, &v.name));
            json!({"name": d.name, "output": out, "views": views.iter().map(|v| if v.looks.is_empty() { json!(v.name) } else { json!({"name": v.name, "looks": v.looks}) }).collect::<Vec<_>>()})
        })
        .collect();
    json!({
        "version": format!("{}.{}", c.version.0, c.version.1), "name": c.name, "roles": c.roles, "displays": displays,
        "looks": c.looks.iter().map(|l| json!({"name": l.name, "space": l.space})).collect::<Vec<_>>(),
        "spaces": spaces, "spaces_in_all": c.spaces.len(), "aces_interchange": c.interchange(),
    })
}
pub(super) fn run(app: &App, a: &Args) -> Result<Out> {
    let p = app.project();
    let now = |p: &Project| json!({"config": p.color.ocio, "display": p.color.ocio_display, "view": p.color.ocio_view, "looks": p.color.ocio_looks, "renders": p.color.drt == "ocio"});
    let text = sys::folded(a.str("text").unwrap_or(""));
    let given = a.str("config");
    let (display, view, looks) = (a.str("display"), a.str("view"), a.str("looks"));
    if given == Some("") {
        ensure!(display.is_none() && view.is_none() && looks.is_none(), "config \"\" takes the configuration away: display, view and looks are of one");
        let (_, info) = app.mutate(a, "OpenColorIO", |p| {
            let c = &mut p.color;
            (c.ocio, c.ocio_display, c.ocio_view, c.ocio_looks) = Default::default();
            if c.drt == "ocio" {
                c.drt = ColorSettings::default().drt
            }
            Ok(())
        })?;
        return Ok(with(info, json!({"ocio": now(&app.project())})).into());
    }
    let path = match given {
        // (one that OpenColorIO has built in is named, never a file)
        Some(s) if s.trim().starts_with(pc::ocio::configs::SCHEME) => {
            pc::ocio::configs::named(s.trim())?;
            s.trim().to_string()
        }
        Some(s) => {
            let f = abs_path(s);
            // (a folder that holds one is meant, too)
            let f = if f.is_dir() { f.join("config.ocio") } else { f };
            ensure!(f.is_file(), "there is no file {}", f.display());
            f.to_string_lossy().into_owned()
        }
        None => p.color.ocio.clone(),
    };
    if path.is_empty() {
        ensure!(display.is_none() && view.is_none() && looks.is_none(), "the project has no OpenColorIO configuration: give config, the file config.ocio, an archive .ocioz or ocio://default");
        return Ok(json!({"ocio": now(&p)}).into());
    }
    if given.is_some() {
        ocio::look_again()
    }
    let c = ocio::config(&path)?;
    let mut o = json!({"contains": told(&c, &text)});
    // (where it reads a file otherwise than before, that is said)
    let moved = c.moved_by_search_path();
    if !moved.is_empty() {
        o["read_otherwise"] = json!({"note": "the configuration has a search path: its files are read from it alone, as OpenColorIO does; before, Pounce read a file of the same name beside the configuration first, so pictures of before may look otherwise", "files": moved.iter().map(|(n, now, was)| json!({"name": n, "now": now, "before": was})).collect::<Vec<_>>()});
    }
    if given.is_none() && display.is_none() && view.is_none() && looks.is_none() {
        o["ocio"] = now(&p);
        return Ok(o.into());
    }
    // the view: of the display, or the first one it offers
    let mut picked = None;
    if display.is_some() || view.is_some() || looks.is_some() {
        let d = match display {
            Some(d) => d.to_string(),
            None if !p.color.ocio_display.is_empty() && given.is_none() => p.color.ocio_display.clone(),
            None => c.shown_displays().first().map(|d| d.name.clone()).context("the configuration has no display")?,
        };
        let of = c.displays.iter().find(|x| x.name.eq_ignore_ascii_case(&d)).with_context(|| format!("the configuration has no display '{d}'; it has {}", c.displays.iter().map(|d| d.name.as_str()).collect::<Vec<_>>().join(", ")))?;
        let v = match view {
            Some(v) => v.to_string(),
            None if display.is_none() && !p.color.ocio_view.is_empty() && given.is_none() => p.color.ocio_view.clone(),
            None => c.shown_views(of).first().map(|v| v.name.clone()).with_context(|| format!("the display '{d}' has no view"))?,
        };
        let (d, v) = {
            let (d, v) = c.view(&d, &v)?;
            (d.name.clone(), v.name.clone())
        };
        let out = ocio::shown_in(&c, &d, &v).with_context(|| format!("which colour space the display '{d}' is cannot be told: name it like one (sRGB, Rec.709, Display P3, Rec.2100-PQ), or give the configuration the role cie_xyz_d65_interchange"))?;
        picked = Some((d, v, looks.map(str::to_string), out))
    }
    let (_, info) = app.mutate(a, "OpenColorIO", |p| {
        if given.is_some() && p.color.ocio != path {
            p.color.ocio = path.clone();
            (p.color.ocio_display, p.color.ocio_view, p.color.ocio_looks) = Default::default();
            if p.color.drt == "ocio" && picked.is_none() {
                p.color.drt = ColorSettings::default().drt
            }
        }
        if let Some((d, v, l, out)) = &picked {
            let same = (&p.color.ocio_display, &p.color.ocio_view) == (d, v);
            let looks = l.clone().unwrap_or(if same { p.color.ocio_looks.clone() } else { String::new() });
            (p.color.ocio_display, p.color.ocio_view, p.color.ocio_looks) = (d.clone(), v.clone(), looks);
            p.color.drt = "ocio".into();
            if pc::find_space(&p.color.output).map(|s| s.id) != Some(out) {
                super::color::set_output(&mut p.color, out.to_string(), false);
                crate::value::warn(format!("output is {} now: what the view is made for", pc::find_space(out).map_or(*out, |d| d.name)))
            }
            // it can be drawn
            ocio::view(&p.color, pc::space(&p.color.working).gamut, pc::space(out))?.rows();
        }
        Ok(())
    })?;
    o["ocio"] = now(&app.project());
    Ok(with(info, o).into())
}
