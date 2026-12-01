//! Film looks  7.7): a negative and a print of it, from scene light to a Rec.709 picture. They are models with numbers of
//! our own; no stock was measured and none is named.
use crate::space::Gamut;

/// Space of the codes a film look is fed with.
pub const INPUT: &str = "davinci-intermediate";
/// Primaries of the three layers. What lies outside is under the toe of a layer.
pub const LAYERS: Gamut = Gamut::P3D65;
/// Stops under and over grey that the negative records, and how softly it ends there.
const TOE: f64 = 6.5;
const SHOULDER: f64 = 7.5;
const NEGATIVE: f64 = 1.1;
/// What every layer sees of the light of the others, and how softly that begins: a layer without any light would be a step in a table.
const SHARE: f64 = 0.05;
const ROUND: f64 = 0.04;
/// How softly the print ends at the white of the screen; light that its darkest part lets through.
const WHITE: f64 = 1.9;
const FLOOR: f64 = 1.0 / 1024.0;

pub struct Film {
    /// Of negative and print together, at grey: stops of picture per stop of light.
    contrast: f64,
    /// What the couplers add to the difference of a layer from the mean.
    couple: f64,
    /// Stops of the printer's light per layer.
    light: [f64; 3],
    /// Share of a dye's density that the other two layers have as well.
    dye: [f64; 3],
    /// Grey in stops under the white of the screen.
    grey: f64,
    /// Colour of the base, stops.
    base: [f64; 3],
    /// One layer that sees red, green and blue by these shares.
    mono: Option<[f64; 3]>,
}
/// ln(1 + e^u)
fn soft(u: f64) -> f64 {
    if u > 0.0 { u + (-u).exp().ln_1p() } else { u.exp().ln_1p() }
}
fn negative(stops: f64) -> f64 {
    let f = |x: f64| NEGATIVE * (soft((x + TOE) / NEGATIVE) - soft((x - SHOULDER) / NEGATIVE));
    f(stops) - f(0.0)
}
impl Film {
    pub fn of(id: &str) -> Option<Film> {
        let print = Film { contrast: 1.4, couple: 0.2, light: [0.0; 3], dye: [0.05, 0.08, 0.05], grey: -3.25, base: [0.0; 3], mono: None };
        Some(match id {
            "film_print" => print,
            "film_print_warm" => Film { light: [0.10, 0.0, -0.14], base: [0.0, -0.01, -0.05], ..print },
            "film_print_cool" => Film { light: [-0.10, 0.0, 0.10], base: [-0.03, 0.0, 0.0], ..print },
            "film_vivid" => Film { contrast: 1.62, couple: 0.3, dye: [0.03, 0.05, 0.03], grey: -3.1, ..print },
            "film_mono" => Film { couple: 0.0, dye: [0.0; 3], grey: -3.2, mono: Some([0.30, 0.55, 0.15]), ..print },
            _ => return None,
        })
    }
    /// Stops under the white of the screen: through `grey` with the contrast, level at white.
    fn printed(&self, stops: f64) -> f64 {
        let start = WHITE * (-self.grey / WHITE).exp_m1().ln();
        let own = 1.0 - 1.0 / (1.0 + (start / WHITE).exp());
        -WHITE * soft(-(stops * self.contrast / own - start) / WHITE)
    }
    /// Scene light in `LAYERS` -> code values of Rec.709, gamma 2.4.
    pub fn render(&self, light: [f64; 3]) -> [f64; 3] {
        let light = self.mono.map_or(light, |m| [m[0] * light[0] + m[1] * light[1] + m[2] * light[2]; 3]);
        let top = light[0].max(light[1]).max(light[2]).max(0.5f64.powi(14));
        let e = light.map(|v| negative((top * (SHARE + ROUND * soft((v / top - SHARE) / ROUND)) / 0.18).log2()));
        let mean = (e[0] + e[1] + e[2]) / 3.0;
        let p: [f64; 3] = std::array::from_fn(|k| self.printed(e[k] + self.couple * (e[k] - mean) + self.light[k]));
        std::array::from_fn(|k| {
            let (a, b) = ((k + 1) % 3, (k + 2) % 3);
            let d = (1.0 - self.dye[a] - self.dye[b]) * p[k] + self.dye[a] * p[a] + self.dye[b] * p[b];
            (((d + self.base[k]).exp2() + FLOOR) / (1.0 + FLOOR)).min(1.0).powf(1.0 / 2.4)
        })
    }
}
