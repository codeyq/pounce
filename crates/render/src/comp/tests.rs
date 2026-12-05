//! Every pixel operation against an f64 formula, on random pictures that include transparent, negative and very bright pixels; fused kernels
//! against single operations; coverage and filters against direct sums.
use super::gen_::*;
use super::*;

type C = [f64; 4];
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() * n as f64) as usize
    }
    /// A premultiplied pixel: mostly ordinary, some of each extreme.
    fn pixel(&mut self) -> [f32; 4] {
        let a = match self.below(6) {
            0 => 0.0,
            1 => 1.0,
            _ => self.next(),
        };
        let scale = match self.below(12) {
            0 => 1e4,
            1 => 30.0,
            2 => 1e-3,
            _ => 1.0,
        };
        let mut c = [0, 1, 2].map(|_| self.next() * scale);
        if self.below(8) == 0 {
            c[self.below(3)] *= -0.2
        }
        [c[0] * a, c[1] * a, c[2] * a, a].map(|x| half::f16::from_f64(x).to_f32())
    }
}
const W: u32 = 64;
const H: u32 = 32;
fn tex(px: &[[f32; 4]]) -> Tex {
    let h: Vec<half::f16> = px.iter().flatten().map(|x| half::f16::from_f32(*x)).collect();
    gpu().main.texture_from(W, H, fmt::RGBA16F, bytemuck::cast_slice(&h))
}
fn read(t: &Tex) -> Vec<[f32; 4]> {
    let q = &gpu().main;
    let n = (t.width() * t.height()) as usize;
    let b = q.buffer(n * 16);
    let mut cmd = q.cmd("read");
    cmd.copy_to_buffer(t, &b);
    cmd.commit().wait().unwrap();
    b.read::<[f32; 4]>(0, n)
}
fn luma3(c: &[f64], l: &[f32; 4]) -> f64 {
    (0..3).map(|i| c[i] * l[i] as f64).sum()
}
fn st(c: &C) -> [f64; 3] {
    if c[3] > 1e-5 { [c[0] / c[3], c[1] / c[3], c[2] / c[3]] } else { [0.0; 3] }
}
fn lg(x: f64) -> f64 {
    x.signum() * (1.0 + 64.0 * x.abs()).log2() * 0.1
}
fn unlg(y: f64) -> f64 {
    y.signum() * ((y.abs() * 10.0).exp2() - 1.0) / 64.0
}
fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
fn mask(x: f64) -> C {
    [x, 0.0, 0.0, 1.0]
}
fn chan(c: &C, l: &[f32; 4], k: i32) -> f64 {
    let s = st(c);
    match k {
        0 => c[3],
        1 => luma3(&s, l),
        2..=4 => s[k as usize - 2],
        _ => {
            let (hi, lo) = (s.iter().cloned().fold(f64::MIN, f64::max), s.iter().cloned().fold(f64::MAX, f64::min));
            if hi > 1e-6 { ((hi - lo) / hi).clamp(0.0, 1.0) } else { 0.0 }
        }
    }
}
fn band(u: &[f32; 4], v: f64) -> f64 {
    let u = u.map(f64::from);
    let lo = if u[0] <= 0.0 && u[2] <= 0.0 { 1.0 } else { smooth(u[0] - u[2] - 1e-4, u[0] + 1e-4, v) };
    let hi = if u[1] >= 1.0 && u[3] <= 0.0 { 1.0 } else { 1.0 - smooth(u[1] - 1e-4, u[1] + u[3] + 1e-4, v) };
    lo * hi
}
fn keyed(a: &C, m: f64, view: i32) -> C {
    let m = m.clamp(0.0, 1.0);
    if view == 1 { [m, m, m, 1.0] } else { a.map(|x| x * m) }
}
fn blend(mode: i32, b: f64, s: f64) -> Option<f64> {
    Some(match mode {
        0 => s,
        1 => b + s,
        2 => b - s,
        3 => b * s,
        4 => b + s - b * s,
        8 => b.min(s),
        9 => b.max(s),
        10 => (b - s).abs(),
        _ => return None,
    })
}
/// The formula of an operation. None: not one this test knows by another way.
fn reference(p: &Px, i: &[C], u: &[Row], pos: [f64; 2]) -> Option<C> {
    let l = p.lits;
    let uf = |r: usize, c: usize| u[r][c] as f64;
    let lit = |c: C| Some(c);
    match p.name {
        "px_opaque" => lit(if i[0][3] > 1e-5 {
            let s = st(&i[0]);
            [s[0], s[1], s[2], 1.0]
        } else {
            [i[0][0], i[0][1], i[0][2], 1.0]
        }),
        "px_finite" => lit(i[0]),
        "px_a2m" => lit(mask(i[0][3].clamp(0.0, 1.0))),
        "px_one" => lit(mask(uf(0, 0))),
        "px_mlevel" => {
            let x = ((i[0][0] - uf(0, 0)) / (uf(0, 1) - uf(0, 0)).max(1e-4)).clamp(0.0, 1.0).powf(uf(0, 2));
            lit(mask(if uf(0, 3) > 0.5 { 1.0 - x } else { x }))
        }
        "px_mscale" => lit(mask(uf(0, 0) * if uf(0, 1) > 0.5 { 1.0 - i[0][0] } else { i[0][0] })),
        "px_combine" => {
            let (x, y) = (i[0][0].clamp(0.0, 1.0), i[1][0].clamp(0.0, 1.0));
            lit(mask(match l[0] {
                0 => x + y - x * y,
                1 => x * (1.0 - y),
                2 => x * y,
                3 => x + y - 2.0 * x * y,
                _ => y,
            }))
        }
        "px_max" => lit(mask(i[0][0].max(i[1][0]))),
        "px_mix" => {
            let k = i[2][0].clamp(0.0, 1.0);
            lit(std::array::from_fn(|c| i[0][c] * (1.0 - k) + i[1][c] * k))
        }
        "px_rect" | "px_ellipse" => {
            let (d, r) = ([pos[0] - uf(0, 0), pos[1] - uf(0, 1)], [uf(0, 2), uf(0, 3)]);
            let q = [d[0] * uf(1, 0) + d[1] * uf(1, 1), -d[0] * uf(1, 1) + d[1] * uf(1, 0)];
            let sd = if p.name == "px_rect" {
                let e = [q[0].abs() - r[0] + uf(1, 3), q[1].abs() - r[1] + uf(1, 3)];
                e[0].max(e[1]).min(0.0) + e[0].max(0.0).hypot(e[1].max(0.0)) - uf(1, 3)
            } else {
                // the true distance to the ellipse, by searching it
                let inside = (q[0] / r[0]).powi(2) + (q[1] / r[1]).powi(2) < 1.0;
                let d = (0..1500)
                    .map(|k| k as f64 / 1500.0 * std::f64::consts::TAU)
                    .map(|a| (q[0] - r[0] * a.cos()).hypot(q[1] - r[1] * a.sin()))
                    .fold(f64::MAX, f64::min);
                if inside { -d } else { d }
            };
            let s = uf(1, 2);
            lit(mask(if s > 1.0 { 1.0 - smooth(-0.5, 0.5, sd / s) } else { (0.5 - sd).clamp(0.0, 1.0) }))
        }
        "px_ramp" => {
            let d = [uf(0, 2) - uf(0, 0), uf(0, 3) - uf(0, 1)];
            let x = (((pos[0] - uf(0, 0)) * d[0] + (pos[1] - uf(0, 1)) * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-6)).clamp(0.0, 1.0);
            let x = 1.0 - x;
            lit(mask(x * x * (3.0 - 2.0 * x)))
        }
        "px_channel" => {
            let x = chan(&i[0], &u[0], l[0]).clamp(0.0, 1.0);
            lit(mask(if uf(0, 3) > 0.5 { 1.0 - x } else { x }))
        }
        "px_range" | "px_key_luma" => {
            let k = if p.name == "px_key_luma" { 1 } else { l[0] };
            let mut y = chan(&i[0], &u[0], k);
            if (1..=4).contains(&k) {
                y = y.max(0.0).powf(1.0 / 2.4)
            }
            let m = band(&u[1], y);
            let m = if uf(0, 3) > 0.5 { 1.0 - m } else { m };
            lit(if p.name == "px_key_luma" { keyed(&i[0], m, l[0]) } else { mask(m) })
        }
        "px_color" => lit(u[0].map(f64::from)),
        "px_merge" => {
            let (mut b, mut f) = (i[0], i[1]);
            let (o, add, burn, gain) = (uf(0, 0), uf(0, 1), uf(0, 2), uf(0, 3));
            for c in 0..3 {
                f[c] *= gain * (f[3] * (1.0 - add) + add)
            }
            f = f.map(|x| x * o);
            let to = |c: C| -> C {
                if c[3] > 1e-5 {
                    let s = st(&c).map(lg);
                    [s[0] * c[3], s[1] * c[3], s[2] * c[3], c[3]]
                } else {
                    [0.0, 0.0, 0.0, c[3]]
                }
            };
            if l[2] == 1 {
                (b, f) = (to(b), to(f))
            }
            if l[1] != 0 {
                let (sb, sf) = (st(&b), st(&f));
                for c in 0..3 {
                    f[c] = f[c] * (1.0 - b[3]) + blend(l[1], sb[c], sf[c])? * f[3] * b[3]
                }
            }
            let (fa, ba) = (f[3], b[3]);
            let r: C = match l[0] {
                0 => std::array::from_fn(|c| f[c] + b[c] * (1.0 - fa * if c < 3 { 1.0 - burn } else { 1.0 })),
                1 => f.map(|x| x * ba),
                2 => f.map(|x| x * (1.0 - ba)),
                3 => std::array::from_fn(|c| f[c] * ba + b[c] * (1.0 - fa)),
                4 => std::array::from_fn(|c| f[c] * (1.0 - ba) + b[c] * (1.0 - fa)),
                5 => std::array::from_fn(|c| f[c] * (1.0 - ba) + b[c]),
                6 => std::array::from_fn(|c| if c < 3 { f[c] + b[c] } else { (fa + ba).min(1.0) }),
                7 => b.map(|x| x * fa),
                8 => b.map(|x| x * (1.0 - fa)),
                9 if fa >= ba => f,
                9 => std::array::from_fn(|c| f[c] + b[c] * (1.0 - fa / ba.max(1e-6))),
                _ => std::array::from_fn(|c| f[c] + b[c] * if ba > 1e-6 { ((1.0 - fa) / ba).min(1.0) } else { 0.0 }),
            };
            lit(if l[2] == 1 {
                if r[3] > 1e-5 {
                    let s = st(&r).map(unlg);
                    [s[0] * r[3], s[1] * r[3], s[2] * r[3], r[3]]
                } else {
                    [0.0, 0.0, 0.0, r[3]]
                }
            } else {
                r
            })
        }
        "px_dissolve" => lit(std::array::from_fn(|c| i[0][c] * (1.0 - uf(0, 0)) + i[1][c] * uf(0, 0))),
        "px_scale" => lit(std::array::from_fn(|c| i[0][c] * uf(0, c))),
        "px_lighter" => lit(std::array::from_fn(|c| i[0][c].max(i[1][c]))),
        "px_alpha" => {
            let x = if uf(0, 0) > 0.5 { 1.0 - i[1][0].clamp(0.0, 1.0) } else { i[1][0].clamp(0.0, 1.0) };
            let a = i[0][3];
            let n = match l[0] {
                0 => x,
                1 => a * x,
                2 => (a + x).clamp(0.0, 1.0),
                _ => (a - x).clamp(0.0, 1.0),
            };
            let k = if uf(0, 1) > 0.5 { if a > 1e-5 { n / a } else { n } } else { 1.0 };
            lit([i[0][0] * k, i[0][1] * k, i[0][2] * k, n])
        }
        "px_mul" => lit([i[0][0] * i[0][3], i[0][1] * i[0][3], i[0][2] * i[0][3], i[0][3]]),
        "px_div" => lit(if i[0][3] > 1e-5 {
            let s = st(&i[0]);
            [s[0], s[1], s[2], i[0][3]]
        } else {
            i[0]
        }),
        "px_channels" => {
            let pick = |k: i32| -> f64 {
                match k {
                    0..=3 => i[0][k as usize],
                    4 => luma3(&i[0], &u[0]),
                    5..=8 => i[1][k as usize - 5],
                    9 => luma3(&i[1], &u[0]),
                    10 => 0.0,
                    _ => 1.0,
                }
            };
            let op = |x: f64, y: f64| match l[0] {
                0 => y,
                1 => x + y,
                2 => x - y,
                3 => x * y,
                4 => {
                    if y.abs() > 1e-6 {
                        x / y
                    } else {
                        0.0
                    }
                }
                5 => x.min(y),
                6 => x.max(y),
                _ => (x - y).abs(),
            };
            let v: C = std::array::from_fn(|c| op(i[0][c], pick(l[1 + c])));
            lit([v[0], v[1], v[2], v[3].clamp(0.0, 1.0)])
        }
        "px_crop" => {
            let d = [(pos[0] - uf(0, 0)).min(uf(0, 2) - pos[0]), (pos[1] - uf(0, 1)).min(uf(0, 3) - pos[1])];
            let s = uf(1, 0);
            let k = d.map(|d| if s > 1.0 { smooth(0.0, s, d) } else { (d + 0.5).clamp(0.0, 1.0) });
            lit(i[0].map(|x| x * k[0] * k[1]))
        }
        "px_letterbox" => {
            let d = (pos[0] - uf(0, 0)).min(uf(0, 2) - pos[0]).min((pos[1] - uf(0, 1)).min(uf(0, 3) - pos[1]));
            let k = (d + 0.5).clamp(0.0, 1.0);
            lit(std::array::from_fn(|c| (uf(1, c) + i[0][c] * (1.0 - uf(1, 3))) * (1.0 - k) + i[0][c] * k))
        }
        "px_gain" => {
            let (div, alpha) = (l[0] == 1, l[1] == 1);
            let mut c = if div { st(&i[0]) } else { [i[0][0], i[0][1], i[0][2]] };
            for k in 0..3 {
                c[k] *= uf(0, k);
                c[k] += uf(1, k) * (1.0 - c[k]);
                c[k] = c[k].signum() * c[k].abs().powf(uf(2, k)) + uf(3, k);
                if u[4][0] != 1.0 {
                    c[k] = c[k].signum() * uf(4, 1) * (c[k].abs() / uf(4, 1)).powf(uf(4, 0))
                }
            }
            if u[4][2] != 1.0 {
                let y = luma3(&c, &u[5]);
                c = c.map(|x| y + (x - y) * uf(4, 2))
            }
            let mut a = i[0][3];
            if alpha {
                let g = a * uf(0, 3);
                a = ((g + uf(1, 3) * (1.0 - g)).max(0.0).powf(uf(2, 3)) + uf(3, 3)).clamp(0.0, 1.0)
            }
            if div {
                c = if i[0][3] > 1e-5 { c.map(|x| x * a) } else { [i[0][0], i[0][1], i[0][2]] }
            }
            lit([c[0], c[1], c[2], a])
        }
        "px_matrix" => {
            let c = if l[0] == 1 { st(&i[0]) } else { [i[0][0], i[0][1], i[0][2]] };
            let m = [0, 1, 2].map(|r| c[0] * uf(r, 0) + c[1] * uf(r, 1) + c[2] * uf(r, 2) + uf(r, 3));
            let k = if l[0] == 1 { i[0][3] } else { 1.0 };
            lit(if l[0] == 1 && i[0][3] <= 1e-5 { i[0] } else { [m[0] * k, m[1] * k, m[2] * k, i[0][3]] })
        }
        "px_log" => {
            let f = if l[0] == 0 { lg } else { unlg };
            lit(if i[0][3] > 1e-5 {
                let s = st(&i[0]).map(f);
                [s[0] * i[0][3], s[1] * i[0][3], s[2] * i[0][3], i[0][3]]
            } else {
                [0.0, 0.0, 0.0, i[0][3]]
            })
        }
        "px_despill" => {
            if i[0][3] <= 1e-5 {
                return lit(i[0]);
            }
            let mut c = st(&i[0]);
            let hot = (0..3).find(|k| u[0][*k] > 0.5)?;
            let rest: Vec<f64> = (0..3).filter(|k| *k != hot).map(|k| c[k]).collect();
            // the shader's channels of the others are zero for the screen's own
            let (hi, sum) = (rest[0].max(rest[1]).max(0.0), rest[0] + rest[1]);
            let lim = match l[0] {
                0 => hi,
                1 => sum * 0.5,
                2 => {
                    if hot == 0 {
                        c[1]
                    } else {
                        c[0]
                    }
                }
                _ => {
                    if hot == 2 {
                        c[1]
                    } else {
                        c[2]
                    }
                }
            };
            let y0 = luma3(&c, &u[2]);
            c[hot] -= (c[hot] - lim).max(0.0) * uf(0, 3);
            let y1 = luma3(&c, &u[2]);
            for k in 0..3 {
                c[k] += uf(1, k) * (y0 - y1).max(0.0) * uf(1, 3)
            }
            lit([c[0] * i[0][3], c[1] * i[0][3], c[2] * i[0][3], i[0][3]])
        }
        "px_key_diff" => {
            let (a, b) = (st(&i[0]).map(|x| lg(x.max(0.0))), st(&i[1]).map(|x| lg(x.max(0.0))));
            let e: Vec<f64> = (0..3).map(|c| a[c] - b[c]).collect();
            let m = e.iter().sum::<f64>() / 3.0;
            let h = e.iter().map(|x| (x - m).powi(2)).sum::<f64>().sqrt();
            let r = if uf(0, 2) > 0.5 && m < 0.0 { h + (-m - 0.15).max(0.0) } else { e.iter().map(|x| x * x).sum::<f64>().sqrt() };
            let k = smooth(uf(0, 0), uf(0, 1).max(uf(0, 0) + 1e-3), r);
            lit(keyed(&i[0], if uf(0, 3) > 0.5 { 1.0 - k } else { k }, l[0]))
        }
        "px_wrap" => {
            let w = (1.0 - i[2][0]).clamp(0.0, 1.0) * i[1][0].clamp(0.0, 1.0) * uf(0, 0);
            lit(std::array::from_fn(|c| {
                if c == 3 {
                    i[0][3]
                } else if l[0] == 1 {
                    i[0][c] + i[3][c] * w
                } else {
                    i[0][c] * (1.0 - w) + i[3][c] * i[0][3] * w
                }
            }))
        }
        "px_key_ultra" => {
            let c = st(&i[0]);
            let y0 = luma3(&c, &u[3]);
            let d: Vec<f64> = c.iter().map(|x| x - y0).collect();
            let n = uf(0, 3).max(1e-8);
            let along = (0..3).map(|k| d[k] * uf(0, k)).sum::<f64>() / n;
            let off = (0..3).map(|k| (d[k] - uf(0, k) * along).powi(2)).sum::<f64>().sqrt() / n.sqrt();
            let y = y0.max(0.0) / uf(3, 3).max(1e-5);
            let s = if y < 1.0 { uf(2, 0) } else { uf(2, 1) };
            let w = 1.0 - s + s * y.clamp(0.02, 50.0);
            let k = (along - 2.0 * (off - uf(1, 2) * along.max(0.0)).max(0.0)) / w;
            let m = 1.0 - ((k - uf(1, 0)) / (uf(1, 1) - uf(1, 0)).max(1e-3)).clamp(0.0, 1.0);
            lit(mask(if i[0][3] > 1e-5 { m * i[0][3] } else { 0.0 }))
        }
        "px_solid" => {
            let k = smooth(uf(0, 1) * 0.9, uf(0, 1), i[0][3]);
            lit(if i[0][3] > 1e-5 { [i[0][0] / i[0][3] * k, i[0][1] / i[0][3] * k, i[0][2] / i[0][3] * k, k] } else { [0.0; 4] })
        }
        "px_edge" => {
            let (a, f) = (i[0], i[1]);
            if a[3] <= 1e-5 || f[3] <= 1e-4 {
                return lit(a);
            }
            let k = (1.0 - smooth(uf(0, 1) * 0.8, uf(0, 1), a[3])) * uf(0, 0) * (f[3] * 4.0).clamp(0.0, 1.0);
            lit([0, 1, 2].map(|c| a[c] * (1.0 - k) + f[c] / f[3] * a[3] * k).into_iter().chain([a[3]]).collect::<Vec<_>>().try_into().ok()?)
        }
        "px_view" => {
            let x = i[0][0].clamp(0.0, 1.0).powf(uf(0, 3));
            lit([uf(0, 0) * x, uf(0, 1) * x, uf(0, 2) * x, 1.0])
        }
        "px_background" => {
            let k = [(pos[0] / uf(4, 0)).clamp(0.0, 1.0), (pos[1] / uf(4, 1)).clamp(0.0, 1.0)];
            let mix = |a: C, b: C, t: f64| -> C {
                if l[1] == 0 {
                    return [0, 1, 2, 3].map(|c| a[c] + (b[c] - a[c]) * t);
                }
                let al = a[3] + (b[3] - a[3]) * t;
                let (x, y) = (st(&a).map(|v| v.cbrt()), st(&b).map(|v| v.cbrt()));
                let c = [0, 1, 2].map(|c| (x[c] + (y[c] - x[c]) * t).powi(3) * al);
                [c[0], c[1], c[2], al]
            };
            let row = |r: usize| [0, 1, 2, 3].map(|c| uf(r, c));
            lit(match l[0] {
                0 => row(0),
                1 => mix(row(0), row(1), k[0]),
                2 => mix(row(0), row(1), k[1]),
                _ => mix(mix(row(0), row(1), k[0]), mix(row(2), row(3), k[0]), k[1]),
            })
        }
        "px_depth" => {
            let d = uf(0, 1) - uf(0, 0);
            let x = ((chan(&i[0], &u[1], l[0]) - uf(0, 0)) / d).clamp(0.0, 1.0).powf(uf(0, 2));
            lit(mask(if uf(0, 3) > 0.5 { 1.0 - x } else { x }))
        }
        "px_fog" => {
            let z = chan(&i[1], &u[2], l[0]);
            let t = (-uf(0, 1) * (z - uf(0, 0)).max(0.0)).exp();
            lit([0, 1, 2].map(|c| i[0][c] * t + uf(1, c) * (1.0 - t) * i[0][3]).into_iter().chain([i[0][3]]).collect::<Vec<_>>().try_into().ok()?)
        }
        "px_position" => {
            let q: Vec<f64> = (0..3).map(|c| (i[0][c] - uf(0, c)) / uf(1, c).max(1e-9)).collect();
            let d = if l[0] == 1 { q.iter().map(|x| x.abs()).fold(0.0, f64::max) } else { (0..3).map(|c| (i[0][c] - uf(0, c)).powi(2)).sum::<f64>().sqrt() / uf(1, 0).max(1e-9) };
            let s = uf(2, 0);
            let m = if s > 0.0 { 1.0 - smooth(1.0 - s, 1.0, d) } else if d <= 1.0 { 1.0 } else { 0.0 };
            lit(mask(if l[1] == 1 { 1.0 - m } else { m }))
        }
        "px_relight" => {
            let mut v = [0, 1, 2].map(|c| if l[0] == 1 { i[1][c] * 2.0 - 1.0 } else { i[1][c] });
            if l[1] == 0 {
                v[1] = -v[1]
            }
            if l[2] == 1 {
                let n = v.iter().map(|x| x * x).sum::<f64>().sqrt();
                v = v.map(|x| x / n.max(1e-12))
            }
            let on = (0..3).map(|c| v[c] * uf(0, c)).sum::<f64>().max(0.0);
            lit([i[0][0] * (uf(0, 3) + uf(1, 0) * on), i[0][1] * (uf(0, 3) + uf(1, 1) * on), i[0][2] * (uf(0, 3) + uf(1, 2) * on), i[0][3]])
        }
        "px_weave" => lit(if (pos[1].floor() as i64) & 1 == l[0] as i64 { i[0] } else { i[1] }),
        _ => None,
    }
}
fn run(p: &Px, ins: &[Tex], u: &[Row], fused: bool) -> Vec<[f32; 4]> {
    let d = def(p.name).unwrap();
    let mut rows = vec![[0.0f32; 4]];
    rows.extend(std::iter::repeat_n([0.0f32; 4], d.1));
    rows.extend(u);
    rows.resize(rows.len().max(16), [0.0; 4]);
    let q = &gpu().main;
    let out = q.texture(W, H, fmt::RGBA32F);
    let mut cmd = q.cmd("op");
    if fused {
        let mut steps: Vec<Step> = (0..d.1).map(Step::Read).collect();
        let mut at: Vec<usize> = (0..d.1).map(|i| 1 + i).collect();
        steps.push(Step::Px(*p, (0..d.1).collect()));
        at.push(1 + d.1);
        let k = kernel(&Program { steps, leaves: d.1, rows: at }, true).unwrap();
        dispatch(&mut cmd, &k, "op", &out, ins, &rows, &[]);
    } else {
        let k = gpu().compute_pipeline(&single().unwrap(), &format!("one_{}", p.name), &[]).unwrap();
        dispatch(&mut cmd, &k, "op", &out, ins, &rows, &p.lits);
    }
    cmd.commit().wait().unwrap();
    read(&out)
}
/// An operation with constants that it may have.
fn op_of(g: &mut Rng, d: &'static Def, round: i32) -> Px {
    let choices: &[i32] = match d.0 {
        "px_merge" => &[11, 11, 2],
        "px_channels" => &[8, 12, 12, 12, 12],
        "px_combine" => &[5],
        "px_channel" | "px_range" => &[6],
        "px_alpha" => &[4],
        "px_gain" => &[2, 2],
        "px_despill" => &[4],
        "px_background" => &[4, 2],
        "px_gradient" => &[4],
        "px_pattern" | "px_depth" => &[6],
        "px_relight" => &[2, 2, 2],
        "px_fog" => &[6],
        "px_position" => &[2, 2],
        "px_matrix" | "px_log" | "px_wrap" | "px_key_luma" | "px_key_chroma" | "px_key_volume" | "px_key_diff" | "px_fractal" | "px_sky" | "px_grain" | "px_weave" => &[2],
        "px_noise" => &[1],
        _ => &[],
    };
    let mut lits: Vec<i32> = choices.iter().map(|n| g.below(*n as usize) as i32).collect();
    if d.0 == "px_merge" {
        (lits[0], lits[1], lits[2]) =
            (round % 11, if round < 22 { 0 } else { [0, 1, 2, 3, 4, 8, 9, 10][g.below(8)] }, (round / 11) & 1)
    }
    Px { name: d.0, nums: d.2, pos: d.3, lits: [0; 5], n: 0 }.lit(&lits)
}
/// Numbers for it.
fn numbers_of(g: &mut Rng, d: &Def, round: i32) -> Vec<Row> {
    let n = |g: &mut Rng, a: f64, b: f64| (a + (b - a) * g.next()) as f32;
    let luma = [0.2126f32, 0.7152, 0.0722, 0.0];
    match d.0 {
        "px_gain" => {
            let v = |g: &mut Rng, a, b| [n(g, a, b), n(g, a, b), n(g, a, b), n(g, a, b)];
            vec![
                v(g, 0.2, 2.0),
                v(g, -0.1, 0.1),
                v(g, 0.5, 2.0),
                v(g, -0.1, 0.1),
                [n(g, 0.5, 1.5), 0.18, n(g, 0.0, 2.0), 0.0],
                luma,
            ]
        }
        "px_rect" | "px_ellipse" => {
            let a = n(g, 0.0, 6.0);
            vec![
                [n(g, 10., 50.), n(g, 5., 25.), n(g, 8., 20.), n(g, 6., 12.)],
                [a.cos(), a.sin(), [0.0, 6.0][round as usize % 2], if d.0 == "px_rect" { n(g, 0., 5.) } else { 0.0 }],
            ]
        }
        "px_range" | "px_key_luma" => vec![
            [luma[0], luma[1], luma[2], (round % 2) as f32],
            [n(g, 0., 0.5), n(g, 0.5, 1.0), n(g, 0.01, 0.2), n(g, 0.01, 0.2)],
        ],
        "px_channel" => vec![[luma[0], luma[1], luma[2], (round % 2) as f32]],
        "px_despill" => {
            let k = g.below(3);
            vec![std::array::from_fn(|c| if c == 3 { 0.8 } else { (c == k) as u8 as f32 }), [1.0, 1.0, 1.0, 0.5], luma]
        }
        "px_crop" | "px_letterbox" => vec![
            [n(g, 0., 20.), n(g, 0., 10.), n(g, 30., 64.), n(g, 15., 32.)],
            if d.0 == "px_crop" { [[0.0, 5.0][round as usize % 2], 0., 0., 0.] } else { [0.1, 0.2, 0.3, 0.5] },
        ],
        "px_matrix" => (0..3).map(|_| [n(g, -1., 1.), n(g, -1., 1.), n(g, -1., 1.), n(g, -0.2, 0.2)]).collect(),
        "px_merge" => vec![[n(g, 0., 1.), n(g, 0., 1.), n(g, 0., 1.), n(g, 0.5, 2.)]],
        "px_mlevel" => vec![[n(g, 0., 0.3), n(g, 0.5, 1.), n(g, 0.5, 2.), (round % 2) as f32]],
        "px_mscale" => vec![[n(g, 0., 1.), (round % 2) as f32, 0., 0.]],
        "px_alpha" => vec![[(round % 2) as f32, (round / 2 % 2) as f32, 0., 0.]],
        "px_key_diff" => vec![[n(g, 0., 0.1), n(g, 0.1, 0.4), (round % 2) as f32, (round / 2 % 2) as f32]],
        "px_channels" => vec![luma],
        "px_background" => (0..4).map(|_| [n(g, 0., 2.), n(g, 0., 2.), n(g, 0., 2.), 1.0]).chain([[W as f32, H as f32, 0., 0.]]).collect(),
        "px_plasma" => vec![[0.1, 0.2, 0.3, 1.], [0.5, 0.5, 0.1, 1.], [1., 0.7, 0.2, 1.], [0.02, n(g, 0., 2.), (round % 5) as f32, 0.], [32., 16., 0., 0.]],
        "px_fractal" => vec![[0.1, 0.2, 0.3, 1.], [0.5, 0.5, 0.1, 1.], [1., 0., 0., 1.], [-0.5, 0., 0.06, 0.], [-0.8, 0.156, 40., 16.], [32., 16., 0., 0.]],
        "px_sky" => vec![[0.1, 0.2, 0.5, 1.], [0.6, 0.7, 0.8, 1.], [0.1, 0.1, 0.05, 1.], [1., 0.9, 0.7, 1.], [n(g, -1., 1.), 40., 24., 32.], [0.3, 0.8, 0.2, 0.2], [-1., -0.32, 10., -3.], [0.45, 2., 0., 0.]],
        "px_pattern" => vec![[0.1, 0.2, 0.3, 1.], [0.5, 0.5, 0.1, 1.], [32., 16., 0.8, 0.6], [n(g, 6., 14.), n(g, 0.2, 0.8), 0., 0.]],
        "px_grain" => vec![[0.1, [1.0, 1.7][round as usize % 2], round as f32, 3.], [1., 0.5, 0.8, 0.]],
        "px_depth" => vec![[n(g, 0., 0.3), n(g, 0.5, 1.2), n(g, 0.5, 2.), (round % 2) as f32], luma],
        "px_relight" => vec![[0.3, 0.5, 0.8, n(g, 0., 1.)], [n(g, 0., 2.), n(g, 0., 2.), n(g, 0., 2.), 0.]],
        "px_fog" => vec![[n(g, 0., 0.5), n(g, 0., 3.), 0., 0.], [n(g, 0., 1.), n(g, 0., 1.), n(g, 0., 1.), 1.], luma],
        "px_position" => vec![[n(g, 0.2, 0.8), n(g, 0.2, 0.8), n(g, 0.2, 0.8), 0.], [n(g, 0.2, 0.6), n(g, 0.2, 0.6), n(g, 0.2, 0.6), 0.], [(round % 3) as f32 * 0.25, 0., 0., 0.]],
        "px_key_ultra" => {
            let d = [n(g, -0.4, 0.4), n(g, -0.4, 0.4), n(g, -0.4, 0.4)];
            let len = d.iter().map(|x| x * x).sum::<f32>();
            vec![
                [d[0], d[1], d[2], len],
                [n(g, 0., 0.3), n(g, 0.5, 1.), n(g, 0., 1.), 0.0],
                [[0.0, 1.0][round as usize % 2], n(g, 0., 1.), 0., 0.],
                [luma[0], luma[1], luma[2], n(g, 0.1, 0.6)],
            ]
        }
        "px_solid" | "px_edge" => vec![[n(g, 0., 1.), n(g, 0.5, 1.), 0., 0.]],
        "px_ramp" => vec![[n(g, 0., 30.), n(g, 0., 30.), n(g, 30., 60.), n(g, 0., 30.)]],
        _ => vec![[n(g, 0., 1.), n(g, 0., 1.), n(g, 0., 1.), n(g, 0., 1.)]; 8],
    }
}
#[test]
fn every_operation_is_its_formula() {
    let mut g = Rng(0x1234_5678_9abc_def1);
    let mut known = 0;
    for d in OPS {
        let rounds = if d.0 == "px_merge" || d.0 == "px_channels" { 44 } else { 8 };
        for round in 0..rounds {
            let p = op_of(&mut g, d, round);
            let pics: Vec<Vec<[f32; 4]>> = (0..d.1).map(|_| (0..W * H).map(|_| g.pixel()).collect()).collect();
            let ins: Vec<Tex> = pics.iter().map(|x| tex(x)).collect();
            let u = numbers_of(&mut g, d, round);
            let (a, b) = (run(&p, &ins, &u, false), run(&p, &ins, &u, true));
            for k in 0..(W * H) as usize {
                let at: Vec<C> = pics.iter().map(|x| x[k].map(f64::from)).collect();
                let pos = [(k as u32 % W) as f64 + 0.5, (k as u32 / W) as f64 + 0.5];
                // kernels and single operations do the same
                for c in 0..4 {
                    let (x, y) = (a[k][c], b[k][c]);
                    assert!(x.to_bits() == y.to_bits(), "{} {:?} {u:?}: single {x:e} kernel {y:e} (of {:?})", d.0, p.lits, at);
                }
                let Some(want) = reference(&p, &at, &u, pos) else { continue };
                known += 1;
                let masks = want[3] == 1.0 && want[1] == 0.0 && want[2] == 0.0;
                for c in 0..if masks { 1 } else { 4 } {
                    let (x, y) = (b[k][c] as f64, want[c].clamp(-65504.0, 65504.0));
                    // the first-order distance to an ellipse is exact on its outline and near it
                    let rough = if d.0 == "px_ellipse" { 0.06 } else { 0.0 };
                    let big = at.iter().flatten().fold(1.0f64, |m, v| m.max(v.abs()));
                    let tol = 2e-3 * y.abs().max(1e-2) + 3e-5 * big.min(1e3) + rough;
                    assert!((x - y).abs() <= tol, "{} {:?} u {u:?}: {x} want {y} (channel {c}, inputs {at:?})", d.0, p.lits);
                }
            }
        }
    }
    assert!(known > 100_000, "{known}");
}
/// What a composition is drawn with while its kernel is made gives the same bits as the kernel: operations one after the other, all of them, at random.
#[test]
fn a_kernel_and_its_operations_one_by_one_are_the_same() {
    let mut g = Rng(0x0dd5_eed5_0bad_cafe);
    let q = &gpu().main;
    let spaces = ["rec709", "srgb", "slog3-sgamut3cine", "pq", "hlg", "acescct", "davinci-intermediate", "dlogm"].map(space);
    let mut used = HashSet::new();
    let mut wrong = vec![];
    for round in 0..64 {
        let (mut p, mut u) = (Program::default(), vec![[3.0, 5.0, W as f32, H as f32]]);
        let leaves: Vec<Tex> = (0..3).map(|_| tex(&(0..W * H).map(|_| g.pixel()).collect::<Vec<_>>())).collect();
        p.leaves = leaves.len();
        for l in 0..leaves.len() {
            p.rows.push(u.len());
            if l == 1 {
                // through homographies, with several looks at a pixel
                let n = 1 + g.below(3);
                u.extend([[0.0, 0.0, W as f32, H as f32]; 2]);
                for _ in 0..n {
                    let r = |g: &mut Rng, a: f64| ((g.next() - 0.5) * a) as f32;
                    u.extend([[1.0 + r(&mut g, 0.6), r(&mut g, 0.4), r(&mut g, 9.0), 0.0], [r(&mut g, 0.4), 1.0 + r(&mut g, 0.6), r(&mut g, 9.0), 0.0], [r(&mut g, 1e-3), r(&mut g, 1e-3), 1.0, 0.0]])
                }
                p.steps.push(Step::Sample(l, g.below(4) as i32, g.below(4) as i32, n, 1 + g.below(6)))
            } else {
                u.push([g.below(5) as f32 - 2.0, g.below(5) as f32 - 2.0, 0.0, 0.0]);
                p.steps.push(Step::Read(l))
            }
        }
        for k in 0..1 + g.below(12) {
            // (each of them comes first in some program)
            let d = if k == 0 { &OPS[round as usize % OPS.len()] } else { &OPS[g.below(OPS.len())] };
            let mut x = op_of(&mut g, d, round);
            p.rows.push(u.len());
            if ["px_decode", "px_encode"].contains(&d.0) {
                let (a, b) = (spaces[g.below(8)], spaces[g.below(8)]);
                let (rows, kind) = decode_rows(a, b);
                u.extend(rows);
                x = x.lit(&[kind])
            } else {
                u.extend(numbers_of(&mut g, d, round))
            }
            // the last ones first
            let n = p.steps.len();
            let ins = (0..d.1).map(|i| if i == 0 { n - 1 } else { g.below(n) }).collect();
            p.steps.push(Step::Px(x, ins));
            used.insert(d.0);
        }
        u.extend([[0.0; 4]; 8]);
        // (as it is kept, and all that the numbers are)
        for f in [fmt::RGBA16F, fmt::RGBA32F] {
            let (one, all) = (q.texture(W, H, f), q.texture(W, H, f));
            let mut cmd = q.cmd("same");
            one_by_one(&mut cmd, q, &p, &leaves, &u, [0, 0, W as i32, H as i32], &one).unwrap();
            dispatch(&mut cmd, &kernel(&p, true).unwrap(), "same", &all, &leaves, &u, &[]);
            let n = (W * H) as usize * pn_gpu::bytes_per_pixel(f);
            let b = [q.buffer(n), q.buffer(n)];
            cmd.copy_to_buffer(&one, &b[0]);
            cmd.copy_to_buffer(&all, &b[1]);
            cmd.commit().wait().unwrap();
            let (a, b) = (b[0].read::<u8>(0, n), b[1].read::<u8>(0, n));
            // (zero and minus zero are the same number)
            let w = n / (W * H) as usize / 4;
            let zero = |x: &[u8]| x[..w - 1].iter().all(|b| *b == 0) && x[w - 1] & 0x7f == 0;
            let k = a.chunks(w).zip(b.chunks(w)).filter(|(a, b)| a != b && !(zero(a) && zero(b))).count() * w;
            if k > 0 {
                wrong.push(format!("program {round}, {f:?}: {k} of {n} bytes: {:?}", p.steps))
            }
        }
    }
    assert_eq!(used.len(), OPS.len());
    assert!(wrong.is_empty(), "{}: {wrong:#?}", wrong.len());
}
#[test]
fn coverage_is_the_area_of_the_pixel() {
    let q = &gpu().main;
    let mut p = Project::default();
    let s = p.add_sequence(Sequence { width: 96, height: 64, ..Default::default() });
    let p = Arc::new(p);
    let plan = Plan::build(&p, p.seq(s).unwrap(), Time::ZERO, &RenderOpts::new(96, 64));
    let frames = |_: &Need| None;
    let env = Env { plan: &plan, frames: &frames, q, below: None };
    let mut g = Rng(99);
    for round in 0..40 {
        // random polygons, some crossing themselves, some larger than the frame
        let n = 3 + g.below(9);
        let far = if round % 3 == 0 { 200.0 } else { 0.0 };
        let pts: Vec<[f64; 2]> = (0..n).map(|_| [g.next() * (96.0 + far) - far * 0.5, g.next() * (64.0 + far) - far * 0.5]).collect();
        let even = round % 2 == 1;
        let job =
            raster::Job::new(vec![raster::Part { lines: vec![outline::Line::closed(pts.clone())], weight: 1.0 }], even, 0.0, 0.0, false);
        let mut cmd = q.cmd("raster");
        // the whole frame, and a part that does not start at zero
        let rect = if round % 4 == 0 { [13, 7, 70, 50] } else { [0, 0, 96, 64] };
        let t = raster::draw(&mut Ctx::new(&mut cmd, &env, Time::ZERO, space("rec709")), &job, rect).unwrap();
        let copy = q.texture(rect[2] as u32, rect[3] as u32, fmt::RGBA32F);
        dispatch(
            &mut cmd,
            &gpu().compute_pipeline(&single().unwrap(), "one_copy", &[]).unwrap(),
            "copy",
            &copy,
            &[t],
            &[[0.0; 4], [0.0; 4]],
            &[],
        );
        cmd.commit().wait().unwrap();
        let got = read(&copy);
        let winding = |x: f64, y: f64| -> i32 {
            (0..n)
                .map(|i| (pts[i], pts[(i + 1) % n]))
                .map(|(a, b)| {
                    if (a[1] > y) == (b[1] > y) {
                        return 0;
                    }
                    let t = (y - a[1]) / (b[1] - a[1]);
                    if a[0] + (b[0] - a[0]) * t < x { if b[1] > a[1] { 1 } else { -1 } } else { 0 }
                })
                .sum()
        };
        let (mut worst, mut sum, mut simple) = (0.0f64, 0.0, 0);
        for j in 0..rect[3] {
            for i in 0..rect[2] {
                const K: i32 = 16;
                let mut inside = 0;
                let mut kinds = HashSet::new();
                for v in 0..K {
                    for w in 0..K {
                        let x = rect[0] as f64 + i as f64 + (w as f64 + 0.5) / K as f64;
                        let y = rect[1] as f64 + j as f64 + (v as f64 + 0.5) / K as f64;
                        let k = winding(x, y);
                        kinds.insert(k);
                        inside += if even { k.rem_euclid(2) } else { (k != 0) as i32 }
                    }
                }
                let want = inside as f64 / (K * K) as f64;
                let e = (got[(j * rect[2] + i) as usize][0] as f64 - want).abs();
                // where more than one edge with different fillings meets in a pixel, areas are an approximation
                let two = kinds.len() <= 2 && kinds.iter().all(|k| (0..=1).contains(&k.abs()) || kinds.len() == 1);
                if two {
                    worst = worst.max(e);
                    simple += 1
                }
                sum += e
            }
        }
        assert!(simple > 1000 && worst < 0.07, "round {round}: worst {worst} of {simple}");
        assert!(sum / (rect[2] * rect[3]) as f64 <= 0.004, "round {round}: mean {}", sum / (rect[2] * rect[3]) as f64);
    }
}
#[test]
fn edges_move_by_exactly_the_radius() {
    let q = &gpu().main;
    let mut p = Project::default();
    let s = p.add_sequence(Sequence { width: 96, height: 64, ..Default::default() });
    let p = Arc::new(p);
    let plan = Plan::build(&p, p.seq(s).unwrap(), Time::ZERO, &RenderOpts::new(96, 64));
    let frames = |_: &Need| None;
    let env = Env { plan: &plan, frames: &frames, q, below: None };
    let mut g = Rng(5);
    let src: Vec<f32> = (0..96 * 64)
        .map(|i| {
            if (i % 96) > 40 && (i / 96) > 20 && (i / 96) < 45 {
                0.3 + 0.7 * g.next() as f32
            } else if g.below(300) == 0 {
                g.next() as f32
            } else {
                0.0
            }
        })
        .collect();
    let h: Vec<half::f16> = src.iter().map(|x| half::f16::from_f32(*x)).collect();
    let t = q.texture_from(96, 64, fmt::R16F, bytemuck::cast_slice(&h));
    for r in [1.0f64, 3.0, 7.0, 13.0, -1.0, -4.0, -9.0] {
        let mut cmd = q.cmd("grow");
        let x = keyer::grow(&mut Ctx::new(&mut cmd, &env, Time::ZERO, space("rec709")), &t, r as f32).unwrap();
        let copy = q.texture(96, 64, fmt::RGBA32F);
        dispatch(
            &mut cmd,
            &gpu().compute_pipeline(&single().unwrap(), "one_copy", &[]).unwrap(),
            "copy",
            &copy,
            &[x],
            &[[0.0; 4], [0.0; 4]],
            &[],
        );
        cmd.commit().wait().unwrap();
        let got = read(&copy);
        let k = r.abs() as i32;
        for y in 0..64i32 {
            for x in 0..96i32 {
                let mut v = h[(y * 96 + x) as usize].to_f32();
                for dy in -k..=k {
                    for dx in -k..=k {
                        let (a, b) = (x + dx, y + dy);
                        if dx * dx + dy * dy <= k * k && (0..96).contains(&a) && (0..64).contains(&b) {
                            let s = h[(b * 96 + a) as usize].to_f32();
                            v = if r > 0.0 { v.max(s) } else { v.min(s) }
                        }
                    }
                }
                assert_eq!(got[(y * 96 + x) as usize][0], v, "radius {r} at {x},{y}");
            }
        }
    }
}
/// A brush covers what lies within its radius of its line, softly over as much of it as was asked for; eraser or not, whole frame or a part of it.
#[test]
fn brushes_cover_their_distance() {
    let q = &gpu().main;
    let mut p = Project::default();
    let s = p.add_sequence(Sequence { width: 96, height: 64, ..Default::default() });
    let p = Arc::new(p);
    let plan = Plan::build(&p, p.seq(s).unwrap(), Time::ZERO, &RenderOpts::new(96, 64));
    let frames = |_: &Need| None;
    let env = Env { plan: &plan, frames: &frames, q, below: None };
    let mut g = Rng(2025);
    for round in 0..24 {
        let n = 1 + g.below(9);
        let closed = round % 5 == 4 && n > 2;
        let mut pts: Vec<[f64; 2]> = (0..n).map(|_| [g.next() * 120.0 - 12.0, g.next() * 80.0 - 8.0]).collect();
        if n == 1 {
            // a dab
            pts.push(pts[0])
        }
        let r = 2.0 + g.next() * 14.0;
        let soft = [0.0, r * 0.5, r][round % 3];
        let line = outline::Line { feather: vec![[r, soft]; pts.len()], pts: pts.clone(), closed };
        let job = raster::Job::strokes(vec![line], 1.0);
        let mut cmd = q.cmd("strokes");
        let rect = if round % 4 == 0 { [13, 7, 70, 50] } else { [0, 0, 96, 64] };
        let t = raster::draw(&mut Ctx::new(&mut cmd, &env, Time::ZERO, space("rec709")), &job, rect).unwrap();
        let copy = q.texture(rect[2] as u32, rect[3] as u32, fmt::RGBA32F);
        dispatch(&mut cmd, &gpu().compute_pipeline(&single().unwrap(), "one_copy", &[]).unwrap(), "copy", &copy, &[t], &[[0.0; 4], [0.0; 4]], &[]);
        cmd.commit().wait().unwrap();
        let got = read(&copy);
        let m = pts.len();
        for j in 0..rect[3] {
            for i in 0..rect[2] {
                let (x, y) = (rect[0] as f64 + i as f64 + 0.5, rect[1] as f64 + j as f64 + 0.5);
                let d = (0..if closed { m } else { m - 1 })
                    .map(|k| {
                        let (a, b) = (pts[k], pts[(k + 1) % m]);
                        let e = [b[0] - a[0], b[1] - a[1]];
                        let l = e[0] * e[0] + e[1] * e[1];
                        let u = if l > 0.0 { (((x - a[0]) * e[0] + (y - a[1]) * e[1]) / l).clamp(0.0, 1.0) } else { 0.0 };
                        (x - a[0] - e[0] * u).hypot(y - a[1] - e[1] * u)
                    })
                    .fold(f64::MAX, f64::min);
                let want = if soft <= 1.0 {
                    (r - d + 0.5).clamp(0.0, 1.0)
                } else {
                    let z = ((r - d) / soft).clamp(0.0, 1.0);
                    z * z * (3.0 - 2.0 * z)
                };
                let v = got[(j * rect[2] + i) as usize][0] as f64;
                assert!((v - want).abs() < 2e-3, "round {round} at {i},{j}: {v} want {want}");
                // what it says about where it is
                let a = job.area.0;
                assert!(want == 0.0 || x >= a[0] && y >= a[1] && x <= a[2] && y <= a[3], "round {round}: {x},{y} lies outside of {a:?}");
            }
        }
    }
}
/// The wand against a walk over neighbours: exactly the pixels that are alike, and of those exactly the ones that hang together, also through spirals
/// and mazes.
#[test]
fn the_wand_takes_what_hangs_together() {
    let q = &gpu().main;
    let (w, h) = (96usize, 64usize);
    let mut p = Project::default();
    let s = p.add_sequence(Sequence { width: w as u32, height: h as u32, ..Default::default() });
    let p = Arc::new(p);
    let plan = Plan::build(&p, p.seq(s).unwrap(), Time::ZERO, &RenderOpts::new(w as u32, h as u32));
    let frames = |_: &Need| None;
    let env = Env { plan: &plan, frames: &frames, q, below: None };
    let mut g = Rng(411);
    for round in 0..18usize {
        let wall = |x: usize, y: usize, g: &mut Rng| -> bool {
            match round % 3 {
                // a spiral: one path, as long as it gets
                0 => {
                    let (cx, cy) = (x as i32 - 48, y as i32 - 32);
                    let ring = cx.abs().max(cy.abs());
                    ring % 2 == 1 && !(cy == ring && cx == -ring + 1 - (ring / 2) % 2) && ring < 32
                }
                // rows joined at alternating ends
                1 => y % 2 == 1 && x != if y / 2 % 2 == 0 { w - 1 } else { 0 },
                // noise near the threshold of hanging together
                _ => g.next() < 0.40,
            }
        };
        let base: Vec<[f32; 4]> = (0..w * h)
            .map(|i| {
                let off = wall(i % w, i / w, &mut g);
                let v = if off { 0.8 } else { 0.2 } + g.next() as f32 * 0.004;
                let a = if round % 4 == 3 && i % 7 == 0 { 0.5 } else { 1.0 };
                [v * a, v * 0.5 * a, v * 0.25 * a, a].map(|x| half::f16::from_f32(x).to_f32())
            })
            .collect();
        let half: Vec<half::f16> = base.iter().flatten().map(|x| half::f16::from_f32(*x)).collect();
        let t = q.texture_from(w as u32, h as u32, fmt::RGBA16F, bytemuck::cast_slice(&half));
        let at = [g.below(w), g.below(h)];
        let (tolerance, softness) = ([0.02f32, 0.05, 0.3][g.below(3)], [0.0f32, 0.1][round % 2]);
        for connected in [false, true] {
            let mut cmd = q.cmd("wand");
            let x = keyer::wand(&mut Ctx::new(&mut cmd, &env, Time::ZERO, space("rec709")), &keyer::Wand { at: [at[0] as f32 + 0.4, at[1] as f32 + 0.4], tolerance, softness, connected }, &t).unwrap();
            let copy = q.texture(w as u32, h as u32, fmt::RGBA32F);
            dispatch(&mut cmd, &gpu().compute_pipeline(&single().unwrap(), "one_copy", &[]).unwrap(), "copy", &copy, &[x], &[[0.0; 4], [0.0; 4]], &[]);
            cmd.commit().wait().unwrap();
            let got = read(&copy);
            let c = |i: usize| base[i].map(f64::from);
            let seed = at[1] * w + at[0];
            let like: Vec<f64> = (0..w * h)
                .map(|i| {
                    let (a, b) = (c(i), c(seed));
                    let (x, y) = (st(&a).map(lg), st(&b).map(lg));
                    let r = ((0..3).map(|k| (x[k] - y[k]).powi(2)).sum::<f64>() + (a[3] - b[3]).powi(2)).sqrt();
                    if softness <= 0.0 { (r <= tolerance as f64) as u8 as f64 } else { 1.0 - smooth(tolerance as f64, (tolerance + softness) as f64, r) }
                })
                .collect();
            let mut inside = vec![!connected; w * h];
            if connected {
                let mut todo = vec![seed];
                inside[seed] = true;
                while let Some(i) = todo.pop() {
                    let (x, y) = (i % w, i / w);
                    for n in [(x > 0).then(|| i - 1), (x + 1 < w).then(|| i + 1), (y > 0).then(|| i - w), (y + 1 < h).then(|| i + w)].into_iter().flatten() {
                        if !inside[n] && like[n] > 0.0 {
                            inside[n] = true;
                            todo.push(n)
                        }
                    }
                }
            }
            let n = inside.iter().filter(|x| **x).count();
            for i in 0..w * h {
                let want = if inside[i] { like[i] } else { 0.0 };
                // at the very threshold a pixel may be on either side
                let near = softness <= 0.0 && like[i] != (got[i][0] as f64) && {
                    let (a, b) = (c(i), c(seed));
                    let r = ((0..3).map(|k| (lg(st(&a)[k]) - lg(st(&b)[k])).powi(2)).sum::<f64>() + (a[3] - b[3]).powi(2)).sqrt();
                    (r - tolerance as f64).abs() < 1e-5
                };
                assert!(near || (got[i][0] as f64 - want).abs() < 2e-3, "round {round} connected {connected} at {},{} ({n} inside): {} want {want}", i % w, i / w, got[i][0]);
            }
        }
    }
}
/// Every value knows where it can be anything but nothing, and is nothing outside of that; what is small is drawn small. Random graphs, and the
/// domains of the plain ones said.
#[test]
fn values_are_nothing_outside_of_their_domain() {
    let (w, h) = (96u32, 64u32);
    let made = |make: &dyn Fn(&mut Project, Id) -> Id| -> (Plan, CompPlan) {
        let mut p = Project::default();
        let r = p.default_rate;
        let s = p.add_sequence(Sequence { width: w, height: h, rate: r, ..Default::default() });
        let c = pn_model::edit::new_comp(&mut p, "");
        let out = make(&mut p, c);
        pn_model::edit::connect_comp_nodes(&mut p, c, out, 0, 0).unwrap();
        let t = p.new_id();
        let id = p.new_id();
        let clip = Clip { id, kind: ClipKind::Comp, comp: c, dur: Time::SECOND, ..Default::default() };
        p.seq_mut(s).unwrap().video = vec![Arc::new(Track { id: t, clips: vec![Arc::new(clip)], ..Default::default() })];
        let p = Arc::new(p);
        let mut plan = Plan::build(&p, p.seq(s).unwrap(), Time::ZERO, &RenderOpts { transparent: true, ..RenderOpts::new(w, h) });
        let seq = p.seq(s).unwrap().clone();
        let (tr, clip) = (seq.video[0].clone(), seq.video[0].clips[0].clone());
        let space = plan.out;
        let f = For { clip: &clip, fx: None, seq_t: Time::ZERO, depth: 0, space: Light::new(space, false, None), echo: false, sides: false };
        let cp = plan.comp(&tr, c, &f).unwrap();
        (plan, cp)
    };
    let add = |p: &mut Project, c: Id, kind: &str, v: serde_json::Value, from: &[(Id, &str)]| -> Id {
        let k = pn_model::comp_kinds::kind(kind).unwrap();
        let mut params = ParamSet::default();
        for (id, x) in v.as_object().into_iter().flatten() {
            params.set_json(k.schema, id, x, None).unwrap()
        }
        let n = pn_model::edit::add_comp_node(p, c, &pn_model::edit::NewNode { kind: kind.into(), params, ..Default::default() }).unwrap();
        for (f, port) in from {
            pn_model::edit::connect_comp_nodes(p, c, *f, n, k.port_named(port).unwrap()).unwrap()
        }
        n
    };
    use serde_json::json;
    // ---- what the plain ones say: frame pixels of a shape 0.2 of the frame wide about its middle
    let rect = json!({"center": [0.5, 0.5], "size": [0.1, 0.25]});
    let inside = |c: &CompPlan, want: [f64; 4], slack: f64, what: &str| {
        // before it is encoded for the display the domain is that of the graph
        let a = c.ir.rod(c.out).0;
        for k in 0..4 {
            let d = a[k] - want[k];
            let (ok, over) = if k < 2 { (d <= 1e-6, -d) } else { (d >= -1e-6, d) };
            assert!(ok && over <= slack, "{what}: {a:?}, should be about {want:?}")
        }
    };
    let held = |make: &dyn Fn(&mut Project, Id, Id) -> Id| {
        made(&|p: &mut Project, c: Id| {
            let m = add(p, c, "mask.rect", rect.clone(), &[]);
            let x = add(p, c, "color", json!({"color": "#ffffff"}), &[]);
            let a = add(p, c, "alpha.set", json!({}), &[(x, "image"), (m, "matte")]);
            make(p, c, a)
        })
        .1
    };
    let (x0, x1, y0, y1) = (0.4 * w as f64, 0.6 * w as f64, 0.25 * h as f64, 0.75 * h as f64);
    inside(&held(&|_, _, a| a), [-1e7, -1e7, 1e7, 1e7], 0.0, "a colour everywhere with a matte somewhere is everywhere until it is multiplied");
    let cut = |p: &mut Project, c: Id, a: Id| add(p, c, "crop", json!({"left": 0.4, "right": 0.4, "top": 0.25, "bottom": 0.25}), &[(a, "image")]);
    inside(&held(&|p, c, a| cut(p, c, a)), [x0, y0, x1, y1], 1.5, "crop");
    inside(&held(&|p, c, a| { let x = cut(p, c, a); add(p, c, "transform", json!({"center": [0.75, 0.5]}), &[(x, "image")]) }), [x0 + 24.0, y0, x1 + 24.0, y1], 3.0, "moved");
    inside(&held(&|p, c, a| { let x = cut(p, c, a); add(p, c, "gain", json!({"exposure": 1}), &[(x, "image")]) }), [x0, y0, x1, y1], 1.5, "brighter");
    let two = |op: &'static str| {
        held(&move |p, c, a| {
            let x = cut(p, c, a);
            let y = add(p, c, "crop", json!({"left": 0.5, "right": 0.2, "top": 0.25, "bottom": 0.25}), &[(a, "image")]);
            add(p, c, "merge", json!({"operator": op}), &[(x, "bg"), (y, "fg")])
        })
    };
    inside(&two("over"), [x0, y0, 0.8 * w as f64, y1], 1.5, "over: both");
    inside(&two("in"), [0.5 * w as f64, y0, 0.8 * w as f64, y1], 1.5, "in: the foreground's");
    inside(&two("atop"), [x0, y0, x1, y1], 1.5, "atop: the background's");
    inside(&two("mask"), [0.5 * w as f64, y0, x1, y1], 1.5, "mask: what both have");
    // ---- random graphs: drawn over the whole frame, nothing is outside
    let mut g = Rng(0x55aa_1234);
    let mut small = 0;
    for round in 0..60 {
        let seed = (g.next() * 1e9) as u64 + 1;
        let (plan, c) = made(&|p: &mut Project, c: Id| {
            let mut g = Rng(seed);
            let mut pics = vec![add(p, c, "color", json!({"color": "#30a060"}), &[])];
            let mut masks: Vec<Id> = vec![];
            for _ in 0..4 + g.below(10) {
                let at = |g: &mut Rng, v: &[Id]| v[g.below(v.len())];
                let a = at(&mut g, &pics);
                let b = at(&mut g, &pics);
                let xy = [0.1 + 0.8 * g.next(), 0.1 + 0.8 * g.next()];
                match g.below(11) {
                    0 | 1 => masks.push(add(p, c, ["mask.rect", "mask.ellipse"][g.below(2)], json!({"center": xy, "size": [0.02 + 0.2 * g.next(), 0.02 + 0.2 * g.next()], "rotation": 360.0 * g.next(), "softness": ([0.0, 90.0][g.below(2)])}), &[])),
                    2 if !masks.is_empty() => {
                        let m = at(&mut g, &masks);
                        let x = add(p, c, "alpha.set", json!({}), &[(a, "image"), (m, "matte")]);
                        pics.push(add(p, c, "alpha.multiply", json!({}), &[(x, "image")]))
                    }
                    3 => pics.push(add(p, c, "shape", json!({"type": (["rectangle", "ellipse", "star", "arrow"][g.below(4)]), "center": xy, "size": [40.0 + 400.0 * g.next(), 40.0 + 300.0 * g.next()], "softness": ([0.0, 60.0][g.below(2)])}), &[])),
                    4 => pics.push(add(p, c, "transform", json!({"center": xy, "scale": 0.3 + g.next(), "rotation": 360.0 * g.next()}), &[(a, "image")])),
                    5 => pics.push(add(p, c, "crop", json!({"left": 0.4 * g.next(), "right": 0.4 * g.next(), "top": 0.4 * g.next(), "bottom": 0.4 * g.next(), "softness": ([0.0, 80.0][g.below(2)])}), &[(a, "image")])),
                    6 => pics.push(add(p, c, "merge", json!({"operator": pn_model::comp_kinds::OPERATORS[g.below(11)], "opacity": 100.0 * g.next()}), &[(a, "bg"), (b, "fg")])),
                    7 => pics.push(add(p, c, "gain", json!({"exposure": 2.0 * g.next() - 1.0, "offset": [0.0, 0.0, 0.0, 0.0]}), &[(a, "image")])),
                    8 => pics.push(add(p, c, "light_wrap", json!({}), &[(a, "image"), (b, "background")])),
                    9 => pics.push(add(p, c, "matte", json!({"grow": 12.0 * g.next() - 6.0, "blur": 30.0 * g.next()}), &[(a, "image")])),
                    _ => pics.push(add(p, c, "resize", json!({"size": [300.0 + 900.0 * g.next(), 0]}), &[(a, "image")])),
                }
            }
            *pics.last().unwrap()
        });
        let frames = |_: &Need| None;
        let q = &gpu().main;
        let env = Env { plan: &plan, frames: &frames, q, below: None };
        let l = Layer::flat(&plan);
        let r = Renderer::new().unwrap();
        let mut cmd = q.cmd("domain");
        let mut info = RenderInfo::default();
        let t = r.comp(&mut cmd, &env, &c, &l, None, &mut info).unwrap();
        let copy = q.texture(w, h, fmt::RGBA32F);
        dispatch(&mut cmd, &gpu().compute_pipeline(&single().unwrap(), "one_copy", &[]).unwrap(), "copy", &copy, &[t], &[[0.0; 4], [0.0; 4]], &[]);
        cmd.commit().wait().unwrap();
        let a = c.ir.rod(c.out).0;
        if a[2] - a[0] < w as f64 * 0.9 {
            small += 1
        }
        for (i, x) in read(&copy).iter().enumerate() {
            let (px, py) = ((i as u32 % w) as f64, (i as u32 / w) as f64);
            let out = px + 1.0 <= a[0] || py + 1.0 <= a[1] || px >= a[2] || py >= a[3];
            assert!(!out || x.iter().all(|v| v.abs() < 1e-6), "round {round} (seed {seed}): {x:?} at {px},{py}, outside of {a:?}");
        }
    }
    assert!(small > 10, "{small} of 60 graphs are smaller than the frame");
}
