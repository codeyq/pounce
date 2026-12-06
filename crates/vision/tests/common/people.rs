//! Procedurally rendered people (signed distance fields): enough of a face and a body for detectors, with known geometry.
use pn_vision::frames::Picture;
use rayon::prelude::*;

type V3 = [f32; 3];
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: V3, k: f32) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn len(a: V3) -> f32 {
    dot(a, a).sqrt()
}
fn norm(a: V3) -> V3 {
    mul(a, 1.0 / len(a).max(1e-9))
}
fn ellipsoid(p: V3, c: V3, r: V3) -> f32 {
    let q = sub(p, c);
    let k0 = len([q[0] / r[0], q[1] / r[1], q[2] / r[2]]);
    let k1 = len([q[0] / (r[0] * r[0]), q[1] / (r[1] * r[1]), q[2] / (r[2] * r[2])]);
    k0 * (k0 - 1.0) / k1.max(1e-6)
}
fn capsule(p: V3, a: V3, b: V3, r: f32) -> f32 {
    let (pa, ba) = (sub(p, a), sub(b, a));
    let h = (dot(pa, ba) / dot(ba, ba)).clamp(0.0, 1.0);
    len(sub(pa, mul(ba, h))) - r
}
fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b + (a - b) * h - k * h * (1.0 - h)
}
fn smax(a: f32, b: f32, k: f32) -> f32 {
    -smin(-a, -b, k)
}

/// One person. Sizes are in head radii; the head center is the origin of the head.
#[derive(Copy, Clone, Debug)]
pub struct Person {
    pub skin: V3,
    pub hair: V3,
    pub shirt: V3,
    pub iris: V3,
    /// Face shape: jaw width, head length, nose length, eye distance, mouth width, brow thickness.
    pub jaw: f32,
    pub long: f32,
    pub nose: f32,
    pub eyes: f32,
    pub mouth: f32,
    pub brow: f32,
    /// 0 bald, 1 short, 2 long.
    pub hair_len: f32,
    /// 1 open, 0 closed.
    pub lids: f32,
    /// The mouth: 0 closed, 1 wide open.
    pub open: f32,
    /// Radians.
    pub yaw: f32,
    pub pitch: f32,
    /// Where the eyes look to against the head: -1 to 1, to the right of the picture.
    pub look: f32,
}
impl Default for Person {
    fn default() -> Self {
        Person {
            skin: [0.80, 0.56, 0.44],
            hair: [0.10, 0.07, 0.05],
            shirt: [0.15, 0.25, 0.45],
            iris: [0.25, 0.17, 0.10],
            jaw: 0.56,
            long: 1.0,
            nose: 1.0,
            eyes: 1.0,
            mouth: 1.0,
            brow: 1.0,
            hair_len: 1.0,
            lids: 1.0,
            open: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            look: 0.0,
        }
    }
}
#[derive(Copy, Clone, PartialEq)]
enum Part {
    Skin,
    Hair,
    Eye,
    Lip,
    /// The inside of the mouth.
    Mouth,
    Brow,
    Shirt,
    Trousers,
    None,
}
impl Person {
    /// A set of clearly different identities.
    pub fn cast(i: usize) -> Person {
        match i % 4 {
            0 => Person::default(),
            1 => Person {
                skin: [0.93, 0.74, 0.64],
                hair: [0.65, 0.48, 0.24],
                shirt: [0.62, 0.16, 0.18],
                iris: [0.25, 0.42, 0.62],
                jaw: 0.46,
                long: 1.08,
                nose: 0.75,
                eyes: 0.92,
                mouth: 0.85,
                brow: 0.6,
                hair_len: 2.0,
                ..Default::default()
            },
            2 => Person {
                skin: [0.42, 0.27, 0.19],
                hair: [0.03, 0.03, 0.03],
                shirt: [0.85, 0.80, 0.70],
                iris: [0.12, 0.08, 0.05],
                jaw: 0.66,
                long: 0.94,
                nose: 1.15,
                eyes: 1.12,
                mouth: 1.25,
                brow: 1.4,
                hair_len: 0.0,
                ..Default::default()
            },
            _ => Person {
                skin: [0.88, 0.66, 0.50],
                hair: [0.45, 0.44, 0.43],
                shirt: [0.18, 0.40, 0.25],
                iris: [0.35, 0.40, 0.25],
                jaw: 0.60,
                long: 1.02,
                nose: 1.35,
                eyes: 1.0,
                mouth: 1.0,
                brow: 1.8,
                hair_len: 1.0,
                ..Default::default()
            },
        }
    }
    fn head(&self, p: V3) -> (f32, Part) {
        // into head space
        let (cy, sy, cp, sp) = (self.yaw.cos(), self.yaw.sin(), self.pitch.cos(), self.pitch.sin());
        let p = [cy * p[0] - sy * p[2], p[1], sy * p[0] + cy * p[2]];
        let p = [p[0], cp * p[1] - sp * p[2], sp * p[1] + cp * p[2]];
        let p = [p[0], p[1] / self.long, p[2]];
        let m = [p[0].abs(), p[1], p[2]];
        let ex = 0.31 * self.eyes;
        let skull = ellipsoid(p, [0.0, 0.18, -0.06], [0.76, 0.86, 0.90]);
        let jaw = ellipsoid(p, [0.0, -0.42, 0.16], [self.jaw, 0.52, 0.58]);
        let cheeks = ellipsoid(m, [0.36, -0.14, 0.46], [0.26, 0.24, 0.26]);
        let mut d = smin(smin(skull, jaw, 0.22), cheeks, 0.16);
        // sockets, nose, brow ridge, chin, ears
        d = smax(d, -(len(sub(m, [ex, 0.10, 0.93])) - 0.19), 0.10);
        let tip = 0.96 + 0.13 * self.nose;
        d = smin(d, capsule(p, [0.0, 0.12, 0.80], [0.0, -0.14, tip - 0.03], 0.075), 0.10);
        d = smin(d, ellipsoid(m, [0.075, -0.17, tip - 0.06], [0.085, 0.07, 0.10]), 0.06);
        d = smin(d, capsule(m, [0.10, 0.27, 0.80], [0.44, 0.24, 0.66], 0.06), 0.10);
        d = smin(d, ellipsoid(p, [0.0, -0.80, 0.50], [0.18, 0.14, 0.16]), 0.14);
        d = smin(d, ellipsoid(m, [0.78, -0.02, -0.06], [0.08, 0.20, 0.13]), 0.05);
        let mut best = (d, Part::Skin);
        let mut take = |v: f32, part: Part| {
            if v < best.0 {
                best = (v, part)
            }
        };
        let eye = len(sub(m, [ex, 0.10, 0.66])) - 0.155;
        // lids: skin shells that cover the eyeball from above and below
        let gap = 0.085 * self.lids;
        let lid = smax(len(sub(m, [ex, 0.10, 0.66])) - 0.172, gap - (m[1] - 0.10).abs(), 0.015);
        take(eye, Part::Eye);
        take(lid, Part::Skin);
        let w = 0.21 * self.mouth;
        take(ellipsoid(p, [0.0, -0.435, 0.715], [w, 0.045, 0.10]), Part::Lip);
        let down = 0.17 * self.open;
        if self.open > 0.0 {
            take(ellipsoid(p, [0.0, -0.470 - down * 0.5, 0.728], [w * 0.78, 0.5 * down + 0.012, 0.085]), Part::Mouth);
        }
        take(ellipsoid(p, [0.0, -0.505 - down, 0.705 - 0.06 * self.open], [w * (0.85 - 0.15 * self.open), 0.055, 0.10]), Part::Lip);
        take(capsule(m, [0.14, 0.345, 0.80], [0.46, 0.335, 0.62], 0.030 * self.brow), Part::Brow);
        if self.hair_len > 0.0 {
            let cap = ellipsoid(p, [0.0, 0.24, -0.12], [0.84, 0.92, 0.92]);
            // hairline: nothing in front of the face
            let hair = smax(cap, (0.40 - p[1]).min(p[2] - 0.10) - 0.02 + 0.0 * p[0], 0.10);
            take(hair, Part::Hair);
            if self.hair_len > 1.0 {
                take(smax(ellipsoid(m, [0.62, -0.50, -0.20], [0.30, 1.15, 0.50]), p[2] - 0.22, 0.12), Part::Hair);
            }
        }
        best
    }
    fn at(&self, p: V3) -> (f32, Part) {
        let mut best = self.head(p);
        best.0 *= 0.8;
        let mut take = |v: f32, part: Part| {
            if v < best.0 {
                best = (v, part)
            }
        };
        let m = [p[0].abs(), p[1], p[2]];
        take(capsule(p, [0.0, -0.75, -0.18], [0.0, -1.5, -0.25], 0.36), Part::Skin);
        let torso =
            smin(ellipsoid(p, [0.0, -2.9, -0.3], [1.20, 1.55, 0.62]), capsule(m, [0.45, -1.62, -0.3], [1.15, -1.78, -0.3], 0.36), 0.4);
        take(smin(torso, ellipsoid(p, [0.0, -4.4, -0.3], [1.0, 1.0, 0.58]), 0.5), Part::Shirt);
        take(capsule(m, [1.35, -1.95, -0.3], [1.72, -3.5, -0.25], 0.30), Part::Shirt);
        take(capsule(m, [1.72, -3.5, -0.25], [1.75, -4.9, 0.05], 0.24), Part::Skin);
        take(len(sub(m, [1.76, -5.15, 0.10])) - 0.28, Part::Skin);
        take(capsule(m, [0.52, -5.0, -0.3], [0.60, -8.2, -0.25], 0.46), Part::Trousers);
        take(capsule(m, [0.60, -8.2, -0.25], [0.62, -11.2, -0.35], 0.34), Part::Trousers);
        take(ellipsoid(m, [0.64, -11.6, 0.05], [0.28, 0.22, 0.62]), Part::Brow);
        best
    }
    fn color(&self, part: Part, p: V3) -> V3 {
        match part {
            Part::Skin => self.skin,
            Part::Hair => self.hair,
            Part::Lip => [self.skin[0] * 0.86, self.skin[1] * 0.50, self.skin[2] * 0.52],
            Part::Mouth => [0.07, 0.02, 0.02],
            Part::Brow => mul(self.hair, 0.8),
            Part::Shirt => self.shirt,
            Part::Trousers => [0.16, 0.16, 0.19],
            Part::Eye => {
                // gaze forward in head space
                let (cy, sy, cp, sp) = (self.yaw.cos(), self.yaw.sin(), self.pitch.cos(), self.pitch.sin());
                let q = [cy * p[0] - sy * p[2], p[1], sy * p[0] + cy * p[2]];
                let q = [q[0], (cp * q[1] - sp * q[2]) / self.long, sp * q[1] + cp * q[2]];
                let r = (q[0] - (0.31 * self.eyes).copysign(q[0]) - 0.07 * self.look).hypot(q[1] - 0.10);
                if r < 0.030 {
                    [0.02; 3]
                } else if r < 0.072 {
                    self.iris
                } else {
                    [0.92, 0.92, 0.90]
                }
            }
            Part::None => [0.0; 3],
        }
    }
}
/// A person placed in the picture: head center (normalized), head radius as a fraction of the picture height.
#[derive(Copy, Clone, Debug)]
pub struct Place {
    pub who: Person,
    pub head: [f32; 2],
    pub size: f32,
}
/// Render people over a soft gradient backdrop. `level` scales the light.
pub fn portrait(w: u32, h: u32, people: &[Place], level: f32) -> Picture {
    let mut bgra = vec![255u8; (w * h * 4) as usize];
    let light = norm([0.5, 0.7, 0.9]);
    let fill = norm([-0.8, 0.2, 0.6]);
    bgra.par_chunks_mut(w as usize * 4).enumerate().for_each(|(y, row)| {
        for x in 0..w as usize {
            let mut sum = [0.0f32; 3];
            for (dx, dy) in [(0.25, 0.25), (0.75, 0.75)] {
                let (px, py) = ((x as f32 + dx) / w as f32, (y as f32 + dy) / h as f32);
                // backdrop: out-of-focus blobs
                let g = 0.30 + 0.25 * (1.0 - py);
                let blob = 0.06 * ((px * 9.0).sin() * (py * 5.0 + 1.0).cos() + (px * 4.0 + 2.0).cos());
                let mut c = [g * 0.95 + blob, g * 1.0 + blob * 0.8, g * 1.08 + blob * 0.5];
                let mut near = f32::MAX;
                for k in people {
                    // orthographic-ish camera per person: parallel rays in head units with a mild perspective
                    let s = k.size * h as f32;
                    let o = [(px * w as f32 - k.head[0] * w as f32) / s, (k.head[1] * h as f32 - py * h as f32) / s];
                    if o[0].abs() > 2.6 || o[1] > 1.6 || o[1] < -12.6 {
                        continue;
                    }
                    let eye = [0.0, o[1] * 0.35, 9.0];
                    let dir = norm(sub([o[0] * 1.0, o[1], 0.0], eye));
                    let mut t = 5.5;
                    let mut hit = Part::None;
                    for _ in 0..70 {
                        let p = add(eye, mul(dir, t));
                        let (d, part) = k.who.at(p);
                        if d < 0.002 {
                            hit = part;
                            break;
                        }
                        t += d * 0.85;
                        if t > 12.5 {
                            break;
                        }
                    }
                    if hit == Part::None || k.size < near * 0.0 {
                        continue;
                    }
                    if near < f32::MAX && k.size < near {
                        continue;
                    }
                    near = k.size;
                    let p = add(eye, mul(dir, t));
                    let e = 0.004;
                    let g = |q: V3| k.who.at(q).0;
                    let n = norm([
                        g(add(p, [e, 0.0, 0.0])) - g(sub(p, [e, 0.0, 0.0])),
                        g(add(p, [0.0, e, 0.0])) - g(sub(p, [0.0, e, 0.0])),
                        g(add(p, [0.0, 0.0, e])) - g(sub(p, [0.0, 0.0, e])),
                    ]);
                    // ambient occlusion and a soft shadow from the key light
                    let ao = (0..4)
                        .map(|i| {
                            let r = 0.06 + 0.10 * i as f32;
                            (r - g(add(p, mul(n, r)))).max(0.0) / (1 << i) as f32
                        })
                        .sum::<f32>();
                    let mut shadow = 1.0f32;
                    let mut u = 0.06;
                    for _ in 0..18 {
                        let d = g(add(p, mul(light, u)));
                        shadow = shadow.min(0.5 + 6.0 * d / u).max(0.0);
                        u += d.clamp(0.03, 0.25);
                        if u > 2.2 {
                            break;
                        }
                    }
                    let a = k.who.color(hit, p);
                    let half = norm(add(light, mul(dir, -1.0)));
                    let spec =
                        dot(n, half).max(0.0).powf(if hit == Part::Eye { 60.0 } else { 18.0 }) * if hit == Part::Eye { 0.6 } else { 0.10 };
                    let l = 0.22 * (1.0 - ao * 1.4).max(0.15)
                        + 0.80 * dot(n, light).max(0.0) * (0.25 + 0.75 * shadow.min(1.0))
                        + 0.22 * dot(n, fill).max(0.0);
                    c = [a[0] * l + spec, a[1] * l + spec, a[2] * l + spec];
                }
                for i in 0..3 {
                    sum[i] += c[i] * 0.5;
                }
            }
            // linear-ish light to display
            for (i, v) in sum.iter().enumerate() {
                row[x * 4 + 2 - i] = ((v * level).clamp(0.0, 1.0).powf(1.0 / 1.8) * 255.0).round() as u8;
            }
        }
    });
    Picture { w, h, bgra }
}
