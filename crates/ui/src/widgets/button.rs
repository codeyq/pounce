//! Buttons and icon buttons (C-01).
use super::*;
use crate::color::Color;
use crate::core::{CmdKind, RectExt, Sense};
use crate::render::Align;
use crate::theme::*;
use pn_base::{rect, vec2};

// ------------------------------------------------------------------ buttons
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum ButtonKind {
    Primary,
    #[default]
    Secondary,
    Ghost,
    Destructive,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum CtlSize {
    S,
    #[default]
    M,
    L,
}
/// Text button (C-02).
pub struct Button<'a> {
    cap: Caption<'a>,
    kind: ButtonKind,
    size: CtlSize,
    icon: &'a str,
    on: bool,
    busy: Option<&'a str>,
    cmd: Option<&'a str>,
    short: Option<&'a str>,
    a: Attr<'a>,
}
crate::attrs!(Button);
impl<'a> Button<'a> {
    pub fn new(cap: impl Into<Caption<'a>>) -> Self {
        Button {
            cap: cap.into(),
            kind: ButtonKind::Secondary,
            size: CtlSize::M,
            icon: "",
            on: false,
            busy: None,
            cmd: None,
            short: None,
            a: Attr::default(),
        }
    }
    /// Button that runs a command: name, icon, tooltip, state and reason come from the registry.
    pub fn cmd(id: &'a str) -> Self {
        Button { cmd: Some(id), ..Button::new(Caption::keyed(id, id)) }
    }
    /// Words on the button where the name does not fit; the name stays what it is called, and its tooltip. No icon.
    pub fn short(mut self, text: &'a str) -> Self {
        self.short = Some(text);
        self
    }
    pub fn kind(mut self, k: ButtonKind) -> Self {
        self.kind = k;
        self
    }
    pub fn primary(self) -> Self {
        self.kind(ButtonKind::Primary)
    }
    pub fn ghost(self) -> Self {
        self.kind(ButtonKind::Ghost)
    }
    pub fn destructive(self) -> Self {
        self.kind(ButtonKind::Destructive)
    }
    pub fn small(mut self) -> Self {
        self.size = CtlSize::S;
        self
    }
    pub fn large(mut self) -> Self {
        self.size = CtlSize::L;
        self
    }
    pub fn icon(mut self, i: &'a str) -> Self {
        self.icon = i;
        self
    }
    /// Engaged state of a toggle button.
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
    /// Work in progress: shows a clock and the verb, not clickable.
    pub fn busy(mut self, verb: Option<&'a str>) -> Self {
        self.busy = verb;
        self
    }
    fn measure(&self) -> (f32, f32, f32) {
        match self.size {
            CtlSize::S => (dim::CTL_S, 8.0, 44.0),
            CtlSize::M => (dim::CTL, 10.0, 56.0),
            CtlSize::L => (dim::CTL_L, 14.0, 72.0),
        }
    }
    /// As wide as its name in the language that is shown: for a place that is not as wide as it happens to be in English.
    pub fn wide(&self, ui: &mut Ui) -> f32 {
        let name = self.cmd.map(|c| (ui.cmds.label(c).to_string(), ui.cmds.get(c).map_or("", |d| d.icon)));
        let (text, icon) = name.as_ref().map_or((self.cap.text, self.icon), |n| (&*n.0, if self.icon.is_empty() { n.1 } else { self.icon }));
        let (_, pad, min) = self.measure();
        let w = ui.draw.text.width(text, T11.weight(if self.kind == ButtonKind::Primary { 600 } else { 500 })).ceil();
        (w + if icon.is_empty() { 0.0 } else { 20.0 } + 2.0 * pad).max(min)
    }
    pub fn show(self, ui: &mut Ui) -> Response {
        let t = ui.theme;
        let (h, pad, min) = self.measure();
        let mut a = self.a;
        let (mut on, mut icon) = (self.on, self.icon);
        let (name, reason, desc);
        let mut text = self.cap.text;
        if let Some(c) = self.cmd {
            name = ui.cmds.label(c);
            let st = ui.cmds.state(c);
            let def = ui.cmds.get(c).copied();
            desc = def.map_or("", |d| d.help());
            reason = st.reason.clone();
            text = &name;
            on |= st.on.unwrap_or(false);
            if icon.is_empty() {
                icon = def.map_or("", |d| d.icon);
            }
            a.reason = a.reason.or(reason.as_deref());
            a.shortcut = a.shortcut.or(ui.cmds.shortcut(c)).filter(|s| ui.cmds.free(*s));
            a.command = c;
            if a.tip.is_empty() {
                a.tip = desc;
            }
        }
        let called = text;
        if let Some(s) = self.short {
            (text, icon) = (s, "");
            if a.tip.is_empty() {
                a.tip = called;
            }
        }
        let weight = if self.kind == ButtonKind::Primary { 600 } else { 500 };
        let f = T11.weight(weight);
        let tw = ui.draw.text.width(text, f).ceil();
        let iw = if icon.is_empty() { 0.0 } else { 14.0 + if text.is_empty() { 0.0 } else { 6.0 } };
        let (r, id) = ui.begin_ctl(&a, self.cap.key, (tw + iw + 2.0 * pad).max(min), h);
        if let Some(c) = self.cmd {
            ui.runs(id, c);
        }
        let sense = if self.busy.is_some() { Sense::HOVER } else { Sense::BUTTON };
        // Small buttons react one point further out (2.18).
        let hit = r.inset2(0.0, -((20.0 - r.h) * 0.5).max(0.0));
        let mut o = ui.interact(hit, id, sense);
        o.rect = r;
        let hv = if o.unavailable { 0.0 } else { ui.hover(id, o.hovered) };
        let down = o.held && o.hovered;
        let sf = ui.surface();
        let (fill, ink) = match self.kind {
            _ if o.unavailable => (if self.kind == ButtonKind::Ghost { Color::CLEAR } else { sf.off }, t.text_4),
            ButtonKind::Primary => (if down { t.accent_lo } else { t.accent.mix(t.accent_hi, hv) }, t.text_inv),
            ButtonKind::Secondary if on => (if down { t.bg_pressed } else { t.bg_on }, t.text_1),
            ButtonKind::Secondary => (if down { t.bg_pressed } else { sf.control.mix(sf.hover, hv) }, t.text_1),
            ButtonKind::Ghost if on => (if down { t.bg_pressed } else { t.bg_on }, t.text_1),
            ButtonKind::Ghost => (if down { t.bg_pressed } else { sf.hover.alpha(hv) }, if hv > 0.5 || down { t.text_1 } else { t.text_2 }),
            ButtonKind::Destructive => (if down { t.bg_pressed } else { sf.control.mix(t.err_wash, hv) }, t.err),
        };
        ui.draw.rrect(r, R3, fill);
        if !o.unavailable && self.kind != ButtonKind::Primary {
            ui.rest_outline(r, R3);
        }
        let icon_c = if on && !o.unavailable { if hv > 0.5 { t.accent_hi } else { t.accent } } else { ink };
        match self.busy {
            Some(v) => {
                let vw = ui.draw.text.width(v, f).ceil().min(r.w - 20.0 - 8.0);
                let mut c = r.centered(14.0 + 6.0 + vw, r.h);
                let i = c.cut_l(14.0);
                ui.draw.icon(i, "clock", 14.0, ink);
                c.cut_l(6.0);
                ui.draw.text_in(c, v, f, ink, Align::Left);
            }
            None => {
                // (a name that has no room beside its icon stands alone: the words say more)
                let room = r.w - 2.0 * (pad - 4.0);
                let (iw, icon) = if tw + iw > room && tw > 0.0 && tw <= room { (0.0, "") } else { (iw, icon) };
                let w = (tw + iw).min(room);
                let mut c = r.centered(w, r.h);
                if !icon.is_empty() {
                    let i = c.cut_l(14.0);
                    ui.draw.icon(i, icon, 14.0, icon_c);
                    c.cut_l(6.0);
                }
                ui.draw.text_in(c, text, f, ink, if icon.is_empty() { Align::Center } else { Align::Left });
            }
        }
        let cmd = self.cmd;
        if o.clicked {
            if let Some(c) = cmd {
                ui.run(c);
            }
        }
        let kind = self.kind;
        ui.end_ctl(&a, &o, self.cap.key, called, if on { Role::Toggle } else { Role::Button }, false, |n| {
            n.flag(Flags::CHECKED, on).hit(hit).command = cmd.unwrap_or("").into();
            if kind == ButtonKind::Primary {
                n.flag(Flags::PRIMARY, true);
            }
        });
        o
    }
}

/// Icon button (C-01).
pub struct IconButton<'a> {
    icon: &'a str,
    cap: Caption<'a>,
    size: CtlSize,
    on: bool,
    mixed: bool,
    alert: bool,
    menu: bool,
    letter: bool,
    tint: Option<Color>,
    cmd: Option<&'a str>,
    a: Attr<'a>,
}
crate::attrs!(IconButton);
impl<'a> IconButton<'a> {
    /// The name is the tooltip and what assistive technology reads.
    pub fn new(icon: &'a str, cap: impl Into<Caption<'a>>) -> Self {
        IconButton {
            icon,
            cap: cap.into(),
            size: CtlSize::M,
            on: false,
            mixed: false,
            alert: false,
            menu: false,
            letter: false,
            tint: None,
            cmd: None,
            a: Attr::default(),
        }
    }
    /// Letter instead of an icon (M, S, R, channel toggles).
    pub fn letter(letter: &'a str, cap: impl Into<Caption<'a>>) -> Self {
        IconButton { letter: true, ..IconButton::new(letter, cap) }
    }
    pub fn cmd(id: &'a str) -> Self {
        IconButton { cmd: Some(id), ..IconButton::new("", Caption::keyed(id, id)) }
    }
    pub fn small(mut self) -> Self {
        self.size = CtlSize::S;
        self
    }
    pub fn large(mut self) -> Self {
        self.size = CtlSize::L;
        self
    }
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
    pub fn mixed(mut self, on: bool) -> Self {
        self.mixed = on;
        self
    }
    /// Alert state (record armed).
    pub fn alert(mut self, on: bool) -> Self {
        self.alert = on;
        self
    }
    /// Has a menu: shows the corner triangle; pressing it sets `right_clicked`.
    pub fn menu(mut self) -> Self {
        self.menu = true;
        self
    }
    /// Glyph color when engaged (letters of channels, warn for mute).
    pub fn tint(mut self, c: Color) -> Self {
        self.tint = Some(c);
        self
    }
    pub fn show(self, ui: &mut Ui) -> Response {
        let t = ui.theme;
        let mut a = self.a;
        let (mut on, mut icon) = (self.on, self.icon);
        let (name, reason, desc);
        let mut text = self.cap.text;
        if let Some(c) = self.cmd {
            name = ui.cmds.label(c);
            let st = ui.cmds.state(c);
            let def = ui.cmds.get(c).copied();
            desc = def.map_or("", |d| d.help());
            reason = st.reason.clone();
            text = &name;
            on |= st.on.unwrap_or(false);
            if icon.is_empty() {
                icon = def.map_or("", |d| d.icon);
            }
            a.reason = a.reason.or(reason.as_deref());
            a.shortcut = a.shortcut.or(ui.cmds.shortcut(c)).filter(|s| ui.cmds.free(*s));
            a.command = c;
            if a.tip.is_empty() {
                a.tip = desc;
            }
        }
        let (bx, ic) = match self.size {
            CtlSize::S => (18.0f32, 12.0),
            CtlSize::M => (22.0, 16.0),
            CtlSize::L => (28.0, 16.0),
        };
        // Drawn 18, placed and pressed like 22 (2.18).
        let flow = matches!(a.place, Place::Auto);
        let (r, id) = ui.begin_ctl(&a, self.cap.key, if flow { bx.max(22.0) } else { bx }, if flow { bx.max(22.0) } else { bx });
        if let Some(c) = self.cmd {
            ui.runs(id, c);
        }
        let r = if flow { ui.draw.snap_rect(r.centered(bx, bx)) } else { r };
        // Visually smaller buttons keep the 22 pt target (G-74).
        let hit = r.centered(r.w.max(22.0), r.h.max(22.0));
        let mut o = ui.interact(hit, id, Sense::BUTTON);
        o.rect = r;
        let hv = if o.unavailable { 0.0 } else { ui.hover(id, o.hovered) };
        let down = o.held && o.hovered;
        // The corner triangle opens the menu, the icon runs the default.
        if self.menu && o.pressed && ui.input.mouse.x > r.r() - 8.0 && ui.input.mouse.y > r.b() - 8.0 {
            o.right_clicked = true;
            ui.release();
        }
        let lit = on && !self.mixed;
        let fill = if o.unavailable {
            Color::CLEAR
        } else if down {
            t.bg_pressed
        } else if self.alert {
            t.err_wash
        } else if on || self.mixed {
            t.bg_on
        } else {
            ui.surface().hover.alpha(hv)
        };
        if fill.a > 0.0 {
            ui.draw.rrect(r, R3, fill);
        }
        let tint = self.tint.unwrap_or(t.accent);
        let ink = if o.unavailable {
            t.text_4
        } else if self.alert {
            t.err
        } else if lit {
            if hv > 0.5 && self.tint.is_none() { t.accent_hi } else { tint }
        } else if self.mixed {
            t.text_2
        } else if hv > 0.5 || down {
            t.text_1
        } else {
            t.text_2
        };
        if self.letter {
            ui.draw.text_in(r, icon, T11.weight(600), ink, Align::Center);
        } else {
            ui.draw.icon(r, icon, ic, ink);
        }
        if self.mixed {
            ui.draw.rect(rect(r.r() - 4.0, r.b() - 4.0, 2.0, 2.0), t.text_2);
        }
        if self.menu {
            let (x, y) = (r.r() - 2.0, r.b() - 2.0);
            ui.draw.triangle(vec2(x - 5.0, y - 3.0), vec2(x, y - 3.0), vec2(x - 2.5, y), t.text_3);
        }
        let cmd = self.cmd;
        if o.clicked {
            if let Some(c) = cmd {
                ui.run(c);
            }
        }
        let toggle = on || self.mixed || cmd.and_then(|c| ui.cmds.get(c)).is_some_and(|d| d.kind != CmdKind::Action);
        ui.end_ctl(&a, &o, self.cap.key, text, if toggle { Role::Toggle } else { Role::Button }, true, |n| {
            n.flag(Flags::CHECKED, lit).flag(Flags::MIXED, self.mixed).hit(hit).command = cmd.unwrap_or("").into();
            n.icon_only = true;
        });
        o
    }
}
