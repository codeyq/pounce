//! HTML graphics (OGraf) and panels, drawn by the helper `pounce-web` (WebKit, sandboxed without the network; see link.rs and helper.swift).
//!
//! * `Template`: a folder with an OGraf manifest (`*.ograf.json`, OGraf v1 Graphics Specification, "Manifest Model"); its files are read here, by
//!   Pounce, and sent to the helper, which reads none itself. Its key is the SHA-256 of its files and of which manifest it is drawn by: a template that changes is another one.
//! * Fields: the properties of the manifest's `schema` are parameters of Pounce (`pn_model::plugins`): the Inspector, keyframes and undo hold them as
//!   they hold those of every generator.
//! * `frame`: the picture of a graphic at a time, from its data, its schedule of actions and that time (`goToTime`), with alpha, at the size asked.
pub mod link;
pub mod ograf;
pub mod panel;

use pn_base::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

pub use ograf::{Action, Field, Template, install, installed};

static HELPER: OnceLock<PathBuf> = OnceLock::new();
/// The program `pounce-web` (beside `pounce` in the application).
pub fn set_helper(program: PathBuf) {
    let _ = HELPER.set(program);
    ograf::find_tables()
}
pub(crate) fn helper() -> Result<std::process::Command> {
    let p = HELPER.get().context("no helper for HTML here (pounce-web)")?;
    ensure!(p.is_file(), "the helper for HTML is not there: {}", p.display());
    Ok(std::process::Command::new(p))
}
/// HTML can be drawn here: there is a helper.
pub fn available() -> bool {
    HELPER.get().is_some_and(|p| p.is_file())
}
/// Scripts that every page gets before its own: what keeps a page from WebRTC, and the clock of graphics.
pub const CLOCK: &str = include_str!("clock.js");
const GRAPHIC: &str = include_str!("graphic.js");
const PAGE: &str = "<!doctype html><html><head><meta charset=\"utf-8\"><style>html,body{margin:0;padding:0;background:transparent;overflow:hidden;width:100%;height:100%}</style></head><body><script type=\"module\" src=\"/__pounce/graphic.js\"></script></body></html>";
const FRAME: &str = "const P = window.__pounce; if (!P || typeof P.frame !== 'function') throw new Error('its page did not start: ' + (P ? P.errors.join('; ') : 'nothing ran')); return await P.frame(q)";
/// Files of Pounce beside those of a template.
pub const OWN: &str = "__pounce/";

/// A view of the helper: the files are sent, the page is opened; what it calls while it loads is answered by `on_call`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn open(l: &mut link::Link, view: u64, files: &[(String, &[u8])], entry: &str, size: [u32; 2], zoom: f64, scripts: &[&str], panel: bool, on_call: link::OnCall) -> Result<()> {
    for (p, b) in files {
        l.ask(&json!({"op": "file", "path": p}), Some(b), Duration::from_secs(20), &mut |_| json!({"error": "not now"}))?;
    }
    let q = json!({"op": "open", "view": view, "entry": entry, "width": size[0], "height": size[1], "zoom": zoom, "scripts": scripts, "bridge": panel, "graphic": !panel});
    l.ask(&q, None, Duration::from_secs(30), on_call)?;
    Ok(())
}
/// The picture of a view as it is now: RGBA, 8 bits, premultiplied, rows from the top, `size` pixels.
pub(crate) fn snap(l: &mut link::Link, view: u64, size: [u32; 2], on_call: link::OnCall) -> Result<Vec<u8>> {
    let (a, px) = l.ask(&json!({"op": "snap", "view": view}), None, Duration::from_secs(20), on_call)?;
    let (w, h) = (a["width"].as_u64().unwrap_or(0) as u32, a["height"].as_u64().unwrap_or(0) as u32);
    ensure!([w, h] == size && px.len() == (w * h * 4) as usize, "the helper drew {w}×{h} for {}×{}", size[0], size[1]);
    Ok(px)
}

// ------------------------------------------------------------------ frames of graphics
/// What is asked of a graphic for one frame.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    /// The data of the moment (OGraf `load`, `updateAction`): the fields.
    pub data: Value,
    /// Actions at their times (OGraf `setActionsSchedule`), in milliseconds from the start of the clip.
    pub schedule: Value,
    /// Milliseconds from the start of the clip (OGraf `goToTime`).
    pub t: f64,
    /// Pixels of the picture.
    pub size: [u32; 2],
    /// Pixels of the picture for one pixel of the page (CSS): the page is laid out at the timeline's size (`size / zoom`) whatever the picture's.
    pub zoom: f64,
    pub rate: f64,
}
struct Open {
    key: String,
    size: [u32; 2],
    zoom: u64,
    view: u64,
    used: u64,
}
#[derive(Default)]
struct Graphics {
    link: Option<link::Link>,
    open: Vec<Open>,
    next: u64,
    clock: u64,
}
/// Views kept open at once, and pages of one template at one size, which draw in turn.
const VIEWS: usize = 8;
const PAGES: usize = 2;
fn graphics() -> &'static parking_lot::Mutex<Graphics> {
    static G: OnceLock<parking_lot::Mutex<Graphics>> = OnceLock::new();
    G.get_or_init(Default::default)
}
/// The picture of graphic `t` for `ask`: RGBA, 8 bits, premultiplied, rows from the top. The same for the same template, data, schedule, time and size.
pub fn frame(t: &Template, ask: &Ask) -> Result<Vec<u8>> {
    ensure!(t.non_real_time, "the graphic {} cannot be stepped frame by frame: its manifest says supportsNonRealTime false (OGraf v1, Manifest Model)", t.name);
    ensure!(ask.size[0] > 0 && ask.size[1] > 0 && ask.size[0] <= 8192 && ask.size[1] <= 8192, "a graphic is drawn from 1×1 to 8192×8192, not {}×{}", ask.size[0], ask.size[1]);
    ensure!(ask.zoom.is_finite() && (0.05..=20.0).contains(&ask.zoom), "a graphic is drawn at 0.05 to 20 pixels a pixel of its page, not {}", ask.zoom);
    let zoom = (ask.zoom * 1e6).round() as u64;
    let mut g = graphics().lock();
    let g = &mut *g;
    if g.link.as_ref().is_some_and(|l| l.dead().is_some()) {
        g.link = None;
        g.open.clear();
    }
    if g.link.is_none() {
        g.link = Some(link::Link::start_for_graphics()?);
    }
    g.clock += 1;
    let clock = g.clock;
    // (the page that has drawn least lately is loaded again already, while the other one drew)
    let pages = g.open.iter().filter(|o| o.key == t.key && o.size == ask.size && o.zoom == zoom).count();
    let turn = g.open.iter_mut().filter(|o| pages >= PAGES && o.key == t.key && o.size == ask.size && o.zoom == zoom).min_by_key(|o| o.used);
    let view = match turn {
        Some(o) => {
            o.used = clock;
            o.view
        }
        None => {
            if g.open.len() >= VIEWS {
                let i = (0..g.open.len()).min_by_key(|i| g.open[*i].used).unwrap_or(0);
                let o = g.open.remove(i);
                let _ = g.link.as_mut().map(|l| l.ask(&json!({"op": "close", "view": o.view}), None, Duration::from_secs(10), &mut |_| json!({"error": "no"})));
            }
            g.next += 1;
            let view = g.next;
            let js = GRAPHIC.replace("__MAIN__", &format!("/{}", t.main));
            let mut files: Vec<(String, &[u8])> = t.files.iter().map(|(p, b)| (p.clone(), &b[..])).collect();
            files.push((format!("{OWN}graphic.html"), PAGE.as_bytes()));
            files.push((format!("{OWN}graphic.js"), js.as_bytes()));
            let l = g.link.as_mut().context("no helper")?;
            open(l, view, &files, &format!("{OWN}graphic.html"), ask.size, ask.zoom, &[CLOCK], false, &mut |_| json!({"error": "a graphic calls nothing"}))?;
            g.open.push(Open { key: t.key.clone(), size: ask.size, zoom, view, used: clock });
            view
        }
    };
    let l = g.link.as_mut().context("no helper")?;
    let page = ask.size.map(|n| (n as f64 / ask.zoom).round() as u32);
    let q = json!({"data": ask.data, "schedule": ask.schedule, "t": ask.t, "width": page[0], "height": page[1], "rate": ask.rate});
    let r = l.ask(&json!({"op": "eval", "view": view, "js": FRAME, "args": {"q": q}}), None, Duration::from_secs(30), &mut |_| json!({"error": "a graphic calls nothing"}));
    let r = match r {
        Ok(r) => r.0,
        Err(e) => {
            // (a view that failed is opened again next time)
            let _ = l.ask(&json!({"op": "close", "view": view}), None, Duration::from_secs(10), &mut |_| json!({"error": "no"}));
            g.open.retain(|o| o.view != view);
            bail!("the graphic {}: {e:#}", t.name)
        }
    };
    if let Some(e) = r["ok"]["error"].as_str() {
        pn_base::logw!("web", "the graphic {}: {e}", t.name);
    }
    let px = snap(l, view, ask.size, &mut |_| json!({"error": "a graphic calls nothing"}));
    // (the next frame is drawn in a page that has drawn nothing: what this one kept, in its modules or anywhere, is gone. It is loaded meanwhile)
    if px.is_err() || l.ask(&json!({"op": "renew", "view": view}), None, Duration::from_secs(10), &mut |_| json!({"error": "no"})).is_err() {
        g.open.retain(|o| o.view != view)
    }
    px
}
/// The process that draws graphics now, if there is one (tests).
pub fn graphics_pid() -> Option<u32> {
    graphics().lock().link.as_ref().and_then(|l| l.pid())
}
/// Ends the helper of graphics (it starts again when a frame is asked for).
pub fn leave() {
    let mut g = graphics().lock();
    g.open.clear();
    g.link = None;
}
