//! Scopes side by side in one small picture, for sheets of many frames.
use super::*;

/// What `strip` shows, from left to right.
pub const STRIP: [Scope; 3] = [Scope::Waveform, Scope::RgbParade, Scope::Vectorscope];
const GAP: u32 = 4;
/// Where each of them lies in a strip: x, y, w, h. None: too small for anything that can be read.
pub fn strip_places(w: u32, h: u32) -> Option<[[u32; 4]; 3]> {
    let side = h.min(w / 3);
    let rest = w.checked_sub(side + 2 * GAP)?;
    let (a, b) = (rest / 2, rest - rest / 2);
    (h >= 32 && side >= 32 && a >= 32).then_some([[0, 0, a, h], [a + GAP, 0, b, h], [w - side, (h - side) / 2, side, side]])
}
/// Luma waveform, RGB parade and vectorscope of a finished picture with their scales, without letters, sRGB. `peak`: display it was made for, nits.
pub fn strip(q: &Queue, img: &Image, peak: f32, w: u32, h: u32) -> Result<Image> {
    let places = strip_places(w, h).with_context(|| format!("scopes cannot be read in {w}x{h} pixels"))?;
    let space = find_space(&img.color_space).with_context(|| format!("unknown color space '{}' of a picture", img.color_space))?.space;
    let tex = q.texture_from(img.w, img.h, fmt::RGBA32F, bytemuck::cast_slice(&img.px));
    let src = Source { tex, space, rendering: Rendering { drt: Drt::None, peak, ..Default::default() } };
    let k = (h as f32 / 190.0).clamp(0.4, 3.0);
    let st = ScopeStyle { scale_factor: k, ..Default::default() };
    let mut cmd = q.cmd("scopes.strip");
    let a = analyze(&mut cmd, q, &src, &STRIP, &AnalyzeOpts::default())?;
    let t = q.texture(w, h, fmt::RGBA16F);
    cmd.render("scope strip", &[Target::clear(&t, [0.0; 4])], |e| {
        STRIP.iter().zip(&places).try_for_each(|(s, r)| a.encode(e, *s, &st, fmt::RGBA16F, [w, h], r.map(|v| v as f32)))
    })?;
    cmd.commit().wait()?;
    let trace = read_image(q, &t, "srgb")?;
    let mut c = Canvas::new(w, h, GROUND);
    c.draw(|p| {
        for (s, r) in STRIP.iter().zip(&places) {
            let r = r.map(|v| v as f32);
            a.graticule(*s, &st, r[2] / k, r[3] / k).paint(p, r, k)
        }
    });
    // the traces add their light to the scales
    for (d, s) in c.px.as_chunks_mut::<4>().0.iter_mut().zip(&trace.px) {
        for i in 0..3 {
            d[i] = ((s[i] + d[i] as f32 / 255.0 * (1.0 - s[3])).clamp(0.0, 1.0) * 255.0).round() as u8
        }
    }
    Ok(c.image())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn flat(c: [f32; 3], id: &str) -> Image {
        Image { w: 64, h: 36, px: vec![[c[0], c[1], c[2], 1.0]; 64 * 36], color_space: id.into() }
    }
    /// The row of a part of the picture with the most light of a channel, and the column.
    fn peak(i: &Image, [x, y, w, h]: [u32; 4], c: usize) -> (f32, f32) {
        let at = |x: u32, y: u32| i.px[(y * i.w + x) as usize][c];
        let row =
            (y..y + h).max_by(|a, b| (x..x + w).map(|x| at(x, *a)).sum::<f32>().total_cmp(&(x..x + w).map(|x| at(x, *b)).sum())).unwrap();
        let col =
            (x..x + w).max_by(|a, b| (y..y + h).map(|y| at(*a, y)).sum::<f32>().total_cmp(&(y..y + h).map(|y| at(*b, y)).sum())).unwrap();
        ((col - x) as f32 + 0.5, (row - y) as f32 + 0.5)
    }
    #[test]
    fn scopes_stand_side_by_side() {
        for (w, h) in [(160, 36), (320, 72), (427, 96), (1000, 225), (300, 300), (5000, 900)] {
            let p = strip_places(w, h).unwrap();
            assert!(p.iter().all(|r| r[0] + r[2] <= w && r[1] + r[3] <= h && r[2] >= 32 && r[3] >= 32), "{w}x{h} {p:?}");
            assert!(p.windows(2).all(|p| p[0][0] + p[0][2] < p[1][0]), "{w}x{h} {p:?}");
            assert_eq!(p[2][2], p[2][3], "the vectorscope is round");
        }
        for (w, h) in [(0, 0), (90, 200), (400, 31), (100, 32)] {
            assert!(strip_places(w, h).is_none(), "{w}x{h}");
        }
    }
    #[test]
    fn traces_stand_where_the_values_are() {
        let q = &gpu().background;
        let st = ScopeStyle::default();
        let (w, h) = (400, 90);
        let [wave, parade, vec] = strip_places(w, h).unwrap();
        let row = |v: f64| waveform_y(&st, v) * h as f32;
        for id in ["rec709", "display-p3", "pq"] {
            for v in [0.15f32, 0.5, 0.85] {
                let s = strip(q, &flat([v; 3], id), 100.0, w, h).unwrap();
                assert_eq!((s.w, s.h, s.color_space.as_str()), (w, h, "srgb"));
                let (_, y) = peak(&s, wave, 1);
                assert!((y - row(v as f64)).abs() <= 1.5, "{id} {v}: the waveform is at {y}, not {}", row(v as f64));
                // no colour: the middle of the vectorscope
                let (x, y) = peak(&s, vec, 1);
                assert!((x - vec[2] as f32 / 2.0).abs() <= 2.0 && (y - vec[3] as f32 / 2.0).abs() <= 2.0, "{id} {v}: {x} {y}");
            }
            // red, green and blue in three panes
            let c = [0.8f32, 0.5, 0.2];
            let s = strip(q, &flat(c, id), 100.0, w, h).unwrap();
            for (k, v) in c.iter().enumerate() {
                // in its pane more than its neighbours: the lines of the scale are grey
                let own = |p: &Image| Image {
                    px: p.px.iter().map(|p| [0, 1, 2].map(|c| (p[c] - p[(c + 1) % 3]).max(0.0))).map(|p| [p[0], p[1], p[2], 1.0]).collect(),
                    ..p.clone()
                };
                let (x, y) = peak(&own(&s), parade, k);
                assert!((y - row(*v as f64)).abs() <= 1.5, "{id} channel {k}: {y}, not {}", row(*v as f64));
                assert_eq!((x / parade[2] as f32 * 3.0) as usize, k, "{id}: its pane");
            }
        }
        assert!(
            strip(q, &flat([0.5; 3], "no such space"), 100.0, w, h).is_err() && strip(q, &flat([0.5; 3], "rec709"), 100.0, 60, 20).is_err()
        );
    }
}
