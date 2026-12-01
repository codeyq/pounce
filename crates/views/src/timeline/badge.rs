//! The badge of keyframes in the name strip of a clip (6.5, 6.14): a button, seen on every ground that a clip can have.
use super::prelude::*;

/// Side of its hit area (G-74).
pub const HIT: f32 = 22.0;

/// Icon, ink, and what lies behind it under the pointer. `head` is the ground of the strip. Open is a filled diamond, so that it is told without colour;
/// the accent where it is seen.
pub fn look(t: &Theme, head: Color, open: bool, held: bool, lit: bool) -> (&'static str, Color, Option<Color>) {
    let wash = lit.then(|| if held { Color::black(0.14) } else { Color::black(0.35) });
    let ground = wash.map_or(head, |w| w.over(head));
    let seen = |c: Color| c.over(ground).contrast(ground) >= 3.0;
    let quiet = t.text_1.alpha(0.8);
    let ink = match (held, open) {
        (true, _) => t.text_inv,
        (_, true) if seen(t.accent) => t.accent,
        _ if lit || !seen(quiet) => t.text_1,
        _ => quiet,
    };
    (if open { "keyframe_filled" } else { "keyframe" }, ink, wash)
}
/// Its hit area: as high as the strip, as wide as a target has to be, inside of the clip and before the points at its end that roll the cut.
pub fn area(icon_x: f32, strip: Rect, clip: Rect) -> Rect {
    let end = clip.r() - super::hit::ROLL;
    let x = (icon_x + 5.0 - HIT * 0.5).min(end - HIT).max(clip.x);
    rect(x, strip.y, HIT.min(end - x), strip.h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pn_ui::theme::*;
    /// 3:1 on every ground (8.1), in every theme, selected or not, under the pointer or not; open and closed are told apart without colour.
    #[test]
    fn it_is_seen_on_every_ground() {
        let heads = [CLIP_VIDEO, CLIP_AUDIO, CLIP_TITLE, CLIP_GENERATOR, CLIP_ADJUSTMENT, CLIP_COMPOUND, CLIP_MULTICAM, CLIP_SUBTITLE];
        let mut bad = vec![];
        for (neutral, contrast, inactive) in [(false, false, false), (true, false, false), (false, true, false), (true, true, false), (false, false, true), (true, true, true)] {
            let t = Theme::get(ThemeOpts { neutral, contrast, inactive });
            let grounds: Vec<(String, Color, bool)> = heads.iter().enumerate().map(|(i, h)| (format!("head {i}"), h.head, false)).chain([("held".to_string(), t.sel_fill, true)]).collect();
            for (name, head, held) in grounds {
                for open in [false, true] {
                    for lit in [false, true] {
                        let (_, ink, wash) = look(t, head, open, held, lit);
                        let ground = wash.map_or(head, |w| w.over(head));
                        let k = ink.over(ground).contrast(ground);
                        if k < 3.0 {
                            bad.push(format!("{name} open {open} lit {lit} (neutral {neutral} contrast {contrast} inactive {inactive}): {k:.2}"));
                        }
                    }
                }
                assert_ne!(look(t, head, false, held, false).0, look(t, head, true, held, false).0, "{name}: open and closed have the same shape");
                assert!(look(t, head, false, held, true) != look(t, head, false, held, false), "{name}: the pointer changes nothing");
            }
        }
        assert!(bad.is_empty(), "{} of them:\n{}", bad.len(), bad.join("\n"));
    }
}
