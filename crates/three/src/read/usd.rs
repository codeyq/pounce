//! USD: text (usda), binary (usdc, see `usdc`) and packages (usdz, USDZ File Format Specification: a ZIP archive whose files lie as they are). What OpenUSD's schemas
//! (UsdGeom, UsdShade with UsdPreviewSurface, UsdLux, UsdSkel) say of meshes, points, simple solids, transforms over time, cameras, lights, materials, skeletons with
//! their animation and shapes, and point instancers is read. Of composition (OpenUSD's documentation, "Composition Arcs"): layers below, references, payloads,
//! inherited and specialised classes as weaker opinions, and the variants that are selected; what their times are moved by is not.
use super::*;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Nums(Vec<f64>),
    Text(String),
    Texts(Vec<String>),
    /// What this does not hold.
    Other,
}
impl Val {
    pub fn nums(&self) -> &[f64] {
        if let Val::Nums(v) = self { v } else { &[] }
    }
    pub fn num(&self) -> Option<f64> {
        self.nums().first().copied()
    }
    pub fn text(&self) -> &str {
        match self {
            Val::Text(s) => s,
            Val::Texts(v) => v.first().map_or("", |s| s),
            _ => "",
        }
    }
    pub fn texts(&self) -> Vec<String> {
        match self {
            Val::Text(s) => vec![s.clone()],
            Val::Texts(v) => v.clone(),
            _ => vec![],
        }
    }
}
#[derive(Clone, Debug, Default)]
pub struct Prop {
    pub ty: String,
    pub val: Option<Val>,
    pub samples: Vec<(f64, Val)>,
    /// What it is connected to, or points at.
    pub targets: Vec<String>,
    pub interp: String,
    /// Numbers of one element (primvars).
    pub size: usize,
    /// Of an in-between shape: where it is whole.
    pub weight: Option<f64>,
}
#[derive(Clone, Debug, Default)]
pub struct Prim {
    pub name: String,
    pub ty: String,
    /// 0: defined, 1: over, 2: class.
    pub spec: u8,
    pub parent: Option<usize>,
    pub props: HashMap<String, Prop>,
    pub meta: HashMap<String, Val>,
    pub children: Vec<usize>,
}
#[derive(Clone, Debug, Default)]
pub struct Stage {
    /// The first is the root.
    pub prims: Vec<Prim>,
    pub notes: Vec<String>,
    /// Numbers that were read.
    pub count: usize,
    /// Other files that it was composed of.
    pub files: Vec<PathBuf>,
}
impl Stage {
    pub fn new() -> Stage {
        Stage { prims: vec![Prim::default()], ..Default::default() }
    }
    pub fn add(&mut self, parent: usize, p: Prim) -> Result<usize> {
        ensure!(self.prims.len() < PARTS, "more than {PARTS} parts");
        let i = self.prims.len();
        self.prims.push(Prim { parent: Some(parent), ..p });
        self.prims[parent].children.push(i);
        Ok(i)
    }
    pub fn counted(&mut self, n: usize) -> Result<()> {
        self.count = self.count.saturating_add(n);
        ensure!(self.count <= SAMPLES * 2, "it has more than {} numbers", SAMPLES * 2);
        Ok(())
    }
    pub fn path(&self, i: usize) -> String {
        let mut names = vec![];
        let mut at = Some(i);
        while let Some(k) = at.filter(|k| *k != 0 && names.len() < DEEPEST) {
            names.push(self.prims[k].name.as_str());
            at = self.prims[k].parent
        }
        names.reverse();
        format!("/{}", names.join("/"))
    }
}

// ------------------------------------------------------------------ text
struct Text<'a> {
    b: &'a [u8],
    at: usize,
    s: Stage,
    deep: usize,
}
impl Text<'_> {
    fn skip(&mut self) {
        while let Some(c) = self.b.get(self.at) {
            match c {
                b' ' | b'\t' | b'\r' | b'\n' | b';' => self.at += 1,
                b'#' => {
                    while self.b.get(self.at).is_some_and(|c| *c != b'\n') {
                        self.at += 1
                    }
                }
                _ => break,
            }
        }
    }
    fn peek(&mut self) -> u8 {
        self.skip();
        self.b.get(self.at).copied().unwrap_or(0)
    }
    fn eat(&mut self, c: u8) -> bool {
        let on = self.peek() == c && c != 0;
        self.at += on as usize;
        on
    }
    fn need(&mut self, c: u8) -> Result<()> {
        ensure!(self.eat(c), "'{}' is missing at byte {}", c as char, self.at);
        Ok(())
    }
    /// Letters, digits and what else names have.
    fn word(&mut self) -> String {
        self.skip();
        let from = self.at;
        while self.b.get(self.at).is_some_and(|c| c.is_ascii_alphanumeric() || *c >= 128 || matches!(c, b'_' | b':' | b'.' | b'!' | b'-' | b'+')) {
            self.at += 1
        }
        String::from_utf8_lossy(&self.b[from..self.at]).into_owned()
    }
    fn string(&mut self) -> Result<String> {
        let q = self.peek();
        ensure!(q == b'"' || q == b'\'', "a text is missing at byte {}", self.at);
        let three = self.b[self.at..].starts_with(&[q, q, q]);
        self.at += if three { 3 } else { 1 };
        let mut out = vec![];
        loop {
            let c = *self.b.get(self.at).context("a text does not end")?;
            if c == b'\\' {
                out.push(match self.b.get(self.at + 1) {
                    Some(b'n') => b'\n',
                    Some(b't') => b'\t',
                    Some(c) => *c,
                    None => bail!("a text does not end"),
                });
                self.at += 2;
                continue;
            }
            if c == q && (!three || self.b[self.at..].starts_with(&[q, q, q])) {
                self.at += if three { 3 } else { 1 };
                break;
            }
            out.push(c);
            self.at += 1
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    }
    fn until(&mut self, open: usize, close: &[u8]) -> Result<String> {
        self.at += open;
        let n = self.b[self.at..].windows(close.len()).position(|w| w == close).context("it does not end")?;
        let s = String::from_utf8_lossy(&self.b[self.at..self.at + n]).into_owned();
        self.at += n + close.len();
        Ok(s)
    }
    /// A value: numbers however they are put together, texts, or what is passed over.
    fn value(&mut self) -> Result<Val> {
        let mut nums = vec![];
        let mut texts = vec![];
        self.part(&mut nums, &mut texts, 0)?;
        self.s.counted(nums.len() + texts.len())?;
        Ok(match (nums.is_empty(), texts.is_empty()) {
            (false, _) => Val::Nums(nums),
            (true, false) if texts.len() == 1 => Val::Text(texts.remove(0)),
            (true, false) => Val::Texts(texts),
            _ => Val::Other,
        })
    }
    fn part(&mut self, nums: &mut Vec<f64>, texts: &mut Vec<String>, deep: usize) -> Result<()> {
        ensure!(deep < 32, "values lie in one another too deep");
        match self.peek() {
            c @ (b'[' | b'(') => {
                self.at += 1;
                let end = if c == b'[' { b']' } else { b')' };
                while !self.eat(end) {
                    ensure!(self.at < self.b.len(), "a list does not end");
                    ensure!(nums.len() + texts.len() <= SAMPLES, "a list is too long");
                    self.part(nums, texts, deep + 1)?;
                    self.eat(b',');
                }
            }
            b'{' => {
                // a dictionary: names and values of no interest here
                self.at += 1;
                while !self.eat(b'}') {
                    ensure!(self.at < self.b.len(), "a dictionary does not end");
                    let before = self.at;
                    match self.peek() {
                        b'"' | b'\'' => {
                            self.string()?;
                        }
                        b'=' | b',' | b':' => self.at += 1,
                        b'[' | b'(' | b'{' | b'@' | b'<' => self.part(&mut vec![], &mut vec![], deep + 1)?,
                        _ => {
                            self.word();
                        }
                    }
                    ensure!(self.at > before, "a dictionary cannot be read at byte {before}")
                }
            }
            b'"' | b'\'' => texts.push(self.string()?),
            b'@' => texts.push(if self.b[self.at..].starts_with(b"@@@") { self.until(3, b"@@@")? } else { self.until(1, b"@")? }),
            b'<' => texts.push(self.until(1, b">")?),
            _ => {
                let from = self.at;
                let w = self.word();
                ensure!(!w.is_empty(), "a value is missing at byte {from}");
                match w.as_str() {
                    "None" => {}
                    "true" | "True" => nums.push(1.0),
                    "false" | "False" => nums.push(0.0),
                    "inf" => nums.push(1e30),
                    "-inf" => nums.push(-1e30),
                    _ => match w.parse::<f64>() {
                        Ok(v) if v.is_finite() => nums.push(v),
                        Ok(_) => nums.push(0.0),
                        Err(_) => texts.push(w),
                    },
                }
                // (what stands behind a file: where in it)
            }
        }
        Ok(())
    }
    /// What stands in round brackets behind something.
    fn meta(&mut self) -> Result<HashMap<String, Val>> {
        let mut out = HashMap::new();
        if !self.eat(b'(') {
            return Ok(out);
        }
        while !self.eat(b')') {
            ensure!(self.at < self.b.len(), "what is said of something does not end");
            if matches!(self.peek(), b'"' | b'\'') {
                self.string()?;
                continue;
            }
            let mut k = self.word();
            ensure!(!k.is_empty(), "a name is missing at byte {}", self.at);
            let mut deleted = false;
            if matches!(k.as_str(), "prepend" | "append" | "add" | "delete" | "reorder") {
                deleted = k == "delete";
                k = self.word()
            }
            self.need(b'=')?;
            if matches!(k.as_str(), "references" | "payload" | "inherits" | "specializes" | "subLayers") {
                let (v, times) = self.arcs()?;
                if !deleted {
                    // (of layers below their files alone)
                    let v = if k == "subLayers" { Val::Texts(v.texts().chunks_exact(2).map(|c| c[0].clone()).collect()) } else { v };
                    out.insert(format!("{k}.times"), Val::Nums(times));
                    out.insert(k, v);
                }
                continue;
            }
            if k == "variants" && self.peek() == b'{' {
                let v = self.choices()?;
                out.insert(k, v);
                continue;
            }
            let mut v = self.value()?;
            // (files with a place in them, and an offset in brackets)
            if self.peek() == b'<' {
                v = Val::Text(self.until(1, b">")?)
            }
            if matches!(self.peek(), b'(') && matches!(v, Val::Text(_)) {
                self.value()?;
            }
            out.insert(k, v);
        }
        Ok(out)
    }
    /// Arcs to other files or prims: pairs of a file ("" for this one) and a prim ("" for the default one), alone or in a list; and the offset and scale of
    /// the time of each (`LayerOffset`), as pairs of numbers.
    fn arcs(&mut self) -> Result<(Val, Vec<f64>)> {
        let mut out: Vec<String> = vec![];
        let mut times: Vec<f64> = vec![];
        let list = self.eat(b'[');
        loop {
            if list && self.eat(b']') {
                break;
            }
            ensure!(out.len() < 2048, "too many arcs");
            let (mut file, mut prim) = (String::new(), String::new());
            match self.peek() {
                b'@' => {
                    file = if self.b[self.at..].starts_with(b"@@@") { self.until(3, b"@@@")? } else { self.until(1, b"@")? };
                    if self.peek() == b'<' {
                        prim = self.until(1, b">")?
                    }
                }
                b'<' => prim = self.until(1, b">")?,
                _ if !list => {
                    // (None)
                    self.value()?;
                    return Ok((Val::Texts(out), times));
                }
                0 => bail!("arcs do not end at byte {}", self.at),
                _ => bail!("an arc cannot be read at byte {}", self.at),
            }
            // (an offset and a scale of its time)
            let (mut offset, mut scale) = (0.0, 1.0);
            if self.peek() == b'(' {
                let m = self.meta()?;
                offset = m.get("offset").and_then(Val::num).filter(|v| v.is_finite()).unwrap_or(0.0);
                scale = m.get("scale").and_then(Val::num).filter(|v| v.is_finite()).unwrap_or(1.0);
            }
            out.extend([file, prim]);
            times.extend([offset, scale]);
            if !list {
                break;
            }
            self.eat(b',');
        }
        Ok((Val::Texts(out), times))
    }
    /// Which variant of each set is chosen: names and choices.
    fn choices(&mut self) -> Result<Val> {
        self.need(b'{')?;
        let mut out = vec![];
        while !self.eat(b'}') {
            ensure!(self.at < self.b.len() && out.len() < 2048, "variants do not end");
            let ty = self.word();
            let name = if matches!(self.peek(), b'"' | b'\'') { self.string()? } else { self.word() };
            ensure!(!ty.is_empty() || !name.is_empty(), "a variant cannot be read at byte {}", self.at);
            self.need(b'=')?;
            let v = self.string()?;
            out.extend([name, v]);
            self.eat(b',');
        }
        Ok(Val::Texts(out))
    }
    fn body(&mut self, prim: usize) -> Result<()> {
        ensure!(self.deep < DEEPEST, "parts lie in one another too deep");
        self.deep += 1;
        self.need(b'{')?;
        while !self.eat(b'}') {
            ensure!(self.at < self.b.len(), "a part does not end");
            self.item(prim)?
        }
        self.deep -= 1;
        Ok(())
    }
    fn item(&mut self, prim: usize) -> Result<()> {
        let from = self.at;
        let mut w = self.word();
        ensure!(!w.is_empty(), "a name is missing at byte {from}");
        match w.as_str() {
            "def" | "over" | "class" => {
                let ty = if self.peek() == b'"' { String::new() } else { self.word() };
                let name = self.string()?;
                let meta = self.meta()?;
                let spec = ["def", "over", "class"].iter().position(|x| *x == w).unwrap_or(0) as u8;
                let i = self.s.add(prim, Prim { name, ty, spec, meta, ..Default::default() })?;
                return self.body(i);
            }
            "variantSet" => {
                let set = self.string()?;
                // what is chosen of it
                let chosen = self.s.prims[prim].meta.get("variants").map(Val::texts).unwrap_or_default();
                let chosen = chosen.chunks_exact(2).find(|c| c[0] == set).map(|c| c[1].clone());
                if chosen.is_none() {
                    self.note("a set of variants of which none is chosen is left out")
                }
                self.need(b'=')?;
                // each with a body of its own: the one that is chosen as what is said weaker than the prim itself, the others into nothing
                self.need(b'{')?;
                while !self.eat(b'}') {
                    ensure!(self.at < self.b.len(), "variants do not end");
                    let name = self.string()?;
                    self.meta()?;
                    let keep = (self.s.prims.len(), self.s.prims[0].children.len());
                    let hid = self.s.add(0, Prim { spec: 2, ..Default::default() })?;
                    self.body(hid)?;
                    let own = (chosen.as_deref() == Some(name.as_str())).then(|| subtree(&self.s, hid));
                    self.s.prims.truncate(keep.0);
                    self.s.prims[0].children.truncate(keep.1);
                    if let Some(v) = own {
                        graft(&mut self.s, &v, 0, prim, 0)?
                    }
                }
                return Ok(());
            }
            _ => {}
        }
        while matches!(w.as_str(), "custom" | "uniform" | "varying" | "config" | "prepend" | "append" | "add" | "delete" | "reorder") {
            w = self.word()
        }
        if w == "nameChildren" || w == "properties" || w == "variantSets" {
            self.need(b'=')?;
            self.value()?;
            return Ok(());
        }
        // a type, perhaps of a list, and a name
        if self.peek() == b'[' {
            self.at += 1;
            self.need(b']')?;
            w.push_str("[]")
        }
        let full = self.word();
        ensure!(!full.is_empty(), "a name is missing at byte {}", self.at);
        let (name, kind) = match full.rsplit_once('.') {
            Some((n, k @ ("timeSamples" | "connect" | "default" | "spline"))) => (n.to_string(), k),
            _ => (full, ""),
        };
        let mut samples = vec![];
        let mut val = None;
        if self.eat(b'=') {
            if kind == "timeSamples" {
                self.need(b'{')?;
                while !self.eat(b'}') {
                    ensure!(samples.len() < 1_000_000, "too many samples");
                    self.skip();
                    let from = self.at;
                    while self.b.get(self.at).is_some_and(|c| c.is_ascii_digit() || matches!(c, b'.' | b'-' | b'+' | b'e' | b'E')) {
                        self.at += 1
                    }
                    let mut t: f64 = f64::NAN;
                    if self.at > from {
                        t = String::from_utf8_lossy(&self.b[from..self.at]).parse().unwrap_or(f64::NAN)
                    }
                    // (the last moment may have no end)
                    if self.b[self.at..].starts_with(b"inf") {
                        self.at += 3;
                        t = f64::NAN
                    } else {
                        ensure!(t.is_finite(), "a time is missing at byte {from}")
                    }
                    self.need(b':')?;
                    let v = self.value()?;
                    if t.is_finite() {
                        samples.push((t, v))
                    }
                    self.eat(b',');
                }
                samples.sort_by(|a, b| a.0.total_cmp(&b.0))
            } else if kind == "spline" {
                self.value()?;
            } else {
                val = Some(self.value()?)
            }
        }
        let meta = self.meta()?;
        let p = self.s.prims[prim].props.entry(name).or_default();
        if w != "rel" && !w.is_empty() {
            p.ty = w.clone()
        }
        if let Some(x) = meta.get("interpolation") {
            p.interp = x.text().into()
        }
        if let Some(x) = meta.get("elementSize").and_then(Val::num) {
            p.size = x.clamp(1.0, 64.0) as usize
        }
        if let Some(x) = meta.get("weight").and_then(Val::num) {
            p.weight = Some(x)
        }
        if kind == "timeSamples" {
            p.samples = samples
        } else if kind == "connect" || w == "rel" {
            p.targets = val.map(|v| v.texts()).unwrap_or_default()
        } else if let Some(v) = val {
            p.val = Some(v)
        }
        Ok(())
    }
    fn note(&mut self, s: &str) {
        if !self.s.notes.iter().any(|n| n == s) {
            self.s.notes.push(s.into())
        }
    }
}
/// A copy of a prim and what lies in it, as the root of a stage of its own.
fn subtree(s: &Stage, i: usize) -> Stage {
    let mut out = Stage::new();
    out.prims[0] = Prim { parent: None, children: vec![], ..s.prims[i].clone() };
    let mut todo = vec![(i, 0usize)];
    while let Some((from, to)) = todo.pop() {
        for c in s.prims[from].children.clone() {
            let Ok(k) = out.add(to, Prim { children: vec![], ..s.prims[c].clone() }) else { return out };
            todo.push((c, k))
        }
    }
    out
}
/// What `src` says of its prim `from` and below it, weaker than what `s` says of `to`.
fn graft(s: &mut Stage, src: &Stage, from: usize, to: usize, deep: usize) -> Result<()> {
    ensure!(deep < DEEPEST, "parts lie in one another too deep");
    let x = &src.prims[from];
    for (k, v) in &x.props {
        s.prims[to].props.entry(k.clone()).or_insert_with(|| v.clone());
    }
    for (k, v) in &x.meta {
        s.prims[to].meta.entry(k.clone()).or_insert_with(|| v.clone());
    }
    if s.prims[to].ty.is_empty() {
        s.prims[to].ty = x.ty.clone()
    }
    for c in x.children.clone() {
        let name = &src.prims[c].name;
        let here = s.prims[to].children.iter().copied().find(|k| s.prims[*k].name == *name);
        let k = match here {
            Some(k) => k,
            None => s.add(to, Prim { name: name.clone(), ty: src.prims[c].ty.clone(), spec: src.prims[c].spec, ..Default::default() })?,
        };
        graft(s, src, c, k, deep + 1)?
    }
    Ok(())
}
pub fn text(b: &[u8]) -> Result<Stage> {
    ensure!(b.starts_with(b"#usda"), "not a USD file");
    let mut t = Text { b, at: 0, s: Stage::new(), deep: 0 };
    t.s.prims[0].meta = t.meta()?;
    while t.peek() != 0 {
        t.item(0)?
    }
    Ok(t.s)
}
// ------------------------------------------------------------------ packages
/// Files of a ZIP archive that lie there as they are: their names and places.
fn stored(b: &[u8]) -> Result<Vec<(String, std::ops::Range<usize>)>> {
    let mut r = bytes::Bytes::new(b);
    let mut out = vec![];
    while r.left() >= 30 && out.len() < 4096 {
        let start = r.at;
        if r.u32()? != 0x04034b50 {
            break;
        }
        r.take(4)?;
        let how = r.u16()?;
        r.take(8)?;
        let (size, _) = (r.u32()? as usize, r.u32()?);
        let (n, x) = (r.u16()? as usize, r.u16()? as usize);
        let name = String::from_utf8_lossy(r.take(n)?).into_owned();
        r.take(x)?;
        ensure!(how == 0, "'{name}' is compressed, which a package does not allow");
        let from = r.at;
        r.take(size)?;
        ensure!(r.at > start, "a package goes round");
        out.push((name, from..from + size))
    }
    Ok(out)
}
pub fn read(b: &[u8], dir: Option<&Path>) -> Result<Asset> {
    if b.starts_with(b"PK\x03\x04") {
        let files = stored(b)?;
        let first = files.iter().find(|f| [".usda", ".usdc", ".usd"].iter().any(|e| f.0.to_ascii_lowercase().ends_with(e))).context("there is no USD file in it")?;
        let mut s = stage(&b[first.1.clone()])?;
        let get = |n: &str| {
            let n = n.trim_start_matches("./").replace('\\', "/");
            let last = n.rsplit('/').next().unwrap_or("").to_string();
            files.iter().find(|f| f.0 == n).or_else(|| files.iter().find(|f| f.0.rsplit('/').next() == Some(&last))).map(|f| b[f.1.clone()].to_vec())
        };
        compose(&mut s, &|n| get(n).map(|b| (b, None)), 0, &mut HashMap::new())?;
        return build(s, &|n| get(n).map(|b| Source::Bytes(Arc::new(b))));
    }
    let mut s = stage(b)?;
    let open = |n: &str| {
        let p = beside(dir, n.trim_start_matches("./"))?;
        Some((pn_base::bounded::read(&p, BYTES).ok()?, Some(p)))
    };
    compose(&mut s, &open, 0, &mut HashMap::new())?;
    build(s, &|n| beside(dir, n.trim_start_matches("./")).map(Source::File))
}
/// Where the files of layers are, by the names that others give them: their bytes and their place.
type Open<'a> = &'a dyn Fn(&str) -> Option<(Vec<u8>, Option<PathBuf>)>;
/// Files of layers that one is composed of.
const LAYERS: usize = 64;
/// Layers below a stage, and the arcs of its prims, as weaker opinions.
fn compose(s: &mut Stage, open: Open, deep: usize, kept: &mut HashMap<String, Option<Arc<Stage>>>) -> Result<()> {
    ensure!(deep < 16, "layers lie in one another too deep");
    fn load(name: &str, open: Open, deep: usize, kept: &mut HashMap<String, Option<Arc<Stage>>>) -> Result<Option<Arc<Stage>>> {
        if let Some(x) = kept.get(name) {
            return Ok(x.clone());
        }
        ensure!(kept.len() < LAYERS, "more than {LAYERS} layers");
        kept.insert(name.into(), None);
        let Some((b, path)) = open(name) else { return Ok(None) };
        let mut l = stage(&b).with_context(|| name.to_string())?;
        compose(&mut l, open, deep + 1, kept)?;
        l.files.extend(path);
        let l = Some(Arc::new(l));
        kept.insert(name.into(), l.clone());
        Ok(l)
    }
    let mut take = |s: &mut Stage, l: &Stage| {
        s.files.extend(l.files.iter().cloned());
        for n in &l.notes {
            if !s.notes.contains(n) {
                s.notes.push(n.clone())
            }
        }
    };
    let times = |m: &HashMap<String, Val>, kind: &str, j: usize| -> (f64, f64) {
        let t = m.get(&format!("{kind}.times")).map_or(&[][..], Val::nums);
        (t.get(2 * j).copied().unwrap_or(0.0), t.get(2 * j + 1).copied().filter(|v| *v != 0.0).unwrap_or(1.0))
    };
    let below = s.prims[0].meta.get("subLayers").map(Val::texts).unwrap_or_default();
    for (j, name) in below.iter().enumerate().take(LAYERS) {
        let t = times(&s.prims[0].meta, "subLayers", j);
        match load(name, open, deep, kept)? {
            Some(l) => {
                take(s, &l);
                match moved(&l, t, name) {
                    Some((l, note)) => {
                        s.notes.push(note);
                        graft(s, &l, 0, 0, 0)?
                    }
                    None => graft(s, &l, 0, 0, 0)?,
                }
            }
            None => s.notes.push(format!("the layer '{name}' is not there")),
        }
    }
    // (what an arc brings may have arcs of its own: they come later in the list)
    let mut i = 1;
    while i < s.prims.len() {
        for kind in ["references", "payload", "inherits", "specializes"] {
            let arcs = s.prims[i].meta.remove(kind).map(|v| v.texts()).unwrap_or_default();
            let of_times: HashMap<String, Val> = s.prims[i].meta.remove(&format!("{kind}.times")).map(|v| [(format!("{kind}.times"), v)].into()).unwrap_or_default();
            for (j, c) in arcs.chunks_exact(2).take(256).enumerate() {
                let (file, at) = (&c[0], &c[1]);
                let src = if file.is_empty() {
                    None
                } else {
                    match load(file, open, deep, kept)? {
                        Some(l) => {
                            take(s, &l);
                            Some(l)
                        }
                        None => {
                            s.notes.push(format!("'{file}' is not there: what it holds is missing"));
                            continue;
                        }
                    }
                };
                let of: &Stage = src.as_deref().unwrap_or(s);
                // the prim that is named, or the default one
                let from = if at.is_empty() {
                    let d = of.prims[0].meta.get("defaultPrim").map(|v| v.text().to_string()).unwrap_or_default();
                    of.prims[0].children.iter().copied().find(|k| of.prims[*k].name == d).or(of.prims[0].children.first().copied())
                } else {
                    (1..of.prims.len()).find(|k| of.path(*k) == *at)
                };
                let Some(from) = from.filter(|f| src.is_some() || *f != i) else {
                    s.notes.push(format!("'{at}' of '{file}' is not there"));
                    continue;
                };
                let part = subtree(of, from);
                let name = if file.is_empty() { at.clone() } else { file.clone() };
                match moved(&part, times(&of_times, kind, j), &name) {
                    Some((part, note)) => {
                        s.notes.push(note);
                        graft(s, &part, 0, i, 0)?
                    }
                    None => graft(s, &part, 0, i, 0)?,
                }
            }
        }
        i += 1
    }
    s.notes.dedup();
    Ok(())
}
/// A layer or what an arc brings, in the time of who takes it: a time code `t` of it is `offset + scale * t` there (OpenUSD, SdfLayerOffset); None: the
/// same time. With what is said of it.
fn moved(l: &Stage, (offset, scale): (f64, f64), name: &str) -> Option<(Stage, String)> {
    if offset == 0.0 && scale == 1.0 {
        return None;
    }
    let mut out = l.clone();
    for p in &mut out.prims {
        for x in p.props.values_mut() {
            x.samples.iter_mut().for_each(|s| s.0 = offset + scale * s.0);
            if scale < 0.0 {
                x.samples.reverse()
            }
        }
    }
    Some((out, format!("the times of '{name}' are moved by {offset} and scaled by {scale}, as its layer offset says")))
}
fn stage(b: &[u8]) -> Result<Stage> {
    if b.starts_with(b"PXR-USDC") { usdc::read(b) } else { text(b) }
}
// ------------------------------------------------------------------ what it means
struct Made<'a> {
    s: Stage,
    a: Asset,
    by_path: HashMap<String, usize>,
    /// Surfaces of materials, by prims.
    surfaces: HashMap<usize, usize>,
    pictures: HashMap<String, usize>,
    find: &'a dyn Fn(&str) -> Option<Source>,
    /// Codes per second, and the first one.
    rate: f64,
    start: f64,
    corners: usize,
    /// Of cutting ears.
    work: f64,
    /// Texture places that the pictures of the material that is being read lie by, by the names of their primvars; and of every material.
    sets: Vec<String>,
    sets_of: HashMap<usize, Vec<String>>,
}
fn prop<'a>(p: &'a Prim, n: &str) -> Option<&'a Prop> {
    p.props.get(n)
}
fn now<'a>(p: &'a Prim, n: &str) -> Option<&'a Val> {
    let x = prop(p, n)?;
    x.val.as_ref().filter(|v| **v != Val::Other).or_else(|| x.samples.first().map(|s| &s.1))
}
fn nums<'a>(p: &'a Prim, n: &str) -> &'a [f64] {
    now(p, n).map_or(&[], |v| v.nums())
}
fn one(p: &Prim, n: &str, def: f64) -> f64 {
    now(p, n).and_then(Val::num).unwrap_or(def)
}
fn three(p: &Prim, n: &str, def: V) -> V {
    let v = nums(p, n);
    if v.len() >= 3 { v3(v) } else { def }
}
fn build(s: Stage, find: &dyn Fn(&str) -> Option<Source>) -> Result<Asset> {
    let root = &s.prims[0].meta;
    let z = root.get("upAxis").is_some_and(|v| v.text() == "Z");
    let rate = root.get("timeCodesPerSecond").or(root.get("framesPerSecond")).and_then(Val::num).filter(|v| *v > 1e-3).unwrap_or(24.0);
    // (what is first in it is first in the picture)
    let start = root.get("startTimeCode").and_then(Val::num).filter(|v| v.is_finite() && v.abs() < 1e9).unwrap_or(0.0);
    let metres = root.get("metersPerUnit").and_then(Val::num).filter(|v| *v > 1e-9 && *v < 1e9).unwrap_or(0.01);
    let a = Asset { turn: if z { Z_UP } else { Y_UP }, metres, notes: s.notes.clone(), beside: s.files.clone(), surfaces: vec![Surface::default()], ..Default::default() };
    let by_path = (0..s.prims.len()).map(|i| (s.path(i), i)).collect();
    let mut m = Made { s, a, by_path, surfaces: HashMap::new(), pictures: HashMap::new(), find, rate, start, corners: 0, work: EARS, sets: vec![], sets_of: HashMap::new() };
    // prims stand behind what they hang on
    let mut part_of: HashMap<usize, usize> = HashMap::new();
    for i in 1..m.s.prims.len() {
        let up = m.s.prims[i].parent.unwrap_or(0);
        if m.s.prims[i].spec == 2 || (up != 0 && !part_of.contains_key(&up)) {
            continue;
        }
        let p = m.part(i, part_of.get(&up).copied())?;
        part_of.insert(i, m.a.parts.len());
        m.a.parts.push(p)
    }
    m.skeletons(&part_of)?;
    m.instancers(&part_of)?;
    ensure!(m.a.parts.iter().any(|p| !p.bodies.is_empty() || p.camera.is_some()), "there is nothing in it that can be seen");
    Ok(m.a)
}
/// Matrices of 16 numbers each, as USD writes them (rows of a matrix that is applied from the right: columns of ours).
fn matrices(v: &[f64]) -> Vec<M34> {
    v.chunks_exact(16).map(|c| M34::of_columns(&std::array::from_fn(|i| c[i]))).collect()
}
impl Made<'_> {
    /// The prim that a relationship of a prim, or of what it lies in, points at.
    fn bound_to(&self, i: usize, rel: &str) -> Option<usize> {
        let mut at = Some(i);
        let mut n = 0;
        while let Some(k) = at.filter(|_| n < DEEPEST) {
            if let Some(t) = prop(&self.s.prims[k], rel).and_then(|p| p.targets.first()) {
                return self.by_path.get(t.as_str()).copied();
            }
            at = self.s.prims[k].parent;
            n += 1
        }
        None
    }
    /// UsdSkel: joints of skeletons as parts, as animated or at rest; meshes bound to them as skins with their shapes.
    fn skeletons(&mut self, part_of: &HashMap<usize, usize>) -> Result<()> {
        let mut joints: HashMap<usize, (Vec<String>, Vec<usize>, Vec<M34>, Option<usize>)> = HashMap::new();
        for si in 1..self.s.prims.len() {
            let Some(sp) = part_of.get(&si).copied().filter(|_| self.s.prims[si].ty == "Skeleton") else { continue };
            let p = self.s.prims[si].clone();
            let names = now(&p, "joints").map(Val::texts).unwrap_or_default();
            ensure!(names.len() <= 65536, "a skeleton of {} joints", names.len());
            let n = names.len();
            let (bind, rest) = (matrices(nums(&p, "bindTransforms")), matrices(nums(&p, "restTransforms")));
            let anim = self.bound_to(si, "skel:animationSource").filter(|a| self.s.prims[*a].ty == "SkelAnimation");
            // what is animated, by the joints of the skeleton
            let mut moves: Vec<Option<[Step; 3]>> = vec![None; n];
            if let Some(a) = anim {
                let q = self.s.prims[a].clone();
                let own = now(&q, "joints").map(Val::texts).unwrap_or_default();
                let k = own.len();
                let (t, r, s) = (nums(&q, "translations").to_vec(), nums(&q, "rotations").to_vec(), nums(&q, "scales").to_vec());
                let over = |name: &str, wide: usize, quat: bool| prop(&q, name).map_or(vec![None; k], |x| self.columns(x, wide, k, quat));
                let (tt, rr, ss) = (over("translations", 3, false), over("rotations", 4, true), over("scales", 3, false));
                for (jj, name) in own.iter().enumerate() {
                    let Some(j) = names.iter().position(|x| x == name) else { continue };
                    let get = |v: &[f64], w: usize| v.get(jj * w..jj * w + w).map(|x| x.to_vec());
                    let (Some(tv), Some(rv)) = (get(&t, 3).or(tt[jj].as_ref().map(|x| x.at(0.0, false))), get(&r, 4).or(rr[jj].as_ref().map(|x| x.at(0.0, true)))) else { continue };
                    let rv = if get(&r, 4).is_some() { vec![rv[1], rv[2], rv[3], rv[0]] } else { rv };
                    let sv = get(&s, 3).unwrap_or(vec![1.0; 3]);
                    moves[j] = Some([
                        tt[jj].clone().map_or(Step::Move(v3(&tv)), Step::Moves),
                        rr[jj].clone().map_or(Step::Quat([rv[0], rv[1], rv[2], rv[3]]), Step::Quats),
                        ss[jj].clone().map_or(Step::Scale(v3(&sv)), Step::Scales),
                    ])
                }
            }
            let mut parts = Vec::with_capacity(n);
            for (j, name) in names.iter().enumerate() {
                let up = name.rsplit_once('/').and_then(|(u, _)| names[..j].iter().position(|x| x == u));
                let parent = up.map_or(sp, |k| parts[k]);
                let steps = match moves[j].take() {
                    Some(s) => s.into_iter().filter(|s| *s != Step::Scale([1.0; 3])).collect(),
                    None => {
                        // at rest, or as it was bound
                        let local = rest.get(j).copied().or_else(|| Some(up.and_then(|k| bind.get(k)).and_then(M34::inverse).unwrap_or(M34::ID).mul(bind.get(j)?)));
                        local.map_or(vec![], |m| vec![Step::Matrix(m)])
                    }
                };
                self.a.parts.push(Part { name: name.rsplit('/').next().unwrap_or("").into(), parent: Some(parent), steps, ..Default::default() });
                parts.push(self.a.parts.len() - 1)
            }
            joints.insert(si, (names, parts, bind, anim));
        }
        if joints.is_empty() {
            return Ok(());
        }
        for mi in 1..self.s.prims.len() {
            let Some(pi) = part_of.get(&mi).copied().filter(|_| self.s.prims[mi].ty == "Mesh") else { continue };
            let Some(si) = self.bound_to(mi, "skel:skeleton") else { continue };
            let Some((names, parts, bind, anim)) = joints.get(&si).cloned() else { continue };
            let p = self.s.prims[mi].clone();
            let Some(body) = self.a.parts[pi].bodies.first().cloned() else { continue };
            let count = self.a.meshes[body.mesh].places.len();
            // the mesh's own order of joints, by name
            let order: Vec<usize> = match now(&p, "skel:joints").map(Val::texts) {
                Some(own) => own.iter().map(|x| names.iter().position(|y| y == x).unwrap_or(usize::MAX)).collect(),
                None => (0..names.len()).collect(),
            };
            let (index, weight) = (nums(&p, "primvars:skel:jointIndices"), nums(&p, "primvars:skel:jointWeights"));
            let size = prop(&p, "primvars:skel:jointIndices").map_or(1, |x| x.size.max(1));
            let constant = prop(&p, "primvars:skel:jointIndices").is_some_and(|x| x.interp == "constant");
            if !index.is_empty() && index.len() == weight.len() {
                let geom = matrices(nums(&p, "primvars:skel:geomBindTransform")).first().copied().unwrap_or(M34::ID);
                let bones: Vec<(usize, M34)> = (0..names.len()).map(|j| (parts[j], bind.get(j).and_then(M34::inverse).unwrap_or(M34::ID).mul(&geom))).collect();
                let w: Vec<[(u16, f32); 4]> = (0..count)
                    .map(|v| {
                        let at = if constant { 0 } else { v * size };
                        let mut l: Vec<(u16, f32)> = (at..at + size).filter_map(|k| Some((*order.get(*index.get(k)? as usize)? as u16, *weight.get(k)? as f32))).filter(|x| (x.0 as usize) < names.len() && x.1 > 0.0).collect();
                        l.sort_by(|a, b| b.1.total_cmp(&a.1));
                        std::array::from_fn(|i| l.get(i).copied().unwrap_or((0, 0.0)))
                    })
                    .collect();
                if size > 4 {
                    self.a.note("places that more than four joints move: the four that move them most do")
                }
                self.a.meshes[body.mesh].weights = w;
                self.a.skins.push(Skin { bones, bind: None, rest: None });
                let k = self.a.skins.len() - 1;
                self.a.parts[pi].bodies.iter_mut().for_each(|b| b.skin = Some(k))
            }
            // shapes that are blended, and how much of them the animation has
            let shapes = now(&p, "skel:blendShapes").map(Val::texts).unwrap_or_default();
            let targets = prop(&p, "skel:blendShapeTargets").map(|x| x.targets.clone()).unwrap_or_default();
            if shapes.is_empty() || targets.len() != shapes.len() {
                continue;
            }
            let a = anim.map(|a| self.s.prims[a].clone());
            let names_a = a.as_ref().and_then(|a| now(a, "blendShapes")).map(Val::texts).unwrap_or_default();
            let w_now = a.as_ref().map(|a| nums(a, "blendShapeWeights").to_vec()).unwrap_or_default();
            let w_over = a.as_ref().and_then(|a| prop(a, "blendShapeWeights")).map_or(vec![None; names_a.len()], |x| self.columns(x, 1, names_a.len(), false));
            let mut blends = vec![];
            for (name, t) in shapes.iter().zip(&targets) {
                let Some(q) = self.by_path.get(t.as_str()).map(|i| self.s.prims[*i].clone()) else { continue };
                let which: Vec<u32> = match nums(&q, "pointIndices") {
                    [] => (0..count as u32).collect(),
                    v => v.iter().map(|x| *x as u32).collect(),
                };
                let of = |v: &[f64]| -> Vec<(u32, [f32; 3])> { which.iter().zip(v.chunks_exact(3)).filter(|x| (*x.0 as usize) < count).map(|(i, c)| (*i, [c[0] as f32, c[1] as f32, c[2] as f32])).collect() };
                let g = &mut self.a.meshes[body.mesh];
                let mut list = vec![];
                // in-betweens, with where they are whole, and the shape itself at 1
                for (k, x) in q.props.iter().filter(|x| x.0.starts_with("inbetweens:")) {
                    let _ = k;
                    let Some(w) = x.weight else { continue };
                    g.shapes.push(Shape { places: of(x.val.as_ref().map_or(&[][..], |v| v.nums())), normals: vec![] });
                    list.push((w, g.shapes.len() - 1))
                }
                g.shapes.push(Shape { places: of(nums(&q, "offsets")), normals: of(nums(&q, "normalOffsets")) });
                list.push((1.0, g.shapes.len() - 1));
                list.sort_by(|a, b| a.0.total_cmp(&b.0));
                let j = names_a.iter().position(|x| x == name);
                blends.push(Blend { amount: j.and_then(|j| w_now.get(j).copied()).unwrap_or(0.0), over: j.and_then(|j| w_over.get(j).cloned().flatten()), shapes: list })
            }
            self.a.parts[pi].bodies.iter_mut().for_each(|b| b.blends = blends.clone())
        }
        Ok(())
    }
    /// UsdGeomPointInstancer: a copy of its prototype at every point, turned and scaled; the prototypes themselves are not seen.
    fn instancers(&mut self, part_of: &HashMap<usize, usize>) -> Result<()> {
        let mut kids: Vec<Vec<usize>> = vec![];
        let mut made = 0usize;
        for ii in 1..self.s.prims.len() {
            let Some(ip) = part_of.get(&ii).copied().filter(|_| self.s.prims[ii].ty == "PointInstancer") else { continue };
            if kids.is_empty() {
                kids = vec![vec![]; self.a.parts.len()];
                for (k, p) in self.a.parts.iter().enumerate() {
                    if let Some(u) = p.parent.filter(|u| *u < kids.len()) {
                        kids[u].push(k)
                    }
                }
            }
            let p = self.s.prims[ii].clone();
            let protos: Vec<Option<usize>> = prop(&p, "prototypes").map(|x| x.targets.iter().map(|t| self.by_path.get(t.as_str()).and_then(|i| part_of.get(i)).copied()).collect()).unwrap_or_default();
            protos.iter().flatten().for_each(|k| self.a.parts[*k].hidden = true);
            let (at, turn, size, which) = (nums(&p, "positions").to_vec(), nums(&p, "orientations").to_vec(), nums(&p, "scales").to_vec(), nums(&p, "protoIndices").to_vec());
            let n = at.len() / 3;
            let hidden: Vec<i64> = nums(&p, "invisibleIds").iter().map(|v| *v as i64).collect();
            let ids: Vec<i64> = nums(&p, "ids").iter().map(|v| *v as i64).collect();
            let over = prop(&p, "positions").map_or(vec![None; n], |x| self.columns(x, 3, n, false));
            let spin = prop(&p, "orientations").map_or(vec![None; n], |x| self.columns(x, 4, n, true));
            for k in 0..n.min(which.len().max(if protos.len() == 1 { n } else { 0 })) {
                let id = ids.get(k).copied().unwrap_or(k as i64);
                if hidden.contains(&id) {
                    continue;
                }
                let Some(proto) = protos.get(which.get(k).map_or(0, |v| *v as usize)).copied().flatten() else { continue };
                // the parts of the prototype, those that hang on another after it
                let mut all = vec![proto];
                let mut i = 0;
                while i < all.len() && all.len() < PARTS {
                    all.extend(kids[all[i]].iter().copied());
                    i += 1
                }
                if made + all.len() + 1 > PARTS {
                    self.a.note(format!("{n} copies of an instancer are more than can be: the first {k} are shown"));
                    break;
                }
                made += all.len() + 1;
                let q = turn.get(k * 4..k * 4 + 4).map_or([0.0, 0.0, 0.0, 1.0], |q| [q[1], q[2], q[3], q[0]]);
                let s = size.get(k * 3..k * 3 + 3).map_or([1.0; 3], v3);
                let mut steps = vec![over[k].clone().map_or(Step::Move(v3(&at[k * 3..k * 3 + 3])), Step::Moves), spin[k].clone().map_or(Step::Quat(q), Step::Quats)];
                if s != [1.0; 3] {
                    steps.push(Step::Scale(s))
                }
                self.a.parts.push(Part { name: format!("{}#{id}", p.name), parent: Some(ip), steps, ..Default::default() });
                let here = self.a.parts.len() - 1;
                let mut to: HashMap<usize, usize> = HashMap::new();
                for x in all {
                    let mut c = self.a.parts[x].clone();
                    c.parent = if x == proto { Some(here) } else { c.parent.and_then(|u| to.get(&u).copied()) };
                    c.hidden &= x != proto;
                    self.a.parts.push(c);
                    to.insert(x, self.a.parts.len() - 1);
                }
            }
        }
        Ok(())
    }
}
impl Made<'_> {
    fn secs(&self, code: f64) -> f64 {
        (code - self.start) / self.rate
    }
    /// Of values that are lists: the part of every element, `wide` numbers each, over time (None: where it does not change).
    fn columns(&self, p: &Prop, wide: usize, n: usize, quat: bool) -> Vec<Option<Track>> {
        let ok: Vec<_> = p.samples.iter().filter(|s| s.1.nums().len() == wide * n).collect();
        if ok.len() < 2 || n == 0 {
            return vec![None; n];
        }
        let times: Vec<f64> = ok.iter().map(|s| self.secs(s.0)).collect();
        (0..n)
            .map(|j| {
                let mut v: Vec<f64> = ok.iter().flat_map(|s| s.1.nums()[j * wide..j * wide + wide].to_vec()).collect();
                if quat {
                    v.chunks_exact_mut(4).for_each(|q| q.rotate_left(1))
                }
                Track::new(times.clone(), v, wide, How::Linear)
            })
            .collect()
    }
    /// Values over time as one track; None: there is one value, or none.
    fn track(&self, p: &Prop, wide: usize) -> Option<Track> {
        let ok: Vec<_> = p.samples.iter().filter(|s| s.1.nums().len() == wide).collect();
        if ok.len() < 2 {
            return None;
        }
        Track::new(ok.iter().map(|s| self.secs(s.0)).collect(), ok.iter().flat_map(|s| s.1.nums().iter().copied()).collect(), wide, How::Linear)
    }
    fn steps(&mut self, i: usize) -> (Vec<Step>, bool) {
        let p = &self.s.prims[i];
        let order = now(p, "xformOpOrder").map(Val::texts).unwrap_or_default();
        let mut out = vec![];
        let mut alone = false;
        for o in order.iter().take(64) {
            if o == "!resetXformStack!" {
                alone = true;
                out.clear();
                continue;
            }
            let (name, back) = match o.strip_prefix("!invert!") {
                Some(n) => (n, true),
                None => (o.as_str(), false),
            };
            let Some(x) = prop(p, name) else { continue };
            let kind = name.split(':').nth(1).unwrap_or("");
            let v = now(p, name).map(|v| v.nums().to_vec()).unwrap_or_default();
            let wide = v.len();
            let t = self.track(x, wide);
            let axes: [u8; 3] = match kind {
                "rotateXYZ" => [0, 1, 2],
                "rotateXZY" => [0, 2, 1],
                "rotateYXZ" => [1, 0, 2],
                "rotateYZX" => [1, 2, 0],
                "rotateZXY" => [2, 0, 1],
                "rotateZYX" => [2, 1, 0],
                _ => [0, 1, 2],
            };
            let s = match (kind, wide) {
                ("translate", 3) => t.map_or(Step::Move(v3(&v)), Step::Moves),
                ("scale", 3) => t.map_or(Step::Scale(v3(&v)), Step::Scales),
                ("transform", 16) => t.map_or(Step::Matrix(M34::of_columns(&std::array::from_fn(|i| v[i]))), Step::Matrices),
                // w first, as it is written
                ("orient", 4) => match t {
                    Some(mut t) => {
                        t.values.chunks_exact_mut(4).for_each(|c| c.rotate_left(1));
                        Step::Quats(t)
                    }
                    None => Step::Quat([v[1], v[2], v[3], v[0]]),
                },
                ("rotateX" | "rotateY" | "rotateZ", 1) => {
                    let axis = match kind {
                        "rotateX" => 0,
                        "rotateY" => 1,
                        _ => 2,
                    };
                    let put = |x: f64| -> V { std::array::from_fn(|i| if i == axis { x } else { 0.0 }) };
                    match t {
                        Some(t) => {
                            let values = t.values.iter().flat_map(|x| put(*x)).collect();
                            match Track::new(t.times, values, 3, How::Linear) {
                                Some(t) => Step::Turns(t, [0, 1, 2]),
                                None => continue,
                            }
                        }
                        None => Step::Turn(put(v[0]), [0, 1, 2]),
                    }
                }
                (k, 3) if k.starts_with("rotate") => t.map_or(Step::Turn(v3(&v), axes), |t| Step::Turns(t, axes)),
                _ => continue,
            };
            out.push(if back { Step::Back(Box::new(s)) } else { s })
        }
        (out, alone)
    }
    fn part(&mut self, i: usize, parent: Option<usize>) -> Result<Part> {
        let (steps, alone) = self.steps(i);
        let p = self.s.prims[i].clone();
        let hidden = now(&p, "visibility").is_some_and(|v| v.text() == "invisible") || now(&p, "purpose").is_some_and(|v| matches!(v.text(), "guide" | "proxy"));
        let mut part = Part { name: p.name.clone(), parent, steps, alone, hidden, ..Default::default() };
        match p.ty.as_str() {
            "Mesh" => part.bodies = self.mesh(i, &p)?,
            "Points" => {
                let pts = nums(&p, "points");
                ensure!(pts.len() / 3 <= PLACES, "more than {PLACES} places");
                let n = pts.len() / 3;
                let col = nums(&p, "primvars:displayColor");
                let w = nums(&p, "widths");
                let g = Geometry {
                    places: pts.chunks_exact(3).map(|c| [c[0] as f32, c[1] as f32, c[2] as f32]).collect(),
                    dots: true,
                    colors: if col.len() == n * 3 { col.chunks_exact(3).map(|c| code([c[0], c[1], c[2], 1.0])).collect() } else if col.len() >= 3 { vec![code([col[0], col[1], col[2], 1.0]); n] } else { vec![] },
                    widths: w.iter().map(|v| *v as f32).take(n).collect(),
                    moved: self.moved(&p),
                    ..Default::default()
                };
                part.bodies = vec![self.body(g, vec![Some(0)])]
            }
            "Cube" | "Sphere" | "Cylinder" | "Cone" | "Capsule" => {
                let (size, r, h) = (one(&p, "size", 2.0), one(&p, "radius", if p.ty == "Capsule" { 0.5 } else { 1.0 }), one(&p, "height", if p.ty == "Capsule" { 1.0 } else { 2.0 }));
                use crate::solid::{Shape, solid};
                let (shape, dims) = match p.ty.as_str() {
                    "Cube" => (Shape::Box, [size; 3]),
                    "Sphere" => (Shape::Ball, [r * 2.0; 3]),
                    "Cylinder" => (Shape::Cylinder, [r * 2.0, h, r * 2.0]),
                    "Cone" => (Shape::Cone, [r * 2.0, h, r * 2.0]),
                    _ => (Shape::Capsule, [r * 2.0, h + r * 2.0, r * 2.0]),
                };
                let sound = dims.iter().all(|v| v.is_finite() && *v > 0.0 && *v < 1e9);
                if sound {
                    let m = solid(shape, dims, 48);
                    let axis = now(&p, "axis").map_or("Z", |v| v.text()).to_string();
                    // ours stand along y, down; theirs along their axis
                    let round = !matches!(p.ty.as_str(), "Cube" | "Sphere");
                    let put = |v: [f32; 3]| -> [f32; 3] {
                        let v = [v[0], -v[1], -v[2]];
                        match (round, axis.as_str()) {
                            (false, _) | (_, "Y") => v,
                            (_, "X") => [v[1], -v[0], v[2]],
                            _ => [v[0], -v[2], v[1]],
                        }
                    };
                    let mut g = Geometry::default();
                    let color = self.display(&p);
                    for (t, x) in m.tris.iter().zip(&m.attrs) {
                        for (q, n, uv) in [(t.p0, x.n0, x.uv()[0]), (t.p1, x.n1, x.uv()[1]), (t.p2, x.n2, x.uv()[2])] {
                            g.places.push(put(q));
                            g.corners.push(Corner { uv2: [0.0; 2], place: g.places.len() as u32 - 1, normal: Some(put(n)), uv, color })
                        }
                        g.mats.push(0)
                    }
                    self.corners += g.corners.len();
                    let mat = self.bound(i);
                    part.bodies = vec![self.body(g, vec![Some(mat)])]
                }
            }
            "Camera" => {
                let (f, h, w) = (one(&p, "focalLength", 50.0), one(&p, "verticalAperture", 15.2908), one(&p, "horizontalAperture", 20.955));
                let mut lens = Lens { fov: fov_of(f, h), ..Default::default() };
                if now(&p, "projection").is_some_and(|v| v.text() == "orthographic") {
                    // apertures are tenths of a unit
                    lens.flat = Some(h * 0.1)
                }
                lens.shift = [one(&p, "horizontalApertureOffset", 0.0) / h.max(1e-9), -one(&p, "verticalApertureOffset", 0.0) / h.max(1e-9)];
                let _ = w;
                lens.focus = one(&p, "focusDistance", 0.0);
                let stop = one(&p, "fStop", 0.0);
                if stop > 0.0 {
                    lens.lens = f * 0.1 / stop
                }
                if let Some(t) = prop(&p, "focalLength").and_then(|x| self.track(x, 1)) {
                    let values = t.values.iter().map(|f| fov_of(*f, h)).collect();
                    lens.fovs = Track::new(t.times, values, 1, How::Linear)
                }
                part.camera = Some(lens)
            }
            "DistantLight" | "SphereLight" | "DiskLight" | "RectLight" | "DomeLight" => {
                let c = three(&p, "inputs:color", three(&p, "color", [1.0; 3]));
                let k = one(&p, "inputs:intensity", one(&p, "intensity", 1.0)) * 2f64.powf(one(&p, "inputs:exposure", one(&p, "exposure", 0.0)).clamp(-32.0, 32.0));
                let cone = one(&p, "inputs:shaping:cone:angle", 90.0);
                let kind = match p.ty.as_str() {
                    "DistantLight" => LampKind::Sun,
                    "DomeLight" => LampKind::Around,
                    _ if cone < 90.0 => LampKind::Spot,
                    _ => LampKind::Point,
                };
                let r = one(&p, "inputs:radius", one(&p, "radius", 0.5));
                part.light = Some(Lamp { kind, color: scaled(c, k), cone: cone * 2.0, soft: one(&p, "inputs:shaping:cone:softness", 0.0).clamp(0.0, 1.0), size: if kind == LampKind::Sun { 0.0 } else { r * 2.0 } })
            }
            "PointInstancer" | "Skeleton" | "SkelRoot" | "SkelAnimation" => {}
            "BasisCurves" | "NurbsCurves" | "NurbsPatch" => self.a.note("curves and patches are not drawn"),
            _ => {}
        }
        Ok(part)
    }
    fn body(&mut self, g: Geometry, mats: Vec<Option<usize>>) -> Body {
        self.a.meshes.push(g);
        Body { mesh: self.a.meshes.len() - 1, mats, skin: None, blends: vec![] }
    }
    fn display(&self, p: &Prim) -> u32 {
        let c = nums(p, "primvars:displayColor");
        if c.len() == 3 { code([c[0], c[1], c[2], 1.0]) } else { WHITE }
    }
    fn moved(&self, p: &Prim) -> Vec<(f64, Vec<[f32; 3]>)> {
        let Some(x) = prop(p, "points").filter(|x| x.samples.len() > 1) else { return vec![] };
        let n = x.samples[0].1.nums().len();
        x.samples.iter().filter(|s| s.1.nums().len() == n).map(|s| (self.secs(s.0), s.1.nums().chunks_exact(3).map(|c| [c[0] as f32, c[1] as f32, c[2] as f32]).collect())).collect()
    }
    /// The material that a prim, or what it lies in, is bound to.
    fn bound(&mut self, i: usize) -> usize {
        let mut at = Some(i);
        let mut n = 0;
        while let Some(k) = at.filter(|_| n < DEEPEST) {
            if let Some(t) = prop(&self.s.prims[k], "material:binding").and_then(|p| p.targets.first()).cloned() {
                return self.material(&t)
            }
            at = self.s.prims[k].parent;
            n += 1
        }
        0
    }
    fn material(&mut self, path: &str) -> usize {
        let Some(m) = self.by_path.get(path).copied() else { return 0 };
        if let Some(i) = self.surfaces.get(&m) {
            return *i;
        }
        // its surface: the shader it is connected to, or the one that lies in it
        let mut shader = None;
        for k in ["outputs:surface", "outputs:universal:surface", "outputs:glslfx:surface"] {
            if let Some(t) = prop(&self.s.prims[m], k).and_then(|p| p.targets.first()) {
                shader = self.by_path.get(t.rsplit_once('.').map_or(t.as_str(), |x| x.0)).copied();
                if shader.is_some() {
                    break;
                }
            }
        }
        let preview = |p: &Prim| now(p, "info:id").is_some_and(|v| v.text() == "UsdPreviewSurface");
        let shader = shader.filter(|i| preview(&self.s.prims[*i])).or_else(|| self.s.prims[m].children.iter().copied().find(|c| preview(&self.s.prims[*c])));
        let mut s = Surface { name: self.s.prims[m].name.clone(), color: [0.18, 0.18, 0.18, 1.0], ..Default::default() };
        self.sets.clear();
        match shader {
            Some(k) => {
                let p = self.s.prims[k].clone();
                let c = three(&p, "inputs:diffuseColor", [0.18; 3]);
                s.color = [c[0], c[1], c[2], one(&p, "inputs:opacity", 1.0).clamp(0.0, 1.0)];
                s.glow = three(&p, "inputs:emissiveColor", [0.0; 3]);
                s.rough = one(&p, "inputs:roughness", 0.5).clamp(0.0, 1.0);
                s.metal = one(&p, "inputs:metallic", 0.0).clamp(0.0, 1.0);
                s.ior = one(&p, "inputs:ior", 1.5).clamp(1.0, 4.0);
                let cut = one(&p, "inputs:opacityThreshold", 0.0);
                if cut > 0.0 {
                    s.cut = Some(cut)
                }
                for (input, slot) in [("diffuseColor", COLOR), ("roughness", ROUGH), ("metallic", METAL), ("normal", NORMAL), ("emissiveColor", GLOW), ("opacity", COVER)] {
                    let Some(t) = prop(&p, &format!("inputs:{input}")).and_then(|x| x.targets.first()).cloned() else { continue };
                    let Some(mut x) = self.texture(&t) else { continue };
                    match slot {
                        COLOR => {
                            s.color[..3].copy_from_slice(&[1.0; 3]);
                            x.channel = 0
                        }
                        ROUGH => s.rough = 1.0,
                        METAL => s.metal = 1.0,
                        GLOW => {
                            s.glow = [1.0; 3];
                            x.channel = 0
                        }
                        NORMAL => x.channel = 0,
                        _ => s.color[3] = 1.0,
                    }
                    s.pictures[slot] = Some(x)
                }
            }
            None => self.a.note("a material is none of UsdPreviewSurface: it is grey"),
        }
        self.a.surfaces.push(s);
        let i = self.a.surfaces.len() - 1;
        self.surfaces.insert(m, i);
        self.sets_of.insert(i, std::mem::take(&mut self.sets));
        i
    }
    /// A picture by the output that something is connected to.
    fn texture(&mut self, out: &str) -> Option<Tex> {
        let (path, name) = out.rsplit_once('.')?;
        let p = self.s.prims[*self.by_path.get(path)?].clone();
        if now(&p, "info:id").map(|v| v.text().to_string()).as_deref() != Some("UsdUVTexture") {
            return None;
        }
        let file = now(&p, "inputs:file")?.text().to_string();
        let i = match self.pictures.get(&file) {
            Some(i) => *i,
            None => {
                let Some(src) = (self.find)(&file) else {
                    self.a.note(format!("the picture '{file}' is not there"));
                    return None;
                };
                self.a.pictures.push(src);
                self.pictures.insert(file, self.a.pictures.len() - 1);
                self.a.pictures.len() - 1
            }
        };
        let mut t = Tex::of(i);
        t.channel = match name {
            "outputs:r" => 1,
            "outputs:g" => 2,
            "outputs:b" => 3,
            "outputs:a" => 4,
            _ => 0,
        };
        let wrap = |k: &str| match now(&p, k).map_or("", |v| v.text()) {
            "clamp" | "black" => 2,
            "mirror" => 1,
            _ => 0,
        };
        t.wrap = [wrap("inputs:wrapS"), wrap("inputs:wrapT")];
        // (the places that it lies by: a reader of another set than the first)
        if let Some(q) = prop(&p, "inputs:st").and_then(|x| x.targets.first()).and_then(|x| x.rsplit_once('.')).and_then(|x| self.by_path.get(x.0)).map(|i| &self.s.prims[*i]) {
            let reader = if now(q, "info:id").is_some_and(|v| v.text() == "UsdTransform2d") {
                prop(q, "inputs:in").and_then(|x| x.targets.first()).and_then(|x| x.rsplit_once('.')).and_then(|x| self.by_path.get(x.0)).map(|i| &self.s.prims[*i])
            } else {
                Some(q)
            };
            if let Some(name) = reader.and_then(|r| now(r, "inputs:varname")).map(|v| v.text().to_string()).filter(|n| !n.is_empty()) {
                if !self.sets.contains(&name) {
                    self.sets.push(name.clone())
                }
                t.second = self.sets.iter().position(|n| *n == name) == Some(1);
                if self.sets.len() > 2 {
                    self.a.note("texture places beyond the second set are not read: the first set stands for them")
                }
            }
        }
        // moved, turned, scaled by a node between
        if let Some(q) = prop(&p, "inputs:st").and_then(|x| x.targets.first()).and_then(|x| x.rsplit_once('.')).and_then(|x| self.by_path.get(x.0)).map(|i| &self.s.prims[*i])
            && now(q, "info:id").is_some_and(|v| v.text() == "UsdTransform2d")
        {
            let two = |n: &str, d: [f64; 2]| {
                let v = nums(q, n);
                if v.len() >= 2 { [v[0], v[1]] } else { d }
            };
            let (o, k, r) = (two("inputs:translation", [0.0; 2]), two("inputs:scale", [1.0; 2]), one(q, "inputs:rotation", 0.0).to_radians());
            let (sn, cs) = r.sin_cos();
            // of v upwards: u' = M u + o; ours go down, v = 1 - v
            let m = [[cs * k[0], -sn * k[1]], [sn * k[0], cs * k[1]]];
            t.map = [[m[0][0], -m[0][1], m[0][1] + o[0]], [-m[1][0], m[1][1], 1.0 - m[1][1] - o[1]]]
        }
        Some(t)
    }
    fn mesh(&mut self, i: usize, p: &Prim) -> Result<Vec<Body>> {
        let pts = nums(p, "points");
        let (counts, index) = (nums(p, "faceVertexCounts"), nums(p, "faceVertexIndices"));
        let n = pts.len() / 3;
        ensure!(n <= PLACES && index.len() <= CORNERS, "more than {} triangles", CORNERS / 3);
        ensure!(index.iter().all(|v| *v >= 0.0 && (*v as usize) < n), "a face of '{}' names a place that is not there", p.name);
        ensure!(counts.iter().all(|v| *v >= 0.0) && counts.iter().sum::<f64>() as usize <= index.len(), "faces of '{}' have more corners than there are", p.name);
        let flip = now(p, "orientation").is_some_and(|v| v.text() == "leftHanded");
        // values at places, at corners, or of faces
        struct Of {
            v: Vec<f64>,
            wide: usize,
            how: u8,
            index: Vec<f64>,
        }
        let of = |name: &str, wide: usize| -> Option<Of> {
            let x = prop(p, name)?;
            let v = now(p, name)?.nums().to_vec();
            let index = nums(p, &format!("{name}:indices")).to_vec();
            let have = if index.is_empty() { v.len() / wide } else { index.len() };
            let how = match x.interp.as_str() {
                "faceVarying" => 1,
                "uniform" => 2,
                "constant" => 3,
                "vertex" | "varying" => 0,
                // (as many as there are says what they are of)
                _ if have == n => 0,
                _ if have == p_index(p) => 1,
                _ => 3,
            };
            Some(Of { v, wide, how, index })
        };
        fn p_index(p: &Prim) -> usize {
            nums(p, "faceVertexIndices").len()
        }
        let get = |o: &Option<Of>, place: usize, corner: usize, face: usize| -> Option<Vec<f64>> {
            let o = o.as_ref()?;
            let mut k = match o.how {
                0 => place,
                1 => corner,
                2 => face,
                _ => 0,
            };
            if !o.index.is_empty() {
                k = *o.index.get(k)? as usize
            }
            o.v.get(k * o.wide..k * o.wide + o.wide).map(|v| v.to_vec())
        };
        let nrm = of("primvars:normals", 3).or_else(|| of("normals", 3));
        let own = self.bound(i);
        let named = self.sets_of.get(&own).cloned().unwrap_or_default();
        let set = |k: usize| named.get(k).map(|n| format!("primvars:{n}")).filter(|n| prop(p, n).is_some());
        let st = set(0).or_else(|| ["primvars:st", "primvars:st0", "primvars:UVMap", "primvars:map1", "primvars:uv"].iter().find(|k| prop(p, k).is_some()).map(|k| k.to_string()).or_else(|| p.props.iter().filter(|(k, x)| k.starts_with("primvars:") && x.ty.starts_with("texCoord2")).map(|x| x.0.clone()).min()));
        let uv = st.and_then(|k| of(&k, 2));
        let uv2 = set(1).and_then(|k| of(&k, 2));
        let (col, cov) = (of("primvars:displayColor", 3), of("primvars:displayOpacity", 1));
        // parts of the faces with a material of their own
        let mut subsets: Vec<(Vec<f64>, usize)> = vec![];
        for c in self.s.prims[i].children.clone() {
            let q = &self.s.prims[c];
            if q.ty == "GeomSubset"
                && let Some(t) = prop(q, "material:binding").and_then(|x| x.targets.first()).cloned()
            {
                let faces = nums(q, "indices").to_vec();
                let m = self.material(&t);
                subsets.push((faces, m))
            }
        }
        let mut mats = vec![Some(own)];
        let mut face_mat: HashMap<usize, u32> = HashMap::new();
        for (f, m) in subsets {
            mats.push(Some(m));
            let k = mats.len() as u32 - 1;
            f.iter().for_each(|f| {
                face_mat.insert(*f as usize, k);
            })
        }
        let mut g = Geometry { places: pts.chunks_exact(3).map(|c| [c[0] as f32, c[1] as f32, c[2] as f32]).collect(), crease: 45.0, ..Default::default() };
        // (what is to be subdivided is smooth)
        if now(p, "subdivisionScheme").is_none_or(|v| v.text() != "none") {
            g.crease = 80.0
        }
        let has_material = own != 0 || mats.len() > 1;
        let mut at = 0;
        for (f, c) in counts.iter().enumerate() {
            let c = *c as usize;
            let (tris, fine) = fan_within(c, |k| g.places[index[at + k] as usize].map(f64::from), &mut self.work);
            if !fine {
                self.a.note("faces of very many corners that are not convex are fans: they may cover more than they do")
            }
            for mut t in tris {
                self.corners += 3;
                ensure!(self.corners <= CORNERS, "more than {} triangles", CORNERS / 3);
                if flip {
                    t.swap(1, 2)
                }
                for k in t {
                    let place = index[at + k] as usize;
                    let color = match get(&col, place, at + k, f).filter(|_| !has_material) {
                        Some(c) => code([c[0], c[1], c[2], get(&cov, place, at + k, f).map_or(1.0, |v| v[0])]),
                        None => WHITE,
                    };
                    g.corners.push(Corner {
                        place: place as u32,
                        normal: get(&nrm, place, at + k, f).map(|v| [v[0] as f32, v[1] as f32, v[2] as f32]).filter(|v| *v != [0.0; 3]),
                        uv: get(&uv, place, at + k, f).map_or([0.0; 2], |v| [v[0] as f32, 1.0 - v[1] as f32]),
                        uv2: get(&uv2, place, at + k, f).map_or([0.0; 2], |v| [v[0] as f32, 1.0 - v[1] as f32]),
                        color,
                    })
                }
                g.mats.push(face_mat.get(&f).copied().unwrap_or(0))
            }
            at += c
        }
        g.moved = self.moved(p);
        if g.moved.iter().any(|m| m.1.len() != g.places.len()) {
            g.moved.clear()
        }
        Ok(vec![self.body(g, mats)])
    }
}
