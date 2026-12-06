//! From places in a room that is a cube (X to the right, Y to the front, Z up, 1 on its walls) to angles: ITU-R BS.2127-1 10.1.2 (positions) and 10.2.2
//! (extents). It is no plain geometry: the corners of the room are the loudspeakers at 30 and 110 degrees.

/// 6.8, `cart`, on the unit sphere.
pub fn direction(azimuth: f64, elevation: f64) -> [f64; 3] {
    let (a, e) = (-azimuth.to_radians(), elevation.to_radians());
    [a.sin() * e.cos(), a.cos() * e.cos(), e.sin()]
}
/// 6.7: the same angle as `y`, at or above `x`.
fn relative(x: f64, y: f64) -> f64 {
    x + (y - x).rem_euclid(360.0)
}
/// 10.1: azimuth of the left and the right end of a sector, and the places of the two in the room.
const SECTORS: [(f64, f64, [f64; 2], [f64; 2]); 5] = [
    (30.0, 0.0, [-1.0, 1.0], [0.0, 1.0]),
    (0.0, -30.0, [0.0, 1.0], [1.0, 1.0]),
    (-30.0, -110.0, [1.0, 1.0], [1.0, -1.0]),
    (-110.0, 110.0, [1.0, -1.0], [-1.0, -1.0]),
    (110.0, 30.0, [-1.0, -1.0], [-1.0, 1.0]),
];
/// Azimuth, elevation and distance of a place in the room.
pub fn polar([x, y, z]: [f64; 3]) -> (f64, f64, f64) {
    const LEVEL: f64 = 30.0;
    const CORNER: f64 = 45.0;
    if x.abs() < 1e-10 && y.abs() < 1e-10 {
        return if z.abs() < 1e-10 { (0.0, 0.0, 0.0) } else { (0.0, 90f64.copysign(z), z.abs()) };
    }
    // the sector that has it: both parts of the place along its ends are positive there (the last one is taken where rounding leaves none)
    let parts = |l: [f64; 2], r: [f64; 2]| {
        let d = l[0] * r[1] - l[1] * r[0];
        ((x * r[1] - y * r[0]) / d, (y * l[0] - x * l[1]) / d)
    };
    let own = SECTORS.iter().find(|s| {
        let (l, r) = parts(s.2, s.3);
        l >= -1e-12 && r >= -1e-12
    });
    let (left, right, l, r) = *own.unwrap_or(&SECTORS[4]);
    let (l, r) = parts(l, r);
    let flat = l + r;
    // map_linear_to_az
    let left = relative(right, left);
    let middle = (left + right) / 2.0;
    let way = r / flat * std::f64::consts::FRAC_PI_2;
    let right_gain = way.sin() / (way.cos() + way.sin());
    let off = (2.0 * (right_gain - 0.5) * (right - middle).to_radians().tan()).atan().to_degrees();
    let azimuth = relative(-180.0, middle + off);
    let e = (z / flat).atan().to_degrees();
    if e.abs() > CORNER {
        let e = (LEVEL + (90.0 - LEVEL) * (e.abs() - CORNER) / (90.0 - CORNER)).copysign(e);
        (azimuth, e, z.abs())
    } else {
        (azimuth, e * LEVEL / CORNER, flat)
    }
}
/// Width, height (degrees) and depth (0 to 1) of what has these sizes along X, Y and Z (0 to 1) and stands in this direction.
pub fn extent(azimuth: f64, elevation: f64, size: [f64; 3]) -> (f64, f64, f64) {
    if size == [0.0; 3] {
        return (0.0, 0.0, 0.0);
    }
    let axes = [direction(azimuth - 90.0, 0.0), direction(azimuth, elevation), direction(azimuth, elevation + 90.0)];
    let [x, y, z] = axes.map(|a| a.iter().zip(size).map(|(a, s)| (a * s) * (a * s)).sum::<f64>().sqrt().min(1.0));
    let across = |s: f64| {
        let (own, deep) = (2.0 * s.asin().to_degrees(), 2.0 * (1.0 - 2.0 * y).acos().to_degrees());
        own + s * (deep - own).max(0.0)
    };
    let (w, h) = (across(x), across(z));
    let deep = |a: f64| (1.0 - (a / 2.0).to_radians().cos()) / 2.0;
    (w, h, (y - deep(w).max(deep(h))).max(0.0))
}
