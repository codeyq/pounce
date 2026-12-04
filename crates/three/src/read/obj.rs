//! Wavefront OBJ with its materials (MTL): Object Files (.obj), appendix B1 of the Advanced Visualizer manual; the physically based words (Pr, Pm, map_Pr, map_Pm, Ke) as they are
//! commonly written behind it. Places without faces are a cloud of points.
use super::*;

struct Mat {
    surface: Surface,
}
fn numbers<'a>(it: impl Iterator<Item = &'a str>) -> Vec<f64> {
    it.map_while(|s| s.parse::<f64>().ok()).filter(|v| v.is_finite()).take(8).collect()
}
/// Lines, with those that go on (a backslash at the end) joined.
fn lines(text: &str) -> impl Iterator<Item = std::borrow::Cow<'_, str>> {
    let mut it = text.lines();
    std::iter::from_fn(move || {
        let first = it.next()?;
        if !first.ends_with('\\') {
            return Some(std::borrow::Cow::Borrowed(first));
        }
        let mut s = first.trim_end_matches('\\').to_string();
        for l in it.by_ref().take(10_000) {
            s.push(' ');
            s.push_str(l.trim_end_matches('\\'));
            if !l.ends_with('\\') {
                break;
            }
        }
        Some(std::borrow::Cow::Owned(s))
    })
}
fn materials(text: &str, dir: Option<&Path>, a: &mut Asset) -> Vec<Mat> {
    let mut out: Vec<Mat> = vec![];
    let mut seen: std::collections::HashMap<PathBuf, usize> = Default::default();
    for l in lines(text) {
        let mut w = l.split_whitespace();
        let Some(k) = w.next() else { continue };
        if k == "newmtl" {
            if out.len() >= 4096 {
                break;
            }
            out.push(Mat { surface: Surface { name: w.collect::<Vec<_>>().join(" "), ..Default::default() } });
            continue;
        }
        let Some(m) = out.last_mut() else { continue };
        let s = &mut m.surface;
        let rest: Vec<&str> = w.collect();
        let n = numbers(rest.iter().copied());
        let one = n.first().copied();
        match k {
            "Kd" if n.len() >= 3 => s.color[..3].copy_from_slice(&n[..3]),
            "Ke" if n.len() >= 3 => s.glow = v3(&n),
            "d" => s.color[3] = one.unwrap_or(1.0).clamp(0.0, 1.0),
            "Tr" => s.color[3] = 1.0 - one.unwrap_or(0.0).clamp(0.0, 1.0),
            "Ni" => s.ior = one.unwrap_or(1.5).clamp(1.0, 4.0),
            "Pr" => s.rough = one.unwrap_or(0.5).clamp(0.0, 1.0),
            "Pm" => s.metal = one.unwrap_or(0.0).clamp(0.0, 1.0),
            // an exponent as roughness: Blinn's lobe as wide
            "Ns" => s.rough = (2.0 / (one.unwrap_or(10.0).clamp(0.0, 1e6) + 2.0)).powf(0.25),
            "map_Kd" | "map_Pr" | "map_Pm" | "map_Ke" | "map_d" | "map_Bump" | "map_bump" | "bump" | "norm" => {
                // options begin with a minus and have numbers behind them; what is left is the name
                let mut i = 0;
                let mut bump = 1.0;
                let mut clamp = false;
                // (as the MTL appendix has them: scale and offset of the picture's places, the channel that is taken)
                let (mut scale, mut offset, mut chan) = ([1.0, 1.0], [0.0, 0.0], None);
                let three = |i: usize, d: f64| -> ([f64; 2], usize) {
                    let n: Vec<f64> = rest[i..].iter().take(3).map_while(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite()).collect();
                    ([n.first().copied().unwrap_or(d), n.get(1).copied().unwrap_or(d)], n.len())
                };
                while i < rest.len() && rest[i].starts_with('-') {
                    let o = rest[i];
                    i += 1;
                    match o {
                        "-bm" => {
                            bump = rest.get(i).and_then(|v| v.parse().ok()).unwrap_or(1.0);
                            i += 1
                        }
                        "-clamp" => {
                            clamp = rest.get(i) == Some(&"on");
                            i += 1
                        }
                        "-s" => {
                            let (v, n) = three(i, 1.0);
                            (scale, i) = (v, i + n)
                        }
                        "-o" => {
                            let (v, n) = three(i, 0.0);
                            (offset, i) = (v, i + n)
                        }
                        "-imfchan" => {
                            chan = rest.get(i).map(|c| match *c {
                                "r" | "l" => 1,
                                "g" => 2,
                                "b" => 3,
                                _ => 4,
                            });
                            i += 1
                        }
                        "-mm" => {
                            if rest.get(i..i + 2).is_some_and(|v| v != ["0", "1"]) {
                                a.note("the range of a picture of a material (-mm) is not read")
                            }
                            i += 2
                        }
                        "-t" => {
                            a.note("turbulence of a picture of a material (-t) is not read");
                            i += three(i, 0.0).1
                        }
                        "-blendu" | "-blendv" | "-cc" | "-type" | "-texres" | "-boost" => i += 1,
                        _ => {
                            while i < rest.len() && rest[i].parse::<f64>().is_ok() {
                                i += 1
                            }
                        }
                    }
                }
                let name = rest[i.min(rest.len())..].join(" ");
                let Some(p) = beside(dir, &name) else {
                    a.note(format!("the picture '{name}' is not there"));
                    continue;
                };
                let at = *seen.entry(p.clone()).or_insert_with(|| {
                    a.pictures.push(Source::File(p));
                    a.pictures.len() - 1
                });
                let mut t = Tex::of(at);
                t.wrap = [if clamp { 2 } else { 0 }; 2];
                // v goes up in the file and down here
                t.map = [[scale[0], 0.0, offset[0]], [0.0, scale[1], 1.0 - scale[1] - offset[1]]];
                let (slot, channel) = match k {
                    "map_Kd" => (COLOR, 0),
                    "map_Pr" => (ROUGH, 1),
                    "map_Pm" => (METAL, 1),
                    "map_Ke" => (GLOW, 0),
                    "map_d" => (COVER, 1),
                    "norm" => (NORMAL, 0),
                    _ => (HEIGHT, 1),
                };
                t.channel = if channel == 0 { 0 } else { chan.unwrap_or(channel) };
                match slot {
                    HEIGHT => s.bump = bump,
                    GLOW if s.glow == [0.0; 3] => s.glow = [1.0; 3],
                    ROUGH => s.rough = 1.0,
                    METAL => s.metal = 1.0,
                    COLOR if s.color[..3] == [0.0; 3] => s.color[..3].copy_from_slice(&[1.0; 3]),
                    _ => {}
                }
                s.pictures[slot] = Some(t)
            }
            "map_Ks" | "map_Ns" | "map_Ka" | "disp" | "decal" | "refl" | "map_aat" => a.note(format!("pictures of a material that are none of colour, roughness, metal, glow, coverage and bumps are not used ({k})")),
            _ => {}
        }
    }
    out
}
pub fn read(b: &[u8], dir: Option<&Path>) -> Result<Asset> {
    let text = String::from_utf8_lossy(b);
    let mut a = Asset { turn: Y_UP, ..Default::default() };
    let (mut at, mut uv, mut nrm): (Vec<[f32; 3]>, Vec<[f32; 2]>, Vec<[f32; 3]>) = (vec![], vec![], vec![]);
    let mut colors: Vec<u32> = vec![];
    let mut mats: Vec<Mat> = vec![];
    // objects: names and what is in them
    struct Object {
        name: String,
        corners: Vec<(i64, i64, i64)>,
        tris: Vec<u32>,
    }
    let mut objects: Vec<Object> = vec![];
    let mut name = String::new();
    let mut mat = 0u32;
    let mut corners_all = 0usize;
    let mut points: Vec<i64> = vec![];
    let (mut work, mut cut) = (EARS, false);
    for l in lines(&text) {
        let mut w = l.split_whitespace();
        let Some(k) = w.next() else { continue };
        match k {
            "v" => {
                ensure!(at.len() < PLACES, "more than {PLACES} places");
                let n = numbers(w);
                ensure!(n.len() >= 3, "a place needs three numbers: '{l}'");
                at.push([n[0] as f32, n[1] as f32, n[2] as f32]);
                colors.push(if n.len() >= 6 { codes((n[3] * 255.0) as u8, (n[4] * 255.0) as u8, (n[5] * 255.0) as u8, 255) } else { WHITE })
            }
            "vt" => {
                ensure!(uv.len() < PLACES, "more than {PLACES} texture places");
                let n = numbers(w);
                uv.push([n.first().copied().unwrap_or(0.0) as f32, 1.0 - n.get(1).copied().unwrap_or(0.0) as f32])
            }
            "vn" => {
                ensure!(nrm.len() < PLACES, "more than {PLACES} normals");
                let n = numbers(w);
                nrm.push(if n.len() >= 3 { unit([n[0], n[1], n[2]]).map(|v| v as f32) } else { [0.0; 3] })
            }
            "o" | "g" => {
                name = w.collect::<Vec<_>>().join(" ");
            }
            "usemtl" => {
                let n = w.collect::<Vec<_>>().join(" ");
                mat = mats.iter().position(|m| m.surface.name == n).map_or(0, |i| i as u32 + 1)
            }
            "mtllib" => {
                let n = w.collect::<Vec<_>>().join(" ");
                let file = beside(dir, &n);
                let text = file.as_ref().and_then(|p| pn_base::bounded::read(p, 64 << 20).ok());
                a.beside.extend(file);
                match text {
                    Some(t) if mats.len() < 4096 => {
                        let more = materials(&String::from_utf8_lossy(&t), dir, &mut a);
                        mats.extend(more)
                    }
                    Some(_) => {}
                    None => a.note(format!("the materials '{n}' are not there")),
                }
            }
            "p" => points.extend(w.filter_map(|s| s.split('/').next()?.parse::<i64>().ok()).take(PLACES.saturating_sub(points.len()))),
            "f" => {
                let mut c: Vec<(i64, i64, i64)> = vec![];
                for s in w.take(100_000) {
                    let mut p = s.split('/');
                    // (1 is the first; less than nothing counts from the end)
                    let of = |x: Option<&str>, n: usize| -> Option<i64> {
                        let v: i64 = x?.parse().ok()?;
                        let i = if v < 0 { (n as i64).checked_add(v)? } else { v - 1 };
                        (i >= 0 && (i as usize) < n).then_some(i)
                    };
                    let Some(v) = of(p.next(), at.len()) else { bail!("a face names a place that is not there: '{s}'") };
                    c.push((v, of(p.next(), uv.len()).unwrap_or(-1), of(p.next(), nrm.len()).unwrap_or(-1)))
                }
                if c.len() < 3 {
                    continue;
                }
                corners_all += (c.len() - 2) * 3;
                ensure!(corners_all <= CORNERS, "more than {} triangles", CORNERS / 3);
                if objects.last().is_none_or(|o| o.name != name) {
                    ensure!(objects.len() < PARTS, "more than {PARTS} parts");
                    objects.push(Object { name: name.clone(), corners: vec![], tris: vec![] })
                }
                let Some(o) = objects.last_mut() else { continue };
                let (tris, fine) = fan_within(c.len(), |i| at[c[i].0 as usize].map(f64::from), &mut work);
                cut |= !fine;
                for t in tris {
                    o.corners.extend(t.map(|i| c[i]));
                    o.tris.push(mat)
                }
            }
            _ => {}
        }
    }
    if cut {
        a.note("faces of very many corners that are not convex are fans: they may cover more than they do")
    }
    a.surfaces.push(Surface::default());
    a.surfaces.extend(mats.into_iter().map(|m| m.surface));
    let count = a.surfaces.len();
    let all = |n: usize| (0..n).map(Some).collect::<Vec<_>>();
    for o in objects {
        // places of this part alone
        let mut own: std::collections::HashMap<i64, u32> = Default::default();
        let mut g = Geometry { crease: 45.0, mats: o.tris, ..Default::default() };
        for (v, t, n) in o.corners {
            let i = *own.entry(v).or_insert_with(|| {
                g.places.push(at[v as usize]);
                g.places.len() as u32 - 1
            });
            g.corners.push(Corner { uv2: [0.0; 2], place: i, normal: nrm.get(n as usize).copied().filter(|x| n >= 0 && *x != [0.0; 3]), uv: if t >= 0 { uv[t as usize] } else { [0.0; 2] }, color: colors[v as usize] })
        }
        a.meshes.push(g);
        a.parts.push(Part { name: o.name, bodies: vec![Body { mesh: a.meshes.len() - 1, mats: all(count), skin: None, blends: vec![] }], ..Default::default() })
    }
    if a.parts.is_empty() || !points.is_empty() {
        let which: Vec<usize> = if points.is_empty() { (0..at.len()).collect() } else { points.iter().filter_map(|p| usize::try_from(if *p < 0 { at.len() as i64 + p } else { p - 1 }).ok()).filter(|i| *i < at.len()).collect() };
        if !which.is_empty() {
            let g = Geometry { places: which.iter().map(|i| at[*i]).collect(), colors: which.iter().map(|i| colors[*i]).collect(), dots: true, ..Default::default() };
            a.meshes.push(g);
            a.parts.push(Part { name, bodies: vec![Body { mesh: a.meshes.len() - 1, mats: all(1), skin: None, blends: vec![] }], ..Default::default() })
        }
    }
    ensure!(!a.parts.is_empty(), "there is nothing in it");
    Ok(a)
}
