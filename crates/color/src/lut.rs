//! 1D/3D LUTs: .cube (Adobe/Resolve incl. shaper + LUT_3D_INPUT_RANGE), .3dl, .spi3d/.spi1d (others: `lut_text`, `clf`), tetrahedral sampling, writing. The GPU samples the
//! same tables (`Lut::texels`, `lut3` in color.metal): a shaper or a wide domain is never resampled into another cube.
use pn_base::*;

/// How large a file of a table may be.
pub const MOST: u64 = 256 << 20;
#[derive(Clone, Debug, PartialEq)]
pub struct Lut {
    pub title: String,
    /// Per-channel 1D table applied first (rows of rgb); empty = none.
    pub shaper: Vec<[f32; 3]>,
    pub shaper_min: [f32; 3],
    pub shaper_max: [f32; 3],
    /// 3D table (red fastest), n³ entries; empty = 1D only.
    pub n: usize,
    pub table: Vec<[f32; 3]>,
    pub min: [f32; 3],
    pub max: [f32; 3],
}
impl Default for Lut {
    fn default() -> Self {
        Lut {
            title: String::new(),
            shaper: vec![],
            shaper_min: [0.; 3],
            shaper_max: [1.; 3],
            n: 0,
            table: vec![],
            min: [0.; 3],
            max: [1.; 3],
        }
    }
}
impl Lut {
    pub fn identity(n: usize) -> Lut {
        Lut::from_fn(n, "identity", |v| v)
    }
    pub fn from_fn(n: usize, title: &str, f: impl Fn([f32; 3]) -> [f32; 3]) -> Lut {
        let s = (n - 1) as f32;
        let mut table = Vec::with_capacity(n * n * n);
        for b in 0..n {
            for g in 0..n {
                for r in 0..n {
                    table.push(f([r as f32 / s, g as f32 / s, b as f32 / s]))
                }
            }
        }
        Lut { title: title.into(), n, table, ..Default::default() }
    }
    pub fn is_3d(&self) -> bool {
        self.n >= 2
    }
    fn sample_1d(&self, v: [f32; 3]) -> [f32; 3] {
        if self.shaper.is_empty() {
            return v;
        }
        let m = self.shaper.len() - 1;
        std::array::from_fn(|c| {
            let x = ((v[c] - self.shaper_min[c]) / (self.shaper_max[c] - self.shaper_min[c])).clamp(0.0, 1.0) * m as f32;
            let i = (x as usize).min(m.saturating_sub(1));
            let t = x - i as f32;
            if m == 0 { self.shaper[0][c] } else { self.shaper[i][c] + (self.shaper[i + 1][c] - self.shaper[i][c]) * t }
        })
    }
    /// Reference sampler (tetrahedral), input clamped to the domain.
    pub fn sample(&self, v: [f32; 3]) -> [f32; 3] {
        let v = self.sample_1d(v);
        if !self.is_3d() {
            return v;
        }
        let n = self.n;
        let p: [f32; 3] = std::array::from_fn(|c| ((v[c] - self.min[c]) / (self.max[c] - self.min[c])).clamp(0.0, 1.0) * (n - 1) as f32);
        let i: [usize; 3] = std::array::from_fn(|c| (p[c] as usize).min(n - 2));
        let f: [f32; 3] = std::array::from_fn(|c| p[c] - i[c] as f32);
        let at = |r: usize, g: usize, b: usize| self.table[(i[2] + b) * n * n + (i[1] + g) * n + i[0] + r];
        let (c000, c111) = (at(0, 0, 0), at(1, 1, 1));
        let (a, b, w): ([f32; 3], [f32; 3], [f32; 4]) = if f[0] > f[1] {
            if f[1] > f[2] {
                (at(1, 0, 0), at(1, 1, 0), [1. - f[0], f[0] - f[1], f[1] - f[2], f[2]])
            } else if f[0] > f[2] {
                (at(1, 0, 0), at(1, 0, 1), [1. - f[0], f[0] - f[2], f[2] - f[1], f[1]])
            } else {
                (at(0, 0, 1), at(1, 0, 1), [1. - f[2], f[2] - f[0], f[0] - f[1], f[1]])
            }
        } else if f[2] > f[1] {
            (at(0, 0, 1), at(0, 1, 1), [1. - f[2], f[2] - f[1], f[1] - f[0], f[0]])
        } else if f[2] > f[0] {
            (at(0, 1, 0), at(0, 1, 1), [1. - f[1], f[1] - f[2], f[2] - f[0], f[0]])
        } else {
            (at(0, 1, 0), at(1, 1, 0), [1. - f[1], f[1] - f[0], f[0] - f[2], f[2]])
        };
        std::array::from_fn(|c| c000[c] * w[0] + a[c] * w[1] + b[c] * w[2] + c111[c] * w[3])
    }
    /// What `lut3` in color.metal reads: size of a 3D texture and its texels, x fastest. A cube over 0..1 without shaper is stored as it is
    /// (depth = width). Everything else begins with a header and the shaper rows and has the cube, if there is one, in the slices behind them.
    pub fn texels(&self) -> ([u32; 3], Vec<[f32; 4]>) {
        if self.is_3d() && self.shaper.is_empty() && self.min == [0.; 3] && self.max == [1.; 3] {
            return ([self.n as u32; 3], self.rgba());
        }
        const HEADER: usize = 5;
        let rows = self.shaper.len();
        let side = if self.is_3d() { self.n } else { ((HEADER + rows) as f64).sqrt().ceil() as usize };
        let front = (HEADER + rows).div_ceil(side * side);
        let v4 = |v: [f32; 3]| [v[0], v[1], v[2], 0.0];
        let scale = |lo: [f32; 3], hi: [f32; 3], n: usize| v4(std::array::from_fn(|c| n.saturating_sub(1) as f32 / (hi[c] - lo[c])));
        let mut t = Vec::with_capacity((front + self.n) * side * side);
        t.push([self.n as f32, rows as f32, front as f32, 0.0]);
        t.extend([v4(self.shaper_min), scale(self.shaper_min, self.shaper_max, rows)]);
        t.extend([v4(self.min), scale(self.min, self.max, self.n)]);
        t.extend(self.shaper.iter().map(|r| v4(*r)));
        t.resize(front * side * side, [0.0; 4]);
        t.extend(self.rgba());
        ([side as u32, side as u32, (t.len() / (side * side)) as u32], t)
    }
    pub fn rgba(&self) -> Vec<[f32; 4]> {
        self.table.iter().map(|t| [t[0], t[1], t[2], 1.0]).collect()
    }
    /// As a file of this kind (`lut_text::WRITTEN`).
    pub fn write_as(&self, ext: &str) -> Result<String> {
        self.write_noted(ext, &[])
    }
    /// The same with lines for whoever opens the file: comments of a .cube, descriptions of a .clf.
    pub fn write_noted(&self, ext: &str, notes: &[String]) -> Result<String> {
        let noted = |text: String, line: &dyn Fn(&str) -> String| {
            // (behind what begins the file)
            let head = text.lines().take(if ext == "clf" { 2 } else { 1 }).map(|l| l.len() + 1).sum::<usize>();
            format!("{}{}{}", &text[..head], notes.iter().map(|n| line(&n.replace(['\n', '\r'], " "))).collect::<String>(), &text[head..])
        };
        match ext {
            "cube" => Ok(noted(self.to_cube(), &|n| format!("# {n}\n"))),
            "clf" => Ok(noted(crate::clf::write(self)?, &|n| format!("  <Description>{}</Description>\n", n.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")))),
            e => bail!("LUT files are written as .cube and .clf, not as .{e}"),
        }
    }
    pub fn to_cube(&self) -> String {
        use std::fmt::Write;
        let one = |v: [f32; 3]| v[0] == v[1] && v[1] == v[2];
        let unit = |lo: [f32; 3], hi: [f32; 3]| lo == [0.; 3] && hi == [1.; 3];
        let mut s = String::new();
        let mut line = |k: &str, v: &[f32]| {
            s.push_str(k);
            for x in v {
                let _ = write!(s, " {x:.8}");
            }
            s.push('\n')
        };
        let domain = |line: &mut dyn FnMut(&str, &[f32]), lo: [f32; 3], hi: [f32; 3]| {
            if !unit(lo, hi) {
                line("DOMAIN_MIN", &lo);
                line("DOMAIN_MAX", &hi)
            }
        };
        line(&format!("TITLE \"{}\"", self.title.replace('"', "'")), &[]);
        let mut shaper = std::borrow::Cow::Borrowed(&self.shaper);
        if !shaper.is_empty() {
            line(&format!("LUT_1D_SIZE {}", shaper.len()), &[]);
            let (lo, hi) = (self.shaper_min, self.shaper_max);
            if self.is_3d() && one(lo) && one(hi) { line("LUT_1D_INPUT_RANGE", &[lo[0], hi[0]]) } else { domain(&mut line, lo, hi) }
        }
        if self.is_3d() {
            line(&format!("LUT_3D_SIZE {}", self.n), &[]);
            if self.shaper.is_empty() {
                domain(&mut line, self.min, self.max)
            } else if one(self.min) && one(self.max) {
                line("LUT_3D_INPUT_RANGE", &[self.min[0], self.max[0]])
            } else {
                // a range per channel cannot be written behind a shaper: the shaper delivers it
                let (lo, hi) = (self.min, self.max);
                shaper.to_mut().iter_mut().for_each(|r| *r = std::array::from_fn(|c| (r[c] - lo[c]) / (hi[c] - lo[c])))
            }
        }
        line("", &[]);
        s.reserve((shaper.len() + self.table.len()) * 33);
        for v in shaper.iter().chain(&self.table) {
            for (k, x) in v.iter().enumerate() {
                if k > 0 {
                    s.push(' ')
                }
                eighths(&mut s, *x)
            }
            s.push('\n')
        }
        s
    }
    pub fn load(path: &std::path::Path) -> Result<Lut> {
        Lut::load_noted(path).map(|l| l.0)
    }
    /// With what of it a table does not hold exactly.
    pub fn load_noted(path: &std::path::Path) -> Result<(Lut, Option<&'static str>)> {
        if crate::dcp::is(&path.to_string_lossy()) {
            return Ok((crate::dcp::table(path, crate::dcp::KELVIN)?, None));
        }
        let raw = pn_base::bounded::read(path, MOST).with_context(|| format!("cannot open LUT {}", path.display()))?;
        let p = path.to_string_lossy();
        let (mut l, note) = Lut::parse_as(&file_ext(&p), &raw)?;
        if l.title.is_empty() {
            l.title = file_stem(&p).to_string()
        }
        Ok((l, note))
    }
    /// The bytes of a file whose name ends so.
    pub fn parse_as(ext: &str, raw: &[u8]) -> Result<(Lut, Option<&'static str>)> {
        if ext == "dcp" {
            return Ok((crate::dcp::Profile::read(raw)?.lut(crate::dcp::KELVIN, false), None));
        }
        let text = decode_text(raw);
        let mut note = None;
        let l = match ext {
            "cube" => parse_cube(&text)?,
            "3dl" => parse_3dl(&text)?,
            "spi3d" => parse_spi3d(&text)?,
            "spi1d" => parse_spi1d(&text)?,
            "dat" => crate::lut_text::parse_dat(&text)?,
            "mga" | "m3d" => crate::lut_text::parse_pandora(&text)?,
            "vlt" => crate::lut_text::parse_vlt(&text)?,
            "clf" | "ctf" => {
                let (l, baked) = crate::clf::parse(&text)?;
                note = baked.then_some("its processes are no table: they were made one (a fine table per channel and a cube of 65 a side), for values from 0 to 1");
                l
            }
            e => bail!("unsupported LUT format .{e}"),
        };
        Ok((l, note))
    }
}
fn decode_text(raw: &[u8]) -> String {
    if raw.len() >= 2 && (raw[..2] == [0xff, 0xfe] || raw[..2] == [0xfe, 0xff]) {
        let le = raw[0] == 0xff;
        let u: Vec<u16> =
            raw[2..].as_chunks::<2>().0.iter().map(|c| if le { u16::from_le_bytes(*c) } else { u16::from_be_bytes(*c) }).collect();
        return String::from_utf16_lossy(&u);
    }
    let raw = raw.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(raw);
    String::from_utf8_lossy(raw).into_owned()
}
fn numbers(s: &str) -> impl Iterator<Item = Option<f32>> {
    s.split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|t| !t.is_empty())
        .map(|t| t.parse::<f32>().ok().filter(|f| f.is_finite()))
}
fn floats(s: &str) -> Option<Vec<f32>> {
    numbers(s).collect()
}
/// The first N numbers of a line.
fn first<const N: usize>(s: &str) -> Option<[f32; N]> {
    let mut it = numbers(s);
    let mut v = [0.0; N];
    for x in &mut v {
        *x = it.next()??
    }
    Some(v)
}
/// Accepts CRLF/CR, comments anywhere, keywords in any order and case, Resolve 1D-shaper + 3D combination, scientific notation.
pub fn parse_cube(text: &str) -> Result<Lut> {
    let mut l = Lut::default();
    let (mut n1, mut n3) = (0usize, 0usize);
    let mut rows: Vec<[f32; 3]> = vec![];
    let (mut dmin, mut dmax): (Option<[f32; 3]>, Option<[f32; 3]>) = (None, None);
    let (mut r1, mut r3): (Option<[f32; 2]>, Option<[f32; 2]>) = (None, None);
    let (mut video_in, mut video_out) = (false, false);
    for (ln, line) in text.split(['\n', '\r']).enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        let c = line.as_bytes()[0];
        if c.is_ascii_digit() || c == b'-' || c == b'+' || c == b'.' {
            let body = line.split('#').next().unwrap_or("");
            rows.push(first(body).with_context(|| format!("line {}: expected 3 numbers", ln + 1))?);
            ensure!(rows.len() <= 256 * 256 * 256 + 65536, "too many LUT entries");
            continue;
        }
        let (key, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        let num = || rest.split_whitespace().next().and_then(|t| t.parse::<f64>().ok()).map(|f| f as usize);
        let key = key.to_ascii_uppercase();
        let bad = || format!("line {}: bad {key}", ln + 1);
        let tri = || first(rest).with_context(bad).map(Some);
        let duo = || first(rest).with_context(bad).map(Some);
        match key.as_str() {
            "TITLE" => l.title = rest.trim_matches('"').to_string(),
            "LUT_1D_SIZE" => n1 = num().with_context(bad)?,
            "LUT_3D_SIZE" => n3 = num().with_context(bad)?,
            "DOMAIN_MIN" => dmin = tri()?,
            "DOMAIN_MAX" => dmax = tri()?,
            "LUT_1D_INPUT_RANGE" => r1 = duo()?,
            "LUT_3D_INPUT_RANGE" => r3 = duo()?,
            "LUT_IN_VIDEO_RANGE" => video_in = true,
            "LUT_OUT_VIDEO_RANGE" => video_out = true,
            _ => {} // unknown keywords are ignored
        }
    }
    ensure!(n1 > 0 || n3 > 0, "not a .cube LUT (no LUT_1D_SIZE / LUT_3D_SIZE)");
    ensure!(
        n1 <= 65536 && n1 != 1 && n3 <= 256 && n3 != 1,
        "unsupported LUT size: 1D tables have 2 to 65536 entries, 3D tables 2 to 256 per side"
    );
    let want = n1 + n3 * n3 * n3;
    ensure!(rows.len() >= want, "LUT is truncated: {} of {want} entries", rows.len());
    let (lo, hi) = (dmin.unwrap_or([0.; 3]), dmax.unwrap_or([1.; 3]));
    for c in 0..3 {
        ensure!(hi[c] > lo[c], "DOMAIN_MAX must exceed DOMAIN_MIN")
    }
    for (r, k) in [(r1, "LUT_1D_INPUT_RANGE"), (r3, "LUT_3D_INPUT_RANGE")] {
        ensure!(r.is_none_or(|r| r[1] > r[0]), "the end of {k} must exceed its start")
    }
    if n1 > 0 {
        l.shaper = rows[..n1].to_vec();
        (l.shaper_min, l.shaper_max) = r1.map(|r| ([r[0]; 3], [r[1]; 3])).unwrap_or((lo, hi))
    }
    if n3 > 0 {
        l.n = n3;
        l.table = rows[n1..want].to_vec();
        (l.min, l.max) = r3.map(|r| ([r[0]; 3], [r[1]; 3])).unwrap_or(if n1 > 0 { ([0.; 3], [1.; 3]) } else { (lo, hi) })
    }
    // tables made for video levels: 64..940 of 1023 is 0..1 here. The domain of the first table and the values of the last one move.
    if video_in {
        let full = |v: &mut f32| *v = (1023.0 * *v - 64.0) / 876.0;
        let (lo, hi) = if n1 > 0 { (&mut l.shaper_min, &mut l.shaper_max) } else { (&mut l.min, &mut l.max) };
        lo.iter_mut().chain(hi).for_each(full)
    }
    if video_out {
        let last = if n3 > 0 { &mut l.table } else { &mut l.shaper };
        last.iter_mut().flatten().for_each(|v| *v = (1023.0 * *v - 64.0) / 876.0)
    }
    Ok(l)
}
/// Autodesk/Lustre .3dl: optional mesh line, integer triples, BLUE fastest. The depth of the values is what `Mesh <in> <out>` says, else the
/// smallest usual one that holds them and is not less than that of the mesh line.
pub fn parse_3dl(text: &str) -> Result<Lut> {
    let mut rows: Vec<[f32; 3]> = vec![];
    let mut mesh = vec![];
    let mut bits = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(|c: char| c.is_alphabetic()) {
            let mut w = line.split_ascii_whitespace();
            if w.next().is_some_and(|w| w.eq_ignore_ascii_case("mesh")) {
                bits = w.nth(1).and_then(|b| b.parse::<u32>().ok()).filter(|b| (8..=16).contains(b))
            }
            continue;
        }
        let Some(v) = floats(line) else { continue };
        if v.len() == 3 {
            rows.push([v[0], v[1], v[2]])
        } else if v.len() > 3 && mesh.is_empty() {
            mesh = v
        }
    }
    let cube = |k: usize| {
        let n = (k as f64).cbrt().round() as usize;
        (n >= 2 && n * n * n == k).then_some(n)
    };
    // a 3-entry mesh line looks like a table row
    let n = match cube(rows.len()) {
        Some(n) => n,
        None => {
            let n = cube(rows.len().saturating_sub(1)).with_context(|| format!("bad .3dl table ({} rows)", rows.len()))?;
            mesh = rows.remove(0).to_vec();
            n
        }
    };
    let peak = rows.iter().flatten().fold(0f32, |a, b| a.max(*b));
    let most = mesh.iter().fold(peak, |a, b| a.max(*b));
    let scale = match bits {
        Some(b) => ((1u32 << b) - 1) as f32,
        None if most <= 1.0 => 1.0,
        None => [255.0, 1023.0, 4095.0, 65535.0].into_iter().find(|s| most <= *s).context("a .3dl holds at most 16-bit values")?,
    };
    ensure!(peak <= scale, "the .3dl says {scale} is the largest value but holds {peak}");
    let mut table = vec![[0.0; 3]; rows.len()];
    for r in 0..n {
        for g in 0..n {
            for b in 0..n {
                table[b * n * n + g * n + r] = rows[r * n * n + g * n + b].map(|x| x / scale)
            }
        }
    }
    Ok(Lut { n, table, ..Default::default() })
}
pub fn parse_spi3d(text: &str) -> Result<Lut> {
    let mut it = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
    it.next();
    it.next();
    let n = it.next().and_then(|l| l.split_whitespace().next()?.parse::<usize>().ok()).context("bad .spi3d size")?;
    ensure!((2..=256).contains(&n), "bad .spi3d size");
    let mut table = vec![[f32::NAN; 3]; n * n * n];
    for l in it {
        if let Some(v) = first::<6>(l) {
            let (r, g, b) = (v[0] as usize, v[1] as usize, v[2] as usize);
            if r < n && g < n && b < n {
                table[b * n * n + g * n + r] = [v[3], v[4], v[5]]
            }
        }
    }
    let missing = table.iter().filter(|v| v[0].is_nan()).count();
    ensure!(missing == 0, "LUT is truncated: {missing} of {} entries are missing", table.len());
    Ok(Lut { n, table, ..Default::default() })
}
pub fn parse_spi1d(text: &str) -> Result<Lut> {
    let (mut lo, mut hi) = (0.0, 1.0);
    let mut rows = vec![];
    for l in text.lines().map(str::trim) {
        if let Some(r) = l.strip_prefix("From") {
            if let Some(v) = floats(r) {
                if v.len() >= 2 {
                    (lo, hi) = (v[0], v[1])
                }
            }
        } else if l.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.') {
            if let Some(v) = floats(l) {
                match v.len() {
                    1 => rows.push([v[0]; 3]),
                    3.. => rows.push([v[0], v[1], v[2]]),
                    _ => {}
                }
            }
        }
    }
    ensure!(rows.len() >= 2 && rows.len() <= 65536, "bad .spi1d: {} entries", rows.len());
    ensure!(hi > lo, "bad .spi1d: the end of From must exceed its start");
    Ok(Lut { shaper: rows, shaper_min: [lo; 3], shaper_max: [hi; 3], ..Default::default() })
}
/// Words of a file name in lower case: letters and digits, also split where CamelCase does ("SLog3SGamut3" → s log3 s gamut3).
fn words(name: &str) -> Vec<String> {
    let c: Vec<char> = name.chars().collect();
    let mut out: Vec<String> = vec![];
    let mut open = false;
    for (i, ch) in c.iter().enumerate() {
        if !ch.is_ascii_alphanumeric() {
            open = false;
            continue;
        }
        let prev = i.checked_sub(1).map(|k| c[k]);
        let next = c.get(i + 1);
        let hump =
            ch.is_ascii_uppercase() && (prev.is_some_and(|p| !p.is_ascii_uppercase()) || next.is_some_and(|n| n.is_ascii_lowercase()));
        // 3G10, 709to
        let after_digit = ch.is_ascii_alphabetic() && prev.is_some_and(|p| p.is_ascii_digit());
        if !open || hump || after_digit {
            out.push(String::new())
        }
        open = true;
        out.last_mut().expect("just pushed").push(ch.to_ascii_lowercase())
    }
    out
}
/// Names of log curves as they begin at the start of a word, and the space with its usual gamut.
const CURVES: &[(&str, &str)] = &[
    ("dlogm", "dlogm"),
    ("dlog2", "dlog2"),
    ("dlog", "dlog-dgamut"),
    ("nlog", "nlog"),
    ("slog2", "slog2-sgamut"),
    ("slog3", "slog3-sgamut3cine"),
    ("sg3c", "slog3-sgamut3cine"),
    ("applelog2", "applelog2"),
    ("applelog", "applelog"),
    ("redlog3g10", "log3g10-rwg"),
    ("log3g10", "log3g10-rwg"),
    ("vlog", "vlog-vgamut"),
    ("clog2", "clog2-cgamut"),
    ("canonlog2", "clog2-cgamut"),
    ("clog3", "clog3-cgamut"),
    ("canonlog3", "clog3-cgamut"),
    ("canonlog", "clog-cgamut"),
    ("clog", "clog-cgamut"),
    ("logc4", "logc4-awg4"),
    ("logc3", "logc3-awg3"),
    ("logc", "logc3-awg3"),
    ("flog2c", "flog2c"),
    ("flog2", "flog2"),
    ("flog", "flog"),
    ("gplog2", "gplog2"),
    ("gplog", "gplog"),
    ("protune", "protune"),
    ("ilog", "ilog"),
    ("llog", "llog"),
    ("milog", "milog"),
    ("kinelog", "kinelog3"),
    ("olog2", "olog2"),
    ("olog", "olog"),
    ("samsunglog", "samsunglog"),
    ("bmdfilm", "bmdfilm5"),
    ("gen5film", "bmdfilm5"),
    ("acescct", "acescct"),
    ("acescc", "acescc"),
    ("davinciintermediate", "davinci-intermediate"),
];
/// What may follow a curve in the same word.
const AFTER: &[&str] = &["to", "sgamut", "cgamut", "vgamut", "dgamut", "cinema", "gamut", "rec", "bt"];
/// Longest curve name that begins with word `i`.
fn curve_at(w: &[String], i: usize) -> Option<&'static str> {
    let joined: String = w[i..].concat();
    let fits = |p: &str| {
        let rest = joined.strip_prefix(p)?;
        // the name ends with a word, or something that is no part of a name goes on
        let mut end = 0;
        let at_word = w[i..].iter().any(|x| {
            end += x.len();
            end == p.len()
        });
        (at_word || rest.starts_with(|c: char| c.is_ascii_digit()) || AFTER.iter().any(|a| rest.starts_with(a))).then_some(p.len())
    };
    CURVES.iter().filter_map(|c| Some((fits(c.0)?, c.1))).max_by_key(|x| x.0).map(|x| x.1)
}
/// Color space a camera LUT expects, judged from its file name or title. None = unknown (use the clip's own space).
/// The caller shows this as evidence and lets the user override it.
pub fn guess_input(name: &str) -> Option<&'static str> {
    let w = words(name);
    let to = w.iter().position(|x| x == "to").unwrap_or(w.len());
    let display = |w: &[String]| {
        let n = w.concat();
        ["rec709", "bt709", "srgb", "709"].iter().any(|d| n.ends_with(d)) || n.ends_with("rec709gamma24")
    };
    let find = |r: std::ops::Range<usize>| r.into_iter().find_map(|i| Some((i, curve_at(&w, i)?)));
    if crate::guess_unpublished(name).is_some() {
        return None;
    }
    // the formula of Blackmagic's Gen 5 is the only one there is: a LUT for another generation or camera takes the codes as they are
    if find(0..to).is_some_and(|x| x.1 == "bmdfilm5") {
        let n = w[..to].concat();
        if ["gen1", "gen2", "gen3", "gen4", "gen6", "4k", "46k", "pocket", "broadcast"].iter().any(|g| n.contains(g)) {
            return None;
        }
    }
    let Some((i, id)) = find(0..to) else {
        // a LUT that starts from a display encoding is a look, not a camera transform
        if to < w.len() && display(&w[..to]) {
            return Some("rec709");
        }
        return find(to..w.len()).map(|x| x.1);
    };
    // Canon names the gamut in front of the curve; the curves exist with several
    let gamut = w[..i].concat();
    if id.starts_with("clog") && (gamut.ends_with("bt2020") || gamut.ends_with("rec2020")) {
        return (id == "clog3-cgamut").then_some("clog3-rec2020");
    }
    if id.starts_with("clog") && display(&w[..i]) {
        return None;
    }
    Some(id)
}
/// `x` with eight decimals, the text that `{:.8}` gives (a table of 65 points has 824,000 of them, and the way of `fmt` for any precision is the most
/// of writing it). For an f32 below 9·10⁷ its product with 10⁸ is exact in f64 (24 bits and 27), and rounding that half to even is what `fmt` does with
/// the exact value; anything else goes to `fmt`.
pub(crate) fn eighths(s: &mut String, x: f32) {
    use std::fmt::Write;
    let p = x as f64 * 1e8;
    if !x.is_finite() || p.abs() >= 9.0e15 {
        let _ = write!(s, "{x:.8}");
        return;
    }
    let r = p.abs().round_ties_even() as u64;
    let mut b = [0u8; 28];
    let mut i = b.len();
    let (mut whole, mut part) = (r / 100_000_000, r % 100_000_000);
    for _ in 0..8 {
        i -= 1;
        b[i] = b'0' + (part % 10) as u8;
        part /= 10;
    }
    i -= 1;
    b[i] = b'.';
    loop {
        i -= 1;
        b[i] = b'0' + (whole % 10) as u8;
        whole /= 10;
        if whole == 0 {
            break;
        }
    }
    if x.is_sign_negative() {
        i -= 1;
        b[i] = b'-';
    }
    s.push_str(std::str::from_utf8(&b[i..]).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    /// What a .cube says of every value is the text of `{:.8}`: every 4,099th f32 of both signs up to where fmt takes over, and the places where it
    /// rounds (half a unit of the last decimal, beside it, zero of both signs, what is not finite).
    #[test]
    fn eight_decimals_are_those_of_fmt() {
        let mut xs: Vec<f32> = (0..0x4CB0_0000u32).step_by(4099).flat_map(|b| [f32::from_bits(b), -f32::from_bits(b)]).collect();
        for k in 0..2000 {
            let h = (k as f64 + 0.5) * 1e-8;
            xs.extend([h as f32, f32::from_bits((h as f32).to_bits() + 1), f32::from_bits((h as f32).to_bits().saturating_sub(1)), -(h as f32)]);
        }
        xs.extend([0.0, -0.0, 1.0, -1.0, 0.5, 9.0e7, -9.0e7, 1.0e9, f32::MAX, f32::MIN_POSITIVE, f32::INFINITY, f32::NEG_INFINITY, f32::NAN, 1.0e-45]);
        for x in xs {
            let mut s = String::new();
            eighths(&mut s, x);
            assert_eq!(s, format!("{x:.8}"), "{x:e}");
        }
    }
    #[test]
    fn camera_lut_names() {
        for (n, want) in [
            ("DJI Mini 4 Pro D-Log M to Rec.709 V1_.cube", Some("dlogm")),
            ("DJI OSMO Action 6 D-LogM to Rec.709 LUT-11.17.cube", Some("dlogm")),
            ("DLog-M to Rec709.cube", Some("dlogm")),
            ("DJI OSMO Pocket 4 D-Log to Rec.709 V2.0.cube", Some("dlog-dgamut")),
            ("DJI OSMO Pocket 4P D-Log2 to Rec.709 V1.0 size65.cube", Some("dlog2")),
            ("N-Log_BT2020_to_REC709_BT1886_size_33.cube", Some("nlog")),
            ("SLog3SGamut3.CineToLC-709.cube", Some("slog3-sgamut3cine")),
            ("1_SGamut3CineSLog3_To_s709.cube", Some("slog3-sgamut3cine")),
            ("AppleLogToRec709-v1.0.cube", Some("applelog")),
            ("Apple Log 2 to Rec709.cube", Some("applelog2")),
            ("VLog_to_V709.cube", Some("vlog-vgamut")),
            ("Teal Orange.cube", None),
            // names of several makers contain the names of others
            ("BT2020_CanonLog3-to-BT709_WideDR_33_FF_Ver.2.0.cube", Some("clog3-rec2020")),
            ("BT709_CanonLog3-to-BT709_WideDR_33_FF_Ver.2.0.cube", None),
            ("CinemaGamut_CanonLog3-to-BT709_WideDR_65_FF_Ver.2.0.cube", Some("clog3-cgamut")),
            ("CinemaGamut_CanonLog2-to-Rec709.cube", Some("clog2-cgamut")),
            ("CanonLog to 709.cube", Some("clog-cgamut")),
            ("canonlog3_to_709.cube", Some("clog3-cgamut")),
            ("C-Log3 CinemaGamut to 709.cube", Some("clog3-cgamut")),
            ("Xiaomi Mi-Log to Rec709.cube", Some("milog")),
            ("Cineon Log to Rec709.cube", None),
            ("Samsung Log to Rec709.cube", Some("samsunglog")),
            ("KineLog3_to_709.cube", Some("kinelog3")),
            ("Full Log to 709.cube", None),
            ("GoPro Protune to 709.cube", Some("protune")),
            ("GP-Log2 to 709.cube", Some("gplog2")),
            ("OLog to 709.cube", Some("olog")),
            ("O-Log2_to_709.cube", Some("olog2")),
            ("Insta360 I-Log.cube", Some("ilog")),
            ("Leica L-Log to Rec709.cube", Some("llog")),
            ("X-T5_FLog2C_to_ETERNA.cube", Some("flog2c")),
            ("FLog2 to WDR.cube", Some("flog2")),
            ("F-Log to 709.cube", Some("flog")),
            ("ARRI LogC4 to Rec709.cube", Some("logc4-awg4")),
            ("LogC3 AWG3 to 709.cube", Some("logc3-awg3")),
            ("ARRI_LogC2Video_709.cube", Some("logc3-awg3")),
            ("RED Log3G10 RWG to BT709.cube", Some("log3g10-rwg")),
            ("IPP2 RedLog3G10.cube", Some("log3g10-rwg")),
            ("Panasonic V-Log L to 709.cube", Some("vlog-vgamut")),
            ("vlog709.cube", Some("vlog-vgamut")),
            ("slog3sgamut3cine_to_709.cube", Some("slog3-sgamut3cine")),
            ("dji_dlogm.cube", Some("dlogm")),
            ("BMDFilm Gen5 to Extended Video.cube", Some("bmdfilm5")),
            ("Gen 5 Film to Video.cube", Some("bmdfilm5")),
            ("Vlogger Look.cube", None),
            ("Blog Slogan.cube", None),
            ("Rec709 to S-Log3.cube", Some("rec709")),
            ("Rec.709 to Kodak 2383.cube", Some("rec709")),
            ("709toColor.cube", Some("rec709")),
            ("sRGB to Teal.cube", Some("rec709")),
            ("Kodak 2383 for D-Log M.cube", Some("dlogm")),
        ] {
            assert_eq!(super::guess_input(n), want, "{n}");
        }
    }
    use super::*;
    #[test]
    fn cube_round_trip() {
        let l = Lut::from_fn(17, "t \"x\"", |v| [v[0] * v[0], v[1].sqrt(), 1.0 - v[2]]);
        let m = parse_cube(&l.to_cube()).unwrap();
        assert_eq!(m.n, 17);
        for (a, b) in l.table.iter().zip(&m.table) {
            for c in 0..3 {
                assert!((a[c] - b[c]).abs() < 1e-5)
            }
        }
        let id = Lut::identity(33);
        for i in 0..500 {
            let v = [(i * 7 % 101) as f32 / 100., (i * 13 % 97) as f32 / 96., (i * 29 % 89) as f32 / 88.];
            let s = id.sample(v);
            for c in 0..3 {
                assert!((s[c] - v[c]).abs() < 1e-5)
            }
        }
    }
    #[test]
    fn odd_files() {
        let t = "\u{feff}# comment\r\nTITLE \"A\"\r\nLUT_1D_SIZE 2\r\nLUT_3D_SIZE 2\r\nLUT_1D_INPUT_RANGE 0.0 2.0\r\n0 0 0\r\n1 1 1\r\n"
            .to_string()
            + &"1e-1 .5 5.0E-1\r\n".repeat(8);
        let l = parse_cube(&t.replace('\u{feff}', "")).unwrap();
        assert_eq!((l.shaper.len(), l.n, l.shaper_max[0]), (2, 2, 2.0));
        assert_eq!(l.sample([1.0; 3]), [0.1, 0.5, 0.5]);
        assert!(parse_cube("LUT_3D_SIZE 3\n0 0 0\n").is_err());
        assert!(parse_cube("hello").is_err());
        assert!(parse_cube("LUT_3D_SIZE 999999\n").is_err());
        let d = parse_cube(&format!("LUT_3D_SIZE 2\nDOMAIN_MIN -1 -1 -1\nDOMAIN_MAX 1 1 1\n{}", "0.25 0.25 0.25\n".repeat(8))).unwrap();
        assert_eq!(d.sample([-5.0, 0.0, 5.0]), [0.25; 3]);
    }
    /// `lut3` of color.metal on the texels, in Rust.
    fn gpu_sample(l: &Lut, v: [f32; 3]) -> [f32; 3] {
        let ([w, h, d], t) = l.texels();
        let (w, h, d) = (w as usize, h as usize, d as usize);
        assert_eq!(t.len(), w * h * d);
        if w == d {
            return Lut { n: w, table: t.iter().map(|t| [t[0], t[1], t[2]]).collect(), ..Default::default() }.sample(v);
        }
        let (n, rows, front) = (t[0][0] as usize, t[0][1] as usize, t[0][2] as usize);
        let mut v = v;
        if rows > 0 {
            v = std::array::from_fn(|c| {
                let x = ((v[c] - t[1][c]) * t[2][c]).clamp(0.0, (rows - 1) as f32);
                let i = (x as usize).min(rows - 2);
                t[5 + i][c] + (t[6 + i][c] - t[5 + i][c]) * (x - i as f32)
            })
        }
        if n == 0 {
            return v;
        }
        assert!(n == w && n == h && d == front + n);
        let cube = t[front * w * h..].iter().map(|t| [t[0], t[1], t[2]]).collect();
        let p = std::array::from_fn(|c| (v[c] - t[3][c]) * t[4][c] / (n - 1) as f32);
        Lut { n, table: cube, ..Default::default() }.sample(p)
    }
    #[test]
    fn gpu_tables_are_the_cpu_tables() {
        let curve = |n: usize, hi: f32| (0..n).map(|i| [(i as f32 / (n - 1) as f32 * hi).powf(0.4); 3]).collect::<Vec<_>>();
        let look = Lut::from_fn(17, "", |v| [v[0] * v[0], v[1] * 0.5 + v[0] * 0.5, 1.0 - v[2]]);
        let all = [
            Lut::identity(2),
            look.clone(),
            Lut { min: [-0.5, -0.25, 0.0], max: [2.0, 1.5, 1.0], ..look.clone() },
            Lut { shaper: curve(2, 1.0), ..Default::default() },
            Lut { shaper: curve(4096, 1.0), ..Default::default() },
            Lut { shaper: curve(65536, 42.0), shaper_min: [-0.015; 3], shaper_max: [42.0; 3], ..Default::default() },
            Lut { shaper: curve(4096, 16.0), shaper_max: [16.0; 3], max: [3.5; 3], ..look.clone() },
            Lut { shaper: curve(1024, 16.0), shaper_max: [16.0, 8.0, 4.0], max: [3.5, 3.0, 1.0], min: [-1.0, 0.0, 0.5], ..look.clone() },
            Lut { shaper: curve(4096, 1.0), ..Lut::identity(2) },
        ];
        for (k, l) in all.iter().enumerate() {
            let again = parse_cube(&l.to_cube()).unwrap();
            for i in 0..2000 {
                let v = [(i * 7 % 101) as f32 / 40. - 0.6, (i * 13 % 97) as f32 / 20. - 0.4, (i % 1999) as f32 / 1999.0 * 0.02];
                let (a, b, c) = (l.sample(v), gpu_sample(l, v), again.sample(v));
                for x in 0..3 {
                    assert!((a[x] - b[x]).abs() < 2e-4, "{k} {v:?}: CPU {a:?} GPU {b:?}");
                    assert!((a[x] - c[x]).abs() < 2e-4, "{k} {v:?}: {a:?} written and read {c:?}");
                }
            }
        }
        // what the review measured
        let log = |x: f32| ((x + 0.01).log2() - 0.01f32.log2()) / (16.01f32.log2() - 0.01f32.log2());
        let l = Lut { shaper: (0..4096).map(|i| [log(i as f32 / 4095.0 * 16.0); 3]).collect(), shaper_max: [16.0; 3], ..Lut::identity(33) };
        assert!((gpu_sample(&l, [4.0; 3])[0] - 0.8124).abs() < 2e-4);
        let wide = Lut { min: [-0.5; 3], max: [2.0; 3], ..Lut::identity(33) };
        assert!((gpu_sample(&wide, [1.5; 3])[0] - 0.8).abs() < 1e-5);
    }
    #[test]
    fn ranges_and_video_levels() {
        let cube = "0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
        for bad in
            ["LUT_1D_INPUT_RANGE 0 0", "LUT_1D_INPUT_RANGE 1 0", "LUT_1D_INPUT_RANGE 1", "LUT_1D_INPUT_RANGE nan 1", "DOMAIN_MAX 0 1 1"]
        {
            assert!(parse_cube(&format!("LUT_1D_SIZE 2\n{bad}\n0 0 0\n1 1 1\n")).is_err(), "{bad}");
        }
        assert!(parse_cube(&format!("LUT_3D_SIZE 2\nLUT_3D_INPUT_RANGE 1 1\n{cube}")).is_err());
        assert!(parse_cube("LUT_1D_SIZE 1\n0 0 0\n").is_err());
        // a 1D table keeps its domain when it is written
        let l = parse_cube("LUT_1D_SIZE 3\nDOMAIN_MIN -1 -1 -1\nDOMAIN_MAX 2 2 2\n-1 -1 -1\n0.5 0.5 0.5\n2 2 2\n").unwrap();
        assert_eq!(parse_cube(&l.to_cube()).unwrap().sample([1.5; 3]), [1.5; 3]);
        // video levels: code 64 is black and 940 is white on the marked side
        let legal = |x: f32| (876.0 * x + 64.0) / 1023.0;
        let full = |y: f32| (1023.0 * y - 64.0) / 876.0;
        let near = |a: [f32; 3], b: f32| assert!((a[0] - b).abs() < 1e-5, "{a:?} {b}");
        for x in [0.0f32, 0.3, 1.0] {
            near(parse_cube(&format!("LUT_3D_SIZE 2\nLUT_IN_VIDEO_RANGE\n{cube}")).unwrap().sample([x; 3]), legal(x));
            near(parse_cube(&format!("LUT_3D_SIZE 2\nLUT_OUT_VIDEO_RANGE\n{cube}")).unwrap().sample([x; 3]), full(x));
            let both = parse_cube(&format!("LUT_IN_VIDEO_RANGE\nLUT_OUT_VIDEO_RANGE\nLUT_1D_SIZE 2\nLUT_3D_SIZE 2\n0 0 0\n1 1 1\n{cube}"))
                .unwrap();
            near(both.sample([x; 3]), x);
            near(parse_cube(&both.to_cube()).unwrap().sample([x; 3]), x);
        }
    }
    #[test]
    fn depth_of_3dl_values() {
        let table = |v: &str| v.repeat(64);
        let one = |s: &str| parse_3dl(s).unwrap().sample([0.5; 3])[0];
        // a dark 10-bit table is not an 8-bit one
        assert!((one(&format!("0 341 682 1023\n{}", table("200 200 200\n"))) - 200.0 / 1023.0).abs() < 1e-6);
        assert!((one(&format!("3DMESH\nMesh 2 12\n0 341 682 1023\n{}", table("200 200 200\n"))) - 200.0 / 4095.0).abs() < 1e-6);
        assert!((one(&format!("0 341 682 1023\n{}", table("3000 3000 3000\n"))) - 3000.0 / 4095.0).abs() < 1e-6);
        assert!((one(&table("0.25 0.25 0.25\n")) - 0.25).abs() < 1e-6);
        assert!(parse_3dl(&format!("Mesh 2 10\n{}", table("3000 0 0\n"))).is_err());
        assert!(parse_3dl(&table("70000 0 0\n")).is_err());
        assert!(parse_spi3d("SPILUT 1.0\n3 3\n2 2 2\n0 0 0 0 0 0\n").is_err());
        assert!(parse_spi1d("From 1 1\nLength 2\n{\n0\n1\n}\n").is_err());
    }
    #[test]
    fn threedl() {
        let mut s = String::from("0 512 1023\n");
        for r in 0..3 {
            for g in 0..3 {
                for b in 0..3 {
                    s += &format!("{} {} {}\n", r * 2047, g * 2047, b * 2047)
                }
            }
        }
        let l = parse_3dl(&s).unwrap();
        let v = l.sample([1.0, 0.0, 0.5]);
        assert!((v[0] - 4094. / 4095.).abs() < 1e-4 && v[1].abs() < 1e-4 && (v[2] - 2047. / 4095.).abs() < 1e-4);
    }
}
