//! What can be chosen about the scopes: the menu of the panel, and the same for agents (`ui_control op=scopes`).
use super::{COUNTS, KINDS, Lines, MOST, Setup, fill, keep, setup};
use crate::session::Session;
use crate::win::Second;
use pn_base::*;
use pn_render::scopes::{Scale, Scope};
use pn_ui::prelude::{Menu, Ui, tr};
use serde_json::{Value, json};

pub(super) const SCALES: [(Scale, &str, &str); 8] = [
    (Scale::Auto, "scale.auto", "scopes.scale_auto"),
    (Scale::Percent, "scale.percent", "scopes.percent"),
    (Scale::Ire, "scale.ire", "scopes.ire"),
    (Scale::Code10, "scale.code10", "scopes.code10"),
    (Scale::Code8, "scale.code8", "scopes.code8"),
    (Scale::Full10, "scale.full10", "scopes.full10"),
    (Scale::Nits, "scale.nits", "scopes.nits"),
    (Scale::Stops, "scale.stops", "scopes.stops"),
];
const LINES: [(Lines, &str, &str); 3] = [(Lines::All, "lines.all", "scopes.grat_all"), (Lines::Main, "lines.main", "scopes.grat_main"), (Lines::None, "lines.none", "scopes.grat_none")];
/// Yes or no: id, name, where it is kept.
type Flag = (&'static str, &'static str, fn(&mut Setup) -> &mut bool);
const FLAGS: [Flag; 8] = [
    ("colorize", "scopes.colorize", |s| &mut s.colorize),
    ("low_pass", "scopes.low_pass", |s| &mut s.low_pass),
    ("full", "scopes.full", |s| &mut s.full),
    ("focus", "scopes.focus", |s| &mut s.focus),
    ("refs", "scopes.refs", |s| &mut s.refs),
    ("only75", "scopes.only75", |s| &mut s.only_75),
    ("bright", "scopes.bright", |s| &mut s.bright_only),
    ("fill", "scopes.fill", |s| &mut s.cie_fill),
];
pub(super) fn menu(s: &Setup) -> Menu {
    let mut count = Menu::new();
    for n in COUNTS {
        count = if n == 0 { count.item("count.0", tr("scopes.auto").text) } else { count.item(&format!("count.{n}"), n.to_string()) }.checked(s.count == n);
    }
    let mut scale = Menu::new();
    for (k, id, key) in SCALES {
        scale = scale.item(id, tr(key).text).checked(s.scale == k);
    }
    let mut lines = Menu::new();
    for (k, id, key) in LINES {
        lines = lines.item(id, tr(key).text).checked(s.graticule == k);
    }
    let mut m = Menu::new().sub(tr("scopes.count").text, count).sub(tr("scopes.scale").text, scale).sub(tr("scopes.graticule").text, lines).sep();
    let mut s = s.clone();
    for (id, name, at) in FLAGS {
        m = m.item(id, tr(name).text).checked(*at(&mut s));
    }
    m
}
pub(super) fn choose(s: &mut Setup, c: &str) {
    if let Some(f) = FLAGS.iter().find(|f| f.0 == c) {
        let v = f.2(s);
        *v = !*v;
    } else if let Some(n) = c.strip_prefix("count.") {
        s.count = n.parse().unwrap_or(0);
    } else if let Some(x) = SCALES.iter().find(|x| x.1 == c) {
        s.scale = x.0;
    } else if let Some(x) = LINES.iter().find(|x| x.1 == c) {
        s.graticule = x.0;
    }
}
fn word<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap_or_default()
}
/// The settings as agents read them.
fn state(ui: &Ui, s: &Session, set: &Setup) -> Value {
    let mut set = set.clone();
    let mut o = json!({
        "count": if set.count == 0 { json!("auto") } else { json!(set.count) },
        "shown": super::shown_count(ui),
        "kinds": set.cells.iter().map(word).collect::<Vec<_>>(),
        "intensity": pn_model::params::num(set.intensity),
        "scale": word(&set.scale),
        "graticule": word(&set.graticule),
        "lines": set.lines.iter().map(|v| pn_model::params::num(*v)).collect::<Vec<_>>(),
        "place": if s.win.second == Some(Second::Scopes) { "window" } else { "docked" },
    });
    for (id, _, at) in FLAGS {
        o[id] = json!(*at(&mut set));
    }
    o
}
/// Reads the settings, or changes those that are given.
pub fn control(s: &mut Session, ui: &mut Ui, values: &Value) -> Result<Value> {
    let mut set = setup(ui);
    let mut place = None;
    let choice = |k: &str, v: &Value, all: Vec<Value>| -> Result<usize> {
        all.iter().position(|a| a == v).with_context(|| format!("{k}: {v} is none of {}", all.iter().map(|a| a.as_str().map_or(a.to_string(), str::to_string)).collect::<Vec<_>>().join(", ")))
    };
    for (k, v) in values.as_object().into_iter().flatten() {
        if let Some(f) = FLAGS.iter().find(|f| f.0 == k) {
            *f.2(&mut set) = v.as_bool().with_context(|| format!("{k} is true or false, not {v}"))?;
            continue;
        }
        match &**k {
            "count" => {
                let v = if *v == "auto" { json!(0) } else { v.clone() };
                set.count = COUNTS[choice(k, &v, COUNTS.iter().map(|n| json!(n)).collect()).context("count is auto, 1, 2, 4 or 9")?]
            }
            "kinds" => {
                let all: Vec<Value> = KINDS.iter().map(word).collect();
                let list = v.as_array().filter(|l| (1..=MOST).contains(&l.len())).with_context(|| format!("kinds is a list of 1 to {MOST}, first place first"))?;
                let kinds: Vec<Scope> = list.iter().map(|x| Ok(KINDS[choice(k, x, all.clone())?])).collect::<Result<_>>()?;
                set.cells = fill(kinds)
            }
            "intensity" => set.intensity = v.as_f64().filter(|v| (0.1..=8.0).contains(v)).with_context(|| format!("intensity must be 0.1 to 8, not {v}"))? as f32,
            "scale" => set.scale = SCALES[choice(k, v, SCALES.iter().map(|x| word(&x.0)).collect())?].0,
            "graticule" => set.graticule = LINES[choice(k, v, LINES.iter().map(|x| word(&x.0)).collect())?].0,
            "lines" => {
                let list: Option<Vec<f32>> = v.as_array().filter(|l| l.len() <= 8).and_then(|l| l.iter().map(|x| x.as_f64().filter(|x| (-0.2..=1.2).contains(x)).map(|x| x as f32)).collect());
                set.lines = list.context("lines is a list of at most 8 signal values, 0 black, 1 white")?;
                set.refs = !set.lines.is_empty()
            }
            "place" => place = Some(choice(k, v, vec![json!("docked"), json!("window")])? == 1),
            _ => {
                let names: Vec<&str> = ["count", "kinds", "intensity", "scale", "graticule", "lines", "place"].into_iter().chain(FLAGS.iter().map(|f| f.0)).collect();
                bail!("no setting '{k}' of the scopes. Settings: {}", names.join(", "))
            }
        }
    }
    keep(ui, &set);
    if let Some(on) = place {
        in_window(ui, s, on);
    }
    Ok(state(ui, s, &set))
}
/// The scopes in the second window, or not there.
pub(super) fn in_window(ui: &mut Ui, s: &mut Session, on: bool) {
    if on {
        crate::displays::set_second(ui, s, true);
        crate::displays::set_layout(ui, s, Second::Scopes);
    } else if s.win.second == Some(Second::Scopes) {
        crate::displays::set_second(ui, s, false);
    }
}
/// `scope.window`: there, or gone from there.
pub(super) fn toggle_window(ui: &mut Ui, s: &mut Session) {
    let on = s.win.second != Some(Second::Scopes);
    in_window(ui, s, on);
}
