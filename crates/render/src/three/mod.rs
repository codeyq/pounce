//! Pictures of things in space: what a scene is at the moments of a picture, and the kernel that follows rays through it (`space.metal`). Work and memory are bounded
//! here: what is too much is left out and said.
pub mod assets;
pub(crate) mod bodies;

use crate::comp::ir::Area;
use crate::fx::{Ctx, Module, dummy2};
use crate::*;
use pn_three::mesh::{Attr, BY_AREA_THINGS, Node, Tri, tree};
use pn_three::{Camera, M34, Mesh};

pub(crate) static M: Module = Module::new("space", &[include_str!("space.metal")]);
/// Triangles of one picture (each thing once, however often it stands there), things, lights, pictures on surfaces, layers of them.
pub const TRIANGLES: usize = 2_000_000;
pub const THINGS: usize = 4096;
pub const LIGHTS: usize = 16;
pub const PICTURES: usize = 32;
pub const MATERIALS: usize = 1024;
/// Rays of one picture, at the most that its things can ask for, before samples are left out.
const RAYS: f64 = 4e9;
/// Rays of a band: several bands make a picture, so that the screen is drawn in between.
const BAND: f64 = 4e7;

/// Instead of a picture of the surroundings: a room with lights for what mirrors.
pub(crate) const STUDIO: i32 = -2;

/// Flags of a thing.
const BALLS: u32 = 1;
const CASTS: u32 = 2;
const SEEN: u32 = 4;
const TWO: u32 = 8;
const CUT: u32 = 16;
/// What a picture of a material is read with beside its index and channel (`space.metal`).
pub(crate) const OWN_EDGES: i32 = 1 << 18;
pub(crate) const SECOND: i32 = 1 << 16;
pub(crate) const MAP_A: i32 = 1 << 19;
pub(crate) const MAP_B: i32 = 1 << 20;

pub(crate) mod kind {
    pub const PBR: f32 = 0.0;
    pub const BLINN: f32 = 1.0;
    pub const PHONG: f32 = 2.0;
    pub const PLAIN: f32 = 3.0;
    pub const CATCHER: f32 = 4.0;
    pub const PROJECT: f32 = 5.0;
}
/// As in `space.metal`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Mat {
    /// Straight light, coverage.
    pub color: [f32; 4],
    /// Light it gives; its kind.
    pub emit: [f32; 4],
    /// Roughness (of what is unlit: strength), metal, reflectance from straight above, height of bumps (px).
    pub a: [f32; 4],
    /// Highlight; its exponent.
    pub spec: [f32; 4],
    /// Reflection (of a projection: not on what is hidden), strength of normals (lit), the material elsewhere, density of shadows.
    pub b: [f32; 4],
    /// It may be seen through, it has the colours of its corners.
    pub c: [f32; 4],
    /// Pictures: colour, roughness, metal, height; normals, glow, coverage, highlight. -1: none.
    pub t0: [i32; 4],
    pub t1: [i32; 4],
    /// Place on the picture; how it is mapped. The second row; what is beyond the edges.
    pub m0: [f32; 4],
    pub m1: [f32; 4],
    /// Size of a picture, px; smooth; a body that is seen through is so once (from its front).
    pub m2: [f32; 4],
    /// Eye of a projection: rows, place, height over width...
    pub pj: [[f32; 4]; 3],
    pub p0: [f32; 4],
    pub p1: [f32; 4],
}
impl Mat {
    pub fn new(kind: f32, color: [f32; 4]) -> Mat {
        Mat {
            color,
            emit: [0.0, 0.0, 0.0, kind],
            a: [1.0, 0.0, 0.0, 0.0],
            spec: [0.0, 0.0, 0.0, 1.0],
            b: [0.0, 1.0, -1.0, 1.0],
            c: [(color[3] < 1.0) as u8 as f32, 0.0, 0.0, 0.0],
            t0: [-1; 4],
            t1: [-1; 4],
            m0: [1.0, 0.0, 0.0, 0.0],
            m1: [0.0, 1.0, 0.0, 0.0],
            m2: [300.0, 300.0, 1.0, 0.0],
            pj: [[0.0; 4]; 3],
            p0: [0.0; 4],
            p1: [0.0; 4],
        }
    }
    pub fn kind(&self) -> f32 {
        self.emit[3]
    }
}
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Light {
    /// Place; kind: sun, point, spot, from everywhere.
    pub pos: [f32; 4],
    /// Where it shines; cosine of the rim of its cone.
    pub dir: [f32; 4],
    /// Light on a white surface that faces it; cosine where the cone begins to fade.
    pub color: [f32; 4],
    /// Radius, falloff, where it is as strong as it says, density of shadows.
    pub more: [f32; 4],
}
const DARK: Light = Light { pos: [0.0, 0.0, 0.0, 3.0], dir: [0.0; 4], color: [0.0; 4], more: [0.0; 4] };
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Inst {
    inv: [[f32; 4]; 3],
    fwd: [[f32; 4]; 3],
    a: [u32; 4],
    b: [u32; 4],
    /// Of a thing that is cut (`Cut`).
    cut: [[f32; 4]; 3],
    wipe: [f32; 4],
    clip: [f32; 4],
}
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct CamU {
    m: [[f32; 4]; 3],
    a: [f32; 4],
    b: [f32; 4],
    c: [f32; 4],
}
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct MomentU {
    at: [u32; 4],
    cam: CamU,
    sky: [[f32; 4]; 3],
}
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct TexU {
    at: [f32; 4],
    kind: [i32; 4],
}
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct U {
    rect: [f32; 4],
    frame: [f32; 4],
    look: [f32; 4],
    look2: [f32; 4],
    sky: [f32; 4],
    ambient: [f32; 4],
    pass: [f32; 4],
    n: [i32; 4],
    k: [i32; 4],
    gamut: [[f32; 4]; 3],
}
/// Something that stands in space: which mesh, where, what it is made of.
#[derive(Clone, Debug)]
pub(crate) struct Thing {
    pub mesh: Arc<Mesh>,
    pub place: M34,
    /// Of every material of the mesh, as places in `Job::mats`.
    pub mats: Vec<u32>,
    pub casts: bool,
    pub seen: bool,
    pub object: u32,
    pub cut: Option<Box<Cut>>,
}
/// What is seen of a thing, as of a flat letter: a window and a box in a plane of their own.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Cut {
    /// Into that plane.
    pub to: M34,
    /// From, to, softness, axis (1 x, 2 y).
    pub wipe: [f32; 4],
    pub clip: [f32; 4],
}
#[derive(Clone, Debug)]
pub(crate) struct Moment {
    pub cam: Camera,
    pub lights: Vec<Light>,
    pub things: Vec<Thing>,
    pub sky: M34,
}
/// A picture on surfaces: which, and what part of it.
#[derive(Clone, Debug)]
pub(crate) struct Picture {
    pub from: From_,
    pub part: [f32; 4],
    /// Its colours are multiplied with their coverage.
    pub premultiplied: bool,
}
#[derive(Clone, Debug)]
pub(crate) enum From_ {
    /// One of the pictures that the value is made of.
    Input(usize),
    File(Arc<pn_media::Image>, u64),
}
/// The surroundings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Sky {
    pub color: [f32; 3],
    pub picture: i32,
    pub seen: bool,
    pub lights: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Look {
    pub samples: u32,
    pub bounces: i32,
    pub shadows: bool,
    pub depth: bool,
    pub two_sided: bool,
    pub clamp: f32,
    pub opacity: f32,
    pub pass: i32,
    pub range: [f32; 2],
    pub ambient: [f32; 3],
    pub seed: u32,
    /// The size of the whole frame, px.
    pub frame: [f32; 2],
    /// Linear light of sRGB's primaries in those of the picture.
    pub gamut: [[f32; 4]; 3],
}
/// A picture of space.
#[derive(Clone, Debug)]
pub(crate) struct Job {
    pub moments: Vec<Moment>,
    pub mats: Vec<Mat>,
    pub pictures: Vec<Picture>,
    pub sky: Option<Sky>,
    pub look: Look,
    /// Files that it is made of.
    pub files: Vec<String>,
    /// Where anything of it is, px of the frame.
    pub area: Area,
    pub key: u64,
}
impl Job {
    /// All that makes another picture.
    pub fn write(&self, out: &mut Vec<u8>) {
        // (files are in the names of what was made of them)
        let Job { moments, mats, pictures, sky, look, files: _, area: _, key: _ } = self;
        out.extend(format!("{look:?} {sky:?} {} {} {}", moments.len(), mats.len(), pictures.len()).as_bytes());
        out.extend(bytemuck::cast_slice::<_, u8>(mats));
        for p in pictures {
            let Picture { from, part, premultiplied } = p;
            out.extend(bytemuck::cast_slice::<_, u8>(part));
            out.push(*premultiplied as u8);
            match from {
                From_::Input(i) => out.extend((*i as u64).to_le_bytes()),
                From_::File(_, k) => out.extend(k.to_le_bytes()),
            }
        }
        for m in moments {
            let Moment { cam, lights, things, sky } = m;
            out.extend(format!("{cam:?} {sky:?}").as_bytes());
            out.extend(bytemuck::cast_slice::<_, u8>(lights));
            for t in things {
                let Thing { mesh, place, mats, casts, seen, object, cut } = t;
                out.extend(mesh.key.to_le_bytes());
                place.0.iter().flatten().for_each(|v| out.extend(v.to_bits().to_le_bytes()));
                out.extend(bytemuck::cast_slice::<_, u8>(mats));
                out.extend([*casts as u8, *seen as u8]);
                out.extend(object.to_le_bytes());
                if let Some(c) = cut {
                    c.to.0.iter().flatten().for_each(|v| out.extend(v.to_bits().to_le_bytes()));
                    out.extend(bytemuck::cast_slice::<_, u8>(&[c.wipe, c.clip]))
                }
            }
        }
    }
    /// The part of the frame (px) that its things can be in.
    pub fn bounds(&self) -> Area {
        let all = Area::new(0.0, 0.0, self.look.frame[0] as f64, self.look.frame[1] as f64);
        if self.sky.is_some_and(|s| s.seen) {
            return all;
        }
        let size = [self.look.frame[0] as f64, self.look.frame[1] as f64];
        let mut a: Option<[f64; 4]> = None;
        for m in &self.moments {
            for t in m.things.iter().filter(|t| t.seen && !t.mesh.is_empty()) {
                for c in t.mesh.corners() {
                    let p = t.place.point(c);
                    // (through the eye, or out of focus: anywhere)
                    let Some((at, z)) = m.cam.seen(p).filter(|x| x.1 > m.cam.near.max(1e-3)) else { return all };
                    let r = if self.look.depth && m.cam.lens > 0.0 { m.cam.disc(z) * size[1] } else { 0.0 } + 2.0;
                    let q = [size[0] * 0.5 + at[0] * size[1], size[1] * 0.5 + at[1] * size[1]];
                    let b = a.get_or_insert([f64::MAX, f64::MAX, f64::MIN, f64::MIN]);
                    *b = [b[0].min(q[0] - r), b[1].min(q[1] - r), b[2].max(q[0] + r), b[3].max(q[1] + r)]
                }
            }
        }
        match a {
            Some(b) => Area::new(b[0].max(-1e6), b[1].max(-1e6), b[2].min(1e6), b[3].min(1e6)).cut(&all),
            None => Area::EMPTY,
        }
    }
}
/// The camera of a node of a composition that a clip shows, at a moment of the timeline; a scene without one is seen from home.
pub fn camera(p: &ProjectRef, s: &SequenceRef, clip: &ClipRef, comp: Id, node: Id, t: Time) -> Option<Camera> {
    let n = p.comp(comp)?.find(node)?;
    let drawn = n.kind == "3d.render";
    // (nothing of the timeline is needed)
    let q = Arc::new(Sequence { video: vec![], audio: vec![], subs: vec![], ..Sequence::clone(s) });
    let mut plan = Plan::build(p, &q, t, &RenderOpts::new(s.width, s.height));
    let light = crate::comp::Light::new(plan.out, false, None);
    let of = crate::comp::For { clip, fx: None, seq_t: t, depth: 0, space: light, echo: true, sides: false };
    let tr = Arc::new(Track::default());
    plan.comp_camera(&tr, comp, node, &of).or_else(|| drawn.then(Camera::default))
}
/// What a scene is at a moment, as files of other programs say it (comp op=export_3d): px of a 1080-line frame, y down, z away, as space of compositions is.
#[derive(Clone, Debug)]
pub struct Seen {
    pub things: Vec<SeenThing>,
    pub lights: Vec<SeenLight>,
    pub camera: Option<Camera>,
    /// Of the materials of the things.
    pub surfaces: Vec<pn_three::read::Surface>,
    /// Pictures on them, as files have them: colours in codes of sRGB, everything else as it is.
    pub pictures: Vec<SeenPicture>,
    /// Light from everywhere that surroundings give.
    pub sky: Option<[f64; 3]>,
    /// What is not said as it is.
    pub notes: Vec<String>,
}
#[derive(Clone, Debug)]
pub struct SeenPicture {
    /// Which it is, from moment to moment.
    pub key: u64,
    /// The numbers as they are drawn: light where it is of colours.
    image: Arc<pn_media::Image>,
    colours: bool,
    /// Linear light of sRGB's primaries of that of the picture.
    to: [[f32; 3]; 3],
}
impl SeenPicture {
    pub(crate) fn new(key: u64, image: Arc<pn_media::Image>, colours: bool, to: [[f32; 3]; 3]) -> SeenPicture {
        SeenPicture { key, image, colours, to }
    }
    pub fn image(&self) -> pn_media::Image {
        let code = |c: &[f32; 4]| -> [f32; 4] {
            if !self.colours {
                return *c;
            }
            let light: [f32; 3] = std::array::from_fn(|i| (0..3).map(|k| self.to[i][k] * c[k]).sum());
            let [r, g, b] = light.map(|v| Transfer::Srgb.encode(v.clamp(0.0, 1.0) as f64) as f32);
            [r, g, b, c[3]]
        };
        pn_media::Image { w: self.image.w, h: self.image.h, px: self.image.px.iter().map(code).collect(), color_space: "srgb".into() }
    }
}
#[derive(Clone, Debug)]
pub struct SeenThing {
    pub name: String,
    /// Which thing it is, from moment to moment.
    pub object: u32,
    pub mesh: Arc<Mesh>,
    pub place: M34,
    /// Of every material of the mesh: one of `surfaces`.
    pub surfaces: Vec<usize>,
    pub seen: bool,
}
/// A light as the kernel has it: kind (0 sun, 1 point, 2 spot, 3 from everywhere), place, where it shines, what it gives to a white surface that faces it,
/// its whole cone (degrees) and the share of it that is soft, its radius (px; of the sun: of what it is at the distance of one), how it falls off (0 not, 1
/// with the distance, 2 with its square) from where it is full (px), how dense its shadows are.
#[derive(Clone, Debug)]
pub struct SeenLight {
    pub kind: u8,
    pub at: [f64; 3],
    pub dir: [f64; 3],
    pub color: [f64; 3],
    pub cone: f64,
    pub soft: f64,
    pub radius: f64,
    pub falloff: u8,
    pub reach: f64,
    pub shadows: f64,
}
/// The scene of a node of a composition that a clip shows (or the composition by itself), at a moment of the timeline.
pub fn scene(p: &ProjectRef, s: &SequenceRef, clip: &ClipRef, comp: Id, node: Id, t: Time) -> Option<Seen> {
    let q = Arc::new(Sequence { video: vec![], audio: vec![], subs: vec![], ..Sequence::clone(s) });
    let mut plan = Plan::build(p, &q, t, &RenderOpts::new(s.width, s.height));
    let light = crate::comp::Light::new(plan.out, false, None);
    let of = crate::comp::For { clip, fx: None, seq_t: t, depth: 0, space: light, echo: true, sides: false };
    let tr = Arc::new(Track::default());
    plan.comp_scene(&tr, comp, node, &of)
}
/// The kernel of scenes, made ahead: the first scene does not wait for it.
pub(crate) fn warm() -> Result<()> {
    gpu().compute_pipeline(&M.lib()?, "space", &[]).map(|_| ())
}
/// What of a scene is left out because it is too much, in words.
pub(crate) fn limited(j: &mut Job) -> Vec<String> {
    let mut said = vec![];
    if let Some(n) = j.moments.iter().map(|m| m.lights.len()).max().filter(|n| *n > LIGHTS) {
        said.push(format!("{n} lights: the first {LIGHTS} are used"));
        j.moments.iter_mut().for_each(|m| m.lights.truncate(LIGHTS))
    }
    if let Some(n) = j.moments.iter().map(|m| m.things.len()).max().filter(|n| *n > THINGS) {
        said.push(format!("{n} things: the first {THINGS} are drawn"));
        j.moments.iter_mut().for_each(|m| m.things.truncate(THINGS))
    }
    let mut seen = HashMap::new();
    let mut sum = 0;
    let mut cut = false;
    for m in &mut j.moments {
        m.things.retain(|t| {
            let k = Arc::as_ptr(&t.mesh) as usize;
            let fits = *seen.entry(k).or_insert_with(|| {
                let fits = sum + t.mesh.tris.len() <= TRIANGLES;
                if fits {
                    sum += t.mesh.tris.len()
                }
                fits
            });
            cut |= !fits;
            fits
        })
    }
    if cut {
        said.push(format!("more than {TRIANGLES} triangles: what does not fit is left out"))
    }
    if j.pictures.len() > PICTURES {
        said.push(format!("{} pictures on surfaces: the first {PICTURES} are used", j.pictures.len()));
        j.pictures.truncate(PICTURES);
        for m in &mut j.mats {
            for t in m.t0.iter_mut().chain(&mut m.t1) {
                if *t >= 0 && (*t & 255) as usize >= PICTURES {
                    *t = -1
                }
            }
        }
    }
    let px = j.look.frame[0] as f64 * j.look.frame[1] as f64;
    let area = j.area.cut(&Area::new(0.0, 0.0, j.look.frame[0] as f64, j.look.frame[1] as f64)).pixels();
    let part = if j.area.is_empty() { 0.0 } else { area[2] as f64 * area[3] as f64 };
    let each = rays(j);
    if part.min(px) * each * j.look.samples as f64 > RAYS {
        let n = ((RAYS / (part.min(px) * each)) as u32).max(1);
        said.push(format!("{} samples of so many pixels are too many: {n} are made", j.look.samples));
        j.look.samples = n
    }
    said
}
/// Rays of a sample at the most: those that go on (`space.metal` ends after 32), and what is asked of lights where they meet something.
fn rays(j: &Job) -> f64 {
    let lights = j.moments.iter().map(|m| m.lights.len()).max().unwrap_or(0) as f64 * j.look.shadows as u8 as f64;
    let sky = j.sky.is_some_and(|s| s.lights) as u8 as f64 * 2.0;
    let of = |t: &Thing, f: &dyn Fn(&Mat) -> bool| t.mats.iter().any(|m| j.mats.get(*m as usize).is_some_and(f));
    let things = || j.moments.first().into_iter().flat_map(|m| &m.things);
    // what is seen through, from in front and from behind
    let layers = things().filter(|t| of(t, &|m| m.c[0] > 0.0)).map(|t| t.mesh.tris.len().min(2)).take(32).sum::<usize>() as f64;
    let mirrors = things().any(|t| of(t, &|m| m.kind() != kind::PLAIN)) as u8 as f64 * j.look.bounces.max(0) as f64;
    let ways = ((1.0 + layers) * (1.0 + mirrors)).min(32.0);
    // (a catcher asks all lights, another surface one of them from the third on)
    let later = if things().any(|t| of(t, &|m| m.kind() == kind::CATCHER)) { lights } else { lights.min(1.0) };
    let first = ways.min(2.0);
    first * (1.0 + lights + sky) + (ways - first) * (1.0 + later + sky)
}
/// Meshes as the graphics processor has them, all that stand in a picture one behind the other.
struct Laid {
    tris: Buf,
    attrs: Buf,
    /// Their trees (those of things come behind them).
    nodes: Vec<Node>,
    /// First node and first triangle of every one.
    at: Vec<[u32; 2]>,
    bytes: usize,
}
fn laid(q: &Queue, meshes: &[Arc<Mesh>]) -> Arc<Laid> {
    static KEPT: Mutex<Vec<(u64, usize, Arc<Laid>)>> = Mutex::new(vec![]);
    const MOST: usize = 600 << 20;
    let keys: Vec<u64> = meshes.iter().map(|m| m.key).collect();
    let key = hash64(bytemuck::cast_slice(&keys), 0x6d65_7368);
    // (buffers belong to their queue)
    let of = q as *const Queue as usize;
    {
        let mut k = KEPT.lock();
        if let Some(i) = k.iter().rposition(|x| x.0 == key && x.1 == of) {
            let x = k.remove(i);
            k.push(x.clone());
            return x.2;
        }
    }
    let (mut tris, mut attrs, mut nodes, mut at) = (Vec::<Tri>::new(), Vec::<Attr>::new(), vec![], vec![]);
    for m in meshes {
        at.push([nodes.len() as u32, tris.len() as u32]);
        tris.extend(&m.tris);
        attrs.extend(&m.attrs);
        nodes.extend(&m.nodes)
    }
    if tris.is_empty() {
        tris.push(Tri::default());
        attrs.push(Attr::default())
    }
    let bytes = tris.len() * (size_of::<Tri>() + size_of::<Attr>()) + nodes.len() * size_of::<Node>();
    let l = Arc::new(Laid { tris: q.buffer_with(&tris), attrs: q.buffer_with(&attrs), nodes, at, bytes });
    let mut k = KEPT.lock();
    k.push((key, of, l.clone()));
    while k.len() > 1 && (k.len() > 12 || k.iter().map(|x| x.2.bytes).sum::<usize>() > MOST) {
        k.remove(0);
    }
    l
}
/// Pictures of files as textures with their reductions: of which queue.
static FILES: Mutex<Vec<(u64, usize, Tex)>> = Mutex::new(vec![]);
pub(crate) fn forget() {
    FILES.lock().clear()
}
fn file_texture(q: &Queue, img: &pn_media::Image, key: u64) -> Tex {
    let of = q as *const Queue as usize;
    {
        let mut k = FILES.lock();
        if let Some(i) = k.iter().rposition(|x| x.0 == key && x.1 == of) {
            let x = k.remove(i);
            k.push(x.clone());
            return x.2;
        }
    }
    let t = q.texture_desc(&TexDesc { w: img.w.max(1), h: img.h.max(1), fmt: fmt::RGBA16F, mips: true, shared: true, ..Default::default() });
    let px: Vec<half::f16> = img.px.iter().flatten().map(|v| half::f16::from_f32(*v)).collect();
    t.upload(0, 0, img.w, img.h, bytemuck::cast_slice(&px));
    let mut cmd = q.cmd("space.picture");
    cmd.mipmaps(&t);
    cmd.commit();
    let mut k = FILES.lock();
    k.push((key, of, t.clone()));
    // (half floats, and a third for the smaller ones)
    while k.len() > 1 && k.iter().map(|x| x.2.width() as usize * x.2.height() as usize * 32 / 3).sum::<usize>() > 1 << 30 {
        k.remove(0);
    }
    t
}
fn cam(c: &Camera) -> CamU {
    let far = if c.far > c.near { c.far } else { 1e9 };
    CamU {
        m: c.place.rows(),
        a: [c.half() as f32, 0.0, c.flat.is_some() as u8 as f32, c.focus.max(1e-3) as f32],
        b: [c.lens as f32, c.near as f32, far as f32, 0.0],
        c: [c.shift[0] as f32, c.shift[1] as f32, 0.0, 0.0],
    }
}
/// Draws it over a region of the frame, premultiplied light. `inputs`: pictures of the frame's size.
pub(crate) fn draw(c: &mut Ctx, j: &Job, rect: [i32; 4], inputs: &[Tex]) -> Result<Tex> {
    let out = c.env.q.texture(rect[2] as u32, rect[3] as u32, fmt::RGBA16F);
    let q = c.env.q;
    let mut meshes: Vec<Arc<Mesh>> = vec![];
    let mut place: HashMap<usize, usize> = HashMap::new();
    for t in j.moments.iter().flat_map(|m| &m.things).filter(|t| !t.mesh.is_empty()) {
        place.entry(Arc::as_ptr(&t.mesh) as usize).or_insert_with(|| {
            meshes.push(t.mesh.clone());
            meshes.len() - 1
        });
    }
    let l = laid(q, &meshes);
    let mut nodes = l.nodes.clone();
    let (mut insts, mut slots, mut lights, mut moments) = (vec![], Vec::<u32>::new(), vec![], vec![]);
    let most = j.moments.iter().map(|m| m.lights.len()).max().unwrap_or(0);
    for m in &j.moments {
        let first = insts.len() as u32;
        let mut boxes = vec![];
        let mut made = vec![];
        for t in m.things.iter().filter(|t| !t.mesh.is_empty()) {
            let Some(inv) = t.place.inverse().filter(|_| t.place.finite()) else { continue };
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for p in t.mesh.corners() {
                let p = t.place.point(p);
                for k in 0..3 {
                    // (outwards, as far as floats are off)
                    let e = (p[k].abs() * 1e-6 + 1e-6) as f32;
                    lo[k] = lo[k].min(p[k] as f32 - e);
                    hi[k] = hi[k].max(p[k] as f32 + e)
                }
            }
            let at = l.at[place[&(Arc::as_ptr(&t.mesh) as usize)]];
            let flags = t.mesh.balls as u32 * BALLS | t.casts as u32 * CASTS | t.seen as u32 * SEEN | t.mesh.two as u32 * TWO | t.cut.is_some() as u32 * CUT;
            let c = t.cut.as_deref();
            boxes.push((lo, hi));
            made.push(Inst {
                inv: inv.rows(),
                fwd: t.place.rows(),
                a: [at[0], at[1], slots.len() as u32, flags],
                b: [t.object, t.mats.len().max(1) as u32, 0, (t.place.det() < 0.0) as u32],
                cut: c.map_or([[0.0; 4]; 3], |c| c.to.rows()),
                wipe: c.map_or([0.0; 4], |c| c.wipe),
                clip: c.map_or([0.0; 4], |c| c.clip),
            });
            slots.extend(if t.mats.is_empty() { &[0][..] } else { &t.mats })
        }
        let (tops, order) = tree(&boxes, 1, BY_AREA_THINGS);
        // (leaves say which of the ordered things)
        insts.extend(order.iter().map(|i| made[*i as usize]));
        let root = nodes.len() as u32;
        nodes.extend(tops);
        let at = lights.len() as u32;
        lights.extend(&m.lights);
        // (one that is shown for a part of the shutter: every moment has as many)
        lights.resize(at as usize + most, DARK);
        moments.push(MomentU { at: [root, first, at, 0], cam: cam(&m.cam), sky: m.sky.rows() })
    }
    let things = insts.len() as i32;
    let none = insts.is_empty();
    if none {
        insts.push(Inst { inv: [[0.0; 4]; 3], fwd: [[0.0; 4]; 3], a: [0; 4], b: [0, 1, 0, 0], cut: [[0.0; 4]; 3], wipe: [0.0; 4], clip: [0.0; 4] });
        slots.push(0)
    }
    if nodes.is_empty() {
        nodes.push(Node { lo0: [0.0; 3], a0: 0, hi0: [0.0; 3], n0: -1, lo1: [0.0; 3], a1: 0, hi1: [0.0; 3], n1: -1 })
    }
    if lights.is_empty() {
        lights.push(DARK)
    }
    let mats = if j.mats.is_empty() { vec![Mat::new(kind::PLAIN, [0.0; 4])] } else { j.mats.clone() };
    // pictures, smaller and smaller
    let mut tex: Vec<Tex> = vec![];
    let mut texu: Vec<TexU> = vec![];
    for p in j.pictures.iter().take(PICTURES) {
        let t = match &p.from {
            From_::Input(i) => match inputs.get(*i) {
                Some(t) => {
                    let m = q.texture_desc(&TexDesc { w: t.width(), h: t.height(), fmt: t.format(), mips: true, ..Default::default() });
                    c.cmd.copy(t, &m);
                    c.cmd.mipmaps(&m);
                    m
                }
                None => dummy2(),
            },
            From_::File(img, key) => file_texture(q, img, *key),
        };
        tex.push(t);
        texu.push(TexU { at: p.part, kind: [p.premultiplied as i32, 0, 0, 0] })
    }
    tex.resize_with(PICTURES, dummy2);
    texu.resize(PICTURES, TexU { at: [0.0, 0.0, 1.0, 1.0], kind: [0; 4] });
    let k = &j.look;
    let sky = j.sky.unwrap_or(Sky { color: [0.0; 3], picture: -1, seen: false, lights: false });
    let flag = |b: bool| b as u8 as f32;
    let u = U {
        rect: rect.map(|v| v as f32),
        frame: [k.frame[0], k.frame[1], 0.0, 0.0],
        look: [(k.samples.max(1) as f32).sqrt(), flag(k.depth), flag(k.shadows), flag(k.two_sided)],
        look2: [k.clamp, k.opacity, 0.0, 0.0],
        sky: [sky.color[0], sky.color[1], sky.color[2], if sky.lights { 1.0 } else if sky.picture == STUDIO { 2.0 } else { 0.0 }],
        ambient: [k.ambient[0], k.ambient[1], k.ambient[2], 0.0],
        pass: [k.pass as f32, k.range[0], k.range[1], 0.0],
        n: [things, k.samples.max(1) as i32, most.min(LIGHTS) as i32, k.seed as i32],
        k: [sky.picture, moments.len() as i32, k.bounces, sky.seen as i32],
        gamut: k.gamut,
    };
    let pso = gpu().compute_pipeline(&M.lib()?, "space", &[])?;
    let (table, means) = pn_three::brdf::table();
    let mut rows = table.clone();
    rows.extend(means);
    let bufs = [q.buffer_with(&nodes), l.tris.clone(), l.attrs.clone(), q.buffer_with(&insts), q.buffer_with(&mats), q.buffer_with(&slots), q.buffer_with(&lights), q.buffer_with(&moments), q.buffer_with(&rows)];
    let (w, h) = (rect[2] as usize, rect[3] as usize);
    let work = w as f64 * k.samples.max(1) as f64 * rays(j);
    let tall = ((BAND / work.max(1.0)) as usize).clamp(1, h.max(1)).next_multiple_of(8);
    for y in (0..h).step_by(tall) {
        c.cmd.compute("space", |e| {
            e.pipeline(&pso);
            e.tex(0, &out);
            for (i, t) in tex.iter().enumerate() {
                e.tex(4 + i, t)
            }
            e.data(0, &[u]);
            e.data(2, &texu);
            for (i, b) in bufs.iter().enumerate() {
                e.buf(3 + i, b)
            }
            e.data(12, &[[y as f32, 0.0, 0.0, 0.0]]);
            e.dispatch(w, tall.min(h - y))
        })
    }
    Ok(out)
}
