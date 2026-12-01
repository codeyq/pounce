//! A lens flare made of parts of its own: glare, rays, a streak and ghosts on the line through the middle of the frame.
use super::*;

pub(super) static M: Module = Module::new("fx.flare", &[include_str!("flare.metal")]);

/// Of one style: ghosts (place, radius, strength, rim, colour), their aspect, rays, thickness of the streak, colours of glare and streak (light).
struct Style {
    ghosts: &'static [([f32; 4], [f32; 3])],
    aspect: f32,
    rays: f32,
    streak: f32,
    thick: f32,
    glare: [f32; 3],
    line: [f32; 3],
}
static STYLES: [Style; 4] = [
    // round lenses
    Style {
        ghosts: &[
            ([0.35, 0.05, 0.35, 0.2], [0.5, 0.8, 1.0]),
            ([0.62, 0.11, 0.16, 0.7], [0.4, 1.0, 0.6]),
            ([1.18, 0.07, 0.28, 0.3], [1.0, 0.7, 0.4]),
            ([1.45, 0.20, 0.10, 0.8], [0.6, 0.6, 1.0]),
            ([1.72, 0.035, 0.45, 0.1], [0.9, 1.0, 0.7]),
            ([2.10, 0.30, 0.07, 0.9], [1.0, 0.5, 0.4]),
        ],
        aspect: 1.0,
        rays: 0.35,
        streak: 0.35,
        thick: 0.012,
        glare: [1.0, 0.95, 0.88],
        line: [0.8, 0.9, 1.0],
    },
    // a lens that is wider than it is high
    Style {
        ghosts: &[
            ([0.5, 0.06, 0.25, 0.5], [0.3, 0.6, 1.0]),
            ([1.3, 0.10, 0.18, 0.6], [0.4, 0.7, 1.0]),
            ([1.8, 0.05, 0.30, 0.2], [0.5, 0.8, 1.0]),
        ],
        aspect: 1.9,
        rays: 0.0,
        streak: 1.6,
        thick: 0.010,
        glare: [0.85, 0.93, 1.0],
        line: [0.25, 0.55, 1.0],
    },
    // a small aperture
    Style {
        ghosts: &[([1.4, 0.06, 0.15, 0.6], [1.0, 0.9, 0.8])],
        aspect: 1.0,
        rays: 1.6,
        streak: 0.0,
        thick: 0.012,
        glare: [1.0, 0.98, 0.94],
        line: [1.0, 1.0, 1.0],
    },
    // a low sun
    Style {
        ghosts: &[
            ([0.45, 0.09, 0.22, 0.4], [1.0, 0.6, 0.25]),
            ([0.8, 0.16, 0.12, 0.8], [1.0, 0.45, 0.2]),
            ([1.35, 0.12, 0.18, 0.6], [1.0, 0.75, 0.35]),
            ([1.9, 0.24, 0.09, 0.9], [0.9, 0.35, 0.2]),
        ],
        aspect: 1.0,
        rays: 0.5,
        streak: 0.2,
        thick: 0.03,
        glare: [1.0, 0.72, 0.38],
        line: [1.0, 0.7, 0.4],
    },
];
pub(crate) fn lens_flare(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let intensity = p.pct("intensity");
    if intensity <= 0.0 {
        return Ok(t.clone());
    }
    let style = &STYLES[p.i("style").clamp(0, 3) as usize];
    let (w, h) = (t.width() as f32, t.height() as f32);
    let pos = p.v("position");
    let place = [pos[0] * w, pos[1] * h];
    let seen = if p.on("occlusion") {
        let u = [[place[0], place[1], 0.02 * h, p.f("threshold")]];
        c.pass(&M, "fl_seen").ins(&[t]).u(&u).at(1, 1, fmt::R32F)?
    } else {
        c.env.q.texture_from(1, 1, fmt::R32F, bytemuck::bytes_of(&1.0f32))
    };
    let tint = p.v("color").map(|x| Transfer::Srgb.decode(x as f64) as f32);
    let three = |v: [f32; 3]| [v[0], v[1], v[2], 0.0];
    // light of the scene that is as bright in the picture as white is on a display
    // (a display of SDR ends at white: one that does not shows a little less of what it would end)
    let amount = intensity * c.white() * if pn_color::is_hdr(c.space) { 0.9 } else { 1.0 };
    let u = [
        [place[0], place[1], p.pct("size") * h * 0.5, amount],
        [p.pct("ghosts"), p.pct("streak") * style.streak, p.pct("glare"), p.pct("glare") * style.rays],
        [style.aspect, style.thick, 0.35, style.ghosts.len() as f32],
        [tint[0], tint[1], tint[2], 0.0],
        three(style.glare),
        three(style.line),
    ];
    let ghosts: Vec<[[f32; 4]; 2]> = style.ghosts.iter().map(|g| [g.0, three(g.1)]).collect();
    c.pass(&M, "fl_flare").ins(&[t, &seen]).u(&u).data(&ghosts).like(t)
}
