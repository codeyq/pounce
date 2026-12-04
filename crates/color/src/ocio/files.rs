//! Files of a FileTransform that OpenColorIO reads and other programs seldom do, as OpenColorIO 2.5.0 reads them (src/OpenColorIO/fileformats, BSD-3-Clause,
//! Copyright Contributors to the OpenColorIO Project; the file of each is named beside it). Tables stay as the file has them, but where OpenColorIO itself
//! makes one of what is written (the curves of a Cinespace prelut, the parametric curves of ICC profiles), with as many entries.
use super::{Op, of_lut};
use crate::Lut;
use pn_base::*;
use std::sync::Arc;

/// By the end of their names (`lut`: Discreet's tables of one dimension, else Houdini's, in that order, as OpenColorIO tries them).
pub const KINDS: [&str; 10] = ["csp", "cub", "hdl", "icc", "icm", "pf", "itx", "look", "lut", "vf"];
pub fn read(name: &str, bytes: &[u8], interpolation: &str) -> Result<Vec<Op>> {
    let ext = file_ext(name);
    let text = String::from_utf8_lossy(bytes);
    let lut = |l: Result<Lut>| l.map(|l| of_lut(l, interpolation));
    match ext.as_str() {
        "itx" => lut(itx(&text)),
        "look" => lut(look(&text)),
        "cub" => lut(truelight(&text)),
        "vf" => vf(&text, interpolation),
        "csp" => csp(&text, interpolation),
        "hdl" => houdini(&text, interpolation),
        "lut" => discreet(name, &text).or_else(|e| houdini(&text, interpolation).map_err(|f| anyhow!("neither a table of Discreet ({e:#}) nor of Houdini ({f:#})"))),
        "icc" | "icm" | "pf" => icc(bytes),
        e => bail!("files of the kind .{e} are not read"),
    }
}
fn floats(s: &str) -> Option<Vec<f32>> {
    s.split_whitespace().map(|t| t.parse::<f32>().ok().filter(|v| v.is_finite())).collect()
}
fn side(n: i64, what: &str) -> Result<usize> {
    ensure!((2..=256).contains(&n), "{what} of {n}: 2 to 256 are read");
    Ok(n as usize)
}
fn three(v: &[f32]) -> Vec<[f32; 3]> {
    v.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect()
}
/// Blue changes fastest in the file, red here.
fn from_blue_fast(n: usize, rows: &[[f32; 3]]) -> Vec<[f32; 3]> {
    let mut t = vec![[0.0; 3]; n * n * n];
    for (i, v) in rows.iter().enumerate() {
        let (r, g, b) = (i / (n * n), i / n % n, i % n);
        t[b * n * n + g * n + r] = *v
    }
    t
}
/// Iridas .itx (FileFormatIridasItx.cpp): `LUT_3D_SIZE n`, then three numbers a line, red fastest, from 0 to 1.
fn itx(t: &str) -> Result<Lut> {
    let (mut n, mut rows) = (None, vec![]);
    for (i, l) in t.lines().enumerate().map(|(i, l)| (i + 1, l.trim())) {
        if l.starts_with('#') || l.is_empty() {
            continue;
        }
        let parts: Vec<&str> = l.split_whitespace().collect();
        if parts[0].eq_ignore_ascii_case("lut_3d_size") {
            ensure!(parts.len() == 2, "line {i}: LUT_3D_SIZE has one number");
            n = Some(side(parts[1].parse().with_context(|| format!("line {i}: LUT_3D_SIZE"))?, "a cube")?);
        } else if n.is_some() {
            let v = floats(l).filter(|v| v.len() == 3).with_context(|| format!("line {i}: three numbers are expected"))?;
            rows.push([v[0], v[1], v[2]])
        }
    }
    let n = n.context("it has no LUT_3D_SIZE")?;
    ensure!(rows.len() == n * n * n, "it has {} entries, a cube of {n} has {}", rows.len(), n * n * n);
    Ok(Lut { n, table: rows, ..Default::default() })
}
/// Iridas .look (FileFormatIridasLook.cpp): XML whose `<LUT>` has a `<size>` and `<data>`: floats of 32 bits in hexadecimal, little-endian, red fastest.
fn look(t: &str) -> Result<Lut> {
    let inside = |t: &str, tag: &str| -> Option<String> {
        let low = t.to_ascii_lowercase();
        let a = low.find(&format!("<{tag}>"))? + tag.len() + 2;
        let b = a + low[a..].find(&format!("</{tag}>"))?;
        Some(t[a..b].to_string())
    };
    let lut = inside(t, "lut").context("it has no <LUT>")?;
    let n: i64 = inside(&lut, "size").context("its <LUT> has no <size>")?.trim().trim_matches('"').trim().parse().context("<size> is no number")?;
    let n = side(n, "a cube")?;
    let hex: Vec<u8> = inside(&lut, "data").context("its <LUT> has no <data>")?.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'"').collect();
    ensure!(hex.len() == n * n * n * 24, "<data> has {} digits, a cube of {n} has {}", hex.len(), n * n * n * 24);
    let digit = |c: u8| (c as char).to_digit(16).with_context(|| format!("'{}' is no hexadecimal digit", c as char));
    let mut v = Vec::with_capacity(n * n * n * 3);
    for w in hex.chunks_exact(8) {
        let mut b = [0u8; 4];
        for k in 0..4 {
            b[k] = (digit(w[2 * k])? << 4 | digit(w[2 * k + 1])?) as u8
        }
        let x = f32::from_le_bytes(b);
        ensure!(x.is_finite(), "<data> holds a number that is none");
        v.push(x)
    }
    Ok(Lut { n, table: three(&v), ..Default::default() })
}
/// Truelight .cub (FileFormatTruelight.cpp): `# Truelight Cube`, `# width n n n`, `# lutLength k`, `# InputLUT` (values from 0 to n - 1), `# Cube` red fastest.
fn truelight(t: &str) -> Result<Lut> {
    let head = t.lines().next().is_some_and(|l| l.to_ascii_lowercase().starts_with("# truelight cube"));
    ensure!(head, "it does not begin with '# Truelight Cube'");
    let (mut n, mut k, mut part) = (0usize, 0usize, 0u8);
    let (mut one, mut cube) = (vec![], vec![]);
    for l in t.lines().skip(1) {
        let parts: Vec<String> = l.trim().to_ascii_lowercase().split_whitespace().map(str::to_string).collect();
        if parts.is_empty() {
            continue;
        }
        if parts[0].starts_with('#') {
            match parts.get(1).map(String::as_str) {
                Some("width") => {
                    ensure!(parts.len() == 5 && parts[2] == parts[3] && parts[2] == parts[4], "a cube of equal sides is read: {}", l.trim());
                    n = side(parts[2].parse().context("width")?, "a cube")?;
                }
                Some("lutlength") => k = parts.get(2).and_then(|x| x.parse().ok()).filter(|k| (2..=65536).contains(k)).context("lutLength")?,
                Some("inputlut") => part = 1,
                Some("cube") => part = 2,
                Some("end") => break,
                _ => {}
            }
            continue;
        }
        if let Some(v) = floats(l).filter(|v| v.len() == 3) {
            match part {
                1 => one.push([v[0], v[1], v[2]]),
                2 => cube.push([v[0], v[1], v[2]]),
                _ => {}
            }
        }
    }
    ensure!(one.len() == k, "its InputLUT has {} entries, lutLength says {k}", one.len());
    ensure!(n > 0 && cube.len() == n * n * n, "its Cube has {} entries, a width of {n} has {}", cube.len(), n * n * n);
    // (the shaper says where in the cube: 0 to n - 1)
    let d = 1.0 / (n - 1) as f32;
    Ok(Lut { shaper: one.iter().map(|r| r.map(|x| x * d)).collect(), n, table: cube, ..Default::default() })
}
/// Nuke .vf (FileFormatVF.cpp): `#Inventor`, `grid_size n n n`, `global_transform` (16 numbers, by rows, the first three columns times n), `data`, blue fastest.
fn vf(t: &str, interpolation: &str) -> Result<Vec<Op>> {
    ensure!(t.lines().next().is_some_and(|l| l.to_ascii_lowercase().starts_with("#inventor")), "it does not begin with '#Inventor'");
    let (mut n, mut m, mut data, mut rows) = (0usize, None::<Vec<f32>>, false, vec![]);
    for (i, l) in t.lines().enumerate().skip(1).map(|(i, l)| (i + 1, l.trim().to_ascii_lowercase())) {
        let parts: Vec<&str> = l.split_whitespace().collect();
        if parts.is_empty() || parts[0].starts_with('#') {
            continue;
        }
        if data {
            if let Some(v) = floats(&l).filter(|v| v.len() == 3) {
                rows.push([v[0], v[1], v[2]])
            }
        } else if parts[0] == "grid_size" {
            ensure!(parts.len() == 4 && parts[1] == parts[2] && parts[1] == parts[3], "line {i}: a grid of equal sides is read");
            n = side(parts[1].parse().with_context(|| format!("line {i}: grid_size"))?, "a grid")?;
        } else if parts[0] == "global_transform" {
            m = Some(floats(&parts[1..].join(" ")).filter(|v| v.len() == 16).with_context(|| format!("line {i}: global_transform has 16 numbers"))?);
        } else if parts[0] == "data" {
            data = true
        }
    }
    ensure!(n > 0 && rows.len() == n * n * n, "it has {} entries, a grid of {n} has {}", rows.len(), n * n * n);
    let mut ops = vec![];
    if let Some(m) = m {
        let k = n as f64;
        ops.push(Op::Matrix(std::array::from_fn(|r| std::array::from_fn(|c| m[4 * r + c] as f64 * if c < 3 { k } else { 1.0 }))))
    }
    ops.extend(of_lut(Lut { n, table: from_blue_fast(n, &rows), ..Default::default() }, interpolation));
    Ok(ops)
}
/// The curve of a Cinespace prelut between its points (rsr_Interpolator1D of FileFormatCSP.cpp, Rising Sun Research): cubic, held at its ends.
fn cinespace(x: &[f32], y: &[f32], at: f32) -> f32 {
    let n = x.len();
    if at < x[0] {
        return y[0];
    }
    if at > x[n - 1] {
        return y[n - 1];
    }
    let i = (x.partition_point(|s| *s <= at).max(1) - 1).min(n - 2);
    let (f0, f1) = (y[i], y[i + 1]);
    let z = (at - x[i]) * (1.0 / (x[i + 1] - x[i]));
    let [a, b, c, d] = if n == 2 {
        [f0, f1 - f0, 0.0, 0.0]
    } else if i == 0 {
        let delta2 = (x[2] - x[1]) / (x[1] - x[0]);
        let dfdx1 = (y[2] - f0) / (1.0 + delta2);
        [f0, -2.0 * f0 + 2.0 * f1 - dfdx1, f0 - f1 + dfdx1, 0.0]
    } else if i == n - 2 {
        let delta1 = (x[i] - x[i - 1]) / (x[i + 1] - x[i]);
        let dfdx0 = (f1 - y[i - 1]) / (1.0 + delta1);
        [f0, dfdx0, -f0 + f1 - dfdx0, 0.0]
    } else {
        let delta = x[i + 1] - x[i];
        let (delta1, delta2) = ((x[i] - x[i - 1]) / delta, (x[i + 2] - x[i + 1]) / delta);
        let (dfdx0, dfdx1) = ((f1 - y[i - 1]) / (1.0 + delta1), (y[i + 2] - f0) / (1.0 + delta2));
        [f0, dfdx0, -3.0 * f0 - 2.0 * dfdx0 + 3.0 * f1 - dfdx1, 2.0 * f0 + dfdx0 - 2.0 * f1 + dfdx1]
    };
    a + z * (b + z * (c + d * z))
}
/// Cinespace .csp (FileFormatCSP.cpp): `CSPLUTV100`, `1D` or `3D`, metadata, a prelut of each channel (points, where, what), then the table (3D: red fastest).
/// A prelut that does something is made a table of 65,536 entries over its points, as OpenColorIO makes it (NUM_PRELUT_SAMPLES).
fn csp(t: &str, interpolation: &str) -> Result<Vec<Op>> {
    let mut lines = t.lines().map(str::trim).filter(|l| !l.is_empty());
    ensure!(lines.next().is_some_and(|l| l.starts_with("CSPLUTV100")), "it does not begin with CSPLUTV100");
    let kind = lines.next().context("it ends early")?;
    ensure!(kind.starts_with("1D") || kind.starts_with("3D"), "'{kind}': 1D or 3D is read");
    let mut l = lines.next().context("it ends early")?;
    if l.starts_with("BEGIN METADATA") {
        while !l.starts_with("END METADATA") {
            l = lines.next().context("its metadata is never ended")?;
        }
        l = lines.next().context("it ends early")?;
    }
    let mut pre: Vec<(Vec<f32>, Vec<f32>)> = vec![];
    for c in 0..3 {
        if c > 0 {
            l = lines.next().context("it ends early")?;
        }
        let k: usize = l.parse().with_context(|| format!("'{l}': the number of points of a prelut"))?;
        if k >= 2 {
            let (x, y) = (floats(lines.next().context("it ends early")?), floats(lines.next().context("it ends early")?));
            let (x, y) = x.zip(y).filter(|(x, y)| x.len() == k && y.len() == k).context("a prelut has as many points and values as it says")?;
            ensure!(x.windows(2).all(|w| w[1] > w[0]), "the points of a prelut rise");
            pre.push((x, y))
        } else {
            pre.push((vec![0.0, 1.0], vec![0.0, 1.0]))
        }
    }
    let mut ops = vec![];
    let used = pre.iter().any(|(x, y)| x.iter().zip(y).any(|(a, b)| (a - b).abs() > 1e-6 * a.abs().max(b.abs())));
    if used {
        const SAMPLES: usize = 65536;
        let rows: Vec<[f32; 3]> = (0..SAMPLES)
            .map(|i| {
                std::array::from_fn(|c| {
                    let (x, y) = &pre[c];
                    let (lo, hi) = (x[0], x[x.len() - 1]);
                    cinespace(x, y, lo + (hi - lo) * (i as f32 / (SAMPLES - 1) as f32))
                })
            })
            .collect();
        let (from, to) = (std::array::from_fn(|c| pre[c].0[0] as f64), std::array::from_fn(|c| *pre[c].0.last().unwrap_or(&1.0) as f64));
        ops.push(Op::Lut1 { rows: Arc::new(rows), from, to, half: false, back: false })
    }
    let size = lines.next().context("it ends early")?;
    if kind.starts_with("1D") {
        let k: usize = size.parse().ok().filter(|k| (1..=1 << 20).contains(k)).with_context(|| format!("'{size}': the length of the table"))?;
        let rows: Vec<[f32; 3]> = (0..k).map(|_| lines.next().and_then(floats).filter(|v| v.len() == 3).map(|v| [v[0], v[1], v[2]])).collect::<Option<_>>().context("the table has three numbers a line, as many as it says")?;
        ops.extend(of_lut(Lut { shaper: rows, ..Default::default() }, interpolation))
    } else {
        let s = floats(size).filter(|s| s.len() == 3 && s[0] == s[1] && s[0] == s[2]).with_context(|| format!("'{size}': a cube of equal sides is read"))?;
        let n = side(s[0] as i64, "a cube")?;
        let rows: Vec<[f32; 3]> = (0..n * n * n).map(|_| lines.next().and_then(floats).filter(|v| v.len() == 3).map(|v| [v[0], v[1], v[2]])).collect::<Option<_>>().context("the cube has three numbers a line, as many as its sides say")?;
        ops.extend(of_lut(Lut { n, table: rows, ..Default::default() }, interpolation))
    }
    Ok(ops)
}
/// Houdini (FileFormatHDL.cpp): headers up to `LUT:` (Version, Format, Type C, 3D or 3D+1D, From, Length), then blocks `name { numbers }`. A table of one
/// dimension is one channel for all three; the cube red fastest; From says where the prelut or the table of type C begins and ends.
fn houdini(t: &str, interpolation: &str) -> Result<Vec<Op>> {
    let mut lines = t.lines();
    let mut head: std::collections::HashMap<String, Vec<String>> = Default::default();
    for l in lines.by_ref() {
        let parts: Vec<String> = l.trim().to_ascii_lowercase().split_whitespace().map(str::to_string).collect();
        if parts.is_empty() {
            continue;
        }
        if parts[0] == "lut:" {
            break;
        }
        head.insert(parts[0].clone(), parts[1..].to_vec());
    }
    let one = |k: &str| head.get(k).and_then(|v| v.first()).cloned().with_context(|| format!("it has no header {k}"));
    ensure!(one("version")? == "1" || one("version")? == "2" || one("version")? == "3", "a version of Houdini's tables that is not read: {}", one("version")?);
    let kind = one("type")?;
    ensure!(["c", "3d", "3d+1d"].contains(&kind.as_str()), "tables of the type {kind} are not read: C, 3D and 3D+1D are");
    let from = match head.get("from") {
        Some(v) if v.len() == 2 => [v[0].parse::<f64>().context("From")?, v[1].parse::<f64>().context("From")?],
        _ => [0.0, 1.0],
    };
    let sizes: Vec<usize> = head.get("length").context("it has no Length")?.iter().map(|x| x.parse().context("Length")).collect::<Result<_>>()?;
    let mut blocks: std::collections::HashMap<String, Vec<f32>> = Default::default();
    let rest: String = lines.collect::<Vec<_>>().join("\n");
    let mut words = rest.split_whitespace();
    while let Some(w) = words.next() {
        let name = if w == "{" { "3d".to_string() } else {
            ensure!(words.next() == Some("{"), "'{w}' is followed by no opening brace");
            w.to_ascii_lowercase()
        };
        let mut v = vec![];
        loop {
            match words.next() {
                Some("}") => break,
                Some(x) => v.push(x.parse::<f32>().ok().filter(|x| x.is_finite()).with_context(|| format!("'{x}' in {name} is no number"))?),
                None => bail!("{name} is never closed"),
            }
        }
        blocks.insert(name, v);
    }
    let table = |name: &str, k: usize| -> Result<Vec<[f32; 3]>> {
        let v = blocks.get(name).with_context(|| format!("it has no table {name}"))?;
        ensure!(v.len() == k, "{name} has {} values, Length says {k}", v.len());
        Ok(v.iter().map(|x| [*x; 3]).collect())
    };
    let spread = |rows: Vec<[f32; 3]>| Op::Lut1 { rows: Arc::new(rows), from: [from[0]; 3], to: [from[1]; 3], half: false, back: false };
    let mut ops = vec![];
    if kind == "c" {
        ops.push(spread(table("rgb", *sizes.first().context("Length")?)?));
    } else {
        let n = side(*sizes.first().context("Length")? as i64, "a cube")?;
        if kind == "3d+1d" {
            ops.push(spread(table("pre", *sizes.get(1).context("Length has the cube and the prelut")?)?));
        }
        let v = blocks.get("3d").context("it has no cube")?;
        ensure!(v.len() == n * n * n * 3, "the cube has {} values, a side of {n} has {}", v.len(), n * n * n * 3);
        ops.extend(of_lut(Lut { n, table: three(v), ..Default::default() }, interpolation))
    }
    Ok(ops)
}
/// Discreet .lut (FileFormatDiscreet1DL.cpp): `LUT: tables length [depth]` (or 256 numbers without it), whole numbers; 1, 3 or 4 tables. What a table goes
/// over is told by its length (65,536: every half float); what it gives by its depth: the third word, else the name (`12to10`, `to16fp`), else its length.
fn discreet(name: &str, t: &str) -> Result<Vec<Op>> {
    let mut lines = t.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
    let first = lines.next().context("it is empty")?;
    // the depth of a length: bits, half
    let depth = |len: i64, float: bool| -> Option<(f32, bool)> {
        Some(match len {
            256 => (255.0, false),
            1024 => (1023.0, false),
            4096 => (4095.0, false),
            65536 if float => (1.0, true),
            65536 => (65535.0, false),
            _ => return None,
        })
    };
    let (tables, length, mut out, mut values) = if first.as_bytes()[0].is_ascii_digit() {
        (1usize, 256usize, None, vec![first.parse::<u32>().context("a value is a whole number")?])
    } else {
        let w: Vec<&str> = first.split_whitespace().collect();
        ensure!(w.len() >= 3 && w[0].eq_ignore_ascii_case("lut:"), "it does not begin with 'LUT: tables length'");
        let (n, len): (usize, usize) = (w[1].parse().context("tables")?, w[2].parse().context("length")?);
        ensure!([1, 3, 4].contains(&n) && (2..=65536).contains(&len), "LUT: {n} {len}: 1, 3 or 4 tables of 2 to 65,536 values are read");
        let out = match w.get(3) {
            Some(d) => {
                let float = d.ends_with(['f', 'F']);
                Some(d.trim_end_matches(['f', 'F']).parse::<i64>().ok().and_then(|x| depth(x, float)).with_context(|| format!("the depth '{d}' is not known"))?)
            }
            None => None,
        };
        (n, len, out, vec![])
    };
    for l in lines {
        values.push(l.parse::<u32>().ok().filter(|v| *v <= 65535).with_context(|| format!("'{l}' is no whole number of 16 bits"))?)
    }
    ensure!(values.len() == tables * length, "it has {} values, {tables} tables of {length} have {}", values.len(), tables * length);
    if out.is_none() {
        // the name: what follows "to"
        let low = name.rsplit('/').next().unwrap_or(name).to_ascii_lowercase();
        out = low.find("to").and_then(|i| {
            let r = &low[i + 2..];
            match () {
                _ if r.starts_with('8') => depth(256, false),
                _ if r.starts_with("10") => depth(1024, false),
                _ if r.starts_with("12") => depth(4096, false),
                _ if r.starts_with("16f") => depth(65536, true),
                _ if r.starts_with("16") => depth(65536, false),
                _ if r.starts_with("32f") => Some((1.0, true)),
                _ => None,
            }
        });
    }
    let (scale, halves) = out.or_else(|| depth(length as i64, false)).context("what its values mean is not told")?;
    let value = |v: u32| if halves { crate::clf::unhalf(v as u16) as f32 } else { v as f32 / scale };
    let rows: Vec<[f32; 3]> = (0..length).map(|i| std::array::from_fn(|c| value(values[c.min(tables - 1) * length + i]))).collect();
    // (a length of 65,536 goes over every half float)
    let half = length == 65536;
    Ok(vec![Op::Lut1 { rows: Arc::new(rows), from: [0.0; 3], to: [1.0; 3], half, back: false }])
}
/// ICC profiles of matrix and curves (FileFormatICC.cpp; ICC.1:2022, 7.2 header, 7.3 tag table, 10.6 curveType, 10.18 parametricCurveType, 10.31 XYZType):
/// the forward way from XYZ (D65) to the codes of the display, the way back from the codes to XYZ.
fn icc(b: &[u8]) -> Result<Vec<Op>> {
    let be32 = |at: usize| -> Result<u32> { Ok(u32::from_be_bytes(b.get(at..at + 4).context("it ends early")?.try_into()?)) };
    let be16 = |at: usize| -> Result<u16> { Ok(u16::from_be_bytes(b.get(at..at + 2).context("it ends early")?.try_into()?)) };
    let s15 = |at: usize| -> Result<f64> { Ok(be32(at)? as i32 as f64 / 65536.0) };
    ensure!(b.len() >= 132 && &b[36..40] == b"acsp", "it is no ICC profile (no 'acsp')");
    let count = be32(128)? as usize;
    ensure!(count <= 1024, "{count} tags: at most 1024 are read");
    let tag = |sig: &[u8; 4]| -> Result<(usize, usize)> {
        for i in 0..count {
            let at = 132 + 12 * i;
            if b.get(at..at + 4) == Some(sig) {
                let (o, n) = (be32(at + 4)? as usize, be32(at + 8)? as usize);
                ensure!(o.checked_add(n).is_some_and(|e| e <= b.len()), "the tag {} lies outside of the file", String::from_utf8_lossy(sig));
                return Ok((o, n));
            }
        }
        bail!("the profile has no tag {}: profiles of a matrix and curves are read", String::from_utf8_lossy(sig))
    };
    let xyz = |sig: &[u8; 4]| -> Result<[f64; 3]> {
        let (o, _) = tag(sig)?;
        if &b[o..o + 4] != b"XYZ " {
            bail!("{} is no XYZ", String::from_utf8_lossy(sig))
        }
        Ok([s15(o + 8)?, s15(o + 12)?, s15(o + 16)?])
    };
    let (r, g, bl) = (xyz(b"rXYZ")?, xyz(b"gXYZ")?, xyz(b"bXYZ")?);
    let m: [[f64; 4]; 3] = std::array::from_fn(|i| [r[i], g[i], bl[i], 0.0]);
    // the curves: all of one kind
    enum Trc {
        Gamma(f64),
        Table(Vec<f32>),
    }
    let trc = |sig: &[u8; 4]| -> Result<Trc> {
        let (o, _) = tag(sig)?;
        match &b[o..o + 4] {
            b"curv" => {
                let n = be32(o + 8)? as usize;
                ensure!(n <= 1 << 20, "a curve of {n} values: at most 1,048,576 are read");
                match n {
                    0 => bail!("a curve without values"),
                    1 => Ok(Trc::Gamma(be16(o + 12)? as f64 / 256.0)),
                    _ => Ok(Trc::Table((0..n).map(|k| be16(o + 12 + 2 * k).map(|v| v as f32 / 65535.0)).collect::<Result<_>>()?)),
                }
            }
            b"para" => {
                let kind = be16(o + 8)?;
                let n = [1, 3, 4, 5, 7].get(kind as usize).copied().with_context(|| format!("a parametric curve of the type {kind} is not read"))?;
                let p: Vec<f64> = (0..n).map(|k| s15(o + 12 + 4 * k)).collect::<Result<_>>()?;
                if kind == 0 {
                    return Ok(Trc::Gamma(p[0]));
                }
                // made a table of 1024, as OpenColorIO does (ApplyParametricCurve, in single floats)
                let f = |v: f32| -> f32 {
                    let p: Vec<f32> = p.iter().map(|x| *x as f32).collect();
                    let v = v.clamp(0.0, 1.0);
                    let y = match kind {
                        1 => if v >= -p[2] / p[1] { (p[1] * v + p[2]).powf(p[0]) } else { 0.0 },
                        2 => if v >= -p[2] / p[1] { (p[1] * v + p[2]).powf(p[0]) + p[3] } else { p[3] },
                        3 => if v >= p[4] { (p[1] * v + p[2]).powf(p[0]) } else { p[3] * v },
                        _ => if v >= p[4] { (p[1] * v + p[2]).powf(p[0]) + p[5] } else { p[3] * v + p[6] },
                    };
                    y.clamp(0.0, 1.0)
                };
                Ok(Trc::Table((0..1024).map(|i| f(i as f32 / 1023.0)).collect()))
            }
            k => bail!("a curve of the kind {} is not read", String::from_utf8_lossy(k)),
        }
    };
    let curves = [trc(b"rTRC")?, trc(b"gTRC")?, trc(b"bTRC")?];
    // ICC: D50 of the profile connection space to D65 (Bradford), as FileFormatICC.cpp has it
    const D50_TO_D65: [[f64; 4]; 3] = [[0.955509474537, -0.023074829492, 0.063312392987, 0.0], [-0.028327238868, 1.00994465504, 0.021055592145, 0.0], [0.012329273379, -0.020536209966, 1.33072998567, 0.0]];
    // the way from the codes (back), then turned round
    let mut back = vec![];
    match &curves {
        [Trc::Gamma(a), Trc::Gamma(b), Trc::Gamma(c)] => {
            back.push(Op::Range { scale: 1.0, offset: 0.0, min: None, max: Some(1.0) });
            back.push(Op::Curve([*a, *b, *c].map(|g| crate::clf::Curve::Pow(g, 0, true))))
        }
        [Trc::Table(a), Trc::Table(b), Trc::Table(c)] => {
            ensure!(a.len() == b.len() && a.len() == c.len(), "the curves of the profile are of different lengths");
            back.push(Op::Lut1 { rows: Arc::new((0..a.len()).map(|i| [a[i], b[i], c[i]]).collect()), from: [0.0; 3], to: [1.0; 3], half: false, back: false })
        }
        _ => bail!("all curves of the profile are of one kind"),
    }
    back.extend([Op::Matrix(m), Op::Matrix(D50_TO_D65)]);
    let fwd = super::ops::inverted(&back)?;
    // (the inverse of the clamp below 1 is applied last, as OpenColorIO does)
    Ok(fwd)
}
