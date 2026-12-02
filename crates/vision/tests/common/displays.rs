//! Drawn screens whose place is known: monitors, laptops, telephones and television sets that show something (a page of text, a chat, a film, a table), in a
//! room, in a street, in the dark; seen from the side, near and far.
#![allow(dead_code)]

/// What a screen shows.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Shows {
    /// Dark lines on a light page.
    Page,
    /// Light lines on a dark page.
    Night,
    /// Bubbles to the left and right.
    Chat,
    /// A film: areas and a bright one.
    Film,
    Table,
}
/// A screen in a picture of `w` x `h`: its middle, its size without its frame and the thickness of that in points, how it is turned (degrees), and how much of
/// its right side is farther away (0: seen from the front).
#[derive(Copy, Clone, Debug)]
pub struct Screen {
    pub c: [f32; 2],
    pub size: [f32; 2],
    pub frame: f32,
    pub turn: f32,
    pub away: f32,
    pub shows: Shows,
    pub light: f32,
}
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Room {
    Wall,
    Street,
    Dark,
}
fn hash(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    ((h ^ (h >> 13)) & 0xffff) as f32 / 65535.0
}
fn noise(x: f32, y: f32) -> f32 {
    let (a, b) = (x.floor(), y.floor());
    let (u, v) = (x - a, y - b);
    let (u, v) = (u * u * (3.0 - 2.0 * u), v * v * (3.0 - 2.0 * v));
    let g = |i: i32, j: i32| hash(a as i32 + i, b as i32 + j);
    (g(0, 0) * (1.0 - u) + g(1, 0) * u) * (1.0 - v) + (g(0, 1) * (1.0 - u) + g(1, 1) * u) * v
}
impl Screen {
    /// Where a point of the picture lies on it: (0, 0) to (1, 1) what it shows; None: not on it, nor on its frame. The third: on the frame.
    pub fn at(&self, x: f32, y: f32) -> Option<(f32, f32, bool)> {
        let (s, c) = self.turn.to_radians().sin_cos();
        let (dx, dy) = (x - self.c[0], y - self.c[1]);
        let (px, py) = ((c * dx + s * dy) / self.size[0], (-s * dx + c * dy) / self.size[1]);
        // the right side is farther away: a point there stands for more
        let z = 1.0 - self.away * px;
        if z <= 0.05 {
            return None;
        }
        let (u, v) = (px / z + 0.5, py / z + 0.5);
        let (fx, fy) = (self.frame / self.size[0], self.frame / self.size[1]);
        if u < -fx || u > 1.0 + fx || v < -fy || v > 1.0 + fy {
            return None;
        }
        Some((u, v, !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v)))
    }
    /// A place of what it shows, in points of the picture.
    pub fn point(&self, u: f32, v: f32) -> [f32; 2] {
        let (a, b) = (u - 0.5, v - 0.5);
        // px = a z, z = 1 - away px
        let px = a / (1.0 + self.away * a);
        let py = b * (1.0 - self.away * px);
        let (s, c) = self.turn.to_radians().sin_cos();
        let (x, y) = (px * self.size[0], py * self.size[1]);
        [self.c[0] + c * x - s * y, self.c[1] + s * x + c * y]
    }
    pub fn corners(&self) -> [[f32; 2]; 4] {
        [self.point(0.0, 0.0), self.point(1.0, 0.0), self.point(1.0, 1.0), self.point(0.0, 1.0)]
    }
    /// What is seen at a place of it, 0..1.
    fn color(&self, u: f32, v: f32, f: f32) -> [f32; 3] {
        let k = self.size[0] / self.size[1];
        let c = match self.shows {
            Shows::Page | Shows::Night => {
                let line = (v * 18.0).floor();
                let word = noise(u * 22.0 * k.max(0.6), line * 7.3) > 0.42 && (v * 18.0).fract() < 0.5 && u > 0.06 && u < 0.5 + 0.44 * hash(line as i32, 3) && line > 0.0 && line < 17.0;
                let head = v < 0.06;
                let (page, ink) = if self.shows == Shows::Page { ([0.94, 0.95, 0.97], [0.12, 0.13, 0.16]) } else { ([0.11, 0.13, 0.17], [0.78, 0.82, 0.86]) };
                if head { [0.25, 0.42, 0.78] } else if word { ink } else { page }
            }
            Shows::Chat => {
                let row = (v * 7.0).floor();
                let right = hash(row as i32, 9) > 0.5;
                let long = 0.35 + 0.35 * hash(row as i32, 4);
                let (a, b) = if right { (0.94 - long, 0.94) } else { (0.06, 0.06 + long) };
                let inner = (v * 7.0).fract();
                if u > a && u < b && (0.18..0.82).contains(&inner) {
                    let word = noise(u * 30.0, (inner * 4.0).floor() + row * 11.0) > 0.5 && (inner * 4.0).fract() < 0.55 && u > a + 0.03 && u < b - 0.03;
                    if word { [0.1, 0.1, 0.1] } else if right { [0.45, 0.85, 0.5] } else { [0.95, 0.95, 0.95] }
                } else {
                    [0.86, 0.88, 0.9]
                }
            }
            Shows::Film => {
                let sky = [0.35 + 0.3 * v, 0.55 + 0.2 * v, 0.85];
                let hill = v > 0.6 + 0.08 * ((u + f * 0.004) * 9.0).sin();
                let sun = ((u - 0.7) * k).hypot(v - 0.25) < 0.12;
                if sun { [1.0, 0.95, 0.75] } else if hill { [0.2 + 0.2 * noise(u * 30.0 + f * 0.1, v * 30.0), 0.38, 0.18] } else { sky }
            }
            Shows::Table => {
                let (cu, cv) = ((u * 6.0).fract(), (v * 14.0).fract());
                let rule = cu < 0.03 || cv < 0.07;
                let word = (0.25..0.75).contains(&cv) && cu > 0.1 && cu < 0.2 + 0.6 * hash((u * 6.0) as i32, (v * 14.0) as i32) && noise(u * 60.0, (v * 14.0).floor()) > 0.45;
                if word { [0.1, 0.12, 0.2] } else if rule { [0.6, 0.62, 0.66] } else if (v * 14.0) < 1.0 { [0.75, 0.83, 0.95] } else { [0.97, 0.97, 0.98] }
            }
        };
        c.map(|x| x * self.light)
    }
}
fn behind(room: Room, x: f32, y: f32, h: f32) -> [f32; 3] {
    match room {
        Room::Wall => {
            let g = 0.52 + 0.05 * noise(x * 0.01, y * 0.013) - 0.12 * y / h + 0.02 * (hash(x as i32 / 2, y as i32 / 2) - 0.5);
            let table = y > h * 0.82;
            if table { [0.42 + 0.06 * noise(x * 0.03, y * 0.4), 0.3, 0.2] } else { [g, g * 0.98, g * 0.94] }
        }
        Room::Street => {
            let g = 0.3 + 0.35 * noise(x * 0.018, y * 0.011) + 0.12 * noise(x * 0.09, y * 0.08) + 0.04 * (hash(x as i32, y as i32) - 0.5);
            [g, g * 1.02, g * 1.06]
        }
        Room::Dark => {
            let g = 0.035 + 0.03 * noise(x * 0.01, y * 0.012) + 0.012 * hash(x as i32, y as i32);
            [g, g, g * 1.2]
        }
    }
}
/// One picture, RGB, with four samples a point.
pub fn drawn(w: u32, h: u32, room: Room, list: &[Screen], frame: f32) -> Vec<u8> {
    framed(w, h, room, list, frame, DARK)
}
/// Frames of screens.
pub const DARK: [f32; 3] = [0.03, 0.03, 0.035];
pub const SILVER: [f32; 3] = [0.74, 0.75, 0.77];
pub const WHITE: [f32; 3] = [0.93, 0.93, 0.93];
/// The same with frames of a colour.
pub fn framed(w: u32, h: u32, room: Room, list: &[Screen], frame: f32, color: [f32; 3]) -> Vec<u8> {
    use rayon::prelude::*;
    (0..(w * h) as usize)
        .into_par_iter()
        .flat_map_iter(|k| {
            let (x, y) = ((k as u32 % w) as f32, (k as u32 / w) as f32);
            let mut sum = [0.0f32; 3];
            for (ox, oy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let (px, py) = (x + ox, y + oy);
                let mut c = behind(room, px, py, h as f32);
                for s in list {
                    match s.at(px, py) {
                        Some((_, _, true)) => c = color,
                        Some((u, v, false)) => c = s.color(u, v, frame),
                        None => {}
                    }
                }
                (0..3).for_each(|i| sum[i] += c[i] * 0.25);
            }
            sum.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
        })
        .collect()
}
