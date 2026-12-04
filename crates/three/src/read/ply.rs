//! PLY (Greg Turk, The PLY Polygon File Format, Stanford 1994): text and binary of both orders; faces, or a cloud of points.
use super::*;

#[derive(Copy, Clone, PartialEq, Debug)]
enum Ty {
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    F32,
    F64,
}
fn ty(s: &str) -> Result<Ty> {
    Ok(match s {
        "char" | "int8" => Ty::I8,
        "uchar" | "uint8" => Ty::U8,
        "short" | "int16" => Ty::I16,
        "ushort" | "uint16" => Ty::U16,
        "int" | "int32" => Ty::I32,
        "uint" | "uint32" => Ty::U32,
        "float" | "float32" => Ty::F32,
        "double" | "float64" => Ty::F64,
        _ => bail!("a type '{s}'"),
    })
}
struct Prop {
    name: String,
    ty: Ty,
    /// The type of its length.
    list: Option<Ty>,
}
struct Element {
    name: String,
    count: usize,
    props: Vec<Prop>,
}
enum From_<'a> {
    Text(std::str::SplitAsciiWhitespace<'a>),
    Binary(bytes::Bytes<'a>, bool),
}
impl From_<'_> {
    fn number(&mut self, t: Ty) -> Result<f64> {
        match self {
            From_::Text(w) => w.next().context("it ends too early")?.parse::<f64>().context("not a number"),
            From_::Binary(b, big) => {
                let n = match t {
                    Ty::I8 | Ty::U8 => 1,
                    Ty::I16 | Ty::U16 => 2,
                    Ty::F64 => 8,
                    _ => 4,
                };
                let mut v = [0u8; 8];
                v[..n].copy_from_slice(b.take(n)?);
                if *big {
                    v[..n].reverse()
                }
                let u = u64::from_le_bytes(v);
                Ok(match t {
                    Ty::I8 => u as u8 as i8 as f64,
                    Ty::U8 => u as u8 as f64,
                    Ty::I16 => u as u16 as i16 as f64,
                    Ty::U16 => u as u16 as f64,
                    Ty::I32 => u as u32 as i32 as f64,
                    Ty::U32 => u as u32 as f64,
                    Ty::F32 => f32::from_bits(u as u32) as f64,
                    Ty::F64 => f64::from_bits(u),
                })
            }
        }
    }
    fn left(&self) -> usize {
        match self {
            From_::Text(_) => usize::MAX,
            From_::Binary(b, _) => b.left(),
        }
    }
}
pub fn read(b: &[u8]) -> Result<Asset> {
    let find = |n: &[u8]| b.windows(n.len()).take(1 << 20).position(|w| w == n);
    let end = find(b"end_header").context("no header")?;
    let head = String::from_utf8_lossy(&b[..end]).into_owned();
    ensure!(head.starts_with("ply"), "not a PLY file");
    // (behind the word: the end of its line)
    let mut from = end + "end_header".len();
    while from < b.len() && b[from] != b'\n' && b[from] != b'\r' {
        from += 1
    }
    if b.get(from) == Some(&b'\r') && b.get(from + 1) == Some(&b'\n') {
        from += 1
    }
    let body = b.get(from + 1..).unwrap_or(&[]);
    let mut elements: Vec<Element> = vec![];
    let mut format = "";
    for l in head.lines() {
        let w: Vec<&str> = l.split_ascii_whitespace().collect();
        match w.as_slice() {
            ["format", f, ..] => format = f,
            ["element", n, c] => {
                ensure!(elements.len() < 64, "too many elements");
                elements.push(Element { name: n.to_string(), count: c.parse().context("a count")?, props: vec![] })
            }
            ["property", "list", a, t, n] => elements.last_mut().context("a property of nothing")?.props.push(Prop { name: n.to_string(), ty: ty(t)?, list: Some(ty(a)?) }),
            ["property", t, n] => {
                let e = elements.last_mut().context("a property of nothing")?;
                ensure!(e.props.len() < 256, "too many properties");
                e.props.push(Prop { name: n.to_string(), ty: ty(t)?, list: None })
            }
            _ => {}
        }
    }
    let text;
    let mut src = match format {
        "ascii" => {
            text = String::from_utf8_lossy(body).into_owned();
            From_::Text(text.split_ascii_whitespace())
        }
        "binary_little_endian" => From_::Binary(bytes::Bytes::new(body), false),
        "binary_big_endian" => From_::Binary(bytes::Bytes::new(body), true),
        f => bail!("a format '{f}'"),
    };
    let mut g = Geometry { crease: 45.0, ..Default::default() };
    let mut normals: Vec<[f32; 3]> = vec![];
    let mut uvs: Vec<[f32; 2]> = vec![];
    let (mut work, mut cut) = (EARS, false);
    for e in &elements {
        match e.name.as_str() {
            "vertex" => {
                ensure!(e.count <= PLACES, "more than {PLACES} places");
                let at = |n: &[&str]| e.props.iter().position(|p| p.list.is_none() && n.contains(&p.name.as_str()));
                let (x, y, z) = (at(&["x"]).context("places without x")?, at(&["y"]).context("places without y")?, at(&["z"]).context("places without z")?);
                let n = [at(&["nx"]), at(&["ny"]), at(&["nz"])];
                let c = [at(&["red", "diffuse_red", "r"]), at(&["green", "diffuse_green", "g"]), at(&["blue", "diffuse_blue", "b"]), at(&["alpha"])];
                let uv = [at(&["s", "u", "texture_u"]), at(&["t", "v", "texture_v"])];
                let wide = at(&["radius", "width"]);
                for _ in 0..e.count {
                    let mut v = Vec::with_capacity(e.props.len());
                    for p in &e.props {
                        v.push(value(&mut src, p)?)
                    }
                    g.places.push([v[x] as f32, v[y] as f32, v[z] as f32]);
                    let of = |i: Option<usize>| i.map(|i| v[i]);
                    if let [Some(a), Some(b), Some(c)] = n.map(of) {
                        normals.push(unit([a, b, c]).map(|v| v as f32))
                    }
                    let k = |i: Option<usize>, def: f64| i.map_or(def, |i| if matches!(e.props[i].ty, Ty::F32 | Ty::F64) { v[i] * 255.0 } else if e.props[i].ty == Ty::U16 { v[i] / 257.0 } else { v[i] });
                    if c[0].is_some() {
                        g.colors.push(codes(k(c[0], 255.0) as u8, k(c[1], 255.0) as u8, k(c[2], 255.0) as u8, k(c[3], 255.0) as u8))
                    }
                    if let [Some(a), Some(b)] = uv.map(of) {
                        uvs.push([a as f32, 1.0 - b as f32])
                    }
                    if let Some(w) = of(wide) {
                        g.widths.push(w as f32 * if e.props[wide.unwrap_or(0)].name == "radius" { 2.0 } else { 1.0 })
                    }
                }
            }
            "face" | "tristrips" => {
                let list = e.props.iter().position(|p| p.list.is_some() && (p.name == "vertex_indices" || p.name == "vertex_index"));
                for _ in 0..e.count {
                    ensure!(src.left() > 0, "it ends too early");
                    let mut which: Vec<u32> = vec![];
                    // (of a strip, with its ends)
                    let mut raw: Vec<i64> = vec![];
                    for (i, p) in e.props.iter().enumerate() {
                        match p.list {
                            Some(t) => {
                                let n = src.number(t)?;
                                ensure!((0.0..=100_000.0).contains(&n) && n as usize <= src.left(), "a face of {n} corners");
                                for _ in 0..n as usize {
                                    let v = src.number(p.ty)?;
                                    if Some(i) == list {
                                        if (v < 0.0 || v == u32::MAX as f64) && e.name == "tristrips" {
                                            raw.push(-1);
                                            continue;
                                        }
                                        ensure!(v >= 0.0 && (v as usize) < g.places.len(), "a face names a place that is not there");
                                        raw.push(which.len() as i64);
                                        which.push(v as u32)
                                    }
                                }
                            }
                            None => {
                                src.number(p.ty)?;
                            }
                        }
                    }
                    // a strip of triangles (Turk's tristrips): each corner with the two before it, the other way round every second time; -1 begins anew
                    let tris: Vec<[usize; 3]> = if e.name == "tristrips" {
                        let mut v = vec![];
                        let mut run: Vec<usize> = vec![];
                        for (k, p) in raw.iter().enumerate() {
                            if *p < 0 {
                                run.clear();
                                continue;
                            }
                            let _ = k;
                            run.push(*p as usize);
                            if run.len() >= 3 {
                                let n = run.len();
                                v.push(if n % 2 == 1 { [run[n - 3], run[n - 2], run[n - 1]] } else { [run[n - 2], run[n - 3], run[n - 1]] })
                            }
                        }
                        v
                    } else {
                        let (tris, fine) = fan_within(which.len(), |i| g.places[which[i] as usize].map(f64::from), &mut work);
                        cut |= !fine;
                        tris
                    };
                    for t in tris {
                        ensure!(g.corners.len() + 3 <= CORNERS, "more than {} triangles", CORNERS / 3);
                        for i in t {
                            let p = which[i];
                            let get = |v: &[[f32; 3]]| v.get(p as usize).copied();
                            g.corners.push(Corner { uv2: [0.0; 2], place: p, normal: get(&normals), uv: uvs.get(p as usize).copied().unwrap_or_default(), color: g.colors.get(p as usize).copied().unwrap_or(WHITE) })
                        }
                        g.mats.push(0)
                    }
                }
            }
            _ => {
                for _ in 0..e.count {
                    ensure!(src.left() > 0 && !e.props.is_empty(), "it ends too early");
                    for p in &e.props {
                        value(&mut src, p)?;
                    }
                }
            }
        }
    }
    ensure!(!g.places.is_empty(), "there is nothing in it");
    g.dots = g.corners.is_empty();
    let mut a = Asset { turn: Y_UP, surfaces: vec![Surface::default()], ..Default::default() };
    if cut {
        a.note("faces of very many corners that are not convex are fans: they may cover more than they do")
    }
    a.meshes.push(g);
    a.parts.push(Part { name: String::new(), bodies: vec![Body { mesh: 0, mats: vec![Some(0)], skin: None, blends: vec![] }], ..Default::default() });
    Ok(a)
}
/// A number of a property; of a list its length.
fn value(src: &mut From_, p: &Prop) -> Result<f64> {
    let Some(t) = p.list else { return src.number(p.ty) };
    let n = src.number(t)?;
    ensure!((0.0..=1e6).contains(&n) && n as usize <= src.left(), "a list of {n}");
    for _ in 0..n as usize {
        src.number(p.ty)?;
    }
    Ok(n)
}
