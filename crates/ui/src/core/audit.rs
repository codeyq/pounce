//! `Headless::consistency_audit`: the rules of ui-spec that a machine can check, over one built frame in both languages.
use super::grammar::{HIT_DENSE, VERBS};
use super::{Flags, Headless, Node, Role, Shortcut, Ui};
use crate::color::Color;
use crate::i18n::{Lang, lang, set_thread_lang};
use crate::render::{Clip, Inst, LayerBuf, Op, TextRun};
use pn_base::{Rect, rect};
use std::collections::{BTreeMap, BTreeSet};

/// Something that breaks a rule of the specification.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Violation {
    /// Rule or section ("G-74", "8.1").
    pub rule: &'static str,
    /// Automation path, command id or the text in question.
    pub path: String,
    pub text: String,
}
impl std::fmt::Display for Violation {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} {}: {}", self.rule, self.path, self.text)
    }
}
#[derive(Default)]
struct Out(BTreeSet<Violation>);
impl Out {
    fn add(&mut self, rule: &'static str, path: impl Into<String>, text: impl Into<String>) {
        self.0.insert(Violation { rule, path: path.into(), text: text.into() });
    }
}
impl Headless {
    /// Build the current state in every language and report every violation found. The state is left as it was.
    ///
    /// Checked: names (8.5, G-69, G-70), hit targets (2.18, G-74), reset of parameters (G-31), addresses (G-49), duplicate and reserved
    /// shortcuts (G-14), reasons (G-73), object menus (G-24), submenu depth (G-72), one primary button (1.5), values (G-76), text size
    /// (2.15), clipped and overlapping text (1.1.9), contrast (8.1), stable paths (G-16), stillness (G-95), missing icons (2.18).
    pub fn consistency_audit(&mut self, f: &mut dyn FnMut(&mut Ui)) -> Vec<Violation> {
        let mut out = Out::default();
        let before = lang();
        commands(&self.ui, &mut out);
        let mut paths: Vec<BTreeMap<String, Rect>> = vec![];
        for l in Lang::ALL {
            set_thread_lang(Some(l));
            self.ui.draw.audit = Some(vec![]);
            self.settle(2.0, f);
            if self.ui.out.repaint {
                out.add("G-95", "window", "still animating after 2 s without input");
            }
            let nodes = self.ui.tree().nodes.clone();
            for n in &nodes {
                node(n, &mut out);
            }
            menus(&nodes, &mut out);
            parameters(&nodes, &mut out);
            fields(&self.ui, &nodes, &mut out);
            icons(&self.ui, &mut out);
            texts(&self.ui, &mut out);
            paths.push(
                nodes
                    .into_iter()
                    .filter(|n| !matches!(n.role, Role::Text | Role::Badge | Role::Tooltip | Role::Toast | Role::Image))
                    .map(|n| (n.path, n.rect))
                    .collect(),
            );
        }
        for (i, l) in Lang::ALL.iter().enumerate().skip(1) {
            for (a, b, name) in [(0, i, "English"), (i, 0, l.code())] {
                for p in paths[a].keys().filter(|p| !paths[b].contains_key(*p)).take(8) {
                    out.add("G-16", p.clone(), format!("exists only in {name}: paths must not depend on the language"));
                }
            }
        }
        self.ui.draw.audit = None;
        set_thread_lang(Some(before));
        self.settle(2.0, f);
        out.0.into_iter().collect()
    }
}
/// A run of text as it was drawn.
#[derive(Clone, Debug)]
pub struct Drawn {
    pub text: String,
    pub rect: Rect,
    /// What of it is not clipped away.
    pub visible: Rect,
}
impl Headless {
    /// All text of one frame, as it is drawn now: with the dots of shortened names, in the language of the thread.
    pub fn texts_drawn(&mut self, f: &mut dyn FnMut(&mut Ui)) -> Vec<Drawn> {
        self.ui.draw.audit = Some(vec![]);
        self.step(1.0 / 60.0, f);
        let runs = self.ui.draw.audit.take().unwrap_or_default();
        runs.into_iter().map(|r| Drawn { visible: r.rect.intersect(&r.clip), text: r.text.into(), rect: r.rect }).collect()
    }
}
fn interactive(r: Role) -> bool {
    use Role::*;
    matches!(
        r,
        Button
            | Toggle
            | Checkbox
            | Radio
            | Switch
            | Slider
            | Knob
            | Fader
            | Field
            | TextArea
            | Number
            | Timecode
            | Dropdown
            | MenuItem
            | Tab
            | Row
            | TreeItem
            | Header
            | GridItem
            | Splitter
            | Color
            | Wheel
            | Curve
            | Node
            | Key
            | Ruler
            | Link
    )
}
fn node(n: &Node, out: &mut Out) {
    if n.visible.is_empty() {
        return;
    }
    let act = interactive(n.role);
    if act && n.label.trim().is_empty() {
        out.add("8.5", &n.path, format!("{} without a name", n.role.name()));
    }
    // A key is no name: 'lut', 'search' (VoiceOver reads it, in both languages).
    let seg = n.path.rsplit('/').next().unwrap_or("");
    let told = matches!(
        n.role,
        Role::Field | Role::TextArea | Role::Dropdown | Role::Slider | Role::Number | Role::Knob | Role::Fader | Role::Group
    );
    if told && n.addr.is_empty() && n.label == seg && n.label.len() > 1 && n.label.chars().all(|c| c.is_ascii_lowercase() || c == '_') {
        out.add("8.5", &n.path, format!("named by its key '{seg}'"));
    }
    if n.flags.has(Flags::UNAVAILABLE) && act && n.reason.trim().is_empty() {
        out.add("G-73", &n.path, "unavailable without a reason");
    }
    if n.path.contains('~') && act {
        out.add("G-16", &n.path, "several widgets share this path: give them keys");
    }
    let cut = n.visible.w < n.rect.w - 0.5 || n.visible.h < n.rect.h - 0.5;
    if act && !cut {
        let hit = if n.hit.is_empty() { n.rect } else { n.hit };
        let need = if n.icon_only { n.min_hit.max(22.0) } else { n.min_hit };
        let need = need.min(if n.icon_only { 22.0 } else { HIT_DENSE.max(n.min_hit) });
        if hit.w < need - 0.51 || hit.h < need - 0.51 {
            let rule = if n.icon_only { "G-74" } else { "2.18" };
            out.add(rule, &n.path, format!("target {:.0} x {:.0}, at least {need:.0} x {need:.0}", hit.w, hit.h));
        }
    }
    if n.icon_only && n.label.trim().is_empty() && n.desc.is_empty() {
        out.add("G-74", &n.path, "icon without a tooltip");
    }
    if hyphen_minus(&n.value) {
        out.add("G-76", &n.path, format!("'{}' uses a hyphen as minus sign (U+2212)", n.value));
    }
    if matches!(n.role, Role::Slider | Role::Knob | Role::Fader | Role::Wheel | Role::Curve | Role::Number | Role::Color) && !n.reset {
        out.add("G-31", &n.path, format!("{} cannot be reset", n.role.name()));
    }
}
fn hyphen_minus(s: &str) -> bool {
    let b = s.as_bytes();
    (0..b.len()).any(|i| {
        b[i] == b'-'
            && b.get(i + 1).is_some_and(|c| c.is_ascii_digit() || *c == b'.')
            && (i == 0 || matches!(b[i - 1], b' ' | b'('))
            && !dated(s)
    })
}
/// Dates, ids and file names may contain hyphens.
fn dated(s: &str) -> bool {
    s.contains('/') || s.bytes().filter(|c| *c == b'-').count() > 1
}
/// Every value control belongs to a parameter with an address.
fn parameters(nodes: &[Node], out: &mut Out) {
    let groups: BTreeSet<&str> = nodes.iter().filter(|n| n.role == Role::Group && !n.addr.is_empty()).map(|n| n.path.as_str()).collect();
    for n in nodes {
        if !matches!(n.role, Role::Slider | Role::Knob | Role::Fader | Role::Wheel | Role::Number)
            || n.visible.is_empty()
            || !n.addr.is_empty()
        {
            continue;
        }
        let mut p = n.path.as_str();
        let mut inside = false;
        while let Some(i) = p.rfind('/') {
            p = &p[..i];
            if groups.contains(p) {
                inside = true;
                break;
            }
        }
        if !inside {
            out.add("G-49", &n.path, format!("{} outside of a parameter: no address", n.role.name()));
        }
    }
    let primary: Vec<&Node> = nodes.iter().filter(|n| n.flags.has(Flags::PRIMARY) && !n.visible.is_empty()).collect();
    if primary.len() > 1 {
        out.add("1.5", &primary[1].path, format!("{} primary buttons on screen, at most one", primary.len()));
    }
}
fn menus(nodes: &[Node], out: &mut Out) {
    let open: Vec<&Node> = nodes.iter().filter(|n| n.role == Role::Menu && !n.visible.is_empty()).collect();
    if open.len() > 2 {
        out.add("G-72", &open[2].path, "submenus are at most one deep");
    }
    for m in open {
        let prefix = format!("{}/", m.path);
        let verbs: Vec<&str> = nodes
            .iter()
            .filter(|n| n.role == Role::MenuItem && n.path.starts_with(&prefix) && n.command.starts_with("object."))
            .map(|n| n.command.as_str())
            .collect();
        // The verbs of an object stand in one order; those that its kind never has are left out.
        if verbs.iter().any(|v| VERBS.contains(v)) {
            let have: Vec<&str> = verbs.iter().copied().filter(|v| VERBS.contains(v)).collect();
            let order: Vec<&str> = VERBS.iter().copied().filter(|v| have.contains(v)).collect();
            if have != order {
                out.add("G-24", &m.path, format!("object menu has {have:?}, the order is {VERBS:?}"));
            }
        }
    }
}
/// Text fields are reachable with Tab.
fn fields(ui: &Ui, nodes: &[Node], out: &mut Out) {
    for n in
        nodes.iter().filter(|n| matches!(n.role, Role::Field | Role::TextArea) && !n.visible.is_empty() && !n.flags.has(Flags::UNAVAILABLE))
    {
        if !ui.m.focusables.iter().any(|f| f.id == n.id) {
            out.add("8.4", &n.path, "not reachable with the keyboard");
        }
    }
}
fn icons(ui: &Ui, out: &mut Out) {
    for i in &ui.draw.missing_icons {
        out.add("2.18", i.clone(), "no such icon");
    }
}
/// Reserved by macOS.
const RESERVED: &[&str] = &[
    "cmd+q",
    "cmd+h",
    "alt+cmd+h",
    "cmd+m",
    "cmd+tab",
    "cmd+space",
    "ctrl+space",
    "cmd+`",
    "ctrl+cmd+space",
    "shift+cmd+3",
    "shift+cmd+4",
    "shift+cmd+5",
    "ctrl+up",
    "ctrl+down",
    "ctrl+left",
    "ctrl+right",
    "ctrl+cmd+q",
    "alt+cmd+escape",
];
fn commands(ui: &Ui, out: &mut Out) {
    for (s, a, b) in ui.cmds.conflicts() {
        out.add("G-14", s.label(), format!("bound to {a} and {b}"));
    }
    let reserved: Vec<Shortcut> = RESERVED.iter().filter_map(|s| Shortcut::parse(s)).collect();
    let mut names: BTreeMap<(u8, &str), &str> = BTreeMap::new();
    for c in ui.cmds.iter() {
        if c.en.is_empty() || c.zh.is_empty() {
            out.add("G-69", c.id, "needs a Chinese and an English name");
        }
        if !c.en.is_ascii() && c.en.chars().any(|x| ('\u{4e00}'..='\u{9fff}').contains(&x)) {
            out.add("G-70", c.id, "Chinese in the English name");
        }
        if title_case(c.en, c.zh) {
            out.add("G-70", c.id, format!("'{}' is not sentence case", c.en));
        }
        for (k, n) in [(0u8, c.en), (1, c.zh)] {
            if let Some(o) = names.insert((k, n), c.id) {
                if o != c.id && !c.hidden {
                    out.add("G-70", c.id, format!("same name as {o}: '{n}'"));
                }
            }
        }
        if !c.icon.is_empty() && ui.draw.icons.find(c.icon).is_none() {
            out.add("2.18", c.id, format!("no icon '{}'", c.icon));
        }
        for s in ui.cmds.shortcuts(c.id) {
            if reserved.contains(s) {
                out.add("G-14", c.id, format!("{} belongs to macOS", s.label()));
            }
        }
    }
}
/// Every longer word capitalised.
/// Names are written the same in Chinese, or belong to Apple.
fn title_case(en: &str, zh: &str) -> bool {
    let en = &en.replace("Live Photo", "photo");
    const MACOS: &[&str] = &["Finder", "Dock", "Services", "Spotlight"];
    let plain = |w: &&str| w.chars().next().is_some_and(char::is_alphabetic) && w.len() > 3 && !zh.contains(w) && !MACOS.contains(w);
    let mut words = en.split(' ');
    let first = words.next().is_some_and(|w| w.len() > 3);
    let w: Vec<&str> = words.filter(plain).collect();
    first && !w.is_empty() && w.iter().all(|w| w.chars().next().is_some_and(char::is_uppercase) && !w.chars().all(char::is_uppercase))
}
fn unhalf(h: u16) -> f32 {
    let (s, e, m) = ((h >> 15) as u32, (h >> 10 & 31) as u32, (h & 1023) as u32);
    let v = match e {
        0 => m as f32 * 2f32.powi(-24),
        31 => f32::MAX,
        _ => (1.0 + m as f32 / 1024.0) * 2f32.powi(e as i32 - 15),
    };
    if s == 1 { -v } else { v }
}
fn color(c: [u16; 4]) -> Color {
    let c = c.map(unhalf);
    Color { r: c[0], g: c[1], b: c[2], a: c[3] }
}
/// What lies under a point when a text run is drawn. None = a picture.
fn backdrop(layers: &[LayerBuf], clips: &[Clip], run: &TextRun, at: (f32, f32), base: Color) -> Option<Color> {
    let mut bg = Some(base);
    let inside = |r: &[f32; 4]| at.0 >= r[0] && at.0 < r[2] && at.1 >= r[1] && at.1 < r[3];
    let target = layers.iter().position(|l| l.seq as usize == run.layer)?;
    let cover = |bg: &mut Option<Color>, i: &Inst| {
        if !inside(&i.rect) || !inside(&clips[i.clip as usize].rect) {
            return;
        }
        match i.kind & 255 {
            // rect
            0 => {
                let c = color(i.c0);
                let c = if i.kind & (1 << 8) != 0 { c.mix(color(i.c1), 0.5) } else { c };
                if i.kind & (1 << 9 | 1 << 11) != 0 && c.a > 0.3 {
                    *bg = None;
                } else if c.a >= 0.99 {
                    *bg = Some(c.alpha(1.0));
                } else if c.a > 0.0 {
                    *bg = bg.map(|b| c.over(b));
                }
            }
            // image, checker
            6 | 8 => *bg = None,
            _ => {}
        }
    };
    for (k, l) in layers[..=target].iter().enumerate() {
        let stop = if k == target { run.at } else { usize::MAX };
        if l.z > layers[target].z {
            break;
        }
        for op in &l.ops {
            match op {
                Op::Batch { first, count, .. } | Op::Flat { first, count, .. } => {
                    for n in *first as usize..(*first + *count) as usize {
                        if n >= stop {
                            return bg;
                        }
                        cover(&mut bg, &l.insts[n]);
                    }
                }
                Op::Shader { rect, clip, .. } | Op::Hook { rect, clip, .. } => {
                    if inside(rect) && inside(&clips[*clip as usize].rect) {
                        bg = None;
                    }
                }
            }
        }
    }
    bg
}
/// What a piece of text or an icon is drawn in, and what it lies on.
#[derive(Clone, Debug)]
pub struct Contrast {
    pub text: String,
    pub icon: bool,
    pub rect: Rect,
    pub ink: Color,
    pub ground: Color,
    pub is: f32,
    /// At least so much (8.1).
    pub need: f32,
}
impl Contrast {
    pub fn weak(&self) -> bool {
        self.is < self.need - 0.05
    }
    pub fn says(&self) -> String {
        format!("contrast {:.2} of {} on {}, at least {}", self.is, self.ink.to_hex(), self.ground.to_hex(), self.need)
    }
}
/// None: it lies on a picture.
fn contrast(ui: &Ui, r: &TextRun, at: (f32, f32)) -> Option<Contrast> {
    let ground = backdrop(&ui.draw.layers, &ui.draw.clips, r, at, ui.theme.bg_app)?;
    // what is written on pictures and signals has their colours
    let themes = [ui.theme, ui.theme.picture()];
    let quiet = r.icon || r.size >= 18.0 || themes.iter().any(|t| same(r.color, t.text_4));
    // Semantic text on its own wash is below 4.5 by the values of 2.5 (err: 3.92); C-24 asks for it.
    let wash = themes.iter().flat_map(|t| [(t.err, t.err_wash), (t.warn, t.warn_wash), (t.ok, t.ok_wash), (t.info, t.info_wash)]).any(|(a, b)| same(r.color, a) && same(ground, b));
    let need = if quiet {
        3.0
    } else if wash {
        3.9
    } else {
        4.5
    };
    Some(Contrast { text: r.text.to_string(), icon: r.icon, rect: r.rect, ink: r.color, ground, is: r.color.over(ground).contrast(ground), need })
}
impl Headless {
    /// Every text and icon of one frame that does not lie on a picture, with what it lies on.
    pub fn contrasts(&mut self, f: &mut dyn FnMut(&mut Ui)) -> Vec<Contrast> {
        (self.ui.draw.audit, self.ui.draw.audit_icons) = (Some(vec![]), true);
        self.step(1.0 / 60.0, f);
        let runs = self.ui.draw.audit.take().unwrap_or_default();
        self.ui.draw.audit_icons = false;
        let s = self.ui.draw.scale;
        runs.iter()
            .filter(|r| !r.text.trim().is_empty())
            .filter_map(|r| {
                let v = r.rect.intersect(&r.clip);
                if v.w > 1.0 && v.h > 1.0 { contrast(&self.ui, r, (v.cx() * s, v.cy() * s)) } else { None }
            })
            .collect()
    }
}
fn texts(ui: &Ui, out: &mut Out) {
    let s = ui.draw.scale;
    let Some(runs) = &ui.draw.audit else { return };
    let vis: Vec<(&TextRun, Rect)> = runs.iter().map(|r| (r, r.rect.intersect(&r.clip))).filter(|(_, v)| v.w > 1.0 && v.h > 1.0).collect();
    for (r, v) in &vis {
        let name = || r.text.chars().take(40).collect::<String>();
        if r.text.trim().is_empty() {
            continue;
        }
        if r.size < 9.99 * ui.opts.scale.min(1.0) && r.size >= 2.0 {
            out.add("2.15", name(), format!("text of {:.1} pt, at least 10", r.size));
        }
        let c = [r.clip.x - r.rect.x, r.clip.y - r.rect.y, r.rect.r() - r.clip.r(), r.rect.b() - r.clip.b()];
        if (0..4).any(|i| c[i] > 1.0 && !r.scroll[i]) {
            out.add("1.1.9", name(), format!("text is cut off at {:.0},{:.0}", r.rect.x, r.rect.y));
        }
        if hyphen_minus(&r.text) {
            out.add("G-76", name(), "hyphen used as minus sign (U+2212)");
        }
        let at = (v.cx() * s, v.cy() * s);
        if let Some(c) = contrast(ui, r, at).filter(Contrast::weak) {
            out.add("8.1", name(), c.says());
        }
    }
    // Overlaps, in one layer.
    let mut order: Vec<usize> = (0..vis.len()).collect();
    order.sort_by(|a, b| vis[*a].1.x.total_cmp(&vis[*b].1.x));
    for (k, i) in order.iter().enumerate() {
        let (a, va) = vis[*i];
        for j in &order[k + 1..] {
            let (b, vb) = vis[*j];
            if vb.x > va.r() {
                break;
            }
            let x = va.intersect(&vb);
            if a.layer == b.layer
                && x.w > 2.0
                && x.h > 2.0
                && !(a.text == b.text && (a.rect.x - b.rect.x).abs() < 2.0)
                && !covered(ui, a, b, &x)
            {
                out.add(
                    "1.1.9",
                    a.text.chars().take(30).collect::<String>(),
                    format!("overlaps '{}' at {:.0},{:.0}", b.text.chars().take(30).collect::<String>(), x.x, x.y),
                );
            }
        }
    }
}
/// Something opaque was drawn between two runs: the lower one is hidden, not overlapped.
fn covered(ui: &Ui, a: &TextRun, b: &TextRun, x: &Rect) -> bool {
    let Some(l) = ui.draw.layers.iter().find(|l| l.seq as usize == a.layer) else { return false };
    let (lo, hi) = (a.at.min(b.at), a.at.max(b.at));
    let s = ui.draw.scale;
    let q = rect(x.x * s, x.y * s, x.w * s, x.h * s);
    l.insts[lo.min(l.insts.len())..hi.min(l.insts.len())].iter().any(|i| {
        i.kind & 255 == 0
            && unhalf(i.c0[3]) > 0.5
            && i.rect[0] <= q.x + 1.0
            && i.rect[1] <= q.y + 1.0
            && i.rect[2] >= q.r() - 1.0
            && i.rect[3] >= q.b() - 1.0
    })
}
fn same(a: Color, b: Color) -> bool {
    (a.r - b.r).abs() + (a.g - b.g).abs() + (a.b - b.b).abs() < 0.01
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::{Place, cmd};
    use crate::theme::*;
    use crate::widgets::*;

    fn rules(v: &[Violation]) -> Vec<&'static str> {
        let mut r: Vec<_> = v.iter().map(|v| v.rule).collect();
        r.dedup();
        r
    }
    #[test]
    fn clean_panel_has_no_violations() {
        let mut h = Headless::new(400.0, 300.0, 2.0);
        let mut on = true;
        let mut x = 0.5;
        const D: ParamDesc = ParamDesc::float("gain", "Gain").range(0.0, 1.0);
        let v = h.consistency_audit(&mut |ui| {
            let s = ui.screen();
            ui.draw.rect(s, ui.theme.bg_panel);
            ui.column(s.inset(10.0), |ui| {
                Button::new("Add to queue##add").show(ui);
                Toggle::new("Snapping##snap").show(ui, &mut on);
                ui.param(&D, &mut x);
            });
        });
        assert_eq!(v, vec![], "{v:#?}");
    }
    #[test]
    fn names_are_no_title_case() {
        assert!(title_case("Render Every File", "渲染全部文件") && title_case("Show Panel", "显示面板"));
        assert!(!title_case("About Pounce", "关于 Pounce") && !title_case("Show in Finder", "在访达中显示"));
        assert!(!title_case("Export LUT", "导出 LUT") && !title_case("Render every file", "渲染全部文件"));
    }
    #[test]
    fn finds_what_is_wrong() {
        let mut h = Headless::new(400.0, 300.0, 2.0);
        h.ui.cmds.register(&[cmd("a.one", "Render Every File", "做").key("cmd+q"), cmd("a.two", "Other thing", "另").key("cmd+q")]);
        let v = h.consistency_audit(&mut |ui| {
            let s = ui.screen();
            ui.draw.rect(s, ui.theme.bg_panel);
            // too small, no name, dark text, overlapping, cut off, hyphen
            let id = ui.make_id("x");
            let r = rect(10.0, 10.0, 8.0, 8.0);
            ui.interact(r, id, crate::core::Sense::CLICK);
            ui.node(id, "x", r, Role::Button, "", |_| {});
            ui.draw.text(10.0, 60.0, "dark", T11, ui.theme.bg_hover);
            ui.draw.text(60.0, 60.0, "overlap", T11, ui.theme.text_1);
            ui.draw.text(70.0, 62.0, "overlap too", T11, ui.theme.text_1);
            ui.draw.text(60.0, 90.0, "-12.5 dB", N11, ui.theme.text_1);
            ui.draw.push_clip(rect(10.0, 100.0, 20.0, 20.0));
            ui.draw.text(12.0, 115.0, "much too long", T11, ui.theme.text_1);
            ui.draw.pop_clip();
            Button::new("First").primary().at(rect(200.0, 10.0, 80.0, 22.0)).show(ui);
            Button::new("Second").primary().at(rect(200.0, 40.0, 80.0, 22.0)).show(ui);
            let _ = Place::Auto;
        });
        let r = rules(&v);
        for want in ["1.1.9", "1.5", "2.18", "8.1", "8.5", "G-14", "G-70", "G-76"] {
            assert!(r.contains(&want), "{want} not in {v:#?}");
        }
    }
}
