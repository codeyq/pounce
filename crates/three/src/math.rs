//! Places, turns and cameras, in f64.

pub type V = [f64; 3];

pub fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn mul(a: V, k: f64) -> V {
    a.map(|x| x * k)
}
pub fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn len(a: V) -> f64 {
    dot(a, a).sqrt()
}
/// Of length 1; what has no direction stays nothing.
pub fn unit(a: V) -> V {
    let l = len(a);
    if l > 1e-300 && l.is_finite() { mul(a, 1.0 / l) } else { [0.0; 3] }
}

/// Three rows: a linear part and a way.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct M34(pub [[f64; 4]; 3]);
impl M34 {
    pub const ID: M34 = M34([[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]]);
    pub fn moved(v: V) -> M34 {
        M34([[1., 0., 0., v[0]], [0., 1., 0., v[1]], [0., 0., 1., v[2]]])
    }
    pub fn scaled(v: V) -> M34 {
        M34([[v[0], 0., 0., 0.], [0., v[1], 0., 0.], [0., 0., v[2], 0.]])
    }
    pub fn about_x(a: f64) -> M34 {
        let (s, c) = a.sin_cos();
        M34([[1., 0., 0., 0.], [0., c, -s, 0.], [0., s, c, 0.]])
    }
    pub fn about_y(a: f64) -> M34 {
        let (s, c) = a.sin_cos();
        M34([[c, 0., s, 0.], [0., 1., 0., 0.], [-s, 0., c, 0.]])
    }
    pub fn about_z(a: f64) -> M34 {
        let (s, c) = a.sin_cos();
        M34([[c, -s, 0., 0.], [s, c, 0., 0.], [0., 0., 1., 0.]])
    }
    /// A thing that is turned, degrees: first about z (clockwise as it is seen), then about x (its top goes away: it faces up), then about y (its right side goes
    /// away: it faces to the right), as the transform of a clip is.
    pub fn faced(deg: V) -> M34 {
        M34::turned([-deg[0], -deg[1], deg[2]])
    }
    /// A camera that is turned: first about z (clockwise), then about x (it looks up), then about y (it looks to the right).
    pub fn turned(deg: V) -> M34 {
        let r = deg.map(f64::to_radians);
        M34::about_y(r[1]).mul(&M34::about_x(r[0])).mul(&M34::about_z(r[2]))
    }
    /// Of a quaternion x, y, z, w.
    pub fn of_quat(q: [f64; 4]) -> M34 {
        let n = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
        if !(n > 1e-12 && n.is_finite()) {
            return M34::ID;
        }
        let [x, y, z, w] = q.map(|v| v / n);
        M34([
            [1. - 2. * (y * y + z * z), 2. * (x * y - z * w), 2. * (x * z + y * w), 0.],
            [2. * (x * y + z * w), 1. - 2. * (x * x + z * z), 2. * (y * z - x * w), 0.],
            [2. * (x * z - y * w), 2. * (y * z + x * w), 1. - 2. * (x * x + y * y), 0.],
        ])
    }
    /// First `o`, then this.
    pub fn mul(&self, o: &M34) -> M34 {
        let (a, b) = (&self.0, &o.0);
        M34(std::array::from_fn(|i| {
            std::array::from_fn(|j| a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j] + if j == 3 { a[i][3] } else { 0.0 })
        }))
    }
    pub fn point(&self, p: V) -> V {
        std::array::from_fn(|i| dot([self.0[i][0], self.0[i][1], self.0[i][2]], p) + self.0[i][3])
    }
    pub fn dir(&self, p: V) -> V {
        std::array::from_fn(|i| dot([self.0[i][0], self.0[i][1], self.0[i][2]], p))
    }
    pub fn col(&self, j: usize) -> V {
        [self.0[0][j], self.0[1][j], self.0[2][j]]
    }
    pub fn det(&self) -> f64 {
        dot(self.col(0), cross(self.col(1), self.col(2)))
    }
    /// None: it makes nothing of a side of a thing.
    pub fn inverse(&self) -> Option<M34> {
        let (a, b, c) = (self.col(0), self.col(1), self.col(2));
        let d = self.det();
        let size = len(a) * len(b) * len(c);
        if !(d.is_finite() && d.abs() > 1e-12 * size && d.abs() > 1e-300) {
            return None;
        }
        let rows = [mul(cross(b, c), 1.0 / d), mul(cross(c, a), 1.0 / d), mul(cross(a, b), 1.0 / d)];
        let t = self.col(3);
        Some(M34(std::array::from_fn(|i| [rows[i][0], rows[i][1], rows[i][2], -dot(rows[i], t)])))
    }
    pub fn finite(&self) -> bool {
        self.0.iter().flatten().all(|v| v.is_finite() && v.abs() < 1e12)
    }
    pub fn rows(&self) -> [[f32; 4]; 3] {
        self.0.map(|r| r.map(|v| v as f32))
    }
    /// Columns of four, as files write them.
    pub fn of_columns(m: &[f64; 16]) -> M34 {
        M34(std::array::from_fn(|i| std::array::from_fn(|j| m[j * 4 + i])))
    }
}
/// What turns the axes so that z looks along `way` and y is as far down as it can be.
pub fn looking(way: V) -> M34 {
    let z = unit(way);
    if len(z) < 0.5 {
        return M34::ID;
    }
    let down = [0.0, 1.0, 0.0];
    let mut x = cross(down, z);
    if len(x) < 1e-9 {
        // straight up or down: right stays right
        x = [1.0, 0.0, 0.0];
    }
    let x = unit(x);
    let y = cross(z, x);
    M34([[x[0], y[0], z[0], 0.0], [x[1], y[1], z[1], 0.0], [x[2], y[2], z[2], 0.0]])
}

/// Distance at which a camera sees 1080 px as high as the frame.
pub fn home(fov: f64) -> f64 {
    540.0 / (fov.clamp(0.1, 179.0).to_radians() * 0.5).tan()
}
/// Where pictures are seen from.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Camera {
    /// Its axes and place: x right, y down, z into the picture.
    pub place: M34,
    /// Angle of the height of the frame, degrees.
    pub fov: f64,
    /// Height of the frame without perspective, px; None: with it.
    pub flat: Option<f64>,
    /// The frame is moved by so much of its height.
    pub shift: [f64; 2],
    /// Distance that is sharp, along the axis.
    pub focus: f64,
    /// Diameter of the lens; 0: everything is sharp.
    pub lens: f64,
    pub near: f64,
    pub far: f64,
}
impl Default for Camera {
    fn default() -> Camera {
        let d = home(40.0);
        Camera { place: M34::moved([0.0, 0.0, -d]), fov: 40.0, flat: None, shift: [0.0; 2], focus: d, lens: 0.0, near: 1.0, far: 1e9 }
    }
}
impl Camera {
    /// Half a height of the frame at distance 1 (with perspective), or at every distance.
    pub fn half(&self) -> f64 {
        match self.flat {
            Some(h) => h * 0.5,
            None => (self.fov.clamp(0.1, 179.0).to_radians() * 0.5).tan(),
        }
    }
    /// Where a place is seen, in frames of height 1 from the middle, and how far away. None: behind it.
    pub fn seen(&self, p: V) -> Option<([f64; 2], f64)> {
        let q = self.place.inverse()?.point(p);
        let k = 0.5 / self.half();
        let s = self.shift;
        match self.flat {
            Some(_) => Some(([q[0] * k + s[0], q[1] * k + s[1]], q[2])),
            None => (q[2] > 1e-9).then(|| ([q[0] / q[2] * k + s[0], q[1] / q[2] * k + s[1]], q[2])),
        }
    }
    /// Pixels of a picture.
    pub fn pixel(&self, p: V, size: [f64; 2]) -> Option<[f64; 2]> {
        let (at, _) = self.seen(p)?;
        Some([size[0] * 0.5 + at[0] * size[1], size[1] * 0.5 + at[1] * size[1]])
    }
    /// Diameter of the disc that a point at distance `z` becomes, in frames of height 1 (thin lens).
    pub fn disc(&self, z: f64) -> f64 {
        let k = 0.5 / self.half();
        match self.flat {
            Some(_) => self.lens * (z - self.focus).abs() / self.focus.max(1e-9) * k,
            None => self.lens * (z - self.focus).abs() / (z * self.focus.max(1e-9)) * k,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn turns_go_as_they_are_said() {
        let near = |a: V, b: V| (0..3).for_each(|i| assert!((a[i] - b[i]).abs() < 1e-12, "{a:?} {b:?}"));
        // clockwise as it is seen: right becomes down
        near(M34::turned([0., 0., 90.]).point([1., 0., 0.]), [0., 1., 0.]);
        // a camera that is turned by x looks up, by y to the right
        near(M34::turned([90., 0., 0.]).point([0., 0., 1.]), [0., -1., 0.]);
        near(M34::turned([0., 90., 0.]).point([0., 0., 1.]), [1., 0., 0.]);
        // of a thing the top, and the right side, go away
        near(M34::faced([90., 0., 0.]).point([0., -1., 0.]), [0., 0., 1.]);
        near(M34::faced([0., 90., 0.]).point([1., 0., 0.]), [0., 0., 1.]);
        let m = M34::moved([3., 4., 5.]).mul(&M34::turned([10., 20., 30.])).mul(&M34::scaled([2., 3., 4.]));
        near(m.inverse().unwrap().point(m.point([7., 8., 9.])), [7., 8., 9.]);
        assert!(M34::scaled([1., 0., 1.]).inverse().is_none());
        near(looking([1., 0., 0.]).dir([0., 0., 1.]), [1., 0., 0.]);
        near(looking([1., 0., 0.]).dir([0., 1., 0.]), [0., 1., 0.]);
        let q = [0.0, (0.5f64).sin(), 0.0, (0.5f64).cos()];
        near(M34::of_quat(q).point([1., 2., 3.]), M34::about_y(1.0).point([1., 2., 3.]));
    }
    #[test]
    fn a_camera_at_home_sees_the_frame_as_it_is() {
        for fov in [10.0, 40.0, 90.0] {
            let c = Camera { fov, place: M34::moved([0., 0., -home(fov)]), ..Default::default() };
            let p = c.pixel([100.0, -50.0, 0.0], [1920.0, 1080.0]).unwrap();
            assert!((p[0] - 1060.0).abs() < 1e-9 && (p[1] - 490.0).abs() < 1e-9, "{p:?}");
            assert!(c.seen([0.0, 0.0, -2.0 * home(fov)]).is_none());
        }
    }
}
