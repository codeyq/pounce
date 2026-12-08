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
/// A variant, held beside the prim that it is of until the stage is composed; its name is `{set=choice}`, as OpenUSD writes the path of one.
pub const HELD: u8 = 3;
pub fn held_name(set: &str, choice: &str) -> String {
    format!("{{{set}={choice}}}")
}
/// The set and the choice of a variant that is held.
fn of_held(name: &str) -> Option<(&str, &str)> {
    name.strip_prefix('{')?.strip_suffix('}')?.split_once('=')
}
/// A variant that is chosen by whoever draws a file: of the set of a prim (its path; empty: of every prim that has such a set).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    pub prim: String,
    pub set: String,
    pub choice: String,
}
impl Choice {
    /// Choices as they are written: `/Chair{color=red}`, or `{color=red}` of every prim, apart by spaces, commas or lines.
    pub fn list(text: &str) -> Result<Vec<Choice>> {
        let mut out: Vec<Choice> = vec![];
        let mut rest = text.trim_start_matches(|c: char| c.is_whitespace() || c == ',' || c == ';');
        while !rest.is_empty() {
            ensure!(out.len() < 256, "more than 256 variants are chosen");
            let open = rest.find('{').with_context(|| format!("'{rest}' is no choice of a variant: /Prim{{set=choice}} or {{set=choice}}"))?;
            let close = rest[open..].find('}').map(|k| k + open).with_context(|| format!("'{rest}' does not end with }}"))?;
            let prim = rest[..open].trim().to_string();
            ensure!(prim.is_empty() || (prim.starts_with('/') && !prim.contains(char::is_whitespace)), "'{prim}' is no path of a prim: it begins with /");
            let (set, choice) = rest[open + 1..close].split_once('=').with_context(|| format!("'{}' has no '=': {{set=choice}}", &rest[open..=close]))?;
            let (set, choice) = (set.trim(), choice.trim());
            ensure!(!set.is_empty(), "a choice of a variant without its set");
            let c = Choice { prim: prim.trim_end_matches('/').to_string(), set: set.into(), choice: choice.into() };
            // (the last of the same set of the same prim counts; none: the file's own)
            out.retain(|x| x.prim != c.prim || x.set != c.set);
            if !c.choice.is_empty() {
                out.push(c)
            }
            rest = rest[close + 1..].trim_start_matches(|c: char| c.is_whitespace() || c == ',' || c == ';');
        }
        Ok(out)
    }
    pub fn text(list: &[Choice]) -> String {
        list.iter().map(|c| format!("{}{}", c.prim, held_name(&c.set, &c.choice))).collect::<Vec<_>>().join(" ")
    }
}
#[derive(Clone, Debug, Default)]
pub struct Prim {
    pub name: String,
    pub ty: String,
    /// 0: defined, 1: over, 2: class, `HELD`: a variant.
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
    /// Sets of variants of the prims of the scene, once it is composed.
    pub sets: Vec<Variants>,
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
                self.need(b'=')?;
                // each with a body of its own, kept beside the prim: which one is said when the stage is composed (`choose`)
                self.need(b'{')?;
                while !self.eat(b'}') {
                    ensure!(self.at < self.b.len(), "variants do not end");
                    let name = self.string()?;
                    let meta = self.meta()?;
                    let n = held_name(&set, &name);
                    let held = match self.s.prims[prim].children.iter().copied().find(|c| self.s.prims[*c].name == n) {
                        Some(h) => h,
                        None => self.s.add(prim, Prim { name: n, spec: HELD, meta, ..Default::default() })?,
                    };
                    self.body(held)?;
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
        if k.ends_with(".times") {
            continue;
        }
        let times = format!("{k}.times");
        let mut theirs = x.meta.get(&times).map_or(vec![], |v| v.nums().to_vec());
        let here = &mut s.prims[to].meta;
        match (k.as_str(), here.get(k).cloned()) {
            (_, None) => {
                here.insert(k.clone(), v.clone());
                if !theirs.is_empty() {
                    here.insert(times, Val::Nums(theirs));
                }
            }
            // the choices of sets that the stronger one does not choose
            ("variants", Some(own)) => {
                let mut t = own.texts();
                for c in v.texts().chunks_exact(2) {
                    if !t.chunks_exact(2).any(|o| o[0] == c[0]) {
                        t.extend([c[0].clone(), c[1].clone()])
                    }
                }
                here.insert(k.clone(), Val::Texts(t));
            }
            // arcs after its own, and their times (a pair of each; nothing is no offset and no scale)
            ("references" | "payload" | "inherits" | "specializes", Some(own)) => {
                let (mine, other) = (own.texts(), v.texts());
                let mut m = here.get(&times).map_or(vec![], |v| v.nums().to_vec());
                m.resize(mine.len(), 0.0);
                theirs.resize(other.len(), 0.0);
                m.extend(theirs);
                here.insert(k.clone(), Val::Texts(mine.into_iter().chain(other).collect()));
                here.insert(times, Val::Nums(m));
            }
            _ => {}
        }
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
    read_chosen(b, dir, &[])
}
/// The same with variants that whoever draws it chose.
pub fn read_chosen(b: &[u8], dir: Option<&Path>, pick: &[Choice]) -> Result<Asset> {
    if b.starts_with(b"PK\x03\x04") {
        let files = stored(b)?;
        let first = files.iter().find(|f| [".usda", ".usdc", ".usd"].iter().any(|e| f.0.to_ascii_lowercase().ends_with(e))).context("there is no USD file in it")?;
        let mut s = stage(&b[first.1.clone()])?;
        let get = |n: &str| {
            let n = n.trim_start_matches("./").replace('\\', "/");
            let last = n.rsplit('/').next().unwrap_or("").to_string();
            files.iter().find(|f| f.0 == n).or_else(|| files.iter().find(|f| f.0.rsplit('/').next() == Some(&last))).map(|f| b[f.1.clone()].to_vec())
        };
        compose(&mut s, &|n| get(n).map(|b| (b, None)), 0, &mut HashMap::new(), Some(pick))?;
        return build(s, &|n| get(n).map(|b| Source::Bytes(Arc::new(b))));
    }
    let mut s = stage(b)?;
    let open = |n: &str| {
        let p = beside(dir, n.trim_start_matches("./"))?;
        Some((pn_base::bounded::read(&p, BYTES).ok()?, Some(p)))
    };
    compose(&mut s, &open, 0, &mut HashMap::new(), Some(pick))?;
    build(s, &|n| beside(dir, n.trim_start_matches("./")).map(Source::File))
}
/// Where the files of layers are, by the names that others give them: their bytes and their place.
type Open<'a> = &'a dyn Fn(&str) -> Option<(Vec<u8>, Option<PathBuf>)>;
/// Files of layers that one is composed of.
const LAYERS: usize = 64;
/// Layers below a stage, and the arcs of its prims, as weaker opinions.
/// `pick`: of the stage that is drawn, the variants that whoever draws it chose; None: a layer, whose variants are held until then.
fn compose(s: &mut Stage, open: Open, deep: usize, kept: &mut HashMap<String, Option<Arc<Stage>>>, pick: Option<&[Choice]>) -> Result<()> {
    ensure!(deep < 16, "layers lie in one another too deep");
    fn load(name: &str, open: Open, deep: usize, kept: &mut HashMap<String, Option<Arc<Stage>>>) -> Result<Option<Arc<Stage>>> {
        if let Some(x) = kept.get(name) {
            return Ok(x.clone());
        }
        ensure!(kept.len() < LAYERS, "more than {LAYERS} layers");
        kept.insert(name.into(), None);
        let Some((b, path)) = open(name) else { return Ok(None) };
        let mut l = stage(&b).with_context(|| name.to_string())?;
        compose(&mut l, open, deep + 1, kept, None)?;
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
    // (what an arc brings may have arcs of its own: they come later in the list; what lies in a variant is composed when it is chosen, in the stage that is drawn)
    let mut i = 1;
    let mut held = vec![false];
    let mut done: std::collections::HashSet<usize> = Default::default();
    let mut rounds = 0;
    while i < s.prims.len() {
        while held.len() <= i {
            let k = held.len();
            let up = s.prims[k].parent.unwrap_or(0).min(k - 1);
            held.push(s.prims[k].spec == HELD || held[up])
        }
        if held[i] {
            i += 1;
            continue;
        }
        let mut more = false;
        if let Some(pick) = pick {
            more = choose(s, i, pick, &mut done)?
        }
        let arcs = ["references", "payload", "inherits", "specializes"].iter().any(|k| s.prims[i].meta.contains_key(*k));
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
                    // (a path, as a layer of MaterialX names its first material)
                    let deep = || (1..of.prims.len()).find(|k| d.contains('/') && of.path(*k) == format!("/{d}"));
                    of.prims[0].children.iter().copied().find(|k| of.prims[*k].name == d).or_else(deep).or(of.prims[0].children.first().copied())
                } else {
                    (1..of.prims.len()).find(|k| of.path(*k) == *at)
                };
                let Some(from) = from.filter(|f| src.is_some() || *f != i) else {
                    s.notes.push(format!("'{at}' of '{file}' is not there"));
                    continue;
                };
                let mut part = subtree(of, from);
                // (what it says of its own prims it says of those that it is brought to)
                mapped(&mut part, &of.path(from), &s.path(i));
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
        // a variant or an arc may bring the other: once more, as long as they do
        if (more || arcs) && rounds < 64 {
            rounds += 1;
            continue;
        }
        rounds = 0;
        i += 1
    }
    if pick.is_some() {
        s.sets = sets(s, &held_or_class(s));
    }
    s.notes.dedup();
    Ok(())
}
/// Prims that are not in the scene: in a variant that is held, or in a class.
fn held_or_class(s: &Stage) -> Vec<bool> {
    let mut out = vec![false; s.prims.len()];
    for k in 1..s.prims.len() {
        let up = s.prims[k].parent.unwrap_or(0);
        out[k] = matches!(s.prims[k].spec, 2 | HELD) || (up < k && out[up])
    }
    out
}
/// Targets of relationships and connections of a part of a layer, from where it lies there to where it is brought.
fn mapped(s: &mut Stage, from: &str, to: &str) {
    if from == to || from == "/" {
        return;
    }
    let map = |t: &mut String| {
        if let Some(rest) = t.strip_prefix(from).filter(|r| r.is_empty() || r.starts_with(['/', '.', '{'])) {
            *t = format!("{to}{rest}")
        }
    };
    for p in &mut s.prims {
        for x in p.props.values_mut() {
            x.targets.iter_mut().for_each(map)
        }
    }
}
/// The variants of a prim that are chosen, as what is said weaker than the prim itself: by whoever draws it, else by the file. True: something came.
fn choose(s: &mut Stage, i: usize, pick: &[Choice], done: &mut std::collections::HashSet<usize>) -> Result<bool> {
    let new: Vec<usize> = s.prims[i].children.iter().copied().filter(|c| s.prims[*c].spec == HELD && !done.contains(c)).collect();
    if new.is_empty() {
        return Ok(false);
    }
    let path = s.path(i);
    let own = s.prims[i].meta.get("variants").map(Val::texts).unwrap_or_default();
    let mut sets: Vec<String> = vec![];
    for c in &new {
        if let Some((set, _)) = of_held(&s.prims[*c].name)
            && !sets.iter().any(|x| x == set)
        {
            sets.push(set.into())
        }
    }
    let mut todo = vec![];
    let mut sel = own.clone();
    for set in sets {
        let of_set: Vec<(usize, String)> = s.prims[i].children.iter().filter_map(|c| of_held(&s.prims[*c].name).filter(|x| x.0 == set).map(|x| (*c, x.1.to_string()))).collect();
        let find = |c: &str| of_set.iter().find(|x| x.1 == c).map(|x| x.0);
        let file = own.chunks_exact(2).find(|c| c[0] == set).map(|c| c[1].clone());
        let mut chosen = file.clone();
        if let Some(c) = pick.iter().rev().find(|c| c.set == set && (c.prim == path || c.prim.is_empty())) {
            match find(&c.choice) {
                Some(_) => chosen = Some(c.choice.clone()),
                None => say(s, format!("{path} has no variant '{}' of '{set}' that was chosen: the file's own is drawn", c.choice)),
            }
        }
        match chosen {
            Some(c) => match find(&c) {
                Some(k) if !done.contains(&k) => {
                    todo.push(k);
                    // (what is chosen is said of the prim)
                    if file.as_deref() != Some(c.as_str()) {
                        sel.chunks_exact_mut(2).filter(|x| x[0] == set).for_each(|x| x[1] = c.clone());
                        if !sel.chunks_exact(2).any(|x| x[0] == set) {
                            sel.extend([set.clone(), c.clone()])
                        }
                    }
                }
                Some(_) => {}
                None => say(s, format!("{path}: the variant '{c}' of '{set}' that the file chooses is not there")),
            },
            None => say(s, "a set of variants of which none is chosen is left out".into()),
        }
        done.extend(of_set.iter().map(|x| x.0));
    }
    if sel != own {
        s.prims[i].meta.insert("variants".into(), Val::Texts(sel));
    }
    for k in &todo {
        let v = subtree(s, *k);
        graft(s, &v, 0, i, 0)?
    }
    Ok(!todo.is_empty())
}
fn say(s: &mut Stage, n: String) {
    if s.notes.len() < 64 && !s.notes.contains(&n) {
        s.notes.push(n)
    }
}
/// Sets of variants of the prims of the scene, and what is chosen of each.
fn sets(s: &Stage, out_of: &[bool]) -> Vec<Variants> {
    let mut out: Vec<Variants> = vec![];
    for i in 0..s.prims.len() {
        if out_of.get(i).copied().unwrap_or(true) || s.prims[i].spec == HELD {
            continue;
        }
        let own = s.prims[i].meta.get("variants").map(Val::texts).unwrap_or_default();
        for c in &s.prims[i].children {
            let Some((set, choice)) = of_held(&s.prims[*c].name).filter(|_| s.prims[*c].spec == HELD) else { continue };
            let path = s.path(i);
            match out.iter_mut().find(|v| v.prim == path && v.set == set) {
                Some(v) => v.choices.push(choice.into()),
                None => out.push(Variants { prim: path, set: set.into(), choices: vec![choice.into()], chosen: own.chunks_exact(2).find(|c| c[0] == set).map(|c| c[1].clone()) }),
            }
            if out.len() >= 1024 {
                break;
            }
        }
    }
    for v in &mut out {
        v.chosen = v.chosen.take().filter(|c| v.choices.contains(c))
    }
    out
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
    let lead = b.iter().position(|c| !c.is_ascii_whitespace() && !matches!(c, 0xef | 0xbb | 0xbf)).unwrap_or(0);
    if b.starts_with(b"PXR-USDC") {
        usdc::read(b)
    } else if b[lead..].starts_with(b"<") {
        mtlx::read(b)
    } else {
        text(b)
    }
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
/// What a surface of a file is, by the node that makes it.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Model {
    Preview,
    Standard,
    OpenPbr,
    Gltf,
}
impl Model {
    fn of(id: &str) -> Option<Model> {
        Some(match id {
            "UsdPreviewSurface" | "ND_UsdPreviewSurface_surfaceshader" => Model::Preview,
            _ if id.starts_with("ND_standard_surface_surfaceshader") => Model::Standard,
            _ if id.starts_with("ND_open_pbr_surface_surfaceshader") => Model::OpenPbr,
            _ if id.starts_with("ND_gltf_pbr_surfaceshader") => Model::Gltf,
            _ => return None,
        })
    }
}
/// What an input of a node is.
enum In {
    None,
    Value(Vec<f64>),
    /// With what it is multiplied (of normals: their strength).
    Picture(Tex, f64),
    /// A node that is not read, by its id.
    Other(String),
}
fn id_of(p: &Prim) -> String {
    now(p, "info:id").map_or(String::new(), |v| v.text().to_string())
}
/// Inputs of a surface (names and defaults of the nodedefs of MaterialX's library, libraries/bxdf): its colour as a weight and a colour, metal, roughness,
/// index of refraction and the weight of the reflection, glow as a weight and a colour, coverage (true: three numbers), normals, and what is not drawn
/// when it is other than its default.
struct Names {
    weight: (&'static str, f64),
    color: (&'static str, [f64; 3]),
    metal: (&'static str, f64),
    rough: (&'static str, f64),
    ior: (&'static str, f64),
    spec: (&'static str, ()),
    glow: (&'static str, f64),
    glow_color: (&'static str, [f64; 3]),
    cover: (&'static str, bool),
    normal: &'static str,
    not: &'static [(&'static str, f64)],
}
/// standard_surface.mtlx, ND_standard_surface_surfaceshader (version 1.0.1)
const STANDARD: Names = Names {
    weight: ("base", 1.0),
    color: ("base_color", [0.8; 3]),
    metal: ("metalness", 0.0),
    rough: ("specular_roughness", 0.2),
    ior: ("specular_IOR", 1.5),
    spec: ("specular", ()),
    glow: ("emission", 0.0),
    glow_color: ("emission_color", [1.0; 3]),
    cover: ("opacity", true),
    normal: "normal",
    not: &[("transmission", 0.0), ("subsurface", 0.0), ("sheen", 0.0), ("coat", 0.0), ("thin_film_thickness", 0.0)],
};
/// The same, ND_standard_surface_surfaceshader_100 (version 1.0.0)
const STANDARD_100: Names = Names { weight: ("base", 0.8), color: ("base_color", [1.0; 3]), ..STANDARD };
/// open_pbr_surface.mtlx, ND_open_pbr_surface_surfaceshader
const OPEN_PBR: Names = Names {
    weight: ("base_weight", 1.0),
    color: ("base_color", [0.8; 3]),
    metal: ("base_metalness", 0.0),
    rough: ("specular_roughness", 0.3),
    ior: ("specular_ior", 1.5),
    spec: ("specular_weight", ()),
    glow: ("emission_luminance", 0.0),
    glow_color: ("emission_color", [1.0; 3]),
    cover: ("geometry_opacity", false),
    normal: "geometry_normal",
    not: &[("transmission_weight", 0.0), ("subsurface_weight", 0.0), ("fuzz_weight", 0.0), ("coat_weight", 0.0), ("thin_film_weight", 0.0)],
};
/// gltf_pbr.mtlx, ND_gltf_pbr_surfaceshader
const GLTF: Names = Names {
    weight: ("", 1.0),
    color: ("base_color", [1.0; 3]),
    metal: ("metallic", 1.0),
    rough: ("roughness", 1.0),
    ior: ("ior", 1.5),
    spec: ("specular", ()),
    glow: ("emissive_strength", 1.0),
    glow_color: ("emissive", [0.0; 3]),
    cover: ("alpha", false),
    normal: "normal",
    not: &[("transmission", 0.0), ("clearcoat", 0.0), ("iridescence", 0.0)],
};
/// usd_preview_surface.mtlx, ND_UsdPreviewSurface_surfaceshader
const PREVIEW: Names = Names {
    weight: ("", 1.0),
    color: ("diffuseColor", [0.18; 3]),
    metal: ("metallic", 0.0),
    rough: ("roughness", 0.5),
    ior: ("ior", 1.5),
    spec: ("", ()),
    glow: ("", 1.0),
    glow_color: ("emissiveColor", [0.0; 3]),
    cover: ("opacity", false),
    normal: "normal",
    not: &[("clearcoat", 0.0), ("useSpecularWorkflow", 0.0)],
};
/// A network that makes places of places by a move, turns and scales: the rows of it.
fn affine(n: &net::Net) -> Option<[[f64; 3]; 2]> {
    let mut any = false;
    n.pictures(&mut |_, _| any = true);
    if any {
        return None;
    }
    let f = |u: f64, v: f64| {
        let x = n.at([u, v], &|_, _, _| [0.0; 4]);
        [x.0[0], x.0[1]]
    };
    let (o, x, y) = (f(0.0, 0.0), f(1.0, 0.0), f(0.0, 1.0));
    let m = [0, 1].map(|i| [x[i] - o[i], y[i] - o[i], o[i]]);
    let holds = [(0.3, 0.7), (2.0, -1.5), (-3.1, 0.2)].iter().all(|(u, v)| {
        let w = f(*u, *v);
        (0..2).all(|i| (m[i][0] * u + m[i][1] * v + m[i][2] - w[i]).abs() < 1e-6)
    });
    holds.then_some(m)
}
fn build(s: Stage, find: &dyn Fn(&str) -> Option<Source>) -> Result<Asset> {
    let root = &s.prims[0].meta;
    let z = root.get("upAxis").is_some_and(|v| v.text() == "Z");
    let rate = root.get("timeCodesPerSecond").or(root.get("framesPerSecond")).and_then(Val::num).filter(|v| *v > 1e-3).unwrap_or(24.0);
    // (what is first in it is first in the picture)
    let start = root.get("startTimeCode").and_then(Val::num).filter(|v| v.is_finite() && v.abs() < 1e9).unwrap_or(0.0);
    let metres = root.get("metersPerUnit").and_then(Val::num).filter(|v| *v > 1e-9 && *v < 1e9).unwrap_or(0.01);
    let a = Asset { turn: if z { Z_UP } else { Y_UP }, metres, notes: s.notes.clone(), beside: s.files.clone(), surfaces: vec![Surface::default()], variants: s.sets.clone(), ..Default::default() };
    let by_path = (0..s.prims.len()).map(|i| (s.path(i), i)).collect();
    let mut m = Made { s, a, by_path, surfaces: HashMap::new(), pictures: HashMap::new(), find, rate, start, corners: 0, work: EARS, sets: vec![], sets_of: HashMap::new() };
    // prims stand behind what they hang on
    let mut part_of: HashMap<usize, usize> = HashMap::new();
    for i in 1..m.s.prims.len() {
        let up = m.s.prims[i].parent.unwrap_or(0);
        if m.s.prims[i].spec >= 2 || (up != 0 && !part_of.contains_key(&up)) {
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
            "DistantLight" | "SphereLight" | "DiskLight" | "RectLight" | "DomeLight" | "CylinderLight" => self.lamp(&p, &mut part),
            "GeometryLight" | "PortalLight" | "PluginLight" | "MeshLight" | "VolumeLight" => self.a.note(format!("lights of the kind {} are not drawn", p.ty)),
            "PointInstancer" | "Skeleton" | "SkelRoot" | "SkelAnimation" => {}
            "BasisCurves" | "NurbsCurves" | "NurbsPatch" => self.a.note("curves and patches are not drawn"),
            _ => {}
        }
        Ok(part)
    }
    /// UsdLux (OpenUSD's documentation of UsdLuxLightAPI, UsdLuxShapingAPI, UsdLuxShadowAPI and of each light): what it gives is colour times
    /// intensity times 2 to the exposure, divided by its size where it is normalised (the area; of a distant light the disc of its angle); the colour of a
    /// colour temperature multiplies it. Here a light's colour is what it gives at one unit of distance to a surface that faces it: a source of so much radiance
    /// and of area `A` gives `L A / d²` (of a ball and a disc the area of a disc of its radius, of a cylinder its length times its width), a distant one
    /// `L π sin²(angle / 2)`, the surroundings `L`. Lights with a primary axis shine along -z of their part; discs and rectangles to that side alone.
    fn lamp(&mut self, p: &Prim, part: &mut Part) {
        use std::f64::consts::PI;
        let get = |n: &str, def: f64| one(p, &format!("inputs:{n}"), one(p, n, def));
        let c = three(p, "inputs:color", three(p, "color", [1.0; 3]));
        let k = get("intensity", 1.0) * 2f64.powf(get("exposure", 0.0).clamp(-32.0, 32.0));
        let normal = get("normalize", 0.0) != 0.0;
        // (degrees off the axis, as ShapingAPI has it)
        let cone = get("shaping:cone:angle", 90.0).clamp(0.0, 180.0);
        let soft = get("shaping:cone:softness", 0.0).clamp(0.0, 1.0);
        let r = get("radius", 0.5).abs();
        let point = get("treatAsPoint", 0.0) != 0.0 || get("treatAsLine", 0.0) != 0.0;
        let shaped = cone < 90.0;
        // kind, size, what it gives at a unit to what it gives, the area by which it is normalised, the cone and its softness
        let (kind, size, area, by, cone, soft) = match p.ty.as_str() {
            "DistantLight" => {
                let a = get("angle", 0.53).clamp(0.0, 360.0);
                let s = (a.to_radians() * 0.5).min(PI * 0.5).sin();
                let disc = if a > 0.0 { PI * s * s } else { 1.0 };
                (LampKind::Sun, a, disc, disc, 180.0, 0.0)
            }
            "DomeLight" => (LampKind::Around, 0.0, 1.0, 1.0, 180.0, 0.0),
            "SphereLight" => (if shaped { LampKind::Spot } else { LampKind::Point }, if point { 0.0 } else { r * 2.0 }, PI * r * r, 4.0 * PI * r * r, cone * 2.0, soft),
            "DiskLight" => (LampKind::Spot, r * 2.0, PI * r * r, PI * r * r, cone.min(90.0) * 2.0, if shaped { soft } else { 1.0 }),
            "RectLight" => {
                let (w, h) = (get("width", 1.0).abs(), get("height", 1.0).abs());
                (LampKind::Spot, (w * h).sqrt(), w * h, w * h, cone.min(90.0) * 2.0, if shaped { soft } else { 1.0 })
            }
            _ => {
                let long = get("length", 1.0).abs();
                (if shaped { LampKind::Spot } else { LampKind::Point }, if point { 0.0 } else { r * 2.0 }, 2.0 * r * long, 2.0 * PI * r * long, cone * 2.0, soft)
            }
        };
        let gives = k * area / if normal { by.max(1e-12) } else { 1.0 };
        let mut reach = Reach { unit: if matches!(kind, LampKind::Sun | LampKind::Around) { 0.0 } else { 1.0 }, shadows: get("shadow:enable", 1.0) != 0.0, ..Default::default() };
        if get("enableColorTemperature", 0.0) != 0.0 {
            reach.kelvin = get("colorTemperature", 6500.0).clamp(1000.0, 10000.0)
        }
        if kind == LampKind::Around
            && let Some(file) = now(p, "inputs:texture:file").or(now(p, "texture:file")).map(|v| v.text().to_string()).filter(|f| !f.is_empty())
        {
            match (self.find)(&file) {
                Some(src) => {
                    self.a.pictures.push(src);
                    reach.picture = Some(self.a.pictures.len() - 1);
                    if !matches!(now(p, "inputs:texture:format").map_or("automatic", |v| v.text()), "automatic" | "latlong") {
                        self.a.note("pictures of surroundings are read as latitude and longitude, whatever form they say they have")
                    }
                }
                None => self.a.note(format!("the picture '{file}' is not there")),
            }
        }
        if get("shaping:focus", 0.0) > 0.0 {
            self.a.note("the focus of lights is not drawn")
        }
        if three(p, "inputs:shadow:color", [0.0; 3]) != [0.0; 3] {
            self.a.note("shadows of a colour are drawn black")
        }
        if get("diffuse", 1.0) != 1.0 || get("specular", 1.0) != 1.0 {
            self.a.note("what lights give to the diffuse or the mirrored light alone is not drawn")
        }
        part.light = Some(Lamp { kind, color: scaled(c, gives), cone, soft, size });
        part.reach = Some(Box::new(reach))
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
        // its surface: MaterialX's, else the universal one (UsdShade: an output for each context of rendering), else the preview surface that lies in it
        let mut shader = None;
        for k in ["outputs:mtlx:surface", "outputs:surface", "outputs:universal:surface", "outputs:glslfx:surface"] {
            if let Some(t) = prop(&self.s.prims[m], k).and_then(|p| p.targets.first()).cloned()
                && let Some(x) = self.node_of(&t, 0).filter(|x| Model::of(&id_of(&self.s.prims[*x])).is_some())
            {
                shader = Some(x);
                break;
            }
        }
        let preview = |p: &Prim| now(p, "info:id").is_some_and(|v| v.text() == "UsdPreviewSurface");
        let mut s = Surface { name: self.s.prims[m].name.clone(), color: [0.18, 0.18, 0.18, 1.0], ..Default::default() };
        self.sets.clear();
        let model = shader.and_then(|k| Model::of(&id_of(&self.s.prims[k])));
        if let (Some(k), Some(model)) = (shader, model.filter(|m| *m != Model::Preview)) {
            self.shaded(k, model, &mut s);
            return self.keep(m, s);
        }
        let shader = shader.filter(|_| model == Some(Model::Preview)).or_else(|| self.s.prims[m].children.iter().copied().find(|c| preview(&self.s.prims[*c])));
        let other = (0..self.s.prims.len()).find(|k| self.s.prims[*k].parent == Some(m) && id_of(&self.s.prims[*k]).ends_with("surfaceshader"));
        match shader {
            Some(k) if id_of(&self.s.prims[k]) != "UsdPreviewSurface" => self.shaded(k, Model::Preview, &mut s),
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
                    // (what the picture is multiplied with: its scale, UsdUVTexture of the UsdPreviewSurface Specification)
                    let k = t.rsplit_once('.').and_then(|x| self.by_path.get(x.0)).map(|i| nums(&self.s.prims[*i], "inputs:scale")).filter(|v| v.len() == 4).map_or([1.0; 4], |v| [v[0], v[1], v[2], v[3]]);
                    let ch = (x.channel as usize).saturating_sub(1).min(3);
                    match slot {
                        COLOR => {
                            s.color[..3].copy_from_slice(&k[..3]);
                            x.channel = 0
                        }
                        ROUGH => s.rough = k[ch],
                        METAL => s.metal = k[ch],
                        GLOW => {
                            s.glow = [k[0], k[1], k[2]];
                            x.channel = 0
                        }
                        // (from -1 to 1: twice what is stored, across as much more as they are stronger)
                        NORMAL => {
                            x.channel = 0;
                            if k[2] > 0.0 && k[0] >= 0.0 {
                                s.normals = k[0] / k[2]
                            }
                        }
                        _ => s.color[3] = k[ch],
                    }
                    s.pictures[slot] = Some(x)
                }
            }
            None => match other.map(|k| id_of(&self.s.prims[k])) {
                Some(id) => self.a.note(format!("a material of MaterialX's '{id}' is not read: it is grey")),
                None => self.a.note("a material is none of UsdPreviewSurface or of MaterialX: it is grey"),
            },
        }
        self.keep(m, s)
    }
    fn keep(&mut self, m: usize, s: Surface) -> usize {
        self.a.surfaces.push(s);
        let i = self.a.surfaces.len() - 1;
        self.surfaces.insert(m, i);
        self.sets_of.insert(i, std::mem::take(&mut self.sets));
        i
    }
    /// The node that an output names, through the outputs of node graphs that lie between.
    fn node_of(&self, out: &str, deep: usize) -> Option<usize> {
        let (path, name) = out.rsplit_once('.').unwrap_or((out, ""));
        let k = *self.by_path.get(path)?;
        let p = &self.s.prims[k];
        if matches!(p.ty.as_str(), "NodeGraph" | "Material") && deep < 16 {
            let t = prop(p, name)?.targets.first()?;
            return self.node_of(t, deep + 1);
        }
        Some(k)
    }
    /// What an input of a node is: its value, or the picture that it is connected to (through node graphs, their inputs, nodes that take a channel and
    /// those of normal maps), or a node that is not read.
    fn input(&mut self, node: usize, name: &str, deep: usize) -> In {
        let key = format!("inputs:{name}");
        let Some(x) = prop(&self.s.prims[node], &key) else { return In::None };
        match x.targets.first().cloned() {
            Some(t) if deep < 16 => self.connected(&t, deep + 1),
            Some(_) => In::None,
            None => now(&self.s.prims[node], &key).map(|v| v.nums().to_vec()).filter(|v| !v.is_empty()).map_or(In::None, In::Value),
        }
    }
    fn connected(&mut self, out: &str, deep: usize) -> In {
        let Some((path, name)) = out.rsplit_once('.') else { return In::None };
        let Some(k) = self.by_path.get(path).copied() else { return In::None };
        let ty = self.s.prims[k].ty.clone();
        if matches!(ty.as_str(), "NodeGraph" | "Material") {
            // an output of the graph, or an input of it that its nodes are connected to
            if let Some(n) = name.strip_prefix("inputs:") {
                return self.input(k, n, deep);
            }
            let Some(x) = prop(&self.s.prims[k], name) else { return In::None };
            return match x.targets.first().cloned() {
                Some(t) if deep < 16 => self.connected(&t, deep + 1),
                _ => now(&self.s.prims[k], name).map(|v| v.nums().to_vec()).filter(|v| !v.is_empty()).map_or(In::None, In::Value),
            };
        }
        let id = id_of(&self.s.prims[k]);
        match id.as_str() {
            "UsdUVTexture" => self.texture(out).map_or(In::None, |t| In::Picture(t, 1.0)),
            _ if ["ND_image_", "ND_tiledimage_", "ND_gltf_image_", "ND_gltf_colorimage"].iter().any(|p| id.starts_with(p)) => self.mtlx_texture(k, &id).map_or(In::None, |t| In::Picture(t, 1.0)),
            _ if id.starts_with("ND_normalmap") || id.starts_with("ND_gltf_normalmap") => {
                let scale = match self.input(k, "scale", deep) {
                    In::Value(v) => v.first().copied().unwrap_or(1.0),
                    _ => 1.0,
                };
                match self.input(k, if id.starts_with("ND_gltf") { "file" } else { "in" }, deep) {
                    In::Picture(t, _) => In::Picture(t, scale),
                    _ if id.starts_with("ND_gltf") => self.mtlx_texture(k, &id).map_or(In::None, |t| In::Picture(t, scale)),
                    x => x,
                }
            }
            _ if id.starts_with("ND_extract_") => {
                let i = match self.input(k, "index", deep) {
                    In::Value(v) => v.first().copied().unwrap_or(0.0).clamp(0.0, 3.0) as u8,
                    _ => 0,
                };
                match self.input(k, "in", deep) {
                    In::Picture(mut t, f) => {
                        t.channel = i + 1;
                        In::Picture(t, f)
                    }
                    In::Value(v) => In::Value(v.get(i as usize).map_or(vec![], |x| vec![*x])),
                    x => x,
                }
            }
            _ if id.starts_with("ND_constant_") || id.starts_with("ND_dot_") => self.input(k, if id.starts_with("ND_dot_") { "in" } else { "value" }, deep),
            _ => In::Other(id),
        }
    }
    /// What an input of a node computes, as a network; an error is the node that is not known.
    fn net_input(&mut self, node: usize, name: &str, def: net::Net, left: &mut usize, deep: usize) -> std::result::Result<net::Net, String> {
        let key = format!("inputs:{name}");
        let Some(x) = prop(&self.s.prims[node], &key) else { return Ok(def) };
        match x.targets.first().cloned() {
            Some(t) => self.net(&t, left, deep + 1),
            None => Ok(now(&self.s.prims[node], &key).map(|v| v.nums()).filter(|v| !v.is_empty()).map_or(def, |v| net::Net::Value(net::Val::of(v)))),
        }
    }
    /// The network behind an output: nodes that compute, pictures, places on the surface (`net`).
    fn net(&mut self, out: &str, left: &mut usize, deep: usize) -> std::result::Result<net::Net, String> {
        use net::{Net, Val as Nv};
        if deep > net::DEEP || *left == 0 {
            return Err("a network of too many nodes".into());
        }
        *left -= 1;
        let zero = || Net::Value(Nv::one(0.0));
        let Some((path, name)) = out.rsplit_once('.') else { return Ok(zero()) };
        let Some(k) = self.by_path.get(path).copied() else { return Ok(zero()) };
        if matches!(self.s.prims[k].ty.as_str(), "NodeGraph" | "Material") {
            if let Some(n) = name.strip_prefix("inputs:").map(str::to_string) {
                return self.net_input(k, &n, zero(), left, deep);
            }
            return match prop(&self.s.prims[k], name).and_then(|x| x.targets.first()).cloned() {
                Some(t) => self.net(&t, left, deep + 1),
                None => Ok(now(&self.s.prims[k], name).map(|v| v.nums()).filter(|v| !v.is_empty()).map_or_else(zero, |v| Net::Value(Nv::of(v)))),
            };
        }
        let id = id_of(&self.s.prims[k]);
        let starts = |p: &[&str]| p.iter().any(|p| id.starts_with(p));
        if id == "UsdUVTexture" {
            let p = self.s.prims[k].clone();
            let colours = now(&p, "inputs:sourceColorSpace").map_or("auto", |v| v.text()) != "raw" && !matches!(name, "outputs:a");
            let four = |n: &str, d: f64| Some(nums(&p, n)).filter(|v| v.len() == 4).map_or(Net::Value(Nv::one(d)), |v| Net::Value(Nv::of(v)));
            // (UsdUVTexture of the UsdPreviewSurface Specification: what is read times the scale, and the bias; of one channel that channel's)
            let ch = ["outputs:r", "outputs:g", "outputs:b", "outputs:a"].iter().position(|o| *o == name);
            let Some(t) = self.texture(out) else { return Ok(Nv::of(nums(&p, "inputs:fallback"))).map(Net::Value) };
            let all = Net::Picture { tex: Tex { channel: 0, ..t }, light: colours, wide: 4 };
            let all = Net::made("add", vec![Net::made("multiply", vec![all, four("inputs:scale", 1.0)], 4), four("inputs:bias", 0.0)], 4);
            return Ok(Net::take(all, ch.map_or(vec![0, 1, 2], |c| vec![c as u8])));
        }
        if starts(&["ND_image_", "ND_tiledimage_", "ND_gltf_image_", "ND_gltf_colorimage"]) {
            let wide = [("_float", 1), ("_vector2", 2), ("_color4", 4), ("_vector4", 4), ("_float_", 1)].iter().find(|t| id.contains(t.0)).map_or(3, |t| t.1);
            let light = id.contains("_color");
            return match self.mtlx_texture(k, &id) {
                Some(t) => Ok(Net::Picture { tex: Tex { channel: 0, ..t }, light, wide }),
                None => self.net_input(k, "default", zero(), left, deep),
            };
        }
        if starts(&["ND_constant_"]) {
            return self.net_input(k, "value", zero(), left, deep);
        }
        // (of a normal map what it is made of: how it lies is the surface's)
        if starts(&["ND_dot_", "ND_normalmap"]) {
            return self.net_input(k, "in", zero(), left, deep);
        }
        if starts(&["ND_texcoord_vector2", "ND_geompropvalue_vector2"]) {
            return Ok(Net::Place);
        }
        if starts(&["ND_extract_"]) {
            let i = match self.net_input(k, "index", zero(), left, deep)? {
                Net::Value(v) => v.0[0].clamp(0.0, 3.0) as u8,
                _ => 0,
            };
            return Ok(Net::take(self.net_input(k, "in", zero(), left, deep)?, vec![i]));
        }
        if starts(&["ND_separate2_", "ND_separate3_", "ND_separate4_"]) {
            let i = match name.trim_start_matches("outputs:") {
                "outg" | "outy" => 1,
                "outb" | "outz" => 2,
                "outa" | "outw" => 3,
                _ => 0,
            };
            return Ok(Net::take(self.net_input(k, "in", zero(), left, deep)?, vec![i]));
        }
        if starts(&["ND_swizzle_"]) {
            let wide = [("color3", 3), ("color4", 4), ("vector2", 2), ("vector3", 3), ("vector4", 4)].iter().find(|t| id.ends_with(t.0)).map_or(1, |t| t.1);
            let said = now(&self.s.prims[k], "inputs:channels").map_or(String::new(), |v| v.text().to_string());
            let mut places: Vec<u8> = said.chars().filter_map(|c| "rgba".find(c).or("xyzw".find(c))).map(|i| i as u8).take(wide).collect();
            places.resize(wide, 0);
            return Ok(Net::take(self.net_input(k, "in", zero(), left, deep)?, places));
        }
        let Some((node, inputs, wide)) = net::node(&id) else { return Err(id) };
        let mut of = vec![];
        for (n, d) in inputs {
            of.push(self.net_input(k, n, d.net(), left, deep)?)
        }
        Ok(Net::made(node, of, wide))
    }
    /// A network as a picture of the file, and how that lies: as its pictures do, where all of them lie alike and nothing else says where it is.
    fn baked(&mut self, mut n: net::Net) -> Tex {
        let mut lie: Vec<([[f64; 3]; 2], [u8; 2], bool)> = vec![];
        n.pictures(&mut |t, _| lie.push((t.map, t.wrap, t.second)));
        let placed = n.placed();
        let alike = !placed && lie.windows(2).all(|w| w[0] == w[1]);
        let plain = [[1., 0., 0.], [0., 1., 0.]];
        let (map, wrap, second) = match lie.first() {
            Some(l) if alike => *l,
            // (what is made of places alone goes on at its edges; with pictures it comes again, as they do)
            Some(_) => (plain, [0; 2], false),
            None => (plain, [2; 2], false),
        };
        if alike {
            n.lay(&|t| (t.map, t.wrap, t.second) = (plain, wrap, false))
        } else if lie.iter().any(|l| l.2) {
            self.a.note("a network of MaterialX of pictures that lie by different texture places: the first set stands for all")
        }
        self.a.pictures.push(Source::Made(Arc::new(n)));
        Tex { map, wrap, second, ..Tex::of(self.a.pictures.len() - 1) }
    }
    /// A picture of an image node of MaterialX (MaterialX Specification 1.38, "Texture Nodes": image, tiledimage; and the glTF nodes of its library).
    fn mtlx_texture(&mut self, k: usize, id: &str) -> Option<Tex> {
        let p = self.s.prims[k].clone();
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
        // (of one number: the first channel)
        t.channel = if id.contains("_float") { 1 } else { 0 };
        let wrap = |k: &str| match now(&p, k).map_or("", |v| v.text()) {
            "clamp" | "constant" => 2,
            "mirror" => 1,
            _ => 0,
        };
        t.wrap = [wrap("inputs:uaddressmode"), wrap("inputs:vaddressmode")];
        // the set of texture places: by number, or by the name of a primvar
        if let Some(q) = prop(&p, "inputs:texcoord").and_then(|x| x.targets.first()).and_then(|x| self.node_of(x, 0)).map(|i| self.s.prims[i].clone()) {
            let qid = id_of(&q);
            if qid.starts_with("ND_texcoord") {
                t.second = one(&q, "inputs:index", 0.0) == 1.0
            } else if let Some(name) = now(&q, "inputs:geomprop").or(now(&q, "inputs:varname")).map(|v| v.text().to_string()).filter(|n| !n.is_empty()) {
                if !self.sets.contains(&name) {
                    self.sets.push(name.clone())
                }
                t.second = self.sets.iter().position(|n| *n == name) == Some(1)
            }
        }
        // how often it is repeated (of tiledimage; and the scale of a glTF picture)
        let two = |n: &str| {
            let v = nums(&p, n);
            (v.len() >= 2).then(|| [v[0], v[1]])
        };
        let (k, o) = (two("inputs:uvtiling").or(two("inputs:scale").filter(|_| id.starts_with("ND_gltf"))).unwrap_or([1.0; 2]), two("inputs:uvoffset").filter(|_| !id.starts_with("ND_gltf")).unwrap_or([0.0; 2]));
        // where it is read: moved, turned and scaled by nodes between (place2d, multiply, add, rotate2d), then k u - o (Supplemental Notes, tiledimage), of v upwards
        let mut m = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        if let Some(x) = prop(&p, "inputs:texcoord").and_then(|x| x.targets.first()).cloned() {
            match self.net(&x, &mut { net::NODES }, 0).map(|n| affine(&n)) {
                Ok(Some(a)) => m = a,
                Ok(None) => self.a.note("texture places of MaterialX's that are no move, turn or scale are not read: the picture lies as it is"),
                Err(id) => self.a.note(format!("texture places of MaterialX's '{id}' are not read: the picture lies as it is")),
            }
        }
        for i in 0..2 {
            m[i] = [m[i][0] * k[i], m[i][1] * k[i], m[i][2] * k[i] - o[i]]
        }
        if m != [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] {
            // (ours go down, v = 1 - v)
            t.map = [[m[0][0], -m[0][1], m[0][1] + m[0][2]], [-m[1][0], m[1][1], 1.0 - m[1][1] - m[1][2]]]
        }
        if two("inputs:offset").is_some_and(|o| o != [0.0; 2]) || one(&p, "inputs:rotate", 0.0) != 0.0 {
            self.a.note("offsets and turns of glTF's pictures in MaterialX are not read: they lie as they are repeated")
        }
        Some(t)
    }
    /// An input of a surface: its value, or what stands for it where a picture is connected to it (the picture is multiplied with it).
    fn take(&mut self, k: usize, name: &str, def: &[f64], slot: Option<usize>, s: &mut Surface, not: &mut Vec<String>) -> Vec<f64> {
        if name.is_empty() {
            return def.to_vec();
        }
        match self.input(k, name, 0) {
            In::Value(v) if v.len() >= def.len() => v[..def.len()].to_vec(),
            In::Picture(t, f) => match slot {
                Some(i) => {
                    if i == NORMAL {
                        s.normals = f
                    }
                    s.pictures[i] = Some(Tex { channel: if matches!(i, COLOR | GLOW | NORMAL) { 0 } else { t.channel.max(1) }, ..t });
                    vec![if i == NORMAL { 1.0 } else { f }; def.len()]
                }
                None => {
                    not.push(format!("a picture on {name}"));
                    def.to_vec()
                }
            },
            // a node that computes, or several
            In::Other(_) => {
                let mut left = net::NODES;
                match self.net_input(k, name, net::Net::Value(net::Val::of(def)), &mut left, 0) {
                    Ok(net::Net::Value(v)) => v.0[..def.len().min(4)].to_vec(),
                    Ok(n) => match slot {
                        Some(i) => {
                            let t = self.baked(n);
                            s.pictures[i] = Some(Tex { channel: if matches!(i, COLOR | GLOW | NORMAL) { 0 } else { 1 }, ..t });
                            vec![1.0; def.len()]
                        }
                        None => {
                            not.push(format!("a picture on {name}"));
                            def.to_vec()
                        }
                    },
                    Err(o) => {
                        not.push(format!("{name} of '{o}'"));
                        def.to_vec()
                    }
                }
            }
            _ => def.to_vec(),
        }
    }
    /// A surface of MaterialX (or MaterialX's UsdPreviewSurface), input by input. Defaults as the nodedefs of MaterialX's library have them
    /// (libraries/bxdf: standard_surface.mtlx, open_pbr_surface.mtlx, gltf_pbr.mtlx, usd_preview_surface.mtlx).
    fn shaded(&mut self, k: usize, model: Model, s: &mut Surface) {
        let id = id_of(&self.s.prims[k]);
        // (name of the weight, of the colour, their defaults; metal, roughness, ior, its weight; glow and its colour; coverage; normals; what is not drawn)
        let n: Names = match model {
            Model::Standard if id.ends_with("_100") => STANDARD_100,
            Model::Standard => STANDARD,
            Model::OpenPbr => OPEN_PBR,
            Model::Gltf => GLTF,
            Model::Preview => PREVIEW,
        };
        let mut not = vec![];
        let w = self.take(k, n.weight.0, &[n.weight.1], None, s, &mut not)[0];
        let c = self.take(k, n.color.0, &n.color.1, Some(COLOR), s, &mut not);
        s.color = [w * c[0], w * c[1], w * c[2], 1.0];
        s.metal = self.take(k, n.metal.0, &[n.metal.1], Some(METAL), s, &mut not)[0].clamp(0.0, 1.0);
        s.rough = self.take(k, n.rough.0, &[n.rough.1], Some(ROUGH), s, &mut not)[0].clamp(0.0, 1.0);
        let ior = self.take(k, n.ior.0, &[n.ior.1], None, s, &mut not)[0].clamp(1.0, 4.0);
        let spec = self.take(k, n.spec.0, &[1.0], None, s, &mut not)[0].clamp(0.0, 1.0);
        // (a weight of the reflection from straight above: as much less of it, as another index of refraction would have)
        let f = ((ior - 1.0) / (ior + 1.0)).powi(2) * spec;
        s.ior = ((1.0 + f.sqrt()) / (1.0 - f.sqrt()).max(1e-6)).clamp(1.0, 4.0);
        let gw = self.take(k, n.glow.0, &[n.glow.1], None, s, &mut not)[0];
        let g = self.take(k, n.glow_color.0, &n.glow_color.1, Some(GLOW), s, &mut not);
        s.glow = [gw * g[0], gw * g[1], gw * g[2]];
        let o = self.take(k, n.cover.0, if n.cover.1 { &[1.0, 1.0, 1.0] } else { &[1.0] }, Some(COVER), s, &mut not);
        s.color[3] = (o.iter().sum::<f64>() / o.len() as f64).clamp(0.0, 1.0);
        self.take(k, n.normal, &[0.0, 0.0, 1.0], Some(NORMAL), s, &mut not);
        match model {
            Model::Preview => {
                let cut = self.take(k, "opacityThreshold", &[0.0], None, s, &mut not)[0];
                if cut > 0.0 {
                    s.cut = Some(cut)
                }
            }
            Model::Gltf if self.take(k, "alpha_mode", &[0.0], None, s, &mut not)[0] == 1.0 => s.cut = Some(self.take(k, "alpha_cutoff", &[0.5], None, s, &mut not)[0]),
            _ => {}
        }
        for (name, off) in n.not {
            let v = self.take(k, name, &[*off], None, s, &mut not);
            if v[0] != *off {
                not.push((*name).into())
            }
        }
        if !not.is_empty() {
            not.sort();
            not.dedup();
            self.a.note(format!("of {id}: {} not drawn", not.join(", ")))
        }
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
