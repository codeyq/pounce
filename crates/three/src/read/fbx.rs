//! FBX, binary (versions 7.0 to 7.7, of either byte order) and text: meshes, the hierarchy with its pivots, cameras, lights, skins (dual quaternions too), shapes that are blended, the first animation, Phong
//! materials and their pictures. The format has no published description; the binary records are as the Blender Foundation described them (FBX binary file format
//! specification, 2013), the composition of a transform as Autodesk's documentation of FbxNode gives it, what is handed down of scales, what the numbers of cameras mean
//! and of keys (`curve`) as ufbx reads it (Samuli Raivio, MIT).
use super::bytes::{Bytes, f32s, f64s, i32s};
use super::curve::{self, Beyond, Curve, Curves};
use super::*;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Debug)]
enum Val {
    Int(i64),
    Num(f64),
    Nums(Vec<f64>),
    Ints(Vec<i64>),
    Text(String),
    Raw(Vec<u8>),
}
impl Val {
    fn num(&self) -> Option<f64> {
        match self {
            Val::Int(i) => Some(*i as f64),
            Val::Num(v) => Some(*v).filter(|v| v.is_finite()),
            _ => None,
        }
    }
    fn int(&self) -> Option<i64> {
        match self {
            Val::Int(i) => Some(*i),
            Val::Num(v) => Some(*v as i64),
            _ => None,
        }
    }
    fn text(&self) -> &str {
        if let Val::Text(s) = self { s } else { "" }
    }
}
#[derive(Clone, Debug, Default)]
struct Node {
    name: String,
    vals: Vec<Val>,
    kids: Vec<Node>,
}
impl Node {
    fn kid(&self, n: &str) -> Option<&Node> {
        self.kids.iter().find(|k| k.name == n)
    }
    fn nums(&self) -> Vec<f64> {
        // (text files write them one by one, or in a part of their own)
        if let Some(a) = self.kid("a") {
            return a.nums();
        }
        match self.vals.as_slice() {
            [Val::Nums(v)] => v.clone(),
            [Val::Ints(v)] => v.iter().map(|x| *x as f64).collect(),
            v => v.iter().filter_map(Val::num).collect(),
        }
    }
    fn ints(&self) -> Vec<i64> {
        if let Some(a) = self.kid("a") {
            return a.ints();
        }
        match self.vals.as_slice() {
            [Val::Ints(v)] => v.clone(),
            [Val::Nums(v)] => v.iter().map(|x| *x as i64).collect(),
            v => v.iter().filter_map(Val::int).collect(),
        }
    }
    fn list(&self, n: &str) -> Vec<f64> {
        self.kid(n).map(|k| k.nums()).unwrap_or_default()
    }
    fn lists(&self, n: &str) -> Vec<i64> {
        self.kid(n).map(|k| k.ints()).unwrap_or_default()
    }
    fn word(&self, n: &str) -> &str {
        self.kid(n).and_then(|k| k.vals.first()).map_or("", |v| v.text())
    }
}
const NODES: usize = 2_000_000;
struct Reader<'a> {
    r: Bytes<'a>,
    wide: bool,
    /// The bytes of every number the other way round (the byte after the 0x1a of its head is not 0: as ufbx reads such files).
    big: bool,
    nodes: usize,
    numbers: usize,
}
impl Reader<'_> {
    /// The bytes of a number, the lowest first.
    fn num<const N: usize>(&mut self) -> Result<[u8; N]> {
        let mut a = self.r.array::<N>()?;
        if self.big {
            a.reverse()
        }
        Ok(a)
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.num()?))
    }
    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.num()?))
    }
    fn node(&mut self, deep: usize) -> Result<Option<Node>> {
        ensure!(deep < 64, "records lie in one another too deep");
        self.nodes += 1;
        ensure!(self.nodes <= NODES, "more than {NODES} records");
        let (end, count, _) =
            if self.wide { (self.u64()?, self.u64()?, self.u64()?) } else { (self.u32()? as u64, self.u32()? as u64, self.u32()? as u64) };
        let n = self.r.u8()? as usize;
        let name = String::from_utf8_lossy(self.r.take(n)?).into_owned();
        if end == 0 {
            return Ok(None);
        }
        let end = usize::try_from(end)?;
        ensure!(end <= self.r.b.len() && end >= self.r.at, "a record ends outside of the file");
        ensure!(count as usize <= end - self.r.at, "a record has more values than bytes");
        let mut out = Node { name, ..Default::default() };
        for _ in 0..count {
            out.vals.push(self.val()?);
            ensure!(self.r.at <= end, "values of a record reach beyond it")
        }
        while self.r.at < end {
            match self.node(deep + 1)? {
                Some(k) => {
                    ensure!(self.r.at <= end, "a record reaches beyond the one it lies in");
                    out.kids.push(k)
                }
                None => break,
            }
        }
        self.r.at = end;
        Ok(Some(out))
    }
    fn val(&mut self) -> Result<Val> {
        Ok(match self.r.u8()? {
            b'Y' => Val::Int(i16::from_le_bytes(self.num()?) as i64),
            b'C' | b'B' => Val::Int(self.r.u8()? as i64),
            b'I' => Val::Int(i32::from_le_bytes(self.num()?) as i64),
            b'L' => Val::Int(i64::from_le_bytes(self.num()?)),
            b'F' => Val::Num(f32::from_le_bytes(self.num()?) as f64),
            b'D' => Val::Num(f64::from_le_bytes(self.num()?)),
            b'S' => {
                let n = self.u32()? as usize;
                Val::Text(String::from_utf8_lossy(self.r.take(n)?).into_owned())
            }
            b'R' => {
                let n = self.u32()? as usize;
                Val::Raw(self.r.take(n)?.to_vec())
            }
            t @ (b'f' | b'd' | b'l' | b'i' | b'b' | b'c') => {
                let (n, how, len) = (self.u32()? as usize, self.u32()?, self.u32()? as usize);
                let r = &mut self.r;
                let each = match t {
                    b'f' | b'i' => 4,
                    b'd' | b'l' => 8,
                    _ => 1,
                };
                self.numbers = self.numbers.saturating_add(n);
                ensure!(self.numbers <= SAMPLES * 2, "more than {} numbers", SAMPLES * 2);
                let raw;
                let b: &[u8] = if how == 1 {
                    let z = r.take(len)?;
                    // a zlib stream (RFC 1950): two bytes before what is packed
                    raw = pn_base::zip::unpacked(z.get(2..).context("a list that is packed wrong")?, n * each)?;
                    &raw
                } else {
                    ensure!(how == 0, "a list that is packed in an unknown way");
                    r.take(n * each)?
                };
                ensure!(b.len() == n * each, "a list is shorter than it says");
                let turned: Vec<u8>;
                let b = if self.big && each > 1 {
                    turned = b.chunks_exact(each).flat_map(|c| c.iter().rev().copied()).collect();
                    &turned[..]
                } else {
                    b
                };
                match t {
                    b'f' => Val::Nums(f32s(b).into_iter().map(f64::from).collect()),
                    b'd' => Val::Nums(f64s(b)),
                    b'i' => Val::Ints(i32s(b).into_iter().map(i64::from).collect()),
                    b'l' => Val::Ints(b.chunks_exact(8).map(|c| i64::from_le_bytes(c.try_into().unwrap_or_default())).collect()),
                    _ => Val::Ints(b.iter().map(|v| *v as i64).collect()),
                }
            }
            t => bail!("a value of type {t}"),
        })
    }
}
fn binary(b: &[u8]) -> Result<Vec<Node>> {
    let mut r = Bytes::new(b);
    r.take(22)?;
    let big = r.u8()? != 0;
    let mut r = Reader { r, wide: false, big, nodes: 0, numbers: 0 };
    let v = r.u32()?;
    ensure!((7000..8000).contains(&v), "version {}.{} of FBX: 7.0 and later are read", v / 1000, v / 100 % 10);
    r.wide = v >= 7500;
    let mut out = vec![];
    while r.r.left() > 13 {
        match r.node(0)? {
            Some(n) => out.push(n),
            None => break,
        }
    }
    Ok(out)
}
fn text(b: &[u8]) -> Result<Vec<Node>> {
    let s = String::from_utf8_lossy(b);
    let b = s.as_bytes();
    let mut at = 0;
    let mut stack: Vec<Node> = vec![Node::default()];
    let (mut nodes, mut vals) = (0usize, 0usize);
    let skip = |at: &mut usize| {
        while let Some(c) = b.get(*at) {
            match c {
                b' ' | b'\t' | b'\r' | b'\n' => *at += 1,
                b';' => {
                    while b.get(*at).is_some_and(|c| *c != b'\n') {
                        *at += 1
                    }
                }
                _ => break,
            }
        }
    };
    loop {
        skip(&mut at);
        let Some(c) = b.get(at).copied() else { break };
        if c == b'}' {
            at += 1;
            ensure!(stack.len() > 1, "a bracket closes what is not open");
            if let Some(n) = stack.pop()
                && let Some(up) = stack.last_mut()
            {
                up.kids.push(n)
            }
            continue;
        }
        // a name and a colon
        let from = at;
        while b.get(at).is_some_and(|c| !matches!(c, b':' | b'\n' | b'{' | b'}')) {
            at += 1
        }
        if b.get(at) != Some(&b':') {
            // (versions before 7 break their lists)
            ensure!(!s.contains("FBXVersion: 6"), "version 6 of FBX: 7.0 and later are read");
            bail!("a name without a colon at byte {from}")
        }
        let mut n = Node { name: String::from_utf8_lossy(&b[from..at]).trim().to_string(), ..Default::default() };
        at += 1;
        nodes += 1;
        ensure!(nodes <= NODES, "more than {NODES} records");
        // values until the end of the line; a comma goes on
        let mut open = false;
        loop {
            while b.get(at).is_some_and(|c| matches!(c, b' ' | b'\t' | b'\r')) {
                at += 1
            }
            match b.get(at).copied() {
                None | Some(b'\n') | Some(b';') => {
                    // (a list may begin on the line after its colon: names never begin with a number)
                    let mut k = at;
                    skip(&mut k);
                    if n.vals.is_empty() && b.get(k).is_some_and(|c| c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.')) {
                        at = k;
                        continue;
                    }
                    break;
                }
                Some(b'}') => break,
                Some(b'{') => {
                    at += 1;
                    open = true;
                    break;
                }
                Some(b',') => {
                    at += 1;
                    skip(&mut at)
                }
                Some(b'"') => {
                    let from = at + 1;
                    at = from;
                    while b.get(at).is_some_and(|c| *c != b'"') {
                        at += 1
                    }
                    ensure!(at < b.len(), "a text does not end");
                    n.vals.push(Val::Text(String::from_utf8_lossy(&b[from..at]).into_owned()));
                    at += 1
                }
                Some(_) => {
                    let from = at;
                    while b.get(at).is_some_and(|c| !matches!(c, b',' | b'\n' | b'\r' | b'{' | b'}' | b' ' | b'\t')) {
                        at += 1
                    }
                    ensure!(at > from, "a value is missing");
                    let w = &s[from..at];
                    vals += 1;
                    ensure!(vals <= SAMPLES * 2, "more than {} numbers", SAMPLES * 2);
                    if !w.starts_with('*') {
                        n.vals.push(match (w.parse::<i64>(), w.parse::<f64>()) {
                            (Ok(i), _) => Val::Int(i),
                            (_, Ok(v)) => Val::Num(v),
                            _ => Val::Text(w.to_string()),
                        })
                    }
                }
            }
        }
        if open {
            ensure!(stack.len() < 64, "records lie in one another too deep");
            stack.push(n)
        } else if let Some(up) = stack.last_mut() {
            up.kids.push(n)
        }
    }
    ensure!(stack.len() == 1, "a record does not end");
    Ok(stack.pop().map(|n| n.kids).unwrap_or_default())
}
/// Properties of an object: those of `Properties70`.
fn props(n: &Node) -> HashMap<String, Vec<Val>> {
    let mut out = HashMap::new();
    for p in n.kid("Properties70").into_iter().flat_map(|k| &k.kids) {
        if let Some(name) = p.vals.first() {
            out.insert(name.text().to_string(), p.vals.get(4..).unwrap_or(&[]).to_vec());
        }
    }
    // (versions before 7)
    for p in n.kid("Properties60").into_iter().flat_map(|k| &k.kids) {
        if let Some(name) = p.vals.first() {
            out.insert(name.text().to_string(), p.vals.get(3..).unwrap_or(&[]).to_vec());
        }
    }
    out
}
type Props = HashMap<String, Vec<Val>>;
fn get(p: &Props, k: &str, def: f64) -> f64 {
    p.get(k).and_then(|v| v.first()).and_then(Val::num).unwrap_or(def)
}
fn get3(p: &Props, k: &str, def: V) -> V {
    match p.get(k).map(|v| v.iter().filter_map(Val::num).collect::<Vec<_>>()) {
        Some(v) if v.len() >= 3 => v3(&v),
        _ => def,
    }
}
const ORDERS: [[u8; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 2, 0], [1, 0, 2], [2, 0, 1], [2, 1, 0]];
/// Ticks of a second.
const SECOND: f64 = 46_186_158_000.0;
/// A curve and what lies beyond its keys. `text`: the file is one, and of what version: from 7.2 on their slopes and weights are written as the bits of floats.
fn curve_of(n: &Node, bits: bool) -> Option<Curve> {
    let times: Vec<f64> = n.lists("KeyTime").iter().map(|t| *t as f64 / SECOND).collect();
    if times.len() > 1_000_000 {
        return None;
    }
    let (flags, counts) = (n.lists("KeyAttrFlags"), n.lists("KeyAttrRefCount"));
    let data: Vec<f32> = if bits { n.lists("KeyAttrDataFloat").iter().map(|v| f32::from_bits(*v as u32)).collect() } else { n.list("KeyAttrDataFloat").iter().map(|v| *v as f32).collect() };
    let mut written: Vec<curve::Written> = vec![];
    for (i, f) in flags.iter().enumerate() {
        let d = std::array::from_fn(|k| data.get(i * 4 + k).copied().unwrap_or(0.0));
        let many = counts.get(i).copied().unwrap_or(1).clamp(0, (times.len() - written.len().min(times.len())) as i64);
        // (without slopes it is straight)
        let f = if f & 8 != 0 && data.len() < i * 4 + 2 { 4 } else { *f as u32 };
        written.resize(written.len() + many as usize, (f, d))
    }
    let mut c = Curve::new(&times, &n.list("KeyValueFloat"), &written)?;
    let beyond = |name: &str| -> Beyond {
        let Some(x) = n.kid(name) else { return Beyond::Stands };
        let kind = match x.kid("Type").and_then(|t| t.vals.first()) {
            Some(Val::Text(t)) => t.bytes().next().unwrap_or(0),
            Some(v) => v.int().unwrap_or(0) as u8,
            None => 0,
        };
        let most = x.kid("Repetition").and_then(|t| t.vals.first()).and_then(Val::int).and_then(|v| u32::try_from(v).ok());
        match kind {
            b'K' => Beyond::Straight,
            b'R' => Beyond::Again(most),
            b'M' => Beyond::Mirrored(most),
            b'A' => Beyond::Onward(most),
            _ => Beyond::Stands,
        }
    };
    (c.before, c.behind) = (beyond("Pre-Extrapolation"), beyond("Post-Extrapolation"));
    Some(c)
}
pub fn read(b: &[u8], dir: Option<&Path>) -> Result<Asset> {
    let is_text = !b.starts_with(b"Kaydara FBX Binary");
    let top = if is_text { text(b)? } else { binary(b)? };
    let root = Node { kids: top, ..Default::default() };
    let version = root.kid("FBXHeaderExtension").and_then(|h| h.kid("FBXVersion")).and_then(|v| v.vals.first()).and_then(Val::int).unwrap_or(7400);
    ensure!(version >= 7000, "version {}.{} of FBX: 7.0 and later are read", version / 1000, version / 100 % 10);
    let objects = root.kid("Objects").context("there are no objects in it")?;
    let bits = is_text && version >= 7200;
    // (Blender writes how much of a shape every place has where others write the shapes between)
    let blender = !is_text && root.kid("FBXHeaderExtension").and_then(|h| h.kid("Creator")).or(root.kid("Creator")).and_then(|c| c.vals.first()).is_some_and(|c| c.text().starts_with("Blender (stable FBX IO)"));
    let settings = root.kid("GlobalSettings").map(props).unwrap_or_default();
    // what is not written of an object is as the templates of the file say
    let mut templates: HashMap<String, Props> = HashMap::new();
    for t in root.kid("Definitions").into_iter().flat_map(|d| &d.kids).filter(|k| k.name == "ObjectType") {
        let of = t.vals.first().map_or("", |v| v.text()).to_string();
        for p in t.kids.iter().filter(|k| k.name == "PropertyTemplate") {
            let kind = p.vals.first().map_or("", |v| v.text());
            templates.entry(format!("{of} {kind}")).or_insert_with(|| props(p));
        }
    }
    let defaults = |n: &Node, kind: &str| -> Props {
        let mut p = templates.get(&format!("{} {kind}", n.name)).cloned().unwrap_or_default();
        p.extend(props(n));
        p
    };
    let mut a = Asset { turn: if get(&settings, "UpAxis", 1.0) == 2.0 { Z_UP } else { Y_UP }, metres: get(&settings, "UnitScaleFactor", 1.0) * 0.01, surfaces: vec![Surface::default()], ..Default::default() };
    // objects by their numbers
    struct Thing<'a> {
        n: &'a Node,
        name: String,
        class: String,
    }
    let mut things: HashMap<i64, Thing> = HashMap::new();
    let mut order: Vec<i64> = vec![];
    for n in &objects.kids {
        let Some(id) = n.vals.first().and_then(Val::int) else { continue };
        let name = n.vals.get(1).map_or("", |v| v.text());
        // "name\0\x01class" or "class::name"
        let name = name.split('\0').next().unwrap_or("");
        let name = name.rsplit("::").next().unwrap_or("").to_string();
        let class = n.vals.get(2).map_or("", |v| v.text()).to_string();
        order.push(id);
        things.insert(id, Thing { n, name, class });
    }
    ensure!(order.len() <= PARTS * 20, "too many objects");
    // what hangs on what: (child, name of the property) by parents and the other way
    let mut kids: HashMap<i64, Vec<(i64, String)>> = HashMap::new();
    let mut ups: HashMap<i64, Vec<(i64, String)>> = HashMap::new();
    for c in root.kid("Connections").into_iter().flat_map(|k| &k.kids) {
        let v = &c.vals;
        let (Some(x), Some(y)) = (v.get(1).and_then(Val::int), v.get(2).and_then(Val::int)) else { continue };
        let what = v.get(3).map_or(String::new(), |t| t.text().to_string());
        kids.entry(y).or_default().push((x, what.clone()));
        ups.entry(x).or_default().push((y, what))
    }
    let under = |id: i64, kind: &str| -> Vec<(i64, String)> { kids.get(&id).into_iter().flatten().filter(|k| things.get(&k.0).is_some_and(|t| t.n.name == kind)).cloned().collect() };
    // pictures
    let mut pictures: HashMap<i64, Option<usize>> = HashMap::new();
    // names of the first sets of texture places of meshes; pictures that name another lie by a second one
    let firsts: std::collections::HashSet<&str> = objects.kids.iter().filter(|k| k.name == "Geometry").filter_map(|g| g.kid("LayerElementUV")).map(|l| l.word("Name")).collect();
    let mut seconds: std::collections::HashSet<String> = Default::default();
    let mut surfaces: HashMap<i64, usize> = HashMap::new();
    for id in order.iter().filter(|i| things[i].n.name == "Material").take(4096) {
        let p = props(things[id].n);
        let k = get(&p, "DiffuseFactor", 1.0);
        let c = get3(&p, "DiffuseColor", get3(&p, "Diffuse", [0.8; 3]));
        let e = get(&p, "EmissiveFactor", 1.0);
        let glow = get3(&p, "EmissiveColor", get3(&p, "Emissive", [0.0; 3]));
        let shine = get(&p, "ShininessExponent", get(&p, "Shininess", 20.0)).clamp(0.0, 1e6);
        let clear = if p.contains_key("Opacity") { 1.0 - get(&p, "Opacity", 1.0) } else { get(&p, "TransparencyFactor", 0.0) * get3(&p, "TransparentColor", [1.0; 3])[0] };
        let mut s = Surface {
            name: things[id].name.clone(),
            color: [c[0] * k, c[1] * k, c[2] * k, (1.0 - clear).clamp(0.0, 1.0)],
            glow: scaled(glow, e),
            rough: (2.0 / (shine + 2.0)).powf(0.25),
            metal: if p.contains_key("ReflectionFactor") { get(&p, "ReflectionFactor", 0.0).clamp(0.0, 1.0) } else { 0.0 },
            ..Default::default()
        };
        for (t, what) in under(*id, "Texture") {
            let slot = match what.as_str() {
                "DiffuseColor" | "Diffuse" => COLOR,
                "NormalMap" => NORMAL,
                "Bump" => HEIGHT,
                "EmissiveColor" => GLOW,
                "TransparentColor" | "TransparencyFactor" => COVER,
                "ShininessExponent" => ROUGH,
                "ReflectionFactor" => METAL,
                _ => continue,
            };
            let file = *pictures.entry(t).or_insert_with(|| {
                let n = things[&t].n;
                let video = under(t, "Video").first().map(|v| things[&v.0].n);
                let inside = video.and_then(|v| v.kid("Content")).and_then(|c| match c.vals.first() {
                    Some(Val::Raw(b)) if !b.is_empty() => Some(Source::Bytes(Arc::new(b.clone()))),
                    Some(Val::Text(s)) if !s.is_empty() => bytes::base64(s).ok().map(|b| Source::Bytes(Arc::new(b))),
                    _ => None,
                });
                let names = [n.word("RelativeFilename"), n.word("FileName"), video.map_or("", |v| v.word("RelativeFilename"))];
                let src = inside.or_else(|| names.iter().find_map(|f| beside(dir, f)).map(Source::File));
                if src.is_none() {
                    a.note(format!("the picture '{}' is not there", names[0]))
                }
                src.map(|s| {
                    a.pictures.push(s);
                    a.pictures.len() - 1
                })
            });
            let Some(file) = file else { continue };
            let mut x = Tex::of(file);
            let set = props(things[&t].n).get("UVSet").and_then(|v| v.first()).map(|v| v.text().to_string()).unwrap_or_default();
            if !set.is_empty() && set != "default" && !firsts.contains(set.as_str()) {
                x.second = true;
                seconds.insert(set);
                if seconds.len() > 1 {
                    a.note("pictures lie by more than two sets of texture places: the second one stands for the others")
                }
            }
            if matches!(slot, HEIGHT | COVER | ROUGH | METAL) {
                x.channel = 1
            }
            match slot {
                COLOR => s.color[..3].copy_from_slice(&[1.0; 3]),
                HEIGHT => s.bump = get(&p, "BumpFactor", 1.0),
                GLOW if s.glow == [0.0; 3] => s.glow = [1.0; 3],
                COVER => {
                    // (as its alpha; a picture that is also the colour brings its own)
                    s.color[3] = 1.0;
                    x.channel = 4
                }
                _ => {}
            }
            s.pictures[slot] = Some(x)
        }
        a.surfaces.push(s);
        surfaces.insert(*id, a.surfaces.len() - 1);
    }
    // meshes
    let mut meshes: HashMap<i64, usize> = HashMap::new();
    let mut shape_at: HashMap<(usize, i64), usize> = HashMap::new();
    let mut work = EARS;
    let mut corners = 0;
    for id in order.iter().filter(|i| things[i].n.name == "Geometry" && things[i].class == "Mesh") {
        let n = things[id].n;
        let pts = n.list("Vertices");
        let index = n.lists("PolygonVertexIndex");
        ensure!(pts.len() / 3 <= PLACES && index.len() <= CORNERS, "more than {} triangles", CORNERS / 3);
        let mut g = Geometry { places: pts.chunks_exact(3).map(|c| [c[0] as f32, c[1] as f32, c[2] as f32]).collect(), crease: 45.0, ..Default::default() };
        let count = g.places.len();
        struct Layer {
            v: Vec<f64>,
            index: Vec<i64>,
            by: u8,
        }
        let layer_of = |l: &Node, values: &str, idx: &str| -> Option<Layer> {
            let by = match l.word("MappingInformationType") {
                "ByPolygonVertex" => 1,
                "ByPolygon" => 2,
                "AllSame" => 3,
                _ => 0,
            };
            Some(Layer { v: l.list(values), index: if l.word("ReferenceInformationType") == "Direct" { vec![] } else { l.lists(idx) }, by })
        };
        let layer = |name: &str, values: &str, idx: &str| -> Option<Layer> { layer_of(n.kid(name)?, values, idx) };
        let (nrm, uv, col) = (layer("LayerElementNormal", "Normals", "NormalsIndex"), layer("LayerElementUV", "UV", "UVIndex"), layer("LayerElementColor", "Colors", "ColorIndex"));
        // the set of texture places that pictures name beside the first one
        let uv2 = n.kids.iter().filter(|k| k.name == "LayerElementUV").skip(1).find(|k| seconds.contains(k.word("Name"))).and_then(|l| layer_of(l, "UV", "UVIndex"));
        let mats = n.kid("LayerElementMaterial").map(|l| (l.word("MappingInformationType") == "ByPolygon", l.lists("Materials")));
        let of = |l: &Option<Layer>, w: usize, place: usize, corner: usize, face: usize| -> Option<Vec<f64>> {
            let l = l.as_ref()?;
            let k = match l.by {
                0 => place,
                1 => corner,
                2 => face,
                _ => 0,
            };
            let k = if l.index.is_empty() { k } else { usize::try_from(*l.index.get(k)?).ok()? };
            l.v.get(k.checked_mul(w)?..k.checked_mul(w)? + w).map(|v| v.to_vec())
        };
        let (mut from, mut face) = (0, 0);
        for at in 0..index.len() {
            if index[at] >= 0 {
                continue;
            }
            let poly: Vec<usize> = index[from..=at].iter().map(|i| if *i < 0 { !*i } else { *i } as usize).collect();
            ensure!(poly.iter().all(|i| *i < count), "a face of '{}' names a place that is not there", things[id].name);
            let (tris, fine) = fan_within(poly.len(), |k| g.places[poly[k]].map(f64::from), &mut work);
            if !fine {
                a.note("faces of very many corners that are not convex are fans: they may cover more than they do")
            }
            for t in tris {
                corners += 3;
                ensure!(corners <= CORNERS, "more than {} triangles", CORNERS / 3);
                for k in t {
                    let (place, corner) = (poly[k], from + k);
                    g.corners.push(Corner {
                        place: place as u32,
                        normal: of(&nrm, 3, place, corner, face).map(|v| [v[0] as f32, v[1] as f32, v[2] as f32]).filter(|v| *v != [0.0; 3]),
                        uv: of(&uv, 2, place, corner, face).map_or([0.0; 2], |v| [v[0] as f32, 1.0 - v[1] as f32]),
                        uv2: of(&uv2, 2, place, corner, face).map_or([0.0; 2], |v| [v[0] as f32, 1.0 - v[1] as f32]),
                        color: of(&col, 4, place, corner, face).map_or(WHITE, |c| code([c[0], c[1], c[2], c[3]])),
                    })
                }
                let m = mats.as_ref().and_then(|(by, m)| m.get(if *by { face } else { 0 })).copied().unwrap_or(0);
                g.mats.push(m.clamp(0, 4095) as u32)
            }
            from = at + 1;
            face += 1
        }
        a.meshes.push(g);
        meshes.insert(*id, a.meshes.len() - 1);
    }
    // curves of the first stack
    let stacks: Vec<i64> = order.iter().copied().filter(|i| things[i].n.name == "AnimationStack").collect();
    if stacks.len() > 1 {
        a.note(format!("it has {} animations: the first is shown", stacks.len()))
    }
    if let Some(s) = stacks.first() {
        let p = defaults(things[s].n, "FbxAnimStack");
        a.until = get(&p, "LocalStop", get(&p, "ReferenceStop", 0.0)) / SECOND;
        a.begin = (get(&p, "LocalStart", get(&p, "ReferenceStart", 0.0)) / SECOND).clamp(0.0, 1e6);
        let layers = under(*s, "AnimationLayer").into_iter().filter(|l| !under(l.0, "AnimationCurveNode").is_empty()).count();
        if layers > 1 {
            a.note(format!("its animation has {layers} layers: the first is shown"))
        }
    }
    let layer = stacks.first().and_then(|s| under(*s, "AnimationLayer").first().map(|l| l.0)).or_else(|| order.iter().copied().find(|i| things[i].n.name == "AnimationLayer"));
    let mut moved: HashMap<(i64, String), Track> = HashMap::new();
    let mut samples = 0;
    for (node, _) in layer.map(|l| under(l, "AnimationCurveNode")).unwrap_or_default() {
        let p = props(things[&node].n);
        let mut c: [Option<Curve>; 3] = [None, None, None];
        for (k, what) in under(node, "AnimationCurve") {
            let i = match what.as_str() {
                "d|X" => 0,
                "d|Y" => 1,
                "d|Z" => 2,
                // (what has one number)
                _ => 0,
            };
            let n = things[&k].n;
            samples += n.kid("KeyTime").map_or(0, |t| t.ints().len());
            ensure!(samples <= SAMPLES, "more than {SAMPLES} numbers of animation");
            c[i] = curve_of(n, bits)
        }
        if c.iter().all(Option::is_none) {
            continue;
        }
        let first = p.iter().filter(|x| x.0.starts_with("d|")).find_map(|x| x.1.first().and_then(Val::num)).unwrap_or(0.0);
        let def = [get(&p, "d|X", first), get(&p, "d|Y", 0.0), get(&p, "d|Z", 0.0)];
        let t: Track = Curves(c.into_iter().zip(def).collect()).into();
        for (up, what) in ups.get(&node).into_iter().flatten().filter(|u| !u.1.is_empty()) {
            moved.insert((*up, what.clone()), t.clone());
        }
    }
    // the hierarchy
    let models: Vec<i64> = order.iter().copied().filter(|i| things[i].n.name == "Model").collect();
    ensure!(models.len() <= PARTS, "more than {PARTS} parts");
    let part_of: HashMap<i64, usize> = models.iter().enumerate().map(|(i, m)| (*m, i)).collect();
    let mut more: Vec<Part> = vec![];
    let nodes: HashMap<i64, Props> = models.iter().map(|id| (*id, defaults(things[id].n, "FbxNode"))).collect();
    // (RSrs where a file says nothing)
    let handed = |p: &Props| match get(p, "InheritType", 1.0) as i64 {
        0 => Handed::Along,
        2 => Handed::Past,
        _ => Handed::Down,
    };
    let some_scales = nodes.values().any(|p| handed(p) != Handed::Down);
    for id in &models {
        let t = &things[id];
        let p = &nodes[id];
        // (where they are switched off, or are there for the limits of turns alone, turns have no order and nothing before and behind them: Autodesk's
        // FbxNode, RotationActive and RotationSpaceForLimitOnly)
        let turns = get(p, "RotationActive", 1.0) != 0.0 && get(p, "RotationSpaceForLimitOnly", 0.0) == 0.0;
        let order = ORDERS[if turns { (get(p, "RotationOrder", 0.0) as usize).min(5) } else { 0 }];
        let mv = |k: &str| if turns || !matches!(k, "PreRotation" | "PostRotation") { get3(p, k, [0.0; 3]) } else { [0.0; 3] };
        let neg = |v: V| v.map(|x| -x);
        let key = |k: &str| moved.get(&(*id, k.to_string())).cloned();
        let turn = get3(p, "Lcl Rotation", [0.0; 3]);
        let mut steps = vec![
            key("Lcl Translation").map_or(Step::Move(mv("Lcl Translation")), Step::Moves),
            Step::Move(mv("RotationOffset")),
            Step::Move(mv("RotationPivot")),
            Step::Turn(mv("PreRotation"), [0, 1, 2]),
            key("Lcl Rotation").map_or(Step::Turn(turn, order), |t| Step::Turns(t, order)),
            Step::Back(Box::new(Step::Turn(mv("PostRotation"), [0, 1, 2]))),
            Step::Move(neg(mv("RotationPivot"))),
            Step::Move(mv("ScalingOffset")),
            Step::Move(mv("ScalingPivot")),
            key("Lcl Scaling").map_or(Step::Scale(get3(p, "Lcl Scaling", [1.0; 3])), Step::Scales),
            Step::Move(neg(mv("ScalingPivot"))),
        ];
        let scales = some_scales.then(|| Box::new(Scales { how: handed(p), turn: steps[3..6].to_vec(), scale: steps[9].clone() }));
        steps.retain(|s| !matches!(s, Step::Move(v) | Step::Turn(v, _) if *v == [0.0; 3]) && *s != Step::Scale([1.0; 3]));
        steps.retain(|s| !matches!(s, Step::Back(b) if matches!(&**b, Step::Turn(v, _) if *v == [0.0; 3])));
        let parent = ups.get(id).into_iter().flatten().find_map(|u| part_of.get(&u.0)).copied();
        let hidden = p.contains_key("Visibility") && get(p, "Visibility", 1.0) == 0.0;
        if moved.get(&(*id, "Visibility".to_string())).and_then(|t| t.curves.as_ref()).is_some_and(|c| c.0.iter().filter_map(|x| x.0.as_ref()).any(Curve::moves)) {
            a.note("what is seen and what is not over time is not read")
        }
        let me = part_of[id];
        let mut part = Part { name: t.name.clone(), parent, steps, hidden, scales, ..Default::default() };
        let geometric = M34::moved(mv("GeometricTranslation")).mul(&euler(mv("GeometricRotation"), [0, 1, 2])).mul(&M34::scaled(get3(p, "GeometricScaling", [1.0; 3])));
        let mats: Vec<Option<usize>> = under(*id, "Material").iter().map(|m| surfaces.get(&m.0).copied()).collect();
        let mats = if mats.is_empty() { vec![Some(0)] } else { mats };
        let mut bodies = vec![];
        for (gid, _) in under(*id, "Geometry") {
            let Some(mesh) = meshes.get(&gid).copied() else { continue };
            let (mut skin, mut blends) = (None, vec![]);
            for (d, _) in under(gid, "Deformer") {
                if things[&d].class == "BlendShape" {
                    let channels = under(d, "Deformer").into_iter().map(|c| c.0).filter(|c| things[c].class == "BlendShapeChannel");
                    for c in channels.take(4096) {
                        let n = things[&c].n;
                        let p = props(n);
                        let mut shapes = vec![];
                        let full = n.list("FullWeights");
                        for (i, (s, _)) in under(c, "Geometry").into_iter().filter(|s| things[&s.0].class == "Shape").enumerate().take(1024) {
                            let at = match shape_at.get(&(mesh, s)) {
                                Some(i) => *i,
                                None => {
                                    let n = things[&s].n;
                                    let (which, d, r) = (n.lists("Indexes"), n.list("Vertices"), n.list("Normals"));
                                    samples += d.len() + r.len();
                                    ensure!(samples <= SAMPLES, "more than {SAMPLES} numbers of shapes");
                                    let each = |k: usize| if blender && full.len() == which.len() { full[k] as f32 * 0.01 } else { 1.0 };
                                    let of = |v: &[f64]| which.iter().zip(v.chunks_exact(3)).enumerate().filter_map(|(k, (i, c))| Some((u32::try_from(*i).ok()?, [c[0] as f32, c[1] as f32, c[2] as f32].map(|x| x * each(k))))).filter(|x| x.1 != [0.0; 3]).collect();
                                    let g = &mut a.meshes[mesh];
                                    g.shapes.push(Shape { places: of(&d), normals: of(&r) });
                                    shape_at.insert((mesh, s), g.shapes.len() - 1);
                                    g.shapes.len() - 1
                                }
                            };
                            let whole = if blender { 100.0 } else { full.get(i).copied().filter(|v| v.abs() > 1e-9).unwrap_or(100.0) };
                            shapes.push((whole, at))
                        }
                        shapes.sort_by(|a, b| a.0.total_cmp(&b.0));
                        if !shapes.is_empty() {
                            blends.push(Blend { amount: get(&p, "DeformPercent", n.list("DeformPercent").first().copied().unwrap_or(0.0)), over: moved.get(&(c, "DeformPercent".to_string())).cloned(), shapes })
                        }
                    }
                    continue;
                }
                if things[&d].class != "Skin" {
                    a.note(format!("what moves a mesh by '{}' is not read", things[&d].class));
                    continue;
                }
                // how much of a place is moved by dual quaternions: all of it in such a skin, or as its own number says (BlendWeights, in a skin of both)
                let mut dq = vec![if things[&d].n.word("SkinningType") == "DualQuaternion" { 1.0f32 } else { 0.0 }; a.meshes[mesh].places.len()];
                for (v, x) in things[&d].n.lists("Indexes").iter().zip(things[&d].n.list("BlendWeights")) {
                    if let Some(s) = usize::try_from(*v).ok().and_then(|v| dq.get_mut(v)) {
                        *s = x as f32
                    }
                }
                let mut k = Skin { rest: Some(geometric), ..Default::default() };
                let mut w: Vec<Vec<(u16, f32)>> = vec![vec![]; a.meshes[mesh].places.len()];
                for (c, _) in under(d, "Deformer").into_iter().take(65535) {
                    let n = things[&c].n;
                    let matrix = |k: &str| {
                        let m = n.list(k);
                        if m.len() == 16 { M34::of_columns(&std::array::from_fn(|i| m[i])) } else { M34::ID }
                    };
                    let m = matrix("Transform");
                    let i = k.bones.len() as u16;
                    match under(c, "Model").first().and_then(|m| part_of.get(&m.0)).copied() {
                        Some(bone) => k.bones.push((bone, m.mul(&geometric))),
                        // (without a bone it stays where it was bound)
                        None => k.bones.push((usize::MAX, matrix("TransformLink").mul(&m).mul(&geometric))),
                    }
                    for (v, x) in n.lists("Indexes").iter().zip(n.list("Weights")) {
                        if let Some(l) = usize::try_from(*v).ok().and_then(|v| w.get_mut(v)).filter(|l| l.len() < 64) {
                            l.push((i, x as f32))
                        }
                    }
                }
                if !k.bones.is_empty() {
                    a.meshes[mesh].weights = w
                        .into_iter()
                        .map(|mut l| {
                            l.sort_by(|a, b| b.1.total_cmp(&a.1));
                            std::array::from_fn(|i| l.get(i).copied().unwrap_or((0, 0.0)))
                        })
                        .collect();
                    a.meshes[mesh].dq = if dq.iter().any(|v| *v > 0.0) { dq } else { vec![] };
                    a.skins.push(k);
                    skin = Some(a.skins.len() - 1)
                }
            }
            bodies.push(Body { mesh, mats: mats.clone(), skin, blends })
        }
        if geometric != M34::ID && !bodies.is_empty() && bodies.iter().all(|b| b.skin.is_none()) {
            more.push(Part { name: t.name.clone(), parent: Some(me), steps: vec![Step::Matrix(geometric)], bodies, ..Default::default() })
        } else {
            part.bodies = bodies
        }
        for (at, _) in under(*id, "NodeAttribute") {
            let n = things[&at].n;
            let q = match things[&at].class.as_str() {
                "Camera" => defaults(n, "FbxCamera"),
                "Light" => defaults(n, "FbxLight"),
                _ => continue,
            };
            match things[&at].class.as_str() {
                "Camera" => {
                    let over = |k: &str| moved.get(&(at, k.to_string()));
                    let own = props(n);
                    // what its angle is of: the focal length, the angle of the height or of the width, as it says; where it says nothing, what it has
                    let has = |k: &str| own.contains_key(k) || over(k).is_some();
                    let how = match q.get("ApertureMode").and_then(|v| v.first()).and_then(Val::int) {
                        Some(m) => m,
                        None if has("FocalLength") && has("FilmHeight") => 3,
                        None if get(&q, "FieldOfViewY", 0.0) > 0.0 && own.contains_key("FieldOfViewY") => 0,
                        None if has("FieldOfView") => 1,
                        None if get(&q, "FocalLength", 0.0) > 0.0 && get(&q, "FilmHeight", 0.0) > 0.0 && has("FocalLength") => 3,
                        None => 1,
                    };
                    let aspect = (get(&q, "AspectHeight", 9.0) / get(&q, "AspectWidth", 16.0).max(1e-6)).clamp(0.05, 20.0);
                    let (wide, tall) = (get(&q, "FilmWidth", 0.0) * 25.4, get(&q, "FilmHeight", 0.0) * 25.4 * get(&q, "FilmSqueezeRatio", 1.0));
                    // the film in the frame: as high as it is, or as wide
                    let fit = match get(&q, "GateFit", 0.0) as i64 {
                        3 if tall > 0.0 && wide > 0.0 => if 1.0 / aspect > wide / tall { 2 } else { 1 },
                        4 if tall > 0.0 && wide > 0.0 => if 1.0 / aspect < wide / tall { 2 } else { 1 },
                        f => f,
                    };
                    let film = if fit == 2 && wide > 0.0 { wide * aspect } else { tall };
                    let by_width = |a: f64| (2.0 * ((a.clamp(0.1, 175.0).to_radians() * 0.5).tan() * aspect).atan()).to_degrees();
                    let (prop, to): (&str, Box<dyn Fn(f64) -> f64>) = match how {
                        0 => ("FieldOfViewY", Box::new(|a| a)),
                        2 => ("FieldOfView", Box::new(|a| a)),
                        3 if film > 0.0 => ("FocalLength", Box::new(move |f| fov_of(f, film))),
                        _ => ("FieldOfView", Box::new(by_width)),
                    };
                    let fov = to(get(&q, prop, 40.0)).clamp(0.1, 175.0);
                    // (what its angle follows from is no straight line: as many samples as a picture sees)
                    let fovs = over(prop).and_then(|t| {
                        let (a, b) = (t.curves.as_ref()?.start(), t.end());
                        let n = (((b - a) * 120.0).ceil() as usize).clamp(1, 1 << 18);
                        let times: Vec<f64> = (0..=n).map(|i| a + (b - a) * i as f64 / n as f64).collect();
                        let values = times.iter().map(|x| to(t.at(*x, false)[0]).clamp(0.1, 175.0)).collect();
                        Track::new(times, values, 1, How::Linear)
                    });
                    if ["FilmWidth", "FilmHeight", "FilmOffsetX", "FilmOffsetY"].iter().any(|k| over(k).is_some()) {
                        a.note("a camera's film that changes over time is not read")
                    }
                    let flat = (get(&q, "CameraProjectionType", 0.0) == 1.0).then(|| get(&q, "OrthoZoom", 1.0) * 1000.0);
                    // (inches of the film)
                    let off = |k: &str| if film > 0.0 { get(&q, k, 0.0) * 25.4 / film } else { 0.0 };
                    let lens = Lens { fov, fovs, flat, focus: get(&q, "FocusDistance", 0.0), shift: [-off("FilmOffsetX"), off("FilmOffsetY")], ..Default::default() };
                    // it looks along its x
                    more.push(Part { name: t.name.clone(), parent: Some(me), steps: vec![Step::Turn([0.0, -90.0, 0.0], [0, 1, 2])], camera: Some(lens), hidden, ..Default::default() })
                }
                "Light" => {
                    let c = get3(&q, "Color", [1.0; 3]);
                    let kind = match get(&q, "LightType", 0.0) as i32 {
                        1 => LampKind::Sun,
                        2 => LampKind::Spot,
                        _ => LampKind::Point,
                    };
                    let outer = get(&q, "OuterAngle", get(&q, "Cone angle", 45.0)).clamp(0.1, 179.0);
                    let inner = get(&q, "InnerAngle", get(&q, "HotSpot", 0.0));
                    let lamp = Lamp { kind, color: scaled(c, get(&q, "Intensity", 100.0) / 100.0), cone: outer, soft: (1.0 - inner / outer).clamp(0.0, 1.0), size: 0.0 };
                    // it shines along its -y
                    more.push(Part { name: t.name.clone(), parent: Some(me), steps: vec![Step::Turn([-90.0, 0.0, 0.0], [0, 1, 2])], light: Some(lamp), hidden, ..Default::default() })
                }
                _ => {}
            }
        }
        a.parts.push(part)
    }
    a.parts.extend(more);
    ensure!(a.parts.len() <= PARTS * 2, "more than {} parts", PARTS * 2);
    ensure!(a.parts.iter().any(|p| !p.bodies.is_empty() || p.camera.is_some()), "there is nothing in it that can be seen");
    Ok(a)
}
