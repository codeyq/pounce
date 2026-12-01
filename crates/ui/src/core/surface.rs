//! Surfaces: every container (panel, header, card, popover, banner) has its own steps for controls, wells and lines, so that a control is at
//! least 1.12:1 and a line at least 1.4:1 against what it lies on, wherever it is put.
use super::Ui;
use crate::color::Color;
use crate::theme::Theme;

/// Least contrast of a control and of a line against the container (2.2).
pub const CONTROL: f32 = 1.12;
pub const LINE: f32 = 1.4;
/// The steps of the palette meet 1.12 to two digits (bg.sel.dim on bg.popover is 1.117).
const TOLERANCE: f32 = 0.005;

/// What lies on one container.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Surface {
    /// The container itself.
    pub base: Color,
    /// Buttons, dropdowns, keycaps at rest, and under the pointer.
    pub control: Color,
    pub hover: Color,
    /// Controls that cannot be used.
    pub off: Color,
    /// Sunken fields, segmented controls.
    pub well: Color,
    /// Separators and outlines.
    pub line: Color,
}
impl Surface {
    pub fn new(t: &Theme, base: Color) -> Surface {
        let steps = [t.bg_raised, t.bg_sel_dim, t.bg_hover, t.bg_sel, t.bg_on, t.surround_10];
        let up = |from: Color, min: f32| {
            let ok = |c: &Color| c.lum() > from.lum() && c.contrast(from) >= min - TOLERANCE;
            steps.iter().copied().find(ok).unwrap_or(t.line_strong)
        };
        let control = up(base, CONTROL);
        let grey = |ratio: f32, up: bool| grey_at(base, ratio, up);
        let line = [t.line_firm, t.line_strong].into_iter().find(|c| c.contrast(base) >= LINE && c.lum() > base.lum());
        Surface {
            base,
            control,
            hover: if base == t.bg_panel { t.bg_hover } else { up(control, CONTROL) },
            off: if base == t.bg_panel { t.bg_stripe } else { base.mix(control, 0.5) },
            well: if t.bg_well.contrast(base) >= CONTROL - TOLERANCE && t.bg_well.lum() < base.lum() {
                t.bg_well
            } else {
                grey(CONTROL, false)
            },
            // between the two tokens: exactly as strong as it has to be
            line: match line {
                Some(c) if c == t.line_firm => c,
                _ => grey(LINE, true),
            },
        }
    }
}
/// The neutral grey with a contrast against a color.
fn grey_at(base: Color, ratio: f32, up: bool) -> Color {
    let grey = |v: u32| Color::hex(v << 16 | v << 8 | v);
    let ok = |v: &u32| {
        let g = grey(*v);
        (g.lum() > base.lum()) == up && g.contrast(base) >= ratio
    };
    if up { (0..256).find(ok).map_or(grey(255), grey) } else { (0..256).rev().find(ok).map_or(grey(0), grey) }
}
impl Ui {
    /// The container being drawn into.
    pub fn surface(&self) -> Surface {
        self.surface
    }
    /// Draw on a container of another color: controls, keycaps, wells and separators inside take its steps. The caller fills it.
    pub fn on_surface<R>(&mut self, base: Color, f: impl FnOnce(&mut Ui) -> R) -> R {
        let old = self.surface;
        if old.base != base {
            self.surface = self.surface_of(base);
        }
        let r = f(self);
        self.surface = old;
        r
    }
    pub(crate) fn surface_of(&mut self, base: Color) -> Surface {
        if let Some(s) = self.surfaces.iter().find(|s| s.base == base) {
            return *s;
        }
        let s = Surface::new(self.theme, base);
        if self.surfaces.len() > 32 {
            self.surfaces.clear();
        }
        self.surfaces.push(s);
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeOpts;
    #[test]
    fn every_container_shows_its_controls_and_lines() {
        for contrast in [false, true] {
            let t = Theme::get(ThemeOpts { contrast, ..Default::default() });
            let mixed = t.bg_panel.mix(t.accent, 0.12);
            for base in [
                t.bg_app,
                t.bg_well,
                t.bg_panel,
                t.bg_stripe,
                t.bg_header,
                t.bg_popover,
                t.bg_raised,
                t.bg_sel_dim,
                t.bg_sel,
                t.ok_wash,
                t.warn_wash,
                t.err_wash,
                t.info_wash,
                mixed,
            ] {
                let s = Surface::new(t, base);
                let name = base.to_hex();
                assert!(s.control.contrast(base) >= CONTROL - TOLERANCE, "control on {name}");
                assert!(s.hover.contrast(s.control) >= CONTROL - TOLERANCE, "hover on {name}");
                assert!(s.line.contrast(base) >= LINE, "line on {name}");
                // black is all there is below the darkest containers
                assert!(s.well.contrast(base) >= CONTROL - TOLERANCE || s.well == Color::hex(0), "well on {name}");
            }
            // the tokens stay where they are right
            let p = Surface::new(t, t.bg_panel);
            assert_eq!((p.control, p.hover, p.off), (t.bg_raised, t.bg_hover, t.bg_stripe));
            assert_eq!(Surface::new(t, t.bg_popover).control, t.bg_sel_dim);
            assert_eq!(p.line, t.line_firm);
        }
    }
}
