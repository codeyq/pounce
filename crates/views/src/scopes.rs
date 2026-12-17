//! Scopes (CO4, C-40 to C-45): the output frame that the viewer shows, measured on the GPU in full quality, without its overlays. The analysis is
//! recorded ahead of the interface in the same frame, only when the picture changed, and never waits for anything.
use crate::session::{Axis, Session};
use pn_base::perf;
use pn_engine::playback::ViewerFrame;
use pn_gpu::gpu;
use pn_render::scopes::{self as sc, Analysis, AnalyzeOpts, Graticule, Level, MarkKind, Scale, Scope, ScopeStats, ScopeStyle, Source};
use pn_render::viewer::{PendingProbe, Probe, record_probe};
use pn_ui::i18n::Entry;
use pn_ui::prelude::*;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::*};

mod options;
pub use options::control;

pub const STRINGS: &[Entry] = &[
    ("scopes.type", "Scope", "示波器"),
    ("scopes.waveform", "Luma waveform", "亮度波形"),
    ("scopes.rgb_overlay", "RGB overlay", "RGB 重叠"),
    ("scopes.color_waveform", "Colour luma", "彩色亮度"),
    ("scopes.yrgb_parade", "YRGB parade", "YRGB 分量"),
    ("scopes.rgb_parade", "RGB parade", "RGB 分量"),
    ("scopes.ycbcr_parade", "YCbCr parade", "YCbCr 分量"),
    ("scopes.vectorscope", "Vectorscope", "矢量"),
    ("scopes.vectorscope_hls", "Vectorscope HLS", "矢量 HLS"),
    ("scopes.histogram", "Histogram", "直方图"),
    ("scopes.lamp_black", "Shadows clipped: {n} %", "暗部溢出：{n} %"),
    ("scopes.lamp_white", "Highlights clipped: {n} %", "高光溢出：{n} %"),
    ("scopes.cie1931", "CIE 1931 xy", "CIE 1931 xy"),
    ("scopes.cie1976", "CIE 1976 u'v'", "CIE 1976 u'v'"),
    ("scopes.intensity", "Intensity", "强度"),
    ("scopes.options", "Scope options", "示波器选项"),
    ("scopes.count", "Number of scopes", "示波器数量"),
    ("scopes.auto", "By size", "按大小"),
    ("scopes.scale", "Scale", "标尺"),
    ("scopes.scale_auto", "Output signal", "输出信号"),
    ("scopes.percent", "%", "%"),
    ("scopes.ire", "IRE", "IRE"),
    ("scopes.code10", "10-bit code", "10 位码值"),
    ("scopes.code8", "8-bit code", "8 位码值"),
    ("scopes.full10", "10-bit full range", "10 位全范围"),
    ("scopes.nits", "nits", "nits"),
    ("scopes.stops", "Stops", "档"),
    ("scopes.colorize", "Colour traces", "彩色轨迹"),
    ("scopes.refs", "Reference lines", "参考线"),
    ("scopes.only75", "75 % targets only", "仅 75 % 目标"),
    ("scopes.bright", "Without dark pixels", "排除暗部像素"),
    ("scopes.fill", "Coloured diagram", "彩色色度图"),
    ("scopes.remove_line", "Remove line", "移除参考线"),
    ("scopes.low_pass", "Low-pass", "低通滤波"),
    ("scopes.full", "Full resolution", "全分辨率"),
    ("scopes.focus", "Qualifier focus", "限定器焦点"),
    ("scopes.graticule", "Graticule", "刻度线"),
    ("scopes.grat_all", "All lines", "全部"),
    ("scopes.grat_main", "Main lines", "主要刻度"),
    ("scopes.grat_none", "None", "无"),
    ("scopes.other_window", "Show in the second window", "在第二窗口显示"),
    ("scopes.hue", "Hue and saturation", "色相与饱和度"),
    ("scopes.no_picture", "No picture", "没有画面"),
    ("scopes.out_of_gamut", "Out of gamut {n} %", "超出色域 {n} %"),
    ("scopes.peak", "Peak {n} nits", "峰值 {n} nits"),
    ("scopes.above_white", "Above white {n} %", "白以上 {n} %"),
];
pub const KINDS: [Scope; 11] = sc::SCOPES;
pub fn name(k: Scope) -> &'static str {
    let key = match k {
        Scope::Waveform => "scopes.waveform",
        Scope::RgbOverlay => "scopes.rgb_overlay",
        Scope::ColorWaveform => "scopes.color_waveform",
        Scope::YrgbParade => "scopes.yrgb_parade",
        Scope::RgbParade => "scopes.rgb_parade",
        Scope::YcbcrParade => "scopes.ycbcr_parade",
        Scope::Vectorscope => "scopes.vectorscope",
        Scope::VectorscopeHls => "scopes.vectorscope_hls",
        Scope::Histogram => "scopes.histogram",
        Scope::Cie1931 => "scopes.cie1931",
        Scope::Cie1976 => "scopes.cie1976",
    };
    tr(key).text
}
pub fn icon(k: Scope) -> &'static str {
    match family(k) {
        "waveform" => "scope_waveform",
        "parade" => "scope_parade",
        "vector" => "scope_vector",
        "histogram" => "scope_histogram",
        _ => "scope_cie",
    }
}
/// The command that a kind belongs to: `scope.{family}`.
pub fn family(k: Scope) -> &'static str {
    match k {
        Scope::Waveform | Scope::RgbOverlay | Scope::ColorWaveform => "waveform",
        Scope::YrgbParade | Scope::RgbParade | Scope::YcbcrParade => "parade",
        Scope::Vectorscope | Scope::VectorscopeHls => "vector",
        Scope::Histogram => "histogram",
        Scope::Cie1931 | Scope::Cie1976 => "cie",
    }
}
pub const FAMILIES: [&str; 5] = ["waveform", "parade", "vector", "histogram", "cie"];
fn first_of(f: &str) -> Scope {
    match f {
        "parade" => Scope::RgbParade,
        "vector" => Scope::Vectorscope,
        "histogram" => Scope::Histogram,
        "cie" => Scope::Cie1931,
        _ => Scope::Waveform,
    }
}
/// Most scopes a panel shows.
pub const MOST: usize = 9;
/// How many it can be told to show; 0 = by size.
pub const COUNTS: [usize; 5] = [0, 1, 2, 4, 9];
/// Lines and numbers behind and over the traces.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lines {
    #[default]
    All,
    /// Without those between the numbers.
    Main,
    None,
}
/// The kinds that were kept (of a panel that had fewer places, too), then those that are missing.
fn places<'de, D: serde::Deserializer<'de>>(d: D) -> Result<[Scope; MOST], D::Error> {
    let kept: Vec<serde_json::Value> = Deserialize::deserialize(d)?;
    let kept = kept.into_iter().filter_map(|v| serde_json::from_value(v).ok());
    Ok(fill(kept.collect()))
}
pub(crate) fn fill(mut v: Vec<Scope>) -> [Scope; MOST] {
    v.truncate(MOST);
    for k in Setup::default().cells.into_iter().chain(KINDS) {
        if v.len() < MOST && !v.contains(&k) {
            v.push(k)
        }
    }
    std::array::from_fn(|i| v.get(i).copied().unwrap_or(Scope::Waveform))
}
/// What the panel shows; kept for the next session.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Setup {
    /// In the order they are shown; the grid shows the first ones.
    #[serde(deserialize_with = "places")]
    pub cells: [Scope; MOST],
    /// 0 = by size, else 1, 2, 4, 9.
    pub count: usize,
    pub intensity: f32,
    pub scale: Scale,
    pub colorize: bool,
    pub only_75: bool,
    pub bright_only: bool,
    pub cie_fill: bool,
    /// Two lines that can be dragged.
    pub refs: bool,
    pub lines: Vec<f32>,
    pub graticule: Lines,
    /// Waveforms, parades and vectorscopes without the noise.
    pub low_pass: bool,
    /// Every pixel is measured, not a share of them.
    pub full: bool,
    /// Where the pixel under the pointer, or what an eyedropper takes, lies in every scope.
    pub focus: bool,
    /// Of every place: magnification across and up, where the left and upper edges are in fractions of the whole.
    pub zoom: Vec<[f32; 4]>,
    /// The scale where it is one that 0.4.x does not know (it reads the whole setup strictly, and these settings are shared): `scale` says `percent`
    /// to it then (`keep`, `setup`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale_05: Option<Scale>,
}
impl Default for Setup {
    fn default() -> Self {
        Setup {
            cells: [
                Scope::RgbParade,
                Scope::Vectorscope,
                Scope::Waveform,
                Scope::Histogram,
                Scope::YrgbParade,
                Scope::RgbOverlay,
                Scope::VectorscopeHls,
                Scope::Cie1931,
                Scope::ColorWaveform,
            ],
            count: 0,
            intensity: 1.0,
            scale: Scale::Auto,
            colorize: true,
            only_75: false,
            bright_only: false,
            cie_fill: false,
            refs: false,
            lines: vec![0.0, 1.0],
            graticule: Lines::All,
            low_pass: false,
            full: false,
            focus: true,
            zoom: vec![],
            scale_05: None,
        }
    }
}
const KEY: &str = "scopes";
pub fn setup(ui: &Ui) -> Setup {
    ui.persist.get(KEY).and_then(|t| read(t)).unwrap_or_default()
}
/// A setup as it is kept, and as it is read back.
fn read(t: &str) -> Option<Setup> {
    let mut s: Setup = serde_json::from_str(t).ok()?;
    // (where 0.4.x chose another scale since, it says so in `scale`: `pn_model::twin`)
    if let Some(x) = s.scale_05.take().filter(|_| pn_model::twin::still(Scale::Percent, s.scale)) {
        s.scale = x
    }
    Some(s)
}
fn kept(s: &Setup) -> Option<String> {
    let mut s = s.clone();
    s.scale_05 = None;
    if s.scale == Scale::Ire {
        (s.scale, s.scale_05) = (Scale::Percent, Some(Scale::Ire))
    }
    serde_json::to_string(&s).ok()
}
fn keep(ui: &mut Ui, s: &Setup) {
    if let Some(t) = kept(s) {
        ui.persist.set(KEY, t);
        ui.repaint();
    }
}
/// How many scopes a panel of this size shows (4.7).
pub fn count(setup: &Setup, w: f32, h: f32) -> usize {
    match setup.count {
        1 | 2 | 4 | 9 => setup.count,
        _ if w * h / 4.0 >= 60_000.0 => 4,
        _ if w * h / 2.0 >= 36_000.0 => 2,
        _ => 1,
    }
}
/// Columns and rows of the grid. Two scopes stand side by side when one of them is a square (vectorscope, CIE).
pub fn grid(kinds: &[Scope], w: f32, h: f32) -> (usize, usize) {
    match kinds.len() {
        9 => (3, 3),
        4 => (2, 2),
        2 if kinds.iter().any(|k| square(*k)) => (2, 1),
        2 => {
            let off = |a: f32| (a / 1.6).ln().abs();
            if off(w * 0.5 / h) <= off(w / (h * 0.5)) { (2, 1) } else { (1, 2) }
        }
        _ => (1, 1),
    }
}
fn square(k: Scope) -> bool {
    matches!(family(k), "vector" | "cie")
}
/// Where the cells are: a square scope beside another one takes the square it can use, the other the rest.
pub fn cells(kinds: &[Scope], body: Rect) -> Vec<Rect> {
    let (cols, rows) = grid(kinds, body.w, body.h);
    let gap = dim::GUTTER;
    let (cw, ch) = (((body.w - gap * (cols - 1) as f32) / cols as f32).floor(), ((body.h - gap * (rows - 1) as f32) / rows as f32).floor());
    let mut split = cw;
    if let ([a, b], (2, 1)) = (kinds, (cols, rows)) {
        let side = body.h.min(cw).floor();
        match (square(*a), square(*b)) {
            (true, false) => split = side,
            (false, true) => split = body.w - gap - side,
            _ => {}
        }
    }
    (0..kinds.len())
        .map(|i| {
            let (c, r) = (i % cols, i / cols);
            let x = body.x + c as f32 * (split + gap);
            let y = body.y + r as f32 * (ch + gap);
            let w = if c + 1 == cols { body.r() - x } else { split };
            let h = if r + 1 == rows { body.b() - y } else { ch };
            rect(x, y, w, h)
        })
        .collect()
}
/// `scope.window`.
pub fn toggle_window(ui: &mut Ui, s: &mut Session) {
    options::toggle_window(ui, s)
}
/// `scope.waveform` and its like: shows the kind in the first place; a kind that is shown gives its place to the next hidden one.
pub fn toggle(ui: &mut Ui, f: &str) {
    let mut s = setup(ui);
    let n = shown_count(ui).max(1);
    match s.cells[..n].iter().position(|k| family(*k) == f) {
        Some(i) => {
            let next = FAMILIES.iter().find(|x| !s.cells[..n].iter().any(|k| family(*k) == **x));
            if let Some(x) = next {
                s.cells[i] = first_of(x);
            }
        }
        None => s.cells[0] = first_of(f),
    }
    keep(ui, &s);
}
fn shown_count(ui: &Ui) -> usize {
    ui.state_ref::<Shown>(Id::new("scopes.shown")).map_or(1, |s| s.0)
}
#[derive(Default)]
struct Shown(usize);

/// Kinds that are measured together, and whether through the low-pass.
type Sets = Vec<(Vec<Scope>, bool)>;
/// Has numbers of the picture in it. The light of HDR is told beside its traces.
fn counted(kind: Scope, hdr: bool) -> bool {
    matches!(family(kind), "cie" | "histogram" | "vector") || hdr
}
fn is_hdr(src: &Source) -> bool {
    matches!(src.space.tf, pn_color::Transfer::Pq | pn_color::Transfer::Hlg)
}
/// Kinds that cannot share one analysis go into a second one. Numbers, histograms and gamuts are of the picture as it is, traces may be filtered.
fn sets(kinds: &[Scope], low_pass: bool, hdr: bool) -> Sets {
    let clash = |a: Scope, b: Scope| a != b && matches!((family(a), family(b)), ("vector", "vector") | ("cie", "cie"));
    let mut out: Sets = vec![];
    for k in kinds {
        let low = low_pass && matches!(family(*k), "waveform" | "parade" | "vector");
        match out.iter_mut().find(|s| s.1 == low && !s.0.iter().any(|x| clash(*x, *k))) {
            Some(s) if s.0.contains(k) => {}
            Some(s) => s.0.push(*k),
            None => out.push((vec![*k], low)),
        }
    }
    // the numbers come with the waveform counters
    if kinds.iter().any(|k| counted(*k, hdr)) {
        match out.iter_mut().find(|s| !s.1) {
            Some(s) if s.0.contains(&Scope::Histogram) => {}
            Some(s) => s.0.push(Scope::Histogram),
            None => out.push((vec![Scope::Histogram], false)),
        }
    }
    out
}
/// State shared with the closures that record GPU work.
#[derive(Default)]
struct Gpu {
    of: Option<(u64, u64, Sets, AnalyzeOpts, Option<usize>)>,
    made: Vec<(Vec<Scope>, bool, Analysis)>,
    size: [u32; 2],
    probe: Option<(PendingProbe, Arc<AtomicBool>)>,
    probed: Option<(u64, u32, u32, u32)>,
}
#[derive(PartialEq, Clone, Copy)]
struct GratKey {
    kind: Scope,
    style: ScopeStyle,
    space: pn_color::ColorSpace,
    rendering: pn_render::Rendering,
    w: f32,
    h: f32,
    lines: Lines,
}
#[derive(Default)]
struct Cell {
    view: View,
    /// The zoom that `view` was made from or kept as, in a plot of this size, of this kind.
    zoom: Option<([f32; 4], [f32; 2])>,
    kind: Option<Scope>,
    grat: Option<(GratKey, Rc<Graticule>)>,
}
#[derive(Default)]
pub struct Scopes {
    gpu: Rc<RefCell<Gpu>>,
    cells: [Cell; MOST],
    stats: Option<(u64, ScopeStats)>,
    /// The moment they are of.
    of: pn_base::Time,
    probe: Option<Probe>,
    raw: Option<String>,
    set: Setup,
    menu_line: Option<usize>,
    /// The part of the picture that is measured, in shares of it: a photo without what lies beside it in its album.
    part: Option<[f32; 4]>,
    /// By itself in a column: as wide as its place, without numbers.
    bare: bool,
}
impl Scopes {
    /// One scope outside of its panel, of a part of the picture.
    pub fn one(&mut self, ui: &mut Ui, s: &mut Session, kind: Scope, part: Option<[f32; 4]>, r: Rect) {
        (self.part, self.bare) = (part, true);
        let mut set = setup(ui);
        set.cells[0] = kind;
        let frame = Self::frame(s);
        let src = frame.as_ref().map(|f| crate::viewer::picture::shot_of(f, &s.f.p.color));
        self.record(ui, s, frame.as_deref(), src.as_ref(), &[kind], &set);
        ui.draw.rect(r, ui.theme.bg_scope);
        ui.scope("scope", |ui| self.cell(ui, s, &mut set, 0, r, 1, src.as_ref(), frame.as_ref().map_or(0, |f| f.serial)));
        (self.part, self.bare) = (None, false)
    }
    pub fn ui(&mut self, ui: &mut Ui, s: &mut Session, area: Rect) {
        let _p = perf::scope("ui.scopes");
        if self.raw.as_deref() != ui.persist.get(KEY) {
            self.raw = ui.persist.get(KEY).map(str::to_string);
            self.set = setup(ui);
        }
        let mut set = self.set.clone();
        let body = rect(area.x, area.y + dim::HEADER, area.w, (area.h - dim::HEADER).max(1.0));
        let n = count(&set, body.w, body.h);
        ui.state::<Shown>(Id::new("scopes.shown")).0 = n;
        for f in FAMILIES {
            let on = set.cells[..n].iter().any(|k| family(*k) == f);
            ui.cmds.set_on(&format!("scope.{f}"), on);
            ui.cmds.enable(&format!("scope.{f}"), Ok(()));
        }
        let edit = RefCell::new(&mut set);
        Panel::new("scopes", tr("panel.scopes"))
            .background(ui.theme.bg_scope)
            .tools(|ui| {
                let b = IconButton::new("more", tr("scopes.options")).show(ui);
                let m = options::menu(&edit.borrow());
                if let Some(c) = ui.menu_button(&b, move || m) {
                    options::choose(&mut edit.borrow_mut(), &c);
                }
                // in a window of its own it is there already
                if ui.window_id().is_main() && area.w > 240.0 {
                    IconButton::cmd("scope.window").show(ui);
                }
                let r = ui.alloc(if area.w > 300.0 { 118.0 * ui.opts.letters.max(1.0) } else { 76.0 }, dim::HEADER);
                intensity(ui, r.mid_strip(dim::ROW), &mut edit.borrow_mut().intensity);
                if n == 1 {
                    let r = ui.alloc(128.0f32.min(area.w * 0.4), dim::HEADER);
                    kind_menu(ui, r.mid_strip(dim::CTL_S), &mut edit.borrow_mut().cells[0]);
                }
            })
            .show(ui, area, |ui| {
                let body = ui.avail();
                let set = &mut **edit.borrow_mut();
                self.body(ui, s, set, body, n);
            });
        if set != self.set {
            keep(ui, &set);
            self.set = set;
            self.raw = ui.persist.get(KEY).map(str::to_string);
        }
    }
    /// The frame that the viewer shows.
    fn frame(s: &Session) -> Option<Arc<ViewerFrame>> {
        let pb = if s.viewer_axis() == Axis::Source { &s.app.engine.source } else { s.playback() };
        pb.current_for(crate::viewer::picture::refresh())
    }
    fn body(&mut self, ui: &mut Ui, s: &mut Session, set: &mut Setup, body: Rect, n: usize) {
        let frame = Self::frame(s);
        let src = frame.as_ref().map(|f| crate::viewer::picture::shot_of(f, &s.f.p.color));
        let kinds: Vec<Scope> = set.cells[..n].to_vec();
        if set.full {
            s.viewer.fine = 120
        }
        self.record(ui, s, frame.as_deref(), src.as_ref(), &kinds, set);
        let at = cells(&kinds, body);
        ui.draw.rect(body, ui.theme.line_gap);
        for (i, r) in at.into_iter().enumerate() {
            ui.draw.rect(r, ui.theme.bg_scope);
            ui.scope(i, |ui| self.cell(ui, s, set, i, r, n, src.as_ref(), frame.as_ref().map_or(0, |f| f.serial)));
        }
    }
    /// Records the analysis (when the picture or the kinds changed) and the readout under the pointer.
    fn record(&mut self, ui: &mut Ui, s: &Session, frame: Option<&ViewerFrame>, src: Option<&Source>, kinds: &[Scope], set: &Setup) {
        // (right after the start: the window does not wait for a compiler)
        let made = !pn_render::preparing(pn_render::Made::Scopes);
        if !made {
            ui.repaint()
        }
        let (Some(f), Some(src)) = (frame.filter(|_| made), src) else {
            self.gpu.borrow_mut().made.clear();
            self.gpu.borrow_mut().of = None;
            return;
        };
        let key_sets = sets(kinds, set.low_pass, is_hdr(src));
        let wants = kinds.iter().any(|k| counted(*k, is_hdr(src)));
        {
            let mut g = self.gpu.borrow_mut();
            if let Some((p, _)) = g.probe.take_if(|p| p.1.load(Acquire)) {
                self.probe = Some(p.result());
            }
            if wants && self.stats.as_ref().is_none_or(|x| x.0 != f.serial) && g.of.as_ref().is_some_and(|o| o.0 == f.serial) {
                let plain = g.made.iter().find(|m| !m.1 && m.0.contains(&Scope::Histogram));
                if let Some(x) = plain.and_then(|m| m.2.stats()) {
                    (self.stats, self.of) = (Some((f.serial, x)), f.t);
                }
            }
        }
        let opts = AnalyzeOpts { min_luma: set.bright_only.then_some(0.05), roi: self.part, step: set.full as u32, ..Default::default() };
        let lut = crate::viewer::monitor_lut(ui, s, "scopes");
        let key = (f.serial, f.tex.width() as u64 | (f.tex.height() as u64) << 32, key_sets, opts.clone(), lut.as_ref().map(|l| l.0.id()));
        let hover = s.pick.hover.filter(|_| set.focus).map(|h| ((h.x * f.tex.width() as f32) as u32, (h.y * f.tex.height() as f32) as u32));
        // an eyedropper takes 3 x 3 pixels; otherwise it is what the readout shows
        let radius = if s.pick.active(ui) { 1 } else { s.viewer.readout_radius() };
        if hover.is_none() {
            self.probe = None;
            self.gpu.borrow_mut().probed = None;
        }
        let (g, src, waker) = (self.gpu.clone(), src.clone(), ui.waker());
        ui.draw.prepass(move |o| {
            let mut g = g.borrow_mut();
            g.size = o.size;
            if g.of.as_ref() != Some(&key) {
                let mut made = vec![];
                // (seen through the LUT of the scopes; the readout under the pointer is of the picture)
                let seen = lut.as_ref().and_then(|l| pn_render::viewer::through(o.cmd, &gpu().main, &src, &l.0).inspect_err(|e| pn_base::loge!("scopes", "{e:#}")).ok());
                let src = seen.as_ref().unwrap_or(&src);
                for (set, low_pass) in &key.2 {
                    match sc::analyze(o.cmd, &gpu().main, src, set, &AnalyzeOpts { low_pass: *low_pass, ..key.3.clone() }) {
                        Ok(a) => made.push((set.clone(), *low_pass, a)),
                        Err(e) => pn_base::loge!("scopes", "{e:#}"),
                    }
                }
                g.made = made;
                g.of = Some(key.clone());
                if wants {
                    let w = waker.clone();
                    o.cmd.on_done(move |_| w.wake());
                }
            }
            if let Some((x, y)) = hover {
                let at = (key.0, x, y, radius);
                if g.probed != Some(at) && g.probe.is_none() {
                    if let Ok(p) = record_probe(o.cmd, &gpu().main, &src, x, y, radius) {
                        let (done, w) = (Arc::new(AtomicBool::new(false)), waker.clone());
                        let d = done.clone();
                        o.cmd.on_done(move |t| {
                            d.store(t.ok, Release);
                            w.wake();
                        });
                        g.probe = Some((p, done));
                        g.probed = Some(at);
                    }
                }
            }
        });
    }
    #[allow(clippy::too_many_arguments)]
    fn cell(&mut self, ui: &mut Ui, s: &mut Session, set: &mut Setup, i: usize, r: Rect, n: usize, src: Option<&Source>, serial: u64) {
        let t = ui.theme;
        let mut r = r;
        if n > 1 {
            let mut head = r.cut_t(20.0);
            ui.draw.rect(head, t.bg_panel);
            head.cut_l(2.0);
            let w = 150.0f32.min(head.w - 4.0);
            kind_menu(ui, head.cut_l(w).mid_strip(20.0), &mut set.cells[i]);
        }
        let kind = set.cells[i];
        let m = if self.bare { [0.0, 3.0, 0.0, 0.0] } else { sc::margins(kind) };
        let plot = ui.draw.snap_rect(rect(r.x + m[0], r.y + m[1], r.w - m[0] - m[2], r.h - m[1] - m[3]));
        let id = ui.make_id("plot");
        ui.node(id, "plot", r, Role::Canvas, name(kind), |_| {});
        if plot.w < 24.0 || plot.h < 24.0 {
            return;
        }
        let Some(src) = src else {
            ui.draw.text_in(r, tr("scopes.no_picture").text, T11, t.text_4, Align::Center);
            return;
        };
        // ---- zoom 1 to 4
        let axes = match family(kind) {
            "waveform" | "parade" => Some(Axes::Y),
            "histogram" => Some(Axes::X),
            "vector" => Some(Axes::Uniform),
            _ => None,
        };
        let cell = &mut self.cells[i];
        if let Some(axes) = axes {
            const ALL: [f32; 4] = [1.0, 1.0, 0.0, 0.0];
            let other = cell.kind.replace(kind).is_some_and(|k| k != kind);
            let z = set.zoom.get(i).copied().filter(|_| !other).filter(|z| z.iter().all(|v| v.is_finite())).unwrap_or(ALL);
            let size = [plot.w, plot.h];
            if cell.zoom != Some((z, size)) {
                let (w, h) = (plot.w as f64, plot.h as f64);
                cell.view = View { zx: z[0] as f64, zy: z[1] as f64, x: z[2] as f64 * w, y: z[3] as f64 * h };
            }
            let o = NavOpts { axes, min: (1.0, 1.0), max: (4.0, 4.0), content: Some(rect(0.0, 0.0, plot.w, plot.h)), pad: 0.0, ..Default::default() };
            ui.canvas("zoom", plot, &mut cell.view, &o);
            let v = &mut cell.view;
            (v.zx, v.zy) = (v.zx.clamp(1.0, 4.0), v.zy.clamp(1.0, 4.0));
            v.x = v.x.clamp(0.0, plot.w as f64 * (1.0 - 1.0 / v.zx));
            v.y = v.y.clamp(0.0, plot.h as f64 * (1.0 - 1.0 / v.zy));
            let now = [v.zx as f32, v.zy as f32, (v.x / plot.w as f64) as f32, (v.y / plot.h as f64) as f32];
            cell.zoom = Some((now, size));
            if set.zoom.get(i).copied().unwrap_or(ALL) != now {
                set.zoom.resize(set.zoom.len().max(i + 1), ALL);
                set.zoom[i] = now;
            }
        }
        let mut st = ScopeStyle { gamut: pn_render::ends::reached(&s.f.p.color_shown(), src.space), ..style(set, kind, &cell.view, plot, ui.draw.scale) };
        if self.bare {
            // a photo has nothing below black and above white: they lie at the sides
            let (a, n) = ((cell.view.x / plot.w as f64) as f32, (1.0 / cell.view.zx) as f32);
            // (an HDR photo: up to the brightest that one can be, with a line at white)
            let k = if src.space.tf == pn_color::Transfer::Pq { pn_color::nits_to_pq(pn_color::HLG_PEAK) as f32 } else { 1.0 };
            st.range = [a * k, (a + n) * k]
        }
        let key = GratKey { kind, style: st, space: src.space, rendering: src.rendering, w: plot.w, h: plot.h, lines: set.graticule };
        let grat = match &cell.grat {
            Some((k, g)) if *k == key => g.clone(),
            _ => {
                let mut g = sc::graticule(kind, &st, src.space, &src.rendering, plot.w, plot.h);
                match family(kind) {
                    "vector" => tidy_targets(&mut g, plot.w, plot.h),
                    // no room for numbers and names
                    "cie" if plot.w.min(plot.h) < 120.0 => g.labels.clear(),
                    // every second number where there is no room for all
                    "cie" if plot.w.min(plot.h) < 260.0 => g.labels.retain(|l| l.text.parse::<f32>().is_err() || l.text.ends_with(['0', '2', '4', '6', '8'])),
                    _ => {}
                }
                match set.graticule {
                    Lines::All => {}
                    Lines::Main => g.paths.retain(|p| p.level != Level::Minor),
                    Lines::None => g = Graticule::default(),
                }
                if self.bare {
                    g.labels.clear()
                }
                let g = Rc::new(g);
                cell.grat = Some((key, g.clone()));
                g
            }
        };
        // ---- scales under the trace, labels over it
        ui.draw.push_clip(r);
        paint_lines(ui, plot, &grat);
        {
            let g = self.gpu.clone();
            let scale = ui.draw.scale;
            ui.draw.hook(plot, move |h| {
                let g = g.borrow();
                let Some((.., a)) = g.made.iter().find(|m| m.0.contains(&kind)) else { return };
                let px = [plot.x * scale, plot.y * scale, plot.w * scale, plot.h * scale];
                let format = h.format;
                if let Err(e) = a.encode(h.enc, kind, &st, format, g.size, px) {
                    pn_base::loge!("scopes", "{e:#}");
                }
            });
        }
        paint_labels(ui, plot, r, &grat);
        // ---- where the pixel under the pointer is
        if let (Some(p), Some(h), true) = (&self.probe, s.pick.hover, set.focus) {
            for q in sc::locate(kind, &st, src.space, src.rendering.peak, p.rgb.map(|v| v as f64), h.x, plot.w, plot.h) {
                let c = vec2(plot.x + q[0] * plot.w, plot.y + q[1] * plot.h);
                if plot.inset(-4.0).contains(c) {
                    // (those of a histogram stand on its foot: whole)
                    let c = if family(kind) == "histogram" { vec2(c.x.clamp(r.x + 5.0, (r.r() - 5.0).max(r.x + 5.0)), c.y.clamp(r.y + 5.0, (r.b() - 5.0).max(r.y + 5.0))) } else { c };
                    ui.draw.circle_bordered(c, 4.5, Color::CLEAR, 2.5, t.bg_black);
                    ui.draw.circle_bordered(c, 3.5, Color::CLEAR, 1.0, t.text_1);
                    ui.node(Id::NONE, "focus", rect(c.x - 4.5, c.y - 4.5, 9.0, 9.0), Role::Badge, tr("scopes.focus").text, |n| {
                        n.value(num!("{:.4} {:.4}", q[0], q[1]));
                    });
                }
            }
        }
        if matches!(family(kind), "waveform" | "parade" | "histogram") && !self.bare {
            self.lines(ui, set, kind, &st, plot, src);
        }
        if family(kind) == "vector" && plot.w >= 110.0 {
            self.hue(ui, s, kind, &st, plot, r, src, serial);
        }
        if self.bare {
            // (while a slider is dragged those of the picture before; never those of another photo)
            let mine = s.clip_under_playhead().is_some_and(|c| c.contains(self.of));
            lamps(ui, s, r, self.stats.as_ref().filter(|_| mine).map(|x| &x.1))
        } else if let Some((_, x)) = self.stats.as_ref().filter(|x| x.0 == serial || s.f.playing) {
            match kind {
                Scope::Histogram => clips(ui, plot, x),
                Scope::Cie1931 | Scope::Cie1976 => out_of_gamut(ui, r, src, x),
                k if matches!(family(k), "waveform" | "parade") => light(ui, plot, &st, src, x),
                _ => {}
            }
        }
        ui.draw.pop_clip();
    }
    /// Hue and saturation in numbers: of the place under the pointer, else of the pixel under it in the viewer, else of the mean of the picture.
    #[allow(clippy::too_many_arguments)]
    fn hue(&self, ui: &mut Ui, s: &Session, kind: Scope, st: &ScopeStyle, plot: Rect, r: Rect, src: &Source, serial: u64) {
        let t = ui.theme;
        let chroma = |c: [f64; 3]| match kind {
            Scope::VectorscopeHls => sc::hls_vector(c),
            _ => {
                let v = sc::ycbcr(src.space, c);
                [v[1] as f32, v[2] as f32]
            }
        };
        let size = plot.w.min(plot.h);
        let square = rect(plot.cx() - size * 0.5, plot.cy() - size * 0.5, size, size);
        let m = ui.input.mouse;
        // (where they would lie on the targets: only while the pointer is in the scope)
        let wide = ui.draw.text.width("\u{d8} 360.0\u{b0}  100.0 %", N10).ceil() + 6.0;
        let (dx, dy) = ((plot.cx() - (r.x + wide)).max(0.0), r.b() - 15.0 - plot.cy());
        let room = dx.hypot(dy) > size * 0.55;
        let (mark, c) = if square.contains(m) && ui.over(square) {
            ("\u{2316}", sc::vector_value(st.zoom, [(m.x - square.x) / size, (m.y - square.y) / size]))
        } else if !room {
            return;
        } else if let (Some(p), true) = (&self.probe, s.pick.hover.is_some()) {
            ("\u{2316}", chroma(p.rgb.map(|v| v as f64)))
        } else if let Some((_, x)) = self.stats.as_ref().filter(|x| x.0 == serial || s.f.playing) {
            ("\u{d8}", chroma([x.r.mean, x.g.mean, x.b.mean].map(|v| v as f64)))
        } else {
            return;
        };
        let text = match sc::vector_hue(c) {
            Some([h, p]) => num!("{mark} {h:.1}\u{b0}  {p:.1} %"),
            None => format!("{mark} \u{2013}"),
        };
        let w = ui.draw.text.width(&text, N10).ceil() + 2.0;
        let b = rect(r.x + 4.0, r.b() - 15.0, w, 13.0);
        ui.draw.text_in(b, &text, N10, t.text_2, Align::Left);
        ui.node(Id::NONE, "hue", b, Role::Text, tr("scopes.hue").text, |n| {
            n.value(text.clone());
        });
    }
    /// Reference lines: dragged, added with ⌥-click, removed by their menu.
    fn lines(&mut self, ui: &mut Ui, set: &mut Setup, kind: Scope, st: &ScopeStyle, plot: Rect, src: &Source) {
        let t = ui.theme;
        let across = kind != Scope::Histogram;
        let at = |v: f32| if across { plot.y + sc::waveform_y(st, v as f64) * plot.h } else { plot.x + (1.0 - sc::waveform_y(st, v as f64)) * plot.w };
        let value = |p: Vec2| {
            let y = if across { (p.y - plot.y) / plot.h } else { 1.0 - (p.x - plot.x) / plot.w };
            sc::waveform_value(st, y.clamp(0.0, 1.0)) as f32
        };
        let hold = ui.make_id("add");
        if ui.input.mods.alt() {
            let o = ui.interact(plot, hold, Sense::CLICK).cursor(ui, Cursor::Crosshair);
            if o.pressed {
                set.lines.push((value(ui.input.mouse) * 1000.0).round() / 1000.0);
                set.refs = true;
                let n = set.lines.len();
                if n > 8 {
                    set.lines.remove(2);
                }
                ui.repaint();
                return;
            }
        }
        if !set.refs {
            return;
        }
        let mut gone = None;
        for k in 0..set.lines.len() {
            let v = set.lines[k];
            let p = at(v);
            let (lo, hi) = if across { (plot.y, plot.b()) } else { (plot.x, plot.r()) };
            if p < lo - 0.5 || p > hi + 0.5 {
                continue;
            }
            let id = ui.make_id(("line", k));
            let hit = if across { rect(plot.x, p - 5.0, plot.w, 10.0) } else { rect(p - 5.0, plot.y, 10.0, plot.h) };
            let o = ui.interact(hit, id, Sense::CLICK | Sense::DRAG | Sense::VALUE).cursor(ui, if across { Cursor::ResizeV } else { Cursor::ResizeH });
            ui.put_back(&o, &mut set.lines[k]);
            if o.double_clicked && let Some(d) = Setup::default().lines.get(k) {
                set.lines[k] = *d;
                ui.repaint();
            }
            let up = ui.nudged(id) * 0.01;
            if up != 0.0 {
                set.lines[k] = ((set.lines[k] + up).clamp(0.0, 1.0) * 1000.0).round() / 1000.0;
            }
            if o.held && o.delta != vec2(0.0, 0.0) {
                set.lines[k] = (value(ui.input.mouse) * 1000.0).round() / 1000.0;
                ui.repaint();
            }
            let hair = ui.draw.hair();
            let hot = o.hovered || o.held;
            let c = if hot { t.text_1 } else { t.grat_ref };
            let p = ui.draw.snap(p);
            if across {
                ui.draw.rect(rect(plot.x, p, plot.w, hair), c);
            } else {
                ui.draw.rect(rect(p, plot.y, hair, plot.h), c);
            }
            let text = value_text(st.scale, src, set.lines[k]);
            let w = ui.draw.text.width(&text, N10) + 8.0;
            let b = if across {
                rect(plot.r() - w, (p - 7.0).clamp(plot.y, plot.b() - 14.0), w, 14.0)
            } else {
                rect((p - w * 0.5).clamp(plot.x, plot.r() - w), plot.y, w, 14.0)
            };
            ui.draw.rrect(b, R2, t.bg_raised);
            ui.draw.text_in(b, &text, N10, if hot { t.text_1 } else { t.text_2 }, Align::Center);
            ui.node(id, ("line", k), hit, Role::Slider, tr("scopes.refs").text, |n| {
                n.value(text.clone());
                n.min_hit = 10.0;
            });
            if o.right_clicked {
                self.menu_line = Some(k);
            }
            let m = || Menu::new().item("remove", tr("scopes.remove_line").text);
            if ui.context_menu(&o, m).is_some() {
                gone = Some(k);
            }
        }
        if let Some(k) = gone {
            set.lines.remove(k);
            if set.lines.is_empty() {
                set.refs = false;
                set.lines = Setup::default().lines;
            }
        }
    }
}
fn style(set: &Setup, kind: Scope, v: &View, plot: Rect, scale: f32) -> ScopeStyle {
    let d = ScopeStyle::default();
    let (lo, hi) = (d.range[0], d.range[1]);
    let span = hi - lo;
    let range = match family(kind) {
        "waveform" | "parade" => {
            let (a, b) = ((v.y / plot.h as f64) as f32, ((v.y + plot.h as f64 / v.zy) / plot.h as f64) as f32);
            [hi - b * span, hi - a * span]
        }
        "histogram" => {
            let (a, b) = ((v.x / plot.w as f64) as f32, ((v.x + plot.w as f64 / v.zx) / plot.w as f64) as f32);
            [lo + a * span, lo + b * span]
        }
        _ => d.range,
    };
    ScopeStyle {
        intensity: set.intensity,
        colorize: set.colorize,
        scale_factor: scale,
        zoom: if family(kind) == "vector" { v.zx as f32 } else { 1.0 },
        only_75: set.only_75,
        range,
        scale: set.scale,
        cie_fill: set.cie_fill,
        ..d
    }
}
fn kind_menu(ui: &mut Ui, r: Rect, k: &mut Scope) {
    let names: Vec<Choice> = KINDS.iter().map(|k| Choice::new(name(*k), name(*k)).icon(icon(*k))).collect();
    let mut i = KINDS.iter().position(|x| x == k).unwrap_or(0);
    Dropdown::new(crate::desk::cap("scopes.type"), &names).bare().at(r).show(ui, &mut i);
    *k = KINDS[i];
}
fn intensity(ui: &mut Ui, r: Rect, v: &mut f32) {
    let t = tr("scopes.intensity");
    let mut d = ParamDesc::new("intensity", t.text, ParamKind::Float).def4([1.0; 4]).soft(0.1, 8.0).hard(0.1, 8.0);
    d.scale = pn_ui::prelude::Scale::Log;
    d.animatable = false;
    let x = ParamVal { v: [*v; 4], lo: *v, hi: *v, ..Default::default() };
    for a in ui.param_at(r, &d, &x, ParamLook::Inline) {
        match a {
            ParamAct::Set { v: n, .. } => *v = n[0].clamp(0.1, 8.0),
            ParamAct::Reset => *v = 1.0,
            _ => {}
        }
    }
}
/// A signal value in the units of the scale.
pub fn value_text(scale: Scale, src: &Source, v: f32) -> String {
    let nits = matches!(src.space.tf, pn_color::Transfer::Pq);
    match scale {
        Scale::Ire => num!("{:.1} IRE", v * 100.0),
        Scale::Code10 => format!("{:.0}", 64.0 + 876.0 * v),
        Scale::Code8 => format!("{:.0}", 16.0 + 219.0 * v),
        Scale::Full10 => format!("{:.0}", 1023.0 * v),
        Scale::Nits => nits_text(src, v),
        Scale::Auto if nits => nits_text(src, v),
        _ => num!("{:.1} %", v * 100.0),
    }
}
fn nits_text(src: &Source, v: f32) -> String {
    let l = pn_render::viewer::display_linear(src.space, src.rendering.peak, [v as f64; 3])[1];
    let white = if matches!(src.space.tf, pn_color::Transfer::Pq | pn_color::Transfer::Hlg) { 203.0 } else { 100.0 };
    let n = l * white;
    if n < 10.0 { num!("{n:.2}") } else { format!("{n:.0}") }
}
fn color(ui: &Ui, l: Level) -> Color {
    let t = ui.theme;
    match l {
        Level::Minor => t.grat_2,
        Level::Major => t.grat_1,
        Level::Reference => t.grat_ref,
        Level::Limit => t.grat_limit,
        Level::Skin => t.grat_skin,
        Level::Strong => t.text_1,
        Level::Luma => t.ch_y,
        Level::Red => t.ch_r,
        Level::Green => t.ch_g,
        Level::Blue => t.ch_b,
        Level::Cyan => t.ch_c,
        Level::Magenta => t.ch_m,
        Level::Yellow => t.ch_ye,
        l => Color::from_array(l.color()),
    }
}
fn text_color(ui: &Ui, l: Level) -> Color {
    match l {
        Level::Minor | Level::Major | Level::Reference | Level::Rec709 | Level::P3 | Level::Rec2020 => ui.theme.grat_text,
        l => color(ui, l),
    }
}
fn paint_lines(ui: &mut Ui, plot: Rect, g: &Graticule) {
    let hair = ui.draw.hair();
    let at = |q: [f32; 2]| vec2(plot.x + q[0] * plot.w, plot.y + q[1] * plot.h);
    for p in &g.paths {
        let c = color(ui, p.level);
        if let ([a, b], None) = (&p.pts[..], p.dash) {
            let (a, b) = (at(*a), at(*b));
            if a.y == b.y {
                let y = ui.draw.snap(a.y);
                ui.draw.rect(rect(a.x.min(b.x), y, (a.x - b.x).abs(), hair.max(p.width)), c);
                continue;
            }
            if a.x == b.x {
                let x = ui.draw.snap(a.x);
                ui.draw.rect(rect(x, a.y.min(b.y), hair.max(p.width), (a.y - b.y).abs()), c);
                continue;
            }
        }
        let pts: Vec<Vec2> = p.pts.iter().map(|q| at(*q)).collect();
        let w = if p.width <= 0.0 { hair } else { p.width };
        ui.draw.polyline_ex(&pts, w, &|_| c, p.closed, p.dash.map(|d| (d[0], d[1], 0.0)));
    }
    for m in &g.marks {
        let (c, p, h) = (color(ui, m.level), at(m.at), m.size * 0.5);
        match m.kind {
            MarkKind::Cross => {
                let (x, y) = (ui.draw.snap(p.x), ui.draw.snap(p.y));
                ui.draw.rect(rect(x - h, y, m.size, 1.0), c);
                ui.draw.rect(rect(x, y - h, 1.0, m.size), c);
            }
            MarkKind::Box => {
                let r = ui.draw.snap_rect(rect(p.x - h, p.y - h, m.size, m.size));
                let k = (m.size * 0.3).round();
                for (x, y, w, h) in [
                    (r.x, r.y, k, 1.0),
                    (r.x, r.y, 1.0, k),
                    (r.r() - k, r.y, k, 1.0),
                    (r.r() - 1.0, r.y, 1.0, k),
                    (r.x, r.b() - 1.0, k, 1.0),
                    (r.x, r.b() - k, 1.0, k),
                    (r.r() - k, r.b() - 1.0, k, 1.0),
                    (r.r() - 1.0, r.b() - k, 1.0, k),
                ] {
                    ui.draw.rect(rect(x, y, w, h), c);
                }
            }
        }
    }
}
/// Targets of a small vectorscope: without the 75 % boxes, the letters outside the 100 % ones.
fn tidy_targets(g: &mut Graticule, w: f32, h: f32) {
    let side = w.min(h);
    if side >= 220.0 {
        return;
    }
    // the letters stand at the 75 % targets: beyond the 100 % ones there is room
    let both = g.marks.iter().any(|m| m.size > 8.0) && g.marks.iter().any(|m| m.size < 8.0);
    let out = if both { 1.0 / 0.75 } else { 1.0 };
    if side < 170.0 && both {
        g.marks.retain(|m| m.size > 8.0 || m.kind != MarkKind::Box);
    }
    for l in &mut g.labels {
        let (x, y) = ((l.at[0] - 0.5) * w * out, (l.at[1] - 0.5) * h * out);
        let r = (x * x + y * y).sqrt();
        if r > side * 0.2 {
            l.at = [0.5 + x / w, 0.5 + y / h];
            l.align = [0.5, 0.5];
            l.offset = [x / r * 12.0, y / r * 11.0];
        }
    }
}
fn paint_labels(ui: &mut Ui, plot: Rect, r: Rect, g: &Graticule) {
    for l in &g.labels {
        let w = ui.draw.text.width(&l.text, N10);
        let x = plot.x + l.at[0] * plot.w + l.offset[0] - l.align[0] * w;
        let y = plot.y + l.at[1] * plot.h + l.offset[1] - l.align[1] * 12.0;
        let y = y.clamp(r.y, (r.b() - 12.0).max(r.y));
        let c = text_color(ui, l.level);
        ui.draw.text_in(rect(x, y, w + 1.0, 12.0), &l.text, N10, c, Align::Left);
    }
}
/// Pixels in the first and last bin.
/// What of a channel has no drawing any more, in per cent: at black, at white.
fn ends(x: &ScopeStats) -> [f32; 2] {
    let most = |f: &dyn Fn(&sc::ChannelStats) -> f32| f(&x.r).max(f(&x.g)).max(f(&x.b));
    [most(&|c| c.clipped_low_pct), most(&|c| c.clipped_high_pct)]
}
/// One lamp at either end: lit when blacks or lights are clipped. A press on it marks them in the picture.
fn lamps(ui: &mut Ui, s: &mut Session, r: Rect, x: Option<&ScopeStats>) {
    let t = ui.theme;
    let on = s.overlays.limits;
    for (i, (key, v)) in [("scopes.lamp_black", 0), ("scopes.lamp_white", 1)].into_iter().zip(x.map_or([0.0; 2], ends)).map(|((k, i), v)| (i, (k, v))) {
        let b = rect(if i == 0 { r.x } else { r.r() - 22.0 }, r.y, 22.0, 22.0);
        let id = ui.make_id(key);
        let o = ui.interact(b, id, Sense::BUTTON);
        // (less than a thousandth is a lamp in the picture, a glint)
        let c = if v > 1.0 { t.err } else if v > 0.1 { t.warn } else { t.text_4 };
        let (x0, way) = if i == 0 { (b.x + 3.0, 1.0) } else { (b.r() - 3.0, -1.0) };
        let y0 = b.y + 3.0;
        if on || o.hovered {
            ui.draw.rrect(rect(if i == 0 { b.x + 1.0 } else { b.r() - 14.0 }, b.y + 1.0, 13.0, 13.0), R2, t.bg_raised)
        }
        ui.draw.triangle(vec2(x0, y0), vec2(x0 + 9.0 * way, y0), vec2(x0, y0 + 9.0), c);
        let said = trf(key, &[("n", &num!("{v:.1}"))]);
        ui.tooltip(&o, &said, None, None);
        ui.node(id, key, b, Role::Toggle, &said, |n| {
            n.value(num!("{v:.1}")).flag(Flags::SELECTED, on);
        });
        if o.clicked {
            ui.run("viewer.limits")
        }
    }
}
fn clips(ui: &mut Ui, plot: Rect, x: &ScopeStats) {
    let t = ui.theme;
    let [lo, hi] = ends(x);
    for (v, left) in [(lo, true), (hi, false)] {
        if v <= 0.1 {
            continue;
        }
        let c = if v > 1.0 { t.err } else { t.warn };
        let text = num!("{v:.1} %");
        let w = ui.draw.text.width(&text, N10);
        if left {
            ui.draw.rect(rect(plot.x, plot.y, 4.0, 4.0), c);
            ui.draw.text_in(rect(plot.x + 7.0, plot.y - 4.0, w + 1.0, 12.0), &text, N10, c, Align::Left);
        } else {
            ui.draw.rect(rect(plot.r() - 4.0, plot.y, 4.0, 4.0), c);
            ui.draw.text_in(rect(plot.r() - 7.0 - w, plot.y - 4.0, w + 1.0, 12.0), &text, N10, c, Align::Left);
        }
    }
}
/// HDR: a mark at the brightest light of the picture (red above the peak of the display), how much that is, and how much lies above the white of the project.
fn light(ui: &mut Ui, plot: Rect, st: &ScopeStyle, src: &Source, x: &ScopeStats) {
    let Some(l) = &x.light else { return };
    let t = ui.theme;
    let over = l.max_nits > src.rendering.peak * 1.005;
    let c = if over { t.err } else { t.text_1 };
    let y = plot.y + sc::waveform_y(st, sc::signal_of_nits(src.space, src.rendering.peak, l.max_nits as f64)) * plot.h;
    let n = num!("{:.*}", if l.max_nits < 10.0 { 1 } else { 0 }, l.max_nits);
    let text = trf("scopes.peak", &[("n", &n)]);
    // (zoomed in, it may lie outside)
    if y >= plot.y - 0.5 && y <= plot.b() + 0.5 {
        let y = ui.draw.snap(y);
        ui.draw.triangle(vec2(plot.r() - 7.0, y), vec2(plot.r(), y - 4.0), vec2(plot.r(), y + 4.0), c);
        ui.node(Id::NONE, "peak", rect(plot.r() - 7.0, y - 4.0, 7.0, 8.0), Role::Badge, &text, |k| {
            k.value(n.clone());
        });
    }
    if plot.w < 150.0 || plot.h < 60.0 {
        return;
    }
    let white = trf("scopes.above_white", &[("n", &num!("{:.1}", l.above_reference_pct))]);
    let (a, b) = (rect(plot.x + 8.0, plot.y + 2.0, plot.w - 24.0, 12.0), rect(plot.x + 8.0, plot.y + 15.0, plot.w - 24.0, 12.0));
    ui.draw.text_in(a, &text, T10, c, Align::Right);
    ui.draw.text_in(b, &white, T10, t.text_3, Align::Right);
    ui.node(Id::NONE, "above_white", b, Role::Badge, &white, |k| {
        k.value(num!("{:.1}", l.above_reference_pct));
    });
}
fn out_of_gamut(ui: &mut Ui, r: Rect, src: &Source, x: &ScopeStats) {
    let t = ui.theme;
    let v = if src.space.gamut == pn_color::Gamut::Rec709 {
        x.gamut.outside_709_pct
    } else if src.space.gamut == pn_color::Gamut::P3D65 {
        x.gamut.outside_p3_pct
    } else {
        x.gamut.below_pct
    };
    let text = trf("scopes.out_of_gamut", &[("n", &num!("{v:.1}"))]);
    let c = if v > 0.1 { t.warn } else { t.text_3 };
    ui.draw.text_in(rect(r.x + 8.0, r.b() - 18.0, r.w - 16.0, 14.0), &text, T10, c, Align::Right);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grid_follows_the_size() {
        let s = Setup::default();
        // the three reference sizes of 4.7
        let two = [Scope::RgbParade, Scope::Waveform];
        let vector = [Scope::RgbParade, Scope::Vectorscope];
        assert_eq!(count(&s, 461.0, 238.0 - 28.0), 2);
        assert_eq!(grid(&two, 461.0, 210.0), (2, 1));
        assert_eq!(count(&s, 468.0, 366.0 - 28.0), 2);
        assert_eq!(grid(&two, 468.0, 338.0), (1, 2));
        assert_eq!(count(&s, 856.0, 482.0 - 28.0), 4);
        assert_eq!(grid(&s.cells[..4], 856.0, 454.0), (2, 2));
        assert_eq!((count(&Setup { count: 9, ..s.clone() }, 856.0, 454.0), grid(&s.cells, 856.0, 454.0)), (9, (3, 3)));
        // a vectorscope stands beside the other one in the square it can use
        assert_eq!(grid(&vector, 468.0, 338.0), (2, 1));
        let c = cells(&vector, rect(0.0, 0.0, 468.0, 338.0));
        assert!(c[1].w >= 230.0 && (c[0].w + c[1].w - 467.0).abs() < 1.0, "{c:?}");
        let c = cells(&vector, rect(0.0, 0.0, 461.0, 210.0));
        assert!((c[1].w - 210.0).abs() < 1.0 && c[0].w > 249.0, "{c:?}");
        assert_eq!(count(&Setup { count: 1, ..s }, 856.0, 454.0), 1);
    }
    #[test]
    fn kinds_that_clash_are_measured_apart() {
        assert_eq!(sets(&[Scope::Vectorscope, Scope::Histogram], false, false).len(), 1);
        let s = sets(&[Scope::Vectorscope, Scope::VectorscopeHls, Scope::Cie1931, Scope::Waveform], false, false);
        assert_eq!(s.len(), 2);
        assert!(s[0].0.contains(&Scope::Waveform) && s[1].0 == [Scope::VectorscopeHls] && !s[0].1);
    }
    /// The low-pass is for traces: histograms, gamuts and numbers are of the picture as it is.
    #[test]
    fn numbers_are_not_filtered() {
        use Scope::*;
        let s = sets(&[RgbParade, Vectorscope, Waveform, Histogram, Cie1931], true, false);
        let of = |k: Scope| s.iter().find(|x| x.0.contains(&k)).unwrap().1;
        assert!(of(RgbParade) && of(Vectorscope) && of(Waveform) && !of(Histogram) && !of(Cie1931), "{s:?}");
        assert_eq!(s.len(), 2, "{s:?}");
        // the share of a CIE diagram is counted in the picture, too, when nothing else is measured there
        let s = sets(&[Cie1931, Waveform], true, false);
        assert!(s.contains(&(vec![Cie1931, Histogram], false)) && s.contains(&(vec![Waveform], true)), "{s:?}");
        assert_eq!(sets(&[Waveform], true, false), [(vec![Waveform], true)]);
        // the light of HDR is of the picture as it is, too
        assert_eq!(sets(&[Waveform], true, true), [(vec![Waveform], true), (vec![Histogram], false)]);
        assert_eq!(sets(&[Waveform], false, true), [(vec![Waveform, Histogram], false)]);
    }
    #[test]
    fn zoom_narrows_the_range() {
        let plot = rect(0.0, 0.0, 100.0, 200.0);
        let s = style(&Setup::default(), Scope::Waveform, &View { x: 0.0, y: 50.0, zx: 1.0, zy: 2.0 }, plot, 2.0);
        let d = ScopeStyle::default().range;
        assert!((s.range[1] - s.range[0] - (d[1] - d[0]) / 2.0).abs() < 1e-5);
        assert!((s.range[1] - (d[1] - 0.25 * (d[1] - d[0]))).abs() < 1e-5);
    }
    #[test]
    fn setup_survives() {
        let s = Setup { cells: [Scope::Cie1976; MOST], scale: Scale::Nits, low_pass: true, graticule: Lines::Main, zoom: vec![[1.0, 2.0, 0.0, 0.25]], ..Default::default() };
        let t = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<Setup>(&t).unwrap(), s);
        assert_eq!(serde_json::from_str::<Setup>("{}").unwrap(), Setup::default());
    }
    /// A scale that 0.4.x does not know is kept where it reads nothing (it would take the whole setup for broken, and these settings are shared); it
    /// comes back here, unless 0.4.x chose another one since.
    #[test]
    fn a_scale_that_04_does_not_know_is_kept_beside() {
        let then = ["auto", "percent", "code10", "code8", "full10", "nits", "stops"];
        for scale in [Scale::Ire, Scale::Nits, Scale::Percent] {
            let s = Setup { scale, count: 4, ..Default::default() };
            let t = kept(&s).unwrap();
            let v: serde_json::Value = serde_json::from_str(&t).unwrap();
            assert!(then.contains(&v["scale"].as_str().unwrap()), "0.4 reads {t}");
            assert_eq!(read(&t).unwrap(), s);
            // 0.4.x chose another one, and kept what it does not know
            let mut v = v.clone();
            v["scale"] = serde_json::json!("nits");
            assert_eq!(read(&v.to_string()).unwrap().scale, Scale::Nits);
        }
    }
}
