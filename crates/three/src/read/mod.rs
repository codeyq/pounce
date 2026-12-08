//! Files of things in space, of strangers: OBJ, PLY, glTF, FBX, USD, Alembic. All of them are read here, in safe Rust and within limits, rather than by libraries of
//! the system in the same process: a damaged file is an error in words, whatever is in it, and the same file is the same thing on every Mac.
//!
//! What is too large is refused before memory is asked for: lengths are compared with what is left of the file, elements are counted against `Limits`.
pub mod abc;
pub mod bytes;
pub mod curve;
pub mod dual;
pub mod fbx;
pub mod gltf;
pub mod mtlx;
pub mod net;
pub mod obj;
pub mod ply;
pub mod usd;
pub mod usdc;
pub mod write;

use crate::math::{M34, V, add, cross, dot, len, mul, sub, unit};
use crate::mesh::{Of, Soup, WHITE};
use pn_base::*;
use std::path::{Path, PathBuf};

/// The largest file, and files that it names, together.
pub const BYTES: u64 = 1 << 30;
/// Corners of triangles (three each), places, parts, samples of numbers over time in one file.
pub const CORNERS: usize = 6_000_000;
pub const PLACES: usize = 6_000_000;
pub const PARTS: usize = 20_000;
pub const SAMPLES: usize = 24_000_000;
pub const DEEPEST: usize = 256;

/// A number (or several) over time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    /// Seconds, rising.
    pub times: Vec<f64>,
    /// `wide` for each time; three times as many where `how` is `Cubic` (tangent in, value, tangent out).
    pub values: Vec<f64>,
    pub wide: usize,
    pub how: How,
    /// Instead of samples.
    pub curves: Option<std::sync::Arc<curve::Curves>>,
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum How {
    Step,
    #[default]
    Linear,
    /// Hermite, tangents per second.
    Cubic,
}
impl Track {
    pub fn new(times: Vec<f64>, values: Vec<f64>, wide: usize, how: How) -> Option<Track> {
        let k = if how == How::Cubic { 3 } else { 1 };
        let rising = times.windows(2).all(|w| w[0] <= w[1]) && times.iter().chain(&values).all(|v| v.is_finite());
        (wide > 0 && !times.is_empty() && values.len() == times.len() * wide * k && rising).then_some(Track { times, values, wide, how, curves: None })
    }
    pub fn end(&self) -> f64 {
        self.times.last().copied().unwrap_or(0.0)
    }
    /// Which two samples a moment lies between, and how far.
    pub fn around(times: &[f64], t: f64) -> (usize, usize, f64) {
        let n = times.len();
        let i = times.partition_point(|x| *x <= t);
        if i == 0 {
            return (0, 0, 0.0);
        }
        if i >= n {
            return (n - 1, n - 1, 0.0);
        }
        let w = times[i] - times[i - 1];
        (i - 1, i, if w > 0.0 { (t - times[i - 1]) / w } else { 0.0 })
    }
    pub fn at(&self, t: f64, turns: bool) -> Vec<f64> {
        if let Some(c) = &self.curves {
            return c.at(t);
        }
        let (a, b, f) = Track::around(&self.times, t);
        let w = self.wide;
        let get = |i: usize, k: usize| -> Vec<f64> {
            let at = if self.how == How::Cubic { i * w * 3 + k * w } else { i * w };
            self.values[at..at + w].to_vec()
        };
        let (p, q) = (get(a, 1), get(b, 1));
        if a == b {
            return p;
        }
        match self.how {
            How::Step => p,
            How::Cubic => {
                let d = self.times[b] - self.times[a];
                let (m0, m1) = (get(a, 2), get(b, 0));
                let (f2, f3) = (f * f, f * f * f);
                let v: Vec<f64> = (0..w).map(|i| (2. * f3 - 3. * f2 + 1.) * p[i] + (f3 - 2. * f2 + f) * d * m0[i] + (3. * f2 - 2. * f3) * q[i] + (f3 - f2) * d * m1[i]).collect();
                v
            }
            How::Linear if turns && w == 4 => slerp([p[0], p[1], p[2], p[3]], [q[0], q[1], q[2], q[3]], f).to_vec(),
            How::Linear => (0..w).map(|i| p[i] + (q[i] - p[i]) * f).collect(),
        }
    }
}
pub fn slerp(a: [f64; 4], mut b: [f64; 4], f: f64) -> [f64; 4] {
    let mut d: f64 = (0..4).map(|i| a[i] * b[i]).sum();
    if d < 0.0 {
        b = b.map(|v| -v);
        d = -d
    }
    let (x, y) = if d > 0.9995 {
        (1.0 - f, f)
    } else {
        let t = d.clamp(-1.0, 1.0).acos();
        let s = t.sin();
        (((1.0 - f) * t).sin() / s, (f * t).sin() / s)
    };
    std::array::from_fn(|i| a[i] * x + b[i] * y)
}
/// Steps of a transform, the last one first (as they are multiplied).
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Matrix(M34),
    /// Sixteen numbers by columns.
    Matrices(Track),
    Move(V),
    Moves(Track),
    Scale(V),
    Scales(Track),
    Quat([f64; 4]),
    Quats(Track),
    /// Degrees about x, y, z; the axes in the order in which they are turned about, first first.
    Turn(V, [u8; 3]),
    Turns(Track, [u8; 3]),
    /// The inverse of one of the others, as it stands.
    Back(Box<Step>),
}
fn v3(v: &[f64]) -> V {
    [v.first().copied().unwrap_or(0.0), v.get(1).copied().unwrap_or(0.0), v.get(2).copied().unwrap_or(0.0)]
}
/// Degrees about the axes, one after the other.
pub fn euler(d: V, order: [u8; 3]) -> M34 {
    order.iter().fold(M34::ID, |m, a| {
        let r = d[*a as usize % 3].to_radians();
        match a {
            0 => M34::about_x(r),
            1 => M34::about_y(r),
            _ => M34::about_z(r),
        }
        .mul(&m)
    })
}
impl Step {
    pub fn at(&self, t: f64) -> M34 {
        match self {
            Step::Matrix(m) => *m,
            Step::Matrices(x) => {
                let v = x.at(t, false);
                M34::of_columns(&std::array::from_fn(|i| v.get(i).copied().unwrap_or(0.0)))
            }
            Step::Move(v) => M34::moved(*v),
            Step::Moves(x) => M34::moved(v3(&x.at(t, false))),
            Step::Scale(v) => M34::scaled(*v),
            Step::Scales(x) => M34::scaled(v3(&x.at(t, false))),
            Step::Quat(q) => M34::of_quat(*q),
            Step::Quats(x) => {
                let v = x.at(t, true);
                M34::of_quat(std::array::from_fn(|i| v.get(i).copied().unwrap_or(0.0)))
            }
            Step::Turn(v, o) => euler(*v, *o),
            Step::Turns(x, o) => euler(v3(&x.at(t, false)), *o),
            Step::Back(s) => s.at(t).inverse().unwrap_or(M34::ID),
        }
    }
    /// Of a step that has three numbers.
    fn vector(&self, t: f64) -> V {
        match self {
            Step::Move(v) | Step::Scale(v) | Step::Turn(v, _) => *v,
            Step::Moves(x) | Step::Scales(x) | Step::Turns(x, _) => v3(&x.at(t, false)),
            _ => [1.0; 3],
        }
    }
    fn goes_on(&self) -> bool {
        match self {
            Step::Moves(t) | Step::Scales(t) | Step::Turns(t, _) => t.curves.as_ref().is_some_and(|c| c.goes_on()),
            Step::Back(s) => s.goes_on(),
            _ => false,
        }
    }
    fn end(&self) -> f64 {
        match self {
            Step::Matrices(t) | Step::Moves(t) | Step::Scales(t) | Step::Quats(t) | Step::Turns(t, _) => t.end(),
            Step::Back(s) => s.end(),
            _ => 0.0,
        }
    }
    fn moves(&self) -> bool {
        match self {
            Step::Matrices(_) | Step::Moves(_) | Step::Scales(_) | Step::Quats(_) | Step::Turns(..) => true,
            Step::Back(s) => s.moves(),
            _ => false,
        }
    }
}
/// A part of a file: where it is in the part that it hangs on, and what it is.
#[derive(Clone, Debug, Default)]
pub struct Part {
    pub name: String,
    pub parent: Option<usize>,
    pub steps: Vec<Step>,
    /// Not under its parent's transform.
    pub alone: bool,
    /// Meshes and their materials.
    pub bodies: Vec<Body>,
    pub camera: Option<Lens>,
    pub light: Option<Lamp>,
    pub hidden: bool,
    /// What it takes of the scales above it, where that is not all of them.
    pub scales: Option<Box<Scales>>,
    /// Of a light, what a file says beyond `light`.
    pub reach: Option<Box<Reach>>,
}
/// How a light of a file falls off, whether it casts shadows, and the picture of what is around (USD's UsdLux).
#[derive(Clone, Debug, PartialEq)]
pub struct Reach {
    /// Units from it at which it is as strong as its colour says; beyond that it falls with the square of the distance. 0: it does not fall off.
    pub unit: f64,
    pub shadows: bool,
    /// Of what is around: one of `pictures`, latitude and longitude, its top along +y of its part, its middle along +z.
    pub picture: Option<usize>,
    /// The colour of a light of so many kelvin, by which its colour is multiplied (that of 6500 K is white); 0: none.
    pub kelvin: f64,
}
impl Default for Reach {
    fn default() -> Reach {
        Reach { unit: 0.0, shadows: true, picture: None, kelvin: 0.0 }
    }
}
/// A set of variants of a prim of a USD file: what it may be, and what is chosen (None: nothing, the set adds nothing).
#[derive(Clone, Debug, PartialEq)]
pub struct Variants {
    pub prim: String,
    pub set: String,
    pub choices: Vec<String>,
    pub chosen: Option<String>,
}
impl Part {
    fn goes_on(&self) -> bool {
        let on = |t: &Track| t.curves.as_ref().is_some_and(|c| c.goes_on());
        self.steps.iter().any(Step::goes_on) || self.camera.as_ref().and_then(|c| c.fovs.as_ref()).is_some_and(on) || self.bodies.iter().flat_map(|b| &b.blends).filter_map(|b| b.over.as_ref()).any(on)
    }
}
/// The parts of a transform by themselves, of those files in which a scale is not simply handed down.
#[derive(Clone, Debug, PartialEq)]
pub struct Scales {
    pub how: Handed,
    pub turn: Vec<Step>,
    pub scale: Step,
}
/// What becomes of the scale of what a part hangs on (Autodesk's FbxTransform::EInheritType).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Handed {
    /// As matrices are multiplied (RSrs).
    Down,
    /// Along the part's own axes (RrSs).
    Along,
    /// Not at all (Rrs): that of what lies above it is.
    Past,
}
#[derive(Clone, Debug, Default)]
pub struct Body {
    pub mesh: usize,
    /// For the numbers in the mesh; None: the mesh's own names are used.
    pub mats: Vec<Option<usize>>,
    pub skin: Option<usize>,
    /// Which shapes of the mesh it has how much of.
    pub blends: Vec<Blend>,
}
/// A number over time, and the shapes that it leads through: where each of them is whole (rising).
#[derive(Clone, Debug, PartialEq)]
pub struct Blend {
    pub amount: f64,
    pub over: Option<Track>,
    pub shapes: Vec<(f64, usize)>,
}
impl Blend {
    /// Shapes and how much of each there is at a moment.
    pub fn at(&self, t: f64) -> Vec<(usize, f64)> {
        let v = self.over.as_ref().and_then(|x| x.at(t, false).first().copied()).unwrap_or(self.amount);
        let s = &self.shapes;
        if v == 0.0 || !v.is_finite() || s.is_empty() {
            return vec![];
        }
        // the two around it on its side of nothing (which is no shape); beyond them the last two, or the first of the other side
        let none = (0.0, usize::MAX);
        let negative = s.iter().rposition(|x| x.0 < 0.0);
        let (mut a, mut b);
        if v > 0.0 {
            (a, b) = (negative.map_or(none, |i| s[i]), none);
            for x in &s[negative.map_or(0, |i| i + 1)..] {
                (a, b) = (b, *x);
                if x.0 > v {
                    break;
                }
            }
        } else {
            (a, b) = (s.get(negative.map_or(0, |i| i + 1)).copied().unwrap_or(none), none);
            for x in s[..negative.map_or(0, |i| i + 1)].iter().rev() {
                (a, b) = (b, *x);
                if x.0 < v {
                    break;
                }
            }
        }
        let d = b.0 - a.0;
        if d == 0.0 {
            return vec![];
        }
        let k = (v - a.0) / d;
        [(a.1, 1.0 - k), (b.1, k)].into_iter().filter(|x| x.0 != usize::MAX).collect()
    }
}
/// Where places (and normals) of a mesh go when it has all of a shape.
#[derive(Clone, Debug, Default)]
pub struct Shape {
    pub places: Vec<(u32, [f32; 3])>,
    pub normals: Vec<(u32, [f32; 3])>,
}
/// Where a camera looks: along -z of its part with y up, as in all of these files.
#[derive(Clone, Debug, PartialEq)]
pub struct Lens {
    /// Degrees of the height of the picture.
    pub fov: f64,
    pub fovs: Option<Track>,
    /// Height without perspective, units.
    pub flat: Option<f64>,
    pub shift: [f64; 2],
    /// Distance in focus, units; 0: not said.
    pub focus: f64,
    /// Diameter of the lens, units.
    pub lens: f64,
}
impl Default for Lens {
    fn default() -> Lens {
        Lens { fov: 40.0, fovs: None, flat: None, shift: [0.0; 2], focus: 0.0, lens: 0.0 }
    }
}
impl Lens {
    pub fn fov_at(&self, t: f64) -> f64 {
        self.fovs.as_ref().and_then(|x| x.at(t, false).first().copied()).unwrap_or(self.fov)
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Lamp {
    pub kind: LampKind,
    /// Linear, with its strength.
    pub color: V,
    /// Whole cone, degrees, and the share of it that is soft.
    pub cone: f64,
    pub soft: f64,
    /// As wide, units.
    pub size: f64,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LampKind {
    Sun,
    Point,
    Spot,
    Around,
}
/// Triangles that share places.
#[derive(Clone, Debug, Default)]
pub struct Geometry {
    pub places: Vec<[f32; 3]>,
    /// Three for each triangle.
    pub corners: Vec<Corner>,
    /// One for each triangle.
    pub mats: Vec<u32>,
    /// No triangles: every place is a dot, with its colour and how wide it is (units; 0: not said).
    pub dots: bool,
    pub colors: Vec<u32>,
    pub widths: Vec<f32>,
    /// Places at other moments.
    pub moved: Vec<(f64, Vec<[f32; 3]>)>,
    /// How much of which bones a place is of, four each.
    pub weights: Vec<[(u16, f32); 4]>,
    /// How much of that a place takes as dual quaternions (`dual`), one each; none: as matrices.
    pub dq: Vec<f32>,
    /// Where nothing says what is smooth: faces that turn by less than so much (degrees) are.
    pub crease: f64,
    pub shapes: Vec<Shape>,
}
impl Geometry {
    pub fn bytes(&self) -> usize {
        self.places.len() * 12 + self.corners.len() * size_of::<Corner>() + self.mats.len() * 4 + self.moved.iter().map(|m| m.1.len() * 12).sum::<usize>() + self.weights.len() * 32 + self.dq.len() * 4 + self.shapes.iter().map(|s| (s.places.len() + s.normals.len()) * 16).sum::<usize>()
    }
}
#[derive(Copy, Clone, Debug)]
pub struct Corner {
    pub place: u32,
    pub normal: Option<[f32; 3]>,
    pub uv: [f32; 2],
    /// The second set of texture places.
    pub uv2: [f32; 2],
    pub color: u32,
}
impl Corner {
    pub fn new(place: u32, normal: Option<[f32; 3]>, uv: [f32; 2], color: u32) -> Corner {
        Corner { place, normal, uv, uv2: [0.0; 2], color }
    }
}
#[derive(Clone, Debug, Default)]
pub struct Skin {
    /// Parts and what brings a place of the mesh to them.
    pub bones: Vec<(usize, M34)>,
    /// The mesh is placed by its bones alone (glTF), or lies where its part was when it was bound.
    pub bind: Option<M34>,
    /// Where in its part what no bone holds lies; None: where it is.
    pub rest: Option<M34>,
}
/// What a surface is made of.
#[derive(Clone, Debug, PartialEq)]
pub struct Surface {
    pub name: String,
    /// Linear, with coverage.
    pub color: [f64; 4],
    pub rough: f64,
    pub metal: f64,
    pub ior: f64,
    pub glow: V,
    pub unlit: bool,
    pub bump: f64,
    pub normals: f64,
    /// Pictures: colour, roughness, metal, height, normals, glow, coverage.
    pub pictures: [Option<Tex>; 7],
    /// What is covered less is not there at all.
    pub cut: Option<f64>,
    /// It is not seen from behind.
    pub one_side: bool,
}
pub const COLOR: usize = 0;
pub const ROUGH: usize = 1;
pub const METAL: usize = 2;
pub const HEIGHT: usize = 3;
pub const NORMAL: usize = 4;
pub const GLOW: usize = 5;
pub const COVER: usize = 6;
impl Default for Surface {
    fn default() -> Surface {
        Surface { name: String::new(), color: [0.8, 0.8, 0.8, 1.0], rough: 0.5, metal: 0.0, ior: 1.5, glow: [0.0; 3], unlit: false, bump: 0.0, normals: 1.0, pictures: [const { None }; 7], cut: None, one_side: false }
    }
}
/// A picture on a surface: which, which channel of it (0: all; 1 to 4), how it lies there.
#[derive(Clone, Debug, PartialEq)]
pub struct Tex {
    pub picture: usize,
    pub channel: u8,
    /// Rows for u and v.
    pub map: [[f64; 3]; 2],
    /// Across and down: 0 repeat, 1 mirror, 2 clamp.
    pub wrap: [u8; 2],
    /// It lies by the second set of texture places.
    pub second: bool,
}
impl Tex {
    pub fn of(picture: usize) -> Tex {
        Tex { picture, channel: 0, map: [[1., 0., 0.], [0., 1., 0.]], wrap: [0; 2], second: false }
    }
}
#[derive(Clone, Debug)]
pub enum Source {
    File(PathBuf),
    /// Its bytes; what kind they are is in them.
    Bytes(std::sync::Arc<Vec<u8>>),
    /// What a network of nodes makes of other pictures of the file and of places on the surface: numbers as they are, colours as light.
    Made(std::sync::Arc<net::Net>),
}
#[derive(Clone, Debug, Default)]
pub struct Asset {
    pub parts: Vec<Part>,
    pub meshes: Vec<Geometry>,
    pub surfaces: Vec<Surface>,
    pub pictures: Vec<Source>,
    pub skins: Vec<Skin>,
    /// Into space of the picture: which way is up.
    pub turn: M34,
    /// Metres of a unit; 0: not said.
    pub metres: f64,
    /// Seconds.
    pub length: f64,
    /// Until when the file says that it goes, seconds; 0: not said.
    pub until: f64,
    /// Its first moment, where it is not 0 (the first frame of a file of Maya, a film's 1001): what is first in it is first in the picture.
    pub begin: f64,
    /// What was left out.
    pub notes: Vec<String>,
    /// Other files that it was read of, without its pictures.
    pub beside: Vec<PathBuf>,
    /// Sets of variants that it has, in the order of its prims.
    pub variants: Vec<Variants>,
}
impl Default for M34 {
    fn default() -> M34 {
        M34::ID
    }
}
/// y up and z towards whoever looks: half a turn about x.
pub const Y_UP: M34 = M34([[1., 0., 0., 0.], [0., -1., 0., 0.], [0., 0., -1., 0.]]);
/// z up, y away.
pub const Z_UP: M34 = M34([[1., 0., 0., 0.], [0., 0., -1., 0.], [0., 1., 0., 0.]]);

/// Endings of files that are read.
pub const ENDINGS: &[&str] = &["obj", "ply", "gltf", "glb", "fbx", "usd", "usda", "usdc", "usdz", "abc"];
pub fn reads(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| ENDINGS.contains(&e.to_ascii_lowercase().as_str()))
}
/// What is in a file.
pub fn load(path: &Path) -> Result<Asset> {
    load_chosen(path, &[])
}
/// The same with variants that are chosen (of USD files; others have none).
pub fn load_chosen(path: &Path, pick: &[usd::Choice]) -> Result<Asset> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    ensure!(ENDINGS.contains(&ext.as_str()), "'{}' is not a file of things in space ({})", path.display(), ENDINGS.join(", "));
    let len = std::fs::metadata(path).with_context(|| format!("{}", path.display()))?.len();
    ensure!(len <= BYTES, "{} is larger than {} MB", path.display(), BYTES >> 20);
    let b = pn_base::bounded::read(path, BYTES).with_context(|| format!("{}", path.display()))?;
    let dir = path.parent().unwrap_or(Path::new("."));
    parse_chosen(&b, &ext, Some(dir), pick).with_context(|| format!("{}", path.display()))
}
/// The same of bytes. `dir`: where files that it names lie; None: they are not looked for.
pub fn parse(b: &[u8], ext: &str, dir: Option<&Path>) -> Result<Asset> {
    parse_chosen(b, ext, dir, &[])
}
pub fn parse_chosen(b: &[u8], ext: &str, dir: Option<&Path>, pick: &[usd::Choice]) -> Result<Asset> {
    let usd = matches!(ext, "usd" | "usda" | "usdc" | "usdz");
    let mut a = match ext {
        "obj" => obj::read(b, dir),
        "ply" => ply::read(b),
        "gltf" | "glb" => gltf::read(b, dir),
        "fbx" => fbx::read(b, dir),
        _ if usd => usd::read_chosen(b, dir, pick),
        "abc" => abc::read(b),
        _ => bail!("'{ext}' is not a file of things in space"),
    }?;
    if !usd && !pick.is_empty() {
        a.note("variants are of USD files: what is chosen is not used")
    }
    a.finish();
    Ok(a)
}
/// A file that another one names, beside it or below it, never anywhere else.
pub fn beside(dir: Option<&Path>, name: &str) -> Option<PathBuf> {
    let name = name.replace('\\', "/");
    let last = || name.rsplit('/').next().unwrap_or("").to_string();
    let sound = |n: &str| !n.is_empty() && !n.starts_with('/') && n.split('/').all(|p| p != ".." && !p.contains('\0'));
    let dir = dir?;
    let tries = [name.clone(), last()];
    for n in tries.iter().filter(|n| sound(n)) {
        let p = dir.join(n);
        // (a link does not lead out of the folder either)
        if let (Ok(real), Ok(home)) = (p.canonicalize(), dir.canonicalize())
            && real.starts_with(&home)
            && real.is_file()
        {
            return Some(real);
        }
    }
    None
}
impl Asset {
    /// Files beside it that it cannot be drawn without.
    pub fn files(&self) -> Vec<PathBuf> {
        let pictures = self.pictures.iter().filter_map(|s| if let Source::File(p) = s { Some(p.clone()) } else { None });
        let mut v: Vec<PathBuf> = self.beside.iter().cloned().chain(pictures).collect();
        v.sort();
        v.dedup();
        v
    }
    pub fn note(&mut self, s: impl Into<String>) {
        let s = s.into();
        if self.notes.len() < 16 && !self.notes.contains(&s) {
            self.notes.push(s)
        }
    }
    /// Says how long it is, and takes out what nobody can draw.
    fn finish(&mut self) {
        let mut end: f64 = 0.0;
        for p in &self.parts {
            end = p.steps.iter().map(Step::end).fold(end, f64::max);
            let more = p.camera.as_ref().and_then(|c| c.fovs.as_ref()).into_iter().chain(p.bodies.iter().flat_map(|b| &b.blends).filter_map(|b| b.over.as_ref()));
            end = more.map(Track::end).fold(end, f64::max)
        }
        // what goes on beyond its keys goes on for as long as the file does
        if self.parts.iter().any(Part::goes_on) {
            end = end.max(self.until)
        }
        for m in &self.meshes {
            end = m.moved.last().map_or(end, |x| end.max(x.0))
        }
        self.length = end.clamp(0.0, 1e6);
        let n = self.parts.len();
        for p in &mut self.parts {
            p.parent = p.parent.filter(|i| *i < n)
        }
    }
    pub fn moves(&self) -> bool {
        let of = |p: &Part| p.steps.iter().any(Step::moves) || p.camera.as_ref().is_some_and(|c| c.fovs.is_some()) || p.bodies.iter().any(|b| b.blends.iter().any(|x| x.over.is_some()));
        self.parts.iter().any(of) || self.meshes.iter().any(|m| m.moved.len() > 1)
    }
    /// Where every part is, in the units and axes of the file.
    pub fn places(&self, t: f64) -> Vec<M34> {
        let n = self.parts.len();
        let local: Vec<M34> = self.parts.iter().map(|p| p.steps.iter().fold(M34::ID, |m, s| m.mul(&s.at(t)))).collect();
        let mut out: Vec<Option<M34>> = vec![None; n];
        // where scales are not simply handed down: without the part's own, and what is handed down
        let mut bare: Vec<(M34, V)> = if self.parts.iter().any(|p| p.scales.is_some()) { vec![(M34::ID, [1.0; 3]); n] } else { vec![] };
        // whose scale it takes
        let mut from: Vec<Option<usize>> = vec![None; bare.len()];
        for i in 0..n {
            // up to what is known, and down again; a circle ends somewhere
            let mut way = vec![];
            let mut at = Some(i);
            while let Some(k) = at {
                if out[k].is_some() || way.len() > DEEPEST || way.contains(&k) {
                    break;
                }
                way.push(k);
                at = self.parts[k].parent
            }
            for k in way.into_iter().rev() {
                let part = &self.parts[k];
                let parent = part.parent.filter(|p| !part.alone && out[*p].is_some());
                let up = parent.and_then(|p| out[p]).unwrap_or(M34::ID);
                let mut m = up.mul(&local[k]);
                if !bare.is_empty() {
                    let (turn, own) = match &part.scales {
                        Some(s) => (s.turn.iter().fold(M34::ID, |m, s| m.mul(&s.at(t))), s.scale.vector(t)),
                        None => (M34(std::array::from_fn(|i| [local[k].0[i][0], local[k].0[i][1], local[k].0[i][2], 0.0])), [1.0; 3]),
                    };
                    let at = local[k].col(3);
                    let how = part.scales.as_ref().map_or(Handed::Down, |s| s.how);
                    bare[k] = match (how, parent) {
                        (Handed::Down, _) | (_, None) => (up.mul(&M34::moved(at)).mul(&turn), own),
                        (_, Some(p)) => {
                            let by = |a: V, b: V| -> V { std::array::from_fn(|i| a[i] * b[i]) };
                            // (that of the part above, or of the one that that takes its own from)
                            from[k] = if how == Handed::Along { Some(p) } else { from[p] };
                            let above = from[k].map_or([1.0; 3], |q| bare[q].1);
                            let place = bare[p].0.mul(&M34::moved(by(at, bare[p].1))).mul(&turn);
                            m = place.mul(&M34::scaled(by(own, above)));
                            (place, by(own, above))
                        }
                    }
                }
                out[k] = Some(if m.finite() { m } else { M34::ID })
            }
        }
        out.into_iter().map(|m| m.unwrap_or(M34::ID)).collect()
    }
    /// Parts that can be seen, with what they hang on.
    pub fn shown(&self) -> Vec<bool> {
        (0..self.parts.len())
            .map(|i| {
                let (mut at, mut n) = (Some(i), 0);
                while let Some(k) = at {
                    if self.parts[k].hidden {
                        return false;
                    }
                    n += 1;
                    if n > DEEPEST {
                        break;
                    }
                    at = self.parts[k].parent
                }
                true
            })
            .collect()
    }
    /// Triangles of a mesh at a moment: of its part, or of space where bones move it (then with their places). `dots`: how wide a dot is, units.
    pub fn soup(&self, b: &Body, part: usize, t: f64, places: &[M34], dots: f64) -> Soup {
        let mut s = Soup::default();
        let Some(g) = self.meshes.get(b.mesh) else { return s };
        let own: std::borrow::Cow<[[f32; 3]]> = if g.moved.is_empty() {
            std::borrow::Cow::Borrowed(&g.places)
        } else {
            let times: Vec<f64> = g.moved.iter().map(|m| m.0).collect();
            let (i, j, f) = Track::around(&times, t);
            let (a, c) = (&g.moved[i].1, &g.moved[j].1);
            if i == j || a.len() != c.len() {
                std::borrow::Cow::Borrowed(&a[..])
            } else {
                std::borrow::Cow::Owned(a.iter().zip(c).map(|(p, q)| std::array::from_fn(|k| p[k] + (q[k] - p[k]) * f as f32)).collect())
            }
        };
        let mut at: Vec<V> = own.iter().map(|p| p.map(f64::from)).collect();
        // shapes that are blended
        let mut bent: Vec<V> = vec![];
        for (i, k) in b.blends.iter().flat_map(|b| b.at(t)).filter(|x| x.1 != 0.0) {
            let Some(s) = g.shapes.get(i) else { continue };
            for (p, d) in &s.places {
                if let Some(q) = at.get_mut(*p as usize) {
                    *q = add(*q, mul(d.map(f64::from), k))
                }
            }
            if !s.normals.is_empty() && bent.is_empty() {
                bent = vec![[0.0; 3]; at.len()]
            }
            for (p, d) in &s.normals {
                if let Some(q) = bent.get_mut(*p as usize) {
                    *q = add(*q, mul(d.map(f64::from), k))
                }
            }
        }
        // bones
        let mut turned: Option<Vec<M34>> = None;
        if let Some(k) = b.skin.and_then(|k| self.skins.get(k)).filter(|_| g.weights.len() == at.len()) {
            let home = match &k.bind {
                // (placed by its part as well: its bones are brought into it)
                Some(m) => places.get(part).and_then(M34::inverse).map(|i| (i, *m)),
                None => Some((M34::ID, M34::ID)),
            };
            if let Some((back, bind)) = home {
                let bones: Vec<M34> = k.bones.iter().map(|(p, inv)| back.mul(&places.get(*p).copied().unwrap_or(M34::ID)).mul(inv).mul(&bind)).collect();
                let mut all = Vec::with_capacity(at.len());
                let rest = match (&k.rest, &k.bind) {
                    (Some(m), None) => places.get(part).copied().unwrap_or(M34::ID).mul(m),
                    _ => M34::ID,
                };
                let apart: Vec<dual::Apart> = if g.dq.is_empty() { vec![] } else { bones.iter().map(dual::apart).collect() };
                for (n, (p, w)) in at.iter_mut().zip(&g.weights).enumerate() {
                    let sum: f64 = w.iter().map(|x| x.1.max(0.0) as f64).sum();
                    if !(sum > 1e-9) {
                        *p = rest.point(*p);
                        all.push(rest);
                        continue;
                    }
                    let mut m = M34([[0.0; 4]; 3]);
                    for (i, k) in w {
                        if let Some(x) = bones.get(*i as usize).filter(|_| *k > 0.0) {
                            for r in 0..3 {
                                for c in 0..4 {
                                    m.0[r][c] += x.0[r][c] * *k as f64 / sum
                                }
                            }
                        }
                    }
                    let share = g.dq.get(n).map_or(0.0, |v| (*v as f64).clamp(0.0, 1.0));
                    if share > 0.0
                        && let Some(d) = dual::blend(&apart, w, sum)
                    {
                        m = dual::mixed(&m, &d, share)
                    }
                    *p = m.point(*p);
                    all.push(m)
                }
                turned = Some(all)
            }
        }
        if g.dots {
            for (i, p) in at.iter().enumerate() {
                let w = g.widths.get(i).or(g.widths.first()).copied().filter(|w| *w > 0.0).map_or(dots, f64::from);
                s.ball(*p, w * 0.5, g.colors.get(i).copied().unwrap_or(WHITE))
            }
            return s;
        }
        let n = g.corners.len() / 3;
        let place = |c: &Corner| at.get(c.place as usize).copied();
        // normals where the file has none
        let lacks = !g.moved.is_empty() || g.corners.iter().any(|c| c.normal.is_none());
        let mut made = vec![];
        if lacks && (g.moved.len() > 1 || g.corners.iter().all(|c| c.normal.is_none())) {
            made = g.corners.chunks_exact(3).map(|c| ([place(&c[0]).unwrap_or([0.0; 3]), place(&c[1]).unwrap_or([0.0; 3]), place(&c[2]).unwrap_or([0.0; 3])], [[0.0; 3]; 3])).collect::<Vec<_>>();
            crate::mesh::smooth(&mut made, g.crease)
        }
        for i in 0..n {
            let c = &g.corners[i * 3..i * 3 + 3];
            let (Some(a), Some(b2), Some(c2)) = (place(&c[0]), place(&c[1]), place(&c[2])) else { continue };
            let p = [a, b2, c2];
            let normals = if !made.is_empty() {
                Some(made[i].1)
            } else if c.iter().all(|x| x.normal.is_some()) {
                let mut v: [V; 3] = std::array::from_fn(|k| c[k].normal.unwrap_or_default().map(f64::from));
                if !bent.is_empty() {
                    v = std::array::from_fn(|k| add(v[k], bent.get(c[k].place as usize).copied().unwrap_or_default()))
                }
                if let Some(m) = &turned {
                    v = std::array::from_fn(|k| unit(m.get(c[k].place as usize).map_or(v[k], |m| m.dir(v[k]))))
                }
                Some(v.map(unit))
            } else {
                None
            };
            let all = [0, 1, 2].map(|k| Of { uv: c[k].uv.map(f64::from), uv2: c[k].uv2.map(f64::from), color: c[k].color });
            s.push_all(p, normals, all, g.mats.get(i).copied().unwrap_or(0).min(4095), 0);
        }
        s
    }
    /// The box of everything that is seen at a moment, in space of the picture for a unit of one px.
    pub fn bounds(&self, t: f64) -> Option<[V; 2]> {
        let (places, shown) = (self.places(t), self.shown());
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for (i, p) in self.parts.iter().enumerate().filter(|x| shown[x.0]) {
            for b in &p.bodies {
                let Some(g) = self.meshes.get(b.mesh) else { continue };
                let m = match b.skin.and_then(|k| self.skins.get(k)) {
                    Some(k) if k.bind.is_none() => {
                        let r = k.bones.first().and_then(|x| places.get(x.0).map(|m| m.mul(&x.1))).unwrap_or(M34::ID);
                        self.turn.mul(&r)
                    }
                    _ => self.turn.mul(&places[i]),
                };
                for q in g.places.iter().chain(g.moved.first().map(|x| &x.1).into_iter().flatten()) {
                    let q = m.point(q.map(f64::from));
                    if q.iter().all(|v| v.is_finite()) {
                        for k in 0..3 {
                            lo[k] = lo[k].min(q[k]);
                            hi[k] = hi[k].max(q[k])
                        }
                    }
                }
            }
        }
        (lo[0] <= hi[0]).then_some([lo, hi])
    }
}
/// Work of cutting ears that one file may cause (corners times corners); beyond it faces are fans, and it is said.
pub const EARS: f64 = 4e9;
/// Corners of a polygon as triangles of a fan, or by ears where it is not convex (as long as `work` lasts: false, it was a fan).
pub fn fan_within(n: usize, at: impl Fn(usize) -> V, work: &mut f64) -> (Vec<[usize; 3]>, bool) {
    let cost = (n * n) as f64;
    let ears = n <= crate::outline::MOST * 4 && *work >= cost;
    if ears {
        *work -= cost
    }
    let (v, cut) = fan_of(n, at, ears);
    (v, !cut)
}
/// The same within a work of its own.
pub fn fan(n: usize, at: impl Fn(usize) -> V) -> Vec<[usize; 3]> {
    fan_within(n, at, &mut EARS.clone()).0
}
/// Triangles, and whether ears were cut.
fn fan_of(n: usize, at: impl Fn(usize) -> V, ears: bool) -> (Vec<[usize; 3]>, bool) {
    if n < 3 {
        return (vec![], false);
    }
    if n == 3 {
        return (vec![[0, 1, 2]], false);
    }
    // its normal (Newell's), and whether every corner turns the same way
    let mut m = [0.0; 3];
    for i in 0..n {
        let (p, q) = (at(i), at((i + 1) % n));
        m = add(m, cross(p, q))
    }
    let m = unit(m);
    let convex = (0..n).all(|i| {
        let (a, b, c) = (at(i), at((i + 1) % n), at((i + 2) % n));
        dot(cross(sub(b, a), sub(c, b)), m) >= -1e-12 * len(sub(b, a)) * len(sub(c, b))
    });
    if convex || len(m) < 0.5 {
        return ((1..n - 1).map(|i| [0, i, i + 1]).collect(), false);
    }
    if !ears {
        return ((1..n - 1).map(|i| [0, i, i + 1]).collect(), true);
    }
    let x = unit(sub(at(1), at(0)));
    let y = cross(m, x);
    let line: Vec<[f64; 2]> = (0..n).map(|i| [dot(at(i), x), dot(at(i), y)]).collect();
    (crate::outline::triangles(&crate::outline::Region { lines: vec![line] }), false)
}
/// sRGB codes of linear light, as corners have them.
pub fn code(c: [f64; 4]) -> u32 {
    let e = |v: f64| {
        let v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
        let s = if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        (s * 255.0).round() as u32
    };
    let a = if c[3].is_finite() { (c[3].clamp(0.0, 1.0) * 255.0).round() as u32 } else { 255 };
    e(c[0]) | e(c[1]) << 8 | e(c[2]) << 16 | a << 24
}
pub fn codes(r: u8, g: u8, b: u8, a: u8) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16 | (a as u32) << 24
}
/// Degrees of a picture's height from a focal length and the height of what it falls on.
pub fn fov_of(focal: f64, height: f64) -> f64 {
    if focal > 0.0 && height > 0.0 { (2.0 * (height * 0.5 / focal).atan()).to_degrees().clamp(0.1, 175.0) } else { 40.0 }
}
pub(crate) fn scaled(v: V, k: f64) -> V {
    mul(v, k)
}
