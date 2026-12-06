//! Soft proof: the photo in the viewer as it will be in the colour space of an export, or on the paper of a printer. The gamut warning (`⌥6`) then marks what is lost there.
use crate::bg::Bg;
use crate::session::Session;
use crate::viewer::state::Tiles;
use pn_color::Gamut;
use pn_commands::tools::photo_proof as made;
use pn_render::viewer::{MonitorLut, ViewerParams};
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use std::path::PathBuf;
use std::sync::OnceLock;

pub const STRINGS: &[Entry] = &[
    ("proof.name", "Soft proof", "校样"),
    ("proof.off", "Off", "关"),
    ("proof.lost", "Mark colours that are lost", "标出丢失的颜色"),
    ("proof.printers", "Printers", "打印机"),
];
pub const SPACES: [(&str, &str); 3] = [("srgb", "sRGB"), ("display-p3", "Display P3"), ("adobe-rgb", "Adobe RGB")];
/// What colours of paper are held against.
const SCREEN: &str = "display-p3";

/// The profiles of printers that this Mac has; empty until they were looked for.
pub fn printers() -> &'static [(String, PathBuf)] {
    static ALL: OnceLock<Vec<(String, PathBuf)>> = OnceLock::new();
    static BEGUN: OnceLock<()> = OnceLock::new();
    BEGUN.get_or_init(|| drop(std::thread::Builder::new().name("pounce.profiles".into()).spawn(|| ALL.get_or_init(made::profiles))));
    ALL.get().map_or(&[], Vec::as_slice)
}
/// One photo of an album is looked at as it will be elsewhere.
pub fn shown(s: &Session) -> bool {
    s.viewer.proofed && s.seq().is_some_and(|q| q.album) && s.viewer.tiles == Tiles::Off && !s.toggles.compare && !s.toggles.key
}
fn paper(s: &Session) -> bool {
    s.viewer.proof.starts_with('/')
}
/// The colour space in which the picture of the viewer is made; None: that of the project.
pub fn output(s: &Session) -> Option<&'static str> {
    if !shown(s) {
        crate::photo_hdr::output(s)
    } else if paper(s) {
        Some(SCREEN)
    } else if s.overlays.gamut {
        // (what is lost is seen in a space that has it)
        Some(made::WIDE)
    } else {
        Some(space(s).0)
    }
}
fn space(s: &Session) -> (&'static str, &'static str) {
    SPACES.into_iter().find(|x| x.0 == s.viewer.proof).unwrap_or(SPACES[0])
}
/// What it is compared with, in words.
pub fn name(s: &Session) -> String {
    if paper(s) { pn_base::file_stem(&s.viewer.proof).to_string() } else { space(s).1.to_string() }
}
fn lut(ui: &Ui, s: &Session) -> Option<MonitorLut> {
    thread_local!(static MADE: Bg<(String, bool), String> = Bg::new("pounce.proof", 1, 8));
    let (key, w) = ((s.viewer.proof.clone(), s.overlays.gamut), ui.waker());
    let (p, mark) = key.clone();
    let file = MADE.with(|b| b.get(&key, 0, &w, move || Ok(made::lut(p.as_ref(), SCREEN, mark)?.to_string_lossy().into_owned())).0)?;
    pn_render::luts::LutStore::global().soon(&file, move || w.wake())?.ok().map(MonitorLut)
}
/// How the viewer shows the picture.
pub fn look(ui: &Ui, s: &Session, p: &mut ViewerParams) {
    if !shown(s) {
        return;
    }
    if paper(s) {
        // (paper has no triangle of colours: its table marks them)
        (p.lut, p.warnings.gamut) = (lut(ui, s), None)
    } else if s.overlays.gamut {
        p.warnings.gamut = Some(gamut(s))
    }
}
fn gamut(s: &Session) -> Gamut {
    pn_color::space(space(s).0).gamut
}
/// What photos can be looked at as.
pub fn menu(s: &Session) -> Menu {
    let on = |k: &str| s.viewer.proofed && s.viewer.proof == k;
    let mut m = SPACES.iter().fold(Menu::new().item("proof.", tr("proof.off").text).checked(!s.viewer.proofed), |m, (k, n)| m.item(&format!("proof.{k}"), *n).checked(on(k)));
    let all = printers();
    if !all.is_empty() {
        m = all.iter().take(40).fold(m.sep().section(tr("proof.printers").text), |m, (n, p)| { let p = p.to_string_lossy(); m.item(&format!("proof.{p}"), n).checked(on(&p)) })
    }
    m.sep().cmd("viewer.gamut").named(tr("proof.lost").text)
}
/// A choice of that menu. False: it is none.
pub fn choose(s: &mut Session, ui: &mut Ui, c: &str) -> bool {
    let Some(k) = c.strip_prefix("proof.") else { return false };
    s.viewer.proofed = !k.is_empty();
    if s.viewer.proofed {
        s.viewer.proof = k.to_string();
        s.viewer.tiles = Tiles::Off;
        s.toggles.compare = false
    }
    ui.relayout();
    true
}
