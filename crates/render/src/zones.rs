//! Tone zones of a node (HDR wheels, recovery, log wheels): smooth steps of exposure along the tone scale. A step that takes away more than it has
//! room for would turn tones around (a bright cloud darker than the sky around it), so such steps become wider, never smaller: what was asked
//! for is reached, a little later.

/// The least a tone may rise per unit of its input.
pub const LEAST: f32 = 0.15;
/// Table of exposure over luminance: first stop, stops, entries (mirrored in layer.metal).
pub const FIRST: f32 = -21.0;
pub const SPAN: f32 = 40.0;
pub const N: usize = 1024;

pub(crate) fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}
/// A smooth step of `amount` per channel around `at`, from `at - half` to `at + half`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Step {
    pub at: f32,
    pub half: f32,
    pub amount: [f32; 3],
}
impl Step {
    pub fn weight(&self, x: f32) -> f32 {
        smooth((x - self.at + self.half) / (2.0 * self.half))
    }
    fn slope(&self, x: f32) -> f32 {
        let t = ((x - self.at + self.half) / (2.0 * self.half)).clamp(0.0, 1.0);
        3.0 * t * (1.0 - t) / self.half
    }
    fn falls(&self) -> f32 {
        self.amount.iter().fold(0.0, |m, a| m.max(-a))
    }
}
/// Widens steps until `x + Σ steps` rises everywhere, by `LEAST` at least. Steps that do no harm keep their width.
pub fn rising(steps: &mut [Step]) {
    const ROOM: f32 = 1.0 - LEAST;
    // the steepest place of a step is its middle: 1.5 amount / (2 half)
    for s in steps.iter_mut() {
        s.half = s.half.max(0.75 * s.falls() / ROOM)
    }
    let own: Vec<f32> = steps.iter().map(|s| s.half).collect();
    let falling = steps.iter().filter(|s| s.falls() > 0.0).count();
    if falling < 2 {
        return;
    }
    // steps on top of each other: wider by a common factor, `falling` is always enough
    let widen = |steps: &mut [Step], k: f32| {
        for (s, h) in steps.iter_mut().zip(&own) {
            s.half = if s.falls() > 0.0 { h * k } else { *h }
        }
    };
    let ok = |steps: &[Step]| {
        let (lo, hi) = steps.iter().fold((f32::MAX, f32::MIN), |m, s| (m.0.min(s.at - s.half), m.1.max(s.at + s.half)));
        (0..=256).all(|i| {
            let x = lo + (hi - lo) * i as f32 / 256.0;
            let mut g = [0f32; 3];
            for s in steps {
                let d = s.slope(x);
                (0..3).for_each(|c| g[c] += s.amount[c] * d)
            }
            g.iter().all(|g| *g >= -ROOM - 1e-4)
        })
    };
    if ok(steps) {
        return;
    }
    let (mut lo, mut hi) = (1.0f32, falling as f32);
    for _ in 0..10 {
        let k = 0.5 * (lo + hi);
        widen(steps, k);
        if ok(steps) { hi = k } else { lo = k }
    }
    widen(steps, hi)
}
/// Zones that share every tone between them (`hdr_space` perceptual): six of them between five limits, each limit a smooth step; what a step takes from one
/// zone the next one has, so that their weights are one together.
pub struct Shared {
    /// Where black, dark, shadow, light and highlight end.
    pub limits: [f32; 5],
    pub half: f32,
}
impl Shared {
    /// Of the limits of the wheels: upper ones of the three dark zones, lower ones of the three light zones. Shadow and light meet in the middle between theirs;
    /// a limit that lies under the one before it lies at it.
    pub fn new(dark: [f32; 4], light: [f32; 4]) -> Shared {
        let mut l = [dark[0], dark[1], 0.5 * (dark[2] + light[0]), light[1], light[2]];
        (1..5).for_each(|i| l[i] = l[i].max(l[i - 1]));
        Shared { limits: l, half: dark[3].max(0.05) }
    }
    /// Weights of black, dark, shadow, light, highlight, specular.
    pub fn weights(&self, x: f32) -> [f32; 6] {
        let s = self.limits.map(|at| Step { at, half: self.half, amount: [0.0; 3] }.weight(x));
        [1.0 - s[0], s[0] - s[1], s[1] - s[2], s[2] - s[3], s[3] - s[4], s[4]]
    }
    /// `N` entries of what the zones do: exposure in stops, which tones keep their order under, and three numbers that are mixed by the weights.
    pub fn bake(&self, exposure: [f32; 6], other: [[f32; 3]; 6]) -> Vec<f32> {
        let mut steps: Vec<Step> = (0..5).map(|i| Step { at: self.limits[i], half: self.half, amount: [exposure[i + 1] - exposure[i]; 3] }).collect();
        rising(&mut steps);
        (0..N)
            .flat_map(|i| {
                let x = FIRST + SPAN * i as f32 / (N - 1) as f32;
                let w = self.weights(x);
                let e = exposure[0] + steps.iter().map(|s| s.amount[0] * s.weight(x)).sum::<f32>();
                let o: [f32; 3] = std::array::from_fn(|k| (0..6).map(|z| w[z] * other[z][k]).sum());
                [e, o[0], o[1], o[2]]
            })
            .collect()
    }
}
/// Exposure zones over luminance.
#[derive(Clone, Debug, Default)]
pub struct Zones {
    steps: Vec<Step>,
    /// Exposure of the darkest tones.
    base: [f32; 3],
    /// Saturation changes with the widths that were asked for.
    sat: Vec<(Step, bool, f32)>,
}
impl Zones {
    /// `light`: the zone lies above `at`, else below.
    pub fn add(&mut self, at: f32, half: f32, light: bool, stops: [f32; 3], sat: f32) {
        let amount = if light { stops } else { stops.map(|x| -x) };
        let s = Step { at, half, amount };
        if !light {
            (0..3).for_each(|c| self.base[c] += stops[c])
        }
        if stops != [0.0; 3] {
            self.steps.push(s)
        }
        if sat != 1.0 {
            self.sat.push((s, light, sat))
        }
    }
    /// Highlights and shadows (2: all of it) that leave white (so many stops above grey) and black where they are: a step, and one back.
    pub fn between(&mut self, highlights: f32, shadows: f32, white: f32) {
        let k = ((white - crate::grade::DISPLAY_WHITE) / (crate::grade::SCENE_WHITE - crate::grade::DISPLAY_WHITE)).clamp(0.0, 1.0);
        let of = |a: f32, b: f32| a + (b - a) * k;
        let (h, s) = (highlights * of(0.33, 0.47), shadows * 0.5);
        // (from, to, how much)
        for (a, b, v) in [(of(-0.9, 0.3), of(0.8, 2.6), h), (of(0.8, 2.8), white, -h), (-4.6, -2.0, s), (-2.0, 0.6, -s)] {
            self.add(0.5 * (a + b), 0.5 * (b - a), true, [v; 3], 1.0)
        }
    }
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty() && self.sat.is_empty()
    }
    /// `N` entries: stops per channel, saturation.
    pub fn bake(mut self) -> Vec<f32> {
        rising(&mut self.steps);
        let mut out = Vec::with_capacity(N * 4);
        for i in 0..N {
            let x = FIRST + SPAN * i as f32 / (N - 1) as f32;
            let mut e = self.base;
            for s in &self.steps {
                let w = s.weight(x);
                (0..3).for_each(|c| e[c] += s.amount[c] * w)
            }
            let sat = self.sat.iter().fold(1.0, |m, (s, light, v)| {
                let w = if *light { s.weight(x) } else { 1.0 - s.weight(x) };
                m * (1.0 + (v - 1.0) * w)
            });
            out.extend([e[0], e[1], e[2], sat])
        }
        out
    }
}
/// The most that the scale of tones rises per code of a space: the steepest of 256 pieces between its 0 and 1.
pub fn steepest(tf: pn_color::Transfer) -> f32 {
    if !tf.other_log() {
        return 1.0;
    }
    let at = |i: u32| tf.encode(pn_color::Transfer::DavinciIntermediate.decode(i as f64 / 256.0));
    (0..256).map(|i| 1.0 / 256.0 / (at(i + 1) - at(i)).max(1e-6)).fold(0.0, f64::max) as f32
}
/// Width of the steps between the three zones of the log wheels, `soft` unless that turns tones around. `zones`: shadow, midtone, highlight.
pub fn log_softness(zones: [[f32; 3]; 3], low: f32, high: f32, soft: f32) -> f32 {
    let diff = |a: [f32; 3], b: [f32; 3]| std::array::from_fn(|c| b[c] - a[c]);
    let [s, m, h] = zones;
    let steps = match low < high {
        true => [Step { at: low, half: soft, amount: diff(s, m) }, Step { at: high, half: soft, amount: diff(m, h) }],
        // without room for a middle
        false => [Step { at: low, half: soft, amount: s.map(|x| -x) }, Step { at: high, half: soft, amount: h }],
    };
    // both have the same width: the wider one's
    let mut k = soft;
    for _ in 0..24 {
        let mut t = steps.map(|x| Step { half: k, ..x });
        rising(&mut t);
        let w = t.iter().fold(k, |m, x| m.max(x.half));
        if w <= k * 1.0001 {
            break;
        }
        k = w
    }
    k
}

#[cfg(test)]
mod tests {
    use super::*;
    fn least(t: &[f32]) -> f32 {
        let dx = SPAN / (N - 1) as f32;
        (0..3).flat_map(|c| (1..N).map(move |i| 1.0 + (t[i * 4 + c] - t[i * 4 - 4 + c]) / dx)).fold(f32::MAX, f32::min)
    }
    fn range(t: &[f32], c: usize) -> (f32, f32) {
        (0..N).map(|i| t[i * 4 + c]).fold((f32::MAX, f32::MIN), |m, v| (m.0.min(v), m.1.max(v)))
    }
    const LIMITS: [(f32, bool); 6] = [(-4.0, false), (-1.5, false), (1.0, false), (-1.0, true), (1.5, true), (4.0, true)];
    #[test]
    fn no_zone_turns_tones_around_at_any_setting() {
        for (at, light) in LIMITS {
            for k in -32..=32 {
                for half in [0.05, 0.75, 3.0] {
                    let mut z = Zones::default();
                    let g = k as f32 * 0.25;
                    z.add(at, half, light, [g; 3], 1.0);
                    let t = z.bake();
                    assert!(least(&t) >= LEAST - 0.01, "{at} {light} {g} {half}: {}", least(&t));
                    // the whole of what was asked for arrives
                    let (lo, hi) = range(&t, 0);
                    assert!((lo - g.min(0.0)).abs() < 1e-3 && (hi - g.max(0.0)).abs() < 1e-3, "{g}: {lo} {hi}");
                }
            }
        }
    }
    #[test]
    fn nor_does_any_combination() {
        let mut s = 7u32;
        let mut r = |a: f32, b: f32| {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            a + (b - a) * (s >> 8) as f32 / 16777216.0
        };
        for _ in 0..3000 {
            let mut z = Zones::default();
            let big = r(0.2, 8.0);
            for (at, light) in LIMITS {
                let at = if r(0.0, 1.0) < 0.5 { at } else { r(-12.0, 12.0) };
                let e = r(-big, big);
                z.add(at, r(0.05, 3.0), light, [e + r(-1.0, 1.0), e + r(-1.0, 1.0), e + r(-1.0, 1.0)], r(0.0, 2.0));
            }
            z.add(2.25, 1.95, true, [r(-2.0, 2.0); 3], 1.0);
            z.add(-2.4, 2.1, false, [r(-2.0, 2.0); 3], 1.0);
            let t = z.bake();
            assert!(least(&t) > 0.05, "{}", least(&t));
            assert!(t.iter().all(|v| v.is_finite()));
        }
    }
    /// Trims that fit into their falloff are what they were: the plain smooth step.
    #[test]
    fn small_trims_keep_their_shape() {
        for (at, light) in LIMITS {
            for g in [-0.8f32, -0.3, 0.4, 0.8, if light { 3.0 } else { -3.0 }] {
                let mut z = Zones::default();
                z.add(at, 0.75, light, [g; 3], 1.5);
                let t = z.bake();
                for i in 0..N {
                    let x = FIRST + SPAN * i as f32 / (N - 1) as f32;
                    let w = smooth((x - at + 0.75) / 1.5);
                    let w = if light { w } else { 1.0 - w };
                    assert!((t[i * 4] - g * w).abs() < 1e-4 && (t[i * 4 + 3] - (1.0 + 0.5 * w)).abs() < 1e-4, "{at} {g} at {x}");
                }
            }
        }
        assert!(Zones::default().is_empty());
        let mut z = Zones::default();
        z.add(1.0, 0.75, true, [0.0; 3], 1.0);
        assert!(z.is_empty());
    }
    #[test]
    fn log_wheels_do_not_either() {
        let curve = |z: [[f32; 3]; 3], low: f32, high: f32, x: f32| {
            let s = log_softness(z, low, high, 0.14);
            let (a, b) = (1.0 - smooth((x - low + s) / (2.0 * s)), smooth((x - high + s) / (2.0 * s)));
            x + a * z[0][0] + (1.0 - a - b).max(0.0) * z[1][0] + b * z[2][0]
        };
        let mut s = 3u32;
        let mut r = |a: f32, b: f32| {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            a + (b - a) * (s >> 8) as f32 / 16777216.0
        };
        for i in 0..400 {
            let z = if i < 40 {
                [0, 1, 2].map(|k| [if k == i % 3 { i as f32 * 0.02 - 0.4 } else { 0.0 }; 3])
            } else {
                [0; 3].map(|_| [r(-0.5, 0.5); 3])
            };
            let (low, high) = if i % 2 == 0 {
                (0.333, 0.55)
            } else {
                let l = r(0.02, 0.6);
                (l, l + r(0.02, 0.38))
            };
            let mut last = f32::MIN;
            for k in 0..=800 {
                let v = curve(z, low, high, -0.5 + k as f32 * 0.0025);
                assert!(v >= last - 2e-4, "{z:?} {low} {high} {k}: {v} after {last}");
                last = v
            }
        }
        assert_eq!(log_softness([[0.05; 3], [0.0; 3], [-0.05; 3]], 0.333, 0.55, 0.14), 0.14);
    }
}
