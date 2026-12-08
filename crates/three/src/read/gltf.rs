//! glTF 2.0 and GLB (Khronos, glTF 2.0 Specification, 2021): meshes, materials, skins, cameras, lights (KHR_lights_punctual), copies of meshes (EXT_mesh_gpu_instancing), animations of
//! nodes. Compressed geometry (Draco, meshopt) and files on a network are refused in words.
use super::bytes::Bytes;
use super::*;
use serde_json::Value;
use std::sync::Arc;

/// Extensions that are read, or of which what is not drawn is said where a file has it.
const READ: [&str; 17] = [
    "KHR_lights_punctual",
    "KHR_texture_transform",
    "KHR_materials_unlit",
    "KHR_mesh_quantization",
    "KHR_materials_ior",
    "KHR_materials_emissive_strength",
    "EXT_texture_webp",
    "EXT_mesh_gpu_instancing",
    "KHR_materials_specular",
    "KHR_materials_clearcoat",
    "KHR_materials_transmission",
    "KHR_materials_volume",
    "KHR_materials_sheen",
    "KHR_materials_iridescence",
    "KHR_materials_anisotropy",
    "KHR_materials_dispersion",
    "KHR_materials_diffuse_transmission",
];
/// Those that are not, and that say so by themselves, or are no matter of a picture.
const SAID: [&str; 6] = ["KHR_materials_pbrSpecularGlossiness", "KHR_draco_mesh_compression", "EXT_meshopt_compression", "KHR_meshopt_compression", "KHR_xmp", "KHR_xmp_json_ld"];
struct File<'a> {
    j: Value,
    buffers: Vec<std::borrow::Cow<'a, [u8]>>,
    dir: Option<&'a Path>,
    /// Elements of accessors that were read: what is read again and again counts again.
    read: std::cell::Cell<usize>,
}
fn list<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v[k].as_array().map_or(&[], |a| a.as_slice())
}
fn num(v: &Value, k: &str, def: f64) -> f64 {
    v[k].as_f64().filter(|x| x.is_finite()).unwrap_or(def)
}
fn at(v: &Value, k: &str) -> Option<usize> {
    v[k].as_u64().and_then(|x| usize::try_from(x).ok())
}
fn nums(v: &Value, k: &str) -> Vec<f64> {
    list(v, k).iter().map(|x| x.as_f64().filter(|x| x.is_finite()).unwrap_or(0.0)).take(64).collect()
}
fn uri(dir: Option<&Path>, u: &str) -> Result<Source> {
    if let Some(d) = u.strip_prefix("data:") {
        let (head, data) = d.split_once(',').context("a data URI")?;
        ensure!(head.ends_with(";base64"), "a data URI that is not base64");
        return Ok(Source::Bytes(Arc::new(bytes::base64(data)?)));
    }
    ensure!(!u.contains("://"), "'{u}' is not beside the file");
    let u = percent(u);
    Ok(Source::File(beside(dir, &u).with_context(|| format!("'{u}' is not there"))?))
}
fn percent(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        match (b[i], b.get(i + 1).copied().and_then(hex), b.get(i + 2).copied().and_then(hex)) {
            (b'%', Some(x), Some(y)) => {
                out.push((x * 16 + y) as u8);
                i += 3
            }
            (c, ..) => {
                out.push(c);
                i += 1
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
impl File<'_> {
    fn view(&self, i: usize) -> Result<(&[u8], usize)> {
        let v = list(&self.j, "bufferViews").get(i).context("a view that is not there")?;
        ensure!(v["extensions"]["EXT_meshopt_compression"].is_null() && v["extensions"]["KHR_meshopt_compression"].is_null(), "its geometry is compressed (meshopt)");
        let b = self.buffers.get(at(v, "buffer").context("a view of no buffer")?).context("a buffer that is not there")?;
        let s = Bytes::part(b, v["byteOffset"].as_u64().unwrap_or(0), v["byteLength"].as_u64().context("a view without a length")?)?;
        Ok((s, at(v, "byteStride").unwrap_or(0)))
    }
    /// Numbers of an accessor, `wide` of each element.
    fn numbers(&self, i: usize, wide: usize, most: usize) -> Result<Vec<f64>> {
        let a = list(&self.j, "accessors").get(i).context("an accessor that is not there")?;
        let n = at(a, "count").context("an accessor without a count")?;
        let have = match a["type"].as_str().unwrap_or("") {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            "MAT4" => 16,
            t => bail!("an accessor of '{t}'"),
        };
        ensure!(wide <= have, "an accessor of {have} numbers where {wide} are needed");
        ensure!(n <= most, "{n} elements are more than {most}");
        let total = self.read.get().saturating_add(n * have);
        ensure!(total <= SAMPLES * 4, "it reads more than it should");
        self.read.set(total);
        let ty = a["componentType"].as_u64().unwrap_or(0);
        let norm = a["normalized"].as_bool().unwrap_or(false);
        let size = match ty {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            t => bail!("numbers of type {t}"),
        };
        let one = |c: &[u8]| -> f64 {
            let v = match ty {
                5120 => c[0] as i8 as f64,
                5121 => c[0] as f64,
                5122 => i16::from_le_bytes([c[0], c[1]]) as f64,
                5123 => u16::from_le_bytes([c[0], c[1]]) as f64,
                5125 => u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as f64,
                _ => f32::from_le_bytes([c[0], c[1], c[2], c[3]]) as f64,
            };
            match (norm, ty) {
                (true, 5120) => (v / 127.0).max(-1.0),
                (true, 5121) => v / 255.0,
                (true, 5122) => (v / 32767.0).max(-1.0),
                (true, 5123) => v / 65535.0,
                _ => v,
            }
        };
        let mut out = vec![0.0; n * wide];
        let get = |view: usize, off: u64, stride: usize, count: usize, f: &mut dyn FnMut(usize, &[u8])| -> Result<()> {
            let (b, s) = self.view(view)?;
            let each = size * stride;
            let step = if s > 0 { s } else { each };
            ensure!(step >= each && step <= 4096, "elements lie {step} bytes apart");
            let off = usize::try_from(off)?;
            let need = if count == 0 { 0 } else { off.checked_add((count - 1).checked_mul(step).context("a length")?).and_then(|v| v.checked_add(each)).context("a length")? };
            ensure!(need <= b.len(), "an accessor reads outside of its view");
            for k in 0..count {
                f(k, &b[off + k * step..off + k * step + each])
            }
            Ok(())
        };
        if let Some(v) = at(a, "bufferView") {
            get(v, a["byteOffset"].as_u64().unwrap_or(0), have, n, &mut |k, c| {
                for w in 0..wide {
                    out[k * wide + w] = one(&c[w * size..])
                }
            })?
        }
        let s = &a["sparse"];
        if s.is_object() {
            let m = at(s, "count").context("a count")?;
            ensure!(m <= n, "more elements are changed than there are");
            let ity = s["indices"]["componentType"].as_u64().unwrap_or(0);
            let isize = match ity {
                5121 => 1,
                5123 => 2,
                5125 => 4,
                t => bail!("numbers of type {t}"),
            };
            let (b, _) = self.view(at(&s["indices"], "bufferView").context("indices")?)?;
            let off = usize::try_from(s["indices"]["byteOffset"].as_u64().unwrap_or(0))?;
            let b = b.get(off..).context("indices")?;
            ensure!(b.len() >= m * isize, "indices end too early");
            let which: Vec<usize> = (0..m)
                .map(|k| {
                    let c = &b[k * isize..];
                    match isize {
                        1 => c[0] as usize,
                        2 => u16::from_le_bytes([c[0], c[1]]) as usize,
                        _ => u32::from_le_bytes([c[0], c[1], c[2], c[3]]) as usize,
                    }
                })
                .collect();
            get(at(&s["values"], "bufferView").context("values")?, s["values"]["byteOffset"].as_u64().unwrap_or(0), have, m, &mut |k, c| {
                if which[k] < n {
                    for w in 0..wide {
                        out[which[k] * wide + w] = one(&c[w * size..])
                    }
                }
            })?
        }
        Ok(out)
    }
}
fn texture(f: &File, a: &mut Asset, v: &Value, channel: u8) -> Option<Tex> {
    if !v.is_object() {
        return None;
    }
    let t = list(&f.j, "textures").get(at(v, "index")?)?;
    let src = at(t, "source").or_else(|| at(&t["extensions"]["EXT_texture_webp"], "source"))?;
    if src >= a.pictures.len() {
        return None;
    }
    let mut out = Tex { channel, ..Tex::of(src) };
    if let Some(s) = at(t, "sampler").and_then(|i| list(&f.j, "samplers").get(i)) {
        let wrap = |k: &str| match s[k].as_u64() {
            Some(33071) => 2,
            Some(33648) => 1,
            _ => 0,
        };
        out.wrap = [wrap("wrapS"), wrap("wrapT")]
    }
    let k = &v["extensions"]["KHR_texture_transform"];
    // which places it lies by: its own, or those that the transform says
    let set = at(k, "texCoord").or_else(|| at(v, "texCoord")).unwrap_or(0);
    if set > 1 {
        a.note(format!("texture places of set {set} are not read: the first set stands for them"))
    }
    out.second = set == 1;
    if k.is_object() {
        let (o, s) = (nums(k, "offset"), nums(k, "scale"));
        let r = num(k, "rotation", 0.0);
        let (o, s) = (if o.len() == 2 { [o[0], o[1]] } else { [0.0; 2] }, if s.len() == 2 { [s[0], s[1]] } else { [1.0; 2] });
        // scaled, turned (counter-clockwise for v down), moved: KHR_texture_transform
        let (sn, cs) = r.sin_cos();
        out.map = [[cs * s[0], sn * s[1], o[0]], [-sn * s[0], cs * s[1], o[1]]]
    }
    Some(out)
}
pub fn read(b: &[u8], dir: Option<&Path>) -> Result<Asset> {
    let (json, chunk) = if b.starts_with(b"glTF") {
        let mut r = Bytes::new(b);
        r.take(4)?;
        ensure!(r.u32()? == 2, "a version of glTF that is not 2");
        r.u32()?;
        let n = r.u32()? as usize;
        ensure!(r.u32()? == 0x4e4f534a, "no JSON in it");
        let json = r.take(n)?;
        let mut chunk = None;
        if r.left() >= 8 {
            let n = r.u32()? as usize;
            if r.u32()? == 0x004e4942 {
                chunk = Some(r.take(n)?)
            }
        }
        (json, chunk)
    } else {
        (b, None)
    };
    ensure!(json.len() <= 256 << 20, "its description is too long");
    let j: Value = serde_json::from_slice(json).context("its description cannot be read")?;
    ensure!(j["asset"]["version"].as_str().is_some_and(|v| v.starts_with('2')), "a version of glTF that is not 2");
    for e in list(&j, "extensionsRequired").iter().filter_map(Value::as_str) {
        ensure!(READ.contains(&e), "it needs '{e}', which is not read")
    }
    let mut buffers: Vec<std::borrow::Cow<[u8]>> = vec![];
    let mut sum = b.len() as u64;
    let mut near = vec![];
    for (i, x) in list(&j, "buffers").iter().enumerate().take(256) {
        buffers.push(match x["uri"].as_str() {
            None if i == 0 => std::borrow::Cow::Borrowed(chunk.context("the buffer is not there")?),
            None => bail!("a buffer is not there"),
            Some(u) => match uri(dir, u)? {
                Source::Bytes(b) => std::borrow::Cow::Owned(b.to_vec()),
                Source::Made(_) => bail!("a buffer is not there"),
                Source::File(p) => {
                    sum += std::fs::metadata(&p)?.len();
                    ensure!(sum <= BYTES, "larger than {} MB", BYTES >> 20);
                    near.push(p.clone());
                    std::borrow::Cow::Owned(pn_base::bounded::read(&p, BYTES)?)
                }
            },
        })
    }
    let f = File { j, buffers, dir, read: std::cell::Cell::new(0) };
    let mut a = Asset { turn: Y_UP, metres: 1.0, beside: near, ..Default::default() };
    for e in list(&f.j, "extensionsUsed").iter().filter_map(Value::as_str).filter(|e| !READ.contains(e) && !SAID.contains(e)).take(8) {
        a.note(format!("it uses '{}', which is not read", e.chars().take(60).collect::<String>()))
    }
    for x in list(&f.j, "images").iter().take(1024) {
        let src = match (x["uri"].as_str(), at(x, "bufferView")) {
            (Some(u), _) => uri(f.dir, u).ok(),
            (None, Some(v)) => f.view(v).ok().map(|b| Source::Bytes(Arc::new(b.0.to_vec()))),
            _ => None,
        };
        if src.is_none() {
            a.note("a picture is not there")
        }
        a.pictures.push(src.unwrap_or(Source::Bytes(Arc::new(vec![]))))
    }
    let mut unused: std::collections::BTreeMap<&str, Vec<String>> = Default::default();
    for m in list(&f.j, "materials").iter().take(4096) {
        let p = &m["pbrMetallicRoughness"];
        let c = nums(p, "baseColorFactor");
        let e = nums(m, "emissiveFactor");
        let strength = num(&m["extensions"]["KHR_materials_emissive_strength"], "emissiveStrength", 1.0);
        let mut s = Surface {
            name: m["name"].as_str().unwrap_or("").into(),
            color: if c.len() == 4 { [c[0], c[1], c[2], c[3]] } else { [1.0; 4] },
            rough: num(p, "roughnessFactor", 1.0).clamp(0.0, 1.0),
            metal: num(p, "metallicFactor", 1.0).clamp(0.0, 1.0),
            ior: num(&m["extensions"]["KHR_materials_ior"], "ior", 1.5).clamp(1.0, 4.0),
            glow: if e.len() == 3 { [e[0] * strength, e[1] * strength, e[2] * strength] } else { [0.0; 3] },
            unlit: m["extensions"]["KHR_materials_unlit"].is_object(),
            normals: num(&m["normalTexture"], "scale", 1.0),
            ..Default::default()
        };
        s.pictures[COLOR] = texture(&f, &mut a, &p["baseColorTexture"], 0);
        s.pictures[ROUGH] = texture(&f, &mut a, &p["metallicRoughnessTexture"], 2);
        s.pictures[METAL] = texture(&f, &mut a, &p["metallicRoughnessTexture"], 3);
        s.pictures[NORMAL] = texture(&f, &mut a, &m["normalTexture"], 0);
        s.pictures[GLOW] = texture(&f, &mut a, &m["emissiveTexture"], 0);
        // what a material has and is not drawn
        let x = &m["extensions"];
        for (k, factor, what) in [
            ("KHR_materials_transmission", "transmissionFactor", "what shines through it (transmission) is not drawn: it is as opaque as it is"),
            ("KHR_materials_diffuse_transmission", "diffuseTransmissionFactor", "what shines through it (transmission) is not drawn: it is as opaque as it is"),
            ("KHR_materials_volume", "thicknessFactor", "what lies inside of it (volume) is not drawn"),
            ("KHR_materials_clearcoat", "clearcoatFactor", "a coat over it (clearcoat) is not drawn"),
            ("KHR_materials_sheen", "sheenRoughnessFactor", "a sheen is not drawn"),
            ("KHR_materials_iridescence", "iridescenceFactor", "iridescence is not drawn"),
            ("KHR_materials_anisotropy", "anisotropyStrength", "highlights that are drawn out (anisotropy) are not"),
            ("KHR_materials_dispersion", "dispersion", "dispersion is not drawn"),
        ] {
            let on = x[k].is_object() && (num(&x[k], factor, 0.0) > 0.0 || x[k].as_object().is_some_and(|o| o.keys().any(|n| n.ends_with("Texture") || n.ends_with("ColorFactor") && n != "sheenColorFactor")));
            if on {
                unused.entry(what).or_default().push(m["name"].as_str().unwrap_or("").to_string())
            }
        }
        // (a material that says nothing has its back where it is turned away)
        s.one_side = !m["doubleSided"].as_bool().unwrap_or(false);
        if x["KHR_materials_specular"].is_object() {
            a.note("highlights of their own colour (KHR_materials_specular) are not drawn")
        }
        if x["KHR_materials_pbrSpecularGlossiness"].is_object() {
            a.note("materials of specular and glossiness are drawn as those of metal and roughness that they also have")
        }
        match m["alphaMode"].as_str().unwrap_or("OPAQUE") {
            "MASK" => s.cut = Some(num(m, "alphaCutoff", 0.5)),
            "BLEND" => {}
            _ => {
                // whatever its pictures say, it is there
                s.color[3] = 1.0;
                s.cut = Some(-1.0)
            }
        }
        a.surfaces.push(s)
    }
    for (what, names) in unused {
        let names: Vec<&str> = names.iter().map(String::as_str).filter(|n| !n.is_empty()).take(3).collect();
        a.note(if names.is_empty() { what.to_string() } else { format!("{what} ({})", names.join(", ")) })
    }
    let none = a.surfaces.len();
    a.surfaces.push(Surface { color: [1.0; 4], rough: 1.0, metal: 1.0, cut: Some(-1.0), ..Default::default() });
    // meshes: bodies of each
    let mut bodies: Vec<Vec<Body>> = vec![];
    let mut corners = 0;
    for m in list(&f.j, "meshes").iter().take(PARTS) {
        let mut list_: Vec<Body> = vec![];
        for p in list(m, "primitives").iter().take(1024) {
            ensure!(p["extensions"]["KHR_draco_mesh_compression"].is_null(), "its geometry is compressed (Draco)");
            let mode = p["mode"].as_u64().unwrap_or(4);
            let t = &p["attributes"];
            let Some(pos) = at(t, "POSITION") else { continue };
            let places: Vec<[f32; 3]> = f.numbers(pos, 3, PLACES)?.chunks_exact(3).map(|c| [c[0] as f32, c[1] as f32, c[2] as f32]).collect();
            let n = places.len();
            let some = |name: &str, w: usize| -> Result<Option<Vec<f64>>> {
                Ok(match at(t, name) {
                    Some(i) => Some(f.numbers(i, w, PLACES)?).filter(|v| v.len() == n * w),
                    None => None,
                })
            };
            let (nrm, uv, uv2) = (some("NORMAL", 3)?, some("TEXCOORD_0", 2)?, some("TEXCOORD_1", 2)?);
            // colours have three or four
            let col = match at(t, "COLOR_0") {
                Some(i) => {
                    let w = if list(&f.j, "accessors").get(i).is_some_and(|x| x["type"] == "VEC4") { 4 } else { 3 };
                    Some((f.numbers(i, w, PLACES)?, w)).filter(|v| v.0.len() == n * v.1)
                }
                None => None,
            };
            let color = |i: usize| col.as_ref().map_or(WHITE, |(c, w)| code([c[i * w], c[i * w + 1], c[i * w + 2], if *w == 4 { c[i * w + 3] } else { 1.0 }]));
            let mut g = Geometry { places, crease: 0.0, ..Default::default() };
            if let (Some(j), Some(w)) = (some("JOINTS_0", 4)?, some("WEIGHTS_0", 4)?) {
                g.weights = (0..n).map(|i| std::array::from_fn(|k| (j[i * 4 + k].clamp(0.0, 65535.0) as u16, w[i * 4 + k] as f32))).collect()
            }
            let index: Vec<u32> = match at(p, "indices") {
                Some(i) => f.numbers(i, 1, CORNERS)?.iter().map(|v| *v as u32).collect(),
                None => (0..n as u32).collect(),
            };
            ensure!(index.iter().all(|i| (*i as usize) < n), "a triangle names a place that is not there");
            if mode == 0 {
                g.dots = true;
                g.colors = (0..n).map(color).collect()
            } else {
                let tris: Vec<[u32; 3]> = match mode {
                    4 => index.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect(),
                    5 => (2..index.len()).map(|i| if i % 2 == 0 { [index[i - 2], index[i - 1], index[i]] } else { [index[i - 1], index[i - 2], index[i]] }).collect(),
                    6 => (2..index.len()).map(|i| [index[0], index[i - 1], index[i]]).collect(),
                    _ => {
                        a.note("lines are not drawn");
                        continue;
                    }
                };
                corners += tris.len() * 3;
                ensure!(corners <= CORNERS, "more than {} triangles", CORNERS / 3);
                g.mats = vec![0; tris.len()];
                for c in tris.iter().flatten() {
                    let i = *c as usize;
                    let two = |x: &Option<Vec<f64>>| x.as_ref().map_or([0.0; 2], |v| [v[i * 2] as f32, v[i * 2 + 1] as f32]);
                    g.corners.push(Corner {
                        uv2: two(&uv2),
                        place: *c,
                        normal: nrm.as_ref().map(|v| [v[i * 3] as f32, v[i * 3 + 1] as f32, v[i * 3 + 2] as f32]),
                        uv: two(&uv),
                        color: color(i),
                    })
                }
            }
            // shapes that are blended (3.7.2.2): what they add to places and normals
            for x in list(p, "targets").iter().take(1024) {
                let of = |name: &str| -> Result<Vec<(u32, [f32; 3])>> {
                    let Some(i) = at(x, name) else { return Ok(vec![]) };
                    let v = f.numbers(i, 3, PLACES)?;
                    ensure!(v.len() == n * 3, "a target of another size than its mesh");
                    Ok(v.chunks_exact(3).enumerate().filter(|c| c.1 != [0.0; 3]).map(|(k, c)| (k as u32, [c[0] as f32, c[1] as f32, c[2] as f32])).collect())
                };
                g.shapes.push(Shape { places: of("POSITION")?, normals: of("NORMAL")? })
            }
            let shapes = g.shapes.len();
            a.meshes.push(g);
            ensure!(a.meshes.len() <= PARTS, "more than {PARTS} parts");
            let weights = nums(m, "weights");
            let blends = (0..shapes).map(|k| Blend { amount: weights.get(k).copied().unwrap_or(0.0), over: None, shapes: vec![(1.0, k)] }).collect();
            list_.push(Body { mesh: a.meshes.len() - 1, mats: vec![Some(at(p, "material").filter(|i| *i < none).unwrap_or(none))], skin: None, blends })
        }
        bodies.push(list_)
    }
    let nodes = list(&f.j, "nodes");
    ensure!(nodes.len() <= PARTS, "more than {PARTS} parts");
    let lamps = list(&f.j["extensions"]["KHR_lights_punctual"], "lights");
    let mut steps: Vec<[Step; 3]> = vec![];
    for n in nodes {
        let m = nums(n, "matrix");
        let get = |k: &str, def: &[f64]| {
            let v = nums(n, k);
            if v.len() == def.len() { v } else { def.to_vec() }
        };
        let (t, r, s) = (get("translation", &[0.0; 3]), get("rotation", &[0., 0., 0., 1.]), get("scale", &[1.0; 3]));
        let own = match m.len() {
            16 => [Step::Matrix(M34::of_columns(&std::array::from_fn(|i| m[i]))), Step::Scale([1.0; 3]), Step::Scale([1.0; 3])],
            _ => [Step::Move(v3(&t)), Step::Quat([r[0], r[1], r[2], r[3]]), Step::Scale(v3(&s))],
        };
        steps.push(own);
        let mut p = Part { name: n["name"].as_str().unwrap_or("").into(), ..Default::default() };
        if let Some(b) = at(n, "mesh").and_then(|i| bodies.get(i)) {
            p.bodies = b.clone();
            // (a node may say how much of its mesh's shapes it has)
            let own = nums(n, "weights");
            for b in p.bodies.iter_mut() {
                for (k, x) in b.blends.iter_mut().enumerate() {
                    x.amount = own.get(k).copied().unwrap_or(x.amount)
                }
            }
            if let Some(k) = at(n, "skin") {
                p.bodies.iter_mut().for_each(|b| b.skin = Some(k))
            }
        }
        if let Some(c) = at(n, "camera").and_then(|i| list(&f.j, "cameras").get(i)) {
            p.camera = Some(match c["type"].as_str() {
                Some("orthographic") => Lens { flat: Some(num(&c["orthographic"], "ymag", 1.0) * 2.0), ..Default::default() },
                _ => Lens { fov: num(&c["perspective"], "yfov", 0.7).to_degrees().clamp(0.1, 175.0), ..Default::default() },
            })
        }
        if let Some(l) = at(&n["extensions"]["KHR_lights_punctual"], "light").and_then(|i| lamps.get(i)) {
            let c = nums(l, "color");
            let k = num(l, "intensity", 1.0);
            let c = if c.len() == 3 { v3(&c) } else { [1.0; 3] };
            let outer = num(&l["spot"], "outerConeAngle", std::f64::consts::FRAC_PI_4);
            let inner = num(&l["spot"], "innerConeAngle", 0.0);
            let kind = match l["type"].as_str() {
                Some("directional") => LampKind::Sun,
                Some("spot") => LampKind::Spot,
                _ => LampKind::Point,
            };
            // (candela and lux in a scene of metres)
            p.light = Some(Lamp { kind, color: scaled(c, k), cone: (outer * 2.0).to_degrees(), soft: (1.0 - inner / outer.max(1e-6)).clamp(0.0, 1.0), size: 0.0 })
        }
        a.parts.push(p)
    }
    for (i, n) in nodes.iter().enumerate() {
        for c in list(n, "children").iter().filter_map(Value::as_u64) {
            if let Some(p) = a.parts.get_mut(c as usize)
                && p.parent.is_none()
                && c as usize != i
            {
                p.parent = Some(i)
            }
        }
    }
    // the scene that is shown
    let scene = list(&f.j, "scenes").get(at(&f.j, "scene").unwrap_or(0));
    if let Some(s) = scene {
        let roots: std::collections::HashSet<usize> = list(s, "nodes").iter().filter_map(|v| v.as_u64().map(|v| v as usize)).collect();
        for i in 0..a.parts.len() {
            if a.parts[i].parent.is_none() && !roots.contains(&i) {
                a.parts[i].hidden = true
            }
        }
    }
    // the first animation
    let anims = list(&f.j, "animations");
    if anims.len() > 1 {
        a.note(format!("it has {} animations: the first is shown", anims.len()))
    }
    if let Some(an) = anims.first() {
        let mut samples = 0;
        for c in list(an, "channels").iter().take(PARTS * 3) {
            let Some(node) = at(&c["target"], "node").filter(|i| *i < steps.len()) else { continue };
            let Some(s) = at(c, "sampler").and_then(|i| list(an, "samplers").get(i)) else { continue };
            let (Some(i), Some(o)) = (at(s, "input"), at(s, "output")) else { continue };
            let how = match s["interpolation"].as_str() {
                Some("STEP") => How::Step,
                Some("CUBICSPLINE") => How::Cubic,
                _ => How::Linear,
            };
            let shapes = || a.parts.get(node).map_or(0, |p| p.bodies.iter().map(|b| b.blends.len()).max().unwrap_or(0));
            let w = match c["target"]["path"].as_str() {
                Some("translation" | "scale") => 3,
                Some("rotation") => 4,
                Some("weights") if shapes() > 0 => 1,
                Some("weights") => continue,
                Some(other) => {
                    a.note(format!("animations of '{other}' are not read"));
                    continue;
                }
                _ => continue,
            };
            let times = f.numbers(i, 1, SAMPLES)?;
            if w == 1 {
                // as many numbers as shapes for every time (and its tangents)
                let k = shapes();
                let per = if how == How::Cubic { 3 } else { 1 };
                let values = f.numbers(o, 1, SAMPLES)?;
                samples += values.len();
                ensure!(samples <= SAMPLES, "more than {SAMPLES} numbers of animation");
                if values.len() != times.len() * k * per {
                    continue;
                }
                for j in 0..k {
                    let column: Vec<f64> = (0..times.len() * per).map(|r| values[r * k + j]).collect();
                    let t = Track::new(times.clone(), column, 1, how);
                    for b in a.parts[node].bodies.iter_mut() {
                        if let Some(x) = b.blends.get_mut(j) {
                            x.over = t.clone()
                        }
                    }
                }
                continue;
            }
            let values = f.numbers(o, w, SAMPLES)?;
            samples += values.len();
            ensure!(samples <= SAMPLES, "more than {SAMPLES} numbers of animation");
            let Some(t) = Track::new(times, values, w, how) else { continue };
            match c["target"]["path"].as_str() {
                Some("translation") => steps[node][0] = Step::Moves(t),
                Some("rotation") => steps[node][1] = Step::Quats(t),
                _ => steps[node][2] = Step::Scales(t),
            }
        }
    }
    for (p, s) in a.parts.iter_mut().zip(steps) {
        p.steps = s.into_iter().filter(|s| *s != Step::Scale([1.0; 3]) && *s != Step::Move([0.0; 3]) && *s != Step::Quat([0., 0., 0., 1.])).collect()
    }
    copies(&f, &mut a)?;
    for s in list(&f.j, "skins").iter().take(1024) {
        let joints: Vec<usize> = list(s, "joints").iter().filter_map(Value::as_u64).map(|v| v as usize).take(65536).collect();
        let inv = match at(s, "inverseBindMatrices") {
            Some(i) => f.numbers(i, 16, 65536)?,
            None => vec![],
        };
        let bones = joints
            .iter()
            .enumerate()
            .map(|(k, p)| {
                let m = inv.get(k * 16..k * 16 + 16).map_or(M34::ID, |m| M34::of_columns(&std::array::from_fn(|i| m[i])));
                (*p, m)
            })
            .collect();
        a.skins.push(Skin { bones, bind: None, rest: None })
    }
    ensure!(a.parts.iter().any(|p| !p.bodies.is_empty() || p.camera.is_some()), "there is nothing in it");
    Ok(a)
}
/// EXT_mesh_gpu_instancing (Khronos): the mesh of a node is there as often as its attributes have elements, each moved, turned and scaled in the space of the node; what hangs on
/// the node is not copied.
fn copies(f: &File, a: &mut Asset) -> Result<()> {
    for (i, n) in list(&f.j, "nodes").iter().enumerate() {
        let x = &n["extensions"]["EXT_mesh_gpu_instancing"]["attributes"];
        if !x.is_object() || a.parts[i].bodies.is_empty() {
            continue;
        }
        // (what is skinned is where its bones are, and not in the space of its node)
        if a.parts[i].bodies.iter().any(|b| b.skin.is_some()) {
            a.note("copies of what moves with bones are not made");
            continue;
        }
        let some = |name: &str, w: usize| at(x, name).map(|k| f.numbers(k, w, SAMPLES)).transpose();
        let (moved, turned, scaled) = (some("TRANSLATION", 3)?, some("ROTATION", 4)?, some("SCALE", 3)?);
        let counts: Vec<usize> = [(&moved, 3), (&turned, 4), (&scaled, 3)].into_iter().filter_map(|(v, w)| Some(v.as_ref()?.len() / w)).collect();
        // (attributes of its own alone say nothing of where they are)
        let Some(all) = counts.first().copied() else { continue };
        ensure!(counts.iter().all(|c| *c == all), "copies of a mesh whose places, turns and sizes are not equally many");
        let room = all.min(PARTS.saturating_sub(a.parts.len()));
        if room < all {
            a.note(format!("{all} copies of a mesh are more than can be: the first {room} are shown"))
        }
        let bodies = std::mem::take(&mut a.parts[i].bodies);
        let name = a.parts[i].name.clone();
        for k in 0..room {
            let mut steps = vec![];
            if let Some(v) = &moved {
                steps.push(Step::Move(v3(&v[k * 3..k * 3 + 3])))
            }
            if let Some(v) = &turned {
                steps.push(Step::Quat([v[k * 4], v[k * 4 + 1], v[k * 4 + 2], v[k * 4 + 3]]))
            }
            if let Some(v) = &scaled {
                steps.push(Step::Scale(v3(&v[k * 3..k * 3 + 3])))
            }
            a.parts.push(Part { name: format!("{name}#{k}"), parent: Some(i), steps, bodies: bodies.clone(), ..Default::default() })
        }
    }
    Ok(())
}
