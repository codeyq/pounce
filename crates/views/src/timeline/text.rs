//! Names on clips: cut in the middle (2.15) from the line that is already shaped, so that zooming never shapes text.
use pn_ui::prelude::*;
use pn_ui::text::{Glyph, Line};

/// Draws `s` with its pen at (x, baseline), cut in the middle to `max` points. Returns the width drawn; 0 when fewer than 12 pt remain.
pub fn name(ui: &mut Ui, x: f32, baseline: f32, s: &str, f: Font, c: Color, max: f32) -> f32 {
    if max < 12.0 || s.is_empty() {
        return 0.0;
    }
    let l = ui.draw.text.line(s, f);
    if l.width <= max {
        ui.draw.shaped(&l, x, baseline, c);
        return l.width;
    }
    let e = ui.draw.text.line("…", f);
    let Some(cut) = cut(&l, &e, max) else { return 0.0 };
    ui.draw.shaped(&cut, x, baseline, c);
    cut.width
}
/// Width the name will take.
pub fn width(ui: &mut Ui, s: &str, f: Font, max: f32) -> f32 {
    if max < 12.0 { 0.0 } else { ui.draw.text.width(s, f).min(max) }
}
fn cut(l: &Line, e: &Line, max: f32) -> Option<Line> {
    let room = max - e.width;
    if room < 4.0 {
        return None;
    }
    let n = l.glyphs.len();
    let end = |i: usize| if i + 1 < n { l.glyphs[i + 1].x } else { l.width };
    let mut head = 0;
    while head < n && end(head) <= room * 0.55 {
        head += 1;
    }
    let hx = if head == 0 { 0.0 } else { end(head - 1) };
    let mut tail = n;
    while tail > head && l.width - l.glyphs[tail - 1].x <= room - hx {
        tail -= 1;
    }
    let tx = if tail < n { l.glyphs[tail].x } else { l.width };
    let shift = |g: &Glyph, d: f32| Glyph { x: g.x + d, ..*g };
    let mut glyphs: Vec<Glyph> = Vec::with_capacity(head + 1 + n - tail);
    glyphs.extend_from_slice(&l.glyphs[..head]);
    glyphs.extend(e.glyphs.iter().map(|g| shift(g, hx)));
    glyphs.extend(l.glyphs[tail..].iter().map(|g| shift(g, hx + e.width - tx)));
    Some(Line { width: hx + e.width + l.width - tx, glyphs, text: "".into(), size: l.size })
}
#[cfg(test)]
mod tests {
    use super::*;
    use pn_ui::text::Text;
    #[test]
    fn cuts_in_the_middle_and_fits() {
        let mut t = Text::new();
        let f = T10.weight(500);
        for s in ["A001_C003_0427_long_name.mov", "新疆 赛里木湖 日落 航拍 04.mp4"] {
            let (l, e) = (t.line(s, f), t.line("…", f));
            let mut last = 0;
            for max in [14.0, 20.0, 33.0, 60.0, 90.0] {
                if l.width <= max {
                    continue;
                }
                let c = cut(&l, &e, max).unwrap();
                assert!(c.width <= max + 0.01, "{s} {max} {}", c.width);
                assert!(c.glyphs.windows(2).all(|w| w[0].x <= w[1].x));
                assert!(c.glyphs.len() >= last);
                last = c.glyphs.len();
            }
        }
    }
}
