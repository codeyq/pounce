//! Flags: small upright marks in the colours of the labels. Their own colours may come close to what they stand on, so each has an edge of one
//! device pixel that is seen there: 3:1 (8.1) on every ground.
use crate::browser::card::label_color;
use pn_model::LabelColor;
use pn_ui::color::Color;
use pn_ui::prelude::*;
use pn_ui::theme::Theme;

const W: f32 = 5.0;
const H: f32 = 8.0;
const STEP: f32 = 7.0;

/// The ink of what they stand on where it is seen, else what is.
pub fn edge(t: &Theme, ground: Color, ink: Color) -> Color {
    let k = |c: Color| c.over(ground).contrast(ground);
    [ink, t.text_1, t.text_inv].into_iter().find(|c| k(*c) >= 3.0).unwrap_or(if k(t.text_1) >= k(t.text_inv) { t.text_1 } else { t.text_inv })
}
/// Draws them from `x` around `cy`; how wide they are.
pub fn draw(ui: &mut Ui, x: f32, cy: f32, v: &[LabelColor], ground: Color, ink: Color) -> f32 {
    let (hair, e) = (ui.draw.hair(), edge(ui.theme, ground, ink));
    let mut at = x;
    for k in v.iter().filter_map(|c| label_color(ui.theme, *c)) {
        let r = rect(at, cy - H * 0.5, W, H);
        ui.draw.rrect(r, 1.0, k);
        ui.draw.stroke(r, 1.0, hair, e);
        at += STEP;
    }
    at - x
}
/// The same over a picture, on a plate.
pub fn plated(ui: &mut Ui, x: f32, y: f32, v: &[LabelColor]) -> f32 {
    let n = v.iter().filter(|c| label_color(ui.theme, **c).is_some()).count();
    if n == 0 {
        return 0.0;
    }
    ui.beside_pictures(|ui| {
        let t = ui.theme;
        let w = n as f32 * STEP + 4.0;
        ui.draw.rrect(rect(x, y, w, 16.0), R2, t.plate);
        draw(ui, x + 3.0, y + 8.0, v, t.plate.over(Color::gray(0.5)), t.text_1);
        w
    })
}

#[cfg(test)]
mod tests {
    use super::super::clip::shade;
    use super::*;
    /// 3:1 on every ground, in every theme: heads and bodies of every kind of clip, as they are, off, dimmed, locked, selected; rows of the
    /// pool; plates over any picture.
    #[test]
    fn they_are_seen_on_every_ground() {
        let kinds = [CLIP_VIDEO, CLIP_AUDIO, CLIP_TITLE, CLIP_GENERATOR, CLIP_ADJUSTMENT, CLIP_COMPOUND, CLIP_MULTICAM, CLIP_SUBTITLE];
        let (mut bad, mut seen) = (vec![], 0);
        for (neutral, contrast, inactive) in [(false, false, false), (true, false, false), (false, true, false), (true, true, false), (false, false, true), (true, true, true)] {
            let t = Theme::get(ThemeOpts { neutral, contrast, inactive, light: false });
            let mut grounds: Vec<(String, Color, Color)> = vec![("held".into(), t.sel_fill, t.text_inv)];
            for (i, k) in kinds.iter().enumerate() {
                for s in 0..8 {
                    let (off, dim, locked) = (s & 1 > 0, s & 2 > 0, s & 4 > 0);
                    let c = shade(t, *k, off, dim, locked);
                    let ink = if off { t.text_3 } else { t.text_1 };
                    grounds.push((format!("head {i} off {off} dim {dim} locked {locked}"), c.head, ink));
                    grounds.push((format!("body {i} off {off} dim {dim} locked {locked}"), c.body, ink));
                }
            }
            grounds.extend([("panel", t.bg_panel), ("stripe", t.bg_stripe), ("hover", t.bg_hover), ("selected", t.bg_sel), ("offline", t.bg_stripe)].map(|(n, g)| (n.to_string(), g, t.text_1)));
            grounds.extend([0.0, 0.25, 0.5, 0.75, 1.0].map(|g| (format!("plate over {g}"), t.plate.over(Color::gray(g)), t.text_1)));
            for (name, ground, ink) in grounds {
                let e = edge(t, ground, ink);
                let k = e.over(ground).contrast(ground);
                seen += 1;
                if k < 3.0 {
                    bad.push(format!("{name} (neutral {neutral} contrast {contrast} inactive {inactive}): {k:.2}"));
                }
            }
        }
        assert!(bad.is_empty(), "{} of {seen}:\n{}", bad.len(), bad.join("\n"));
        // without the edge it would not be so: the test tests something
        let t = Theme::get(ThemeOpts::default());
        let weak = LABELS.iter().filter(|l| l.chip(t).contrast(t.sel_fill) < 3.0).count();
        assert!(weak >= 10, "only {weak} of the colours are close to a held strip");
    }
}
