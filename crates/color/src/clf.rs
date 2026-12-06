//! Common LUT Format (SMPTE ST 2136-1, Academy/ASC): a list of processes in XML. Read: ranges, matrices, 1D and 3D LUTs, CDLs, logarithms, exponents; what a
//! shaper and a cube can hold exactly stays exact, the rest is baked into them. Written: what a `Lut` holds, exactly.
use crate::Lut;
use pn_base::*;

/// One process. Everything is in the units of 0 to 1; what the file says in code values has been scaled.
#[derive(Clone, Debug)]
pub(crate) enum Op {
    Range { scale: [f64; 2], min: Option<f64>, max: Option<f64> },
    Matrix([[f64; 4]; 3]),
    /// Rows of rgb over 0..1, or over every half float there is.
    Lut1 { rows: Vec<[f32; 3]>, half: bool },
    /// Red fastest.
    Lut3 { n: usize, table: Vec<[f32; 3]> },
    /// Slope, offset and power; saturation is a matrix beside it.
    Cdl { slope: [f64; 3], offset: [f64; 3], power: [f64; 3], forward: bool, clamp: bool },
    Curve([Curve; 3]),
}
#[derive(Copy, Clone, Debug)]
pub enum Curve {
    /// base, forward (to the logarithm)
    Plain(f64, bool),
    /// lin slope, lin offset, log slope, log offset, base, break (with the slope below it), forward
    Log { lin: [f64; 2], log: [f64; 2], base: f64, brk: Option<(f64, f64)>, forward: bool },
    /// exponent, what becomes of values below 0: 0 = they are 0, 1 = mirrored, 2 = as they are
    Pow(f64, u8, bool),
    /// exponent, offset: a straight line below; mirrored
    Mon(f64, f64, bool, bool),
}
impl Curve {
    pub(crate) fn apply(&self, x: f64) -> f64 {
        match *self {
            // (the smallest normal float, as ST 2136-1 has it in its logarithms)
            Curve::Plain(b, true) => x.max(f32::MIN_POSITIVE as f64).ln() / b.ln(),
            Curve::Plain(b, false) => b.powf(x),
            Curve::Log { lin, log, base, brk, forward } => {
                let curve = |x: f64| log[0] * (lin[0] * x + lin[1]).max(f32::MIN_POSITIVE as f64).ln() / base.ln() + log[1];
                match (forward, brk) {
                    (true, Some((at, slope))) if x <= at => curve(at) + slope * (x - at),
                    (true, _) => curve(x),
                    (false, Some((at, slope))) if x <= curve(at) => at + (x - curve(at)) / slope,
                    (false, _) => (base.powf((x - log[1]) / log[0]) - lin[1]) / lin[0],
                }
            }
            Curve::Pow(g, below, forward) => {
                let g = if forward { g } else { 1.0 / g };
                match below {
                    0 => x.max(0.0).powf(g),
                    1 => x.abs().powf(g).copysign(x),
                    _ if x <= 0.0 => x,
                    _ => x.powf(g),
                }
            }
            Curve::Mon(g, o, forward, mirror) => {
                if mirror && x < 0.0 {
                    return -Curve::Mon(g, o, forward, false).apply(-x);
                }
                // where the line meets the curve
                let at = o / (g - 1.0);
                let slope = (g - 1.0) / o * (o * g / ((g - 1.0) * (1.0 + o))).powf(g);
                if forward {
                    if x >= at { ((x + o) / (1.0 + o)).powf(g) } else { x * slope }
                } else if x >= at * slope {
                    (1.0 + o) * x.powf(1.0 / g) - o
                } else {
                    x / slope
                }
            }
        }
    }
}
fn row(rows: &[[f32; 3]], x: f64, c: usize) -> f64 {
    let m = rows.len() - 1;
    let p = x.clamp(0.0, 1.0) * m as f64;
    let i = (p as usize).min(m.saturating_sub(1));
    let (a, b) = (rows[i][c] as f64, rows[(i + 1).min(m)][c] as f64);
    a + (b - a) * (p - i as f64)
}
pub(crate) fn half(x: f64) -> u16 {
    // nearest below in size, for a table over every half float
    let f = (x as f32).clamp(-65504.0, 65504.0);
    let b = f.to_bits();
    let (sign, e, m) = ((b >> 16) as u16 & 0x8000, (b >> 23 & 0xff) as i32 - 127, b & 0x7f_ffff);
    match e {
        _ if e >= -14 => sign | (((e + 15) as u16) << 10) | (m >> 13) as u16,
        _ if e >= -25 => sign | ((0x80_0000 | m) >> (-e - 1)) as u16,
        _ => sign,
    }
}
pub(crate) fn unhalf(h: u16) -> f64 {
    let (s, e, m) = (if h & 0x8000 != 0 { -1.0 } else { 1.0 }, (h >> 10 & 31) as i32, (h & 1023) as f64);
    s * match e {
        0 => m * 2f64.powi(-24),
        _ => (1.0 + m / 1024.0) * 2f64.powi(e - 15),
    }
}
impl Op {
    /// Every channel by itself.
    fn apart(&self) -> bool {
        match self {
            Op::Range { .. } | Op::Lut1 { .. } | Op::Curve(_) | Op::Cdl { .. } => true,
            Op::Matrix(m) => (0..3).all(|r| (0..3).all(|c| r == c || m[r][c] == 0.0)),
            Op::Lut3 { .. } => false,
        }
    }
    fn apply(&self, v: [f64; 3]) -> [f64; 3] {
        match self {
            Op::Range { scale, min, max } => v.map(|x| (x * scale[0] + scale[1]).max(min.unwrap_or(f64::MIN)).min(max.unwrap_or(f64::MAX))),
            Op::Matrix(m) => std::array::from_fn(|r| m[r][0] * v[0] + m[r][1] * v[1] + m[r][2] * v[2] + m[r][3]),
            Op::Lut1 { rows, half: false } => std::array::from_fn(|c| row(rows, v[c], c)),
            Op::Lut1 { rows, .. } => std::array::from_fn(|c| {
                let h = half(v[c]);
                let up = if h & 0x7fff < 0x7bff { h + 1 } else { h };
                let (a, b) = (unhalf(h), unhalf(up));
                let t = if a == b { 0.0 } else { ((v[c] - a) / (b - a)).clamp(0.0, 1.0) };
                let (x, y) = (rows[h as usize][c] as f64, rows[up as usize][c] as f64);
                x + (y - x) * t
            }),
            Op::Lut3 { n, table } => {
                let at = |i: [usize; 3]| table[i[2] * n * n + i[1] * n + i[0]];
                let p = v.map(|x| x.clamp(0.0, 1.0) * (n - 1) as f64);
                let i = p.map(|x| (x as usize).min(n - 2));
                let f: [f64; 3] = std::array::from_fn(|c| p[c] - i[c] as f64);
                // tetrahedral: along the axes from the largest share to the smallest
                let mut order = [0, 1, 2];
                order.sort_by(|a, b| f[*b].total_cmp(&f[*a]));
                let mut k = i;
                let mut last = at(k).map(f64::from);
                let mut out = last;
                for a in order {
                    k[a] += 1;
                    let next = at(k).map(f64::from);
                    for c in 0..3 {
                        out[c] += f[a] * (next[c] - last[c])
                    }
                    last = next
                }
                out
            }
            Op::Cdl { slope, offset, power, forward, clamp } => {
                let hold = |x: f64| if *clamp { x.clamp(0.0, 1.0) } else { x };
                let pow = |x: f64, p: f64| if x >= 0.0 { x.powf(p) } else { x };
                match forward {
                    true => std::array::from_fn(|c| pow(hold(v[c] * slope[c] + offset[c]), power[c])),
                    false => std::array::from_fn(|c| hold((pow(hold(v[c]), 1.0 / power[c]) - offset[c]) / slope[c])),
                }
            }
            Op::Curve(c) => std::array::from_fn(|k| c[k].apply(v[k])),
        }
    }
}
// ------------------------------------------------------------------ XML, as much as is needed
struct Tag<'a> {
    name: &'a str,
    attrs: Vec<(&'a str, String)>,
    /// Between its beginning and its end.
    body: &'a str,
}
impl Tag<'_> {
    fn attr(&self, k: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.0 == k).map(|a| a.1.as_str())
    }
    fn number(&self, k: &str) -> Result<Option<f64>> {
        self.attr(k).map(|t| t.trim().parse::<f64>().ok().filter(|v| v.is_finite()).with_context(|| format!("the value of {} {k} is no number: {t}", self.name))).transpose()
    }
}
fn plain(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}
fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}
/// Elements that stand directly in a text, in their order.
fn children(text: &str) -> Result<Vec<Tag<'_>>> {
    let mut out = vec![];
    let mut at = 0;
    while let Some(i) = text[at..].find('<').map(|i| i + at) {
        let rest = &text[i..];
        if let Some(skip) = [("<!--", "-->"), ("<?", "?>"), ("<![CDATA[", "]]>"), ("<!", ">")].iter().find_map(|(a, b)| rest.strip_prefix(a).map(|r| r.find(b).map(|e| a.len() + e + b.len()))) {
            at = i + skip.context("a comment in it does not end")?;
            continue;
        }
        ensure!(!rest.starts_with("</"), "an element ends that has not begun: {}", &rest[..rest.len().min(30)].lines().next().unwrap_or(""));
        let close = rest.find('>').context("a tag in it does not end")?;
        let inside = &rest[1..close];
        let (inside, empty) = match inside.strip_suffix('/') {
            Some(s) => (s, true),
            None => (inside, false),
        };
        let name = inside.split(|c: char| c.is_whitespace()).next().unwrap_or("");
        ensure!(!name.is_empty(), "a tag in it has no name");
        let mut attrs = vec![];
        let mut a = inside[name.len()..].trim_start();
        while let Some(eq) = a.find('=') {
            let k = a[..eq].trim();
            let v = a[eq + 1..].trim_start();
            let q = v.chars().next().filter(|c| *c == '"' || *c == '\'').with_context(|| format!("the value of {name} {k} has no quotes"))?;
            let end = v[1..].find(q).with_context(|| format!("the value of {name} {k} does not end"))?;
            attrs.push((local(k), plain(&v[1..1 + end])));
            a = v[end + 2..].trim_start()
        }
        let start = i + close + 1;
        if empty {
            out.push(Tag { name: local(name), attrs, body: "" });
            at = start;
            continue;
        }
        // the end of this element: elements of its name may stand in it
        let (mut depth, mut p) = (1, start);
        let end = loop {
            let j = text[p..].find('<').map(|j| j + p).with_context(|| format!("the element {name} does not end"))?;
            let r = &text[j..];
            let stop = |r: &str, n: &str| r.strip_prefix(n).is_some_and(|x| x.starts_with(|c: char| c.is_whitespace() || c == '>' || c == '/'));
            if r.strip_prefix("</").is_some_and(|r| stop(r, name)) {
                depth -= 1;
                if depth == 0 {
                    break j;
                }
            } else if stop(&r[1..], name) && !r[..r.find('>').unwrap_or(0)].ends_with('/') {
                depth += 1
            }
            p = j + 1
        };
        out.push(Tag { name: local(name), attrs, body: &text[start..end] });
        at = end + text[end..].find('>').with_context(|| format!("the element {name} does not end"))? + 1
    }
    Ok(out)
}
fn numbers(s: &str) -> Result<Vec<f64>> {
    s.split(|c: char| c.is_whitespace() || c == ',').filter(|t| !t.is_empty()).map(|t| t.parse::<f64>().ok().filter(|v| v.is_finite()).with_context(|| format!("the list holds '{t}', which is no number"))).collect()
}
fn depth(t: &Tag, k: &str) -> Result<f64> {
    Ok(match t.attr(k).unwrap_or("32f") {
        "8i" => 255.0,
        "10i" => 1023.0,
        "12i" => 4095.0,
        "16i" => 65535.0,
        "16f" | "32f" => 1.0,
        other => bail!("the value of {} {k} is {other}: 8i, 10i, 12i, 16i, 16f and 32f are known", t.name),
    })
}
fn array(t: &Tag) -> Result<(Vec<usize>, Vec<f64>)> {
    let list = children(t.body)?;
    let a = list.iter().find(|x| x.name == "Array").with_context(|| format!("the process {} has no Array", t.name))?;
    let dim: Vec<usize> = a.attr("dim").with_context(|| format!("the Array of {} has no dim", t.name))?.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    Ok((dim, numbers(a.body)?))
}
fn curve(t: &Tag) -> Result<[Curve; 3]> {
    let style = t.attr("style").unwrap_or("").to_string();
    let list = children(t.body)?;
    let params: Vec<&Tag> = list.iter().filter(|x| x.name == "LogParams" || x.name == "ExponentParams").collect();
    let of = |p: Option<&Tag>| -> Result<Curve> {
        let num = |k: &str, d: f64| -> Result<f64> { Ok(p.map(|p| p.number(k)).transpose()?.flatten().unwrap_or(d)) };
        let log = |forward: bool, brk: Option<(f64, f64)>| -> Result<Curve> {
            Ok(Curve::Log { lin: [num("linSideSlope", 1.0)?, num("linSideOffset", 0.0)?], log: [num("logSideSlope", 1.0)?, num("logSideOffset", 0.0)?], base: num("base", 2.0)?, brk, forward })
        };
        // a straight line below a break goes on as steep as the curve is there, unless it says otherwise
        let camera = |forward: bool| -> Result<Curve> {
            let at = p.map(|p| p.number("linSideBreak")).transpose()?.flatten().context("a camera Log needs linSideBreak")?;
            let (a, b, c, base) = (num("linSideSlope", 1.0)?, num("linSideOffset", 0.0)?, num("logSideSlope", 1.0)?, num("base", 2.0)?);
            let slope = num("linearSlope", c * a / ((a * at + b) * base.ln()))?;
            log(forward, Some((at, slope)))
        };
        let g = || p.map(|p| p.number("exponent")).transpose().map(|v| v.flatten()).and_then(|v| v.with_context(|| format!("the style {style} needs an exponent")));
        Ok(match style.as_str() {
            "log10" => Curve::Plain(10.0, true),
            "antiLog10" => Curve::Plain(10.0, false),
            "log2" => Curve::Plain(2.0, true),
            "antiLog2" => Curve::Plain(2.0, false),
            "linToLog" => log(true, None)?,
            "logToLin" => log(false, None)?,
            "cameraLinToLog" => camera(true)?,
            "cameraLogToLin" => camera(false)?,
            "basicFwd" => Curve::Pow(g()?, 0, true),
            "basicRev" => Curve::Pow(g()?, 0, false),
            "basicMirrorFwd" => Curve::Pow(g()?, 1, true),
            "basicMirrorRev" => Curve::Pow(g()?, 1, false),
            "basicPassThruFwd" => Curve::Pow(g()?, 2, true),
            "basicPassThruRev" => Curve::Pow(g()?, 2, false),
            "monCurveFwd" | "monCurveRev" | "monCurveMirrorFwd" | "monCurveMirrorRev" => {
                let (g, o) = (g()?, num("offset", 0.0)?);
                let forward = style.ends_with("Fwd");
                ensure!(g >= 1.0 && o >= 0.0, "the exponent {g} and the offset {o} of {style} make no curve");
                if o == 0.0 || g == 1.0 { Curve::Pow(g, style.contains("Mirror") as u8, forward) } else { Curve::Mon(g, o, forward, style.contains("Mirror")) }
            }
            other => bail!("the style '{other}' of {} is not known", t.name),
        })
    };
    let one = |c: &str| of(params.iter().find(|p| p.attr("channel") == Some(c)).or(params.iter().find(|p| p.attr("channel").is_none())).copied());
    Ok([one("R")?, one("G")?, one("B")?])
}
fn ops(t: &Tag) -> Result<Vec<Op>> {
    if t.attr("bypass").is_some_and(|b| b.eq_ignore_ascii_case("true")) {
        return Ok(vec![]);
    }
    let (di, dn) = (depth(t, "inBitDepth")?, depth(t, "outBitDepth")?);
    Ok(vec![match t.name {
        "Range" => {
            let list = children(t.body)?;
            let get = |k: &str| -> Result<Option<f64>> { list.iter().find(|x| x.name == k).map(|x| numbers(x.body).and_then(|v| v.first().copied().with_context(|| format!("the element {k} is empty")))).transpose() };
            let (a, b, c, d) = (get("minInValue")?, get("maxInValue")?, get("minOutValue")?, get("maxOutValue")?);
            let clamp = t.attr("style").is_none_or(|s| !s.eq_ignore_ascii_case("noClamp"));
            let (mut scale, mut lo, mut hi) = ([1.0, 0.0], None, None);
            if let (Some(a), Some(b), Some(c), Some(d)) = (a, b, c, d) {
                ensure!(b > a, "Range: maxInValue must exceed minInValue");
                let k = (d / dn - c / dn) / (b / di - a / di);
                scale = [k, c / dn - k * a / di];
            }
            if clamp {
                (lo, hi) = (c.map(|c| c / dn).or(a.map(|a| a / di)), d.map(|d| d / dn).or(b.map(|b| b / di)))
            }
            Op::Range { scale, min: lo, max: hi }
        }
        "Matrix" => {
            let (dim, v) = array(t)?;
            let w = match (&dim[..], v.len()) {
                ([3, 3] | [3, 3, 3], 9) => 3,
                ([3, 4] | [3, 4, 3], 12) => 4,
                _ => bail!("Matrix: dim {dim:?} with {} numbers: 3 3 and 3 4 are known", v.len()),
            };
            Op::Matrix(std::array::from_fn(|r| std::array::from_fn(|c| if c == 3 { if w == 4 { v[r * 4 + 3] / dn } else { 0.0 } } else { v[r * w + c] * di / dn })))
        }
        "LUT1D" => {
            let (dim, v) = array(t)?;
            let (n, k) = match &dim[..] {
                [n, k] if matches!(k, 1 | 3) && v.len() == n * k => (*n, *k),
                _ => bail!("LUT1D: dim {dim:?} with {} numbers", v.len()),
            };
            ensure!((2..=65536).contains(&n), "LUT1D: {n} entries: 2 to 65536 are read");
            ensure!(t.attr("rawHalfs").is_none_or(|r| !r.eq_ignore_ascii_case("true")), "LUT1D rawHalfs is not read");
            let half = t.attr("halfDomain").is_some_and(|r| r.eq_ignore_ascii_case("true"));
            ensure!(!half || n == 65536, "LUT1D over half floats has 65536 entries, not {n}");
            Op::Lut1 { rows: (0..n).map(|i| std::array::from_fn(|c| (v[i * k + if k == 3 { c } else { 0 }] / dn) as f32)).collect(), half }
        }
        "LUT3D" => {
            let (dim, v) = array(t)?;
            let n = match &dim[..] {
                [a, b, c, 3] if a == b && b == c => *a,
                _ => bail!("LUT3D: dim {dim:?}: the same size three times, and 3"),
            };
            ensure!((2..=256).contains(&n) && v.len() == n * n * n * 3, "LUT3D: {} numbers for {n} a side", v.len());
            // blue changes fastest in the file
            let mut table = vec![[0.0; 3]; n * n * n];
            for (i, x) in v.chunks_exact(3).enumerate() {
                let (r, g, b) = (i / (n * n), i / n % n, i % n);
                table[b * n * n + g * n + r] = [0, 1, 2].map(|c| (x[c] / dn) as f32)
            }
            Op::Lut3 { n, table }
        }
        "ASC_CDL" => {
            let list = children(t.body)?;
            let inner = |outer: &str, k: &str| -> Result<Option<Vec<f64>>> {
                let Some(o) = list.iter().find(|x| x.name == outer) else { return Ok(None) };
                children(o.body)?.iter().find(|x| x.name == k).map(|x| numbers(x.body)).transpose()
            };
            let three = |k: &str, d: f64| -> Result<[f64; 3]> {
                let v = inner("SOPNode", k)?.unwrap_or(vec![d; 3]);
                v.try_into().ok().with_context(|| format!("ASC_CDL {k} is three numbers"))
            };
            let sat = inner("SatNode", "Saturation")?.and_then(|v| v.first().copied()).unwrap_or(1.0);
            let style = t.attr("style").unwrap_or("Fwd");
            let forward = match style {
                "Fwd" | "v1.2_Fwd" | "FwdNoClamp" | "noClampFwd" => true,
                "Rev" | "v1.2_Rev" | "RevNoClamp" | "noClampRev" => false,
                other => bail!("the style '{other}' of ASC_CDL is not known"),
            };
            let (slope, offset, power) = (three("Slope", 1.0)?, three("Offset", 0.0)?, three("Power", 1.0)?);
            ensure!(forward || sat > 0.0 && slope.iter().chain(&power).all(|v| *v > 0.0), "an ASC_CDL with a 0 cannot be turned round");
            let clamp = !style.to_ascii_lowercase().contains("noclamp");
            let sop = Op::Cdl { slope, offset, power, forward, clamp };
            if sat == 1.0 {
                return Ok(vec![sop]);
            }
            let (k, luma) = (if forward { sat } else { 1.0 / sat }, [0.2126, 0.7152, 0.0722]);
            let m = Op::Matrix(std::array::from_fn(|r| std::array::from_fn(|c| if c == 3 { 0.0 } else { (1.0 - k) * luma[c] + if r == c { k } else { 0.0 } })));
            let hold = || clamp.then_some(Op::Range { scale: [1.0, 0.0], min: Some(0.0), max: Some(1.0) });
            return Ok(if forward { [Some(sop), Some(m), hold()].into_iter().flatten().collect() } else { [hold(), Some(m), Some(sop)].into_iter().flatten().collect() });
        }
        "Log" | "Exponent" => {
            // (they are of values from 0 to 1 at every depth)
            Op::Curve(curve(t)?)
        }
        "Description" | "Info" | "InputDescriptor" | "OutputDescriptor" => return Ok(vec![]),
        other => bail!("a process '{other}' is not read"),
    }])
}
/// How large the cube and the shaper of a baked list are.
const SIDE: usize = 65;
const ROWS: usize = 65536;
/// The processes of a list, as they are.
pub(crate) fn processes(text: &str) -> Result<Vec<Op>> {
    let top = children(text)?;
    let list = top.iter().find(|t| t.name == "ProcessList").context("not a CLF file: no ProcessList")?;
    Ok(children(list.body)?.iter().map(ops).collect::<Result<Vec<_>>>()?.into_iter().flatten().collect())
}
/// Reads a process list. The second is what of it was baked: a cube cannot hold it exactly.
pub fn parse(text: &str) -> Result<(Lut, bool)> {
    let top = children(text)?;
    let list = top.iter().find(|t| t.name == "ProcessList").context("not a CLF file: no ProcessList")?;
    let title = list.attr("name").or(list.attr("id")).unwrap_or("").to_string();
    let ops: Vec<Op> = children(list.body)?.iter().map(ops).collect::<Result<Vec<_>>>()?.into_iter().flatten().collect();
    ensure!(!ops.is_empty(), "the ProcessList is empty");
    // what a Lut is: (a range), a table per channel, (a range), a cube
    // what takes a domain to 0..1, where a table holds it
    let domain = |o: &Op| -> Option<([f32; 3], [f32; 3])> {
        let of = |k: [f64; 3], o: [f64; 3]| k.iter().all(|k| *k > 0.0).then(|| (std::array::from_fn(|c| (-o[c] / k[c]) as f32), std::array::from_fn(|c| ((1.0 - o[c]) / k[c]) as f32)));
        match o {
            Op::Range { scale, min, max } if min.is_none_or(|m| m <= 0.0) && max.is_none_or(|m| m >= 1.0) => of([scale[0]; 3], [scale[1]; 3]),
            Op::Matrix(m) if o.apart() => of(std::array::from_fn(|c| m[c][c]), std::array::from_fn(|c| m[c][3])),
            _ => None,
        }
    };
    let mut l = Lut { title: title.clone(), ..Default::default() };
    let mut rest = &ops[..];
    let mut exact = true;
    if let [r, Op::Lut1 { half: false, .. }, ..] = rest
        && let Some((a, b)) = domain(r)
    {
        (l.shaper_min, l.shaper_max) = (a, b);
        rest = &rest[1..]
    }
    if let [Op::Lut1 { rows, half: false }, ..] = rest {
        l.shaper = rows.clone();
        rest = &rest[1..]
    }
    if let [r, Op::Lut3 { .. }] = rest
        && let Some((a, b)) = domain(r)
    {
        (l.min, l.max) = (a, b);
        rest = &rest[1..]
    }
    match rest {
        [] if !l.shaper.is_empty() => {}
        [Op::Lut3 { n, table }] => (l.n, l.table) = (*n, table.clone()),
        _ => exact = false,
    }
    if exact {
        return Ok((l, false));
    }
    let run = |ops: &[Op], v: [f64; 3]| ops.iter().fold(v, |v, o| o.apply(v));
    // everything that keeps the channels apart is a fine table, the rest a cube over what that gives
    let apart = ops.iter().position(|o| !o.apart()).unwrap_or(ops.len());
    let finite = |v: [f64; 3]| v.map(|x| if x.is_finite() { x.clamp(-1e6, 1e6) as f32 } else { 0.0 });
    let mut out = Lut { title, ..Default::default() };
    out.shaper = (0..ROWS).map(|i| finite(run(&ops[..apart], [i as f64 / (ROWS - 1) as f64; 3]))).collect();
    if apart < ops.len() {
        // (a cube has its domain per channel)
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for r in &out.shaper {
            for c in 0..3 {
                (lo[c], hi[c]) = (lo[c].min(r[c]), hi[c].max(r[c]))
            }
        }
        for c in 0..3 {
            if hi[c] <= lo[c] {
                hi[c] = lo[c] + 1.0
            }
        }
        (out.min, out.max, out.n) = (lo, hi, SIDE);
        let at = |c: usize, i: usize| lo[c] as f64 + (hi[c] - lo[c]) as f64 * i as f64 / (SIDE - 1) as f64;
        out.table = (0..SIDE * SIDE * SIDE).map(|i| finite(run(&ops[apart..], [at(0, i % SIDE), at(1, i / SIDE % SIDE), at(2, i / SIDE / SIDE)]))).collect()
    }
    Ok((out, true))
}
/// The codes of a space -> light of ACES2065-1, for programs that have no name for it: its curve as a table that has every code of 10 bits, then its primaries.
pub fn input_transform(s: &crate::SpaceDef) -> String {
    use std::fmt::Write;
    const CODES: usize = 4 * 1023 + 1;
    let mut t = String::new();
    let name = s.name.replace('&', "&amp;");
    let _ = writeln!(t, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ProcessList xmlns=\"urn:AMPAS:CLF:v3.0\" id=\"{}_to_ACES2065-1\" name=\"{name} to ACES2065-1\" compCLFversion=\"3.0\">", s.id);
    let _ = writeln!(t, "  <InputDescriptor>{name}</InputDescriptor>\n  <OutputDescriptor>ACES2065-1</OutputDescriptor>");
    let _ = writeln!(t, "  <LUT1D id=\"p1\" inBitDepth=\"32f\" outBitDepth=\"32f\" interpolation=\"linear\">\n    <Array dim=\"{CODES} 1\">");
    for i in 0..CODES {
        let _ = writeln!(t, "{}", s.space.tf.decode(i as f64 / (CODES - 1) as f64) as f32);
    }
    let m = s.space.gamut.to(crate::Gamut::Ap0).0;
    let _ = writeln!(t, "    </Array>\n  </LUT1D>\n  <Matrix id=\"p2\" inBitDepth=\"32f\" outBitDepth=\"32f\">\n    <Array dim=\"3 3\">\n{} {} {}\n{} {} {}\n{} {} {}\n    </Array>\n  </Matrix>\n</ProcessList>", m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7], m[8]);
    t
}
/// A look that other programs of ACES read: light of ACES2065-1 -> ACEScct, the table (which is of it), and back.
pub fn aces_look(l: &Lut, name: &str) -> Result<String> {
    use std::fmt::Write;
    ensure!(l.is_3d() && l.shaper.is_empty(), "a look is a cube of ACEScct");
    let name = name.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;");
    let matrix = |from: crate::Gamut, to: crate::Gamut| {
        let m = from.to(to).0;
        format!("  <Matrix inBitDepth=\"32f\" outBitDepth=\"32f\">\n    <Array dim=\"3 3\">\n{} {} {}\n{} {} {}\n{} {} {}\n    </Array>\n  </Matrix>\n", m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7], m[8])
    };
    // ACEScct (Academy S-2016-001): 2^-7 is where its line begins
    let log = |style: &str| format!("  <Log inBitDepth=\"32f\" outBitDepth=\"32f\" style=\"{style}\">\n    <LogParams base=\"2\" logSideSlope=\"{}\" logSideOffset=\"{}\" linSideSlope=\"1\" linSideOffset=\"0\" linSideBreak=\"0.0078125\"/>\n  </Log>\n", 1.0 / 17.52, 9.72 / 17.52);
    let mut s = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ProcessList xmlns=\"urn:AMPAS:CLF:v3.0\" id=\"{name}\" name=\"{name}\" compCLFversion=\"3.0\">\n  <InputDescriptor>ACES2065-1</InputDescriptor>\n  <OutputDescriptor>ACES2065-1</OutputDescriptor>\n");
    s += &matrix(crate::Gamut::Ap0, crate::Gamut::Ap1);
    s += &log("cameraLinToLog");
    let n = l.n;
    let _ = writeln!(s, "  <LUT3D inBitDepth=\"32f\" outBitDepth=\"32f\" interpolation=\"tetrahedral\">\n    <Array dim=\"{n} {n} {n} 3\">");
    for (r, g, b) in (0..n).flat_map(|r| (0..n).flat_map(move |g| (0..n).map(move |b| (r, g, b)))) {
        let v = l.table[b * n * n + g * n + r];
        let _ = writeln!(s, "{} {} {}", v[0], v[1], v[2]);
    }
    s += "    </Array>\n  </LUT3D>\n";
    s += &log("cameraLogToLin");
    s += &matrix(crate::Gamut::Ap1, crate::Gamut::Ap0);
    Ok(s + "</ProcessList>\n")
}
/// The whole of a process list for one colour.
pub struct Chain(Vec<Op>);
impl Chain {
    pub fn parse(text: &str) -> Result<Chain> {
        let v = processes(text)?;
        ensure!(!v.is_empty(), "the ProcessList is empty");
        Ok(Chain(v))
    }
    pub fn apply(&self, v: [f64; 3]) -> [f64; 3] {
        self.0.iter().fold(v, |v, o| o.apply(v))
    }
}
/// A LUT as a process list: exactly what it holds.
pub fn write(l: &Lut) -> Result<String> {
    use std::fmt::Write;
    ensure!(!l.shaper.is_empty() || l.is_3d(), "the LUT is empty");
    let esc = |s: &str| s.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;");
    let mut s = String::new();
    let _ = writeln!(s, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<ProcessList xmlns=\"urn:AMPAS:CLF:v3.0\" id=\"{0}\" name=\"{0}\" compCLFversion=\"3.0\">", esc(&l.title));
    let mut id = 0;
    let range = |s: &mut String, id: &mut u32, lo: [f32; 3], hi: [f32; 3]| {
        if lo == [0.0; 3] && hi == [1.0; 3] {
            return;
        }
        *id += 1;
        if lo[0] == lo[1] && lo[1] == lo[2] && hi[0] == hi[1] && hi[1] == hi[2] {
            let _ = writeln!(s, "  <Range id=\"p{id}\" inBitDepth=\"32f\" outBitDepth=\"32f\">\n    <minInValue>{}</minInValue>\n    <maxInValue>{}</maxInValue>\n    <minOutValue>0</minOutValue>\n    <maxOutValue>1</maxOutValue>\n  </Range>", lo[0], hi[0]);
        } else {
            let k: [f64; 3] = std::array::from_fn(|c| 1.0 / (hi[c] as f64 - lo[c] as f64));
            let o: [f64; 3] = std::array::from_fn(|c| -lo[c] as f64 * k[c]);
            let _ = writeln!(s, "  <Matrix id=\"p{id}\" inBitDepth=\"32f\" outBitDepth=\"32f\">\n    <Array dim=\"3 4\">\n{} 0 0 {}\n0 {} 0 {}\n0 0 {} {}\n    </Array>\n  </Matrix>", k[0], o[0], k[1], o[1], k[2], o[2]);
        }
    };
    if !l.shaper.is_empty() {
        range(&mut s, &mut id, l.shaper_min, l.shaper_max);
        id += 1;
        let _ = writeln!(s, "  <LUT1D id=\"p{id}\" inBitDepth=\"32f\" outBitDepth=\"32f\" interpolation=\"linear\">\n    <Array dim=\"{} 3\">", l.shaper.len());
        for v in &l.shaper {
            let _ = writeln!(s, "{} {} {}", v[0], v[1], v[2]);
        }
        s.push_str("    </Array>\n  </LUT1D>\n")
    }
    if l.is_3d() {
        range(&mut s, &mut id, l.min, l.max);
        id += 1;
        let n = l.n;
        let _ = writeln!(s, "  <LUT3D id=\"p{id}\" inBitDepth=\"32f\" outBitDepth=\"32f\" interpolation=\"tetrahedral\">\n    <Array dim=\"{n} {n} {n} 3\">");
        for r in 0..n {
            for g in 0..n {
                for b in 0..n {
                    let v = l.table[b * n * n + g * n + r];
                    let _ = writeln!(s, "{} {} {}", v[0], v[1], v[2]);
                }
            }
        }
        s.push_str("    </Array>\n  </LUT3D>\n")
    }
    s.push_str("</ProcessList>\n");
    Ok(s)
}
