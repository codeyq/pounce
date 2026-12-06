//! LUT files that are tables of text: da Vinci .dat, Pandora .mga and .m3d, Panasonic .vlt.
use crate::Lut;
use pn_base::*;

/// What is read, by the end of the file name.
pub const FILES: [&str; 11] = ["cube", "3dl", "spi3d", "spi1d", "dat", "mga", "m3d", "vlt", "clf", "ctf", "dcp"];
/// What is written.
pub const WRITTEN: [&str; 2] = ["cube", "clf"];

fn cube_side(k: usize) -> Option<usize> {
    let n = (k as f64).cbrt().round() as usize;
    ((2..=256).contains(&n) && n * n * n == k).then_some(n)
}
fn numbers(l: &str) -> Option<Vec<f32>> {
    l.split(|c: char| c.is_whitespace() || c == ',').filter(|t| !t.is_empty()).map(|t| t.parse::<f32>().ok().filter(|v| v.is_finite())).collect()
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
/// da Vinci .dat: `3DLUTSIZE n` (33 without it), three shares a line, blue fastest.
pub fn parse_dat(text: &str) -> Result<Lut> {
    let (mut n, mut title) = (33, String::new());
    let mut rows = vec![];
    for (i, l) in text.lines().enumerate() {
        let l = l.trim();
        if l.is_empty() {
            continue;
        }
        if let Some(c) = l.strip_prefix('#') {
            if title.is_empty() {
                title = c.trim().into()
            }
            continue;
        }
        if let Some(r) = l.get(..9).filter(|k| k.eq_ignore_ascii_case("3DLUTSIZE")).map(|_| &l[9..]) {
            n = r.trim().parse().ok().filter(|n| (2..=256).contains(n)).with_context(|| format!("line {}: bad 3DLUTSIZE", i + 1))?;
            continue;
        }
        match numbers(l) {
            Some(v) if v.len() == 3 => rows.push([v[0], v[1], v[2]]),
            _ => bail!("line {}: expected 3 numbers", i + 1),
        }
    }
    ensure!(rows.len() == n * n * n, "the .dat holds {} entries, {n} a side are {}", rows.len(), n * n * n);
    Ok(Lut { n, title, table: from_blue_fast(n, &rows), ..Default::default() })
}
/// Pandora .mga and .m3d: `in` entries, `out` values, `values red green blue`; a line has the number of the entry in front (mga) or not, blue fastest.
pub fn parse_pandora(text: &str) -> Result<Lut> {
    let (mut entries, mut values, mut order) = (None::<usize>, None::<f32>, [0usize, 1, 2]);
    let mut rows: Vec<[f32; 3]> = vec![];
    for (i, l) in text.lines().enumerate() {
        let l = l.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let bad = || format!("line {}: '{l}' is not understood", i + 1);
        let w: Vec<&str> = l.split_whitespace().collect();
        match w[0].to_ascii_lowercase().as_str() {
            "channel" => ensure!(w.get(1).is_some_and(|c| c.eq_ignore_ascii_case("3d")), "only 3D tables are read: {l}"),
            "in" => entries = Some(w.get(1).and_then(|v| v.parse().ok()).with_context(bad)?),
            "out" => values = Some(w.get(1).and_then(|v| v.parse().ok()).filter(|v| *v > 1.0).with_context(bad)?),
            "format" => ensure!(w.get(1).is_some_and(|c| c.eq_ignore_ascii_case("lut")), "only format lut is read: {l}"),
            "values" => {
                let of = |c: &str| w[1..].iter().position(|x| x.to_ascii_lowercase().starts_with(c)).with_context(bad);
                order = [of("r")?, of("g")?, of("b")?]
            }
            _ => {
                let v = numbers(l).filter(|v| v.len() == 3 || v.len() == 4).with_context(|| format!("line {}: expected 3 or 4 numbers", i + 1))?;
                let v = &v[v.len() - 3..];
                rows.push(order.map(|k| v[k]))
            }
        }
    }
    let n = cube_side(rows.len()).with_context(|| format!("the table holds {} entries, no cube", rows.len()))?;
    ensure!(entries.is_none_or(|e| e == rows.len()), "the file says {} entries and holds {}", entries.unwrap_or(0), rows.len());
    let most = values.context("the file does not say how many values there are (out)")? - 1.0;
    let peak = rows.iter().flatten().fold(0f32, |a, b| a.max(*b));
    ensure!(peak <= most, "the file says {most} is the largest value but holds {peak}");
    let table = from_blue_fast(n, &rows).into_iter().map(|v| v.map(|x| x / most)).collect();
    Ok(Lut { n, table, ..Default::default() })
}
/// The look file of Panasonic cameras: like a .cube of 17 a side, in 12-bit values.
pub fn parse_vlt(text: &str) -> Result<Lut> {
    let (mut n, mut title) = (17, String::new());
    let mut rows = vec![];
    for (i, l) in text.lines().enumerate() {
        let l = l.trim();
        if l.is_empty() {
            continue;
        }
        if let Some(c) = l.strip_prefix('#') {
            if let Some(q) = c.split_once("source vlt file").and_then(|x| x.1.split('"').nth(1)) {
                title = q.into()
            }
            continue;
        }
        if let Some(r) = l.strip_prefix("LUT_3D_SIZE") {
            n = r.trim().parse().ok().filter(|n| (2..=65).contains(n)).with_context(|| format!("line {}: bad LUT_3D_SIZE", i + 1))?;
            continue;
        }
        // (other words of a .cube)
        if l.split_whitespace().next().is_some_and(|w| w.starts_with(|c: char| c.is_ascii_uppercase()) && w.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')) {
            continue;
        }
        match numbers(l) {
            Some(v) if v.len() == 3 => rows.push([v[0], v[1], v[2]]),
            _ => bail!("line {}: expected 3 numbers", i + 1),
        }
    }
    ensure!(rows.len() == n * n * n, "the .vlt holds {} entries, {n} a side are {}", rows.len(), n * n * n);
    let peak = rows.iter().flatten().fold(0f32, |a, b| a.max(*b));
    ensure!(peak <= 4095.0 && rows.iter().flatten().all(|v| *v >= 0.0), "a .vlt holds values from 0 to 4095");
    Ok(Lut { n, title, table: rows.into_iter().map(|v| v.map(|x| x / 4095.0)).collect(), ..Default::default() })
}
