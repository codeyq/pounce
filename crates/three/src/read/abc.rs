//! Alembic archives (Ogawa): transforms, meshes and their places over time, points, cameras. The layout is that of the reader of the Alembic library
//! (lib/Alembic/AbcCoreOgawa/ReadUtil.cpp, AprImpl.cpp, OrData.cpp and lib/Alembic/AbcGeom, BSD 3-Clause, Lucasfilm and Sony Pictures Imageworks).
use super::bytes::{Bytes, f32s, i32s};
use super::*;

/// An empty part, wherever it is said to be.
const NONE: u64 = 0;
const DATA: u64 = 1 << 63;
struct File<'a> {
    b: &'a [u8],
    meta: Vec<String>,
    times: Vec<Times>,
    read: std::cell::Cell<usize>,
}
struct Times {
    per: f64,
    at: Vec<f64>,
}
impl Times {
    fn of(&self, i: usize) -> f64 {
        let n = self.at.len().max(1);
        let t = if self.per > 1e300 || !self.per.is_finite() { self.at.get(i).or(self.at.last()).copied().unwrap_or(0.0) } else { self.at.get(i % n).copied().unwrap_or(0.0) + (i / n) as f64 * self.per };
        if t.is_finite() { t } else { 0.0 }
    }
}
#[derive(Clone, Debug)]
struct Prop {
    name: String,
    /// 0 several, 1 one, 2 a list.
    kind: u8,
    pod: u8,
    extent: usize,
    count: usize,
    first: usize,
    last: usize,
    times: usize,
    meta: String,
    /// Its group.
    at: u64,
}
impl Prop {
    fn scope(&self) -> &str {
        self.meta.split(';').find_map(|p| p.strip_prefix("geoScope=")).unwrap_or("")
    }
    fn place(&self, i: usize) -> usize {
        if self.first == 0 && self.last == 0 || i < self.first {
            0
        } else if i >= self.last {
            self.last - self.first + 1
        } else {
            i - self.first + 1
        }
    }
}
fn pod_size(p: u8) -> usize {
    match p {
        0..=2 => 1,
        3 | 4 | 9 => 2,
        5 | 6 | 10 => 4,
        7 | 8 | 11 => 8,
        _ => 1,
    }
}
impl<'a> File<'a> {
    fn group(&self, at: u64) -> Result<Vec<u64>> {
        if at == NONE {
            return Ok(vec![]);
        }
        let mut r = Bytes { b: self.b, at: usize::try_from(at)?.min(self.b.len()) };
        let n = usize::try_from(r.u64()?)?;
        ensure!(n <= r.left() / 8, "a group is longer than the file");
        let total = self.read.get().saturating_add(n);
        ensure!(total <= 40_000_000, "it has too many parts");
        self.read.set(total);
        (0..n).map(|_| r.u64()).collect()
    }
    fn data(&self, at: u64) -> Result<&'a [u8]> {
        let at = at & !DATA;
        if at == 0 {
            return Ok(&[]);
        }
        let mut r = Bytes { b: self.b, at: usize::try_from(at)?.min(self.b.len()) };
        let n = usize::try_from(r.u64()?)?;
        r.take(n)
    }
    fn child(&self, g: &[u64], i: usize) -> Result<&'a [u8]> {
        let c = *g.get(i).context("a part is missing")?;
        ensure!(c & DATA != 0, "a part is not what it should be");
        self.data(c)
    }
    fn meta_of(&self, i: u8, r: &mut Bytes, hint: impl Fn(&mut Bytes) -> Result<usize>) -> Result<String> {
        if i == 0xff {
            let n = hint(r)?;
            return Ok(String::from_utf8_lossy(r.take(n.min(r.left()))?).into_owned());
        }
        Ok(self.meta.get(i as usize).cloned().unwrap_or_default())
    }
    /// What a compound has.
    fn props(&self, at: u64) -> Result<Vec<Prop>> {
        let g = self.group(at)?;
        let Some((last, kids)) = g.split_last() else { return Ok(vec![]) };
        if last & DATA == 0 {
            return Ok(vec![]);
        }
        let mut r = Bytes::new(self.data(*last)?);
        let mut out = vec![];
        while r.left() > 0 {
            let info = r.u32()?;
            let wide = (info >> 2 & 3) as u8;
            let hint = |r: &mut Bytes| -> Result<usize> {
                Ok(match wide {
                    0 => r.u8()? as usize,
                    1 => r.u16()? as usize,
                    _ => r.u32()? as usize,
                })
            };
            let kind = (info & 3).min(2) as u8;
            let mut p = Prop { name: String::new(), kind, pod: (info >> 4 & 15) as u8, extent: (info >> 12 & 255) as usize, count: 0, first: 0, last: 0, times: 0, meta: String::new(), at: 0 };
            if kind != 0 {
                p.count = hint(&mut r)?;
                if info & 0x200 != 0 {
                    p.first = hint(&mut r)?;
                    p.last = hint(&mut r)?
                } else if info & 0x800 == 0 {
                    p.first = 1;
                    p.last = p.count.saturating_sub(1)
                }
                if info & 0x100 != 0 {
                    p.times = hint(&mut r)?
                }
                ensure!(p.last >= p.first || p.last == 0 || p.count <= 1, "samples that are none");
                p.last = p.last.max(p.first.saturating_sub(1))
            }
            let n = hint(&mut r)?;
            p.name = String::from_utf8_lossy(r.take(n)?).into_owned();
            p.meta = self.meta_of((info >> 20 & 255) as u8, &mut r, hint)?;
            p.at = kids.get(out.len()).copied().unwrap_or(0);
            ensure!(out.len() < 65536, "too many properties");
            out.push(p)
        }
        Ok(out)
    }
    /// The bytes of a sample, without the key before them.
    fn sample(&self, p: &Prop, i: usize) -> Result<&'a [u8]> {
        ensure!(p.at & DATA == 0, "a property is not what it should be");
        let g = self.group_at(p.at, p.place(i) * if p.kind == 2 { 2 } else { 1 })?;
        Ok(g.get(16..).unwrap_or(&[]))
    }
    /// One child of a group, without the others.
    fn group_at(&self, at: u64, i: usize) -> Result<&'a [u8]> {
        if at == NONE {
            return Ok(&[]);
        }
        let mut r = Bytes { b: self.b, at: usize::try_from(at)?.min(self.b.len()) };
        let n = usize::try_from(r.u64()?)?;
        if i >= n || n > r.left() / 8 {
            return Ok(&[]);
        }
        r.take(i * 8)?;
        let c = r.u64()?;
        ensure!(c & DATA != 0, "a sample is not what it should be");
        self.data(c)
    }
    fn nums(&self, p: &Prop, i: usize) -> Result<Vec<f64>> {
        let b = self.sample(p, i)?;
        let total = self.read.get().saturating_add(b.len() / pod_size(p.pod));
        ensure!(total <= SAMPLES * 4, "it has more than {} numbers", SAMPLES * 4);
        self.read.set(total);
        Ok(match p.pod {
            10 => f32s(b).into_iter().map(f64::from).collect(),
            11 => bytes::f64s(b),
            6 => i32s(b).into_iter().map(f64::from).collect(),
            5 => i32s(b).into_iter().map(|v| v as u32 as f64).collect(),
            0..=2 => b.iter().map(|v| *v as f64).collect(),
            _ => vec![],
        }
        .into_iter()
        .map(|v: f64| if v.is_finite() { v } else { 0.0 })
        .collect())
    }
    fn time(&self, p: &Prop, i: usize) -> f64 {
        self.times.get(p.times).map_or(0.0, |t| t.of(i))
    }
    /// Children of an object: names, what they say of themselves, their groups.
    fn objects(&self, g: &[u64]) -> Result<Vec<(String, String, u64)>> {
        let Some(last) = g.last().filter(|l| **l & DATA != 0) else { return Ok(vec![]) };
        let b = self.data(*last)?;
        if b.len() <= 32 {
            return Ok(vec![]);
        }
        let mut r = Bytes::new(&b[..b.len() - 32]);
        let mut out = vec![];
        while r.left() > 0 {
            let n = r.u32()? as usize;
            let name = String::from_utf8_lossy(r.take(n)?).into_owned();
            let m = r.u8()?;
            let meta = self.meta_of(m, &mut r, |r| Ok(r.u32()? as usize))?;
            // (the first child is what the object says of itself)
            let at = g.get(out.len() + 1).copied().filter(|c| c & DATA == 0).unwrap_or(0);
            ensure!(out.len() < PARTS, "more than {PARTS} parts");
            out.push((name, meta, at))
        }
        Ok(out)
    }
}
/// One property of a group of them, as it lies there or with indices.
struct Param {
    v: Vec<f64>,
    index: Vec<f64>,
    scope: String,
}
fn param(f: &File, list: &[Prop], name: &str) -> Result<Option<Param>> {
    let Some(p) = list.iter().find(|p| p.name == name) else { return Ok(None) };
    if p.kind == 2 {
        return Ok(Some(Param { v: f.nums(p, 0)?, index: vec![], scope: p.scope().into() }));
    }
    if p.kind != 0 || p.at & DATA != 0 {
        return Ok(None);
    }
    let inner = f.props(p.at)?;
    let Some(v) = inner.iter().find(|p| p.name == ".vals" && p.kind == 2) else { return Ok(None) };
    let index = match inner.iter().find(|p| p.name == ".indices" && p.kind == 2) {
        Some(i) => f.nums(i, 0)?,
        None => vec![],
    };
    let scope = if p.scope().is_empty() { v.scope() } else { p.scope() };
    Ok(Some(Param { v: f.nums(v, 0)?, index, scope: scope.into() }))
}
pub fn read(b: &[u8]) -> Result<Asset> {
    ensure!(!b.starts_with(b"\x89HDF"), "an Alembic archive of the old kind (HDF5): written as Ogawa it is read");
    let mut r = Bytes::new(b);
    ensure!(r.take(5)? == b"Ogawa", "not an Alembic archive");
    r.u8()?;
    r.u16()?;
    let top = r.u64()?;
    let mut f = File { b, meta: vec![String::new()], times: vec![], read: std::cell::Cell::new(0) };
    let root = f.group(top)?;
    ensure!(root.len() >= 6, "not an Alembic archive");
    let mut r = Bytes::new(f.child(&root, 4)?);
    while r.left() > 0 {
        r.u32()?;
        let per = r.f64()?;
        let n = r.u32()? as usize;
        ensure!(n <= r.left() / 8, "moments are missing");
        let at = (0..n).map(|_| r.f64()).collect::<Result<_>>()?;
        ensure!(f.times.len() < 65536, "too many moments");
        f.times.push(Times { per, at })
    }
    let mut r = Bytes::new(f.child(&root, 5)?);
    while r.left() > 0 {
        let n = r.u8()? as usize;
        f.meta.push(String::from_utf8_lossy(r.take(n)?).into_owned())
    }
    let mut a = Asset { turn: Y_UP, metres: 0.0, surfaces: vec![Surface::default()], ..Default::default() };
    let start = *root.get(2).context("no objects")?;
    ensure!(start & DATA == 0, "no objects");
    // (group, part it lies in, depth)
    let mut todo = vec![(start, None::<usize>, 0usize)];
    let mut seen = std::collections::HashSet::new();
    let mut work = EARS;
    let mut corners = 0;
    let mut kept = 0usize;
    while let Some((at, up, deep)) = todo.pop() {
        ensure!(deep < DEEPEST, "parts lie in one another too deep");
        // (a part that is its own child)
        if at == NONE || !seen.insert(at) {
            continue;
        }
        let g = f.group(at)?;
        for (name, meta, child) in f.objects(&g)? {
            if child == NONE {
                continue;
            }
            let kids = f.group(child)?;
            let own = kids.first().copied().filter(|c| c & DATA == 0).unwrap_or(0);
            let list = f.props(own)?;
            let get = |n: &str| list.iter().find(|p| p.name == n && p.kind == 0 && p.at & DATA == 0).map(|p| f.props(p.at)).transpose();
            let schema = meta.split(';').find_map(|p| p.strip_prefix("schema=")).unwrap_or("").to_string();
            let mut part = Part { name, parent: up, ..Default::default() };
            if let Some(v) = list.iter().find(|p| p.name == "visible" && p.kind == 1)
                && f.nums(v, 0)?.first() == Some(&0.0)
            {
                part.hidden = true
            }
            let geom = get(".geom")?.unwrap_or_default();
            if schema.starts_with("AbcGeom_Xform") {
                (part.steps, part.alone) = steps(&f, &get(".xform")?.unwrap_or_default())?
            } else if schema.starts_with("AbcGeom_PolyMesh") || schema.starts_with("AbcGeom_SubD") {
                let find = |n: &str| geom.iter().find(|p| p.name == n && p.kind == 2);
                let (Some(p), Some(c), Some(i)) = (find("P"), find(".faceCounts"), find(".faceIndices")) else { continue };
                let (pts, counts, index) = (f.nums(p, 0)?, f.nums(c, 0)?, f.nums(i, 0)?);
                let n = pts.len() / 3;
                ensure!(n <= PLACES && index.len() <= CORNERS, "more than {} triangles", CORNERS / 3);
                ensure!(index.iter().all(|v| *v >= 0.0 && (*v as usize) < n), "a face of '{}' names a place that is not there", part.name);
                ensure!(counts.iter().all(|v| *v >= 0.0) && counts.iter().sum::<f64>() as usize <= index.len(), "faces of '{}' have more corners than there are", part.name);
                let (nrm, uv) = (param(&f, &geom, "N")?, param(&f, &geom, "uv")?);
                let pick = |o: &Option<Param>, w: usize, place: usize, corner: usize, face: usize| -> Option<Vec<f64>> {
                    let o = o.as_ref()?;
                    let have = if o.index.is_empty() { o.v.len() / w } else { o.index.len() };
                    let mut k = match o.scope.as_str() {
                        "fvr" => corner,
                        "uni" => face,
                        "con" => 0,
                        "vtx" | "var" => place,
                        _ if have == index.len() => corner,
                        _ => place,
                    };
                    if !o.index.is_empty() {
                        k = *o.index.get(k)? as usize
                    }
                    o.v.get(k.checked_mul(w)?..k.checked_mul(w)? + w).map(|v| v.to_vec())
                };
                let mut m = Geometry { places: pts.chunks_exact(3).map(|c| [c[0] as f32, c[1] as f32, c[2] as f32]).collect(), crease: if schema.starts_with("AbcGeom_SubD") { 80.0 } else { 45.0 }, ..Default::default() };
                let mut at = 0;
                for (face, c) in counts.iter().enumerate() {
                    let c = *c as usize;
                    let (tris, fine) = fan_within(c, |k| m.places[index[at + k] as usize].map(f64::from), &mut work);
                    if !fine {
                        a.note("faces of very many corners that are not convex are fans: they may cover more than they do")
                    }
                    for mut t in tris {
                        corners += 3;
                        ensure!(corners <= CORNERS, "more than {} triangles", CORNERS / 3);
                        // (its faces turn the other way)
                        t.swap(1, 2);
                        for k in t {
                            let place = index[at + k] as usize;
                            m.corners.push(Corner { uv2: [0.0; 2],
                                place: place as u32,
                                normal: pick(&nrm, 3, place, at + k, face).map(|v| [v[0] as f32, v[1] as f32, v[2] as f32]).filter(|v| *v != [0.0; 3]),
                                uv: pick(&uv, 2, place, at + k, face).map_or([0.0; 2], |v| [v[0] as f32, 1.0 - v[1] as f32]),
                                color: WHITE,
                            })
                        }
                        m.mats.push(0)
                    }
                    at += c
                }
                moved(&f, p, n, &mut m, &mut kept, &mut a)?;
                a.meshes.push(m);
                part.bodies = vec![Body { mesh: a.meshes.len() - 1, mats: vec![Some(0)], skin: None, blends: vec![] }]
            } else if schema.starts_with("AbcGeom_Points") {
                let Some(p) = geom.iter().find(|p| p.name == "P" && p.kind == 2) else { continue };
                let pts = f.nums(p, 0)?;
                ensure!(pts.len() / 3 <= PLACES, "more than {PLACES} places");
                let w = param(&f, &geom, ".widths")?;
                let mut m = Geometry { places: pts.chunks_exact(3).map(|c| [c[0] as f32, c[1] as f32, c[2] as f32]).collect(), dots: true, ..Default::default() };
                let n = m.places.len();
                if let Some(w) = w {
                    m.widths = w.v.iter().map(|v| *v as f32).take(n).collect()
                }
                moved(&f, p, n, &mut m, &mut kept, &mut a)?;
                a.meshes.push(m);
                part.bodies = vec![Body { mesh: a.meshes.len() - 1, mats: vec![Some(0)], skin: None, blends: vec![] }]
            } else if schema.starts_with("AbcGeom_Camera") {
                if let Some(p) = geom.iter().find(|p| p.name == ".core" && p.kind == 1) {
                    let v = f.nums(p, 0)?;
                    if v.len() >= 16 {
                        // millimetres; apertures are centimetres
                        let h = v[3] * 10.0;
                        let mut lens = Lens { fov: fov_of(v[0], h), shift: [v[2] / v[3].max(1e-9), -v[4] / v[3].max(1e-9)], focus: v[11], ..Default::default() };
                        if v[10] > 0.0 {
                            // (centimetres are its units)
                            lens.lens = v[0] * 0.1 / v[10]
                        }
                        if p.last > 0 && p.count > 1 {
                            let n = p.count.min(100_000);
                            let mut fovs = vec![];
                            for i in 0..n {
                                let v = f.nums(p, i)?;
                                fovs.push(if v.len() >= 4 { fov_of(v[0], v[3] * 10.0) } else { lens.fov })
                            }
                            lens.fovs = Track::new((0..n).map(|i| f.time(p, i)).collect(), fovs, 1, How::Linear)
                        }
                        part.camera = Some(lens)
                    }
                }
            } else if schema.starts_with("AbcGeom_Curve") || schema.starts_with("AbcGeom_NuPatch") {
                a.note("curves and patches are not drawn")
            }
            ensure!(a.parts.len() < PARTS, "more than {PARTS} parts");
            a.parts.push(part);
            todo.push((child, Some(a.parts.len() - 1), deep + 1))
        }
    }
    ensure!(a.parts.iter().any(|p| !p.bodies.is_empty() || p.camera.is_some()), "there is nothing in it that can be seen");
    Ok(a)
}
/// Places at other moments, as far as there is room.
fn moved(f: &File, p: &Prop, n: usize, m: &mut Geometry, kept: &mut usize, a: &mut Asset) -> Result<()> {
    if p.count < 2 || p.last == 0 {
        return Ok(());
    }
    for i in 0..p.count {
        if *kept + n * 3 > SAMPLES {
            a.note("it has more moments than there is room for: the first are shown");
            break;
        }
        let v = f.nums(p, i)?;
        if v.len() != n * 3 {
            a.note("a mesh whose faces change over time is shown as it begins");
            break;
        }
        *kept += n * 3;
        let t = f.time(p, i);
        if m.moved.last().is_some_and(|l| l.0 > t) {
            continue;
        }
        m.moved.push((t, v.chunks_exact(3).map(|c| [c[0] as f32, c[1] as f32, c[2] as f32]).collect()))
    }
    Ok(())
}
fn steps(f: &File, list: &[Prop]) -> Result<(Vec<Step>, bool)> {
    let find = |n: &str| list.iter().find(|p| p.name == n && p.kind != 0);
    let alone = match find(".inherits") {
        Some(p) => f.nums(p, 0)?.first() == Some(&0.0),
        None => false,
    };
    let (Some(ops), Some(vals)) = (find(".ops"), find(".vals")) else { return Ok((vec![], alone)) };
    let ops = f.nums(ops, 0)?;
    let n = if vals.last == 0 { 1 } else { vals.count.clamp(1, 200_000) };
    let rows: Vec<Vec<f64>> = (0..n).map(|i| f.nums(vals, i)).collect::<Result<_>>()?;
    let times: Vec<f64> = (0..n).map(|i| f.time(vals, i)).collect();
    let mut at = 0;
    let mut out = vec![];
    for o in ops.iter().take(256) {
        let kind = *o as u8 >> 4;
        let w = match kind {
            0 | 1 => 3,
            2 => 4,
            3 => 16,
            4..=6 => 1,
            _ => bail!("a transform of kind {kind}"),
        };
        let of: Vec<&[f64]> = rows.iter().filter_map(|r| r.get(at..at + w)).collect();
        ensure!(of.len() == n, "numbers of a transform are missing");
        at += w;
        let still = of.windows(2).all(|x| x[0] == x[1]);
        // about an axis: as a quaternion
        let quat = |v: &[f64]| -> Vec<f64> {
            let (axis, deg) = match kind {
                2 => (unit([v[0], v[1], v[2]]), v[3]),
                _ => (std::array::from_fn(|i| if i as u8 == kind - 4 { 1.0 } else { 0.0 }), v[0]),
            };
            let (s, c) = (deg.to_radians() * 0.5).sin_cos();
            vec![axis[0] * s, axis[1] * s, axis[2] * s, c]
        };
        let put = |values: Vec<f64>, w: usize| Track::new(times.clone(), values, w, How::Linear);
        let all = || of.iter().flat_map(|v| v.to_vec()).collect::<Vec<f64>>();
        out.push(match (kind, still) {
            (0, true) => Step::Scale(v3(of[0])),
            (0, false) => Step::Scales(put(all(), 3).context("moments")?),
            (1, true) => Step::Move(v3(of[0])),
            (1, false) => Step::Moves(put(all(), 3).context("moments")?),
            (3, true) => Step::Matrix(M34::of_columns(&std::array::from_fn(|i| of[0][i]))),
            (3, false) => Step::Matrices(put(all(), 16).context("moments")?),
            (_, true) => {
                let q = quat(of[0]);
                Step::Quat([q[0], q[1], q[2], q[3]])
            }
            (4..=6, false) => {
                // whole turns go round: as angles
                let v = of.iter().flat_map(|v| (0..3).map(|i| if i as u8 == kind - 4 { v[0] } else { 0.0 }).collect::<Vec<_>>()).collect();
                Step::Turns(put(v, 3).context("moments")?, [0, 1, 2])
            }
            (_, false) => Step::Quats(put(of.iter().flat_map(|v| quat(v)).collect(), 4).context("moments")?),
        })
    }
    Ok((out, alone))
}
