//! MaterialX documents (.mtlx; MaterialX Specification 1.38/1.39 of the Academy Software Foundation, "MaterialX Elements" and "Nodes") as a layer of USD that a
//! file references, `@looks.mtlx@</MaterialX/Materials/Gold>`: every material lies at /MaterialX/Materials/<its name>, as a Material whose MaterialX surface
//! (`outputs:mtlx:surface`) is the shader node that it names; that node, and the nodes and node graphs that its inputs are connected to, lie in it, so that
//! what references the material brings all of it. Nodes are Shaders whose `info:id` is the name of their nodedef (`ND_<node>_<type>`, or the one that the
//! element names). Read within limits, in safe Rust: elements, attributes, comments, the declaration; what is in other files (XInclude) is not read.
use super::usd::{Prim, Prop, Stage, Val};
use super::*;
use std::collections::HashMap;

/// Elements of one document, and how deep they lie.
const ELEMENTS: usize = 200_000;
const DEEP: usize = 64;

#[derive(Default, Debug)]
struct El {
    tag: String,
    attrs: Vec<(String, String)>,
    kids: Vec<El>,
}
impl El {
    fn get(&self, k: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.0 == k).map(|a| a.1.as_str())
    }
    fn name(&self) -> &str {
        self.get("name").unwrap_or("")
    }
}
struct Xml<'a> {
    b: &'a [u8],
    at: usize,
    count: usize,
}
impl Xml<'_> {
    fn starts(&self, s: &str) -> bool {
        self.b[self.at..].starts_with(s.as_bytes())
    }
    fn skip_to(&mut self, end: &str) -> Result<()> {
        let n = self.b[self.at..].windows(end.len()).position(|w| w == end.as_bytes()).with_context(|| format!("'{end}' is missing"))?;
        self.at += n + end.len();
        Ok(())
    }
    fn space(&mut self) {
        while self.b.get(self.at).is_some_and(|c| c.is_ascii_whitespace()) {
            self.at += 1
        }
    }
    fn word(&mut self) -> String {
        let from = self.at;
        while self.b.get(self.at).is_some_and(|c| c.is_ascii_alphanumeric() || *c >= 128 || matches!(c, b'_' | b':' | b'.' | b'-')) {
            self.at += 1
        }
        String::from_utf8_lossy(&self.b[from..self.at]).into_owned()
    }
    /// What lies between elements: comments, declarations, text (which MaterialX does not use).
    fn between(&mut self) -> Result<()> {
        loop {
            while self.b.get(self.at).is_some_and(|c| *c != b'<') {
                self.at += 1
            }
            if self.starts("<!--") {
                self.skip_to("-->")?
            } else if self.starts("<?") {
                self.skip_to("?>")?
            } else if self.starts("<![CDATA[") {
                self.skip_to("]]>")?
            } else if self.starts("<!") {
                self.skip_to(">")?
            } else {
                return Ok(());
            }
        }
    }
    fn element(&mut self, deep: usize) -> Result<El> {
        ensure!(deep < DEEP, "elements lie in one another too deep");
        self.count += 1;
        ensure!(self.count <= ELEMENTS, "more than {ELEMENTS} elements");
        ensure!(self.starts("<"), "an element is missing at byte {}", self.at);
        self.at += 1;
        let tag = self.word();
        ensure!(!tag.is_empty(), "an element without a name at byte {}", self.at);
        let mut e = El { tag, ..Default::default() };
        loop {
            self.space();
            match self.b.get(self.at) {
                Some(b'/') if self.b.get(self.at + 1) == Some(&b'>') => {
                    self.at += 2;
                    return Ok(e);
                }
                Some(b'>') => {
                    self.at += 1;
                    break;
                }
                Some(_) => {
                    let k = self.word();
                    ensure!(!k.is_empty(), "an attribute cannot be read at byte {}", self.at);
                    self.space();
                    ensure!(self.b.get(self.at) == Some(&b'='), "'=' is missing at byte {}", self.at);
                    self.at += 1;
                    self.space();
                    let q = *self.b.get(self.at).context("a document does not end")?;
                    ensure!(q == b'"' || q == b'\'', "a value is missing at byte {}", self.at);
                    self.at += 1;
                    let n = self.b[self.at..].iter().position(|c| *c == q).context("a value does not end")?;
                    let v = unescape(&String::from_utf8_lossy(&self.b[self.at..self.at + n]));
                    self.at += n + 1;
                    ensure!(e.attrs.len() < 256, "an element of too many attributes");
                    e.attrs.push((k, v))
                }
                None => bail!("a document does not end"),
            }
        }
        loop {
            self.between()?;
            ensure!(self.at < self.b.len(), "<{}> does not end", e.tag);
            if self.starts("</") {
                self.skip_to(">")?;
                return Ok(e);
            }
            let k = self.element(deep + 1)?;
            e.kids.push(k)
        }
    }
}
/// Of what XML says (Extensible Markup Language 1.0, 4.6): the five entities and characters by number.
fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.into();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';').filter(|e| *e < 12) else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..end];
        let c = match name {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => name.strip_prefix("#x").map_or_else(|| name.strip_prefix('#').and_then(|d| d.parse().ok()), |h| u32::from_str_radix(h, 16).ok()).and_then(char::from_u32),
        };
        match c {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..]
            }
            None => {
                out.push('&');
                rest = &rest[1..]
            }
        }
    }
    out.push_str(rest);
    out
}
/// A name as USD has them: letters, digits and _.
fn word(s: &str) -> String {
    let w: String = s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
    if w.is_empty() || w.starts_with(|c: char| c.is_ascii_digit()) { format!("_{w}") } else { w }
}
/// Elements that are no nodes.
const NOT_NODES: &[&str] = &["input", "output", "nodedef", "nodegraph", "look", "materialassign", "collection", "geominfo", "typedef", "implementation", "variant", "variantset", "propertyset", "backdrop", "token"];
/// A value as its type has it: numbers apart by commas, or a text.
fn value(ty: &str, v: &str, prefix: &str) -> Val {
    match ty {
        "filename" => Val::Text(format!("{prefix}{v}")),
        "string" => Val::Text(v.into()),
        "boolean" => Val::Nums(vec![if v.trim() == "true" { 1.0 } else { 0.0 }]),
        _ => {
            let n: Vec<f64> = v.split(',').filter_map(|x| x.trim().parse::<f64>().ok()).filter(|x| x.is_finite()).collect();
            if n.is_empty() { Val::Text(v.into()) } else { Val::Nums(n) }
        }
    }
}
/// The document as a layer.
pub fn read(b: &[u8]) -> Result<Stage> {
    let mut x = Xml { b, at: 0, count: 0 };
    x.between()?;
    let root = x.element(0)?;
    ensure!(root.tag == "materialx", "not a MaterialX document: its first element is <{}>", root.tag);
    let mut s = Stage::new();
    let prefix = root.get("fileprefix").unwrap_or("").to_string();
    if root.kids.iter().any(|k| k.tag.contains("include")) {
        s.notes.push("what a MaterialX document includes of other files is not read".into())
    }
    let top: HashMap<&str, &El> = root.kids.iter().filter(|k| !NOT_NODES.contains(&k.tag.as_str()) && !k.name().is_empty()).map(|k| (k.name(), k)).collect();
    let graphs: HashMap<&str, &El> = root.kids.iter().filter(|k| k.tag == "nodegraph").map(|k| (k.name(), k)).collect();
    let mx = s.add(0, Prim { name: "MaterialX".into(), ty: "Scope".into(), ..Default::default() })?;
    let mats = s.add(mx, Prim { name: "Materials".into(), ty: "Scope".into(), ..Default::default() })?;
    let mut first = None;
    for m in root.kids.iter().filter(|k| k.get("type") == Some("material") && !k.name().is_empty()) {
        let mi = s.add(mats, Prim { name: word(m.name()), ty: "Material".into(), ..Default::default() })?;
        let here = s.path(mi);
        first.get_or_insert_with(|| here.trim_start_matches('/').to_string());
        // the nodes and graphs that the surface reaches, each once
        let mut todo: Vec<&str> = m.kids.iter().filter(|i| i.tag == "input" && i.get("type") == Some("surfaceshader")).filter_map(|i| i.get("nodename")).collect();
        let mut nodes: Vec<&str> = vec![];
        let mut used: Vec<&str> = vec![];
        while let Some(n) = todo.pop() {
            if nodes.contains(&n) || nodes.len() > 4096 {
                continue;
            }
            let Some(e) = top.get(n) else { continue };
            nodes.push(n);
            for i in e.kids.iter().filter(|i| i.tag == "input") {
                if let Some(k) = i.get("nodename") {
                    todo.push(k)
                }
                if let Some(g) = i.get("nodegraph").filter(|g| !used.contains(g)) {
                    used.push(g)
                }
            }
        }
        for n in &nodes {
            node(&mut s, mi, &here, top[n], &prefix, None)?;
        }
        for g in used {
            let Some(e) = graphs.get(g) else {
                s.notes.push(format!("the node graph '{g}' is not there"));
                continue;
            };
            graph(&mut s, mi, &here, e, &prefix)?
        }
        if let Some(sh) = m.kids.iter().find(|i| i.tag == "input" && i.get("type") == Some("surfaceshader")).and_then(|i| i.get("nodename")) {
            let p = Prop { ty: "token".into(), targets: vec![format!("{here}/{}.outputs:out", word(sh))], ..Default::default() };
            s.prims[mi].props.insert("outputs:mtlx:surface".into(), p);
        }
    }
    ensure!(first.is_some(), "there is no material in it");
    if let Some(d) = first {
        s.prims[0].meta.insert("defaultPrim".into(), Val::Text(d));
    }
    Ok(s)
}
/// A node as a Shader under `up`: connections to nodes beside it (in `scope`), to node graphs of the material, to inputs of the graph that it lies in.
fn node(s: &mut Stage, up: usize, scope: &str, e: &El, prefix: &str, graph: Option<&str>) -> Result<usize> {
    let ty = e.get("type").unwrap_or("");
    let id = e.get("nodedef").map_or_else(|| format!("ND_{}_{ty}", e.tag), str::to_string);
    let mut p = Prim { name: word(e.name()), ty: "Shader".into(), ..Default::default() };
    p.props.insert("info:id".into(), Prop { ty: "token".into(), val: Some(Val::Text(id)), ..Default::default() });
    let prefix = e.get("fileprefix").unwrap_or(prefix);
    for i in e.kids.iter().filter(|i| i.tag == "input" && !i.name().is_empty()) {
        p.props.insert(format!("inputs:{}", i.name()), input(i, scope, prefix, graph));
    }
    s.add(up, p)
}
fn input(i: &El, scope: &str, prefix: &str, graph: Option<&str>) -> Prop {
    let ty = i.get("type").unwrap_or("");
    let out = || format!("outputs:{}", i.get("output").map_or("out".into(), word));
    let mut p = Prop { ty: ty.into(), ..Default::default() };
    if let Some(n) = i.get("nodename") {
        p.targets = vec![format!("{scope}/{}.{}", word(n), out())]
    } else if let Some(g) = i.get("nodegraph") {
        p.targets = vec![format!("{scope}/{}.{}", word(g), out())]
    } else if let (Some(n), Some(g)) = (i.get("interfacename"), graph) {
        p.targets = vec![format!("{g}.inputs:{}", word(n))]
    } else if let Some(v) = i.get("value") {
        p.val = Some(value(ty, v, i.get("fileprefix").unwrap_or(prefix)))
    }
    p
}
/// A node graph as a NodeGraph under `up`, its nodes in it; its outputs are connected to them, its inputs have their values.
fn graph(s: &mut Stage, up: usize, scope: &str, e: &El, prefix: &str) -> Result<()> {
    let gi = s.add(up, Prim { name: word(e.name()), ty: "NodeGraph".into(), ..Default::default() })?;
    let here = format!("{scope}/{}", word(e.name()));
    let prefix = e.get("fileprefix").unwrap_or(prefix);
    for k in &e.kids {
        match k.tag.as_str() {
            "output" => {
                let target = k.get("nodename").map(|n| format!("{here}/{}.outputs:{}", word(n), k.get("output").map_or("out".into(), word)));
                s.prims[gi].props.insert(format!("outputs:{}", word(k.name())), Prop { ty: k.get("type").unwrap_or("").into(), targets: target.into_iter().collect(), ..Default::default() });
            }
            "input" => {
                let p = input(k, scope, prefix, None);
                s.prims[gi].props.insert(format!("inputs:{}", word(k.name())), p);
            }
            t if !NOT_NODES.contains(&t) && !k.name().is_empty() => {
                node(s, gi, &here, k, prefix, Some(&here))?;
            }
            _ => {}
        }
    }
    Ok(())
}
